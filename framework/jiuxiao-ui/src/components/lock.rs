//! Lock screen foreground, painted over the wallpaper.
//!
//! Colours come from the theme palette, sizes from `tokens` and controls from
//! `controls::harmony`, so the lock screen follows the rest of the system.
use jiuxiao_gfx::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::{
    controls::{harmony, paint},
    symbols::{self, Symbol},
    themes::Palette,
    tokens::{harmony::*, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, SPACE_8},
    typography::{FontWeight, Fonts, TextAlign},
    window::geometry::RectF,
};

/// Display size for the clock, a multiple of the largest type-scale step.
const TEXT_CLOCK: f32 = TEXT_HEADLINE * 4.0;
const AVATAR_RADIUS: f32 = CONTROL;
const CARD_WIDTH: f32 = CONTROL * 8.0;
const CARD_HEIGHT: f32 = 240.0;
const MAX_DOTS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LockStatus {
    Idle,
    /// Waiting for PAM. The value is the spinner phase, 0..1.
    Checking(f32),
    Failed,
}

pub struct LockView<'a> {
    pub time: &'a str,
    pub date: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a Pixmap>,
    /// `Some(length)` once the password field is shown.
    pub password_len: Option<usize>,
    pub status: LockStatus,
    pub placeholder: &'a str,
    /// Text shown for `Checking` and `Failed`.
    pub message: &'a str,
    pub power_open: bool,
    /// Highlighted power entry, by pointer or arrow keys.
    pub power_hover: Option<usize>,
    /// Labels for sleep, restart and shut down.
    pub power_labels: [&'a str; 3],
    /// Entrance transition, 0..1.
    pub fade: f32,
}

/// The power button in the top-left corner.
pub fn power_button() -> RectF {
    RectF::new(SPACE_4, SPACE_4, CONTROL, CONTROL)
}

/// Panel and the three rows of the power menu.
pub fn power_menu() -> (RectF, [RectF; 3]) {
    let b = power_button();
    let panel = RectF::new(b.x, b.bottom() + SPACE_2, CONTROL * 6.0, CONTROL * 3.0 + SPACE_2 * 2.0);
    let rows = std::array::from_fn(|i| {
        RectF::new(panel.x + SPACE_2, panel.y + SPACE_2 + i as f32 * CONTROL,
            panel.width - SPACE_2 * 2.0, CONTROL)
    });
    (panel, rows)
}

/// Geometry shared by drawing and click handling.
#[derive(Debug, Clone, Copy)]
pub struct LockLayout {
    pub card: RectF,
    /// Centre and radius of the clickable avatar.
    pub avatar: (f32, f32, f32),
    pub field: RectF,
    /// The arrow that submits, inside the right end of the field.
    pub submit: RectF,
    name_y: f32,
    message_y: f32,
}

pub fn layout(width: i32, height: i32) -> LockLayout {
    let (w, h) = (width as f32, height as f32);
    let top = (h * 0.52).min(h - CARD_HEIGHT - SPACE_8).max(0.0).round();
    let card = RectF::new(((w - CARD_WIDTH) * 0.5).round(), top, CARD_WIDTH, CARD_HEIGHT);
    let cx = card.x + card.width * 0.5;
    let avatar_y = card.y + SPACE_6 + AVATAR_RADIUS;
    let name_y = avatar_y + AVATAR_RADIUS + SPACE_3 + SPACE_3;
    let inner = card.width - SPACE_6 * 2.0;
    let field = RectF::new(card.x + SPACE_6, name_y + SPACE_3 + SPACE_4, inner, CONTROL);
    let message_y = field.y + field.height + SPACE_2 + SPACE_2 + SPACE_1;
    let submit = RectF::new(field.x + field.width - CONTROL + SPACE_1, field.y + SPACE_1,
        CONTROL_SMALL + SPACE_1, CONTROL_SMALL + SPACE_1);
    LockLayout {
        card,
        avatar: (cx, avatar_y, AVATAR_RADIUS),
        field,
        submit,
        name_y,
        message_y,
    }
}

pub fn render(
    view: &LockView<'_>,
    p: &Palette,
    width: i32,
    height: i32,
    fonts: &Fonts,
) -> Option<Pixmap> {
    let mut pm = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
    // The scrim keeps text readable on bright wallpapers.
    pm.fill(p.shadow);
    let l = layout(width, height);
    let (ax, ay, r) = l.avatar;

    // The clock scales with the screen and always stays above the card.
    let clock = (TEXT_CLOCK * (height as f32 / 900.0).clamp(0.6, 1.6)).round();
    let clock_y = (height as f32 * 0.22)
        .min(l.card.y - clock * 0.5 - SPACE_8 * 2.0)
        .max(clock * 0.5);
    fonts.draw_centered(&mut pm, FontWeight::SemiBold, view.time, ax, clock_y,
        clock, p.text, TextAlign::Center);
    fonts.draw_centered(&mut pm, FontWeight::Medium, view.date, ax,
        clock_y + clock * 0.5 + SPACE_6, TEXT_TITLE, p.text_muted, TextAlign::Center);

    if view.password_len.is_some() {
        harmony::card(&mut pm, p, l.card);
    }

    match view.avatar {
        Some(image) => {
            let mut mask = Mask::new(pm.width(), pm.height())?;
            mask.fill_path(&PathBuilder::from_circle(ax, ay, r)?, FillRule::Winding, true,
                Transform::identity());
            let scale = 2.0 * r / image.width().max(1) as f32;
            let paint = PixmapPaint {
                quality: jiuxiao_gfx::FilterQuality::Bilinear,
                ..Default::default()
            };
            pm.draw_pixmap(0, 0, image.as_ref(), &paint,
                Transform::from_row(scale, 0.0, 0.0, scale, ax - r, ay - r), Some(&mask));
        }
        None => harmony::avatar(&mut pm, fonts, p, ax, ay, r, view.name),
    }
    let name = fonts.fit(FontWeight::SemiBold, view.name, TEXT_TITLE, l.field.width);
    fonts.draw_centered(&mut pm, FontWeight::SemiBold, &name, ax, l.name_y,
        TEXT_TITLE, p.text, TextAlign::Center);

    if let Some(len) = view.password_len {
        let dots = "\u{2022}".repeat(len.min(MAX_DOTS));
        let checking = matches!(view.status, LockStatus::Checking(_));
        harmony::text_field(&mut pm, fonts, p, l.field, &dots, view.placeholder, !checking);
        // The arrow gives way to the spinner while the password is checked.
        let (sx, sy) = l.submit.center();
        match view.status {
            LockStatus::Checking(phase) => {
                harmony::spinner(&mut pm, p, sx, sy, phase);
                fonts.draw_centered(&mut pm, FontWeight::Regular, view.message, ax,
                    l.message_y, TEXT_CAPTION, p.text_muted, TextAlign::Center);
            }
            status => {
                let (back, arrow) = if len > 0 {
                    (p.accent, p.on_accent)
                } else {
                    (p.control_bg, p.text_subtle)
                };
                paint::fill_circle(&mut pm, sx, sy, l.submit.width * 0.5, back);
                symbols::draw(&mut pm, Symbol::ArrowRight, sx, sy, TEXT_BODY_LARGE, arrow, fonts);
                if status == LockStatus::Failed {
                    harmony::validation_message(&mut pm, fonts, l.field.x, l.message_y, view.message);
                }
            }
        }
    }

    for (i, symbol) in [Symbol::Battery, Symbol::Wifi, Symbol::Keyboard].into_iter().enumerate() {
        let x = width as f32 - SPACE_8 - i as f32 * SPACE_8;
        symbols::draw(&mut pm, symbol, x, SPACE_4, TEXT_TITLE, p.text, fonts);
    }
    let b = power_button();
    let (bx, by) = b.center();
    paint::fill_circle(&mut pm, bx, by, b.width * 0.5, p.control_bg);
    symbols::draw(&mut pm, Symbol::Power, bx, by, TEXT_TITLE, p.text, fonts);
    if view.power_open {
        let (panel, rows) = power_menu();
        harmony::card(&mut pm, p, panel);
        let icons = [Symbol::MoonFill, Symbol::Refresh, Symbol::Power];
        for (i, row) in rows.iter().enumerate() {
            let (_, cy) = row.center();
            if view.power_hover == Some(i) {
                paint::fill_rounded_rect(&mut pm, row.x, row.y, row.width, row.height,
                    SPACE_3, p.control_bg);
            }
            symbols::draw(&mut pm, icons[i], row.x + SPACE_6, cy, TEXT_TITLE, p.text, fonts);
            fonts.draw_centered(&mut pm, FontWeight::Medium, view.power_labels[i],
                row.x + SPACE_8 + SPACE_4, cy, TEXT_BODY_LARGE, p.text, TextAlign::Left);
        }
    }

    // Premultiplied pixels: scaling every channel fades over the wallpaper.
    if view.fade < 1.0 {
        pm.fade(view.fade.max(0.0));
    }
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_stay_inside_the_card_and_screen() {
        for (w, h) in [(1024, 600), (1366, 768), (1920, 1080), (3840, 2160)] {
            let l = layout(w, h);
            assert!(l.card.y >= 0.0 && l.card.y + l.card.height <= h as f32);
            assert!(l.submit.y >= l.field.y && l.submit.bottom() <= l.field.bottom());
            assert!(l.submit.right() <= l.field.right());
            assert!(l.field.bottom() < l.card.bottom());
        }
    }
}
