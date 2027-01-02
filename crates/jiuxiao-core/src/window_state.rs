//! Window size and maximized state that an application remembers for itself.
//!
//! This is strictly opt-in: the compositor never reads these files and never
//! restores anything on an app's behalf. An app that wants its window back
//! loads a [`WindowMemory`], uses it for the first size, and reports every
//! configure to [`WindowMemory::record`]. The position comes from the
//! JiuXiao `jiuxiao_placement_v1` protocol, since plain Wayland gives clients
//! none.
//!
//! One file per app ID keeps applications from overwriting each other:
//! `$XDG_STATE_HOME/jiuxiao-os/windows/<app-id>.toml`.

use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

/// Largest edge accepted from disk; anything bigger is a damaged file.
const MAX_EDGE: i32 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    /// Size of the window while not maximized; zero when never seen.
    width: i32,
    height: i32,
    maximized: bool,
    /// Unmaximized position; absent until the compositor reports one.
    x: Option<i32>,
    y: Option<i32>,
}

/// An application's remembered window. The default value remembers nothing and
/// never touches the disk, which suits dialogs.
#[derive(Debug, Default)]
pub struct WindowMemory {
    path: Option<PathBuf>,
    saved: Saved,
}

impl WindowMemory {
    pub fn load(app_id: &str) -> Self {
        state_dir().map_or_else(Self::default, |dir| {
            Self::open(dir.join("windows").join(format!("{app_id}.toml")))
        })
    }

    /// Like [`load`](Self::load), from an explicit file. A missing or damaged
    /// file simply means there is nothing to restore.
    pub fn open(path: PathBuf) -> Self {
        let saved = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| toml::from_str(&raw).ok())
            .unwrap_or_default();
        Self { path: Some(path), saved }
    }

    /// The last unmaximized size, if one was stored.
    pub fn size(&self) -> Option<(i32, i32)> {
        let Saved { width, height, .. } = self.saved;
        let valid = 1..=MAX_EDGE;
        (valid.contains(&width) && valid.contains(&height)).then_some((width, height))
    }

    pub fn maximized(&self) -> bool {
        self.saved.maximized
    }

    /// The last unmaximized position, if one was stored.
    pub fn position(&self) -> Option<(i32, i32)> {
        Some((self.saved.x?, self.saved.y?))
    }

    /// Report a position sent by the compositor.
    pub fn record_position(&mut self, x: i32, y: i32) {
        self.store(Saved { x: Some(x), y: Some(y), ..self.saved });
    }

    /// Report the size the window has after a configure. Sizes seen during an
    /// interactive resize are skipped (the configure that ends it is kept), and
    /// a maximized window keeps its earlier unmaximized size. The file is
    /// written only when something changed, right away, so the state survives a
    /// session that ends without closing the app.
    pub fn record(&mut self, size: (i32, i32), maximized: bool, resizing: bool) {
        if resizing {
            return;
        }
        let mut next = self.saved;
        next.maximized = maximized;
        if !maximized {
            (next.width, next.height) = size;
        }
        self.store(next);
    }

    fn store(&mut self, next: Saved) {
        if next == self.saved {
            return;
        }
        self.saved = next;
        // Losing a window size is harmless, so a failed write is only reported.
        if let Err(error) = self.write() {
            eprintln!("could not save the window state: {error}");
        }
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string(&self.saved).map_err(std::io::Error::other)?;
        // Two instances of one app must not share a temporary file.
        let temp = path.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&temp, text)?;
        fs::rename(&temp, path)
    }
}

/// Shrink `size` to the compositor's bounds without going below `min`.
pub fn fit(size: (i32, i32), min: (i32, i32), bounds: Option<(i32, i32)>) -> (i32, i32) {
    let edge = |value: i32, min: i32, bound: i32| {
        let value = if bound > 0 { value.min(bound) } else { value };
        value.max(min)
    };
    let (bound_w, bound_h) = bounds.unwrap_or_default();
    (edge(size.0, min.0, bound_w), edge(size.1, min.1, bound_h))
}

/// Whether the `states` array of an `xdg_toplevel.configure` holds `state`.
pub fn has_state(states: &[u8], state: u32) -> bool {
    states
        .chunks_exact(4)
        .any(|bytes| u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == state)
}

fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("HOME").filter(|path| !path.is_empty())?;
            Some(PathBuf::from(home).join(".local").join("state"))
        })?;
    Some(base.join("jiuxiao-os"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximizing_keeps_the_floating_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("windows/app.toml");
        let mut memory = WindowMemory::open(path.clone());
        assert_eq!(memory.size(), None);
        memory.record((900, 600), false, false);
        memory.record_position(120, 80);
        memory.record((1920, 1016), true, false);
        let loaded = WindowMemory::open(path);
        assert_eq!(loaded.size(), Some((900, 600)));
        assert!(loaded.maximized());
        assert_eq!(loaded.position(), Some((120, 80)));
    }

    #[test]
    fn sizes_during_a_resize_are_not_stored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.toml");
        let mut memory = WindowMemory::open(path.clone());
        memory.record((900, 600), false, false);
        memory.record((905, 604), false, true);
        assert_eq!(WindowMemory::open(path).size(), Some((900, 600)));
    }

    #[test]
    fn a_damaged_file_restores_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.toml");
        for raw in ["not toml [", "width = -5\nheight = 99999999"] {
            fs::write(&path, raw).unwrap();
            let memory = WindowMemory::open(path.clone());
            assert_eq!(memory.size(), None);
            assert!(!memory.maximized());
        }
    }

    #[test]
    fn fit_respects_bounds_and_minimum() {
        assert_eq!(fit((2000, 100), (720, 520), Some((1280, 736))), (1280, 520));
        assert_eq!(fit((900, 600), (720, 520), None), (900, 600));
    }

    #[test]
    fn states_are_read_as_words() {
        let states = [4u32.to_ne_bytes(), 1u32.to_ne_bytes()].concat();
        assert!(has_state(&states, 1) && has_state(&states, 4));
        assert!(!has_state(&states, 3));
    }
}
