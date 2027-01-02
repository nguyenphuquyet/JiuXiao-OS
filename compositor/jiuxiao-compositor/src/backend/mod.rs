//! Backend selection and the behaviour shared by the nested winit backend and
//! the standalone DRM/KMS backend.
//!
//! The compositor, window management, input routing and `jiuxiao-ui` scene are
//! backend independent. A backend owns only its presentation surface(s), the
//! GLES renderer, and the event sources that feed the shared `JiuXiaoState`.

#[cfg(target_os = "linux")]
pub mod drm;
#[cfg(target_os = "linux")]
pub mod input;
pub mod render;
#[cfg(target_os = "linux")]
pub mod udev;
pub mod winit;

use std::{error::Error, time::Duration};

use smithay::reexports::calloop::EventLoop;

use crate::CalloopData;

/// Command-line selection for `--backend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Auto,
    Drm,
    Winit,
}

impl BackendChoice {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "drm" => Some(Self::Drm),
            "winit" => Some(Self::Winit),
            _ => None,
        }
    }
}

/// The active presentation backend.
pub enum Backend {
    Winit(winit::WinitState),
    #[cfg(target_os = "linux")]
    Drm(drm::DrmState),
}

impl Backend {
    /// Ask the active backend to paint another frame. The DRM backend only
    /// sets a flag; its presentation tick does the work while a frame is
    /// pending, so a static desktop performs no redraw and no UI re-upload.
    pub fn request_redraw(&self) {
        match self {
            Backend::Winit(backend) => backend.graphics.window().request_redraw(),
            #[cfg(target_os = "linux")]
            Backend::Drm(backend) => backend.request_redraw(),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Backend::Winit(_) => "winit",
            #[cfg(target_os = "linux")]
            Backend::Drm(_) => "drm",
        }
    }
}

/// Initialise the selected backend and register its event sources.
///
/// With `auto`, a compositor started inside a graphical session uses winit;
/// a compositor started from a TTY (neither `WAYLAND_DISPLAY` nor `DISPLAY`)
/// takes over the primary DRM device directly.
pub fn init(
    event_loop: &mut EventLoop<CalloopData>,
    data: &mut CalloopData,
    choice: BackendChoice,
) -> Result<(), Box<dyn Error>> {
    let use_drm = match choice {
        BackendChoice::Drm => true,
        BackendChoice::Winit => false,
        BackendChoice::Auto => {
            std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none()
        }
    };

    if use_drm {
        #[cfg(target_os = "linux")]
        {
            udev::init(event_loop, data)?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            return Err("the DRM/KMS backend is only available on Linux".into());
        }
    } else {
        winit::init(event_loop, data)?;
    }
    Ok(())
}

/// Clock, configuration, IME and transient-preview work used by both backends.
pub fn periodic_tick(data: &mut CalloopData) {
    let mut changed = data.state.shell.refresh_clock();
    changed |= data.state.poll_desktop_drops();
    changed |= data.state.shell.reload_config_if_changed();
    changed |= data.state.reload_ime_config(false);
    if data.state.window_preview.hide_at.is_some() {
        let was_open = data.state.shell.snapshot.preview.open;
        data.state.tick_window_preview();
        changed |= was_open && !data.state.shell.snapshot.preview.open;
    }
    render::refresh_diagnostics();
    changed |= data.state.check_idle();
    changed |= data.state.shell.launcher_tick();
    #[cfg(target_os = "linux")]
    if let Some(Backend::Drm(drm)) = data.backend.as_mut() {
        drm.apply_display_config(&mut data.state);
    }
    if let Some(lock) = data.state.lock.as_mut() {
        if lock.poll() {
            data.state.lock = None;
        }
        // Repaints the clock and the result of a password check.
        changed = true;
    }
    if changed {
        if let Some(backend) = data.backend.as_ref() {
            backend.request_redraw();
        }
    }
}

/// Poll interval for the idle timer. The window-preview grace period is short
/// enough to need frame-rate ticks while it is counting down.
pub fn idle_interval(data: &CalloopData) -> Duration {
    if data.state.window_preview.hide_at.is_some()
        || data.state.lock.as_ref().is_some_and(|lock| lock.waiting() || lock.animating())
        || data.state.shell.launcher_busy()
    {
        Duration::from_millis(16)
    } else {
        Duration::from_millis(100)
    }
}
