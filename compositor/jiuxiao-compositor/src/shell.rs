//! Shell host: owns the persisted configuration, the application catalog and
//! the software-rendered taskbar/overlay buffers used by the compositor.
//!
//! This module deliberately contains no Wayland protocol state. Window
//! activation, focus and the minimized-window list remain in `JiuXiaoState`.

use crate::{background, taskbar_drag::move_item};
use jiuxiao_core::i18n::{set_language, tr, trf};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    path::PathBuf,
    time::SystemTime,
};

use chrono::{Datelike, Local, Timelike};
use jiuxiao_core::{
    ime::ImeConfig,
    launcher_layout::paginate,
    vietnamese,
    config::{
        load_or_default, save_atomic, ConfigError, JiuXiaoConfig, TaskbarPosition, ThemeMode,
    },
    apps::{fold, ApplicationCatalog, DesktopEntry},
    data_dirs, default_config_path,
    theme::apply_desktop_theme,
};
use jiuxiao_runtime::{ApplicationRuntime, RuntimeEnvironment};
use jiuxiao_ui::{
    components::taskbar::pinned_ids, hit_test, themes::parse_hex, AppView, Flyout, HitRegion, LauncherView, OverlayKind, OverlayPanel,
    PreviewThumbnail, QuickView, ShellAction, ShellSnapshot, ShellUi,
};
use jiuxiao_gfx::Pixmap;
use jiuxiao_system::notifications;
use tracing::{info, warn};

    pub struct ShellBuffers {
        pub width: i32,
        pub height: i32,
        /// Skia GPU-backed surfaces (or CPU fallback pixmaps when the Skia GPU
        /// context is unavailable); the renderer turns them into GL textures.
        pub wallpaper: Pixmap,
        pub taskbar: Pixmap,
        pub taskbar_tint: Pixmap,
        pub overlay: Option<Pixmap>,
    pub taskbar_y: i32,
    /// Top of the cropped overlay band. Overlays never include the taskbar.
    pub overlay_y: i32,
    pub taskbar_hits: Vec<HitRegion>,
    pub overlay_hits: Vec<HitRegion>,
    pub overlay_kind: Option<OverlayKind>,
    /// Rounded panel bounds for the compositor's frosted-glass pass.
    pub overlay_panel: Option<OverlayPanel>,
    pub preview_thumbs: Vec<PreviewThumbnail>,
    pub revision: u64,
}

pub struct ShellHost {
    pub ui: ShellUi,
    pub config: JiuXiaoConfig,
    pub config_path: PathBuf,
    pub runtime: ApplicationRuntime,
    pub snapshot: ShellSnapshot,
    pub buffers: Option<ShellBuffers>,
    revision: u64,
    network_checked: std::time::Instant,
    notice_server: Option<notifications::Server>,
    notice_revision: u64,
    pub popups: Vec<crate::popup::Popup>,
    pub(crate) popup_fonts: jiuxiao_ui::typography::Fonts,
    /// Wayland socket of this session, used to tell its processes apart.
    socket_name: OsString,
    /// Modification time of the configuration this host last read or wrote.
    config_seen: Option<SystemTime>,
    /// Partial scroll distance collected from touchpads.
    launcher_scroll: f64,
    /// Running windows without a desktop entry; listed while they are open.
    transient: HashSet<String>,
    /// Launchpad arrangement and pointer interaction.
    /// Keys as typed, so English names still match while Telex/VNI is on.
    launcher_raw: String,
    pub(crate) launcher_ctl: crate::launcher_ctl::LauncherCtl,
    /// Pointer is holding an auto-hidden taskbar open.
    revealed: bool,
}

/// Export the resolved theme to apps launched from the shell and publish it
/// through the toolkit settings that already-running apps observe.
fn publish_system_theme(dark: bool) {
    std::env::set_var("JIUXIAO_DARK", if dark { "1" } else { "0" });
    std::env::set_var("QT_QPA_PLATFORMTHEME", "gtk3");
    if let Err(error) = apply_desktop_theme(dark) {
        warn!(%error, "could not publish system theme to external applications");
    }
}

/// First-party apps shipped next to the compositor. They appear in the
/// launcher even before their desktop entries are installed system-wide.
const FIRST_PARTY: [(&str, &str, &str); 4] = [
    (
        "org.jiuxiao.files.desktop",
        "jiuxiao-file-manager",
        include_str!("../../../applications/file-manager/org.jiuxiao.files.desktop"),
    ),
    (
        "org.jiuxiao.settings.desktop",
        "jiuxiao-settings",
        include_str!("../../../applications/settings/org.jiuxiao.settings.desktop"),
    ),
    (
        "org.jiuxiao.gallery.desktop",
        "jiuxiao-gallery",
        include_str!("../../../applications/viewer/org.jiuxiao.gallery.desktop"),
    ),
    (
        "org.jiuxiao.music.desktop",
        "jiuxiao-music",
        include_str!("../../../applications/viewer/org.jiuxiao.music.desktop"),
    ),
];

fn discover_catalog() -> ApplicationCatalog {
    let mut entries = ApplicationCatalog::discover().entries().to_vec();
    let bin_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from));
    if let Some(bin_dir) = bin_dir {
        for (id, program, text) in FIRST_PARTY {
            let path = bin_dir.join(program);
            if !path.is_file() || entries.iter().any(|entry| entry.id == id) {
                continue;
            }
            if let Ok(mut entry) = DesktopEntry::parse(id, &path, text) {
                // Quoted so that a build directory containing spaces works.
                let quoted = path
                    .display()
                    .to_string()
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('%', "%%");
                entry.exec = format!("\"{quoted}\"");
                entries.push(entry);
            }
        }
    }
    ApplicationCatalog::from_entries(entries)
}

/// Give first-party apps names in the interface language.
pub(crate) fn display_name(id: &str, name: &str) -> String {
    match id {
        "org.jiuxiao.files.desktop" => tr("文件管理").into(),
        "org.jiuxiao.settings.desktop" => tr("设置").into(),
        "org.jiuxiao.gallery.desktop" => "Thư viện".into(),
        "org.jiuxiao.music.desktop" => "Nhạc".into(),
        _ => name.into(),
    }
}

fn modified_time(path: &std::path::Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn current_user_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "User".into())
}

impl ShellHost {
    pub fn new(socket_name: OsString) -> Self {
        let config_path = default_config_path();
        let (mut config, outcome) = load_or_default(&config_path);
        if let Err(error) = config.validate() {
            warn!(%error, "configuration failed validation; using defaults");
            config = JiuXiaoConfig::default();
        }
        info!(?outcome, path = %config_path.display(), "loaded shell configuration");
        // Before any label is built below.
        set_language(config.appearance.language);

        let runtime = ApplicationRuntime::new(
            discover_catalog(),
            RuntimeEnvironment::for_compositor(socket_name.clone()),
        );
        let apps = runtime
            .catalog()
            .entries()
            .iter()
            .map(|entry| AppView {
                id: entry.id.clone(),
                name: display_name(&entry.id, &entry.name),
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
            time: format!("{:02}:{:02}", if config.session.clock_12h { (now.hour() + 11) % 12 + 1 } else { now.hour() }, now.minute()),
            date: trf("{0}年{1}月{2}日", &[&now.year(), &now.month(), &now.day()]),
            user_name: current_user_name(),
            dark,
            dnd: config.notifications.do_not_disturb,
            accent: parse_hex(&config.appearance.accent, [59, 130, 246]),
            launcher: LauncherView {
                results,
                ..LauncherView::default()
            },
            quick: QuickView::default(),
            power: Default::default(),
            preview: Default::default(),
            columns: config.launcher.columns,
            rows: config.launcher.rows,
            icon_size: config.taskbar.icon_size,
            taskbar_height: config.taskbar.height,
            taskbar_position: config.taskbar.position,
            auto_hide: config.taskbar.auto_hide,
            taskbar_opacity: config.taskbar.opacity,
            battery_present: battery_present(),
            network: crate::network::status(),
            control: Default::default(),
            cc_page: Default::default(),
            show_search: config.taskbar.show_search,
            reduce_motion: config.appearance.reduce_motion,
            text_scale: config.appearance.text_scale,
            hovered_app: None,
            dragged_app: None,
            hover_launcher: false,
            hover_launcher_ring: false,
            hover_search: false,
            hover_task_view: false,
            hover_tray: jiuxiao_ui::TrayHover::None,
            hover_power: Default::default(),
            hover_overflow: false,
            taskbar_overflow_open: false,
            taskbar_overflow_page: 0,
            flyout: None,
            flyout_hover: None,
            input_layout: Default::default(),
            calendar_expanded: false,
            notices: Vec::new(),
            today: (now.year(), now.month(), now.day()),
            battery_percent: battery_percent(),
            osk_shift: false,
            osk_ctrl: false,
            osk_alt: false,
            background_apps: Vec::new(),
        };

        publish_system_theme(dark);
        let config_seen = modified_time(&config_path);
        let mut ui = ShellUi::new(data_dirs());
        ui.set_wallpaper(&config.appearance.wallpaper);
        Self {
            socket_name,
            config_seen,
            launcher_scroll: 0.0,
            ui,
            config,
            config_path,
            runtime,
            snapshot,
            buffers: None,
            revision: 0,
            network_checked: std::time::Instant::now(),
            notice_server: notifications::Server::start()
                .map_err(|error| warn!(%error, "notifications unavailable"))
                .ok(),
            notice_revision: 0,
            popups: Vec::new(),
            popup_fonts: jiuxiao_ui::typography::Fonts::new(),
            launcher_raw: String::new(),
            launcher_ctl: crate::launcher_ctl::LauncherCtl::load(),
            transient: HashSet::new(),
            revealed: false,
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
        self.config_seen = modified_time(&self.config_path);
    }

    /// Apply changes another process (the Settings app) saved to disk. Without
    /// this the next shell toggle would overwrite them with stale values.
    pub fn reload_config_if_changed(&mut self) -> bool {
        let seen = modified_time(&self.config_path);
        if seen.is_none() || seen == self.config_seen {
            return false;
        }
        self.config_seen = seen;
        let (mut config, outcome) = load_or_default(&self.config_path);
        if let Err(error) = config.validate() {
            warn!(%error, ?outcome, "ignoring invalid configuration change");
            return false;
        }
        let dark = config.dark_mode(false);
        if dark != self.snapshot.dark {
            publish_system_theme(dark);
        }
        self.snapshot.dark = dark;
        self.snapshot.dnd = config.notifications.do_not_disturb;
        self.snapshot.accent = parse_hex(&config.appearance.accent, [59, 130, 246]);
        self.snapshot.pinned = config.taskbar.pinned.clone();
        self.snapshot.columns = config.launcher.columns;
        self.snapshot.rows = config.launcher.rows;
        self.snapshot.icon_size = config.taskbar.icon_size;
        self.snapshot.taskbar_height = config.taskbar.height;
        self.snapshot.taskbar_position = config.taskbar.position;
        self.snapshot.auto_hide = config.taskbar.auto_hide;
        self.snapshot.taskbar_opacity = config.taskbar.opacity;
        self.snapshot.show_search = config.taskbar.show_search;
        self.snapshot.reduce_motion = config.appearance.reduce_motion;
        self.snapshot.text_scale = config.appearance.text_scale;
        self.ui.set_wallpaper(&config.appearance.wallpaper);
        if set_language(config.appearance.language) {
            self.relabel();
        }
        self.config = config;
        self.invalidate();
        true
    }

    /// Rebuild the text cached in the snapshot after a language change.
    fn relabel(&mut self) {
        for app in &mut self.snapshot.apps {
            if let Some(entry) = self.runtime.catalog().entries().iter().find(|entry| entry.id == app.id) {
                app.name = display_name(&entry.id, &entry.name);
            }
        }
        let now = Local::now();
        self.snapshot.date = trf("{0}年{1}月{2}日", &[&now.year(), &now.month(), &now.day()]);
    }

    pub fn save_config(&mut self) -> Result<(), ConfigError> {
        save_atomic(&self.config_path, &self.config)
    }

    /// Copy new notifications into the flyout.
    fn refresh_notices(&mut self) -> bool {
        let Some(server) = &self.notice_server else { return false };
        let mut store = server.lock();
        store.do_not_disturb = self.snapshot.dnd;
        // Popups also go away with time, so compare them on every tick.
        let live: Vec<(u32, String, String)> = store.popups(std::time::Instant::now())
            .take(crate::popup::MAX)
            .map(|n| (n.id, format!("{} · {}", n.app, n.title), n.body.clone()))
            .collect();
        let popups_changed = live.len() != self.popups.len()
            || live.iter().zip(&self.popups).any(|(n, p)| n.0 != p.id || n.1 != p.title || n.2 != p.body);
        if popups_changed {
            let (dark, fonts) = (self.snapshot.dark, &self.popup_fonts);
            self.popups = live.into_iter()
                .filter_map(|(id, title, body)| crate::popup::Popup::new(id, title, body, dark, fonts))
                .collect();
        }
        if store.revision == self.notice_revision {
            drop(store);
            if popups_changed {
                self.invalidate();
            }
            return popups_changed;
        }
        self.notice_revision = store.revision;
        self.snapshot.notices = store.items.iter()
            .map(|n| (n.id, format!("{} · {}", n.app, n.title), n.body.clone()))
            .collect();
        drop(store);
        self.invalidate();
        true
    }

    /// There is no screen capture yet; say so instead of doing nothing.
    pub fn screenshot_unavailable(&mut self) {
        if let Some(server) = &self.notice_server {
            server.lock().add(0, "JiuXiao", tr("截屏"), "Chưa hỗ trợ chụp màn hình", &[], -1, std::time::Instant::now());
        }
        self.refresh_notices();
    }

    pub fn open_notice(&mut self, id: u32) {
        if let Some(server) = &self.notice_server {
            server.invoke(id, "default");
        }
        self.refresh_notices();
    }

    pub fn dismiss_notice(&mut self, id: u32) {
        if let Some(server) = &self.notice_server {
            server.dismiss(id);
        }
        self.refresh_notices();
    }

    pub fn clear_notices(&mut self) {
        if let Some(server) = &self.notice_server {
            server.dismiss_all();
        }
        self.refresh_notices();
    }

    /// Refresh the clock text and invalidate only when the visible text changes.
    pub fn refresh_clock(&mut self) -> bool {
        // Cheap file reads, but this runs on every frame.
        let mut network_changed = self.refresh_notices();
        if self.network_checked.elapsed() >= std::time::Duration::from_secs(2) {
            self.network_checked = std::time::Instant::now();
            let network = crate::network::status();
            network_changed = self.snapshot.network != network;
            if network_changed {
                self.snapshot.network = network;
                self.invalidate();
            }
        }
        if let Some(control) = crate::control::latest() {
            if self.snapshot.control != control {
                self.snapshot.control = control;
                self.invalidate();
                network_changed = true;
            }
        }
        let now = Local::now();
        let hour = if self.config.session.clock_12h { (now.hour() + 11) % 12 + 1 } else { now.hour() };
        let time = format!("{:02}:{:02}", hour, now.minute());
        let date = trf("{0}年{1}月{2}日", &[&now.year(), &now.month(), &now.day()]);
        if self.snapshot.time != time || self.snapshot.date != date {
            self.snapshot.today = (now.year(), now.month(), now.day());
            self.snapshot.battery_percent = battery_percent();
            self.snapshot.time = time;
            self.snapshot.date = date;
            self.invalidate();
            true
        } else {
            network_changed
        }
    }

    /// Sync real window state into the taskbar. `running` holds catalog IDs of
    /// open windows; `active` is the catalog ID of the focused window, if any.
    pub fn sync_windows(&mut self, running: &[String], active: Option<&str>) {
        let mut changed = false;
        // A window with no desktop entry still needs a taskbar button,
        // otherwise it cannot be restored once minimized.
        for id in running {
            if !self.snapshot.apps.iter().any(|app| &app.id == id) {
                self.transient.insert(id.clone());
                self.snapshot.apps.push(AppView {
                    id: id.clone(),
                    name: id.clone(),
                    icon: Some(id.clone()),
                    running: 0,
                    active: false,
                });
                changed = true;
            }
        }
        let transient = &mut self.transient;
        self.snapshot.apps.retain(|app| {
            let gone = transient.contains(&app.id) && !running.contains(&app.id);
            if gone {
                transient.remove(&app.id);
                changed = true;
            }
            !gone
        });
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

    pub(crate) fn recompute_results(&mut self) {
        self.publish_layout();
        let query = fold(self.snapshot.launcher.query.trim());
        // Typing searches every app, so it leaves any open folder.
        if !query.is_empty() && self.snapshot.launcher.open_folder.take().is_some() {
            self.snapshot.launcher.rename = None;
        }
        let results = if query.is_empty() {
            self.launcher_raw.clear();
            let mut keys = self.visible_keys();
            keys.retain(|key| !key.starts_with(jiuxiao_core::launcher_layout::BREAK));
            keys
        } else {
            // Ranked catalog matches first, then matches on the shown
            // (translated) name that the desktop entry does not contain.
            let mut found: Vec<String> = self
                .runtime
                .catalog()
                .search(&query)
                .into_iter()
                .map(|entry| entry.id.clone())
                .collect();
            for app in &self.snapshot.apps {
                if !self.transient.contains(&app.id)
                    && !found.contains(&app.id)
                    && fold(&app.name).contains(&query)
                {
                    found.push(app.id.clone());
                }
            }
            let raw = fold(self.launcher_raw.trim());
            if raw != query && !raw.is_empty() {
                for entry in self.runtime.catalog().search(&raw) {
                    if !found.contains(&entry.id) {
                        found.push(entry.id.clone());
                    }
                }
            }
            found
        };
        self.snapshot.launcher.results = results;
        self.snapshot.launcher.selected = 0;
        self.snapshot.launcher.page = 0;
        self.snapshot.launcher.keyboard_nav = false;
        self.invalidate();
    }

    pub(crate) fn installed_ids(&self) -> Vec<String> {
        self.snapshot
            .apps
            .iter()
            .filter(|app| !self.transient.contains(&app.id))
            .map(|app| app.id.clone())
            .collect()
    }

    /// Pick up applications installed or removed since the last scan.
    fn refresh_catalog(&mut self) {
        let stamps: Vec<Option<SystemTime>> = data_dirs()
            .iter()
            .map(|dir| modified_time(&dir.join("applications")))
            .collect();
        if stamps == self.launcher_ctl.stamps {
            return;
        }
        self.launcher_ctl.stamps = stamps;
        self.runtime = ApplicationRuntime::new(
            discover_catalog(),
            RuntimeEnvironment::for_compositor(self.socket_name.clone()),
        );
        let old = std::mem::take(&mut self.snapshot.apps);
        let mut apps: Vec<AppView> = self
            .runtime
            .catalog()
            .entries()
            .iter()
            .map(|entry| {
                let previous = old.iter().find(|app| app.id == entry.id);
                AppView {
                    id: entry.id.clone(),
                    name: display_name(&entry.id, &entry.name),
                    icon: entry.icon.clone(),
                    running: previous.map_or(0, |app| app.running),
                    active: previous.is_some_and(|app| app.active),
                }
            })
            .collect();
        // Keep windows that have no desktop entry.
        let kept: Vec<AppView> = old
            .into_iter()
            .filter(|app| {
                self.transient.contains(&app.id) && !apps.iter().any(|new| new.id == app.id)
            })
            .collect();
        apps.extend(kept);
        self.snapshot.apps = apps;
    }

    pub fn open_launcher(&mut self) {
        self.snapshot.quick.open = false;
        self.snapshot.power.open = false;
        self.snapshot.preview.open = false;
        self.snapshot.taskbar_overflow_open = false;
        self.snapshot.flyout = None;
        self.snapshot.launcher.open = true;
        self.snapshot.launcher.hovered = None;
        self.launcher_scroll = 0.0;
        self.snapshot.launcher.query.clear();
        self.launcher_raw.clear();
        self.snapshot.launcher.selected = 0;
        self.snapshot.launcher.page = 0;
        self.refresh_catalog();
        self.reset_launcher_state();
        self.recompute_results();
    }

    pub fn toggle_quick_settings(&mut self) {
        self.snapshot.cc_page = Default::default();
        let open = !self.snapshot.quick.open;
        self.snapshot.launcher.open = false;
        self.snapshot.power.open = false;
        self.snapshot.preview.open = false;
        self.snapshot.taskbar_overflow_open = false;
        self.snapshot.flyout = None;
        self.snapshot.quick.open = open;
        self.invalidate();
    }

    pub fn close_overlays(&mut self) {
        if self.snapshot.launcher.open
            || self.snapshot.quick.open
            || self.snapshot.power.open
            || self.snapshot.preview.open
            || self.snapshot.taskbar_overflow_open
            || self.snapshot.flyout.is_some()
        {
            self.snapshot.flyout = None;
            self.snapshot.launcher.open = false;
            self.snapshot.quick.open = false;
            self.snapshot.power.open = false;
            self.snapshot.preview.open = false;
            self.snapshot.taskbar_overflow_open = false;
            self.invalidate();
        }
    }

    pub fn any_overlay_open(&self) -> bool {
        self.snapshot.launcher.open
            || self.snapshot.quick.open
            || self.snapshot.power.open
            || self.snapshot.preview.open
            || self.snapshot.taskbar_overflow_open
            || self.modal_flyout_open()
    }

    /// Menus and the calendar own input; the on-screen keyboard does not.
    pub fn modal_flyout_open(&self) -> bool {
        self.snapshot
            .flyout
            .as_ref()
            .is_some_and(|flyout| *flyout != Flyout::Keyboard)
    }

    /// Open a flyout, or close it when the same kind is already showing.
    pub fn toggle_flyout(&mut self, flyout: Flyout) {
        let same = self.snapshot.flyout.as_ref().is_some_and(|current| {
            std::mem::discriminant(current) == std::mem::discriminant(&flyout)
        });
        // Right-clicking another target moves the menu instead of closing it.
        let same = same && !matches!(flyout, Flyout::AppMenu { .. } | Flyout::BarMenu { .. });
        self.close_overlays();
        if !same {
            self.snapshot.flyout = Some(flyout);
            self.snapshot.flyout_hover = None;
        }
        self.invalidate();
    }

    /// Look for applications running without a window.
    pub fn refresh_background_apps(&mut self) {
        let processes = background::session_processes(&self.socket_name);
        let open: Vec<&str> = self
            .snapshot
            .apps
            .iter()
            .filter(|app| app.running > 0)
            .map(|app| app.id.as_str())
            .collect();
        let found: Vec<String> = self
            .runtime
            .catalog()
            .entries()
            .iter()
            .filter(|entry| !entry.no_display && !entry.hidden && !entry.terminal)
            // An open window may carry an app ID the catalog did not resolve.
            .filter(|entry| !open.iter().any(|id| *id == entry.id || entry.matches_app_id(id)))
            .filter(|entry| {
                entry
                    .launch_plan()
                    .is_ok_and(|plan| background::is_running(&plan.program, &processes))
            })
            .map(|entry| entry.id.clone())
            .collect();
        self.snapshot.background_apps = found;
    }

    pub fn is_installed(&self, id: &str) -> bool {
        self.runtime.catalog().get(id).is_some()
    }

    fn store_pins(&mut self, pins: Vec<String>) {
        self.snapshot.pinned = pins.clone();
        self.config.taskbar.pinned = pins;
        self.persist();
        self.invalidate();
    }

    pub fn pin_app(&mut self, id: &str) {
        let mut pins = pinned_ids(&self.snapshot);
        if !pins.iter().any(|pin| pin == id) {
            pins.push(id.to_string());
            self.store_pins(pins);
        }
    }

    pub fn unpin_app(&mut self, id: &str) {
        let mut pins = pinned_ids(&self.snapshot);
        pins.retain(|pin| pin != id);
        if !pins.is_empty() {
            self.store_pins(pins);
        }
    }

    pub fn move_pin(&mut self, id: &str, delta: i32) {
        let mut pins = pinned_ids(&self.snapshot);
        let Some(index) = pins.iter().position(|pin| pin == id) else {
            return;
        };
        let target = (index as i32 + delta).clamp(0, pins.len() as i32 - 1) as usize;
        pins.swap(index, target);
        self.store_pins(pins);
    }

    /// Move the dragged button to where `target` is. Pinned buttons reorder
    /// among themselves, as do open unpinned ones; the groups do not mix.
    pub fn drag_app(&mut self, id: &str, target: &str) {
        let mut pins = pinned_ids(&self.snapshot);
        let from = pins.iter().position(|pin| pin == id);
        let to = pins.iter().position(|pin| pin == target);
        match (from, to) {
            (Some(from), Some(to)) => {
                move_item(&mut pins, from, to);
                self.snapshot.pinned = pins.clone();
                self.config.taskbar.pinned = pins;
            }
            (None, None) => {
                let apps = &mut self.snapshot.apps;
                let from = apps.iter().position(|app| app.id == id);
                let to = apps.iter().position(|app| app.id == target);
                if let (Some(from), Some(to)) = (from, to) {
                    move_item(apps, from, to);
                }
            }
            _ => return,
        }
        self.invalidate();
    }

    /// Save the pin order once, when the button is dropped.
    pub fn finish_app_drag(&mut self) {
        self.persist();
        self.snapshot.hovered_app = None;
        self.snapshot.dragged_app = None;
        self.invalidate();
    }

    pub fn toggle_auto_hide(&mut self) {
        self.config.taskbar.auto_hide = !self.config.taskbar.auto_hide;
        self.snapshot.auto_hide = self.config.taskbar.auto_hide;
        // Stay visible until the pointer leaves.
        self.revealed = true;
        self.persist();
        self.invalidate();
    }

    /// Show an auto-hidden taskbar while the pointer is at its screen edge or
    /// over it.
    pub fn update_reveal(&mut self, y: f64) {
        let Some(height) = self.buffers.as_ref().map(|buffers| f64::from(buffers.height)) else {
            return;
        };
        let bar = f64::from(self.snapshot.taskbar_height.clamp(40, 96));
        let reach = if self.revealed { bar } else { 2.0 };
        let revealed = match self.snapshot.taskbar_position {
            TaskbarPosition::Top => y < reach,
            TaskbarPosition::Bottom => y >= height - reach,
        };
        if revealed != self.revealed {
            self.revealed = revealed;
            if self.snapshot.auto_hide {
                self.invalidate();
            }
        }
    }

    pub fn toggle_search_box(&mut self) {
        self.config.taskbar.show_search = !self.config.taskbar.show_search;
        self.snapshot.show_search = self.config.taskbar.show_search;
        self.persist();
        self.invalidate();
    }

    /// True when a non-preview overlay owns the screen. The preview flyout is
    /// hover-driven and must never appear over the launcher, power menu or
    /// Control Center.
    pub fn other_overlay_open(&self) -> bool {
        self.snapshot.launcher.open
            || self.snapshot.quick.open
            || self.snapshot.power.open
            || self.snapshot.taskbar_overflow_open
            || self.snapshot.flyout.is_some()
    }

    pub fn toggle_power_menu(&mut self) {
        let open = !self.snapshot.power.open;
        self.snapshot.launcher.open = false;
        self.snapshot.quick.open = false;
        self.snapshot.preview.open = false;
        self.snapshot.taskbar_overflow_open = false;
        self.snapshot.flyout = None;
        self.snapshot.power.open = open;
        self.invalidate();
    }

    pub fn toggle_taskbar_overflow(&mut self) {
        let open = !self.snapshot.taskbar_overflow_open;
        self.snapshot.launcher.open = false;
        self.snapshot.quick.open = false;
        self.snapshot.power.open = false;
        self.snapshot.preview.open = false;
        self.snapshot.flyout = None;
        self.snapshot.taskbar_overflow_open = open;
        self.snapshot.taskbar_overflow_page = 0;
        self.invalidate();
    }

    pub fn taskbar_overflow_page_delta(&mut self, delta: i32) {
        if !self.snapshot.taskbar_overflow_open {
            return;
        }
        let width = self.buffers.as_ref().map(|buffers| buffers.width).unwrap_or(1280);
        let total = jiuxiao_ui::components::taskbar_layout(&self.snapshot, width)
            .hidden_apps
            .len();
        let pages = total.max(1).div_ceil(30);
        let page = (self.snapshot.taskbar_overflow_page as i32 + delta)
            .clamp(0, pages.saturating_sub(1) as i32);
        if page as usize != self.snapshot.taskbar_overflow_page {
            self.snapshot.taskbar_overflow_page = page as usize;
            self.invalidate();
        }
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
        publish_system_theme(now_dark);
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

    pub(crate) fn launcher_grid(&self) -> jiuxiao_ui::LauncherGrid {
        let (width, height) = self
            .buffers
            .as_ref()
            .map(|buffers| (buffers.width, buffers.height))
            .unwrap_or((1280, 800));
        jiuxiao_ui::launcher_grid(
            width,
            height,
            self.snapshot.taskbar_height,
            self.snapshot.columns,
            self.snapshot.rows,
            self.snapshot.text_scale,
        )
    }

    /// Pages of what is on screen: home pages, search results or a folder.
    pub(crate) fn launcher_pages(&self) -> Vec<Vec<String>> {
        let view = &self.snapshot.launcher;
        let home = view.query.trim().is_empty() && view.open_folder.is_none();
        let keys = if home { &view.root_order } else { &view.results };
        paginate(keys.iter().map(String::as_str), self.per_page())
    }

    /// Index in the results of the first item on `page`.
    pub(crate) fn page_start(&self, page: usize) -> usize {
        let before: usize = self.launcher_pages().iter().take(page).map(Vec::len).sum();
        before.min(self.snapshot.launcher.results.len().saturating_sub(1))
    }

    pub fn launcher_page_delta(&mut self, delta: i32) {
        let view = &self.snapshot.launcher;
        // A drag on the home grid may also go to one new, blank page.
        let extra = view.drag.is_some() && view.open_folder.is_none() && view.query.is_empty();
        let max_page = (self.launcher_pages().len() + usize::from(extra)).saturating_sub(1) as i32;
        let current = (self.snapshot.launcher.page as i32).min(max_page);
        let page = (current + delta).clamp(0, max_page) as usize;
        if page != self.snapshot.launcher.page {
            self.snapshot.launcher.page = page;
            // The selection is an index into all results, not into the page.
            self.snapshot.launcher.selected = self.page_start(page);
            self.invalidate();
        }
    }

    /// Turn wheel or touchpad movement into page turns. One wheel notch is 15.
    pub fn launcher_scroll(&mut self, amount: f64) {
        self.launcher_scroll += amount;
        if self.launcher_scroll.abs() >= 15.0 {
            let delta = if self.launcher_scroll > 0.0 { 1 } else { -1 };
            self.launcher_scroll = 0.0;
            self.launcher_page_delta(delta);
        }
    }

    /// Append typed text to the launcher query and refresh matching.
    pub fn launcher_type(&mut self, text: &str, ime: &ImeConfig) {
        if !self.snapshot.launcher.open
            || text.is_empty()
            || text.chars().any(char::is_control)
            || self.snapshot.launcher.query.chars().count() >= 128
        {
            return;
        }
        self.launcher_raw.push_str(text);
        for ch in text.chars() {
            vietnamese::type_char(&mut self.snapshot.launcher.query, ch, ime);
        }
        self.recompute_results();
    }

    pub fn launcher_backspace(&mut self) {
        if !self.snapshot.launcher.open {
            return;
        }
        if self.snapshot.launcher.query.pop().is_some() {
            self.launcher_raw = self.snapshot.launcher.query.clone();
            self.recompute_results();
        }
    }

    pub fn launcher_clear(&mut self) {
        if self.snapshot.launcher.open && !self.snapshot.launcher.query.is_empty() {
            self.snapshot.launcher.query.clear();
            self.launcher_raw.clear();
            self.recompute_results();
        }
    }

    pub fn launcher_move(&mut self, dx: i32, dy: i32) {
        let results = self.snapshot.launcher.results.len();
        if !self.snapshot.launcher.open || results == 0 {
            return;
        }
        let grid = self.launcher_grid();
        // The first arrow press only reveals the highlight.
        let visible = self.snapshot.launcher.keyboard_nav
            || !self.snapshot.launcher.query.is_empty();
        self.snapshot.launcher.keyboard_nav = true;
        if visible {
            let columns = if self.snapshot.launcher.open_folder.is_some() { 4 } else { grid.columns };
            let step = i64::from(dx) + i64::from(dy) * columns as i64;
            let current = self.snapshot.launcher.selected.min(results - 1) as i64;
            let index = (current + step).clamp(0, results as i64 - 1) as usize;
            self.snapshot.launcher.selected = index;
            let mut end = 0;
            self.snapshot.launcher.page = self
                .launcher_pages()
                .iter()
                .position(|page| {
                    end += page.len();
                    index < end
                })
                .unwrap_or(0);
        }
        self.invalidate();
    }

    /// Action for Enter: launch the selected app or open the selected folder.
    pub fn take_launcher_selection(&mut self) -> Option<ShellAction> {
        let view = &self.snapshot.launcher;
        if !view.open {
            return None;
        }
        let key = view.results.get(view.selected)?.clone();
        if view.folders.iter().any(|folder| folder.id == key) {
            return Some(ShellAction::OpenFolder(key));
        }
        self.close_overlays();
        Some(ShellAction::LaunchApp(key))
    }

    /// Absolute y coordinate of the taskbar within the output.
    pub fn taskbar_y(&self, height: i32) -> i32 {
        let taskbar_height = self.snapshot.taskbar_height.clamp(40, 96);
        // A hidden bar sits just outside the output.
        let hidden = self.snapshot.auto_hide && !self.revealed && !self.any_overlay_open()
            && self.snapshot.flyout.is_none();
        match self.snapshot.taskbar_position {
            TaskbarPosition::Top if hidden => -taskbar_height,
            TaskbarPosition::Top => 0,
            TaskbarPosition::Bottom if hidden => height,
            TaskbarPosition::Bottom => (height - taskbar_height).max(0),
        }
    }

    /// Render the Task View layer drawn above the live thumbnails.
    pub fn task_view_pixmap(
        &mut self,
        items: &[jiuxiao_ui::TaskViewItem],
        cards: &[jiuxiao_ui::TaskViewCard],
        width: i32,
        height: i32,
    ) -> Option<Pixmap> {
        let dark = self.snapshot.dark;
        self.ui.render_task_view(items, cards, width, height, dark)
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
        let overlay_y = match self.snapshot.taskbar_position {
            jiuxiao_core::config::TaskbarPosition::Top => {
                self.snapshot.taskbar_height.clamp(40, 96)
            }
            jiuxiao_core::config::TaskbarPosition::Bottom => 0,
        };
        let taskbar_hits = taskbar.hits;
        let overlay_hits = overlay.as_ref().map(|frame| frame.hits.clone()).unwrap_or_default();
        let overlay_kind = overlay.as_ref().map(|frame| frame.kind);
        let overlay_panel = overlay.as_ref().and_then(|frame| frame.panel);
        let preview_thumbs = overlay
            .as_ref()
            .map(|frame| frame.preview_thumbs.clone())
            .unwrap_or_default();

        let overlay = overlay.map(|frame| frame.pixmap);
        self.buffers = Some(ShellBuffers {
            width,
            height,
            wallpaper,
            taskbar: taskbar.pixmap,
            taskbar_tint: taskbar.glass_tint,
            overlay,
            taskbar_y,
            overlay_y,
            taskbar_hits,
            overlay_hits,
            overlay_kind,
            overlay_panel,
            preview_thumbs,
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

    /// Horizontal centre of the control under the point.
    pub fn hit_center_x(&self, x: f64, y: f64) -> Option<f64> {
        let buffers = self.buffers.as_ref()?;
        let local_y = y - f64::from(buffers.taskbar_y);
        let taskbar = buffers.taskbar_hits.iter().rev().find(|hit| local_y >= 0.0 && hit.contains(x, local_y));
        taskbar
            .or_else(|| buffers.overlay_hits.iter().rev().find(|hit| hit.contains(x, y)))
            .map(|hit| f64::from(hit.x) + f64::from(hit.width) * 0.5)
    }

    /// True when nothing clickable sits on the taskbar at this column. Probes
    /// the middle of the bar, so the thin strips above and below a button
    /// count as part of that button.
    pub fn taskbar_blank(&self, x: f64) -> bool {
        self.buffers.as_ref().is_some_and(|buffers| {
            let middle = f64::from(self.snapshot.taskbar_height.clamp(40, 96)) * 0.5;
            matches!(
                hit_test(&buffers.taskbar_hits, x, middle),
                None | Some(ShellAction::Consume)
            )
        })
    }

    /// True when the point lies on the taskbar strip itself.
    pub fn on_taskbar(&self, y: f64) -> bool {
        self.buffers.as_ref().is_some_and(|buffers| {
            let height = self.snapshot.taskbar_height.clamp(40, 96);
            y >= f64::from(buffers.taskbar_y) && y < f64::from(buffers.taskbar_y + height)
        })
    }

    /// True when shell chrome owns this point, even if no interactive hit
    /// region was emitted there. Input must not fall through to windows.
    pub fn covers(&self, x: f64, y: f64) -> bool {
        if self.any_overlay_open() {
            return true;
        }
        let Some(buffers) = &self.buffers else {
            return false;
        };
        let taskbar_height = self.snapshot.taskbar_height.clamp(40, 96);
        let on_bar = y >= f64::from(buffers.taskbar_y)
            && y < f64::from(buffers.taskbar_y + taskbar_height);
        on_bar
            || (self.snapshot.flyout == Some(Flyout::Keyboard)
                && hit_test(&buffers.overlay_hits, x, y).is_some())
    }
}

fn battery_percent() -> Option<u8> {
    fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .find_map(|entry| {
            fs::read_to_string(entry.path().join("capacity"))
                .ok()?
                .trim()
                .parse()
                .ok()
        })
}

/// Probe the kernel's power-supply class instead of showing a battery glyph
/// unconditionally. A laptop with a battery reports `Type: Battery`; desktops
/// and most VMs report only AC or have no power-supply entries at all.
fn battery_present() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    entries.flatten().any(|entry| {
        fs::read_to_string(entry.path().join("type"))
            .is_ok_and(|kind| kind.trim().eq_ignore_ascii_case("Battery"))
    })
}
