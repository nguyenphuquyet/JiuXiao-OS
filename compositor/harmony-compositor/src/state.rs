//! Global compositor state and window-management helpers.

use std::{
    ffi::OsString,
    process::Child,
    sync::Arc,
    time::Instant,
};

use smithay::{
    backend::renderer::damage::OutputDamageTracker,
    desktop::{
        layer_map_for_output, PopupManager, Space, Window, WindowSurfaceType,
    },
    input::{Seat, SeatState},
    output::Output,
    reexports::{
        calloop::{
            generic::Generic, EventLoop, Interest, LoopSignal, Mode, PostAction,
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
        fractional_scale::FractionalScaleManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{
            wlr_layer::{Layer, WlrLayerShellState},
            xdg::{decoration::XdgDecorationState, XdgToplevelSurfaceData, XdgShellState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
    },
};
use tracing::{info, warn};

use crate::{shell::ShellHost, CalloopData};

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

pub struct HarmonyState {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,

    pub space: Space<Window>,
    pub loop_signal: LoopSignal,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub layer_shell_state: WlrLayerShellState,
    pub fractional_scale_state: FractionalScaleManagerState,
    pub viewporter_state: ViewporterState,
    pub shm_state: ShmState,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    pub data_device_state: DataDeviceState,
    pub popups: PopupManager,

    pub seat: Seat<Self>,
    pub shell: ShellHost,
    pub output: Option<Output>,
    pub damage_tracker: Option<OutputDamageTracker>,

    /// The window that most recently received keyboard focus. Shell overlays
    /// do not clear it; they intercept keyboard input while open.
    pub focused: Option<Window>,
    pub fullscreen: Option<Window>,
    pub minimized: Vec<MinimizedWindow>,
    previous_geometry: Vec<(Window, Rectangle<i32, Logical>)>,
    pub(crate) next_cascade: i32,

    pub children: Vec<Child>,
    /// True between a pointer press on shell chrome and its release. Both
    /// events are withheld from clients.
    pub shell_pointer_capture: bool,
}

impl HarmonyState {
    pub fn new(event_loop: &mut EventLoop<CalloopData>, display: Display<Self>) -> Self {
        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let layer_shell_state = WlrLayerShellState::new::<Self>(&dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(&dh);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let popups = PopupManager::default();

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "harmony-seat");
        seat.add_keyboard(Default::default(), 200, 25)
            .expect("winit backend always has a keyboard");
        seat.add_pointer();

        let socket_name = Self::init_wayland_listener(display, event_loop);
        // Children spawned by the runtime inherit this value as well as the
        // explicit WAYLAND_DISPLAY set by ApplicationRuntime.
        std::env::set_var("WAYLAND_DISPLAY", &socket_name);
        // Discover entries for the Harmony session, not for the host desktop
        // that happens to be running the nested compositor.
        std::env::set_var("XDG_CURRENT_DESKTOP", "Harmony");
        let shell = ShellHost::new(socket_name.clone());

        Self {
            start_time: Instant::now(),
            socket_name,
            display_handle: dh,
            space: Space::default(),
            loop_signal: event_loop.get_signal(),
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            layer_shell_state,
            fractional_scale_state,
            viewporter_state,
            shm_state,
            output_manager_state,
            seat_state,
            data_device_state,
            popups,
            seat,
            shell,
            output: None,
            damage_tracker: None,
            focused: None,
            fullscreen: None,
            minimized: Vec::new(),
            previous_geometry: Vec::new(),
            next_cascade: 0,
            children: Vec::new(),
            shell_pointer_capture: false,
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
                    .surface_under(
                        relative - layer_loc.to_f64(),
                        WindowSurfaceType::ALL,
                    )
                    .map(|(surface, surface_loc)| {
                        (surface, surface_loc + layer_loc + output_geo.loc)
                    })
            });
        if let Some(focus) = upper_layer {
            return Some((focus.0, focus.1.to_f64()));
        }

        if let Some((window, location)) = self.space.element_under(pos) {
            if let Some((surface, surface_loc)) = window
                .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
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
                    .surface_under(
                        relative - layer_loc.to_f64(),
                        WindowSurfaceType::ALL,
                    )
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

    /// Area available to ordinary windows, excluding the Harmony taskbar.
    pub fn usable_geometry(&self) -> Option<Rectangle<i32, Logical>> {
        let geometry = self.output_geometry()?;
        let taskbar_height = self.shell.snapshot.taskbar_height.clamp(40, 96);
        let y_offset = match self.shell.snapshot.taskbar_position {
            harmony_core::config::TaskbarPosition::Top => taskbar_height,
            harmony_core::config::TaskbarPosition::Bottom => 0,
        };
        let height = (geometry.size.h - taskbar_height).max(1);
        Some(Rectangle::new(
            Point::from((geometry.loc.x, geometry.loc.y + y_offset)),
            Size::from((geometry.size.w.max(1), height)),
        ))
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
        let running = self
            .space
            .elements()
            .filter_map(|window| self.taskbar_id_for_window(window))
            .collect::<Vec<_>>();
        let active = self
            .focused
            .as_ref()
            .and_then(|window| self.taskbar_id_for_window(window));
        self.shell.sync_windows(&running, active.as_deref());
    }

    /// Focus a mapped window, updating xdg activation state and keyboard focus.
    pub fn focus_window(&mut self, window: Option<Window>, serial: Serial, raise: bool) {
        if let Some(window) = &window {
            if raise {
                self.space.raise_element(window, true);
            }
        }

        let windows = self.space.elements().cloned().collect::<Vec<_>>();
        for candidate in windows {
            let active = window.as_ref() == Some(&candidate);
            candidate.set_activated(active);
            if let Some(toplevel) = candidate.toplevel() {
                toplevel.send_pending_configure();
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
        if !toplevel
            .current_state()
            .capabilities
            .contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::WmCapabilities::Maximize)
        {
            return;
        }
        self.save_previous_geometry(window);
        toplevel.with_pending_state(|state| {
            state.states.set(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized,
            );
            state.size = Some(area.size);
        });
        self.space.map_element(window.clone(), area.loc, true);
        toplevel.send_pending_configure();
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
        toplevel.send_pending_configure();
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
        if !toplevel
            .current_state()
            .capabilities
            .contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::WmCapabilities::Fullscreen)
        {
            return;
        }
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
        toplevel.send_pending_configure();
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
        toplevel.send_pending_configure();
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

    pub fn activate_app(&mut self, id: &str) {
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        let visible = self
            .space
            .elements()
            .filter(|window| self.taskbar_id_for_window(window).as_deref() == Some(id))
            .cloned()
            .collect::<Vec<_>>();

        if let Some(topmost) = visible.last().cloned() {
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

    pub fn handle_shell_action(&mut self, action: harmony_ui::ShellAction) {
        use harmony_ui::ShellAction;
        match action {
            ShellAction::OpenLauncher => self.shell.open_launcher(),
            ShellAction::ActivateApp(id) => self.activate_app(&id),
            ShellAction::LaunchApp(id) => {
                self.shell.close_overlays();
                self.launch_app(&id);
            }
            ShellAction::OpenQuickSettings => self.shell.toggle_quick_settings(),
            ShellAction::CloseOverlay => self.shell.close_overlays(),
            ShellAction::ToggleDarkMode => self.shell.toggle_dark_mode(),
            ShellAction::ToggleDoNotDisturb => self.shell.toggle_dnd(),
            ShellAction::ToggleTaskbarPosition => self.shell.toggle_taskbar_position(),
            ShellAction::ClearSearch => self.shell.launcher_clear(),
            ShellAction::LauncherPage(delta) => self.shell.launcher_page_delta(delta),
            ShellAction::Consume => {}
        }
    }

    pub fn update_shell_hover(&mut self, x: f64, y: f64) {
        let action = if self.fullscreen.is_some() || self.shell_pointer_capture {
            None
        } else {
            self.shell.hit_test(x, y)
        };
        let (hovered_app, hover_search, hover_quick) = match action {
            Some(harmony_ui::ShellAction::ActivateApp(id)) => (Some(id), false, false),
            Some(harmony_ui::ShellAction::OpenLauncher) => (None, true, false),
            Some(harmony_ui::ShellAction::OpenQuickSettings) => (None, false, true),
            _ => (None, false, false),
        };
        let changed = self.shell.snapshot.hovered_app != hovered_app
            || self.shell.snapshot.hover_search != hover_search
            || self.shell.snapshot.hover_quick != hover_quick;
        if changed {
            self.shell.snapshot.hovered_app = hovered_app;
            self.shell.snapshot.hover_search = hover_search;
            self.shell.snapshot.hover_quick = hover_quick;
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
