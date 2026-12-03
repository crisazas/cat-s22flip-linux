use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::lock::{LockMode, LockUiState};
use crate::sway::{
    is_sway, sway_cmd, sway_focus_window, sway_kill_all_apps, sway_kill_window_pid,
    sway_launch_or_focus, sway_list_apps, SwayWindow,
};
use crate::sys::{
    append_call_history, apply_rotation, apply_sound_profile, bt_connect, bt_scan_start,
    bt_toggle, call_answer, call_send_dtmf, call_start_record, call_stop_record,
    call_toggle_mic_mute, clear_call_history, close_all_apps, delete_call_history_entry,
    detect_timezone_geoip, get_cellular_status, get_ntp_auto, get_timezone, haptic_if, hide_osk,
    is_shell_window_alive, kill_pid, launch_detached, list_running_apps, load_call_history,
    local_time_date_fmt, local_ymd_hm, modem_dial, modem_hangup, poll_fast, power_action,
    read_pid, read_prox_and_light, run_cellular_helper, send_shell_ipc, set_audio_port,
    set_brightness, set_call_ear_blank, set_input_mode_req, set_manual_datetime, set_ntp_auto,
    set_perf_mode, set_timezone,
    set_volume, spawn_auto_rotate_watcher, spawn_background_poller, sync_ntp_now, take_shell_ipc,
    toggle_kbd_bl, toggle_mobile_data, toggle_osk, toggle_torch, toggle_usb_share, ui_sound_if,
    usb_share_active, voice_audio_sync, wifi_connect, wifi_scan, wifi_toggle, write_pid,
    ActiveCall, CallLogEntry, CellStatus, SysState, TIMEZONES,
};
use crate::theme::{CoverStyle, Prefs, Theme, ThemeId};
use crate::ui_notifs::{
    load_notifications, notif_clear_all, notif_is_paused, notif_toggle_dnd, NotifItem,
};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Quick,
    Phone,
    System,
    Tasks,
}

impl Tab {
    fn nav_index(self) -> Option<usize> {
        match self {
            Tab::Home => Some(0),
            Tab::Quick => Some(1),
            Tab::Phone => Some(2),
            Tab::System => Some(3),
            Tab::Tasks => None,
        }
    }

    fn next_main(self) -> Tab {
        match self {
            Tab::Home => Tab::Quick,
            Tab::Quick => Tab::Phone,
            Tab::Phone => Tab::System,
            Tab::System => Tab::Home,
            Tab::Tasks => Tab::Home,
        }
    }

    fn prev_main(self) -> Tab {
        match self {
            Tab::Home => Tab::System,
            Tab::Quick => Tab::Home,
            Tab::Phone => Tab::Quick,
            Tab::System => Tab::Phone,
            Tab::Tasks => Tab::Home,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum QuickSub {
    Main,
    SettingsHub,
    WifiList,
    WifiPass(String),
    BtList,
    Themes,
    Customize,
    HomeEdit,
    CoverPrefs,
    TimeRegion,
    Cellular,
    Security,
}

const APN_PRESETS: [&str; 5] = [
    "internet.itelcel.com",
    "web.iusacellgsm.mx",
    "internet.movistar.mx",
    "fast.t-mobile.com",
    "internet",
];

#[derive(Clone)]
struct CellUiState {
    cs: CellStatus,
    apn_idx: usize,
    pin_buf: String,
    editing_pin: bool,
    msg: String,
}

impl CellUiState {
    fn refresh() -> Self {
        let cs = get_cellular_status();
        let apn_idx = APN_PRESETS.iter().position(|&a| a == cs.apn).unwrap_or(0);
        Self {
            cs,
            apn_idx,
            pin_buf: String::new(),
            editing_pin: false,
            msg: String::new(),
        }
    }
}

fn toggle_auto_rotate(prefs: &mut Prefs) {
    prefs.auto_rotate = !prefs.auto_rotate;
    prefs.save();
}

fn cycle_manual_rotation(prefs: &mut Prefs) {
    prefs.auto_rotate = false;
    prefs.rotation = (prefs.rotation + 1) % 4;
    prefs.save();
    apply_rotation(prefs.rotation);
}

#[derive(Clone)]
struct TimeUiState {
    tz: String,
    auto_ntp: bool,
    tz_scroll: usize,
    y: i32,
    mo: u32,
    d: u32,
    h: u32,
    mi: u32,
    status: String,
}

impl TimeUiState {
    fn refresh() -> Self {
        let tz = get_timezone();
        let auto_ntp = get_ntp_auto();
        let (y, mo, d, h, mi) = local_ymd_hm();
        let idx = TIMEZONES.iter().position(|&z| z == tz).unwrap_or(0);
        let tz_scroll = idx.saturating_sub(2).min(TIMEZONES.len().saturating_sub(6));
        Self {
            tz,
            auto_ntp,
            tz_scroll,
            y,
            mo,
            d,
            h,
            mi,
            status: String::new(),
        }
    }
}

fn fetch_tasks() -> Vec<SwayWindow> {
    if is_sway() {
        sway_list_apps()
    } else {
        list_running_apps()
            .into_iter()
            .map(|a| SwayWindow {
                con_id: 0,
                pid: a.pid,
                app_id: a.bin.to_string(),
                title: a.name,
                icon: a.icon,
                workspace: 2,
                focused: false,
                rss_mb: a.rss_mb,
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    fn lerp(self, dst: RectF, t: f32) -> RectF {
        RectF {
            x: self.x + (dst.x - self.x) * t,
            y: self.y + (dst.y - self.y) * t,
            w: self.w + (dst.w - self.w) * t,
            h: self.h + (dst.h - self.h) * t,
        }
    }

    fn dist(self, other: RectF) -> f32 {
        (self.x - other.x).abs()
            + (self.y - other.y).abs()
            + (self.w - other.w).abs()
            + (self.h - other.h).abs()
    }
}

const HOME_FOC_FLASH: usize = 100;
const HOME_FOC_ALERTS: usize = 101;

#[derive(Clone, Debug, PartialEq, Eq)]
struct HomeApp {
    id: String,
    name: String,
    exec: String,
    icon: String,
    tone: u8, // 0=accent, 1=ok, 2=info, 3=purple, 4=text
    hidden: bool,
    builtin: bool,
}

fn home_apps_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/home_apps.tsv", home)
}

fn default_home_apps() -> Vec<HomeApp> {
    let defs: &[(&str, &str, &str, &str, u8)] = &[
        ("camera", "Camera", "shell:--camera", "camera", 0),
        ("phone", "Phone", "tab:phone", "phone", 1),
        ("messages", "Messages", "shell:--messages", "messages", 2),
        ("maps", "Maps", "shell:--maps", "maps", 1),
        ("browser", "Browser", "bin:falkon|/usr/local/bin/cat-s22flip-browser", "browser", 2),
        ("youtube", "YouTube", "bin:yt_ui|/usr/local/bin/cat-s22flip-ytc", "youtube", 0),
        ("files", "Files", "shell:--files", "files", 0),
        ("gallery", "Gallery", "shell:--gallery", "gallery", 3),
        ("clock", "Clock", "shell:--clock", "clock", 2),
        ("contacts", "Contacts", "shell:--contacts", "contacts", 1),
        ("notes", "Notes", "shell:--notes", "notes", 0),
        ("settings", "Settings", "tab:settings", "settings", 2),
        ("recorder", "Recorder", "shell:--recorder", "recorder", 3),
        ("sensors", "Sensors", "shell:--sensors", "sensors", 2),
        ("calc", "Calc", "shell:--calc", "calc", 4),
        ("retroarch", "RetroArch", "bin:retroarch|/usr/local/bin/cat-s22flip-retroarch", "retroarch", 1),
        ("games", "Games", "shell:--games", "games", 3),
        ("j2me", "FreeJ2ME", "shell:--j2me", "j2me", 3),
        ("terminal", "Terminal", "shell:--terminal", "terminal", 4),
        ("apps", "Apps", "shell:--apps", "apps", 1),
    ];
    defs.iter()
        .map(|(id, name, exec, icon, tone)| HomeApp {
            id: (*id).to_string(),
            name: (*name).to_string(),
            exec: (*exec).to_string(),
            icon: (*icon).to_string(),
            tone: *tone,
            hidden: false,
            builtin: true,
        })
        .collect()
}

fn infer_app_icon_and_tone(name: &str, exec: &str, desktop_icon: &str) -> (&'static str, u8) {
    let hay = format!("{} {} {}", name, exec, desktop_icon).to_ascii_lowercase();
    if hay.contains("camera") || hay.contains("cam") {
        ("camera", 0)
    } else if hay.contains("phone") || hay.contains("dial") || hay.contains("call") {
        ("phone", 1)
    } else if hay.contains("message") || hay.contains("sms") || hay.contains("chat") {
        ("messages", 2)
    } else if hay.contains("map") || hay.contains("gps") || hay.contains("nav") {
        ("maps", 1)
    } else if hay.contains("youtube") || hay.contains("video") || hay.contains("mpv") || hay.contains("ytc") {
        ("youtube", 0)
    } else if hay.contains("browser") || hay.contains("falkon") || hay.contains("badwolf") || hay.contains("web") || hay.contains("firefox") {
        ("browser", 2)
    } else if hay.contains("file") || hay.contains("folder") || hay.contains("ranger") || hay.contains("mc") {
        ("files", 0)
    } else if hay.contains("gallery") || hay.contains("photo") || hay.contains("image") {
        ("gallery", 3)
    } else if hay.contains("clock") || hay.contains("alarm") || hay.contains("timer") {
        ("clock", 2)
    } else if hay.contains("contact") || hay.contains("address") {
        ("contacts", 1)
    } else if hay.contains("note") || hay.contains("edit") || hay.contains("nano") || hay.contains("vim") {
        ("notes", 0)
    } else if hay.contains("record") || hay.contains("mic") || hay.contains("voice") {
        ("recorder", 3)
    } else if hay.contains("sensor") || hay.contains("level") || hay.contains("compass") {
        ("sensors", 2)
    } else if hay.contains("calc") || hay.contains("math") {
        ("calc", 4)
    } else if hay.contains("retro") || hay.contains("game") || hay.contains("mgba") || hay.contains("emu") {
        ("retroarch", 1)
    } else if hay.contains("j2me") || hay.contains("java") {
        ("j2me", 3)
    } else if hay.contains("term") || hay.contains("foot") || hay.contains("console") || hay.contains("htop") || hay.contains("btop") {
        ("terminal", 4)
    } else if hay.contains("music") || hay.contains("audio") || hay.contains("cmus") || hay.contains("sound") {
        ("music", 3)
    } else if hay.contains("notif") || hay.contains("alert") {
        ("bell", 0)
    } else if hay.contains("setting") || hay.contains("config") || hay.contains("theme") {
        ("settings", 2)
    } else if hay.contains("app") || hay.contains("store") {
        ("apps", 1)
    } else {
        ("app", 2)
    }
}

fn home_removed_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/home_removed.txt", home)
}

fn load_removed_ids() -> Vec<String> {
    std::fs::read_to_string(home_removed_path())
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

fn mark_app_removed(id: &str) {
    let mut ids = load_removed_ids();
    if !ids.iter().any(|x| x == id) {
        ids.push(id.to_string());
        let p = home_removed_path();
        if let Some(dir) = std::path::Path::new(&p).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, ids.join("\n") + "\n");
    }
}

fn merge_installed_apps_into_home(apps: &mut Vec<HomeApp>, removed: &[String]) {
    let defaults = default_home_apps();
    for d in defaults {
        if !apps.iter().any(|a| a.id == d.id) && !removed.iter().any(|r| r == &d.id) {
            apps.push(d);
        }
    }
    // Automatically surface all newly installed desktop apps on Home by default unless user removed/hid them
    for sa in scan_system_apps_for_home() {
        if removed.iter().any(|r| r == &sa.id) {
            continue;
        }
        let dup = apps.iter().any(|a| {
            a.id == sa.id
                || a.exec == sa.exec
                || a.name.eq_ignore_ascii_case(&sa.name)
                || sa.id.starts_with("cat-s22flip-")
                || sa.id.starts_with("sys:cat-s22flip-")
        });
        if !dup {
            apps.push(sa);
        }
    }
}

fn load_home_apps() -> Vec<HomeApp> {
    let defaults = default_home_apps();
    let removed = load_removed_ids();
    let Ok(raw) = std::fs::read_to_string(home_apps_path()) else {
        let mut out = defaults;
        merge_installed_apps_into_home(&mut out, &removed);
        return out;
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = t.split('\t').collect();
        if cols.len() < 6 {
            continue;
        }
        let id = cols[0].trim().to_string();
        let name = cols[1].trim().to_string();
        let exec = cols[2].trim().to_string();
        let icon = cols[3].trim().to_string();
        let tone = cols[4].trim().parse::<u8>().unwrap_or(0) % 5;
        let hidden = cols[5].trim() == "1";
        let builtin = cols.get(6).map(|v| v.trim() == "1").unwrap_or_else(|| {
            defaults.iter().any(|d| d.id == id)
        });
        if !id.is_empty() && !name.is_empty() && !exec.is_empty() {
            out.push(HomeApp {
                id,
                name,
                exec,
                icon,
                tone,
                hidden,
                builtin,
            });
        }
    }
    if out.is_empty() {
        out = defaults;
    }
    merge_installed_apps_into_home(&mut out, &removed);
    out
}

fn save_home_apps(apps: &[HomeApp]) {
    let path = home_apps_path();
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut buf = String::new();
    for a in apps {
        let clean_name = a.name.replace('\t', " ").replace('\n', " ");
        let clean_exec = a.exec.replace('\t', " ").replace('\n', " ");
        buf.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            a.id,
            clean_name,
            clean_exec,
            a.icon,
            a.tone % 5,
            if a.hidden { 1 } else { 0 },
            if a.builtin { 1 } else { 0 },
        ));
    }
    let _ = std::fs::write(path, buf);
}

fn scan_system_apps_for_home() -> Vec<HomeApp> {
    let mut out = Vec::new();
    let dirs = ["/usr/share/applications", "/usr/local/share/applications"];
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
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
            if fname.starts_with("cat-s22flip-")
                || fname == "chromium.desktop"
                || fname == "org.kde.falkon.desktop"
                || fname == "com.libretro.retroarch.desktop"
                || fname == "foot-server.desktop"
                || fname == "footclient.desktop"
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
            let Ok(txt) = std::fs::read_to_string(&p) else {
                continue;
            };
            let mut in_entry = false;
            let mut name = String::new();
            let mut exec = String::new();
            let mut d_icon = String::new();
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
                } else if let Some(v) = l.strip_prefix("Icon=") {
                    d_icon = v.to_string();
                } else if l == "NoDisplay=true" || l == "Hidden=true" {
                    no_display = true;
                }
            }
            if !no_display && !name.is_empty() && !exec.is_empty() {
                let clean: Vec<&str> = exec
                    .split_whitespace()
                    .filter(|tok| !tok.starts_with('%'))
                    .collect();
                if clean.is_empty() {
                    continue;
                }
                let exec_clean = clean.join(" ");
                let (icon, tone) = infer_app_icon_and_tone(&name, &exec_clean, &d_icon);
                let id = format!(
                    "sys:{}",
                    fname.strip_suffix(".desktop").unwrap_or(&fname)
                );
                let norm_exec = if exec_clean.contains("cat-s22flip-shell") {
                    if let Some(flag) = clean.iter().find(|t| t.starts_with("--")) {
                        format!("shell:{}", flag)
                    } else {
                        format!("cmd:{}", exec_clean)
                    }
                } else {
                    format!("cmd:{}", exec_clean)
                };
                out.push(HomeApp {
                    id,
                    name,
                    exec: norm_exec,
                    icon: icon.to_string(),
                    tone,
                    hidden: false,
                    builtin: false,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

struct HomeEditUi {
    add_mode: bool,
    scroll: usize,
    row_focus: usize,
    col_focus: usize, // 0=Show/Hide, 1=Up, 2=Dn, 3=Del
    sys_apps: Vec<HomeApp>,
    msg: String,
    return_to_home: bool,
}

impl Default for HomeEditUi {
    fn default() -> Self {
        Self {
            add_mode: false,
            scroll: 0,
            row_focus: 0,
            col_focus: 0,
            sys_apps: Vec::new(),
            msg: String::new(),
            return_to_home: false,
        }
    }
}

impl HomeEditUi {
    fn open(&mut self, from_home: bool) {
        self.add_mode = false;
        self.scroll = 0;
        self.row_focus = 0;
        self.col_focus = 0;
        self.sys_apps = scan_system_apps_for_home();
        self.msg.clear();
        self.return_to_home = from_home;
    }
}

const DIAL_KEYS: [&str; 15] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#", "DEL", "CALL", "END",
];

struct UiAnim {
    nav_x: f32,
    slide_x: f32,
    slide_y: f32,
    vel_x: f32,
    vel_y: f32,
    style: u8, // 0=Smooth, 1=Snappy, 2=Spring, 3=Gentle, 4=Minimal, 5=Off
    focus_rect: Option<RectF>,
    tap_flash: Option<(RectF, f32)>,
    matrix_phase: f32,
}

impl UiAnim {
    fn new(tab: Tab, w: f32) -> Self {
        let tw = w / 4.0;
        let idx = tab.nav_index().unwrap_or(0) as f32;
        Self {
            nav_x: idx * tw,
            slide_x: 0.0,
            slide_y: 0.0,
            vel_x: 0.0,
            vel_y: 0.0,
            style: 0,
            focus_rect: None,
            tap_flash: None,
            matrix_phase: 0.0,
        }
    }

    fn trigger_slide(&mut self, dir: f32, enabled: bool) {
        self.slide_y = 0.0;
        self.vel_y = 0.0;
        self.vel_x = 0.0;
        if enabled && self.style != 5 {
            let dist = match self.style % 6 {
                1 => 54.0,  // Snappy
                2 => 82.0,  // Spring
                3 => 96.0,  // Gentle
                4 => 24.0,  // Minimal
                _ => 64.0,  // Smooth
            };
            self.slide_x = dir * dist;
        } else {
            self.slide_x = 0.0;
        }
    }

    fn trigger_pull_down(&mut self, enabled: bool) {
        self.slide_x = 0.0;
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        if enabled && self.style != 5 {
            let dist = match self.style % 6 {
                1 => -185.0, // Snappy
                2 => -260.0, // Spring
                3 => -310.0, // Gentle
                4 => -95.0,  // Minimal
                _ => -230.0, // Smooth
            };
            self.slide_y = dist;
        } else {
            self.slide_y = 0.0;
        }
    }

    fn trigger_slide_v(&mut self, dir: f32, enabled: bool) {
        self.slide_x = 0.0;
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        if enabled && self.style != 5 {
            let dist = match self.style % 6 {
                1 => 44.0,
                2 => 68.0,
                3 => 76.0,
                4 => 20.0,
                _ => 56.0,
            };
            self.slide_y = dir * dist;
        } else {
            self.slide_y = 0.0;
        }
    }

    fn trigger_flash(&mut self, r: RectF, enabled: bool) {
        if enabled && self.style != 5 {
            self.tap_flash = Some((r, 1.0));
        }
    }

    fn step(&mut self, tab: Tab, target_focus: Option<RectF>, w: f32, enabled: bool, style: u8) -> bool {
        self.style = style % 6;
        let mut active = false;
        let tw = w / 4.0;
        let target_nav = tab.nav_index().unwrap_or(0) as f32 * tw;

        if !enabled || self.style == 5 {
            self.nav_x = target_nav;
            self.slide_x = 0.0;
            self.slide_y = 0.0;
            self.vel_x = 0.0;
            self.vel_y = 0.0;
            self.focus_rect = target_focus;
            self.tap_flash = None;
            return false;
        }

        let (nav_k, slide_decay, focus_k, flash_step) = match self.style {
            1 => (0.72, 0.28, 0.76, 0.34), // Snappy
            2 => (0.46, 0.50, 0.56, 0.22), // Spring (uses spring eq for slide_x/slide_y below)
            3 => (0.28, 0.72, 0.30, 0.14), // Gentle
            4 => (0.62, 0.38, 0.65, 0.28), // Minimal
            _ => (0.48, 0.50, 0.52, 0.22), // Smooth
        };

        if (self.nav_x - target_nav).abs() > 0.6 {
            self.nav_x += (target_nav - self.nav_x) * nav_k;
            active = true;
        } else {
            self.nav_x = target_nav;
        }

        if self.style == 2 {
            // Damped spring overshoot physics
            if self.slide_x.abs() > 0.5 || self.vel_x.abs() > 0.5 {
                self.vel_x += -self.slide_x * 0.28;
                self.vel_x *= 0.62;
                self.slide_x += self.vel_x;
                active = true;
            } else {
                self.slide_x = 0.0;
                self.vel_x = 0.0;
            }
            if self.slide_y.abs() > 0.5 || self.vel_y.abs() > 0.5 {
                self.vel_y += -self.slide_y * 0.26;
                self.vel_y *= 0.64;
                self.slide_y += self.vel_y;
                active = true;
            } else {
                self.slide_y = 0.0;
                self.vel_y = 0.0;
            }
        } else {
            if self.slide_x.abs() > 0.6 {
                self.slide_x *= slide_decay;
                active = true;
            } else {
                self.slide_x = 0.0;
            }

            if self.slide_y.abs() > 0.6 {
                self.slide_y *= slide_decay;
                active = true;
            } else {
                self.slide_y = 0.0;
            }
        }

        if let Some(dst) = target_focus {
            match self.focus_rect {
                Some(cur) if cur.dist(dst) > 1.2 => {
                    self.focus_rect = Some(cur.lerp(dst, focus_k));
                    active = true;
                }
                _ => {
                    self.focus_rect = Some(dst);
                }
            }
        } else {
            self.focus_rect = None;
        }

        if let Some((r, mut a)) = self.tap_flash {
            a -= flash_step;
            if a > 0.02 {
                self.tap_flash = Some((r, a));
                active = true;
            } else {
                self.tap_flash = None;
            }
        }

        active
    }
}

struct CallUiState {
    speaker: bool,
    mic_muted: bool,
    rec_pid: Option<u32>,
    dtmf_open: bool,
    dtmf_buf: String,
    focus: usize, // 0=Speaker, 1=Mute, 2=Record, 3=Keypad, 4=HangUp (or 0=Answer, 1=Decline for incoming)
    started_at: Option<Instant>,
    last_id: String,
    last_number: String,
    last_direction: String,
    was_answered: bool,
    ear_blanked: bool,
    ear_near_hits: u8,
    ear_far_hits: u8,
    last_prox_poll: Instant,
}

impl Default for CallUiState {
    fn default() -> Self {
        Self {
            speaker: false,
            mic_muted: false,
            rec_pid: None,
            dtmf_open: false,
            dtmf_buf: String::new(),
            focus: 0,
            started_at: None,
            last_id: String::new(),
            last_number: String::new(),
            last_direction: String::new(),
            was_answered: false,
            ear_blanked: false,
            ear_near_hits: 0,
            ear_far_hits: 0,
            last_prox_poll: Instant::now() - Duration::from_secs(5),
        }
    }
}

impl CallUiState {
    fn flush_call_log(&mut self) -> bool {
        if self.last_number.is_empty() {
            return false;
        }
        let dur = self
            .started_at
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        let dir = if self.last_direction == "incoming" {
            if self.was_answered { "in" } else { "missed" }
        } else {
            "out"
        };
        append_call_history(dir, &self.last_number, dur);
        self.last_number.clear();
        self.last_direction.clear();
        self.was_answered = false;
        true
    }

    fn sync_with(&mut self, call: &Option<ActiveCall>) -> bool {
        let mut logged = false;
        match call {
            Some(c) => {
                if c.id != self.last_id {
                    if !self.last_id.is_empty() {
                        logged |= self.flush_call_log();
                    }
                    if let Some(pid) = self.rec_pid.take() {
                        call_stop_record(pid);
                    }
                    self.last_id = c.id.clone();
                    self.last_number = c.number.clone();
                    self.last_direction = c.direction.clone();
                    self.was_answered = c.state == "active";
                    self.dtmf_open = false;
                    self.dtmf_buf.clear();
                    self.focus = 0;
                    self.started_at = if c.state == "active" {
                        Some(Instant::now())
                    } else {
                        None
                    };
                } else {
                    if self.last_number.is_empty() && !c.number.is_empty() {
                        self.last_number = c.number.clone();
                    }
                    if c.state == "active" {
                        self.was_answered = true;
                        if self.started_at.is_none() {
                            self.started_at = Some(Instant::now());
                        }
                    }
                }
                if c.state == "dialing" || c.state == "ringing-out" || c.state == "active" {
                    voice_audio_sync(true, self.speaker);
                }
            }
            None => {
                if !self.last_id.is_empty() {
                    logged |= self.flush_call_log();
                    if self.ear_blanked {
                        self.ear_blanked = false;
                        set_call_ear_blank(false);
                    }
                    self.ear_near_hits = 0;
                    self.ear_far_hits = 0;
                    if let Some(pid) = self.rec_pid.take() {
                        call_stop_record(pid);
                    }
                    voice_audio_sync(false, false);
                    self.last_id.clear();
                    self.dtmf_open = false;
                    self.dtmf_buf.clear();
                    self.started_at = None;
                    self.speaker = false;
                    self.mic_muted = false;
                }
            }
        }
        logged
    }

    fn poll_ear_guard(&mut self, call: &Option<ActiveCall>) {
        let in_ear_call = call.as_ref().is_some_and(|c| {
            !self.speaker
                && (c.state == "active" || c.state == "dialing" || c.state == "ringing-out")
        });
        if !in_ear_call {
            if self.ear_blanked {
                self.ear_blanked = false;
                set_call_ear_blank(false);
            }
            self.ear_near_hits = 0;
            self.ear_far_hits = 0;
            return;
        }
        if self.last_prox_poll.elapsed() < Duration::from_millis(240) {
            return;
        }
        self.last_prox_poll = Instant::now();
        let Some((prox, light)) = read_prox_and_light() else {
            return;
        };
        let is_near = (prox >= 100)
            || (prox >= 35 && light >= 0 && light <= 12)
            || (prox < 0 && light >= 0 && light <= 5);
        if is_near {
            self.ear_far_hits = 0;
            self.ear_near_hits = self.ear_near_hits.saturating_add(1);
            if !self.ear_blanked && self.ear_near_hits >= 2 {
                self.ear_blanked = true;
                set_call_ear_blank(true);
            }
        } else {
            self.ear_near_hits = 0;
            self.ear_far_hits = self.ear_far_hits.saturating_add(1);
            if self.ear_blanked && self.ear_far_hits >= 2 {
                self.ear_blanked = false;
                set_call_ear_blank(false);
            }
        }
    }
}

pub fn run_shell(initial_tab: Tab, open_themes: bool) {
    let ipc_cmd = if open_themes {
        "themes"
    } else {
        match initial_tab {
            Tab::Home => "home",
            Tab::Quick => "quick",
            Tab::Phone => "phone",
            Tab::System => "system",
            Tab::Tasks => "tasks",
        }
    };

    // Under Sway, always use zero-flicker IPC + workspace 1 focus if shell is already alive.
    if is_shell_window_alive() && (is_sway() || list_running_apps().is_empty()) {
        send_shell_ipc(ipc_cmd);
        if is_sway() {
            sway_cmd("workspace number 1");
        }
        return;
    }

    // Defer killing any prior shell PID until AFTER our new fullscreen surface presents.
    let mut deferred_old_pid = read_pid("/tmp/cat-s22flip-shell.pid")
        .filter(|&p| p != std::process::id());

    let state = Arc::new(Mutex::new(SysState::default()));
    {
        let mut st = state.lock().unwrap();
        poll_fast(&mut st);
    }
    spawn_background_poller(Arc::clone(&state));

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Cat S22 Shell".into(),
        app_id: "cat-s22flip-home".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let mut tab = initial_tab;
    let mut qsub = if open_themes { QuickSub::Themes } else { QuickSub::Main };
    let mut home_apps: Vec<HomeApp> = load_home_apps();
    let mut home_page: usize = 0;
    let mut home_row_scroll: usize = 0;
    let mut home_focus: usize = 0; // 0..per_page tiles, or HOME_FOC_FLASH / HOME_FOC_ALERTS
    let mut home_touch_start: Option<(f32, f32)> = None;
    let mut home_swiped = false;
    let mut home_edit = HomeEditUi::default();
    let mut quick_focus: usize = 0; // 0..14 classic Quick tab items
    let mut quick_shade = false; // Separate full-screen pull-down Quick Settings + Alerts shade (NO bottom nav!)
    let mut shade_scroll: f32 = 0.0;
    let mut shade_focus: usize = 0; // 0..12 pull-down shade items
    let mut shade_touch_start: Option<(f32, f32, f32)> = None;
    let mut shade_scrolled = false;
    let mut quick_notifs: Vec<NotifItem> = Vec::new();
    let mut quick_dnd = false;
    let mut quick_alert_col: usize = 0; // 0=Open All, 1=DND, 2=Clear
    let mut sub_focus: usize = 0; // list/theme/settings focus
    let mut dial_focus: Option<usize> = None; // 0..14 dialpad key focus
    let mut sys_focus: usize = 0; // 0..4 system items
    let mut task_focus: usize = 0;
    let mut task_col: usize = 0; // 0=focus app, 1=red X close button
    let mut tasks: Vec<SwayWindow> = if initial_tab == Tab::Tasks {
        fetch_tasks()
    } else {
        Vec::new()
    };

    // Apply persisted performance mode, rotation, sound profile & dunst theme on startup
    set_perf_mode(prefs.perf_mode);
    apply_rotation(prefs.rotation);
    apply_sound_profile(prefs.sound_profile);
    prefs.sync_dunst_theme();
    spawn_auto_rotate_watcher();

    let mut dial_num = String::new();
    let mut phone_history_open = false;
    let mut call_history: Vec<CallLogEntry> = load_call_history();
    let mut history_focus: usize = 0;
    let mut history_scroll: usize = 0;
    let mut wifi_pass = String::new();
    let mut wifi_scroll: usize = 0;
    let mut theme_scroll: usize = 0;
    let mut time_ui = TimeUiState::refresh();
    let mut cell_ui = CellUiState {
        cs: CellStatus::default(),
        apn_idx: 0,
        pin_buf: String::new(),
        editing_pin: false,
        msg: String::new(),
    };
    let mut call_ui = CallUiState::default();
    let mut lock_ui = LockUiState::default();
    if deferred_old_pid.is_none() && lock_ui.cfg.is_armed() {
        lock_ui.open_unlock();
    }
    let mut dragging: Option<&'static str> = None;
    let mut power_confirm: Option<&'static str> = None;
    let mut last_tick = Instant::now() - Duration::from_secs(10);
    let mut last_rain = Instant::now();
    let mut anim = UiAnim::new(initial_tab, win.state.width as f32);
    let mut anim_running = true;
    let mut dirty = true;

    // Ensure multitap mode matches initial tab (or active boot lock screen)
    if lock_ui.active && matches!(lock_ui.active_mode(), LockMode::Pin | LockMode::Pattern) {
        set_input_mode_req("dial");
    } else {
        sync_input_mode(tab, &qsub);
    }

    loop {
        let th = prefs.theme_colors();
        let rain_active = th.matrix_rain && prefs.animations;
        let has_active_call = state.lock().unwrap().active_call.is_some();
        let poll_ms = if anim_running {
            16
        } else if rain_active {
            55
        } else if has_active_call {
            120
        } else {
            160
        };
        let events = win.poll_events(poll_ms);
        if win.state.closed {
            break;
        }
        if has_active_call || call_ui.ear_blanked {
            let ac = state.lock().unwrap().active_call.clone();
            call_ui.poll_ear_guard(&ac);
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let nav_h = 62.0;
        let body_h = (h - nav_h).max(200.0);

        for ev in events {
            match ev {
                InputEvent::Close => {
                    set_call_ear_blank(false);
                    set_input_mode_req("abc");
                    return;
                }
                InputEvent::FocusGained => {
                    if lock_ui.active && matches!(lock_ui.active_mode(), LockMode::Pin | LockMode::Pattern) {
                        set_input_mode_req("dial");
                    } else {
                        sync_input_mode(tab, &qsub);
                    }
                    dirty = true;
                }
                InputEvent::FocusLost | InputEvent::KeyRelease(_) => {}
                InputEvent::TouchDown(x, y) => {
                    if call_ui.ear_blanked {
                        continue;
                    }
                    if lock_ui.active {
                        lock_ui.handle_touch_down(x, y, w, h, &prefs);
                        dirty = true;
                        continue;
                    }
                    dragging = None;
                    home_touch_start = None;
                    home_swiped = false;
                    shade_touch_start = None;
                    shade_scrolled = false;
                    if quick_shade {
                        let view_h = (h - 18.0).max(200.0);
                        if y < view_h {
                            let cy = y + shade_scroll;
                            let bl_r = shade_item_rect(0, w, quick_notifs.len());
                            let vol_r = shade_item_rect(1, w, quick_notifs.len());
                            if bl_r.contains(x, cy) {
                                dragging = Some("bl");
                                shade_focus = 0;
                                apply_slider(&state, "bl", x, bl_r);
                                dirty = true;
                            } else if vol_r.contains(x, cy) {
                                dragging = Some("vol");
                                shade_focus = 1;
                                apply_slider(&state, "vol", x, vol_r);
                                dirty = true;
                            } else {
                                shade_touch_start = Some((x, y, shade_scroll));
                            }
                        }
                    } else if tab == Tab::Home && y < body_h {
                        home_touch_start = Some((x, y));
                    } else if tab == Tab::Quick && qsub == QuickSub::Main {
                        let bl_r = RectF { x: 16.0, y: 45.0, w: w - 32.0, h: 32.0 };
                        let vol_r = RectF { x: 16.0, y: 96.0, w: w - 32.0, h: 32.0 };
                        if bl_r.contains(x, y) {
                            dragging = Some("bl");
                            quick_focus = 0;
                            apply_slider(&state, "bl", x, bl_r);
                            dirty = true;
                        } else if vol_r.contains(x, y) {
                            dragging = Some("vol");
                            quick_focus = 1;
                            apply_slider(&state, "vol", x, vol_r);
                            dirty = true;
                        }
                    }
                }
                InputEvent::TouchMove(x, y) => {
                    if call_ui.ear_blanked {
                        continue;
                    }
                    if lock_ui.active {
                        lock_ui.handle_touch_move(x, y, w, h, &prefs);
                        dirty = true;
                        continue;
                    }
                    if let Some(kind) = dragging {
                        let r = RectF { x: 16.0, y: 0.0, w: w - 32.0, h: 42.0 };
                        apply_slider(&state, kind, x, r);
                        dirty = true;
                    } else if quick_shade {
                        if let Some((_sx, sy, start_sc)) = shade_touch_start {
                            let dy = y - sy;
                            if dy.abs() > 8.0 {
                                shade_scrolled = true;
                            }
                            if shade_scrolled {
                                let view_h = (h - 18.0).max(200.0);
                                let max_sc = (shade_content_height(quick_notifs.len()) - view_h).max(0.0);
                                shade_scroll = (start_sc - dy).clamp(0.0, max_sc);
                                dirty = true;
                            }
                        }
                    } else if tab == Tab::Home {
                        if let Some((sx, sy)) = home_touch_start {
                            let dx = x - sx;
                            let dy = y - sy;
                            let (cols, rows) = prefs.home_grid_dims();
                            let vis_count = home_apps.iter().filter(|a| !a.hidden).count();
                            if prefs.home_scroll_horiz {
                                let per_page = (cols * rows).max(1);
                                let total_pages = vis_count.max(1).div_ceil(per_page);
                                if dx.abs() >= 42.0 && dx.abs() > dy.abs() && total_pages > 1 {
                                    if dx < 0.0 {
                                        home_page = (home_page + 1) % total_pages;
                                        anim.trigger_slide(1.0, prefs.animations);
                                    } else {
                                        home_page = (home_page + total_pages - 1) % total_pages;
                                        anim.trigger_slide(-1.0, prefs.animations);
                                    }
                                    home_focus = 0;
                                    home_swiped = true;
                                    home_touch_start = Some((x, y));
                                    haptic_if(prefs.haptics, 14);
                                    dirty = true;
                                }
                            } else {
                                let total_rows = vis_count.max(1).div_ceil(cols.max(1));
                                let max_scroll = total_rows.saturating_sub(rows);
                                if dy.abs() >= 36.0 && dy.abs() >= dx.abs() && max_scroll > 0 {
                                    if dy < 0.0 && home_row_scroll < max_scroll {
                                        home_row_scroll += 1;
                                        anim.trigger_slide_v(1.0, prefs.animations);
                                        home_swiped = true;
                                        home_touch_start = Some((x, y));
                                        haptic_if(prefs.haptics, 12);
                                        dirty = true;
                                    } else if dy > 0.0 && home_row_scroll > 0 {
                                        home_row_scroll -= 1;
                                        anim.trigger_slide_v(-1.0, prefs.animations);
                                        home_swiped = true;
                                        home_touch_start = Some((x, y));
                                        haptic_if(prefs.haptics, 12);
                                        dirty = true;
                                    }
                                }
                            }
                        }
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    if call_ui.ear_blanked {
                        continue;
                    }
                    if lock_ui.active {
                        if lock_ui.handle_touch_up(x, y, w, h, &prefs) {
                            sync_input_mode(tab, &qsub);
                        }
                        dirty = true;
                        continue;
                    }
                    if dragging.is_some() {
                        dragging = None;
                        dirty = true;
                        continue;
                    }
                    if quick_shade {
                        let view_h = (h - 18.0).max(200.0);
                        let was_scrolled = shade_scrolled;
                        let start_info = shade_touch_start.take();
                        shade_scrolled = false;
                        if y >= view_h {
                            // Bottom close handle bar tapped
                            quick_shade = false;
                            haptic_if(prefs.haptics, 18);
                            ui_sound_if(prefs.ui_sounds, 2);
                            dirty = true;
                            continue;
                        }
                        if was_scrolled {
                            let max_sc = (shade_content_height(quick_notifs.len()) - view_h).max(0.0);
                            if let Some((_sx, sy, _)) = start_info {
                                if shade_scroll >= max_sc - 2.0 && (sy - y) > 120.0 {
                                    quick_shade = false;
                                    haptic_if(prefs.haptics, 18);
                                }
                            }
                            dirty = true;
                            continue;
                        }
                        let cy = y + shade_scroll;
                        handle_shade_tap(
                            x,
                            cy,
                            w,
                            &state,
                            &mut quick_shade,
                            &mut tab,
                            &mut qsub,
                            &mut shade_focus,
                            &mut sub_focus,
                            &mut quick_notifs,
                            &mut quick_dnd,
                            &mut prefs,
                            &mut anim,
                        );
                        sync_input_mode(tab, &qsub);
                        dirty = true;
                        continue;
                    }
                    if tab == Tab::Home && home_swiped {
                        home_swiped = false;
                        home_touch_start = None;
                        dirty = true;
                        continue;
                    }
                    home_touch_start = None;
                    // Bottom navigation bar
                    if y >= body_h {
                        let tw = w / 4.0;
                        let idx = (x / tw).floor().clamp(0.0, 3.0) as usize;
                        let new_tab = match idx {
                            0 => Tab::Home,
                            1 => Tab::Quick,
                            2 => Tab::Phone,
                            _ => Tab::System,
                        };
                        let old_idx = tab.nav_index().unwrap_or(0);
                        let dir = if idx >= old_idx { 1.0 } else { -1.0 };
                        if new_tab != tab || qsub != QuickSub::Main {
                            tab = new_tab;
                            qsub = QuickSub::Main;
                            power_confirm = None;
                            dial_focus = None;
                            anim.trigger_slide(dir, prefs.animations);
                            sync_input_mode(tab, &qsub);
                        }
                        haptic_if(prefs.haptics, 20);
                        ui_sound_if(prefs.ui_sounds, 1);
                        dirty = true;
                        continue;
                    }

                    match tab {
                        Tab::Home => {
                            let (cols, rows) = prefs.home_grid_dims();
                            let per_page = (cols * rows).max(1);
                            let vis_indices: Vec<usize> = home_apps
                                .iter()
                                .enumerate()
                                .filter(|(_, a)| !a.hidden)
                                .map(|(i, _)| i)
                                .collect();
                            let start_idx = if prefs.home_scroll_horiz {
                                let total_pages = vis_indices.len().max(1).div_ceil(per_page);
                                home_page = home_page.min(total_pages - 1);
                                home_page * per_page
                            } else {
                                let total_rows = vis_indices.len().max(1).div_ceil(cols.max(1));
                                let max_scroll = total_rows.saturating_sub(rows);
                                home_row_scroll = home_row_scroll.min(max_scroll);
                                home_row_scroll * cols
                            };
                            let page_slice = &vis_indices[start_idx.min(vis_indices.len())
                                ..(start_idx + per_page).min(vis_indices.len())];

                            let flash_r = RectF { x: w - 118.0, y: 16.0, w: 94.0, h: 36.0 };
                            let alerts_r = RectF { x: w - 118.0, y: 58.0, w: 94.0, h: 34.0 };

                            if flash_r.contains(x, y) {
                                home_focus = HOME_FOC_FLASH;
                                haptic_if(prefs.haptics, 30);
                                ui_sound_if(prefs.ui_sounds, 1);
                                anim.trigger_flash(flash_r, prefs.animations);
                                toggle_torch(Arc::clone(&state));
                            } else if alerts_r.contains(x, y) {
                                home_focus = HOME_FOC_ALERTS;
                                haptic_if(prefs.haptics, 22);
                                ui_sound_if(prefs.ui_sounds, 1);
                                anim.trigger_flash(alerts_r, prefs.animations);
                                sway_launch_or_focus(
                                    "cat-s22flip-notifs",
                                    "/usr/local/bin/cat-s22flip-shell",
                                    &["--notifs"],
                                );
                            } else {
                                for (slot, &app_idx) in page_slice.iter().enumerate() {
                                    let r = home_tile_rect(slot, cols, rows, w, body_h);
                                    if r.contains(x, y) {
                                        home_focus = slot;
                                        anim.trigger_flash(r, prefs.animations);
                                        if activate_home_app(
                                            &home_apps[app_idx],
                                            &mut tab,
                                            &mut qsub,
                                            &mut sub_focus,
                                            &prefs,
                                            &mut anim,
                                        ) {
                                            sync_input_mode(tab, &qsub);
                                        }
                                        break;
                                    }
                                }
                            }
                            dirty = true;
                        }
                        Tab::Quick => {
                            match qsub.clone() {
                                QuickSub::Main => {
                                    handle_quick_tap(
                                        x,
                                        y,
                                        w,
                                        &state,
                                        &mut qsub,
                                        &mut quick_focus,
                                        &mut sub_focus,
                                        &mut wifi_scroll,
                                        &mut theme_scroll,
                                        &mut cell_ui,
                                        &mut prefs,
                                        &mut anim,
                                    );
                                    sync_input_mode(tab, &qsub);
                                }
                                QuickSub::SettingsHub => {
                                    handle_settings_hub_tap(
                                        x,
                                        y,
                                        w,
                                        &state,
                                        &mut tab,
                                        &mut qsub,
                                        &mut sub_focus,
                                        &mut wifi_scroll,
                                        &mut theme_scroll,
                                        &mut time_ui,
                                        &mut cell_ui,
                                        &mut home_edit,
                                        &prefs,
                                        &mut anim,
                                    );
                                    sync_input_mode(tab, &qsub);
                                }
                                QuickSub::WifiList => {
                                    handle_wifi_list_tap(
                                        x,
                                        y,
                                        w,
                                        &state,
                                        &mut qsub,
                                        &mut wifi_pass,
                                        &mut wifi_scroll,
                                        &prefs,
                                        &mut anim,
                                    );
                                    sync_input_mode(tab, &qsub);
                                }
                                QuickSub::WifiPass(ssid) => {
                                    handle_wifi_pass_tap(
                                        x,
                                        y,
                                        w,
                                        &ssid,
                                        &state,
                                        &mut qsub,
                                        &mut wifi_pass,
                                        &prefs,
                                    );
                                    sync_input_mode(tab, &qsub);
                                }
                                QuickSub::BtList => {
                                    handle_bt_list_tap(x, y, w, &state, &mut qsub, &prefs);
                                }
                                QuickSub::Themes => {
                                    handle_themes_tap(
                                        x,
                                        y,
                                        w,
                                        &mut prefs,
                                        &mut qsub,
                                        &mut sub_focus,
                                        &mut theme_scroll,
                                        &mut anim,
                                    );
                                }
                                QuickSub::Customize => {
                                    handle_customize_tap(
                                        x,
                                        y,
                                        w,
                                        &mut prefs,
                                        &mut qsub,
                                        &mut sub_focus,
                                        &mut theme_scroll,
                                        &mut anim,
                                    );
                                }
                                QuickSub::HomeEdit => {
                                    handle_home_edit_tap(
                                        x,
                                        y,
                                        w,
                                        body_h,
                                        &prefs,
                                        &mut tab,
                                        &mut qsub,
                                        &mut home_apps,
                                        &mut home_edit,
                                        &mut anim,
                                    );
                                    sync_input_mode(tab, &qsub);
                                }
                                QuickSub::CoverPrefs => {
                                    handle_cover_prefs_tap(
                                        x,
                                        y,
                                        w,
                                        &mut prefs,
                                        &mut qsub,
                                        &mut anim,
                                    );
                                }
                                QuickSub::TimeRegion => {
                                    handle_time_region_tap(
                                        x,
                                        y,
                                        w,
                                        &mut prefs,
                                        &mut tab,
                                        &mut qsub,
                                        &mut time_ui,
                                        &mut anim,
                                    );
                                }
                                QuickSub::Cellular => {
                                    handle_cellular_tap(
                                        x,
                                        y,
                                        w,
                                        &prefs,
                                        &mut tab,
                                        &mut qsub,
                                        &mut cell_ui,
                                        &mut anim,
                                    );
                                }
                                QuickSub::Security => {
                                    handle_security_tap(
                                        x,
                                        y,
                                        w,
                                        &prefs,
                                        &mut qsub,
                                        &mut sub_focus,
                                        &mut lock_ui,
                                        &mut anim,
                                    );
                                    if lock_ui.active
                                        && matches!(lock_ui.active_mode(), LockMode::Pin | LockMode::Pattern)
                                    {
                                        set_input_mode_req("dial");
                                    }
                                }
                            }
                            dirty = true;
                        }
                        Tab::Phone => {
                            let active_call = state.lock().unwrap().active_call.clone();
                            if call_ui.sync_with(&active_call) {
                                call_history = load_call_history();
                            }
                            if let Some(call) = active_call {
                                phone_history_open = false;
                                handle_active_call_tap(
                                    x,
                                    y,
                                    w,
                                    body_h,
                                    &state,
                                    &call,
                                    &mut call_ui,
                                    &prefs,
                                );
                            } else if phone_history_open {
                                handle_call_history_tap(
                                    x,
                                    y,
                                    w,
                                    &state,
                                    &mut call_history,
                                    &mut history_focus,
                                    &mut history_scroll,
                                    &mut phone_history_open,
                                    &mut dial_num,
                                    &prefs,
                                    &mut anim,
                                );
                            } else {
                                let mod_w = (w - 344.0).max(96.0);
                                let mod_r = RectF { x: 16.0, y: 12.0, w: mod_w, h: 32.0 };
                                let rec_r = RectF { x: 22.0 + mod_w, y: 12.0, w: 94.0, h: 32.0 };
                                if mod_r.contains(x, y) {
                                    haptic_if(prefs.haptics, 22);
                                    anim.trigger_flash(mod_r, prefs.animations);
                                    cell_ui = CellUiState::refresh();
                                    sub_focus = 0;
                                    tab = Tab::Quick;
                                    qsub = QuickSub::Cellular;
                                    anim.trigger_slide(1.0, prefs.animations);
                                    sync_input_mode(tab, &qsub);
                                } else if rec_r.contains(x, y) {
                                    haptic_if(prefs.haptics, 22);
                                    ui_sound_if(prefs.ui_sounds, 1);
                                    anim.trigger_flash(rec_r, prefs.animations);
                                    call_history = load_call_history();
                                    history_focus = 0;
                                    history_scroll = 0;
                                    phone_history_open = true;
                                    anim.trigger_slide(1.0, prefs.animations);
                                } else {
                                    handle_dialer_tap(
                                        x,
                                        y,
                                        w,
                                        body_h,
                                        &state,
                                        &mut dial_num,
                                        &prefs,
                                        &mut anim,
                                    );
                                }
                            }
                            dirty = true;
                        }
                        Tab::System => {
                            handle_system_tap(
                                x,
                                y,
                                w,
                                &mut power_confirm,
                                &mut tab,
                                &mut qsub,
                                &mut tasks,
                                &mut sub_focus,
                                &mut theme_scroll,
                                &mut task_focus,
                                &mut time_ui,
                                &mut cell_ui,
                                &prefs,
                                &mut anim,
                            );
                            sync_input_mode(tab, &qsub);
                            dirty = true;
                        }
                        Tab::Tasks => {
                            handle_tasks_tap(
                                x,
                                y,
                                w,
                                body_h,
                                &mut tasks,
                                &mut tab,
                                &prefs,
                                &mut anim,
                            );
                            sync_input_mode(tab, &qsub);
                            dirty = true;
                        }
                    }
                }
                InputEvent::Key(act) => {
                    if call_ui.ear_blanked {
                        call_ui.ear_blanked = false;
                        call_ui.ear_near_hits = 0;
                        call_ui.ear_far_hits = 0;
                        set_call_ear_blank(false);
                    }
                    if lock_ui.active {
                        if lock_ui.handle_key(act, &prefs) {
                            sync_input_mode(tab, &qsub);
                        }
                        dirty = true;
                        continue;
                    }
                    if quick_shade {
                        let view_h = (h - 18.0).max(200.0);
                        match act {
                            KeyAction::Home => {
                                quick_shade = false;
                                tab = Tab::Home;
                                qsub = QuickSub::Main;
                                anim.trigger_slide(-1.0, prefs.animations);
                                sync_input_mode(tab, &qsub);
                                haptic_if(prefs.haptics, 20);
                            }
                            KeyAction::Call => {
                                quick_shade = false;
                                tab = Tab::Phone;
                                qsub = QuickSub::Main;
                                dial_focus = None;
                                anim.trigger_slide(1.0, prefs.animations);
                                sync_input_mode(tab, &qsub);
                                haptic_if(prefs.haptics, 22);
                            }
                            _ => {
                                handle_shade_key(
                                    act,
                                    w,
                                    view_h,
                                    &state,
                                    &mut quick_shade,
                                    &mut shade_focus,
                                    &mut shade_scroll,
                                    &mut quick_alert_col,
                                    &mut quick_notifs,
                                    &mut quick_dnd,
                                    &mut prefs,
                                );
                            }
                        }
                        dirty = true;
                        continue;
                    }
                    // Global hardware navigation shortcuts
                    match act {
                        KeyAction::Home => {
                            if tab != Tab::Home || qsub != QuickSub::Main {
                                tab = Tab::Home;
                                qsub = QuickSub::Main;
                                power_confirm = None;
                                dial_focus = None;
                                anim.trigger_slide(-1.0, prefs.animations);
                                sync_input_mode(tab, &qsub);
                                haptic_if(prefs.haptics, 20);
                                dirty = true;
                            }
                            continue;
                        }
                        KeyAction::Tasks => {
                            tasks = fetch_tasks();
                            task_focus = 0;
                            task_col = 0;
                            tab = Tab::Tasks;
                            qsub = QuickSub::Main;
                            anim.trigger_slide(1.0, prefs.animations);
                            sync_input_mode(tab, &qsub);
                            haptic_if(prefs.haptics, 22);
                            dirty = true;
                            continue;
                        }
                        KeyAction::Call => {
                            if tab == Tab::Phone {
                                if !dial_num.is_empty() {
                                    haptic_if(prefs.haptics, 40);
                                    modem_dial(Arc::clone(&state), dial_num.clone());
                                }
                            } else {
                                tab = Tab::Phone;
                                qsub = QuickSub::Main;
                                dial_focus = None;
                                anim.trigger_slide(1.0, prefs.animations);
                                sync_input_mode(tab, &qsub);
                                haptic_if(prefs.haptics, 22);
                            }
                            dirty = true;
                            continue;
                        }
                        KeyAction::SoftLeft if qsub == QuickSub::Main => {
                            tab = tab.prev_main();
                            power_confirm = None;
                            dial_focus = None;
                            anim.trigger_slide(-1.0, prefs.animations);
                            sync_input_mode(tab, &qsub);
                            haptic_if(prefs.haptics, 18);
                            dirty = true;
                            continue;
                        }
                        KeyAction::SoftRight | KeyAction::Tab if qsub == QuickSub::Main => {
                            tab = tab.next_main();
                            power_confirm = None;
                            dial_focus = None;
                            anim.trigger_slide(1.0, prefs.animations);
                            sync_input_mode(tab, &qsub);
                            haptic_if(prefs.haptics, 18);
                            dirty = true;
                            continue;
                        }
                        _ => {}
                    }

                    match tab {
                        Tab::Home => {
                            let (cols, rows) = prefs.home_grid_dims();
                            let per_page = (cols * rows).max(1);
                            let vis_indices: Vec<usize> = home_apps
                                .iter()
                                .enumerate()
                                .filter(|(_, a)| !a.hidden)
                                .map(|(i, _)| i)
                                .collect();
                            let total_pages = vis_indices.len().max(1).div_ceil(per_page);
                            let total_rows = vis_indices.len().max(1).div_ceil(cols.max(1));
                            let max_row_scroll = total_rows.saturating_sub(rows);
                            home_page = home_page.min(total_pages - 1);
                            home_row_scroll = home_row_scroll.min(max_row_scroll);

                            let start_idx = if prefs.home_scroll_horiz {
                                home_page * per_page
                            } else {
                                home_row_scroll * cols
                            };
                            let page_slice = &vis_indices[start_idx.min(vis_indices.len())
                                ..(start_idx + per_page).min(vis_indices.len())];
                            let pcount = page_slice.len();
                            if home_focus < HOME_FOC_FLASH && pcount > 0 && home_focus >= pcount {
                                home_focus = pcount - 1;
                            }

                            match act {
                                KeyAction::Up => {
                                    if home_focus == HOME_FOC_ALERTS {
                                        home_focus = HOME_FOC_FLASH;
                                    } else if home_focus == HOME_FOC_FLASH {
                                        if !prefs.home_scroll_horiz {
                                            home_row_scroll = max_row_scroll;
                                            let ns = home_row_scroll * cols;
                                            let nc = vis_indices.len().saturating_sub(ns).min(per_page);
                                            home_focus = nc.saturating_sub(1);
                                        } else {
                                            home_focus = pcount.saturating_sub(1);
                                        }
                                    } else if home_focus < cols {
                                        if !prefs.home_scroll_horiz && home_row_scroll > 0 {
                                            home_row_scroll -= 1;
                                            anim.trigger_slide_v(-1.0, prefs.animations);
                                        } else {
                                            home_focus = HOME_FOC_ALERTS;
                                        }
                                    } else {
                                        home_focus -= cols;
                                    }
                                    haptic_if(prefs.haptics, 12);
                                    ui_sound_if(prefs.ui_sounds, 0);
                                }
                                KeyAction::Down => {
                                    if home_focus == HOME_FOC_FLASH {
                                        home_focus = HOME_FOC_ALERTS;
                                    } else if home_focus == HOME_FOC_ALERTS {
                                        home_focus = 0;
                                    } else if home_focus + cols < pcount {
                                        home_focus += cols;
                                    } else if !prefs.home_scroll_horiz && home_row_scroll < max_row_scroll {
                                        home_row_scroll += 1;
                                        let ns = home_row_scroll * cols;
                                        let nc = vis_indices.len().saturating_sub(ns).min(per_page);
                                        home_focus = home_focus.min(nc.saturating_sub(1));
                                        anim.trigger_slide_v(1.0, prefs.animations);
                                    } else {
                                        home_focus = HOME_FOC_FLASH;
                                    }
                                    haptic_if(prefs.haptics, 12);
                                    ui_sound_if(prefs.ui_sounds, 0);
                                }
                                KeyAction::Left => {
                                    match home_focus {
                                        HOME_FOC_FLASH => home_focus = HOME_FOC_ALERTS,
                                        HOME_FOC_ALERTS => home_focus = HOME_FOC_FLASH,
                                        i => {
                                            if pcount == 0 {
                                                home_focus = HOME_FOC_FLASH;
                                            } else if prefs.home_scroll_horiz && i % cols == 0 && total_pages > 1 {
                                                home_page = (home_page + total_pages - 1) % total_pages;
                                                let ns = home_page * per_page;
                                                let nc = vis_indices.len().saturating_sub(ns).min(per_page);
                                                home_focus = nc.saturating_sub(1);
                                                anim.trigger_slide(-1.0, prefs.animations);
                                            } else if i > 0 {
                                                home_focus = i - 1;
                                            } else if !prefs.home_scroll_horiz && home_row_scroll > 0 {
                                                home_row_scroll -= 1;
                                                home_focus = cols.saturating_sub(1);
                                                anim.trigger_slide_v(-1.0, prefs.animations);
                                            } else {
                                                home_focus = pcount - 1;
                                            }
                                        }
                                    }
                                    haptic_if(prefs.haptics, 12);
                                    ui_sound_if(prefs.ui_sounds, 0);
                                }
                                KeyAction::Right => {
                                    match home_focus {
                                        HOME_FOC_FLASH => home_focus = HOME_FOC_ALERTS,
                                        HOME_FOC_ALERTS => home_focus = HOME_FOC_FLASH,
                                        i => {
                                            if pcount == 0 {
                                                home_focus = HOME_FOC_FLASH;
                                            } else if prefs.home_scroll_horiz
                                                && ((i + 1) % cols == 0 || i + 1 >= pcount)
                                                && total_pages > 1
                                            {
                                                home_page = (home_page + 1) % total_pages;
                                                home_focus = 0;
                                                anim.trigger_slide(1.0, prefs.animations);
                                            } else if i + 1 < pcount {
                                                home_focus = i + 1;
                                            } else if !prefs.home_scroll_horiz && home_row_scroll < max_row_scroll {
                                                home_row_scroll += 1;
                                                let ns = home_row_scroll * cols;
                                                let nc = vis_indices.len().saturating_sub(ns).min(per_page);
                                                home_focus = ((rows - 1) * cols).min(nc.saturating_sub(1));
                                                anim.trigger_slide_v(1.0, prefs.animations);
                                            } else {
                                                home_focus = 0;
                                            }
                                        }
                                    }
                                    haptic_if(prefs.haptics, 12);
                                    ui_sound_if(prefs.ui_sounds, 0);
                                }
                                KeyAction::Enter => {
                                    ui_sound_if(prefs.ui_sounds, 1);
                                    match home_focus {
                                        HOME_FOC_FLASH => {
                                            let flash_r = RectF { x: w - 118.0, y: 16.0, w: 94.0, h: 36.0 };
                                            haptic_if(prefs.haptics, 30);
                                            anim.trigger_flash(flash_r, prefs.animations);
                                            toggle_torch(Arc::clone(&state));
                                        }
                                        HOME_FOC_ALERTS => {
                                            let alerts_r = RectF { x: w - 118.0, y: 58.0, w: 94.0, h: 34.0 };
                                            haptic_if(prefs.haptics, 22);
                                            anim.trigger_flash(alerts_r, prefs.animations);
                                            sway_launch_or_focus(
                                                "cat-s22flip-notifs",
                                                "/usr/local/bin/cat-s22flip-shell",
                                                &["--notifs"],
                                            );
                                        }
                                        slot => {
                                            if let Some(&app_idx) = page_slice.get(slot) {
                                                let r = home_tile_rect(slot, cols, rows, w, body_h);
                                                anim.trigger_flash(r, prefs.animations);
                                                if activate_home_app(
                                                    &home_apps[app_idx],
                                                    &mut tab,
                                                    &mut qsub,
                                                    &mut sub_focus,
                                                    &prefs,
                                                    &mut anim,
                                                ) {
                                                    sync_input_mode(tab, &qsub);
                                                }
                                            }
                                        }
                                    }
                                }
                                KeyAction::Back => {
                                    haptic_if(prefs.haptics, 12);
                                }
                                KeyAction::Char(c) => {
                                    if let Some(slot) = home_shortcut_index(c) {
                                        if let Some(&app_idx) = page_slice.get(slot) {
                                            home_focus = slot;
                                            let r = home_tile_rect(slot, cols, rows, w, body_h);
                                            anim.trigger_flash(r, prefs.animations);
                                            if activate_home_app(
                                                &home_apps[app_idx],
                                                &mut tab,
                                                &mut qsub,
                                                &mut sub_focus,
                                                &prefs,
                                                &mut anim,
                                            ) {
                                                sync_input_mode(tab, &qsub);
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                            dirty = true;
                        }
                        Tab::Quick => {
                            handle_quick_key(
                                act,
                                &state,
                                &mut tab,
                                &mut qsub,
                                &mut quick_focus,
                                &mut sub_focus,
                                &mut wifi_pass,
                                &mut wifi_scroll,
                                &mut theme_scroll,
                                &mut time_ui,
                                &mut cell_ui,
                                &mut home_apps,
                                &mut home_edit,
                                &mut lock_ui,
                                &mut prefs,
                                &mut anim,
                            );
                            if lock_ui.active
                                && matches!(lock_ui.active_mode(), LockMode::Pin | LockMode::Pattern)
                            {
                                set_input_mode_req("dial");
                            } else {
                                sync_input_mode(tab, &qsub);
                            }
                            dirty = true;
                        }
                        Tab::Phone => {
                            let active_call = state.lock().unwrap().active_call.clone();
                            if call_ui.sync_with(&active_call) {
                                call_history = load_call_history();
                            }
                            if let Some(call) = active_call {
                                phone_history_open = false;
                                handle_active_call_key(
                                    act,
                                    &state,
                                    &call,
                                    &mut call_ui,
                                    &prefs,
                                );
                            } else if phone_history_open {
                                handle_call_history_key(
                                    act,
                                    &state,
                                    &mut call_history,
                                    &mut history_focus,
                                    &mut history_scroll,
                                    &mut phone_history_open,
                                    &mut dial_num,
                                    &prefs,
                                    &mut anim,
                                );
                            } else {
                                handle_dialer_key(
                                    act,
                                    &state,
                                    &mut tab,
                                    &mut dial_num,
                                    &mut dial_focus,
                                    &mut phone_history_open,
                                    &mut call_history,
                                    &mut history_focus,
                                    &mut history_scroll,
                                    &prefs,
                                    &mut anim,
                                    w,
                                    body_h,
                                );
                            }
                            sync_input_mode(tab, &qsub);
                            dirty = true;
                        }
                        Tab::System => {
                            handle_system_key(
                                act,
                                &mut tab,
                                &mut qsub,
                                &mut sys_focus,
                                &mut sub_focus,
                                &mut theme_scroll,
                                &mut task_focus,
                                &mut tasks,
                                &mut time_ui,
                                &mut cell_ui,
                                &mut power_confirm,
                                &prefs,
                                &mut anim,
                            );
                            sync_input_mode(tab, &qsub);
                            dirty = true;
                        }
                        Tab::Tasks => {
                            handle_tasks_key(
                                act,
                                &mut tab,
                                &mut task_focus,
                                &mut task_col,
                                &mut tasks,
                                &prefs,
                                &mut anim,
                            );
                            sync_input_mode(tab, &qsub);
                            dirty = true;
                        }
                    }
                }
            }
        }

        if let Some(cmd) = take_shell_ipc() {
            prefs = Prefs::load();
            if cmd == "lock" {
                lock_ui.open_unlock();
                if lock_ui.active {
                    quick_shade = false;
                    if matches!(lock_ui.active_mode(), LockMode::Pin | LockMode::Pattern) {
                        set_input_mode_req("dial");
                    } else {
                        set_input_mode_req("abc");
                    }
                    dirty = true;
                }
            } else if lock_ui.active {
                // Ignore navigation IPC while locked so external buttons cannot bypass lock screen
                dirty = true;
            } else if cmd == "back" {
                if quick_shade {
                    quick_shade = false;
                    haptic_if(prefs.haptics, 18);
                    dirty = true;
                } else {
                match tab {
                    Tab::Quick => match qsub {
                        QuickSub::WifiPass(_) => {
                            qsub = QuickSub::WifiList;
                            anim.trigger_slide(-1.0, prefs.animations);
                        }
                        QuickSub::HomeEdit => {
                            if home_edit.return_to_home {
                                qsub = QuickSub::SettingsHub;
                                sub_focus = 1;
                            } else {
                                qsub = QuickSub::Themes;
                            }
                            anim.trigger_slide(-1.0, prefs.animations);
                        }
                        QuickSub::WifiList
                        | QuickSub::BtList
                        | QuickSub::Themes
                        | QuickSub::Customize
                        | QuickSub::CoverPrefs
                        | QuickSub::TimeRegion
                        | QuickSub::Cellular
                        | QuickSub::Security => {
                            qsub = QuickSub::SettingsHub;
                            anim.trigger_slide(-1.0, prefs.animations);
                        }
                        QuickSub::SettingsHub | QuickSub::Main => {
                            tab = Tab::Home;
                            qsub = QuickSub::Main;
                            anim.trigger_slide(-1.0, prefs.animations);
                        }
                    },
                    Tab::Home => {}
                    Tab::Phone if phone_history_open => {
                        phone_history_open = false;
                        anim.trigger_slide(-1.0, prefs.animations);
                    }
                    _ => {
                        tab = Tab::Home;
                        qsub = QuickSub::Main;
                        dial_focus = None;
                        phone_history_open = false;
                        power_confirm = None;
                        anim.trigger_slide(-1.0, prefs.animations);
                    }
                }
                sync_input_mode(tab, &qsub);
                dirty = true;
                }
            } else if cmd == "quick-shade" {
                if quick_shade {
                    quick_shade = false;
                } else {
                    quick_shade = true;
                    shade_scroll = 0.0;
                    shade_focus = 0;
                    quick_notifs = load_notifications();
                    quick_dnd = notif_is_paused();
                    anim.trigger_pull_down(prefs.animations);
                }
                dirty = true;
            } else {
                quick_shade = false;
                let old_idx = tab.nav_index().unwrap_or(0);
                match cmd.as_str() {
                    "quick" => {
                        tab = Tab::Quick;
                        qsub = QuickSub::Main;
                    }
                    "settings" => {
                        tab = Tab::Quick;
                        qsub = QuickSub::SettingsHub;
                        sub_focus = 0;
                    }
                    "themes" => {
                        tab = Tab::Quick;
                        qsub = QuickSub::Themes;
                        sub_focus = ThemeId::ALL
                            .iter()
                            .position(|&t| t == prefs.theme)
                            .unwrap_or(0);
                        theme_scroll = sub_focus.saturating_sub(3).min(ThemeId::ALL.len().saturating_sub(4));
                    }
                    "cover" => {
                        tab = Tab::Quick;
                        qsub = QuickSub::CoverPrefs;
                        sub_focus = 0;
                    }
                    "phone" => {
                        tab = Tab::Phone;
                        qsub = QuickSub::Main;
                        dial_focus = None;
                    }
                    "phone-call" => {
                        if tab == Tab::Phone {
                            modem_dial(Arc::clone(&state), dial_num.clone());
                            haptic_if(prefs.haptics, 30);
                            ui_sound_if(prefs.ui_sounds, 1);
                        } else {
                            tab = Tab::Phone;
                            qsub = QuickSub::Main;
                            dial_focus = None;
                        }
                    }
                    "system" => {
                        tab = Tab::System;
                        qsub = QuickSub::Main;
                    }
                    "tasks" => {
                        tasks = fetch_tasks();
                        task_focus = 0;
                        task_col = 0;
                        tab = Tab::Tasks;
                        qsub = QuickSub::Main;
                    }
                    _ => {
                        tab = Tab::Home;
                        qsub = QuickSub::Main;
                    }
                }
                let new_idx = tab.nav_index().unwrap_or(0);
                let dir = if new_idx >= old_idx { 1.0 } else { -1.0 };
                power_confirm = None;
                anim.trigger_slide(dir, prefs.animations);
                sync_input_mode(tab, &qsub);
                dirty = true;
            }
        }

        if last_tick.elapsed() >= Duration::from_millis(750) {
            let new_prefs = Prefs::load();
            if new_prefs != prefs {
                prefs = new_prefs;
            }
            {
                let mut st = state.lock().unwrap();
                poll_fast(&mut st);
                let (ts, ds) = local_time_date_fmt(prefs.clock_24h);
                st.time_str = ts;
                st.date_str = ds;
                call_ui.sync_with(&st.active_call);
            }
            if quick_shade {
                quick_notifs = load_notifications();
                quick_dnd = notif_is_paused();
                let view_h = (h - 18.0).max(200.0);
                let max_sc = (shade_content_height(quick_notifs.len()) - view_h).max(0.0);
                shade_scroll = shade_scroll.clamp(0.0, max_sc);
            }
            if tab == Tab::Tasks {
                tasks = fetch_tasks();
                let vis = tasks.len().min(6);
                if vis == 0 {
                    task_focus = 0;
                    task_col = 0;
                } else if task_focus > vis {
                    task_focus = vis;
                }
            }
            last_tick = Instant::now();
            dirty = true;
        }

        if rain_active && last_rain.elapsed() >= Duration::from_millis(55) {
            anim.matrix_phase += 0.35;
            last_rain = Instant::now();
            dirty = true;
        }

        let target_focus = if quick_shade {
            let mut r = shade_item_rect(shade_focus, w, quick_notifs.len());
            r.y -= shade_scroll;
            Some(r)
        } else {
            current_focus_rect(
                tab,
                &qsub,
                &prefs,
                home_focus,
                &home_edit,
                home_apps.len(),
                quick_focus,
                sub_focus,
                theme_scroll,
                &time_ui,
                dial_focus,
                phone_history_open,
                history_focus,
                history_scroll,
                call_history.len(),
                sys_focus,
                task_focus,
                task_col,
                tasks.len(),
                w,
                body_h,
            )
        };
        anim_running = anim.step(tab, target_focus, w, prefs.animations, prefs.anim_style);
        if anim_running {
            dirty = true;
        }

        if dirty {
            dirty = false;
            fonts.reload_if_changed(prefs.font_style);
            let snap = state.lock().unwrap().clone();
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(th.bg);

            // Subtle customizable background texture (Solid / Grid / Dots / Scanlines)
            let tex_h = if quick_shade { h } else { body_h };
            match prefs.bg_pattern % 4 {
                1 => {
                    let lc = Rgba(th.border.0, th.border.1, th.border.2, 48);
                    let mut gx = 24.0;
                    while gx < w {
                        canvas.fill_rect(gx, 0.0, 1.0, tex_h, lc);
                        gx += 32.0;
                    }
                    let mut gy = 24.0;
                    while gy < tex_h {
                        canvas.fill_rect(0.0, gy, w, 1.0, lc);
                        gy += 32.0;
                    }
                }
                2 => {
                    let dc = Rgba(th.accent.0, th.accent.1, th.accent.2, 45);
                    let mut gy = 18.0;
                    while gy < tex_h {
                        let mut gx = 18.0;
                        while gx < w {
                            canvas.fill_rect(gx, gy, 2.0, 2.0, dc);
                            gx += 24.0;
                        }
                        gy += 24.0;
                    }
                }
                3 => {
                    let sc = Rgba(th.border.0, th.border.1, th.border.2, 42);
                    let mut gy = 0.0;
                    while gy < tex_h {
                        canvas.fill_rect(0.0, gy, w, 1.0, sc);
                        gy += 4.0;
                    }
                }
                _ => {}
            }

            if th.matrix_rain && prefs.animations {
                canvas.draw_matrix_rain(&mut fonts, anim.matrix_phase);
            }

            let ox = anim.slide_x;
            let oy = anim.slide_y;
            if lock_ui.active {
                lock_ui.draw(&mut canvas, &mut fonts, &th, &prefs, w, h);
            } else if quick_shade {
                let view_h = (h - 18.0).max(200.0);
                draw_quick_shade(
                    &mut canvas,
                    &mut fonts,
                    &snap,
                    &th,
                    &prefs,
                    shade_focus,
                    quick_alert_col,
                    &quick_notifs,
                    quick_dnd,
                    shade_scroll,
                    w,
                    h,
                    oy,
                );
                if let Some(fr) = anim.focus_rect {
                    let fx = fr.x;
                    let fy = fr.y + oy;
                    if fy + fr.h > 0.0 && fy < view_h {
                        canvas.stroke_rrect(
                            fx,
                            fy,
                            fr.w,
                            fr.h,
                            th.radius,
                            if th.is_light { 3.0 } else { 2.5 },
                            th.accent,
                        );
                    }
                }
                if let Some((tr, alpha)) = anim.tap_flash {
                    let a = (alpha * 72.0).clamp(0.0, 90.0) as u8;
                    canvas.fill_rrect(
                        tr.x,
                        tr.y - shade_scroll + oy,
                        tr.w,
                        tr.h,
                        th.radius,
                        Rgba(th.accent.0, th.accent.1, th.accent.2, a),
                    );
                }
                // Fixed bottom close handle (drawn last so scrolled content clips cleanly behind it)
                draw_shade_handle(&mut canvas, &mut fonts, &th, w, h, oy);
            } else {
            match tab {
                Tab::Home => {
                    draw_home(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        &prefs,
                        &home_apps,
                        home_page,
                        home_row_scroll,
                        home_focus,
                        w,
                        body_h,
                        ox,
                        oy,
                    );
                }
                Tab::Quick => match &qsub {
                    QuickSub::Main => draw_quick_main(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        &prefs,
                        quick_focus,
                        w,
                        ox,
                    ),
                    QuickSub::SettingsHub => draw_settings_hub(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        &prefs,
                        &lock_ui,
                        sub_focus,
                        w,
                        ox,
                    ),
                    QuickSub::WifiList => draw_wifi_list(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        wifi_scroll,
                        sub_focus,
                        w,
                        body_h,
                        ox,
                    ),
                    QuickSub::WifiPass(ssid) => draw_wifi_pass(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        ssid,
                        &wifi_pass,
                        w,
                        ox,
                    ),
                    QuickSub::BtList => draw_bt_list(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        sub_focus,
                        w,
                        body_h,
                        ox,
                    ),
                    QuickSub::Themes => draw_themes_view(
                        &mut canvas,
                        &mut fonts,
                        &th,
                        &prefs,
                        sub_focus,
                        theme_scroll,
                        w,
                        ox,
                    ),
                    QuickSub::Customize => draw_customize_view(
                        &mut canvas,
                        &mut fonts,
                        &th,
                        &prefs,
                        sub_focus,
                        theme_scroll,
                        w,
                        ox,
                    ),
                    QuickSub::HomeEdit => draw_home_edit_view(
                        &mut canvas,
                        &mut fonts,
                        &th,
                        &prefs,
                        &home_apps,
                        &home_edit,
                        w,
                        body_h,
                        ox,
                    ),
                    QuickSub::CoverPrefs => draw_cover_prefs_view(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        &prefs,
                        sub_focus,
                        w,
                        ox,
                    ),
                    QuickSub::TimeRegion => draw_time_region_view(
                        &mut canvas,
                        &mut fonts,
                        &snap,
                        &th,
                        &prefs,
                        &time_ui,
                        sub_focus,
                        w,
                        ox,
                    ),
                    QuickSub::Cellular => draw_cellular_view(
                        &mut canvas,
                        &mut fonts,
                        &th,
                        &cell_ui,
                        sub_focus,
                        w,
                        ox,
                    ),
                    QuickSub::Security => draw_security_view(
                        &mut canvas,
                        &mut fonts,
                        &th,
                        &prefs,
                        &lock_ui,
                        sub_focus,
                        w,
                        ox,
                    ),
                },
                Tab::Phone => {
                    if call_ui.sync_with(&snap.active_call) {
                        call_history = load_call_history();
                    }
                    if let Some(ref call) = snap.active_call {
                        phone_history_open = false;
                        draw_active_call(
                            &mut canvas,
                            &mut fonts,
                            &snap,
                            &th,
                            call,
                            &call_ui,
                            w,
                            body_h,
                            ox,
                        );
                    } else if phone_history_open {
                        draw_call_history(
                            &mut canvas,
                            &mut fonts,
                            &th,
                            &call_history,
                            history_focus,
                            history_scroll,
                            w,
                            ox,
                        );
                    } else {
                        draw_dialer(
                            &mut canvas,
                            &mut fonts,
                            &snap,
                            &th,
                            &dial_num,
                            dial_focus,
                            w,
                            body_h,
                            ox,
                        );
                    }
                }
                Tab::System => draw_system(
                    &mut canvas,
                    &mut fonts,
                    &snap,
                    &th,
                    &prefs,
                    &time_ui,
                    sys_focus,
                    power_confirm,
                    w,
                    ox,
                ),
                Tab::Tasks => draw_tasks(
                    &mut canvas,
                    &mut fonts,
                    &snap,
                    &th,
                    &tasks,
                    task_focus,
                    task_col,
                    w,
                    body_h,
                    ox,
                ),
            }

            // Gliding D-pad focus ring
            if let Some(fr) = anim.focus_rect {
                let fx = fr.x + ox;
                let fy = fr.y + oy;
                if fx + fr.w > 0.0 && fx < w && fy + fr.h > 0.0 && fy < body_h {
                    canvas.stroke_rrect(
                        fx,
                        fy,
                        fr.w,
                        fr.h,
                        th.radius,
                        if th.is_light { 3.0 } else { 2.5 },
                        th.accent,
                    );
                }
            }

            // Tap/press highlight pulse
            if let Some((tr, alpha)) = anim.tap_flash {
                let a = (alpha * 72.0).clamp(0.0, 90.0) as u8;
                canvas.fill_rrect(
                    tr.x + ox,
                    tr.y + oy,
                    tr.w,
                    tr.h,
                    th.radius,
                    Rgba(th.accent.0, th.accent.1, th.accent.2, a),
                );
            }

            draw_bottom_nav(&mut canvas, &mut fonts, tab, &th, anim.nav_x, w, body_h, nav_h);
            }
            win.present(&canvas);
            if let Some(old_pid) = deferred_old_pid.take() {
                write_pid("/tmp/cat-s22flip-shell.pid");
                kill_pid(old_pid);
            } else if read_pid("/tmp/cat-s22flip-shell.pid") != Some(std::process::id()) {
                write_pid("/tmp/cat-s22flip-shell.pid");
            }
        }
    }
    set_input_mode_req("abc");
}

fn sync_input_mode(tab: Tab, qsub: &QuickSub) {
    let tab_name = match tab {
        Tab::Home => "home",
        Tab::Quick => "quick",
        Tab::Phone => "phone",
        Tab::System => "system",
        Tab::Tasks => "tasks",
    };
    let _ = std::fs::write("/tmp/cat-s22flip-shell.tab", format!("{}\n", tab_name));
    if tab == Tab::Phone || matches!(qsub, QuickSub::Cellular) {
        set_input_mode_req("dial");
    } else if matches!(qsub, QuickSub::WifiPass(_)) {
        set_input_mode_req("abc");
    } else {
        set_input_mode_req("abc");
    }
}

fn home_shortcut_index(c: char) -> Option<usize> {
    match c.to_ascii_lowercase() {
        '1' | '.' | ',' => Some(0),
        '2' | 'a' | 'b' | 'c' => Some(1),
        '3' | 'd' | 'e' | 'f' => Some(2),
        '4' | 'g' | 'h' | 'i' => Some(3),
        '5' | 'j' | 'k' | 'l' => Some(4),
        '6' | 'm' | 'n' | 'o' => Some(5),
        '7' | 'p' | 'q' | 'r' | 's' => Some(6),
        '8' | 't' | 'u' | 'v' => Some(7),
        '9' | 'w' | 'x' | 'y' | 'z' => Some(8),
        '*' => Some(9),
        '0' | ' ' => Some(10),
        '#' => Some(11),
        _ => None,
    }
}

fn dial_char_from_key(c: char) -> Option<char> {
    match c.to_ascii_lowercase() {
        '0'..='9' | '*' | '#' | '+' => Some(c),
        '.' | ',' => Some('1'),
        'a' | 'b' | 'c' => Some('2'),
        'd' | 'e' | 'f' => Some('3'),
        'g' | 'h' | 'i' => Some('4'),
        'j' | 'k' | 'l' => Some('5'),
        'm' | 'n' | 'o' => Some('6'),
        'p' | 'q' | 'r' | 's' => Some('7'),
        't' | 'u' | 'v' => Some('8'),
        'w' | 'x' | 'y' | 'z' => Some('9'),
        ' ' => Some('0'),
        _ => None,
    }
}

fn home_tile_rect(idx: usize, cols: usize, rows: usize, w: f32, body_h: f32) -> RectF {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let row = idx / cols;
    let col = idx % cols;
    let pad_x = if cols == 1 { 26.0 } else if cols >= 4 { 8.0 } else { 12.0 };
    let gap = if cols == 1 { 0.0 } else if cols >= 4 { 5.0 } else { 7.0 };
    let tile_w = (w - pad_x * 2.0 - gap * (cols.saturating_sub(1) as f32)) / (cols as f32);
    let grid_top = 110.0;
    let grid_bot = body_h - 14.0;
    let avail_h = (grid_bot - grid_top - gap * (rows.saturating_sub(1) as f32)).max(60.0);
    let tile_h = avail_h / (rows as f32);
    RectF {
        x: pad_x + (col as f32) * (tile_w + gap),
        y: grid_top + (row as f32) * (tile_h + gap),
        w: tile_w,
        h: tile_h,
    }
}

fn dial_key_rect(idx: usize, w: f32, body_h: f32) -> RectF {
    let pad_top = 148.0;
    let gap = 8.0;
    let kw = (w - 32.0 - gap * 2.0) / 3.0;
    let kh = ((body_h - pad_top - 78.0 - gap * 3.0) / 4.0).clamp(52.0, 68.0);
    if idx < 12 {
        let r = idx / 3;
        let c = idx % 3;
        RectF {
            x: 16.0 + c as f32 * (kw + gap),
            y: pad_top + r as f32 * (kh + gap),
            w: kw,
            h: kh,
        }
    } else {
        let act_y = pad_top + 4.0 * (kh + gap) + 4.0;
        let act_h = 54.0;
        let del_w = (w - 48.0) * 0.27;
        let call_w = (w - 48.0) * 0.48;
        let end_w = (w - 48.0) * 0.25;
        match idx {
            12 => RectF { x: 16.0, y: act_y, w: del_w, h: act_h },
            13 => RectF { x: 24.0 + del_w, y: act_y, w: call_w, h: act_h },
            _ => RectF { x: 32.0 + del_w + call_w, y: act_y, w: end_w, h: act_h },
        }
    }
}

fn quick_item_rect(idx: usize, w: f32) -> RectF {
    let cw = (w - 42.0) / 2.0;
    match idx {
        0 => RectF { x: 16.0, y: 49.0, w: w - 32.0, h: 24.0 },   // Brightness
        1 => RectF { x: 16.0, y: 100.0, w: w - 32.0, h: 24.0 },  // Volume
        2 => RectF { x: 16.0, y: 148.0, w: w - 32.0, h: 32.0 },  // Audio Output
        3 => RectF { x: 16.0, y: 192.0, w: cw, h: 74.0 },        // Wi-Fi
        4 => RectF { x: 26.0 + cw, y: 192.0, w: cw, h: 74.0 },   // Bluetooth
        5 => RectF { x: 16.0, y: 274.0, w: cw, h: 48.0 },        // Flashlight
        6 => RectF { x: 26.0 + cw, y: 274.0, w: cw, h: 48.0 },   // Keys Light
        7 => RectF { x: 16.0, y: 330.0, w: cw, h: 46.0 },        // Auto-Rotate
        8 => RectF { x: 26.0 + cw, y: 330.0, w: cw, h: 46.0 },   // Manual Rotate
        9 => RectF { x: 16.0, y: 384.0, w: cw, h: 46.0 },        // Performance
        10 => RectF { x: 26.0 + cw, y: 384.0, w: cw, h: 46.0 },  // Mode (Ring/Vib/Silent)
        11 => RectF { x: 16.0, y: 438.0, w: cw, h: 42.0 },       // Mobile Data
        12 => RectF { x: 26.0 + cw, y: 438.0, w: cw, h: 42.0 },  // Themes >
        13 => RectF { x: 16.0, y: 488.0, w: cw, h: 42.0 },       // Outer Screen >
        _ => RectF { x: 26.0 + cw, y: 488.0, w: cw, h: 42.0 },   // SIM & Cell >
    }
}

fn shade_alerts_height(notifs_len: usize) -> f32 {
    if notifs_len == 0 {
        return 84.0;
    }
    let rows = notifs_len.min(6) as f32;
    (52.0 + rows * 54.0).max(110.0)
}

fn shade_content_height(notifs_len: usize) -> f32 {
    452.0 + shade_alerts_height(notifs_len) + 18.0
}

fn shade_item_rect(idx: usize, w: f32, notifs_len: usize) -> RectF {
    let cw = (w - 42.0) / 2.0;
    let cw3 = (w - 48.0) / 3.0;
    match idx {
        0 => RectF { x: 16.0, y: 58.0, w: w - 32.0, h: 28.0 },               // Brightness
        1 => RectF { x: 16.0, y: 112.0, w: w - 32.0, h: 28.0 },              // Volume
        2 => RectF { x: 16.0, y: 164.0, w: w - 32.0, h: 36.0 },              // Audio Output
        3 => RectF { x: 16.0, y: 212.0, w: cw3, h: 66.0 },                   // Wi-Fi
        4 => RectF { x: 24.0 + cw3, y: 212.0, w: cw3, h: 66.0 },             // Mobile Data
        5 => RectF { x: 32.0 + cw3 * 2.0, y: 212.0, w: cw3, h: 66.0 },       // Bluetooth
        6 => RectF { x: 16.0, y: 288.0, w: cw, h: 46.0 },                    // Flashlight
        7 => RectF { x: 26.0 + cw, y: 288.0, w: cw, h: 46.0 },               // Keys Light
        8 => RectF { x: 16.0, y: 342.0, w: cw, h: 46.0 },                    // Auto-Rot
        9 => RectF { x: 26.0 + cw, y: 342.0, w: cw, h: 46.0 },               // Rotate
        10 => RectF { x: 16.0, y: 396.0, w: cw, h: 46.0 },                   // Performance
        11 => RectF { x: 26.0 + cw, y: 396.0, w: cw, h: 46.0 },              // Mode
        _ => RectF { x: 16.0, y: 452.0, w: w - 32.0, h: shade_alerts_height(notifs_len) }, // Full Alerts
    }
}

fn ensure_shade_focus_visible(focus: usize, w: f32, view_h: f32, notifs_len: usize, scroll: &mut f32) {
    let r = shade_item_rect(focus, w, notifs_len);
    let max_sc = (shade_content_height(notifs_len) - view_h).max(0.0);
    if focus == 0 {
        *scroll = 0.0;
    } else if focus >= 12 {
        // Scroll comfortably down so the full Notifications panel is visible
        *scroll = max_sc;
    } else {
        if r.y - 24.0 < *scroll {
            *scroll = (r.y - 24.0).max(0.0);
        } else if r.y + r.h + 16.0 > *scroll + view_h {
            *scroll = (r.y + r.h + 16.0 - view_h).min(max_sc);
        }
    }
    *scroll = scroll.clamp(0.0, max_sc);
}

#[allow(clippy::too_many_arguments)]
fn current_focus_rect(
    tab: Tab,
    qsub: &QuickSub,
    prefs: &Prefs,
    home_focus: usize,
    home_edit: &HomeEditUi,
    home_app_count: usize,
    quick_focus: usize,
    sub_focus: usize,
    theme_scroll: usize,
    time_ui: &TimeUiState,
    dial_focus: Option<usize>,
    phone_history_open: bool,
    history_focus: usize,
    history_scroll: usize,
    history_len: usize,
    sys_focus: usize,
    task_focus: usize,
    task_col: usize,
    task_count: usize,
    w: f32,
    body_h: f32,
) -> Option<RectF> {
    match tab {
        Tab::Home => {
            let (cols, rows) = prefs.home_grid_dims();
            match home_focus {
                HOME_FOC_FLASH => Some(RectF { x: w - 118.0, y: 16.0, w: 94.0, h: 36.0 }),
                HOME_FOC_ALERTS => Some(RectF { x: w - 118.0, y: 58.0, w: 94.0, h: 34.0 }),
                i => Some(home_tile_rect(i.min((cols * rows).saturating_sub(1)), cols, rows, w, body_h)),
            }
        }
        Tab::Quick => match qsub {
            QuickSub::Main => Some(quick_item_rect(quick_focus, w)),
            QuickSub::SettingsHub => {
                let row = sub_focus.min(9);
                Some(RectF {
                    x: 16.0,
                    y: 54.0 + (row as f32) * 47.0,
                    w: w - 32.0,
                    h: 42.0,
                })
            }
            QuickSub::Themes => {
                let row = sub_focus.saturating_sub(theme_scroll).min(6);
                Some(RectF {
                    x: 16.0,
                    y: 66.0 + (row as f32) * 58.0,
                    w: w - 32.0,
                    h: 52.0,
                })
            }
            QuickSub::Customize => {
                let row = sub_focus.saturating_sub(theme_scroll).min(6);
                Some(RectF {
                    x: 16.0,
                    y: 74.0 + (row as f32) * 56.0,
                    w: w - 32.0,
                    h: 50.0,
                })
            }
            QuickSub::HomeEdit => {
                let total = if home_edit.add_mode {
                    home_edit.sys_apps.len()
                } else {
                    home_app_count
                };
                if total == 0 {
                    None
                } else {
                    let vis = home_edit.row_focus.saturating_sub(home_edit.scroll).min(5);
                    let ry = 104.0 + (vis as f32) * 60.0;
                    if home_edit.add_mode {
                        Some(RectF { x: 16.0, y: ry, w: w - 32.0, h: 54.0 })
                    } else {
                        match home_edit.col_focus {
                            1 => Some(RectF { x: w - 154.0, y: ry + 11.0, w: 38.0, h: 32.0 }),
                            2 => Some(RectF { x: w - 110.0, y: ry + 11.0, w: 38.0, h: 32.0 }),
                            3 => Some(RectF { x: w - 66.0, y: ry + 11.0, w: 42.0, h: 32.0 }),
                            _ => Some(RectF { x: 16.0, y: ry, w: w - 32.0, h: 54.0 }),
                        }
                    }
                }
            }
            QuickSub::WifiList | QuickSub::BtList => {
                // 0 = Radio ON/OFF pill, 1 = Scan pill, 2+ = Network/Device row
                let bw = (w - 42.0) * 0.5;
                if sub_focus == 0 {
                    Some(RectF { x: 16.0, y: 58.0, w: bw, h: 36.0 })
                } else if sub_focus == 1 {
                    Some(RectF { x: 26.0 + bw, y: 58.0, w: bw, h: 36.0 })
                } else {
                    let row_h = 52.0;
                    let y = 114.0 + ((sub_focus - 2).min(6) as f32) * (row_h + 6.0);
                    Some(RectF { x: 16.0, y, w: w - 32.0, h: row_h })
                }
            }
            QuickSub::WifiPass(_) => None,
            QuickSub::CoverPrefs => {
                let y = match sub_focus.min(4) {
                    0 => 196.0,
                    1 => 254.0,
                    2 => 312.0,
                    3 => 370.0,
                    _ => 436.0,
                };
                Some(RectF { x: 16.0, y, w: w - 32.0, h: 48.0 })
            }
            QuickSub::TimeRegion => {
                let cw = (w - 42.0) * 0.5;
                match sub_focus {
                    0 => Some(RectF { x: 16.0, y: 58.0, w: cw, h: 40.0 }),
                    1 => Some(RectF { x: 26.0 + cw, y: 58.0, w: cw, h: 40.0 }),
                    2 => Some(RectF { x: 16.0, y: 104.0, w: cw, h: 38.0 }),
                    3 => Some(RectF { x: 26.0 + cw, y: 104.0, w: cw, h: 38.0 }),
                    _ => {
                        if time_ui.auto_ntp {
                            let idx = sub_focus - 4;
                            let vis = idx.saturating_sub(time_ui.tz_scroll).min(5);
                            Some(RectF {
                                x: 16.0,
                                y: 170.0 + (vis as f32) * 50.0,
                                w: w - 32.0,
                                h: 44.0,
                            })
                        } else {
                            let row = (sub_focus - 4).min(6);
                            let y = if row == 6 {
                                448.0
                            } else {
                                156.0 + (row as f32) * 47.0
                            };
                            Some(RectF { x: 16.0, y, w: w - 32.0, h: 41.0 })
                        }
                    }
                }
            }
            QuickSub::Cellular => {
                let cw = (w - 42.0) * 0.5;
                match sub_focus.min(5) {
                    0 => Some(RectF { x: 16.0, y: 204.0, w: cw, h: 44.0 }),
                    1 => Some(RectF { x: 26.0 + cw, y: 204.0, w: cw, h: 44.0 }),
                    2 => Some(RectF { x: 16.0, y: 256.0, w: w - 32.0, h: 44.0 }),
                    3 => Some(RectF { x: 16.0, y: 308.0, w: w - 32.0, h: 44.0 }),
                    4 => Some(RectF { x: 16.0, y: 360.0, w: w - 32.0, h: 44.0 }),
                    _ => Some(RectF { x: 16.0, y: 412.0, w: w - 32.0, h: 44.0 }),
                }
            }
            QuickSub::Security => {
                let row = sub_focus.min(5);
                Some(RectF {
                    x: 16.0,
                    y: 132.0 + (row as f32) * 52.0,
                    w: w - 32.0,
                    h: 46.0,
                })
            }
        },
        Tab::Phone => {
            if phone_history_open {
                if history_len == 0 {
                    None
                } else {
                    let row = history_focus.saturating_sub(history_scroll).min(6);
                    Some(RectF {
                        x: 16.0,
                        y: 74.0 + (row as f32) * 58.0,
                        w: w - 32.0,
                        h: 52.0,
                    })
                }
            } else {
                dial_focus.map(|i| {
                    let mod_w = (w - 344.0).max(96.0);
                    if i == 15 {
                        RectF { x: w - 90.0, y: 12.0, w: 74.0, h: 32.0 }
                    } else if i == 16 {
                        RectF { x: w - 188.0, y: 12.0, w: 92.0, h: 32.0 }
                    } else if i == 17 {
                        RectF { x: 22.0 + mod_w, y: 12.0, w: 94.0, h: 32.0 }
                    } else {
                        dial_key_rect(i, w, body_h)
                    }
                })
            }
        }
        Tab::System => {
            let cw = (w - 42.0) * 0.5;
            match sys_focus.min(7) {
                0 => Some(RectF { x: 16.0, y: 188.0, w: cw, h: 40.0 }),
                1 => Some(RectF { x: 26.0 + cw, y: 188.0, w: cw, h: 40.0 }),
                2 => Some(RectF { x: 16.0, y: 233.0, w: w - 32.0, h: 40.0 }),
                3 => Some(RectF { x: 16.0, y: 278.0, w: w - 32.0, h: 40.0 }),
                4 => Some(RectF { x: 16.0, y: 323.0, w: w - 32.0, h: 40.0 }),
                5 => Some(RectF { x: 16.0, y: 370.0, w: w - 32.0, h: 40.0 }),
                6 => Some(RectF { x: 16.0, y: 415.0, w: w - 32.0, h: 40.0 }),
                _ => Some(RectF { x: 16.0, y: 460.0, w: w - 32.0, h: 40.0 }),
            }
        }
        Tab::Tasks => {
            let vis = task_count.min(6);
            if vis == 0 {
                None
            } else if task_focus >= vis {
                // Close All header button
                Some(RectF { x: w - 122.0, y: 10.0, w: 106.0, h: 38.0 })
            } else if task_col == 1 {
                // Red X close button on the selected row
                Some(RectF {
                    x: w - 72.0,
                    y: 108.0 + (task_focus as f32) * 62.0 + 10.0,
                    w: 44.0,
                    h: 34.0,
                })
            } else {
                Some(RectF {
                    x: 16.0,
                    y: 108.0 + (task_focus as f32) * 62.0,
                    w: w - 32.0,
                    h: 54.0,
                })
            }
        }
    }
}

fn apply_slider(state: &Arc<Mutex<SysState>>, kind: &str, x: f32, r: RectF) {
    let frac = ((x - r.x) / r.w).clamp(0.0, 1.0);
    if kind == "bl" {
        let max_v = state.lock().unwrap().brightness_max.max(255);
        let v = 20 + ((frac * (max_v - 20) as f32).round() as i32);
        state.lock().unwrap().brightness = v;
        set_brightness(v, max_v);
    } else {
        let pct = (frac * 100.0).round() as i32;
        state.lock().unwrap().volume_pct = pct;
        set_volume(pct);
    }
}

/// Returns `true` when staying inside `ui_shell` (tab switch), `false` when launching an external app.
fn activate_home_app(
    app: &HomeApp,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    prefs: &Prefs,
    anim: &mut UiAnim,
) -> bool {
    haptic_if(prefs.haptics, 28);
    ui_sound_if(prefs.ui_sounds, 1);
    let ex = app.exec.trim();
    if ex == "tab:phone" {
        *tab = Tab::Phone;
        *qsub = QuickSub::Main;
        anim.trigger_slide(1.0, prefs.animations);
        return true;
    }
    if ex == "tab:settings" {
        *tab = Tab::Quick;
        *qsub = QuickSub::SettingsHub;
        *sub_focus = 0;
        anim.trigger_slide(1.0, prefs.animations);
        return true;
    }
    if let Some(flag) = ex.strip_prefix("shell:") {
        let app_id = match flag {
            "--camera" => "cat-s22flip-camera",
            "--messages" => "cat-s22flip-messages",
            "--maps" => "cat-s22flip-maps",
            "--files" => "cat-s22flip-files",
            "--gallery" => "cat-s22flip-gallery",
            "--clock" => "cat-s22flip-clock",
            "--contacts" => "cat-s22flip-contacts",
            "--notes" => "cat-s22flip-notes",
            "--recorder" => "cat-s22flip-recorder",
            "--sensors" => "cat-s22flip-sensors",
            "--calc" => "cat-s22flip-calc",
            "--j2me" => "cat-s22flip-j2me",
            "--terminal" => "cat-s22flip-terminal",
            "--apps" => "cat-s22flip-apps",
            "--notifs" => "cat-s22flip-notifs",
            _ => "cat-s22flip-shell",
        };
        sway_launch_or_focus(app_id, "/usr/local/bin/cat-s22flip-shell", &[flag]);
        return false;
    }
    if let Some(rest) = ex.strip_prefix("bin:") {
        if let Some((aid, path)) = rest.split_once('|') {
            sway_launch_or_focus(aid, path, &[]);
            return false;
        }
    }
    let cmd = ex.strip_prefix("cmd:").unwrap_or(ex);
    if !cmd.is_empty() {
        launch_detached("/bin/sh", &["-c", cmd]);
    }
    false
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn handle_quick_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    quick_focus: &mut usize,
    sub_focus: &mut usize,
    wifi_scroll: &mut usize,
    theme_scroll: &mut usize,
    cell_ui: &mut CellUiState,
    prefs: &mut Prefs,
    anim: &mut UiAnim,
) {
    // Audio output 3-way pills (y: 144..184)
    if y >= 144.0 && y <= 184.0 {
        *quick_focus = 2;
        let pw = (w - 48.0) / 3.0;
        let port = if x < 16.0 + pw {
            "Speaker"
        } else if x < 24.0 + pw * 2.0 {
            "Earpiece"
        } else {
            "Headset"
        };
        set_audio_port(Arc::clone(state), port);
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        return;
    }

    let r_wifi = quick_item_rect(3, w);
    let r_bt = quick_item_rect(4, w);
    let r_torch = quick_item_rect(5, w);
    let r_kbd = quick_item_rect(6, w);
    let r_autorot = quick_item_rect(7, w);
    let r_rot = quick_item_rect(8, w);
    let r_perf = quick_item_rect(9, w);
    let r_prof = quick_item_rect(10, w);
    let r_data = quick_item_rect(11, w);
    let r_themes = quick_item_rect(12, w);
    let r_cover = quick_item_rect(13, w);
    let r_cell = quick_item_rect(14, w);

    if r_wifi.contains(x, y) {
        *quick_focus = 3;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_wifi, prefs.animations);
        if y < r_wifi.y + 42.0 {
            wifi_toggle(Arc::clone(state));
        } else {
            *wifi_scroll = 0;
            *sub_focus = 1;
            *qsub = QuickSub::WifiList;
            anim.trigger_slide(1.0, prefs.animations);
            wifi_scan(Arc::clone(state));
        }
    } else if r_bt.contains(x, y) {
        *quick_focus = 4;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_bt, prefs.animations);
        if y < r_bt.y + 42.0 {
            bt_toggle(Arc::clone(state));
        } else {
            *sub_focus = 1;
            *qsub = QuickSub::BtList;
            anim.trigger_slide(1.0, prefs.animations);
            bt_scan_start(Arc::clone(state));
        }
    } else if r_torch.contains(x, y) {
        *quick_focus = 5;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_torch, prefs.animations);
        toggle_torch(Arc::clone(state));
    } else if r_kbd.contains(x, y) {
        *quick_focus = 6;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_kbd, prefs.animations);
        toggle_kbd_bl(Arc::clone(state));
    } else if r_autorot.contains(x, y) {
        *quick_focus = 7;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_autorot, prefs.animations);
        toggle_auto_rotate(prefs);
    } else if r_rot.contains(x, y) {
        *quick_focus = 8;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_rot, prefs.animations);
        cycle_manual_rotation(prefs);
    } else if r_perf.contains(x, y) {
        *quick_focus = 9;
        haptic_if(prefs.haptics, 28);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_perf, prefs.animations);
        prefs.perf_mode = !prefs.perf_mode;
        prefs.save();
        set_perf_mode(prefs.perf_mode);
    } else if r_prof.contains(x, y) {
        *quick_focus = 10;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_prof, prefs.animations);
        prefs.sound_profile = (prefs.sound_profile + 1) % 3;
        prefs.save();
        apply_sound_profile(prefs.sound_profile);
    } else if r_data.contains(x, y) {
        *quick_focus = 11;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_data, prefs.animations);
        toggle_mobile_data(Arc::clone(state));
    } else if r_themes.contains(x, y) {
        *quick_focus = 12;
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        *sub_focus = ThemeId::ALL
            .iter()
            .position(|&t| t == prefs.theme)
            .unwrap_or(0);
        *theme_scroll = sub_focus.saturating_sub(2).min(ThemeId::ALL.len().saturating_sub(3));
        *qsub = QuickSub::Themes;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_cover.contains(x, y) {
        *quick_focus = 13;
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        *sub_focus = 0;
        *qsub = QuickSub::CoverPrefs;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_cell.contains(x, y) {
        *quick_focus = 14;
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        *cell_ui = CellUiState::refresh();
        *sub_focus = 0;
        *qsub = QuickSub::Cellular;
        anim.trigger_slide(1.0, prefs.animations);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_shade_tap(
    x: f32,
    cy: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    quick_shade: &mut bool,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    shade_focus: &mut usize,
    sub_focus: &mut usize,
    quick_notifs: &mut Vec<NotifItem>,
    quick_dnd: &mut bool,
    prefs: &mut Prefs,
    anim: &mut UiAnim,
) {
    // Top-right [Settings >] pill (y: 4..38)
    if cy <= 40.0 && x >= w - 122.0 {
        *quick_shade = false;
        *tab = Tab::Quick;
        *sub_focus = 0;
        *qsub = QuickSub::SettingsHub;
        anim.trigger_slide(1.0, prefs.animations);
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        return;
    }

    let nlen = quick_notifs.len();
    let r_aud = shade_item_rect(2, w, nlen);
    if r_aud.contains(x, cy) {
        *shade_focus = 2;
        let pw = (w - 48.0) / 3.0;
        let port = if x < 16.0 + pw {
            "Speaker"
        } else if x < 24.0 + pw * 2.0 {
            "Earpiece"
        } else {
            "Headset"
        };
        set_audio_port(Arc::clone(state), port);
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        return;
    }

    let r_wifi = shade_item_rect(3, w, nlen);
    let r_data = shade_item_rect(4, w, nlen);
    let r_bt = shade_item_rect(5, w, nlen);
    let r_torch = shade_item_rect(6, w, nlen);
    let r_kbd = shade_item_rect(7, w, nlen);
    let r_autorot = shade_item_rect(8, w, nlen);
    let r_rot = shade_item_rect(9, w, nlen);
    let r_perf = shade_item_rect(10, w, nlen);
    let r_prof = shade_item_rect(11, w, nlen);
    let r_alerts = shade_item_rect(12, w, nlen);

    if r_wifi.contains(x, cy) {
        *shade_focus = 3;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_wifi, prefs.animations);
        wifi_toggle(Arc::clone(state));
    } else if r_data.contains(x, cy) {
        *shade_focus = 4;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_data, prefs.animations);
        toggle_mobile_data(Arc::clone(state));
    } else if r_bt.contains(x, cy) {
        *shade_focus = 5;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_bt, prefs.animations);
        bt_toggle(Arc::clone(state));
    } else if r_torch.contains(x, cy) {
        *shade_focus = 6;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_torch, prefs.animations);
        toggle_torch(Arc::clone(state));
    } else if r_kbd.contains(x, cy) {
        *shade_focus = 7;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_kbd, prefs.animations);
        toggle_kbd_bl(Arc::clone(state));
    } else if r_autorot.contains(x, cy) {
        *shade_focus = 8;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_autorot, prefs.animations);
        toggle_auto_rotate(prefs);
    } else if r_rot.contains(x, cy) {
        *shade_focus = 9;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_rot, prefs.animations);
        cycle_manual_rotation(prefs);
    } else if r_perf.contains(x, cy) {
        *shade_focus = 10;
        haptic_if(prefs.haptics, 28);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_perf, prefs.animations);
        prefs.perf_mode = !prefs.perf_mode;
        prefs.save();
        set_perf_mode(prefs.perf_mode);
    } else if r_prof.contains(x, cy) {
        *shade_focus = 11;
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_prof, prefs.animations);
        prefs.sound_profile = (prefs.sound_profile + 1) % 3;
        prefs.save();
        apply_sound_profile(prefs.sound_profile);
    } else if r_alerts.contains(x, cy) {
        *shade_focus = 12;
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        if cy <= r_alerts.y + 38.0 {
            if x >= w - 186.0 && x < w - 126.0 {
                notif_toggle_dnd();
                *quick_dnd = notif_is_paused();
                return;
            } else if x >= w - 122.0 && x < w - 66.0 {
                notif_clear_all();
                quick_notifs.clear();
                return;
            }
        }
        *quick_shade = false;
        sway_launch_or_focus(
            "cat-s22flip-notifs",
            "/usr/local/bin/cat-s22flip-shell",
            &["--notifs"],
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_shade_key(
    act: KeyAction,
    w: f32,
    view_h: f32,
    state: &Arc<Mutex<SysState>>,
    quick_shade: &mut bool,
    shade_focus: &mut usize,
    shade_scroll: &mut f32,
    quick_alert_col: &mut usize,
    quick_notifs: &mut Vec<NotifItem>,
    quick_dnd: &mut bool,
    prefs: &mut Prefs,
) {
    let nlen = quick_notifs.len();
    match act {
        KeyAction::Back => {
            *quick_shade = false;
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
        }
        KeyAction::Up => {
            *shade_focus = match *shade_focus {
                0 => 12,
                1 => 0,
                2 => 1,
                3 | 4 | 5 => 2,
                6 => 3,
                7 => 5,
                8 => 6,
                9 => 7,
                10 => 8,
                11 => 9,
                _ => 10,
            };
            ensure_shade_focus_visible(*shade_focus, w, view_h, nlen, shade_scroll);
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Down => {
            *shade_focus = match *shade_focus {
                0 => 1,
                1 => 2,
                2 => 3,
                3 | 4 => 6,
                5 => 7,
                6 => 8,
                7 => 9,
                8 => 10,
                9 => 11,
                10 | 11 => 12,
                _ => 0,
            };
            ensure_shade_focus_visible(*shade_focus, w, view_h, nlen, shade_scroll);
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Left => match *shade_focus {
            0 => {
                let (v, mx) = {
                    let mut st = state.lock().unwrap();
                    st.brightness = (st.brightness - 20).max(8);
                    (st.brightness, st.brightness_max.max(255))
                };
                set_brightness(v, mx);
                haptic_if(prefs.haptics, 12);
            }
            1 => {
                let pct = {
                    let mut st = state.lock().unwrap();
                    st.volume_pct = (st.volume_pct - 5).max(0);
                    st.volume_pct
                };
                set_volume(pct);
                haptic_if(prefs.haptics, 12);
            }
            2 => {
                let next = match state.lock().unwrap().audio_port.as_str() {
                    "Earpiece" => "Speaker",
                    "Headset" => "Earpiece",
                    _ => "Headset",
                };
                set_audio_port(Arc::clone(state), next);
                haptic_if(prefs.haptics, 18);
            }
            3 => *shade_focus = 5,
            4 => *shade_focus = 3,
            5 => *shade_focus = 4,
            6 | 8 | 10 => *shade_focus += 1,
            7 | 9 | 11 => *shade_focus -= 1,
            12 => *quick_alert_col = (*quick_alert_col + 2) % 3,
            _ => {}
        },
        KeyAction::Right => match *shade_focus {
            0 => {
                let (v, mx) = {
                    let mut st = state.lock().unwrap();
                    let mx = st.brightness_max.max(255);
                    st.brightness = (st.brightness + 20).min(mx);
                    (st.brightness, mx)
                };
                set_brightness(v, mx);
                haptic_if(prefs.haptics, 12);
            }
            1 => {
                let pct = {
                    let mut st = state.lock().unwrap();
                    st.volume_pct = (st.volume_pct + 5).min(100);
                    st.volume_pct
                };
                set_volume(pct);
                haptic_if(prefs.haptics, 12);
            }
            2 => {
                let next = match state.lock().unwrap().audio_port.as_str() {
                    "Speaker" => "Earpiece",
                    "Earpiece" => "Headset",
                    _ => "Speaker",
                };
                set_audio_port(Arc::clone(state), next);
                haptic_if(prefs.haptics, 18);
            }
            3 => *shade_focus = 4,
            4 => *shade_focus = 5,
            5 => *shade_focus = 3,
            6 | 8 | 10 => *shade_focus += 1,
            7 | 9 | 11 => *shade_focus -= 1,
            12 => *quick_alert_col = (*quick_alert_col + 1) % 3,
            _ => {}
        },
        KeyAction::Enter => {
            haptic_if(prefs.haptics, 24);
            ui_sound_if(prefs.ui_sounds, 1);
            match *shade_focus {
                2 => {
                    let next = match state.lock().unwrap().audio_port.as_str() {
                        "Speaker" => "Earpiece",
                        "Earpiece" => "Headset",
                        _ => "Speaker",
                    };
                    set_audio_port(Arc::clone(state), next);
                }
                3 => wifi_toggle(Arc::clone(state)),
                4 => toggle_mobile_data(Arc::clone(state)),
                5 => bt_toggle(Arc::clone(state)),
                6 => toggle_torch(Arc::clone(state)),
                7 => toggle_kbd_bl(Arc::clone(state)),
                8 => toggle_auto_rotate(prefs),
                9 => cycle_manual_rotation(prefs),
                10 => {
                    prefs.perf_mode = !prefs.perf_mode;
                    prefs.save();
                    set_perf_mode(prefs.perf_mode);
                }
                11 => {
                    prefs.sound_profile = (prefs.sound_profile + 1) % 3;
                    prefs.save();
                    apply_sound_profile(prefs.sound_profile);
                }
                12 => match *quick_alert_col {
                    1 => {
                        notif_toggle_dnd();
                        *quick_dnd = notif_is_paused();
                    }
                    2 => {
                        notif_clear_all();
                        quick_notifs.clear();
                    }
                    _ => {
                        *quick_shade = false;
                        sway_launch_or_focus(
                            "cat-s22flip-notifs",
                            "/usr/local/bin/cat-s22flip-shell",
                            &["--notifs"],
                        );
                    }
                },
                _ => {}
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn activate_settings_hub_row(
    row: usize,
    state: &Arc<Mutex<SysState>>,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    wifi_scroll: &mut usize,
    theme_scroll: &mut usize,
    time_ui: &mut TimeUiState,
    cell_ui: &mut CellUiState,
    home_edit: &mut HomeEditUi,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    haptic_if(prefs.haptics, 22);
    ui_sound_if(prefs.ui_sounds, 1);
    match row {
        0 => {
            *sub_focus = ThemeId::ALL
                .iter()
                .position(|&t| t == prefs.theme)
                .unwrap_or(0);
            *theme_scroll = (*sub_focus / 7) * 7;
            *qsub = QuickSub::Themes;
            anim.trigger_slide(1.0, prefs.animations);
        }
        1 => {
            *sub_focus = 0;
            *theme_scroll = 0;
            *qsub = QuickSub::Customize;
            anim.trigger_slide(1.0, prefs.animations);
        }
        2 => {
            home_edit.open(true);
            *qsub = QuickSub::HomeEdit;
            anim.trigger_slide(1.0, prefs.animations);
        }
        3 => {
            *wifi_scroll = 0;
            *sub_focus = 1;
            *qsub = QuickSub::WifiList;
            anim.trigger_slide(1.0, prefs.animations);
            wifi_scan(Arc::clone(state));
        }
        4 => {
            *sub_focus = 1;
            *qsub = QuickSub::BtList;
            anim.trigger_slide(1.0, prefs.animations);
            bt_scan_start(Arc::clone(state));
        }
        5 => {
            *cell_ui = CellUiState::refresh();
            *sub_focus = 0;
            *qsub = QuickSub::Cellular;
            anim.trigger_slide(1.0, prefs.animations);
        }
        6 => {
            *sub_focus = 0;
            *qsub = QuickSub::CoverPrefs;
            anim.trigger_slide(1.0, prefs.animations);
        }
        7 => {
            *time_ui = TimeUiState::refresh();
            *sub_focus = 0;
            *qsub = QuickSub::TimeRegion;
            anim.trigger_slide(1.0, prefs.animations);
        }
        8 => {
            *sub_focus = 0;
            *qsub = QuickSub::Security;
            anim.trigger_slide(1.0, prefs.animations);
        }
        _ => {
            *tab = Tab::System;
            *qsub = QuickSub::Main;
            anim.trigger_slide(1.0, prefs.animations);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_settings_hub_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    wifi_scroll: &mut usize,
    theme_scroll: &mut usize,
    time_ui: &mut TimeUiState,
    cell_ui: &mut CellUiState,
    home_edit: &mut HomeEditUi,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    if y <= 50.0 && x < 106.0 {
        haptic_if(prefs.haptics, 18);
        ui_sound_if(prefs.ui_sounds, 2);
        *tab = Tab::Home;
        *qsub = QuickSub::Main;
        anim.trigger_slide(-1.0, prefs.animations);
        return;
    }
    for row in 0..10 {
        let r = RectF {
            x: 16.0,
            y: 54.0 + (row as f32) * 47.0,
            w: w - 32.0,
            h: 42.0,
        };
        if r.contains(x, y) {
            *sub_focus = row;
            anim.trigger_flash(r, prefs.animations);
            activate_settings_hub_row(
                row,
                state,
                tab,
                qsub,
                sub_focus,
                wifi_scroll,
                theme_scroll,
                time_ui,
                cell_ui,
                home_edit,
                prefs,
                anim,
            );
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_quick_key(
    act: KeyAction,
    state: &Arc<Mutex<SysState>>,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    quick_focus: &mut usize,
    sub_focus: &mut usize,
    wifi_pass: &mut String,
    wifi_scroll: &mut usize,
    theme_scroll: &mut usize,
    time_ui: &mut TimeUiState,
    cell_ui: &mut CellUiState,
    home_apps: &mut Vec<HomeApp>,
    home_edit: &mut HomeEditUi,
    lock_ui: &mut LockUiState,
    prefs: &mut Prefs,
    anim: &mut UiAnim,
) {
    match qsub.clone() {
        QuickSub::Main => match act {
            KeyAction::Back => {
                *tab = Tab::Home;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
                ui_sound_if(prefs.ui_sounds, 2);
            }
            KeyAction::Up => {
                *quick_focus = match *quick_focus {
                    0 => 13,
                    1 => 0,
                    2 => 1,
                    3 | 4 => 2,
                    5 => 3,
                    6 => 4,
                    7 => 5,
                    8 => 6,
                    9 => 7,
                    10 => 8,
                    11 => 9,
                    12 => 10,
                    13 => 11,
                    _ => 12,
                };
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Down => {
                *quick_focus = match *quick_focus {
                    0 => 1,
                    1 => 2,
                    2 => 3,
                    3 => 5,
                    4 => 6,
                    5 => 7,
                    6 => 8,
                    7 => 9,
                    8 => 10,
                    9 => 11,
                    10 => 12,
                    11 => 13,
                    12 => 14,
                    _ => 0,
                };
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Left => match *quick_focus {
                0 => {
                    let (v, mx) = {
                        let mut st = state.lock().unwrap();
                        st.brightness = (st.brightness - 20).max(8);
                        (st.brightness, st.brightness_max.max(255))
                    };
                    set_brightness(v, mx);
                    haptic_if(prefs.haptics, 12);
                }
                1 => {
                    let pct = {
                        let mut st = state.lock().unwrap();
                        st.volume_pct = (st.volume_pct - 5).max(0);
                        st.volume_pct
                    };
                    set_volume(pct);
                    haptic_if(prefs.haptics, 12);
                }
                2 => {
                    let next = match state.lock().unwrap().audio_port.as_str() {
                        "Earpiece" => "Speaker",
                        "Headset" => "Earpiece",
                        _ => "Headset",
                    };
                    set_audio_port(Arc::clone(state), next);
                    haptic_if(prefs.haptics, 18);
                }
                3 | 5 | 7 | 9 | 11 | 13 => *quick_focus += 1,
                4 | 6 | 8 | 10 | 12 | 14 => *quick_focus -= 1,
                _ => {}
            },
            KeyAction::Right => match *quick_focus {
                0 => {
                    let (v, mx) = {
                        let mut st = state.lock().unwrap();
                        let mx = st.brightness_max.max(255);
                        st.brightness = (st.brightness + 20).min(mx);
                        (st.brightness, mx)
                    };
                    set_brightness(v, mx);
                    haptic_if(prefs.haptics, 12);
                }
                1 => {
                    let pct = {
                        let mut st = state.lock().unwrap();
                        st.volume_pct = (st.volume_pct + 5).min(100);
                        st.volume_pct
                    };
                    set_volume(pct);
                    haptic_if(prefs.haptics, 12);
                }
                2 => {
                    let next = match state.lock().unwrap().audio_port.as_str() {
                        "Speaker" => "Earpiece",
                        "Earpiece" => "Headset",
                        _ => "Speaker",
                    };
                    set_audio_port(Arc::clone(state), next);
                    haptic_if(prefs.haptics, 18);
                }
                3 | 5 | 7 | 9 | 11 | 13 => *quick_focus += 1,
                4 | 6 | 8 | 10 | 12 | 14 => *quick_focus -= 1,
                _ => {}
            },
            KeyAction::Enter => {
                haptic_if(prefs.haptics, 24);
                ui_sound_if(prefs.ui_sounds, 1);
                match *quick_focus {
                    2 => {
                        let next = match state.lock().unwrap().audio_port.as_str() {
                            "Speaker" => "Earpiece",
                            "Earpiece" => "Headset",
                            _ => "Speaker",
                        };
                        set_audio_port(Arc::clone(state), next);
                    }
                    3 => {
                        *wifi_scroll = 0;
                        *sub_focus = 1;
                        *qsub = QuickSub::WifiList;
                        anim.trigger_slide(1.0, prefs.animations);
                        wifi_scan(Arc::clone(state));
                    }
                    4 => {
                        *sub_focus = 1;
                        *qsub = QuickSub::BtList;
                        anim.trigger_slide(1.0, prefs.animations);
                        bt_scan_start(Arc::clone(state));
                    }
                    5 => toggle_torch(Arc::clone(state)),
                    6 => toggle_kbd_bl(Arc::clone(state)),
                    7 => toggle_auto_rotate(prefs),
                    8 => cycle_manual_rotation(prefs),
                    9 => {
                        prefs.perf_mode = !prefs.perf_mode;
                        prefs.save();
                        set_perf_mode(prefs.perf_mode);
                    }
                    10 => {
                        prefs.sound_profile = (prefs.sound_profile + 1) % 3;
                        prefs.save();
                        apply_sound_profile(prefs.sound_profile);
                    }
                    11 => toggle_mobile_data(Arc::clone(state)),
                    12 => {
                        *sub_focus = ThemeId::ALL
                            .iter()
                            .position(|&t| t == prefs.theme)
                            .unwrap_or(0);
                        *theme_scroll = sub_focus.saturating_sub(2).min(ThemeId::ALL.len().saturating_sub(3));
                        *qsub = QuickSub::Themes;
                        anim.trigger_slide(1.0, prefs.animations);
                    }
                    13 => {
                        *sub_focus = 0;
                        *qsub = QuickSub::CoverPrefs;
                        anim.trigger_slide(1.0, prefs.animations);
                    }
                    14 => {
                        *cell_ui = CellUiState::refresh();
                        *sub_focus = 0;
                        *qsub = QuickSub::Cellular;
                        anim.trigger_slide(1.0, prefs.animations);
                    }
                    _ => {}
                }
            }
            _ => {}
        },
        QuickSub::SettingsHub => match act {
            KeyAction::Back => {
                *tab = Tab::Home;
                *qsub = QuickSub::Main;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
                ui_sound_if(prefs.ui_sounds, 2);
            }
            KeyAction::Up => {
                *sub_focus = (*sub_focus + 9) % 10;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Down => {
                *sub_focus = (*sub_focus + 1) % 10;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Enter | KeyAction::Right => {
                activate_settings_hub_row(
                    *sub_focus,
                    state,
                    tab,
                    qsub,
                    sub_focus,
                    wifi_scroll,
                    theme_scroll,
                    time_ui,
                    cell_ui,
                    home_edit,
                    prefs,
                    anim,
                );
            }
            _ => {}
        },
        QuickSub::WifiList => {
            // sub_focus: 0 = Wi-Fi ON/OFF pill, 1 = Scan pill, 2+ = network list
            let nets = state.lock().unwrap().wifi_nets.clone();
            let visible = nets.len().saturating_sub(*wifi_scroll).min(6);
            match act {
                KeyAction::Back => {
                    *qsub = QuickSub::Main;
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
                KeyAction::Up => {
                    if *sub_focus == 2 {
                        if *wifi_scroll > 0 {
                            *wifi_scroll -= 1;
                        } else {
                            *sub_focus = 0;
                        }
                    } else if *sub_focus > 2 {
                        *sub_focus -= 1;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Down => {
                    if *sub_focus < 2 {
                        if visible > 0 {
                            *sub_focus = 2;
                        }
                    } else if (*sub_focus - 2) + 1 < visible {
                        *sub_focus += 1;
                    } else if *wifi_scroll + 6 < nets.len() {
                        *wifi_scroll += 1;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Left | KeyAction::Right => {
                    if *sub_focus <= 1 {
                        *sub_focus = 1 - *sub_focus;
                        haptic_if(prefs.haptics, 12);
                        ui_sound_if(prefs.ui_sounds, 0);
                    } else if act == KeyAction::Left {
                        *sub_focus = 0;
                    } else {
                        *sub_focus = 1;
                    }
                }
                KeyAction::Enter => {
                    haptic_if(prefs.haptics, 24);
                    ui_sound_if(prefs.ui_sounds, 1);
                    if *sub_focus == 0 {
                        wifi_toggle(Arc::clone(state));
                    } else if *sub_focus == 1 {
                        wifi_scan(Arc::clone(state));
                    } else if let Some(net) = nets.get(*wifi_scroll + (*sub_focus - 2)) {
                        if net.secure && !net.active {
                            wifi_pass.clear();
                            *qsub = QuickSub::WifiPass(net.ssid.clone());
                            anim.trigger_slide(1.0, prefs.animations);
                        } else {
                            wifi_connect(Arc::clone(state), net.ssid.clone(), String::new());
                        }
                    }
                }
                _ => {}
            }
        }
        QuickSub::WifiPass(ssid) => match act {
            KeyAction::Back => {
                *qsub = QuickSub::WifiList;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
            }
            KeyAction::Backspace => {
                wifi_pass.pop();
            }
            KeyAction::Enter => {
                haptic_if(prefs.haptics, 30);
                wifi_connect(Arc::clone(state), ssid, wifi_pass.clone());
                *qsub = QuickSub::WifiList;
            }
            KeyAction::SoftRight => {
                toggle_osk();
            }
            KeyAction::Char(c) => {
                if wifi_pass.len() < 64 {
                    wifi_pass.push(c);
                }
            }
            _ => {}
        },
        QuickSub::BtList => {
            // sub_focus: 0 = BT ON/OFF pill, 1 = Scan 8s pill, 2+ = discovered/paired devices
            let devs = state.lock().unwrap().bt_devs.clone();
            let vis = devs.len().min(6);
            match act {
                KeyAction::Back => {
                    *qsub = QuickSub::Main;
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
                KeyAction::Up => {
                    if *sub_focus == 2 {
                        *sub_focus = 0;
                    } else if *sub_focus > 2 {
                        *sub_focus -= 1;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Down => {
                    if *sub_focus < 2 {
                        if vis > 0 {
                            *sub_focus = 2;
                        }
                    } else if (*sub_focus - 2) + 1 < vis {
                        *sub_focus += 1;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Left | KeyAction::Right => {
                    if *sub_focus <= 1 {
                        *sub_focus = 1 - *sub_focus;
                    } else if act == KeyAction::Left {
                        *sub_focus = 0;
                    } else {
                        *sub_focus = 1;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Enter => {
                    haptic_if(prefs.haptics, 24);
                    ui_sound_if(prefs.ui_sounds, 1);
                    if *sub_focus == 0 {
                        bt_toggle(Arc::clone(state));
                    } else if *sub_focus == 1 {
                        bt_scan_start(Arc::clone(state));
                    } else if let Some(dev) = devs.get(*sub_focus - 2) {
                        bt_connect(Arc::clone(state), dev.mac.clone(), dev.name.clone());
                    }
                }
                _ => {}
            }
        }
        QuickSub::Themes => {
            let n = ThemeId::ALL.len();
            match act {
                KeyAction::Back => {
                    *sub_focus = 0;
                    *qsub = QuickSub::SettingsHub;
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
                KeyAction::Up => {
                    *sub_focus = if *sub_focus == 0 { n - 1 } else { *sub_focus - 1 };
                    *theme_scroll = (*sub_focus / 7) * 7;
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Down => {
                    *sub_focus = (*sub_focus + 1) % n;
                    *theme_scroll = (*sub_focus / 7) * 7;
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Left => {
                    *theme_scroll = theme_scroll.saturating_sub(7);
                    *sub_focus = *theme_scroll;
                    haptic_if(prefs.haptics, 14);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Right => {
                    if *theme_scroll + 7 < n {
                        *theme_scroll += 7;
                        *sub_focus = *theme_scroll;
                        haptic_if(prefs.haptics, 14);
                        ui_sound_if(prefs.ui_sounds, 0);
                    } else {
                        *sub_focus = 0;
                        *theme_scroll = 0;
                        *qsub = QuickSub::Customize;
                        anim.trigger_slide(1.0, prefs.animations);
                        haptic_if(prefs.haptics, 18);
                        ui_sound_if(prefs.ui_sounds, 1);
                    }
                }
                KeyAction::SoftRight | KeyAction::Tab => {
                    *sub_focus = 0;
                    *theme_scroll = 0;
                    *qsub = QuickSub::Customize;
                    anim.trigger_slide(1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 1);
                }
                KeyAction::Enter => {
                    if *sub_focus < n {
                        prefs.theme = ThemeId::ALL[*sub_focus];
                        prefs.save();
                        haptic_if(prefs.haptics, 25);
                        ui_sound_if(prefs.ui_sounds, 1);
                    }
                }
                _ => {}
            }
        }
        QuickSub::Customize => match act {
            KeyAction::Back => {
                *sub_focus = 1;
                *theme_scroll = 0;
                *qsub = QuickSub::SettingsHub;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
                ui_sound_if(prefs.ui_sounds, 2);
            }
            KeyAction::Up => {
                let i = (*sub_focus).min(15);
                *sub_focus = if i == 0 { 15 } else { i - 1 };
                if *sub_focus < *theme_scroll {
                    *theme_scroll = *sub_focus;
                } else if *sub_focus >= *theme_scroll + 7 {
                    *theme_scroll = (*sub_focus).saturating_sub(6);
                }
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Down => {
                let i = (*sub_focus).min(15);
                *sub_focus = (i + 1) % 16;
                if *sub_focus < *theme_scroll {
                    *theme_scroll = *sub_focus;
                } else if *sub_focus >= *theme_scroll + 7 {
                    *theme_scroll = (*sub_focus).saturating_sub(6);
                }
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Left => {
                let i = (*sub_focus).min(15);
                apply_customize_step(i, -1, prefs, anim);
                haptic_if(prefs.haptics, 18);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Right | KeyAction::Enter => {
                let i = (*sub_focus).min(15);
                apply_customize_step(i, 1, prefs, anim);
                haptic_if(prefs.haptics, 20);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            KeyAction::SoftRight | KeyAction::Tab => {
                prefs.reset_customization();
                prefs.save();
                haptic_if(prefs.haptics, 26);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            _ => {}
        },
        QuickSub::HomeEdit => {
            let total = if home_edit.add_mode {
                home_edit.sys_apps.len()
            } else {
                home_apps.len()
            };
            match act {
                KeyAction::Back => {
                    if home_edit.return_to_home {
                        *qsub = QuickSub::SettingsHub;
                        *sub_focus = 1;
                    } else {
                        *qsub = QuickSub::Themes;
                    }
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
                KeyAction::SoftLeft | KeyAction::SoftRight | KeyAction::Tab => {
                    home_edit.add_mode = !home_edit.add_mode;
                    home_edit.scroll = 0;
                    home_edit.row_focus = 0;
                    home_edit.col_focus = 0;
                    if home_edit.add_mode {
                        home_edit.sys_apps = scan_system_apps_for_home();
                    }
                    haptic_if(prefs.haptics, 16);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Up => {
                    if total > 0 {
                        if home_edit.row_focus > 0 {
                            home_edit.row_focus -= 1;
                        } else {
                            home_edit.row_focus = total - 1;
                        }
                        if home_edit.row_focus < home_edit.scroll {
                            home_edit.scroll = home_edit.row_focus;
                        } else if home_edit.row_focus >= home_edit.scroll + 6 {
                            home_edit.scroll = home_edit.row_focus.saturating_sub(5);
                        }
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Down => {
                    if total > 0 {
                        home_edit.row_focus = (home_edit.row_focus + 1) % total;
                        if home_edit.row_focus < home_edit.scroll {
                            home_edit.scroll = home_edit.row_focus;
                        } else if home_edit.row_focus >= home_edit.scroll + 6 {
                            home_edit.scroll = home_edit.row_focus.saturating_sub(5);
                        }
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Left => {
                    if home_edit.add_mode {
                        home_edit.add_mode = false;
                        home_edit.scroll = 0;
                        home_edit.row_focus = 0;
                        home_edit.col_focus = 0;
                    } else {
                        home_edit.col_focus = (home_edit.col_focus + 3) % 4;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Right => {
                    if home_edit.add_mode {
                        home_edit.add_mode = false;
                        home_edit.scroll = 0;
                        home_edit.row_focus = 0;
                        home_edit.col_focus = 0;
                    } else {
                        home_edit.col_focus = (home_edit.col_focus + 1) % 4;
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Enter => {
                    haptic_if(prefs.haptics, 24);
                    ui_sound_if(prefs.ui_sounds, 1);
                    if home_edit.add_mode {
                        if let Some(sys_app) = home_edit.sys_apps.get(home_edit.row_focus).cloned() {
                            if let Some(existing) = home_apps
                                .iter_mut()
                                .find(|a| a.id == sys_app.id || a.exec == sys_app.exec)
                            {
                                existing.hidden = false;
                                home_edit.msg = format!("Shown on Home: {}", existing.name);
                            } else {
                                home_edit.msg = format!("Added to Home: {}", sys_app.name);
                                home_apps.push(sys_app);
                            }
                            save_home_apps(home_apps);
                        }
                    } else if home_edit.row_focus < home_apps.len() {
                        let idx = home_edit.row_focus;
                        match home_edit.col_focus {
                            1 => {
                                if idx > 0 {
                                    home_apps.swap(idx, idx - 1);
                                    home_edit.row_focus -= 1;
                                    if home_edit.row_focus < home_edit.scroll {
                                        home_edit.scroll = home_edit.row_focus;
                                    }
                                    home_edit.msg = format!("Moved up: {}", home_apps[home_edit.row_focus].name);
                                    save_home_apps(home_apps);
                                }
                            }
                            2 => {
                                if idx + 1 < home_apps.len() {
                                    home_apps.swap(idx, idx + 1);
                                    home_edit.row_focus += 1;
                                    if home_edit.row_focus >= home_edit.scroll + 6 {
                                        home_edit.scroll = home_edit.row_focus.saturating_sub(5);
                                    }
                                    home_edit.msg = format!("Moved down: {}", home_apps[home_edit.row_focus].name);
                                    save_home_apps(home_apps);
                                }
                            }
                            3 => {
                                if !home_apps[idx].builtin {
                                    let rm = home_apps.remove(idx);
                mark_app_removed(&rm.id);
                                    home_edit.row_focus = home_edit.row_focus.min(home_apps.len().saturating_sub(1));
                                    home_edit.msg = format!("Removed: {}", rm.name);
                                    save_home_apps(home_apps);
                                } else {
                                    home_apps[idx].hidden = !home_apps[idx].hidden;
                                    home_edit.msg = format!(
                                        "{}: {}",
                                        if home_apps[idx].hidden { "Hidden" } else { "Visible" },
                                        home_apps[idx].name
                                    );
                                    save_home_apps(home_apps);
                                }
                            }
                            _ => {
                                home_apps[idx].hidden = !home_apps[idx].hidden;
                                home_edit.msg = format!(
                                    "{}: {}",
                                    if home_apps[idx].hidden { "Hidden" } else { "Visible" },
                                    home_apps[idx].name
                                );
                                save_home_apps(home_apps);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        QuickSub::CoverPrefs => match act {
            KeyAction::Back => {
                *qsub = QuickSub::Main;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
            }
            KeyAction::Up => {
                *sub_focus = (*sub_focus + 4) % 5;
                haptic_if(prefs.haptics, 12);
            }
            KeyAction::Down => {
                *sub_focus = (*sub_focus + 1) % 5;
                haptic_if(prefs.haptics, 12);
            }
            KeyAction::Left | KeyAction::Right | KeyAction::Enter => {
                haptic_if(prefs.haptics, 24);
                match *sub_focus {
                    0 => {
                        prefs.cover_theme = prefs.cover_theme.next();
                        prefs.save();
                    }
                    1 => {
                        prefs.cover_style = prefs.cover_style.next();
                        prefs.save();
                    }
                    2 => {
                        prefs.cycle_cover_secs();
                        prefs.save();
                    }
                    3 => {
                        prefs.cover_cam_preview = !prefs.cover_cam_preview;
                        prefs.save();
                    }
                    _ => {
                        launch_detached("/usr/local/bin/cat-s22flip-shell", &["--cover", "show"]);
                    }
                }
            }
            _ => {}
        },
        QuickSub::TimeRegion => {
            let max_items = if time_ui.auto_ntp {
                4 + TIMEZONES.len()
            } else {
                11
            };
            match act {
                KeyAction::Back => {
                    *tab = Tab::System;
                    *qsub = QuickSub::Main;
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
                KeyAction::Up => {
                    *sub_focus = if *sub_focus == 0 {
                        max_items - 1
                    } else {
                        *sub_focus - 1
                    };
                    if time_ui.auto_ntp && *sub_focus >= 4 {
                        let idx = *sub_focus - 4;
                        if idx < time_ui.tz_scroll {
                            time_ui.tz_scroll = idx;
                        } else if idx >= time_ui.tz_scroll + 6 {
                            time_ui.tz_scroll = idx.saturating_sub(5);
                        }
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Down => {
                    *sub_focus = (*sub_focus + 1) % max_items;
                    if time_ui.auto_ntp && *sub_focus >= 4 {
                        let idx = *sub_focus - 4;
                        if idx < time_ui.tz_scroll {
                            time_ui.tz_scroll = idx;
                        } else if idx >= time_ui.tz_scroll + 6 {
                            time_ui.tz_scroll = idx.saturating_sub(5);
                        }
                    }
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                KeyAction::Left => {
                    haptic_if(prefs.haptics, 14);
                    if *sub_focus <= 3 {
                        *sub_focus = match *sub_focus {
                            0 => 1,
                            1 => 0,
                            2 => 3,
                            _ => 2,
                        };
                    } else if !time_ui.auto_ntp {
                        match *sub_focus {
                            4 => {
                                let cur = TIMEZONES.iter().position(|&z| z == time_ui.tz).unwrap_or(0);
                                let next = (cur + TIMEZONES.len() - 1) % TIMEZONES.len();
                                match set_timezone(TIMEZONES[next]) {
                                    Ok(z) => {
                                        time_ui.tz = z.clone();
                                        let (yy, mo, dd, hh, mm) = local_ymd_hm();
                                        time_ui.y = yy;
                                        time_ui.mo = mo;
                                        time_ui.d = dd;
                                        time_ui.h = hh;
                                        time_ui.mi = mm;
                                        time_ui.status = format!("Region: {}", z);
                                    }
                                    Err(e) => time_ui.status = e,
                                }
                            }
                            5 => time_ui.y = (time_ui.y - 1).max(2024),
                            6 => time_ui.mo = if time_ui.mo <= 1 { 12 } else { time_ui.mo - 1 },
                            7 => time_ui.d = if time_ui.d <= 1 { 31 } else { time_ui.d - 1 },
                            8 => time_ui.h = (time_ui.h + 23) % 24,
                            9 => time_ui.mi = (time_ui.mi + 59) % 60,
                            _ => {}
                        }
                    }
                }
                KeyAction::Right => {
                    haptic_if(prefs.haptics, 14);
                    if *sub_focus <= 3 {
                        *sub_focus = match *sub_focus {
                            0 => 1,
                            1 => 0,
                            2 => 3,
                            _ => 2,
                        };
                    } else if !time_ui.auto_ntp {
                        match *sub_focus {
                            4 => {
                                let cur = TIMEZONES.iter().position(|&z| z == time_ui.tz).unwrap_or(0);
                                let next = (cur + 1) % TIMEZONES.len();
                                match set_timezone(TIMEZONES[next]) {
                                    Ok(z) => {
                                        time_ui.tz = z.clone();
                                        let (yy, mo, dd, hh, mm) = local_ymd_hm();
                                        time_ui.y = yy;
                                        time_ui.mo = mo;
                                        time_ui.d = dd;
                                        time_ui.h = hh;
                                        time_ui.mi = mm;
                                        time_ui.status = format!("Region: {}", z);
                                    }
                                    Err(e) => time_ui.status = e,
                                }
                            }
                            5 => time_ui.y = (time_ui.y + 1).min(2099),
                            6 => time_ui.mo = if time_ui.mo >= 12 { 1 } else { time_ui.mo + 1 },
                            7 => time_ui.d = if time_ui.d >= 31 { 1 } else { time_ui.d + 1 },
                            8 => time_ui.h = (time_ui.h + 1) % 24,
                            9 => time_ui.mi = (time_ui.mi + 1) % 60,
                            _ => {}
                        }
                    }
                }
                KeyAction::Enter => {
                    haptic_if(prefs.haptics, 24);
                    ui_sound_if(prefs.ui_sounds, 1);
                    match *sub_focus {
                        0 => {
                            let next = !time_ui.auto_ntp;
                            match set_ntp_auto(next) {
                                Ok(m) => {
                                    time_ui.auto_ntp = next;
                                    let (y, mo, d, h, mi) = local_ymd_hm();
                                    time_ui.y = y;
                                    time_ui.mo = mo;
                                    time_ui.d = d;
                                    time_ui.h = h;
                                    time_ui.mi = mi;
                                    time_ui.status = m;
                                }
                                Err(e) => time_ui.status = e,
                            }
                        }
                        1 => match detect_timezone_geoip() {
                            Ok(z) => {
                                time_ui.tz = z.clone();
                                if let Some(idx) = TIMEZONES.iter().position(|&t| t == z) {
                                    time_ui.tz_scroll = idx.saturating_sub(2).min(TIMEZONES.len().saturating_sub(6));
                                }
                                time_ui.status = format!("Auto: {}", z);
                            }
                            Err(e) => time_ui.status = e,
                        },
                        2 => match sync_ntp_now() {
                            Ok(m) => time_ui.status = format!("Synced: {}", m),
                            Err(e) => time_ui.status = e,
                        },
                        3 => {
                            prefs.clock_24h = !prefs.clock_24h;
                            prefs.save();
                            time_ui.status = if prefs.clock_24h { "24-hour clock".into() } else { "12-hour AM/PM".into() };
                        }
                        _ if time_ui.auto_ntp => {
                            let idx = *sub_focus - 4;
                            if let Some(&tz) = TIMEZONES.get(idx) {
                                match set_timezone(tz) {
                                    Ok(z) => {
                                        time_ui.tz = z.clone();
                                        time_ui.status = format!("Region set: {}", z);
                                    }
                                    Err(e) => time_ui.status = e,
                                }
                            }
                        }
                        10 => {
                            match set_manual_datetime(time_ui.y, time_ui.mo, time_ui.d, time_ui.h, time_ui.mi) {
                                Ok(m) => {
                                    time_ui.auto_ntp = false;
                                    time_ui.status = format!("Set: {}", m);
                                }
                                Err(e) => time_ui.status = e,
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        QuickSub::Cellular => match act {
            KeyAction::Back => {
                if cell_ui.editing_pin && !cell_ui.pin_buf.is_empty() {
                    cell_ui.pin_buf.pop();
                } else {
                    cell_ui.editing_pin = false;
                    *tab = Tab::System;
                    *qsub = QuickSub::Main;
                    anim.trigger_slide(-1.0, prefs.animations);
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 2);
                }
            }
            KeyAction::Up => {
                *sub_focus = match *sub_focus {
                    0 | 1 => 5,
                    2 => 0,
                    i => i - 1,
                };
                cell_ui.editing_pin = *sub_focus == 5;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Down => {
                *sub_focus = match *sub_focus {
                    0 | 1 => 2,
                    5 => 0,
                    i => i + 1,
                };
                cell_ui.editing_pin = *sub_focus == 5;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Left | KeyAction::Right => {
                if *sub_focus <= 1 {
                    *sub_focus = 1 - *sub_focus;
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);
                } else if *sub_focus == 2 || *sub_focus == 3 {
                    haptic_if(prefs.haptics, 22);
                    ui_sound_if(prefs.ui_sounds, 1);
                    trigger_cellular_action(*sub_focus, cell_ui);
                }
            }
            KeyAction::Backspace => {
                if !cell_ui.pin_buf.is_empty() {
                    cell_ui.pin_buf.pop();
                    haptic_if(prefs.haptics, 14);
                }
            }
            KeyAction::Char(c) if c.is_ascii_digit() => {
                *sub_focus = 5;
                cell_ui.editing_pin = true;
                if cell_ui.pin_buf.len() < 8 {
                    cell_ui.pin_buf.push(c);
                    haptic_if(prefs.haptics, 14);
                }
            }
            KeyAction::Enter => {
                haptic_if(prefs.haptics, 24);
                ui_sound_if(prefs.ui_sounds, 1);
                trigger_cellular_action(*sub_focus, cell_ui);
            }
            _ => {}
        },
        QuickSub::Security => match act {
            KeyAction::Back => {
                *qsub = QuickSub::SettingsHub;
                *sub_focus = 8;
                anim.trigger_slide(-1.0, prefs.animations);
                haptic_if(prefs.haptics, 18);
                ui_sound_if(prefs.ui_sounds, 2);
            }
            KeyAction::Up => {
                *sub_focus = (*sub_focus + 5) % 6;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Down => {
                *sub_focus = (*sub_focus + 1) % 6;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            KeyAction::Left => {
                if *sub_focus == 4 {
                    lock_ui.cfg.lock_on_open = !lock_ui.cfg.lock_on_open;
                    lock_ui.cfg.save();
                    haptic_if(prefs.haptics, 18);
                    ui_sound_if(prefs.ui_sounds, 1);
                }
            }
            KeyAction::Right | KeyAction::Enter => {
                apply_security_row(*sub_focus, lock_ui, prefs);
            }
            _ => {}
        },
    }
}

fn apply_security_row(row: usize, lock_ui: &mut LockUiState, prefs: &Prefs) {
    haptic_if(prefs.haptics, 22);
    ui_sound_if(prefs.ui_sounds, 1);
    match row {
        0 => lock_ui.open_setup(LockMode::Pin),
        1 => lock_ui.open_setup(LockMode::Pattern),
        2 => lock_ui.open_setup(LockMode::Dpad),
        3 => lock_ui.open_setup(LockMode::Off),
        4 => {
            lock_ui.cfg.lock_on_open = !lock_ui.cfg.lock_on_open;
            lock_ui.cfg.save();
        }
        _ => {
            if lock_ui.cfg.is_armed() {
                lock_ui.open_unlock();
            } else {
                lock_ui.open_setup(LockMode::Pin);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_security_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &Prefs,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    lock_ui: &mut LockUiState,
    anim: &mut UiAnim,
) {
    if y <= 50.0 && x < 106.0 {
        haptic_if(prefs.haptics, 18);
        ui_sound_if(prefs.ui_sounds, 2);
        *qsub = QuickSub::SettingsHub;
        *sub_focus = 8;
        anim.trigger_slide(-1.0, prefs.animations);
        return;
    }
    for row in 0..6 {
        let r = RectF {
            x: 16.0,
            y: 132.0 + (row as f32) * 52.0,
            w: w - 32.0,
            h: 46.0,
        };
        if r.contains(x, y) {
            *sub_focus = row;
            anim.trigger_flash(r, prefs.animations);
            apply_security_row(row, lock_ui, prefs);
            return;
        }
    }
}

fn trigger_cellular_action(idx: usize, cell_ui: &mut CellUiState) {
    match idx {
        0 => {
            let next = if cell_ui.cs.mode == "online" { "off" } else { "on" };
            match run_cellular_helper(&["radio", next]) {
                Ok(m) => {
                    cell_ui.cs = get_cellular_status();
                    cell_ui.msg = m;
                }
                Err(e) => cell_ui.msg = e,
            }
        }
        1 => {
            let next = if cell_ui.cs.data == "connected" { "off" } else { "on" };
            match run_cellular_helper(&["data", next]) {
                Ok(m) => {
                    cell_ui.cs = get_cellular_status();
                    cell_ui.msg = m;
                }
                Err(e) => cell_ui.msg = e,
            }
        }
        2 => {
            let next = match cell_ui.cs.pref.as_str() {
                "auto" => "lte",
                "lte" => "3g",
                "3g" => "2g",
                _ => "auto",
            };
            match run_cellular_helper(&["mode", next]) {
                Ok(m) => {
                    cell_ui.cs = get_cellular_status();
                    cell_ui.msg = m;
                }
                Err(e) => cell_ui.msg = e,
            }
        }
        3 => {
            cell_ui.apn_idx = (cell_ui.apn_idx + 1) % APN_PRESETS.len();
            let apn = APN_PRESETS[cell_ui.apn_idx];
            match run_cellular_helper(&["apn", apn]) {
                Ok(m) => {
                    cell_ui.cs = get_cellular_status();
                    cell_ui.msg = m;
                }
                Err(e) => cell_ui.msg = e,
            }
        }
        4 => {
            match run_cellular_helper(&["sim-reset"]) {
                Ok(m) => {
                    cell_ui.cs = get_cellular_status();
                    cell_ui.msg = m;
                }
                Err(e) => cell_ui.msg = e,
            }
        }
        _ => {
            if cell_ui.pin_buf.is_empty() {
                cell_ui.editing_pin = true;
                cell_ui.msg = "Type 4-8 digit SIM PIN on keypad, then press OK".into();
            } else {
                let pin = cell_ui.pin_buf.clone();
                match run_cellular_helper(&["pin", &pin]) {
                    Ok(m) => {
                        cell_ui.pin_buf.clear();
                        cell_ui.editing_pin = false;
                        cell_ui.cs = get_cellular_status();
                        cell_ui.msg = m;
                    }
                    Err(e) => {
                        cell_ui.pin_buf.clear();
                        cell_ui.msg = e;
                    }
                }
            }
        }
    }
}

fn handle_wifi_list_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    wifi_pass: &mut String,
    wifi_scroll: &mut usize,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    if y <= 54.0 {
        haptic_if(prefs.haptics, 20);
        ui_sound_if(prefs.ui_sounds, 2);
        if x < 105.0 {
            *qsub = QuickSub::Main;
            anim.trigger_slide(-1.0, prefs.animations);
        } else if x > w - 115.0 {
            wifi_scan(Arc::clone(state));
        }
        return;
    }

    // Top action pills: [Wi-Fi ON/OFF] | [Scan]
    if y >= 56.0 && y <= 98.0 {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        if x < w * 0.5 {
            wifi_toggle(Arc::clone(state));
        } else {
            wifi_scan(Arc::clone(state));
        }
        return;
    }

    let nets = state.lock().unwrap().wifi_nets.clone();
    let row_h = 52.0;
    let start_y = 114.0;
    for (i, net) in nets.iter().skip(*wifi_scroll).take(6).enumerate() {
        let ry = start_y + (i as f32) * (row_h + 6.0);
        if y >= ry && y <= ry + row_h {
            haptic_if(prefs.haptics, 25);
            ui_sound_if(prefs.ui_sounds, 1);
            if net.secure && !net.active {
                wifi_pass.clear();
                *qsub = QuickSub::WifiPass(net.ssid.clone());
                anim.trigger_slide(1.0, prefs.animations);
            } else {
                wifi_connect(Arc::clone(state), net.ssid.clone(), String::new());
            }
            return;
        }
    }

    if y > 480.0 {
        if x < w * 0.5 && *wifi_scroll >= 6 {
            *wifi_scroll -= 6;
        } else if x >= w * 0.5 && *wifi_scroll + 6 < nets.len() {
            *wifi_scroll += 6;
        }
    }
}

fn handle_wifi_pass_tap(
    x: f32,
    y: f32,
    w: f32,
    ssid: &str,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    wifi_pass: &mut String,
    prefs: &Prefs,
) {
    if y <= 58.0 && x < 110.0 {
        hide_osk();
        haptic_if(prefs.haptics, 20);
        *qsub = QuickSub::WifiList;
        return;
    }
    if y >= 228.0 && y <= 284.0 {
        haptic_if(prefs.haptics, 25);
        if x < w * 0.34 {
            toggle_osk();
        } else if x < w * 0.64 {
            wifi_pass.clear();
        } else {
            hide_osk();
            wifi_connect(Arc::clone(state), ssid.to_string(), wifi_pass.clone());
            *qsub = QuickSub::WifiList;
        }
    }
}

fn handle_bt_list_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    prefs: &Prefs,
) {
    if y <= 54.0 {
        haptic_if(prefs.haptics, 20);
        ui_sound_if(prefs.ui_sounds, 2);
        if x < 105.0 {
            *qsub = QuickSub::Main;
        } else if x > w - 120.0 {
            bt_scan_start(Arc::clone(state));
        }
        return;
    }
    if y >= 56.0 && y <= 98.0 {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        if x < w * 0.5 {
            bt_toggle(Arc::clone(state));
        } else {
            bt_scan_start(Arc::clone(state));
        }
        return;
    }
    let devs = state.lock().unwrap().bt_devs.clone();
    let row_h = 52.0;
    let start_y = 114.0;
    for (i, dev) in devs.iter().take(6).enumerate() {
        let ry = start_y + (i as f32) * (row_h + 6.0);
        if y >= ry && y <= ry + row_h {
            haptic_if(prefs.haptics, 25);
            ui_sound_if(prefs.ui_sounds, 1);
            bt_connect(Arc::clone(state), dev.mac.clone(), dev.name.clone());
            return;
        }
    }
}

fn step_mod(cur: u8, delta: i8, m: u8) -> u8 {
    (((cur % m) as i16 + (delta as i16) + (m as i16)) % (m as i16)) as u8
}

fn apply_customize_step(i: usize, delta: i8, prefs: &mut Prefs, anim: &mut UiAnim) {
    match i {
        0 => prefs.icon_pack = step_mod(prefs.icon_pack, delta, 9),
        1 => prefs.icon_shape = step_mod(prefs.icon_shape, delta, 5),
        2 => prefs.icon_style = step_mod(prefs.icon_style, delta, 5),
        3 => prefs.accent_override = step_mod(prefs.accent_override, delta, 7),
        4 => {
            prefs.font_style = if delta < 0 {
                prefs.font_style.prev()
            } else {
                prefs.font_style.next()
            };
        }
        5 => prefs.bg_pattern = step_mod(prefs.bg_pattern, delta, 4),
        6 => prefs.sharp_corners = !prefs.sharp_corners,
        7 => prefs.bold_borders = !prefs.bold_borders,
        8 => {
            prefs.text_scale = step_mod(prefs.text_scale, delta, 5);
            prefs.large_text = prefs.text_scale >= 2;
        }
        9 => prefs.ui_scale = step_mod(prefs.ui_scale, delta, 5),
        10 => prefs.home_grid = step_mod(prefs.home_grid, delta, 5),
        11 => prefs.home_scroll_horiz = !prefs.home_scroll_horiz,
        12 => {
            prefs.step_anim_style(delta);
            anim.style = prefs.anim_style;
            anim.trigger_slide(if delta < 0 { -1.0 } else { 1.0 }, prefs.animations);
        }
        13 => prefs.clock_24h = !prefs.clock_24h,
        14 => prefs.haptics = !prefs.haptics,
        _ => prefs.ui_sounds = !prefs.ui_sounds,
    }
    prefs.save();
}

#[allow(clippy::too_many_arguments)]
fn handle_themes_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &mut Prefs,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    theme_scroll: &mut usize,
    anim: &mut UiAnim,
) {
    let n = ThemeId::ALL.len();
    if y <= 56.0 {
        if x < 110.0 {
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 2);
            *sub_focus = 0;
            *qsub = QuickSub::SettingsHub;
            anim.trigger_slide(-1.0, prefs.animations);
            return;
        } else if x > w - 122.0 {
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 1);
            *sub_focus = 0;
            *theme_scroll = 0;
            *qsub = QuickSub::Customize;
            anim.trigger_slide(1.0, prefs.animations);
            return;
        }
    }
    // 7 spacious theme cards per page (y: 66..472)
    for row in 0..7 {
        let idx = *theme_scroll + row;
        if idx >= n {
            break;
        }
        let r = RectF {
            x: 16.0,
            y: 66.0 + (row as f32) * 58.0,
            w: w - 32.0,
            h: 52.0,
        };
        if r.contains(x, y) {
            *sub_focus = idx;
            prefs.theme = ThemeId::ALL[idx];
            prefs.save();
            haptic_if(prefs.haptics, 25);
            ui_sound_if(prefs.ui_sounds, 1);
            anim.trigger_flash(r, prefs.animations);
            return;
        }
    }
    // Page controls at bottom (y: 478..524)
    if y >= 476.0 && y <= 530.0 {
        haptic_if(prefs.haptics, 16);
        ui_sound_if(prefs.ui_sounds, 0);
        if x < w * 0.42 {
            *theme_scroll = theme_scroll.saturating_sub(7);
        } else if x > w * 0.58 && *theme_scroll + 7 < n {
            *theme_scroll += 7;
        }
        *sub_focus = (*theme_scroll).min(n.saturating_sub(1));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_customize_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &mut Prefs,
    qsub: &mut QuickSub,
    sub_focus: &mut usize,
    cust_scroll: &mut usize,
    anim: &mut UiAnim,
) {
    if y <= 56.0 {
        if x < 110.0 {
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 2);
            *sub_focus = 1;
            *cust_scroll = 0;
            *qsub = QuickSub::SettingsHub;
            anim.trigger_slide(-1.0, prefs.animations);
            return;
        } else if x > w - 116.0 {
            prefs.reset_customization();
            prefs.save();
            haptic_if(prefs.haptics, 28);
            ui_sound_if(prefs.ui_sounds, 1);
            anim.trigger_flash(RectF { x: w - 112.0, y: 10.0, w: 96.0, h: 38.0 }, prefs.animations);
            return;
        }
    }
    let total = 16usize;
    let scroll = (*cust_scroll).min(total.saturating_sub(7));
    for row in 0..7 {
        let i = scroll + row;
        if i >= total {
            break;
        }
        let r = RectF {
            x: 16.0,
            y: 74.0 + (row as f32) * 56.0,
            w: w - 32.0,
            h: 50.0,
        };
        if r.contains(x, y) {
            *sub_focus = i;
            // Left stepper button (<) steps backward (-1); right stepper (>) or body steps forward (+1)
            let prev_btn = RectF { x: w - 216.0, y: r.y, w: 48.0, h: r.h };
            let delta = if prev_btn.contains(x, y) { -1 } else { 1 };
            apply_customize_step(i, delta, prefs, anim);
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, if delta < 0 { 0 } else { 1 });
            anim.trigger_flash(r, prefs.animations);
            return;
        }
    }
    // Page controls at bottom (y: 472..526)
    if y >= 470.0 && y <= 530.0 {
        haptic_if(prefs.haptics, 16);
        ui_sound_if(prefs.ui_sounds, 0);
        if x < w * 0.42 {
            *cust_scroll = scroll.saturating_sub(7);
        } else if x > w * 0.58 && scroll + 7 < total {
            *cust_scroll = (scroll + 7).min(total.saturating_sub(7));
        }
        *sub_focus = (*cust_scroll).min(total - 1);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_home_edit_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    prefs: &Prefs,
    _tab: &mut Tab,
    qsub: &mut QuickSub,
    home_apps: &mut Vec<HomeApp>,
    he: &mut HomeEditUi,
    anim: &mut UiAnim,
) {
    if y <= 52.0 {
        if x < 106.0 {
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 2);
            if he.return_to_home {
                *qsub = QuickSub::SettingsHub;
            } else {
                *qsub = QuickSub::Themes;
            }
            anim.trigger_slide(-1.0, prefs.animations);
            return;
        } else if x > w - 104.0 {
            // Reset to default Home apps
            let _ = std::fs::remove_file(home_removed_path());
            *home_apps = default_home_apps();
            merge_installed_apps_into_home(home_apps, &[]);
            save_home_apps(home_apps);
            he.scroll = 0;
            he.row_focus = 0;
            he.msg = "Reset Home apps to defaults".into();
            haptic_if(prefs.haptics, 28);
            ui_sound_if(prefs.ui_sounds, 1);
            return;
        }
    }
    // Mode tabs (y: 56..92)
    if y >= 56.0 && y <= 94.0 {
        let want_add = x >= w * 0.5;
        if he.add_mode != want_add {
            he.add_mode = want_add;
            he.scroll = 0;
            he.row_focus = 0;
            he.col_focus = 0;
            if he.add_mode {
                he.sys_apps = scan_system_apps_for_home();
            }
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        return;
    }
    // Pager strip near bottom (y: body_h - 38 .. body_h)
    let total = if he.add_mode { he.sys_apps.len() } else { home_apps.len() };
    if y >= body_h - 42.0 {
        if x < w * 0.5 {
            he.scroll = he.scroll.saturating_sub(6);
        } else if he.scroll + 6 < total {
            he.scroll = (he.scroll + 6).min(total.saturating_sub(6));
        }
        he.row_focus = he.scroll.min(total.saturating_sub(1));
        haptic_if(prefs.haptics, 14);
        ui_sound_if(prefs.ui_sounds, 0);
        return;
    }
    // 6 visible list rows (y: 104..464)
    for vis in 0..6 {
        let ry = 104.0 + (vis as f32) * 60.0;
        let row_r = RectF { x: 16.0, y: ry, w: w - 32.0, h: 54.0 };
        if !row_r.contains(x, y) {
            continue;
        }
        let idx = he.scroll + vis;
        if idx >= total {
            return;
        }
        he.row_focus = idx;
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(row_r, prefs.animations);
        if he.add_mode {
            let sys_app = he.sys_apps[idx].clone();
            if let Some(existing) = home_apps
                .iter_mut()
                .find(|a| a.id == sys_app.id || a.exec == sys_app.exec)
            {
                existing.hidden = false;
                he.msg = format!("Shown on Home: {}", existing.name);
            } else {
                he.msg = format!("Added to Home: {}", sys_app.name);
                home_apps.push(sys_app);
            }
            save_home_apps(home_apps);
        } else {
            let up_r = RectF { x: w - 154.0, y: ry + 11.0, w: 38.0, h: 32.0 };
            let dn_r = RectF { x: w - 110.0, y: ry + 11.0, w: 38.0, h: 32.0 };
            let tog_r = RectF { x: w - 66.0, y: ry + 11.0, w: 42.0, h: 32.0 };
            if up_r.contains(x, y) {
                he.col_focus = 1;
                if idx > 0 {
                    home_apps.swap(idx, idx - 1);
                    he.row_focus = idx - 1;
                    he.msg = format!("Moved up: {}", home_apps[idx - 1].name);
                    save_home_apps(home_apps);
                }
            } else if dn_r.contains(x, y) {
                he.col_focus = 2;
                if idx + 1 < home_apps.len() {
                    home_apps.swap(idx, idx + 1);
                    he.row_focus = idx + 1;
                    he.msg = format!("Moved down: {}", home_apps[idx + 1].name);
                    save_home_apps(home_apps);
                }
            } else if tog_r.contains(x, y) && !home_apps[idx].builtin {
                he.col_focus = 3;
                let rm = home_apps.remove(idx);
                mark_app_removed(&rm.id);
                he.row_focus = he.row_focus.min(home_apps.len().saturating_sub(1));
                he.msg = format!("Removed: {}", rm.name);
                save_home_apps(home_apps);
            } else {
                he.col_focus = 0;
                home_apps[idx].hidden = !home_apps[idx].hidden;
                he.msg = format!(
                    "{}: {}",
                    if home_apps[idx].hidden { "Hidden" } else { "Visible" },
                    home_apps[idx].name
                );
                save_home_apps(home_apps);
            }
        }
        return;
    }
}

fn handle_cover_prefs_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &mut Prefs,
    qsub: &mut QuickSub,
    anim: &mut UiAnim,
) {
    if y <= 56.0 && x < 110.0 {
        haptic_if(prefs.haptics, 20);
        *qsub = QuickSub::Main;
        anim.trigger_slide(-1.0, prefs.animations);
        return;
    }
    let rows = [
        RectF { x: 16.0, y: 196.0, w: w - 32.0, h: 48.0 },
        RectF { x: 16.0, y: 254.0, w: w - 32.0, h: 48.0 },
        RectF { x: 16.0, y: 312.0, w: w - 32.0, h: 48.0 },
        RectF { x: 16.0, y: 370.0, w: w - 32.0, h: 48.0 },
        RectF { x: 16.0, y: 436.0, w: w - 32.0, h: 48.0 },
    ];
    for (i, r) in rows.iter().enumerate() {
        if r.contains(x, y) {
            haptic_if(prefs.haptics, 24);
            anim.trigger_flash(*r, prefs.animations);
            match i {
                0 => {
                    prefs.cover_theme = prefs.cover_theme.next();
                    prefs.save();
                }
                1 => {
                    prefs.cover_style = prefs.cover_style.next();
                    prefs.save();
                }
                2 => {
                    prefs.cycle_cover_secs();
                    prefs.save();
                }
                3 => {
                    prefs.cover_cam_preview = !prefs.cover_cam_preview;
                    prefs.save();
                }
                _ => {
                    launch_detached("/usr/local/bin/cat-s22flip-shell", &["--cover", "show"]);
                }
            }
            return;
        }
    }
}

fn activate_dial_key(
    idx: usize,
    state: &Arc<Mutex<SysState>>,
    dial_num: &mut String,
    prefs: &Prefs,
) {
    haptic_if(prefs.haptics, if idx == 13 { 40 } else { 18 });
    match idx {
        0..=11 => {
            if dial_num.len() < 24 {
                dial_num.push_str(DIAL_KEYS[idx]);
            }
        }
        12 => {
            dial_num.pop();
        }
        13 => {
            if !dial_num.is_empty() {
                modem_dial(Arc::clone(state), dial_num.clone());
            }
        }
        _ => {
            modem_hangup(Arc::clone(state));
            dial_num.clear();
        }
    }
}

fn handle_dialer_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    state: &Arc<Mutex<SysState>>,
    dial_num: &mut String,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    let sms_r = RectF { x: w - 90.0, y: 12.0, w: 74.0, h: 32.0 };
    let ct_r = RectF { x: w - 188.0, y: 12.0, w: 92.0, h: 32.0 };
    if sms_r.contains(x, y) {
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(sms_r, prefs.animations);
        sway_launch_or_focus(
            "cat-s22flip-messages",
            "/usr/local/bin/cat-s22flip-shell",
            &["--messages"],
        );
        return;
    }
    if ct_r.contains(x, y) {
        haptic_if(prefs.haptics, 24);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(ct_r, prefs.animations);
        sway_launch_or_focus(
            "cat-s22flip-contacts",
            "/usr/local/bin/cat-s22flip-shell",
            &["--contacts"],
        );
        return;
    }
    for idx in 0..15 {
        let r = dial_key_rect(idx, w, body_h);
        if r.contains(x, y) {
            anim.trigger_flash(r, prefs.animations);
            ui_sound_if(prefs.ui_sounds, 0);
            activate_dial_key(idx, state, dial_num, prefs);
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_dialer_key(
    act: KeyAction,
    state: &Arc<Mutex<SysState>>,
    tab: &mut Tab,
    dial_num: &mut String,
    dial_focus: &mut Option<usize>,
    phone_history_open: &mut bool,
    call_history: &mut Vec<CallLogEntry>,
    history_focus: &mut usize,
    history_scroll: &mut usize,
    prefs: &Prefs,
    anim: &mut UiAnim,
    w: f32,
    body_h: f32,
) {
    match act {
        KeyAction::Back => {
            *tab = Tab::Home;
            *dial_focus = None;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
        }
        KeyAction::Backspace => {
            dial_num.pop();
            haptic_if(prefs.haptics, 15);
        }
        KeyAction::Up => {
            *dial_focus = match *dial_focus {
                None => Some(17),
                Some(15 | 16 | 17) => Some(13),
                Some(0) => Some(17),
                Some(1) => Some(16),
                Some(2) => Some(15),
                Some(cur) => Some(cur - 3),
            };
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Down => {
            *dial_focus = match *dial_focus {
                None => Some(1),
                Some(17) => Some(0),
                Some(16) => Some(1),
                Some(15) => Some(2),
                Some(12) => Some(17),
                Some(13) => Some(16),
                Some(14) => Some(15),
                Some(cur) => Some(cur + 3),
            };
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Left => {
            let cur = dial_focus.unwrap_or(1);
            *dial_focus = match cur {
                17 => Some(15),
                16 => Some(17),
                15 => Some(16),
                c => Some((c + 14) % 15),
            };
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Right => {
            let cur = dial_focus.unwrap_or(0);
            *dial_focus = match cur {
                17 => Some(16),
                16 => Some(15),
                15 => Some(17),
                c => Some((c + 1) % 15),
            };
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::SoftLeft | KeyAction::Tab => {
            *call_history = load_call_history();
            *history_focus = 0;
            *history_scroll = 0;
            *phone_history_open = true;
            anim.trigger_slide(1.0, prefs.animations);
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 1);
        }
        KeyAction::Enter => {
            if *dial_focus == Some(17) {
                *call_history = load_call_history();
                *history_focus = 0;
                *history_scroll = 0;
                *phone_history_open = true;
                anim.trigger_slide(1.0, prefs.animations);
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 1);
            } else if *dial_focus == Some(15) {
                haptic_if(prefs.haptics, 24);
                ui_sound_if(prefs.ui_sounds, 1);
                sway_launch_or_focus(
                    "cat-s22flip-messages",
                    "/usr/local/bin/cat-s22flip-shell",
                    &["--messages"],
                );
            } else if *dial_focus == Some(16) {
                haptic_if(prefs.haptics, 24);
                ui_sound_if(prefs.ui_sounds, 1);
                sway_launch_or_focus(
                    "cat-s22flip-contacts",
                    "/usr/local/bin/cat-s22flip-shell",
                    &["--contacts"],
                );
            } else if let Some(idx) = *dial_focus {
                let r = dial_key_rect(idx, w, body_h);
                anim.trigger_flash(r, prefs.animations);
                ui_sound_if(prefs.ui_sounds, 1);
                activate_dial_key(idx, state, dial_num, prefs);
            } else if !dial_num.is_empty() {
                haptic_if(prefs.haptics, 40);
                ui_sound_if(prefs.ui_sounds, 1);
                modem_dial(Arc::clone(state), dial_num.clone());
            }
        }
        KeyAction::Char(c) => {
            if let Some(d) = dial_char_from_key(c) {
                if dial_num.len() < 24 {
                    dial_num.push(d);
                    *dial_focus = None;
                    if let Some(idx) = DIAL_KEYS.iter().position(|&k| k.len() == 1 && k.starts_with(d)) {
                        let r = dial_key_rect(idx, w, body_h);
                        anim.trigger_flash(r, prefs.animations);
                    }
                    haptic_if(prefs.haptics, 16);
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_call_history_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    entries: &mut Vec<CallLogEntry>,
    focus: &mut usize,
    scroll: &mut usize,
    open: &mut bool,
    dial_num: &mut String,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    if y <= 54.0 {
        if x < 112.0 {
            *open = false;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
            return;
        } else if x > w - 104.0 && !entries.is_empty() {
            clear_call_history();
            entries.clear();
            *focus = 0;
            *scroll = 0;
            haptic_if(prefs.haptics, 26);
            ui_sound_if(prefs.ui_sounds, 2);
            return;
        }
    }
    let n = entries.len();
    let sc = (*scroll).min(n.saturating_sub(7));
    for row in 0..7 {
        let idx = sc + row;
        if idx >= n {
            break;
        }
        let r = RectF {
            x: 16.0,
            y: 74.0 + (row as f32) * 58.0,
            w: w - 32.0,
            h: 52.0,
        };
        if r.contains(x, y) {
            *focus = idx;
            let num = entries[idx].number.clone();
            *dial_num = num.clone();
            *open = false;
            haptic_if(prefs.haptics, 36);
            ui_sound_if(prefs.ui_sounds, 1);
            anim.trigger_flash(r, prefs.animations);
            modem_dial(Arc::clone(state), num);
            return;
        }
    }
    // Bottom Prev / Next page controls
    if y >= 480.0 && y <= 532.0 {
        haptic_if(prefs.haptics, 16);
        ui_sound_if(prefs.ui_sounds, 0);
        if x < w * 0.42 {
            *scroll = sc.saturating_sub(7);
        } else if x > w * 0.58 && sc + 7 < n {
            *scroll = (sc + 7).min(n.saturating_sub(7));
        }
        *focus = (*scroll).min(n.saturating_sub(1));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_call_history_key(
    act: KeyAction,
    state: &Arc<Mutex<SysState>>,
    entries: &mut Vec<CallLogEntry>,
    focus: &mut usize,
    scroll: &mut usize,
    open: &mut bool,
    dial_num: &mut String,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    let n = entries.len();
    match act {
        KeyAction::Back => {
            *open = false;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
        }
        KeyAction::Up => {
            if n > 0 {
                *focus = if *focus == 0 { n - 1 } else { *focus - 1 };
                if *focus < *scroll {
                    *scroll = *focus;
                } else if *focus >= *scroll + 7 {
                    *scroll = (*focus).saturating_sub(6);
                }
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
        }
        KeyAction::Down => {
            if n > 0 {
                *focus = (*focus + 1) % n;
                if *focus < *scroll {
                    *scroll = *focus;
                } else if *focus >= *scroll + 7 {
                    *scroll = (*focus).saturating_sub(6);
                }
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
        }
        KeyAction::Enter => {
            if let Some(entry) = entries.get(*focus) {
                let num = entry.number.clone();
                *dial_num = num.clone();
                *open = false;
                haptic_if(prefs.haptics, 36);
                ui_sound_if(prefs.ui_sounds, 1);
                modem_dial(Arc::clone(state), num);
            }
        }
        KeyAction::Backspace => {
            if *focus < n {
                delete_call_history_entry(*focus);
                *entries = load_call_history();
                if *focus >= entries.len() && !entries.is_empty() {
                    *focus = entries.len() - 1;
                }
                if *scroll > *focus {
                    *scroll = *focus;
                }
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 2);
            }
        }
        KeyAction::SoftRight | KeyAction::Tab => {
            if n > 0 {
                clear_call_history();
                entries.clear();
                *focus = 0;
                *scroll = 0;
                haptic_if(prefs.haptics, 28);
                ui_sound_if(prefs.ui_sounds, 2);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_time_region_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &mut Prefs,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    time_ui: &mut TimeUiState,
    anim: &mut UiAnim,
) {
    if y <= 52.0 && x < 110.0 {
        *tab = Tab::System;
        *qsub = QuickSub::Main;
        anim.trigger_slide(-1.0, prefs.animations);
        haptic_if(prefs.haptics, 18);
        ui_sound_if(prefs.ui_sounds, 2);
        return;
    }
    let cw = (w - 42.0) * 0.5;
    if y >= 56.0 && y <= 100.0 {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        if x < 21.0 + cw {
            let next = !time_ui.auto_ntp;
            match set_ntp_auto(next) {
                Ok(m) => {
                    time_ui.auto_ntp = next;
                    let (yy, mo, d, h, mi) = local_ymd_hm();
                    time_ui.y = yy;
                    time_ui.mo = mo;
                    time_ui.d = d;
                    time_ui.h = h;
                    time_ui.mi = mi;
                    time_ui.status = m;
                }
                Err(e) => time_ui.status = e,
            }
        } else {
            match detect_timezone_geoip() {
                Ok(z) => {
                    time_ui.tz = z.clone();
                    if let Some(idx) = TIMEZONES.iter().position(|&t| t == z) {
                        time_ui.tz_scroll = idx.saturating_sub(2).min(TIMEZONES.len().saturating_sub(6));
                    }
                    time_ui.status = format!("Auto: {}", z);
                }
                Err(e) => time_ui.status = e,
            }
        }
        return;
    }
    if y >= 102.0 && y <= 144.0 {
        haptic_if(prefs.haptics, 20);
        ui_sound_if(prefs.ui_sounds, 1);
        if x < 21.0 + cw {
            match sync_ntp_now() {
                Ok(m) => time_ui.status = format!("Synced: {}", m),
                Err(e) => time_ui.status = e,
            }
        } else {
            prefs.clock_24h = !prefs.clock_24h;
            prefs.save();
            time_ui.status = if prefs.clock_24h { "24-hour clock".into() } else { "12-hour AM/PM".into() };
        }
        return;
    }
    if time_ui.auto_ntp {
        if y >= 146.0 && y < 170.0 {
            if x < w * 0.5 {
                time_ui.tz_scroll = time_ui.tz_scroll.saturating_sub(4);
            } else {
                time_ui.tz_scroll = (time_ui.tz_scroll + 4).min(TIMEZONES.len().saturating_sub(6));
            }
            return;
        }
        if y >= 170.0 && y < 470.0 {
            let row = ((y - 170.0) / 50.0) as usize;
            let idx = time_ui.tz_scroll + row;
            if let Some(&tz) = TIMEZONES.get(idx) {
                haptic_if(prefs.haptics, 24);
                ui_sound_if(prefs.ui_sounds, 1);
                match set_timezone(tz) {
                    Ok(z) => {
                        time_ui.tz = z.clone();
                        time_ui.status = format!("Region set: {}", z);
                    }
                    Err(e) => time_ui.status = e,
                }
            }
        }
    } else {
        if y >= 446.0 && y <= 492.0 {
            haptic_if(prefs.haptics, 28);
            ui_sound_if(prefs.ui_sounds, 1);
            match set_manual_datetime(time_ui.y, time_ui.mo, time_ui.d, time_ui.h, time_ui.mi) {
                Ok(m) => {
                    time_ui.auto_ntp = false;
                    time_ui.status = format!("Set: {}", m);
                }
                Err(e) => time_ui.status = e,
            }
            return;
        }
        if y >= 156.0 && y < 438.0 {
            let row = ((y - 156.0) / 47.0) as usize;
            let inc = x >= w * 0.65;
            let dec = x >= w * 0.35 && x < w * 0.65;
            if !inc && !dec {
                return;
            }
            haptic_if(prefs.haptics, 16);
            match row {
                0 => {
                    let cur = TIMEZONES.iter().position(|&z| z == time_ui.tz).unwrap_or(0);
                    let next = if inc {
                        (cur + 1) % TIMEZONES.len()
                    } else {
                        (cur + TIMEZONES.len() - 1) % TIMEZONES.len()
                    };
                    if let Ok(z) = set_timezone(TIMEZONES[next]) {
                        time_ui.tz = z.clone();
                        let (yy, mo, dd, hh, mm) = local_ymd_hm();
                        time_ui.y = yy;
                        time_ui.mo = mo;
                        time_ui.d = dd;
                        time_ui.h = hh;
                        time_ui.mi = mm;
                        time_ui.status = format!("Region: {}", z);
                    }
                }
                1 => time_ui.y = if inc { (time_ui.y + 1).min(2099) } else { (time_ui.y - 1).max(2024) },
                2 => time_ui.mo = if inc { if time_ui.mo >= 12 { 1 } else { time_ui.mo + 1 } } else { if time_ui.mo <= 1 { 12 } else { time_ui.mo - 1 } },
                3 => time_ui.d = if inc { if time_ui.d >= 31 { 1 } else { time_ui.d + 1 } } else { if time_ui.d <= 1 { 31 } else { time_ui.d - 1 } },
                4 => time_ui.h = if inc { (time_ui.h + 1) % 24 } else { (time_ui.h + 23) % 24 },
                5 => time_ui.mi = if inc { (time_ui.mi + 1) % 60 } else { (time_ui.mi + 59) % 60 },
                _ => {}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_cellular_tap(
    x: f32,
    y: f32,
    w: f32,
    prefs: &Prefs,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    cell_ui: &mut CellUiState,
    anim: &mut UiAnim,
) {
    if y <= 52.0 {
        if x < 110.0 {
            cell_ui.editing_pin = false;
            *tab = Tab::System;
            *qsub = QuickSub::Main;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
            return;
        } else if x > w - 110.0 {
            haptic_if(prefs.haptics, 20);
            ui_sound_if(prefs.ui_sounds, 1);
            cell_ui.cs = get_cellular_status();
            cell_ui.msg = "Status refreshed".into();
            return;
        }
    }
    let cw = (w - 42.0) * 0.5;
    let rects = [
        RectF { x: 16.0, y: 204.0, w: cw, h: 44.0 },
        RectF { x: 26.0 + cw, y: 204.0, w: cw, h: 44.0 },
        RectF { x: 16.0, y: 256.0, w: w - 32.0, h: 44.0 },
        RectF { x: 16.0, y: 308.0, w: w - 32.0, h: 44.0 },
        RectF { x: 16.0, y: 360.0, w: w - 32.0, h: 44.0 },
        RectF { x: 16.0, y: 412.0, w: w - 32.0, h: 44.0 },
    ];
    for (idx, r) in rects.iter().enumerate() {
        if r.contains(x, y) {
            haptic_if(prefs.haptics, 24);
            ui_sound_if(prefs.ui_sounds, 1);
            anim.trigger_flash(*r, prefs.animations);
            trigger_cellular_action(idx, cell_ui);
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_system_tap(
    x: f32,
    y: f32,
    w: f32,
    power_confirm: &mut Option<&'static str>,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    tasks: &mut Vec<SwayWindow>,
    sub_focus: &mut usize,
    theme_scroll: &mut usize,
    task_focus: &mut usize,
    time_ui: &mut TimeUiState,
    cell_ui: &mut CellUiState,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    let cw = (w - 42.0) * 0.5;
    let r_usb = RectF { x: 16.0, y: 188.0, w: cw, h: 40.0 };
    let r_cell = RectF { x: 26.0 + cw, y: 188.0, w: cw, h: 40.0 };
    let r_time = RectF { x: 16.0, y: 233.0, w: w - 32.0, h: 40.0 };
    let r_themes = RectF { x: 16.0, y: 278.0, w: w - 32.0, h: 40.0 };
    let r_tasks = RectF { x: 16.0, y: 323.0, w: w - 32.0, h: 40.0 };
    let r_susp = RectF { x: 16.0, y: 370.0, w: w - 32.0, h: 40.0 };
    let r_reb = RectF { x: 16.0, y: 415.0, w: w - 32.0, h: 40.0 };
    let r_off = RectF { x: 16.0, y: 460.0, w: w - 32.0, h: 40.0 };

    if r_usb.contains(x, y) {
        haptic_if(prefs.haptics, 26);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_usb, prefs.animations);
        toggle_usb_share();
    } else if r_cell.contains(x, y) {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_cell, prefs.animations);
        *cell_ui = CellUiState::refresh();
        *sub_focus = 0;
        *tab = Tab::Quick;
        *qsub = QuickSub::Cellular;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_time.contains(x, y) {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_time, prefs.animations);
        *time_ui = TimeUiState::refresh();
        *sub_focus = 0;
        *tab = Tab::Quick;
        *qsub = QuickSub::TimeRegion;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_themes.contains(x, y) {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_themes, prefs.animations);
        *tab = Tab::Quick;
        *sub_focus = ThemeId::ALL
            .iter()
            .position(|&t| t == prefs.theme)
            .unwrap_or(0);
        *theme_scroll = sub_focus.saturating_sub(3).min(ThemeId::ALL.len().saturating_sub(4));
        *qsub = QuickSub::Themes;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_tasks.contains(x, y) {
        haptic_if(prefs.haptics, 22);
        ui_sound_if(prefs.ui_sounds, 1);
        anim.trigger_flash(r_tasks, prefs.animations);
        *tasks = fetch_tasks();
        *task_focus = 0;
        *tab = Tab::Tasks;
        anim.trigger_slide(1.0, prefs.animations);
    } else if r_susp.contains(x, y) {
        trigger_power("suspend", power_confirm, prefs);
        anim.trigger_flash(r_susp, prefs.animations);
    } else if r_reb.contains(x, y) {
        trigger_power("reboot", power_confirm, prefs);
        anim.trigger_flash(r_reb, prefs.animations);
    } else if r_off.contains(x, y) {
        trigger_power("poweroff", power_confirm, prefs);
        anim.trigger_flash(r_off, prefs.animations);
    } else {
        *power_confirm = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_system_key(
    act: KeyAction,
    tab: &mut Tab,
    qsub: &mut QuickSub,
    sys_focus: &mut usize,
    sub_focus: &mut usize,
    theme_scroll: &mut usize,
    task_focus: &mut usize,
    tasks: &mut Vec<SwayWindow>,
    time_ui: &mut TimeUiState,
    cell_ui: &mut CellUiState,
    power_confirm: &mut Option<&'static str>,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    match act {
        KeyAction::Back => {
            *power_confirm = None;
            *tab = Tab::Home;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
        }
        KeyAction::Up => {
            *sys_focus = match *sys_focus {
                0 | 1 => 7,
                2 => 0,
                i => i - 1,
            };
            *power_confirm = None;
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Down => {
            *sys_focus = match *sys_focus {
                0 | 1 => 2,
                7 => 0,
                i => i + 1,
            };
            *power_confirm = None;
            haptic_if(prefs.haptics, 12);
            ui_sound_if(prefs.ui_sounds, 0);
        }
        KeyAction::Left | KeyAction::Right => {
            if *sys_focus <= 1 {
                *sys_focus = 1 - *sys_focus;
                *power_confirm = None;
                haptic_if(prefs.haptics, 12);
                ui_sound_if(prefs.ui_sounds, 0);
            }
        }
        KeyAction::Enter => match *sys_focus {
            0 => {
                haptic_if(prefs.haptics, 26);
                ui_sound_if(prefs.ui_sounds, 1);
                toggle_usb_share();
            }
            1 => {
                *cell_ui = CellUiState::refresh();
                *sub_focus = 0;
                *tab = Tab::Quick;
                *qsub = QuickSub::Cellular;
                anim.trigger_slide(1.0, prefs.animations);
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            2 => {
                *time_ui = TimeUiState::refresh();
                *sub_focus = 0;
                *tab = Tab::Quick;
                *qsub = QuickSub::TimeRegion;
                anim.trigger_slide(1.0, prefs.animations);
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            3 => {
                *tab = Tab::Quick;
                *sub_focus = ThemeId::ALL
                    .iter()
                    .position(|&t| t == prefs.theme)
                    .unwrap_or(0);
                *theme_scroll = sub_focus.saturating_sub(3).min(ThemeId::ALL.len().saturating_sub(4));
                *qsub = QuickSub::Themes;
                anim.trigger_slide(1.0, prefs.animations);
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            4 => {
                *tasks = fetch_tasks();
                *task_focus = 0;
                *tab = Tab::Tasks;
                anim.trigger_slide(1.0, prefs.animations);
                haptic_if(prefs.haptics, 22);
                ui_sound_if(prefs.ui_sounds, 1);
            }
            5 => trigger_power("suspend", power_confirm, prefs),
            6 => trigger_power("reboot", power_confirm, prefs),
            _ => trigger_power("poweroff", power_confirm, prefs),
        },
        _ => {}
    }
}

fn trigger_power(action: &'static str, confirm: &mut Option<&'static str>, prefs: &Prefs) {
    if *confirm == Some(action) {
        haptic_if(prefs.haptics, 60);
        *confirm = None;
        power_action(action);
    } else {
        haptic_if(prefs.haptics, 25);
        *confirm = Some(action);
    }
}

fn handle_tasks_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    tasks: &mut Vec<SwayWindow>,
    tab: &mut Tab,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    // Top bar: Back (left) | Close All (right)
    if y <= 56.0 {
        haptic_if(prefs.haptics, 22);
        if x < 110.0 {
            *tab = Tab::Home;
            anim.trigger_slide(-1.0, prefs.animations);
        } else if x > w - 132.0 {
            if is_sway() {
                sway_kill_all_apps();
            } else {
                close_all_apps();
            }
            tasks.clear();
        }
        return;
    }

    for (i, app) in tasks.iter().take(6).enumerate() {
        let ry = 108.0 + (i as f32) * 62.0;
        let card = RectF { x: 16.0, y: ry, w: w - 32.0, h: 54.0 };
        if card.contains(x, y) {
            haptic_if(prefs.haptics, 24);
            anim.trigger_flash(card, prefs.animations);
            if x > w - 82.0 {
                if is_sway() {
                    sway_kill_window_pid(app.con_id, app.pid);
                } else {
                    kill_pid(app.pid);
                }
                *tasks = fetch_tasks();
            } else if is_sway() && app.con_id > 0 {
                // Focus the exact existing window in Sway — ZERO duplicate processes!
                sway_focus_window(app.con_id);
            }
            return;
        }
    }

    // Bottom "Back to Home" button when list is short/empty
    let home_btn = RectF { x: 16.0, y: body_h - 62.0, w: w - 32.0, h: 48.0 };
    if home_btn.contains(x, y) {
        haptic_if(prefs.haptics, 20);
        *tab = Tab::Home;
        anim.trigger_slide(-1.0, prefs.animations);
    }
}

fn handle_tasks_key(
    act: KeyAction,
    tab: &mut Tab,
    task_focus: &mut usize,
    task_col: &mut usize,
    tasks: &mut Vec<SwayWindow>,
    prefs: &Prefs,
    anim: &mut UiAnim,
) {
    let vis = tasks.len().min(6);
    let total_rows = if vis == 0 { 0 } else { vis + 1 }; // last row = Close All
    match act {
        KeyAction::Back => {
            *tab = Tab::Home;
            *task_col = 0;
            anim.trigger_slide(-1.0, prefs.animations);
            haptic_if(prefs.haptics, 18);
        }
        KeyAction::Up => {
            if total_rows > 0 {
                *task_focus = (*task_focus + total_rows - 1) % total_rows;
                haptic_if(prefs.haptics, 12);
            }
        }
        KeyAction::Down => {
            if total_rows > 0 {
                *task_focus = (*task_focus + 1) % total_rows;
                haptic_if(prefs.haptics, 12);
            }
        }
        KeyAction::Left | KeyAction::Right => {
            if vis > 0 && *task_focus < vis {
                *task_col = if *task_col == 0 { 1 } else { 0 };
                haptic_if(prefs.haptics, 14);
            }
        }
        KeyAction::Backspace => {
            if let Some(app) = tasks.get(*task_focus) {
                if is_sway() {
                    sway_kill_window_pid(app.con_id, app.pid);
                } else {
                    kill_pid(app.pid);
                }
                haptic_if(prefs.haptics, 30);
                *tasks = fetch_tasks();
                let nvis = tasks.len().min(6);
                if nvis == 0 {
                    *task_focus = 0;
                    *task_col = 0;
                } else if *task_focus >= nvis {
                    *task_focus = nvis - 1;
                }
            }
        }
        KeyAction::Enter => {
            if vis == 0 {
                *tab = Tab::Home;
                anim.trigger_slide(-1.0, prefs.animations);
            } else if *task_focus >= vis {
                // Close All
                haptic_if(prefs.haptics, 34);
                if is_sway() {
                    sway_kill_all_apps();
                } else {
                    close_all_apps();
                }
                tasks.clear();
                *task_focus = 0;
                *task_col = 0;
            } else if *task_col == 1 {
                // Red X close button selected!
                if let Some(app) = tasks.get(*task_focus) {
                    if is_sway() {
                        sway_kill_window_pid(app.con_id, app.pid);
                    } else {
                        kill_pid(app.pid);
                    }
                    haptic_if(prefs.haptics, 30);
                    *tasks = fetch_tasks();
                    let nvis = tasks.len().min(6);
                    if nvis == 0 {
                        *task_focus = 0;
                        *task_col = 0;
                    } else if *task_focus >= nvis {
                        *task_focus = nvis - 1;
                    }
                }
            } else if let Some(app) = tasks.get(*task_focus) {
                haptic_if(prefs.haptics, 24);
                if is_sway() && app.con_id > 0 {
                    sway_focus_window(app.con_id);
                }
            }
        }
        _ => {}
    }
}

// =========================================================================
// DRAWING FUNCTIONS (100% Theme-Aware)
// =========================================================================

fn tile_colors(tone: u8, th: &Theme) -> (Rgba, Rgba) {
    if th.is_light {
        return (th.accent, th.surface_hi);
    }
    match tone {
        0 => (th.accent, th.accent_dim),
        1 => (th.ok, th.ok_dim),
        2 => (th.info, th.info_dim),
        3 => (th.purple, th.surface_hi),
        _ => (th.text, th.surface_hi),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_home(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    home_apps: &[HomeApp],
    home_page: usize,
    home_row_scroll: usize,
    focus: usize,
    w: f32,
    body_h: f32,
    ox: f32,
    oy: f32,
) {
    let ts = prefs.text_mult();

    // Compact Hero clock & status card (y: 8..102, h: 94)
    c.fill_rrect(12.0 + ox, 8.0, w - 24.0, 94.0, th.radius + 2.0, th.surface);
    c.stroke_rrect(12.0 + ox, 8.0, w - 24.0, 94.0, th.radius + 2.0, th.border_w, th.border);

    let clock_sz = if prefs.clock_24h { 38.0 } else { 31.0 };
    c.draw_text(fonts, &st.time_str, 24.0 + ox, 50.0, clock_sz, true, th.text);
    c.draw_text(fonts, &st.date_str, 26.0 + ox, 72.0, 14.5 * ts.min(1.12), false, th.accent);

    let net_lbl = if !st.wifi_ssid.is_empty() {
        format!("Wi-Fi: {}", st.wifi_ssid)
    } else if st.cell_reg == "registered" {
        format!("{} {}", st.cell_oper, st.cell_tech)
    } else if st.wifi_enabled {
        "Wi-Fi: Not connected".to_string()
    } else {
        "Wi-Fi: Off".to_string()
    };
    c.draw_text(fonts, &truncate(&net_lbl, 26), 26.0 + ox, 91.0, 11.8 * ts.min(1.10), false, th.muted);

    // Quick Flashlight pill in hero card (HOME_FOC_FLASH)
    let fx = w - 118.0 + ox;
    let fy = 16.0;
    let f_foc = focus == HOME_FOC_FLASH;
    let fbg = if st.torch_on {
        th.accent
    } else if f_foc {
        th.accent_dim
    } else {
        th.surface_hi
    };
    let ffg = if st.torch_on { th.accent_fg } else { th.text };
    c.fill_rrect(fx, fy, 94.0, 36.0, th.radius.min(10.0), fbg);
    c.stroke_rrect(
        fx,
        fy,
        94.0,
        36.0,
        th.radius.min(10.0),
        if f_foc { 2.5 } else { th.border_w },
        th.accent,
    );
    c.draw_text_centered(
        fonts,
        if st.torch_on { "FLASH ON" } else { "FLASH" },
        fx + 47.0,
        fy + 23.0,
        12.5,
        true,
        ffg,
    );

    // Notifications (Alerts) pill right under flash (HOME_FOC_ALERTS)
    let ay = 58.0;
    let a_foc = focus == HOME_FOC_ALERTS;
    c.fill_rrect(
        fx,
        ay,
        94.0,
        34.0,
        th.radius.min(10.0),
        if a_foc { th.info_dim } else { th.surface_hi },
    );
    c.stroke_rrect(
        fx,
        ay,
        94.0,
        34.0,
        th.radius.min(10.0),
        if a_foc { 2.5 } else { th.border_w },
        if a_foc { th.accent } else { th.info },
    );
    c.draw_text_centered(fonts, "ALERTS", fx + 47.0, ay + 22.0, 12.0, true, th.info);

    // Customizable App Grid (1x1, 2x2, 3x3, 3x4, 4x4) — scrollable vertically or horizontally
    let (cols, rows) = prefs.home_grid_dims();
    let per_page = (cols * rows).max(1);
    let visible: Vec<&HomeApp> = home_apps.iter().filter(|a| !a.hidden).collect();
    let total_rows = visible.len().div_ceil(cols.max(1));
    let total_pages = visible.len().max(1).div_ceil(per_page);
    let page = home_page.min(total_pages.saturating_sub(1));
    let max_row_scroll = total_rows.saturating_sub(rows);
    let row_scroll = home_row_scroll.min(max_row_scroll);
    let start = if prefs.home_scroll_horiz {
        page * per_page
    } else {
        row_scroll * cols
    };
    let key_hints = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"];

    if visible.is_empty() {
        c.draw_text_centered(
            fonts,
            "All apps hidden — open Settings > Home Apps",
            w * 0.5 + ox,
            body_h * 0.52,
            14.5,
            true,
            th.muted,
        );
    }

    for (slot, app) in visible.iter().skip(start).take(per_page).enumerate() {
        let r = home_tile_rect(slot, cols, rows, w, body_h);
        let rx = r.x + ox;
        let ry = r.y + oy;
        let is_foc = slot == focus;
        let (fg, badge_bg) = tile_colors(app.tone, th);

        let bg = if is_foc { th.surface_hi } else { th.surface };
        c.fill_rrect(rx, ry, r.w, r.h, th.radius, bg);
        c.stroke_rrect(rx, ry, r.w, r.h, th.radius, th.border_w, th.border);

        // Keypad shortcut hint (only when slot has a shortcut key and fits cleanly)
        if slot < key_hints.len() && cols <= 3 {
            let hint = key_hints[slot];
            if !(prefs.home_scroll_horiz && total_pages > 1 && per_page <= 9 && (hint == "*" || hint == "#")) {
                c.draw_text(fonts, hint, rx + 8.0, ry + 17.0, 10.5, true, th.muted);
            }
        }

        let icx = rx + r.w * 0.5;
        let (icy, rad, lbl_px, lbl_y, max_chars) = if cols == 1 && rows == 1 {
            (ry + r.h * 0.42, (r.h * 0.22).clamp(42.0, 68.0), 22.0, ry + r.h - 46.0, 22)
        } else if cols == 2 && rows == 2 {
            (ry + r.h * 0.41, (r.h * 0.24).clamp(28.0, 40.0), 15.5, ry + r.h - 18.0, 14)
        } else if cols == 3 && rows == 3 {
            (ry + r.h * 0.41, (r.h * 0.24).clamp(21.0, 29.0), 13.5, ry + r.h - 14.0, 11)
        } else if cols >= 4 {
            (ry + r.h * 0.39, (r.h * 0.24).clamp(15.0, 20.0), 10.5, ry + r.h - 8.0, 9)
        } else {
            // 3x4 default
            (ry + r.h * 0.40, (r.h * 0.24).clamp(17.0, 22.0), 12.2, ry + r.h - 10.0, 10)
        };

        c.draw_icon_badge(
            &app.icon,
            icx,
            icy,
            rad,
            fg,
            badge_bg,
            bg,
            th.border,
            th.accent,
            th.text,
            th.is_light,
            prefs.icon_shape,
            prefs.icon_style,
            prefs.effective_icon_pack(),
        );

        let name_show = truncate(&app.name, max_chars);
        c.draw_text_centered(
            fonts,
            &name_show,
            icx,
            lbl_y,
            lbl_px * ts.min(1.10),
            true,
            th.text,
        );
        if cols == 1 && rows == 1 {
            c.draw_text_centered(
                fonts,
                if prefs.home_scroll_horiz {
                    "OK to open  •  Swipe left/right"
                } else {
                    "OK to open  •  Swipe up/down"
                },
                icx,
                ry + r.h - 20.0,
                12.5,
                false,
                th.muted,
            );
        }
    }

    // Minimal unobtrusive scroll indicator (NO footer buttons!)
    if prefs.home_scroll_horiz {
        if total_pages > 1 {
            let dot_gap = 12.0;
            let total_w = (total_pages.saturating_sub(1) as f32) * dot_gap;
            let sx = (w - total_w) * 0.5 + ox;
            let dy = body_h - 6.5;
            for p in 0..total_pages {
                let active = p == page;
                c.fill_circle(
                    sx + (p as f32) * dot_gap,
                    dy,
                    if active { 3.5 } else { 2.3 },
                    if active { th.accent } else { th.border },
                );
            }
        }
    } else if total_rows > rows {
        let track_y = 114.0;
        let track_h = (body_h - 128.0).max(40.0);
        let thumb_h = ((rows as f32 / total_rows as f32) * track_h).clamp(24.0, track_h);
        let frac = if max_row_scroll > 0 {
            row_scroll as f32 / max_row_scroll as f32
        } else {
            0.0
        };
        let thumb_y = track_y + frac * (track_h - thumb_h);
        c.fill_rrect(w - 5.0 + ox, track_y, 3.0, track_h, 1.5, th.border);
        c.fill_rrect(w - 5.0 + ox, thumb_y, 3.0, thumb_h, 1.5, th.accent);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_quick_main(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    _focus: usize,
    w: f32,
    ox: f32,
) {
    let ts = prefs.text_mult().min(1.10);
    c.draw_text(fonts, "Quick Settings", 18.0 + ox, 26.0, 18.5 * ts, true, th.accent);
    c.draw_text_right(
        fonts,
        prefs.theme.label(),
        w - 18.0 + ox,
        25.0,
        12.0,
        true,
        th.muted,
    );

    // Brightness slider
    let bl_pct = ((st.brightness as f32 / st.brightness_max.max(1) as f32) * 100.0).round() as i32;
    c.draw_text(fonts, "Brightness", 18.0 + ox, 43.0, 12.5 * ts, true, th.text);
    c.draw_text_right(fonts, &format!("{}%", bl_pct), w - 18.0 + ox, 43.0, 12.5 * ts, true, th.accent);
    let bl_frac = ((st.brightness - 20) as f32 / (st.brightness_max.max(255) - 20) as f32).clamp(0.0, 1.0);
    draw_slider(c, 16.0 + ox, 49.0, w - 32.0, 24.0, bl_frac, th.accent, th);

    // Volume slider
    c.draw_text(fonts, "Volume", 18.0 + ox, 93.0, 12.5 * ts, true, th.text);
    c.draw_text_right(fonts, &format!("{}%", st.volume_pct), w - 18.0 + ox, 93.0, 12.5 * ts, true, th.info);
    let vol_frac = (st.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
    draw_slider(c, 16.0 + ox, 100.0, w - 32.0, 24.0, vol_frac, th.info, th);

    // Audio Output 3-way pills
    c.draw_text(fonts, "Audio Output", 18.0 + ox, 142.0, 12.0 * ts, true, th.muted);
    let pw = (w - 48.0) / 3.0;
    for (i, label) in ["Speaker", "Earpiece", "Headset"].iter().enumerate() {
        let px = 16.0 + ox + (i as f32) * (pw + 8.0);
        let active = st.audio_port.eq_ignore_ascii_case(label);
        c.fill_rrect(px, 148.0, pw, 32.0, th.radius.min(10.0), if active { th.accent } else { th.surface });
        c.stroke_rrect(
            px,
            148.0,
            pw,
            32.0,
            th.radius.min(10.0),
            th.border_w,
            if active { th.accent } else { th.border },
        );
        c.draw_text_centered(
            fonts,
            label,
            px + pw * 0.5,
            169.0,
            12.5 * ts,
            true,
            if active { th.accent_fg } else { th.text },
        );
    }

    let r_wifi = quick_item_rect(3, w);
    let r_bt = quick_item_rect(4, w);
    let r_torch = quick_item_rect(5, w);
    let r_kbd = quick_item_rect(6, w);
    let r_autorot = quick_item_rect(7, w);
    let r_rot = quick_item_rect(8, w);
    let r_perf = quick_item_rect(9, w);
    let r_prof = quick_item_rect(10, w);
    let r_data = quick_item_rect(11, w);
    let r_themes = quick_item_rect(12, w);
    let r_cover = quick_item_rect(13, w);
    let r_cell = quick_item_rect(14, w);

    // Wi-Fi card
    let wbg = if st.wifi_enabled { th.ok_dim } else { th.surface };
    let wbd = if st.wifi_enabled { th.ok } else { th.border };
    c.fill_rrect(r_wifi.x + ox, r_wifi.y, r_wifi.w, r_wifi.h, th.radius, wbg);
    c.stroke_rrect(r_wifi.x + ox, r_wifi.y, r_wifi.w, r_wifi.h, th.radius, th.border_w, wbd);
    c.draw_icon_themed("wifi", r_wifi.x + ox + 20.0, r_wifi.y + 20.0, 18.0, if st.wifi_enabled { th.ok } else { th.muted }, wbg, th.accent);
    c.draw_text(fonts, if st.wifi_enabled { "Wi-Fi ON" } else { "Wi-Fi OFF" }, r_wifi.x + ox + 38.0, r_wifi.y + 25.0, 13.5 * ts, true, th.text);
    let sub_w = if !st.wifi_ssid.is_empty() {
        truncate(&st.wifi_ssid, 18)
    } else if st.wifi_enabled {
        "OK: Networks".into()
    } else {
        "Disabled".into()
    };
    c.draw_text(fonts, &sub_w, r_wifi.x + ox + 12.0, r_wifi.y + 42.0, 11.5, false, th.muted);
    c.fill_rrect(r_wifi.x + ox + 10.0, r_wifi.y + 48.0, r_wifi.w - 20.0, 22.0, 6.0, th.surface_hi);
    c.draw_text_centered(fonts, "Networks (OK) >", r_wifi.x + ox + r_wifi.w * 0.5, r_wifi.y + 63.0, 11.5, true, th.accent);

    // Bluetooth card
    let bbg = if st.bt_enabled { th.info_dim } else { th.surface };
    let bbd = if st.bt_enabled { th.info } else { th.border };
    c.fill_rrect(r_bt.x + ox, r_bt.y, r_bt.w, r_bt.h, th.radius, bbg);
    c.stroke_rrect(r_bt.x + ox, r_bt.y, r_bt.w, r_bt.h, th.radius, th.border_w, bbd);
    c.draw_icon_themed("bt", r_bt.x + ox + 19.0, r_bt.y + 20.0, 18.0, if st.bt_enabled { th.info } else { th.muted }, bbg, th.accent);
    c.draw_text(fonts, if st.bt_enabled { "BT ON" } else { "BT OFF" }, r_bt.x + ox + 36.0, r_bt.y + 25.0, 13.5 * ts, true, th.text);
    c.draw_text(fonts, if st.bt_enabled { "OK: Scan & Pair" } else { "Disabled" }, r_bt.x + ox + 12.0, r_bt.y + 42.0, 11.5, false, th.muted);
    c.fill_rrect(r_bt.x + ox + 10.0, r_bt.y + 48.0, r_bt.w - 20.0, 22.0, 6.0, th.surface_hi);
    c.draw_text_centered(fonts, "Devices (OK) >", r_bt.x + ox + r_bt.w * 0.5, r_bt.y + 63.0, 11.5, true, th.info);

    // Flashlight & Keys Light
    let tbg = if st.torch_on { th.accent_dim } else { th.surface };
    c.fill_rrect(r_torch.x + ox, r_torch.y, r_torch.w, r_torch.h, th.radius, tbg);
    c.stroke_rrect(r_torch.x + ox, r_torch.y, r_torch.w, r_torch.h, th.radius, th.border_w, if st.torch_on { th.accent } else { th.border });
    c.draw_icon_themed("torch", r_torch.x + ox + 22.0, r_torch.y + 25.0, 20.0, if st.torch_on { th.accent } else { th.muted }, tbg, th.accent);
    c.draw_text(fonts, if st.torch_on { "Flashlight ON" } else { "Flashlight" }, r_torch.x + ox + 40.0, r_torch.y + 30.0, 13.5 * ts, true, th.text);

    let kbg = if st.kbd_bl_on { th.accent_dim } else { th.surface };
    c.fill_rrect(r_kbd.x + ox, r_kbd.y, r_kbd.w, r_kbd.h, th.radius, kbg);
    c.stroke_rrect(r_kbd.x + ox, r_kbd.y, r_kbd.w, r_kbd.h, th.radius, th.border_w, if st.kbd_bl_on { th.accent } else { th.border });
    c.draw_text_centered(fonts, if st.kbd_bl_on { "Keys Light ON" } else { "Keys Light OFF" }, r_kbd.x + ox + r_kbd.w * 0.5, r_kbd.y + 30.0, 13.5 * ts, true, th.text);

    // Auto-Rotate & Manual Rotate
    let abg = if prefs.auto_rotate { th.ok_dim } else { th.surface };
    let abd = if prefs.auto_rotate { th.ok } else { th.border };
    c.fill_rrect(r_autorot.x + ox, r_autorot.y, r_autorot.w, r_autorot.h, th.radius, abg);
    c.stroke_rrect(r_autorot.x + ox, r_autorot.y, r_autorot.w, r_autorot.h, th.radius, th.border_w, abd);
    c.draw_text_centered(fonts, if prefs.auto_rotate { "Auto-Rot: ON" } else { "Auto-Rot: OFF" }, r_autorot.x + ox + r_autorot.w * 0.5, r_autorot.y + 21.0, 12.5 * ts, true, if prefs.auto_rotate { th.ok } else { th.text });
    c.draw_text_centered(fonts, "Sensor (STK8BA58)", r_autorot.x + ox + r_autorot.w * 0.5, r_autorot.y + 37.0, 10.5, false, th.muted);

    let rot_on = !prefs.auto_rotate && prefs.rotation != 0;
    c.fill_rrect(r_rot.x + ox, r_rot.y, r_rot.w, r_rot.h, th.radius, if rot_on { th.info_dim } else { th.surface });
    c.stroke_rrect(r_rot.x + ox, r_rot.y, r_rot.w, r_rot.h, th.radius, th.border_w, if rot_on { th.info } else { th.border });
    c.draw_text_centered(fonts, &format!("Rotate: {}", prefs.rotation_label()), r_rot.x + ox + r_rot.w * 0.5, r_rot.y + 21.0, 12.5 * ts, true, if rot_on { th.info } else { th.text });
    c.draw_text_centered(fonts, "Manual 0/90/180/270°", r_rot.x + ox + r_rot.w * 0.5, r_rot.y + 37.0, 10.5, false, th.muted);

    // Performance & Sound Profile
    let pbg = if prefs.perf_mode { th.accent_dim } else { th.surface };
    let pbd = if prefs.perf_mode { th.accent } else { th.ok };
    c.fill_rrect(r_perf.x + ox, r_perf.y, r_perf.w, r_perf.h, th.radius, pbg);
    c.stroke_rrect(r_perf.x + ox, r_perf.y, r_perf.w, r_perf.h, th.radius, th.border_w, pbd);
    c.draw_text_centered(fonts, if prefs.perf_mode { "PERFORMANCE" } else { "BALANCED" }, r_perf.x + ox + r_perf.w * 0.5, r_perf.y + 21.0, 12.5 * ts, true, if prefs.perf_mode { th.accent } else { th.ok });
    c.draw_text_centered(fonts, if prefs.perf_mode { "CPU+GPU Max" } else { "Power Saving" }, r_perf.x + ox + r_perf.w * 0.5, r_perf.y + 37.0, 10.5, false, th.muted);

    let prof_bg = if prefs.sound_profile == 0 { th.ok_dim } else if prefs.sound_profile == 1 { th.accent_dim } else { th.danger_dim };
    let prof_bd = if prefs.sound_profile == 0 { th.ok } else if prefs.sound_profile == 1 { th.accent } else { th.danger };
    c.fill_rrect(r_prof.x + ox, r_prof.y, r_prof.w, r_prof.h, th.radius, prof_bg);
    c.stroke_rrect(r_prof.x + ox, r_prof.y, r_prof.w, r_prof.h, th.radius, th.border_w, prof_bd);
    c.draw_text_centered(fonts, &format!("Mode: {}", prefs.sound_profile_label()), r_prof.x + ox + r_prof.w * 0.5, r_prof.y + 28.0, 13.0 * ts, true, prof_bd);

    // Mobile Data & Themes
    let dbg = if st.cell_data_on { th.accent_dim } else { th.surface };
    let dbd = if st.cell_data_on { th.accent } else { th.border };
    c.fill_rrect(r_data.x + ox, r_data.y, r_data.w, r_data.h, th.radius, dbg);
    c.stroke_rrect(r_data.x + ox, r_data.y, r_data.w, r_data.h, th.radius, th.border_w, dbd);
    c.draw_text_centered(fonts, if st.cell_data_on { "Mobile Data ON" } else { "Mobile Data OFF" }, r_data.x + ox + r_data.w * 0.5, r_data.y + 26.0, 12.2 * ts, true, if st.cell_data_on { th.accent } else { th.text });

    c.fill_rrect(r_themes.x + ox, r_themes.y, r_themes.w, r_themes.h, th.radius, th.surface_hi);
    c.stroke_rrect(r_themes.x + ox, r_themes.y, r_themes.w, r_themes.h, th.radius, th.border_w, th.accent);
    c.draw_icon_themed("palette", r_themes.x + ox + 20.0, r_themes.y + 21.0, 18.0, th.accent, th.surface_hi, th.info);
    c.draw_text(fonts, "Themes >", r_themes.x + ox + 38.0, r_themes.y + 26.0, 12.5 * ts, true, th.text);

    // Outer Cover Screen & SIM/Cell
    c.fill_rrect(r_cover.x + ox, r_cover.y, r_cover.w, r_cover.h, th.radius, th.surface_hi);
    c.stroke_rrect(r_cover.x + ox, r_cover.y, r_cover.w, r_cover.h, th.radius, th.border_w, th.info);
    c.draw_text_centered(fonts, "Outer Screen >", r_cover.x + ox + r_cover.w * 0.5, r_cover.y + 26.0, 12.5 * ts, true, th.text);

    let cell_ok = st.cell_reg == "registered";
    c.fill_rrect(r_cell.x + ox, r_cell.y, r_cell.w, r_cell.h, th.radius, if cell_ok { th.ok_dim } else { th.info_dim });
    c.stroke_rrect(r_cell.x + ox, r_cell.y, r_cell.w, r_cell.h, th.radius, th.border_w, if cell_ok { th.ok } else { th.info });
    let cell_lbl = if cell_ok {
        format!("{} {} >", truncate(&st.cell_oper, 8), if st.cell_tech.contains("4G") { "4G" } else if st.cell_tech.contains("3G") { "3G" } else { "2G" })
    } else {
        "SIM & Cell >".into()
    };
    c.draw_text_centered(fonts, &cell_lbl, r_cell.x + ox + r_cell.w * 0.5, r_cell.y + 26.0, 12.5 * ts, true, if cell_ok { th.ok } else { th.info });
}

#[allow(clippy::too_many_arguments)]
fn draw_quick_shade(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    focus: usize,
    alert_col: usize,
    notifs: &[NotifItem],
    dnd: bool,
    shade_scroll: f32,
    w: f32,
    h: f32,
    slide_y: f32,
) {
    let ts = prefs.text_mult().min(1.08);
    let ox = 0.0;
    let oy = slide_y - shade_scroll;
    let nlen = notifs.len();
    c.draw_text(fonts, "Quick Settings", 18.0 + ox, 28.0 + oy, 18.0 * ts, true, th.accent);

    // Top-right [Settings >] pill (x: w-118..w-16, y: 6..36)
    c.fill_rrect(w - 118.0 + ox, 6.0 + oy, 102.0, 30.0, th.radius.min(10.0), th.surface_hi);
    c.stroke_rrect(w - 118.0 + ox, 6.0 + oy, 102.0, 30.0, th.radius.min(10.0), 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "Settings >",
        w - 67.0 + ox,
        25.5 + oy,
        12.0 * ts,
        true,
        th.accent,
    );

    // Brightness slider (item 0)
    let r_bl = shade_item_rect(0, w, nlen);
    let bl_pct = ((st.brightness as f32 / st.brightness_max.max(1) as f32) * 100.0).round() as i32;
    c.draw_text(fonts, "Brightness", 18.0 + ox, r_bl.y - 6.0 + oy, 12.0 * ts, true, th.text);
    c.draw_text_right(
        fonts,
        &format!("{}%", bl_pct),
        w - 18.0 + ox,
        r_bl.y - 6.0 + oy,
        12.0 * ts,
        true,
        th.accent,
    );
    let bl_frac = ((st.brightness - 20) as f32 / (st.brightness_max.max(255) - 20) as f32).clamp(0.0, 1.0);
    draw_slider(c, r_bl.x + ox, r_bl.y + oy, r_bl.w, r_bl.h, bl_frac, th.accent, th);

    // Volume slider (item 1)
    let r_vol = shade_item_rect(1, w, nlen);
    c.draw_text(fonts, "Volume", 18.0 + ox, r_vol.y - 6.0 + oy, 12.0 * ts, true, th.text);
    c.draw_text_right(
        fonts,
        &format!("{}%", st.volume_pct),
        w - 18.0 + ox,
        r_vol.y - 6.0 + oy,
        12.0 * ts,
        true,
        th.info,
    );
    let vol_frac = (st.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
    draw_slider(c, r_vol.x + ox, r_vol.y + oy, r_vol.w, r_vol.h, vol_frac, th.info, th);

    // Audio Output 3-way pills (item 2)
    let r_aud = shade_item_rect(2, w, nlen);
    c.draw_text(fonts, "Audio Output", 18.0 + ox, r_aud.y - 6.0 + oy, 11.8 * ts, true, th.muted);
    let pw = (w - 48.0) / 3.0;
    for (i, label) in ["Speaker", "Earpiece", "Headset"].iter().enumerate() {
        let px = 16.0 + ox + (i as f32) * (pw + 8.0);
        let active = st.audio_port.eq_ignore_ascii_case(label);
        c.fill_rrect(
            px,
            r_aud.y + oy,
            pw,
            r_aud.h,
            th.radius.min(10.0),
            if active { th.accent } else { th.surface },
        );
        c.stroke_rrect(
            px,
            r_aud.y + oy,
            pw,
            r_aud.h,
            th.radius.min(10.0),
            th.border_w,
            if active { th.accent } else { th.border },
        );
        c.draw_text_centered(
            fonts,
            label,
            px + pw * 0.5,
            r_aud.y + oy + 23.0,
            12.5 * ts,
            true,
            if active { th.accent_fg } else { th.text },
        );
    }

    let r_wifi = shade_item_rect(3, w, nlen);
    let r_data = shade_item_rect(4, w, nlen);
    let r_bt = shade_item_rect(5, w, nlen);
    let r_torch = shade_item_rect(6, w, nlen);
    let r_kbd = shade_item_rect(7, w, nlen);
    let r_autorot = shade_item_rect(8, w, nlen);
    let r_rot = shade_item_rect(9, w, nlen);
    let r_perf = shade_item_rect(10, w, nlen);
    let r_prof = shade_item_rect(11, w, nlen);
    let r_alerts = shade_item_rect(12, w, nlen);

    // Wi-Fi card (item 3)
    let wbg = if st.wifi_enabled { th.ok_dim } else { th.surface };
    let wbd = if st.wifi_enabled { th.ok } else { th.border };
    c.fill_rrect(r_wifi.x + ox, r_wifi.y + oy, r_wifi.w, r_wifi.h, th.radius, wbg);
    c.stroke_rrect(r_wifi.x + ox, r_wifi.y + oy, r_wifi.w, r_wifi.h, th.radius, th.border_w, wbd);
    c.draw_icon_themed(
        "wifi",
        r_wifi.x + ox + 19.0,
        r_wifi.y + oy + 20.0,
        16.0,
        if st.wifi_enabled { th.ok } else { th.muted },
        wbg,
        th.accent,
    );
    c.draw_text(
        fonts,
        if st.wifi_enabled { "Wi-Fi" } else { "Wi-Fi Off" },
        r_wifi.x + ox + 35.0,
        r_wifi.y + oy + 24.0,
        12.5 * ts,
        true,
        th.text,
    );
    let sub_w = if !st.wifi_ssid.is_empty() {
        truncate(&st.wifi_ssid, 13)
    } else if st.wifi_enabled {
        "On".into()
    } else {
        "Disabled".into()
    };
    c.draw_text(fonts, &sub_w, r_wifi.x + ox + 10.0, r_wifi.y + oy + 44.0, 10.5, false, th.muted);

    // Mobile Data card (item 4 — right next to Wi-Fi & BT)
    let dbg = if st.cell_data_on { th.accent_dim } else { th.surface };
    let dbd = if st.cell_data_on { th.accent } else { th.border };
    c.fill_rrect(r_data.x + ox, r_data.y + oy, r_data.w, r_data.h, th.radius, dbg);
    c.stroke_rrect(r_data.x + ox, r_data.y + oy, r_data.w, r_data.h, th.radius, th.border_w, dbd);
    c.draw_icon_themed(
        "signal",
        r_data.x + ox + 19.0,
        r_data.y + oy + 20.0,
        16.0,
        if st.cell_data_on { th.accent } else { th.muted },
        dbg,
        th.ok,
    );
    c.draw_text(
        fonts,
        if st.cell_data_on { "Data ON" } else { "Data OFF" },
        r_data.x + ox + 35.0,
        r_data.y + oy + 24.0,
        12.5 * ts,
        true,
        if st.cell_data_on { th.accent } else { th.text },
    );
    let sub_d = if !st.cell_data_on {
        "Mobile Off".into()
    } else if st.cell_reg == "registered" {
        let tech = if st.cell_tech.contains("4G") {
            "4G LTE"
        } else if st.cell_tech.contains("3G") {
            "3G"
        } else {
            "2G"
        };
        format!("{} {}", truncate(&st.cell_oper, 6), tech)
    } else {
        "No SIM/Net".into()
    };
    c.draw_text(fonts, &sub_d, r_data.x + ox + 10.0, r_data.y + oy + 44.0, 10.5, false, th.muted);

    // Bluetooth card (item 5)
    let bbg = if st.bt_enabled { th.info_dim } else { th.surface };
    let bbd = if st.bt_enabled { th.info } else { th.border };
    c.fill_rrect(r_bt.x + ox, r_bt.y + oy, r_bt.w, r_bt.h, th.radius, bbg);
    c.stroke_rrect(r_bt.x + ox, r_bt.y + oy, r_bt.w, r_bt.h, th.radius, th.border_w, bbd);
    c.draw_icon_themed(
        "bt",
        r_bt.x + ox + 18.0,
        r_bt.y + oy + 20.0,
        16.0,
        if st.bt_enabled { th.info } else { th.muted },
        bbg,
        th.accent,
    );
    c.draw_text(
        fonts,
        if st.bt_enabled { "BT ON" } else { "BT OFF" },
        r_bt.x + ox + 33.0,
        r_bt.y + oy + 24.0,
        12.5 * ts,
        true,
        th.text,
    );
    c.draw_text(
        fonts,
        if st.bt_enabled { "Ready" } else { "Disabled" },
        r_bt.x + ox + 10.0,
        r_bt.y + oy + 44.0,
        10.5,
        false,
        th.muted,
    );

    // Flashlight card (item 6)
    let tbg = if st.torch_on { th.accent_dim } else { th.surface };
    c.fill_rrect(r_torch.x + ox, r_torch.y + oy, r_torch.w, r_torch.h, th.radius, tbg);
    c.stroke_rrect(
        r_torch.x + ox,
        r_torch.y + oy,
        r_torch.w,
        r_torch.h,
        th.radius,
        th.border_w,
        if st.torch_on { th.accent } else { th.border },
    );
    c.draw_icon_themed(
        "torch",
        r_torch.x + ox + 20.0,
        r_torch.y + oy + 19.0,
        17.0,
        if st.torch_on { th.accent } else { th.muted },
        tbg,
        th.accent,
    );
    c.draw_text(
        fonts,
        if st.torch_on { "Flashlight ON" } else { "Flashlight" },
        r_torch.x + ox + 36.0,
        r_torch.y + oy + 24.0,
        12.5 * ts,
        true,
        th.text,
    );

    // Keys Light card (item 7)
    let kbg = if st.kbd_bl_on { th.accent_dim } else { th.surface };
    c.fill_rrect(r_kbd.x + ox, r_kbd.y + oy, r_kbd.w, r_kbd.h, th.radius, kbg);
    c.stroke_rrect(
        r_kbd.x + ox,
        r_kbd.y + oy,
        r_kbd.w,
        r_kbd.h,
        th.radius,
        th.border_w,
        if st.kbd_bl_on { th.accent } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        if st.kbd_bl_on { "Keys Light ON" } else { "Keys Light OFF" },
        r_kbd.x + ox + r_kbd.w * 0.5,
        r_kbd.y + oy + 24.0,
        12.5 * ts,
        true,
        th.text,
    );

    // Auto-Rotate toggle (item 8)
    let abg = if prefs.auto_rotate { th.ok_dim } else { th.surface };
    let abd = if prefs.auto_rotate { th.ok } else { th.border };
    c.fill_rrect(r_autorot.x + ox, r_autorot.y + oy, r_autorot.w, r_autorot.h, th.radius, abg);
    c.stroke_rrect(r_autorot.x + ox, r_autorot.y + oy, r_autorot.w, r_autorot.h, th.radius, th.border_w, abd);
    c.draw_text_centered(
        fonts,
        if prefs.auto_rotate { "Auto-Rot: ON" } else { "Auto-Rot: OFF" },
        r_autorot.x + ox + r_autorot.w * 0.5,
        r_autorot.y + oy + 24.0,
        12.2 * ts,
        true,
        if prefs.auto_rotate { th.ok } else { th.text },
    );

    // Manual Screen Rotation (item 9)
    let rot_on = !prefs.auto_rotate && prefs.rotation != 0;
    c.fill_rrect(
        r_rot.x + ox,
        r_rot.y + oy,
        r_rot.w,
        r_rot.h,
        th.radius,
        if rot_on { th.info_dim } else { th.surface },
    );
    c.stroke_rrect(
        r_rot.x + ox,
        r_rot.y + oy,
        r_rot.w,
        r_rot.h,
        th.radius,
        th.border_w,
        if rot_on { th.info } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        &format!("Rotate: {}", prefs.rotation_label()),
        r_rot.x + ox + r_rot.w * 0.5,
        r_rot.y + oy + 24.0,
        12.2 * ts,
        true,
        if rot_on { th.info } else { th.text },
    );

    // Performance Mode (item 10)
    let pbg = if prefs.perf_mode { th.accent_dim } else { th.surface };
    let pbd = if prefs.perf_mode { th.accent } else { th.ok };
    c.fill_rrect(r_perf.x + ox, r_perf.y + oy, r_perf.w, r_perf.h, th.radius, pbg);
    c.stroke_rrect(r_perf.x + ox, r_perf.y + oy, r_perf.w, r_perf.h, th.radius, th.border_w, pbd);
    c.draw_text_centered(
        fonts,
        if prefs.perf_mode { "PERFORMANCE" } else { "BALANCED" },
        r_perf.x + ox + r_perf.w * 0.5,
        r_perf.y + oy + 24.0,
        12.2 * ts,
        true,
        if prefs.perf_mode { th.accent } else { th.ok },
    );

    // Sound Profile Mode (item 11)
    let prof_bg = if prefs.sound_profile == 0 {
        th.ok_dim
    } else if prefs.sound_profile == 1 {
        th.accent_dim
    } else {
        th.danger_dim
    };
    let prof_bd = if prefs.sound_profile == 0 {
        th.ok
    } else if prefs.sound_profile == 1 {
        th.accent
    } else {
        th.danger
    };
    c.fill_rrect(r_prof.x + ox, r_prof.y + oy, r_prof.w, r_prof.h, th.radius, prof_bg);
    c.stroke_rrect(r_prof.x + ox, r_prof.y + oy, r_prof.w, r_prof.h, th.radius, th.border_w, prof_bd);
    c.draw_text_centered(
        fonts,
        &format!("Mode: {}", prefs.sound_profile_label()),
        r_prof.x + ox + r_prof.w * 0.5,
        r_prof.y + oy + 24.0,
        12.2 * ts,
        true,
        prof_bd,
    );

    // Live Notifications (ALERTS) Panel right inside Quick Settings (item 12)
    let ax = r_alerts.x + ox;
    let ay = r_alerts.y + oy;
    c.fill_rrect(ax, ay, r_alerts.w, r_alerts.h, th.radius + 1.0, th.surface);
    c.stroke_rrect(
        ax,
        ay,
        r_alerts.w,
        r_alerts.h,
        th.radius + 1.0,
        th.border_w,
        if focus == 12 { th.info } else { th.border },
    );

    let title_lbl = if notifs.is_empty() {
        "ALERTS".to_string()
    } else {
        format!("ALERTS ({})", notifs.len())
    };
    c.draw_text(fonts, &title_lbl, ax + 12.0, ay + 22.0, 12.5 * ts, true, th.info);

    // Interactive Alert header pills: [DND]  [Clear]  [All >]
    let dnd_x = w - 186.0 + ox;
    let clr_x = w - 122.0 + ox;
    let all_x = w - 62.0 + ox;
    let pill_y = ay + 6.0;

    let dnd_foc = focus == 12 && alert_col == 1;
    c.fill_rrect(
        dnd_x,
        pill_y,
        56.0,
        22.0,
        th.radius_sm,
        if dnd { th.danger_dim } else if dnd_foc { th.accent_dim } else { th.surface_hi },
    );
    c.stroke_rrect(
        dnd_x,
        pill_y,
        56.0,
        22.0,
        th.radius_sm,
        if dnd_foc { 2.0 } else { 1.0 },
        if dnd_foc { th.accent } else if dnd { th.danger } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        if dnd { "DND ON" } else { "DND" },
        dnd_x + 28.0,
        pill_y + 15.0,
        10.5,
        true,
        if dnd { th.danger } else { th.text },
    );

    let clr_foc = focus == 12 && alert_col == 2;
    c.fill_rrect(
        clr_x,
        pill_y,
        54.0,
        22.0,
        th.radius_sm,
        if clr_foc { th.accent_dim } else { th.surface_hi },
    );
    c.stroke_rrect(
        clr_x,
        pill_y,
        54.0,
        22.0,
        th.radius_sm,
        if clr_foc { 2.0 } else { 1.0 },
        if clr_foc { th.accent } else { th.border },
    );
    c.draw_text_centered(fonts, "Clear", clr_x + 27.0, pill_y + 15.0, 10.5, true, th.text);

    let all_foc = focus == 12 && alert_col == 0;
    c.fill_rrect(
        all_x,
        pill_y,
        40.0,
        22.0,
        th.radius_sm,
        if all_foc { th.info_dim } else { th.surface_hi },
    );
    c.stroke_rrect(
        all_x,
        pill_y,
        40.0,
        22.0,
        th.radius_sm,
        if all_foc { 2.0 } else { 1.0 },
        if all_foc { th.accent } else { th.info },
    );
    c.draw_text_centered(fonts, "All>", all_x + 20.0, pill_y + 15.0, 10.5, true, th.info);

    // Subtle divider under Alerts header
    c.fill_rrect(ax + 10.0, ay + 33.0, r_alerts.w - 20.0, 1.0, 0.0, th.border);

    if notifs.is_empty() {
        c.draw_text_centered(
            fonts,
            if dnd {
                "Do Not Disturb is ON — alerts paused"
            } else {
                "No recent notifications"
            },
            ax + r_alerts.w * 0.5,
            ay + (r_alerts.h + 34.0) * 0.5,
            12.5 * ts,
            false,
            th.muted,
        );
    } else {
        for (i, item) in notifs.iter().take(6).enumerate() {
            let iy = ay + 42.0 + (i as f32) * 54.0;
            c.fill_rrect(ax + 10.0, iy, r_alerts.w - 20.0, 48.0, th.radius_sm, th.surface_hi);
            let head = if item.app.is_empty() {
                truncate(&item.summary, 36)
            } else {
                format!("{}: {}", truncate(&item.app, 12), truncate(&item.summary, 24))
            };
            c.draw_text(fonts, &head, ax + 18.0, iy + 20.0, 12.2 * ts, true, th.text);
            let sub = if item.body.is_empty() {
                "Tap to open Alerts".to_string()
            } else {
                truncate(&item.body, 42)
            };
            c.draw_text(fonts, &sub, ax + 18.0, iy + 39.0, 11.0 * ts, false, th.muted);
        }
    }

    // Subtle right-edge scrollbar thumb for vertical shade scrolling
    let view_h = (h - 32.0).max(200.0);
    let content_h = shade_content_height(nlen);
    if content_h > view_h + 2.0 {
        let track_y = 8.0 + slide_y.max(0.0);
        let track_h = (view_h - 16.0).max(40.0);
        let thumb_h = ((view_h / content_h) * track_h).clamp(28.0, track_h);
        let max_sc = (content_h - view_h).max(1.0);
        let frac = (shade_scroll / max_sc).clamp(0.0, 1.0);
        let thumb_y = track_y + frac * (track_h - thumb_h);
        c.fill_rrect(w - 5.0, track_y, 3.0, track_h, 1.5, th.border);
        c.fill_rrect(w - 5.0, thumb_y, 3.0, thumb_h, 1.5, th.accent);
    }
}

fn draw_shade_handle(c: &mut Canvas, _fonts: &mut FontCache, th: &Theme, w: f32, h: f32, slide_y: f32) {
    // Clean transparent bottom pull handle — just a subtle centered pill line, zero text/bar clutter
    let hy = h - 10.0 + slide_y;
    c.fill_rrect(
        w * 0.5 - 34.0,
        hy,
        68.0,
        4.0,
        2.0,
        Rgba(th.text.0, th.text.1, th.text.2, 165),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_settings_hub(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    lock_ui: &LockUiState,
    focus: usize,
    w: f32,
    ox: f32,
) {
    let ts = prefs.text_mult().min(1.06);
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 36.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Home", 58.0 + ox, 33.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Settings", w * 0.5 + ox, 34.0, 17.5 * ts, true, th.accent);

    let scroll_lbl = if prefs.home_scroll_horiz { "Horiz" } else { "Vert" };
    let wifi_sub = if !st.wifi_ssid.is_empty() {
        format!("Connected: {}", truncate(&st.wifi_ssid, 20))
    } else if st.wifi_enabled {
        "Wi-Fi On — scan networks".into()
    } else {
        "Wi-Fi Off".into()
    };
    let cell_sub = if st.cell_reg == "registered" {
        format!(
            "{} {}  •  Data {}",
            truncate(&st.cell_oper, 12),
            st.cell_tech,
            if st.cell_data_on { "ON" } else { "OFF" }
        )
    } else {
        format!("SIM & Mobile Data ({})", if st.cell_data_on { "ON" } else { "OFF" })
    };
    let lock_sub = if lock_ui.cfg.is_armed() {
        format!(
            "{}  •  On Open: {}",
            lock_ui.cfg.mode.label(),
            if lock_ui.cfg.lock_on_open { "ON" } else { "OFF" }
        )
    } else {
        "Off — PIN, Pattern, or D-Pad".into()
    };

    let rows: [(&str, &str, String, Rgba); 10] = [
        (
            "palette",
            "Themes",
            format!("{} ({} themes)", prefs.theme.label(), ThemeId::ALL.len()),
            th.accent,
        ),
        (
            "settings",
            "Personalization & Icons",
            format!(
                "Pack: {}  •  Grid {}  •  Anim: {}",
                prefs.icon_pack_label(),
                prefs.home_grid_label(),
                prefs.anim_style_label()
            ),
            th.purple,
        ),
        (
            "apps",
            "Home Apps Organizer",
            "Reorder, hide, or add apps".into(),
            th.info,
        ),
        ("wifi", "Wi-Fi Networks", wifi_sub, th.ok),
        (
            "bt",
            "Bluetooth Devices",
            if st.bt_enabled {
                "Bluetooth On — scan & pair".into()
            } else {
                "Bluetooth Off".into()
            },
            th.info,
        ),
        ("signal", "SIM, Cellular & Data", cell_sub, th.ok),
        (
            "phone",
            "Outer Cover Screen",
            format!("Theme: {}  •  {}", prefs.cover_theme.label(), prefs.cover_style.label()),
            th.accent,
        ),
        (
            "clock",
            "Date, Time & Region",
            format!(
                "{}  •  {}  •  Scroll {}",
                st.time_str,
                if prefs.clock_24h { "24h" } else { "12h" },
                scroll_lbl
            ),
            th.info,
        ),
        ("lock", "Security & Lock Screen", lock_sub, th.purple),
        (
            "system",
            "System & Power",
            format!("Battery {}%  •  Reboot / Power Off", st.bat_pct),
            th.danger,
        ),
    ];

    for (idx, (icon, title, sub, col)) in rows.iter().enumerate() {
        let y = 54.0 + (idx as f32) * 47.0;
        let foc = idx == focus;
        let bg = if foc { th.surface_hi } else { th.surface };
        c.fill_rrect(16.0 + ox, y, w - 32.0, 42.0, th.radius, bg);
        c.stroke_rrect(
            16.0 + ox,
            y,
            w - 32.0,
            42.0,
            th.radius,
            if foc { 2.0 } else { th.border_w },
            if foc { th.accent } else { th.border },
        );
        c.draw_icon_themed(icon, 36.0 + ox, y + 21.0, 18.0, *col, bg, th.accent);
        c.draw_text(fonts, title, 58.0 + ox, y + 19.0, 13.2 * ts, true, th.text);
        c.draw_text(fonts, &truncate(sub, 42), 58.0 + ox, y + 35.0, 10.2 * ts, false, th.muted);
        c.draw_text_right(fonts, ">", w - 28.0 + ox, y + 27.0, 14.5, true, th.muted);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_security_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    lock_ui: &LockUiState,
    focus: usize,
    w: f32,
    ox: f32,
) {
    let ts = prefs.text_mult().min(1.08);
    c.fill_rrect(16.0 + ox, 10.0, 96.0, 36.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Settings", 64.0 + ox, 33.0, 13.0, true, th.text);
    c.draw_text_centered(fonts, "Security & Lock", w * 0.5 + 24.0 + ox, 34.0, 17.0 * ts, true, th.accent);

    // Status card
    let armed = lock_ui.cfg.is_armed();
    c.fill_rrect(16.0 + ox, 54.0, w - 32.0, 66.0, th.radius, th.surface);
    c.stroke_rrect(16.0 + ox, 54.0, w - 32.0, 66.0, th.radius, 1.5, if armed { th.ok } else { th.border });
    c.draw_icon_themed(
        "lock",
        40.0 + ox,
        87.0,
        22.0,
        if armed { th.ok } else { th.muted },
        th.surface,
        th.accent,
    );
    let status_title = if armed {
        format!("Armed: {}", lock_ui.cfg.mode.label())
    } else {
        "Privacy Lock Disabled".into()
    };
    c.draw_text(
        fonts,
        &status_title,
        66.0 + ox,
        82.0,
        14.2 * ts,
        true,
        if armed { th.ok } else { th.text },
    );
    c.draw_text(
        fonts,
        if armed {
            "Locks automatically when opening flip lid or Lock Now"
        } else {
            "Pick PIN, Touch Pattern, or D-Pad Combo below"
        },
        66.0 + ox,
        104.0,
        10.8 * ts,
        false,
        th.muted,
    );

    let rows: [(&str, String, Rgba); 6] = [
        (
            "Numeric PIN (Keypad / Touch)",
            if armed && lock_ui.cfg.mode == LockMode::Pin {
                "ACTIVE • Change >".into()
            } else {
                "Set PIN >".into()
            },
            if armed && lock_ui.cfg.mode == LockMode::Pin { th.ok } else { th.accent },
        ),
        (
            "Touch Pattern (3x3 Grid)",
            if armed && lock_ui.cfg.mode == LockMode::Pattern {
                "ACTIVE • Change >".into()
            } else {
                "Set Pattern >".into()
            },
            if armed && lock_ui.cfg.mode == LockMode::Pattern { th.ok } else { th.purple },
        ),
        (
            "D-Pad Combo (Arrows)",
            if armed && lock_ui.cfg.mode == LockMode::Dpad {
                "ACTIVE • Change >".into()
            } else {
                "Set Combo >".into()
            },
            if armed && lock_ui.cfg.mode == LockMode::Dpad { th.ok } else { th.info },
        ),
        (
            "Disable Lock Screen",
            if armed { "Turn Off".into() } else { "Already Off".into() },
            if armed { th.danger } else { th.muted },
        ),
        (
            "Lock When Flip Opens",
            if lock_ui.cfg.lock_on_open { "ON".into() } else { "OFF".into() },
            if lock_ui.cfg.lock_on_open { th.ok } else { th.muted },
        ),
        (
            "Lock Now",
            if armed { "Lock Screen >".into() } else { "Set a lock first".into() },
            if armed { th.accent } else { th.muted },
        ),
    ];

    for (idx, (title, val, col)) in rows.iter().enumerate() {
        let y = 132.0 + (idx as f32) * 52.0;
        let foc = idx == focus;
        let bg = if foc { th.surface_hi } else { th.surface };
        c.fill_rrect(16.0 + ox, y, w - 32.0, 46.0, th.radius, bg);
        c.stroke_rrect(
            16.0 + ox,
            y,
            w - 32.0,
            46.0,
            th.radius,
            if foc { 2.0 } else { th.border_w },
            if foc { th.accent } else { th.border },
        );
        c.draw_text(fonts, title, 28.0 + ox, y + 28.0, 13.0 * ts, true, th.text);
        c.draw_text_right(fonts, val, w - 28.0 + ox, y + 28.0, 11.8 * ts, true, *col);
    }

    // In-call proximity / light sensor ear-guard status info
    let sensor_txt = match read_prox_and_light() {
        Some((p, l)) if p >= 0 && l >= 0 => format!("Ear Guard: Active (Prox {} • Light {})", p, l),
        Some((p, _)) if p >= 0 => format!("Ear Guard: Active (Prox {})", p),
        Some((_, l)) if l >= 0 => format!("Ear Guard: Light ({} lux)", l),
        _ => "Ear Guard: Waiting for ALS/PS sensor".into(),
    };
    c.fill_rrect(16.0 + ox, 452.0, w - 32.0, 50.0, th.radius, th.surface);
    c.stroke_rrect(16.0 + ox, 452.0, w - 32.0, 50.0, th.radius, th.border_w, th.border);
    c.draw_text(fonts, &sensor_txt, 28.0 + ox, 474.0, 11.2 * ts, true, th.info);
    c.draw_text(
        fonts,
        "Blanks screen & blocks ear touches during handset calls",
        28.0 + ox,
        493.0,
        10.2 * ts,
        false,
        th.muted,
    );
}

fn draw_slider(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, col: Rgba, th: &Theme) {
    let r = h * 0.5;
    c.fill_rrect(x, y, w, h, r, th.surface);
    c.stroke_rrect(x, y, w, h, r, th.border_w, th.border);
    let fw = (w * frac).max(h);
    c.fill_rrect(x, y, fw, h, r, col);
    let kx = (x + fw - r).clamp(x + r, x + w - r);
    c.fill_circle(kx, y + r, r - 4.0, if th.is_light { th.accent_fg } else { th.text });
}

#[allow(clippy::too_many_arguments)]
fn draw_themes_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    focus: usize,
    theme_scroll: usize,
    w: f32,
    ox: f32,
) {
    let n = ThemeId::ALL.len();
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Themes", w * 0.5 + ox, 35.0, 18.0, true, th.accent);
    c.fill_rrect(w - 118.0 + ox, 10.0, 102.0, 38.0, th.radius.min(10.0), th.accent_dim);
    c.stroke_rrect(w - 118.0 + ox, 10.0, 102.0, 38.0, th.radius.min(10.0), th.border_w, th.accent);
    c.draw_text_centered(fonts, "Style >", w - 67.0 + ox, 34.0, 13.0, true, th.accent);

    let total_pages = n.div_ceil(7);
    let cur_page = (theme_scroll / 7) + 1;
    let active_idx = ThemeId::ALL.iter().position(|&t| t == prefs.theme).unwrap_or(0) + 1;
    let shown_idx = if focus < n { focus + 1 } else { active_idx };
    c.draw_text(
        fonts,
        &format!("General Theme ({}/{})  •  Page {}/{}", shown_idx, n, cur_page, total_pages),
        18.0 + ox,
        60.0,
        11.2,
        true,
        th.muted,
    );

    for row in 0..7 {
        let idx = theme_scroll + row;
        if idx >= n {
            break;
        }
        let tid = ThemeId::ALL[idx];
        let preview = Theme::from_id(tid);
        let selected = prefs.theme == tid;
        let ry = 66.0 + (row as f32) * 58.0;
        let rx = 16.0 + ox;
        let rw = w - 32.0;

        c.fill_rrect(rx, ry, rw, 52.0, th.radius, if selected { th.surface_hi } else { th.surface });
        c.stroke_rrect(
            rx,
            ry,
            rw,
            52.0,
            th.radius,
            if selected { 2.5 } else { th.border_w },
            if selected { th.accent } else { th.border },
        );

        // Live color swatch (background + surface + accent dot)
        c.fill_rrect(rx + 10.0, ry + 8.0, 36.0, 36.0, 7.0, preview.bg);
        c.fill_rrect(rx + 14.0, ry + 26.0, 28.0, 14.0, 4.0, preview.surface);
        c.stroke_rrect(rx + 10.0, ry + 8.0, 36.0, 36.0, 7.0, 1.5, preview.accent);
        c.fill_circle(rx + 28.0, ry + 20.0, 6.5, preview.accent);

        c.draw_text(fonts, tid.label(), rx + 56.0, ry + 23.0, 14.5, true, th.text);
        c.draw_text(fonts, &truncate(tid.subtitle(), 36), rx + 56.0, ry + 41.0, 11.0, false, th.muted);

        if selected {
            c.draw_text_right(fonts, "ACTIVE", rx + rw - 14.0, ry + 31.0, 11.5, true, th.accent);
        }
    }

    // Spacious bottom page controls (y: 478..522)
    let py = 478.0;
    c.fill_rrect(16.0 + ox, py, 124.0, 42.0, th.radius.min(10.0), th.surface_hi);
    c.stroke_rrect(16.0 + ox, py, 124.0, 42.0, th.radius.min(10.0), 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "< Prev",
        78.0 + ox,
        py + 26.0,
        13.5,
        true,
        if theme_scroll > 0 { th.accent } else { th.muted },
    );

    c.draw_text_centered(
        fonts,
        &format!("{} / {}", cur_page, total_pages),
        w * 0.5 + ox,
        py + 26.0,
        13.5,
        true,
        th.text,
    );

    c.fill_rrect(w - 140.0 + ox, py, 124.0, 42.0, th.radius.min(10.0), th.surface_hi);
    c.stroke_rrect(w - 140.0 + ox, py, 124.0, 42.0, th.radius.min(10.0), 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "Next >",
        w - 78.0 + ox,
        py + 26.0,
        13.5,
        true,
        if theme_scroll + 7 < n { th.accent } else { th.muted },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_customize_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    focus: usize,
    cust_scroll: usize,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Personalization", w * 0.5 + ox, 35.0, 16.5, true, th.accent);
    c.fill_rrect(w - 110.0 + ox, 10.0, 94.0, 38.0, th.radius.min(10.0), th.danger_dim);
    c.stroke_rrect(w - 110.0 + ox, 10.0, 94.0, 38.0, th.radius.min(10.0), 1.2, th.danger);
    c.draw_text_centered(fonts, "Defaults", w - 63.0 + ox, 34.0, 12.5, true, th.danger);

    c.draw_text_centered(
        fonts,
        "Up/Down: Select  •  Left / Right (< >): Prev / Next",
        w * 0.5 + ox,
        64.0,
        11.0,
        false,
        th.muted,
    );

    let items: [(&str, &str, bool); 16] = [
        ("Icon Pack", prefs.icon_pack_label(), prefs.icon_pack != 0),
        ("Icon Shape", if prefs.icon_shape == 0 { "Auto" } else { prefs.icon_shape_label() }, prefs.icon_shape != 0),
        ("Icon Style", if prefs.icon_style == 0 { "Auto" } else { prefs.icon_style_label() }, prefs.icon_style != 0),
        ("Accent", prefs.accent_override_label(), prefs.accent_override != 0),
        ("Font", prefs.font_style.label(), prefs.font_style != crate::theme::FontStyle::Default),
        ("Pattern", prefs.bg_pattern_label(), prefs.bg_pattern != 0),
        ("Corners", if prefs.sharp_corners { "Sharp" } else { "Theme" }, prefs.sharp_corners),
        ("Borders", if prefs.bold_borders { "Bold" } else { "Theme" }, prefs.bold_borders),
        ("Text Size", prefs.text_scale_label(), prefs.text_scale != 1),
        ("UI Size", prefs.ui_scale_label(), prefs.ui_scale != 1),
        ("Home Grid", prefs.home_grid_label(), prefs.home_grid != 0),
        ("Home Scroll", if prefs.home_scroll_horiz { "Horiz" } else { "Vert" }, prefs.home_scroll_horiz),
        ("Animations", prefs.anim_style_label(), prefs.animations),
        ("Clock", if prefs.clock_24h { "24-hour" } else { "12-hour" }, prefs.clock_24h),
        ("Haptics", if prefs.haptics { "ON" } else { "OFF" }, prefs.haptics),
        ("UI Sounds", if prefs.ui_sounds { "ON" } else { "OFF" }, prefs.ui_sounds),
    ];

    let total = items.len();
    let scroll = cust_scroll.min(total.saturating_sub(7));
    for row in 0..7 {
        let i = scroll + row;
        if i >= total {
            break;
        }
        let (k, v, custom) = items[i];
        let rx = 16.0 + ox;
        let ry = 74.0 + (row as f32) * 56.0;
        let rw = w - 32.0;
        let is_foc = i == focus;
        c.fill_rrect(
            rx,
            ry,
            rw,
            50.0,
            th.radius.min(10.0),
            if is_foc || custom { th.surface_hi } else { th.surface },
        );
        c.stroke_rrect(
            rx,
            ry,
            rw,
            50.0,
            th.radius.min(10.0),
            if is_foc { 2.0 } else { th.border_w },
            if is_foc || custom { th.accent } else { th.border },
        );
        c.draw_text(fonts, k, rx + 14.0, ry + 30.0, 14.0, true, if is_foc { th.accent } else { th.text });

        // Bidirectional value stepper: [ < ]   Value   [ > ]
        let prev_x = w - 216.0 + ox;
        let next_x = w - 58.0 + ox;
        let val_cx = w - 116.0 + ox;
        c.fill_rrect(prev_x, ry + 9.0, 34.0, 32.0, th.radius_sm, th.surface);
        c.stroke_rrect(prev_x, ry + 9.0, 34.0, 32.0, th.radius_sm, 1.0, if is_foc { th.accent } else { th.border });
        c.draw_text_centered(fonts, "<", prev_x + 17.0, ry + 30.0, 15.0, true, if is_foc { th.accent } else { th.text });

        c.draw_text_centered(
            fonts,
            &truncate(v, 16),
            val_cx,
            ry + 30.0,
            13.0,
            true,
            if custom { th.accent } else { th.text },
        );

        c.fill_rrect(next_x, ry + 9.0, 34.0, 32.0, th.radius_sm, th.surface);
        c.stroke_rrect(next_x, ry + 9.0, 34.0, 32.0, th.radius_sm, 1.0, if is_foc { th.accent } else { th.border });
        c.draw_text_centered(fonts, ">", next_x + 17.0, ry + 30.0, 15.0, true, if is_foc { th.accent } else { th.text });
    }

    // Bottom pager bar
    let py = 474.0;
    let bw = (w - 150.0) * 0.5;
    c.fill_rrect(16.0 + ox, py, bw, 40.0, th.radius_sm, th.surface);
    c.stroke_rrect(16.0 + ox, py, bw, 40.0, th.radius_sm, 1.2, if scroll > 0 { th.accent } else { th.border });
    c.draw_text_centered(
        fonts,
        "< Prev",
        16.0 + ox + bw * 0.5,
        py + 25.0,
        13.0,
        true,
        if scroll > 0 { th.accent } else { th.muted },
    );

    c.draw_text_centered(
        fonts,
        &format!("{}-{} / {}", scroll + 1, (scroll + 7).min(total), total),
        w * 0.5 + ox,
        py + 25.0,
        12.5,
        true,
        th.muted,
    );

    c.fill_rrect(w - 16.0 - bw + ox, py, bw, 40.0, th.radius_sm, th.surface);
    c.stroke_rrect(
        w - 16.0 - bw + ox,
        py,
        bw,
        40.0,
        th.radius_sm,
        1.2,
        if scroll + 7 < total { th.accent } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        "Next >",
        w - 16.0 - bw * 0.5 + ox,
        py + 25.0,
        13.0,
        true,
        if scroll + 7 < total { th.accent } else { th.muted },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_home_edit_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    prefs: &Prefs,
    home_apps: &[HomeApp],
    he: &HomeEditUi,
    w: f32,
    body_h: f32,
    ox: f32,
) {
    // Header: < Back | Home Apps | Reset
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 36.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 33.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Home Apps", w * 0.5 + ox, 34.0, 17.0, true, th.accent);
    c.fill_rrect(w - 98.0 + ox, 10.0, 82.0, 36.0, th.radius.min(10.0), th.danger_dim);
    c.stroke_rrect(w - 98.0 + ox, 10.0, 82.0, 36.0, th.radius.min(10.0), 1.2, th.danger);
    c.draw_text_centered(fonts, "Reset", w - 57.0 + ox, 33.0, 12.5, true, th.danger);

    // 2 Mode tabs: [ My Home Apps ] | [ + Add System App ]
    let bw = (w - 42.0) * 0.5;
    c.fill_rrect(
        16.0 + ox,
        56.0,
        bw,
        34.0,
        th.radius_sm,
        if !he.add_mode { th.accent } else { th.surface },
    );
    c.stroke_rrect(16.0 + ox, 56.0, bw, 34.0, th.radius_sm, 1.2, th.accent);
    c.draw_text_centered(
        fonts,
        &format!("My Home ({})", home_apps.len()),
        16.0 + ox + bw * 0.5,
        78.0,
        12.5,
        true,
        if !he.add_mode { th.accent_fg } else { th.text },
    );

    c.fill_rrect(
        26.0 + ox + bw,
        56.0,
        bw,
        34.0,
        th.radius_sm,
        if he.add_mode { th.ok } else { th.surface },
    );
    c.stroke_rrect(26.0 + ox + bw, 56.0, bw, 34.0, th.radius_sm, 1.2, th.ok);
    c.draw_text_centered(
        fonts,
        &format!("+ Add App ({})", he.sys_apps.len()),
        26.0 + ox + bw * 1.5,
        78.0,
        12.5,
        true,
        if he.add_mode { th.accent_fg } else { th.ok },
    );

    let sub_hint = if !he.msg.is_empty() {
        he.msg.as_str()
    } else if he.add_mode {
        "Tap or press OK to add any system app to Home"
    } else {
        "D-Pad L/R: Hide/Up/Dn • SoftKey: +Add App"
    };
    c.draw_text(fonts, &truncate(sub_hint, 44), 18.0 + ox, 100.0, 11.2, false, th.info);

    if he.add_mode {
        if he.sys_apps.is_empty() {
            c.draw_text_centered(fonts, "No .desktop apps found", w * 0.5 + ox, 220.0, 14.0, false, th.muted);
        }
        for (vis, app) in he.sys_apps.iter().skip(he.scroll).take(6).enumerate() {
            let ry = 104.0 + (vis as f32) * 60.0;
            let on_home = home_apps
                .iter()
                .any(|h| (h.id == app.id || h.exec == app.exec) && !h.hidden);
            let (fg, badge_bg) = tile_colors(app.tone, th);
            let bg = if on_home { th.ok_dim } else { th.surface };
            let bd = if on_home { th.ok } else { th.border };
            c.fill_rrect(16.0 + ox, ry, w - 32.0, 54.0, th.radius.min(12.0), bg);
            c.stroke_rrect(16.0 + ox, ry, w - 32.0, 54.0, th.radius.min(12.0), th.border_w, bd);
            c.draw_icon_badge(
                &app.icon,
                44.0 + ox,
                ry + 27.0,
                16.0,
                fg,
                badge_bg,
                bg,
                th.border,
                th.accent,
                th.text,
                th.is_light,
                prefs.icon_shape,
                prefs.icon_style,
                prefs.effective_icon_pack(),
            );
            c.draw_text(fonts, &truncate(&app.name, 20), 70.0 + ox, ry + 25.0, 14.0, true, th.text);
            c.draw_text(
                fonts,
                &truncate(app.exec.strip_prefix("cmd:").unwrap_or(&app.exec), 26),
                70.0 + ox,
                ry + 43.0,
                10.8,
                false,
                th.muted,
            );
            c.draw_text_right(
                fonts,
                if on_home { "ON HOME" } else { "+ ADD" },
                w - 26.0 + ox,
                ry + 32.0,
                12.0,
                true,
                if on_home { th.ok } else { th.accent },
            );
        }
    } else {
        for (vis, app) in home_apps.iter().skip(he.scroll).take(6).enumerate() {
            let ry = 104.0 + (vis as f32) * 60.0;
            let (fg, badge_bg) = tile_colors(app.tone, th);
            let bg = if app.hidden { th.surface } else { th.surface_hi };
            let bd = if app.hidden { th.border } else { th.accent_dim };
            c.fill_rrect(16.0 + ox, ry, w - 32.0, 54.0, th.radius.min(12.0), bg);
            c.stroke_rrect(16.0 + ox, ry, w - 32.0, 54.0, th.radius.min(12.0), th.border_w, bd);
            c.draw_icon_badge(
                &app.icon,
                42.0 + ox,
                ry + 27.0,
                16.0,
                if app.hidden { th.muted } else { fg },
                if app.hidden { th.surface } else { badge_bg },
                bg,
                th.border,
                th.accent,
                if app.hidden { th.muted } else { th.text },
                th.is_light,
                prefs.icon_shape,
                prefs.icon_style,
                prefs.effective_icon_pack(),
            );
            c.draw_text(
                fonts,
                &truncate(&app.name, 14),
                66.0 + ox,
                ry + 25.0,
                13.8,
                true,
                if app.hidden { th.muted } else { th.text },
            );
            c.draw_text(
                fonts,
                if app.hidden { "Hidden (tap to show)" } else { "Visible on Home" },
                66.0 + ox,
                ry + 43.0,
                10.5,
                false,
                if app.hidden { th.danger } else { th.ok },
            );

            // [Up] [Dn] [Hide/Del] compact right-side action buttons
            c.fill_rrect(w - 154.0 + ox, ry + 11.0, 38.0, 32.0, 7.0, th.surface);
            c.stroke_rrect(w - 154.0 + ox, ry + 11.0, 38.0, 32.0, 7.0, 1.0, th.border);
            c.draw_text_centered(fonts, "Up", w - 135.0 + ox, ry + 32.0, 11.5, true, th.accent);

            c.fill_rrect(w - 110.0 + ox, ry + 11.0, 38.0, 32.0, 7.0, th.surface);
            c.stroke_rrect(w - 110.0 + ox, ry + 11.0, 38.0, 32.0, 7.0, 1.0, th.border);
            c.draw_text_centered(fonts, "Dn", w - 91.0 + ox, ry + 32.0, 11.5, true, th.accent);

            let (lbl, col, fbg) = if !app.builtin {
                ("Del", th.danger, th.danger_dim)
            } else if app.hidden {
                ("Show", th.ok, th.ok_dim)
            } else {
                ("Hide", th.muted, th.surface)
            };
            c.fill_rrect(w - 66.0 + ox, ry + 11.0, 42.0, 32.0, 7.0, fbg);
            c.stroke_rrect(w - 66.0 + ox, ry + 11.0, 42.0, 32.0, 7.0, 1.0, col);
            c.draw_text_centered(fonts, lbl, w - 45.0 + ox, ry + 32.0, 11.0, true, col);
        }
    }

    // Bottom scroll bar for touch
    let total = if he.add_mode { he.sys_apps.len() } else { home_apps.len() };
    let py = body_h - 36.0;
    c.fill_rrect(16.0 + ox, py, bw, 28.0, th.radius_sm, th.surface);
    c.stroke_rrect(16.0 + ox, py, bw, 28.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "< Prev",
        16.0 + ox + bw * 0.5,
        py + 19.0,
        12.0,
        true,
        if he.scroll > 0 { th.accent } else { th.muted },
    );
    c.fill_rrect(26.0 + ox + bw, py, bw, 28.0, th.radius_sm, th.surface);
    c.stroke_rrect(26.0 + ox + bw, py, bw, 28.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(
        fonts,
        "Next >",
        26.0 + ox + bw * 1.5,
        py + 19.0,
        12.0,
        true,
        if he.scroll + 6 < total { th.accent } else { th.muted },
    );
}

fn draw_wifi_list(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    scroll: usize,
    _focus: usize,
    w: f32,
    body_h: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text_centered(fonts, "Wi-Fi Networks", w * 0.5 + ox, 35.0, 17.5, true, th.accent);

    // Keyboard-focusable top action pills: [Wi-Fi ON/OFF] | [Scan Networks]
    let bw = (w - 42.0) * 0.5;
    c.fill_rrect(16.0 + ox, 58.0, bw, 36.0, th.radius_sm, if st.wifi_enabled { th.ok_dim } else { th.surface });
    c.stroke_rrect(16.0 + ox, 58.0, bw, 36.0, th.radius_sm, th.border_w, if st.wifi_enabled { th.ok } else { th.border });
    c.draw_text_centered(
        fonts,
        if st.wifi_enabled { "Wi-Fi: ON" } else { "Wi-Fi: OFF" },
        16.0 + ox + bw * 0.5,
        81.0,
        13.5,
        true,
        if st.wifi_enabled { th.ok } else { th.muted },
    );

    c.fill_rrect(26.0 + ox + bw, 58.0, bw, 36.0, th.radius_sm, th.accent_dim);
    c.stroke_rrect(26.0 + ox + bw, 58.0, bw, 36.0, th.radius_sm, th.border_w, th.accent);
    c.draw_text_centered(
        fonts,
        if st.wifi_scanning { "Scanning..." } else { "Scan Networks" },
        26.0 + ox + bw * 1.5,
        81.0,
        13.5,
        true,
        th.accent,
    );

    if !st.wifi_status.is_empty() {
        c.draw_text(fonts, &st.wifi_status, 18.0 + ox, 108.0, 12.0, false, th.info);
    }

    let row_h = 52.0;
    let start_y = 114.0;
    for (i, net) in st.wifi_nets.iter().skip(scroll).take(6).enumerate() {
        let ry = start_y + (i as f32) * (row_h + 6.0);
        let bg = if net.active { th.ok_dim } else { th.surface };
        let bd = if net.active { th.ok } else { th.border };
        c.fill_rrect(16.0 + ox, ry, w - 32.0, row_h, th.radius.min(12.0), bg);
        c.stroke_rrect(16.0 + ox, ry, w - 32.0, row_h, th.radius.min(12.0), th.border_w, bd);
        c.draw_text(fonts, &truncate(&net.ssid, 22), 28.0 + ox, ry + 23.0, 14.5, true, th.text);
        let meta = format!(
            "{}  {}%",
            if net.active {
                "Connected"
            } else if net.secure {
                "Secured"
            } else {
                "Open"
            },
            net.signal
        );
        c.draw_text(
            fonts,
            &meta,
            28.0 + ox,
            ry + 42.0,
            11.5,
            false,
            if net.active { th.ok } else { th.muted },
        );
        c.draw_text_right(
            fonts,
            if net.active { "OK" } else { ">" },
            w - 28.0 + ox,
            ry + 32.0,
            14.5,
            true,
            if net.active { th.ok } else { th.accent },
        );
    }

    if st.wifi_nets.len() > 6 {
        let py = body_h - 36.0;
        c.draw_text_centered(fonts, "< Prev", w * 0.25 + ox, py + 20.0, 13.0, true, th.muted);
        c.draw_text_centered(fonts, "Next >", w * 0.75 + ox, py + 20.0, 13.0, true, th.muted);
    }
}

fn draw_wifi_pass(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    ssid: &str,
    pass: &str,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text(fonts, "Connect Wi-Fi", 116.0 + ox, 35.0, 18.0, true, th.accent);

    c.draw_text(fonts, &format!("Network: {}", truncate(ssid, 26)), 18.0 + ox, 88.0, 15.5, true, th.text);
    c.draw_text(
        fonts,
        &format!("Use physical keypad ({}) or tap below for OSK:", st.input_mode),
        18.0 + ox,
        118.0,
        12.5,
        false,
        th.muted,
    );

    c.fill_rrect(16.0 + ox, 152.0, w - 32.0, 56.0, th.radius.min(12.0), th.surface);
    c.stroke_rrect(16.0 + ox, 152.0, w - 32.0, 56.0, th.radius.min(12.0), 2.0, th.accent);
    let shown = if pass.is_empty() { "Tap here or type password..." } else { pass };
    let col = if pass.is_empty() { th.muted } else { th.text };
    c.draw_text(fonts, &truncate(shown, 28), 28.0 + ox, 186.0, 16.0, true, col);

    let b1 = (w - 48.0) * 0.30;
    let b2 = (w - 48.0) * 0.28;
    let b3 = (w - 48.0) * 0.42;
    c.fill_rrect(16.0 + ox, 228.0, b1, 52.0, th.radius.min(12.0), th.surface_hi);
    c.draw_text_centered(fonts, "OSK", 16.0 + ox + b1 * 0.5, 259.0, 14.5, true, th.info);

    c.fill_rrect(24.0 + ox + b1, 228.0, b2, 52.0, th.radius.min(12.0), th.surface_hi);
    c.draw_text_centered(fonts, "Clear", 24.0 + ox + b1 + b2 * 0.5, 259.0, 14.5, true, th.text);

    c.fill_rrect(32.0 + ox + b1 + b2, 228.0, b3, 52.0, th.radius.min(12.0), th.ok);
    c.draw_text_centered(fonts, "Connect", 32.0 + ox + b1 + b2 + b3 * 0.5, 259.0, 15.5, true, th.accent_fg);
}

fn draw_bt_list(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    _focus: usize,
    w: f32,
    _body_h: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text_centered(fonts, "Bluetooth", w * 0.5 + ox, 35.0, 18.0, true, th.info);

    // Keyboard-focusable top action pills: [BT ON/OFF] | [Scan 8s]
    let bw = (w - 42.0) * 0.5;
    c.fill_rrect(16.0 + ox, 58.0, bw, 36.0, th.radius_sm, if st.bt_enabled { th.info_dim } else { th.surface });
    c.stroke_rrect(16.0 + ox, 58.0, bw, 36.0, th.radius_sm, th.border_w, if st.bt_enabled { th.info } else { th.border });
    c.draw_text_centered(
        fonts,
        if st.bt_enabled { "Bluetooth: ON" } else { "Bluetooth: OFF" },
        16.0 + ox + bw * 0.5,
        81.0,
        13.0,
        true,
        if st.bt_enabled { th.info } else { th.muted },
    );

    c.fill_rrect(26.0 + ox + bw, 58.0, bw, 36.0, th.radius_sm, th.accent_dim);
    c.stroke_rrect(26.0 + ox + bw, 58.0, bw, 36.0, th.radius_sm, th.border_w, th.accent);
    c.draw_text_centered(
        fonts,
        if st.bt_scanning { "Scanning 8s..." } else { "Scan Devices" },
        26.0 + ox + bw * 1.5,
        81.0,
        13.0,
        true,
        th.accent,
    );

    if !st.bt_status.is_empty() {
        c.draw_text(fonts, &st.bt_status, 18.0 + ox, 108.0, 12.0, false, th.info);
    }

    let row_h = 52.0;
    let start_y = 114.0;
    if st.bt_devs.is_empty() {
        c.draw_text_centered(fonts, "No devices yet. Press OK on Scan!", w * 0.5 + ox, 195.0, 14.0, false, th.muted);
    }
    for (i, dev) in st.bt_devs.iter().take(6).enumerate() {
        let ry = start_y + (i as f32) * (row_h + 6.0);
        let bg = if dev.connected { th.info_dim } else { th.surface };
        let bd = if dev.connected { th.info } else { th.border };
        c.fill_rrect(16.0 + ox, ry, w - 32.0, row_h, th.radius.min(12.0), bg);
        c.stroke_rrect(16.0 + ox, ry, w - 32.0, row_h, th.radius.min(12.0), th.border_w, bd);
        c.draw_text(fonts, &truncate(&dev.name, 22), 28.0 + ox, ry + 23.0, 14.5, true, th.text);
        c.draw_text(fonts, &dev.mac, 28.0 + ox, ry + 41.0, 11.5, false, th.muted);
        c.draw_text_right(
            fonts,
            if dev.connected { "Connected" } else { "Pair" },
            w - 28.0 + ox,
            ry + 32.0,
            13.0,
            true,
            if dev.connected { th.ok } else { th.info },
        );
    }
}

fn format_call_dur(secs: u64) -> String {
    if secs == 0 {
        return "0s".into();
    }
    let m = secs / 60;
    let s = secs % 60;
    if m > 0 {
        format!("{}m {:02}s", m, s)
    } else {
        format!("{}s", s)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_call_history(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    entries: &[CallLogEntry],
    focus: usize,
    scroll: usize,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 92.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Dialer", 62.0 + ox, 34.0, 13.0, true, th.text);
    c.draw_text_centered(
        fonts,
        &format!("Call History ({})", entries.len()),
        w * 0.5 + ox,
        35.0,
        15.5,
        true,
        th.accent,
    );
    if !entries.is_empty() {
        c.fill_rrect(w - 96.0 + ox, 10.0, 80.0, 38.0, th.radius.min(10.0), th.danger_dim);
        c.stroke_rrect(w - 96.0 + ox, 10.0, 80.0, 38.0, th.radius.min(10.0), 1.2, th.danger);
        c.draw_text_centered(fonts, "Clear", w - 56.0 + ox, 34.0, 12.5, true, th.danger);
    }

    c.draw_text_centered(
        fonts,
        "Tap / OK: Redial  •  Del: Remove  •  Back: Dialer",
        w * 0.5 + ox,
        64.0,
        11.0,
        false,
        th.muted,
    );

    if entries.is_empty() {
        c.fill_rrect(16.0 + ox, 120.0, w - 32.0, 110.0, th.radius, th.surface);
        c.stroke_rrect(16.0 + ox, 120.0, w - 32.0, 110.0, th.radius, th.border_w, th.border);
        c.draw_text_centered(
            fonts,
            "No calls yet",
            w * 0.5 + ox,
            168.0,
            16.5,
            true,
            th.text,
        );
        c.draw_text_centered(
            fonts,
            "Outgoing, incoming & missed calls appear here",
            w * 0.5 + ox,
            196.0,
            12.0,
            false,
            th.muted,
        );
        return;
    }

    let n = entries.len();
    let sc = scroll.min(n.saturating_sub(7));
    for row in 0..7 {
        let idx = sc + row;
        if idx >= n {
            break;
        }
        let e = &entries[idx];
        let ry = 74.0 + (row as f32) * 58.0;
        let is_foc = idx == focus;
        c.fill_rrect(
            16.0 + ox,
            ry,
            w - 32.0,
            52.0,
            th.radius.min(12.0),
            if is_foc { th.surface_hi } else { th.surface },
        );
        c.stroke_rrect(
            16.0 + ox,
            ry,
            w - 32.0,
            52.0,
            th.radius.min(12.0),
            if is_foc { 2.0 } else { th.border_w },
            if is_foc { th.accent } else { th.border },
        );

        let (tag, col, bg) = match e.direction.as_str() {
            "in" => ("IN", th.info, th.info_dim),
            "missed" => ("MISS", th.danger, th.danger_dim),
            _ => ("OUT", th.ok, th.ok_dim),
        };
        c.fill_rrect(24.0 + ox, ry + 11.0, 48.0, 30.0, th.radius_sm, bg);
        c.stroke_rrect(24.0 + ox, ry + 11.0, 48.0, 30.0, th.radius_sm, 1.0, col);
        c.draw_text_centered(fonts, tag, 48.0 + ox, ry + 31.0, 11.0, true, col);

        let primary = if e.name.is_empty() { &e.number } else { &e.name };
        c.draw_text(
            fonts,
            &truncate(primary, 20),
            82.0 + ox,
            ry + 23.0,
            14.5,
            true,
            if e.direction == "missed" { th.danger } else { th.text },
        );
        let sub = if e.name.is_empty() {
            if e.direction == "missed" {
                "Missed call".to_string()
            } else {
                format_call_dur(e.duration_secs)
            }
        } else {
            format!("{} • {}", e.number, format_call_dur(e.duration_secs))
        };
        c.draw_text(fonts, &truncate(&sub, 24), 82.0 + ox, ry + 42.0, 11.2, false, th.muted);

        c.draw_text_right(fonts, &e.timestamp, w - 26.0 + ox, ry + 23.0, 11.5, true, th.muted);
        c.draw_text_right(
            fonts,
            if e.direction == "missed" { "Missed" } else { "Call >" },
            w - 26.0 + ox,
            ry + 42.0,
            11.5,
            true,
            if e.direction == "missed" { th.danger } else { th.ok },
        );
    }

    if n > 7 {
        let py = 482.0;
        let bw = (w - 150.0) * 0.5;
        c.fill_rrect(16.0 + ox, py, bw, 38.0, th.radius_sm, th.surface);
        c.stroke_rrect(16.0 + ox, py, bw, 38.0, th.radius_sm, 1.2, if sc > 0 { th.accent } else { th.border });
        c.draw_text_centered(fonts, "< Newer", 16.0 + ox + bw * 0.5, py + 24.0, 12.5, true, if sc > 0 { th.accent } else { th.muted });
        c.draw_text_centered(fonts, &format!("{}-{} / {}", sc + 1, (sc + 7).min(n), n), w * 0.5 + ox, py + 24.0, 12.0, true, th.muted);
        c.fill_rrect(w - 16.0 - bw + ox, py, bw, 38.0, th.radius_sm, th.surface);
        c.stroke_rrect(w - 16.0 - bw + ox, py, bw, 38.0, th.radius_sm, 1.2, if sc + 7 < n { th.accent } else { th.border });
        c.draw_text_centered(fonts, "Older >", w - 16.0 - bw * 0.5 + ox, py + 24.0, 12.5, true, if sc + 7 < n { th.accent } else { th.muted });
    }
}

fn draw_dialer(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    dial_num: &str,
    _focus: Option<usize>,
    w: f32,
    body_h: f32,
    ox: f32,
) {
    // Modem status pill + quick Recents, Contacts & SMS buttons
    let mod_w = (w - 344.0).max(96.0);
    c.fill_rrect(16.0 + ox, 12.0, mod_w, 32.0, th.radius.min(10.0), th.surface);
    c.stroke_rrect(16.0 + ox, 12.0, mod_w, 32.0, th.radius.min(10.0), th.border_w, th.border);
    c.draw_text_centered(
        fonts,
        &truncate(&st.modem_summary, 14),
        16.0 + ox + mod_w * 0.5,
        33.0,
        11.2,
        true,
        if st.modem_state == "registered" { th.ok } else { th.accent },
    );

    let rec_x = 22.0 + mod_w + ox;
    c.fill_rrect(rec_x, 12.0, 94.0, 32.0, th.radius.min(10.0), th.ok_dim);
    c.stroke_rrect(rec_x, 12.0, 94.0, 32.0, th.radius.min(10.0), th.border_w, th.ok);
    c.draw_text_centered(fonts, "Recents", rec_x + 47.0, 33.0, 11.8, true, th.ok);

    c.fill_rrect(w - 188.0 + ox, 12.0, 92.0, 32.0, th.radius.min(10.0), th.accent_dim);
    c.stroke_rrect(w - 188.0 + ox, 12.0, 92.0, 32.0, th.radius.min(10.0), th.border_w, th.accent);
    c.draw_text_centered(fonts, "Contacts", w - 142.0 + ox, 33.0, 11.8, true, th.accent);

    c.fill_rrect(w - 90.0 + ox, 12.0, 74.0, 32.0, th.radius.min(10.0), th.info_dim);
    c.stroke_rrect(w - 90.0 + ox, 12.0, 74.0, 32.0, th.radius.min(10.0), th.border_w, th.info);
    c.draw_text_centered(fonts, "SMS >", w - 53.0 + ox, 33.0, 12.0, true, th.info);

    // Number display
    c.fill_rrect(16.0 + ox, 54.0, w - 32.0, 76.0, th.radius, th.surface);
    c.stroke_rrect(16.0 + ox, 54.0, w - 32.0, 76.0, th.radius, th.border_w, th.accent);
    let shown = if dial_num.is_empty() { "Enter number (keypad ready)" } else { dial_num };
    let col = if dial_num.is_empty() { th.muted } else { th.text };
    let sz = if dial_num.is_empty() { 18.0 } else if dial_num.len() > 14 { 22.0 } else { 30.0 };
    c.draw_text_centered(fonts, shown, w * 0.5 + ox, 102.0, sz, true, col);

    let sub = ["", "ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ", "", "+", ""];
    for idx in 0..12 {
        let r = dial_key_rect(idx, w, body_h);
        let kx = r.x + ox;
        c.fill_rrect(kx, r.y, r.w, r.h, th.radius.min(12.0), th.surface);
        c.stroke_rrect(kx, r.y, r.w, r.h, th.radius.min(12.0), th.border_w, th.border);
        c.draw_text_centered(fonts, DIAL_KEYS[idx], kx + r.w * 0.5, r.y + r.h * 0.52, 24.0, true, th.text);
        if !sub[idx].is_empty() {
            c.draw_text_centered(fonts, sub[idx], kx + r.w * 0.5, r.y + r.h - 8.0, 10.5, false, th.muted);
        }
    }

    let r_del = dial_key_rect(12, w, body_h);
    let r_call = dial_key_rect(13, w, body_h);
    let r_end = dial_key_rect(14, w, body_h);

    c.fill_rrect(r_del.x + ox, r_del.y, r_del.w, r_del.h, th.radius, th.surface_hi);
    c.stroke_rrect(r_del.x + ox, r_del.y, r_del.w, r_del.h, th.radius, th.border_w, th.border);
    c.draw_text_centered(fonts, "DEL", r_del.x + ox + r_del.w * 0.5, r_del.y + 34.0, 16.0, true, th.text);

    c.fill_rrect(r_call.x + ox, r_call.y, r_call.w, r_call.h, th.radius, th.ok);
    c.draw_text_centered(fonts, "CALL", r_call.x + ox + r_call.w * 0.5, r_call.y + 35.0, 19.0, true, th.accent_fg);

    c.fill_rrect(r_end.x + ox, r_end.y, r_end.w, r_end.h, th.radius, th.danger);
    c.draw_text_centered(fonts, "END", r_end.x + ox + r_end.w * 0.5, r_end.y + 34.0, 16.0, true, th.accent_fg);
}

fn call_action_toggle(
    idx: usize,
    state: &Arc<Mutex<SysState>>,
    call: &ActiveCall,
    cu: &mut CallUiState,
    prefs: &Prefs,
) {
    haptic_if(prefs.haptics, 22);
    ui_sound_if(prefs.ui_sounds, 1);
    if call.state == "ringing-in" {
        if idx == 0 {
            call_answer(Arc::clone(state), call.id.clone());
        } else {
            modem_hangup(Arc::clone(state));
        }
        return;
    }
    match idx {
        0 => {
            cu.speaker = !cu.speaker;
            set_audio_port(Arc::clone(state), if cu.speaker { "Speaker" } else { "Earpiece" });
            voice_audio_sync(true, cu.speaker);
        }
        1 => {
            cu.mic_muted = call_toggle_mic_mute();
        }
        2 => {
            if let Some(pid) = cu.rec_pid.take() {
                call_stop_record(pid);
            } else {
                cu.rec_pid = call_start_record(&call.number);
            }
        }
        3 => {
            cu.dtmf_open = !cu.dtmf_open;
        }
        _ => {
            if let Some(pid) = cu.rec_pid.take() {
                call_stop_record(pid);
            }
            modem_hangup(Arc::clone(state));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_active_call_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    state: &Arc<Mutex<SysState>>,
    call: &ActiveCall,
    cu: &mut CallUiState,
    prefs: &Prefs,
) {
    if call.state == "ringing-in" {
        let by = body_h - 110.0;
        if y >= by && y <= by + 76.0 {
            if x < w * 0.5 {
                cu.focus = 0;
                call_action_toggle(0, state, call, cu, prefs);
            } else {
                cu.focus = 1;
                call_action_toggle(1, state, call, cu, prefs);
            }
        }
        return;
    }

    if cu.dtmf_open {
        // 3x4 DTMF pad (y: 160..396)
        let kw = (w - 52.0) / 3.0;
        let kh = 52.0;
        if y >= 160.0 && y < 396.0 {
            let col = (((x - 16.0) / (kw + 10.0)) as usize).min(2);
            let row = (((y - 160.0) / (kh + 6.0)) as usize).min(3);
            let idx = row * 3 + col;
            if let Some(ch) = DIAL_KEYS.get(idx).and_then(|s| s.chars().next()) {
                cu.dtmf_buf.push(ch);
                call_send_dtmf(call.id.clone(), ch);
                haptic_if(prefs.haptics, 14);
                ui_sound_if(prefs.ui_sounds, 0);
            }
            return;
        }
        // Bottom row: Hide Keypad | Hang Up
        if y >= body_h - 82.0 {
            if x < w * 0.45 {
                cu.dtmf_open = false;
            } else {
                call_action_toggle(4, state, call, cu, prefs);
            }
        }
        return;
    }

    // 2x2 controls (y: 226..376)
    let cw = (w - 42.0) * 0.5;
    for i in 0..4 {
        let col = i % 2;
        let row = i / 2;
        let r = RectF {
            x: 16.0 + (col as f32) * (cw + 10.0),
            y: 226.0 + (row as f32) * 76.0,
            w: cw,
            h: 66.0,
        };
        if r.contains(x, y) {
            cu.focus = i;
            call_action_toggle(i, state, call, cu, prefs);
            return;
        }
    }

    // Hang Up button (y: 396..464)
    if y >= 390.0 && y <= body_h - 10.0 {
        cu.focus = 4;
        call_action_toggle(4, state, call, cu, prefs);
    }
}

fn handle_active_call_key(
    act: KeyAction,
    state: &Arc<Mutex<SysState>>,
    call: &ActiveCall,
    cu: &mut CallUiState,
    prefs: &Prefs,
) {
    if call.state == "ringing-in" {
        match act {
            KeyAction::Left | KeyAction::Right | KeyAction::Up | KeyAction::Down => {
                cu.focus = 1 - (cu.focus % 2);
                haptic_if(prefs.haptics, 12);
            }
            KeyAction::Enter => call_action_toggle(cu.focus % 2, state, call, cu, prefs),
            KeyAction::Back => call_action_toggle(1, state, call, cu, prefs),
            _ => {}
        }
        return;
    }

    match act {
        KeyAction::Char(c) if c.is_ascii_digit() || c == '*' || c == '#' => {
            cu.dtmf_buf.push(c);
            call_send_dtmf(call.id.clone(), c);
            haptic_if(prefs.haptics, 14);
        }
        KeyAction::Back => {
            if cu.dtmf_open {
                cu.dtmf_open = false;
            }
        }
        KeyAction::Up => {
            cu.focus = match cu.focus {
                0 | 1 => 4,
                2 => 0,
                3 => 1,
                _ => 2,
            };
            haptic_if(prefs.haptics, 12);
        }
        KeyAction::Down => {
            cu.focus = match cu.focus {
                0 => 2,
                1 => 3,
                2 | 3 => 4,
                _ => 0,
            };
            haptic_if(prefs.haptics, 12);
        }
        KeyAction::Left | KeyAction::Right => {
            if cu.focus < 4 {
                cu.focus ^= 1;
                haptic_if(prefs.haptics, 12);
            }
        }
        KeyAction::Enter => {
            call_action_toggle(cu.focus, state, call, cu, prefs);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_active_call(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    call: &ActiveCall,
    cu: &CallUiState,
    w: f32,
    body_h: f32,
    ox: f32,
) {
    let is_in = call.state == "ringing-in";
    let status_lbl = match call.state.as_str() {
        "ringing-in" => "INCOMING CALL".to_string(),
        "dialing" => "DIALING...".to_string(),
        "ringing-out" => "RINGING...".to_string(),
        "held" => "ON HOLD".to_string(),
        "active" => {
            let secs = cu.started_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
            format!("ACTIVE  {:02}:{:02}", secs / 60, secs % 60)
        }
        other => other.to_ascii_uppercase(),
    };

    // Status pill
    let pill_bg = if is_in { th.ok_dim } else if cu.rec_pid.is_some() { th.danger_dim } else { th.surface_hi };
    let pill_fg = if is_in { th.ok } else if cu.rec_pid.is_some() { th.danger } else { th.accent };
    c.fill_rrect(24.0 + ox, 16.0, w - 48.0, 34.0, th.radius_sm, pill_bg);
    c.stroke_rrect(24.0 + ox, 16.0, w - 48.0, 34.0, th.radius_sm, 1.5, pill_fg);
    let badge_txt = if cu.rec_pid.is_some() {
        format!("REC  |  {}", status_lbl)
    } else {
        status_lbl
    };
    c.draw_text_centered(fonts, &badge_txt, w * 0.5 + ox, 39.0, 14.0, true, pill_fg);

    // Caller identity
    let primary = if !call.contact_name.is_empty() {
        call.contact_name.as_str()
    } else {
        call.number.as_str()
    };
    c.draw_text_centered(fonts, primary, w * 0.5 + ox, 98.0, 26.0, true, th.text);
    if !call.contact_name.is_empty() {
        c.draw_text_centered(fonts, &call.number, w * 0.5 + ox, 128.0, 16.0, false, th.accent);
    }
    let carrier = if !st.cell_oper.is_empty() {
        format!("{}  {}", st.cell_oper, st.cell_tech)
    } else {
        st.modem_summary.clone()
    };
    c.draw_text_centered(fonts, &carrier, w * 0.5 + ox, 152.0, 12.5, false, th.muted);

    if is_in {
        let bw = (w - 44.0) * 0.5;
        let by = body_h - 110.0;
        c.fill_rrect(16.0 + ox, by, bw, 76.0, th.radius, th.ok);
        if cu.focus % 2 == 0 {
            c.stroke_rrect(16.0 + ox, by, bw, 76.0, th.radius, 3.0, th.text);
        }
        c.draw_text_centered(fonts, "ANSWER", 16.0 + ox + bw * 0.5, by + 45.0, 18.0, true, Rgba(10, 14, 20, 255));

        c.fill_rrect(28.0 + ox + bw, by, bw, 76.0, th.radius, th.danger);
        if cu.focus % 2 == 1 {
            c.stroke_rrect(28.0 + ox + bw, by, bw, 76.0, th.radius, 3.0, th.text);
        }
        c.draw_text_centered(fonts, "DECLINE", 28.0 + ox + bw * 1.5, by + 45.0, 18.0, true, Rgba(255, 255, 255, 255));
        c.draw_text_centered(fonts, "Green Call: Answer  |  Red Hang-Up: Decline", w * 0.5 + ox, body_h - 14.0, 11.5, false, th.muted);
        return;
    }

    if cu.dtmf_open {
        if !cu.dtmf_buf.is_empty() {
            let tail: String = cu.dtmf_buf.chars().rev().take(18).collect::<String>().chars().rev().collect();
            c.draw_text_centered(fonts, &format!("DTMF: {}", tail), w * 0.5 + ox, 146.0, 14.0, true, th.info);
        }
        let kw = (w - 52.0) / 3.0;
        let kh = 52.0;
        for idx in 0..12 {
            let col = idx % 3;
            let row = idx / 3;
            let kx = 16.0 + ox + (col as f32) * (kw + 10.0);
            let ky = 160.0 + (row as f32) * (kh + 6.0);
            c.fill_rrect(kx, ky, kw, kh, th.radius_sm, th.surface_hi);
            c.stroke_rrect(kx, ky, kw, kh, th.radius_sm, 1.2, th.border);
            c.draw_text_centered(fonts, DIAL_KEYS[idx], kx + kw * 0.5, ky + 34.0, 22.0, true, th.text);
        }
        let by = body_h - 76.0;
        c.fill_rrect(16.0 + ox, by, w * 0.42, 56.0, th.radius, th.surface_hi);
        c.stroke_rrect(16.0 + ox, by, w * 0.42, 56.0, th.radius, 1.5, th.accent);
        c.draw_text_centered(fonts, "Controls", 16.0 + ox + w * 0.21, by + 35.0, 15.0, true, th.text);
        c.fill_rrect(w * 0.48 + ox, by, w * 0.48, 56.0, th.radius, th.danger);
        c.draw_text_centered(fonts, "HANG UP", w * 0.72 + ox, by + 35.0, 17.0, true, Rgba(255, 255, 255, 255));
        return;
    }

    // 2x2 Live Call Controls: Speaker | Mute | Record | Keypad
    let cw = (w - 42.0) * 0.5;
    let controls = [
        ("Speaker", if cu.speaker { "LOUDSPEAKER" } else { "Earpiece" }, cu.speaker, th.info),
        ("Microphone", if cu.mic_muted { "MUTED" } else { "Live" }, cu.mic_muted, th.danger),
        ("Record Call", if cu.rec_pid.is_some() { "RECORDING" } else { "Off" }, cu.rec_pid.is_some(), th.danger),
        ("Keypad", "Send DTMF >", false, th.accent),
    ];
    for (i, (title, sub, active, col)) in controls.iter().enumerate() {
        let col_i = i % 2;
        let row_i = i / 2;
        let x = 16.0 + ox + (col_i as f32) * (cw + 10.0);
        let y = 226.0 + (row_i as f32) * 76.0;
        let foc = cu.focus == i;
        c.fill_rrect(x, y, cw, 66.0, th.radius, if *active { th.surface_hi } else { th.surface });
        c.stroke_rrect(
            x,
            y,
            cw,
            66.0,
            th.radius,
            if foc { 2.5 } else { 1.4 },
            if foc { th.accent } else if *active { *col } else { th.border },
        );
        c.draw_text_centered(fonts, title, x + cw * 0.5, y + 28.0, 15.0, true, th.text);
        c.draw_text_centered(fonts, sub, x + cw * 0.5, y + 50.0, 12.5, true, if *active { *col } else { th.muted });
    }

    // Giant Red Hang Up Button
    let hy = 396.0;
    c.fill_rrect(24.0 + ox, hy, w - 48.0, 62.0, th.radius, th.danger);
    if cu.focus == 4 {
        c.stroke_rrect(24.0 + ox, hy, w - 48.0, 62.0, th.radius, 3.0, th.text);
    }
    c.draw_text_centered(fonts, "HANG UP", w * 0.5 + ox, hy + 38.0, 19.0, true, Rgba(255, 255, 255, 255));
    c.draw_text_centered(fonts, "D-Pad + OK: Controls  |  0-9: DTMF  |  Red: Hang Up", w * 0.5 + ox, body_h - 14.0, 10.8, false, th.muted);
}

#[allow(clippy::too_many_arguments)]
fn draw_time_region_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    tu: &TimeUiState,
    _focus: usize,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text(fonts, "Time & Region", 110.0 + ox, 34.0, 17.5, true, th.accent);
    c.draw_text_right(fonts, &st.time_str, w - 16.0 + ox, 34.0, 16.0, true, th.text);

    let cw = (w - 42.0) * 0.5;
    // Row 1: Auto NTP | Auto Region (IP)
    c.fill_rrect(
        16.0 + ox,
        58.0,
        cw,
        40.0,
        th.radius_sm,
        if tu.auto_ntp { th.ok_dim } else { th.surface_hi },
    );
    c.stroke_rrect(
        16.0 + ox,
        58.0,
        cw,
        40.0,
        th.radius_sm,
        th.border_w,
        if tu.auto_ntp { th.ok } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        if tu.auto_ntp { "Auto NTP: ON" } else { "Mode: Manual" },
        16.0 + cw * 0.5 + ox,
        83.0,
        13.5,
        true,
        if tu.auto_ntp { th.ok } else { th.accent },
    );

    c.fill_rrect(26.0 + cw + ox, 58.0, cw, 40.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(26.0 + cw + ox, 58.0, cw, 40.0, th.radius_sm, th.border_w, th.info);
    c.draw_text_centered(
        fonts,
        "Auto Region (IP)",
        26.0 + cw * 1.5 + ox,
        83.0,
        13.0,
        true,
        th.info,
    );

    // Row 2: Sync Now | 24h / 12h
    c.fill_rrect(16.0 + ox, 104.0, cw, 38.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 104.0, cw, 38.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(fonts, "Sync Clock Now", 16.0 + cw * 0.5 + ox, 128.0, 12.8, true, th.text);

    c.fill_rrect(26.0 + cw + ox, 104.0, cw, 38.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(26.0 + cw + ox, 104.0, cw, 38.0, th.radius_sm, 1.0, th.border);
    c.draw_text_centered(
        fonts,
        if prefs.clock_24h { "Clock: 24h" } else { "Clock: 12h AM/PM" },
        26.0 + cw * 1.5 + ox,
        128.0,
        12.8,
        true,
        th.text,
    );

    if tu.auto_ntp {
        let short_tz = if tu.tz.len() > 24 { &tu.tz[..24] } else { &tu.tz };
        c.draw_text(fonts, &format!("Region: {}  (Up/Dn)", short_tz), 18.0 + ox, 162.0, 12.2, true, th.muted);
        let page = format!("{}-{} / {}", tu.tz_scroll + 1, (tu.tz_scroll + 6).min(TIMEZONES.len()), TIMEZONES.len());
        c.draw_text_right(fonts, &page, w - 18.0 + ox, 162.0, 11.5, false, th.muted);

        for r in 0..6 {
            let idx = tu.tz_scroll + r;
            let Some(&tz) = TIMEZONES.get(idx) else { break };
            let ry = 170.0 + (r as f32) * 50.0;
            let active = tz == tu.tz;
            c.fill_rrect(
                16.0 + ox,
                ry,
                w - 32.0,
                44.0,
                th.radius_sm,
                if active { th.accent_dim } else { th.surface },
            );
            c.stroke_rrect(
                16.0 + ox,
                ry,
                w - 32.0,
                44.0,
                th.radius_sm,
                if active { 2.0 } else { 1.0 },
                if active { th.accent } else { th.border },
            );
            c.draw_text(
                fonts,
                &tz.replace('_', " "),
                28.0 + ox,
                ry + 28.0,
                14.0,
                active,
                if active { th.accent } else { th.text },
            );
            if active {
                c.draw_text_right(fonts, "ACTIVE", w - 28.0 + ox, ry + 27.0, 11.5, true, th.ok);
            }
        }
    } else {
        let fields = [
            ("Region", tu.tz.replace('_', " ")),
            ("Year", format!("{:04}", tu.y)),
            ("Month", format!("{:02}", tu.mo)),
            ("Day", format!("{:02}", tu.d)),
            ("Hour", format!("{:02}", tu.h)),
            ("Minute", format!("{:02}", tu.mi)),
        ];
        for (i, (lbl, val)) in fields.iter().enumerate() {
            let ry = 156.0 + (i as f32) * 47.0;
            c.fill_rrect(16.0 + ox, ry, w - 32.0, 41.0, th.radius_sm, th.surface);
            c.stroke_rrect(16.0 + ox, ry, w - 32.0, 41.0, th.radius_sm, 1.0, th.border);
            c.draw_text(fonts, lbl, 28.0 + ox, ry + 26.0, 13.5, true, th.muted);
            let show = if val.len() > 22 { format!("{}...", &val[..20]) } else { val.clone() };
            c.draw_text_right(fonts, &format!("<  {}  >", show), w - 28.0 + ox, ry + 26.0, 14.0, true, th.text);
        }
        c.fill_rrect(16.0 + ox, 448.0, w - 32.0, 41.0, th.radius_sm, th.accent);
        c.draw_text_centered(
            fonts,
            "Apply Manual Date & Time",
            w * 0.5 + ox,
            474.0,
            14.5,
            true,
            th.accent_fg,
        );
    }

    if !tu.status.is_empty() {
        c.draw_text_centered(fonts, &tu.status, w * 0.5 + ox, 508.0, 12.2, true, th.ok);
    }
}

fn draw_cellular_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    cu: &CellUiState,
    _focus: usize,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text_centered(fonts, "SIM & Cellular", w * 0.5 + ox, 35.0, 17.5, true, th.accent);

    c.fill_rrect(w - 104.0 + ox, 10.0, 88.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.stroke_rrect(w - 104.0 + ox, 10.0, 88.0, 38.0, th.radius.min(10.0), 1.0, th.info);
    c.draw_text_centered(fonts, "Refresh", w - 60.0 + ox, 34.0, 13.0, true, th.info);

    let cs = &cu.cs;

    // Telemetry card (y: 54..196)
    c.fill_rrect(16.0 + ox, 54.0, w - 32.0, 142.0, th.radius, th.surface);
    c.stroke_rrect(16.0 + ox, 54.0, w - 32.0, 142.0, th.radius, th.border_w, th.border);

    let (sim_label, sim_col) = match cs.sim.as_str() {
        "ready" => ("SIM Ready", th.ok),
        "pin-required" => ("SIM PIN Locked", th.accent),
        "puk-blocked" => ("SIM PUK Blocked", th.danger),
        "no-atr" => ("SIM No ATR (Check tray)", th.danger),
        "absent" => ("No SIM Detected", th.danger),
        "power-down" => ("SIM Powered Off", th.muted),
        other => (other, th.muted),
    };

    let sig_str = if cs.dbm != 0 {
        format!("{} {} ({} dBm)", cs.oper, cs.tech, cs.dbm)
    } else {
        format!("{} ({})", cs.oper, cs.reg)
    };
    let mode_imei = format!(
        "{}  |  IMEI {}",
        cs.mode.to_uppercase(),
        if cs.imei.len() > 8 {
            format!("..{}", &cs.imei[cs.imei.len() - 6..])
        } else {
            cs.imei.clone()
        }
    );
    let data_apn = format!("{}  |  {}", cs.data.to_uppercase(), truncate(&cs.apn, 22));
    let reg_str = format!("{}  |  MM: {}", cs.reg, cs.mm);

    let rows: [(&str, String, Rgba); 5] = [
        ("SIM Card", sim_label.to_string(), sim_col),
        ("Network", sig_str, if cs.dbm != 0 { th.ok } else { th.text }),
        ("Service", reg_str, if cs.reg == "registered" { th.ok } else { th.muted }),
        ("Radio", mode_imei, if cs.mode == "online" { th.info } else { th.muted }),
        ("Data/APN", data_apn, if cs.data == "connected" { th.ok } else { th.text }),
    ];
    for (i, (k, v, col)) in rows.iter().enumerate() {
        let ry = 76.0 + (i as f32) * 26.0;
        c.draw_text(fonts, k, 28.0 + ox, ry, 12.2, true, th.muted);
        c.draw_text_right(fonts, v, w - 28.0 + ox, ry, 12.2, true, *col);
    }

    let cw = (w - 42.0) * 0.5;
    let radio_on = cs.mode == "online";
    let data_on = cs.data == "connected";

    // 0: Radio ON/OFF
    c.fill_rrect(16.0 + ox, 204.0, cw, 44.0, th.radius_sm, if radio_on { th.ok_dim } else { th.surface_hi });
    c.stroke_rrect(16.0 + ox, 204.0, cw, 44.0, th.radius_sm, th.border_w, if radio_on { th.ok } else { th.border });
    c.draw_text_centered(
        fonts,
        if radio_on { "Radio: ON" } else { "Radio: OFF" },
        16.0 + cw * 0.5 + ox,
        231.0,
        14.0,
        true,
        if radio_on { th.ok } else { th.text },
    );

    // 1: Mobile Data ON/OFF
    c.fill_rrect(26.0 + cw + ox, 204.0, cw, 44.0, th.radius_sm, if data_on { th.info_dim } else { th.surface_hi });
    c.stroke_rrect(26.0 + cw + ox, 204.0, cw, 44.0, th.radius_sm, th.border_w, if data_on { th.info } else { th.border });
    c.draw_text_centered(
        fonts,
        if data_on { "Data: ON" } else { "Data: OFF" },
        26.0 + cw * 1.5 + ox,
        231.0,
        14.0,
        true,
        if data_on { th.info } else { th.text },
    );

    // 2: Preferred Network Mode
    let pref_lbl = match cs.pref.as_str() {
        "lte" => "4G LTE Only",
        "3g" => "3G UMTS Only",
        "2g" => "2G GSM Only",
        _ => "Auto (4G/3G/2G)",
    };
    c.fill_rrect(16.0 + ox, 256.0, w - 32.0, 44.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 256.0, w - 32.0, 44.0, th.radius_sm, th.border_w, th.border);
    c.draw_text(fonts, "Preferred Network", 28.0 + ox, 283.0, 14.0, true, th.text);
    c.draw_text_right(fonts, &format!("{} >", pref_lbl), w - 28.0 + ox, 283.0, 13.5, true, th.accent);

    // 3: APN Preset
    c.fill_rrect(16.0 + ox, 308.0, w - 32.0, 44.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 308.0, w - 32.0, 44.0, th.radius_sm, th.border_w, th.border);
    c.draw_text(fonts, "APN", 28.0 + ox, 335.0, 14.0, true, th.text);
    c.draw_text_right(fonts, &format!("{} >", truncate(&cs.apn, 24)), w - 28.0 + ox, 335.0, 13.2, true, th.info);

    // 4: Reset SIM & Modem
    c.fill_rrect(16.0 + ox, 360.0, w - 32.0, 44.0, th.radius_sm, th.accent_dim);
    c.stroke_rrect(16.0 + ox, 360.0, w - 32.0, 44.0, th.radius_sm, th.border_w, th.accent);
    c.draw_text_centered(fonts, "Re-detect SIM & Reset Modem", w * 0.5 + ox, 387.0, 14.2, true, th.accent);

    // 5: SIM PIN Unlock (keypad input)
    let pin_lbl = if !cu.pin_buf.is_empty() {
        format!("Unlock SIM PIN: {}  [OK to send]", "*".repeat(cu.pin_buf.len()))
    } else if cu.editing_pin {
        "Type SIM PIN (0-9), then press OK".into()
    } else {
        "Unlock SIM PIN (type 0-9 on keypad)".into()
    };
    c.fill_rrect(16.0 + ox, 412.0, w - 32.0, 44.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(
        16.0 + ox,
        412.0,
        w - 32.0,
        44.0,
        th.radius_sm,
        th.border_w,
        if !cu.pin_buf.is_empty() || cu.editing_pin { th.ok } else { th.border },
    );
    c.draw_text_centered(
        fonts,
        &pin_lbl,
        w * 0.5 + ox,
        439.0,
        13.5,
        true,
        if !cu.pin_buf.is_empty() { th.ok } else { th.text },
    );

    if !cu.msg.is_empty() {
        c.draw_text_centered(fonts, &truncate(&cu.msg, 46), w * 0.5 + ox, 480.0, 12.2, true, th.accent);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_system(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    tu: &TimeUiState,
    _focus: usize,
    confirm: Option<&'static str>,
    w: f32,
    ox: f32,
) {
    c.draw_text(fonts, "Cat S22 Flip System", 18.0 + ox, 26.0, 18.5, true, th.accent);

    // Hardware telemetry card (compact so all action rows fit cleanly)
    c.fill_rrect(16.0 + ox, 34.0, w - 32.0, 146.0, th.radius, th.surface);
    c.stroke_rrect(16.0 + ox, 34.0, w - 32.0, 146.0, th.radius, th.border_w, th.border);

    let rows = [
        ("Kernel", format!("Linux {} (QM215 arm64)", st.kernel_ver)),
        ("Memory", format!("{} / {} MiB used", st.ram_used_mb, st.ram_total_mb)),
        (
            "Battery",
            format!(
                "{}% ({})  |  CPU {} C",
                st.bat_pct,
                if st.bat_charging { "Charging" } else { "Battery" },
                st.cpu_temp_c
            ),
        ),
        ("Uptime", st.uptime_str.clone()),
        ("Wi-Fi / USB", format!("{}  |  {}", st.ip_wlan, st.ip_usb)),
        ("Credits", "MSM, pmOS, Sway, J2ME, Rust".into()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let ry = 54.0 + (i as f32) * 22.8;
        c.draw_text(fonts, k, 28.0 + ox, ry, 12.0, true, th.muted);
        c.draw_text_right(fonts, v, w - 28.0 + ox, ry, 12.0, true, th.text);
    }

    // Row 0 split: [0: USB Share] | [1: SIM & Cellular]
    let cw = (w - 42.0) * 0.5;
    let usb_on = usb_share_active();
    c.fill_rrect(16.0 + ox, 188.0, cw, 40.0, th.radius, if usb_on { th.ok_dim } else { th.surface_hi });
    c.stroke_rrect(16.0 + ox, 188.0, cw, 40.0, th.radius, th.border_w, if usb_on { th.ok } else { th.border });
    c.draw_text_centered(
        fonts,
        if usb_on { "USB Share: ON" } else { "USB Share" },
        16.0 + cw * 0.5 + ox,
        213.0,
        13.5,
        true,
        if usb_on { th.ok } else { th.text },
    );

    c.fill_rrect(26.0 + cw + ox, 188.0, cw, 40.0, th.radius, th.info_dim);
    c.stroke_rrect(26.0 + cw + ox, 188.0, cw, 40.0, th.radius, th.border_w, th.info);
    c.draw_text_centered(
        fonts,
        "SIM & Cellular >",
        26.0 + cw * 1.5 + ox,
        213.0,
        13.5,
        true,
        th.info,
    );

    // 1: Date, Time & Region
    c.fill_rrect(16.0 + ox, 233.0, w - 32.0, 40.0, th.radius, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 233.0, w - 32.0, 40.0, th.radius, th.border_w, th.ok);
    c.draw_text(fonts, "Date, Time & Region", 28.0 + ox, 258.0, 14.0, true, th.text);
    let short_tz = tu.tz.split('/').next_back().unwrap_or(&tu.tz).replace('_', " ");
    c.draw_text_right(fonts, &format!("{} >", short_tz), w - 28.0 + ox, 258.0, 12.2, true, th.ok);

    // 3: Appearance & Themes
    c.fill_rrect(16.0 + ox, 278.0, w - 32.0, 40.0, th.radius, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 278.0, w - 32.0, 40.0, th.radius, th.border_w, th.accent);
    c.draw_icon_themed("palette", 36.0 + ox, 298.0, 19.0, th.accent, th.surface_hi, th.info);
    c.draw_text(fonts, "Themes", 56.0 + ox, 303.0, 14.0, true, th.text);
    c.draw_text_right(fonts, &format!("{} >", prefs.theme.label()), w - 28.0 + ox, 303.0, 12.2, true, th.accent);

    // 3: Running Apps (Multitask)
    c.fill_rrect(16.0 + ox, 323.0, w - 32.0, 40.0, th.radius, th.surface_hi);
    c.stroke_rrect(16.0 + ox, 323.0, w - 32.0, 40.0, th.radius, th.border_w, th.info);
    c.draw_icon_themed("tasks", 36.0 + ox, 343.0, 19.0, th.info, th.surface_hi, th.accent);
    c.draw_text(fonts, "Running Apps (Multitask)", 56.0 + ox, 348.0, 14.0, true, th.text);
    c.draw_text_right(fonts, ">", w - 28.0 + ox, 348.0, 14.0, true, th.info);

    // 4..6: Power controls
    let pbtns = [
        ("suspend", 370.0, "Suspend (Sleep)", "Tap again to Suspend", th.info_dim, th.info),
        ("reboot", 415.0, "Reboot Phone", "Tap again to Reboot!", th.accent_dim, th.accent),
        ("poweroff", 460.0, "Power Off", "Tap again to Power Off!", th.danger_dim, th.danger),
    ];
    for (act, y, lbl, clbl, bg, bd) in pbtns {
        let armed = confirm == Some(act);
        c.fill_rrect(16.0 + ox, y, w - 32.0, 40.0, th.radius, if armed { bd } else { bg });
        c.stroke_rrect(16.0 + ox, y, w - 32.0, 40.0, th.radius, 2.0, bd);
        c.draw_text_centered(
            fonts,
            if armed { clbl } else { lbl },
            w * 0.5 + ox,
            y + 25.0,
            14.2,
            true,
            if armed { th.accent_fg } else { th.text },
        );
    }
}

fn draw_cover_prefs_view(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    prefs: &Prefs,
    _focus: usize,
    w: f32,
    ox: f32,
) {
    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Back", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text_centered(fonts, "Outer Cover 1.44\"", w * 0.5 + 24.0 + ox, 35.0, 17.5, true, th.accent);

    // Live 116x116 miniature preview of the outer cover screen!
    let cth = prefs.cover_theme_colors();
    let px = (w - 116.0) * 0.5 + ox;
    let py = 62.0;
    c.fill_rrect(px - 6.0, py - 6.0, 128.0, 128.0, 14.0, th.surface_hi);
    c.stroke_rrect(px - 6.0, py - 6.0, 128.0, 128.0, 14.0, 2.0, th.border);
    c.fill_rrect(px, py, 116.0, 116.0, 6.0, cth.bg);
    c.stroke_rrect(px, py, 116.0, 116.0, 6.0, 1.5, cth.border);

    match prefs.cover_style {
        CoverStyle::Digital => {
            c.fill_rect(px + 2.0, py + 2.0, 112.0, 3.0, cth.accent);
            c.draw_text_centered(fonts, "CAT S22", px + 58.0, py + 19.0, 10.0, true, cth.accent);
            c.draw_text_centered(fonts, &st.time_str, px + 58.0, py + 56.0, 26.0, true, cth.text);
            c.draw_text_centered(fonts, &st.date_str, px + 58.0, py + 76.0, 11.0, false, cth.muted);
            c.draw_text_centered(fonts, &format!("BAT {}%", st.bat_pct), px + 58.0, py + 104.0, 11.0, true, cth.ok);
        }
        CoverStyle::Retro => {
            c.stroke_rrect(px + 5.0, py + 5.0, 106.0, 106.0, 3.0, 1.5, cth.border);
            c.fill_rect(px + 7.0, py + 7.0, 102.0, 14.0, cth.accent);
            c.draw_text_centered(fonts, "READY", px + 58.0, py + 18.0, 9.5, true, cth.accent_fg);
            c.draw_text_centered(fonts, &st.time_str, px + 58.0, py + 58.0, 26.0, true, cth.text);
            c.draw_text_centered(fonts, &format!("BAT {}%", st.bat_pct), px + 58.0, py + 98.0, 11.0, true, cth.text);
        }
        CoverStyle::Minimal => {
            c.draw_text_centered(fonts, &st.time_str, px + 58.0, py + 62.0, 30.0, true, cth.text);
            c.draw_text_centered(fonts, &format!("{}%", st.bat_pct), px + 58.0, py + 94.0, 12.0, true, cth.accent);
        }
        CoverStyle::Info => {
            c.fill_rect(px + 2.0, py + 2.0, 112.0, 3.0, cth.accent);
            c.draw_text_centered(fonts, &st.time_str, px + 58.0, py + 34.0, 22.0, true, cth.text);
            c.draw_text_centered(fonts, &st.date_str, px + 58.0, py + 50.0, 10.5, false, cth.accent);
            c.draw_text(fonts, &format!("BAT {}%", st.bat_pct), px + 10.0, py + 74.0, 10.5, true, cth.ok);
            c.draw_text(fonts, &format!("CPU {}C", st.cpu_temp_c), px + 10.0, py + 92.0, 10.5, true, cth.text);
            c.draw_text(fonts, &format!("RAM {}M", st.ram_used_mb), px + 10.0, py + 108.0, 10.5, true, cth.info);
        }
    }

    let rows = [
        (196.0, "Outer Theme", prefs.cover_theme.label().to_string(), th.accent),
        (254.0, "Clock Style", prefs.cover_style.label().to_string(), th.info),
        (312.0, "Lid Display Time", format!("{} sec", prefs.cover_secs), th.text),
        (
            370.0,
            "Camera Outer Preview",
            if prefs.cover_cam_preview { "ON".into() } else { "OFF".into() },
            if prefs.cover_cam_preview { th.ok } else { th.muted },
        ),
    ];
    for (y, k, v, vc) in rows {
        c.fill_rrect(16.0 + ox, y, w - 32.0, 48.0, th.radius, th.surface);
        c.stroke_rrect(16.0 + ox, y, w - 32.0, 48.0, th.radius, th.border_w, th.border);
        c.draw_text(fonts, k, 28.0 + ox, y + 30.0, 14.5, true, th.text);
        c.draw_text_right(fonts, &format!("{} >", v), w - 28.0 + ox, y + 30.0, 14.0, true, vc);
    }

    // Live test button
    c.fill_rrect(16.0 + ox, 436.0, w - 32.0, 48.0, th.radius, th.accent);
    c.draw_text_centered(
        fonts,
        "Show on Outer Screen Now",
        w * 0.5 + ox,
        466.0,
        15.5,
        true,
        th.accent_fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_tasks(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    th: &Theme,
    tasks: &[SwayWindow],
    focus: usize,
    task_col: usize,
    w: f32,
    body_h: f32,
    ox: f32,
) {
    let vis = tasks.len().min(6);
    let close_all_foc = vis > 0 && focus >= vis;

    c.fill_rrect(16.0 + ox, 10.0, 84.0, 38.0, th.radius.min(10.0), th.surface_hi);
    c.draw_text_centered(fonts, "< Home", 58.0 + ox, 34.0, 14.0, true, th.text);
    c.draw_text_centered(fonts, "Multitask", w * 0.5 + ox, 35.0, 18.0, true, th.accent);

    c.fill_rrect(
        w - 122.0 + ox,
        10.0,
        106.0,
        38.0,
        th.radius.min(10.0),
        if close_all_foc { th.danger } else { th.danger_dim },
    );
    c.stroke_rrect(w - 122.0 + ox, 10.0, 106.0, 38.0, th.radius.min(10.0), th.border_w, th.danger);
    c.draw_text_centered(
        fonts,
        "Close All",
        w - 69.0 + ox,
        34.0,
        13.5,
        true,
        if close_all_foc { Rgba(255, 255, 255, 255) } else { th.danger },
    );

    // Live RAM progress bar
    let ram_frac = (st.ram_used_mb as f32 / st.ram_total_mb.max(1) as f32).clamp(0.0, 1.0);
    c.draw_text(
        fonts,
        &format!("RAM: {} / {} MiB", st.ram_used_mb, st.ram_total_mb),
        18.0 + ox,
        72.0,
        13.0,
        true,
        th.muted,
    );
    c.draw_text_right(
        fonts,
        &format!("{} active", tasks.len()),
        w - 18.0 + ox,
        72.0,
        13.0,
        true,
        th.accent,
    );
    c.fill_rrect(16.0 + ox, 80.0, w - 32.0, 12.0, 6.0, th.surface);
    c.fill_rrect(16.0 + ox, 80.0, ((w - 32.0) * ram_frac).max(12.0), 12.0, 6.0, th.info);

    if tasks.is_empty() {
        c.draw_text_centered(fonts, "No background apps running", w * 0.5 + ox, 230.0, 16.0, true, th.muted);
        c.draw_text_centered(
            fonts,
            "Press Back or tap below to return Home",
            w * 0.5 + ox,
            258.0,
            13.0,
            false,
            th.muted,
        );
    } else {
        for (i, app) in tasks.iter().take(6).enumerate() {
            let ry = 108.0 + (i as f32) * 62.0;
            let row_foc = i == focus;
            let x_foc = row_foc && task_col == 1;
            c.fill_rrect(
                16.0 + ox,
                ry,
                w - 32.0,
                54.0,
                th.radius,
                if row_foc && !x_foc { th.surface_hi } else { th.surface },
            );
            c.stroke_rrect(16.0 + ox, ry, w - 32.0, 54.0, th.radius, th.border_w, th.border);
            c.draw_icon_themed(app.icon, 42.0 + ox, ry + 27.0, 24.0, th.accent, th.surface, th.info);
            c.draw_text(fonts, &truncate(&app.title, 22), 66.0 + ox, ry + 24.0, 15.0, true, th.text);
            c.draw_text(
                fonts,
                &format!("WS {}  |  {} MiB  (Right: X, Enter: go)", app.workspace, app.rss_mb),
                66.0 + ox,
                ry + 43.0,
                11.0,
                false,
                th.muted,
            );
            // Close X button
            c.fill_rrect(
                w - 72.0 + ox,
                ry + 10.0,
                44.0,
                34.0,
                8.0,
                if x_foc { th.danger } else { th.danger_dim },
            );
            c.stroke_rrect(
                w - 72.0 + ox,
                ry + 10.0,
                44.0,
                34.0,
                8.0,
                if x_foc { 2.5 } else { 1.5 },
                if x_foc { th.accent } else { th.danger },
            );
            c.draw_text_centered(
                fonts,
                "X",
                w - 50.0 + ox,
                ry + 32.0,
                15.0,
                true,
                if x_foc { Rgba(255, 255, 255, 255) } else { th.danger },
            );
        }
    }

    let hy = body_h - 62.0;
    c.fill_rrect(16.0 + ox, hy, w - 32.0, 48.0, th.radius, th.surface_hi);
    c.stroke_rrect(16.0 + ox, hy, w - 32.0, 48.0, th.radius, th.border_w, th.border);
    c.draw_text_centered(fonts, "Return to Home", w * 0.5 + ox, hy + 30.0, 15.0, true, th.text);
}

fn draw_bottom_nav(
    c: &mut Canvas,
    fonts: &mut FontCache,
    active: Tab,
    th: &Theme,
    nav_x: f32,
    w: f32,
    y: f32,
    h: f32,
) {
    c.fill_rect(0.0, y, w, h, th.bar_bg);
    c.fill_rect(0.0, y, w, th.border_w, th.border);

    let tw = w / 4.0;
    if active.nav_index().is_some() {
        c.fill_rrect(nav_x + tw * 0.22, y + 2.0, tw * 0.56, 3.5, 2.0, th.accent);
    }

    let tabs = [
        (Tab::Home, "home", "Home"),
        (Tab::Quick, "settings", "Quick"),
        (Tab::Phone, "phone", "Phone"),
        (Tab::System, "power", "System"),
    ];
    for (i, (t, icon, lbl)) in tabs.iter().enumerate() {
        let cx = (i as f32 + 0.5) * tw;
        let is_act = *t == active;
        let col = if is_act { th.accent } else { th.muted };
        c.draw_icon_themed(icon, cx, y + 24.0, 22.0, col, th.bar_bg, th.accent);
        c.draw_text_centered(fonts, lbl, cx, y + 51.0, 12.5, is_act, col);
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}
