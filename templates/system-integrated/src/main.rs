//! System-integration scaffold.
//!
//! The public SDK models notifications, gated system information, media,
//! clipboard, and file dialogs as permission-checked requests. This scaffold
//! declares only the permissions it intends to use and demonstrates that an
//! unavailable runtime returns an explicit error rather than fake success.

use harmony_sdk::{
    AppMetadata, DesktopIntegration, NotificationRequest, NotificationUrgency, Permission,
    ThemeSnapshot, UnavailableIntegration, API_LEVEL, SDK_VERSION,
};

fn main() {
    let metadata = AppMetadata {
        id: "{{id}}".into(),
        name: "{{name}}".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        description: "System-integrated Harmony SDK scaffold".into(),
        icon: None,
        categories: vec!["Utility".into(), "System".into()],
        permissions: vec![Permission::Notifications, Permission::SystemInfo],
        sdk_api: API_LEVEL,
    };
    if let Err(error) = metadata.validate() {
        eprintln!("invalid metadata: {error}");
        std::process::exit(1);
    }
    println!("{} {} (SDK {SDK_VERSION})", metadata.name, metadata.version);
    println!("Declared permissions: notifications, system-info");

    let integration = UnavailableIntegration::new(ThemeSnapshot {
        dark: false,
        accent: [59, 130, 246],
        high_contrast: false,
        reduced_motion: false,
        text_scale: 1.0,
        font_family: "Inter".into(),
    });

    match integration.system_info() {
        Ok(info) => println!("System info available: {info:?}"),
        Err(error) => println!("System info unavailable from this runtime: {error}"),
    }
    let notification = NotificationRequest {
        title: metadata.name.clone(),
        body: "This is a contract-only notification request.".into(),
        urgency: NotificationUrgency::Normal,
        actions: vec![],
    };
    match integration.notify(&notification) {
        Ok(id) => println!("Notification accepted: {id:?}"),
        Err(error) => println!("Notification unavailable from this runtime: {error}"),
    }

    println!(
        "Replace UnavailableIntegration with the host-provided implementation when the runtime \
         service bridge lands. Do not bypass permissions with privileged calls."
    );
}

