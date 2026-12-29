//! Render the reference-matched taskbar scene to a PNG without a compositor.
//!
//! Usage: `cargo run -p jiuxiao-ui --example taskbar_preview -- out.png`
//! This is a software preview only; runtime evidence comes from the compositor.

use jiuxiao_ui::{AppView, ShellSnapshot, ShellUi};

fn main() {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "taskbar-preview.png".to_string());
    let mut ui = ShellUi::new(Vec::new());
    let mut snapshot = ShellSnapshot::sample(false);
    snapshot.taskbar_height = 64;
    snapshot.icon_size = 40;
    snapshot.taskbar_opacity = 1.0;
    snapshot.time = "上午10:59".into();
    snapshot.date = "8月8日".into();
    let apps = [
        ("org.jiuxiao.files.desktop", "Files", Some("org.jiuxiao.files"), 0, false),
        ("org.jiuxiao.browser.desktop", "Browser", Some("org.jiuxiao.browser"), 1, true),
        ("org.jiuxiao.photos.desktop", "Photos", None, 0, false),
        ("org.jiuxiao.notes.desktop", "Notes", None, 0, false),
        ("org.jiuxiao.appstore.desktop", "App Store", None, 0, false),
        ("org.jiuxiao.settings.desktop", "Settings", None, 0, false),
        ("org.jiuxiao.gallery.desktop", "Gallery", None, 0, false),
        ("org.jiuxiao.calculator.desktop", "Calculator", None, 1, false),
        ("org.jiuxiao.wechat.desktop", "WeChat", None, 1, false),
        ("org.jiuxiao.tiktok.desktop", "TikTok", None, 1, false),
        ("org.jiuxiao.terminal.desktop", "Terminal", None, 1, false),
    ];
    snapshot.apps = apps
        .iter()
        .map(|(id, name, icon, running, active)| AppView {
            id: (*id).into(),
            name: (*name).into(),
            icon: icon.map(str::to_string),
            running: *running,
            active: *active,
        })
        .collect();
    snapshot.pinned.clear();

    let frame = ui.render_taskbar(&snapshot, 1618).expect("taskbar frame");
    frame.pixmap.save_png(&output).expect("write PNG");
    println!("wrote {output} ({}×{})", frame.pixmap.width(), frame.pixmap.height());
}
