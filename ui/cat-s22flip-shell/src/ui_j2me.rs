//! Native Wayland frontend & game library for FreeJ2ME-Plus
//!
//! Powered by TASEmulators/freej2me-plus (https://github.com/TASEmulators/freej2me-plus),
//! licensed under the GNU General Public License v3.0 or later (GPL-3.0-or-later).
//!
//! Speaks directly to `freej2me_plus-lr.jar` over stdin/stdout pipes:
//! - Crisp pixel scaling onto the Cat S22 Flip 480x640 DSI-1 display
//! - 1:1 physical 5x5 keypad mapping (0-9, *, #, D-pad, OK, SoftLeft, SoftRight, CLR)
//!   with automatic `dial` raw-digit keypad mode while playing
//! - Direct touchscreen pointer forwarding & hardware vibration (`tremor`)
//! - Native Java Sound (MIDI / PCM / MP3) output through PipeWire/ALSA

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic_if, set_input_mode_req, take_app_ipc,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

const FREEJ2ME_JAR: &str = "/usr/local/share/freej2me/freej2me_plus-lr.jar";
const J2ME_INGAME_FLAG: &str = "/tmp/cat-s22flip-j2me.ingame";

fn enter_game_mode(win: &WaylandWindow) {
    let _ = fs::write(J2ME_INGAME_FLAG, "1\n");
    set_input_mode_req("game");
    win.set_fullscreen(true);
    sway_cmd("[app_id=cat-s22flip-j2me] fullscreen enable");
}

fn leave_game_mode(win: &WaylandWindow) {
    let _ = fs::remove_file(J2ME_INGAME_FLAG);
    win.set_fullscreen(false);
    sway_cmd("[app_id=cat-s22flip-j2me] fullscreen disable");
    set_input_mode_req("abc");
}

const RESOLUTIONS: [(u32, u32); 4] = [(240, 320), (176, 220), (128, 160), (360, 640)];
const PHONE_TYPES: [(u32, &str); 3] = [(0, "Standard"), (6, "Nokia"), (2, "Motorola")];

#[derive(Clone)]
struct JarGame {
    path: PathBuf,
    name: String,
    size: u64,
}

struct FrameShared {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
    ready: bool,
    status: String,
    exited: bool,
}

struct J2meSession {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<ChildStdin>>,
    frame: Arc<Mutex<FrameShared>>,
    stop: Arc<AtomicBool>,
    game_name: String,
}

impl J2meSession {
    fn start(
        jar_path: &Path,
        res_w: u32,
        res_h: u32,
        phone_id: u32,
        fps: u32,
        sound: bool,
        haptics: bool,
    ) -> Result<Self, String> {
        if !Path::new(FREEJ2ME_JAR).is_file() {
            return Err("freej2me_plus-lr.jar not installed".into());
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        let data_dir = format!("{}/.local/share/freej2me/", home);
        let _ = fs::create_dir_all(&data_dir);

        let mut child = Command::new("java")
            .args([
                "-Djava.awt.headless=true",
                "-Dfile.encoding=ISO_8859_1",
                "-Xmx256m",
                "-jar",
                FREEJ2ME_JAR,
                &res_w.to_string(),
                &res_h.to_string(),
                &fps.to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to start Java: {}", e))?;

        let stdin = child.stdin.take().ok_or("stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("stdout unavailable")?;

        let child_arc = Arc::new(Mutex::new(child));
        let stdin_arc = Arc::new(Mutex::new(stdin));
        let stop = Arc::new(AtomicBool::new(false));
        let frame = Arc::new(Mutex::new(FrameShared {
            w: res_w,
            h: res_h,
            rgb: Vec::new(),
            ready: false,
            status: "Starting Java VM...".into(),
            exited: false,
        }));

        let jar_str = jar_path.to_string_lossy().to_string();
        let game_name = jar_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("J2ME Game")
            .to_string();

        let t_stdin = Arc::clone(&stdin_arc);
        let t_frame = Arc::clone(&frame);
        let t_stop = Arc::clone(&stop);

        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            // 1. Wait for "+READY\n" from FreeJ2ME-Plus
            let mut line = String::new();
            let mut got_ready = false;
            for _ in 0..200 {
                if t_stop.load(Ordering::Relaxed) {
                    return;
                }
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line.trim() == "+READY" {
                            got_ready = true;
                            break;
                        }
                    }
                }
            }
            if !got_ready {
                if let Ok(mut f) = t_frame.lock() {
                    f.status = "FreeJ2ME VM failed to initialize".into();
                    f.exited = true;
                }
                return;
            }

            if let Ok(mut f) = t_frame.lock() {
                f.status = "Loading MIDlet...".into();
            }

            // 2. Send save data path (case 11), settings (case 12), load jar (case 10), run (case 13)
            let send_blob = |op: u8, payload: &[u8]| -> bool {
                let len = payload.len() as u32;
                let hdr = [
                    op,
                    ((len >> 24) & 0xFF) as u8,
                    ((len >> 16) & 0xFF) as u8,
                    ((len >> 8) & 0xFF) as u8,
                    (len & 0xFF) as u8,
                ];
                if let Ok(mut w) = t_stdin.lock() {
                    w.write_all(&hdr).is_ok()
                        && w.write_all(payload).is_ok()
                        && w.flush().is_ok()
                } else {
                    false
                }
            };

            // Exact 44 tokens (indices 0..43) expected by FreeJ2ME-Plus Libretro.java:
            // [0]=tag [1]=w [2]=h [3]=rot [4]=phone [5]=fps [6]=sound [7..35]=29 zeros
            // [36]=3 (m3gperspcorrsubfactor) [37..41]=5 zeros [42]=1 (numsynths>=1!) [43]=0
            let opts = format!(
                "FJ2ME_LR_OPTS:|{}x{}|0|{}|{}|{}|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|0|3|0|0|0|0|0|1|0",
                res_w,
                res_h,
                phone_id,
                fps,
                if sound { 1 } else { 0 }
            );
            let encoded_jar = url_encode_path(&jar_str);

            // FreeJ2ME-Plus requires: 11 (data_dir) -> 10 (load jar) -> 12 (settings) -> 13 (run)
            if !send_blob(11, data_dir.as_bytes())
                || !send_blob(10, encoded_jar.as_bytes())
                || !send_blob(12, opts.as_bytes())
                || !send_blob(13, &[0u8])
            {
                if let Ok(mut f) = t_frame.lock() {
                    f.status = "Failed to send MIDlet command".into();
                    f.exited = true;
                }
                return;
            }

            // 3. Continuous frame pump
            let frame_period = Duration::from_millis((1000 / fps.max(15)) as u64);
            let mut hdr = [0u8; 16];
            let mut scratch: Vec<u8> = Vec::new();
            let req = [15u8, 0, 0, 0, 0];

            while !t_stop.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                {
                    let Ok(mut w) = t_stdin.lock() else { break };
                    if w.write_all(&req).is_err() || w.flush().is_err() {
                        break;
                    }
                }

                // Sync to 0xFE header byte
                let mut b = [0u8; 1];
                let mut synced = false;
                for _ in 0..4096 {
                    if reader.read_exact(&mut b).is_err() {
                        break;
                    }
                    if b[0] == 0xFE {
                        hdr[0] = 0xFE;
                        synced = true;
                        break;
                    }
                }
                if !synced || reader.read_exact(&mut hdr[1..16]).is_err() {
                    break;
                }

                let fw = ((hdr[1] as u32) << 8) | (hdr[2] as u32);
                let fh = ((hdr[3] as u32) << 8) | (hdr[4] as u32);
                let vib_ms = ((hdr[6] as u32) << 24)
                    | ((hdr[7] as u32) << 16)
                    | ((hdr[8] as u32) << 8)
                    | (hdr[9] as u32);

                if fw == 0 || fh == 0 || fw > 1024 || fh > 1024 {
                    break;
                }

                let need = (fw as usize) * (fh as usize) * 3;
                if scratch.len() != need {
                    scratch.resize(need, 0);
                }
                if reader.read_exact(&mut scratch).is_err() {
                    break;
                }

                if vib_ms > 0 {
                    haptic_if(haptics, vib_ms.clamp(15, 260));
                }

                if let Ok(mut f) = t_frame.lock() {
                    f.w = fw;
                    f.h = fh;
                    if f.rgb.len() != need {
                        f.rgb.resize(need, 0);
                    }
                    f.rgb.copy_from_slice(&scratch);
                    f.ready = true;
                    f.status.clear();
                }

                let elapsed = t0.elapsed();
                if elapsed < frame_period {
                    thread::sleep(frame_period - elapsed);
                }
            }

            if let Ok(mut f) = t_frame.lock() {
                f.exited = true;
            }
        });

        Ok(Self {
            child: child_arc,
            stdin: stdin_arc,
            frame,
            stop,
            game_name,
        })
    }

    fn send_key(&self, key_idx: u8, down: bool) {
        let pkt = [if down { 3u8 } else { 2u8 }, 0, 0, 0, key_idx];
        if let Ok(mut w) = self.stdin.lock() {
            let _ = w.write_all(&pkt);
            let _ = w.flush();
        }
    }

    fn send_pointer(&self, op: u8, x: u16, y: u16) {
        let pkt = [
            op,
            ((x >> 8) & 0xFF) as u8,
            (x & 0xFF) as u8,
            ((y >> 8) & 0xFF) as u8,
            (y & 0xFF) as u8,
        ];
        if let Ok(mut w) = self.stdin.lock() {
            let _ = w.write_all(&pkt);
            let _ = w.flush();
        }
    }

    fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut ch) = self.child.lock() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }
}

impl Drop for J2meSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn url_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn map_j2me_key(act: KeyAction) -> Option<u8> {
    match act {
        KeyAction::Up => Some(0),
        KeyAction::Down => Some(1),
        KeyAction::Left => Some(2),
        KeyAction::Right => Some(3),
        KeyAction::Enter => Some(7),                          // Fire / OK
        KeyAction::SoftLeft | KeyAction::Call => Some(9),     // Left Soft Key (NOKIA_SOFT1)
        KeyAction::SoftRight | KeyAction::Tab => Some(8),     // Right Soft Key (NOKIA_SOFT2)
        KeyAction::Backspace => Some(19),                     // Physical C / Clear (CLR)
        KeyAction::Char('0') => Some(6),
        KeyAction::Char('1') => Some(10),
        KeyAction::Char('2') => Some(14),
        KeyAction::Char('3') => Some(11),
        KeyAction::Char('4') => Some(15),
        KeyAction::Char('5') => Some(18),
        KeyAction::Char('6') => Some(16),
        KeyAction::Char('7') => Some(5),
        KeyAction::Char('8') => Some(17),
        KeyAction::Char('9') => Some(4),
        KeyAction::Char('*') => Some(12),
        KeyAction::Char('#') => Some(13),
        _ => None,
    }
}

fn scan_jar_games() -> Vec<JarGame> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into()));
    let mut dirs = vec![
        home.join("Storage/Games/J2ME"),
        home.join("Games/J2ME"),
        home.join("Downloads"),
        home.clone(),
        PathBuf::from("/media/sdcard/J2ME"),
        PathBuf::from("/media/sdcard/Games/J2ME"),
        PathBuf::from("/media/sdcard"),
    ];
    if let Ok(sd_rd) = fs::read_dir("/media/sdcard") {
        for e in sd_rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p.join("J2ME"));
                dirs.push(p.join("j2me"));
                dirs.push(p.join("Games/J2ME"));
                dirs.push(p);
            }
        }
    }
    let _ = fs::create_dir_all(home.join("Games/J2ME"));
    if home.join("Storage").is_dir() {
        let _ = fs::create_dir_all(home.join("Storage/Games/J2ME"));
    }

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("jar"))
                .unwrap_or(false)
            {
                if seen.insert(p.clone()) {
                    let name = p
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Game")
                        .to_string();
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push(JarGame { path: p, name, size });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

fn fmt_size(b: u64) -> String {
    if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{} KB", (b + 512) / 1024)
    } else {
        format!("{} B", b)
    }
}

pub fn run_j2me(initial_jar: Option<String>) {
    claim_single_instance("/tmp/cat-s22flip-j2me.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "FreeJ2ME-Plus".into(),
        app_id: "cat-s22flip-j2me".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let mut games = scan_jar_games();
    // Focus index: 0..4 = 2x2 config pills (0:Screen, 1:Sound, 2:FPS, 3:Phone),
    // 4 + i = games[i]. Default to first game if present, else Screen pill (0).
    let mut focus_idx: usize = if games.is_empty() { 0 } else { 4 };
    let mut scroll: usize = 0;
    let mut res_idx: usize = 0; // 240x320 default (exact 2x on 480x640!)
    let mut phone_idx: usize = 0;
    let mut fps_60 = true;
    let mut sound_on = true;
    let mut status_msg = String::new();
    let mut session: Option<J2meSession> = None;
    let mut ipc_release_key: Option<(u8, Instant)> = None;
    let mut pointer_down = false;
    let mut dirty = true;
    let mut last_pref_check = Instant::now();

    if let Some(p) = initial_jar {
        let pb = PathBuf::from(&p);
        if pb.is_file() {
            let (rw, rh) = RESOLUTIONS[res_idx];
            match J2meSession::start(
                &pb,
                rw,
                rh,
                PHONE_TYPES[phone_idx].0,
                if fps_60 { 60 } else { 30 },
                sound_on,
                prefs.haptics,
            ) {
                Ok(sess) => {
                    enter_game_mode(&win);
                    session = Some(sess);
                }
                Err(e) => status_msg = e,
            }
        }
    }

    loop {
        let poll_ms = if session.is_some() { 16 } else { 120 };
        let events = win.poll_events(poll_ms);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        // True fullscreen viewport (no bottom L-Soft/OK/R-Soft/Exit bar; top bar hidden by Sway fullscreen)
        let vp_h = h.max(160.0);

        // Auto-release timed IPC softkeys (Green Call = L-Soft, Red Hang-up = R-Soft)
        if let Some((k, until)) = ipc_release_key {
            if Instant::now() >= until {
                if let Some(sess) = &session {
                    sess.send_key(k, false);
                }
                ipc_release_key = None;
            }
        }

        // Compute active game display rect for touch pointer translation
        let calc_vp = |fw: u32, fh: u32| -> (i32, i32, i32, i32) {
            let scale = (w / fw.max(1) as f32).min(vp_h / fh.max(1) as f32);
            let dw = (fw as f32 * scale).round() as i32;
            let dh = (fh as f32 * scale).round() as i32;
            let dx = ((w as i32) - dw) / 2;
            let dy = ((vp_h as i32) - dh) / 2;
            (dx, dy, dw, dh)
        };

        if let Some(cmd) = take_app_ipc("j2me") {
            match cmd.as_str() {
                "back" => {
                    if session.is_some() {
                        session = None;
                        ipc_release_key = None;
                        leave_game_mode(&win);
                        games = scan_jar_games();
                        dirty = true;
                    } else {
                        sway_cmd("workspace number 1");
                    }
                }
                "softleft" => {
                    if let Some(sess) = &session {
                        if let Some((prev_k, _)) = ipc_release_key.take() {
                            sess.send_key(prev_k, false);
                        }
                        sess.send_key(9, true); // NOKIA_SOFT1 (L-Soft)
                        ipc_release_key = Some((9, Instant::now() + Duration::from_millis(90)));
                    }
                }
                "softright" => {
                    if let Some(sess) = &session {
                        if let Some((prev_k, _)) = ipc_release_key.take() {
                            sess.send_key(prev_k, false);
                        }
                        sess.send_key(8, true); // NOKIA_SOFT2 (R-Soft)
                        ipc_release_key = Some((8, Instant::now() + Duration::from_millis(90)));
                    }
                }
                _ => {}
            }
        }

        if let Some(sess) = &session {
            if sess.frame.lock().map(|f| f.exited).unwrap_or(false) {
                status_msg = sess
                    .frame
                    .lock()
                    .map(|f| f.status.clone())
                    .unwrap_or_default();
                if status_msg.is_empty() {
                    status_msg = format!("{} exited", sess.game_name);
                }
                session = None;
                ipc_release_key = None;
                leave_game_mode(&win);
                dirty = true;
            }
        }

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    if session.is_some() {
                        enter_game_mode(&win);
                    } else {
                        leave_game_mode(&win);
                        games = scan_jar_games();
                    }
                    dirty = true;
                }
                InputEvent::FocusLost => {
                    if session.is_some() {
                        let _ = fs::remove_file(J2ME_INGAME_FLAG);
                        set_input_mode_req("abc");
                    }
                }
                InputEvent::Key(act) => {
                    if let Some(sess) = &session {
                        match act {
                            KeyAction::Back => {
                                session = None;
                                ipc_release_key = None;
                                leave_game_mode(&win);
                                dirty = true;
                            }
                            KeyAction::Home => {
                                let _ = fs::remove_file(J2ME_INGAME_FLAG);
                                sway_cmd("fullscreen disable");
                                set_input_mode_req("abc");
                                sway_cmd("workspace number 1");
                            }
                            other => {
                                if let Some(k) = map_j2me_key(other) {
                                    sess.send_key(k, true);
                                }
                            }
                        }
                    } else {
                        haptic_if(prefs.haptics, 12);
                        let list_top = 150.0;
                        let row_h = 56.0;
                        let vis_rows = (((h - list_top - 48.0) / row_h).floor() as usize).max(1);
                        let sync_scroll = |fi: usize, sc: &mut usize| {
                            if fi >= 4 {
                                let gi = fi - 4;
                                if gi < *sc {
                                    *sc = gi;
                                } else if gi >= *sc + vis_rows {
                                    *sc = gi + 1 - vis_rows;
                                }
                            }
                        };
                        match act {
                            KeyAction::Up => {
                                focus_idx = match focus_idx {
                                    0 => {
                                        if games.is_empty() { 2 } else { 4 + games.len() - 1 }
                                    }
                                    1 => {
                                        if games.is_empty() { 3 } else { 4 + games.len() - 1 }
                                    }
                                    2 => 0,
                                    3 => 1,
                                    4 => 2,
                                    i => i - 1,
                                };
                                sync_scroll(focus_idx, &mut scroll);
                                dirty = true;
                            }
                            KeyAction::Down => {
                                focus_idx = match focus_idx {
                                    0 => 2,
                                    1 => 3,
                                    2 => if games.is_empty() { 0 } else { 4 },
                                    3 => if games.is_empty() { 1 } else { 4 },
                                    i => {
                                        let gi = i - 4;
                                        if gi + 1 < games.len() { i + 1 } else { 0 }
                                    }
                                };
                                sync_scroll(focus_idx, &mut scroll);
                                dirty = true;
                            }
                            KeyAction::Left => {
                                focus_idx = match focus_idx {
                                    0 => 1,
                                    1 => 0,
                                    2 => 3,
                                    3 => 2,
                                    _ => 0,
                                };
                                dirty = true;
                            }
                            KeyAction::Right => {
                                focus_idx = match focus_idx {
                                    0 => 1,
                                    1 => 0,
                                    2 => 3,
                                    3 => 2,
                                    _ => 1,
                                };
                                dirty = true;
                            }
                            KeyAction::Enter => match focus_idx {
                                0 => {
                                    res_idx = (res_idx + 1) % RESOLUTIONS.len();
                                    dirty = true;
                                }
                                1 => {
                                    sound_on = !sound_on;
                                    dirty = true;
                                }
                                2 => {
                                    fps_60 = !fps_60;
                                    dirty = true;
                                }
                                3 => {
                                    phone_idx = (phone_idx + 1) % PHONE_TYPES.len();
                                    dirty = true;
                                }
                                i => {
                                    if let Some(g) = games.get(i - 4).cloned() {
                                        let (rw, rh) = RESOLUTIONS[res_idx];
                                        status_msg.clear();
                                        match J2meSession::start(
                                            &g.path,
                                            rw,
                                            rh,
                                            PHONE_TYPES[phone_idx].0,
                                            if fps_60 { 60 } else { 30 },
                                            sound_on,
                                            prefs.haptics,
                                        ) {
                                            Ok(sess) => {
                                                enter_game_mode(&win);
                                                session = Some(sess);
                                            }
                                            Err(e) => status_msg = e,
                                        }
                                        dirty = true;
                                    }
                                }
                            },
                            KeyAction::Back | KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                    }
                }
                InputEvent::KeyRelease(act) => {
                    if let Some(sess) = &session {
                        if let Some(k) = map_j2me_key(act) {
                            sess.send_key(k, false);
                        }
                    }
                }
                InputEvent::TouchDown(x, y) => {
                    if let Some(sess) = &session {
                        let (fw, fh) = sess.frame.lock().map(|f| (f.w, f.h)).unwrap_or((240, 320));
                        let (dx, dy, dw, dh) = calc_vp(fw, fh);
                        if dw > 0 && dh > 0 {
                            let jx = (((x - dx as f32) / dw as f32) * fw as f32).clamp(0.0, (fw - 1) as f32) as u16;
                            let jy = (((y - dy as f32) / dh as f32) * fh as f32).clamp(0.0, (fh - 1) as f32) as u16;
                            sess.send_pointer(5, jx, jy);
                            pointer_down = true;
                        }
                    }
                }
                InputEvent::TouchMove(x, y) => {
                    if pointer_down {
                        if let Some(sess) = &session {
                            let (fw, fh) = sess.frame.lock().map(|f| (f.w, f.h)).unwrap_or((240, 320));
                            let (dx, dy, dw, dh) = calc_vp(fw, fh);
                            if dw > 0 && dh > 0 {
                                let jx = (((x - dx as f32) / dw as f32) * fw as f32).clamp(0.0, (fw - 1) as f32) as u16;
                                let jy = (((y - dy as f32) / dh as f32) * fh as f32).clamp(0.0, (fh - 1) as f32) as u16;
                                sess.send_pointer(6, jx, jy);
                            }
                        }
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    if let Some(sess) = &session {
                        if pointer_down {
                            pointer_down = false;
                            let (fw, fh) = sess.frame.lock().map(|f| (f.w, f.h)).unwrap_or((240, 320));
                            let (dx, dy, dw, dh) = calc_vp(fw, fh);
                            if dw > 0 && dh > 0 {
                                let jx = (((x - dx as f32) / dw as f32) * fw as f32).clamp(0.0, (fw - 1) as f32) as u16;
                                let jy = (((y - dy as f32) / dh as f32) * fh as f32).clamp(0.0, (fh - 1) as f32) as u16;
                                sess.send_pointer(4, jx, jy);
                            }
                        }
                    } else {
                        haptic_if(prefs.haptics, 14);
                        if y < 52.0 {
                            if x < 90.0 {
                                sway_cmd("workspace number 1");
                            } else if x >= w - 92.0 {
                                games = scan_jar_games();
                                status_msg = format!("Found {} .jar games", games.len());
                                dirty = true;
                            }
                        } else if y >= 58.0 && y < 100.0 {
                            // Settings row 1: Resolution | Sound
                            if x < w * 0.5 {
                                focus_idx = 0;
                                res_idx = (res_idx + 1) % RESOLUTIONS.len();
                            } else {
                                focus_idx = 1;
                                sound_on = !sound_on;
                            }
                            dirty = true;
                        } else if y >= 104.0 && y < 142.0 {
                            // Settings row 2: FPS | Phone Layout
                            if x < w * 0.5 {
                                focus_idx = 2;
                                fps_60 = !fps_60;
                            } else {
                                focus_idx = 3;
                                phone_idx = (phone_idx + 1) % PHONE_TYPES.len();
                            }
                            dirty = true;
                        } else if y >= 150.0 && y < h - 48.0 {
                            let row_h = 56.0;
                            let idx = scroll + ((y - 150.0) / row_h) as usize;
                            if let Some(g) = games.get(idx).cloned() {
                                focus_idx = 4 + idx;
                                let (rw, rh) = RESOLUTIONS[res_idx];
                                status_msg.clear();
                                match J2meSession::start(
                                    &g.path,
                                    rw,
                                    rh,
                                    PHONE_TYPES[phone_idx].0,
                                    if fps_60 { 60 } else { 30 },
                                    sound_on,
                                    prefs.haptics,
                                ) {
                                    Ok(sess) => {
                                        enter_game_mode(&win);
                                        session = Some(sess);
                                    }
                                    Err(e) => status_msg = e,
                                }
                                dirty = true;
                            }
                        }
                    }
                }
            }
        }

        if session.is_some() {
            dirty = true;
        } else if last_pref_check.elapsed() >= Duration::from_secs(2) {
            last_pref_check = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                dirty = true;
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            if let Some(sess) = &session {
                canvas.clear(Rgba(0, 0, 0, 255));
                if let Ok(fg) = sess.frame.lock() {
                    if fg.ready && fg.rgb.len() >= (fg.w as usize) * (fg.h as usize) * 3 {
                        let (dx, dy, dw, dh) = calc_vp(fg.w, fg.h);
                        canvas.blit_rgb_scaled(dx, dy, dw, dh, fg.w as usize, fg.h as usize, &fg.rgb);
                    } else {
                        canvas.draw_text_centered(
                            &mut fonts,
                            &sess.game_name,
                            w * 0.5,
                            vp_h * 0.45,
                            18.0,
                            true,
                            th.accent,
                        );
                        canvas.draw_text_centered(
                            &mut fonts,
                            if fg.status.is_empty() { "Loading..." } else { &fg.status },
                            w * 0.5,
                            vp_h * 0.54,
                            14.0,
                            false,
                            th.muted,
                        );
                    }
                }
            } else {
                draw_j2me_library(
                    &mut canvas,
                    &mut fonts,
                    &th,
                    &games,
                    focus_idx,
                    scroll,
                    RESOLUTIONS[res_idx],
                    sound_on,
                    fps_60,
                    PHONE_TYPES[phone_idx].1,
                    &status_msg,
                );
            }
            win.present(&canvas);
            dirty = false;
        }
    }

    leave_game_mode(&win);
}

#[allow(clippy::too_many_arguments)]
fn draw_j2me_library(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    games: &[JarGame],
    focus_idx: usize,
    scroll: usize,
    res: (u32, u32),
    sound_on: bool,
    fps_60: bool,
    phone_lbl: &str,
    status_msg: &str,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "< Home", 47.0, 31.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, "FreeJ2ME-Plus", w * 0.5, 32.0, 17.0, true, th.accent);
    c.fill_rrect(w - 82.0, 9.0, 72.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(w - 82.0, 9.0, 72.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "Rescan", w - 46.0, 31.0, 12.5, true, th.text);

    // 2x2 Settings bar (y: 58..142) — fully navigable via D-pad + Enter!
    let hw = (w - 32.0) * 0.5;
    let pills = [
        (12.0, 58.0, format!("Screen: {}x{}", res.0, res.1), th.accent),
        (20.0 + hw, 58.0, format!("Sound: {}", if sound_on { "ON" } else { "OFF" }), if sound_on { th.ok } else { th.muted }),
        (12.0, 102.0, format!("Target: {} FPS", if fps_60 { 60 } else { 30 }), th.info),
        (20.0 + hw, 102.0, format!("Phone: {}", phone_lbl), th.text),
    ];
    for (pi, (px, py, lbl, col)) in pills.iter().enumerate() {
        let is_foc = focus_idx == pi;
        c.fill_rrect(*px, *py, hw, 36.0, th.radius_sm, if is_foc { th.surface_hi } else { th.surface });
        c.stroke_rrect(*px, *py, hw, 36.0, th.radius_sm, if is_foc { 2.5 } else { 1.0 }, if is_foc { th.accent } else { th.border });
        c.draw_text_centered(fonts, lbl, *px + hw * 0.5, *py + 23.0, 12.5, true, *col);
    }

    let list_top = 150.0;
    let row_h = 56.0;
    let vis_rows = (((h - list_top - 48.0) / row_h).floor() as usize).max(1);

    if games.is_empty() {
        c.draw_text_centered(fonts, "No J2ME (.jar) games found yet", w * 0.5, 250.0, 16.0, true, th.text);
        c.draw_text_centered(fonts, "Copy .jar files to:", w * 0.5, 286.0, 13.0, false, th.muted);
        c.draw_text_centered(fonts, "~/Storage/Games/J2ME  or  ~/Downloads", w * 0.5, 310.0, 13.0, true, th.accent);
        c.draw_text_centered(fonts, "You can also open any .jar from Files!", w * 0.5, 344.0, 12.5, false, th.muted);
    } else {
        for r in 0..vis_rows {
            let idx = scroll + r;
            if idx >= games.len() {
                break;
            }
            let g = &games[idx];
            let ry = list_top + (r as f32) * row_h;
            let is_sel = focus_idx == 4 + idx;
            c.fill_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
            c.stroke_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });
            c.fill_rrect(20.0, ry + 12.0, 38.0, 28.0, 5.0, th.bg);
            c.draw_text_centered(fonts, "JAR", 39.0, ry + 30.0, 10.5, true, th.accent);

            let dname = if g.name.len() > 24 {
                format!("{}...", &g.name[..22])
            } else {
                g.name.clone()
            };
            c.draw_text(fonts, &dname, 66.0, ry + 25.0, 14.5, true, th.text);
            c.draw_text(fonts, &fmt_size(g.size), 66.0, ry + 43.0, 11.5, false, th.muted);

            c.fill_rrect(w - 82.0, ry + 11.0, 60.0, 30.0, th.radius_sm, th.ok);
            c.draw_text_centered(fonts, "Play", w - 52.0, ry + 31.0, 13.0, true, Rgba(12, 16, 22, 255));
        }
    }

    if !status_msg.is_empty() {
        c.fill_rrect(14.0, h - 80.0, w - 28.0, 26.0, 6.0, th.surface_hi);
        c.draw_text_centered(fonts, status_msg, w * 0.5, h - 63.0, 12.0, true, th.accent);
    }

    c.fill_rect(0.0, h - 46.0, w, 46.0, th.bar_bg);
    c.fill_rect(0.0, h - 46.0, w, 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "Call: L-Soft | Hang-up: R-Soft | C: Clear | 0-9 * #",
        w * 0.5,
        h - 26.0,
        11.0,
        true,
        th.muted,
    );
    c.draw_text_centered(
        fonts,
        "D-Pad: Config & Games  |  OK: Play  |  Back: Exit",
        w * 0.5,
        h - 10.0,
        11.0,
        false,
        th.accent,
    );
}
