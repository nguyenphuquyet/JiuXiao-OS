//! Loading placeholder shown between launching an app and its first frame.
//!
//! The placeholder and the real window share one outer rectangle (titlebar
//! included), decided once at launch, so nothing moves or resizes on swap.

use std::time::{Duration, Instant};

use jiuxiao_gfx::Pixmap;
use jiuxiao_ui::{
    controls::{harmony::skeleton, paint::fill_rounded_rect},
    palette,
    tokens::RADIUS_WINDOW,
    window::geometry::RectF,
};
use smithay::{
    desktop::Window,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State,
    utils::{Logical, Point, Rectangle, Size},
};

use crate::state::JiuXiaoState;

/// Give up on apps that never open a window (or hand off to a running one).
const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Launch {
    id: String,
    pub(crate) pid: u32,
    frame: Rectangle<i32, Logical>,
    started: Instant,
    window: Option<Window>,
    pixmap: Option<Pixmap>,
}

impl Launch {
    pub(crate) fn belongs_to(&self, window: &Window) -> bool {
        self.window.as_ref() == Some(window)
    }
}

/// Outer rectangle of a new window: the single source for both the
/// placeholder and the window that replaces it.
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

impl JiuXiaoState {
    pub(crate) fn begin_launch(&mut self, id: &str, pid: u32) {
        let Some(area) = self.usable_geometry() else {
            return;
        };
        if self.launches.iter().any(|launch| launch.id == id) {
            return;
        }
        let frame = initial_window_frame(area, self.next_cascade);
        self.next_cascade = self.next_cascade.wrapping_add(1);
        self.launches.push(Launch {
            id: id.to_string(),
            pid,
            frame,
            started: Instant::now(),
            window: None,
            pixmap: None,
        });
    }

    /// Before the first configure: claim the matching placeholder and ask the
    /// client for exactly its size, minus any server titlebar.
    pub(crate) fn adopt_launch(&mut self, window: &Window) {
        let Some(id) = self.taskbar_id_for_window(window) else {
            return;
        };
        let Some(index) = self
            .launches
            .iter()
            .position(|launch| launch.window.is_none() && launch.id == id)
        else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        // An app that asks to start maximized keeps its own geometry.
        let own_geometry = toplevel.with_pending_state(|state| {
            state.states.contains(State::Maximized) || state.states.contains(State::Fullscreen)
        });
        if own_geometry {
            self.launches.remove(index);
            return;
        }
        let titlebar = self.system_decoration_height(window);
        let frame = self.launches[index].frame;
        toplevel.with_pending_state(|state| {
            state.size = Some(Size::from((frame.size.w, frame.size.h - titlebar)));
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.launches[index].window = Some(window.clone());
    }

    /// On the first buffer: put the window in the placeholder's place and
    /// drop the placeholder in the same frame. False if not a launched window.
    pub(crate) fn finish_launch(&mut self, window: &Window) -> bool {
        let Some(index) = self
            .launches
            .iter()
            .position(|launch| launch.window.as_ref() == Some(window))
        else {
            return false;
        };
        let frame = self.launches.remove(index).frame;
        let geometry = window.geometry();
        let titlebar = self.system_decoration_height(window);
        // Clients with a fixed or minimum size may ignore the request: keep
        // them centred on the placeholder instead.
        let mut x = frame.loc.x + (frame.size.w - geometry.size.w) / 2;
        let mut y = frame.loc.y + (frame.size.h - titlebar - geometry.size.h) / 2;
        if let Some(area) = self.usable_geometry() {
            x = x.max(area.loc.x);
            y = y.max(area.loc.y);
        }
        self.space.map_element(
            window.clone(),
            (x + geometry.loc.x, y + titlebar + geometry.loc.y),
            true,
        );
        true
    }

    /// Returns true when a placeholder was removed and a repaint is needed.
    pub(crate) fn expire_launches(&mut self) -> bool {
        let before = self.launches.len();
        self.launches
            .retain(|launch| launch.started.elapsed() < TIMEOUT);
        before != self.launches.len()
    }

    pub(crate) fn paint_launch_placeholders(&mut self) {
        let colors = palette(self.shell.snapshot.dark, self.shell.snapshot.accent);
        let titlebar = self.ssd_titlebar_height() as f32;
        for launch in &mut self.launches {
            if launch.pixmap.is_some() {
                continue;
            }
            let (w, h) = (launch.frame.size.w, launch.frame.size.h);
            let Some(mut pixmap) = Pixmap::new(w as u32, h as u32) else {
                continue;
            };
            let (w, h) = (w as f32, h as f32);
            fill_rounded_rect(&mut pixmap, 0.0, 0.0, w, h, RADIUS_WINDOW, colors.panel);
            let bar = |pixmap: &mut Pixmap, x, y, width, height| {
                skeleton(pixmap, &colors, RectF { x, y, width, height });
            };
            bar(&mut pixmap, 16.0, (titlebar - 12.0) * 0.5, 140.0, 12.0);
            for (row, share) in [0.9, 0.75, 0.82, 0.6].into_iter().enumerate() {
                let y = titlebar + 24.0 + row as f32 * 32.0;
                bar(&mut pixmap, 24.0, y, (w - 48.0) * share, 16.0);
            }
            launch.pixmap = Some(pixmap);
        }
    }

    pub(crate) fn launch_placeholders(&self) -> impl Iterator<Item = (&Pixmap, (f64, f64))> {
        self.launches.iter().rev().filter_map(|launch| {
            let at = launch.frame.loc;
            Some((launch.pixmap.as_ref()?, (f64::from(at.x), f64::from(at.y))))
        })
    }
}
