//! Applications that opt in to the "From other apps" sidebar section.
//!
//! An app allows it by adding these keys to its desktop entry:
//!
//! ```ini
//! X-JiuXiao-Sidebar=true
//! X-JiuXiao-SidebarPath=~/Nextcloud
//! ```

use std::path::{Path, PathBuf};

use jiuxiao_core::{apps::ApplicationCatalog, i18n::Language};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub name: String,
    pub path: PathBuf,
}

/// Every declared provider, in catalog (name) order. The folder may not exist
/// yet; the sidebar checks that when it draws.
pub fn discover(catalog: &ApplicationCatalog, home: &Path, language: Language) -> Vec<Provider> {
    let mut found: Vec<Provider> = Vec::new();
    for app in catalog.entries() {
        let Ok(text) = std::fs::read_to_string(&app.path) else {
            continue;
        };
        if value(&text, "X-JiuXiao-Sidebar") != Some("true") {
            continue;
        }
        let Some(path) = value(&text, "X-JiuXiao-SidebarPath").and_then(|raw| expand(raw, home)) else {
            continue;
        };
        if found.iter().any(|other| other.path == path) {
            continue;
        }
        let code = match language {
            Language::Vietnamese => "vi",
            Language::Chinese => "zh_CN",
            _ => "en",
        };
        let name = value(&text, &format!("Name[{code}]")).unwrap_or(&app.name).to_string();
        found.push(Provider { name, path });
    }
    found
}

/// A key of the `[Desktop Entry]` section.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_section = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Desktop Entry]";
        } else if in_section {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim() == key {
                    return Some(value.trim());
                }
            }
        }
    }
    None
}

/// Accept `~/…`, `$HOME/…` or an absolute path. `..` and `/` are refused.
fn expand(raw: &str, home: &Path) -> Option<PathBuf> {
    let path = match raw.strip_prefix("~/").or_else(|| raw.strip_prefix("$HOME/")) {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(raw),
    };
    let safe = path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|part| part == std::path::Component::ParentDir);
    safe.then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_apps_that_opt_in_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let write = |id: &str, name: &str, extra: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{extra}");
            std::fs::write(apps.join(id), text).unwrap();
        };
        let allow = "X-JiuXiao-Sidebar=true\nX-JiuXiao-SidebarPath=";
        write("a.desktop", "Cloud A", &format!("Name[vi]=Đám mây A\n{allow}~/A\n"));
        write("b.desktop", "Cloud B", &format!("{allow}/srv/b\n"));
        write("c.desktop", "No opt in", "X-JiuXiao-SidebarPath=/srv/c\n");
        write("d.desktop", "Unsafe", &format!("{allow}~/../x\n"));
        write("e.desktop", "Relative", &format!("{allow}folder\n"));
        write("f.desktop", "Root", &format!("{allow}/\n"));

        let catalog = ApplicationCatalog::discover_in(&[dir.path().to_path_buf()], None, None);
        let found = discover(&catalog, Path::new("/home/u"), Language::Vietnamese);
        let pairs: Vec<_> = found.iter().map(|p| (p.name.as_str(), p.path.clone())).collect();
        assert_eq!(
            pairs,
            [("Đám mây A", PathBuf::from("/home/u/A")), ("Cloud B", PathBuf::from("/srv/b"))]
        );
    }
}
