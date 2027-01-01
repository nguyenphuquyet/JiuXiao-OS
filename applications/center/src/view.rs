//! What the center shows and what each widget does. No Wayland here, so the
//! whole window can be rendered and driven from tests.

use std::{path::PathBuf, time::Instant};

use jiuxiao_core::i18n::{tr, trf};
use jiuxiao_gfx::{Color, Pixmap};
use jiuxiao_system::{files, mpris, notifications};
use jiuxiao_ui::{
    controls::{
        harmony::{self, ButtonKind},
        interact::{Event, Key, Role},
        material,
        widgets::{Frame, UiState},
    },
    themes::{palette, parse_hex, Palette},
    tokens::{MaterialTokens, MotionTokens},
    typography::{FontWeight, Fonts, TextAlign},
    window::RectF,
};

const DND: u32 = 1;
const TABS: u32 = 2; // 2, 3, 4
const PLAYBACK: u32 = 5; // 5, 6, 7
const CLEAR: u32 = 8;
const CONFIRM: u32 = 9; // 9 cancel, 10 empty
const TOAST: u32 = 11;
const TITLE_TEXT: u32 = 12;
const MEDIA_TEXT: u32 = 13;
const EMPTY_TEXT: u32 = 14;
const ERROR_TEXT: u32 = 15;
/// Notification `n` owns `ROWS + 3n` (row), `+1` (dismiss) and `+2` (action).
const ROWS: u32 = 1000;

const ROW: f32 = 60.0;
const LIST_TOP: f32 = 268.0;
const FOOTER: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Notifications,
    Recent,
    Trash,
}

/// What the view shows, refreshed by the host.
#[derive(Default)]
pub struct Data {
    pub notices: Vec<notifications::Notification>,
    pub notices_available: bool,
    pub do_not_disturb: bool,
    pub playing: Option<mpris::Playing>,
    pub recent: Vec<PathBuf>,
    pub trash: Vec<files::Trashed>,
    pub disk: Option<(u64, u64)>,
}

/// Work for the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    ToggleDnd,
    Dismiss(u32),
    DismissAll,
    Invoke(u32, String),
    Media(u32),
    Open(PathBuf),
    EmptyTrash,
    Close,
}

pub struct Center {
    pub data: Data,
    pub ui: UiState,
    pub dark: bool,
    pub accent: String,
    pub failed: bool,
    fonts: Fonts,
    tab: Tab,
    scroll: usize,
    visible: usize,
    confirming: bool,
    /// Popups the user already closed.
    seen: Vec<u32>,
}

fn name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

impl Center {
    pub fn new(dark: bool, accent: String, reduce_motion: bool) -> Self {
        let mut ui = UiState::default();
        ui.anim.motion = MotionTokens::from_reduce_motion(reduce_motion);
        Self { data: Data::default(), ui, dark, accent, failed: false, fonts: Fonts::new(),
            tab: Tab::Notifications, scroll: 0, visible: 0, confirming: false, seen: Vec::new() }
    }

    fn len(&self) -> usize {
        match self.tab {
            Tab::Notifications => self.data.notices.len(),
            Tab::Recent => self.data.recent.len(),
            Tab::Trash => self.data.trash.len(),
        }
    }

    fn row_id(&self, index: usize) -> u32 {
        match self.tab {
            Tab::Notifications => ROWS + 3 * self.data.notices[index].id,
            // File ids are the index in the whole list.
            _ => ROWS + 3 * index as u32,
        }
    }

    pub fn scroll_by(&mut self, rows: isize) {
        let max = self.len().saturating_sub(self.visible.max(1));
        self.scroll = self.scroll.saturating_add_signed(rows).min(max);
    }

    /// Scroll before the focus would leave the visible rows.
    fn follow_focus(&mut self, key: Key) {
        let forward = matches!(key, Key::Tab | Key::Down | Key::Right);
        let back = matches!(key, Key::BackTab | Key::Up | Key::Left);
        if !(forward || back) || self.len() == 0 || self.visible == 0 {
            return;
        }
        let edge = if forward { self.scroll + self.visible - 1 } else { self.scroll };
        if edge >= self.len() {
            return;
        }
        let first = self.row_id(edge);
        let in_row = self.ui.nodes.iter().filter(|n| n.id >= first && n.id < first + 3).map(|n| n.id);
        let last = if forward { in_row.last() } else { in_row.take(1).last() };
        if last.is_some() && self.ui.input.focus == last {
            self.scroll_by(if forward { 1 } else { -1 });
        }
    }

    pub fn key(&mut self, key: Key, size: (u32, u32), now: Instant) -> Option<Command> {
        let before = self.scroll;
        self.follow_focus(key);
        if before != self.scroll {
            // Lay out the new rows so the key can reach them.
            self.render(size.0, size.1, now);
        }
        let event = self.ui.key(key)?;
        self.handle(event)
    }

    pub fn handle(&mut self, event: Event) -> Option<Command> {
        let id = match event {
            Event::Activate(id) => id,
            Event::Dismiss if self.confirming => {
                self.confirming = false;
                return None;
            }
            Event::Dismiss => return Some(Command::Close),
            _ => return None,
        };
        match id {
            DND => Some(Command::ToggleDnd),
            CLEAR if self.tab == Tab::Trash => {
                self.confirming = true;
                None
            }
            CLEAR => Some(Command::DismissAll),
            TOAST => {
                let now = Instant::now();
                self.seen.extend(self.data.notices.iter()
                    .filter(|n| n.popup_until.is_none_or(|t| t > now)).map(|n| n.id));
                None
            }
            id if (TABS..TABS + 3).contains(&id) => {
                self.tab = [Tab::Notifications, Tab::Recent, Tab::Trash][(id - TABS) as usize];
                self.scroll = 0;
                None
            }
            id if (PLAYBACK..PLAYBACK + 3).contains(&id) => Some(Command::Media(id - PLAYBACK)),
            id if id == CONFIRM || id == CONFIRM + 1 => {
                self.confirming = false;
                self.ui.anim.forget(CONFIRM);
                (id == CONFIRM + 1).then_some(Command::EmptyTrash)
            }
            id if id >= ROWS => {
                let (row, part) = ((id - ROWS) / 3, (id - ROWS) % 3);
                match self.tab {
                    Tab::Notifications => {
                        let notice = self.data.notices.iter().find(|n| n.id == row)?;
                        match part {
                            1 => Some(Command::Dismiss(row)),
                            2 => Some(Command::Invoke(row, notice.actions.first()?.0.clone())),
                            _ => Some(Command::Invoke(row, "default".into())),
                        }
                    }
                    Tab::Recent => self.data.recent.get(row as usize).cloned().map(Command::Open),
                    Tab::Trash => None,
                }
            }
            _ => None,
        }
    }

    pub fn render(&mut self, width: u32, height: u32, now: Instant) -> Pixmap {
        let p = palette(self.dark, parse_hex(&self.accent, [10, 89, 247]));
        let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("window size");
        pm.fill(if self.dark { Color::from_rgba8(24, 25, 28, 255) } else { p.panel });
        self.scroll_by(0);
        let mut ui = std::mem::take(&mut self.ui);
        let fonts = std::mem::replace(&mut self.fonts, Fonts::new());
        let mut frame = ui.frame(&mut pm, &fonts, &p, now);
        self.paint(&mut frame, &p, width as f32, height as f32, now);
        frame.finish();
        self.ui = ui;
        self.fonts = fonts;
        pm
    }

    fn paint(&mut self, ui: &mut Frame, p: &Palette, w: f32, h: f32, now: Instant) {
        let inner = w - 32.0;
        let text = |ui: &mut Frame, id: u32, s: &str, x: f32, cy: f32, size: f32, colour: Color| {
            let shown = ui.fonts.fit(FontWeight::Regular, s, size, w - x - 16.0);
            ui.fonts.draw_centered(ui.pm, FontWeight::Regular, &shown, x, cy, size, colour, TextAlign::Left);
            ui.text_node(id, RectF::new(x, cy - size, w - x - 16.0, size * 2.0), s);
        };
        text(ui, TITLE_TEXT, tr("通知中心"), 16.0, 28.0, 20.0, p.text);
        ui.switch_row(DND, RectF::new(16.0, 48.0, inner, 40.0), tr("勿扰模式"), self.data.do_not_disturb);

        // Media card.
        let materials = MaterialTokens::default();
        let card = RectF::new(16.0, 96.0, inner, 120.0);
        material::apply(ui.pm, card, materials.widget(p.dark), 1.0);
        match &self.data.playing {
            Some(song) => {
                let label = if song.artist.is_empty() { song.title.clone() }
                    else { format!("{} · {}", song.title, song.artist) };
                text(ui, MEDIA_TEXT, &label, 32.0, 120.0, 14.0, p.text);
                if song.length > 0 {
                    harmony::progress(ui.pm, p, 32.0, 142.0, inner - 32.0,
                        song.position as f32 / song.length as f32);
                }
                let play = if song.playing { tr("暂停") } else { tr("播放") };
                ui.playback(PLAYBACK, w * 0.5, 182.0, song.playing, [tr("上一首"), play, tr("下一首")]);
            }
            None => text(ui, MEDIA_TEXT, tr("没有正在播放的媒体"), 32.0, 156.0, 14.0, p.text_muted),
        }

        let selected = self.tab as usize;
        ui.segmented(TABS, RectF::new(16.0, 228.0, inner, 32.0), &[tr("通知"), tr("最近使用"), tr("回收站")], selected);

        // List.
        self.visible = ((h - LIST_TOP - FOOTER) / ROW).max(0.0) as usize;
        self.scroll_by(0);
        let shown = self.scroll..self.len().min(self.scroll + self.visible);
        for (slot, index) in shown.enumerate() {
            let id = self.row_id(index);
            let y = LIST_TOP + ROW * slot as f32;
            // New notifications slide in.
            let t = if self.tab == Tab::Notifications { ui.anim().enter((id, 3), now) } else { 1.0 };
            let row = RectF::new(16.0 + 24.0 * (1.0 - t), y, inner, ROW - 8.0);
            harmony::card(ui.pm, p, row);
            match self.tab {
                Tab::Notifications => {
                    let n = &self.data.notices[index];
                    let action = n.actions.first();
                    let reserved = if action.is_some() { 140.0 } else { 44.0 };
                    let title = format!("{} · {}", n.app, n.title);
                    ui.list_item(id, RectF::new(row.x, row.y, row.width - reserved, row.height), &title, &n.body);
                    if let Some((_, label)) = action {
                        ui.button(id + 2, RectF::new(row.x + row.width - 136.0, row.y + 10.0, 92.0, 32.0),
                            label, ButtonKind::Normal, true);
                    }
                    ui.glyph_button(id + 1, RectF::new(row.x + row.width - 40.0, row.y + 10.0, 32.0, 32.0),
                        "×", tr("关闭通知"));
                }
                Tab::Recent => {
                    let path = &self.data.recent[index];
                    let folder = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    ui.list_item(id, row, &name(path), &folder);
                }
                Tab::Trash => {
                    let item = &self.data.trash[index];
                    let origin = item.origin.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
                    ui.list_item(id, row, &item.name, &origin);
                }
            }
        }
        if self.len() == 0 {
            let message = match self.tab {
                Tab::Notifications if !self.data.notices_available => tr("通知服务已被占用"),
                Tab::Notifications => tr("没有通知"),
                Tab::Recent => tr("没有最近文件"),
                Tab::Trash => tr("回收站是空的"),
            };
            text(ui, EMPTY_TEXT, message, 32.0, LIST_TOP + 32.0, 14.0, p.text_muted);
        }

        // Footer: list action and disk usage.
        let footer = h - FOOTER;
        if self.tab != Tab::Recent {
            let label = if self.tab == Tab::Trash { tr("清空回收站") } else { tr("全部清除") };
            let kind = if self.tab == Tab::Trash { ButtonKind::Danger } else { ButtonKind::Normal };
            ui.button(CLEAR, RectF::new(16.0, footer + 12.0, 150.0, 36.0), label, kind, self.len() > 0);
        }
        if let Some((used, total)) = self.data.disk {
            let s = trf("已使用 {0} / {1}", &[&gigabytes(used), &gigabytes(total)]);
            ui.fonts.draw_centered(ui.pm, FontWeight::Regular, &s, w - 16.0, footer + 22.0, 12.0,
                p.text_muted, TextAlign::Right);
            harmony::progress(ui.pm, p, w - 196.0, footer + 40.0, 180.0, used as f32 / total.max(1) as f32);
        }
        if self.failed {
            text(ui, ERROR_TEXT, tr("无法完成操作"), 16.0, h - 6.0, 12.0, Color::from_rgba8(232, 64, 38, 255));
        }

        // Popup for the newest notification, unless its row is already on screen.
        let popup = self.data.notices.iter()
            .find(|n| n.popup_until.is_some_and(|t| t > now) && !self.seen.contains(&n.id));
        match popup {
            Some(n) if self.tab != Tab::Notifications && !self.confirming => {
                let t = ui.anim().enter((TOAST, 3), now);
                let r = RectF::new(16.0, h - FOOTER - 92.0 + 16.0 * (1.0 - t), inner, 72.0);
                ui.cover(r);
                material::apply(ui.pm, r, materials.notification(p.dark), t);
                let title = format!("{} · {}", n.app, n.title);
                ui.list_item(TOAST, RectF::new(r.x + 8.0, r.y + 8.0, r.width - 16.0, r.height - 16.0),
                    &title, &n.body);
            }
            _ => ui.anim().forget(TOAST),
        }

        if self.confirming {
            let count = self.data.trash.len().to_string();
            ui.confirm(CONFIRM, RectF::new(0.0, 0.0, w, h), tr("清空回收站？"),
                &trf("{0} 个项目将被永久删除", &[&count]), tr("取消"), tr("清空"));
        }
    }

    /// Role lookup used by the host for assistive-technology requests.
    pub fn accepts(&self, id: u32) -> bool {
        self.ui.nodes.iter().any(|n| n.id == id && !n.disabled && n.role != Role::Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (440, 640);

    fn center() -> Center {
        let mut c = Center::new(false, "#0A59F7".into(), true);
        let mut store = notifications::Store::default();
        for i in 0..12 {
            store.add(0, "app", &format!("n{i}"), "body", &["reply".into(), "Reply".into()], 0, Instant::now());
        }
        c.data.notices = store.items;
        c.data.notices_available = true;
        c.data.trash = vec![files::Trashed { name: "old.txt".into(), origin: None }];
        c.data.recent = (0..12).map(|i| PathBuf::from(format!("/tmp/file{i}"))).collect();
        c.render(SIZE.0, SIZE.1, Instant::now());
        c
    }

    fn press(c: &mut Center, key: Key) -> Option<Command> {
        let out = c.key(key, SIZE, Instant::now());
        c.render(SIZE.0, SIZE.1, Instant::now());
        out
    }

    fn tab_to(c: &mut Center, id: u32) {
        for _ in 0..200 {
            if c.ui.input.focus == Some(id) {
                return;
            }
            press(c, Key::Tab);
        }
        panic!("widget {id} is not reachable");
    }

    #[test]
    fn keyboard_reaches_every_notification_including_offscreen() {
        let mut c = center();
        let oldest = c.data.notices.last().unwrap().id;
        tab_to(&mut c, ROWS + 3 * oldest);
        assert_eq!(press(&mut c, Key::Enter), Some(Command::Invoke(oldest, "default".into())));
        press(&mut c, Key::Tab);
        press(&mut c, Key::Tab);
        assert_eq!(press(&mut c, Key::Enter), Some(Command::Dismiss(oldest)));
    }

    #[test]
    fn keyboard_scrolls_the_file_list() {
        let mut c = center();
        c.handle(Event::Activate(TABS + 1));
        c.render(SIZE.0, SIZE.1, Instant::now());
        tab_to(&mut c, ROWS);
        for _ in 0..11 {
            press(&mut c, Key::Down);
        }
        assert_eq!(press(&mut c, Key::Enter), Some(Command::Open("/tmp/file11".into())));
    }

    #[test]
    fn emptying_the_trash_needs_confirmation() {
        let mut c = center();
        c.handle(Event::Activate(TABS + 2));
        c.render(SIZE.0, SIZE.1, Instant::now());
        tab_to(&mut c, CLEAR);
        assert_eq!(press(&mut c, Key::Enter), None);
        assert_eq!(c.ui.input.focus, Some(CONFIRM), "starts on cancel");
        assert_eq!(press(&mut c, Key::Enter), None);
        tab_to(&mut c, CLEAR);
        press(&mut c, Key::Enter);
        press(&mut c, Key::Tab);
        assert_eq!(press(&mut c, Key::Enter), Some(Command::EmptyTrash));
        assert_eq!(press(&mut c, Key::Escape), Some(Command::Close));
    }

    #[test]
    fn node_ids_are_unique() {
        let c = center();
        let mut ids: Vec<u32> = c.ui.nodes.iter().map(|n| n.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), c.ui.nodes.len());
        assert!(c.accepts(DND) && !c.accepts(TITLE_TEXT));
    }
}
