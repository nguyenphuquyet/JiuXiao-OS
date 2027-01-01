//! Smithay protocol handlers for JiuXiao OS.

use smithay::reexports::wayland_server::protocol::wl_data_device_manager::DndAction;
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        renderer::utils::on_commit_buffer_handler,
    },
    delegate_compositor, delegate_data_device, delegate_dmabuf, delegate_fractional_scale,
    delegate_layer_shell, delegate_output, delegate_seat, delegate_shm, delegate_viewporter,
    delegate_xdg_decoration, delegate_xdg_shell,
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
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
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
                default_action_chooser, set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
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
    state::{JiuXiaoState, ClientState},
};

// ---------------------------------------------------------------------------
// Compositor, buffers, shared memory
// ---------------------------------------------------------------------------

impl CompositorHandler for JiuXiaoState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a smithay::reexports::wayland_server::Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("every client has JiuXiao ClientState")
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
                self.center_pending_window(&window);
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

impl BufferHandler for JiuXiaoState {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl DmabufHandler for JiuXiaoState {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, _dmabuf: Dmabuf, notifier: ImportNotifier) {
        // GlesRenderer imports dmabufs lazily when the client surface commits;
        // accept the buffer now so EGL clients can keep submitting frames.
        let _ = notifier.successful::<JiuXiaoState>();
    }
}

impl ShmHandler for JiuXiaoState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

delegate_compositor!(JiuXiaoState);
delegate_dmabuf!(JiuXiaoState);
delegate_shm!(JiuXiaoState);

// ---------------------------------------------------------------------------
// Seat and selection
// ---------------------------------------------------------------------------

impl SeatHandler for JiuXiaoState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<JiuXiaoState> {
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

delegate_seat!(JiuXiaoState);

impl SelectionHandler for JiuXiaoState {
    type SelectionUserData = ();
}

impl DataDeviceHandler for JiuXiaoState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }

    fn action_choice(&mut self, available: DndAction, preferred: DndAction) -> DndAction {
        let action = default_action_chooser(available, preferred);
        self.drag_reply.action = Some(action);
        action
    }
}

impl ClientDndGrabHandler for JiuXiaoState {
    fn started(&mut self, source: Option<smithay::reexports::wayland_server::protocol::wl_data_source::WlDataSource>, icon: Option<WlSurface>, _seat: Seat<Self>) {
        self.dnd_icon = icon;
        self.drag_focus = None;
        self.drag_reply = Default::default();
        let mimes = source.as_ref().map(|source| {
            smithay::wayland::selection::data_device::with_source_metadata(source, |meta| {
                meta.mime_types.clone()
            })
            .unwrap_or_default()
        });
        let offers = |mime: &str| mimes.as_ref().is_some_and(|m| m.iter().any(|m| m == mime));
        let files = match &source {
            Some(source) if offers("text/uri-list") => crate::dnd::read_files(source),
            _ => Default::default(),
        };
        self.client_drag = Some(crate::dnd::ClientDrag {
            has_source: source.is_some(),
            own: offers(crate::dnd::OWN_DRAG),
            files,
        });
    }

    fn dropped(&mut self, target: Option<WlSurface>, _validated: bool, seat: Seat<Self>) {
        self.dnd_icon = None;
        let files = self.drag_files();
        let pos = self.pointer_pos;
        // Trash and taskbar buttons work for any app that names local files.
        let on_shell = target.is_none() && !files.is_empty() && self.drop_on_shell(pos, &files);
        self.client_drag = None;
        if target.is_some() || on_shell {
            return;
        }
        if self.lock.is_some()
            || self.fullscreen.is_some()
            || self.task_view_open
            || self.shell.covers(pos.x, pos.y)
            || self.over_window(pos)
        {
            return;
        }
        // The File Manager publishes its outgoing drag paths next to the
        // Wayland socket; a cancel on leaving its window makes the data source
        // unusable, so this is how a drop onto the compositor desktop is read.
        let paths = crate::desktop::take_client_drag();
        if paths.is_empty() {
            return;
        }
        if self.desktop.over_trash(pos.x as f32, pos.y as f32) {
            crate::dnd::trash(&paths);
            self.desktop.refresh();
            self.shell.invalidate();
            return;
        }
        let dir = self.desktop.drop_target(pos.x as f32, pos.y as f32).0;
        let copy = seat.get_keyboard().is_some_and(|keyboard| keyboard.modifier_state().ctrl);
        let (sender, receiver) = std::sync::mpsc::channel();
        self.desktop_drops.push(receiver);
        std::thread::spawn(move || {
            crate::desktop::copy_into_dir(&dir, &paths, !copy);
            let _ = sender.send(());
        });
    }
}
impl ServerDndGrabHandler for JiuXiaoState {
    fn accept(&mut self, mime_type: Option<String>, _seat: Seat<Self>) {
        self.drag_reply.accepted = Some(mime_type.is_some());
    }

    fn send(&mut self, mime_type: String, fd: std::os::fd::OwnedFd, _seat: Seat<Self>) {
        if mime_type != "text/uri-list" {
            return;
        }
        let Some(paths) = self.desktop_drag_paths.clone() else {
            return;
        };
        let payload = crate::desktop::uri_list(&paths);
        std::thread::spawn(move || {
            use std::io::Write;
            let mut file = std::fs::File::from(fd);
            let _ = file.write_all(payload.as_bytes());
        });
    }

    fn cancelled(&mut self, _seat: Seat<Self>) {
        self.desktop_drag_paths = None;
    }

    fn finished(&mut self, _seat: Seat<Self>) {
        self.desktop_drag_paths = None;
    }
}
delegate_data_device!(JiuXiaoState);

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

impl OutputHandler for JiuXiaoState {}
delegate_output!(JiuXiaoState);

// ---------------------------------------------------------------------------
// xdg-shell and decorations
// ---------------------------------------------------------------------------

impl XdgShellHandler for JiuXiaoState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface.clone());
        surface.with_pending_state(|state| {
            // Default to server-side decorations; clients that bind
            // xdg-decoration and request ClientSide keep their own chrome.
            // JiuXiao's own apps never bind the protocol and are detected by
            // their `org.jiuxiao.` app id. The actual titlebar is rendered in
            // `decorations.rs`.
            state.decoration_mode = Some(DecorationMode::ServerSide);
            state.capabilities = [
                xdg_toplevel::WmCapabilities::WindowMenu,
                xdg_toplevel::WmCapabilities::Maximize,
                xdg_toplevel::WmCapabilities::Fullscreen,
                xdg_toplevel::WmCapabilities::Minimize,
            ]
            .into();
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
        self.track_pending_center(&window);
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
            .grab_popup::<JiuXiaoState>(root, kind, &seat, serial)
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

    fn popup_destroyed(&mut self, _surface: PopupSurface) {
        // Smithay only drops destroyed popups from the popup manager when
        // `cleanup` is called. Without it, an explicit grab keeps reporting
        // that it is still active and the keyboard focus stays on the dead
        // popup surface, so subsequent clicks and key presses are swallowed.
        // Pruning here lets the popup grabs observe that they have ended and
        // restore focus to the root toplevel on the next input event.
        self.popups.cleanup();
    }

    fn app_id_changed(&mut self, _surface: ToplevelSurface) {
        self.sync_shell_windows();
    }

    fn title_changed(&mut self, _surface: ToplevelSurface) {
        // Titles are not rendered in this milestone's taskbar, which uses
        // desktop-entry names and application IDs.
    }
}

delegate_xdg_shell!(JiuXiaoState);

impl XdgDecorationHandler for JiuXiaoState {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        let surface = toplevel.wl_surface().clone();
        self.ssd_surfaces.insert(surface.clone());
        self.csd_surfaces.remove(&surface);
        reply_decoration(&toplevel, DecorationMode::ServerSide);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: DecorationMode) {
        let surface = toplevel.wl_surface().clone();
        if mode == DecorationMode::ClientSide {
            // Respect applications that draw their own chrome (Chrome,
            // Electron, GTK4/Libadwaita, ...). Keep their buffer untouched.
            self.csd_surfaces.insert(surface.clone());
            self.ssd_surfaces.remove(&surface);
            reply_decoration(&toplevel, DecorationMode::ClientSide);
        } else {
            self.ssd_surfaces.insert(surface.clone());
            self.csd_surfaces.remove(&surface);
            reply_decoration(&toplevel, DecorationMode::ServerSide);
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        // No preference: fall back to JiuXiao's compositor-drawn chrome.
        let surface = toplevel.wl_surface().clone();
        self.ssd_surfaces.insert(surface.clone());
        self.csd_surfaces.remove(&surface);
        reply_decoration(&toplevel, DecorationMode::ServerSide);
    }
}

delegate_xdg_decoration!(JiuXiaoState);

fn reply_decoration(toplevel: &ToplevelSurface, mode: DecorationMode) {
    toplevel.with_pending_state(|state| {
        state.decoration_mode = Some(mode);
    });
    if toplevel.is_initial_configure_sent() {
        toplevel.send_pending_configure();
    }
}

// ---------------------------------------------------------------------------
// wlr-layer-shell, fractional scale, viewporter
// ---------------------------------------------------------------------------

impl WlrLayerShellHandler for JiuXiaoState {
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

delegate_layer_shell!(JiuXiaoState);

impl FractionalScaleHandler for JiuXiaoState {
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

delegate_fractional_scale!(JiuXiaoState);
delegate_viewporter!(JiuXiaoState);

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn check_grab(
    seat: &Seat<JiuXiaoState>,
    surface: &WlSurface,
    serial: Serial,
) -> Option<PointerGrabStartData<JiuXiaoState>> {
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

fn unconstrain_popup(state: &mut JiuXiaoState, popup: &PopupSurface) {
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
