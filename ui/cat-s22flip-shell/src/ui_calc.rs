use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache};
use crate::sway::sway_cmd;
use crate::sys::{claim_single_instance, haptic_if, set_input_mode_req};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

// =========================================================================
// Clean recursive-descent math expression evaluator (+ - * / % ^ () funcs)
// =========================================================================

struct ExprParser<'a> {
    s: &'a [u8],
    i: usize,
    ans: f64,
}

impl<'a> ExprParser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.s.get(self.i).copied()
    }

    fn parse_expr(&mut self) -> Result<f64, &'static str> {
        let mut lhs = self.parse_term()?;
        while let Some(ch) = self.peek() {
            if ch == b'+' {
                self.i += 1;
                lhs += self.parse_term()?;
            } else if ch == b'-' {
                self.i += 1;
                lhs -= self.parse_term()?;
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<f64, &'static str> {
        let mut lhs = self.parse_power()?;
        while let Some(ch) = self.peek() {
            if ch == b'*' || ch == b'x' || ch == b'X' {
                self.i += 1;
                lhs *= self.parse_power()?;
            } else if ch == b'/' {
                self.i += 1;
                let rhs = self.parse_power()?;
                if rhs == 0.0 {
                    return Err("Div by 0");
                }
                lhs /= rhs;
            } else if ch == b'%' {
                self.i += 1;
                let rhs = self.parse_power()?;
                if rhs == 0.0 {
                    return Err("Mod by 0");
                }
                lhs %= rhs;
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<f64, &'static str> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.i += 1;
            let exp = self.parse_power()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, &'static str> {
        match self.peek() {
            Some(b'+') => {
                self.i += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.i += 1;
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, &'static str> {
        self.skip_ws();
        let ch = *self.s.get(self.i).ok_or("Syntax")?;
        if ch == b'(' {
            self.i += 1;
            let v = self.parse_expr()?;
            self.skip_ws();
            if self.s.get(self.i) == Some(&b')') {
                self.i += 1;
            }
            return Ok(v);
        }
        if ch.is_ascii_digit() || ch == b'.' {
            let start = self.i;
            while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.') {
                self.i += 1;
            }
            let num_s = std::str::from_utf8(&self.s[start..self.i]).map_err(|_| "Num")?;
            return num_s.parse::<f64>().map_err(|_| "Num");
        }
        if ch.is_ascii_alphabetic() {
            let start = self.i;
            while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                self.i += 1;
            }
            let ident = std::str::from_utf8(&self.s[start..self.i])
                .unwrap_or("")
                .to_ascii_lowercase();
            if ident == "pi" {
                return Ok(std::f64::consts::PI);
            }
            if ident == "e" {
                return Ok(std::f64::consts::E);
            }
            if ident == "ans" {
                return Ok(self.ans);
            }
            self.skip_ws();
            let arg = if self.s.get(self.i) == Some(&b'(') {
                self.i += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if self.s.get(self.i) == Some(&b')') {
                    self.i += 1;
                }
                v
            } else {
                self.parse_unary()?
            };
            return match ident.as_str() {
                "sqrt" => {
                    if arg < 0.0 {
                        Err("Domain")
                    } else {
                        Ok(arg.sqrt())
                    }
                }
                "sin" => Ok(arg.to_radians().sin()),
                "cos" => Ok(arg.to_radians().cos()),
                "tan" => Ok(arg.to_radians().tan()),
                "ln" => {
                    if arg <= 0.0 {
                        Err("Domain")
                    } else {
                        Ok(arg.ln())
                    }
                }
                "log" => {
                    if arg <= 0.0 {
                        Err("Domain")
                    } else {
                        Ok(arg.log10())
                    }
                }
                "abs" => Ok(arg.abs()),
                _ => Err("Func"),
            };
        }
        Err("Syntax")
    }
}

fn eval_expr(expr: &str, ans: f64) -> Result<f64, &'static str> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("");
    }
    let mut p = ExprParser {
        s: trimmed.as_bytes(),
        i: 0,
        ans,
    };
    let v = p.parse_expr()?;
    p.skip_ws();
    if p.i != p.s.len() {
        return Err("Syntax");
    }
    if !v.is_finite() {
        return Err("Overflow");
    }
    Ok(v)
}

fn fmt_num(v: f64) -> String {
    if v.abs() < 1e-12 {
        return "0".into();
    }
    if (v - v.round()).abs() < 1e-10 && v.abs() < 1e14 {
        format!("{}", v.round() as i64)
    } else if v.abs() >= 1e12 || (v.abs() < 1e-6 && v != 0.0) {
        format!("{:.6e}", v)
    } else {
        let s = format!("{:.8}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

const KEYS_BASIC: [&str; 20] = [
    "C", "(", ")", "/",
    "7", "8", "9", "*",
    "4", "5", "6", "-",
    "1", "2", "3", "+",
    "0", ".", "DEL", "=",
];

const KEYS_SCI: [&str; 6] = ["sqrt(", "sin(", "cos(", "^", "pi", "ans"];

pub fn run_calc() {
    claim_single_instance("/tmp/cat-s22flip-calc.pid");
    set_input_mode_req("dial");

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Calculator".into(),
        app_id: "cat-s22flip-calc".into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let mut expr = String::new();
    let mut ans: f64 = 0.0;
    let mut err_msg = String::new();
    let mut history: Vec<(String, String)> = Vec::new();
    let mut sci_mode = false;
    let mut focus: usize = 19; // '='
    let mut dirty = true;
    let mut last_tick = Instant::now();

    let apply_token = |tok: &str,
                       expr: &mut String,
                       ans: &mut f64,
                       err: &mut String,
                       history: &mut Vec<(String, String)>| {
        err.clear();
        match tok {
            "C" => expr.clear(),
            "DEL" => {
                expr.pop();
            }
            "=" => {
                if !expr.trim().is_empty() {
                    match eval_expr(expr, *ans) {
                        Ok(v) => {
                            let res = fmt_num(v);
                            history.insert(0, (expr.clone(), res.clone()));
                            history.truncate(8);
                            *ans = v;
                            *expr = res;
                        }
                        Err(e) => {
                            *err = e.to_string();
                        }
                    }
                }
            }
            other => {
                if expr.len() < 48 {
                    expr.push_str(other);
                }
            }
        }
    };

    loop {
        let events = win.poll_events(120);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::FocusGained => {
                    set_input_mode_req("dial");
                }
                InputEvent::FocusLost => {
                    set_input_mode_req("abc");
                }
                InputEvent::Key(act) => {
                    haptic_if(prefs.haptics, 12);
                    match act {
                        KeyAction::Char(ch) => {
                            if ch.is_ascii_digit()
                                || matches!(ch, '+' | '-' | '*' | '/' | '.' | '(' | ')' | '^' | '%')
                            {
                                let mut s = String::new();
                                s.push(ch);
                                apply_token(&s, &mut expr, &mut ans, &mut err_msg, &mut history);
                                dirty = true;
                            } else if ch == '=' {
                                apply_token("=", &mut expr, &mut ans, &mut err_msg, &mut history);
                                dirty = true;
                            } else if ch == '#' {
                                sci_mode = !sci_mode;
                                dirty = true;
                            }
                        }
                        KeyAction::Backspace => {
                            apply_token("DEL", &mut expr, &mut ans, &mut err_msg, &mut history);
                            dirty = true;
                        }
                        KeyAction::Up => {
                            if focus >= 4 {
                                focus -= 4;
                            }
                            dirty = true;
                        }
                        KeyAction::Down => {
                            if focus + 4 < 20 {
                                focus += 4;
                            }
                            dirty = true;
                        }
                        KeyAction::Left => {
                            if focus % 4 > 0 {
                                focus -= 1;
                            }
                            dirty = true;
                        }
                        KeyAction::Right => {
                            if focus % 4 < 3 {
                                focus += 1;
                            }
                            dirty = true;
                        }
                        KeyAction::Enter => {
                            apply_token(KEYS_BASIC[focus], &mut expr, &mut ans, &mut err_msg, &mut history);
                            dirty = true;
                        }
                        KeyAction::Back | KeyAction::Home => {
                            set_input_mode_req("abc");
                            sway_cmd("workspace number 1");
                            dirty = true;
                        }
                        _ => {}
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 14);
                    // Header (y: 0..52)
                    if y < 54.0 {
                        if x < 90.0 {
                            set_input_mode_req("abc");
                            sway_cmd("workspace number 1");
                        } else if x >= w - 104.0 {
                            sci_mode = !sci_mode;
                            dirty = true;
                        }
                    } else if y < 176.0 {
                        // Tapping history line reuses last result
                        if y < 96.0 {
                            if let Some((_, res)) = history.first() {
                                expr = res.clone();
                                err_msg.clear();
                                dirty = true;
                            }
                        }
                    } else {
                        let pad_top = if sci_mode {
                            if y >= 178.0 && y < 226.0 {
                                let cw = (w - 20.0) / 6.0;
                                let col = (((x - 10.0) / cw).floor() as i32).clamp(0, 5) as usize;
                                apply_token(KEYS_SCI[col], &mut expr, &mut ans, &mut err_msg, &mut history);
                                dirty = true;
                                continue;
                            }
                            232.0
                        } else {
                            184.0
                        };
                        let grid_h = (h - pad_top - 12.0).max(200.0);
                        let row_h = grid_h / 5.0;
                        let col_w = (w - 20.0) / 4.0;
                        if y >= pad_top && x >= 10.0 && x <= w - 10.0 {
                            let r = (((y - pad_top) / row_h).floor() as i32).clamp(0, 4) as usize;
                            let c = (((x - 10.0) / col_w).floor() as i32).clamp(0, 3) as usize;
                            let idx = r * 4 + c;
                            focus = idx;
                            apply_token(KEYS_BASIC[idx], &mut expr, &mut ans, &mut err_msg, &mut history);
                            dirty = true;
                        }
                    }
                }
                _ => {}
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
            draw_calc(
                &mut canvas,
                &mut fonts,
                &th,
                &expr,
                ans,
                &err_msg,
                &history,
                sci_mode,
                focus,
            );
            win.present(&canvas);
            dirty = false;
        }
    }
    set_input_mode_req("abc");
}

#[allow(clippy::too_many_arguments)]
fn draw_calc(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    expr: &str,
    ans: f64,
    err_msg: &str,
    history: &[(String, String)],
    sci_mode: bool,
    focus: usize,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Header
    c.fill_rect(0.0, 0.0, w, 52.0, th.bar_bg);
    c.fill_rect(0.0, 51.0, w, th.border_w, th.border);
    c.fill_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.surface_hi);
    c.stroke_rrect(10.0, 9.0, 74.0, 34.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(fonts, "< Home", 47.0, 31.0, 13.5, true, th.text);
    c.draw_text_centered(fonts, "Calculator", w * 0.5, 32.0, 17.5, true, th.text);

    c.fill_rrect(
        w - 98.0,
        9.0,
        88.0,
        34.0,
        th.radius_sm,
        if sci_mode { th.accent } else { th.surface_hi },
    );
    c.stroke_rrect(w - 98.0, 9.0, 88.0, 34.0, th.radius_sm, th.border_w, th.border);
    c.draw_text_centered(
        fonts,
        if sci_mode { "SCI ON" } else { "SCI" },
        w - 54.0,
        31.0,
        13.0,
        true,
        if sci_mode { th.accent_fg } else { th.accent },
    );

    // Display card
    c.fill_rrect(12.0, 60.0, w - 24.0, 112.0, th.radius, th.surface);
    c.stroke_rrect(12.0, 60.0, w - 24.0, 112.0, th.radius, th.border_w, th.border);

    if let Some((he, hr)) = history.first() {
        let hist_s = format!("{} = {}", he, hr);
        c.draw_text_right(fonts, &hist_s, w - 24.0, 84.0, 13.0, false, th.muted);
    } else {
        c.draw_text_right(fonts, "Keypad 0-9 active  |  #: Sci", w - 24.0, 84.0, 12.0, false, th.muted);
    }

    let disp = if expr.is_empty() { "0" } else { expr };
    let font_sz = if disp.len() > 16 { 22.0 } else if disp.len() > 11 { 28.0 } else { 34.0 };
    c.draw_text_right(fonts, disp, w - 24.0, 128.0, font_sz, true, th.text);

    let preview = if !err_msg.is_empty() {
        err_msg.to_string()
    } else if !expr.is_empty() {
        match eval_expr(expr, ans) {
            Ok(v) => format!("= {}", fmt_num(v)),
            Err(_) => String::new(),
        }
    } else {
        String::new()
    };
    if !preview.is_empty() {
        let pcol = if !err_msg.is_empty() { th.danger } else { th.accent };
        c.draw_text_right(fonts, &preview, w - 24.0, 158.0, 16.0, true, pcol);
    }

    let pad_top = if sci_mode {
        let cw = (w - 20.0) / 6.0;
        for (i, tok) in KEYS_SCI.iter().enumerate() {
            let bx = 10.0 + (i as f32) * cw + 3.0;
            c.fill_rrect(bx, 180.0, cw - 6.0, 42.0, th.radius_sm, th.surface_hi);
            c.stroke_rrect(bx, 180.0, cw - 6.0, 42.0, th.radius_sm, th.border_w, th.border);
            let lbl = tok.trim_end_matches('(');
            c.draw_text_centered(fonts, lbl, bx + (cw - 6.0) * 0.5, 206.0, 13.0, true, th.accent);
        }
        232.0
    } else {
        184.0
    };

    let grid_h = (h - pad_top - 12.0).max(200.0);
    let row_h = grid_h / 5.0;
    let col_w = (w - 20.0) / 4.0;

    for r in 0..5 {
        for col in 0..4 {
            let idx = r * 4 + col;
            let lbl = KEYS_BASIC[idx];
            let bx = 10.0 + (col as f32) * col_w + 4.0;
            let by = pad_top + (r as f32) * row_h + 4.0;
            let bw = col_w - 8.0;
            let bh = row_h - 8.0;

            let is_eq = lbl == "=";
            let is_op = matches!(lbl, "/" | "*" | "-" | "+" | "(" | ")");
            let is_clear = matches!(lbl, "C" | "DEL");
            let is_foc = idx == focus;

            let bg = if is_eq {
                th.accent
            } else if is_op || is_clear {
                th.surface_hi
            } else {
                th.surface
            };
            let fg = if is_eq {
                th.accent_fg
            } else if is_clear {
                th.danger
            } else if is_op {
                th.accent
            } else {
                th.text
            };

            c.fill_rrect(bx, by, bw, bh, th.radius, bg);
            c.stroke_rrect(
                bx,
                by,
                bw,
                bh,
                th.radius,
                if is_foc { 2.5 } else { th.border_w },
                if is_foc { th.text } else { th.border },
            );
            c.draw_text_centered(
                fonts,
                lbl,
                bx + bw * 0.5,
                by + bh * 0.5 + 8.0,
                if lbl.len() > 1 { 17.0 } else { 22.0 },
                true,
                fg,
            );
        }
    }
}
