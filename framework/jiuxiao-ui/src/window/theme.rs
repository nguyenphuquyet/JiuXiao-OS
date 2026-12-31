//! Light and dark palettes for window chrome.
//!
//! The light palette samples the supplied File Manager reference. The dark
//! palette keeps the same semantic roles and contrast hierarchy instead of
//! introducing a second visual language.

use jiuxiao_gfx::Color;

use crate::themes::rgba;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeTheme {
    pub dark: bool,
    pub window_bg: Color,
    pub tab_bar: Color,
    pub tab_active: Color,
    pub tab_hover: Color,
    pub header: Color,
    pub content: Color,
    pub sidebar: Color,
    pub field: Color,
    pub field_hover: Color,
    pub field_border: Color,
    pub toolbar_bg: Color,
    pub border: Color,
    pub border_highlight: Color,
    pub divider: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_disabled: Color,
    pub icon: Color,
    pub icon_muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub hover: Color,
    pub pressed: Color,
    pub selected: Color,
    pub close_hover: Color,
    pub close_icon_hover: Color,
    pub scrollbar: Color,
}

impl ChromeTheme {
    pub fn light() -> Self {
        Self {
            dark: false,
            window_bg: rgba([255, 255, 255], 255),
            tab_bar: rgba([231, 230, 235], 255),
            tab_active: rgba([255, 255, 255], 255),
            tab_hover: rgba([242, 241, 245], 255),
            header: rgba([255, 255, 255], 255),
            content: rgba([255, 255, 255], 255),
            sidebar: rgba([255, 255, 255], 255),
            field: rgba([243, 243, 245], 255),
            field_hover: rgba([239, 239, 242], 255),
            field_border: rgba([224, 224, 229], 255),
            toolbar_bg: rgba([255, 255, 255], 255),
            border: rgba([199, 199, 205], 255),
            border_highlight: rgba([246, 246, 249], 255),
            divider: rgba([218, 218, 223], 255),
            text: rgba([31, 31, 34], 255),
            text_secondary: rgba([107, 107, 114], 255),
            text_disabled: rgba([183, 183, 190], 255),
            icon: rgba([74, 74, 80], 255),
            icon_muted: rgba([139, 139, 146], 255),
            accent: rgba([31, 122, 240], 255),
            accent_soft: rgba([233, 241, 254], 255),
            hover: rgba([244, 244, 247], 255),
            pressed: rgba([233, 233, 237], 255),
            selected: rgba([233, 241, 254], 255),
            close_hover: rgba([232, 17, 35], 255),
            close_icon_hover: rgba([255, 255, 255], 255),
            scrollbar: rgba([190, 190, 197], 255),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            window_bg: rgba([29, 30, 35], 255),
            tab_bar: rgba([32, 33, 38], 255),
            tab_active: rgba([45, 46, 52], 255),
            tab_hover: rgba([40, 41, 47], 255),
            header: rgba([37, 38, 44], 255),
            content: rgba([27, 28, 32], 255),
            sidebar: rgba([31, 32, 37], 255),
            field: rgba([49, 50, 57], 255),
            field_hover: rgba([55, 56, 63], 255),
            field_border: rgba([67, 69, 78], 255),
            toolbar_bg: rgba([37, 38, 44], 255),
            border: rgba([67, 69, 79], 255),
            border_highlight: rgba([55, 57, 66], 255),
            divider: rgba([61, 63, 72], 255),
            text: rgba([241, 241, 244], 255),
            text_secondary: rgba([167, 169, 179], 255),
            text_disabled: rgba([102, 104, 115], 255),
            icon: rgba([208, 210, 220], 255),
            icon_muted: rgba([132, 135, 146], 255),
            accent: rgba([90, 167, 255], 255),
            accent_soft: rgba([35, 58, 87], 255),
            hover: rgba([55, 56, 63], 255),
            pressed: rgba([63, 65, 73], 255),
            selected: rgba([43, 58, 78], 255),
            close_hover: rgba([196, 43, 28], 255),
            close_icon_hover: rgba([255, 255, 255], 255),
            scrollbar: rgba([98, 101, 112], 255),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

impl Default for ChromeTheme {
    fn default() -> Self {
        Self::light()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(color: Color) -> f32 {
        let c = color.to_color_u8();
        0.2126 * f32::from(c.red()) + 0.7152 * f32::from(c.green()) + 0.0722 * f32::from(c.blue())
    }

    #[test]
    fn light_and_dark_text_contrast_remains_readable() {
        for theme in [ChromeTheme::light(), ChromeTheme::dark()] {
            assert!((luma(theme.text) - luma(theme.header)).abs() > 120.0);
            assert!((luma(theme.text) - luma(theme.tab_bar)).abs() > 100.0);
        }
    }

    #[test]
    fn reference_samples_match_measured_surfaces() {
        let light = ChromeTheme::light();
        assert_eq!(light.tab_bar.to_color_u8().red(), 231);
        assert_eq!(light.tab_bar.to_color_u8().green(), 230);
        assert_eq!(light.tab_bar.to_color_u8().blue(), 235);
        assert_eq!(light.field.to_color_u8().red(), 243);
        assert_eq!(light.tab_active.to_color_u8().red(), 255);
    }
}
