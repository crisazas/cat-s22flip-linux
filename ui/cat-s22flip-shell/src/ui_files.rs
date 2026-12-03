use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::{sway_cmd, sway_launch_or_focus};
use crate::sys::{
    bt_share_file, claim_single_instance, find_mounted_sd_dir, haptic_if, inspect_apk_file,
    install_local_apk, launch_detached, list_bt_paired, scan_mount_sd, take_app_ipc, ApkKind,
};
use crate::theme::{Prefs, Theme};
use crate::ui_gallery::draw_bt_picker;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilesZone {
    Header(usize),    // 0: < Home, 1: .Hidden
    Shortcuts(usize), // 0..=5: Home, Pics, DLs, Data, SD, /
    List,             // file/folder rows
    Actions(usize),   // 0..=4: Up .., Move/Cancel, Copy/Paste, BT, Del
}

#[derive(Clone)]
struct FileEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

fn disk_usage_gb(path: &Path) -> Option<(f64, f64)> {
    let cs = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cs.as_ptr(), &mut st) != 0 {
            return None;
        }
        let frsize = st.f_frsize as f64;
        let total = (st.f_blocks as f64) * frsize / 1_073_741_824.0;
        let free = (st.f_bavail as f64) * frsize / 1_073_741_824.0;
        let used = (total - free).max(0.0);
        Some((used, total.max(0.1)))
    }
}

fn read_dir_entries(dir: &Path, show_hidden: bool) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        out.push(FileEntry {
            path,
            name,
            is_dir,
            size,
        });
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    out
}

fn fmt_size(b: u64) -> String {
    if b >= 1_073_741_824 {
        format!("{:.1} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{} KB", (b + 512) / 1024)
    } else {
        format!("{} B", b)
    }
}

fn copy_path_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_path_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst)?;
        Ok(())
    }
}

fn move_path_cross_fs(src: &Path, dst: &Path) -> std::io::Result<()> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_path_recursive(src, dst)?;
    if src.is_dir() {
        fs::remove_dir_all(src)
    } else {
        fs::remove_file(src)
    }
}

fn build_shortcuts(home: &Path) -> [(&'static str, Option<PathBuf>); 6] {
    [
        ("Home", Some(home.to_path_buf())),
        ("Pics", Some(home.join("Pictures"))),
        ("DLs", Some(home.join("Downloads"))),
        ("Data", Some(home.join("Storage"))),
        ("SD", find_mounted_sd_dir()),
        ("/", Some(PathBuf::from("/"))),
    ]
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn run_files() {
    claim_single_instance("/tmp/cat-s22flip-files.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Files".into(),
        app_id: "cat-s22flip-files".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into()));
    let mut cur_dir = home.clone();
    let mut show_hidden = false;
    let mut entries = read_dir_entries(&cur_dir, show_hidden);
    let mut selected: usize = 0;
    let mut scroll: usize = 0;
    let mut zone = FilesZone::List;
    let mut clipboard: Option<(PathBuf, bool)> = None; // (path, is_move)
    let mut del_confirm: Option<PathBuf> = None;
    let mut status_msg = String::new();
    let mut text_viewer: Option<(String, Vec<String>, usize)> = None;
    let mut bt_modal: Option<(PathBuf, Vec<(String, String)>, usize)> = None;
    let mut apk_modal: Option<(PathBuf, String, u64, ApkKind, usize)> = None; // usize: 0=Cancel, 1=Install
    let apk_job: Arc<Mutex<(bool, Option<String>)>> = Arc::new(Mutex::new((false, None)));
    let mut dirty = true;
    let mut last_tick = Instant::now();

    scan_mount_sd();
    let mut shortcuts = build_shortcuts(&home);

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let list_top = 128.0;
        let list_bot = h - 54.0;
        let row_h = 48.0;
        let vis_rows = (((list_bot - list_top) / row_h).floor() as usize).max(1);

        let open_selected = |entries: &mut Vec<FileEntry>,
                             cur_dir: &mut PathBuf,
                             selected: &mut usize,
                             scroll: &mut usize,
                             show_hidden: bool,
                             text_viewer: &mut Option<(String, Vec<String>, usize)>,
                             apk_modal: &mut Option<(PathBuf, String, u64, ApkKind, usize)>,
                             status_msg: &mut String| {
            let Some(item) = entries.get(*selected).cloned() else {
                return;
            };
            if item.is_dir {
                *cur_dir = item.path;
                *entries = read_dir_entries(cur_dir, show_hidden);
                *selected = 0;
                *scroll = 0;
                status_msg.clear();
            } else {
                let ext = ext_of(&item.path);
                let ps = item.path.to_string_lossy().to_string();
                if ext == "apk" {
                    let kind = inspect_apk_file(&item.path);
                    *apk_modal = Some((item.path, item.name, item.size, kind, 1));
                } else if ext == "jar" {
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--j2me", &ps]);
                    sway_cmd("workspace number 12");
                } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--gallery", &ps]);
                    sway_cmd("workspace number 7");
                } else if matches!(
                    ext.as_str(),
                    "mp4" | "mkv" | "webm" | "mov" | "avi" | "mp3" | "ogg" | "wav" | "flac"
                ) {
                    sway_launch_or_focus("mpv", "mpv", &["--fs", "--vo=wlshm", &ps]);
                } else if item.size <= 512 * 1024 {
                    if let Ok(bytes) = fs::read(&item.path) {
                        let text = String::from_utf8_lossy(&bytes);
                        let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
                        *text_viewer = Some((item.name, lines, 0));
                    } else {
                        *status_msg = "Cannot read file".into();
                    }
                } else {
                    *status_msg = format!("Binary/large file ({})", fmt_size(item.size));
                }
            }
        };

        let start_apk_install = |path: PathBuf, name: String, job: Arc<Mutex<(bool, Option<String>)>>, status_msg: &mut String| {
            {
                let mut g = job.lock().unwrap();
                if g.0 {
                    return;
                }
                g.0 = true;
                g.1 = None;
            }
            *status_msg = format!("Installing {}...", name);
            thread::spawn(move || {
                let res = install_local_apk(&path);
                let msg = match res {
                    Ok(m) => m,
                    Err(e) => e,
                };
                let mut g = job.lock().unwrap();
                g.0 = false;
                g.1 = Some(msg);
            });
        };

        // Pick up completed background .apk installation message
        {
            let mut g = apk_job.lock().unwrap();
            if let Some(done_msg) = g.1.take() {
                status_msg = done_msg;
                dirty = true;
            }
        }

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    scan_mount_sd();
                    shortcuts = build_shortcuts(&home);
                    entries = read_dir_entries(&cur_dir, show_hidden);
                    if selected >= entries.len() && !entries.is_empty() {
                        selected = entries.len() - 1;
                    }
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    if let Some((fpath, fname, _, _, btn_sel)) = apk_modal.as_mut() {
                        match act {
                            KeyAction::Back => {
                                apk_modal = None;
                            }
                            KeyAction::Left | KeyAction::Right | KeyAction::Up | KeyAction::Down => {
                                *btn_sel = if *btn_sel == 0 { 1 } else { 0 };
                            }
                            KeyAction::Enter => {
                                let do_inst = *btn_sel == 1;
                                let p = fpath.clone();
                                let n = fname.clone();
                                apk_modal = None;
                                if do_inst {
                                    start_apk_install(p, n, Arc::clone(&apk_job), &mut status_msg);
                                }
                            }
                            KeyAction::Home => {
                                apk_modal = None;
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some((fpath, devs, bsel)) = bt_modal.as_mut() {
                        match act {
                            KeyAction::Back | KeyAction::Left => {
                                bt_modal = None;
                            }
                            KeyAction::Up => {
                                *bsel = bsel.saturating_sub(1);
                            }
                            KeyAction::Down => {
                                if !devs.is_empty() && *bsel + 1 < devs.len().min(6) {
                                    *bsel += 1;
                                }
                            }
                            KeyAction::Enter => {
                                if let Some((mac, name)) = devs.get(*bsel).cloned() {
                                    let ps = fpath.to_string_lossy().to_string();
                                    bt_share_file(&mac, &ps);
                                    status_msg = format!("Sending via BT to {}...", name);
                                }
                                bt_modal = None;
                            }
                            KeyAction::Home => {
                                bt_modal = None;
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some((_, lines, vscroll)) = text_viewer.as_mut() {
                        match act {
                            KeyAction::Up => *vscroll = vscroll.saturating_sub(3),
                            KeyAction::Down => {
                                if *vscroll + 15 < lines.len() {
                                    *vscroll += 3;
                                }
                            }
                            KeyAction::Back | KeyAction::Left | KeyAction::Enter => {
                                text_viewer = None;
                            }
                            KeyAction::Home => {
                                sway_cmd("workspace number 1");
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }

                    let run_action = |act_idx: usize,
                                      cur_dir: &mut PathBuf,
                                      entries: &mut Vec<FileEntry>,
                                      selected: &mut usize,
                                      scroll: &mut usize,
                                      show_hidden: bool,
                                      clipboard: &mut Option<(PathBuf, bool)>,
                                      del_confirm: &mut Option<PathBuf>,
                                      bt_modal: &mut Option<(PathBuf, Vec<(String, String)>, usize)>,
                                      status_msg: &mut String| {
                        match act_idx {
                            0 => {
                                if let Some(parent) = cur_dir.parent() {
                                    *cur_dir = parent.to_path_buf();
                                    *entries = read_dir_entries(cur_dir, show_hidden);
                                    *selected = 0;
                                    *scroll = 0;
                                    *del_confirm = None;
                                    status_msg.clear();
                                }
                            }
                            1 => {
                                if clipboard.is_some() {
                                    *clipboard = None;
                                    *status_msg = "Clipboard cleared".into();
                                } else if let Some(item) = entries.get(*selected) {
                                    *clipboard = Some((item.path.clone(), true));
                                    *status_msg = format!("Move: {} -> go & Paste", item.name);
                                }
                            }
                            2 => {
                                if let Some((src, is_move)) = clipboard.take() {
                                    let name = src.file_name().unwrap_or_default();
                                    let mut dst = cur_dir.join(name);
                                    if dst == src {
                                        dst = cur_dir.join(format!("copy_{}", name.to_string_lossy()));
                                    }
                                    let res = if is_move {
                                        move_path_cross_fs(&src, &dst)
                                    } else {
                                        copy_path_recursive(&src, &dst)
                                    };
                                    match res {
                                        Ok(_) => {
                                            *status_msg = if is_move { "Moved!".into() } else { "Copied!".into() };
                                            *entries = read_dir_entries(cur_dir, show_hidden);
                                        }
                                        Err(e) => *status_msg = format!("Error: {}", e),
                                    }
                                } else if let Some(item) = entries.get(*selected) {
                                    *clipboard = Some((item.path.clone(), false));
                                    *status_msg = format!("Copy: {} -> go & Paste", item.name);
                                }
                            }
                            3 => {
                                if let Some(item) = entries.get(*selected) {
                                    if item.is_dir {
                                        *status_msg = "Select a file to share via BT".into();
                                    } else {
                                        let devs = list_bt_paired();
                                        *bt_modal = Some((item.path.clone(), devs, 0));
                                    }
                                }
                            }
                            _ => {
                                if let Some(item) = entries.get(*selected).cloned() {
                                    if del_confirm.as_ref() == Some(&item.path) {
                                        let res = if item.is_dir {
                                            fs::remove_dir_all(&item.path)
                                        } else {
                                            fs::remove_file(&item.path)
                                        };
                                        *del_confirm = None;
                                        match res {
                                            Ok(_) => {
                                                *status_msg = format!("Deleted {}", item.name);
                                                *entries = read_dir_entries(cur_dir, show_hidden);
                                                if *selected >= entries.len() && !entries.is_empty() {
                                                    *selected = entries.len() - 1;
                                                }
                                            }
                                            Err(_) => *status_msg = "Delete failed".into(),
                                        }
                                    } else {
                                        *del_confirm = Some(item.path.clone());
                                        *status_msg = format!("Press OK again to delete {}", item.name);
                                    }
                                }
                            }
                        }
                    };

                    match act {
                        KeyAction::Home => {
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::SoftLeft => {
                            zone = match zone {
                                FilesZone::Shortcuts(_) => FilesZone::Header(0),
                                FilesZone::Header(_) => FilesZone::List,
                                _ => FilesZone::Shortcuts(0),
                            };
                            dirty = true;
                        }
                        KeyAction::SoftRight | KeyAction::Tab => {
                            zone = match zone {
                                FilesZone::Actions(_) => FilesZone::List,
                                _ => FilesZone::Actions(2),
                            };
                            dirty = true;
                        }
                        KeyAction::Back => {
                            if zone != FilesZone::List {
                                zone = FilesZone::List;
                                del_confirm = None;
                                dirty = true;
                            } else if cur_dir != home {
                                if let Some(parent) = cur_dir.parent() {
                                    cur_dir = parent.to_path_buf();
                                    entries = read_dir_entries(&cur_dir, show_hidden);
                                    selected = 0;
                                    scroll = 0;
                                    status_msg.clear();
                                    dirty = true;
                                } else {
                                    sway_cmd("workspace number 1");
                                }
                            } else {
                                sway_cmd("workspace number 1");
                            }
                        }
                        _ => match zone {
                            FilesZone::Header(i) => match act {
                                KeyAction::Left | KeyAction::Right => {
                                    zone = FilesZone::Header(1 - i);
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = FilesZone::Shortcuts(if i == 0 { 0 } else { 5 });
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = FilesZone::Actions(if i == 0 { 0 } else { 4 });
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if i == 0 {
                                        sway_cmd("workspace number 1");
                                    } else {
                                        show_hidden = !show_hidden;
                                        entries = read_dir_entries(&cur_dir, show_hidden);
                                        selected = 0;
                                        scroll = 0;
                                        status_msg = if show_hidden { "Hidden files ON".into() } else { "Hidden files OFF".into() };
                                        dirty = true;
                                    }
                                }
                                _ => {}
                            },
                            FilesZone::Shortcuts(i) => match act {
                                KeyAction::Left => {
                                    zone = FilesZone::Shortcuts((i + 5) % 6);
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    zone = FilesZone::Shortcuts((i + 1) % 6);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    zone = FilesZone::Header(if i < 3 { 0 } else { 1 });
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    zone = if entries.is_empty() { FilesZone::Actions(2) } else { FilesZone::List };
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    if i == 4 {
                                        scan_mount_sd();
                                        shortcuts = build_shortcuts(&home);
                                    }
                                    if let Some(target) = shortcuts[i].1.clone() {
                                        if target.is_dir() {
                                            cur_dir = target;
                                            entries = read_dir_entries(&cur_dir, show_hidden);
                                            selected = 0;
                                            scroll = 0;
                                            del_confirm = None;
                                            status_msg.clear();
                                            zone = FilesZone::List;
                                        } else {
                                            status_msg = format!("{} not mounted", shortcuts[i].0);
                                        }
                                    } else {
                                        status_msg = "No microSD card inserted".into();
                                    }
                                    dirty = true;
                                }
                                _ => {}
                            },
                            FilesZone::Actions(i) => match act {
                                KeyAction::Left => {
                                    del_confirm = None;
                                    zone = FilesZone::Actions((i + 4) % 5);
                                    dirty = true;
                                }
                                KeyAction::Right => {
                                    del_confirm = None;
                                    zone = FilesZone::Actions((i + 1) % 5);
                                    dirty = true;
                                }
                                KeyAction::Up => {
                                    del_confirm = None;
                                    zone = if entries.is_empty() { FilesZone::Shortcuts(0) } else { FilesZone::List };
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    del_confirm = None;
                                    zone = FilesZone::Header(if i < 3 { 0 } else { 1 });
                                    dirty = true;
                                }
                                KeyAction::Enter => {
                                    run_action(
                                        i,
                                        &mut cur_dir,
                                        &mut entries,
                                        &mut selected,
                                        &mut scroll,
                                        show_hidden,
                                        &mut clipboard,
                                        &mut del_confirm,
                                        &mut bt_modal,
                                        &mut status_msg,
                                    );
                                    if i == 0 {
                                        zone = FilesZone::List;
                                    }
                                    dirty = true;
                                }
                                _ => {}
                            },
                            FilesZone::List => match act {
                                KeyAction::Up => {
                                    del_confirm = None;
                                    if selected > 0 {
                                        selected -= 1;
                                        if selected < scroll {
                                            scroll = selected;
                                        }
                                    } else {
                                        zone = FilesZone::Shortcuts(0);
                                    }
                                    dirty = true;
                                }
                                KeyAction::Down => {
                                    del_confirm = None;
                                    if !entries.is_empty() && selected + 1 < entries.len() {
                                        selected += 1;
                                        if selected >= scroll + vis_rows {
                                            scroll = selected + 1 - vis_rows;
                                        }
                                    } else {
                                        zone = FilesZone::Actions(2);
                                    }
                                    dirty = true;
                                }
                                KeyAction::Left | KeyAction::Backspace => {
                                    del_confirm = None;
                                    if let Some(parent) = cur_dir.parent() {
                                        cur_dir = parent.to_path_buf();
                                        entries = read_dir_entries(&cur_dir, show_hidden);
                                        selected = 0;
                                        scroll = 0;
                                        status_msg.clear();
                                        dirty = true;
                                    }
                                }
                                KeyAction::Enter | KeyAction::Right => {
                                    del_confirm = None;
                                    open_selected(
                                        &mut entries,
                                        &mut cur_dir,
                                        &mut selected,
                                        &mut scroll,
                                        show_hidden,
                                        &mut text_viewer,
                                        &mut apk_modal,
                                        &mut status_msg,
                                    );
                                    dirty = true;
                                }
                                KeyAction::Char('c') => {
                                    run_action(2, &mut cur_dir, &mut entries, &mut selected, &mut scroll, show_hidden, &mut clipboard, &mut del_confirm, &mut bt_modal, &mut status_msg);
                                    dirty = true;
                                }
                                KeyAction::Char('m') | KeyAction::Char('x') => {
                                    run_action(1, &mut cur_dir, &mut entries, &mut selected, &mut scroll, show_hidden, &mut clipboard, &mut del_confirm, &mut bt_modal, &mut status_msg);
                                    dirty = true;
                                }
                                KeyAction::Char('v') | KeyAction::Char('p') => {
                                    if clipboard.is_some() {
                                        run_action(2, &mut cur_dir, &mut entries, &mut selected, &mut scroll, show_hidden, &mut clipboard, &mut del_confirm, &mut bt_modal, &mut status_msg);
                                        dirty = true;
                                    }
                                }
                                KeyAction::Char('b') | KeyAction::Char('s') => {
                                    run_action(3, &mut cur_dir, &mut entries, &mut selected, &mut scroll, show_hidden, &mut clipboard, &mut del_confirm, &mut bt_modal, &mut status_msg);
                                    dirty = true;
                                }
                                _ => {}
                            },
                        },
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    if let Some((fpath, fname, _, _, _)) = apk_modal.clone() {
                        if y >= 316.0 && y <= 370.0 {
                            if x < w * 0.5 {
                                apk_modal = None;
                            } else {
                                apk_modal = None;
                                start_apk_install(fpath, fname, Arc::clone(&apk_job), &mut status_msg);
                            }
                        } else if x < 28.0 || x > w - 28.0 || y < 170.0 || y > 392.0 {
                            apk_modal = None;
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some((fpath, devs, _)) = bt_modal.clone() {
                        if x < 20.0 || x > w - 20.0 || y < 86.0 || y > h - 74.0 {
                            bt_modal = None;
                        } else if !devs.is_empty() && y >= 136.0 {
                            let idx = ((y - 136.0) / 54.0).floor() as usize;
                            if let Some((mac, name)) = devs.get(idx) {
                                let ps = fpath.to_string_lossy().to_string();
                                bt_share_file(mac, &ps);
                                status_msg = format!("Sending via BT to {}...", name);
                                bt_modal = None;
                            }
                        }
                        dirty = true;
                        continue;
                    }
                    if let Some((_, lines, vscroll)) = text_viewer.as_mut() {
                        if y < 54.0 && x < 96.0 {
                            text_viewer = None;
                        } else if y < h * 0.5 {
                            *vscroll = vscroll.saturating_sub(10);
                        } else if *vscroll + 15 < lines.len() {
                            *vscroll += 10;
                        }
                        dirty = true;
                        continue;
                    }

                    if y < 52.0 {
                        if x < 88.0 {
                            sway_cmd("workspace number 1");
                        } else if x >= w - 92.0 {
                            show_hidden = !show_hidden;
                            entries = read_dir_entries(&cur_dir, show_hidden);
                            selected = 0;
                            scroll = 0;
                            status_msg = if show_hidden { "Hidden files ON".into() } else { "Hidden files OFF".into() };
                            dirty = true;
                        } else if let Some(parent) = cur_dir.parent() {
                            cur_dir = parent.to_path_buf();
                            entries = read_dir_entries(&cur_dir, show_hidden);
                            selected = 0;
                            scroll = 0;
                            dirty = true;
                        }
                    } else if y >= 54.0 && y < 92.0 {
                        // Shortcut pills (6: Home | Pics | DLs | Data | SD | /)
                        let pw = (w - 20.0) / 6.0;
                        let idx = (((x - 10.0) / pw).floor() as i32).clamp(0, 5) as usize;
                        if idx == 4 {
                            scan_mount_sd();
                            shortcuts = build_shortcuts(&home);
                        }
                        if let Some(target) = shortcuts[idx].1.clone() {
                            if target.is_dir() {
                                cur_dir = target;
                                entries = read_dir_entries(&cur_dir, show_hidden);
                                selected = 0;
                                scroll = 0;
                                del_confirm = None;
                                status_msg.clear();
                            } else {
                                status_msg = format!("{} not mounted", shortcuts[idx].0);
                            }
                        } else {
                            status_msg = "No microSD card inserted".into();
                        }
                        dirty = true;
                    } else if y >= list_top && y < list_bot {
                        let row = ((y - list_top) / row_h) as usize;
                        let idx = scroll + row;
                        if idx < entries.len() {
                            if idx == selected {
                                open_selected(
                                    &mut entries,
                                    &mut cur_dir,
                                    &mut selected,
                                    &mut scroll,
                                    show_hidden,
                                    &mut text_viewer,
                                    &mut apk_modal,
                                    &mut status_msg,
                                );
                            } else {
                                selected = idx;
                                del_confirm = None;
                            }
                            dirty = true;
                        }
                    } else if y >= list_bot {
                        // Bottom actions toolbar: Up | +Dir | Copy/Paste | BT | Del
                        let bw = w / 5.0;
                        if x < bw {
                            if let Some(parent) = cur_dir.parent() {
                                cur_dir = parent.to_path_buf();
                                entries = read_dir_entries(&cur_dir, show_hidden);
                                selected = 0;
                                scroll = 0;
                                status_msg.clear();
                            }
                        } else if x < bw * 2.0 {
                            // Move (Cut) or Cancel active clipboard
                            if clipboard.is_some() {
                                clipboard = None;
                                status_msg = "Clipboard cleared".into();
                            } else if let Some(item) = entries.get(selected) {
                                clipboard = Some((item.path.clone(), true));
                                status_msg = format!("Move: {} -> go & Paste", item.name);
                            }
                        } else if x < bw * 3.0 {
                            if let Some((src, is_move)) = clipboard.take() {
                                let name = src.file_name().unwrap_or_default();
                                let mut dst = cur_dir.join(name);
                                if dst == src {
                                    dst = cur_dir.join(format!("copy_{}", name.to_string_lossy()));
                                }
                                let res = if is_move {
                                    move_path_cross_fs(&src, &dst)
                                } else {
                                    copy_path_recursive(&src, &dst)
                                };
                                match res {
                                    Ok(_) => {
                                        status_msg = if is_move { "Moved!".into() } else { "Copied!".into() };
                                        entries = read_dir_entries(&cur_dir, show_hidden);
                                    }
                                    Err(e) => status_msg = format!("Error: {}", e),
                                }
                            } else if let Some(item) = entries.get(selected) {
                                clipboard = Some((item.path.clone(), false));
                                status_msg = format!("Copy: {} -> go & Paste", item.name);
                            }
                        } else if x < bw * 4.0 {
                            if let Some(item) = entries.get(selected) {
                                if item.is_dir {
                                    status_msg = "Select a file to share via BT".into();
                                } else {
                                    let devs = list_bt_paired();
                                    bt_modal = Some((item.path.clone(), devs, 0));
                                }
                            }
                        } else if let Some(item) = entries.get(selected).cloned() {
                            if del_confirm.as_ref() == Some(&item.path) {
                                let res = if item.is_dir {
                                    fs::remove_dir_all(&item.path)
                                } else {
                                    fs::remove_file(&item.path)
                                };
                                del_confirm = None;
                                match res {
                                    Ok(_) => {
                                        status_msg = format!("Deleted {}", item.name);
                                        entries = read_dir_entries(&cur_dir, show_hidden);
                                        if selected >= entries.len() && !entries.is_empty() {
                                            selected = entries.len() - 1;
                                        }
                                    }
                                    Err(_) => status_msg = "Delete failed".into(),
                                }
                            } else {
                                del_confirm = Some(item.path.clone());
                                status_msg = format!("Tap Del again: {}", item.name);
                            }
                        }
                        dirty = true;
                    }
                }
                _ => {}
            }
        }

        if let Some(cmd) = take_app_ipc("files") {
            if cmd == "back" {
                if apk_modal.is_some() {
                    apk_modal = None;
                } else if bt_modal.is_some() {
                    bt_modal = None;
                } else if text_viewer.is_some() {
                    text_viewer = None;
                } else if cur_dir != home {
                    if let Some(parent) = cur_dir.parent() {
                        cur_dir = parent.to_path_buf();
                        entries = read_dir_entries(&cur_dir, show_hidden);
                        selected = 0;
                        scroll = 0;
                        status_msg.clear();
                    } else {
                        sway_cmd("workspace number 1");
                    }
                } else {
                    sway_cmd("workspace number 1");
                }
                dirty = true;
            }
        }

        if last_tick.elapsed() >= Duration::from_secs(2) {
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
            if let Some((name, lines, vscroll)) = &text_viewer {
                draw_text_viewer(&mut canvas, &mut fonts, &th, name, lines, *vscroll);
            } else {
                draw_files(
                    &mut canvas,
                    &mut fonts,
                    &th,
                    &cur_dir,
                    &entries,
                    selected,
                    scroll,
                    vis_rows,
                    zone,
                    show_hidden,
                    clipboard.as_ref().map(|(_, m)| *m),
                    del_confirm.is_some(),
                    &status_msg,
                    &shortcuts,
                );
            }
            if let Some((_, devs, bsel)) = &bt_modal {
                draw_bt_picker(&mut canvas, &mut fonts, &th, devs, *bsel);
            }
            if let Some((_, fname, fsize, kind, btn_sel)) = &apk_modal {
                draw_apk_modal(&mut canvas, &mut fonts, &th, fname, *fsize, *kind, *btn_sel);
            }
            win.present(&canvas);
            dirty = false;
        }
    }
}

fn draw_text_viewer(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    name: &str,
    lines: &[String],
    scroll: usize,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 47.0, 31.0, 13.5, true, th.text);
    c.draw_text(fonts, name, 94.0, 31.0, 15.0, true, th.accent);

    let line_h = 20.0;
    let vis = (((h - 68.0) / line_h).floor() as usize).max(1);
    for r in 0..vis {
        let idx = scroll + r;
        if idx >= lines.len() {
            break;
        }
        let s = &lines[idx];
        let trimmed = if s.len() > 54 { &s[..54] } else { s.as_str() };
        c.draw_text(fonts, trimmed, 10.0, 72.0 + (r as f32) * line_h, 13.0, false, th.text);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_files(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    cur_dir: &Path,
    entries: &[FileEntry],
    selected: usize,
    scroll: usize,
    vis_rows: usize,
    zone: FilesZone,
    show_hidden: bool,
    clip_mode: Option<bool>,
    del_confirm: bool,
    status_msg: &str,
    shortcuts: &[(&str, Option<PathBuf>); 6],
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    let hdr_home_foc = zone == FilesZone::Header(0);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(
        10.0,
        9.0,
        74.0,
        34.0,
        th.radius_sm,
        if hdr_home_foc { 2.5 } else { th.border_w },
        if hdr_home_foc { th.accent } else { th.border },
    );
    c.draw_text_centered(fonts, "< Home", 47.0, 31.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Files", w * 0.5, 32.0, 17.5, true, th.text);

    let hdr_hid_foc = zone == FilesZone::Header(1);
    c.fill_rrect(
        w - 86.0,
        9.0,
        76.0,
        34.0,
        th.radius_sm,
        if show_hidden { th.accent } else { th.surface_hi },
    );
    if hdr_hid_foc {
        c.stroke_rrect(w - 86.0, 9.0, 76.0, 34.0, th.radius_sm, 2.5, if show_hidden { th.text } else { th.accent });
    }
    c.draw_text_centered(
        fonts,
        ".Hidden",
        w - 48.0,
        31.0,
        12.0,
        true,
        if show_hidden { th.accent_fg } else { th.muted },
    );

    // Shortcut pills (y: 56..90)
    let pw = (w - 20.0) / 6.0;
    for (i, (lbl, target)) in shortcuts.iter().enumerate() {
        let bx = 10.0 + (i as f32) * pw + 2.0;
        let present = target.as_ref().map(|p| p.is_dir()).unwrap_or(false);
        let active = target.as_deref() == Some(cur_dir);
        let foc = zone == FilesZone::Shortcuts(i);
        c.fill_rrect(bx, 56.0, pw - 4.0, 32.0, th.radius_sm, if active { th.accent } else if foc { th.surface_hi } else { th.surface });
        c.stroke_rrect(
            bx,
            56.0,
            pw - 4.0,
            32.0,
            th.radius_sm,
            if foc { 2.5 } else { 1.0 },
            if foc {
                if active { th.text } else { th.accent }
            } else if i == 4 && present && !active {
                th.ok
            } else {
                th.border
            },
        );
        c.draw_text_centered(
            fonts,
            lbl,
            bx + (pw - 4.0) * 0.5,
            77.0,
            12.0,
            true,
            if active {
                th.accent_fg
            } else if i == 4 && !present {
                th.muted
            } else if i == 4 && present {
                th.ok
            } else {
                th.text
            },
        );
    }

    // Current path + Disk bar (y: 94..124)
    let path_s = cur_dir.to_string_lossy();
    let short_path = if path_s.len() > 30 {
        format!("...{}", &path_s[path_s.len() - 28..])
    } else {
        path_s.to_string()
    };
    c.draw_text(fonts, &short_path, 12.0, 111.0, 12.5, true, th.accent);

    if let Some((used, total)) = disk_usage_gb(cur_dir) {
        let ds = format!("{:.1}/{:.1} GB", used, total);
        c.draw_text_right(fonts, &ds, w - 12.0, 111.0, 11.5, false, th.muted);
        let pct = (used / total).clamp(0.0, 1.0) as f32;
        c.fill_rrect(12.0, 117.0, w - 24.0, 5.0, 2.5, th.surface_hi);
        c.fill_rrect(12.0, 117.0, (w - 24.0) * pct, 5.0, 2.5, th.accent);
    }

    // Directory list
    let list_top = 128.0;
    let row_h = 48.0;
    if entries.is_empty() {
        c.draw_text_centered(fonts, "(Empty folder)", w * 0.5, 240.0, 15.0, false, th.muted);
    } else {
        for r in 0..vis_rows {
            let idx = scroll + r;
            if idx >= entries.len() {
                break;
            }
            let e = &entries[idx];
            let ry = list_top + (r as f32) * row_h;
            let is_sel = idx == selected;
            let list_foc = zone == FilesZone::List;
            c.fill_rrect(10.0, ry + 2.0, w - 20.0, row_h - 4.0, th.radius_sm, if is_sel { th.surface_hi } else { th.surface });
            c.stroke_rrect(
                10.0,
                ry + 2.0,
                w - 20.0,
                row_h - 4.0,
                th.radius_sm,
                if is_sel && list_foc { 2.5 } else if is_sel { 1.5 } else { 1.0 },
                if is_sel && list_foc { th.accent } else if is_sel { th.info } else { th.border },
            );

            // Badge
            let (badge, bcol) = if e.is_dir {
                ("DIR", th.accent)
            } else {
                let ext = ext_of(&e.path);
                if ext == "apk" {
                    ("APK", th.ok)
                } else if ext == "jar" {
                    ("JAR", th.accent)
                } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                    ("IMG", th.ok)
                } else if matches!(ext.as_str(), "mp4" | "mkv" | "webm") {
                    ("VID", th.info)
                } else {
                    ("TXT", th.muted)
                }
            };
            c.fill_rrect(18.0, ry + 11.0, 38.0, 26.0, 5.0, th.bg);
            c.draw_text_centered(fonts, badge, 37.0, ry + 28.0, 10.5, true, bcol);

            let dname = if e.name.len() > 26 {
                format!("{}...", &e.name[..24])
            } else {
                e.name.clone()
            };
            c.draw_text(fonts, &dname, 64.0, ry + 29.0, 14.5, e.is_dir, th.text);

            let right = if e.is_dir { ">".into() } else { fmt_size(e.size) };
            c.draw_text_right(fonts, &right, w - 20.0, ry + 29.0, 12.0, false, th.muted);
        }
    }

    // Bottom action bar (5 buttons: Up .. | Move/Cancel | Copy/Paste | BT | Del)
    let has_clip = clip_mode.is_some();
    let is_move = clip_mode == Some(true);
    c.fill_rect(0.0, h - 54.0, w, 54.0, th.bar_bg);
    c.fill_rect(0.0, h - 54.0, w, th.border_w, th.border);
    let bw = (w - 16.0) / 5.0;
    let actions = [
        ("Up ..", th.surface_hi, th.text),
        (
            if has_clip { "Cancel" } else { "Move" },
            th.surface_hi,
            if has_clip { th.muted } else { th.accent },
        ),
        (
            if is_move {
                "MoveHere"
            } else if has_clip {
                "Paste"
            } else {
                "Copy"
            },
            if has_clip { th.accent } else { th.surface_hi },
            if has_clip { th.accent_fg } else { th.text },
        ),
        ("BT", th.surface_hi, th.info),
        (
            if del_confirm { "SURE?" } else { "Del" },
            if del_confirm { th.danger } else { th.surface_hi },
            if del_confirm { Rgba(255, 255, 255, 255) } else { th.danger },
        ),
    ];
    for (i, (lbl, bg, fg)) in actions.iter().enumerate() {
        let bx = 8.0 + (i as f32) * bw + 3.0;
        let foc = zone == FilesZone::Actions(i);
        c.fill_rrect(bx, h - 46.0, bw - 6.0, 38.0, th.radius_sm, *bg);
        c.stroke_rrect(
            bx,
            h - 46.0,
            bw - 6.0,
            38.0,
            th.radius_sm,
            if foc { 2.5 } else { 1.0 },
            if foc { th.accent } else { th.border },
        );
        c.draw_text_centered(fonts, lbl, bx + (bw - 6.0) * 0.5, h - 22.0, 12.5, true, *fg);
    }

    if !status_msg.is_empty() {
        c.fill_rrect(16.0, h - 86.0, w - 32.0, 26.0, 6.0, th.surface_hi);
        let msg = if status_msg.len() > 46 {
            format!("{}...", &status_msg[..44])
        } else {
            status_msg.to_string()
        };
        c.draw_text_centered(fonts, &msg, w * 0.5, h - 69.0, 12.0, true, th.accent);
    }
}

fn draw_apk_modal(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    fname: &str,
    size: u64,
    kind: ApkKind,
    btn_sel: usize,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.fill_rect(0.0, 0.0, w, h, Rgba(0, 0, 0, 180));
    c.fill_rrect(28.0, 170.0, w - 56.0, 220.0, th.radius, th.surface);
    c.stroke_rrect(28.0, 170.0, w - 56.0, 220.0, th.radius, 2.0, th.accent);

    c.draw_text_centered(fonts, "Install Package (.apk)?", w * 0.5, 206.0, 17.5, true, th.accent);
    let short = if fname.len() > 30 {
        format!("{}...", &fname[..28])
    } else {
        fname.to_string()
    };
    c.draw_text_centered(fonts, &short, w * 0.5, 240.0, 14.5, true, th.text);
    let (kstr, kcol) = match kind {
        ApkKind::Alpine => ("Alpine Linux package (--allow-untrusted)", th.ok),
        ApkKind::Android => ("Android APK (needs Waydroid, not Alpine)", th.danger),
        ApkKind::Unknown => ("Local .apk package", th.muted),
    };
    c.draw_text_centered(fonts, kstr, w * 0.5, 268.0, 12.0, true, kcol);
    c.draw_text_centered(fonts, &format!("Size: {}", fmt_size(size)), w * 0.5, 294.0, 12.0, false, th.muted);

    let bw = (w - 92.0) * 0.5;
    let c_sel = btn_sel == 0;
    let i_sel = btn_sel == 1;

    c.fill_rrect(40.0, 320.0, bw, 46.0, th.radius_sm, if c_sel { th.surface_hi } else { th.bg });
    c.stroke_rrect(40.0, 320.0, bw, 46.0, th.radius_sm, if c_sel { 2.5 } else { 1.0 }, if c_sel { th.accent } else { th.border });
    c.draw_text_centered(fonts, "Cancel", 40.0 + bw * 0.5, 349.0, 14.5, true, th.text);

    c.fill_rrect(52.0 + bw, 320.0, bw, 46.0, th.radius_sm, if i_sel { th.ok } else { th.surface_hi });
    c.stroke_rrect(52.0 + bw, 320.0, bw, 46.0, th.radius_sm, if i_sel { 2.5 } else { 1.0 }, if i_sel { th.accent } else { th.border });
    c.draw_text_centered(
        fonts,
        "Install",
        52.0 + bw + bw * 0.5,
        349.0,
        14.5,
        true,
        if i_sel { Rgba(12, 16, 22, 255) } else { th.ok },
    );
}
