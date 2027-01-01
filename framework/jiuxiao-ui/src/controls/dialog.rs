//! Modal confirmation popup shared by the desktop and the apps.

use jiuxiao_gfx::{Color, Pixmap};

use crate::{
    controls::paint,
    typography::{FontWeight, Fonts, TextAlign},
    window::{theme::ChromeTheme, RectF},
};

const WIDTH: f32 = 420.0;
const PAD: f32 = 24.0;
const LINE: f32 = 20.0;

pub struct Confirm<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub cancel: &'a str,
    pub confirm: &'a str,
    pub destructive: bool,
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub panel: RectF,
    pub cancel: RectF,
    pub confirm: RectF,
}

fn wrap(fonts: &Fonts, text: &str, width: f32) -> Vec<String> {
    let fits = |s: &str| fonts.measure(FontWeight::Regular, s, 13.0) <= width;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_inclusive(' ') {
        if !line.is_empty() && !fits(&format!("{line}{word}")) {
            lines.push(std::mem::take(&mut line));
        }
        // Text without spaces (Chinese) breaks between characters.
        for ch in word.chars() {
            if !line.is_empty() && !fits(&format!("{line}{ch}")) {
                lines.push(std::mem::take(&mut line));
            }
            line.push(ch);
        }
    }
    lines.push(line);
    lines
}

/// Where the popup and its two buttons sit on a `screen` sized surface.
pub fn layout(spec: &Confirm, screen: (f32, f32), fonts: &Fonts) -> Layout {
    let width = WIDTH.min(screen.0 - 32.0);
    let lines = wrap(fonts, spec.body, width - PAD * 2.0).len() as f32;
    let height = 132.0 + lines * LINE;
    let panel = RectF::new(((screen.0 - width) * 0.5).round(), ((screen.1 - height) * 0.5).round(), width, height);
    let button = (width - PAD * 2.0 - 10.0) * 0.5;
    let top = panel.y + height - PAD - 36.0;
    Layout {
        panel,
        cancel: RectF::new(panel.x + PAD, top, button, 36.0),
        confirm: RectF::new(panel.x + PAD + button + 10.0, top, button, 36.0),
    }
}

/// Dim the surface and draw the popup. `focus` outlines the button Enter
/// would press: `Some(true)` is the confirm button.
pub fn draw(pixmap: &mut Pixmap, spec: &Confirm, focus: Option<bool>, theme: &ChromeTheme, fonts: &Fonts) -> Layout {
    let screen = (pixmap.width() as f32, pixmap.height() as f32);
    let at = layout(spec, screen, fonts);
    paint::fill_rounded_rect(pixmap, 0.0, 0.0, screen.0, screen.1, 0.0, Color::from_rgba8(0, 0, 0, 96));
    let RectF { x, y, width, height } = at.panel;
    paint::fill_rounded_rect(pixmap, x, y, width, height, 20.0, theme.header);
    paint::stroke_rounded_rect(pixmap, x + 0.5, y + 0.5, width - 1.0, height - 1.0, 20.0, theme.field_border, 1.0);
    fonts.draw_centered(pixmap, FontWeight::SemiBold, spec.title, x + PAD, y + 34.0, 18.0, theme.text, TextAlign::Left);
    for (row, line) in wrap(fonts, spec.body, width - PAD * 2.0).iter().enumerate() {
        let top = y + 66.0 + row as f32 * LINE;
        fonts.draw_centered(pixmap, FontWeight::Regular, line, x + PAD, top, 13.0, theme.text_secondary, TextAlign::Left);
    }
    let accent = if spec.destructive { theme.close_hover } else { theme.accent };
    for (rect, label, fill, ink, focused) in [
        (at.cancel, spec.cancel, theme.field, theme.text, focus == Some(false)),
        (at.confirm, spec.confirm, accent, Color::WHITE, focus == Some(true)),
    ] {
        paint::fill_rounded_rect(pixmap, rect.x, rect.y, rect.width, rect.height, 18.0, fill);
        if focused {
            paint::stroke_rounded_rect(pixmap, rect.x - 2.0, rect.y - 2.0, rect.width + 4.0, rect.height + 4.0, 20.0, theme.accent, 2.0);
        }
        let (cx, cy) = (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
        fonts.draw_centered(pixmap, FontWeight::Medium, label, cx, cy, 13.5, ink, TextAlign::Center);
    }
    at
}
