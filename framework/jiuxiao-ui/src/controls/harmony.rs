//! HarmonyOS NEXT inspired components: capsule controls, soft cards and one
//! brand colour. Drawing only; hit testing and state stay with the caller.

use jiuxiao_gfx::{Color, Pixmap};

use super::paint::{draw_polyline, fill_circle, fill_rounded_rect, stroke_circle, stroke_rounded_rect};
use crate::themes::{rgba, with_alpha, Palette};
use crate::tokens::harmony::*;
use crate::typography::{FontWeight, Fonts, TextAlign};
use crate::window::geometry::RectF;

pub(super) fn fill(pixmap: &mut Pixmap, r: RectF, radius: f32, color: Color) {
    fill_rounded_rect(pixmap, r.x, r.y, r.width, r.height, radius, color);
}

pub(super) fn label(pixmap: &mut Pixmap, fonts: &Fonts, text: &str, r: RectF, color: Color) {
    let text = fonts.fit(FontWeight::Medium, text, TEXT_BODY, r.width - 16.0);
    fonts.draw_centered(pixmap, FontWeight::Medium, &text, r.x + r.width * 0.5,
        r.y + r.height * 0.5, TEXT_BODY, color, TextAlign::Center);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Emphasized,
    Normal,
    Text,
    Danger,
}

/// Capsule button.
pub fn button(pixmap: &mut Pixmap, fonts: &Fonts, p: &Palette, r: RectF, text: &str,
    kind: ButtonKind, enabled: bool) {
    let (background, foreground) = match kind {
        ButtonKind::Emphasized => (Some(p.accent), p.on_accent),
        ButtonKind::Normal => (Some(p.control_bg), p.accent),
        ButtonKind::Text => (None, p.accent),
        ButtonKind::Danger => (Some(p.control_bg), rgba(DANGER, 255)),
    };
    // The brand blue is too dim for text on dark surfaces.
    let foreground = if p.dark && foreground == p.accent {
        crate::themes::mix(p.accent, p.on_accent, 0.4)
    } else {
        foreground
    };
    // Disabled controls keep their shape at 40% strength.
    let dim = |c: Color| if enabled { c } else { with_alpha(c, (c.alpha() * 102.0) as u8) };
    if let Some(background) = background {
        fill(pixmap, r, r.height * 0.5, dim(background));
    }
    label(pixmap, fonts, text, r, dim(foreground));
}

/// 36 x 20 switch.
pub fn switch(pixmap: &mut Pixmap, p: &Palette, x: f32, y: f32, on: bool) {
    let track = if on { p.accent } else { p.track };
    fill_rounded_rect(pixmap, x, y, 36.0, 20.0, 10.0, track);
    let knob = if on { x + 26.0 } else { x + 10.0 };
    fill_circle(pixmap, knob, y + 10.0, 8.0, p.on_accent);
}

/// Round checkbox, 20 px.
pub fn checkbox(pixmap: &mut Pixmap, p: &Palette, cx: f32, cy: f32, checked: bool) {
    if checked {
        fill_circle(pixmap, cx, cy, 10.0, p.accent);
        draw_polyline(pixmap, &[(cx - 4.5, cy), (cx - 1.5, cy + 3.0), (cx + 4.5, cy - 3.0)],
            p.on_accent, 2.0);
    } else {
        stroke_circle(pixmap, cx, cy, 9.0, p.text_subtle, 1.5);
    }
}

pub fn radio(pixmap: &mut Pixmap, p: &Palette, cx: f32, cy: f32, selected: bool) {
    if selected {
        fill_circle(pixmap, cx, cy, 10.0, p.accent);
        fill_circle(pixmap, cx, cy, 4.0, p.on_accent);
    } else {
        stroke_circle(pixmap, cx, cy, 9.0, p.text_subtle, 1.5);
    }
}

/// Thick capsule slider. `value` is clamped to 0..=1.
pub fn slider(pixmap: &mut Pixmap, p: &Palette, r: RectF, value: f32) {
    let value = value.clamp(0.0, 1.0);
    let radius = r.height * 0.5;
    fill(pixmap, r, radius, p.track);
    let filled = r.height + (r.width - r.height) * value;
    fill_rounded_rect(pixmap, r.x, r.y, filled, r.height, radius, p.accent);
    fill_circle(pixmap, r.x + filled - radius, r.y + radius, radius - 2.0, p.on_accent);
}

pub fn progress(pixmap: &mut Pixmap, p: &Palette, x: f32, y: f32, width: f32, value: f32) {
    fill_rounded_rect(pixmap, x, y, width, 4.0, 2.0, p.track);
    let filled = width * value.clamp(0.0, 1.0);
    fill_rounded_rect(pixmap, x, y, filled, 4.0, 2.0, p.accent);
}

/// Segmented button / sub tabs.
pub fn segmented(pixmap: &mut Pixmap, fonts: &Fonts, p: &Palette, r: RectF, items: &[&str],
    selected: usize) {
    if items.is_empty() {
        return;
    }
    fill(pixmap, r, r.height * 0.5, p.control_bg);
    let width = (r.width - 4.0) / items.len() as f32;
    for (index, item) in items.iter().enumerate() {
        let cell = RectF::new(r.x + 2.0 + width * index as f32, r.y + 2.0, width, r.height - 4.0);
        if index == selected {
            fill(pixmap, cell, cell.height * 0.5, p.tile_selected);
        }
        let color = if index == selected { p.text } else { p.text_muted };
        label(pixmap, fonts, item, cell, color);
    }
}

/// Filled text field with an accent ring when focused.
pub fn text_field(pixmap: &mut Pixmap, fonts: &Fonts, p: &Palette, r: RectF, value: &str,
    placeholder: &str, focused: bool) {
    fill(pixmap, r, RADIUS_FIELD, p.control_bg);
    if focused {
        stroke_rounded_rect(pixmap, r.x, r.y, r.width, r.height, RADIUS_FIELD, p.accent, 2.0);
    }
    let (text, color) = if value.is_empty() { (placeholder, p.text_subtle) } else { (value, p.text) };
    let text = fonts.fit(FontWeight::Regular, text, TEXT_BODY_LARGE, r.width - 32.0);
    fonts.draw_centered(pixmap, FontWeight::Regular, &text, r.x + 16.0, r.y + r.height * 0.5,
        TEXT_BODY_LARGE, color, TextAlign::Left);
}

/// Borderless, shadowless content card.
pub fn card(pixmap: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pixmap, r, RADIUS_CARD, p.tile);
}

pub fn toast(pixmap: &mut Pixmap, fonts: &Fonts, p: &Palette, r: RectF, text: &str) {
    fill(pixmap, r, r.height * 0.5, p.panel);
    label(pixmap, fonts, text, r, p.text);
}

// ---- Remaining basic components (drawing only) ----

pub(super) fn text(pm: &mut Pixmap, f: &Fonts, s: &str, x: f32, cy: f32, size: f32, c: Color, a: TextAlign) {
    f.draw_centered(pm, FontWeight::Regular, s, x, cy, size, c, a);
}

fn centre(r: RectF) -> (f32, f32) {
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

pub(super) fn chevron(pm: &mut Pixmap, x: f32, y: f32, c: Color) {
    draw_polyline(pm, &[(x - 4.0, y - 2.0), (x, y + 2.0), (x + 4.0, y - 2.0)], c, 1.5);
}

fn arc(pm: &mut Pixmap, cx: f32, cy: f32, radius: f32, from: f32, sweep: f32, c: Color) {
    let points: Vec<(f32, f32)> = (0..=48)
        .map(|i| {
            let a = (from + sweep * i as f32 / 48.0) * std::f32::consts::TAU;
            (cx + radius * a.sin(), cy - radius * a.cos())
        })
        .collect();
    draw_polyline(pm, &points, c, 3.0);
}

pub fn tertiary_button(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, s: &str) {
    fill(pm, r, r.height * 0.5, p.control_bg);
    label(pm, f, s, r, p.text);
}

pub fn icon_button(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, symbol: char) {
    let (x, y) = centre(r);
    fill(pm, r, r.height * 0.5, p.control_bg);
    f.draw_symbol(pm, symbol, x, y, 20.0, p.text);
}

pub fn fab(pm: &mut Pixmap, f: &Fonts, p: &Palette, cx: f32, cy: f32, symbol: char) {
    fill_circle(pm, cx, cy, 28.0, p.accent);
    f.draw_symbol(pm, symbol, cx, cy, 24.0, p.on_accent);
}

pub fn split_button(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, s: &str) {
    fill(pm, r, r.height * 0.5, p.accent);
    label(pm, f, s, RectF::new(r.x, r.y, r.width - r.height, r.height), p.on_accent);
    let x = r.x + r.width - r.height;
    fill_rounded_rect(pm, x, r.y + 10.0, 1.0, r.height - 20.0, 0.0, with_alpha(p.on_accent, 100));
    chevron(pm, x + r.height * 0.5, r.y + r.height * 0.5, p.on_accent);
}

pub fn button_group(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str]) {
    let width = (r.width - 8.0 * items.len().saturating_sub(1) as f32) / items.len().max(1) as f32;
    for (i, item) in items.iter().enumerate() {
        let cell = RectF::new(r.x + (width + 8.0) * i as f32, r.y, width, r.height);
        tertiary_button(pm, f, p, cell, item);
    }
}

pub fn password_field(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, value: &str, focused: bool) {
    let masked = "•".repeat(value.chars().count());
    text_field(pm, f, p, r, &masked, "Password", focused);
}

pub fn search_field(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, query: &str) {
    fill(pm, r, r.height * 0.5, p.control_bg);
    let y = r.y + r.height * 0.5;
    stroke_circle(pm, r.x + 18.0, y - 1.0, 5.0, p.text_muted, 1.5);
    draw_polyline(pm, &[(r.x + 22.0, y + 3.0), (r.x + 25.0, y + 6.0)], p.text_muted, 1.5);
    let (s, c) = if query.is_empty() { ("Search", p.text_subtle) } else { (query, p.text) };
    text(pm, f, s, r.x + 34.0, y, TEXT_BODY, c, TextAlign::Left);
}

pub fn text_area(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, lines: &[&str]) {
    fill(pm, r, RADIUS_FIELD, p.control_bg);
    let visible = ((r.height - 16.0) / 22.0) as usize;
    for (i, line) in lines.iter().take(visible).enumerate() {
        let line = f.fit(FontWeight::Regular, line, TEXT_BODY, r.width - 32.0);
        text(pm, f, &line, r.x + 16.0, r.y + 19.0 + 22.0 * i as f32, TEXT_BODY, p.text, TextAlign::Left);
    }
}

pub fn number_field(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, value: i64) {
    fill(pm, r, RADIUS_FIELD, p.control_bg);
    let (x, y) = centre(r);
    text(pm, f, "−", r.x + 18.0, y, TEXT_TITLE, p.accent, TextAlign::Center);
    text(pm, f, &value.to_string(), x, y, TEXT_BODY_LARGE, p.text, TextAlign::Center);
    text(pm, f, "+", r.x + r.width - 18.0, y, TEXT_TITLE, p.accent, TextAlign::Center);
}

pub fn range_slider(pm: &mut Pixmap, p: &Palette, r: RectF, low: f32, high: f32) {
    let y = r.y + r.height * 0.5;
    let a = r.x + r.width * low.clamp(0.0, 1.0);
    let b = r.x + r.width * high.clamp(low.clamp(0.0, 1.0), 1.0);
    fill_rounded_rect(pm, r.x, y - 2.0, r.width, 4.0, 2.0, p.track);
    fill_rounded_rect(pm, a, y - 2.0, b - a, 4.0, 2.0, p.accent);
    fill_circle(pm, a, y, 9.0, p.accent);
    fill_circle(pm, b, y, 9.0, p.accent);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Dropdown,
    Select,
    ComboBox,
    Date,
    Time,
    File,
}

/// Closed state of a picker. The caller opens the popup.
pub fn picker(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, kind: PickerKind, value: &str) {
    let hint = match kind {
        PickerKind::Dropdown | PickerKind::Select => "Select",
        PickerKind::ComboBox => "Type or select",
        PickerKind::Date => "YYYY-MM-DD",
        PickerKind::Time => "HH:MM",
        PickerKind::File => "Choose file",
    };
    text_field(pm, f, p, r, value, hint, false);
    chevron(pm, r.x + r.width - 18.0, r.y + r.height * 0.5, p.text_muted);
}

pub fn multi_select(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, selected: &[&str]) {
    fill(pm, r, RADIUS_FIELD, p.control_bg);
    let mut x = r.x + 8.0;
    for item in selected {
        let width = f.measure(FontWeight::Medium, item, TEXT_BODY) + 24.0;
        if x + width > r.x + r.width - 8.0 {
            break;
        }
        chip(pm, f, p, RectF::new(x, r.y + 6.0, width, r.height - 12.0), item, true);
        x += width + 6.0;
    }
}

pub fn color_picker(pm: &mut Pixmap, p: &Palette, x: f32, y: f32, colors: &[[u8; 3]], selected: usize) {
    for (i, colour) in colors.iter().enumerate() {
        let cx = x + 12.0 + 36.0 * i as f32;
        fill_circle(pm, cx, y + 12.0, 10.0, rgba(*colour, 255));
        if i == selected {
            stroke_circle(pm, cx, y + 12.0, 13.0, p.accent, 2.0);
        }
    }
}

pub fn validation_message(pm: &mut Pixmap, f: &Fonts, x: f32, cy: f32, message: &str) {
    text(pm, f, message, x, cy, TEXT_CAPTION, rgba(DANGER, 255), TextAlign::Left);
}

/// Label, text field and optional error. Needs 84 px of height.
pub fn form_field(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: &str, error: Option<&str>) {
    text(pm, f, title, r.x, r.y + 10.0, TEXT_BODY, p.text_muted, TextAlign::Left);
    text_field(pm, f, p, RectF::new(r.x, r.y + 24.0, r.width, 40.0), value, "", false);
    if let Some(error) = error {
        validation_message(pm, f, r.x, r.y + 76.0, error);
    }
}

pub fn badge(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, count: u32) {
    let s = if count > 99 { "99+".to_string() } else { count.to_string() };
    let width = (f.measure(FontWeight::Regular, &s, TEXT_CAPTION) + 10.0).max(16.0);
    fill_rounded_rect(pm, x, y, width, 16.0, 8.0, rgba(DANGER, 255));
    text(pm, f, &s, x + width * 0.5, y + 8.0, TEXT_CAPTION, p.on_accent, TextAlign::Center);
}

pub fn status_indicator(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, cy: f32, colour: [u8; 3], s: &str) {
    fill_circle(pm, x + 4.0, cy, 4.0, rgba(colour, 255));
    text(pm, f, s, x + 14.0, cy, TEXT_BODY, p.text, TextAlign::Left);
}

pub fn chip(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, s: &str, selected: bool) {
    fill(pm, r, r.height * 0.5, if selected { p.accent_soft } else { p.control_bg });
    label(pm, f, s, r, if selected { p.accent } else { p.text });
}

pub fn tag(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, s: &str) {
    fill(pm, r, RADIUS_CHECK, p.accent_soft);
    label(pm, f, s, r, p.accent);
}

pub fn avatar(pm: &mut Pixmap, f: &Fonts, p: &Palette, cx: f32, cy: f32, radius: f32, name: &str) {
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    fill_circle(pm, cx, cy, radius, p.accent);
    text(pm, f, &initial, cx, cy, radius, p.on_accent, TextAlign::Center);
}

pub fn tooltip(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, s: &str) {
    fill(pm, r, RADIUS_CHECK * 2.0, p.panel);
    label(pm, f, s, r, p.text);
}

/// Full-width hairline between rows.
pub fn divider(pm: &mut Pixmap, p: &Palette, x: f32, y: f32, width: f32) {
    fill_rounded_rect(pm, x, y, width, 1.0, 0.0, p.track);
}

/// Vertical rule between toolbar items.
pub fn separator(pm: &mut Pixmap, p: &Palette, x: f32, y: f32, height: f32) {
    fill_rounded_rect(pm, x, y, 1.0, height, 0.0, p.track);
}

/// `phase` runs 0..1 and is driven by the caller.
pub fn spinner(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32, phase: f32) {
    arc(pm, cx, cy, 10.0, phase, 0.7, p.accent);
}

pub fn circular_progress(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32, radius: f32, value: f32) {
    arc(pm, cx, cy, radius, 0.0, 1.0, p.track);
    if value > 0.0 {
        arc(pm, cx, cy, radius, 0.0, value.min(1.0), p.accent);
    }
}

pub fn skeleton(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, RADIUS_CHECK, p.control_bg);
}

pub fn icon_container(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, symbol: char) {
    let (x, y) = centre(r);
    fill(pm, r, r.height * 0.3, p.accent_soft);
    f.draw_symbol(pm, symbol, x, y, r.height * 0.55, p.accent);
}

pub fn empty_state(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, symbol: char, message: &str) {
    let (x, y) = centre(r);
    f.draw_symbol(pm, symbol, x, y - 24.0, 48.0, p.text_subtle);
    text(pm, f, message, x, y + 24.0, TEXT_BODY, p.text_muted, TextAlign::Center);
}
