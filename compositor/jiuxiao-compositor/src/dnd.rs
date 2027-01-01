//! What releasing a drag would do: one verdict drives the label, the cursor
//! shape, the Trash drop zone and the drop itself.

use std::{
    io::Read,
    os::fd::{AsFd, FromRawFd, OwnedFd},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use smithay::{
    reexports::wayland_server::{
        protocol::{
            wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
            wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point},
};
use tracing::warn;
use winit::window::CursorIcon;

use crate::{desktop::desktop_text, state::JiuXiaoState};

/// Offered only by the File Manager, which draws its own drag icon and
/// publishes its paths for drops on the desktop.
pub const OWN_DRAG: &str = "application/x-jiuxiao-file-drag";
const URI_LIST: &str = "text/uri-list";
const MAX_LIST: u64 = 4 * 1024 * 1024;

pub const TRASH_SIZE: (f64, f64) = (112.0, 96.0);
const TRASH_MARGIN: f64 = 16.0;

/// Local files named by a client's drag, filled in once the client has sent them.
pub type Payload = Arc<Mutex<Vec<PathBuf>>>;

/// A drag some client started.
pub struct ClientDrag {
    /// False for drags that stay inside one app and offer no data.
    pub has_source: bool,
    pub own: bool,
    pub files: Payload,
}

/// What the client under the pointer has said about the drag.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reply {
    /// `None` until heard. Only compositor-started drags report this.
    pub accepted: Option<bool>,
    pub action: Option<DndAction>,
}

impl Reply {
    fn takes_drop(self) -> bool {
        self.accepted != Some(false) && self.action.is_some_and(|a| !a.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Zone {
    Trash,
    /// An application button on the taskbar, and whether it opens these files.
    App { id: String, name: String, opens: bool },
    /// Taskbar, overlays, titlebars: nothing to drop on.
    Blocked,
    Client,
    /// The desktop, or a folder icon on it.
    Desktop { folder: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Desktop icons, dragged by the compositor itself.
    Icons,
    /// From a client. `files`: local paths are known. `own`: File Manager.
    Client { has_source: bool, files: bool, own: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feedback {
    pub hint: String,
    pub cursor: CursorIcon,
}

fn feedback(hint: String, cursor: CursorIcon) -> Feedback {
    Feedback { hint, cursor }
}

fn refused() -> Feedback {
    feedback(
        desktop_text("无法放到此处", "Không thể thả ở đây", "Cannot drop here").into(),
        CursorIcon::NotAllowed,
    )
}

pub fn decide(kind: Kind, zone: &Zone, reply: Reply, ctrl: bool) -> Feedback {
    let files = matches!(kind, Kind::Icons | Kind::Client { files: true, .. });
    match zone {
        Zone::Trash if files => feedback(
            desktop_text("移至回收站", "→ Chuyển vào Thùng rác", "→ Move to Trash").into(),
            CursorIcon::Move,
        ),
        Zone::App { name, opens: true, .. } if files => feedback(
            format!("{} {name}", desktop_text("打开方式", "+ Mở bằng", "+ Open with")),
            CursorIcon::Copy,
        ),
        Zone::Trash | Zone::App { .. } | Zone::Blocked => refused(),
        Zone::Client => match kind {
            Kind::Client { has_source: false, .. } => feedback(String::new(), CursorIcon::Grabbing),
            _ if !reply.takes_drop() => refused(),
            _ => {
                let moves = reply.action == Some(DndAction::Move) && !ctrl;
                let cursor = if moves { CursorIcon::Move } else { CursorIcon::Copy };
                let hint = match (files, moves) {
                    (false, _) => String::new(),
                    (true, true) => desktop_text("移动", "→ Di chuyển", "→ Move").into(),
                    (true, false) => desktop_text("复制", "+ Sao chép", "+ Copy").into(),
                };
                feedback(hint, cursor)
            }
        },
        Zone::Desktop { folder } => match kind {
            Kind::Icons if folder.is_none() => feedback(String::new(), CursorIcon::Grabbing),
            // Only the File Manager's files can be taken on the desktop.
            Kind::Client { own: false, .. } => refused(),
            _ => {
                let name = folder.clone().unwrap_or_else(|| {
                    desktop_text("桌面", "Màn hình nền", "Desktop").into()
                });
                if ctrl && kind != Kind::Icons {
                    let verb = desktop_text("复制到", "+ Sao chép vào", "+ Copy to");
                    feedback(format!("{verb} {name}"), CursorIcon::Copy)
                } else {
                    let verb = desktop_text("移动到", "→ Chuyển vào", "→ Move to");
                    feedback(format!("{verb} {name}"), CursorIcon::Move)
                }
            }
        },
    }
}

/// Below the pointer, or above it near the bottom edge; never off screen.
pub fn label_position(pointer: (f64, f64), label: (f64, f64), screen: (f64, f64)) -> (f64, f64) {
    let x = (pointer.0 - 46.0).min(screen.0 - label.0 - 2.0).max(2.0);
    let below = pointer.1 + 68.0;
    let y = if below + label.1 <= screen.1 { below } else { pointer.1 - 44.0 - label.1 };
    (x, y.max(2.0))
}

/// Ask `source` for its file list now: once a drag is released over shell
/// chrome the source is cancelled and can no longer be read.
pub fn read_files(source: &WlDataSource) -> Payload {
    let files = Payload::default();
    let mut fds = [0; 2];
    // SAFETY: `fds` has room for the two descriptors pipe2 writes.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return files;
    }
    // SAFETY: both descriptors are fresh and owned by nothing else.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    source.send(URI_LIST.into(), write.as_fd());
    // The queued event holds its own duplicate of the write end.
    drop(write);
    let sink = files.clone();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if std::fs::File::from(read).take(MAX_LIST).read_to_end(&mut bytes).is_ok() {
            if let Ok(mut sink) = sink.lock() {
                *sink = crate::desktop::parse_uri_list(&String::from_utf8_lossy(&bytes));
            }
        }
    });
    files
}

impl JiuXiaoState {
    /// Paths carried by the drag in progress, if they are local files.
    pub fn drag_files(&self) -> Vec<PathBuf> {
        if self.desktop.dragging().is_some() {
            return self.desktop.dragged_paths();
        }
        self.client_drag
            .as_ref()
            .and_then(|drag| drag.files.lock().ok().map(|files| files.clone()))
            .unwrap_or_default()
    }

    fn drag_kind(&self) -> Option<Kind> {
        if self.desktop.dragging().is_some() {
            return Some(Kind::Icons);
        }
        let drag = self.client_drag.as_ref()?;
        Some(Kind::Client {
            has_source: drag.has_source,
            files: !self.drag_files().is_empty(),
            own: drag.own,
        })
    }

    /// Top-left corner of every visible popup, as `(index, x, y)`.
    pub fn popup_places(&self) -> Vec<(usize, f64, f64)> {
        use crate::popup::{GAP, MARGIN, SIZE};
        if self.lock.is_some() || self.fullscreen.is_some() || self.task_view_open
            || self.shell.any_overlay_open()
        {
            return Vec::new();
        }
        let Some(buffers) = self.shell.buffers.as_ref() else { return Vec::new() };
        let (width, height) = (f64::from(buffers.width), f64::from(buffers.height));
        let bar = f64::from(buffers.taskbar_y);
        let bottom = if bar > height * 0.5 { bar.min(height) } else { height };
        (0..self.shell.popups.len())
            .map(|i| (i, width - SIZE.0 - MARGIN, bottom - MARGIN - SIZE.1 - (SIZE.1 + GAP) * i as f64))
            .collect()
    }

    /// The popup under the pointer: `(notification id, on its close button)`.
    pub fn popup_at(&self, pos: Point<f64, Logical>) -> Option<(u32, bool)> {
        use crate::popup::{CLOSE, SIZE};
        self.popup_places().into_iter()
            .find(|&(_, x, y)| pos.x >= x && pos.x < x + SIZE.0 && pos.y >= y && pos.y < y + SIZE.1)
            .and_then(|(i, x, _)| Some((self.shell.popups.get(i)?.id, pos.x >= x + SIZE.0 - CLOSE)))
    }

    /// Top-left of the Trash zone, shown in the bottom-right corner while
    /// files are being dragged.
    pub fn trash_zone(&self) -> Option<(f64, f64)> {
        if self.lock.is_some() || self.fullscreen.is_some() || self.task_view_open
            || self.shell.any_overlay_open() || self.drag_files().is_empty()
        {
            return None;
        }
        let buffers = self.shell.buffers.as_ref()?;
        let (width, height) = (f64::from(buffers.width), f64::from(buffers.height));
        let bar = f64::from(buffers.taskbar_y);
        let bottom = if bar > height * 0.5 { bar.min(height) } else { height };
        Some((width - TRASH_SIZE.0 - TRASH_MARGIN, bottom - TRASH_SIZE.1 - TRASH_MARGIN))
    }

    pub fn in_trash_zone(&self, pos: Point<f64, Logical>) -> bool {
        self.trash_zone().is_some_and(|(x, y)| {
            pos.x >= x && pos.x < x + TRASH_SIZE.0 && pos.y >= y && pos.y < y + TRASH_SIZE.1
        })
    }

    /// True over a window, including the titlebar the compositor draws for it.
    pub fn over_window(&self, pos: Point<f64, Logical>) -> bool {
        self.surface_under(pos).is_some()
            || self.space.elements().any(|window| {
                self.decorated_rect(window).is_some_and(|r| r.contains(pos.to_i32_round()))
            })
    }

    pub fn drop_zone(&self, pos: Point<f64, Logical>) -> Zone {
        if self.lock.is_some() || self.task_view_open {
            return Zone::Blocked;
        }
        if self.in_trash_zone(pos) {
            return Zone::Trash;
        }
        if self.fullscreen.is_none() && self.shell.covers(pos.x, pos.y) {
            if self.shell.on_taskbar(pos.y) {
                if let Some(jiuxiao_ui::ShellAction::ActivateApp(id)) =
                    self.shell.hit_test(pos.x, pos.y)
                {
                    if let Some(entry) = self.shell.runtime.catalog().get(&id) {
                        return Zone::App {
                            name: crate::shell::display_name(&id, &entry.name),
                            opens: entry.accepts_files(),
                            id,
                        };
                    }
                }
            }
            return Zone::Blocked;
        }
        if self.surface_under(pos).is_some() {
            return Zone::Client;
        }
        if self.over_window(pos) {
            return Zone::Blocked;
        }
        if self.desktop.over_trash_icon(pos.x as f32, pos.y as f32) {
            return Zone::Trash;
        }
        let (target, name) = self.desktop.drop_target(pos.x as f32, pos.y as f32);
        Zone::Desktop { folder: (target != self.desktop.dir()).then_some(name) }
    }

    /// Verdict for the drag in progress at the pointer, if there is one.
    pub fn drag_feedback(&self) -> Option<Feedback> {
        let kind = self.drag_kind()?;
        let pos = self.seat.get_pointer()?.current_location();
        let ctrl = self.seat.get_keyboard().is_some_and(|k| k.modifier_state().ctrl);
        Some(decide(kind, &self.drop_zone(pos), self.drag_reply, ctrl))
    }

    /// Forget the last client's answer when the drag reaches another surface.
    pub fn drag_focus_changed(&mut self, focus: Option<&WlSurface>) {
        if self.drag_focus.as_ref() != focus {
            self.drag_focus = focus.cloned();
            self.drag_reply = Reply::default();
        }
    }

    /// Release over Trash or a taskbar button. Returns true if the zone is one
    /// of those, whether or not anything could be done with the files.
    pub fn drop_on_shell(&mut self, pos: Point<f64, Logical>, files: &[PathBuf]) -> bool {
        match self.drop_zone(pos) {
            Zone::Trash => {
                trash(files);
                self.desktop.refresh();
                true
            }
            Zone::App { id, opens, .. } => {
                if opens && !files.is_empty() {
                    match self.shell.runtime.launch_with_files(&id, files) {
                        Ok(children) => self.children.extend(children),
                        Err(error) => warn!(%id, %error, "could not open the dropped files"),
                    }
                }
                true
            }
            _ => false,
        }
    }
}

fn trash(files: &[PathBuf]) {
    let trash_dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))
        .map(|data| data.join("Trash"));
    // Files already in the Trash stay where they are.
    let files: Vec<&PathBuf> = files
        .iter()
        .filter(|f| !trash_dir.as_ref().is_some_and(|t| f.starts_with(t)))
        .collect();
    if files.is_empty() {
        return;
    }
    match std::process::Command::new("gio").arg("trash").arg("--").args(files).status() {
        Ok(status) if status.success() => {}
        Ok(status) => warn!(%status, "gio trash failed"),
        Err(error) => warn!(%error, "gio is unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: Kind = Kind::Client { has_source: true, files: false, own: false };
    const FOREIGN: Kind = Kind::Client { has_source: true, files: true, own: false };
    const OWN: Kind = Kind::Client { has_source: true, files: true, own: true };

    fn reply(action: DndAction) -> Reply {
        Reply { accepted: None, action: Some(action) }
    }

    #[test]
    fn copy_label_needs_an_app_that_accepts() {
        let silent = decide(Kind::Icons, &Zone::Client, Reply::default(), false);
        assert_eq!(silent.cursor, CursorIcon::NotAllowed);
        let rejected = Reply { accepted: Some(false), action: Some(DndAction::Copy) };
        assert_eq!(decide(Kind::Icons, &Zone::Client, rejected, false).cursor, CursorIcon::NotAllowed);
        let ok = decide(Kind::Icons, &Zone::Client, reply(DndAction::Copy), false);
        assert_eq!(ok.cursor, CursorIcon::Copy);
        assert!(!ok.hint.is_empty());
    }

    #[test]
    fn move_follows_the_action_and_ctrl() {
        let moved = reply(DndAction::Move);
        assert_eq!(decide(OWN, &Zone::Client, moved, false).cursor, CursorIcon::Move);
        assert_eq!(decide(OWN, &Zone::Client, moved, true).cursor, CursorIcon::Copy);
    }

    #[test]
    fn trash_and_taskbar_need_local_files() {
        let app = |opens| Zone::App { id: "x".into(), name: "X".into(), opens };
        for zone in [Zone::Trash, app(true)] {
            assert_ne!(decide(FOREIGN, &zone, Reply::default(), false).cursor, CursorIcon::NotAllowed);
            assert_eq!(decide(APP, &zone, Reply::default(), false).cursor, CursorIcon::NotAllowed);
        }
        assert_eq!(decide(Kind::Icons, &app(false), Reply::default(), false).cursor, CursorIcon::NotAllowed);
    }

    #[test]
    fn desktop_takes_only_file_manager_drags() {
        let zone = Zone::Desktop { folder: None };
        assert_eq!(decide(FOREIGN, &zone, Reply::default(), false).cursor, CursorIcon::NotAllowed);
        assert_eq!(decide(OWN, &zone, Reply::default(), false).cursor, CursorIcon::Move);
        assert_eq!(decide(OWN, &zone, Reply::default(), true).cursor, CursorIcon::Copy);
        assert!(decide(Kind::Icons, &zone, Reply::default(), false).hint.is_empty());
    }

    #[test]
    fn label_stays_on_screen() {
        let screen = (1280.0, 800.0);
        assert_eq!(label_position((300.0, 300.0), (100.0, 26.0), screen), (254.0, 368.0));
        let (x, y) = label_position((1270.0, 780.0), (100.0, 26.0), screen);
        assert!(x + 100.0 <= screen.0 && y + 26.0 <= screen.1 && y < 780.0);
    }

    #[test]
    fn drags_without_a_source_get_no_verdict() {
        let internal = Kind::Client { has_source: false, files: false, own: false };
        assert_eq!(decide(internal, &Zone::Client, Reply::default(), false).cursor, CursorIcon::Grabbing);
    }
}
