use std::collections::HashSet;
use std::fs;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{sway_cmd, sway_launch_or_focus};
use crate::sys::{
    claim_single_instance, haptic_if, send_shell_ipc, set_input_mode_req, toggle_osk,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone)]
struct DesktopApp {
    name: String,
    exec: String,
    comment: String,
}

#[derive(Clone)]
struct StorePkg {
    pkg: String,
    title: String,
    desc: String,
    cat: &'static str,
}

const CURATED_STORE: &[(&str, &str, &str, &str)] = &[
    ("badwolf", "BadWolf Browser", "Lightweight WebKitGTK browser", "Internet"),
    ("mpv", "mpv Media Player", "Video & audio player", "Media"),
    ("yt-dlp", "yt-dlp", "Download web videos/audio", "Media"),
    ("cmus", "cmus Music", "Fast console music player", "Media"),
    ("htop", "htop", "Interactive process monitor", "Tools"),
    ("nano", "GNU nano", "Simple text editor", "Tools"),
    ("tmux", "tmux", "Terminal multiplexer", "Tools"),
    ("curl", "curl", "HTTP transfer utility", "Tools"),
    ("git", "Git", "Version control system", "Dev"),
    ("python3", "Python 3", "Python interpreter", "Dev"),
    ("mgba", "mGBA", "Game Boy Advance emulator", "Games"),
    ("snes9x", "Snes9x", "SNES emulator", "Games"),
    ("nethack", "NetHack", "Classic roguelike RPG", "Games"),
    ("2048-c", "2048 CLI", "2048 puzzle game", "Games"),
];

fn scan_desktop_apps() -> Vec<DesktopApp> {
    let mut apps = Vec::new();
    let dirs = ["/usr/share/applications", "/usr/local/share/applications"];
    for dir in dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let fname = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            // Skip self, background helpers, X11/sxmo/GNOME leftovers
            if fname == "cat-s22flip-apps.desktop"
                || fname == "cat-s22flip-torch.desktop"
                || fname.starts_with("conky")
                || fname.starts_with("gcr-")
                || fname.starts_with("geoclue-")
                || fname.starts_with("libfm-")
                || fname.starts_with("lxshortcut")
                || fname.starts_with("org.freedesktop.")
                || fname.starts_with("org.gnome.")
                || fname.starts_with("sxmo-")
                || fname.starts_with("xdg-desktop-portal")
            {
                continue;
            }
            let Ok(txt) = fs::read_to_string(&p) else {
                continue;
            };
            let mut in_entry = false;
            let mut name = String::new();
            let mut exec = String::new();
            let mut comment = String::new();
            let mut no_display = false;
            for line in txt.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_entry = l == "[Desktop Entry]";
                    continue;
                }
                if !in_entry {
                    continue;
                }
                if let Some(v) = l.strip_prefix("Name=") {
                    if name.is_empty() {
                        name = v.to_string();
                    }
                } else if let Some(v) = l.strip_prefix("Exec=") {
                    exec = v.to_string();
                } else if let Some(v) = l.strip_prefix("Comment=") {
                    if comment.is_empty() {
                        comment = v.to_string();
                    }
                } else if l == "NoDisplay=true" || l == "Hidden=true" {
                    no_display = true;
                }
            }
            if !no_display && !name.is_empty() && !exec.is_empty() {
                // Strip freedesktop %u/%U/%f/%F placeholders
                let clean: Vec<&str> = exec
                    .split_whitespace()
                    .filter(|tok| !tok.starts_with('%'))
                    .collect();
                if !clean.is_empty() {
                    apps.push(DesktopApp {
                        name,
                        exec: clean.join(" "),
                        comment,
                    });
                }
            }
        }
    }
    apps.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    apps
}

fn installed_apk_set() -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(out) = Command::new("apk")
        .args(["info"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let t = line.trim();
            if !t.is_empty() {
                set.insert(t.to_string());
            }
        }
    }
    set
}

fn search_apk_store(query: &str) -> Vec<StorePkg> {
    let q = query.trim();
    if q.is_empty() {
        return CURATED_STORE
            .iter()
            .map(|(p, t, d, c)| StorePkg {
                pkg: (*p).to_string(),
                title: (*t).to_string(),
                desc: (*d).to_string(),
                cat: c,
            })
            .collect();
    }
    let mut out = Vec::new();
    if let Ok(res) = Command::new("apk")
        .args(["search", "-d", q])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        for line in String::from_utf8_lossy(&res.stdout).lines().take(35) {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            // Strip version suffix (-1.2.3-r0)
            let pkg = strip_apk_ver(l);
            if !pkg.is_empty() && !out.iter().any(|x: &StorePkg| x.pkg == pkg) {
                out.push(StorePkg {
                    title: pkg.clone(),
                    desc: l.to_string(),
                    pkg,
                    cat: "apk",
                });
            }
        }
    }
    out
}

fn strip_apk_ver(full: &str) -> String {
    let parts: Vec<&str> = full.split('-').collect();
    if parts.len() >= 3 {
        // Drop -<ver>-r<rel>
        let cut = parts.len() - 2;
        parts[..cut].join("-")
    } else {
        full.to_string()
    }
}

fn launch_desktop_exec(exec: &str) {
    let parts: Vec<&str> = exec.split_whitespace().collect();
    if parts.is_empty() {
        return;
    }
    let bin = parts[0];
    let args = &parts[1..];
    if bin.ends_with("cat-s22flip-shell") {
        let flag = args.first().copied().unwrap_or("");
        match flag {
            "--camera" => sway_launch_or_focus("cat-s22flip-camera", bin, &["--camera"]),
            "--gallery" | "--photos" => sway_launch_or_focus("cat-s22flip-gallery", bin, &["--gallery"]),
            "--files" => sway_launch_or_focus("cat-s22flip-files", bin, &["--files"]),
            "--calc" => sway_launch_or_focus("cat-s22flip-calc", bin, &["--calc"]),
            "--terminal" | "--term" => sway_launch_or_focus("cat-s22flip-terminal", bin, &["--terminal"]),
            "--notifs" | "--notifications" => sway_launch_or_focus("cat-s22flip-notifs", bin, &["--notifs"]),
            "--games" | "--arcade" => sway_launch_or_focus("cat-s22flip-games", bin, &["--games"]),
            "--settings" | "--quick" => {
                send_shell_ipc("quick");
                sway_cmd("workspace number 1");
            }
            "--dialer" | "--phone" => {
                send_shell_ipc("phone");
                sway_cmd("workspace number 1");
            }
            "--system" | "--power" => {
                send_shell_ipc("system");
                sway_cmd("workspace number 1");
            }
            _ => {
                send_shell_ipc("home");
                sway_cmd("workspace number 1");
            }
        }
        return;
    }
    let base = std::path::Path::new(bin)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(bin);
    if base.eq_ignore_ascii_case("badwolf") {
        let bargs = if args.is_empty() { &["https://duckduckgo.com"][..] } else { args };
        sway_launch_or_focus("badwolf", "badwolf", bargs);
    } else {
        sway_launch_or_focus(base, bin, args);
    }
}

#[derive(Clone)]
struct ApkJob {
    busy: bool,
    status: String,
    done_flag: bool,
}

pub fn run_apps() {
    claim_single_instance("/tmp/cat-s22flip-apps.pid");
    set_input_mode_req("abc");

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Apps & Store".into(),
        app_id: "cat-s22flip-apps".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let mut tab_store = false; // false = Installed, true = Store (apk)
    let mut installed_apps = scan_desktop_apps();
    let installed_pkgs_arc = Arc::new(Mutex::new(HashSet::<String>::new()));
    let pkgs_ready = Arc::new(Mutex::new(false));
    {
        let p_arc = Arc::clone(&installed_pkgs_arc);
        let p_rdy = Arc::clone(&pkgs_ready);
        thread::spawn(move || {
            let set = installed_apk_set();
            if let Ok(mut g) = p_arc.lock() {
                *g = set;
            }
            if let Ok(mut f) = p_rdy.lock() {
                *f = true;
            }
        });
    }
    let mut installed_pkgs = HashSet::new();
    let mut search_q = String::new();
    let mut store_items = search_apk_store("");
    let mut selected: usize = 0;
    let mut scroll: usize = 0;
    let mut dirty = true;
    let mut last_tick = Instant::now();

    let job = Arc::new(Mutex::new(ApkJob {
        busy: false,
        status: String::new(),
        done_flag: false,
    }));

    let trigger_apk = |pkg: String, remove: bool, job: Arc<Mutex<ApkJob>>| {
        {
            let mut j = job.lock().unwrap();
            if j.busy {
                return;
            }
            j.busy = true;
            j.done_flag = false;
            j.status = if remove {
                format!("Removing {}...", pkg)
            } else {
                format!("Installing {}...", pkg)
            };
        }
        thread::spawn(move || {
            let sub = if remove { "del" } else { "add" };
            let res = Command::new("sudo")
                .args(["-n", "apk", sub, &pkg])
                .stdin(Stdio::null())
                .output();
            let msg = match res {
                Ok(o) if o.status.success() => {
                    if remove {
                        format!("Removed {}", pkg)
                    } else {
                        format!("Installed {}", pkg)
                    }
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr);
                    let first = err.lines().next().unwrap_or("apk error");
                    format!("Failed: {}", first)
                }
                Err(_) => "sudo/apk unavailable".into(),
            };
            let mut j = job.lock().unwrap();
            j.busy = false;
            j.done_flag = true;
            j.status = msg;
        });
    };

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        {
            if let Ok(mut rdy) = pkgs_ready.lock() {
                if *rdy {
                    *rdy = false;
                    if let Ok(g) = installed_pkgs_arc.lock() {
                        installed_pkgs = g.clone();
                    }
                    dirty = true;
                }
            }
            let mut j = job.lock().unwrap();
            if j.done_flag {
                j.done_flag = false;
                installed_apps = scan_desktop_apps();
                installed_pkgs = installed_apk_set();
                dirty = true;
            }
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let list_top = if tab_store { 150.0 } else { 104.0 };
        let row_h = 64.0;
        let vis_rows = (((h - list_top - 48.0) / row_h).floor() as usize).max(1);
        let list_len = if tab_store { store_items.len() } else { installed_apps.len() };

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match act {
                        KeyAction::Left => {
                            if tab_store {
                                tab_store = false;
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        }
                        KeyAction::Right => {
                            if !tab_store {
                                tab_store = true;
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        }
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
                            if list_len > 0 && selected + 1 < list_len {
                                selected += 1;
                                if selected >= scroll + vis_rows {
                                    scroll = selected + 1 - vis_rows;
                                }
                            }
                            dirty = true;
                        }
                        KeyAction::Char(ch) if tab_store => {
                            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                                if search_q.len() < 24 {
                                    search_q.push(ch);
                                    store_items = search_apk_store(&search_q);
                                    selected = 0;
                                    scroll = 0;
                                    dirty = true;
                                }
                            }
                        }
                        KeyAction::Backspace if tab_store => {
                            if search_q.pop().is_some() {
                                store_items = search_apk_store(&search_q);
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        }
                        KeyAction::Enter => {
                            if tab_store {
                                if let Some(sp) = store_items.get(selected) {
                                    let is_inst = installed_pkgs.contains(&sp.pkg);
                                    trigger_apk(sp.pkg.clone(), is_inst, Arc::clone(&job));
                                    dirty = true;
                                }
                            } else if let Some(app) = installed_apps.get(selected) {
                                launch_desktop_exec(&app.exec);
                            }
                        }
                        KeyAction::Back | KeyAction::Home => {
                            sway_cmd("workspace number 1");
                        }
                        _ => {}
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    if y < 52.0 {
                        if x < 88.0 {
                            sway_cmd("workspace number 1");
                        } else if x >= w - 84.0 {
                            installed_apps = scan_desktop_apps();
                            installed_pkgs = installed_apk_set();
                            store_items = search_apk_store(&search_q);
                            dirty = true;
                        }
                    } else if y >= 56.0 && y < 96.0 {
                        tab_store = x >= w * 0.5;
                        selected = 0;
                        scroll = 0;
                        dirty = true;
                    } else if tab_store && y >= 100.0 && y < 144.0 {
                        if x >= w - 82.0 {
                            toggle_osk();
                        } else if x >= w - 150.0 {
                            search_q.clear();
                            store_items = search_apk_store("");
                            selected = 0;
                            scroll = 0;
                            dirty = true;
                        } else {
                            toggle_osk();
                        }
                    } else if y >= list_top && y < h - 48.0 {
                        let row = ((y - list_top) / row_h) as usize;
                        let idx = scroll + row;
                        if idx < list_len {
                            selected = idx;
                            if tab_store {
                                if x >= w - 104.0 {
                                    let sp = &store_items[idx];
                                    let is_inst = installed_pkgs.contains(&sp.pkg);
                                    trigger_apk(sp.pkg.clone(), is_inst, Arc::clone(&job));
                                }
                            } else {
                                launch_desktop_exec(&installed_apps[idx].exec);
                            }
                            dirty = true;
                        }
                    } else if y >= h - 48.0 {
                        if x < w * 0.5 && scroll > 0 {
                            scroll = scroll.saturating_sub(vis_rows);
                            selected = scroll;
                            dirty = true;
                        } else if x >= w * 0.5 && scroll + vis_rows < list_len {
                            scroll = (scroll + vis_rows).min(list_len.saturating_sub(1));
                            selected = scroll;
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= Duration::from_secs(1) {
            last_tick = Instant::now();
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                dirty = true;
            }
            if job.lock().unwrap().busy {
                dirty = true;
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            let jsnap = job.lock().unwrap().clone();
            canvas.resize(win.state.width, win.state.height);
            draw_apps(
                &mut canvas,
                &mut fonts,
                &th,
                tab_store,
                &installed_apps,
                &installed_pkgs,
                &search_q,
                &store_items,
                selected,
                scroll,
                vis_rows,
                &jsnap,
            );
            win.present(&canvas);
            dirty = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_apps(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    tab_store: bool,
    installed_apps: &[DesktopApp],
    installed_pkgs: &HashSet<String>,
    search_q: &str,
    store_items: &[StorePkg],
    selected: usize,
    scroll: usize,
    vis_rows: usize,
    job: &ApkJob,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "< Home", 47.0, 31.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Apps & Store", w * 0.5, 32.0, 17.0, true, th.text);
    c.fill_rrect(w - 78.0, 9.0, 68.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "Sync", w - 44.0, 31.0, 13.0, true, th.accent);

    // 2 Tabs: Installed | Store (apk)
    let tw = (w - 24.0) * 0.5;
    let tabs = [
        (format!("Installed ({})", installed_apps.len()), !tab_store),
        ("Store (apk)".to_string(), tab_store),
    ];
    for (i, (lbl, act)) in tabs.iter().enumerate() {
        let bx = 12.0 + (i as f32) * tw + if i == 1 { 4.0 } else { 0.0 };
        c.fill_rrect(bx, 58.0, tw - 4.0, 36.0, th.radius_sm, if *act { th.accent } else { th.surface });
        c.stroke_rrect(bx, 58.0, tw - 4.0, 36.0, th.radius_sm, 1.0, th.border);
        c.draw_text_centered(
            fonts,
            lbl,
            bx + (tw - 4.0) * 0.5,
            81.0,
            14.0,
            true,
            if *act { th.accent_fg } else { th.text },
        );
    }

    // Store search bar
    let list_top = if tab_store {
        c.fill_rrect(12.0, 102.0, w - 166.0, 38.0, th.radius_sm, th.surface);
        c.stroke_rrect(12.0, 102.0, w - 166.0, 38.0, th.radius_sm, 1.5, th.accent);
        let qdisp = if search_q.is_empty() {
            "Type to search apk...".to_string()
        } else {
            format!("{}|", search_q)
        };
        c.draw_text(
            fonts,
            &qdisp,
            22.0,
            126.0,
            14.0,
            !search_q.is_empty(),
            if search_q.is_empty() { th.muted } else { th.text },
        );

        c.fill_rrect(w - 148.0, 102.0, 62.0, 38.0, th.radius_sm, th.surface_hi);
        c.draw_text_centered(fonts, "Clear", w - 117.0, 126.0, 12.5, true, th.muted);

        c.fill_rrect(w - 80.0, 102.0, 68.0, 38.0, th.radius_sm, th.surface_hi);
        c.draw_text_centered(fonts, "OSK", w - 46.0, 126.0, 13.0, true, th.accent);
        150.0
    } else {
        104.0
    };

    let row_h = 64.0;
    if !tab_store {
        if installed_apps.is_empty() {
            c.draw_text_centered(fonts, "No desktop apps installed", w * 0.5, 250.0, 15.0, false, th.muted);
        } else {
            for r in 0..vis_rows {
                let idx = scroll + r;
                if idx >= installed_apps.len() {
                    break;
                }
                let a = &installed_apps[idx];
                let ry = list_top + (r as f32) * row_h;
                let is_sel = idx == selected;
                c.fill_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
                c.stroke_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });
                c.draw_text(fonts, &a.name, 24.0, ry + 26.0, 15.5, true, th.text);
                let sub = if a.comment.is_empty() { &a.exec } else { &a.comment };
                let s_trunc = if sub.len() > 36 { &sub[..36] } else { sub };
                c.draw_text(fonts, s_trunc, 24.0, ry + 47.0, 12.0, false, th.muted);
                c.fill_rrect(w - 84.0, ry + 14.0, 62.0, 32.0, th.radius_sm, th.accent);
                c.draw_text_centered(fonts, "Open", w - 53.0, ry + 35.0, 13.0, true, th.accent_fg);
            }
        }
    } else if store_items.is_empty() {
        c.draw_text_centered(fonts, "No matching packages", w * 0.5, 260.0, 15.0, false, th.muted);
    } else {
        for r in 0..vis_rows {
            let idx = scroll + r;
            if idx >= store_items.len() {
                break;
            }
            let sp = &store_items[idx];
            let is_inst = installed_pkgs.contains(&sp.pkg);
            let ry = list_top + (r as f32) * row_h;
            let is_sel = idx == selected;
            c.fill_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
            c.stroke_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });
            c.draw_text(fonts, &sp.title, 24.0, ry + 25.0, 15.0, true, th.text);
            let sub = format!("[{}] {}", sp.cat, sp.desc);
            let s_trunc = if sub.len() > 36 { &sub[..36] } else { &sub };
            c.draw_text(fonts, s_trunc, 24.0, ry + 47.0, 12.0, false, th.muted);

            let (blbl, bbg, bfg) = if is_inst {
                ("Remove", th.surface_hi, th.danger)
            } else {
                ("Install", th.ok, Rgba(12, 16, 22, 255))
            };
            c.fill_rrect(w - 94.0, ry + 14.0, 72.0, 32.0, th.radius_sm, bbg);
            c.stroke_rrect(w - 94.0, ry + 14.0, 72.0, 32.0, th.radius_sm, 1.0, th.border);
            c.draw_text_centered(fonts, blbl, w - 58.0, ry + 35.0, 12.5, true, bfg);
        }
    }

    // Footer status / pager
    c.fill_rect(0.0, h - 46.0, w, 46.0, th.bar_bg);
    c.fill_rect(0.0, h - 46.0, w, th.border_w, th.border);
    let foot = if !job.status.is_empty() {
        job.status.clone()
    } else if tab_store {
        "OK: Install/Remove  |  Left: Installed  |  Tap footer: Page".into()
    } else {
        "OK: Launch  |  Right: apk Store  |  Back: Home".into()
    };
    c.draw_text_centered(fonts, &foot, w * 0.5, h - 18.0, 12.0, job.busy, if job.busy { th.accent } else { th.muted });
}
