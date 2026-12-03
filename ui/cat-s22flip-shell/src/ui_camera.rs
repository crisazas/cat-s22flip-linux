use jpeg_encoder::{ColorType, Encoder};
use std::fs;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::cover::{cover_off, present_camera_rgb24};
use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{is_sway, sway_cmd};
use crate::sys::{haptic_if, launch_photos, toggle_torch, SysState, TORCH_PATH};
use crate::theme::Prefs;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CamMode {
    Rear,
    Front,
}

impl CamMode {
    fn as_str(self) -> &'static str {
        match self {
            CamMode::Rear => "rear",
            CamMode::Front => "front",
        }
    }
    fn label(self) -> &'static str {
        match self {
            CamMode::Rear => "Rear 5MP (GC5035)",
            CamMode::Front => "Front 2MP (GC02M2)",
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            CamMode::Rear => "gc5035",
            CamMode::Front => "gc02m2",
        }
    }
    fn csiphy(self) -> &'static str {
        match self {
            CamMode::Rear => "msm_csiphy0",
            CamMode::Front => "msm_csiphy1",
        }
    }
    fn src_fmt(self) -> &'static str {
        match self {
            CamMode::Rear => "SRGGB10_1X10/1296x972",
            CamMode::Front => "SRGGB10_1X10/1280x720",
        }
    }
    fn still_fmt(self) -> &'static str {
        match self {
            CamMode::Rear => "SRGGB10_1X10/2592x1944",
            CamMode::Front => "SRGGB10_1X10/1280x720",
        }
    }
    fn still_arg(self) -> &'static str {
        match self {
            CamMode::Rear => "still-rear",
            CamMode::Front => "still-front",
        }
    }
    fn still_dims(self) -> (usize, usize) {
        match self {
            CamMode::Rear => (1944, 2592),
            CamMode::Front => (720, 1280),
        }
    }
    fn dims(self) -> (usize, usize) {
        match self {
            CamMode::Rear => (486, 648),
            CamMode::Front => (360, 640),
        }
    }
}

struct CamFrame {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

struct CamWorker {
    stop: Arc<AtomicBool>,
    child_pid: Arc<Mutex<Option<u32>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl CamWorker {
    fn stop_now(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(pid) = self.child_pid.lock().unwrap().take() {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for CamWorker {
    fn drop(&mut self) {
        self.stop_now();
    }
}

fn find_sensor_subdev(prefix: &str) -> Option<(String, String)> {
    let entries = fs::read_dir("/sys/class/video4linux").ok()?;
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.starts_with("v4l-subdev"))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    for p in paths {
        let name = fs::read_to_string(p.join("name")).unwrap_or_default();
        let name = name.trim();
        if name.starts_with(prefix) {
            let dev = format!("/dev/{}", p.file_name()?.to_str()?);
            return Some((dev, name.to_string()));
        }
    }
    None
}

fn setup_pipeline_fmt(mode: CamMode, sensor_name: &str, fmt: &str) {
    let csiphy = mode.csiphy();
    let link_arg = format!(
        "\"{}\":1->\"msm_csid1\":0[1],\"msm_csid1\":1->\"msm_ispif0\":0[1],\"msm_ispif0\":1->\"msm_vfe0_rdi0\":0[1]",
        csiphy
    );
    let fmt_arg = format!(
        "\"{}\":0[fmt:{}],\"{}\":0[fmt:{}],\"msm_csid1\":0[fmt:{}],\"msm_ispif0\":0[fmt:{}],\"msm_vfe0_rdi0\":0[fmt:{}]",
        sensor_name, fmt, csiphy, fmt, fmt, fmt, fmt
    );
    let _ = Command::new("media-ctl").args(["-d", "/dev/media0", "-r"]).status();
    let _ = Command::new("media-ctl").args(["-d", "/dev/media0", "-l", &link_arg]).status();
    let _ = Command::new("media-ctl").args(["-d", "/dev/media0", "-V", &fmt_arg]).status();
}

fn setup_pipeline(mode: CamMode, sensor_name: &str) {
    setup_pipeline_fmt(mode, sensor_name, mode.src_fmt());
}

fn capture_full_res_still(mode: CamMode) -> Result<CamFrame, String> {
    let Some((subdev, sname)) = find_sensor_subdev(mode.prefix()) else {
        return Err("Sensor not found".into());
    };
    setup_pipeline_fmt(mode, &sname, mode.still_fmt());
    let (sw, sh) = mode.still_dims();
    let expected = sw * sh * 3;
    let out = Command::new("/usr/local/bin/cat-s22flip-camcap")
        .args([mode.still_arg(), "/dev/video0", &subdev])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.len() < expected {
        return Err("Full-res capture failed".into());
    }
    Ok(CamFrame {
        w: sw,
        h: sh,
        rgb: out.stdout[..expected].to_vec(),
    })
}

fn start_worker(
    mode: CamMode,
    latest: Arc<Mutex<Option<CamFrame>>>,
    dirty: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
) -> CamWorker {
    let stop = Arc::new(AtomicBool::new(false));
    let child_pid = Arc::new(Mutex::new(None));
    let stop_c = Arc::clone(&stop);
    let pid_c = Arc::clone(&child_pid);

    let handle = thread::spawn(move || {
        let Some((subdev, sname)) = find_sensor_subdev(mode.prefix()) else {
            *status.lock().unwrap() = format!("{} not found", mode.label());
            dirty.store(true, Ordering::SeqCst);
            return;
        };
        *status.lock().unwrap() = format!("Starting {}...", mode.label());
        dirty.store(true, Ordering::SeqCst);

        setup_pipeline(mode, &sname);
        if stop_c.load(Ordering::SeqCst) {
            return;
        }

        let (fw, fh) = mode.dims();
        let frame_bytes = fw * fh * 3;
        let child_res: std::io::Result<Child> = Command::new("/usr/local/bin/cat-s22flip-camcap")
            .args([mode.as_str(), "/dev/video0", &subdev])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();

        let Ok(mut child) = child_res else {
            *status.lock().unwrap() = "Failed to spawn camcap".into();
            dirty.store(true, Ordering::SeqCst);
            return;
        };
        *pid_c.lock().unwrap() = Some(child.id());
        let mut stdout = child.stdout.take().unwrap();
        *status.lock().unwrap() = mode.label().to_string();
        dirty.store(true, Ordering::SeqCst);

        let mut buf = vec![0u8; frame_bytes];
        while !stop_c.load(Ordering::SeqCst) {
            let mut got = 0usize;
            while got < frame_bytes && !stop_c.load(Ordering::SeqCst) {
                match stdout.read(&mut buf[got..]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            if got < frame_bytes || stop_c.load(Ordering::SeqCst) {
                break;
            }
            *latest.lock().unwrap() = Some(CamFrame {
                w: fw,
                h: fh,
                rgb: buf.clone(),
            });
            dirty.store(true, Ordering::SeqCst);
        }

        let _ = child.kill();
        let _ = child.wait();
        *pid_c.lock().unwrap() = None;
    });

    CamWorker {
        stop,
        child_pid,
        handle: Some(handle),
    }
}

#[allow(deprecated)]
fn save_jpeg(frame: &CamFrame, mode: CamMode) -> Result<String, String> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let pics = format!("{}/Pictures", home);
    fs::create_dir_all(&pics).map_err(|e| e.to_string())?;
    let ts = unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    };
    let filename = format!("IMG_{}_{}.jpg", ts, mode.as_str());
    let path = format!("{}/{}", pics, filename);
    let enc = Encoder::new_file(&path, 95).map_err(|e| e.to_string())?;
    enc.encode(&frame.rgb, frame.w as u16, frame.h as u16, ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(filename)
}

pub fn run_camera() {
    crate::sys::claim_single_instance("/tmp/cat-s22flip-camera.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Camera".into(),
        app_id: "cat-s22flip-camera".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let prefs = Prefs::load();
    let th = prefs.theme_colors();
    let mut cover_preview = prefs.cover_cam_preview;

    let torch_state = Arc::new(Mutex::new(SysState::default()));
    {
        let on = fs::read_to_string(TORCH_PATH)
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(0)
            > 0;
        torch_state.lock().unwrap().torch_on = on;
    }

    let latest: Arc<Mutex<Option<CamFrame>>> = Arc::new(Mutex::new(None));
    let dirty = Arc::new(AtomicBool::new(true));
    let status = Arc::new(Mutex::new("Starting Rear 5MP...".to_string()));

    let mut mode = CamMode::Rear;
    let mut worker = start_worker(
        mode,
        Arc::clone(&latest),
        Arc::clone(&dirty),
        Arc::clone(&status),
    );
    let mut flash_until: Option<Instant> = None;
    let mut focused = true;

    loop {
        let events = win.poll_events(33);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let bar_h = 100.0;
        let bar_y = h - bar_h;

        let mut do_switch = false;
        let mut do_shoot = false;
        let mut do_exit = false;

        for ev in events {
            match ev {
                InputEvent::Close => do_exit = true,
                InputEvent::FocusLost => {
                    focused = false;
                    if cover_preview {
                        cover_off();
                    }
                }
                InputEvent::FocusGained => {
                    focused = true;
                    dirty.store(true, Ordering::SeqCst);
                }
                InputEvent::TouchUp(x, y) => {
                    // Top-right "Sub" pill toggles live 128x128 outer cover screen preview!
                    if y <= 50.0 && x >= w - 106.0 {
                        haptic_if(prefs.haptics, 25);
                        cover_preview = !cover_preview;
                        if !cover_preview {
                            cover_off();
                        }
                        dirty.store(true, Ordering::SeqCst);
                    } else if y >= bar_y {
                        if x < w * 0.22 {
                            do_switch = true;
                        } else if x < w * 0.40 {
                            toggle_torch(Arc::clone(&torch_state));
                            dirty.store(true, Ordering::SeqCst);
                        } else if x < w * 0.64 {
                            do_shoot = true;
                        } else if x < w * 0.84 {
                            launch_photos();
                        } else {
                            do_exit = true;
                        }
                    }
                }
                InputEvent::Key(act) => match act {
                    KeyAction::Back | KeyAction::Home => do_exit = true,
                    KeyAction::Enter | KeyAction::Char(' ') => do_shoot = true,
                    KeyAction::Left | KeyAction::Right | KeyAction::Char('c') | KeyAction::Char('C') => {
                        haptic_if(prefs.haptics, 25);
                        cover_preview = !cover_preview;
                        if !cover_preview {
                            cover_off();
                        }
                        dirty.store(true, Ordering::SeqCst);
                    }
                    KeyAction::Up
                    | KeyAction::Down
                    | KeyAction::Char('f')
                    | KeyAction::Char('F')
                    | KeyAction::Char('s')
                    | KeyAction::Char('S') => do_switch = true,
                    _ => {}
                },
                _ => {}
            }
        }

        if do_exit {
            break;
        }

        if do_switch {
            haptic_if(prefs.haptics, 25);
            worker.stop_now();
            *latest.lock().unwrap() = None;
            mode = if mode == CamMode::Rear {
                CamMode::Front
            } else {
                CamMode::Rear
            };
            worker = start_worker(
                mode,
                Arc::clone(&latest),
                Arc::clone(&dirty),
                Arc::clone(&status),
            );
            dirty.store(true, Ordering::SeqCst);
        }

        if do_shoot {
            haptic_if(prefs.haptics, 45);
            crate::sys::ui_sound_if(prefs.ui_sounds, 1);
            *status.lock().unwrap() = if mode == CamMode::Rear {
                "Capturing 5MP photo...".into()
            } else {
                "Capturing HD photo...".into()
            };
            // Stop preview briefly so sensor can switch to full 5MP / HD mode cleanly
            worker.stop_now();
            let saved = match capture_full_res_still(mode) {
                Ok(hi) => Some(save_jpeg(&hi, mode)),
                Err(_) => {
                    let guard = latest.lock().unwrap();
                    guard.as_ref().map(|f| save_jpeg(f, mode))
                }
            };
            worker = start_worker(
                mode,
                Arc::clone(&latest),
                Arc::clone(&dirty),
                Arc::clone(&status),
            );
            match saved {
                Some(Ok(name)) => {
                    let tag = if mode == CamMode::Rear { "5MP" } else { "HD" };
                    *status.lock().unwrap() = format!("Saved {} ({})", name, tag);
                    flash_until = Some(Instant::now() + Duration::from_millis(140));
                }
                Some(Err(e)) => {
                    *status.lock().unwrap() = format!("Save err: {}", e);
                }
                None => {
                    *status.lock().unwrap() = "Waiting for frame...".into();
                }
            }
            dirty.store(true, Ordering::SeqCst);
        }

        let is_flashing = flash_until.map(|t| Instant::now() < t).unwrap_or(false);
        if flash_until.is_some() && !is_flashing {
            flash_until = None;
            dirty.store(true, Ordering::SeqCst);
        }

        if dirty.swap(false, Ordering::SeqCst) {
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(Rgba(0, 0, 0, 255));

            // Viewfinder area
            let view_h = (h - bar_h).max(100.0);
            if let Some(frame) = latest.lock().unwrap().as_ref() {
                let scale = (w / frame.w as f32).min(view_h / frame.h as f32);
                let dw = (frame.w as f32 * scale).round() as i32;
                let dh = (frame.h as f32 * scale).round() as i32;
                let dx = ((w as i32) - dw) / 2;
                let dy = ((view_h as i32) - dh) / 2;
                canvas.blit_rgb24(&frame.rgb, frame.w, frame.h, dx, dy, dw, dh);
                if cover_preview && focused {
                    // Mirror Rear camera on outer screen so user can frame rear-cam selfies!
                    present_camera_rgb24(
                        &frame.rgb,
                        frame.w,
                        frame.h,
                        mode == CamMode::Rear,
                        th.accent,
                        is_flashing,
                    );
                }
            } else {
                canvas.draw_text_centered(
                    &mut fonts,
                    &status.lock().unwrap(),
                    w * 0.5,
                    view_h * 0.5,
                    18.0,
                    true,
                    th.accent,
                );
            }

            // Shutter white flash feedback
            if is_flashing {
                canvas.fill_rect(0.0, 0.0, w, view_h, Rgba(255, 255, 255, 160));
            }

            // Top translucent HUD pill + Outer Screen live preview toggle
            let st_txt = status.lock().unwrap().clone();
            canvas.fill_rrect(
                12.0,
                10.0,
                w - 118.0,
                32.0,
                th.radius.min(10.0),
                Rgba(th.bg.0, th.bg.1, th.bg.2, 205),
            );
            canvas.draw_text_centered(
                &mut fonts,
                &st_txt,
                12.0 + (w - 118.0) * 0.5,
                31.0,
                13.5,
                true,
                th.accent,
            );

            let sub_x = w - 98.0;
            canvas.fill_rrect(
                sub_x,
                10.0,
                86.0,
                32.0,
                th.radius.min(10.0),
                if cover_preview { th.accent } else { Rgba(th.bg.0, th.bg.1, th.bg.2, 205) },
            );
            canvas.stroke_rrect(
                sub_x,
                10.0,
                86.0,
                32.0,
                th.radius.min(10.0),
                1.5,
                if cover_preview { th.accent } else { th.border },
            );
            canvas.draw_text_centered(
                &mut fonts,
                if cover_preview { "Cover ON" } else { "Cover" },
                sub_x + 43.0,
                31.0,
                12.5,
                true,
                if cover_preview { th.accent_fg } else { th.text },
            );

            // Bottom camera bar
            canvas.fill_rect(0.0, bar_y, w, bar_h, th.bg);
            canvas.fill_rect(0.0, bar_y, w, 2.0, th.accent);

            let by = bar_y + 18.0;
            let bh = 64.0;
            let r = th.radius.min(12.0);
            let torch_on = torch_state.lock().unwrap().torch_on;

            // Front/Rear switch
            canvas.fill_rrect(10.0, by, w * 0.20, bh, r, th.surface);
            canvas.stroke_rrect(10.0, by, w * 0.20, bh, r, th.border_w, th.border);
            canvas.draw_text_centered(
                &mut fonts,
                if mode == CamMode::Rear { "Front" } else { "Rear" },
                10.0 + w * 0.10,
                by + 38.0,
                14.5,
                true,
                th.text,
            );

            // Flash toggle
            let fx = 16.0 + w * 0.20;
            let fw = w * 0.17;
            canvas.fill_rrect(fx, by, fw, bh, r, if torch_on { th.accent } else { th.surface });
            canvas.stroke_rrect(
                fx,
                by,
                fw,
                bh,
                r,
                th.border_w,
                if torch_on { th.accent } else { th.border },
            );
            canvas.draw_text_centered(
                &mut fonts,
                if torch_on { "LED*" } else { "LED" },
                fx + fw * 0.5,
                by + 38.0,
                14.0,
                true,
                if torch_on { th.accent_fg } else { th.text },
            );

            // Center round shutter button
            let scx = w * 0.52;
            let scy = by + bh * 0.5;
            canvas.fill_circle(scx, scy, 32.0, th.accent);
            canvas.stroke_circle(scx, scy, 35.0, 2.5, th.text);
            canvas.draw_text_centered(&mut fonts, "OK", scx, scy + 6.0, 15.0, true, th.accent_fg);

            // Photos button
            let px = w * 0.65;
            let pw = w * 0.18;
            canvas.fill_rrect(px, by, pw, bh, r, th.surface);
            canvas.stroke_rrect(px, by, pw, bh, r, th.border_w, th.border);
            canvas.draw_text_centered(&mut fonts, "Pic", px + pw * 0.5, by + 38.0, 14.0, true, th.text);

            // Back/Close button
            let ex = w * 0.85;
            let ew = w - ex - 10.0;
            canvas.fill_rrect(ex, by, ew, bh, r, th.surface_hi);
            canvas.stroke_rrect(ex, by, ew, bh, r, th.border_w, th.border);
            canvas.draw_text_centered(&mut fonts, "X", ex + ew * 0.5, by + 39.0, 17.0, true, th.text);

            win.present(&canvas);
        }
    }

    cover_off();
    worker.stop_now();
    if is_sway() {
        sway_cmd("workspace number 1");
    }
}
