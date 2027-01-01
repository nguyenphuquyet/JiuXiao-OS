//! `jiuxiao-center`: notifications, media and files in one window.
//! `--snapshot FILE [SECONDS]` renders live data to a PNG without a display.

mod host;
mod view;

use std::{
    io::Write,
    os::fd::{AsFd, AsRawFd},
    time::{Duration, Instant},
};

use jiuxiao_a11y::{Bridge, Request};
use jiuxiao_core::i18n::tr;
use jiuxiao_ui::controls::interact::{Event, Key};
use view::Command;
use wayland_client::{delegate_noop, protocol::*, Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const BTN_LEFT: u32 = 0x110;

struct App {
    host: host::Host,
    size: (i32, i32),
    pointer: (f32, f32),
    shift: bool,
    shm: Option<wl_shm::WlShm>,
    surface: Option<wl_surface::WlSurface>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    bridge: Bridge,
    configured: bool,
    dirty: bool,
    running: bool,
}

impl App {
    fn window(&self) -> (u32, u32) {
        (self.size.0 as u32, self.size.1 as u32)
    }

    fn run(&mut self, command: Option<Command>) {
        match command {
            Some(Command::Close) => self.running = false,
            Some(command) => self.host.run(command),
            None => {}
        }
        self.dirty = true;
    }

    fn event(&mut self, event: Option<Event>) {
        let command = event.and_then(|e| self.host.center.handle(e));
        self.run(command);
    }

    fn assistive(&mut self) {
        let requests: Vec<Request> = self.bridge.requests().collect();
        for request in requests {
            match request {
                Request::Activate(id) if self.host.center.accepts(id) => self.event(Some(Event::Activate(id))),
                Request::Focus(id) if self.host.center.accepts(id) => {
                    self.host.center.ui.input.focus = Some(id);
                    self.dirty = true;
                }
                _ => {}
            }
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) -> std::io::Result<()> {
        let (w, h) = self.size;
        let pixmap = self.host.center.render(w as u32, h as u32, Instant::now());
        let center = &self.host.center;
        self.bridge.update(tr("通知中心"), &center.ui.nodes, center.ui.input.focus);
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else { return Ok(()) };
        let mut data = pixmap.take();
        data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mut file = tempfile::tempfile()?;
        file.write_all(&data)?;
        let pool = shm.create_pool(file.as_fd(), data.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        Ok(())
    }
}

/// Evdev key codes; the center needs no text input.
fn key(code: u32, shift: bool) -> Option<Key> {
    Some(match code {
        1 => Key::Escape,
        15 if shift => Key::BackTab,
        15 => Key::Tab,
        28 | 96 => Key::Enter,
        57 => Key::Space,
        102 => Key::Home,
        103 => Key::Up,
        105 => Key::Left,
        106 => Key::Right,
        107 => Key::End,
        108 => Key::Down,
        _ => return None,
    })
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(app: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        match interface.as_str() {
            "wl_compositor" => app.surface = Some(registry.bind::<wl_compositor::WlCompositor, _, _>(name, version.min(4), qh, ()).create_surface(qh, ())),
            "wl_shm" => app.shm = Some(registry.bind(name, 1, qh, ())),
            "xdg_wm_base" => app.shell = Some(registry.bind(name, 1, qh, ())),
            "wl_seat" => drop(registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ())),
            _ => {}
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for App {
    fn event(_: &mut Self, base: &xdg_wm_base::XdgWmBase, event: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for App {
    fn event(app: &mut Self, surface: &xdg_surface::XdgSurface, event: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            app.configured = true;
            app.dirty = true;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(app: &mut Self, _: &xdg_toplevel::XdgToplevel, event: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => app.size = (width, height),
            xdg_toplevel::Event::Close => app.running = false,
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(_: &mut Self, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = event {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, ());
            }
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(app: &mut Self, _: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                app.pointer = (surface_x as f32, surface_y as f32);
                app.dirty |= app.host.center.ui.motion(app.pointer.0, app.pointer.1);
            }
            wl_pointer::Event::Leave { .. } => {
                app.host.center.ui.input.hover = None;
                app.dirty = true;
            }
            wl_pointer::Event::Button { button: BTN_LEFT, state: WEnum::Value(state), .. } => {
                let (x, y) = app.pointer;
                if state == wl_pointer::ButtonState::Pressed {
                    app.host.center.ui.press(x, y);
                    app.dirty = true;
                } else {
                    let event = app.host.center.ui.release(x, y);
                    app.event(event);
                }
            }
            wl_pointer::Event::Axis { value, .. } => {
                app.host.center.scroll_by(if value > 0.0 { 1 } else { -1 });
                app.dirty = true;
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_keyboard::Event::Enter { .. } => app.bridge.window_focus(true),
            wl_keyboard::Event::Leave { .. } => {
                app.shift = false;
                app.bridge.window_focus(false);
            }
            wl_keyboard::Event::Key { key: code, state: WEnum::Value(state), .. } => {
                let down = state == wl_keyboard::KeyState::Pressed;
                if code == 42 || code == 54 {
                    app.shift = down;
                } else if let (true, Some(key)) = (down, key(code, app.shift)) {
                    let size = app.window();
                    let command = app.host.center.key(key, size, Instant::now());
                    app.run(command);
                }
            }
            _ => {}
        }
    }
}
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(_: &mut Self, buffer: &wl_buffer::WlBuffer, event: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = event {
            buffer.destroy();
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut host = host::Host::start();
    if args.first().is_some_and(|a| a == "--snapshot") {
        let path = args.get(1).ok_or("--snapshot needs a file name")?;
        let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2);
        std::thread::sleep(Duration::from_secs(seconds));
        host.refresh();
        // Render twice so enter animations have finished.
        host.center.render(440, 720, Instant::now());
        host.center.render(440, 720, Instant::now() + Duration::from_secs(1)).save_png(path)?;
        return Ok(());
    }
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let mut app = App { host, size: (440, 720), pointer: (0.0, 0.0), shift: false, shm: None, surface: None,
        shell: None, bridge: Bridge::default(), configured: false, dirty: false, running: true };
    queue.roundtrip(&mut app)?;
    let (Some(shell), Some(surface)) = (&app.shell, &app.surface) else {
        return Err("compositor lacks xdg_wm_base".into());
    };
    let top = shell.get_xdg_surface(surface, &qh, ()).get_toplevel(&qh, ());
    top.set_title(tr("通知中心").into());
    top.set_app_id("org.jiuxiao.center".into());
    top.set_min_size(380, 480);
    surface.commit();
    let mut refreshed = Instant::now();
    while app.running {
        queue.flush()?;
        if let Some(guard) = queue.prepare_read() {
            let mut fd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let wait = if app.host.center.ui.anim.running(Instant::now()) { 16 } else { 100 };
            // SAFETY: one valid pollfd.
            if unsafe { libc::poll(&mut fd, 1, wait) } > 0 {
                guard.read()?;
            }
        }
        queue.dispatch_pending(&mut app)?;
        app.assistive();
        if app.host.changed() || refreshed.elapsed() >= Duration::from_secs(1) {
            refreshed = Instant::now();
            app.host.refresh();
            app.dirty = true;
        }
        app.dirty |= app.host.center.ui.anim.running(Instant::now());
        if app.configured && std::mem::take(&mut app.dirty) {
            app.draw(&qh)?;
        }
    }
    Ok(())
}
