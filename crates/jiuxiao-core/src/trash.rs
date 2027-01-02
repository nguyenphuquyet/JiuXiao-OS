//! The user's home trash, following the freedesktop.org Trash specification.
//!
//! The desktop, drag and drop and the File Manager all go through this module,
//! so whatever one of them deletes is listed and restorable by the others.

use std::{
    ffi::OsString,
    fs, io,
    io::Write,
    os::unix::{ffi::OsStrExt, ffi::OsStringExt, fs::PermissionsExt},
    path::{Path, PathBuf},
};

use crate::i18n::{tr, trf};

/// One home trash directory (`$XDG_DATA_HOME/Trash`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trash {
    root: PathBuf,
}

/// What a `.trashinfo` file records about a trashed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashInfo {
    /// Where the item was before it was deleted.
    pub original: PathBuf,
    /// Local time as `YYYY-MM-DDThh:mm:ss`; empty when not recorded.
    pub deleted: String,
}

impl Trash {
    pub fn home() -> Self {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            });
        Self::at(data.join("Trash"))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The directory holding the trashed items themselves.
    pub fn files(&self) -> PathBuf {
        self.root.join("files")
    }

    fn info_dir(&self) -> PathBuf {
        self.root.join("info")
    }

    /// Whether `path` is the trash or lies anywhere inside it.
    pub fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    /// Whether `path` is a trashed item (a direct child of `files`).
    pub fn is_item(&self, path: &Path) -> bool {
        path.parent() == Some(self.files().as_path())
    }

    fn info_path(&self, item: &Path) -> Option<PathBuf> {
        if !self.is_item(item) {
            return None;
        }
        let mut name = item.file_name()?.to_os_string();
        name.push(".trashinfo");
        Some(self.info_dir().join(name))
    }

    pub fn info(&self, item: &Path) -> Option<TrashInfo> {
        let text = fs::read_to_string(self.info_path(item)?).ok()?;
        let field = |key: &str| text.lines().find_map(|line| line.strip_prefix(key));
        let original = percent_decode(field("Path=")?);
        // The home trash records absolute paths; anything else is not ours.
        if !original.is_absolute() || original.file_name().is_none() || self.contains(&original) {
            return None;
        }
        Some(TrashInfo {
            original,
            deleted: field("DeletionDate=").unwrap_or_default().to_owned(),
        })
    }

    pub fn is_empty(&self) -> bool {
        !fs::read_dir(self.files()).is_ok_and(|mut entries| entries.next().is_some())
    }

    /// Move `paths` to the trash and return where each one went. Items already
    /// in the trash are left alone. `deleted` is the local time to record.
    pub fn put(&self, paths: &[PathBuf], deleted: &str) -> Result<Vec<PathBuf>, String> {
        let mut moved = Vec::new();
        for source in paths {
            let source = std::path::absolute(source).map_err(|error| error.to_string())?;
            if self.contains(&source) {
                continue;
            }
            let fail = |error: &dyn std::fmt::Display| {
                trf("无法移到回收站 {0}：{1}", &[&source.display(), error])
            };
            // Trashing a folder that holds the trash would move it into itself.
            if self.root.starts_with(&source) {
                return Err(fail(&io::Error::from(io::ErrorKind::InvalidInput)));
            }
            let metadata = fs::symlink_metadata(&source).map_err(|error| fail(&error))?;
            let Some(name) = source.file_name() else {
                continue;
            };
            for dir in [self.files(), self.info_dir()] {
                fs::create_dir_all(&dir).map_err(|error| trf("无法创建回收站：{0}", &[&error]))?;
            }
            let (target, info) = self
                .reserve(name, metadata.is_dir(), &source, deleted)
                .map_err(|error| trf("无法写入回收站信息：{0}", &[&error]))?;
            if let Err(error) = move_path(&source, &target) {
                let _ = fs::remove_file(info);
                return Err(fail(&error));
            }
            moved.push(target);
        }
        Ok(moved)
    }

    /// Claim a free name by creating its `.trashinfo` first, so a failed move
    /// never leaves an item without one.
    fn reserve(
        &self,
        name: &std::ffi::OsStr,
        is_dir: bool,
        source: &Path,
        deleted: &str,
    ) -> io::Result<(PathBuf, PathBuf)> {
        for index in 1..10_000 {
            let candidate = numbered(name, is_dir, index);
            let target = self.files().join(&candidate);
            if fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            let mut info_name = candidate;
            info_name.push(".trashinfo");
            let info = self.info_dir().join(info_name);
            match fs::OpenOptions::new().write(true).create_new(true).open(&info) {
                Ok(mut file) => {
                    write!(
                        file,
                        "[Trash Info]\nPath={}\nDeletionDate={deleted}\n",
                        percent_encode(source)
                    )?;
                    return Ok((target, info));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists))
    }

    /// Put items back where they came from, never overwriting anything: a
    /// taken name gets a number. Every item is attempted; returns how many
    /// came back, or the first failure.
    pub fn restore(&self, items: &[PathBuf]) -> Result<usize, String> {
        let mut restored = 0;
        let mut failure = None;
        for item in items {
            match self.restore_one(item) {
                Ok(()) => restored += 1,
                Err(error) => failure = failure.or(Some(error)),
            }
        }
        failure.map_or(Ok(restored), Err)
    }

    fn restore_one(&self, item: &Path) -> Result<(), String> {
        let info = self
            .info(item)
            .ok_or_else(|| trf("缺少回收站信息：{0}", &[&item.display()]))?;
        let (Some(parent), Some(name)) = (info.original.parent(), info.original.file_name()) else {
            return Err(tr("原始路径无效").into());
        };
        let fail = |error: io::Error| trf("无法还原：{0}", &[&error]);
        let metadata = fs::symlink_metadata(item).map_err(fail)?;
        fs::create_dir_all(parent).map_err(fail)?;
        let target = (1..10_000)
            .map(|index| parent.join(numbered(name, metadata.is_dir(), index)))
            .find(|target| fs::symlink_metadata(target).is_err())
            .ok_or_else(|| tr("原始路径无效").to_string())?;
        let info_path = self.info_path(item);
        move_path(item, &target).map_err(fail)?;
        if let Some(info_path) = info_path {
            let _ = fs::remove_file(info_path);
        }
        Ok(())
    }

    /// Permanently delete trashed items. Anything that is not a direct child of
    /// the trash is refused, so this can never delete a live file.
    pub fn delete(&self, items: &[PathBuf]) -> Result<(), String> {
        let mut failure = None;
        for item in items {
            let result = if self.is_item(item) && !is_symlink(&self.files()) {
                remove_all(item)
            } else {
                Err(io::Error::from(io::ErrorKind::InvalidInput))
            };
            match result {
                Ok(()) => self.forget(item),
                Err(error) => {
                    failure = failure.or(Some(trf("无法删除 {0}：{1}", &[&item.display(), &error])));
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    /// Remove the record of an item that has left the trash by other means.
    pub fn forget(&self, item: &Path) {
        if fs::symlink_metadata(item).is_err() {
            if let Some(info) = self.info_path(item) {
                let _ = fs::remove_file(info);
            }
        }
    }

    /// Delete everything in the trash. Links are removed, never followed, and
    /// one item that cannot be removed does not stop the others.
    pub fn empty(&self) -> Result<(), String> {
        // A symlinked trash directory would delete somewhere else.
        if [self.root.clone(), self.files(), self.info_dir()].iter().any(|d| is_symlink(d)) {
            return Err(trf("无法清空回收站：{0}", &[&self.root.display()]));
        }
        let items: Vec<PathBuf> = fs::read_dir(self.files())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        let result = self.delete(&items);
        // Records whose item is already gone.
        for entry in fs::read_dir(self.info_dir()).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if let Some(item) = name.as_bytes().strip_suffix(b".trashinfo") {
                let item = self.files().join(std::ffi::OsStr::from_bytes(item));
                if fs::symlink_metadata(item).is_err() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        result
    }
}

/// `name`, or `stem (index).ext` from the second attempt on.
fn numbered(name: &std::ffi::OsStr, is_dir: bool, index: u32) -> OsString {
    if index == 1 {
        return name.to_os_string();
    }
    let path = Path::new(name);
    let (stem, extension) = match (is_dir, path.file_stem(), path.extension()) {
        (false, Some(stem), Some(extension)) => (stem, Some(extension)),
        _ => (name, None),
    };
    let mut result = stem.to_os_string();
    result.push(format!(" ({index})"));
    if let Some(extension) = extension {
        result.push(".");
        result.push(extension);
    }
    result
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Rename, or copy and then remove when crossing file systems.
fn move_path(source: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(error) = copy_all(source, target) {
                let _ = remove_all(target);
                return Err(error);
            }
            remove_all(source)
        }
        Err(error) => Err(error),
    }
}

fn copy_all(source: &Path, target: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(source)?, target)
    } else if kind.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_all(&entry.path(), &target.join(entry.file_name()))?;
        }
        fs::set_permissions(target, metadata.permissions())
    } else if kind.is_file() {
        fs::copy(source, target).map(drop)
    } else {
        // Reading a pipe or a device would never finish.
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

fn remove_all(path: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return fs::remove_file(path);
    }
    fs::remove_dir_all(path).or_else(|_| {
        // Read-only folders (build caches and the like) refuse deletion.
        make_writable(path);
        fs::remove_dir_all(path)
    })
}

fn make_writable(directory: &Path) {
    let Ok(metadata) = fs::symlink_metadata(directory) else {
        return;
    };
    if !metadata.is_dir() {
        return;
    }
    let mut permissions = metadata.permissions();
    permissions.set_mode(permissions.mode() | 0o700);
    let _ = fs::set_permissions(directory, permissions);
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        make_writable(&entry.path());
    }
}

fn percent_encode(path: &Path) -> String {
    let mut encoded = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn percent_decode(text: &str) -> PathBuf {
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
    PathBuf::from(OsString::from_vec(decoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEN: &str = "2027-01-02T10:00:00";

    fn setup() -> (tempfile::TempDir, Trash) {
        let dir = tempfile::tempdir().unwrap();
        let trash = Trash::at(dir.path().join("data/Trash"));
        (dir, trash)
    }

    fn file(dir: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn put_records_the_origin_and_restore_brings_it_back() {
        let (dir, trash) = setup();
        let source = file(&dir, "thư mục/.ghi chú 100%.txt", "x");
        let moved = trash.put(std::slice::from_ref(&source), WHEN).unwrap();
        let info = trash.info(&moved[0]).unwrap();
        assert_eq!((info.original, info.deleted.as_str()), (source.clone(), WHEN));
        fs::remove_dir(source.parent().unwrap()).unwrap();
        assert_eq!(trash.restore(&moved).unwrap(), 1);
        assert!(source.is_file() && trash.is_empty());
        assert_eq!(fs::read_dir(trash.info_dir()).unwrap().count(), 0);
    }

    #[test]
    fn same_names_stay_apart_and_restore_never_overwrites() {
        let (dir, trash) = setup();
        let source = file(&dir, "a.txt", "one");
        let first = trash.put(std::slice::from_ref(&source), WHEN).unwrap();
        file(&dir, "a.txt", "two");
        let second = trash.put(std::slice::from_ref(&source), WHEN).unwrap();
        assert_ne!(first, second);
        file(&dir, "a.txt", "live");
        trash.restore(&[first, second].concat()).unwrap();
        assert_eq!(fs::read_to_string(&source).unwrap(), "live");
        assert_eq!(fs::read_to_string(dir.path().join("a (2).txt")).unwrap(), "one");
        assert_eq!(fs::read_to_string(dir.path().join("a (3).txt")).unwrap(), "two");
    }

    #[test]
    fn delete_and_empty_only_touch_the_trash_and_never_follow_links() {
        let (dir, trash) = setup();
        let outside = file(&dir, "outside/safe", "x");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(outside.parent().unwrap(), &link).unwrap();
        let locked = file(&dir, "cache/inner/object", "x");
        fs::set_permissions(locked.parent().unwrap(), fs::Permissions::from_mode(0o500)).unwrap();
        let moved = trash.put(&[link, dir.path().join("cache")], WHEN).unwrap();
        assert!(trash.delete(std::slice::from_ref(&outside)).is_err());
        trash.delete(&moved[..1]).unwrap();
        trash.empty().unwrap();
        assert!(trash.is_empty() && outside.is_file());
    }

    #[test]
    fn put_refuses_the_trash_and_its_parents_and_skips_trashed_items() {
        let (dir, trash) = setup();
        let source = file(&dir, "b", "x");
        let moved = trash.put(&[source], WHEN).unwrap();
        assert!(trash.put(&moved, WHEN).unwrap().is_empty());
        assert!(trash.put(&[dir.path().join("data")], WHEN).is_err());
        assert!(moved[0].is_file());
    }

    #[test]
    fn one_bad_item_does_not_stop_the_rest_of_a_restore() {
        let (dir, trash) = setup();
        let good = file(&dir, "good", "x");
        let moved = trash.put(std::slice::from_ref(&good), WHEN).unwrap();
        let orphan = trash.files().join("orphan");
        fs::write(&orphan, "x").unwrap();
        assert!(trash.restore(&[orphan.clone(), moved[0].clone()]).is_err());
        assert!(good.is_file() && orphan.is_file());
    }
}
