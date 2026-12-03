use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{handle_hardware_button, is_sway, sway_cmd, sway_focused_ws_is_empty};
use crate::sys::{
    claim_single_instance, haptic_if, is_shell_window_alive, launch_detached, local_time_date_fmt,
    poll_fast, spawn_bar_poller, SysState,
};
use crate::theme::{Prefs, Theme};
use crate::ui_notifs::{notif_history_count, notif_is_paused};
use crate::wayland::{InputEvent, WaylandWindow, WindowMode};

pub fn run_bar() {
    claim_single_instance("/tmp/cat-s22flip-bar.pid");
    let state = Arc::new(Mutex::new(SysState::default()));
    {
        let mut st = state.lock().unwrap();
        poll_fast(&mut st);
    }
    spawn_bar_poller(Arc::clone(&state));

    let mut win = WaylandWindow::connect(WindowMode::TopBar { height: 36 });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut last_guard = Instant::now();
    let mut last_notif_poll = Instant::now() - Duration::from_secs(10);
    let mut notif_cnt: usize = 0;
    let mut notif_dnd = false;
    let mut missing_ticks: u32 = 0;
    let mut empty_ws_ticks: u32 = 0;
    let mut touch_down_y: f32 = 0.0;
    let mut pulled_down = false;
    let mut last_input_mode = String::new();

    loop {
        let events = win.poll_events(70);
        if win.state.closed {
            break;
        }
        for ev in events {
            match ev {
                InputEvent::TouchDown(_x, y) => {
                    touch_down_y = y;
                    pulled_down = false;
                }
                InputEvent::TouchMove(_x, y) => {
                    if y - touch_down_y >= 12.0 {
                        pulled_down = true;
                    }
                }
                InputEvent::TouchUp(x, _y) => {
                    let in_call = state.lock().map(|s| s.active_call.is_some()).unwrap_or(false);
                    if !pulled_down && in_call && x >= 100.0 && x < 310.0 {
                        // Tap green IN-CALL banner -> jump straight back to Active Call controls!
                        haptic_if(prefs.haptics, 22);
                        crate::sys::send_shell_ipc("phone");
                        if is_sway() {
                            sway_cmd("workspace number 1");
                        }
                    } else if is_sway() {
                        if !pulled_down && x < 100.0 {
                            handle_hardware_button("home");
                        } else {
                            // Pulling down or tapping the top bar opens the full Quick Settings + Alerts shade!
                            handle_hardware_button("quick");
                        }
                    } else {
                        haptic_if(prefs.haptics, 22);
                        if !pulled_down && x < 100.0 {
                            launch_detached("/usr/local/bin/cat-s22flip-shell", &["--home"]);
                        } else {
                            launch_detached("/usr/local/bin/cat-s22flip-shell", &["--settings"]);
                        }
                    }
                    pulled_down = false;
                }
                _ => {}
            }
        }

        // Guard: keep Home alive and return to ws 1 if a workspace stays empty for ~9s
        if last_guard.elapsed() >= Duration::from_millis(1500) {
            last_guard = Instant::now();
            if sway_focused_ws_is_empty() {
                empty_ws_ticks = empty_ws_ticks.saturating_add(1);
                if empty_ws_ticks >= 6 {
                    sway_cmd("workspace number 1");
                    empty_ws_ticks = 0;
                }
            } else {
                empty_ws_ticks = 0;
            }
            if is_shell_window_alive() {
                missing_ticks = 0;
            } else {
                missing_ticks = missing_ticks.saturating_add(1);
                if missing_ticks == 2 {
                    if is_sway() {
                        sway_cmd("workspace number 1");
                    }
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--home"]);
                } else if missing_ticks > 8 {
                    missing_ticks = 0;
                }
            }
        }

        if last_notif_poll.elapsed() >= Duration::from_secs(3) {
            last_notif_poll = Instant::now();
            notif_cnt = notif_history_count();
            notif_dnd = notif_is_paused();
        }

        let cur_input_mode = std::fs::read_to_string("/run/cat-s22flip-mode")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "abc".to_string());
        let mode_changed = cur_input_mode != last_input_mode;
        let resized = canvas.w != win.state.width || canvas.h != win.state.height;
        if resized || mode_changed || last_draw.elapsed() >= Duration::from_millis(1000) {
            last_input_mode = cur_input_mode;
            prefs = Prefs::load();
            fonts.reload_if_changed(prefs.font_style);
            let th = prefs.theme_colors();
            let snap = {
                let mut st = state.lock().unwrap();
                poll_fast(&mut st);
                let (ts, ds) = local_time_date_fmt(prefs.clock_24h);
                st.time_str = ts;
                st.date_str = ds;
                st.clone()
            };
            canvas.resize(win.state.width, win.state.height);
            draw_bar(&mut canvas, &mut fonts, &snap, &th, notif_cnt, notif_dnd);
            win.present(&canvas);
            last_draw = Instant::now();
        }
    }
}

fn draw_bar(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    notif_cnt: usize,
    notif_dnd: bool,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bar_bg);
    c.fill_rect(0.0, h - th.border_w, w, th.border_w, th.border);

    // Left: Clock
    c.draw_text(fonts, &st.time_str, 10.0, 24.0, 16.5, true, th.text);
    let clock_w = fonts.measure(&st.time_str, 16.5, true);

    // Input mode pill [abc / ABC / 123]
    let mode_lbl = st.input_mode.as_str();
    let pill_x = (16.0 + clock_w).max(66.0);
    let (pill_bg, pill_fg) = if th.is_light {
        if mode_lbl == "123" {
            (th.accent, th.accent_fg)
        } else {
            (th.surface_hi, th.text)
        }
    } else if mode_lbl == "123" {
        (th.info_dim, th.info)
    } else if mode_lbl == "ABC" {
        (th.accent_dim, th.accent)
    } else {
        (th.surface_hi, th.accent)
    };
    c.fill_rrect(pill_x, 7.0, 42.0, 22.0, 5.0, pill_bg);
    if th.is_light {
        c.stroke_rrect(pill_x, 7.0, 42.0, 22.0, 5.0, 1.5, th.border);
    }
    c.draw_text_centered(fonts, mode_lbl, pill_x + 21.0, 22.5, 12.0, true, pill_fg);

    // Active Call return-to-call banner takes priority so user can never lose an ongoing call!
    let bx_pill = pill_x + 48.0;
    if let Some(ref call) = st.active_call {
        let lbl = if call.state == "ringing-in" {
            "RINGING (Tap)".to_string()
        } else {
            let short_n: String = call.number.chars().take(10).collect();
            format!("CALL {}", short_n)
        };
        let cw = (fonts.measure(&lbl, 11.5, true) + 16.0).clamp(84.0, 146.0);
        c.fill_rrect(bx_pill, 6.0, cw, 24.0, 6.0, th.ok);
        c.draw_text_centered(
            fonts,
            &lbl,
            bx_pill + cw * 0.5,
            22.5,
            11.5,
            true,
            Rgba(10, 14, 20, 255),
        );
    } else if st.torch_on {
        c.fill_rrect(bx_pill, 7.0, 54.0, 22.0, 5.0, th.accent);
        c.draw_text_centered(fonts, "TORCH", bx_pill + 27.0, 22.5, 11.0, true, th.accent_fg);
    } else if notif_dnd {
        c.fill_rrect(bx_pill, 7.0, 44.0, 22.0, 5.0, th.danger);
        c.draw_text_centered(fonts, "DND", bx_pill + 22.0, 22.5, 11.0, true, Rgba(255, 255, 255, 255));
    } else if notif_cnt > 0 {
        let lbl = format!("! {}", notif_cnt.min(99));
        c.fill_rrect(bx_pill, 7.0, 46.0, 22.0, 5.0, th.accent);
        c.draw_text_centered(fonts, &lbl, bx_pill + 23.0, 22.5, 11.5, true, th.accent_fg);
    } else {
        c.draw_icon_themed("bell", bx_pill + 12.0, 18.0, 16.0, th.muted, th.bar_bg, th.accent);
    }

    // Right side icons (right-to-left)
    let mut rx = w - 10.0;

    // Battery graphic + percent
    let bat_col = if st.bat_charging {
        th.ok
    } else if st.bat_pct <= 20 {
        th.danger
    } else {
        th.text
    };
    let bat_str = if st.bat_charging {
        format!("+{}%", st.bat_pct)
    } else {
        format!("{}%", st.bat_pct)
    };
    c.draw_text_right(fonts, &bat_str, rx, 23.5, 13.5, true, bat_col);
    rx -= fonts.measure(&bat_str, 13.5, true) + 6.0;

    // Battery body
    let bx = rx - 24.0;
    c.stroke_rrect(bx, 11.0, 22.0, 14.0, 2.5, 1.5, bat_col);
    c.fill_rect(bx + 22.0, 15.0, 2.5, 6.0, bat_col);
    let fill_w = ((18.0 * st.bat_pct as f32) / 100.0).clamp(1.0, 18.0);
    c.fill_rect(bx + 2.0, 13.0, fill_w, 10.0, bat_col);
    rx = bx - 12.0;

    // Wi-Fi indicator
    let wifi_col = if !st.wifi_enabled {
        Rgba(th.muted.0, th.muted.1, th.muted.2, 110)
    } else if !st.wifi_ssid.is_empty() {
        th.ok
    } else {
        th.accent
    };
    c.draw_icon_themed("wifi", rx - 8.0, 18.0, 18.0, wifi_col, th.bar_bg, th.accent);
    rx -= 24.0;

    // Cellular signal bars + 4G/3G/2G indicator (live from QMI QRTR)
    if st.cell_reg == "registered" {
        let bars: i32 = if st.cell_pct >= 75 {
            4
        } else if st.cell_pct >= 50 {
            3
        } else if st.cell_pct >= 25 {
            2
        } else if st.cell_pct > 0 {
            1
        } else {
            0
        };
        let b0x = rx - 18.0;
        for i in 0..4 {
            let bh = 4.0 + (i as f32) * 3.0;
            let by = 24.0 - bh;
            let col = if i < bars { th.ok } else { Rgba(th.muted.0, th.muted.1, th.muted.2, 100) };
            c.fill_rect(b0x + (i as f32) * 4.5, by, 3.0, bh, col);
        }
        rx = b0x - 4.0;
        let tech_short = if st.cell_tech.contains("4G") || st.cell_tech.contains("LTE") {
            "4G"
        } else if st.cell_tech.contains("3G") || st.cell_tech.contains("UMTS") {
            "3G"
        } else if st.cell_tech.contains("2G") || st.cell_tech.contains("GSM") {
            "2G"
        } else {
            ""
        };
        if !tech_short.is_empty() {
            c.draw_text_right(fonts, tech_short, rx, 23.0, 11.5, true, th.ok);
            rx -= fonts.measure(tech_short, 11.5, true) + 6.0;
        }
    } else if st.cell_sim == "pin-required" {
        c.draw_text_right(fonts, "PIN", rx, 23.0, 11.0, true, th.accent);
        rx -= fonts.measure("PIN", 11.0, true) + 6.0;
    }

    // Bluetooth indicator
    if st.bt_enabled {
        c.draw_icon_themed("bt", rx - 6.0, 18.0, 16.0, th.info, th.bar_bg, th.accent);
        rx -= 20.0;
    }

    // Volume level
    let vol_s = format!("V{}", st.volume_pct);
    c.draw_text_right(fonts, &vol_s, rx, 23.0, 12.5, false, th.muted);
}
