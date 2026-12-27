//! Smithay protocol handlers for Harmony Desktop.

use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_compositor, delegate_data_device, delegate_fractional_scale, delegate_layer_shell,
    delegate_output, delegate_seat, delegate_shm, delegate_viewporter, delegate_xdg_decoration,
    delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output,
        PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, Window,
        WindowSurfaceType, LayerSurface,
    },
    input::{
        pointer::{Focus, GrabStartData as PointerGrabStartData},
        Seat, SeatHandler, SeatState,
    },
    output::Output,
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            protocol::{
                wl_buffer,
                wl_output,
                wl_seat,
                wl_surface::WlSurface,
            },
            Resource,
        },
    },
    utils::{Point, Rectangle, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, with_states, CompositorClientState, CompositorHandler,
            CompositorState,
        },
        fractional_scale::{
            with_fractional_scale, FractionalScaleHandler,
        },
        output::OutputHandler,
        selection::{
            data_device::{
                set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
                ServerDndGrabHandler,
            },
            SelectionHandler,
        },
        shell::{
            wlr_layer::{
                Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::{
                decoration::XdgDecorationHandler,
                PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            },
        },
        shm::{ShmHandler, ShmState},
    },
};
use tracing::warn;

use crate::{
    grabs::{MoveSurfaceGrab, ResizeEdge, ResizeSurfaceGrab},
    state::{HarmonyState, ClientState},
};

// ---------------------------------------------------------------------------
// Compositor, buffers, shared memory
// ---------------------------------------------------------------------------

impl CompositorHandler for HarmonyState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a smithay::reexports::wayland_server::Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("every client has Harmony ClientState")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);

        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.window_for_surface(&root) {
                window.on_commit();
                if !window
                    .toplevel()
                    .map(ToplevelSurface::is_initial_configure_sent)
                    .unwrap_or(true)
                {
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.send_configure();
                    }
                }
            }
        }

        // Track popup commits and send their initial configure.
        self.popups.commit(surface);
        if let Some(popup) = self.popups.find_popup(surface) {
            if let PopupKind::Xdg(popup) = popup {
                if !popup.is_initial_configure_sent() {
                    if let Err(error) = popup.send_configure() {
                        warn!(%error, "could not send initial popup configure");
                    }
                }
            }
        }

        // Layer-shell initial configure must be sent after arranging layers.
        let outputs = self.space.outputs().cloned().collect::<Vec<_>>();
        for output in outputs {
            let initial_configure_sent = with_states(surface, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .map(|data| data.lock().map(|data| data.initial_configure_sent))
                    .transpose()
                    .ok()
                    .flatten()
                    .unwrap_or(true)
            });
            let mut map = layer_map_for_output(&output);
            map.arrange();
            if !initial_configure_sent {
                if let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL) {
                    layer.layer_surface().send_configure();
                }
            }
        }

        crate::grabs::handle_commit(&mut self.space, surface);
    }
}

impl BufferHandler for HarmonyState {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for HarmonyState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

delegate_compositor!(HarmonyState);
delegate_shm!(HarmonyState);

// ---------------------------------------------------------------------------
// Seat and selection
// ---------------------------------------------------------------------------

impl SeatHandler for HarmonyState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<HarmonyState> {
        &mut self.seat_state
    }

    fn cursor_image(
        &mut self,
        _seat: &Seat<Self>,
        _image: smithay::input::pointer::CursorImageStatus,
    ) {
        // Cursor images from clients are not rendered in this milestone.
        // The winit backend paints the host pointer, while pointer events and
        // client-requested cursor shape changes are still processed.
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let display_handle = &self.display_handle;
        let client = focused.and_then(|surface| display_handle.get_client(surface.id()).ok());
        set_data_device_focus(display_handle, seat, client);
    }
}

delegate_seat!(HarmonyState);

impl SelectionHandler for HarmonyState {
    type SelectionUserData = ();
}

impl DataDeviceHandler for HarmonyState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for HarmonyState {}
impl ServerDndGrabHandler for HarmonyState {}
delegate_data_device!(HarmonyState);

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

impl OutputHandler for HarmonyState {}
delegate_output!(HarmonyState);

// ---------------------------------------------------------------------------
// xdg-shell and decorations
// ---------------------------------------------------------------------------

impl XdgShellHandler for HarmonyState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface.clone());
        surface.with_pending_state(|state| {
            // This milestone deliberately advertises client-side decorations.
            // Server-side chrome is only offered once it is actually rendered
            // and its hit regions are wired through the compositor.
            state.decoration_mode = Some(DecorationMode::ClientSide);
            state.bounds = self.usable_geometry().map(|area| area.size);
        });

        let area = self.usable_geometry().unwrap_or_else(|| {
            Rectangle::new(Point::from((0, 0)), smithay::utils::Size::from((1280, 720)))
        });
        let desired_width = area.size.w.min(960).max(320);
        let desired_height = area.size.h.min(640).max(240);
        let cascade = (self.next_cascade % 6) * 24;
        self.next_cascade = self.next_cascade.wrapping_add(1);
        let x = area.loc.x + (area.size.w - desired_width).max(0) / 2 + cascade;
        let y = area.loc.y + (area.size.h - desired_height).max(0) / 2 + cascade;
        let x = x.min(area.loc.x + (area.size.w - desired_width).max(0));
        let y = y.min(area.loc.y + (area.size.h - desired_height).max(0));

        self.space.map_element(window.clone(), (x, y), true);
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        self.focus_window(Some(window), serial, false);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        unconstrain_popup(self, &surface);
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            warn!(%error, "could not track xdg popup");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        unconstrain_popup(self, &surface);
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let Some(seat) = Seat::from_resource(&seat) else {
            return;
        };
        let wl_surface = surface.wl_surface();
        let Some(start_data) = check_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(pointer) = seat.get_pointer() else {
            return;
        };
        let Some(window) = self.window_for_surface(wl_surface) else {
            return;
        };

        let current = surface.current_state();
        if current
            .states
            .contains(xdg_toplevel::State::Maximized)
        {
            self.unmaximize_window(&window);
        } else if current
            .states
            .contains(xdg_toplevel::State::Fullscreen)
        {
            self.unfullscreen_window(&window);
        }
        let initial_window_location = self
            .space
            .element_location(&window)
            .unwrap_or_else(|| start_data.location.to_i32_round());
        let grab = MoveSurfaceGrab {
            start_data,
            window,
            initial_window_location,
        };
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        let Some(seat) = Seat::from_resource(&seat) else {
            return;
        };
        let wl_surface = surface.wl_surface();
        let Some(start_data) = check_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(pointer) = seat.get_pointer() else {
            return;
        };
        let Some(window) = self.window_for_surface(wl_surface) else {
            return;
        };

        let current = surface.current_state();
        if current
            .states
            .contains(xdg_toplevel::State::Maximized)
        {
            self.unmaximize_window(&window);
        } else if current
            .states
            .contains(xdg_toplevel::State::Fullscreen)
        {
            self.unfullscreen_window(&window);
        }
        let Some(initial_rect) = self.space.element_geometry(&window) else {
            return;
        };
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Resizing);
        });
        surface.send_pending_configure();
        let grab = ResizeSurfaceGrab::start(
            start_data,
            window,
            ResizeEdge::from(edges),
            initial_rect,
        );
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let Some(seat) = Seat::from_resource(&seat) else {
            return;
        };
        let kind = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        let Ok(mut grab) = self
            .popups
            .grab_popup::<HarmonyState>(root, kind, &seat, serial)
        else {
            return;
        };

        if let Some(keyboard) = seat.get_keyboard() {
            if keyboard.is_grabbed()
                && !(keyboard.has_grab(serial)
                    || keyboard.has_grab(grab.previous_serial().unwrap_or(serial)))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(pointer) = seat.get_pointer() {
            if pointer.is_grabbed()
                && !(pointer.has_grab(serial)
                    || pointer.has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial())))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.maximize_window(&window);
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.unmaximize_window(&window);
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<wl_output::WlOutput>,
    ) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.fullscreen_window(&window, output);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.unfullscreen_window(&window);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.minimize_window(&window);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self
            .window_for_surface_including_minimized(surface.wl_surface())
        {
            self.remove_window(&window);
        }
    }

    fn app_id_changed(&mut self, _surface: ToplevelSurface) {
        self.sync_shell_windows();
    }

    fn title_changed(&mut self, _surface: ToplevelSurface) {
        // Titles are not rendered in this milestone's taskbar, which uses
        // desktop-entry names and application IDs.
    }
}

delegate_xdg_shell!(HarmonyState);

impl XdgDecorationHandler for HarmonyState {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        reply_client_side(&toplevel);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        // SSD is not implemented. Never advertise it just because a client
        // requests it; respond with the mode the compositor can honor.
        reply_client_side(&toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        reply_client_side(&toplevel);
    }
}

delegate_xdg_decoration!(HarmonyState);

fn reply_client_side(toplevel: &ToplevelSurface) {
    toplevel.with_pending_state(|state| {
        state.decoration_mode = Some(DecorationMode::ClientSide);
    });
    if toplevel.is_initial_configure_sent() {
        toplevel.send_pending_configure();
    }
}

// ---------------------------------------------------------------------------
// wlr-layer-shell, fractional scale, viewporter
// ---------------------------------------------------------------------------

impl WlrLayerShellHandler for HarmonyState {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        wl_output: Option<wl_output::WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = wl_output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else {
            return;
        };
        let mut map = layer_map_for_output(&output);
        if let Err(error) = map.map_layer(&LayerSurface::new(surface, namespace)) {
            warn!(%error, "could not map layer-shell surface");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        let outputs = self.space.outputs().cloned().collect::<Vec<_>>();
        for output in outputs {
            let mut map = layer_map_for_output(&output);
            let layer = map
                .layers()
                .find(|layer| layer.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
                break;
            }
        }
    }
}

delegate_layer_shell!(HarmonyState);

impl FractionalScaleHandler for HarmonyState {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let Some(output) = &self.output else {
            return;
        };
        let scale = output.current_scale().fractional_scale();
        with_states(&surface, |states| {
            with_fractional_scale(states, |fractional_scale| {
                fractional_scale.set_preferred_scale(scale);
            });
        });
    }
}

delegate_fractional_scale!(HarmonyState);
delegate_viewporter!(HarmonyState);

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn check_grab(
    seat: &Seat<HarmonyState>,
    surface: &WlSurface,
    serial: Serial,
) -> Option<PointerGrabStartData<HarmonyState>> {
    let pointer = seat.get_pointer()?;
    if !pointer.has_grab(serial) {
        return None;
    }
    let start_data = pointer.grab_start_data()?;
    let (focus, _) = start_data.focus.as_ref()?;
    if !focus.id().same_client_as(&surface.id()) {
        return None;
    }
    Some(start_data)
}

fn unconstrain_popup(state: &mut HarmonyState, popup: &PopupSurface) {
    let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
        return;
    };
    let Some(window) = state.window_for_surface(&root) else {
        // Layer-shell popups are tracked, but their placement is not adjusted
        // in this milestone. The client positioner is honored by xdg-shell.
        return;
    };
    let Some(output) = state.space.outputs().next().cloned() else {
        return;
    };
    let Some(output_geo) = state.space.output_geometry(&output) else {
        return;
    };
    let Some(window_geo) = state.space.element_geometry(&window) else {
        return;
    };

    let mut target = output_geo;
    target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
    target.loc -= window_geo.loc;

    popup.with_pending_state(|popup_state| {
        popup_state.geometry = popup_state.positioner.get_unconstrained_geometry(target);
    });
}
