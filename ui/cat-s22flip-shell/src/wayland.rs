use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::ptr;
use std::time::{Duration, Instant};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
    wl_surface, wl_touch,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use crate::gfx::Canvas;

#[derive(Clone, Debug)]
pub enum InputEvent {
    TouchDown(f32, f32),
    TouchMove(f32, f32),
    TouchUp(f32, f32),
    Key(KeyAction),
    KeyRelease(KeyAction),
    FocusGained,
    FocusLost,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    Backspace,
    Home,
    Call,
    Tasks,
    Tab,
    SoftLeft,
    SoftRight,
    Char(char),
}

pub enum WindowMode {
    TopBar { height: u32 },
    App { title: String, app_id: String },
}

struct ShmSlot {
    _fd: OwnedFd,
    ptr: *mut u8,
    len: usize,
    _pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
    w: u32,
    h: u32,
}

impl Drop for ShmSlot {
    fn drop(&mut self) {
        self.buffer.destroy();
        if !self.ptr.is_null() {
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
            }
        }
    }
}

impl ShmSlot {
    fn new(shm: &wl_shm::WlShm, qh: &QueueHandle<WlState>, w: u32, h: u32) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let stride = (w * 4) as i32;
        let len = (w as usize) * (h as usize) * 4;
        let fd_raw = unsafe {
            let name = b"cat-s22flip-shm\0";
            let fd = libc::memfd_create(name.as_ptr() as *const libc::c_char, libc::MFD_CLOEXEC);
            assert!(fd >= 0, "memfd_create failed");
            assert!(libc::ftruncate(fd, len as libc::off_t) == 0, "ftruncate failed");
            fd
        };
        let ptr = unsafe {
            let p = libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd_raw,
                0,
            );
            assert!(p != libc::MAP_FAILED, "mmap failed");
            p as *mut u8
        };
        let owned = unsafe { <OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd_raw) };
        let bfd = unsafe { BorrowedFd::borrow_raw(owned.as_raw_fd()) };
        let pool = shm.create_pool(bfd, len as i32, qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, stride, wl_shm::Format::Xrgb8888, qh, ());
        Self {
            _fd: owned,
            ptr,
            len,
            _pool: pool,
            buffer,
            w,
            h,
        }
    }

    fn slice_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

pub struct WlState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    _touch: Option<wl_touch::WlTouch>,
    _pointer: Option<wl_pointer::WlPointer>,
    _keyboard: Option<wl_keyboard::WlKeyboard>,

    pub width: u32,
    pub height: u32,
    pub configured: bool,
    pub closed: bool,
    pub events: Vec<InputEvent>,

    active_touch_id: Option<i32>,
    last_touch_x: f32,
    last_touch_y: f32,
    ptr_x: f32,
    ptr_y: f32,
    ptr_down: bool,
    shift_down: bool,
    held_repeat_key: Option<KeyAction>,
    next_repeat_at: Option<Instant>,
}

impl WlState {
    fn new(w: u32, h: u32) -> Self {
        Self {
            compositor: None,
            shm: None,
            seat: None,
            wm_base: None,
            layer_shell: None,
            _touch: None,
            _pointer: None,
            _keyboard: None,
            width: w,
            height: h,
            configured: false,
            closed: false,
            events: Vec::new(),
            active_touch_id: None,
            last_touch_x: 0.0,
            last_touch_y: 0.0,
            ptr_x: 0.0,
            ptr_y: 0.0,
            ptr_down: false,
            shift_down: false,
            held_repeat_key: None,
            next_repeat_at: None,
        }
    }
}

fn is_repeatable_key(act: KeyAction) -> bool {
    matches!(
        act,
        KeyAction::Up
            | KeyAction::Down
            | KeyAction::Left
            | KeyAction::Right
            | KeyAction::Backspace
    )
}

fn map_evdev_key(code: u32, shift: bool) -> Option<KeyAction> {
    match code {
        103 => Some(KeyAction::Up),
        108 => Some(KeyAction::Down),
        105 => Some(KeyAction::Left),
        106 => Some(KeyAction::Right),
        28 | 96 => Some(KeyAction::Enter),
        14 => Some(KeyAction::Backspace),
        15 => Some(KeyAction::Tab),
        1 | 158 => Some(KeyAction::Back),
        169 => Some(KeyAction::Call),
        172 => Some(KeyAction::Home),
        580 => Some(KeyAction::Tasks),
        524 => Some(KeyAction::SoftLeft),
        525 => Some(KeyAction::SoftRight),
        2 => Some(KeyAction::Char(if shift { '!' } else { '1' })),
        3 => Some(KeyAction::Char(if shift { '@' } else { '2' })),
        4 => Some(KeyAction::Char(if shift { '#' } else { '3' })),
        5 => Some(KeyAction::Char(if shift { '$' } else { '4' })),
        6 => Some(KeyAction::Char(if shift { '%' } else { '5' })),
        7 => Some(KeyAction::Char(if shift { '^' } else { '6' })),
        8 => Some(KeyAction::Char(if shift { '&' } else { '7' })),
        9 => Some(KeyAction::Char(if shift { '*' } else { '8' })),
        10 => Some(KeyAction::Char(if shift { '(' } else { '9' })),
        11 => Some(KeyAction::Char(if shift { ')' } else { '0' })),
        12 => Some(KeyAction::Char(if shift { '_' } else { '-' })),
        13 => Some(KeyAction::Char(if shift { '+' } else { '=' })),
        16 => Some(KeyAction::Char(if shift { 'Q' } else { 'q' })),
        17 => Some(KeyAction::Char(if shift { 'W' } else { 'w' })),
        18 => Some(KeyAction::Char(if shift { 'E' } else { 'e' })),
        19 => Some(KeyAction::Char(if shift { 'R' } else { 'r' })),
        20 => Some(KeyAction::Char(if shift { 'T' } else { 't' })),
        21 => Some(KeyAction::Char(if shift { 'Y' } else { 'y' })),
        22 => Some(KeyAction::Char(if shift { 'U' } else { 'u' })),
        23 => Some(KeyAction::Char(if shift { 'I' } else { 'i' })),
        24 => Some(KeyAction::Char(if shift { 'O' } else { 'o' })),
        25 => Some(KeyAction::Char(if shift { 'P' } else { 'p' })),
        30 => Some(KeyAction::Char(if shift { 'A' } else { 'a' })),
        31 => Some(KeyAction::Char(if shift { 'S' } else { 's' })),
        32 => Some(KeyAction::Char(if shift { 'D' } else { 'd' })),
        33 => Some(KeyAction::Char(if shift { 'F' } else { 'f' })),
        34 => Some(KeyAction::Char(if shift { 'G' } else { 'g' })),
        35 => Some(KeyAction::Char(if shift { 'H' } else { 'h' })),
        36 => Some(KeyAction::Char(if shift { 'J' } else { 'j' })),
        37 => Some(KeyAction::Char(if shift { 'K' } else { 'k' })),
        38 => Some(KeyAction::Char(if shift { 'L' } else { 'l' })),
        44 => Some(KeyAction::Char(if shift { 'Z' } else { 'z' })),
        45 => Some(KeyAction::Char(if shift { 'X' } else { 'x' })),
        46 => Some(KeyAction::Char(if shift { 'C' } else { 'c' })),
        47 => Some(KeyAction::Char(if shift { 'V' } else { 'v' })),
        48 => Some(KeyAction::Char(if shift { 'B' } else { 'b' })),
        49 => Some(KeyAction::Char(if shift { 'N' } else { 'n' })),
        50 => Some(KeyAction::Char(if shift { 'M' } else { 'm' })),
        51 => Some(KeyAction::Char(if shift { '<' } else { ',' })),
        52 => Some(KeyAction::Char(if shift { '>' } else { '.' })),
        53 => Some(KeyAction::Char(if shift { '?' } else { '/' })),
        57 => Some(KeyAction::Char(' ')),
        522 => Some(KeyAction::Char('*')),
        523 => Some(KeyAction::Char('#')),
        _ => None,
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for WlState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, 1, qh, ()));
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "xdg_wm_base" => {
                    state.wm_base = Some(registry.bind(name, version.min(2), qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(registry.bind(name, 1, qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WlState {
    fn event(_: &mut Self, _: &wl_compositor::WlCompositor, _: wl_compositor::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_surface::WlSurface, ()> for WlState {
    fn event(_: &mut Self, _: &wl_surface::WlSurface, _: wl_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_shm::WlShm, ()> for WlState {
    fn event(_: &mut Self, _: &wl_shm::WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_shm_pool::WlShmPool, ()> for WlState {
    fn event(_: &mut Self, _: &wl_shm_pool::WlShmPool, _: wl_shm_pool::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_buffer::WlBuffer, ()> for WlState {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, _: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for WlState {
    fn event(_: &mut Self, _: &zwlr_layer_shell_v1::ZwlrLayerShellV1, _: zwlr_layer_shell_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for WlState {
    fn event(_: &mut Self, wm: &xdg_wm_base::XdgWmBase, event: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for WlState {
    fn event(state: &mut Self, s: &xdg_surface::XdgSurface, event: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = event {
            s.ack_configure(serial);
            state.configured = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for WlState {
    fn event(state: &mut Self, _: &xdg_toplevel::XdgToplevel, event: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if width > 0 {
                    state.width = width as u32;
                }
                if height > 0 {
                    state.height = height as u32;
                }
            }
            xdg_toplevel::Event::Close => {
                state.closed = true;
                state.events.push(InputEvent::Close);
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for WlState {
    fn event(
        state: &mut Self,
        ls: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                ls.ack_configure(serial);
                if width > 0 {
                    state.width = width;
                }
                if height > 0 {
                    state.height = height;
                }
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
                state.events.push(InputEvent::Close);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for WlState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Touch) && state._touch.is_none() {
                state._touch = Some(seat.get_touch(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Pointer) && state._pointer.is_none() {
                state._pointer = Some(seat.get_pointer(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Keyboard) && state._keyboard.is_none() {
                state._keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for WlState {
    fn event(state: &mut Self, _: &wl_touch::WlTouch, event: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_touch::Event::Down { id, x, y, .. } => {
                if state.active_touch_id.is_none() {
                    state.active_touch_id = Some(id);
                    state.last_touch_x = x as f32;
                    state.last_touch_y = y as f32;
                    state.events.push(InputEvent::TouchDown(x as f32, y as f32));
                }
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                if state.active_touch_id == Some(id) {
                    state.last_touch_x = x as f32;
                    state.last_touch_y = y as f32;
                    state.events.push(InputEvent::TouchMove(x as f32, y as f32));
                }
            }
            wl_touch::Event::Up { id, .. } => {
                if state.active_touch_id == Some(id) {
                    state.active_touch_id = None;
                    state
                        .events
                        .push(InputEvent::TouchUp(state.last_touch_x, state.last_touch_y));
                }
            }
            wl_touch::Event::Cancel => {
                state.active_touch_id = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for WlState {
    fn event(state: &mut Self, _: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.ptr_x = surface_x as f32;
                state.ptr_y = surface_y as f32;
                if state.ptr_down {
                    state
                        .events
                        .push(InputEvent::TouchMove(state.ptr_x, state.ptr_y));
                }
            }
            wl_pointer::Event::Button {
                state: WEnum::Value(st),
                ..
            } => {
                if st == wl_pointer::ButtonState::Pressed {
                    state.ptr_down = true;
                    state
                        .events
                        .push(InputEvent::TouchDown(state.ptr_x, state.ptr_y));
                } else {
                    state.ptr_down = false;
                    state
                        .events
                        .push(InputEvent::TouchUp(state.ptr_x, state.ptr_y));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for WlState {
    fn event(state: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_keyboard::Event::Enter { .. } => {
                state.events.push(InputEvent::FocusGained);
            }
            wl_keyboard::Event::Leave { .. } => {
                state.held_repeat_key = None;
                state.next_repeat_at = None;
                state.events.push(InputEvent::FocusLost);
            }
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                state.shift_down = (mods_depressed & 1) != 0;
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(st),
                ..
            } => {
                if key == 42 || key == 54 {
                    state.shift_down = st == wl_keyboard::KeyState::Pressed;
                    return;
                }
                if st == wl_keyboard::KeyState::Pressed {
                    if let Some(act) = map_evdev_key(key, state.shift_down) {
                        state.events.push(InputEvent::Key(act));
                        if is_repeatable_key(act) {
                            state.held_repeat_key = Some(act);
                            state.next_repeat_at =
                                Some(Instant::now() + Duration::from_millis(260));
                        } else {
                            state.held_repeat_key = None;
                            state.next_repeat_at = None;
                        }
                    }
                } else if st == wl_keyboard::KeyState::Released {
                    if let Some(act) = map_evdev_key(key, state.shift_down) {
                        if state.held_repeat_key == Some(act) {
                            state.held_repeat_key = None;
                            state.next_repeat_at = None;
                        }
                        state.events.push(InputEvent::KeyRelease(act));
                    }
                }
            }
            _ => {}
        }
    }
}

pub struct WaylandWindow {
    conn: Connection,
    queue: wayland_client::EventQueue<WlState>,
    qh: QueueHandle<WlState>,
    pub state: WlState,
    surface: wl_surface::WlSurface,
    _xdg_surface: Option<xdg_surface::XdgSurface>,
    _xdg_toplevel: Option<xdg_toplevel::XdgToplevel>,
    _layer_surface: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    slots: [Option<ShmSlot>; 2],
    cur_slot: usize,
}

impl WaylandWindow {
    pub fn connect(mode: WindowMode) -> Self {
        let conn = Connection::connect_to_env().expect("Failed to connect to Wayland display");
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let display = conn.display();
        let _reg = display.get_registry(&qh, ());

        let (init_w, init_h) = match mode {
            WindowMode::TopBar { height } => (480, height),
            WindowMode::App { .. } => (480, 604),
        };
        let mut state = WlState::new(init_w, init_h);

        queue.roundtrip(&mut state).expect("wayland roundtrip 1");
        queue.roundtrip(&mut state).expect("wayland roundtrip 2");

        let compositor = state.compositor.clone().expect("wl_compositor missing");
        let surface = compositor.create_surface(&qh, ());

        let mut xdg_s = None;
        let mut xdg_t = None;
        let mut layer_s = None;

        match mode {
            WindowMode::TopBar { height } => {
                let ls = state
                    .layer_shell
                    .as_ref()
                    .expect("zwlr_layer_shell_v1 missing");
                let lsurf = ls.get_layer_surface(
                    &surface,
                    None,
                    zwlr_layer_shell_v1::Layer::Top,
                    "cat-s22flip-bar".into(),
                    &qh,
                    (),
                );
                lsurf.set_anchor(
                    zwlr_layer_surface_v1::Anchor::Top
                        | zwlr_layer_surface_v1::Anchor::Left
                        | zwlr_layer_surface_v1::Anchor::Right,
                );
                lsurf.set_size(0, height);
                lsurf.set_exclusive_zone(height as i32);
                lsurf.set_keyboard_interactivity(
                    zwlr_layer_surface_v1::KeyboardInteractivity::None,
                );
                surface.commit();
                layer_s = Some(lsurf);
            }
            WindowMode::App { title, app_id } => {
                let wm = state.wm_base.as_ref().expect("xdg_wm_base missing");
                let xs = wm.get_xdg_surface(&surface, &qh, ());
                let xt = xs.get_toplevel(&qh, ());
                xt.set_title(title);
                xt.set_app_id(app_id);
                xt.set_maximized();
                surface.commit();
                xdg_s = Some(xs);
                xdg_t = Some(xt);
            }
        }

        while !state.configured && !state.closed {
            queue.blocking_dispatch(&mut state).expect("configure wait");
        }

        Self {
            conn,
            queue,
            qh,
            state,
            surface,
            _xdg_surface: xdg_s,
            _xdg_toplevel: xdg_t,
            _layer_surface: layer_s,
            slots: [None, None],
            cur_slot: 0,
        }
    }

    pub fn set_fullscreen(&self, on: bool) {
        if let Some(xt) = &self._xdg_toplevel {
            if on {
                xt.set_fullscreen(None);
            } else {
                xt.unset_fullscreen();
            }
            self.surface.commit();
            let _ = self.conn.flush();
        }
    }

    pub fn present(&mut self, canvas: &Canvas) {
        let shm = self.state.shm.as_ref().expect("wl_shm missing");
        let slot_opt = &mut self.slots[self.cur_slot];
        let need_new = match slot_opt {
            Some(s) => s.w != canvas.w || s.h != canvas.h,
            None => true,
        };
        if need_new {
            *slot_opt = Some(ShmSlot::new(shm, &self.qh, canvas.w, canvas.h));
        }
        let slot = slot_opt.as_mut().unwrap();
        canvas.copy_to_xrgb8888(slot.slice_mut());
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, canvas.w as i32, canvas.h as i32);
        self.surface.commit();
        let _ = self.conn.flush();
        self.cur_slot = 1 - self.cur_slot;
    }

    pub fn poll_events(&mut self, timeout_ms: i32) -> Vec<InputEvent> {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();

        let eff_timeout = if let Some(next_at) = self.state.next_repeat_at {
            let now = Instant::now();
            if now >= next_at {
                0
            } else {
                let rem = (next_at - now).as_millis() as i32;
                timeout_ms.min(rem.max(1))
            }
        } else {
            timeout_ms
        };

        if let Some(guard) = self.queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let n = unsafe { libc::poll(&mut pfd, 1, eff_timeout) };
            if n > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = guard.read();
            } else {
                drop(guard);
            }
        }
        let _ = self.queue.dispatch_pending(&mut self.state);

        if let (Some(act), Some(next_at)) = (self.state.held_repeat_key, self.state.next_repeat_at) {
            let now = Instant::now();
            if now >= next_at {
                self.state.events.push(InputEvent::Key(act));
                self.state.next_repeat_at = Some(now + Duration::from_millis(65));
            }
        }
        std::mem::take(&mut self.state.events)
    }
}
