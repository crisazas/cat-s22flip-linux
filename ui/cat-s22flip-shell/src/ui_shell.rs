use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::gfx::{
    Canvas, FontCache, Rgba, C_AMBER, C_AMBER_DIM, C_BG, C_BLUE, C_BLUE_DIM, C_BORDER, C_GREEN,
    C_GREEN_DIM, C_MUTED, C_PURPLE, C_RED, C_RED_DIM, C_SURFACE, C_SURFACE_HI, C_TEXT,
};
use crate::sys::{
    bt_connect, bt_refresh, bt_scan_start, bt_toggle, claim_single_instance, haptic,
    launch_detached, launch_photos, modem_dial, modem_hangup, poll_fast, power_action,
    set_audio_port, set_brightness, set_volume, spawn_background_poller, toggle_kbd_bl, toggle_osk,
    toggle_torch, wifi_connect, wifi_scan, wifi_toggle, SysState,
};
use crate::wayland::{InputEvent, KeyAction, WaylandWindow, WindowMode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Quick,
    Phone,
    System,
}

#[derive(Clone, PartialEq, Eq)]
enum QuickSub {
    Main,
    WifiList,
    WifiPass(String),
    BtList,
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
}

struct AppTile {
    name: &'static str,
    icon: &'static str,
    color: Rgba,
    bg: Rgba,
}

const APPS: [AppTile; 9] = [
    AppTile { name: "Camera", icon: "camera", color: C_AMBER, bg: C_AMBER_DIM },
    AppTile { name: "Phone", icon: "phone", color: C_GREEN, bg: C_GREEN_DIM },
    AppTile { name: "Settings", icon: "settings", color: C_BLUE, bg: C_BLUE_DIM },
    AppTile { name: "Browser", icon: "browser", color: C_BLUE, bg: Rgba(16, 36, 56, 255) },
    AppTile { name: "Files", icon: "files", color: C_AMBER, bg: Rgba(46, 35, 16, 255) },
    AppTile { name: "Photos", icon: "photos", color: C_PURPLE, bg: Rgba(34, 24, 58, 255) },
    AppTile { name: "Terminal", icon: "terminal", color: C_TEXT, bg: Rgba(28, 34, 46, 255) },
    AppTile { name: "Calc", icon: "calc", color: C_BLUE, bg: Rgba(22, 34, 54, 255) },
    AppTile { name: "Torch", icon: "torch", color: C_AMBER, bg: C_AMBER_DIM },
];

pub fn run_shell(initial_tab: Tab) {
    claim_single_instance("/tmp/cat-s22flip-shell.pid");
    let state = Arc::new(Mutex::new(SysState::default()));
    {
        let mut st = state.lock().unwrap();
        poll_fast(&mut st);
    }
    spawn_background_poller(Arc::clone(&state));

    let title = match initial_tab {
        Tab::Quick => "Quick Settings",
        Tab::Phone => "Phone",
        Tab::System => "System",
        Tab::Home => "Cat S22 Home",
    };
    let app_id = match initial_tab {
        Tab::Quick => "cat-s22flip-settings",
        Tab::Phone => "cat-s22flip-dialer",
        _ => "cat-s22flip-home",
    };

    let mut win = WaylandWindow::connect(WindowMode::App {
        title: title.into(),
        app_id: app_id.into(),
    });
    let mut fonts = FontCache::load();
    let mut canvas = Canvas::new(win.state.width, win.state.height);

    let mut tab = initial_tab;
    let mut qsub = QuickSub::Main;
    let mut home_focus: usize = 0;
    let mut dial_num = String::new();
    let mut wifi_pass = String::new();
    let mut wifi_scroll: usize = 0;
    let mut dragging: Option<&'static str> = None;
    let mut power_confirm: Option<&'static str> = None;
    let mut last_tick = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;

    loop {
        let events = win.poll_events(80);
        if win.state.closed {
            break;
        }

        let w = win.state.width as f32;
        let h = win.state.height as f32;
        let nav_h = 62.0;
        let body_h = (h - nav_h).max(200.0);

        for ev in events {
            match ev {
                InputEvent::Close => return,
                InputEvent::TouchDown(x, y) => {
                    dragging = None;
                    if tab == Tab::Quick && qsub == QuickSub::Main {
                        let bl_r = RectF { x: 18.0, y: 66.0, w: w - 36.0, h: 46.0 };
                        let vol_r = RectF { x: 18.0, y: 142.0, w: w - 36.0, h: 46.0 };
                        if bl_r.contains(x, y) {
                            dragging = Some("bl");
                            apply_slider(&state, "bl", x, bl_r);
                            dirty = true;
                        } else if vol_r.contains(x, y) {
                            dragging = Some("vol");
                            apply_slider(&state, "vol", x, vol_r);
                            dirty = true;
                        }
                    }
                }
                InputEvent::TouchMove(x, _y) => {
                    if let Some(kind) = dragging {
                        let r = RectF { x: 18.0, y: 0.0, w: w - 36.0, h: 46.0 };
                        apply_slider(&state, kind, x, r);
                        dirty = true;
                    }
                }
                InputEvent::TouchUp(x, y) => {
                    if dragging.is_some() {
                        dragging = None;
                        dirty = true;
                        continue;
                    }
                    // Bottom navigation bar
                    if y >= body_h {
                        let tw = w / 4.0;
                        let idx = (x / tw).floor().clamp(0.0, 3.0) as usize;
                        tab = match idx {
                            0 => Tab::Home,
                            1 => Tab::Quick,
                            2 => Tab::Phone,
                            _ => Tab::System,
                        };
                        qsub = QuickSub::Main;
                        power_confirm = None;
                        haptic(20);
                        dirty = true;
                        continue;
                    }

                    match tab {
                        Tab::Home => {
                            // Torch pill on hero card
                            let torch_r = RectF { x: w - 130.0, y: 26.0, w: 102.0, h: 40.0 };
                            if torch_r.contains(x, y) {
                                toggle_torch(Arc::clone(&state));
                                dirty = true;
                                continue;
                            }
                            // 3x3 app grid
                            let pad = 12.0;
                            let gap = 10.0;
                            let gy0 = 132.0;
                            let cw = (w - pad * 2.0 - gap * 2.0) / 3.0;
                            let ch = ((body_h - gy0 - 12.0) - gap * 2.0) / 3.0;
                            for i in 0..9 {
                                let col = (i % 3) as f32;
                                let row = (i / 3) as f32;
                                let r = RectF {
                                    x: pad + col * (cw + gap),
                                    y: gy0 + row * (ch + gap),
                                    w: cw,
                                    h: ch,
                                };
                                if r.contains(x, y) {
                                    home_focus = i;
                                    activate_home_app(i, &state, &mut tab, &mut qsub);
                                    dirty = true;
                                    break;
                                }
                            }
                        }
                        Tab::Quick => match qsub.clone() {
                            QuickSub::Main => {
                                handle_quick_tap(
                                    x,
                                    y,
                                    w,
                                    &state,
                                    &mut qsub,
                                    &mut wifi_scroll,
                                );
                                dirty = true;
                            }
                            QuickSub::WifiList => {
                                handle_wifi_list_tap(
                                    x,
                                    y,
                                    w,
                                    body_h,
                                    &state,
                                    &mut qsub,
                                    &mut wifi_pass,
                                    &mut wifi_scroll,
                                );
                                dirty = true;
                            }
                            QuickSub::WifiPass(ssid) => {
                                handle_wifi_pass_tap(
                                    x,
                                    y,
                                    w,
                                    &state,
                                    &ssid,
                                    &mut qsub,
                                    &mut wifi_pass,
                                );
                                dirty = true;
                            }
                            QuickSub::BtList => {
                                handle_bt_list_tap(x, y, w, &state, &mut qsub);
                                dirty = true;
                            }
                        },
                        Tab::Phone => {
                            handle_phone_tap(x, y, w, body_h, &state, &mut dial_num);
                            dirty = true;
                        }
                        Tab::System => {
                            handle_system_tap(x, y, w, &mut power_confirm);
                            dirty = true;
                        }
                    }
                }
                InputEvent::Key(act) => {
                    dirty = true;
                    match tab {
                        Tab::Home => match act {
                            KeyAction::Up => home_focus = (home_focus + 6) % 9,
                            KeyAction::Down => home_focus = (home_focus + 3) % 9,
                            KeyAction::Left => home_focus = if home_focus % 3 == 0 { home_focus + 2 } else { home_focus - 1 },
                            KeyAction::Right => home_focus = if home_focus % 3 == 2 { home_focus - 2 } else { home_focus + 1 },
                            KeyAction::Enter => activate_home_app(home_focus, &state, &mut tab, &mut qsub),
                            KeyAction::Char(c) if ('1'..='9').contains(&c) => {
                                let idx = (c as usize) - ('1' as usize);
                                home_focus = idx;
                                activate_home_app(idx, &state, &mut tab, &mut qsub);
                            }
                            _ => {}
                        },
                        Tab::Quick => match qsub.clone() {
                            QuickSub::WifiPass(ssid) => match act {
                                KeyAction::Back => qsub = QuickSub::WifiList,
                                KeyAction::Backspace => {
                                    wifi_pass.pop();
                                }
                                KeyAction::Enter => {
                                    wifi_connect(Arc::clone(&state), ssid, wifi_pass.clone());
                                    qsub = QuickSub::WifiList;
                                }
                                KeyAction::Char(c) => {
                                    if wifi_pass.len() < 64 {
                                        wifi_pass.push(c);
                                    }
                                }
                                _ => {}
                            },
                            _ => {
                                if act == KeyAction::Back || act == KeyAction::Home {
                                    if qsub != QuickSub::Main {
                                        qsub = QuickSub::Main;
                                    } else {
                                        tab = Tab::Home;
                                    }
                                }
                            }
                        },
                        Tab::Phone => match act {
                            KeyAction::Back | KeyAction::Home => tab = Tab::Home,
                            KeyAction::Backspace => {
                                dial_num.pop();
                            }
                            KeyAction::Enter => modem_dial(Arc::clone(&state), dial_num.clone()),
                            KeyAction::Char(c)
                                if c.is_ascii_digit() || c == '*' || c == '#' || c == '+' =>
                            {
                                if dial_num.len() < 24 {
                                    dial_num.push(c);
                                }
                            }
                            _ => {}
                        },
                        Tab::System => {
                            if act == KeyAction::Back || act == KeyAction::Home {
                                tab = Tab::Home;
                                power_confirm = None;
                            }
                        }
                    }
                }
            }
        }

        if last_tick.elapsed() >= Duration::from_millis(750) {
            let mut st = state.lock().unwrap();
            poll_fast(&mut st);
            last_tick = Instant::now();
            dirty = true;
        }

        if dirty {
            let snap = state.lock().unwrap().clone();
            canvas.resize(win.state.width, win.state.height);
            canvas.clear(C_BG);
            match tab {
                Tab::Home => draw_home(&mut canvas, &mut fonts, &snap, home_focus, body_h),
                Tab::Quick => match &qsub {
                    QuickSub::Main => draw_quick_main(&mut canvas, &mut fonts, &snap),
                    QuickSub::WifiList => draw_wifi_list(&mut canvas, &mut fonts, &snap, wifi_scroll, body_h),
                    QuickSub::WifiPass(ssid) => draw_wifi_pass(&mut canvas, &mut fonts, ssid, &wifi_pass),
                    QuickSub::BtList => draw_bt_list(&mut canvas, &mut fonts, &snap),
                },
                Tab::Phone => draw_phone(&mut canvas, &mut fonts, &snap, &dial_num, body_h),
                Tab::System => draw_system(&mut canvas, &mut fonts, &snap, power_confirm),
            }
            draw_nav_bar(&mut canvas, &mut fonts, tab, body_h);
            win.present(&canvas);
            dirty = false;
        }
    }
}

fn apply_slider(state: &Arc<Mutex<SysState>>, kind: &str, x: f32, r: RectF) {
    let frac = ((x - r.x) / r.w).clamp(0.0, 1.0);
    if kind == "bl" {
        let max_v = state.lock().unwrap().brightness_max;
        let val = (20.0 + frac * (max_v - 20) as f32).round() as i32;
        state.lock().unwrap().brightness = val;
        set_brightness(val, max_v);
    } else if kind == "vol" {
        let pct = (frac * 100.0).round() as i32;
        state.lock().unwrap().volume_pct = pct;
        set_volume(pct);
    }
}

fn activate_home_app(
    idx: usize,
    state: &Arc<Mutex<SysState>>,
    tab: &mut Tab,
    qsub: &mut QuickSub,
) {
    haptic(30);
    match idx {
        0 => launch_detached("/usr/local/bin/cat-s22flip-shell", &["--camera"]),
        1 => *tab = Tab::Phone,
        2 => {
            *tab = Tab::Quick;
            *qsub = QuickSub::Main;
        }
        3 => launch_detached("netsurf", &[]),
        4 => launch_detached("pcmanfm", &[]),
        5 => launch_photos(),
        6 => launch_detached("foot", &[]),
        7 => launch_detached("galculator", &[]),
        8 => toggle_torch(Arc::clone(state)),
        _ => {}
    }
}

fn handle_quick_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    wifi_scroll: &mut usize,
) {
    // Audio output 3-way pills (y: 212..254)
    if y >= 212.0 && y <= 256.0 {
        let pw = (w - 48.0) / 3.0;
        if x < 16.0 + pw {
            set_audio_port(Arc::clone(state), "Speaker");
        } else if x < 24.0 + pw * 2.0 {
            set_audio_port(Arc::clone(state), "Earpiece");
        } else {
            set_audio_port(Arc::clone(state), "Headset");
        }
        haptic(25);
        return;
    }

    // 2x2 Quick Toggle Cards
    let cw = (w - 42.0) / 2.0;
    let r_wifi = RectF { x: 16.0, y: 274.0, w: cw, h: 96.0 };
    let r_bt = RectF { x: 26.0 + cw, y: 274.0, w: cw, h: 96.0 };
    let r_torch = RectF { x: 16.0, y: 380.0, w: cw, h: 74.0 };
    let r_kbd = RectF { x: 26.0 + cw, y: 380.0, w: cw, h: 74.0 };
    let r_cover = RectF { x: 16.0, y: 466.0, w: w - 32.0, h: 52.0 };

    if r_wifi.contains(x, y) {
        haptic(25);
        if y > r_wifi.y + 52.0 {
            *wifi_scroll = 0;
            *qsub = QuickSub::WifiList;
            wifi_scan(Arc::clone(state));
        } else {
            wifi_toggle(Arc::clone(state));
        }
    } else if r_bt.contains(x, y) {
        haptic(25);
        if y > r_bt.y + 52.0 {
            *qsub = QuickSub::BtList;
            bt_refresh(Arc::clone(state));
        } else {
            bt_toggle(Arc::clone(state));
        }
    } else if r_torch.contains(x, y) {
        toggle_torch(Arc::clone(state));
    } else if r_kbd.contains(x, y) {
        haptic(25);
        toggle_kbd_bl(Arc::clone(state));
    } else if r_cover.contains(x, y) {
        haptic(25);
        launch_detached("/usr/local/bin/cat-s22flip-cover-clock", &["show", "8"]);
    }
}

fn handle_wifi_list_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    state: &Arc<Mutex<SysState>>,
    qsub: &mut QuickSub,
    wifi_pass: &mut String,
    wifi_scroll: &mut usize,
) {
    // Top bar: Back (16..112), Scan (w-116..w-16)
    if y < 60.0 {
        if x < 120.0 {
            *qsub = QuickSub::Main;
        } else if x > w - 124.0 {
            wifi_scan(Arc::clone(state));
        }
        return;
    }
    // Pager at bottom of list
    if y > body_h - 54.0 {
        let len = state.lock().unwrap().wifi_nets.len();
        if x < w * 0.5 {
            *wifi_scroll = wifi_scroll.saturating_sub(5);
        } else if *wifi_scroll + 5 < len {
            *wifi_scroll += 5;
        }
        return;
    }
    // Network items (y = 88 + idx * 66)
    if y >= 88.0 {
        let idx = ((y - 88.0) / 66.0) as usize;
        let nets = state.lock().unwrap().wifi_nets.clone();
        if let Some(net) = nets.get(*wifi_scroll + idx) {
            haptic(25);
            if net.secure {
                wifi_pass.clear();
                *qsub = QuickSub::WifiPass(net.ssid.clone());
            } else {
                wifi_connect(Arc::clone(state), net.ssid.clone(), String::new());
            }
        }
    }
}

fn handle_wifi_pass_tap(
    x: f32,
    y: f32,
    w: f32,
    state: &Arc<Mutex<SysState>>,
    ssid: &str,
    qsub: &mut QuickSub,
    wifi_pass: &mut String,
) {
    if y < 60.0 && x < 120.0 {
        *qsub = QuickSub::WifiList;
        return;
    }
    // Touch keyboard toggle button (y: 224..274)
    if y >= 224.0 && y <= 274.0 {
        toggle_osk();
        return;
    }
    // Connect button (y: 292..348)
    if y >= 292.0 && y <= 348.0 {
        if x < w * 0.42 {
            wifi_pass.clear();
        } else {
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
) {
    if y < 60.0 {
        if x < 120.0 {
            *qsub = QuickSub::Main;
        } else if x > w - 124.0 {
            bt_scan_start(Arc::clone(state));
        }
        return;
    }
    if y >= 88.0 {
        let idx = ((y - 88.0) / 66.0) as usize;
        let devs = state.lock().unwrap().bt_devs.clone();
        if let Some(d) = devs.get(idx) {
            haptic(25);
            bt_connect(Arc::clone(state), d.mac.clone(), d.name.clone());
        }
    }
}

fn handle_phone_tap(
    x: f32,
    y: f32,
    w: f32,
    body_h: f32,
    state: &Arc<Mutex<SysState>>,
    dial_num: &mut String,
) {
    let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"];
    let pad_y0 = 136.0;
    let btn_area_h = (body_h - pad_y0 - 84.0).max(200.0);
    let cw = (w - 48.0) / 3.0;
    let ch = (btn_area_h - 30.0) / 4.0;

    if y >= pad_y0 && y < pad_y0 + btn_area_h {
        let col = ((x - 16.0) / (cw + 8.0)).floor() as i32;
        let row = ((y - pad_y0) / (ch + 10.0)).floor() as i32;
        if (0..3).contains(&col) && (0..4).contains(&row) {
            let idx = (row * 3 + col) as usize;
            if dial_num.len() < 24 {
                dial_num.push_str(keys[idx]);
                haptic(18);
            }
        }
        return;
    }
    // Bottom Call / Del / Hangup row
    if y >= body_h - 74.0 {
        haptic(30);
        if x < w * 0.28 {
            dial_num.pop();
        } else if x < w * 0.72 {
            modem_dial(Arc::clone(state), dial_num.clone());
        } else {
            dial_num.clear();
            modem_hangup(Arc::clone(state));
        }
    }
}

fn handle_system_tap(x: f32, y: f32, w: f32, power_confirm: &mut Option<&'static str>) {
    let r_susp = RectF { x: 16.0, y: 274.0, w: w - 32.0, h: 62.0 };
    let r_reb = RectF { x: 16.0, y: 350.0, w: w - 32.0, h: 62.0 };
    let r_off = RectF { x: 16.0, y: 426.0, w: w - 32.0, h: 62.0 };

    let chosen = if r_susp.contains(x, y) {
        Some("suspend")
    } else if r_reb.contains(x, y) {
        Some("reboot")
    } else if r_off.contains(x, y) {
        Some("poweroff")
    } else {
        None
    };

    if let Some(act) = chosen {
        haptic(35);
        if *power_confirm == Some(act) {
            *power_confirm = None;
            power_action(act);
        } else {
            *power_confirm = Some(act);
        }
    } else {
        *power_confirm = None;
    }
}

fn draw_home(c: &mut Canvas, fonts: &mut FontCache, st: &SysState, focus: usize, body_h: f32) {
    let w = c.w as f32;

    // Hero clock & status card
    c.fill_rrect(12.0, 12.0, w - 24.0, 108.0, 16.0, C_SURFACE);
    c.stroke_rrect(12.0, 12.0, w - 24.0, 108.0, 16.0, 1.5, C_BORDER);
    c.draw_text(fonts, &st.time_str, 28.0, 62.0, 44.0, true, C_TEXT);
    c.draw_text(fonts, &st.date_str, 30.0, 88.0, 16.0, false, C_AMBER);

    let net_txt = if !st.wifi_ssid.is_empty() {
        format!("Wi-Fi: {}", st.wifi_ssid)
    } else if st.wifi_enabled {
        "Wi-Fi: Not connected".into()
    } else {
        "Wi-Fi: Off".into()
    };
    c.draw_text(fonts, &net_txt, 30.0, 109.0, 13.0, false, C_MUTED);

    // Quick Torch pill inside hero card
    let (tbg, tfg, tlbl) = if st.torch_on {
        (C_AMBER, C_BG, "FLASH ON")
    } else {
        (C_SURFACE_HI, C_TEXT, "FLASH")
    };
    c.fill_rrect(w - 130.0, 26.0, 102.0, 40.0, 12.0, tbg);
    c.stroke_rrect(w - 130.0, 26.0, 102.0, 40.0, 12.0, 1.5, C_AMBER);
    c.draw_text_centered(fonts, tlbl, w - 79.0, 51.0, 13.5, true, tfg);

    // Battery summary pill below torch
    let bat_s = format!(
        "BAT {}%{}",
        st.bat_pct,
        if st.bat_charging { " CHG" } else { "" }
    );
    c.draw_text_right(fonts, &bat_s, w - 28.0, 96.0, 13.5, true, C_GREEN);

    // 3x3 App Grid
    let pad = 12.0;
    let gap = 10.0;
    let gy0 = 132.0;
    let cw = (w - pad * 2.0 - gap * 2.0) / 3.0;
    let ch = ((body_h - gy0 - 12.0) - gap * 2.0) / 3.0;

    for (i, app) in APPS.iter().enumerate() {
        let col = (i % 3) as f32;
        let row = (i / 3) as f32;
        let x = pad + col * (cw + gap);
        let y = gy0 + row * (ch + gap);
        let is_focus = i == focus;
        let is_torch_active = i == 8 && st.torch_on;

        let card_bg = if is_torch_active {
            C_AMBER_DIM
        } else if is_focus {
            C_SURFACE_HI
        } else {
            C_SURFACE
        };
        let border = if is_focus || is_torch_active {
            C_AMBER
        } else {
            C_BORDER
        };

        c.fill_rrect(x, y, cw, ch, 16.0, card_bg);
        c.stroke_rrect(x, y, cw, ch, 16.0, if is_focus { 2.5 } else { 1.5 }, border);

        // Keypad 1..9 subtle badge in top-left corner
        let num_s = format!("{}", i + 1);
        c.draw_text(fonts, &num_s, x + 10.0, y + 20.0, 12.0, true, C_MUTED);

        // Icon badge circle
        let icx = x + cw * 0.5;
        let icy = y + ch * 0.42;
        c.fill_circle(icx, icy, 26.0, app.bg);
        c.draw_icon(app.icon, icx, icy, 34.0, app.color);

        // Label
        let lbl = if is_torch_active { "Torch ON" } else { app.name };
        c.draw_text_centered(fonts, lbl, icx, y + ch - 15.0, 15.0, true, C_TEXT);
    }
}

fn draw_slider(
    c: &mut Canvas,
    fonts: &mut FontCache,
    label: &str,
    value_txt: &str,
    y: f32,
    frac: f32,
    fill_col: Rgba,
) {
    let w = c.w as f32;
    c.draw_text(fonts, label, 18.0, y + 18.0, 15.0, true, C_TEXT);
    c.draw_text_right(fonts, value_txt, w - 18.0, y + 18.0, 15.0, true, fill_col);

    let bx = 18.0;
    let by = y + 28.0;
    let bw = w - 36.0;
    let bh = 28.0;
    c.fill_rrect(bx, by, bw, bh, 14.0, C_SURFACE);
    c.stroke_rrect(bx, by, bw, bh, 14.0, 1.5, C_BORDER);
    let fw = (bw * frac.clamp(0.06, 1.0)).max(24.0);
    c.fill_rrect(bx, by, fw, bh, 14.0, fill_col);
    c.fill_circle(bx + fw - 14.0, by + 14.0, 10.0, C_TEXT);
}

fn draw_quick_main(c: &mut Canvas, fonts: &mut FontCache, st: &SysState) {
    let w = c.w as f32;
    c.draw_text(fonts, "Quick Settings", 18.0, 34.0, 22.0, true, C_AMBER);

    let bl_pct = ((st.brightness as f32 / st.brightness_max as f32) * 100.0).round() as i32;
    let bl_frac = (st.brightness - 20).max(0) as f32 / (st.brightness_max - 20).max(1) as f32;
    draw_slider(c, fonts, "Brightness (safe min)", &format!("{}%", bl_pct), 46.0, bl_frac, C_AMBER);

    let vol_frac = st.volume_pct as f32 / 100.0;
    draw_slider(c, fonts, "Volume", &format!("{}%", st.volume_pct), 122.0, vol_frac, C_BLUE);

    // Audio Output 3-pill selector
    c.draw_text(fonts, "Audio Output", 18.0, 204.0, 14.0, true, C_MUTED);
    let ports = ["Speaker", "Earpiece", "Headset"];
    let pw = (w - 48.0) / 3.0;
    for (i, p) in ports.iter().enumerate() {
        let px = 16.0 + (i as f32) * (pw + 8.0);
        let active = st.audio_port == *p;
        c.fill_rrect(px, 214.0, pw, 40.0, 10.0, if active { C_AMBER } else { C_SURFACE });
        c.stroke_rrect(px, 214.0, pw, 40.0, 10.0, 1.5, if active { C_AMBER } else { C_BORDER });
        c.draw_text_centered(
            fonts,
            p,
            px + pw * 0.5,
            240.0,
            14.5,
            true,
            if active { C_BG } else { C_TEXT },
        );
    }

    // 2x2 Toggle Tiles
    let cw = (w - 42.0) / 2.0;

    // Wi-Fi tile
    let w_bg = if st.wifi_enabled { C_GREEN_DIM } else { C_SURFACE };
    let w_bd = if st.wifi_enabled { C_GREEN } else { C_BORDER };
    c.fill_rrect(16.0, 274.0, cw, 96.0, 14.0, w_bg);
    c.stroke_rrect(16.0, 274.0, cw, 96.0, 14.0, 1.8, w_bd);
    c.draw_icon("wifi", 40.0, 300.0, 24.0, if st.wifi_enabled { C_GREEN } else { C_MUTED });
    c.draw_text(fonts, if st.wifi_enabled { "Wi-Fi ON" } else { "Wi-Fi OFF" }, 62.0, 305.0, 16.0, true, C_TEXT);
    let ssid_sub = if !st.wifi_ssid.is_empty() {
        st.wifi_ssid.chars().take(16).collect::<String>()
    } else {
        "Tap to toggle".into()
    };
    c.draw_text(fonts, &ssid_sub, 28.0, 326.0, 12.5, false, C_MUTED);
    c.fill_rrect(24.0, 336.0, cw - 16.0, 26.0, 8.0, C_SURFACE_HI);
    c.draw_text_centered(fonts, "Networks >", 16.0 + cw * 0.5, 354.0, 13.0, true, C_AMBER);

    // Bluetooth tile
    let b_bg = if st.bt_enabled { C_BLUE_DIM } else { C_SURFACE };
    let b_bd = if st.bt_enabled { C_BLUE } else { C_BORDER };
    let bx = 26.0 + cw;
    c.fill_rrect(bx, 274.0, cw, 96.0, 14.0, b_bg);
    c.stroke_rrect(bx, 274.0, cw, 96.0, 14.0, 1.8, b_bd);
    c.draw_icon("bt", bx + 24.0, 300.0, 24.0, if st.bt_enabled { C_BLUE } else { C_MUTED });
    c.draw_text(fonts, if st.bt_enabled { "BT ON" } else { "BT OFF" }, bx + 46.0, 305.0, 16.0, true, C_TEXT);
    c.draw_text(fonts, "Tap to toggle", bx + 12.0, 326.0, 12.5, false, C_MUTED);
    c.fill_rrect(bx + 8.0, 336.0, cw - 16.0, 26.0, 8.0, C_SURFACE_HI);
    c.draw_text_centered(fonts, "Devices >", bx + cw * 0.5, 354.0, 13.0, true, C_BLUE);

    // Torch tile
    c.fill_rrect(16.0, 380.0, cw, 74.0, 14.0, if st.torch_on { C_AMBER_DIM } else { C_SURFACE });
    c.stroke_rrect(16.0, 380.0, cw, 74.0, 14.0, 1.8, if st.torch_on { C_AMBER } else { C_BORDER });
    c.draw_icon("torch", 44.0, 417.0, 28.0, if st.torch_on { C_AMBER } else { C_MUTED });
    c.draw_text(fonts, if st.torch_on { "Flash ON" } else { "Flashlight" }, 68.0, 423.0, 16.0, true, C_TEXT);

    // Keypad backlight tile
    c.fill_rrect(bx, 380.0, cw, 74.0, 14.0, if st.kbd_bl_on { C_AMBER_DIM } else { C_SURFACE });
    c.stroke_rrect(bx, 380.0, cw, 74.0, 14.0, 1.8, if st.kbd_bl_on { C_AMBER } else { C_BORDER });
    c.draw_text_centered(
        fonts,
        if st.kbd_bl_on { "Keys Light ON" } else { "Keys Light OFF" },
        bx + cw * 0.5,
        423.0,
        15.0,
        true,
        C_TEXT,
    );

    // Cover Clock preview button
    c.fill_rrect(16.0, 466.0, w - 32.0, 52.0, 14.0, C_SURFACE);
    c.stroke_rrect(16.0, 466.0, w - 32.0, 52.0, 14.0, 1.5, C_BORDER);
    c.draw_text_centered(fonts, "Preview Outer Cover Clock (8s)", w * 0.5, 498.0, 15.0, true, C_TEXT);
}

fn draw_wifi_list(
    c: &mut Canvas,
    fonts: &mut FontCache,
    st: &SysState,
    scroll: usize,
    body_h: f32,
) {
    let w = c.w as f32;
    // Header
    c.fill_rrect(16.0, 12.0, 96.0, 42.0, 10.0, C_SURFACE);
    c.stroke_rrect(16.0, 12.0, 96.0, 42.0, 10.0, 1.5, C_BORDER);
    c.draw_text_centered(fonts, "< Back", 64.0, 39.0, 15.0, true, C_TEXT);

    c.draw_text_centered(fonts, "Wi-Fi Networks", w * 0.5, 39.0, 18.0, true, C_AMBER);

    c.fill_rrect(w - 112.0, 12.0, 96.0, 42.0, 10.0, C_AMBER);
    c.draw_text_centered(
        fonts,
        if st.wifi_scanning { "..." } else { "Scan" },
        w - 64.0,
        39.0,
        15.0,
        true,
        C_BG,
    );

    c.draw_text(fonts, &st.wifi_status, 18.0, 76.0, 13.5, false, C_MUTED);

    for (slot, net) in st.wifi_nets.iter().skip(scroll).take(5).enumerate() {
        let y = 88.0 + (slot as f32) * 66.0;
        let bg = if net.active { C_GREEN_DIM } else { C_SURFACE };
        let bd = if net.active { C_GREEN } else { C_BORDER };
        c.fill_rrect(16.0, y, w - 32.0, 58.0, 12.0, bg);
        c.stroke_rrect(16.0, y, w - 32.0, 58.0, 12.0, 1.5, bd);
        let name: String = net.ssid.chars().take(24).collect();
        c.draw_text(fonts, &name, 30.0, y + 26.0, 16.0, true, C_TEXT);
        let sub = format!(
            "{}  |  Signal {}%{}",
            if net.secure { "WPA" } else { "Open" },
            net.signal,
            if net.active { "  [Connected]" } else { "" }
        );
        c.draw_text(fonts, &sub, 30.0, y + 46.0, 12.5, false, if net.active { C_GREEN } else { C_MUTED });
    }

    // Pager
    let py = body_h - 48.0;
    c.fill_rrect(16.0, py, w * 0.5 - 22.0, 40.0, 10.0, C_SURFACE);
    c.draw_text_centered(fonts, "Prev", w * 0.25, py + 26.0, 14.5, true, C_TEXT);
    c.fill_rrect(w * 0.5 + 6.0, py, w * 0.5 - 22.0, 40.0, 10.0, C_SURFACE);
    c.draw_text_centered(fonts, "Next", w * 0.75, py + 26.0, 14.5, true, C_TEXT);
}

fn draw_wifi_pass(c: &mut Canvas, fonts: &mut FontCache, ssid: &str, pass: &str) {
    let w = c.w as f32;
    c.fill_rrect(16.0, 12.0, 96.0, 42.0, 10.0, C_SURFACE);
    c.stroke_rrect(16.0, 12.0, 96.0, 42.0, 10.0, 1.5, C_BORDER);
    c.draw_text_centered(fonts, "< Back", 64.0, 39.0, 15.0, true, C_TEXT);

    c.draw_text(fonts, "Connect to Wi-Fi:", 18.0, 92.0, 15.0, false, C_MUTED);
    c.draw_text(fonts, ssid, 18.0, 122.0, 22.0, true, C_AMBER);

    // Password input box
    c.fill_rrect(16.0, 146.0, w - 32.0, 58.0, 12.0, C_SURFACE);
    c.stroke_rrect(16.0, 146.0, w - 32.0, 58.0, 12.0, 2.0, C_AMBER);
    let shown = if pass.is_empty() {
        "Type password (keypad or OSK)...".to_string()
    } else {
        format!("{}_", pass)
    };
    c.draw_text(
        fonts,
        &shown,
        28.0,
        182.0,
        17.0,
        !pass.is_empty(),
        if pass.is_empty() { C_MUTED } else { C_TEXT },
    );

    // Toggle Touch Keyboard button
    c.fill_rrect(16.0, 224.0, w - 32.0, 50.0, 12.0, C_SURFACE_HI);
    c.stroke_rrect(16.0, 224.0, w - 32.0, 50.0, 12.0, 1.5, C_BLUE);
    c.draw_text_centered(fonts, "Toggle On-Screen Keyboard", w * 0.5, 255.0, 15.5, true, C_BLUE);

    // Clear / Connect row
    c.fill_rrect(16.0, 292.0, w * 0.38, 56.0, 12.0, C_RED_DIM);
    c.stroke_rrect(16.0, 292.0, w * 0.38, 56.0, 12.0, 1.5, C_RED);
    c.draw_text_centered(fonts, "Clear", 16.0 + w * 0.19, 326.0, 16.0, true, C_TEXT);

    c.fill_rrect(28.0 + w * 0.38, 292.0, w - 44.0 - w * 0.38, 56.0, 12.0, C_GREEN);
    c.draw_text_centered(
        fonts,
        "CONNECT",
        28.0 + w * 0.38 + (w - 44.0 - w * 0.38) * 0.5,
        326.0,
        17.0,
        true,
        C_BG,
    );
}

fn draw_bt_list(c: &mut Canvas, fonts: &mut FontCache, st: &SysState) {
    let w = c.w as f32;
    c.fill_rrect(16.0, 12.0, 96.0, 42.0, 10.0, C_SURFACE);
    c.stroke_rrect(16.0, 12.0, 96.0, 42.0, 10.0, 1.5, C_BORDER);
    c.draw_text_centered(fonts, "< Back", 64.0, 39.0, 15.0, true, C_TEXT);

    c.draw_text_centered(fonts, "Bluetooth", w * 0.5, 39.0, 18.0, true, C_BLUE);

    c.fill_rrect(w - 112.0, 12.0, 96.0, 42.0, 10.0, C_BLUE);
    c.draw_text_centered(fonts, "Scan", w - 64.0, 39.0, 15.0, true, C_BG);

    c.draw_text(fonts, &st.bt_status, 18.0, 76.0, 13.5, false, C_MUTED);

    for (slot, d) in st.bt_devs.iter().take(6).enumerate() {
        let y = 88.0 + (slot as f32) * 66.0;
        let bg = if d.connected { C_BLUE_DIM } else { C_SURFACE };
        let bd = if d.connected { C_BLUE } else { C_BORDER };
        c.fill_rrect(16.0, y, w - 32.0, 58.0, 12.0, bg);
        c.stroke_rrect(16.0, y, w - 32.0, 58.0, 12.0, 1.5, bd);
        c.draw_text(fonts, &d.name, 30.0, y + 26.0, 16.0, true, C_TEXT);
        let sub = format!(
            "{}{}",
            d.mac,
            if d.connected { "  [Connected]" } else { "  (Tap to connect)" }
        );
        c.draw_text(fonts, &sub, 30.0, y + 46.0, 12.5, false, if d.connected { C_BLUE } else { C_MUTED });
    }
}

fn draw_phone(c: &mut Canvas, fonts: &mut FontCache, st: &SysState, dial_num: &str, body_h: f32) {
    let w = c.w as f32;
    // Modem status pill
    c.fill_rrect(16.0, 12.0, w - 32.0, 36.0, 10.0, C_SURFACE);
    c.draw_text_centered(fonts, &st.modem_summary, w * 0.5, 35.0, 13.5, true, C_AMBER);

    // Number display
    c.fill_rrect(16.0, 58.0, w - 32.0, 64.0, 14.0, C_SURFACE);
    c.stroke_rrect(16.0, 58.0, w - 32.0, 64.0, 14.0, 2.0, C_AMBER);
    let shown = if dial_num.is_empty() { "Enter number..." } else { dial_num };
    c.draw_text_centered(
        fonts,
        shown,
        w * 0.5,
        100.0,
        if dial_num.is_empty() { 19.0 } else { 30.0 },
        true,
        if dial_num.is_empty() { C_MUTED } else { C_TEXT },
    );

    // 3x4 keypad
    let keys = [
        ("1", ""), ("2", "ABC"), ("3", "DEF"),
        ("4", "GHI"), ("5", "JKL"), ("6", "MNO"),
        ("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ"),
        ("*", ""), ("0", "+"), ("#", ""),
    ];
    let pad_y0 = 136.0;
    let btn_area_h = (body_h - pad_y0 - 84.0).max(200.0);
    let cw = (w - 48.0) / 3.0;
    let ch = (btn_area_h - 30.0) / 4.0;

    for (i, (num, sub)) in keys.iter().enumerate() {
        let col = (i % 3) as f32;
        let row = (i / 3) as f32;
        let x = 16.0 + col * (cw + 8.0);
        let y = pad_y0 + row * (ch + 10.0);
        c.fill_rrect(x, y, cw, ch, 12.0, C_SURFACE);
        c.stroke_rrect(x, y, cw, ch, 12.0, 1.5, C_BORDER);
        c.draw_text_centered(fonts, num, x + cw * 0.5, y + ch * 0.52, 24.0, true, C_TEXT);
        if !sub.is_empty() {
            c.draw_text_centered(fonts, sub, x + cw * 0.5, y + ch - 8.0, 10.5, false, C_MUTED);
        }
    }

    // Bottom Action row: Del | CALL | End
    let ay = body_h - 70.0;
    c.fill_rrect(16.0, ay, w * 0.25, 56.0, 14.0, C_SURFACE_HI);
    c.draw_text_centered(fonts, "DEL", 16.0 + w * 0.125, ay + 35.0, 16.0, true, C_TEXT);

    c.fill_rrect(24.0 + w * 0.25, ay, w * 0.44, 56.0, 14.0, C_GREEN);
    c.draw_text_centered(fonts, "CALL", 24.0 + w * 0.47, ay + 36.0, 20.0, true, C_BG);

    let ex = 32.0 + w * 0.69;
    let ew = w - ex - 16.0;
    c.fill_rrect(ex, ay, ew, 56.0, 14.0, C_RED);
    c.draw_text_centered(fonts, "END", ex + ew * 0.5, ay + 35.0, 16.0, true, C_TEXT);
}

fn draw_system(c: &mut Canvas, fonts: &mut FontCache, st: &SysState, confirm: Option<&str>) {
    let w = c.w as f32;
    c.draw_text(fonts, "Cat S22 Flip System", 18.0, 34.0, 22.0, true, C_AMBER);

    // Hardware status card
    c.fill_rrect(16.0, 50.0, w - 32.0, 204.0, 14.0, C_SURFACE);
    c.stroke_rrect(16.0, 50.0, w - 32.0, 204.0, 14.0, 1.5, C_BORDER);

    let rows = [
        ("Kernel", format!("Linux {} (QM215 arm64)", st.kernel_ver)),
        ("Memory", format!("{} / {} MiB used", st.ram_used_mb, st.ram_total_mb)),
        ("Battery", format!("{}% ({})  |  CPU {} C", st.bat_pct, if st.bat_charging { "Charging" } else { "Battery" }, st.cpu_temp_c)),
        ("Uptime", st.uptime_str.clone()),
        ("Wi-Fi IP", st.ip_wlan.clone()),
        ("USB IP", st.ip_usb.clone()),
        ("Cameras", "Rear 5MP GC5035 + Front 2MP GC02M2".into()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 78.0 + (i as f32) * 26.0;
        c.draw_text(fonts, k, 28.0, y, 13.5, true, C_MUTED);
        c.draw_text_right(fonts, v, w - 28.0, y, 13.5, true, C_TEXT);
    }

    let btns = [
        ("suspend", "Suspend (Sleep)", "Tap again to SUSPEND", 274.0, C_BLUE_DIM, C_BLUE),
        ("reboot", "Reboot Phone", "Tap again to REBOOT", 350.0, C_AMBER_DIM, C_AMBER),
        ("poweroff", "Power Off", "Tap again to POWER OFF", 426.0, C_RED_DIM, C_RED),
    ];
    for (id, lbl, clbl, y, bg, bd) in btns {
        let is_c = confirm == Some(id);
        c.fill_rrect(16.0, y, w - 32.0, 62.0, 14.0, if is_c { bd } else { bg });
        c.stroke_rrect(16.0, y, w - 32.0, 62.0, 14.0, 2.0, bd);
        c.draw_text_centered(
            fonts,
            if is_c { clbl } else { lbl },
            w * 0.5,
            y + 38.0,
            17.0,
            true,
            if is_c && id != "poweroff" { C_BG } else { C_TEXT },
        );
    }
}

fn draw_nav_bar(c: &mut Canvas, fonts: &mut FontCache, active: Tab, body_h: f32) {
    let w = c.w as f32;
    let h = c.h as f32;
    let nh = h - body_h;
    c.fill_rect(0.0, body_h, w, nh, Rgba(14, 19, 28, 255));
    c.fill_rect(0.0, body_h, w, 1.5, C_BORDER);

    let items = [
        (Tab::Home, "Home", "home"),
        (Tab::Quick, "Quick", "settings"),
        (Tab::Phone, "Phone", "phone"),
        (Tab::System, "System", "power"),
    ];
    let tw = w / 4.0;
    for (i, (t, lbl, icon)) in items.iter().enumerate() {
        let cx = (i as f32 + 0.5) * tw;
        let is_act = *t == active;
        let col = if is_act { C_AMBER } else { C_MUTED };
        if is_act {
            c.fill_rrect(cx - 32.0, body_h + 2.0, 64.0, 3.0, 1.5, C_AMBER);
        }
        c.draw_icon(icon, cx, body_h + 24.0, 22.0, col);
        c.draw_text_centered(fonts, lbl, cx, body_h + 52.0, 12.5, is_act, col);
    }
}
