//! Full-screen launchpad: search pill, paged icon grid, edge arrows and page
//! dots over a dark "horizon glow" backdrop.

use jiuxiao_core::{i18n::tr, launcher_layout::paginate};
use jiuxiao_gfx::{Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    controls::paint,
    symbols::{self, Symbol},
    themes::{palette, rgba, with_alpha},
    typography::{FontWeight, TextAlign},
    window::RectF,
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

#[derive(Debug, Clone, PartialEq)]
pub struct FolderView {
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
}

/// Context-menu commands of the launchpad.
#[derive(Debug, Clone, PartialEq)]
pub enum LauncherCmd {
    Open(String),
    Edit,
    NewFolder(String),
    MoveToFolder(String, String),
    RemoveFromFolder(String),
    MovePage(String, i32),
    Rename(String),
    Delete(String),
    Pin(String),
    Unpin(String),
}

/// Panel and cells of an open folder, shared with the compositor.
pub fn folder_grid(width: i32, height: i32, count: usize) -> (RectF, LauncherGrid) {
    let (w, h) = (width as f32, height as f32);
    let cell_width = (w * 0.9 / 4.0).min(150.0);
    let columns = 4;
    let icon = (cell_width * 0.5).clamp(36.0, 80.0).round();
    let cell_height = icon + 48.0;
    let fit = (((h * 0.6 - 90.0) / cell_height) as usize).max(1);
    let rows = count.div_ceil(columns).clamp(1, 3).min(fit);
    let panel_w = cell_width * columns as f32 + 32.0;
    let panel_h = cell_height * rows as f32 + 96.0;
    let panel = RectF::new((w - panel_w) * 0.5, ((h - panel_h) * 0.45).max(8.0), panel_w, panel_h);
    let grid = LauncherGrid {
        columns,
        rows,
        cell_width,
        cell_height,
        x: panel.x + 16.0,
        y: panel.y + 72.0,
        icon_size: icon as u32,
        search_top: 0.0,
        search_height: 0.0,
    };
    (panel, grid)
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

        let view = &snapshot.launcher;
        let searching = !query.trim().is_empty();
        let open_folder = view
            .open_folder
            .as_deref()
            .and_then(|id| view.folders.iter().find(|folder| folder.id == id));
        // Behind an open folder the main grid keeps its own order and page.
        let mut keys: Vec<String> = match open_folder {
            Some(_) => view.root_order.clone(),
            None => view.results.clone(),
        };
        let paged = open_folder.is_some() || !searching;
        if keys.is_empty() && !searching {
            keys = snapshot.apps.iter().map(|app| app.id.clone()).collect();
        }

        if keys.is_empty() {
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
            // Search results ignore page breaks; the home grid follows them.
            let mut pages = if paged {
                paginate(keys.iter().map(String::as_str), grid.page_size())
            } else {
                keys.chunks(grid.page_size()).map(<[String]>::to_vec).collect()
            };
            // While dragging, one blank page past the end accepts the item.
            if view.drag.is_some() && open_folder.is_none() && !searching {
                pages.push(Vec::new());
            }
            let page_count = pages.len().max(1);
            let current = if open_folder.is_some() { view.root_page } else { view.page };
            let page = current.min(page_count - 1);
            let mut root = grid;
            root.y += top;
            let before = pages.iter().take(page).map(Vec::len).sum();
            let shown = pages.get(page).cloned().unwrap_or_default();
            draw_cells(&mut self.icons, fonts, snapshot, &mut pixmap, &mut hits,
                &root, &shown, before, open_folder.is_none(), accent);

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

        if view.edit_mode {
            let (bw, bh) = (96.0, 36.0);
            let (bx, by) = (w - bw - 24.0, top + 16.0);
            paint::fill_rounded_rect(&mut pixmap, bx, by, bw, bh, 18.0, with_alpha(accent, 255));
            fonts.draw_centered(&mut pixmap, FontWeight::Medium, tr("完成"), bx + bw * 0.5,
                by + bh * 0.5, 14.0 * scale, rgba([255, 255, 255], 255), TextAlign::Center);
            hits.push(HitRegion { x: bx as i32, y: by as i32, width: bw as i32,
                height: bh as i32, action: ShellAction::LauncherDone });
        }

        if let Some(folder) = open_folder {
            let t = view.folder_progress.clamp(0.0, 1.0);
            let (panel, mut inner) = folder_grid(width, height, folder.apps.len());
            if let Some(full) = Rect::from_xywh(0.0, 0.0, w, height as f32) {
                let mut dim = Paint::default();
                dim.set_color(rgba([0, 0, 0], (110.0 * t) as u8));
                pixmap.fill_rect(full, &dim, Transform::identity(), None);
            }
            // Only the dimmed backdrop and the folder are clickable now.
            hits.truncate(1);
            let grow = 0.85 + 0.15 * t;
            let (pw, ph) = (panel.width * grow, panel.height * grow);
            let (px, py) = (panel.x + (panel.width - pw) * 0.5, panel.y + (panel.height - ph) * 0.5);
            paint::fill_rounded_rect(&mut pixmap, px, py, pw, ph, 28.0,
                rgba([58, 62, 76], (240.0 * t) as u8));
            hits.push(HitRegion { x: panel.x as i32, y: panel.y as i32,
                width: panel.width as i32, height: panel.height as i32, action: ShellAction::Consume });
            if t > 0.9 {
                let editing = view.rename.as_ref();
                let title = match editing {
                    Some(text) => format!("{text}|"),
                    None => folder.name.clone(),
                };
                let title = fonts.fit(FontWeight::SemiBold, &title, 20.0 * scale, panel.width - 48.0);
                if editing.is_some() {
                    paint::fill_rounded_rect(&mut pixmap, panel.x + 24.0, panel.y + 18.0,
                        panel.width - 48.0, 40.0, 12.0, rgba([255, 255, 255], 36));
                }
                fonts.draw_centered(&mut pixmap, FontWeight::SemiBold, &title, w * 0.5,
                    panel.y + 38.0, 20.0 * scale, rgba([255, 255, 255], 255), TextAlign::Center);
                hits.push(HitRegion { x: (panel.x + 24.0) as i32, y: (panel.y + 18.0) as i32,
                    width: (panel.width - 48.0) as i32, height: 40,
                    action: ShellAction::RenameFolder(folder.id.clone()) });
                inner.y = inner.y.max(0.0);
                let page = view.page.min(folder.apps.len().saturating_sub(1) / inner.page_size());
                let before = page * inner.page_size();
                let shown: Vec<String> = folder.apps.iter().skip(before).take(inner.page_size()).cloned().collect();
                draw_cells(&mut self.icons, fonts, snapshot, &mut pixmap, &mut hits,
                    &inner, &shown, before, true, accent);
                let pages = folder.apps.len().div_ceil(inner.page_size());
                for index in 0..pages.max(1) {
                    if pages > 1 {
                        let x = w * 0.5 + (index as f32 - (pages - 1) as f32 * 0.5) * 16.0;
                        paint::fill_circle(&mut pixmap, x, panel.y + panel.height - 12.0, 3.5,
                            rgba([255, 255, 255], if index == page { 245 } else { 80 }));
                    }
                }
            }
        }

        // The dragged item follows the pointer, slightly enlarged.
        if let Some((key, x, y)) = &view.drag {
            let size = (grid.icon_size as f32 * 1.12) as u32;
            let left = x - size as f32 * 0.5;
            let top = y - size as f32 * 0.5;
            if let Some(app) = snapshot.app(key) {
                let icon = self.icons.get(app.icon.as_deref(), &app.name, size, fonts);
                let paint = PixmapPaint { opacity: 0.85, ..PixmapPaint::default() };
                pixmap.draw_pixmap(left as i32, top as i32, icon.as_ref().as_ref(), &paint,
                    Transform::identity(), None);
            } else {
                paint::fill_rounded_rect(&mut pixmap, left, top, size as f32, size as f32,
                    size as f32 * 0.24, rgba([255, 255, 255], 110));
            }
        }
        view.menu.draw(&mut pixmap, true, fonts);

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::Launcher,
            panel: None,
            preview_thumbs: Vec::new(),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cells(
    icons: &mut crate::controls::icons::IconCache,
    fonts: &crate::typography::Fonts,
    snapshot: &ShellSnapshot,
    pixmap: &mut Pixmap,
    hits: &mut Vec<HitRegion>,
    grid: &LauncherGrid,
    keys: &[String],
    // Index of the first key among all results.
    before: usize,
    active: bool,
    accent: jiuxiao_gfx::Color,
) {
    let view = &snapshot.launcher;
    let scale = snapshot.text_scale.clamp(0.75, 2.0);
    let icon_size = grid.icon_size;
    let icon_f = icon_size as f32;
    let label_px = (icon_f * 0.196).max(12.0) * scale;
    let show_selection = view.keyboard_nav || !view.query.is_empty();

    for (slot, key) in keys.iter().enumerate().take(grid.page_size()) {
        let offset = before + slot;
        let cell_x = grid.x + (slot % grid.columns) as f32 * grid.cell_width;
        let cell_y = grid.y + (slot / grid.columns) as f32 * grid.cell_height;
        let center = cell_x + grid.cell_width * 0.5;
        let block_w = (icon_f + 36.0).min(grid.cell_width - 4.0);
        let block_h = (icon_f + 22.0 + label_px).min(grid.cell_height);
        let app = snapshot.app(key);
        let folder = view.folders.iter().find(|folder| &folder.id == key);
        let Some(name) = app.map(|a| a.name.as_str()).or(folder.map(|f| f.name.as_str())) else {
            continue;
        };
        let selected = active && show_selection && offset == view.selected;
        let hovered = active && view.hovered.as_deref() == Some(key.as_str());
        let target = view.drop_target.as_deref() == Some(key.as_str());
        let alpha = if target { 80 } else if selected { 38 } else if hovered { 22 }
            else if view.edit_mode { 14 } else { 0 };
        if alpha > 0 {
            paint::fill_rounded_rect(pixmap, center - block_w * 0.5, cell_y - 8.0, block_w,
                block_h + 8.0, 18.0, rgba([255, 255, 255], alpha));
        }
        // The source cell is left empty while its icon is being dragged.
        let dragged = view.drag.as_ref().is_some_and(|drag| &drag.0 == key);
        if !dragged {
            let left = (center - icon_f * 0.5).round();
            if let Some(app) = app {
                let icon = icons.get(app.icon.as_deref(), &app.name, icon_size, fonts);
                pixmap.draw_pixmap(left as i32, cell_y.round() as i32, icon.as_ref().as_ref(),
                    &PixmapPaint::default(), Transform::identity(), None);
            } else if let Some(folder) = folder {
                paint::fill_rounded_rect(pixmap, left, cell_y, icon_f, icon_f, icon_f * 0.24,
                    rgba([255, 255, 255], 56));
                let mini = (icon_f * 0.24).round().max(8.0) as u32;
                let gap = (icon_f - mini as f32 * 3.0) / 4.0;
                for (i, app) in folder.apps.iter().filter_map(|id| snapshot.app(id)).take(9).enumerate() {
                    let icon = icons.get(app.icon.as_deref(), &app.name, mini, fonts);
                    let x = left + gap + (i % 3) as f32 * (mini as f32 + gap);
                    let y = cell_y + gap + (i / 3) as f32 * (mini as f32 + gap);
                    pixmap.draw_pixmap(x as i32, y as i32, icon.as_ref().as_ref(),
                        &PixmapPaint::default(), Transform::identity(), None);
                }
            }
        }
        let label = fonts.fit(FontWeight::Regular, name, label_px, (grid.cell_width - 10.0).max(40.0));
        fonts.draw_centered(pixmap, FontWeight::Regular, &label, center,
            cell_y + icon_f * 1.17 + 1.0, label_px, rgba([255, 255, 255], 255), TextAlign::Center);
        if app.is_some_and(|app| app.running > 0) {
            paint::fill_circle(pixmap, center, cell_y + icon_f + label_px + 17.0, 2.2,
                with_alpha(accent, 255));
        }
        if !active {
            continue;
        }
        hits.push(HitRegion {
            x: (center - block_w * 0.5) as i32,
            y: (cell_y - 8.0) as i32,
            width: block_w as i32,
            height: (block_h + 8.0) as i32,
            action: if folder.is_some() {
                ShellAction::OpenFolder(key.clone())
            } else {
                ShellAction::LaunchApp(key.clone())
            },
        });
        if view.edit_mode && folder.is_some() {
            let (x, y) = (center + icon_f * 0.5, cell_y);
            paint::fill_circle(pixmap, x, y, 11.0, rgba([20, 22, 30], 230));
            symbols::draw(pixmap, Symbol::Close, x, y, 10.0, rgba([255, 255, 255], 255), fonts);
            hits.push(square_hit(x, y, 13.0, ShellAction::DeleteFolder(key.clone())));
        }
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
