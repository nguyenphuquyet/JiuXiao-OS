//! Native Wayland client for the jiuxiao-ui File Manager.
//!
//! The window is drawn entirely with `jiuxiao-ui::window::WindowChrome` and
//! the shared tokens/symbol catalog. Input is handled directly from
//! `wl_pointer`/`wl_keyboard`; the application has no widget toolkit or
//! server-side decoration fallback.

mod app;
mod dnd;
mod fs;
mod picker;
mod providers;
mod view;

use jiuxiao_protocols::placement_client::{
    jiuxiao_placement_manager_v1::JiuxiaoPlacementManagerV1 as PlacementManager,
    jiuxiao_placement_v1::{self, JiuxiaoPlacementV1 as Placement},
};
use jiuxiao_core::window_state::{has_state, WindowMemory};
use jiuxiao_core::i18n::{set_language, tr};
use std::{
    error::Error,
    io::Write,
    os::fd::{AsFd, AsRawFd},
    time::{Duration, Instant},
};

use app::{FileManagerApp, Modifiers, UiHit, WindowCommand};
use fs::home_dir;
use jiuxiao_gpu::WaylandGpu;
use jiuxiao_ui::window::{field_index_at, paint_frame_border, ChromeAction, ChromeFrame, WindowChrome};
use view::ViewCache;
use wayland_client::{
    delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer,
        wl_data_source, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use xkbcommon::xkb::{self, Keysym};

const APP_ID: &str = "org.jiuxiao.files";
const MIN_WIDTH: i32 = 720;
const MIN_HEIGHT: i32 = 560;
/// How often File Manager re-reads the desktop's persisted theme setting.
const THEME_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Resolve the File Manager palette from the desktop's persisted theme.
fn dark_preference() -> bool {
    load_config().dark_mode(false)
}

fn load_config() -> jiuxiao_core::config::JiuXiaoConfig {
    jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0
}

struct State {
    output_size: Option<(i32, i32)>,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    gpu: Option<WaylandGpu>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    surface: Option<wl_surface::WlSurface>,
    xdg_surface: Option<xdg_surface::XdgSurface>,
    toplevel: Option<xdg_toplevel::XdgToplevel>,
    data_manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    data_device: Option<wl_data_device::WlDataDevice>,
    offer: Option<wl_data_offer::WlDataOffer>,
    selection_source: Option<wl_data_source::WlDataSource>,
    incoming: Vec<dnd::Incoming>,
    /// Serial of the last key or button press; `set_selection` requires it.
    input_serial: u32,
    outgoing: Option<dnd::OutgoingDrag>,
    /// Serial of the latest drag enter, needed to accept or refuse it.
    dnd_serial: u32,
    /// Serial of the last left press; `start_drag` requires it.
    press_serial: u32,
    /// Window size to return to after leaving the maximized state.
    floating_size: Option<(i32, i32)>,
    configured: bool,
    initialized_size: bool,
    width: i32,
    height: i32,
    pending_size: Option<(i32, i32)>,
    bounds: Option<(i32, i32)>,
    maximized: bool,
    resizing: bool,
    /// Left empty for the file chooser, which is a dialog.
    memory: WindowMemory,
    placement_manager: Option<PlacementManager>,
    running: bool,
    needs_redraw: bool,
    remote_menu: Option<std::os::unix::net::UnixStream>,
    started: Instant,
    title: String,
    app: FileManagerApp,
    chrome: WindowChrome,
    view_cache: ViewCache,
    frame: Option<ChromeFrame>,
    ui_hits: Vec<UiHit>,
    buffers: Vec<wl_buffer::WlBuffer>,
    xkb_context: Option<xkb::Context>,
    xkb_keymap: Option<xkb::Keymap>,
    xkb_state: Option<xkb::State>,
    pointer_pos: (f32, f32),
    pointer_inside: bool,
    pointer_serial: u32,
    last_theme_check: Instant,
    toast_seen: Option<(String, Instant)>,
    /// Held key: (raw code, next repeat time).
    repeat: Option<(u32, Instant)>,
    repeat_rate: u64,
    repeat_delay: u64,
}

impl State {
    fn new() -> Self {
        let dark = dark_preference();
        let app = FileManagerApp::new(dark);
        let title = app.window_title();
        Self {
            output_size: None,
            compositor: None,
            shm: None,
            gpu: None,
            wm_base: None,
            seat: None,
            pointer: None,
            keyboard: None,
            surface: None,
            xdg_surface: None,
            toplevel: None,
            data_manager: None,
            data_device: None,
            offer: None,
            selection_source: None,
            incoming: Vec::new(),
            input_serial: 0,
            outgoing: None,
            dnd_serial: 0,
            press_serial: 0,
            floating_size: None,
            configured: false,
            initialized_size: false,
            width: 1130,
            height: 758,
            pending_size: None,
            bounds: None,
            maximized: false,
            resizing: false,
            memory: WindowMemory::default(),
            placement_manager: None,
            running: false,
            needs_redraw: false,
            remote_menu: None,
            started: Instant::now(),
            title,
            app,
            chrome: WindowChrome::new(Vec::new()),
            view_cache: ViewCache::new(),
            frame: None,
            ui_hits: Vec::new(),
            buffers: Vec::new(),
            xkb_context: None,
            xkb_keymap: None,
            xkb_state: None,
            pointer_pos: (0.0, 0.0),
            pointer_inside: false,
            pointer_serial: 0,
            last_theme_check: Instant::now(),
            toast_seen: None,
            repeat: None,
            repeat_rate: 25,
            repeat_delay: 400,
        }
    }

    fn refresh_system_theme(&mut self) {
        if self.last_theme_check.elapsed() < THEME_POLL_INTERVAL {
            return;
        }
        self.last_theme_check = Instant::now();
        if self.app.check_devices() {
            self.needs_redraw = true;
        }
        let config = load_config();
        if set_language(config.appearance.language) {
            self.app.relabel();
            self.needs_redraw = true;
        }
        let dark = config.dark_mode(false);
        if dark != self.app.dark {
            self.app.dark = dark;
            self.app.chrome.dark = dark;
            self.app.refresh_chrome();
            self.needs_redraw = true;
        }
    }

    /// Toasts disappear on their own after a few seconds.
    fn expire_toast(&mut self) {
        match (&self.app.toast, &self.toast_seen) {
            (Some(text), Some((seen, since))) if text == seen => {
                if since.elapsed() >= Duration::from_secs(3) {
                    self.app.toast = None;
                    self.needs_redraw = true;
                }
            }
            (Some(text), _) => self.toast_seen = Some((text.clone(), Instant::now())),
            (None, _) => self.toast_seen = None,
        }
    }

    fn press(&mut self, key: u32) {
        let Some(xkb_state) = self.xkb_state.as_ref() else {
            return;
        };
        let code = xkb::Keycode::new(key + 8);
        let sym = xkb_state.key_get_one_sym(code);
        let text = xkb_state.key_get_utf8(code);
        self.handle_key(sym, &text);
    }

    fn repeat_key(&mut self) {
        let Some((key, next)) = self.repeat else {
            return;
        };
        if Instant::now() >= next && self.repeat_rate > 0 {
            self.repeat = Some((key, Instant::now() + Duration::from_millis(1000 / self.repeat_rate)));
            self.press(key);
        }
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn create_window(&mut self, qh: &QueueHandle<Self>) -> Result<(), String> {
        let compositor = self
            .compositor
            .as_ref()
            .ok_or("compositor does not offer wl_compositor")?;
        let wm_base = self
            .wm_base
            .as_ref()
            .ok_or("compositor does not offer xdg_wm_base")?;
        let surface = compositor.create_surface(qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, qh, ());
        let toplevel = xdg_surface.get_toplevel(qh, ());
        toplevel.set_app_id(APP_ID.into());
        toplevel.set_title(self.title.clone());
        toplevel.set_min_size(MIN_WIDTH, MIN_HEIGHT);
        if let (None, Some(manager)) = (&self.app.picker, &self.placement_manager) {
            let placement = manager.get_placement(&toplevel, qh, ());
            if let Some((x, y)) = self.memory.position() {
                placement.restore(x, y);
            }
        }
        if self.memory.maximized() {
            toplevel.set_maximized();
        }
        surface.commit();
        self.surface = Some(surface);
        self.xdg_surface = Some(xdg_surface);
        self.toplevel = Some(toplevel);
        Ok(())
    }

    fn default_window_size(&self) -> (i32, i32) {
        let (mut width, mut height) = (1130, 758);
        if let Some((output_width, output_height)) = self.output_size {
            // Leave room for the 64 px taskbar plus a small visual margin.
            width = width.min(output_width - 40);
            height = height.min(output_height - 64 - 24);
        }
        if let Some((bound_width, bound_height)) = self.bounds {
            if bound_width > 0 {
                width = width.min(bound_width);
            }
            if bound_height > 0 {
                height = height.min(bound_height);
            }
        }
        (width.max(MIN_WIDTH), height.max(MIN_HEIGHT))
    }

    fn apply_configure(&mut self) {
        let pending = self.pending_size.take();
        // The first size is the app's own unless the compositor names one.
        if !self.initialized_size && pending.is_none() {
            (self.width, self.height) = self.floating_size.unwrap_or_else(|| self.default_window_size());
        }
        self.initialized_size = true;
        match pending {
            Some((width, height)) => {
                self.width = width;
                self.height = height;
            }
            // A 0x0 configure leaves the size to us: undo the maximized size.
            None if !self.maximized => {
                if let Some((width, height)) = self.floating_size {
                    self.width = width;
                    self.height = height;
                }
            }
            None => {}
        }
        if !self.maximized {
            self.width = self.width.max(MIN_WIDTH);
            self.height = self.height.max(MIN_HEIGHT);
        }
        if let Some((width, height)) = self.bounds {
            if width > 0 {
                self.width = self.width.min(width);
            }
            if height > 0 {
                self.height = self.height.min(height);
            }
        }
        if !self.maximized {
            self.floating_size = Some((self.width, self.height));
        }
        self.memory.record((self.width, self.height), self.maximized, self.resizing);
        self.configured = true;
        self.needs_redraw = true;
    }

    fn modifiers(&self) -> Modifiers {
        let state = self.xkb_state.as_ref();
        Modifiers {
            ctrl: state.is_some_and(|state| {
                state.mod_name_is_active("Control", xkb::STATE_MODS_EFFECTIVE)
            }),
            shift: state.is_some_and(|state| {
                state.mod_name_is_active("Shift", xkb::STATE_MODS_EFFECTIVE)
            }),
            alt: state.is_some_and(|state| {
                state.mod_name_is_active("Mod1", xkb::STATE_MODS_EFFECTIVE)
            }),
        }
    }

    fn update_hover(&mut self) {
        let before = (self.app.chrome.hover.clone(), self.app.hover.clone());
        if let Some(frame) = self.frame.as_ref() {
            let (x, y) = self.pointer_pos;
            self.app
                .update_hover(x, y, &frame.hits, &self.ui_hits);
        }
        if before != (self.app.chrome.hover.clone(), self.app.hover.clone()) {
            self.needs_redraw = true;
        }
    }

    fn handle_command(&mut self, command: WindowCommand) {
        let Some(seat) = self.seat.as_ref() else {
            return;
        };
        let Some(toplevel) = self.toplevel.as_ref() else {
            return;
        };
        match command {
            WindowCommand::None => {}
            WindowCommand::Move => {
                if !self.maximized {
                    toplevel._move(seat, self.pointer_serial);
                }
            }
            WindowCommand::ToggleMaximize => {
                if self.maximized {
                    toplevel.unset_maximized();
                } else {
                    toplevel.set_maximized();
                }
            }
            WindowCommand::Minimize => toplevel.set_minimized(),
            WindowCommand::Close => self.running = false,
        }
    }

    fn handle_key(&mut self, sym: Keysym, text: &str) {
        let sym: u32 = sym.into();
        let mods = self.modifiers();
        // With Ctrl held xkb reports lowercase keysyms; the KEY_A.. constants are uppercase.
        let sym = if mods.ctrl && (0x61..=0x7a).contains(&sym) { sym - 0x20 } else { sym };
        let renaming = self.app.prompt.as_ref().is_some_and(|p| matches!(p.kind, app::PromptKind::Rename { .. }));
        if renaming && !matches!(sym, xkb::keysyms::KEY_Escape | xkb::keysyms::KEY_Return | xkb::keysyms::KEY_KP_Enter) {
            self.app.rename_key(sym, text, mods.ctrl, mods.shift);
            self.needs_redraw = true;
            return;
        }
        if self.app.prompt.is_some() {
            if sym == xkb::keysyms::KEY_Escape {
                self.app.cancel_prompt();
                self.needs_redraw = true;
            } else if sym == xkb::keysyms::KEY_Return || sym == xkb::keysyms::KEY_KP_Enter {
                self.app.confirm_prompt();
                self.needs_redraw = true;
            } else if sym == xkb::keysyms::KEY_BackSpace {
                self.app.prompt_backspace();
                self.needs_redraw = true;
            } else if mods.ctrl && sym == xkb::keysyms::KEY_A {
                self.app.prompt_select_all();
                self.needs_redraw = true;
            } else {
                self.app.prompt_push(text);
                self.needs_redraw = true;
            }
            return;
        }
        if self.app.menu.is_some() {
            if sym == xkb::keysyms::KEY_Escape {
                self.app.close_menu();
                self.needs_redraw = true;
            }
            return;
        }
        if self.app.picker_key(sym) {
            self.needs_redraw = true;
            return;
        }
        if sym == xkb::keysyms::KEY_Escape && self.app.transfer.is_some() {
            self.app.cancel_transfer();
            return;
        }
        if sym == xkb::keysyms::KEY_Escape {
            if self.app.chrome.tab_menu_open {
                self.app.chrome.tab_menu_open = false;
            } else if self.app.chrome.focus != jiuxiao_ui::window::ChromeFocus::None {
                if self.app.chrome.focus == jiuxiao_ui::window::ChromeFocus::Search {
                    self.app.search_query.clear();
                }
                self.app.blur_fields();
            } else {
                self.app.clear_selection();
            }
            self.needs_redraw = true;
            return;
        }
        if self.app.chrome.focus != jiuxiao_ui::window::ChromeFocus::None {
            if sym == xkb::keysyms::KEY_Return || sym == xkb::keysyms::KEY_KP_Enter {
                if self.app.chrome.focus == jiuxiao_ui::window::ChromeFocus::Address {
                    self.app.commit_address();
                } else if self.app.chrome.focus == jiuxiao_ui::window::ChromeFocus::Name {
                    self.app.accept_pick(None);
                } else {
                    self.app.blur_fields();
                }
                self.needs_redraw = true;
                return;
            }
            let handled = match sym {
                xkb::keysyms::KEY_BackSpace => {
                    self.app.delete_in_field(false, mods.ctrl);
                    true
                }
                xkb::keysyms::KEY_Delete => {
                    self.app.delete_in_field(true, mods.ctrl);
                    true
                }
                xkb::keysyms::KEY_Left | xkb::keysyms::KEY_Right => {
                    self.app.move_caret(sym == xkb::keysyms::KEY_Right, mods.ctrl, mods.shift);
                    true
                }
                xkb::keysyms::KEY_Home | xkb::keysyms::KEY_End => {
                    self.app.caret_to_edge(sym == xkb::keysyms::KEY_End, mods.shift);
                    true
                }
                xkb::keysyms::KEY_A if mods.ctrl => {
                    self.app.select_all_in_field();
                    true
                }
                xkb::keysyms::KEY_C | xkb::keysyms::KEY_X if mods.ctrl => {
                    self.app.copy_field(sym == xkb::keysyms::KEY_X);
                    true
                }
                xkb::keysyms::KEY_V if mods.ctrl => {
                    self.app.paste_field();
                    true
                }
                _ => false,
            };
            if handled {
                self.needs_redraw = true;
                return;
            }
            if !text.is_empty() {
                self.app.handle_text(text);
                self.needs_redraw = true;
            }
            return;
        }
        if mods.alt {
            match sym {
                xkb::keysyms::KEY_Left => self.app.go_back(),
                xkb::keysyms::KEY_Right => self.app.go_forward(),
                xkb::keysyms::KEY_Up => self.app.go_up(),
                _ => return,
            }
            self.needs_redraw = true;
            return;
        }
        if mods.ctrl {
            match sym {
                xkb::keysyms::KEY_W => {
                    let command = self.app.close_active_tab();
                    self.handle_command(command);
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_N if mods.shift => {
                    self.app.new_folder();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_H => {
                    self.app.show_hidden = !self.app.show_hidden;
                    self.app.refresh_chrome();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_T => {
                    self.app.new_tab();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_A => {
                    self.app.select_all_visible();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_C => {
                    self.app.clipboard_from_selection(false);
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_X => {
                    self.app.clipboard_from_selection(true);
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_V => {
                    self.app.paste_clipboard();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_F => {
                    self.app.focus_search();
                    self.needs_redraw = true;
                }
                xkb::keysyms::KEY_L => {
                    self.app.focus_address();
                    self.needs_redraw = true;
                }
                _ => {}
            }
            return;
        }
        match sym {
            xkb::keysyms::KEY_Up | xkb::keysyms::KEY_Down | xkb::keysyms::KEY_Left | xkb::keysyms::KEY_Right => {
                let columns = self.app.metrics.get().0 as i32;
                self.app.move_selection(match sym {
                    xkb::keysyms::KEY_Up => -columns,
                    xkb::keysyms::KEY_Down => columns,
                    xkb::keysyms::KEY_Left => -1,
                    _ => 1,
                });
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_BackSpace => {
                self.app.go_back();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_Home => {
                self.app.select_first();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_End => {
                self.app.select_last();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_Return | xkb::keysyms::KEY_KP_Enter => {
                self.app.activate_selected();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_Delete => {
                self.app.delete_selection();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_F2 => {
                self.app.begin_rename();
                self.needs_redraw = true;
            }
            xkb::keysyms::KEY_F5 => {
                self.app.reload_active();
                self.app.toast = Some(tr("已刷新").into());
                self.app.refresh_chrome();
                self.needs_redraw = true;
            }
            _ => {}
        }
    }

    fn draw(
        &mut self,
        qh: &QueueHandle<Self>,
        connection: &Connection,
    ) -> Result<(), Box<dyn Error>> {
        if self.width <= 0 || self.height <= 0 {
            return Ok(());
        }
        // Maximized/fullscreen windows fill the work area: no rounded window
        // corners are painted by the client-side chrome.
        self.app.chrome.square_corners = self.maximized;
        let mut frame = self
            .chrome
            .render(&self.app.chrome, self.width, self.height)
            .ok_or("could not allocate the window chrome")?;
        let ui_hits = view::render_content(
            &mut frame,
            &mut self.app,
            self.chrome.fonts(),
            &mut self.view_cache,
        );
        // Content surfaces are opaque. Repaint the contour last so the
        // sidebar and status area cannot erase the left/bottom border, and
        // the compositor's rounded mask cannot leave a soft bottom corner.
        paint_frame_border(
            &mut frame.pixmap,
            &frame.layout,
            self.app.chrome.square_corners,
            self.app.chrome.dark,
        );
        let width = frame.pixmap.width();
        let height = frame.pixmap.height();
        let stride = width as i32 * 4;

        if self.gpu.is_none() {
            if let Some(surface) = &self.surface {
                let display = connection.display().id().as_ptr() as *mut std::ffi::c_void;
                match WaylandGpu::new(display, surface.id(), width as i32, height as i32) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => eprintln!(
                        "jiuxiao-file-manager: GPU presentation unavailable ({error}); using wl_shm"
                    ),
                }
            }
        }
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(width as i32, height as i32);
            if gpu.present(&mut frame.pixmap) {
                if let Some(toplevel) = &self.toplevel {
                    let title = self.app.window_title();
                    if title != self.title {
                        toplevel.set_title(title.clone());
                        self.title = title;
                    }
                }
                self.frame = Some(frame);
                self.ui_hits = ui_hits;
                self.needs_redraw = false;
                return Ok(());
            }
        }

        let mut file = tempfile::tempfile()?;
        let rgba = frame.pixmap.data();
        let mut pixels = Vec::with_capacity(rgba.len());
        for pixel in rgba.chunks_exact(4) {
            // tiny-skia stores premultiplied RGBA; wl_shm ARGB8888 expects
            // native-endian BGRA with the same premultiplied alpha.
            pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        file.write_all(&pixels)?;
        let pool = self
            .shm
            .as_ref()
            .ok_or("compositor does not offer wl_shm")?
            .create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            stride,
            wl_shm::Format::Argb8888,
            qh,
            (),
        );
        pool.destroy();
        self.buffers.push(buffer.clone());
        if let Some(surface) = &self.surface {
            surface.attach(Some(&buffer), 0, 0);
            surface.damage_buffer(0, 0, width as i32, height as i32);
            surface.commit();
        }
        if let Some(toplevel) = &self.toplevel {
            let title = self.app.window_title();
            if title != self.title {
                toplevel.set_title(title.clone());
                self.title = title;
            }
        }
        self.frame = Some(frame);
        self.ui_hits = ui_hits;
        self.needs_redraw = false;
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, 1, qh, ()));
                }
                "jiuxiao_placement_manager_v1" => {
                    state.placement_manager = Some(registry.bind(name, 1, qh, ()));
                }
                "xdg_wm_base" => {
                    state.wm_base = Some(registry.bind(name, version.min(2), qh, ()));
                }
                "wl_data_device_manager" => {
                    state.data_manager = Some(registry.bind(name, version.min(3), qh, ()));
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "wl_output" => {
                    let _output: wl_output::WlOutput =
                        registry.bind(name, version.min(2), qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Mode {
            flags: WEnum::Value(flags),
            width,
            height,
            ..
        } = event
        {
            if flags.contains(wl_output::Mode::Current) {
                state.output_size = Some((width, height));
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
            if capabilities.contains(wl_seat::Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_inside = true;
                state.pointer_pos = (surface_x as f32, surface_y as f32);
                state.pointer_serial = serial;
                state.update_hover();
            }
            wl_pointer::Event::Leave { .. } => {
                state.pointer_inside = false;
                state.app.chrome.hover = None;
                state.app.hover = None;
                state.needs_redraw = true;
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_pos = (surface_x as f32, surface_y as f32);
                state.update_hover();
                if state.app.field_dragging {
                    if let Some(frame) = state.frame.as_ref() {
                        let x = surface_x as f32;
                        if let Some(index) = field_index_at(&state.app.chrome, &frame.layout, state.chrome.fonts(), x) {
                            state.app.field_drag(index);
                            state.needs_redraw = true;
                        }
                    }
                }
                if state.app.band_motion(surface_x as f32, surface_y as f32, &state.ui_hits) {
                    state.needs_redraw = true;
                }
                if state.app.drag_motion(surface_x as f32, surface_y as f32) {
                    state.needs_redraw = true;
                    state.start_file_drag(qh);
                }
            }
            wl_pointer::Event::Button {
                serial,
                button,
                state: WEnum::Value(button_state),
                ..
            } => {
                if button_state == wl_pointer::ButtonState::Released && button == 0x110 {
                    let (x, y) = state.pointer_pos;
                    let mods = state.modifiers();
                    state.app.field_dragging = false;
                    state.app.release(x, y, &state.ui_hits, mods);
                    // A release reaching us means the compositor refused the drag.
                    state.end_file_drag();
                    state.needs_redraw = true;
                }
                if button_state == wl_pointer::ButtonState::Pressed {
                    state.input_serial = serial;
                    if state.app.prompt.is_none() && state.app.menu.is_none() {
                        state.app.toast = None;
                    }
                    let (x, y) = state.pointer_pos;
                    let mods = state.modifiers();
                    if button == 0x110 {
                        // Client-side borders: the compositor negotiates the new
                        // geometry and sends a configure event with the result.
                        if !state.maximized {
                            if let Some(edge) = resize_edge(x, y, state.width as f32, state.height as f32) {
                                if let (Some(seat), Some(toplevel)) =
                                    (state.seat.as_ref(), state.toplevel.as_ref())
                                {
                                    toplevel.resize(seat, serial, edge);
                                    return;
                                }
                            }
                        }
                        state.pointer_serial = serial;
                        state.press_serial = serial;
                    }
                    if let Some(frame) = state.frame.as_ref() {
                        let focus_before = state.app.chrome.focus;
                        let command = state.app.click(
                            x,
                            y,
                            button,
                            state.now_ms(),
                            mods,
                            &frame.hits,
                            &state.ui_hits,
                        );
                        let focus = state.app.chrome.focus;
                        if button == 0x110 && focus == focus_before {
                            let on_field = matches!(
                                jiuxiao_ui::window::hit_test(&frame.hits, x, y),
                                Some(ChromeAction::FocusAddress | ChromeAction::FocusSearch)
                            );
                            let index = field_index_at(&state.app.chrome, &frame.layout, state.chrome.fonts(), x);
                            if let (true, Some(index)) = (on_field, index) {
                                let now = state.now_ms();
                                state.app.field_press(index, now, mods.shift);
                            }
                        }
                        state.handle_command(command);
                    }
                    state.needs_redraw = true;
                }
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                if axis == wl_pointer::Axis::VerticalScroll {
                    state.app.scroll_by(value as f32 * 4.0);
                    state.needs_redraw = true;
                }
            }
            _ => {}
        }
    }
}

fn resize_edge(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Option<xdg_toplevel::ResizeEdge> {
    let margin = 6.0;
    let left = x <= margin;
    let right = x >= width - margin;
    let top = y <= margin;
    let bottom = y >= height - margin;
    use xdg_toplevel::ResizeEdge;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
                match unsafe {
                    xkb::Keymap::new_from_fd(
                        &context,
                        fd,
                        size as usize,
                        xkb::KEYMAP_FORMAT_TEXT_V1,
                        xkb::KEYMAP_COMPILE_NO_FLAGS,
                    )
                } {
                    Ok(Some(keymap)) => {
                        let xkb_state = xkb::State::new(&keymap);
                        state.xkb_context = Some(context);
                        state.xkb_keymap = Some(keymap);
                        state.xkb_state = Some(xkb_state);
                    }
                    _ => {
                        state.app.toast = Some(tr("无法加载键盘布局").into());
                    }
                }
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(xkb_state) = state.xkb_state.as_mut() {
                    xkb_state.update_mask(
                        mods_depressed,
                        mods_latched,
                        mods_locked,
                        0,
                        0,
                        group,
                    );
                }
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(key_state),
                ..
            } => {
                let pressed = key_state == wl_keyboard::KeyState::Pressed;
                let code = xkb::Keycode::new(key + 8);
                let mut repeats = false;
                if let Some(xkb_state) = state.xkb_state.as_mut() {
                    let direction = if pressed { xkb::KeyDirection::Down } else { xkb::KeyDirection::Up };
                    xkb_state.update_key(code, direction);
                    // Navigation and typing repeat; destructive keys and Ctrl shortcuts do not.
                    let sym: u32 = xkb_state.key_get_one_sym(code).into();
                    repeats = xkb_state.get_keymap().key_repeats(code)
                        && ![xkb::keysyms::KEY_Return, xkb::keysyms::KEY_Delete, xkb::keysyms::KEY_Escape].contains(&sym)
                        && !xkb_state.mod_name_is_active("Control", xkb::STATE_MODS_EFFECTIVE);
                }
                if pressed {
                    state.input_serial = serial;
                    state.repeat = repeats.then(|| (key, Instant::now() + Duration::from_millis(state.repeat_delay)));
                    state.press(key);
                } else if state.repeat.is_some_and(|(held, _)| held == key) {
                    state.repeat = None;
                }
            }
            wl_keyboard::Event::Leave { .. } => {
                state.repeat = None;
                if state.remote_menu.is_none() {
                    state.app.close_menu();
                }
                state.needs_redraw = true;
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                state.repeat_rate = rate.max(0) as u64;
                state.repeat_delay = delay.max(0) as u64;
            }
            _ => {}
        }
    }
}

impl Dispatch<Placement, ()> for State {
    fn event(state: &mut Self, _: &Placement, event: jiuxiao_placement_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let jiuxiao_placement_v1::Event::Position { x, y } = event {
            state.memory.record_position(x, y);
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            state.apply_configure();
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                state.pending_size = (width > 0 && height > 0).then_some((width, height));
                state.maximized = has_state(&states, xdg_toplevel::State::Maximized as u32);
                state.resizing = has_state(&states, xdg_toplevel::State::Resizing as u32);
            }
            xdg_toplevel::Event::ConfigureBounds { width, height } => {
                if width > 0 && height > 0 {
                    state.bounds = Some((width, height));
                }
            }
            xdg_toplevel::Event::Close => state.running = false,
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(
        state: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            let id = buffer.id();
            state.buffers.retain(|candidate| candidate.id() != id);
            buffer.destroy();
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    if home_dir().as_os_str().is_empty() {
        return Err("HOME is not set".into());
    }
    let connection = Connection::connect_to_env().map_err(|error| {
        format!("cannot connect to a Wayland compositor: {error}")
    })?;
    let mut event_queue = connection.new_event_queue();
    let qh = event_queue.handle();
    connection.display().get_registry(&qh, ());

    // Before the window chrome and its labels are built.
    set_language(load_config().appearance.language);
    let mut state = State::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(picker) = picker::Picker::parse(&args) {
        state.app.start_picker(picker);
        // A dialog opens smaller than a File Manager window.
        (state.width, state.height) = (940, 600);
    } else if args.first().is_some_and(|a| a == "--show") {
        state.app.show_items(&args[1..]);
    } else if let Some(argument) = args.first() {
        state.app.open_argument(argument);
    }
    if state.app.picker.is_none() {
        state.memory = WindowMemory::load(APP_ID);
        state.floating_size = state.memory.size();
    }
    event_queue.roundtrip(&mut state)?;
    state.create_window(&qh).map_err(|error| {
        format!("cannot create the File Manager toplevel: {error}")
    })?;
    event_queue.roundtrip(&mut state)?;
    if let (Some(manager), Some(seat)) = (&state.data_manager, &state.seat) {
        state.data_device = Some(manager.get_data_device(seat, &qh, ()));
    }
    state.running = true;

    while state.running {
        if state.app.picker.as_ref().is_some_and(|p| p.result.is_some()) {
            break;
        }
        state.refresh_system_theme();
        state.expire_toast();
        state.repeat_key();
        if state.app.poll_transfer() {
            state.needs_redraw = true;
        }
        state.publish_text(&qh);
        state.publish_clipboard(&qh);
        state.poll_incoming();
        if let Some(stream) = view::send_context_menu(&mut state.app) {
            state.remote_menu = Some(stream);
            state.needs_redraw = true;
        }
        if let Some(stream) = state.remote_menu.as_mut() {
            let mut reply = [0u8; 16];
            match std::io::Read::read(stream, &mut reply) {
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                result => {
                    let length = result.unwrap_or(0);
                    let choice = std::str::from_utf8(&reply[..length]).ok().and_then(|s| s.trim().parse().ok());
                    state.remote_menu = None;
                    state.app.finish_remote_menu(choice);
                    // "Open with" follows at once; send it before drawing.
                    state.remote_menu = view::send_context_menu(&mut state.app);
                    state.needs_redraw = true;
                }
            }
        }
        if state.needs_redraw && state.configured {
            state.draw(&qh, &connection)?;
            if state.app.reveal_selection() {
                state.needs_redraw = true;
            }
        }
        // A full outgoing buffer is transient backpressure, not a reason to
        // exit: wayland-client reports it as WouldBlock and expects the caller
        // to retry. Treating it as fatal made the window vanish whenever the
        // compositor was busy.
        match event_queue.flush() {
            Err(wayland_client::backend::WaylandError::Io(error))
                if error.kind() == std::io::ErrorKind::WouldBlock => {}
            result => result?,
        }
        if event_queue.dispatch_pending(&mut state)? > 0 {
            continue;
        }
        let Some(guard) = event_queue.prepare_read() else {
            continue;
        };
        let wait = THEME_POLL_INTERVAL
            .saturating_sub(state.last_theme_check.elapsed())
            .as_millis()
            .min(i32::MAX as u128) as i32;
        let mut poll_fd = libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Wait for Wayland input, but wake up at the theme poll interval so a
        // Control Center change reaches an already-running File Manager.
        // Wake early for the progress bar and for key repeat.
        let mut wait = wait;
        if state.app.transfer.is_some() {
            wait = wait.min(100);
        }
        if !state.incoming.is_empty() {
            wait = wait.min(50);
        }
        if state.remote_menu.is_some() {
            wait = wait.min(16);
        }
        if let Some((_, next)) = state.repeat {
            wait = wait.min(next.saturating_duration_since(Instant::now()).as_millis() as i32 + 1);
        }
        let ready = unsafe { libc::poll(&mut poll_fd, 1, wait) };
        if ready > 0 {
            guard.read()?;
            event_queue.dispatch_pending(&mut state)?;
        } else {
            drop(guard);
        }
    }
    state.app.stop_transfer();
    if let Some(picker) = &state.app.picker {
        let Some(paths) = picker.result.as_ref().filter(|p| !p.is_empty()) else {
            std::process::exit(1);
        };
        use std::{io::Write, os::unix::ffi::OsStrExt};
        let mut out = std::io::stdout().lock();
        write!(out, "{}\0", picker.filter)?;
        for path in paths {
            out.write_all(path.as_os_str().as_bytes())?;
            out.write_all(b"\0")?;
        }
    }
    Ok(())
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore PlacementManager);
