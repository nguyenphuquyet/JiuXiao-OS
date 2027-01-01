use jiuxiao_ui::{
    controls::{icons::IconCache, paint},
    themes::{palette, parse_hex},
    tokens::{RADIUS_SMALL, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6},
    typography::{FontWeight, Fonts, TextAlign},
    window::{
        tokens::{TYPE_BODY, TYPE_FIELD, TYPE_TITLE},
        ChromeTheme, RectF,
    },
};
use jiuxiao_core::open_with::{self, App};
use std::{fs, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::Arc};
use jiuxiao_gfx::{Color, IntSize, Pixmap, PixmapPaint, Transform, FilterQuality};

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const AUDIO: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];
// Layout of the chooser dialog.
const TITLE: f32 = 72.0;
const FOOTER: f32 = 68.0;
const SECTION: f32 = 36.0;
const ROW: f32 = 56.0;
const ICON: u32 = 32;
const BUTTON: f32 = 36.0;
/// The dialog grows with its list up to this height, then scrolls.
const MAX_HEIGHT: f32 = 560.0;

/// One line of the chooser list.
#[derive(Clone, Copy)]
enum Line {
    Section(&'static str),
    App(usize),
}

impl Line {
    fn height(self) -> f32 {
        match self {
            Line::Section(_) => SECTION,
            Line::App(_) => ROW,
        }
    }
}

/// The "Always" and "Just once" buttons.
fn buttons(w: f32, h: f32) -> [RectF; 2] {
    let width = (w - SPACE_4 * 2.0 - SPACE_2) * 0.5;
    let y = h - SPACE_4 - BUTTON;
    [RectF::new(SPACE_4, y, width, BUTTON), RectF::new(SPACE_4 + width + SPACE_2, y, width, BUTTON)]
}

fn inside(r: RectF, (x, y): (f32, f32)) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

fn icon_name(app: &App) -> Option<String> {
    if app.target.extension().is_none() {
        // Bundled programs: jiuxiao-gallery -> org.jiuxiao.gallery.
        return Some(app.target.to_string_lossy().replacen("jiuxiao-", "org.jiuxiao.", 1));
    }
    let text = fs::read_to_string(&app.target).ok()?;
    text.lines().find_map(|l| l.strip_prefix("Icon=")).map(String::from)
}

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
    icons: Vec<Arc<Pixmap>>,
    lines: Vec<Line>,
    selected: usize,
    hover: Option<usize>,
    /// First visible line of the list.
    scroll: usize,
}

impl Content {
    pub fn new(path: PathBuf, chooser: bool) -> Self {
        let fonts = Fonts::new();
        let (mut apps, mut icons, mut lines) = (None, Vec::new(), Vec::new());
        if chooser {
            // Default first, then apps declaring the type, then everything else.
            let mut suggested = open_with::apps_for(&path);
            let mut others = open_with::all_apps();
            others.retain(|a| !suggested.iter().any(|s| s.name == a.name));
            let id = open_with::default_id(&path);
            let is_default = |a: &App| id.as_deref().is_some_and(|id| a.target.file_name().is_some_and(|n| n == id));
            let default = suggested
                .iter()
                .position(is_default)
                .map(|i| suggested.remove(i))
                .or_else(|| others.iter().position(is_default).map(|i| others.remove(i)));
            let mut list: Vec<App> = Vec::new();
            for (title, group) in [
                ("Ứng dụng mặc định", default.into_iter().collect()),
                ("Ứng dụng được đề xuất", suggested),
                ("Tùy chọn khác", others),
            ] {
                let group: Vec<App> = group;
                if group.is_empty() {
                    continue;
                }
                lines.push(Line::Section(title));
                for app in group {
                    lines.push(Line::App(list.len()));
                    list.push(app);
                }
            }
            let mut cache = IconCache::new(jiuxiao_core::data_dirs());
            icons = list.iter().map(|a| cache.get(icon_name(a).as_deref(), &a.name, ICON, &fonts)).collect();
            apps = Some(list);
        }
        Self { path, fonts, image: None, scale: 1.0, player: None, paused: false, apps, icons, lines, selected: 0, hover: None, scroll: 0 }
    }

    /// The list lines that fit, with where each one is drawn.
    fn visible(&self, w: f32, h: f32) -> Vec<(Line, RectF)> {
        let mut y = TITLE;
        self.lines
            .iter()
            .skip(self.scroll)
            .map_while(|&line| {
                let height = line.height();
                let rect = RectF::new(SPACE_3, y, w - SPACE_3 * 2.0, height);
                y += height;
                (y <= h - FOOTER).then_some((line, rect))
            })
            .collect()
    }

    /// Height of the whole list, scrolled or not.
    fn list_height(&self) -> f32 {
        self.lines.iter().map(|line| line.height()).sum()
    }

    /// Chooser window height for the apps it has to show.
    pub fn dialog_height(&self) -> i32 {
        (TITLE + self.list_height() + SPACE_2 + FOOTER).min(MAX_HEIGHT) as i32
    }

    /// Scrolling stops once the last line is in view.
    fn max_scroll(&self, h: f32) -> usize {
        let room = h - TITLE - FOOTER;
        let mut used = 0.0;
        let fit = self.lines.iter().rev().take_while(|line| {
            used += line.height();
            used <= room
        });
        self.lines.len() - fit.count()
    }

    fn app_at(&self, pointer: (f32, f32), (w, h): (f32, f32)) -> Option<usize> {
        self.visible(w, h).into_iter().find_map(|(line, rect)| match line {
            Line::App(i) if inside(rect, pointer) => Some(i),
            _ => None,
        })
    }

    /// Returns true when the highlight moved.
    pub fn motion(&mut self, pointer: (f32, f32), size: (i32, i32)) -> bool {
        if self.apps.is_none() {
            return false;
        }
        let hover = self.app_at(pointer, (size.0 as f32, size.1 as f32));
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
            Some(_) => self.scroll = if factor < 1.0 { (self.scroll + 1).min(self.max_scroll(self.dialog_height() as f32)) } else { self.scroll.saturating_sub(1) },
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
        if let Some(i) = self.app_at((x, y), size) {
            self.selected = i;
            return true;
        }
        let [always, once] = buttons(size.0, size.1);
        let always = inside(always, (x, y));
        if always || inside(once, (x, y)) {
            if let Some(app) = apps.get(self.selected) {
                if always {
                    open_with::set_default(app, &self.path);
                }
                return open_with::command(app, &self.path).spawn().is_err();
            }
        }
        true
    }

    /// RGBA pixels of the whole window.
    pub fn draw(&self, w: u32, h: u32) -> Pixmap {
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
            return pix;
        }
        if let Some(apps) = &self.apps {
            self.draw_chooser(&mut pix, apps, wf, hf);
            return pix;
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
        pix
    }
}

impl Content {
    fn draw_chooser(&self, pix: &mut Pixmap, apps: &[App], w: f32, h: f32) {
        // Colours, accent, radii, spacing and type all come from jiuxiao-ui.
        let config = jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0;
        let dark = config.dark_mode(false);
        let theme = ChromeTheme::for_mode(dark);
        let colors = palette(dark, parse_hex(&config.appearance.accent, [31, 122, 240]));
        pix.fill(theme.header);
        let label = |pix: &mut Pixmap, weight, s: &str, x: f32, y: f32, size: f32, width: f32, color, align| {
            let s = self.fonts.fit(weight, s, size, width);
            self.fonts.draw_centered(pix, weight, &s, x, y, size, color, align);
        };
        let kind = match ext(&self.path) {
            e if e.is_empty() => String::new(),
            e => format!(" .{e}"),
        };
        let title = format!("Chọn một ứng dụng để mở tệp{kind} này");
        let text_width = w - SPACE_6 * 2.0;
        label(pix, FontWeight::SemiBold, &title, SPACE_6, TITLE * 0.5, TYPE_TITLE, text_width, theme.text, TextAlign::Left);

        for (line, r) in self.visible(w, h) {
            let mid = r.y + r.height * 0.5;
            match line {
                Line::Section(name) => label(pix, FontWeight::Medium, name, SPACE_6, mid, TYPE_BODY, text_width, theme.text_secondary, TextAlign::Left),
                Line::App(i) => {
                    let fill = if i == self.selected { Some(theme.selected) } else { (self.hover == Some(i)).then_some(theme.hover) };
                    if let Some(fill) = fill {
                        paint::fill_rounded_rect(pix, r.x, r.y + SPACE_1 * 0.5, r.width, r.height - SPACE_1, RADIUS_SMALL, fill);
                    }
                    if i == self.selected {
                        paint::fill_rounded_rect(pix, r.x, mid - SPACE_2, 3.0, SPACE_4, 1.5, colors.accent);
                    }
                    let icon_y = (mid - ICON as f32 * 0.5) as i32;
                    pix.draw_pixmap(SPACE_6 as i32, icon_y, self.icons[i].as_ref().as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                    let x = SPACE_6 + ICON as f32 + SPACE_4;
                    label(pix, FontWeight::Regular, &apps[i].name, x, mid, TYPE_FIELD, w - x - SPACE_6, theme.text, TextAlign::Left);
                }
            }
        }

        // Scrollbar, only when the list does not fit.
        let max_scroll = self.max_scroll(h);
        if max_scroll > 0 {
            let track = h - TITLE - FOOTER - SPACE_2;
            let total = self.list_height();
            let thumb = (track * track / total).max(SPACE_6);
            let y = TITLE + (track - thumb) * (self.scroll.min(max_scroll) as f32 / max_scroll as f32);
            paint::fill_rounded_rect(pix, w - SPACE_2, y, SPACE_1, thumb, SPACE_1 * 0.5, theme.scrollbar);
        }

        paint::fill_rounded_rect(pix, 0.0, h - FOOTER, w, 1.0, 0.0, theme.divider);
        // Capsule buttons; "Just once" is the primary action.
        let styles = [("Luôn", theme.field, theme.text), ("Chỉ một lần", colors.accent, colors.on_accent)];
        for (r, (text, fill, color)) in buttons(w, h).into_iter().zip(styles) {
            paint::fill_rounded_rect(pix, r.x, r.y, r.width, r.height, r.height * 0.5, fill);
            label(pix, FontWeight::Medium, text, r.x + r.width * 0.5, r.y + r.height * 0.5, TYPE_FIELD, r.width - SPACE_3, color, TextAlign::Center);
        }
    }
}

impl Drop for Content {
    fn drop(&mut self) {
        self.stop();
    }
}
