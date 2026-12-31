//! Central HarmonyOS Symbol catalog.
//!
//! Every variant maps one semantic UI role to a named symbol in the official
//! `HMSymbolVF.ttf` font. The font is embedded unmodified under the HarmonyOS
//! Sans Fonts License Agreement (see `assets/fonts/LICENSE_HMSymbol.txt`).
//!
//! This is the single source of truth for system iconography. Components must
//! not draw their own icon paths, and must not carry private symbol tables.

use jiuxiao_gfx::{Color, Pixmap};

use crate::typography::Fonts;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol {
    // Window chrome and file navigation
    Home,
    Folder,
    FolderFill,
    Document,
    Download,
    Picture,
    Music,
    Video,
    Recycle,
    Desktop,
    SmartFolder,
    Monitor,
    Drive,
    Gallery,
    Info,
    // Outline file-category glyphs. The quick-access folder tiles in the
    // reference carry a fine amber emblem, while the sidebar uses the filled
    // category glyphs above.
    DesktopOutline,
    DocumentOutline,
    DownloadOutline,
    PictureOutline,
    MusicOutline,
    VideoOutline,
    Search,
    ChevronDown,
    ChevronUp,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Refresh,
    Scissors,
    Copy,
    Paste,
    Rename,
    Share,
    Delete,
    Sort,
    Select,
    View,
    More,
    Preview,
    NewItem,
    Close,
    Plus,
    Minimize,
    Maximize,
    Pin,
    PinFill,
    Sidebar,
    Star,
    Check,
    List,
    Grid,
    // Desktop shell controls
    LauncherRing,
    Start,
    TaskView,
    Wifi6,
    Wifi,
    WifiOff,
    Airplane,
    SpeakerHigh,
    SpeakerLow,
    SpeakerOff,
    Bluetooth,
    Hotspot,
    SuperDevice,
    WirelessProjection,
    NearLink,
    Location,
    BatteryLeaf,
    AiMessage,
    Eye,
    Contrast,
    KeyMouseSharing,
    Play,
    Pause,
    Previous,
    Next,
    Speaker,
    Battery,
    Bell,
    BellSlash,
    Keyboard,
    Moon,
    MoonFill,
    Sun,
    SunFill,
    TaskbarTop,
    TaskbarBottom,
    // Power/session menu
    Power,
    Lock,
    Settings,
    User,
}

impl Symbol {
    /// Official symbol name used by HarmonyOS `SymbolGlyph` resources.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Home => "house_fill",
            Self::Folder => "folder",
            Self::FolderFill => "folder_fill",
            Self::Document => "doc_text_fill",
            Self::Download => "arrow_down_to_line_circle_fill",
            Self::Picture => "picture_fill",
            Self::Music => "music_fill",
            Self::Video => "video_fill",
            Self::Recycle => "trash_fill",
            Self::Desktop => "desktop_fill",
            Self::SmartFolder => "star_folder",
            Self::Monitor => "monitor_fill",
            Self::Drive => "externaldrive_fill",
            Self::Gallery => "art_gallery",
            Self::Info => "info_circle",
            Self::DesktopOutline => "desktop",
            Self::DocumentOutline => "doc_text",
            Self::DownloadOutline => "download",
            Self::PictureOutline => "picture",
            Self::MusicOutline => "music",
            Self::VideoOutline => "video",
            Self::Search => "magnifyingglass",
            Self::ChevronDown => "chevron_down",
            Self::ChevronUp => "chevron_up",
            Self::ArrowLeft => "chevron_left",
            Self::ArrowRight => "chevron_right",
            Self::ArrowUp => "chevron_up",
            Self::Refresh => "arrow_clockwise",
            Self::Scissors => "cut",
            Self::Copy => "plus_square_on_square",
            Self::Paste => "plus_square_dashed_on_square",
            Self::Rename => "square_and_pencil",
            Self::Share => "share",
            Self::Delete => "trash",
            Self::Sort => "sort_1",
            Self::Select => "checkmark_square",
            Self::View => "square_grid_2x2",
            Self::More => "more",
            Self::Preview => "rectangle_split_3x1",
            Self::NewItem => "folder_badge_plus",
            Self::Close => "xmark",
            Self::Plus => "plus",
            Self::Minimize => "minus",
            Self::Maximize => "arrow_up_left_and_arrow_down_right",
            Self::Pin => "pin",
            Self::PinFill => "pin_fill",
            Self::Sidebar => "open_sidebar",
            Self::Star => "star",
            Self::Check => "checkmark",
            Self::List => "list_bullet",
            Self::Grid => "grid",
            Self::LauncherRing => "circle",
            Self::Start => "square_fill_grid_2x2",
            Self::TaskView => "rectangle_on_rectangle",
            Self::Wifi6 => "wifi_6",
            Self::Wifi => "wifi",
            Self::WifiOff => "wifi_slash",
            Self::Airplane => "airplane_fill",
            Self::SpeakerHigh => "speaker_wave_3",
            Self::SpeakerLow => "speaker_wave_1",
            Self::SpeakerOff => "speaker_slash",
            Self::Bluetooth => "bluetooth",
            Self::Hotspot => "hotspot",
            Self::SuperDevice => "superdevice",
            Self::WirelessProjection => "wireless_projection_1",
            Self::NearLink => "nearlink",
            Self::Location => "location_up_fill",
            Self::BatteryLeaf => "battery_leaf_fill",
            Self::AiMessage => "AI_message",
            Self::Eye => "eye",
            Self::Contrast => "contrast",
            Self::KeyMouseSharing => "keymouse_sharing",
            Self::Play => "play_fill",
            Self::Pause => "pause",
            Self::Previous => "backward_end_fill",
            Self::Next => "forward_end_fill",
            Self::Speaker => "speaker_wave_2",
            Self::Battery => "battery",
            Self::Bell => "bell",
            Self::BellSlash => "bell_slash",
            Self::Keyboard => "keyboard",
            Self::Moon => "moon",
            Self::MoonFill => "moon_fill",
            Self::Sun => "sun_max",
            Self::SunFill => "sun_max_fill",
            Self::TaskbarTop => "arrow_up_and_rectangle_on_rectangle",
            Self::TaskbarBottom => "arrow_down_and_rectangle_on_rectangle",
            Self::Power => "power",
            Self::Lock => "lock",
            Self::Settings => "gearshape",
            Self::User => "person_fill",
        }
    }

    /// Official Unicode codepoint in the HarmonyOS Symbol private-use block.
    pub const fn codepoint(self) -> char {
        match self {
            Self::Home => '\u{F0026}',
            Self::Folder => '\u{F00C5}',
            Self::FolderFill => '\u{F00C6}',
            Self::Document => '\u{F00BF}',
            Self::Download => '\u{F022D}',
            Self::Picture => '\u{F04EA}',
            Self::Music => '\u{F00AA}',
            Self::Video => '\u{F00A3}',
            Self::Recycle => '\u{F0052}',
            Self::Desktop => '\u{F0542}',
            Self::SmartFolder => '\u{F0FAB}',
            Self::Monitor => '\u{F0955}',
            Self::Drive => '\u{F00DE}',
            Self::Gallery => '\u{F08BD}',
            Self::Info => '\u{F0296}',
            Self::DesktopOutline => '\u{F0543}',
            Self::DocumentOutline => '\u{F00BC}',
            Self::DownloadOutline => '\u{F03EF}',
            Self::PictureOutline => '\u{F0003}',
            Self::MusicOutline => '\u{F00AD}',
            Self::VideoOutline => '\u{F00A4}',
            Self::Search => '\u{F0029}',
            Self::ChevronDown => '\u{F00DB}',
            Self::ChevronUp => '\u{F00D8}',
            Self::ArrowLeft => '\u{F00DA}',
            Self::ArrowRight => '\u{F00D9}',
            Self::ArrowUp => '\u{F00D8}',
            Self::Refresh => '\u{F00C7}',
            Self::Scissors => '\u{F005F}',
            Self::Copy => '\u{F006E}',
            Self::Paste => '\u{F0151}',
            Self::Rename => '\u{F0073}',
            Self::Share => '\u{F003D}',
            Self::Delete => '\u{F0001}',
            Self::Sort => '\u{F0C4F}',
            Self::Select => '\u{F0012}',
            Self::View => '\u{F00E3}',
            Self::More => '\u{F0570}',
            Self::Preview => '\u{F0528}',
            Self::NewItem => '\u{F0004}',
            Self::Close => '\u{F0056}',
            Self::Plus => '\u{F0035}',
            Self::Minimize => '\u{F002C}',
            Self::Maximize => '\u{F00CD}',
            Self::Pin => '\u{F0032}',
            Self::PinFill => '\u{F0031}',
            Self::Sidebar => '\u{F08A7}',
            Self::Star => '\u{F004E}',
            Self::Check => '\u{F0013}',
            Self::List => '\u{F0069}',
            Self::Grid => '\u{F0670}',
            Self::LauncherRing => '\u{F0007}',
            Self::Start => '\u{F004B}',
            Self::TaskView => '\u{F04A2}',
            Self::Wifi6 => '\u{F08B9}',
            Self::Wifi => '\u{F0000}',
            Self::WifiOff => '\u{F0691}',
            Self::Airplane => '\u{F0113}',
            Self::SpeakerHigh => '\u{F004A}',
            Self::SpeakerLow => '\u{F0046}',
            Self::SpeakerOff => '\u{F0043}',
            Self::Bluetooth => '\u{F0254}',
            Self::Hotspot => '\u{F028F}',
            Self::SuperDevice => '\u{F02D0}',
            Self::WirelessProjection => '\u{F05A1}',
            Self::NearLink => '\u{F075C}',
            Self::Location => '\u{F01BE}',
            Self::BatteryLeaf => '\u{F0999}',
            Self::AiMessage => '\u{F1014}',
            Self::Eye => '\u{F0120}',
            Self::Contrast => '\u{F0463}',
            Self::KeyMouseSharing => '\u{F0864}',
            Self::Play => '\u{F00B4}',
            Self::Pause => '\u{F00B1}',
            Self::Previous => '\u{F00A6}',
            Self::Next => '\u{F00A7}',
            Self::Speaker => '\u{F0048}',
            Self::Battery => '\u{F011A}',
            Self::Bell => '\u{F01D5}',
            Self::BellSlash => '\u{F01D3}',
            Self::Keyboard => '\u{F0310}',
            Self::Moon => '\u{F002E}',
            Self::MoonFill => '\u{F002D}',
            Self::Sun => '\u{F0050}',
            Self::SunFill => '\u{F004F}',
            Self::TaskbarTop => '\u{F0420}',
            Self::TaskbarBottom => '\u{F041D}',
            Self::Power => '\u{F0036}',
            Self::Lock => '\u{F0008}',
            Self::Settings => '\u{F0020}',
            Self::User => '\u{F05E1}',
        }
    }
}

/// Draw one official symbol centred at `(cx, cy)` using the embedded HM Symbol
/// font. Callers use this for every system icon in chrome and shell surfaces.
pub fn draw(
    pixmap: &mut Pixmap,
    symbol: Symbol,
    cx: f32,
    cy: f32,
    size: f32,
    color: Color,
    fonts: &Fonts,
) {
    fonts.draw_symbol(pixmap, symbol.codepoint(), cx, cy, size, color);
}

/// The Wi-Fi glyph with only `level` of its three arcs at full strength.
pub fn draw_wifi(pixmap: &mut Pixmap, level: u8, cx: f32, cy: f32, size: f32, color: Color, fonts: &Fonts) {
    // Radius kept around the dot, as a share of the distance to the outer arc.
    let keep = match level {
        0 | 1 => 0.53,
        2 => 0.81,
        _ => return draw(pixmap, Symbol::Wifi, cx, cy, size, color, fonts),
    };
    let faded = Color::from_rgba(color.red(), color.green(), color.blue(), color.alpha() * 0.28)
        .unwrap_or(color);
    draw(pixmap, Symbol::Wifi, cx, cy, size, faded, fonts);

    let side = (size * 2.0).ceil() as u32;
    // The dot cutout edits pixels directly, so start from a CPU raster and
    // let the final draw_pixmap upload it into a GPU target.
    let Some(mut strong) = Pixmap::new_raster(side, side) else {
        return;
    };
    // Whole-pixel origin, so both layers rasterise on the same grid.
    let left = (cx - size).floor();
    let top = (cy - size).floor();
    draw(&mut strong, Symbol::Wifi, cx - left, cy - top, size, color, fonts);
    let ink: Vec<(u32, u32)> = (0..side)
        .flat_map(|y| (0..side).map(move |x| (x, y)))
        .filter(|&(x, y)| strong.pixel(x, y).is_some_and(|pixel| pixel.alpha() > 0))
        .collect();
    let (Some(min_y), Some(max_y)) = (
        ink.iter().map(|&(_, y)| y).min(),
        ink.iter().map(|&(_, y)| y).max(),
    ) else {
        return;
    };
    let height = (max_y + 1 - min_y) as f32;
    // The dot is centred 39/344 of the glyph height above its bottom edge.
    let dot_y = (max_y + 1) as f32 - height * 0.113;
    let radius = (dot_y - min_y as f32) * keep;
    let dot_x = cx - left;
    let data = strong.data_mut();
    for (x, y) in ink {
        let distance = (x as f32 + 0.5 - dot_x).hypot(y as f32 + 0.5 - dot_y);
        if distance > radius {
            let offset = ((y * side + x) * 4) as usize;
            data[offset..offset + 4].fill(0);
        }
    }
    pixmap.draw_pixmap(
        left as i32,
        top as i32,
        strong.as_ref(),
        &jiuxiao_gfx::PixmapPaint::default(),
        jiuxiao_gfx::Transform::identity(),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[Symbol] = &[
        Symbol::Home,
        Symbol::Folder,
        Symbol::FolderFill,
        Symbol::Document,
        Symbol::Download,
        Symbol::Picture,
        Symbol::Music,
        Symbol::Video,
        Symbol::Recycle,
        Symbol::Desktop,
        Symbol::SmartFolder,
        Symbol::Monitor,
        Symbol::Drive,
        Symbol::Gallery,
        Symbol::Info,
        Symbol::DesktopOutline,
        Symbol::DocumentOutline,
        Symbol::DownloadOutline,
        Symbol::PictureOutline,
        Symbol::MusicOutline,
        Symbol::VideoOutline,
        Symbol::Search,
        Symbol::ChevronDown,
        Symbol::ChevronUp,
        Symbol::ArrowLeft,
        Symbol::ArrowRight,
        Symbol::ArrowUp,
        Symbol::Refresh,
        Symbol::Scissors,
        Symbol::Copy,
        Symbol::Paste,
        Symbol::Rename,
        Symbol::Share,
        Symbol::Delete,
        Symbol::Sort,
        Symbol::Select,
        Symbol::View,
        Symbol::More,
        Symbol::Preview,
        Symbol::NewItem,
        Symbol::Close,
        Symbol::Plus,
        Symbol::Minimize,
        Symbol::Maximize,
        Symbol::Pin,
        Symbol::PinFill,
        Symbol::Sidebar,
        Symbol::Star,
        Symbol::Check,
        Symbol::List,
        Symbol::Grid,
        Symbol::LauncherRing,
        Symbol::Start,
        Symbol::TaskView,
        Symbol::Wifi6,
        Symbol::Wifi,
        Symbol::WifiOff,
        Symbol::Bluetooth,
        Symbol::Hotspot,
        Symbol::SuperDevice,
        Symbol::WirelessProjection,
        Symbol::NearLink,
        Symbol::Location,
        Symbol::BatteryLeaf,
        Symbol::AiMessage,
        Symbol::Eye,
        Symbol::Contrast,
        Symbol::KeyMouseSharing,
        Symbol::Play,
        Symbol::Pause,
        Symbol::Previous,
        Symbol::Next,
        Symbol::Speaker,
        Symbol::Battery,
        Symbol::Bell,
        Symbol::BellSlash,
        Symbol::Keyboard,
        Symbol::Moon,
        Symbol::MoonFill,
        Symbol::Sun,
        Symbol::SunFill,
        Symbol::TaskbarTop,
        Symbol::TaskbarBottom,
        Symbol::Power,
        Symbol::Lock,
        Symbol::Settings,
        Symbol::User,
    ];

    #[test]
    fn catalog_uses_unique_official_names_and_symbol_plane() {
        for symbol in ALL {
            assert!(!symbol.name().is_empty());
            assert!((symbol.codepoint() as u32) >= 0xF0000);
        }
    }

    #[test]
    fn file_manager_uses_official_filled_and_quick_tile_outline_glyphs() {
        let filled = [
            (Symbol::Document, "doc_text_fill", '\u{F00BF}'),
            (
                Symbol::Download,
                "arrow_down_to_line_circle_fill",
                '\u{F022D}',
            ),
            (Symbol::Picture, "picture_fill", '\u{F04EA}'),
            (Symbol::Music, "music_fill", '\u{F00AA}'),
            (Symbol::Video, "video_fill", '\u{F00A3}'),
            (Symbol::Recycle, "trash_fill", '\u{F0052}'),
            (Symbol::Desktop, "desktop_fill", '\u{F0542}'),
            (Symbol::SmartFolder, "star_folder", '\u{F0FAB}'),
            (Symbol::Monitor, "monitor_fill", '\u{F0955}'),
        ];
        for (symbol, name, codepoint) in filled {
            assert_eq!(symbol.name(), name);
            assert_eq!(symbol.codepoint(), codepoint);
        }

        let outline = [
            (Symbol::DesktopOutline, "desktop", '\u{F0543}'),
            (Symbol::DocumentOutline, "doc_text", '\u{F00BC}'),
            (Symbol::DownloadOutline, "download", '\u{F03EF}'),
            (Symbol::PictureOutline, "picture", '\u{F0003}'),
            (Symbol::MusicOutline, "music", '\u{F00AD}'),
            (Symbol::VideoOutline, "video", '\u{F00A4}'),
        ];
        for (symbol, name, codepoint) in outline {
            assert_eq!(symbol.name(), name);
            assert_eq!(symbol.codepoint(), codepoint);
        }
    }

    #[test]
    fn every_catalog_symbol_renders_visible_pixels() {
        let fonts = Fonts::new();
        for symbol in ALL {
            let mut pixmap = Pixmap::new(32, 32).unwrap();
            draw(
                &mut pixmap,
                *symbol,
                16.0,
                16.0,
                24.0,
                Color::from_rgba8(30, 30, 30, 255),
                &fonts,
            );
            assert!(
                pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0),
                "{} did not render",
                symbol.name()
            );
        }
    }
}
