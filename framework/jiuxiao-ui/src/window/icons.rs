//! Window-chrome names for the shared official HarmonyOS Symbol catalog.
//!
//! The semantic names used by chrome are aliases of [`crate::symbols::Symbol`].
//! Codepoints and official resource names live only in that central module.

use crate::typography::Fonts;

pub use crate::symbols::Symbol as ChromeGlyph;

/// Draw an official HM Symbol centred at `(cx, cy)`.
pub fn draw_glyph(
    pixmap: &mut jiuxiao_gfx::Pixmap,
    glyph: ChromeGlyph,
    cx: f32,
    cy: f32,
    size: f32,
    color: jiuxiao_gfx::Color,
    fonts: &Fonts,
) {
    crate::symbols::draw(pixmap, glyph, cx, cy, size, color, fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chrome_glyph_has_an_official_symbol_name_and_codepoint() {
        let glyphs = [
            ChromeGlyph::Home,
            ChromeGlyph::Folder,
            ChromeGlyph::Document,
            ChromeGlyph::Download,
            ChromeGlyph::Picture,
            ChromeGlyph::Music,
            ChromeGlyph::Video,
            ChromeGlyph::Recycle,
            ChromeGlyph::Desktop,
            ChromeGlyph::SmartFolder,
            ChromeGlyph::Search,
            ChromeGlyph::ChevronDown,
            ChromeGlyph::ChevronUp,
            ChromeGlyph::ArrowLeft,
            ChromeGlyph::ArrowRight,
            ChromeGlyph::ArrowUp,
            ChromeGlyph::Refresh,
            ChromeGlyph::Scissors,
            ChromeGlyph::Copy,
            ChromeGlyph::Paste,
            ChromeGlyph::Rename,
            ChromeGlyph::Share,
            ChromeGlyph::Delete,
            ChromeGlyph::Sort,
            ChromeGlyph::Select,
            ChromeGlyph::View,
            ChromeGlyph::More,
            ChromeGlyph::Preview,
            ChromeGlyph::NewItem,
            ChromeGlyph::Close,
            ChromeGlyph::Plus,
            ChromeGlyph::Minimize,
            ChromeGlyph::Maximize,
            ChromeGlyph::Pin,
            ChromeGlyph::Sidebar,
            ChromeGlyph::Star,
            ChromeGlyph::Check,
            ChromeGlyph::List,
            ChromeGlyph::Grid,
        ];
        for glyph in glyphs {
            assert!(!glyph.name().is_empty());
            assert!((glyph.codepoint() as u32) >= 0xF0000);
        }
    }

    #[test]
    fn official_symbols_are_available_in_the_embedded_font() {
        let fonts = Fonts::new();
        for glyph in [ChromeGlyph::Home, ChromeGlyph::Folder, ChromeGlyph::Close] {
            let name = glyph.name();
            let mut pixmap = jiuxiao_gfx::Pixmap::new(32, 32).unwrap();
            draw_glyph(
                &mut pixmap,
                glyph,
                16.0,
                16.0,
                24.0,
                jiuxiao_gfx::Color::from_rgba8(30, 30, 30, 255),
                &fonts,
            );
            assert!(
                pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0),
                "symbol {name} did not render"
            );
        }
    }
}
