//! Nested winit backend: a host Wayland or X11 window provides the surface and
//! the shared GLES scene is presented through Smithay's winit backend.

use std::time::Duration;

use smithay::{
    backend::{
    renderer::{damage::OutputDamageTracker, gles::GlesRenderer, ImportDma},
        winit::{self, WinitEvent},
    },
    desktop::layer_map_for_output,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        timer::{TimeoutAction, Timer},
        EventLoop,
    },
    utils::Transform,
};
use tracing::info;

use crate::{
    backend::{idle_interval, periodic_tick, render, Backend},
    effects::RenderEffects,
    state::JiuXiaoState,
    CalloopData,
};

pub type WinitGraphics = smithay::backend::winit::WinitGraphicsBackend<GlesRenderer>;

pub struct WinitState {
    pub graphics: WinitGraphics,
    /// `None` while the host pointer is hidden.
    pub applied_cursor: Option<::winit::window::CursorIcon>,
}

pub fn init(
    event_loop: &mut EventLoop<CalloopData>,
    data: &mut CalloopData,
) -> Result<(), Box<dyn std::error::Error>> {
    let display_handle = &mut data.display_handle;
    let state = &mut data.state;

    let (mut backend, winit) = winit::init::<GlesRenderer>()?;
    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };

    let output = Output::new(
        "JiuXiao OS".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "JiuXiao".into(),
            model: "Winit nested output".into(),
        },
    );
    let _global = output.create_global::<JiuXiaoState>(display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    state.output = Some(output.clone());
    state.damage_tracker = Some(OutputDamageTracker::from_output(&output));

    // Compile the compositor-owned window effects before entering the event
    // loop so shader failures stop startup instead of leaving rectangular
    // windows that silently look "done".
    {
        let (mut renderer, _framebuffer) = backend.bind().map_err(|error| {
            std::io::Error::other(format!("could not bind GLES renderer: {error}"))
        })?;
        let effects = RenderEffects::compile(&mut renderer).map_err(|error| {
            std::io::Error::other(format!("could not compile window effects: {error}"))
        })?;
        state.effects = Some(effects);
        state.software_gl =
            render::init_gpu(&mut renderer, "winit").map_err(std::io::Error::other)?;
        state.init_dmabuf(renderer.dmabuf_formats());
    }

    info!(
        socket = %state.socket_name.to_string_lossy(),
        width = mode.size.w,
        height = mode.size.h,
        backend = "winit",
        "JiuXiao compositor is ready"
    );

    data.backend = Some(Backend::Winit(WinitState {
        graphics: backend,
        applied_cursor: Some(::winit::window::CursorIcon::Default),
    }));

    // Present one frame synchronously before waiting for the first winit
    // `RedrawRequested`. On Wayland a redraw request made before the toplevel
    // has been configured can be dropped; without an initial commit no frame
    // callback is ever installed and the nested window stays black forever.
    if let Some(Backend::Winit(backend)) = &mut data.backend {
        render::render_winit_frame(
            &mut data.state,
            &mut data.display_handle,
            &mut backend.graphics,
        );
    }

    // Repaint only when something actually changed. Wayland dispatch and
    // input events request a redraw directly; this timer covers the few
    // clock- and time-driven state changes and re-arms itself.
    let timer = Timer::from_duration(Duration::from_millis(100));
    event_loop.handle().insert_source(
        timer,
        |_deadline, _metadata: &mut (), data: &mut CalloopData| {
            periodic_tick(data);
            TimeoutAction::ToDuration(idle_interval(data))
        },
    )?;

    event_loop
        .handle()
        .insert_source(winit, move |event, _, data| match event {
            WinitEvent::Resized { size, .. } => {
                if let Some(output) = data.state.output.clone() {
                    output.change_current_state(
                        Some(Mode {
                            size,
                            refresh: 60_000,
                        }),
                        None,
                        None,
                        None,
                    );
                }
                for output in data.state.space.outputs().cloned().collect::<Vec<_>>() {
                    layer_map_for_output(&output).arrange();
                }
                data.state.space.refresh();
                data.state.shell.invalidate();
                if let Some(backend) = data.backend.as_ref() {
                    backend.request_redraw();
                }
            }
            WinitEvent::Input(event) => {
                data.state.process_input_event(event);
                data.state.refresh_shell_hover();
                // Pointer motion drives hover highlights, preview cards and
                // drag feedback, so every input event is a repaint trigger.
                if let Some(backend) = data.backend.as_ref() {
                    backend.request_redraw();
                }
            }
            WinitEvent::Redraw => {
                let Some(Backend::Winit(backend)) = &mut data.backend else {
                    return;
                };
                let wanted = match data.state.effective_cursor() {
                    smithay::input::pointer::CursorImageStatus::Named(icon) => Some(icon),
                    _ => None,
                };
                if wanted != backend.applied_cursor {
                    let window = backend.graphics.window();
                    if let Some(icon) = wanted {
                        window.set_cursor(icon);
                    }
                    window.set_cursor_visible(wanted.is_some());
                    backend.applied_cursor = wanted;
                }
                render::render_winit_frame(
                    &mut data.state,
                    &mut data.display_handle,
                    &mut backend.graphics,
                );
            }
            WinitEvent::CloseRequested => {
                data.state.loop_signal.stop();
            }
            _ => {}
        })?;

    Ok(())
}
