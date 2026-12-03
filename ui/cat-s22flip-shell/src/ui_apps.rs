use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{sway_cmd, sway_launch_or_focus};
use crate::sys::{
    apk_manage_pkg, apk_update_index, claim_single_instance, haptic_if, inspect_apk_file,
    install_local_apk, send_shell_ipc, set_input_mode_req, take_app_ipc, toggle_osk, ApkKind,
};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppsTab {
    Installed,
    Store,
    Local,
}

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

#[derive(Clone)]
struct LocalEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    is_parent: bool,
    size: u64,
    apk_kind: ApkKind,
}

// Every package verified live against postmarketOS / Alpine edge aarch64 repositories.
const CURATED_STORE: &[(&str, &str, &str, &str)] = &[
    ("badwolf", "BadWolf Browser", "Lightweight WebKitGTK browser", "Internet"),
    ("mpv", "mpv Media Player", "Video & audio player", "Media"),
    ("yt-dlp", "yt-dlp", "Download web videos/audio", "Media"),
    ("cmus", "cmus Music", "Fast console music player", "Media"),
    ("htop", "htop", "Interactive process monitor", "Tools"),
    ("btop", "btop++", "Modern resource monitor", "Tools"),
    ("nano", "GNU nano", "Simple text editor", "Tools"),
    ("vim", "Vim", "Power text editor", "Tools"),
    ("tmux", "tmux", "Terminal multiplexer", "Tools"),
    ("mc", "Midnight Commander", "Dual-pane console file manager", "Tools"),
    ("ranger", "ranger", "Console file browser", "Tools"),
    ("curl", "curl", "HTTP transfer utility", "Tools"),
    ("git", "Git", "Version control system", "Dev"),
    ("python3", "Python 3", "Python interpreter", "Dev"),
    ("mgba", "mGBA", "Game Boy Advance emulator", "Games"),
    ("nethack", "NetHack", "Classic roguelike RPG", "Games"),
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
                || fname == "chromium.desktop"
                || fname == "org.kde.falkon.desktop"
                || fname == "com.libretro.retroarch.desktop"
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

fn find_sd_dir() -> PathBuf {
    for p in ["/media", "/run/media", "/mnt"] {
        if let Ok(rd) = fs::read_dir(p) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    return e.path();
                }
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let extra = PathBuf::from(home).join("Storage");
    if extra.is_dir() {
        return extra;
    }
    PathBuf::from("/mnt")
}

fn read_local_apk_dir(dir: &Path) -> Vec<LocalEntry> {
    let mut out = Vec::new();
    if let Some(parent) = dir.parent() {
        out.push(LocalEntry {
            path: parent.to_path_buf(),
            name: ".. (Parent folder)".into(),
            is_dir: true,
            is_parent: true,
            size: 0,
            apk_kind: ApkKind::Unknown,
        });
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    let mut dirs = Vec::new();
    let mut apks = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            dirs.push(LocalEntry {
                path,
                name,
                is_dir: true,
                is_parent: false,
                size: 0,
                apk_kind: ApkKind::Unknown,
            });
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("apk"))
            .unwrap_or(false)
        {
            let kind = inspect_apk_file(&path);
            apks.push(LocalEntry {
                path,
                name,
                is_dir: false,
                is_parent: false,
                size: meta.len(),
                apk_kind: kind,
            });
        }
    }
    dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    apks.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out.extend(apks);
    out.extend(dirs);
    out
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

fn installed_apk_set() -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(out) = Command::new("/sbin/apk")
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
    if let Ok(res) = Command::new("/sbin/apk")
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
            "--j2me" | "--freej2me" => sway_launch_or_focus("cat-s22flip-j2me", bin, &["--j2me"]),
            "--messages" | "--sms" => sway_launch_or_focus("cat-s22flip-messages", bin, &["--messages"]),
            "--clock" | "--alarm" => sway_launch_or_focus("cat-s22flip-clock", bin, &["--clock"]),
            "--contacts" => sway_launch_or_focus("cat-s22flip-contacts", bin, &["--contacts"]),
            "--maps" | "--gps" => sway_launch_or_focus("cat-s22flip-maps", bin, &["--maps"]),
            "--notes" => sway_launch_or_focus("cat-s22flip-notes", bin, &["--notes"]),
            "--recorder" | "--voice" => sway_launch_or_focus("cat-s22flip-recorder", bin, &["--recorder"]),
            "--sensors" | "--level" => sway_launch_or_focus("cat-s22flip-sensors", bin, &["--sensors"]),
            "--settings" => {
                send_shell_ipc("settings");
                sway_cmd("workspace number 1");
            }
            "--quick" => {
                send_shell_ipc("quick-shade");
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
    let base = Path::new(bin)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(bin);
    if base.eq_ignore_ascii_case("cat-s22flip-browser")
        || base.eq_ignore_ascii_case("falkon")
        || base.eq_ignore_ascii_case("chromium")
        || base.eq_ignore_ascii_case("chromium-browser")
    {
        sway_launch_or_focus("falkon", "/usr/local/bin/cat-s22flip-browser", &[]);
    } else if base.eq_ignore_ascii_case("cat-s22flip-retroarch") || base.eq_ignore_ascii_case("retroarch") {
        sway_launch_or_focus("retroarch", "/usr/local/bin/cat-s22flip-retroarch", &[]);
    } else if base.eq_ignore_ascii_case("cat-s22flip-ytc") || base.eq_ignore_ascii_case("yt_ui") {
        sway_launch_or_focus("yt_ui", "/usr/local/bin/cat-s22flip-ytc", &[]);
    } else if base.eq_ignore_ascii_case("badwolf") {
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
    ok: Option<bool>,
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

    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into()));
    let dl_dir = home.join("Downloads");
    let mut local_dir = if dl_dir.is_dir() { dl_dir.clone() } else { home.clone() };
    let mut local_entries = read_local_apk_dir(&local_dir);
    let local_shortcuts: [(&str, PathBuf); 4] = [
        ("DLs", dl_dir),
        ("Home", home.clone()),
        ("SD", find_sd_dir()),
        ("/", PathBuf::from("/")),
    ];

    let mut tab = AppsTab::Installed;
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
        ok: None,
        done_flag: false,
    }));

    let trigger_pkg = |pkg: String, remove: bool, job: Arc<Mutex<ApkJob>>| {
        {
            let mut j = job.lock().unwrap();
            if j.busy {
                return;
            }
            j.busy = true;
            j.ok = None;
            j.done_flag = false;
            j.status = if remove {
                format!("Removing {}...", pkg)
            } else {
                format!("Installing {}...", pkg)
            };
        }
        thread::spawn(move || {
            let res = apk_manage_pkg(&pkg, remove);
            let mut j = job.lock().unwrap();
            j.busy = false;
            j.done_flag = true;
            match res {
                Ok(m) => {
                    j.ok = Some(true);
                    j.status = m;
                }
                Err(e) => {
                    j.ok = Some(false);
                    j.status = format!("Error: {}", e);
                }
            }
        });
    };

    let trigger_local_apk = |path: PathBuf, job: Arc<Mutex<ApkJob>>| {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.apk")
            .to_string();
        {
            let mut j = job.lock().unwrap();
            if j.busy {
                return;
            }
            j.busy = true;
            j.ok = None;
            j.done_flag = false;
            j.status = format!("Installing {}...", name);
        }
        thread::spawn(move || {
            let res = install_local_apk(&path);
            let mut j = job.lock().unwrap();
            j.busy = false;
            j.done_flag = true;
            match res {
                Ok(m) => {
                    j.ok = Some(true);
                    j.status = m;
                }
                Err(e) => {
                    j.ok = Some(false);
                    j.status = e;
                }
            }
        });
    };

    let trigger_sync = |job: Arc<Mutex<ApkJob>>| {
        {
            let mut j = job.lock().unwrap();
            if j.busy {
                return;
            }
            j.busy = true;
            j.ok = None;
            j.done_flag = false;
            j.status = "Syncing apk repositories...".into();
        }
        thread::spawn(move || {
            let res = apk_update_index();
            let mut j = job.lock().unwrap();
            j.busy = false;
            j.done_flag = true;
            match res {
                Ok(m) => {
                    j.ok = Some(true);
                    j.status = m;
                }
                Err(e) => {
                    j.ok = Some(false);
                    j.status = format!("Sync failed: {}", e);
                }
            }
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
                local_entries = read_local_apk_dir(&local_dir);
                dirty = true;
            }
        }

        if let Some(cmd) = take_app_ipc("apps") {
            if cmd == "back" {
                match tab {
                    AppsTab::Local => {
                        if let Some(parent) = local_dir.parent() {
                            if local_dir != home && local_dir != Path::new("/") {
                                local_dir = parent.to_path_buf();
                                local_entries = read_local_apk_dir(&local_dir);
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            } else {
                                tab = AppsTab::Installed;
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        } else {
                            tab = AppsTab::Installed;
                            selected = 0;
                            scroll = 0;
                            dirty = true;
                        }
                    }
                    AppsTab::Store => {
                        tab = AppsTab::Installed;
                        selected = 0;
                        scroll = 0;
                        dirty = true;
                    }
                    AppsTab::Installed => {
                        sway_cmd("workspace number 1");
                    }
                }
            }
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let list_top = match tab {
            AppsTab::Installed => 104.0,
            AppsTab::Store => 150.0,
            AppsTab::Local => 162.0,
        };
        let has_banner = !job.lock().unwrap().status.is_empty();
        let bottom_reserve = if has_banner { 82.0 } else { 46.0 };
        let row_h = 62.0;
        let vis_rows = (((h - list_top - bottom_reserve) / row_h).floor() as usize).max(1);
        let list_len = match tab {
            AppsTab::Installed => installed_apps.len(),
            AppsTab::Store => store_items.len(),
            AppsTab::Local => local_entries.len(),
        };

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    installed_apps = scan_desktop_apps();
                    if tab == AppsTab::Local {
                        local_entries = read_local_apk_dir(&local_dir);
                    }
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match act {
                        KeyAction::Left => {
                            tab = match tab {
                                AppsTab::Installed => AppsTab::Installed,
                                AppsTab::Store => AppsTab::Installed,
                                AppsTab::Local => AppsTab::Store,
                            };
                            selected = 0;
                            scroll = 0;
                            dirty = true;
                        }
                        KeyAction::Right => {
                            tab = match tab {
                                AppsTab::Installed => AppsTab::Store,
                                AppsTab::Store => {
                                    local_entries = read_local_apk_dir(&local_dir);
                                    AppsTab::Local
                                }
                                AppsTab::Local => AppsTab::Local,
                            };
                            selected = 0;
                            scroll = 0;
                            dirty = true;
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
                        KeyAction::Char(ch) if tab == AppsTab::Store => {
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
                        KeyAction::Backspace if tab == AppsTab::Store => {
                            if search_q.pop().is_some() {
                                store_items = search_apk_store(&search_q);
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        }
                        KeyAction::Backspace if tab == AppsTab::Local => {
                            if let Some(parent) = local_dir.parent() {
                                local_dir = parent.to_path_buf();
                                local_entries = read_local_apk_dir(&local_dir);
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            }
                        }
                        KeyAction::Enter => match tab {
                            AppsTab::Installed => {
                                if let Some(app) = installed_apps.get(selected) {
                                    launch_desktop_exec(&app.exec);
                                }
                            }
                            AppsTab::Store => {
                                if let Some(sp) = store_items.get(selected) {
                                    let is_inst = installed_pkgs.contains(&sp.pkg);
                                    trigger_pkg(sp.pkg.clone(), is_inst, Arc::clone(&job));
                                    dirty = true;
                                }
                            }
                            AppsTab::Local => {
                                if let Some(ent) = local_entries.get(selected).cloned() {
                                    if ent.is_dir {
                                        local_dir = ent.path;
                                        local_entries = read_local_apk_dir(&local_dir);
                                        selected = 0;
                                        scroll = 0;
                                    } else {
                                        trigger_local_apk(ent.path, Arc::clone(&job));
                                    }
                                    dirty = true;
                                }
                            }
                        },
                        KeyAction::Back => {
                            if tab == AppsTab::Local {
                                if let Some(parent) = local_dir.parent() {
                                    if local_dir != home && local_dir != Path::new("/") {
                                        local_dir = parent.to_path_buf();
                                        local_entries = read_local_apk_dir(&local_dir);
                                        selected = 0;
                                        scroll = 0;
                                        dirty = true;
                                        continue;
                                    }
                                }
                                tab = AppsTab::Installed;
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            } else if tab == AppsTab::Store {
                                tab = AppsTab::Installed;
                                selected = 0;
                                scroll = 0;
                                dirty = true;
                            } else {
                                sway_cmd("workspace number 1");
                            }
                        }
                        KeyAction::Home => {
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
                            local_entries = read_local_apk_dir(&local_dir);
                            trigger_sync(Arc::clone(&job));
                            dirty = true;
                        }
                    } else if y >= 56.0 && y < 96.0 {
                        let tw = (w - 24.0) / 3.0;
                        tab = if x < 12.0 + tw {
                            AppsTab::Installed
                        } else if x < 12.0 + tw * 2.0 {
                            AppsTab::Store
                        } else {
                            local_entries = read_local_apk_dir(&local_dir);
                            AppsTab::Local
                        };
                        selected = 0;
                        scroll = 0;
                        dirty = true;
                    } else if tab == AppsTab::Store && y >= 100.0 && y < 144.0 {
                        if x >= w - 82.0 {
                            toggle_osk();
                        } else if x >= w - 150.0 {
                            search_q.clear();
                            store_items = search_apk_store("");
                            selected = 0;
                            scroll = 0;
                            dirty = true;
                        }
                    } else if tab == AppsTab::Local && y >= 100.0 && y < 136.0 {
                        let pw = (w - 24.0) / 4.0;
                        let idx = (((x - 12.0) / pw).floor() as i32).clamp(0, 3) as usize;
                        let target = local_shortcuts[idx].1.clone();
                        if target.is_dir() {
                            local_dir = target;
                            local_entries = read_local_apk_dir(&local_dir);
                            selected = 0;
                            scroll = 0;
                        } else {
                            let mut j = job.lock().unwrap();
                            j.ok = Some(false);
                            j.status = format!("{} not mounted", local_shortcuts[idx].0);
                        }
                        dirty = true;
                    } else if y >= list_top && y < h - bottom_reserve {
                        let row = ((y - list_top) / row_h) as usize;
                        let idx = scroll + row;
                        if idx < list_len {
                            let was_sel = selected == idx;
                            selected = idx;
                            match tab {
                                AppsTab::Installed => {
                                    launch_desktop_exec(&installed_apps[idx].exec);
                                }
                                AppsTab::Store => {
                                    if x >= w - 110.0 || was_sel {
                                        let sp = &store_items[idx];
                                        let is_inst = installed_pkgs.contains(&sp.pkg);
                                        trigger_pkg(sp.pkg.clone(), is_inst, Arc::clone(&job));
                                    }
                                }
                                AppsTab::Local => {
                                    let ent = local_entries[idx].clone();
                                    if ent.is_dir {
                                        local_dir = ent.path;
                                        local_entries = read_local_apk_dir(&local_dir);
                                        selected = 0;
                                        scroll = 0;
                                    } else if x >= w - 110.0 || was_sel {
                                        trigger_local_apk(ent.path, Arc::clone(&job));
                                    }
                                }
                            }
                            dirty = true;
                        }
                    } else if y >= h - 46.0 {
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

        if last_tick.elapsed() >= Duration::from_millis(600) {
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
                tab,
                &installed_apps,
                &installed_pkgs,
                &search_q,
                &store_items,
                &local_dir,
                &local_entries,
                &local_shortcuts,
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
    tab: AppsTab,
    installed_apps: &[DesktopApp],
    installed_pkgs: &HashSet<String>,
    search_q: &str,
    store_items: &[StorePkg],
    local_dir: &Path,
    local_entries: &[LocalEntry],
    local_shortcuts: &[(&str, PathBuf); 4],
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
    c.stroke_rrect(w - 78.0, 9.0, 68.0, 34.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "Sync", w - 44.0, 31.0, 13.0, true, th.accent);

    // 3 Tabs: Installed | Store (apk) | Local .apk
    let tw = (w - 24.0) / 3.0;
    let tabs = [
        (format!("Apps ({})", installed_apps.len()), tab == AppsTab::Installed),
        ("Store (apk)".to_string(), tab == AppsTab::Store),
        ("Local .apk".to_string(), tab == AppsTab::Local),
    ];
    for (i, (lbl, act)) in tabs.iter().enumerate() {
        let bx = 12.0 + (i as f32) * tw + 2.0;
        c.fill_rrect(bx, 58.0, tw - 4.0, 36.0, th.radius_sm, if *act { th.accent } else { th.surface });
        c.stroke_rrect(bx, 58.0, tw - 4.0, 36.0, th.radius_sm, 1.0, th.border);
        c.draw_text_centered(
            fonts,
            lbl,
            bx + (tw - 4.0) * 0.5,
            81.0,
            13.0,
            true,
            if *act { th.accent_fg } else { th.text },
        );
    }

    // Sub-header per tab
    let list_top = match tab {
        AppsTab::Installed => 104.0,
        AppsTab::Store => {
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
        }
        AppsTab::Local => {
            let pw = (w - 24.0) / 4.0;
            for (i, (lbl, target)) in local_shortcuts.iter().enumerate() {
                let bx = 12.0 + (i as f32) * pw + 2.0;
                let active = local_dir == target.as_path();
                c.fill_rrect(bx, 102.0, pw - 4.0, 30.0, th.radius_sm, if active { th.accent } else { th.surface });
                c.stroke_rrect(bx, 102.0, pw - 4.0, 30.0, th.radius_sm, 1.0, th.border);
                c.draw_text_centered(
                    fonts,
                    lbl,
                    bx + (pw - 4.0) * 0.5,
                    121.0,
                    12.5,
                    true,
                    if active { th.accent_fg } else { th.text },
                );
            }
            let ps = local_dir.to_string_lossy();
            let short = if ps.len() > 42 {
                format!("...{}", &ps[ps.len() - 40..])
            } else {
                ps.to_string()
            };
            c.draw_text(fonts, &short, 14.0, 152.0, 12.0, true, th.accent);
            162.0
        }
    };

    let row_h = 62.0;
    match tab {
        AppsTab::Installed => {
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
                    c.draw_text(fonts, &a.name, 24.0, ry + 25.0, 15.5, true, th.text);
                    let sub = if a.comment.is_empty() { &a.exec } else { &a.comment };
                    let s_trunc = if sub.len() > 36 { &sub[..36] } else { sub };
                    c.draw_text(fonts, s_trunc, 24.0, ry + 45.0, 12.0, false, th.muted);
                    c.fill_rrect(w - 84.0, ry + 13.0, 62.0, 32.0, th.radius_sm, th.accent);
                    c.draw_text_centered(fonts, "Open", w - 53.0, ry + 34.0, 13.0, true, th.accent_fg);
                }
            }
        }
        AppsTab::Store => {
            if store_items.is_empty() {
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
                    let s_trunc = if sub.len() > 35 { &sub[..35] } else { &sub };
                    c.draw_text(fonts, s_trunc, 24.0, ry + 45.0, 12.0, false, th.muted);

                    let (blbl, bbg, bfg) = if is_inst {
                        ("Remove", th.surface_hi, th.danger)
                    } else {
                        ("Install", th.ok, Rgba(12, 16, 22, 255))
                    };
                    c.fill_rrect(w - 94.0, ry + 13.0, 72.0, 32.0, th.radius_sm, bbg);
                    c.stroke_rrect(w - 94.0, ry + 13.0, 72.0, 32.0, th.radius_sm, 1.0, th.border);
                    c.draw_text_centered(fonts, blbl, w - 58.0, ry + 34.0, 12.5, true, bfg);
                }
            }
        }
        AppsTab::Local => {
            if local_entries.is_empty() {
                c.draw_text_centered(fonts, "No folders or .apk files here", w * 0.5, 280.0, 15.0, false, th.muted);
            } else {
                for r in 0..vis_rows {
                    let idx = scroll + r;
                    if idx >= local_entries.len() {
                        break;
                    }
                    let ent = &local_entries[idx];
                    let ry = list_top + (r as f32) * row_h;
                    let is_sel = idx == selected;
                    c.fill_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
                    c.stroke_rrect(12.0, ry + 2.0, w - 24.0, row_h - 6.0, th.radius_sm, if is_sel { 2.0 } else { 1.0 }, if is_sel { th.accent } else { th.border });

                    let (badge, bcol) = if ent.is_dir {
                        ("DIR", th.accent)
                    } else if ent.apk_kind == ApkKind::Android {
                        ("AND", th.danger)
                    } else {
                        ("APK", th.ok)
                    };
                    c.fill_rrect(20.0, ry + 14.0, 38.0, 28.0, 5.0, th.bg);
                    c.draw_text_centered(fonts, badge, 39.0, ry + 32.0, 10.5, true, bcol);

                    let dname = if ent.name.len() > 24 {
                        format!("{}...", &ent.name[..22])
                    } else {
                        ent.name.clone()
                    };
                    c.draw_text(fonts, &dname, 66.0, ry + 26.0, 14.5, true, th.text);

                    if ent.is_dir {
                        let sub = if ent.is_parent { "Go up one folder" } else { "Open folder" };
                        c.draw_text(fonts, sub, 66.0, ry + 45.0, 11.5, false, th.muted);
                        c.draw_text_right(fonts, ">", w - 24.0, ry + 34.0, 15.0, true, th.accent);
                    } else {
                        let kind_s = match ent.apk_kind {
                            ApkKind::Alpine => "Alpine Linux package",
                            ApkKind::Android => "Android APK (needs Waydroid)",
                            ApkKind::Unknown => "Local .apk file",
                        };
                        c.draw_text(
                            fonts,
                            &format!("{}  |  {}", fmt_size(ent.size), kind_s),
                            66.0,
                            ry + 45.0,
                            11.5,
                            false,
                            th.muted,
                        );
                        c.fill_rrect(w - 94.0, ry + 13.0, 72.0, 32.0, th.radius_sm, th.ok);
                        c.draw_text_centered(fonts, "Install", w - 58.0, ry + 34.0, 12.5, true, Rgba(12, 16, 22, 255));
                    }
                }
            }
        }
    }

    // Prominent status banner for active / completed apk jobs
    if !job.status.is_empty() {
        let (bbg, bbd, bfg) = if job.busy {
            (th.accent_dim, th.accent, th.accent)
        } else if job.ok == Some(true) {
            (th.ok_dim, th.ok, th.ok)
        } else {
            (th.danger_dim, th.danger, th.danger)
        };
        c.fill_rrect(12.0, h - 80.0, w - 24.0, 30.0, 6.0, bbg);
        c.stroke_rrect(12.0, h - 80.0, w - 24.0, 30.0, 6.0, 1.5, bbd);
        let msg = if job.status.len() > 46 {
            format!("{}...", &job.status[..44])
        } else {
            job.status.clone()
        };
        c.draw_text_centered(fonts, &msg, w * 0.5, h - 61.0, 12.0, true, bfg);
    }

    // Footer pager / controls
    c.fill_rect(0.0, h - 46.0, w, 46.0, th.bar_bg);
    c.fill_rect(0.0, h - 46.0, w, th.border_w, th.border);
    let foot = match tab {
        AppsTab::Installed => "OK: Launch  |  Right: Store  |  Back: Home",
        AppsTab::Store => "OK: Install/Del  |  L/R: Tabs  |  Footer: Page",
        AppsTab::Local => "OK: Open/Install .apk  |  Back: Up  |  Footer: Page",
    };
    c.draw_text_centered(fonts, foot, w * 0.5, h - 18.0, 11.5, false, th.muted);
}
