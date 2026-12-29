//! JiuXiao OS compositor (nested winit MVP).
//!
//! This is an independent Smithay compositor. It does not embed or wrap
//! another desktop shell. It currently runs as a nested Wayland compositor
//! inside an existing graphical session; DRM/KMS and XWayland are not yet
//! implemented.

mod ime;
mod background;
mod decorations;
mod effects;
mod grabs;
mod handlers;
mod input;
mod shell;
mod state;
mod task_view;
mod taskbar_drag;
mod winit;

use std::error::Error;

use smithay::reexports::{
    calloop::EventLoop,
    wayland_server::{Display, DisplayHandle},
};
use state::JiuXiaoState;
use tracing::warn;

pub struct CalloopData {
    pub state: JiuXiaoState,
    pub display_handle: DisplayHandle,
    /// Owned here so every calloop source (Wayland dispatch, input, timer)
    /// can ask the nested winit window for a redraw without keeping a
    /// continuous 60 Hz repaint loop alive.
    pub backend: Option<winit::JiuXiaoBackend>,
}

fn print_help() {
    println!(
        "jiuxiao-compositor — nested Smithay/Wayland compositor\n\n\
         USAGE:\n  jiuxiao-compositor [--command PROGRAM [ARGS...]] [--desktop ID]\n\n\
         OPTIONS:\n  \
         --command PROGRAM [ARGS...]  start a program after the socket is ready\n  \
         --desktop ID                 launch an XDG desktop ID (for example firefox.desktop)\n  \
         --help                       show this message\n\n\
         The compositor currently runs through Smithay's winit backend. It must be\n\
         started inside an existing Wayland or X11 session; DRM/KMS has not been\n\
         implemented yet."
    );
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

    let mut event_loop: EventLoop<CalloopData> = EventLoop::try_new()?;
    let display: Display<JiuXiaoState> = Display::new()?;
    let display_handle = display.handle();
    let state = JiuXiaoState::new(&mut event_loop, display);
    let mut data = CalloopData {
        state,
        display_handle,
        backend: None,
    };

    winit::init_winit(&mut event_loop, &mut data)?;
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

    event_loop.run(None, &mut data, |_| {
        // The winit callback stops the loop on CloseRequested.
    })?;

    Ok(())
}
