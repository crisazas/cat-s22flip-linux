use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

static GLOBAL_TEXT_MULT: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0f32
static GLOBAL_ICON_MULT: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0f32

pub fn set_global_scale(text_mult: f32, icon_mult: f32) {
    GLOBAL_TEXT_MULT.store(text_mult.clamp(0.80, 1.70).to_bits(), Ordering::Relaxed);
    GLOBAL_ICON_MULT.store(icon_mult.clamp(0.85, 1.45).to_bits(), Ordering::Relaxed);
}

#[inline]
pub fn global_text_mult() -> f32 {
    f32::from_bits(GLOBAL_TEXT_MULT.load(Ordering::Relaxed))
}

#[inline]
pub fn global_icon_mult() -> f32 {
    f32::from_bits(GLOBAL_ICON_MULT.load(Ordering::Relaxed))
}

#[derive(Clone, Copy)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub fn to_color(self) -> Color {
        Color::from_rgba8(self.0, self.1, self.2, self.3)
    }
}

use crate::theme::{FontStyle, Prefs};

pub struct FontCache {
    style: FontStyle,
    regular: Font,
    bold: Font,
    glyphs: HashMap<(bool, u32, char), (Metrics, Vec<u8>)>,
}

impl FontCache {
    pub fn load() -> Self {
        Self::load_style(Prefs::load().font_style)
    }

    pub fn load_style(style: FontStyle) -> Self {
        let (reg_paths, bold_paths): (&[&str], &[&str]) = match style {
            FontStyle::Modern => (
                &[
                    "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
                ],
                &[
                    "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
                ],
            ),
            FontStyle::Mono => (
                &[
                    "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
                    "/usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
                ],
                &[
                    "/usr/share/fonts/dejavu/DejaVuSansMono-Bold.ttf",
                    "/usr/share/fonts/Adwaita/AdwaitaMono-Bold.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
                ],
            ),
            FontStyle::Serif => (
                &[
                    "/usr/share/fonts/dejavu/DejaVuSerif.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
                ],
                &[
                    "/usr/share/fonts/dejavu/DejaVuSerif-Bold.ttf",
                    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
                ],
            ),
            FontStyle::Default => (
                &[
                    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/droid/DroidSans.ttf",
                    "/usr/share/fonts/ttf-dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
                ],
                &[
                    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/droid/DroidSans-Bold.ttf",
                    "/usr/share/fonts/ttf-dejavu/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
                ],
            ),
        };

        let reg_bytes = reg_paths
            .iter()
            .find_map(|p| fs::read(p).ok())
            .expect("No system font found");
        let bold_bytes = bold_paths
            .iter()
            .find_map(|p| fs::read(p).ok())
            .unwrap_or_else(|| reg_bytes.clone());

        let regular = Font::from_bytes(reg_bytes, FontSettings::default()).expect("parse font");
        let bold = Font::from_bytes(bold_bytes, FontSettings::default()).expect("parse bold font");

        Self {
            style,
            regular,
            bold,
            glyphs: HashMap::with_capacity(512),
        }
    }

    pub fn reload_if_changed(&mut self, style: FontStyle) {
        if self.style != style {
            *self = Self::load_style(style);
        }
    }

    pub fn load_mono() -> Self {
        Self::load_style(FontStyle::Mono)
    }

    #[inline]
    fn eff_px(px: f32) -> f32 {
        let m = global_text_mult();
        if px >= 32.0 {
            // Keep hero clocks prominent without overflowing side buttons
            px * (1.0 + (m - 1.0) * 0.40)
        } else {
            (px * m).clamp(8.0, 34.0)
        }
    }

    fn get(&mut self, bold: bool, px: f32, ch: char) -> &(Metrics, Vec<u8>) {
        let spx = Self::eff_px(px);
        let key = (bold, (spx * 2.0) as u32, ch);
        if !self.glyphs.contains_key(&key) {
            let f = if bold { &self.bold } else { &self.regular };
            let g = f.rasterize(ch, spx);
            self.glyphs.insert(key, g);
        }
        self.glyphs.get(&key).unwrap()
    }

    pub fn measure(&mut self, text: &str, px: f32, bold: bool) -> f32 {
        let mut w = 0.0f32;
        for ch in text.chars() {
            let (m, _) = self.get(bold, px, ch);
            w += m.advance_width;
        }
        w
    }
}

pub struct Canvas {
    pub pixmap: Pixmap,
    pub w: u32,
    pub h: u32,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        Self {
            pixmap: Pixmap::new(w, h).expect("pixmap alloc"),
            w,
            h,
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.w != w || self.h != h {
            self.pixmap = Pixmap::new(w, h).expect("pixmap resize");
            self.w = w;
            self.h = h;
        }
    }

    pub fn clear(&mut self, c: Rgba) {
        self.pixmap.fill(c.to_color());
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            self.pixmap.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
        let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let k = r * 0.55228475;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
        pb.finish()
    }

    pub fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        if let Some(path) = Self::rrect_path(x, y, w, h, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            self.pixmap
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba) {
        if let Some(path) = Self::rrect_path(x, y, w, h, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            let mut st = Stroke::default();
            st.width = width;
            self.pixmap
                .stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            self.pixmap
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            let mut st = Stroke::default();
            st.width = width;
            self.pixmap
                .stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            let mut st = Stroke::default();
            st.width = width;
            st.line_cap = LineCap::Round;
            st.line_join = LineJoin::Round;
            self.pixmap
                .stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    }

    pub fn fill_triangle(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        c: Rgba,
    ) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        pb.line_to(x3, y3);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            self.pixmap
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    fn hex_path(cx: f32, cy: f32, r: f32) -> Option<tiny_skia::Path> {
        let mut pb = PathBuilder::new();
        for i in 0..6 {
            let a = (i as f32) * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_6;
            let px = cx + a.cos() * r;
            let py = cy + a.sin() * r;
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        pb.close();
        pb.finish()
    }

    pub fn fill_hexagon(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        if let Some(path) = Self::hex_path(cx, cy, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            self.pixmap
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn stroke_hexagon(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgba) {
        if let Some(path) = Self::hex_path(cx, cy, r) {
            let mut p = Paint::default();
            p.set_color(c.to_color());
            p.anti_alias = true;
            let mut st = Stroke::default();
            st.width = width;
            st.line_join = LineJoin::Round;
            self.pixmap
                .stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    }

    pub fn draw_text(
        &mut self,
        fonts: &mut FontCache,
        text: &str,
        x: f32,
        baseline_y: f32,
        px: f32,
        bold: bool,
        c: Rgba,
    ) {
        let w = self.w as i32;
        let h = self.h as i32;
        let data = self.pixmap.data_mut();
        let mut pen_x = x;

        for ch in text.chars() {
            let (m, bmp) = fonts.get(bold, px, ch);
            let gx0 = (pen_x + m.xmin as f32).round() as i32;
            let gy0 = (baseline_y - m.height as f32 - m.ymin as f32).round() as i32;
            let gw = m.width as i32;
            let gh = m.height as i32;
            let adv = m.advance_width;

            for row in 0..gh {
                let dy = gy0 + row;
                if dy < 0 || dy >= h {
                    continue;
                }
                let src_row = (row * gw) as usize;
                let dst_row = (dy * w) as usize;
                for col in 0..gw {
                    let dx = gx0 + col;
                    if dx < 0 || dx >= w {
                        continue;
                    }
                    let cov = bmp[src_row + col as usize];
                    if cov == 0 {
                        continue;
                    }
                    let alpha = ((cov as u32) * (c.3 as u32) + 127) / 255;
                    let inv = 255 - alpha;
                    let idx = (dst_row + dx as usize) * 4;
                    // tiny-skia stores premultiplied RGBA
                    let sr = (c.0 as u32 * alpha + 127) / 255;
                    let sg = (c.1 as u32 * alpha + 127) / 255;
                    let sb = (c.2 as u32 * alpha + 127) / 255;
                    data[idx] = (sr + (data[idx] as u32 * inv + 127) / 255).min(255) as u8;
                    data[idx + 1] = (sg + (data[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
                    data[idx + 2] = (sb + (data[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
                    data[idx + 3] = 255;
                }
            }
            pen_x += adv;
        }
    }

    pub fn draw_text_centered(
        &mut self,
        fonts: &mut FontCache,
        text: &str,
        cx: f32,
        baseline_y: f32,
        px: f32,
        bold: bool,
        c: Rgba,
    ) {
        let tw = fonts.measure(text, px, bold);
        self.draw_text(fonts, text, cx - tw * 0.5, baseline_y, px, bold, c);
    }

    pub fn draw_text_right(
        &mut self,
        fonts: &mut FontCache,
        text: &str,
        rx: f32,
        baseline_y: f32,
        px: f32,
        bold: bool,
        c: Rgba,
    ) {
        let tw = fonts.measure(text, px, bold);
        self.draw_text(fonts, text, rx - tw, baseline_y, px, bold, c);
    }

    /// Blit packed RGB24 image into canvas rect (dst_x, dst_y, dst_w, dst_h) using nearest scaling.
    pub fn blit_rgb24(
        &mut self,
        src: &[u8],
        src_w: usize,
        src_h: usize,
        dst_x: i32,
        dst_y: i32,
        dst_w: i32,
        dst_h: i32,
    ) {
        if src_w == 0 || src_h == 0 || dst_w <= 0 || dst_h <= 0 {
            return;
        }
        let cw = self.w as i32;
        let ch = self.h as i32;
        let out = self.pixmap.data_mut();
        for dy in 0..dst_h {
            let py = dst_y + dy;
            if py < 0 || py >= ch {
                continue;
            }
            let sy = (dy as usize * src_h) / dst_h as usize;
            let srow = sy * src_w * 3;
            let drow = (py * cw) as usize;
            for dx in 0..dst_w {
                let px = dst_x + dx;
                if px < 0 || px >= cw {
                    continue;
                }
                let sx = (dx as usize * src_w) / dst_w as usize;
                let si = srow + sx * 3;
                let di = (drow + px as usize) * 4;
                out[di] = src[si];
                out[di + 1] = src[si + 1];
                out[di + 2] = src[si + 2];
                out[di + 3] = 255;
            }
        }
    }

    /// Copy RGBA pixmap into Wayland XRGB8888 (little-endian B, G, R, X) shared memory buffer.
    pub fn copy_to_xrgb8888(&self, dst: &mut [u8]) {
        let src = self.pixmap.data();
        let n = src.len().min(dst.len()) / 4;
        for i in 0..n {
            let o = i * 4;
            dst[o] = src[o + 2]; // B
            dst[o + 1] = src[o + 1]; // G
            dst[o + 2] = src[o]; // R
            dst[o + 3] = 255; // X
        }
    }

    /// Draw an icon inside a customizable badge shape & style (Circle/Squircle/Square/Hexagon/Minimal,
    /// Glow/Solid/Outline/Mono/Glass).
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn draw_icon_badge(
        &mut self,
        kind: &str,
        cx: f32,
        cy: f32,
        rad: f32,
        fg: Rgba,
        badge_bg: Rgba,
        surface: Rgba,
        border: Rgba,
        accent: Rgba,
        text: Rgba,
        is_light: bool,
        shape: u8,
        style: u8,
        pack: u8,
    ) {
        let pack = pack % 8;
        let shape = if shape == 0 {
            match pack {
                1 | 2 => 1, // Classic Gloss / Liquid Crystal -> Squircle
                3 => 0,     // Frutiger Bubble -> Circle orb
                4 => 2,     // Retro 95 -> Sharp square
                5 => 1,     // Series Metal -> Squircle
                6 => 3,     // Xeno Neon -> Hexagon
                7 => 4,     // Minimal Ink -> Minimal
                _ => 0,
            }
        } else {
            shape % 5
        };
        let style = style % 5;

        let (fill_c, stroke_c, stroke_w, glyph_fg, glyph_cut, glyph_acc, glass) = if style != 0 {
            match style {
                1 => {
                    let inv = if is_light { surface } else { Rgba(12, 16, 24, 255) };
                    (fg, None, 0.0, inv, fg, inv, false)
                }
                2 => (surface, Some(fg), 2.1, fg, surface, accent, false),
                3 => (surface, Some(border), 1.4, text, surface, text, false),
                _ => (
                    Rgba(fg.0, fg.1, fg.2, 54),
                    Some(Rgba(255, 255, 255, 110)),
                    1.5,
                    text,
                    surface,
                    fg,
                    true,
                ),
            }
        } else {
            match pack {
                1 => {
                    // Classic Gloss (2010 glossy rounded badge)
                    (fg, Some(Rgba(255, 255, 255, 130)), 1.5, Rgba(255, 255, 255, 255), fg, Rgba(255, 255, 255, 255), true)
                }
                2 => {
                    // Liquid Crystal (translucent sapphire frost + luminous ice rim)
                    (
                        Rgba(fg.0, fg.1, fg.2, 66),
                        Some(Rgba(220, 244, 255, 175)),
                        1.8,
                        Rgba(248, 253, 255, 255),
                        surface,
                        accent,
                        true,
                    )
                }
                3 => {
                    // Frutiger Bubble (glossy aqua glass orb)
                    (
                        fg,
                        Some(Rgba(255, 255, 255, 180)),
                        1.8,
                        Rgba(255, 255, 255, 255),
                        fg,
                        Rgba(235, 252, 255, 255),
                        true,
                    )
                }
                4 => {
                    // Retro 95 Bevel (3D beveled silver/color desktop tile)
                    (badge_bg, Some(border), 1.8, fg, badge_bg, text, false)
                }
                5 => {
                    // Series Metal (brushed cobalt-silver classic smartphone badge)
                    (
                        badge_bg,
                        Some(Rgba(196, 222, 255, 180)),
                        1.8,
                        Rgba(244, 250, 255, 255),
                        badge_bg,
                        accent,
                        true,
                    )
                }
                6 => {
                    // Xeno Neon (cyber-gaming plasma double hex)
                    (Rgba(8, 14, 16, 255), Some(fg), 2.2, fg, Rgba(8, 14, 16, 255), accent, false)
                }
                7 => {
                    // Minimal Ink (flat crisp monochrome)
                    (surface, None, 0.0, text, surface, text, false)
                }
                _ => {
                    let ring = if is_light {
                        Some(border)
                    } else {
                        Some(Rgba(fg.0, fg.1, fg.2, 84))
                    };
                    (badge_bg, ring, 1.3, fg, badge_bg, accent, false)
                }
            }
        };

        let glyph_sz = if shape == 4 {
            rad * 1.48
        } else {
            match shape {
                0 => {
                    self.fill_circle(cx, cy, rad, fill_c);
                    if glass {
                        self.fill_rrect(
                            cx - rad * 0.68,
                            cy - rad * 0.84,
                            rad * 1.36,
                            rad * 0.56,
                            rad * 0.28,
                            Rgba(255, 255, 255, if pack == 3 { 78 } else { 44 }),
                        );
                        if pack == 3 {
                            // Frutiger Aero bubble specular sparkle
                            self.fill_circle(cx - rad * 0.34, cy - rad * 0.44, rad * 0.16, Rgba(255, 255, 255, 130));
                        }
                    }
                    if let Some(sc) = stroke_c {
                        self.stroke_circle(cx, cy, rad, stroke_w, sc);
                    }
                }
                1 => {
                    // Squircle
                    let d = rad * 1.96;
                    let r = rad * 0.58;
                    self.fill_rrect(cx - d * 0.5, cy - d * 0.5, d, d, r, fill_c);
                    if glass {
                        self.fill_rrect(
                            cx - d * 0.44,
                            cy - d * 0.46,
                            d * 0.88,
                            d * 0.38,
                            r * 0.55,
                            Rgba(255, 255, 255, if pack == 1 { 68 } else if pack == 2 { 52 } else { 38 }),
                        );
                    }
                    if let Some(sc) = stroke_c {
                        self.stroke_rrect(cx - d * 0.5, cy - d * 0.5, d, d, r, stroke_w, sc);
                    }
                    if pack == 2 {
                        // Inner liquid crystal specular edge
                        self.stroke_rrect(
                            cx - d * 0.46,
                            cy - d * 0.46,
                            d * 0.92,
                            d * 0.92,
                            r * 0.9,
                            1.0,
                            Rgba(255, 255, 255, 76),
                        );
                    }
                }
                2 => {
                    // Rounded Square (or sharp 3D bevel for Retro 95)
                    let d = rad * 1.90;
                    let r = if pack == 4 { 2.0 } else { rad * 0.22 };
                    let x0 = cx - d * 0.5;
                    let y0 = cy - d * 0.5;
                    self.fill_rrect(x0, y0, d, d, r, fill_c);
                    if pack == 4 {
                        // Classic 1995 3D raised bevel (light top/left, dark bottom/right)
                        self.fill_rect(x0, y0, d, 2.0, Rgba(255, 255, 255, 220));
                        self.fill_rect(x0, y0, 2.0, d, Rgba(255, 255, 255, 220));
                        self.fill_rect(x0, y0 + d - 2.0, d, 2.0, Rgba(48, 48, 48, 220));
                        self.fill_rect(x0 + d - 2.0, y0, 2.0, d, Rgba(48, 48, 48, 220));
                    } else {
                        if glass {
                            self.fill_rrect(
                                cx - d * 0.44,
                                cy - d * 0.44,
                                d * 0.88,
                                d * 0.32,
                                r * 0.5,
                                Rgba(255, 255, 255, 38),
                            );
                        }
                        if let Some(sc) = stroke_c {
                            self.stroke_rrect(x0, y0, d, d, r, stroke_w, sc);
                        }
                    }
                }
                _ => {
                    // Hexagon (double plasma border for Xeno Neon)
                    self.fill_hexagon(cx, cy, rad * 1.08, fill_c);
                    if let Some(sc) = stroke_c {
                        self.stroke_hexagon(cx, cy, rad * 1.08, stroke_w, sc);
                    }
                    if pack == 6 {
                        self.stroke_hexagon(cx, cy, rad * 0.90, 1.0, Rgba(accent.0, accent.1, accent.2, 140));
                    }
                }
            }
            rad * 1.18
        };

        let g_fg = if shape == 4 && style == 1 { fg } else { glyph_fg };
        let g_cut = if shape == 4 { surface } else { glyph_cut };
        let g_acc = if shape == 4 && style == 1 { accent } else { glyph_acc };
        self.draw_icon_themed(kind, cx, cy, glyph_sz, g_fg, g_cut, g_acc);
    }

    /// Draw crisp vector icons for the Cat S22 Flip app grid and nav bar.
    pub fn draw_icon_themed(
        &mut self,
        kind: &str,
        cx: f32,
        cy: f32,
        s: f32,
        color: Rgba,
        cutout: Rgba,
        accent: Rgba,
    ) {
        let s = (s * global_icon_mult()).min(96.0);
        match kind {
            "camera" => {
                self.fill_rrect(cx - s * 0.45, cy - s * 0.24, s * 0.90, s * 0.60, s * 0.12, color);
                self.fill_rrect(cx - s * 0.20, cy - s * 0.38, s * 0.40, s * 0.18, s * 0.06, color);
                self.fill_circle(cx, cy + s * 0.06, s * 0.21, cutout);
                self.fill_circle(cx, cy + s * 0.06, s * 0.11, accent);
                self.fill_circle(cx + s * 0.30, cy - s * 0.10, s * 0.055, cutout);
            }
            "phone" => {
                // Classic curved phone receiver + keypad hint
                self.fill_rrect(cx - s * 0.26, cy - s * 0.42, s * 0.52, s * 0.84, s * 0.13, color);
                self.fill_rrect(cx - s * 0.18, cy - s * 0.29, s * 0.36, s * 0.44, s * 0.05, cutout);
                self.fill_circle(cx, cy + s * 0.29, s * 0.075, accent);
                self.draw_line(cx - s * 0.08, cy - s * 0.35, cx + s * 0.08, cy - s * 0.35, s * 0.045, cutout);
            }
            "messages" | "sms" => {
                // Speech bubble with tail and 3 dots
                self.fill_rrect(cx - s * 0.44, cy - s * 0.34, s * 0.88, s * 0.58, s * 0.18, color);
                self.fill_triangle(
                    cx - s * 0.24,
                    cy + s * 0.20,
                    cx - s * 0.02,
                    cy + s * 0.20,
                    cx - s * 0.32,
                    cy + s * 0.42,
                    color,
                );
                self.fill_circle(cx - s * 0.19, cy - s * 0.05, s * 0.065, cutout);
                self.fill_circle(cx, cy - s * 0.05, s * 0.065, cutout);
                self.fill_circle(cx + s * 0.19, cy - s * 0.05, s * 0.065, cutout);
            }
            "maps" | "gps" => {
                // GPS teardrop pin + base horizon line
                self.fill_circle(cx, cy - s * 0.14, s * 0.27, color);
                self.fill_triangle(
                    cx - s * 0.24,
                    cy - s * 0.03,
                    cx + s * 0.24,
                    cy - s * 0.03,
                    cx,
                    cy + s * 0.36,
                    color,
                );
                self.fill_circle(cx, cy - s * 0.14, s * 0.11, cutout);
                self.draw_line(cx - s * 0.36, cy + s * 0.40, cx + s * 0.36, cy + s * 0.40, s * 0.07, accent);
            }
            "youtube" | "video" => {
                // Rounded video screen + centered play triangle
                self.fill_rrect(cx - s * 0.46, cy - s * 0.31, s * 0.92, s * 0.62, s * 0.17, color);
                self.fill_triangle(
                    cx - s * 0.12,
                    cy - s * 0.16,
                    cx - s * 0.12,
                    cy + s * 0.16,
                    cx + s * 0.20,
                    cy,
                    cutout,
                );
            }
            "clock" | "alarm" => {
                // Analog clock face + hour/minute hands + top alarm bells
                self.stroke_circle(cx, cy + s * 0.03, s * 0.36, s * 0.085, color);
                self.draw_line(cx - s * 0.34, cy - s * 0.32, cx - s * 0.20, cy - s * 0.42, s * 0.08, accent);
                self.draw_line(cx + s * 0.34, cy - s * 0.32, cx + s * 0.20, cy - s * 0.42, s * 0.08, accent);
                self.draw_line(cx, cy + s * 0.03, cx, cy - s * 0.18, s * 0.075, color);
                self.draw_line(cx, cy + s * 0.03, cx + s * 0.17, cy + s * 0.10, s * 0.075, accent);
                self.fill_circle(cx, cy + s * 0.03, s * 0.055, color);
            }
            "contacts" => {
                // Person head + shoulders silhouette
                self.fill_circle(cx, cy - s * 0.18, s * 0.18, color);
                self.fill_rrect(cx - s * 0.34, cy + s * 0.08, s * 0.68, s * 0.32, s * 0.18, color);
                self.fill_circle(cx + s * 0.24, cy - s * 0.24, s * 0.07, accent);
            }
            "notes" => {
                // Lined notepad + pencil accent
                self.stroke_rrect(cx - s * 0.34, cy - s * 0.40, s * 0.68, s * 0.80, s * 0.10, s * 0.08, color);
                self.draw_line(cx - s * 0.20, cy - s * 0.18, cx + s * 0.18, cy - s * 0.18, s * 0.07, color);
                self.draw_line(cx - s * 0.20, cy + s * 0.00, cx + s * 0.18, cy + s * 0.00, s * 0.07, color);
                self.draw_line(cx - s * 0.20, cy + s * 0.18, cx + s * 0.04, cy + s * 0.18, s * 0.07, color);
                self.draw_line(cx + s * 0.10, cy + s * 0.26, cx + s * 0.34, cy - s * 0.02, s * 0.09, accent);
            }
            "recorder" | "mic" => {
                // Studio microphone capsule + cradle + stand
                self.fill_rrect(cx - s * 0.15, cy - s * 0.42, s * 0.30, s * 0.46, s * 0.15, color);
                self.draw_line(cx - s * 0.27, cy - s * 0.10, cx - s * 0.27, cy + s * 0.06, s * 0.075, color);
                self.draw_line(cx + s * 0.27, cy - s * 0.10, cx + s * 0.27, cy + s * 0.06, s * 0.075, color);
                self.draw_line(cx - s * 0.27, cy + s * 0.06, cx, cy + s * 0.20, s * 0.075, color);
                self.draw_line(cx + s * 0.27, cy + s * 0.06, cx, cy + s * 0.20, s * 0.075, color);
                self.draw_line(cx, cy + s * 0.20, cx, cy + s * 0.38, s * 0.075, color);
                self.draw_line(cx - s * 0.18, cy + s * 0.38, cx + s * 0.18, cy + s * 0.38, s * 0.075, accent);
            }
            "sensors" | "level" => {
                // Bullseye spirit level / compass gauge
                self.stroke_circle(cx, cy, s * 0.38, s * 0.08, color);
                self.draw_line(cx - s * 0.36, cy, cx + s * 0.36, cy, s * 0.055, color);
                self.draw_line(cx, cy - s * 0.36, cx, cy + s * 0.36, s * 0.055, color);
                self.stroke_circle(cx, cy, s * 0.18, s * 0.055, color);
                self.fill_circle(cx + s * 0.08, cy - s * 0.08, s * 0.09, accent);
            }
            "retroarch" | "games" => {
                // Classic retro gamepad with D-pad & A/B buttons
                self.fill_rrect(cx - s * 0.46, cy - s * 0.24, s * 0.92, s * 0.48, s * 0.22, color);
                self.draw_line(cx - s * 0.28, cy, cx - s * 0.12, cy, s * 0.075, cutout);
                self.draw_line(cx - s * 0.20, cy - s * 0.08, cx - s * 0.20, cy + s * 0.08, s * 0.075, cutout);
                self.fill_circle(cx + s * 0.16, cy + s * 0.05, s * 0.065, accent);
                self.fill_circle(cx + s * 0.28, cy - s * 0.05, s * 0.065, cutout);
            }
            "j2me" | "java" => {
                // Retro Java coffee cup + steam wisps
                self.fill_rrect(cx - s * 0.32, cy - s * 0.06, s * 0.54, s * 0.42, s * 0.12, color);
                self.stroke_circle(cx + s * 0.24, cy + s * 0.12, s * 0.13, s * 0.07, color);
                self.draw_line(cx - s * 0.14, cy - s * 0.18, cx - s * 0.10, cy - s * 0.36, s * 0.065, accent);
                self.draw_line(cx + s * 0.04, cy - s * 0.18, cx + s * 0.08, cy - s * 0.36, s * 0.065, accent);
                self.draw_line(cx - s * 0.34, cy + s * 0.40, cx + s * 0.24, cy + s * 0.40, s * 0.07, color);
            }
            "music" => {
                // Beamed eighth notes
                self.draw_line(cx - s * 0.12, cy + s * 0.24, cx - s * 0.12, cy - s * 0.30, s * 0.08, color);
                self.draw_line(cx + s * 0.24, cy + s * 0.16, cx + s * 0.24, cy - s * 0.36, s * 0.08, color);
                self.draw_line(cx - s * 0.12, cy - s * 0.30, cx + s * 0.24, cy - s * 0.36, s * 0.10, color);
                self.fill_circle(cx - s * 0.20, cy + s * 0.24, s * 0.11, color);
                self.fill_circle(cx + s * 0.16, cy + s * 0.16, s * 0.11, accent);
            }
            "settings" => {
                self.stroke_circle(cx, cy, s * 0.30, s * 0.14, color);
                for i in 0..8 {
                    let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                    let x1 = cx + a.cos() * s * 0.30;
                    let y1 = cy + a.sin() * s * 0.30;
                    let x2 = cx + a.cos() * s * 0.44;
                    let y2 = cy + a.sin() * s * 0.44;
                    self.draw_line(x1, y1, x2, y2, s * 0.11, color);
                }
            }
            "browser" => {
                self.stroke_circle(cx, cy, s * 0.38, s * 0.08, color);
                self.draw_line(cx - s * 0.38, cy, cx + s * 0.38, cy, s * 0.06, color);
                self.draw_line(cx, cy - s * 0.38, cx, cy + s * 0.38, s * 0.06, color);
                self.stroke_circle(cx, cy, s * 0.20, s * 0.05, color);
            }
            "files" => {
                self.fill_rrect(cx - s * 0.42, cy - s * 0.34, s * 0.38, s * 0.20, s * 0.06, color);
                self.fill_rrect(cx - s * 0.42, cy - s * 0.20, s * 0.84, s * 0.56, s * 0.10, color);
                self.fill_rrect(cx - s * 0.36, cy - s * 0.04, s * 0.72, s * 0.34, s * 0.06, cutout);
            }
            "photos" | "gallery" => {
                self.stroke_rrect(cx - s * 0.42, cy - s * 0.32, s * 0.84, s * 0.64, s * 0.10, s * 0.08, color);
                self.fill_circle(cx - s * 0.16, cy - s * 0.10, s * 0.09, accent);
                self.draw_line(cx - s * 0.32, cy + s * 0.22, cx - s * 0.06, cy - s * 0.02, s * 0.08, color);
                self.draw_line(cx - s * 0.06, cy - s * 0.02, cx + s * 0.12, cy + s * 0.14, s * 0.08, color);
                self.draw_line(cx + s * 0.12, cy + s * 0.14, cx + s * 0.32, cy - s * 0.04, s * 0.08, color);
            }
            "terminal" => {
                self.stroke_rrect(cx - s * 0.42, cy - s * 0.32, s * 0.84, s * 0.64, s * 0.10, s * 0.08, color);
                self.draw_line(cx - s * 0.24, cy - s * 0.10, cx - s * 0.08, cy + s * 0.02, s * 0.08, color);
                self.draw_line(cx - s * 0.08, cy + s * 0.02, cx - s * 0.24, cy + s * 0.14, s * 0.08, color);
                self.draw_line(cx + s * 0.02, cy + s * 0.14, cx + s * 0.26, cy + s * 0.14, s * 0.08, accent);
            }
            "calc" => {
                self.stroke_rrect(cx - s * 0.34, cy - s * 0.42, s * 0.68, s * 0.84, s * 0.10, s * 0.08, color);
                self.fill_rrect(cx - s * 0.22, cy - s * 0.30, s * 0.44, s * 0.16, s * 0.04, color);
                for r in 0..2 {
                    for c in 0..3 {
                        let bx = cx - s * 0.18 + (c as f32) * s * 0.18;
                        let by = cy + s * 0.02 + (r as f32) * s * 0.18;
                        self.fill_circle(bx, by, s * 0.055, color);
                    }
                }
            }
            "torch" => {
                self.fill_rrect(cx - s * 0.26, cy - s * 0.42, s * 0.52, s * 0.20, s * 0.06, color);
                self.fill_rrect(cx - s * 0.14, cy - s * 0.22, s * 0.28, s * 0.64, s * 0.08, color);
                self.fill_circle(cx, cy + s * 0.06, s * 0.07, cutout);
            }
            "home" => {
                self.draw_line(cx - s * 0.40, cy, cx, cy - s * 0.38, s * 0.10, color);
                self.draw_line(cx, cy - s * 0.38, cx + s * 0.40, cy, s * 0.10, color);
                self.fill_rrect(cx - s * 0.28, cy, s * 0.56, s * 0.38, s * 0.06, color);
                self.fill_rrect(cx - s * 0.08, cy + s * 0.14, s * 0.16, s * 0.24, s * 0.03, cutout);
            }
            "power" => {
                self.stroke_circle(cx, cy + s * 0.05, s * 0.32, s * 0.09, color);
                self.draw_line(cx, cy - s * 0.40, cx, cy, s * 0.10, color);
            }
            "tasks" => {
                self.stroke_rrect(cx - s * 0.34, cy - s * 0.34, s * 0.50, s * 0.50, s * 0.08, s * 0.08, color);
                self.fill_rrect(cx - s * 0.12, cy - s * 0.12, s * 0.48, s * 0.48, s * 0.08, cutout);
                self.stroke_rrect(cx - s * 0.12, cy - s * 0.12, s * 0.48, s * 0.48, s * 0.08, s * 0.08, color);
            }
            "palette" => {
                self.stroke_circle(cx, cy, s * 0.38, s * 0.08, color);
                self.fill_circle(cx - s * 0.15, cy - s * 0.12, s * 0.07, accent);
                self.fill_circle(cx + s * 0.12, cy - s * 0.14, s * 0.07, color);
                self.fill_circle(cx - s * 0.14, cy + s * 0.14, s * 0.07, color);
                self.fill_circle(cx + s * 0.14, cy + s * 0.10, s * 0.09, accent);
            }
            "wifi" => {
                self.fill_circle(cx, cy + s * 0.28, s * 0.08, color);
                self.draw_line(cx - s * 0.18, cy + s * 0.10, cx, cy - s * 0.02, s * 0.08, color);
                self.draw_line(cx, cy - s * 0.02, cx + s * 0.18, cy + s * 0.10, s * 0.08, color);
                self.draw_line(cx - s * 0.36, cy - s * 0.08, cx, cy - s * 0.28, s * 0.08, color);
                self.draw_line(cx, cy - s * 0.28, cx + s * 0.36, cy - s * 0.08, s * 0.08, color);
            }
            "bt" => {
                self.draw_line(cx, cy - s * 0.38, cx, cy + s * 0.38, s * 0.08, color);
                self.draw_line(cx, cy - s * 0.38, cx + s * 0.24, cy - s * 0.14, s * 0.08, color);
                self.draw_line(cx + s * 0.24, cy - s * 0.14, cx - s * 0.20, cy + s * 0.18, s * 0.08, color);
                self.draw_line(cx - s * 0.20, cy - s * 0.18, cx + s * 0.24, cy + s * 0.14, s * 0.08, color);
                self.draw_line(cx + s * 0.24, cy + s * 0.14, cx, cy + s * 0.38, s * 0.08, color);
            }
            "apps" => {
                let b = s * 0.28;
                let gap = s * 0.10;
                self.fill_rrect(cx - b - gap * 0.5, cy - b - gap * 0.5, b, b, s * 0.06, color);
                self.fill_rrect(cx + gap * 0.5, cy - b - gap * 0.5, b, b, s * 0.06, accent);
                self.fill_rrect(cx - b - gap * 0.5, cy + gap * 0.5, b, b, s * 0.06, color);
                self.fill_rrect(cx + gap * 0.5, cy + gap * 0.5, b, b, s * 0.06, color);
            }
            "bell" => {
                self.fill_circle(cx, cy - s * 0.10, s * 0.24, color);
                self.fill_rrect(cx - s * 0.24, cy - s * 0.10, s * 0.48, s * 0.28, s * 0.04, color);
                self.fill_rrect(cx - s * 0.34, cy + s * 0.12, s * 0.68, s * 0.10, s * 0.05, color);
                self.fill_circle(cx, cy + s * 0.30, s * 0.09, accent);
            }
            "lock" => {
                self.stroke_circle(cx, cy - s * 0.14, s * 0.19, s * 0.08, color);
                self.fill_rrect(cx - s * 0.30, cy - s * 0.06, s * 0.60, s * 0.44, s * 0.10, color);
                self.fill_circle(cx, cy + s * 0.12, s * 0.08, cutout);
                self.fill_rect(cx - s * 0.03, cy + s * 0.14, s * 0.06, s * 0.12, cutout);
            }
            _ => {
                // Clean diamond app badge for generic external Linux apps
                self.stroke_rrect(cx - s * 0.34, cy - s * 0.34, s * 0.68, s * 0.68, s * 0.16, s * 0.08, color);
                self.fill_circle(cx, cy, s * 0.14, accent);
            }
        }
    }

    /// Blit an RGB888 buffer into destination rectangle `(dx, dy, dw, dh)` with fast nearest scaling.
    pub fn blit_rgb_scaled(
        &mut self,
        dx: i32,
        dy: i32,
        dw: i32,
        dh: i32,
        sw: usize,
        sh: usize,
        rgb: &[u8],
    ) {
        if dw <= 0 || dh <= 0 || sw == 0 || sh == 0 || rgb.len() < sw * sh * 3 {
            return;
        }
        let cw = self.w as i32;
        let ch = self.h as i32;
        let data = self.pixmap.data_mut();
        let x0 = dx.max(0);
        let y0 = dy.max(0);
        let x1 = (dx + dw).min(cw);
        let y1 = (dy + dh).min(ch);
        for py in y0..y1 {
            let sy = (((py - dy) as usize) * sh) / (dh as usize);
            let row_src = sy * sw * 3;
            let row_dst = (py as usize) * (self.w as usize) * 4;
            for px in x0..x1 {
                let sx = (((px - dx) as usize) * sw) / (dw as usize);
                let si = row_src + sx * 3;
                let di = row_dst + (px as usize) * 4;
                data[di] = rgb[si];
                data[di + 1] = rgb[si + 1];
                data[di + 2] = rgb[si + 2];
                data[di + 3] = 255;
            }
        }
    }

    /// Subtle Matrix digital-rain columns drawn behind UI cards.
    pub fn draw_matrix_rain(&mut self, fonts: &mut FontCache, phase: f32) {
        let glyphs = ['0', '1', ':', '+', '=', '7', '9', 'A', 'X', 'Z'];
        let cols = 16usize;
        let col_w = (self.w as f32) / (cols as f32);
        let h = self.h as f32;
        for c in 0..cols {
            let seed = ((c * 37 + 11) % 19) as f32;
            let speed = 26.0 + (c % 5) as f32 * 11.0;
            let head_y = ((phase * speed + seed * 47.0) % (h + 180.0)) - 90.0;
            let x = c as f32 * col_w + 8.0;
            for step in 0..6 {
                let y = head_y - step as f32 * 18.0;
                if y < 0.0 || y > h {
                    continue;
                }
                let ch = glyphs[(c * 3 + step + (phase as usize)) % glyphs.len()];
                let alpha = if step == 0 {
                    92
                } else {
                    (62i32 - step as i32 * 10).max(14) as u8
                };
                let col = if step == 0 {
                    Rgba(120, 255, 160, alpha)
                } else {
                    Rgba(0, 220, 65, alpha)
                };
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                self.draw_text(fonts, s, x, y, 13.0, false, col);
            }
        }
    }
}
