//! Placeholder windows shown from the moment an app is launched until its
//! first frame arrives: a window frame with the app icon in the middle, like a
//! phone's launch screen.

use std::time::{Duration, Instant};

use jiuxiao_gfx::{Color, Pixmap, PixmapPaint, Transform};
use jiuxiao_ui::{
    controls::{icons::IconCache, paint},
    typography::{FontWeight, Fonts, TextAlign},
    window::{draw_glyph, tokens::WINDOW_RADIUS, ChromeGlyph, ChromeTheme},
};
use smithay::{
    desktop::Window,
    reexports::wayland_server::Resource,
    utils::{Logical, Point, Rectangle, Size},
};
use tracing::info;

use crate::state::{cascade_position, JiuXiaoState};

/// Give up on an app that never shows a window.
const TIMEOUT: Duration = Duration::from_secs(15);
/// Launchers and single-instance apps exit successfully after handing over to
/// another process, whose window may still be on its way.
const EXIT_GRACE: Duration = Duration::from_secs(6);
const DEFAULT_SIZE: (i32, i32) = (960, 640);
const ICON_SIZE: u32 = 96;
/// Width of the close button's hit area at the right end of the titlebar.
const CLOSE_WIDTH: i32 = 46;

pub struct Splash {
    /// Desktop file ID, matched against the new window.
    pub id: String,
    pub pid: u32,
    /// Outer rectangle, titlebar included.
    pub rect: Rectangle<i32, Logical>,
    titlebar: i32,
    started: Instant,
    exited: Option<Instant>,
    pub pixmap: Pixmap,
}

impl Splash {
    fn expired(&self, now: Instant) -> bool {
        now.duration_since(self.started) >= TIMEOUT
            || self
                .exited
                .is_some_and(|at| now.duration_since(at) >= EXIT_GRACE)
    }
}

#[allow(clippy::too_many_arguments)]
fn render(
    fonts: &mut Fonts,
    icons: &mut IconCache,
    size: Size<i32, Logical>,
    titlebar: i32,
    name: &str,
    icon: Option<&str>,
    dark: bool,
    outlined: bool,
) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(size.w.max(1) as u32, size.h.max(1) as u32)?;
    let theme = ChromeTheme::for_mode(dark);
    let (w, h, bar) = (size.w as f32, size.h as f32, titlebar as f32);
    paint::fill_rounded_rect(&mut pixmap, 0.0, 0.0, w, h, WINDOW_RADIUS, theme.window_bg);

    let title_px = bar * 14.0 / 38.0;
    let title = fonts.fit(FontWeight::Medium, name, title_px, (w - 80.0).max(16.0));
    fonts.draw_centered(
        &mut pixmap,
        FontWeight::Medium,
        &title,
        16.0,
        bar * 0.5,
        title_px,
        theme.text,
        TextAlign::Left,
    );
    let close_x = w - CLOSE_WIDTH as f32 * 0.5;
    draw_glyph(&mut pixmap, ChromeGlyph::Close, close_x, bar * 0.5, title_px, theme.icon, fonts);

    let image = icons.get(icon, name, ICON_SIZE, fonts);
    pixmap.draw_pixmap(
        (size.w - ICON_SIZE as i32) / 2,
        titlebar + (size.h - titlebar - ICON_SIZE as i32) / 2,
        image.as_ref().as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );

    // Same rule as real windows: only server-decorated ones get the outline.
    if outlined {
        let shade = if dark { 88 } else { 200 };
        paint::stroke_rounded_rect(
            &mut pixmap,
            0.5,
            0.5,
            w - 1.0,
            h - 1.0,
            WINDOW_RADIUS - 0.5,
            Color::from_rgba8(shade, shade, shade, 255),
            1.0,
        );
    }
    Some(pixmap)
}

impl JiuXiaoState {
    /// Draw the window frame for a freshly started app.
    pub fn show_splash(&mut self, id: &str, pid: u32) {
        if self.fullscreen.is_some() {
            return;
        }
        let Some(area) = self.usable_geometry() else {
            return;
        };
        let Some((name, icon)) = self
            .shell
            .snapshot
            .apps
            .iter()
            .find(|app| app.id == id)
            .map(|app| (app.name.clone(), app.icon.clone()))
        else {
            return;
        };
        let titlebar = self.ssd_titlebar_height();
        // The size this app opened with last time, so the frame does not jump.
        let content = self
            .app_sizes
            .get(id)
            .copied()
            .unwrap_or_else(|| Size::from(DEFAULT_SIZE));
        let size: Size<i32, Logical> = Size::from((
            content.w.min(area.size.w).max(320),
            (content.h + titlebar).min(area.size.h).max(240),
        ));
        let (x, y) = cascade_position(
            (area.loc.x, area.loc.y),
            ((area.size.w - size.w).max(0), (area.size.h - size.h).max(0)),
            &self.occupied_corners(None),
        );
        let Some(pixmap) = render(
            &mut self.decoration_fonts,
            &mut self.splash_icons,
            size,
            titlebar,
            &name,
            icon.as_deref(),
            self.shell.snapshot.dark,
            !id.starts_with("org.jiuxiao."),
        ) else {
            return;
        };
        self.splashes.push(Splash {
            id: id.to_string(),
            pid,
            rect: Rectangle::new(Point::from((x, y)), size),
            titlebar,
            started: Instant::now(),
            exited: None,
            pixmap,
        });
    }

    /// Top-left corners of placed windows and pending frames, for cascading.
    pub fn occupied_corners(&self, skip: Option<&Window>) -> Vec<(i32, i32)> {
        self.space
            .elements()
            .filter(|window| Some(*window) != skip && !self.pending_center.contains(window))
            .filter_map(|window| self.decorated_rect(window))
            .map(|rect| (rect.loc.x, rect.loc.y))
            .chain(self.splashes.iter().map(|s| (s.rect.loc.x, s.rect.loc.y)))
            .collect()
    }

    /// Remove and return the frame that `window` was launched for.
    pub fn take_splash(&mut self, window: &Window) -> Option<Splash> {
        let toplevel = window.toplevel()?;
        // A dialog must not consume the main window's frame.
        if toplevel.parent().is_some() {
            return None;
        }
        let id = self.taskbar_id_for_window(window);
        let pid = toplevel
            .wl_surface()
            .client()
            .and_then(|client| client.get_credentials(&self.display_handle).ok())
            .map(|credentials| credentials.pid as u32);
        let index = self
            .splashes
            .iter()
            .position(|s| Some(s.pid) == pid)
            .or_else(|| {
                self.splashes
                    .iter()
                    .position(|s| Some(s.id.as_str()) == id.as_deref())
            })?;
        Some(self.splashes.remove(index))
    }

    /// A press on a frame: its close button cancels the launch, anywhere else
    /// is swallowed so it does not reach the windows behind.
    pub fn splash_press(&mut self, pos: Point<f64, Logical>, close: bool) -> bool {
        let point = pos.to_i32_round();
        let Some(index) = self.splashes.iter().rposition(|s| s.rect.contains(point)) else {
            return false;
        };
        let splash = &self.splashes[index];
        if close
            && point.y < splash.rect.loc.y + splash.titlebar
            && point.x >= splash.rect.loc.x + splash.rect.size.w - CLOSE_WIDTH
        {
            let splash = self.splashes.remove(index);
            if let Some(child) = self.children.iter_mut().find(|c| c.id() == splash.pid) {
                if let Err(error) = child.kill() {
                    info!(%error, "could not stop the cancelled application");
                }
            }
        }
        true
    }

    /// A launched process ended: drop its frame now if it failed, or shortly
    /// if it handed over to another process.
    pub fn splash_child_exited(&mut self, pid: u32, success: bool) {
        if !success {
            self.splashes.retain(|s| s.pid != pid);
        } else if let Some(splash) = self.splashes.iter_mut().find(|s| s.pid == pid) {
            splash.exited = Some(Instant::now());
        }
    }

    /// Returns true when a frame disappeared and the screen needs repainting.
    pub fn tick_splashes(&mut self) -> bool {
        if self.splashes.is_empty() {
            return false;
        }
        let before = self.splashes.len();
        self.reap_children();
        let now = Instant::now();
        self.splashes.retain(|s| !s.expired(now));
        self.splashes.len() != before
    }

    /// Frames for the programs started from desktop icons.
    pub fn show_desktop_splashes(&mut self) {
        for (id, pid) in self.desktop.take_launched() {
            self.show_splash(&id, pid);
        }
    }
}
