use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{parse_json, sway_cmd, JVal};
use crate::sys::{claim_single_instance, haptic_if};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Debug)]
pub struct NotifItem {
    pub id: i64,
    pub app: String,
    pub summary: String,
    pub body: String,
    pub urgency: String,
    pub age_label: String,
}

fn run_dunstctl(args: &[&str]) -> String {
    Command::new("dunstctl")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

pub fn notif_history_count() -> usize {
    load_notifications().len()
}

pub fn notif_is_paused() -> bool {
    run_dunstctl(&["is-paused"]).trim().eq_ignore_ascii_case("true")
}

pub fn notif_toggle_dnd() {
    let _ = run_dunstctl(&["set-paused", "toggle"]);
}

pub fn notif_clear_all() {
    let _ = run_dunstctl(&["close-all"]);
    let _ = run_dunstctl(&["history-clear"]);
}

fn get_uptime_us() -> i64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|secs| (secs * 1_000_000.0) as i64)
        .unwrap_or(0)
}

fn format_age(delta_secs: i64) -> String {
    if delta_secs < 60 {
        "now".into()
    } else if delta_secs < 3600 {
        format!("{}m ago", delta_secs / 60)
    } else if delta_secs < 86400 {
        format!("{}h ago", delta_secs / 3600)
    } else {
        format!("{}d ago", delta_secs / 86400)
    }
}

fn jdata_str(obj: &JVal, key: &str) -> String {
    obj.get(key)
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn jdata_i64(obj: &JVal, key: &str) -> i64 {
    obj.get(key)
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
}

pub fn load_notifications() -> Vec<NotifItem> {
    let raw = run_dunstctl(&["history"]);
    let Some(root) = parse_json(&raw) else {
        return Vec::new();
    };
    let Some(outer) = root.get("data").and_then(|v| v.as_arr()) else {
        return Vec::new();
    };
    let Some(list) = outer.first().and_then(|v| v.as_arr()) else {
        return Vec::new();
    };
    let now_us = get_uptime_us();
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let id = jdata_i64(item, "id");
        let app = jdata_str(item, "appname");
        let summary = jdata_str(item, "summary");
        let body = jdata_str(item, "body").replace('\n', " ");
        // Never clutter Notification Center with transient Volume/Flashlight OSD banners
        if app.eq_ignore_ascii_case("OSD")
            || summary.starts_with("Volume ")
            || summary.starts_with("Flashlight:")
        {
            continue;
        }
        let urgency = jdata_str(item, "urgency");
        let ts = jdata_i64(item, "timestamp");
        let age = if ts > 0 && now_us > ts {
            format_age((now_us - ts) / 1_000_000)
        } else {
            "recent".into()
        };
        out.push(NotifItem {
            id,
            app: if app.is_empty() { "System".into() } else { app },
            summary: if summary.is_empty() { "(No title)".into() } else { summary },
            body,
            urgency,
            age_label: age,
        });
    }
    out
}

fn truncate_text(fonts: &mut FontCache, s: &str, px: f32, bold: bool, max_w: f32) -> String {
    if fonts.measure(s, px, bold) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut next = out.clone();
        next.push(ch);
        if fonts.measure(&format!("{}...", next), px, bold) > max_w {
            break;
        }
        out = next;
    }
    format!("{}...", out)
}

pub fn run_notifs() {
    claim_single_instance("/tmp/cat-s22flip-notifs.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Notifications".into(),
        app_id: "cat-s22flip-notifs".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();
    let mut items = load_notifications();
    let mut paused = notif_is_paused();
    let mut selected: usize = 0;
    let mut scroll: usize = 0;
    let mut dirty = true;
    let mut last_poll = Instant::now();
    let mut status_msg = String::new();

    // Also close any floating dunst banner when opening Notification Center
    let _ = run_dunstctl(&["close-all"]);

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let visible_rows = (((h - 118.0) / 86.0).floor() as usize).max(1);

        for ev in events {
            match ev {
                InputEvent::Close => {
                    win.state.closed = true;
                }
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    items = load_notifications();
                    paused = notif_is_paused();
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match act {
                        KeyAction::Up => {
                            if selected > 0 {
                                selected -= 1;
                                if selected < scroll {
                                    scroll = selected;
                                }
                            }
                            dirty = true;
                        }
                        KeyAction::Down => {
                            if !items.is_empty() && selected + 1 < items.len() {
                                selected += 1;
                                if selected >= scroll + visible_rows {
                                    scroll = selected + 1 - visible_rows;
                                }
                            }
                            dirty = true;
                        }
                        KeyAction::Left => {
                            let _ = run_dunstctl(&["set-paused", "toggle"]);
                            paused = notif_is_paused();
                            status_msg = if paused { "Do Not Disturb ON".into() } else { "Alerts Active".into() };
                            dirty = true;
                        }
                        KeyAction::Right | KeyAction::Backspace => {
                            if let Some(it) = items.get(selected) {
                                let id_s = it.id.to_string();
                                let _ = run_dunstctl(&["history-rm", &id_s]);
                                items = load_notifications();
                                if selected >= items.len() && !items.is_empty() {
                                    selected = items.len() - 1;
                                }
                                dirty = true;
                            }
                        }
                        KeyAction::Enter => {
                            if let Some(it) = items.get(selected) {
                                let open_sms = it.app.eq_ignore_ascii_case("Messages")
                                    || it.summary.starts_with("SMS:");
                                let open_phone = it.app.eq_ignore_ascii_case("Phone");
                                let id_s = it.id.to_string();
                                let _ = run_dunstctl(&["history-rm", &id_s]);
                                items = load_notifications();
                                if selected >= items.len() && !items.is_empty() {
                                    selected = items.len() - 1;
                                }
                                if open_sms {
                                    crate::sway::sway_launch_or_focus(
                                        "cat-s22flip-messages",
                                        "/usr/local/bin/cat-s22flip-shell",
                                        &["--messages"],
                                    );
                                    win.state.closed = true;
                                } else if open_phone {
                                    crate::sys::send_shell_ipc("phone");
                                    sway_cmd("workspace number 1");
                                    win.state.closed = true;
                                }
                                dirty = true;
                            }
                        }
                        KeyAction::Back | KeyAction::Home => {
                            sway_cmd("workspace number 1");
                            win.state.closed = true;
                        }
                        _ => {}
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 16);
                    // Header actions (y: 10..56)
                    if y < 60.0 {
                        if x < 92.0 {
                            sway_cmd("workspace number 1");
                            win.state.closed = true;
                        } else if x >= w - 196.0 && x < w - 104.0 {
                            let _ = run_dunstctl(&["set-paused", "toggle"]);
                            paused = notif_is_paused();
                            status_msg = if paused { "DND Enabled".into() } else { "DND Disabled".into() };
                            dirty = true;
                        } else if x >= w - 100.0 {
                            let _ = run_dunstctl(&["history-clear"]);
                            let _ = run_dunstctl(&["close-all"]);
                            items.clear();
                            selected = 0;
                            scroll = 0;
                            status_msg = "Cleared all notifications".into();
                            dirty = true;
                        }
                    } else if !items.is_empty() && y >= 68.0 && y < h - 48.0 {
                        let row = ((y - 68.0) / 86.0) as usize;
                        let idx = scroll + row;
                        if idx < items.len() {
                            selected = idx;
                            // Tap right-side X dismiss button, or tap card to open Messages/Phone
                            if x >= w - 64.0 {
                                let id_s = items[idx].id.to_string();
                                let _ = run_dunstctl(&["history-rm", &id_s]);
                                items = load_notifications();
                                if selected >= items.len() && !items.is_empty() {
                                    selected = items.len() - 1;
                                }
                            } else if items[idx].app.eq_ignore_ascii_case("Messages")
                                || items[idx].summary.starts_with("SMS:")
                            {
                                let id_s = items[idx].id.to_string();
                                let _ = run_dunstctl(&["history-rm", &id_s]);
                                crate::sway::sway_launch_or_focus(
                                    "cat-s22flip-messages",
                                    "/usr/local/bin/cat-s22flip-shell",
                                    &["--messages"],
                                );
                                win.state.closed = true;
                            } else if items[idx].app.eq_ignore_ascii_case("Phone") {
                                let id_s = items[idx].id.to_string();
                                let _ = run_dunstctl(&["history-rm", &id_s]);
                                crate::sys::send_shell_ipc("phone");
                                sway_cmd("workspace number 1");
                                win.state.closed = true;
                            }
                            dirty = true;
                        }
                    } else if y >= h - 48.0 {
                        // Bottom pager
                        if x < w * 0.5 && scroll > 0 {
                            scroll = scroll.saturating_sub(visible_rows);
                            selected = scroll;
                            dirty = true;
                        } else if x >= w * 0.5 && scroll + visible_rows < items.len() {
                            scroll = (scroll + visible_rows).min(items.len().saturating_sub(1));
                            selected = scroll;
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if last_poll.elapsed() >= Duration::from_secs(2) {
            last_poll = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                dirty = true;
            }
            let fresh = load_notifications();
            let fresh_paused = notif_is_paused();
            if fresh.len() != items.len() || fresh_paused != paused {
                items = fresh;
                paused = fresh_paused;
                if selected >= items.len() && !items.is_empty() {
                    selected = items.len() - 1;
                }
                dirty = true;
            }
        }

        if dirty {
            fonts.reload_if_changed(prefs.font_style);
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            draw_notifs(
                &mut canvas,
                &mut fonts,
                &th,
                &items,
                paused,
                selected,
                scroll,
                visible_rows,
                &status_msg,
            );
            win.present(&canvas);
            dirty = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_notifs(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    items: &[NotifItem],
    paused: bool,
    selected: usize,
    scroll: usize,
    visible_rows: usize,
    status_msg: &str,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header bar
    c.fill_rect(0.0, 0.0, w, 60.0, th.bar_bg);
    c.fill_rect(0.0, 59.0, w, th.border_w, th.border);

    // Back button
    c.fill_rrect(10.0, 12.0, 82.0, 36.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 12.0, 82.0, 36.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(fonts, "< Home", 51.0, 35.0, 12.5, true, th.text);

    let title = format!("Alerts ({})", items.len());
    c.draw_text(fonts, &title, 102.0, 36.0, 16.5, true, th.text);

    // DND button
    let (dnd_bg, dnd_fg) = if paused {
        (th.danger, Rgba(255, 255, 255, 255))
    } else {
        (th.surface_hi, th.muted)
    };
    c.fill_rrect(w - 192.0, 12.0, 86.0, 36.0, th.radius_sm, dnd_bg);
    c.stroke_rrect(w - 192.0, 12.0, 86.0, 36.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(
        fonts,
        if paused { "DND ON" } else { "DND" },
        w - 149.0,
        35.0,
        13.0,
        true,
        dnd_fg,
    );

    // Clear All button
    c.fill_rrect(w - 98.0, 12.0, 88.0, 36.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(w - 98.0, 12.0, 88.0, 36.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(fonts, "Clear All", w - 54.0, 35.0, 13.0, true, th.accent);

    if items.is_empty() {
        c.draw_icon_themed("bell", w * 0.5, 220.0, 56.0, th.muted, th.bg, th.accent);
        c.draw_text_centered(fonts, "No notifications", w * 0.5, 286.0, 18.0, true, th.text);
        let sub = if paused {
            "Do Not Disturb is enabled"
        } else {
            "Incoming SMS, calls & alarms appear here"
        };
        c.draw_text_centered(fonts, sub, w * 0.5, 312.0, 13.5, false, th.muted);
    } else {
        for r in 0..visible_rows {
            let idx = scroll + r;
            if idx >= items.len() {
                break;
            }
            let it = &items[idx];
            let cy = 68.0 + (r as f32) * 86.0;
            let is_sel = idx == selected;

            c.fill_rrect(12.0, cy, w - 24.0, 78.0, th.radius, if is_sel { th.surface_hi } else { th.surface });
            c.stroke_rrect(
                12.0,
                cy,
                w - 24.0,
                78.0,
                th.radius,
                if is_sel { 2.0 } else { th.border_w },
                if is_sel { th.accent } else { th.border },
            );

            // Urgency stripe
            let stripe = match it.urgency.as_str() {
                "CRITICAL" => th.danger,
                "LOW" => th.muted,
                _ => th.accent,
            };
            c.fill_rrect(14.0, cy + 8.0, 4.0, 62.0, 2.0, stripe);

            // App + age header
            let app_s = truncate_text(fonts, &it.app, 12.0, true, w - 165.0);
            c.draw_text(fonts, &app_s, 26.0, cy + 20.0, 12.0, true, th.accent);
            c.draw_text_right(fonts, &it.age_label, w - 70.0, cy + 20.0, 11.5, false, th.muted);

            // Summary
            let sum_s = truncate_text(fonts, &it.summary, 15.0, true, w - 100.0);
            c.draw_text(fonts, &sum_s, 26.0, cy + 43.0, 15.0, true, th.text);

            // Body
            if !it.body.is_empty() {
                let body_s = truncate_text(fonts, &it.body, 12.5, false, w - 100.0);
                c.draw_text(fonts, &body_s, 26.0, cy + 64.0, 12.5, false, th.muted);
            }

            // Dismiss X button
            c.fill_rrect(w - 58.0, cy + 19.0, 38.0, 40.0, th.radius_sm, th.surface_hi);
            c.draw_text_centered(fonts, "X", w - 39.0, cy + 45.0, 15.0, true, th.danger);
        }
    }

    // Footer bar
    c.fill_rect(0.0, h - 44.0, w, 44.0, th.bar_bg);
    c.fill_rect(0.0, h - 44.0, w, th.border_w, th.border);
    let hint = if !status_msg.is_empty() {
        status_msg.to_string()
    } else if items.len() > visible_rows {
        format!(
            "Showing {}-{} of {}  |  OK: Dismiss  |  <-: DND",
            scroll + 1,
            (scroll + visible_rows).min(items.len()),
            items.len()
        )
    } else {
        "OK: Dismiss  |  Left: DND  |  Back: Home".into()
    };
    c.draw_text_centered(fonts, &hint, w * 0.5, h - 17.0, 12.5, false, th.muted);
}
