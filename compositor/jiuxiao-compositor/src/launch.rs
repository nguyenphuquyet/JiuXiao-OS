//! Loading placeholder shown between launching an app and its first frame.
//!
//! The placeholder and the real window share one outer rectangle (titlebar
//! included), decided once at launch, so nothing moves or resizes on swap.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use jiuxiao_gfx::{Pixmap, PixmapPaint, Transform};
use jiuxiao_ui::{
    controls::paint::fill_rounded_rect,
    palette,
    tokens::RADIUS_WINDOW,
};
use smithay::{
    desktop::Window,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State,
    utils::{Logical, Point, Rectangle, Size},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};

use crate::state::JiuXiaoState;

/// Side of the app icon centred on the placeholder.
const ICON_SIZE: u32 = 96;

/// Give up on apps that never open a window (or hand off to a running one).
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Maximized,
    Fullscreen,
}

/// Outer sizes of apps that did not take the size they were asked for, so the
/// next placeholder matches from the start. Kept across sessions.
#[derive(Default)]
pub(crate) struct WindowSizes(HashMap<String, (i32, i32)>);

impl WindowSizes {
    fn path() -> Option<PathBuf> {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?;
        Some(cache.join("jiuxiao/window-sizes"))
    }

    pub(crate) fn load() -> Self {
        let text = Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        Self(
            text.lines()
                .filter_map(|line| {
                    let mut parts = line.splitn(3, ' ');
                    let w = parts.next()?.parse().ok()?;
                    let h = parts.next()?.parse().ok()?;
                    Some((parts.next()?.to_string(), (w, h)))
                })
                .collect(),
        )
    }

    fn remember(&mut self, id: &str, size: (i32, i32)) {
        if self.0.insert(id.to_string(), size) == Some(size) {
            return;
        }
        let Some(path) = Self::path() else {
            return;
        };
        let text: String = self
            .0
            .iter()
            .map(|(id, (w, h))| format!("{w} {h} {id}\n"))
            .collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // A lost cache only costs one imperfect placeholder.
        let _ = std::fs::write(path, text);
    }
}

/// Clamp to a client limit, where zero means unlimited.
fn limit(value: i32, min: i32, max: i32) -> i32 {
    let value = if max > 0 { value.min(max) } else { value };
    value.max(min)
}

pub(crate) struct Launch {
    id: String,
    pub(crate) pid: u32,
    /// Where the placeholder is drawn now.
    frame: Rectangle<i32, Logical>,
    /// The windowed frame, kept for restoring from maximized or fullscreen.
    normal: Rectangle<i32, Logical>,
    mode: Mode,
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
    window_frame(area, cascade, (960, 640))
}

fn window_frame(
    area: Rectangle<i32, Logical>,
    cascade: i32,
    (width, height): (i32, i32),
) -> Rectangle<i32, Logical> {
    let width = area.size.w.min(width).max(320);
    let height = area.size.h.min(height).max(240);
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
        let size = self.window_sizes.0.get(id).copied().unwrap_or((960, 640));
        let frame = window_frame(area, self.next_cascade, size);
        self.next_cascade = self.next_cascade.wrapping_add(1);
        self.launches.push(Launch {
            id: id.to_string(),
            pid,
            frame,
            normal: frame,
            mode: Mode::Normal,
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
        let titlebar = self.system_decoration_height(window);

        // Fixed and minimum sizes are known by now: shape the placeholder to
        // them before the window appears.
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut guard = states.cached_state.get::<SurfaceCachedState>();
            let limits = guard.current();
            (limits.min_size, limits.max_size)
        });
        let old = self.launches[index].normal;
        let width = limit(old.size.w, min.w, max.w);
        let height = limit(old.size.h - titlebar, min.h, max.h) + titlebar;
        let mut x = old.loc.x + (old.size.w - width) / 2;
        let mut y = old.loc.y + (old.size.h - height) / 2;
        if let Some(area) = self.usable_geometry() {
            x = x.min(area.loc.x + area.size.w - width).max(area.loc.x);
            y = y.min(area.loc.y + area.size.h - height).max(area.loc.y);
        }
        let normal = Rectangle::new(Point::from((x, y)), Size::from((width, height)));
        let content = Size::from((width, height - titlebar));

        let launch = &mut self.launches[index];
        launch.normal = normal;
        launch.window = Some(window.clone());

        // A maximized or fullscreen app keeps the size already asked of it.
        toplevel.with_pending_state(|state| {
            if !state.states.contains(State::Maximized)
                && !state.states.contains(State::Fullscreen)
            {
                state.size = Some(content);
            }
        });
        self.retarget_launch(window);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    /// Move the placeholder of a still blank window to match the state it
    /// asked for: windowed, maximized or fullscreen.
    pub(crate) fn retarget_launch(&mut self, window: &Window) {
        let Some(index) = self
            .launches
            .iter()
            .position(|launch| launch.window.as_ref() == Some(window))
        else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let mode = toplevel.with_pending_state(|state| {
            if state.states.contains(State::Fullscreen) {
                Mode::Fullscreen
            } else if state.states.contains(State::Maximized) {
                Mode::Maximized
            } else {
                Mode::Normal
            }
        });
        let frame = match mode {
            Mode::Fullscreen => self.output_geometry(),
            Mode::Maximized => self.usable_geometry(),
            Mode::Normal => Some(self.launches[index].normal),
        };
        // A blank fullscreen window must not hide the scene and its own
        // placeholder; it takes over on its first buffer.
        if mode == Mode::Fullscreen && self.fullscreen.as_ref() == Some(window) {
            self.fullscreen = None;
        }
        let Some(frame) = frame else {
            return;
        };
        // Restoring from maximized or fullscreen returns to the windowed
        // frame, not to the empty geometry of a window without a buffer.
        if mode != Mode::Normal {
            let titlebar = self.system_decoration_height(window);
            let normal = self.launches[index].normal;
            self.previous_geometry
                .retain(|(candidate, _)| candidate != window);
            self.previous_geometry.push((
                window.clone(),
                Rectangle::new(
                    Point::from((normal.loc.x, normal.loc.y + titlebar)),
                    Size::from((normal.size.w, normal.size.h - titlebar)),
                ),
            ));
        }
        let launch = &mut self.launches[index];
        if launch.frame != frame || launch.mode != mode {
            launch.frame = frame;
            launch.mode = mode;
            launch.pixmap = None;
        }
    }

    /// Put a maximized or fullscreen window where its state says. False for
    /// an ordinary window.
    pub(crate) fn place_stateful_window(&mut self, window: &Window) -> bool {
        let Some(toplevel) = window.toplevel() else {
            return false;
        };
        let (fullscreen, maximized) = toplevel.with_pending_state(|state| {
            (
                state.states.contains(State::Fullscreen),
                state.states.contains(State::Maximized),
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
        let launch = self.launches.remove(index);
        if self.place_stateful_window(window) {
            return true;
        }
        let frame = launch.frame;
        let geometry = window.geometry();
        let titlebar = self.system_decoration_height(window);
        let size = (geometry.size.w, geometry.size.h + titlebar);
        if size != (frame.size.w, frame.size.h) {
            self.window_sizes.remember(&launch.id, size);
        }
        // Clients may still ignore the request: keep them centred on the
        // placeholder.
        let mut x = frame.loc.x + (frame.size.w - size.0) / 2;
        let mut y = frame.loc.y + (frame.size.h - size.1) / 2;
        if let Some(area) = self.usable_geometry() {
            x = x.max(area.loc.x);
            y = y.max(area.loc.y);
        }
        // Space positions the window geometry itself, so client shadows
        // (geometry.loc) need no offset here.
        self.space
            .map_element(window.clone(), (x, y + titlebar), true);
        true
    }

    /// Returns true when a placeholder was removed and a repaint is needed.
    pub(crate) fn expire_launches(&mut self) -> bool {
        let mut expired = Vec::new();
        self.launches.retain(|launch| {
            let alive = launch.started.elapsed() < TIMEOUT;
            if !alive {
                expired.push(launch.window.clone());
            }
            alive
        });
        let removed = !expired.is_empty();
        // A slow window that asked for fullscreen still gets it.
        for window in expired.into_iter().flatten() {
            self.place_stateful_window(&window);
        }
        removed
    }

    pub(crate) fn paint_launch_placeholders(&mut self) {
        let colors = palette(self.shell.snapshot.dark, self.shell.snapshot.accent);
        for launch in &mut self.launches {
            if launch.pixmap.is_some() {
                continue;
            }
            let (w, h) = (launch.frame.size.w, launch.frame.size.h);
            let Some(mut pixmap) = Pixmap::new(w as u32, h as u32) else {
                continue;
            };
            let (w, h) = (w as f32, h as f32);
            let radius = if launch.mode == Mode::Normal {
                RADIUS_WINDOW
            } else {
                0.0
            };
            fill_rounded_rect(&mut pixmap, 0.0, 0.0, w, h, radius, colors.panel);
            let app = self.shell.snapshot.apps.iter().find(|app| app.id == launch.id);
            // Shrink on very small windows so the icon keeps some margin.
            let size = ICON_SIZE.min(launch.frame.size.w.min(launch.frame.size.h) as u32 / 2);
            let icon = self.shell.ui.app_icon(
                app.and_then(|app| app.icon.as_deref()),
                app.map_or(launch.id.as_str(), |app| app.name.as_str()),
                size,
            );
            pixmap.draw_pixmap(
                ((w - size as f32) * 0.5).round() as i32,
                ((h - size as f32) * 0.5).round() as i32,
                icon.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            launch.pixmap = Some(pixmap);
        }
    }

    /// Fullscreen placeholders are drawn above the taskbar, the others below.
    pub(crate) fn launch_placeholders(
        &self,
        fullscreen: bool,
    ) -> impl Iterator<Item = (&Pixmap, (f64, f64))> {
        self.launches.iter().rev().filter_map(move |launch| {
            if (launch.mode == Mode::Fullscreen) != fullscreen {
                return None;
            }
            let at = launch.frame.loc;
            Some((launch.pixmap.as_ref()?, (f64::from(at.x), f64::from(at.y))))
        })
    }
}
