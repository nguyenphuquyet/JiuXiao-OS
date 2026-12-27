//! Shell components.
//!
//! The MVP ships the taskbar, launcher, quick-settings panel, and wallpaper as
//! one scene module because they share hit-testing and state. They are
//! re-exported from here so future components (notifications, overview,
//! widgets, dialogs) can live alongside them without changing consumers.

pub mod shell;

pub use shell::{
    hit_test, AppView, HitRegion, LauncherView, OverlayFrame, OverlayKind, QuickView, ShellAction,
    ShellSnapshot, ShellUi, TaskbarFrame,
};

