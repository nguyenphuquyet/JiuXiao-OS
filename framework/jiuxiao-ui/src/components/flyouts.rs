//! Taskbar flyouts: context menus, tray tools, input layout picker, calendar
//! and the on-screen keyboard. All of them are solid panels anchored to the
//! taskbar, so they need no GPU backdrop.

use jiuxiao_core::i18n::{tr, trf};

use crate::controls::icons::IconCache;
use jiuxiao_core::config::TaskbarPosition;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    themes::{palette, rgba},
    typography::{FontWeight, Fonts, TextAlign},
};

use super::shell::{HitRegion, OverlayFrame, OverlayKind, ShellAction, ShellSnapshot};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flyout {
    /// Right-click menu of one application.
    AppMenu {
        id: String,
        anchor_x: i32,
        /// False for windows without a desktop entry: they cannot be pinned
        /// or started again.
        installed: bool,
    },
    /// Right-click menu of the empty taskbar.
    BarMenu { anchor_x: i32 },
    /// The tray chevron: applications running without a window.
    BackgroundApps,
    InputLayouts,
    /// Month offset relative to today.
    Calendar(i32),
    Keyboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputLayout {
    #[default]
    English,
    Telex,
    Vni,
}

impl InputLayout {
    pub const ALL: [Self; 3] = [Self::English, Self::Telex, Self::Vni];

    pub const fn badge(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Telex | Self::Vni => "VI",
        }
    }

    pub const fn xkb(self) -> &'static str {
        match self {
            Self::English => "us",
            Self::Telex | Self::Vni => "vn",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::English => "English (US)",
            Self::Telex => "Tiếng Việt - Telex",
            Self::Vni => "Tiếng Việt - VNI",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::English => Self::Telex,
            Self::Telex | Self::Vni => Self::English,
        }
    }
}

struct Item {
    symbol: Symbol,
    label: String,
    action: ShellAction,
    /// Set for application rows: their icon is drawn instead of `symbol`.
    app_icon: Option<Option<String>>,
}

fn item(symbol: Symbol, label: &'static str, action: ShellAction) -> Item {
    Item { symbol, label: label.into(), action, app_icon: None }
}

struct Canvas<'a> {
    pixmap: Pixmap,
    hits: Vec<HitRegion>,
    fonts: &'a Fonts,
    hover: Option<&'a ShellAction>,
    ink: Color,
    muted: Color,
    accent: Color,
    hover_fill: Color,
    dark: bool,
}

impl Canvas<'_> {
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, action: ShellAction) {
        self.hits.push(HitRegion {
            x: x.round() as i32,
            y: y.round() as i32,
            width: w.round() as i32,
            height: h.round() as i32,
            action,
        });
    }

    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let fill = if self.dark { rgba([24, 27, 34], 255) } else { rgba([246, 249, 252], 255) };
        let border = if self.dark { rgba([255, 255, 255], 30) } else { rgba([35, 55, 64], 34) };
        paint::fill_rounded_rect(&mut self.pixmap, x, y, w, h, 16.0, fill);
        paint::stroke_rounded_rect(&mut self.pixmap, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 15.5, border, 1.0);
        self.hit(x, y, w, h, ShellAction::Consume);
    }

    fn text(&mut self, weight: FontWeight, text: &str, x: f32, cy: f32, size: f32, color: Color, align: TextAlign) {
        self.fonts
            .draw_centered(&mut self.pixmap, weight, text, x, cy, size, color, align);
    }

    fn icon(&mut self, symbol: Symbol, cx: f32, cy: f32, size: f32, color: Color) {
        symbols::draw(&mut self.pixmap, symbol, cx, cy, size, color, self.fonts);
    }

    /// A clickable rounded cell with hover (or selected) material.
    fn button(&mut self, x: f32, y: f32, w: f32, h: f32, selected: bool, action: ShellAction) {
        if selected {
            paint::fill_rounded_rect(&mut self.pixmap, x, y, w, h, 8.0, self.accent);
        } else if self.hover == Some(&action) {
            paint::fill_rounded_rect(&mut self.pixmap, x, y, w, h, 8.0, self.hover_fill);
        }
        self.hit(x, y, w, h, action);
    }
}

const ROW_H: f32 = 36.0;
const MENU_W: f32 = 224.0;
const PAD: f32 = 8.0;

fn menu_items(snapshot: &ShellSnapshot, flyout: &Flyout) -> (String, Vec<Item>) {
    match flyout {
        Flyout::AppMenu { id, installed, .. } => {
            let Some(app) = snapshot.app(id) else {
                return (String::new(), Vec::new());
            };
            let pins = super::taskbar::pinned_ids(snapshot);
            let pin_index = pins.iter().position(|pin| pin == id);
            let mut items = Vec::new();
            if *installed {
                let label = if app.running > 0 { tr("新建窗口") } else { tr("打开") };
                items.push(item(Symbol::Plus, label, ShellAction::OpenNewWindow(id.clone())));
                match pin_index {
                    // An empty list means "default pins", so the last pin stays.
                    Some(_) if pins.len() == 1 => {}
                    Some(index) => {
                        items.push(item(Symbol::PinFill, tr("从任务栏取消固定"), ShellAction::UnpinApp(id.clone())));
                        if index > 0 {
                            items.push(item(Symbol::ArrowLeft, tr("向左移动"), ShellAction::MovePin(id.clone(), -1)));
                        }
                        if index + 1 < pins.len() {
                            items.push(item(Symbol::ArrowRight, tr("向右移动"), ShellAction::MovePin(id.clone(), 1)));
                        }
                    }
                    None => items.push(item(Symbol::Pin, tr("固定到任务栏"), ShellAction::PinApp(id.clone()))),
                }
            }
            if app.running > 0 {
                items.push(item(Symbol::Minimize, tr("全部最小化"), ShellAction::MinimizeApp(id.clone())));
                items.push(item(Symbol::Close, tr("关闭所有窗口"), ShellAction::CloseApp(id.clone())));
            }
            (app.name.clone(), items)
        }
        Flyout::BarMenu { .. } => {
            let position = match snapshot.taskbar_position {
                TaskbarPosition::Bottom => item(Symbol::TaskbarTop, tr("任务栏移到顶部"), ShellAction::ToggleTaskbarPosition),
                TaskbarPosition::Top => item(Symbol::TaskbarBottom, tr("任务栏移到底部"), ShellAction::ToggleTaskbarPosition),
            };
            let search = if snapshot.show_search { tr("隐藏搜索框") } else { tr("显示搜索框") };
            let hide = if snapshot.auto_hide { tr("取消自动隐藏") } else { tr("自动隐藏任务栏") };
            (
                tr("任务栏").into(),
                vec![
                    item(Symbol::Desktop, tr("显示桌面"), ShellAction::ShowDesktop),
                    item(Symbol::TaskView, tr("任务视图"), ShellAction::OpenTaskView),
                    item(Symbol::Monitor, tr("任务管理器"), ShellAction::OpenTaskManager),
                    position,
                    item(Symbol::Search, search, ShellAction::ToggleSearchBox),
                    item(Symbol::Eye, hide, ShellAction::ToggleAutoHide),
                    item(Symbol::Settings, tr("设置"), ShellAction::OpenSettings),
                ],
            )
        }
        Flyout::BackgroundApps => (
            tr("后台应用").into(),
            snapshot
                .background_apps
                .iter()
                .filter_map(|id| snapshot.app(id))
                .map(|app| Item {
                    symbol: Symbol::View,
                    label: app.name.clone(),
                    action: ShellAction::LaunchApp(app.id.clone()),
                    app_icon: Some(app.icon.clone()),
                })
                .collect(),
        ),
        Flyout::InputLayouts => (
            tr("输入法").into(),
            InputLayout::ALL
                .iter()
                .map(|layout| {
                    let symbol = if *layout == snapshot.input_layout { Symbol::Check } else { Symbol::Keyboard };
                    item(symbol, layout.label(), ShellAction::SelectInputLayout(*layout))
                })
                .chain([item(Symbol::Settings, tr("输入法设置..."), ShellAction::OpenImeSettings)])
                .collect(),
        ),
        Flyout::Calendar(_) | Flyout::Keyboard => (String::new(), Vec::new()),
    }
}

/// Top edge of a panel of height `h` next to the taskbar.
fn panel_top(snapshot: &ShellSnapshot, height: f32, h: f32) -> f32 {
    let bar = snapshot.taskbar_height.clamp(40, 96) as f32;
    match snapshot.taskbar_position {
        TaskbarPosition::Bottom => (height - bar - h - 10.0).max(4.0),
        TaskbarPosition::Top => bar + 10.0,
    }
}

fn draw_menu(canvas: &mut Canvas, icons: &mut IconCache, snapshot: &ShellSnapshot, flyout: &Flyout, width: f32, height: f32) {
    let (title, mut items) = menu_items(snapshot, flyout);
    let header = 30.0;
    // A long list is cut to what fits beside the taskbar.
    let bar = snapshot.taskbar_height.clamp(40, 96) as f32;
    let fits = ((height - bar - 14.0 - PAD * 2.0 - header) / ROW_H).max(1.0) as usize;
    items.truncate(fits);
    let empty = *flyout == Flyout::BackgroundApps && items.is_empty();
    let h = PAD * 2.0 + header + items.len().max(usize::from(empty)) as f32 * ROW_H;
    // Grow to fit the longest translated entry.
    let menu_w = items
        .iter()
        .map(|entry| canvas.fonts.measure(FontWeight::Medium, &entry.label, 13.0) + 72.0)
        .chain(empty.then(|| canvas.fonts.measure(FontWeight::Regular, tr("没有后台运行的应用"), 13.0) + 40.0))
        .fold(MENU_W, f32::max)
        .min(360.0)
        .ceil();
    let x = match flyout {
        Flyout::AppMenu { anchor_x, .. } | Flyout::BarMenu { anchor_x } => *anchor_x as f32 - menu_w * 0.5,
        _ => width - menu_w - 150.0,
    }
    .clamp(8.0, (width - menu_w - 8.0).max(8.0));
    let y = panel_top(snapshot, height, h);
    canvas.panel(x, y, menu_w, h);
    let title = canvas.fonts.fit(FontWeight::SemiBold, &title, 13.0, menu_w - 32.0);
    canvas.text(FontWeight::SemiBold, &title, x + 16.0, y + PAD + 13.0, 13.0, canvas.muted, TextAlign::Left);
    if empty {
        let middle = y + PAD + header + ROW_H * 0.5;
        canvas.text(FontWeight::Regular, tr("没有后台运行的应用"), x + 16.0, middle, 13.0, canvas.muted, TextAlign::Left);
    }
    for (index, entry) in items.into_iter().enumerate() {
        let row = y + PAD + header + index as f32 * ROW_H;
        canvas.button(x + PAD, row + 1.0, menu_w - PAD * 2.0, ROW_H - 2.0, false, entry.action);
        match &entry.app_icon {
            Some(icon) => {
                let image = icons.get(icon.as_deref(), &entry.label, 20, canvas.fonts);
                canvas.pixmap.draw_pixmap(
                    (x + 18.0).round() as i32,
                    (row + (ROW_H - 20.0) * 0.5).round() as i32,
                    image.as_ref().as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            None => canvas.icon(entry.symbol, x + 28.0, row + ROW_H * 0.5, 16.0, canvas.ink),
        }
        let label = canvas.fonts.fit(FontWeight::Medium, &entry.label, 13.0, menu_w - 64.0);
        canvas.text(FontWeight::Medium, &label, x + 48.0, row + ROW_H * 0.5, 13.0, canvas.ink, TextAlign::Left);
    }
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 => 28 + u32::from(is_leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Weekday of a date, 0 = Monday (Sakamoto's method).
fn weekday(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sunday = (y + y / 4 - y / 100 + y / 400 + T[month as usize - 1] + day as i32).rem_euclid(7);
    (sunday as u32 + 6) % 7
}

fn shifted_month(year: i32, month: u32, offset: i32) -> (i32, u32) {
    let total = year * 12 + month as i32 - 1 + offset;
    (total.div_euclid(12), total.rem_euclid(12) as u32 + 1)
}

/// Notification card on top, date bar below. The arrow on the date bar
/// expands the month calendar, as in Windows 11.
fn draw_calendar(canvas: &mut Canvas, snapshot: &ShellSnapshot, offset: i32, width: f32, height: f32) {
    let (today_year, today_month, today_day) = snapshot.today;
    let (year, month) = shifted_month(today_year, today_month, offset);
    let expanded = snapshot.calendar_expanded;
    let cell = 40.0;
    let w = cell * 7.0 + 24.0;
    let bar_h = 52.0;
    let footer = if snapshot.battery_percent.is_some() { 30.0 } else { 8.0 };
    let date_h = if expanded { bar_h + 40.0 + 24.0 + cell * 6.0 + footer } else { bar_h };
    let gap = 8.0;
    let free = height - snapshot.taskbar_height.clamp(40, 96) as f32 - 24.0;
    let notices_h = (free - date_h - gap).clamp(96.0, 220.0);
    let h = notices_h + gap + date_h;
    let x = (width - w - 8.0).max(4.0);
    let top = panel_top(snapshot, height, h);

    canvas.panel(x, top, w, notices_h);
    canvas.text(FontWeight::SemiBold, tr("通知"), x + 18.0, top + 26.0, 14.0, canvas.ink, TextAlign::Left);
    let bell = if snapshot.dnd { Symbol::BellSlash } else { Symbol::Bell };
    canvas.button(x + w - 44.0, top + 11.0, 30.0, 30.0, snapshot.dnd, ShellAction::ToggleDoNotDisturb);
    let color = if snapshot.dnd { rgba([255, 255, 255], 255) } else { canvas.ink };
    canvas.icon(bell, x + w - 29.0, top + 26.0, 16.0, color);
    canvas.text(FontWeight::Regular, tr("暂无新通知"), x + w * 0.5, top + notices_h * 0.5 + 12.0, 13.0, canvas.muted, TextAlign::Center);

    let y = top + notices_h + gap;
    canvas.panel(x, y, w, date_h);
    let weekdays = ["一", "二", "三", "四", "五", "六", "日"].map(tr);
    let full_weekdays = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"].map(tr);
    let name = full_weekdays[weekday(today_year, today_month, today_day) as usize];
    let date = trf("{0}月{1}日 {2}", &[&today_month, &today_day, &name]);
    let middle = y + bar_h * 0.5;
    canvas.text(FontWeight::SemiBold, &date, x + 18.0, middle, 14.0, canvas.ink, TextAlign::Left);
    canvas.button(x + w - 44.0, middle - 15.0, 30.0, 30.0, false, ShellAction::ToggleCalendar);
    let arrow = if expanded { Symbol::ChevronDown } else { Symbol::ChevronUp };
    canvas.icon(arrow, x + w - 29.0, middle, 16.0, canvas.ink);
    if !expanded {
        return;
    }

    let line = if canvas.dark { rgba([255, 255, 255], 24) } else { rgba([35, 55, 64], 26) };
    paint::fill_rounded_rect(&mut canvas.pixmap, x + 14.0, y + bar_h, w - 28.0, 1.0, 0.5, line);
    let head = y + bar_h + 22.0;
    canvas.text(FontWeight::SemiBold, &trf("{0}年{1}月", &[&year, &month]), x + 18.0, head, 14.0, canvas.ink, TextAlign::Left);
    for (bx, symbol, delta) in [(x + w - 76.0, Symbol::ArrowLeft, -1), (x + w - 44.0, Symbol::ArrowRight, 1)] {
        canvas.button(bx, head - 15.0, 30.0, 30.0, false, ShellAction::CalendarMonth(delta));
        canvas.icon(symbol, bx + 15.0, head, 16.0, canvas.ink);
    }
    canvas.button(x + w - 132.0, head - 13.0, 50.0, 26.0, false, ShellAction::CalendarMonth(0));
    canvas.text(FontWeight::Medium, tr("今天"), x + w - 107.0, head, 12.0, canvas.muted, TextAlign::Center);

    let grid_x = x + 12.0;
    let week_y = head + 32.0;
    for (column, label) in weekdays.iter().enumerate() {
        canvas.text(FontWeight::Medium, label, grid_x + (column as f32 + 0.5) * cell, week_y, 12.0, canvas.muted, TextAlign::Center);
    }
    let first = weekday(year, month, 1);
    for day in 1..=days_in_month(year, month) {
        let slot = first + day - 1;
        let cx = grid_x + ((slot % 7) as f32 + 0.5) * cell;
        let cy = week_y + 16.0 + ((slot / 7) as f32 + 0.5) * cell;
        let today = offset == 0 && day == today_day;
        if today {
            paint::fill_circle(&mut canvas.pixmap, cx, cy, 16.0, canvas.accent);
        }
        let color = if today { rgba([255, 255, 255], 255) } else { canvas.ink };
        canvas.text(FontWeight::Medium, &day.to_string(), cx, cy, 13.0, color, TextAlign::Center);
    }
    if let Some(percent) = snapshot.battery_percent {
        let fy = y + date_h - footer * 0.5 - 2.0;
        canvas.icon(Symbol::Battery, x + 26.0, fy, 18.0, canvas.muted);
        canvas.text(FontWeight::Medium, &trf("电池 {0}%", &[&percent]), x + 44.0, fy, 12.0, canvas.muted, TextAlign::Left);
    }
}

/// Linux evdev key codes, row by row, with their relative widths.
const KEY_ROWS: [&[(u32, f32)]; 5] = [
    &[(1, 1.0), (2, 1.0), (3, 1.0), (4, 1.0), (5, 1.0), (6, 1.0), (7, 1.0), (8, 1.0), (9, 1.0), (10, 1.0), (11, 1.0), (12, 1.0), (13, 1.0), (14, 2.0)],
    &[(15, 1.5), (16, 1.0), (17, 1.0), (18, 1.0), (19, 1.0), (20, 1.0), (21, 1.0), (22, 1.0), (23, 1.0), (24, 1.0), (25, 1.0), (26, 1.0), (27, 1.0), (43, 1.5)],
    &[(58, 1.75), (30, 1.0), (31, 1.0), (32, 1.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (37, 1.0), (38, 1.0), (39, 1.0), (40, 1.0), (28, 2.25)],
    &[(42, 2.25), (44, 1.0), (45, 1.0), (46, 1.0), (47, 1.0), (48, 1.0), (49, 1.0), (50, 1.0), (51, 1.0), (52, 1.0), (53, 1.0), (103, 1.0), (111, 1.75)],
    &[(29, 1.75), (56, 1.25), (57, 7.5), (105, 1.0), (108, 1.0), (106, 1.0), (0, 1.5)],
];

/// Key cap text for the active layout.
fn key_label(code: u32, layout: InputLayout, shift: bool) -> &'static str {
    let fixed = match code {
        0 => tr("关闭"),
        1 => "Esc",
        14 => "⌫",
        15 => "Tab",
        28 => "Enter",
        29 => "Ctrl",
        42 => "Shift",
        56 => "Alt",
        57 => "Space",
        58 => "Caps",
        103 => "↑",
        105 => "←",
        106 => "→",
        108 => "↓",
        111 => "Del",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed;
    }
    const US: [(u32, [&str; 13]); 4] = [
        (2, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", ""]),
        (16, ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "[", "]", ""]),
        (30, ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";", "'", "", ""]),
        (44, ["z", "x", "c", "v", "b", "n", "m", ",", ".", "/", "", "", ""]),
    ];
    const UPPER: [(u32, [&str; 13]); 4] = [
        (2, ["!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "_", "+", ""]),
        (16, ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "{", "}", ""]),
        (30, ["A", "S", "D", "F", "G", "H", "J", "K", "L", ":", "\"", "", ""]),
        (44, ["Z", "X", "C", "V", "B", "N", "M", "<", ">", "?", "", "", ""]),
    ];
    if code == 43 {
        return if shift { "|" } else { "\\" };
    }
    if layout != InputLayout::English && !shift {
        const VN_MARKS: [&str; 11] = ["ă", "â", "ê", "ô", "huyền", "hỏi", "ngã", "sắc", "nặng", "đ", "-"];
        if (2..2 + VN_MARKS.len() as u32).contains(&code) {
            return VN_MARKS[(code - 2) as usize];
        }
        if code == 13 {
            return "₫";
        }
        if code == 26 {
            return "ư";
        }
        if code == 27 {
            return "ơ";
        }
    }
    let table = if shift { &UPPER } else { &US };
    for (start, row) in table {
        if (*start..*start + 13).contains(&code) {
            return row[(code - start) as usize];
        }
    }
    ""
}

fn draw_keyboard(canvas: &mut Canvas, snapshot: &ShellSnapshot, width: f32, height: f32) {
    let w = (width - 24.0).min(900.0);
    let key_h = 44.0;
    let gap = 5.0;
    let h = 16.0 + KEY_ROWS.len() as f32 * (key_h + gap) - gap;
    let x = (width - w) * 0.5;
    let y = panel_top(snapshot, height, h);
    canvas.panel(x, y, w, h);
    let cap = if canvas.dark { rgba([255, 255, 255], 22) } else { rgba([255, 255, 255], 255) };
    for (row_index, row) in KEY_ROWS.iter().enumerate() {
        let units: f32 = row.iter().map(|key| key.1).sum();
        let unit = (w - 16.0 - (row.len() - 1) as f32 * gap) / units;
        let mut kx = x + 8.0;
        let ky = y + 8.0 + row_index as f32 * (key_h + gap);
        for &(code, size) in row.iter() {
            let kw = unit * size;
            let (action, selected) = match code {
                0 => (ShellAction::CloseOverlay, false),
                42 => (ShellAction::OskShift, snapshot.osk_shift),
                29 => (ShellAction::OskCtrl, snapshot.osk_ctrl),
                56 => (ShellAction::OskAlt, snapshot.osk_alt),
                _ => (ShellAction::OskKey(code), false),
            };
            paint::fill_rounded_rect(&mut canvas.pixmap, kx, ky, kw, key_h, 8.0, cap);
            canvas.button(kx, ky, kw, key_h, selected, action);
            let color = if selected { rgba([255, 255, 255], 255) } else { canvas.ink };
            let label = key_label(code, snapshot.input_layout, snapshot.osk_shift);
            canvas.text(FontWeight::Medium, label, kx + kw * 0.5, ky + key_h * 0.5, 14.0, color, TextAlign::Center);
            kx += kw + gap;
        }
    }
}

pub fn render_flyout(
    snapshot: &ShellSnapshot,
    width: i32,
    height: i32,
    fonts: &Fonts,
    icons: &mut IconCache,
) -> Option<OverlayFrame> {
    let flyout = snapshot.flyout.as_ref()?;
    let colors = palette(snapshot.dark, snapshot.accent);
    let [r, g, b] = snapshot.accent;
    let mut canvas = Canvas {
        pixmap: Pixmap::new(width.max(1) as u32, height.max(1) as u32)?,
        hits: Vec::new(),
        fonts,
        hover: snapshot.flyout_hover.as_ref(),
        ink: colors.text,
        muted: colors.text_muted,
        accent: rgba([r, g, b], 255),
        hover_fill: if snapshot.dark { rgba([255, 255, 255], 30) } else { rgba([28, 40, 48], 22) },
        dark: snapshot.dark,
    };
    // Menus close on an outside click. The keyboard must leave the rest of the
    // desktop usable, so it has no dismiss region.
    if *flyout != Flyout::Keyboard {
        canvas.hit(0.0, 0.0, width as f32, height as f32, ShellAction::CloseOverlay);
    }
    let (w, h) = (width as f32, height as f32);
    match flyout {
        Flyout::Calendar(offset) => draw_calendar(&mut canvas, snapshot, *offset, w, h),
        Flyout::Keyboard => draw_keyboard(&mut canvas, snapshot, w, h),
        _ => draw_menu(&mut canvas, icons, snapshot, flyout, w, h),
    }
    Some(OverlayFrame {
        pixmap: canvas.pixmap,
        hits: canvas.hits,
        kind: OverlayKind::Flyout,
        panel: None,
        preview_thumbs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(snapshot: &ShellSnapshot) -> Vec<ShellAction> {
        render_flyout(snapshot, 1280, 800, &Fonts::new(), &mut IconCache::new(Vec::new()))
            .expect("flyout")
            .hits
            .into_iter()
            .map(|hit| hit.action)
            .collect()
    }

    #[test]
    fn background_menu_lists_apps_and_opens_them() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.flyout = Some(Flyout::BackgroundApps);
        assert!(!actions(&snapshot).iter().any(|a| matches!(a, ShellAction::LaunchApp(_))));
        let id = snapshot.apps[3].id.clone();
        snapshot.background_apps = vec![id.clone()];
        assert!(actions(&snapshot).contains(&ShellAction::LaunchApp(id)));
    }

    #[test]
    fn calendar_math() {
        assert_eq!(weekday(2026, 12, 29), 1, "Tuesday");
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(shifted_month(2026, 12, 1), (2027, 1));
        assert_eq!(shifted_month(2026, 1, -1), (2025, 12));
    }

    #[test]
    fn app_menu_follows_pin_state() {
        let mut snapshot = ShellSnapshot::sample(false);
        let pinned = "org.jiuxiao.notes.desktop".to_string();
        snapshot.flyout = Some(Flyout::AppMenu { id: pinned.clone(), anchor_x: 600, installed: true });
        assert!(actions(&snapshot).contains(&ShellAction::UnpinApp(pinned.clone())));
        assert!(!actions(&snapshot).contains(&ShellAction::CloseApp(pinned)));

        let running = "org.jiuxiao.editor.desktop".to_string();
        snapshot.flyout = Some(Flyout::AppMenu { id: running.clone(), anchor_x: 600, installed: true });
        let found = actions(&snapshot);
        assert!(found.contains(&ShellAction::PinApp(running.clone())));
        assert!(found.contains(&ShellAction::CloseApp(running)));
    }

    #[test]
    fn arrow_expands_the_calendar() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.flyout = Some(Flyout::Calendar(0));
        let collapsed = actions(&snapshot);
        assert!(collapsed.contains(&ShellAction::ToggleCalendar));
        assert!(!collapsed.contains(&ShellAction::CalendarMonth(1)));
        snapshot.calendar_expanded = true;
        assert!(actions(&snapshot).contains(&ShellAction::CalendarMonth(1)));
    }

    #[test]
    fn keyboard_has_no_fullscreen_dismiss_region() {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.flyout = Some(Flyout::Keyboard);
        let frame = render_flyout(&snapshot, 1280, 800, &Fonts::new(), &mut IconCache::new(Vec::new())).unwrap();
        assert!(frame.hits.iter().all(|hit| hit.height < 400));
        assert!(frame.hits.iter().any(|hit| hit.action == ShellAction::OskKey(30)));
    }
}
