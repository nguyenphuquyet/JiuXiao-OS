use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
};

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::{Color, Pixmap};

const FONT_REGULAR: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Regular.ttf");
const FONT_MEDIUM: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Medium.ttf");
const FONT_SEMIBOLD: &[u8] = include_bytes!("../../../../assets/fonts/Inter-SemiBold.ttf");
// Noto Sans CJK SC is licensed under the SIL Open Font License 1.1. The
// checked-in faces are subsets containing only the Chinese UI glyphs used by
// JiuXiao OS; see `assets/fonts/LICENSE-NotoSansSC.txt`.
const FONT_CJK_REGULAR: &[u8] =
    include_bytes!("../../../../assets/fonts/NotoSansSC-Regular-subset.otf");
const FONT_CJK_BOLD: &[u8] =
    include_bytes!("../../../../assets/fonts/NotoSansSC-Bold-subset.otf");
// HM Symbol is the official HarmonyOS symbol font distributed by OpenHarmony.
// It is unmodified (SHA-256 ba347990...63d1) and is embedded under the
// HarmonyOS Sans Fonts License Agreement; see assets/fonts/LICENSE_HMSymbol.txt.
const FONT_SYMBOL: &[u8] = include_bytes!("../../../../assets/fonts/HMSymbolVF.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Regular,
    Medium,
    SemiBold,
}

impl FontWeight {
    fn index(self) -> u8 {
        match self {
            Self::Regular => 0,
            Self::Medium => 1,
            Self::SemiBold => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

type GlyphKey = (u8, u32, char);
type Glyph = (Metrics, Arc<Vec<u8>>);

/// Embedded Inter faces, Noto Sans SC fallback faces, and a small glyph
/// coverage cache. Latin text stays in Inter; Chinese UI labels fall back to
/// Noto Sans SC per glyph so a mixed string such as `上午10:59` renders
/// correctly without a system font dependency.
pub struct Fonts {
    regular: Font,
    medium: Font,
    semibold: Font,
    cjk_regular: Font,
    cjk_bold: Font,
    symbol: Font,
    cache: RefCell<HashMap<GlyphKey, Glyph>>,
}

impl Fonts {
    pub fn new() -> Self {
        let load = |bytes: &'static [u8]| {
            Font::from_bytes(bytes, FontSettings::default()).expect("embedded Inter font must parse")
        };
        Self {
            regular: load(FONT_REGULAR),
            medium: load(FONT_MEDIUM),
            semibold: load(FONT_SEMIBOLD),
            cjk_regular: Font::from_bytes(FONT_CJK_REGULAR, FontSettings::default())
                .expect("embedded Noto Sans SC regular font must parse"),
            cjk_bold: Font::from_bytes(FONT_CJK_BOLD, FontSettings::default())
                .expect("embedded Noto Sans SC bold font must parse"),
            symbol: Font::from_bytes(FONT_SYMBOL, FontSettings::default())
                .expect("embedded HM Symbol font must parse"),
            cache: RefCell::new(HashMap::new()),
        }
    }

    fn font(&self, weight: FontWeight) -> &Font {
        match weight {
            FontWeight::Regular => &self.regular,
            FontWeight::Medium => &self.medium,
            FontWeight::SemiBold => &self.semibold,
        }
    }

    /// Select the face that can draw `ch`. Latin glyphs stay in Inter even
    /// when the requested weight is Medium or SemiBold; missing glyphs fall
    /// back to the matching Noto Sans SC weight.
    fn face(&self, weight: FontWeight, ch: char) -> (u8, &Font) {
        let primary = self.font(weight);
        if primary.has_glyph(ch) {
            return (weight.index(), primary);
        }
        let prefer_bold = matches!(weight, FontWeight::SemiBold);
        if prefer_bold && self.cjk_bold.has_glyph(ch) {
            return (4, &self.cjk_bold);
        }
        if self.cjk_regular.has_glyph(ch) {
            return (3, &self.cjk_regular);
        }
        if self.cjk_bold.has_glyph(ch) {
            return (4, &self.cjk_bold);
        }
        (weight.index(), primary)
    }

    fn glyph(&self, face: u8, font: &Font, ch: char, px: f32) -> Glyph {
        // Quantize to quarter pixels so animations do not thrash the cache.
        let key_px = (px * 4.0).round().max(1.0) as u32;
        let key = (face, key_px, ch);
        if let Some(glyph) = self.cache.borrow().get(&key) {
            return glyph.clone();
        }
        let (metrics, bitmap) = font.rasterize(ch, key_px as f32 / 4.0);
        let glyph = (metrics, Arc::new(bitmap));
        self.cache.borrow_mut().insert(key, glyph.clone());
        glyph
    }

    /// Advance width of `text` at `px`.
    pub fn measure(&self, weight: FontWeight, text: &str, px: f32) -> f32 {
        let mut width = 0.0;
        let mut previous: Option<(char, u8)> = None;
        for ch in text.chars() {
            let (face, font) = self.face(weight, ch);
            if let Some((prev, prev_face)) = previous {
                if prev_face == face {
                    width += font.horizontal_kern(prev, ch, px).unwrap_or(0.0);
                }
            }
            width += font.metrics(ch, px).advance_width;
            previous = Some((ch, face));
        }
        width.max(0.0)
    }

    /// Truncate text with an ellipsis so it fits within `max_width`.
    pub fn fit(&self, weight: FontWeight, text: &str, px: f32, max_width: f32) -> String {
        if self.measure(weight, text, px) <= max_width {
            return text.to_string();
        }
        let ellipsis = "…";
        let ellipsis_width = self.measure(weight, ellipsis, px);
        if ellipsis_width > max_width {
            return String::new();
        }
        let mut result = String::new();
        let mut width = 0.0;
        for ch in text.chars() {
            let advance = self.measure(weight, &ch.to_string(), px);
            if width + advance + ellipsis_width > max_width {
                break;
            }
            result.push(ch);
            width += advance;
        }
        result.push_str(ellipsis);
        result
    }

    /// Draw text with `baseline` as the baseline y coordinate. Returns the
    /// advance width that was drawn.
    pub fn draw(
        &self,
        pixmap: &mut Pixmap,
        weight: FontWeight,
        text: &str,
        x: f32,
        baseline: f32,
        px: f32,
        color: Color,
        align: TextAlign,
    ) -> f32 {
        let width = self.measure(weight, text, px);
        let mut pen_x = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - width * 0.5,
            TextAlign::Right => x - width,
        };

        let rgba = color.to_color_u8();
        let color_alpha = u32::from(rgba.alpha());
        let mut previous: Option<(char, u8)> = None;

        for ch in text.chars() {
            let (face, font) = self.face(weight, ch);
            if let Some((prev, prev_face)) = previous {
                if prev_face == face {
                    pen_x += font.horizontal_kern(prev, ch, px).unwrap_or(0.0);
                }
            }
            let (metrics, bitmap) = self.glyph(face, font, ch, px);
            let glyph_x = pen_x.round() as i32 + metrics.xmin;
            let glyph_y = baseline.round() as i32 - (metrics.ymin + metrics.height as i32);
            blend_coverage(
                pixmap,
                glyph_x,
                glyph_y,
                metrics.width,
                metrics.height,
                &bitmap,
                rgba.red(),
                rgba.green(),
                rgba.blue(),
                color_alpha,
            );
            pen_x += metrics.advance_width;
            previous = Some((ch, face));
        }
        width
    }

    /// Vertically center a single line around `center_y` and draw it.
    pub fn draw_centered(
        &self,
        pixmap: &mut Pixmap,
        weight: FontWeight,
        text: &str,
        x: f32,
        center_y: f32,
        px: f32,
        color: Color,
        align: TextAlign,
    ) -> f32 {
        let baseline = center_y + px * 0.35;
        self.draw(pixmap, weight, text, x, baseline, px, color, align)
    }

    /// Draw one official HarmonyOS Symbol glyph centred in a square of
    /// `px` logical pixels. The glyph is looked up by its official codepoint;
    /// callers should use the named constants in `window::symbols`.
    pub fn draw_symbol(
        &self,
        pixmap: &mut Pixmap,
        symbol: char,
        cx: f32,
        cy: f32,
        px: f32,
        color: Color,
    ) {
        let key_px = (px * 4.0).round().max(1.0) as u32;
        let (metrics, bitmap) = self.glyph(5, &self.symbol, symbol, key_px as f32 / 4.0);
        if metrics.width == 0 || metrics.height == 0 || bitmap.is_empty() {
            return;
        }
        let x = (cx - metrics.width as f32 * 0.5).round() as i32;
        let y = (cy - metrics.height as f32 * 0.5).round() as i32;
        let rgba = color.to_color_u8();
        blend_coverage(
            pixmap,
            x,
            y,
            metrics.width,
            metrics.height,
            &bitmap,
            rgba.red(),
            rgba.green(),
            rgba.blue(),
            u32::from(rgba.alpha()),
        );
    }
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_coverage(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    coverage: &[u8],
    red: u8,
    green: u8,
    blue: u8,
    color_alpha: u32,
) {
    if width == 0 || height == 0 || coverage.len() < width * height {
        return;
    }
    let pixmap_width = pixmap.width() as i32;
    let pixmap_height = pixmap.height() as i32;
    let data = pixmap.data_mut();

    for row in 0..height as i32 {
        let py = y + row;
        if py < 0 || py >= pixmap_height {
            continue;
        }
        for col in 0..width as i32 {
            let px = x + col;
            if px < 0 || px >= pixmap_width {
                continue;
            }
            let mask = u32::from(coverage[row as usize * width + col as usize]);
            if mask == 0 {
                continue;
            }
            let source_alpha = (mask * color_alpha + 127) / 255;
            if source_alpha == 0 {
                continue;
            }
            let inv = 255 - source_alpha;
            let index = (py as usize * pixmap_width as usize + px as usize) * 4;
            let src_r = (u32::from(red) * source_alpha + 127) / 255;
            let src_g = (u32::from(green) * source_alpha + 127) / 255;
            let src_b = (u32::from(blue) * source_alpha + 127) / 255;
            for (channel, src) in [src_r, src_g, src_b].into_iter().enumerate() {
                let dst = u32::from(data[index + channel]);
                data[index + channel] = (src + (dst * inv + 127) / 255).min(255) as u8;
            }
            let dst_alpha = u32::from(data[index + 3]);
            data[index + 3] = (source_alpha + (dst_alpha * inv + 127) / 255).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_load_and_measure() {
        let fonts = Fonts::new();
        let width = fonts.measure(FontWeight::Regular, "JiuXiao", 16.0);
        assert!(width > 40.0 && width < 100.0);
        assert!(fonts.measure(FontWeight::SemiBold, "JiuXiao", 16.0) > 0.0);
    }

    #[test]
    fn cjk_fallback_measures_and_draws_mixed_strings() {
        let fonts = Fonts::new();
        let label = "搜索";
        let clock = "上午10:59";
        assert!(fonts.measure(FontWeight::SemiBold, label, 16.0) > 28.0);
        assert!(fonts.measure(FontWeight::Regular, clock, 13.0) > 40.0);

        let mut pixmap = Pixmap::new(120, 40).unwrap();
        let before = pixmap.data().to_vec();
        fonts.draw(
            &mut pixmap,
            FontWeight::SemiBold,
            label,
            8.0,
            26.0,
            16.0,
            Color::BLACK,
            TextAlign::Left,
        );
        assert_ne!(pixmap.data(), before.as_slice());
        assert!(pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn fit_adds_ellipsis_when_needed() {
        let fonts = Fonts::new();
        let fitted = fonts.fit(FontWeight::Regular, "A very long application name", 14.0, 80.0);
        assert!(fitted.ends_with('…'));
        assert!(fonts.measure(FontWeight::Regular, &fitted, 14.0) <= 80.0);
        assert_eq!(fonts.fit(FontWeight::Regular, "Files", 14.0, 200.0), "Files");
    }

    #[test]
    fn text_actually_changes_pixels() {
        let fonts = Fonts::new();
        let mut pixmap = Pixmap::new(160, 48).unwrap();
        let before = pixmap.data().to_vec();
        fonts.draw(
            &mut pixmap,
            FontWeight::Medium,
            "JiuXiao",
            8.0,
            30.0,
            20.0,
            Color::WHITE,
            TextAlign::Left,
        );
        assert_ne!(before, pixmap.data());
        let opaque_pixels = pixmap.data().chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(opaque_pixels > 100);
    }

    #[test]
    fn drawing_is_clipped_at_edges() {
        let fonts = Fonts::new();
        let mut pixmap = Pixmap::new(20, 12).unwrap();
        fonts.draw(
            &mut pixmap,
            FontWeight::Regular,
            "Clipped text",
            -10.0,
            4.0,
            18.0,
            Color::WHITE,
            TextAlign::Left,
        );
        // No panic and no writes outside the buffer.
        assert_eq!(pixmap.data().len(), 20 * 12 * 4);
    }
}
