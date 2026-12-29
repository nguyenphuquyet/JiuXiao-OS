//! Find applications of this session that are running without a window.
//!
//! This reads `/proc`; it is not a StatusNotifierItem tray, so applications
//! provide no tray icon or menu of their own here.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
};

/// Programs that run many unrelated things, so their name identifies no app.
const GENERIC: &[&str] = &[
    "sh", "bash", "dash", "zsh", "env", "python", "python3", "java", "node", "gjs", "perl",
    "ruby", "electron", "flatpak", "snap", "wine", "xdg-open", "gtk-launch",
];

fn base_name(path: &str) -> &str {
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    path.rsplit('/').next().unwrap_or(path)
}

/// Names of the processes started with `socket` as their Wayland display, so
/// that programs of a host session around a nested compositor are left out.
pub fn session_processes(socket: &OsStr) -> HashSet<String> {
    let mut names = HashSet::new();
    let (Ok(own), Ok(processes)) = (fs::metadata("/proc/self"), fs::read_dir("/proc")) else {
        return names;
    };
    let wanted = [b"WAYLAND_DISPLAY=".as_slice(), socket.as_encoded_bytes()].concat();
    let own_pid = std::process::id().to_string();
    for process in processes.flatten() {
        let pid = process.file_name();
        let numeric = pid.to_str().is_some_and(|pid| pid != own_pid && pid.bytes().all(|b| b.is_ascii_digit()));
        let dir = process.path();
        if !numeric || !fs::metadata(&dir).is_ok_and(|meta| meta.uid() == own.uid()) {
            continue;
        }
        let in_session = fs::read(dir.join("environ"))
            .is_ok_and(|env| env.split(|b| *b == 0).any(|var| var == wanted.as_slice()));
        if in_session {
            add_names(&dir, &mut names);
        }
    }
    names
}

/// The executable and `argv[0]`, which differ for wrapper scripts and links.
fn add_names(dir: &Path, names: &mut HashSet<String>) {
    if let Ok(exe) = fs::read_link(dir.join("exe")) {
        names.insert(base_name(&exe.to_string_lossy()).to_string());
    }
    if let Ok(cmdline) = fs::read(dir.join("cmdline")) {
        if let Some(first) = cmdline.split(|b| *b == 0).next().filter(|arg| !arg.is_empty()) {
            names.insert(base_name(&String::from_utf8_lossy(first)).to_string());
        }
    }
}

/// Whether `program` (the first word of `Exec=`) is among the running names.
pub fn is_running(program: &str, processes: &HashSet<String>) -> bool {
    let name = base_name(program);
    !GENERIC.contains(&name) && processes.contains(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_program_name_and_skips_generic_launchers() {
        let processes: HashSet<String> = ["telegram-desktop", "bash"].map(String::from).into();
        assert!(is_running("/usr/bin/telegram-desktop", &processes));
        assert!(!is_running("firefox", &processes));
        assert!(!is_running("bash", &processes));
    }

    #[test]
    fn base_name_drops_the_directory_and_deleted_marker() {
        assert_eq!(base_name("/opt/app/bin/app (deleted)"), "app");
        assert_eq!(base_name("app"), "app");
    }
}
