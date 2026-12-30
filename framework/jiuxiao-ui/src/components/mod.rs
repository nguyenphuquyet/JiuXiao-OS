//! Shell components.
//!
//! The MVP ships the taskbar, launcher, quick-settings panel, and wallpaper as
//! one scene module because they share hit-testing and state. They are
//! re-exported from here so future components (notifications, overview,
//! widgets, dialogs) can live alongside them without changing consumers.

pub mod flyouts;
pub mod launcher;
pub mod lock;
pub mod settings;
pub mod shell;
pub mod task_view;
pub mod taskbar;

pub use shell::{
    hit_test, AppView, HitRegion, LauncherView, OverlayFrame, OverlayKind, OverlayPanel, QuickView,
    ShellAction, ShellSnapshot, ShellUi, TaskbarFrame,
};
pub use taskbar::{
    pinned_ids, taskbar_apps, taskbar_layout, SystemIcon, TaskbarButton, TaskbarLayout, REFERENCE_WIDTH,
};
