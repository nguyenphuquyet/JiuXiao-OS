//! Small, runnable SDK sample.
//!
//! It validates metadata, resolves a theme snapshot, and handles lifecycle
//! events. It is intentionally console-only: the SDK is a contract, and the
//! runtime service bridge is still being built.

use jiuxiao_sdk::{
    ensure_api_compatible, AppLifecycle, AppMetadata, LifecycleEvent, Permission, ThemeSnapshot,
    API_LEVEL, SDK_VERSION,
};

struct HelloApp {
    events: Vec<LifecycleEvent>,
}

impl AppLifecycle for HelloApp {
    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        self.events.push(event);
    }
}

fn main() {
    let metadata = AppMetadata {
        id: "org.jiuxiao.hello-sdk".into(),
        name: "Hello SDK".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        description: "Sample application demonstrating the public JiuXiao SDK".into(),
        icon: None,
        categories: vec!["Utility".into(), "DeveloperTools".into()],
        permissions: vec![Permission::ClipboardRead],
        sdk_api: API_LEVEL,
    };

    if let Err(error) = metadata.validate() {
        eprintln!("metadata is invalid: {error}");
        std::process::exit(1);
    }
    ensure_api_compatible(API_LEVEL).expect("this sample targets the current API level");

    let theme = ThemeSnapshot {
        dark: true,
        accent: [59, 130, 246],
        high_contrast: false,
        reduced_motion: false,
        text_scale: 1.0,
        font_family: "Inter".into(),
    };
    let mut app = HelloApp { events: Vec::new() };
    for event in [
        LifecycleEvent::Starting,
        LifecycleEvent::Activated,
        LifecycleEvent::Deactivated,
        LifecycleEvent::ShuttingDown,
    ] {
        app.on_lifecycle(event);
    }

    println!("{} {} (SDK {SDK_VERSION}, API level {API_LEVEL})", metadata.name, metadata.version);
    println!("Application ID: {}", metadata.id);
    println!(
        "Theme: {} / accent #{:02X}{:02X}{:02X} / text scale {}",
        if theme.dark { "dark" } else { "light" },
        theme.accent[0],
        theme.accent[1],
        theme.accent[2],
        theme.text_scale
    );
    println!("Declared permissions: {:?}", metadata.permissions);
    println!("Received {} lifecycle events", app.events.len());
}

