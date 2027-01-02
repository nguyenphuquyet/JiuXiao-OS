//! Windows-style window placement memory.
//!
//! The last normal rectangle and the maximized flag of each application are
//! kept in `window-state.tsv` in the user configuration directory. Dialogs are
//! never recorded. Positions are the window's outer corner (titlebar included)
//! relative to the work area, so a moved taskbar does not shift them.

use std::{collections::BTreeMap, fs, io, path::PathBuf};

use smithay::{
    desktop::Window,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Logical, Point, Rectangle, Size},
};
use tracing::warn;

use crate::{state::window_app_id, JiuXiaoState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SavedWindow {
    pub x: i32,
    pub y: i32,
    /// Client content size, without the server titlebar.
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl SavedWindow {
    /// Content rectangle in compositor coordinates, shrunk and moved as needed
    /// so the window and its titlebar stay on screen.
    pub(crate) fn fit(
        &self,
        area: Rectangle<i32, Logical>,
        titlebar: i32,
    ) -> Rectangle<i32, Logical> {
        let width = self.width.min(area.size.w).max(1);
        let height = self.height.min(area.size.h - titlebar).max(1);
        let x = self.x.min(area.size.w - width).max(0);
        let y = self.y.min(area.size.h - height - titlebar).max(0);
        Rectangle::new(
            Point::from((area.loc.x + x, area.loc.y + y + titlebar)),
            Size::from((width, height)),
        )
    }
}

#[derive(Debug, Default)]
pub(crate) struct WindowMemory {
    path: PathBuf,
    entries: BTreeMap<String, SavedWindow>,
}

impl WindowMemory {
    pub(crate) fn load() -> Self {
        let path = jiuxiao_core::config_dir().join("window-state.tsv");
        let entries = match fs::read_to_string(&path) {
            Ok(text) => parse(&text),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    warn!(%error, "could not read saved window state");
                }
                BTreeMap::new()
            }
        };
        Self { path, entries }
    }

    pub(crate) fn get(&self, app_id: &str) -> Option<SavedWindow> {
        self.entries.get(app_id).copied()
    }

    fn set(&mut self, app_id: String, saved: SavedWindow) {
        if self.entries.get(&app_id) == Some(&saved) {
            return;
        }
        self.entries.insert(app_id, saved);
        if let Err(error) = self.write() {
            warn!(%error, "could not save window state");
        }
    }

    /// Write a temporary file and rename it, so a crash cannot truncate the
    /// saved state.
    fn write(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = self.path.with_extension("tsv.tmp");
        fs::write(&temp, serialize(&self.entries))?;
        fs::rename(&temp, &self.path)
    }
}

fn serialize(entries: &BTreeMap<String, SavedWindow>) -> String {
    entries
        .iter()
        .map(|(id, w)| {
            format!(
                "{id}\t{}\t{}\t{}\t{}\t{}\n",
                w.x,
                w.y,
                w.width,
                w.height,
                u8::from(w.maximized)
            )
        })
        .collect()
}

/// Damaged lines are skipped; the rest of the file is still used.
fn parse(text: &str) -> BTreeMap<String, SavedWindow> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next().filter(|id| !id.is_empty())?;
            let mut number = || fields.next()?.parse::<i32>().ok();
            let saved = SavedWindow {
                x: number()?,
                y: number()?,
                width: number()?,
                height: number()?,
                maximized: number()? != 0,
            };
            (saved.width > 0 && saved.height > 0).then(|| (id.to_owned(), saved))
        })
        .collect()
}

impl JiuXiaoState {
    /// The key a window is remembered under. None for dialogs, the "open with"
    /// chooser and windows without an application ID.
    pub(crate) fn memory_key(&self, window: &Window) -> Option<String> {
        if window.toplevel()?.parent().is_some() {
            return None;
        }
        window_app_id(window).filter(|id| {
            !id.is_empty() && id != "org.jiuxiao.openwith" && !id.contains(['\t', '\n', '\r'])
        })
    }

    /// Record where a window is now.
    pub(crate) fn remember_window(&mut self, window: &Window) {
        let size = window.geometry().size;
        if size.w <= 0 || size.h <= 0 {
            return;
        }
        let Some(key) = self.memory_key(window) else {
            return;
        };
        let (Some(area), Some(toplevel)) = (self.usable_geometry(), window.toplevel()) else {
            return;
        };
        let (maximized, fullscreen) = toplevel.with_pending_state(|state| {
            (
                state.states.contains(xdg_toplevel::State::Maximized),
                state.states.contains(xdg_toplevel::State::Fullscreen),
            )
        });
        let Some(location) = self.space.element_location(window).or_else(|| {
            self.minimized
                .iter()
                .find(|entry| &entry.window == window)
                .map(|entry| entry.location)
        }) else {
            return;
        };
        // A maximized or fullscreen window keeps its normal rectangle aside.
        let normal = if maximized || fullscreen {
            self.previous_geometry
                .iter()
                .find(|(candidate, _)| candidate == window)
                .map(|(_, rect)| *rect)
                .filter(|rect| rect.size.w > 0 && rect.size.h > 0)
        } else {
            Some(Rectangle::new(location, size))
        };
        // Fullscreen hides the titlebar only for as long as it lasts.
        let titlebar = if fullscreen {
            0
        } else {
            self.system_decoration_height(window)
        };
        let saved = match normal {
            Some(rect) => SavedWindow {
                x: rect.loc.x - area.loc.x,
                y: rect.loc.y - titlebar - area.loc.y,
                width: rect.size.w,
                height: rect.size.h,
                maximized,
            },
            None => match self.window_memory.get(&key) {
                Some(old) => SavedWindow { maximized, ..old },
                None => return,
            },
        };
        self.window_memory.set(key, saved);
    }

    /// Record every open window, for compositor shutdown. The topmost window
    /// of an application is written last and therefore wins.
    pub(crate) fn remember_all_windows(&mut self) {
        let windows = self
            .minimized
            .iter()
            .map(|entry| entry.window.clone())
            .chain(self.space.elements().cloned())
            .collect::<Vec<_>>();
        for window in windows {
            self.remember_window(&window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> SavedWindow {
        SavedWindow {
            x: 100,
            y: 50,
            width: 800,
            height: 600,
            maximized: true,
        }
    }

    #[test]
    fn state_survives_a_round_trip() {
        let entries = BTreeMap::from([("firefox".to_owned(), saved())]);
        assert_eq!(parse(&serialize(&entries)), entries);
    }

    #[test]
    fn damaged_lines_are_skipped() {
        assert!(parse("firefox\t1\t2\nbad\n\t1\t2\t3\t4\t0\n").is_empty());
    }

    #[test]
    fn a_window_is_pulled_back_onto_a_smaller_screen() {
        let area = Rectangle::new(Point::from((0, 0)), Size::from((640, 480)));
        let rect = saved().fit(area, 40);
        assert_eq!(rect.loc, Point::from((0, 40)));
        assert_eq!(rect.size, Size::from((640, 440)));
    }
}
