//! Task View: every open window as a titled thumbnail over a dimmed desktop.
//!
//! The pixmap drawn here sits *above* the compositor's live thumbnails, so each
//! thumbnail rectangle is cut out of the dim layer and left transparent.

use jiuxiao_core::i18n::tr;
use jiuxiao_gfx::{BlendMode, FillRule, Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    themes::rgba,
    typography::{FontWeight, TextAlign},
};

use super::shell::ShellUi;

const TITLE_HEIGHT: i32 = 40;
const GAP_X: i32 = 32;
const GAP_Y: i32 = 28;
const ICON: i32 = 24;
const CLOSE: i32 = 26;
pub const TASK_VIEW_RADIUS: f32 = 8.0;

#[derive(Debug, Clone)]
pub struct TaskViewItem {
    pub title: String,
    pub app_name: String,
    pub icon: Option<String>,
    /// Width divided by height of the whole window.
    pub aspect: f32,
}

/// Thumbnail rectangle of one window, in output coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskViewCard {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl TaskViewCard {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        inside(x, y, self.x, self.y, self.width, self.height)
    }

    /// The thumbnail together with its title row.
    pub fn contains_with_title(&self, x: f64, y: f64) -> bool {
        inside(x, y, self.x, self.y - TITLE_HEIGHT, self.width, self.height + TITLE_HEIGHT)
    }

    pub fn close_contains(&self, x: f64, y: f64) -> bool {
        inside(x, y, self.x + self.width - CLOSE - 4, self.y + 4, CLOSE, CLOSE)
    }
}

fn inside(x: f64, y: f64, left: i32, top: i32, width: i32, height: i32) -> bool {
    x >= f64::from(left)
        && y >= f64::from(top)
        && x < f64::from(left + width)
        && y < f64::from(top + height)
}

/// Centre the thumbnails in rows inside `width` x (`top`..`top + height`),
/// shrinking them until every row fits. Cards are returned in input order.
pub fn task_view_layout(aspects: &[f32], width: i32, top: i32, height: i32) -> Vec<TaskViewCard> {
    let max_row = (width * 9 / 10).max(1);
    let mut thumb = (height * 23 / 100).max(48);
    loop {
        let widths: Vec<i32> = aspects
            .iter()
            .map(|aspect| {
                let aspect = if aspect.is_finite() { aspect.clamp(0.4, 3.0) } else { 1.6 };
                ((thumb as f32 * aspect).round() as i32).min(max_row)
            })
            .collect();
        // (first index, one past last, row width)
        let mut rows: Vec<(usize, usize, i32)> = Vec::new();
        for (index, &card) in widths.iter().enumerate() {
            match rows.last_mut() {
                Some(row) if row.2 + GAP_X + card <= max_row => {
                    row.1 = index + 1;
                    row.2 += GAP_X + card;
                }
                _ => rows.push((index, index + 1, card)),
            }
        }
        let count = rows.len() as i32;
        let total = count * (TITLE_HEIGHT + thumb) + (count - 1).max(0) * GAP_Y;
        if total > height * 92 / 100 && thumb > 48 {
            thumb = (thumb * 9 / 10).max(48);
            continue;
        }
        let mut cards = Vec::with_capacity(aspects.len());
        let mut y = top + (height - total).max(0) / 2;
        for (first, end, row_width) in rows {
            let mut x = (width - row_width) / 2;
            for &card in &widths[first..end] {
                cards.push(TaskViewCard { x, y: y + TITLE_HEIGHT, width: card, height: thumb });
                x += card + GAP_X;
            }
            y += TITLE_HEIGHT + thumb + GAP_Y;
        }
        return cards;
    }
}

impl ShellUi {
    pub fn render_task_view(
        &mut self,
        items: &[TaskViewItem],
        cards: &[TaskViewCard],
        width: i32,
        height: i32,
        dark: bool,
    ) -> Option<Pixmap> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let mut dim = Paint::default();
        dim.set_color(if dark { rgba([8, 10, 18], 178) } else { rgba([40, 46, 64], 128) });
        pixmap.fill_rect(
            Rect::from_xywh(0.0, 0.0, width as f32, height as f32)?,
            &dim,
            Transform::identity(),
            None,
        );
        let white = rgba([255, 255, 255], 245);
        if items.is_empty() {
            self.fonts.draw_centered(
                &mut pixmap,
                FontWeight::Medium,
                tr("没有打开的窗口"),
                width as f32 * 0.5,
                height as f32 * 0.5,
                18.0,
                white,
                TextAlign::Center,
            );
        }
        for (item, card) in items.iter().zip(cards) {
            let path = paint::rounded_rect(
                card.x as f32,
                card.y as f32,
                card.width as f32,
                card.height as f32,
                TASK_VIEW_RADIUS,
            )?;
            let mut hole = Paint::default();
            hole.blend_mode = BlendMode::Clear;
            hole.anti_alias = true;
            pixmap.fill_path(&path, &hole, FillRule::Winding, Transform::identity(), None);

            let icon = self.icons.get(
                item.icon.as_deref(),
                &item.app_name,
                ICON as u32,
                &self.fonts,
            );
            pixmap.draw_pixmap(
                card.x,
                card.y - ICON - 10,
                icon.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            let title = self.fonts.fit(
                FontWeight::Medium,
                &item.title,
                14.0,
                (card.width - ICON - 10).max(20) as f32,
            );
            self.fonts.draw_centered(
                &mut pixmap,
                FontWeight::Medium,
                &title,
                (card.x + ICON + 10) as f32,
                (card.y - ICON / 2 - 10) as f32,
                14.0,
                white,
                TextAlign::Left,
            );

            let cx = (card.x + card.width - CLOSE / 2 - 4) as f32;
            let cy = (card.y + CLOSE / 2 + 4) as f32;
            paint::fill_circle(&mut pixmap, cx, cy, CLOSE as f32 * 0.5, rgba([20, 22, 30], 170));
            symbols::draw(&mut pixmap, Symbol::Close, cx, cy, 13.0, white, &self.fonts);
        }
        Some(pixmap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_keeps_every_card_on_screen() {
        for count in [1, 7, 30] {
            let cards = task_view_layout(&vec![1.6; count], 1344, 0, 700);
            assert_eq!(cards.len(), count);
            for card in cards {
                assert!(card.x >= 0 && card.x + card.width <= 1344);
                assert!(card.y >= TITLE_HEIGHT && card.y + card.height <= 700);
            }
        }
        assert!(task_view_layout(&[], 1344, 0, 700).is_empty());
    }
}
