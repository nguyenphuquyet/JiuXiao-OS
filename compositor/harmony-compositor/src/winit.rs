//! Nested winit backend: the only backend enabled in this milestone.

use std::time::Duration;

use smithay::{
    backend::{
        renderer::{
            damage::OutputDamageTracker,
            element::{
                memory::MemoryRenderBufferRenderElement,
                surface::WaylandSurfaceRenderElement,
                AsRenderElements, Kind,
            },
            gles::GlesRenderer,
        },
        winit::{self, WinitEvent},
    },
    desktop::{
        layer_map_for_output,
        space::{space_render_elements, SpaceRenderElements},
        Window,
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::EventLoop,
    utils::{Rectangle, Scale, Transform},
    wayland::shell::wlr_layer::Layer as WlrLayer,
};
use tracing::{error, info, warn};

use crate::{state::HarmonyState, CalloopData};

smithay::backend::renderer::element::render_elements! {
    /// Front-to-back elements for the Harmony output: shell chrome, real
    /// Wayland surfaces, and the built-in wallpaper.
    pub HarmonyRenderElement<=GlesRenderer>;
    Space=SpaceRenderElements<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>,
    Layer=WaylandSurfaceRenderElement<GlesRenderer>,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
}

pub fn init_winit(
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
        "Harmony Desktop".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Harmony".into(),
            model: "Winit nested output".into(),
        },
    );
    let _global = output.create_global::<HarmonyState>(display_handle);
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

    std::env::set_var("WAYLAND_DISPLAY", &state.socket_name);
    info!(
        socket = %state.socket_name.to_string_lossy(),
        width = mode.size.w,
        height = mode.size.h,
        "Harmony compositor is ready"
    );

    let render_output = output.clone();
    backend.window().request_redraw();
    event_loop.handle().insert_source(winit, move |event, _, data| {
        let state = &mut data.state;
        match event {
            WinitEvent::Resized { size, .. } => {
                render_output.change_current_state(
                    Some(Mode {
                        size,
                        refresh: 60_000,
                    }),
                    None,
                    None,
                    None,
                );
                for output in state.space.outputs().cloned().collect::<Vec<_>>() {
                    layer_map_for_output(&output).arrange();
                }
                state.space.refresh();
                state.shell.invalidate();
                backend.window().request_redraw();
            }
            WinitEvent::Input(event) => {
                state.process_input_event(event);
                state.refresh_shell_hover();
            }
            WinitEvent::Redraw => {
                let size = backend.window_size();
                let damage = Rectangle::from_size(size);
                let age = backend.buffer_age().unwrap_or(0);

                state.sync_shell_windows();
                state.shell.refresh_clock();
                state.shell.ensure_buffers(size.w, size.h);

                let render_result = (|| -> anyhow::Result<()> {
                    let (renderer, mut framebuffer) = backend.bind()?;
                    let mut elements: Vec<HarmonyRenderElement> = Vec::new();

                    // Elements are given in front-to-back order. The taskbar is
                    // above the launcher/Control Center overlay so it stays
                    // reachable, and the built-in shell is hidden in fullscreen.
                    if state.fullscreen.is_none() {
                        if let Some(buffers) = &state.shell.buffers {
                            elements.push(HarmonyRenderElement::Memory(
                                MemoryRenderBufferRenderElement::from_buffer(
                                    renderer,
                                    (0.0, f64::from(buffers.taskbar_y)),
                                    &buffers.taskbar,
                                    None,
                                    None,
                                    None,
                                    Kind::Unspecified,
                                )?,
                            ));
                            if let Some(overlay) = &buffers.overlay {
                                elements.push(HarmonyRenderElement::Memory(
                                    MemoryRenderBufferRenderElement::from_buffer(
                                        renderer,
                                        (0.0, 0.0),
                                        overlay,
                                        None,
                                        None,
                                        None,
                                        Kind::Unspecified,
                                    )?,
                                ));
                            }
                        }
                    }

                    // External layer-shell clients: Overlay/Top are above
                    // windows, Bottom/Background below them. `layers_on` is
                    // bottom-to-top, so reverse it to get front-to-back order.
                    let layer_map = layer_map_for_output(&render_output);
                    let layer_scale = Scale::from(1.0);
                    for layer in [WlrLayer::Overlay, WlrLayer::Top] {
                        for surface in layer_map.layers_on(layer).rev() {
                            let location = layer_map
                                .layer_geometry(surface)
                                .map(|geometry| {
                                    geometry
                                        .loc
                                        .to_f64()
                                        .to_physical(layer_scale)
                                        .to_i32_round()
                                })
                                .unwrap_or_default();
                            let rendered = AsRenderElements::<GlesRenderer>::render_elements::<
                                WaylandSurfaceRenderElement<GlesRenderer>,
                            >(surface, renderer, location, layer_scale, 1.0);
                            elements.extend(
                                rendered.into_iter().map(HarmonyRenderElement::Layer),
                            );
                        }
                    }

                    let space_elements = space_render_elements::<GlesRenderer, Window, _>(
                        renderer,
                        [&state.space],
                        &render_output,
                        1.0,
                    )?;
                    elements.extend(
                        space_elements
                            .into_iter()
                            .map(HarmonyRenderElement::Space),
                    );

                    for layer in [WlrLayer::Bottom, WlrLayer::Background] {
                        for surface in layer_map.layers_on(layer).rev() {
                            let location = layer_map
                                .layer_geometry(surface)
                                .map(|geometry| {
                                    geometry
                                        .loc
                                        .to_f64()
                                        .to_physical(layer_scale)
                                        .to_i32_round()
                                })
                                .unwrap_or_default();
                            let rendered = AsRenderElements::<GlesRenderer>::render_elements::<
                                WaylandSurfaceRenderElement<GlesRenderer>,
                            >(surface, renderer, location, layer_scale, 1.0);
                            elements.extend(
                                rendered.into_iter().map(HarmonyRenderElement::Layer),
                            );
                        }
                    }
                    drop(layer_map);

                    if let Some(buffers) = &state.shell.buffers {
                        elements.push(HarmonyRenderElement::Memory(
                            MemoryRenderBufferRenderElement::from_buffer(
                                renderer,
                                (0.0, 0.0),
                                &buffers.wallpaper,
                                None,
                                None,
                                None,
                                Kind::Unspecified,
                            )?,
                        ));
                    }

                    if let Some(tracker) = state.damage_tracker.as_mut() {
                        tracker.render_output(
                            renderer,
                            &mut framebuffer,
                            age,
                            &elements,
                            [0.02, 0.02, 0.03, 1.0],
                        )?;
                    }
                    Ok(())
                })();

                if let Err(error) = render_result {
                    error!(%error, "frame render failed");
                } else if let Err(error) = backend.submit(Some(&[damage])) {
                    warn!(%error, "frame submit failed");
                }

                let elapsed = state.start_time.elapsed();
                state.space.elements().for_each(|window| {
                    window.send_frame(
                        &render_output,
                        elapsed,
                        Some(Duration::ZERO),
                        |_, _| Some(render_output.clone()),
                    );
                });
                {
                    let layer_map = layer_map_for_output(&render_output);
                    for layer in layer_map.layers() {
                        layer.send_frame(
                            &render_output,
                            elapsed,
                            Some(Duration::ZERO),
                            |_, _| Some(render_output.clone()),
                        );
                    }
                }

                state.space.refresh();
                state.popups.cleanup();
                state.reap_children();
                let _ = data.display_handle.flush_clients();

                // The winit backend has no public notification from Wayland
                // commits back to the window. Keep a vsync-paced redraw while
                // that backend is active; damage tracking still decides what
                // is painted. Phase 9 replaces this with damage-driven wakes.
                backend.window().request_redraw();
            }
            WinitEvent::CloseRequested => {
                state.loop_signal.stop();
            }
            _ => {}
        }
    })?;

    Ok(())
}
