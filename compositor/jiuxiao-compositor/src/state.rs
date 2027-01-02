//! Global compositor state and window-management helpers.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use jiuxiao_core::ime::{self, ImeConfig, ImeInputMethod};
use smithay::{
    backend::{
        egl::EGLDevice,
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer, ImportDma},
    },
    desktop::{layer_map_for_output, PopupManager, Space, Window, WindowSurfaceType},
    input::{Seat, SeatState},
    output::Output,
    reexports::{
        calloop::{
            generic::Generic, EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
        },
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
            Display, DisplayHandle,
        },
    },
    utils::{Logical, Point, Rectangle, Serial, Size},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufState},
        fractional_scale::FractionalScaleManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{
            wlr_layer::{Layer, WlrLayerShellState},
            xdg::{decoration::XdgDecorationState, XdgShellState, XdgToplevelSurfaceData},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
    },
};
use tracing::{info, warn};

use crate::{
    decorations::{SystemDecoration, TitlebarButton},
    effects::RenderEffects,
    shell::ShellHost,
    CalloopData,
};

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct MinimizedWindow {
    pub window: Window,
    pub location: Point<i32, Logical>,
    pub previous_focus: bool,
}

/// Hover-driven taskbar window previews. `windows` is the exact order of the
/// cards currently painted by `jiuxiao-ui`, so a click index always maps to
/// the right toplevel even while the window list changes.
#[derive(Default)]
pub struct WindowPreviewRuntime {
    pub app_id: Option<String>,
    pub windows: Vec<Window>,
    pub hide_at: Option<Instant>,
    pub hover_card: Option<usize>,
    pub hover_close: Option<usize>,
    /// After clicking a taskbar icon its flyout is suppressed until the
    /// pointer leaves that icon, so activation does not immediately reopen it.
    pub suppressed_app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ImeFileStamp {
    exists: bool,
    modified: Option<SystemTime>,
    len: u64,
}

fn ime_file_stamp() -> ImeFileStamp {
    match std::fs::metadata(ime::config_path()) {
        Ok(metadata) => ImeFileStamp {
            exists: true,
            modified: metadata.modified().ok(),
            len: metadata.len(),
        },
        Err(_) => ImeFileStamp::default(),
    }
}

#[cfg(unix)]
fn init_ime_socket(event_loop: &mut EventLoop<CalloopData>) {
    use std::os::unix::net::UnixDatagram;

    let path = ime::socket_path();
    let _ = std::fs::remove_file(&path);
    match UnixDatagram::bind(&path) {
        Ok(socket) => {
            if let Err(error) = socket.set_nonblocking(true) {
                warn!(%error, "could not make the IME socket non-blocking");
                return;
            }
            if let Err(error) = event_loop.handle().insert_source(
                Generic::new(socket, Interest::READ, Mode::Level),
                |_, socket, data| {
                    let mut buffer = [0u8; 64];
                    loop {
                        match socket.recv(&mut buffer) {
                            Ok(_) => {
                                if data.state.reload_ime_config(true) {
                                    if let Some(backend) = data.backend.as_ref() {
                                        backend.request_redraw();
                                    }
                                }
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => break,
                        }
                    }
                    Ok(PostAction::Continue)
                },
            ) {
                warn!(%error, "could not register the IME notification socket");
            }
        }
        Err(error) => warn!(%error, "could not bind the IME notification socket"),
    }
}

#[cfg(not(unix))]
fn init_ime_socket(_event_loop: &mut EventLoop<CalloopData>) {}

pub struct JiuXiaoState {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    /// Cloned calloop handle, used by the DRM backend to register per-device
    /// VBlank notifiers when GPUs appear after startup.
    pub loop_handle: LoopHandle<'static, CalloopData>,

    pub space: Space<Window>,
    pub loop_signal: LoopSignal,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub layer_shell_state: WlrLayerShellState,
    pub fractional_scale_state: FractionalScaleManagerState,
    pub viewporter_state: ViewporterState,
    pub shm_state: ShmState,
    /// Linux dmabuf global so EGL/GLES clients can present GPU buffers.
    pub dmabuf_state: DmabufState,
    pub dmabuf_global: Option<DmabufGlobal>,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    pub data_device_state: DataDeviceState,
    pub popups: PopupManager,

    pub seat: Seat<Self>,
    pub shell: ShellHost,
    pub output: Option<Output>,
    /// Only the winit backend renders through an `OutputDamageTracker`; the
    /// DRM backend uses the damage tracking inside `DrmCompositor`.
    pub damage_tracker: Option<OutputDamageTracker>,
    /// GLES programs for compositor-owned window effects. They are compiled
    /// against whichever backend renderer owns the active EGL context and are
    /// rebuilt when the DRM device (and therefore the context) is recreated.
    pub effects: Option<RenderEffects>,
    /// GL textures for unchanged shell pixmaps, reused across scene builds and
    /// cleared whenever the backend's GL context is recreated.
    pub(crate) shell_textures: crate::backend::render::ShellTextureCache,
    /// True when `GL_RENDERER` reports llvmpipe, softpipe or swrast. The shared
    /// renderer then avoids multi-pass backdrop blur and heavy post effects.
    pub software_gl: bool,
    /// Consecutive failed frames of the nested backend.
    pub(crate) render_failures: u32,
    /// Set when rendering cannot continue; `main` exits with this error.
    pub(crate) fatal_gpu: Option<String>,

    /// The window that most recently received keyboard focus. Shell overlays
    /// do not clear it; they intercept keyboard input while open.
    pub focused: Option<Window>,
    pub fullscreen: Option<Window>,
    pub minimized: Vec<MinimizedWindow>,
    /// Windows hidden by "show desktop", restored by the next call.
    desktop_hidden: Vec<Window>,
    pub(crate) previous_geometry: Vec<(Window, Rectangle<i32, Logical>)>,
    /// Newly mapped windows whose first client-chosen size is not yet known.
    /// The initial configure estimates a size; after the first commit we center
    /// again using the real surface size so a client that prefers a larger
    /// window (for example the 1200 x 804 File Manager) is not left with its
    /// right edge outside the output.
    pending_center: Vec<Window>,
    pub(crate) next_cascade: i32,
    pub(crate) window_memory: crate::window_state::WindowMemory,

    pub children: Vec<Child>,
    /// True between a pointer press on shell chrome and its release. Both
    /// events are withheld from clients.
    pub shell_pointer_capture: bool,
    pub desktop: crate::desktop::Desktop,
    /// A taskbar app button held down with the left button.
    pub taskbar_drag: Option<crate::taskbar_drag::TaskbarDrag>,
    /// Pointer cursor shape requested by edge hit-testing. The nested winit
    /// window applies it with `set_cursor`; the DRM backend maps the same icon
    /// to a software cursor texture drawn by GlesRenderer. Resize grabs keep it
    /// unchanged until the button is released.
    pub cursor_icon: ::winit::window::CursorIcon,
    /// Last image the focused client asked for.
    pub client_cursor: smithay::input::pointer::CursorImageStatus,
    /// Surface a client wants drawn under the pointer while it drags.
    pub dnd_icon: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    /// Press serial of the last left click on the desktop, used when its icon
    /// drag turns into a Wayland drag-and-drop session.
    pub desktop_press_serial: Option<Serial>,
    /// Files offered by a compositor-started desktop drag.
    pub client_drag: Option<crate::dnd::ClientDrag>,
    /// Latest pointer position, for drag callbacks: they run while Smithay
    /// holds the pointer lock, so asking the pointer there never returns.
    pub pointer_pos: smithay::utils::Point<f64, smithay::utils::Logical>,
    /// Surface the drag is over, and what its client answered.
    pub drag_focus: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    pub drag_reply: crate::dnd::Reply,
    pub desktop_drag_paths: Option<Vec<std::path::PathBuf>>,
    /// Background work that copies File Manager drops onto the desktop.
    pub desktop_drops: Vec<std::sync::mpsc::Receiver<()>>,
    /// Cached server-side titlebars, keyed by the client's `wl_surface`.
    pub decorations: HashMap<WlSurface, SystemDecoration>,
    /// Fonts used to rasterize system titlebars.
    pub decoration_fonts: jiuxiao_ui::typography::Fonts,
    /// Surfaces that bound `xdg-decoration`. JiuXiao's own client-decorated
    /// applications never enter this set and therefore keep their own chrome.
    pub ssd_surfaces: HashSet<WlSurface>,
    /// Surfaces whose client explicitly requested client-side decorations.
    pub csd_surfaces: HashSet<WlSurface>,
    /// Hovered titlebar control, keyed by surface.
    pub titlebar_hover: Option<(WlSurface, TitlebarButton)>,
    /// Last click on an SSD titlebar drag region, for double-click maximize.
    pub last_titlebar_press: Option<(WlSurface, Instant)>,
    pub window_preview: WindowPreviewRuntime,
    pub last_vietnamese: jiuxiao_ui::InputLayout,
    pub ime_config: ImeConfig,
    ime_stamp: Option<ImeFileStamp>,
    /// Super is held while the configured shortcut is Super+Space, so the
    /// launcher waits for the key release instead of stealing the chord.
    pub super_pending: bool,
    pub super_chord_used: bool,
    pub task_view_open: bool,
    /// Present while the session is locked.
    pub lock: Option<crate::lock::LockScreen>,
    pub last_input: std::time::Instant,
    pub idle_slept: bool,
    /// The display is blanked until the next key, button or pointer motion.
    pub screen_off: bool,
    /// Wall clock of the previous idle tick, used to notice a resume.
    last_tick: std::time::SystemTime,
    resumed_at: Option<Instant>,
    /// Cached scene, built by the renderer while Task View is open.
    pub task_view: Option<crate::task_view::TaskView>,
}

impl JiuXiaoState {
    /// Advertise the renderer's supported dmabuf formats to clients once.
    pub(crate) fn fail_gpu(&mut self, reason: String) {
        tracing::error!(%reason, "stopping the compositor");
        self.fatal_gpu = Some(reason);
        self.loop_signal.stop();
    }

    pub fn init_dmabuf(&mut self, renderer: &GlesRenderer) {
        if self.dmabuf_global.is_some() {
            return;
        }
        let formats = renderer.dmabuf_formats();
        // Wayland EGL clients (Mesa) select their render device from the
        // dmabuf default feedback. A version 3 global has no feedback, so
        // clients fall back to swrast/llvmpipe even when the compositor has
        // a hardware renderer. Advertise the render node so they can use the
        // same GPU.
        let default_feedback = EGLDevice::device_for_display(renderer.egl_context().display())
            .ok()
            .filter(|device| !device.is_software())
            .and_then(|device| device.try_get_render_node().ok().flatten())
            .and_then(|node| {
                DmabufFeedbackBuilder::new(node.dev_id(), formats.clone())
                    .build()
                    .ok()
            });
        let global = match default_feedback {
            Some(feedback) => {
                info!("zwp_linux_dmabuf_v1 global advertised with render-node feedback");
                self.dmabuf_state
                    .create_global_with_default_feedback::<Self>(&self.display_handle, &feedback)
            }
            None => {
                info!("zwp_linux_dmabuf_v1 global advertised without feedback");
                self.dmabuf_state
                    .create_global::<Self>(&self.display_handle, formats)
            }
        };
        self.dmabuf_global = Some(global);
    }

    pub fn new(event_loop: &mut EventLoop<'static, CalloopData>, display: Display<Self>) -> Self {
        let dh = display.handle();
        let loop_handle = event_loop.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let layer_shell_state = WlrLayerShellState::new::<Self>(&dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(&dh);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let dmabuf_state = DmabufState::new();
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let popups = PopupManager::default();
        smithay::wayland::text_input::TextInputManagerState::new::<Self>(&dh);
        smithay::wayland::input_method::InputMethodManagerState::new::<Self, _>(&dh, |_| true);
        smithay::wayland::virtual_keyboard::VirtualKeyboardManagerState::new::<Self, _>(
            &dh,
            |_| true,
        );

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "jiuxiao-seat");
        seat.add_keyboard(Default::default(), 200, 25)
            .expect("the default seat always has a keyboard");
        seat.add_pointer();

        let socket_name = Self::init_wayland_listener(display, event_loop);
        // Do not overwrite WAYLAND_DISPLAY in this process. `winit::init`
        // runs after state construction and must connect to the host
        // compositor (or use X11 when no host Wayland display exists).
        // JiuXiao clients get this socket explicitly from ApplicationRuntime
        // or from the `--command` environment below.
        // Discover entries for the JiuXiao session, not for the host desktop
        // that happens to be running the nested compositor.
        std::env::set_var("XDG_CURRENT_DESKTOP", "JiuXiao");
        let ime_config = match ime::load_or_import_fcitx(&ime::config_path()) {
            Ok(config) => config,
            Err(error) => {
                warn!(%error, "could not load the shared IME configuration");
                ImeConfig::default()
            }
        };
        let mut shell = ShellHost::new(socket_name.clone());
        let layout = crate::ime::layout_for(&ime_config);
        shell.snapshot.input_layout = layout;
        let last_vietnamese = if layout == jiuxiao_ui::InputLayout::English {
            jiuxiao_ui::InputLayout::Telex
        } else {
            layout
        };
        init_ime_socket(event_loop);

        Self {
            start_time: Instant::now(),
            socket_name: socket_name.clone(),
            display_handle: dh,
            loop_handle,
            space: Space::default(),
            loop_signal: event_loop.get_signal(),
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            layer_shell_state,
            fractional_scale_state,
            viewporter_state,
            shm_state,
            dmabuf_state,
            dmabuf_global: None,
            output_manager_state,
            seat_state,
            data_device_state,
            popups,
            seat,
            shell,
            output: None,
            damage_tracker: None,
            effects: None,
            shell_textures: Default::default(),
            software_gl: false,
            render_failures: 0,
            fatal_gpu: None,
            focused: None,
            fullscreen: None,
            minimized: Vec::new(),
            desktop_hidden: Vec::new(),
            previous_geometry: Vec::new(),
            pending_center: Vec::new(),
            next_cascade: 0,
            window_memory: crate::window_state::WindowMemory::load(),
            children: Vec::new(),
            shell_pointer_capture: false,
            desktop: {
                let mut desktop = crate::desktop::Desktop::new();
                desktop.socket = socket_name.clone();
                desktop
            },
            taskbar_drag: None,
            cursor_icon: ::winit::window::CursorIcon::Default,
            client_cursor: smithay::input::pointer::CursorImageStatus::default_named(),
            dnd_icon: None,
            desktop_press_serial: None,
            desktop_drag_paths: None,
            client_drag: None,
            pointer_pos: Default::default(),
            drag_focus: None,
            drag_reply: Default::default(),
            desktop_drops: Vec::new(),
            decorations: HashMap::new(),
            decoration_fonts: jiuxiao_ui::typography::Fonts::new(),
            ssd_surfaces: HashSet::new(),
            csd_surfaces: HashSet::new(),
            titlebar_hover: None,
            last_titlebar_press: None,
            window_preview: WindowPreviewRuntime::default(),
            last_vietnamese,
            ime_config,
            ime_stamp: Some(ime_file_stamp()),
            super_pending: false,
            super_chord_used: false,
            task_view_open: false,
            lock: None,
            last_input: std::time::Instant::now(),
            idle_slept: false,
            screen_off: false,
            last_tick: std::time::SystemTime::now(),
            resumed_at: None,
            task_view: None,
        }
    }

    fn init_wayland_listener(
        display: Display<Self>,
        event_loop: &mut EventLoop<CalloopData>,
    ) -> OsString {
        let listening_socket =
            ListeningSocketSource::new_auto().expect("could not bind a Wayland socket");
        let socket_name = listening_socket.socket_name().to_os_string();
        let loop_handle = event_loop.handle();

        // Menu service for apps (see `jiuxiao_ui::controls::menu::remote`).
        use jiuxiao_ui::controls::menu::remote;
        if let Some(path) = remote::socket_path(&socket_name.to_string_lossy()) {
            let _ = std::fs::remove_file(&path);
            match std::os::unix::net::UnixListener::bind(&path).and_then(|l| l.set_nonblocking(true).map(|()| l)) {
                Ok(listener) => {
                    let source = Generic::new(listener, Interest::READ, Mode::Level);
                    let added = loop_handle.insert_source(source, |_, listener, data| {
                        if let Ok((stream, _)) = listener.accept() {
                            let state = &mut data.state;
                            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(50)));
                            let (anchor, entries) = remote::read_request(&stream);
                            if let (false, None, Some(pointer)) = (entries.is_empty(), &state.lock, state.seat.get_pointer()) {
                                let pos = pointer.current_location();
                                state.shell.close_overlays();
                                state.desktop.open_remote(pos.x as f32, pos.y as f32, anchor, entries, stream);
                                state.shell.invalidate();
                            }
                        }
                        Ok(smithay::reexports::calloop::PostAction::Continue)
                    });
                    if added.is_err() {
                        warn!("could not watch the menu socket");
                    }
                }
                Err(error) => warn!(%error, "could not bind the menu socket"),
            }
        }

        loop_handle
            .insert_source(listening_socket, move |client_stream, _, data| {
                if let Err(error) = data
                    .state
                    .display_handle
                    .insert_client(client_stream, Arc::new(ClientState::default()))
                {
                    warn!(%error, "could not insert Wayland client");
                }
            })
            .expect("could not register Wayland listening socket");

        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, data| {
                    // Safety: the display is owned by CalloopData and is not
                    // dropped while this source is registered.
                    unsafe {
                        display
                            .get_mut()
                            .dispatch_clients(&mut data.state)
                            .map_err(|error| {
                                warn!(%error, "Wayland client dispatch failed");
                            })
                            .ok();
                    }
                    // Any client request (a surface commit, a new window, a
                    // destroyed toplevel, ...) can change the scene. Render
                    // one frame in response instead of redrawing forever.
                    if let Some(backend) = data.backend.as_ref() {
                        backend.request_redraw();
                    }
                    Ok(PostAction::Continue)
                },
            )
            .expect("could not register Wayland display source");

        socket_name
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.space.outputs().find(|output| {
            self.space
                .output_geometry(output)
                .map(|geometry| geometry.contains(pos.to_i32_round()))
                .unwrap_or(false)
        })?;
        let output_geo = self.space.output_geometry(output)?;
        let relative = pos - output_geo.loc.to_f64();
        let layers = layer_map_for_output(output);

        let upper_layer = layers
            .layer_under(Layer::Overlay, relative)
            .or_else(|| layers.layer_under(Layer::Top, relative))
            .and_then(|layer| {
                let layer_loc = layers.layer_geometry(layer)?.loc;
                layer
                    .surface_under(relative - layer_loc.to_f64(), WindowSurfaceType::ALL)
                    .map(|(surface, surface_loc)| {
                        (surface, surface_loc + layer_loc + output_geo.loc)
                    })
            });
        if let Some(focus) = upper_layer {
            return Some((focus.0, focus.1.to_f64()));
        }

        if let Some((window, location)) = self.space.element_under(pos) {
            if let Some((surface, surface_loc)) =
                window.surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
            {
                return Some((surface, (surface_loc + location).to_f64()));
            }
        }

        let lower_layer = layers
            .layer_under(Layer::Bottom, relative)
            .or_else(|| layers.layer_under(Layer::Background, relative))
            .and_then(|layer| {
                let layer_loc = layers.layer_geometry(layer)?.loc;
                layer
                    .surface_under(relative - layer_loc.to_f64(), WindowSurfaceType::ALL)
                    .map(|(surface, surface_loc)| {
                        (surface, surface_loc + layer_loc + output_geo.loc)
                    })
            });
        lower_layer.map(|(surface, location)| (surface, location.to_f64()))
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .map(|toplevel| toplevel.wl_surface() == surface)
                    .unwrap_or(false)
            })
            .cloned()
    }

    /// Find a toplevel whether it is currently mapped or minimized.
    pub fn window_for_surface_including_minimized(&self, surface: &WlSurface) -> Option<Window> {
        self.window_for_surface(surface).or_else(|| {
            self.minimized
                .iter()
                .find(|entry| {
                    entry
                        .window
                        .toplevel()
                        .map(|toplevel| toplevel.wl_surface() == surface)
                        .unwrap_or(false)
                })
                .map(|entry| entry.window.clone())
        })
    }

    pub fn output_geometry(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.output.as_ref()?;
        self.space.output_geometry(output)
    }

    /// Area available to ordinary windows, excluding the JiuXiao taskbar.
    pub fn usable_geometry(&self) -> Option<Rectangle<i32, Logical>> {
        let geometry = self.output_geometry()?;
        let taskbar_height = self.shell.snapshot.taskbar_height.clamp(40, 96);
        // An auto-hidden taskbar reserves no space.
        let taskbar_height = if self.shell.snapshot.auto_hide {
            0
        } else {
            taskbar_height
        };
        let y_offset = match self.shell.snapshot.taskbar_position {
            jiuxiao_core::config::TaskbarPosition::Top => taskbar_height,
            jiuxiao_core::config::TaskbarPosition::Bottom => 0,
        };
        let height = (geometry.size.h - taskbar_height).max(1);
        Some(Rectangle::new(
            Point::from((geometry.loc.x, geometry.loc.y + y_offset)),
            Size::from((geometry.size.w.max(1), height)),
        ))
    }

    /// Put a maximized or fullscreen window where its state says. False for
    /// an ordinary window.
    pub(crate) fn place_stateful_window(&mut self, window: &Window) -> bool {
        let Some(toplevel) = window.toplevel() else {
            return false;
        };
        let (fullscreen, maximized) = toplevel.with_pending_state(|state| {
            (
                state.states.contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Fullscreen),
                state.states.contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized),
            )
        });
        if fullscreen {
            let Some(screen) = self.output_geometry() else {
                return false;
            };
            self.space.map_element(window.clone(), screen.loc, true);
            self.fullscreen = Some(window.clone());
            self.sync_shell_windows();
        } else if maximized {
            let Some(area) = self.usable_geometry() else {
                return false;
            };
            let titlebar = self.system_decoration_height(window);
            self.space.map_element(
                window.clone(),
                (area.loc.x, area.loc.y + titlebar),
                true,
            );
        }
        fullscreen || maximized
    }

    /// Put the remembered size (and maximized state) into the initial
    /// configure, so the client draws its first frame at that size instead of
    /// opening at its default and then jumping.
    pub(crate) fn apply_saved_size(&mut self, window: &Window) {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State as Xdg;
        let (Some(toplevel), Some(area)) = (window.toplevel(), self.usable_geometry()) else {
            return;
        };
        let Some(saved) = self
            .memory_key(window)
            .and_then(|key| self.window_memory.get(&key))
        else {
            return;
        };
        let titlebar = self.system_decoration_height(window);
        toplevel.with_pending_state(|state| {
            // A client that asked to start maximized or fullscreen already
            // has its size.
            if state.states.contains(Xdg::Maximized) || state.states.contains(Xdg::Fullscreen) {
                return;
            }
            if saved.maximized {
                state.states.set(Xdg::Maximized);
                state.size = Some(Size::from((area.size.w, (area.size.h - titlebar).max(1))));
            } else {
                state.size = Some(saved.fit(area, titlebar).size);
            }
        });
    }

    /// Place a newly mapped window once its first buffer reveals its real
    /// size. This runs exactly once per window. A known application returns to
    /// its saved rectangle; anything else opens in the middle of the work area.
    pub fn center_pending_window(&mut self, window: &Window) {
        let Some(index) = self.pending_center.iter().position(|entry| entry == window) else {
            return;
        };
        let Some(area) = self.usable_geometry() else {
            return;
        };
        let geometry = window.geometry();
        if geometry.size.w <= 0 || geometry.size.h <= 0 {
            return;
        }
        self.pending_center.remove(index);

        let titlebar = self.system_decoration_height(window);
        let saved = self
            .memory_key(window)
            .and_then(|key| self.window_memory.get(&key));
        let step = self.ssd_titlebar_height().max(32);
        let occupied = self.occupied_corners(window);

        // Where the window goes when it is neither maximized nor fullscreen.
        // A second window of one application steps away from the first.
        let normal = match saved {
            Some(saved) => {
                let rect = saved.fit(area, titlebar);
                let outer = Point::from((rect.loc.x, rect.loc.y - titlebar));
                let free = free_position(
                    area,
                    (rect.size.w, rect.size.h + titlebar),
                    outer,
                    step,
                    &occupied,
                );
                Rectangle::new(Point::from((free.x, free.y + titlebar)), rect.size)
            }
            None => {
                let total = (geometry.size.w, geometry.size.h + titlebar);
                let middle = centered_position(area, total);
                let free = free_position(area, total, middle, step, &occupied);
                Rectangle::new(Point::from((free.x, free.y + titlebar)), geometry.size)
            }
        };

        // The client asked to start maximized or fullscreen: honour that, and
        // give it a sensible rectangle to restore to.
        if self.place_stateful_window(window) {
            self.previous_geometry
                .retain(|(candidate, _)| candidate != window);
            self.previous_geometry.push((window.clone(), normal));
            return;
        }

        // Dialogs stay centred over the work area.
        if window.toplevel().is_some_and(|t| t.parent().is_some()) {
            let middle = centered_position(
                area,
                (geometry.size.w, geometry.size.h + titlebar),
            );
            self.space
                .map_element(window.clone(), (middle.x, middle.y + titlebar), true);
            return;
        }

        self.space.map_element(window.clone(), normal.loc, true);
        if saved.is_none() {
            return;
        }
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| state.size = Some(normal.size));
            toplevel.send_pending_configure();
        }
        if saved.is_some_and(|saved| saved.maximized) {
            self.previous_geometry
                .retain(|(candidate, _)| candidate != window);
            self.previous_geometry.push((window.clone(), normal));
            self.maximize_window(window);
        }
    }

    /// Outer top-left corners of the other windows already on the desktop,
    /// minimized ones included so they are not covered when restored.
    fn occupied_corners(&self, new: &Window) -> Vec<Point<i32, Logical>> {
        self.space
            .elements()
            .filter(|window| *window != new && !self.pending_center.contains(window))
            .filter_map(|window| Some((window, self.space.element_location(window)?)))
            .chain(self.minimized.iter().map(|entry| (&entry.window, entry.location)))
            .map(|(window, loc)| {
                Point::from((loc.x, loc.y - self.system_decoration_height(window)))
            })
            .collect()
    }

    pub fn track_pending_center(&mut self, window: &Window) {
        if !self.pending_center.iter().any(|entry| entry == window) {
            self.pending_center.push(window.clone());
        }
    }

    pub fn taskbar_id_for_window(&self, window: &Window) -> Option<String> {
        let app_id = window_app_id(window)?;
        Some(
            self.shell
                .runtime
                .catalog()
                .for_app_id(&app_id)
                .map(|entry| entry.id.clone())
                .unwrap_or(app_id),
        )
    }

    pub fn sync_shell_windows(&mut self) {
        let mut running = self
            .space
            .elements()
            .filter_map(|window| self.taskbar_id_for_window(window))
            .collect::<Vec<_>>();
        // A minimized window is still running: it keeps its taskbar icon,
        // running indicator and preview card even while unmapped from space.
        running.extend(
            self.minimized
                .iter()
                .filter_map(|entry| self.taskbar_id_for_window(&entry.window)),
        );
        // A dialog is not an app: it never gets a taskbar button.
        running.retain(|id| id != "org.jiuxiao.openwith");
        let active = self
            .focused
            .as_ref()
            .and_then(|window| self.taskbar_id_for_window(window));
        self.shell.sync_windows(&running, active.as_deref());
    }

    /// Focus a mapped window, updating xdg activation state and keyboard focus.
    /// Collect finished desktop drops and rescan the desktop when one arrived.
    pub fn poll_desktop_drops(&mut self) -> bool {
        if let Some(job) = self.desktop.take_job() {
            self.desktop_drops.push(job);
        }
        if self.desktop_drops.is_empty() {
            return false;
        }
        let mut changed = false;
        let mut keep = Vec::new();
        for receiver in self.desktop_drops.drain(..) {
            match receiver.try_recv() {
                Ok(()) => changed = true,
                Err(std::sync::mpsc::TryRecvError::Empty) => keep.push(receiver),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => changed = true,
            }
        }
        self.desktop_drops = keep;
        if changed {
            self.desktop.refresh();
            self.shell.invalidate();
        }
        changed
    }

    pub fn focus_window(&mut self, window: Option<Window>, serial: Serial, raise: bool) {
        if window.is_some() {
            self.desktop.blur();
        }
        if let Some(window) = &window {
            if raise {
                self.space.raise_element(window, true);
            }
        }

        let windows = self.space.elements().cloned().collect::<Vec<_>>();
        for candidate in windows {
            let active = window.as_ref() == Some(&candidate);
            candidate.set_activated(active);
            // Before the initial configure, `send_pending_configure` always
            // sends, which would be too early for the remembered size. The
            // activated state goes out with that first configure instead.
            if let Some(toplevel) = candidate.toplevel() {
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
        }

        let focus_surface = window
            .as_ref()
            .and_then(Window::toplevel)
            .map(|toplevel| toplevel.wl_surface().clone());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, focus_surface, serial);
        }
        self.focused = window;
        self.sync_shell_windows();
    }

    pub fn recover_focus(&mut self) {
        if self
            .focused
            .as_ref()
            .map(|window| self.space.elements().any(|candidate| candidate == window))
            .unwrap_or(false)
        {
            return;
        }
        let next = self.space.elements().next_back().cloned();
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        self.focus_window(next, serial, false);
    }

    pub fn remove_window(&mut self, window: &Window) {
        self.remember_window(window);
        self.space.unmap_elem(window);
        self.minimized.retain(|entry| &entry.window != window);
        self.previous_geometry
            .retain(|(candidate, _)| candidate != window);
        if self.fullscreen.as_ref() == Some(window) {
            self.fullscreen = None;
        }
        if self.focused.as_ref() == Some(window) {
            self.focused = None;
        }
        self.recover_focus();
        self.sync_shell_windows();
    }

    fn save_previous_geometry(&mut self, window: &Window) {
        if self
            .previous_geometry
            .iter()
            .any(|(candidate, _)| candidate == window)
        {
            return;
        }
        if let Some(geometry) = self.space.element_geometry(window) {
            self.previous_geometry.push((window.clone(), geometry));
        }
    }

    fn take_previous_geometry(&mut self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        self.previous_geometry
            .iter()
            .position(|(candidate, _)| candidate == window)
            .map(|index| self.previous_geometry.remove(index).1)
    }

    pub fn minimize_window(&mut self, window: &Window) {
        let Some(location) = self.space.element_location(window) else {
            return;
        };
        if self.minimized.iter().any(|entry| &entry.window == window) {
            return;
        }
        self.remember_window(window);
        let previous_focus = self.focused.as_ref() == Some(window);
        self.space.unmap_elem(window);
        if self.fullscreen.as_ref() == Some(window) {
            self.fullscreen = None;
        }
        self.minimized.push(MinimizedWindow {
            window: window.clone(),
            location,
            previous_focus,
        });
        if self.focused.as_ref() == Some(window) {
            self.focused = None;
            self.recover_focus();
        }
        self.sync_shell_windows();
    }

    pub fn restore_minimized(&mut self, window: &Window, location: Point<i32, Logical>) {
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        self.space.map_element(window.clone(), location, true);
        self.minimized.retain(|entry| &entry.window != window);
        self.focus_window(Some(window.clone()), serial, true);
    }

    pub fn maximize_window(&mut self, window: &Window) {
        let Some(area) = self.usable_geometry() else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        self.save_previous_geometry(window);
        // Server-decorated windows spend the titlebar height at the top of
        // the work area; the client receives only the content height.
        let titlebar = self.system_decoration_height(window);
        let content_location = Point::from((area.loc.x, area.loc.y + titlebar));
        let content_size = Size::from((area.size.w, (area.size.h - titlebar).max(1)));
        toplevel.with_pending_state(|state| {
            state.states.set(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized,
            );
            state.size = Some(content_size);
        });
        self.space
            .map_element(window.clone(), content_location, true);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.remember_window(window);
    }

    pub fn unmaximize_window(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let Some(old) = self.take_previous_geometry(window) else {
            return;
        };
        toplevel.with_pending_state(|state| {
            state.states.unset(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized,
            );
            state.size = Some(old.size);
        });
        self.space.map_element(window.clone(), old.loc, true);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    /// Toggle a window between maximized and restored states.
    pub fn toggle_maximize(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        if toplevel
            .current_state()
            .states
            .contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized)
        {
            self.unmaximize_window(window);
        } else {
            self.maximize_window(window);
        }
    }

    pub fn fullscreen_window(
        &mut self,
        window: &Window,
        wl_output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        let Some(output) = self.output.clone() else {
            return;
        };
        let Some(geometry) = self.space.output_geometry(&output) else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        self.save_previous_geometry(window);
        toplevel.with_pending_state(|state| {
            state.states.set(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Fullscreen,
            );
            state.size = Some(geometry.size);
            state.fullscreen_output = wl_output;
        });
        self.space.map_element(window.clone(), geometry.loc, true);
        self.fullscreen = Some(window.clone());
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.sync_shell_windows();
    }

    pub fn unfullscreen_window(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let Some(old) = self.take_previous_geometry(window) else {
            self.fullscreen = None;
            return;
        };
        toplevel.with_pending_state(|state| {
            state.states.unset(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Fullscreen,
            );
            state.size = Some(old.size);
            state.fullscreen_output = None;
        });
        self.space.map_element(window.clone(), old.loc, true);
        if self.fullscreen.as_ref() == Some(window) {
            self.fullscreen = None;
        }
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.sync_shell_windows();
    }

    /// Launch an application from its desktop ID and track its child process
    /// only for reaping. Windows remain authoritative for the taskbar.
    pub fn launch_app(&mut self, id: &str) {
        match self.shell.runtime.launch(id) {
            Ok(child) => {
                info!(%id, pid = child.id(), "launched application");
                self.children.push(child);
            }
            Err(error) => warn!(%id, %error, "application launch failed"),
        }
    }

    fn launch_tool(&mut self, ids: &[&str], fallback: &str) -> bool {
        for id in ids {
            if self.shell.runtime.catalog().get(id).is_some() {
                self.launch_app(id);
                return true;
            }
        }
        match Command::new(fallback).spawn() {
            Ok(child) => {
                info!(program = fallback, pid = child.id(), "started system tool");
                self.children.push(child);
                true
            }
            Err(error) => {
                warn!(program = fallback, %error, "system tool is unavailable");
                false
            }
        }
    }

    fn launch_tool_with_args(&mut self, ids: &[&str], fallback: &str, args: &[&str]) -> bool {
        for id in ids {
            if self.shell.runtime.catalog().get(id).is_some() {
                match self.shell.runtime.launch_with_args(id, args) {
                    Ok(child) => {
                        info!(%id, ?args, pid = child.id(), "launched application with arguments");
                        self.children.push(child);
                        return true;
                    }
                    Err(error) => warn!(%id, %error, "application launch failed"),
                }
            }
        }
        match Command::new(fallback).args(args).spawn() {
            Ok(child) => {
                info!(
                    program = fallback,
                    ?args,
                    pid = child.id(),
                    "started system tool"
                );
                self.children.push(child);
                true
            }
            Err(error) => {
                warn!(program = fallback, %error, "system tool is unavailable");
                false
            }
        }
    }

    fn launch_terminal_tool(&mut self, command: &str) -> bool {
        for (terminal, args) in [("jiuxiao-terminal", vec!["-e", command])] {
            match Command::new(terminal).args(args).spawn() {
                Ok(child) => {
                    info!(
                        program = terminal,
                        command,
                        pid = child.id(),
                        "started terminal tool"
                    );
                    self.children.push(child);
                    return true;
                }
                Err(_) => continue,
            }
        }
        warn!(command, "no terminal is available for the system tool");
        false
    }

    fn run_session_command(&mut self, program: &str, args: &[&str]) {
        match Command::new(program).args(args).spawn() {
            Ok(child) => {
                info!(program, ?args, pid = child.id(), "started session command");
                self.children.push(child);
            }
            Err(error) => warn!(program, ?args, %error, "session command failed"),
        }
    }

    /// Every window of one app: mapped ones first, then minimized ones.
    fn mapped_windows(&self, id: &str) -> Vec<Window> {
        self.space
            .elements()
            .filter(|window| self.taskbar_id_for_window(window).as_deref() == Some(id))
            .cloned()
            .collect()
    }

    pub fn minimize_app(&mut self, id: &str) {
        for window in self.mapped_windows(id) {
            self.minimize_window(&window);
        }
    }

    pub fn close_app(&mut self, id: &str) {
        for window in self.preview_windows_for_app(id) {
            if let Some(toplevel) = window.toplevel() {
                toplevel.send_close();
            }
        }
    }

    /// Raise the next (or previous) window of an app; used by the wheel.
    pub fn cycle_app(&mut self, id: &str, forward: bool) {
        let windows = self.mapped_windows(id);
        let target = if forward {
            windows.first()
        } else if windows.len() > 1 {
            windows.get(windows.len() - 2)
        } else {
            windows.first()
        };
        if let Some(window) = target.cloned() {
            let serial = smithay::utils::SERIAL_COUNTER.next_serial();
            self.focus_window(Some(window), serial, true);
        }
    }

    /// Minimize everything, or bring back what the last call minimized.
    pub fn show_desktop(&mut self) {
        let mapped = self.space.elements().cloned().collect::<Vec<_>>();
        if mapped.is_empty() {
            for window in std::mem::take(&mut self.desktop_hidden) {
                if let Some(index) = self
                    .minimized
                    .iter()
                    .position(|entry| entry.window == window)
                {
                    let entry = self.minimized.remove(index);
                    self.space
                        .map_element(entry.window.clone(), entry.location, true);
                    let serial = smithay::utils::SERIAL_COUNTER.next_serial();
                    self.focus_window(Some(entry.window), serial, true);
                }
            }
        } else {
            for window in &mapped {
                self.minimize_window(window);
            }
            self.desktop_hidden = mapped;
        }
    }

    /// Activate the n-th taskbar app (Super+1 … Super+9).
    pub fn activate_taskbar_index(&mut self, index: usize) {
        let id = jiuxiao_ui::components::taskbar_apps(&self.shell.snapshot)
            .get(index)
            .map(|app| app.id.clone());
        if let Some(id) = id {
            self.shell.close_overlays();
            self.activate_app(&id);
        }
    }

    /// English to the last Vietnamese method used, and back.
    pub fn toggle_input_language(&mut self) {
        let current = self.shell.snapshot.input_layout;
        let next = if current == jiuxiao_ui::InputLayout::English {
            self.last_vietnamese
        } else {
            self.last_vietnamese = current;
            jiuxiao_ui::InputLayout::English
        };
        self.select_input_layout(next);
    }

    /// User-initiated switch from the taskbar or the configured shortcut.
    /// This updates the shared JSON so Settings and the compositor agree.
    pub fn select_input_layout(&mut self, layout: jiuxiao_ui::InputLayout) {
        let (enabled, method) = match layout {
            jiuxiao_ui::InputLayout::English => (false, self.ime_config.input_method),
            jiuxiao_ui::InputLayout::Telex => (true, ImeInputMethod::Telex),
            jiuxiao_ui::InputLayout::Vni => (true, ImeInputMethod::Vni),
        };
        if self.ime_config.enabled != enabled || (enabled && self.ime_config.input_method != method)
        {
            self.ime_config.enabled = enabled;
            if enabled {
                self.ime_config.input_method = method;
            }
            self.persist_ime_config();
        }
        if layout != jiuxiao_ui::InputLayout::English {
            self.last_vietnamese = layout;
        }
        self.set_input_layout(layout);
    }

    pub fn ime_shortcut_pressed(&self, ctrl: bool, logo: bool, alt: bool, keysym: u32) -> bool {
        crate::ime::shortcut_matches(self.ime_config.shortcut, ctrl, logo, alt, keysym)
    }

    pub fn set_input_layout(&mut self, layout: jiuxiao_ui::InputLayout) {
        // With an IME the daemon composes text, over an unchanged US layout.
        if crate::ime::switch_engine(layout, self.ime_config.clone()) {
            self.shell.snapshot.input_layout = layout;
            self.shell.invalidate();
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let config = smithay::input::keyboard::XkbConfig {
            layout: layout.xkb(),
            ..Default::default()
        };
        match keyboard.set_xkb_config(self, config) {
            Ok(()) => {
                self.shell.snapshot.input_layout = layout;
                self.shell.invalidate();
            }
            Err(error) => warn!(
                ?error,
                layout = layout.xkb(),
                "could not switch keyboard layout"
            ),
        }
    }

    fn persist_ime_config(&mut self) {
        if let Err(error) = ime::save_atomic(&ime::config_path(), &self.ime_config) {
            warn!(%error, "could not save the shared IME configuration");
            return;
        }
        self.ime_stamp = Some(ime_file_stamp());
        ime::notify_changed();
    }

    fn apply_ime_config(&mut self, config: ImeConfig) {
        self.ime_config = config;
        let layout = crate::ime::layout_for(&self.ime_config);
        if layout != jiuxiao_ui::InputLayout::English {
            self.last_vietnamese = layout;
        }
        self.set_input_layout(layout);
    }

    /// Reload the shared file. `force` is used by the socket notification;
    /// normal event-loop ticks still skip work when metadata is unchanged.
    pub fn reload_ime_config(&mut self, force: bool) -> bool {
        let stamp = ime_file_stamp();
        if !force && self.ime_stamp.as_ref() == Some(&stamp) {
            return false;
        }
        self.ime_stamp = Some(stamp);
        match ime::load(&ime::config_path()) {
            Ok(config) if config != self.ime_config => {
                self.apply_ime_config(config);
                true
            }
            Ok(_) => false,
            Err(error) => {
                warn!(%error, "could not reload the shared IME configuration");
                false
            }
        }
    }

    /// Volume through PipeWire, falling back to PulseAudio.
    pub fn change_volume(&mut self, up: bool) {
        let step = if up { "5%+" } else { "5%-" };
        match Command::new("wpctl")
            .args(["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", step])
            .spawn()
        {
            Ok(child) => self.children.push(child),
            Err(_) => {
                let step = if up { "+5%" } else { "-5%" };
                self.run_session_command("pactl", &["set-sink-volume", "@DEFAULT_SINK@", step]);
            }
        }
    }

    /// Right click on shell chrome opens the matching context menu.
    pub fn open_context_menu(&mut self, x: f64, y: f64) {
        use jiuxiao_ui::{Flyout, ShellAction};
        self.close_window_preview();
        self.close_task_view();
        self.desktop.close_menu();
        // Only one menu at a time: the focused app loses focus and closes its own.
        self.focus_window(None, smithay::utils::SERIAL_COUNTER.next_serial(), false);
        let anchor_x = x as i32;
        // An app's menu hangs from its icon, wherever inside it was clicked.
        let icon_x = self.shell.hit_center_x(x, y).map_or(anchor_x, |center| center.round() as i32);
        match self.shell.hit_test(x, y) {
            Some(ShellAction::ActivateApp(id) | ShellAction::LaunchApp(id)) => {
                let installed = self.shell.is_installed(&id);
                self.preview_click_suppressed(&id);
                self.shell.toggle_flyout(Flyout::AppMenu {
                    id,
                    anchor_x: icon_x,
                    installed,
                });
            }
            _ if self.shell.on_taskbar(y) && self.shell.taskbar_blank(x) => self.shell.toggle_flyout(Flyout::BarMenu { anchor_x }),
            _ => {}
        }
    }

    /// Type one key from the on-screen keyboard, wrapped in sticky modifiers.
    fn osk_key(&mut self, code: u32) {
        let held = [
            (self.shell.snapshot.osk_ctrl, 29),
            (self.shell.snapshot.osk_alt, 56),
            (self.shell.snapshot.osk_shift, 42),
        ]
        .into_iter()
        .filter_map(|(on, modifier)| on.then_some(modifier))
        .collect::<Vec<_>>();
        for &modifier in &held {
            self.send_evdev_key(modifier, true);
        }
        self.send_evdev_key(code, true);
        self.send_evdev_key(code, false);
        for &modifier in held.iter().rev() {
            self.send_evdev_key(modifier, false);
        }
        if !held.is_empty() {
            self.shell.snapshot.osk_ctrl = false;
            self.shell.snapshot.osk_alt = false;
            self.shell.snapshot.osk_shift = false;
            self.shell.invalidate();
        }
    }

    pub fn activate_app(&mut self, id: &str) {
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        let visible = self
            .space
            .elements()
            .filter(|window| self.taskbar_id_for_window(window).as_deref() == Some(id))
            .cloned()
            .collect::<Vec<_>>();

        if let Some(topmost) = visible.last().cloned() {
            // Clicking the app that already has focus puts it away, or steps
            // to its next window when it has several.
            if self.focused.as_ref() == Some(&topmost) {
                if visible.len() > 1 {
                    self.cycle_app(id, true);
                } else {
                    self.minimize_window(&topmost);
                }
                return;
            }
            self.focus_window(Some(topmost), serial, true);
            return;
        }

        if let Some(index) = self
            .minimized
            .iter()
            .rposition(|entry| self.taskbar_id_for_window(&entry.window).as_deref() == Some(id))
        {
            let entry = self.minimized.remove(index);
            self.space
                .map_element(entry.window.clone(), entry.location, true);
            self.focus_window(Some(entry.window), serial, true);
            return;
        }

        self.launch_app(id);
    }

    // -----------------------------------------------------------------
    // Taskbar window previews
    // -----------------------------------------------------------------

    /// Windows of one taskbar app in card order: mapped windows first, then
    /// minimized windows. Minimized toplevels keep their last committed
    /// buffer, so their preview shows the live surface content too.
    pub fn preview_windows_for_app(&self, app_id: &str) -> Vec<Window> {
        let mut windows = self
            .space
            .elements()
            .filter(|window| self.taskbar_id_for_window(window).as_deref() == Some(app_id))
            .cloned()
            .collect::<Vec<_>>();
        windows.extend(
            self.minimized
                .iter()
                .filter(|entry| {
                    self.taskbar_id_for_window(&entry.window).as_deref() == Some(app_id)
                })
                .map(|entry| entry.window.clone()),
        );
        windows
    }

    pub(crate) fn window_title(&self, window: &Window) -> String {
        let title = window.toplevel().and_then(|toplevel| {
            smithay::wayland::compositor::with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|data| data.lock().ok().and_then(|attrs| attrs.title.clone()))
            })
        });
        if let Some(title) = title.filter(|title| !title.trim().is_empty()) {
            return title;
        }
        let id = self.taskbar_id_for_window(window);
        id.as_deref()
            .and_then(|id| {
                self.shell
                    .runtime
                    .catalog()
                    .get(id)
                    .map(|entry| entry.name.clone())
            })
            .or(id)
            .unwrap_or_else(|| "Window".into())
    }

    pub(crate) fn preview_aspect(&self, window: &Window) -> f32 {
        let size = window.geometry().size;
        if size.w <= 0 || size.h <= 0 {
            return 16.0 / 10.0;
        }
        let titlebar = self.system_decoration_height(window).max(0);
        size.w as f32 / (size.h + titlebar).max(1) as f32
    }

    fn build_preview_view(
        &self,
        app_id: &str,
        windows: &[Window],
    ) -> jiuxiao_ui::WindowPreviewView {
        let app = self.shell.snapshot.apps.iter().find(|app| app.id == app_id);
        let cards = windows
            .iter()
            .map(|window| {
                let minimized = self.minimized.iter().any(|entry| &entry.window == window);
                jiuxiao_ui::PreviewCard {
                    title: self.window_title(window),
                    aspect: self.preview_aspect(window),
                    active: self.focused.as_ref() == Some(window),
                    minimized,
                }
            })
            .collect();
        jiuxiao_ui::WindowPreviewView {
            open: true,
            app_id: app_id.to_string(),
            app_name: app
                .map(|app| app.name.clone())
                .unwrap_or_else(|| app_id.to_string()),
            icon: app.and_then(|app| app.icon.clone()),
            cards,
            hover_card: self.window_preview.hover_card,
            hover_close: self.window_preview.hover_close,
        }
    }

    /// Rebuild the painted preview from live windows; called after hover
    /// changes and on every redraw tick while the flyout is open.
    fn refresh_preview_snapshot(&mut self) {
        let Some(app_id) = self.window_preview.app_id.clone() else {
            return;
        };
        let windows = self.preview_windows_for_app(&app_id);
        if windows.is_empty() {
            self.close_window_preview();
            return;
        }
        self.window_preview.windows = windows;
        let view = self.build_preview_view(&app_id, &self.window_preview.windows);
        if self.shell.snapshot.preview != view {
            self.shell.snapshot.preview = view;
            self.shell.invalidate();
        }
    }

    pub fn open_window_preview(&mut self, app_id: &str) {
        let windows = self.preview_windows_for_app(app_id);
        if windows.is_empty() {
            return;
        }
        self.window_preview.app_id = Some(app_id.to_string());
        self.window_preview.windows = windows;
        self.window_preview.hide_at = None;
        self.window_preview.hover_card = None;
        self.window_preview.hover_close = None;
        self.refresh_preview_snapshot();
    }

    pub fn close_window_preview(&mut self) {
        let was_open = self.shell.snapshot.preview.open
            || self.window_preview.app_id.is_some()
            || !self.window_preview.windows.is_empty();
        self.window_preview.app_id = None;
        self.window_preview.windows.clear();
        self.window_preview.hide_at = None;
        self.window_preview.hover_card = None;
        self.window_preview.hover_close = None;
        if was_open {
            self.shell.snapshot.preview = jiuxiao_ui::WindowPreviewView::default();
            self.shell.invalidate();
        }
    }

    pub fn tick_window_preview(&mut self) {
        if self.fullscreen.is_some() {
            self.close_window_preview();
            return;
        }
        if !self.shell.snapshot.preview.open {
            if self.window_preview.app_id.is_some() {
                self.window_preview.app_id = None;
                self.window_preview.windows.clear();
                self.window_preview.hide_at = None;
                self.window_preview.hover_card = None;
                self.window_preview.hover_close = None;
            }
            return;
        }
        if self
            .window_preview
            .hide_at
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.close_window_preview();
            return;
        }
        if self.window_preview.app_id.is_some() {
            self.refresh_preview_snapshot();
        }
    }

    /// A click on a taskbar app icon activates its topmost window. Keep the
    /// hover flyout suppressed for that icon until the pointer leaves, so the
    /// immediate post-click hover refresh does not reopen it.
    fn preview_click_suppressed(&mut self, id: &str) {
        self.close_window_preview();
        self.window_preview.suppressed_app = Some(id.to_string());
    }

    fn handle_preview_hover(&mut self, action: Option<&jiuxiao_ui::ShellAction>) {
        use jiuxiao_ui::ShellAction;
        let now = Instant::now();
        match action {
            Some(ShellAction::ActivateApp(id)) => {
                if self.shell.other_overlay_open() {
                    self.close_window_preview();
                    return;
                }
                if self.window_preview.suppressed_app.as_deref() == Some(id.as_str()) {
                    return;
                }
                self.window_preview.suppressed_app = None;
                if self.shell.snapshot.preview.open
                    && self.window_preview.app_id.as_deref() == Some(id.as_str())
                {
                    self.window_preview.hide_at = None;
                    let changed = self.window_preview.hover_card.take().is_some()
                        || self.window_preview.hover_close.take().is_some();
                    if changed {
                        self.refresh_preview_snapshot();
                    }
                    return;
                }
                self.open_window_preview(id);
                if self.window_preview.app_id.is_none() && self.shell.snapshot.preview.open {
                    self.window_preview.hide_at = Some(now + Duration::from_millis(200));
                }
            }
            Some(ShellAction::PreviewCard(index)) | Some(ShellAction::PreviewClose(index)) => {
                if !self.shell.snapshot.preview.open {
                    return;
                }
                let index = *index;
                let close = matches!(action, Some(ShellAction::PreviewClose(_)));
                let changed = self.window_preview.hover_card != Some(index)
                    || self.window_preview.hover_close != close.then_some(index);
                self.window_preview.hover_card = Some(index);
                self.window_preview.hover_close = close.then_some(index);
                self.window_preview.hide_at = None;
                if changed {
                    self.refresh_preview_snapshot();
                }
            }
            _ => {
                if let Some(suppressed) = self.window_preview.suppressed_app.clone() {
                    let still_on_icon =
                        matches!(action, Some(ShellAction::ActivateApp(id)) if id == &suppressed);
                    if !still_on_icon {
                        self.window_preview.suppressed_app = None;
                    }
                }
                if self.shell.snapshot.preview.open {
                    let changed = self.window_preview.hover_card.take().is_some()
                        || self.window_preview.hover_close.take().is_some();
                    self.window_preview
                        .hide_at
                        .get_or_insert(now + Duration::from_millis(200));
                    if changed {
                        self.refresh_preview_snapshot();
                    }
                }
            }
        }
    }

    fn activate_preview_card(&mut self, index: usize) {
        let Some(window) = self.window_preview.windows.get(index).cloned() else {
            return;
        };
        self.close_window_preview();
        self.window_preview.suppressed_app = None;
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        if let Some(position) = self
            .minimized
            .iter()
            .position(|entry| entry.window == window)
        {
            let entry = self.minimized.remove(position);
            self.space
                .map_element(entry.window.clone(), entry.location, true);
            self.focus_window(Some(entry.window), serial, true);
        } else if self.space.elements().any(|candidate| candidate == &window) {
            self.focus_window(Some(window), serial, true);
        }
    }

    fn close_preview_card(&mut self, index: usize) {
        let Some(window) = self.window_preview.windows.get(index).cloned() else {
            return;
        };
        self.close_window_preview();
        if let Some(toplevel) = window.toplevel() {
            toplevel.send_close();
        }
    }

    /// Follow the pointer while a taskbar app button is held.
    pub(crate) fn drag_taskbar_app(&mut self, x: f64, y: f64) {
        let Some(drag) = self.taskbar_drag.as_mut() else {
            return;
        };
        let started = drag.motion(x);
        if !drag.active {
            return;
        }
        let over = match self.shell.hit_test(x, y) {
            Some(jiuxiao_ui::ShellAction::ActivateApp(id)) if self.shell.on_taskbar(y) => Some(id),
            _ => None,
        };
        let target = drag.enter(over);
        let id = drag.id.clone();
        let grab = drag.grab;
        if started {
            // Drops the window preview and any open menu.
            self.shell.close_overlays();
            self.shell.snapshot.hovered_app = Some(id.clone());
            self.shell.invalidate();
        }
        if let Some(target) = target {
            self.shell.drag_app(&id, &target);
        }
        self.shell.snapshot.dragged_app = Some((id, (x - grab) as f32));
        self.shell.invalidate();
        self.cursor_icon = ::winit::window::CursorIcon::Grabbing;
    }

    /// The left button came up: a press that never moved is an ordinary click.
    pub(crate) fn finish_taskbar_drag(&mut self) {
        let Some(drag) = self.taskbar_drag.take() else {
            return;
        };
        if drag.active {
            self.shell.finish_app_drag();
        } else {
            self.handle_shell_action(jiuxiao_ui::ShellAction::ActivateApp(drag.id));
        }
    }

    /// Lock or suspend once the configured idle time has passed.
    pub fn check_idle(&mut self) -> bool {
        // The wall clock keeps running during suspend, so a gap means resume.
        let now = std::time::SystemTime::now();
        let gap = now.duration_since(self.last_tick).unwrap_or_default();
        self.last_tick = now;
        let mut changed = false;
        if gap.as_secs() >= 5 {
            self.resumed_at = Some(Instant::now());
            self.last_input = Instant::now();
            changed = std::mem::take(&mut self.screen_off);
        }
        let idle = self.last_input.elapsed().as_secs() / 60;
        let session = self.shell.config.session.clone();
        let due = |minutes: u32| minutes > 0 && idle >= u64::from(minutes);
        if due(session.screen_off_minutes) && !self.screen_off {
            self.screen_off = true;
            changed = true;
        }
        if due(session.lock_minutes) && self.lock.is_none() {
            self.lock_session();
            changed = true;
        }
        if due(session.sleep_minutes) && !self.idle_slept {
            self.idle_slept = true;
            self.lock_session();
            self.run_session_command("systemctl", &["suspend"]);
            changed = true;
        }
        changed
    }

    pub fn lock_session(&mut self) {
        if self.lock.is_some() {
            return;
        }
        self.shell.close_overlays();
        self.close_task_view();
        // Drop any grab so no client keeps receiving input.
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.unset_grab(self, serial, 0);
        }
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.unset_grab(self);
            keyboard.set_focus(self, None, serial);
        }
        self.lock = Some(crate::lock::LockScreen::new());
    }

    /// A power request made from the lock screen; the session stays locked.
    pub fn lock_power(&mut self, choice: crate::lock::PowerChoice) {
        use crate::lock::PowerChoice;
        let verb = match choice {
            PowerChoice::Sleep => "suspend",
            PowerChoice::Reboot => "reboot",
            PowerChoice::PowerOff => "poweroff",
        };
        self.run_session_command("systemctl", &[verb]);
    }

    /// Apply the configured action for a press of the power button.
    pub fn power_button_pressed(&mut self) {
        use jiuxiao_core::config::PowerButtonAction as Power;
        // The press that woke the machine must not put it back to sleep.
        if self.resumed_at.is_some_and(|at| at.elapsed().as_secs() < 3) {
            return;
        }
        match self.shell.config.session.power_button {
            Power::PowerOff => self.handle_shell_action(jiuxiao_ui::ShellAction::PowerOff),
            Power::Sleep => self.handle_shell_action(jiuxiao_ui::ShellAction::Sleep),
            Power::Lock => self.lock_session(),
            Power::ScreenOff => self.screen_off = true,
            Power::Menu if self.lock.is_some() => {
                if let Some(lock) = self.lock.as_mut() {
                    lock.toggle_power_menu();
                }
            }
            Power::Menu => {
                self.close_task_view();
                self.shell.toggle_power_menu();
            }
            Power::Nothing => {}
        }
    }

    /// Stop logind from powering off on the key, so the setting decides.
    /// The inhibitor lives only as long as the pipe to this process does.
    pub fn inhibit_logind_power_key(&mut self) {
        match Command::new("systemd-inhibit")
            .args(["--what=handle-power-key", "--who=JiuXiao", "--why=power button setting", "--mode=block", "cat"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => self.children.push(child),
            Err(error) => warn!(%error, "logind keeps handling the power button"),
        }
    }

    /// Re-fit layers and windows after the screen resolution changed.
    pub fn output_resized(&mut self) {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State as Xdg;
        let Some(output) = self.output.clone() else {
            return;
        };
        layer_map_for_output(&output).arrange();
        self.space.refresh();
        self.shell.invalidate();
        let (Some(screen), Some(area)) = (self.output_geometry(), self.usable_geometry()) else {
            return;
        };
        for window in self.space.elements().cloned().collect::<Vec<_>>() {
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let states = toplevel.current_state().states;
            let titlebar = self.system_decoration_height(&window);
            let (location, size) = if states.contains(Xdg::Fullscreen) {
                (screen.loc, Some(screen.size))
            } else if states.contains(Xdg::Maximized) {
                (
                    Point::from((area.loc.x, area.loc.y + titlebar)),
                    Some(Size::from((area.size.w, (area.size.h - titlebar).max(1)))),
                )
            } else {
                // Pull windows that ended up off screen back into view.
                let Some(mut location) = self.space.element_location(&window) else {
                    continue;
                };
                let size = window.geometry().size;
                let max_x = (area.loc.x + area.size.w - size.w).max(area.loc.x);
                let max_y = (area.loc.y + area.size.h - size.h).max(area.loc.y + titlebar);
                location.x = location.x.clamp(area.loc.x, max_x);
                location.y = location.y.clamp(area.loc.y + titlebar, max_y);
                (location, None)
            };
            if let Some(size) = size {
                toplevel.with_pending_state(|state| state.size = Some(size));
                toplevel.send_pending_configure();
            }
            self.space.map_element(window, location, false);
        }
    }

    pub fn handle_shell_action(&mut self, action: jiuxiao_ui::ShellAction) {
        use jiuxiao_ui::{Flyout, ShellAction};
        // Any other shell control leaves Task View first.
        if !matches!(action, ShellAction::OpenTaskView | ShellAction::Consume) {
            self.close_task_view();
        }
        match action {
            ShellAction::OpenLauncher => {
                if self.shell.snapshot.launcher.open {
                    self.shell.close_overlays();
                } else {
                    self.shell.open_launcher();
                }
            }
            ShellAction::OpenLauncherRing
            | ShellAction::OpenPowerMenu
            | ShellAction::OpenTrayProfile => self.shell.toggle_power_menu(),
            // Search lives in the launcher.
            ShellAction::FocusSearch => self.shell.open_launcher(),
            ShellAction::OpenTaskView => self.toggle_task_view(),
            ShellAction::ActivateApp(id) => {
                self.preview_click_suppressed(&id);
                // Switching windows must not dismiss the on-screen keyboard.
                if self.shell.snapshot.flyout != Some(Flyout::Keyboard) {
                    self.shell.close_overlays();
                }
                self.activate_app(&id);
            }
            ShellAction::PreviewCard(index) => self.activate_preview_card(index),
            ShellAction::PreviewClose(index) => self.close_preview_card(index),
            ShellAction::LaunchApp(id) => {
                self.shell.close_overlays();
                self.launch_app(&id);
            }
            ShellAction::OpenQuickSettings | ShellAction::OpenTrayStatus => {
                self.shell.toggle_quick_settings()
            }
            ShellAction::OpenTrayChevron => {
                self.shell.refresh_background_apps();
                self.shell.toggle_flyout(Flyout::BackgroundApps)
            }
            ShellAction::OpenTrayIme => self.toggle_input_language(),
            ShellAction::OpenImeSettings => {
                self.shell.close_overlays();
                if !self.launch_tool_with_args(
                    &["org.jiuxiao.settings.desktop"],
                    "jiuxiao-settings",
                    &["--page", "keyboard"],
                ) {
                    self.launch_tool(&[], "fcitx5-configtool");
                }
            }
            ShellAction::OpenSettingsPage(page) => {
                self.shell.close_overlays();
                self.launch_tool_with_args(&["org.jiuxiao.settings.desktop"], "jiuxiao-settings", &["--page", page]);
            }
            ShellAction::OpenTrayKeyboard => self.shell.toggle_flyout(Flyout::Keyboard),
            ShellAction::OpenTrayClock => self.shell.toggle_flyout(Flyout::Calendar(0)),
            ShellAction::OpenNewWindow(id) => {
                self.shell.close_overlays();
                self.launch_app(&id);
            }
            ShellAction::PinApp(id) => {
                self.shell.close_overlays();
                self.shell.pin_app(&id);
            }
            ShellAction::UnpinApp(id) => {
                self.shell.close_overlays();
                self.shell.unpin_app(&id);
            }
            ShellAction::MovePin(id, delta) => {
                self.shell.close_overlays();
                self.shell.move_pin(&id, delta);
            }
            ShellAction::MinimizeApp(id) => {
                self.shell.close_overlays();
                self.minimize_app(&id);
            }
            ShellAction::CloseApp(id) => {
                self.shell.close_overlays();
                self.close_app(&id);
            }
            ShellAction::ShowDesktop => {
                self.shell.close_overlays();
                self.show_desktop();
            }
            ShellAction::ToggleAutoHide => {
                self.shell.close_overlays();
                self.shell.toggle_auto_hide();
            }
            ShellAction::ToggleSearchBox => {
                self.shell.close_overlays();
                self.shell.toggle_search_box();
            }
            ShellAction::SelectInputLayout(layout) => {
                self.shell.close_overlays();
                self.select_input_layout(layout);
            }
            ShellAction::CalendarMonth(delta) => {
                if let Some(Flyout::Calendar(offset)) = self.shell.snapshot.flyout {
                    let offset = if delta == 0 { 0 } else { offset + delta };
                    self.shell.snapshot.flyout = Some(Flyout::Calendar(offset));
                    self.shell.invalidate();
                }
            }
            ShellAction::ToggleCalendar => {
                self.shell.snapshot.calendar_expanded ^= true;
                // Collapsing forgets the browsed month.
                if let Some(Flyout::Calendar(_)) = self.shell.snapshot.flyout {
                    self.shell.snapshot.flyout = Some(Flyout::Calendar(0));
                }
                self.shell.invalidate();
            }
            ShellAction::OskKey(code) => self.osk_key(code),
            ShellAction::OskShift => {
                self.shell.snapshot.osk_shift ^= true;
                self.shell.invalidate();
            }
            ShellAction::OskCtrl => {
                self.shell.snapshot.osk_ctrl ^= true;
                self.shell.invalidate();
            }
            ShellAction::OskAlt => {
                self.shell.snapshot.osk_alt ^= true;
                self.shell.invalidate();
            }
            ShellAction::PowerOff => {
                self.shell.close_overlays();
                self.run_session_command("systemctl", &["poweroff"]);
            }
            ShellAction::Reboot => {
                self.shell.close_overlays();
                self.run_session_command("systemctl", &["reboot"]);
            }
            ShellAction::Sleep => {
                self.shell.close_overlays();
                self.lock_session();
                self.run_session_command("systemctl", &["suspend"]);
            }
            ShellAction::LockScreen => {
                self.shell.close_overlays();
                self.lock_session();
            }
            ShellAction::OpenTaskManager => {
                self.shell.close_overlays();
                if !self.launch_tool(
                    &["org.jiuxiao.system-monitor.desktop"],
                    "gnome-system-monitor",
                ) {
                    self.launch_terminal_tool("top");
                }
            }
            ShellAction::OpenSettings | ShellAction::OpenProfile => {
                self.shell.close_overlays();
                if !self.launch_tool(&["org.jiuxiao.settings.desktop"], "gnome-control-center") {
                    // A settings app is not part of this image yet; Control
                    // Center is the working appearance/settings surface.
                    self.shell.toggle_quick_settings();
                }
            }
            ShellAction::CloseOverlay => {
                self.close_window_preview();
                self.shell.close_overlays();
            }
            ShellAction::ToggleDarkMode => self.shell.toggle_dark_mode(),
            ShellAction::ToggleDoNotDisturb => self.shell.toggle_dnd(),
            ShellAction::Screenshot => {
                self.shell.close_overlays();
                self.shell.screenshot_unavailable();
            }
            ShellAction::OpenNotice(id) => self.shell.open_notice(id),
            ShellAction::DismissNotice(id) => self.shell.dismiss_notice(id),
            ShellAction::ClearNotices => self.shell.clear_notices(),
            ShellAction::ToggleTaskbarPosition => self.shell.toggle_taskbar_position(),
            ShellAction::ToggleTaskbarOverflow => self.shell.toggle_taskbar_overflow(),
            ShellAction::TaskbarOverflowPage(delta) => {
                self.shell.taskbar_overflow_page_delta(delta)
            }
            ShellAction::ClearSearch => self.shell.launcher_clear(),
            ShellAction::LauncherPage(delta) => self.shell.launcher_page_delta(delta),
            ShellAction::ControlPage(page) => {
                self.shell.snapshot.cc_page = page;
                self.shell.invalidate();
            }
            ShellAction::SetVolume(value) => {
                self.shell.snapshot.control.volume = value;
                self.shell.snapshot.control.muted = false;
                self.run_session_command("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
                self.run_session_command("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{value}%")]);
                self.shell.invalidate();
            }
            ShellAction::SetBrightness(value) => {
                self.shell.snapshot.control.brightness = value;
                self.run_session_command("brightnessctl", &["--class=backlight", "set", &format!("{value}%")]);
                self.shell.invalidate();
            }
            ShellAction::ToggleMute => self.run_session_command("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            ShellAction::ToggleWlan => {
                let next = if self.shell.snapshot.control.wlan { "off" } else { "on" };
                self.run_session_command("nmcli", &["radio", "wifi", next]);
            }
            ShellAction::ToggleBluetooth => {
                let next = if self.shell.snapshot.control.bluetooth { "block" } else { "unblock" };
                self.run_session_command("rfkill", &[next, "bluetooth"]);
            }
            ShellAction::ToggleAirplane => {
                let next = if self.shell.snapshot.control.airplane { "unblock" } else { "block" };
                self.run_session_command("rfkill", &[next, "all"]);
            }
            ShellAction::OpenFolder(id) => self.shell.open_folder(&id),
            ShellAction::RenameFolder(id) => self.shell.start_rename(&id),
            ShellAction::DeleteFolder(id) => self.shell.delete_folder(&id),
            ShellAction::LauncherDone => self.shell.launcher_done(),
            ShellAction::Consume => {}
        }
    }

    pub fn update_shell_hover(&mut self, x: f64, y: f64) {
        self.shell.update_reveal(y);
        // While dragging, the dragged button keeps the highlight.
        if self.taskbar_drag.as_ref().is_some_and(|drag| drag.active) {
            return;
        }
        let action = if self.fullscreen.is_some() || self.shell_pointer_capture {
            None
        } else {
            self.shell.hit_test(x, y)
        };
        // No taskbar flyout over Task View.
        if !self.task_view_open {
            self.handle_preview_hover(action.as_ref());
        }
        let tray_hover = match action {
            Some(jiuxiao_ui::ShellAction::OpenTrayStatus) => jiuxiao_ui::TrayHover::Status,
            Some(jiuxiao_ui::ShellAction::OpenTrayChevron) => jiuxiao_ui::TrayHover::Chevron,
            Some(jiuxiao_ui::ShellAction::OpenTrayIme) => jiuxiao_ui::TrayHover::Ime,
            Some(jiuxiao_ui::ShellAction::OpenTrayKeyboard) => jiuxiao_ui::TrayHover::Keyboard,
            Some(jiuxiao_ui::ShellAction::OpenTrayClock) => jiuxiao_ui::TrayHover::Clock,
            Some(jiuxiao_ui::ShellAction::OpenTrayProfile) => jiuxiao_ui::TrayHover::Avatar,
            _ => jiuxiao_ui::TrayHover::None,
        };
        if (self.shell.snapshot.flyout.is_some() || self.shell.snapshot.quick.open) && self.shell.snapshot.flyout_hover != action {
            self.shell.snapshot.flyout_hover = action.clone();
            self.shell.invalidate();
        }
        // Launcher hover is its own state: hovering a taskbar icon must not
        // light up the same app in the launchpad, and vice versa.
        let launcher_hover = match action.as_ref() {
            Some(jiuxiao_ui::ShellAction::LaunchApp(id))
            | Some(jiuxiao_ui::ShellAction::OpenFolder(id)) => Some(id.clone()),
            _ => None,
        };
        if self.shell.snapshot.launcher.hovered != launcher_hover {
            self.shell.snapshot.launcher.hovered = launcher_hover;
            self.shell.invalidate();
        }
        let power_hover = match action.as_ref() {
            Some(jiuxiao_ui::ShellAction::OpenSettings) => jiuxiao_ui::PowerHover::Settings,
            Some(jiuxiao_ui::ShellAction::PowerOff) => jiuxiao_ui::PowerHover::PowerOff,
            Some(jiuxiao_ui::ShellAction::Reboot) => jiuxiao_ui::PowerHover::Reboot,
            Some(jiuxiao_ui::ShellAction::Sleep) => jiuxiao_ui::PowerHover::Sleep,
            Some(jiuxiao_ui::ShellAction::LockScreen) => jiuxiao_ui::PowerHover::LockScreen,
            Some(jiuxiao_ui::ShellAction::OpenTaskManager) => jiuxiao_ui::PowerHover::TaskManager,
            Some(jiuxiao_ui::ShellAction::OpenProfile) => jiuxiao_ui::PowerHover::Profile,
            _ => jiuxiao_ui::PowerHover::None,
        };
        let (
            hovered_app,
            hover_launcher,
            hover_ring,
            hover_search,
            hover_task_view,
            hover_overflow,
        ) = match action {
            Some(jiuxiao_ui::ShellAction::FocusSearch) => (None, false, false, true, false, false),
            Some(jiuxiao_ui::ShellAction::OpenTaskView) => (None, false, false, false, true, false),
            Some(jiuxiao_ui::ShellAction::ActivateApp(id)) => {
                (Some(id), false, false, false, false, false)
            }
            Some(jiuxiao_ui::ShellAction::OpenLauncher) => (None, true, false, false, false, false),
            Some(jiuxiao_ui::ShellAction::OpenLauncherRing)
            | Some(jiuxiao_ui::ShellAction::OpenPowerMenu) => {
                (None, false, true, false, false, false)
            }
            Some(jiuxiao_ui::ShellAction::ToggleTaskbarOverflow) => {
                (None, false, false, false, false, true)
            }
            _ => (None, false, false, false, false, false),
        };
        let changed = self.shell.snapshot.hovered_app != hovered_app
            || self.shell.snapshot.hover_launcher != hover_launcher
            || self.shell.snapshot.hover_launcher_ring != hover_ring
            || self.shell.snapshot.hover_search != hover_search
            || self.shell.snapshot.hover_task_view != hover_task_view
            || self.shell.snapshot.hover_tray != tray_hover
            || self.shell.snapshot.hover_power != power_hover
            || self.shell.snapshot.hover_overflow != hover_overflow;
        if changed {
            self.shell.snapshot.hovered_app = hovered_app;
            self.shell.snapshot.hover_launcher = hover_launcher;
            self.shell.snapshot.hover_launcher_ring = hover_ring;
            self.shell.snapshot.hover_search = hover_search;
            self.shell.snapshot.hover_task_view = hover_task_view;
            self.shell.snapshot.hover_tray = tray_hover;
            self.shell.snapshot.hover_power = power_hover;
            self.shell.snapshot.hover_overflow = hover_overflow;
            self.shell.invalidate();
        }
    }

    pub fn reap_children(&mut self) {
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(Some(status)) => {
                info!(status = %status, "application process exited");
                false
            }
            Ok(None) => true,
            Err(error) => {
                warn!(%error, "could not poll application process");
                false
            }
        });
    }
}

/// Outer rectangle given to a new window before its first buffer.
pub(crate) fn initial_window_frame(
    area: Rectangle<i32, Logical>,
    cascade: i32,
) -> Rectangle<i32, Logical> {
    let width = area.size.w.min(960).max(320);
    let height = area.size.h.min(640).max(240);
    let offset = (cascade % 6) * 24;
    let free_w = (area.size.w - width).max(0);
    let free_h = (area.size.h - height).max(0);
    let x = area.loc.x + (free_w / 2 + offset).min(free_w);
    let y = area.loc.y + (free_h / 2 + offset).min(free_h);
    Rectangle::new(Point::from((x, y)), Size::from((width, height)))
}

/// Top-left corner that puts a window in the middle of the work area. One that
/// is larger than the area starts at its top-left edge.
fn centered_position(
    area: Rectangle<i32, Logical>,
    (width, height): (i32, i32),
) -> Point<i32, Logical> {
    Point::from((
        area.loc.x + (area.size.w - width).max(0) / 2,
        area.loc.y + (area.size.h - height).max(0) / 2,
    ))
}

/// `preferred` if no window has its corner there, otherwise the next free step
/// down and to the right, wrapping to the top-left when it leaves the area.
fn free_position(
    area: Rectangle<i32, Logical>,
    (width, height): (i32, i32),
    preferred: Point<i32, Logical>,
    step: i32,
    occupied: &[Point<i32, Logical>],
) -> Point<i32, Logical> {
    let max_x = area.loc.x + (area.size.w - width).max(0);
    let max_y = area.loc.y + (area.size.h - height).max(0);
    let mut at = preferred;
    for _ in 0..32 {
        if !occupied.contains(&at) {
            return at;
        }
        at.x = if at.x + step > max_x { area.loc.x } else { at.x + step };
        at.y = if at.y + step > max_y { area.loc.y } else { at.y + step };
    }
    preferred
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((0, 0)), Size::from((1920, 1040)))
    }

    #[test]
    fn a_new_window_opens_in_the_middle() {
        assert_eq!(centered_position(area(), (960, 640)), Point::from((480, 200)));
    }

    #[test]
    fn a_second_window_steps_down_and_right() {
        let taken = [Point::from((480, 200))];
        let at = free_position(area(), (960, 640), taken[0], 40, &taken);
        assert_eq!(at, Point::from((520, 240)));
    }

    #[test]
    fn an_oversized_window_starts_at_the_corner() {
        assert_eq!(centered_position(area(), (2500, 1200)), Point::from((0, 0)));
    }
}

pub fn window_app_id(window: &Window) -> Option<String> {
    let toplevel = window.toplevel()?;
    smithay::wayland::compositor::with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .and_then(|data| data.app_id.clone())
    })
}
