//! Reference-matched, dynamic taskbar scene.
//!
//! The visual chrome follows the 1618×112 reference supplied on 2026-12-27:
//! a 64 px light frosted strip, a left launcher/search cluster, a centred app
//! row, and a right system tray. The app row is **not** a fixed icon set: it
//! contains the user's real pinned and running applications. When the row is
//! full the icon pitch shrinks (as on Windows 11); if the icons still do not
//! fit, the remaining apps move behind a three-dot overflow button.
//!
//! Application artwork is never copied from the reference. App buttons use the
//! real icon resolved by [`IconCache`] (or its original monogram fallback).
//! Search, tray and overflow glyphs come from the official HM Symbol font
//! through [`crate::symbols`]. The first-party Launchpad, Task View, Folder and
//! Browser tiles use the product-owner supplied artwork embedded in
//! [`crate::controls::icons`].

use jiuxiao_core::i18n::{tr, trf};
use std::collections::HashMap;

use jiuxiao_core::config::TaskbarPosition;
use jiuxiao_gfx::{
    Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform,
};

use crate::{
    controls::{
        icons::{self, IconCache},
        paint,
    },
    symbols::{self, Symbol},
    themes::rgba,
    typography::{FontWeight, Fonts, TextAlign},
};

use super::shell::{NetworkStatus,
    AppView, HitRegion, OverlayFrame, OverlayKind, ShellAction, ShellSnapshot, TaskbarFrame,
    TrayHover,
};

/// Reference image width. At this width the centred icon pitch reproduces the
/// measured centre positions from the supplied taskbar crop.
pub const REFERENCE_WIDTH: f32 = 1618.0;
const REFERENCE_SLOT: f32 = 53.2;
const DIVIDER_EXTRA: f32 = 14.5;
const CENTER_GAP: f32 = 12.0;
const MIN_SLOT: f32 = 36.0;
/// The centred group starts with the Launchpad tile, followed by Task View and
/// real pinned/running applications. The left cluster owns only the round
/// launcher/search button.
const SYSTEM_BUTTONS: usize = 2;
/// Nine tiles sit before the divider (Launchpad, Task View and seven pinned
/// apps), exactly like the supplied reference.
const PINNED_DIVIDER_INDEX: usize = 9;
const OVERFLOW_PAGE_SIZE: usize = 30;
const OVERFLOW_COLUMNS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemIcon {
    Start,
    TaskView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskbarButton {
    Start,
    TaskView,
    App(String),
    Overflow,
}

/// Computed geometry for the dynamic centre group. `render_taskbar` and the
/// overflow overlay both use this so an overflow panel always opens above the
/// button that produced it.
#[derive(Debug, Clone)]
pub struct TaskbarLayout {
    pub buttons: Vec<TaskbarButton>,
    /// IDs of apps that did not fit and are reachable through the overflow
    /// button.
    pub hidden_apps: Vec<String>,
    pub slot: f32,
    pub group_left: f32,
    pub group_width: f32,
    pub divider_x: Option<f32>,
    pub overflow_center_x: Option<f32>,
    pub tray_left: f32,
}

#[derive(Debug, Clone, Copy)]
struct TrayMetrics {
    right_margin: f32,
    avatar: f32,
    gap_avatar_bell: f32,
    bell: f32,
    gap_bell_clock: f32,
    clock: f32,
    gap_clock_sep: f32,
    sep: f32,
    gap_sep_battery: f32,
    battery: f32,
    gap_battery_wifi: f32,
    wifi: f32,
    gap_wifi_speaker: f32,
    speaker: f32,
    gap_speaker_sep: f32,
    gap_sep_keyboard: f32,
    keyboard: f32,
    gap_keyboard_ime: f32,
    ime: f32,
    gap_ime_chevron: f32,
    chevron: f32,
    time_px: f32,
    date_px: f32,
    stroke: f32,
}

impl TrayMetrics {
    fn compact() -> Self {
        // Reference tray crop is a 1.5x capture of a 64 px taskbar. These
        // values are the measured reference geometry divided by 1.5 so the
        // gaps between right-hand items match at the 1280 px compact width.
        Self {
            right_margin: 17.5,
            avatar: 31.0,
            gap_avatar_bell: 20.0,
            bell: 15.5,
            gap_bell_clock: 10.5,
            clock: 62.0,
            gap_clock_sep: 13.5,
            sep: 1.0,
            gap_sep_battery: 14.0,
            battery: 22.9,
            gap_battery_wifi: 9.5,
            wifi: 22.9,
            gap_wifi_speaker: 6.0,
            speaker: 24.0,
            gap_speaker_sep: 9.5,
            gap_sep_keyboard: 8.0,
            keyboard: 18.9,
            gap_keyboard_ime: 16.0,
            ime: 16.8,
            gap_ime_chevron: 12.0,
            chevron: 22.0,
            time_px: 13.5,
            date_px: 10.5,
            stroke: 1.6,
        }
    }

    fn full() -> Self {
        // Wider outputs get the same layout, 8 % larger.
        Self {
            right_margin: 18.9,
            avatar: 33.5,
            gap_avatar_bell: 21.6,
            bell: 16.7,
            gap_bell_clock: 11.3,
            clock: 66.0,
            gap_clock_sep: 14.6,
            sep: 1.0,
            gap_sep_battery: 15.1,
            battery: 24.7,
            gap_battery_wifi: 10.3,
            wifi: 24.7,
            gap_wifi_speaker: 6.5,
            speaker: 25.9,
            gap_speaker_sep: 10.3,
            gap_sep_keyboard: 8.6,
            keyboard: 20.4,
            gap_keyboard_ime: 17.3,
            ime: 18.1,
            gap_ime_chevron: 13.0,
            chevron: 23.8,
            time_px: 14.6,
            date_px: 11.3,
            stroke: 1.7,
        }
    }

    fn lerp(compact: Self, full: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            right_margin: mix(compact.right_margin, full.right_margin),
            avatar: mix(compact.avatar, full.avatar),
            gap_avatar_bell: mix(compact.gap_avatar_bell, full.gap_avatar_bell),
            bell: mix(compact.bell, full.bell),
            gap_bell_clock: mix(compact.gap_bell_clock, full.gap_bell_clock),
            clock: mix(compact.clock, full.clock),
            gap_clock_sep: mix(compact.gap_clock_sep, full.gap_clock_sep),
            sep: mix(compact.sep, full.sep),
            gap_sep_battery: mix(compact.gap_sep_battery, full.gap_sep_battery),
            battery: mix(compact.battery, full.battery),
            gap_battery_wifi: mix(compact.gap_battery_wifi, full.gap_battery_wifi),
            wifi: mix(compact.wifi, full.wifi),
            gap_wifi_speaker: mix(compact.gap_wifi_speaker, full.gap_wifi_speaker),
            speaker: mix(compact.speaker, full.speaker),
            gap_speaker_sep: mix(compact.gap_speaker_sep, full.gap_speaker_sep),
            gap_sep_keyboard: mix(compact.gap_sep_keyboard, full.gap_sep_keyboard),
            keyboard: mix(compact.keyboard, full.keyboard),
            gap_keyboard_ime: mix(compact.gap_keyboard_ime, full.gap_keyboard_ime),
            ime: mix(compact.ime, full.ime),
            gap_ime_chevron: mix(compact.gap_ime_chevron, full.gap_ime_chevron),
            chevron: mix(compact.chevron, full.chevron),
            time_px: mix(compact.time_px, full.time_px),
            date_px: mix(compact.date_px, full.date_px),
            stroke: mix(compact.stroke, full.stroke),
        }
    }

}

struct TrayLayout {
    metrics: TrayMetrics,
    avatar_x: f32,
    bell_x: f32,
    clock_x: f32,
    sep_clock_x: f32,
    battery_x: f32,
    wifi_x: f32,
    speaker_x: f32,
    sep_speaker_x: f32,
    keyboard_x: f32,
    ime_x: f32,
    chevron_x: f32,
    left: f32,
}

impl TrayLayout {
    fn new(metrics: TrayMetrics, width: f32, battery_present: bool) -> Self {
        let mut cursor = width - metrics.right_margin;
        let avatar_x = cursor - metrics.avatar;
        cursor = avatar_x - metrics.gap_avatar_bell;
        let bell_x = cursor - metrics.bell;
        cursor = bell_x - metrics.gap_bell_clock;
        let clock_x = cursor - metrics.clock;
        cursor = clock_x - metrics.gap_clock_sep;
        let sep_clock_x = cursor - metrics.sep;
        cursor = sep_clock_x - metrics.gap_sep_battery;
        let battery_x = cursor - metrics.battery;
        if battery_present {
            cursor = battery_x - metrics.gap_battery_wifi;
        } else {
            cursor = sep_clock_x - metrics.gap_battery_wifi;
        }
        let wifi_x = cursor - metrics.wifi;
        cursor = wifi_x - metrics.gap_wifi_speaker;
        let speaker_x = cursor - metrics.speaker;
        cursor = speaker_x - metrics.gap_speaker_sep;
        let sep_speaker_x = cursor - metrics.sep;
        cursor = sep_speaker_x - metrics.gap_sep_keyboard;
        let keyboard_x = cursor - metrics.keyboard;
        cursor = keyboard_x - metrics.gap_keyboard_ime;
        let ime_x = cursor - metrics.ime;
        cursor = ime_x - metrics.gap_ime_chevron;
        let chevron_x = cursor - metrics.chevron;
        Self {
            metrics,
            avatar_x,
            bell_x,
            clock_x,
            sep_clock_x,
            battery_x,
            wifi_x,
            speaker_x,
            sep_speaker_x,
            keyboard_x,
            ime_x,
            chevron_x,
            left: chevron_x,
        }
    }
}

fn tray_metrics(width: f32) -> TrayMetrics {
    let t = ((width - 1280.0) / (REFERENCE_WIDTH - 1280.0)).clamp(0.0, 1.0);
    TrayMetrics::lerp(TrayMetrics::compact(), TrayMetrics::full(), t)
}

fn left_reserve(width: f32, show_search: bool) -> f32 {
    if show_search {
        if width >= 760.0 {
            // "搜索" is two glyphs; the translations are wider.
            if jiuxiao_core::i18n::current() == jiuxiao_core::i18n::Language::Chinese {
                140.0
            } else {
                176.0
            }
        } else {
            100.0
        }
    } else {
        70.0
    }
}

/// Pinned apps first, then running apps not already pinned. An empty pinned
/// list uses the first seven discovered applications as the default initial
/// pins; running apps are always appended, so the taskbar is never capped at
/// thirteen buttons.
pub fn taskbar_apps(snapshot: &ShellSnapshot) -> Vec<&AppView> {
    let mut items: Vec<&AppView> = Vec::new();
    if snapshot.pinned.is_empty() {
        for app in snapshot.apps.iter().take(7) {
            items.push(app);
        }
    } else {
        for id in &snapshot.pinned {
            if let Some(app) = snapshot.apps.iter().find(|app| &app.id == id) {
                if !items.iter().any(|item| item.id == app.id) {
                    items.push(app);
                }
            }
        }
    }
    for app in &snapshot.apps {
        if app.running > 0 && !items.iter().any(|item| item.id == app.id) {
            items.push(app);
        }
    }
    items
}

/// Application IDs currently pinned, resolving the "empty means default" rule.
pub fn pinned_ids(snapshot: &ShellSnapshot) -> Vec<String> {
    if snapshot.pinned.is_empty() {
        snapshot.apps.iter().take(7).map(|app| app.id.clone()).collect()
    } else {
        snapshot.pinned.clone()
    }
}

/// Compute the dynamic centre group and the overflow split.
pub fn taskbar_layout(snapshot: &ShellSnapshot, width: i32) -> TaskbarLayout {
    let w = width as f32;
    let metrics = tray_metrics(w);
    let tray = TrayLayout::new(metrics, w, snapshot.battery_present);
    let tray_total = w - tray.left - metrics.right_margin;
    let tray_left = tray.left;
    let left_space = left_reserve(w, snapshot.show_search);
    let centred_max = (w - 2.0 * (tray_total + metrics.right_margin + CENTER_GAP)).max(0.0);
    // At narrow widths the centred group can lose all its app slots even
    // though the real gap between the left cluster and the tray still has
    // room. Keep the centred layout when it fits anything; otherwise use that
    // gap (centred within it) rather than hiding every running app.
    let between_max =
        (w - left_space - tray_total - metrics.right_margin - 2.0 * CENTER_GAP).max(0.0);
    let apps = taskbar_apps(snapshot);
    let n = apps.len();

    let fit = |max_group: f32| -> (f32, usize, bool) {
        if n == 0 {
            let slot = (max_group * 0.5).clamp(MIN_SLOT, REFERENCE_SLOT);
            (slot, 0, false)
        } else {
            let all_buttons = SYSTEM_BUTTONS + n;
            let extra = if all_buttons > PINNED_DIVIDER_INDEX {
                DIVIDER_EXTRA
            } else {
                0.0
            };
            let desired = if max_group > extra {
                (max_group - extra) / all_buttons as f32
            } else {
                0.0
            };
            if desired >= MIN_SLOT {
                (desired.min(REFERENCE_SLOT), n, false)
            } else {
                // Windows 11 first shrinks icons to a minimum; only then does it
                // move the excess buttons under the three-dot overflow menu.
                let mut visible = n;
                while visible > 0 {
                    let total = SYSTEM_BUTTONS + visible + 1;
                    let extra = if total > PINNED_DIVIDER_INDEX {
                        DIVIDER_EXTRA
                    } else {
                        0.0
                    };
                    if total as f32 * MIN_SLOT + extra <= max_group {
                        break;
                    }
                    visible -= 1;
                }
                (MIN_SLOT, visible, true)
            }
        }
    };
    let (mut slot, mut visible, mut overflow) = fit(centred_max);
    let mut use_between = false;
    if n > 0 && visible == 0 && between_max > centred_max {
        let (between_slot, between_visible, between_overflow) = fit(between_max);
        if between_visible > 0 {
            slot = between_slot;
            visible = between_visible;
            overflow = between_overflow;
            use_between = true;
        }
    }

    let total_buttons = SYSTEM_BUTTONS + visible + usize::from(overflow);
    let extra = if total_buttons > PINNED_DIVIDER_INDEX {
        DIVIDER_EXTRA
    } else {
        0.0
    };
    let group_width = total_buttons as f32 * slot + extra;
    let group_left = if use_between {
        left_space + CENTER_GAP + (between_max - group_width) * 0.5
    } else {
        (w - group_width) * 0.5
    };

    let mut buttons = Vec::with_capacity(total_buttons);
    buttons.push(TaskbarButton::Start);
    buttons.push(TaskbarButton::TaskView);
    for app in apps.iter().take(visible) {
        buttons.push(TaskbarButton::App(app.id.clone()));
    }
    if overflow {
        buttons.push(TaskbarButton::Overflow);
    }

    let divider_x = (total_buttons > PINNED_DIVIDER_INDEX)
        .then_some(group_left + PINNED_DIVIDER_INDEX as f32 * slot + extra * 0.5);
    let overflow_center_x = overflow.then(|| {
        let index = SYSTEM_BUTTONS + visible;
        let offset = if index >= PINNED_DIVIDER_INDEX {
            extra
        } else {
            0.0
        };
        group_left + index as f32 * slot + offset + slot * 0.5
    });

    TaskbarLayout {
        buttons,
        hidden_apps: apps
            .iter()
            .skip(visible)
            .map(|app| app.id.clone())
            .collect(),
        slot,
        group_left,
        group_width,
        divider_x,
        overflow_center_x,
        tray_left,
    }
}

/// Screen-space centre of an app icon, matching the divider-aware slot
/// geometry used by `render_taskbar`. The window-preview flyout anchors to
/// this point so it always opens directly above the hovered icon.
pub fn app_icon_center(snapshot: &ShellSnapshot, width: i32, app_id: &str) -> Option<f32> {
    let layout = taskbar_layout(snapshot, width);
    let extra = if layout.buttons.len() > PINNED_DIVIDER_INDEX {
        DIVIDER_EXTRA
    } else {
        0.0
    };
    layout
        .buttons
        .iter()
        .position(|button| matches!(button, TaskbarButton::App(id) if id == app_id))
        .map(|index| {
            layout.group_left
                + index as f32 * layout.slot
                + if index >= PINNED_DIVIDER_INDEX { extra } else { 0.0 }
                + layout.slot * 0.5
        })
}

pub fn render_taskbar(
    snapshot: &ShellSnapshot,
    width: i32,
    fonts: &Fonts,
    icons: &mut IconCache,
    art_cache: &mut HashMap<SystemIcon, Pixmap>,
) -> Option<TaskbarFrame> {
    let height = snapshot.taskbar_height.clamp(40, 96);
    let palette = taskbar_palette(snapshot.dark);
    let matrix = taskbar_layout(snapshot, width);
    let mut pixmap = Pixmap::new(width.max(1) as u32, height as u32)?;
    let tint = glass_tint(snapshot, width, height)?;
    let w = width as f32;
    let h = height as f32;
    let center_y = h * 0.5;
    let mut hits = Vec::new();
    let tray = TrayLayout::new(tray_metrics(w), w, snapshot.battery_present);

    draw_foreground_edge(&mut pixmap, w, snapshot.dark);
    draw_left_cluster(&mut pixmap, snapshot, &palette, w, h, center_y, fonts, &mut hits);

    let tile = (snapshot.icon_size.clamp(28, 64) as f32)
        .min(h - 16.0)
        .max(24.0)
        .min((matrix.slot - 4.0).max(20.0));

    for (index, button) in matrix.buttons.iter().enumerate() {
        let divider_offset = if index >= PINNED_DIVIDER_INDEX
            && matrix.buttons.len() > PINNED_DIVIDER_INDEX
        {
            DIVIDER_EXTRA
        } else {
            0.0
        };
        let slot_x = matrix.group_left + index as f32 * matrix.slot + divider_offset;
        let center_x = slot_x + matrix.slot * 0.5;
        match button {
            TaskbarButton::Start | TaskbarButton::TaskView => {
                let icon = match button {
                    TaskbarButton::Start => SystemIcon::Start,
                    _ => SystemIcon::TaskView,
                };
                let hovered = match button {
                    TaskbarButton::Start => snapshot.hover_launcher,
                    TaskbarButton::TaskView => snapshot.hover_task_view,
                    _ => false,
                };
                if hovered {
                    draw_hover(&mut pixmap, center_x, center_y, tile, palette.hover);
                }
                let art = art_cache
                    .entry(icon)
                    .or_insert_with(|| system_icon_art(icon, fonts));
                draw_system_icon(&mut pixmap, art, center_x, center_y, tile);
                hits.push(HitRegion {
                    x: (slot_x + 1.0).round() as i32,
                    y: 4,
                    width: (matrix.slot - 2.0).round() as i32,
                    height: height - 8,
                    action: match button {
                        TaskbarButton::Start => ShellAction::OpenLauncher,
                        TaskbarButton::TaskView => ShellAction::OpenTaskView,
                        _ => ShellAction::Consume,
                    },
                });
            }
            TaskbarButton::App(id) => {
                let Some(app) = snapshot.apps.iter().find(|app| &app.id == id) else {
                    continue;
                };
                // The dragged button leaves a gap here and is drawn last.
                let dragged = snapshot.dragged_app.as_ref().is_some_and(|(drag, _)| drag == id);
                if !dragged {
                    if snapshot.hovered_app.as_deref() == Some(id.as_str()) {
                        draw_hover(&mut pixmap, center_x, center_y, tile, palette.hover);
                    }
                    let size = tile.round().max(1.0) as u32;
                    let icon = icons.get(app.icon.as_deref(), &app.name, size, fonts);
                    pixmap.draw_pixmap(
                        (center_x - tile * 0.5).round() as i32,
                        (center_y - tile * 0.5).round() as i32,
                        icon.as_ref().as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    if app.running > 0 {
                        draw_running_indicator(&mut pixmap, center_x, h, app.active, palette.ink);
                    }
                }
                hits.push(HitRegion {
                    x: (slot_x + 1.0).round() as i32,
                    y: 4,
                    width: (matrix.slot - 2.0).round() as i32,
                    height: height - 8,
                    action: ShellAction::ActivateApp(id.clone()),
                });
            }
            TaskbarButton::Overflow => {
                if snapshot.hover_overflow {
                    draw_hover(&mut pixmap, center_x, center_y, tile, palette.hover);
                }
                draw_overflow_glyph(&mut pixmap, center_x, center_y, fonts, palette.ink);
                hits.push(HitRegion {
                    x: (slot_x + 1.0).round() as i32,
                    y: 4,
                    width: (matrix.slot - 2.0).round() as i32,
                    height: height - 8,
                    action: ShellAction::ToggleTaskbarOverflow,
                });
            }
        }
    }

    if let Some(divider_x) = matrix.divider_x {
        draw_tray_separator(&mut pixmap, divider_x, center_y, palette.separator);
    }

    // Above its neighbours, under the pointer, kept inside the centre group.
    if let Some((app, x)) = snapshot.dragged_app.as_ref().and_then(|(id, x)| {
        snapshot.apps.iter().find(|app| &app.id == id).map(|app| (app, *x))
    }) {
        let half = tile * 0.5;
        let x = x.max(matrix.group_left + half).min(matrix.group_left + matrix.group_width - half);
        draw_hover(&mut pixmap, x, center_y, tile, palette.hover);
        let icon = icons.get(app.icon.as_deref(), &app.name, tile.round().max(1.0) as u32, fonts);
        pixmap.draw_pixmap(
            (x - half).round() as i32,
            (center_y - half).round() as i32,
            icon.as_ref().as_ref(),
            &PixmapPaint { opacity: 0.6, ..Default::default() },
            Transform::identity(),
            None,
        );
        if app.running > 0 {
            draw_running_indicator(&mut pixmap, x, h, app.active, palette.ink);
        }
    }

    draw_tray(
        &mut pixmap,
        snapshot,
        &palette,
        &tray,
        h,
        center_y,
        fonts,
        &mut hits,
        width,
    );

    Some(TaskbarFrame {
        pixmap,
        glass_tint: tint,
        hits,
    })
}

fn glass_tint(snapshot: &ShellSnapshot, width: i32, height: i32) -> Option<Pixmap> {
    let mut tint = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
    // Solid "soft white" in light mode and "soft black" in dark mode. The bar
    // is fully opaque: no backdrop blur, no translucency and no dependency on
    // a GPU, matching Control Center.
    let base = taskbar_palette(snapshot.dark).base;
    tint.fill(base);
    Some(tint)
}

/// Solid colours for the taskbar in light and dark themes.
#[derive(Debug, Clone, Copy)]
struct TaskbarPalette {
    /// Bar background: soft white (light) or soft black (dark), fully opaque.
    base: Color,
    ink: Color,
    ink_soft: Color,
    ink_search: Color,
    hover: Color,
    hover_ring: Color,
    separator: Color,
    panel: Color,
    panel_border: Color,
    panel_divider: Color,
    pill: Color,
}

fn taskbar_palette(dark: bool) -> TaskbarPalette {
    if dark {
        TaskbarPalette {
            base: rgba([22, 24, 30], 255),
            ink: rgba([232, 236, 242], 255),
            ink_soft: rgba([176, 184, 196], 255),
            ink_search: rgba([236, 240, 244], 255),
            hover: rgba([255, 255, 255], 28),
            hover_ring: rgba([255, 255, 255], 24),
            separator: rgba([220, 228, 236], 40),
            panel: rgba([24, 27, 34], 255),
            panel_border: rgba([255, 255, 255], 28),
            panel_divider: rgba([255, 255, 255], 24),
            pill: rgba([255, 255, 255], 24),
        }
    } else {
        TaskbarPalette {
            base: rgba([246, 247, 250], 255),
            ink: rgba([31, 47, 53], 255),
            ink_soft: rgba([62, 78, 84], 255),
            ink_search: rgba([8, 19, 23], 255),
            hover: rgba([28, 40, 48], 20),
            hover_ring: rgba([28, 40, 48], 22),
            separator: rgba([54, 78, 87], 66),
            panel: rgba([246, 249, 252], 255),
            panel_border: rgba([255, 255, 255], 225),
            panel_divider: rgba([35, 55, 64], 26),
            pill: rgba([35, 58, 70], 20),
        }
    }
}

fn draw_foreground_edge(pixmap: &mut Pixmap, width: f32, dark: bool) {
    // A single subtle hairline separates the solid bar from the desktop.
    let color = if dark {
        rgba([12, 13, 17], 255)
    } else {
        rgba([226, 229, 235], 255)
    };
    paint::fill_rounded_rect(pixmap, 0.0, 0.0, width, 1.0, 0.0, color);
}

/// Composite a software preview of the taskbar over a flat backdrop. The bar
/// is solid, so the backdrop is only used to fill the area if the opaque tint
/// were ever replaced; keeping the helper preserves the preview pipeline.
pub fn preview_image(frame: &TaskbarFrame, backdrop: [u8; 3]) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(frame.pixmap.width(), frame.pixmap.height())?;
    pixmap.fill(rgba(backdrop, 255));
    pixmap.draw_pixmap(
        0,
        0,
        frame.glass_tint.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    pixmap.draw_pixmap(
        0,
        0,
        frame.pixmap.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Some(pixmap)
}

fn draw_hover(
    pixmap: &mut Pixmap,
    center_x: f32,
    center_y: f32,
    tile: f32,
    color: Color,
) {
    paint::fill_rounded_rect(
        pixmap,
        center_x - tile * 0.5 - 3.0,
        center_y - tile * 0.5 - 3.0,
        tile + 6.0,
        tile + 6.0,
        11.0,
        color,
    );
}

fn draw_system_icon(
    pixmap: &mut Pixmap,
    art: &Pixmap,
    center_x: f32,
    center_y: f32,
    tile: f32,
) {
    let scale = tile / 40.0;
    let draw_size = 52.0 * scale;
    pixmap.draw_pixmap(
        (center_x - draw_size * 0.5).round() as i32,
        (center_y - draw_size * 0.5).round() as i32,
        art.as_ref(),
        &PixmapPaint::default(),
        Transform::from_scale(scale, scale),
        None,
    );
}

fn draw_running_indicator(
    pixmap: &mut Pixmap,
    center_x: f32,
    height: f32,
    active: bool,
    color: Color,
) {
    let dot_y = height - 6.0;
    if active {
        paint::fill_rounded_rect(
            pixmap,
            center_x - 4.0,
            dot_y - 1.5,
            8.0,
            3.0,
            1.5,
            color,
        );
    } else {
        paint::fill_circle(pixmap, center_x, dot_y, 2.0, color);
    }
}

fn draw_overflow_glyph(
    pixmap: &mut Pixmap,
    center_x: f32,
    center_y: f32,
    fonts: &Fonts,
    color: Color,
) {
    symbols::draw(
        pixmap,
        Symbol::More,
        center_x,
        center_y,
        24.0,
        color,
        fonts,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_left_cluster(
    pixmap: &mut Pixmap,
    snapshot: &ShellSnapshot,
    palette: &TaskbarPalette,
    w: f32,
    h: f32,
    center_y: f32,
    fonts: &Fonts,
    hits: &mut Vec<HitRegion>,
) {
    let ring_x = 35.0;
    let t = ((w - 1280.0) / (REFERENCE_WIDTH - 1280.0)).clamp(0.0, 1.0);
    let ring_radius = 14.0 + 2.0 * t;
    if snapshot.hover_launcher_ring {
        paint::fill_circle(pixmap, ring_x, center_y, ring_radius + 4.0, palette.hover_ring);
    }
    draw_launcher_ring(pixmap, ring_x, center_y + 0.5, ring_radius);

    hits.push(HitRegion {
        x: 8,
        y: 4,
        width: 50,
        height: h as i32 - 8,
        action: ShellAction::OpenPowerMenu,
    });

    if !snapshot.show_search {
        return;
    }

    if snapshot.hover_search {
        paint::fill_rounded_rect(
            pixmap,
            68.0,
            center_y - 17.0,
            (left_reserve(w, true) - 68.0).max(24.0) - 6.0,
            34.0,
            10.0,
            palette.hover,
        );
    }

    paint::fill_rounded_rect(
        pixmap,
        62.0,
        center_y - 15.5,
        1.0,
        31.0,
        0.5,
        palette.separator,
    );
    symbols::draw(
        pixmap,
        Symbol::Search,
        82.0,
        center_y,
        18.5,
        palette.ink_search,
        fonts,
    );
    if w >= 760.0 {
        let scale = snapshot.text_scale.clamp(0.75, 2.0);
        fonts.draw_centered(
            pixmap,
            FontWeight::SemiBold,
            tr("搜索"),
            98.0,
            center_y,
            16.0 * scale,
            palette.ink_search,
            TextAlign::Left,
        );
    }
    hits.push(HitRegion {
        x: 68,
        y: 4,
        width: (left_reserve(w, true) - 68.0).max(24.0).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::FocusSearch,
    });
}

fn draw_tray(
    pixmap: &mut Pixmap,
    snapshot: &ShellSnapshot,
    palette: &TaskbarPalette,
    layout: &TrayLayout,
    h: f32,
    center_y: f32,
    fonts: &Fonts,
    hits: &mut Vec<HitRegion>,
    width: i32,
) {
    let m = layout.metrics;
    let ink = palette.ink;

    // Each tray affordance owns its own hover material. Hovering the battery
    // group must not light up the clock, bell or avatar, and the right-hand
    // side of the bar must respond just like the left and centre groups.
    match snapshot.hover_tray {
        TrayHover::Chevron => draw_tray_hover(
            pixmap,
            layout.chevron_x - 4.0,
            center_y - 16.0,
            m.chevron + 8.0,
            32.0,
            8.0,
            palette.hover,
        ),
        TrayHover::Ime => {
            let extent = m.ime + 10.0;
            draw_tray_hover(
                pixmap,
                layout.ime_x - 5.0,
                center_y - extent * 0.5,
                extent,
                extent,
                9.0,
                palette.hover,
            );
        }
        TrayHover::Keyboard => {
            let extent = m.keyboard + 10.0;
            draw_tray_hover(
                pixmap,
                layout.keyboard_x - 5.0,
                center_y - extent * 0.5,
                extent,
                extent,
                9.0,
                palette.hover,
            );
        }
        TrayHover::Status => draw_tray_hover(
            pixmap,
            layout.sep_speaker_x + 4.0,
            center_y - 16.0,
            layout.sep_clock_x - layout.sep_speaker_x - 8.0,
            32.0,
            10.0,
            palette.hover,
        ),
        TrayHover::Clock | TrayHover::Bell => draw_tray_hover(
            pixmap,
            layout.clock_x - 6.0,
            center_y - 18.0,
            layout.bell_x + m.bell + 7.0 - (layout.clock_x - 6.0),
            36.0,
            9.0,
            palette.hover,
        ),
        TrayHover::Avatar => paint::fill_circle(
            pixmap,
            layout.avatar_x + m.avatar * 0.5,
            center_y,
            m.avatar * 0.5 + 4.0,
            palette.hover,
        ),
        TrayHover::None => {}
    }

    let chevron_cx = layout.chevron_x + m.chevron * 0.5;
    symbols::draw(
        pixmap,
        Symbol::ChevronUp,
        chevron_cx,
        center_y,
        m.chevron,
        ink,
        fonts,
    );
    draw_tray_separator(pixmap, layout.sep_speaker_x, center_y, palette.separator);
    draw_tray_separator(pixmap, layout.sep_clock_x, center_y, palette.separator);

    // Show-desktop sliver at the far right edge.
    paint::fill_rounded_rect(pixmap, width as f32 - 6.0, center_y - 13.0, 1.2, 26.0, 0.6, palette.separator);

    // Input-language badge.
    let ime_cx = layout.ime_x + m.ime * 0.5;
    paint::fill_rounded_rect(
        pixmap,
        layout.ime_x,
        center_y - m.ime * 0.5,
        m.ime,
        m.ime,
        m.ime * 0.24,
        rgba([28, 43, 49], 255),
    );
    paint::stroke_rounded_rect(
        pixmap,
        layout.ime_x + 0.5,
        center_y - m.ime * 0.5 + 0.5,
        m.ime - 1.0,
        m.ime - 1.0,
        m.ime * 0.22,
        rgba([255, 255, 255], 46),
        0.8,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::SemiBold,
        snapshot.input_layout.badge(),
        ime_cx,
        center_y,
        m.ime * 0.56,
        rgba([248, 250, 250], 255),
        TextAlign::Center,
    );

    let keyboard_cx = layout.keyboard_x + m.keyboard * 0.5;
    symbols::draw(
        pixmap,
        Symbol::Keyboard,
        keyboard_cx,
        center_y,
        m.keyboard,
        ink,
        fonts,
    );

    let speaker_cx = layout.speaker_x + m.speaker * 0.5;
    symbols::draw(
        pixmap,
        super::flyouts::volume_symbol(snapshot.control),
        speaker_cx,
        center_y,
        m.speaker,
        ink,
        fonts,
    );

    let wifi_cx = layout.wifi_x + m.wifi * 0.5;
    match snapshot.network {
        NetworkStatus::Wifi(level) => {
            symbols::draw_wifi(pixmap, level, wifi_cx, center_y, m.wifi, ink, fonts);
        }
        NetworkStatus::Wired => draw_wired(pixmap, wifi_cx, center_y, m.wifi, ink),
        NetworkStatus::Offline => {
            symbols::draw(pixmap, Symbol::WifiOff, wifi_cx, center_y, m.wifi, ink, fonts);
        }
    }

    if snapshot.battery_present {
        symbols::draw(
            pixmap,
            Symbol::Battery,
            layout.battery_x + m.battery * 0.5,
            center_y,
            m.battery,
            ink,
            fonts,
        );
        // Amber charging/status dot that sits between the battery and clock
        // separator in the supplied reference. It is part of the battery group,
        // so machines without a battery never show it.
        paint::fill_circle(
            pixmap,
            layout.sep_clock_x - 9.0,
            center_y - 0.5,
            3.8,
            rgba([252, 174, 18], 255),
        );
    }

    let clock_right = layout.clock_x + m.clock;
    fonts.draw_centered(
        pixmap,
        FontWeight::SemiBold,
        &snapshot.time,
        clock_right,
        center_y - 7.5,
        m.time_px,
        palette.ink,
        TextAlign::Right,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &snapshot.date,
        clock_right,
        center_y + 9.0,
        m.date_px,
        palette.ink_soft,
        TextAlign::Right,
    );

    let bell_cx = layout.bell_x + m.bell * 0.5;
    symbols::draw(
        pixmap,
        if snapshot.dnd {
            Symbol::BellSlash
        } else {
            Symbol::Bell
        },
        bell_cx,
        center_y,
        m.bell,
        ink,
        fonts,
    );
    if !snapshot.dnd {
        paint::fill_circle(
            pixmap,
            bell_cx + m.bell * 0.52,
            center_y - m.bell * 0.46,
            m.bell * 0.20 + 0.8,
            rgba([255, 255, 255], 220),
        );
        paint::fill_circle(
            pixmap,
            bell_cx + m.bell * 0.52,
            center_y - m.bell * 0.46,
            m.bell * 0.20,
            rgba([255, 48, 64], 255),
        );
    }

    let avatar_cx = layout.avatar_x + m.avatar * 0.5;
    draw_avatar(pixmap, avatar_cx, center_y, m.avatar * 0.5);

    // Every tray affordance has its own action; the gaps between them only
    // consume clicks. Only speaker / Wi-Fi / battery opens Control Center.
    hits.push(HitRegion {
        x: layout.left.floor() as i32,
        y: 4,
        width: (width - layout.left.floor() as i32).max(0),
        height: h as i32 - 8,
        action: ShellAction::Consume,
    });
    hits.push(HitRegion {
        x: (layout.chevron_x - 4.0).floor() as i32,
        y: 4,
        width: (m.chevron + 8.0).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayChevron,
    });
    hits.push(HitRegion {
        x: (layout.ime_x - 4.0).floor() as i32,
        y: 4,
        width: (m.ime + 8.0).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayIme,
    });
    hits.push(HitRegion {
        x: (layout.keyboard_x - 4.0).floor() as i32,
        y: 4,
        width: (m.keyboard + 8.0).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayKeyboard,
    });
    hits.push(HitRegion {
        x: (layout.sep_speaker_x + m.sep + 4.0).ceil() as i32,
        y: 4,
        width: ((layout.sep_clock_x - layout.sep_speaker_x - m.sep - 8.0).max(0.0)).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayStatus,
    });
    // Date, time and the bell are one control.
    hits.push(HitRegion {
        x: (layout.clock_x - 6.0).floor() as i32,
        y: 4,
        width: (layout.bell_x + m.bell + 7.0 - (layout.clock_x - 6.0)).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayClock,
    });
    hits.push(HitRegion {
        x: (layout.avatar_x - 2.0).floor() as i32,
        y: 4,
        width: (m.avatar + 4.0).round() as i32,
        height: h as i32 - 8,
        action: ShellAction::OpenTrayProfile,
    });
    hits.push(HitRegion {
        x: width - 9,
        y: 0,
        width: 9,
        height: h as i32,
        action: ShellAction::ShowDesktop,
    });
}

/// The wired connection: a monitor with an Ethernet plug. HM Symbol has no such
/// glyph, so it is drawn on a 556 × 478 grid taken from the reference artwork.
fn draw_wired(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, ink: Color) {
    use jiuxiao_gfx::{FillRule, LineCap, Paint, PathBuilder, Stroke};

    fn polygon(path: &mut PathBuilder, points: &[(f32, f32)]) {
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
        path.close();
    }

    // As wide on the bar as the Wi-Fi glyph it replaces.
    let scale = size * 0.90 / 556.0;
    let place = Transform::from_row(scale, 0.0, 0.0, scale, cx - 536.0 * scale, cy - 516.0 * scale);
    let mut paint = Paint::default();
    paint.set_color(ink);
    paint.anti_alias = true;

    // Screen outline, open where the plug sits.
    let mut screen = PathBuilder::new();
    screen.move_to(746.0, 450.0);
    screen.line_to(746.0, 362.0);
    screen.quad_to(746.0, 297.0, 681.0, 297.0);
    screen.line_to(343.0, 297.0);
    screen.quad_to(278.0, 297.0, 278.0, 362.0);
    screen.line_to(278.0, 596.0);
    screen.quad_to(278.0, 661.0, 343.0, 661.0);
    screen.line_to(598.0, 661.0);
    if let Some(path) = screen.finish() {
        let stroke = Stroke { width: 40.0, ..Stroke::default() };
        pixmap.stroke_path(&path, &paint, &stroke, place, None);
    }

    let mut base = PathBuilder::new();
    base.move_to(352.0, 738.0);
    base.line_to(637.0, 738.0);
    if let Some(path) = base.finish() {
        let stroke = Stroke { width: 34.0, line_cap: LineCap::Round, ..Stroke::default() };
        pixmap.stroke_path(&path, &paint, &stroke, place, None);
    }

    // Plug body with the socket cut out of it and four contacts inside.
    let mut plug = PathBuilder::new();
    plug.move_to(654.0, 485.0);
    plug.line_to(792.0, 485.0);
    plug.quad_to(814.0, 485.0, 814.0, 507.0);
    plug.line_to(814.0, 659.0);
    plug.quad_to(814.0, 681.0, 792.0, 681.0);
    plug.line_to(654.0, 681.0);
    plug.quad_to(632.0, 681.0, 632.0, 659.0);
    plug.line_to(632.0, 507.0);
    plug.quad_to(632.0, 485.0, 654.0, 485.0);
    plug.close();
    polygon(
        &mut plug,
        &[
            (664.0, 517.0), (781.0, 517.0), (781.0, 597.0), (758.0, 597.0),
            (758.0, 613.0), (737.0, 613.0), (737.0, 629.0), (704.0, 629.0),
            (704.0, 613.0), (687.0, 613.0), (687.0, 597.0), (664.0, 597.0),
        ],
    );
    for x in [681.0, 705.0, 729.0, 752.0] {
        polygon(&mut plug, &[(x, 531.0), (x + 12.0, 531.0), (x + 12.0, 554.0), (x, 554.0)]);
    }
    if let Some(path) = plug.finish() {
        pixmap.fill_path(&path, &paint, FillRule::EvenOdd, place, None);
    }

    // Strain relief and cable.
    let mut cable = PathBuilder::new();
    polygon(
        &mut cable,
        &[
            (687.0, 681.0), (759.0, 681.0), (759.0, 697.0), (750.0, 706.0),
            (738.0, 706.0), (738.0, 755.0), (707.0, 755.0), (707.0, 706.0),
            (696.0, 706.0), (687.0, 697.0),
        ],
    );
    if let Some(path) = cable.finish() {
        pixmap.fill_path(&path, &paint, FillRule::Winding, place, None);
    }
}

fn draw_tray_hover(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    color: Color,
) {
    if width > 0.0 && height > 0.0 {
        paint::fill_rounded_rect(pixmap, x, y, width, height, radius, color);
    }
}

fn draw_tray_separator(pixmap: &mut Pixmap, x: f32, center_y: f32, color: Color) {
    paint::fill_rounded_rect(
        pixmap,
        x - 0.6,
        center_y - 13.0,
        1.2,
        26.0,
        0.6,
        color,
    );
}

/// Hand-drawn launcher ring at the far left of the taskbar. It is an open
/// annulus, not a filled round button: the background remains visible through
/// the centre, as in the supplied reference. The teal-grey gradient keeps the
/// icon in the same family as the rest of the bar while preserving contrast.
fn draw_launcher_ring(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32) {
    let stroke_width = (radius * 0.33).clamp(4.2, 5.3);
    let center_radius = (radius - stroke_width * 0.5).max(1.0);
    let Some(path) = PathBuilder::from_circle(cx, cy, center_radius) else {
        return;
    };
    let Some(shader) = paint::linear_shader(
        cx - radius,
        cy - radius,
        cx + radius,
        cy + radius,
        vec![
            (0.0, rgba([70, 102, 112], 252)),
            (0.45, rgba([46, 77, 86], 252)),
            (1.0, rgba([83, 114, 123], 252)),
        ],
    ) else {
        return;
    };
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    let stroke = jiuxiao_gfx::Stroke {
        width: stroke_width,
        line_cap: jiuxiao_gfx::LineCap::Round,
        line_join: jiuxiao_gfx::LineJoin::Round,
        ..jiuxiao_gfx::Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Colour palette measured from the supplied profile sphere. It is a 9×9 grid
/// across the inner ball (top to bottom), bilinearly interpolated below and
/// rendered by our own software pixels — never by an icon font or image asset.
const AVATAR_PALETTE: [[[u8; 3]; 9]; 9] = [
    [
        [178, 169, 198],
        [205, 144, 221],
        [222, 116, 214],
        [238, 133, 189],
        [246, 161, 141],
        [240, 167, 112],
        [226, 170, 111],
        [209, 178, 147],
        [177, 184, 177],
    ],
    [
        [200, 144, 231],
        [221, 119, 246],
        [241, 140, 246],
        [249, 151, 234],
        [252, 160, 207],
        [254, 182, 157],
        [255, 197, 113],
        [241, 189, 105],
        [205, 181, 145],
    ],
    [
        [206, 117, 247],
        [224, 142, 253],
        [238, 165, 254],
        [244, 165, 244],
        [247, 165, 227],
        [246, 173, 193],
        [253, 199, 135],
        [253, 203, 104],
        [231, 189, 115],
    ],
    [
        [203, 120, 252],
        [222, 163, 255],
        [230, 173, 254],
        [233, 171, 248],
        [236, 170, 232],
        [237, 176, 209],
        [247, 198, 166],
        [249, 207, 121],
        [229, 196, 125],
    ],
    [
        [194, 123, 251],
        [210, 168, 254],
        [216, 179, 255],
        [216, 180, 250],
        [213, 182, 239],
        [209, 187, 225],
        [217, 198, 202],
        [217, 202, 181],
        [187, 183, 171],
    ],
    [
        [177, 122, 250],
        [197, 167, 255],
        [200, 183, 254],
        [195, 186, 251],
        [174, 188, 249],
        [155, 185, 249],
        [139, 178, 247],
        [133, 166, 235],
        [137, 154, 208],
    ],
    [
        [156, 117, 244],
        [171, 150, 251],
        [178, 173, 255],
        [162, 178, 255],
        [142, 175, 255],
        [131, 172, 254],
        [120, 164, 251],
        [108, 147, 242],
        [114, 138, 212],
    ],
    [
        [155, 145, 232],
        [137, 130, 242],
        [134, 148, 247],
        [126, 157, 250],
        [113, 158, 249],
        [107, 156, 251],
        [97, 142, 243],
        [95, 129, 229],
        [149, 170, 215],
    ],
    [
        [145, 155, 204],
        [142, 153, 233],
        [108, 129, 234],
        [96, 133, 237],
        [87, 130, 235],
        [84, 125, 230],
        [80, 119, 214],
        [146, 169, 223],
        [156, 178, 202],
    ],
];

fn avatar_palette(qx: f32, qy: f32) -> [f32; 3] {
    let gx = ((qx.clamp(-0.8, 0.8) + 0.8) / 0.2).clamp(0.0, 8.0);
    let gy = ((qy.clamp(-0.8, 0.8) + 0.8) / 0.2).clamp(0.0, 8.0);
    let ix = gx.floor() as usize;
    let iy = gy.floor() as usize;
    let fx = gx - ix as f32;
    let fy = gy - iy as f32;
    let ix1 = (ix + 1).min(8);
    let iy1 = (iy + 1).min(8);
    let mut out = [0.0_f32; 3];
    for channel in 0..3 {
        let top = f32::from(AVATAR_PALETTE[iy][ix][channel]) * (1.0 - fx)
            + f32::from(AVATAR_PALETTE[iy][ix1][channel]) * fx;
        let bottom = f32::from(AVATAR_PALETTE[iy1][ix][channel]) * (1.0 - fx)
            + f32::from(AVATAR_PALETTE[iy1][ix1][channel]) * fx;
        out[channel] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

fn avatar_outer_fraction() -> f32 {
    0.86
}

/// Sample one point of the profile sphere. `u`/`v` are normalised to the outer
/// radius and `rho` is the normalised radial distance. The inner ball uses the
/// measured colour field; the outer band is the translucent glass halo.
fn sample_avatar(u: f32, v: f32, rho: f32) -> ([f32; 3], f32) {
    let inner = avatar_outer_fraction();
    if rho < inner {
        let mut rgb = avatar_palette(u / inner, v / inner);
        // Soft, broad specular highlight in the upper-left quadrant.
        let highlight =
            (-(((u + 0.30) * (u + 0.30) + (v + 0.28) * (v + 0.28)) / (2.0 * 0.30 * 0.30))).exp();
        let blend = (0.11 * highlight).clamp(0.0, 0.2);
        for (channel, target) in [252.0_f32, 241.0, 255.0].into_iter().enumerate() {
            rgb[channel] += (target - rgb[channel]) * blend;
        }
        return (rgb, 1.0);
    }

    let t = ((rho - inner) / (1.0 - inner)).clamp(0.0, 1.0);
    let up = ((0.5 - v * 0.5).clamp(0.0, 1.0)).powi(2);
    let mut rgb = [
        186.0 + (224.0 - 186.0) * up,
        198.0 + (218.0 - 198.0) * up,
        240.0 + (246.0 - 240.0) * up,
    ];
    let warm = (u.max(0.0) * 0.85 + (-v).max(0.0) * 0.85).clamp(0.0, 1.0)
        * (1.0 - t).max(0.0)
        * 0.42;
    for (channel, target) in [246.0_f32, 220.0, 214.0].into_iter().enumerate() {
        rgb[channel] += (target - rgb[channel]) * warm;
    }
    (rgb, 0.82 * (1.0 - t).powf(0.75))
}

/// Hand-drawn iridescent profile sphere at the right edge of the taskbar. The
/// 4×4 supersampled renderer composites a measured nine-by-nine colour field
/// with a translucent glass halo; it deliberately does not use a symbol-font
/// glyph or a bitmap asset.
fn draw_avatar(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32) {
    if radius <= 0.0 {
        return;
    }
    let size = (radius * 2.0).ceil() as u32 + 4;
    // Direct pixel painting needs a CPU target; upload it once into the GPU
    // taskbar instead of forcing a GPU->CPU readback on every shell redraw.
    let Some(mut art) = Pixmap::new_raster(size, size) else {
        return;
    };
    let half = size as f32 * 0.5;
    let data = art.data_mut();
    for py in 0..size {
        for px in 0..size {
            let mut sums = [0.0_f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let dx = px as f32 + (sx as f32 + 0.5) / 4.0 - half;
                    let dy = py as f32 + (sy as f32 + 0.5) / 4.0 - half;
                    let rho = (dx * dx + dy * dy).sqrt() / radius;
                    if rho >= 1.0 {
                        continue;
                    }
                    let u = dx / radius;
                    let v = dy / radius;
                    let (rgb, alpha) = sample_avatar(u, v, rho);
                    sums[0] += rgb[0] * alpha;
                    sums[1] += rgb[1] * alpha;
                    sums[2] += rgb[2] * alpha;
                    sums[3] += alpha;
                }
            }
            let alpha = sums[3] / 16.0;
            if alpha <= 0.0 {
                continue;
            }
            let offset = ((py * size + px) * 4) as usize;
            data[offset] = (sums[0] / 16.0).round().clamp(0.0, 255.0) as u8;
            data[offset + 1] = (sums[1] / 16.0).round().clamp(0.0, 255.0) as u8;
            data[offset + 2] = (sums[2] / 16.0).round().clamp(0.0, 255.0) as u8;
            data[offset + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    pixmap.draw_pixmap(
        (cx - half).round() as i32,
        (cy - half).round() as i32,
        art.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

// ---------------------------------------------------------------------------
// Shell-control artwork (not application icons)
// ---------------------------------------------------------------------------

fn system_icon_art(icon: SystemIcon, fonts: &Fonts) -> Pixmap {
    let mut canvas = Pixmap::new_raster(52, 52).expect("fixed icon canvas");
    let builtin = match icon {
        SystemIcon::Start => "org.jiuxiao.launchpad",
        SystemIcon::TaskView => "org.jiuxiao.taskview",
    };
    if let Some(tile) = icons::builtin_icon_pixmap(builtin, 40) {
        canvas.draw_pixmap(
            6,
            6,
            tile.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        return canvas;
    }
    let mut tile = Pixmap::new_raster(40, 40).expect("fixed icon tile");
    match icon {
        SystemIcon::Start => draw_start(&mut tile, fonts),
        SystemIcon::TaskView => draw_task_view(&mut tile, fonts),
    }
    canvas.draw_pixmap(
        6,
        6,
        tile.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    canvas
}

fn tile_gradient(
    tile: &mut Pixmap,
    top_left: [u8; 3],
    bottom_right: [u8; 3],
    border_alpha: u8,
) {
    if let Some(shader) = paint::linear_shader(
        0.0,
        0.0,
        40.0,
        40.0,
        vec![
            (0.0, rgba(top_left, 255)),
            (1.0, rgba(bottom_right, 255)),
        ],
    ) {
        paint::fill_rounded_rect_gradient(tile, 0.0, 0.0, 40.0, 40.0, 10.0, shader);
    }
    paint::stroke_rounded_rect(
        tile,
        0.6,
        0.6,
        38.8,
        38.8,
        9.4,
        rgba([255, 255, 255], border_alpha),
        1.0,
    );
}

fn draw_start(tile: &mut Pixmap, fonts: &Fonts) {
    tile_gradient(tile, [44, 137, 255], [12, 74, 208], 70);
    if let Some(shader) = paint::radial_shader(
        12.0,
        10.0,
        28.0,
        vec![
            (0.0, rgba([123, 196, 255], 90)),
            (0.55, rgba([60, 140, 255], 25)),
            (1.0, rgba([12, 70, 200], 0)),
        ],
    ) {
        let mut paint = Paint::default();
        paint.shader = shader;
        if let Some(path) = paint::rounded_rect(0.0, 0.0, 40.0, 40.0, 10.0) {
            tile.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    symbols::draw(
        tile,
        Symbol::Start,
        20.0,
        20.0,
        21.0,
        rgba([255, 255, 255], 250),
        fonts,
    );
    paint::fill_rounded_rect(tile, 6.0, 3.0, 28.0, 3.0, 1.5, rgba([255, 255, 255], 32));
}

fn draw_task_view(tile: &mut Pixmap, fonts: &Fonts) {
    tile_gradient(tile, [199, 111, 235], [136, 57, 214], 60);
    symbols::draw(
        tile,
        Symbol::TaskView,
        20.0,
        20.0,
        23.0,
        rgba([255, 248, 255], 250),
        fonts,
    );
    paint::fill_rounded_rect(tile, 5.0, 4.0, 30.0, 3.0, 1.5, rgba([255, 255, 255], 26));
}

// ---------------------------------------------------------------------------
// Overflow menu
// ---------------------------------------------------------------------------

pub fn render_overflow_overlay(
    snapshot: &ShellSnapshot,
    width: i32,
    height: i32,
    fonts: &Fonts,
    icons: &mut IconCache,
) -> Option<OverlayFrame> {
    let palette = taskbar_palette(snapshot.dark);
    let layout = taskbar_layout(snapshot, width);
    if layout.hidden_apps.is_empty() {
        return None;
    }
    let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
    let mut hits = vec![HitRegion {
        x: 0,
        y: 0,
        width: width.max(1),
        height: height.max(1),
        action: ShellAction::CloseOverlay,
    }];

    let pages = layout.hidden_apps.len().div_ceil(OVERFLOW_PAGE_SIZE).max(1);
    let page = snapshot.taskbar_overflow_page.min(pages - 1);
    let page_apps = &layout.hidden_apps[page * OVERFLOW_PAGE_SIZE..]
        [..(layout.hidden_apps.len() - page * OVERFLOW_PAGE_SIZE).min(OVERFLOW_PAGE_SIZE)];
    let rows = page_apps.len().div_ceil(OVERFLOW_COLUMNS).max(1);
    let cell_w = 54.0;
    let cell_h = 64.0;
    let padding = 12.0;
    let header_h = 30.0;
    let footer_h = if pages > 1 { 30.0 } else { 0.0 };
    let panel_w = padding * 2.0 + OVERFLOW_COLUMNS as f32 * cell_w;
    let panel_h = padding * 2.0 + header_h + rows as f32 * cell_h + footer_h;
    let w = width as f32;
    let h = height as f32;
    let taskbar_h = snapshot.taskbar_height.clamp(40, 96) as f32;
    let panel_right = (layout.overflow_center_x.unwrap_or(w - 360.0) + 190.0)
        .min(w - 12.0)
        .max(panel_w + 12.0);
    let panel_left = panel_right - panel_w;
    let panel_top = match snapshot.taskbar_position {
        TaskbarPosition::Bottom => {
            let top = (h - taskbar_h - 12.0 - panel_h).max(8.0);
            top
        }
        TaskbarPosition::Top => {
            let top = taskbar_h + 12.0;
            top
        }
    };
    let panel_rect = Rect::from_xywh(panel_left, panel_top, panel_w, panel_h)?;

    paint::fill_rounded_rect(
        &mut pixmap,
        panel_left,
        panel_top,
        panel_w,
        panel_h,
        16.0,
        palette.panel,
    );
    paint::stroke_rounded_rect(
        &mut pixmap,
        panel_left + 0.55,
        panel_top + 0.55,
        panel_w - 1.1,
        panel_h - 1.1,
        15.5,
        palette.panel_border,
        1.0,
    );
    hits.push(HitRegion {
        x: panel_rect.left() as i32,
        y: panel_rect.top() as i32,
        width: panel_rect.width() as i32,
        height: panel_rect.height() as i32,
        action: ShellAction::Consume,
    });

    fonts.draw(
        &mut pixmap,
        FontWeight::SemiBold,
        tr("更多应用"),
        panel_left + padding,
        panel_top + padding + 18.0,
        14.0,
        palette.ink,
        TextAlign::Left,
    );
    fonts.draw(
        &mut pixmap,
        FontWeight::Regular,
        &trf("{0} 个", &[&layout.hidden_apps.len()]),
        panel_left + panel_w - padding,
        panel_top + padding + 18.0,
        11.0,
        palette.ink_soft,
        TextAlign::Right,
    );
    paint::fill_rounded_rect(
        &mut pixmap,
        panel_left + padding,
        panel_top + padding + header_h - 6.0,
        panel_w - padding * 2.0,
        1.0,
        0.5,
        palette.panel_divider,
    );

    let grid_top = panel_top + padding + header_h;
    for (index, id) in page_apps.iter().enumerate() {
        let Some(app) = snapshot.apps.iter().find(|app| &app.id == id) else {
            continue;
        };
        let column = index % OVERFLOW_COLUMNS;
        let row = index / OVERFLOW_COLUMNS;
        let cell_x = panel_left + padding + column as f32 * cell_w;
        let cell_y = grid_top + row as f32 * cell_h;
        let icon = icons.get(app.icon.as_deref(), &app.name, 32, fonts);
        let center_x = cell_x + cell_w * 0.5;
        pixmap.draw_pixmap(
            (center_x - 16.0).round() as i32,
            (cell_y + 6.0).round() as i32,
            icon.as_ref().as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        if app.running > 0 {
            paint::fill_circle(
                &mut pixmap,
                center_x,
                cell_y + 43.0,
                1.8,
                palette.ink,
            );
        }
        let label = fonts.fit(FontWeight::Medium, &app.name, 10.5, cell_w - 6.0);
        fonts.draw_centered(
            &mut pixmap,
            FontWeight::Medium,
            &label,
            center_x,
            cell_y + 52.0,
            10.5,
            palette.ink,
            TextAlign::Center,
        );
        hits.push(HitRegion {
            x: cell_x.round() as i32,
            y: (cell_y + 2.0).round() as i32,
            width: cell_w.round() as i32,
            height: (cell_h - 4.0).round() as i32,
            action: ShellAction::ActivateApp(id.clone()),
        });
    }

    if pages > 1 {
        let footer_y = grid_top + rows as f32 * cell_h + 4.0;
        let arrow_w = 28.0;
        let left_x = panel_left + padding;
        let right_x = panel_left + panel_w - padding - arrow_w;
        let page_label = format!("{} / {}", page + 1, pages);
        fonts.draw_centered(
            &mut pixmap,
            FontWeight::Medium,
            &page_label,
            panel_left + panel_w * 0.5,
            footer_y + 12.0,
            11.0,
            palette.ink_soft,
            TextAlign::Center,
        );
        if page > 0 {
            paint::fill_rounded_rect(
                &mut pixmap,
                left_x,
                footer_y,
                arrow_w,
                24.0,
                7.0,
                palette.pill,
            );
            symbols::draw(
                &mut pixmap,
                Symbol::ArrowLeft,
                left_x + arrow_w * 0.5,
                footer_y + 12.0,
                16.0,
                palette.ink,
                fonts,
            );
            hits.push(HitRegion {
                x: left_x.round() as i32,
                y: footer_y.round() as i32,
                width: arrow_w.round() as i32,
                height: 24,
                action: ShellAction::TaskbarOverflowPage(-1),
            });
        }
        if page + 1 < pages {
            paint::fill_rounded_rect(
                &mut pixmap,
                right_x,
                footer_y,
                arrow_w,
                24.0,
                7.0,
                palette.pill,
            );
            symbols::draw(
                &mut pixmap,
                Symbol::ArrowRight,
                right_x + arrow_w * 0.5,
                footer_y + 12.0,
                16.0,
                palette.ink,
                fonts,
            );
            hits.push(HitRegion {
                x: right_x.round() as i32,
                y: footer_y.round() as i32,
                width: arrow_w.round() as i32,
                height: 24,
                action: ShellAction::TaskbarOverflowPage(1),
            });
        }
    }

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::TaskbarOverflow,
            panel: None,
            preview_thumbs: Vec::new(),
        })
}

// ---------------------------------------------------------------------------
// Primitive helpers
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::shell::AppView;

    fn app(id: &str, running: usize) -> AppView {
        AppView {
            id: id.into(),
            name: id.into(),
            icon: None,
            running,
            active: false,
        }
    }

    #[test]
    fn default_pins_are_extended_by_running_apps_without_a_cap() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..30)
            .map(|index| app(&format!("app{index}.desktop"), 1))
            .collect();
        snapshot.pinned.clear();
        let apps = taskbar_apps(&snapshot);
        assert_eq!(apps.len(), 30);
        assert_eq!(apps[0].id, "app0.desktop");
        assert_eq!(apps[29].id, "app29.desktop");
    }

    #[test]
    fn reference_width_taskview_and_apps_are_centred() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..11)
            .map(|index| app(&format!("app{index}.desktop"), 0))
            .collect();
        snapshot.pinned = snapshot.apps.iter().map(|app| app.id.clone()).collect();
        let layout = taskbar_layout(&snapshot, 1618);
        assert_eq!(layout.buttons.len(), 13);
        assert!(matches!(layout.buttons[0], TaskbarButton::Start));
        assert!(matches!(layout.buttons[1], TaskbarButton::TaskView));
        assert!(layout.hidden_apps.is_empty());
        assert!((layout.slot - REFERENCE_SLOT).abs() < 0.1);
        let launchpad_center = layout.group_left + layout.slot * 0.5;
        assert!(
            (launchpad_center - 482.6).abs() < 1.5,
            "launchpad centre {launchpad_center}"
        );
        let taskview_center = layout.group_left + layout.slot * 1.5;
        assert!(
            (taskview_center - 535.8).abs() < 1.5,
            "taskview centre {taskview_center}"
        );
        let first_app_center = layout.group_left + layout.slot * 2.5;
        assert!(
            (first_app_center - 589.0).abs() < 1.5,
            "first app centre {first_app_center}"
        );
        assert!(layout.divider_x.is_some());
    }

    #[test]
    fn launcher_ring_and_avatar_are_hand_drawn_artwork() {
        let mut ring = Pixmap::new(80, 80).unwrap();
        draw_launcher_ring(&mut ring, 40.0, 40.0, 16.0);
        let pixels = ring.data();
        assert_eq!(pixels[(40 * 80 + 40) * 4 + 3], 0, "ring stays hollow");
        let top = &pixels[(26 * 80 + 40) * 4..(26 * 80 + 40) * 4 + 4];
        assert!(top[3] >= 250, "the ring itself is opaque");
        assert!(top[1] > top[0] && top[2] > top[0], "ring stays teal-grey");

        let mut avatar = Pixmap::new(80, 80).unwrap();
        draw_avatar(&mut avatar, 40.0, 40.0, 32.0);
        let pixels = avatar.data();
        assert_eq!(pixels[3], 0, "corners outside the sphere stay transparent");
        let pink = &pixels[((28 * 80 + 28) * 4)..((28 * 80 + 28) * 4 + 4)];
        let blue = &pixels[((56 * 80 + 56) * 4)..((56 * 80 + 56) * 4 + 4)];
        assert!(pink[0] > blue[0], "upper-left sphere must be warmer than blue base");
        assert!(
            blue[2] - blue[0] > pink[2] - pink[0],
            "lower sphere must be more blue-dominant than the pink top"
        );
    }

    #[test]
    fn battery_slot_is_removed_when_the_machine_has_no_battery() {
        let metrics = tray_metrics(1618.0);
        let with_battery = TrayLayout::new(metrics, 1618.0, true);
        let without_battery = TrayLayout::new(metrics, 1618.0, false);
        assert!(without_battery.left > with_battery.left);
        assert!(without_battery.left - with_battery.left > metrics.battery);
    }

    #[test]
    fn tray_controls_have_specific_actions_and_hover_material() {
        let snapshot = ShellSnapshot::sample(false);
        let fonts = Fonts::new();
        let mut icons = IconCache::new(Vec::new());
        let mut art_cache = HashMap::new();
        let frame = render_taskbar(&snapshot, 1618, &fonts, &mut icons, &mut art_cache)
            .expect("taskbar frame");
        let metrics = tray_metrics(1618.0);
        let tray = TrayLayout::new(metrics, 1618.0, true);
        assert!(tray.sep_speaker_x < tray.speaker_x);
        assert!(tray.sep_clock_x > tray.battery_x + metrics.battery);
        let cases = [
            (
                tray.chevron_x + metrics.chevron * 0.5,
                ShellAction::OpenTrayChevron,
            ),
            (
                tray.ime_x + metrics.ime * 0.5,
                ShellAction::OpenTrayIme,
            ),
            (
                tray.keyboard_x + metrics.keyboard * 0.5,
                ShellAction::OpenTrayKeyboard,
            ),
            (
                (tray.speaker_x + tray.battery_x + metrics.battery) * 0.5,
                ShellAction::OpenTrayStatus,
            ),
            (tray.clock_x + metrics.clock * 0.5, ShellAction::OpenTrayClock),
            (
                tray.bell_x + metrics.bell * 0.5,
                ShellAction::OpenTrayClock,
            ),
            (
                tray.avatar_x + metrics.avatar * 0.5,
                ShellAction::OpenTrayProfile,
            ),
        ];
        for (x, expected) in cases {
            let action = crate::components::shell::hit_test(&frame.hits, f64::from(x), 32.0);
            assert_eq!(action, Some(expected));
        }

        // Hovering the status group paints only that group: the changed
        // pixels stay between its two separators.
        let mut hovered = snapshot.clone();
        hovered.hover_tray = TrayHover::Status;
        let hovered_frame = render_taskbar(&hovered, 1618, &fonts, &mut icons, &mut art_cache)
            .expect("hovered taskbar frame");
        let base_frame = render_taskbar(&snapshot, 1618, &fonts, &mut icons, &mut art_cache)
            .expect("base taskbar frame");
        let mut min_x = u32::MAX;
        let mut max_x = 0;
        for (index, (base, hover)) in base_frame
            .pixmap
            .data()
            .chunks_exact(4)
            .zip(hovered_frame.pixmap.data().chunks_exact(4))
            .enumerate()
        {
            if base != hover {
                let x = (index as u32) % base_frame.pixmap.width();
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
        assert!(min_x < max_x, "status hover must paint visible pixels");
        assert!(f64::from(min_x) >= f64::from(tray.sep_speaker_x + 3.0));
        assert!(f64::from(max_x) <= f64::from(tray.sep_clock_x - 3.0));

        // The input-language badge and keyboard glyph are separate controls:
        // each hover material must stop at its own glyph.
        for (hover, left, right) in [
            (
                TrayHover::Ime,
                tray.ime_x,
                tray.ime_x + metrics.ime,
            ),
            (
                TrayHover::Keyboard,
                tray.keyboard_x,
                tray.keyboard_x + metrics.keyboard,
            ),
        ] {
            let mut hovered = snapshot.clone();
            hovered.hover_tray = hover;
            let hovered_frame =
                render_taskbar(&hovered, 1618, &fonts, &mut icons, &mut art_cache)
                    .expect("hovered taskbar frame");
            let base_frame = render_taskbar(&snapshot, 1618, &fonts, &mut icons, &mut art_cache)
                .expect("base taskbar frame");
            let mut min_x = u32::MAX;
            let mut max_x = 0;
            for (index, (base, changed)) in base_frame
                .pixmap
                .data()
                .chunks_exact(4)
                .zip(hovered_frame.pixmap.data().chunks_exact(4))
                .enumerate()
            {
                if base != changed {
                    let x = (index as u32) % base_frame.pixmap.width();
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
            assert!(min_x < max_x, "tray hover must paint visible pixels");
            assert!(f64::from(min_x) >= f64::from(left) - 6.0);
            assert!(f64::from(max_x) <= f64::from(right) + 6.0);
        }
    }

    #[test]
    fn full_taskbar_shrinks_then_overflows() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..40)
            .map(|index| app(&format!("app{index}.desktop"), 1))
            .collect();
        snapshot.pinned = snapshot.apps.iter().map(|app| app.id.clone()).collect();
        let layout = taskbar_layout(&snapshot, 1280);
        assert!(layout.slot >= MIN_SLOT - 0.01);
        assert!(!layout.hidden_apps.is_empty());
        assert!(matches!(layout.buttons.last(), Some(TaskbarButton::Overflow)));
        assert!(layout.overflow_center_x.is_some());
        assert!(layout.buttons.len() <= 21);
        for app in &snapshot.apps {
            let visible = layout
                .buttons
                .iter()
                .any(|button| matches!(button, TaskbarButton::App(id) if id == &app.id));
            let hidden = layout.hidden_apps.iter().any(|id| id == &app.id);
            assert!(visible || hidden, "{} must be reachable", app.id);
        }
    }

    #[test]
    fn only_launcher_buttons_open_the_launcher_and_only_status_opens_control_center() {
        let snapshot = ShellSnapshot::sample(false);
        let fonts = Fonts::new();
        let mut icons = IconCache::new(Vec::new());
        let mut art_cache = HashMap::new();
        let frame = render_taskbar(&snapshot, 1618, &fonts, &mut icons, &mut art_cache)
            .expect("taskbar frame");
        let layout = taskbar_layout(&snapshot, 1618);
        let start_x = layout.group_left + layout.slot * 0.5;
        let task_view_x = layout.group_left + layout.slot * 1.5;
        assert_eq!(
            crate::components::shell::hit_test(&frame.hits, f64::from(start_x), 32.0),
            Some(ShellAction::OpenLauncher)
        );
        assert_eq!(
            crate::components::shell::hit_test(&frame.hits, f64::from(task_view_x), 32.0),
            Some(ShellAction::OpenTaskView)
        );
        // The circular button at the far left opens the system power menu.
        assert_eq!(
            crate::components::shell::hit_test(&frame.hits, 33.0, 32.0),
            Some(ShellAction::OpenPowerMenu)
        );
        assert_eq!(
            crate::components::shell::hit_test(&frame.hits, 100.0, 32.0),
            Some(ShellAction::FocusSearch)
        );
        let tray = TrayLayout::new(tray_metrics(1618.0), 1618.0, true);
        let metrics = tray_metrics(1618.0);
        for (x, expected) in [
            (tray.chevron_x + metrics.chevron * 0.5, ShellAction::OpenTrayChevron),
            (tray.ime_x + metrics.ime * 0.5, ShellAction::OpenTrayIme),
            (tray.keyboard_x + metrics.keyboard * 0.5, ShellAction::OpenTrayKeyboard),
            (tray.clock_x + metrics.clock * 0.5, ShellAction::OpenTrayClock),
            (tray.avatar_x + metrics.avatar * 0.5, ShellAction::OpenTrayProfile),
            (1617.0, ShellAction::ShowDesktop),
        ] {
            assert_eq!(
                crate::components::shell::hit_test(&frame.hits, f64::from(x), 32.0),
                Some(expected)
            );
        }
        assert_eq!(
            crate::components::shell::hit_test(
                &frame.hits,
                f64::from((tray.speaker_x + tray.battery_x + metrics.battery) * 0.5),
                32.0,
            ),
            Some(ShellAction::OpenTrayStatus)
        );
    }

    #[test]
    fn overflow_pages_fit_the_panel() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..90)
            .map(|index| app(&format!("app{index}.desktop"), 1))
            .collect();
        snapshot.pinned = snapshot.apps.iter().map(|app| app.id.clone()).collect();
        let layout = taskbar_layout(&snapshot, 1280);
        assert!(layout.hidden_apps.len() > OVERFLOW_PAGE_SIZE);
        assert!(layout.hidden_apps.len().div_ceil(OVERFLOW_PAGE_SIZE) > 1);
    }

    #[test]
    fn system_controls_render_visible_art() {
        for icon in [SystemIcon::Start, SystemIcon::TaskView] {
            let art = system_icon_art(icon, &Fonts::new());
            assert_eq!((art.width(), art.height()), (52, 52));
            let opaque = art
                .data()
                .chunks_exact(4)
                .filter(|pixel| pixel[3] > 200)
                .count();
            assert!(opaque > 700);
        }
    }
}
