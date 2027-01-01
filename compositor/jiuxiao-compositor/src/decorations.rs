//! HarmonyOS-style server-side decorations (SSD).
//!
//! External clients that bind `xdg-decoration` are forced into server-side
//! mode and get a compositor-drawn titlebar. JiuXiao's own applications (for
//! example File Manager) draw their client-side chrome themselves and never
//! enter [`JiuXiaoState::ssd_surfaces`], so they are not decorated twice.
//!
//! The titlebar height is dynamic: its 38 px base (at text scale 1.0) is
//! multiplied by the UI text scale, and it is part of the cache key, so every
//! piece of geometry — rendering, hit-testing, resize and maximize — follows
//! the same value when the user changes the display scale.

use std::collections::{HashMap, HashSet};

use jiuxiao_ui::{
    controls::paint,
    typography::{FontWeight, Fonts, TextAlign},
    window::{
        draw_glyph,
        tokens::{
            WINDOW_CONTROL_GAP, WINDOW_CONTROL_HEIGHT, WINDOW_CONTROL_RIGHT_INSET,
            WINDOW_CONTROL_WIDTH, WINDOW_RADIUS,
        },
        ChromeGlyph, ChromeTheme,
    },
};
use smithay::{
    desktop::Window,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle},
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};
use jiuxiao_gfx::Pixmap;

use crate::{grabs::MoveSurfaceGrab, state::JiuXiaoState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitlebarButton {
    Minimize,
    Maximize,
    Close,
}

impl TitlebarButton {
    fn glyph(self) -> ChromeGlyph {
        match self {
            Self::Minimize => ChromeGlyph::Minimize,
            Self::Maximize => ChromeGlyph::Maximize,
            Self::Close => ChromeGlyph::Close,
        }
    }
}

/// Metrics derived from the current dynamic titlebar height. The reference
/// values are the shared window-control tokens at the SSD base height; every
/// measurement scales linearly with the current height.
#[derive(Debug, Clone, Copy)]
struct TitlebarMetrics {
    height: f32,
    control_width: f32,
    control_height: f32,
    control_top: f32,
    right_inset: f32,
    gap: f32,
    icon: f32,
    title_px: f32,
}

fn titlebar_metrics(height: i32) -> TitlebarMetrics {
    let height = height.max(1) as f32;
    let scale = height / SSD_TITLEBAR_BASE_HEIGHT;
    let control_width = WINDOW_CONTROL_WIDTH * scale;
    let control_height = WINDOW_CONTROL_HEIGHT * scale;
    TitlebarMetrics {
        height,
        control_width,
        control_height,
        control_top: (height - control_height).max(0.0) * 0.5,
        right_inset: WINDOW_CONTROL_RIGHT_INSET * scale,
        gap: WINDOW_CONTROL_GAP * scale,
        icon: 14.0 * scale,
        title_px: 14.0 * scale,
    }
}

/// A cached titlebar. The cache key includes `height`, `width`, `title`,
/// `active`, `maximized`, `dark` and `hover`; a buffer is only re-rasterized
/// when one of those inputs changes.
pub struct SystemDecoration {
    pub width: i32,
    pub height: i32,
    pub title: String,
    pub active: bool,
    pub maximized: bool,
    pub dark: bool,
    pub hover: Option<TitlebarButton>,
    pub pixmap: Pixmap,
    /// Light gray outline; `None` for maximized windows.
    pub border: Option<WindowBorder>,
}

/// A 1 px outline around the whole SSD window. It is kept as thin pieces so a
/// resize never uploads a window-sized texture.
pub struct WindowBorder {
    /// Total height: titlebar plus client content.
    pub full_height: i32,
    /// Rows at the top and bottom that hold the rounded corners.
    pub corner: i32,
    pub top: Pixmap,
    pub bottom: Pixmap,
    /// One pixel wide; used for both the left and the right edge.
    pub side: Pixmap,
}

fn render_border(width: i32, full_height: i32, dark: bool) -> Option<WindowBorder> {
    let corner = WINDOW_RADIUS.ceil() as i32;
    if width <= corner * 2 || full_height <= corner * 2 {
        return None;
    }
    let shade = if dark { 88 } else { 200 };
    let color = jiuxiao_gfx::Color::from_rgba8(shade, shade, shade, 255);
    let arc = |offset: i32| {
        let mut pixmap = Pixmap::new(width as u32, corner as u32)?;
        paint::stroke_rounded_rect(
            &mut pixmap,
            0.5,
            offset as f32 + 0.5,
            width as f32 - 1.0,
            full_height as f32 - 1.0,
            WINDOW_RADIUS - 0.5,
            color,
            1.0,
        );
        Some(pixmap)
    };
    let side_height = full_height - corner * 2;
    let mut side = Pixmap::new(1, side_height as u32)?;
    paint::fill_rounded_rect(&mut side, 0.0, 0.0, 1.0, side_height as f32, 0.0, color);
    Some(WindowBorder {
        full_height,
        corner,
        top: arc(0)?,
        bottom: arc(corner - full_height)?,
        side,
    })
}

/// Base SSD titlebar height at text scale 1.0. The actual height is always
/// derived through [`ssd_titlebar_height`] so display-scale changes cascade
/// through rendering, hit-testing, resize and maximize.
const SSD_TITLEBAR_BASE_HEIGHT: f32 = 38.0;

/// Resolve the current system titlebar height from the UI text scale. This is
/// intentionally not a fixed pixel constant: `text_scale` (the compositor's
/// appearance scale) drives the height.
pub fn ssd_titlebar_height(text_scale: f32) -> i32 {
    (SSD_TITLEBAR_BASE_HEIGHT * text_scale.clamp(0.75, 2.0))
        .max(24.0)
        .round() as i32
}

/// Button under a point relative to the titlebar top-left. The button hit
/// zones span the full titlebar height and scale with [`titlebar_metrics`].
pub fn titlebar_button_at(
    width: f32,
    height: i32,
    local_x: f32,
    local_y: f32,
) -> Option<TitlebarButton> {
    if width <= 0.0 || local_x < 0.0 || local_x >= width {
        return None;
    }
    let metrics = titlebar_metrics(height);
    if local_y < 0.0 || local_y >= metrics.height {
        return None;
    }
    let base = width - metrics.right_inset - metrics.control_width * 3.0 - metrics.gap * 2.0;
    for (index, button) in [
        TitlebarButton::Minimize,
        TitlebarButton::Maximize,
        TitlebarButton::Close,
    ]
    .into_iter()
    .enumerate()
    {
        let left = base + index as f32 * (metrics.control_width + metrics.gap);
        if local_x >= left && local_x < left + metrics.control_width {
            return Some(button);
        }
    }
    None
}

fn toplevel_title(toplevel: &smithay::wayland::shell::xdg::ToplevelSurface) -> (String, String) {
    with_states(toplevel.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .expect("xdg toplevel data")
            .lock()
            .expect("xdg toplevel data lock");
        (
            data.title.clone().unwrap_or_default(),
            data.app_id.clone().unwrap_or_default(),
        )
    })
}

fn toplevel_app_id(toplevel: &smithay::wayland::shell::xdg::ToplevelSurface) -> String {
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .expect("xdg toplevel data")
            .lock()
            .expect("xdg toplevel data lock")
            .app_id
            .clone()
            .unwrap_or_default()
    })
}

fn draw_restore_glyph(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    size: f32,
    color: jiuxiao_gfx::Color,
) {
    let s = size / 14.0;
    let line = (1.25 * s).max(1.0);
    paint::stroke_rounded_rect(
        pixmap,
        cx - 6.0 * s,
        cy - 6.0 * s,
        8.0 * s,
        8.0 * s,
        1.5 * s,
        color,
        line,
    );
    paint::stroke_rounded_rect(
        pixmap,
        cx - 2.0 * s,
        cy - 2.0 * s,
        8.0 * s,
        8.0 * s,
        1.5 * s,
        color,
        line,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_titlebar(
    fonts: &mut Fonts,
    width: i32,
    height: i32,
    title: &str,
    active: bool,
    maximized: bool,
    dark: bool,
    hover: Option<TitlebarButton>,
) -> Option<Pixmap> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut pixmap = Pixmap::new(width as u32, height as u32)?;
    let theme = ChromeTheme::for_mode(dark);
    let w = width as f32;
    let h = height as f32;
    let metrics = titlebar_metrics(height);
    let control_scale = metrics.height / SSD_TITLEBAR_BASE_HEIGHT;
    let radius = if maximized { 0.0 } else { WINDOW_RADIUS };

    // Rounded top corners, square bottom seam. The client-mask shader rounds
    // the bottom corners of the content below this strip.
    paint::fill_rounded_rect(
        &mut pixmap,
        0.0,
        0.0,
        w,
        h,
        radius,
        theme.window_bg,
    );
    if radius > 0.0 {
        paint::fill_rounded_rect(
            &mut pixmap,
            0.0,
            radius,
            w,
            (h - radius).max(0.0),
            0.0,
            theme.window_bg,
        );
    }
    paint::fill_rounded_rect(
        &mut pixmap,
        0.0,
        (h - 1.0).max(0.0),
        w,
        1.0,
        0.0,
        theme.divider,
    );

    // Title text, clipped to the free area left of the controls.
    let controls_left =
        w - metrics.right_inset - metrics.control_width * 3.0 - metrics.gap * 2.0;
    let max_title_w = (controls_left - 16.0 - 12.0).max(16.0);
    let fitted = fonts.fit(FontWeight::Medium, title, metrics.title_px, max_title_w);
    let title_color = if active {
        theme.text
    } else {
        theme.text_secondary
    };
    fonts.draw_centered(
        &mut pixmap,
        FontWeight::Medium,
        &fitted,
        16.0,
        h * 0.5,
        metrics.title_px,
        title_color,
        TextAlign::Left,
    );

    // Window controls: minimize, maximize/restore, close.
    let base = w - metrics.right_inset - metrics.control_width * 3.0 - metrics.gap * 2.0;
    for (index, button) in [
        TitlebarButton::Minimize,
        TitlebarButton::Maximize,
        TitlebarButton::Close,
    ]
    .into_iter()
    .enumerate()
    {
        let left = base + index as f32 * (metrics.control_width + metrics.gap);
        let hovered = hover == Some(button);
        let (background, foreground) = match (hovered, button, active) {
            (true, TitlebarButton::Close, _) => (Some(theme.close_hover), theme.close_icon_hover),
            (true, _, true) => (Some(theme.hover), theme.icon),
            (true, _, false) => (Some(theme.hover), theme.icon_muted),
            (false, _, true) => (None, theme.icon),
            (false, _, false) => (None, theme.icon_muted),
        };
        if let Some(background) = background {
            paint::fill_rounded_rect(
                &mut pixmap,
                left + 4.0 * control_scale,
                metrics.control_top + 3.0 * control_scale,
                (metrics.control_width - 8.0 * control_scale).max(1.0),
                (metrics.control_height - 6.0 * control_scale).max(1.0),
                7.0 * control_scale,
                background,
            );
        }
        let cx = left + metrics.control_width * 0.5;
        let cy = metrics.height * 0.5;
        if button == TitlebarButton::Maximize && maximized {
            draw_restore_glyph(&mut pixmap, cx, cy, metrics.icon, foreground);
        } else {
            draw_glyph(&mut pixmap, button.glyph(), cx, cy, metrics.icon, foreground, fonts);
        }
    }

    Some(pixmap)
}

impl JiuXiaoState {
    /// Current titlebar height for external windows. Dynamic: derived from the
    /// appearance text scale and the shared chrome token, never a fixed 42px.
    pub fn ssd_titlebar_height(&self) -> i32 {
        ssd_titlebar_height(self.shell.snapshot.text_scale)
    }

    pub fn has_system_decoration(&self, window: &Window) -> bool {
        if self.fullscreen.as_ref() == Some(window) {
            return false;
        }
        let Some(toplevel) = window.toplevel() else {
            return false;
        };
        let surface = toplevel.wl_surface();
        if self.csd_surfaces.contains(surface) {
            // The client explicitly asked to draw its own decoration.
            return false;
        }
        if self.ssd_surfaces.contains(surface) {
            return true;
        }
        // No decoration protocol preference: JiuXiao's own applications draw
        // their chrome client-side; every external window gets SSD.
        !toplevel_app_id(&toplevel).starts_with("org.jiuxiao.")
    }

    /// Height the compositor adds above the client surface, or zero for
    /// client-decorated / fullscreen windows.
    pub fn system_decoration_height(&self, window: &Window) -> i32 {
        if self.has_system_decoration(window) {
            self.ssd_titlebar_height()
        } else {
            0
        }
    }

    /// Client surface rectangle in compositor coordinates (the same geometry
    /// Smithay places the surface at, excluding any server decoration).
    pub fn content_rect(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let location = self.space.element_location(window)?;
        let geometry = window.geometry();
        Some(Rectangle::new(
            location - geometry.loc,
            geometry.size,
        ))
    }

    /// Full visual rectangle: the titlebar strip above the client surface plus
    /// the client content itself.
    pub fn decorated_rect(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.content_rect(window)?;
        let height = self.system_decoration_height(window);
        rect.loc.y -= height;
        rect.size.h += height;
        Some(rect)
    }

    /// Titlebar rectangle of a server-decorated window, if it has one.
    pub fn titlebar_rect(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let height = self.system_decoration_height(window);
        if height <= 0 {
            return None;
        }
        let content = self.content_rect(window)?;
        Some(Rectangle::new(
            Point::from((content.loc.x, content.loc.y - height)),
            smithay::utils::Size::from((content.size.w, height)),
        ))
    }

    /// Topmost window whose decorated rectangle contains `pos`.
    pub fn window_at_decorated(&self, pos: Point<f64, Logical>) -> Option<(Window, Rectangle<i32, Logical>)> {
        for window in self.space.elements().rev() {
            if let Some(rect) = self.decorated_rect(window) {
                if rect.contains(pos.to_i32_round()) {
                    return Some((window.clone(), rect));
                }
            }
        }
        None
    }

    /// Topmost server-decorated window titlebar under `pos`, plus the control
    /// button under the pointer (or `None` for the empty drag area).
    pub fn titlebar_hit(&self, pos: Point<f64, Logical>) -> Option<(Window, Option<TitlebarButton>)> {
        for window in self.space.elements().rev() {
            let Some(decorated) = self.decorated_rect(window) else {
                continue;
            };
            if !decorated.contains(pos.to_i32_round()) {
                continue;
            }
            // This is the topmost window under the pointer. Only its own
            // titlebar can be hovered/clicked; an occluded lower titlebar
            // must never steal the hit.
            let titlebar = self.titlebar_rect(window)?;
            if !titlebar.contains(pos.to_i32_round()) {
                return None;
            }
            let local_x = pos.x - titlebar.loc.x as f64;
            let local_y = pos.y - titlebar.loc.y as f64;
            let button = titlebar_button_at(
                titlebar.size.w as f32,
                titlebar.size.h,
                local_x as f32,
                local_y as f32,
            );
            return Some((window.clone(), button));
        }
        None
    }

    /// Update the titlebar button hover state from the pointer position.
    pub fn update_titlebar_hover(&mut self, pos: Point<f64, Logical>) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let hover = if pointer.is_grabbed()
            || self.fullscreen.is_some()
            || self.shell.covers(pos.x, pos.y)
        {
            None
        } else {
            self.titlebar_hit(pos).and_then(|(window, button)| {
                button.and_then(|button| {
                    window
                        .toplevel()
                        .map(|toplevel| (toplevel.wl_surface().clone(), button))
                })
            })
        };
        if self.titlebar_hover != hover {
            self.titlebar_hover = hover;
        }
    }

    /// Re-render every stale titlebar buffer. Runs once per frame before the
    /// scene is built; unchanged decorations keep their cached buffer.
    pub fn sync_system_decorations(&mut self) {
        let dark = self.shell.snapshot.dark;
        let focused = self.focused.clone();
        let windows: Vec<Window> = self.space.elements().cloned().collect();
        let mut seen: HashSet<WlSurface> = HashSet::new();

        for window in windows {
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let surface = toplevel.wl_surface().clone();
            if !self.has_system_decoration(&window)
                || self.fullscreen.as_ref() == Some(&window)
            {
                continue;
            }
            let geometry = window.geometry();
            let width = geometry.size.w.max(1);
            let height = self.ssd_titlebar_height();
            let (title, app_id) = toplevel_title(&toplevel);
            let title = if title.trim().is_empty() {
                if app_id.trim().is_empty() {
                    "Application".to_string()
                } else {
                    app_id
                }
            } else {
                title
            };
            let active = focused.as_ref() == Some(&window);
            let maximized = toplevel
                .current_state()
                .states
                .contains(xdg_toplevel::State::Maximized);
            let hover = self
                .titlebar_hover
                .as_ref()
                .and_then(|(hover_surface, button)| (hover_surface == &surface).then_some(*button));

            let stale = self.decorations.get(&surface).map_or(true, |cached| {
                cached.width != width
                    || cached.height != height
                    || cached.title != title
                    || cached.active != active
                    || cached.maximized != maximized
                    || cached.dark != dark
                    || cached.hover != hover
            });
            let full_height = geometry.size.h.max(1) + height;
            if stale {
                if let Some(pixmap) = render_titlebar(
                    &mut self.decoration_fonts,
                    width,
                    height,
                    &title,
                    active,
                    maximized,
                    dark,
                    hover,
                ) {
                    self.decorations.insert(
                        surface.clone(),
                        SystemDecoration {
                            width,
                            height,
                            title,
                            active,
                            maximized,
                            dark,
                            hover,
                            pixmap,
                            border: None,
                        },
                    );
                }
            }
            if let Some(cached) = self.decorations.get_mut(&surface) {
                // The titlebar only follows the width, the outline also the height.
                let fresh = cached.border.as_ref().is_some_and(|border| {
                    border.full_height == full_height
                        && border.top.width() as i32 == width
                });
                if maximized {
                    cached.border = None;
                } else if stale || !fresh {
                    cached.border = render_border(width, full_height, dark);
                }
                seen.insert(surface);
            }
        }

        self.decorations.retain(|surface, _| seen.contains(surface));
        if let Some((surface, _)) = &self.titlebar_hover {
            if !seen.contains(surface) {
                self.titlebar_hover = None;
            }
        }

        // Forget decoration registrations of windows that no longer exist.
        // Minimized windows keep their registration so they stay SSD when
        // restored.
        let mut alive: HashSet<WlSurface> = HashSet::new();
        for window in self.space.elements() {
            if let Some(toplevel) = window.toplevel() {
                alive.insert(toplevel.wl_surface().clone());
            }
        }
        for minimized in &self.minimized {
            if let Some(toplevel) = minimized.window.toplevel() {
                alive.insert(toplevel.wl_surface().clone());
            }
        }
        self.ssd_surfaces.retain(|surface| alive.contains(surface));
        self.csd_surfaces.retain(|surface| alive.contains(surface));
    }

    /// Begin a window move from the SSD titlebar. A maximized window is
    /// restored first so the drag starts from its previous geometry.
    pub fn begin_titlebar_move(
        &mut self,
        window: &Window,
        pos: Point<f64, Logical>,
        serial: smithay::utils::Serial,
    ) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let current = toplevel.current_state();
        if current
            .states
            .contains(xdg_toplevel::State::Maximized)
        {
            self.unmaximize_window(window);
        } else if current
            .states
            .contains(xdg_toplevel::State::Fullscreen)
        {
            self.unfullscreen_window(window);
        }
        let initial_window_location = self
            .space
            .element_location(window)
            .unwrap_or_else(|| pos.to_i32_round());
        let grab = MoveSurfaceGrab {
            start_data: smithay::input::pointer::GrabStartData {
                focus: None,
                button: 0x110,
                location: pos,
            },
            window: window.clone(),
            initial_window_location,
        };
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.set_grab(
                self,
                grab,
                serial,
                smithay::input::pointer::Focus::Clear,
            );
        }
    }
}

/// Utility used by the launcher to keep the decoration cache map typed with
/// the same key as the compositor state.
pub type DecorationCache = HashMap<WlSurface, SystemDecoration>;

#[allow(dead_code)]
fn _assert_cache_key(_: &DecorationCache) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_height_scales_with_text_scale() {
        assert_eq!(ssd_titlebar_height(1.0), 38);
        assert_eq!(ssd_titlebar_height(1.25), 48);
        assert_eq!(ssd_titlebar_height(0.75), 29);
        assert_eq!(ssd_titlebar_height(2.0), 76);
        assert_eq!(ssd_titlebar_height(0.1), 29);
    }

    #[test]
    fn control_hit_boxes_scale_with_titlebar_height() {
        // At the 38 px base: 36 px controls, 8 px right inset.
        assert_eq!(
            titlebar_button_at(700.0, 38, 700.0 - 8.0 - 18.0, 19.0),
            Some(TitlebarButton::Close)
        );
        assert_eq!(
            titlebar_button_at(700.0, 38, 700.0 - 8.0 - 36.0 - 18.0, 19.0),
            Some(TitlebarButton::Maximize)
        );
        assert_eq!(
            titlebar_button_at(700.0, 38, 700.0 - 8.0 - 72.0 - 18.0, 19.0),
            Some(TitlebarButton::Minimize)
        );
        assert_eq!(titlebar_button_at(700.0, 38, 500.0, 19.0), None);
        assert_eq!(titlebar_button_at(700.0, 38, 674.0, 38.0), None);

        // Doubling the height doubles every control measurement.
        assert_eq!(
            titlebar_button_at(700.0, 76, 700.0 - 16.0 - 36.0, 38.0),
            Some(TitlebarButton::Close)
        );
        assert_eq!(
            titlebar_button_at(700.0, 76, 700.0 - 16.0 - 72.0 - 36.0, 38.0),
            Some(TitlebarButton::Maximize)
        );
        // At twice the height the three controls are 72 px wide, so the
        // minimize button now reaches x = 500; an empty area is farther left.
        assert_eq!(
            titlebar_button_at(700.0, 76, 700.0 - 16.0 - 144.0 - 36.0, 38.0),
            Some(TitlebarButton::Minimize)
        );
        assert_eq!(titlebar_button_at(700.0, 76, 400.0, 38.0), None);
    }

    #[test]
    fn border_outlines_the_window_edges_only() {
        let border = render_border(200, 100, false).expect("border");
        assert!(border.top.pixel(100, 0).is_some_and(|p| p.alpha() > 0));
        assert!(border.top.pixel(100, 3).is_some_and(|p| p.alpha() == 0));
        let last = border.bottom.height() - 1;
        assert!(border.bottom.pixel(100, last).is_some_and(|p| p.alpha() > 0));
        assert!(border.side.pixel(0, 10).is_some_and(|p| p.alpha() > 0));
    }
}
