//! User arrangement of the launchpad: app order and folders. Pages are derived
//! from the flat order, so the same layout adapts to every screen size.

use std::{fs, io, path::{Path, PathBuf}};

use serde::{Deserialize, Serialize};

pub const MAX_NAME: usize = 40;
/// Keys with this prefix mark where a new page starts.
pub const BREAK: &str = "break:";

/// Split keys into pages: at every break, and whenever a page is full.
pub fn paginate<'a>(keys: impl IntoIterator<Item = &'a str>, size: usize) -> Vec<Vec<String>> {
    let mut pages = vec![Vec::new()];
    for key in keys {
        let full = pages.last().is_some_and(|p| p.len() >= size.max(1));
        let broke = key.starts_with(BREAK);
        if (full || broke) && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
        }
        if !broke {
            if let Some(page) = pages.last_mut() {
                page.push(key.to_string());
            }
        }
    }
    if pages.len() > 1 && pages.last().is_some_and(Vec::is_empty) {
        pages.pop();
    }
    pages
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Item {
    App { id: String },
    Folder { id: String, name: String, apps: Vec<String> },
    Break { id: String },
}

impl Item {
    pub fn key(&self) -> &str {
        match self {
            Item::App { id } | Item::Folder { id, .. } | Item::Break { id } => id,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LauncherLayout {
    pub items: Vec<Item>,
    #[serde(default)]
    next_folder: u64,
}

pub fn default_layout_path() -> PathBuf {
    crate::config_dir().join("launcher-layout.json")
}

impl LauncherLayout {
    /// A missing file is an empty layout. A damaged one is kept as `.bak`.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = fs::rename(path, path.with_extension("json.bak"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("json.tmp");
        let text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(&temp, text)?;
        fs::rename(temp, path)
    }

    /// Drop uninstalled and duplicate apps, then append new ones.
    pub fn sync(&mut self, installed: &[String]) {
        // An empty scan is more likely a failure than a machine with no apps.
        if installed.is_empty() {
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let mut keep = |id: &String| installed.contains(id) && seen.insert(id.clone());
        self.items.retain_mut(|item| match item {
            Item::App { id } => keep(id),
            Item::Folder { apps, .. } => {
                apps.retain(&mut keep);
                !apps.is_empty()
            }
            Item::Break { .. } => true,
        });
        for id in installed {
            if !seen.contains(id) {
                seen.insert(id.clone());
                self.items.push(Item::App { id: id.clone() });
            }
        }
        self.drop_empty_pages();
    }

    /// Leading, doubled and trailing breaks would be pages with nothing on them.
    pub fn drop_empty_pages(&mut self) {
        let mut previous_break = true;
        self.items.retain(|item| {
            let is_break = matches!(item, Item::Break { .. });
            let keep = !(is_break && previous_break);
            previous_break = is_break;
            keep
        });
        if matches!(self.items.last(), Some(Item::Break { .. })) {
            self.items.pop();
        }
    }

    /// Put an item at the end of `page`; a page past the last one is created.
    pub fn move_to_page(&mut self, key: &str, page: usize, size: usize) -> bool {
        if self.position(key).is_none() && self.folder_of(key).is_none() {
            return false;
        }
        let pages = paginate(self.items.iter().map(Item::key), size);
        let anchor = match pages.get(page) {
            Some(keys) => match keys.iter().rev().find(|k| *k != key) {
                Some(anchor) => Some(anchor.clone()),
                // Already alone on that page.
                None => return false,
            },
            None => None,
        };
        let item = match self.position(key) {
            Some(at) => self.items.remove(at),
            None => {
                self.detach(key);
                Item::App { id: key.into() }
            }
        };
        match anchor.and_then(|anchor| self.position(&anchor)) {
            Some(at) => self.items.insert(at + 1, item),
            None => {
                self.next_folder += 1;
                self.items.push(Item::Break { id: format!("{BREAK}{}", self.next_folder) });
                self.items.push(item);
            }
        }
        self.drop_empty_pages();
        true
    }

    pub fn position(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key() == key)
    }

    pub fn folder_of(&self, app: &str) -> Option<&str> {
        self.items.iter().find_map(|item| match item {
            Item::Folder { id, apps, .. } if apps.iter().any(|a| a == app) => Some(id.as_str()),
            _ => None,
        })
    }

    fn folder_apps(&mut self, folder: &str) -> Option<&mut Vec<String>> {
        self.items.iter_mut().find_map(|item| match item {
            Item::Folder { id, apps, .. } if id == folder => Some(apps),
            _ => None,
        })
    }

    /// Remove an app from the top level or its folder; empty folders vanish.
    fn detach(&mut self, app: &str) -> bool {
        if let Some(index) = self.items.iter().position(|i| matches!(i, Item::App { id } if id == app)) {
            self.items.remove(index);
            return true;
        }
        let Some(folder) = self.folder_of(app).map(str::to_string) else {
            return false;
        };
        let Some(apps) = self.folder_apps(&folder) else {
            return false;
        };
        apps.retain(|a| a != app);
        if apps.is_empty() {
            self.items.retain(|i| i.key() != folder);
        }
        true
    }

    /// Put a top-level item, or an app taken out of a folder, at `index`.
    pub fn move_to(&mut self, key: &str, index: usize) -> bool {
        if let Some(from) = self.position(key) {
            let item = self.items.remove(from);
            self.items.insert(index.min(self.items.len()), item);
        } else if self.folder_of(key).is_some() {
            let folder = self.folder_of(key).and_then(|f| self.position(f));
            let before = self.items.len();
            self.detach(key);
            // An emptied folder ahead of the target shifts it left.
            let index = index - usize::from(self.items.len() < before && folder.is_some_and(|f| f < index));
            let item = Item::App { id: key.into() };
            self.items.insert(index.min(self.items.len()), item);
        } else {
            return false;
        }
        true
    }

    pub fn add_to_folder(&mut self, app: &str, folder: &str) -> bool {
        if self.folder_of(app) == Some(folder)
            || !matches!(self.position(folder).map(|i| &self.items[i]), Some(Item::Folder { .. }))
            || !self.detach(app)
        {
            return false;
        }
        if let Some(apps) = self.folder_apps(folder) {
            apps.push(app.into());
        }
        true
    }

    /// New folder at `target`'s place holding it and, if given, `dragged`.
    pub fn create_folder(&mut self, target: &str, dragged: Option<&str>, name: &str) -> Option<String> {
        if dragged == Some(target) || !self.items.iter().any(|i| matches!(i, Item::App { id } if id == target)) {
            return None;
        }
        let mut apps = vec![target.to_string()];
        if let Some(app) = dragged {
            if !self.detach(app) {
                return None;
            }
            apps.push(app.to_string());
        }
        let at = self.position(target)?;
        self.next_folder += 1;
        let id = format!("folder:{}", self.next_folder);
        self.items[at] = Item::Folder { id: id.clone(), name: name.into(), apps };
        Some(id)
    }

    pub fn rename(&mut self, folder: &str, new_name: &str) -> bool {
        let new_name: String = new_name.trim().chars().take(MAX_NAME).collect();
        if new_name.is_empty() {
            return false;
        }
        self.items.iter_mut().any(|item| match item {
            Item::Folder { id, name, .. } if id == folder => {
                *name = new_name.clone();
                true
            }
            _ => false,
        })
    }

    /// Delete a folder; its apps take its place on the page.
    pub fn delete_folder(&mut self, folder: &str) -> bool {
        let Some(at) = self.position(folder) else {
            return false;
        };
        let Item::Folder { apps, .. } = &self.items[at] else {
            return false;
        };
        let apps: Vec<Item> = apps.iter().map(|id| Item::App { id: id.clone() }).collect();
        self.items.splice(at..=at, apps);
        true
    }

    pub fn reorder_in_folder(&mut self, folder: &str, app: &str, index: usize) -> bool {
        let Some(apps) = self.folder_apps(folder) else {
            return false;
        };
        let Some(from) = apps.iter().position(|a| a == app) else {
            return false;
        };
        let app = apps.remove(from);
        apps.insert(index.min(apps.len()), app);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> (LauncherLayout, Vec<String>) {
        let ids: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
        let mut layout = LauncherLayout::default();
        layout.sync(&ids);
        (layout, ids)
    }

    fn keys(layout: &LauncherLayout) -> Vec<&str> {
        layout.items.iter().map(Item::key).collect()
    }

    #[test]
    fn folders_can_be_made_filled_emptied_and_deleted() {
        let (mut l, _) = layout();
        let f = l.create_folder("b", Some("d"), "Work").unwrap();
        assert_eq!(keys(&l), ["a", f.as_str(), "c"]);
        assert!(l.add_to_folder("a", &f) && l.rename(&f, " Tools "));
        let g = l.create_folder("c", None, "Other").unwrap();
        assert!(l.add_to_folder("a", &g));
        assert_eq!(l.folder_of("a"), Some(g.as_str()));
        assert!(l.move_to("a", 0));
        assert!(l.delete_folder(&f));
        assert_eq!(keys(&l), ["a", "b", "d", g.as_str()]);
        assert!(!l.rename(&g, "  "));
    }

    #[test]
    fn pages_keep_their_free_space() {
        let (mut l, ids) = layout();
        let pages = |l: &LauncherLayout| paginate(l.items.iter().map(Item::key), 8);
        assert!(l.move_to_page("b", 1, 8));
        assert_eq!(pages(&l), [vec!["a", "c", "d"], vec!["b"]]);
        l.sync(&ids);
        assert_eq!(pages(&l).len(), 2);
        assert!(!l.move_to_page("b", 1, 8));
        assert!(l.move_to_page("b", 0, 8));
        assert_eq!(pages(&l), [vec!["a", "c", "d", "b"]]);
        assert_eq!(l.items.len(), 4);
    }

    #[test]
    fn layout_survives_restart_and_uninstall() {
        let (mut l, ids) = layout();
        l.move_to("d", 0);
        l.create_folder("a", Some("b"), "F");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        l.save(&path).unwrap();
        let mut loaded = LauncherLayout::load(&path);
        assert_eq!(loaded, l);
        loaded.sync(&ids[..2]);
        assert_eq!(loaded.items.len(), 1);
        fs::write(&path, "{broken").unwrap();
        assert_eq!(LauncherLayout::load(&path), LauncherLayout::default());
        assert!(path.with_extension("json.bak").exists());
    }
}
