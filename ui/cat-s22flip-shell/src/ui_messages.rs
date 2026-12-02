//! Native Rust SMS Messages App for Cat S22 Flip (`--messages`, WS 14)
//! Backed directly by ModemManager (`mmcli`).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic_if, hide_osk, set_input_mode_req, take_app_ipc, toggle_osk,
    ui_sound_if,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct SmsItem {
    id: String,
    number: String,
    text: String,
    timestamp: String,
    outgoing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MsgView {
    List,
    Read,
    Compose,
}

fn run_mmcli(args: &[&str]) -> (bool, String) {
    match Command::new("mmcli")
        .args(args)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => {
            let out = if o.status.success() {
                String::from_utf8_lossy(&o.stdout).to_string()
            } else {
                let se = String::from_utf8_lossy(&o.stderr).to_string();
                if se.trim().is_empty() {
                    String::from_utf8_lossy(&o.stdout).to_string()
                } else {
                    se
                }
            };
            (o.status.success(), out)
        }
        Err(e) => (false, format!("mmcli unavailable: {}", e)),
    }
}

fn fetch_sms_list() -> (Vec<SmsItem>, String) {
    let (ok, raw) = run_mmcli(&["-m", "any", "--messaging-list-sms"]);
    if !ok {
        return (Vec::new(), "No modem / SIM detected".into());
    }
    let mut ids = Vec::new();
    for line in raw.lines() {
        let l = line.trim();
        if let Some(pos) = l.find("/SMS/") {
            let tail = &l[pos + 5..];
            let id: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !id.is_empty() {
                ids.push(id);
            }
        }
    }
    ids.reverse(); // newest first
    let mut out = Vec::new();
    for id in ids.into_iter().take(40) {
        let (ok2, kv) = run_mmcli(&["-m", "any", "-s", &id, "-K"]);
        if !ok2 {
            continue;
        }
        let mut number = String::new();
        let mut text = String::new();
        let mut ts = String::new();
        let mut outgoing = false;
        for line in kv.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                let v = v.trim();
                if v == "--" {
                    continue;
                }
                match k {
                    "sms.content.number" => number = v.to_string(),
                    "sms.content.text" => text = v.to_string(),
                    "sms.properties.timestamp" => ts = v.chars().take(16).collect(),
                    "sms.properties.pdu-type" => outgoing = v.contains("submit"),
                    _ => {}
                }
            }
        }
        if number.is_empty() {
            number = "Unknown".into();
        }
        out.push(SmsItem {
            id,
            number,
            text,
            timestamp: ts,
            outgoing,
        });
    }
    let st = if out.is_empty() {
        "No SMS messages yet".into()
    } else {
        String::new()
    };
    (out, st)
}

fn send_sms(number: &str, text: &str) -> Result<String, String> {
    let num = number.trim();
    let body = text.trim().replace('\'', "");
    if num.is_empty() || body.is_empty() {
        return Err("Enter phone number and message".into());
    }
    let spec = format!("text='{}',number='{}'", body, num);
    let (ok, out) = run_mmcli(&["-m", "any", &format!("--messaging-create-sms={}", spec)]);
    if !ok {
        return Err(out.lines().next().unwrap_or("Create SMS failed").to_string());
    }
    let sms_id = out
        .find("/SMS/")
        .map(|p| {
            out[p + 5..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .unwrap_or_default();
    if sms_id.is_empty() {
        return Err("Modem did not return SMS ID".into());
    }
    let (ok2, out2) = run_mmcli(&["-m", "any", "-s", &sms_id, "--send"]);
    if ok2 {
        Ok(format!("Sent to {}", num))
    } else {
        Err(out2.lines().next().unwrap_or("Send failed (check SIM)").to_string())
    }
}

pub fn run_messages() {
    claim_single_instance("/tmp/cat-s22flip-messages.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Messages (SMS)".into(),
        app_id: "cat-s22flip-messages".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let (mut list, mut status) = fetch_sms_list();
    let mut view = MsgView::List;
    let mut selected: usize = 0;
    let mut scroll: usize = 0;
    let mut compose_num = String::new();
    let mut compose_txt = String::new();
    let mut compose_field: usize = 0; // 0 = To, 1 = Message, 2 = Send
    let mut dirty = true;
    let mut last_tick = Instant::now();

    let sync_compose_mode = |v: MsgView, field: usize| {
        if v == MsgView::Compose && field == 0 {
            set_input_mode_req("dial");
        } else {
            set_input_mode_req("abc");
        }
    };

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let list_top = 62.0;
        let row_h = 68.0;
        let vis_rows = (((h - list_top - 52.0) / row_h).floor() as usize).max(1);

        if let Some(cmd) = take_app_ipc("messages") {
            if cmd == "back" {
                match view {
                    MsgView::List => {
                        sway_cmd("workspace number 1");
                    }
                    _ => {
                        view = MsgView::List;
                        sync_compose_mode(view, compose_field);
                        dirty = true;
                    }
                }
            }
        }

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    sync_compose_mode(view, compose_field);
                    if view == MsgView::List {
                        let (l, s) = fetch_sms_list();
                        list = l;
                        if status.is_empty() {
                            status = s;
                        }
                    }
                    dirty = true;
                }
                InputEvent::FocusLost => {
                    hide_osk();
                    set_input_mode_req("abc");
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match view {
                        MsgView::List => match act {
                            KeyAction::Up => {
                                ui_sound_if(prefs.ui_sounds, 0);
                                if selected > 0 {
                                    selected -= 1;
                                    if selected < scroll {
                                        scroll = selected;
                                    }
                                }
                                dirty = true;
                            }
                            KeyAction::Down => {
                                ui_sound_if(prefs.ui_sounds, 0);
                                if !list.is_empty() && selected + 1 < list.len() {
                                    selected += 1;
                                    if selected >= scroll + vis_rows {
                                        scroll = selected + 1 - vis_rows;
                                    }
                                }
                                dirty = true;
                            }
                            KeyAction::Enter => {
                                ui_sound_if(prefs.ui_sounds, 1);
                                if !list.is_empty() {
                                    view = MsgView::Read;
                                } else {
                                    view = MsgView::Compose;
                                    compose_field = 0;
                                    sync_compose_mode(view, compose_field);
                                }
                                dirty = true;
                            }
                            KeyAction::SoftRight | KeyAction::Right => {
                                ui_sound_if(prefs.ui_sounds, 1);
                                view = MsgView::Compose;
                                compose_field = 0;
                                sync_compose_mode(view, compose_field);
                                dirty = true;
                            }
                            KeyAction::Backspace => {
                                if let Some(m) = list.get(selected).cloned() {
                                    let _ = run_mmcli(&["-m", "any", &format!("--messaging-delete-sms={}", m.id)]);
                                    let (l, _) = fetch_sms_list();
                                    list = l;
                                    if selected >= list.len() && !list.is_empty() {
                                        selected = list.len() - 1;
                                    }
                                    status = "Deleted message".into();
                                    dirty = true;
                                }
                            }
                            KeyAction::Back | KeyAction::Home => {
                                ui_sound_if(prefs.ui_sounds, 2);
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        },
                        MsgView::Read => match act {
                            KeyAction::Enter | KeyAction::Right => {
                                if let Some(m) = list.get(selected) {
                                    compose_num = m.number.clone();
                                    compose_txt.clear();
                                    compose_field = 1;
                                    view = MsgView::Compose;
                                    sync_compose_mode(view, compose_field);
                                    dirty = true;
                                }
                            }
                            KeyAction::Back | KeyAction::Left => {
                                ui_sound_if(prefs.ui_sounds, 2);
                                view = MsgView::List;
                                dirty = true;
                            }
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        },
                        MsgView::Compose => match act {
                            KeyAction::Up => {
                                compose_field = (compose_field + 2) % 3;
                                sync_compose_mode(view, compose_field);
                                dirty = true;
                            }
                            KeyAction::Down | KeyAction::Tab => {
                                compose_field = (compose_field + 1) % 3;
                                sync_compose_mode(view, compose_field);
                                dirty = true;
                            }
                            KeyAction::Backspace => {
                                if compose_field == 0 {
                                    compose_num.pop();
                                } else if compose_field == 1 {
                                    compose_txt.pop();
                                }
                                dirty = true;
                            }
                            KeyAction::Char(ch) => {
                                if compose_field == 0 {
                                    if (ch.is_ascii_digit() || matches!(ch, '+' | '*' | '#'))
                                        && compose_num.len() < 24
                                    {
                                        compose_num.push(ch);
                                    }
                                } else if compose_field == 1 && compose_txt.len() < 320 {
                                    compose_txt.push(ch);
                                }
                                dirty = true;
                            }
                            KeyAction::Enter => {
                                if compose_field < 2 {
                                    compose_field += 1;
                                    sync_compose_mode(view, compose_field);
                                } else {
                                    ui_sound_if(prefs.ui_sounds, 1);
                                    match send_sms(&compose_num, &compose_txt) {
                                        Ok(okm) => {
                                            status = okm;
                                            compose_txt.clear();
                                            let (l, _) = fetch_sms_list();
                                            list = l;
                                            view = MsgView::List;
                                            sync_compose_mode(view, compose_field);
                                        }
                                        Err(e) => status = e,
                                    }
                                }
                                dirty = true;
                            }
                            KeyAction::SoftRight => toggle_osk(),
                            KeyAction::Back => {
                                view = MsgView::List;
                                sync_compose_mode(view, compose_field);
                                dirty = true;
                            }
                            KeyAction::Home => {
                                set_input_mode_req("abc");
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        },
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    match view {
                        MsgView::List => {
                            if y < 52.0 {
                                if x < 88.0 {
                                    sway_cmd("workspace number 1");
                                } else if x >= w - 96.0 {
                                    compose_num.clear();
                                    compose_txt.clear();
                                    compose_field = 0;
                                    view = MsgView::Compose;
                                    sync_compose_mode(view, compose_field);
                                } else {
                                    let (l, s) = fetch_sms_list();
                                    list = l;
                                    status = s;
                                }
                                dirty = true;
                            } else if y >= list_top && y < h - 50.0 {
                                let idx = scroll + ((y - list_top) / row_h) as usize;
                                if idx < list.len() {
                                    selected = idx;
                                    view = MsgView::Read;
                                    dirty = true;
                                }
                            }
                        }
                        MsgView::Read => {
                            if y < 52.0 && x < 92.0 {
                                view = MsgView::List;
                                dirty = true;
                            } else if y >= h - 64.0 {
                                if x < w * 0.5 {
                                    if let Some(m) = list.get(selected) {
                                        compose_num = m.number.clone();
                                        compose_txt.clear();
                                        compose_field = 1;
                                        view = MsgView::Compose;
                                        sync_compose_mode(view, compose_field);
                                    }
                                } else if let Some(m) = list.get(selected).cloned() {
                                    let _ = run_mmcli(&["-m", "any", &format!("--messaging-delete-sms={}", m.id)]);
                                    let (l, _) = fetch_sms_list();
                                    list = l;
                                    view = MsgView::List;
                                    status = "Deleted message".into();
                                }
                                dirty = true;
                            }
                        }
                        MsgView::Compose => {
                            if y < 52.0 {
                                if x < 92.0 {
                                    hide_osk();
                                    view = MsgView::List;
                                    sync_compose_mode(view, compose_field);
                                } else if x >= w - 88.0 {
                                    toggle_osk();
                                }
                            } else if y >= 74.0 && y < 138.0 {
                                compose_field = 0;
                                sync_compose_mode(view, compose_field);
                            } else if y >= 154.0 && y < 326.0 {
                                compose_field = 1;
                                sync_compose_mode(view, compose_field);
                            } else if y >= 344.0 && y < 406.0 {
                                hide_osk();
                                match send_sms(&compose_num, &compose_txt) {
                                    Ok(okm) => {
                                        status = okm;
                                        compose_txt.clear();
                                        let (l, _) = fetch_sms_list();
                                        list = l;
                                        view = MsgView::List;
                                        sync_compose_mode(view, compose_field);
                                    }
                                    Err(e) => status = e,
                                }
                            }
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= Duration::from_secs(3) {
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
            match view {
                MsgView::List => draw_list(&mut canvas, &mut fonts, &th, &list, selected, scroll, vis_rows, &status),
                MsgView::Read => draw_read(&mut canvas, &mut fonts, &th, list.get(selected)),
                MsgView::Compose => draw_compose(&mut canvas, &mut fonts, &th, &compose_num, &compose_txt, compose_field, &status),
            }
            win.present(&canvas);
            dirty = false;
        }
    }
    set_input_mode_req("abc");
}

#[allow(clippy::too_many_arguments)]
fn draw_list(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    list: &[SmsItem],
    selected: usize,
    scroll: usize,
    vis_rows: usize,
    status: &str,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Home", 47.0, 31.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, &format!("Messages ({})", list.len()), w * 0.5, 32.0, 16.5, true, th.accent);
    c.fill_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, th.accent);
    c.draw_text_centered(fonts, "+ New", w - 48.0, 31.0, 13.0, true, th.accent_fg);

    if list.is_empty() {
        c.draw_text_centered(
            fonts,
            if status.is_empty() { "No SMS messages" } else { status },
            w * 0.5,
            240.0,
            15.5,
            true,
            th.muted,
        );
        c.draw_text_centered(fonts, "Press Enter or + New to compose", w * 0.5, 272.0, 12.5, false, th.accent);
    } else {
        for r in 0..vis_rows {
            let idx = scroll + r;
            if idx >= list.len() {
                break;
            }
            let m = &list[idx];
            let ry = 62.0 + (r as f32) * 68.0;
            let sel = idx == selected;
            c.fill_rrect(12.0, ry + 2.0, w - 24.0, 62.0, th.radius_sm, if sel { th.surface_hi } else { th.surface });
            c.stroke_rrect(12.0, ry + 2.0, w - 24.0, 62.0, th.radius_sm, if sel { 2.0 } else { 1.0 }, if sel { th.accent } else { th.border });
            let tag = if m.outgoing { "SENT" } else { "IN" };
            c.draw_text(fonts, &m.number, 22.0, ry + 25.0, 15.0, true, th.text);
            c.draw_text_right(fonts, tag, w - 22.0, ry + 24.0, 11.0, true, if m.outgoing { th.info } else { th.ok });
            let prev: String = m.text.chars().take(42).collect();
            c.draw_text(fonts, &prev, 22.0, ry + 48.0, 12.5, false, th.muted);
        }
    }

    c.fill_rect(0.0, h - 46.0, w, 46.0, th.bar_bg);
    c.fill_rect(0.0, h - 46.0, w, 1.0, th.border);
    let foot = if !status.is_empty() && !list.is_empty() {
        status
    } else {
        "OK: Read  |  Right: New SMS  |  Del: Delete"
    };
    c.draw_text_centered(fonts, foot, w * 0.5, h - 18.0, 12.0, false, th.muted);
}

fn draw_read(c: &mut Canvas, fonts: &mut FontCache, th: &Theme, msg: Option<&SmsItem>) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Inbox", 47.0, 31.0, 13.0, true, th.text);

    if let Some(m) = msg {
        c.draw_text(fonts, &m.number, 94.0, 31.0, 15.5, true, th.accent);
        c.draw_text(fonts, &m.timestamp, 16.0, 76.0, 12.0, false, th.muted);
        c.fill_rrect(14.0, 90.0, w - 28.0, h - 170.0, th.radius, th.surface);
        c.stroke_rrect(14.0, 90.0, w - 28.0, h - 170.0, th.radius, 1.0, th.border);

        let chars: Vec<char> = m.text.chars().collect();
        let mut y = 120.0;
        for chunk in chars.chunks(36) {
            let line: String = chunk.iter().collect();
            c.draw_text(fonts, &line, 26.0, y, 15.0, false, th.text);
            y += 24.0;
            if y > h - 96.0 {
                break;
            }
        }
    }

    let bw = (w - 36.0) * 0.5;
    c.fill_rrect(12.0, h - 58.0, bw, 46.0, th.radius_sm, th.accent);
    c.draw_text_centered(fonts, "Reply", 12.0 + bw * 0.5, h - 29.0, 15.0, true, th.accent_fg);
    c.fill_rrect(24.0 + bw, h - 58.0, bw, 46.0, th.radius_sm, th.danger_dim);
    c.stroke_rrect(24.0 + bw, h - 58.0, bw, 46.0, th.radius_sm, 1.5, th.danger);
    c.draw_text_centered(fonts, "Delete", 24.0 + bw + bw * 0.5, h - 29.0, 15.0, true, th.danger);
}

fn draw_compose(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    num: &str,
    txt: &str,
    field: usize,
    status: &str,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 47.0, 31.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, "New SMS", w * 0.5, 32.0, 17.0, true, th.accent);
    c.fill_rrect(w - 78.0, 9.0, 68.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "OSK", w - 44.0, 31.0, 13.0, true, th.info);

    c.draw_text(fonts, "To (Phone Number):", 16.0, 72.0, 13.0, true, th.muted);
    c.fill_rrect(14.0, 80.0, w - 28.0, 52.0, th.radius_sm, th.surface);
    c.stroke_rrect(14.0, 80.0, w - 28.0, 52.0, th.radius_sm, if field == 0 { 2.5 } else { 1.0 }, if field == 0 { th.accent } else { th.border });
    let ndisp = if num.is_empty() { "Type number..." } else { num };
    c.draw_text(fonts, ndisp, 24.0, 112.0, 17.0, !num.is_empty(), if num.is_empty() { th.muted } else { th.text });

    c.draw_text(fonts, "Message:", 16.0, 152.0, 13.0, true, th.muted);
    c.fill_rrect(14.0, 160.0, w - 28.0, 164.0, th.radius_sm, th.surface);
    c.stroke_rrect(14.0, 160.0, w - 28.0, 164.0, th.radius_sm, if field == 1 { 2.5 } else { 1.0 }, if field == 1 { th.accent } else { th.border });
    if txt.is_empty() {
        c.draw_text(fonts, "Type SMS with keypad or OSK...", 24.0, 192.0, 14.5, false, th.muted);
    } else {
        let chars: Vec<char> = txt.chars().collect();
        let mut y = 188.0;
        for chunk in chars.chunks(34) {
            let line: String = chunk.iter().collect();
            c.draw_text(fonts, &line, 24.0, y, 14.5, false, th.text);
            y += 22.0;
            if y > 312.0 {
                break;
            }
        }
    }

    c.fill_rrect(14.0, 344.0, w - 28.0, 54.0, th.radius, th.ok);
    c.stroke_rrect(14.0, 344.0, w - 28.0, 54.0, th.radius, if field == 2 { 3.0 } else { 1.0 }, if field == 2 { th.accent } else { th.ok });
    c.draw_text_centered(fonts, "Send SMS", w * 0.5, 377.0, 17.0, true, Rgba(12, 16, 22, 255));

    if !status.is_empty() {
        c.fill_rrect(14.0, h - 84.0, w - 28.0, 30.0, 6.0, th.surface_hi);
        c.draw_text_centered(fonts, status, w * 0.5, h - 64.0, 12.5, true, th.accent);
    }
    c.draw_text_centered(fonts, "Up/Down: Switch field  |  Enter: Next / Send", w * 0.5, h - 22.0, 12.0, false, th.muted);
}
