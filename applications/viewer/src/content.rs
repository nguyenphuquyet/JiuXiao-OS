use jiuxiao_ui::{
    controls::{menu::{self as ui_menu, Row}, paint},
    symbols::Symbol,
    typography::{FontWeight, Fonts, TextAlign},
    window::{ChromeTheme, RectF},
};
use jiuxiao_core::{i18n::tr, open_with::{self, App}};
use std::{fs, path::{Path, PathBuf}, process::{Child, Command, Stdio}};
use jiuxiao_gfx::{Color, IntSize, Pixmap, PixmapPaint, Transform, FilterQuality};

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const AUDIO: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];
const HEADER: f32 = 48.0;

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub struct Content {
    path: PathBuf,
    fonts: Fonts,
    image: Option<Pixmap>,
    scale: f32,
    player: Option<Child>,
    paused: bool,
    apps: Option<Vec<App>>,
    hover: Option<usize>,
    scroll: usize,
    always: bool,
}

impl Content {
    pub fn new(path: PathBuf, chooser: bool) -> Self {
        let apps = chooser.then(|| open_with::apps_for(&path));
        Self { path, fonts: Fonts::new(), image: None, scale: 1.0, player: None, paused: false, apps, hover: None, scroll: 0, always: false }
    }

    /// The chooser's menu panel inside a window of this size.
    fn panel(w: f32, h: f32) -> RectF {
        RectF::new(8.0, HEADER, w - 16.0, (h - HEADER - 8.0).max(0.0))
    }

    /// Visible entries; the last one is the "always use" switch.
    fn rows(&self, height: f32) -> Vec<Row<'_>> {
        let apps = self.apps.as_deref().unwrap_or(&[]);
        let fit = (((height - HEADER - 20.0) / ui_menu::ITEM_HEIGHT) as usize).saturating_sub(1);
        let row = |label, icon, checked| Row { label, icon, shortcut: None, enabled: true, checked };
        apps.iter()
            .skip(self.scroll)
            .take(fit)
            .map(|app| row(app.name.as_str(), Symbol::Grid, false))
            .chain([row(tr("始终使用此应用打开"), Symbol::Pin, self.always)])
            .collect()
    }

    fn row_at(&self, (x, y): (f32, f32), (w, h): (f32, f32)) -> Option<usize> {
        (0..self.rows(h).len()).find(|&i| {
            let r = ui_menu::row_rect(Self::panel(w, h), i);
            x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
        })
    }

    /// Returns true when the highlight moved.
    pub fn motion(&mut self, pointer: (f32, f32), size: (i32, i32)) -> bool {
        if self.apps.is_none() {
            return false;
        }
        let hover = self.row_at(pointer, (size.0 as f32, size.1 as f32));
        std::mem::replace(&mut self.hover, hover) != hover
    }

    /// Nothing can open the file: the window is only a notice.
    pub fn unsupported(&self) -> bool {
        self.apps.as_ref().is_none_or(Vec::is_empty)
    }

    pub fn title(&self) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        if self.apps.is_some() { format!("Mở bằng… – {name}") } else { name.into_owned() }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.player.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.paused = false;
    }

    fn load(&mut self) {
        self.stop();
        self.scale = 1.0;
        self.image = image::open(&self.path).ok().and_then(|image| {
            let image = if image.width().max(image.height()) > 4096 { image.thumbnail(4096, 4096) } else { image };
            let mut rgba = image.to_rgba8();
            // tiny-skia expects premultiplied alpha.
            for p in rgba.pixels_mut() {
                for i in 0..3 {
                    p.0[i] = (u16::from(p.0[i]) * u16::from(p.0[3]) / 255) as u8;
                }
            }
            let size = IntSize::from_wh(rgba.width(), rgba.height())?;
            Pixmap::from_vec(rgba.into_raw(), size)
        });
        if AUDIO.contains(&ext(&self.path).as_str()) {
            // The first installed player wins.
            self.player = [("ffplay", &["-nodisp", "-autoexit"][..]), ("mpv", &["--no-video"][..]), ("pw-play", &[][..])]
                .iter()
                .find_map(|(program, args)| Command::new(program).args(*args).arg(&self.path).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok());
        }
    }

    /// Previous or next file of the same kind in the folder.
    pub fn step(&mut self, delta: isize) {
        if self.apps.is_some() {
            return;
        }
        let kinds = if AUDIO.contains(&ext(&self.path).as_str()) { AUDIO } else { IMAGES };
        let Some(dir) = self.path.parent() else { return };
        let mut files: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| kinds.contains(&ext(p).as_str())).collect();
        files.sort();
        if let Some(i) = files.iter().position(|p| *p == self.path) {
            self.path = files.swap_remove((i as isize + delta).rem_euclid(files.len() as isize) as usize);
            self.load();
        }
    }

    pub fn zoom(&mut self, factor: f32) {
        match &self.apps {
            Some(apps) => self.scroll = if factor < 1.0 { (self.scroll + 1).min(apps.len().saturating_sub(1)) } else { self.scroll.saturating_sub(1) },
            None => self.scale = (self.scale * factor).clamp(0.1, 8.0),
        }
    }

    pub fn toggle_pause(&mut self) {
        if let Some(child) = &self.player {
            self.paused = !self.paused;
            // SAFETY: signalling our own child process.
            unsafe { libc::kill(child.id() as i32, if self.paused { libc::SIGSTOP } else { libc::SIGCONT }) };
        }
    }

    /// Returns false when the window should close.
    pub fn click(&mut self, (x, y): (f32, f32), size: (i32, i32)) -> bool {
        if self.unsupported() {
            let (w, h) = (size.0 as f32, size.1 as f32);
            return !(x > w - 120.0 && y > h - 60.0);
        }
        let Some(apps) = &self.apps else {
            if y > size.1 as f32 - 56.0 {
                match x / size.0 as f32 {
                    v if v < 0.33 => self.step(-1),
                    v if v > 0.66 => self.step(1),
                    _ => self.toggle_pause(),
                }
            }
            return true;
        };
        let size = (size.0 as f32, size.1 as f32);
        let count = self.rows(size.1).len();
        match self.row_at((x, y), size) {
            Some(i) if i + 1 == count => self.always = !self.always,
            Some(i) => {
                if let Some(app) = apps.get(self.scroll + i) {
                    if self.always {
                        open_with::set_default(app, &self.path);
                    }
                    return open_with::command(app, &self.path).spawn().is_err();
                }
            }
            None => {}
        }
        true
    }

    /// RGBA pixels of the whole window.
    pub fn draw(&self, w: u32, h: u32) -> Vec<u8> {
        let mut pix = Pixmap::new(w.max(1), h.max(1)).expect("window size");
        pix.fill(Color::from_rgba8(28, 30, 36, 255));
        let (wf, hf) = (w as f32, h as f32);
        let white = Color::from_rgba8(240, 242, 246, 255);
        let text = |pix: &mut Pixmap, s: &str, x: f32, y: f32, align| {
            let s = self.fonts.fit(FontWeight::Regular, s, 14.0, wf - 32.0);
            self.fonts.draw_centered(pix, FontWeight::Regular, &s, x, y, 14.0, white, align);
        };
        if self.unsupported() {
            text(&mut pix, "Không thể mở tệp", 20.0, 32.0, TextAlign::Left);
            text(&mut pix, &self.path.file_name().unwrap_or_default().to_string_lossy(), 20.0, 72.0, TextAlign::Left);
            text(&mut pix, "Không có ứng dụng nào hỗ trợ mở tệp này.", 20.0, 100.0, TextAlign::Left);
            paint::fill_rounded_rect(&mut pix, wf - 116.0, hf - 52.0, 100.0, 36.0, 18.0, Color::from_rgba8(10, 89, 247, 255));
            text(&mut pix, "Đã hiểu", wf - 66.0, hf - 34.0, TextAlign::Center);
            return pix.take();
        }
        if self.apps.is_some() {
            // The system dialog look: the same menu as every right click.
            let theme = ChromeTheme::for_mode(jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0.dark_mode(false));
            pix.fill(theme.header);
            let title = self.fonts.fit(FontWeight::SemiBold, tr("打开方式"), 14.0, wf - 32.0);
            self.fonts.draw_centered(&mut pix, FontWeight::SemiBold, &title, 20.0, HEADER * 0.5, 14.0, theme.text, TextAlign::Left);
            ui_menu::draw(&mut pix, Self::panel(wf, hf), &self.rows(hf), self.hover, &theme, &self.fonts);
            return pix.take();
        }
        if let Some(image) = &self.image {
            let fit = (wf / image.width() as f32).min((hf - 56.0) / image.height() as f32).min(1.0) * self.scale;
            let dx = (wf - image.width() as f32 * fit) * 0.5;
            let dy = (hf - 56.0 - image.height() as f32 * fit) * 0.5;
            let quality = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
            pix.draw_pixmap(0, 0, image.as_ref(), &quality, Transform::from_row(fit, 0.0, 0.0, fit, dx, dy), None);
        } else {
            let status = if self.player.is_some() {
                if self.paused { "Đã tạm dừng" } else { "Đang phát" }
            } else if AUDIO.contains(&ext(&self.path).as_str()) {
                "Cần cài ffmpeg, mpv hoặc pipewire để phát nhạc"
            } else {
                "Không đọc được tệp này"
            };
            text(&mut pix, &self.title(), wf * 0.5, hf * 0.5 - 16.0, TextAlign::Center);
            text(&mut pix, status, wf * 0.5, hf * 0.5 + 12.0, TextAlign::Center);
        }
        paint::fill_rounded_rect(&mut pix, 0.0, hf - 56.0, wf, 56.0, 0.0, Color::from_rgba8(20, 22, 27, 255));
        text(&mut pix, "‹ Trước", wf / 6.0, hf - 28.0, TextAlign::Center);
        if self.player.is_some() {
            text(&mut pix, if self.paused { "Phát" } else { "Tạm dừng" }, wf / 2.0, hf - 28.0, TextAlign::Center);
        }
        text(&mut pix, "Sau ›", wf * 5.0 / 6.0, hf - 28.0, TextAlign::Center);
        pix.take()
    }
}

impl Drop for Content {
    fn drop(&mut self) {
        self.stop();
    }
}
