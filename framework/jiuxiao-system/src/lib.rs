//! System data behind the notification, media and file components.

pub mod files;
#[cfg(target_os = "linux")]
pub mod mpris;
#[cfg(target_os = "linux")]
pub mod notifications;
