//! Shell host: owns the persisted configuration, the application catalog and
//! the software-rendered taskbar/overlay buffers used by the compositor.
//!
//! This module deliberately contains no Wayland protocol state. Window
//! activation, focus and the minimized-window list remain in `HarmonyState`.

use std::{
    ffi::OsString,
    path::PathBuf,
};

use chrono::Local;
use harmony_core::{
    config::{
        load_or_default, save_atomic, ConfigError, HarmonyConfig, TaskbarPosition, ThemeMode,
    },
    data_dirs, default_config_path,
};
use harmony_runtime::{ApplicationRuntime, RuntimeEnvironment};
use harmony_ui::{
    hit_test, themes::parse_hex, AppView, HitRegion, LauncherView, OverlayKind, QuickView,
    ShellAction, ShellSnapshot, ShellUi,
};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::memory::MemoryRenderBuffer,
    },
    utils::Transform,
};
use tiny_skia::Pixmap;
use tracing::{info, warn};

pub struct ShellBuffers {
    pub width: i32,
    pub height: i32,
    pub wallpaper: MemoryRenderBuffer,
    pub taskbar: MemoryRenderBuffer,
    pub overlay: Option<MemoryRenderBuffer>,
    pub taskbar_y: i32,
    pub taskbar_hits: Vec<HitRegion>,
    pub overlay_hits: Vec<HitRegion>,
    pub overlay_kind: Option<OverlayKind>,
    pub revision: u64,
}

pub struct ShellHost {
    pub ui: ShellUi,
    pub config: HarmonyConfig,
    pub config_path: PathBuf,
    pub runtime: ApplicationRuntime,
    pub snapshot: ShellSnapshot,
    pub buffers: Option<ShellBuffers>,
    revision: u64,
}

impl ShellHost {
    pub fn new(socket_name: OsString) -> Self {
        let config_path = default_config_path();
        let (mut config, outcome) = load_or_default(&config_path);
        if let Err(error) = config.validate() {
            warn!(%error, "configuration failed validation; using defaults");
            config = HarmonyConfig::default();
        }
        info!(?outcome, path = %config_path.display(), "loaded shell configuration");

        let runtime = ApplicationRuntime::discover(RuntimeEnvironment::for_compositor(socket_name));
        let apps = runtime
            .catalog()
            .entries()
            .iter()
            .map(|entry| AppView {
                id: entry.id.clone(),
                name: entry.name.clone(),
                icon: entry.icon.clone(),
                running: 0,
                active: false,
            })
            .collect::<Vec<_>>();
        let results = apps.iter().map(|app| app.id.clone()).collect::<Vec<_>>();
        let now = Local::now();
        let dark = config.dark_mode(false);
        let snapshot = ShellSnapshot {
            apps,
            pinned: config.taskbar.pinned.clone(),
            active_app: None,
            time: now.format("%H:%M").to_string(),
            date: now.format("%a, %-d %b").to_string(),
            dark,
            dnd: config.notifications.do_not_disturb,
            accent: parse_hex(&config.appearance.accent, [59, 130, 246]),
            launcher: LauncherView {
                results,
                ..LauncherView::default()
            },
            quick: QuickView::default(),
            columns: config.launcher.columns,
            rows: config.launcher.rows,
            icon_size: config.taskbar.icon_size,
            taskbar_height: config.taskbar.height,
            taskbar_position: config.taskbar.position,
            taskbar_opacity: config.taskbar.opacity,
            show_search: config.taskbar.show_search,
            reduce_motion: config.appearance.reduce_motion,
            text_scale: config.appearance.text_scale,
            hovered_app: None,
            hover_search: false,
            hover_quick: false,
        };

        Self {
            ui: ShellUi::new(data_dirs()),
            config,
            config_path,
            runtime,
            snapshot,
            buffers: None,
            revision: 0,
        }
    }

    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn persist(&mut self) {
        if let Err(error) = save_atomic(&self.config_path, &self.config) {
            warn!(%error, path = %self.config_path.display(), "could not save shell configuration");
        } else {
            info!(path = %self.config_path.display(), "saved shell configuration");
        }
    }

    pub fn save_config(&mut self) -> Result<(), ConfigError> {
        save_atomic(&self.config_path, &self.config)
    }

    /// Refresh the clock text and invalidate only when the visible text changes.
    pub fn refresh_clock(&mut self) -> bool {
        let now = Local::now();
        let time = now.format("%H:%M").to_string();
        let date = now.format("%a, %-d %b").to_string();
        if self.snapshot.time != time || self.snapshot.date != date {
            self.snapshot.time = time;
            self.snapshot.date = date;
            self.invalidate();
            true
        } else {
            false
        }
    }

    /// Sync real window state into the taskbar. `running` holds catalog IDs of
    /// open windows; `active` is the catalog ID of the focused window, if any.
    pub fn sync_windows(&mut self, running: &[String], active: Option<&str>) {
        let mut changed = false;
        for app in &mut self.snapshot.apps {
            let count = running.iter().filter(|id| id.as_str() == app.id).count();
            let is_active = active == Some(app.id.as_str());
            if app.running != count || app.active != is_active {
                app.running = count;
                app.active = is_active;
                changed = true;
            }
        }
        if self.snapshot.active_app.as_deref() != active {
            self.snapshot.active_app = active.map(str::to_string);
            changed = true;
        }
        if changed {
            self.invalidate();
        }
    }

    fn recompute_results(&mut self) {
        let query = self.snapshot.launcher.query.trim().to_lowercase();
        let results = if query.is_empty() {
            self.snapshot
                .apps
                .iter()
                .map(|app| app.id.clone())
                .collect::<Vec<_>>()
        } else {
            self.runtime
                .catalog()
                .search(&query)
                .into_iter()
                .map(|entry| entry.id.clone())
                .collect::<Vec<_>>()
        };
        self.snapshot.launcher.results = results;
        self.snapshot.launcher.selected = 0;
        self.snapshot.launcher.page = 0;
        self.invalidate();
    }

    pub fn open_launcher(&mut self) {
        self.snapshot.quick.open = false;
        self.snapshot.launcher.open = true;
        self.snapshot.launcher.query.clear();
        self.snapshot.launcher.selected = 0;
        self.snapshot.launcher.page = 0;
        self.recompute_results();
    }

    pub fn toggle_quick_settings(&mut self) {
        let open = !self.snapshot.quick.open;
        self.snapshot.launcher.open = false;
        self.snapshot.quick.open = open;
        self.invalidate();
    }

    pub fn close_overlays(&mut self) {
        if self.snapshot.launcher.open || self.snapshot.quick.open {
            self.snapshot.launcher.open = false;
            self.snapshot.quick.open = false;
            self.invalidate();
        }
    }

    pub fn any_overlay_open(&self) -> bool {
        self.snapshot.launcher.open || self.snapshot.quick.open
    }

    pub fn toggle_dark_mode(&mut self) {
        let now_dark = !self.snapshot.dark;
        self.config.appearance.theme = if now_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        self.snapshot.dark = now_dark;
        self.persist();
        self.invalidate();
    }

    pub fn toggle_dnd(&mut self) {
        self.config.notifications.do_not_disturb = !self.config.notifications.do_not_disturb;
        self.snapshot.dnd = self.config.notifications.do_not_disturb;
        self.persist();
        self.invalidate();
    }

    pub fn toggle_taskbar_position(&mut self) {
        self.config.taskbar.position = match self.config.taskbar.position {
            TaskbarPosition::Bottom => TaskbarPosition::Top,
            TaskbarPosition::Top => TaskbarPosition::Bottom,
        };
        self.snapshot.taskbar_position = self.config.taskbar.position;
        self.persist();
        self.invalidate();
    }

    pub fn launcher_page_delta(&mut self, delta: i32) {
        let per_page = self
            .snapshot
            .columns
            .max(1)
            .saturating_mul(self.snapshot.rows.max(1));
        let results = self.snapshot.launcher.results.len();
        let max_page = if results == 0 {
            0
        } else {
            ((results - 1) / per_page) as i32
        };
        let page = (self.snapshot.launcher.page as i32 + delta).clamp(0, max_page);
        if page != self.snapshot.launcher.page as i32 {
            self.snapshot.launcher.page = page as usize;
            self.snapshot.launcher.selected = 0;
            self.invalidate();
        }
    }

    /// Append typed text to the launcher query and refresh matching.
    pub fn launcher_type(&mut self, text: &str) {
        if !self.snapshot.launcher.open
            || text.is_empty()
            || text.chars().any(char::is_control)
            || self.snapshot.launcher.query.chars().count() >= 128
        {
            return;
        }
        self.snapshot.launcher.query.push_str(text);
        self.recompute_results();
    }

    pub fn launcher_backspace(&mut self) {
        if !self.snapshot.launcher.open {
            return;
        }
        if self.snapshot.launcher.query.pop().is_some() {
            self.recompute_results();
        }
    }

    pub fn launcher_clear(&mut self) {
        if self.snapshot.launcher.open && !self.snapshot.launcher.query.is_empty() {
            self.snapshot.launcher.query.clear();
            self.recompute_results();
        }
    }

    pub fn launcher_move(&mut self, dx: i32, dy: i32) {
        let results = self.snapshot.launcher.results.len();
        if !self.snapshot.launcher.open || results == 0 {
            return;
        }
        let columns = self.snapshot.columns.max(1);
        let page_size = columns.saturating_mul(self.snapshot.rows.max(1));
        let page = self.snapshot.launcher.page.min(results.saturating_sub(1) / page_size);
        let page_start = page * page_size;
        let page_end = (page_start + page_size).min(results);
        let mut index = self
            .snapshot
            .launcher
            .selected
            .clamp(page_start, page_end.saturating_sub(1));
        let local = index - page_start;
        let mut column = (local % columns) as i32;
        let mut row = (local / columns) as i32;
        column = (column + dx).clamp(0, columns as i32 - 1);
        let max_row = ((page_end - page_start).saturating_sub(1) / columns) as i32;
        row = (row + dy).clamp(0, max_row);
        let candidate = page_start + (row * columns as i32 + column) as usize;
        if candidate < page_end {
            index = candidate;
        }
        if index != self.snapshot.launcher.selected {
            self.snapshot.launcher.selected = index;
            self.invalidate();
        }
    }

    /// Return the selected application ID and close the launcher.
    pub fn take_launcher_selection(&mut self) -> Option<String> {
        if !self.snapshot.launcher.open {
            return None;
        }
        let selected = self
            .snapshot
            .launcher
            .results
            .get(self.snapshot.launcher.selected)
            .cloned()?;
        self.close_overlays();
        Some(selected)
    }

    /// Absolute y coordinate of the taskbar within the output.
    pub fn taskbar_y(&self, height: i32) -> i32 {
        let taskbar_height = self.snapshot.taskbar_height.clamp(40, 96);
        match self.snapshot.taskbar_position {
            TaskbarPosition::Top => 0,
            TaskbarPosition::Bottom => (height - taskbar_height).max(0),
        }
    }

    /// Ensure shell buffers match the current output and scene revision.
    pub fn ensure_buffers(&mut self, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        if let Some(buffers) = &self.buffers {
            if buffers.width == width && buffers.height == height && buffers.revision == self.revision {
                return;
            }
        }
        self.refresh_clock();

        let Some(wallpaper) = self
            .ui
            .render_wallpaper(width, height, self.snapshot.dark)
        else {
            warn!("could not allocate shell wallpaper");
            return;
        };
        let Some(taskbar) = self.ui.render_taskbar(&self.snapshot, width) else {
            warn!("could not allocate shell taskbar");
            return;
        };
        let overlay = self.ui.render_overlay(&self.snapshot, width, height);
        let taskbar_y = self.taskbar_y(height);
        let taskbar_hits = taskbar.hits;
        let overlay_hits = overlay.as_ref().map(|frame| frame.hits.clone()).unwrap_or_default();
        let overlay_kind = overlay.as_ref().map(|frame| frame.kind);

        let Some(wallpaper_buffer) = buffer_from_pixmap(&wallpaper) else {
            return;
        };
        let Some(taskbar_buffer) = buffer_from_pixmap(&taskbar.pixmap) else {
            return;
        };
        let overlay_buffer = overlay.and_then(|frame| buffer_from_pixmap(&frame.pixmap));
        self.buffers = Some(ShellBuffers {
            width,
            height,
            wallpaper: wallpaper_buffer,
            taskbar: taskbar_buffer,
            overlay: overlay_buffer,
            taskbar_y,
            taskbar_hits,
            overlay_hits,
            overlay_kind,
            revision: self.revision,
        });
    }

    /// Resolve a click at output coordinates. Taskbar wins over the overlay
    /// because the compositor draws it above the overlay.
    pub fn hit_test(&self, x: f64, y: f64) -> Option<ShellAction> {
        let buffers = self.buffers.as_ref()?;
        let local_y = y - f64::from(buffers.taskbar_y);
        if local_y >= 0.0 {
            if let Some(action) = hit_test(&buffers.taskbar_hits, x, local_y) {
                return Some(action);
            }
        }
        hit_test(&buffers.overlay_hits, x, y)
    }

    /// True when shell chrome owns this point, even if no interactive hit
    /// region was emitted there. Input must not fall through to windows.
    pub fn covers(&self, _x: f64, y: f64) -> bool {
        if self.any_overlay_open() {
            return true;
        }
        let Some(buffers) = &self.buffers else {
            return false;
        };
        let taskbar_height = self.snapshot.taskbar_height.clamp(40, 96);
        y >= f64::from(buffers.taskbar_y)
            && y < f64::from(buffers.taskbar_y + taskbar_height)
    }
}

fn buffer_from_pixmap(pixmap: &Pixmap) -> Option<MemoryRenderBuffer> {
    let width = pixmap.width() as i32;
    let height = pixmap.height() as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(MemoryRenderBuffer::from_slice(
        pixmap.data(),
        // tiny-skia stores premultiplied RGBA bytes.
        Fourcc::Abgr8888,
        (width, height),
        1,
        Transform::Normal,
        None,
    ))
}
