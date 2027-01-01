//! Windows-like desktop: icons for ~/Desktop, rubber band, shortcuts,
//! menu actions, icon repositioning, thumbnails and client DnD helpers.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ffi::OsString,
    fs,
    io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime},
};

use jiuxiao_core::i18n::{current as current_language, tr, Language};
use jiuxiao_ui::{
    controls::{dialog, icons::IconCache, menu as ui_menu, paint},
        symbols::{self, Symbol},
    typography::{FontWeight, Fonts, TextAlign},
    window::{theme::ChromeTheme, RectF},
};
use jiuxiao_gfx::{Color, Pixmap, PixmapPaint, Transform};
use xkbcommon::xkb::keysyms as xkb;

const CELL: (f32, f32) = (96.0, 104.0);
const DRAG_DISTANCE: f32 = 5.0;
/// Saved-position key of the Trash icon.
const TRASH_KEY: &str = "::trash";
const TRASH_EMPTY: &[u8] = include_bytes!("../../../assets/icons/places/user-trash.png");
const TRASH_FULL: &[u8] = include_bytes!("../../../assets/icons/places/user-trash-full.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    Remote(usize),
    /// Entry of the "Open with" menu.
    OpenApp(usize),
    AlwaysUse,
    Open,
    OpenWith,
    CreateShortcut,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    EmptyTrash,
    NewFolder,
    NewFile,
    Refresh,
}

struct DragIcon {
    index: usize,
    start: (f32, f32),
    offset: (f32, f32),
    pos: (f32, f32),
    moved: bool,
    double: bool,
}

struct Band {
    start: (f32, f32),
    end: (f32, f32),
    base: BTreeSet<PathBuf>,
}

struct RenameState {
    path: PathBuf,
    text: String,
    cursor: usize,
    select_all: bool,
}

pub struct Desktop {
    dir: PathBuf,
    items: Vec<PathBuf>,
    cells: Vec<(usize, usize)>,
    stamp: Option<SystemTime>,
    language: Language,
    selected: BTreeSet<usize>,
    band: Option<Band>,
    drag: Option<DragIcon>,
    menu: ui_menu::ContextMenu<MenuAction>,
    menu_target: Option<PathBuf>,
    /// The item the menu hangs from, and the point of the right click.
    menu_place: (Option<RectF>, (f32, f32)),
    /// File, candidate apps and "always use" of the "Open with" menu.
    open_with: Option<(PathBuf, Vec<jiuxiao_core::open_with::App>, bool)>,
    rename: Option<RenameState>,
    last_click: Option<(usize, Instant)>,
    /// JiuXiao socket handed to programs started from the desktop.
    pub socket: std::ffi::OsString,
    /// Apps started from icons (desktop ID, process), awaiting a launch frame.
    launched: std::cell::RefCell<Vec<(String, u32)>>,
    clipboard: Vec<PathBuf>,
    clipboard_cut: bool,
    positions: HashMap<String, (usize, usize)>,
    thumbs: HashMap<PathBuf, (Option<SystemTime>, Option<Pixmap>)>,
    active: bool,
    dirty: bool,
    /// Drag image, keyed by the dragged files (grabbed one first).
    ghost: Option<(Vec<PathBuf>, Pixmap)>,
    label: Option<(String, Pixmap, (f64, f64))>,
    /// `~/.local/share/Trash/files`, shown as the first desktop icon.
    trash: PathBuf,
    trash_full: bool,
    /// Empty and full Trash artwork.
    trash_icons: [Option<Pixmap>; 2],
    /// The "empty Trash?" popup; true while its confirm button has focus.
    confirm_empty: Option<bool>,
    /// Reports when a background file operation has finished.
    job: Option<std::sync::mpsc::Receiver<()>>,
    dark: bool,
    hover: Option<usize>,
    pending_dnd: bool,
    size: (i32, i32),
    fonts: Fonts,
    icons: IconCache,
    pub buffer: Option<Pixmap>,
    /// The context menu has its own layer, composited above everything.
    pub menu_buffer: Option<Pixmap>,
    /// The matching release of a press taken by the menu must be dropped.
    pub swallow_release: bool,
    /// The app waiting for the outcome of the menu it asked for.
    menu_reply: Option<std::os::unix::net::UnixStream>,
}

impl Desktop {
    pub fn new() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let dir = Command::new("xdg-user-dir")
            .arg("DESKTOP")
            .output()
            .ok()
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
            .filter(|p| p.is_absolute() && *p != home)
            .unwrap_or_else(|| home.join("Desktop"));
        let _ = fs::create_dir_all(&dir);
        let data = vec![home.join(".local/share"), PathBuf::from("/usr/share")];
        let positions = load_positions();
        Self {
            dir,
            items: Vec::new(),
            cells: Vec::new(),
            stamp: None,
            language: current_language(),
            selected: BTreeSet::new(),
            band: None,
            drag: None,
            menu: Default::default(),
            menu_target: None,
            menu_place: (None, (0.0, 0.0)),
            open_with: None,
            rename: None,
            last_click: None,
            socket: Default::default(),
            launched: Default::default(),
            clipboard: Vec::new(),
            clipboard_cut: false,
            positions,
            thumbs: HashMap::new(),
            active: false,
            dirty: false,
            ghost: None,
            label: None,
            trash: trash_root(&home).join("files"),
            trash_full: false,
            trash_icons: [TRASH_EMPTY, TRASH_FULL].map(load_trash_icon),
            confirm_empty: None,
            job: None,
            dark: false,
            hover: None,
            pending_dnd: false,
            size: (0, 0),
            fonts: Fonts::new(),
            icons: IconCache::new(data),
            buffer: None,
            menu_buffer: None,
            swallow_release: false,
            menu_reply: None,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn blur(&mut self) {
        self.active = false;
    }

    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// A folder that would receive a drop at this point.
    fn folder_under(&self, x: f32, y: f32) -> Option<usize> {
        self.item_at(x, y).filter(|i| !self.selected.contains(i) && (self.items[*i] == self.trash || self.items[*i].is_dir()))
    }

    /// Where files dropped at this point go, and its display name.
    pub fn drop_target(&self, x: f32, y: f32) -> (PathBuf, String) {
        match self.folder_under(x, y).filter(|&i| self.items[i] != self.trash) {
            Some(i) => (self.items[i].clone(), self.items[i].file_name().unwrap_or_default().to_string_lossy().into_owned()),
            None => (self.dir().to_path_buf(), "Màn hình nền".into()),
        }
    }

    /// Whether an icon is being dragged, and if so how many.
    pub fn dragging(&self) -> Option<usize> {
        self.drag.as_ref().filter(|d| d.moved).map(|_| self.selected.len().max(1))
    }

    /// Files under the icon drag in progress.
    pub fn dragged_paths(&self) -> Vec<PathBuf> {
        let Some(drag) = self.drag.as_ref().filter(|d| d.moved) else { return Vec::new() };
        if self.selected.contains(&drag.index) {
            self.file_paths()
        } else {
            self.items.get(drag.index).filter(|p| **p != self.trash).cloned().into_iter().collect()
        }
    }

    /// Whether the point is on the desktop's Trash icon.
    pub fn over_trash(&self, x: f32, y: f32) -> bool {
        self.item_at(x, y).is_some_and(|i| self.items[i] == self.trash)
    }

    pub fn take_job(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        self.job.take()
    }

    pub fn dialog_open(&self) -> bool {
        self.confirm_empty.is_some()
    }

    /// Keys of the popup: Escape cancels, Enter presses the focused button,
    /// anything else that moves focus switches button.
    pub fn dialog_key(&mut self, raw: u32) {
        let Some(focus) = self.confirm_empty else { return };
        if raw == xkb::KEY_Escape {
            self.finish_dialog(false);
        } else if raw == xkb::KEY_Return || raw == xkb::KEY_KP_Enter {
            self.finish_dialog(focus);
        } else if [xkb::KEY_Tab, xkb::KEY_Left, xkb::KEY_Right].contains(&raw) {
            self.confirm_empty = Some(!focus);
            self.paint();
        }
    }

    fn finish_dialog(&mut self, confirmed: bool) {
        self.confirm_empty = None;
        if confirmed {
            if let Some(root) = self.trash.parent().map(Path::to_path_buf) {
                let (sender, receiver) = std::sync::mpsc::channel();
                self.job = Some(receiver);
                std::thread::spawn(move || {
                    empty_trash_in(&root);
                    let _ = sender.send(());
                });
            }
        }
        self.paint();
    }

    /// End an icon drag that something else has consumed.
    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.pending_dnd = false;
        self.hover = None;
        self.paint();
    }

    /// The image following the pointer, the same for every file drag: the
    /// desktop icon of the file, faded. Several files are stacked, the grabbed
    /// one in front, with a count. `files` are the paths of the drag.
    pub fn drag_ghost(&mut self, files: &[PathBuf]) -> Option<&Pixmap> {
        let grabbed = self.drag.as_ref().filter(|d| d.moved).and_then(|d| self.items.get(d.index));
        let first = grabbed.or_else(|| files.first())?.clone();
        let mut order = vec![first.clone()];
        order.extend(files.iter().filter(|file| **file != first).cloned());
        if !self.ghost.as_ref().is_some_and(|g| g.0 == order) {
            let (w, h) = (CELL.0 as u32, CELL.1 as u32);
            // The cell is only an intermediate for the faded stack; keep it
            // on the CPU so it can be composited into the GPU drag pixmap
            // without sampling a nested GPU surface.
            let mut cell = Pixmap::new_raster(w, h)?;
            let layers = order.len().min(paint::DRAG_STACK.len());
            let offsets = &paint::DRAG_STACK[paint::DRAG_STACK.len() - layers..];
            // Back to front, so the grabbed file ends up on top.
            for (path, &offset) in order[..layers].iter().rev().zip(offsets) {
                if is_image_file(path) {
                    self.ensure_thumbnail(path);
                }
                let front = path == &first;
                if layers > 1 {
                    let fill = Color::from_rgba8(40, 44, 56, 245);
                    paint::drag_stack_card(&mut cell, offset, fill, Color::from_rgba8(255, 255, 255, 110));
                } else {
                    paint::fill_rounded_rect(&mut cell, 2.0, 2.0, CELL.0 - 4.0, CELL.1 - 4.0, 8.0, Color::from_rgba8(10, 110, 255, 90));
                }
                self.draw_item(&mut cell, path, offset.0, offset.1, front);
            }
            let mut pix = Pixmap::new(w, h)?;
            let faded = PixmapPaint { opacity: 0.6, ..Default::default() };
            pix.draw_pixmap(0, 0, cell.as_ref(), &faded, Transform::identity(), None);
            if order.len() > 1 {
                paint::fill_circle(&mut pix, 80.0, 62.0, 11.0, Color::from_rgba8(45, 110, 240, 235));
                self.fonts.draw_centered(&mut pix, FontWeight::SemiBold, &order.len().to_string(), 80.0, 62.0, 12.0, Color::WHITE, TextAlign::Center);
            }
            self.ghost = Some((order, pix));
        }
        self.ghost.as_ref().map(|g| &g.1)
    }

    /// The pill saying what releasing will do, and its size.
    pub fn drag_label(&mut self, hint: &str) -> Option<(&Pixmap, (f64, f64))> {
        if hint.is_empty() {
            return None;
        }
        if !self.label.as_ref().is_some_and(|l| l.0 == hint) {
            let width = (self.fonts.measure(FontWeight::Medium, hint, 12.0) + 20.0).min(296.0);
            let mut pix = Pixmap::new(width.ceil() as u32, 26)?;
            paint::fill_rounded_rect(&mut pix, 0.0, 0.0, width, 26.0, 8.0, Color::from_rgba8(30, 32, 40, 225));
            self.fonts.draw_centered(&mut pix, FontWeight::Medium, hint, 10.0, 13.0, 12.0, Color::WHITE, TextAlign::Left);
            let size = (f64::from(pix.width()), f64::from(pix.height()));
            self.label = Some((hint.to_string(), pix, size));
        }
        self.label.as_ref().map(|l| (&l.1, l.2))
    }

    pub fn menu_open(&self) -> bool {
        self.menu.is_open() || self.dialog_open()
    }

    /// Show an app's menu.
    pub fn open_remote(&mut self, x: f32, y: f32, anchor: ui_menu::remote::Anchor, entries: Vec<ui_menu::remote::Entry>, reply: std::os::unix::net::UnixStream) {
        use ui_menu::remote::Anchor;
        match anchor {
            Anchor::Pointer => self.menu_place = (None, (x, y)),
            Anchor::Item { dx, dy, width, height } => {
                self.menu_place = (Some(RectF::new(x + dx, y + dy, width, height)), (x, y));
            }
            Anchor::Previous => {}
        }
        self.menu.close();
        self.answer("-");
        let items = entries
            .into_iter()
            .enumerate()
            .map(|(index, e)| {
                let mut item = ui_menu::Item::new(e.label, e.icon, MenuAction::Remote(index));
                item.enabled = e.enabled;
                item.checked = e.checked;
                item.shortcut = (!e.shortcut.is_empty()).then(|| e.shortcut.into());
                item
            })
            .collect();
        // A follow-up menu ("Open with") stays beside the item; others open at the pointer.
        self.show_menu(items, anchor == Anchor::Previous);
        self.menu_target = None;
        self.menu_reply = Some(reply);
        self.paint();
    }

    fn answer(&mut self, text: &str) {
        if let Some(mut stream) = self.menu_reply.take() {
            use std::io::Write;
            let _ = writeln!(stream, "{text}");
        }
    }

    pub fn menu_contains(&self, x: f32, y: f32) -> bool {
        // The popup is modal: every press belongs to it.
        self.dialog_open() || self.menu.contains(x, y)
    }

    pub fn close_menu(&mut self) -> bool {
        let closed = self.menu.close() | self.confirm_empty.take().is_some();
        if closed {
            self.paint();
        }
        closed
    }

    /// Rescan when the folder, the usable area or the interface language
    /// changed.
    pub fn sync(&mut self, width: i32, height: i32) -> bool {
        let language = current_language();
        let language_changed = language != self.language;
        let stamp = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        let trash_full = fs::read_dir(&self.trash).is_ok_and(|mut entries| entries.next().is_some());
        if stamp == self.stamp && trash_full == self.trash_full && self.size == (width, height) && self.buffer.is_some() && !language_changed {
            return false;
        }
        self.language = language;
        self.stamp = stamp;
        self.trash_full = trash_full;
        self.size = (width, height);
        let old_selected: BTreeSet<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&i| self.items.get(i).cloned())
            .collect();
        let listing = fs::read_dir(&self.dir);
        let listed = listing.is_ok();
        let mut items: Vec<PathBuf> = listing
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
            // The built-in Trash icon replaces any Trash shortcut.
            .filter(|p| !is_trash_shortcut(p))
            .collect();
        items.sort_by_key(|p| (!p.is_dir(), p.file_name().map(|n| n.to_ascii_lowercase())));
        items.insert(0, self.trash.clone());
        self.items = items;
        self.band = None;
        self.drag = None;
        self.pending_dnd = false;
        self.selected = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, p)| old_selected.contains(*p))
            .map(|(i, _)| i)
            .collect();
        if self.rename.as_ref().is_some_and(|r| !r.path.exists()) {
            self.rename = None;
        }
        if self.menu_target.as_ref().is_some_and(|t| !t.exists()) {
            self.menu.close();
        }
        self.layout();
        if listed {
            self.pin_positions();
        }
        self.ensure_thumbs();
        self.paint();
        true
    }

    /// Force a rescan after one of our own file operations.
    pub fn refresh(&mut self) {
        self.stamp = None;
        let (width, height) = self.size;
        self.sync(width, height);
    }

    fn rows(&self) -> usize {
        ((self.size.1 as f32 - 16.0) / CELL.1).max(1.0) as usize
    }

    fn layout(&mut self) {
        let rows = self.rows();
        let mut used = HashSet::new();
        let mut cells: Vec<Option<(usize, usize)>> = vec![None; self.items.len()];
        for (i, path) in self.items.iter().enumerate() {
            let Some(name) = self.position_key(path) else { continue };
            if let Some(&(col, row)) = self.positions.get(&name) {
                if row < rows && used.insert((col, row)) {
                    cells[i] = Some((col, row));
                }
            }
        }
        let mut next = 0usize;
        for slot in cells.iter_mut() {
            if slot.is_some() {
                continue;
            }
            loop {
                let col = next / rows;
                let row = next % rows;
                next += 1;
                if used.insert((col, row)) {
                    *slot = Some((col, row));
                    break;
                }
            }
        }
        self.cells = cells.into_iter().map(|cell| cell.unwrap_or((0, 0))).collect();
    }

    /// Icons fill top to bottom, then left to right, like Windows unless a
    /// saved position says otherwise.
    fn cell_xy(&self, i: usize) -> (f32, f32) {
        let (col, row) = self.cells.get(i).copied().unwrap_or((0, 0));
        (8.0 + col as f32 * CELL.0, 8.0 + row as f32 * CELL.1)
    }

    fn cell_at(&self, pos: (f32, f32)) -> (usize, usize) {
        let rows = self.rows() as f32;
        let col = ((pos.0 - 8.0 + CELL.0 / 2.0) / CELL.0).floor().max(0.0) as usize;
        let row = ((pos.1 - 8.0 + CELL.1 / 2.0) / CELL.1)
            .floor()
            .clamp(0.0, rows - 1.0) as usize;
        (col, row)
    }

    fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.items.len()).rev().find(|&i| {
            let (cx, cy) = self.cell_xy(i);
            x >= cx && x < cx + CELL.0 && y >= cy && y < cy + CELL.1
        })
    }

    fn position_key(&self, path: &Path) -> Option<String> {
        if path == self.trash {
            return Some(TRASH_KEY.into());
        }
        path.file_name().map(|n| n.to_string_lossy().into_owned())
    }

    /// Remember where every icon landed, so deleting or adding one never
    /// moves the others: only dragging does.
    fn pin_positions(&mut self) {
        let mut names = HashSet::new();
        let mut changed = false;
        for (path, &cell) in self.items.iter().zip(&self.cells) {
            let Some(name) = self.position_key(path) else { continue };
            // A saved cell that does not fit a smaller screen is kept.
            if !self.positions.contains_key(&name) {
                self.positions.insert(name.clone(), cell);
                changed = true;
            }
            names.insert(name);
        }
        let before = self.positions.len();
        self.positions.retain(|name, _| names.contains(name));
        if changed || before != self.positions.len() {
            save_positions_file(&self.positions);
        }
    }

    /// The selection without the Trash icon, which is not a file.
    fn file_paths(&self) -> Vec<PathBuf> {
        self.selected_paths().into_iter().filter(|p| *p != self.trash).collect()
    }

    fn selected_paths(&self) -> BTreeSet<PathBuf> {
        self.selected
            .iter()
            .filter_map(|&i| self.items.get(i).cloned())
            .collect()
    }

    fn save_positions(&mut self) {
        let mut map = HashMap::new();
        for (i, path) in self.items.iter().enumerate() {
            if let Some(name) = self.position_key(path) {
                if let Some(&cell) = self.cells.get(i) {
                    map.insert(name, cell);
                }
            }
        }
        self.positions = map;
        save_positions_file(&self.positions);
    }

    fn reposition_icon(&mut self, index: usize, pos: (f32, f32)) {
        if index >= self.items.len() {
            return;
        }
        let target = self.cell_at(pos);
        let old = self.cells.get(index).copied().unwrap_or((0, 0));
        if target == old {
            return;
        }
        let other = (0..self.items.len()).find(|&i| i != index && self.cells.get(i) == Some(&target));
        if let Some(j) = other {
            self.cells[j] = old;
        }
        self.cells[index] = target;
        self.save_positions();
    }

    fn ensure_thumbs(&mut self) {
        let paths: Vec<PathBuf> = self.items.iter().filter(|p| is_image_file(p)).cloned().collect();
        for path in &paths {
            self.ensure_thumbnail(path);
        }
        let keep: HashSet<PathBuf> = self.items.iter().cloned().collect();
        self.thumbs.retain(|path, _| keep.contains(path));
    }

    fn ensure_thumbnail(&mut self, path: &Path) {
        let stamp = fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((old, _)) = self.thumbs.get(path) {
            if *old == stamp && stamp.is_some() {
                return;
            }
        }
        let thumb = load_thumbnail(path);
        self.thumbs.insert(path.to_path_buf(), (stamp, thumb));
    }

    pub fn set_dark(&mut self, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            self.dirty = true;
        }
    }

    /// Repaint at most once per frame, however fast the mouse reports.
    pub fn flush(&mut self) -> bool {
        let dirty = std::mem::take(&mut self.dirty);
        if dirty {
            self.paint();
        }
        dirty
    }

    /// Arrow keys and Enter while the menu is open.
    pub fn menu_key(&mut self, down: Option<bool>) -> bool {
        if !self.menu.is_open() {
            return false;
        }
        match down {
            Some(down) => self.menu.step(down),
            None => {
                if let ui_menu::Outcome::Chosen(action) = self.menu.activate() {
                    self.run_menu(action, self.menu_target.clone());
                }
            }
        }
        self.paint();
        true
    }

    pub fn press(&mut self, x: f32, y: f32, right: bool, ctrl: bool) {
        self.active = true;
        if self.confirm_empty.is_some() {
            let screen = (self.size.0 as f32, self.size.1 as f32);
            let at = dialog::layout(&empty_trash_dialog(), screen, &self.fonts);
            if !right && at.confirm.contains(x, y) {
                self.finish_dialog(true);
            } else if !right && (at.cancel.contains(x, y) || !at.panel.contains(x, y)) {
                self.finish_dialog(false);
            }
            return;
        }
        if self.rename.is_some() {
            self.commit_rename();
        }
        match self.menu.press(x, y) {
            ui_menu::Outcome::Chosen(action) => {
                self.run_menu(action, self.menu_target.clone());
                self.paint();
                return;
            }
            ui_menu::Outcome::Consumed => return,
            ui_menu::Outcome::Outside => {}
        }
        let hit = self.item_at(x, y);
        if right {
            match hit {
                Some(i) => {
                    if !self.selected.contains(&i) {
                        self.selected = BTreeSet::from([i]);
                    }
                    let target = self.items.get(i).cloned();
                    self.open_menu(x, y, target);
                }
                None => {
                    if !ctrl {
                        self.selected.clear();
                    }
                    self.open_menu(x, y, None);
                }
            }
            self.paint();
            return;
        }
        match hit {
            Some(i) => {
                if ctrl {
                    if !self.selected.remove(&i) {
                        self.selected.insert(i);
                    }
                    self.drag = None;
                } else {
                    if !self.selected.contains(&i) {
                        self.selected = BTreeSet::from([i]);
                    }
                    let (cx, cy) = self.cell_xy(i);
                    let double = self
                        .last_click
                        .is_some_and(|(j, t)| j == i && t.elapsed().as_millis() < 450);
                    self.last_click = Some((i, Instant::now()));
                    self.drag = Some(DragIcon {
                        index: i,
                        start: (x, y),
                        offset: (x - cx, y - cy),
                        pos: (cx, cy),
                        moved: false,
                        double,
                    });
                }
            }
            None => {
                if !ctrl {
                    self.selected.clear();
                }
                self.last_click = None;
                let base = self.selected_paths();
                self.band = Some(Band {
                    start: (x, y),
                    end: (x, y),
                    base,
                });
            }
        }
        self.paint();
    }

    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        if let Some(focus) = self.confirm_empty {
            let screen = (self.size.0 as f32, self.size.1 as f32);
            let at = dialog::layout(&empty_trash_dialog(), screen, &self.fonts);
            let hover = if at.confirm.contains(x, y) { true } else if at.cancel.contains(x, y) { false } else { focus };
            if hover != focus {
                self.confirm_empty = Some(hover);
                self.dirty = true;
            }
            return self.dirty;
        }
        if self.menu.is_open() {
            self.dirty |= self.menu.motion(x, y);
            return self.dirty;
        }
        if self.drag.is_none() && self.band.is_none() {
            let hover = self.item_at(x, y);
            if hover != self.hover {
                self.hover = hover;
                self.dirty = true;
            }
        }
        let mut drag_changed = false;
        if let Some(drag) = self.drag.as_mut() {
            let dx = x - drag.start.0;
            let dy = y - drag.start.1;
            if !drag.moved && dx.hypot(dy) >= DRAG_DISTANCE {
                drag.moved = true;
                self.pending_dnd = true;
            }
            if drag.moved {
                drag.pos = (x - drag.offset.0, y - drag.offset.1);
                drag_changed = true;
            }
        }
        if drag_changed {
            let target = self.folder_under(x, y);
            if self.hover != target {
                self.hover = target;
                self.dirty = true;
            }
            return true;
        }
        let band = self.band.as_mut().map(|band| {
            band.end = (x, y);
            (band.start, band.end, band.base.clone())
        });
        if let Some((start, end, base)) = band {
            let mut picked = base;
            for (i, path) in self.items.iter().enumerate() {
                let (cx, cy) = self.cell_xy(i);
                if cx < start.0.max(end.0)
                    && cx + CELL.0 > start.0.min(end.0)
                    && cy < start.1.max(end.1)
                    && cy + CELL.1 > start.1.min(end.1)
                {
                    picked.insert(path.clone());
                }
            }
            self.selected = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, path)| picked.contains(*path))
                .map(|(i, _)| i)
                .collect();
            self.dirty = true;
        }
        self.dirty
    }

    /// Returns true when the pointer was over a client window, so an icon
    /// drag that started here belongs to the Wayland drag-and-drop session
    /// instead of repositioning the icon.
    pub fn release(&mut self, external: bool) -> bool {
        let drag = self.drag.take();
        let band = self.band.take();
        self.pending_dnd = false;
        let mut changed = band.is_some();
        if let Some(drag) = drag {
            changed = true;
            if drag.moved {
                let pointer = (drag.pos.0 + drag.offset.0, drag.pos.1 + drag.offset.1);
                let files = self.file_paths();
                // Drops on Trash were already taken; a dragged Trash icon only moves.
                let folder = self
                    .folder_under(pointer.0, pointer.1)
                    .map(|i| self.items[i].clone())
                    .filter(|folder| *folder != self.trash && !files.is_empty());
                self.hover = None;
                if let (false, Some(folder)) = (external, folder) {
                    self.selected.clear();
                    std::thread::spawn(move || copy_into_dir(&folder, &files, true));
                } else if !external {
                    let (cx, cy) = self.cell_xy(drag.index);
                    let delta = (drag.pos.0 - cx, drag.pos.1 - cy);
                    let moving: Vec<(usize, (f32, f32))> = self
                        .selected
                        .iter()
                        .map(|&i| {
                            let (x, y) = self.cell_xy(i);
                            (i, (x + delta.0, y + delta.1))
                        })
                        .collect();
                    for (i, pos) in moving {
                        self.reposition_icon(i, pos);
                    }
                }
            } else if drag.double {
                self.selected = BTreeSet::from([drag.index]);
                if let Some(path) = self.items.get(drag.index).cloned() {
                    self.open_path(&path);
                }
            } else {
                self.selected = BTreeSet::from([drag.index]);
            }
        }
        if changed {
            self.paint();
        }
        changed
    }

    /// Paths and press location of an icon drag that should start a Wayland
    /// drag-and-drop session.
    pub fn take_dnd_request(&mut self) -> Option<(Vec<PathBuf>, (f32, f32))> {
        if !self.pending_dnd {
            return None;
        }
        self.pending_dnd = false;
        let drag = self.drag.as_ref()?;
        if !drag.moved {
            return None;
        }
        let paths = self.dragged_paths();
        if paths.is_empty() {
            None
        } else {
            Some((paths, drag.start))
        }
    }

    /// Open the menu at `menu_place`: beside its item if asked, else at its point.
    fn show_menu(&mut self, items: Vec<ui_menu::Item<MenuAction>>, beside: bool) {
        let screen = (self.size.0 as f32, self.size.1 as f32);
        match self.menu_place {
            (Some(item), _) if beside => self.menu.open_beside(item, items, screen, &self.fonts),
            (_, (x, y)) => self.menu.open(x, y, items, screen, &self.fonts),
        }
    }

    /// The "Open with" menu takes the place of the file's menu.
    fn show_open_with(&mut self) {
        let Some((path, apps, always)) = &self.open_with else { return };
        let mut items: Vec<_> = apps
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, app)| ui_menu::Item::new(app.name.clone(), Symbol::Grid, MenuAction::OpenApp(i)))
            .collect();
        if items.is_empty() {
            let mut none = ui_menu::Item::new(tr("没有可用的应用"), Symbol::Info, MenuAction::AlwaysUse);
            none.enabled = false;
            items.push(none);
        } else {
            let mut item = ui_menu::Item::new(tr("始终使用此应用打开"), Symbol::Pin, MenuAction::AlwaysUse);
            item.checked = *always;
            items.push(item);
        }
        let target = path.clone();
        self.show_menu(items, true);
        self.menu_target = Some(target);
    }

    fn open_menu(&mut self, x: f32, y: f32, target: Option<PathBuf>) {
        let item = target.as_ref().and_then(|t| self.items.iter().position(|p| p == t)).map(|i| {
            let (cx, cy) = self.cell_xy(i);
            RectF::new(cx, cy, CELL.0, CELL.1)
        });
        self.menu_place = (item, (x, y));
        use MenuAction as A;
        let mut items = Vec::new();
        if target.as_ref() == Some(&self.trash) {
            items.extend([A::Open, A::EmptyTrash]);
        } else if target.is_some() {
            items.push(A::Open);
            if target.as_ref().is_some_and(|p| p.is_file()) {
                items.push(A::OpenWith);
            }
            items.extend([A::Cut, A::Copy, A::Rename, A::Trash, A::CreateShortcut]);
        } else {
            items.extend([A::NewFolder, A::NewFile, A::Paste, A::Refresh]);
        }
        let items = items
            .into_iter()
            .map(|action| {
                let (icon, shortcut) = menu_meta(action);
                let mut item = ui_menu::Item::new(menu_label(action), icon, action);
                item.shortcut = shortcut.map(Into::into);
                item.enabled = match action {
                    A::Paste => !self.clipboard.is_empty(),
                    A::EmptyTrash => self.trash_full,
                    _ => true,
                };
                item
            })
            .collect();
        self.show_menu(items, false);
        self.menu_target = target;
    }

    fn run_menu(&mut self, action: MenuAction, target: Option<PathBuf>) {
        if let MenuAction::Remote(index) = action {
            self.answer(&index.to_string());
            return;
        }
        match action {
            MenuAction::OpenApp(index) => {
                if let Some((path, apps, always)) = self.open_with.take() {
                    if let Some(app) = apps.get(index) {
                        if always {
                            jiuxiao_core::open_with::set_default(app, &path);
                        }
                        let mut command = jiuxiao_core::open_with::command(app, &path);
                        if !self.socket.is_empty() {
                            command.env("WAYLAND_DISPLAY", &self.socket);
                        }
                        if let Ok(mut child) = command.spawn() {
                            std::thread::spawn(move || {
                                let _ = child.wait();
                            });
                        }
                    }
                }
                return;
            }
            MenuAction::AlwaysUse => {
                if let Some((_, _, always)) = self.open_with.as_mut() {
                    *always = !*always;
                }
                self.show_open_with();
                return;
            }
            _ => {}
        }
        use MenuAction as A;
        let picked: Vec<PathBuf> = match target {
            Some(target) => {
                if let Some(index) = self.items.iter().position(|p| p == &target) {
                    if self.selected.contains(&index) {
                        self.selected_paths().into_iter().collect()
                    } else {
                        vec![target]
                    }
                } else {
                    vec![target]
                }
            }
            None => Vec::new(),
        };
        let picked: Vec<PathBuf> = picked
            .into_iter()
            .filter(|p| action == A::Open || *p != self.trash)
            .collect();
        match action {
            MenuAction::Remote(_) => {}
            A::OpenWith => {
                // The chooser is its own popup window, not a submenu.
                if let Some(path) = picked.first() {
                    if let Ok(mut child) = self.tool("jiuxiao-viewer").arg("--open-with").arg(path).spawn() {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                }
            }
            A::OpenApp(_) | A::AlwaysUse => {}
            A::Open => {
                for path in &picked {
                    self.open_path(path);
                }
            }
            A::CreateShortcut => {
                for path in &picked {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let label = match current_language() {
                        Language::Vietnamese => format!("Lối tắt - {name}"),
                        Language::English => format!("Shortcut - {name}"),
                        _ => format!("快捷方式 - {name}"),
                    };
                    let link = free_path(&self.dir, &label);
                    let _ = std::os::unix::fs::symlink(path, link);
                }
                self.refresh();
            }
            A::Cut | A::Copy => {
                if !picked.is_empty() {
                    self.clipboard = picked;
                    self.clipboard_cut = action == A::Cut;
                }
            }
            A::Paste => {
                self.paste();
            }
            A::Rename => {
                if let Some(path) = picked.first().cloned() {
                    self.begin_rename_path(path);
                }
            }
            A::Trash => {
                if !picked.is_empty() {
                    self.trash_paths(&picked);
                }
            }
            // Cancel has the focus, so a stray Enter deletes nothing.
            A::EmptyTrash => self.confirm_empty = Some(false),
            A::NewFolder => {
                let _ = fs::create_dir(free_path(&self.dir, tr("新建文件夹")));
                self.refresh();
            }
            A::NewFile => {
                let _ = fs::File::create_new(free_path(&self.dir, tr("新建文本文档")));
                self.refresh();
            }
            A::Refresh => self.refresh(),
        }
    }

    /// A program shipped next to the compositor (else from PATH), on our display.
    fn tool(&self, program: &str) -> Command {
        let sibling = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(program)));
        let mut command = Command::new(sibling.filter(|p| p.is_file()).unwrap_or_else(|| program.into()));
        if !self.socket.is_empty() {
            command.env("WAYLAND_DISPLAY", &self.socket);
        }
        command
    }

    fn note_launch(&self, id: &str, pid: u32) {
        self.launched.borrow_mut().push((id.to_string(), pid));
    }

    pub fn take_launched(&mut self) -> Vec<(String, u32)> {
        std::mem::take(self.launched.get_mut())
    }

    fn open_path(&self, path: &Path) {
        let desktop_entry = path.extension().is_some_and(|e| e == "desktop");
        let is_trash = path == self.trash;
        if is_trash || path.is_dir() {
            let argument: &std::ffi::OsStr = if is_trash { "trash:///".as_ref() } else { path.as_os_str() };
            match self.tool("jiuxiao-file-manager").arg(argument).spawn() {
                Ok(mut child) => {
                    self.note_launch("org.jiuxiao.files.desktop", child.id());
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                    return;
                }
                Err(error) => tracing::warn!(%error, "cannot start jiuxiao-file-manager"),
            }
        }
        let mut command = if desktop_entry {
            let mut command = self.tool("gio");
            command.arg("launch");
            command
        } else {
            let mut command = self.tool("jiuxiao-viewer");
            command.arg("--open");
            command
        };
        command.arg(path);
        if let Ok(mut child) = command.spawn() {
            // The viewer's window is matched by process, whatever its app ID.
            let id = if desktop_entry {
                path.file_name().and_then(|name| name.to_str())
            } else {
                Some("org.jiuxiao.viewer.desktop")
            };
            if let Some(id) = id {
                self.note_launch(id, child.id());
            }
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }

    fn trash_paths(&mut self, paths: &[PathBuf]) {
        let _ = Command::new("gio").arg("trash").args(paths).status();
        self.refresh();
    }

    pub fn open_selection(&mut self) {
        for path in self.selected_paths() {
            self.open_path(&path);
        }
    }

    pub fn select_all(&mut self) {
        self.selected = (0..self.items.len()).collect();
        self.paint();
    }

    pub fn copy_selection(&mut self, cut: bool) -> bool {
        let picked = self.file_paths();
        if picked.is_empty() {
            return false;
        }
        self.clipboard = picked;
        self.clipboard_cut = cut;
        true
    }

    pub fn paste(&mut self) -> bool {
        if self.clipboard.is_empty() {
            return false;
        }
        let cut = self.clipboard_cut;
        let sources = self.clipboard.clone();
        copy_into_dir(&self.dir, &sources, cut);
        if cut {
            self.clipboard.clear();
        }
        self.refresh();
        true
    }

    pub fn trash_selection(&mut self) -> bool {
        let picked = self.file_paths();
        if picked.is_empty() {
            return false;
        }
        self.trash_paths(&picked);
        true
    }

    pub fn begin_rename(&mut self) -> bool {
        if self.rename.is_some() {
            return false;
        }
        let Some(path) = self.file_paths().into_iter().next() else {
            return false;
        };
        self.begin_rename_path(path);
        true
    }

    fn begin_rename_path(&mut self, path: PathBuf) {
        if path == self.trash {
            return;
        }
        let text = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let cursor = text.len();
        self.rename = Some(RenameState {
            path,
            text,
            cursor,
            select_all: true,
        });
        self.menu.close();
        self.paint();
    }

    /// Handle a key press while the inline rename editor is open.
    pub fn rename_key(&mut self, raw: u32, text: Option<char>) -> bool {
        let Some(rename) = self.rename.as_mut() else {
            return false;
        };
        let mut commit = false;
        let mut cancel = false;
        match raw {
            raw if raw == xkb::KEY_Return || raw == xkb::KEY_KP_Enter => commit = true,
            raw if raw == xkb::KEY_Escape => {
                cancel = true;
            }
            raw if raw == xkb::KEY_BackSpace => {
                if rename.select_all {
                    rename.text.clear();
                    rename.cursor = 0;
                    rename.select_all = false;
                } else if rename.cursor > 0 {
                    let at = prev_boundary(&rename.text, rename.cursor);
                    rename.text.remove(at);
                    rename.cursor = at;
                }
            }
            raw if raw == xkb::KEY_Delete => {
                if rename.select_all {
                    rename.text.clear();
                    rename.cursor = 0;
                    rename.select_all = false;
                } else if rename.cursor < rename.text.len() {
                    rename.text.remove(rename.cursor);
                }
            }
            raw if raw == xkb::KEY_Left => {
                rename.select_all = false;
                rename.cursor = prev_boundary(&rename.text, rename.cursor);
            }
            raw if raw == xkb::KEY_Right => {
                rename.select_all = false;
                rename.cursor = next_boundary(&rename.text, rename.cursor);
            }
            raw if raw == xkb::KEY_Home => {
                rename.select_all = false;
                rename.cursor = 0;
            }
            raw if raw == xkb::KEY_End => {
                rename.select_all = false;
                rename.cursor = rename.text.len();
            }
            _ => {
                if let Some(ch) = text.filter(|c| !c.is_control()) {
                    if rename.select_all {
                        rename.text.clear();
                        rename.cursor = 0;
                        rename.select_all = false;
                    }
                    rename.text.insert(rename.cursor, ch);
                    rename.cursor += ch.len_utf8();
                }
            }
        }
        if cancel {
            self.rename = None;
            self.paint();
        } else if commit {
            self.commit_rename();
        } else {
            self.paint();
        }
        true
    }

    fn commit_rename(&mut self) {
        let Some(mut rename) = self.rename.take() else { return };
        let name = rename.text.clone();
        let old_name = rename.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let invalid = name.trim().is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\0');
        let new_path = self.dir.join(&name);
        if invalid || name == old_name || new_path.symlink_metadata().is_ok() {
            rename.select_all = false;
            self.rename = Some(rename);
            self.paint();
            return;
        }
        if fs::rename(&rename.path, &new_path).is_err() {
            self.rename = Some(rename);
            self.paint();
            return;
        }
        if let Some(cell) = self.positions.remove(&old_name) {
            self.positions.insert(name.clone(), cell);
        }
        for path in &mut self.clipboard {
            if path == &rename.path {
                *path = new_path.clone();
            }
        }
        self.stamp = None;
        let (width, height) = self.size;
        // Layout must see the renamed entry in `positions`; the old key was
        // moved above.
        self.sync(width, height);
        if let Some(index) = self.items.iter().position(|p| p == &new_path) {
            self.selected = BTreeSet::from([index]);
        }
        self.save_positions();
        self.paint();
    }

    /// Icon of one file, and its name when `named`, in the cell whose top-left
    /// corner is `(x, y)`.
    fn draw_item(&mut self, pix: &mut Pixmap, path: &Path, x: f32, y: f32, named: bool) {
        let white = Color::WHITE;
        let blue = |a| Color::from_rgba8(10, 110, 255, a);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut label = name.clone();
        if path == self.trash {
            label = desktop_text("回收站", "Thùng rác", "Trash").into();
            if let Some(icon) = &self.trash_icons[usize::from(self.trash_full)] {
                pix.draw_pixmap(x as i32 + 20, y as i32 + 10, icon.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
        } else if path.extension().is_some_and(|e| e == "desktop") {
            let text = fs::read_to_string(path).unwrap_or_default();
            let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string);
            label = field("Name=").unwrap_or(name);
            let icon = self.icons.get(field("Icon=").as_deref(), &label, 48, &self.fonts);
            pix.draw_pixmap(
                x as i32 + 24,
                y as i32 + 12,
                icon.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        } else if let Some(thumb) = self.thumbs.get(path).and_then(|(_, thumb)| thumb.as_ref()) {
            let (w, h) = (thumb.width() as f32, thumb.height() as f32);
            pix.draw_pixmap(
                (x + 48.0 - w * 0.5).round() as i32,
                (y + 39.0 - h * 0.5).round() as i32,
                thumb.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        } else {
            let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
            let symbol = if path.is_dir() {
                Symbol::FolderFill
            } else {
                match ext.to_str().unwrap_or("") {
                    "png" | "jpg" | "jpeg" | "webp" | "svg" | "gif" | "bmp" => Symbol::Picture,
                    "mp4" | "mkv" | "webm" | "mov" | "avi" => Symbol::Video,
                    "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" => Symbol::Music,
                    _ => Symbol::Document,
                }
            };
            let color = if path.is_dir() {
                Color::from_rgba8(240, 180, 50, 255)
            } else {
                white
            };
            for (dx, dy) in OUTLINE {
                symbols::draw(pix, symbol, x + 48.0 + dx, y + 38.0 + dy, 46.0, Color::from_rgba8(0, 0, 0, 40), &self.fonts);
            }
            symbols::draw(pix, symbol, x + 48.0, y + 38.0, 46.0, color, &self.fonts);
        }
        if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
            paint::fill_circle(pix, x + 28.0, y + 58.0, 7.0, blue(255));
        }
        if !named {
            return;
        }
        let label = self.fonts.fit(FontWeight::Medium, &label, 12.0, CELL.0 - 8.0);
        // A light dark outline keeps white names readable on white wallpapers.
        let edge = Color::from_rgba8(0, 0, 0, 90);
        let passes = OUTLINE
            .iter()
            .map(|&offset| (offset, edge))
            .chain([((0.0, 1.5), edge), ((0.0, 0.0), white)]);
        for ((dx, dy), color) in passes {
            self.fonts.draw_centered(
                pix,
                FontWeight::Medium,
                &label,
                x + 48.0 + dx,
                y + 82.0 + dy,
                12.0,
                color,
                TextAlign::Center,
            );
        }
    }

    fn paint(&mut self) {
        if !self.menu.is_open() {
            self.answer("-");
        }
        let Some(mut pix) = Pixmap::new(self.size.0.max(1) as u32, self.size.1.max(1) as u32) else {
            return;
        };
        let blue = |a| Color::from_rgba8(10, 110, 255, a);
        for i in 0..self.items.len() {
            let path = self.items[i].clone();
            let (x, y) = self.cell_xy(i);
            if !self.selected.contains(&i) && self.hover == Some(i) {
                paint::fill_rounded_rect(&mut pix, x + 2.0, y + 2.0, CELL.0 - 4.0, CELL.1 - 4.0, 8.0, Color::from_rgba8(255, 255, 255, 40));
            }
            if self.selected.contains(&i) {
                paint::fill_rounded_rect(&mut pix, x + 2.0, y + 2.0, CELL.0 - 4.0, CELL.1 - 4.0, 8.0, blue(90));
            }
            self.draw_item(&mut pix, &path, x, y, true);
        }
        if let Some(band) = &self.band {
            let (x, y) = (band.start.0.min(band.end.0), band.start.1.min(band.end.1));
            let w = (band.start.0 - band.end.0).abs().max(1.0);
            let h = (band.start.1 - band.end.1).abs().max(1.0);
            paint::fill_rounded_rect(&mut pix, x, y, w, h, 2.0, blue(60));
            for (x1, y1, x2, y2) in [(x, y, x + w, y), (x, y + h, x + w, y + h), (x, y, x, y + h), (x + w, y, x + w, y + h)] {
                paint::draw_line(&mut pix, x1, y1, x2, y2, blue(180), 1.0);
            }
        }
        if let Some(rename) = &self.rename {
            if let Some(index) = self.items.iter().position(|p| p == &rename.path) {
                let (cx, cy) = self.cell_xy(index);
                let (bx, by, bw, bh) = (cx - 8.0, cy + 64.0, CELL.0 + 16.0, 30.0);
                paint::fill_rounded_rect(&mut pix, bx, by, bw, bh, 7.0, Color::from_rgba8(252, 252, 252, 255));
                let accent = blue(255);
                paint::draw_line(&mut pix, bx + 2.0, by, bx + bw - 2.0, by, accent, 1.5);
                paint::draw_line(&mut pix, bx + 2.0, by + bh, bx + bw - 2.0, by + bh, accent, 1.5);
                paint::draw_line(&mut pix, bx, by + 2.0, bx, by + bh - 2.0, accent, 1.5);
                paint::draw_line(&mut pix, bx + bw, by + 2.0, bx + bw, by + bh - 2.0, accent, 1.5);
                let ink = Color::from_rgba8(20, 24, 32, 255);
                let (tx, ty) = (bx + 8.0, by + bh * 0.5);
                let text_width = self.fonts.measure(FontWeight::Medium, &rename.text, 12.5);
                if rename.select_all && !rename.text.is_empty() {
                    paint::fill_rounded_rect(&mut pix, tx - 2.0, ty - 9.0, text_width + 4.0, 18.0, 4.0, blue(70));
                }
                self.fonts.draw_centered(&mut pix, FontWeight::Medium, &rename.text, tx, ty, 12.5, ink, TextAlign::Left);
                if !rename.select_all {
                    let before = &rename.text[..rename.cursor.min(rename.text.len())];
                    let caret = self.fonts.measure(FontWeight::Medium, before, 12.5);
                    paint::draw_line(&mut pix, tx + caret, by + 6.0, tx + caret, by + bh - 6.0, accent, 1.5);
                }
            }
        }
        self.menu_buffer = None;
        if self.menu.is_open() {
            if let Some(mut top) = Pixmap::new(pix.width(), pix.height()) {
                self.menu.draw(&mut top, self.dark, &self.fonts);
                self.menu_buffer = Some(top);
            }
        }
        if let Some(focus) = self.confirm_empty {
            if let Some(mut top) = Pixmap::new(pix.width(), pix.height()) {
                let theme = ChromeTheme::for_mode(self.dark);
                dialog::draw(&mut top, &empty_trash_dialog(), Some(focus), &theme, &self.fonts);
                self.menu_buffer = Some(top);
            }
        }
        self.buffer = Some(pix);
    }
}

fn menu_meta(action: MenuAction) -> (Symbol, Option<&'static str>) {
    use MenuAction as A;
    match action {
        MenuAction::Remote(_) => (Symbol::Document, None),
        A::OpenApp(_) => (Symbol::Grid, None),
        A::AlwaysUse => (Symbol::Pin, None),
        A::Open => (Symbol::FolderFill, Some("Enter")),
        A::OpenWith => (Symbol::Grid, None),
        A::CreateShortcut => (Symbol::Pin, None),
        A::Cut => (Symbol::Scissors, Some("Ctrl+X")),
        A::Copy => (Symbol::Copy, Some("Ctrl+C")),
        A::Paste => (Symbol::Paste, Some("Ctrl+V")),
        A::Rename => (Symbol::Rename, Some("F2")),
        A::Trash => (Symbol::Delete, Some("Del")),
        A::EmptyTrash => (Symbol::Delete, None),
        A::NewFolder => (Symbol::Folder, None),
        A::NewFile => (Symbol::Document, None),
        A::Refresh => (Symbol::Refresh, Some("F5")),
    }
}

fn menu_label(action: MenuAction) -> &'static str {
    match action {
        MenuAction::Remote(_) | MenuAction::OpenApp(_) | MenuAction::AlwaysUse => "",
        MenuAction::Open => tr("打开"),
        MenuAction::OpenWith => tr("打开方式"),
        MenuAction::CreateShortcut => desktop_text("创建快捷方式", "Tạo lối tắt", "Create shortcut"),
        MenuAction::Cut => tr("剪切"),
        MenuAction::Copy => tr("复制"),
        MenuAction::Paste => tr("粘贴"),
        MenuAction::Rename => tr("重命名"),
        MenuAction::Trash => desktop_text("移至回收站", "Chuyển vào Thùng rác", "Move to Trash"),
        MenuAction::EmptyTrash => tr("清空回收站"),
        MenuAction::NewFolder => tr("新建文件夹"),
        MenuAction::NewFile => tr("新建文本文档"),
        MenuAction::Refresh => tr("刷新"),
    }
}

/// Desktop-only strings that are not part of the shared core table.
pub(crate) fn desktop_text(zh: &'static str, vi: &'static str, en: &'static str) -> &'static str {
    match current_language() {
        Language::Vietnamese => vi,
        Language::English => en,
        _ => zh,
    }
}

fn is_image_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

fn load_thumbnail(path: &Path) -> Option<Pixmap> {
    premultiplied(image::open(path).ok()?.thumbnail(56, 52).into_rgba8())
}

fn load_trash_icon(bytes: &[u8]) -> Option<Pixmap> {
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    premultiplied(image::imageops::resize(&image, 56, 56, image::imageops::FilterType::Lanczos3))
}

fn premultiplied(image: image::RgbaImage) -> Option<Pixmap> {
    let (width, height) = image.dimensions();
    let mut data = image.into_raw();
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, jiuxiao_gfx::IntSize::from_wh(width, height)?)
}

const OUTLINE: [(f32, f32); 8] = [
    (-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0),
    (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0),
];

fn trash_root(home: &Path) -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("Trash")
}

fn is_trash_shortcut(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "desktop")
        && fs::read_to_string(path).is_ok_and(|text| text.contains("trash:///"))
}

fn empty_trash_dialog() -> dialog::Confirm<'static> {
    dialog::Confirm {
        title: tr("清空回收站"),
        body: tr("回收站中的项目将被永久删除，无法恢复。"),
        cancel: tr("取消"),
        confirm: tr("永久删除"),
        destructive: true,
    }
}

/// Delete what is in the Trash. Links are removed, never followed.
fn empty_trash_in(root: &Path) {
    for part in ["files", "info"] {
        for entry in fs::read_dir(root.join(part)).into_iter().flatten().flatten() {
            let _ = remove_path(&entry.path());
        }
    }
}

fn prev_boundary(text: &str, at: usize) -> usize {
    let mut index = at.min(text.len());
    while index > 0 {
        index -= 1;
        if text.is_char_boundary(index) {
            return index;
        }
    }
    0
}

fn next_boundary(text: &str, at: usize) -> usize {
    let mut index = (at + 1).min(text.len());
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("jiuxiao")
}

fn load_positions() -> HashMap<String, (usize, usize)> {
    let mut positions = HashMap::new();
    let Ok(text) = fs::read_to_string(config_dir().join("desktop-positions")) else {
        return positions;
    };
    for line in text.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(col), Some(row), Some(name)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        if let (Ok(col), Ok(row)) = (col.parse::<usize>(), row.parse::<usize>()) {
            if !name.is_empty() {
                positions.insert(name.to_owned(), (col, row));
            }
        }
    }
    positions
}

fn save_positions_file(positions: &HashMap<String, (usize, usize)>) {
    let dir = config_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut names: Vec<&String> = positions.keys().collect();
    names.sort();
    let text: String = names
        .into_iter()
        .map(|name| format!("{}\t{}\t{}\n", positions[name].0, positions[name].1, name))
        .collect();
    let _ = fs::write(dir.join("desktop-positions"), text);
}

/// A unique path inside `dir`, keeping the extension of files such as
/// `photo.jpg` (`photo (2).jpg`).
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if candidate.symlink_metadata().is_err() {
        return candidate;
    }
    let parsed = Path::new(name);
    let (stem, extension) = (parsed.file_stem().map(|s| s.to_string_lossy().into_owned()), parsed.extension().map(|e| e.to_string_lossy().into_owned()));
    let stem = stem.unwrap_or_else(|| name.to_owned());
    for number in 2usize.. {
        let next = match &extension {
            Some(extension) => format!("{stem} ({number}).{extension}"),
            None => format!("{stem} ({number})"),
        };
        let candidate = dir.join(next);
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    unreachable!()
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(source)?;
    if meta.file_type().is_symlink() {
        let link = fs::read_link(source)?;
        std::os::unix::fs::symlink(link, target)?;
    } else if meta.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else {
        fs::copy(source, target)?;
    }
    Ok(())
}

fn remove_path(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn move_path(source: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            copy_tree(source, target)?;
            remove_path(source)
        }
        Err(error) => Err(error),
    }
}

/// Copy or move `sources` into `dir`, skipping entries that are already there
/// for a move and refusing to put a folder inside itself or its descendants.
pub fn copy_into_dir(dir: &Path, sources: &[PathBuf], cut: bool) -> Vec<PathBuf> {
    let mut copied = Vec::new();
    for source in sources {
        if source.symlink_metadata().is_err() {
            continue;
        }
        if cut && source.parent() == Some(dir) {
            continue;
        }
        if dir.starts_with(source) {
            continue;
        }
        let Some(name) = source.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let target = free_path(dir, &name);
        let result = if cut {
            move_path(source, &target)
        } else {
            copy_tree(source, &target)
        };
        if result.is_ok() {
            copied.push(target);
        }
    }
    copied
}

/// URI-list payload for `text/uri-list` drag-and-drop.
pub fn uri_list(paths: &[PathBuf]) -> String {
    paths.iter().map(|path| format!("{}\r\n", file_uri(path))).collect()
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                decoded.push(byte);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    decoded
}

/// Parse the file URIs an external drag producer wrote to `text/uri-list`.
pub fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line == "cut" {
            continue;
        }
        let Some(rest) = line.strip_prefix("file://") else {
            continue;
        };
        let Some(slash) = rest.find('/') else {
            continue;
        };
        let path = &rest[slash..];
        paths.push(PathBuf::from(OsString::from_vec(percent_decode(path))));
    }
    paths
}

/// The File Manager writes the paths of its outgoing drag here because a
/// cancelled Wayland data source can no longer be asked for data once the
/// pointer is released over the compositor's own desktop.
fn client_drag_file() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("jiuxiao-file-drag")
}

/// Read and remove the File Manager's drag manifest, if present.
pub fn take_client_drag() -> Vec<PathBuf> {
    let file = client_drag_file();
    let text = fs::read_to_string(&file).ok();
    let _ = fs::remove_file(&file);
    text.map(|text| parse_uri_list(&text)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jx-desktop-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unique_paths_keep_extensions() {
        let dir = temp_dir("unique");
        fs::write(dir.join("photo.jpg"), b"a").unwrap();
        fs::create_dir(dir.join("Photos")).unwrap();
        assert_eq!(free_path(&dir, "photo.jpg"), dir.join("photo (2).jpg"));
        assert_eq!(free_path(&dir, "Photos"), dir.join("Photos (2)"));
        assert_eq!(free_path(&dir, "new.txt"), dir.join("new.txt"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn copy_and_move_into_desktop() {
        let source = temp_dir("source");
        let target = temp_dir("target");
        fs::create_dir(source.join("album")).unwrap();
        fs::write(source.join("album/a.txt"), b"hello").unwrap();
        let copied = copy_into_dir(&target, &[source.join("album")], false);
        assert_eq!(copied, vec![target.join("album")]);
        assert_eq!(fs::read(target.join("album/a.txt")).unwrap(), b"hello");
        let moved = copy_into_dir(&target, &[source.join("album")], true);
        assert_eq!(moved, vec![target.join("album (2)")]);
        assert!(!source.join("album").exists());
        assert_eq!(fs::read(target.join("album (2)/a.txt")).unwrap(), b"hello");
        let _ = fs::remove_dir_all(source);
        let _ = fs::remove_dir_all(target);
    }

    #[test]
    fn uri_list_round_trips() {
        let path = PathBuf::from("/home/arch/Desktop/ảnh chụp màn hình 1.png");
        let uri = file_uri(&path);
        assert_eq!(uri, "file:///home/arch/Desktop/%E1%BA%A3nh%20ch%E1%BB%A5p%20m%C3%A0n%20h%C3%ACnh%201.png");
        assert_eq!(parse_uri_list(&uri_list(&[path.clone()])), vec![path]);
    }

    #[test]
    fn icons_can_change_cells_without_colliding() {
        let config = temp_dir("config");
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", &config);
        let mut desktop = Desktop::new();
        desktop.size = (1280, 720);
        desktop.items = vec![PathBuf::from("/a.png"), PathBuf::from("/b.png")];
        desktop.layout();
        let first = desktop.cells[0];
        let second = desktop.cells[1];
        assert_ne!(first, second);
        desktop.reposition_icon(0, (8.0 + second.0 as f32 * CELL.0 + 10.0, 8.0 + second.1 as f32 * CELL.1 + 10.0));
        assert_eq!(desktop.cells[0], second);
        assert_eq!(desktop.cells[1], first);
        match previous {
            Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
        let _ = fs::remove_dir_all(config);
    }
}
