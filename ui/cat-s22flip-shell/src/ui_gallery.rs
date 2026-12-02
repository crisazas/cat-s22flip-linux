use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{sway_cmd, sway_launch_or_focus};
use crate::sys::{
    bt_share_file, claim_single_instance, haptic_if, list_bt_paired, take_app_ipc,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct MediaItem {
    path: PathBuf,
    name: String,
    is_video: bool,
    size_bytes: u64,
    mtime: SystemTime,
}

#[derive(Clone)]
struct DecodedImg {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "png")
}

fn is_video_ext(ext: &str) -> bool {
    matches!(ext, "mp4" | "mkv" | "webm" | "mov" | "avi" | "3gp")
}

fn scan_media() -> Vec<MediaItem> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let dirs = [
        PathBuf::from(format!("{}/Pictures", home)),
        PathBuf::from(format!("{}/Videos", home)),
        PathBuf::from(format!("{}/Downloads", home)),
    ];
    let mut items = Vec::new();
    for dir in dirs {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_img = is_image_ext(&ext);
            let is_vid = is_video_ext(&ext);
            if !is_img && !is_vid {
                continue;
            }
            let meta = entry.metadata().ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            items.push(MediaItem {
                path: p,
                name,
                is_video: is_vid,
                size_bytes,
                mtime,
            });
        }
    }
    items.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    items
}

fn decode_image(path: &Path) -> Option<DecodedImg> {
    let data = fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "png" {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(&data));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        let w = info.width as usize;
        let h = info.height as usize;
        let bytes = &buf[..info.buffer_size()];
        let mut rgb = Vec::with_capacity(w * h * 3);
        match info.color_type {
            png::ColorType::Rgb => rgb.extend_from_slice(bytes),
            png::ColorType::Rgba => {
                for px in bytes.chunks_exact(4) {
                    rgb.push(px[0]);
                    rgb.push(px[1]);
                    rgb.push(px[2]);
                }
            }
            png::ColorType::Grayscale => {
                for &g in bytes {
                    rgb.extend_from_slice(&[g, g, g]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for px in bytes.chunks_exact(2) {
                    rgb.extend_from_slice(&[px[0], px[0], px[0]]);
                }
            }
            _ => return None,
        }
        Some(DecodedImg { w, h, rgb })
    } else {
        let mut dec = zune_jpeg::JpegDecoder::new(data);
        let pixels = dec.decode().ok()?;
        let info = dec.info()?;
        let w = info.width as usize;
        let h = info.height as usize;
        if pixels.len() == w * h * 3 {
            Some(DecodedImg { w, h, rgb: pixels })
        } else if pixels.len() == w * h {
            let mut rgb = Vec::with_capacity(w * h * 3);
            for g in pixels {
                rgb.extend_from_slice(&[g, g, g]);
            }
            Some(DecodedImg { w, h, rgb })
        } else if pixels.len() >= w * h * 4 {
            let mut rgb = Vec::with_capacity(w * h * 3);
            for px in pixels.chunks_exact(4).take(w * h) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            Some(DecodedImg { w, h, rgb })
        } else {
            None
        }
    }
}

fn make_square_thumb(img: &DecodedImg, side: usize) -> DecodedImg {
    let mut rgb = vec![0u8; side * side * 3];
    let min_dim = img.w.min(img.h).max(1);
    let x_off = (img.w - min_dim) / 2;
    let y_off = (img.h - min_dim) / 2;
    for ty in 0..side {
        let sy = y_off + (ty * min_dim) / side;
        for tx in 0..side {
            let sx = x_off + (tx * min_dim) / side;
            let si = (sy * img.w + sx) * 3;
            let di = (ty * side + tx) * 3;
            rgb[di] = img.rgb[si];
            rgb[di + 1] = img.rgb[si + 1];
            rgb[di + 2] = img.rgb[si + 2];
        }
    }
    DecodedImg { w: side, h: side, rgb }
}

fn rotate_img_90(img: &DecodedImg, quarters: u8) -> DecodedImg {
    match quarters % 4 {
        0 => img.clone(),
        1 => {
            let nw = img.h;
            let nh = img.w;
            let mut rgb = vec![0u8; nw * nh * 3];
            for y in 0..img.h {
                for x in 0..img.w {
                    let nx = img.h - 1 - y;
                    let ny = x;
                    let si = (y * img.w + x) * 3;
                    let di = (ny * nw + nx) * 3;
                    rgb[di..di + 3].copy_from_slice(&img.rgb[si..si + 3]);
                }
            }
            DecodedImg { w: nw, h: nh, rgb }
        }
        2 => {
            let mut rgb = vec![0u8; img.w * img.h * 3];
            for y in 0..img.h {
                for x in 0..img.w {
                    let nx = img.w - 1 - x;
                    let ny = img.h - 1 - y;
                    let si = (y * img.w + x) * 3;
                    let di = (ny * img.w + nx) * 3;
                    rgb[di..di + 3].copy_from_slice(&img.rgb[si..si + 3]);
                }
            }
            DecodedImg { w: img.w, h: img.h, rgb }
        }
        _ => {
            let nw = img.h;
            let nh = img.w;
            let mut rgb = vec![0u8; nw * nh * 3];
            for y in 0..img.h {
                for x in 0..img.w {
                    let nx = y;
                    let ny = img.w - 1 - x;
                    let si = (y * img.w + x) * 3;
                    let di = (ny * nw + nx) * 3;
                    rgb[di..di + 3].copy_from_slice(&img.rgb[si..si + 3]);
                }
            }
            DecodedImg { w: nw, h: nh, rgb }
        }
    }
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

pub fn run_gallery(initial_path: Option<String>) {
    claim_single_instance("/tmp/cat-s22flip-gallery.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Gallery".into(),
        app_id: "cat-s22flip-gallery".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let mut items = scan_media();
    let thumbs: Arc<Mutex<HashMap<PathBuf, DecodedImg>>> = Arc::new(Mutex::new(HashMap::new()));
    let thumb_dirty = Arc::new(Mutex::new(false));

    // Background thumbnail decoder thread
    {
        let paths: Vec<PathBuf> = items
            .iter()
            .filter(|i| !i.is_video)
            .take(60)
            .map(|i| i.path.clone())
            .collect();
        let tmap = Arc::clone(&thumbs);
        let tflag = Arc::clone(&thumb_dirty);
        thread::spawn(move || {
            for p in paths {
                if let Some(img) = decode_image(&p) {
                    let th = make_square_thumb(&img, 140);
                    if let Ok(mut g) = tmap.lock() {
                        g.insert(p, th);
                    }
                    if let Ok(mut f) = tflag.lock() {
                        *f = true;
                    }
                }
            }
        });
    }

    let mut selected: usize = 0;
    let mut scroll_row: usize = 0;
    let mut viewing: Option<usize> = None;
    let mut full_img: Option<DecodedImg> = None;
    let mut rot_q: u8 = 0;
    let mut zoom_2x = false;
    let mut del_confirm = false;
    let mut bt_modal: Option<(PathBuf, Vec<(String, String)>, usize)> = None;
    let mut bt_status = String::new();
    let mut dirty = true;
    let mut last_tick = Instant::now();

    if let Some(ip) = initial_path {
        let target = PathBuf::from(&ip);
        if let Some(pos) = items.iter().position(|m| m.path == target) {
            selected = pos;
            if !items[pos].is_video {
                full_img = decode_image(&items[pos].path);
                viewing = Some(pos);
            }
        } else if target.is_file() {
            items.insert(
                0,
                MediaItem {
                    path: target.clone(),
                    name: target.file_name().and_then(|n| n.to_str()).unwrap_or("photo").into(),
                    is_video: false,
                    size_bytes: fs::metadata(&target).map(|m| m.len()).unwrap_or(0),
                    mtime: SystemTime::now(),
                },
            );
            selected = 0;
            full_img = decode_image(&target);
            viewing = Some(0);
        }
    }

    let open_item = |idx: usize,
                     items: &[MediaItem],
                     viewing: &mut Option<usize>,
                     full_img: &mut Option<DecodedImg>,
                     rot_q: &mut u8,
                     zoom_2x: &mut bool,
                     del_confirm: &mut bool| {
        if let Some(it) = items.get(idx) {
            *del_confirm = false;
            if it.is_video {
                let ps = it.path.to_string_lossy().to_string();
                sway_launch_or_focus("mpv", "mpv", &["--fs", "--vo=wlshm", &ps]);
            } else {
                *rot_q = 0;
                *zoom_2x = false;
                *full_img = decode_image(&it.path);
                *viewing = Some(idx);
            }
        }
    };

    loop {
        let events = win.poll_events(80);
        if win.state.closed {
            break;
        }

        if let Ok(mut f) = thumb_dirty.lock() {
            if *f {
                *f = false;
                dirty = true;
            }
        }

        if let Some(cmd) = take_app_ipc("gallery") {
            if cmd == "back" {
                if bt_modal.is_some() {
                    bt_modal = None;
                } else if viewing.is_some() {
                    viewing = None;
                    full_img = None;
                    del_confirm = false;
                } else {
                    sway_cmd("workspace number 1");
                }
                dirty = true;
            }
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let cell = ((w - 24.0) / 3.0).floor();
        let vis_rows = (((h - 68.0) / cell).floor() as usize).max(1);

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    // Refresh media list in case a new photo or screenshot was taken
                    let fresh = scan_media();
                    if fresh.len() != items.len() {
                        items = fresh;
                        let paths: Vec<PathBuf> = items
                            .iter()
                            .filter(|i| !i.is_video)
                            .take(60)
                            .map(|i| i.path.clone())
                            .collect();
                        let tmap = Arc::clone(&thumbs);
                        let tflag = Arc::clone(&thumb_dirty);
                        thread::spawn(move || {
                            for p in paths {
                                let exists = tmap.lock().map(|g| g.contains_key(&p)).unwrap_or(true);
                                if exists {
                                    continue;
                                }
                                if let Some(img) = decode_image(&p) {
                                    let th = make_square_thumb(&img, 140);
                                    if let Ok(mut g) = tmap.lock() {
                                        g.insert(p, th);
                                    }
                                    if let Ok(mut f) = tflag.lock() {
                                        *f = true;
                                    }
                                }
                            }
                        });
                        dirty = true;
                    }
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    if let Some((path, devs, bsel)) = bt_modal.as_mut() {
                        match act {
                            KeyAction::Up => *bsel = bsel.saturating_sub(1),
                            KeyAction::Down => {
                                if !devs.is_empty() && *bsel + 1 < devs.len() {
                                    *bsel += 1;
                                }
                            }
                            KeyAction::Enter => {
                                if let Some((mac, name)) = devs.get(*bsel) {
                                    bt_share_file(mac, &path.to_string_lossy());
                                    bt_status = format!("Sending to {}...", name);
                                }
                                bt_modal = None;
                            }
                            KeyAction::Back | KeyAction::Left => bt_modal = None,
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some(vidx) = viewing {
                        match act {
                            KeyAction::Left => {
                                if vidx > 0 {
                                    selected = vidx - 1;
                                    open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                }
                                dirty = true;
                            }
                            KeyAction::Right => {
                                if vidx + 1 < items.len() {
                                    selected = vidx + 1;
                                    open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                }
                                dirty = true;
                            }
                            KeyAction::Up => {
                                zoom_2x = !zoom_2x;
                                dirty = true;
                            }
                            KeyAction::Down => {
                                rot_q = (rot_q + 1) % 4;
                                dirty = true;
                            }
                            KeyAction::Backspace => {
                                if del_confirm {
                                    let _ = fs::remove_file(&items[vidx].path);
                                    items.remove(vidx);
                                    del_confirm = false;
                                    if items.is_empty() {
                                        viewing = None;
                                        full_img = None;
                                        selected = 0;
                                    } else {
                                        selected = vidx.min(items.len() - 1);
                                        open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                    }
                                } else {
                                    del_confirm = true;
                                }
                                dirty = true;
                            }
                            KeyAction::Back | KeyAction::Enter => {
                                viewing = None;
                                full_img = None;
                                del_confirm = false;
                                dirty = true;
                            }
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                    } else {
                        match act {
                            KeyAction::Left => {
                                selected = selected.saturating_sub(1);
                                dirty = true;
                            }
                            KeyAction::Right => {
                                if !items.is_empty() && selected + 1 < items.len() {
                                    selected += 1;
                                }
                                dirty = true;
                            }
                            KeyAction::Up => {
                                selected = selected.saturating_sub(3);
                                dirty = true;
                            }
                            KeyAction::Down => {
                                if !items.is_empty() {
                                    selected = (selected + 3).min(items.len() - 1);
                                }
                                dirty = true;
                            }
                            KeyAction::Enter => {
                                open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                dirty = true;
                            }
                            KeyAction::Back | KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                        let row = selected / 3;
                        if row < scroll_row {
                            scroll_row = row;
                        } else if row >= scroll_row + vis_rows {
                            scroll_row = row + 1 - vis_rows;
                        }
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    if let Some((path, devs, _)) = bt_modal.clone() {
                        if y < 96.0 || y > h - 70.0 {
                            bt_modal = None;
                        } else if !devs.is_empty() && y >= 136.0 {
                            let idx = ((y - 136.0) / 54.0) as usize;
                            if let Some((mac, name)) = devs.get(idx) {
                                bt_share_file(mac, &path.to_string_lossy());
                                bt_status = format!("Sending to {}...", name);
                                bt_modal = None;
                            }
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some(vidx) = viewing {
                        if y < 56.0 {
                            if x < 96.0 {
                                viewing = None;
                                full_img = None;
                                del_confirm = false;
                                bt_status.clear();
                                dirty = true;
                            }
                        } else if y >= h - 62.0 {
                            let bw = w / 5.0;
                            if x < bw {
                                zoom_2x = !zoom_2x;
                            } else if x < bw * 2.0 {
                                rot_q = (rot_q + 1) % 4;
                            } else if x < bw * 3.0 {
                                if let Some(it) = items.get(vidx) {
                                    let devs = list_bt_paired();
                                    bt_modal = Some((it.path.clone(), devs, 0));
                                }
                            } else if x < bw * 4.0 {
                                if vidx + 1 < items.len() {
                                    selected = vidx + 1;
                                    open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                } else if !items.is_empty() {
                                    selected = 0;
                                    open_item(0, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                }
                            } else if del_confirm {
                                let _ = fs::remove_file(&items[vidx].path);
                                items.remove(vidx);
                                del_confirm = false;
                                if items.is_empty() {
                                    viewing = None;
                                    full_img = None;
                                    selected = 0;
                                } else {
                                    selected = vidx.min(items.len() - 1);
                                    open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                                }
                            } else {
                                del_confirm = true;
                            }
                            dirty = true;
                        } else if x < w * 0.25 && vidx > 0 {
                            selected = vidx - 1;
                            open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                            dirty = true;
                        } else if x > w * 0.75 && vidx + 1 < items.len() {
                            selected = vidx + 1;
                            open_item(selected, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                            dirty = true;
                        }
                    } else if y < 56.0 {
                        if x < 92.0 {
                            sway_cmd("workspace number 1");
                        } else if x >= w - 104.0 {
                            sway_launch_or_focus(
                                "cat-s22flip-camera",
                                "/usr/local/bin/cat-s22flip-shell",
                                &["--camera"],
                            );
                        }
                    } else if !items.is_empty() && y >= 62.0 {
                        let c = (((x - 12.0) / cell).floor() as i32).clamp(0, 2) as usize;
                        let r = (((y - 62.0) / cell).floor() as i32).max(0) as usize;
                        let idx = (scroll_row + r) * 3 + c;
                        if idx < items.len() {
                            selected = idx;
                            open_item(idx, &items, &mut viewing, &mut full_img, &mut rot_q, &mut zoom_2x, &mut del_confirm);
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= Duration::from_secs(2) {
            last_tick = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                dirty = true;
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            if let Some(vidx) = viewing {
                draw_viewer(
                    &mut canvas,
                    &mut fonts,
                    &th,
                    items.get(vidx),
                    vidx,
                    items.len(),
                    full_img.as_ref(),
                    rot_q,
                    zoom_2x,
                    del_confirm,
                    &bt_status,
                );
            } else {
                let tguard = thumbs.lock().unwrap();
                draw_grid(
                    &mut canvas,
                    &mut fonts,
                    &th,
                    &items,
                    &tguard,
                    selected,
                    scroll_row,
                    vis_rows,
                );
            }
            if let Some((_, devs, bsel)) = &bt_modal {
                draw_bt_picker(&mut canvas, &mut fonts, &th, devs, *bsel);
            }
            win.present(&canvas);
            dirty = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_grid(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    items: &[MediaItem],
    thumbs: &HashMap<PathBuf, DecodedImg>,
    selected: usize,
    scroll_row: usize,
    vis_rows: usize,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 54.0, th.bar_bg);
    c.fill_rect(0.0, 53.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 36.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 74.0, 36.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(fonts, "< Home", 47.0, 32.0, 13.5, true, th.text);

    let title = format!("Gallery ({})", items.len());
    c.draw_text_centered(fonts, &title, w * 0.5, 33.0, 17.5, true, th.text);

    c.fill_rrect(w - 94.0, 9.0, 84.0, 36.0, th.radius_sm, th.accent);
    c.draw_text_centered(fonts, "Camera", w - 52.0, 32.0, 13.5, true, th.accent_fg);

    if items.is_empty() {
        c.draw_icon_themed("photos", w * 0.5, h * 0.42, 56.0, th.muted, th.bg, th.accent);
        c.draw_text_centered(fonts, "No photos or videos yet", w * 0.5, h * 0.54, 17.0, true, th.text);
        c.draw_text_centered(fonts, "Take a photo with Camera", w * 0.5, h * 0.60, 13.5, false, th.muted);
        return;
    }

    let cell = ((w - 24.0) / 3.0).floor();
    for r in 0..=vis_rows {
        for col in 0..3 {
            let idx = (scroll_row + r) * 3 + col;
            if idx >= items.len() {
                break;
            }
            let it = &items[idx];
            let bx = 12.0 + (col as f32) * cell + 3.0;
            let by = 62.0 + (r as f32) * cell + 3.0;
            let bs = cell - 6.0;
            if by > h {
                continue;
            }
            let is_sel = idx == selected;
            c.fill_rrect(bx, by, bs, bs, th.radius_sm, th.surface);

            if let Some(tb) = thumbs.get(&it.path) {
                c.blit_rgb_scaled(
                    (bx + 2.0) as i32,
                    (by + 2.0) as i32,
                    (bs - 4.0) as i32,
                    (bs - 4.0) as i32,
                    tb.w,
                    tb.h,
                    &tb.rgb,
                );
            } else if it.is_video {
                c.fill_circle(bx + bs * 0.5, by + bs * 0.46, 22.0, th.accent);
                c.draw_text_centered(fonts, "PLAY", bx + bs * 0.5, by + bs * 0.46 + 5.0, 11.0, true, th.accent_fg);
                c.draw_text_centered(fonts, "VIDEO", bx + bs * 0.5, by + bs - 14.0, 11.0, true, th.text);
            } else {
                c.draw_text_centered(fonts, "...", bx + bs * 0.5, by + bs * 0.5 + 4.0, 15.0, false, th.muted);
            }

            if is_sel {
                c.stroke_rrect(bx, by, bs, bs, th.radius_sm, 3.0, th.accent);
            } else {
                c.stroke_rrect(bx, by, bs, bs, th.radius_sm, 1.0, th.border);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_viewer(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    item: Option<&MediaItem>,
    idx: usize,
    total: usize,
    img: Option<&DecodedImg>,
    rot_q: u8,
    zoom_2x: bool,
    del_confirm: bool,
    bt_status: &str,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(Rgba(6, 8, 12, 255));

    // Top bar
    c.fill_rect(0.0, 0.0, w, 54.0, th.bar_bg);
    c.fill_rrect(10.0, 9.0, 74.0, 36.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Grid", 47.0, 32.0, 13.5, true, th.text);

    if let Some(it) = item {
        let info = format!("{}/{}  {}", idx + 1, total, fmt_size(it.size_bytes));
        c.draw_text_right(fonts, &info, w - 12.0, 32.0, 13.0, true, th.accent);
        let short = if it.name.len() > 20 {
            format!("{}...", &it.name[..18])
        } else {
            it.name.clone()
        };
        c.draw_text(fonts, &short, 94.0, 32.0, 13.0, false, th.text);
    }

    // Image viewport (y: 54..h-62)
    let vp_y = 56.0;
    let vp_h = (h - 118.0).max(100.0);
    if let Some(raw) = img {
        let disp = if rot_q % 4 == 0 {
            raw.clone()
        } else {
            rotate_img_90(raw, rot_q)
        };
        let scale_fit = (w / disp.w as f32).min(vp_h / disp.h as f32);
        let scale = if zoom_2x { scale_fit * 2.0 } else { scale_fit };
        let dw = (disp.w as f32 * scale) as i32;
        let dh = (disp.h as f32 * scale) as i32;
        let dx = ((w as i32) - dw) / 2;
        let dy = (vp_y as i32) + ((vp_h as i32) - dh) / 2;
        c.blit_rgb_scaled(dx, dy, dw, dh, disp.w, disp.h, &disp.rgb);
    } else {
        c.draw_text_centered(fonts, "Unable to decode image", w * 0.5, vp_y + vp_h * 0.5, 16.0, true, th.muted);
    }

    if !bt_status.is_empty() {
        c.fill_rrect(24.0, h - 92.0, w - 48.0, 26.0, 6.0, th.surface_hi);
        c.draw_text_centered(fonts, bt_status, w * 0.5, h - 74.0, 12.0, true, th.info);
    }

    // Bottom toolbar (5 crisp buttons: Zoom | Rotate | BT | Next | Del)
    c.fill_rect(0.0, h - 60.0, w, 60.0, th.bar_bg);
    c.fill_rect(0.0, h - 60.0, w, th.border_w, th.border);
    let bw = (w - 16.0) / 5.0;
    let btns = [
        (if zoom_2x { "1x" } else { "2x" }, th.surface_hi, th.text),
        ("Rot", th.surface_hi, th.text),
        ("BT", th.surface_hi, th.info),
        ("Next >", th.surface_hi, th.accent),
        (
            if del_confirm { "SURE?" } else { "Del" },
            if del_confirm { th.danger } else { th.surface_hi },
            if del_confirm { Rgba(255, 255, 255, 255) } else { th.danger },
        ),
    ];
    for (i, (lbl, bg, fg)) in btns.iter().enumerate() {
        let bx = 8.0 + (i as f32) * bw + 3.0;
        c.fill_rrect(bx, h - 50.0, bw - 6.0, 40.0, th.radius_sm, *bg);
        c.stroke_rrect(bx, h - 50.0, bw - 6.0, 40.0, th.radius_sm, th.border_w, th.border);
        c.draw_text_centered(fonts, lbl, bx + (bw - 6.0) * 0.5, h - 25.0, 13.0, true, *fg);
    }
}

pub fn draw_bt_picker(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    devs: &[(String, String)],
    selected: usize,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.fill_rect(0.0, 0.0, w, h, Rgba(0, 0, 0, 175));
    c.fill_rrect(20.0, 86.0, w - 40.0, h - 160.0, th.radius, th.surface);
    c.stroke_rrect(20.0, 86.0, w - 40.0, h - 160.0, th.radius, 2.0, th.info);
    c.draw_text_centered(fonts, "Share via Bluetooth", w * 0.5, 118.0, 17.5, true, th.info);

    if devs.is_empty() {
        c.draw_text_centered(fonts, "No paired Bluetooth devices", w * 0.5, h * 0.46, 14.5, true, th.text);
        c.draw_text_centered(fonts, "Pair a device in Quick -> BT", w * 0.5, h * 0.52, 12.5, false, th.muted);
    } else {
        for (i, (mac, name)) in devs.iter().take(6).enumerate() {
            let ry = 136.0 + (i as f32) * 54.0;
            let sel = i == selected;
            c.fill_rrect(32.0, ry, w - 64.0, 46.0, th.radius_sm, if sel { th.surface_hi } else { th.bg });
            c.stroke_rrect(32.0, ry, w - 64.0, 46.0, th.radius_sm, if sel { 2.0 } else { 1.0 }, if sel { th.accent } else { th.border });
            c.draw_text(fonts, name, 44.0, ry + 21.0, 14.0, true, th.text);
            c.draw_text(fonts, mac, 44.0, ry + 38.0, 11.0, false, th.muted);
        }
    }
    c.draw_text_centered(fonts, "Tap outside or Back to cancel", w * 0.5, h - 90.0, 12.0, false, th.muted);
}
