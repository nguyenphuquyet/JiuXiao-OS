# Harmony SDK

`sdk/harmony-sdk` is the public, versioned Rust contract between Harmony
Desktop and applications. It deliberately has no dependency on the
compositor, on Wayland, or on runtime-private types.

```toml
[dependencies]
harmony-sdk = { path = "<harmony-checkout>/sdk/harmony-sdk" }
```

## Versioning

```rust
pub const SDK_VERSION: &str = "0.1.0";   // crate version
pub const API_LEVEL: u32 = 1;            // current API level
pub const MIN_SUPPORTED_API_LEVEL: u32 = 1;
pub fn ensure_api_compatible(requested: u32) -> Result<(), SdkError>;
```

`AppMetadata::sdk_api` declares the level an application was built against.
`validate()` rejects values outside `MIN_SUPPORTED_API_LEVEL..=API_LEVEL`.
`ensure_api_compatible(n)` is the same range check for code and is also used
by the CLI manifest validator.

The crate is pre-1.0. Breaking changes are allowed with a minor version bump
until 1.0, but the API-level constant must change whenever the contract breaks
in a way an old application could observe. The full policy is in
[`API_COMPATIBILITY.md`](API_COMPATIBILITY.md).

## Identity and metadata

```rust
pub struct AppMetadata {
    pub id: String,               // reverse-DNS style: org.harmony.Files
    pub name: String,
    pub version: String,          // must contain '.'
    pub description: String,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub permissions: Vec<Permission>,
    pub sdk_api: u32,
}
```

`validate()` enforces:

- `id` length 3..=255, contains `.`, only ASCII alphanumeric plus `.`, `_`, `-`,
  and does not begin or end with `.`;
- non-empty name; version containing a dot;
- API level in range;
- no duplicate permission entries.

`has_permission(Permission)` is a convenience lookup. The SDK itself does not
enforce permissions at call time; a future runtime service must.

## Permissions

```text
notifications      clipboard-read     clipboard-write    file-dialog
settings-read      settings-write     shortcuts          media-controls
system-info        network-status     audio-status       bluetooth-status
power-status       launch-applications
```

Serde names are kebab-case, matching the ids. `changes_shared_state()` is true
for `clipboard-write`, `settings-write`, `shortcuts`, `media-controls`, and
`launch-applications`; read permissions never imply them. Permissions are
declarations in this milestone. **Declaring a permission does not create a
service or grant anything at runtime**; the only shipped integration backend
returns "unavailable" for everything except the theme snapshot.

## Theme

```rust
pub struct ThemeSnapshot {
    pub dark: bool,
    pub accent: [u8; 3],
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub text_scale: f32,
    pub font_family: String,   // "Inter" in the current implementation
}
```

`ThemeSnapshot::from_config(&HarmonyConfig, system_prefers_dark)` derives this
from the shared config. Applications should rebuild their visual tree from
this snapshot rather than reading config files or compositor internals.

## Lifecycle

```rust
pub enum LifecycleEvent { Starting, Activated, Deactivated, Suspended, Resumed, ShuttingDown }
pub trait AppLifecycle { fn on_event(&mut self, event: LifecycleEvent); }
```

These are contract types. No runtime process currently delivers lifecycle
events to applications; `examples/hello-sdk` merely iterates the enum to show
the event values it would handle.

## Request types

The SDK defines validated request/response types for:

- windows: `WindowToken`, `WindowAction`, `WindowRequest` (`validate()` checks
  a non-empty title and non-zero size);
- notifications: `NotificationRequest`, `NotificationAction`,
  `NotificationUrgency`, `NotificationId`;
- shortcuts and menus: `Shortcut` (validated id/accelerator), `MenuEntry`;
- file dialogs: `FileDialogRequest`, `FileDialogMode`, `FileFilter`,
  `FileDialogResponse`;
- clipboard: `ClipboardData`;
- settings: `SettingsSection`;
- media: `MediaMetadata`, `PlaybackState`, `PlaybackCommand`;
- system info: `SystemInfo` (all fields optional so a runtime can withhold
  values it cannot safely disclose).

Type-level validation is implemented and tested where noted; the behaviours
behind them are not.

## `DesktopIntegration`

```rust
pub trait DesktopIntegration {
    fn theme(&self) -> ThemeSnapshot;
    fn system_info(&self) -> Result<SystemInfo, IntegrationError>;
    fn notify(&self, request: &NotificationRequest) -> Result<NotificationId, IntegrationError>;
    fn dismiss_notification(&self, id: &NotificationId) -> Result<(), IntegrationError>;
    fn set_menu(&self, menu: &[MenuEntry]) -> Result<(), IntegrationError>;
    fn set_shortcuts(&self, shortcuts: &[Shortcut]) -> Result<(), IntegrationError>;
    fn request_window(&self, request: &WindowRequest) -> Result<WindowToken, IntegrationError>;
    fn window_action(&self, window: &WindowToken, action: WindowAction) -> Result<(), IntegrationError>;
    fn show_file_dialog(&self, request: &FileDialogRequest) -> Result<FileDialogResponse, IntegrationError>;
    fn read_clipboard(&self, mime_type: &str) -> Result<ClipboardData, IntegrationError>;
    fn write_clipboard(&self, data: &ClipboardData) -> Result<(), IntegrationError>;
    fn set_media_metadata(&self, metadata: &MediaMetadata) -> Result<(), IntegrationError>;
    fn playback_state(&self) -> Result<PlaybackState, IntegrationError>;
}
```

Errors are explicit:

```rust
pub enum IntegrationError {
    Unavailable(String),
    PermissionDenied(String),
    InvalidRequest(String),
}
```

`UnavailableIntegration::new(theme)` implements the trait by returning the
provided theme for `theme()` and `IntegrationError::Unavailable("<method>")`
for every other method. It is the only implementation shipped. It is useful
for tests and for applications that want to degrade visibly.

## Example

`examples/hello-sdk/src/main.rs` is built and run on the host. It exercises
metadata validation, API compatibility, permissions, the theme snapshot, and
the lifecycle enum. It does not call `DesktopIntegration`, because there is no
live service. The `system-integrated` template does call it and shows the
explicit "unavailable" output.

## Not in the SDK yet

- Any IPC transport, async API, or callback/event loop.
- A non-Rust binding (C ABI, GObject introspection, QML plugin).
- Settings read/write types beyond `SettingsSection` and the theme snapshot.
- Permission prompts or revocation.
- Notifications delivered by the compositor (the config has a DND flag, but no
  notification service or UI exists).
- Window/decoration control beyond CSD and basic xdg behaviour.

Do not claim that an app built on these types works "with Harmony Desktop"
until the runtime service that implements the trait exists and has been tested
against it.
