//! State and interaction logic for the native File Manager.
//!
//! Every toolbar action here corresponds to a real filesystem or window
//! operation. Actions with no backend (the reference's Share button) stay
//! disabled rather than being drawn as decorative controls.

use jiuxiao_core::{
    apps::ApplicationCatalog,
    i18n::{tr, trf},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    thread::JoinHandle,
};

use jiuxiao_ui::controls::inline_edit::InlineEdit;
use jiuxiao_ui::typography::Fonts;
use jiuxiao_ui::window::{
    hit_test, ChromeAction, ChromeFocus, ChromeHit, ChromeTab, RectF, TabIcon, ToolbarAction,
    WindowChromeState,
};

use crate::providers::{self, Provider};
use crate::picker::Picker;
use xkbcommon::xkb;
use crate::fs::{
    load_pins, save_pins,
    address_label, create_folder, create_text_file, display_label, empty_trash, gallery_entries,
    home_dir, load_recent, location_directory, move_to_trash, open_path_target, paste,
    permanently_delete, read_directory, conflicts, drives, human_size, tree_size, Conflict, Job, restore_from_trash, record_recent, rename_entry, save_recent, search_recursive,
    read_trash, trash_dir, Entry, FileCategory, FileKind, Location,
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
    PickAccept,
    PickCancel,
    PickName,
    PickFilterMenu,
    PickFilter(usize),
    PreviewClose,
    OpenExternal,
    TrashRestore,
    TrashDelete,
    TrashEmpty,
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
    OpenWith,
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
    OpenWith,
    /// Entry of the "Open with" menu.
    OpenApp(usize),
    AlwaysUse,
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
    /// Shown by the compositor instead of inside this window.
    pub remote: bool,
    /// Item the menu hangs from; `x`, `y` stay the point of the click.
    pub anchor: Option<RectF>,
}

#[derive(Debug, Clone)]
pub enum PromptKind {
    Rename { path: PathBuf, edit: InlineEdit },
    ConfirmDelete { paths: Vec<PathBuf> },
    EmptyTrash,
    ConfirmRestore { paths: Vec<PathBuf> },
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

type TrashStamp = [Option<std::time::SystemTime>; 2];

fn trash_stamp() -> TrashStamp {
    ["files", "info"].map(|part| std::fs::metadata(trash_dir().join(part)).and_then(|m| m.modified()).ok())
}

/// Folders inside the trash are not browsed: every path there is the trash.
fn normalize_location(location: Location) -> Location {
    match location {
        Location::Directory(path) if path.starts_with(trash_dir().join("files")) => Location::Trash,
        other => other,
    }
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
    /// Scroll to the selection once the first layout is known.
    reveal: bool,
    pub preview_open: bool,
    pub clipboard: Vec<PathBuf>,
    pub clipboard_cut: bool,
    /// Set when the clipboard must be offered to other applications.
    pub clipboard_dirty: bool,
    pub recent: Vec<PathBuf>,
    pub chrome: WindowChromeState,
    pub menu: Option<Menu>,
    /// Point and item of the last context menu, for its follow-up menu.
    menu_place: (f32, f32, Option<RectF>),
    /// File, candidate apps and "always use" of the "Open with" menu.
    open_with: Option<(PathBuf, Vec<jiuxiao_core::open_with::App>, bool)>,
    pub pins: Vec<PathBuf>,
    /// Sidebar folder the open menu acts on.
    pin_target: Option<PathBuf>,
    pub prompt: Option<Prompt>,
    /// Which button of a destructive confirmation the keyboard is on. Cancel
    /// by default, so a stray Enter deletes nothing.
    pub prompt_focus_confirm: bool,
    /// When the trash last changed on disk, to keep an open view current.
    trash_stamp: TrashStamp,
    pub toast: Option<String>,
    pub hover: Option<UiAction>,
    pub sidebar_storage_open: bool,
    pub sidebar_quick_open: bool,
    pub sidebar_apps_open: bool,
    /// A gallery application is installed, so its sidebar entry has a purpose.
    pub has_gallery_app: bool,
    /// Apps that allow their folder in "From other apps".
    pub providers: Vec<Provider>,
    pub address_edit: String,
    /// Caret and selection start, as byte offsets into the focused field.
    pub field_caret: usize,
    pub field_anchor: usize,
    pub field_dragging: bool,
    last_field_click: Option<u64>,
    pub text_clipboard: String,
    pub text_clipboard_dirty: bool,
    pub search_query: String,
    pub dark: bool,
    pub max_scroll: f32,
    /// The sidebar scrolls on its own, whatever tab is open.
    pub sidebar_scroll: f32,
    pub sidebar_max_scroll: f32,
    pub sidebar_area: RectF,
    /// Set when another application asked for a file or folder.
    pub picker: Option<Picker>,
    /// Last pointer position, to route the wheel.
    pointer: (f32, f32),
    last_entry_click: Option<(u64, PathBuf)>,
    anchor: Option<PathBuf>,
    search_cache: RefCell<Option<(String, Vec<Entry>)>>,
    /// (columns, row height, viewport height), reported by the renderer.
    pub metrics: Cell<(usize, f32, f32)>,
    last_title_click: Option<u64>,
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// One character, or with `word` one path segment or word, from `from`.
fn step(text: &str, from: usize, forward: bool, word: bool) -> usize {
    let mut chars: Box<dyn Iterator<Item = char> + '_> = if forward {
        Box::new(text[from..].chars())
    } else {
        Box::new(text[..from].chars().rev())
    };
    let mut length = 0;
    if word {
        let mut inside = false;
        for c in chars {
            if c.is_alphanumeric() {
                inside = true;
            } else if inside {
                break;
            }
            length += c.len_utf8();
        }
    } else {
        length = chars.next().map_or(0, char::len_utf8);
    }
    if forward { from + length } else { from - length }
}

/// A photo library, as opposed to a plain image viewer or editor.
fn gallery_installed(catalog: &ApplicationCatalog) -> bool {
    catalog.entries().iter().any(|app| {
        app.id.to_lowercase().contains("gallery")
            || app.categories.iter().any(|category| category == "Photography")
    })
}

impl FileManagerApp {
    pub fn new(dark: bool) -> Self {
        let home = home_dir();
        let recent = load_recent();
        let catalog = ApplicationCatalog::discover();
        let providers = providers::discover(&catalog, &home, jiuxiao_core::i18n::current());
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
            reveal: false,
            preview_open: false,
            clipboard: Vec::new(),
            clipboard_cut: false,
            clipboard_dirty: false,
            recent,
            chrome: WindowChromeState::default(),
            menu: None,
            menu_place: (0.0, 0.0, None),
            open_with: None,
            pins: load_pins(),
            pin_target: None,
            prompt: None,
            prompt_focus_confirm: false,
            trash_stamp: trash_stamp(),
            toast: None,
            hover: None,
            sidebar_storage_open: true,
            sidebar_quick_open: true,
            sidebar_apps_open: true,
            has_gallery_app: gallery_installed(&catalog),
            providers,
            address_edit: String::new(),
            field_caret: 0,
            field_anchor: 0,
            field_dragging: false,
            last_field_click: None,
            text_clipboard: String::new(),
            text_clipboard_dirty: false,
            search_query: String::new(),
            dark,
            max_scroll: 0.0,
            sidebar_scroll: 0.0,
            sidebar_max_scroll: 0.0,
            sidebar_area: RectF::new(0.0, 0.0, 0.0, 0.0),
            picker: None,
            pointer: (-1.0, -1.0),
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
        // The trash always lists everything that emptying it would destroy.
        if !self.show_hidden && tab.location != Location::Trash {
            entries.retain(|entry| !entry.name.starts_with('.'));
        }
        if let Some(picker) = &self.picker {
            entries.retain(|entry| entry.is_dir || picker.shows_file(&entry.name));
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
            Location::Trash => read_trash(),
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
        let (caret, anchor) = (self.field_caret, self.field_anchor);
        let (caret, anchor) = self
            .field_text()
            .map_or((0, 0), |text| (floor_boundary(text, caret), floor_boundary(text, anchor)));
        self.chrome.caret = caret;
        self.chrome.selection_anchor = anchor;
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
                ToolbarAction::Rename => selected_visible == 1 && tab.location != Location::Trash,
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
        let location = normalize_location(location);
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
        // A dialog has no tab strip.
        if self.picker.is_some() {
            return;
        }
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
        if self.active_tab().location == Location::Trash {
            return self.offer_restore(entry.path);
        }
        if entry.is_dir {
            self.navigate(Location::Directory(entry.path));
            return;
        }
        if let Some(picker) = &mut self.picker {
            if picker.save {
                picker.name = entry.name.clone();
            }
            self.accept_pick(Some(entry.path));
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
        self.menu = Some(Menu { kind: MenuKind::Pinned, x, y, items, remote: false, anchor: None });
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
                    enabled: is_trash && !self.active_tab().entries.is_empty(),
                },
            ],
            MenuKind::Pinned | MenuKind::OpenWith => Vec::new(),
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
                MenuItem {
                    label: tr("清空回收站").into(),
                    shortcut: None,
                    action: MenuAction::EmptyTrash,
                    checked: false,
                    enabled: !self.active_tab().entries.is_empty(),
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
                    label: tr("打开方式").into(),
                    shortcut: None,
                    action: MenuAction::OpenWith,
                    checked: false,
                    enabled: true,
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
            MenuKind::Background if is_trash => vec![
                MenuItem {
                    label: tr("清空回收站").into(),
                    shortcut: None,
                    action: MenuAction::EmptyTrash,
                    checked: false,
                    enabled: !self.active_tab().entries.is_empty(),
                },
                MenuItem {
                    label: tr("刷新").into(),
                    shortcut: Some("F5"),
                    action: MenuAction::Refresh,
                    checked: false,
                    enabled: true,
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
            remote: false,
            anchor: None,
            kind,
            x,
            y,
            items,
        });
        self.chrome.focus = ChromeFocus::None;
    }

    /// The "Open with" menu takes the place of the file's menu.
    fn show_open_with(&mut self) {
        let Some((_, apps, always)) = &self.open_with else { return };
        let entry = |label: String, action, checked, enabled| MenuItem { label, shortcut: None, action, checked, enabled };
        let mut items: Vec<MenuItem> = apps
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, app)| entry(app.name.clone(), MenuAction::OpenApp(i), false, true))
            .collect();
        if items.is_empty() {
            items.push(entry(tr("没有可用的应用").into(), MenuAction::AlwaysUse, false, false));
        } else {
            items.push(entry(tr("始终使用此应用打开").into(), MenuAction::AlwaysUse, *always, true));
        }
        let (x, y, anchor) = self.menu_place;
        self.menu = Some(Menu { kind: MenuKind::OpenWith, x, y, items, remote: false, anchor });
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
            MenuAction::OpenWith => {
                let selected = self.active_tab().selected.iter().next().cloned();
                if let Some(path) = selected.filter(|p| p.is_file()) {
                    // The chooser is its own popup window, not a submenu.
                    let sibling = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("jiuxiao-viewer")));
                    let viewer = sibling.filter(|p| p.is_file()).unwrap_or_else(|| "jiuxiao-viewer".into());
                    if let Ok(mut child) = std::process::Command::new(viewer).arg("--open-with").arg(path).spawn() {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                }
            }
            MenuAction::OpenApp(index) => {
                if let Some((path, apps, always)) = self.open_with.take() {
                    if let Some(app) = apps.get(index) {
                        if always {
                            jiuxiao_core::open_with::set_default(app, &path);
                        }
                        match jiuxiao_core::open_with::command(app, &path).spawn() {
                            Ok(mut child) => {
                                std::thread::spawn(move || {
                                    let _ = child.wait();
                                });
                            }
                            Err(error) => self.toast = Some(error.to_string()),
                        }
                    }
                }
            }
            MenuAction::AlwaysUse => {
                if let Some((_, _, always)) = self.open_with.as_mut() {
                    *always = !*always;
                }
                self.show_open_with();
            }
            MenuAction::Open => {
                if let Some(entry) = self.single_selected_entry() {
                    self.open_entry(entry);
                }
            }
            MenuAction::Properties => self.show_properties(),
            MenuAction::Restore => {
                let selected = self.selection_paths(&self.visible_entries());
                self.restore(&selected);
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

    fn restore(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        self.toast = Some(match restore_from_trash(paths) {
            Ok(count) => trf("已还原 {0} 个项目", &[&count]),
            Err(error) => error,
        });
        self.reload_active();
        self.refresh_chrome();
    }

    /// Opening something in the trash offers to bring it back first.
    fn offer_restore(&mut self, path: PathBuf) {
        let original = jiuxiao_core::trash::Trash::home()
            .info(&path)
            .map(|info| info.original.display().to_string())
            .unwrap_or_default();
        self.prompt = Some(Prompt {
            kind: PromptKind::ConfirmRestore { paths: vec![path] },
            title: tr("要还原此项目吗？").into(),
            body: trf("回收站中的项目需还原后才能打开。原始位置：{0}", &[&original]),
            value: String::new(),
            hint: None,
            confirm_label: tr("还原").into(),
            destructive: false,
            select_all: false,
        });
        self.menu = None;
    }

    /// Reload an open trash view when something else changed the trash.
    pub fn check_trash(&mut self) -> bool {
        let stamp = trash_stamp();
        if stamp == self.trash_stamp {
            return false;
        }
        self.trash_stamp = stamp;
        if self.active_tab().location != Location::Trash {
            return false;
        }
        self.reload_active();
        self.refresh_chrome();
        true
    }

    /// Whether the open prompt asks to destroy files.
    pub fn prompt_is_deletion(&self) -> bool {
        matches!(
            self.prompt.as_ref().map(|prompt| &prompt.kind),
            Some(PromptKind::ConfirmDelete { .. } | PromptKind::EmptyTrash)
        )
    }

    /// Enter presses the focused button of a deletion prompt.
    pub fn submit_prompt(&mut self) {
        if self.prompt_is_deletion() && !self.prompt_focus_confirm {
            self.cancel_prompt();
        } else {
            self.confirm_prompt();
        }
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
            kind: PromptKind::Rename { edit: InlineEdit::new(name.clone(), path.is_dir()), path },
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
        self.prompt_focus_confirm = false;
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

    /// Outcome of a compositor-drawn menu; `None` means dismissed.
    pub fn finish_remote_menu(&mut self, choice: Option<usize>) {
        let Some(menu) = self.menu.take_if(|menu| menu.remote) else {
            return;
        };
        if let Some(item) = choice.and_then(|i| menu.items.get(i)).filter(|item| item.enabled) {
            self.apply_menu_action(item.action.clone());
        }
    }

    /// Command-line / deep-link target: a path, `file://` URI or `jiuxiao-files:///path`.
    pub fn open_argument(&mut self, argument: &str) {
        if argument.starts_with("trash:") {
            self.open_location(Location::Trash);
            return;
        }
        let raw = argument.strip_prefix("file://").or_else(|| argument.strip_prefix("jiuxiao-files://"));
        let path = match raw {
            Some(encoded) => std::path::PathBuf::from(percent_decode(encoded)),
            None => std::path::PathBuf::from(argument),
        };
        let path = std::path::absolute(&path).unwrap_or(path);
        let folder = if path.is_dir() { Some(path.as_path()) } else { path.parent().filter(|p| p.is_dir()) };
        if let Some(folder) = folder {
            self.open_location(Location::Directory(folder.to_path_buf()));
        }
    }

    /// "Show in folder": open the parent of the first item and select every
    /// requested item that lives there.
    pub fn show_items(&mut self, arguments: &[String]) {
        if arguments.first().is_some_and(|argument| argument.starts_with("trash:")) {
            return self.open_location(Location::Trash);
        }
        let paths: Vec<PathBuf> = arguments.iter().map(|argument| {
            let path = match argument.strip_prefix("file://") {
                Some(encoded) => PathBuf::from(percent_decode(encoded)),
                None => PathBuf::from(argument),
            };
            std::path::absolute(&path).unwrap_or(path)
        }).collect();
        let Some(parent) = paths.first().and_then(|path| path.parent()).map(|p| p.to_path_buf()) else { return };
        if !parent.is_dir() {
            return;
        }
        let found: Vec<PathBuf> = paths.into_iter()
            .filter(|path| path.parent() == Some(parent.as_path()) && path.symlink_metadata().is_ok())
            .collect();
        // A hidden file must still be visible when another program points at it.
        if found.iter().any(|path| path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))) {
            self.show_hidden = true;
        }
        self.open_location(Location::Directory(parent));
        let tab = self.active_tab_mut();
        tab.selected.clear();
        tab.selected.extend(found);
        self.reveal = true;
        self.refresh_chrome();
    }

    /// Centre the revealed item. Returns whether a redraw is needed.
    pub fn reveal_selection(&mut self) -> bool {
        if !std::mem::take(&mut self.reveal) {
            return false;
        }
        let entries = self.visible_entries();
        let Some(index) = entries.iter().position(|e| self.active_tab().selected.contains(&e.path)) else { return false };
        let (columns, height, viewport) = self.metrics.get();
        let top = (index / columns.max(1)) as f32 * height;
        self.active_tab_mut().scroll = (top - (viewport - height) * 0.5).max(0.0);
        true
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
            PromptKind::Rename { path, .. } if path.file_name().is_some_and(|n| n.to_string_lossy() == prompt.value) => {
                Ok(path.clone())
            }
            PromptKind::Rename { path, .. } => {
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
            PromptKind::ConfirmRestore { paths } => {
                self.restore(paths);
                Ok(PathBuf::new())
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
                // Some items may be gone already, so show what is left. A
                // rename keeps its box open; a deletion must be asked again.
                if matches!(prompt.kind, PromptKind::Rename { .. }) {
                    self.prompt = Some(prompt);
                } else {
                    self.reload_active();
                }
            }
        }
        self.refresh_chrome();
    }

    /// Keys for the in-place rename box.
    pub fn rename_key(&mut self, sym: u32, text: &str, ctrl: bool, shift: bool) {
        let Some(prompt) = &mut self.prompt else { return };
        let PromptKind::Rename { edit, .. } = &mut prompt.kind else { return };
        if !edit.key(sym, shift) {
            if ctrl && (sym == 0x41 || sym == 0x61) {
                edit.select_all();
            } else if !ctrl && !text.is_empty() && !text.chars().any(char::is_control) {
                edit.insert(text);
            }
        }
        prompt.value = edit.text.clone();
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
        if directory.starts_with(trash_dir()) {
            match move_to_trash(&sources) {
                Ok(moved) => self.toast = Some(trf("已将 {0} 个项目移到回收站", &[&moved.len()])),
                Err(error) => self.write_failure(error),
            }
            self.active_tab_mut().selected.clear();
            self.reload_active();
            self.refresh_chrome();
            return;
        }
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

    /// The dragged entries, the grabbed one first, for the drag image.
    pub fn drag_entries(&self) -> Vec<crate::fs::Entry> {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.active) else { return Vec::new() };
        let entries = self.visible_entries();
        let Some(first) = entries.get(drag.index) else { return Vec::new() };
        let selected = &self.active_tab().selected;
        let others = entries.iter().filter(|e| e.path != first.path && selected.contains(&e.path));
        std::iter::once(first).chain(others).cloned().collect()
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
            self.prompt_focus_confirm = false;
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
        self.select_all_in_field();
    }

    pub fn focus_search(&mut self) {
        self.chrome.focus = ChromeFocus::Search;
        self.select_all_in_field();
    }

    pub fn blur_fields(&mut self) {
        self.chrome.focus = ChromeFocus::None;
        self.field_dragging = false;
        self.refresh_chrome();
    }

    pub fn commit_address(&mut self) {
        let input = self.address_edit.trim().to_string();
        let location = if input.starts_with("trash:") {
            Some(Location::Trash)
        } else if input.is_empty() || input == "主页" || input == tr("主页") {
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

    fn field_text(&self) -> Option<&String> {
        match self.chrome.focus {
            ChromeFocus::Address => Some(&self.address_edit),
            ChromeFocus::Search => Some(&self.search_query),
            ChromeFocus::Name => self.picker.as_ref().map(|p| &p.name),
            ChromeFocus::None => None,
        }
    }

    /// Focus the file name with the part before the extension selected, so
    /// typing renames the file and keeps its type.
    pub fn focus_name(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        let name = &picker.name;
        let stem = name.rfind('.').filter(|dot| *dot > 0).unwrap_or(name.len());
        self.chrome.focus = ChromeFocus::Name;
        self.field_anchor = 0;
        self.field_caret = stem;
    }

    /// Selected bytes of the file name, while it has focus.
    pub fn name_selection(&self) -> Option<(usize, usize)> {
        (self.chrome.focus == ChromeFocus::Name).then(|| self.selection())
    }

    fn selection(&self) -> (usize, usize) {
        let text = self.field_text().map_or("", String::as_str);
        let caret = floor_boundary(text, self.field_caret);
        let anchor = floor_boundary(text, self.field_anchor);
        (caret.min(anchor), caret.max(anchor))
    }

    /// Put `insert` in place of `from..to` and leave the caret after it.
    fn replace_range(&mut self, from: usize, to: usize, insert: &str) {
        let field = match self.chrome.focus {
            ChromeFocus::Address => &mut self.address_edit,
            ChromeFocus::Search => &mut self.search_query,
            ChromeFocus::Name => match &mut self.picker {
                Some(picker) => &mut picker.name,
                None => return,
            },
            ChromeFocus::None => return,
        };
        field.replace_range(from..to, insert);
        self.field_caret = from + insert.len();
        self.field_anchor = self.field_caret;
        if self.chrome.focus == ChromeFocus::Search {
            self.active_tab_mut().scroll = 0.0;
        }
        self.refresh_chrome();
    }

    pub fn handle_text(&mut self, text: &str) {
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if !clean.is_empty() {
            let (from, to) = self.selection();
            self.replace_range(from, to, &clean);
        }
    }

    /// Backspace, or Delete when `forward`; `word` is the Ctrl variant.
    pub fn delete_in_field(&mut self, forward: bool, word: bool) {
        let (mut from, mut to) = self.selection();
        if from == to {
            let text = self.field_text().map_or("", String::as_str);
            if forward {
                to = step(text, to, true, word);
            } else {
                from = step(text, from, false, word);
            }
        }
        self.replace_range(from, to, "");
    }

    pub fn move_caret(&mut self, forward: bool, word: bool, extend: bool) {
        let (from, to) = self.selection();
        let text = self.field_text().map_or("", String::as_str);
        // Without Shift an arrow first collapses the selection to that side.
        let caret = if !extend && !word && from != to {
            if forward { to } else { from }
        } else {
            step(text, floor_boundary(text, self.field_caret), forward, word)
        };
        self.place_caret(caret, extend);
    }

    pub fn caret_to_edge(&mut self, end: bool, extend: bool) {
        let caret = if end { self.field_text().map_or(0, String::len) } else { 0 };
        self.place_caret(caret, extend);
    }

    fn place_caret(&mut self, caret: usize, extend: bool) {
        self.field_caret = caret;
        if !extend {
            self.field_anchor = caret;
        }
        self.refresh_chrome();
    }

    pub fn select_all_in_field(&mut self) {
        self.field_anchor = 0;
        self.field_caret = self.field_text().map_or(0, String::len);
        self.refresh_chrome();
    }

    /// Mouse button down inside the field that already has the focus.
    pub fn field_press(&mut self, index: usize, now_ms: u64, shift: bool) {
        let double = self
            .last_field_click
            .is_some_and(|time| now_ms.saturating_sub(time) < 450);
        self.last_field_click = Some(now_ms);
        if double {
            let text = self.field_text().map_or("", String::as_str);
            let index = floor_boundary(text, index);
            let from = text[..index]
                .rfind(|c: char| !c.is_alphanumeric())
                .map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
            let to = text[index..]
                .find(|c: char| !c.is_alphanumeric())
                .map_or(text.len(), |i| index + i);
            self.field_anchor = from;
            self.place_caret(to, true);
        } else {
            self.field_dragging = true;
            self.place_caret(index, shift);
        }
    }

    pub fn field_drag(&mut self, index: usize) {
        self.place_caret(index, true);
    }

    /// Ctrl+C and Ctrl+X: copy the selected text to the clipboard.
    pub fn copy_field(&mut self, cut: bool) {
        let (from, to) = self.selection();
        if from == to {
            return;
        }
        let Some(text) = self.field_text() else { return };
        self.text_clipboard = text[from..to].to_string();
        self.text_clipboard_dirty = true;
        // Text replaces whatever files were on the clipboard.
        self.clipboard.clear();
        if cut {
            self.replace_range(from, to, "");
        }
    }

    pub fn paste_field(&mut self) {
        let text = self.text_clipboard.lines().next().unwrap_or("").to_string();
        self.handle_text(&text);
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

    pub fn start_picker(&mut self, mut picker: Picker) {
        if picker.title.is_empty() {
            picker.title = tr(if picker.save {
                "保存文件"
            } else if picker.directory {
                "选择文件夹"
            } else {
                "选择文件"
            })
            .into();
        }
        let folder = picker.folder.clone().filter(|p| p.is_dir()).unwrap_or_else(|| self.home.clone());
        self.chrome.dialog_title = Some(picker.title.clone());
        self.picker = Some(picker);
        self.navigate(Location::Directory(folder));
        if self.picker.as_ref().is_some_and(|p| p.save) {
            self.focus_name();
        }
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        let tab = self.active_tab();
        self.visible_entries()
            .iter()
            .filter(|entry| tab.selected.contains(&entry.path))
            .map(|entry| entry.path.clone())
            .collect()
    }

    /// What confirming would return now; empty means the button is disabled.
    pub fn pick_candidates(&self) -> Vec<PathBuf> {
        let Some(picker) = &self.picker else {
            return Vec::new();
        };
        let current = match &self.active_tab().location {
            Location::Directory(path) => Some(path.clone()),
            _ => None,
        };
        let selected = self.selected_paths();
        if picker.save {
            let name = picker.name.trim();
            let valid = !name.is_empty() && name != "." && name != ".." && !name.contains('/');
            return current.filter(|_| valid).map(|dir| dir.join(name)).into_iter().collect();
        }
        if selected.is_empty() {
            return current.filter(|_| picker.directory).into_iter().collect();
        }
        let fits = (picker.multiple || selected.len() == 1)
            && selected.iter().all(|path| path.is_dir() == picker.directory || selected.len() == 1);
        if fits { selected } else { Vec::new() }
    }

    /// Confirm the dialog with `file` (double click) or the current choice.
    pub fn accept_pick(&mut self, file: Option<PathBuf>) {
        let paths = file.map_or_else(|| self.pick_candidates(), |path| vec![path]);
        let Some(first) = paths.first().cloned() else {
            return;
        };
        let Some(picker) = &mut self.picker else {
            return;
        };
        // In open mode a selected folder is entered, not returned.
        if !picker.save && !picker.directory && first.is_dir() {
            self.navigate(Location::Directory(first));
            return;
        }
        if picker.save && first.is_dir() {
            self.navigate(Location::Directory(first));
            return;
        }
        if picker.save && first.exists() && picker.replace.as_ref() != Some(&first) {
            picker.replace = Some(first);
            return;
        }
        picker.result = Some(paths);
    }

    /// Keys that belong to the dialog when no text field has focus.
    pub fn picker_key(&mut self, sym: u32) -> bool {
        let idle = self.chrome.focus == ChromeFocus::None;
        let nothing_selected = self.active_tab().selected.is_empty();
        let Some(picker) = &mut self.picker else {
            return false;
        };
        if !idle {
            return false;
        }
        match sym {
            xkb::keysyms::KEY_Escape if picker.filter_open => picker.filter_open = false,
            xkb::keysyms::KEY_Escape if nothing_selected => self.picker_cancel(),
            xkb::keysyms::KEY_Return | xkb::keysyms::KEY_KP_Enter if picker.save => self.accept_pick(None),
            _ => return false,
        }
        true
    }

    /// An empty answer is reported as cancelled.
    fn picker_cancel(&mut self) {
        if let Some(picker) = &mut self.picker {
            picker.result = Some(Vec::new());
        }
    }

    pub fn scroll_by(&mut self, delta: f32) {
        let (x, y) = self.pointer;
        if self.sidebar_area.contains(x, y) {
            self.sidebar_scroll = (self.sidebar_scroll + delta).clamp(0.0, self.sidebar_max_scroll);
            return;
        }
        let max_scroll = self.max_scroll;
        let tab = self.active_tab_mut();
        tab.scroll = (tab.scroll + delta).clamp(0.0, max_scroll);
    }

    /// Hang the menu just opened from the item under the click.
    fn anchor_menu(&mut self, x: f32, y: f32, ui_hits: &[UiHit]) {
        let anchor = ui_hits.iter().rev().find(|hit| hit.rect.contains(x, y)).map(|hit| hit.rect);
        self.menu_place = (x, y, anchor);
        if let Some(menu) = &mut self.menu {
            menu.anchor = anchor;
        }
    }

    pub fn update_hover(&mut self, x: f32, y: f32, chrome_hits: &[ChromeHit], ui_hits: &[UiHit]) {
        self.pointer = (x, y);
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
        if let Some(PromptKind::Rename { edit, .. }) = self.prompt.as_mut().map(|p| &mut p.kind) {
            match ui_hits.iter().rev().find(|hit| hit.rect.contains(x, y)) {
                Some(hit) if hit.action == UiAction::PromptInput => {
                    edit.click(&Fonts::new(), 12.0, x - hit.rect.x - 4.0);
                }
                // A click anywhere else commits the name.
                _ => self.confirm_prompt(),
            }
            return WindowCommand::None;
        }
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

        self.menu.take_if(|menu| menu.remote);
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
                // Dropdowns hang from their button, not from wherever it was clicked.
                let (x, y) = chrome_hits
                    .iter()
                    .rev()
                    .find(|hit| hit.rect.contains(x, y))
                    .filter(|_| matches!(action, ChromeAction::Toolbar(_)))
                    .map_or((x, y), |hit| (hit.rect.x, hit.rect.bottom() + 4.0));
                return self.handle_chrome_action(action, x, y, now_ms);
            }
        }
        if self.chrome.focus != ChromeFocus::None {
            self.blur_fields();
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
                    self.anchor_menu(x, y, ui_hits);
                }
                Some(UiAction::QuickAccess(path) | UiAction::QuickTile(path)) => {
                    self.open_pin_menu(path, x, y);
                    self.anchor_menu(x, y, ui_hits);
                }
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
            Some(UiAction::PickAccept) => self.accept_pick(None),
            Some(UiAction::PickName) => self.focus_name(),
            Some(UiAction::PickCancel) => return WindowCommand::Close,
            Some(UiAction::PickFilterMenu) => {
                if let Some(picker) = &mut self.picker {
                    picker.filter_open = !picker.filter_open;
                }
            }
            Some(UiAction::PickFilter(index)) => {
                if let Some(picker) = &mut self.picker {
                    picker.filter = index;
                    picker.filter_open = false;
                }
                // Hidden rows must not stay selected.
                self.clear_selection();
                self.refresh_chrome();
            }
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
                // Clicking a file while saving offers its name.
                if let Some(picker) = self.picker.as_mut().filter(|p| p.save) {
                    if entries_path.as_ref().is_some_and(|path| path.is_file()) {
                        picker.name = name.clone();
                    }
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
            Some(UiAction::TrashRestore) => self.apply_menu_action(MenuAction::Restore),
            Some(UiAction::TrashDelete) => self.delete_selection(),
            Some(UiAction::TrashEmpty) => self.open_empty_trash_prompt(),
            Some(UiAction::OpenExternal) if self.active_tab().location == Location::Trash => {
                if let Some(entry) = self.single_selected_entry() {
                    self.offer_restore(entry.path);
                }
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
        // Like Explorer, clicking anything else ends the editing of a field.
        if !matches!(
            action,
            ChromeAction::FocusAddress | ChromeAction::FocusSearch | ChromeAction::ClearSearch
        ) && self.chrome.focus != ChromeFocus::None
        {
            self.blur_fields();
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
                // Clicking inside a field being edited only moves the caret.
                if self.chrome.focus != ChromeFocus::Address {
                    self.focus_address();
                }
                WindowCommand::None
            }
            ChromeAction::FocusSearch => {
                if self.chrome.focus != ChromeFocus::Search {
                    self.focus_search();
                }
                WindowCommand::None
            }
            ChromeAction::Breadcrumb(end) => {
                if let Location::Directory(path) = &self.active_tab().location {
                    let text = path.display().to_string();
                    if let Some(prefix) = text.get(..end) {
                        let target = PathBuf::from(prefix);
                        self.navigate(Location::Directory(target));
                    }
                }
                WindowCommand::None
            }
            ChromeAction::ClearSearch => {
                self.search_query.clear();
                self.active_tab_mut().scroll = 0.0;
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

    #[test]
    fn sidebar_scrolls_to_rows_that_do_not_fit() {
        let mut app = FileManagerApp::new(false);
        app.has_gallery_app = false;
        app.providers = (0..12)
            .map(|i| {
                let path = std::env::temp_dir().join(format!("jx-cloud-{}-{i}", std::process::id()));
                std::fs::create_dir_all(&path).unwrap();
                Provider { name: format!("Đám mây {}", i + 1), path }
            })
            .collect();
        let last = UiAction::Drive(app.providers[11].path.clone());
        let mut chrome = jiuxiao_ui::window::WindowChrome::new(Vec::new());
        let mut cache = crate::view::ViewCache::new();
        let mut draw = |app: &mut FileManagerApp| {
            let mut frame = chrome.render(&app.chrome, 900, 520).unwrap();
            let hits = crate::view::render_content(&mut frame, app, chrome.fonts(), &mut cache);
            if let Ok(out) = std::env::var("JX_SHOT") {
                frame.pixmap.save_png(format!("{out}-{}.png", app.sidebar_scroll)).unwrap();
            }
            hits
        };

        assert!(!draw(&mut app).iter().any(|hit| hit.action == last));
        assert!(app.sidebar_max_scroll > 0.0);
        let area = app.sidebar_area;
        app.update_hover(area.x + 20.0, area.y + 20.0, &[], &[]);
        app.scroll_by(10_000.0);
        assert_eq!(app.sidebar_scroll, app.sidebar_max_scroll);
        assert_eq!(app.active_tab().scroll, 0.0);
        let hits = draw(&mut app);
        let row = hits.iter().find(|hit| hit.action == last).expect("last row reachable");
        assert!(row.rect.y >= area.y && row.rect.bottom() <= area.bottom());
        // Rows scrolled past the top cannot be clicked through the toolbar.
        assert!(!hits.iter().any(|hit| hit.action == UiAction::Sidebar(Location::Home)));

        app.sidebar_apps_open = false;
        app.sidebar_quick_open = false;
        draw(&mut app);
        assert_eq!(app.sidebar_scroll, app.sidebar_max_scroll);
        for provider in &app.providers {
            let _ = std::fs::remove_dir(&provider.path);
        }
    }

    #[test]
    fn picker_returns_files_folders_and_guards_overwrite() {
        let dir = std::env::temp_dir().join(format!("jx-pick-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Ảnh")).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        std::fs::write(dir.join("b.txt"), b"x").unwrap();
        let start = |args: &[&str]| {
            let mut all: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            all.extend(["--folder".into(), dir.display().to_string()]);
            let mut app = FileManagerApp::new(false);
            app.start_picker(Picker::parse(&all).unwrap());
            app
        };
        let result = |app: &FileManagerApp| app.picker.as_ref().unwrap().result.clone();

        let mut app = start(&["--pick", "open", "--filter", "Ảnh PNG", "*.png"]);
        assert!(!app.visible_entries().iter().any(|e| e.name == "b.txt"));
        assert!(app.pick_candidates().is_empty());
        let mut chrome = jiuxiao_ui::window::WindowChrome::new(Vec::new());
        let index = app.visible_entries().iter().position(|e| e.name == "a.png").unwrap();
        app.select_entry(index, "a.png", Modifiers::default());
        let mut frame = chrome.render(&app.chrome, 940, 600).unwrap();
        let mut cache = crate::view::ViewCache::new();
        crate::view::render_content(&mut frame, &mut app, chrome.fonts(), &mut cache);
        if let Ok(out) = std::env::var("JX_SHOT") {
            frame.pixmap.save_png(format!("{out}-pick.png")).unwrap();
        }
        app.accept_pick(None);
        assert_eq!(result(&app), Some(vec![dir.join("a.png")]));

        let mut app = start(&["--pick", "open", "--directory"]);
        app.accept_pick(None);
        assert_eq!(result(&app), Some(vec![dir.clone()]));

        let mut app = start(&["--pick", "save", "--name", "a.png"]);
        assert_eq!(app.name_selection(), Some((0, 1)), "the stem is selected");
        app.handle_text("Báo cáo");
        assert_eq!(app.picker.as_ref().unwrap().name, "Báo cáo.png");
        app.select_all_in_field();
        app.handle_text("a.png");
        let mut frame = chrome.render(&app.chrome, 940, 600).unwrap();
        crate::view::render_content(&mut frame, &mut app, chrome.fonts(), &mut cache);
        if let Ok(out) = std::env::var("JX_SHOT") {
            app.focus_name();
            let mut frame = chrome.render(&app.chrome, 940, 600).unwrap();
            crate::view::render_content(&mut frame, &mut app, chrome.fonts(), &mut cache);
            frame.pixmap.save_png(format!("{out}-save.png")).unwrap();
        }
        app.accept_pick(None);
        assert_eq!(result(&app), None, "the first press only warns");
        app.accept_pick(None);
        assert_eq!(result(&app), Some(vec![dir.join("a.png")]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn toolbar_menus_open_under_their_button() {
        let mut app = FileManagerApp::new(false);
        let rect = RectF::new(500.0, 100.0, 80.0, 32.0);
        for action in [ToolbarAction::New, ToolbarAction::Sort, ToolbarAction::View, ToolbarAction::More] {
            let hits = [ChromeHit { rect, action: ChromeAction::Toolbar(action) }];
            for (x, y) in [(503.0, 104.0), (570.0, 128.0)] {
                app.menu = None;
                app.click(x, y, 272, 0, Modifiers::default(), &hits, &[]);
                let menu = app.menu.as_ref().expect("menu opens");
                assert_eq!((menu.x, menu.y), (500.0, 136.0));
            }
        }
    }

    #[test]
    fn address_field_edits_at_the_caret() {
        let mut app = FileManagerApp::new(false);
        app.focus_address();
        app.handle_text("/usr/share/doc");
        app.caret_to_edge(false, false);
        app.move_caret(true, true, false);
        app.handle_text("X");
        assert_eq!(app.address_edit, "/usrX/share/doc");
        app.delete_in_field(false, false);
        app.caret_to_edge(true, false);
        app.delete_in_field(false, true);
        assert_eq!(app.address_edit, "/usr/share/");
        app.move_caret(false, true, true);
        app.copy_field(true);
        assert_eq!((app.address_edit.as_str(), app.text_clipboard.as_str()), ("/usr/", "share/"));
        app.paste_field();
        app.paste_field();
        assert_eq!(app.chrome.address, "/usr/share/share/");
    }

    #[test]
    fn caret_keeps_to_character_boundaries() {
        let mut app = FileManagerApp::new(false);
        app.focus_search();
        app.handle_text("tài liệu");
        app.delete_in_field(false, false);
        app.move_caret(false, false, false);
        app.move_caret(false, false, false);
        app.delete_in_field(true, false);
        assert_eq!(app.search_query, "tài lệ");
    }

    #[test]
    fn gallery_entry_needs_an_installed_app() {
        let dir = std::env::temp_dir().join(format!("jx-gallery-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("applications")).unwrap();
        let found = |dir: &PathBuf| {
            gallery_installed(&ApplicationCatalog::discover_in(std::slice::from_ref(dir), None, None))
        };
        assert!(!found(&dir));
        std::fs::write(
            dir.join("applications/org.example.Gallery.desktop"),
            "[Desktop Entry]\nType=Application\nName=Gallery\nExec=true\n",
        )
        .unwrap();
        assert!(found(&dir));
        let _ = std::fs::remove_dir_all(dir);
    }
}
