use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::gfx::{
    Canvas, FontCache, Rgba, C_AMBER, C_AMBER_DIM, C_BAR_BG, C_BLUE, C_BORDER, C_GREEN, C_MUTED,
    C_TEXT,
};
use crate::sys::{
    claim_single_instance, haptic, launch_detached, poll_fast, spawn_background_poller, SysState,
};
use crate::wayland::{InputEvent, WaylandWindow, WindowMode};

pub fn run_bar() {
    claim_single_instance("/tmp/cat-s22flip-bar.pid");
    let state = Arc::new(Mutex::new(SysState::default()));
    {
        let mut st = state.lock().unwrap();
        poll_fast(&mut st);
    }
    spawn_background_poller(Arc::clone(&state));

    let mut win = WaylandWindow::connect(WindowMode::TopBar { height: 36 });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut last_draw = Instant::now() - Duration::from_secs(10);

    loop {
        let events = win.poll_events(250);
        if win.state.closed {
            break;
        }
        for ev in events {
            if let InputEvent::TouchUp(x, _y) = ev {
                haptic(25);
                if x < 110.0 {
                    // Tapping left clock/mode brings Home forward
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--home"]);
                } else {
                    // Tapping status icons opens Quick Settings
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--settings"]);
                }
            }
        }

        if last_draw.elapsed() >= Duration::from_millis(500) {
            let snap = {
                let mut st = state.lock().unwrap();
                poll_fast(&mut st);
                st.clone()
            };
            canvas.resize(win.state.width, win.state.height);
            draw_bar(&mut canvas, &mut fonts, &snap);
            win.present(&canvas);
            last_draw = Instant::now();
        }
    }
}

fn draw_bar(c: &mut Canvas, fonts: &mut FontCache, st: &SysState) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(C_BAR_BG);
    c.fill_rect(0.0, h - 1.5, w, 1.5, C_BORDER);

    // Left: Clock
    c.draw_text(fonts, &st.time_str, 12.0, 24.0, 17.0, true, C_TEXT);

    // Input mode pill [abc / ABC / 123]
    let mode_lbl = st.input_mode.as_str();
    let pill_bg = if mode_lbl == "123" {
        Rgba(26, 46, 72, 255)
    } else if mode_lbl == "ABC" {
        C_AMBER_DIM
    } else {
        Rgba(28, 36, 50, 255)
    };
    let pill_fg = if mode_lbl == "123" {
        C_BLUE
    } else {
        C_AMBER
    };
    c.fill_rrect(74.0, 7.0, 44.0, 22.0, 6.0, pill_bg);
    c.draw_text_centered(fonts, mode_lbl, 96.0, 22.5, 12.5, true, pill_fg);

    // Torch badge if ON
    if st.torch_on {
        c.fill_rrect(126.0, 7.0, 56.0, 22.0, 6.0, C_AMBER);
        c.draw_text_centered(fonts, "TORCH", 154.0, 22.5, 11.5, true, Rgba(11, 15, 23, 255));
    }

    // Right side icons (right-to-left)
    let mut rx = w - 10.0;

    // Battery graphic + percent
    let bat_col = if st.bat_charging {
        C_GREEN
    } else if st.bat_pct <= 20 {
        Rgba(239, 68, 68, 255)
    } else {
        C_TEXT
    };
    let bat_str = if st.bat_charging {
        format!("+{}%", st.bat_pct)
    } else {
        format!("{}%", st.bat_pct)
    };
    c.draw_text_right(fonts, &bat_str, rx, 23.5, 14.0, true, bat_col);
    rx -= fonts.measure(&bat_str, 14.0, true) + 6.0;

    // Battery body
    let bx = rx - 24.0;
    c.stroke_rrect(bx, 11.0, 22.0, 14.0, 3.0, 1.5, bat_col);
    c.fill_rect(bx + 22.0, 15.0, 2.5, 6.0, bat_col);
    let fill_w = ((18.0 * st.bat_pct as f32) / 100.0).clamp(1.0, 18.0);
    c.fill_rect(bx + 2.0, 13.0, fill_w, 10.0, bat_col);
    rx = bx - 12.0;

    // Wi-Fi indicator
    let wifi_col = if !st.wifi_enabled {
        Rgba(75, 85, 100, 255)
    } else if !st.wifi_ssid.is_empty() {
        C_GREEN
    } else {
        C_AMBER
    };
    c.draw_icon("wifi", rx - 8.0, 18.0, 18.0, wifi_col);
    rx -= 26.0;

    // Bluetooth indicator
    let bt_col = if st.bt_enabled {
        C_BLUE
    } else {
        Rgba(70, 80, 96, 255)
    };
    c.draw_icon("bt", rx - 6.0, 18.0, 17.0, bt_col);
    rx -= 24.0;

    // Volume %
    let vol_s = format!("V{}", st.volume_pct);
    c.draw_text_right(fonts, &vol_s, rx, 23.0, 13.0, false, C_MUTED);
}
