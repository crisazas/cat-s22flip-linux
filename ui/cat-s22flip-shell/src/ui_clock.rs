use std::fs;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic, haptic_if, local_time_date_fmt, take_app_ipc, ui_sound_if,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClockTab {
    Alarms,
    Timer,
    Stopwatch,
}

#[derive(Clone)]
struct Alarm {
    hour: u8,
    min: u8,
    enabled: bool,
    label: String,
    last_fired_min: i32,
}

fn alarms_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/alarms.tsv", home)
}

fn load_alarms() -> Vec<Alarm> {
    let Ok(raw) = fs::read_to_string(alarms_path()) else {
        return vec![
            Alarm { hour: 7, min: 0, enabled: false, label: "Wake Up".into(), last_fired_min: -1 },
            Alarm { hour: 8, min: 30, enabled: false, label: "Work".into(), last_fired_min: -1 },
        ];
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 4 {
            let hour = p[0].parse::<u8>().unwrap_or(7) % 24;
            let min = p[1].parse::<u8>().unwrap_or(0) % 60;
            let enabled = p[2] == "1";
            out.push(Alarm {
                hour,
                min,
                enabled,
                label: p[3].to_string(),
                last_fired_min: -1,
            });
        }
    }
    if out.is_empty() {
        out.push(Alarm { hour: 7, min: 0, enabled: false, label: "Alarm 1".into(), last_fired_min: -1 });
    }
    out
}

fn save_alarms(alarms: &[Alarm]) {
    let p = alarms_path();
    if let Some(dir) = std::path::Path::new(&p).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut s = String::new();
    for a in alarms {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            a.hour,
            a.min,
            if a.enabled { 1 } else { 0 },
            a.label.replace('\t', " ")
        ));
    }
    let _ = fs::write(p, s);
}

#[allow(deprecated)]
fn current_hm() -> (u8, u8) {
    unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour as u8, tm.tm_min as u8)
    }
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
    let mut alarms = load_alarms();
    let mut sel: usize = 0;
    let mut ringing_msg = String::new();

    // Timer state
    let mut timer_secs: i32 = 300; // default 5 min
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
                haptic(250);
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
            let (ch, cm) = current_hm();
            let cur_min = (ch as i32) * 60 + (cm as i32);
            for a in &mut alarms {
                if a.enabled && a.hour == ch && a.min == cm && a.last_fired_min != cur_min {
                    a.last_fired_min = cur_min;
                    ringing_msg = format!("Alarm {:02}:{:02} — {}", a.hour, a.min, a.label);
                    haptic(300);
                    ui_sound_if(true, 1);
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
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                    if !ringing_msg.is_empty() && matches!(act, KeyAction::Enter | KeyAction::Back) {
                        ringing_msg.clear();
                        dirty = true;
                        continue;
                    }
                    match act {
                        KeyAction::SoftLeft => {
                            tab = match tab {
                                ClockTab::Alarms => ClockTab::Stopwatch,
                                ClockTab::Timer => ClockTab::Alarms,
                                ClockTab::Stopwatch => ClockTab::Timer,
                            };
                            dirty = true;
                        }
                        KeyAction::SoftRight | KeyAction::Tab => {
                            tab = match tab {
                                ClockTab::Alarms => ClockTab::Timer,
                                ClockTab::Timer => ClockTab::Stopwatch,
                                ClockTab::Stopwatch => ClockTab::Alarms,
                            };
                            dirty = true;
                        }
                        KeyAction::Back | KeyAction::Home => {
                            sway_cmd("workspace number 1");
                        }
                        _ => match tab {
                            ClockTab::Alarms => match act {
                                KeyAction::Up => {
                                    sel = sel.saturating_sub(1);
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    if sel + 1 < alarms.len() {
                                        sel += 1;
                                    }
                                    dirty = true;
                                }
                                KeyAction::Left => {
                                    if let Some(a) = alarms.get_mut(sel) {
                                        let m = (a.hour as i32) * 60 + (a.min as i32) - 5;
                                        let m = (m + 1440) % 1440;
                                        a.hour = (m / 60) as u8;
                                        a.min = (m % 60) as u8;
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                                KeyAction::Right => {
                                    if let Some(a) = alarms.get_mut(sel) {
                                        let m = ((a.hour as i32) * 60 + (a.min as i32) + 5) % 1440;
                                        a.hour = (m / 60) as u8;
                                        a.min = (m % 60) as u8;
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                                KeyAction::Enter => {
                                    if let Some(a) = alarms.get_mut(sel) {
                                        a.enabled = !a.enabled;
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                                KeyAction::Char('+') | KeyAction::Char('*') => {
                                    if alarms.len() < 6 {
                                        alarms.push(Alarm {
                                            hour: 9,
                                            min: 0,
                                            enabled: true,
                                            label: format!("Alarm {}", alarms.len() + 1),
                                            last_fired_min: -1,
                                        });
                                        sel = alarms.len() - 1;
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                                KeyAction::Backspace => {
                                    if alarms.len() > 1 && sel < alarms.len() {
                                        alarms.remove(sel);
                                        if sel >= alarms.len() {
                                            sel = alarms.len() - 1;
                                        }
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                                _ => {}
                            },
                            ClockTab::Timer => match act {
                                KeyAction::Up | KeyAction::Right => {
                                    if !timer_running {
                                        timer_secs = (timer_secs + 60).min(3600);
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                        dirty = true;
                                    }
                                }
                                KeyAction::Down | KeyAction::Left => {
                                    if !timer_running {
                                        timer_secs = (timer_secs - 60).max(10);
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                        dirty = true;
                                    }
                                }
                                KeyAction::Enter => {
                                    timer_running = !timer_running;
                                    timer_last = Instant::now();
                                    dirty = true;
                                }
                                KeyAction::Backspace => {
                                    timer_running = false;
                                    timer_rem_ms = (timer_secs as i64) * 1000;
                                    dirty = true;
                                }
                                _ => {}
                            },
                            ClockTab::Stopwatch => match act {
                                KeyAction::Enter => {
                                    sw_running = !sw_running;
                                    sw_last = Instant::now();
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    if sw_ms > 0 && sw_laps.len() < 5 {
                                        let m = sw_ms / 60_000;
                                        let s = (sw_ms / 1000) % 60;
                                        let cs = (sw_ms % 1000) / 10;
                                        sw_laps.insert(0, format!("Lap {}: {:02}:{:02}.{:02}", sw_laps.len() + 1, m, s, cs));
                                        dirty = true;
                                    }
                                }
                                KeyAction::Backspace | KeyAction::Left => {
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
                        dirty = true;
                        continue;
                    }
                    if y < 52.0 {
                        if x < 88.0 {
                            sway_cmd("workspace number 1");
                        } else if x >= w - 90.0 && tab == ClockTab::Alarms && alarms.len() < 6 {
                            alarms.push(Alarm {
                                hour: 9,
                                min: 0,
                                enabled: true,
                                label: format!("Alarm {}", alarms.len() + 1),
                                last_fired_min: -1,
                            });
                            sel = alarms.len() - 1;
                            save_alarms(&alarms);
                            dirty = true;
                        }
                    } else if y < 96.0 {
                        let tw = (w - 24.0) / 3.0;
                        tab = if x < 12.0 + tw {
                            ClockTab::Alarms
                        } else if x < 12.0 + tw * 2.0 {
                            ClockTab::Timer
                        } else {
                            ClockTab::Stopwatch
                        };
                        dirty = true;
                    } else {
                        match tab {
                            ClockTab::Alarms => {
                                let row_h = 62.0;
                                if y >= 156.0 {
                                    let idx = ((y - 156.0) / row_h) as usize;
                                    if let Some(a) = alarms.get_mut(idx) {
                                        sel = idx;
                                        if x < 92.0 {
                                            let m = ((a.hour as i32) * 60 + (a.min as i32) - 5 + 1440) % 1440;
                                            a.hour = (m / 60) as u8;
                                            a.min = (m % 60) as u8;
                                        } else if x > w - 100.0 {
                                            a.enabled = !a.enabled;
                                        } else if x > w - 180.0 {
                                            let m = ((a.hour as i32) * 60 + (a.min as i32) + 5) % 1440;
                                            a.hour = (m / 60) as u8;
                                            a.min = (m % 60) as u8;
                                        } else {
                                            a.enabled = !a.enabled;
                                        }
                                        save_alarms(&alarms);
                                        dirty = true;
                                    }
                                }
                            }
                            ClockTab::Timer => {
                                if y >= 250.0 && y < 304.0 {
                                    let presets = [60, 180, 300, 600];
                                    let pw = (w - 24.0) / 4.0;
                                    let idx = (((x - 12.0) / pw) as usize).min(3);
                                    timer_running = false;
                                    timer_secs = presets[idx];
                                    timer_rem_ms = (timer_secs as i64) * 1000;
                                    dirty = true;
                                } else if y >= 324.0 && y < 386.0 {
                                    if x < w * 0.5 {
                                        timer_running = !timer_running;
                                        timer_last = Instant::now();
                                    } else {
                                        timer_running = false;
                                        timer_rem_ms = (timer_secs as i64) * 1000;
                                    }
                                    dirty = true;
                                }
                            }
                            ClockTab::Stopwatch => {
                                if y >= 260.0 && y < 322.0 {
                                    if x < w * 0.36 {
                                        sw_running = !sw_running;
                                        sw_last = Instant::now();
                                    } else if x < w * 0.68 {
                                        if sw_ms > 0 && sw_laps.len() < 5 {
                                            let m = sw_ms / 60_000;
                                            let s = (sw_ms / 1000) % 60;
                                            let cs = (sw_ms % 1000) / 10;
                                            sw_laps.insert(0, format!("Lap {}: {:02}:{:02}.{:02}", sw_laps.len() + 1, m, s, cs));
                                        }
                                    } else {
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
                &alarms,
                sel,
                timer_rem_ms,
                timer_running,
                sw_ms,
                sw_running,
                &sw_laps,
                &ringing_msg,
                w,
                h,
            );
            win.present(&canvas);
            dirty = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_clock(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    tab: ClockTab,
    alarms: &[Alarm],
    sel: usize,
    timer_rem_ms: i64,
    timer_running: bool,
    sw_ms: u64,
    sw_running: bool,
    sw_laps: &[String],
    ringing_msg: &str,
    w: f32,
    h: f32,
) {
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 76.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Home", 48.0, 31.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, "Clock", w * 0.5, 32.0, 18.0, true, th.accent);
    if tab == ClockTab::Alarms {
        c.fill_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, th.accent);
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
        c.fill_rrect(tx, 58.0, tw, 34.0, th.radius_sm, if act { th.accent } else { th.surface });
        c.stroke_rrect(tx, 58.0, tw, 34.0, th.radius_sm, 1.0, if act { th.accent } else { th.border });
        c.draw_text_centered(fonts, lbl, tx + tw * 0.5, 80.0, 13.0, true, if act { th.accent_fg } else { th.text });
    }

    if !ringing_msg.is_empty() {
        c.fill_rrect(16.0, 140.0, w - 32.0, 140.0, th.radius, th.accent);
        c.draw_text_centered(fonts, ringing_msg, w * 0.5, 200.0, 19.0, true, th.accent_fg);
        c.draw_text_centered(fonts, "Press OK or Tap to Dismiss", w * 0.5, 244.0, 14.0, true, th.accent_fg);
        return;
    }

    match tab {
        ClockTab::Alarms => {
            let (ts, ds) = local_time_date_fmt(prefs.clock_24h);
            c.draw_text_centered(fonts, &format!("{}  —  {}", ts, ds), w * 0.5, 132.0, 17.0, true, th.text);
            for (i, a) in alarms.iter().enumerate() {
                let ry = 156.0 + (i as f32) * 62.0;
                let is_sel = i == sel;
                c.fill_rrect(14.0, ry, w - 28.0, 54.0, th.radius, if is_sel { th.surface_hi } else { th.surface });
                c.stroke_rrect(14.0, ry, w - 28.0, 54.0, th.radius, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });
                c.draw_text(fonts, &format!("{:02}:{:02}", a.hour, a.min), 28.0, ry + 34.0, 22.0, true, if a.enabled { th.accent } else { th.muted });
                c.draw_text(fonts, &a.label, 118.0, ry + 32.0, 14.0, false, th.text);
                c.fill_rrect(w - 94.0, ry + 11.0, 68.0, 32.0, th.radius_sm, if a.enabled { th.ok } else { th.bg });
                c.draw_text_centered(fonts, if a.enabled { "ON" } else { "OFF" }, w - 60.0, ry + 32.0, 13.0, true, if a.enabled { Rgba(10, 14, 20, 255) } else { th.muted });
            }
            c.draw_text_centered(fonts, "L/R: +/-5m  |  OK: ON/OFF  |  Del: Remove", w * 0.5, h - 18.0, 11.5, false, th.muted);
        }
        ClockTab::Timer => {
            let secs = (timer_rem_ms + 999) / 1000;
            let m = secs / 60;
            let s = secs % 60;
            c.fill_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, th.surface);
            c.stroke_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, 2.0, if timer_running { th.ok } else { th.accent });
            c.draw_text_centered(fonts, &format!("{:02}:{:02}", m, s), w * 0.5, 192.0, 48.0, true, th.text);

            let pw = (w - 42.0) / 4.0;
            for (i, lbl) in ["1m", "3m", "5m", "10m"].iter().enumerate() {
                let px = 12.0 + (i as f32) * (pw + 6.0);
                c.fill_rrect(px, 250.0, pw, 46.0, th.radius_sm, th.surface_hi);
                c.stroke_rrect(px, 250.0, pw, 46.0, th.radius_sm, 1.0, th.border);
                c.draw_text_centered(fonts, lbl, px + pw * 0.5, 279.0, 15.0, true, th.accent);
            }

            let bw = (w - 36.0) * 0.5;
            c.fill_rrect(12.0, 324.0, bw, 56.0, th.radius, if timer_running { th.danger } else { th.ok });
            c.draw_text_centered(fonts, if timer_running { "Pause" } else { "Start" }, 12.0 + bw * 0.5, 358.0, 17.0, true, th.accent_fg);
            c.fill_rrect(24.0 + bw, 324.0, bw, 56.0, th.radius, th.surface_hi);
            c.draw_text_centered(fonts, "Reset", 24.0 + bw * 1.5, 358.0, 17.0, true, th.text);
            c.draw_text_centered(fonts, "Up/Down: +/-1 min  |  OK: Start/Pause  |  Del: Reset", w * 0.5, h - 18.0, 11.5, false, th.muted);
        }
        ClockTab::Stopwatch => {
            let m = sw_ms / 60_000;
            let s = (sw_ms / 1000) % 60;
            let cs = (sw_ms % 1000) / 10;
            c.fill_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, th.surface);
            c.stroke_rrect(24.0, 126.0, w - 48.0, 100.0, th.radius, 2.0, if sw_running { th.ok } else { th.info });
            c.draw_text_centered(fonts, &format!("{:02}:{:02}.{:02}", m, s, cs), w * 0.5, 192.0, 44.0, true, th.text);

            let bw = (w - 40.0) / 3.0;
            c.fill_rrect(12.0, 260.0, bw, 54.0, th.radius, if sw_running { th.danger } else { th.ok });
            c.draw_text_centered(fonts, if sw_running { "Stop" } else { "Start" }, 12.0 + bw * 0.5, 293.0, 16.0, true, th.accent_fg);
            c.fill_rrect(20.0 + bw, 260.0, bw, 54.0, th.radius, th.surface_hi);
            c.draw_text_centered(fonts, "Lap", 20.0 + bw * 1.5, 293.0, 16.0, true, th.accent);
            c.fill_rrect(28.0 + bw * 2.0, 260.0, bw, 54.0, th.radius, th.surface_hi);
            c.draw_text_centered(fonts, "Reset", 28.0 + bw * 2.5, 293.0, 16.0, true, th.text);

            for (i, lap) in sw_laps.iter().enumerate() {
                c.draw_text_centered(fonts, lap, w * 0.5, 348.0 + (i as f32) * 28.0, 14.5, true, th.text);
            }
            c.draw_text_centered(fonts, "OK: Start/Stop  |  Right: Lap  |  Del: Reset", w * 0.5, h - 18.0, 11.5, false, th.muted);
        }
    }
}
