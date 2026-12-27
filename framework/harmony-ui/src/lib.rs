//! Reusable Harmony Desktop shell scenes.
//!
//! The UI is rasterized in software into premultiplied RGBA pixmaps. The
//! compositor imports those pixmaps as GPU textures and composites them with
//! real windows and outputs. This crate has no Wayland or window-system
//! dependency, so scenes can be unit-tested and previewed on any host.

pub mod components;
pub mod controls;
pub mod dialogs;
pub mod navigation;
pub mod themes;
pub mod tokens;
pub mod typography;
pub mod window;

pub use components::shell::{
    hit_test, AppView, HitRegion, LauncherView, OverlayFrame, OverlayKind, QuickView, ShellAction,
    ShellSnapshot, ShellUi, TaskbarFrame,
};
pub use themes::{palette, rgba, Palette};
pub use tokens::{Easing, Material, MaterialTokens, MotionToken, MotionTokens};
