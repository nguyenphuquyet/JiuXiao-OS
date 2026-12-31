//! Full-screen launchpad: search pill, paged icon grid, edge arrows and page
//! dots over a dark "horizon glow" backdrop.

use jiuxiao_core::i18n::tr;
use jiuxiao_gfx::{Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    themes::{palette, rgba, with_alpha},
    typography::{FontWeight, TextAlign},
};

use super::shell::{
    AppView, HitRegion, OverlayFrame, OverlayKind, ShellAction, ShellSnapshot, ShellUi,
};

/// Geometry of one launcher page. The renderer and the compositor's keyboard
/// and scroll handling both use this, so they always agree on the page size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherGrid {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub x: f32,
    pub y: f32,
    pub icon_size: u32,
    pub search_top: f32,
    pub search_height: f32,
}

impl LauncherGrid {
    pub fn page_size(&self) -> usize {
        self.columns * self.rows
    }
}

/// `height` is the full output height, including the taskbar.
///
/// All proportions are measured on the 2000 x 1333 reference (1253 px above
/// its taskbar): 92 px icons, 210 px columns, 183 px rows starting at y 217.
pub fn launcher_grid(
    width: i32,
    height: i32,
    taskbar_height: i32,
    columns: usize,
    rows: usize,
    text_scale: f32,
) -> LauncherGrid {
    let w = width.max(1) as f32;
    let usable = (height - taskbar_height.clamp(40, 96)).max(1) as f32;
    let scale = text_scale.clamp(0.75, 2.0);
    let sx = w / 2000.0;
    let sy = usable / 1253.0;

    let icon_size = (92.0 * sx.min(sy)).clamp(40.0, 184.0).round();
    let search_height = (48.0 * sy).clamp(36.0, 72.0);
    let search_top = (79.0 * sy).max(12.0);
    let grid_top = (217.0 * sy).max(search_top + search_height + 16.0);

    let min_cell_h = icon_size + 24.0 + 16.0 * scale;
    let cell_height = (183.0 * sy).max(min_cell_h);
    // Keep the page dots clear below the last row.
    let available = (usable - grid_top - (100.0 * sy).max(28.0)).max(1.0);
    let rows = rows.clamp(1, 8).min(((available / cell_height) as usize).max(1));
    let cell_height = cell_height.min(available);

    // Keep a lane on both sides for the page arrows.
    let lane = w - 144.0;
    let min_cell_w = icon_size + 24.0;
    let columns = columns.clamp(1, 10).min(((lane / min_cell_w) as usize).max(1));
    let cell_width = (210.0 * sx).max(min_cell_w).min(lane / columns as f32);

    LauncherGrid {
        columns,
        rows,
        cell_width,
        cell_height,
        x: (w - cell_width * columns as f32) * 0.5,
        y: grid_top,
        icon_size: icon_size as u32,
        search_top,
        search_height,
    }
}

/// Translucent wash only: the compositor draws the blurred desktop underneath,
/// which gives the launcher its frosted-glass background.
fn paint_backdrop(pixmap: &mut Pixmap, w: f32, h: f32) {
    let Some(full) = Rect::from_xywh(0.0, 0.0, w, h) else {
        return;
    };
    let mut wash = Paint::default();
    wash.set_color(rgba([18, 22, 32], 72));
    pixmap.fill_rect(full, &wash, Transform::identity(), None);
}

fn square_hit(cx: f32, cy: f32, radius: f32, action: ShellAction) -> HitRegion {
    HitRegion {
        x: (cx - radius) as i32,
        y: (cy - radius) as i32,
        width: (radius * 2.0) as i32,
        height: (radius * 2.0) as i32,
        action,
    }
}

impl ShellUi {
    pub(super) fn render_launcher(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let taskbar_height = snapshot.taskbar_height.clamp(40, 96);
        let usable = (height - taskbar_height).max(1) as f32;
        let accent = palette(true, snapshot.accent).accent;
        let scale = snapshot.text_scale.clamp(0.75, 2.0);
        let grid = launcher_grid(
            width,
            height,
            taskbar_height,
            snapshot.columns,
            snapshot.rows,
            scale,
        );
        // The launcher band starts below a top taskbar.
        let top = match snapshot.taskbar_position {
            jiuxiao_core::config::TaskbarPosition::Top => taskbar_height as f32,
            jiuxiao_core::config::TaskbarPosition::Bottom => 0.0,
        };
        paint_backdrop(&mut pixmap, w, height as f32);

        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];
        let fonts = &self.fonts;

        // Search pill.
        let search_w = (w * 0.2365).clamp(280.0, 960.0).min(w - 32.0);
        let search_h = grid.search_height;
        let search_x = (w - search_w) * 0.5;
        let search_y = top + grid.search_top;
        let search_cy = search_y + search_h * 0.5;
        paint::fill_rounded_rect(
            &mut pixmap,
            search_x,
            search_y,
            search_w,
            search_h,
            search_h * 0.38,
            rgba([255, 255, 255], 36),
        );
        symbols::draw(
            &mut pixmap,
            Symbol::Search,
            search_x + 22.0,
            search_cy,
            17.0,
            rgba([222, 225, 232], 235),
            fonts,
        );
        let query = snapshot.launcher.query.as_str();
        let (shown, color) = if query.is_empty() {
            (tr("搜索"), rgba([160, 163, 170], 255))
        } else {
            (query, rgba([255, 255, 255], 255))
        };
        let query_px = (search_h * 0.38).max(14.0) * scale;
        let fitted = fonts.fit(FontWeight::Regular, shown, query_px, search_w - 88.0);
        let text_width = fonts.draw_centered(
            &mut pixmap,
            FontWeight::Regular,
            &fitted,
            search_x + 40.0,
            search_cy,
            query_px,
            color,
            TextAlign::Left,
        );
        hits.push(HitRegion {
            x: search_x as i32,
            y: search_y as i32,
            width: search_w as i32,
            height: search_h as i32,
            action: ShellAction::Consume,
        });
        if !query.is_empty() {
            paint::fill_rounded_rect(
                &mut pixmap,
                search_x + 42.0 + text_width,
                search_y + 11.0,
                1.6,
                search_h - 22.0,
                0.8,
                accent,
            );
            let close_x = search_x + search_w - 22.0;
            paint::fill_circle(&mut pixmap, close_x, search_cy, 10.0, rgba([255, 255, 255], 32));
            symbols::draw(
                &mut pixmap,
                Symbol::Close,
                close_x,
                search_cy,
                9.0,
                rgba([232, 235, 242], 240),
                fonts,
            );
            hits.push(square_hit(close_x, search_cy, 15.0, ShellAction::ClearSearch));
        }

        let mut results: Vec<&AppView> = snapshot
            .launcher
            .results
            .iter()
            .filter_map(|id| snapshot.app(id))
            .collect();
        if results.is_empty() && query.trim().is_empty() {
            results = snapshot.apps.iter().collect();
        }

        if results.is_empty() {
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::Medium,
                tr("未找到应用"),
                w * 0.5,
                top + usable * 0.42,
                19.0 * scale,
                rgba([242, 244, 250], 245),
                TextAlign::Center,
            );
        } else {
            let page_size = grid.page_size();
            let page_count = results.len().div_ceil(page_size).max(1);
            let page = snapshot.launcher.page.min(page_count - 1);
            let start = page * page_size;
            let selected = snapshot.launcher.selected.min(results.len() - 1);
            let show_selection = snapshot.launcher.keyboard_nav || !query.is_empty();
            let icon_size = grid.icon_size;
            let icon_f = icon_size as f32;
            let label_px = (icon_f * 0.196).max(12.0) * scale;
            let grid_y = top + grid.y;

            for (offset, app) in results.iter().skip(start).take(page_size).enumerate() {
                let cell_x = grid.x + (offset % grid.columns) as f32 * grid.cell_width;
                let cell_y = grid_y + (offset / grid.columns) as f32 * grid.cell_height;
                let center = cell_x + grid.cell_width * 0.5;
                let block_w = (icon_f + 36.0).min(grid.cell_width - 4.0);
                let block_h = (icon_f + 22.0 + label_px).min(grid.cell_height);

                let is_selected = show_selection && start + offset == selected;
                let is_hovered = snapshot.launcher.hovered.as_deref() == Some(app.id.as_str());
                if is_selected || is_hovered {
                    paint::fill_rounded_rect(
                        &mut pixmap,
                        center - block_w * 0.5,
                        cell_y - 8.0,
                        block_w,
                        block_h + 8.0,
                        18.0,
                        rgba([255, 255, 255], if is_selected { 38 } else { 22 }),
                    );
                }
                let icon = self
                    .icons
                    .get(app.icon.as_deref(), &app.name, icon_size, fonts);
                pixmap.draw_pixmap(
                    (center - icon_f * 0.5).round() as i32,
                    cell_y.round() as i32,
                    icon.as_ref().as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let label = fonts.fit(
                    FontWeight::Regular,
                    &app.name,
                    label_px,
                    (grid.cell_width - 10.0).max(40.0),
                );
                fonts.draw_centered(
                    &mut pixmap,
                    FontWeight::Regular,
                    &label,
                    center,
                    cell_y + icon_f * 1.17 + 1.0,
                    label_px,
                    rgba([255, 255, 255], 255),
                    TextAlign::Center,
                );
                if app.running > 0 {
                    paint::fill_circle(
                        &mut pixmap,
                        center,
                        cell_y + icon_f + label_px + 17.0,
                        2.2,
                        with_alpha(accent, 255),
                    );
                }
                hits.push(HitRegion {
                    x: (center - block_w * 0.5) as i32,
                    y: (cell_y - 8.0) as i32,
                    width: block_w as i32,
                    height: (block_h + 8.0) as i32,
                    action: ShellAction::LaunchApp(app.id.clone()),
                });
            }

            if page_count > 1 {
                let arrow_y = top + usable * 0.5;
                let radius = (w * 0.01).clamp(17.0, 36.0);
                let inset = (w * 0.034).max(radius + 6.0);
                for (cx, symbol, delta, enabled) in [
                    (inset, Symbol::ArrowLeft, -1, page > 0),
                    (w - inset, Symbol::ArrowRight, 1, page + 1 < page_count),
                ] {
                    paint::fill_circle(
                        &mut pixmap,
                        cx,
                        arrow_y,
                        radius,
                        rgba([255, 255, 255], if enabled { 36 } else { 16 }),
                    );
                    symbols::draw(
                        &mut pixmap,
                        symbol,
                        cx,
                        arrow_y,
                        16.0,
                        rgba([255, 255, 255], if enabled { 240 } else { 80 }),
                        fonts,
                    );
                    let action = if enabled {
                        ShellAction::LauncherPage(delta)
                    } else {
                        ShellAction::Consume
                    };
                    hits.push(square_hit(cx, arrow_y, radius, action));
                }

                let dots_y = top + usable - (usable * 0.069).max(14.0);
                let spacing = 16.0;
                let first = w * 0.5 - (page_count - 1) as f32 * spacing * 0.5;
                for index in 0..page_count {
                    let x = first + index as f32 * spacing;
                    if index == page {
                        paint::fill_rounded_rect(
                            &mut pixmap,
                            x - 7.0,
                            dots_y - 3.5,
                            14.0,
                            7.0,
                            3.5,
                            rgba([255, 255, 255], 245),
                        );
                    } else {
                        paint::fill_circle(&mut pixmap, x, dots_y, 3.5, rgba([255, 255, 255], 70));
                    }
                }
            }
        }

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::Launcher,
            panel: None,
            preview_thumbs: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many_apps(count: usize) -> ShellSnapshot {
        let mut snapshot = ShellSnapshot::sample(true);
        snapshot.launcher.open = true;
        snapshot.apps = (0..count)
            .map(|index| AppView {
                id: format!("app{index}.desktop"),
                name: format!("App {index}"),
                icon: None,
                running: 0,
                active: false,
            })
            .collect();
        snapshot.launcher.results = snapshot.apps.iter().map(|app| app.id.clone()).collect();
        snapshot
    }

    #[test]
    fn reference_screen_fits_eight_by_five() {
        let grid = launcher_grid(2000, 1333, 80, 8, 5, 1.0);
        assert_eq!((grid.columns, grid.rows), (8, 5));
    }

    #[test]
    fn launcher_hover_is_independent_of_taskbar_hover() {
        let mut ui = ShellUi::new(Vec::new());
        let mut snapshot = many_apps(10);
        let idle = ui.render_overlay(&snapshot, 1440, 900).unwrap().pixmap;
        snapshot.hovered_app = Some("app1.desktop".into());
        let taskbar = ui.render_overlay(&snapshot, 1440, 900).unwrap().pixmap;
        assert_eq!(idle.data(), taskbar.data());
        snapshot.hovered_app = None;
        snapshot.launcher.hovered = Some("app1.desktop".into());
        let launcher = ui.render_overlay(&snapshot, 1440, 900).unwrap().pixmap;
        assert_ne!(idle.data(), launcher.data());
    }

    #[test]
    fn grid_never_reaches_the_taskbar() {
        for (w, h) in [(800, 600), (1024, 600), (1280, 720), (1440, 900), (1920, 1080), (3840, 2160)] {
            for scale in [1.0, 2.0] {
                let grid = launcher_grid(w, h, 64, 8, 5, scale);
                let bottom = grid.y + grid.cell_height * grid.rows as f32;
                assert!(bottom <= (h - 64) as f32, "{w}x{h}@{scale}: {bottom}");
                assert!(grid.x >= 0.0 && grid.page_size() > 0);
            }
        }
    }

    #[test]
    fn short_screens_page_by_the_rows_that_fit() {
        let mut ui = ShellUi::new(Vec::new());
        let snapshot = many_apps(60);
        let grid = launcher_grid(1024, 480, 64, 8, 5, 1.0);
        assert!(grid.rows < 5);
        let frame = ui.render_overlay(&snapshot, 1024, 480).unwrap();
        let cells = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::LaunchApp(_)))
            .count();
        assert_eq!(cells, grid.page_size());
    }

    #[test]
    fn top_taskbar_keeps_the_search_field_visible() {
        let mut ui = ShellUi::new(Vec::new());
        let mut snapshot = many_apps(10);
        snapshot.taskbar_position = jiuxiao_core::config::TaskbarPosition::Top;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        let search = frame
            .hits
            .iter()
            .find(|hit| hit.action == ShellAction::Consume)
            .unwrap();
        assert!(search.y > 64 && search.height >= 36);
    }
}
