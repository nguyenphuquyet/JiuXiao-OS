//! State and interaction logic for the native File Manager.
//!
//! Every toolbar action here corresponds to a real filesystem or window
//! operation. Actions with no backend (the reference's Share button) stay
//! disabled rather than being drawn as decorative controls.

use jiuxiao_core::i18n::{tr, trf};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    thread::JoinHandle,
};

use jiuxiao_ui::window::{
    hit_test, ChromeAction, ChromeFocus, ChromeHit, ChromeTab, RectF, TabIcon, ToolbarAction,
    WindowChromeState,
};

use crate::fs::{
    load_pins, save_pins,
    address_label, create_folder, create_text_file, display_label, empty_trash, gallery_entries,
    home_dir, load_recent, location_directory, move_to_trash, open_path_target, paste,
    permanently_delete, read_directory, conflicts, drives, human_size, tree_size, Conflict, Job, restore_from_trash, record_recent, rename_entry, save_recent, search_recursive,
    trash_dir, Entry, FileCategory, FileKind, Location,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Modified,
    Type,
    Size,
}

fn kind_sort_rank(kind: FileKind) -> u8 {
    match kind {
        FileKind::Folder => 0,
        FileKind::Document => 1,
        FileKind::Image => 2,
        FileKind::Video => 3,
        FileKind::Audio => 4,
        FileKind::Archive => 5,
        FileKind::Other => 6,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    List,
    Grid,
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub location: Location,
    pub history: Vec<Location>,
    pub history_index: usize,
    pub entries: Vec<Entry>,
    pub selected: BTreeSet<PathBuf>,
    pub scroll: f32,
    pub load_error: Option<String>,
}

impl Tab {
    fn new(location: Location) -> Self {
        Self {
            history: vec![location.clone()],
            location,
            history_index: 0,
            entries: Vec::new(),
            selected: BTreeSet::new(),
            scroll: 0.0,
            load_error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    Sidebar(Location),
    QuickAccess(PathBuf),
    QuickTile(PathBuf),
    Background,
    Storage(Location),
    Drive(PathBuf),
    SortBy(SortKey),
    Category(FileCategory),
    Entry { index: usize, name: String },
    MenuItem(usize),
    PromptConfirm,
    PromptCancel,
    PromptInput,
    PromptChoice(Conflict),
    ToggleStorage,
    ToggleQuickAccess,
    ToggleOtherApps,
    PreviewClose,
    OpenExternal,
}

#[derive(Debug, Clone)]
pub struct UiHit {
    pub rect: RectF,
    pub action: UiAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    None,
    Move,
    ToggleMaximize,
    Minimize,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    New,
    Sort,
    View,
    More,
    Context,
    Background,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    NewFolder,
    NewTextFile,
    SortBy(SortKey),
    ToggleSortDirection,
    ViewList,
    ViewGrid,
    Refresh,
    NewTab,
    TogglePreview,
    ToggleHidden,
    EmptyTrash,
    Open,
    Rename,
    Cut,
    Copy,
    Paste,
    Delete,
    Preview,
    Restore,
    Properties,
    Pin,
    Unpin,
    OpenTab,
}

#[derive(Debug, Clone)]
pub struct MenuItem {
    pub label: String,
    pub shortcut: Option<&'static str>,
    pub action: MenuAction,
    pub checked: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct Menu {
    pub kind: MenuKind,
    pub x: f32,
    pub y: f32,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone)]
pub enum PromptKind {
    Rename { path: PathBuf },
    ConfirmDelete { paths: Vec<PathBuf> },
    EmptyTrash,
    Conflict { sources: Vec<PathBuf>, directory: PathBuf, cut: bool },
    Info,
}

#[derive(Debug, Clone)]
pub struct Prompt {
    pub kind: PromptKind,
    pub title: String,
    pub body: String,
    pub value: String,
    pub hint: Option<String>,
    pub confirm_label: String,
    pub destructive: bool,
    pub select_all: bool,
}

pub struct Transfer {
    pub job: Arc<Job>,
    pub cut: bool,
    directory: PathBuf,
    handle: JoinHandle<Result<Vec<PathBuf>, String>>,
}

pub struct Drag {
    start: (f32, f32),
    pub active: bool,
    index: usize,
    location: Location,
}

pub struct FileManagerApp {
    pub transfer: Option<Transfer>,
    pub drag: Option<Drag>,
    /// Rubber-band selection: start, pointer, selection kept with Ctrl.
    pub band: Option<((f32, f32), (f32, f32), BTreeSet<PathBuf>)>,
    mounts: Vec<PathBuf>,
    pub home: PathBuf,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub sort_key: SortKey,
    pub descending: bool,
    pub view_mode: ViewMode,
    pub recent_filter: FileCategory,
    pub show_hidden: bool,
    pub preview_open: bool,
    pub clipboard: Vec<PathBuf>,
    pub clipboard_cut: bool,
    /// Set when the clipboard must be offered to other applications.
    pub clipboard_dirty: bool,
    pub recent: Vec<PathBuf>,
    pub chrome: WindowChromeState,
    pub menu: Option<Menu>,
    pub pins: Vec<PathBuf>,
    /// Sidebar folder the open menu acts on.
    pin_target: Option<PathBuf>,
    pub prompt: Option<Prompt>,
    pub toast: Option<String>,
    pub hover: Option<UiAction>,
    pub sidebar_storage_open: bool,
    pub sidebar_quick_open: bool,
    pub sidebar_apps_open: bool,
    pub address_edit: String,
    pub address_select_all: bool,
    pub search_query: String,
    pub search_select_all: bool,
    pub dark: bool,
    pub max_scroll: f32,
    last_entry_click: Option<(u64, PathBuf)>,
    anchor: Option<PathBuf>,
    search_cache: RefCell<Option<(String, Vec<Entry>)>>,
    /// (columns, row height, viewport height), reported by the renderer.
    pub metrics: Cell<(usize, f32, f32)>,
    last_title_click: Option<u64>,
}

impl FileManagerApp {
    pub fn new(dark: bool) -> Self {
        let home = home_dir();
        let recent = load_recent();
        let mut app = Self {
            transfer: None,
            drag: None,
            band: None,
            mounts: drives().into_iter().map(|drive| drive.mount_point).collect(),
            home,
            tabs: vec![Tab::new(Location::Home)],
            active: 0,
            sort_key: SortKey::Name,
            descending: false,
            view_mode: ViewMode::List,
            recent_filter: FileCategory::All,
            show_hidden: false,
            preview_open: false,
            clipboard: Vec::new(),
            clipboard_cut: false,
            clipboard_dirty: false,
            recent,
            chrome: WindowChromeState::default(),
            menu: None,
            pins: load_pins(),
            pin_target: None,
            prompt: None,
            toast: None,
            hover: None,
            sidebar_storage_open: true,
            sidebar_quick_open: true,
            sidebar_apps_open: true,
            address_edit: String::new(),
            address_select_all: false,
            search_query: String::new(),
            search_select_all: false,
            dark,
            max_scroll: 0.0,
            last_entry_click: None,
            anchor: None,
            search_cache: RefCell::new(None),
            metrics: Cell::new((1, 38.0, 400.0)),
            last_title_click: None,
        };
        app.chrome.dark = dark;
        app.reload_tab(0);
        app.refresh_chrome();
        app
    }

    /// Rebuild the text cached in the window chrome after a language change.
    /// Open menus, prompts and notices are closed rather than left half old.
    pub fn relabel(&mut self) {
        self.chrome.toolbar = jiuxiao_ui::window::model::default_file_manager_toolbar();
        self.menu = None;
        self.toast = None;
        if matches!(self.prompt.as_ref().map(|prompt| &prompt.kind), Some(PromptKind::Info)) {
            self.prompt = None;
        }
        self.refresh_chrome();
    }

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn active_tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub fn window_title(&self) -> String {
        trf(
            "{0} — 文件管理",
            &[&display_label(&self.active_tab().location, &self.home)],
        )
    }

    fn write_failure(&mut self, message: String) {
        self.toast = Some(message);
    }

    fn selection_paths(&self, entries: &[Entry]) -> Vec<PathBuf> {
        let selected = &self.active_tab().selected;
        entries
            .iter()
            .filter(|entry| selected.contains(&entry.path))
            .map(|entry| entry.path.clone())
            .collect()
    }

    fn sorted_entries(&self, mut entries: Vec<Entry>) -> Vec<Entry> {
        let descending = self.descending;
        let key = self.sort_key;
        entries.sort_by(|left, right| {
            let group = right.is_dir.cmp(&left.is_dir);
            if group != std::cmp::Ordering::Equal {
                return group;
            }
            let ordering = match key {
                SortKey::Name => left
                    .name
                    .to_lowercase()
                    .cmp(&right.name.to_lowercase()),
                SortKey::Modified => left.modified.cmp(&right.modified),
                SortKey::Type => kind_sort_rank(left.kind)
                    .cmp(&kind_sort_rank(right.kind))
                    .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase())),
                SortKey::Size => left.size.cmp(&right.size),
            };
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        });
        entries
    }

    /// Entries visible in the active tab after search, category, hidden-file,
    /// and sort rules are applied. The command palette/menu and the renderer
    /// both consume this exact list, so row indices always refer to the same
    /// entries.
    pub fn visible_entries(&self) -> Vec<Entry> {
        let tab = self.active_tab();
        let query = self.search_query.trim().to_lowercase();
        let mut entries = if !query.is_empty() {
            match &tab.location {
                Location::Home | Location::Smart => {
                    // Walking the home tree on every redraw froze the UI.
                    let mut cache = self.search_cache.borrow_mut();
                    if cache.as_ref().map_or(true, |(cached, _)| cached != &query) {
                        *cache = Some((query.clone(), search_recursive(&self.home, &query)));
                    }
                    cache.as_ref().map(|(_, found)| found.clone()).unwrap_or_default()
                }
                Location::Directory(_) | Location::Trash | Location::Gallery => tab
                    .entries
                    .iter()
                    .filter(|entry| entry.name.to_lowercase().contains(&query))
                    .cloned()
                    .collect(),
                Location::Computer => Vec::new(),
            }
        } else {
            match &tab.location {
                Location::Home | Location::Smart => self
                    .recent
                    .iter()
                    .filter_map(|path| Entry::from_path(path))
                    .collect(),
                Location::Directory(_) | Location::Trash | Location::Gallery => tab.entries.clone(),
                Location::Computer => Vec::new(),
            }
        };
        if !self.show_hidden {
            entries.retain(|entry| !entry.name.starts_with('.'));
        }
        if query.is_empty()
            && matches!(tab.location, Location::Home | Location::Smart)
            && self.recent_filter != FileCategory::All
        {
            entries.retain(|entry| {
                entry.is_dir || self.recent_filter.matches(entry.kind)
            });
        }
        self.sorted_entries(entries)
    }

    fn reload_tab(&mut self, index: usize) {
        self.search_cache.replace(None);
        let location = self.tabs[index].location.clone();
        let result = match &location {
            Location::Home | Location::Smart | Location::Computer => Ok(Vec::new()),
            Location::Gallery => Ok(gallery_entries()),
            Location::Trash => {
                let directory = trash_dir().join("files");
                if directory.is_dir() {
                    read_directory(&directory)
                } else {
                    Ok(Vec::new())
                }
            }
            Location::Directory(path) => read_directory(path),
        };
        let tab = &mut self.tabs[index];
        match result {
            Ok(entries) => {
                tab.entries = entries;
                tab.load_error = None;
                tab.selected.retain(|path| path.symlink_metadata().is_ok());
            }
            Err(error) => {
                tab.entries.clear();
                tab.load_error = Some(error);
            }
        }
    }

    pub fn reload_active(&mut self) {
        self.reload_tab(self.active);
    }

    fn location_icon(location: &Location) -> jiuxiao_ui::symbols::Symbol {
        use jiuxiao_ui::symbols::Symbol;
        match location {
            Location::Home => Symbol::Home,
            Location::Smart => Symbol::SmartFolder,
            Location::Trash => Symbol::Recycle,
            Location::Computer => Symbol::Monitor,
            Location::Gallery => Symbol::Gallery,
            Location::Directory(_) => Symbol::Folder,
        }
    }

    fn tab_icon(location: &Location) -> TabIcon {
        match location {
            Location::Home => TabIcon::Home,
            Location::Smart => TabIcon::SmartFolder,
            Location::Trash => TabIcon::Trash,
            Location::Computer | Location::Gallery => TabIcon::Folder,
            Location::Directory(_) => TabIcon::Folder,
        }
    }

    pub fn active_directory_for_write(&self) -> Option<PathBuf> {
        let location = &self.active_tab().location;
        match location {
            Location::Home | Location::Smart => Some(self.home.clone()),
            Location::Trash | Location::Computer | Location::Gallery => None,
            Location::Directory(path) if path.is_dir() => Some(path.clone()),
            Location::Directory(_) => None,
        }
    }

    pub fn refresh_chrome(&mut self) {
        let focus = self.chrome.focus;
        let tabs: Vec<ChromeTab> = self
            .tabs
            .iter()
            .map(|tab| ChromeTab {
                title: display_label(&tab.location, &self.home),
                icon: Self::tab_icon(&tab.location),
                closeable: true,
            })
            .collect();
        let tab = &self.tabs[self.active];
        let label = display_label(&tab.location, &self.home);
        let address = if focus == ChromeFocus::Address {
            self.address_edit.clone()
        } else {
            address_label(&tab.location, &self.home)
        };
        let placeholder = trf("在 {0} 中搜索", &[&label]);
        let visible = self.visible_entries();
        let selected_visible = visible
            .iter()
            .filter(|entry| tab.selected.contains(&entry.path))
            .count();
        let can_write = self.active_directory_for_write().is_some();
        let can_paste = can_write && !self.clipboard.is_empty();
        let can_select = !visible.is_empty();
        let can_share = false;
        self.chrome.tabs = tabs;
        self.chrome.active_tab = self.active;
        self.chrome.address = address;
        self.chrome.address_icon = Self::location_icon(&tab.location);
        self.chrome.search = self.search_query.clone();
        self.chrome.search_placeholder = placeholder;
        self.chrome.can_go_back = tab.history_index > 0;
        self.chrome.can_go_forward = tab.history_index + 1 < tab.history.len();
        self.chrome.can_go_up = match &tab.location {
            Location::Directory(path) => path.parent().is_some(),
            _ => false,
        };
        for item in &mut self.chrome.toolbar {
            item.enabled = match item.action {
                ToolbarAction::New => can_write,
                ToolbarAction::NewFolder => can_write,
                ToolbarAction::Cut | ToolbarAction::Copy => selected_visible > 0,
                ToolbarAction::Paste => can_paste,
                ToolbarAction::Rename => selected_visible == 1,
                ToolbarAction::Share => can_share,
                ToolbarAction::Delete => selected_visible > 0,
                ToolbarAction::Select => can_select,
                ToolbarAction::Sort | ToolbarAction::View | ToolbarAction::More => true,
                ToolbarAction::Preview => true,
            };
        }
    }

    pub fn select_all_visible(&mut self) {
        let visible = self.visible_entries();
        let names: BTreeSet<PathBuf> = visible.iter().map(|entry| entry.path.clone()).collect();
        let tab = self.active_tab_mut();
        if tab.selected == names {
            tab.selected.clear();
        } else {
            tab.selected = names;
        }
        self.refresh_chrome();
    }

    pub fn clear_selection(&mut self) {
        self.active_tab_mut().selected.clear();
        self.refresh_chrome();
    }

    fn navigate(&mut self, location: Location) {
        let tab = self.active_tab_mut();
        tab.history.truncate(tab.history_index + 1);
        tab.history.push(location.clone());
        tab.history_index = tab.history.len() - 1;
        tab.location = location;
        tab.entries.clear();
        tab.selected.clear();
        tab.scroll = 0.0;
        tab.load_error = None;
        self.search_query.clear();
        self.search_select_all = false;
        self.chrome.focus = ChromeFocus::None;
        self.address_edit.clear();
        self.recent_filter = FileCategory::All;
        self.reload_active();
        self.refresh_chrome();
    }

    pub fn go_back(&mut self) {
        if self.active_tab().history_index == 0 {
            return;
        }
        self.active_tab_mut().history_index -= 1;
        let location = self.active_tab().history[self.active_tab().history_index].clone();
        let tab = self.active_tab_mut();
        tab.location = location;
        tab.selected.clear();
        tab.scroll = 0.0;
        self.search_query.clear();
        self.chrome.focus = ChromeFocus::None;
        self.recent_filter = FileCategory::All;
        self.reload_active();
        self.refresh_chrome();
    }

    pub fn go_forward(&mut self) {
        let next = self.active_tab().history_index + 1;
        if next >= self.active_tab().history.len() {
            return;
        }
        self.active_tab_mut().history_index = next;
        let location = self.active_tab().history[next].clone();
        let tab = self.active_tab_mut();
        tab.location = location;
        tab.selected.clear();
        tab.scroll = 0.0;
        self.search_query.clear();
        self.chrome.focus = ChromeFocus::None;
        self.recent_filter = FileCategory::All;
        self.reload_active();
        self.refresh_chrome();
    }

    pub fn go_up(&mut self) {
        let destination = match &self.active_tab().location {
            Location::Directory(path) => {
                if path == &self.home {
                    Some(Location::Home)
                } else {
                    path.parent().map(|parent| Location::Directory(parent.to_path_buf()))
                }
            }
            Location::Home
            | Location::Smart
            | Location::Trash
            | Location::Computer
            | Location::Gallery => None,
        };
        if let Some(destination) = destination {
            self.navigate(destination);
        }
    }

    pub fn new_tab(&mut self) {
        self.tabs.push(Tab::new(Location::Home));
        self.active = self.tabs.len() - 1;
        self.search_query.clear();
        self.chrome.focus = ChromeFocus::None;
        self.reload_active();
        self.refresh_chrome();
    }

    pub fn close_active_tab(&mut self) -> WindowCommand {
        self.close_tab(self.active)
    }

    fn close_tab(&mut self, index: usize) -> WindowCommand {
        if self.tabs.len() <= 1 {
            return WindowCommand::Close;
        }
        if index >= self.tabs.len() {
            return WindowCommand::None;
        }
        self.tabs.remove(index);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        self.search_query.clear();
        self.reload_active();
        self.refresh_chrome();
        WindowCommand::None
    }

    fn activate_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
            self.search_query.clear();
            self.chrome.focus = ChromeFocus::None;
            self.reload_active();
            self.refresh_chrome();
        }
    }

    fn open_location(&mut self, location: Location) {
        self.navigate(location);
    }

    fn open_entry_index(&mut self, index: usize) {
        if let Some(entry) = self.visible_entries().get(index).cloned() {
            self.open_entry(entry);
        }
    }

    /// Folders are entered; files open in their default application.
    fn open_entry(&mut self, entry: Entry) {
        if entry.is_dir {
            self.navigate(Location::Directory(entry.path));
            return;
        }
        record_recent(&mut self.recent, &entry.path);
        match open_path_target(&entry.path) {
            Ok(()) => self.toast = Some(trf("已交给默认应用打开 {0}", &[&entry.name])),
            Err(error) => {
                self.preview_open = true;
                self.toast = Some(error);
            }
        }
        self.refresh_chrome();
    }

    fn select_entry(&mut self, index: usize, _name: &str, modifiers: Modifiers) {
        let entries = self.visible_entries();
        let Some(path) = entries.get(index).map(|entry| entry.path.clone()) else {
            return;
        };
        let anchor = entries.iter().position(|entry| Some(&entry.path) == self.anchor.as_ref());
        let tab = &mut self.tabs[self.active];
        match anchor {
            Some(start) if modifiers.shift => {
                if !modifiers.ctrl {
                    tab.selected.clear();
                }
                let range = &entries[start.min(index)..=start.max(index)];
                tab.selected.extend(range.iter().map(|entry| entry.path.clone()));
            }
            _ => {
                if !modifiers.ctrl {
                    tab.selected.clear();
                    tab.selected.insert(path.clone());
                } else if !tab.selected.remove(&path) {
                    tab.selected.insert(path.clone());
                }
                self.anchor = Some(path);
            }
        }
        self.refresh_chrome();
    }

    fn open_pin_menu(&mut self, path: PathBuf, x: f32, y: f32) {
        use MenuAction as M;
        let exists = path.is_dir();
        let items = [
            ("打开", M::Open, exists),
            ("在新标签页打开", M::OpenTab, exists),
            ("从快速访问取消固定", M::Unpin, true),
            ("剪切", M::Cut, exists),
            ("复制", M::Copy, exists),
            ("重命名", M::Rename, exists),
            ("删除", M::Delete, exists),
            ("属性", M::Properties, exists),
        ]
        .into_iter()
        .map(|(label, action, enabled)| MenuItem {
            label: tr(label).into(),
            shortcut: None,
            action,
            checked: false,
            enabled,
        })
        .collect();
        self.pin_target = Some(path);
        self.menu = Some(Menu { kind: MenuKind::Pinned, x, y, items });
    }

    fn set_pins(&mut self) {
        if let Err(error) = save_pins(&self.pins) {
            self.toast = Some(error.to_string());
        }
    }

    fn apply_pinned(&mut self, path: PathBuf, action: MenuAction) {
        match action {
            MenuAction::Unpin => {
                self.pins.retain(|pin| pin != &path);
                self.set_pins();
            }
            MenuAction::Open => self.open_location(Location::Directory(path)),
            MenuAction::OpenTab => {
                self.new_tab();
                self.navigate(Location::Directory(path));
            }
            // Same as on a normal folder: show it in its parent, selected.
            _ => {
                let Some(parent) = path.parent() else { return };
                self.navigate(Location::Directory(parent.to_path_buf()));
                self.active_tab_mut().selected.clear();
                self.active_tab_mut().selected.insert(path);
                self.apply_menu_action(action);
            }
        }
        self.refresh_chrome();
    }

    fn open_menu(&mut self, kind: MenuKind, x: f32, y: f32) {
        self.pin_target = None;
        let entries = self.visible_entries();
        let selected = self.selection_paths(&entries);
        let can_write = self.active_directory_for_write().is_some();
        let is_trash = matches!(self.active_tab().location, Location::Trash);
        let mut items = match kind {
            MenuKind::New => vec![
                MenuItem {
                    label: tr("新建文件夹").into(),
                    shortcut: None,
                    action: MenuAction::NewFolder,
                    checked: false,
                    enabled: can_write,
                },
                MenuItem {
                    label: tr("新建文本文档").into(),
                    shortcut: None,
                    action: MenuAction::NewTextFile,
                    checked: false,
                    enabled: can_write,
                },
            ],
            MenuKind::Sort => vec![
                MenuItem {
                    label: tr("名称").into(),
                    shortcut: None,
                    action: MenuAction::SortBy(SortKey::Name),
                    checked: self.sort_key == SortKey::Name,
                    enabled: true,
                },
                MenuItem {
                    label: tr("修改日期").into(),
                    shortcut: None,
                    action: MenuAction::SortBy(SortKey::Modified),
                    checked: self.sort_key == SortKey::Modified,
                    enabled: true,
                },
                MenuItem {
                    label: tr("类型").into(),
                    shortcut: None,
                    action: MenuAction::SortBy(SortKey::Type),
                    checked: self.sort_key == SortKey::Type,
                    enabled: true,
                },
                MenuItem {
                    label: tr("大小").into(),
                    shortcut: None,
                    action: MenuAction::SortBy(SortKey::Size),
                    checked: self.sort_key == SortKey::Size,
                    enabled: true,
                },
                MenuItem {
                    label: tr("降序").into(),
                    shortcut: None,
                    action: MenuAction::ToggleSortDirection,
                    checked: self.descending,
                    enabled: true,
                },
            ],
            MenuKind::View => vec![
                MenuItem {
                    label: tr("列表").into(),
                    shortcut: None,
                    action: MenuAction::ViewList,
                    checked: self.view_mode == ViewMode::List,
                    enabled: true,
                },
                MenuItem {
                    label: tr("网格").into(),
                    shortcut: None,
                    action: MenuAction::ViewGrid,
                    checked: self.view_mode == ViewMode::Grid,
                    enabled: true,
                },
            ],
            MenuKind::More => vec![
                MenuItem {
                    label: tr("新建标签页").into(),
                    shortcut: Some("Ctrl+T"),
                    action: MenuAction::NewTab,
                    checked: false,
                    enabled: true,
                },
                MenuItem {
                    label: tr("刷新").into(),
                    shortcut: Some("F5"),
                    action: MenuAction::Refresh,
                    checked: false,
                    enabled: true,
                },
                MenuItem {
                    label: tr("显示隐藏文件").into(),
                    shortcut: None,
                    action: MenuAction::ToggleHidden,
                    checked: self.show_hidden,
                    enabled: true,
                },
                MenuItem {
                    label: if self.preview_open {
                        tr("关闭预览窗格").into()
                    } else {
                        tr("打开预览窗格").into()
                    },
                    shortcut: None,
                    action: MenuAction::TogglePreview,
                    checked: self.preview_open,
                    enabled: true,
                },
                MenuItem {
                    label: tr("清空回收站").into(),
                    shortcut: None,
                    action: MenuAction::EmptyTrash,
                    checked: false,
                    enabled: is_trash,
                },
            ],
            MenuKind::Pinned => Vec::new(),
            MenuKind::Context if is_trash => vec![
                MenuItem {
                    label: tr("还原").into(),
                    shortcut: None,
                    action: MenuAction::Restore,
                    checked: false,
                    enabled: !selected.is_empty(),
                },
                MenuItem {
                    label: tr("永久删除").into(),
                    shortcut: Some("Delete"),
                    action: MenuAction::Delete,
                    checked: false,
                    enabled: !selected.is_empty(),
                },
            ],
            MenuKind::Context => vec![
                MenuItem {
                    label: tr("属性").into(),
                    shortcut: None,
                    action: MenuAction::Properties,
                    checked: false,
                    enabled: selected.len() == 1,
                },
                MenuItem {
                    label: tr("打开").into(),
                    shortcut: Some("Enter"),
                    action: MenuAction::Open,
                    checked: false,
                    enabled: selected.len() == 1,
                },
                MenuItem {
                    label: tr("预览").into(),
                    shortcut: None,
                    action: MenuAction::Preview,
                    checked: false,
                    enabled: selected.len() == 1,
                },
                MenuItem {
                    label: tr("重命名").into(),
                    shortcut: Some("F2"),
                    action: MenuAction::Rename,
                    checked: false,
                    enabled: selected.len() == 1,
                },
                MenuItem {
                    label: tr("剪切").into(),
                    shortcut: Some("Ctrl+X"),
                    action: MenuAction::Cut,
                    checked: false,
                    enabled: !selected.is_empty(),
                },
                MenuItem {
                    label: tr("复制").into(),
                    shortcut: Some("Ctrl+C"),
                    action: MenuAction::Copy,
                    checked: false,
                    enabled: !selected.is_empty(),
                },
                MenuItem {
                    label: tr("粘贴").into(),
                    shortcut: Some("Ctrl+V"),
                    action: MenuAction::Paste,
                    checked: false,
                    enabled: can_write && !self.clipboard.is_empty(),
                },
                MenuItem {
                    label: tr("删除").into(),
                    shortcut: Some("Delete"),
                    action: MenuAction::Delete,
                    checked: false,
                    enabled: !selected.is_empty(),
                },
            ],
            MenuKind::Background => vec![
                MenuItem {
                    label: tr("新建文件夹").into(),
                    shortcut: None,
                    action: MenuAction::NewFolder,
                    checked: false,
                    enabled: can_write,
                },
                MenuItem {
                    label: tr("新建文本文档").into(),
                    shortcut: None,
                    action: MenuAction::NewTextFile,
                    checked: false,
                    enabled: can_write,
                },
                MenuItem {
                    label: tr("粘贴").into(),
                    shortcut: Some("Ctrl+V"),
                    action: MenuAction::Paste,
                    checked: false,
                    enabled: can_write && !self.clipboard.is_empty(),
                },
                MenuItem {
                    label: tr("刷新").into(),
                    shortcut: Some("F5"),
                    action: MenuAction::Refresh,
                    checked: false,
                    enabled: true,
                },
                MenuItem {
                    label: tr("显示隐藏文件").into(),
                    shortcut: None,
                    action: MenuAction::ToggleHidden,
                    checked: self.show_hidden,
                    enabled: true,
                },
            ],
        };
        if kind == MenuKind::Context && !is_trash && self.single_selected_entry().is_some_and(|e| e.is_dir) {
            items.push(MenuItem {
                label: tr("固定到快速访问").into(),
                shortcut: None,
                action: MenuAction::Pin,
                checked: false,
                enabled: true,
            });
        }
        self.menu = Some(Menu {
            kind,
            x,
            y,
            items,
        });
        self.chrome.focus = ChromeFocus::None;
    }

    fn apply_menu_action(&mut self, action: MenuAction) {
        if let Some(path) = self.pin_target.take() {
            return self.apply_pinned(path, action);
        }
        match action {
            MenuAction::Pin => {
                if let Some(entry) = self.single_selected_entry() {
                    if entry.is_dir && !self.pins.contains(&entry.path) {
                        self.pins.push(entry.path);
                        self.set_pins();
                    }
                }
            }
            MenuAction::Unpin => {}
            MenuAction::OpenTab => {
                if let Some(entry) = self.single_selected_entry() {
                    self.new_tab();
                    self.navigate(Location::Directory(entry.path));
                }
            }
            MenuAction::NewFolder => self.new_folder(),
            MenuAction::NewTextFile => self.new_text_file(),
            MenuAction::SortBy(key) => {
                if self.sort_key == key {
                    self.descending = !self.descending;
                } else {
                    self.sort_key = key;
                    self.descending = false;
                }
                self.refresh_chrome();
            }
            MenuAction::ToggleSortDirection => {
                self.descending = !self.descending;
                self.refresh_chrome();
            }
            MenuAction::ViewList => {
                self.view_mode = ViewMode::List;
                self.refresh_chrome();
            }
            MenuAction::ViewGrid => {
                self.view_mode = ViewMode::Grid;
                self.refresh_chrome();
            }
            MenuAction::Refresh => self.reload_active(),
            MenuAction::NewTab => self.new_tab(),
            MenuAction::TogglePreview => {
                self.preview_open = !self.preview_open;
                self.refresh_chrome();
            }
            MenuAction::ToggleHidden => {
                self.show_hidden = !self.show_hidden;
                self.refresh_chrome();
            }
            MenuAction::EmptyTrash => self.open_empty_trash_prompt(),
            MenuAction::Open => {
                if let Some(entry) = self.single_selected_entry() {
                    self.open_entry(entry);
                }
            }
            MenuAction::Properties => self.show_properties(),
            MenuAction::Restore => {
                let selected = self.selection_paths(&self.visible_entries());
                self.toast = Some(match restore_from_trash(&selected) {
                    Ok(count) => trf("已还原 {0} 个项目", &[&count]),
                    Err(error) => error,
                });
                self.reload_active();
            }
            MenuAction::Rename => self.begin_rename(),
            MenuAction::Cut => self.clipboard_from_selection(true),
            MenuAction::Copy => self.clipboard_from_selection(false),
            MenuAction::Paste => self.paste_clipboard(),
            MenuAction::Delete => self.delete_selection(),
            MenuAction::Preview => {
                if let Some(entry) = self.single_selected_entry() {
                    if !entry.is_dir {
                        self.preview_open = true;
                        record_recent(&mut self.recent, &entry.path);
                        self.refresh_chrome();
                    }
                }
            }
        }
        self.refresh_chrome();
    }

    fn single_selected_entry(&self) -> Option<Entry> {
        let entries = self.visible_entries();
        let selected = self.selection_paths(&entries);
        if selected.len() == 1 {
            entries.into_iter().find(|entry| entry.path == selected[0])
        } else {
            None
        }
    }

    pub fn new_folder(&mut self) {
        let Some(directory) = self.active_directory_for_write() else {
            self.write_failure(tr("无法在此位置创建文件夹").into());
            return;
        };
        let go_list = matches!(self.active_tab().location, Location::Home | Location::Smart);
        match create_folder(&directory) {
            Ok(path) => {
                if go_list {
                    self.navigate(Location::Directory(directory));
                } else {
                    self.reload_active();
                }
                {
                    self.active_tab_mut().selected.clear();
                    self.active_tab_mut().selected.insert(path.clone());
                    self.open_rename_prompt(path);
                }
            }
            Err(error) => self.write_failure(error),
        }
    }

    pub fn new_text_file(&mut self) {
        let Some(directory) = self.active_directory_for_write() else {
            self.write_failure(tr("无法在此位置创建文件").into());
            return;
        };
        let go_list = matches!(self.active_tab().location, Location::Home | Location::Smart);
        match create_text_file(&directory) {
            Ok(path) => {
                if go_list {
                    self.navigate(Location::Directory(directory));
                } else {
                    self.reload_active();
                }
                {
                    self.active_tab_mut().selected.clear();
                    self.active_tab_mut().selected.insert(path.clone());
                }
                self.open_rename_prompt(path);
            }
            Err(error) => self.write_failure(error),
        }
    }

    fn open_rename_prompt(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .map(|part| part.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.prompt = Some(Prompt {
            kind: PromptKind::Rename { path },
            title: tr("重命名").into(),
            body: tr("输入新名称。").into(),
            value: name,
            hint: Some(tr("名称不能包含 /").into()),
            confirm_label: tr("确定").into(),
            destructive: false,
            select_all: false,
        });
        self.menu = None;
        self.chrome.focus = ChromeFocus::None;
    }

    pub fn begin_rename(&mut self) {
        if matches!(self.active_tab().location, Location::Trash) {
            return;
        }
        let Some(entry) = self.single_selected_entry() else {
            self.write_failure(tr("请只选择一个项目再重命名").into());
            return;
        };
        self.open_rename_prompt(entry.path);
    }

    fn open_empty_trash_prompt(&mut self) {
        self.prompt = Some(Prompt {
            kind: PromptKind::EmptyTrash,
            title: tr("清空回收站").into(),
            body: tr("回收站中的项目将被永久删除，无法恢复。").into(),
            value: String::new(),
            hint: None,
            confirm_label: tr("永久删除").into(),
            destructive: true,
            select_all: false,
        });
        self.menu = None;
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    pub fn cancel_prompt(&mut self) {
        self.prompt = None;
        self.refresh_chrome();
    }

    pub fn confirm_prompt(&mut self) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let outcome = match &prompt.kind {
            PromptKind::Info => Ok(PathBuf::new()),
            PromptKind::Conflict { sources, directory, cut } => {
                self.start_transfer(sources.clone(), directory.clone(), *cut, Conflict::KeepBoth);
                Ok(PathBuf::new())
            }
            PromptKind::Rename { path } => {
                let name = prompt.value.trim().to_string();
                rename_entry(path, &name).map(|new_path| {
                    let tab = self.active_tab_mut();
                    tab.selected.remove(path);
                    tab.selected.insert(new_path.clone());
                    self.toast = Some(trf("已重命名为 {0}", &[&name]));
                    self.reload_active();
                    new_path
                })
            }
            PromptKind::ConfirmDelete { paths } => {
                permanently_delete(paths).map(|()| {
                    self.active_tab_mut().selected.clear();
                    self.reload_active();
                    self.toast = Some(tr("已永久删除所选项目").into());
                    PathBuf::new()
                })
            }
            PromptKind::EmptyTrash => empty_trash().map(|()| {
                self.active_tab_mut().selected.clear();
                self.reload_active();
                self.toast = Some(tr("回收站已清空").into());
                PathBuf::new()
            }),
        };
        match outcome {
            Ok(_) => {
                if matches!(prompt.kind, PromptKind::Rename { .. }) {
                    // The recent list and clipboard may also reference the old
                    // path. Rebuild the recent list from entries that still
                    // exist; clipboard entries are refreshed on next copy.
                    self.recent.retain(|path| path.exists());
                    save_recent(&self.recent);
                }
            }
            Err(error) => {
                self.toast = Some(error);
                self.prompt = Some(prompt);
            }
        }
        self.refresh_chrome();
    }

    pub fn prompt_push(&mut self, text: &str) {
        if let Some(prompt) = &mut self.prompt {
            if text.is_empty() || text.chars().any(char::is_control) {
                return;
            }
            if prompt.select_all {
                prompt.value.clear();
                prompt.select_all = false;
            }
            prompt.value.push_str(text);
        }
    }

    pub fn prompt_backspace(&mut self) {
        if let Some(prompt) = &mut self.prompt {
            if prompt.select_all {
                prompt.value.clear();
                prompt.select_all = false;
            } else {
                prompt.value.pop();
            }
        }
    }

    pub fn prompt_select_all(&mut self) {
        if let Some(prompt) = &mut self.prompt {
            prompt.select_all = true;
        }
    }

    pub fn clipboard_from_selection(&mut self, cut: bool) {
        let entries = self.visible_entries();
        let selected = self.selection_paths(&entries);
        if selected.is_empty() {
            return;
        }
        self.clipboard = selected.clone();
        self.clipboard_cut = cut;
        self.clipboard_dirty = true;
        self.toast = Some(trf(
            if cut { "已剪切 {0} 个项目" } else { "已复制 {0} 个项目" },
            &[&selected.len()],
        ));
        self.refresh_chrome();
    }

    pub fn paste_clipboard(&mut self) {
        let Some(directory) = self.active_directory_for_write() else {
            self.write_failure(tr("无法粘贴到此位置").into());
            return;
        };
        let (sources, cut) = (self.clipboard.clone(), self.clipboard_cut);
        if !sources.is_empty() {
            if matches!(self.active_tab().location, Location::Home | Location::Smart) {
                self.navigate(Location::Directory(directory.clone()));
            }
            self.paste_into(sources, directory, cut);
        }
    }

    /// Files another application put on the system clipboard.
    pub fn set_external_clipboard(&mut self, paths: Vec<PathBuf>, cut: bool) {
        self.clipboard = paths;
        self.clipboard_cut = cut;
        self.clipboard_dirty = false;
        self.refresh_chrome();
    }

    /// Copy files dropped from another application into `directory`.
    pub fn accept_dropped(&mut self, mut paths: Vec<PathBuf>, directory: PathBuf) {
        paths.retain(|path| path.parent() != Some(directory.as_path()));
        if paths.is_empty() || self.prompt.is_some() {
            return;
        }
        self.menu = None;
        self.paste_into(paths, directory, false);
    }

    fn paste_into(&mut self, sources: Vec<PathBuf>, directory: PathBuf, cut: bool) {
        let count = conflicts(&sources, &directory);
        if count == 0 {
            self.start_transfer(sources, directory, cut, Conflict::KeepBoth);
            return;
        }
        self.prompt = Some(Prompt {
            kind: PromptKind::Conflict { sources, directory, cut },
            title: tr("名称冲突").into(),
            body: trf("{0} 个项目已存在。覆盖的旧项目会移到回收站。", &[&count]),
            value: String::new(),
            hint: None,
            confirm_label: tr("保留两者").into(),
            destructive: false,
            select_all: false,
        });
    }

    pub fn start_transfer(&mut self, sources: Vec<PathBuf>, directory: PathBuf, cut: bool, conflict: Conflict) {
        if self.transfer.is_some() {
            self.write_failure(tr("请等待当前传输完成").into());
            return;
        }
        let job = Arc::new(Job::default());
        let (shared, target) = (job.clone(), directory.clone());
        let handle = std::thread::spawn(move || paste(&sources, &target, cut, conflict, &shared));
        self.transfer = Some(Transfer { job, cut, directory, handle });
    }

    /// Returns true while the progress bar needs redrawing.
    pub fn poll_transfer(&mut self) -> bool {
        match &self.transfer {
            None => return false,
            Some(transfer) if !transfer.handle.is_finished() => return true,
            _ => {}
        }
        let Some(transfer) = self.transfer.take() else {
            return false;
        };
        let result = transfer.handle.join().unwrap_or_else(|_| Err(tr("传输失败").into()));
        self.reload_active();
        match result {
            Ok(created) => {
                self.toast = Some(trf("已完成 {0} 个项目", &[&created.len()]));
                if transfer.cut {
                    self.clipboard.retain(|path| path.symlink_metadata().is_ok());
                }
                if self.active_directory_for_write() == Some(transfer.directory) {
                    self.active_tab_mut().selected = created.into_iter().collect();
                }
            }
            Err(error) => self.toast = Some(error),
        }
        self.refresh_chrome();
        true
    }

    /// Cancel and wait, so quitting never leaves a half-written file.
    pub fn stop_transfer(&mut self) {
        if let Some(transfer) = self.transfer.take() {
            transfer.job.cancel.store(true, Ordering::Relaxed);
            let _ = transfer.handle.join();
        }
    }

    pub fn cancel_transfer(&self) {
        if let Some(transfer) = &self.transfer {
            transfer.job.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn choose_conflict(&mut self, conflict: Conflict) {
        if let Some(PromptKind::Conflict { sources, directory, cut }) = self.prompt.take().map(|prompt| prompt.kind) {
            self.start_transfer(sources, directory, cut, conflict);
        }
    }

    /// Notice USB drives and other volumes being mounted or removed.
    pub fn check_devices(&mut self) -> bool {
        let now: Vec<PathBuf> = drives().into_iter().map(|drive| drive.mount_point).collect();
        if now == self.mounts {
            return false;
        }
        self.toast = Some(match now.iter().find(|path| !self.mounts.contains(path)) {
            Some(path) => trf("检测到存储设备：{0}", &[&path.display()]),
            None => tr("存储设备已移除").into(),
        });
        self.mounts = now;
        true
    }

    fn show_properties(&mut self) {
        let Some(entry) = self.single_selected_entry() else {
            return;
        };
        let mut budget = 20_000;
        let size = tree_size(&entry.path, &mut budget);
        let mode = entry.path.symlink_metadata().map_or(0, |meta| {
            std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o7777
        });
        let location = entry.path.parent().map(|path| path.display().to_string()).unwrap_or_default();
        self.prompt = Some(Prompt {
            kind: PromptKind::Info,
            title: tr("属性").into(),
            body: trf(
                "名称：{0}\n位置：{1}\n类型：{2}\n大小：{3}\n修改时间：{4}\n权限：{5}",
                &[
                    &entry.name,
                    &location,
                    &if entry.is_symlink { tr("链接") } else if entry.is_dir { tr("文件夹") } else { tr("文件") },
                    &format!("{}{}", if budget == 0 { "≥ " } else { "" }, human_size(size)),
                    &entry.modified_label,
                    &format!("{mode:o}"),
                ],
            ),
            value: String::new(),
            hint: None,
            confirm_label: tr("关闭").into(),
            destructive: false,
            select_all: false,
        });
    }

    /// Select every entry the rubber band touches. Returns true while one is active.
    pub fn band_motion(&mut self, x: f32, y: f32, hits: &[UiHit]) -> bool {
        let Some((start, end, base)) = &mut self.band else {
            return false;
        };
        *end = (x, y);
        let (start, mut picked) = (*start, base.clone());
        let entries = self.visible_entries();
        for hit in hits {
            if let UiAction::Entry { index, .. } = &hit.action {
                let r = hit.rect;
                if r.x < start.0.max(x) && r.right() > start.0.min(x) && r.y < start.1.max(y) && r.bottom() > start.1.min(y) {
                    picked.extend(entries.get(*index).map(|e| e.path.clone()));
                }
            }
        }
        self.active_tab_mut().selected = picked;
        self.refresh_chrome();
        true
    }

    pub fn drag_motion(&mut self, x: f32, y: f32) -> bool {
        let count = self.active_tab().selected.len();
        if count == 0 {
            return false;
        }
        match &mut self.drag {
            Some(drag) if !drag.active && (x - drag.start.0).hypot(y - drag.start.1) > 8.0 => {
                drag.active = true;
                self.toast = Some(trf("拖动 {0} 项到文件夹或其他应用", &[&count]));
                true
            }
            _ => false,
        }
    }

    /// Files carried by the drag in progress.
    pub fn drag_sources(&self) -> Option<Vec<PathBuf>> {
        self.drag.as_ref().filter(|drag| drag.active)?;
        let sources = self.selection_paths(&self.visible_entries());
        (!sources.is_empty()).then_some(sources)
    }

    /// The drag ended outside this window.
    pub fn end_drag(&mut self) {
        self.drag = None;
        self.last_entry_click = None;
        self.toast = None;
    }

    pub fn release(&mut self, x: f32, y: f32, ui_hits: &[UiHit], modifiers: Modifiers) {
        self.band = None;
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.location != self.active_tab().location {
            return;
        }
        if !drag.active {
            if !modifiers.ctrl && !modifiers.shift {
                self.select_entry(drag.index, "", modifiers);
            }
            return;
        }
        self.toast = None;
        self.last_entry_click = None;
        let target = match ui_hits.iter().rev().find(|hit| hit.rect.contains(x, y)).map(|hit| &hit.action) {
            Some(UiAction::Entry { index, .. }) => self
                .visible_entries()
                .get(*index)
                .filter(|entry| entry.is_dir && !self.active_tab().selected.contains(&entry.path))
                .map(|entry| entry.path.clone()),
            Some(UiAction::QuickAccess(path) | UiAction::QuickTile(path) | UiAction::Drive(path)) => Some(path.clone()),
            _ => None,
        };
        if let Some(directory) = target {
            let sources = self.selection_paths(&self.visible_entries());
            self.paste_into(sources, directory, !modifiers.ctrl);
        }
    }

    pub fn delete_selection(&mut self) {
        let entries = self.visible_entries();
        let selected = self.selection_paths(&entries);
        if selected.is_empty() {
            return;
        }
        if matches!(self.active_tab().location, Location::Trash) {
            let count = selected.len();
            self.prompt = Some(Prompt {
                kind: PromptKind::ConfirmDelete { paths: selected },
                title: tr("永久删除").into(),
                body: trf("选中的 {0} 个项目将被永久删除，无法恢复。", &[&count]),
                value: String::new(),
                hint: None,
                confirm_label: tr("永久删除").into(),
                destructive: true,
                select_all: false,
            });
            self.menu = None;
            return;
        }
        match move_to_trash(&selected) {
            Ok(moved) => {
                self.recent.retain(|path| path.exists());
                save_recent(&self.recent);
                self.active_tab_mut().selected.clear();
                self.reload_active();
                self.toast = Some(trf("已将 {0} 个项目移到回收站", &[&moved.len()]));
            }
            Err(error) => self.write_failure(error),
        }
        self.refresh_chrome();
    }

    pub fn focus_address(&mut self) {
        let tab = self.active_tab();
        self.address_edit = if tab.location.is_directory() {
            location_directory(&tab.location)
                .map(|path| path.display().to_string())
                .unwrap_or_default()
        } else {
            display_label(&tab.location, &self.home)
        };
        self.chrome.focus = ChromeFocus::Address;
        self.address_select_all = true;
        self.search_select_all = false;
        self.refresh_chrome();
    }

    pub fn focus_search(&mut self) {
        self.chrome.focus = ChromeFocus::Search;
        self.address_select_all = false;
        self.search_select_all = true;
        self.refresh_chrome();
    }

    pub fn blur_fields(&mut self) {
        self.chrome.focus = ChromeFocus::None;
        self.address_select_all = false;
        self.search_select_all = false;
        self.refresh_chrome();
    }

    pub fn commit_address(&mut self) {
        let input = self.address_edit.trim().to_string();
        let location = if input.is_empty() || input == "主页" || input == tr("主页") {
            Some(Location::Home)
        } else if input == "回收站" || input == tr("回收站") {
            Some(Location::Trash)
        } else if input == "智慧文件夹" || input == tr("智慧文件夹") {
            Some(Location::Smart)
        } else if input == "电脑" || input == tr("电脑") {
            Some(Location::Computer)
        } else if input == "图库" || input == tr("图库") {
            Some(Location::Gallery)
        } else if input == "~" {
            Some(Location::Home)
        } else if let Some(rest) = input.strip_prefix("~/") {
            let path = self.home.join(rest);
            path.is_dir().then_some(Location::Directory(path))
        } else {
            let base = self.active_directory_for_write().unwrap_or_else(|| self.home.clone());
            let path = base.join(&input);
            path.is_dir().then_some(Location::Directory(path))
        };
        match location {
            Some(location) => self.navigate(location),
            None => {
                self.toast = Some(trf("找不到文件夹：{0}", &[&input]));
                self.chrome.focus = ChromeFocus::Address;
                self.refresh_chrome();
            }
        }
    }

    pub fn handle_text(&mut self, text: &str) {
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        match self.chrome.focus {
            ChromeFocus::Address => {
                if self.address_select_all {
                    self.address_edit.clear();
                    self.address_select_all = false;
                }
                self.address_edit.push_str(&clean);
                self.refresh_chrome();
            }
            ChromeFocus::Search => {
                if self.search_select_all {
                    self.search_query.clear();
                    self.search_select_all = false;
                }
                self.search_query.push_str(&clean);
                self.active_tab_mut().scroll = 0.0;
                self.refresh_chrome();
            }
            ChromeFocus::None => {}
        }
    }

    pub fn handle_backspace(&mut self) {
        match self.chrome.focus {
            ChromeFocus::Address => {
                if self.address_select_all {
                    self.address_edit.clear();
                    self.address_select_all = false;
                } else {
                    self.address_edit.pop();
                }
                self.refresh_chrome();
            }
            ChromeFocus::Search => {
                if self.search_select_all {
                    self.search_query.clear();
                    self.search_select_all = false;
                } else {
                    self.search_query.pop();
                }
                self.active_tab_mut().scroll = 0.0;
                self.refresh_chrome();
            }
            ChromeFocus::None => {}
        }
    }

    pub fn select_all_in_field(&mut self) -> bool {
        match self.chrome.focus {
            ChromeFocus::Address => {
                self.address_select_all = true;
                self.refresh_chrome();
                true
            }
            ChromeFocus::Search => {
                self.search_select_all = true;
                self.refresh_chrome();
                true
            }
            ChromeFocus::None => false,
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        let entries = self.visible_entries();
        if entries.is_empty() {
            return;
        }
        let current = entries
            .iter()
            .position(|entry| self.active_tab().selected.contains(&entry.path));
        let next = match current {
            Some(index) => {
                let index = index as i32 + delta;
                index.clamp(0, entries.len() as i32 - 1) as usize
            }
            None => {
                if delta >= 0 {
                    0
                } else {
                    entries.len() - 1
                }
            }
        };
        let path = entries[next].path.clone();
        self.anchor = Some(path.clone());
        let (columns, height, viewport) = self.metrics.get();
        let top = (next / columns.max(1)) as f32 * height;
        let tab = self.active_tab_mut();
        tab.scroll = tab.scroll.min(top).max(top + height - viewport).max(0.0);
        tab.selected.clear();
        tab.selected.insert(path);
        self.refresh_chrome();
    }

    pub fn select_first(&mut self) {
        self.move_selection(-100_000);
    }

    pub fn select_last(&mut self) {
        self.move_selection(100_000);
    }

    pub fn activate_selected(&mut self) {
        if let Some(entry) = self.single_selected_entry() {
            self.open_entry(entry);
        }
    }

    pub fn scroll_by(&mut self, delta: f32) {
        let max_scroll = self.max_scroll;
        let tab = self.active_tab_mut();
        tab.scroll = (tab.scroll + delta).clamp(0.0, max_scroll);
    }

    pub fn update_hover(&mut self, x: f32, y: f32, chrome_hits: &[ChromeHit], ui_hits: &[UiHit]) {
        let menu_open = self.prompt.is_none() && self.menu.is_some();
        if self.prompt.is_some() || self.menu.is_some() {
            self.chrome.hover = None;
            self.hover = ui_hits
                .iter()
                .rev()
                .find(|hit| hit.rect.contains(x, y))
                .map(|hit| hit.action.clone())
                // Rows under an open menu must not light up.
                .filter(|action| !menu_open || matches!(action, UiAction::MenuItem(_)));
            return;
        }
        if let Some(action) = hit_test(chrome_hits, x, y) {
            self.chrome.hover = Some(action);
            self.hover = None;
        } else {
            self.chrome.hover = None;
            self.hover = ui_hits
                .iter()
                .rev()
                .find(|hit| hit.rect.contains(x, y))
                .map(|hit| hit.action.clone());
        }
    }

    pub fn click(
        &mut self,
        x: f32,
        y: f32,
        button: u32,
        now_ms: u64,
        modifiers: Modifiers,
        chrome_hits: &[ChromeHit],
        ui_hits: &[UiHit],
    ) -> WindowCommand {
        self.hover = None;
        if self.prompt.is_some() {
            let hit = ui_hits
                .iter()
                .rev()
                .find(|hit| hit.rect.contains(x, y))
                .map(|hit| hit.action.clone());
            match hit {
                Some(UiAction::PromptConfirm) => {
                    self.confirm_prompt();
                }
                Some(UiAction::PromptCancel) => self.cancel_prompt(),
                Some(UiAction::PromptChoice(choice)) => self.choose_conflict(choice),
                _ => {}
            }
            return WindowCommand::None;
        }

        if let Some(menu) = self.menu.clone() {
            let hit = ui_hits
                .iter()
                .rev()
                .find(|hit| hit.rect.contains(x, y))
                .map(|hit| hit.action.clone());
            match hit {
                Some(UiAction::MenuItem(index)) => {
                    self.menu = None;
                    if let Some(item) = menu.items.get(index).cloned() {
                        if item.enabled {
                            self.apply_menu_action(item.action);
                        }
                    }
                }
                _ => {
                    self.menu = None;
                    // A right click elsewhere opens the next menu at once.
                    if button == 273 {
                        return self.click(x, y, button, now_ms, modifiers, chrome_hits, ui_hits);
                    }
                }
            }
            return WindowCommand::None;
        }

        if button == 272 {
            if let Some(action) = hit_test(chrome_hits, x, y) {
                return self.handle_chrome_action(action, x, y, now_ms);
            }
        }

        let hit = ui_hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(x, y))
            .map(|hit| hit.action.clone());
        if button == 273 {
            match hit {
                Some(UiAction::Entry { index, name }) => {
                    let kept = self.visible_entries().get(index).is_some_and(|entry| self.active_tab().selected.contains(&entry.path));
                    if !kept {
                        self.select_entry(index, &name, modifiers);
                    }
                    self.open_menu(MenuKind::Context, x, y);
                }
                Some(UiAction::QuickAccess(path) | UiAction::QuickTile(path)) => self.open_pin_menu(path, x, y),
                Some(UiAction::Background) => {
                    self.clear_selection();
                    self.open_menu(MenuKind::Background, x, y);
                }
                // Like Windows: toolbars, headings and blank chrome have no menu.
                _ => {}
            }
            return WindowCommand::None;
        }
        match hit {
            Some(UiAction::Background) => {
                if !modifiers.ctrl {
                    self.clear_selection();
                }
                self.band = Some(((x, y), (x, y), self.active_tab().selected.clone()));
            }
            Some(UiAction::Sidebar(location))
            | Some(UiAction::Storage(location)) => {
                self.open_location(location);
            }
            Some(UiAction::QuickAccess(path)) | Some(UiAction::QuickTile(path)) => {
                self.open_location(Location::Directory(path));
            }
            Some(UiAction::Drive(path)) => {
                self.open_location(Location::Directory(path));
            }
            Some(UiAction::SortBy(key)) => {
                if self.sort_key == key {
                    self.descending = !self.descending;
                } else {
                    self.sort_key = key;
                    self.descending = false;
                }
                self.active_tab_mut().scroll = 0.0;
                self.refresh_chrome();
            }
            Some(UiAction::Category(category)) => {
                self.recent_filter = category;
                self.active_tab_mut().scroll = 0.0;
                self.refresh_chrome();
            }
            Some(UiAction::Entry { index, name }) => {
                let entries_path = self.visible_entries().get(index).map(|entry| entry.path.clone());
                let kept = !modifiers.ctrl
                    && !modifiers.shift
                    && entries_path.as_ref().is_some_and(|path| self.active_tab().selected.contains(path));
                if !kept {
                    self.select_entry(index, &name, modifiers);
                }
                let location = self.active_tab().location.clone();
                if location != Location::Trash && !modifiers.shift {
                    self.drag = Some(Drag { start: (x, y), active: false, index, location });
                }
                let double = self
                    .last_entry_click
                    .as_ref()
                    .is_some_and(|(time, previous)| entries_path.as_ref() == Some(previous) && now_ms.saturating_sub(*time) < 450);
                if double {
                    self.last_entry_click = None;
                    self.open_entry_index(index);
                } else {
                    self.last_entry_click = entries_path.map(|path| (now_ms, path));
                }
            }
            Some(UiAction::ToggleStorage) => {
                self.sidebar_storage_open = !self.sidebar_storage_open;
            }
            Some(UiAction::ToggleQuickAccess) => {
                self.sidebar_quick_open = !self.sidebar_quick_open;
            }
            Some(UiAction::ToggleOtherApps) => {
                self.sidebar_apps_open = !self.sidebar_apps_open;
            }
            Some(UiAction::PreviewClose) => {
                self.preview_open = false;
                self.refresh_chrome();
            }
            Some(UiAction::OpenExternal) => {
                if let Some(entry) = self.single_selected_entry() {
                    match open_path_target(&entry.path) {
                        Ok(()) => {
                            self.toast = Some(trf("已交给默认应用打开 {0}", &[&entry.name]));
                        }
                        Err(error) => self.toast = Some(error),
                    }
                }
            }
            Some(UiAction::MenuItem(_))
            | Some(UiAction::PromptConfirm)
            | Some(UiAction::PromptCancel)
            | Some(UiAction::PromptInput)
            | Some(UiAction::PromptChoice(_))
            | None => {}
        }
        WindowCommand::None
    }

    fn handle_chrome_action(
        &mut self,
        action: ChromeAction,
        x: f32,
        y: f32,
        now_ms: u64,
    ) -> WindowCommand {
        if self.chrome.tab_menu_open
            && !matches!(
                action,
                ChromeAction::ActivateHiddenTab(_) | ChromeAction::ToggleTabMenu
            )
        {
            self.chrome.tab_menu_open = false;
        }
        match action {
            ChromeAction::BeginWindowDrag => {
                self.chrome.hover = None;
                let double = self
                    .last_title_click
                    .is_some_and(|time| now_ms.saturating_sub(time) < 450);
                self.last_title_click = Some(now_ms);
                if double {
                    self.last_title_click = None;
                    WindowCommand::ToggleMaximize
                } else {
                    WindowCommand::Move
                }
            }
            ChromeAction::MinimizeWindow => WindowCommand::Minimize,
            ChromeAction::ToggleMaximizeWindow => WindowCommand::ToggleMaximize,
            ChromeAction::CloseWindow => WindowCommand::Close,
            ChromeAction::NewTab => {
                self.new_tab();
                WindowCommand::None
            }
            ChromeAction::ActivateTab(index) => {
                self.activate_tab(index);
                WindowCommand::None
            }
            ChromeAction::CloseTab(index) => self.close_tab(index),
            ChromeAction::ToggleTabMenu => {
                self.chrome.tab_menu_open = !self.chrome.tab_menu_open;
                WindowCommand::None
            }
            ChromeAction::ActivateHiddenTab(index) => {
                self.chrome.tab_menu_open = false;
                self.activate_tab(index);
                WindowCommand::None
            }
            ChromeAction::Back => {
                self.go_back();
                WindowCommand::None
            }
            ChromeAction::Forward => {
                self.go_forward();
                WindowCommand::None
            }
            ChromeAction::Up => {
                self.go_up();
                WindowCommand::None
            }
            ChromeAction::Refresh => {
                self.reload_active();
                self.toast = Some(tr("已刷新").into());
                self.refresh_chrome();
                WindowCommand::None
            }
            ChromeAction::FocusAddress => {
                self.focus_address();
                WindowCommand::None
            }
            ChromeAction::FocusSearch => {
                self.focus_search();
                WindowCommand::None
            }
            ChromeAction::Toolbar(action) => {
                match action {
                    ToolbarAction::New => self.open_menu(MenuKind::New, x, y),
                    ToolbarAction::Sort => self.open_menu(MenuKind::Sort, x, y),
                    ToolbarAction::View => self.open_menu(MenuKind::View, x, y),
                    ToolbarAction::More => self.open_menu(MenuKind::More, x, y),
                    ToolbarAction::NewFolder => self.new_folder(),
                    ToolbarAction::Cut => self.clipboard_from_selection(true),
                    ToolbarAction::Copy => self.clipboard_from_selection(false),
                    ToolbarAction::Paste => self.paste_clipboard(),
                    ToolbarAction::Rename => self.begin_rename(),
                    ToolbarAction::Share => {
                        self.toast = Some(tr("此版本未接入系统分享服务").into());
                    }
                    ToolbarAction::Delete => self.delete_selection(),
                    ToolbarAction::Select => self.select_all_visible(),
                    ToolbarAction::Preview => {
                        self.preview_open = !self.preview_open;
                        self.refresh_chrome();
                    }
                }
                WindowCommand::None
            }
        }
    }
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    #[test]
    fn right_click_on_blank_chrome_opens_nothing() {
        let mut app = FileManagerApp::new(false);
        app.click(5.0, 5.0, 273, 0, Modifiers::default(), &[], &[]);
        assert!(app.menu.is_none());
    }

    #[test]
    fn unpin_from_sidebar_menu_persists() {
        let dir = std::env::temp_dir().join(format!("jx-pins-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        let mut app = FileManagerApp::new(false);
        let target = app.pins[0].clone();
        let count = app.pins.len();
        app.open_pin_menu(target.clone(), 10.0, 10.0);
        app.apply_menu_action(MenuAction::Unpin);
        assert_eq!(app.pins.len(), count - 1);
        assert!(!load_pins().contains(&target));
        let _ = std::fs::remove_dir_all(dir);
    }
}
