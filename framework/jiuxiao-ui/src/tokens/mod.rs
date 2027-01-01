//! Design tokens exposed to every JiuXiao shell surface.
//!
//! Material and motion semantics live in `jiuxiao-core` so non-UI services can
//! share them. This module is the UI-facing facade and adds spacing/radius
//! constants for layout code.

pub use jiuxiao_core::material::{Material, MaterialTokens};
pub use jiuxiao_core::motion::{Easing, MotionToken, MotionTokens};

/// Four-pixel base spacing grid.
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;

/// Corner radii used by shell controls and panels.
pub const RADIUS_SMALL: f32 = 12.0;
pub const RADIUS_MEDIUM: f32 = 18.0;
pub const RADIUS_PANEL: f32 = 26.0;

/// Reference-derived outer radii for compositor-managed surfaces.
///
/// These values are logical pixels. The compositor multiplies them by the
/// output scale before applying its rounded-clip shader. The window radius is
/// the outer silhouette radius; clients remain free to draw their own inner
/// content and CSD chrome. Maximized and fullscreen windows use radius 0.
pub const RADIUS_WINDOW: f32 = 18.0;
pub const RADIUS_WINDOW_FLOATING: f32 = 22.0;
pub const RADIUS_DIALOG: f32 = 24.0;
pub const RADIUS_POPUP: f32 = 14.0;
pub const RADIUS_MENU: f32 = 14.0;
pub const RADIUS_TOOLTIP: f32 = 10.0;
pub const RADIUS_CONTROL_CENTER: f32 = 26.0;
pub const RADIUS_NOTIFICATION: f32 = 24.0;
pub const RADIUS_WIDGET: f32 = 22.0;

/// Window shadow geometry in logical pixels. The compositor's shadow shader
/// uses these values for the expanded SDF and its soft falloff.
pub const WINDOW_SHADOW_EXTENT: i32 = 28;
pub const WINDOW_SHADOW_SOFTNESS: f32 = 18.0;
pub const WINDOW_SHADOW_ALPHA_FOCUSED: f32 = 0.38;
pub const WINDOW_SHADOW_ALPHA_UNFOCUSED: f32 = 0.24;

/// Taskbar geometry shared by rendering and compositor hit testing.
pub const TASKBAR_DEFAULT_HEIGHT: i32 = 56;
pub const TASKBAR_SEARCH_WIDTH: f32 = 148.0;

/// HarmonyOS NEXT inspired tokens used by `controls::harmony`.
pub mod harmony {
    pub const BRAND: [u8; 3] = [10, 89, 247];
    pub const SUCCESS: [u8; 3] = [100, 187, 92];
    pub const WARNING: [u8; 3] = [237, 111, 33];
    pub const DANGER: [u8; 3] = [232, 64, 38];

    pub const RADIUS_CHECK: f32 = 6.0;
    pub const RADIUS_FIELD: f32 = 16.0;
    pub const RADIUS_CARD: f32 = 20.0;

    pub const CONTROL_SMALL: f32 = 28.0;
    pub const CONTROL: f32 = 40.0;

    pub const TEXT_CAPTION: f32 = 12.0;
    pub const TEXT_BODY: f32 = 14.0;
    pub const TEXT_BODY_LARGE: f32 = 16.0;
    pub const TEXT_TITLE: f32 = 20.0;
    pub const TEXT_HEADLINE: f32 = 30.0;

    pub const PRESSED_SCALE: f32 = 0.95;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_follows_a_four_pixel_grid() {
        for value in [
            SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, SPACE_8, RADIUS_SMALL, RADIUS_MEDIUM,
            RADIUS_PANEL, RADIUS_WINDOW, RADIUS_WINDOW_FLOATING, RADIUS_DIALOG,
            RADIUS_POPUP, RADIUS_MENU, RADIUS_TOOLTIP, RADIUS_CONTROL_CENTER,
            RADIUS_NOTIFICATION, RADIUS_WIDGET, TASKBAR_SEARCH_WIDTH,
        ] {
            assert_eq!(value % 2.0, 0.0);
        }
        assert!(SPACE_1 < SPACE_4 && SPACE_4 < SPACE_8);
        assert!(RADIUS_SMALL < RADIUS_MEDIUM && RADIUS_MEDIUM < RADIUS_PANEL);
    }
}
