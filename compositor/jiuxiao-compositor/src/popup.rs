//! Notification popups in the bottom-right corner, newest at the bottom.
use jiuxiao_ui::{
    controls::paint,
    symbols::{self, Symbol},
    typography::{FontWeight, Fonts, TextAlign},
};
use jiuxiao_gfx::{Color, Pixmap};

pub const SIZE: (f64, f64) = (360.0, 80.0);
pub const GAP: f64 = 8.0;
pub const MARGIN: f64 = 12.0;
pub const MAX: usize = 3;
/// Width of the close area at the right edge of a popup.
pub const CLOSE: f64 = 44.0;

pub struct Popup {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub pixmap: Pixmap,
}

impl Popup {
    pub fn new(id: u32, title: String, body: String, dark: bool, fonts: &Fonts) -> Option<Self> {
        let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
        let mut pix = Pixmap::new(w as u32, h as u32)?;
        let (fill, ink, muted) = if dark {
            (Color::from_rgba8(31, 33, 40, 245), Color::WHITE, Color::from_rgba8(255, 255, 255, 160))
        } else {
            (Color::from_rgba8(249, 250, 252, 245), Color::from_rgba8(20, 24, 32, 255), Color::from_rgba8(20, 24, 32, 160))
        };
        paint::fill_rounded_rect(&mut pix, 0.0, 0.0, w, h, 16.0, fill);
        let max = w - 16.0 - CLOSE as f32;
        let shown = fonts.fit(FontWeight::SemiBold, &title, 14.0, max);
        fonts.draw_centered(&mut pix, FontWeight::SemiBold, &shown, 16.0, 28.0, 14.0, ink, TextAlign::Left);
        let shown = fonts.fit(FontWeight::Regular, &body, 12.5, max);
        fonts.draw_centered(&mut pix, FontWeight::Regular, &shown, 16.0, 52.0, 12.5, muted, TextAlign::Left);
        symbols::draw(&mut pix, Symbol::Close, w - 22.0, 22.0, 12.0, ink, fonts);
        Some(Self { id, title, body, pixmap: pix })
    }
}
