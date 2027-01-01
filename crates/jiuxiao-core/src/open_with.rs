//! Which installed applications can open a file, shared by every "Open with" menu.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::i18n::tr;

#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    /// A `.desktop` file, or the program name of a bundled JiuXiao app.
    pub target: PathBuf,
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn mime(path: &Path) -> String {
    let e = extension(path);
    match e.as_str() {
        "jpg" | "jpeg" => "image/jpeg".into(),
        "svg" => "image/svg+xml".into(),
        "png" | "gif" | "webp" | "bmp" => format!("image/{e}"),
        "mp3" => "audio/mpeg".into(),
        "wav" => "audio/x-wav".into(),
        "m4a" | "aac" => "audio/mp4".into(),
        "flac" | "ogg" => format!("audio/{e}"),
        "mp4" | "webm" => format!("video/{e}"),
        "mkv" => "video/x-matroska".into(),
        "pdf" => "application/pdf".into(),
        // Ask the system, so unknown files are not mistaken for text.
        _ => Command::new("gio")
            .args(["info", "-a", "standard::content-type"])
            .arg(path)
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("standard::content-type: ").map(String::from))
            })
            .unwrap_or_else(|| "application/octet-stream".into()),
    }
}

/// The bundled JiuXiao app for a media file, as (program, name key).
fn bundled(path: &Path) -> Option<(&'static str, &'static str)> {
    match extension(path).as_str() {
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" => Some(("jiuxiao-music", "音乐")),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "mp4" | "mkv" | "webm" | "mov" | "avi" => {
            Some(("jiuxiao-gallery", "图库"))
        }
        _ => None,
    }
}

/// Installed applications that declare the file's type, by name.
pub fn apps_for(path: &Path) -> Vec<App> {
    let mime = mime(path);
    let mut found: Vec<App> = Vec::new();
    // Per-user entries come first, so they win over system ones.
    for dir in crate::data_dirs() {
        for entry in fs::read_dir(dir.join("applications")).into_iter().flatten().flatten() {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            let main = text.split("\n[Desktop Action").next().unwrap_or("");
            let field = |key: &str| main.lines().find_map(|l| l.strip_prefix(key));
            let takes_files = field("Exec=").is_some_and(|e| ["%f", "%F", "%u", "%U"].iter().any(|c| e.contains(c)));
            let Some(name) = field("Name=") else { continue };
            if !takes_files || field("NoDisplay=") == Some("true") || found.iter().any(|a| a.name == name) {
                continue;
            }
            let supported = field("MimeType=").is_some_and(|m| {
                m.split(';').any(|m| m == mime || (m == "text/plain" && mime.starts_with("text/")))
            });
            if supported {
                found.push(App { name: name.to_string(), target: entry.path() });
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    // Our own media apps may not be installed system-wide.
    if let Some((program, key)) = bundled(path) {
        let name = tr(key);
        if !found.iter().any(|a| a.name == name) {
            found.insert(0, App { name: name.to_string(), target: program.into() });
        }
    }
    found
}

/// Desktop file id of the system default for this file's type, if any.
pub fn default_id(path: &Path) -> Option<String> {
    let output = Command::new("xdg-mime").args(["query", "default"]).arg(mime(path)).output().ok()?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!id.is_empty()).then_some(id)
}

/// Every installed application that accepts files, whatever types it declares.
pub fn all_apps() -> Vec<App> {
    let mut found: Vec<App> = Vec::new();
    for dir in crate::data_dirs() {
        for entry in fs::read_dir(dir.join("applications")).into_iter().flatten().flatten() {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            let main = text.split("\n[Desktop Action").next().unwrap_or("");
            let field = |key: &str| main.lines().find_map(|l| l.strip_prefix(key));
            let takes_files = field("Exec=").is_some_and(|e| ["%f", "%F", "%u", "%U"].iter().any(|c| e.contains(c)));
            let Some(name) = field("Name=") else { continue };
            if takes_files && field("NoDisplay=") != Some("true") && !found.iter().any(|a| a.name == name) {
                found.push(App { name: name.to_string(), target: entry.path() });
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The command that opens `file` with `app`; the caller spawns it.
pub fn command(app: &App, file: &Path) -> Command {
    if app.target.extension().is_none() {
        let sibling = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(&app.target)));
        let program = sibling.filter(|p| p.is_file()).unwrap_or_else(|| app.target.clone());
        let mut command = Command::new(program);
        command.arg(file);
        command
    } else {
        let mut command = Command::new("gio");
        command.arg("launch").arg(&app.target).arg(file);
        command
    }
}

/// Make `app` the default for files of this type. Bundled programs have no
/// desktop file to register.
pub fn set_default(app: &App, file: &Path) {
    if app.target.extension().is_some() {
        if let Some(id) = app.target.file_name() {
            let _ = Command::new("gio").arg("mime").arg(mime(file)).arg(id).status();
        }
    }
}
