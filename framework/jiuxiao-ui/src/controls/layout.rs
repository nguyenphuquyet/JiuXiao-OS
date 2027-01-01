//! Navigation and container components. Drawing and geometry only; state,
//! input and clipping stay with the caller.

use jiuxiao_gfx::Pixmap;

use super::harmony::{chevron, divider, fill, label, text};
use super::paint::{draw_polyline, fill_circle, stroke_rounded_rect};
use crate::themes::{with_alpha, Palette};
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

fn rect(x: f32, y: f32, w: f32, h: f32) -> RectF {
    RectF::new(x, y, w, h)
}

/// Equal slices of `r`, horizontal or vertical (Stack).
pub fn stack(r: RectF, count: usize, gap: f32, vertical: bool) -> Vec<RectF> {
    let total = if vertical { r.height } else { r.width };
    let size = ((total - gap * count.saturating_sub(1) as f32) / count.max(1) as f32).max(0.0);
    (0..count)
        .map(|i| {
            let at = (size + gap) * i as f32;
            if vertical { rect(r.x, r.y + at, r.width, size) } else { rect(r.x + at, r.y, size, r.height) }
        })
        .collect()
}

pub fn grid_container(r: RectF, count: usize, columns: usize, row_height: f32, gap: f32) -> Vec<RectF> {
    let columns = columns.max(1);
    let width = (r.width - gap * (columns - 1) as f32) / columns as f32;
    (0..count)
        .map(|i| {
            rect(r.x + (width + gap) * (i % columns) as f32,
                r.y + (row_height + gap) * (i / columns) as f32, width, row_height)
        })
        .collect()
}

/// Each item goes to the currently shortest column.
pub fn masonry(r: RectF, heights: &[f32], columns: usize, gap: f32) -> Vec<RectF> {
    let columns = columns.max(1);
    let width = (r.width - gap * (columns - 1) as f32) / columns as f32;
    let mut bottoms = vec![r.y; columns];
    heights
        .iter()
        .map(|&height| {
            let mut c = 0;
            for i in 1..columns {
                if bottoms[i] < bottoms[c] {
                    c = i;
                }
            }
            let out = rect(r.x + (width + gap) * c as f32, bottoms[c], width, height);
            bottoms[c] += height + gap;
            out
        })
        .collect()
}

/// Returns (first, second) panes separated by a 1 px gap.
pub fn split_view(r: RectF, ratio: f32) -> (RectF, RectF) {
    let first = (r.width * ratio.clamp(0.0, 1.0)).floor();
    (rect(r.x, r.y, first, r.height),
        rect(r.x + first + 1.0, r.y, (r.width - first - 1.0).max(0.0), r.height))
}

/// Centres content and caps its width.
pub fn responsive_container(r: RectF, max_width: f32) -> RectF {
    let width = r.width.min(max_width);
    rect(r.x + (r.width - width) * 0.5, r.y, width, r.height)
}

pub fn content_frame(r: RectF) -> RectF {
    rect(r.x + 24.0, r.y + 24.0, (r.width - 48.0).max(0.0), (r.height - 48.0).max(0.0))
}

/// Draws the corner grip and returns its hit area (Resizable container).
pub fn resize_grip(pm: &mut Pixmap, p: &Palette, r: RectF) -> RectF {
    let (x, y) = (r.x + r.width, r.y + r.height);
    draw_polyline(pm, &[(x - 12.0, y - 4.0), (x - 4.0, y - 12.0)], p.text_subtle, 1.5);
    rect(x - 16.0, y - 16.0, 16.0, 16.0)
}

pub fn surface(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, 0.0, p.panel);
}

pub fn panel(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, RADIUS_CARD, p.panel);
}

pub fn elevated_card(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, rect(r.x, r.y + 4.0, r.width, r.height), RADIUS_CARD, p.shadow);
    fill(pm, r, RADIUS_CARD, p.panel);
}

pub fn floating_panel(pm: &mut Pixmap, p: &Palette, r: RectF) {
    elevated_card(pm, p, r);
    stroke_rounded_rect(pm, r.x, r.y, r.width, r.height, RADIUS_CARD, p.panel_border, 1.0);
}

/// Translucent card. Backdrop blur is the compositor's job.
pub fn glass_card(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, RADIUS_CARD, with_alpha(p.panel, 170));
    stroke_rounded_rect(pm, r.x, r.y, r.width, r.height, RADIUS_CARD, p.panel_border, 1.0);
}

pub fn section_header(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, cy: f32, title: &str) {
    text(pm, f, title, x, cy, TEXT_BODY, p.text_muted, TextAlign::Left);
}

/// Header plus card; returns the content area.
pub fn section(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str) -> RectF {
    section_header(pm, f, p, r.x + 16.0, r.y + 12.0, title);
    let body = rect(r.x, r.y + 28.0, r.width, (r.height - 28.0).max(0.0));
    group_container(pm, p, body);
    body
}

pub fn group_container(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, RADIUS_CARD, p.tile);
}

/// Card with dividers; returns one rect per 48 px row.
pub fn list_container(pm: &mut Pixmap, p: &Palette, x: f32, y: f32, width: f32, rows: usize) -> Vec<RectF> {
    group_container(pm, p, rect(x, y, width, 48.0 * rows as f32));
    (0..rows)
        .map(|i| {
            let row = rect(x, y + 48.0 * i as f32, width, 48.0);
            if i > 0 {
                divider(pm, p, x + 16.0, row.y, width - 32.0);
            }
            row
        })
        .collect()
}

fn scrollbar(pm: &mut Pixmap, p: &Palette, r: RectF, view: f32, content: f32, offset: f32, vertical: bool) -> f32 {
    let max = (content - view).max(0.0);
    let offset = offset.clamp(0.0, max);
    if max > 0.0 {
        let thumb = (view * view / content).max(24.0).min(view);
        let at = (view - thumb) * offset / max;
        let bar = if vertical {
            rect(r.x + r.width - 6.0, r.y + at, 4.0, thumb)
        } else {
            rect(r.x + at, r.y + r.height - 6.0, thumb, 4.0)
        };
        fill(pm, bar, 2.0, p.text_subtle);
    }
    offset
}

/// Scroll views draw the bar and return the clamped offset.
pub fn vertical_scroll_view(pm: &mut Pixmap, p: &Palette, r: RectF, content: f32, offset: f32) -> f32 {
    scrollbar(pm, p, r, r.height, content, offset, true)
}

pub fn horizontal_scroll_view(pm: &mut Pixmap, p: &Palette, r: RectF, content: f32, offset: f32) -> f32 {
    scrollbar(pm, p, r, r.width, content, offset, false)
}

pub fn scroll_view(pm: &mut Pixmap, p: &Palette, r: RectF, content: (f32, f32), offset: (f32, f32)) -> (f32, f32) {
    (horizontal_scroll_view(pm, p, r, content.0, offset.0),
        vertical_scroll_view(pm, p, r, content.1, offset.1))
}

pub fn menu_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, selected: bool) {
    if selected {
        fill(pm, r, 12.0, p.accent_soft);
    }
    let color = if selected { p.accent } else { p.text };
    text(pm, f, title, r.x + 16.0, r.y + r.height * 0.5, TEXT_BODY, color, TextAlign::Left);
}

pub fn submenu_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, expanded: bool) {
    menu_item(pm, f, p, r, title, false);
    let (x, y) = (r.x + r.width - 16.0, r.y + r.height * 0.5);
    if expanded {
        chevron(pm, x, y, p.text_muted);
    } else {
        draw_polyline(pm, &[(x - 2.0, y - 4.0), (x + 2.0, y), (x - 2.0, y + 4.0)], p.text_muted, 1.5);
    }
}

pub fn navigation_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], selected: usize) {
    for (i, item) in items.iter().enumerate() {
        menu_item(pm, f, p, rect(r.x, r.y + 44.0 * i as f32, r.width, 40.0), item, i == selected);
    }
}

pub fn context_navigation(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], selected: usize) {
    floating_panel(pm, p, r);
    navigation_menu(pm, f, p, rect(r.x + 6.0, r.y + 6.0, r.width - 12.0, r.height - 12.0), items, selected);
}

pub fn sidebar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], selected: usize) {
    surface(pm, p, r);
    navigation_menu(pm, f, p, rect(r.x + 8.0, r.y + 8.0, r.width - 16.0, r.height - 16.0), items, selected);
}

pub fn navigation_rail(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, symbols: &[char], selected: usize) {
    surface(pm, p, r);
    for (i, &symbol) in symbols.iter().enumerate() {
        let (cx, cy) = (r.x + r.width * 0.5, r.y + 32.0 + 56.0 * i as f32);
        if i == selected {
            fill_circle(pm, cx, cy, 20.0, p.accent_soft);
        }
        let color = if i == selected { p.accent } else { p.text_muted };
        f.draw_symbol(pm, symbol, cx, cy, 24.0, color);
    }
}

/// Collapses to a rail. Returns the width used.
pub fn collapsible_sidebar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF,
    items: &[&str], symbols: &[char], selected: usize, collapsed: bool) -> f32 {
    let width = if collapsed { 64.0 } else { r.width };
    let area = rect(r.x, r.y, width, r.height);
    if collapsed {
        navigation_rail(pm, f, p, area, symbols, selected);
    } else {
        sidebar(pm, f, p, area, items, selected);
    }
    width
}

pub fn navigation_drawer(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF,
    items: &[&str], selected: usize) {
    fill(pm, screen, 0.0, p.shadow);
    sidebar(pm, f, p, rect(screen.x, screen.y, screen.width.min(280.0), screen.height), items, selected);
}

pub fn tab_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, selected: bool) {
    label(pm, f, title, r, if selected { p.text } else { p.text_muted });
    if selected {
        fill(pm, rect(r.x + r.width * 0.5 - 10.0, r.y + r.height - 4.0, 20.0, 3.0), 1.5, p.accent);
    }
}

pub fn tab_bar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], selected: usize) {
    for (i, cell) in stack(r, items.len(), 0.0, false).into_iter().enumerate() {
        tab_item(pm, f, p, cell, items[i], i == selected);
    }
}

/// Fixed-width tabs starting at `first`; only whole tabs are drawn.
pub fn scrollable_tabs(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF,
    items: &[&str], selected: usize, first: usize) {
    let fits = (r.width / 112.0) as usize;
    for (slot, (i, item)) in items.iter().enumerate().skip(first).take(fits).enumerate() {
        tab_item(pm, f, p, rect(r.x + 112.0 * slot as f32, r.y, 112.0, r.height), item, i == selected);
    }
}

/// Bottom navigation with icon and label.
pub fn navigation_bar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF,
    items: &[(char, &str)], selected: usize) {
    surface(pm, p, r);
    for (i, cell) in stack(r, items.len(), 0.0, false).into_iter().enumerate() {
        let color = if i == selected { p.accent } else { p.text_muted };
        let cx = cell.x + cell.width * 0.5;
        f.draw_symbol(pm, items[i].0, cx, cell.y + 20.0, 24.0, color);
        text(pm, f, items[i].1, cx, cell.y + 44.0, TEXT_CAPTION, color, TextAlign::Center);
    }
}

pub fn back_button(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32) {
    fill_circle(pm, cx, cy, 20.0, p.control_bg);
    draw_polyline(pm, &[(cx + 3.0, cy - 7.0), (cx - 4.0, cy), (cx + 3.0, cy + 7.0)], p.text, 2.0);
}

pub fn navigation_header(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, back: bool) {
    let cy = r.y + r.height * 0.5;
    if back {
        back_button(pm, p, r.x + 28.0, cy);
    }
    let x = r.x + if back { 60.0 } else { 16.0 };
    text(pm, f, title, x, cy, TEXT_TITLE, p.text, TextAlign::Left);
}

pub fn breadcrumb(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, cy: f32, path: &[&str]) {
    let mut at = x;
    for (i, part) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        let color = if last { p.text } else { p.text_muted };
        text(pm, f, part, at, cy, TEXT_BODY, color, TextAlign::Left);
        at += f.measure(crate::typography::FontWeight::Regular, part, TEXT_BODY) + 8.0;
        if !last {
            text(pm, f, "/", at, cy, TEXT_BODY, p.text_subtle, TextAlign::Left);
            at += 14.0;
        }
    }
}

/// Dot pagination.
pub fn pagination(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32, pages: usize, current: usize) {
    let start = cx - 7.0 * pages.saturating_sub(1) as f32;
    for i in 0..pages {
        let color = if i == current { p.accent } else { p.track };
        fill_circle(pm, start + 14.0 * i as f32, cy, 4.0, color);
    }
}

pub fn stepper(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, steps: usize, current: usize) {
    for (i, cell) in stack(r, steps, 0.0, false).into_iter().enumerate() {
        let (cx, cy) = (cell.x + cell.width * 0.5, cell.y + cell.height * 0.5);
        if i + 1 < steps {
            divider(pm, p, cx + 16.0, cy, cell.width - 32.0);
        }
        fill_circle(pm, cx, cy, 12.0, if i <= current { p.accent } else { p.control_bg });
        let color = if i <= current { p.on_accent } else { p.text_muted };
        text(pm, f, &(i + 1).to_string(), cx, cy, TEXT_CAPTION, color, TextAlign::Center);
    }
}

pub fn toolbar(pm: &mut Pixmap, p: &Palette, r: RectF) {
    surface(pm, p, r);
    divider(pm, p, r.x, r.y + r.height - 1.0, r.width);
}

/// Bottom bar; returns equal slots for actions.
pub fn action_bar(pm: &mut Pixmap, p: &Palette, r: RectF, actions: usize) -> Vec<RectF> {
    surface(pm, p, r);
    divider(pm, p, r.x, r.y, r.width);
    stack(rect(r.x + 16.0, r.y + 8.0, r.width - 32.0, r.height - 16.0), actions, 8.0, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_stay_inside_their_bounds() {
        let r = rect(0.0, 0.0, 200.0, 100.0);
        let cells = stack(r, 4, 8.0, false);
        assert_eq!(cells.len(), 4);
        assert!(cells[3].x + cells[3].width <= 200.01);
        assert_eq!(grid_container(r, 3, 2, 40.0, 8.0)[2].y, 48.0);
        assert_eq!(masonry(r, &[50.0, 20.0, 10.0], 2, 8.0)[2].y, 28.0);
        assert_eq!(responsive_container(r, 100.0).x, 50.0);
    }
}
