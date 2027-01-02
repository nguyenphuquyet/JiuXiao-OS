//! Server side of `jiuxiao_placement_v1`: apps remember their own window
//! position. The compositor only reports it and honours a request to restore
//! it; nothing is stored here across launches.

use std::cell::Cell;

use jiuxiao_protocols::placement_server::{
    jiuxiao_placement_manager_v1::{self, JiuxiaoPlacementManagerV1},
    jiuxiao_placement_v1::{self, JiuxiaoPlacementV1},
};
use smithay::{
    desktop::Window,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::{self, XdgToplevel},
        wayland_server::{
            backend::ClientId, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New,
            Resource,
        },
    },
    utils::{Logical, Point, Rectangle},
};

use crate::state::JiuXiaoState;

/// One app's handle on one of its windows.
pub(crate) struct Tracked {
    resource: JiuxiaoPlacementV1,
    toplevel: XdgToplevel,
    /// Position requested for the first unmaximized placement.
    restore: Option<Point<i32, Logical>>,
    sent: Cell<Option<Point<i32, Logical>>>,
}

/// Titlebar that must stay on screen for a window to be dragged back.
const GRIP: (i32, i32) = (120, 40);

/// Restore a window where it was, even partly off screen, as long as its
/// titlebar can still be grabbed. `at` and the result are outer corners.
pub(crate) fn keep_reachable(
    area: Rectangle<i32, Logical>,
    width: i32,
    at: Point<i32, Logical>,
) -> Point<i32, Logical> {
    let right = area.loc.x + area.size.w;
    let bottom = area.loc.y + area.size.h;
    let left_limit = area.loc.x + GRIP.0 - width;
    Point::from((
        at.x.clamp(left_limit, (right - GRIP.0).max(left_limit)),
        at.y.clamp(area.loc.y, (bottom - GRIP.1).max(area.loc.y)),
    ))
}

impl JiuXiaoState {
    pub(crate) fn init_placement(display: &DisplayHandle) {
        display.create_global::<Self, JiuxiaoPlacementManagerV1, ()>(1, ());
    }

    fn tracked(&self, window: &Window) -> Option<&Tracked> {
        let toplevel = window.toplevel()?.xdg_toplevel();
        self.placements.iter().find(|entry| &entry.toplevel == toplevel)
    }

    /// The position the app asked to have back, if it has not been used yet.
    pub(crate) fn restore_position(&self, window: &Window) -> Option<Point<i32, Logical>> {
        self.tracked(window)?.restore
    }

    pub(crate) fn forget_restore_position(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel().map(|t| t.xdg_toplevel().clone()) else {
            return;
        };
        for entry in self.placements.iter_mut().filter(|e| e.toplevel == toplevel) {
            entry.restore = None;
        }
    }

    /// Tell apps where their unmaximized windows now are. Called once a frame;
    /// an event goes out only when a position changed.
    pub fn publish_placements(&mut self) {
        // A held button may be a drag in progress: report where it ends.
        if self.placements.is_empty()
            || self.seat.get_pointer().is_some_and(|pointer| pointer.is_grabbed())
        {
            return;
        }
        for window in self.space.elements() {
            let Some(entry) = self.tracked(window) else { continue };
            let Some(toplevel) = window.toplevel() else { continue };
            let stateful = |state: &smithay::wayland::shell::xdg::ToplevelState| {
                state.states.contains(xdg_toplevel::State::Maximized)
                    || state.states.contains(xdg_toplevel::State::Fullscreen)
            };
            if stateful(&toplevel.current_state())
                || toplevel.with_pending_state(|state| stateful(state))
                || self.is_awaiting_placement(window)
            {
                continue;
            }
            let Some(location) = self.space.element_location(window) else { continue };
            if entry.sent.replace(Some(location)) != Some(location) {
                entry.resource.position(location.x, location.y);
            }
        }
    }
}

impl GlobalDispatch<JiuxiaoPlacementManagerV1, ()> for JiuXiaoState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<JiuxiaoPlacementManagerV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<JiuxiaoPlacementManagerV1, ()> for JiuXiaoState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &JiuxiaoPlacementManagerV1,
        request: jiuxiao_placement_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let jiuxiao_placement_manager_v1::Request::GetPlacement { id, toplevel } = request {
            let resource = data_init.init(id, ());
            state.placements.push(Tracked {
                resource,
                toplevel,
                restore: None,
                sent: Cell::new(None),
            });
        }
    }
}

impl Dispatch<JiuxiaoPlacementV1, ()> for JiuXiaoState {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &JiuxiaoPlacementV1,
        request: jiuxiao_placement_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let jiuxiao_placement_v1::Request::Restore { x, y } = request {
            if let Some(entry) = state.placements.iter_mut().find(|e| e.resource == *resource) {
                entry.restore = Some(Point::from((x, y)));
            }
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, resource: &JiuxiaoPlacementV1, _: &()) {
        state.placements.retain(|entry| entry.resource.id() != resource.id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restored_window_keeps_a_reachable_titlebar() {
        let area = Rectangle::new((0, 64).into(), (1920, 1016).into());
        let at = |x, y| keep_reachable(area, 900, Point::from((x, y)));
        // Partly below or beside the screen is left as it was.
        assert_eq!(at(1500, 900), Point::from((1500, 900)));
        assert_eq!(at(-500, 200), Point::from((-500, 200)));
        // Out of reach, for instance after a smaller screen was plugged in.
        assert_eq!(at(3000, 2000), Point::from((1800, 1040)));
        assert_eq!(at(-2000, 0), Point::from((-780, 64)));
    }
}
