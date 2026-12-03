use std::collections::HashMap;
use std::fs;
use std::process::Command;

use crate::sys::{haptic_if, hide_osk, launch_detached, send_app_ipc, send_shell_ipc, set_input_mode_req};
use crate::theme::Prefs;

// =========================================================================
// Minimal zero-dependency JSON parser for `swaymsg -t get_tree / get_workspaces / get_outputs`
// =========================================================================

#[derive(Clone, Debug)]
pub(crate) enum JVal {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(HashMap<String, JVal>),
}

impl JVal {
    pub(crate) fn as_obj(&self) -> Option<&HashMap<String, JVal>> {
        if let JVal::Obj(m) = self { Some(m) } else { None }
    }
    pub(crate) fn as_arr(&self) -> Option<&[JVal]> {
        if let JVal::Arr(a) = self { Some(a) } else { None }
    }
    pub(crate) fn get(&self, k: &str) -> Option<&JVal> {
        self.as_obj()?.get(k)
    }
    pub(crate) fn as_str(&self) -> Option<&str> {
        if let JVal::Str(s) = self { Some(s.as_str()) } else { None }
    }
    pub(crate) fn as_i64(&self) -> Option<i64> {
        if let JVal::Num(n) = self { Some(*n) } else { None }
    }
    pub(crate) fn as_bool(&self) -> Option<bool> {
        if let JVal::Bool(b) = self { Some(*b) } else { None }
    }
}

struct JParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JParser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn parse(&mut self) -> Option<JVal> {
        self.skip_ws();
        let ch = *self.b.get(self.i)?;
        match ch {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => Some(JVal::Str(self.parse_str()?)),
            b't' => {
                self.i += 4;
                Some(JVal::Bool(true))
            }
            b'f' => {
                self.i += 5;
                Some(JVal::Bool(false))
            }
            b'n' => {
                self.i += 4;
                Some(JVal::Null)
            }
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }
    fn parse_str(&mut self) -> Option<String> {
        self.i += 1; // skip '"'
        let mut s = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' {
                return Some(s);
            }
            if c == b'\\' && self.i < self.b.len() {
                let e = self.b[self.i];
                self.i += 1;
                match e {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'/' => s.push('/'),
                    b'n' => s.push('\n'),
                    b'r' => s.push('\r'),
                    b't' => s.push('\t'),
                    b'u' => {
                        if self.i + 4 <= self.b.len() {
                            if let Ok(hex) = std::str::from_utf8(&self.b[self.i..self.i + 4]) {
                                if let Ok(cp) = u32::from_str_radix(hex, 16) {
                                    if let Some(ch) = char::from_u32(cp) {
                                        s.push(ch);
                                    }
                                }
                            }
                            self.i += 4;
                        }
                    }
                    _ => s.push(e as char),
                }
            } else {
                s.push(c as char);
            }
        }
        None
    }
    fn parse_num(&mut self) -> Option<JVal> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.b.len()
            && matches!(self.b[self.i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        {
            self.i += 1;
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).ok()?;
        let n = s
            .parse::<i64>()
            .or_else(|_| s.parse::<f64>().map(|f| f as i64))
            .unwrap_or(0);
        Some(JVal::Num(n))
    }
    fn parse_arr(&mut self) -> Option<JVal> {
        self.i += 1;
        let mut arr = Vec::new();
        loop {
            self.skip_ws();
            if *self.b.get(self.i)? == b']' {
                self.i += 1;
                return Some(JVal::Arr(arr));
            }
            arr.push(self.parse()?);
            self.skip_ws();
            if self.b.get(self.i) == Some(&b',') {
                self.i += 1;
            }
        }
    }
    fn parse_obj(&mut self) -> Option<JVal> {
        self.i += 1;
        let mut map = HashMap::new();
        loop {
            self.skip_ws();
            if *self.b.get(self.i)? == b'}' {
                self.i += 1;
                return Some(JVal::Obj(map));
            }
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.i) == Some(&b':') {
                self.i += 1;
            }
            let v = self.parse()?;
            map.insert(k, v);
            self.skip_ws();
            if self.b.get(self.i) == Some(&b',') {
                self.i += 1;
            }
        }
    }
}

pub(crate) fn parse_json(raw: &str) -> Option<JVal> {
    JParser {
        b: raw.as_bytes(),
        i: 0,
    }
    .parse()
}

// =========================================================================
// Sway IPC Helpers
// =========================================================================

pub fn is_sway() -> bool {
    std::env::var("SWAYSOCK").is_ok()
}

pub fn sway_cmd(cmd: &str) -> bool {
    Command::new("swaymsg")
        .arg(cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn sway_query(kind: &str) -> Option<JVal> {
    let out = Command::new("swaymsg").args(["-t", kind]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    parse_json(&s)
}

#[derive(Clone, Debug)]
pub struct SwayWindow {
    pub con_id: i64,
    pub pid: u32,
    pub app_id: String,
    pub title: String,
    pub icon: &'static str,
    pub workspace: i32,
    pub focused: bool,
    pub rss_mb: u32,
}

fn proc_rss_mb(pid: u32) -> u32 {
    let Ok(status) = fs::read_to_string(format!("/proc/{}/status", pid)) else {
        return 0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u32 = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            return (kb + 512) / 1024;
        }
    }
    0
}

fn icon_for_app(app_id: &str, title: &str) -> &'static str {
    let low = format!("{} {}", app_id, title).to_ascii_lowercase();
    if low.contains("camera") {
        "camera"
    } else if low.contains("falkon") || low.contains("chromium") || low.contains("firefox") || low.contains("badwolf") || low.contains("browser") {
        "browser"
    } else if low.contains("files") || low.contains("pcmanfm") {
        "files"
    } else if low.contains("terminal") || low.contains("foot") || low.contains("term") {
        "terminal"
    } else if low.contains("calc") {
        "calc"
    } else if low.contains("gallery") || low.contains("imv") || low.contains("photo") || low.contains("mpv") || low.contains("yt_ui") || low.contains("ytc") {
        "photos"
    } else if low.contains("apps") || low.contains("store") || low.contains("games") || low.contains("j2me") || low.contains("retroarch") {
        "apps"
    } else if low.contains("notif") {
        "bell"
    } else if low.contains("phone") || low.contains("dialer") || low.contains("messages") || low.contains("sms") {
        "phone"
    } else {
        "tasks"
    }
}

fn pretty_title(app_id: &str, title: &str) -> String {
    let low = app_id.to_ascii_lowercase();
    if low.contains("cat-s22flip-camera") {
        return "Camera".into();
    }
    if low.contains("cat-s22flip-gallery") {
        return "Gallery".into();
    }
    if low.contains("cat-s22flip-files") {
        return "Files".into();
    }
    if low.contains("cat-s22flip-calc") {
        return "Calculator".into();
    }
    if low.contains("cat-s22flip-terminal") {
        return "Terminal".into();
    }
    if low.contains("cat-s22flip-apps") {
        return "Apps & Store".into();
    }
    if low.contains("cat-s22flip-notifs") {
        return "Notifications".into();
    }
    if low.contains("cat-s22flip-games") {
        return "Arcade Games".into();
    }
    if low.contains("cat-s22flip-j2me") {
        return "FreeJ2ME-Plus".into();
    }
    if low.contains("cat-s22flip-messages") {
        return "Messages (SMS)".into();
    }
    if low.contains("cat-s22flip-clock") {
        return "Clock & Alarms".into();
    }
    if low.contains("cat-s22flip-contacts") {
        return "Contacts".into();
    }
    if low.contains("retroarch") {
        return "RetroArch".into();
    }
    if low.contains("yt_ui") || low.contains("ytc") {
        return "YouTube (ytc)".into();
    }
    if low.contains("falkon") {
        return if title.is_empty() { "Browser (Falkon)".into() } else { format!("Web: {}", title) };
    }
    if low.contains("chromium") {
        return if title.is_empty() { "Browser (Chromium)".into() } else { format!("Web: {}", title) };
    }
    if low.contains("firefox") {
        return if title.is_empty() { "Browser (Firefox)".into() } else { format!("Web: {}", title) };
    }
    if low.contains("badwolf") {
        return if title.is_empty() { "Browser (BadWolf)".into() } else { format!("BadWolf: {}", title) };
    }
    if low.contains("mpv") {
        return if title.is_empty() { "Video Player (mpv)".into() } else { format!("mpv: {}", title) };
    }
    if !title.is_empty() {
        title.to_string()
    } else if !app_id.is_empty() {
        app_id.to_string()
    } else {
        "Application".into()
    }
}

fn walk_tree(node: &JVal, cur_ws: i32, out: &mut Vec<SwayWindow>) {
    let ntype = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let ws = if ntype == "workspace" {
        node.get("num").and_then(|v| v.as_i64()).unwrap_or(cur_ws as i64) as i32
    } else {
        cur_ws
    };

    if let Some(pid) = node.get("pid").and_then(|v| v.as_i64()) {
        if pid > 0 {
            let con_id = node.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let app_id = node
                .get("app_id")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    node.get("window_properties")
                        .and_then(|wp| wp.get("class"))
                        .and_then(|c| c.as_str())
                })
                .unwrap_or("")
                .to_string();
            let raw_title = node.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let focused = node.get("focused").and_then(|v| v.as_bool()).unwrap_or(false);
            out.push(SwayWindow {
                con_id,
                pid: pid as u32,
                icon: icon_for_app(&app_id, raw_title),
                title: pretty_title(&app_id, raw_title),
                app_id,
                workspace: ws,
                focused,
                rss_mb: proc_rss_mb(pid as u32),
            });
        }
    }

    for key in ["nodes", "floating_nodes"] {
        if let Some(arr) = node.get(key).and_then(|v| v.as_arr()) {
            for child in arr {
                walk_tree(child, ws, out);
            }
        }
    }
}

pub fn sway_all_windows() -> Vec<SwayWindow> {
    let Some(tree) = sway_query("get_tree") else {
        return Vec::new();
    };
    let mut wins = Vec::new();
    walk_tree(&tree, 0, &mut wins);
    wins
}

/// Real external app windows (excluding our permanent Home/Shell window).
pub fn sway_list_apps() -> Vec<SwayWindow> {
    sway_all_windows()
        .into_iter()
        .filter(|w| !w.app_id.starts_with("cat-s22flip-home"))
        .collect()
}

pub fn sway_focused_window() -> Option<SwayWindow> {
    sway_all_windows().into_iter().find(|w| w.focused)
}

pub fn sway_focus_window(con_id: i64) {
    sway_cmd(&format!("[con_id={}] focus", con_id));
}

pub fn sway_kill_window(con_id: i64) {
    sway_cmd(&format!("[con_id={}] kill", con_id));
}

pub fn sway_kill_window_pid(con_id: i64, pid: u32) {
    let was_cam = crate::sys::read_pid("/tmp/cat-s22flip-camera.pid") == Some(pid);
    if con_id > 0 {
        sway_cmd(&format!("[con_id={}] kill", con_id));
    }
    if pid > 1 {
        let _ = Command::new("pkill")
            .args(["-TERM", "-P", &pid.to_string()])
            .status();
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        std::thread::sleep(std::time::Duration::from_millis(140));
        if std::path::Path::new(&format!("/proc/{}", pid)).exists() {
            let _ = Command::new("pkill")
                .args(["-9", "-P", &pid.to_string()])
                .status();
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    if was_cam {
        crate::cover::cover_off();
    }
}

pub fn sway_kill_all_apps() {
    for w in sway_list_apps() {
        sway_kill_window_pid(w.con_id, w.pid);
    }
    sway_cmd("workspace number 1");
}

pub fn inject_key(cmd: &str) {
    let _ = fs::write("/run/cat-s22flip-inject", format!("{}\n", cmd));
}

/// Focus an existing window matching `app_id_needle`, or spawn cleanly on its assigned workspace.
pub fn sway_launch_or_focus(app_id_needle: &str, bin: &str, args: &[&str]) {
    if !is_sway() {
        launch_detached(bin, args);
        return;
    }

    let wins = sway_all_windows();
    let needle = app_id_needle.to_ascii_lowercase();
    if !needle.is_empty() {
        if let Some(existing) = wins.iter().find(|w| {
            w.app_id.to_ascii_lowercase().contains(&needle)
                || w.title.to_ascii_lowercase().contains(&needle)
        }) {
            sway_focus_window(existing.con_id);
            return;
        }
    }

    let ws = match needle.as_str() {
        "cat-s22flip-camera" => 2,
        "falkon" | "org.kde.falkon" | "chromium" | "firefox" | "badwolf" | "org.hacktivis.badwolf" | "cat-s22flip-browser" => 3,
        "cat-s22flip-files" => 4,
        "cat-s22flip-terminal" => 5,
        "cat-s22flip-calc" => 6,
        "cat-s22flip-gallery" => 7,
        "cat-s22flip-apps" => 8,
        "cat-s22flip-notifs" => 9,
        "mpv" => 10,
        "cat-s22flip-games" => 11,
        "cat-s22flip-j2me" => 12,
        "yt_ui" | "ytc" => 13,
        "cat-s22flip-messages" => 14,
        "retroarch" | "com.libretro.retroarch" => 15,
        "cat-s22flip-clock" => 16,
        "cat-s22flip-contacts" => 17,
        _ => {
            let used: Vec<i32> = wins.iter().map(|w| w.workspace).collect();
            (18..=22).find(|n| !used.contains(n)).unwrap_or(18)
        }
    };
    sway_cmd(&format!("workspace number {}", ws));
    launch_detached(bin, args);
}

/// Returns true if the currently focused Sway workspace (other than ws 1) has 0 windows.
pub fn sway_focused_ws_is_empty() -> bool {
    if !is_sway() {
        return false;
    }
    let Some(ws_list) = sway_query("get_workspaces") else {
        return false;
    };
    let Some(arr) = ws_list.as_arr() else {
        return false;
    };
    let focused_ws = arr
        .iter()
        .find(|w| w.get("focused").and_then(|v| v.as_bool()).unwrap_or(false))
        .and_then(|w| w.get("num").and_then(|v| v.as_i64()))
        .unwrap_or(1) as i32;

    if focused_ws == 1 {
        return false;
    }
    !sway_all_windows().iter().any(|w| w.workspace == focused_ws)
}

fn sway_dsi_powered_on() -> bool {
    let Some(outs) = sway_query("get_outputs") else {
        return true;
    };
    let Some(arr) = outs.as_arr() else {
        return true;
    };
    for o in arr {
        let name = o.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if name.starts_with("DSI") || arr.len() == 1 {
            return o.get("power").and_then(|v| v.as_bool()).unwrap_or(true);
        }
    }
    true
}

/// Fast (<5 ms) native Rust dispatcher for all physical hardware buttons under Sway.
pub fn handle_hardware_button(btn: &str) {
    let prefs = Prefs::load();
    let cur_tab = fs::read_to_string("/tmp/cat-s22flip-shell.tab")
        .unwrap_or_default()
        .trim()
        .to_string();
    let focused = sway_focused_window();
    let on_home_ws = focused.as_ref().map(|w| w.workspace == 1).unwrap_or(false);

    match btn {
        "home" => {
            hide_osk();
            set_input_mode_req("abc");
            haptic_if(prefs.haptics, 20);
            send_shell_ipc("home");
            sway_cmd("fullscreen disable");
            sway_cmd("workspace number 1");
        }
        "quick" => {
            hide_osk();
            set_input_mode_req("abc");
            haptic_if(prefs.haptics, 22);
            if on_home_ws && cur_tab == "quick" {
                let apps = sway_list_apps();
                if let Some(first) = apps.first() {
                    sway_cmd("workspace back_and_forth");
                    if sway_focused_window().map(|w| w.workspace == 1).unwrap_or(true) {
                        sway_focus_window(first.con_id);
                    }
                } else {
                    send_shell_ipc("home");
                }
            } else {
                send_shell_ipc("quick-shade");
                sway_cmd("fullscreen disable");
                sway_cmd("workspace number 1");
            }
        }
        "tasks" => {
            hide_osk();
            set_input_mode_req("abc");
            haptic_if(prefs.haptics, 22);
            if on_home_ws && cur_tab == "tasks" {
                let apps = sway_list_apps();
                if let Some(first) = apps.first() {
                    sway_cmd("workspace back_and_forth");
                    if sway_focused_window().map(|w| w.workspace == 1).unwrap_or(true) {
                        sway_focus_window(first.con_id);
                    }
                } else {
                    send_shell_ipc("home");
                }
            } else {
                send_shell_ipc("tasks");
                sway_cmd("fullscreen disable");
                sway_cmd("workspace number 1");
            }
        }
        "phone" => {
            if let Some(w) = focused.as_ref() {
                if w.app_id.eq_ignore_ascii_case("cat-s22flip-j2me")
                    && std::path::Path::new("/tmp/cat-s22flip-j2me.ingame").exists()
                {
                    haptic_if(prefs.haptics, 12);
                    send_app_ipc("j2me", "softleft");
                    return;
                }
            }
            hide_osk();
            haptic_if(prefs.haptics, 22);
            if on_home_ws && cur_tab == "phone" {
                send_shell_ipc("phone-call");
            } else {
                send_shell_ipc("phone");
                sway_cmd("fullscreen disable");
                sway_cmd("workspace number 1");
            }
        }
        "system" => {
            hide_osk();
            set_input_mode_req("abc");
            haptic_if(prefs.haptics, 75);
            send_shell_ipc("system");
            sway_cmd("fullscreen disable");
            sway_cmd("workspace number 1");
        }
        "notifs" => {
            hide_osk();
            set_input_mode_req("abc");
            haptic_if(prefs.haptics, 20);
            if let Some(w) = focused.as_ref() {
                if w.app_id.starts_with("cat-s22flip-notifs") {
                    sway_kill_window(w.con_id);
                    sway_cmd("workspace number 1");
                    return;
                }
            }
            sway_launch_or_focus(
                "cat-s22flip-notifs",
                "/usr/local/bin/cat-s22flip-shell",
                &["--notifs"],
            );
        }
        "back" => {
            haptic_if(prefs.haptics, 16);
            // Always dismiss the on-screen virtual keyboard first if it is visible!
            if hide_osk() {
                return;
            }
            if let Some(w) = focused {
                let low = w.app_id.to_ascii_lowercase();
                if low.starts_with("cat-s22flip-home") {
                    send_shell_ipc("back");
                } else if low.starts_with("cat-s22flip-gallery") {
                    send_app_ipc("gallery", "back");
                } else if low.starts_with("cat-s22flip-files") {
                    send_app_ipc("files", "back");
                } else if low.starts_with("cat-s22flip-games") {
                    send_app_ipc("games", "back");
                } else if low.starts_with("cat-s22flip-j2me") {
                    send_app_ipc("j2me", "back");
                } else if low.starts_with("cat-s22flip-messages") {
                    send_app_ipc("messages", "back");
                } else if low.starts_with("cat-s22flip-clock") {
                    send_app_ipc("clock", "back");
                } else if low.starts_with("cat-s22flip-contacts") {
                    send_app_ipc("contacts", "back");
                } else if low.starts_with("cat-s22flip-maps") {
                    send_app_ipc("maps", "back");
                } else if low.starts_with("cat-s22flip-notes") {
                    send_app_ipc("notes", "back");
                } else if low.starts_with("cat-s22flip-recorder") {
                    send_app_ipc("recorder", "back");
                } else if low.starts_with("cat-s22flip-sensors") {
                    send_app_ipc("sensors", "back");
                } else if low.starts_with("cat-s22flip-apps") {
                    send_app_ipc("apps", "back");
                } else if low.starts_with("cat-s22flip-camera")
                    || low.starts_with("cat-s22flip-notifs")
                {
                    sway_kill_window_pid(w.con_id, w.pid);
                    sway_cmd("workspace number 1");
                } else if low.contains("falkon")
                    || low.contains("chromium")
                    || low.contains("firefox")
                    || low.contains("badwolf")
                {
                    // Real browser Back (Alt+Left) — use physical Home key to return Home!
                    inject_key("alt-left");
                } else if low.contains("yt_ui")
                    || low.contains("ytc")
                    || low.contains("retroarch")
                    || low.contains("mpv")
                {
                    // Real in-app Back (Escape) for YouTube, RetroArch & mpv
                    inject_key("esc");
                } else {
                    // Return cleanly to Home, keeping app alive in Multitask
                    send_shell_ipc("home");
                    sway_cmd("workspace number 1");
                }
            } else {
                send_shell_ipc("home");
                sway_cmd("workspace number 1");
            }
        }
        "power-tap" => {
            if !sway_dsi_powered_on() {
                launch_detached("/usr/local/bin/cat-s22flip-lid-open", &[]);
            } else if focused
                .as_ref()
                .map(|w| w.app_id.eq_ignore_ascii_case("cat-s22flip-j2me"))
                .unwrap_or(false)
                && std::path::Path::new("/tmp/cat-s22flip-j2me.ingame").exists()
            {
                haptic_if(prefs.haptics, 12);
                send_app_ipc("j2me", "softright");
            } else {
                // Flip-phone red Hang-up button: hang up call + return Home (never blank screen!)
                let _ = Command::new("mmcli")
                    .args(["-m", "any", "--voice-hangup-all"])
                    .output();
                haptic_if(prefs.haptics, 22);
                send_shell_ipc("home");
                sway_cmd("fullscreen disable");
                sway_cmd("workspace number 1");
            }
        }
        _ => {}
    }
}
