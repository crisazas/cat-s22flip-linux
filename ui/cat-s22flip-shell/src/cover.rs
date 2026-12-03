use std::fs;
use std::io::Write;
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sys::{claim_single_instance, local_time_date_fmt, poll_fast, SysState};
use crate::theme::{CoverStyle, Prefs, Theme};

const COVER_W: u32 = 128;
const COVER_H: u32 = 128;
const EXT_BL: &str = "/sys/class/leds/white:ext_backlight/brightness";
const COVER_PID: &str = "/tmp/cat-s22flip-cover-clock.pid";

pub fn find_cover_fb() -> Option<String> {
    let rd = fs::read_dir("/sys/class/graphics").ok()?;
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("fb"))
        .collect();
    names.sort();
    for fb in names {
        let name_path = format!("/sys/class/graphics/{}/name", fb);
        let Ok(name) = fs::read_to_string(&name_path) else {
            continue;
        };
        if name.contains("cover") || name.contains("cat-s22flip-cov") {
            let dev = format!("/dev/{}", fb);
            if fs::metadata(&dev).is_ok() {
                return Some(dev);
            }
        }
    }
    None
}

pub fn set_cover_backlight(on: bool) {
    let _ = fs::write(EXT_BL, if on { "1\n" } else { "0\n" });
}

fn rgba_to_rgb565_le(r: u8, g: u8, b: u8) -> [u8; 2] {
    let v: u16 = (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3);
    v.to_le_bytes()
}

pub fn unblank_cover_fb(fb_dev: &str) {
    if let Some(fb_name) = fb_dev.rsplit('/').next() {
        let _ = fs::write(format!("/sys/class/graphics/{}/blank", fb_name), "0\n");
    }
}

pub fn write_canvas_to_cover(canvas: &Canvas, fb_dev: &str) {
    unblank_cover_fb(fb_dev);
    let src = canvas.pixmap.data();
    let mut out = vec![0u8; (COVER_W * COVER_H * 2) as usize];
    let n = (COVER_W * COVER_H) as usize;
    for i in 0..n {
        let o = i * 4;
        if o + 2 >= src.len() {
            break;
        }
        let px = rgba_to_rgb565_le(src[o], src[o + 1], src[o + 2]);
        out[i * 2] = px[0];
        out[i * 2 + 1] = px[1];
    }
    if let Ok(mut f) = fs::OpenOptions::new().write(true).open(fb_dev) {
        let _ = f.write_all(&out);
    }
}

pub fn cover_clear(fb_dev: &str) {
    let zeros = vec![0u8; (COVER_W * COVER_H * 2) as usize];
    if let Ok(mut f) = fs::OpenOptions::new().write(true).open(fb_dev) {
        let _ = f.write_all(&zeros);
    }
}

pub fn cover_off() {
    claim_single_instance(COVER_PID);
    set_cover_backlight(false);
    if let Some(fb) = find_cover_fb() {
        cover_clear(&fb);
    }
    let _ = fs::remove_file(COVER_PID);
}

/// Blit a live RGB24 camera frame (center-cropped square) to the 128x128 outer cover screen.
pub fn present_camera_rgb24(
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
    mirror_x: bool,
    accent: Rgba,
    flash_white: bool,
) {
    let Some(fb) = find_cover_fb() else {
        return;
    };
    if src_w == 0 || src_h == 0 || rgb.len() < src_w * src_h * 3 {
        return;
    }

    let side = src_w.min(src_h);
    let ox = (src_w - side) / 2;
    let oy = (src_h - side) / 2;
    let border_px = rgba_to_rgb565_le(accent.0, accent.1, accent.2);
    let mut out = vec![0u8; (COVER_W * COVER_H * 2) as usize];

    // When the flip lid is unfolded for camera use, the 1.44" outer cover screen
    // is physically rotated 180 degrees relative to its closed-lid orientation.
    for y in 0..(COVER_H as usize) {
        let sy = oy + (((COVER_H as usize - 1) - y) * side) / (COVER_H as usize);
        let row_off = y * (COVER_W as usize) * 2;
        let is_border_y = y < 2 || y >= (COVER_H as usize - 2);
        for x in 0..(COVER_W as usize) {
            let idx = row_off + x * 2;
            if is_border_y || x < 2 || x >= (COVER_W as usize - 2) {
                out[idx] = border_px[0];
                out[idx + 1] = border_px[1];
                continue;
            }
            if flash_white {
                out[idx] = 0xFF;
                out[idx + 1] = 0xFF;
                continue;
            }
            // Under 180-deg flip, keeping x un-reversed yields a true selfie mirror.
            let ux = if mirror_x {
                x
            } else {
                (COVER_W as usize - 1) - x
            };
            let sx = ox + (ux * side) / (COVER_W as usize);
            let si = (sy * src_w + sx) * 3;
            let px = rgba_to_rgb565_le(rgb[si], rgb[si + 1], rgb[si + 2]);
            out[idx] = px[0];
            out[idx + 1] = px[1];
        }
    }

    unblank_cover_fb(&fb);
    if let Ok(mut f) = fs::OpenOptions::new().write(true).open(&fb) {
        let _ = f.write_all(&out);
    }
    set_cover_backlight(true);
}

/// Render the themed outer cover clock and keep backlight on for `secs` (0 = stay on).
pub fn run_cover_show(secs_override: Option<u32>) {
    claim_single_instance(COVER_PID);
    let Some(fb) = find_cover_fb() else {
        return;
    };
    let prefs = Prefs::load();
    let th = prefs.cover_theme_colors();
    let duration_s = secs_override.unwrap_or(prefs.cover_secs);

    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(COVER_W, COVER_H);
    let mut st = SysState::default();
    poll_fast(&mut st);
    let (ts, ds) = local_time_date_fmt(prefs.clock_24h);
    st.time_str = ts;
    st.date_str = ds;

    draw_cover_face(&mut canvas, &mut fonts, &st, &th, &prefs);
    write_canvas_to_cover(&canvas, &fb);
    set_cover_backlight(true);

    if duration_s > 0 {
        let end = Instant::now() + Duration::from_secs(duration_s as u64);
        let mut last_min = st.time_str.clone();
        while Instant::now() < end {
            thread::sleep(Duration::from_millis(250));
            // Refresh if minute ticked
            let (ts2, ds2) = local_time_date_fmt(prefs.clock_24h);
            if ts2 != last_min {
                last_min = ts2.clone();
                poll_fast(&mut st);
                st.time_str = ts2;
                st.date_str = ds2;
                draw_cover_face(&mut canvas, &mut fonts, &st, &th, &prefs);
                write_canvas_to_cover(&canvas, &fb);
            }
        }
        set_cover_backlight(false);
        cover_clear(&fb);
    }
    let _ = fs::remove_file(COVER_PID);
}

fn draw_cover_face(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
) {
    let w = COVER_W as f32;
    let h = COVER_H as f32;
    c.clear(th.bg);

    if th.matrix_rain {
        c.draw_matrix_rain(fonts, 1.5);
    }

    // High-priority ringing alarm face on outer cover screen (works with lid closed!)
    if let Ok(ring) = fs::read_to_string("/tmp/cat-s22flip-alarm-ringing") {
        let parts: Vec<&str> = ring.trim().split('\t').collect();
        let hm = parts.first().copied().filter(|s| !s.is_empty()).unwrap_or(&st.time_str);
        let lbl = parts.get(1).copied().filter(|s| !s.is_empty()).unwrap_or("Alarm");
        c.clear(th.danger_dim);
        c.fill_rect(0.0, 0.0, w, 24.0, th.danger);
        c.draw_text_centered(fonts, "ALARM!", w * 0.5, 17.5, 13.5, true, Rgba(255, 255, 255, 255));
        c.draw_text_centered(fonts, hm, w * 0.5, 62.0, 34.0, true, Rgba(255, 255, 255, 255));
        let short_lbl: String = lbl.chars().take(14).collect();
        c.draw_text_centered(fonts, &short_lbl, w * 0.5, 88.0, 12.5, true, th.accent);
        c.fill_rect(8.0, 100.0, w - 16.0, 20.0, th.surface);
        c.draw_text_centered(fonts, "OPEN LID", w * 0.5, 114.0, 10.5, true, th.text);
        return;
    }

    match prefs.cover_style {
        CoverStyle::Digital => {
            c.fill_rect(0.0, 0.0, w, 4.0, th.accent);
            c.draw_text_centered(fonts, "CAT S22", w * 0.5, 19.0, 11.0, true, th.accent);
            c.fill_rect(10.0, 24.0, w - 20.0, 1.5, th.border);

            let t_sz = if prefs.clock_24h { 34.0 } else { 24.0 };
            c.draw_text_centered(fonts, &st.time_str, w * 0.5, 62.0, t_sz, true, th.text);
            c.draw_text_centered(fonts, &st.date_str, w * 0.5, 82.0, 12.5, false, th.muted);

            c.fill_rect(10.0, 91.0, w - 20.0, 1.5, th.border);
            draw_cover_bat(c, fonts, st, th, 14.0, 98.0, w - 28.0);
        }
        CoverStyle::Retro => {
            // Classic retro framed pixel-style face
            c.stroke_rrect(4.0, 4.0, w - 8.0, h - 8.0, 4.0, 2.0, th.border);
            c.fill_rect(6.0, 6.0, w - 12.0, 16.0, th.accent);
            c.draw_text_centered(
                fonts,
                if st.bat_charging { "CHARGING" } else { "READY" },
                w * 0.5,
                18.0,
                10.5,
                true,
                th.accent_fg,
            );
            let t_sz = if prefs.clock_24h { 33.0 } else { 23.0 };
            c.draw_text_centered(fonts, &st.time_str, w * 0.5, 62.0, t_sz, true, th.text);
            c.draw_text_centered(fonts, &st.date_str, w * 0.5, 84.0, 12.0, true, th.muted);
            let btxt = format!("BAT {}%", st.bat_pct);
            c.draw_text_centered(fonts, &btxt, w * 0.5, 112.0, 12.0, true, th.text);
        }
        CoverStyle::Minimal => {
            let t_sz = if prefs.clock_24h { 38.0 } else { 26.0 };
            c.draw_text_centered(fonts, &st.time_str, w * 0.5, 68.0, t_sz, true, th.text);
            let btxt = if st.bat_charging {
                format!("+{}%", st.bat_pct)
            } else {
                format!("{}%", st.bat_pct)
            };
            c.draw_text_centered(fonts, &btxt, w * 0.5, 102.0, 14.0, true, th.accent);
        }
        CoverStyle::Info => {
            c.fill_rect(0.0, 0.0, w, 3.0, th.accent);
            let t_sz = if prefs.clock_24h { 30.0 } else { 22.0 };
            c.draw_text_centered(fonts, &st.time_str, w * 0.5, 36.0, t_sz, true, th.text);
            c.draw_text_centered(fonts, &st.date_str, w * 0.5, 53.0, 11.5, false, th.accent);
            c.fill_rect(8.0, 60.0, w - 16.0, 1.5, th.border);
            c.draw_text(fonts, "BAT", 10.0, 77.0, 11.0, true, th.muted);
            c.draw_text_right(
                fonts,
                &format!("{}%{}", st.bat_pct, if st.bat_charging { "+" } else { "" }),
                w - 10.0,
                77.0,
                11.0,
                true,
                th.ok,
            );
            c.draw_text(fonts, "CPU", 10.0, 95.0, 11.0, true, th.muted);
            c.draw_text_right(fonts, &format!("{} C", st.cpu_temp_c), w - 10.0, 95.0, 11.0, true, th.text);
            c.draw_text(fonts, "RAM", 10.0, 113.0, 11.0, true, th.muted);
            c.draw_text_right(
                fonts,
                &format!("{}M", st.ram_used_mb),
                w - 10.0,
                113.0,
                11.0,
                true,
                th.info,
            );
        }
    }
}

fn draw_cover_bat(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    x: f32,
    y: f32,
    w: f32,
) {
    let col = if st.bat_charging {
        th.ok
    } else if st.bat_pct <= 20 {
        th.danger
    } else {
        th.accent
    };
    c.stroke_rrect(x, y, w, 9.0, 2.0, 1.5, th.border);
    let fw = ((w - 4.0) * (st.bat_pct as f32 / 100.0)).clamp(2.0, w - 4.0);
    c.fill_rect(x + 2.0, y + 2.0, fw, 5.0, col);
    let lbl = if st.bat_charging {
        format!("CHG {}%", st.bat_pct)
    } else {
        format!("BAT {}%", st.bat_pct)
    };
    c.draw_text_centered(fonts, &lbl, x + w * 0.5, y + 23.0, 11.5, true, col);
}
