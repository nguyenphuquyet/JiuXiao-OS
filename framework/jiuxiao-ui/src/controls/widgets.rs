//! Stateful widgets over the drawing components: each call draws, registers a
//! hit/focus/accessibility node and applies hover, press, focus and motion.
//!
//! ```ignore
//! let mut ui = state.frame(&mut pixmap, &fonts, &palette, Instant::now());
//! ui.button(1, rect, "Save", ButtonKind::Emphasized, true);
//! ui.finish();
//! // later: state.key(Key::Tab), state.release(x, y) -> Event
//! ```

use std::time::Instant;

use jiuxiao_gfx::Pixmap;

use super::anim::Animator;
use super::harmony::{self as h, ButtonKind};
use super::interact::{Event, Interaction, Key, Node, Role};
use super::layout::{self, stack};
use super::media;
use super::paint::{fill_circle, fill_rounded_rect, stroke_rounded_rect};
use crate::themes::{mix, with_alpha, Palette};
use crate::tokens::harmony::*;
use crate::typography::{FontWeight, Fonts, TextAlign};
use crate::window::geometry::RectF;

const HOVER: u8 = 0;
const PRESS: u8 = 1;
const VALUE: u8 = 2;

/// State that survives between frames. `nodes` is what the last frame drew.
#[derive(Debug, Default)]
pub struct UiState {
    pub input: Interaction,
    pub anim: Animator,
    pub nodes: Vec<Node>,
}

impl UiState {
    pub fn frame<'a>(&'a mut self, pm: &'a mut Pixmap, fonts: &'a Fonts, palette: &'a Palette,
        now: Instant) -> Frame<'a> {
        Frame { pm, fonts, p: palette, now, state: self, nodes: Vec::new() }
    }

    /// True when the hovered widget changed, so a redraw is needed.
    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        let before = self.input.hover;
        self.input.motion(&self.nodes, x, y);
        before != self.input.hover
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.input.press(&self.nodes, x, y);
    }

    pub fn release(&mut self, x: f32, y: f32) -> Option<Event> {
        self.input.release(&self.nodes, x, y)
    }

    pub fn key(&mut self, key: Key) -> Option<Event> {
        self.input.key(&self.nodes, key)
    }
}

pub struct Frame<'a> {
    pub pm: &'a mut Pixmap,
    pub fonts: &'a Fonts,
    pub p: &'a Palette,
    pub now: Instant,
    state: &'a mut UiState,
    nodes: Vec<Node>,
}

impl Frame<'_> {
    /// Publish this frame's nodes. Focus on a widget that vanished is dropped.
    pub fn finish(self) {
        let Frame { state, nodes, .. } = self;
        let alive = |id: &u32| nodes.iter().any(|n| n.id == *id && !n.disabled);
        state.input.focus = state.input.focus.filter(alive);
        state.input.hover = state.input.hover.filter(alive);
        state.input.pressed = state.input.pressed.filter(alive);
        state.nodes = nodes;
    }

    pub fn anim(&mut self) -> &mut Animator {
        &mut self.state.anim
    }

    /// Pressed-in geometry, used by capsule controls.
    fn pressed_rect(&mut self, id: u32, r: RectF) -> RectF {
        let token = self.state.anim.motion.instant;
        let target = if self.state.input.pressed == Some(id) { 1.0 } else { 0.0 };
        let t = self.state.anim.to((id, PRESS), target, token, self.now);
        let k = (1.0 - PRESSED_SCALE) * t * 0.5;
        RectF::new(r.x + r.width * k, r.y + r.height * k, r.width * (1.0 - 2.0 * k), r.height * (1.0 - 2.0 * k))
    }

    /// Register a node and draw its hover wash and focus ring.
    fn node(&mut self, node: Node, radius: f32) {
        let r = node.rect;
        let input = &self.state.input;
        let target = match () {
            _ if node.disabled => 0.0,
            _ if input.pressed == Some(node.id) => 26.0,
            _ if input.hover == Some(node.id) => 13.0,
            _ => 0.0,
        };
        let focused = input.focus == Some(node.id);
        let token = self.state.anim.motion.fast;
        let alpha = self.state.anim.to((node.id, HOVER), target, token, self.now);
        if alpha >= 1.0 {
            fill_rounded_rect(self.pm, r.x, r.y, r.width, r.height, radius, with_alpha(self.p.text, alpha as u8));
        }
        if focused {
            stroke_rounded_rect(self.pm, r.x - 2.0, r.y - 2.0, r.width + 4.0, r.height + 4.0,
                radius + 2.0, self.p.accent, 2.0);
        }
        self.nodes.push(node);
    }

    /// Text already drawn by the caller, exposed to screen readers.
    pub fn text_node(&mut self, id: u32, r: RectF, text: impl Into<String>) {
        self.nodes.push(Node::new(id, r, Role::Text, text));
    }

    /// Make everything under `r` unreachable, before drawing a surface over it.
    pub fn cover(&mut self, r: RectF) {
        self.nodes.retain(|n| n.rect.x >= r.x + r.width || r.x >= n.rect.x + n.rect.width
            || n.rect.y >= r.y + r.height || r.y >= n.rect.y + n.rect.height);
    }

    pub fn button(&mut self, id: u32, r: RectF, text: &str, kind: ButtonKind, enabled: bool) {
        let shown = self.pressed_rect(id, r);
        h::button(self.pm, self.fonts, self.p, shown, text, kind, enabled);
        let node = Node { disabled: !enabled, ..Node::new(id, r, Role::Button, text) };
        self.node(node, r.height * 0.5);
    }

    /// Round button with a glyph drawn from the UI font; `name` is spoken.
    pub fn glyph_button(&mut self, id: u32, r: RectF, glyph: &str, name: &str) {
        let shown = self.pressed_rect(id, r);
        fill_rounded_rect(self.pm, shown.x, shown.y, shown.width, shown.height, shown.height * 0.5, self.p.control_bg);
        self.fonts.draw_centered(self.pm, FontWeight::Medium, glyph, r.x + r.width * 0.5, r.y + r.height * 0.5,
            TEXT_BODY_LARGE, self.p.text, TextAlign::Center);
        self.node(Node::new(id, r, Role::Button, name), r.height * 0.5);
    }

    /// Row with a title and a switch; the whole row toggles.
    pub fn switch_row(&mut self, id: u32, r: RectF, title: &str, on: bool) {
        let token = self.state.anim.motion.fast;
        let t = self.state.anim.to((id, VALUE), if on { 1.0 } else { 0.0 }, token, self.now);
        let cy = r.y + r.height * 0.5;
        h::text(self.pm, self.fonts, title, r.x + 16.0, cy, TEXT_BODY, self.p.text, TextAlign::Left);
        let x = r.x + r.width - 52.0;
        fill_rounded_rect(self.pm, x, cy - 10.0, 36.0, 20.0, 10.0, mix(self.p.track, self.p.accent, t));
        fill_circle(self.pm, x + 10.0 + 16.0 * t, cy, 8.0, self.p.on_accent);
        self.node(Node { checked: Some(on), ..Node::new(id, r, Role::Switch, title) }, RADIUS_FIELD);
    }

    pub fn checkbox_row(&mut self, id: u32, r: RectF, title: &str, checked: bool) {
        let cy = r.y + r.height * 0.5;
        h::checkbox(self.pm, self.p, r.x + 18.0, cy, checked);
        h::text(self.pm, self.fonts, title, r.x + 40.0, cy, TEXT_BODY, self.p.text, TextAlign::Left);
        self.node(Node { checked: Some(checked), ..Node::new(id, r, Role::Checkbox, title) }, RADIUS_FIELD);
    }

    pub fn radio_row(&mut self, id: u32, r: RectF, title: &str, selected: bool) {
        let cy = r.y + r.height * 0.5;
        h::radio(self.pm, self.p, r.x + 18.0, cy, selected);
        h::text(self.pm, self.fonts, title, r.x + 40.0, cy, TEXT_BODY, self.p.text, TextAlign::Left);
        self.node(Node { checked: Some(selected), ..Node::new(id, r, Role::Radio, title) }, RADIUS_FIELD);
    }

    pub fn slider(&mut self, id: u32, r: RectF, name: &str, value: f32) {
        h::slider(self.pm, self.p, r, value);
        let percent = format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round());
        self.node(Node { value: Some(percent), ..Node::new(id, r, Role::Slider, name) }, r.height * 0.5);
    }

    pub fn text_field(&mut self, id: u32, r: RectF, value: &str, placeholder: &str) {
        let focused = self.state.input.focus == Some(id);
        h::text_field(self.pm, self.fonts, self.p, r, value, placeholder, focused);
        let node = Node { value: Some(value.into()), ..Node::new(id, r, Role::TextField, placeholder) };
        self.node(node, RADIUS_FIELD);
    }

    /// Segments take ids `first..first + items.len()`. The highlight slides.
    pub fn segmented(&mut self, first: u32, r: RectF, items: &[&str], selected: usize) {
        if items.is_empty() {
            return;
        }
        let token = self.state.anim.motion.normal;
        let at = self.state.anim.to((first, VALUE), selected as f32, token, self.now);
        fill_rounded_rect(self.pm, r.x, r.y, r.width, r.height, r.height * 0.5, self.p.control_bg);
        let width = (r.width - 4.0) / items.len() as f32;
        fill_rounded_rect(self.pm, r.x + 2.0 + width * at, r.y + 2.0, width, r.height - 4.0,
            (r.height - 4.0) * 0.5, self.p.tile_selected);
        for (i, item) in items.iter().enumerate() {
            let cell = RectF::new(r.x + 2.0 + width * i as f32, r.y + 2.0, width, r.height - 4.0);
            let colour = if i == selected { self.p.text } else { self.p.text_muted };
            h::label(self.pm, self.fonts, item, cell, colour);
            let node = Node { checked: Some(i == selected), ..Node::new(first + i as u32, cell, Role::Tab, *item) };
            self.node(node, cell.height * 0.5);
        }
    }

    /// Tabs take ids `first..first + items.len()`.
    pub fn tab_bar(&mut self, first: u32, r: RectF, items: &[&str], selected: usize) {
        for (i, cell) in stack(r, items.len(), 0.0, false).into_iter().enumerate() {
            layout::tab_item(self.pm, self.fonts, self.p, cell, items[i], i == selected);
            let node = Node { checked: Some(i == selected), ..Node::new(first + i as u32, cell, Role::Tab, items[i]) };
            self.node(node, 12.0);
        }
    }

    /// Two-line row that can be activated.
    pub fn list_item(&mut self, id: u32, r: RectF, title: &str, detail: &str) {
        let max = r.width - 24.0;
        let cy = r.y + r.height * 0.5;
        let y = if detail.is_empty() { cy } else { cy - 9.0 };
        let shown = self.fonts.fit(FontWeight::Regular, title, TEXT_BODY, max);
        h::text(self.pm, self.fonts, &shown, r.x + 12.0, y, TEXT_BODY, self.p.text, TextAlign::Left);
        if !detail.is_empty() {
            let shown = self.fonts.fit(FontWeight::Regular, detail, TEXT_CAPTION, max);
            h::text(self.pm, self.fonts, &shown, r.x + 12.0, cy + 10.0, TEXT_CAPTION, self.p.text_muted, TextAlign::Left);
        }
        let spoken = if detail.is_empty() { title.to_string() } else { format!("{title}, {detail}") };
        self.node(Node::new(id, r, Role::ListItem, spoken), 12.0);
    }

    /// Previous, play/pause and next take ids `first..first + 3`.
    pub fn playback(&mut self, first: u32, cx: f32, cy: f32, playing: bool, names: [&str; 3]) {
        let hits = media::playback_controls(self.pm, self.p, cx, cy, playing);
        for (i, (r, name)) in hits.into_iter().zip(names).enumerate() {
            self.node(Node::new(first + i as u32, r, Role::Button, name), 20.0);
        }
    }

    /// Modal confirmation. Everything drawn before it stops being reachable, so
    /// focus is trapped. Cancel is `first`, the action is `first + 1`.
    pub fn confirm(&mut self, first: u32, screen: RectF, title: &str, body: &str, cancel: &str,
        action: &str) {
        self.nodes.clear();
        let t = self.state.anim.enter((first, VALUE), self.now);
        let shade = with_alpha(self.p.shadow, (self.p.shadow.alpha() * 255.0 * t) as u8);
        fill_rounded_rect(self.pm, screen.x, screen.y, screen.width, screen.height, 0.0, shade);
        let width = (screen.width - 32.0).min(360.0);
        let r = RectF::new(screen.x + (screen.width - width) * 0.5,
            screen.y + (screen.height - 160.0) * 0.5 + 16.0 * (1.0 - t), width, 160.0);
        layout::floating_panel(self.pm, self.p, r);
        let cx = r.x + r.width * 0.5;
        h::text(self.pm, self.fonts, title, cx, r.y + 30.0, TEXT_TITLE, self.p.text, TextAlign::Center);
        let body = self.fonts.fit(FontWeight::Regular, body, TEXT_BODY, r.width - 32.0);
        h::text(self.pm, self.fonts, &body, cx, r.y + 68.0, TEXT_BODY, self.p.text_muted, TextAlign::Center);
        let cells = stack(RectF::new(r.x + 16.0, r.y + 104.0, r.width - 32.0, 40.0), 2, 8.0, false);
        self.button(first, cells[0], cancel, ButtonKind::Normal, true);
        self.button(first + 1, cells[1], action, ButtonKind::Danger, true);
        // Start on the safe choice.
        if !matches!(self.state.input.focus, Some(id) if id == first || id == first + 1) {
            self.state.input.focus = Some(first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::palette;

    fn draw(state: &mut UiState, dialog: bool) -> Pixmap {
        let (mut pm, fonts, p) = (Pixmap::new(400, 300).unwrap(), Fonts::new(), palette(false, [10, 89, 247]));
        let mut ui = state.frame(&mut pm, &fonts, &p, Instant::now());
        ui.button(1, RectF::new(8.0, 8.0, 100.0, 40.0), "A", ButtonKind::Normal, true);
        ui.button(2, RectF::new(8.0, 60.0, 100.0, 40.0), "B", ButtonKind::Normal, false);
        ui.switch_row(3, RectF::new(8.0, 110.0, 200.0, 40.0), "Wi-Fi", true);
        ui.slider(4, RectF::new(8.0, 170.0, 200.0, 28.0), "Volume", 0.5);
        if dialog {
            ui.confirm(10, RectF::new(0.0, 0.0, 400.0, 300.0), "Delete?", "Gone for good", "Cancel", "Delete");
        }
        ui.finish();
        pm
    }

    #[test]
    fn every_widget_takes_pointer_and_keyboard() {
        let mut state = UiState::default();
        draw(&mut state, false);
        assert_eq!(state.nodes.len(), 4);
        assert!(state.motion(20.0, 20.0));
        state.press(20.0, 20.0);
        assert_eq!(state.release(20.0, 20.0), Some(Event::Activate(1)));
        state.press(20.0, 70.0);
        assert_eq!(state.release(20.0, 70.0), None, "disabled");
        state.key(Key::Tab);
        state.key(Key::Tab);
        assert_eq!(state.input.focus, Some(3), "disabled widget is skipped");
        assert_eq!(state.key(Key::Space), Some(Event::Activate(3)));
        state.key(Key::Down);
        assert_eq!(state.key(Key::Right), Some(Event::Step(4, 1)));
    }

    #[test]
    fn focus_ring_is_visible() {
        let mut state = UiState::default();
        let plain = draw(&mut state, false);
        state.key(Key::Tab);
        assert_ne!(plain.data(), draw(&mut state, false).data());
    }

    #[test]
    fn dialog_traps_focus() {
        let mut state = UiState::default();
        draw(&mut state, false);
        state.key(Key::Tab);
        draw(&mut state, true);
        assert_eq!(state.input.focus, Some(10));
        for _ in 0..4 {
            state.key(Key::Tab);
            assert!(matches!(state.input.focus, Some(10 | 11)));
        }
        assert_eq!(state.key(Key::Escape), Some(Event::Dismiss));
    }
}
