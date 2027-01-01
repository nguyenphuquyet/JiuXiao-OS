//! Media components. Playback itself belongs to the application.

use jiuxiao_gfx::Pixmap;

use super::data::{list, media_thumbnail};
use super::harmony::*;
use super::harmony::{fill, text};
use super::layout::{floating_panel, panel};
use super::overlay::{context_menu, dropdown_menu};
use super::paint::{draw_polyline, fill_circle};
use crate::themes::Palette;
use crate::tokens::harmony::*;
use crate::typography::{Fonts, TextAlign};
use crate::window::geometry::RectF;

/// Returns hit areas: previous, play/pause, next.
pub fn playback_controls(pm: &mut Pixmap, p: &Palette, cx: f32, cy: f32, playing: bool) -> [RectF; 3] {
    fill_circle(pm, cx, cy, 20.0, p.accent);
    if playing {
        fill(pm, RectF::new(cx - 6.0, cy - 7.0, 4.0, 14.0), 1.0, p.on_accent);
        fill(pm, RectF::new(cx + 2.0, cy - 7.0, 4.0, 14.0), 1.0, p.on_accent);
    } else {
        draw_polyline(pm, &[(cx - 4.0, cy - 7.0), (cx + 7.0, cy), (cx - 4.0, cy + 7.0), (cx - 4.0, cy - 7.0)], p.on_accent, 2.5);
    }
    for dir in [-1.0_f32, 1.0] {
        let x = cx + 48.0 * dir;
        draw_polyline(pm, &[(x - 4.0 * dir, cy - 6.0), (x + 4.0 * dir, cy), (x - 4.0 * dir, cy + 6.0)], p.text, 2.0);
    }
    [-48.0, 0.0, 48.0].map(|dx| RectF::new(cx + dx - 20.0, cy - 20.0, 40.0, 40.0))
}

pub fn volume_control(pm: &mut Pixmap, p: &Palette, r: RectF, value: f32) {
    slider(pm, p, r, value);
}

fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn media_timeline(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, w: f32, position: u32, length: u32) {
    progress(pm, p, x, y, w, position as f32 / length.max(1) as f32);
    text(pm, f, &clock(position), x, y + 16.0, TEXT_CAPTION, p.text_muted, TextAlign::Left);
    text(pm, f, &clock(length), x + w, y + 16.0, TEXT_CAPTION, p.text_muted, TextAlign::Right);
}

pub fn album_art(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF) -> RectF {
    media_thumbnail(pm, f, p, r, '♪')
}

pub fn audio_player(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str,
    playing: bool, position: u32, length: u32) -> [RectF; 3] {
    panel(pm, p, r);
    let side = (r.width - 64.0).min(r.height - 160.0).max(0.0);
    album_art(pm, f, p, RectF::new(r.x + (r.width - side) * 0.5, r.y + 16.0, side, side));
    let cx = r.x + r.width * 0.5;
    text(pm, f, title, cx, r.y + r.height - 124.0, TEXT_TITLE, p.text, TextAlign::Center);
    media_timeline(pm, f, p, r.x + 24.0, r.y + r.height - 96.0, r.width - 48.0, position, length);
    playback_controls(pm, p, cx, r.y + r.height - 40.0, playing)
}

/// The decoder paints into the returned video rect.
pub fn video_player(pm: &mut Pixmap, p: &Palette, r: RectF, playing: bool) -> RectF {
    let video = RectF::new(r.x, r.y, r.width, r.height - 56.0);
    fill(pm, video, 0.0, p.control_bg);
    playback_controls(pm, p, r.x + r.width * 0.5, r.y + r.height - 28.0, playing);
    video
}

pub fn fullscreen_media_view(pm: &mut Pixmap, p: &Palette, screen: RectF, playing: bool) -> RectF {
    video_player(pm, p, screen, playing)
}

pub fn track_item(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, length: u32, current: bool) {
    let y = r.y + r.height * 0.5;
    let color = if current { p.accent } else { p.text };
    text(pm, f, title, r.x + 16.0, y, TEXT_BODY, color, TextAlign::Left);
    text(pm, f, &clock(length), r.x + r.width - 16.0, y, TEXT_CAPTION, p.text_muted, TextAlign::Right);
}

pub fn playlist(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, tracks: &[(&str, u32)], current: usize) {
    for (i, &(title, length)) in tracks.iter().take((r.height / 44.0) as usize).enumerate() {
        track_item(pm, f, p, RectF::new(r.x, r.y + 44.0 * i as f32, r.width, 44.0), title, length, i == current);
    }
}

pub fn media_queue(pm: &mut Pixmap, f: &Fonts, p: &Palette, x: f32, y: f32, w: f32, up_next: &[(&str, &str)]) {
    list(pm, f, p, x, y, w, up_next);
}

pub fn mini_player(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, title: &str, playing: bool) {
    floating_panel(pm, p, r);
    let title = f.fit(crate::typography::FontWeight::Regular, title, TEXT_BODY, r.width - 152.0);
    text(pm, f, &title, r.x + 16.0, r.y + r.height * 0.5, TEXT_BODY, p.text, TextAlign::Left);
    playback_controls(pm, p, r.x + r.width - 76.0, r.y + r.height * 0.5, playing);
}

pub fn media_context_menu(pm: &mut Pixmap, f: &Fonts, p: &Palette, screen: RectF, x: f32, y: f32, hover: usize) -> RectF {
    context_menu(pm, f, p, screen, x, y, &["Play next", "Add to queue", "Properties"], hover)
}

pub fn device_output_selector(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, devices: &[&str], selected: usize) {
    dropdown_menu(pm, f, p, r, devices, selected);
}

/// `tracks` should start with "Off".
pub fn subtitle_controls(pm: &mut Pixmap, f: &Fonts, p: &Palette, r: RectF, tracks: &[&str], selected: usize) {
    dropdown_menu(pm, f, p, r, tracks, selected);
}
