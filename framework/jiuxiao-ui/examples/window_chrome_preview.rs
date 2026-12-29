//! Render the shared File Manager window chrome without a compositor.
//!
//! Usage:
//!   cargo run -p jiuxiao-ui --example window_chrome_preview -- out.png
//!   cargo run -p jiuxiao-ui --example window_chrome_preview -- dark.png --dark
//!
//! The reference window is 1200 x 804 inside its 1216 x 820 capture. This
//! preview renders that measured window; the native File Manager example uses
//! the same renderer at its real client size.

use jiuxiao_ui::window::{WindowChrome, WindowChromeState};

fn main() {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .unwrap_or_else(|| "window-chrome.png".to_string());
    let dark = args.any(|arg| arg == "--dark");

    let mut chrome = WindowChrome::new(Vec::new());
    let mut state = WindowChromeState::default();
    state.dark = dark;
    let frame = chrome
        .render(&state, 1200, 804)
        .expect("window chrome allocation");
    frame.pixmap.save_png(&output).expect("write PNG");
    println!(
        "wrote {output} ({}x{}, {} hit regions, content top {})",
        frame.pixmap.width(),
        frame.pixmap.height(),
        frame.hits.len(),
        frame.layout.content.y
    );
}
