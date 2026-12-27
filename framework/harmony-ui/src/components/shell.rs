//! Shell scenes: taskbar, launcher, quick settings, and wallpaper.
//!
//! `ShellUi` produces premultiplied RGBA pixmaps. The compositor uploads these
//! as GPU textures; this crate never talks to Wayland or captures the screen.

use harmony_core::config::TaskbarPosition;
use tiny_skia::{Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    controls::{icons::IconCache, paint},
    themes::{palette, rgba, taskbar_tint, with_alpha},
    typography::{FontWeight, Fonts, TextAlign},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    OpenLauncher,
    ActivateApp(String),
    LaunchApp(String),
    OpenQuickSettings,
    CloseOverlay,
    ToggleDarkMode,
    ToggleDoNotDisturb,
    ToggleTaskbarPosition,
    ClearSearch,
    LauncherPage(i32),
    /// Click landed on a non-interactive part of a shell surface.
    Consume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitRegion {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub action: ShellAction,
}

impl HitRegion {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// Resolve the topmost action at a point. Later regions take precedence.
pub fn hit_test(regions: &[HitRegion], x: f64, y: f64) -> Option<ShellAction> {
    regions
        .iter()
        .rev()
        .find(|region| region.contains(x, y))
        .map(|region| region.action.clone())
}

#[derive(Debug, Clone)]
pub struct AppView {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub running: usize,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct LauncherView {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub page: usize,
    /// Ordered application IDs for the current query.
    pub results: Vec<String>,
}

impl Default for LauncherView {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            selected: 0,
            page: 0,
            results: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QuickView {
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct ShellSnapshot {
    pub apps: Vec<AppView>,
    pub pinned: Vec<String>,
    pub active_app: Option<String>,
    pub time: String,
    pub date: String,
    pub dark: bool,
    pub dnd: bool,
    pub accent: [u8; 3],
    pub launcher: LauncherView,
    pub quick: QuickView,
    pub columns: usize,
    pub rows: usize,
    pub icon_size: i32,
    pub taskbar_height: i32,
    pub taskbar_position: TaskbarPosition,
    pub taskbar_opacity: f32,
    pub show_search: bool,
    pub reduce_motion: bool,
    pub text_scale: f32,
    pub hovered_app: Option<String>,
    pub hover_search: bool,
    pub hover_quick: bool,
}

impl ShellSnapshot {
    /// Explicit sample data for visual previews and tests. Runtime snapshots
    /// are built from the live catalog and compositor window state.
    pub fn sample(dark: bool) -> Self {
        let names = [
            ("files", "Files", "folder"),
            ("browser", "Browser", "compass"),
            ("notes", "Notes", "note"),
            ("calendar", "Calendar", "calendar"),
            ("music", "Music", "music"),
            ("photos", "Photos", "image"),
            ("terminal", "Terminal", "terminal"),
            ("settings", "Settings", "settings"),
            ("editor", "Text Editor", "editor"),
            ("weather", "Weather", "weather"),
            ("clock", "Clock", "clock"),
            ("calculator", "Calculator", "calculator"),
        ];
        let apps = names
            .iter()
            .enumerate()
            .map(|(index, (id, name, icon))| AppView {
                id: format!("org.harmony.{id}.desktop"),
                name: (*name).into(),
                icon: Some(format!("harmony-{icon}")),
                running: usize::from(index == 0 || index == 1 || index == 8),
                active: index == 1,
            })
            .collect::<Vec<_>>();
        let results = apps.iter().map(|app| app.id.clone()).collect();
        Self {
            apps,
            pinned: [
                "files", "browser", "notes", "calendar", "music", "settings",
            ]
            .iter()
            .map(|id| format!("org.harmony.{id}.desktop"))
            .collect(),
            active_app: Some("org.harmony.browser.desktop".into()),
            time: "09:41".into(),
            date: "Sun, 27 Dec".into(),
            dark,
            dnd: false,
            accent: [59, 130, 246],
            launcher: LauncherView {
                results,
                ..LauncherView::default()
            },
            quick: QuickView::default(),
            columns: 8,
            rows: 5,
            icon_size: 44,
            taskbar_height: 56,
            taskbar_position: TaskbarPosition::Bottom,
            taskbar_opacity: 0.86,
            show_search: true,
            reduce_motion: false,
            text_scale: 1.0,
            hovered_app: None,
            hover_search: false,
            hover_quick: false,
        }
    }

    fn app(&self, id: &str) -> Option<&AppView> {
        self.apps.iter().find(|app| app.id == id)
    }
}

pub struct TaskbarFrame {
    pub pixmap: Pixmap,
    pub hits: Vec<HitRegion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Launcher,
    QuickSettings,
}

pub struct OverlayFrame {
    pub pixmap: Pixmap,
    pub hits: Vec<HitRegion>,
    pub kind: OverlayKind,
}

pub struct ShellUi {
    fonts: Fonts,
    icons: IconCache,
}

impl ShellUi {
    pub fn new(data_dirs: Vec<std::path::PathBuf>) -> Self {
        Self {
            fonts: Fonts::new(),
            icons: IconCache::new(data_dirs),
        }
    }

    /// Generate the built-in original gradient wallpaper. The configuration
    /// schema reserves a `wallpaper` path, but this milestone does not load
    /// image files; the generated wallpaper is always used.
    pub fn render_wallpaper(&self, width: i32, height: i32, dark: bool) -> Option<Pixmap> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        let (top, bottom) = if dark {
            ([8, 15, 32], [17, 24, 52])
        } else {
            ([225, 234, 249], [244, 235, 233])
        };
        let base = paint::linear_shader(
            0.0,
            0.0,
            w * 0.35,
            h,
            vec![(0.0, rgba(top, 255)), (1.0, rgba(bottom, 255))],
        )?;
        let mut paint = Paint::default();
        paint.shader = base;
        pixmap.fill_rect(
            Rect::from_xywh(0.0, 0.0, w, h)?,
            &paint,
            Transform::identity(),
            None,
        );

        let blobs: [([u8; 3], f32, f32, f32, u8); 5] = if dark {
            [
                ([38, 108, 190], 0.22, 0.30, 0.46, 112),
                ([80, 63, 182], 0.78, 0.20, 0.42, 92),
                ([20, 146, 160], 0.58, 0.80, 0.44, 80),
                ([210, 124, 58], 0.14, 0.84, 0.30, 54),
                ([112, 82, 220], 0.94, 0.68, 0.28, 58),
            ]
        } else {
            [
                ([92, 142, 240], 0.20, 0.28, 0.44, 92),
                ([164, 133, 238], 0.82, 0.22, 0.42, 82),
                ([244, 171, 120], 0.14, 0.82, 0.34, 94),
                ([108, 190, 218], 0.74, 0.78, 0.38, 72),
                ([250, 208, 152], 0.48, 0.52, 0.30, 50),
            ]
        };
        for (color, cx, cy, radius, alpha) in blobs {
            let Some(shader) = paint::radial_shader(
                w * cx,
                h * cy,
                w.max(h) * radius,
                vec![
                    (0.0, rgba(color, alpha)),
                    (0.55, rgba(color, alpha / 3)),
                    (1.0, rgba(color, 0)),
                ],
            ) else {
                continue;
            };
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h)?,
                &paint,
                Transform::identity(),
                None,
            );
        }

        // A thin low-contrast sheen at the top adds depth without competing
        // with window content.
        if let Some(shader) = paint::linear_shader(
            0.0,
            0.0,
            0.0,
            h * 0.45,
            vec![
                (0.0, rgba([255, 255, 255], if dark { 10 } else { 46 })),
                (1.0, rgba([255, 255, 255], 0)),
            ],
        ) {
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h * 0.45)?,
                &paint,
                Transform::identity(),
                None,
            );
        }
        Some(pixmap)
    }

    /// Render the taskbar strip at logical size `width x snapshot.taskbar_height`.
    pub fn render_taskbar(&mut self, snapshot: &ShellSnapshot, width: i32) -> Option<TaskbarFrame> {
        let height = snapshot.taskbar_height.clamp(40, 96);
        let mut pixmap = Pixmap::new(width.max(1) as u32, height as u32)?;
        let palette = palette(snapshot.dark, snapshot.accent);
        let mut hits = Vec::new();
        let w = width as f32;
        let h = height as f32;
        let scale = snapshot.text_scale.clamp(0.75, 2.0);

        let opacity = (snapshot.taskbar_opacity.clamp(0.35, 1.0) * 255.0).round() as u8;
        let background = with_alpha(taskbar_tint(snapshot.dark), opacity);
        pixmap.fill_rect(
            Rect::from_xywh(0.0, 0.0, w, h)?,
            &{
                let mut paint = Paint::default();
                paint.set_color(background);
                paint
            },
            Transform::identity(),
            None,
        );
        let edge_y = if snapshot.taskbar_position == TaskbarPosition::Bottom {
            0.0
        } else {
            h - 1.0
        };
        paint::fill_rounded_rect(
            &mut pixmap,
            0.0,
            edge_y,
            w,
            1.0,
            0.0,
            if snapshot.dark {
                rgba([255, 255, 255], 20)
            } else {
                rgba([255, 255, 255], 170)
            },
        );

        let fonts = &self.fonts;
        let compact = w < 760.0;
        let hairline = if snapshot.dark {
            rgba([255, 255, 255], 26)
        } else {
            rgba([15, 23, 42], 24)
        };
        let mut left_reserve = 22.0_f32;
        if snapshot.show_search {
            // The reference keeps a circular launcher button, a hairline, and
            // an unfilled search entry. Only the hover state paints a surface.
            let launcher_cx = 28.0;
            if snapshot.launcher.open {
                paint::fill_circle(
                    &mut pixmap,
                    launcher_cx,
                    h * 0.5,
                    17.0,
                    palette.accent_soft,
                );
            }
            paint::launcher_ring(
                &mut pixmap,
                launcher_cx,
                h * 0.5,
                8.5,
                if snapshot.launcher.open {
                    palette.accent
                } else {
                    palette.text
                },
            );
            hits.push(HitRegion {
                x: 8,
                y: 4,
                width: 40,
                height: height - 8,
                action: ShellAction::OpenLauncher,
            });
            paint::fill_rounded_rect(
                &mut pixmap,
                54.0,
                (h - 22.0) * 0.5,
                1.0,
                22.0,
                0.5,
                hairline,
            );
            let search_x = 66.0;
            if snapshot.hover_search {
                paint::fill_rounded_rect(
                    &mut pixmap,
                    search_x - 8.0,
                    (h - 34.0) * 0.5,
                    124.0,
                    34.0,
                    10.0,
                    palette.control_bg_hover,
                );
            }
            paint::search_glyph(
                &mut pixmap,
                search_x + 10.0,
                h * 0.5,
                14.0,
                palette.text_muted,
            );
            if !compact {
                fonts.draw_centered(
                    &mut pixmap,
                    FontWeight::Medium,
                    "Search",
                    search_x + 28.0,
                    h * 0.5,
                    13.5 * scale,
                    palette.text_muted,
                    TextAlign::Left,
                );
            }
            hits.push(HitRegion {
                x: 56,
                y: 4,
                width: 132,
                height: height - 8,
                action: ShellAction::OpenLauncher,
            });
            left_reserve = if compact { 100.0 } else { 176.0 };
        }

        let right_reserve = if compact { 130.0 } else { 202.0 };
        let icon_size = snapshot.icon_size.clamp(28, 64);
        let slot = (icon_size + 12) as f32;
        let items = taskbar_items(snapshot);
        let available = (w - left_reserve - right_reserve).max(slot);
        let max_items = ((available / slot).floor() as usize).max(1);
        let shown = items.len().min(max_items);
        let total = shown as f32 * slot;
        let start = (left_reserve + (w - left_reserve - right_reserve - total) * 0.5).max(left_reserve);
        // Pinned applications form the first group. A hairline separates them
        // from running-only applications, mirroring the grouped reference bar.
        let pinned_group = if snapshot.pinned.is_empty() {
            shown.min(7)
        } else {
            items
                .iter()
                .take(shown)
                .filter(|app| snapshot.pinned.iter().any(|id| id == &app.id))
                .count()
        };

        for (index, app) in items.iter().take(shown).enumerate() {
            let slot_x = start + index as f32 * slot;
            let center_x = slot_x + slot * 0.5;
            let hovered = snapshot.hovered_app.as_deref() == Some(app.id.as_str());
            let tile = (icon_size as f32 + 4.0).min(h as f32 - 8.0);
            let tile_x = center_x - tile * 0.5;
            let tile_y = (h - tile) * 0.5 - 1.0;
            // The reference marks the active app with its indicator, not with
            // a large accent-coloured tile behind the icon.
            if hovered {
                paint::fill_rounded_rect(
                    &mut pixmap,
                    tile_x,
                    tile_y,
                    tile,
                    tile,
                    13.0,
                    palette.tile_hover,
                );
            }
            let draw_size = (icon_size - 4).max(24);
            let icon = self
                .icons
                .get(app.icon.as_deref(), &app.name, draw_size as u32, fonts);
            pixmap.draw_pixmap(
                (center_x - draw_size as f32 * 0.5).round() as i32,
                ((h - draw_size as f32) * 0.5 - 1.0).round() as i32,
                icon.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            if app.running > 0 {
                let dot_y = h - 7.0;
                if app.active {
                    paint::fill_rounded_rect(
                        &mut pixmap,
                        center_x - 7.0,
                        dot_y - 1.5,
                        14.0,
                        3.0,
                        1.5,
                        palette.accent,
                    );
                } else {
                    paint::fill_circle(&mut pixmap, center_x, dot_y, 2.0, palette.accent);
                }
            }
            hits.push(HitRegion {
                x: (slot_x + 2.0) as i32,
                y: 4,
                width: (slot - 4.0) as i32,
                height: height - 8,
                action: ShellAction::ActivateApp(app.id.clone()),
            });
        }
        if pinned_group > 0 && pinned_group < shown {
            let divider_x = start + pinned_group as f32 * slot;
            paint::fill_rounded_rect(
                &mut pixmap,
                divider_x,
                (h - 22.0) * 0.5,
                1.0,
                22.0,
                0.5,
                hairline,
            );
        }

        // Right status cluster: only real state is shown. Do Not Disturb has a
        // bell (opens the control center); no fake network, volume, or battery
        // indicators are drawn, because no service supplies them yet.
        let quick_size = 36.0;
        let quick_x = w - 48.0;
        let quick_y = (h - quick_size) * 0.5;
        if snapshot.hover_quick || snapshot.quick.open {
            paint::fill_rounded_rect(
                &mut pixmap,
                quick_x,
                quick_y,
                quick_size,
                quick_size,
                11.0,
                palette.control_bg_hover,
            );
        }
        paint::fill_rounded_rect(
            &mut pixmap,
            w - 60.0,
            (h - 22.0) * 0.5,
            1.0,
            22.0,
            0.5,
            hairline,
        );
        if !compact {
            let bell_cx = w - 190.0;
            if snapshot.dnd {
                paint::fill_circle(
                    &mut pixmap,
                    bell_cx,
                    h * 0.5,
                    15.0,
                    palette.accent_soft,
                );
            }
            paint::bell_glyph(
                &mut pixmap,
                bell_cx,
                h * 0.5,
                16.0,
                if snapshot.dnd {
                    palette.accent
                } else {
                    palette.text_muted
                },
            );
            paint::fill_rounded_rect(
                &mut pixmap,
                w - 168.0,
                (h - 22.0) * 0.5,
                1.0,
                22.0,
                0.5,
                hairline,
            );
        }
        paint::sliders_glyph(
            &mut pixmap,
            quick_x + quick_size * 0.5,
            h * 0.5,
            19.0,
            if snapshot.quick.open {
                palette.accent
            } else {
                palette.text
            },
        );
        if snapshot.dnd {
            paint::fill_circle(
                &mut pixmap,
                quick_x + quick_size - 7.0,
                quick_y + 8.0,
                3.0,
                palette.accent,
            );
        }

        let clock_right = w - 72.0;
        let clock_center = h * 0.5;
        if !compact {
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::SemiBold,
                &snapshot.time,
                clock_right,
                clock_center - 7.0,
                14.0 * scale,
                palette.text,
                TextAlign::Right,
            );
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::Regular,
                &snapshot.date,
                clock_right,
                clock_center + 10.0,
                10.5 * scale,
                palette.text_muted,
                TextAlign::Right,
            );
        } else {
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::SemiBold,
                &snapshot.time,
                clock_right,
                clock_center,
                13.0 * scale,
                palette.text,
                TextAlign::Right,
            );
        }
        hits.push(HitRegion {
            x: (w - 202.0).max(0.0) as i32,
            y: 4,
            width: 198.min(width),
            height: height - 8,
            action: ShellAction::OpenQuickSettings,
        });

        Some(TaskbarFrame { pixmap, hits })
    }

    /// Render a full-output transparent overlay above windows. The taskbar is
    /// layered above this overlay by the compositor, so it stays reachable.
    pub fn render_overlay(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        if snapshot.launcher.open {
            self.render_launcher(snapshot, width, height)
        } else if snapshot.quick.open {
            self.render_quick_settings(snapshot, width, height)
        } else {
            None
        }
    }

    fn render_launcher(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let h = height as f32;
        let palette = palette(snapshot.dark, snapshot.accent);
        let scale = snapshot.text_scale.clamp(0.75, 2.0);
        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];

        // The renderer intentionally does not fake a backdrop blur. The scrim
        // is a translucent material until the compositor's blur pass lands.
        let scrim_top = if snapshot.dark {
            rgba([4, 7, 15], 220)
        } else {
            rgba([9, 12, 22], 205)
        };
        let scrim_bottom = if snapshot.dark {
            rgba([7, 10, 20], 188)
        } else {
            rgba([12, 15, 27], 176)
        };
        if let Some(shader) =
            paint::linear_shader(0.0, 0.0, 0.0, h, vec![(0.0, scrim_top), (1.0, scrim_bottom)])
        {
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h)?,
                &paint,
                Transform::identity(),
                None,
            );
        }
        if let Some(shader) = paint::radial_shader(
            w * 0.5,
            h * 0.48,
            w.max(h) * 0.55,
            vec![
                (0.0, with_alpha(palette.accent, 34)),
                (0.55, with_alpha(palette.accent, 10)),
                (1.0, with_alpha(palette.accent, 0)),
            ],
        ) {
            let mut paint = Paint::default();
            paint.shader = shader;
            pixmap.fill_rect(
                Rect::from_xywh(0.0, 0.0, w, h)?,
                &paint,
                Transform::identity(),
                None,
            );
        }

        let fonts = &self.fonts;
        let search_w = (w - 96.0).clamp(320.0, 640.0);
        let search_h = 46.0;
        let search_x = (w - search_w) * 0.5;
        let search_y = 46.0;
        paint::fill_rounded_rect(
            &mut pixmap,
            search_x,
            search_y + 3.0,
            search_w,
            search_h,
            search_h * 0.5,
            rgba([0, 0, 0], 46),
        );
        paint::fill_rounded_rect(
            &mut pixmap,
            search_x,
            search_y,
            search_w,
            search_h,
            search_h * 0.5,
            rgba([28, 31, 40], 238),
        );
        paint::stroke_rounded_rect(
            &mut pixmap,
            search_x + 0.5,
            search_y + 0.5,
            search_w - 1.0,
            search_h - 1.0,
            search_h * 0.5,
            rgba([255, 255, 255], 34),
            1.0,
        );
        paint::search_glyph(
            &mut pixmap,
            search_x + 28.0,
            search_y + search_h * 0.5,
            18.0,
            rgba([201, 207, 221], 230),
        );
        let query = snapshot.launcher.query.as_str();
        let (shown_text, text_color) = if query.is_empty() {
            ("Search apps", rgba([151, 158, 176], 235))
        } else {
            (query, rgba([247, 248, 252], 255))
        };
        let query_px = 15.0 * scale;
        let max_text_width = search_w - 96.0;
        let fitted = fonts.fit(FontWeight::Medium, shown_text, query_px, max_text_width);
        let text_width = fonts.draw_centered(
            &mut pixmap,
            FontWeight::Medium,
            &fitted,
            search_x + 50.0,
            search_y + search_h * 0.5,
            query_px,
            text_color,
            TextAlign::Left,
        );
        if !query.is_empty() {
            let caret_x = (search_x + 52.0 + text_width).min(search_x + search_w - 44.0);
            paint::fill_rounded_rect(
                &mut pixmap,
                caret_x,
                search_y + 13.0,
                1.8,
                search_h - 26.0,
                0.9,
                palette.accent,
            );
            let close_x = search_x + search_w - 26.0;
            let close_y = search_y + search_h * 0.5;
            paint::fill_circle(&mut pixmap, close_x, close_y, 12.0, rgba([255, 255, 255], 24));
            paint::close_glyph(&mut pixmap, close_x, close_y, 7.0, rgba([225, 229, 238], 235));
            hits.push(HitRegion {
                x: (close_x - 16.0) as i32,
                y: (close_y - 16.0) as i32,
                width: 32,
                height: 32,
                action: ShellAction::ClearSearch,
            });
        }
        hits.push(HitRegion {
            x: search_x as i32,
            y: search_y as i32,
            width: search_w as i32,
            height: search_h as i32,
            action: ShellAction::Consume,
        });

        let columns = snapshot.columns.clamp(4, 10);
        let rows = snapshot.rows.clamp(3, 8);
        let page_size = columns * rows;

        let mut results: Vec<&AppView> = snapshot
            .launcher
            .results
            .iter()
            .filter_map(|id| snapshot.app(id))
            .collect();
        if results.is_empty() && snapshot.launcher.query.trim().is_empty() {
            results = snapshot.apps.iter().collect();
        }

        let taskbar_height = snapshot.taskbar_height.clamp(40, 96) as f32;
        let grid_top = search_y + search_h + 38.0;
        let grid_bottom = h - taskbar_height - 64.0;
        let available_h = (grid_bottom - grid_top).max(120.0);
        let cell_w = ((w - 120.0) / columns as f32).min(134.0).max(82.0);
        let cell_h = (available_h / rows as f32).clamp(88.0, 124.0);
        let grid_w = cell_w * columns as f32;
        let grid_x = (w - grid_w) * 0.5;
        let grid_y = grid_top + ((available_h - cell_h * rows as f32) * 0.5).max(0.0);

        if results.is_empty() {
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::SemiBold,
                "No applications found",
                w * 0.5,
                h * 0.42,
                20.0 * scale,
                rgba([242, 244, 250], 245),
                TextAlign::Center,
            );
            fonts.draw_centered(
                &mut pixmap,
                FontWeight::Regular,
                "Try a different search or press Esc to close",
                w * 0.5,
                h * 0.42 + 30.0,
                13.5 * scale,
                rgba([170, 177, 193], 235),
                TextAlign::Center,
            );
        } else {
            let page_count = results.len().div_ceil(page_size).max(1);
            let page = snapshot.launcher.page.min(page_count - 1);
            let start = page * page_size;
            let selected = snapshot.launcher.selected.min(results.len() - 1);

            for (offset, app) in results.iter().skip(start).take(page_size).enumerate() {
                let absolute_index = start + offset;
                let column = offset % columns;
                let row = offset / columns;
                let cell_x = grid_x + column as f32 * cell_w;
                let cell_y = grid_y + row as f32 * cell_h;
                let is_selected = absolute_index == selected;
                let is_hovered = snapshot.hovered_app.as_deref() == Some(app.id.as_str());
                if is_selected || is_hovered {
                    paint::fill_rounded_rect(
                        &mut pixmap,
                        cell_x + 6.0,
                        cell_y + 2.0,
                        cell_w - 12.0,
                        cell_h - 6.0,
                        18.0,
                        if is_selected {
                            rgba([255, 255, 255], 34)
                        } else {
                            rgba([255, 255, 255], 18)
                        },
                    );
                    if is_selected {
                        paint::stroke_rounded_rect(
                            &mut pixmap,
                            cell_x + 6.5,
                            cell_y + 2.5,
                            cell_w - 13.0,
                            cell_h - 7.0,
                            18.0,
                            with_alpha(palette.accent, 190),
                            1.5,
                        );
                    }
                }
                let icon_size = 64;
                let icon_x = cell_x + (cell_w - icon_size as f32) * 0.5;
                let icon_y = cell_y + 9.0;
                let icon = self
                    .icons
                    .get(app.icon.as_deref(), &app.name, icon_size, fonts);
                pixmap.draw_pixmap(
                    icon_x.round() as i32,
                    icon_y.round() as i32,
                    icon.as_ref().as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let label = fonts.fit(
                    FontWeight::Medium,
                    &app.name,
                    13.0 * scale,
                    (cell_w - 14.0).max(40.0),
                );
                fonts.draw_centered(
                    &mut pixmap,
                    FontWeight::Medium,
                    &label,
                    cell_x + cell_w * 0.5,
                    icon_y + icon_size as f32 + 19.0,
                    13.0 * scale,
                    if is_selected {
                        rgba([255, 255, 255], 255)
                    } else {
                        rgba([225, 229, 240], 242)
                    },
                    TextAlign::Center,
                );
                if app.running > 0 {
                    paint::fill_circle(
                        &mut pixmap,
                        cell_x + cell_w * 0.5,
                        cell_y + cell_h - 7.0,
                        2.2,
                        with_alpha(palette.accent, 255),
                    );
                }
                hits.push(HitRegion {
                    x: cell_x as i32,
                    y: cell_y as i32,
                    width: cell_w as i32,
                    height: cell_h as i32,
                    action: ShellAction::LaunchApp(app.id.clone()),
                });
            }

            if page_count > 1 {
                let arrow_y = grid_top + available_h * 0.5;
                let arrow_radius = 18.0;
                let left_x = (grid_x - 38.0).max(22.0);
                let right_x = (grid_x + grid_w + 38.0).min(w - 22.0);
                if page > 0 {
                    paint::fill_circle(
                        &mut pixmap,
                        left_x,
                        arrow_y,
                        arrow_radius,
                        rgba([255, 255, 255], 24),
                    );
                    paint::chevron_glyph(
                        &mut pixmap,
                        left_x,
                        arrow_y,
                        10.0,
                        rgba([244, 246, 252], 245),
                        true,
                    );
                    hits.push(HitRegion {
                        x: (left_x - arrow_radius) as i32,
                        y: (arrow_y - arrow_radius) as i32,
                        width: (arrow_radius * 2.0) as i32,
                        height: (arrow_radius * 2.0) as i32,
                        action: ShellAction::LauncherPage(-1),
                    });
                }
                if page + 1 < page_count {
                    paint::fill_circle(
                        &mut pixmap,
                        right_x,
                        arrow_y,
                        arrow_radius,
                        rgba([255, 255, 255], 24),
                    );
                    paint::chevron_glyph(
                        &mut pixmap,
                        right_x,
                        arrow_y,
                        10.0,
                        rgba([244, 246, 252], 245),
                        false,
                    );
                    hits.push(HitRegion {
                        x: (right_x - arrow_radius) as i32,
                        y: (arrow_y - arrow_radius) as i32,
                        width: (arrow_radius * 2.0) as i32,
                        height: (arrow_radius * 2.0) as i32,
                        action: ShellAction::LauncherPage(1),
                    });
                }

                let dots_y = h - taskbar_height - 28.0;
                let dot_spacing = 16.0;
                let dots_w = (page_count - 1) as f32 * dot_spacing;
                for index in 0..page_count {
                    let x = w * 0.5 - dots_w * 0.5 + index as f32 * dot_spacing;
                    if index == page {
                        paint::fill_rounded_rect(
                            &mut pixmap,
                            x - 8.0,
                            dots_y - 2.0,
                            16.0,
                            4.0,
                            2.0,
                            rgba([255, 255, 255], 235),
                        );
                    } else {
                        paint::fill_circle(
                            &mut pixmap,
                            x,
                            dots_y,
                            2.2,
                            rgba([255, 255, 255], 86),
                        );
                    }
                }
            }
        }

        fonts.draw_centered(
            &mut pixmap,
            FontWeight::Regular,
            "Enter to open  ·  Esc to close",
            w * 0.5,
            h - taskbar_height - 54.0,
            11.5 * scale,
            rgba([176, 183, 199], 190),
            TextAlign::Center,
        );

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::Launcher,
        })
    }

    fn render_quick_settings(
        &mut self,
        snapshot: &ShellSnapshot,
        width: i32,
        height: i32,
    ) -> Option<OverlayFrame> {
        let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
        let w = width as f32;
        let h = height as f32;
        let palette = palette(snapshot.dark, snapshot.accent);
        let scale = snapshot.text_scale.clamp(0.75, 2.0);
        let mut hits = vec![HitRegion {
            x: 0,
            y: 0,
            width,
            height,
            action: ShellAction::CloseOverlay,
        }];

        // Clicking outside dismisses the panel. The scrim is intentionally
        // lighter than the launcher so window context stays visible.
        pixmap.fill_rect(
            Rect::from_xywh(0.0, 0.0, w, h)?,
            &{
                let mut paint = Paint::default();
                paint.set_color(rgba([0, 0, 0], 64));
                paint
            },
            Transform::identity(),
            None,
        );

        let taskbar_height = snapshot.taskbar_height.clamp(40, 96) as f32;
        let panel_w = (w - 28.0).min(384.0).max(300.0);
        let panel_h = 438.0_f32.min(h - taskbar_height - 28.0).max(360.0);
        let panel_x = w - panel_w - 16.0;
        let panel_y = if snapshot.taskbar_position == TaskbarPosition::Top {
            taskbar_height + 14.0
        } else {
            (h - taskbar_height - panel_h - 14.0).max(12.0)
        };
        let radius = 26.0;

        // Layered soft shadow. A future compositor blur pass can replace this
        // with a real backdrop material; the panel still reads correctly now.
        for (offset, alpha) in [(10.0, 14), (6.0, 18), (3.0, 24)] {
            paint::fill_rounded_rect(
                &mut pixmap,
                panel_x + offset * 0.25,
                panel_y + offset,
                panel_w,
                panel_h,
                radius,
                rgba([0, 0, 0], alpha),
            );
        }
        let panel_fill = if snapshot.dark {
            rgba([27, 29, 36], 246)
        } else {
            rgba([248, 249, 252], 246)
        };
        paint::fill_rounded_rect(
            &mut pixmap,
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            radius,
            panel_fill,
        );
        paint::stroke_rounded_rect(
            &mut pixmap,
            panel_x + 0.5,
            panel_y + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            radius,
            palette.panel_border,
            1.0,
        );
        hits.push(HitRegion {
            x: panel_x as i32,
            y: panel_y as i32,
            width: panel_w as i32,
            height: panel_h as i32,
            action: ShellAction::Consume,
        });

        let fonts = &self.fonts;
        fonts.draw(
            &mut pixmap,
            FontWeight::SemiBold,
            "Control Center",
            panel_x + 24.0,
            panel_y + 38.0,
            18.0 * scale,
            palette.text,
            TextAlign::Left,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::Regular,
            "Harmony Desktop",
            panel_x + 24.0,
            panel_y + 58.0,
            11.5 * scale,
            palette.text_muted,
            TextAlign::Left,
        );
        let close_x = panel_x + panel_w - 34.0;
        let close_y = panel_y + 32.0;
        paint::fill_circle(&mut pixmap, close_x, close_y, 15.0, palette.control_bg);
        paint::close_glyph(&mut pixmap, close_x, close_y, 8.0, palette.text_muted);
        hits.push(HitRegion {
            x: (close_x - 18.0) as i32,
            y: (close_y - 18.0) as i32,
            width: 36,
            height: 36,
            action: ShellAction::CloseOverlay,
        });
        paint::fill_rounded_rect(
            &mut pixmap,
            panel_x + 20.0,
            panel_y + 78.0,
            panel_w - 40.0,
            1.0,
            0.5,
            palette.panel_border,
        );

        // Compact 2 x 2 quick-tile grid like the reference. Only real persisted
        // controls are toggles; the media slot states that the service is not
        // connected instead of drawing a dead play button.
        let tile_x = panel_x + 18.0;
        let tile_w = panel_w - 36.0;
        let tile_gap = 10.0;
        let tile_h = 92.0;
        let tile_col_w = (tile_w - tile_gap) * 0.5;
        let first_y = panel_y + 92.0;

        let tiles = [
            QuickTile {
                title: "Dark mode",
                subtitle: if snapshot.dark { "On" } else { "Off" },
                glyph: QuickGlyph::Sun,
                active: snapshot.dark,
                enabled: true,
                action: ShellAction::ToggleDarkMode,
            },
            QuickTile {
                title: "Do not disturb",
                subtitle: if snapshot.dnd { "Silenced" } else { "Allowed" },
                glyph: QuickGlyph::Focus,
                active: snapshot.dnd,
                enabled: true,
                action: ShellAction::ToggleDoNotDisturb,
            },
            QuickTile {
                title: "Taskbar",
                subtitle: match snapshot.taskbar_position {
                    TaskbarPosition::Bottom => "Bottom edge",
                    TaskbarPosition::Top => "Top edge",
                },
                glyph: QuickGlyph::Taskbar,
                active: snapshot.taskbar_position == TaskbarPosition::Top,
                enabled: true,
                action: ShellAction::ToggleTaskbarPosition,
            },
            QuickTile {
                title: "Media",
                subtitle: "Not available",
                glyph: QuickGlyph::Media,
                active: false,
                enabled: false,
                action: ShellAction::Consume,
            },
        ];

        for (index, tile) in tiles.into_iter().enumerate() {
            let column = index % 2;
            let row = index / 2;
            let x = tile_x + column as f32 * (tile_col_w + tile_gap);
            let y = first_y + row as f32 * (tile_h + tile_gap);
            let highlighted = tile.enabled && tile.active;
            paint::fill_rounded_rect(
                &mut pixmap,
                x,
                y,
                tile_col_w,
                tile_h,
                20.0,
                if highlighted {
                    palette.accent
                } else if tile.enabled {
                    palette.tile
                } else {
                    with_alpha(palette.tile, if snapshot.dark { 120 } else { 170 })
                },
            );
            let icon_cx = x + 30.0;
            let icon_cy = y + 32.0;
            paint::fill_circle(
                &mut pixmap,
                icon_cx,
                icon_cy,
                18.0,
                if highlighted {
                    rgba([255, 255, 255], 34)
                } else {
                    palette.control_bg
                },
            );
            let icon_color = if highlighted {
                palette.on_accent
            } else {
                palette.text_muted
            };
            match tile.glyph {
                QuickGlyph::Sun => paint::sun_glyph(&mut pixmap, icon_cx, icon_cy, 17.0, icon_color),
                QuickGlyph::Focus => paint::focus_glyph(&mut pixmap, icon_cx, icon_cy, 18.0, icon_color),
                QuickGlyph::Taskbar => paint::taskbar_glyph(
                    &mut pixmap,
                    icon_cx,
                    icon_cy,
                    17.0,
                    icon_color,
                    snapshot.taskbar_position == TaskbarPosition::Top,
                ),
                QuickGlyph::Media => {
                    paint::speaker_glyph(&mut pixmap, icon_cx, icon_cy, 17.0, icon_color)
                }
            }
            let title_color = if highlighted {
                palette.on_accent
            } else if tile.enabled {
                palette.text
            } else {
                palette.text_muted
            };
            let title = fonts.fit(
                FontWeight::SemiBold,
                tile.title,
                13.5 * scale,
                tile_col_w - 28.0,
            );
            fonts.draw(
                &mut pixmap,
                FontWeight::SemiBold,
                &title,
                x + 16.0,
                y + 64.0,
                13.5 * scale,
                title_color,
                TextAlign::Left,
            );
            let subtitle = fonts.fit(
                FontWeight::Regular,
                tile.subtitle,
                11.0 * scale,
                tile_col_w - 28.0,
            );
            fonts.draw(
                &mut pixmap,
                FontWeight::Regular,
                &subtitle,
                x + 16.0,
                y + 81.0,
                11.0 * scale,
                if highlighted {
                    rgba([255, 255, 255], 214)
                } else {
                    palette.text_muted
                },
                TextAlign::Left,
            );
            hits.push(HitRegion {
                x: x as i32,
                y: y as i32,
                width: tile_col_w as i32,
                height: tile_h as i32,
                action: tile.action,
            });
        }

        let info_y = first_y + 2.0 * (tile_h + tile_gap) + 2.0;
        let info_h = (panel_y + panel_h - 16.0 - info_y).max(72.0);
        paint::fill_rounded_rect(
            &mut pixmap,
            tile_x,
            info_y,
            tile_w,
            info_h,
            20.0,
            with_alpha(palette.tile, if snapshot.dark { 120 } else { 170 }),
        );
        let info_title = fonts.fit(
            FontWeight::SemiBold,
            "System services not connected",
            12.5 * scale,
            tile_w - 32.0,
        );
        fonts.draw(
            &mut pixmap,
            FontWeight::SemiBold,
            &info_title,
            tile_x + 16.0,
            info_y + 26.0,
            12.5 * scale,
            palette.text,
            TextAlign::Left,
        );
        for (row, line) in [
            "Network, audio, Bluetooth, brightness and power",
            "controls are unavailable in this build. No placeholder",
            "toggles are shown for them.",
        ]
        .into_iter()
        .enumerate()
        {
            let fitted = fonts.fit(
                FontWeight::Regular,
                line,
                11.0 * scale,
                tile_w - 32.0,
            );
            fonts.draw(
                &mut pixmap,
                FontWeight::Regular,
                &fitted,
                tile_x + 16.0,
                info_y + 47.0 + row as f32 * 17.0,
                11.0 * scale,
                palette.text_muted,
                TextAlign::Left,
            );
        }

        Some(OverlayFrame {
            pixmap,
            hits,
            kind: OverlayKind::QuickSettings,
        })
    }
}

struct QuickTile {
    title: &'static str,
    subtitle: &'static str,
    glyph: QuickGlyph,
    active: bool,
    /// False for services that do not exist in this build. Such tiles paint a
    /// muted "Not available" state and are not toggleable.
    enabled: bool,
    action: ShellAction,
}

#[derive(Clone, Copy)]
enum QuickGlyph {
    Sun,
    Focus,
    Taskbar,
    Media,
}

/// Pinned apps first, then running apps not already pinned. An empty pinned
/// list uses the first seven discovered applications so the first session is
/// useful without a hard-coded list.
fn taskbar_items(snapshot: &ShellSnapshot) -> Vec<&AppView> {
    let mut items = Vec::new();
    if snapshot.pinned.is_empty() {
        for app in snapshot.apps.iter().take(7) {
            items.push(app);
        }
    } else {
        for id in &snapshot.pinned {
            if let Some(app) = snapshot.app(id) {
                if !items.iter().any(|item: &&AppView| item.id == app.id) {
                    items.push(app);
                }
            }
        }
    }
    for app in &snapshot.apps {
        if app.running > 0 && !items.iter().any(|item| item.id == app.id) {
            items.push(app);
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> ShellUi {
        ShellUi::new(Vec::new())
    }

    #[test]
    fn wallpaper_fills_requested_size_and_is_opaque() {
        let ui = ui();
        let pixmap = ui.render_wallpaper(640, 360, false).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (640, 360));
        assert!(pixmap.data().chunks_exact(4).all(|pixel| pixel[3] == 255));
        let dark = ui.render_wallpaper(640, 360, true).unwrap();
        assert_ne!(pixmap.data(), dark.data());
    }

    #[test]
    fn taskbar_has_search_apps_and_status_hit_regions() {
        let mut ui = ui();
        let snapshot = ShellSnapshot::sample(false);
        let frame = ui.render_taskbar(&snapshot, 1280).unwrap();
        assert_eq!(frame.pixmap.width(), 1280);
        assert_eq!(frame.pixmap.height(), 56);
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::OpenLauncher));
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::OpenQuickSettings));
        assert!(frame.hits.iter().any(|hit| matches!(
            &hit.action,
            ShellAction::ActivateApp(id) if id == "org.harmony.files.desktop"
        )));
        assert!(frame.hits.iter().any(|hit| matches!(
            &hit.action,
            ShellAction::ActivateApp(id) if id == "org.harmony.browser.desktop"
        )));
    }

    #[test]
    fn hit_testing_uses_topmost_region() {
        let regions = vec![
            HitRegion {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
                action: ShellAction::CloseOverlay,
            },
            HitRegion {
                x: 20,
                y: 20,
                width: 30,
                height: 30,
                action: ShellAction::OpenLauncher,
            },
        ];
        assert_eq!(hit_test(&regions, 25.0, 25.0), Some(ShellAction::OpenLauncher));
        assert_eq!(hit_test(&regions, 80.0, 80.0), Some(ShellAction::CloseOverlay));
        assert_eq!(hit_test(&regions, 120.0, 80.0), None);
    }

    #[test]
    fn launcher_renders_cells_and_launch_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(true);
        snapshot.launcher.open = true;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::Launcher);
        assert_eq!((frame.pixmap.width(), frame.pixmap.height()), (1280, 800));
        let launch_actions = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::LaunchApp(_)))
            .count();
        assert_eq!(launch_actions, 12);
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::CloseOverlay));
    }

    #[test]
    fn launcher_paginates_and_exposes_page_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.launcher.open = true;
        snapshot.columns = 4;
        snapshot.rows = 3;
        snapshot.apps.push(AppView {
            id: "org.harmony.extra.desktop".into(),
            name: "Extra".into(),
            icon: None,
            running: 0,
            active: false,
        });
        snapshot
            .launcher
            .results
            .push("org.harmony.extra.desktop".into());
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.action == ShellAction::LauncherPage(1)));
        let page = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::LaunchApp(_)))
            .count();
        assert_eq!(page, 12);
    }

    #[test]
    fn launcher_shows_empty_state_for_unmatched_query() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.launcher.open = true;
        snapshot.launcher.query = "zzzz-no-match".into();
        snapshot.launcher.results.clear();
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert!(!frame
            .hits
            .iter()
            .any(|hit| matches!(hit.action, ShellAction::LaunchApp(_))));
        // Empty state still paints the scrim and search field.
        assert!(frame.pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn quick_settings_exposes_only_real_actions() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.quick.open = true;
        let frame = ui.render_overlay(&snapshot, 1280, 800).unwrap();
        assert_eq!(frame.kind, OverlayKind::QuickSettings);
        for expected in [
            ShellAction::ToggleDarkMode,
            ShellAction::ToggleDoNotDisturb,
            ShellAction::ToggleTaskbarPosition,
            ShellAction::CloseOverlay,
        ] {
            assert!(frame.hits.iter().any(|hit| hit.action == expected));
        }
    }

    #[test]
    fn no_overlay_returns_none() {
        let mut ui = ui();
        let snapshot = ShellSnapshot::sample(false);
        assert!(ui.render_overlay(&snapshot, 800, 600).is_none());
    }

    #[test]
    fn taskbar_overflow_never_draws_past_available_space() {
        let mut ui = ui();
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.apps = (0..40)
            .map(|index| AppView {
                id: format!("app{index}.desktop"),
                name: format!("App {index}"),
                icon: None,
                running: usize::from(index < 30),
                active: index == 0,
            })
            .collect();
        snapshot.pinned.clear();
        let frame = ui.render_taskbar(&snapshot, 900).unwrap();
        let app_hits = frame
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, ShellAction::ActivateApp(_)))
            .count();
        assert!(app_hits > 0);
        assert!(app_hits < 30);
    }
}
