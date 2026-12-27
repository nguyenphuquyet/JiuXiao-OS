//! Harmony Desktop public SDK contract.
//!
//! This crate is deliberately independent of the compositor's private types.
//! Applications depend on these versioned data types and traits; the runtime
//! supplies the implementation. Privileged desktop operations are represented
//! as permission-gated requests rather than direct handles.

use std::{
    collections::BTreeSet,
    path::PathBuf,
};

use harmony_core::config::HarmonyConfig;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Semantic version of the published SDK crate.
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Current API level. Increment only for compatible or documented changes.
pub const API_LEVEL: u32 = 1;
/// Oldest API level this SDK can still negotiate.
pub const MIN_SUPPORTED_API_LEVEL: u32 = 1;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SdkError {
    #[error("application metadata is invalid: {0}")]
    InvalidMetadata(String),
    #[error("application targets SDK API {requested}, but this runtime supports {min}..={max}")]
    UnsupportedApi {
        requested: u32,
        min: u32,
        max: u32,
    },
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("request is invalid: {0}")]
    InvalidRequest(String),
    #[error("desktop integration is unavailable: {0}")]
    Unavailable(String),
}

/// Capabilities an application can declare in its manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    Notifications,
    ClipboardRead,
    ClipboardWrite,
    FileDialog,
    SettingsRead,
    SettingsWrite,
    Shortcuts,
    MediaControls,
    SystemInfo,
    NetworkStatus,
    AudioStatus,
    BluetoothStatus,
    PowerStatus,
    LaunchApplications,
}

impl Permission {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::ClipboardRead => "clipboard-read",
            Self::ClipboardWrite => "clipboard-write",
            Self::FileDialog => "file-dialog",
            Self::SettingsRead => "settings-read",
            Self::SettingsWrite => "settings-write",
            Self::Shortcuts => "shortcuts",
            Self::MediaControls => "media-controls",
            Self::SystemInfo => "system-info",
            Self::NetworkStatus => "network-status",
            Self::AudioStatus => "audio-status",
            Self::BluetoothStatus => "bluetooth-status",
            Self::PowerStatus => "power-status",
            Self::LaunchApplications => "launch-applications",
        }
    }

    /// Permissions that can change shared system state are never implied by a
    /// read permission and must be requested explicitly.
    pub const fn changes_shared_state(self) -> bool {
        matches!(
            self,
            Self::ClipboardWrite
                | Self::SettingsWrite
                | Self::Shortcuts
                | Self::MediaControls
                | Self::LaunchApplications
        )
    }
}

/// Stable application identity and metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppMetadata {
    /// Reverse-DNS identifier, e.g. `org.harmony.Files`.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub permissions: Vec<Permission>,
    /// API level the application was built against.
    pub sdk_api: u32,
}

impl AppMetadata {
    pub fn validate(&self) -> Result<(), SdkError> {
        validate_app_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err(SdkError::InvalidMetadata("name must not be empty".into()));
        }
        if self.version.trim().is_empty() || !self.version.contains('.') {
            return Err(SdkError::InvalidMetadata(
                "version must be a semantic version such as 1.0.0".into(),
            ));
        }
        if self.sdk_api < MIN_SUPPORTED_API_LEVEL || self.sdk_api > API_LEVEL {
            return Err(SdkError::UnsupportedApi {
                requested: self.sdk_api,
                min: MIN_SUPPORTED_API_LEVEL,
                max: API_LEVEL,
            });
        }
        let mut seen = BTreeSet::new();
        for permission in &self.permissions {
            if !seen.insert(*permission) {
                return Err(SdkError::InvalidMetadata(format!(
                    "permission {} is listed more than once",
                    permission.id()
                )));
            }
        }
        Ok(())
    }

    pub fn has_permission(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

pub fn validate_app_id(id: &str) -> Result<(), SdkError> {
    let valid = id.len() >= 3
        && id.len() <= 255
        && id.contains('.')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !id.starts_with('.')
        && !id.ends_with('.');
    if valid {
        Ok(())
    } else {
        Err(SdkError::InvalidMetadata(format!(
            "id `{id}` must be a reverse-DNS-style identifier"
        )))
    }
}

pub fn ensure_api_compatible(requested: u32) -> Result<(), SdkError> {
    if (MIN_SUPPORTED_API_LEVEL..=API_LEVEL).contains(&requested) {
        Ok(())
    } else {
        Err(SdkError::UnsupportedApi {
            requested,
            min: MIN_SUPPORTED_API_LEVEL,
            max: API_LEVEL,
        })
    }
}

/// Resolved theme values. Applications should rebuild their visual tree when
/// this snapshot changes instead of reading compositor internals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeSnapshot {
    pub dark: bool,
    pub accent: [u8; 3],
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub text_scale: f32,
    pub font_family: String,
}

impl ThemeSnapshot {
    pub fn from_config(config: &HarmonyConfig, system_prefers_dark: bool) -> Self {
        let accent = parse_accent(&config.appearance.accent);
        Self {
            dark: config.appearance.theme.is_dark(system_prefers_dark),
            accent,
            high_contrast: config.appearance.high_contrast,
            reduced_motion: config.appearance.reduce_motion,
            text_scale: config.appearance.text_scale,
            font_family: "Inter".into(),
        }
    }
}

fn parse_accent(value: &str) -> [u8; 3] {
    let value = value.trim();
    if value.len() != 7 || !value.starts_with('#') {
        return [59, 130, 246];
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&value[range], 16).ok();
    match (parse(1..3), parse(3..5), parse(5..7)) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => [59, 130, 246],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifecycleEvent {
    Starting,
    Activated,
    Deactivated,
    Suspended,
    Resumed,
    ShuttingDown,
    Terminated,
}

pub trait AppLifecycle {
    fn on_lifecycle(&mut self, event: LifecycleEvent);
}

/// Opaque handle for a window owned by the calling application.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowToken(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowAction {
    Close,
    Focus,
    Minimize,
    Maximize,
    Unmaximize,
    Fullscreen,
    Unfullscreen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRequest {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub min_width: Option<u32>,
    pub min_height: Option<u32>,
}

impl WindowRequest {
    pub fn validate(&self) -> Result<(), SdkError> {
        if self.title.trim().is_empty() {
            return Err(SdkError::InvalidRequest("window title is empty".into()));
        }
        if self.width == 0 || self.height == 0 {
            return Err(SdkError::InvalidRequest(
                "window dimensions must be non-zero".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationUrgency {
    Low,
    Normal,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationAction {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationRequest {
    pub title: String,
    pub body: String,
    pub urgency: NotificationUrgency,
    pub actions: Vec<NotificationAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NotificationId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub id: String,
    pub accelerator: String,
    pub description: String,
}

impl Shortcut {
    pub fn validate(&self) -> Result<(), SdkError> {
        if self.id.trim().is_empty() || self.accelerator.trim().is_empty() {
            return Err(SdkError::InvalidRequest(
                "shortcut id and accelerator must not be empty".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuEntry {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub children: Vec<MenuEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileDialogMode {
    OpenFile,
    OpenFolder,
    SaveFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDialogRequest {
    pub title: String,
    pub mode: FileDialogMode,
    pub multiple: bool,
    pub filters: Vec<FileFilter>,
    /// Suggested directory. The desktop may ignore it if it is not accessible.
    pub directory: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDialogResponse {
    pub paths: Vec<PathBuf>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardData {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsSection {
    Appearance,
    Taskbar,
    Desktop,
    Display,
    Sound,
    Network,
    Bluetooth,
    Power,
    Notifications,
    Widgets,
    Shortcuts,
    Accessibility,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackCommand {
    Play,
    Pause,
    Next,
    Previous,
    Stop,
}

/// Non-sensitive system information an application may request. Fields are
/// optional so a runtime can withhold anything it cannot safely disclose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os_name: Option<String>,
    pub kernel_version: Option<String>,
    pub desktop: Option<String>,
    pub compositor: Option<String>,
    pub session_type: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum IntegrationError {
    #[error("integration is not available in this runtime: {0}")]
    Unavailable(String),
    #[error("the application lacks permission: {0}")]
    PermissionDenied(String),
    #[error("the request is invalid: {0}")]
    InvalidRequest(String),
}

/// The public desktop-integration contract.
///
/// The runtime implements this trait. Methods return errors instead of
/// pretending an unavailable desktop service succeeded. Applications must not
/// assume that every method is implemented by every runtime version.
pub trait DesktopIntegration {
    fn theme(&self) -> ThemeSnapshot;
    fn system_info(&self) -> Result<SystemInfo, IntegrationError>;
    fn notify(&self, request: &NotificationRequest)
        -> Result<NotificationId, IntegrationError>;
    fn dismiss_notification(&self, id: &NotificationId) -> Result<(), IntegrationError>;
    fn set_menu(&self, menu: &[MenuEntry]) -> Result<(), IntegrationError>;
    fn set_shortcuts(&self, shortcuts: &[Shortcut]) -> Result<(), IntegrationError>;
    fn request_window(&self, request: &WindowRequest) -> Result<WindowToken, IntegrationError>;
    fn window_action(
        &self,
        window: &WindowToken,
        action: WindowAction,
    ) -> Result<(), IntegrationError>;
    fn show_file_dialog(
        &self,
        request: &FileDialogRequest,
    ) -> Result<FileDialogResponse, IntegrationError>;
    fn read_clipboard(&self, mime_type: &str) -> Result<ClipboardData, IntegrationError>;
    fn write_clipboard(&self, data: &ClipboardData) -> Result<(), IntegrationError>;
    fn set_media_metadata(&self, metadata: &MediaMetadata) -> Result<(), IntegrationError>;
    fn playback_state(&self) -> Result<PlaybackState, IntegrationError>;
}

/// Helper for applications that need a deterministic "not available" backend.
/// It is useful in tests and in runtimes that do not yet provide a service.
#[derive(Debug, Clone)]
pub struct UnavailableIntegration {
    theme: ThemeSnapshot,
}

impl UnavailableIntegration {
    pub fn new(theme: ThemeSnapshot) -> Self {
        Self { theme }
    }

    fn unavailable<T>(&self, method: &str) -> Result<T, IntegrationError> {
        Err(IntegrationError::Unavailable(method.into()))
    }
}

impl DesktopIntegration for UnavailableIntegration {
    fn theme(&self) -> ThemeSnapshot {
        self.theme.clone()
    }
    fn system_info(&self) -> Result<SystemInfo, IntegrationError> {
        self.unavailable("system_info")
    }
    fn notify(&self, _request: &NotificationRequest) -> Result<NotificationId, IntegrationError> {
        self.unavailable("notify")
    }
    fn dismiss_notification(&self, _id: &NotificationId) -> Result<(), IntegrationError> {
        self.unavailable("dismiss_notification")
    }
    fn set_menu(&self, _menu: &[MenuEntry]) -> Result<(), IntegrationError> {
        self.unavailable("set_menu")
    }
    fn set_shortcuts(&self, _shortcuts: &[Shortcut]) -> Result<(), IntegrationError> {
        self.unavailable("set_shortcuts")
    }
    fn request_window(&self, _request: &WindowRequest) -> Result<WindowToken, IntegrationError> {
        self.unavailable("request_window")
    }
    fn window_action(
        &self,
        _window: &WindowToken,
        _action: WindowAction,
    ) -> Result<(), IntegrationError> {
        self.unavailable("window_action")
    }
    fn show_file_dialog(
        &self,
        _request: &FileDialogRequest,
    ) -> Result<FileDialogResponse, IntegrationError> {
        self.unavailable("show_file_dialog")
    }
    fn read_clipboard(&self, _mime_type: &str) -> Result<ClipboardData, IntegrationError> {
        self.unavailable("read_clipboard")
    }
    fn write_clipboard(&self, _data: &ClipboardData) -> Result<(), IntegrationError> {
        self.unavailable("write_clipboard")
    }
    fn set_media_metadata(&self, _metadata: &MediaMetadata) -> Result<(), IntegrationError> {
        self.unavailable("set_media_metadata")
    }
    fn playback_state(&self) -> Result<PlaybackState, IntegrationError> {
        self.unavailable("playback_state")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata() -> AppMetadata {
        AppMetadata {
            id: "org.harmony.Files".into(),
            name: "Files".into(),
            version: "1.0.0".into(),
            description: "Browse files".into(),
            icon: Some("org.harmony.Files".into()),
            categories: vec!["Utility".into()],
            permissions: vec![Permission::FileDialog, Permission::ClipboardWrite],
            sdk_api: API_LEVEL,
        }
    }

    #[test]
    fn valid_metadata_passes_and_permissions_are_explicit() {
        let metadata = metadata();
        metadata.validate().unwrap();
        assert!(metadata.has_permission(Permission::ClipboardWrite));
        assert!(!metadata.has_permission(Permission::Notifications));
        assert!(Permission::ClipboardWrite.changes_shared_state());
        assert!(!Permission::ClipboardRead.changes_shared_state());
    }

    #[test]
    fn invalid_ids_versions_and_duplicate_permissions_are_rejected() {
        let mut bad = metadata();
        bad.id = "Not Reverse DNS".into();
        assert!(bad.validate().is_err());

        let mut bad = metadata();
        bad.version = "1".into();
        assert!(bad.validate().is_err());

        let mut bad = metadata();
        bad.permissions = vec![Permission::FileDialog, Permission::FileDialog];
        assert!(bad.validate().is_err());
    }

    #[test]
    fn future_api_level_is_rejected() {
        let mut future = metadata();
        future.sdk_api = API_LEVEL + 1;
        assert!(matches!(
            future.validate(),
            Err(SdkError::UnsupportedApi { .. })
        ));
        assert!(ensure_api_compatible(API_LEVEL).is_ok());
        assert!(ensure_api_compatible(0).is_err());
    }

    #[test]
    fn theme_snapshot_resolves_system_and_explicit_modes() {
        let mut config = HarmonyConfig::default();
        config.appearance.theme = harmony_core::config::ThemeMode::System;
        config.appearance.accent = "#112233".into();
        config.appearance.text_scale = 1.25;
        let light = ThemeSnapshot::from_config(&config, false);
        assert!(!light.dark);
        assert_eq!(light.accent, [0x11, 0x22, 0x33]);
        assert_eq!(light.text_scale, 1.25);
        assert!(ThemeSnapshot::from_config(&config, true).dark);
    }

    #[test]
    fn unavailable_integration_reports_errors_instead_of_faking_success() {
        let integration = UnavailableIntegration::new(ThemeSnapshot::from_config(
            &HarmonyConfig::default(),
            false,
        ));
        let result = integration.notify(&NotificationRequest {
            title: "Hi".into(),
            body: "Body".into(),
            urgency: NotificationUrgency::Normal,
            actions: vec![],
        });
        assert!(matches!(result, Err(IntegrationError::Unavailable(_))));
    }

    #[test]
    fn window_and_shortcut_requests_validate() {
        let request = WindowRequest {
            title: "Files".into(),
            width: 1000,
            height: 700,
            resizable: true,
            min_width: Some(400),
            min_height: Some(300),
        };
        request.validate().unwrap();
        let mut invalid = request;
        invalid.width = 0;
        assert!(invalid.validate().is_err());

        let shortcut = Shortcut {
            id: "new-tab".into(),
            accelerator: "Ctrl+T".into(),
            description: "New tab".into(),
        };
        shortcut.validate().unwrap();
    }
}

