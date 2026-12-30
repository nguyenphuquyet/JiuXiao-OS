//! The local user account: display name, avatar and password.
use std::{env, fs, io::Write, path::{Path, PathBuf}, process::{Command, Stdio}};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Account {
    pub user: String,
    pub display_name: String,
    pub uid: String,
    pub home: String,
    pub shell: String,
    pub admin: bool,
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn name_file() -> PathBuf {
    crate::default_config_path().with_file_name("display-name")
}

pub fn avatar_path() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".face")
}

pub fn load() -> Account {
    let user = output("id", &["-un"]).unwrap_or_else(|| env::var("USER").unwrap_or_default());
    let line = output("getent", &["passwd", &user]).unwrap_or_default();
    let f: Vec<&str> = line.split(':').collect();
    let get = |i: usize| f.get(i).copied().unwrap_or_default().to_string();
    let gecos = get(4).split(',').next().unwrap_or_default().to_string();
    let display_name = fs::read_to_string(name_file())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| (!gecos.is_empty()).then_some(gecos))
        .unwrap_or_else(|| user.clone());
    let admin = output("id", &["-nG"])
        .is_some_and(|g| g.split_whitespace().any(|g| g == "wheel" || g == "sudo"));
    Account { display_name, uid: get(2), home: get(5), shell: get(6), admin, user }
}

/// Best effort: keeps other desktops and greeters in step when AccountsService runs.
fn accounts_service(uid: &str, method: &str, value: &str) {
    let object = format!("/org/freedesktop/Accounts/User{uid}");
    let _ = Command::new("busctl")
        .args(["--system", "--timeout=2", "call", "org.freedesktop.Accounts", &object,
               "org.freedesktop.Accounts.User", method, "s", value])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn set_display_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.contains([':', ',', '\n']) {
        return Err("invalid name".into());
    }
    let file = name_file();
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(file, name).map_err(|e| e.to_string())?;
    accounts_service(&load().uid, "SetRealName", name);
    Ok(())
}

/// Crop to a square, scale to 256 px and store as `~/.face` (PNG).
pub fn set_avatar(source: &Path) -> Result<(), String> {
    let image = image::ImageReader::open(source)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let target = avatar_path();
    image
        .resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3)
        .save_with_format(&target, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    accounts_service(&load().uid, "SetIconFile", &target.to_string_lossy());
    Ok(())
}

pub fn remove_avatar() -> Result<(), String> {
    match fs::remove_file(avatar_path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => {
            accounts_service(&load().uid, "SetIconFile", "");
            Ok(())
        }
    }
}

/// Pictures the user can pick as an avatar.
pub fn avatar_candidates() -> Vec<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    ["Pictures", "Ảnh", "Downloads"]
        .iter()
        .flat_map(|dir| fs::read_dir(home.join(dir)).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["png", "jpg", "jpeg"].contains(&e.to_ascii_lowercase().as_str())
            })
        })
        .take(8)
        .collect()
}

/// Drive the setuid `passwd` tool; it asks for current, new and repeated password.
pub fn change_password(old: &str, new: &str) -> Result<(), String> {
    if [old, new].iter().any(|s| s.contains(['\n', '\0'])) {
        return Err("invalid password".into());
    }
    let mut child = Command::new("passwd")
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        // An early exit closes the pipe; the exit status reports why.
        let _ = stdin.write_all(format!("{old}\n{new}\n{new}\n").as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("passwd failed").to_string())
}
