//! Shell scenes: taskbar, launcher, quick settings, and wallpaper.
//!
//! `ShellUi` produces premultiplied RGBA pixmaps. The compositor uploads these
//! as GPU textures; this crate never talks to Wayland or captures the screen.

use jiuxiao_core::i18n::{tr, trf};
use std::{cell::RefCell, collections::HashMap};

use jiuxiao_core::config::TaskbarPosition;
use tiny_skia::{Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    controls::{icons::IconCache, paint},
    symbols::{self, Symbol},
    themes::{palette, rgba},
    typography::{FontWeight, Fonts, TextAlign},
};

use super::flyouts::{self, Flyout, InputLayout};
use super::taskbar::{self, SystemIcon};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    OpenLauncher,
    /// The decorative ring at the left edge of the taskbar.
    OpenLauncherRing,
    /// The circular button at the left edge of the taskbar.
    OpenPowerMenu,
    /// The taskbar search affordance.
    FocusSearch,
    /// The Task View button after Launchpad.
    OpenTaskView,
    ActivateApp(String),
    LaunchApp(String),
    OpenQuickSettings,
    /// The chevron that expands the system tray.
    OpenTrayChevron,
    /// The input-language indicator ("中").
    OpenTrayIme,
    /// The on-screen keyboard indicator.
    OpenTrayKeyboard,
    /// The grouped speaker, Wi-Fi and battery indicators.
    OpenTrayStatus,
    /// The clock and date in the tray.
    OpenTrayClock,
    /// The user avatar in the tray.
    OpenTrayProfile,
    PowerOff,
    Reboot,
    Sleep,
    LockScreen,
    OpenTaskManager,
    OpenSettings,
    OpenProfile,
    /// Click on a taskbar window-preview card; the payload is the card index.
    PreviewCard(usize),
    /// Click on the close button of a taskbar window-preview card.
    PreviewClose(usize),
    CloseOverlay,
    ToggleDarkMode,
    ToggleDoNotDisturb,
    ToggleTaskbarPosition,
    ToggleTaskbarOverflow,
    TaskbarOverflowPage(i32),
    ClearSearch,
    OpenNewWindow(String),
    PinApp(String),
    UnpinApp(String),
    /// Move a pinned app left (-1) or right (+1).
    MovePin(String, i32),
    MinimizeApp(String),
    CloseApp(String),
    ShowDesktop,
    ToggleSearchBox,
    ToggleAutoHide,
    SelectInputLayout(InputLayout),
    OpenImeSettings,
    /// Step the calendar by months; 0 returns to today.
    CalendarMonth(i32),
    /// Expand or collapse the calendar with the arrow on the date bar.
    ToggleCalendar,
    OskKey(u32),
    OskShift,
    OskCtrl,
    OskAlt,
    LauncherPage(i32),
    /// Click landed on a non-interactive part of a shell surface.
    Consume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayHover {
    #[default]
    None,
    Chevron,
    Ime,
    Keyboard,
    Status,
    Clock,
    Bell,
    Avatar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitRegion {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub action: ShellAction,
}

impl HitRegion {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// Resolve the topmost action at a point. Later regions take precedence.
pub fn hit_test(regions: &[HitRegion], x: f64, y: f64) -> Option<ShellAction> {
    regions
        .iter()
        .rev()
        .find(|region| region.contains(x, y))
        .map(|region| region.action.clone())
}

#[derive(Debug, Clone)]
pub struct AppView {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub running: usize,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct LauncherView {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub page: usize,
    /// Set once the arrow keys move the selection, so the highlight only shows
    /// for keyboard users (or while a query is being typed).
    pub keyboard_nav: bool,
    /// Application under the pointer. Kept apart from the taskbar hover.
    pub hovered: Option<String>,
    /// Ordered application IDs for the current query.
    pub results: Vec<String>,
}

impl Default for LauncherView {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            selected: 0,
            page: 0,
            keyboard_nav: false,
            hovered: None,
            results: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QuickView {
    pub open: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PowerView {
    pub open: bool,
}

/// One window in the taskbar preview flyout. `aspect` is the full window
/// width/height ratio, including a compositor-drawn titlebar when present.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewCard {
    pub title: String,
    pub aspect: f32,
    pub active: bool,
    pub minimized: bool,
}

/// Content of the taskbar window-preview flyout. The compositor fills this
/// from live toplevels; the UI crate only lays out and paints the chrome.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowPreviewView {
    pub open: bool,
    pub app_id: String,
    pub app_name: String,
    pub icon: Option<String>,
    pub cards: Vec<PreviewCard>,
    pub hover_card: Option<usize>,
    pub hover_close: Option<usize>,
}

/// Rectangle where the compositor draws a live window thumbnail. The card
/// chrome around it stays transparent so the GPU thumbnail and frosted glass
/// remain visible underneath.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewThumbnail {
    pub card: usize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub card_x: i32,
    pub card_y: i32,
    pub card_width: i32,
    pub card_height: i32,
    pub card_radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerHover {
    #[default]
    None,
    Settings,
    PowerOff,
    Reboot,
    Sleep,
    LockScreen,
    TaskManager,
    Profile,
}

fn power_hover_for(action: &ShellAction) -> PowerHover {
    match action {
        ShellAction::OpenSettings => PowerHover::Settings,
        ShellAction::PowerOff => PowerHover::PowerOff,
        ShellAction::Reboot => PowerHover::Reboot,
        ShellAction::Sleep => PowerHover::Sleep,
        ShellAction::LockScreen => PowerHover::LockScreen,
        ShellAction::OpenTaskManager => PowerHover::TaskManager,
        ShellAction::OpenProfile => PowerHover::Profile,
        _ => PowerHover::None,
    }
}

#[derive(Debug, Clone)]
pub struct ShellSnapshot {
    pub apps: Vec<AppView>,
    pub pinned: Vec<String>,
    pub active_app: Option<String>,
    pub time: String,
    pub date: String,
    pub user_name: String,
    pub dark: bool,
    pub dnd: bool,
    pub accent: [u8; 3],
    pub launcher: LauncherView,
    pub quick: QuickView,
    pub power: PowerView,
    pub columns: usize,
    pub rows: usize,
    pub icon_size: i32,
    pub taskbar_height: i32,
    pub taskbar_position: TaskbarPosition,
    pub auto_hide: bool,
    pub taskbar_opacity: f32,
    /// True only when the host machine actually exposes a battery. Desktop
    /// machines and VMs without one must not show a battery tray glyph.
    pub battery_present: bool,
    pub show_search: bool,
    pub reduce_motion: bool,
    pub text_scale: f32,
    pub hovered_app: Option<String>,
    pub hover_launcher: bool,
    pub hover_launcher_ring: bool,
    pub hover_search: bool,
    pub hover_task_view: bool,
    pub hover_tray: TrayHover,
    pub hover_power: PowerHover,
    pub hover_overflow: bool,
    pub taskbar_overflow_open: bool,
    pub taskbar_overflow_page: usize,
    pub preview: WindowPreviewView,
    pub flyout: Option<Flyout>,
    /// Flyout control under the pointer.
    pub flyout_hover: Option<ShellAction>,
    pub input_layout: InputLayout,
    pub calendar_expanded: bool,
    /// Year, month, day.
    pub today: (i32, u32, u32),
    pub battery_percent: Option<u8>,
    pub osk_shift: bool,
    pub osk_ctrl: bool,
    pub osk_alt: bool,
    /// IDs of applications running without a window, for the tray chevron.
    pub background_apps: Vec<String>,
}

impl ShellSnapshot {
    /// Explicit sample data for visual previews and tests. Runtime snapshots
    /// are built from the live catalog and compositor window state.
    pub fn sample(dark: bool) -> Self {
        let names = [
            ("files", "Files", "folder"),
            ("browser", "Browser", "compass"),
            ("notes", "Notes", "note"),
            ("calendar", "Calendar", "calendar"),
            ("music", "Music", "music"),
            ("photos", "Photos", "image"),
            ("terminal", "Terminal", "terminal"),
            ("settings", "Settings", "settings"),
            ("editor", "Text Editor", "editor"),
            ("weather", "Weather", "weather"),
            ("clock", "Clock", "clock"),
            ("calculator", "Calculator", "calculator"),
        ];
        let apps = names
            .iter()
            .enumerate()
            .map(|(index, (id, name, icon))| AppView {
                id: format!("org.jiuxiao.{id}.desktop"),
                name: (*name).into(),
                icon: Some(format!("jiuxiao-{icon}")),
                running: usize::from(index == 0 || index == 1 || index == 8),
                active: index == 1,
            })
            .collect::<Vec<_>>();
        let results = apps.iter().map(|app| app.id.clone()).collect();
        Self {
            apps,
            pinned: [
                "files", "browser", "notes", "calendar", "music", "settings",
            ]
            .iter()
            .map(|id| format!("org.jiuxiao.{id}.desktop"))
            .collect(),
            active_app: Some("org.jiuxiao.browser.desktop".into()),
            time: "15:18".into(),
            date: "5月19日".into(),
            user_name: "SYStudy".into(),
            dark,
            dnd: false,
            accent: [59, 130, 246],
            launcher: LauncherView {
                results,
                ..LauncherView::default()
            },
            quick: QuickView::default(),
            power: PowerView::default(),
            columns: 8,
            rows: 5,
            icon_size: 40,
            taskbar_height: 64,
            taskbar_position: TaskbarPosition::Bottom,
            auto_hide: false,
            taskbar_opacity: 0.92,
            battery_present: true,
            show_search: true,
            reduce_motion: false,
            text_scale: 1.0,
            hovered_app: None,
            hover_launcher: false,
            hover_launcher_ring: false,
            hover_search: false,
            hover_task_view: false,
            hover_tray: TrayHover::None,
            hover_power: PowerHover::None,
            hover_overflow: false,
            taskbar_overflow_open: false,
            taskbar_overflow_page: 0,
            preview: WindowPreviewView::default(),
            flyout: None,
            flyout_hover: None,
            input_layout: InputLayout::English,
            calendar_expanded: false,
            today: (2026, 5, 19),
            battery_percent: Some(80),
            osk_shift: false,
            osk_ctrl: false,
            osk_alt: false,
            background_apps: Vec::new(),
        }
    }

    pub(super) fn app(&self, id: &str) -> Option<&AppView> {
        self.apps.iter().find(|app| app.id == id)
    }
}

pub struct TaskbarFrame {
    pub pixmap: Pixmap,
    /// Translucent tint that the compositor blends over a GPU-blurred copy of
    /// the scene behind the taskbar.
    pub glass_tint: Pixmap,
    pub hits: Vec<HitRegion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Launcher,
    QuickSettings,
    PowerMenu,
    TaskbarOverflow,
    WindowPreview,
    Flyout,
}

pub struct OverlayFrame {
    pub pixmap: Pixmap,
    pub hits: Vec<HitRegion>,
    pub kind: OverlayKind,
    /// Opaque rounded panel bounds for the compositor's frosted-glass pass.
    /// Launchers and overflow panels are drawn by the software renderer and
    /// leave this as `None`.
    pub panel: Option<OverlayPanel>,
    pub preview_thumbs: Vec<PreviewThumbnail>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayPanel {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

pub struct ShellUi {
    pub(super) fonts: Fonts,
    pub(super) icons: IconCache,
    taskbar_art: HashMap<SystemIcon, Pixmap>,
    /// `""` is the bundled artwork, [`GRADIENT_WALLPAPER`] the generated
    /// gradient, anything else a PNG path.
    wallpaper: String,
    /// Last decoded and scaled picture: the shell re-renders on every hover.
    wallpaper_cache: RefCell<Option<(String, i32, i32, Pixmap)>>,
}

/// Configuration value selecting the generated gradient wallpaper.
pub const GRADIENT_WALLPAPER: &str = "gradient";
const DEFAULT_WALLPAPER: &[u8] = include_bytes!("../../../../assets/wallpapers/default.png");

/// Decode and centre-crop a picture so that it covers `width` x `height`.
fn cover_picture(bytes: &[u8], width: u32, height: u32) -> Option<Pixmap> {
    let rgba = image::load_from_memory(bytes)
        .ok()?
        .resize_to_fill(width, height, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let mut data = rgba.into_raw();
    for pixel in data.chunks_exact_mut(4) {
        // The wallpaper is the bottom layer and must stay opaque.
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(width, height)?)
}

impl ShellUi {
    pub fn new(data_dirs: Vec<std::path::PathBuf>) -> Self {
        Self {
            fonts: Fonts::new(),
            icons: IconCache::new(data_dirs),
            taskbar_art: HashMap::new(),
            wallpaper: String::new(),
            wallpaper_cache: RefCell::new(None),
        }
    }

    /// Select the wallpaper from the `appearance.wallpaper` setting.
    pub fn set_wallpaper(&mut self, setting: &str) {
        if self.wallpaper != setting {
            self.wallpaper = setting.to_string();
            *self.wallpaper_cache.get_mut() = None;
        }
    }

    fn picture_wallpaper(&self, width: i32, height: i32) -> Option<Pixmap> {
        if self.wallpaper == GRADIENT_WALLPAPER {
            return None;
        }
        if let Some((setting, w, h, pixmap)) = self.wallpaper_cache.borrow().as_ref() {
            if *setting == self.wallpaper && (*w, *h) == (width, height) {
                return Some(pixmap.clone());
            }
        }
        let (w, h) = (width.max(1) as u32, height.max(1) as u32);
        // An unreadable custom file falls back to the bundled picture.
        let custom = (!self.wallpaper.is_empty())
            .then(|| std::fs::read(&self.wallpaper).ok())
            .flatten()
            .and_then(|bytes| cover_picture(&bytes, w, h));
        let pixmap = custom.or_else(|| cover_picture(DEFAULT_WALLPAPER, w, h))?;
        *self.wallpaper_cache.borrow_mut() =
            Some((self.wallpaper.clone(), width, height, pixmap.clone()));
        Some(pixmap)
    }

    /// The desktop background. Dark mode dims the picture slightly.
    pub fn render_wallpaper(&self, width: i32, height: i32, dark: bool) -> Option<Pixmap> {
        // Pictures are shown untouched in both light and dark mode.
        if let Some(picture) = self.picture_wallpaper(width, height) {
            return Some(picture);
        }
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        let (top, bottom) = if dark {
            ([8, 15, 32], [17, 24, 52])
        } else {
            ([225, 234, 249], [244, 235, 233])
        };
        let base = paint::linear_shader(
            0.0,
            0.0,
            w * 0.35,
            h,
            vec![(0.0, rgba(top, 255)), (1.0, rgba(bottom, 255))],
        )?;
        let mut paint = Paint::default();
        paint.shader = base;
        pixmap.fill_rect(
            Rect::from_xywh(0.0, 0.0, w, h)?,
            &paint,
            Transform::identity(),
            None,
        );

        let blobs: [([u8; 3], f32, f32, f32, u8); 5] = if dark {
            [
                ([38, 108, 190], 0.22, 0.30, 0.46, 112),
                ([80, 63, 182], 0.78, 0.20, 0.42, 92),
                ([20, 146, 160], 0.58, 0.80, 0.44, 80),
                ([210, 124, 58], 0.14, 0.84, 0.30, 54),
                ([112, 82, 220], 0.94, 0.68, 0.28, 58),
            ]
        } else {
            [
                ([92, 142, 240], 0.20, 0.28, 0.44, 92),
                ([164, 133, 238], 0.82, 0.22, 0.42, 82),
                ([244, 171, 120], 0.14, 0.82, 0.34, 94),
                ([108, 190, 218], 0.74, 0.78, 0.38, 72),
                ([250, 208, 152], 0.48, 0.52, 0.30, 50),
            ]
        };
        for (color, cx, cy, radius, alpha) in blobs {
            let Some(shader) = paint::radial_shader(
                w * cx,
                h * cy,
                w.max(h) * radius,
                vec![
                    (0.0, rgba(color, alpha)),
                    (0.55, rgba(color, alpha / 3)),
                    (1.0, rgba(color, 0)),
                ],
            ) else {
                continue;
            };
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h)?,
                &paint,
                Transform::identity(),
                None,
            );
        }

        // A thin low-contrast sheen at the top adds depth without competing
        // with window content.
        if let Some(shader) = paint::linear_shader(
            0.0,
            0.0,
            0.0,
            h * 0.45,
            vec![
                (0.0, rgba([255, 255, 255], if dark { 10 } else { 46 })),
                (1.0, rgba([255, 255, 255], 0)),
            ],
        ) {
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h * 0.45)?,
                &paint,
                Transform::identity(),
                None,
            );
        }
        Some(pixmap)
    }

    /// Render the taskbar strip at logical size `width x snapshot.taskbar_height`.
    pub fn render_taskbar(&mut self, snapshot: &ShellSnapshot, width: i32) -> Option<TaskbarFrame> {
        taskbar::render_taskbar(
            snapshot,
            width,
            &self.fonts,
            &mut self.icons,
            &mut self.taskbar_art,
        )
    }

    /// Render a full-output transparent overlay above windows. The taskbar is
    /// layered above this overlay by the compositor, so it stays reachable.
    pub fn render_overlay(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let frame = if snapshot.launcher.open {
            self.render_launcher(snapshot, width, height)
        } else if snapshot.quick.open {
            self.render_quick_settings(snapshot, width, height)
        } else if snapshot.flyout.is_some() {
            flyouts::render_flyout(snapshot, width, height, &self.fonts, &mut self.icons)
        } else if snapshot.power.open {
            self.render_power_menu(snapshot, width, height)
        } else if snapshot.taskbar_overflow_open {
            taskbar::render_overflow_overlay(
                snapshot,
                width,
                height,
                &self.fonts,
                &mut self.icons,
            )
        } else if snapshot.preview.open {
            self.render_window_preview(snapshot, width, height)
        } else {
            None
        }?;

        // The taskbar owns its strip. Crop both the overlay pixels and its hit
        // regions so a full-output launcher scrim or quick-settings backdrop
        // can never paint over (or steal input from) the taskbar.
        let taskbar_height = snapshot.taskbar_height.clamp(40, 96);
        let band_height = (height - taskbar_height).max(1);
        let band_y = match snapshot.taskbar_position {
            TaskbarPosition::Top => taskbar_height.min((height - 1).max(0)),
            TaskbarPosition::Bottom => 0,
        };
        if band_y == 0 && frame.pixmap.height() as i32 == band_height {
            return Some(frame);
        }
        let rect =
            tiny_skia::IntRect::from_xywh(0, band_y, width.max(1) as u32, band_height as u32)?;
        let pixmap = frame.pixmap.clone_rect(rect)?;
        let band_bottom = band_y + band_height;
        let hits = frame
            .hits
            .into_iter()
            .filter_map(|hit| {
                let top = hit.y.max(band_y);
                let bottom = (hit.y + hit.height).min(band_bottom);
                (bottom > top).then_some(HitRegion {
                    x: hit.x,
                    y: top,
                    width: hit.width,
                    height: bottom - top,
                    action: hit.action,
                })
            })
            .collect();
        Some(OverlayFrame {
            pixmap,
            hits,
            kind: frame.kind,
            panel: frame.panel,
            preview_thumbs: frame.preview_thumbs,
        })
    }

    /// Compact HarmonyOS-style window cards anchored above the hovered app
    /// icon. The card body stays transparent: the compositor draws frosted
    /// glass and the live toplevel thumbnail behind this chrome pixmap.
    fn render_window_preview(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let preview = &snapshot.preview;
        if !preview.open || preview.cards.is_empty() {
            return None;
        }
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let h = height as f32;
        let dark = snapshot.dark;
        let palette = palette(dark, snapshot.accent);
        let scale = snapshot.text_scale.clamp(0.75, 1.5);
        let bar_gap = 10.0 * scale;
        let card_gap = 12.0 * scale;
        let padding = 10.0 * scale;
        let header_h = 36.0 * scale;
        let radius = 16.0 * scale;
        let thumb_radius = 8.0 * scale;
        let close_size = 26.0 * scale;
        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];
        let mut thumbs = Vec::new();

        let taskbar_height = snapshot.taskbar_height.clamp(40, 96) as f32;
        let count = preview.cards.len();
        let available = (w - 24.0).max(120.0);
        let mut card_w = 248.0 * scale;
        let total_width = |card_width: f32| {
            count as f32 * card_width + (count.saturating_sub(1)) as f32 * card_gap
        };
        if total_width(card_w) > available {
            card_w = ((available - (count.saturating_sub(1)) as f32 * card_gap) / count as f32)
                .max(120.0);
        }
        let row_width = total_width(card_w);
        let icon_cx = taskbar::app_icon_center(snapshot, width, &preview.app_id).unwrap_or(w * 0.5);
        let row_left = (icon_cx - row_width * 0.5).clamp(12.0, (w - 12.0 - row_width).max(12.0));
        let bar_top = match snapshot.taskbar_position {
            TaskbarPosition::Bottom => h - taskbar_height,
            TaskbarPosition::Top => 0.0,
        };
        let row_bottom = match snapshot.taskbar_position {
            TaskbarPosition::Bottom => bar_top - bar_gap,
            TaskbarPosition::Top => bar_top + taskbar_height + bar_gap,
        };
        let thumb_w = (card_w - padding * 2.0).max(40.0);

        // Each card keeps the full window aspect. Very tall windows are
        // fitted inside a capped thumbnail region; very wide windows keep
        // their full width and are vertically centred in the same region.
        let mut regions = Vec::with_capacity(count);
        for card in &preview.cards {
            let aspect = if card.aspect.is_finite() && card.aspect > 0.1 {
                card.aspect.clamp(0.4, 4.0)
            } else {
                16.0 / 10.0
            };
            let region_h = (thumb_w / aspect).clamp(96.0 * scale, 190.0 * scale);
            regions.push(region_h);
        }

        let mut cursor_x = row_left;
        for (index, card) in preview.cards.iter().enumerate() {
            let region_h = regions[index];
            let card_h = header_h + region_h + padding;
            let card_x = cursor_x;
            let card_y = match snapshot.taskbar_position {
                TaskbarPosition::Bottom => row_bottom - card_h,
                TaskbarPosition::Top => row_bottom,
            };
            cursor_x += card_w + card_gap;

            if preview.hover_card == Some(index) && preview.hover_close != Some(index) {
                paint::stroke_rounded_rect(
                    &mut pixmap,
                    card_x,
                    card_y,
                    card_w,
                    card_h,
                    radius,
                    rgba([255, 255, 255], 150),
                    1.5 * scale,
                );
            } else {
                paint::stroke_rounded_rect(
                    &mut pixmap,
                    card_x,
                    card_y,
                    card_w,
                    card_h,
                    radius,
                    rgba([255, 255, 255], if dark { 70 } else { 120 }),
                    1.0,
                );
            }

            let icon_px = (20.0 * scale).round().max(12.0) as u32;
            let icon = self.icons.get(
                preview.icon.as_deref(),
                &preview.app_name,
                icon_px,
                &self.fonts,
            );
            let icon_x = card_x + padding;
            let icon_y = card_y + (header_h - icon_px as f32) * 0.5;
            pixmap.draw_pixmap(
                icon_x.round() as i32,
                icon_y.round() as i32,
                icon.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );

            let close_x = card_x + card_w - padding - close_size;
            let close_y = card_y + (header_h - close_size) * 0.5;
            if preview.hover_close == Some(index) {
                paint::fill_rounded_rect(
                    &mut pixmap,
                    close_x,
                    close_y,
                    close_size,
                    close_size,
                    close_size * 0.5,
                    rgba([255, 255, 255], if dark { 46 } else { 126 }),
                );
            }
            symbols::draw(
                &mut pixmap,
                Symbol::Close,
                close_x + close_size * 0.5,
                close_y + close_size * 0.5,
                13.0 * scale,
                if dark {
                    rgba([255, 255, 255], 210)
                } else {
                    rgba([42, 46, 56], 210)
                },
                &self.fonts,
            );

            let title_x = card_x + padding + icon_px as f32 + 8.0 * scale;
            let title_max = (close_x - 6.0 * scale - title_x).max(20.0);
            let title = self.fonts.fit(
                FontWeight::Medium,
                &card.title,
                13.5 * scale,
                title_max,
            );
            self.fonts.draw_centered(
                &mut pixmap,
                FontWeight::Medium,
                &title,
                title_x,
                card_y + header_h * 0.5,
                13.5 * scale,
                palette.text,
                TextAlign::Left,
            );

            let aspect = if card.aspect.is_finite() && card.aspect > 0.1 {
                card.aspect.clamp(0.4, 4.0)
            } else {
                16.0 / 10.0
            };
            let natural_h = (thumb_w / aspect).min(region_h);
            let thumb_w_fit = (natural_h * aspect).min(thumb_w);
            let thumb_x = card_x + padding + (thumb_w - thumb_w_fit) * 0.5;
            let thumb_y = card_y + header_h + (region_h - natural_h) * 0.5;
            thumbs.push(PreviewThumbnail {
                card: index,
                x: thumb_x.round() as i32,
                y: thumb_y.round() as i32,
                width: thumb_w_fit.round().max(1.0) as i32,
                height: natural_h.round().max(1.0) as i32,
                radius: thumb_radius,
                card_x: card_x.round() as i32,
                card_y: card_y.round() as i32,
                card_width: card_w.round() as i32,
                card_height: card_h.round() as i32,
                card_radius: radius,
            });

            hits.push(HitRegion {
                x: card_x.round() as i32,
                y: card_y.round() as i32,
                width: card_w.round() as i32,
                height: card_h.round() as i32,
                action: ShellAction::PreviewCard(index),
            });
            hits.push(HitRegion {
                x: close_x.round() as i32,
                y: close_y.round() as i32,
                width: close_size.round() as i32,
                height: close_size.round() as i32,
                action: ShellAction::PreviewClose(index),
            });
        }

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::WindowPreview,
            panel: None,
            preview_thumbs: thumbs,
        })
    }

    fn render_quick_settings(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let h = height as f32;
        let dark = snapshot.dark;
        let palette = palette(dark, snapshot.accent);
        let ink = palette.text;
        let muted = palette.text_muted;
        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];

        let taskbar_height = snapshot.taskbar_height.clamp(40, 96) as f32;
        let panel_w = (w - 24.0).min(336.0).max(300.0);
        let available_h = (h - taskbar_height - 28.0).max(360.0);
        let u = panel_w / 392.0;
        let scale = snapshot.text_scale.clamp(0.75, 2.0) * u;
        let panel_h = (670.0 * u).min(available_h).round();
        let panel_x = (w - panel_w - 8.0).round();
        let panel_y = if snapshot.taskbar_position == TaskbarPosition::Top {
            (taskbar_height + 14.0).round()
        } else {
            (h - taskbar_height - panel_h - 14.0).max(12.0).round()
        };
        let radius = 24.0 * u;
        let panel = OverlayPanel {
            x: panel_x,
            y: panel_y,
            width: panel_w,
            height: panel_h,
            radius,
        };

        // Solid surfaces: no backdrop blur, no translucency and no fake drop
        // shadow. Opening Control Center leaves the desktop completely clear
        // outside this rounded panel, which is essential on GPU-less VMs.
        paint::fill_rounded_rect(
            &mut pixmap,
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            radius,
            if dark {
                rgba([22, 24, 30], 255)
            } else {
                rgba([246, 247, 250], 255)
            },
        );
        paint::stroke_rounded_rect(
            &mut pixmap,
            panel_x + 0.5,
            panel_y + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            radius,
            if dark {
                rgba([255, 255, 255], 56)
            } else {
                rgba([255, 255, 255], 188)
            },
            1.0,
        );
        hits.push(HitRegion {
            x: panel_x as i32,
            y: panel_y as i32,
            width: panel_w as i32,
            height: panel_h as i32,
            action: ShellAction::Consume,
        });

        let fonts = &self.fonts;
        fonts.draw(
            &mut pixmap,
            FontWeight::Medium,
            tr("控制中心"),
            panel_x + 20.0 * u,
            panel_y + 35.0 * u,
            22.0 * scale,
            ink,
            TextAlign::Left,
        );
        let edit_x = panel_x + panel_w - 32.0 * u;
        let edit_y = panel_y + 29.0 * u;
        symbols::draw(
            &mut pixmap,
            Symbol::Rename,
            edit_x,
            edit_y,
            22.0 * scale,
            ink,
            fonts,
        );
        hits.push(HitRegion {
            x: (edit_x - 20.0 * u) as i32,
            y: (edit_y - 20.0 * u) as i32,
            width: (40.0 * u) as i32,
            height: (40.0 * u) as i32,
            action: ShellAction::Consume,
        });

        let margin = 20.0 * u;
        let gap = 8.0 * u;
        let card_w = (panel_w - margin * 2.0 - gap) * 0.5;
        let card_h = 74.0 * u;
        let row1_y = panel_y + 60.0 * u;
        let row2_y = row1_y + card_h + 18.0 * u;
        let card_radius = 16.0 * u;
        let card_fill = if dark {
            rgba([255, 255, 255], 30)
        } else {
            rgba([255, 255, 255], 168)
        };
        let card_stroke = if dark {
            rgba([255, 255, 255], 44)
        } else {
            rgba([255, 255, 255], 210)
        };
        let card_inactive_circle = if dark {
            rgba([255, 255, 255], 46)
        } else {
            rgba([205, 209, 218], 255)
        };
        let grid_inactive_circle = if dark {
            rgba([255, 255, 255], 46)
        } else {
            rgba([234, 237, 243], 255)
        };
        let inactive_icon = if dark {
            rgba([226, 231, 240], 255)
        } else {
            rgba([68, 78, 92], 255)
        };
        let cards = [
            ("Wi-Fi", Symbol::Wifi, true),
            (tr("蓝牙"), Symbol::Bluetooth, false),
            (tr("华为分享"), Symbol::Hotspot, false),
            (tr("超级终端"), Symbol::SuperDevice, false),
        ];
        for (index, (label, glyph, active)) in cards.into_iter().enumerate() {
            let column = index % 2;
            let row = index / 2;
            let x = panel_x + margin + column as f32 * (card_w + gap);
            let y = if row == 0 { row1_y } else { row2_y };
            paint::fill_rounded_rect(
                &mut pixmap,
                x, y, card_w, card_h, card_radius, card_fill,
            );
            paint::stroke_rounded_rect(
                &mut pixmap,
                x + 0.5,
                y + 0.5,
                card_w - 1.0,
                card_h - 1.0,
                card_radius,
                card_stroke,
                1.0,
            );
            let icon_cx = x + 34.0 * u;
            let icon_cy = y + card_h * 0.5;
            paint::fill_circle(
                &mut pixmap,
                icon_cx,
                icon_cy,
                26.0 * u,
                if active {
                    rgba([0, 122, 255], 255)
                } else {
                    card_inactive_circle
                },
            );
            let icon_color = if active {
                rgba([255, 255, 255], 255)
            } else {
                inactive_icon
            };
            symbols::draw(&mut pixmap, glyph, icon_cx, icon_cy, 26.0 * scale, icon_color, fonts);
            let room = card_w - 82.0 * u;
            let size = shrink_to_fit(fonts, FontWeight::SemiBold, label, 18.0 * scale, room);
            let fitted = fonts.fit(FontWeight::SemiBold, label, size, room);
            fonts.draw(
                &mut pixmap,
                FontWeight::SemiBold,
                &fitted,
                x + 72.0 * u,
                y + card_h * 0.5 + 6.0 * u,
                size,
                ink,
                TextAlign::Left,
            );
            hits.push(HitRegion {
                x: x as i32,
                y: y as i32,
                width: card_w as i32,
                height: card_h as i32,
                action: ShellAction::Consume,
            });
        }

        // Media card. Its service is not connected in this build, so the card
        // is intentionally a non-interactive visual state instead of fake
        // playback controls.
        let media_x = panel_x + margin;
        let media_y = panel_y + 246.0 * u;
        let media_w = panel_w - margin * 2.0;
        let media_h = 74.0 * u;
        paint::fill_rounded_rect(
            &mut pixmap,
            media_x,
            media_y,
            media_w,
            media_h,
            card_radius,
            card_fill,
        );
        paint::stroke_rounded_rect(
            &mut pixmap,
            media_x + 0.5,
            media_y + 0.5,
            media_w - 1.0,
            media_h - 1.0,
            card_radius,
            card_stroke,
            1.0,
        );
        let art_size = 56.0 * u;
        let art_x = media_x + 9.0 * u;
        let art_y = media_y + 9.0 * u;
        paint::fill_rounded_rect(
            &mut pixmap,
            art_x,
            art_y,
            art_size,
            art_size,
            12.0 * u,
            rgba([74, 27, 48], 255),
        );
        paint::fill_circle(&mut pixmap, art_x + 33.0 * u, art_y + 27.0 * u, 21.0 * u, rgba([196, 66, 58], 200));
        paint::fill_circle(&mut pixmap, art_x + 45.0 * u, art_y + 45.0 * u, 14.0 * u, rgba([44, 92, 170], 185));
        paint::fill_circle(&mut pixmap, art_x + 17.0 * u, art_y + 46.0 * u, 10.0 * u, rgba([235, 149, 80], 185));
        paint::fill_circle(&mut pixmap, art_x + 44.0 * u, art_y + 44.0 * u, 10.0 * u, rgba([35, 118, 220], 255));
        symbols::draw(
            &mut pixmap,
            Symbol::Music,
            art_x + 44.0 * u,
            art_y + 44.0 * u,
            12.0 * scale,
            rgba([255, 255, 255], 245),
            fonts,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::SemiBold,
            "Dream It Possible",
            media_x + 75.0 * u,
            media_y + 31.0 * u,
            14.5 * scale,
            ink,
            TextAlign::Left,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::Regular,
            "Delacey",
            media_x + 75.0 * u,
            media_y + 51.0 * u,
            12.0 * scale,
            muted,
            TextAlign::Left,
        );
        let control_y = media_y + media_h * 0.5;
        for (glyph, dx, size) in [
            (Symbol::Previous, 120.0 * u, 19.0 * u),
            (Symbol::Pause, 80.0 * u, 21.0 * u),
            (Symbol::Next, 38.0 * u, 19.0 * u),
        ] {
            symbols::draw(
                &mut pixmap,
                glyph,
                media_x + media_w - dx,
                control_y,
                size * scale,
                ink,
                fonts,
            );
        }
        hits.push(HitRegion {
            x: media_x as i32,
            y: media_y as i32,
            width: media_w as i32,
            height: media_h as i32,
            action: ShellAction::Consume,
        });

        // Brightness and volume tracks. They are visual reference controls
        // until system brightness and mixer services exist.
        let slider_x = panel_x + margin;
        let slider_w = panel_w - margin * 2.0;
        let slider_h = 28.0 * u;
        let sliders = [
            (panel_y + 342.0 * u, Symbol::Sun, 0.72),
            (panel_y + 392.0 * u, Symbol::Speaker, 0.52),
        ];
        for (y, glyph, fraction) in sliders {
            paint::fill_rounded_rect(
                &mut pixmap,
                slider_x,
                y,
                slider_w,
                slider_h,
                slider_h * 0.5,
                if dark {
                    rgba([255, 255, 255], 42)
                } else {
                    rgba([180, 184, 194], 235)
                },
            );
            paint::fill_rounded_rect(
                &mut pixmap,
                slider_x,
                y,
                slider_w * fraction,
                slider_h,
                slider_h * 0.5,
                if dark {
                    rgba([255, 255, 255], 120)
                } else {
                    rgba([255, 255, 255], 235)
                },
            );
            symbols::draw(
                &mut pixmap,
                glyph,
                slider_x + 19.0 * u,
                y + slider_h * 0.5,
                17.0 * scale,
                ink,
                fonts,
            );
            hits.push(HitRegion {
                x: slider_x as i32,
                y: y as i32,
                width: slider_w as i32,
                height: slider_h as i32,
                action: ShellAction::Consume,
            });
        }

        // Five-column icon grid with the two rows from the reference.
        let item_w = slider_w / 5.0;
        let item_radius = 30.0 * u;
        let items = [
            (tr("免打扰"), Symbol::Moon, snapshot.dnd, ShellAction::ToggleDoNotDisturb),
            (tr("位置信息"), Symbol::Location, true, ShellAction::Consume),
            (tr("屏幕录制"), Symbol::Video, false, ShellAction::Consume),
            (tr("无线投屏"), Symbol::WirelessProjection, false, ShellAction::Consume),
            (tr("星闪"), Symbol::NearLink, false, ShellAction::Consume),
            (tr("省电模式"), Symbol::BatteryLeaf, false, ShellAction::Consume),
            (tr("小艺慧记"), Symbol::AiMessage, false, ShellAction::Consume),
            (tr("护眼模式"), Symbol::Eye, false, ShellAction::Consume),
            (tr("深色模式"), Symbol::Contrast, snapshot.dark, ShellAction::ToggleDarkMode),
            (tr("键鼠共享"), Symbol::KeyMouseSharing, false, ShellAction::Consume),
        ];
        for (index, (label, glyph, active, action)) in items.into_iter().enumerate() {
            let column = index % 5;
            let row = index / 5;
            let center_x = panel_x + margin + item_w * (column as f32 + 0.5);
            let center_y = panel_y + if row == 0 { 479.0 * u } else { 593.0 * u };
            paint::fill_circle(
                &mut pixmap,
                center_x,
                center_y,
                item_radius,
                if active {
                    rgba([0, 122, 255], 255)
                } else {
                    grid_inactive_circle
                },
            );
            symbols::draw(
                &mut pixmap,
                glyph,
                center_x,
                center_y,
                30.0 * scale,
                if active {
                    rgba([255, 255, 255], 255)
                } else {
                    inactive_icon
                },
                fonts,
            );
            let color =
                if active && !matches!(action, ShellAction::Consume) {
                    if dark {
                        rgba([126, 186, 255], 255)
                    } else {
                        rgba([0, 105, 220], 255)
                    }
                } else {
                    ink
                };
            let room = item_w - 4.0 * u;
            let lines = label_lines(fonts, label, 14.5 * scale, room);
            let size = lines.iter().fold(14.5 * scale, |size, line| {
                shrink_to_fit(fonts, FontWeight::Medium, line, size, room)
            });
            for (line_index, line) in lines.iter().enumerate() {
                let fitted = fonts.fit(FontWeight::Medium, line, size, room);
                fonts.draw(
                    &mut pixmap,
                    FontWeight::Medium,
                    &fitted,
                    center_x,
                    center_y + 50.0 * u + line_index as f32 * size * 1.15,
                    size,
                    color,
                    TextAlign::Center,
                );
            }
            hits.push(HitRegion {
                x: (center_x - item_w * 0.5) as i32,
                y: (center_y - item_radius - 4.0 * u) as i32,
                width: item_w as i32,
                height: (item_radius * 2.0 + 52.0 * u) as i32,
                action,
            });
        }

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::QuickSettings,
            panel: Some(panel),
            preview_thumbs: Vec::new(),
        })
    }

    fn render_power_menu(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let h = height as f32;
        let dark = snapshot.dark;
        let palette = palette(dark, snapshot.accent);
        let ink = palette.text;
        let muted = palette.text_muted;
        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];

        let taskbar_height = snapshot.taskbar_height.clamp(40, 96) as f32;
        let panel_w = (w - 24.0).min(320.0).max(280.0);
        let available_h = (h - taskbar_height - 28.0).max(300.0);
        let u = panel_w / 320.0;
        let panel_h = (410.0 * u).min(available_h).round();
        let panel_x = 12.0;
        let panel_y = if snapshot.taskbar_position == TaskbarPosition::Top {
            (taskbar_height + 14.0).round()
        } else {
            (h - taskbar_height - panel_h - 14.0).max(12.0).round()
        };
        let radius = 20.0 * u;
        let panel = OverlayPanel {
            x: panel_x,
            y: panel_y,
            width: panel_w,
            height: panel_h,
            radius,
        };

        paint::fill_rounded_rect(
            &mut pixmap,
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            radius,
            palette.panel,
        );
        paint::stroke_rounded_rect(
            &mut pixmap,
            panel_x + 0.5,
            panel_y + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            radius,
            if dark {
                rgba([255, 255, 255], 56)
            } else {
                rgba([255, 255, 255], 188)
            },
            1.0,
        );
        hits.push(HitRegion {
            x: panel_x as i32,
            y: panel_y as i32,
            width: panel_w as i32,
            height: panel_h as i32,
            action: ShellAction::Consume,
        });

        let v = (panel_h / 410.0).max(0.6);
        let content_scale = snapshot.text_scale.clamp(0.75, 2.0) * u.min(v).max(0.8);
        let fonts = &self.fonts;
        let divider = if dark {
            rgba([255, 255, 255], 36)
        } else {
            rgba([70, 76, 88], 34)
        };

        let margin = 12.0 * u;
        let left = panel_x + margin;
        let right = panel_x + panel_w - margin;
        fonts.draw(
            &mut pixmap,
            FontWeight::Medium,
            &trf("设备名称：{0}的电脑", &[&snapshot.user_name]),
            left + 8.0 * u,
            panel_y + 38.0 * v,
            15.0 * content_scale,
            ink,
            TextAlign::Left,
        );

        let gear_size = 34.0 * u;
        let gear_x = right - gear_size - 2.0 * u;
        let gear_y = panel_y + 10.0 * v;
        if snapshot.hover_power == PowerHover::Settings {
            paint::fill_rounded_rect(
                &mut pixmap,
                gear_x,
                gear_y,
                gear_size,
                gear_size,
                10.0 * u,
                palette.tile_hover,
            );
        }
        symbols::draw(
            &mut pixmap,
            Symbol::Settings,
            gear_x + gear_size * 0.5,
            gear_y + gear_size * 0.5,
            20.0 * content_scale,
            ink,
            fonts,
        );
        hits.push(HitRegion {
            x: gear_x as i32,
            y: gear_y as i32,
            width: gear_size as i32,
            height: gear_size as i32,
            action: ShellAction::OpenSettings,
        });

        let header_bottom = panel_y + 64.0 * v;
        paint::draw_line(
            &mut pixmap,
            left,
            header_bottom,
            right,
            header_bottom,
            divider,
            1.0,
        );

        let row_h = 50.0 * v;
        let row_x = left;
        let row_w = panel_w - margin * 2.0;
        let rows = [
            (tr("关机"), Symbol::Power, ShellAction::PowerOff),
            (tr("重启"), Symbol::Refresh, ShellAction::Reboot),
            (tr("睡眠"), Symbol::MoonFill, ShellAction::Sleep),
            (tr("锁屏"), Symbol::Lock, ShellAction::LockScreen),
        ];
        let mut row_y = panel_y + 72.0 * v;
        for (label, glyph, action) in rows {
            if snapshot.hover_power == power_hover_for(&action) {
                paint::fill_rounded_rect(
                    &mut pixmap,
                    row_x,
                    row_y,
                    row_w,
                    row_h,
                    12.0 * u,
                    palette.tile_hover,
                );
            }
            symbols::draw(
                &mut pixmap,
                glyph,
                row_x + 24.0 * u,
                row_y + row_h * 0.5,
                20.0 * content_scale,
                ink,
                fonts,
            );
            fonts.draw(
                &mut pixmap,
                FontWeight::Medium,
                label,
                row_x + 56.0 * u,
                row_y + row_h * 0.5 + 5.0 * v,
                15.0 * content_scale,
                ink,
                TextAlign::Left,
            );
            hits.push(HitRegion {
                x: row_x as i32,
                y: row_y as i32,
                width: row_w as i32,
                height: row_h as i32,
                action,
            });
            row_y += row_h;
        }

        let section_top = row_y + 4.0 * v;
        paint::draw_line(
            &mut pixmap,
            left,
            section_top,
            right,
            section_top,
            divider,
            1.0,
        );
        let task_y = section_top + 8.0 * v;
        if snapshot.hover_power == PowerHover::TaskManager {
            paint::fill_rounded_rect(
                &mut pixmap,
                row_x,
                task_y,
                row_w,
                row_h,
                12.0 * u,
                palette.tile_hover,
            );
        }
        symbols::draw(
            &mut pixmap,
            Symbol::List,
            row_x + 24.0 * u,
            task_y + row_h * 0.5,
            20.0 * content_scale,
            ink,
            fonts,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::Medium,
            tr("任务管理器"),
            row_x + 56.0 * u,
            task_y + row_h * 0.5 + 5.0 * v,
            15.0 * content_scale,
            ink,
            TextAlign::Left,
        );
        hits.push(HitRegion {
            x: row_x as i32,
            y: task_y as i32,
            width: row_w as i32,
            height: row_h as i32,
            action: ShellAction::OpenTaskManager,
        });

        let card_h = 56.0 * v;
        let card_y = task_y + row_h + 8.0 * v;
        if snapshot.hover_power == PowerHover::Profile {
            paint::fill_rounded_rect(
                &mut pixmap,
                left,
                card_y,
                row_w,
                card_h,
                14.0 * u,
                palette.tile_hover,
            );
        }
        let avatar_cx = left + 28.0 * u;
        let avatar_cy = card_y + card_h * 0.5;
        paint::fill_circle(
            &mut pixmap,
            avatar_cx,
            avatar_cy,
            17.0 * u,
            if dark {
                rgba([255, 255, 255], 38)
            } else {
                rgba([174, 181, 195], 255)
            },
        );
        symbols::draw(
            &mut pixmap,
            Symbol::User,
            avatar_cx,
            avatar_cy + 1.0,
            20.0 * content_scale,
            if dark {
                rgba([236, 238, 243], 255)
            } else {
                rgba([255, 255, 255], 255)
            },
            fonts,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::SemiBold,
            &snapshot.user_name,
            left + 52.0 * u,
            avatar_cy + 5.0 * v,
            15.0 * content_scale,
            ink,
            TextAlign::Left,
        );
        symbols::draw(
            &mut pixmap,
            Symbol::ArrowRight,
            right - 18.0 * u,
            avatar_cy,
            14.0 * content_scale,
            muted,
            fonts,
        );
        hits.push(HitRegion {
            x: left as i32,
            y: card_y as i32,
            width: row_w as i32,
            height: card_h as i32,
            action: ShellAction::OpenProfile,
        });

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::PowerMenu,
            panel: Some(panel),
            preview_thumbs: Vec::new(),
        })
    }
}

/// Smallest step down from `size` (never below 75%) at which `text` fits.
fn shrink_to_fit(fonts: &Fonts, weight: FontWeight, text: &str, size: f32, room: f32) -> f32 {
    let width = fonts.measure(weight, text, size);
    if width <= room {
        size
    } else {
        (size * room / width).max(size * 0.75)
    }
}

/// Split a grid caption that is too wide at the space giving the most even halves.
fn label_lines<'a>(fonts: &Fonts, label: &'a str, size: f32, room: f32) -> Vec<&'a str> {
    let width = |text: &str| fonts.measure(FontWeight::Medium, text, size);
    if width(label) <= room {
        return vec![label];
    }
    label
        .match_indices(' ')
        .map(|(at, _)| (&label[..at], &label[at + 1..]))
        .min_by(|a, b| {
            let longest = |pair: &(&str, &str)| width(pair.0).max(width(pair.1));
            longest(a).total_cmp(&longest(b))
        })
        .map_or_else(|| vec![label], |(first, second)| vec![first, second])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> ShellUi {
        ShellUi::new(Vec::new())
    }

    #[test]
    fn wallpaper_fills_requested_size_and_is_opaque() {
        let ui = ui();
        let pixmap = ui.render_wallpaper(640, 360, false).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (640, 360));
        assert!(pixmap.data().chunks_exact(4).all(|pixel| pixel[3] == 255));
        let dark = ui.render_wallpaper(640, 360, true).unwrap();
        // Dark mode must not tint the wallpaper picture.
        assert_eq!(pixmap.data(), dark.data());
    }

    #[test]
    fn taskbar_has_search_apps_and_status_hit_regions() {
        let mut ui = ui();
        let snapshot = ShellSnapshot::sample(false);
        let frame = ui.render_taskbar(&snapshot, 1280).unwrap();
        assert_eq!(frame.pixmap.width(), 1280);
        assert_eq!(frame.pixmap.height(), 64);
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::OpenLauncher));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::OpenTrayStatus));
        assert!(frame.hits.iter().any(|hit| matches!(
            &hit.action,
            ShellAction::ActivateApp(id) if id == "org.jiuxiao.files.desktop"
        )));
        assert!(frame.hits.iter().any(|hit| matches!(
            &hit.action,
            ShellAction::ActivateApp(id) if id == "org.jiuxiao.browser.desktop"
        )));
    }

    #[test]
    fn hit_testing_uses_topmost_region() {
        let regions = vec![
            HitRegion {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
                action: ShellAction::CloseOverlay,
            },
            HitRegion {
                x: 20,
                y: 20,
                width: 30,
                height: 30,
                action: ShellAction::OpenLauncher,
            },
        ];
        assert_eq!(hit_test(&regions, 25.0, 25.0), Some(ShellAction::OpenLauncher));
        assert_eq!(hit_test(&regions, 80.0, 80.0), Some(ShellAction::CloseOverlay));
        assert_eq!(hit_test(&regions, 120.0, 80.0), None);
    }

    #[test]
    fn launcher_renders_cells_and_launch_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(true);
        snapshot.launcher.open = true;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::Launcher);
        // The overlay stops at the taskbar instead of painting over it.
        assert_eq!((frame.pixmap.width(), frame.pixmap.height()), (1280, 736));
        assert!(frame
            .hits
            .iter()
            .all(|hit| hit.y >= 0 && hit.y + hit.height <= 736));
        let launch_actions = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::LaunchApp(_)))
            .count();
        assert_eq!(launch_actions, 12);
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::CloseOverlay));
    }

    #[test]
    fn overlay_never_covers_a_top_or_bottom_taskbar() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.launcher.open = true;
        snapshot.taskbar_height = 64;
        let bottom = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(bottom.pixmap.height(), 736);
        assert!(bottom
            .hits
            .iter()
            .all(|hit| hit.y + hit.height <= 800 - 64));

        snapshot.taskbar_position = TaskbarPosition::Top;
        let top = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(top.pixmap.height(), 736);
        assert!(top.hits.iter().all(|hit| hit.y >= 64));
        assert!(top
            .hits
            .iter()
            .all(|hit| hit.y + hit.height <= 800));
    }

    #[test]
    fn launcher_paginates_and_exposes_page_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.launcher.open = true;
        snapshot.columns = 4;
        snapshot.rows = 3;
        snapshot.apps.push(AppView {
            id: "org.jiuxiao.extra.desktop".into(),
            name: "Extra".into(),
            icon: None,
            running: 0,
            active: false,
        });
        snapshot
            .launcher
            .results
            .push("org.jiuxiao.extra.desktop".into());
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::LauncherPage(1)));
        let page = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::LaunchApp(_)))
            .count();
        assert_eq!(page, 12);
    }

    #[test]
    fn launcher_shows_empty_state_for_unmatched_query() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.launcher.open = true;
        snapshot.launcher.query = "zzzz-no-match".into();
        snapshot.launcher.results.clear();
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert!(!frame
            .hits
            .iter()
            .any(|hit| matches!(hit.action, ShellAction::LaunchApp(_))));
        // Empty state still paints the scrim and search field.
        assert!(frame.pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn quick_settings_exposes_only_real_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.quick.open = true;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::QuickSettings);
        for expected in [
            ShellAction::ToggleDarkMode,
            ShellAction::ToggleDoNotDisturb,
            ShellAction::CloseOverlay,
        ] {
            assert!(frame.hits.iter().any(|hit| hit.action == expected));
        }
        assert!(!frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::ToggleTaskbarPosition));

        // The reference panel is a tall frosted card. Everything outside it
        // stays completely transparent: enabling Control Center must not dim,
        // repaint, or paint a drop shadow around the desktop.
        let panel = frame.panel.expect("Control Center exposes its glass panel");
        assert!((320.0..=336.0).contains(&panel.width));
        assert!((540.0..=575.0).contains(&panel.height));
        assert!(panel.height > panel.width * 1.5);
        assert!((18.0..=22.0).contains(&panel.radius));
        assert!(panel.y > 0.0 && panel.y + panel.height <= 800.0 - 64.0);
        let px = panel.x as i32;
        let py = panel.y as i32;
        let pw = panel.width as i32;
        let ph = panel.height as i32;
        for (x, y) in [
            (0, 0),
            (10, 400),
            (1278, 400),
            (px - 2, py + 40),
            (px + 40, py - 2),
            (px - 1, py - 1),
            (px + pw + 1, py + 40),
            (px + 200, py + ph + 1),
            (px + 1, py + 1),
        ] {
            let (x, y) = (x as u32, y as u32);
            assert_eq!(
                frame.pixmap.pixel(x, y).map(|pixel| pixel.alpha()),
                Some(0),
                "outside the panel must remain unpainted at ({x}, {y})"
            );
        }
    }

    #[test]
    fn power_menu_matches_the_system_session_sections() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.power.open = true;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::PowerMenu);
        for expected in [
            ShellAction::PowerOff,
            ShellAction::Reboot,
            ShellAction::Sleep,
            ShellAction::LockScreen,
            ShellAction::OpenTaskManager,
            ShellAction::OpenSettings,
            ShellAction::OpenProfile,
            ShellAction::CloseOverlay,
        ] {
            assert!(
                frame.hits.iter().any(|hit| hit.action == expected),
                "missing power-menu action {expected:?}"
            );
        }
        let panel = frame.panel.expect("the power menu exposes its panel");
        assert!((300.0..=320.0).contains(&panel.width));
        assert!((400.0..=410.0).contains(&panel.height));
        assert!((18.0..=22.0).contains(&panel.radius));
        assert!(panel.x < 20.0);
        assert!(panel.y > 0.0 && panel.y + panel.height <= 800.0 - 64.0);
        for (x, y) in [(0, 0), (1278, 400), (panel.x as i32 + 300, panel.y as i32 - 2)] {
            assert_eq!(
                frame.pixmap.pixel(x as u32, y as u32).map(|pixel| pixel.alpha()),
                Some(0),
                "the power menu must not paint outside its panel at ({x}, {y})"
            );
        }
    }

    #[test]
    fn window_preview_cards_sit_above_the_app_icon_with_thumbnail_holes() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.preview = WindowPreviewView {
            open: true,
            app_id: "org.jiuxiao.files.desktop".into(),
            app_name: "Files".into(),
            icon: Some("folder".into()),
            cards: vec![
                PreviewCard {
                    title: "主页 — 文件".into(),
                    aspect: 1200.0 / 804.0,
                    active: true,
                    minimized: false,
                },
                PreviewCard {
                    title: "下载 — 文件".into(),
                    aspect: 1200.0 / 804.0,
                    active: false,
                    minimized: true,
                },
            ],
            hover_card: Some(1),
            hover_close: None,
        };
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::WindowPreview);
        assert_eq!(frame.preview_thumbs.len(), 2);
        for expected in [
            ShellAction::PreviewCard(0),
            ShellAction::PreviewCard(1),
            ShellAction::PreviewClose(0),
            ShellAction::PreviewClose(1),
            ShellAction::CloseOverlay,
        ] {
            assert!(
                frame.hits.iter().any(|hit| hit.action == expected),
                "missing preview hit {expected:?}"
            );
        }
        let first = frame.preview_thumbs[0];
        let second = frame.preview_thumbs[1];
        assert!(second.card_x > first.card_x, "cards must sit side by side");
        assert!(
            first.card_y + first.card_height <= 800 - 64 - 8,
            "cards must leave an 8-10 px gap above the taskbar"
        );
        // Each thumbnail follows the full window aspect and keeps padding
        // inside the card so the frosted frame remains visible around it.
        let aspect = first.width as f32 / first.height as f32;
        assert!(
            (aspect - 1200.0 / 804.0).abs() < 0.03,
            "thumbnail aspect {aspect} does not match the window"
        );
        assert!(first.x > first.card_x && first.y > first.card_y);
        assert!(first.x + first.width < first.card_x + first.card_width);
        assert!(first.y + first.height < first.card_y + first.card_height);
        // The chrome pixmap must be transparent over the thumbnail so the
        // compositor's live texture and glass layer show through.
        assert_eq!(
            frame
                .pixmap
                .pixel(first.x as u32 + first.width as u32 / 2, first.y as u32 + first.height as u32 / 2)
                .map(|pixel| pixel.alpha()),
            Some(0)
        );
    }

    #[test]
    fn no_overlay_returns_none() {
        let mut ui = ui();
        let snapshot = ShellSnapshot::sample(false);
        assert!(ui.render_overlay(&snapshot, 800, 600).is_none());
    }

    #[test]
    fn taskbar_overflow_never_draws_past_available_space() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..40)
            .map(|index| AppView {
                id: format!("app{index}.desktop"),
                name: format!("App {index}"),
                icon: None,
                running: usize::from(index < 30),
                active: index == 0,
            })
            .collect();
        snapshot.pinned.clear();
        let frame = ui.render_taskbar(&snapshot, 900).unwrap();
        let app_hits = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::ActivateApp(_)))
            .count();
        assert!(app_hits > 0);
        assert!(app_hits < 30);
    }
}
