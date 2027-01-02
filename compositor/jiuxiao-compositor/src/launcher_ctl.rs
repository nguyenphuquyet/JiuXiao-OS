//! Launchpad interaction: long press, drag and drop, folders, context menu and
//! the persisted layout.

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use jiuxiao_core::{
    ime::ImeConfig,
    vietnamese,
    i18n::{tr, trf},
    launcher_layout::{default_layout_path, Item, LauncherLayout, MAX_NAME},
};
use jiuxiao_ui::{
    controls::menu::{ContextMenu, Item as MenuItem, Outcome},
    folder_grid,
    symbols::Symbol,
    FolderView, LauncherCmd, ShellAction,
};
use smithay::input::keyboard::keysyms as xkb;
use tracing::warn;

use crate::shell::ShellHost;

const LONG_PRESS: Duration = Duration::from_millis(500);
/// Hover time before a drag turns the page or leaves a folder.
const DWELL: Duration = Duration::from_millis(600);
const ANIMATION: f32 = 0.18;
const DRAG_DISTANCE: f64 = 8.0;

struct Press {
    key: String,
    x: f64,
    y: f64,
    at: Instant,
    /// The long press fired or the pointer moved, so release must not launch.
    held: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Dwell {
    Page(i32),
    LeaveFolder,
}

pub struct LauncherCtl {
    layout: LauncherLayout,
    path: PathBuf,
    press: Option<Press>,
    dwell: Option<(Dwell, Instant)>,
    folder_opened: Option<Instant>,
    /// Modification times of the application directories at the last scan.
    pub(crate) stamps: Vec<Option<SystemTime>>,
}

impl LauncherCtl {
    pub fn load() -> Self {
        let path = default_layout_path();
        Self {
            layout: LauncherLayout::load(&path),
            path,
            press: None,
            dwell: None,
            folder_opened: None,
            stamps: Vec::new(),
        }
    }

    fn save(&self) {
        if let Err(error) = self.layout.save(&self.path) {
            warn!(%error, path = %self.path.display(), "could not save launcher layout");
        }
    }
}

impl ShellHost {
    /// Copy the saved arrangement into the snapshot.
    pub(crate) fn publish_layout(&mut self) {
        let installed = self.installed_ids();
        self.launcher_ctl.layout.sync(&installed);
        let items = &self.launcher_ctl.layout.items;
        let view = &mut self.snapshot.launcher;
        view.root_order = items.iter().map(|item| item.key().to_string()).collect();
        view.folders = items
            .iter()
            .filter_map(|item| match item {
                Item::Folder { id, name, apps } => Some(FolderView {
                    id: id.clone(),
                    name: name.clone(),
                    apps: apps.clone(),
                }),
                Item::App { .. } | Item::Break { .. } => None,
            })
            .collect();
        // A folder emptied by the last change closes itself.
        if view
            .open_folder
            .as_ref()
            .is_some_and(|open| !view.folders.iter().any(|f| &f.id == open))
        {
            view.open_folder = None;
            view.rename = None;
        }
    }

    /// Keys on screen when not searching: the open folder or the main grid.
    pub(crate) fn visible_keys(&self) -> Vec<String> {
        let view = &self.snapshot.launcher;
        match view.open_folder.as_ref() {
            Some(open) => view
                .folders
                .iter()
                .find(|f| &f.id == open)
                .map(|f| f.apps.clone())
                .unwrap_or_default(),
            None => view.root_order.clone(),
        }
    }

    pub(crate) fn per_page(&self) -> usize {
        if self.snapshot.launcher.open_folder.is_some() {
            let (width, height) = self.screen_size();
            folder_grid(width, height, self.visible_keys().len()).1.page_size().max(1)
        } else {
            self.launcher_grid().page_size().max(1)
        }
    }

    fn screen_size(&self) -> (i32, i32) {
        self.buffers.as_ref().map_or((1280, 800), |b| (b.width, b.height))
    }

    pub(crate) fn reset_launcher_state(&mut self) {
        self.launcher_ctl.press = None;
        self.launcher_ctl.dwell = None;
        self.launcher_ctl.folder_opened = None;
        let view = &mut self.snapshot.launcher;
        view.open_folder = None;
        view.root_page = 0;
        view.edit_mode = false;
        view.drag = None;
        view.drop_target = None;
        view.rename = None;
        view.menu.close();
        view.folder_progress = 1.0;
    }

    /// Republish after a layout change, staying on the current page.
    fn layout_changed(&mut self) {
        self.launcher_ctl.save();
        self.refresh_keeping_page();
    }

    fn refresh_keeping_page(&mut self) {
        let page = self.snapshot.launcher.page;
        self.recompute_results();
        self.snapshot.launcher.page = page.min(self.launcher_pages().len() - 1);
        self.snapshot.launcher.selected = self.page_start(self.snapshot.launcher.page);
    }

    pub fn open_folder(&mut self, id: &str) {
        let view = &mut self.snapshot.launcher;
        if !view.folders.iter().any(|f| f.id == id) {
            return;
        }
        view.root_page = view.page;
        view.query.clear();
        view.open_folder = Some(id.into());
        view.folder_progress = if self.snapshot.reduce_motion { 1.0 } else { 0.0 };
        self.launcher_ctl.folder_opened = Some(Instant::now());
        self.recompute_results();
    }

    pub fn close_folder(&mut self) {
        self.commit_rename();
        let page = self.snapshot.launcher.root_page;
        if self.snapshot.launcher.open_folder.take().is_some() {
            self.recompute_results();
            self.snapshot.launcher.page = page;
            self.snapshot.launcher.selected = self.page_start(page);
        }
    }

    pub fn start_rename(&mut self, id: &str) {
        if self.snapshot.launcher.open_folder.as_deref() != Some(id) {
            self.open_folder(id);
        }
        let view = &mut self.snapshot.launcher;
        view.rename = view.folders.iter().find(|f| f.id == id).map(|f| f.name.clone());
        self.invalidate();
    }

    fn commit_rename(&mut self) {
        let view = &mut self.snapshot.launcher;
        if let (Some(name), Some(folder)) = (view.rename.take(), view.open_folder.clone()) {
            if self.launcher_ctl.layout.rename(&folder, &name) {
                self.launcher_ctl.save();
                self.publish_layout();
            }
            self.invalidate();
        }
    }

    pub fn delete_folder(&mut self, id: &str) {
        if self.launcher_ctl.layout.delete_folder(id) {
            self.snapshot.launcher.rename = None;
            self.layout_changed();
        }
    }

    pub fn launcher_done(&mut self) {
        self.commit_rename();
        self.snapshot.launcher.edit_mode = false;
        self.invalidate();
    }

    pub fn launcher_pressed(&self) -> bool {
        self.launcher_ctl.press.is_some()
    }

    /// Timers that need frame-rate ticks.
    pub fn launcher_busy(&self) -> bool {
        self.snapshot.launcher.open
            && (self.launcher_ctl.press.is_some() || self.launcher_ctl.folder_opened.is_some())
    }

    pub fn launcher_press(&mut self, x: f64, y: f64) -> Option<ShellAction> {
        if self.snapshot.launcher.menu.is_open() {
            let outcome = self.snapshot.launcher.menu.press(x as f32, y as f32);
            self.invalidate();
            return match outcome {
                Outcome::Chosen(cmd) => self.run_launcher_cmd(cmd),
                _ => None,
            };
        }
        let action = self.hit_test(x, y);
        if !matches!(action, Some(ShellAction::RenameFolder(_))) {
            self.commit_rename();
        }
        match action {
            Some(ShellAction::LaunchApp(key) | ShellAction::OpenFolder(key)) => {
                self.launcher_ctl.press =
                    Some(Press { key, x, y, at: Instant::now(), held: false });
                None
            }
            // The background steps back one level at a time.
            Some(ShellAction::CloseOverlay) if self.snapshot.launcher.open_folder.is_some() => {
                self.close_folder();
                None
            }
            Some(ShellAction::CloseOverlay) if self.snapshot.launcher.edit_mode => {
                self.launcher_done();
                None
            }
            other => other,
        }
    }

    pub fn launcher_motion(&mut self, x: f64, y: f64) {
        if !self.snapshot.launcher.open {
            self.launcher_ctl.press = None;
            return;
        }
        if self.snapshot.launcher.menu.motion(x as f32, y as f32) {
            self.invalidate();
        }
        let Some(press) = self.launcher_ctl.press.as_mut() else {
            return;
        };
        if self.snapshot.launcher.drag.is_none() {
            if (x - press.x).hypot(y - press.y) < DRAG_DISTANCE {
                return;
            }
            press.held = true;
            // Search results have a ranking, not a user order.
            if !self.snapshot.launcher.query.is_empty() {
                return;
            }
            self.snapshot.launcher.edit_mode = true;
        }
        let key = press.key.clone();
        let target = match self.hit_test(x, y) {
            Some(ShellAction::LaunchApp(t) | ShellAction::OpenFolder(t)) if t != key => Some(t),
            _ => None,
        };
        let (width, height) = self.screen_size();
        let view = &mut self.snapshot.launcher;
        view.drag = Some((key, x as f32, y as f32));
        view.drop_target = target;
        let dwell = if view.open_folder.is_some() {
            let (panel, _) = folder_grid(width, height, 12);
            let outside = (x as f32) < panel.x || (x as f32) > panel.right()
                || (y as f32) < panel.y || (y as f32) > panel.bottom();
            outside.then_some(Dwell::LeaveFolder)
        } else if x < f64::from(width) * 0.06 {
            Some(Dwell::Page(-1))
        } else if x > f64::from(width) * 0.94 {
            Some(Dwell::Page(1))
        } else {
            None
        };
        if self.launcher_ctl.dwell.map(|d| d.0) != dwell {
            self.launcher_ctl.dwell = dwell.map(|d| (d, Instant::now()));
        }
        self.invalidate();
    }

    /// Long press, dwell and folder animation. Returns true to repaint.
    pub fn launcher_tick(&mut self) -> bool {
        if !self.snapshot.launcher.open {
            self.launcher_ctl.press = None;
            self.launcher_ctl.folder_opened = None;
            return false;
        }
        let mut changed = false;
        if let Some(start) = self.launcher_ctl.folder_opened {
            let t = (start.elapsed().as_secs_f32() / ANIMATION).min(1.0);
            self.snapshot.launcher.folder_progress =
                if self.snapshot.reduce_motion { 1.0 } else { 1.0 - (1.0 - t) * (1.0 - t) };
            if t >= 1.0 {
                self.launcher_ctl.folder_opened = None;
            }
            changed = true;
        }
        if let Some(press) = self.launcher_ctl.press.as_mut() {
            if !press.held && press.at.elapsed() >= LONG_PRESS && self.snapshot.launcher.query.is_empty() {
                press.held = true;
                let (key, x, y) = (press.key.clone(), press.x as f32, press.y as f32);
                self.snapshot.launcher.edit_mode = true;
                self.snapshot.launcher.drag = Some((key, x, y));
                changed = true;
            }
        }
        if let Some((dwell, since)) = self.launcher_ctl.dwell {
            if since.elapsed() >= DWELL {
                match dwell {
                    Dwell::Page(delta) => {
                        self.launcher_page_delta(delta);
                        self.launcher_ctl.dwell = Some((dwell, Instant::now()));
                    }
                    Dwell::LeaveFolder => {
                        self.close_folder();
                        self.launcher_ctl.dwell = None;
                    }
                }
                changed = true;
            }
        }
        if changed {
            self.invalidate();
        }
        changed
    }

    pub fn launcher_release(&mut self, x: f64, y: f64) -> Option<ShellAction> {
        let press = self.launcher_ctl.press.take()?;
        self.launcher_ctl.dwell = None;
        if !self.snapshot.launcher.open {
            return None;
        }
        let dragging = self.snapshot.launcher.drag.take().is_some();
        self.snapshot.launcher.drop_target = None;
        self.invalidate();
        if dragging && (x - press.x).hypot(y - press.y) >= DRAG_DISTANCE {
            self.drop_item(&press.key, x, y);
        }
        // The blank page offered during the drag goes away if unused.
        let last = self.launcher_pages().len() - 1;
        self.snapshot.launcher.page = self.snapshot.launcher.page.min(last);
        if dragging && (x - press.x).hypot(y - press.y) >= DRAG_DISTANCE {
            return None;
        }
        if press.held {
            return None;
        }
        if self.snapshot.launcher.folders.iter().any(|f| f.id == press.key) {
            return Some(ShellAction::OpenFolder(press.key));
        }
        (!self.snapshot.launcher.edit_mode).then(|| ShellAction::LaunchApp(press.key))
    }

    fn drop_item(&mut self, key: &str, x: f64, y: f64) {
        let target = match self.hit_test(x, y) {
            Some(ShellAction::LaunchApp(t) | ShellAction::OpenFolder(t)) => Some(t),
            _ => None,
        };
        if target.as_deref() == Some(key) {
            return;
        }
        // Where inside the target cell: the sides reorder, the middle groups.
        let side = target.as_ref().and_then(|_| {
            let center = self.hit_center_x(x, y)?;
            let offset = x - center;
            (offset.abs() > f64::from(self.launcher_grid().icon_size) * 0.35).then_some(offset > 0.0)
        });
        let open = self.snapshot.launcher.open_folder.clone();
        // Released outside the open folder: take the app out of it.
        if let Some(folder) = open.as_deref() {
            let (width, height) = self.screen_size();
            let (panel, _) = folder_grid(width, height, 12);
            let (px, py) = (x as f32, y as f32);
            if px < panel.x || px > panel.right() || py < panel.y || py > panel.bottom() {
                let layout = &mut self.launcher_ctl.layout;
                let after = layout.position(folder).map(|i| i + 1);
                if after.is_some_and(|index| layout.move_to(key, index)) {
                    self.close_folder();
                    self.layout_changed();
                }
                return;
            }
        }
        let per_page = self.per_page();
        let page = self.snapshot.launcher.page;
        let is_app = !self.snapshot.launcher.folders.iter().any(|f| f.id == key);
        let layout = &mut self.launcher_ctl.layout;
        let changed = match (open, target) {
            (Some(folder), Some(target)) => {
                let index = match layout.items.iter().find(|i| i.key() == folder) {
                    Some(Item::Folder { apps, .. }) => apps.iter().position(|a| *a == target),
                    _ => None,
                };
                index.is_some_and(|i| layout.reorder_in_folder(&folder, key, i))
            }
            // Still inside the folder (it closes itself after a dwell).
            (Some(_), None) => false,
            (None, Some(target)) => {
                let target_is_folder = matches!(
                    layout.position(&target).map(|i| &layout.items[i]),
                    Some(Item::Folder { .. })
                );
                match side {
                    None if is_app && target_is_folder => layout.add_to_folder(key, &target),
                    None if is_app && layout.folder_of(key) != Some(target.as_str()) => {
                        layout.create_folder(&target, Some(key), tr("文件夹")).is_some()
                    }
                    side => {
                        let Some(mut index) = layout.position(&target) else { return };
                        let from = layout.position(key);
                        // Removing an earlier item shifts the target left.
                        if from.is_some_and(|from| from < index) {
                            index -= 1;
                        }
                        let after = side.unwrap_or_else(|| from.is_some_and(|f| f <= index));
                        layout.move_to(key, index + usize::from(after))
                    }
                }
            }
            // Blank space: the end of the page being shown.
            (None, None) => layout.move_to_page(key, page, per_page),
        };
        if changed {
            self.layout_changed();
        }
    }

    pub fn launcher_context(&mut self, x: f64, y: f64) {
        self.commit_rename();
        let action = self.hit_test(x, y);
        let view = &self.snapshot.launcher;
        let mut items = Vec::new();
        let mut add = |label: String, icon: Symbol, cmd: LauncherCmd| {
            items.push(MenuItem::new(label, icon, cmd))
        };
        match action {
            Some(ShellAction::LaunchApp(id)) => {
                add(tr("打开").into(), Symbol::Eye, LauncherCmd::Open(id.clone()));
                if view.query.is_empty() {
                    if view.open_folder.is_some() {
                        add(tr("移出文件夹").into(), Symbol::ArrowUp,
                            LauncherCmd::RemoveFromFolder(id.clone()));
                    } else {
                        add(tr("新建文件夹").into(), Symbol::Folder, LauncherCmd::NewFolder(id.clone()));
                        add(tr("移至上一页").into(), Symbol::ArrowLeft, LauncherCmd::MovePage(id.clone(), -1));
                        add(tr("移至下一页").into(), Symbol::ArrowRight, LauncherCmd::MovePage(id.clone(), 1));
                    }
                    for folder in view.folders.iter().filter(|f| Some(&f.id) != view.open_folder.as_ref()).take(8) {
                        add(trf("移至“{0}”", &[&folder.name]), Symbol::FolderFill,
                            LauncherCmd::MoveToFolder(id.clone(), folder.id.clone()));
                    }
                }
                if self.snapshot.pinned.contains(&id) {
                    add(tr("取消固定").into(), Symbol::PinFill, LauncherCmd::Unpin(id));
                } else {
                    add(tr("固定到任务栏").into(), Symbol::Pin, LauncherCmd::Pin(id));
                }
                add(tr("编辑主屏幕").into(), Symbol::Grid, LauncherCmd::Edit);
            }
            Some(ShellAction::OpenFolder(id)) => {
                add(tr("打开").into(), Symbol::Folder, LauncherCmd::Open(id.clone()));
                add(tr("重命名").into(), Symbol::Rename, LauncherCmd::Rename(id.clone()));
                add(tr("移至上一页").into(), Symbol::ArrowLeft, LauncherCmd::MovePage(id.clone(), -1));
                add(tr("移至下一页").into(), Symbol::ArrowRight, LauncherCmd::MovePage(id.clone(), 1));
                add(tr("删除").into(), Symbol::Delete, LauncherCmd::Delete(id));
            }
            Some(ShellAction::CloseOverlay) => {
                add(tr("编辑主屏幕").into(), Symbol::Grid, LauncherCmd::Edit)
            }
            _ => return,
        }
        let (width, height) = self.screen_size();
        self.snapshot.launcher.menu.close();
        let mut menu = ContextMenu::default();
        menu.open(x as f32, y as f32, items, (width as f32, height as f32), &self.popup_fonts);
        self.snapshot.launcher.menu = menu;
        self.invalidate();
    }

    fn run_launcher_cmd(&mut self, cmd: LauncherCmd) -> Option<ShellAction> {
        match cmd {
            LauncherCmd::Open(key) => {
                if self.snapshot.launcher.folders.iter().any(|f| f.id == key) {
                    self.open_folder(&key);
                } else {
                    return Some(ShellAction::LaunchApp(key));
                }
            }
            LauncherCmd::Edit => self.snapshot.launcher.edit_mode = true,
            LauncherCmd::NewFolder(app) => {
                if let Some(id) = self.launcher_ctl.layout.create_folder(&app, None, tr("文件夹")) {
                    self.layout_changed();
                    self.start_rename(&id);
                }
            }
            LauncherCmd::MoveToFolder(app, folder) => {
                if self.launcher_ctl.layout.add_to_folder(&app, &folder) {
                    self.layout_changed();
                }
            }
            LauncherCmd::RemoveFromFolder(app) => {
                let layout = &mut self.launcher_ctl.layout;
                let after = layout
                    .folder_of(&app)
                    .and_then(|folder| layout.position(folder))
                    .map(|i| i + 1);
                if after.is_some_and(|index| layout.move_to(&app, index)) {
                    self.layout_changed();
                }
            }
            LauncherCmd::MovePage(key, delta) => {
                let page = self.snapshot.launcher.page as i64 + i64::from(delta);
                let size = self.per_page();
                if page >= 0 && self.launcher_ctl.layout.move_to_page(&key, page as usize, size) {
                    self.layout_changed();
                    let pages = self.launcher_pages();
                    if let Some(shown) = pages.iter().position(|p| p.contains(&key)) {
                        self.snapshot.launcher.page = shown;
                        self.snapshot.launcher.selected = self.page_start(shown);
                    }
                }
            }
            LauncherCmd::Rename(id) => self.start_rename(&id),
            LauncherCmd::Delete(id) => self.delete_folder(&id),
            LauncherCmd::Pin(id) => self.pin_app(&id),
            LauncherCmd::Unpin(id) => self.unpin_app(&id),
        }
        self.invalidate();
        None
    }

    /// Keys for the menu, the folder name and the levels Escape steps through.
    pub fn launcher_key(&mut self, sym: u32, text: &str, ime: &ImeConfig) -> (bool, Option<ShellAction>) {
        let enter = sym == xkb::KEY_Return || sym == xkb::KEY_KP_Enter;
        if self.snapshot.launcher.menu.is_open() {
            let menu = &mut self.snapshot.launcher.menu;
            let mut action = None;
            match sym {
                xkb::KEY_Escape => {
                    menu.close();
                }
                xkb::KEY_Up => menu.step(false),
                xkb::KEY_Down => menu.step(true),
                _ if enter => {
                    if let Outcome::Chosen(cmd) = menu.activate() {
                        action = self.run_launcher_cmd(cmd);
                    }
                }
                _ => {}
            }
            self.invalidate();
            return (true, action);
        }
        if let Some(name) = self.snapshot.launcher.rename.as_mut() {
            match sym {
                xkb::KEY_Escape => self.snapshot.launcher.rename = None,
                xkb::KEY_BackSpace => {
                    name.pop();
                }
                _ if enter => self.commit_rename(),
                _ => {
                    if !text.chars().any(char::is_control) && name.chars().count() < MAX_NAME {
                        for ch in text.chars() {
                            vietnamese::type_char(name, ch, ime);
                        }
                    }
                }
            }
            self.invalidate();
            return (true, None);
        }
        let view = &self.snapshot.launcher;
        match sym {
            xkb::KEY_F2 => {
                let folder = view.open_folder.clone().or_else(|| {
                    view.results.get(view.selected).filter(|k| view.folders.iter().any(|f| &f.id == *k)).cloned()
                });
                if let Some(id) = folder {
                    self.start_rename(&id);
                }
                (true, None)
            }
            xkb::KEY_Escape if view.open_folder.is_some() => {
                self.close_folder();
                (true, None)
            }
            xkb::KEY_Escape if view.edit_mode => {
                self.launcher_done();
                (true, None)
            }
            _ => (false, None),
        }
    }
}
