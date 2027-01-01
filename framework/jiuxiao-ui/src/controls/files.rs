//! File management components. No file system access happens here.

use jiuxiao_gfx::Pixmap;

use super::data;
use super::harmony::*;
use super::harmony::{fill, text};
use super::layout::*;
use super::overlay::{context_menu, dialog, modal};
use crate::themes::Palette;
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

pub use super::data::{file_grid, file_list, media_thumbnail as file_thumbnail};
pub use super::layout::breadcrumb as file_breadcrumb;
pub use super::harmony::search_field as file_search;

pub fn file_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str, info: &str, symbol: char) {
    let side = r.height - 12.0;
    data::media_thumbnail(pm, f, p, RectF::new(r.x + 8.0, r.y + 6.0, side, side), symbol);
    let x = r.x + side + 20.0;
    data::list_item(pm, f, p, RectF::new(x - 16.0, r.y, r.x + r.width - x + 16.0, r.height), name, info);
}

pub fn folder_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str, count: usize, symbol: char) {
    file_item(pm, f, p, r, name, &format!("{count} items"), symbol);
}

pub fn file_selection(pm: &mut Pixmap, p: &Palette, r: RectF) {
    fill(pm, r, 12.0, p.accent_soft);
}

pub fn explorer_header(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, path: &[&str]) {
    toolbar(pm, p, r);
    back_button(pm, p, r.x + 28.0, r.y + r.height * 0.5);
    breadcrumb(pm, f, p, r.x + 60.0, r.y + r.height * 0.5, path);
}

pub fn file_sidebar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, places: &[&str], selected: usize) {
    sidebar(pm, f, p, r, places, selected);
}

/// Returns (header, sidebar, content) areas after drawing the frame.
pub fn file_browser(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, path: &[&str],
    places: &[&str], selected: usize) -> (RectF, RectF, RectF) {
    let header = RectF::new(r.x, r.y, r.width, 56.0);
    let side = RectF::new(r.x, r.y + 56.0, 220.0_f32.min(r.width), r.height - 56.0);
    let content = RectF::new(r.x + side.width, side.y, r.width - side.width, side.height);
    surface(pm, p, content);
    explorer_header(pm, f, p, header, path);
    file_sidebar(pm, f, p, side, places, selected);
    (header, side, content)
}

pub fn preview_panel(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str, info: &str, symbol: char) {
    data::file_preview(pm, f, p, r, name, info, symbol);
}

pub fn properties_panel(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, rows: &[(&str, &str)]) {
    panel(pm, p, r);
    data::property_list(pm, f, p, r.x + 12.0, r.y + 12.0, r.width - 24.0, rows);
}

pub fn selection_toolbar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, count: usize) -> Vec<RectF> {
    floating_panel(pm, p, r);
    text(pm, f, &format!("{count} selected"), r.x + 16.0, r.y + r.height * 0.5, TEXT_BODY, p.text, TextAlign::Left);
    let actions = RectF::new(r.x + 128.0, r.y + 6.0, r.width - 140.0, r.height - 12.0);
    button_group(pm, f, p, actions, &["Copy", "Move", "Delete"]);
    stack(actions, 3, 8.0, false)
}

pub fn file_context_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, x: f32, y: f32, hover: usize) -> RectF {
    context_menu(pm, f, p, screen, x, y, &["Open", "Copy", "Rename", "Move to Trash", "Properties"], hover)
}

pub fn operation_progress(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, value: f32) {
    group_container(pm, p, r);
    text(pm, f, title, r.x + 16.0, r.y + 20.0, TEXT_BODY, p.text, TextAlign::Left);
    progress(pm, p, r.x + 16.0, r.y + 40.0, r.width - 32.0, value);
}

pub fn storage_indicator(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str, used_gb: f32, total_gb: f32) {
    let title = format!("{name}  {used_gb:.0} / {total_gb:.0} GB");
    operation_progress(pm, f, p, r, &title, used_gb / total_gb.max(1.0));
}

pub fn drive_selector(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, drives: &[&str], selected: usize) {
    segmented(pm, f, p, r, drives, selected);
}

pub fn recent_files(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, files: &[(&str, &str)]) {
    let body = section(pm, f, p, r, "Recent");
    data::file_list(pm, f, p, body.x, body.y, body.width, files);
}

pub fn favorite_files(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, files: &[(&str, &str)]) {
    let body = section(pm, f, p, r, "Favorites");
    data::file_list(pm, f, p, body.x, body.y, body.width, files);
}

/// Returns the "Empty Trash" hit area.
pub fn trash(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, files: &[(&str, &str)]) -> RectF {
    let hit = RectF::new(r.x + r.width - 140.0, r.y, 140.0, 28.0);
    let body = section(pm, f, p, r, "Trash");
    button(pm, f, p, hit, "Empty Trash", ButtonKind::Danger, !files.is_empty());
    data::file_list(pm, f, p, body.x, body.y, body.width, files);
    hit
}

pub fn transfer_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str, value: f32) -> RectF {
    let r = modal(pm, p, screen, 360.0, 136.0);
    operation_progress(pm, f, p, RectF::new(r.x + 8.0, r.y + 8.0, r.width - 16.0, 64.0), title, value);
    let cancel = RectF::new(r.x + r.width - 112.0, r.y + 84.0, 96.0, 40.0);
    button(pm, f, p, cancel, "Cancel", ButtonKind::Normal, true);
    cancel
}

pub fn rename_field(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, name: &str) {
    text_field(pm, f, p, r, name, "Name", true);
}

pub fn new_folder_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, name: &str) -> (RectF, Vec<RectF>) {
    let r = modal(pm, p, screen, 360.0, 176.0);
    text(pm, f, "New folder", r.x + 24.0, r.y + 30.0, TEXT_TITLE, p.text, TextAlign::Left);
    let field = RectF::new(r.x + 24.0, r.y + 56.0, r.width - 48.0, 40.0);
    rename_field(pm, f, p, field, name);
    let cells = stack(RectF::new(r.x + 24.0, r.y + 116.0, r.width - 48.0, 40.0), 2, 8.0, false);
    button(pm, f, p, cells[0], "Cancel", ButtonKind::Normal, true);
    button(pm, f, p, cells[1], "Create", ButtonKind::Emphasized, !name.trim().is_empty());
    (field, cells)
}

pub fn conflict_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, name: &str) -> Vec<RectF> {
    let body = format!("{name} already exists");
    dialog(pm, f, p, screen, "Replace file?", &body, &["Skip", "Keep both", "Replace"], true)
}

pub fn sort_and_view(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, sort: &str, grid: bool) {
    let (a, b) = split_view(r, 0.5);
    picker(pm, f, p, a, PickerKind::Select, sort);
    segmented(pm, f, p, b, &["List", "Grid"], grid as usize);
}
