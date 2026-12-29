//! Native Wayland client for the jiuxiao-ui Settings window.
mod system;

use jiuxiao_core::i18n::{set_language, tr, trf};
use std::{error::Error, io::Write, os::fd::AsFd};

use jiuxiao_core::{config, default_config_path};
use jiuxiao_ui::{
    components::settings::{apply, render, SettingsAction as Action, SettingsFrame, SettingsModel},
    typography::Fonts,
};
use wayland_client::{
    delegate_noop,
    protocol::{wl_buffer, wl_compositor, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface},
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const DEFAULT_SIZE: (i32, i32) = (980, 680);
const MIN_SIZE: (i32, i32) = (720, 520);
const EDGE: f64 = 6.0;
const BTN_LEFT: u32 = 0x110;

#[derive(Default)]
struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    surface: Option<wl_surface::WlSurface>,
    toplevel: Option<xdg_toplevel::XdgToplevel>,
    model: SettingsModel,
    fonts: Option<Fonts>,
    frame: Option<SettingsFrame>,
    size: (i32, i32),
    pointer: (f64, f64),
    configured: bool,
    dirty: bool,
    running: bool,
}

impl State {
    fn reload(&mut self) {
        self.model.config = config::load_or_default(&default_config_path()).0;
        self.apply_language();
        self.dirty = true;
    }

    fn apply_language(&mut self) {
        if set_language(self.model.config.appearance.language) {
            if let Some(toplevel) = &self.toplevel {
                toplevel.set_title(tr("设置").into());
            }
        }
    }

    fn change(&mut self, action: Action) {
        // Start from the file so edits made by the shell are not overwritten.
        self.reload();
        if apply(action, &mut self.model.config) {
            self.apply_language();
            self.model.error = config::save_atomic(&default_config_path(), &self.model.config)
                .err()
                .map(|e| trf("保存失败：{0}", &[&e]));
        }
    }

    fn edge(&self) -> Option<xdg_toplevel::ResizeEdge> {
        use xdg_toplevel::ResizeEdge as E;
        if self.model.maximized {
            return None;
        }
        let (x, y) = self.pointer;
        let (l, r) = (x < EDGE, x > self.size.0 as f64 - EDGE);
        let (t, b) = (y < EDGE, y > self.size.1 as f64 - EDGE);
        Some(match (l, r, t, b) {
            (true, _, true, _) => E::TopLeft,
            (_, true, true, _) => E::TopRight,
            (true, _, _, true) => E::BottomLeft,
            (_, true, _, true) => E::BottomRight,
            (true, ..) => E::Left,
            (_, true, ..) => E::Right,
            (_, _, true, _) => E::Top,
            (_, _, _, true) => E::Bottom,
            _ => return None,
        })
    }

    fn click(&mut self, serial: u32) {
        let (Some(toplevel), Some(seat)) = (self.toplevel.clone(), self.seat.clone()) else {
            return;
        };
        if let Some(edge) = self.edge() {
            toplevel.resize(&seat, serial, edge);
            return;
        }
        let (x, y) = (self.pointer.0 as f32, self.pointer.1 as f32);
        self.dirty = true;
        match self.frame.as_ref().and_then(|f| f.hit_test(x, y)) {
            Some(Action::Close) => self.running = false,
            Some(Action::Minimize) => toplevel.set_minimized(),
            Some(Action::Maximize) if self.model.maximized => toplevel.unset_maximized(),
            Some(Action::Maximize) => toplevel.set_maximized(),
            Some(Action::Drag) => toplevel._move(&seat, serial),
            Some(Action::Select(page)) => {
                self.model.page = page;
                self.model.sub = None;
                self.model.scroll = 0.0;
                self.model.system = system::gather(self.model.system.resolution);
                self.reload();
            }
            Some(Action::Open(sub)) => {
                self.model.sub = Some(sub);
                self.model.scroll = 0.0;
            }
            Some(Action::Back) => {
                self.model.sub = None;
                self.model.scroll = 0.0;
            }
            Some(action @ (Action::AdjustVolume(_) | Action::ToggleMute)) => {
                system::set_volume(action);
                self.model.system.volume = system::volume();
            }
            Some(action) => self.change(action),
            None => {}
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) -> Result<(), Box<dyn Error>> {
        let (w, h) = self.size;
        let fonts = self.fonts.get_or_insert_with(Fonts::new);
        let frame = render(&self.model, w, h, fonts).ok_or("could not render")?;
        // RGBA to the BGRA byte order wl_shm ARGB8888 expects.
        let pixels: Vec<u8> = frame
            .pixmap
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let mut file = tempfile::tempfile()?;
        file.write_all(&pixels)?;
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else {
            return Err("missing wl_shm or surface".into());
        };
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        self.model.scroll = self.model.scroll.min(frame.max_scroll);
        self.frame = Some(frame);
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
                "xdg_wm_base" => s.wm_base = Some(r.bind(name, 1, qh, ())),
                "wl_seat" => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                "wl_output" => {
                    r.bind::<wl_output::WlOutput, _, _>(name, version.min(2), qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(s: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. } = e {
            if flags.contains(wl_output::Mode::Current) {
                s.model.system.resolution = Some((width, height));
                s.dirty = true;
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_pointer::Event as E;
        match e {
            E::Enter { surface_x, surface_y, .. } => {
                s.pointer = (surface_x, surface_y);
                s.reload();
            }
            E::Motion { surface_x, surface_y, .. } => {
                s.pointer = (surface_x, surface_y);
                let hover = s.frame.as_ref().and_then(|f| f.hit_test(surface_x as f32, surface_y as f32));
                s.dirty |= hover != s.model.hover;
                s.model.hover = hover;
            }
            E::Leave { .. } => {
                s.model.hover = None;
                s.dirty = true;
            }
            E::Button { serial, button: BTN_LEFT, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                s.click(serial);
                s.dirty = true;
            }
            E::Axis { axis: WEnum::Value(wl_pointer::Axis::VerticalScroll), value, .. } => {
                let max = s.frame.as_ref().map_or(0.0, |f| f.max_scroll);
                s.model.scroll = (s.model.scroll + value as f32 * 3.0).clamp(0.0, max);
                s.dirty = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(_: &mut Self, base: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(s: &mut Self, surface: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            surface.ack_configure(serial);
            s.configured = true;
            s.dirty = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(s: &mut Self, _: &xdg_toplevel::XdgToplevel, e: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            xdg_toplevel::Event::Configure { width, height, states } => {
                let maximized = xdg_toplevel::State::Maximized as u32;
                s.model.maximized = states.chunks_exact(4).any(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) == maximized);
                s.size = if width > 0 && height > 0 { (width, height) } else { DEFAULT_SIZE };
            }
            xdg_toplevel::Event::Close => s.running = false,
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(_: &mut Self, buffer: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            buffer.destroy();
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_surface::WlSurface);

fn main() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let mut state = State { size: DEFAULT_SIZE, running: true, ..State::default() };
    state.model.system = system::gather(None);
    state.reload();
    queue.roundtrip(&mut state)?;

    let surface = state.compositor.as_ref().ok_or("no wl_compositor")?.create_surface(&qh, ());
    let xdg = state.wm_base.as_ref().ok_or("no xdg_wm_base")?.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_title(tr("设置").into());
    toplevel.set_app_id("org.jiuxiao.settings".into());
    toplevel.set_min_size(MIN_SIZE.0, MIN_SIZE.1);
    surface.commit();
    state.surface = Some(surface);
    state.toplevel = Some(toplevel);

    while state.running {
        queue.blocking_dispatch(&mut state)?;
        if state.configured && state.dirty {
            state.dirty = false;
            state.draw(&qh)?;
        }
    }
    Ok(())
}
