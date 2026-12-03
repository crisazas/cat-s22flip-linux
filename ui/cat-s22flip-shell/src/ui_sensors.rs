//! Native Rust Sensors, Spirit Level & Hardware Diagnostics App (`--sensors`, WS 21)
//! Reads live STK8BA58 I2C accelerometer, PM8916 battery gauge, CPU thermal/freq,
//! RAM/storage, and live Qualcomm GNSS hardware status.

use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{claim_single_instance, haptic_if, poll_fast, take_app_ipc, SysState};
use crate::theme::Prefs;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

fn read_iio_accel() -> Option<(f32, f32, f32)> {
    let rd = fs::read_dir("/sys/bus/iio/devices").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        let x_p = p.join("in_accel_x_raw");
        let y_p = p.join("in_accel_y_raw");
        let z_p = p.join("in_accel_z_raw");
        if x_p.exists() && y_p.exists() && z_p.exists() {
            let x: f32 = fs::read_to_string(x_p).ok()?.trim().parse().ok()?;
            let y: f32 = fs::read_to_string(y_p).ok()?.trim().parse().ok()?;
            let z: f32 = fs::read_to_string(z_p).ok()?.trim().parse().ok()?;
            // STK8BA58 10-bit +/-2g: ~256 counts = 1.0 g
            return Some((x / 256.0, y / 256.0, z / 256.0));
        }
    }
    None
}

fn read_bat_extra() -> (i32, i32) {
    let mv = fs::read_to_string("/sys/class/power_supply/pm8916-bms-vm/voltage_now")
        .or_else(|_| fs::read_to_string("/sys/class/power_supply/battery/voltage_now"))
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(|u| (u / 1000) as i32)
        .unwrap_or(0);
    // Read PMIC die/board thermal zone as fallback when battery NTC is absent
    let mut tz_c = 0i32;
    if let Ok(rd) = fs::read_dir("/sys/class/thermal") {
        for e in rd.flatten() {
            let p = e.path();
            let ty = fs::read_to_string(p.join("type")).unwrap_or_default();
            if ty.contains("pm8916") || ty.contains("xo") || ty.contains("gpu") {
                if let Ok(t) = fs::read_to_string(p.join("temp")) {
                    if let Ok(mc) = t.trim().parse::<i32>() {
                        if mc > 0 {
                            tz_c = mc / 1000;
                            break;
                        }
                    }
                }
            }
        }
    }
    (mv, tz_c)
}

fn read_cpu_mhz() -> u32 {
    fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map(|khz| khz / 1000)
        .unwrap_or(0)
}

fn read_gps_line() -> String {
    if let Ok(o) = Command::new("mmcli")
        .args(["-m", "any", "--location-get"])
        .stdin(Stdio::null())
        .output()
    {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            for line in s.lines() {
                if let Some(pos) = line.find("$GPGGA") {
                    let p: Vec<&str> = line[pos..].split(',').collect();
                    if p.len() >= 8 {
                        let qual = p[6];
                        let sats = if p[7].is_empty() { "0" } else { p[7] };
                        return if qual != "0" && !qual.is_empty() {
                            format!("GNSS FIX ({} sats)", sats)
                        } else {
                            format!("GNSS Active ({} sats)", sats)
                        };
                    }
                }
            }
            if s.contains("3GPP") {
                return "GNSS Ready (Cell lock)".into();
            }
        }
    }
    "GNSS Idle".into()
}

pub fn run_sensors() {
    claim_single_instance("/tmp/cat-s22flip-sensors.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Sensors & Level".into(),
        app_id: "cat-s22flip-sensors".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut st = SysState::default();
    poll_fast(&mut st);
    let mut accel_opt = read_iio_accel();
    let mut accel = accel_opt.unwrap_or((0.0, 0.0, 1.0));
    let mut smooth = accel;
    let mut zero_off = (0.0f32, 0.0f32);
    let mut bat_mv = 0i32;
    let mut bat_c = 0i32;
    let mut cpu_mhz = read_cpu_mhz();
    let mut gps_line = read_gps_line();
    let mut last_slow = Instant::now();
    let mut dirty = true;

    loop {
        let events = win.poll_events(60);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("sensors") {
            if cmd == "back" {
                sway_cmd("workspace number 1");
            }
        }

        accel_opt = read_iio_accel();
        if let Some(a) = accel_opt {
            accel = a;
            smooth.0 = smooth.0 * 0.65 + a.0 * 0.35;
            smooth.1 = smooth.1 * 0.65 + a.1 * 0.35;
            smooth.2 = smooth.2 * 0.65 + a.2 * 0.35;
            dirty = true;
        }

        if last_slow.elapsed() >= Duration::from_secs(2) {
            last_slow = Instant::now();
            poll_fast(&mut st);
            let (mv, tc) = read_bat_extra();
            bat_mv = mv;
            bat_c = tc;
            cpu_mhz = read_cpu_mhz();
            gps_line = read_gps_line();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                fonts.reload_if_changed(prefs.font_style);
            }
            dirty = true;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match act {
                        KeyAction::Home | KeyAction::Back => {
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::Enter => {
                            // Calibrate / Zero bubble level to current surface
                            zero_off = (smooth.0, smooth.1);
                            dirty = true;
                        }
                        KeyAction::Backspace => {
                            zero_off = (0.0, 0.0);
                            dirty = true;
                        }
                        _ => {}
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    if y < 52.0 && x < 92.0 {
                        sway_cmd("workspace number 1");
                    } else if y < 52.0 && x > w - 96.0 {
                        zero_off = (smooth.0, smooth.1);
                        dirty = true;
                    } else if y >= 64.0 && y < 320.0 {
                        zero_off = (0.0, 0.0);
                        dirty = true;
                    }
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
            canvas.draw_text_centered(&mut fonts, "Sensors & Level", w * 0.5, 32.0, 16.5, true, th.accent);
            canvas.fill_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, th.surface_hi);
            canvas.draw_text_centered(&mut fonts, "Zero", w - 48.0, 31.0, 12.5, true, th.accent);

            // Bullseye Spirit Level (STK8BA58 real accelerometer)
            let cx = w * 0.5;
            let cy = 178.0;
            let r_outer = 96.0;
            let ax = smooth.0 - zero_off.0;
            let ay = smooth.1 - zero_off.1;
            let az = smooth.2;
            let roll_deg = ax.atan2(az.abs().max(0.05)).to_degrees();
            let pitch_deg = ay.atan2(az.abs().max(0.05)).to_degrees();
            let g_mag = (accel.0 * accel.0 + accel.1 * accel.1 + accel.2 * accel.2).sqrt();
            let is_level = roll_deg.abs() < 2.0 && pitch_deg.abs() < 2.0;

            canvas.fill_circle(cx, cy, r_outer, th.surface);
            canvas.stroke_circle(cx, cy, r_outer, 2.0, if is_level { th.ok } else { th.border });
            canvas.stroke_circle(cx, cy, r_outer * 0.55, 1.0, th.border);
            canvas.stroke_circle(cx, cy, 18.0, 1.5, if is_level { th.ok } else { th.accent });
            canvas.draw_line(cx - r_outer, cy, cx + r_outer, cy, 1.0, th.border);
            canvas.draw_line(cx, cy - r_outer, cx, cy + r_outer, 1.0, th.border);

            // Moving bubble
            let mut bx = (ax * 115.0).clamp(-r_outer + 18.0, r_outer - 18.0);
            let mut by = (-ay * 115.0).clamp(-r_outer + 18.0, r_outer - 18.0);
            let dist = (bx * bx + by * by).sqrt();
            if dist > r_outer - 18.0 {
                let s = (r_outer - 18.0) / dist;
                bx *= s;
                by *= s;
            }
            canvas.fill_circle(cx + bx, cy + by, 15.0, if is_level { th.ok } else { th.accent });
            canvas.fill_circle(cx + bx - 4.0, cy + by - 4.0, 4.0, Rgba(255, 255, 255, 160));

            let deg_txt = if accel_opt.is_some() {
                format!("Roll {:+.1}°   Pitch {:+.1}°   {:.2} g", roll_deg, pitch_deg, g_mag)
            } else {
                "Accelerometer (STK8BA58) not loaded".to_string()
            };
            canvas.draw_text_centered(
                &mut fonts,
                &deg_txt,
                w * 0.5,
                298.0,
                13.5,
                true,
                if accel_opt.is_none() { th.danger } else if is_level { th.ok } else { th.text },
            );

            // Live Hardware Telemetry Grid (2x3)
            let cw = (w - 38.0) * 0.5;
            let therm_txt = if bat_c > 0 {
                format!("CPU {}°C  PMIC {}°C", st.cpu_temp_c, bat_c)
            } else {
                format!("CPU {}°C", st.cpu_temp_c)
            };
            let accel_txt = if accel_opt.is_some() {
                format!("{:+.2} {:+.2} {:+.2}", accel.0, accel.1, accel.2)
            } else {
                "No IIO sensor".into()
            };
            let cards = [
                ("Battery", format!("{}%  {}mV", st.bat_pct, bat_mv), if st.bat_charging { th.ok } else { th.accent }),
                ("Thermal", therm_txt, th.info),
                ("CPU Clock", format!("{} MHz (4x A53)", cpu_mhz), th.text),
                ("Memory", format!("{} / {} MB", st.ram_used_mb, st.ram_total_mb), th.purple),
                ("Accel XYZ", accel_txt, if accel_opt.is_some() { th.ok } else { th.danger }),
                ("GNSS / GPS", gps_line.clone(), th.accent),
            ];
            for (i, (k, v, col)) in cards.iter().enumerate() {
                let col_i = i % 2;
                let row_i = i / 2;
                let x = 14.0 + (col_i as f32) * (cw + 10.0);
                let y = 318.0 + (row_i as f32) * 68.0;
                canvas.fill_rrect(x, y, cw, 60.0, th.radius_sm, th.surface);
                canvas.stroke_rrect(x, y, cw, 60.0, th.radius_sm, 1.2, th.border);
                canvas.draw_text(&mut fonts, k, x + 10.0, y + 22.0, 11.2, true, th.muted);
                canvas.draw_text(&mut fonts, v, x + 10.0, y + 46.0, 12.2, true, *col);
            }

            canvas.draw_text_centered(
                &mut fonts,
                "OK: Zero Level  |  C: Reset  |  STK8BA58 Live I2C",
                w * 0.5,
                h - 14.0,
                10.8,
                false,
                th.muted,
            );

            win.present(&canvas);
            dirty = false;
        }
    }
}
