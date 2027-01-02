use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
};

use jiuxiao_core::apps::resolve_icon;
use jiuxiao_gfx::{IntSize, Pixmap, Transform};

use crate::{
    controls::paint,
    themes::{monogram_accent, rgba},
    typography::{FontWeight, Fonts, TextAlign},
};

// Product-owner supplied first-party icons, trimmed to their rounded tile and
// embedded so the taskbar works even when the host has no XDG icon theme.
const BUILTIN_LAUNCHPAD: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.launchpad.png");
const BUILTIN_BROWSER: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.browser.png");
const BUILTIN_TASKVIEW: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.taskview.png");
// Original artwork drawn for this project.
const BUILTIN_SETTINGS: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.settings.png");
const BUILTIN_TERMINAL: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.terminal.png");
const BUILTIN_FILES: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.files.png");

const BUILTIN_GALLERY: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.gallery.png");
const BUILTIN_MUSIC: &[u8] =
    include_bytes!("../../../../assets/icons/apps/org.jiuxiao.music.png");

fn builtin_icon_bytes(name: &str) -> Option<&'static [u8]> {
    let base = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .or_else(|| name.strip_suffix(".svgz"))
        .unwrap_or(name);
    let base = base.strip_suffix(".desktop").unwrap_or(base);
    match base {
        "org.jiuxiao.launchpad" | "launchpad" => Some(BUILTIN_LAUNCHPAD),
        "org.jiuxiao.browser" | "browser" | "web-browser" => Some(BUILTIN_BROWSER),
        "org.jiuxiao.taskview" | "org.jiuxiao.task-view" | "task-view" | "taskview" => {
            Some(BUILTIN_TASKVIEW)
        }
        "org.jiuxiao.files" | "org.jiuxiao.file-manager" | "file-manager" => Some(BUILTIN_FILES),
        "org.jiuxiao.settings" => Some(BUILTIN_SETTINGS),
        "org.jiuxiao.terminal" => Some(BUILTIN_TERMINAL),
        "org.jiuxiao.gallery" => Some(BUILTIN_GALLERY),
        "org.jiuxiao.music" => Some(BUILTIN_MUSIC),
        _ => None,
    }
}

/// Load a first-party icon embedded in the library. Used by the shell for
/// system taskbar tiles and as an IconCache fallback for first-party apps.
pub fn builtin_icon_pixmap(name: &str, size: u32) -> Option<Pixmap> {
    builtin_icon_bytes(name)
        .and_then(|bytes| render_raster(bytes, size).ok())
}

/// Resolves themed icons, with an original gradient-monogram fallback for
/// applications that ship no icon or use a theme JiuXiao cannot decode.
pub struct IconCache {
    data_dirs: Vec<PathBuf>,
    cache: HashMap<String, Arc<Pixmap>>,
}

impl IconCache {
    pub fn new(data_dirs: Vec<PathBuf>) -> Self {
        Self {
            data_dirs,
            cache: HashMap::new(),
        }
    }

    pub fn get(
        &mut self,
        icon: Option<&str>,
        label: &str,
        size: u32,
        fonts: &Fonts,
    ) -> Arc<Pixmap> {
        let key = format!("{}|{}|{}", icon.unwrap_or(""), label, size);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }

        let pixmap = icon
            .and_then(|name| {
                resolve_icon(name, &self.data_dirs)
                    .and_then(|path| load_icon(&path, size).ok())
                    .or_else(|| {
                        builtin_icon_bytes(name)
                            .and_then(|bytes| render_raster(bytes, size).ok())
                    })
            })
            .unwrap_or_else(|| render_monogram(label, size, fonts));
        let pixmap = Arc::new(pixmap);
        self.cache.insert(key, pixmap.clone());
        pixmap
    }
}

fn load_icon(path: &std::path::Path, size: u32) -> Result<Pixmap, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if matches!(extension.as_str(), "svg" | "svgz") {
        render_svg(&bytes, size)
    } else {
        render_raster(&bytes, size)
    }
}

fn render_svg(bytes: &[u8], size: u32) -> Result<Pixmap, String> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default())
        .map_err(|error| error.to_string())?;
    let tree_size = tree.size();
    if tree_size.width() <= 0.0 || tree_size.height() <= 0.0 {
        return Err("SVG has no intrinsic size".into());
    }
    let scale = (size as f32 / tree_size.width()).min(size as f32 / tree_size.height());
    let offset_x = (size as f32 - tree_size.width() * scale) * 0.5;
    let offset_y = (size as f32 - tree_size.height() * scale) * 0.5;
    let mut raster = jiuxiao_gfx::tiny_skia::Pixmap::new(size, size)
        .ok_or("could not allocate icon pixmap")?;
    let transform = Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    resvg::render(&tree, transform, &mut raster.as_mut());
    let dimensions = IntSize::from_wh(size, size).ok_or("invalid icon dimensions")?;
    Pixmap::from_vec(raster.take(), dimensions).ok_or_else(|| "invalid icon pixel buffer".into())
}

fn render_raster(bytes: &[u8], size: u32) -> Result<Pixmap, String> {
    let mut rgba = image::load_from_memory(bytes).map_err(|error| error.to_string())?.into_rgba8();
    // Premultiply before scaling: otherwise the black of fully transparent
    // pixels bleeds into the edge as a dark rim.
    for pixel in rgba.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut data = image::imageops::resize(&rgba, size, size, image::imageops::FilterType::CatmullRom).into_raw();
    // The filter can overshoot; premultiplied colour must not exceed alpha.
    for pixel in data.chunks_exact_mut(4) {
        let alpha = pixel[3];
        for channel in &mut pixel[..3] {
            *channel = (*channel).min(alpha);
        }
    }
    let dimensions = IntSize::from_wh(size, size).ok_or("invalid icon dimensions")?;
    Pixmap::from_vec(data, dimensions).ok_or_else(|| "invalid icon pixel buffer".into())
}

/// Original fallback: rounded gradient tile with a single initial.
pub fn render_monogram(label: &str, size: u32, fonts: &Fonts) -> Pixmap {
    let size_f = size as f32;
    let accent = monogram_accent(label);
    let mut pixmap = Pixmap::new_raster(size, size).expect("nonzero icon size");
    let inset = (size_f * 0.035).max(1.0);
    let radius = size_f * 0.26;

    let light = [
        (u16::from(accent[0]) + 92).min(255) as u8,
        (u16::from(accent[1]) + 82).min(255) as u8,
        (u16::from(accent[2]) + 70).min(255) as u8,
    ];
    let dark = [
        (u16::from(accent[0]) * 3 / 4) as u8,
        (u16::from(accent[1]) * 3 / 4) as u8,
        (u16::from(accent[2]) * 3 / 4) as u8,
    ];
    if let Some(shader) = paint::linear_shader(
        0.0,
        0.0,
        size_f,
        size_f,
        vec![
            (0.0, rgba(light, 255)),
            (0.52, rgba(accent, 255)),
            (1.0, rgba(dark, 255)),
        ],
    ) {
        paint::fill_rounded_rect_gradient(
            &mut pixmap,
            inset,
            inset,
            size_f - inset * 2.0,
            size_f - inset * 2.0,
            radius,
            shader,
        );
    } else {
        paint::fill_rounded_rect(
            &mut pixmap,
            inset,
            inset,
            size_f - inset * 2.0,
            size_f - inset * 2.0,
            radius,
            rgba(accent, 255),
        );
    }

    // Soft highlight in the upper-left keeps the tile from looking flat. It
    // must stay inside the tile, or it shows as a grey smudge outside it.
    paint::fill_circle(
        &mut pixmap,
        size_f * 0.34,
        size_f * 0.32,
        size_f * 0.24,
        rgba([255, 255, 255], 22),
    );
    paint::stroke_rounded_rect(
        &mut pixmap,
        inset + 0.75,
        inset + 0.75,
        size_f - inset * 2.0 - 1.5,
        size_f - inset * 2.0 - 1.5,
        radius,
        rgba([255, 255, 255], 48),
        1.0,
    );

    let initial = label
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().next().unwrap_or(ch))
        .unwrap_or('H');
    let font_px = size_f * 0.43;
    let baseline = size_f * 0.5 + font_px * 0.35;
    fonts.draw(
        &mut pixmap,
        FontWeight::SemiBold,
        &initial.to_string(),
        size_f * 0.5,
        baseline,
        font_px,
        rgba([255, 255, 255], 246),
        TextAlign::Center,
    );
    pixmap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monogram_is_opaque_and_nonempty() {
        let fonts = Fonts::new();
        let pixmap = render_monogram("Files", 64, &fonts);
        assert_eq!(pixmap.width(), 64);
        assert_eq!(pixmap.height(), 64);
        let opaque = pixmap.data().chunks_exact(4).filter(|p| p[3] > 240).count();
        assert!(opaque > 2500);
    }

    #[test]
    fn loads_png_and_svg_icons() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("demo.png");
        let image = image::RgbaImage::from_pixel(32, 32, image::Rgba([220, 80, 40, 255]));
        image.save(&png).unwrap();
        let loaded = load_icon(&png, 48).unwrap();
        assert_eq!(loaded.width(), 48);

        let svg = dir.path().join("demo.svg");
        std::fs::write(
            &svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#2f80ed"/></svg>"##,
        )
        .unwrap();
        let loaded = load_icon(&svg, 40).unwrap();
        assert_eq!(loaded.width(), 40);
        assert!(loaded.data().chunks_exact(4).any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn missing_icon_uses_monogram_and_is_cached() {
        let fonts = Fonts::new();
        let mut cache = IconCache::new(Vec::new());
        let first = cache.get(Some("does-not-exist"), "Demo", 48, &fonts);
        let second = cache.get(Some("does-not-exist"), "Demo", 48, &fonts);
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn embedded_first_party_icons_load_without_an_xdg_theme() {
        for name in [
            "org.jiuxiao.launchpad",
            "org.jiuxiao.taskview",
            "org.jiuxiao.files",
            "org.jiuxiao.browser",
            "org.jiuxiao.settings",
        ] {
            let icon = builtin_icon_pixmap(name, 64).expect("embedded icon");
            assert_eq!((icon.width(), icon.height()), (64, 64));
            let opaque = icon.data().chunks_exact(4).filter(|pixel| pixel[3] > 200).count();
            assert!(opaque > 2500, "{name} must fill its cropped tile");
        }
        let fonts = Fonts::new();
        let mut cache = IconCache::new(Vec::new());
        let files = cache.get(Some("org.jiuxiao.files"), "Files", 48, &fonts);
        assert!(files.data().chunks_exact(4).any(|pixel| pixel[0] > 180 && pixel[2] < 120));
    }
}
