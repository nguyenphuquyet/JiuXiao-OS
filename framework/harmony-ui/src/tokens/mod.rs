//! Design tokens exposed to every Harmony shell surface.
//!
//! Material and motion semantics live in `harmony-core` so non-UI services can
//! share them. This module is the UI-facing facade and adds spacing/radius
//! constants for layout code.

pub use harmony_core::material::{Material, MaterialTokens};
pub use harmony_core::motion::{Easing, MotionToken, MotionTokens};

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

/// Taskbar geometry shared by rendering and compositor hit testing.
pub const TASKBAR_DEFAULT_HEIGHT: i32 = 56;
pub const TASKBAR_SEARCH_WIDTH: f32 = 148.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_follows_a_four_pixel_grid() {
        for value in [
            SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, SPACE_8, RADIUS_SMALL, RADIUS_MEDIUM,
            RADIUS_PANEL, TASKBAR_SEARCH_WIDTH,
        ] {
            assert_eq!(value % 2.0, 0.0);
        }
        assert!(SPACE_1 < SPACE_4 && SPACE_4 < SPACE_8);
        assert!(RADIUS_SMALL < RADIUS_MEDIUM && RADIUS_MEDIUM < RADIUS_PANEL);
    }
}

