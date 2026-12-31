//! Renderer for the shared client-side window chrome.
//!
//! The output is a premultiplied RGBA pixmap. The application draws its own
//! content into `layout.content` after chrome rendering; the compositor still
//! owns the rounded outer silhouette and shadow of the real Wayland window.

use jiuxiao_gfx::Pixmap;

use crate::{
    controls::{icons::IconCache, paint},
    typography::Fonts,
};

use super::{
    geometry::ChromeLayout,
    header, titlebar,
    theme::ChromeTheme,
    tokens::*,
    ChromeAction, ChromeHit, WindowChromeState,
};

pub struct ChromeFrame {
    pub pixmap: Pixmap,
    pub hits: Vec<ChromeHit>,
    pub layout: ChromeLayout,
}

pub struct WindowChrome {
    fonts: Fonts,
    icons: IconCache,
}

impl WindowChrome {
    pub fn new(data_dirs: Vec<std::path::PathBuf>) -> Self {
        Self {
            fonts: Fonts::new(),
            icons: IconCache::new(data_dirs),
        }
    }

    pub fn fonts(&self) -> &Fonts {
        &self.fonts
    }

    pub fn render(
        &mut self,
        state: &WindowChromeState,
        width: i32,
        height: i32,
    ) -> Option<ChromeFrame> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let mut pixmap = Pixmap::new(width as u32, height as u32)?;
        let layout = ChromeLayout::new(state, width as f32, height as f32);
        let theme = ChromeTheme::for_mode(state.dark);
        let radius = if state.square_corners {
            0.0
        } else {
            WINDOW_RADIUS
        };

        // Opaque window surface. The reference window is not translucent; the
        // material tokens therefore keep blur at zero for chrome.
        paint::fill_rounded_rect(
            &mut pixmap,
            0.0,
            0.0,
            layout.width,
            layout.height,
            radius,
            theme.window_bg,
        );
        // Tab strip extends under the header, then the header covers the
        // square bottom so the top corners stay rounded and the seam vanishes.
        titlebar::fill_top_rounded(
            &mut pixmap,
            super::geometry::RectF::new(0.0, 0.0, layout.width, TAB_BAR_EXTEND),
            radius,
            if state.dialog_title.is_some() { theme.header } else { theme.tab_bar },
        );
        paint::fill_rounded_rect(
            &mut pixmap,
            0.0,
            HEADER_TOP,
            layout.width,
            layout.content.y - HEADER_TOP,
            0.0,
            theme.header,
        );
        paint::fill_rounded_rect(
            &mut pixmap,
            layout.content.x,
            layout.content.y,
            layout.content.width,
            layout.content.height,
            0.0,
            theme.content,
        );

        let mut hits = titlebar::render(
            &mut pixmap,
            state,
            &layout,
            &self.fonts,
            &mut self.icons,
            &theme,
        );
        hits.extend(header::render(
            &mut pixmap,
            state,
            &layout,
            &self.fonts,
            &theme,
        ));

        paint_frame_border(&mut pixmap, &layout, state.square_corners, state.dark);

        Some(ChromeFrame {
            pixmap,
            hits,
            layout,
        })
    }
}

/// Paint the 1 px window contour on top of everything else.
///
/// The compositor clips every toplevel to the same outer radius. The contour
/// is therefore inset by one pixel: the anti-aliased mask then never slices
/// the border away on the corner arcs. Call this again after application
/// content (sidebars, status bars) has been painted, otherwise those solid
/// surfaces overwrite the contour along the left and bottom edges.
pub fn paint_frame_border(
    pixmap: &mut Pixmap,
    layout: &ChromeLayout,
    square_corners: bool,
    dark: bool,
) {
    let theme = ChromeTheme::for_mode(dark);
    let radius = if square_corners { 0.0 } else { WINDOW_RADIUS };
    // A 1.5 px inset keeps the single-pixel stroke on whole pixel columns:
    // the visible line lands on pixel 1 and never straddles the window edge
    // where the compositor mask blends it away.
    let inset = 1.5;
    paint::stroke_rounded_rect(
        pixmap,
        inset,
        inset,
        layout.width - inset * 2.0,
        layout.height - inset * 2.0,
        (radius - inset).max(0.0),
        theme.border,
        1.0,
    );
    if radius > 0.0 {
        paint::draw_line(
            pixmap,
            radius,
            inset + 0.75,
            layout.width - radius,
            inset + 0.75,
            theme.border_highlight,
            1.0,
        );
    }
}

/// Resolve the topmost chrome action at window-local coordinates.
pub fn hit_test(hits: &[ChromeHit], x: f32, y: f32) -> Option<ChromeAction> {
    hits.iter()
        .rev()
        .find(|hit| hit.rect.contains(x, y))
        .map(|hit| hit.action.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{ChromeFocus, WindowChromeState};

    fn state() -> WindowChromeState {
        WindowChromeState::default()
    }

    #[test]
    fn render_matches_reference_surface_samples() {
        let mut chrome = WindowChrome::new(Vec::new());
        let frame = chrome.render(&state(), 1200, 804).unwrap();
        assert_eq!((frame.pixmap.width(), frame.pixmap.height()), (1200, 804));
        let tab_bar = frame.pixmap.pixel(600, 20).unwrap();
        assert_eq!((tab_bar.red(), tab_bar.green(), tab_bar.blue()), (231, 230, 235));
        let active = frame.pixmap.pixel(100, 30).unwrap();
        assert_eq!((active.red(), active.green(), active.blue()), (255, 255, 255));
        let field = frame.pixmap.pixel(600, 75).unwrap();
        assert_eq!((field.red(), field.green(), field.blue()), (243, 243, 245));
        let header = frame.pixmap.pixel(600, 45).unwrap();
        assert_eq!((header.red(), header.green(), header.blue()), (255, 255, 255));
        let content = frame.pixmap.pixel(600, 300).unwrap();
        assert_eq!((content.red(), content.green(), content.blue()), (255, 255, 255));
    }

    #[test]
    fn dark_mode_changes_surfaces_without_changing_layout() {
        let mut chrome = WindowChrome::new(Vec::new());
        let light = chrome.render(&state(), 1200, 804).unwrap();
        let mut dark_state = state();
        dark_state.dark = true;
        let dark = chrome.render(&dark_state, 1200, 804).unwrap();
        assert_eq!(light.layout, dark.layout);
        let light_tab = light.pixmap.pixel(600, 20).unwrap();
        let dark_tab = dark.pixmap.pixel(600, 20).unwrap();
        assert_ne!(light_tab.red(), dark_tab.red());
    }

    #[test]
    fn active_tab_connects_to_the_header() {
        let mut chrome = WindowChrome::new(Vec::new());
        let frame = chrome.render(&state(), 1200, 804).unwrap();
        let tab = frame.layout.tabs[0].rect;
        let pixel = frame
            .pixmap
            .pixel((tab.x + 20.0) as u32, (HEADER_TOP - 1.0) as u32)
            .unwrap();
        let active = ChromeTheme::light().tab_active.to_color_u8();
        assert_eq!(
            (pixel.red(), pixel.green(), pixel.blue()),
            (active.red(), active.green(), active.blue()),
            "the active tab must reach the header without a tab-bar gap"
        );
    }

    #[test]
    fn chrome_hits_cover_tabs_controls_fields_and_enabled_toolbar() {
        let mut chrome = WindowChrome::new(Vec::new());
        let frame = chrome.render(&state(), 1200, 804).unwrap();
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::ActivateTab(0)));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::CloseTab(0)));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::CloseWindow));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::FocusAddress));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::FocusSearch));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::Toolbar(super::super::ToolbarAction::New)));
        assert!(!frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::Toolbar(super::super::ToolbarAction::Cut)));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::Toolbar(super::super::ToolbarAction::Select)));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ChromeAction::Toolbar(super::super::ToolbarAction::Preview)));
    }

    #[test]
    fn hit_test_uses_topmost_region() {
        let mut chrome = WindowChrome::new(Vec::new());
        let frame = chrome.render(&state(), 1200, 804).unwrap();
        let close = frame.layout.close.center();
        assert_eq!(
            hit_test(&frame.hits, close.0, close.1),
            Some(ChromeAction::CloseWindow)
        );
        let tab_close = frame.layout.tabs[0].close.unwrap().center();
        assert_eq!(
            hit_test(&frame.hits, tab_close.0, tab_close.1),
            Some(ChromeAction::CloseTab(0))
        );
        let address = frame.layout.address.center();
        assert_eq!(
            hit_test(&frame.hits, address.0, address.1),
            Some(ChromeAction::FocusAddress)
        );
    }

    #[test]
    fn focused_field_renders_caret_and_accent_border() {
        let mut chrome = WindowChrome::new(Vec::new());
        let mut state = state();
        state.focus = ChromeFocus::Search;
        let frame = chrome.render(&state, 1200, 804).unwrap();
        let field = frame.layout.search;
        let border = frame
            .pixmap
            .pixel(field.x as u32 + 20, field.y as u32)
            .unwrap();
        assert!(border.blue() > border.red(), "accent border should be blue");
    }

    #[test]
    fn maximized_windows_paint_square_corners() {
        let mut chrome = WindowChrome::new(Vec::new());
        let rounded = chrome.render(&state(), 1200, 804).unwrap();
        assert_eq!(rounded.pixmap.pixel(0, 0).unwrap().alpha(), 0);

        let mut square_state = state();
        square_state.square_corners = true;
        let square = chrome.render(&square_state, 1200, 804).unwrap();
        for (x, y) in [(0, 0), (1199, 0), (0, 803), (1199, 803)] {
            assert_eq!(
                square.pixmap.pixel(x, y).unwrap().alpha(),
                255,
                "corner ({x}, {y}) must be fully painted when maximized"
            );
        }
    }

    #[test]
    fn rounded_contour_is_visible_on_every_corner_arc() {
        let mut chrome = WindowChrome::new(Vec::new());
        let frame = chrome.render(&state(), 1200, 804).unwrap();
        let theme = ChromeTheme::light();
        let border = theme.border.to_color_u8();
        // The contour is inset one pixel and follows a 17 px centre-line arc.
        // Sample near the 45° point of each corner, where an 18 px compositor
        // mask previously sliced the 12 px client border away.
        let (w, h) = (1200i32, 804i32);
        for (x, y) in [(w - 6, h - 6), (w - 6, 5), (5, h - 6)] {
            let pixel = frame.pixmap.pixel(x as u32, y as u32).unwrap();
            assert_eq!(pixel.alpha(), 255, "contour missing at ({x}, {y})");
            assert!(
                pixel.red() < 235 && pixel.red() >= border.red(),
                "expected the warm gray contour at ({x}, {y}), got {pixel:?}"
            );
        }
    }

    #[test]
    fn contour_repaints_over_opaque_application_content() {
        let mut chrome = WindowChrome::new(Vec::new());
        let mut frame = chrome.render(&state(), 1200, 804).unwrap();
        // Sidebars, status bars and list backgrounds are square opaque fills.
        // They used to erase the left and bottom contour and leave the bottom
        // right corner as a soft white smear inside the rounded mask.
        paint::fill_rounded_rect(
            &mut frame.pixmap,
            0.0,
            0.0,
            1200.0,
            804.0,
            0.0,
            jiuxiao_gfx::Color::WHITE,
        );
        paint_frame_border(&mut frame.pixmap, &frame.layout, false, false);
        for (x, y) in [(1, 400), (600, 802), (1198, 400), (1194, 798)] {
            let pixel = frame.pixmap.pixel(x as u32, y as u32).unwrap();
            assert_eq!(pixel.alpha(), 255, "contour missing after content at ({x}, {y})");
            assert!(
                pixel.red() < 240,
                "expected a visible contour after content at ({x}, {y}), got {pixel:?}"
            );
        }
    }
}
