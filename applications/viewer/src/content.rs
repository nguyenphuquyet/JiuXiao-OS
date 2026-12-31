use jiuxiao_ui::{
    controls::paint,
    typography::{FontWeight, Fonts, TextAlign},
};
use std::{fs, path::{Path, PathBuf}, process::{Child, Command, Stdio}};
use tiny_skia::{Color, IntSize, Pixmap, PixmapPaint, Transform, FilterQuality};

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const AUDIO: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];
const ROW: f32 = 40.0;

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn mime(path: &Path) -> String {
    let e = ext(path);
    match e.as_str() {
        "jpg" | "jpeg" => "image/jpeg".into(),
        "svg" => "image/svg+xml".into(),
        "png" | "gif" | "webp" | "bmp" => format!("image/{e}"),
        "mp3" => "audio/mpeg".into(),
        "wav" => "audio/x-wav".into(),
        "m4a" | "aac" => "audio/mp4".into(),
        "flac" | "ogg" => format!("audio/{e}"),
        "mp4" | "webm" => format!("video/{e}"),
        "mkv" => "video/x-matroska".into(),
        "pdf" => "application/pdf".into(),
        // Ask the system, so unknown files are not mistaken for text.
        _ => Command::new("gio").args(["info", "-a", "standard::content-type"]).arg(path).output().ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.trim().strip_prefix("standard::content-type: ").map(String::from)))
            .unwrap_or_else(|| "application/octet-stream".into()),
    }
}

/// Installed applications as (desktop file, name), those for `mime` first.
fn applications(mime: &str) -> Vec<(PathBuf, String)> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut found: Vec<(bool, String, PathBuf)> = Vec::new();
    for dir in [format!("{home}/.local/share/applications"), "/usr/local/share/applications".into(), "/usr/share/applications".into()] {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            let main = text.split("\n[Desktop Action").next().unwrap_or("");
            let field = |key: &str| main.lines().find_map(|l| l.strip_prefix(key));
            let takes_files = field("Exec=").is_some_and(|e| ["%f", "%F", "%u", "%U"].iter().any(|c| e.contains(c)));
            let Some(name) = field("Name=") else { continue };
            if !takes_files || field("NoDisplay=") == Some("true") || found.iter().any(|f| f.1 == name) {
                continue;
            }
            let other = !field("MimeType=").is_some_and(|m| m.split(';').any(|m| m == mime || (m == "text/plain" && mime.starts_with("text/"))));
            if other {
                continue;
            }
            found.push((other, name.to_string(), entry.path()));
        }
    }
    found.sort();
    found.into_iter().map(|(_, name, path)| (path, name)).collect()
}

pub struct Content {
    path: PathBuf,
    fonts: Fonts,
    image: Option<Pixmap>,
    scale: f32,
    player: Option<Child>,
    paused: bool,
    apps: Option<Vec<(PathBuf, String)>>,
    scroll: usize,
    always: bool,
}

impl Content {
    pub fn new(path: PathBuf, chooser: bool) -> Self {
        let apps = chooser.then(|| {
            let mut apps = applications(&mime(&path));
            // Our own media apps may not be installed system-wide.
            if let Some(program) = crate::media::app_for(&path) {
                let name = if program == "jiuxiao-music" { "Nhạc" } else { "Thư viện" };
                if !apps.iter().any(|a| a.1 == name) {
                    apps.insert(0, (PathBuf::from(program), name.to_string()));
                }
            }
            apps
        });
        let mut content = Self { path, fonts: Fonts::new(), image: None, scale: 1.0, player: None, paused: false, apps, scroll: 0, always: false };
        content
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
        if y > size.1 as f32 - ROW {
            self.always = !self.always;
        } else if y >= ROW {
            if let Some((desktop, _)) = apps.get(self.scroll + ((y - ROW) / ROW) as usize) {
                if self.always {
                    if let Some(id) = desktop.file_name() {
                        let _ = Command::new("gio").arg("mime").arg(mime(&self.path)).arg(id).status();
                    }
                }
                if desktop.extension().is_none() {
                    let sibling = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(desktop)));
                    return Command::new(sibling.unwrap_or_else(|| desktop.clone())).arg(&self.path).spawn().is_err();
                }
                return Command::new("gio").arg("launch").arg(desktop).arg(&self.path).spawn().is_err();
            }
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
        if let Some(apps) = &self.apps {
            text(&mut pix, "Bạn muốn mở tệp này bằng gì?", 16.0, ROW * 0.5, TextAlign::Left);
            let fit = ((hf - ROW * 2.0) / ROW).max(0.0) as usize;
            for (i, (_, name)) in apps.iter().skip(self.scroll).take(fit).enumerate() {
                let y = ROW * (i as f32 + 1.0);
                paint::fill_rounded_rect(&mut pix, 8.0, y + 2.0, wf - 16.0, ROW - 4.0, 8.0, Color::from_rgba8(255, 255, 255, 18));
                text(&mut pix, name, 20.0, y + ROW * 0.5, TextAlign::Left);
            }
            let mark = if self.always { "[x]" } else { "[  ]" };
            text(&mut pix, &format!("{mark} Luôn dùng ứng dụng này"), 16.0, hf - ROW * 0.5, TextAlign::Left);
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
