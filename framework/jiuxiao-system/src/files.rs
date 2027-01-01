//! Recent files, the trash and disk usage, following the freedesktop layouts.

use std::{
    ffi::{CString, OsString},
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
}

fn percent_decode(text: &str) -> PathBuf {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()
}

/// Local files in `recently-used.xbel`, newest first.
pub fn parse_recent(xbel: &str) -> Vec<PathBuf> {
    let mut found: Vec<(&str, PathBuf)> = xbel.split("<bookmark ").skip(1)
        .filter_map(|chunk| {
            let tag = format!(" {}", chunk.split('>').next()?);
            let start = chunk.find("href=\"")?;
            let href = chunk[start + 6..].split('"').next()?;
            let href = href.replace("&apos;", "'").replace("&quot;", "\"").replace("&lt;", "<")
                .replace("&gt;", ">").replace("&amp;", "&");
            let when = attribute(&tag, "modified").or_else(|| attribute(&tag, "added")).unwrap_or("");
            // ISO 8601 UTC stamps sort correctly as text.
            let when = &chunk[chunk.find(when).unwrap_or(0)..][..when.len()];
            Some((when, percent_decode(href.strip_prefix("file://")?)))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(a.0));
    found.into_iter().map(|f| f.1).collect()
}

/// Recent files that still exist.
pub fn recent(data_home: &Path, limit: usize) -> Vec<PathBuf> {
    let xbel = fs::read_to_string(data_home.join("recently-used.xbel")).unwrap_or_default();
    parse_recent(&xbel).into_iter().filter(|p| p.exists()).take(limit).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trashed {
    pub name: String,
    /// Where it was before, when the `.trashinfo` says.
    pub origin: Option<PathBuf>,
}

pub fn trash(data_home: &Path) -> Vec<Trashed> {
    let root = data_home.join("Trash");
    let mut items: Vec<Trashed> = fs::read_dir(root.join("files")).into_iter().flatten().flatten()
        .map(|entry| {
            let mut info = entry.file_name();
            info.push(".trashinfo");
            let origin = fs::read_to_string(root.join("info").join(info)).ok().and_then(|text| {
                text.lines().find_map(|l| l.strip_prefix("Path=")).map(percent_decode)
            });
            Trashed { name: entry.file_name().to_string_lossy().into_owned(), origin }
        })
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

/// Delete everything in the home trash. Symlinks are removed, never followed.
pub fn empty_trash(data_home: &Path) -> io::Result<()> {
    for part in ["files", "info"] {
        let dir = data_home.join("Trash").join(part);
        // A symlinked trash directory would delete somewhere else.
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() => {}
            _ => continue,
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(())
}

/// `(used, total)` bytes of the filesystem holding `path`.
pub fn disk_usage(path: &Path) -> Option<(u64, u64)> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `path` is NUL-terminated and `stat` is plain data filled by the call.
    let stat = unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut stat) == 0).then_some(stat)
    }?;
    let block = stat.f_frsize as u64;
    let total = stat.f_blocks as u64 * block;
    Some((total - stat.f_bfree as u64 * block, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_is_newest_first_and_decoded() {
        let xbel = r#"<xbel>
 <bookmark href="file:///tmp/a%20b.txt" added="2026-01-01T00:00:00Z" modified="2026-01-02T00:00:00Z">
 </bookmark>
 <bookmark href="https://example.com/x" modified="2027-01-01T00:00:00Z"></bookmark>
 <bookmark href="file:///tmp/new&amp;.txt" modified="2026-06-01T00:00:00Z"></bookmark>
</xbel>"#;
        assert_eq!(parse_recent(xbel), [PathBuf::from("/tmp/new&.txt"), PathBuf::from("/tmp/a b.txt")]);
        assert_eq!(percent_decode("50%"), PathBuf::from("50%"));
    }

    #[test]
    fn empty_trash_does_not_follow_links() {
        let home = tempfile::tempdir().unwrap();
        let outside = home.path().join("keep");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("safe"), "x").unwrap();
        let files = home.path().join("Trash/files");
        fs::create_dir_all(files.join("folder")).unwrap();
        fs::create_dir_all(home.path().join("Trash/info")).unwrap();
        fs::write(home.path().join("Trash/info/folder.trashinfo"), "[Trash Info]\nPath=/home/u/folder\n").unwrap();
        std::os::unix::fs::symlink(&outside, files.join("link")).unwrap();
        assert_eq!(trash(home.path())[0].origin.as_deref(), Some(Path::new("/home/u/folder")));
        empty_trash(home.path()).unwrap();
        assert!(trash(home.path()).is_empty() && outside.join("safe").exists());
    }

    #[test]
    fn root_filesystem_has_a_size() {
        let (used, total) = disk_usage(Path::new("/")).unwrap();
        assert!(total > 0 && used <= total);
    }
}
