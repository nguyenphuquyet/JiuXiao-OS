//! Image viewer, music player and the "Open with" dialog.
//! Keys: ←/→ previous/next, +/- zoom, Space pause, Esc close.
mod content;
mod media;

use jiuxiao_protocols::placement_client::{
    jiuxiao_placement_manager_v1::JiuxiaoPlacementManagerV1 as PlacementManager,
    jiuxiao_placement_v1::{self, JiuxiaoPlacementV1 as Placement},
};
use jiuxiao_core::window_state::{fit, has_state, WindowMemory};
use std::{io::Write, os::fd::AsFd};
use jiuxiao_gpu::WaylandGpu;
use wayland_client::{delegate_noop, protocol::*, Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

use wayland_protocols::xdg::decoration::zv1::client::{zxdg_decoration_manager_v1::ZxdgDecorationManagerV1 as Decorations, zxdg_toplevel_decoration_v1 as decoration};

/// Smallest Gallery or Music window.
const MIN_SIZE: (i32, i32) = (560, 420);
/// Room left for the compositor titlebar when restoring a large window.
const TITLEBAR_ALLOWANCE: i32 = 48;

struct App {
    content: Option<content::Content>,
    media: Option<media::Media>,
    size: (i32, i32),
    floating: (i32, i32),
    bounds: Option<(i32, i32)>,
    maximized: bool,
    memory: WindowMemory,
    placement_manager: Option<PlacementManager>,
    pointer: (f32, f32),
    shm: Option<wl_shm::WlShm>,
    gpu: Option<WaylandGpu>,
    surface: Option<wl_surface::WlSurface>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    dirty: bool,
    decorations: Option<Decorations>,
    running: bool,
}

impl App {
    fn draw(&mut self, qh: &QueueHandle<Self>, connection: &Connection) -> std::io::Result<()> {
        let (w, h) = self.size;
        let mut pixmap = match (&mut self.media, &self.content) {
            (Some(m), _) => m.draw(w as u32, h as u32),
            (_, Some(c)) => c.draw(w as u32, h as u32),
            _ => return Ok(()),
        };
        if self.gpu.is_none() {
            if let Some(surface) = &self.surface {
                let display = connection.display().id().as_ptr() as *mut std::ffi::c_void;
                match WaylandGpu::new(display, surface.id(), w, h) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => eprintln!(
                        "jiuxiao-viewer: GPU presentation unavailable ({error}); using wl_shm"
                    ),
                }
            }
        }
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
            if gpu.present(&mut pixmap) {
                return Ok(());
            }
        }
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

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(app: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        match interface.as_str() {
            "wl_compositor" => app.surface = Some(registry.bind::<wl_compositor::WlCompositor, _, _>(name, version.min(4), qh, ()).create_surface(qh, ())),
            "wl_shm" => app.shm = Some(registry.bind(name, 1, qh, ())),
            "jiuxiao_placement_manager_v1" => app.placement_manager = Some(registry.bind(name, 1, qh, ())),
            "xdg_wm_base" => app.shell = Some(registry.bind(name, version.min(4), qh, ())),
            "wl_seat" => drop(registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ())),
            "zxdg_decoration_manager_v1" => app.decorations = Some(registry.bind(name, 1, qh, ())),
            _ => {}
        }
    }
}

impl Dispatch<Placement, ()> for App {
    fn event(app: &mut Self, _: &Placement, event: jiuxiao_placement_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let jiuxiao_placement_v1::Event::Position { x, y } = event {
            app.memory.record_position(x, y);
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
            app.dirty = true;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(app: &mut Self, _: &xdg_toplevel::XdgToplevel, event: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            xdg_toplevel::Event::Configure { width, height, states } => {
                app.maximized = has_state(&states, xdg_toplevel::State::Maximized as u32);
                if width > 0 && height > 0 {
                    app.size = (width, height);
                } else if app.media.is_some() {
                    // The dialog keeps its fixed size; Gallery and Music go back.
                    app.size = fit(app.floating, MIN_SIZE, app.bounds);
                }
                if !app.maximized {
                    app.floating = app.size;
                }
                let resizing = has_state(&states, xdg_toplevel::State::Resizing as u32);
                app.memory.record(app.size, app.maximized, resizing);
            }
            xdg_toplevel::Event::ConfigureBounds { width, height } => {
                // The server titlebar takes part of the usable height.
                app.bounds = Some((width, height - TITLEBAR_ALLOWANCE));
            }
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
                if let Some(c) = &mut app.content { app.dirty |= c.motion(app.pointer, app.size) }
            }
            wl_pointer::Event::Button { button: 272, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                if let Some(m) = &mut app.media { m.click(app.pointer, app.size) }
                if let Some(c) = &mut app.content { app.running &= c.click(app.pointer, app.size) }
                app.dirty = true;
            }
            wl_pointer::Event::Axis { value, .. } => {
                if let Some(m) = &mut app.media { m.scroll(value > 0.0) }
                if let Some(c) = &mut app.content { c.zoom(if value < 0.0 { 1.1 } else { 0.9 }) }
                app.dirty = true;
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            if key == 1 { app.running = false; }
            if let Some(m) = &mut app.media {
                match key { 105 => m.step(-1), 106 => m.step(1), 57 => m.toggle(), _ => {} }
            }
            app.dirty = true;
        }
    }
}
delegate_noop!(App: ignore Decorations);
delegate_noop!(App: ignore decoration::ZxdgToplevelDecorationV1);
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

/// Hand `path` to an application. False when none can open it.
fn open(path: &std::path::Path) -> bool {
    use std::process::Command;
    if let Some(app) = media::app_for(path) {
        let sibling = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(app)));
        return Command::new(sibling.unwrap_or_else(|| app.into())).arg(path).spawn().is_ok();
    }
    match Command::new("gio").arg("open").arg(path).status() {
        Ok(status) => status.success(),
        Err(_) => Command::new("xdg-open").arg(path).status().is_ok_and(|s| s.success()),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<_> = std::env::args_os().collect();
    let program = args.remove(0).to_string_lossy().into_owned();
    let chooser = args.first().is_some_and(|a| a == "--open-with");
    let opener = args.first().is_some_and(|a| a == "--open");
    if chooser || opener { args.remove(0); }
    let path = args.first().map(std::path::absolute).transpose()?;
    let music = program.ends_with("jiuxiao-music");
    if opener && path.as_deref().is_some_and(open) {
        return Ok(());
    }
    let content = path.as_ref().filter(|_| chooser || opener).map(|p| content::Content::new(p.clone(), true));
    let media = (!chooser && !opener).then(|| media::Media::new(music, path));
    let (title, id) = match (&content, music) {
        // Its own ID, so the compositor keeps this dialog off the taskbar.
        (Some(c), _) => (c.title(), "org.jiuxiao.openwith"),
        (_, true) => ("Nhạc".into(), "org.jiuxiao.music"),
        _ => ("Thư viện".into(), "org.jiuxiao.gallery"),
    };
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let size = if content.as_ref().is_some_and(|c| c.unsupported()) { (440, 200) } else if let Some(c) = &content { (460, c.dialog_height()) } else { (900, 620) };
    // Only Gallery and Music remember their window; a dialog never does.
    let memory = if content.is_none() { WindowMemory::load(id) } else { WindowMemory::default() };
    let size = memory.size().unwrap_or(size);
    let mut app = App { content, media, size, floating: size, bounds: None, maximized: false, memory, placement_manager: None, pointer: (0.0, 0.0), shm: None, gpu: None, surface: None, shell: None, dirty: false, running: true, decorations: None };
    // Create the window once every global is known.
    queue.roundtrip(&mut app)?;
    let (Some(shell), Some(surface)) = (&app.shell, &app.surface) else {
        return Err("compositor lacks xdg_wm_base".into());
    };
    let top = shell.get_xdg_surface(surface, &qh, ()).get_toplevel(&qh, ());
    top.set_title(title);
    top.set_app_id(id.into());
    // Music and Gallery use the desktop's own titlebar, requested before the first commit.
    if let (true, Some(manager)) = (app.media.is_some(), &app.decorations) {
        manager.get_toplevel_decoration(&top, &qh, ()).set_mode(decoration::Mode::ServerSide);
    }
    if app.media.is_some() { top.set_min_size(MIN_SIZE.0, MIN_SIZE.1); }
    // The chooser dialog remembers nothing.
    if let (true, Some(manager)) = (app.media.is_some(), &app.placement_manager) {
        let placement = manager.get_placement(&top, &qh, ());
        if let Some((x, y)) = app.memory.position() {
            placement.restore(x, y);
        }
    }
    if app.memory.maximized() {
        top.set_maximized();
    }
    // The chooser is a dialog: its size follows its list and is not resizable.
    if app.content.is_some() {
        top.set_min_size(app.size.0, app.size.1);
        top.set_max_size(app.size.0, app.size.1);
    }
    surface.commit();
    while app.running {
        queue.flush()?;
        if let Some(guard) = queue.prepare_read() {
            let mut fd = libc::pollfd { fd: std::os::fd::AsRawFd::as_raw_fd(&guard.connection_fd()), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            if unsafe { libc::poll(&mut fd, 1, 500) } > 0 { guard.read()?; }
        }
        queue.dispatch_pending(&mut app)?;
        app.dirty |= app.media.as_mut().is_some_and(|m| m.tick());
        if std::mem::take(&mut app.dirty) {
            app.draw(&qh, &connection)?;
        }
    }
    Ok(())
}
delegate_noop!(App: ignore PlacementManager);
