//! Lock screen foreground, painted over the wallpaper.
use jiuxiao_core::i18n::tr;
use jiuxiao_gfx::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::{tokens::{harmony, SPACE_1, SPACE_4}, controls::paint, InputLayout, ShellAction, symbols::{self, Symbol}, themes::rgba, typography::{FontWeight, Fonts, TextAlign}};

pub struct LockView<'a> {
    pub time: &'a str,
    pub date: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a Pixmap>,
    /// `Some(length)` once the password field is shown.
    pub password_len: Option<usize>,
    pub status: &'a str,
    pub system: LockSystem,
    pub menu: Option<LockMenu>,
}

/// What the top bar needs to know about the machine.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct LockSystem {
    /// `None` on machines without a battery: no icon is drawn.
    pub battery: Option<u8>,
    pub wlan: bool,
    pub layout: InputLayout,
}

#[derive(Clone, Copy, PartialEq)]
pub enum LockMenu {
    Power,
    Keyboard,
    Wifi,
    Battery,
}

#[derive(Clone)]
pub enum LockAction {
    Shell(ShellAction),
    Layout(InputLayout),
}

/// Top bar buttons with their centre x. The y centre is `16u`.
fn buttons(system: &LockSystem, width: i32, u: f32) -> Vec<(LockMenu, f32)> {
    let mut list = vec![(LockMenu::Power, 26.0 * u)];
    let mut x = width as f32 - 32.0 * u;
    let battery = system.battery.map(|_| LockMenu::Battery);
    for menu in battery.into_iter().chain([LockMenu::Wifi, LockMenu::Keyboard]) {
        list.push((menu, x));
        x -= 34.0 * u;
    }
    list
}

pub fn button_at(system: &LockSystem, width: i32, height: i32, x: f32, y: f32) -> Option<LockMenu> {
    let u = height as f32 / 756.0;
    buttons(system, width, u)
        .into_iter()
        .find(|(_, bx)| (x - bx).abs() <= 17.0 * u && y <= 34.0 * u)
        .map(|(menu, _)| menu)
}

/// Rows of an open menu. A row without an action is only information.
fn rows(menu: LockMenu, system: &LockSystem) -> Vec<(String, Option<LockAction>)> {
    let shell = |label: &str, action| (label.to_owned(), Some(LockAction::Shell(action)));
    match menu {
        LockMenu::Power => vec![
            shell(tr("睡眠"), ShellAction::Sleep),
            shell(tr("重启"), ShellAction::Reboot),
            shell(tr("关机"), ShellAction::PowerOff),
        ],
        LockMenu::Wifi => vec![shell(if system.wlan { "WLAN: ON" } else { "WLAN: OFF" }, ShellAction::ToggleWlan)],
        LockMenu::Battery => vec![(format!("{}%", system.battery.unwrap_or(0)), None)],
        LockMenu::Keyboard => InputLayout::ALL
            .into_iter()
            .map(|layout| {
                let name = match layout {
                    InputLayout::English => "English",
                    InputLayout::Telex => "Telex",
                    InputLayout::Vni => "VNI",
                };
                let mark = if layout == system.layout { "• " } else { "" };
                (format!("{mark}{name}"), Some(LockAction::Layout(layout)))
            })
            .collect(),
    }
}

/// Left, top, width and row height of a menu.
fn menu_frame(menu: LockMenu, width: i32, u: f32) -> (f32, f32, f32, f32) {
    let w = 200.0 * u;
    let x = if menu == LockMenu::Power { 10.0 * u } else { width as f32 - w - 10.0 * u };
    (x, 40.0 * u, w, 36.0 * u)
}

/// The action of the menu row under the pointer.
pub fn action_at(menu: LockMenu, system: &LockSystem, width: i32, height: i32, x: f32, y: f32) -> Option<LockAction> {
    let (left, top, w, row) = menu_frame(menu, width, height as f32 / 756.0);
    if x < left || x > left + w || y < top {
        return None;
    }
    rows(menu, system).get(((y - top) / row) as usize).and_then(|(_, action)| action.clone())
}

/// Left, top, width and height of the password field.
fn field_frame(width: i32, u: f32) -> (f32, f32, f32, f32) {
    let w = 280.0 * u;
    (width as f32 * 0.5 - w * 0.5, 620.0 * u, w, harmony::CONTROL * u)
}

/// Centre and radius of the submit button inside the field.
fn submit_circle(width: i32, u: f32) -> (f32, f32, f32) {
    let (x, y, w, h) = field_frame(width, u);
    let r = harmony::CONTROL_SMALL * 0.5 * u;
    (x + w - r - (h * 0.5 - r), y + h * 0.5, r)
}

pub fn submit_at(width: i32, height: i32, x: f32, y: f32) -> bool {
    let (cx, cy, r) = submit_circle(width, height as f32 / 756.0);
    (x - cx).hypot(y - cy) <= r
}

/// HarmonyOS text field: 40 high, radius 16, brand focus ring, red on error.
fn password_field(p: &mut Pixmap, len: usize, error: bool, width: i32, u: f32, fonts: &Fonts) {
    let (x, y, w, h) = field_frame(width, u);
    let radius = harmony::RADIUS_FIELD * u;
    let ring = rgba(if error { harmony::DANGER } else { harmony::BRAND }, 255);
    paint::fill_rounded_rect(p, x, y, w, h, radius, rgba([255, 255, 255], 235));
    paint::stroke_rounded_rect(p, x, y, w, h, radius, ring, 2.0 * u);

    let (mut tx, cy) = (x + SPACE_4 * u, y + h * 0.5);
    if len == 0 {
        fonts.draw_centered(p, FontWeight::Regular, tr("密码"), tx + SPACE_1 * u, cy,
            harmony::TEXT_BODY_LARGE * u, rgba([25, 25, 28], 120), TextAlign::Left);
    }
    for _ in 0..len.min(22) {
        paint::fill_circle(p, tx + 3.5 * u, cy, 3.5 * u, rgba([25, 25, 28], 230));
        tx += 10.0 * u;
    }
    // Caret.
    paint::fill_rounded_rect(p, tx, cy - 9.0 * u, 2.0 * u, 18.0 * u, u, ring);

    let (bx, by, r) = submit_circle(width, u);
    paint::fill_circle(p, bx, by, r, rgba(harmony::BRAND, if len == 0 { 100 } else { 255 }));
    let white = rgba([255, 255, 255], 255);
    paint::draw_polyline(p, &[(bx - 6.0 * u, by), (bx + 6.0 * u, by)], white, 2.0 * u);
    paint::draw_polyline(p, &[(bx + u, by - 5.0 * u), (bx + 6.0 * u, by), (bx + u, by + 5.0 * u)], white, 2.0 * u);
}

/// Centre and radius of the clickable avatar.
pub fn avatar_circle(width: i32, height: i32) -> (f32, f32, f32) {
    (width as f32 * 0.5, height as f32 * 0.71, height as f32 * 0.052)
}

pub fn render(view: &LockView<'_>, width: i32, height: i32, fonts: &Fonts) -> Option<Pixmap> {
    let mut p = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
    // A light veil keeps text readable on bright wallpapers.
    p.fill(rgba([0, 0, 0], 80));
    let (cx, h) = (width as f32 * 0.5, height as f32);
    let u = h / 756.0;
    let white = rgba([255, 255, 255], 245);
    let cream = rgba([250, 250, 220], 240);
    let text = |p: &mut Pixmap, weight, value: &str, y: f32, px: f32, color| {
        fonts.draw_centered(p, weight, value, cx, y * u, px * u, color, TextAlign::Center);
    };
    text(&mut p, FontWeight::SemiBold, view.time, 175.0, 124.0, cream);
    text(&mut p, FontWeight::Medium, view.date, 250.0, 18.0, cream);

    let (ax, ay, r) = avatar_circle(width, height);
    paint::fill_circle(&mut p, ax, ay, r, rgba([60, 66, 80], 235));
    match view.avatar {
        Some(image) => {
            let mut mask = Mask::new(p.width(), p.height())?;
            mask.fill_path(&PathBuilder::from_circle(ax, ay, r)?, FillRule::Winding, true, Transform::identity());
            let scale = 2.0 * r / image.width().max(1) as f32;
            let paint = PixmapPaint { quality: jiuxiao_gfx::FilterQuality::Bilinear, ..Default::default() };
            p.draw_pixmap(0, 0, image.as_ref(), &paint,
                Transform::from_row(scale, 0.0, 0.0, scale, ax - r, ay - r), Some(&mask));
        }
        None => symbols::draw(&mut p, Symbol::User, ax, ay, r, white, fonts),
    }
    text(&mut p, FontWeight::SemiBold, view.name, 598.0, 18.0, white);
    if let Some(len) = view.password_len {
        password_field(&mut p, len, view.status == tr("密码错误"), width, u, fonts);
    }
    text(&mut p, FontWeight::Medium, view.status, 690.0, 14.0, white);
    for (menu, x) in buttons(&view.system, width, u) {
        let symbol = match menu {
            LockMenu::Power => Symbol::Power,
            LockMenu::Keyboard => Symbol::Keyboard,
            LockMenu::Wifi if view.system.wlan => Symbol::Wifi,
            LockMenu::Wifi => Symbol::WifiOff,
            LockMenu::Battery => Symbol::Battery,
        };
        symbols::draw(&mut p, symbol, x, 16.0 * u, 18.0 * u, white, fonts);
    }
    if let Some(menu) = view.menu {
        let items = rows(menu, &view.system);
        let (left, top, w, row) = menu_frame(menu, width, u);
        paint::fill_rounded_rect(&mut p, left, top, w, row * items.len() as f32, 10.0 * u, rgba([30, 32, 40], 235));
        for (i, (label, _)) in items.iter().enumerate() {
            let y = top + row * (i as f32 + 0.5);
            fonts.draw_centered(&mut p, FontWeight::Medium, label, left + w * 0.5, y, 15.0 * u, white, TextAlign::Center);
        }
    }
    Some(p)
}
