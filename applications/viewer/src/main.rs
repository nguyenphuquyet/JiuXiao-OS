//! Image viewer, music player and the "Open with" dialog.
//! Keys: ←/→ previous/next, +/- zoom, Space pause, Esc close.
mod content;

use std::{io::Write, os::fd::AsFd};
use wayland_client::{delegate_noop, protocol::*, Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

struct App {
    content: content::Content,
    size: (i32, i32),
    pointer: (f32, f32),
    shm: Option<wl_shm::WlShm>,
    surface: Option<wl_surface::WlSurface>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    dirty: bool,
    running: bool,
}

impl App {
    fn draw(&mut self, qh: &QueueHandle<Self>) -> std::io::Result<()> {
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else { return Ok(()) };
        let (w, h) = self.size;
        let mut data = self.content.draw(w as u32, h as u32);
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
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => app.pointer = (surface_x as f32, surface_y as f32),
            wl_pointer::Event::Button { button: 272, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                app.running &= app.content.click(app.pointer, app.size);
                app.dirty = true;
            }
            wl_pointer::Event::Axis { value, .. } => {
                app.content.zoom(if value < 0.0 { 1.1 } else { 0.9 });
                app.dirty = true;
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            match key {
                1 => app.running = false,
                105 => app.content.step(-1),
                106 => app.content.step(1),
                13 => app.content.zoom(1.25),
                12 => app.content.zoom(0.8),
                57 => app.content.toggle_pause(),
                _ => return,
            }
            app.dirty = true;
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
    let mut args = std::env::args_os().skip(1);
    let first = args.next().ok_or("usage: jiuxiao-viewer [--open-with] FILE")?;
    let chooser = first == "--open-with";
    let path = if chooser { args.next().ok_or("missing FILE")? } else { first };
    let content = content::Content::new(std::path::absolute(path)?, chooser);
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let size = if chooser { (420, 460) } else { (900, 620) };
    let mut app = App { content, size, pointer: (0.0, 0.0), shm: None, surface: None, shell: None, dirty: false, running: true };
    // Create the window once every global is known.
    queue.roundtrip(&mut app)?;
    let (Some(shell), Some(surface)) = (&app.shell, &app.surface) else {
        return Err("compositor lacks xdg_wm_base".into());
    };
    let top = shell.get_xdg_surface(surface, &qh, ()).get_toplevel(&qh, ());
    top.set_title(app.content.title());
    top.set_app_id("org.jiuxiao.viewer".into());
    surface.commit();
    while app.running {
        queue.blocking_dispatch(&mut app)?;
        if std::mem::take(&mut app.dirty) {
            app.draw(&qh)?;
        }
    }
    Ok(())
}
