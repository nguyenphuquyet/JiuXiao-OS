//! Input routing: shell interactions first, then real client surfaces.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    input::{
        keyboard::{keysyms as xkb, FilterResult},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
};

use crate::state::HarmonyState;

impl HarmonyState {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time_msec(&event);
                self.process_keyboard(event.key_code(), event.state(), serial, time);
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(output) = self.output.clone() else {
                    return;
                };
                let Some(output_geo) = self.space.output_geometry(&output) else {
                    return;
                };
                let pos = event.position_transformed(output_geo.size) + output_geo.loc.to_f64();
                let serial = SERIAL_COUNTER.next_serial();
                let pointer = self.seat.get_pointer().unwrap();
                let under = if self.fullscreen.is_none() && self.shell.covers(pos.x, pos.y) {
                    None
                } else {
                    self.surface_under(pos)
                };
                pointer.motion(
                    self,
                    under,
                    &MotionEvent {
                        location: pos,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
                self.update_shell_hover(pos.x, pos.y);
            }
            InputEvent::PointerButton { event, .. } => {
                let pointer = self.seat.get_pointer().unwrap();
                let serial = SERIAL_COUNTER.next_serial();
                let button = event.button_code();
                let button_state = event.state();

                if button_state == ButtonState::Pressed && !pointer.is_grabbed() {
                    let pos = pointer.current_location();
                    if self.fullscreen.is_none() && self.shell.covers(pos.x, pos.y) {
                        self.shell_pointer_capture = true;
                        if let Some(action) = self.shell.hit_test(pos.x, pos.y) {
                            self.handle_shell_action(action);
                        }
                        return;
                    }

                    if let Some((window, _)) = self
                        .space
                        .element_under(pos)
                        .map(|(window, location)| (window.clone(), location))
                    {
                        self.focus_window(Some(window), serial, true);
                    } else {
                        self.focus_window(None, serial, false);
                    }
                }

                if button_state == ButtonState::Released && self.shell_pointer_capture {
                    self.shell_pointer_capture = false;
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
            }
            InputEvent::PointerAxis { event, .. } => {
                let source = event.source();
                let horizontal_amount = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.0
                });
                let vertical_amount = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0
                });
                let horizontal_amount_discrete = event.amount_v120(Axis::Horizontal);
                let vertical_amount_discrete = event.amount_v120(Axis::Vertical);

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

                if state.shell.snapshot.launcher.open {
                    if pressed {
                        match keysym.raw() {
                            xkb::KEY_Escape => state.shell.close_overlays(),
                            xkb::KEY_Return | xkb::KEY_KP_Enter => {
                                if let Some(id) = state.shell.take_launcher_selection() {
                                    state.activate_app(&id);
                                }
                            }
                            xkb::KEY_BackSpace => state.shell.launcher_backspace(),
                            xkb::KEY_Left => state.shell.launcher_move(-1, 0),
                            xkb::KEY_Right => state.shell.launcher_move(1, 0),
                            xkb::KEY_Up => state.shell.launcher_move(0, -1),
                            xkb::KEY_Down => state.shell.launcher_move(0, 1),
                            xkb::KEY_Page_Up => state.shell.launcher_page_delta(-1),
                            xkb::KEY_Page_Down => state.shell.launcher_page_delta(1),
                            xkb::KEY_Tab => state.shell.launcher_move(1, 0),
                            _ if !modifiers.ctrl && !modifiers.alt && !modifiers.logo => {
                                let text = xkbcommon::xkb::keysym_to_utf8(keysym);
                                state.shell.launcher_type(&text);
                            }
                            _ => {}
                        }
                    }
                    return FilterResult::Intercept(());
                }

                if state.shell.snapshot.quick.open {
                    if pressed && keysym.raw() == xkb::KEY_Escape {
                        state.shell.close_overlays();
                    }
                    return FilterResult::Intercept(());
                }

                // Compositor shortcuts. These are intercepted before clients
                // can see them; releases of the same keys are also withheld
                // while their action is active.
                if keysym.raw() == xkb::KEY_Super_L || keysym.raw() == xkb::KEY_Super_R {
                    if pressed && !state.shell.any_overlay_open() {
                        state.shell.open_launcher();
                    }
                    return FilterResult::Intercept(());
                }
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
