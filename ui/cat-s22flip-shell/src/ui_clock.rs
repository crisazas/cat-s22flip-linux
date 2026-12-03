use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    alarm_preview, alarm_rtc_status_line, alarm_snooze, alarm_stop, alarm_sync_rtc,
    claim_single_instance, haptic, haptic_if, local_time_date_fmt, local_ymd_hm,
    set_input_mode_req, take_app_ipc, ui_sound_if,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClockTab {
    Alarms,
    Timer,
    Stopwatch,
}

impl ClockTab {
    fn from_idx(i: usize) -> Self {
        match i % 3 {
            0 => ClockTab::Alarms,
            1 => ClockTab::Timer,
            _ => ClockTab::Stopwatch,
        }
    }

    fn idx(self) -> usize {
        match self {
            ClockTab::Alarms => 0,
            ClockTab::Timer => 1,
            ClockTab::Stopwatch => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClockZone {
    Header(usize),          // 0: < Home, 1: + Add (on Alarms tab)
    Tabs(usize),            // 0: Alarms, 1: Timer, 2: Stopwatch
    AlarmRow(usize, usize), // (row_idx, col: 0=Edit, 1=ON/OFF)
    TimerPreset(usize),     // 0..=3: 1m, 3m, 5m, 10m
    TimerAdjust(usize),     // 0: -1m, 1: +1m
    TimerBtn(usize),        // 0: Start/Pause, 1: Reset
    SwBtn(usize),           // 0: Start/Stop, 1: Lap, 2: Reset
}

const BUILTIN_TONES: [(&str, &str); 5] = [
    ("classic", "Classic Bell"),
    ("digital", "Digital Beep"),
    ("chime", "Morning Chime"),
    ("retro", "Retro 8-Bit"),
    ("radar", "Radar Pulse"),
];

fn mode_label(mode: &str) -> &'static str {
    match mode {
        "sound" => "Sound Only",
        "vibrate" => "Vibrate Only",
        _ => "Sound + Vib",
    }
}

fn mode_short(mode: &str) -> &'static str {
    match mode {
        "sound" => "SND",
        "vibrate" => "VIB",
        _ => "S+V",
    }
}

fn next_mode(mode: &str, dir: i32) -> String {
    let modes = ["both", "sound", "vibrate"];
    let cur = modes.iter().position(|m| *m == mode).unwrap_or(0) as i32;
    modes[((cur + dir).rem_euclid(3)) as usize].to_string()
}

fn tone_label(tone: &str) -> String {
    for (id, lbl) in BUILTIN_TONES {
        if tone == id {
            return lbl.to_string();
        }
    }
    let path = tone.strip_prefix("file:").unwrap_or(tone);
    let fname = Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Audio");
    let short: String = fname.chars().take(18).collect();
    format!("File: {}", short)
}

fn next_builtin_tone(tone: &str, dir: i32) -> String {
    let cur = BUILTIN_TONES
        .iter()
        .position(|(id, _)| *id == tone)
        .map(|i| i as i32)
        .unwrap_or(if dir >= 0 { -1 } else { 0 });
    let idx = (cur + dir).rem_euclid(BUILTIN_TONES.len() as i32) as usize;
    BUILTIN_TONES[idx].0.to_string()
}

fn scan_audio_files() -> Vec<(String, String)> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let roots = [
        format!("{}/Music", home),
        format!("{}/Downloads", home),
        format!("{}/Recordings", home),
        format!("{}/Storage", home),
        "/media/sdcard".to_string(),
    ];
    let mut out = Vec::new();
    let mut stack: Vec<(String, usize)> = roots.into_iter().map(|r| (r, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if depth > 3 || out.len() >= 80 {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if depth < 3 {
                    stack.push((path.to_string_lossy().to_string(), depth + 1));
                }
            } else if path.is_file() {
                let low = name.to_ascii_lowercase();
                if low.ends_with(".mp3")
                    || low.ends_with(".wav")
                    || low.ends_with(".ogg")
                    || low.ends_with(".flac")
                    || low.ends_with(".m4a")
                    || low.ends_with(".opus")
                {
                    out.push((name, path.to_string_lossy().to_string()));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    out
}

#[derive(Clone)]
struct Alarm {
    hour: u8,
    min: u8,
    enabled: bool,
    label: String,
    mode: String, // "both" | "sound" | "vibrate"
    tone: String, // "classic" | "digital" | "chime" | "retro" | "radar" | "file:/..."
    last_fired_min: i32,
}

#[derive(Clone)]
struct AudioPicker {
    files: Vec<(String, String)>,
    sel: usize,
    scroll: usize,
}

#[derive(Clone)]
struct AlarmEditor {
    idx: Option<usize>,
    hour: u8,
    min: u8,
    enabled: bool,
    label: String,
    mode: String,
    tone: String,
    // 0=Hour, 1=Minute, 2=Enabled, 3=Alert Mode, 4=Tone, 5=Pick File, 6=Test, 7=Save, 8=Delete/Cancel
    focus: usize,
    digit_buf: String,
    picker: Option<AudioPicker>,
}

fn alarms_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/alarms.tsv", home)
}

fn load_alarms() -> Vec<Alarm> {
    let Ok(raw) = fs::read_to_string(alarms_path()) else {
        return vec![
            Alarm {
                hour: 7,
                min: 0,
                enabled: false,
                label: "Wake Up".into(),
                mode: "both".into(),
                tone: "classic".into(),
                last_fired_min: -1,
            },
            Alarm {
                hour: 8,
                min: 30,
                enabled: false,
                label: "Work".into(),
                mode: "both".into(),
                tone: "chime".into(),
                last_fired_min: -1,
            },
        ];
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 4 {
            let hour = p[0].parse::<u8>().unwrap_or(7) % 24;
            let min = p[1].parse::<u8>().unwrap_or(0) % 60;
            let enabled = p[2] == "1";
            let mode = p
                .get(4)
                .copied()
                .filter(|s| !s.is_empty())
                .unwrap_or("both")
                .to_string();
            let tone = p
                .get(5)
                .copied()
                .filter(|s| !s.is_empty())
                .unwrap_or("classic")
                .to_string();
            out.push(Alarm {
                hour,
                min,
                enabled,
                label: p[3].to_string(),
                mode,
                tone,
                last_fired_min: -1,
            });
        }
    }
    if out.is_empty() {
        out.push(Alarm {
            hour: 7,
            min: 0,
            enabled: false,
            label: "Alarm 1".into(),
            mode: "both".into(),
            tone: "classic".into(),
            last_fired_min: -1,
        });
    }
    out
}

fn save_alarms(alarms: &[Alarm]) {
    let p = alarms_path();
    if let Some(dir) = Path::new(&p).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut s = String::new();
    for a in alarms {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            a.hour,
            a.min,
            if a.enabled { 1 } else { 0 },
            a.label.replace('\t', " "),
            a.mode.replace('\t', " "),
            a.tone.replace('\t', " "),
        ));
    }
    let _ = fs::write(p, s);
    alarm_sync_rtc();
}

fn current_hm() -> (u8, u8) {
    let (_, _, _, h, m) = local_ymd_hm();
    (h as u8, m as u8)
}

fn open_alarm_editor(alarms: &[Alarm], idx: Option<usize>) -> AlarmEditor {
    set_input_mode_req("dial");
    if let Some(i) = idx {
        if let Some(a) = alarms.get(i) {
            return AlarmEditor {
                idx: Some(i),
                hour: a.hour,
                min: a.min,
                enabled: a.enabled,
                label: a.label.clone(),
                mode: a.mode.clone(),
                tone: a.tone.clone(),
                focus: 0,
                digit_buf: String::new(),
                picker: None,
            };
        }
    }
    let (ch, cm) = current_hm();
    AlarmEditor {
        idx: None,
        hour: ch,
        min: (cm + 5) % 60,
        enabled: true,
        label: format!("Alarm {}", alarms.len() + 1),
        mode: "both".into(),
        tone: "classic".into(),
        focus: 0,
        digit_buf: String::new(),
        picker: None,
    }
}

fn apply_editor_save(ed: &AlarmEditor, alarms: &mut Vec<Alarm>) -> usize {
    let new_alarm = Alarm {
        hour: ed.hour % 24,
        min: ed.min % 60,
        enabled: ed.enabled,
        label: ed.label.clone(),
        mode: ed.mode.clone(),
        tone: ed.tone.clone(),
        last_fired_min: -1,
    };
    let row = if let Some(i) = ed.idx {
        if i < alarms.len() {
            alarms[i] = new_alarm;
            i
        } else {
            alarms.push(new_alarm);
            alarms.len() - 1
        }
    } else {
        alarms.push(new_alarm);
        alarms.len() - 1
    };
    save_alarms(alarms);
    set_input_mode_req("abc");
    row
}

fn read_external_ringing() -> Option<String> {
    let raw = fs::read_to_string("/tmp/cat-s22flip-alarm-ringing").ok()?;
    let p: Vec<&str> = raw.trim().split('\t').collect();
    let hm = p.first().copied().unwrap_or("");
    let lbl = p.get(1).copied().unwrap_or("Alarm");
    Some(format!("Alarm {} — {}", hm, lbl))
}

pub fn run_clock() {
    claim_single_instance("/tmp/cat-s22flip-clock.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Clock & Alarms".into(),
        app_id: "cat-s22flip-clock".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut tab = ClockTab::Alarms;
    let mut zone = ClockZone::AlarmRow(0, 0);
    let mut alarms = load_alarms();
    alarm_sync_rtc();
    let mut rtc_status = alarm_rtc_status_line();
    let mut editor: Option<AlarmEditor> = None;
    let mut ringing_msg = read_external_ringing().unwrap_or_default();
    let mut ring_btn: usize = 1; // 0=Snooze +5m, 1=Dismiss
    let mut ring_ticks: u32 = 0;

    // Timer state
    let mut timer_secs: i32 = 300;
    let mut timer_rem_ms: i64 = 300_000;
    let mut timer_running = false;
    let mut timer_last = Instant::now();

    // Stopwatch state
    let mut sw_ms: u64 = 0;
    let mut sw_running = false;
    let mut sw_last = Instant::now();
    let mut sw_laps: Vec<String> = Vec::new();

    let mut dirty = true;
    let mut last_tick = Instant::now();

    let default_zone_for_tab = |t: ClockTab, alen: usize| -> ClockZone {
        match t {
            ClockTab::Alarms => {
                if alen > 0 {
                    ClockZone::AlarmRow(0, 0)
                } else {
                    ClockZone::Header(1)
                }
            }
            ClockTab::Timer => ClockZone::TimerBtn(0),
            ClockTab::Stopwatch => ClockZone::SwBtn(0),
        }
    };

    loop {
        let poll_ms = if sw_running || timer_running { 50 } else { 200 };
        let events = win.poll_events(poll_ms);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("clock") {
            if cmd == "back" {
                if !ringing_msg.is_empty() {
                    ringing_msg.clear();
                    alarm_stop();
                    dirty = true;
                } else if let Some(ed) = editor.as_mut() {
                    if ed.picker.is_some() {
                        ed.picker = None;
                    } else {
                        editor = None;
                        set_input_mode_req("abc");
                    }
                    dirty = true;
                } else {
                    sway_cmd("workspace number 1");
                }
            }
        }

        let now = Instant::now();
        if timer_running {
            let dt = now.duration_since(timer_last).as_millis() as i64;
            timer_last = now;
            timer_rem_ms -= dt;
            if timer_rem_ms <= 0 {
                timer_rem_ms = 0;
                timer_running = false;
                ringing_msg = "Timer Finished!".into();
                ring_btn = 1;
                ring_ticks = 0;
                haptic(350);
                ui_sound_if(true, 1);
            }
            dirty = true;
        }
        if sw_running {
            let dt = now.duration_since(sw_last).as_millis() as u64;
            sw_last = now;
            sw_ms = sw_ms.saturating_add(dt);
            dirty = true;
        }
        if last_tick.elapsed() >= Duration::from_secs(1) {
            last_tick = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                fonts.reload_if_changed(prefs.font_style);
            }
            rtc_status = alarm_rtc_status_line();
            if let Some(ext) = read_external_ringing() {
                if ringing_msg.is_empty() {
                    ringing_msg = ext;
                    ring_btn = 1;
                    ring_ticks = 0;
                }
            }
            if !ringing_msg.is_empty() {
                ring_ticks = ring_ticks.saturating_add(1);
                if ringing_msg == "Timer Finished!" && ring_ticks % 2 == 0 && ring_ticks <= 60 {
                    haptic(250);
                    ui_sound_if(true, 1);
                }
            }
            let (ch, cm) = current_hm();
            let cur_min = (ch as i32) * 60 + (cm as i32);
            for a in &mut alarms {
                if a.enabled && a.hour == ch && a.min == cm && a.last_fired_min != cur_min {
                    a.last_fired_min = cur_min;
                    ringing_msg = format!("Alarm {:02}:{:02} — {}", a.hour, a.min, a.label);
                    ring_btn = 1;
                    ring_ticks = 0;
                    let lbl = a.label.clone();
                    let md = a.mode.clone();
                    let tn = a.tone.clone();
                    std::thread::spawn(move || {
                        let _ = std::process::Command::new("sudo")
                            .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "ring", &lbl, &md, &tn])
                            .status();
                    });
                }
            }
            dirty = true;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    alarms = load_alarms();
                    rtc_status = alarm_rtc_status_line();
                    if let Some(ext) = read_external_ringing() {
                        ringing_msg = ext;
                    }
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);

                    if !ringing_msg.is_empty() {
                        match act {
                            KeyAction::Left | KeyAction::Right | KeyAction::Up | KeyAction::Down => {
                                ring_btn = 1 - ring_btn;
                            }
                            KeyAction::Enter => {
                                ringing_msg.clear();
                                if ring_btn == 0 {
                                    alarm_snooze(5);
                                } else {
                                    alarm_stop();
                                }
                                rtc_status = alarm_rtc_status_line();
                            }
                            KeyAction::Back => {
                                ringing_msg.clear();
                                alarm_stop();
                                rtc_status = alarm_rtc_status_line();
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }

                    // Alarm Editor & Audio File Picker keyboard navigation
                    if let Some(ed) = editor.as_mut() {
                        if let Some(pk) = ed.picker.as_mut() {
                            match act {
                                KeyAction::Back => {
                                    ed.picker = None;
                                }
                                KeyAction::Up => {
                                    if pk.sel > 0 {
                                        pk.sel -= 1;
                                        if pk.sel < pk.scroll {
                                            pk.scroll = pk.sel;
                                        }
                                    }
                                }
                                KeyAction::Down => {
                                    if pk.sel + 1 < pk.files.len() {
                                        pk.sel += 1;
                                        if pk.sel >= pk.scroll + 7 {
                                            pk.scroll = pk.sel - 6;
                                        }
                                    }
                                }
                                KeyAction::Enter => {
                                    if let Some((_, full_path)) = pk.files.get(pk.sel) {
                                        ed.tone = format!("file:{}", full_path);
                                    }
                                    ed.picker = None;
                                }
                                _ => {}
                            }
                            dirty = true;
                            continue;
                        }

                        match act {
                            KeyAction::Back => {
                                editor = None;
                                set_input_mode_req("abc");
                            }
                            KeyAction::Home => {
                                editor = None;
                                set_input_mode_req("abc");
                                sway_cmd("workspace number 1");
                            }
                            KeyAction::Up => {
                                ed.focus = (ed.focus + 8) % 9;
                            }
                            KeyAction::Down => {
                                ed.focus = (ed.focus + 1) % 9;
                            }
                            KeyAction::Left => match ed.focus {
                                0 => {
                                    ed.hour = (ed.hour + 23) % 24;
                                    ed.digit_buf.clear();
                                }
                                1 => {
                                    ed.min = (ed.min + 59) % 60;
                                    ed.digit_buf.clear();
                                }
                                2 => ed.enabled = !ed.enabled,
                                3 => ed.mode = next_mode(&ed.mode, -1),
                                4 => ed.tone = next_builtin_tone(&ed.tone, -1),
                                7 => ed.focus = 8,
                                8 => ed.focus = 7,
                                _ => {}
                            },
                            KeyAction::Right => match ed.focus {
                                0 => {
                                    ed.hour = (ed.hour + 1) % 24;
                                    ed.digit_buf.clear();
                                }
                                1 => {
                                    ed.min = (ed.min + 1) % 60;
                                    ed.digit_buf.clear();
                                }
                                2 => ed.enabled = !ed.enabled,
                                3 => ed.mode = next_mode(&ed.mode, 1),
                                4 => ed.tone = next_builtin_tone(&ed.tone, 1),
                                7 => ed.focus = 8,
                                8 => ed.focus = 7,
                                _ => {}
                            },
                            KeyAction::Backspace => {
                                ed.digit_buf.pop();
                            }
                            KeyAction::Char(c) if c.is_ascii_digit() => {
                                if ed.digit_buf.len() >= 4 {
                                    ed.digit_buf.clear();
                                }
                                ed.digit_buf.push(c);
                                if ed.digit_buf.len() == 2 {
                                    if let Ok(hv) = ed.digit_buf.parse::<u8>() {
                                        if hv < 24 {
                                            ed.hour = hv;
                                        }
                                    }
                                } else if ed.digit_buf.len() == 4 {
                                    let hv = ed.digit_buf[0..2].parse::<u8>().unwrap_or(ed.hour);
                                    let mv = ed.digit_buf[2..4].parse::<u8>().unwrap_or(ed.min);
                                    if hv < 24 {
                                        ed.hour = hv;
                                    }
                                    if mv < 60 {
                                        ed.min = mv;
                                    }
                                }
                            }
                            KeyAction::Enter => match ed.focus {
                                0 => ed.focus = 1,
                                1 => ed.focus = 3,
                                2 => ed.enabled = !ed.enabled,
                                3 => ed.mode = next_mode(&ed.mode, 1),
                                4 => ed.tone = next_builtin_tone(&ed.tone, 1),
                                5 => {
                                    let files = scan_audio_files();
                                    ed.picker = Some(AudioPicker { files, sel: 0, scroll: 0 });
                                }
                                6 => {
                                    alarm_preview(ed.mode.clone(), ed.tone.clone());
                                }
                                7 => {
                                    let snapshot = ed.clone();
                                    editor = None;
                                    let row = apply_editor_save(&snapshot, &mut alarms);
                                    zone = ClockZone::AlarmRow(row, 0);
                                    rtc_status = alarm_rtc_status_line();
                                }
                                _ => {
                                    if let Some(i) = ed.idx {
                                        if alarms.len() > 1 && i < alarms.len() {
                                            alarms.remove(i);
                                            save_alarms(&alarms);
                                            zone = ClockZone::AlarmRow(i.min(alarms.len() - 1), 0);
                                        }
                                    }
                                    editor = None;
                                    set_input_mode_req("abc");
                                    rtc_status = alarm_rtc_status_line();
                                }
                            },
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }

                    match act {
                        KeyAction::Home => {
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::Back => {
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::SoftLeft => {
                            let ni = (tab.idx() + 2) % 3;
                            tab = ClockTab::from_idx(ni);
                            zone = default_zone_for_tab(tab, alarms.len());
                            dirty = true;
                        }
                        KeyAction::SoftRight | KeyAction::Tab => {
                            let ni = (tab.idx() + 1) % 3;
                            tab = ClockTab::from_idx(ni);
                            zone = default_zone_for_tab(tab, alarms.len());
                            dirty = true;
                        }
                        _ => match zone {
                            ClockZone::Header(i) => match act {
                                KeyAction::Left | KeyAction::Right => {
                                    if tab == ClockTab::Alarms {
                                        zone = ClockZone::Header(1 - i);
                                    }
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = ClockZone::Tabs(tab.idx());
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if i == 0 {
                                        sway_cmd("workspace number 1");
                                    } else if tab == ClockTab::Alarms && alarms.len() < 6 {
                                        editor = Some(open_alarm_editor(&alarms, None));
                                    }
                                    dirty = true;
                                }
                                _ => {}
                            },
                            ClockZone::Tabs(ti) => match act {
                                KeyAction::Left => {
                                    let ni = (ti + 2) % 3;
                                    tab = ClockTab::from_idx(ni);
                                    zone = ClockZone::Tabs(ni);
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    let ni = (ti + 1) % 3;
                                    tab = ClockTab::from_idx(ni);
                                    zone = ClockZone::Tabs(ni);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = ClockZone::Header(if ti == 2 && tab == ClockTab::Alarms { 1 } else { 0 });
                                    dirty = true;
                                }
                                KeyAction::Down | KeyAction::Enter => {
                                    tab = ClockTab::from_idx(ti);
                                    zone = default_zone_for_tab(tab, alarms.len());
                                    dirty = true;
                                }
                                _ => {}
                            },
                            ClockZone::AlarmRow(row, col) => match act {
                                KeyAction::Up => {
                                    if row > 0 {
                                        zone = ClockZone::AlarmRow(row - 1, col);
                                    } else {
                                        zone = ClockZone::Tabs(0);
                                    }
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    if row + 1 < alarms.len() {
                                        zone = ClockZone::AlarmRow(row + 1, col);
                                    } else {
                                        zone = ClockZone::Header(1);
                                    }
                                    dirty = true;
                                }
                                KeyAction::Left | KeyAction::Right => {
                                    zone = ClockZone::AlarmRow(row, 1 - col);
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if col == 0 {
                                        if row < alarms.len() {
                                            editor = Some(open_alarm_editor(&alarms, Some(row)));
                                        }
                                    } else if let Some(a) = alarms.get_mut(row) {
                                        a.enabled = !a.enabled;
                                        a.last_fired_min = -1;
                                        save_alarms(&alarms);
                                        rtc_status = alarm_rtc_status_line();
                                    }
                                    dirty = true;
                                }
                                KeyAction::Char('+') | KeyAction::Char('*') => {
                                    if alarms.len() < 6 {
                                        editor = Some(open_alarm_editor(&alarms, None));
                                        dirty = true;
                                    }
                                }
                                KeyAction::Backspace => {
                                    if alarms.len() > 1 && row < alarms.len() {
                                        alarms.remove(row);
                                        save_alarms(&alarms);
                                        zone = ClockZone::AlarmRow(row.min(alarms.len() - 1), 0);
                                        rtc_status = alarm_rtc_status_line();
                                        dirty = true;
                                    }
                                }
                                _ => {}
                            },
                            ClockZone::TimerPreset(pi) => match act {
                                KeyAction::Left => {
                                    zone = ClockZone::TimerPreset((pi + 3) % 4);
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    zone = ClockZone::TimerPreset((pi + 1) % 4);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = ClockZone::Tabs(1);
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = ClockZone::TimerAdjust(if pi < 2 { 0 } else { 1 });
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    let presets = [60, 180, 300, 600];
                                    timer_running = false;
                                    timer_secs = presets[pi.min(3)];
                                    timer_rem_ms = (timer_secs as i64) * 1000;
                                    dirty = true;
                                }
                                _ => {}
                            },
                            ClockZone::TimerAdjust(ai) => match act {
                                KeyAction::Left | KeyAction::Right => {
                                    zone = ClockZone::TimerAdjust(1 - ai);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = ClockZone::TimerPreset(if ai == 0 { 0 } else { 2 });
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = ClockZone::TimerBtn(ai);
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if !timer_running {
                                        timer_secs = if ai == 0 {
                                            (timer_secs - 60).max(10)
                                        } else {
                                            (timer_secs + 60).min(3600)
                                        };
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                        dirty = true;
                                    }
                                }
                                _ => {}
                            },
                            ClockZone::TimerBtn(bi) => match act {
                                KeyAction::Left | KeyAction::Right => {
                                    zone = ClockZone::TimerBtn(1 - bi);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = ClockZone::TimerAdjust(bi);
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = ClockZone::Tabs(1);
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if bi == 0 {
                                        timer_running = !timer_running;
                                        timer_last = Instant::now();
                                    } else {
                                        timer_running = false;
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                    }
                                    dirty = true;
                                }
                                KeyAction::Backspace => {
                                    timer_running = false;
                                    timer_rem_ms = (timer_secs as i64) * 1000;
                                    dirty = true;
                                }
                                _ => {}
                            },
                            ClockZone::SwBtn(bi) => match act {
                                KeyAction::Left => {
                                    zone = ClockZone::SwBtn((bi + 2) % 3);
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    zone = ClockZone::SwBtn((bi + 1) % 3);
                                    dirty = true;
                                }
                                KeyAction::Up | KeyAction::Down => {
                                    zone = ClockZone::Tabs(2);
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    match bi {
                                        0 => {
                                            sw_running = !sw_running;
                                            sw_last = Instant::now();
                                        }
                                        1 => {
                                            if sw_ms > 0 && sw_laps.len() < 5 {
                                                let m = sw_ms / 60_000;
                                                let s = (sw_ms / 1000) % 60;
                                                let cs = (sw_ms % 1000) / 10;
                                                sw_laps.insert(
                                                    0,
                                                    format!("Lap {}: {:02}:{:02}.{:02}", sw_laps.len() + 1, m, s, cs),
                                                );
                                            }
                                        }
                                        _ => {
                                            sw_running = false;
                                            sw_ms = 0;
                                            sw_laps.clear();
                                        }
                                    }
                                    dirty = true;
                                }
                                KeyAction::Backspace => {
                                    sw_running = false;
                                    sw_ms = 0;
                                    sw_laps.clear();
                                    dirty = true;
                                }
                                _ => {}
                            },
                        },
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 16);
                    ui_sound_if(prefs.ui_sounds, 1);
                    if !ringing_msg.is_empty() {
                        ringing_msg.clear();
                        if y >= 270.0 && y < 340.0 && x < w * 0.5 {
                            alarm_snooze(5);
                        } else {
                            alarm_stop();
                        }
                        rtc_status = alarm_rtc_status_line();
                        dirty = true;
                        continue;
                    }
                    if let Some(ed) = editor.as_mut() {
                        if let Some(pk) = ed.picker.as_mut() {
                            if y < 110.0 || y > h - 68.0 {
                                ed.picker = None;
                            } else {
                                let row = ((y - 116.0) / 48.0) as usize;
                                let idx = pk.scroll + row;
                                if let Some((_, full_path)) = pk.files.get(idx) {
                                    ed.tone = format!("file:{}", full_path);
                                    ed.picker = None;
                                }
                            }
                            dirty = true;
                            continue;
                        }

                        // Editor modal rows (y starts at 114, stride 46)
                        if y >= 114.0 && y < 158.0 {
                            ed.focus = 0;
                            if x < w * 0.45 {
                                ed.hour = (ed.hour + 23) % 24;
                            } else if x > w * 0.62 {
                                ed.hour = (ed.hour + 1) % 24;
                            }
                        } else if y >= 162.0 && y < 206.0 {
                            ed.focus = 1;
                            if x < w * 0.45 {
                                ed.min = (ed.min + 59) % 60;
                            } else if x > w * 0.62 {
                                ed.min = (ed.min + 1) % 60;
                            }
                        } else if y >= 210.0 && y < 254.0 {
                            ed.focus = 2;
                            ed.enabled = !ed.enabled;
                        } else if y >= 258.0 && y < 302.0 {
                            ed.focus = 3;
                            ed.mode = next_mode(&ed.mode, if x < w * 0.45 { -1 } else { 1 });
                        } else if y >= 306.0 && y < 350.0 {
                            ed.focus = 4;
                            ed.tone = next_builtin_tone(&ed.tone, if x < w * 0.45 { -1 } else { 1 });
                        } else if y >= 354.0 && y < 398.0 {
                            ed.focus = 5;
                            let files = scan_audio_files();
                            ed.picker = Some(AudioPicker { files, sel: 0, scroll: 0 });
                        } else if y >= 402.0 && y < 446.0 {
                            ed.focus = 6;
                            alarm_preview(ed.mode.clone(), ed.tone.clone());
                        } else if y >= 454.0 && y < 504.0 {
                            if x < w * 0.5 {
                                let snapshot = ed.clone();
                                editor = None;
                                let row = apply_editor_save(&snapshot, &mut alarms);
                                zone = ClockZone::AlarmRow(row, 0);
                                rtc_status = alarm_rtc_status_line();
                            } else {
                                if let Some(i) = ed.idx {
                                    if alarms.len() > 1 && i < alarms.len() {
                                        alarms.remove(i);
                                        save_alarms(&alarms);
                                        zone = ClockZone::AlarmRow(i.min(alarms.len() - 1), 0);
                                    }
                                }
                                editor = None;
                                set_input_mode_req("abc");
                                rtc_status = alarm_rtc_status_line();
                            }
                        } else if y < 54.0 || y > 522.0 {
                            editor = None;
                            set_input_mode_req("abc");
                        }
                        dirty = true;
                        continue;
                    }

                    if y < 52.0 {
                        if x < 88.0 {
                            sway_cmd("workspace number 1");
                        } else if x >= w - 90.0 && tab == ClockTab::Alarms && alarms.len() < 6 {
                            editor = Some(open_alarm_editor(&alarms, None));
                            dirty = true;
                        }
                    } else if y < 96.0 {
                        let tw = (w - 24.0) / 3.0;
                        let ni = if x < 12.0 + tw {
                            0
                        } else if x < 12.0 + tw * 2.0 {
                            1
                        } else {
                            2
                        };
                        tab = ClockTab::from_idx(ni);
                        zone = default_zone_for_tab(tab, alarms.len());
                        dirty = true;
                    } else {
                        match tab {
                            ClockTab::Alarms => {
                                let row_h = 66.0;
                                if y >= 174.0 {
                                    let idx = ((y - 174.0) / row_h) as usize;
                                    if let Some(a) = alarms.get_mut(idx) {
                                        if x > w - 102.0 {
                                            a.enabled = !a.enabled;
                                            a.last_fired_min = -1;
                                            save_alarms(&alarms);
                                            rtc_status = alarm_rtc_status_line();
                                            zone = ClockZone::AlarmRow(idx, 1);
                                        } else {
                                            zone = ClockZone::AlarmRow(idx, 0);
                                            editor = Some(open_alarm_editor(&alarms, Some(idx)));
                                        }
                                        dirty = true;
                                    }
                                }
                            }
                            ClockTab::Timer => {
                                if y >= 240.0 && y < 292.0 {
                                    let presets = [60, 180, 300, 600];
                                    let pw = (w - 24.0) / 4.0;
                                    let idx = (((x - 12.0) / pw) as usize).min(3);
                                    timer_running = false;
                                    timer_secs = presets[idx];
                                    timer_rem_ms = (timer_secs as i64) * 1000;
                                    zone = ClockZone::TimerPreset(idx);
                                    dirty = true;
                                } else if y >= 300.0 && y < 346.0 {
                                    if !timer_running {
                                        if x < w * 0.5 {
                                            timer_secs = (timer_secs - 60).max(10);
                                            zone = ClockZone::TimerAdjust(0);
                                        } else {
                                            timer_secs = (timer_secs + 60).min(3600);
                                            zone = ClockZone::TimerAdjust(1);
                                        }
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                        dirty = true;
                                    }
                                } else if y >= 356.0 && y < 418.0 {
                                    if x < w * 0.5 {
                                        timer_running = !timer_running;
                                        timer_last = Instant::now();
                                        zone = ClockZone::TimerBtn(0);
                                    } else {
                                        timer_running = false;
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                        zone = ClockZone::TimerBtn(1);
                                    }
                                    dirty = true;
                                }
                            }
                            ClockTab::Stopwatch => {
                                if y >= 260.0 && y < 322.0 {
                                    if x < w * 0.36 {
                                        sw_running = !sw_running;
                                        sw_last = Instant::now();
                                        zone = ClockZone::SwBtn(0);
                                    } else if x < w * 0.68 {
                                        zone = ClockZone::SwBtn(1);
                                        if sw_ms > 0 && sw_laps.len() < 5 {
                                            let m = sw_ms / 60_000;
                                            let s = (sw_ms / 1000) % 60;
                                            let cs = (sw_ms % 1000) / 10;
                                            sw_laps.insert(
                                                0,
                                                format!("Lap {}: {:02}:{:02}.{:02}", sw_laps.len() + 1, m, s, cs),
                                            );
                                        }
                                    } else {
                                        zone = ClockZone::SwBtn(2);
                                        sw_running = false;
                                        sw_ms = 0;
                                        sw_laps.clear();
                                    }
                                    dirty = true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            draw_clock(
                &mut canvas,
                &mut fonts,
                &th,
                &prefs,
                tab,
                zone,
                &alarms,
                &rtc_status,
                timer_rem_ms,
                timer_running,
                sw_ms,
                sw_running,
                &sw_laps,
                &ringing_msg,
                ring_btn,
                w,
                h,
            );
            if let Some(ed) = &editor {
                if let Some(pk) = &ed.picker {
                    draw_audio_picker(&mut canvas, &mut fonts, &th, pk, w, h);
                } else {
                    draw_alarm_editor(&mut canvas, &mut fonts, &th, ed, alarms.len() > 1, w, h);
                }
            }
            win.present(&canvas);
            dirty = false;
        }
    }

    set_input_mode_req("abc");
}

#[allow(clippy::too_many_arguments)]
fn draw_clock(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    tab: ClockTab,
    zone: ClockZone,
    alarms: &[Alarm],
    rtc_status: &str,
    timer_rem_ms: i64,
    timer_running: bool,
    sw_ms: u64,
    sw_running: bool,
    sw_laps: &[String],
    ringing_msg: &str,
    ring_btn: usize,
    w: f32,
    h: f32,
) {
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    let h0 = zone == ClockZone::Header(0);
    c.fill_rrect(10.0, 9.0, 86.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 86.0, 34.0, th.radius_sm, if h0 { 2.5 } else { 1.0 }, if h0 { th.accent } else { th.border });
    c.draw_text_centered(fonts, "< Home", 53.0, 31.0, 12.5, true, th.text);
    c.draw_text_centered(fonts, "Clock", w * 0.5, 32.0, 18.0, true, th.accent);
    if tab == ClockTab::Alarms {
        let h1 = zone == ClockZone::Header(1);
        c.fill_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, th.accent);
        if h1 {
            c.stroke_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, 2.5, th.text);
        }
        c.draw_text_centered(fonts, "+ Add", w - 48.0, 31.0, 13.0, true, th.accent_fg);
    }

    // 3 Tabs
    let tw = (w - 32.0) / 3.0;
    for (i, (t, lbl)) in [
        (ClockTab::Alarms, "Alarms"),
        (ClockTab::Timer, "Timer"),
        (ClockTab::Stopwatch, "Stopwatch"),
    ]
    .iter()
    .enumerate()
    {
        let tx = 12.0 + (i as f32) * (tw + 4.0);
        let act = *t == tab;
        let foc = zone == ClockZone::Tabs(i);
        c.fill_rrect(tx, 58.0, tw, 34.0, th.radius_sm, if act { th.accent } else if foc { th.surface_hi } else { th.surface });
        c.stroke_rrect(
            tx,
            58.0,
            tw,
            34.0,
            th.radius_sm,
            if foc { 2.5 } else { 1.0 },
            if foc {
                if act { th.text } else { th.accent }
            } else if act {
                th.accent
            } else {
                th.border
            },
        );
        c.draw_text_centered(fonts, lbl, tx + tw * 0.5, 80.0, 13.0, true, if act { th.accent_fg } else { th.text });
    }

    if !ringing_msg.is_empty() {
        c.fill_rrect(16.0, 128.0, w - 32.0, 232.0, th.radius, th.surface);
        c.stroke_rrect(16.0, 128.0, w - 32.0, 232.0, th.radius, 2.5, th.danger);
        c.fill_rrect(28.0, 142.0, w - 56.0, 42.0, th.radius_sm, th.danger);
        c.draw_text_centered(fonts, "ALARM RINGING", w * 0.5, 169.0, 16.5, true, Rgba(255, 255, 255, 255));
        c.draw_text_centered(fonts, ringing_msg, w * 0.5, 226.0, 18.0, true, th.text);
        let bw = (w - 68.0) * 0.5;
        c.fill_rrect(28.0, 276.0, bw, 60.0, th.radius_sm, th.accent);
        if ring_btn == 0 {
            c.stroke_rrect(28.0, 276.0, bw, 60.0, th.radius_sm, 3.0, th.text);
        }
        c.draw_text_centered(fonts, "Snooze +5m", 28.0 + bw * 0.5, 312.0, 15.5, true, th.accent_fg);
        c.fill_rrect(40.0 + bw, 276.0, bw, 60.0, th.radius_sm, th.ok);
        if ring_btn == 1 {
            c.stroke_rrect(40.0 + bw, 276.0, bw, 60.0, th.radius_sm, 3.0, th.text);
        }
        c.draw_text_centered(fonts, "Dismiss", 40.0 + bw * 1.5, 312.0, 16.0, true, Rgba(10, 14, 20, 255));
        return;
    }

    match tab {
        ClockTab::Alarms => {
            let (ts, ds) = local_time_date_fmt(prefs.clock_24h);
            c.draw_text_centered(fonts, &format!("{}  —  {}", ts, ds), w * 0.5, 124.0, 16.5, true, th.text);

            // Live hardware PM8916 RTC wake status pill
            let armed = rtc_status.contains("Armed");
            c.fill_rrect(14.0, 136.0, w - 28.0, 28.0, th.radius_sm, if armed { th.ok_dim } else { th.surface });
            c.stroke_rrect(14.0, 136.0, w - 28.0, 28.0, th.radius_sm, 1.0, if armed { th.ok } else { th.border });
            c.draw_text_centered(fonts, rtc_status, w * 0.5, 155.0, 11.5, true, if armed { th.ok } else { th.muted });

            for (i, a) in alarms.iter().enumerate() {
                let ry = 174.0 + (i as f32) * 66.0;
                if ry + 58.0 > h - 26.0 {
                    break;
                }
                let row_edit_foc = zone == ClockZone::AlarmRow(i, 0);
                let row_tog_foc = zone == ClockZone::AlarmRow(i, 1);
                let is_sel = row_edit_foc || row_tog_foc;
                c.fill_rrect(14.0, ry, w - 28.0, 58.0, th.radius, if is_sel { th.surface_hi } else { th.surface });
                c.stroke_rrect(
                    14.0,
                    ry,
                    w - 28.0,
                    58.0,
                    th.radius,
                    if row_edit_foc { 2.5 } else { 1.0 },
                    if row_edit_foc { th.accent } else { th.border },
                );
                c.draw_text(
                    fonts,
                    &format!("{:02}:{:02}", a.hour, a.min),
                    24.0,
                    ry + 31.0,
                    20.5,
                    true,
                    if a.enabled { th.accent } else { th.muted },
                );
                c.draw_text(fonts, &a.label, 128.0, ry + 25.0, 13.5, true, th.text);
                let meta = format!("{} | {}", mode_short(&a.mode), tone_label(&a.tone));
                let meta_short: String = meta.chars().take(24).collect();
                c.draw_text(fonts, &meta_short, 128.0, ry + 45.0, 11.0, false, th.muted);

                c.fill_rrect(w - 92.0, ry + 13.0, 66.0, 32.0, th.radius_sm, if a.enabled { th.ok } else { th.bg });
                c.stroke_rrect(
                    w - 92.0,
                    ry + 13.0,
                    66.0,
                    32.0,
                    th.radius_sm,
                    if row_tog_foc { 2.5 } else { 1.0 },
                    if row_tog_foc { th.accent } else { th.border },
                );
                c.draw_text_centered(
                    fonts,
                    if a.enabled { "ON" } else { "OFF" },
                    w - 59.0,
                    ry + 34.0,
                    13.0,
                    true,
                    if a.enabled { Rgba(10, 14, 20, 255) } else { th.muted },
                );
            }
            c.draw_text_centered(fonts, "OK: Customize Alarm  |  R+OK: ON/OFF  |  RTC wakes lid-closed", w * 0.5, h - 14.0, 10.6, false, th.muted);
        }
        ClockTab::Timer => {
            let secs = (timer_rem_ms + 999) / 1000;
            let m = secs / 60;
            let s = secs % 60;
            c.fill_rrect(24.0, 122.0, w - 48.0, 98.0, th.radius, th.surface);
            c.stroke_rrect(24.0, 122.0, w - 48.0, 98.0, th.radius, 2.0, if timer_running { th.ok } else { th.accent });
            c.draw_text_centered(fonts, &format!("{:02}:{:02}", m, s), w * 0.5, 188.0, 48.0, true, th.text);

            let pw = (w - 42.0) / 4.0;
            for (i, lbl) in ["1m", "3m", "5m", "10m"].iter().enumerate() {
                let px = 12.0 + (i as f32) * (pw + 6.0);
                let foc = zone == ClockZone::TimerPreset(i);
                c.fill_rrect(px, 240.0, pw, 44.0, th.radius_sm, th.surface_hi);
                c.stroke_rrect(px, 240.0, pw, 44.0, th.radius_sm, if foc { 2.5 } else { 1.0 }, if foc { th.accent } else { th.border });
                c.draw_text_centered(fonts, lbl, px + pw * 0.5, 268.0, 15.0, true, th.accent);
            }

            let bw = (w - 36.0) * 0.5;
            let a0 = zone == ClockZone::TimerAdjust(0);
            let a1 = zone == ClockZone::TimerAdjust(1);
            c.fill_rrect(12.0, 298.0, bw, 42.0, th.radius_sm, th.surface_hi);
            c.stroke_rrect(12.0, 298.0, bw, 42.0, th.radius_sm, if a0 { 2.5 } else { 1.0 }, if a0 { th.accent } else { th.border });
            c.draw_text_centered(fonts, "- 1 min", 12.0 + bw * 0.5, 324.0, 14.5, true, th.text);

            c.fill_rrect(24.0 + bw, 298.0, bw, 42.0, th.radius_sm, th.surface_hi);
            c.stroke_rrect(24.0 + bw, 298.0, bw, 42.0, th.radius_sm, if a1 { 2.5 } else { 1.0 }, if a1 { th.accent } else { th.border });
            c.draw_text_centered(fonts, "+ 1 min", 24.0 + bw * 1.5, 324.0, 14.5, true, th.text);

            let b0 = zone == ClockZone::TimerBtn(0);
            let b1 = zone == ClockZone::TimerBtn(1);
            c.fill_rrect(12.0, 356.0, bw, 56.0, th.radius, if timer_running { th.danger } else { th.ok });
            if b0 {
                c.stroke_rrect(12.0, 356.0, bw, 56.0, th.radius, 2.5, th.text);
            }
            c.draw_text_centered(fonts, if timer_running { "Pause" } else { "Start" }, 12.0 + bw * 0.5, 390.0, 17.0, true, th.accent_fg);

            c.fill_rrect(24.0 + bw, 356.0, bw, 56.0, th.radius, th.surface_hi);
            c.stroke_rrect(24.0 + bw, 356.0, bw, 56.0, th.radius, if b1 { 2.5 } else { 1.0 }, if b1 { th.accent } else { th.border });
            c.draw_text_centered(fonts, "Reset", 24.0 + bw * 1.5, 390.0, 17.0, true, th.text);
            c.draw_text_centered(fonts, "D-Pad: Navigate all buttons  |  OK: Activate", w * 0.5, h - 18.0, 11.2, false, th.muted);
        }
        ClockTab::Stopwatch => {
            let m = sw_ms / 60_000;
            let s = (sw_ms / 1000) % 60;
            let cs = (sw_ms % 1000) / 10;
            c.fill_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, th.surface);
            c.stroke_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, 2.0, if sw_running { th.ok } else { th.info });
            c.draw_text_centered(fonts, &format!("{:02}:{:02}.{:02}", m, s, cs), w * 0.5, 192.0, 44.0, true, th.text);

            let bw = (w - 40.0) / 3.0;
            let s0 = zone == ClockZone::SwBtn(0);
            let s1 = zone == ClockZone::SwBtn(1);
            let s2 = zone == ClockZone::SwBtn(2);
            c.fill_rrect(12.0, 260.0, bw, 54.0, th.radius, if sw_running { th.danger } else { th.ok });
            if s0 {
                c.stroke_rrect(12.0, 260.0, bw, 54.0, th.radius, 2.5, th.text);
            }
            c.draw_text_centered(fonts, if sw_running { "Stop" } else { "Start" }, 12.0 + bw * 0.5, 293.0, 16.0, true, th.accent_fg);

            c.fill_rrect(20.0 + bw, 260.0, bw, 54.0, th.radius, th.surface_hi);
            c.stroke_rrect(20.0 + bw, 260.0, bw, 54.0, th.radius, if s1 { 2.5 } else { 1.0 }, if s1 { th.accent } else { th.border });
            c.draw_text_centered(fonts, "Lap", 20.0 + bw * 1.5, 293.0, 16.0, true, th.accent);

            c.fill_rrect(28.0 + bw * 2.0, 260.0, bw, 54.0, th.radius, th.surface_hi);
            c.stroke_rrect(28.0 + bw * 2.0, 260.0, bw, 54.0, th.radius, if s2 { 2.5 } else { 1.0 }, if s2 { th.accent } else { th.border });
            c.draw_text_centered(fonts, "Reset", 28.0 + bw * 2.5, 293.0, 16.0, true, th.text);

            for (i, lap) in sw_laps.iter().enumerate() {
                c.draw_text_centered(fonts, lap, w * 0.5, 348.0 + (i as f32) * 28.0, 14.5, true, th.text);
            }
            c.draw_text_centered(fonts, "D-Pad: Tabs / Start / Lap / Reset  |  OK: Activate", w * 0.5, h - 18.0, 11.2, false, th.muted);
        }
    }
}

fn draw_alarm_editor(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    ed: &AlarmEditor,
    can_delete: bool,
    w: f32,
    h: f32,
) {
    c.fill_rect(0.0, 0.0, w, h, Rgba(0, 0, 0, 200));
    c.fill_rrect(18.0, 56.0, w - 36.0, 464.0, th.radius, th.surface);
    c.stroke_rrect(18.0, 56.0, w - 36.0, 464.0, th.radius, 2.0, th.accent);

    let title = if ed.idx.is_some() {
        format!("Edit {} ({:02}:{:02})", ed.label, ed.hour, ed.min)
    } else {
        format!("New {} ({:02}:{:02})", ed.label, ed.hour, ed.min)
    };
    c.draw_text_centered(fonts, &title, w * 0.5, 84.0, 16.0, true, th.accent);
    c.draw_text_centered(
        fonts,
        "L/R: adjust  |  0-9: HHMM  |  OK: select",
        w * 0.5,
        104.0,
        10.8,
        false,
        th.muted,
    );

    let row_draw = |c: &mut Canvas, fonts: &mut FontCache, idx: usize, y: f32, lbl: &str, val: &str, bg: Rgba, val_col: Rgba| {
        let foc = ed.focus == idx;
        c.fill_rrect(30.0, y, w - 60.0, 42.0, th.radius_sm, bg);
        c.stroke_rrect(30.0, y, w - 60.0, 42.0, th.radius_sm, if foc { 2.5 } else { 1.0 }, if foc { th.accent } else { th.border });
        c.draw_text(fonts, lbl, 42.0, y + 26.0, 13.5, true, th.muted);
        c.draw_text_right(fonts, val, w - 42.0, y + 27.0, 14.5, true, if foc { th.accent } else { val_col });
    };

    row_draw(c, fonts, 0, 114.0, "Hour", &format!("<  {:02}  >", ed.hour), th.surface_hi, th.text);
    row_draw(c, fonts, 1, 162.0, "Minute", &format!("<  {:02}  >", ed.min), th.surface_hi, th.text);
    row_draw(
        c,
        fonts,
        2,
        210.0,
        "Alarm Active",
        if ed.enabled { "ON" } else { "OFF" },
        if ed.enabled { th.ok_dim } else { th.surface_hi },
        if ed.enabled { th.ok } else { th.muted },
    );
    row_draw(c, fonts, 3, 258.0, "Alert Mode", &format!("< {} >", mode_label(&ed.mode)), th.surface_hi, th.info);
    row_draw(c, fonts, 4, 306.0, "Tone", &format!("< {} >", tone_label(&ed.tone)), th.surface_hi, th.text);
    row_draw(c, fonts, 5, 354.0, "Custom Audio", "Choose File... >", th.surface_hi, th.purple);
    row_draw(c, fonts, 6, 402.0, "Preview Alarm", "Test Sound / Vib >", th.info_dim, th.info);

    // 7: Save | 8: Delete / Cancel
    let bw = (w - 72.0) * 0.5;
    let f7 = ed.focus == 7;
    let f8 = ed.focus == 8;
    c.fill_rrect(30.0, 454.0, bw, 46.0, th.radius_sm, th.ok);
    if f7 {
        c.stroke_rrect(30.0, 454.0, bw, 46.0, th.radius_sm, 2.5, th.text);
    }
    c.draw_text_centered(fonts, "Save", 30.0 + bw * 0.5, 483.0, 15.5, true, Rgba(10, 14, 20, 255));

    let del_lbl = if ed.idx.is_some() && can_delete { "Delete" } else { "Cancel" };
    c.fill_rrect(42.0 + bw, 454.0, bw, 46.0, th.radius_sm, if ed.idx.is_some() && can_delete { th.danger_dim } else { th.surface_hi });
    c.stroke_rrect(42.0 + bw, 454.0, bw, 46.0, th.radius_sm, if f8 { 2.5 } else { 1.0 }, if f8 { th.accent } else { th.danger });
    c.draw_text_centered(fonts, del_lbl, 42.0 + bw * 1.5, 483.0, 15.5, true, if ed.idx.is_some() && can_delete { th.danger } else { th.text });

    if !ed.digit_buf.is_empty() {
        c.draw_text_centered(fonts, &format!("Input: {}", ed.digit_buf), w * 0.5, 514.0, 11.5, true, th.info);
    }
}

fn draw_audio_picker(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    pk: &AudioPicker,
    w: f32,
    h: f32,
) {
    c.fill_rect(0.0, 0.0, w, h, Rgba(0, 0, 0, 215));
    c.fill_rrect(16.0, 62.0, w - 32.0, h - 124.0, th.radius, th.surface);
    c.stroke_rrect(16.0, 62.0, w - 32.0, h - 124.0, th.radius, 2.0, th.accent);
    c.draw_text_centered(fonts, "Pick Alarm Audio File", w * 0.5, 92.0, 16.0, true, th.accent);
    c.draw_text_centered(fonts, "Scans Music, Downloads, Recordings & microSD", w * 0.5, 110.0, 10.5, false, th.muted);

    if pk.files.is_empty() {
        c.draw_text_centered(fonts, "No audio files (.mp3/.wav/.ogg/.flac)", w * 0.5, h * 0.48, 13.5, true, th.muted);
        c.draw_text_centered(fonts, "Copy tones to ~/Music or /media/sdcard", w * 0.5, h * 0.54, 12.0, false, th.muted);
    } else {
        for (vi, (name, full)) in pk.files.iter().skip(pk.scroll).take(7).enumerate() {
            let idx = pk.scroll + vi;
            let ry = 122.0 + (vi as f32) * 48.0;
            let sel = idx == pk.sel;
            c.fill_rrect(28.0, ry, w - 56.0, 42.0, th.radius_sm, if sel { th.surface_hi } else { th.bg });
            c.stroke_rrect(28.0, ry, w - 56.0, 42.0, th.radius_sm, if sel { 2.5 } else { 1.0 }, if sel { th.accent } else { th.border });
            let nshort: String = name.chars().take(34).collect();
            c.draw_text(fonts, &nshort, 38.0, ry + 20.0, 13.0, true, if sel { th.accent } else { th.text });
            let pshort: String = full.chars().take(42).collect();
            c.draw_text(fonts, &pshort, 38.0, ry + 36.0, 10.0, false, th.muted);
        }
    }
    c.draw_text_centered(fonts, "Up/Down: Browse  |  OK: Select  |  Back: Cancel", w * 0.5, h - 78.0, 11.0, false, th.muted);
}
