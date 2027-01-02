use std::{ffi::CString, io::{Read, Write}, os::fd::{FromRawFd, OwnedFd}, sync::mpsc, os::fd::{AsFd, AsRawFd}, time::{Duration, Instant}};
use jiuxiao_protocols::placement_client::{
    jiuxiao_placement_manager_v1::JiuxiaoPlacementManagerV1 as PlacementManager,
    jiuxiao_placement_v1::{self, JiuxiaoPlacementV1 as Placement},
};
use jiuxiao_core::window_state::{fit, has_state, WindowMemory};
use jiuxiao_gfx::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use jiuxiao_gpu::WaylandGpu;
use wayland_client::{delegate_noop, protocol::*, Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use xkbcommon::xkb;
use jiuxiao_ui::window::{ChromeAction, ChromeHit, ChromeLayout, ChromeTab, ChromeTheme, WindowChrome, WindowChromeState};
use jiuxiao_ui::{controls::menu::{ContextMenu, Item, Outcome}, symbols::Symbol, typography::Fonts};
use wayland_protocols::wp::text_input::zv3::client::{zwp_text_input_manager_v3::ZwpTextInputManagerV3 as ImeMgr, zwp_text_input_v3 as ti};

const MIME: &str = "text/plain;charset=utf-8";

#[derive(Clone, Copy)]
enum Act { Copy, Paste, NewTab, CloseTab }
struct Tab { pty: i32, term: vt100::Parser }

const PAD: i32 = 14;
const CW: i32 = 9;
const CH: i32 = 20;

const APP_ID: &str = "org.jiuxiao.terminal";
const DEFAULT_SIZE: (i32, i32) = (820, 520);
const MIN_SIZE: (i32, i32) = (400, 260);

struct App {
    tabs: Vec<Tab>,
    cur: usize,
    chrome: WindowChrome,
    hits: Vec<ChromeHit>,
    hover: Option<ChromeAction>,
    dark: bool,
    head: i32,
    fonts: Vec<fontdue::Font>,
    ui: Fonts,
    menu: ContextMenu<Act>,
    sel: Option<((u16, u16), (u16, u16))>,
    drag: Option<(u16, u16)>,
    serial: u32,
    ddm: Option<wl_data_device_manager::WlDataDeviceManager>,
    device: Option<wl_data_device::WlDataDevice>,
    offer: Option<wl_data_offer::WlDataOffer>,
    clip: String,
    paste_tx: mpsc::Sender<String>,
    ime_mgr: Option<ImeMgr>,
    ime: Option<ti::ZwpTextInputV3>,
    preedit: String,
    next_preedit: String,
    commit: String,
    size: (i32, i32),
    pointer: (f64, f64),
    shm: Option<wl_shm::WlShm>,
    gpu: Option<WaylandGpu>,
    comp: Option<wl_compositor::WlCompositor>,
    seat: Option<wl_seat::WlSeat>,
    surface: Option<wl_surface::WlSurface>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    top: Option<xdg_toplevel::XdgToplevel>,
    xkb: Option<xkb::State>,
    repeat: Option<(u32, Instant, Vec<u8>)>,
    maximized: bool,
    floating: (i32, i32),
    bounds: Option<(i32, i32)>,
    memory: WindowMemory,
    placement_manager: Option<PlacementManager>,
    ready: bool,
    dirty: bool,
    running: bool,
}

fn rrect(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: (u8, u8, u8)) {
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.quad_to(x + w, y, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.quad_to(x + w, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.quad_to(x, y + h, x, y + h - r);
    b.line_to(x, y + r);
    b.quad_to(x, y, x + r, y);
    b.close();
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(c.0, c.1, c.2, 255));
    paint.anti_alias = true;
    if let Some(path) = b.finish() {
        p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn c(color: Color) -> (u8, u8, u8) {
    let c = color.to_color_u8();
    (c.red(), c.green(), c.blue())
}

fn dark_setting() -> bool {
    jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0.dark_mode(false)
}

fn rgb(c: vt100::Color, default: (u8, u8, u8)) -> (u8, u8, u8) {
    const BASE: [(u8, u8, u8); 16] = [
        (60, 64, 76), (255, 107, 107), (90, 214, 140), (247, 196, 90), (77, 159, 255), (190, 140, 255), (70, 205, 215), (205, 210, 220),
        (110, 116, 130), (255, 140, 140), (130, 232, 170), (255, 215, 130), (125, 185, 255), (210, 170, 255), (120, 225, 235), (255, 255, 255),
    ];
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => (r, g, b),
        vt100::Color::Idx(i) if i < 16 => BASE[i as usize],
        vt100::Color::Idx(i) if i < 232 => {
            let n = i - 16;
            let v = |x: u8| if x == 0 { 0 } else { 55 + x * 40 };
            (v(n / 36), v(n / 6 % 6), v(n % 6))
        }
        vt100::Color::Idx(i) => { let v = 8 + (i - 232) * 10; (v, v, v) }
    }
}

impl App {
    fn send(&mut self, bytes: &[u8]) {
        let Some(t) = self.tabs.get_mut(self.cur) else { return };
        t.term.set_scrollback(0);
        let mut rest = bytes;
        while !rest.is_empty() {
            // SAFETY: rest is a valid buffer and pty an open descriptor.
            let n = unsafe { libc::write(t.pty, rest.as_ptr().cast(), rest.len()) };
            if n <= 0 { break; }
            rest = &rest[n as usize..];
        }
        self.dirty = true;
    }

    fn grid(&self) -> (u16, u16) {
        (((self.size.1 - self.head - PAD) / CH).max(3) as u16, ((self.size.0 - PAD * 2) / CW).max(10) as u16)
    }

    fn resize(&mut self) {
        let (rows, cols) = self.grid();
        self.sel = None;
        for t in &mut self.tabs {
            t.term.set_size(rows, cols);
            let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
            // SAFETY: valid winsize for an open pty.
            unsafe { libc::ioctl(t.pty, libc::TIOCSWINSZ, &ws) };
        }
    }

    fn new_tab(&mut self, argv: Vec<String>) {
        let argv: Result<Vec<_>, _> = argv.into_iter().map(CString::new).collect();
        let Ok(Ok(pty)) = argv.map(spawn) else { return };
        let (rows, cols) = self.grid();
        self.tabs.push(Tab { pty, term: vt100::Parser::new(rows, cols, 2000) });
        self.cur = self.tabs.len() - 1;
        self.resize();
        self.dirty = true;
    }

    fn close_tab(&mut self, i: usize) {
        // SAFETY: the descriptor belongs to the removed tab only.
        unsafe { libc::close(self.tabs.remove(i).pty) };
        if self.cur > i || self.cur >= self.tabs.len() { self.cur = self.cur.saturating_sub(1); }
        self.running &= !self.tabs.is_empty();
        self.sel = None;
        self.dirty = true;
    }

    fn act(&mut self, act: Act, qh: &QueueHandle<Self>) {
        match act {
            Act::Copy => {
                let (Some((a, b)), Some(m), Some(d)) = (self.sel, &self.ddm, &self.device) else { return };
                let (a, b) = if a <= b { (a, b) } else { (b, a) };
                self.clip = self.tabs[self.cur].term.screen().contents_between(a.0, a.1, b.0, b.1 + 1);
                let source = m.create_data_source(qh, ());
                source.offer(MIME.into());
                d.set_selection(Some(&source), self.serial);
            }
            Act::Paste => {
                let Some(offer) = &self.offer else { return };
                let mut fd = [0; 2];
                // SAFETY: fd has room for two descriptors, each owned exactly once below.
                if unsafe { libc::pipe2(fd.as_mut_ptr(), libc::O_CLOEXEC) } != 0 { return; }
                let (read, write) = unsafe { (std::fs::File::from_raw_fd(fd[0]), OwnedFd::from_raw_fd(fd[1])) };
                offer.receive(MIME.into(), write.as_fd());
                let tx = self.paste_tx.clone();
                std::thread::spawn(move || {
                    let mut text = String::new();
                    let mut read = read;
                    if read.read_to_string(&mut text).is_ok() { let _ = tx.send(text); }
                });
            }
            Act::NewTab => self.new_tab(vec![shell()]),
            Act::CloseTab => self.close_tab(self.cur),
        }
        self.dirty = true;
    }

    fn cell_at(&self) -> (u16, u16) {
        let (rows, cols) = self.grid();
        let row = ((self.pointer.1 as i32 - self.head) / CH).clamp(0, rows as i32 - 1);
        let col = ((self.pointer.0 as i32 - PAD) / CW).clamp(0, cols as i32 - 1);
        (row as u16, col as u16)
    }

    /// The system window chrome: the same tabs and caption buttons as other apps.
    fn chrome_state(&self) -> WindowChromeState {
        let tabs = (1..=self.tabs.len()).map(|n| {
            let mut tab = ChromeTab::home(format!("Terminal {n}"));
            tab.closeable = true;
            tab.icon = jiuxiao_ui::window::TabIcon::App("org.jiuxiao.terminal".into());
            tab
        });
        WindowChromeState { dark: self.dark, tabs: tabs.collect(), active_tab: self.cur, hover: self.hover.clone(),
            show_toolbar: false, square_corners: self.maximized, ..Default::default() }
    }

    fn text(&self, p: &mut Pixmap, ch: char, x: i32, y: i32, c: (u8, u8, u8)) {
        let font = self.fonts.iter().find(|f| f.lookup_glyph_index(ch) != 0).unwrap_or(&self.fonts[0]);
        let (m, bits) = font.rasterize(ch, 15.0);
        let (px, py) = (x + m.xmin, y + 15 - m.height as i32 - m.ymin);
        p.blend_coverage(px, py, m.width, m.height, &bits, Color::from_rgba8(c.0, c.1, c.2, 255));
    }

    fn draw(&mut self, qh: &QueueHandle<Self>, connection: &Connection) -> Result<(), Box<dyn std::error::Error>> {
        let (w, h) = self.size;
        let state = self.chrome_state();
        let frame = self.chrome.render(&state, w, h).ok_or("size")?;
        let mut p = frame.pixmap;
        self.hits = frame.hits;
        let theme = ChromeTheme::for_mode(self.dark);
        let (bg, ink, accent) = (c(theme.window_bg), c(theme.text), c(theme.accent));
        // The terminal has no address bar: its screen starts where that header row would.
        let top = frame.layout.header.y;
        self.hits.retain(|hit| hit.rect.y < top);
        let radius = if self.maximized { 0.0 } else { 12.0 };
        rrect(&mut p, 0.0, top, w as f32, h as f32 - top, radius, bg);
        rrect(&mut p, 0.0, top, w as f32, radius, 0.0, bg);
        let Some(tab) = self.tabs.get(self.cur) else { return Ok(()) };
        let screen = tab.term.screen();
        let (rows, cols) = screen.size();
        for row in 0..rows {
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else { continue };
                let (x, y) = (PAD + col as i32 * CW, self.head + row as i32 * CH);
                let mut fg = rgb(cell.fgcolor(), ink);
                // Bright ANSI colours need darkening on a light background.
                if !self.dark && cell.fgcolor() != vt100::Color::Default { fg = (fg.0 / 3 * 2, fg.1 / 3 * 2, fg.2 / 3 * 2); }
                let mut back = rgb(cell.bgcolor(), bg);
                let cursor = !screen.hide_cursor() && screen.scrollback() == 0 && screen.cursor_position() == (row, col);
                if cell.inverse() { std::mem::swap(&mut fg, &mut back); }
                if let Some((a, b)) = self.sel {
                    if (row, col) >= a.min(b) && (row, col) <= a.max(b) { back = c(theme.selected); }
                }
                if cursor { back = accent; fg = bg; }
                if back != bg {
                    rrect(&mut p, x as f32, y as f32, CW as f32, CH as f32, if cursor { 2.0 } else { 0.0 }, back);
                }
                for ch in cell.contents().chars().filter(|c| *c != ' ') {
                    self.text(&mut p, ch, x, y + 1, fg);
                }
            }
        }
        let at = screen.cursor_position();
        let (cx, cy) = (PAD + at.1 as i32 * CW, self.head + at.0 as i32 * CH);
        let mut x = cx;
        for ch in self.preedit.chars() {
            // CJK and full-width forms take two cells.
            let cell = if ch >= '\u{2e80}' { CW * 2 } else { CW };
            rrect(&mut p, x as f32, cy as f32, cell as f32, CH as f32, 0.0, c(theme.selected));
            rrect(&mut p, x as f32, (cy + CH - 2) as f32, cell as f32, 2.0, 0.0, accent);
            self.text(&mut p, ch, x, cy + 1, ink);
            x += cell;
        }
        if let Some(ime) = &self.ime {
            ime.set_cursor_rectangle(cx, cy, CW, CH);
            ime.commit();
        }
        self.menu.draw(&mut p, self.dark, &self.ui);
        if self.gpu.is_none() {
            if let Some(surface) = &self.surface {
                let display = connection.display().id().as_ptr() as *mut std::ffi::c_void;
                match WaylandGpu::new(display, surface.id(), w, h) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => eprintln!(
                        "jiuxiao-terminal: GPU presentation unavailable ({error}); using wl_shm"
                    ),
                }
            }
        }
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
            if gpu.present(&mut p) {
                return Ok(());
            }
        }
        let mut pixels = p.take();
        for px in pixels.chunks_exact_mut(4) { px.swap(0, 2); }
        let mut file = tempfile::tempfile()?;
        file.write_all(&pixels)?;
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else { return Ok(()) };
        let pool = shm.create_pool(file.as_fd(), w * h * 4, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        Ok(())
    }

    fn key(&mut self, code: u32) -> Option<Vec<u8>> {
        let state = self.xkb.as_ref()?;
        let key = xkb::Keycode::new(code + 8);
        let sym = state.key_get_one_sym(key).raw();
        let alt = state.mod_name_is_active(xkb::MOD_NAME_ALT, xkb::STATE_MODS_EFFECTIVE);
        let fixed: Option<&[u8]> = match sym {
            0xff0d | 0xff8d => Some(b"\r"), 0xff08 => Some(b"\x7f"), 0xff09 => Some(b"\t"), 0xfe20 => Some(b"\x1b[Z"), 0xff1b => Some(b"\x1b"),
            0xff52 => Some(b"\x1b[A"), 0xff54 => Some(b"\x1b[B"), 0xff53 => Some(b"\x1b[C"), 0xff51 => Some(b"\x1b[D"),
            0xff50 => Some(b"\x1b[H"), 0xff57 => Some(b"\x1b[F"), 0xffff => Some(b"\x1b[3~"), 0xff55 => Some(b"\x1b[5~"), 0xff56 => Some(b"\x1b[6~"),
            _ => None,
        };
        let mut out = match fixed { Some(f) => f.to_vec(), None => state.key_get_utf8(key).into_bytes() };
        if out.is_empty() { return None; }
        if alt { out.insert(0, 0x1b); }
        Some(out)
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(a: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_compositor" => a.comp = Some(r.bind(name, 4, q, ())),
                "wl_shm" => a.shm = Some(r.bind(name, 1, q, ())),
                "wl_seat" => a.seat = Some(r.bind(name, 5, q, ())),
                "wl_data_device_manager" => a.ddm = Some(r.bind(name, 3, q, ())),
                "zwp_text_input_manager_v3" => a.ime_mgr = Some(r.bind(name, 1, q, ())),
                "jiuxiao_placement_manager_v1" => a.placement_manager = Some(r.bind(name, 1, q, ())),
                "xdg_wm_base" => a.shell = Some(r.bind(name, version.min(4), q, ())),
                _ => {}
            }
        }
    }
}
impl Dispatch<Placement, ()> for App {
    fn event(a: &mut Self, _: &Placement, event: jiuxiao_placement_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let jiuxiao_placement_v1::Event::Position { x, y } = event {
            a.memory.record_position(x, y);
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for App {
    fn event(_: &mut Self, s: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e { s.pong(serial); }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for App {
    fn event(a: &mut Self, s: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e { s.ack_configure(serial); a.ready = true; a.dirty = true; }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(a: &mut Self, _: &xdg_toplevel::XdgToplevel, e: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            xdg_toplevel::Event::Configure { width, height, states } => {
                a.maximized = has_state(&states, xdg_toplevel::State::Maximized as u32);
                a.size = if width > 0 && height > 0 { (width, height) } else { fit(a.floating, MIN_SIZE, a.bounds) };
                if !a.maximized { a.floating = a.size; }
                a.memory.record(a.size, a.maximized, has_state(&states, xdg_toplevel::State::Resizing as u32));
                a.resize();
            }
            xdg_toplevel::Event::ConfigureBounds { width, height } => a.bounds = Some((width, height)),
            xdg_toplevel::Event::Close => a.running = false,
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(_: &mut Self, s: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) { s.get_pointer(q, ()); }
            if c.contains(wl_seat::Capability::Keyboard) { s.get_keyboard(q, ()); }
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(a: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        match e {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                a.pointer = (surface_x, surface_y);
                if a.menu.motion(surface_x as f32, surface_y as f32) { a.dirty = true; }
                let (px, py) = (surface_x as f32, surface_y as f32);
                let hover = a.hits.iter().rev().find(|h| h.rect.contains(px, py)).map(|h| h.action.clone());
                if hover != a.hover { a.hover = hover; a.dirty = true; }
                if let Some(start) = a.drag {
                    let end = a.cell_at();
                    if end != start { a.sel = Some((start, end)); a.dirty = true; }
                }
            }
            wl_pointer::Event::Axis { value, .. } => {
                if let Some(t) = a.tabs.get_mut(a.cur) {
                    let now = t.term.screen().scrollback() as i64;
                    let max = t.term.screen().size().0 as i64;
                    t.term.set_scrollback((now - (value / 5.0) as i64).clamp(0, max) as usize);
                    a.sel = None;
                    a.dirty = true;
                }
            }
            wl_pointer::Event::Button { serial, button, state: WEnum::Value(state), .. } => {
                if state == wl_pointer::ButtonState::Released { a.drag = None; return; }
                a.serial = serial;
                a.dirty = true;
                let (x, y) = (a.pointer.0 as i32, a.pointer.1 as i32);
                if a.menu.is_open() {
                    match a.menu.press(x as f32, y as f32) {
                        Outcome::Chosen(act) => return a.act(act, q),
                        Outcome::Consumed => return,
                        Outcome::Outside => {}
                    }
                }
                if button == 0x111 {
                    let mut copy = Item::new("Sao chép", Symbol::Copy, Act::Copy);
                    copy.enabled = a.sel.is_some();
                    let mut paste = Item::new("Dán", Symbol::Paste, Act::Paste);
                    paste.enabled = a.offer.is_some();
                    let items = vec![copy, paste, Item::new("Tab mới", Symbol::Plus, Act::NewTab), Item::new("Đóng tab", Symbol::Close, Act::CloseTab)];
                    a.menu.open(x as f32, y as f32, items, (a.size.0 as f32, a.size.1 as f32), &a.ui);
                    return;
                }
                if button != 0x110 { return; }
                a.sel = None;
                if y >= a.head { a.drag = Some(a.cell_at()); return; }
                let (px, py) = (x as f32, y as f32);
                match a.hits.iter().rev().find(|h| h.rect.contains(px, py)).map(|h| h.action.clone()) {
                    Some(ChromeAction::ActivateTab(i) | ChromeAction::ActivateHiddenTab(i)) => a.cur = i,
                    Some(ChromeAction::CloseTab(i)) => a.close_tab(i),
                    Some(ChromeAction::NewTab) => a.act(Act::NewTab, q),
                    Some(ChromeAction::MinimizeWindow) => { if let Some(t) = &a.top { t.set_minimized(); } }
                    Some(ChromeAction::CloseWindow) => a.running = false,
                    Some(ChromeAction::ToggleMaximizeWindow) => {
                        // `maximized` follows the compositor's configure.
                        if let Some(t) = &a.top { if a.maximized { t.unset_maximized() } else { t.set_maximized() } }
                    }
                    _ => { if let (Some(t), Some(seat)) = (&a.top, &a.seat) { t._move(seat, serial); } }
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(a: &mut Self, _: &wl_keyboard::WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        match e {
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
                // SAFETY: the compositor supplies a keymap fd of the given size.
                let map = unsafe { xkb::Keymap::new_from_fd(&ctx, fd, size as usize, xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS) };
                a.xkb = map.ok().flatten().map(|m| xkb::State::new(&m));
            }
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(s) = &mut a.xkb { s.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group); }
            }
            wl_keyboard::Event::Key { serial, key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } => {
                a.serial = serial;
                if a.menu.close() { a.dirty = true; }
                if let Some(s) = &a.xkb {
                    let on = |m| s.mod_name_is_active(m, xkb::STATE_MODS_EFFECTIVE);
                    let (ctrl, shift) = (on(xkb::MOD_NAME_CTRL), on(xkb::MOD_NAME_SHIFT));
                    let sym = s.key_get_one_sym(xkb::Keycode::new(key + 8)).raw();
                    if ctrl && (sym == 0xff09 || sym == 0xfe20) && !a.tabs.is_empty() {
                        a.cur = (a.cur + if shift { a.tabs.len() - 1 } else { 1 }) % a.tabs.len();
                        a.sel = None;
                        a.dirty = true;
                        return;
                    }
                    let act = match (ctrl && shift, sym) {
                        (true, 0x43 | 0x63) => Some(Act::Copy),
                        (true, 0x56 | 0x76) => Some(Act::Paste),
                        (true, 0x54 | 0x74) => Some(Act::NewTab),
                        (true, 0x57 | 0x77) => Some(Act::CloseTab),
                        _ => None,
                    };
                    if let Some(act) = act { return a.act(act, q); }
                }
                if let Some(bytes) = a.key(key) {
                    a.send(&bytes);
                    a.repeat = Some((key, Instant::now() + Duration::from_millis(400), bytes));
                }
            }
            wl_keyboard::Event::Key { key, .. } => { if a.repeat.as_ref().is_some_and(|r| r.0 == key) { a.repeat = None; } }
            wl_keyboard::Event::Leave { .. } => a.repeat = None,
            _ => {}
        }
    }
}
impl Dispatch<wl_data_device::WlDataDevice, ()> for App {
    fn event(a: &mut Self, _: &wl_data_device::WlDataDevice, e: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_device::Event::Selection { id } = e { a.offer = id; }
    }
    wayland_client::event_created_child!(App, wl_data_device::WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ())]);
}
impl Dispatch<wl_data_source::WlDataSource, ()> for App {
    fn event(a: &mut Self, s: &wl_data_source::WlDataSource, e: wl_data_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_data_source::Event::Send { fd, .. } => {
                let text = a.clip.clone();
                std::thread::spawn(move || { let _ = std::fs::File::from(fd).write_all(text.as_bytes()); });
            }
            wl_data_source::Event::Cancelled => s.destroy(),
            _ => {}
        }
    }
}
impl Dispatch<ti::ZwpTextInputV3, ()> for App {
    fn event(a: &mut Self, t: &ti::ZwpTextInputV3, e: ti::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            ti::Event::Enter { .. } => {
                t.enable();
                t.set_content_type(ti::ContentHint::None, ti::ContentPurpose::Terminal);
                t.commit();
            }
            ti::Event::Leave { .. } => { t.disable(); t.commit(); a.preedit.clear(); a.dirty = true; }
            ti::Event::PreeditString { text, .. } => a.next_preedit = text.unwrap_or_default(),
            ti::Event::CommitString { text } => a.commit = text.unwrap_or_default(),
            ti::Event::Done { .. } => {
                let commit = std::mem::take(&mut a.commit);
                let preedit = std::mem::take(&mut a.next_preedit);
                if !commit.is_empty() { a.send(commit.as_bytes()); }
                // Repaint only on change, so the cursor rectangle commit cannot loop.
                if preedit != a.preedit { a.preedit = preedit; a.dirty = true; }
            }
            _ => {}
        }
    }
}
delegate_noop!(App: ignore wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(App: ignore wl_data_offer::WlDataOffer);
delegate_noop!(App: ignore ImeMgr);
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(_: &mut Self, b: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e { b.destroy(); }
    }
}

/// Starts `argv` (or the user's shell) on a new pseudo terminal.
fn spawn(argv: Vec<CString>) -> std::io::Result<i32> {
    let mut ptrs: Vec<_> = argv.iter().map(|a| a.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    let mut fd = -1;
    // SAFETY: single-threaded here; the child only execs or exits.
    unsafe {
        match libc::forkpty(&mut fd, std::ptr::null_mut(), std::ptr::null(), std::ptr::null()) {
            -1 => Err(std::io::Error::last_os_error()),
            0 => { libc::execvp(ptrs[0], ptrs.as_ptr()); libc::_exit(127) }
            _ => { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC); Ok(fd) }
        }
    }
}

fn shell() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "-e") { args.remove(0); }
    if args.is_empty() { args.push(shell()); }
    std::env::set_var("TERM", "xterm-256color");
    let load = |paths: &[&str]| paths.iter().find_map(|p| std::fs::read(p).ok())
        .and_then(|b| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok());
    let mut fonts = vec![load(&["/usr/share/fonts/TTF/DejaVuSansMono.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]).ok_or("cần cài ttf-dejavu")?];
    fonts.extend(load(&["/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]));
    fonts.push(fontdue::Font::from_bytes(&include_bytes!("../../../assets/fonts/NotoSansSC-Regular-subset.otf")[..], fontdue::FontSettings::default())?);
    let (paste_tx, paste_rx) = mpsc::channel::<String>();
    let conn = Connection::connect_to_env()?;
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let head = ChromeLayout::new(&WindowChromeState { show_toolbar: false, ..Default::default() }, 820.0, 520.0).header.y as i32 + 10;
    let memory = WindowMemory::load(APP_ID);
    let size = memory.size().unwrap_or(DEFAULT_SIZE);
    let mut app = App { floating: size, bounds: None, memory, placement_manager: None, tabs: Vec::new(), cur: 0, chrome: WindowChrome::new(Vec::new()), hits: Vec::new(), hover: None, dark: dark_setting(), head, fonts, ui: Fonts::new(), menu: ContextMenu::default(), sel: None, drag: None, serial: 0,
        ddm: None, device: None, offer: None, clip: String::new(), paste_tx, ime_mgr: None, ime: None, preedit: String::new(), next_preedit: String::new(), commit: String::new(),
            size, pointer: (0.0, 0.0), shm: None, gpu: None, comp: None, seat: None,
        surface: None, shell: None, top: None, xkb: None, repeat: None, maximized: false, ready: false, dirty: false, running: true };
    queue.roundtrip(&mut app)?;
    let (Some(comp), Some(shell)) = (&app.comp, &app.shell) else { return Err("compositor thiếu xdg_wm_base".into()) };
    let surface = comp.create_surface(&qh, ());
    let top = shell.get_xdg_surface(&surface, &qh, ()).get_toplevel(&qh, ());
    top.set_title("Terminal".into());
    top.set_app_id(APP_ID.into());
    if let Some(manager) = &app.placement_manager {
        let placement = manager.get_placement(&top, &qh, ());
        if let Some((x, y)) = app.memory.position() {
            placement.restore(x, y);
        }
    }
    if app.memory.maximized() {
        top.set_maximized();
    }
    surface.commit();
    app.surface = Some(surface);
    app.top = Some(top);
    if let Some(seat) = &app.seat {
        app.device = app.ddm.as_ref().map(|m| m.get_data_device(seat, &qh, ()));
        app.ime = app.ime_mgr.as_ref().map(|m| m.get_text_input(seat, &qh, ()));
    }
    app.new_tab(args);
    let mut checked = Instant::now();
    let mut buf = [0u8; 8192];
    while app.running {
        // A full outgoing buffer is transient backpressure, not a reason to
        // exit: wayland-client reports it as WouldBlock and expects the caller
        // to retry. Treating it as fatal makes the terminal vanish whenever
        // the compositor is busy.
        match queue.flush() {
            Err(wayland_client::backend::WaylandError::Io(error))
                if error.kind() == std::io::ErrorKind::WouldBlock => {}
            result => result?,
        }
        if let Some(guard) = queue.prepare_read() {
            let mut fds = vec![libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 }];
            fds.extend(app.tabs.iter().map(|t| libc::pollfd { fd: t.pty, events: libc::POLLIN, revents: 0 }));
            let wait = if app.repeat.is_some() { 20 } else { 100 };
            // SAFETY: fds holds valid pollfds.
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) };
            // Backwards, so closing a tab keeps the earlier indexes valid.
            for i in (0..app.tabs.len()).rev() {
                if fds[i + 1].revents == 0 { continue; }
                // SAFETY: buf is writable for its length.
                let n = unsafe { libc::read(app.tabs[i].pty, buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 { app.close_tab(i); continue; }
                app.tabs[i].term.process(&buf[..n as usize]);
                app.dirty = true;
            }
            if fds[0].revents != 0 { guard.read()?; }
        }
        // SAFETY: reaps exited shells without blocking.
        unsafe { while libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) > 0 {} }
        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            let dark = dark_setting();
            if dark != app.dark { app.dark = dark; app.dirty = true; }
        }
        while let Ok(text) = paste_rx.try_recv() {
            let text = text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "");
            let bracket = app.tabs.get(app.cur).is_some_and(|t| t.term.screen().bracketed_paste());
            app.send(if bracket { format!("\x1b[200~{text}\x1b[201~") } else { text }.as_bytes());
        }
        queue.dispatch_pending(&mut app)?;
        if let Some((_, at, bytes)) = app.repeat.clone() {
            if Instant::now() >= at {
                app.send(&bytes);
                if let Some(r) = &mut app.repeat { r.1 = Instant::now() + Duration::from_millis(33); }
            }
        }
        if app.ready && std::mem::take(&mut app.dirty) { app.draw(&qh, &conn)?; }
    }
    Ok(())
}
delegate_noop!(App: ignore PlacementManager);
