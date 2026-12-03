use std::fs;
use std::path::Path;

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sys::{haptic_if, local_time_date_fmt, ui_sound_if};
use crate::theme::{Prefs, Theme};
use crate::wayland::KeyAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockMode {
    Off,
    Pin,
    Pattern,
    Dpad,
}

impl LockMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LockMode::Off => "off",
            LockMode::Pin => "pin",
            LockMode::Pattern => "pattern",
            LockMode::Dpad => "dpad",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LockMode::Off => "Off (None)",
            LockMode::Pin => "Numeric PIN",
            LockMode::Pattern => "Touch Pattern",
            LockMode::Dpad => "D-Pad Combo",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "pin" => LockMode::Pin,
            "pattern" => LockMode::Pattern,
            "dpad" => LockMode::Dpad,
            _ => LockMode::Off,
        }
    }

    pub fn step(self, delta: i8) -> Self {
        let arr = [LockMode::Off, LockMode::Pin, LockMode::Pattern, LockMode::Dpad];
        let idx = arr.iter().position(|&m| m == self).unwrap_or(0) as i8;
        arr[((idx + delta + 4) % 4) as usize]
    }
}

#[derive(Clone, Debug)]
pub struct LockConfig {
    pub mode: LockMode,
    pub lock_on_open: bool,
    pub hash: String,
}

impl Default for LockConfig {
    fn default() -> Self {
        Self {
            mode: LockMode::Off,
            lock_on_open: true,
            hash: String::new(),
        }
    }
}

impl LockConfig {
    pub fn path() -> String {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        format!("{}/.config/cat-s22flip/lock.conf", home)
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Ok(raw) = fs::read_to_string(Self::path()) else {
            return cfg;
        };
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "mode" => cfg.mode = LockMode::from_str(v),
                    "lock_on_open" => cfg.lock_on_open = v.trim() != "0" && v.trim() != "false",
                    "hash" => cfg.hash = v.trim().to_string(),
                    _ => {}
                }
            }
        }
        if cfg.hash.is_empty() {
            cfg.mode = LockMode::Off;
        }
        cfg
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = Path::new(&path).parent() {
            let _ = fs::create_dir_all(dir);
        }
        let body = format!(
            "mode={}\nlock_on_open={}\nhash={}\n",
            self.mode.as_str(),
            if self.lock_on_open { 1 } else { 0 },
            self.hash,
        );
        let _ = fs::write(path, body);
    }

    pub fn is_armed(&self) -> bool {
        self.mode != LockMode::Off && !self.hash.is_empty()
    }

    pub fn verify(&self, mode: LockMode, secret: &str) -> bool {
        self.mode == mode && !self.hash.is_empty() && hash_secret(mode, secret) == self.hash
    }
}

/// Pure-Rust SHA-256 (FIPS 180-4) with domain-separated salt for local lock verification.
pub fn hash_secret(mode: LockMode, secret: &str) -> String {
    let input = format!("cat-s22flip-lock-v1:{}:{}", mode.as_str(), secret);
    let digest = sha256(input.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn sha256(msg: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut data = msg.to_vec();
    let bit_len = (msg.len() as u64) * 8;
    data.push(0x80);
    while (data.len() % 64) != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in data.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LockPurpose {
    Unlock,
    SetupFirst(LockMode),
    SetupConfirm(LockMode),
}

pub struct LockUiState {
    pub active: bool,
    pub purpose: LockPurpose,
    pub cfg: LockConfig,
    pub buf: String,
    pub first_entry: String,
    pub pattern_nodes: Vec<usize>, // 0..9
    pub dragging: bool,
    pub drag_pt: (f32, f32),
    pub status_msg: String,
    pub is_error: bool,
    pub key_focus: usize, // for PIN numpad D-pad focus
}

impl Default for LockUiState {
    fn default() -> Self {
        let cfg = LockConfig::load();
        Self {
            active: false,
            purpose: LockPurpose::Unlock,
            cfg,
            buf: String::new(),
            first_entry: String::new(),
            pattern_nodes: Vec::new(),
            dragging: false,
            drag_pt: (0.0, 0.0),
            status_msg: String::new(),
            is_error: false,
            key_focus: 4,
        }
    }
}

impl LockUiState {
    pub fn active_mode(&self) -> LockMode {
        match self.purpose {
            LockPurpose::Unlock => self.cfg.mode,
            LockPurpose::SetupFirst(m) | LockPurpose::SetupConfirm(m) => m,
        }
    }

    pub fn open_unlock(&mut self) {
        self.cfg = LockConfig::load();
        if !self.cfg.is_armed() {
            return;
        }
        self.active = true;
        self.purpose = LockPurpose::Unlock;
        self.clear_input();
        self.status_msg = match self.cfg.mode {
            LockMode::Pin => "Enter PIN (keypad or touch)".into(),
            LockMode::Pattern => "Draw unlock pattern".into(),
            LockMode::Dpad => "Press D-Pad combo then OK".into(),
            LockMode::Off => String::new(),
        };
        self.is_error = false;
    }

    pub fn open_setup(&mut self, mode: LockMode) {
        if mode == LockMode::Off {
            self.cfg.mode = LockMode::Off;
            self.cfg.hash.clear();
            self.cfg.save();
            self.active = false;
            return;
        }
        self.active = true;
        self.purpose = LockPurpose::SetupFirst(mode);
        self.first_entry.clear();
        self.clear_input();
        self.status_msg = match mode {
            LockMode::Pin => "Set new 4-8 digit PIN, then OK".into(),
            LockMode::Pattern => "Draw new pattern (4+ dots)".into(),
            LockMode::Dpad => "Press 4-8 D-Pad arrows, then OK".into(),
            LockMode::Off => String::new(),
        };
        self.is_error = false;
    }

    pub fn clear_input(&mut self) {
        self.buf.clear();
        self.pattern_nodes.clear();
        self.dragging = false;
    }

    pub fn submit(&mut self, prefs: &Prefs) -> bool {
        let mode = self.active_mode();
        let secret = if mode == LockMode::Pattern {
            self.pattern_nodes
                .iter()
                .map(|n| char::from(b'1' + (*n as u8)))
                .collect::<String>()
        } else {
            self.buf.clone()
        };

        if secret.len() < 4 {
            self.status_msg = "Minimum 4 inputs required".into();
            self.is_error = true;
            self.clear_input();
            haptic_if(prefs.haptics, 45);
            ui_sound_if(prefs.ui_sounds, 2);
            return false;
        }

        match self.purpose {
            LockPurpose::Unlock => {
                if self.cfg.verify(mode, &secret) {
                    self.active = false;
                    self.clear_input();
                    self.status_msg.clear();
                    self.is_error = false;
                    haptic_if(prefs.haptics, 22);
                    ui_sound_if(prefs.ui_sounds, 1);
                    return true;
                } else {
                    self.status_msg = "Incorrect code — try again".into();
                    self.is_error = true;
                    self.clear_input();
                    haptic_if(prefs.haptics, 60);
                    ui_sound_if(prefs.ui_sounds, 2);
                    return false;
                }
            }
            LockPurpose::SetupFirst(m) => {
                self.first_entry = secret;
                self.purpose = LockPurpose::SetupConfirm(m);
                self.clear_input();
                self.status_msg = "Confirm code once more".into();
                self.is_error = false;
                haptic_if(prefs.haptics, 20);
                ui_sound_if(prefs.ui_sounds, 1);
                false
            }
            LockPurpose::SetupConfirm(m) => {
                if secret == self.first_entry {
                    self.cfg.mode = m;
                    self.cfg.hash = hash_secret(m, &secret);
                    self.cfg.save();
                    self.active = false;
                    self.first_entry.clear();
                    self.clear_input();
                    self.status_msg.clear();
                    self.is_error = false;
                    haptic_if(prefs.haptics, 30);
                    ui_sound_if(prefs.ui_sounds, 1);
                    true
                } else {
                    self.purpose = LockPurpose::SetupFirst(m);
                    self.first_entry.clear();
                    self.clear_input();
                    self.status_msg = "Mismatch — enter new code again".into();
                    self.is_error = true;
                    haptic_if(prefs.haptics, 55);
                    ui_sound_if(prefs.ui_sounds, 2);
                    false
                }
            }
        }
    }

    pub fn handle_key(&mut self, act: KeyAction, prefs: &Prefs) -> bool {
        let mode = self.active_mode();
        // Cancel setup with Back (never allow Back to bypass Unlock!)
        if matches!(act, KeyAction::Back) && !matches!(self.purpose, LockPurpose::Unlock) {
            self.active = false;
            self.clear_input();
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
            return false;
        }

        match mode {
            LockMode::Pin => match act {
                KeyAction::Char(c) if c.is_ascii_digit() => {
                    if self.buf.len() < 8 {
                        self.buf.push(c);
                        self.is_error = false;
                        haptic_if(prefs.haptics, 14);
                        ui_sound_if(prefs.ui_sounds, 0);
                        if matches!(self.purpose, LockPurpose::Unlock)
                            && self.buf.len() >= 4
                            && self.cfg.verify(LockMode::Pin, &self.buf)
                        {
                            return self.submit(prefs);
                        }
                    }
                }
                KeyAction::Backspace => {
                    self.buf.pop();
                    haptic_if(prefs.haptics, 14);
                }
                KeyAction::Enter => {
                    return self.submit(prefs);
                }
                KeyAction::Up => self.key_focus = (self.key_focus + 9) % 12,
                KeyAction::Down => self.key_focus = (self.key_focus + 3) % 12,
                KeyAction::Left => self.key_focus = (self.key_focus + 11) % 12,
                KeyAction::Right => self.key_focus = (self.key_focus + 1) % 12,
                _ => {}
            },
            LockMode::Dpad => match act {
                KeyAction::Up | KeyAction::Down | KeyAction::Left | KeyAction::Right => {
                    let ch = match act {
                        KeyAction::Up => 'U',
                        KeyAction::Down => 'D',
                        KeyAction::Left => 'L',
                        _ => 'R',
                    };
                    if self.buf.len() < 8 {
                        self.buf.push(ch);
                        self.is_error = false;
                        haptic_if(prefs.haptics, 16);
                        ui_sound_if(prefs.ui_sounds, 0);
                        if matches!(self.purpose, LockPurpose::Unlock)
                            && self.buf.len() >= 4
                            && self.cfg.verify(LockMode::Dpad, &self.buf)
                        {
                            return self.submit(prefs);
                        }
                    }
                }
                KeyAction::Backspace => {
                    self.buf.pop();
                    haptic_if(prefs.haptics, 14);
                }
                KeyAction::Enter => {
                    return self.submit(prefs);
                }
                _ => {}
            },
            LockMode::Pattern => {
                // Allow physical 1-9 keypad as accessibility fallback for 3x3 pattern!
                match act {
                    KeyAction::Char(c) if ('1'..='9').contains(&c) => {
                        let idx = (c as u8 - b'1') as usize;
                        if !self.pattern_nodes.contains(&idx) {
                            self.pattern_nodes.push(idx);
                            haptic_if(prefs.haptics, 16);
                            ui_sound_if(prefs.ui_sounds, 0);
                        }
                    }
                    KeyAction::Backspace => {
                        self.pattern_nodes.pop();
                        haptic_if(prefs.haptics, 14);
                    }
                    KeyAction::Enter => {
                        return self.submit(prefs);
                    }
                    _ => {}
                }
            }
            LockMode::Off => {}
        }
        false
    }

    pub fn handle_touch_down(&mut self, x: f32, y: f32, w: f32, h: f32, prefs: &Prefs) {
        if self.active_mode() == LockMode::Pattern {
            self.pattern_nodes.clear();
            self.dragging = true;
            self.drag_pt = (x, y);
            self.hit_pattern_node(x, y, w, h, prefs);
        }
    }

    pub fn handle_touch_move(&mut self, x: f32, y: f32, w: f32, h: f32, prefs: &Prefs) {
        if self.active_mode() == LockMode::Pattern && self.dragging {
            self.drag_pt = (x, y);
            self.hit_pattern_node(x, y, w, h, prefs);
        }
    }

    pub fn handle_touch_up(&mut self, x: f32, y: f32, w: f32, h: f32, prefs: &Prefs) -> bool {
        // Cancel button during setup
        if !matches!(self.purpose, LockPurpose::Unlock) && y <= 56.0 && x < 116.0 {
            self.active = false;
            self.clear_input();
            haptic_if(prefs.haptics, 18);
            ui_sound_if(prefs.ui_sounds, 2);
            return false;
        }

        match self.active_mode() {
            LockMode::Pattern => {
                if self.dragging {
                    self.dragging = false;
                    if !self.pattern_nodes.is_empty() {
                        return self.submit(prefs);
                    }
                }
            }
            LockMode::Pin => {
                // 3x4 PIN numpad
                let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "DEL", "0", "OK"];
                let pad_y = (h * 0.36).max(200.0);
                let kw = (w - 64.0) / 3.0;
                let kh = ((h - pad_y - 36.0) / 4.0).clamp(54.0, 82.0);
                for (i, lbl) in keys.iter().enumerate() {
                    let col = (i % 3) as f32;
                    let row = (i / 3) as f32;
                    let rx = 20.0 + col * (kw + 12.0);
                    let ry = pad_y + row * (kh + 10.0);
                    if x >= rx && x <= rx + kw && y >= ry && y <= ry + kh {
                        if *lbl == "DEL" {
                            self.buf.pop();
                            haptic_if(prefs.haptics, 15);
                        } else if *lbl == "OK" {
                            return self.submit(prefs);
                        } else if self.buf.len() < 8 {
                            self.buf.push_str(lbl);
                            self.is_error = false;
                            haptic_if(prefs.haptics, 15);
                            ui_sound_if(prefs.ui_sounds, 0);
                            if matches!(self.purpose, LockPurpose::Unlock)
                                && self.buf.len() >= 4
                                && self.cfg.verify(LockMode::Pin, &self.buf)
                            {
                                return self.submit(prefs);
                            }
                        }
                        return false;
                    }
                }
            }
            LockMode::Dpad => {
                // On-screen D-pad touch buttons + DEL / OK
                let cx = w * 0.5;
                let cy = (h * 0.56).max(310.0);
                let bs = 68.0;
                let btns = [
                    ('U', cx - bs * 0.5, cy - bs - 18.0),
                    ('D', cx - bs * 0.5, cy + 18.0),
                    ('L', cx - bs * 1.5 - 14.0, cy - bs * 0.5),
                    ('R', cx + bs * 0.5 + 14.0, cy - bs * 0.5),
                ];
                for (ch, bx, by) in btns {
                    if x >= bx && x <= bx + bs && y >= by && y <= by + bs {
                        if self.buf.len() < 8 {
                            self.buf.push(ch);
                            self.is_error = false;
                            haptic_if(prefs.haptics, 16);
                            ui_sound_if(prefs.ui_sounds, 0);
                            if matches!(self.purpose, LockPurpose::Unlock)
                                && self.buf.len() >= 4
                                && self.cfg.verify(LockMode::Dpad, &self.buf)
                            {
                                return self.submit(prefs);
                            }
                        }
                        return false;
                    }
                }
                let foot_y = h - 76.0;
                if y >= foot_y && y <= foot_y + 52.0 {
                    if x < w * 0.5 {
                        self.buf.pop();
                        haptic_if(prefs.haptics, 15);
                    } else {
                        return self.submit(prefs);
                    }
                }
            }
            LockMode::Off => {}
        }
        false
    }

    fn pattern_node_center(idx: usize, w: f32, h: f32) -> (f32, f32) {
        let col = (idx % 3) as f32;
        let row = (idx / 3) as f32;
        let span = (w - 110.0).min(280.0);
        let step = span / 2.0;
        let x0 = (w - span) * 0.5;
        let y0 = (h * 0.42).max(230.0);
        (x0 + col * step, y0 + row * step)
    }

    fn hit_pattern_node(&mut self, x: f32, y: f32, w: f32, h: f32, prefs: &Prefs) {
        for idx in 0..9 {
            let (nx, ny) = Self::pattern_node_center(idx, w, h);
            let dx = x - nx;
            let dy = y - ny;
            if dx * dx + dy * dy <= 34.0 * 34.0 {
                if !self.pattern_nodes.contains(&idx) {
                    // Auto-connect skipped midpoint node (classic 3x3 pattern rule)
                    if let Some(&prev) = self.pattern_nodes.last() {
                        let (pr, pc) = (prev / 3, prev % 3);
                        let (cr, cc) = (idx / 3, idx % 3);
                        if (pr + cr) % 2 == 0 && (pc + cc) % 2 == 0 {
                            let mid = ((pr + cr) / 2) * 3 + ((pc + cc) / 2);
                            if mid != prev && mid != idx && !self.pattern_nodes.contains(&mid) {
                                self.pattern_nodes.push(mid);
                            }
                        }
                    }
                    self.pattern_nodes.push(idx);
                    self.is_error = false;
                    haptic_if(prefs.haptics, 16);
                    ui_sound_if(prefs.ui_sounds, 0);
                }
                break;
            }
        }
    }

    pub fn draw(&self, c: &mut Canvas, fonts: &mut FontCache, th: &Theme, prefs: &Prefs, w: f32, h: f32) {
        c.clear(th.bg);
        let (tstr, dstr) = local_time_date_fmt(prefs.clock_24h);

        if !matches!(self.purpose, LockPurpose::Unlock) {
            c.fill_rrect(16.0, 12.0, 96.0, 36.0, th.radius.min(10.0), th.surface_hi);
            c.draw_text_centered(fonts, "< Cancel", 64.0, 35.0, 13.0, true, th.text);
            let title = match self.purpose {
                LockPurpose::SetupFirst(m) => format!("Set {}", m.label()),
                LockPurpose::SetupConfirm(m) => format!("Confirm {}", m.label()),
                LockPurpose::Unlock => String::new(),
            };
            c.draw_text_centered(fonts, &title, w * 0.5, 36.0, 16.5, true, th.accent);
        } else {
            // Sleek lock-screen clock header
            c.draw_text_centered(fonts, &tstr, w * 0.5, 76.0, 48.0, true, th.text);
            c.draw_text_centered(fonts, &dstr, w * 0.5, 104.0, 14.5, true, th.muted);
        }

        // Status message
        let msg_y = if matches!(self.purpose, LockPurpose::Unlock) { 140.0 } else { 96.0 };
        c.draw_text_centered(
            fonts,
            &self.status_msg,
            w * 0.5,
            msg_y,
            13.5,
            true,
            if self.is_error { th.danger } else { th.accent },
        );

        match self.active_mode() {
            LockMode::Pin => {
                // PIN dots indicator
                let dot_y = msg_y + 34.0;
                let count = self.buf.len().max(4);
                let step = 28.0;
                let x0 = w * 0.5 - ((count as f32 - 1.0) * step) * 0.5;
                for i in 0..count {
                    let filled = i < self.buf.len();
                    let cx = x0 + (i as f32) * step;
                    c.fill_circle(cx, dot_y, if filled { 7.5 } else { 5.5 }, if filled { th.accent } else { th.border });
                }

                let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "DEL", "0", "OK"];
                let pad_y = (h * 0.36).max(200.0);
                let kw = (w - 64.0) / 3.0;
                let kh = ((h - pad_y - 36.0) / 4.0).clamp(54.0, 82.0);
                for (i, lbl) in keys.iter().enumerate() {
                    let col = (i % 3) as f32;
                    let row = (i / 3) as f32;
                    let rx = 20.0 + col * (kw + 12.0);
                    let ry = pad_y + row * (kh + 10.0);
                    let bg = if *lbl == "OK" {
                        th.ok_dim
                    } else if *lbl == "DEL" {
                        th.danger_dim
                    } else {
                        th.surface
                    };
                    let bd = if *lbl == "OK" {
                        th.ok
                    } else if *lbl == "DEL" {
                        th.danger
                    } else {
                        th.border
                    };
                    c.fill_rrect(rx, ry, kw, kh, th.radius.min(14.0), bg);
                    c.stroke_rrect(rx, ry, kw, kh, th.radius.min(14.0), th.border_w, bd);
                    c.draw_text_centered(
                        fonts,
                        lbl,
                        rx + kw * 0.5,
                        ry + kh * 0.60,
                        if lbl.len() == 1 { 24.0 } else { 15.5 },
                        true,
                        if *lbl == "OK" { th.ok } else if *lbl == "DEL" { th.danger } else { th.text },
                    );
                }
            }
            LockMode::Pattern => {
                // Connecting lines
                let line_col = if self.is_error { th.danger } else { th.accent };
                for pair in self.pattern_nodes.windows(2) {
                    let (x1, y1) = Self::pattern_node_center(pair[0], w, h);
                    let (x2, y2) = Self::pattern_node_center(pair[1], w, h);
                    c.draw_line(x1, y1, x2, y2, 4.5, line_col);
                }
                if self.dragging {
                    if let Some(&last) = self.pattern_nodes.last() {
                        let (x1, y1) = Self::pattern_node_center(last, w, h);
                        c.draw_line(x1, y1, self.drag_pt.0, self.drag_pt.1, 3.0, Rgba(line_col.0, line_col.1, line_col.2, 160));
                    }
                }
                // 3x3 nodes
                for idx in 0..9 {
                    let (nx, ny) = Self::pattern_node_center(idx, w, h);
                    let hit = self.pattern_nodes.contains(&idx);
                    c.fill_circle(
                        nx,
                        ny,
                        if hit { 22.0 } else { 16.0 },
                        if hit { th.accent_dim } else { th.surface },
                    );
                    c.stroke_circle(
                        nx,
                        ny,
                        if hit { 22.0 } else { 16.0 },
                        if hit { 2.5 } else { 1.5 },
                        if hit { line_col } else { th.border },
                    );
                    c.fill_circle(nx, ny, if hit { 8.0 } else { 5.0 }, if hit { line_col } else { th.muted });
                }
                c.draw_text_centered(
                    fonts,
                    "Drag across 4+ dots (or press 1-9 + OK)",
                    w * 0.5,
                    h - 28.0,
                    11.5,
                    false,
                    th.muted,
                );
            }
            LockMode::Dpad => {
                // Masked arrow sequence pills
                let pill_y = msg_y + 24.0;
                let shown: String = self
                    .buf
                    .chars()
                    .map(|ch| {
                        if matches!(self.purpose, LockPurpose::Unlock) {
                            '•'
                        } else {
                            match ch {
                                'U' => '^',
                                'D' => 'v',
                                'L' => '<',
                                _ => '>',
                            }
                        }
                    })
                    .collect();
                c.fill_rrect(40.0, pill_y, w - 80.0, 44.0, th.radius, th.surface);
                c.stroke_rrect(40.0, pill_y, w - 80.0, 44.0, th.radius, th.border_w, th.accent);
                c.draw_text_centered(
                    fonts,
                    if shown.is_empty() { "Press D-Pad arrows..." } else { &shown },
                    w * 0.5,
                    pill_y + 29.0,
                    if shown.is_empty() { 14.0 } else { 24.0 },
                    true,
                    if shown.is_empty() { th.muted } else { th.accent },
                );

                // Visual D-Pad buttons
                let cx = w * 0.5;
                let cy = (h * 0.56).max(310.0);
                let bs = 68.0;
                let btns = [
                    ("UP", cx - bs * 0.5, cy - bs - 18.0),
                    ("DN", cx - bs * 0.5, cy + 18.0),
                    ("LT", cx - bs * 1.5 - 14.0, cy - bs * 0.5),
                    ("RT", cx + bs * 0.5 + 14.0, cy - bs * 0.5),
                ];
                for (lbl, bx, by) in btns {
                    c.fill_rrect(bx, by, bs, bs, th.radius, th.surface_hi);
                    c.stroke_rrect(bx, by, bs, bs, th.radius, th.border_w, th.border);
                    c.draw_text_centered(fonts, lbl, bx + bs * 0.5, by + bs * 0.58, 16.0, true, th.text);
                }

                let foot_y = h - 76.0;
                let fw = (w - 44.0) * 0.5;
                c.fill_rrect(16.0, foot_y, fw, 52.0, th.radius, th.danger_dim);
                c.stroke_rrect(16.0, foot_y, fw, 52.0, th.radius, 1.5, th.danger);
                c.draw_text_centered(fonts, "DEL", 16.0 + fw * 0.5, foot_y + 32.0, 15.0, true, th.danger);

                c.fill_rrect(28.0 + fw, foot_y, fw, 52.0, th.radius, th.ok_dim);
                c.stroke_rrect(28.0 + fw, foot_y, fw, 52.0, th.radius, 1.5, th.ok);
                c.draw_text_centered(fonts, "OK", 28.0 + fw * 1.5, foot_y + 32.0, 15.0, true, th.ok);
            }
            LockMode::Off => {}
        }
    }
}
