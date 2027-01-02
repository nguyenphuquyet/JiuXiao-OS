//! Reusable JiuXiao OS shell scenes.
//!
//! The UI is rasterized in software into premultiplied RGBA pixmaps. The
//! compositor imports those pixmaps as GPU textures and composites them with
//! real windows and outputs. This crate has no Wayland or window-system
//! dependency, so scenes can be unit-tested and previewed on any host.

pub mod components;
pub mod controls;
pub mod dialogs;
pub mod navigation;
pub mod symbols;
pub mod themes;
pub mod tokens;
pub mod typography;
pub mod window;

pub use components::shell::{
    hit_test, AppView, HitRegion, LauncherView, OverlayFrame, OverlayKind, OverlayPanel, PowerHover,
    PreviewCard, PreviewThumbnail, QuickView, ShellAction, ShellSnapshot, ShellUi, TaskbarFrame,
    TrayHover, NetworkStatus, CcPage, ControlState, WindowPreviewView,
};
pub use components::flyouts::{Flyout, InputLayout};
pub use components::task_view::{task_view_layout, TaskViewCard, TaskViewItem, TASK_VIEW_RADIUS};
pub use themes::{palette, rgba, Palette};
pub use tokens::{Easing, Material, MaterialTokens, MotionToken, MotionTokens};
pub use components::launcher::{
    folder_grid, launcher_grid, FolderView, LauncherCmd, LauncherGrid,
};

/// Decode a PNG file, or `None` when it is missing or unreadable.
pub fn load_png(path: &std::path::Path) -> Option<jiuxiao_gfx::Pixmap> {
    jiuxiao_gfx::Pixmap::load_png(path).ok()
}
