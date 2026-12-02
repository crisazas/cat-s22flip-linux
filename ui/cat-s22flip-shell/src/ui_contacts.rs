use std::fs;
use std::process::Command;

use crate::gfx::{Canvas, FontCache};
use crate::sway::{sway_cmd, sway_launch_or_focus};
use crate::sys::{
    claim_single_instance, haptic_if, set_input_mode_req, take_app_ipc, toggle_osk, ui_sound_if,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct Contact {
    name: String,
    phone: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CView {
    List,
    Detail,
    Add,
}

fn contacts_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/contacts.tsv", home)
}

fn load_contacts() -> Vec<Contact> {
    let Ok(raw) = fs::read_to_string(contacts_path()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        if let Some((n, p)) = line.split_once('\t') {
            if !n.trim().is_empty() && !p.trim().is_empty() {
                out.push(Contact {
                    name: n.trim().to_string(),
                    phone: p.trim().to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

fn save_contacts(list: &[Contact]) {
    let p = contacts_path();
    if let Some(dir) = std::path::Path::new(&p).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut s = String::new();
    for c in list {
        s.push_str(&format!("{}\t{}\n", c.name.replace('\t', " "), c.phone.replace('\t', " ")));
    }
    let _ = fs::write(p, s);
}

fn call_number(num: &str) {
    let arg = format!("number={}", num);
    let _ = Command::new("mmcli")
        .args(["-m", "any", "--voice-create-call", &arg])
        .spawn();
}

pub fn run_contacts() {
    claim_single_instance("/tmp/cat-s22flip-contacts.pid");
    set_input_mode_req("abc");

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Contacts".into(),
        app_id: "cat-s22flip-contacts".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut list = load_contacts();
    let mut view = CView::List;
    let mut sel: usize = 0;
    let mut scroll: usize = 0;
    let mut detail_btn: usize = 0; // 0=Call, 1=SMS, 2=Delete
    let mut add_field: usize = 0;  // 0=Name, 1=Phone
    let mut new_name = String::new();
    let mut new_phone = String::new();
    let mut status_msg = String::new();
    let mut dirty = true;

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("contacts") {
            if cmd == "back" {
                match view {
                    CView::List => {
                        sway_cmd("workspace number 1");
                    }
                    _ => {
                        view = CView::List;
                        set_input_mode_req("abc");
                        dirty = true;
                    }
                }
            }
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let vis_rows = (((h - 108.0) / 58.0).floor() as usize).max(1);

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    list = load_contacts();
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                    match view {
                        CView::List => match act {
                            KeyAction::Up => {
                                if sel > 0 {
                                    sel -= 1;
                                    if sel < scroll {
                                        scroll = sel;
                                    }
                                    dirty = true;
                                }
                            }
                            KeyAction::Down => {
                                if sel + 1 < list.len() {
                                    sel += 1;
                                    if sel >= scroll + vis_rows {
                                        scroll = sel + 1 - vis_rows;
                                    }
                                    dirty = true;
                                }
                            }
                            KeyAction::Right | KeyAction::Char('+') => {
                                view = CView::Add;
                                add_field = 0;
                                new_name.clear();
                                new_phone.clear();
                                set_input_mode_req("abc");
                                dirty = true;
                            }
                            KeyAction::Enter => {
                                if list.is_empty() {
                                    view = CView::Add;
                                    add_field = 0;
                                    new_name.clear();
                                    new_phone.clear();
                                    set_input_mode_req("abc");
                                } else {
                                    detail_btn = 0;
                                    view = CView::Detail;
                                }
                                dirty = true;
                            }
                            KeyAction::Back | KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        },
                        CView::Detail => match act {
                            KeyAction::Back => {
                                view = CView::List;
                                dirty = true;
                            }
                            KeyAction::Up | KeyAction::Left => {
                                detail_btn = (detail_btn + 2) % 3;
                                dirty = true;
                            }
                            KeyAction::Down | KeyAction::Right => {
                                detail_btn = (detail_btn + 1) % 3;
                                dirty = true;
                            }
                            KeyAction::Enter => {
                                if let Some(c) = list.get(sel).cloned() {
                                    match detail_btn {
                                        0 => {
                                            call_number(&c.phone);
                                            status_msg = format!("Calling {}...", c.name);
                                            dirty = true;
                                        }
                                        1 => {
                                            let _ = fs::write("/tmp/cat-s22flip-sms-to", format!("{}\n", c.phone));
                                            sway_launch_or_focus(
                                                "cat-s22flip-messages",
                                                "/usr/local/bin/cat-s22flip-shell",
                                                &["--messages"],
                                            );
                                        }
                                        _ => {
                                            list.remove(sel);
                                            if sel >= list.len() && !list.is_empty() {
                                                sel = list.len() - 1;
                                            }
                                            save_contacts(&list);
                                            view = CView::List;
                                            status_msg = "Contact deleted".into();
                                            dirty = true;
                                        }
                                    }
                                }
                            }
                            _ => {}
                        },
                        CView::Add => match act {
                            KeyAction::Back => {
                                view = CView::List;
                                set_input_mode_req("abc");
                                dirty = true;
                            }
                            KeyAction::Up | KeyAction::Down | KeyAction::Tab => {
                                add_field = 1 - add_field;
                                set_input_mode_req(if add_field == 1 { "dial" } else { "abc" });
                                dirty = true;
                            }
                            KeyAction::SoftRight => toggle_osk(),
                            KeyAction::Backspace => {
                                if add_field == 0 {
                                    new_name.pop();
                                } else {
                                    new_phone.pop();
                                }
                                dirty = true;
                            }
                            KeyAction::Char(ch) => {
                                if add_field == 0 && new_name.len() < 28 {
                                    new_name.push(ch);
                                    dirty = true;
                                } else if add_field == 1 && new_phone.len() < 22 {
                                    if ch.is_ascii_digit() || matches!(ch, '+' | '*' | '#' | '-') {
                                        new_phone.push(ch);
                                        dirty = true;
                                    }
                                }
                            }
                            KeyAction::Enter => {
                                if add_field == 0 && new_phone.is_empty() {
                                    add_field = 1;
                                    set_input_mode_req("dial");
                                } else if !new_name.trim().is_empty() && !new_phone.trim().is_empty() {
                                    list.push(Contact {
                                        name: new_name.trim().to_string(),
                                        phone: new_phone.trim().to_string(),
                                    });
                                    list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
                                    save_contacts(&list);
                                    view = CView::List;
                                    set_input_mode_req("abc");
                                    status_msg = "Contact saved".into();
                                } else {
                                    status_msg = "Enter both Name & Phone".into();
                                }
                                dirty = true;
                            }
                            _ => {}
                        },
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 16);
                    ui_sound_if(prefs.ui_sounds, 1);
                    if y < 52.0 {
                        if x < 90.0 {
                            if view == CView::List {
                                sway_cmd("workspace number 1");
                            } else {
                                view = CView::List;
                                set_input_mode_req("abc");
                                dirty = true;
                            }
                        } else if x >= w - 92.0 && view == CView::List {
                            view = CView::Add;
                            add_field = 0;
                            new_name.clear();
                            new_phone.clear();
                            set_input_mode_req("abc");
                            dirty = true;
                        }
                    } else {
                        match view {
                            CView::List => {
                                if y >= 62.0 && y < h - 46.0 {
                                    let idx = scroll + ((y - 62.0) / 58.0) as usize;
                                    if idx < list.len() {
                                        sel = idx;
                                        detail_btn = 0;
                                        view = CView::Detail;
                                        dirty = true;
                                    }
                                }
                            }
                            CView::Detail => {
                                if let Some(c) = list.get(sel).cloned() {
                                    if y >= 210.0 && y < 268.0 {
                                        call_number(&c.phone);
                                        status_msg = format!("Calling {}...", c.name);
                                        dirty = true;
                                    } else if y >= 278.0 && y < 336.0 {
                                        let _ = fs::write("/tmp/cat-s22flip-sms-to", format!("{}\n", c.phone));
                                        sway_launch_or_focus(
                                            "cat-s22flip-messages",
                                            "/usr/local/bin/cat-s22flip-shell",
                                            &["--messages"],
                                        );
                                    } else if y >= 346.0 && y < 404.0 {
                                        list.remove(sel);
                                        if sel >= list.len() && !list.is_empty() {
                                            sel = list.len() - 1;
                                        }
                                        save_contacts(&list);
                                        view = CView::List;
                                        status_msg = "Contact deleted".into();
                                        dirty = true;
                                    }
                                }
                            }
                            CView::Add => {
                                if y >= 84.0 && y < 142.0 {
                                    add_field = 0;
                                    set_input_mode_req("abc");
                                    toggle_osk();
                                    dirty = true;
                                } else if y >= 166.0 && y < 224.0 {
                                    add_field = 1;
                                    set_input_mode_req("dial");
                                    toggle_osk();
                                    dirty = true;
                                } else if y >= 248.0 && y < 306.0 {
                                    if x < w * 0.40 {
                                        toggle_osk();
                                    } else if !new_name.trim().is_empty() && !new_phone.trim().is_empty() {
                                        list.push(Contact {
                                            name: new_name.trim().to_string(),
                                            phone: new_phone.trim().to_string(),
                                        });
                                        list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
                                        save_contacts(&list);
                                        view = CView::List;
                                        set_input_mode_req("abc");
                                        status_msg = "Contact saved".into();
                                    } else {
                                        status_msg = "Enter both Name & Phone".into();
                                    }
                                    dirty = true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            draw_contacts(
                &mut canvas,
                &mut fonts,
                &th,
                view,
                &list,
                sel,
                scroll,
                vis_rows,
                detail_btn,
                add_field,
                &new_name,
                &new_phone,
                &status_msg,
                w,
                h,
            );
            win.present(&canvas);
            dirty = false;
        }
    }
    set_input_mode_req("abc");
}

#[allow(clippy::too_many_arguments)]
fn draw_contacts(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    view: CView,
    list: &[Contact],
    sel: usize,
    scroll: usize,
    vis_rows: usize,
    detail_btn: usize,
    add_field: usize,
    new_name: &str,
    new_phone: &str,
    status_msg: &str,
    w: f32,
    h: f32,
) {
    c.clear(th.bg);
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 76.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(
        fonts,
        if view == CView::List { "< Home" } else { "< Back" },
        48.0,
        31.0,
        13.0,
        true,
        th.text,
    );
    let title = match view {
        CView::List => format!("Contacts ({})", list.len()),
        CView::Detail => "Contact".into(),
        CView::Add => "New Contact".into(),
    };
    c.draw_text_centered(fonts, &title, w * 0.5, 32.0, 17.5, true, th.accent);
    if view == CView::List {
        c.fill_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, th.accent);
        c.draw_text_centered(fonts, "+ New", w - 48.0, 31.0, 13.0, true, th.accent_fg);
    }

    match view {
        CView::List => {
            if list.is_empty() {
                c.draw_text_centered(fonts, "No contacts saved yet", w * 0.5, 240.0, 16.0, true, th.muted);
                c.draw_text_centered(fonts, "Press OK or + New to add a contact", w * 0.5, 272.0, 13.0, false, th.accent);
            } else {
                for r in 0..vis_rows {
                    let idx = scroll + r;
                    if idx >= list.len() {
                        break;
                    }
                    let ct = &list[idx];
                    let ry = 62.0 + (r as f32) * 58.0;
                    let is_sel = idx == sel;
                    c.fill_rrect(14.0, ry, w - 28.0, 52.0, th.radius, if is_sel { th.surface_hi } else { th.surface });
                    c.stroke_rrect(14.0, ry, w - 28.0, 52.0, th.radius, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });
                    c.draw_text(fonts, &ct.name, 26.0, ry + 24.0, 15.0, true, th.text);
                    c.draw_text(fonts, &ct.phone, 26.0, ry + 42.0, 12.5, false, th.accent);
                }
            }
            c.draw_text_centered(fonts, "OK: Open  |  Right: + New  |  Back: Home", w * 0.5, h - 18.0, 11.5, false, th.muted);
        }
        CView::Detail => {
            if let Some(ct) = list.get(sel) {
                c.fill_rrect(16.0, 74.0, w - 32.0, 110.0, th.radius, th.surface);
                c.stroke_rrect(16.0, 74.0, w - 32.0, 110.0, th.radius, 1.5, th.accent);
                c.draw_text_centered(fonts, &ct.name, w * 0.5, 118.0, 22.0, true, th.text);
                c.draw_text_centered(fonts, &ct.phone, w * 0.5, 154.0, 18.0, true, th.accent);

                let btns = [
                    (210.0, "Call Contact", th.ok),
                    (278.0, "Send SMS", th.info),
                    (346.0, "Delete Contact", th.danger),
                ];
                for (i, (y, lbl, col)) in btns.iter().enumerate() {
                    let foc = detail_btn == i;
                    c.fill_rrect(16.0, *y, w - 32.0, 54.0, th.radius, if foc { *col } else { th.surface });
                    c.stroke_rrect(16.0, *y, w - 32.0, 54.0, th.radius, 2.0, *col);
                    c.draw_text_centered(fonts, lbl, w * 0.5, *y + 33.0, 16.0, true, if foc { th.accent_fg } else { *col });
                }
            }
        }
        CView::Add => {
            c.draw_text(fonts, "Name (abc keypad):", 18.0, 76.0, 13.0, true, th.muted);
            c.fill_rrect(16.0, 84.0, w - 32.0, 52.0, th.radius, th.surface);
            c.stroke_rrect(16.0, 84.0, w - 32.0, 52.0, th.radius, if add_field == 0 { 2.5 } else { 1.0 }, if add_field == 0 { th.accent } else { th.border });
            c.draw_text(fonts, if new_name.is_empty() { "Enter name..." } else { new_name }, 28.0, 116.0, 16.0, true, if new_name.is_empty() { th.muted } else { th.text });

            c.draw_text(fonts, "Phone Number (123 keypad):", 18.0, 158.0, 13.0, true, th.muted);
            c.fill_rrect(16.0, 166.0, w - 32.0, 52.0, th.radius, th.surface);
            c.stroke_rrect(16.0, 166.0, w - 32.0, 52.0, th.radius, if add_field == 1 { 2.5 } else { 1.0 }, if add_field == 1 { th.accent } else { th.border });
            c.draw_text(fonts, if new_phone.is_empty() { "+1 555..." } else { new_phone }, 28.0, 198.0, 16.0, true, if new_phone.is_empty() { th.muted } else { th.text });

            c.fill_rrect(16.0, 248.0, (w - 42.0) * 0.36, 52.0, th.radius, th.surface_hi);
            c.draw_text_centered(fonts, "OSK", 16.0 + (w - 42.0) * 0.18, 280.0, 15.0, true, th.info);
            c.fill_rrect(26.0 + (w - 42.0) * 0.36, 248.0, (w - 42.0) * 0.64, 52.0, th.radius, th.ok);
            c.draw_text_centered(fonts, "Save Contact", 26.0 + (w - 42.0) * 0.68, 280.0, 16.0, true, th.accent_fg);
        }
    }

    if !status_msg.is_empty() {
        c.draw_text_centered(fonts, status_msg, w * 0.5, h - 42.0, 12.5, true, th.accent);
    }
}
