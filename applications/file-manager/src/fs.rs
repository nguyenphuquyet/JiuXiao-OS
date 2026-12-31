//! Filesystem model for the native File Manager.
//!
//! This module contains no drawing code. It resolves XDG user directories,
//! lists real directories, searches them, and performs real file operations
//! (including the freedesktop.org trash layout).

use jiuxiao_core::i18n::{tr, trf};
use std::{
    collections::VecDeque,
    env, fs,
    io::{self, Read, Write},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, Local};

#[cfg(target_os = "linux")]
use std::{ffi::CString, os::unix::ffi::OsStrExt};

/// Largest name searched recursively. The search is breadth-first and never
/// descends into hidden directories, package caches, or build output.
const SEARCH_LIMIT: usize = 250;
const SEARCH_DEPTH: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Location {
    Home,
    Smart,
    Trash,
    /// The "电脑" storage overview: mounted disks with their capacities.
    Computer,
    /// Pictures and videos collected from the user's media directories.
    Gallery,
    Directory(PathBuf),
}

impl Location {
    pub fn is_directory(&self) -> bool {
        matches!(self, Self::Directory(_))
    }
}

/// One mounted storage volume shown in the File Manager's "电脑" view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    pub label: String,
    pub device: String,
    pub mount_point: PathBuf,
    pub filesystem: String,
    pub total: u64,
    pub available: u64,
}

impl Drive {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    /// Used percentage, rounded to the nearest whole percent.
    pub fn used_percent(&self) -> u8 {
        if self.total == 0 {
            return 0;
        }
        let percent = (u128::from(self.used()) * 100 + u128::from(self.total) / 2)
            / u128::from(self.total);
        percent.min(100) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub modified_label: String,
    pub kind: FileKind,
}

impl Entry {
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let link_meta = fs::symlink_metadata(path).ok()?;
        let is_symlink = link_meta.file_type().is_symlink();
        let meta = fs::metadata(path).unwrap_or(link_meta);
        let is_dir = meta.is_dir();
        let modified = meta.modified().ok();
        let kind = if is_dir {
            FileKind::Folder
        } else {
            file_kind_from_name(&name)
        };
        Some(Self {
            name,
            path: path.to_path_buf(),
            is_dir,
            is_symlink,
            size: if is_dir { 0 } else { meta.len() },
            modified,
            modified_label: modified
                .map(|time| {
                    let local: DateTime<Local> = time.into();
                    local.format("%Y-%m-%d %H:%M").to_string()
                })
                .unwrap_or_else(|| tr("未知").into()),
            kind,
        })
    }

    pub fn size_label(&self) -> String {
        if self.is_dir {
            "--".into()
        } else {
            human_size(self.size)
        }
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn file_kind_from_name(name: &str) -> FileKind {
    let extension = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "heic" | "avif" => {
            FileKind::Image
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" => FileKind::Video,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" => FileKind::Audio,
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "zst" => FileKind::Archive,
        "txt" | "md" | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt"
        | "ods" | "odp" | "rtf" | "csv" | "log" | "toml" | "json" | "xml" | "yaml" | "yml"
        | "rs" | "c" | "h" | "cpp" | "hpp" | "py" | "js" | "ts" | "tsx" | "jsx" | "sh"
        | "conf" | "ini" | "html" | "css" => FileKind::Document,
        _ => FileKind::Other,
    }
}

pub fn is_previewable_text(name: &str) -> bool {
    matches!(file_kind_from_name(name), FileKind::Document)
        && !matches!(
            Path::new(name)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp")
        )
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn data_home() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local/share"))
}

pub fn trash_dir() -> PathBuf {
    data_home().join("Trash")
}

pub fn recent_store() -> PathBuf {
    data_home().join("jiuxiao-os/recent-files.txt")
}

/// Resolve one XDG user directory from `user-dirs.dirs`, falling back to the
/// conventional `$HOME/<name>` location when the file or key is absent.
pub fn xdg_user_dir(key: &str, fallback: &str) -> PathBuf {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("user-dirs.dirs");
    if let Ok(text) = fs::read_to_string(config) {
        for line in text.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix(&format!("XDG_{key}_DIR=")) else {
                continue;
            };
            let value = rest.trim_matches('"');
            if let Some(relative) = value.strip_prefix("$HOME/") {
                return home_dir().join(relative);
            }
            if value == "$HOME" {
                return home_dir();
            }
            if Path::new(value).is_absolute() {
                return PathBuf::from(value);
            }
        }
    }
    home_dir().join(fallback)
}

/// The six quick-access locations in the File Manager reference.
pub fn quick_access() -> [(&'static str, &'static str, PathBuf); 6] {
    [
        (tr("桌面"), "desktop", xdg_user_dir("DESKTOP", "Desktop")),
        (tr("文档"), "documents", xdg_user_dir("DOCUMENTS", "Documents")),
        (tr("下载"), "downloads", xdg_user_dir("DOWNLOAD", "Downloads")),
        (tr("图片"), "pictures", xdg_user_dir("PICTURES", "Pictures")),
        (tr("音频"), "music", xdg_user_dir("MUSIC", "Music")),
        (tr("视频"), "videos", xdg_user_dir("VIDEOS", "Videos")),
    ]
}

fn pins_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("jiuxiao/file-manager-pins")
}

/// Sidebar Quick access folders. No file yet means the six defaults.
pub fn load_pins() -> Vec<PathBuf> {
    match std::fs::read_to_string(pins_file()) {
        Ok(text) => text.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect(),
        Err(_) => quick_access().into_iter().map(|item| item.2).collect(),
    }
}

pub fn save_pins(pins: &[PathBuf]) -> std::io::Result<()> {
    let file = pins_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text: String = pins.iter().map(|p| format!("{}\n", p.display())).collect();
    std::fs::write(file, text)
}

pub fn display_label(location: &Location, home: &Path) -> String {
    match location {
        Location::Home => tr("主页").into(),
        Location::Smart => tr("智慧文件夹").into(),
        Location::Trash => tr("回收站").into(),
        Location::Computer => tr("电脑").into(),
        Location::Gallery => tr("图库").into(),
        Location::Directory(path) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                if path == home {
                    path.display().to_string()
                } else {
                    path.display().to_string()
                }
            }),
    }
}

pub fn address_label(location: &Location, _home: &Path) -> String {
    match location {
        Location::Home => tr("主页").into(),
        Location::Smart => tr("智慧文件夹").into(),
        Location::Trash => tr("回收站").into(),
        Location::Computer => tr("电脑").into(),
        Location::Gallery => tr("图库").into(),
        Location::Directory(path) => path.display().to_string(),
    }
}

/// Return the filesystem directory represented by a location, if it has one.
pub fn location_directory(location: &Location) -> Option<PathBuf> {
    match location {
        Location::Home | Location::Smart => Some(home_dir()),
        Location::Trash => Some(trash_dir().join("files")),
        Location::Computer | Location::Gallery => None,
        Location::Directory(path) => Some(path.clone()),
    }
}

pub fn read_directory(directory: &Path) -> Result<Vec<Entry>, String> {
    let read = fs::read_dir(directory).map_err(|error| trf("无法读取此位置：{0}", &[&error]))?;
    let mut entries = Vec::new();
    for item in read.flatten() {
        if let Some(entry) = Entry::from_path(&item.path()) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCategory {
    All,
    Image,
    Video,
    Document,
    Audio,
    Archive,
    Other,
}

impl FileCategory {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Image,
        Self::Video,
        Self::Document,
        Self::Audio,
        Self::Archive,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部"),
            Self::Image => tr("图片"),
            Self::Video => tr("视频"),
            Self::Document => tr("文档"),
            Self::Audio => tr("音频"),
            Self::Archive => tr("压缩包"),
            Self::Other => tr("其他"),
        }
    }

    pub fn matches(self, kind: FileKind) -> bool {
        self == Self::All
            || matches!(
                (self, kind),
                (Self::Image, FileKind::Image)
                    | (Self::Video, FileKind::Video)
                    | (Self::Document, FileKind::Document)
                    | (Self::Audio, FileKind::Audio)
                    | (Self::Archive, FileKind::Archive)
                    | (Self::Other, FileKind::Other)
            )
    }
}

pub fn search_recursive(root: &Path, query: &str) -> Vec<Entry> {
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    let mut queue = VecDeque::from([(root.to_path_buf(), 0u8)]);
    while let Some((directory, depth)) = queue.pop_front() {
        let Ok(read) = fs::read_dir(&directory) else {
            continue;
        };
        for item in read.flatten() {
            let Some(entry) = Entry::from_path(&item.path()) else {
                continue;
            };
            if entry.name.starts_with('.') {
                continue;
            }
            if entry.name.to_lowercase().contains(&needle) {
                results.push(entry.clone());
                if results.len() >= SEARCH_LIMIT {
                    return results;
                }
            }
            if entry.is_dir
                && !entry.is_symlink
                && depth < SEARCH_DEPTH
                && !matches!(
                    entry.name.as_str(),
                    "node_modules" | "target" | "build" | "dist" | "__pycache__"
                )
                && entry.name != ".git"
            {
                queue.push_back((entry.path, depth + 1));
            }
        }
    }
    results
}

/// Collect the image and video files shown by the "图库" sidebar entry.
pub fn gallery_entries() -> Vec<Entry> {
    let roots = [
        xdg_user_dir("PICTURES", "Pictures"),
        xdg_user_dir("VIDEOS", "Videos"),
    ];
    collect_media(&roots)
}

fn collect_media(roots: &[PathBuf]) -> Vec<Entry> {
    let mut results = Vec::new();
    let mut visited_directories: Vec<PathBuf> = Vec::new();
    let mut queue = VecDeque::new();
    for root in roots {
        if root.is_dir() {
            queue.push_back((root.clone(), 0u8));
        }
    }
    while let Some((directory, depth)) = queue.pop_front() {
        if visited_directories.contains(&directory) {
            continue;
        }
        visited_directories.push(directory.clone());
        let Ok(read) = fs::read_dir(&directory) else {
            continue;
        };
        for item in read.flatten() {
            let Some(entry) = Entry::from_path(&item.path()) else {
                continue;
            };
            if entry.name.starts_with('.') {
                continue;
            }
            if entry.is_dir {
                if !entry.is_symlink
                    && depth < SEARCH_DEPTH
                    && !matches!(
                        entry.name.as_str(),
                        "node_modules" | "target" | "build" | "dist" | "__pycache__"
                    )
                {
                    queue.push_back((entry.path, depth + 1));
                }
                continue;
            }
            if matches!(entry.kind, FileKind::Image | FileKind::Video) {
                results.push(entry);
                if results.len() >= SEARCH_LIMIT {
                    return results;
                }
            }
        }
    }
    results
}

/// One line of `/proc/mounts`, reduced to the fields the storage view needs.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct MountEntry {
    source: String,
    mount_point: PathBuf,
    filesystem: String,
}

/// `/proc/mounts` escapes spaces and other separators as octal sequences.
#[cfg(target_os = "linux")]
fn unescape_mount_field(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && index + 3 < bytes.len()
            && (b'0'..=b'7').contains(&bytes[index + 1])
            && (b'0'..=b'7').contains(&bytes[index + 2])
            && (b'0'..=b'7').contains(&bytes[index + 3])
        {
            let value = (bytes[index + 1] - b'0') * 64
                + (bytes[index + 2] - b'0') * 8
                + (bytes[index + 3] - b'0');
            decoded.push(value);
            index += 4;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(target_os = "linux")]
fn parse_mount_entries(text: &str) -> Vec<MountEntry> {
    let mut mounts: Vec<MountEntry> = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(source), Some(target), Some(filesystem)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // Pseudo filesystems and loop/ram devices are not storage the user
        // can browse as a disk; only real mounted block devices belong here.
        if !source.starts_with("/dev/")
            || source.starts_with("/dev/loop")
            || source.starts_with("/dev/ram")
            || source.starts_with("/dev/zram")
            || source.starts_with("/dev/fd")
        {
            continue;
        }
        let mount_point = PathBuf::from(unescape_mount_field(target));
        if mounts
            .iter()
            .any(|mount| mount.source == source || mount.mount_point == mount_point)
        {
            continue;
        }
        mounts.push(MountEntry {
            source: unescape_mount_field(source),
            mount_point,
            filesystem: filesystem.to_string(),
        });
    }
    mounts
}

#[cfg(target_os = "linux")]
fn drive_label(mount_point: &Path, filesystem: &str) -> String {
    match mount_point.to_str() {
        Some("/") => tr("根目录").into(),
        Some("/boot") => tr("启动分区").into(),
        Some("/boot/efi") | Some("/efi") => tr("EFI 系统分区").into(),
        Some("/home") => tr("主目录").into(),
        _ if filesystem == "vfat" => tr("EFI 系统分区").into(),
        _ => mount_point
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("存储设备").into()),
    }
}

#[cfg(target_os = "linux")]
fn volume_capacity(mount_point: &Path) -> Option<(u64, u64)> {
    let path = CString::new(mount_point.as_os_str().as_bytes()).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let block = if stats.f_frsize > 0 {
        stats.f_frsize as u64
    } else {
        stats.f_bsize as u64
    };
    let total = (stats.f_blocks as u64).saturating_mul(block);
    let available = (stats.f_bavail as u64).saturating_mul(block);
    (total > 0).then_some((total, available))
}

/// Mounted block devices with their current capacity.
#[cfg(target_os = "linux")]
pub fn drives() -> Vec<Drive> {
    let Ok(text) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut drives: Vec<Drive> = parse_mount_entries(&text)
        .into_iter()
        .filter_map(|mount| {
            let (total, available) = volume_capacity(&mount.mount_point)?;
            Some(Drive {
                label: drive_label(&mount.mount_point, &mount.filesystem),
                device: mount.source,
                mount_point: mount.mount_point,
                filesystem: mount.filesystem,
                total,
                available,
            })
        })
        .collect();
    drives.sort_by(|left, right| {
        let root = Path::new("/");
        (
            left.mount_point != root,
            left.mount_point.display().to_string(),
        )
            .cmp(&(
                right.mount_point != root,
                right.mount_point.display().to_string(),
            ))
    });
    drives
}

#[cfg(not(target_os = "linux"))]
pub fn drives() -> Vec<Drive> {
    Vec::new()
}

pub fn load_recent() -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(recent_store()) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .take(40)
        .collect()
}

pub fn save_recent(paths: &[PathBuf]) {
    let store = recent_store();
    if let Some(parent) = store.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let text = paths
        .iter()
        .map(|path| path.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = fs::write(store, text);
}

pub fn record_recent(recent: &mut Vec<PathBuf>, path: &Path) {
    recent.retain(|item| item != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(40);
    save_recent(recent);
}

fn unique_child(directory: &Path, name: &str, is_dir: bool) -> PathBuf {
    let candidate = directory.join(name);
    if fs::symlink_metadata(&candidate).is_err() {
        return candidate;
    }
    let base = Path::new(name);
    let (stem, extension) = if is_dir {
        (name.to_string(), None)
    } else {
        (
            base.file_stem()
                .map(|part| part.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.to_string()),
            base.extension()
                .map(|part| part.to_string_lossy().into_owned()),
        )
    };
    for index in 2..10_000 {
        let suffix = format!(" ({index})");
        let candidate = match &extension {
            Some(extension) => directory.join(format!("{stem}{suffix}.{extension}")),
            None => directory.join(format!("{stem}{suffix}")),
        };
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    directory.join(format!("{name} ({})", std::process::id()))
}

pub fn create_folder(directory: &Path) -> Result<PathBuf, String> {
    let path = unique_child(directory, tr("新建文件夹"), true);
    fs::create_dir(&path).map_err(|error| trf("无法创建文件夹：{0}", &[&error]))?;
    Ok(path)
}

pub fn create_text_file(directory: &Path) -> Result<PathBuf, String> {
    let path = unique_child(directory, tr("新建文本文档.txt"), false);
    fs::write(&path, b"").map_err(|error| trf("无法创建文件：{0}", &[&error]))?;
    Ok(path)
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err(tr("名称不能为空").into());
    }
    if name == "." || name == ".." {
        return Err(tr("名称无效").into());
    }
    if name.contains('/') || name.contains('\0') {
        return Err(tr("名称不能包含 / 或空字符").into());
    }
    Ok(())
}

pub fn rename_entry(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    validate_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| tr("无法重命名此项目").to_string())?;
    let destination = parent.join(new_name);
    if destination == path {
        return Ok(destination);
    }
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(tr("已存在同名项目").into());
    }
    fs::rename(path, &destination).map_err(|error| trf("无法重命名：{0}", &[&error]))?;
    Ok(destination)
}

pub fn copy_recursive(source: &Path, destination: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::create_dir_all(destination)?;
        for item in fs::read_dir(source)? {
            let item = item?;
            copy_recursive(&item.path(), &destination.join(item.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        if metadata.file_type().is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(source)?, destination)?;
        } else {
            fs::copy(source, destination)?;
        }
        Ok(())
    }
}

fn remove_path(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

pub fn permanently_delete(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        remove_path(path).map_err(|error| trf("无法删除 {0}：{1}", &[&path.display(), &error]))?;
        drop_trash_info(path);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    Replace,
    Skip,
    KeepBoth,
}

/// Shared between the UI and the transfer thread.
#[derive(Default)]
pub struct Job {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub cancel: AtomicBool,
}

/// Size of a tree without following symlinks. `budget` bounds the walk.
pub fn tree_size(path: &Path, budget: &mut u32) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let mut sum = 0;
    for item in fs::read_dir(path).into_iter().flatten().flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        sum += tree_size(&item.path(), budget);
    }
    sum
}

fn copy_job(source: &Path, destination: &Path, job: &Job) -> io::Result<()> {
    if job.cancel.load(Ordering::Relaxed) {
        return Err(io::Error::other(tr("已取消")));
    }
    let meta = fs::symlink_metadata(source)?;
    if meta.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(source)?, destination)
    } else if meta.is_dir() {
        fs::create_dir(destination)?;
        for item in fs::read_dir(source)? {
            let item = item?;
            copy_job(&item.path(), &destination.join(item.file_name()), job)?;
        }
        fs::set_permissions(destination, meta.permissions())
    } else if meta.is_file() {
        let mut input = fs::File::open(source)?;
        let mut output = fs::OpenOptions::new().write(true).create_new(true).open(destination)?;
        let mut buffer = vec![0; 1 << 20];
        loop {
            if job.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::other(tr("已取消")));
            }
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read])?;
            job.done.fetch_add(read as u64, Ordering::Relaxed);
        }
        output.set_permissions(meta.permissions())
    } else {
        Err(io::Error::other(tr("不支持的特殊文件")))
    }
}

/// How many sources would collide with an existing name in `destination`.
pub fn conflicts(sources: &[PathBuf], destination: &Path) -> usize {
    sources
        .iter()
        .filter(|source| {
            source.file_name().is_some_and(|name| {
                let target = destination.join(name);
                target != **source && fs::symlink_metadata(target).is_ok()
            })
        })
        .count()
}

pub fn paste(
    sources: &[PathBuf],
    destination: &Path,
    cut: bool,
    conflict: Conflict,
    job: &Job,
) -> Result<Vec<PathBuf>, String> {
    if !destination.is_dir() {
        return Err(tr("无法粘贴到此位置").into());
    }
    // Refuse to copy a folder into itself: it recurses forever, and a cut would then delete the source.
    let real_destination = destination.canonicalize().map_err(|error| error.to_string())?;
    for source in sources {
        let is_real_dir = fs::symlink_metadata(source).is_ok_and(|meta| meta.is_dir());
        if is_real_dir && source.canonicalize().is_ok_and(|real| real_destination.starts_with(real)) {
            return Err(tr("不能将文件夹粘贴到它自身内部").into());
        }
    }
    for source in sources {
        job.total.fetch_add(tree_size(source, &mut u32::MAX.clone()), Ordering::Relaxed);
    }
    let mut created = Vec::new();
    for source in sources {
        let (Some(name), Ok(meta)) = (source.file_name(), fs::symlink_metadata(source)) else {
            continue;
        };
        let direct = destination.join(name);
        if direct == *source && cut {
            continue;
        }
        let exists = direct != *source && fs::symlink_metadata(&direct).is_ok();
        if exists && conflict == Conflict::Skip {
            continue;
        }
        // Replace moves the old item to the trash, so it can be restored. Never
        // when the old item contains the source.
        if exists && conflict == Conflict::Replace && !source.starts_with(&direct) {
            move_to_trash(std::slice::from_ref(&direct))?;
        }
        let target = unique_child(destination, &name.to_string_lossy(), meta.is_dir());
        if !(cut && fs::rename(source, &target).is_ok()) {
            if let Err(error) = copy_job(source, &target, job) {
                // `target` did not exist before, so the partial copy is safe to remove.
                let _ = remove_path(&target);
                return Err(trf("无法传输 {0}：{1}", &[&source.display(), &error]));
            }
            if cut {
                remove_path(source).map_err(|error| trf("无法移除源 {0}：{1}", &[&source.display(), &error]))?;
            }
        }
        if cut {
            drop_trash_info(source);
        }
        created.push(target);
    }
    Ok(created)
}

fn percent_encode_path(path: &Path) -> String {
    let bytes = path.as_os_str().as_encoded_bytes();
    let mut encoded = String::new();
    for byte in bytes {
        let safe = byte.is_ascii_alphanumeric()
            || matches!(*byte, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `file://` URI for an absolute path, as used by `text/uri-list`.
pub fn file_uri(path: &Path) -> String {
    format!("file://{}", percent_encode_path(path))
}

/// Local files named by `text/uri-list` or `x-special/gnome-copied-files`
/// data. The flag is true for a GNOME-style "cut". Missing files are skipped.
pub fn parse_uri_list(text: &str) -> (Vec<PathBuf>, bool) {
    let cut = text.lines().next().is_some_and(|line| line.trim() == "cut");
    let paths = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("file://"))
        // Skip an optional host name such as `localhost`.
        .filter_map(|rest| rest.find('/').map(|start| percent_decode_path(&rest[start..])))
        .filter(|path| path.symlink_metadata().is_ok())
        .collect();
    (paths, cut)
}

/// Move paths to the freedesktop.org trash. `.trashinfo` is written before the
/// move so a failed move never leaves an unreferenced trashed file.
pub fn move_to_trash(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let root = trash_dir();
    let files = root.join("files");
    let info = root.join("info");
    fs::create_dir_all(&files).map_err(|error| trf("无法创建回收站：{0}", &[&error]))?;
    fs::create_dir_all(&info).map_err(|error| trf("无法创建回收站：{0}", &[&error]))?;
    let mut moved = Vec::new();
    for source in paths {
        let Some(name) = source.file_name() else {
            continue;
        };
        let name = name.to_string_lossy();
        let metadata = fs::symlink_metadata(source).map_err(|error| error.to_string())?;
        let is_dir = metadata.is_dir() && !metadata.file_type().is_symlink();
        let target = unique_child(&files, &name, is_dir);
        let target_name = target
            .file_name()
            .map(|part| part.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.into_owned());
        let info_path = info.join(format!("{target_name}.trashinfo"));
        let absolute = if source.is_absolute() {
            source.clone()
        } else {
            env::current_dir()
                .map_err(|error| error.to_string())?
                .join(source)
        };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encode_path(&absolute),
            Local::now().format("%Y-%m-%dT%H:%M:%S")
        );
        fs::write(&info_path, text).map_err(|error| trf("无法写入回收站信息：{0}", &[&error]))?;
        if fs::rename(source, &target).is_err() {
            if let Err(error) = copy_recursive(source, &target) {
                let _ = fs::remove_file(&info_path);
                return Err(trf("无法移到回收站 {0}：{1}", &[&source.display(), &error]));
            }
            if let Err(error) = remove_path(source) {
                let _ = remove_path(&target);
                let _ = fs::remove_file(&info_path);
                return Err(trf("无法移除源 {0}：{1}", &[&source.display(), &error]));
            }
        }
        moved.push(target);
    }
    Ok(moved)
}

fn trash_info_path(path: &Path) -> Option<PathBuf> {
    let root = trash_dir();
    if path.parent()? != root.join("files") {
        return None;
    }
    let mut name = path.file_name()?.to_os_string();
    name.push(".trashinfo");
    Some(root.join("info").join(name))
}

fn drop_trash_info(path: &Path) {
    if let Some(info) = trash_info_path(path) {
        let _ = fs::remove_file(info);
    }
}

fn percent_decode_path(text: &str) -> PathBuf {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match hex {
            Some(value) if bytes[index] == b'%' => {
                decoded.push(value);
                index += 3;
            }
            _ => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }
    PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(decoded))
}

/// Put trashed items back where they came from, never overwriting anything.
pub fn restore_from_trash(paths: &[PathBuf]) -> Result<usize, String> {
    let mut restored = 0;
    for path in paths {
        let original = trash_info_path(path)
            .and_then(|info| fs::read_to_string(info).ok())
            .and_then(|text| text.lines().find_map(|line| line.strip_prefix("Path=").map(percent_decode_path)))
            .ok_or_else(|| trf("缺少回收站信息：{0}", &[&path.display()]))?;
        let (Some(parent), Some(name)) = (original.parent(), original.file_name()) else {
            return Err(tr("原始路径无效").into());
        };
        fs::create_dir_all(parent).map_err(|error| trf("无法还原：{0}", &[&error]))?;
        let is_dir = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
        let target = unique_child(parent, &name.to_string_lossy(), is_dir);
        if fs::rename(path, &target).is_err() {
            copy_recursive(path, &target).and_then(|()| remove_path(path)).map_err(|error| trf("无法还原：{0}", &[&error]))?;
        }
        drop_trash_info(path);
        restored += 1;
    }
    Ok(restored)
}

pub fn empty_trash() -> Result<(), String> {
    let root = trash_dir();
    for child in ["files", "info"] {
        let directory = root.join(child);
        let Ok(read) = fs::read_dir(&directory) else {
            continue;
        };
        for item in read.flatten() {
            remove_path(&item.path())
                .map_err(|error| trf("无法清空回收站：{0}", &[&error]))?;
        }
    }
    Ok(())
}

pub fn open_path_target(path: &Path) -> Result<(), String> {
    // The viewer picks the application, or says that none can open the file.
    let viewer = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("jiuxiao-viewer")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "jiuxiao-viewer".into());
    std::process::Command::new(viewer)
        .arg("--open")
        .arg(path)
        .spawn()
        // Reap the child so it does not linger as a zombie.
        .map(|mut child| {
            std::thread::spawn(move || child.wait());
        })
        .map_err(|error| trf("无法打开：{0}", &[&error]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_sizes_are_stable() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1024 * 1024 + 512 * 1024), "1.5 MB");
    }

    #[test]
    fn names_reject_traversal_and_separators() {
        assert!(validate_name("").is_err());
        assert!(validate_name(".").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("regular name.txt").is_ok());
    }

    #[test]
    fn copy_and_rename_use_real_files() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, b"hello").unwrap();
        let destination = temp.path().join("copy.txt");
        copy_recursive(&file, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"hello");
        rename_entry(&destination, "renamed.txt").unwrap();
        assert!(temp.path().join("renamed.txt").is_file());
    }

    #[test]
    fn unique_child_preserves_extensions() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("note.txt"), b"one").unwrap();
        assert_eq!(unique_child(temp.path(), "note.txt", false), temp.path().join("note (2).txt"));
    }

    #[test]
    fn drive_usage_is_calculated_safely() {
        let drive = Drive {
            label: "根目录".into(),
            device: "/dev/sda2".into(),
            mount_point: PathBuf::from("/"),
            filesystem: "ext4".into(),
            total: 1000,
            available: 250,
        };
        assert_eq!(drive.used(), 750);
        assert_eq!(drive.used_percent(), 75);

        let empty = Drive {
            total: 0,
            available: 0,
            ..drive
        };
        assert_eq!(empty.used(), 0);
        assert_eq!(empty.used_percent(), 0);
    }

    #[test]
    fn gallery_scan_lists_only_visible_media() {
        let temp = tempfile::tempdir().unwrap();
        let pictures = temp.path().join("Pictures");
        let trip = pictures.join("Trip");
        fs::create_dir_all(&trip).unwrap();
        fs::write(pictures.join("cover.png"), b"image").unwrap();
        fs::write(pictures.join("notes.txt"), b"text").unwrap();
        fs::write(pictures.join(".hidden.jpg"), b"hidden").unwrap();
        fs::write(trip.join("clip.mp4"), b"video").unwrap();

        let mut names: Vec<String> = collect_media(&[pictures])
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        names.sort();
        assert_eq!(names, ["clip.mp4", "cover.png"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mount_parser_keeps_real_mounted_block_devices() {
        let mounts = parse_mount_entries(
            "/dev/sda2 / ext4 rw 0 0\n\
             proc /proc proc rw 0 0\n\
             tmpfs /run tmpfs rw 0 0\n\
             /dev/loop0 /var/lib/snapd/snap/demo squashfs ro 0 0\n\
             /dev/sda1 /boot\\040efi vfat rw 0 0\n\
             /dev/sda2 /bind ext4 rw 0 0\n",
        );
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].source, "/dev/sda2");
        assert_eq!(mounts[0].mount_point, PathBuf::from("/"));
        assert_eq!(mounts[1].mount_point, PathBuf::from("/boot efi"));
        assert_eq!(unescape_mount_field(r"name\040with\134slash"), "name with\\slash");
        assert_eq!(drive_label(Path::new("/"), "ext4"), "根目录");
        assert_eq!(drive_label(Path::new("/boot/efi"), "vfat"), "EFI 系统分区");
        assert_eq!(drive_label(Path::new("/mnt/data"), "ext4"), "data");
    }

    #[test]
    fn paste_refuses_folder_into_itself() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("a");
        fs::create_dir_all(folder.join("b")).unwrap();
        assert!(paste(&[folder.clone()], &folder.join("b"), true, Conflict::KeepBoth, &Job::default()).is_err());
        assert!(folder.join("b").is_dir());
    }

    #[test]
    fn trash_then_restore_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        env::set_var("XDG_DATA_HOME", temp.path().join("data"));
        let file = temp.path().join("ghi chú.txt");
        fs::write(&file, b"x").unwrap();
        let moved = move_to_trash(&[file.clone()]).unwrap();
        assert_eq!(restore_from_trash(&moved).unwrap(), 1);
        assert!(file.is_file() && !moved[0].exists());
    }

    #[test]
    fn uri_lists_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a b.txt");
        fs::write(&file, b"x").unwrap();
        let text = format!("cut\n{}\r\nhttps://example.com/x\n", file_uri(&file));
        assert_eq!(parse_uri_list(&text), (vec![file], true));
    }

    #[test]
    fn file_uris_escape_spaces_and_non_ascii() {
        assert_eq!(file_uri(Path::new("/tmp/a b#ú.txt")), "file:///tmp/a%20b%23%C3%BA.txt");
    }

    #[test]
    fn skip_keeps_the_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let (a, b) = (temp.path().join("a"), temp.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("f"), b"new").unwrap();
        fs::write(b.join("f"), b"old").unwrap();
        let sources = [a.join("f")];
        assert_eq!(conflicts(&sources, &b), 1);
        assert!(paste(&sources, &b, false, Conflict::Skip, &Job::default()).unwrap().is_empty());
        assert_eq!(fs::read(b.join("f")).unwrap(), b"old");
        let made = paste(&sources, &b, false, Conflict::KeepBoth, &Job::default()).unwrap();
        assert_eq!(fs::read(&made[0]).unwrap(), b"new");
    }
}
