//! Shared geometry, spacing, material and motion tokens for window chrome.
//!
//! The values are measured from the supplied 2026-12-28 File Manager
//! references. The compact reference shows a 1130 x 758 window with a narrow
//! sidebar and dense controls; the renderer accepts any logical size, so the
//! measured geometry is expressed as constants rather than a fixed canvas.
//!
//! Keep every visual value used by window chrome here. Application content
//! may use these tokens too, but chrome code must not scatter new literals.

/// Outer window corner radius. This must stay in sync with the compositor's
/// rounded-surface mask (`jiuxiao_ui::tokens::RADIUS_WINDOW`). When the client
/// border and the compositor mask disagree, the mask slices the border off the
/// corner arcs and leaves a soft, broken corner.
pub const WINDOW_RADIUS: f32 = 18.0;
pub const WINDOW_BORDER_WIDTH: f32 = 1.0;

/// Tab strip (the whole top band, not the active tab itself).
pub const TAB_BAR_HEIGHT: f32 = 42.0;
pub const TAB_BAR_EXTEND: f32 = 52.0;
pub const TAB_TOP: f32 = 6.0;
pub const TAB_HEIGHT: f32 = 32.0;
pub const TAB_RADIUS: f32 = 9.0;
pub const TAB_LEFT: f32 = 12.0;
pub const TAB_MAX_WIDTH: f32 = 220.0;
pub const TAB_MIN_WIDTH: f32 = 140.0;
pub const TAB_GAP: f32 = 2.0;
pub const TAB_CLOSE_HIT: f32 = 26.0;
pub const TAB_CLOSE_INSET: f32 = 32.0;
pub const TAB_ICON_INSET: f32 = 22.0;
pub const TAB_ICON_SIZE: f32 = 16.0;
pub const TAB_LABEL_INSET: f32 = 46.0;
pub const TAB_LABEL_PX: f32 = 14.5;
pub const NEW_TAB_WIDTH: f32 = 28.0;
pub const NEW_TAB_HEIGHT: f32 = 32.0;
pub const NEW_TAB_GAP: f32 = 4.0;

/// Window control cluster. The close, maximize/restore and minimize glyph
/// centres are 26, 68 and 108 px from the right window edge.
pub const WINDOW_CONTROL_WIDTH: f32 = 36.0;
pub const WINDOW_CONTROL_HEIGHT: f32 = 32.0;
pub const WINDOW_CONTROL_TOP: f32 = 4.0;
pub const WINDOW_CONTROL_RIGHT_INSET: f32 = 8.0;
pub const WINDOW_CONTROL_GAP: f32 = 0.0;
pub const WINDOW_CONTROL_CLUSTER: f32 = 108.0;

/// Header rows below the tab strip.
pub const HEADER_TOP: f32 = 42.0;
pub const FIELD_TOP: f32 = 49.0;
pub const FIELD_HEIGHT: f32 = 38.0;
pub const FIELD_RADIUS: f32 = 9.0;
pub const FIELD_LEFT: f32 = 144.0;
pub const FIELD_RIGHT_INSET: f32 = 24.0;
pub const FIELD_GAP: f32 = 8.0;
pub const SEARCH_WIDTH: f32 = 320.0;
pub const FIELD_ICON_INSET: f32 = 20.0;
pub const FIELD_TEXT_INSET: f32 = 40.0;
/// Trailing button inside the address field (the reference shows refresh).
pub const FIELD_REFRESH_WIDTH: f32 = 38.0;
pub const FIELD_LABEL_PX: f32 = 14.0;
pub const NAV_BUTTON_SIZE: f32 = 34.0;
pub const NAV_BACK_X: f32 = 32.0;
pub const NAV_FORWARD_X: f32 = 74.0;
pub const NAV_UP_X: f32 = 112.0;
pub const NAV_ICON_SIZE: f32 = 14.0;

/// Navigation toolbar row.
pub const TOOLBAR_TOP: f32 = 87.0;
pub const TOOLBAR_HEIGHT: f32 = 50.0;
pub const TOOLBAR_BOTTOM: f32 = 137.0;
pub const TOOLBAR_LEFT: f32 = 18.0;
pub const TOOLBAR_RIGHT: f32 = 18.0;
pub const TOOLBAR_ICON_BUTTON: f32 = 38.0;
pub const TOOLBAR_BUTTON_RADIUS: f32 = 8.0;
pub const TOOLBAR_ICON_SIZE: f32 = 18.0;
pub const TOOLBAR_LABEL_PX: f32 = 14.0;
pub const TOOLBAR_ITEM_GAP: f32 = 6.0;
pub const TOOLBAR_SEPARATOR_GAP: f32 = 12.0;
pub const TOOLBAR_SEPARATOR_HEIGHT: f32 = 18.0;
pub const TOOLBAR_ICON_INSET: f32 = 10.0;
pub const TOOLBAR_LABEL_INSET: f32 = 32.0;
pub const TOOLBAR_CENTER_Y: f32 = 112.0;

/// Content region below the chrome.
pub const CONTENT_TOP: f32 = 138.0;
pub const CONTENT_TOP_NO_TOOLBAR: f32 = 87.0;
pub const SIDEBAR_WIDTH: f32 = 184.0;
pub const SIDEBAR_DIVIDER: f32 = 1.0;
pub const CONTENT_MAIN_INSET: f32 = 14.0;

/// Typography roles for chrome. These are logical pixels, matching the
/// compact 14.5 px tab labels and 14 px toolbar labels in the reference.
pub const TYPE_TAB: f32 = TAB_LABEL_PX;
pub const TYPE_FIELD: f32 = FIELD_LABEL_PX;
pub const TYPE_TOOLBAR: f32 = TOOLBAR_LABEL_PX;
pub const TYPE_CONTROL_ICON: f32 = 14.0;
pub const TYPE_TITLE: f32 = 16.0;
pub const TYPE_BODY: f32 = 13.0;
pub const TYPE_CAPTION: f32 = 11.0;

/// Motion values used by chrome state transitions. The current software
/// renderer draws static frames; these are the single source for future
/// animated chrome and are consumed by the interaction model tests.
pub const MOTION_HOVER_MS: u32 = 120;
pub const MOTION_PRESS_MS: u32 = 90;
pub const MOTION_TAB_MS: u32 = 180;
pub const MOTION_WINDOW_MS: u32 = 220;

/// Window-chrome material. The supplied reference shows opaque chrome:
/// tab strip, header and toolbar are solid surfaces. No blur is applied to
/// those opaque areas; the compositor still owns rounded clipping and shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeMaterial {
    pub surface_opacity: f32,
    pub border_opacity: f32,
    pub blur_radius: f32,
}

impl Default for ChromeMaterial {
    fn default() -> Self {
        Self {
            surface_opacity: 1.0,
            border_opacity: 1.0,
            blur_radius: 0.0,
        }
    }
}

/// Public compatibility token set. Existing callers only used the fields
/// below; new chrome code uses the named constants in this module.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowChromeTokens {
    pub titlebar_height: f32,
    pub titlebar_radius: f32,
    pub content_radius: f32,
    pub shadow_radius: f32,
    pub shadow_alpha: f32,
    pub focus_ring_width: f32,
    pub focus_ring_alpha: f32,
    pub close_button_size: f32,
    pub button_spacing: f32,
}

impl Default for WindowChromeTokens {
    fn default() -> Self {
        Self {
            titlebar_height: TAB_BAR_HEIGHT,
            titlebar_radius: TAB_RADIUS,
            content_radius: WINDOW_RADIUS,
            shadow_radius: 26.0,
            shadow_alpha: 0.34,
            focus_ring_width: 2.0,
            focus_ring_alpha: 0.75,
            close_button_size: 14.0,
            button_spacing: WINDOW_CONTROL_WIDTH,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_window_geometry_is_consistent() {
        assert_eq!(
            TAB_BAR_HEIGHT + (FIELD_TOP + FIELD_HEIGHT - HEADER_TOP),
            TOOLBAR_TOP
        );
        assert_eq!(TOOLBAR_TOP + TOOLBAR_HEIGHT, TOOLBAR_BOTTOM);
        assert_eq!(TOOLBAR_BOTTOM + 1.0, CONTENT_TOP);
        assert_eq!(WINDOW_CONTROL_CLUSTER, 3.0 * WINDOW_CONTROL_WIDTH);
        assert!(TAB_MIN_WIDTH < TAB_MAX_WIDTH);
        assert!(WINDOW_RADIUS < TAB_BAR_HEIGHT);
    }

    #[test]
    fn chrome_material_is_opaque_by_default() {
        let material = ChromeMaterial::default();
        assert_eq!(material.surface_opacity, 1.0);
        assert_eq!(material.blur_radius, 0.0);
    }
}
