//! Window-chrome tokens and decoration policy.
//!
//! Application content is never restyled here. These values describe the
//! optional Harmony titlebar, focus ring, shadow, and rounded-clip contract
//! that the compositor can offer to clients that negotiate server-side
//! decorations. Clients that prefer client-side decorations keep their own
//! chrome and only receive compositor-level shadow/focus treatment where the
//! renderer can do so without altering their surfaces.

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

/// Choose a mode without lying about support.
///
/// `server_side_available` must only be true when the compositor can render
/// the titlebar and route its input. Until that implementation lands, the
/// policy returns `ClientSide` for every client and keeps GTK/Qt applications
/// functional with their own decorations.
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
            titlebar_height: 38.0,
            titlebar_radius: 14.0,
            content_radius: 12.0,
            shadow_radius: 26.0,
            shadow_alpha: 0.34,
            focus_ring_width: 2.0,
            focus_ring_alpha: 0.75,
            close_button_size: 14.0,
            button_spacing: 14.0,
        }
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

