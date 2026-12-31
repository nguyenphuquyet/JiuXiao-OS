//! Gallery and Music, laid out like desktop system apps: sidebar, rounded content, player bar.
use jiuxiao_ui::{controls::paint::fill_rounded_rect as rect, typography::{FontWeight as W, Fonts, TextAlign as A}};
use jiuxiao_ui::window::ChromeTheme;
use jiuxiao_ui::symbols::{self, Symbol};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, process::{Child, Command, Stdio}, time::Instant};
use jiuxiao_gfx::{Color, FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const VIDEOS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi"];
const AUDIO: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus"];
const SIDE: f32 = 200.0;
const PAGE: f32 = 72.0;
const BAR: f32 = 88.0;
const CELL: f32 = 156.0;
const ROW: f32 = 60.0;

fn dark() -> bool {
    jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0.dark_mode(false)
}

fn is(p: &Path, kinds: &[&str]) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| kinds.contains(&e.to_ascii_lowercase().as_str()))
}
fn name(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() }

fn scan(dir: &Path, kinds: &[&str], depth: u8, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') { continue }
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => scan(&p, kinds, depth - 1, out),
            _ if is(&p, kinds) => out.push(p),
            _ => {}
        }
    }
}

fn load(p: &Path, max: u32) -> Option<Pixmap> {
    let img = if is(p, VIDEOS) {
        let out = Command::new("ffmpeg").args(["-v", "quiet", "-i"]).arg(p).args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"]).output().ok()?;
        image::load_from_memory(&out.stdout).ok()?
    } else { image::open(p).ok()? };
    let img = if img.width().max(img.height()) > max { img.thumbnail(max, max) } else { img };
    let mut png = std::io::Cursor::new(Vec::new());
    img.to_rgba8().write_to(&mut png, image::ImageFormat::Png).ok()?;
    Pixmap::decode_png(png.get_ref()).ok()
}

/// Draw `img` scaled into the box; `cover` crops to fill it.
fn blit(pix: &mut Pixmap, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, cover: bool, radius: f32) {
    let (sx, sy) = (w / img.width() as f32, h / img.height() as f32);
    let s = if cover { sx.max(sy) } else { sx.min(sy).min(1.0) };
    let t = Transform::from_row(s, 0.0, 0.0, s, x + (w - img.width() as f32 * s) / 2.0, y + (h - img.height() as f32 * s) / 2.0);
    let mut mask = Mask::new(pix.width(), pix.height());
    if let (Some(m), Some(r)) = (&mut mask, Rect::from_xywh(x, y, w, h)) {
        let mut shape = PathBuilder::new();
        let (l, t2, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
        shape.move_to(l + radius, t2);
        shape.line_to(rr - radius, t2); shape.quad_to(rr, t2, rr, t2 + radius);
        shape.line_to(rr, b - radius); shape.quad_to(rr, b, rr - radius, b);
        shape.line_to(l + radius, b); shape.quad_to(l, b, l, b - radius);
        shape.line_to(l, t2 + radius); shape.quad_to(l, t2, l + radius, t2);
        shape.close();
        if let Some(shape) = shape.finish() { m.fill_path(&shape, FillRule::Winding, true, Transform::identity()); }
    }
    let paint = PixmapPaint { quality: jiuxiao_gfx::FilterQuality::Bilinear, ..Default::default() };
    pix.draw_pixmap(0, 0, img.as_ref(), &paint, t, mask.as_ref());
}

pub fn app_for(p: &Path) -> Option<&'static str> {
    if is(p, AUDIO) { Some("jiuxiao-music") } else if is(p, IMAGES) || is(p, VIDEOS) { Some("jiuxiao-gallery") } else { None }
}

pub struct Media {
    pub music: bool,
    files: Vec<PathBuf>,
    tab: usize,
    scroll: usize,
    open: Option<usize>,
    full: Option<Pixmap>,
    thumbs: HashMap<PathBuf, Option<Pixmap>>,
    player: Option<Child>,
    paused: bool,
    since: Instant,
    played: f32,
    length: f32,
    fonts: Fonts,
    dark: bool,
}

impl Media {
    pub fn new(music: bool, arg: Option<PathBuf>) -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let mut files = Vec::new();
        let dirs: &[&str] = if music { &["Music"] } else { &["Pictures", "Videos"] };
        for d in dirs { match music { true => scan(&home.join(d), AUDIO, 4, &mut files), false => { scan(&home.join(d), IMAGES, 4, &mut files); scan(&home.join(d), VIDEOS, 4, &mut files) } } }
        if let Some(p) = &arg { if !files.contains(p) { files.push(p.clone()) } }
        files.sort();
        let mut m = Self { music, files, tab: 0, scroll: 0, open: None, full: None, thumbs: HashMap::new(), player: None, paused: false, since: Instant::now(), played: 0.0, length: 0.0, fonts: Fonts::new(), dark: dark() };
        if let Some(i) = arg.and_then(|p| m.files.iter().position(|f| *f == p)) { m.show(i) }
        m
    }

    fn shown(&self) -> Vec<usize> {
        (0..self.files.len()).filter(|&i| match self.tab { 1 if !self.music => is(&self.files[i], IMAGES), 2 => is(&self.files[i], VIDEOS), _ => true }).collect()
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.player.take() { let _ = c.kill(); let _ = c.wait(); }
        self.paused = false;
        self.played = 0.0;
    }

    fn play(&mut self, p: &Path) {
        self.stop();
        let mut ff = Command::new("ffplay");
        ff.args(["-autoexit", "-loglevel", "quiet"]);
        if self.music { ff.arg("-nodisp"); }
        let mut mpv = Command::new("mpv");
        if self.music { mpv.arg("--no-video"); }
        self.player = [ff, mpv].iter_mut().find_map(|c| c.arg(p).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok());
        self.since = Instant::now();
    }

    fn show(&mut self, i: usize) {
        self.open = Some(i);
        let p = self.files[i].clone();
        if self.music {
            self.play(&p);
            self.length = Command::new("ffprobe").args(["-v", "quiet", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(&p).output().ok()
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0.0);
        } else {
            self.stop();
            self.full = load(&p, 2560);
        }
    }

    pub fn step(&mut self, d: isize) {
        let list = self.shown();
        if let Some(pos) = list.iter().position(|&i| Some(i) == self.open) {
            self.show(list[(pos as isize + d).rem_euclid(list.len() as isize) as usize]);
        }
    }

    pub fn toggle(&mut self) {
        if let Some(c) = &self.player {
            if self.paused { self.since = Instant::now() } else { self.played += self.since.elapsed().as_secs_f32() }
            self.paused = !self.paused;
            // SAFETY: signalling our own child process.
            unsafe { libc::kill(c.id() as i32, if self.paused { libc::SIGSTOP } else { libc::SIGCONT }) };
        } else if let Some(i) = self.open {
            if self.music { self.show(i) } else if is(&self.files[i], VIDEOS) { let p = self.files[i].clone(); self.play(&p) }
        }
    }

    pub fn scroll(&mut self, down: bool) {
        self.scroll = if down { (self.scroll + 1).min(self.files.len().saturating_sub(1)) } else { self.scroll.saturating_sub(1) };
    }

    /// Advances to the next song. Returns true when a repaint is needed.
    pub fn tick(&mut self) -> bool {
        let done = self.player.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))));
        if done { self.stop(); if self.music { self.step(1) } }
        done || (self.music && self.player.is_some() && !self.paused)
    }

    fn cols(&self, w: f32) -> (usize, f32) {
        let avail = (w - SIDE - 32.0).max(1.0);
        let cols = ((avail / CELL) as usize).max(1);
        (cols, avail / cols as f32)
    }

    pub fn click(&mut self, (x, y): (f32, f32), (w, h): (i32, i32)) {
        let (w, h) = (w as f32, h as f32);
        let body = 0.0 + PAGE;
        if self.music && y > h - BAR {
            let mid = w / 2.0;
            if (x - mid).abs() < 26.0 { self.toggle() } else if (x - mid + 60.0).abs() < 24.0 { self.step(-1) } else if (x - mid - 60.0).abs() < 24.0 { self.step(1) }
        } else if !self.music && self.open.is_some() {
            if y < body && x < 140.0 { self.stop(); self.open = None; self.full = None }
            else if x < 80.0 { self.step(-1) } else if x > w - 80.0 { self.step(1) } else { self.toggle() }
        } else if x < SIDE {
            let t = ((y - 0.0 - 16.0) / 44.0).floor();
            if t >= 0.0 && t < if self.music { 1.0 } else { 3.0 } { self.tab = t as usize; self.scroll = 0 }
        } else if y > body {
            let list = self.shown();
            let n = if self.music { self.scroll + ((y - body) / ROW) as usize } else {
                let (cols, cell) = self.cols(w);
                let col = ((x - SIDE - 16.0) / cell).max(0.0) as usize;
                if col >= cols { return }
                (self.scroll + ((y - body) / cell) as usize) * cols + col
            };
            if let Some(&i) = list.get(n) { self.show(i) }
        }
    }

    pub fn draw(&mut self, width: u32, height: u32) -> Vec<u8> {
        let (w, h) = (width as f32, height as f32);
        let mut pix = Pixmap::new(width.max(1), height.max(1)).expect("window size");
        let t = ChromeTheme::for_mode(self.dark);
        let top = 0.0;
        pix.fill(t.window_bg);
        macro_rules! text { ($s:expr, $x:expr, $y:expr, $size:expr, $c:expr, $a:expr, $max:expr, $wt:expr) => {{
            let s = self.fonts.fit($wt, $s, $size, $max);
            self.fonts.draw_centered(&mut pix, $wt, &s, $x, $y, $size, $c, $a);
        }}}
        macro_rules! icon { ($s:expr, $x:expr, $y:expr, $size:expr, $c:expr) => { symbols::draw(&mut pix, $s, $x, $y, $size, $c, &self.fonts) } }
        let body = top + PAGE;
        let white = Color::WHITE;
        if let (false, Some(i)) = (self.music, self.open) {
            rect(&mut pix, 0.0, top, w, h - top, 0.0, Color::from_rgba8(14, 14, 16, 255));
            if let Some(img) = &self.full { blit(&mut pix, img, 16.0, body, w - 32.0, h - body - 72.0, false, 8.0) }
            let pill = Color::from_rgba8(48, 48, 54, 255);
            rect(&mut pix, 16.0, top + 14.0, 112.0, 36.0, 18.0, pill);
            icon!(Symbol::ArrowLeft, 36.0, top + 32.0, 16.0, white);
            text!("Thư viện", 52.0, top + 32.0, 13.0, white, A::Left, 70.0, W::Medium);
            text!(&name(&self.files[i]), w / 2.0, top + 32.0, 14.0, white, A::Center, w - 300.0, W::Medium);
            let mid = (body + h - 72.0) / 2.0;
            for (x, s) in [(40.0, Symbol::ArrowLeft), (w - 40.0, Symbol::ArrowRight)] {
                rect(&mut pix, x - 22.0, mid - 22.0, 44.0, 44.0, 22.0, pill);
                icon!(s, x, mid, 18.0, white);
            }
            if is(&self.files[i], VIDEOS) {
                rect(&mut pix, w / 2.0 - 24.0, h - 62.0, 48.0, 48.0, 24.0, t.accent);
                icon!(if self.player.is_some() && !self.paused { Symbol::Pause } else { Symbol::Play }, w / 2.0, h - 38.0, 20.0, white);
            }
            return pix.take();
        }
        rect(&mut pix, 0.0, top, SIDE, h - top, 0.0, t.sidebar);
        let tabs: &[(&str, Symbol)] = if self.music { &[("Bài hát", Symbol::Music)] } else { &[("Tất cả", Symbol::Gallery), ("Ảnh", Symbol::Picture), ("Video", Symbol::Video)] };
        for (n, (label, symbol)) in tabs.iter().enumerate() {
            let y = top + 16.0 + n as f32 * 44.0;
            let on = n == self.tab;
            if on { rect(&mut pix, 12.0, y + 2.0, SIDE - 24.0, 40.0, 12.0, t.selected) }
            icon!(*symbol, 36.0, y + 22.0, 18.0, if on { t.accent } else { t.icon });
            text!(label, 56.0, y + 22.0, 14.0, if on { t.accent } else { t.text }, A::Left, SIDE - 72.0, if on { W::Medium } else { W::Regular });
        }
        let list = self.shown();
        text!(tabs[self.tab].0, SIDE + 24.0, top + 30.0, 24.0, t.text, A::Left, w - SIDE - 40.0, W::SemiBold);
        text!(&format!("{} mục", list.len()), SIDE + 24.0, top + 54.0, 12.0, t.text_secondary, A::Left, 200.0, W::Regular);
        if list.is_empty() {
            let (cx, cy) = ((w + SIDE) / 2.0, (h + top) / 2.0);
            rect(&mut pix, cx - 36.0, cy - 60.0, 72.0, 72.0, 24.0, t.accent_soft);
            icon!(tabs[self.tab].1, cx, cy - 24.0, 32.0, t.accent);
            text!(if self.music { "Chép nhạc vào thư mục Music" } else { "Chép ảnh hoặc video vào Pictures, Videos" }, cx, cy + 36.0, 14.0, t.text_secondary, A::Center, w - SIDE - 32.0, W::Regular);
        }
        if self.music {
            let rows = ((h - body - BAR) / ROW).max(0.0) as usize;
            for (n, &i) in list.iter().skip(self.scroll).take(rows).enumerate() {
                let y = body + n as f32 * ROW;
                let on = Some(i) == self.open;
                if on { rect(&mut pix, SIDE + 12.0, y + 2.0, w - SIDE - 24.0, ROW - 4.0, 14.0, t.selected) }
                rect(&mut pix, SIDE + 24.0, y + 10.0, 40.0, 40.0, 10.0, t.accent_soft);
                icon!(Symbol::Music, SIDE + 44.0, y + 30.0, 18.0, t.accent);
                text!(&name(&self.files[i]), SIDE + 76.0, y + 30.0, 14.0, if on { t.accent } else { t.text }, A::Left, w - SIDE - 160.0, W::Medium);
                let kind = self.files[i].extension().unwrap_or_default().to_string_lossy().to_uppercase();
                text!(&kind, w - 32.0, y + 30.0, 11.0, t.text_secondary, A::Right, 60.0, W::Regular);
            }
            let by = h - BAR + 4.0;
            rect(&mut pix, SIDE + 12.0, by, w - SIDE - 24.0, BAR - 16.0, 20.0, t.field);
            let title = self.open.map(|i| name(&self.files[i])).unwrap_or_else(|| "Chưa phát bài nào".into());
            let now = self.played + if self.player.is_some() && !self.paused { self.since.elapsed().as_secs_f32() } else { 0.0 };
            let time = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
            let room = w / 2.0 - 90.0 - SIDE - 32.0;
            if room > 30.0 {
                text!(&title, SIDE + 32.0, by + 28.0, 13.0, t.text, A::Left, room, W::Medium);
                text!(&format!("{} / {}", time(now), time(self.length)), SIDE + 32.0, by + 50.0, 11.0, t.text_secondary, A::Left, room, W::Regular);
            }
            icon!(Symbol::Previous, w / 2.0 - 60.0, by + 34.0, 20.0, t.icon);
            rect(&mut pix, w / 2.0 - 22.0, by + 12.0, 44.0, 44.0, 22.0, t.accent);
            icon!(if self.player.is_some() && !self.paused { Symbol::Pause } else { Symbol::Play }, w / 2.0, by + 34.0, 20.0, white);
            icon!(Symbol::Next, w / 2.0 + 60.0, by + 34.0, 20.0, t.icon);
            let (x, len) = (w / 2.0 + 100.0, w / 2.0 - 132.0);
            if len > 30.0 {
                rect(&mut pix, x, by + 32.0, len, 4.0, 2.0, t.divider);
                if self.length > 0.0 { rect(&mut pix, x, by + 32.0, len * (now / self.length).min(1.0), 4.0, 2.0, t.accent) }
            }
        } else {
            let (cols, cell) = self.cols(w);
            let rows = ((h - body) / cell).ceil() as usize;
            self.scroll = self.scroll.min(list.len().saturating_sub(1) / cols);
            for (n, &i) in list.iter().skip(self.scroll * cols).take(rows * cols).enumerate() {
                let (x, y) = (SIDE + 16.0 + (n % cols) as f32 * cell, body + (n / cols) as f32 * cell);
                let p = &self.files[i];
                rect(&mut pix, x + 5.0, y + 5.0, cell - 10.0, cell - 10.0, 14.0, t.field);
                if let Some(img) = self.thumbs.entry(p.clone()).or_insert_with(|| load(p, 320)) { blit(&mut pix, img, x + 5.0, y + 5.0, cell - 10.0, cell - 10.0, true, 14.0) }
                if is(p, VIDEOS) { rect(&mut pix, x + 13.0, y + cell - 41.0, 28.0, 28.0, 14.0, t.accent); icon!(Symbol::Play, x + 27.0, y + cell - 27.0, 12.0, white) }
            }
        }
        pix.take()
    }
}

impl Drop for Media { fn drop(&mut self) { self.stop() } }
