//! Render shell scenes with explicit sample data for design review.
//!
//! Usage: cargo run -p jiuxiao-ui --example render_preview -- [output-dir]
//! These are software previews, not screenshots of a running compositor.

use std::{fs, path::PathBuf};

use jiuxiao_ui::{ShellSnapshot, ShellUi};
use jiuxiao_gfx::{Pixmap, PixmapPaint, Transform};

const WIDTH: i32 = 1440;
const HEIGHT: i32 = 900;

fn compose(
    background: &Pixmap,
    overlay: Option<&Pixmap>,
    taskbar: &Pixmap,
    taskbar_on_top: bool,
) -> Pixmap {
    let mut canvas = background.clone();
    if let Some(overlay) = overlay {
        canvas.draw_pixmap(
            0,
            0,
            overlay.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    if taskbar_on_top {
        canvas.draw_pixmap(
            0,
            HEIGHT - taskbar.height() as i32,
            taskbar.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    canvas
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/screenshots"));
    fs::create_dir_all(&output_dir)?;

    let mut ui = ShellUi::new(Vec::new());

    for dark in [false, true] {
        let snapshot = ShellSnapshot::sample(dark);
        let wallpaper = ui
            .render_wallpaper(WIDTH, HEIGHT, dark)
            .ok_or("could not render wallpaper")?;
        let taskbar = ui
            .render_taskbar(&snapshot, WIDTH)
            .ok_or("could not render taskbar")?;
        let canvas = compose(&wallpaper, None, &taskbar.pixmap, true);
        let name = if dark {
            "shell-taskbar-dark.png"
        } else {
            "shell-taskbar-light.png"
        };
        canvas.save_png(output_dir.join(name))?;
    }

    {
        let mut snapshot = ShellSnapshot::sample(true);
        snapshot.launcher.open = true;
        let wallpaper = ui.render_wallpaper(WIDTH, HEIGHT, true).ok_or("wallpaper")?;
        let taskbar = ui
            .render_taskbar(&snapshot, WIDTH)
            .ok_or("taskbar")?;
        let overlay = ui
            .render_overlay(&snapshot, WIDTH, HEIGHT)
            .ok_or("launcher overlay")?;
        let canvas = compose(&wallpaper, Some(&overlay.pixmap), &taskbar.pixmap, true);
        canvas.save_png(output_dir.join("shell-launcher-dark.png"))?;
    }

    {
        let mut snapshot = ShellSnapshot::sample(false);
        snapshot.quick.open = true;
        snapshot.dnd = true;
        let wallpaper = ui.render_wallpaper(WIDTH, HEIGHT, false).ok_or("wallpaper")?;
        let taskbar = ui
            .render_taskbar(&snapshot, WIDTH)
            .ok_or("taskbar")?;
        let overlay = ui
            .render_overlay(&snapshot, WIDTH, HEIGHT)
            .ok_or("quick settings overlay")?;
        let canvas = compose(&wallpaper, Some(&overlay.pixmap), &taskbar.pixmap, true);
        canvas.save_png(output_dir.join("shell-control-center-light.png"))?;
    }

    println!("Wrote shell previews to {}", output_dir.display());
    Ok(())
}

