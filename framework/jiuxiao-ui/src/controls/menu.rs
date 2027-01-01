//! The system default context menu.
//!
//! An app keeps one [`ContextMenu`], calls `open` on right click, forwards
//! pointer and key events, and calls `draw` last so it sits on top.
use jiuxiao_gfx::Pixmap;

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    typography::{FontWeight, Fonts, TextAlign},
    window::{ChromeTheme, RectF},
};

pub const WIDTH: f32 = 224.0;
pub const ITEM_HEIGHT: f32 = 30.0;

pub struct Row<'a> {
    pub label: &'a str,
    pub icon: Symbol,
    pub shortcut: Option<&'a str>,
    pub enabled: bool,
    pub checked: bool,
}

/// Width that shows every label and shortcut in full.
pub fn width(rows: &[Row], fonts: &Fonts) -> f32 {
    rows.iter()
        .map(|row| {
            let shortcut = row.shortcut.map_or(0.0, |s| fonts.measure(FontWeight::Regular, s, 11.0) + 24.0);
            fonts.measure(FontWeight::Regular, row.label, 13.0) + shortcut + 56.0
        })
        .fold(WIDTH, f32::max)
        .ceil()
}

pub fn height(rows: usize) -> f32 {
    12.0 + rows as f32 * ITEM_HEIGHT
}

/// Panel bounds for a menu opened at `(x, y)`, flipped to stay on screen.
pub fn place(x: f32, y: f32, rows: &[Row], screen: (f32, f32), fonts: &Fonts) -> RectF {
    let (w, h) = (width(rows, fonts), height(rows.len()));
    // The corner sits on the pointer tip; flip to the other side when out of room.
    let left = if x + w <= screen.0 { x } else { (x - w).max(0.0) };
    let top = if y + h <= screen.1 { y } else { (y - h).max(0.0) };
    RectF::new(left, top, w, h)
}

/// Panel bounds for the menu of one item. It depends only on the item, never
/// on where inside it was clicked: beside an icon or tile, below a wide row.
pub fn place_beside(item: RectF, rows: &[Row], screen: (f32, f32), fonts: &Fonts) -> RectF {
    let (w, h) = (width(rows, fonts), height(rows.len()));
    let (left, top) = if item.width > WIDTH {
        let top = if item.bottom() + 4.0 + h <= screen.1 - 8.0 { item.bottom() + 4.0 } else { item.y - h - 4.0 };
        (item.x + 40.0, top)
    } else {
        let left = if item.right() + 4.0 + w <= screen.0 - 8.0 { item.right() + 4.0 } else { item.x - w - 4.0 };
        (left, item.y.min(screen.1 - h - 8.0))
    };
    RectF::new(left.min(screen.0 - w - 8.0).max(8.0), top.max(8.0), w, h)
}

pub fn row_rect(panel: RectF, index: usize) -> RectF {
    RectF::new(panel.x + 4.0, panel.y + 6.0 + index as f32 * ITEM_HEIGHT, panel.width - 8.0, ITEM_HEIGHT)
}

pub fn draw(pixmap: &mut Pixmap, panel: RectF, rows: &[Row], hover: Option<usize>, theme: &ChromeTheme, fonts: &Fonts) {
    let RectF { x, y, width, height } = panel;
    paint::fill_rounded_rect(pixmap, x, y, width, height, 12.0, theme.header);
    paint::stroke_rounded_rect(pixmap, x + 0.5, y + 0.5, width - 1.0, height - 1.0, 12.0, theme.field_border, 1.0);
    for (index, row) in rows.iter().enumerate() {
        let rect = row_rect(panel, index);
        let mid = rect.y + rect.height * 0.5;
        if row.enabled && hover == Some(index) {
            paint::fill_rounded_rect(pixmap, rect.x, rect.y, rect.width, rect.height, 8.0, theme.hover);
        }
        let color = if row.enabled { theme.text } else { theme.text_disabled };
        let (icon, tint) = if row.checked { (Symbol::Check, theme.accent) } else { (row.icon, color) };
        symbols::draw(pixmap, icon, rect.x + 16.0, mid, 14.0, tint, fonts);
        let reserved = row.shortcut.map_or(0.0, |s| fonts.measure(FontWeight::Regular, s, 11.0) + 24.0);
        let label = fonts.fit(FontWeight::Regular, row.label, 13.0, (rect.width - 44.0 - reserved).max(40.0));
        fonts.draw_centered(pixmap, FontWeight::Regular, &label, rect.x + 34.0, mid, 13.0, color, TextAlign::Left);
        if let Some(shortcut) = row.shortcut {
            fonts.draw_centered(pixmap, FontWeight::Regular, shortcut, rect.right() - 10.0, mid, 11.0, theme.text_disabled, TextAlign::Right);
        }
    }
}

#[derive(Debug, Clone)]
pub struct Item<A> {
    pub label: String,
    pub icon: Symbol,
    pub shortcut: Option<std::borrow::Cow<'static, str>>,
    pub enabled: bool,
    pub checked: bool,
    pub action: A,
}

impl<A> Item<A> {
    pub fn new(label: impl Into<String>, icon: Symbol, action: A) -> Self {
        Self { label: label.into(), icon, shortcut: None, enabled: true, checked: false, action }
    }

    fn row(&self) -> Row<'_> {
        Row { label: &self.label, icon: self.icon, shortcut: self.shortcut.as_deref(), enabled: self.enabled, checked: self.checked }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome<A> {
    /// An enabled entry was picked; the menu is now closed.
    Chosen(A),
    /// The press landed on the panel; nothing else should react to it.
    Consumed,
    /// The press was outside (or no menu was open); handle it normally.
    Outside,
}

/// State and input handling of the default menu.
#[derive(Debug, Clone)]
pub struct ContextMenu<A> {
    items: Vec<Item<A>>,
    panel: RectF,
    hover: Option<usize>,
}

impl<A> Default for ContextMenu<A> {
    fn default() -> Self {
        Self { items: Vec::new(), panel: RectF::new(0.0, 0.0, 0.0, 0.0), hover: None }
    }
}

impl<A: Clone> ContextMenu<A> {
    pub fn is_open(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        let p = self.panel;
        self.is_open() && x >= p.x && x < p.right() && y >= p.y && y < p.y + p.height
    }

    pub fn open(&mut self, x: f32, y: f32, items: Vec<Item<A>>, screen: (f32, f32), fonts: &Fonts) {
        let rows: Vec<Row> = items.iter().map(Item::row).collect();
        self.panel = place(x, y, &rows, screen, fonts);
        self.items = items;
        self.hover = None;
    }

    /// Open the menu of an item, anchored to the item instead of the pointer.
    pub fn open_beside(&mut self, item: RectF, items: Vec<Item<A>>, screen: (f32, f32), fonts: &Fonts) {
        let rows: Vec<Row> = items.iter().map(Item::row).collect();
        self.panel = place_beside(item, &rows, screen, fonts);
        self.items = items;
        self.hover = None;
    }

    /// Returns true if a menu was open.
    pub fn close(&mut self) -> bool {
        let open = self.is_open();
        self.items.clear();
        self.hover = None;
        open
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.items.len()).find(|&i| {
            let r = row_rect(self.panel, i);
            x >= r.x && x < r.right() && y >= r.y && y < r.y + r.height
        })
    }

    /// Returns true when the highlight moved and a repaint is needed.
    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        let hover = self.row_at(x, y);
        std::mem::replace(&mut self.hover, hover) != hover
    }

    pub fn press(&mut self, x: f32, y: f32) -> Outcome<A> {
        if !self.is_open() {
            return Outcome::Outside;
        }
        let p = self.panel;
        if !(x >= p.x && x < p.right() && y >= p.y && y < p.y + p.height) {
            self.close();
            return Outcome::Outside;
        }
        match self.row_at(x, y) {
            Some(i) if self.items[i].enabled => self.choose(i),
            _ => Outcome::Consumed,
        }
    }

    /// Arrow keys: move to the next enabled entry, wrapping around.
    pub fn step(&mut self, down: bool) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let mut i = self.hover.unwrap_or(if down { n - 1 } else { 0 });
        for _ in 0..n {
            i = (i + if down { 1 } else { n - 1 }) % n;
            if self.items[i].enabled {
                self.hover = Some(i);
                return;
            }
        }
    }

    /// Enter key.
    pub fn activate(&mut self) -> Outcome<A> {
        match self.hover {
            Some(i) => self.choose(i),
            None => Outcome::Consumed,
        }
    }

    fn choose(&mut self, index: usize) -> Outcome<A> {
        let action = self.items[index].action.clone();
        self.close();
        Outcome::Chosen(action)
    }

    pub fn draw(&self, pixmap: &mut Pixmap, dark: bool, fonts: &Fonts) {
        if self.is_open() {
            let rows: Vec<Row> = self.items.iter().map(Item::row).collect();
            draw(pixmap, self.panel, &rows, self.hover, &ChromeTheme::for_mode(dark), fonts);
        }
    }
}

/// Protocol that lets an app ask the compositor to show the default menu, so
/// it is the only one on screen, above every window and the taskbar.
///
/// Request: one `icon \t enabled \t checked \t shortcut \t label` line per
/// entry, then an empty line. Reply: the chosen index, or `-` when dismissed.
pub mod remote {
    use super::{Row, Symbol};
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        path::PathBuf,
    };

    const ICONS: &[Symbol] = &[
        Symbol::Document, Symbol::ArrowUp, Symbol::Copy, Symbol::Delete, Symbol::Eye, Symbol::Folder,
        Symbol::FolderFill, Symbol::Grid, Symbol::Info, Symbol::List, Symbol::Paste, Symbol::Pin,
        Symbol::PinFill, Symbol::Plus, Symbol::Preview, Symbol::Refresh, Symbol::Rename,
        Symbol::Scissors, Symbol::Sort,
    ];

    /// Where the compositor should put an app's menu.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Anchor {
        /// At the pointer (blank areas).
        Pointer,
        /// Beside an item, given as an offset from the pointer and a size.
        Item { dx: f32, dy: f32, width: f32, height: f32 },
        /// Where the previous menu was, for a follow-up menu.
        Previous,
    }

    impl Anchor {
        fn header(self) -> String {
            match self {
                Self::Pointer => String::new(),
                Self::Item { dx, dy, width, height } => format!("@{dx}\t{dy}\t{width}\t{height}\n"),
                Self::Previous => "@\n".into(),
            }
        }

        fn parse(header: &str) -> Self {
            let n: Vec<f32> = header.split('\t').filter_map(|v| v.parse().ok()).collect();
            match n[..] {
                [dx, dy, width, height] => Self::Item { dx, dy, width, height },
                _ => Self::Previous,
            }
        }
    }

    pub struct Entry {
        pub icon: Symbol,
        pub enabled: bool,
        pub checked: bool,
        pub shortcut: String,
        pub label: String,
    }

    pub fn socket_path(display: &str) -> Option<PathBuf> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
        Some(PathBuf::from(dir).join(format!("jiuxiao-menu-{display}.sock")))
    }

    /// Returns `None` when the compositor has no menu service.
    pub fn request(rows: &[Row], anchor: Anchor) -> Option<UnixStream> {
        let path = socket_path(&std::env::var("WAYLAND_DISPLAY").ok()?)?;
        let mut stream = UnixStream::connect(path).ok()?;
        let mut text = anchor.header();
        for row in rows {
            let icon = ICONS.iter().position(|s| *s == row.icon).unwrap_or(0);
            let label = row.label.replace(['\t', '\n'], " ");
            text += &format!("{icon}\t{}\t{}\t{}\t{label}\n", u8::from(row.enabled), u8::from(row.checked), row.shortcut.unwrap_or(""));
        }
        text.push('\n');
        stream.write_all(text.as_bytes()).ok()?;
        stream.set_nonblocking(true).ok()?;
        Some(stream)
    }

    pub fn read_request(stream: &UnixStream) -> (Anchor, Vec<Entry>) {
        let mut anchor = Anchor::Pointer;
        let mut entries = Vec::new();
        for line in BufReader::new(stream).lines().take(40) {
            let Ok(line) = line else { return (anchor, Vec::new()) };
            if let Some(header) = line.strip_prefix('@') {
                anchor = Anchor::parse(header);
                continue;
            }
            let parts: Vec<&str> = line.splitn(5, '\t').collect();
            let [icon, enabled, checked, shortcut, label] = parts[..] else { break };
            entries.push(Entry {
                icon: icon.parse().ok().and_then(|i: usize| ICONS.get(i).copied()).unwrap_or(Symbol::Document),
                enabled: enabled == "1",
                checked: checked == "1",
                shortcut: shortcut.into(),
                label: label.into(),
            });
        }
        (anchor, entries)
    }
}
