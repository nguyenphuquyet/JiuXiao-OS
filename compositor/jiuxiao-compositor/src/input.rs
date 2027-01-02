//! Input routing: shell interactions first, then real client surfaces.

use crate::taskbar_drag::TaskbarDrag;
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    desktop::Window,
    input::{
        keyboard::{keysyms as xkb, FilterResult},
        pointer::{
            AxisFrame, ButtonEvent, Focus, GrabStartData as PointerGrabStartData, MotionEvent,
        },
    },
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    reexports::wayland_server::protocol::wl_data_device_manager::DndAction,
    utils::{Logical, Point, Rectangle, Serial, SERIAL_COUNTER},
    wayland::{
        compositor::with_states, selection::data_device::{start_dnd, SourceMetadata},
        shell::xdg::SurfaceCachedState,
    },
};
use std::time::{Duration, Instant};

use crate::{
    decorations::TitlebarButton,
    grabs::{ResizeEdge, ResizeSurfaceGrab},
    state::JiuXiaoState,
};
use winit::window::CursorIcon;

/// Resize zone, in logical px. As on Windows it lies mostly outside the window.
const RESIZE_OUTER: f64 = 8.0;
const RESIZE_INNER: f64 = 2.0;
/// How far from a corner an edge still resizes diagonally.
const RESIZE_CORNER: f64 = 16.0;
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
/// XKB key codes are evdev codes shifted by 8.
const XKB_OFFSET: u32 = 8;

/// Hit-test the resize frame around a window rectangle.
fn hit_resize_edges(rect: Rectangle<i32, Logical>, pos: Point<f64, Logical>) -> Option<ResizeEdge> {
    let left = rect.loc.x as f64;
    let top = rect.loc.y as f64;
    let right = left + rect.size.w as f64;
    let bottom = top + rect.size.h as f64;
    if pos.x < left - RESIZE_OUTER || pos.x >= right + RESIZE_OUTER
        || pos.y < top - RESIZE_OUTER || pos.y >= bottom + RESIZE_OUTER
    {
        return None;
    }

    let on_x = pos.x < left + RESIZE_INNER || pos.x >= right - RESIZE_INNER;
    let on_y = pos.y < top + RESIZE_INNER || pos.y >= bottom - RESIZE_INNER;
    if !on_x && !on_y {
        return None;
    }
    let mut edges = ResizeEdge::empty();
    let reach = if on_y { RESIZE_CORNER } else { RESIZE_INNER };
    if pos.x < left + reach {
        edges |= ResizeEdge::LEFT;
    } else if pos.x >= right - reach {
        edges |= ResizeEdge::RIGHT;
    }
    let reach = if on_x { RESIZE_CORNER } else { RESIZE_INNER };
    if pos.y < top + reach {
        edges |= ResizeEdge::TOP;
    } else if pos.y >= bottom - reach {
        edges |= ResizeEdge::BOTTOM;
    }
    (!edges.is_empty()).then_some(edges)
}

/// Drop the edges of an axis whose size is fixed (min == max, both non-zero).
fn resizable_edges(edges: ResizeEdge, min: (i32, i32), max: (i32, i32)) -> Option<ResizeEdge> {
    let mut edges = edges;
    if min.0 > 0 && min.0 == max.0 {
        edges.remove(ResizeEdge::LEFT | ResizeEdge::RIGHT);
    }
    if min.1 > 0 && min.1 == max.1 {
        edges.remove(ResizeEdge::TOP | ResizeEdge::BOTTOM);
    }
    (!edges.is_empty()).then_some(edges)
}

pub(crate) fn cursor_icon_for_edges(edges: ResizeEdge) -> CursorIcon {
    match edges {
        ResizeEdge::TOP_LEFT | ResizeEdge::BOTTOM_RIGHT => CursorIcon::NwseResize,
        ResizeEdge::TOP_RIGHT | ResizeEdge::BOTTOM_LEFT => CursorIcon::NeswResize,
        edges if edges.intersects(ResizeEdge::LEFT | ResizeEdge::RIGHT) => CursorIcon::EwResize,
        edges if edges.intersects(ResizeEdge::TOP | ResizeEdge::BOTTOM) => CursorIcon::NsResize,
        _ => CursorIcon::Default,
    }
}

impl JiuXiaoState {
    /// Topmost window whose resize frame is at `pos`. A window covering the
    /// point hides the frames of the windows below it.
    fn edge_resize_target(&self, pos: Point<f64, Logical>) -> Option<(Window, ResizeEdge)> {
        // A menu or popup lying over a frame takes the pointer.
        let over_popup = self
            .surface_under(pos)
            .is_some_and(|(surface, _)| self.popups.find_popup(&surface).is_some());
        if over_popup
            || self.popup_at(pos).is_some()
            || self.desktop.menu_contains(pos.x as f32, pos.y as f32)
        {
            return None;
        }
        for window in self.space.elements().rev() {
            // Decorated rectangle: includes the server-side titlebar.
            let Some(rect) = self.decorated_rect(window) else {
                continue;
            };
            if let Some(edges) = hit_resize_edges(rect, pos) {
                let toplevel = window.toplevel()?;
                // Maximized and fullscreen windows have no resize frame.
                let states = toplevel.current_state().states;
                if states.contains(xdg_toplevel::State::Maximized)
                    || self.fullscreen.as_ref() == Some(window)
                {
                    return None;
                }
                let (min, max) = with_states(toplevel.wl_surface(), |states| {
                    let mut guard = states.cached_state.get::<SurfaceCachedState>();
                    let data = guard.current();
                    (data.min_size, data.max_size)
                });
                return resizable_edges(edges, (min.w, min.h), (max.w, max.h))
                    .map(|edges| (window.clone(), edges));
            }
            if rect.contains(pos.to_i32_round()) {
                return None;
            }
        }
        None
    }

    /// Resize from a compositor hit-tested edge. Works for client-side
    /// decorated windows (File Manager included), which never send
    /// `xdg_toplevel.resize` themselves. A maximized/fullscreen window is
    /// restored first so the drag immediately resizes it.
    fn start_edge_resize(
        &mut self,
        window: Window,
        edges: ResizeEdge,
        pos: Point<f64, Logical>,
        serial: Serial,
    ) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        self.focus_window(Some(window.clone()), serial, true);
        let current = toplevel.current_state();
        if current.states.contains(xdg_toplevel::State::Maximized) {
            self.unmaximize_window(&window);
        } else if current.states.contains(xdg_toplevel::State::Fullscreen) {
            self.unfullscreen_window(&window);
        }
        let Some(initial_rect) = self.space.element_geometry(&window) else {
            return;
        };
        toplevel.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Resizing);
            state.size = Some(initial_rect.size);
        });
        toplevel.send_pending_configure();
        let start_data = PointerGrabStartData {
            focus: None,
            button: BTN_LEFT,
            location: pos,
        };
        let grab = ResizeSurfaceGrab::start(start_data, window, edges, initial_rect);
        self.cursor_icon = cursor_icon_for_edges(edges);
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    /// Refresh the edge/corner cursor. While a grab is active the cursor is
    /// kept as-is (resize drags) or reset on release by the button handler.
    pub(crate) fn update_pointer_cursor(&mut self, pos: Point<f64, Logical>) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if pointer.is_grabbed() || self.taskbar_drag.as_ref().is_some_and(|drag| drag.active) {
            return;
        }
        self.cursor_icon = if self.lock.is_some()
            || self.task_view_open
            || self.fullscreen.is_some()
            || self.shell.covers(pos.x, pos.y)
        {
            CursorIcon::Default
        } else {
            self.edge_resize_target(pos)
                .map(|(_, edges)| cursor_icon_for_edges(edges))
                .unwrap_or(CursorIcon::Default)
        };
    }

    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        if !matches!(event, InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }) {
            self.last_input = std::time::Instant::now();
            self.idle_slept = false;
        }
        if self.screen_off {
            // A press or movement only wakes the screen. Releases pass through,
            // otherwise letting go of the power button would wake it again.
            let wakes = match &event {
                InputEvent::Keyboard { event, .. } => event.state() == KeyState::Pressed,
                InputEvent::PointerButton { event, .. } => event.state() == ButtonState::Pressed,
                InputEvent::PointerMotion { .. }
                | InputEvent::PointerMotionAbsolute { .. }
                | InputEvent::PointerAxis { .. }
                | InputEvent::TouchDown { .. } => true,
                _ => false,
            };
            if wakes {
                self.screen_off = false;
                return;
            }
        }
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time_msec(&event);
                self.process_keyboard(event.key_code(), event.state(), serial, time);
            }
            // libinput mice and touchpads deliver relative motion. winit only
            // sends absolute motion, so this arm is specific to the DRM path.
            InputEvent::PointerMotion { event, .. } => {
                let Some(pointer) = self.seat.get_pointer() else {
                    return;
                };
                let mut pos = pointer.current_location() + event.delta();
                if let Some(area) = self.output_geometry() {
                    let left = area.loc.x as f64;
                    let top = area.loc.y as f64;
                    pos.x = pos
                        .x
                        .clamp(left, (left + area.size.w as f64 - 1.0).max(left));
                    pos.y = pos.y.clamp(top, (top + area.size.h as f64 - 1.0).max(top));
                }
                self.pointer_motion_to(pos, event.time_msec());
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(output) = self.output.clone() else {
                    return;
                };
                let Some(output_geo) = self.space.output_geometry(&output) else {
                    return;
                };
                let pos = event.position_transformed(output_geo.size) + output_geo.loc.to_f64();
                self.pointer_motion_to(pos, event.time_msec());
            }
            InputEvent::PointerButton { event, .. } => {
                let pointer = self.seat.get_pointer().unwrap();
                let serial = SERIAL_COUNTER.next_serial();
                let button = event.button_code();
                let button_state = event.state();
                let pos = pointer.current_location();

                if let Some(lock) = self.lock.as_mut() {
                    if button_state == ButtonState::Pressed && button == BTN_LEFT {
                        if let Some(choice) = lock.click(pos.x, pos.y) {
                            self.lock_power(choice);
                        }
                    }
                    return;
                }

                // The launchpad owns presses outside the taskbar, so an app
                // only starts on release, after a press that was not a drag.
                if self.shell.launcher_pressed() {
                    if button_state == ButtonState::Released && button == BTN_LEFT {
                        if let Some(action) = self.shell.launcher_release(pos.x, pos.y) {
                            self.handle_shell_action(action);
                        }
                        self.refresh_shell_hover();
                    }
                    return;
                }
                if button_state == ButtonState::Pressed
                    && self.shell.snapshot.launcher.open
                    && !self.shell.on_taskbar(pos.y)
                    && self.popup_at(pos).is_none()
                {
                    // The release belongs to the launcher too.
                    self.desktop.swallow_release = true;
                    let action = match button {
                        BTN_LEFT => self.shell.launcher_press(pos.x, pos.y),
                        BTN_RIGHT => {
                            self.shell.launcher_context(pos.x, pos.y);
                            None
                        }
                        _ => None,
                    };
                    if self.shell.launcher_pressed() {
                        self.desktop.swallow_release = false;
                    }
                    if let Some(action) = action {
                        self.handle_shell_action(action);
                    }
                    self.refresh_shell_hover();
                    return;
                }

                if button_state == ButtonState::Released
                    && std::mem::take(&mut self.desktop.swallow_release)
                {
                    return;
                }
                if button_state == ButtonState::Pressed {
                    if self.desktop.menu_contains(pos.x as f32, pos.y as f32) {
                        self.desktop.swallow_release = true;
                        if button == BTN_LEFT || button == BTN_RIGHT {
                            self.desktop.press(pos.x as f32, pos.y as f32, button == BTN_RIGHT, false);
                            self.shell.invalidate();
                        }
                        return;
                    }
                    // A press anywhere else dismisses it.
                    if self.desktop.close_menu() {
                        self.shell.invalidate();
                    }
                }

                if button_state == ButtonState::Pressed
                    && !pointer.is_grabbed()
                    && self.taskbar_drag.is_none()
                {
                    if let Some((id, close)) = self.popup_at(pos) {
                        // The popup takes the press and its release.
                        self.desktop.swallow_release = true;
                        if button == BTN_LEFT {
                            if close {
                                self.shell.dismiss_notice(id);
                            } else {
                                self.shell.open_notice(id);
                            }
                        }
                        return;
                    }
                    if self.task_view_open && !self.shell.covers(pos.x, pos.y) {
                        self.shell_pointer_capture = true;
                        if button == BTN_LEFT {
                            self.click_task_view(pos);
                        }
                        return;
                    }
                    if self.fullscreen.is_none() && self.shell.covers(pos.x, pos.y) {
                        self.shell_pointer_capture = true;
                        let action = self.shell.hit_test(pos.x, pos.y);
                        match button {
                            BTN_LEFT => match action {
                                // Acts on release, so the button can be dragged.
                                Some(jiuxiao_ui::ShellAction::ActivateApp(id))
                                    if self.shell.on_taskbar(pos.y) =>
                                {
                                    let mut drag = TaskbarDrag::new(id, pos.x);
                                    if let Some(center) = self.shell.hit_center_x(pos.x, pos.y) {
                                        drag.grab = pos.x - center;
                                    }
                                    self.taskbar_drag = Some(drag);
                                }
                                Some(action) => self.handle_shell_action(action),
                                None => {}
                            },
                            BTN_RIGHT => match action {
                                Some(jiuxiao_ui::ShellAction::OpenTrayIme) => {
                                    self.shell.toggle_flyout(jiuxiao_ui::Flyout::InputLayouts)
                                }
                                _ => self.open_context_menu(pos.x, pos.y),
                            },
                            BTN_MIDDLE => {
                                if let Some(jiuxiao_ui::ShellAction::ActivateApp(id)) = action {
                                    self.handle_shell_action(
                                        jiuxiao_ui::ShellAction::OpenNewWindow(id),
                                    );
                                }
                            }
                            _ => {}
                        }
                        self.refresh_shell_hover();
                        return;
                    }

                    if button == BTN_LEFT {
                        if let Some((window, edges)) = self.edge_resize_target(pos) {
                            self.start_edge_resize(window, edges, pos, serial);
                        } else if let Some((window, title_button)) = self.titlebar_hit(pos) {
                            self.focus_window(Some(window.clone()), serial, true);
                            match title_button {
                                Some(TitlebarButton::Close) => {
                                    if let Some(toplevel) = window.toplevel() {
                                        toplevel.send_close();
                                    }
                                    self.titlebar_hover = None;
                                    return;
                                }
                                Some(TitlebarButton::Minimize) => {
                                    self.minimize_window(&window);
                                    self.titlebar_hover = None;
                                    self.update_shell_hover(pos.x, pos.y);
                                    return;
                                }
                                Some(TitlebarButton::Maximize) => {
                                    self.toggle_maximize(&window);
                                    self.titlebar_hover = None;
                                    self.update_shell_hover(pos.x, pos.y);
                                    return;
                                }
                                None => {
                                    // Empty titlebar area: focus/raise above,
                                    // double-click toggles maximize, a single
                                    // press starts a MoveSurfaceGrab.
                                    let Some(toplevel) = window.toplevel() else {
                                        return;
                                    };
                                    let surface = toplevel.wl_surface().clone();
                                    let now = Instant::now();
                                    let double_click = self
                                        .last_titlebar_press
                                        .as_ref()
                                        .is_some_and(|(last_surface, last_time)| {
                                            last_surface == &surface
                                                && now.duration_since(*last_time)
                                                    <= Duration::from_millis(400)
                                        });
                                    self.last_titlebar_press = Some((surface, now));
                                    if double_click {
                                        self.last_titlebar_press = None;
                                        self.toggle_maximize(&window);
                                        self.titlebar_hover = None;
                                        return;
                                    }
                                    self.begin_titlebar_move(&window, pos, serial);
                                    // Fall through so the grab sees the press.
                                }
                            }
                        } else if let Some(window) = self
                            .space
                            .element_under(pos)
                            .map(|(window, _)| window.clone())
                        {
                            self.focus_window(Some(window), serial, true);
                        } else {
                            self.focus_window(None, serial, false);
                            let ctrl =
                                self.seat.get_keyboard().is_some_and(|k| k.modifier_state().ctrl);
                            self.desktop_press_serial = Some(serial);
                            self.sync_desktop();
                            self.desktop.press(pos.x as f32, pos.y as f32, false, ctrl);
                            self.shell.invalidate();
                        }
                    } else if let Some(window) = self
                        .space
                        .element_under(pos)
                        .map(|(window, _)| window.clone())
                    {
                        self.focus_window(Some(window), serial, true);
                    } else if button == BTN_RIGHT
                        && self.fullscreen.is_none()
                        && !self.task_view_open
                        && self.surface_under(pos).is_none()
                    {
                        let ctrl = self.seat.get_keyboard().is_some_and(|k| k.modifier_state().ctrl);
                        self.focus_window(None, serial, false);
                        self.shell.close_overlays();
                        self.sync_desktop();
                        self.desktop.press(pos.x as f32, pos.y as f32, true, ctrl);
                        self.shell.invalidate();
                    }
                }

                if button_state == ButtonState::Released {
                    if self.desktop.dragging().is_some() {
                        let files = self.desktop.dragged_paths();
                        if !files.is_empty() && self.drop_on_shell(pos, &files) {
                            self.desktop.cancel_drag();
                            self.shell.invalidate();
                        }
                    }
                    let external = self.over_window(pos) || self.shell.covers(pos.x, pos.y);
                    if self.desktop.release(external) {
                        self.shell.invalidate();
                    }
                }

                // Other buttons do nothing while a taskbar button is held.
                if self.taskbar_drag.is_some() && button != BTN_LEFT {
                    return;
                }

                if button_state == ButtonState::Released && self.shell_pointer_capture {
                    self.shell_pointer_capture = false;
                    self.finish_taskbar_drag();
                    self.update_shell_hover(pos.x, pos.y);
                    self.update_pointer_cursor(pos);
                    return;
                }

                pointer.button(
                    self,
                    &ButtonEvent {
                        button,
                        state: button_state,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
                if button_state == ButtonState::Released {
                    self.update_pointer_cursor(pos);
                    self.update_titlebar_hover(pos);
                }
            }
            InputEvent::PointerAxis { event, .. } => {
                if self.lock.is_some() {
                    return;
                }
                if self.task_view_open {
                    return;
                }
                let source = event.source();
                let horizontal_amount = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.0
                });
                let vertical_amount = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0
                });
                let horizontal_amount_discrete = event.amount_v120(Axis::Horizontal);
                let vertical_amount_discrete = event.amount_v120(Axis::Vertical);

                // Wheel over the taskbar: volume on the status group, window
                // cycling on an app button.
                let location = self.seat.get_pointer().unwrap().current_location();
                if self.fullscreen.is_none() && self.shell.on_taskbar(location.y) {
                    if vertical_amount != 0.0 {
                        match self.shell.hit_test(location.x, location.y) {
                            Some(jiuxiao_ui::ShellAction::OpenTrayStatus) => {
                                self.change_volume(vertical_amount < 0.0)
                            }
                            Some(jiuxiao_ui::ShellAction::ActivateApp(id)) => {
                                self.cycle_app(&id, vertical_amount > 0.0)
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                // Shell overlays own the wheel; it must not scroll the window
                // hidden behind them. In the launcher it turns pages.
                if self.shell.any_overlay_open() {
                    if self.shell.snapshot.launcher.open {
                        let amount = if vertical_amount != 0.0 {
                            vertical_amount
                        } else {
                            horizontal_amount
                        };
                        self.shell.launcher_scroll(amount);
                    }
                    return;
                }

                let mut frame = AxisFrame::new(event.time_msec()).source(source);
                if horizontal_amount != 0.0 {
                    frame = frame.value(Axis::Horizontal, horizontal_amount);
                    if let Some(discrete) = horizontal_amount_discrete {
                        frame = frame.v120(Axis::Horizontal, discrete as i32);
                    }
                }
                if vertical_amount != 0.0 {
                    frame = frame.value(Axis::Vertical, vertical_amount);
                    if let Some(discrete) = vertical_amount_discrete {
                        frame = frame.v120(Axis::Vertical, discrete as i32);
                    }
                }
                if source == AxisSource::Finger {
                    if event.amount(Axis::Horizontal) == Some(0.0) {
                        frame = frame.stop(Axis::Horizontal);
                    }
                    if event.amount(Axis::Vertical) == Some(0.0) {
                        frame = frame.stop(Axis::Vertical);
                    }
                }

                let pointer = self.seat.get_pointer().unwrap();
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }

    /// Move the pointer to an absolute logical position and run the hover,
    /// drag and cursor updates shared by absolute and relative devices.
    /// Rescan the desktop folder and repaint the icon layer when the folder,
    /// usable area or language changed. Called from pointer handling and from
    /// `prepare_frame`, so a fresh session shows icons before any input.
    pub(crate) fn sync_desktop(&mut self) {
        if let Some((w, h)) = self.shell.buffers.as_ref().map(|b| (b.width, b.taskbar_y)) {
            if self.desktop.sync(w, h) {
                self.shell.invalidate();
            }
        }
    }

    /// Start a compositor-owned drag so a desktop icon (or selection) can be
    /// dropped onto a client window such as the File Manager.
    fn start_desktop_dnd(&mut self, paths: Vec<std::path::PathBuf>, start: (f32, f32), serial: Serial) {
        self.desktop_drag_paths = Some(paths);
        let display_handle = self.display_handle.clone();
        let seat = self.seat.clone();
        let start_data = PointerGrabStartData {
            focus: None,
            button: BTN_LEFT,
            location: Point::from((start.0 as f64, start.1 as f64)),
        };
        start_dnd(
            &display_handle,
            &seat,
            self,
            serial,
            Some(start_data),
            None,
            SourceMetadata {
                mime_types: vec!["text/uri-list".to_string()],
                dnd_action: DndAction::Copy,
            },
        );
    }

    fn pointer_motion_to(&mut self, pos: Point<f64, Logical>, time: u32) {
        self.pointer_pos = pos;
        if let Some(lock) = self.lock.as_mut() {
            lock.motion(pos.x, pos.y);
        } else {
            self.shell.launcher_motion(pos.x, pos.y);
        }
        if self.lock.is_none() {
            self.sync_desktop();
            if self.desktop.motion(pos.x as f32, pos.y as f32) {
                self.shell.invalidate();
            }
            if let Some((paths, start)) = self.desktop.take_dnd_request() {
                if let Some(serial) = self.desktop_press_serial {
                    self.start_desktop_dnd(paths, start, serial);
                }
            }
        }
        if self.lock.is_some() || self.desktop.menu_contains(pos.x as f32, pos.y as f32) {
            // Move the cursor without giving any client pointer focus.
            if let Some(pointer) = self.seat.get_pointer() {
                let serial = SERIAL_COUNTER.next_serial();
                pointer.motion(self, None, &smithay::input::pointer::MotionEvent { location: pos, serial, time });
                pointer.frame(self);
            }
            self.update_pointer_cursor(pos);
            return;
        }
        let serial = SERIAL_COUNTER.next_serial();
        let pointer = self.seat.get_pointer().unwrap();
        let under = if self.task_view_open
            || (self.fullscreen.is_none() && self.shell.covers(pos.x, pos.y))
            || self.in_trash_zone(pos)
            || self.popup_at(pos).is_some()
        {
            None
        } else {
            self.surface_under(pos)
        };
        // Before the motion, so the new client's answer is not thrown away.
        self.drag_focus_changed(under.as_ref().map(|(surface, _)| surface));
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial,
                time,
            },
        );
        pointer.frame(self);
        self.drag_taskbar_app(pos.x, pos.y);
        self.update_shell_hover(pos.x, pos.y);
        self.update_pointer_cursor(pos);
        self.update_titlebar_hover(pos);
    }

    /// Press or release a key on behalf of the on-screen keyboard.
    pub(crate) fn send_evdev_key(&mut self, code: u32, pressed: bool) {
        let time = self.start_time.elapsed().as_millis() as u32;
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        self.process_keyboard(
            (code + XKB_OFFSET).into(),
            state,
            SERIAL_COUNTER.next_serial(),
            time,
        );
    }

    /// Super shortcuts, matched on the physical key so they work in every
    /// layout. Returns true when the key was used.
    fn super_shortcut(&mut self, code: u32) -> bool {
        match code.saturating_sub(XKB_OFFSET) {
            // 1 … 9
            key @ 2..=10 => self.activate_taskbar_index(key as usize - 2),
            // D
            32 => {
                self.shell.close_overlays();
                self.show_desktop();
            }
            // Space
            57 => return false,
            _ => return false,
        }
        true
    }

    fn process_keyboard(
        &mut self,
        keycode: smithay::input::keyboard::Keycode,
        key_state: KeyState,
        serial: smithay::utils::Serial,
        time: u32,
    ) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };

        keyboard.input::<(), _>(
            self,
            keycode,
            key_state,
            serial,
            time,
            |state, modifiers, handle| {
                let keysym = handle.modified_sym();
                let pressed = key_state == KeyState::Pressed;

                if keysym.raw() == xkb::KEY_XF86PowerOff {
                    if pressed {
                        state.power_button_pressed();
                    }
                    return FilterResult::Intercept(());
                }

                if let Some(lock) = state.lock.as_mut() {
                    if (xkb::KEY_XF86Switch_VT_1..=xkb::KEY_XF86Switch_VT_12).contains(&keysym.raw()) {
                        return FilterResult::Forward;
                    }
                    let shortcut = modifiers.ctrl || modifiers.alt || modifiers.logo;
                    let mut power = None;
                    if pressed {
                        let step = match keysym.raw() {
                            xkb::KEY_Up => -1,
                            xkb::KEY_Down => 1,
                            _ => 0,
                        };
                        let (used, choice) = lock.power_key(
                            keysym.raw() == xkb::KEY_Tab,
                            step,
                            matches!(keysym.raw(), xkb::KEY_Return | xkb::KEY_KP_Enter),
                            keysym.raw() == xkb::KEY_Escape,
                        );
                        power = choice;
                        if !used {
                        lock.key(
                            matches!(keysym.raw(), xkb::KEY_Return | xkb::KEY_KP_Enter),
                            keysym.raw() == xkb::KEY_BackSpace,
                            keysym.raw() == xkb::KEY_Escape,
                            keysym.key_char().filter(|_| !shortcut),
                        );
                        }
                    }
                    if let Some(choice) = power {
                        state.lock_power(choice);
                    }
                    return FilterResult::Intercept(());
                }
                if pressed && modifiers.logo && matches!(keysym.raw(), xkb::KEY_l | xkb::KEY_L) {
                    state.super_chord_used = true;
                    state.lock_session();
                    return FilterResult::Intercept(());
                }

                // The modal popup takes every key.
                if state.desktop.dialog_open() {
                    if pressed {
                        state.desktop.dialog_key(keysym.raw());
                        state.shell.invalidate();
                    }
                    return FilterResult::Intercept(());
                }

                // An open context menu takes its keys, whichever window has focus.
                if pressed && state.desktop.menu_open() {
                    let handled = match keysym.raw() {
                        xkb::KEY_Escape => state.desktop.close_menu(),
                        xkb::KEY_Up => state.desktop.menu_key(Some(false)),
                        xkb::KEY_Down => state.desktop.menu_key(Some(true)),
                        xkb::KEY_Return => state.desktop.menu_key(None),
                        _ => false,
                    };
                    if handled {
                        state.shell.invalidate();
                        return FilterResult::Intercept(());
                    }
                }

                if state.task_view_open {
                    if pressed
                        && [xkb::KEY_Escape, xkb::KEY_Super_L, xkb::KEY_Super_R]
                            .contains(&keysym.raw())
                    {
                        state.close_task_view();
                    }
                    return FilterResult::Intercept(());
                }

                if keysym.raw() == xkb::KEY_Super_L || keysym.raw() == xkb::KEY_Super_R {
                    if pressed {
                        if state.ime_config.shortcut.uses_super() {
                            state.super_pending = true;
                            state.super_chord_used = false;
                            return FilterResult::Intercept(());
                        }
                        if !state.shell.any_overlay_open() {
                            state.shell.open_launcher();
                        }
                    } else if state.super_pending {
                        let open = !state.super_chord_used;
                        state.super_pending = false;
                        state.super_chord_used = false;
                        if open && !state.shell.any_overlay_open() {
                            state.shell.open_launcher();
                        }
                    }
                    return FilterResult::Intercept(());
                }

                if pressed
                    && state.ime_shortcut_pressed(
                        modifiers.ctrl,
                        modifiers.logo,
                        modifiers.alt,
                        keysym.raw(),
                    )
                {
                    state.toggle_input_language();
                    if modifiers.logo {
                        state.super_chord_used = true;
                    }
                    return FilterResult::Intercept(());
                }

                // Pressing Super opens the launcher, so these chords arrive
                // while it is showing.
                if pressed && modifiers.logo && state.super_shortcut(handle.raw_code().raw()) {
                    state.super_chord_used = true;
                    return FilterResult::Intercept(());
                }

                // With Super+Space selected, Super waits for its release. A
                // different chord opens the launcher and keeps that key as
                // launcher input, matching the usual Super+letter behaviour.
                if pressed && modifiers.logo && state.super_pending {
                    state.super_chord_used = true;
                    state.shell.open_launcher();
                }

                if state.shell.snapshot.launcher.open {
                    let editing_key = pressed && !modifiers.ctrl && !modifiers.alt && !modifiers.logo;
                    if editing_key {
                        let text = xkbcommon::xkb::keysym_to_utf8(keysym);
                        let (used, action) = state.shell.launcher_key(keysym.raw(), &text, &state.ime_config);
                        if used {
                            if let Some(action) = action {
                                state.handle_shell_action(action);
                            }
                            return FilterResult::Intercept(());
                        }
                    }
                    if pressed {
                        match keysym.raw() {
                            xkb::KEY_Escape | xkb::KEY_Super_L | xkb::KEY_Super_R => {
                                state.shell.close_overlays()
                            }
                            xkb::KEY_Return | xkb::KEY_KP_Enter => {
                                // Same path as a click, so a closed app starts.
                                if let Some(action) = state.shell.take_launcher_selection() {
                                    state.handle_shell_action(action);
                                }
                            }
                            xkb::KEY_BackSpace => state.shell.launcher_backspace(),
                            xkb::KEY_Left => state.shell.launcher_move(-1, 0),
                            xkb::KEY_Right => state.shell.launcher_move(1, 0),
                            xkb::KEY_Up => state.shell.launcher_move(0, -1),
                            xkb::KEY_Down => state.shell.launcher_move(0, 1),
                            xkb::KEY_Page_Up => state.shell.launcher_page_delta(-1),
                            xkb::KEY_Page_Down => state.shell.launcher_page_delta(1),
                            // Super alone opened the launcher; Super+Tab moves on.
                            xkb::KEY_Tab if modifiers.logo => state.toggle_task_view(),
                            xkb::KEY_Tab => state.shell.launcher_move(1, 0),
                            _ if !modifiers.ctrl && !modifiers.alt && !modifiers.logo => {
                                let text = xkbcommon::xkb::keysym_to_utf8(keysym);
                                state.shell.launcher_type(&text, &state.ime_config);
                            }
                            _ => {}
                        }
                    }
                    return FilterResult::Intercept(());
                }

                if state.shell.snapshot.quick.open
                    || state.shell.snapshot.power.open
                    || state.shell.snapshot.preview.open
                    || state.shell.modal_flyout_open()
                {
                    if pressed && keysym.raw() == xkb::KEY_Escape {
                        state.shell.close_overlays();
                    }
                    return FilterResult::Intercept(());
                }

                // The desktop's inline rename editor owns all keys while it is
                // open; otherwise F2/Delete and Ctrl+C/X/V act on its selection.
                if state.desktop.is_renaming() {
                    if pressed {
                        let text = keysym
                            .key_char()
                            .filter(|_| !modifiers.ctrl && !modifiers.alt && !modifiers.logo);
                        state.desktop.rename_key(keysym.raw(), text, modifiers.shift);
                    }
                    return FilterResult::Intercept(());
                }
                if state.desktop.is_active() && pressed {
                    let ctrl = modifiers.ctrl;
                    let handled = match keysym.raw() {
                        xkb::KEY_F2 => {
                            state.desktop.begin_rename();
                            true
                        }
                        xkb::KEY_Delete => {
                            state.desktop.trash_selection();
                            true
                        }
                        xkb::KEY_Escape => state.desktop.close_menu(),
                        xkb::KEY_Up => state.desktop.menu_key(Some(false)),
                        xkb::KEY_Down => state.desktop.menu_key(Some(true)),
                        xkb::KEY_Return => {
                            if !state.desktop.menu_key(None) {
                                state.desktop.open_selection();
                            }
                            true
                        }
                        xkb::KEY_F5 => {
                            state.desktop.refresh();
                            true
                        }
                        raw if ctrl && (raw == xkb::KEY_a || raw == xkb::KEY_A) => {
                            state.desktop.select_all();
                            true
                        }
                        raw if ctrl && (raw == xkb::KEY_c || raw == xkb::KEY_C) => {
                            state.desktop.copy_selection(false);
                            true
                        }
                        raw if ctrl && (raw == xkb::KEY_x || raw == xkb::KEY_X) => {
                            state.desktop.copy_selection(true);
                            true
                        }
                        raw if ctrl && (raw == xkb::KEY_v || raw == xkb::KEY_V) => {
                            state.desktop.paste();
                            true
                        }
                        _ => false,
                    };
                    if handled {
                        return FilterResult::Intercept(());
                    }
                }

                // Compositor shortcuts. These are intercepted before clients
                // can see them; releases of the same keys are also withheld
                // while their action is active.
                if pressed && modifiers.alt && keysym.raw() == xkb::KEY_F4 {
                    if let Some(window) = state.focused.clone() {
                        if let Some(toplevel) = window.toplevel() {
                            toplevel.send_close();
                        }
                    }
                    return FilterResult::Intercept(());
                }

                FilterResult::Forward
            },
        );
    }

    /// Recompute shell hover after overlay changes or pointer clicks.
    pub fn refresh_shell_hover(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let location = pointer.current_location();
        self.update_shell_hover(location.x, location.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::utils::Size;

    fn window_rect() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((100, 50)), Size::from((400, 300)))
    }

    #[test]
    fn fixed_axes_have_no_resize_edges() {
        let corner = ResizeEdge::BOTTOM_RIGHT;
        assert_eq!(resizable_edges(corner, (0, 0), (0, 0)), Some(corner));
        assert_eq!(
            resizable_edges(corner, (400, 100), (400, 0)),
            Some(ResizeEdge::BOTTOM)
        );
        assert_eq!(resizable_edges(corner, (400, 300), (400, 300)), None);
    }

    #[test]
    fn edge_and_corner_zones_map_to_resize_edges() {
        let rect = window_rect();
        assert_eq!(
            hit_resize_edges(rect, Point::from((101.0, 200.0))),
            Some(ResizeEdge::LEFT)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((505.0, 200.0))),
            Some(ResizeEdge::RIGHT)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((300.0, 45.0))),
            Some(ResizeEdge::TOP)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((300.0, 355.0))),
            Some(ResizeEdge::BOTTOM)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((101.0, 51.0))),
            Some(ResizeEdge::TOP_LEFT)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((498.0, 349.0))),
            Some(ResizeEdge::BOTTOM_RIGHT)
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((300.0, 200.0))),
            None
        );
        assert_eq!(
            hit_resize_edges(rect, Point::from((94.0, 200.0))),
            Some(ResizeEdge::LEFT)
        );
    }

    #[test]
    fn resize_cursor_matches_edge_direction() {
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::LEFT),
            CursorIcon::EwResize
        );
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::RIGHT),
            CursorIcon::EwResize
        );
        assert_eq!(cursor_icon_for_edges(ResizeEdge::TOP), CursorIcon::NsResize);
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::BOTTOM),
            CursorIcon::NsResize
        );
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::TOP_LEFT),
            CursorIcon::NwseResize
        );
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::BOTTOM_RIGHT),
            CursorIcon::NwseResize
        );
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::TOP_RIGHT),
            CursorIcon::NeswResize
        );
        assert_eq!(
            cursor_icon_for_edges(ResizeEdge::BOTTOM_LEFT),
            CursorIcon::NeswResize
        );
    }
}
