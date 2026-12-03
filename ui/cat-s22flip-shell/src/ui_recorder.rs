//! Native Rust Voice Recorder App for Cat S22 Flip (`--recorder`, WS 20)
//! Records real hardware microphone audio via PipeWire (`pw-record`) to ~/Recordings/*.wav
//! and plays back via `pw-play` / `mpv`.

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic_if, local_ymd_hm, take_app_ipc, ui_sound_if,
};
use crate::theme::Prefs;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct RecItem {
    path: PathBuf,
    name: String,
    size_kb: u64,
}

fn rec_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let d = PathBuf::from(format!("{}/Recordings", home));
    let _ = fs::create_dir_all(&d);
    d
}

fn load_recordings() -> Vec<RecItem> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(rec_dir()) {
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
        for e in entries {
            let p = e.path();
            if p.is_file() {
                let name = e.file_name().to_string_lossy().to_string();
                let low = name.to_ascii_lowercase();
                if low.ends_with(".wav") || low.ends_with(".ogg") || low.ends_with(".mp3") || low.ends_with(".flac") {
                    let size_kb = e.metadata().map(|m| (m.len() + 1023) / 1024).unwrap_or(0);
                    out.push(RecItem { path: p, name, size_kb });
                }
            }
        }
    }
    out
}

fn stop_child(ch: &mut Option<Child>) {
    if let Some(mut c) = ch.take() {
        let pid = c.id() as i32;
        unsafe {
            libc::kill(pid, libc::SIGINT);
        }
        std::thread::sleep(Duration::from_millis(120));
        let _ = c.kill();
        let _ = c.wait();
    }
}

pub fn run_recorder() {
    claim_single_instance("/tmp/cat-s22flip-recorder.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Voice Recorder".into(),
        app_id: "cat-s22flip-recorder".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut recs = load_recordings();
    let mut sel: usize = 0;
    let mut scroll: usize = 0;
    let mut focus_top = true; // true = Record/Stop button, false = recordings list
    let mut rec_proc: Option<Child> = None;
    let mut rec_start: Option<Instant> = None;
    let mut rec_path: Option<PathBuf> = None;
    let mut play_proc: Option<Child> = None;
    let mut playing_name = String::new();
    let mut status = "Ready — press OK or tap Record".to_string();
    let mut dirty = true;
    let mut last_tick = Instant::now();

    loop {
        let poll_ms = if rec_proc.is_some() || play_proc.is_some() { 100 } else { 200 };
        let events = win.poll_events(poll_ms);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("recorder") {
            if cmd == "back" {
                if rec_proc.is_some() {
                    stop_child(&mut rec_proc);
                    rec_start = None;
                    recs = load_recordings();
                    status = "Recording saved!".into();
                    dirty = true;
                } else if play_proc.is_some() {
                    stop_child(&mut play_proc);
                    playing_name.clear();
                    status = "Playback stopped".into();
                    dirty = true;
                } else {
                    sway_cmd("workspace number 1");
                }
            }
        }

        // Check if playback finished naturally
        if let Some(ch) = play_proc.as_mut() {
            if let Ok(Some(_)) = ch.try_wait() {
                play_proc = None;
                playing_name.clear();
                status = "Playback finished".into();
                dirty = true;
            }
        }

        if last_tick.elapsed() >= Duration::from_millis(250) {
            last_tick = Instant::now();
            if rec_proc.is_some() {
                dirty = true;
            }
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                fonts.reload_if_changed(prefs.font_style);
                dirty = true;
            }
        }

        let start_stop_rec = |rec_proc: &mut Option<Child>,
                              rec_start: &mut Option<Instant>,
                              rec_path: &mut Option<PathBuf>,
                              play_proc: &mut Option<Child>,
                              playing_name: &mut String,
                              recs: &mut Vec<RecItem>,
                              status: &mut String| {
            if rec_proc.is_some() {
                stop_child(rec_proc);
                *rec_start = None;
                let saved = rec_path
                    .take()
                    .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
                    .unwrap_or_else(|| "clip.wav".into());
                *recs = load_recordings();
                *status = format!("Saved {}", saved);
            } else {
                stop_child(play_proc);
                playing_name.clear();
                let (y, mo, d, hh, mm) = local_ymd_hm();
                let ss = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|t| t.as_secs() % 60)
                    .unwrap_or(0);
                let out_path = rec_dir().join(format!(
                    "rec_{:04}{:02}{:02}_{:02}{:02}{:02}.wav",
                    y, mo, d, hh, mm, ss
                ));
                let child = Command::new("pw-record")
                    .args([
                        "--rate",
                        "44100",
                        "--channels",
                        "1",
                        &out_path.to_string_lossy(),
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .or_else(|_| {
                        Command::new("arecord")
                            .args(["-f", "S16_LE", "-r", "44100", "-c", "1", &out_path.to_string_lossy()])
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()
                    });
                match child {
                    Ok(c) => {
                        *rec_proc = Some(c);
                        *rec_start = Some(Instant::now());
                        *rec_path = Some(out_path);
                        *status = "Recording audio...".into();
                    }
                    Err(e) => {
                        *status = format!("Record failed: {}", e);
                    }
                }
            }
        };

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    recs = load_recordings();
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 14);
                    ui_sound_if(prefs.ui_sounds, 0);
                    match act {
                        KeyAction::Home => {
                            stop_child(&mut rec_proc);
                            stop_child(&mut play_proc);
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::Back => {
                            if rec_proc.is_some() {
                                start_stop_rec(
                                    &mut rec_proc,
                                    &mut rec_start,
                                    &mut rec_path,
                                    &mut play_proc,
                                    &mut playing_name,
                                    &mut recs,
                                    &mut status,
                                );
                            } else if play_proc.is_some() {
                                stop_child(&mut play_proc);
                                playing_name.clear();
                                status = "Stopped".into();
                            } else {
                                sway_cmd("workspace number 1");
                            }
                        }
                        KeyAction::Up => {
                            if !focus_top {
                                if sel > 0 {
                                    sel -= 1;
                                    if sel < scroll {
                                        scroll = sel;
                                    }
                                } else {
                                    focus_top = true;
                                }
                            }
                        }
                        KeyAction::Down => {
                            if focus_top && !recs.is_empty() {
                                focus_top = false;
                            } else if !focus_top && sel + 1 < recs.len() {
                                sel += 1;
                                if sel >= scroll + 5 {
                                    scroll = sel - 4;
                                }
                            }
                        }
                        KeyAction::Enter => {
                            if focus_top {
                                start_stop_rec(
                                    &mut rec_proc,
                                    &mut rec_start,
                                    &mut rec_path,
                                    &mut play_proc,
                                    &mut playing_name,
                                    &mut recs,
                                    &mut status,
                                );
                            } else if let Some(item) = recs.get(sel) {
                                if play_proc.is_some() && playing_name == item.name {
                                    stop_child(&mut play_proc);
                                    playing_name.clear();
                                    status = "Stopped".into();
                                } else {
                                    stop_child(&mut rec_proc);
                                    rec_start = None;
                                    stop_child(&mut play_proc);
                                    let pstr = item.path.to_string_lossy().to_string();
                                    let ch = Command::new("pw-play")
                                        .arg(&pstr)
                                        .stdin(Stdio::null())
                                        .stdout(Stdio::null())
                                        .stderr(Stdio::null())
                                        .spawn()
                                        .or_else(|_| {
                                            Command::new("mpv")
                                                .args(["--no-video", "--really-quiet", &pstr])
                                                .stdin(Stdio::null())
                                                .stdout(Stdio::null())
                                                .stderr(Stdio::null())
                                                .spawn()
                                        });
                                    if let Ok(c) = ch {
                                        play_proc = Some(c);
                                        playing_name = item.name.clone();
                                        status = format!("Playing {}", item.name);
                                    }
                                }
                            }
                        }
                        KeyAction::Backspace => {
                            if !focus_top {
                                if let Some(item) = recs.get(sel) {
                                    if playing_name == item.name {
                                        stop_child(&mut play_proc);
                                        playing_name.clear();
                                    }
                                    let _ = fs::remove_file(&item.path);
                                    recs = load_recordings();
                                    sel = sel.min(recs.len().saturating_sub(1));
                                    if recs.is_empty() {
                                        focus_top = true;
                                    }
                                    status = "Recording deleted".into();
                                }
                            }
                        }
                        _ => {}
                    }
                    dirty = true;
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 16);
                    if y < 52.0 && x < 92.0 {
                        stop_child(&mut rec_proc);
                        stop_child(&mut play_proc);
                        sway_cmd("workspace number 1");
                    } else if y >= 72.0 && y < 228.0 {
                        focus_top = true;
                        start_stop_rec(
                            &mut rec_proc,
                            &mut rec_start,
                            &mut rec_path,
                            &mut play_proc,
                            &mut playing_name,
                            &mut recs,
                            &mut status,
                        );
                    } else if y >= 254.0 && y < h - 30.0 {
                        let row = ((y - 254.0) / 58.0) as usize;
                        let idx = scroll + row;
                        if let Some(item) = recs.get(idx) {
                            focus_top = false;
                            sel = idx;
                            if x > w - 82.0 {
                                if playing_name == item.name {
                                    stop_child(&mut play_proc);
                                    playing_name.clear();
                                }
                                let _ = fs::remove_file(&item.path);
                                recs = load_recordings();
                                sel = sel.min(recs.len().saturating_sub(1));
                                status = "Recording deleted".into();
                            } else if play_proc.is_some() && playing_name == item.name {
                                stop_child(&mut play_proc);
                                playing_name.clear();
                                status = "Stopped".into();
                            } else {
                                stop_child(&mut rec_proc);
                                rec_start = None;
                                stop_child(&mut play_proc);
                                let pstr = item.path.to_string_lossy().to_string();
                                if let Ok(c) = Command::new("pw-play")
                                    .arg(&pstr)
                                    .stdin(Stdio::null())
                                    .stdout(Stdio::null())
                                    .stderr(Stdio::null())
                                    .spawn()
                                {
                                    play_proc = Some(c);
                                    playing_name = item.name.clone();
                                    status = format!("Playing {}", item.name);
                                }
                            }
                        }
                    }
                    dirty = true;
                }
                _ => {}
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(th.bg);

            // Header
            canvas.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
            canvas.fill_rect(0.0, 51.0, w, th.border_w, th.border);
            canvas.fill_rrect(10.0, 9.0, 84.0, 34.0, th.radius_sm, th.surface_hi);
            canvas.draw_text_centered(&mut fonts, "< Home", 52.0, 31.0, 12.5, true, th.text);
            canvas.draw_text_centered(&mut fonts, "Voice Recorder", w * 0.5, 32.0, 17.0, true, th.accent);

            // Recording deck card
            let recording = rec_proc.is_some();
            canvas.fill_rrect(16.0, 68.0, w - 32.0, 152.0, th.radius, th.surface);
            canvas.stroke_rrect(
                16.0,
                68.0,
                w - 32.0,
                152.0,
                th.radius,
                if focus_top { 2.5 } else { 1.2 },
                if recording { th.danger } else if focus_top { th.accent } else { th.border },
            );

            let elapsed_s = rec_start.map(|s| s.elapsed().as_secs()).unwrap_or(0);
            let ttxt = format!("{:02}:{:02}", elapsed_s / 60, elapsed_s % 60);
            canvas.draw_text_centered(
                &mut fonts,
                &ttxt,
                w * 0.5,
                116.0,
                36.0,
                true,
                if recording { th.danger } else { th.text },
            );

            // Big Record / Stop button
            canvas.fill_rrect(w * 0.5 - 92.0, 134.0, 184.0, 48.0, 24.0, if recording { th.danger } else { th.accent });
            canvas.draw_text_centered(
                &mut fonts,
                if recording { "STOP RECORDING" } else { "START RECORD" },
                w * 0.5,
                163.0,
                14.5,
                true,
                if recording { Rgba(255, 255, 255, 255) } else { th.accent_fg },
            );
            canvas.draw_text_centered(&mut fonts, &status, w * 0.5, 206.0, 11.5, true, th.muted);

            // Recordings list
            canvas.draw_text(
                &mut fonts,
                &format!("Saved Recordings ({}) — ~/Recordings", recs.len()),
                18.0,
                244.0,
                12.0,
                true,
                th.muted,
            );

            if recs.is_empty() {
                canvas.draw_text_centered(&mut fonts, "No recordings yet", w * 0.5, 340.0, 15.0, true, th.muted);
                canvas.draw_text_centered(&mut fonts, "Recordings can also be picked as Alarm Tones!", w * 0.5, 368.0, 11.5, false, th.muted);
            } else {
                for (vi, item) in recs.iter().skip(scroll).take(5).enumerate() {
                    let idx = scroll + vi;
                    let ry = 254.0 + (vi as f32) * 58.0;
                    let is_sel = !focus_top && idx == sel;
                    let is_play = play_proc.is_some() && playing_name == item.name;
                    canvas.fill_rrect(14.0, ry, w - 28.0, 52.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
                    canvas.stroke_rrect(
                        14.0,
                        ry,
                        w - 28.0,
                        52.0,
                        th.radius_sm,
                        if is_sel { 2.5 } else { 1.0 },
                        if is_play { th.ok } else if is_sel { th.accent } else { th.border },
                    );
                    let badge = if is_play { "STOP" } else { "PLAY" };
                    canvas.draw_text(&mut fonts, badge, 24.0, ry + 31.0, 12.0, true, if is_play { th.ok } else { th.accent });
                    let short: String = item.name.chars().take(24).collect();
                    canvas.draw_text(&mut fonts, &short, 74.0, ry + 24.0, 13.0, true, th.text);
                    canvas.draw_text(&mut fonts, &format!("{} KB", item.size_kb), 74.0, ry + 42.0, 11.0, false, th.muted);

                    canvas.fill_rrect(w - 76.0, ry + 11.0, 54.0, 30.0, 6.0, th.danger_dim);
                    canvas.draw_text_centered(&mut fonts, "Del", w - 49.0, ry + 30.0, 11.5, true, th.danger);
                }
            }

            canvas.draw_text_centered(&mut fonts, "Up/Down: Browse  |  OK: Record / Play  |  C: Delete", w * 0.5, h - 14.0, 10.8, false, th.muted);

            win.present(&canvas);
            dirty = false;
        }
    }

    stop_child(&mut rec_proc);
    stop_child(&mut play_proc);
}
