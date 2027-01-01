//! Data display components. Callers supply data; nothing here reads files.

use jiuxiao_gfx::Pixmap;

use super::harmony::*;
use super::harmony::{chevron, fill, text};
use super::layout::{grid_container, group_container, list_container, stack};
use super::paint::{draw_polyline, fill_circle};
use crate::themes::Palette;
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

fn left(pm: &mut Pixmap, f: &Fonts, s: &str, x: f32, y: f32, p: &Palette) {
    text(pm, f, s, x, y, TEXT_BODY, p.text, TextAlign::Left);
}

pub fn list_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, detail: &str) {
    let y = r.y + r.height * 0.5;
    left(pm, f, title, r.x + 16.0, y, p);
    text(pm, f, detail, r.x + r.width - 16.0, y, TEXT_BODY, p.text_muted, TextAlign::Right);
}

pub fn list(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, w: f32, rows: &[(&str, &str)]) {
    for (r, (a, b)) in list_container(pm, p, x, y, w, rows.len()).into_iter().zip(rows) {
        list_item(pm, f, p, r, a, b);
    }
}

pub fn key_value_row(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, key: &str, value: &str) {
    list_item(pm, f, p, r, key, value);
}

pub fn property_list(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, w: f32, rows: &[(&str, &str)]) {
    list(pm, f, p, x, y, w, rows);
}

pub fn file_list(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, w: f32, files: &[(&str, &str)]) {
    list(pm, f, p, x, y, w, files);
}

pub fn table(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, rows: &[&[&str]]) {
    group_container(pm, p, r);
    for (i, row) in rows.iter().enumerate() {
        let line = RectF::new(r.x, r.y + 40.0 * i as f32, r.width, 40.0);
        for (cell, value) in stack(line, row.len(), 0.0, false).into_iter().zip(row.iter()) {
            left(pm, f, value, cell.x + 12.0, cell.y + 20.0, p);
        }
    }
}

/// Table with a highlighted row (0 is the header). Sorting stays with the caller.
pub fn data_table(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, rows: &[&[&str]], selected: usize) {
    table(pm, f, p, r, rows);
    fill(pm, RectF::new(r.x, r.y + 40.0 * selected as f32, r.width, 40.0), 8.0, p.accent_soft);
}

pub fn tree_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, depth: usize, expanded: Option<bool>) {
    let x = r.x + 16.0 + 20.0 * depth as f32;
    let y = r.y + r.height * 0.5;
    match expanded {
        Some(true) => chevron(pm, x, y, p.text_muted),
        Some(false) => draw_polyline(pm, &[(x - 2.0, y - 4.0), (x + 2.0, y), (x - 2.0, y + 4.0)], p.text_muted, 1.5),
        None => {}
    }
    left(pm, f, title, x + 14.0, y, p);
}

/// Rows are already flattened: (title, depth, expanded).
pub fn tree_view(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, rows: &[(&str, usize, Option<bool>)]) {
    for (i, &(title, depth, open)) in rows.iter().enumerate() {
        tree_item(pm, f, p, RectF::new(r.x, r.y + 32.0 * i as f32, r.width, 32.0), title, depth, open);
    }
}

/// Placeholder tile; paint the real image into the returned rect.
pub fn media_thumbnail(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, symbol: char) -> RectF {
    fill(pm, r, 12.0, p.control_bg);
    f.draw_symbol(pm, symbol, r.x + r.width * 0.5, r.y + r.height * 0.5, 24.0, p.text_subtle);
    r
}

pub fn grid_view(r: RectF, count: usize) -> Vec<RectF> {
    grid_container(r, count, (r.width / 112.0) as usize, 112.0, 12.0)
}

pub fn image_grid(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, count: usize, symbol: char) -> Vec<RectF> {
    grid_view(r, count).into_iter().map(|c| media_thumbnail(pm, f, p, c, symbol)).collect()
}

pub fn file_grid(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, names: &[&str], symbol: char) {
    for (c, name) in grid_view(r, names.len()).into_iter().zip(names) {
        media_thumbnail(pm, f, p, RectF::new(c.x + 16.0, c.y, c.width - 32.0, 72.0), symbol);
        text(pm, f, name, c.x + c.width * 0.5, c.y + 90.0, TEXT_CAPTION, p.text, TextAlign::Center);
    }
}

pub fn file_preview(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str, info: &str, symbol: char) {
    group_container(pm, p, r);
    media_thumbnail(pm, f, p, RectF::new(r.x + 16.0, r.y + 16.0, r.width - 32.0, r.height - 88.0), symbol);
    left(pm, f, name, r.x + 16.0, r.y + r.height - 48.0, p);
    text(pm, f, info, r.x + 16.0, r.y + r.height - 24.0, TEXT_CAPTION, p.text_muted, TextAlign::Left);
}

pub fn timeline(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, events: &[&str]) {
    for (i, event) in events.iter().enumerate() {
        let cy = y + 40.0 * i as f32;
        if i + 1 < events.len() {
            fill(pm, RectF::new(x - 0.5, cy, 1.0, 40.0), 0.0, p.track);
        }
        fill_circle(pm, x, cy, 5.0, p.accent);
        left(pm, f, event, x + 16.0, cy, p);
    }
}

/// `first_weekday` is 0..7 for the 1st of the month.
pub fn calendar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, first_weekday: usize, days: usize, selected: usize) {
    let cells = grid_container(r, first_weekday + days, 7, 32.0, 4.0);
    for (day, c) in cells.iter().skip(first_weekday).enumerate().map(|(i, c)| (i + 1, c)) {
        let (cx, cy) = (c.x + c.width * 0.5, c.y + 16.0);
        if day == selected {
            fill_circle(pm, cx, cy, 16.0, p.accent);
        }
        let color = if day == selected { p.on_accent } else { p.text };
        text(pm, f, &day.to_string(), cx, cy, TEXT_BODY, color, TextAlign::Center);
    }
}

pub fn date_picker(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, month: &str,
    first_weekday: usize, days: usize, selected: usize) {
    group_container(pm, p, r);
    left(pm, f, month, r.x + 16.0, r.y + 20.0, p);
    let body = RectF::new(r.x + 8.0, r.y + 40.0, r.width - 16.0, r.height - 48.0);
    calendar(pm, f, p, body, first_weekday, days, selected);
}

pub fn time_picker(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, hour: u8, minute: u8) {
    group_container(pm, p, r);
    for (c, (value, max)) in stack(r, 2, 8.0, false).into_iter().zip([(hour % 24, 24), (minute % 60, 60)]) {
        for (k, v) in [(value + max - 1) % max, value, (value + 1) % max].into_iter().enumerate() {
            let (color, size) = if k == 1 { (p.text, TEXT_HEADLINE) } else { (p.text_subtle, TEXT_BODY_LARGE) };
            let y = c.y + c.height * 0.5 + 36.0 * (k as f32 - 1.0);
            text(pm, f, &format!("{v:02}"), c.x + c.width * 0.5, y, size, color, TextAlign::Center);
        }
    }
}

/// Bar chart; values are scaled to the largest one.
pub fn chart(pm: &mut Pixmap, p: &Palette, r: RectF, values: &[f32]) {
    let max = values.iter().copied().fold(0.0_f32, f32::max).max(f32::EPSILON);
    for (c, v) in stack(r, values.len(), 8.0, false).into_iter().zip(values) {
        let h = r.height * (v / max).max(0.0);
        fill(pm, RectF::new(c.x, r.y + r.height - h, c.width, h), 4.0, p.accent);
    }
}

/// Line graph of values in 0..=1.
pub fn graph(pm: &mut Pixmap, p: &Palette, r: RectF, values: &[f32]) {
    let step = r.width / values.len().saturating_sub(1).max(1) as f32;
    let points: Vec<(f32, f32)> = values.iter().enumerate()
        .map(|(i, v)| (r.x + step * i as f32, r.y + r.height * (1.0 - v.clamp(0.0, 1.0))))
        .collect();
    draw_polyline(pm, &points, p.accent, 2.0);
}

pub fn statistics_card(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: &str) {
    group_container(pm, p, r);
    text(pm, f, title, r.x + 16.0, r.y + 22.0, TEXT_BODY, p.text_muted, TextAlign::Left);
    text(pm, f, value, r.x + 16.0, r.y + 56.0, TEXT_HEADLINE, p.text, TextAlign::Left);
}

pub fn activity_indicator(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32, phase: f32) {
    spinner(pm, p, cx, cy, phase);
}

pub fn status_summary(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, items: &[([u8; 3], &str)]) {
    for (i, &(colour, name)) in items.iter().enumerate() {
        status_indicator(pm, f, p, x, y + 28.0 * i as f32, colour, name);
    }
}
