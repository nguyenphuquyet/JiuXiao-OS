//! Shared input-method configuration for the compositor and Settings.
//!
//! The JSON file is the single source of truth. Settings writes it atomically
//! and sends a best-effort Unix-socket notification; the compositor also checks
//! the file's metadata from its normal event-loop tick as a fallback.

use std::{
    collections::HashSet,
    fs,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const IME_CONFIG_DIR: &str = "harmony-desktop";
pub const IME_CONFIG_FILE: &str = "ime.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImeInputMethod {
    #[default]
    #[serde(rename = "Telex")]
    Telex,
    #[serde(rename = "VNI")]
    Vni,
}

impl ImeInputMethod {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Telex => "Telex",
            Self::Vni => "VNI",
        }
    }

    pub const fn fcitx_name(self) -> &'static str {
        self.label()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImeToneStyle {
    #[default]
    #[serde(rename = "Modern")]
    Modern,
    #[serde(rename = "Traditional")]
    Traditional,
}

impl ImeToneStyle {
    pub const fn fcitx_modern(self) -> bool {
        matches!(self, Self::Modern)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImeShortcut {
    #[default]
    #[serde(rename = "Ctrl+Space")]
    CtrlSpace,
    #[serde(rename = "Super+Space")]
    SuperSpace,
    #[serde(rename = "Alt+Z")]
    AltZ,
}

impl ImeShortcut {
    pub const ALL: [Self; 3] = [Self::CtrlSpace, Self::SuperSpace, Self::AltZ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::CtrlSpace => "Ctrl+Space",
            Self::SuperSpace => "Super+Space",
            Self::AltZ => "Alt+Z",
        }
    }

    pub const fn uses_super(self) -> bool {
        matches!(self, Self::SuperSpace)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImeMacro {
    pub from: String,
    pub to: String,
}

/// Shared JSON schema. Every field has a default so older files keep working
/// when a new preference is added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImeConfig {
    /// `false` means English (the keyboard-us engine); `true` means Vietnamese.
    pub enabled: bool,
    pub input_method: ImeInputMethod,
    pub tone_style: ImeToneStyle,
    pub auto_restore_english: bool,
    pub shortcut: ImeShortcut,
    pub shortcuts_enabled: bool,
    pub macro_table: Vec<ImeMacro>,
}

impl Default for ImeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            input_method: ImeInputMethod::Telex,
            tone_style: ImeToneStyle::Modern,
            auto_restore_english: true,
            shortcut: ImeShortcut::CtrlSpace,
            shortcuts_enabled: true,
            macro_table: Vec::new(),
        }
    }
}

impl ImeConfig {
    pub fn normalize(&mut self) {
        for entry in &mut self.macro_table {
            entry.from = entry.from.trim().to_string();
            entry.to = entry.to.trim().to_string();
        }
    }

    pub fn validate(&self) -> Result<(), ImeConfigError> {
        let mut seen = HashSet::new();
        for entry in &self.macro_table {
            if entry.from.is_empty() || entry.to.is_empty() {
                return Err(ImeConfigError::Invalid(
                    "macro entries need both a shortcut and replacement text".into(),
                ));
            }
            if entry.from.chars().count() > 64 || entry.to.chars().count() > 512 {
                return Err(ImeConfigError::Invalid(
                    "macro entries are too long (64/512 characters maximum)".into(),
                ));
            }
            if entry.from.contains(':') {
                return Err(ImeConfigError::Invalid(
                    "macro shortcuts cannot contain ':'".into(),
                ));
            }
            if entry
                .from
                .chars()
                .chain(entry.to.chars())
                .any(|ch| ch == '\n' || ch == '\r')
            {
                return Err(ImeConfigError::Invalid(
                    "macro entries cannot contain line breaks".into(),
                ));
            }
            if !seen.insert(entry.from.to_lowercase()) {
                return Err(ImeConfigError::Invalid(format!(
                    "duplicate macro shortcut `{}`",
                    entry.from
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum ImeConfigError {
    #[error("could not read or write IME configuration: {0}")]
    Io(#[from] io::Error),
    #[error("invalid IME configuration: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("invalid IME configuration: {0}")]
    Invalid(String),
}

/// Per-user configuration directory shared by the shell and Settings.
pub fn config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        if !path.is_empty() {
            return PathBuf::from(path).join(IME_CONFIG_DIR);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".config").join(IME_CONFIG_DIR);
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile).join(".config").join(IME_CONFIG_DIR);
        }
    }
    PathBuf::from(".config").join(IME_CONFIG_DIR)
}

pub fn config_path() -> PathBuf {
    config_dir().join(IME_CONFIG_FILE)
}

/// Well-known local socket used to wake the compositor immediately.
pub fn socket_path() -> PathBuf {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !runtime.is_empty() {
            return PathBuf::from(runtime).join("harmony-desktop-ime.sock");
        }
    }
    std::env::temp_dir().join("harmony-desktop-ime.sock")
}

pub fn load(path: &Path) -> Result<ImeConfig, ImeConfigError> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(ImeConfig::default()),
        Err(error) => return Err(error.into()),
    };
    let mut config: ImeConfig = serde_json::from_str(&raw)?;
    config.normalize();
    config.validate()?;
    Ok(config)
}

/// Load the shared file, importing the previous fcitx5-unikey preferences when
/// the file does not exist yet. The import is best-effort and never required
/// for the JSON file to work.
pub fn load_or_import_fcitx(path: &Path) -> Result<ImeConfig, ImeConfigError> {
    if path.exists() {
        return load(path);
    }
    let mut config = ImeConfig::default();
    if let Some(dir) = fcitx_config_dir() {
        import_fcitx_dir(&mut config, &dir);
    }
    let _ = save_atomic(path, &config);
    Ok(config)
}

fn fcitx_config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("fcitx5"))
}

fn import_fcitx_dir(config: &mut ImeConfig, dir: &Path) {
    if let Ok(profile) = fs::read_to_string(dir.join("profile")) {
        if let Some(line) = profile.lines().find(|line| line.starts_with("DefaultIM=")) {
            config.enabled = line.trim_end() != "DefaultIM=keyboard-us";
        }
    }
    if let Ok(text) = fs::read_to_string(dir.join("conf").join("unikey.conf")) {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("InputMethod", "VNI") => config.input_method = ImeInputMethod::Vni,
                ("InputMethod", "Telex") => config.input_method = ImeInputMethod::Telex,
                ("ModernStyle", value) => {
                    config.tone_style = if value.eq_ignore_ascii_case("true") {
                        ImeToneStyle::Modern
                    } else {
                        ImeToneStyle::Traditional
                    }
                }
                ("AutoNonVnRestore", value) => {
                    config.auto_restore_english = value.eq_ignore_ascii_case("true")
                }
                ("Macro", value) => config.shortcuts_enabled = value.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }
    if let Ok(text) = fs::read_to_string(dir.join("unikey").join("macro")) {
        let mut macros = Vec::new();
        for line in text.lines() {
            if line.contains("DO NOT DELETE THIS LINE") {
                continue;
            }
            let Some((from, to)) = line.split_once(':') else {
                continue;
            };
            let entry = ImeMacro {
                from: from.trim().to_string(),
                to: to.trim().to_string(),
            };
            if entry.from.is_empty() || entry.to.is_empty() {
                continue;
            }
            let mut probe = ImeConfig::default();
            probe.macro_table.push(entry.clone());
            if probe.validate().is_ok()
                && !macros
                    .iter()
                    .any(|existing: &ImeMacro| existing.from.eq_ignore_ascii_case(&entry.from))
            {
                macros.push(entry);
            }
        }
        config.macro_table = macros;
    }
}

pub fn save_atomic(path: &Path, config: &ImeConfig) -> Result<(), ImeConfigError> {
    let mut validated = config.clone();
    validated.normalize();
    validated.validate()?;
    let mut text = serde_json::to_string_pretty(&validated)?;
    text.push('\n');
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) if path.exists() => {
            fs::remove_file(path)?;
            fs::rename(&temp, path).map_err(|_| ImeConfigError::Io(error))
        }
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error.into())
        }
    }
}

/// Tell a running compositor to reload the JSON immediately. The compositor
/// also polls the file, so a missing socket is never an error.
pub fn notify_changed() {
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixDatagram;
        if let Ok(socket) = UnixDatagram::unbound() {
            let _ = socket.send_to(b"reload", socket_path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_shared_contract() {
        let config = ImeConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.input_method, ImeInputMethod::Telex);
        assert_eq!(config.tone_style, ImeToneStyle::Modern);
        assert!(config.auto_restore_english);
        assert_eq!(config.shortcut, ImeShortcut::CtrlSpace);
        assert!(config.shortcuts_enabled);
        assert!(config.macro_table.is_empty());
        config.validate().unwrap();
    }

    #[test]
    fn json_round_trip_uses_the_documented_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ime.json");
        let mut config = ImeConfig {
            enabled: true,
            input_method: ImeInputMethod::Vni,
            tone_style: ImeToneStyle::Traditional,
            auto_restore_english: false,
            shortcut: ImeShortcut::AltZ,
            shortcuts_enabled: true,
            macro_table: vec![ImeMacro { from: "vn".into(), to: "Việt Nam".into() }],
        };
        save_atomic(&path, &config).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"enabled\": true"));
        assert!(raw.contains("\"input_method\": \"VNI\""));
        assert!(raw.contains("\"tone_style\": \"Traditional\""));
        assert!(raw.contains("\"shortcut\": \"Alt+Z\""));
        assert!(raw.contains("\"auto_restore_english\": false"));
        assert!(raw.contains("\"shortcuts_enabled\": true"));
        assert!(raw.contains("\"macro_table\""));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, config);
        config.macro_table[0].from = "  vn  ".into();
        config.macro_table[0].to = " Việt Nam ".into();
        config.normalize();
        assert_eq!(config.macro_table[0].from, "vn");
        assert_eq!(config.macro_table[0].to, "Việt Nam");
    }

    #[test]
    fn missing_file_means_defaults_and_unknown_fields_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("missing.json")).unwrap(), ImeConfig::default());
        let path = dir.path().join("ime.json");
        fs::write(&path, r#"{"enabled":true,"future_field":42}"#).unwrap();
        let loaded = load(&path).unwrap();
        assert!(loaded.enabled);
        assert_eq!(loaded.input_method, ImeInputMethod::Telex);
    }

    #[test]
    fn invalid_macro_entries_are_rejected() {
        let mut config = ImeConfig::default();
        config.macro_table = vec![ImeMacro { from: "vn".into(), to: "Việt Nam".into() }];
        config.validate().unwrap();
        config.macro_table.push(ImeMacro { from: "VN".into(), to: "Khác".into() });
        assert!(config.validate().is_err());
        config.macro_table = vec![ImeMacro { from: "a:b".into(), to: "x".into() }];
        assert!(config.validate().is_err());
        config.macro_table = vec![ImeMacro { from: "a".into(), to: "x\ny".into() }];
        assert!(config.validate().is_err());
        config.macro_table = vec![ImeMacro { from: String::new(), to: "x".into() }];
        assert!(config.validate().is_err());
    }

    #[test]
    fn imports_legacy_fcitx_options_and_macros() {
        let dir = tempfile::tempdir().unwrap();
        let fcitx = dir.path().join("fcitx5");
        fs::create_dir_all(fcitx.join("conf")).unwrap();
        fs::create_dir_all(fcitx.join("unikey")).unwrap();
        fs::write(fcitx.join("profile"), "[Groups/0]\nDefaultIM=unikey\n").unwrap();
        fs::write(
            fcitx.join("conf").join("unikey.conf"),
            "InputMethod=VNI\nModernStyle=False\nAutoNonVnRestore=False\nMacro=False\n",
        )
        .unwrap();
        fs::write(
            fcitx.join("unikey").join("macro"),
            "DO NOT DELETE THIS LINE*** version=1 ***\nvn:Việt Nam\n",
        )
        .unwrap();
        let mut config = ImeConfig::default();
        import_fcitx_dir(&mut config, &fcitx);
        assert!(config.enabled);
        assert_eq!(config.input_method, ImeInputMethod::Vni);
        assert_eq!(config.tone_style, ImeToneStyle::Traditional);
        assert!(!config.auto_restore_english);
        assert!(!config.shortcuts_enabled);
        assert_eq!(config.macro_table, vec![ImeMacro { from: "vn".into(), to: "Việt Nam".into() }]);
    }

    #[test]
    fn paths_are_in_the_harmony_desktop_config_directory() {
        assert!(config_path().ends_with(Path::new("harmony-desktop").join("ime.json")));
        assert_eq!(socket_path().file_name().and_then(|name| name.to_str()), Some("harmony-desktop-ime.sock"));
    }
}
