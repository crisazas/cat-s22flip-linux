use std::fs;
use crate::gfx::Rgba;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
    Amber,
    Matrix,
    Retro,
    Arctic,
    Crimson,
}

impl ThemeId {
    pub const ALL: [ThemeId; 5] = [
        ThemeId::Amber,
        ThemeId::Matrix,
        ThemeId::Retro,
        ThemeId::Arctic,
        ThemeId::Crimson,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeId::Amber => "amber",
            ThemeId::Matrix => "matrix",
            ThemeId::Retro => "retro",
            ThemeId::Arctic => "arctic",
            ThemeId::Crimson => "crimson",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Amber => "Rugged Amber",
            ThemeId::Matrix => "Matrix Terminal",
            ThemeId::Retro => "Classic LCD",
            ThemeId::Arctic => "Arctic Ice",
            ThemeId::Crimson => "Tactical Red",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ThemeId::Amber => "Industrial dark slate & warm gold",
            ThemeId::Matrix => "Deep black, neon green & digital rain",
            ThemeId::Retro => "Monochrome olive backlit retro LCD",
            ThemeId::Arctic => "Midnight navy & crisp glacier cyan",
            ThemeId::Crimson => "Stealth night-vision dark crimson",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "matrix" => ThemeId::Matrix,
            "retro" | "lcd" | "classic" => ThemeId::Retro,
            "arctic" | "ice" | "nord" => ThemeId::Arctic,
            "crimson" | "red" | "stealth" => ThemeId::Crimson,
            _ => ThemeId::Amber,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverStyle {
    Digital,
    Retro,
    Minimal,
    Info,
}

impl CoverStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            CoverStyle::Digital => "digital",
            CoverStyle::Retro => "retro",
            CoverStyle::Minimal => "minimal",
            CoverStyle::Info => "info",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CoverStyle::Digital => "Digital",
            CoverStyle::Retro => "Retro LCD",
            CoverStyle::Minimal => "Minimal",
            CoverStyle::Info => "Info HUD",
        }
    }

    pub fn next(self) -> Self {
        match self {
            CoverStyle::Digital => CoverStyle::Retro,
            CoverStyle::Retro => CoverStyle::Minimal,
            CoverStyle::Minimal => CoverStyle::Info,
            CoverStyle::Info => CoverStyle::Digital,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "retro" => CoverStyle::Retro,
            "minimal" => CoverStyle::Minimal,
            "info" => CoverStyle::Info,
            _ => CoverStyle::Digital,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverTheme {
    Follow,
    Fixed(ThemeId),
}

impl CoverTheme {
    pub fn as_str(self) -> &'static str {
        match self {
            CoverTheme::Follow => "follow",
            CoverTheme::Fixed(id) => id.as_str(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CoverTheme::Follow => "Follow Main",
            CoverTheme::Fixed(id) => id.label(),
        }
    }

    pub fn next(self) -> Self {
        match self {
            CoverTheme::Follow => CoverTheme::Fixed(ThemeId::Amber),
            CoverTheme::Fixed(ThemeId::Amber) => CoverTheme::Fixed(ThemeId::Matrix),
            CoverTheme::Fixed(ThemeId::Matrix) => CoverTheme::Fixed(ThemeId::Retro),
            CoverTheme::Fixed(ThemeId::Retro) => CoverTheme::Fixed(ThemeId::Arctic),
            CoverTheme::Fixed(ThemeId::Arctic) => CoverTheme::Fixed(ThemeId::Crimson),
            CoverTheme::Fixed(ThemeId::Crimson) => CoverTheme::Follow,
        }
    }

    pub fn from_str(s: &str) -> Self {
        let low = s.trim().to_ascii_lowercase();
        if low.is_empty() || low == "follow" {
            CoverTheme::Follow
        } else {
            CoverTheme::Fixed(ThemeId::from_str(&low))
        }
    }

    pub fn resolve(self, main: ThemeId) -> ThemeId {
        match self {
            CoverTheme::Follow => main,
            CoverTheme::Fixed(id) => id,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    #[allow(dead_code)]
    pub id: ThemeId,
    pub bg: Rgba,
    pub bar_bg: Rgba,
    pub surface: Rgba,
    pub surface_hi: Rgba,
    pub border: Rgba,
    pub accent: Rgba,
    pub accent_dim: Rgba,
    pub accent_fg: Rgba,
    pub ok: Rgba,
    pub ok_dim: Rgba,
    pub info: Rgba,
    pub info_dim: Rgba,
    pub purple: Rgba,
    pub danger: Rgba,
    pub danger_dim: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub radius: f32,
    pub radius_sm: f32,
    pub border_w: f32,
    pub is_light: bool,
    pub matrix_rain: bool,
}

impl Theme {
    pub fn from_id(id: ThemeId) -> Self {
        match id {
            ThemeId::Amber => Self {
                id,
                bg: Rgba(11, 15, 23, 255),
                bar_bg: Rgba(13, 17, 25, 255),
                surface: Rgba(21, 28, 40, 255),
                surface_hi: Rgba(31, 41, 58, 255),
                border: Rgba(45, 58, 78, 255),
                accent: Rgba(255, 179, 0, 255),
                accent_dim: Rgba(64, 46, 12, 255),
                accent_fg: Rgba(11, 15, 23, 255),
                ok: Rgba(34, 197, 94, 255),
                ok_dim: Rgba(20, 48, 32, 255),
                info: Rgba(56, 189, 248, 255),
                info_dim: Rgba(18, 42, 62, 255),
                purple: Rgba(167, 139, 250, 255),
                danger: Rgba(239, 68, 68, 255),
                danger_dim: Rgba(64, 22, 26, 255),
                text: Rgba(244, 247, 252, 255),
                muted: Rgba(148, 163, 184, 255),
                radius: 14.0,
                radius_sm: 8.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Matrix => Self {
                id,
                bg: Rgba(3, 8, 4, 255),
                bar_bg: Rgba(4, 12, 6, 255),
                surface: Rgba(8, 22, 11, 232),
                surface_hi: Rgba(14, 38, 19, 245),
                border: Rgba(22, 92, 42, 255),
                accent: Rgba(0, 255, 65, 255),
                accent_dim: Rgba(8, 52, 20, 255),
                accent_fg: Rgba(3, 10, 4, 255),
                ok: Rgba(0, 230, 118, 255),
                ok_dim: Rgba(6, 46, 24, 255),
                info: Rgba(74, 222, 128, 255),
                info_dim: Rgba(10, 44, 22, 255),
                purple: Rgba(134, 239, 172, 255),
                danger: Rgba(255, 72, 72, 255),
                danger_dim: Rgba(54, 14, 14, 255),
                text: Rgba(204, 255, 214, 255),
                muted: Rgba(82, 168, 106, 255),
                radius: 6.0,
                radius_sm: 4.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: true,
            },
            ThemeId::Retro => Self {
                id,
                bg: Rgba(155, 188, 15, 255),
                bar_bg: Rgba(139, 172, 15, 255),
                surface: Rgba(146, 180, 18, 255),
                surface_hi: Rgba(168, 201, 24, 255),
                border: Rgba(15, 56, 15, 255),
                accent: Rgba(15, 56, 15, 255),
                accent_dim: Rgba(122, 154, 18, 255),
                accent_fg: Rgba(168, 201, 24, 255),
                ok: Rgba(15, 56, 15, 255),
                ok_dim: Rgba(128, 162, 18, 255),
                info: Rgba(25, 72, 25, 255),
                info_dim: Rgba(128, 162, 18, 255),
                purple: Rgba(15, 56, 15, 255),
                danger: Rgba(15, 56, 15, 255),
                danger_dim: Rgba(118, 148, 16, 255),
                text: Rgba(15, 56, 15, 255),
                muted: Rgba(48, 98, 48, 255),
                radius: 4.0,
                radius_sm: 2.0,
                border_w: 2.0,
                is_light: true,
                matrix_rain: false,
            },
            ThemeId::Arctic => Self {
                id,
                bg: Rgba(9, 16, 28, 255),
                bar_bg: Rgba(12, 21, 36, 255),
                surface: Rgba(18, 30, 50, 255),
                surface_hi: Rgba(27, 45, 72, 255),
                border: Rgba(48, 76, 114, 255),
                accent: Rgba(56, 189, 248, 255),
                accent_dim: Rgba(16, 48, 76, 255),
                accent_fg: Rgba(9, 16, 28, 255),
                ok: Rgba(45, 212, 191, 255),
                ok_dim: Rgba(15, 52, 52, 255),
                info: Rgba(125, 211, 252, 255),
                info_dim: Rgba(20, 46, 74, 255),
                purple: Rgba(192, 132, 252, 255),
                danger: Rgba(248, 113, 113, 255),
                danger_dim: Rgba(66, 24, 34, 255),
                text: Rgba(238, 246, 255, 255),
                muted: Rgba(138, 168, 204, 255),
                radius: 14.0,
                radius_sm: 8.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Crimson => Self {
                id,
                bg: Rgba(11, 6, 8, 255),
                bar_bg: Rgba(16, 8, 11, 255),
                surface: Rgba(26, 13, 18, 255),
                surface_hi: Rgba(40, 20, 27, 255),
                border: Rgba(88, 34, 46, 255),
                accent: Rgba(255, 59, 48, 255),
                accent_dim: Rgba(74, 18, 22, 255),
                accent_fg: Rgba(255, 244, 244, 255),
                ok: Rgba(255, 149, 0, 255),
                ok_dim: Rgba(64, 36, 10, 255),
                info: Rgba(255, 105, 97, 255),
                info_dim: Rgba(64, 20, 26, 255),
                purple: Rgba(244, 114, 182, 255),
                danger: Rgba(255, 59, 48, 255),
                danger_dim: Rgba(74, 16, 20, 255),
                text: Rgba(255, 238, 240, 255),
                muted: Rgba(184, 126, 136, 255),
                radius: 10.0,
                radius_sm: 6.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub theme: ThemeId,
    pub clock_24h: bool,
    pub animations: bool,
    pub haptics: bool,
    pub large_text: bool,
    pub cover_theme: CoverTheme,
    pub cover_style: CoverStyle,
    pub cover_secs: u32,
    pub cover_cam_preview: bool,
    pub perf_mode: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeId::Amber,
            clock_24h: true,
            animations: true,
            haptics: true,
            large_text: false,
            cover_theme: CoverTheme::Follow,
            cover_style: CoverStyle::Digital,
            cover_secs: 8,
            cover_cam_preview: false,
            perf_mode: false,
        }
    }
}

impl Prefs {
    pub fn path() -> String {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        format!("{}/.config/cat-s22flip/prefs.conf", home)
    }

    pub fn load() -> Self {
        let mut p = Self::default();
        let Ok(raw) = fs::read_to_string(Self::path()) else {
            return p;
        };
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "theme" => p.theme = ThemeId::from_str(v),
                    "clock_24h" => p.clock_24h = v.trim() != "0" && v.trim() != "false",
                    "animations" => p.animations = v.trim() != "0" && v.trim() != "false",
                    "haptics" => p.haptics = v.trim() != "0" && v.trim() != "false",
                    "large_text" => p.large_text = v.trim() == "1" || v.trim() == "true",
                    "cover_theme" => p.cover_theme = CoverTheme::from_str(v),
                    "cover_style" => p.cover_style = CoverStyle::from_str(v),
                    "cover_secs" => {
                        if let Ok(s) = v.trim().parse::<u32>() {
                            p.cover_secs = s.clamp(3, 60);
                        }
                    }
                    "cover_cam_preview" => {
                        p.cover_cam_preview = v.trim() == "1" || v.trim() == "true"
                    }
                    "perf_mode" => p.perf_mode = v.trim() == "1" || v.trim() == "true",
                    _ => {}
                }
            }
        }
        p
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = fs::create_dir_all(dir);
        }
        let body = format!(
            "theme={}\nclock_24h={}\nanimations={}\nhaptics={}\nlarge_text={}\ncover_theme={}\ncover_style={}\ncover_secs={}\ncover_cam_preview={}\nperf_mode={}\n",
            self.theme.as_str(),
            if self.clock_24h { 1 } else { 0 },
            if self.animations { 1 } else { 0 },
            if self.haptics { 1 } else { 0 },
            if self.large_text { 1 } else { 0 },
            self.cover_theme.as_str(),
            self.cover_style.as_str(),
            self.cover_secs,
            if self.cover_cam_preview { 1 } else { 0 },
            if self.perf_mode { 1 } else { 0 },
        );
        let _ = fs::write(path, body);
    }

    pub fn theme_colors(&self) -> Theme {
        Theme::from_id(self.theme)
    }

    pub fn cover_theme_colors(&self) -> Theme {
        Theme::from_id(self.cover_theme.resolve(self.theme))
    }

    pub fn cycle_cover_secs(&mut self) {
        self.cover_secs = match self.cover_secs {
            0..=5 => 8,
            6..=10 => 15,
            11..=20 => 30,
            _ => 5,
        };
    }
}
