use std::ffi::CString;
use std::os::fd::RawFd;
use std::ptr;
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, FontCache, Rgba};
use crate::sway::sway_cmd;
use crate::sys::{claim_single_instance, haptic_if, set_input_mode_req, toggle_osk};
use crate::theme::{Prefs, Theme};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    fg: u8,
    bg: u8,
    bold: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: 7,
            bg: 0,
            bold: false,
        }
    }
}

struct TermGrid {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
    cx: usize,
    cy: usize,
    fg: u8,
    bg: u8,
    bold: bool,
    esc_state: u8, // 0=normal, 1=ESC, 2=CSI, 3=OSC
    csi_buf: String,
}

impl TermGrid {
    fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); cols * rows],
            cx: 0,
            cy: 0,
            fg: 7,
            bg: 0,
            bold: false,
            esc_state: 0,
            csi_buf: String::new(),
        }
    }

    fn scroll_up(&mut self) {
        let row_len = self.cols;
        self.cells.copy_within(row_len.., 0);
        let start = (self.rows - 1) * row_len;
        for c in &mut self.cells[start..] {
            *c = Cell::default();
        }
    }

    fn newline(&mut self) {
        if self.cy + 1 >= self.rows {
            self.scroll_up();
        } else {
            self.cy += 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        if self.cx >= self.cols {
            self.cx = 0;
            self.newline();
        }
        let idx = self.cy * self.cols + self.cx;
        self.cells[idx] = Cell {
            ch,
            fg: self.fg,
            bg: self.bg,
            bold: self.bold,
        };
        self.cx += 1;
    }

    fn clear_all(&mut self) {
        for c in &mut self.cells {
            *c = Cell::default();
        }
    }

    fn clear_line_from_cursor(&mut self) {
        let start = self.cy * self.cols + self.cx;
        let end = ((self.cy + 1) * self.cols).min(self.cells.len());
        for c in &mut self.cells[start..end] {
            *c = Cell::default();
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        let s = String::from_utf8_lossy(bytes);
        for ch in s.chars() {
            match self.esc_state {
                0 => match ch {
                    '\x1b' => self.esc_state = 1,
                    '\r' => self.cx = 0,
                    '\n' => self.newline(),
                    '\x08' => self.cx = self.cx.saturating_sub(1),
                    '\t' => {
                        let next = ((self.cx / 8) + 1) * 8;
                        self.cx = next.min(self.cols - 1);
                    }
                    '\x07' => {}
                    c if !c.is_control() => self.put_char(c),
                    _ => {}
                },
                1 => match ch {
                    '[' => {
                        self.esc_state = 2;
                        self.csi_buf.clear();
                    }
                    ']' => {
                        self.esc_state = 3;
                        self.csi_buf.clear();
                    }
                    _ => self.esc_state = 0,
                },
                3 => {
                    // OSC sequence ends with BEL or ST
                    if ch == '\x07' || ch == '\\' {
                        self.esc_state = 0;
                    }
                }
                2 => {
                    if ch.is_ascii_alphabetic() || ch == '@' || ch == '`' {
                        let params = self.csi_buf.clone();
                        self.handle_csi(ch, &params);
                        self.esc_state = 0;
                    } else if self.csi_buf.len() < 32 {
                        self.csi_buf.push(ch);
                    } else {
                        self.esc_state = 0;
                    }
                }
                _ => self.esc_state = 0,
            }
        }
    }

    fn handle_csi(&mut self, cmd: char, params: &str) {
        let clean = params.trim_start_matches('?');
        let nums: Vec<usize> = if clean.is_empty() {
            Vec::new()
        } else {
            clean
                .split(';')
                .map(|p| p.parse::<usize>().unwrap_or(0))
                .collect()
        };
        let p0 = nums.first().copied().unwrap_or(0);
        let p1 = nums.get(1).copied().unwrap_or(0);
        match cmd {
            'A' => self.cy = self.cy.saturating_sub(p0.max(1)),
            'B' => self.cy = (self.cy + p0.max(1)).min(self.rows - 1),
            'C' => self.cx = (self.cx + p0.max(1)).min(self.cols - 1),
            'D' => self.cx = self.cx.saturating_sub(p0.max(1)),
            'H' | 'f' => {
                self.cy = p0.saturating_sub(1).min(self.rows - 1);
                self.cx = p1.saturating_sub(1).min(self.cols - 1);
            }
            'J' => {
                if p0 == 2 || p0 == 3 {
                    self.clear_all();
                } else if p0 == 0 {
                    let start = (self.cy * self.cols + self.cx).min(self.cells.len());
                    for c in &mut self.cells[start..] {
                        *c = Cell::default();
                    }
                }
            }
            'K' => {
                if p0 == 0 {
                    self.clear_line_from_cursor();
                } else if p0 == 2 {
                    let start = self.cy * self.cols;
                    let end = ((self.cy + 1) * self.cols).min(self.cells.len());
                    for c in &mut self.cells[start..end] {
                        *c = Cell::default();
                    }
                }
            }
            'm' => {
                if nums.is_empty() {
                    self.fg = 7;
                    self.bg = 0;
                    self.bold = false;
                } else {
                    for &n in &nums {
                        match n {
                            0 => {
                                self.fg = 7;
                                self.bg = 0;
                                self.bold = false;
                            }
                            1 => self.bold = true,
                            22 => self.bold = false,
                            30..=37 => self.fg = (n - 30) as u8,
                            90..=97 => self.fg = (n - 90 + 8) as u8,
                            39 => self.fg = 7,
                            40..=47 => self.bg = (n - 40) as u8,
                            49 => self.bg = 0,
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn spawn_pty(cols: u16, rows: u16) -> Option<(RawFd, libc::pid_t)> {
    unsafe {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let mut ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        if libc::openpty(&mut master, &mut slave, ptr::null_mut(), ptr::null_mut(), &mut ws) != 0 {
            return None;
        }
        let pid = libc::fork();
        if pid < 0 {
            libc::close(master);
            libc::close(slave);
            return None;
        }
        if pid == 0 {
            libc::close(master);
            libc::setsid();
            libc::ioctl(slave, libc::TIOCSCTTY as _, 0);
            libc::dup2(slave, 0);
            libc::dup2(slave, 1);
            libc::dup2(slave, 2);
            if slave > 2 {
                libc::close(slave);
            }
            std::env::set_var("TERM", "xterm");
            if let Ok(home) = std::env::var("HOME") {
                let _ = std::env::set_current_dir(&home);
            }
            let sh = CString::new("/bin/sh").unwrap();
            let arg0 = CString::new("sh").unwrap();
            let argv = [arg0.as_ptr(), ptr::null()];
            libc::execvp(sh.as_ptr(), argv.as_ptr());
            libc::_exit(127);
        }
        libc::close(slave);
        let flags = libc::fcntl(master, libc::F_GETFL);
        libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
        Some((master, pid))
    }
}

fn pty_write(fd: RawFd, data: &[u8]) {
    unsafe {
        let _ = libc::write(fd, data.as_ptr() as *const libc::c_void, data.len());
    }
}

fn ansi_color(idx: u8, th: &Theme) -> Rgba {
    match idx {
        0 => th.bg,
        1 => Rgba(240, 82, 82, 255),
        2 => Rgba(74, 222, 128, 255),
        3 => Rgba(250, 204, 21, 255),
        4 => Rgba(96, 165, 250, 255),
        5 => Rgba(216, 118, 255, 255),
        6 => Rgba(56, 220, 232, 255),
        7 => th.text,
        8 => th.muted,
        9 => Rgba(255, 110, 110, 255),
        10 => Rgba(120, 255, 160, 255),
        11 => Rgba(255, 228, 95, 255),
        12 => Rgba(130, 195, 255, 255),
        13 => Rgba(235, 160, 255, 255),
        14 => Rgba(110, 240, 255, 255),
        _ => th.text,
    }
}

const TOOLBAR_R1: [&str; 7] = ["ESC", "TAB", "CTRL", "UP", "DN", "LT", "RT"];
const TOOLBAR_R2: [&str; 7] = ["/", "-", "~", "|", ";", "OSK", "EXIT"];

pub fn run_terminal() {
    claim_single_instance("/tmp/cat-s22flip-terminal.pid");
    set_input_mode_req("abc");

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: "Terminal".into(),
        app_id: "cat-s22flip-terminal".into(),
    });
    let mut fonts = FontCache::load_mono();
    let mut canvas = Canvas::new(win.state.width, win.state.height);
    let mut prefs = Prefs::load();

    let cols = 52usize;
    let rows = 25usize;
    let mut grid = TermGrid::new(cols, rows);
    let Some((master_fd, child_pid)) = spawn_pty(cols as u16, rows as u16) else {
        return;
    };

    let mut ctrl_armed = false;
    let mut dirty = true;
    let mut last_blink = Instant::now();
    let mut cursor_on = true;
    let mut buf = [0u8; 4096];

    loop {
        // Drain PTY output
        loop {
            let n = unsafe { libc::read(master_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n > 0 {
                grid.feed(&buf[..n as usize]);
                dirty = true;
            } else if n == 0 {
                win.state.closed = true;
                break;
            } else {
                break;
            }
        }
        if win.state.closed {
            break;
        }

        // Check if shell exited
        let mut status: libc::c_int = 0;
        let waited = unsafe { libc::waitpid(child_pid, &mut status, libc::WNOHANG) };
        if waited == child_pid {
            break;
        }

        let events = win.poll_events(40);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let tb_top = h - 86.0;

        for ev in events {
            match ev {
                InputEvent::Close => win.state.closed = true,
                InputEvent::Key(act) => match act {
                    KeyAction::Char(ch) => {
                        if ctrl_armed {
                            let b = (ch.to_ascii_lowercase() as u8).wrapping_sub(b'a').wrapping_add(1);
                            if b <= 26 {
                                pty_write(master_fd, &[b]);
                            }
                            ctrl_armed = false;
                            dirty = true;
                        } else {
                            let mut s = [0u8; 4];
                            let enc = ch.encode_utf8(&mut s);
                            pty_write(master_fd, enc.as_bytes());
                        }
                    }
                    KeyAction::Enter => pty_write(master_fd, b"\r"),
                    KeyAction::Backspace => pty_write(master_fd, b"\x7f"),
                    KeyAction::Tab => pty_write(master_fd, b"\t"),
                    KeyAction::Up => pty_write(master_fd, b"\x1b[A"),
                    KeyAction::Down => pty_write(master_fd, b"\x1b[B"),
                    KeyAction::Right => pty_write(master_fd, b"\x1b[C"),
                    KeyAction::Left => pty_write(master_fd, b"\x1b[D"),
                    KeyAction::Back | KeyAction::Home => {
                        sway_cmd("workspace number 1");
                    }
                    _ => {}
                },
                InputEvent::TouchUp(x, y) => {
                    haptic_if(prefs.haptics, 12);
                    if y < 44.0 && x < 84.0 {
                        sway_cmd("workspace number 1");
                    } else if y >= tb_top {
                        let col = (((x - 6.0) / ((w - 12.0) / 7.0)).floor() as i32).clamp(0, 6) as usize;
                        let is_row2 = y >= tb_top + 42.0;
                        if !is_row2 {
                            match TOOLBAR_R1[col] {
                                "ESC" => pty_write(master_fd, b"\x1b"),
                                "TAB" => pty_write(master_fd, b"\t"),
                                "CTRL" => {
                                    ctrl_armed = !ctrl_armed;
                                    dirty = true;
                                }
                                "UP" => pty_write(master_fd, b"\x1b[A"),
                                "DN" => pty_write(master_fd, b"\x1b[B"),
                                "LT" => pty_write(master_fd, b"\x1b[D"),
                                "RT" => pty_write(master_fd, b"\x1b[C"),
                                _ => {}
                            }
                        } else {
                            match TOOLBAR_R2[col] {
                                "OSK" => toggle_osk(),
                                "EXIT" => {
                                    win.state.closed = true;
                                }
                                sym => pty_write(master_fd, sym.as_bytes()),
                            }
                        }
                    } else {
                        // Tapping terminal screen toggles OSK for quick typing
                        toggle_osk();
                    }
                }
                _ => {}
            }
        }

        if last_blink.elapsed() >= Duration::from_millis(550) {
            last_blink = Instant::now();
            cursor_on = !cursor_on;
            let np = Prefs::load();
            if np != prefs {
                prefs = np;
            }
            dirty = true;
        }

        if dirty {
            let th = prefs.theme_colors();
            canvas.resize(win.state.width, win.state.height);
            draw_terminal(&mut canvas, &mut fonts, &th, &grid, ctrl_armed, cursor_on);
            win.present(&canvas);
            dirty = false;
        }
    }

    unsafe {
        libc::kill(child_pid, libc::SIGHUP);
        libc::close(master_fd);
    }
}

fn draw_terminal(
    c: &mut Canvas,
    fonts: &mut FontCache,
    th: &Theme,
    grid: &TermGrid,
    ctrl_armed: bool,
    cursor_on: bool,
) {
    let w = c.w as f32;
    let h = c.h as f32;
    c.clear(th.bg);

    // Compact header
    c.fill_rect(0.0, 0.0, w, 42.0, th.bar_bg);
    c.fill_rect(0.0, 41.0, w, th.border_w, th.border);
    c.fill_rrect(8.0, 6.0, 68.0, 30.0, th.radius_sm, th.surface_hi);
    c.draw_text_centered(fonts, "< Home", 42.0, 26.0, 12.5, true, th.text);
    c.draw_text_centered(fonts, "Terminal (/bin/sh)", w * 0.5, 26.0, 14.5, true, th.accent);
    if ctrl_armed {
        c.fill_rrect(w - 72.0, 6.0, 64.0, 30.0, th.radius_sm, th.accent);
        c.draw_text_centered(fonts, "CTRL", w - 40.0, 26.0, 12.0, true, th.accent_fg);
    }

    // Character grid
    let pad_x = 8.0;
    let top_y = 48.0;
    let cw = (w - 16.0) / (grid.cols as f32);
    let ch_h = ((h - 86.0 - top_y) / (grid.rows as f32)).max(14.0);
    let mut sbuf = [0u8; 4];

    for r in 0..grid.rows {
        let ry = top_y + (r as f32) * ch_h;
        for col in 0..grid.cols {
            let cell = grid.cells[r * grid.cols + col];
            let rx = pad_x + (col as f32) * cw;
            if cell.bg != 0 {
                c.fill_rect(rx, ry, cw + 0.5, ch_h, ansi_color(cell.bg, th));
            }
            if cell.ch != ' ' {
                let s = cell.ch.encode_utf8(&mut sbuf);
                c.draw_text(fonts, s, rx, ry + ch_h - 4.0, 13.5, cell.bold, ansi_color(cell.fg, th));
            }
        }
    }

    // Cursor
    if cursor_on {
        let cx = pad_x + (grid.cx.min(grid.cols - 1) as f32) * cw;
        let cy = top_y + (grid.cy.min(grid.rows - 1) as f32) * ch_h;
        c.fill_rect(cx, cy + 1.0, cw.max(7.0), ch_h - 2.0, Rgba(th.accent.0, th.accent.1, th.accent.2, 185));
    }

    // Bottom 2-row tactile quick-key toolbar
    let tb_top = h - 86.0;
    c.fill_rect(0.0, tb_top, w, 86.0, th.bar_bg);
    c.fill_rect(0.0, tb_top, w, th.border_w, th.border);
    let bw = (w - 12.0) / 7.0;
    for (r_idx, row_keys) in [TOOLBAR_R1, TOOLBAR_R2].iter().enumerate() {
        let by = tb_top + 4.0 + (r_idx as f32) * 40.0;
        for (i, lbl) in row_keys.iter().enumerate() {
            let bx = 6.0 + (i as f32) * bw + 2.0;
            let is_ctrl_on = *lbl == "CTRL" && ctrl_armed;
            let is_exit = *lbl == "EXIT";
            let bg = if is_ctrl_on {
                th.accent
            } else if is_exit {
                th.surface_hi
            } else {
                th.surface
            };
            let fg = if is_ctrl_on {
                th.accent_fg
            } else if is_exit {
                th.danger
            } else if *lbl == "OSK" {
                th.accent
            } else {
                th.text
            };
            c.fill_rrect(bx, by, bw - 4.0, 35.0, th.radius_sm, bg);
            c.stroke_rrect(bx, by, bw - 4.0, 35.0, th.radius_sm, 1.0, th.border);
            c.draw_text_centered(fonts, lbl, bx + (bw - 4.0) * 0.5, by + 23.0, 12.0, true, fg);
        }
    }
}
