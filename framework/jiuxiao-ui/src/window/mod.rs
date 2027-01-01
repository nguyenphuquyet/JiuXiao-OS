//! Shared HarmonyOS-style window chrome.
//!
//! This module is the single owner of window-frame geometry, tab strip,
//! window controls, header fields, toolbar layout, light/dark palettes and
//! interaction actions. It renders client-side chrome into a pixmap; the
//! compositor continues to own the rounded outer silhouette, shadow, focus,
//! stacking and resize/move semantics for real Wayland windows.
//!
//! The reference for this implementation is the supplied 2026-12-28 File
//! Manager image. Measured values live in [`tokens`]; the renderer accepts
//! any logical size so the same chrome works at HiDPI and different outputs.
//! All icons come from the unmodified official HM Symbol variable font.

pub mod geometry;
pub mod icons;
pub mod model;
pub mod render;
pub mod theme;
pub mod tokens;

mod header;
mod titlebar;

pub use geometry::{ChromeLayout, RectF, TabPlacement};
pub use icons::{draw_glyph, ChromeGlyph};
pub use model::{
    ChromeAction, ChromeFocus, ChromeTab, TabIcon, ToolbarAction, ToolbarItem,
    WindowChromeState,
};
pub use render::{hit_test, paint_frame_border, ChromeFrame, WindowChrome};
pub use theme::ChromeTheme;
pub use tokens::{ChromeMaterial, WindowChromeTokens};

#[derive(Debug, Clone, PartialEq)]
pub struct ChromeHit {
    pub rect: RectF,
    pub action: ChromeAction,
}

/// What a client asked for through `zxdg_toplevel_decoration_v1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationPreference {
    ClientSide,
    ServerSide,
    /// The client has no preference; the compositor may choose.
    Unspecified,
}

/// The compositor's answer to a decoration negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationMode {
    ClientSide,
    ServerSide,
}

/// Choose a mode without claiming capabilities the compositor lacks.
///
/// The renderer in this module is the chrome contract that first-party clients
/// use; it does not by itself make SSD safe for arbitrary GTK/Qt clients.
/// `server_side_available` must only be true once the compositor can render
/// and route input for every server-side decoration it advertises. The
/// JiuXiao compositor now draws and routes a server-side titlebar.
pub fn negotiate_decoration(
    preference: DecorationPreference,
    server_side_available: bool,
) -> DecorationMode {
    match (preference, server_side_available) {
        (DecorationPreference::ServerSide, true) => DecorationMode::ServerSide,
        (DecorationPreference::Unspecified, true) => DecorationMode::ServerSide,
        _ => DecorationMode::ClientSide,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_server_side_falls_back_to_client_side() {
        for preference in [
            DecorationPreference::ClientSide,
            DecorationPreference::ServerSide,
            DecorationPreference::Unspecified,
        ] {
            assert_eq!(
                negotiate_decoration(preference, false),
                DecorationMode::ClientSide
            );
        }
    }

    #[test]
    fn server_side_is_only_offered_when_available() {
        assert_eq!(
            negotiate_decoration(DecorationPreference::ClientSide, true),
            DecorationMode::ClientSide
        );
        assert_eq!(
            negotiate_decoration(DecorationPreference::ServerSide, true),
            DecorationMode::ServerSide
        );
        assert_eq!(
            negotiate_decoration(DecorationPreference::Unspecified, true),
            DecorationMode::ServerSide
        );
    }

    #[test]
    fn chrome_tokens_are_sane() {
        let tokens = WindowChromeTokens::default();
        assert!(tokens.titlebar_height >= 32.0);
        assert!(tokens.shadow_radius > tokens.content_radius);
        assert!((0.0..=1.0).contains(&tokens.shadow_alpha));
        assert!(tokens.focus_ring_width >= 1.0);
    }
}

pub use header::field_index_at;
