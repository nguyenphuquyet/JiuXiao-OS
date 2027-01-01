//! Pointer, keyboard, state and accessibility model shared by components.

use jiuxiao_gfx::{Color, Pixmap};

use super::paint::{fill_rounded_rect, stroke_rounded_rect};
use crate::themes::{rgb, with_alpha, Palette};
use crate::window::geometry::RectF;

/// Screen-reader roles, published over AT-SPI by `jiuxiao-a11y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Button,
    Switch,
    Checkbox,
    Slider,
    Tab,
    MenuItem,
    TextField,
    Radio,
    ListItem,
    /// Static text: read out, never focused or hit.
    Text,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: u32,
    pub rect: RectF,
    pub role: Role,
    pub label: String,
    pub disabled: bool,
    /// On/selected state of switches, checkboxes, radios and tabs.
    pub checked: Option<bool>,
    /// Slider position or text-field contents.
    pub value: Option<String>,
}

impl Node {
    pub fn new(id: u32, rect: RectF, role: Role, label: impl Into<String>) -> Self {
        Self { id, rect, role, label: label.into(), disabled: false, checked: None, value: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Tab,
    BackTab,
    Enter,
    Space,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Char(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Activate(u32),
    /// Slider step. `i8::MIN` and `i8::MAX` mean the start and end.
    Step(u32, i8),
    /// Text typed into a focused field.
    Insert(u32, char),
    DeleteBack(u32),
    Dismiss,
}

#[derive(Debug, Default)]
pub struct Interaction {
    pub hover: Option<u32>,
    pub pressed: Option<u32>,
    pub focus: Option<u32>,
}

fn hit(nodes: &[Node], x: f32, y: f32) -> Option<u32> {
    // Later nodes are drawn on top.
    nodes.iter().rev().find(|n| {
        let r = n.rect;
        !n.disabled && n.role != Role::Text && x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
    }).map(|n| n.id)
}

impl Interaction {
    pub fn motion(&mut self, nodes: &[Node], x: f32, y: f32) {
        self.hover = hit(nodes, x, y);
    }

    pub fn press(&mut self, nodes: &[Node], x: f32, y: f32) {
        self.pressed = hit(nodes, x, y);
        // Pointer input hides the keyboard focus ring.
        self.focus = None;
    }

    /// A click counts only when released on the pressed node.
    pub fn release(&mut self, nodes: &[Node], x: f32, y: f32) -> Option<Event> {
        let pressed = self.pressed.take()?;
        (hit(nodes, x, y) == Some(pressed)).then_some(Event::Activate(pressed))
    }

    pub fn key(&mut self, nodes: &[Node], key: Key) -> Option<Event> {
        let enabled: Vec<&Node> = nodes.iter().filter(|n| !n.disabled && n.role != Role::Text).collect();
        let at = self.focus.and_then(|id| enabled.iter().position(|n| n.id == id));
        match key {
            Key::Tab | Key::BackTab => {
                self.cycle(&enabled, at, key == Key::BackTab);
                None
            }
            Key::Escape => Some(Event::Dismiss),
            _ => {
                let node = at.map(|i| enabled[i]);
                match (node.map(|n| n.role), key) {
                    (Some(Role::TextField), Key::Char(c)) => node.map(|n| Event::Insert(n.id, c)),
                    (Some(Role::TextField), Key::Space) => node.map(|n| Event::Insert(n.id, ' ')),
                    (Some(Role::TextField), Key::Backspace) => node.map(|n| Event::DeleteBack(n.id)),
                    (_, Key::Enter | Key::Space) => node.map(|n| Event::Activate(n.id)),
                    (Some(Role::Slider), Key::Left | Key::Down) => node.map(|n| Event::Step(n.id, -1)),
                    (Some(Role::Slider), Key::Right | Key::Up) => node.map(|n| Event::Step(n.id, 1)),
                    (Some(Role::Slider), Key::Home) => node.map(|n| Event::Step(n.id, i8::MIN)),
                    (Some(Role::Slider), Key::End) => node.map(|n| Event::Step(n.id, i8::MAX)),
                    // Arrows walk the focus everywhere else.
                    (Some(_), Key::Left | Key::Up) => {
                        self.cycle(&enabled, at, true);
                        None
                    }
                    (Some(_), Key::Right | Key::Down) => {
                        self.cycle(&enabled, at, false);
                        None
                    }
                    (Some(_), Key::Home) => {
                        self.focus = enabled.first().map(|n| n.id);
                        None
                    }
                    (Some(_), Key::End) => {
                        self.focus = enabled.last().map(|n| n.id);
                        None
                    }
                    _ => None,
                }
            }
        }
    }

    fn cycle(&mut self, enabled: &[&Node], at: Option<usize>, back: bool) {
        let len = enabled.len();
        if len == 0 {
            return;
        }
        let next = match at {
            None if back => len - 1,
            None => 0,
            Some(i) if back => (i + len - 1) % len,
            Some(i) => (i + 1) % len,
        };
        self.focus = Some(enabled[next].id);
    }

    /// Hover/press wash and focus ring, drawn after the component.
    pub fn overlay(&self, pm: &mut Pixmap, p: &Palette, node: &Node, radius: f32) {
        let r = node.rect;
        let alpha = if self.pressed == Some(node.id) {
            26
        } else if self.hover == Some(node.id) {
            13
        } else {
            0
        };
        if alpha > 0 {
            fill_rounded_rect(pm, r.x, r.y, r.width, r.height, radius, with_alpha(p.text, alpha));
        }
        if self.focus == Some(node.id) {
            stroke_rounded_rect(pm, r.x - 2.0, r.y - 2.0, r.width + 4.0, r.height + 4.0,
                radius + 2.0, p.accent, 2.0);
        }
    }
}

pub fn slider_value_at(r: RectF, x: f32) -> f32 {
    ((x - r.x) / r.width.max(1.0)).clamp(0.0, 1.0)
}

/// WCAG contrast ratio of two opaque colours.
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let luminance = |colour: Color| {
        let [r, g, b] = rgb(colour).map(|v| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u32, x: f32, disabled: bool) -> Node {
        Node { disabled, ..Node::new(id, RectF::new(x, 0.0, 10.0, 10.0), Role::Button, "b") }
    }

    #[test]
    fn keyboard_skips_disabled_and_wraps() {
        let nodes = [node(1, 0.0, false), node(2, 20.0, true), node(3, 40.0, false)];
        let mut ui = Interaction::default();
        for expected in [1, 3, 1] {
            ui.key(&nodes, Key::Tab);
            assert_eq!(ui.focus, Some(expected));
        }
        assert_eq!(ui.key(&nodes, Key::Enter), Some(Event::Activate(1)));
    }

    #[test]
    fn release_outside_cancels_click() {
        let nodes = [node(1, 0.0, false)];
        let mut ui = Interaction::default();
        ui.press(&nodes, 5.0, 5.0);
        assert_eq!(ui.release(&nodes, 50.0, 5.0), None);
    }

    #[test]
    fn brand_colour_is_readable_with_white() {
        let brand = crate::themes::rgba(crate::tokens::harmony::BRAND, 255);
        assert!(contrast_ratio(brand, Color::WHITE) >= 4.5);
    }
}
