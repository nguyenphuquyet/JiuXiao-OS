//! The system context menu, shared by File Manager and the desktop.
use tiny_skia::Pixmap;

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    typography::{FontWeight, Fonts, TextAlign},
    window::{ChromeTheme, RectF},
};

pub const WIDTH: f32 = 224.0;
pub const ITEM_HEIGHT: f32 = 30.0;

pub struct Row<'a> {
    pub label: &'a str,
    pub icon: Symbol,
    pub shortcut: Option<&'a str>,
    pub enabled: bool,
    pub checked: bool,
}

/// Panel bounds for a menu opened at `(x, y)`, flipped to stay on screen.
pub fn place(x: f32, y: f32, rows: usize, screen: (f32, f32)) -> RectF {
    let height = 12.0 + rows as f32 * ITEM_HEIGHT;
    let left = x.min((screen.0 - WIDTH - 8.0).max(8.0)).max(8.0);
    let top = if y + 8.0 + height <= screen.1 - 8.0 {
        y + 8.0
    } else {
        (y - height - 8.0).max(8.0)
    };
    RectF::new(left, top, WIDTH, height)
}

pub fn row_rect(panel: RectF, index: usize) -> RectF {
    RectF::new(panel.x + 4.0, panel.y + 6.0 + index as f32 * ITEM_HEIGHT, panel.width - 8.0, ITEM_HEIGHT)
}

pub fn draw(pixmap: &mut Pixmap, panel: RectF, rows: &[Row], hover: Option<usize>, theme: &ChromeTheme, fonts: &Fonts) {
    let RectF { x, y, width, height } = panel;
    paint::fill_rounded_rect(pixmap, x, y, width, height, 12.0, theme.header);
    paint::stroke_rounded_rect(pixmap, x + 0.5, y + 0.5, width - 1.0, height - 1.0, 12.0, theme.field_border, 1.0);
    for (index, row) in rows.iter().enumerate() {
        let rect = row_rect(panel, index);
        let mid = rect.y + rect.height * 0.5;
        if row.enabled && hover == Some(index) {
            paint::fill_rounded_rect(pixmap, rect.x, rect.y, rect.width, rect.height, 8.0, theme.hover);
        }
        let color = if row.enabled { theme.text } else { theme.text_disabled };
        let (icon, tint) = if row.checked { (Symbol::Check, theme.accent) } else { (row.icon, color) };
        symbols::draw(pixmap, icon, rect.x + 16.0, mid, 14.0, tint, fonts);
        let label = fonts.fit(FontWeight::Regular, row.label, 13.0, (rect.width - 94.0).max(40.0));
        fonts.draw_centered(pixmap, FontWeight::Regular, &label, rect.x + 34.0, mid, 13.0, color, TextAlign::Left);
        if let Some(shortcut) = row.shortcut {
            fonts.draw_centered(pixmap, FontWeight::Regular, shortcut, rect.right() - 10.0, mid, 11.0, theme.text_disabled, TextAlign::Right);
        }
    }
}
