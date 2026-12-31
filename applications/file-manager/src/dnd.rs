//! `wl_data_device` support: drag files out, drop files in, and share the
//! file clipboard with other applications.
//!
//! Nothing here deletes files on behalf of another application. Dragging out
//! never removes the source, and dropping in always copies.

use jiuxiao_core::i18n::tr;
use std::{
    fs::File,
    io::{Read, Write},
    os::fd::{AsFd, FromRawFd, OwnedFd},
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Mutex,
    },
};

use wayland_client::{
    delegate_noop,
    protocol::{wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source},
    Connection, Dispatch, Proxy, QueueHandle,
};

use crate::{
    app::UiAction,
    view,
    fs::{file_uri, parse_uri_list},
    State,
};

const URI_LIST: &str = "text/uri-list";

/// Where an outgoing drag publishes its file URIs for the compositor's
/// desktop drop handling. Both processes see the same runtime directory.
fn drag_manifest_path() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("jiuxiao-file-drag")
}
/// Tells the compositor this drag is ours, so it keeps our drag icon.
const OWN_DRAG: &str = "application/x-jiuxiao-file-drag";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const PLAIN_TEXT: &str = "text/plain;charset=utf-8";
/// Marks a clipboard offer as our own, so it is not read back.
const OWN_MARKER: &str = "application/x-jiuxiao-file-manager";
/// Upper bound on a received file list.
const MAX_LIST: u64 = 4 * 1024 * 1024;

/// MIME types announced by one offer.
type Mimes = Mutex<Vec<String>>;

pub struct SourceData {
    paths: Vec<PathBuf>,
    cut: bool,
    /// Set when the clipboard holds typed text rather than files.
    text: Option<String>,
}

/// The drag started by this window, if one is in flight.
pub struct OutgoingDrag {
    source: wl_data_source::WlDataSource,
    over_self: bool,
    icon: Option<wayland_client::protocol::wl_surface::WlSurface>,
    allowed: Option<bool>,
}

enum Purpose {
    Clipboard,
    Text,
    Drop(PathBuf),
}

/// A file list another application is still sending us.
pub struct Incoming {
    data: Receiver<Vec<u8>>,
    offer: wl_data_offer::WlDataOffer,
    purpose: Purpose,
}

/// A folder cannot receive itself, its parent's own items, or go inside itself.
fn can_drop(sources: &[PathBuf], target: &std::path::Path) -> bool {
    sources
        .iter()
        .all(|source| !target.starts_with(source) && source.parent() != Some(target))
}

fn offers(offer: &wl_data_offer::WlDataOffer, mime: &str) -> bool {
    offer.data::<Mimes>().is_some_and(|mimes| {
        mimes.lock().is_ok_and(|mimes| mimes.iter().any(|item| item == mime))
    })
}

/// Ask the offering client for `mime` and collect it off the main thread.
fn receive(offer: &wl_data_offer::WlDataOffer, mime: &str) -> Option<Receiver<Vec<u8>>> {
    let mut fds = [0; 2];
    // SAFETY: `fds` has room for the two descriptors pipe2 writes.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    // SAFETY: both descriptors are fresh and owned by nothing else.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    offer.receive(mime.to_string(), write.as_fd());
    drop(write);
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if File::from(read).take(MAX_LIST).read_to_end(&mut bytes).is_ok() {
            let _ = sender.send(bytes);
        }
    });
    Some(receiver)
}

impl State {
    pub(crate) fn start_file_drag(&mut self, qh: &QueueHandle<Self>) {
        let (Some(manager), Some(device), Some(surface)) =
            (&self.data_manager, &self.data_device, &self.surface)
        else {
            return;
        };
        let Some(paths) = self.app.drag_sources() else {
            return;
        };
        // Publish the paths for the compositor's desktop drop target: once
        // the drag leaves our window the Wayland source is cancelled, so the
        // compositor cannot read it back when the pointer lands on ~/Desktop.
        let payload: String = paths.iter().map(|path| format!("{}\r\n", file_uri(path))).collect();
        if let Some(parent) = drag_manifest_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(drag_manifest_path(), payload);
        let source = manager.create_data_source(qh, SourceData { paths, cut: false, text: None });
        source.offer(URI_LIST.into());
        source.offer(PLAIN_TEXT.into());
        source.offer(OWN_DRAG.into());
        if source.version() >= 3 {
            use wl_data_device_manager::DndAction;
            source.set_actions(DndAction::Copy | DndAction::Move);
        }
        let icon = self.compositor.as_ref().map(|c| c.create_surface(qh, ()));
        device.start_drag(Some(&source), surface, icon.as_ref(), self.press_serial);
        self.outgoing = Some(OutgoingDrag { source, over_self: false, icon, allowed: None });
        self.paint_drag_icon(qh, false);
    }

    /// Forget the drag and release its protocol object.
    pub(crate) fn end_file_drag(&mut self) {
        if let Some(drag) = self.outgoing.take() {
            drag.source.destroy();
            if let Some(icon) = drag.icon {
                icon.destroy();
            }
            let _ = std::fs::remove_file(drag_manifest_path());
        }
    }

    /// Put text copied from the address or search field on the system clipboard.
    pub(crate) fn publish_text(&mut self, qh: &QueueHandle<Self>) {
        if !std::mem::take(&mut self.app.text_clipboard_dirty) {
            return;
        }
        let (Some(manager), Some(device)) = (&self.data_manager, &self.data_device) else {
            return;
        };
        let data = SourceData {
            paths: Vec::new(),
            cut: false,
            text: Some(self.app.text_clipboard.clone()),
        };
        let source = manager.create_data_source(qh, data);
        for mime in [PLAIN_TEXT, OWN_MARKER] {
            source.offer(mime.into());
        }
        device.set_selection(Some(&source), self.input_serial);
        if let Some(old) = self.selection_source.replace(source) {
            old.destroy();
        }
    }

    /// Put the internal file clipboard on the system clipboard.
    pub(crate) fn publish_clipboard(&mut self, qh: &QueueHandle<Self>) {
        if !std::mem::take(&mut self.app.clipboard_dirty) {
            return;
        }
        let (Some(manager), Some(device)) = (&self.data_manager, &self.data_device) else {
            return;
        };
        let data = SourceData {
            paths: self.app.clipboard.clone(),
            cut: self.app.clipboard_cut,
            text: None,
        };
        let source = manager.create_data_source(qh, data);
        for mime in [GNOME_FILES, URI_LIST, PLAIN_TEXT, OWN_MARKER] {
            source.offer(mime.into());
        }
        device.set_selection(Some(&source), self.input_serial);
        if let Some(old) = self.selection_source.replace(source) {
            old.destroy();
        }
    }

    /// Returns after applying every file list that has fully arrived.
    pub(crate) fn poll_incoming(&mut self) {
        let mut index = 0;
        while index < self.incoming.len() {
            let result = self.incoming[index].data.try_recv();
            if matches!(result, Err(TryRecvError::Empty)) {
                index += 1;
                continue;
            }
            let item = self.incoming.remove(index);
            if let Ok(bytes) = result {
                let (paths, cut) = parse_uri_list(&String::from_utf8_lossy(&bytes));
                match item.purpose {
                    Purpose::Clipboard => self.app.set_external_clipboard(paths, cut),
                    Purpose::Text => {
                        self.app.text_clipboard = String::from_utf8_lossy(&bytes).into_owned();
                    }
                    Purpose::Drop(directory) => {
                        if item.offer.version() >= 3 {
                            item.offer.finish();
                        }
                        self.app.accept_dropped(paths, directory);
                    }
                }
                self.needs_redraw = true;
            }
            item.offer.destroy();
        }
    }

    fn destroy_offer(&mut self) {
        if let Some(offer) = self.offer.take() {
            offer.destroy();
        }
    }

    /// Folder that a drop at the current pointer position would copy into.
    fn drop_directory(&self) -> Option<PathBuf> {
        let (x, y) = self.pointer_pos;
        let hit = self.ui_hits.iter().rev().find(|hit| hit.rect.contains(x, y));
        match hit.map(|hit| &hit.action) {
            Some(UiAction::Entry { index, .. }) => {
                match self.app.visible_entries().get(*index) {
                    Some(entry) if entry.is_dir => Some(entry.path.clone()),
                    _ => self.app.active_directory_for_write(),
                }
            }
            Some(UiAction::QuickAccess(path) | UiAction::QuickTile(path) | UiAction::Drive(path)) => {
                Some(path.clone())
            }
            _ => self.app.active_directory_for_write(),
        }
    }

    /// Repaint the drag icon when the drop becomes allowed or forbidden.
    pub(crate) fn paint_drag_icon(&mut self, qh: &QueueHandle<Self>, allowed: bool) {
        let count = self.app.drag_sources().map_or(0, |paths| paths.len());
        let Some(drag) = &mut self.outgoing else { return };
        if drag.allowed == Some(allowed) {
            return;
        }
        drag.allowed = Some(allowed);
        let (Some(icon), Some(shm)) = (&drag.icon, &self.shm) else { return };
        let Some(pixmap) = view::ghost_pixmap(self.chrome.fonts(), self.app.dark, allowed, count) else {
            return;
        };
        let pixels: Vec<u8> = pixmap
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let Ok(mut file) = tempfile::tempfile() else { return };
        if file.write_all(&pixels).is_err() {
            return;
        }
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, 72, 72, 288, wayland_client::protocol::wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        icon.attach(Some(&buffer), 0, 0);
        icon.damage_buffer(0, 0, 72, 72);
        icon.commit();
        self.buffers.push(buffer);
    }

    /// Can the files being dragged here go where the pointer is?
    fn own_drop_allowed(&self) -> bool {
        match (self.app.drag_sources(), self.drop_directory()) {
            (Some(sources), Some(target)) => can_drop(&sources, &target),
            _ => false,
        }
    }

    /// Tell the compositor whether the folder under the pointer can take our
    /// files, so the pointer shape agrees with the drag icon.
    fn answer_own_offer(&self, allowed: bool) {
        let Some(offer) = &self.offer else { return };
        offer.accept(self.dnd_serial, allowed.then(|| URI_LIST.to_string()));
        if offer.version() >= 3 {
            use wl_data_device_manager::DndAction;
            if allowed {
                offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
            } else {
                offer.set_actions(DndAction::empty(), DndAction::empty());
            }
        }
    }

    fn read_clipboard_offer(&mut self, offer: wl_data_offer::WlDataOffer) {
        if offers(&offer, OWN_MARKER) {
            offer.destroy();
            return;
        }
        // Only the newest clipboard matters.
        self.incoming.retain(|item| {
            let stale = matches!(item.purpose, Purpose::Clipboard | Purpose::Text);
            if stale {
                item.offer.destroy();
            }
            !stale
        });
        let mime = [GNOME_FILES, URI_LIST].into_iter().find(|mime| offers(&offer, mime));
        match mime.and_then(|mime| receive(&offer, mime)) {
            Some(data) => self.incoming.push(Incoming { data, offer, purpose: Purpose::Clipboard }),
            None => {
                // Something that is not a file replaced the clipboard.
                self.app.set_external_clipboard(Vec::new(), false);
                self.needs_redraw = true;
                match offers(&offer, PLAIN_TEXT).then(|| receive(&offer, PLAIN_TEXT)).flatten() {
                    Some(data) => self.incoming.push(Incoming { data, offer, purpose: Purpose::Text }),
                    None => offer.destroy(),
                }
            }
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { serial, surface, x, y, id } => {
                state.destroy_offer();
                state.dnd_serial = serial;
                let own_surface = state.surface.as_ref() == Some(&surface);
                let own_drag = state.outgoing.is_some();
                if let Some(drag) = &mut state.outgoing {
                    drag.over_self = own_surface;
                }
                if let Some(offer) = id {
                    // Accept file offers from other clients too (for example a
                    // desktop icon dragged in from the compositor), not only
                    // drags started by this File Manager window.
                    let usable = offers(&offer, URI_LIST);
                    offer.accept(serial, usable.then(|| URI_LIST.to_string()));
                    if usable && offer.version() >= 3 {
                        use wl_data_device_manager::DndAction;
                        if own_drag {
                            offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                        } else {
                            offer.set_actions(DndAction::Copy, DndAction::Copy);
                        }
                    }
                    state.offer = Some(offer);
                }
                if own_surface {
                    state.pointer_pos = (x as f32, y as f32);
                    state.update_hover();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if state.offer.is_some() {
                    state.pointer_pos = (x as f32, y as f32);
                    state.update_hover();
                    if state.outgoing.as_ref().is_some_and(|d| d.over_self) {
                        let allowed = state.own_drop_allowed();
                        state.answer_own_offer(allowed);
                        state.paint_drag_icon(qh, allowed);
                    }
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(drag) = &mut state.outgoing {
                    drag.over_self = false;
                }
                // Forbidden until another window accepts the files.
                state.paint_drag_icon(qh, false);
                state.destroy_offer();
                state.app.hover = None;
                state.needs_redraw = true;
            }
            wl_data_device::Event::Drop => {
                if state.outgoing.as_ref().is_some_and(|drag| drag.over_self) {
                    let (x, y) = state.pointer_pos;
                    let mods = state.modifiers();
                    state.app.release(x, y, &state.ui_hits, mods);
                    state.destroy_offer();
                    state.end_file_drag();
                } else if let Some(offer) = state.offer.take() {
                    let directory = state.drop_directory();
                    match directory.zip(receive(&offer, URI_LIST)) {
                        Some((directory, data)) => state.incoming.push(Incoming {
                            data,
                            offer,
                            purpose: Purpose::Drop(directory),
                        }),
                        None => {
                            state.app.toast = Some(tr("无法放到此位置").into());
                            offer.destroy();
                        }
                    }
                }
                state.app.hover = None;
                state.needs_redraw = true;
            }
            wl_data_device::Event::Selection { id: Some(offer) } => {
                state.read_clipboard_offer(offer);
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, Mimes::default()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, Mimes> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        mimes: &Mimes,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            if let Ok(mut mimes) = mimes.lock() {
                mimes.push(mime_type);
            }
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, SourceData> for State {
    fn event(
        state: &mut Self,
        source: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        data: &SourceData,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let dragging = state.outgoing.as_ref().is_some_and(|drag| drag.source == *source);
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let uris = || data.paths.iter().map(|path| file_uri(path)).collect::<Vec<_>>();
                let payload = match mime_type.as_str() {
                    _ if data.text.is_some() => data.text.clone().unwrap_or_default(),
                    URI_LIST => uris().iter().map(|uri| format!("{uri}\r\n")).collect::<String>(),
                    GNOME_FILES => format!(
                        "{}\n{}",
                        if data.cut { "cut" } else { "copy" },
                        uris().join("\n")
                    ),
                    _ => data
                        .paths
                        .iter()
                        .map(|path| path.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                // A slow reader must not freeze the window.
                std::thread::spawn(move || {
                    let _ = File::from(fd).write_all(payload.as_bytes());
                });
            }
            wl_data_source::Event::Target { mime_type } if dragging => {
                // Over our own window the folder rules decide instead.
                if !state.outgoing.as_ref().is_some_and(|d| d.over_self) {
                    state.paint_drag_icon(qh, mime_type.is_some());
                }
            }
            wl_data_source::Event::DndDropPerformed if dragging => {
                state.app.end_drag();
                state.needs_redraw = true;
            }
            wl_data_source::Event::Cancelled if dragging => {
                state.app.end_drag();
                state.end_file_drag();
                // A drop onto the compositor desktop cancels the Wayland
                // source; files may have moved, so refresh the open folder.
                state.app.reload_active();
                state.app.refresh_chrome();
                state.needs_redraw = true;
            }
            // Another application took the clipboard over.
            wl_data_source::Event::Cancelled => {
                if state.selection_source.as_ref() == Some(source) {
                    state.selection_source = None;
                }
                source.destroy();
            }
            wl_data_source::Event::DndFinished if dragging => {
                state.app.end_drag();
                state.end_file_drag();
                state.app.reload_active();
                state.app.refresh_chrome();
                state.needs_redraw = true;
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore wl_data_device_manager::WlDataDeviceManager);

#[cfg(test)]
mod drop_tests {
    use super::*;

    #[test]
    fn drop_rules() {
        let folder = [PathBuf::from("/a/b")];
        assert!(super::can_drop(&folder, std::path::Path::new("/c")));
        for bad in ["/a", "/a/b", "/a/b/c"] {
            assert!(!can_drop(&folder, std::path::Path::new(bad)));
        }
    }
}
