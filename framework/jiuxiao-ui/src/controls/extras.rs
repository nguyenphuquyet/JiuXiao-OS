//! Shell and window pieces the existing code did not have. Not wired up yet.

use jiuxiao_gfx::Pixmap;

use super::data::{grid_view, media_thumbnail};
use super::harmony::*;
use super::harmony::{fill, text};
use super::layout::*;
use super::overlay::{dropdown_menu, modal};
use super::paint::fill_circle;
use crate::themes::Palette;
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

pub struct Notice<'a> {
    pub app: &'a str,
    pub title: &'a str,
}

pub fn notification_card(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, n: &Notice) {
    group_container(pm, p, r);
    text(pm, f, n.app, r.x + 16.0, r.y + 18.0, TEXT_CAPTION, p.text_muted, TextAlign::Left);
    text(pm, f, n.title, r.x + 16.0, r.y + 42.0, TEXT_BODY, p.text, TextAlign::Left);
}

pub fn notification_actions(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, actions: &[&str]) -> Vec<RectF> {
    let cells = stack(r, actions.len(), 8.0, false);
    button_group(pm, f, p, r, actions);
    cells
}

/// A collapsed stack: the newest card with a count.
pub fn notification_group(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[Notice]) {
    let Some(first) = items.first() else { return };
    if items.len() > 1 {
        group_container(pm, p, RectF::new(r.x + 12.0, r.y + 8.0, r.width - 24.0, r.height));
    }
    notification_card(pm, f, p, r, first);
    badge(pm, f, p, r.x + r.width - 32.0, r.y + 10.0, items.len() as u32);
}

pub fn clear_all(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF) {
    button(pm, f, p, r, "Clear all", ButtonKind::Text, true);
}

pub fn empty_notifications(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF) {
    let (x, y) = (r.x + r.width * 0.5, r.y + r.height * 0.5);
    text(pm, f, "No notifications", x, y, TEXT_BODY, p.text_muted, TextAlign::Center);
}

pub fn notification_history(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[Notice]) {
    let fits = ((r.height + 8.0) / 72.0) as usize;
    for (i, n) in items.iter().take(fits).enumerate() {
        notification_card(pm, f, p, RectF::new(r.x, r.y + 72.0 * i as f32, r.width, 64.0), n);
    }
}

/// Returns the "Clear all" hit area.
pub fn notification_panel(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[Notice]) -> RectF {
    panel(pm, p, r);
    let clear = RectF::new(r.x + r.width - 108.0, r.y + 8.0, 96.0, 32.0);
    let body = RectF::new(r.x + 12.0, r.y + 48.0, r.width - 24.0, r.height - 60.0);
    if items.is_empty() {
        empty_notifications(pm, f, p, body);
    } else {
        clear_all(pm, f, p, clear);
        notification_history(pm, f, p, body, items);
    }
    clear
}

pub fn notification_indicator(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32) {
    fill_circle(pm, cx, cy, 4.0, p.accent);
}

pub fn desktop_widget(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: &str) {
    glass_card(pm, p, r);
    text(pm, f, title, r.x + 16.0, r.y + 20.0, TEXT_CAPTION, p.text_muted, TextAlign::Left);
    text(pm, f, value, r.x + 16.0, r.y + 52.0, TEXT_HEADLINE, p.text, TextAlign::Left);
}

/// 2 x 2 preview; used for app groups and app folders.
pub fn app_folder(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, icons: &[char]) {
    group_container(pm, p, r);
    let half = (r.width - 24.0) * 0.5;
    for (i, &icon) in icons.iter().take(4).enumerate() {
        let x = r.x + 8.0 + (half + 8.0) * (i % 2) as f32;
        let y = r.y + 8.0 + (half + 8.0) * (i / 2) as f32;
        icon_container(pm, f, p, RectF::new(x, y, half, half), icon);
    }
}

pub fn app_group(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, icons: &[char]) {
    app_folder(pm, f, p, r, icons);
}

pub fn recent_apps(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, apps: &[char]) -> Vec<RectF> {
    grid_view(r, apps.len()).into_iter().zip(apps)
        .map(|(c, &a)| media_thumbnail(pm, f, p, c, a))
        .collect()
}

pub fn recommended_apps(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, apps: &[char]) -> Vec<RectF> {
    let body = section(pm, f, p, r, "Recommended");
    recent_apps(pm, f, p, body, apps)
}

pub fn app_categories(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, names: &[&str], selected: usize) {
    segmented(pm, f, p, r, names, selected);
}

pub fn media_control(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, playing: bool) {
    super::media::mini_player(pm, f, p, r, title, playing);
}

pub fn power_mode_selector(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, selected: usize) {
    segmented(pm, f, p, r, &["Saver", "Balanced", "Performance"], selected);
}

pub fn display_settings_shortcut(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF) {
    group_container(pm, p, r);
    submenu_item(pm, f, p, r, "Display settings", false);
}

pub fn tray_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], hover: usize) {
    dropdown_menu(pm, f, p, r, items, hover);
}

pub fn window_icon(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, symbol: char) {
    icon_container(pm, f, p, RectF::new(x, y, 20.0, 20.0), symbol);
}

pub fn modal_window(pm: &mut Pixmap, p: &Palette, parent: RectF, w: f32, h: f32) -> RectF {
    modal(pm, p, parent, w.min(parent.width), h.min(parent.height))
}

pub fn tiled_windows(area: RectF, count: usize) -> Vec<RectF> {
    let columns = (count as f32).sqrt().ceil().max(1.0) as usize;
    let rows = count.div_ceil(columns).max(1);
    let height = (area.height - 8.0 * (rows - 1) as f32) / rows as f32;
    grid_container(area, count, columns, height, 8.0)
}

pub fn split_windows(area: RectF, ratio: f32) -> (RectF, RectF) {
    split_view(area, ratio.clamp(0.2, 0.8))
}

/// Snap zones: halves, then quarters.
pub fn snap_layout(area: RectF) -> Vec<RectF> {
    let mut zones = stack(area, 2, 0.0, false);
    zones.extend(grid_container(area, 4, 2, area.height * 0.5, 0.0));
    zones
}

/// Tab strip naming the windows of one group.
pub fn window_group(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, titles: &[&str], active: usize) {
    tab_bar(pm, f, p, r, titles, active);
}

/// Moves a window onto the monitor it overlaps most, and keeps it inside.
pub fn place_on_monitor(window: RectF, monitors: &[RectF]) -> RectF {
    let overlap = |m: &RectF| {
        let w = (window.x + window.width).min(m.x + m.width) - window.x.max(m.x);
        let h = (window.y + window.height).min(m.y + m.height) - window.y.max(m.y);
        w.max(0.0) * h.max(0.0)
    };
    let Some(m) = monitors.iter().max_by(|a, b| overlap(a).total_cmp(&overlap(b))) else {
        return window;
    };
    let (w, h) = (window.width.min(m.width), window.height.min(m.height));
    RectF::new(window.x.clamp(m.x, m.x + m.width - w), window.y.clamp(m.y, m.y + m.height - h), w, h)
}
