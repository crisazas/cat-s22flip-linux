//! Native Rust Notes & Memos App for Cat S22 Flip (`--notes`, WS 19)
//! Stores plain UTF-8 .txt notes in ~/Notes/ with full keypad + OSK editing.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic_if, hide_osk, local_ymd_hm, set_input_mode_req, take_app_ipc,
    toggle_osk, ui_sound_if,
};
use crate::theme::Prefs;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct NoteItem {
    path: PathBuf,
    title: String,
    preview: String,
    body: String,
}

fn notes_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let dir = PathBuf::from(format!("{}/Notes", home));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn load_notes() -> Vec<NoteItem> {
    let dir = notes_dir();
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| {
            std::cmp::Reverse(
                e.metadata()
                    .and_then(|m| m.modified())
                    .ok(),
            )
        });
        for e in entries {
            let p = e.path();
            if p.is_file() {
                let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                if ext == "txt" || ext == "md" {
                    if let Ok(body) = fs::read_to_string(&p) {
                        let first = body
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .map(|s| s.trim().to_string())
                            .unwrap_or_else(|| {
                                p.file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Untitled")
                                    .to_string()
                            });
                        let prev = body
                            .lines()
                            .skip(1)
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        items.push(NoteItem {
                            path: p,
                            title: first,
                            preview: prev,
                            body,
                        });
                    }
                }
            }
        }
    }
    items
}

fn wrap_lines_measured(fonts: &mut FontCache, text: &str, max_w: f32, px: f32) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for ch in raw.chars() {
            let mut trial = cur.clone();
            trial.push(ch);
            if !cur.is_empty() && fonts.measure(&trial, px, false) > max_w {
                out.push(cur);
                cur = ch.to_string();
            } else {
                cur = trial;
            }
        }
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub fn run_notes() {
    claim_single_instance("/tmp/cat-s22flip-notes.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Notes".into(),
        app_id: "cat-s22flip-notes".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut notes = load_notes();
    let mut sel: usize = 0;
    let mut scroll: usize = 0;
    let mut editing: Option<(PathBuf, String)> = None;
    let mut edit_bar_focus: Option<usize> = None; // None=text typing, Some(0..3)=Save/Newline/OSK/Delete
    let mut status = String::new();
    let mut dirty = true;
    let mut last_tick = Instant::now();

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("notes") {
            if cmd == "back" {
                if let Some((path, body)) = editing.take() {
                    edit_bar_focus = None;
                    if !body.trim().is_empty() {
                        let _ = fs::write(&path, &body);
                    }
                    hide_osk();
                    notes = load_notes();
                    dirty = true;
                } else {
                    sway_cmd("workspace number 1");
                }
            }
        }

        if last_tick.elapsed() >= Duration::from_secs(2) {
            last_tick = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                fonts.reload_if_changed(prefs.font_style);
                dirty = true;
            }
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    set_input_mode_req("abc");
                    if editing.is_none() {
                        notes = load_notes();
                    }
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);

                    if let Some((ref path, ref mut body)) = editing {
                        match act {
                            KeyAction::Back => {
                                let p = path.clone();
                                let b = body.clone();
                                editing = None;
                                edit_bar_focus = None;
                                if !b.trim().is_empty() {
                                    let _ = fs::write(&p, &b);
                                    status = "Saved".into();
                                }
                                hide_osk();
                                notes = load_notes();
                            }
                            KeyAction::Home => {
                                let p = path.clone();
                                let b = body.clone();
                                if !b.trim().is_empty() {
                                    let _ = fs::write(&p, &b);
                                }
                                hide_osk();
                                sway_cmd("workspace number 1");
                            }
                            KeyAction::Down => {
                                edit_bar_focus = match edit_bar_focus {
                                    None => Some(0),
                                    Some(_) => None,
                                };
                            }
                            KeyAction::Up => {
                                edit_bar_focus = match edit_bar_focus {
                                    Some(_) => None,
                                    None => Some(0),
                                };
                            }
                            KeyAction::Left => {
                                if let Some(f) = edit_bar_focus {
                                    edit_bar_focus = Some((f + 3) % 4);
                                }
                            }
                            KeyAction::Right => {
                                if let Some(f) = edit_bar_focus {
                                    edit_bar_focus = Some((f + 1) % 4);
                                }
                            }
                            KeyAction::Backspace => {
                                body.pop();
                                status.clear();
                            }
                            KeyAction::Enter => {
                                match edit_bar_focus {
                                    Some(0) => {
                                        let _ = fs::write(path, body.as_bytes());
                                        status = "Saved!".into();
                                    }
                                    Some(1) => {
                                        body.push('\n');
                                        edit_bar_focus = None;
                                    }
                                    Some(2) => {
                                        toggle_osk();
                                    }
                                    Some(3) => {
                                        let p = path.clone();
                                        editing = None;
                                        edit_bar_focus = None;
                                        let _ = fs::remove_file(&p);
                                        hide_osk();
                                        notes = load_notes();
                                        status = "Deleted".into();
                                    }
                                    None => {
                                        body.push('\n');
                                    }
                                    _ => {}
                                }
                            }
                            KeyAction::Char(c) => {
                                edit_bar_focus = None;
                                if body.len() < 4000 {
                                    body.push(c);
                                    status.clear();
                                }
                            }
                            KeyAction::SoftLeft => {
                                let _ = fs::write(path, body.as_bytes());
                                status = "Saved!".into();
                            }
                            KeyAction::SoftRight => {
                                toggle_osk();
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }

                    match act {
                        KeyAction::Home | KeyAction::Back => {
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::Up => {
                            if sel > 0 {
                                sel -= 1;
                                if sel < scroll {
                                    scroll = sel;
                                }
                            }
                        }
                        KeyAction::Down => {
                            if sel + 1 < notes.len() {
                                sel += 1;
                                if sel >= scroll + 7 {
                                    scroll = sel - 6;
                                }
                            }
                        }
                        KeyAction::Enter => {
                            if let Some(n) = notes.get(sel) {
                                editing = Some((n.path.clone(), n.body.clone()));
                                edit_bar_focus = None;
                                set_input_mode_req("abc");
                                status.clear();
                            } else {
                                let (y, mo, d, hh, mm) = local_ymd_hm();
                                let secs = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|dt| dt.as_secs() % 60)
                                    .unwrap_or(0);
                                let p = notes_dir().join(format!(
                                    "note_{:04}{:02}{:02}_{:02}{:02}{:02}.txt",
                                    y, mo, d, hh, mm, secs
                                ));
                                editing = Some((p, String::new()));
                                edit_bar_focus = None;
                                set_input_mode_req("abc");
                                status.clear();
                            }
                        }
                        KeyAction::SoftLeft | KeyAction::Char('+') | KeyAction::Char('*') => {
                            let (y, mo, d, hh, mm) = local_ymd_hm();
                            let secs = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|dt| dt.as_secs() % 60)
                                .unwrap_or(0);
                            let p = notes_dir().join(format!(
                                "note_{:04}{:02}{:02}_{:02}{:02}{:02}.txt",
                                y, mo, d, hh, mm, secs
                            ));
                            editing = Some((p, String::new()));
                            edit_bar_focus = None;
                            set_input_mode_req("abc");
                            status.clear();
                        }
                        KeyAction::Backspace => {
                            if let Some(n) = notes.get(sel) {
                                let _ = fs::remove_file(&n.path);
                                notes = load_notes();
                                sel = sel.min(notes.len().saturating_sub(1));
                                status = "Note deleted".into();
                            }
                        }
                        _ => {}
                    }
                    dirty = true;
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 16);
                    if let Some((ref path, ref mut body)) = editing {
                        if y < 52.0 {
                            if x < 92.0 {
                                let p = path.clone();
                                let b = body.clone();
                                editing = None;
                                edit_bar_focus = None;
                                if !b.trim().is_empty() {
                                    let _ = fs::write(&p, &b);
                                }
                                hide_osk();
                                notes = load_notes();
                            } else if x > w - 92.0 {
                                let _ = fs::write(path, body.as_bytes());
                                status = "Saved!".into();
                            }
                        } else if y > h - 58.0 {
                            let bw = (w - 42.0) / 4.0;
                            if x < 12.0 + bw {
                                let _ = fs::write(path, body.as_bytes());
                                status = "Saved!".into();
                            } else if x < 18.0 + bw * 2.0 {
                                body.push('\n');
                            } else if x < 24.0 + bw * 3.0 {
                                toggle_osk();
                            } else {
                                let p = path.clone();
                                editing = None;
                                edit_bar_focus = None;
                                let _ = fs::remove_file(&p);
                                hide_osk();
                                notes = load_notes();
                                status = "Deleted".into();
                            }
                        } else {
                            edit_bar_focus = None;
                            set_input_mode_req("abc");
                        }
                        dirty = true;
                        continue;
                    }

                    if y < 52.0 {
                        if x < 92.0 {
                            sway_cmd("workspace number 1");
                        } else if x > w - 92.0 {
                            let (yr, mo, d, hh, mm) = local_ymd_hm();
                            let secs = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|dt| dt.as_secs() % 60)
                                .unwrap_or(0);
                            let p = notes_dir().join(format!(
                                "note_{:04}{:02}{:02}_{:02}{:02}{:02}.txt",
                                yr, mo, d, hh, mm, secs
                            ));
                            editing = Some((p, String::new()));
                            edit_bar_focus = None;
                            set_input_mode_req("abc");
                            status.clear();
                        }
                        dirty = true;
                    } else if y >= 64.0 && y < h - 36.0 {
                        let row = ((y - 64.0) / 68.0) as usize;
                        let idx = scroll + row;
                        if let Some(n) = notes.get(idx) {
                            sel = idx;
                            editing = Some((n.path.clone(), n.body.clone()));
                            edit_bar_focus = None;
                            set_input_mode_req("abc");
                            status.clear();
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            let ts = prefs.text_mult();
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(th.bg);

            // Header
            canvas.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
            canvas.fill_rect(0.0, 51.0, w, th.border_w, th.border);
            canvas.fill_rrect(10.0, 9.0, 84.0, 34.0, th.radius_sm, th.surface_hi);
            canvas.draw_text_centered(
                &mut fonts,
                if editing.is_some() { "< List" } else { "< Home" },
                52.0,
                31.0,
                12.5,
                true,
                th.text,
            );
            canvas.draw_text_centered(
                &mut fonts,
                if editing.is_some() { "Edit Note" } else { "Notes" },
                w * 0.5,
                32.0,
                16.5,
                true,
                th.accent,
            );
            canvas.fill_rrect(w - 88.0, 9.0, 78.0, 34.0, th.radius_sm, th.accent);
            canvas.draw_text_centered(
                &mut fonts,
                if editing.is_some() { "Save" } else { "+ New" },
                w - 49.0,
                31.0,
                12.5,
                true,
                th.accent_fg,
            );

            if let Some((_, ref body)) = editing {
                let box_h = h - 132.0;
                canvas.fill_rrect(12.0, 60.0, w - 24.0, box_h, th.radius, th.surface);
                canvas.stroke_rrect(
                    12.0,
                    60.0,
                    w - 24.0,
                    box_h,
                    th.radius,
                    if edit_bar_focus.is_none() { 2.0 } else { 1.2 },
                    if edit_bar_focus.is_none() { th.accent } else { th.border },
                );
                let text_px = 13.5;
                let line_h = (20.0 * ts).clamp(20.0, 32.0);
                let lines = wrap_lines_measured(&mut fonts, body, w - 52.0, text_px);
                let visible = ((box_h - 32.0) / line_h).max(1.0) as usize;
                let start = lines.len().saturating_sub(visible);
                for (i, ln) in lines.iter().skip(start).enumerate() {
                    let y = 60.0 + line_h + (i as f32) * line_h;
                    let disp = if start + i + 1 == lines.len() {
                        format!("{}|", ln)
                    } else {
                        ln.clone()
                    };
                    canvas.draw_text(&mut fonts, &disp, 22.0, y, text_px, false, th.text);
                }
                if !status.is_empty() {
                    canvas.fill_rrect(w - 114.0, 68.0, 94.0, 24.0, 6.0, th.ok_dim);
                    canvas.draw_text_centered(&mut fonts, &status, w - 67.0, 84.0, 11.0, true, th.ok);
                }

                // 4-button bottom bar: Save | Newline | OSK | Delete (D-Pad & touch)
                let bw = (w - 42.0) / 4.0;
                let by = h - 54.0;
                let btns = [
                    ("Save", th.ok, Rgba(10, 14, 20, 255)),
                    ("Enter", th.surface_hi, th.text),
                    ("OSK", th.info_dim, th.info),
                    ("Delete", th.danger_dim, th.danger),
                ];
                for (i, (lbl, bg, fg)) in btns.iter().enumerate() {
                    let bx = 12.0 + (i as f32) * (bw + 6.0);
                    let foc = edit_bar_focus == Some(i);
                    canvas.fill_rrect(bx, by, bw, 42.0, th.radius_sm, *bg);
                    canvas.stroke_rrect(
                        bx,
                        by,
                        bw,
                        42.0,
                        th.radius_sm,
                        if foc { 2.5 } else { 1.0 },
                        if foc { th.accent } else { th.border },
                    );
                    canvas.draw_text_centered(&mut fonts, lbl, bx + bw * 0.5, by + 26.0, 12.5, true, *fg);
                }
            } else if notes.is_empty() {
                canvas.draw_text_centered(&mut fonts, "No notes yet", w * 0.5, h * 0.44, 17.0, true, th.text);
                canvas.draw_text_centered(&mut fonts, "Press OK or tap + New to write", w * 0.5, h * 0.51, 12.5, false, th.muted);
            } else {
                for (vi, n) in notes.iter().skip(scroll).take(7).enumerate() {
                    let idx = scroll + vi;
                    let ry = 64.0 + (vi as f32) * 68.0;
                    let is_sel = idx == sel;
                    canvas.fill_rrect(14.0, ry, w - 28.0, 60.0, th.radius, if is_sel { th.surface_hi } else { th.surface });
                    canvas.stroke_rrect(
                        14.0,
                        ry,
                        w - 28.0,
                        60.0,
                        th.radius,
                        if is_sel { 2.5 } else { 1.0 },
                        if is_sel { th.accent } else { th.border },
                    );
                    let t: String = n.title.chars().take(28).collect();
                    canvas.draw_text(&mut fonts, &t, 24.0, ry + 26.0, 14.5, true, if is_sel { th.accent } else { th.text });
                    let p: String = if n.preview.is_empty() {
                        format!("{} chars", n.body.len())
                    } else {
                        n.preview.chars().take(34).collect()
                    };
                    canvas.draw_text(&mut fonts, &p, 24.0, ry + 48.0, 11.2, false, th.muted);
                }
            }

            if !status.is_empty() && editing.is_none() {
                canvas.draw_text_centered(&mut fonts, &status, w * 0.5, h - 14.0, 11.5, true, th.ok);
            } else if editing.is_none() {
                canvas.draw_text_centered(&mut fonts, "OK: Open  |  *: New  |  C: Delete", w * 0.5, h - 14.0, 11.0, false, th.muted);
            }

            win.present(&canvas);
            dirty = false;
        }
    }

    hide_osk();
    set_input_mode_req("abc");
}
