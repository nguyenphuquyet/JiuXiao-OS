//! Windows Explorer style in-place rename box, shared by the desktop and the
//! file manager.
use jiuxiao_gfx::{Color, Pixmap};

use crate::{controls::paint, typography::{FontWeight, Fonts, TextAlign}};

// X11 keysyms.
const BACKSPACE: u32 = 0xff08;
const DELETE: u32 = 0xffff;
const HOME: u32 = 0xff50;
const LEFT: u32 = 0xff51;
const UP: u32 = 0xff52;
const RIGHT: u32 = 0xff53;
const DOWN: u32 = 0xff54;
const END: u32 = 0xff57;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEdit {
    pub text: String,
    /// Byte offsets; the selection runs between them.
    pub cursor: usize,
    pub anchor: usize,
}

impl InlineEdit {
    /// Selects the name without its extension; folders are selected whole.
    pub fn new(name: String, is_dir: bool) -> Self {
        let stem = match name.rfind('.') {
            Some(dot) if dot > 0 && !is_dir => dot,
            _ => name.len(),
        };
        Self { text: name, cursor: stem, anchor: 0 }
    }

    fn range(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// Replace the selection.
    pub fn insert(&mut self, value: &str) {
        let (from, to) = self.range();
        self.text.replace_range(from..to, value);
        self.cursor = from + value.len();
        self.anchor = self.cursor;
    }

    fn previous(&self) -> usize {
        self.text[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.cursor + self.text[self.cursor..].chars().next().map_or(0, char::len_utf8)
    }

    /// Editing and caret keys. Returns false for any other key.
    pub fn key(&mut self, sym: u32, shift: bool) -> bool {
        let (from, to) = self.range();
        let selected = from != to;
        let target = match sym {
            BACKSPACE | DELETE => {
                if !selected {
                    self.anchor = if sym == BACKSPACE { self.previous() } else { self.next() };
                }
                self.insert("");
                return true;
            }
            LEFT if selected && !shift => from,
            RIGHT if selected && !shift => to,
            LEFT => self.previous(),
            RIGHT => self.next(),
            HOME | UP => 0,
            END | DOWN => self.text.len(),
            _ => return false,
        };
        self.cursor = target;
        if !shift {
            self.anchor = target;
        }
        true
    }

    /// Put the caret at the character nearest to `x`, measured from the text start.
    pub fn click(&mut self, fonts: &Fonts, px: f32, x: f32) {
        let ends = self.text.char_indices().map(|(i, c)| i + c.len_utf8());
        let mut best = (x.abs(), 0);
        for at in ends {
            let distance = (fonts.measure(FontWeight::Regular, &self.text[..at], px) - x).abs();
            if distance < best.0 {
                best = (distance, at);
            }
        }
        self.cursor = best.1;
        self.anchor = best.1;
    }

    /// Left, top, width and height of the box. `x` is the text centre when
    /// `centered`, otherwise the text start.
    pub fn frame(&self, fonts: &Fonts, px: f32, x: f32, center_y: f32, centered: bool, limit: f32) -> (f32, f32, f32, f32) {
        let w = fonts.measure(FontWeight::Regular, &self.text, px).max(12.0) + 8.0;
        let left = if centered { x - w * 0.5 } else { x - 4.0 };
        let h = px + 8.0;
        (left.min(limit - w - 2.0).max(2.0), center_y - h * 0.5, w, h)
    }

    /// White box, 1px black border, blue selection with white text.
    pub fn draw(&self, pm: &mut Pixmap, fonts: &Fonts, px: f32, x: f32, center_y: f32, centered: bool) {
        let (left, top, w, h) = self.frame(fonts, px, x, center_y, centered, pm.width() as f32);
        let black = Color::from_rgba8(0, 0, 0, 255);
        paint::fill_rounded_rect(pm, left, top, w, h, 0.0, black);
        paint::fill_rounded_rect(pm, left + 1.0, top + 1.0, w - 2.0, h - 2.0, 0.0, Color::WHITE);
        let tx = left + 4.0;
        let width = |to: usize| fonts.measure(FontWeight::Regular, &self.text[..to], px);
        let mut text = |pm: &mut Pixmap, value: &str, x: f32, color| {
            fonts.draw_centered(pm, FontWeight::Regular, value, x, center_y, px, color, TextAlign::Left);
        };
        text(pm, &self.text, tx, black);
        let (from, to) = self.range();
        if from != to {
            let sx = tx + width(from);
            paint::fill_rounded_rect(pm, sx, top + 2.0, width(to) - width(from), h - 4.0, 0.0, Color::from_rgba8(0, 120, 215, 255));
            text(pm, &self.text[from..to], sx, Color::WHITE);
        } else {
            paint::fill_rounded_rect(pm, tx + width(from), top + 3.0, 1.0, h - 6.0, 0.0, black);
        }
    }
}
