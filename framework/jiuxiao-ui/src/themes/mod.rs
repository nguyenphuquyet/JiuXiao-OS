use jiuxiao_gfx::Color;

/// Resolved colors for one shell frame.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub accent: Color,
    pub accent_soft: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_subtle: Color,
    pub panel: Color,
    pub panel_border: Color,
    pub tile: Color,
    pub tile_hover: Color,
    pub tile_selected: Color,
    pub control_bg: Color,
    pub control_bg_hover: Color,
    pub shadow: Color,
    pub track: Color,
    pub on_accent: Color,
}

/// Parse `#RRGGBB`, falling back to the JiuXiao blue when invalid.
pub fn parse_hex(value: &str, fallback: [u8; 3]) -> [u8; 3] {
    let value = value.trim();
    if value.len() != 7 || !value.starts_with('#') {
        return fallback;
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&value[range], 16).ok();
    match (parse(1..3), parse(3..5), parse(5..7)) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => fallback,
    }
}

pub fn rgba(rgb: [u8; 3], alpha: u8) -> Color {
    Color::from_rgba8(rgb[0], rgb[1], rgb[2], alpha)
}

pub fn rgb(color: Color) -> [u8; 3] {
    let color = color.to_color_u8();
    [color.red(), color.green(), color.blue()]
}

pub fn with_alpha(color: Color, alpha: u8) -> Color {
    rgba(rgb(color), alpha)
}

pub fn mix(left: Color, right: Color, amount: f32) -> Color {
    let amount = amount.clamp(0.0, 1.0);
    let a = left.to_color_u8();
    let b = right.to_color_u8();
    let blend = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * amount).round() as u8;
    Color::from_rgba8(
        blend(a.red(), b.red()),
        blend(a.green(), b.green()),
        blend(a.blue(), b.blue()),
        blend(a.alpha(), b.alpha()),
    )
}

/// Palette for the taskbar, launcher, and quick settings panel.
pub fn palette(dark: bool, accent: [u8; 3]) -> Palette {
    let accent = rgba(accent, 255);
    if dark {
        Palette {
            dark,
            accent,
            accent_soft: with_alpha(accent, 56),
            text: rgba([255, 255, 255], 229),
            text_muted: rgba([255, 255, 255], 153),
            text_subtle: rgba([255, 255, 255], 102),
            panel: rgba([32, 34, 36], 255),
            panel_border: rgba([255, 255, 255], 26),
            tile: rgba([255, 255, 255], 20),
            tile_hover: rgba([255, 255, 255], 31),
            tile_selected: rgba([255, 255, 255], 41),
            control_bg: rgba([255, 255, 255], 25),
            control_bg_hover: rgba([255, 255, 255], 38),
            shadow: rgba([0, 0, 0], 128),
            track: rgba([255, 255, 255], 38),
            on_accent: rgba([255, 255, 255], 255),
        }
    } else {
        Palette {
            dark,
            accent,
            accent_soft: with_alpha(accent, 26),
            text: rgba([0, 0, 0], 229),
            text_muted: rgba([0, 0, 0], 153),
            text_subtle: rgba([0, 0, 0], 102),
            panel: rgba([241, 243, 245], 255),
            panel_border: rgba([255, 255, 255], 204),
            tile: rgba([255, 255, 255], 204),
            tile_hover: rgba([255, 255, 255], 242),
            tile_selected: rgba([255, 255, 255], 255),
            control_bg: rgba([0, 0, 0], 13),
            control_bg_hover: rgba([0, 0, 0], 26),
            shadow: rgba([0, 0, 0], 40),
            track: rgba([0, 0, 0], 25),
            on_accent: rgba([255, 255, 255], 255),
        }
    }
}

/// Taskbar tint before material opacity is applied.
pub fn taskbar_tint(dark: bool) -> Color {
    if dark {
        rgba([25, 27, 34], 255)
    } else {
        rgba([246, 247, 250], 255)
    }
}

/// Deterministic accent color for monogram fallback icons.
pub fn monogram_accent(seed: &str) -> [u8; 3] {
    const COLORS: [[u8; 3]; 12] = [
        [59, 130, 246],
        [124, 92, 255],
        [16, 163, 127],
        [236, 72, 108],
        [245, 158, 11],
        [14, 165, 233],
        [168, 85, 247],
        [239, 68, 68],
        [34, 197, 94],
        [249, 115, 22],
        [99, 102, 241],
        [20, 184, 166],
    ];
    let hash = seed.bytes().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
    });
    COLORS[(hash as usize) % COLORS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hex() {
        assert_eq!(parse_hex("#3B82F6", [0, 0, 0]), [0x3B, 0x82, 0xF6]);
        assert_eq!(parse_hex("3B82F6", [1, 2, 3]), [1, 2, 3]);
        assert_eq!(parse_hex("#GGGGGG", [1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn palettes_have_contrasting_text_and_surfaces() {
        for dark in [false, true] {
            let palette = palette(dark, [59, 130, 246]);
            let text = rgb(palette.text);
            let panel = rgb(palette.panel);
            let text_luma = 0.2126 * f32::from(text[0]) + 0.7152 * f32::from(text[1]) + 0.0722 * f32::from(text[2]);
            let panel_luma =
                0.2126 * f32::from(panel[0]) + 0.7152 * f32::from(panel[1]) + 0.0722 * f32::from(panel[2]);
            assert!((text_luma - panel_luma).abs() > 120.0);
        }
    }

    #[test]
    fn monogram_colors_are_deterministic() {
        assert_eq!(monogram_accent("Files"), monogram_accent("Files"));
        assert_ne!(monogram_accent("Files"), monogram_accent("Music"));
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

/// Resolve the user's choice; high contrast removes translucent text.
pub fn resolve(mode: ThemeMode, system_dark: bool, high_contrast: bool, accent: [u8; 3]) -> Palette {
    let dark = match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => system_dark,
    };
    let mut p = palette(dark, accent);
    if high_contrast {
        p.text = with_alpha(p.text, 255);
        p.text_muted = p.text;
        p.text_subtle = p.text;
    }
    p
}
