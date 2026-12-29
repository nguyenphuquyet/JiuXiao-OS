use jiuxiao_sdk::{
    ensure_api_compatible, AppMetadata, ThemeSnapshot, API_LEVEL, SDK_VERSION,
};

fn main() {
    let metadata = AppMetadata {
        id: "{{id}}".into(),
        name: "{{name}}".into(),
        version: "0.1.0".into(),
        description: "{{name}} — a JiuXiao SDK application".into(),
        icon: None,
        categories: vec!["Utility".into()],
        permissions: vec![],
        sdk_api: API_LEVEL,
    };
    if let Err(error) = metadata.validate() {
        eprintln!("invalid application metadata: {error}");
        std::process::exit(1);
    }
    if let Err(error) = ensure_api_compatible(API_LEVEL) {
        eprintln!("runtime is not API compatible: {error}");
        std::process::exit(1);
    }

    let theme = ThemeSnapshot {
        dark: false,
        accent: [59, 130, 246],
        high_contrast: false,
        reduced_motion: false,
        text_scale: 1.0,
        font_family: "Inter".into(),
    };
    println!("{} {}", metadata.name, metadata.version);
    println!("Application ID: {}", metadata.id);
    println!("SDK {SDK_VERSION}, API level {API_LEVEL}");
    println!(
        "Theme: {} / accent #{:02X}{:02X}{:02X} / text scale {}",
        if theme.dark { "dark" } else { "light" },
        theme.accent[0],
        theme.accent[1],
        theme.accent[2],
        theme.text_scale
    );
    println!("Lifecycle starting -> activated -> shutting down");
}

