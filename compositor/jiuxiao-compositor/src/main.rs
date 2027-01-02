//! JiuXiao OS compositor.
//!
//! A standalone Smithay Wayland compositor. The winit backend runs nested
//! inside an existing Wayland or X11 session, while the Linux DRM/KMS backend
//! takes over the primary GPU directly from a TTY or display manager.

mod backend;
mod background;
mod decorations;
mod desktop;
mod dnd;
mod effects;
mod grabs;
mod handlers;
mod ime;
mod input;
mod launcher_ctl;
mod lock;
mod network;
mod popup;
mod control;
mod cursor;
mod shell;
mod state;
mod task_view;
mod taskbar_drag;
mod window_state;

use std::error::Error;

use smithay::reexports::{
    calloop::EventLoop,
    wayland_server::{Display, DisplayHandle},
};
use state::JiuXiaoState;
use tracing::warn;

use backend::{Backend, BackendChoice};

pub struct CalloopData {
    pub state: JiuXiaoState,
    pub display_handle: DisplayHandle,
    /// Presentation backend. `None` only during startup, before
    /// [`backend::init`] has created it.
    pub backend: Option<Backend>,
}

fn print_help() {
    println!(
        "jiuxiao-compositor — JiuXiao OS's Smithay Wayland compositor\n\n\
         USAGE:\n  jiuxiao-compositor [--backend auto|drm|winit] [--command PROGRAM [ARGS...]] [--desktop ID]\n\n\
         OPTIONS:\n  \
         --backend auto|drm|winit      presentation backend (default: auto)\n      \
                                       auto = winit when WAYLAND_DISPLAY or DISPLAY is set,\n      \
                                       otherwise DRM/KMS on the primary seat\n  \
         --command PROGRAM [ARGS...]  start a program after the socket is ready\n  \
         --desktop ID                 launch an XDG desktop ID (for example firefox.desktop)\n  \
         --gpu-info                    show the running compositor's rendering backend\n  \
         --help                       show this message\n\n\
         JIUXIAO_RENDERER=gpu (default) requires hardware GL; =software allows CPU rendering.\n\n\
         DRM/KMS runs directly on the active TTY or display-manager session using\n\
         libseat/udev/libinput. It needs a working EGL/GBM stack. winit runs nested\n\
         inside an existing Wayland or X11 session."
    );
}

/// Print what the running compositor verified about its rendering backend.
fn print_gpu_info() -> Result<(), Box<dyn Error>> {
    let path = backend::render::diagnostics_path().ok_or("XDG_RUNTIME_DIR is not set")?;
    let report = std::fs::read_to_string(&path)
        .map_err(|error| format!("no GPU diagnostics at {}: {error}", path.display()))?;
    let running = report
        .lines()
        .find_map(|line| line.strip_prefix("pid="))
        .is_some_and(|pid| std::path::Path::new("/proc").join(pid).exists());
    if !running {
        println!("stale=true (that compositor is no longer running)");
    }
    print!("{report}");
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    ime::set_environment();
    if let Ok(filter) = tracing_subscriber::EnvFilter::try_from_default_env() {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt().init();
    }

    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }

    if args.iter().any(|arg| arg == "--gpu-info") {
        return print_gpu_info();
    }

    let mut choice = BackendChoice::Auto;
    if let Some(position) = args.iter().position(|arg| arg == "--backend") {
        let Some(value) = args.get(position + 1) else {
            eprintln!("--backend requires auto, drm or winit");
            return Ok(());
        };
        match BackendChoice::parse(value) {
            Some(parsed) => choice = parsed,
            None => {
                eprintln!("unknown backend {value:?}; expected auto, drm or winit");
                return Ok(());
            }
        }
    }

    let mut event_loop: EventLoop<CalloopData> = EventLoop::try_new()?;
    let display: Display<JiuXiaoState> = Display::new()?;
    let display_handle = display.handle();
    let state = JiuXiaoState::new(&mut event_loop, display);
    let mut data = CalloopData {
        state,
        display_handle,
        backend: None,
    };

    // A real session, not nested inside another desktop.
    let own_session = std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none();
    backend::init(&mut event_loop, &mut data, choice)?;
    // D-Bus activated services, such as the file chooser portal, need to know
    // which display to open their windows on. The apps they start also need the
    // session's render policy, or they reject llvmpipe in a software session.
    // `gpu` is exported too, to replace a `software` left by an earlier session.
    if own_session {
        let status = std::process::Command::new("dbus-update-activation-environment")
            .args(["--systemd", "XDG_CURRENT_DESKTOP=JiuXiao"])
            .arg(format!("WAYLAND_DISPLAY={}", data.state.socket_name.to_string_lossy()))
            .arg(format!(
                "{}={}",
                jiuxiao_gpu::RENDERER_ENV,
                jiuxiao_gpu::RenderPolicy::current().name()
            ))
            .status();
        if !status.is_ok_and(|status| status.success()) {
            warn!("could not share the display with D-Bus services");
        }
    }
    data.state.start_input_method();

    if let Some(position) = args.iter().position(|arg| arg == "--command") {
        let Some(program) = args.get(position + 1) else {
            warn!("--command requires a program");
            return Ok(());
        };
        let mut command = std::process::Command::new(program);
        command.args(&args[position + 2..]);
        command.env("WAYLAND_DISPLAY", &data.state.socket_name);
        match command.spawn() {
            Ok(child) => {
                tracing::info!(program, pid = child.id(), "started command");
                data.state.children.push(child);
            }
            Err(error) => warn!(%error, "could not start command"),
        }
    }

    if let Some(position) = args.iter().position(|arg| arg == "--desktop") {
        if let Some(id) = args.get(position + 1) {
            data.state.launch_app(id);
        } else {
            warn!("--desktop requires a desktop ID");
        }
    }

    event_loop.run(None, &mut data, |_| {})?;
    data.state.remember_all_windows();

    match data.state.fatal_gpu.take() {
        Some(reason) => Err(reason.into()),
        None => Ok(()),
    }
}
