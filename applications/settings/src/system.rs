//! Read-only host facts. Anything unreadable is reported as unavailable.
use jiuxiao_ui::components::settings::{BatteryInfo, NetworkInterface, SettingsAction, SystemInfo};
use std::{env, fs, path::Path, process::Command};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

/// PipeWire output volume via `wpctl`; `None` when it is not available.
pub fn volume() -> Option<(u32, bool)> {
    let out = Command::new("wpctl").args(["get-volume", SINK]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let level: f32 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(((level * 100.0).round() as u32, text.contains("MUTED")))
}

pub fn set_volume(action: SettingsAction) {
    if let SettingsAction::SetVolume(percent) = action {
        let _ = Command::new("wpctl").args(["set-volume", SINK, &format!("{percent}%")]).status();
        return;
    }
    let args = match action {
        SettingsAction::AdjustVolume(step) if step > 0 => ["set-volume", SINK, "5%+"],
        SettingsAction::AdjustVolume(_) => ["set-volume", SINK, "5%-"],
        SettingsAction::ToggleMute => ["set-mute", SINK, "toggle"],
        _ => return,
    };
    // A failure shows as an unchanged value on the next read.
    let mut command = Command::new("wpctl");
    command.args(args);
    if args[0] == "set-volume" {
        command.args(["--limit", "1.0"]);
    }
    let _ = command.status();
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn field(path: &str, key: &str, sep: char) -> Option<String> {
    read(path)?.lines().find_map(|line| {
        let (k, v) = line.split_once(sep)?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
    })
}

fn storage() -> Option<(u64, u64)> {
    // SAFETY: statvfs only writes into the zeroed struct we pass.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c"/".as_ptr(), &mut s) } != 0 {
        return None;
    }
    let unit = s.f_frsize as u64;
    Some((s.f_bavail as u64 * unit, s.f_blocks as u64 * unit))
}

/// Bytes used by applications, documents, pictures and media. Slow: walks
/// the install prefixes and the home directory without following links.
pub fn usage() -> [u64; 4] {
    use std::os::unix::fs::MetadataExt;
    let mut totals = [0u64; 4];
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut pending: Vec<(std::path::PathBuf, bool)> = ["/usr", "/opt", "/var/lib/flatpak"]
        .iter().map(|p| (p.into(), true)).collect();
    pending.extend(home.map(|h| (h, false)));
    while let Some((dir, system)) = pending.pop() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            // `DirEntry::metadata` does not traverse symlinks.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                pending.push((entry.path(), system));
            } else if meta.is_file() {
                let ext = entry.path().extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let kind = match ext.as_str() {
                    _ if system => 0,
                    "pdf" | "txt" | "md" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" => 1,
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" => 2,
                    "mp3" | "flac" | "wav" | "ogg" | "m4a" | "mp4" | "mkv" | "webm" | "mov" | "avi" => 3,
                    _ => continue,
                };
                totals[kind] += meta.blocks() * 512;
            }
        }
    }
    totals
}

/// The biggest folders and files directly under the home directory and the
/// system prefixes. Slow. Stays on one filesystem and never follows links.
pub fn large_items() -> Vec<(String, u64)> {
    use std::os::unix::fs::MetadataExt;
    fn size(path: &Path, device: u64) -> u64 {
        // `symlink_metadata` does not traverse links.
        let Ok(meta) = fs::symlink_metadata(path) else { return 0 };
        if meta.dev() != device {
            return 0;
        }
        let mut total = meta.blocks() * 512;
        if meta.is_dir() {
            for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                total += size(&entry.path(), device);
            }
        }
        total
    }
    let home = env::var("HOME").ok();
    let mut list = Vec::new();
    for root in home.iter().map(String::as_str).chain(["/usr", "/opt", "/var"]) {
        let Ok(root_meta) = fs::metadata(root) else { continue };
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            let bytes = size(&path, root_meta.dev());
            if bytes > 0 {
                let mut name = path.display().to_string();
                if let Some(rest) = home.as_deref().filter(|h| !h.is_empty()).and_then(|h| name.strip_prefix(h)) {
                    name = format!("~{rest}");
                }
                list.push((name, bytes));
            }
        }
    }
    list.sort_by(|a, b| b.1.cmp(&a.1));
    list.truncate(40);
    list
}

fn entries(dir: &str) -> Vec<(String, std::path::PathBuf)> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    list.sort();
    list
}

pub fn gather(resolution: Option<(i32, i32)>) -> SystemInfo {
    SystemInfo {
        device_name: read("/proc/sys/kernel/hostname").unwrap_or_default(),
        user_name: env::var("USER").unwrap_or_default(),
        os_name: field("/etc/os-release", "PRETTY_NAME", '='),
        kernel: read("/proc/sys/kernel/osrelease"),
        processor: field("/proc/cpuinfo", "model name", ':'),
        memory_bytes: field("/proc/meminfo", "MemTotal", ':')
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .map(|kib| kib * 1024),
        storage: storage(),
        resolution,
        volume: volume(),
        interfaces: entries("/sys/class/net")
            .into_iter()
            .filter(|(name, _)| name != "lo")
            .map(|(name, path)| NetworkInterface {
                wireless: path.join("wireless").exists(),
                up: read(path.join("operstate")).as_deref() == Some("up"),
                mac: read(path.join("address")),
                name,
            })
            .collect(),
        batteries: entries("/sys/class/power_supply")
            .into_iter()
            .filter(|(_, path)| read(path.join("type")).as_deref() == Some("Battery"))
            .map(|(name, path)| BatteryInfo {
                percent: read(path.join("capacity")).and_then(|v| v.parse().ok()),
                charging: read(path.join("status")).as_deref() == Some("Charging"),
                name,
            })
            .collect(),
    }
}
