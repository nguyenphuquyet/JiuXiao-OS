//! Feedback and overlay components. Dialogs return their button rects;
//! focus trapping, Escape and announcements belong to the caller.

use jiuxiao_gfx::Pixmap;

use super::harmony::*;
use super::harmony::{fill, text};
use super::layout::{floating_panel, navigation_menu, stack};
use super::paint::fill_circle;
use crate::themes::{rgba, with_alpha, Palette};
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

fn centred(screen: RectF, w: f32, h: f32) -> RectF {
    RectF::new(screen.x + (screen.width - w) * 0.5, screen.y + (screen.height - h) * 0.5, w, h)
}

/// Popups never dim the screen, so this draws nothing.
pub fn scrim(_pm: &mut Pixmap, _p: &Palette, _screen: RectF) {}

/// Scrim plus a centred panel; returns the panel.
pub fn modal(pm: &mut Pixmap, p: &Palette, screen: RectF, w: f32, h: f32) -> RectF {
    scrim(pm, p, screen);
    let r = centred(screen, w, h);
    floating_panel(pm, p, r);
    r
}

/// Returns one rect per action, in order. The last action is emphasized.
pub fn dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str, body: &str,
    actions: &[&str], danger: bool) -> Vec<RectF> {
    let r = modal(pm, p, screen, 360.0, 160.0);
    let cx = r.x + r.width * 0.5;
    text(pm, f, title, cx, r.y + 30.0, TEXT_TITLE, p.text, TextAlign::Center);
    text(pm, f, body, cx, r.y + 68.0, TEXT_BODY, p.text_muted, TextAlign::Center);
    let cells = stack(RectF::new(r.x + 16.0, r.y + 104.0, r.width - 32.0, 40.0), actions.len(), 8.0, false);
    for (i, (cell, action)) in cells.iter().zip(actions).enumerate() {
        let kind = match (i + 1 == actions.len(), danger) {
            (true, true) => ButtonKind::Danger,
            (true, false) => ButtonKind::Emphasized,
            _ => ButtonKind::Normal,
        };
        button(pm, f, p, *cell, action, kind, true);
    }
    cells
}

pub fn alert_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str, body: &str) -> Vec<RectF> {
    dialog(pm, f, p, screen, title, body, &["OK"], false)
}

pub fn confirmation_dialog(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str,
    body: &str, action: &str, destructive: bool) -> Vec<RectF> {
    dialog(pm, f, p, screen, title, body, &["Cancel", action], destructive)
}

pub fn permission_prompt(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, app: &str,
    resource: &str) -> Vec<RectF> {
    let body = format!("{app} wants to use {resource}");
    dialog(pm, f, p, screen, "Permission", &body, &["Deny", "Allow"], false)
}

/// Returns (password field, actions).
pub fn authentication_prompt(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF,
    user: &str, password: &str) -> (RectF, Vec<RectF>) {
    let r = modal(pm, p, screen, 360.0, 184.0);
    text(pm, f, user, r.x + 24.0, r.y + 30.0, TEXT_TITLE, p.text, TextAlign::Left);
    let field = RectF::new(r.x + 24.0, r.y + 60.0, r.width - 48.0, 40.0);
    password_field(pm, f, p, field, password, true);
    let cells = stack(RectF::new(r.x + 24.0, r.y + 124.0, r.width - 48.0, 40.0), 2, 8.0, false);
    button(pm, f, p, cells[0], "Cancel", ButtonKind::Normal, true);
    button(pm, f, p, cells[1], "Unlock", ButtonKind::Emphasized, !password.is_empty());
    (field, cells)
}

pub fn popover(pm: &mut Pixmap, p: &Palette, r: RectF) {
    floating_panel(pm, p, r);
}

pub fn dropdown_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, items: &[&str], selected: usize) {
    popover(pm, p, r);
    let inner = RectF::new(r.x + 6.0, r.y + 6.0, r.width - 12.0, r.height - 12.0);
    navigation_menu(pm, f, p, inner, items, selected);
}

/// Menu at the pointer, kept on screen.
pub fn context_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, x: f32, y: f32,
    items: &[&str], hover: usize) -> RectF {
    let (w, h) = (220.0, 44.0 * items.len() as f32 + 12.0);
    let r = RectF::new(x.min(screen.x + screen.width - w).max(screen.x),
        y.min(screen.y + screen.height - h).max(screen.y), w, h);
    dropdown_menu(pm, f, p, r, items, hover);
    r
}

/// Returns the action hit area.
pub fn snackbar(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, message: &str, action: &str) -> RectF {
    floating_panel(pm, p, r);
    text(pm, f, message, r.x + 16.0, r.y + r.height * 0.5, TEXT_BODY, p.text, TextAlign::Left);
    let hit = RectF::new(r.x + r.width - 96.0, r.y + 4.0, 88.0, r.height - 8.0);
    button(pm, f, p, hit, action, ButtonKind::Text, true);
    hit
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

/// Inline message: colour dot plus text, so colour is never the only cue.
pub fn message(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, severity: Severity, body: &str) {
    let (rgb, name) = match severity {
        Severity::Info => (BRAND, "Info"),
        Severity::Success => (SUCCESS, "Success"),
        Severity::Warning => (WARNING, "Warning"),
        Severity::Error => (DANGER, "Error"),
    };
    let cy = r.y + r.height * 0.5;
    fill(pm, r, RADIUS_FIELD, with_alpha(rgba(rgb, 255), 32));
    fill_circle(pm, r.x + 18.0, cy, 5.0, rgba(rgb, 255));
    text(pm, f, &format!("{name}: {body}"), r.x + 32.0, cy, TEXT_BODY, p.text, TextAlign::Left);
}

pub fn banner(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, severity: Severity, body: &str) {
    message(pm, f, p, r, severity, body);
}

pub fn notification(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, app: &str, title: &str, body: &str) {
    floating_panel(pm, p, r);
    let x = r.x + 16.0;
    text(pm, f, app, x, r.y + 18.0, TEXT_CAPTION, p.text_muted, TextAlign::Left);
    text(pm, f, title, x, r.y + 40.0, TEXT_BODY_LARGE, p.text, TextAlign::Left);
    text(pm, f, body, x, r.y + 62.0, TEXT_BODY, p.text_muted, TextAlign::Left);
}

pub fn loading_overlay(pm: &mut Pixmap, p: &Palette, screen: RectF, phase: f32) {
    modal(pm, p, screen, 80.0, 80.0);
    spinner(pm, p, screen.x + screen.width * 0.5, screen.y + screen.height * 0.5, phase);
}

pub fn progress_overlay(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, title: &str, value: f32) {
    let r = modal(pm, p, screen, 320.0, 96.0);
    text(pm, f, title, r.x + 24.0, r.y + 32.0, TEXT_BODY, p.text, TextAlign::Left);
    progress(pm, p, r.x + 24.0, r.y + 60.0, r.width - 48.0, value);
}

pub fn bottom_sheet(pm: &mut Pixmap, p: &Palette, screen: RectF, height: f32) -> RectF {
    scrim(pm, p, screen);
    let r = RectF::new(screen.x, screen.y + screen.height - height, screen.width, height);
    floating_panel(pm, p, r);
    fill(pm, RectF::new(r.x + r.width * 0.5 - 20.0, r.y + 8.0, 40.0, 4.0), 2.0, p.track);
    r
}

pub fn side_sheet(pm: &mut Pixmap, p: &Palette, screen: RectF, width: f32) -> RectF {
    scrim(pm, p, screen);
    let r = RectF::new(screen.x + screen.width - width, screen.y, width, screen.height);
    floating_panel(pm, p, r);
    r
}

/// Dims everything except `hole`.
pub fn spotlight_overlay(pm: &mut Pixmap, p: &Palette, s: RectF, hole: RectF) {
    let (right, bottom) = (hole.x + hole.width, hole.y + hole.height);
    for r in [
        RectF::new(s.x, s.y, s.width, hole.y - s.y),
        RectF::new(s.x, bottom, s.width, s.y + s.height - bottom),
        RectF::new(s.x, hole.y, hole.x - s.x, hole.height),
        RectF::new(right, hole.y, s.x + s.width - right, hole.height),
    ] {
        scrim(pm, p, r);
    }
}
