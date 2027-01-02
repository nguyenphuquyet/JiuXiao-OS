//! Platform-independent building blocks shared by the compositor and shell.
//!
//! Nothing in this crate opens a Wayland display, talks to D-Bus, or renders
//! pixels. That keeps configuration, application discovery, and motion
//! semantics testable on any development host.

pub mod account;
pub mod apps;
pub mod config;
pub mod i18n;
pub mod ime;
pub mod launcher_layout;
pub mod material;
pub mod motion;
pub mod open_with;
pub mod theme;
#[cfg(unix)]
pub mod trash;
pub mod vietnamese;

use std::path::PathBuf;

/// Directory containing JiuXiao OS's per-user configuration.
pub fn config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        if !path.is_empty() {
            return PathBuf::from(path).join("jiuxiao-os");
        }
    }

    #[cfg(windows)]
    if let Some(path) = std::env::var_os("APPDATA") {
        if !path.is_empty() {
            return PathBuf::from(path).join("JiuXiaoOS");
        }
    }

    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("jiuxiao-os");
    }

    if let Some(profile) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(profile)
            .join(".config")
            .join("jiuxiao-os");
    }

    PathBuf::from(".config").join("jiuxiao-os")
}

/// Default configuration file path (`$XDG_CONFIG_HOME/jiuxiao-os/config.toml`).
pub fn default_config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// XDG data directories in search order, including the per-user directory.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Some(path) = std::env::var_os("XDG_DATA_HOME") {
        if !path.is_empty() {
            dirs.push(PathBuf::from(path));
        }
    } else if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local").join("share"));
    }

    if let Some(paths) = std::env::var_os("XDG_DATA_DIRS") {
        for path in std::env::split_paths(&paths) {
            if !path.as_os_str().is_empty() && !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    } else {
        for path in ["/usr/local/share", "/usr/share"] {
            let path = PathBuf::from(path);
            if !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    }

    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dirs_are_deduplicated() {
        let dirs = data_dirs();
        let mut unique = dirs.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(dirs.len(), unique.len());
    }

    #[test]
    fn config_path_ends_with_expected_file() {
        let path = default_config_path();
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("config.toml"));
        let rendered = path.to_string_lossy().to_ascii_lowercase();
        assert!(rendered.contains("jiuxiao-os") || rendered.contains("jiuxiaoos"));
    }
}
