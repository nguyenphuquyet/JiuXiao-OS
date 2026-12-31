//! Lock screen foreground, painted over the wallpaper.
use jiuxiao_gfx::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::{controls::paint, symbols::{self, Symbol}, themes::rgba, typography::{FontWeight, Fonts, TextAlign}};

pub struct LockView<'a> {
    pub time: &'a str,
    pub date: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a Pixmap>,
    /// `Some(length)` once the password field is shown.
    pub password_len: Option<usize>,
    pub status: &'a str,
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
        let (w, fh, y) = (240.0 * u, 36.0 * u, 620.0 * u);
        paint::fill_rounded_rect(&mut p, cx - w * 0.5, y, w, fh, fh * 0.5, rgba([255, 255, 255], 70));
        let shown = len.min(20);
        for i in 0..shown {
            let x = cx + (i as f32 - (shown as f32 - 1.0) * 0.5) * 10.0 * u;
            paint::fill_circle(&mut p, x, y + fh * 0.5, 3.5 * u, white);
        }
    }
    text(&mut p, FontWeight::Medium, view.status, 690.0, 14.0, white);
    for (i, symbol) in [Symbol::Battery, Symbol::Wifi, Symbol::Keyboard].into_iter().enumerate() {
        symbols::draw(&mut p, symbol, width as f32 - (32.0 + i as f32 * 34.0) * u, 16.0 * u, 18.0 * u, white, fonts);
    }
    Some(p)
}
