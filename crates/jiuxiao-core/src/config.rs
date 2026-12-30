use std::{
    fs,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::Language;

/// Schema version written by this build.
pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    /// Resolve the configured theme against the desktop's current color scheme.
    pub fn is_dark(self, system_prefers_dark: bool) -> bool {
        match self {
            Self::System => system_prefers_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarPosition {
    #[default]
    Bottom,
    Top,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: ThemeMode,
    /// `#RRGGBB`, used for selection and active indicators.
    pub accent: String,
    /// Absolute path, or empty for the built-in JiuXiao wallpaper.
    pub wallpaper: String,
    pub reduce_motion: bool,
    pub high_contrast: bool,
    pub text_scale: f32,
    /// Interface language: `system`, `vi`, `en` or `zh`.
    pub language: Language,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            accent: "#3B82F6".into(),
            wallpaper: String::new(),
            reduce_motion: false,
            high_contrast: false,
            text_scale: 1.0,
            language: Language::System,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    pub position: TaskbarPosition,
    pub auto_hide: bool,
    pub height: i32,
    pub icon_size: i32,
    pub show_search: bool,
    /// XDG desktop IDs. An empty list lets the shell present discovered apps
    /// in catalog order rather than relying on a hard-coded icon list.
    pub pinned: Vec<String>,
    pub opacity: f32,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            position: TaskbarPosition::Bottom,
            auto_hide: false,
            // Matches the 64 px taskbar strip and 40 px app tiles in the
            // 2026-12-27 taskbar reference.
            height: 64,
            icon_size: 40,
            show_search: true,
            pinned: Vec::new(),
            opacity: 0.92,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub columns: usize,
    pub rows: usize,
    pub opacity: f32,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            columns: 8,
            rows: 5,
            opacity: 0.88,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub do_not_disturb: bool,
    pub history_limit: usize,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            history_limit: 50,
        }
    }
}

/// Complete, versioned user configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JiuXiaoConfig {
    pub version: u32,
    pub appearance: AppearanceConfig,
    pub taskbar: TaskbarConfig,
    pub launcher: LauncherConfig,
    pub notifications: NotificationConfig,
    pub session: SessionConfig,
    pub display: DisplayConfig,
}

/// Idle behaviour and clock format. Zero minutes means never.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub lock_minutes: u32,
    pub sleep_minutes: u32,
    pub clock_12h: bool,
    pub screen_off_minutes: u32,
    pub power_button: PowerButtonAction,
}

/// What a short press of the hardware power button does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerButtonAction {
    #[default]
    PowerOff,
    Sleep,
    Lock,
    ScreenOff,
    Menu,
    Nothing,
}

/// Requested screen mode. Zero means the monitor's preferred mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    pub width: u32,
    pub height: u32,
}

impl Default for JiuXiaoConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            appearance: AppearanceConfig::default(),
            taskbar: TaskbarConfig::default(),
            launcher: LauncherConfig::default(),
            notifications: NotificationConfig::default(),
            session: SessionConfig::default(),
            display: DisplayConfig::default(),
        }
    }
}

impl JiuXiaoConfig {
    /// Clamp unsafe or nonsensical values and reject malformed fields.
    pub fn validate(&mut self) -> Result<(), ConfigError> {
        if self.version != CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion(self.version));
        }

        if !is_hex_color(&self.appearance.accent) {
            return Err(ConfigError::Invalid("appearance.accent must be #RRGGBB".into()));
        }
        if !(0.75..=2.0).contains(&self.appearance.text_scale) {
            return Err(ConfigError::Invalid(
                "appearance.text_scale must be between 0.75 and 2.0".into(),
            ));
        }

        self.taskbar.height = self.taskbar.height.clamp(40, 96);
        self.taskbar.icon_size = self.taskbar.icon_size.clamp(28, 64);
        self.taskbar.opacity = self.taskbar.opacity.clamp(0.35, 1.0);
        // The pinned order is chosen by the user: drop repeats, keep the order.
        let mut seen = std::collections::HashSet::new();
        self.taskbar.pinned.retain(|id| seen.insert(id.clone()));

        self.launcher.columns = self.launcher.columns.clamp(4, 10);
        self.launcher.rows = self.launcher.rows.clamp(3, 8);
        self.launcher.opacity = self.launcher.opacity.clamp(0.4, 1.0);
        self.notifications.history_limit = self.notifications.history_limit.clamp(1, 500);

        Ok(())
    }

    /// Resolve the dark-mode flag for the current system preference.
    pub fn dark_mode(&self, system_prefers_dark: bool) -> bool {
        self.appearance.theme.is_dark(system_prefers_dark)
    }
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read configuration: {0}")]
    Read(#[from] io::Error),
    #[error("configuration is not valid TOML: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("configuration version {0} is newer than this build supports")]
    UnsupportedVersion(u32),
    #[error("configuration migration failed: {0}")]
    Migration(String),
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

/// Result of loading configuration, including recovery and migration state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLoadOutcome {
    /// File did not exist; defaults are in effect.
    Created,
    /// File was read without changes.
    Loaded,
    /// File was migrated from an older schema version.
    Migrated { from: u32 },
    /// File was unreadable or invalid. Defaults are in effect and the original
    /// bytes were copied next to the file with an `.invalid` suffix.
    Recovered {
        reason: String,
        backup: Option<PathBuf>,
    },
}

/// Load configuration, falling back to validated defaults on any error.
///
/// The caller is responsible for surfacing `outcome` in logs or UI. This
/// function never panics and never overwrites the user's file unless the
/// caller explicitly saves the returned value.
pub fn load_or_default(path: &Path) -> (JiuXiaoConfig, ConfigLoadOutcome) {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (JiuXiaoConfig::default(), ConfigLoadOutcome::Created);
        }
        Err(error) => {
            return (
                JiuXiaoConfig::default(),
                ConfigLoadOutcome::Recovered {
                    reason: error.to_string(),
                    backup: None,
                },
            );
        }
    };

    match decode(&raw) {
        Ok((config, migrated_from)) => {
            let outcome = migrated_from
                .map(|from| ConfigLoadOutcome::Migrated { from })
                .unwrap_or(ConfigLoadOutcome::Loaded);
            (config, outcome)
        }
        Err(error) => {
            let backup = backup_invalid(path, &raw);
            (
                JiuXiaoConfig::default(),
                ConfigLoadOutcome::Recovered {
                    reason: error.to_string(),
                    backup,
                },
            )
        }
    }
}

/// Parse and migrate configuration text without touching the filesystem.
pub fn decode(raw: &str) -> Result<(JiuXiaoConfig, Option<u32>), ConfigError> {
    let mut value: toml::Value = toml::from_str(raw)?;
    let table = value
        .as_table_mut()
        .ok_or_else(|| ConfigError::Invalid("top-level TOML value must be a table".into()))?;

    let original_version = table
        .get("version")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0);
    if original_version < 0 || original_version > i64::from(CONFIG_VERSION) {
        return Err(ConfigError::UnsupportedVersion(
            original_version.max(0) as u32,
        ));
    }
    let original_version = original_version as u32;

    let mut current = original_version;
    while current < CONFIG_VERSION {
        migrate(&mut value, current)?;
        current += 1;
    }

    value
        .as_table_mut()
        .expect("validated table")
        .insert("version".into(), toml::Value::Integer(i64::from(CONFIG_VERSION)));

    let mut config: JiuXiaoConfig = value
        .try_into()
        .map_err(|error: toml::de::Error| ConfigError::Parse(error))?;
    config.validate()?;
    Ok((
        config,
        (original_version != CONFIG_VERSION).then_some(original_version),
    ))
}

fn migrate(value: &mut toml::Value, from: u32) -> Result<(), ConfigError> {
    match from {
        0 => {
            // Version 0 was the pre-release format. Its only incompatible key
            // was `taskbar.placement`; the value vocabulary is unchanged.
            if let Some(taskbar) = value.get_mut("taskbar").and_then(toml::Value::as_table_mut) {
                if !taskbar.contains_key("position") {
                    if let Some(placement) = taskbar.remove("placement") {
                        taskbar.insert("position".into(), placement);
                    }
                }
            }
            Ok(())
        }
        other => Err(ConfigError::Migration(format!(
            "no migration registered from schema version {other}"
        ))),
    }
}

fn backup_invalid(path: &Path, raw: &str) -> Option<PathBuf> {
    let backup = path.with_extension("toml.invalid");
    fs::write(&backup, raw).ok().map(|_| backup)
}

/// Persist configuration atomically where the filesystem supports it.
pub fn save_atomic(path: &Path, config: &JiuXiaoConfig) -> Result<(), ConfigError> {
    let mut validated = config.clone();
    validated.validate()?;
    let text = toml::to_string_pretty(&validated).map_err(|error| {
        ConfigError::Invalid(format!("could not serialize configuration: {error}"))
    })?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let temp = path.with_extension("toml.tmp");
    {
        use std::io::Write;
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }

    match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) if path.exists() => {
            // Windows does not replace an existing destination with rename.
            fs::remove_file(path)?;
            fs::rename(&temp, path).map_err(|_| ConfigError::Read(error))
        }
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(ConfigError::Read(error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn defaults_are_valid() {
        let mut config = JiuXiaoConfig::default();
        config.validate().unwrap();
        assert_eq!(config.version, CONFIG_VERSION);
        assert!(!config.taskbar.auto_hide);
        assert_eq!(config.launcher.columns, 8);
    }

    #[test]
    fn round_trip_preserves_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        let mut config = JiuXiaoConfig::default();
        config.appearance.theme = ThemeMode::Dark;
        config.taskbar.height = 60;
        config.taskbar.pinned = vec!["org.example.Editor.desktop".into()];
        save_atomic(&path, &config).unwrap();

        let (loaded, outcome) = load_or_default(&path);
        assert_eq!(outcome, ConfigLoadOutcome::Loaded);
        assert_eq!(loaded, config);
    }

    #[test]
    fn missing_file_returns_defaults_without_creating_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let (config, outcome) = load_or_default(&path);
        assert_eq!(config, JiuXiaoConfig::default());
        assert_eq!(outcome, ConfigLoadOutcome::Created);
        assert!(!path.exists());
    }

    #[test]
    fn migrates_legacy_taskbar_placement() {
        let raw = r#"
            [appearance]
            theme = "dark"

            [taskbar]
            placement = "top"
        "#;
        let (config, from) = decode(raw).unwrap();
        assert_eq!(from, Some(0));
        assert_eq!(config.version, 1);
        assert_eq!(config.taskbar.position, TaskbarPosition::Top);
        assert_eq!(config.appearance.theme, ThemeMode::Dark);
    }

    #[test]
    fn invalid_config_is_backed_up_and_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[taskbar]\nheight = \"not a number\"\n").unwrap();

        let (config, outcome) = load_or_default(&path);
        assert_eq!(config, JiuXiaoConfig::default());
        match outcome {
            ConfigLoadOutcome::Recovered { backup, .. } => {
                let backup = backup.expect("backup should be written");
                assert!(backup.exists());
                assert!(fs::read_to_string(backup).unwrap().contains("not a number"));
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    #[test]
    fn future_schema_is_rejected() {
        let raw = format!("version = {}\n", CONFIG_VERSION + 1);
        assert!(matches!(
            decode(&raw),
            Err(ConfigError::UnsupportedVersion(_))
        ));
    }

    #[test]
    fn invalid_accent_is_rejected() {
        let mut config = JiuXiaoConfig::default();
        config.appearance.accent = "blue".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let mut config = JiuXiaoConfig::default();
        config.taskbar.height = 9999;
        config.launcher.columns = 0;
        config.taskbar.opacity = -1.0;
        config.validate().unwrap();
        assert_eq!(config.taskbar.height, 96);
        assert_eq!(config.launcher.columns, 4);
        assert_eq!(config.taskbar.opacity, 0.35);
    }

    #[test]
    fn pinned_apps_keep_their_order_without_duplicates() {
        let mut config = JiuXiaoConfig::default();
        config.taskbar.pinned = vec!["b".into(), "a".into(), "b".into()];
        config.validate().unwrap();
        assert_eq!(config.taskbar.pinned, ["b", "a"]);
    }

    #[test]
    fn theme_mode_resolution() {
        assert!(ThemeMode::System.is_dark(true));
        assert!(!ThemeMode::System.is_dark(false));
        assert!(!ThemeMode::Light.is_dark(true));
        assert!(ThemeMode::Dark.is_dark(false));
    }
}
