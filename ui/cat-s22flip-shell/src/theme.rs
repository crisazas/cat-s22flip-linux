use std::fs;
use std::process::{Command, Stdio};
use crate::gfx::Rgba;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Default,
    Modern,
    Mono,
    Serif,
}

impl FontStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            FontStyle::Default => "default",
            FontStyle::Modern => "modern",
            FontStyle::Mono => "mono",
            FontStyle::Serif => "serif",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FontStyle::Default => "DejaVu Sans",
            FontStyle::Modern => "Adwaita Sans",
            FontStyle::Mono => "Mono Tech",
            FontStyle::Serif => "Classic Serif",
        }
    }

    pub fn dunst_name(self) -> &'static str {
        match self {
            FontStyle::Default => "DejaVu Sans Bold",
            FontStyle::Modern => "Adwaita Sans Bold",
            FontStyle::Mono => "DejaVu Sans Mono Bold",
            FontStyle::Serif => "DejaVu Serif Bold",
        }
    }

    pub fn next(self) -> Self {
        match self {
            FontStyle::Default => FontStyle::Modern,
            FontStyle::Modern => FontStyle::Mono,
            FontStyle::Mono => FontStyle::Serif,
            FontStyle::Serif => FontStyle::Default,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "modern" | "adwaita" => FontStyle::Modern,
            "mono" | "monospace" => FontStyle::Mono,
            "serif" | "classic" => FontStyle::Serif,
            _ => FontStyle::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
    Amber,
    Matrix,
    Retro,
    Arctic,
    Crimson,
    Synthwave,
    Forest,
    Paper,
    Mono,
    Nokia3310,
    OledCyan,
    Cyberpunk,
    GameBoy,
    Solarized,
    Sakura,
    CatYellow,
    Gruvbox,
    Dracula,
    Nord,
    Espresso,
    Sunset,
}

impl ThemeId {
    pub const ALL: [ThemeId; 21] = [
        ThemeId::Amber,
        ThemeId::CatYellow,
        ThemeId::Matrix,
        ThemeId::Retro,
        ThemeId::Arctic,
        ThemeId::Nord,
        ThemeId::Crimson,
        ThemeId::Synthwave,
        ThemeId::Dracula,
        ThemeId::Forest,
        ThemeId::Paper,
        ThemeId::Mono,
        ThemeId::Nokia3310,
        ThemeId::OledCyan,
        ThemeId::Cyberpunk,
        ThemeId::GameBoy,
        ThemeId::Solarized,
        ThemeId::Gruvbox,
        ThemeId::Sakura,
        ThemeId::Espresso,
        ThemeId::Sunset,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeId::Amber => "amber",
            ThemeId::Matrix => "matrix",
            ThemeId::Retro => "retro",
            ThemeId::Arctic => "arctic",
            ThemeId::Crimson => "crimson",
            ThemeId::Synthwave => "synthwave",
            ThemeId::Forest => "forest",
            ThemeId::Paper => "paper",
            ThemeId::Mono => "mono",
            ThemeId::Nokia3310 => "nokia3310",
            ThemeId::OledCyan => "oledcyan",
            ThemeId::Cyberpunk => "cyberpunk",
            ThemeId::GameBoy => "gameboy",
            ThemeId::Solarized => "solarized",
            ThemeId::Sakura => "sakura",
            ThemeId::CatYellow => "catyellow",
            ThemeId::Gruvbox => "gruvbox",
            ThemeId::Dracula => "dracula",
            ThemeId::Nord => "nord",
            ThemeId::Espresso => "espresso",
            ThemeId::Sunset => "sunset",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Amber => "Rugged Amber",
            ThemeId::Matrix => "Matrix Terminal",
            ThemeId::Retro => "Classic LCD",
            ThemeId::Arctic => "Arctic Ice",
            ThemeId::Crimson => "Tactical Red",
            ThemeId::Synthwave => "Cyber Vapor",
            ThemeId::Forest => "Emerald Pine",
            ThemeId::Paper => "Daylight Paper",
            ThemeId::Mono => "OLED Minimal",
            ThemeId::Nokia3310 => "Nokia 3310",
            ThemeId::OledCyan => "OLED Cyan",
            ThemeId::Cyberpunk => "Cyberpunk 2077",
            ThemeId::GameBoy => "GameBoy DMG",
            ThemeId::Solarized => "Solarized Dark",
            ThemeId::Sakura => "Sunset Sakura",
            ThemeId::CatYellow => "CAT Industrial",
            ThemeId::Gruvbox => "Gruvbox Retro",
            ThemeId::Dracula => "Dracula Night",
            ThemeId::Nord => "Nordic Frost",
            ThemeId::Espresso => "Warm Espresso",
            ThemeId::Sunset => "Desert Sunset",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ThemeId::Amber => "Industrial dark slate & warm gold",
            ThemeId::Matrix => "Deep black, neon green & digital rain",
            ThemeId::Retro => "Monochrome olive backlit retro LCD",
            ThemeId::Arctic => "Midnight navy & crisp glacier cyan",
            ThemeId::Crimson => "Stealth night-vision dark crimson",
            ThemeId::Synthwave => "Deep indigo, neon magenta & electric cyan",
            ThemeId::Forest => "Dark pine slate & fresh mint emerald",
            ThemeId::Paper => "High-contrast light mode for outdoors",
            ThemeId::Mono => "Pure black & crisp monochrome white",
            ThemeId::Nokia3310 => "Iconic 2000s green-olive brick LCD",
            ThemeId::OledCyan => "Pitch black & electric turquoise glow",
            ThemeId::Cyberpunk => "Night City neon yellow & hot magenta",
            ThemeId::GameBoy => "Original 4-shade DMG-01 handheld green",
            ThemeId::Solarized => "Classic developer teal & warm amber",
            ThemeId::Sakura => "Warm plum night & cherry blossom pink",
            ThemeId::CatYellow => "High-vis CAT safety yellow & gunmetal",
            ThemeId::Gruvbox => "Warm vintage brown, burnt orange & gold",
            ThemeId::Dracula => "Midnight violet, neon orchid & mint",
            ThemeId::Nord => "Calm polar blue-grey & arctic frost",
            ThemeId::Espresso => "Deep coffee roast & warm caramel cream",
            ThemeId::Sunset => "Warm dusk violet, terracotta & coral",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "matrix" => ThemeId::Matrix,
            "retro" | "lcd" | "classic" => ThemeId::Retro,
            "arctic" | "ice" => ThemeId::Arctic,
            "crimson" | "red" | "stealth" => ThemeId::Crimson,
            "synthwave" | "vapor" | "cyber" => ThemeId::Synthwave,
            "forest" | "emerald" | "pine" => ThemeId::Forest,
            "paper" | "light" | "daylight" => ThemeId::Paper,
            "mono" | "oled" | "minimal" => ThemeId::Mono,
            "nokia3310" | "nokia" => ThemeId::Nokia3310,
            "oledcyan" | "cyan" => ThemeId::OledCyan,
            "cyberpunk" | "2077" => ThemeId::Cyberpunk,
            "gameboy" | "dmg" => ThemeId::GameBoy,
            "solarized" => ThemeId::Solarized,
            "sakura" | "pink" => ThemeId::Sakura,
            "catyellow" | "cat" | "industrial" => ThemeId::CatYellow,
            "gruvbox" => ThemeId::Gruvbox,
            "dracula" => ThemeId::Dracula,
            "nord" | "nordic" => ThemeId::Nord,
            "espresso" | "coffee" => ThemeId::Espresso,
            "sunset" | "desert" => ThemeId::Sunset,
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
            CoverTheme::Fixed(ThemeId::Crimson) => CoverTheme::Fixed(ThemeId::Synthwave),
            CoverTheme::Fixed(ThemeId::Synthwave) => CoverTheme::Fixed(ThemeId::Forest),
            CoverTheme::Fixed(ThemeId::Forest) => CoverTheme::Fixed(ThemeId::Paper),
            CoverTheme::Fixed(ThemeId::Paper) => CoverTheme::Fixed(ThemeId::Mono),
            CoverTheme::Fixed(ThemeId::Mono) => CoverTheme::Fixed(ThemeId::Nokia3310),
            CoverTheme::Fixed(ThemeId::Nokia3310) => CoverTheme::Fixed(ThemeId::OledCyan),
            CoverTheme::Fixed(ThemeId::OledCyan) => CoverTheme::Fixed(ThemeId::Cyberpunk),
            CoverTheme::Fixed(ThemeId::Cyberpunk) => CoverTheme::Fixed(ThemeId::GameBoy),
            CoverTheme::Fixed(ThemeId::GameBoy) => CoverTheme::Fixed(ThemeId::Solarized),
            CoverTheme::Fixed(ThemeId::Solarized) => CoverTheme::Fixed(ThemeId::Sakura),
            CoverTheme::Fixed(ThemeId::Sakura) => CoverTheme::Fixed(ThemeId::CatYellow),
            CoverTheme::Fixed(ThemeId::CatYellow) => CoverTheme::Fixed(ThemeId::Gruvbox),
            CoverTheme::Fixed(ThemeId::Gruvbox) => CoverTheme::Fixed(ThemeId::Dracula),
            CoverTheme::Fixed(ThemeId::Dracula) => CoverTheme::Fixed(ThemeId::Nord),
            CoverTheme::Fixed(ThemeId::Nord) => CoverTheme::Fixed(ThemeId::Espresso),
            CoverTheme::Fixed(ThemeId::Espresso) => CoverTheme::Fixed(ThemeId::Sunset),
            CoverTheme::Fixed(ThemeId::Sunset) => CoverTheme::Follow,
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
            ThemeId::Synthwave => Self {
                id,
                bg: Rgba(15, 10, 30, 255),
                bar_bg: Rgba(20, 12, 40, 255),
                surface: Rgba(28, 18, 54, 255),
                surface_hi: Rgba(42, 26, 78, 255),
                border: Rgba(92, 46, 148, 255),
                accent: Rgba(255, 64, 180, 255),
                accent_dim: Rgba(78, 20, 62, 255),
                accent_fg: Rgba(255, 245, 252, 255),
                ok: Rgba(0, 240, 208, 255),
                ok_dim: Rgba(12, 56, 62, 255),
                info: Rgba(56, 212, 255, 255),
                info_dim: Rgba(18, 48, 76, 255),
                purple: Rgba(196, 128, 255, 255),
                danger: Rgba(255, 82, 108, 255),
                danger_dim: Rgba(74, 20, 36, 255),
                text: Rgba(248, 238, 255, 255),
                muted: Rgba(168, 138, 206, 255),
                radius: 12.0,
                radius_sm: 7.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Forest => Self {
                id,
                bg: Rgba(10, 18, 15, 255),
                bar_bg: Rgba(13, 24, 20, 255),
                surface: Rgba(20, 34, 28, 255),
                surface_hi: Rgba(28, 48, 40, 255),
                border: Rgba(48, 86, 70, 255),
                accent: Rgba(52, 211, 153, 255),
                accent_dim: Rgba(16, 60, 44, 255),
                accent_fg: Rgba(8, 20, 14, 255),
                ok: Rgba(110, 231, 183, 255),
                ok_dim: Rgba(18, 56, 44, 255),
                info: Rgba(251, 191, 36, 255),
                info_dim: Rgba(60, 46, 14, 255),
                purple: Rgba(167, 243, 208, 255),
                danger: Rgba(248, 113, 113, 255),
                danger_dim: Rgba(66, 24, 26, 255),
                text: Rgba(236, 250, 244, 255),
                muted: Rgba(132, 174, 156, 255),
                radius: 14.0,
                radius_sm: 8.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Paper => Self {
                id,
                bg: Rgba(242, 244, 248, 255),
                bar_bg: Rgba(230, 234, 242, 255),
                surface: Rgba(255, 255, 255, 255),
                surface_hi: Rgba(226, 232, 242, 255),
                border: Rgba(180, 190, 206, 255),
                accent: Rgba(217, 119, 6, 255),
                accent_dim: Rgba(254, 243, 199, 255),
                accent_fg: Rgba(255, 255, 255, 255),
                ok: Rgba(22, 163, 74, 255),
                ok_dim: Rgba(220, 252, 231, 255),
                info: Rgba(2, 132, 199, 255),
                info_dim: Rgba(224, 242, 254, 255),
                purple: Rgba(124, 58, 237, 255),
                danger: Rgba(220, 38, 38, 255),
                danger_dim: Rgba(254, 226, 226, 255),
                text: Rgba(17, 24, 39, 255),
                muted: Rgba(92, 104, 122, 255),
                radius: 12.0,
                radius_sm: 7.0,
                border_w: 1.5,
                is_light: true,
                matrix_rain: false,
            },
            ThemeId::Mono => Self {
                id,
                bg: Rgba(0, 0, 0, 255),
                bar_bg: Rgba(8, 8, 8, 255),
                surface: Rgba(16, 16, 16, 255),
                surface_hi: Rgba(34, 34, 34, 255),
                border: Rgba(84, 84, 84, 255),
                accent: Rgba(255, 255, 255, 255),
                accent_dim: Rgba(42, 42, 42, 255),
                accent_fg: Rgba(0, 0, 0, 255),
                ok: Rgba(220, 220, 220, 255),
                ok_dim: Rgba(36, 36, 36, 255),
                info: Rgba(200, 200, 200, 255),
                info_dim: Rgba(36, 36, 36, 255),
                purple: Rgba(210, 210, 210, 255),
                danger: Rgba(255, 92, 92, 255),
                danger_dim: Rgba(60, 18, 18, 255),
                text: Rgba(255, 255, 255, 255),
                muted: Rgba(150, 150, 150, 255),
                radius: 8.0,
                radius_sm: 4.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Nokia3310 => Self {
                id,
                bg: Rgba(139, 172, 112, 255),
                bar_bg: Rgba(122, 155, 96, 255),
                surface: Rgba(150, 184, 122, 255),
                surface_hi: Rgba(126, 160, 100, 255),
                border: Rgba(42, 62, 30, 255),
                accent: Rgba(24, 38, 16, 255),
                accent_dim: Rgba(114, 146, 88, 255),
                accent_fg: Rgba(162, 196, 134, 255),
                ok: Rgba(24, 52, 18, 255),
                ok_dim: Rgba(122, 156, 98, 255),
                info: Rgba(34, 58, 26, 255),
                info_dim: Rgba(126, 160, 100, 255),
                purple: Rgba(38, 56, 30, 255),
                danger: Rgba(128, 26, 20, 255),
                danger_dim: Rgba(156, 140, 112, 255),
                text: Rgba(20, 32, 14, 255),
                muted: Rgba(52, 74, 38, 255),
                radius: 3.0,
                radius_sm: 2.0,
                border_w: 2.0,
                is_light: true,
                matrix_rain: false,
            },
            ThemeId::OledCyan => Self {
                id,
                bg: Rgba(0, 0, 0, 255),
                bar_bg: Rgba(4, 10, 14, 255),
                surface: Rgba(8, 18, 24, 255),
                surface_hi: Rgba(14, 30, 40, 255),
                border: Rgba(22, 78, 98, 255),
                accent: Rgba(0, 229, 255, 255),
                accent_dim: Rgba(8, 48, 58, 255),
                accent_fg: Rgba(0, 10, 14, 255),
                ok: Rgba(0, 230, 150, 255),
                ok_dim: Rgba(6, 46, 34, 255),
                info: Rgba(100, 240, 255, 255),
                info_dim: Rgba(8, 44, 56, 255),
                purple: Rgba(140, 190, 255, 255),
                danger: Rgba(255, 72, 92, 255),
                danger_dim: Rgba(58, 14, 22, 255),
                text: Rgba(236, 252, 255, 255),
                muted: Rgba(110, 168, 186, 255),
                radius: 12.0,
                radius_sm: 7.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Cyberpunk => Self {
                id,
                bg: Rgba(13, 8, 24, 255),
                bar_bg: Rgba(18, 10, 32, 255),
                surface: Rgba(26, 16, 44, 255),
                surface_hi: Rgba(42, 24, 68, 255),
                border: Rgba(110, 42, 130, 255),
                accent: Rgba(252, 238, 10, 255),
                accent_dim: Rgba(74, 66, 14, 255),
                accent_fg: Rgba(14, 8, 22, 255),
                ok: Rgba(0, 240, 210, 255),
                ok_dim: Rgba(10, 56, 54, 255),
                info: Rgba(255, 42, 133, 255),
                info_dim: Rgba(74, 16, 46, 255),
                purple: Rgba(196, 112, 255, 255),
                danger: Rgba(255, 56, 86, 255),
                danger_dim: Rgba(72, 16, 28, 255),
                text: Rgba(250, 246, 255, 255),
                muted: Rgba(178, 152, 206, 255),
                radius: 6.0,
                radius_sm: 3.0,
                border_w: 2.0,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::GameBoy => Self {
                id,
                bg: Rgba(155, 188, 15, 255),
                bar_bg: Rgba(139, 172, 15, 255),
                surface: Rgba(148, 182, 15, 255),
                surface_hi: Rgba(124, 158, 15, 255),
                border: Rgba(48, 98, 48, 255),
                accent: Rgba(15, 56, 15, 255),
                accent_dim: Rgba(112, 148, 20, 255),
                accent_fg: Rgba(168, 202, 24, 255),
                ok: Rgba(15, 56, 15, 255),
                ok_dim: Rgba(124, 158, 15, 255),
                info: Rgba(48, 98, 48, 255),
                info_dim: Rgba(124, 158, 15, 255),
                purple: Rgba(48, 98, 48, 255),
                danger: Rgba(120, 32, 16, 255),
                danger_dim: Rgba(148, 152, 34, 255),
                text: Rgba(15, 56, 15, 255),
                muted: Rgba(48, 98, 48, 255),
                radius: 2.0,
                radius_sm: 2.0,
                border_w: 2.0,
                is_light: true,
                matrix_rain: false,
            },
            ThemeId::Solarized => Self {
                id,
                bg: Rgba(0, 43, 54, 255),
                bar_bg: Rgba(4, 36, 46, 255),
                surface: Rgba(7, 54, 66, 255),
                surface_hi: Rgba(16, 72, 86, 255),
                border: Rgba(42, 100, 114, 255),
                accent: Rgba(38, 139, 210, 255),
                accent_dim: Rgba(14, 58, 84, 255),
                accent_fg: Rgba(253, 246, 227, 255),
                ok: Rgba(133, 153, 0, 255),
                ok_dim: Rgba(38, 64, 24, 255),
                info: Rgba(42, 161, 152, 255),
                info_dim: Rgba(14, 66, 68, 255),
                purple: Rgba(181, 137, 0, 255),
                danger: Rgba(220, 50, 47, 255),
                danger_dim: Rgba(78, 30, 34, 255),
                text: Rgba(238, 232, 213, 255),
                muted: Rgba(131, 148, 150, 255),
                radius: 12.0,
                radius_sm: 7.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Sakura => Self {
                id,
                bg: Rgba(24, 14, 24, 255),
                bar_bg: Rgba(30, 18, 30, 255),
                surface: Rgba(40, 24, 40, 255),
                surface_hi: Rgba(58, 34, 58, 255),
                border: Rgba(108, 62, 102, 255),
                accent: Rgba(255, 126, 182, 255),
                accent_dim: Rgba(88, 34, 64, 255),
                accent_fg: Rgba(24, 12, 22, 255),
                ok: Rgba(124, 236, 178, 255),
                ok_dim: Rgba(28, 66, 48, 255),
                info: Rgba(255, 180, 130, 255),
                info_dim: Rgba(80, 46, 30, 255),
                purple: Rgba(214, 156, 255, 255),
                danger: Rgba(255, 86, 108, 255),
                danger_dim: Rgba(78, 22, 34, 255),
                text: Rgba(255, 242, 248, 255),
                muted: Rgba(196, 154, 180, 255),
                radius: 16.0,
                radius_sm: 9.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::CatYellow => Self {
                id,
                bg: Rgba(14, 15, 16, 255),
                bar_bg: Rgba(18, 19, 20, 255),
                surface: Rgba(28, 30, 33, 255),
                surface_hi: Rgba(42, 45, 50, 255),
                border: Rgba(74, 72, 54, 255),
                accent: Rgba(255, 205, 17, 255),
                accent_dim: Rgba(74, 60, 12, 255),
                accent_fg: Rgba(14, 14, 14, 255),
                ok: Rgba(74, 222, 128, 255),
                ok_dim: Rgba(20, 56, 36, 255),
                info: Rgba(96, 180, 255, 255),
                info_dim: Rgba(22, 48, 76, 255),
                purple: Rgba(192, 148, 255, 255),
                danger: Rgba(248, 86, 86, 255),
                danger_dim: Rgba(72, 22, 22, 255),
                text: Rgba(248, 248, 244, 255),
                muted: Rgba(168, 168, 156, 255),
                radius: 8.0,
                radius_sm: 5.0,
                border_w: 2.0,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Gruvbox => Self {
                id,
                bg: Rgba(29, 32, 33, 255),
                bar_bg: Rgba(36, 34, 32, 255),
                surface: Rgba(40, 40, 40, 255),
                surface_hi: Rgba(60, 56, 54, 255),
                border: Rgba(92, 82, 74, 255),
                accent: Rgba(254, 128, 25, 255),
                accent_dim: Rgba(80, 44, 18, 255),
                accent_fg: Rgba(24, 20, 18, 255),
                ok: Rgba(184, 187, 38, 255),
                ok_dim: Rgba(56, 58, 20, 255),
                info: Rgba(131, 165, 152, 255),
                info_dim: Rgba(40, 56, 52, 255),
                purple: Rgba(211, 134, 155, 255),
                danger: Rgba(251, 73, 52, 255),
                danger_dim: Rgba(82, 26, 20, 255),
                text: Rgba(235, 219, 178, 255),
                muted: Rgba(168, 153, 132, 255),
                radius: 10.0,
                radius_sm: 6.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Dracula => Self {
                id,
                bg: Rgba(24, 25, 36, 255),
                bar_bg: Rgba(30, 31, 44, 255),
                surface: Rgba(40, 42, 54, 255),
                surface_hi: Rgba(56, 59, 78, 255),
                border: Rgba(88, 92, 126, 255),
                accent: Rgba(189, 147, 249, 255),
                accent_dim: Rgba(64, 48, 92, 255),
                accent_fg: Rgba(20, 20, 30, 255),
                ok: Rgba(80, 250, 123, 255),
                ok_dim: Rgba(24, 72, 42, 255),
                info: Rgba(139, 233, 253, 255),
                info_dim: Rgba(32, 66, 82, 255),
                purple: Rgba(255, 121, 198, 255),
                danger: Rgba(255, 85, 85, 255),
                danger_dim: Rgba(80, 26, 30, 255),
                text: Rgba(248, 248, 242, 255),
                muted: Rgba(158, 166, 200, 255),
                radius: 14.0,
                radius_sm: 8.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Nord => Self {
                id,
                bg: Rgba(36, 42, 54, 255),
                bar_bg: Rgba(40, 46, 59, 255),
                surface: Rgba(46, 52, 64, 255),
                surface_hi: Rgba(59, 66, 82, 255),
                border: Rgba(76, 86, 106, 255),
                accent: Rgba(136, 192, 208, 255),
                accent_dim: Rgba(44, 68, 80, 255),
                accent_fg: Rgba(24, 30, 40, 255),
                ok: Rgba(163, 190, 140, 255),
                ok_dim: Rgba(48, 64, 48, 255),
                info: Rgba(129, 161, 193, 255),
                info_dim: Rgba(44, 58, 76, 255),
                purple: Rgba(180, 142, 173, 255),
                danger: Rgba(191, 97, 106, 255),
                danger_dim: Rgba(74, 38, 44, 255),
                text: Rgba(236, 239, 244, 255),
                muted: Rgba(168, 178, 196, 255),
                radius: 12.0,
                radius_sm: 7.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Espresso => Self {
                id,
                bg: Rgba(24, 18, 15, 255),
                bar_bg: Rgba(30, 22, 18, 255),
                surface: Rgba(42, 31, 25, 255),
                surface_hi: Rgba(58, 43, 35, 255),
                border: Rgba(96, 74, 60, 255),
                accent: Rgba(236, 177, 118, 255),
                accent_dim: Rgba(78, 52, 32, 255),
                accent_fg: Rgba(24, 16, 12, 255),
                ok: Rgba(148, 206, 132, 255),
                ok_dim: Rgba(42, 62, 38, 255),
                info: Rgba(158, 196, 214, 255),
                info_dim: Rgba(42, 58, 66, 255),
                purple: Rgba(210, 156, 188, 255),
                danger: Rgba(232, 104, 92, 255),
                danger_dim: Rgba(76, 32, 28, 255),
                text: Rgba(248, 238, 226, 255),
                muted: Rgba(182, 158, 138, 255),
                radius: 14.0,
                radius_sm: 8.0,
                border_w: 1.5,
                is_light: false,
                matrix_rain: false,
            },
            ThemeId::Sunset => Self {
                id,
                bg: Rgba(26, 16, 28, 255),
                bar_bg: Rgba(32, 20, 34, 255),
                surface: Rgba(46, 28, 46, 255),
                surface_hi: Rgba(66, 38, 60, 255),
                border: Rgba(114, 64, 88, 255),
                accent: Rgba(255, 128, 92, 255),
                accent_dim: Rgba(92, 42, 36, 255),
                accent_fg: Rgba(24, 12, 18, 255),
                ok: Rgba(126, 224, 168, 255),
                ok_dim: Rgba(32, 66, 48, 255),
                info: Rgba(255, 198, 108, 255),
                info_dim: Rgba(86, 62, 32, 255),
                purple: Rgba(224, 136, 255, 255),
                danger: Rgba(255, 76, 104, 255),
                danger_dim: Rgba(88, 24, 38, 255),
                text: Rgba(255, 242, 238, 255),
                muted: Rgba(202, 158, 168, 255),
                radius: 15.0,
                radius_sm: 8.0,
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
    pub text_scale: u8,     // 0=Small, 1=Normal, 2=Large, 3=XL, 4=XXL
    pub ui_scale: u8,       // 0=Compact, 1=Normal, 2=Large, 3=XL, 4=XXL
    pub font_style: FontStyle,
    pub ui_sounds: bool,
    pub sharp_corners: bool,
    pub rotation: u8,       // 0=0°, 1=90°, 2=180°, 3=270°
    pub auto_rotate: bool,
    pub sound_profile: u8,  // 0=Ring, 1=Vibrate, 2=Silent
    pub cover_theme: CoverTheme,
    pub cover_style: CoverStyle,
    pub cover_secs: u32,
    pub cover_cam_preview: bool,
    pub perf_mode: bool,
    pub accent_override: u8, // 0=Theme, 1=Gold, 2=Cyan, 3=Mint, 4=Red, 5=Violet, 6=Coral
    pub bg_pattern: u8,      // 0=Solid, 1=Grid, 2=Dots, 3=Scanlines
    pub bold_borders: bool,
    pub home_grid: u8,          // 0=3x4, 1=3x3, 2=2x2, 3=1x1, 4=4x4
    pub icon_shape: u8,         // 0=Circle, 1=Squircle, 2=Square, 3=Hexagon, 4=Minimal
    pub icon_style: u8,         // 0=Glow, 1=Solid, 2=Outline, 3=Mono, 4=Glass
    pub home_scroll_horiz: bool, // false=Vertical scroll, true=Horizontal swipe
    pub anim_style: u8,         // 0=Smooth, 1=Snappy, 2=Spring, 3=Gentle, 4=Minimal, 5=Off
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeId::Amber,
            clock_24h: true,
            animations: true,
            haptics: true,
            large_text: false,
            text_scale: 1,
            ui_scale: 1,
            font_style: FontStyle::Default,
            ui_sounds: false,
            sharp_corners: false,
            rotation: 0,
            auto_rotate: true,
            sound_profile: 0,
            cover_theme: CoverTheme::Follow,
            cover_style: CoverStyle::Digital,
            cover_secs: 8,
            cover_cam_preview: false,
            perf_mode: false,
            accent_override: 0,
            bg_pattern: 0,
            bold_borders: false,
            home_grid: 0,
            icon_shape: 0,
            icon_style: 0,
            home_scroll_horiz: false,
            anim_style: 0,
        }
    }
}

fn hex_rgb(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

impl Prefs {
    pub fn path() -> String {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        format!("{}/.config/cat-s22flip/prefs.conf", home)
    }

    pub fn text_mult(&self) -> f32 {
        let base: f32 = match self.text_scale {
            0 => 0.88,
            2 => 1.16,
            3 => 1.32,
            4 => 1.50,
            _ => 1.00,
        };
        let ui: f32 = match self.ui_scale {
            0 => 0.94,
            2 => 1.08,
            3 => 1.16,
            4 => 1.24,
            _ => 1.00,
        };
        (base * ui).clamp(0.82, 1.65)
    }

    pub fn ui_icon_mult(&self) -> f32 {
        match self.ui_scale {
            0 => 0.90,
            2 => 1.14,
            3 => 1.26,
            4 => 1.40,
            _ => 1.00,
        }
    }

    pub fn text_scale_label(&self) -> &'static str {
        match self.text_scale {
            0 => "Small",
            2 => "Large",
            3 => "XL",
            4 => "XXL",
            _ => "Normal",
        }
    }

    pub fn ui_scale_label(&self) -> &'static str {
        match self.ui_scale {
            0 => "Compact",
            2 => "Large",
            3 => "XL",
            4 => "XXL",
            _ => "Normal",
        }
    }

    pub fn rotation_label(&self) -> &'static str {
        match self.rotation % 4 {
            1 => "90° L",
            2 => "180°",
            3 => "270° R",
            _ => "0°",
        }
    }

    pub fn sound_profile_label(&self) -> &'static str {
        match self.sound_profile % 3 {
            1 => "Vibrate",
            2 => "Silent",
            _ => "Ring",
        }
    }

    pub fn accent_override_label(&self) -> &'static str {
        match self.accent_override % 7 {
            1 => "Gold",
            2 => "Cyan",
            3 => "Mint",
            4 => "Crimson",
            5 => "Violet",
            6 => "Coral",
            _ => "Theme",
        }
    }

    pub fn bg_pattern_label(&self) -> &'static str {
        match self.bg_pattern % 4 {
            1 => "Grid",
            2 => "Dots",
            3 => "Scanline",
            _ => "Solid",
        }
    }

    pub fn home_grid_dims(&self) -> (usize, usize) {
        match self.home_grid % 5 {
            1 => (3, 3),
            2 => (2, 2),
            3 => (1, 1),
            4 => (4, 4),
            _ => (3, 4),
        }
    }

    pub fn home_grid_label(&self) -> &'static str {
        match self.home_grid % 5 {
            1 => "3x3",
            2 => "2x2",
            3 => "1x1",
            4 => "4x4",
            _ => "3x4",
        }
    }

    pub fn icon_shape_label(&self) -> &'static str {
        match self.icon_shape % 5 {
            1 => "Squircle",
            2 => "Square",
            3 => "Hexagon",
            4 => "Minimal",
            _ => "Circle",
        }
    }

    pub fn icon_style_label(&self) -> &'static str {
        match self.icon_style % 5 {
            1 => "Solid",
            2 => "Outline",
            3 => "Mono",
            4 => "Glass",
            _ => "Glow",
        }
    }

    pub fn anim_style_label(&self) -> &'static str {
        if !self.animations || self.anim_style == 5 {
            return "Off";
        }
        match self.anim_style % 6 {
            1 => "Snappy",
            2 => "Spring",
            3 => "Gentle",
            4 => "Minimal",
            _ => "Smooth",
        }
    }

    pub fn cycle_anim_style(&mut self) {
        let cur = if !self.animations { 5 } else { self.anim_style % 6 };
        let next = (cur + 1) % 6;
        self.anim_style = next;
        self.animations = next != 5;
    }

    pub fn load() -> Self {
        let mut p = Self::default();
        let Ok(raw) = fs::read_to_string(Self::path()) else {
            return p;
        };
        let mut has_text_scale = false;
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "theme" => p.theme = ThemeId::from_str(v),
                    "clock_24h" => p.clock_24h = v.trim() != "0" && v.trim() != "false",
                    "animations" => p.animations = v.trim() != "0" && v.trim() != "false",
                    "haptics" => p.haptics = v.trim() != "0" && v.trim() != "false",
                    "large_text" => p.large_text = v.trim() == "1" || v.trim() == "true",
                    "text_scale" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.text_scale = n.min(4);
                            has_text_scale = true;
                        }
                    }
                    "ui_scale" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.ui_scale = n.min(4);
                        }
                    }
                    "font_style" => p.font_style = FontStyle::from_str(v),
                    "ui_sounds" => p.ui_sounds = v.trim() == "1" || v.trim() == "true",
                    "sharp_corners" => p.sharp_corners = v.trim() == "1" || v.trim() == "true",
                    "rotation" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.rotation = n % 4;
                        }
                    }
                    "auto_rotate" => p.auto_rotate = v.trim() == "1" || v.trim() == "true",
                    "sound_profile" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.sound_profile = n % 3;
                        }
                    }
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
                    "accent_override" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.accent_override = n % 7;
                        }
                    }
                    "bg_pattern" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.bg_pattern = n % 4;
                        }
                    }
                    "bold_borders" => p.bold_borders = v.trim() == "1" || v.trim() == "true",
                    "home_grid" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.home_grid = n % 5;
                        }
                    }
                    "icon_shape" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.icon_shape = n % 5;
                        }
                    }
                    "icon_style" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.icon_style = n % 5;
                        }
                    }
                    "home_scroll_horiz" => {
                        p.home_scroll_horiz = v.trim() == "1" || v.trim() == "true"
                    }
                    "anim_style" => {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            p.anim_style = n % 6;
                            p.animations = p.anim_style != 5;
                        }
                    }
                    _ => {}
                }
            }
        }
        if !has_text_scale && p.large_text {
            p.text_scale = 2;
        }
        p.large_text = p.text_scale >= 2;
        crate::gfx::set_global_scale(p.text_mult(), p.ui_icon_mult());
        p
    }

    pub fn sync_dunst_theme(&self) {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/cat".into());
        let dir = format!("{}/.config/cat-s22flip", home);
        let cfg = format!("{}/dunstrc", dir);
        let _ = fs::create_dir_all(&dir);
        let th = self.theme_colors();
        let pt = match self.text_scale {
            0 => 10,
            2 => 14,
            3 => 16,
            4 => 18,
            _ => 12,
        } + match self.ui_scale {
            3 => 1,
            4 => 2,
            _ => 0,
        };
        let pad = match self.ui_scale {
            0 => 8,
            2 => 12,
            3 => 14,
            4 => 16,
            _ => 10,
        };
        let rad = if self.sharp_corners { 2 } else { (th.radius.round() as i32).clamp(4, 12) };
        let conf = format!(
"[global]
    monitor = 0
    follow = none
    width = 456
    height = (0, 156)
    origin = top-center
    offset = (0, 38)
    notification_limit = 2
    progress_bar = true
    progress_bar_height = 14
    progress_bar_frame_width = 1
    progress_bar_min_width = 360
    progress_bar_max_width = 420
    progress_bar_corner_radius = 4
    padding = {pad}
    horizontal_padding = 14
    frame_width = 2
    frame_color = \"{accent}\"
    corner_radius = {rad}
    font = {font} {pt}
    format = \"<b>%s</b>\\n%b\"
    alignment = center
    vertical_alignment = center
    show_age_threshold = -1
    ignore_newline = no
    stack_duplicates = true
    hide_duplicate_count = true
    highlight = \"{accent}\"

[urgency_low]
    background = \"{surface}\"
    foreground = \"{muted}\"
    timeout = 2

[urgency_normal]
    background = \"{surface}\"
    foreground = \"{text}\"
    timeout = 2

[urgency_critical]
    background = \"{danger_dim}\"
    foreground = \"{text}\"
    frame_color = \"{danger}\"
    timeout = 5

[osd_transient]
    appname = \"OSD\"
    history_ignore = yes
",
            accent = hex_rgb(th.accent),
            rad = rad,
            pad = pad,
            font = self.font_style.dunst_name(),
            pt = pt,
            surface = hex_rgb(th.surface),
            muted = hex_rgb(th.muted),
            text = hex_rgb(th.text),
            danger_dim = hex_rgb(th.danger_dim),
            danger = hex_rgb(th.danger),
        );
        if fs::write(&cfg, &conf).is_ok() {
            // Also write standard XDG path so D-Bus-activated dunst on cold boot matches theme.
            let xdg_dunst_dir = format!("{}/.config/dunst", home);
            let _ = fs::create_dir_all(&xdg_dunst_dir);
            let _ = fs::write(format!("{}/dunstrc", xdg_dunst_dir), &conf);
            std::thread::spawn(move || {
                let _ = Command::new("pkill").args(["-x", "dunst"]).status();
                std::thread::sleep(std::time::Duration::from_millis(80));
                let _ = Command::new("/bin/sh")
                    .args(["-c", &format!("dunst -conf \"{}\" </dev/null >/dev/null 2>&1 &", cfg)])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = fs::create_dir_all(dir);
        }
        let body = format!(
            "theme={}\nclock_24h={}\nanimations={}\nhaptics={}\nlarge_text={}\ntext_scale={}\nui_scale={}\nfont_style={}\nui_sounds={}\nsharp_corners={}\nrotation={}\nauto_rotate={}\nsound_profile={}\ncover_theme={}\ncover_style={}\ncover_secs={}\ncover_cam_preview={}\nperf_mode={}\naccent_override={}\nbg_pattern={}\nbold_borders={}\nhome_grid={}\nicon_shape={}\nicon_style={}\nhome_scroll_horiz={}\nanim_style={}\n",
            self.theme.as_str(),
            if self.clock_24h { 1 } else { 0 },
            if self.animations { 1 } else { 0 },
            if self.haptics { 1 } else { 0 },
            if self.text_scale >= 2 { 1 } else { 0 },
            self.text_scale.min(4),
            self.ui_scale.min(4),
            self.font_style.as_str(),
            if self.ui_sounds { 1 } else { 0 },
            if self.sharp_corners { 1 } else { 0 },
            self.rotation % 4,
            if self.auto_rotate { 1 } else { 0 },
            self.sound_profile % 3,
            self.cover_theme.as_str(),
            self.cover_style.as_str(),
            self.cover_secs,
            if self.cover_cam_preview { 1 } else { 0 },
            if self.perf_mode { 1 } else { 0 },
            self.accent_override % 7,
            self.bg_pattern % 4,
            if self.bold_borders { 1 } else { 0 },
            self.home_grid % 5,
            self.icon_shape % 5,
            self.icon_style % 5,
            if self.home_scroll_horiz { 1 } else { 0 },
            if self.animations { self.anim_style % 6 } else { 5 },
        );
        let _ = fs::write(path, body);
        crate::gfx::set_global_scale(self.text_mult(), self.ui_icon_mult());
        self.sync_dunst_theme();
    }

    pub fn theme_colors(&self) -> Theme {
        let mut t = Theme::from_id(self.theme);
        if self.sharp_corners {
            t.radius = 3.0;
            t.radius_sm = 2.0;
        }
        if self.bold_borders {
            t.border_w = (t.border_w + 0.8).min(3.0);
        }
        match self.accent_override % 7 {
            1 => {
                t.accent = Rgba(255, 200, 36, 255);
                t.accent_dim = Rgba(74, 56, 16, 255);
                t.accent_fg = Rgba(16, 16, 16, 255);
            }
            2 => {
                t.accent = Rgba(56, 224, 255, 255);
                t.accent_dim = Rgba(18, 66, 82, 255);
                t.accent_fg = Rgba(12, 18, 24, 255);
            }
            3 => {
                t.accent = Rgba(74, 232, 152, 255);
                t.accent_dim = Rgba(20, 68, 44, 255);
                t.accent_fg = Rgba(12, 22, 16, 255);
            }
            4 => {
                t.accent = Rgba(255, 86, 108, 255);
                t.accent_dim = Rgba(80, 24, 34, 255);
                t.accent_fg = Rgba(255, 248, 248, 255);
            }
            5 => {
                t.accent = Rgba(192, 138, 255, 255);
                t.accent_dim = Rgba(58, 38, 86, 255);
                t.accent_fg = Rgba(18, 14, 28, 255);
            }
            6 => {
                t.accent = Rgba(255, 136, 94, 255);
                t.accent_dim = Rgba(84, 42, 28, 255);
                t.accent_fg = Rgba(20, 14, 12, 255);
            }
            _ => {}
        }
        t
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
