//! Settings components. Callers must pass real system state.

use jiuxiao_gfx::Pixmap;

use super::harmony::*;
use super::harmony::text;
use super::layout::*;
use super::overlay::confirmation_dialog;
use crate::themes::Palette;
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

pub use super::layout::{group_container as settings_group, section as settings_section, sidebar as settings_sidebar};
pub use super::harmony::{search_field as settings_search, status_indicator as settings_status};

pub fn settings_category(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, symbol: char, selected: bool) {
    menu_item(pm, f, p, r, "", selected);
    icon_container(pm, f, p, RectF::new(r.x + 8.0, r.y + 6.0, 28.0, 28.0), symbol);
    text(pm, f, title, r.x + 48.0, r.y + r.height * 0.5, TEXT_BODY, p.text, TextAlign::Left);
}

pub fn settings_description(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, cy: f32, body: &str) {
    text(pm, f, body, x, cy, TEXT_CAPTION, p.text_muted, TextAlign::Left);
}

/// Title with an optional description.
pub fn settings_row(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, description: Option<&str>) {
    let cy = r.y + r.height * 0.5;
    let y = if description.is_some() { cy - 9.0 } else { cy };
    text(pm, f, title, r.x + 16.0, y, TEXT_BODY_LARGE, p.text, TextAlign::Left);
    if let Some(body) = description {
        settings_description(pm, f, p, r.x + 16.0, cy + 11.0, body);
    }
}

pub fn settings_toggle(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, on: bool) {
    settings_row(pm, f, p, r, title, None);
    switch(pm, p, r.x + r.width - 52.0, r.y + r.height * 0.5 - 10.0, on);
}

pub fn settings_selector(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: &str) {
    settings_row(pm, f, p, r, title, None);
    let field = RectF::new(r.x + r.width - 196.0, r.y + r.height * 0.5 - 18.0, 180.0, 36.0);
    picker(pm, f, p, field, PickerKind::Select, value);
}

pub fn settings_slider(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: f32) {
    settings_row(pm, f, p, r, title, None);
    let track = RectF::new(r.x + r.width * 0.4, r.y + r.height * 0.5 - 12.0, r.width * 0.6 - 16.0, 24.0);
    slider(pm, p, track, value);
}

pub fn settings_navigation(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str) {
    submenu_item(pm, f, p, r, title, false);
}

/// Header with a back button; returns the content area.
pub fn settings_detail_page(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str) -> RectF {
    surface(pm, p, r);
    navigation_header(pm, f, p, RectF::new(r.x, r.y, r.width, 56.0), title, true);
    content_frame(RectF::new(r.x, r.y + 56.0, r.width, r.height - 56.0))
}

pub fn settings_reset_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF) -> Vec<RectF> {
    confirmation_dialog(pm, f, p, screen, "Reset settings?", "Your changes will be lost", "Reset", true)
}

pub fn settings_confirmation(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str, body: &str) -> Vec<RectF> {
    confirmation_dialog(pm, f, p, screen, title, body, "Apply", false)
}

pub fn settings_search_result(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, path: &str) {
    settings_row(pm, f, p, r, title, Some(path));
}
