//! Native Rust Maps & Hardware GPS App for Cat S22 Flip (`--maps`, WS 18)
//! Uses OpenStreetMap slippy tiles (with persistent offline disk cache) +
//! live Qualcomm hardware GNSS via ModemManager (`mmcli -m any --location-get`).

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{
    claim_single_instance, haptic_if, hide_osk, set_input_mode_req, take_app_ipc, toggle_osk,
    ui_sound_if,
};
use crate::theme::Prefs;
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Default)]
struct GpsState {
    has_fix: bool,
    lat: f64,
    lon: f64,
    alt_m: f64,
    speed_kmh: f64,
    sats: u32,
    nmea_seen: bool,
    utc_time: String,
    cell_info: String,
    status: String,
    xtra_msg: String,
}

#[derive(Clone)]
struct TileData {
    rgb: Vec<u8>,
}

struct TileManager {
    cache_dir: PathBuf,
    mem: HashMap<(u8, i32, i32), TileData>,
    in_flight: HashSet<(u8, i32, i32)>,
    failed: HashSet<(u8, i32, i32)>,
    ready_rx: std::sync::mpsc::Receiver<((u8, i32, i32), Option<Vec<u8>>)>,
    ready_tx: std::sync::mpsc::Sender<((u8, i32, i32), Option<Vec<u8>>)>,
}

impl TileManager {
    fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        let cache_dir = PathBuf::from(format!("{}/.cache/cat-s22flip/maptiles", home));
        let _ = fs::create_dir_all(&cache_dir);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        Self {
            cache_dir,
            mem: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            ready_rx,
            ready_tx,
        }
    }

    fn poll_ready(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, opt)) = self.ready_rx.try_recv() {
            self.in_flight.remove(&key);
            if let Some(rgb) = opt {
                if self.mem.len() > 64 {
                    self.mem.clear();
                }
                self.mem.insert(key, TileData { rgb });
                changed = true;
            } else {
                self.failed.insert(key);
            }
        }
        changed
    }

    fn clear_failed(&mut self) {
        self.failed.clear();
    }

    fn get_or_fetch(&mut self, z: u8, x: i32, y: i32) -> Option<&[u8]> {
        let n = 1i32 << z;
        if y < 0 || y >= n {
            return None;
        }
        let wx = x.rem_euclid(n);
        let key = (z, wx, y);
        if self.mem.contains_key(&key) {
            return self.mem.get(&key).map(|t| t.rgb.as_slice());
        }
        let disk_path = self.cache_dir.join(format!("{}/{}/{}.png", z, wx, y));
        if disk_path.exists() {
            if let Ok(bytes) = fs::read(&disk_path) {
                // Purge legacy CartoDB 2049-byte "API KEY REQUIRED" placeholder tiles automatically
                if bytes.len() == 2049 {
                    let _ = fs::remove_file(&disk_path);
                } else if let Some(rgb) = decode_png_rgb24(&bytes) {
                    if self.mem.len() > 64 {
                        self.mem.clear();
                    }
                    self.mem.insert(key, TileData { rgb });
                    return self.mem.get(&key).map(|t| t.rgb.as_slice());
                }
            }
        }
        if !self.in_flight.contains(&key) && !self.failed.contains(&key) && self.in_flight.len() < 8 {
            self.in_flight.insert(key);
            let tx = self.ready_tx.clone();
            let dir = self.cache_dir.join(format!("{}/{}", z, wx));
            thread::spawn(move || {
                let _ = fs::create_dir_all(&dir);
                // Free keyless OSM PNG tile servers (never CartoDB which requires API key)
                let urls = [
                    format!("https://tile.openstreetmap.org/{}/{}/{}.png", z, wx, y),
                    format!("https://a.tile.openstreetmap.fr/hot/{}/{}/{}.png", z, wx, y),
                    format!("https://tile.openstreetmap.de/{}/{}/{}.png", z, wx, y),
                ];
                let mut decoded = None;
                for url in urls {
                    // Prefer IPv4 (-4) first so cellular IPv6 captive portals never hijack Wi-Fi
                    let out = Command::new("curl")
                        .args([
                            "-4",
                            "-fsSL",
                            "-m",
                            "7",
                            "-A",
                            "CatS22FlipMaps/1.1 (+https://github.com/crisazas/cat-s22flip-linux)",
                            &url,
                        ])
                        .stdin(Stdio::null())
                        .output()
                        .ok()
                        .filter(|o| o.status.success() && o.stdout.len() > 250)
                        .or_else(|| {
                            Command::new("curl")
                                .args([
                                    "-fsSL",
                                    "-m",
                                    "7",
                                    "-A",
                                    "CatS22FlipMaps/1.1 (+https://github.com/crisazas/cat-s22flip-linux)",
                                    &url,
                                ])
                                .stdin(Stdio::null())
                                .output()
                                .ok()
                        });
                    if let Some(o) = out {
                        if o.status.success() && o.stdout.len() > 250 && o.stdout.len() != 2049 {
                            if let Some(rgb) = decode_png_rgb24(&o.stdout) {
                                let _ = fs::write(&disk_path, &o.stdout);
                                decoded = Some(rgb);
                                break;
                            }
                        }
                    }
                }
                let _ = tx.send((key, decoded));
            });
        }
        None
    }
}

fn decode_png_rgb24(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.width != 256 || info.height != 256 {
        return None;
    }
    let data = &buf[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgb => Some(data.to_vec()),
        png::ColorType::Rgba => {
            let mut rgb = Vec::with_capacity(256 * 256 * 3);
            for px in data.chunks_exact(4) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            Some(rgb)
        }
        png::ColorType::Grayscale => {
            let mut rgb = Vec::with_capacity(256 * 256 * 3);
            for &g in data {
                rgb.push(g);
                rgb.push(g);
                rgb.push(g);
            }
            Some(rgb)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut rgb = Vec::with_capacity(256 * 256 * 3);
            for px in data.chunks_exact(2) {
                rgb.push(px[0]);
                rgb.push(px[0]);
                rgb.push(px[0]);
            }
            Some(rgb)
        }
        _ => None,
    }
}

fn lat_lon_to_tile_f(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lat_rad = lat.clamp(-85.05, 85.05) * PI / 180.0;
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / PI) * 0.5 * n;
    (x, y)
}

fn tile_f_to_lat_lon(tx: f64, ty: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lon = tx / n * 360.0 - 180.0;
    let lat_rad = (PI * (1.0 - 2.0 * ty / n)).sinh().atan();
    let lat = lat_rad * 180.0 / PI;
    (lat.clamp(-85.0, 85.0), ((lon + 540.0) % 360.0) - 180.0)
}

fn nmea_coord(raw: &str, hemi: &str) -> Option<f64> {
    if raw.is_empty() {
        return None;
    }
    let dot = raw.find('.')?;
    if dot < 3 {
        return None;
    }
    let deg: f64 = raw[..dot - 2].parse().ok()?;
    let min: f64 = raw[dot - 2..].parse().ok()?;
    let mut val = deg + min / 60.0;
    if hemi == "S" || hemi == "W" {
        val = -val;
    }
    Some(val)
}

fn parse_mmcli_location(raw: &str, prev: &GpsState) -> GpsState {
    let mut g = prev.clone();
    let mut mcc = String::new();
    let mut mnc = String::new();
    let mut cid = String::new();

    for line in raw.lines() {
        let l = line.trim();
        if let Some((_, v)) = l.split_once("operator mcc:") {
            mcc = v.trim().to_string();
        } else if let Some((_, v)) = l.split_once("operator mnc:") {
            mnc = v.trim().to_string();
        } else if let Some((_, v)) = l.split_once("cell id:") {
            cid = v.trim().to_string();
        } else if let Some((_, v)) = l.split_once("latitude:") {
            if let Ok(lat) = v.trim().parse::<f64>() {
                if lat.abs() > 0.0001 {
                    g.lat = lat;
                    g.has_fix = true;
                }
            }
        } else if let Some((_, v)) = l.split_once("longitude:") {
            if let Ok(lon) = v.trim().parse::<f64>() {
                if lon.abs() > 0.0001 {
                    g.lon = lon;
                    g.has_fix = true;
                }
            }
        } else if let Some((_, v)) = l.split_once("altitude:") {
            if let Ok(alt) = v.trim().parse::<f64>() {
                g.alt_m = alt;
            }
        }

        // Parse NMEA sentences ($GPGGA, $GPRMC, $GPGSV)
        if let Some(pos) = l.find('$') {
            let nmea = l[pos..].split('*').next().unwrap_or("");
            let f: Vec<&str> = nmea.split(',').collect();
            if f.len() >= 10 && (f[0].ends_with("GGA")) {
                g.nmea_seen = true;
                if f[1].len() >= 6 {
                    g.utc_time = format!("{}:{}:{} UTC", &f[1][0..2], &f[1][2..4], &f[1][4..6]);
                }
                let qual = f[6].parse::<u32>().unwrap_or(0);
                let sats = f[7].parse::<u32>().unwrap_or(0);
                g.sats = sats;
                if qual > 0 {
                    if let (Some(la), Some(lo)) = (nmea_coord(f[2], f[3]), nmea_coord(f[4], f[5])) {
                        g.lat = la;
                        g.lon = lo;
                        g.has_fix = true;
                    }
                    if let Ok(alt) = f[9].parse::<f64>() {
                        g.alt_m = alt;
                    }
                }
            } else if f.len() >= 8 && f[0].ends_with("RMC") {
                g.nmea_seen = true;
                if f[2] == "A" {
                    if let (Some(la), Some(lo)) = (nmea_coord(f[3], f[4]), nmea_coord(f[5], f[6])) {
                        g.lat = la;
                        g.lon = lo;
                        g.has_fix = true;
                    }
                    if let Ok(knots) = f[7].parse::<f64>() {
                        g.speed_kmh = knots * 1.852;
                    }
                }
            } else if f.len() >= 4 && f[0].ends_with("GSV") {
                g.nmea_seen = true;
                if let Ok(sv) = f[3].parse::<u32>() {
                    if g.sats == 0 {
                        g.sats = sv;
                    }
                }
            }
        }
    }

    if !mcc.is_empty() && !mnc.is_empty() {
        g.cell_info = format!("Cell {}-{} {}", mcc, mnc, cid);
    }
    g.status = if g.has_fix {
        format!("GPS FIX ({} sats)", g.sats)
    } else if g.nmea_seen {
        if g.sats > 0 {
            format!("GNSS Acquiring ({} sats)", g.sats)
        } else {
            "GNSS Active (searching sky)".into()
        }
    } else {
        "Waiting for GNSS modem...".into()
    };
    g
}

fn load_last_pos() -> (f64, f64, u8) {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    if let Ok(raw) = fs::read_to_string(format!("{}/.config/cat-s22flip/maps_last.txt", home)) {
        let p: Vec<&str> = raw.trim().split(',').collect();
        if p.len() >= 3 {
            if let (Ok(la), Ok(lo), Ok(z)) = (p[0].parse(), p[1].parse(), p[2].parse()) {
                return (la, lo, z);
            }
        }
    }
    (19.4326, -99.1332, 12) // Default fallback until GPS/IP fix
}

fn save_last_pos(lat: f64, lon: f64, z: u8) {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
    let dir = format!("{}/.config/cat-s22flip", home);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(format!("{}/maps_last.txt", dir), format!("{:.6},{:.6},{}", lat, lon, z));
}

fn spawn_gps_poller(gps: Arc<Mutex<GpsState>>, stop_flag: Arc<std::sync::atomic::AtomicBool>) {
    thread::spawn(move || {
        // Ensure ModemManager hardware GNSS is enabled with 2s refresh rate
        let _ = Command::new("mmcli")
            .args(["-m", "any", "--location-set-gps-refresh-rate=2"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new("mmcli")
            .args([
                "-m",
                "any",
                "--location-enable-3gpp",
                "--location-enable-gps-raw",
                "--location-enable-gps-nmea",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        while !stop_flag.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(o) = Command::new("mmcli")
                .args(["-m", "any", "--location-get"])
                .stdin(Stdio::null())
                .output()
            {
                if o.status.success() {
                    let txt = String::from_utf8_lossy(&o.stdout);
                    if let Ok(mut g) = gps.lock() {
                        *g = parse_mmcli_location(&txt, &g);
                    }
                }
            }
            thread::sleep(Duration::from_millis(2500));
        }
    });
}

fn geocode_nominatim(query: &str) -> Option<(f64, f64, String)> {
    let encoded: String = query
        .trim()
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{:02X}", b),
        })
        .collect();
    if encoded.is_empty() {
        return None;
    }
    let url = format!(
        "https://nominatim.openstreetmap.org/search?format=json&limit=1&q={}",
        encoded
    );
    let out = Command::new("curl")
        .args(["-fsSL", "-m", "8", "-A", "CatS22Flip-MainlineMaps/1.0", &url])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    let lat_s = extract_json_str(&txt, "lat")?;
    let lon_s = extract_json_str(&txt, "lon")?;
    let name = extract_json_str(&txt, "display_name").unwrap_or_else(|| query.to_string());
    let lat: f64 = lat_s.parse().ok()?;
    let lon: f64 = lon_s.parse().ok()?;
    Some((lat, lon, name))
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let start = json.find(&pat)? + pat.len();
    let rest = &json[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_json_f64(json: &str, key: &str) -> Option<f64> {
    let pat = format!("\"{}\":", key);
    let start = json.find(&pat)? + pat.len();
    let rest = json[start..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().ok()
}

/// High-accuracy indoor/urban geolocation via BeaconDB (open Mozilla-compatible Wi-Fi + Cell DB),
/// falling back to IP geolocation only if BeaconDB has no match.
fn geolocate_network() -> Option<(f64, f64, String)> {
    // 1. Collect current 3GPP Cell Tower from ModemManager
    let mut cell_json = String::new();
    if let Ok(o) = Command::new("mmcli")
        .args(["-m", "any", "--location-get"])
        .stdin(Stdio::null())
        .output()
    {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            let mut mcc: Option<u32> = None;
            let mut mnc: Option<u32> = None;
            let mut lac: Option<u32> = None;
            let mut tac: Option<u32> = None;
            let mut cid: Option<u64> = None;
            for line in s.lines() {
                let l = line.trim();
                if let Some((_, v)) = l.split_once("operator mcc:") {
                    mcc = v.trim().parse().ok();
                } else if let Some((_, v)) = l.split_once("operator mnc:") {
                    mnc = v.trim().parse().ok();
                } else if let Some((_, v)) = l.split_once("location area code:") {
                    lac = u32::from_str_radix(v.trim(), 16).ok();
                } else if let Some((_, v)) = l.split_once("tracking area code:") {
                    tac = u32::from_str_radix(v.trim(), 16).ok();
                } else if let Some((_, v)) = l.split_once("cell id:") {
                    cid = u64::from_str_radix(v.trim(), 16).ok();
                }
            }
            if let (Some(mcc), Some(mnc), Some(cid)) = (mcc, mnc, cid) {
                let (radio, area) = if let Some(t) = tac.filter(|&v| v > 0) {
                    ("lte", t)
                } else {
                    ("wcdma", lac.unwrap_or(0))
                };
                if cid > 0 {
                    cell_json = format!(
                        "{{\"radioType\":\"{}\",\"mobileCountryCode\":{},\"mobileNetworkCode\":{},\"locationAreaCode\":{},\"cellId\":{}}}",
                        radio, mcc, mnc, area, cid
                    );
                }
            }
        }
    }

    // 2. Collect nearby Wi-Fi BSSIDs + RSSI from NetworkManager
    let mut wifi_entries: Vec<String> = Vec::new();
    if let Ok(o) = Command::new("nmcli")
        .args(["-t", "-f", "BSSID,SIGNAL", "dev", "wifi", "list"])
        .stdin(Stdio::null())
        .output()
    {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            for line in s.lines().take(12) {
                // nmcli escapes ':' in BSSID as '\:'
                let unesc = line.replace("\\:", ":");
                if let Some((mac, sig_s)) = unesc.rsplit_once(':') {
                    if mac.len() == 17 && mac.matches(':').count() == 5 {
                        let sig: i32 = sig_s.trim().parse().unwrap_or(50);
                        let dbm = -100 + (sig.clamp(0, 100) / 2);
                        wifi_entries.push(format!(
                            "{{\"macAddress\":\"{}\",\"signalStrength\":{}}}",
                            mac.to_ascii_lowercase(),
                            dbm
                        ));
                    }
                }
            }
        }
    }

    // 3. Query BeaconDB if we have at least a Cell tower or 2 Wi-Fi APs
    if !cell_json.is_empty() || wifi_entries.len() >= 2 {
        let mut parts = Vec::new();
        if !cell_json.is_empty() {
            parts.push(format!("\"cellTowers\":[{}]", cell_json));
        }
        if !wifi_entries.is_empty() {
            parts.push(format!("\"wifiAccessPoints\":[{}]", wifi_entries.join(",")));
        }
        let body = format!("{{{}}}", parts.join(","));
        let b_out = Command::new("curl")
            .args([
                "-4",
                "-fsSL",
                "-m",
                "6",
                "-A",
                "CatS22FlipMaps/1.1",
                "-H",
                "Content-Type: application/json",
                "-d",
                &body,
                "https://api.beacondb.net/v1/geolocate",
            ])
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .or_else(|| {
                Command::new("curl")
                    .args([
                        "-fsSL",
                        "-m",
                        "6",
                        "-A",
                        "CatS22FlipMaps/1.1",
                        "-H",
                        "Content-Type: application/json",
                        "-d",
                        &body,
                        "https://api.beacondb.net/v1/geolocate",
                    ])
                    .stdin(Stdio::null())
                    .output()
                    .ok()
            });
        if let Some(o) = b_out {
            if o.status.success() {
                let s = String::from_utf8_lossy(&o.stdout);
                if let (Some(la), Some(lo)) = (parse_json_f64(&s, "lat"), parse_json_f64(&s, "lng")) {
                    let acc = parse_json_f64(&s, "accuracy").unwrap_or(100.0);
                    return Some((la, lo, format!("Cell/Wi-Fi ~{:.0}m", acc)));
                }
            }
        }
    }

    // 4. Fallback to IP geolocation (prefer IPv4 over Wi-Fi)
    if let Ok(o) = Command::new("curl")
        .args(["-4", "-fsSL", "-m", "5", "http://ip-api.com/line/?fields=status,lat,lon,city"])
        .stdin(Stdio::null())
        .output()
    {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            let lines: Vec<&str> = s.lines().collect();
            if lines.len() >= 4 && lines[0] == "success" {
                if let (Ok(la), Ok(lo)) = (lines[1].parse::<f64>(), lines[2].parse::<f64>()) {
                    return Some((la, lo, format!("IP: {}", lines[3])));
                }
            }
        }
    }
    None
}

pub fn run_maps() {
    claim_single_instance("/tmp/cat-s22flip-maps.pid");
    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Maps & GPS".into(),
        app_id: "cat-s22flip-maps".into(),
    });
    let mut prefs = Prefs::load();
    let mut fonts = FontCache::load_style(prefs.font_style);
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    // Use raw dial keypad mode while browsing map so '*' zooms out and '#' zooms in immediately!
    set_input_mode_req("dial");

    let (mut lat, mut lon, mut zoom) = load_last_pos();
    let mut follow_gps = true;
    let mut tiles = TileManager::new();
    let gps = Arc::new(Mutex::new(GpsState {
        status: "Locating (GNSS + Cell/Wi-Fi)...".into(),
        ..Default::default()
    }));
    let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    spawn_gps_poller(Arc::clone(&gps), Arc::clone(&stop_flag));

    // Fast Cell+Wi-Fi BeaconDB geolocation (works indoors within ~50m while GNSS locks)
    let ip_center: Arc<Mutex<Option<(f64, f64, String)>>> = Arc::new(Mutex::new(None));
    {
        let ip_c = Arc::clone(&ip_center);
        thread::spawn(move || {
            if let Some(res) = geolocate_network() {
                if let Ok(mut c) = ip_c.lock() {
                    *c = Some(res);
                }
            }
        });
    }

    let mut search_mode = false;
    let mut search_query = String::new();
    let mut banner_msg = String::new();
    let mut ip_applied = false;
    let mut touch_down: Option<(f32, f32)> = None;
    let mut dirty = true;
    let mut last_tick = Instant::now();
    let mut retry_ticks: u32 = 0;

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        if let Some(cmd) = take_app_ipc("maps") {
            if cmd == "back" {
                if search_mode {
                    search_mode = false;
                    hide_osk();
                    set_input_mode_req("dial");
                    dirty = true;
                } else {
                    set_input_mode_req("abc");
                    sway_cmd("workspace number 1");
                }
            }
        }

        if tiles.poll_ready() {
            dirty = true;
        }

        if last_tick.elapsed() >= Duration::from_secs(1) {
            last_tick = Instant::now();
            retry_ticks = retry_ticks.wrapping_add(1);
            // Periodically retry failed tiles & approximate IP geolocation if network comes online
            if retry_ticks % 5 == 0 {
                if !tiles.failed.is_empty() {
                    tiles.clear_failed();
                }
                if !ip_applied {
                    let ip_c = Arc::clone(&ip_center);
                    thread::spawn(move || {
                        if let Some(res) = geolocate_network() {
                            if let Ok(mut c) = ip_c.lock() {
                                *c = Some(res);
                            }
                        }
                    });
                }
            }
            if tiles.mem.is_empty() && !tiles.failed.is_empty() && banner_msg.is_empty() {
                banner_msg = "Offline — connect Wi-Fi or 4G Data for map tiles".into();
            } else if !tiles.mem.is_empty() && banner_msg.starts_with("Offline") {
                banner_msg.clear();
            }
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
                fonts.reload_if_changed(prefs.font_style);
            }
            if let Ok(g) = gps.lock() {
                if g.has_fix && follow_gps {
                    if (g.lat - lat).abs() > 0.00002 || (g.lon - lon).abs() > 0.00002 {
                        lat = g.lat;
                        lon = g.lon;
                        if zoom < 15 {
                            zoom = 15;
                        }
                        save_last_pos(lat, lon, zoom);
                    }
                } else if !g.has_fix && !ip_applied {
                    if let Ok(mut c) = ip_center.lock() {
                        if let Some((la, lo, src)) = c.take() {
                            ip_applied = true;
                            lat = la;
                            lon = lo;
                            if zoom < 15 {
                                zoom = 15;
                            }
                            banner_msg = format!("Located: {}", src);
                            tiles.clear_failed();
                            save_last_pos(lat, lon, zoom);
                        }
                    }
                }
            }
            dirty = true;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    prefs = Prefs::load();
                    fonts.reload_if_changed(prefs.font_style);
                    set_input_mode_req(if search_mode { "abc" } else { "dial" });
                    dirty = true;
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    ui_sound_if(prefs.ui_sounds, 0);

                    if search_mode {
                        match act {
                            KeyAction::Back => {
                                search_mode = false;
                                hide_osk();
                                set_input_mode_req("dial");
                            }
                            KeyAction::Backspace => {
                                search_query.pop();
                            }
                            KeyAction::Char(c) => {
                                if search_query.len() < 48 {
                                    search_query.push(c);
                                }
                            }
                            KeyAction::Enter => {
                                let q = search_query.clone();
                                search_mode = false;
                                hide_osk();
                                set_input_mode_req("dial");
                                if let Some((la, lo, name)) = geocode_nominatim(&q) {
                                    lat = la;
                                    lon = lo;
                                    zoom = zoom.max(14);
                                    follow_gps = false;
                                    banner_msg = name.chars().take(38).collect();
                                    save_last_pos(lat, lon, zoom);
                                } else {
                                    banner_msg = format!("Not found: {}", q);
                                }
                            }
                            _ => {}
                        }
                        dirty = true;
                        continue;
                    }

                    let pan_tiles = 0.45;
                    match act {
                        KeyAction::Home | KeyAction::Back => {
                            set_input_mode_req("abc");
                            sway_cmd("workspace number 1");
                        }
                        KeyAction::Up | KeyAction::Char('2') => {
                            let (tx, ty) = lat_lon_to_tile_f(lat, lon, zoom);
                            let (nla, nlo) = tile_f_to_lat_lon(tx, ty - pan_tiles, zoom);
                            lat = nla;
                            lon = nlo;
                            follow_gps = false;
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Down | KeyAction::Char('8') => {
                            let (tx, ty) = lat_lon_to_tile_f(lat, lon, zoom);
                            let (nla, nlo) = tile_f_to_lat_lon(tx, ty + pan_tiles, zoom);
                            lat = nla;
                            lon = nlo;
                            follow_gps = false;
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Left | KeyAction::Char('4') => {
                            let (tx, ty) = lat_lon_to_tile_f(lat, lon, zoom);
                            let (nla, nlo) = tile_f_to_lat_lon(tx - pan_tiles, ty, zoom);
                            lat = nla;
                            lon = nlo;
                            follow_gps = false;
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Right | KeyAction::Char('6') => {
                            let (tx, ty) = lat_lon_to_tile_f(lat, lon, zoom);
                            let (nla, nlo) = tile_f_to_lat_lon(tx + pan_tiles, ty, zoom);
                            lat = nla;
                            lon = nlo;
                            follow_gps = false;
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Char('+') | KeyAction::Char('=') | KeyAction::Char('#') | KeyAction::Char('3') => {
                            zoom = (zoom + 1).min(18);
                            tiles.clear_failed();
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Char('-') | KeyAction::Char('*') | KeyAction::Char('1') => {
                            zoom = zoom.saturating_sub(1).max(3);
                            tiles.clear_failed();
                            save_last_pos(lat, lon, zoom);
                        }
                        KeyAction::Enter | KeyAction::Char('5') => {
                            follow_gps = true;
                            let has_gnss = gps.lock().map(|g| g.has_fix).unwrap_or(false);
                            if has_gnss {
                                if let Ok(g) = gps.lock() {
                                    lat = g.lat;
                                    lon = g.lon;
                                    zoom = zoom.max(15);
                                    banner_msg = "Centered on live GPS".into();
                                    save_last_pos(lat, lon, zoom);
                                }
                            } else {
                                banner_msg = "Locating via Cell/Wi-Fi + GPS...".into();
                                ip_applied = false;
                                let ip_c = Arc::clone(&ip_center);
                                thread::spawn(move || {
                                    if let Some(res) = geolocate_network() {
                                        if let Ok(mut c) = ip_c.lock() {
                                            *c = Some(res);
                                        }
                                    }
                                });
                            }
                            tiles.clear_failed();
                        }
                        KeyAction::SoftLeft | KeyAction::Char('0') | KeyAction::Char('s') | KeyAction::Char('S') => {
                            search_mode = true;
                            set_input_mode_req("abc");
                        }
                        KeyAction::SoftRight => {
                            let gps_c = Arc::clone(&gps);
                            banner_msg = "Fetching A-GPS XTRA...".into();
                            thread::spawn(move || {
                                let ok = Command::new("curl")
                                    .args([
                                        "-fsSL",
                                        "-m",
                                        "10",
                                        "-o",
                                        "/tmp/xtra3grc.bin",
                                        "http://xtrapath1.izatcloud.net/xtra3grc.bin",
                                    ])
                                    .status()
                                    .map(|s| s.success())
                                    .unwrap_or(false);
                                let msg = if ok {
                                    let inj = Command::new("mmcli")
                                        .args([
                                            "-m",
                                            "any",
                                            "--location-inject-assistance-data=/tmp/xtra3grc.bin",
                                        ])
                                        .status()
                                        .map(|s| s.success())
                                        .unwrap_or(false);
                                    if inj {
                                        "A-GPS XTRA injected!".into()
                                    } else {
                                        "XTRA downloaded (GNSS active)".into()
                                    }
                                } else {
                                    "A-GPS XTRA needs internet".into()
                                };
                                if let Ok(mut g) = gps_c.lock() {
                                    g.xtra_msg = msg;
                                }
                            });
                        }
                        _ => {}
                    }
                    dirty = true;
                }
                InputEvent::TouchDown(x, y) => {
                    touch_down = Some((x, y));
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    if search_mode {
                        if y > 240.0 && y < 300.0 {
                            if x < w * 0.5 {
                                let q = search_query.clone();
                                search_mode = false;
                                hide_osk();
                                set_input_mode_req("dial");
                                if let Some((la, lo, name)) = geocode_nominatim(&q) {
                                    lat = la;
                                    lon = lo;
                                    zoom = zoom.max(14);
                                    follow_gps = false;
                                    banner_msg = name.chars().take(38).collect();
                                    save_last_pos(lat, lon, zoom);
                                } else {
                                    banner_msg = format!("Not found: {}", q);
                                }
                            } else {
                                toggle_osk();
                            }
                        } else if y < 100.0 || y > 340.0 {
                            search_mode = false;
                            hide_osk();
                            set_input_mode_req("dial");
                        }
                        dirty = true;
                        continue;
                    }

                    // Header bar
                    if y < 50.0 {
                        if x < 92.0 {
                            set_input_mode_req("abc");
                            sway_cmd("workspace number 1");
                        } else if x > w - 92.0 {
                            search_mode = true;
                            set_input_mode_req("abc");
                        }
                        dirty = true;
                        continue;
                    }

                    // Bottom GPS & controls HUD (y > h - 118)
                    if y > h - 118.0 {
                        let bw = (w - 36.0) / 4.0;
                        if y > h - 56.0 {
                            let idx = (((x - 12.0) / bw) as usize).min(3);
                            match idx {
                                0 => {
                                    zoom = zoom.saturating_sub(1).max(3);
                                    tiles.clear_failed();
                                    save_last_pos(lat, lon, zoom);
                                }
                                1 => {
                                    zoom = (zoom + 1).min(18);
                                    tiles.clear_failed();
                                    save_last_pos(lat, lon, zoom);
                                }
                                2 => {
                                    follow_gps = true;
                                    let has_gnss = gps.lock().map(|g| g.has_fix).unwrap_or(false);
                                    if has_gnss {
                                        if let Ok(g) = gps.lock() {
                                            lat = g.lat;
                                            lon = g.lon;
                                            zoom = zoom.max(15);
                                            banner_msg = "Centered on live GPS".into();
                                            save_last_pos(lat, lon, zoom);
                                        }
                                    } else {
                                        banner_msg = "Locating via Cell/Wi-Fi + GPS...".into();
                                        ip_applied = false;
                                        let ip_c = Arc::clone(&ip_center);
                                        thread::spawn(move || {
                                            if let Some(res) = geolocate_network() {
                                                if let Ok(mut c) = ip_c.lock() {
                                                    *c = Some(res);
                                                }
                                            }
                                        });
                                    }
                                    tiles.clear_failed();
                                }
                                _ => {
                                    let gps_c = Arc::clone(&gps);
                                    banner_msg = "Boosting A-GPS XTRA...".into();
                                    thread::spawn(move || {
                                        let ok = Command::new("curl")
                                            .args([
                                                "-fsSL",
                                                "-m",
                                                "10",
                                                "-o",
                                                "/tmp/xtra3grc.bin",
                                                "http://xtrapath1.izatcloud.net/xtra3grc.bin",
                                            ])
                                            .status()
                                            .map(|s| s.success())
                                            .unwrap_or(false);
                                        let msg = if ok {
                                            let _ = Command::new("mmcli")
                                                .args([
                                                    "-m",
                                                    "any",
                                                    "--location-inject-assistance-data=/tmp/xtra3grc.bin",
                                                ])
                                                .status();
                                            "A-GPS XTRA updated!".into()
                                        } else {
                                            "XTRA offline".into()
                                        };
                                        if let Ok(mut g) = gps_c.lock() {
                                            g.xtra_msg = msg;
                                        }
                                    });
                                }
                            }
                            dirty = true;
                        }
                        continue;
                    }

                    // Drag/swipe pan on map area
                    if let Some((dx0, dy0)) = touch_down.take() {
                        let dpx = x - dx0;
                        let dpy = y - dy0;
                        if dpx.abs() > 14.0 || dpy.abs() > 14.0 {
                            let (tx, ty) = lat_lon_to_tile_f(lat, lon, zoom);
                            let (nla, nlo) = tile_f_to_lat_lon(
                                tx - (dpx as f64) / 256.0,
                                ty - (dpy as f64) / 256.0,
                                zoom,
                            );
                            lat = nla;
                            lon = nlo;
                            follow_gps = false;
                            save_last_pos(lat, lon, zoom);
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(th.bg);

            let map_top = 50.0;
            let map_bot = h - 118.0;
            let map_cx = w * 0.5;
            let map_cy = (map_top + map_bot) * 0.5;

            // Render 3x3 OpenStreetMap slippy tile grid centered on (lat, lon)
            let (ct_x, ct_y) = lat_lon_to_tile_f(lat, lon, zoom);
            let base_tx = ct_x.floor() as i32;
            let base_ty = ct_y.floor() as i32;
            let frac_x = (ct_x - ct_x.floor()) * 256.0;
            let frac_y = (ct_y - ct_y.floor()) * 256.0;

            for dy in -1..=1 {
                for dx in -1..=1 {
                    let tx = base_tx + dx;
                    let ty = base_ty + dy;
                    let sx = (map_cx as f64 - frac_x + (dx as f64) * 256.0).round() as i32;
                    let sy = (map_cy as f64 - frac_y + (dy as f64) * 256.0).round() as i32;
                    if let Some(rgb) = tiles.get_or_fetch(zoom, tx, ty) {
                        canvas.blit_rgb24(rgb, 256, 256, sx, sy, 256, 256);
                    } else {
                        canvas.fill_rect(sx as f32, sy as f32, 256.0, 256.0, th.surface);
                        canvas.stroke_rrect(sx as f32, sy as f32, 256.0, 256.0, 0.0, 1.0, th.border);
                    }
                }
            }

            // Crosshair at map center + live GPS blue dot if GPS fix is active
            let gsnap = gps.lock().unwrap().clone();
            if gsnap.has_fix {
                let (gt_x, gt_y) = lat_lon_to_tile_f(gsnap.lat, gsnap.lon, zoom);
                let gx = map_cx + ((gt_x - ct_x) * 256.0) as f32;
                let gy = map_cy + ((gt_y - ct_y) * 256.0) as f32;
                if gy > map_top && gy < map_bot && gx > 0.0 && gx < w {
                    canvas.fill_circle(gx, gy, 15.0, Rgba(30, 144, 255, 85));
                    canvas.fill_circle(gx, gy, 7.5, Rgba(255, 255, 255, 255));
                    canvas.fill_circle(gx, gy, 5.5, Rgba(20, 120, 255, 255));
                }
            } else {
                canvas.stroke_circle(map_cx, map_cy, 10.0, 2.0, th.accent);
                canvas.fill_circle(map_cx, map_cy, 3.0, th.accent);
            }

            // Header bar (overlays top of map cleanly)
            canvas.fill_rect(0.0, 0.0, w, 50.0, th.bar_bg);
            canvas.fill_rect(0.0, 49.0, w, th.border_w, th.border);
            canvas.fill_rrect(8.0, 8.0, 82.0, 34.0, th.radius_sm, th.surface_hi);
            canvas.draw_text_centered(&mut fonts, "< Home", 49.0, 30.0, 12.5, true, th.text);
            canvas.draw_text_centered(
                &mut fonts,
                &format!("Maps  Z{}", zoom),
                w * 0.5,
                31.0,
                16.5,
                true,
                th.accent,
            );
            canvas.fill_rrect(w - 90.0, 8.0, 82.0, 34.0, th.radius_sm, th.accent);
            canvas.draw_text_centered(&mut fonts, "Search", w - 49.0, 30.0, 12.5, true, th.accent_fg);

            // Optional floating status banner
            let note = if !gsnap.xtra_msg.is_empty() {
                gsnap.xtra_msg.as_str()
            } else {
                banner_msg.as_str()
            };
            if !note.is_empty() {
                canvas.fill_rrect(12.0, 56.0, w - 24.0, 26.0, 6.0, Rgba(12, 16, 24, 210));
                canvas.draw_text_centered(&mut fonts, note, w * 0.5, 73.0, 11.2, true, th.accent);
            }

            // Bottom GPS Telemetry + Controls HUD
            canvas.fill_rect(0.0, map_bot, w, 118.0, th.bar_bg);
            canvas.fill_rect(0.0, map_bot, w, th.border_w, th.border);

            let fix_col = if gsnap.has_fix {
                th.ok
            } else if gsnap.nmea_seen {
                th.accent
            } else {
                th.muted
            };
            canvas.draw_text(&mut fonts, &gsnap.status, 14.0, map_bot + 21.0, 13.0, true, fix_col);
            let right_meta = if gsnap.has_fix {
                format!("{:.0}m  {:.0}km/h", gsnap.alt_m, gsnap.speed_kmh)
            } else if !gsnap.utc_time.is_empty() {
                gsnap.utc_time.clone()
            } else {
                String::new()
            };
            if !right_meta.is_empty() {
                canvas.draw_text_right(&mut fonts, &right_meta, w - 14.0, map_bot + 21.0, 11.5, true, th.info);
            }

            let coords = if gsnap.has_fix {
                format!("GPS {:.5}, {:.5}", gsnap.lat, gsnap.lon)
            } else {
                format!("Map {:.5}, {:.5}  {}", lat, lon, gsnap.cell_info)
            };
            canvas.draw_text(&mut fonts, &coords, 14.0, map_bot + 42.0, 11.5, false, th.text);

            // 4 action buttons: Zoom- | Zoom+ | GPS | A-GPS
            let bw = (w - 42.0) / 4.0;
            let by = h - 54.0;
            let btns = [
                ("Zoom - (*)", th.surface_hi, th.text),
                ("Zoom + (#)", th.surface_hi, th.text),
                (if follow_gps { "GPS ON" } else { "Center" }, if follow_gps { th.ok_dim } else { th.surface_hi }, if follow_gps { th.ok } else { th.accent }),
                ("A-GPS", th.info_dim, th.info),
            ];
            for (i, (lbl, bg, fg)) in btns.iter().enumerate() {
                let bx = 12.0 + (i as f32) * (bw + 6.0);
                canvas.fill_rrect(bx, by, bw, 42.0, th.radius_sm, *bg);
                canvas.stroke_rrect(bx, by, bw, 42.0, th.radius_sm, 1.2, th.border);
                canvas.draw_text_centered(&mut fonts, lbl, bx + bw * 0.5, by + 26.0, 11.5, true, *fg);
            }

            if search_mode {
                canvas.fill_rect(0.0, 0.0, w, h, Rgba(0, 0, 0, 200));
                canvas.fill_rrect(20.0, 120.0, w - 40.0, 200.0, th.radius, th.surface);
                canvas.stroke_rrect(20.0, 120.0, w - 40.0, 200.0, th.radius, 2.0, th.accent);
                canvas.draw_text_centered(&mut fonts, "Search Place (OSM)", w * 0.5, 152.0, 16.5, true, th.accent);
                canvas.fill_rrect(34.0, 174.0, w - 68.0, 48.0, th.radius_sm, th.bg);
                canvas.stroke_rrect(34.0, 174.0, w - 68.0, 48.0, th.radius_sm, 1.5, th.accent);
                let shown = if search_query.is_empty() { "Type city or address..." } else { &search_query };
                canvas.draw_text(
                    &mut fonts,
                    shown,
                    44.0,
                    204.0,
                    14.5,
                    false,
                    if search_query.is_empty() { th.muted } else { th.text },
                );
                let sbw = (w - 80.0) * 0.5;
                canvas.fill_rrect(34.0, 242.0, sbw, 48.0, th.radius_sm, th.ok);
                canvas.draw_text_centered(&mut fonts, "Go / Find", 34.0 + sbw * 0.5, 272.0, 15.0, true, Rgba(10, 14, 20, 255));
                canvas.fill_rrect(46.0 + sbw, 242.0, sbw, 48.0, th.radius_sm, th.surface_hi);
                canvas.draw_text_centered(&mut fonts, "Keyboard", 46.0 + sbw * 1.5, 272.0, 15.0, true, th.text);
            }

            win.present(&canvas);
            dirty = false;
        }
    }

    stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
    set_input_mode_req("abc");
}
