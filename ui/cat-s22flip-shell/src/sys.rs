use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const BL_PATH: &str = "/sys/class/backlight/backlight/brightness";
pub const BL_MAX_PATH: &str = "/sys/class/backlight/backlight/max_brightness";
pub const TORCH_PATH: &str = "/sys/class/leds/white:torch/brightness";
pub const KBD_BL_PATH: &str = "/sys/class/leds/white:kbd_backlight/brightness";
pub const INPUT_MODE_PATH: &str = "/run/cat-s22flip-input-mode";

fn find_battery_dir() -> Option<String> {
    for candidate in [
        "/sys/class/power_supply/pm8916-bms-vm",
        "/sys/class/power_supply/battery",
    ] {
        if fs::metadata(format!("{}/capacity", candidate)).is_ok() {
            return Some(candidate.to_string());
        }
    }
    if let Ok(rd) = fs::read_dir("/sys/class/power_supply") {
        for entry in rd.flatten() {
            let p = entry.path();
            let ty = read_trim(&format!("{}/type", p.display()));
            if ty.eq_ignore_ascii_case("battery")
                && fs::metadata(format!("{}/capacity", p.display())).is_ok()
            {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct WifiNet {
    pub ssid: String,
    pub signal: u8,
    pub secure: bool,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct BtDev {
    pub mac: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveCall {
    pub id: String,
    pub number: String,
    pub contact_name: String,
    pub state: String,     // ringing-in, dialing, ringing-out, active, held
    pub direction: String, // incoming, outgoing
}

#[derive(Clone, Debug)]
pub struct SysState {
    pub time_str: String,
    pub date_str: String,
    pub input_mode: String,
    pub bat_pct: i32,
    pub bat_charging: bool,
    pub brightness: i32,
    pub brightness_max: i32,
    pub torch_on: bool,
    pub kbd_bl_on: bool,
    pub volume_pct: i32,
    pub audio_port: String,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub wifi_nets: Vec<WifiNet>,
    pub wifi_scanning: bool,
    pub wifi_status: String,
    pub bt_enabled: bool,
    pub bt_devs: Vec<BtDev>,
    pub bt_scanning: bool,
    pub bt_status: String,
    pub modem_summary: String,
    pub modem_state: String,
    pub cell_reg: String,
    pub cell_tech: String,
    pub cell_oper: String,
    pub cell_pct: i32,
    pub cell_sim: String,
    pub cell_data_on: bool,
    pub active_call: Option<ActiveCall>,
    pub cpu_temp_c: i32,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub uptime_str: String,
    pub ip_wlan: String,
    pub ip_usb: String,
    pub kernel_ver: String,
}

impl Default for SysState {
    fn default() -> Self {
        Self {
            time_str: "--:--".into(),
            date_str: "---".into(),
            input_mode: "abc".into(),
            bat_pct: 0,
            bat_charging: false,
            brightness: 140,
            brightness_max: 255,
            torch_on: false,
            kbd_bl_on: true,
            volume_pct: 60,
            audio_port: "Speaker".into(),
            wifi_enabled: true,
            wifi_ssid: String::new(),
            wifi_nets: Vec::new(),
            wifi_scanning: false,
            wifi_status: String::new(),
            bt_enabled: false,
            bt_devs: Vec::new(),
            bt_scanning: false,
            bt_status: String::new(),
            modem_summary: "Checking modem...".into(),
            modem_state: "idle".into(),
            cell_reg: "unknown".into(),
            cell_tech: "None".into(),
            cell_oper: String::new(),
            cell_pct: 0,
            cell_sim: "checking".into(),
            cell_data_on: false,
            active_call: None,
            cpu_temp_c: 0,
            ram_used_mb: 0,
            ram_total_mb: 1847,
            uptime_str: "0m".into(),
            ip_wlan: "-".into(),
            ip_usb: "-".into(),
            kernel_ver: "7.0.0".into(),
        }
    }
}

fn read_trim(path: &str) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn read_i32(path: &str, default: i32) -> i32 {
    read_trim(path).parse::<i32>().unwrap_or(default)
}

fn run_out(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

#[allow(deprecated)]
pub fn local_time_date() -> (String, String) {
    local_time_date_fmt(true)
}

#[allow(deprecated)]
extern "C" {
    fn tzset();
}

/// Force musl libc to pick up live `/etc/timezone` changes without restarting the process.
fn sync_process_tz() {
    let tz = get_timezone();
    let val = format!(":/usr/share/zoneinfo/{}", tz);
    if std::env::var("TZ").ok().as_deref() != Some(val.as_str()) {
        std::env::set_var("TZ", &val);
        unsafe { tzset(); }
    }
}

pub fn local_time_date_fmt(clock_24h: bool) -> (String, String) {
    sync_process_tz();
    unsafe {
        let mut t: i64 = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let d = days.get(tm.tm_wday as usize).copied().unwrap_or("Day");
        let m = months.get(tm.tm_mon as usize).copied().unwrap_or("Mon");
        let time_s = if clock_24h {
            format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
        } else {
            let h12 = match tm.tm_hour % 12 {
                0 => 12,
                h => h,
            };
            let ap = if tm.tm_hour >= 12 { "PM" } else { "AM" };
            format!("{}:{:02} {}", h12, tm.tm_min, ap)
        };
        let date_s = format!("{}, {} {}", d, m, tm.tm_mday);
        (time_s, date_s)
    }
}

pub fn poll_fast(st: &mut SysState) {
    let (ts, ds) = local_time_date();
    st.time_str = ts;
    st.date_str = ds;

    let mode = read_trim(INPUT_MODE_PATH);
    if !mode.is_empty() {
        st.input_mode = mode;
    }

    if let Some(bdir) = find_battery_dir() {
        st.bat_pct = read_i32(&format!("{}/capacity", bdir), st.bat_pct).clamp(0, 100);
        let bstat = read_trim(&format!("{}/status", bdir));
        st.bat_charging = bstat == "Charging" || bstat == "Full";
    }

    st.brightness_max = read_i32(BL_MAX_PATH, 255).max(1);
    st.brightness = read_i32(BL_PATH, st.brightness).clamp(0, st.brightness_max);
    st.torch_on = read_i32(TORCH_PATH, 0) > 0;
    st.kbd_bl_on = read_i32(KBD_BL_PATH, 0) > 0;

    let temp_mc = read_i32("/sys/class/thermal/thermal_zone0/temp", 0);
    st.cpu_temp_c = if temp_mc > 1000 { temp_mc / 1000 } else { temp_mc };

    let mem = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in mem.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    if total_kb > 0 {
        st.ram_total_mb = total_kb / 1024;
        st.ram_used_mb = total_kb.saturating_sub(avail_kb) / 1024;
    }

    let up = read_trim("/proc/uptime");
    if let Some(secs_s) = up.split_whitespace().next() {
        let secs = secs_s.parse::<f64>().unwrap_or(0.0) as u64;
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        st.uptime_str = if h > 0 {
            format!("{}h {}m", h, m)
        } else {
            format!("{}m", m)
        };
    }

    let k = read_trim("/proc/sys/kernel/osrelease");
    if !k.is_empty() {
        st.kernel_ver = k.split('-').next().unwrap_or(&k).to_string();
    }
}

pub fn spawn_background_poller(state: Arc<Mutex<SysState>>) {
    // Dedicated fast voice-call watcher (1.2s) so In-Call UI responds immediately
    let st_call = Arc::clone(&state);
    thread::spawn(move || loop {
        let cur = poll_active_call();
        if let Ok(mut st) = st_call.lock() {
            st.active_call = cur;
        }
        thread::sleep(Duration::from_millis(1200));
    });

    thread::spawn(move || loop {
        // Volume
        let vol_out = run_out("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
        let vol_pct = vol_out
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| (v * 100.0 + 0.5) as i32);

        // Wi-Fi radio + active SSID (no active rescan on background poll)
        let wifi_radio = run_out("nmcli", &["-t", "-f", "WIFI", "general"]);
        let wifi_on = wifi_radio.trim().eq_ignore_ascii_case("enabled");
        let mut active_ssid = String::new();
        if wifi_on {
            let cons = run_out("nmcli", &["-t", "-f", "NAME,TYPE", "con", "show", "--active"]);
            for line in cons.lines() {
                if let Some((name, kind)) = line.rsplit_once(':') {
                    if kind == "802-11-wireless" && !name.is_empty() {
                        active_ssid = name.to_string();
                        break;
                    }
                }
            }
        }

        // Bluetooth
        let bt_out = run_out("bluetoothctl", &["show"]);
        let bt_on = bt_out.contains("Powered: yes");

        // ModemManager (-K key-value output avoids ANSI color escape codes)
        let mm_out = run_out("mmcli", &["-m", "any", "-K"]);
        let mut modem_state = String::from("offline");
        let mut failed_reason = String::new();
        let mut operator = String::new();
        if !mm_out.is_empty() {
            for line in mm_out.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    if key == "modem.generic.state" {
                        modem_state = val.to_string();
                    } else if key == "modem.generic.state-failed-reason" && val != "--" {
                        failed_reason = val.to_string();
                    } else if key == "modem.3gpp.operator-name" && val != "--" {
                        operator = val.to_string();
                    }
                }
            }
        }
        let cs_qmi = get_cellular_status();
        let modem_summary = if !failed_reason.is_empty() {
            let pretty = match failed_reason.as_str() {
                "sim-missing" => "No SIM",
                other => other,
            };
            format!("4G Modem ({})", pretty)
        } else if !operator.is_empty() {
            format!("4G {} ({})", operator, modem_state)
        } else if cs_qmi.reg == "registered" {
            modem_state = "registered".into();
            if cs_qmi.dbm != 0 {
                format!("{} {} ({} dBm)", cs_qmi.oper, cs_qmi.tech, cs_qmi.dbm)
            } else {
                format!("{} {}", cs_qmi.oper, cs_qmi.tech)
            }
        } else if cs_qmi.sim == "pin-required" {
            modem_state = "locked".into();
            "SIM PIN Required".into()
        } else if cs_qmi.sim == "absent" || cs_qmi.sim == "no-atr" {
            modem_state = "no-sim".into();
            if cs_qmi.dbm != 0 {
                format!("No SIM ({} {})", cs_qmi.oper, cs_qmi.tech)
            } else {
                "No SIM".into()
            }
        } else if cs_qmi.mode == "online" {
            modem_state = cs_qmi.reg.clone();
            format!("{} ({})", cs_qmi.oper, cs_qmi.reg)
        } else if mm_out.is_empty() {
            "Modem starting...".to_string()
        } else {
            format!("4G Modem: {}", modem_state)
        };

        // IPs + Mobile Data state (supports both IPv4 and IPv6-only carriers like AT&T/UNEFON MX)
        let ip_out = run_out("ip", &["-4", "-o", "addr", "show"]);
        let mut ip_wlan = "-".to_string();
        let mut ip_usb = "-".to_string();
        for line in ip_out.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                let iface = parts[1];
                let addr = parts[3].split('/').next().unwrap_or("-");
                if iface == "wlan0" {
                    ip_wlan = addr.to_string();
                } else if iface.starts_with("usb") {
                    ip_usb = addr.to_string();
                }
            }
        }
        let cell_data_on = is_mobile_data_live();

        if let Ok(mut st) = state.lock() {
            if let Some(vp) = vol_pct {
                st.volume_pct = vp.clamp(0, 100);
            }
            st.wifi_enabled = wifi_on;
            st.wifi_ssid = active_ssid;
            st.bt_enabled = bt_on;
            st.modem_state = modem_state;
            st.modem_summary = modem_summary;
            st.cell_reg = cs_qmi.reg;
            st.cell_tech = cs_qmi.tech;
            st.cell_oper = cs_qmi.oper;
            st.cell_pct = cs_qmi.pct;
            st.cell_sim = cs_qmi.sim;
            st.cell_data_on = cell_data_on;
            st.ip_wlan = ip_wlan;
            st.ip_usb = ip_usb;
        }

        thread::sleep(Duration::from_millis(5000));
    });
}

/// Lightweight poller for the top status bar (avoids duplicate bluetoothctl/mmcli forks).
/// Also polls active calls (~1.5s) for the return-to-call banner, QMI signal/tech (~15s), and alarms.
pub fn spawn_bar_poller(state: Arc<Mutex<SysState>>) {
    let call_state = Arc::clone(&state);
    thread::spawn(move || loop {
        let cur = poll_active_call();
        if let Ok(mut st) = call_state.lock() {
            st.active_call = cur;
        }
        thread::sleep(Duration::from_millis(1500));
    });
    thread::spawn(move || {
        let mut tick: u32 = 0;
        let mut last_alarm_fired_min: i32 = -1;
        loop {
            let vol_out = run_out("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
            let vol_pct = vol_out
                .split_whitespace()
                .nth(1)
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| (v * 100.0 + 0.5) as i32);

            let wifi_radio = run_out("nmcli", &["-t", "-f", "WIFI", "general"]);
            let wifi_on = wifi_radio.trim().eq_ignore_ascii_case("enabled");
            let mut active_ssid = String::new();
            if wifi_on {
                let cons = run_out("nmcli", &["-t", "-f", "NAME,TYPE", "con", "show", "--active"]);
                for line in cons.lines() {
                    if let Some((name, kind)) = line.rsplit_once(':') {
                        if kind == "802-11-wireless" && !name.is_empty() {
                            active_ssid = name.to_string();
                            break;
                        }
                    }
                }
            }

            let cell_update = if tick % 3 == 0 {
                Some(get_cellular_status())
            } else {
                None
            };

            // Check background alarms once every ~10s so alarms fire even when Clock app is closed
            if tick % 2 == 0 {
                check_background_alarms(&mut last_alarm_fired_min);
            }

            if let Ok(mut st) = state.lock() {
                if let Some(vp) = vol_pct {
                    st.volume_pct = vp.clamp(0, 100);
                }
                st.wifi_enabled = wifi_on;
                st.wifi_ssid = active_ssid;
                if let Some(cs) = cell_update {
                    st.cell_reg = cs.reg;
                    st.cell_tech = cs.tech;
                    st.cell_oper = cs.oper;
                    st.cell_pct = cs.pct;
                    st.cell_sim = cs.sim;
                }
            }
            tick = tick.wrapping_add(1);
            thread::sleep(Duration::from_millis(5000));
        }
    });
}

pub fn alarm_sync_rtc() {
    thread::spawn(|| {
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "sync"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

pub fn alarm_preview(mode: String, tone: String) {
    thread::spawn(move || {
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "preview", &mode, &tone])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

pub fn alarm_stop() {
    let _ = fs::remove_file("/tmp/cat-s22flip-alarm-ringing");
    thread::spawn(|| {
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "stop"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

pub fn alarm_snooze(mins: u32) {
    let _ = fs::remove_file("/tmp/cat-s22flip-alarm-ringing");
    let ms = mins.to_string();
    thread::spawn(move || {
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "snooze", &ms])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

/// Returns human-readable hardware PM8916 RTC wake status for the Clock UI.
pub fn alarm_rtc_status_line() -> String {
    let wake = fs::read_to_string("/sys/class/rtc/rtc0/wakealarm")
        .unwrap_or_default()
        .trim()
        .to_string();
    let armed = !wake.is_empty() && wake != "0";
    if let Ok(next) = fs::read_to_string("/tmp/cat-s22flip-alarm-next.tsv") {
        let p: Vec<&str> = next.trim().split('\t').collect();
        if p.len() >= 5 && armed {
            return format!("RTC Wake Armed: {} ({})", p[4], p[1]);
        }
    }
    if armed {
        "RTC Wake Armed (sleep-safe)".into()
    } else {
        "RTC Wake: Idle (enable an alarm)".into()
    }
}

pub fn lookup_contact_name(number: &str) -> String {
    let digits: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 {
        return String::new();
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let Ok(raw) = fs::read_to_string(format!("{}/.config/cat-s22flip/contacts.tsv", home)) else {
        return String::new();
    };
    let tail_n = digits.len().min(7);
    let tail = &digits[digits.len() - tail_n..];
    for line in raw.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 2 {
            let cd: String = p[1].chars().filter(|c| c.is_ascii_digit()).collect();
            if !cd.is_empty() && (cd == digits || cd.ends_with(tail) || digits.ends_with(&cd)) {
                return p[0].trim().to_string();
            }
        }
    }
    String::new()
}

pub fn poll_active_call() -> Option<ActiveCall> {
    let list = run_out("mmcli", &["-m", "any", "--voice-list-calls"]);
    for line in list.lines() {
        let low = line.to_ascii_lowercase();
        if low.contains("terminated") || !line.contains("/Call/") {
            continue;
        }
        if let Some(pos) = line.find("/Call/") {
            let cid: String = line[pos + 6..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if cid.is_empty() {
                continue;
            }
            let kv = run_out("mmcli", &["-m", "any", "-o", &cid, "-K"]);
            let mut number = String::new();
            let mut state = String::new();
            let mut direction = String::new();
            for l in kv.lines() {
                if let Some((k, v)) = l.split_once(':') {
                    let k = k.trim();
                    let v = v.trim();
                    if v == "--" {
                        continue;
                    }
                    match k {
                        "call.properties.number" => number = v.to_string(),
                        "call.properties.state" => state = v.to_string(),
                        "call.properties.direction" => direction = v.to_string(),
                        _ => {}
                    }
                }
            }
            if state == "terminated" || state == "unknown" || state.is_empty() {
                continue;
            }
            let contact_name = lookup_contact_name(&number);
            return Some(ActiveCall {
                id: cid,
                number: if number.is_empty() { "Unknown".into() } else { number },
                contact_name,
                state,
                direction,
            });
        }
    }
    None
}

static VOICE_AUDIO_STATE: Mutex<(Option<u32>, bool, bool)> =
    Mutex::new((None, false, false));

/// Open/route/close Qualcomm QDSP6 CS-Voice (`hw:0,3`) hostless downlink & uplink
/// for live cellular calls via `/usr/local/bin/cat-s22flip-voice-audio` (libasound).
/// Routes voice directly to Earpiece (`PRI_MI2S_RX` + `EAR_S`) or Speaker (`QUIN_MI2S_RX`)
/// and internal mic (`TERT_MI2S_TX` + `AMIC1`).
pub fn voice_audio_sync(active: bool, speaker: bool) {
    let Ok(mut guard) = VOICE_AUDIO_STATE.lock() else {
        return;
    };
    if !active {
        if guard.1 {
            if let Some(p) = guard.0.take() {
                kill_pid(p);
            }
            guard.1 = false;
            guard.2 = false;
        }
        return;
    }

    let need_start = !guard.1 || guard.0.is_none();
    let route_changed = guard.2 != speaker;
    guard.1 = true;
    guard.2 = speaker;

    if need_start {
        if Path::new("/dev/snd/pcmC0D3p").exists() {
            let mode = if speaker { "speaker" } else { "earpiece" };
            guard.0 = Command::new("/usr/local/bin/cat-s22flip-voice-audio")
                .arg(mode)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
                .map(|c| c.id());
        }
    } else if route_changed {
        if let Some(pid) = guard.0 {
            let sig = if speaker { "-USR2" } else { "-USR1" };
            let _ = Command::new("kill")
                .args([sig, &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn is_mobile_data_live() -> bool {
    let wwan_radio = run_out("nmcli", &["radio", "wwan"]);
    if wwan_radio.trim().eq_ignore_ascii_case("disabled") {
        return false;
    }
    let nm_dev = run_out("nmcli", &["-t", "-f", "TYPE,STATE", "dev"]);
    if nm_dev.lines().any(|l| l.starts_with("gsm:connected") || l.starts_with("gsm:connecting")) {
        return true;
    }
    let ip_all = run_out("ip", &["-o", "addr", "show", "dev", "wwan0"]);
    ip_all.contains("inet ") || ip_all.contains("scope global")
}

pub fn toggle_mobile_data(state: Arc<Mutex<SysState>>) {
    let want_on = {
        let mut st = state.lock().unwrap();
        let next = !st.cell_data_on;
        st.cell_data_on = next;
        next
    };
    thread::spawn(move || {
        let arg = if want_on { "on" } else { "off" };
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-cellular", "data", arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let live = if want_on {
            is_mobile_data_live() || !run_out("nmcli", &["radio", "wwan"]).trim().eq_ignore_ascii_case("disabled")
        } else {
            false
        };
        if let Ok(mut st) = state.lock() {
            st.cell_data_on = live;
        }
    });
}

pub fn call_answer(state: Arc<Mutex<SysState>>, cid: String) {
    thread::spawn(move || {
        let _ = Command::new("mmcli")
            .args(["-m", "any", "-o", &cid, "--accept"])
            .status();
        voice_audio_sync(true, false);
        let cur = poll_active_call();
        if let Ok(mut st) = state.lock() {
            st.active_call = cur;
            st.modem_summary = "Call active".into();
        }
    });
}

pub fn call_send_dtmf(cid: String, digit: char) {
    thread::spawn(move || {
        let arg = format!("--send-dtmf={}", digit);
        let _ = Command::new("mmcli")
            .args(["-m", "any", "-o", &cid, &arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

pub fn call_toggle_mic_mute() -> bool {
    let _ = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
        .status();
    run_out("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).contains("MUTED")
}

pub fn call_start_record(number: &str) -> Option<u32> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let dir = format!("{}/Recordings", home);
    let _ = fs::create_dir_all(&dir);
    let (y, mo, d, hh, mm) = local_ymd_hm();
    let ss = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs() % 60)
        .unwrap_or(0);
    let clean: String = number.chars().filter(|c| c.is_ascii_alphanumeric()).take(14).collect();
    let tag = if clean.is_empty() { "call".to_string() } else { format!("call_{}", clean) };
    let path = format!("{}/{}_{:04}{:02}{:02}_{:02}{:02}{:02}.wav", dir, tag, y, mo, d, hh, mm, ss);
    Command::new("pw-record")
        .args(["--rate", "44100", "--channels", "1", &path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
        .map(|c| c.id())
}

pub fn call_stop_record(pid: u32) {
    unsafe {
        libc::kill(pid as i32, libc::SIGINT);
    }
    thread::sleep(Duration::from_millis(80));
    unsafe {
        libc::kill(pid as i32, libc::SIGKILL);
    }
}

fn check_incoming_sms() {
    let list = run_out("mmcli", &["-m", "any", "--messaging-list-sms"]);
    let mut cur_ids = Vec::new();
    for line in list.lines() {
        if let Some(pos) = line.find("/SMS/") {
            let id: String = line[pos + 5..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !id.is_empty() {
                cur_ids.push(id);
            }
        }
    }
    let seen_path = "/tmp/cat-s22flip-seen-sms.ids";
    if !Path::new(seen_path).exists() {
        // Seed existing SMS IDs on first check so old inbox items never re-notify
        let _ = fs::write(seen_path, cur_ids.join("\n"));
        return;
    }
    let seen_raw = fs::read_to_string(seen_path).unwrap_or_default();
    let mut seen: std::collections::HashSet<String> = seen_raw
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut changed = false;
    for id in &cur_ids {
        if seen.contains(id) {
            continue;
        }
        seen.insert(id.clone());
        changed = true;
        let kv = run_out("mmcli", &["-m", "any", "-s", id, "-K"]);
        let mut number = String::new();
        let mut text = String::new();
        let mut is_deliver = false;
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
                    "sms.properties.pdu-type" => is_deliver = v.contains("deliver"),
                    _ => {}
                }
            }
        }
        if is_deliver {
            let cname = lookup_contact_name(&number);
            let who = if !cname.is_empty() {
                cname
            } else if !number.is_empty() {
                number
            } else {
                "Unknown".into()
            };
            let title = format!("SMS: {}", who);
            let body = if text.is_empty() { "(New message)".into() } else { text };
            let _ = Command::new("dunstify")
                .args(["-a", "Messages", "-u", "normal", &title, &body])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            haptic(220);
            ui_sound_if(true, 1);
        }
    }
    if changed {
        let mut all: Vec<String> = seen.into_iter().collect();
        all.sort();
        let _ = fs::write(seen_path, all.join("\n"));
    }
}

fn check_background_alarms(last_fired_min: &mut i32) {
    // 1. Real-time incoming SMS notifier -> sends dunstify to Notification Center
    check_incoming_sms();

    // 2. Check for incoming cellular calls so the phone rings, wakes screen & opens Call UI!
    if let Some(call) = poll_active_call() {
        if call.state == "ringing-in" {
            let who = if !call.contact_name.is_empty() {
                format!("{} ({})", call.contact_name, call.number)
            } else {
                call.number.clone()
            };
            if Path::new("/tmp/cat-s22flip-screen-off").exists() {
                launch_detached("/usr/local/bin/cat-s22flip-lid-open", &[]);
            }
            let _ = Command::new("dunstify")
                .args(["-u", "critical", "-a", "Phone", "Incoming Call", &who])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            haptic(450);
            ui_sound_if(true, 1);
            send_shell_ipc("phone");
            let _ = Command::new("swaymsg")
                .arg("workspace number 1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    // 3. Delegate scheduled alarm trigger to root RTC alarm engine (handles tones, vibration & closed lid)
    let _ = Command::new("sudo")
        .args(["-n", "/usr/local/bin/cat-s22flip-alarm", "check-due"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let (_, _, _, ch, cm) = local_ymd_hm();
    let cur_min = (ch as i32) * 60 + (cm as i32);
    if cur_min != *last_fired_min && std::path::Path::new("/tmp/cat-s22flip-alarm-ringing").exists() {
        *last_fired_min = cur_min;
    }
}

pub fn set_brightness(val: i32, max_val: i32) {
    // Enforce safe low floor (8) so screen can be dimmed comfortably without going pitch black
    let v = val.clamp(8, max_val.max(8));
    let s = format!("{}\n", v);
    let _ = fs::write(BL_PATH, &s);
    let _ = fs::write("/tmp/cat-s22flip-saved-bl", &s);
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".to_string());
    let cfg_dir = format!("{}/.config/cat-s22flip", home);
    let _ = fs::create_dir_all(&cfg_dir);
    let _ = fs::write(format!("{}/brightness", cfg_dir), &s);
}

pub fn set_volume(pct: i32) {
    let p = pct.clamp(0, 100);
    thread::spawn(move || {
        let _ = Command::new("wpctl")
            .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
            .status();
        let _ = Command::new("wpctl")
            .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{}%", p)])
            .status();
    });
}

pub fn set_audio_port(state: Arc<Mutex<SysState>>, port_label: &'static str) {
    if let Ok(mut st) = state.lock() {
        st.audio_port = port_label.to_string();
    }
    thread::spawn(move || {
        let port = match port_label {
            "Earpiece" => "[Out] Earpiece",
            "Headset" => "[Out] Headphones",
            _ => "[Out] Speaker",
        };
        let _ = Command::new("pactl")
            .args(["set-sink-port", "@DEFAULT_SINK@", port])
            .status();
    });
}

pub fn toggle_torch(state: Arc<Mutex<SysState>>) {
    let next = {
        let mut st = state.lock().unwrap();
        st.torch_on = !st.torch_on;
        st.torch_on
    };
    let _ = fs::write(TORCH_PATH, if next { "1\n" } else { "0\n" });
    haptic(45);
}

pub fn toggle_kbd_bl(state: Arc<Mutex<SysState>>) {
    let next = {
        let mut st = state.lock().unwrap();
        st.kbd_bl_on = !st.kbd_bl_on;
        st.kbd_bl_on
    };
    let _ = fs::write(KBD_BL_PATH, if next { "1\n" } else { "0\n" });
}

pub fn wifi_toggle(state: Arc<Mutex<SysState>>) {
    let target = {
        let mut st = state.lock().unwrap();
        st.wifi_enabled = !st.wifi_enabled;
        st.wifi_enabled
    };
    thread::spawn(move || {
        if target {
            let _ = Command::new("rfkill").args(["unblock", "wifi"]).status();
        }
        let _ = Command::new("nmcli")
            .args(["radio", "wifi", if target { "on" } else { "off" }])
            .status();
    });
}

pub fn wifi_scan(state: Arc<Mutex<SysState>>) {
    {
        let mut st = state.lock().unwrap();
        if st.wifi_scanning {
            return;
        }
        st.wifi_scanning = true;
        st.wifi_status = "Scanning networks...".into();
    }
    thread::spawn(move || {
        let _ = Command::new("nmcli")
            .args(["dev", "wifi", "rescan"])
            .status();
        let out = run_out(
            "nmcli",
            &["-t", "-f", "ACTIVE,SIGNAL,SECURITY,SSID", "dev", "wifi", "list"],
        );
        let mut nets: Vec<WifiNet> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.splitn(4, ':').collect();
            if parts.len() == 4 {
                let ssid = parts[3].trim();
                if ssid.is_empty() || !seen.insert(ssid.to_string()) {
                    continue;
                }
                nets.push(WifiNet {
                    ssid: ssid.to_string(),
                    signal: parts[1].parse().unwrap_or(0),
                    secure: !parts[2].is_empty() && parts[2] != "--",
                    active: parts[0] == "yes",
                });
            }
        }
        nets.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
        if let Ok(mut st) = state.lock() {
            st.wifi_status = format!("{} networks found", nets.len());
            st.wifi_nets = nets;
            st.wifi_scanning = false;
        }
    });
}

pub fn wifi_connect(state: Arc<Mutex<SysState>>, ssid: String, pass: String) {
    {
        let mut st = state.lock().unwrap();
        st.wifi_status = format!("Connecting to {}...", ssid);
    }
    thread::spawn(move || {
        let mut cmd = Command::new("nmcli");
        if pass.is_empty() {
            cmd.args(["dev", "wifi", "connect", &ssid]);
        } else {
            cmd.args(["dev", "wifi", "connect", &ssid, "password", &pass]);
        }
        let res = cmd.output();
        let msg = match res {
            Ok(o) if o.status.success() => format!("Connected to {}", ssid),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                format!("Failed: {}", err.lines().next().unwrap_or("auth error"))
            }
            Err(_) => "nmcli error".into(),
        };
        if let Ok(mut st) = state.lock() {
            st.wifi_status = msg;
        }
    });
}

pub fn bt_toggle(state: Arc<Mutex<SysState>>) {
    let target = {
        let mut st = state.lock().unwrap();
        st.bt_enabled = !st.bt_enabled;
        st.bt_enabled
    };
    thread::spawn(move || {
        if target {
            let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).status();
        }
        let _ = Command::new("bluetoothctl")
            .args(["power", if target { "on" } else { "off" }])
            .status();
    });
}

pub fn bt_refresh(state: Arc<Mutex<SysState>>) {
    {
        let mut st = state.lock().unwrap();
        st.bt_scanning = true;
        st.bt_status = "Listing devices...".into();
    }
    thread::spawn(move || {
        let out = run_out("bluetoothctl", &["devices"]);
        let conn = run_out("bluetoothctl", &["devices", "Connected"]);
        let mut devs = Vec::new();
        for line in out.lines() {
            let rest = line.strip_prefix("Device ").unwrap_or("");
            let mut it = rest.splitn(2, ' ');
            if let (Some(mac), Some(name)) = (it.next(), it.next()) {
                devs.push(BtDev {
                    mac: mac.to_string(),
                    name: name.to_string(),
                    connected: conn.contains(mac),
                });
            }
        }
        devs.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
        if let Ok(mut st) = state.lock() {
            st.bt_status = if devs.is_empty() {
                "No devices yet — press Scan".into()
            } else {
                format!("{} devices found", devs.len())
            };
            st.bt_devs = devs;
            st.bt_scanning = false;
        }
    });
}

pub fn bt_scan_start(state: Arc<Mutex<SysState>>) {
    {
        let mut st = state.lock().unwrap();
        if st.bt_scanning {
            return;
        }
        st.bt_scanning = true;
        st.bt_enabled = true;
        st.bt_status = "Powering BT & scanning 8s...".into();
    }
    thread::spawn(move || {
        let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).status();
        let _ = Command::new("bluetoothctl").args(["power", "on"]).status();
        let _ = Command::new("bluetoothctl").args(["discoverable", "on"]).status();
        let _ = Command::new("bluetoothctl")
            .args(["--timeout", "8", "scan", "on"])
            .status();
        bt_refresh(state);
    });
}

pub fn bt_connect(state: Arc<Mutex<SysState>>, mac: String, name: String) {
    {
        let mut st = state.lock().unwrap();
        st.bt_status = format!("Pairing & connecting {}...", name);
    }
    thread::spawn(move || {
        let _ = Command::new("bluetoothctl").args(["power", "on"]).status();
        let _ = Command::new("bluetoothctl").args(["pair", &mac]).output();
        let _ = Command::new("bluetoothctl").args(["trust", &mac]).status();
        let out = Command::new("bluetoothctl").args(["connect", &mac]).output();
        let ok = out.map(|o| o.status.success()).unwrap_or(false);
        if let Ok(mut st) = state.lock() {
            st.bt_status = if ok {
                format!("Connected: {}", name)
            } else {
                format!("Paired/retry: {}", name)
            };
        }
        bt_refresh(state);
    });
}

pub fn modem_dial(state: Arc<Mutex<SysState>>, number: String) {
    {
        let mut st = state.lock().unwrap();
        if number.is_empty() {
            st.modem_summary = "Checking incoming calls...".into();
        } else {
            st.modem_summary = format!("Dialing {}...", number);
        }
    }
    thread::spawn(move || {
        // If an incoming call is currently ringing, accept it immediately!
        let list = run_out("mmcli", &["-m", "any", "--voice-list-calls"]);
        for line in list.lines() {
            if line.contains("ringing-in") {
                if let Some(pos) = line.find("/Call/") {
                    let cid: String = line[pos + 6..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if !cid.is_empty() {
                        let ok = Command::new("mmcli")
                            .args(["-m", "any", "-o", &cid, "--accept"])
                            .status()
                            .map(|s| s.success())
                            .unwrap_or(false);
                        if let Ok(mut st) = state.lock() {
                            st.modem_summary = if ok {
                                "Call answered".into()
                            } else {
                                "Could not answer call".into()
                            };
                        }
                        return;
                    }
                }
            }
        }

        if number.is_empty() {
            if let Ok(mut st) = state.lock() {
                st.modem_summary = "Enter a number to dial".into();
            }
            return;
        }

        let arg = format!("number={}", number);
        let out = Command::new("mmcli")
            .args(["-m", "any", "--voice-create-call", &arg])
            .output();
        let msg = match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout);
                let cid = s
                    .find("/Call/")
                    .map(|p| {
                        s[p + 6..]
                            .chars()
                            .take_while(|c| c.is_ascii_digit())
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                if !cid.is_empty() {
                    let start_out = Command::new("mmcli")
                        .args(["-m", "any", "-o", &cid, "--start"])
                        .output();
                    match start_out {
                        Ok(so) if so.status.success() => format!("Calling {}...", number),
                        Ok(so) => {
                            let err = String::from_utf8_lossy(&so.stderr);
                            let first = err.lines().next().unwrap_or("Start call failed");
                            format!("Call failed: {}", first)
                        }
                        Err(_) => format!("Calling {}...", number),
                    }
                } else {
                    format!("Calling {}...", number)
                }
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                let first = err.lines().next().unwrap_or("No SIM / modem busy");
                format!("Call failed: {}", first)
            }
            Err(_) => "mmcli unavailable".into(),
        };
        let cur = poll_active_call();
        if let Ok(mut st) = state.lock() {
            st.modem_summary = msg;
            st.active_call = cur;
        }
    });
}

pub fn modem_hangup(state: Arc<Mutex<SysState>>) {
    voice_audio_sync(false, false);
    thread::spawn(move || {
        let _ = Command::new("mmcli")
            .args(["-m", "any", "--voice-hangup-all"])
            .status();
        // Clean up terminated call objects so ModemManager call list stays tidy
        let list = run_out("mmcli", &["-m", "any", "--voice-list-calls"]);
        for line in list.lines() {
            if line.to_ascii_lowercase().contains("terminated") {
                if let Some(pos) = line.find("/Call/") {
                    let cid: String = line[pos + 6..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if !cid.is_empty() {
                        let _ = Command::new("mmcli")
                            .args(["-m", "any", &format!("--voice-delete-call={}", cid)])
                            .status();
                    }
                }
            }
        }
        if let Ok(mut st) = state.lock() {
            st.modem_summary = "Call ended".into();
            st.active_call = None;
        }
    });
}

pub fn power_action(action: &'static str) {
    thread::spawn(move || {
        let _ = Command::new("loginctl").arg(action).status();
        if action == "suspend" {
            // Ensure DSI-1 double-commit wake + touch re-enable after S3 resume
            let _ = Command::new("/usr/local/bin/cat-s22flip-lid-open").status();
        }
    });
}

pub fn launch_detached(program: &str, args: &[&str]) {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg("\"$@\" </dev/null >/dev/null 2>&1 &")
        .arg("--")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut ch) = cmd.spawn() {
        let _ = ch.wait();
    }
}

pub fn launch_photos() {
    crate::sway::sway_launch_or_focus(
        "cat-s22flip-gallery",
        "/usr/local/bin/cat-s22flip-shell",
        &["--gallery"],
    );
}

pub fn read_pid(pid_path: &str) -> Option<u32> {
    fs::read_to_string(pid_path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&p| p > 1)
}

pub fn write_pid(pid_path: &str) {
    let _ = fs::write(pid_path, format!("{}\n", std::process::id()));
}

/// Replace any prior instance holding `pid_path` so window stack stays clean.
pub fn claim_single_instance(pid_path: &str) {
    let my_pid = std::process::id();
    if let Some(old_pid) = read_pid(pid_path) {
        if old_pid != my_pid {
            kill_pid(old_pid);
        }
    }
    write_pid(pid_path);
}

pub fn send_shell_ipc(cmd: &str) {
    let _ = fs::write("/tmp/cat-s22flip-shell.ipc", format!("{}\n", cmd));
}

pub fn take_shell_ipc() -> Option<String> {
    let Ok(s) = fs::read_to_string("/tmp/cat-s22flip-shell.ipc") else {
        return None;
    };
    let _ = fs::remove_file("/tmp/cat-s22flip-shell.ipc");
    let t = s.trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

pub fn send_app_ipc(app: &str, cmd: &str) {
    let _ = fs::write(format!("/tmp/cat-s22flip-{}.ipc", app), cmd);
}

pub fn take_app_ipc(app: &str) -> Option<String> {
    let p = format!("/tmp/cat-s22flip-{}.ipc", app);
    let Ok(s) = fs::read_to_string(&p) else {
        return None;
    };
    let _ = fs::remove_file(&p);
    let t = s.trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

pub fn set_perf_mode(performance: bool) {
    let arg = if performance { "performance" } else { "balanced" };
    thread::spawn(move || {
        let _ = Command::new("sudo")
            .args(["-n", "/usr/local/bin/cat-s22flip-perf", arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

pub fn list_bt_paired() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let raw = run_out("bluetoothctl", &["devices", "Paired"]);
    for line in raw.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Device ") {
            if let Some((mac, name)) = rest.split_once(' ') {
                out.push((mac.trim().to_string(), name.trim().to_string()));
            }
        }
    }
    if out.is_empty() {
        // Fallback: list known devices
        let raw2 = run_out("bluetoothctl", &["devices"]);
        for line in raw2.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("Device ") {
                if let Some((mac, name)) = rest.split_once(' ') {
                    out.push((mac.trim().to_string(), name.trim().to_string()));
                }
            }
        }
    }
    out
}

pub fn bt_share_file(mac: &str, path: &str) {
    launch_detached("/usr/local/bin/cat-s22flip-bt-share", &[mac, path]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApkKind {
    Alpine,
    Android,
    Unknown,
}

/// Inspect magic bytes of a `.apk` file to distinguish Alpine Linux packages
/// (gzip 0x1f 0x8b or apk v3 ADB "ADB") from Android APK ZIP archives ("PK\x03\x04").
pub fn inspect_apk_file(path: &std::path::Path) -> ApkKind {
    let Ok(mut f) = fs::File::open(path) else {
        return ApkKind::Unknown;
    };
    use std::io::Read;
    let mut hdr = [0u8; 4];
    let n = f.read(&mut hdr).unwrap_or(0);
    if n >= 2 && hdr[0] == 0x1f && hdr[1] == 0x8b {
        ApkKind::Alpine
    } else if n >= 3 && &hdr[..3] == b"ADB" {
        ApkKind::Alpine
    } else if n >= 4 && hdr[0] == b'P' && hdr[1] == b'K' && hdr[2] == 3 && hdr[3] == 4 {
        ApkKind::Android
    } else {
        ApkKind::Unknown
    }
}

fn summarize_apk_error(stdout: &[u8], stderr: &[u8]) -> String {
    let se = String::from_utf8_lossy(stderr);
    let so = String::from_utf8_lossy(stdout);
    for text in [&se, &so] {
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with("ERROR:") || l.contains("no such package") || l.contains("permission") || l.contains("password") {
                return l.trim_start_matches("ERROR:").trim().to_string();
            }
        }
    }
    for text in [&se, &so] {
        if let Some(l) = text.lines().map(|x| x.trim()).find(|x| !x.is_empty()) {
            return l.to_string();
        }
    }
    "apk command failed".to_string()
}

pub fn apk_manage_pkg(pkg: &str, remove: bool) -> Result<String, String> {
    let sub = if remove { "del" } else { "add" };
    let res = Command::new("sudo")
        .args(["-n", "/sbin/apk", sub, pkg])
        .stdin(Stdio::null())
        .output();
    match res {
        Ok(o) if o.status.success() => Ok(if remove {
            format!("Removed {}", pkg)
        } else {
            format!("Installed {}", pkg)
        }),
        Ok(o) => Err(summarize_apk_error(&o.stdout, &o.stderr)),
        Err(e) => Err(format!("sudo/apk error: {}", e)),
    }
}

pub fn apk_update_index() -> Result<String, String> {
    let res = Command::new("sudo")
        .args(["-n", "/sbin/apk", "update"])
        .stdin(Stdio::null())
        .output();
    match res {
        Ok(o) if o.status.success() => Ok("apk repository index updated".into()),
        Ok(o) => Err(summarize_apk_error(&o.stdout, &o.stderr)),
        Err(e) => Err(format!("sudo/apk error: {}", e)),
    }
}

pub fn install_local_apk(path: &std::path::Path) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("package.apk");
    if inspect_apk_file(path) == ApkKind::Android {
        return Err("Android .apk (ZIP) needs Waydroid, not Alpine apk".into());
    }
    let ps = path.to_string_lossy().to_string();
    let res = Command::new("sudo")
        .args(["-n", "/sbin/apk", "add", "--allow-untrusted", &ps])
        .stdin(Stdio::null())
        .output();
    match res {
        Ok(o) if o.status.success() => Ok(format!("Installed {}", name)),
        Ok(o) => Err(summarize_apk_error(&o.stdout, &o.stderr)),
        Err(e) => Err(format!("sudo/apk error: {}", e)),
    }
}

/// Immediately dismiss the on-screen virtual keyboard (`wvkbd-mobintl`) if open.
/// Returns `true` if a running virtual keyboard was closed.
pub fn hide_osk() -> bool {
    Command::new("pkill")
        .args(["-x", "wvkbd-mobintl"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn toggle_osk() {
    thread::spawn(|| {
        if hide_osk() {
            return;
        }
        let prefs = crate::theme::Prefs::load();
        let th = prefs.theme_colors();
        let osk_h = match prefs.ui_scale {
            0 => "195",
            2 => "248",
            3 => "275",
            4 => "300",
            _ => "220",
        };
        let hx = |c: crate::gfx::Rgba| format!("{:02x}{:02x}{:02x}", c.0, c.1, c.2);
        let bg = hx(th.bar_bg);
        let fg = hx(th.surface_hi);
        let fg_sp = hx(th.surface);
        let press = hx(th.accent);
        let text = hx(th.text);
        let text_sp = hx(th.accent);
        launch_detached(
            "wvkbd-mobintl",
            &[
                "--wayland-layer",
                "top",
                "-R",
                "0",
                "-L",
                osk_h,
                "--bg",
                &bg,
                "--fg",
                &fg,
                "--fg-sp",
                &fg_sp,
                "--press",
                &press,
                "--press-sp",
                &press,
                "--text",
                &text,
                "--text-sp",
                &text_sp,
            ],
        );
    });
}

pub fn haptic(ms: u32) {
    let s = ms.to_string();
    launch_detached("tremor", &[&s, "0", "1"]);
}

pub fn haptic_if(enabled: bool, ms: u32) {
    if enabled {
        haptic(ms);
    }
}

fn ensure_ui_wav(path: &str, f0: f32, f1: f32, ms: u32, amp: f32) {
    if std::path::Path::new(path).is_file() {
        return;
    }
    let sr: u32 = 22050;
    let n = ((sr * ms) / 1000).max(120) as usize;
    let data_bytes = (n * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sr.to_le_bytes());
    wav.extend_from_slice(&(sr * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let freq = f0 + (f1 - f0) * t;
        phase += 2.0 * std::f32::consts::PI * freq / (sr as f32);
        let env = (1.0 - t) * (1.0 - (-t * 28.0).exp());
        let s = (phase.sin() * env * amp * 32767.0).clamp(-32767.0, 32767.0) as i16;
        wav.extend_from_slice(&s.to_le_bytes());
    }
    let _ = fs::write(path, wav);
}

/// Optional subtle UI sound effects (0=nav tick, 1=confirm chirp, 2=back tone).
pub fn ui_sound_if(enabled: bool, kind: u8) {
    if !enabled {
        return;
    }
    let (path, f0, f1, ms, amp) = match kind {
        1 => ("/tmp/cat-sfx-ok.wav", 980.0, 1480.0, 34, 0.24),
        2 => ("/tmp/cat-sfx-back.wav", 740.0, 480.0, 28, 0.20),
        _ => ("/tmp/cat-sfx-tick.wav", 1100.0, 860.0, 18, 0.16),
    };
    ensure_ui_wav(path, f0, f1, ms, amp);
    launch_detached("pw-play", &[path]);
}

pub fn usb_share_active() -> bool {
    if let Some(pid) = read_pid("/tmp/cat-s22flip-usb-share.pid") {
        if let Ok(cmd) = fs::read_to_string(format!("/proc/{}/cmdline", pid)) {
            return cmd.contains("cat-s22flip-usb-share");
        }
    }
    false
}

pub fn toggle_usb_share() -> bool {
    if let Some(pid) = read_pid("/tmp/cat-s22flip-usb-share.pid") {
        if fs::read_to_string(format!("/proc/{}/cmdline", pid))
            .map(|c| c.contains("cat-s22flip-usb-share"))
            .unwrap_or(false)
        {
            kill_pid(pid);
            let _ = fs::remove_file("/tmp/cat-s22flip-usb-share.pid");
            return false;
        }
    }
    launch_detached("/usr/local/bin/cat-s22flip-usb-share", &[]);
    true
}

/// Request a specific multitap mode ("abc", "ABC", "123", or "dial") from cat-s22flip-multitap.
static LAST_INPUT_MODE_REQ: Mutex<Option<String>> = Mutex::new(None);

pub fn set_input_mode_req(mode: &str) {
    if let Ok(mut guard) = LAST_INPUT_MODE_REQ.lock() {
        if guard.as_deref() == Some(mode) {
            return;
        }
        *guard = Some(mode.to_string());
    }
    let _ = fs::write("/run/cat-s22flip-mode-req", format!("{}\n", mode));
}

/// Check if the main shell window tracked by /tmp/cat-s22flip-shell.pid is alive.
pub fn is_shell_window_alive() -> bool {
    let Ok(s) = fs::read_to_string("/tmp/cat-s22flip-shell.pid") else {
        return false;
    };
    let Ok(pid) = s.trim().parse::<u32>() else {
        return false;
    };
    if pid <= 1 {
        return false;
    }
    let Ok(cmd) = fs::read_to_string(format!("/proc/{}/cmdline", pid)) else {
        return false;
    };
    cmd.contains("cat-s22flip-shell") && !cmd.contains("--bar")
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct RunningApp {
    pub pid: u32,
    pub name: String,
    pub icon: &'static str,
    pub bin: &'static str,
    pub args: &'static [&'static str],
    pub rss_mb: u32,
}

pub fn list_running_apps() -> Vec<RunningApp> {
    let mut apps = Vec::new();
    let Ok(rd) = fs::read_dir("/proc") else {
        return apps;
    };
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(pid) = fname.to_string_lossy().parse::<u32>().ok() else {
            continue;
        };
        let Ok(raw_cmd) = fs::read(format!("/proc/{}/cmdline", pid)) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }
        let cmdline = String::from_utf8_lossy(&raw_cmd).replace('\0', " ");
        let comm = read_trim(&format!("/proc/{}/comm", pid));

        let matched: Option<(&str, &'static str, &'static str, &'static [&'static str])> =
            if cmdline.contains("cat-s22flip-shell --camera") {
                Some(("Camera", "camera", "/usr/local/bin/cat-s22flip-shell", &["--camera"]))
            } else if cmdline.contains("cat-s22flip-shell --gallery") {
                Some(("Gallery", "photos", "/usr/local/bin/cat-s22flip-shell", &["--gallery"]))
            } else if cmdline.contains("cat-s22flip-shell --files") {
                Some(("Files", "files", "/usr/local/bin/cat-s22flip-shell", &["--files"]))
            } else if cmdline.contains("cat-s22flip-shell --terminal") {
                Some(("Terminal", "terminal", "/usr/local/bin/cat-s22flip-shell", &["--terminal"]))
            } else if cmdline.contains("cat-s22flip-shell --calc") {
                Some(("Calculator", "calc", "/usr/local/bin/cat-s22flip-shell", &["--calc"]))
            } else if cmdline.contains("cat-s22flip-shell --apps") {
                Some(("Apps & Store", "apps", "/usr/local/bin/cat-s22flip-shell", &["--apps"]))
            } else if cmdline.contains("cat-s22flip-shell --notifs") {
                Some(("Notifications", "bell", "/usr/local/bin/cat-s22flip-shell", &["--notifs"]))
            } else if cmdline.contains("cat-s22flip-shell --games") {
                Some(("Arcade Games", "apps", "/usr/local/bin/cat-s22flip-shell", &["--games"]))
            } else if comm == "badwolf" {
                Some(("Browser (BadWolf)", "browser", "badwolf", &[]))
            } else if comm == "mpv" {
                Some(("Video (mpv)", "photos", "mpv", &[]))
            } else {
                None
            };

        if let Some((label, icon, bin, args)) = matched {
            let mut rss_kb = 0u32;
            if let Ok(status) = fs::read_to_string(format!("/proc/{}/status", pid)) {
                for line in status.lines() {
                    if let Some(rest) = line.strip_prefix("VmRSS:") {
                        rss_kb = rest
                            .split_whitespace()
                            .next()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        break;
                    }
                }
            }
            apps.push(RunningApp {
                pid,
                name: label.to_string(),
                icon,
                bin,
                args,
                rss_mb: (rss_kb + 512) / 1024,
            });
        }
    }
    apps.sort_by(|a, b| b.pid.cmp(&a.pid));
    apps
}

pub fn kill_pid(pid: u32) {
    if pid > 1 {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }
}

pub fn close_all_apps() {
    for app in list_running_apps() {
        kill_pid(app.pid);
    }
}

/// Apply manual/auto display rotation on DSI-1 + remap touchscreen coordinates.
pub fn apply_rotation(rot: u8) {
    let tf = match rot % 4 {
        1 => "90",
        2 => "180",
        3 => "270",
        _ => "normal",
    };
    thread::spawn(move || {
        let _ = Command::new("swaymsg")
            .arg(&format!("output DSI-1 transform {}", tf))
            .status();
        let _ = Command::new("swaymsg")
            .arg("input type:touch map_to_output DSI-1")
            .status();
    });
}

/// Apply classic feature-phone sound profile: 0=Ring, 1=Vibrate, 2=Silent.
pub fn apply_sound_profile(mode: u8) {
    thread::spawn(move || match mode % 3 {
        0 => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
                .status();
            let _ = Command::new("dunstctl").args(["set-paused", "false"]).status();
        }
        1 => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "1"])
                .status();
            let _ = Command::new("dunstctl").args(["set-paused", "false"]).status();
            haptic(55);
        }
        _ => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "1"])
                .status();
            let _ = Command::new("dunstctl").args(["set-paused", "true"]).status();
        }
    });
}

/// Curated global + Americas/Europe/Asia timezone list for the regional clock picker.
pub const TIMEZONES: &[&str] = &[
    "America/Mexico_City",
    "America/Monterrey",
    "America/Tijuana",
    "America/Cancun",
    "America/Bogota",
    "America/Lima",
    "America/Santiago",
    "America/Argentina/Buenos_Aires",
    "America/Sao_Paulo",
    "America/Caracas",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "America/Toronto",
    "Europe/Madrid",
    "Europe/London",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Rome",
    "Asia/Tokyo",
    "Asia/Seoul",
    "Asia/Shanghai",
    "Australia/Sydney",
    "UTC",
];

pub fn local_ymd_hm() -> (i32, u32, u32, u32, u32) {
    sync_process_tz();
    unsafe {
        let mut t: i64 = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (
            (tm.tm_year + 1900).clamp(2024, 2099),
            (tm.tm_mon + 1).clamp(1, 12) as u32,
            tm.tm_mday.clamp(1, 31) as u32,
            tm.tm_hour.clamp(0, 23) as u32,
            tm.tm_min.clamp(0, 59) as u32,
        )
    }
}

pub fn get_timezone() -> String {
    if let Ok(s) = fs::read_to_string("/etc/timezone") {
        let t = s.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    if let Ok(link) = fs::read_link("/etc/localtime") {
        let ls = link.to_string_lossy();
        if let Some(rest) = ls.strip_prefix("/usr/share/zoneinfo/") {
            if !rest.is_empty() {
                return rest.to_string();
            }
        }
    }
    "UTC".into()
}

pub fn get_ntp_auto() -> bool {
    Command::new("pgrep")
        .args(["-x", "chronyd"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_time_helper(args: &[&str]) -> Result<String, String> {
    let out = Command::new("sudo")
        .arg("-n")
        .arg("/usr/local/bin/cat-s22flip-time")
        .args(args)
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => {
            sync_process_tz();
            Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
        }
        Ok(o) => {
            let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
            Err(if e.is_empty() { "Time command failed".into() } else { e })
        }
        Err(e) => Err(format!("Helper error: {}", e)),
    }
}

pub fn set_timezone(tz: &str) -> Result<String, String> {
    run_time_helper(&["tz", tz])
}

pub fn set_ntp_auto(on: bool) -> Result<String, String> {
    run_time_helper(&["auto", if on { "on" } else { "off" }])
}

pub fn sync_ntp_now() -> Result<String, String> {
    run_time_helper(&["sync"])
}

pub fn detect_timezone_geoip() -> Result<String, String> {
    run_time_helper(&["geoip"])
}

pub fn set_manual_datetime(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> Result<String, String> {
    let dt = format!("{:04}-{:02}-{:02} {:02}:{:02}:00", y, mo, d, h, mi);
    run_time_helper(&["set", &dt])
}

/// Detect the real mounted external microSD mountpoint from `/proc/mounts` (never empty `/media/cdrom`).
/// Supports both single-partition (`/media/sdcard`) and multi-partition (`/media/sdcard/<LABEL>`).
pub fn find_mounted_sd_dir() -> Option<std::path::PathBuf> {
    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        let mut any_under_base = false;
        let mut fallback: Option<std::path::PathBuf> = None;
        for line in mounts.lines() {
            let mut parts = line.split_whitespace();
            let dev = parts.next().unwrap_or("");
            let mp = parts.next().unwrap_or("");
            if !dev.starts_with("/dev/mmcblk") || mp.is_empty() {
                continue;
            }
            let decoded = mp.replace("\\040", " ");
            if decoded == "/media/sdcard" || decoded.starts_with("/media/sdcard/") {
                any_under_base = true;
            } else if decoded.starts_with("/media/sdcard-") && fallback.is_none() {
                let p = std::path::PathBuf::from(&decoded);
                if p.is_dir() {
                    fallback = Some(p);
                }
            }
        }
        if any_under_base && Path::new("/media/sdcard").is_dir() {
            return Some(std::path::PathBuf::from("/media/sdcard"));
        }
        if fallback.is_some() {
            return fallback;
        }
    }
    None
}

/// Ask the root udev/SD mount helper to scan & mount any seated microSD card if not yet mounted.
pub fn scan_mount_sd() {
    let _ = Command::new("sudo")
        .args(["-n", "/usr/local/bin/cat-s22flip-sd-mount", "scan"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

// =========================================================================
// Cellular & SIM Network Management (via cat-s22flip-cellular root helper)
// =========================================================================

#[derive(Clone, Debug)]
pub struct CellStatus {
    pub mode: String,
    pub imei: String,
    pub sim: String,
    pub reg: String,
    pub tech: String,
    pub oper: String,
    pub dbm: i32,
    pub pct: i32,
    pub data: String,
    pub apn: String,
    pub pref: String,
    pub mm: String,
}

impl Default for CellStatus {
    fn default() -> Self {
        Self {
            mode: "unknown".into(),
            imei: "--".into(),
            sim: "checking".into(),
            reg: "unknown".into(),
            tech: "None".into(),
            oper: "No Signal".into(),
            dbm: 0,
            pct: 0,
            data: "off".into(),
            apn: "internet.itelcel.com".into(),
            pref: "auto".into(),
            mm: "no-modem".into(),
        }
    }
}

pub fn run_cellular_helper(args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("sudo");
    cmd.arg("-n").arg("/usr/local/bin/cat-s22flip-cellular").args(args);
    match cmd.output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            if o.status.success() {
                Ok(if out.is_empty() { "OK".into() } else { out })
            } else {
                Err(if err.is_empty() { out } else { err })
            }
        }
        Err(e) => Err(format!("cellular helper error: {}", e)),
    }
}

pub fn get_cellular_status() -> CellStatus {
    let mut cs = CellStatus::default();
    let Ok(raw) = run_cellular_helper(&["status"]) else {
        return cs;
    };
    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "mode" => cs.mode = v.into(),
            "imei" => cs.imei = v.into(),
            "sim" => cs.sim = v.into(),
            "reg" => cs.reg = v.into(),
            "tech" => cs.tech = v.into(),
            "oper" => cs.oper = v.into(),
            "dbm" => cs.dbm = v.parse().unwrap_or(0),
            "pct" => cs.pct = v.parse().unwrap_or(0),
            "data" => cs.data = v.into(),
            "apn" => cs.apn = v.into(),
            "pref" => cs.pref = v.into(),
            "mm" => cs.mm = v.into(),
            _ => {}
        }
    }
    cs
}

// =========================================================================
// Hardware STK8BA58 I2C Accelerometer Auto-Rotation (IIO sysfs)
// =========================================================================

fn find_accel_iio_dir() -> Option<std::path::PathBuf> {
    let rd = fs::read_dir("/sys/bus/iio/devices").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if let Ok(name) = fs::read_to_string(p.join("name")) {
            let low = name.trim().to_ascii_lowercase();
            if low.contains("stk8") || low.contains("accel") {
                if p.join("in_accel_x_raw").exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn read_accel_xyz() -> Option<(i32, i32, i32)> {
    let dir = find_accel_iio_dir()?;
    let rx = fs::read_to_string(dir.join("in_accel_x_raw")).ok()?.trim().parse::<i32>().ok()?;
    let ry = fs::read_to_string(dir.join("in_accel_y_raw")).ok()?.trim().parse::<i32>().ok()?;
    let rz = fs::read_to_string(dir.join("in_accel_z_raw")).ok()?.trim().parse::<i32>().ok()?;
    Some((rx, ry, rz))
}

/// Compute target rotation (0=0°, 1=90°, 2=180°, 3=270°) from STK8BA58 raw gravity vector.
/// Returns None when lying flat or in deadzone (prevents jitter).
fn accel_to_rotation(x: i32, y: i32, z: i32) -> Option<u8> {
    let ax = x.abs();
    let ay = y.abs();
    let az = z.abs();
    // Ignore when phone lies mostly flat on a table
    if az > 185 && ax < 145 && ay < 145 {
        return None;
    }
    // Require strong tilt (~0.62g on ~240 LSB/g scale) and clear axis dominance.
    // Verified on Cat S22 Flip STK8BA58: vertical y<0 -> 0°, y>0 -> 180°; landscape x>0 -> 270°, x<0 -> 90°.
    if ay >= 150 && ay * 2 >= ax * 3 {
        if y < 0 { Some(0) } else { Some(2) }
    } else if ax >= 150 && ax * 2 >= ay * 3 {
        if x > 0 { Some(3) } else { Some(1) }
    } else {
        None
    }
}

/// Start background hardware auto-rotation daemon powered by STK8BA58 IIO accelerometer.
/// Only rotates when `prefs.auto_rotate == true` and the screen is awake.
pub fn spawn_auto_rotate_watcher() {
    thread::spawn(|| {
        let Some(iio_dir) = find_accel_iio_dir() else {
            return;
        };
        let px = iio_dir.join("in_accel_x_raw");
        let py = iio_dir.join("in_accel_y_raw");
        let pz = iio_dir.join("in_accel_z_raw");
        let mut current_rot: u8 = crate::theme::Prefs::load().rotation;
        let mut pending_rot: Option<u8> = None;
        let mut pending_hits: u8 = 0;

        loop {
            thread::sleep(Duration::from_millis(550));
            // Do nothing while screen is off/blanked (zero battery/bus wake)
            if Path::new("/tmp/cat-s22flip-screen-off").exists() {
                pending_rot = None;
                pending_hits = 0;
                continue;
            }
            let prefs = crate::theme::Prefs::load();
            if !prefs.auto_rotate {
                current_rot = prefs.rotation;
                pending_rot = None;
                pending_hits = 0;
                continue;
            }
            let rx = fs::read_to_string(&px).ok().and_then(|s| s.trim().parse::<i32>().ok());
            let ry = fs::read_to_string(&py).ok().and_then(|s| s.trim().parse::<i32>().ok());
            let rz = fs::read_to_string(&pz).ok().and_then(|s| s.trim().parse::<i32>().ok());
            let (Some(x), Some(y), Some(z)) = (rx, ry, rz) else {
                continue;
            };
            if let Some(target) = accel_to_rotation(x, y, z) {
                if target == current_rot {
                    pending_rot = None;
                    pending_hits = 0;
                } else if pending_rot == Some(target) {
                    pending_hits = pending_hits.saturating_add(1);
                    if pending_hits >= 2 {
                        current_rot = target;
                        pending_rot = None;
                        pending_hits = 0;
                        let mut p = crate::theme::Prefs::load();
                        if p.auto_rotate && p.rotation != target {
                            p.rotation = target;
                            p.save();
                            apply_rotation(target);
                        }
                    }
                } else {
                    pending_rot = Some(target);
                    pending_hits = 1;
                }
            }
        }
    });
}

#[derive(Clone, Debug)]
pub struct CallLogEntry {
    pub timestamp: String,
    pub direction: String, // "out" | "in" | "missed"
    pub number: String,
    pub name: String,
    pub duration_secs: u64,
}

fn call_history_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    format!("{}/.config/cat-s22flip/call_history.tsv", home)
}

pub fn load_call_history() -> Vec<CallLogEntry> {
    let Ok(raw) = fs::read_to_string(call_history_path()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let timestamp = parts[0].trim().to_string();
        let direction = parts[1].trim().to_string();
        let number = parts[2].trim().to_string();
        let name = if parts.len() >= 5 {
            parts[3].trim().to_string()
        } else {
            String::new()
        };
        let dur_idx = if parts.len() >= 5 { 4 } else { 3 };
        let duration_secs = parts[dur_idx].trim().parse::<u64>().unwrap_or(0);
        if number.is_empty() {
            continue;
        }
        out.push(CallLogEntry {
            timestamp,
            direction,
            number,
            name,
            duration_secs,
        });
    }
    out
}

fn save_call_history(entries: &[CallLogEntry]) {
    let path = call_history_path();
    if let Some(dir) = Path::new(&path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut buf = String::new();
    for e in entries.iter().take(80) {
        buf.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            e.timestamp.replace('\t', " "),
            e.direction.replace('\t', " "),
            e.number.replace('\t', " "),
            e.name.replace('\t', " "),
            e.duration_secs
        ));
    }
    let _ = fs::write(path, buf);
}

pub fn append_call_history(direction: &str, number: &str, duration_secs: u64) {
    let num = number.trim();
    if num.is_empty() {
        return;
    }
    let ts = run_out("date", &["+%m/%d %H:%M"]).trim().to_string();
    let ts = if ts.is_empty() { "Recent".into() } else { ts };
    let name = lookup_contact_name(num);
    let mut entries = load_call_history();
    entries.insert(
        0,
        CallLogEntry {
            timestamp: ts,
            direction: direction.to_string(),
            number: num.to_string(),
            name,
            duration_secs,
        },
    );
    entries.truncate(80);
    save_call_history(&entries);
}

pub fn delete_call_history_entry(idx: usize) {
    let mut entries = load_call_history();
    if idx < entries.len() {
        entries.remove(idx);
        save_call_history(&entries);
    }
}

pub fn clear_call_history() {
    save_call_history(&[]);
}

/// Read live proximity & ambient light from IIO ALS/PS sensor (e.g. STK3310/STK3335 @ 0x48).
/// Returns Some((prox_raw, light_raw)) when an ALS/PS IIO device is present.
pub fn read_prox_and_light() -> Option<(i32, i32)> {
    let entries = fs::read_dir("/sys/bus/iio/devices").ok()?;
    for e in entries.flatten() {
        let p = e.path();
        let prox_p = p.join("in_proximity_raw");
        let light_p = p.join("in_illuminance_raw");
        if prox_p.exists() || light_p.exists() {
            let prox = fs::read_to_string(&prox_p)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(-1);
            let light = fs::read_to_string(&light_p)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(-1);
            return Some((prox, light));
        }
    }
    None
}

/// Blank or restore the main LCD backlight during an active ear-to-face call
/// so cheek/ear contact never triggers accidental touches.
pub fn set_call_ear_blank(blank: bool) {
    let bl_path = "/sys/class/backlight/backlight/brightness";
    let saved_path = "/tmp/cat-s22flip-call-ear-bl";
    if blank {
        if let Ok(cur) = fs::read_to_string(bl_path) {
            let trimmed = cur.trim();
            if trimmed.parse::<u32>().unwrap_or(0) > 0 {
                let _ = fs::write(saved_path, format!("{}\n", trimmed));
            }
        }
        let _ = fs::write(bl_path, "0\n");
    } else {
        let restore = fs::read_to_string(saved_path)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&v| v >= 8)
            .unwrap_or(140);
        let _ = fs::write(bl_path, format!("{}\n", restore));
        let _ = fs::remove_file(saved_path);
    }
}
