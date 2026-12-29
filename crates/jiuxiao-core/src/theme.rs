//! Bridge the desktop's persisted light/dark preference to external apps.
//!
//! GTK reads `settings.ini`, while GTK 4/libadwaita, Qt and portal-aware
//! applications commonly read `org.gnome.desktop.interface color-scheme`.
//! Writing both keeps toolkit-native apps in step with the JiuXiao shell.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// The user configuration root (`$XDG_CONFIG_HOME` or `$HOME/.config`).
pub fn user_config_root() -> PathBuf {
    if let Some(path) = env::var_os("XDG_CONFIG_HOME") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Some(home) = env::var_os("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".config");
        }
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile).join(".config");
        }
    }
    PathBuf::from(".config")
}

/// Write the dark preference into GTK 3 and GTK 4 key files. Existing keys
/// and unrelated sections are preserved.
pub fn apply_gtk_theme_preference(root: &Path, dark: bool) -> io::Result<()> {
    let value = if dark { "true" } else { "false" };
    for toolkit in ["gtk-3.0", "gtk-4.0"] {
        let path = root.join(toolkit).join("settings.ini");
        update_gtk_settings(&path, value)?;
    }
    Ok(())
}

/// Publish the desktop theme to toolkit configuration files and the GNOME
/// compatibility schema used by the XDG settings portal.
pub fn apply_desktop_theme(dark: bool) -> Result<(), String> {
    apply_gtk_theme_preference(&user_config_root(), dark)
        .map_err(|error| format!("could not write GTK theme settings: {error}"))?;
    apply_gnome_color_scheme(dark);
    Ok(())
}

fn update_gtk_settings(path: &Path, value: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let current = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    fs::write(
        path,
        set_settings_key(
            &current,
            "gtk-application-prefer-dark-theme",
            value,
        ),
    )
}

fn set_settings_key(contents: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = contents.lines().map(str::to_string).collect();
    let mut in_settings = false;
    let mut settings_found = false;
    let mut insert_at = None;
    let mut last_settings_line = None;

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_settings {
                insert_at = Some(last_settings_line.map_or(index, |line| line + 1));
            }
            in_settings = trimmed[1..trimmed.len() - 1]
                .trim()
                .eq_ignore_ascii_case("Settings");
            settings_found |= in_settings;
            continue;
        }
        if !in_settings {
            continue;
        }
        if !trimmed.is_empty() {
            last_settings_line = Some(index);
        }
        let Some((candidate, _)) = trimmed.split_once('=') else {
            continue;
        };
        if candidate.trim().eq_ignore_ascii_case(key) {
            lines[index] = format!("{key}={value}");
            return join_lines(lines);
        }
    }

    if settings_found {
        lines.insert(
            insert_at.unwrap_or(lines.len()),
            format!("{key}={value}"),
        );
    } else {
        if !lines.is_empty() && !lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[Settings]".into());
        lines.push(format!("{key}={value}"));
    }
    join_lines(lines)
}

fn join_lines(lines: Vec<String>) -> String {
    let mut output = lines.join("\n");
    if !output.is_empty() {
        output.push('\n');
    }
    output
}

fn apply_gnome_color_scheme(dark: bool) {
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};

        let value = if dark { "prefer-dark" } else { "prefer-light" };
        // gsettings is optional on minimal systems; toolkit key files above
        // still carry the preference when it is unavailable.
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                value,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dark;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_settings_are_updated_without_losing_other_keys() {
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("gtk-3.0").join("settings.ini");
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(
            &settings,
            "[Settings]\ngtk-theme-name=Adwaita\ngtk-application-prefer-dark-theme=false\n\n[Other]\nkeep=yes\n",
        )
        .unwrap();

        apply_gtk_theme_preference(temp.path(), true).unwrap();
        let contents = fs::read_to_string(&settings).unwrap();
        assert!(contents.contains("gtk-application-prefer-dark-theme=true"));
        assert!(contents.contains("gtk-theme-name=Adwaita"));
        assert!(contents.contains("keep=yes"));

        let gtk4 = fs::read_to_string(temp.path().join("gtk-4.0").join("settings.ini")).unwrap();
        assert!(gtk4.contains("[Settings]"));
        assert!(gtk4.contains("gtk-application-prefer-dark-theme=true"));
    }

    #[test]
    fn gtk_settings_can_switch_back_to_light() {
        let temp = tempfile::tempdir().unwrap();
        apply_gtk_theme_preference(temp.path(), true).unwrap();
        apply_gtk_theme_preference(temp.path(), false).unwrap();
        for toolkit in ["gtk-3.0", "gtk-4.0"] {
            let contents =
                fs::read_to_string(temp.path().join(toolkit).join("settings.ini")).unwrap();
            assert!(contents.contains("gtk-application-prefer-dark-theme=false"));
        }
    }

    #[test]
    fn settings_key_is_inserted_inside_the_settings_section() {
        let updated = set_settings_key(
            "[Settings]\ngtk-theme-name=Adwaita\n\n[Other]\nvalue=1\n",
            "gtk-application-prefer-dark-theme",
            "true",
        );
        assert!(updated.contains(
            "gtk-theme-name=Adwaita\ngtk-application-prefer-dark-theme=true\n\n[Other]"
        ));
        assert!(updated.ends_with("value=1\n"));
    }
}
