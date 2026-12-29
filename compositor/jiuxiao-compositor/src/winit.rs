//! Nested winit backend: the only backend enabled in this milestone.

use std::time::Duration;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{
                memory::MemoryRenderBufferRenderElement,
                surface::{
                    render_elements_from_surface_tree, WaylandSurfaceRenderElement,
                    WaylandSurfaceTexture,
                },
                AsRenderElements, Element, Kind,
            },
            gles::{GlesRenderer, GlesTexture},
            utils::draw_render_elements,
            Bind, Frame, Offscreen, Renderer,
        },
        winit::{self, WinitEvent},
    },
    desktop::{
        layer_map_for_output,
        PopupManager,
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        timer::{TimeoutAction, Timer},
        EventLoop,
    },
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::shell::wlr_layer::Layer as WlrLayer,
};
use tracing::{error, info, warn};

use crate::{
    effects::{
        window_radius, GlassCardElement, RenderEffects, RoundedSurfaceElement,
        RoundedTextureElement, WindowRenderElement,
    },
    state::JiuXiaoState,
    CalloopData,
};

smithay::backend::renderer::element::render_elements! {
    /// Front-to-back elements for the JiuXiao output: shell chrome, real
    /// Wayland surfaces, and the built-in wallpaper.
    pub JiuXiaoRenderElement<=GlesRenderer>;
    Layer=WaylandSurfaceRenderElement<GlesRenderer>,
    Window=WindowRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Preview=RoundedTextureElement,
    Glass=GlassCardElement,
}

/// Nested winit backend owning the host window and GLES renderer.
pub type JiuXiaoBackend =
    smithay::backend::winit::WinitGraphicsBackend<GlesRenderer>;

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
    }

    info!(
        socket = %state.socket_name.to_string_lossy(),
        width = mode.size.w,
        height = mode.size.h,
        "JiuXiao compositor is ready"
    );

    let render_output = output.clone();
    // Present one frame synchronously before waiting for the first winit
    // `RedrawRequested`. On Wayland a redraw request made before the toplevel
    // has been configured can be dropped; without an initial commit no frame
    // callback is ever installed and the nested window stays black forever.
    render_frame(&mut data.state, &mut data.display_handle, &mut backend);
    data.backend = Some(backend);

    // Repaint only when something actually changed. Wayland dispatch and
    // input events request a redraw directly; this timer covers the few
    // clock- and time-driven state changes and re-arms itself.
    let timer = Timer::from_duration(Duration::from_millis(100));
    event_loop.handle().insert_source(
        timer,
        |_deadline, _metadata: &mut (), data: &mut CalloopData| {
            let mut changed = data.state.shell.refresh_clock();
            changed |= data.state.shell.reload_config_if_changed();
            changed |= data.state.reload_ime_config(false);
            if data.state.window_preview.hide_at.is_some() {
                let was_open = data.state.shell.snapshot.preview.open;
                data.state.tick_window_preview();
                changed |= was_open && !data.state.shell.snapshot.preview.open;
            }
            if changed {
                if let Some(backend) = data.backend.as_ref() {
                    backend.window().request_redraw();
                }
            }
            // While the hover preview is about to hide, tick at frame rate so
            // its 200 ms grace period stays responsive.
            let interval = if data.state.window_preview.hide_at.is_some() {
                16
            } else {
                100
            };
            TimeoutAction::ToDuration(Duration::from_millis(interval))
        },
    )?;

    let mut applied_cursor = ::winit::window::CursorIcon::Default;
    event_loop.handle().insert_source(winit, move |event, _, data| {
        match event {
            WinitEvent::Resized { size, .. } => {
                let state = &mut data.state;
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
                if let Some(backend) = data.backend.as_ref() {
                    backend.window().request_redraw();
                }
            }
            WinitEvent::Input(event) => {
                data.state.process_input_event(event);
                data.state.refresh_shell_hover();
                // Pointer motion drives hover highlights, preview cards and
                // drag feedback, so every input event is a repaint trigger.
                if let Some(backend) = data.backend.as_ref() {
                    backend.window().request_redraw();
                }
            }
            WinitEvent::Redraw => {
                let Some(backend) = data.backend.as_mut() else {
                    return;
                };
                if data.state.cursor_icon != applied_cursor {
                    backend.window().set_cursor(data.state.cursor_icon);
                    applied_cursor = data.state.cursor_icon;
                }
                render_frame(&mut data.state, &mut data.display_handle, backend);
            }
            WinitEvent::CloseRequested => {
                data.state.loop_signal.stop();
            }
            _ => {}
        }
    })?;

    Ok(())
}

/// Paint the complete nested output and present it to the host compositor.
///
/// This is called once during startup and again for every winit redraw. The
/// initial call is important on Wayland: it commits the first surface buffer
/// and installs the frame callback that drives subsequent redraw events.
fn render_frame(
    state: &mut JiuXiaoState,
    display_handle: &mut smithay::reexports::wayland_server::DisplayHandle,
    backend: &mut smithay::backend::winit::WinitGraphicsBackend<GlesRenderer>,
) {
    let size = backend.window_size();
    let damage = Rectangle::from_size(size);
    // Each repaint is a complete software-friendly frame that submits the
    // whole output as damage. Age 0 is the correct damage-tracker input here.
    let age = 0;

    state.sync_shell_windows();
    state.tick_window_preview();
    state.shell.refresh_clock();
    state.shell.reload_config_if_changed();
    state.sync_system_decorations();
    state.shell.ensure_buffers(size.w, size.h);
    state.sync_task_view(size.w, size.h);

    let Some(render_output) = state.output.clone() else {
        error!("frame render failed: no output");
        return;
    };

    let render_result = (|| -> anyhow::Result<()> {
        let (renderer, mut framebuffer) = backend.bind()?;
        let layer_scale = Scale::from(1.0);

        // Build the scene behind the shell chrome first. Shell surfaces are
        // solid, so no offscreen blur pass is needed (important on GPU-less
        // VMs where a backdrop pass would be pure overhead).
        let mut background_elements: Vec<JiuXiaoRenderElement> = Vec::new();
        background_elements.extend(
            layer_render_elements(
                renderer,
                &render_output,
                &[WlrLayer::Overlay, WlrLayer::Top],
                layer_scale,
            )
            .into_iter()
            .map(JiuXiaoRenderElement::Layer),
        );

        let effects = state
            .effects
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("window effects are not compiled"))?;
        background_elements.extend(window_render_elements(
            state,
            &render_output,
            effects,
            renderer,
            layer_scale,
        ));

        background_elements.extend(
            layer_render_elements(
                renderer,
                &render_output,
                &[WlrLayer::Bottom, WlrLayer::Background],
                layer_scale,
            )
            .into_iter()
            .map(JiuXiaoRenderElement::Layer),
        );

        if let Some(buffers) = &state.shell.buffers {
            background_elements.push(JiuXiaoRenderElement::Memory(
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

        // The window-preview flyout is the only shell surface that needs a
        // live backdrop. Capture the scene behind the shell (layers, windows
        // and wallpaper, but not the taskbar) into one cached-size FBO and
        // reuse it both as the blurred glass source and as the main output
        // background. The extra cost is one full-screen texture blit, paid
        // only while a preview card is visible.
        let preview_active = state.fullscreen.is_none()
            && state
                .shell
                .buffers
                .as_ref()
                .is_some_and(|buffers| {
                    buffers.overlay_kind == Some(jiuxiao_ui::OverlayKind::WindowPreview)
                });
        let preview_snapshot = if preview_active {
            Some(render_preview_snapshot(
                renderer,
                &background_elements,
                size,
            )?)
        } else {
            None
        };

        // Frosted glass behind the launcher: shrink the scene in halving steps
        // (each a smooth 2x2 average), then stretch it back over the output.
        let launcher_active = state.fullscreen.is_none()
            && state.shell.buffers.as_ref().is_some_and(|buffers| {
                buffers.overlay_kind == Some(jiuxiao_ui::OverlayKind::Launcher)
            });
        let launcher_blur = if launcher_active {
            let mut texture = render_preview_snapshot(renderer, &background_elements, size)?;
            let mut current = size;
            for _ in 0..4 {
                let next = Size::from(((current.w / 2).max(1), (current.h / 2).max(1)));
                texture = downsample(renderer, &texture, current, next)?;
                current = next;
            }
            Some((texture, current))
        } else {
            None
        };

        let mut elements: Vec<JiuXiaoRenderElement> = Vec::new();

        // Elements are given in front-to-back order. The complete taskbar
        // (solid background plus foreground) is the topmost layer. Overlays are
        // cropped to the usable band so they cannot cover the taskbar, and
        // windows cannot wash out the bar by overlapping it.
        if state.fullscreen.is_none() {
            if let Some(buffers) = &state.shell.buffers {
                elements.push(JiuXiaoRenderElement::Memory(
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
                elements.push(JiuXiaoRenderElement::Memory(
                    MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        (0.0, f64::from(buffers.taskbar_y)),
                        &buffers.taskbar_tint,
                        None,
                        None,
                        None,
                        Kind::Unspecified,
                    )?,
                ));
                if let Some(overlay) = &buffers.overlay {
                    elements.push(JiuXiaoRenderElement::Memory(
                        MemoryRenderBufferRenderElement::from_buffer(
                            renderer,
                            (0.0, f64::from(buffers.overlay_y)),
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

        if let Some(snapshot) = preview_snapshot {
            let thumbs = state
                .shell
                .buffers
                .as_ref()
                .map(|buffers| buffers.preview_thumbs.clone())
                .unwrap_or_default();
            let preview = &state.shell.snapshot.preview;
            let windows = state.window_preview.windows.clone();
            for thumb in &thumbs {
                let Some(window) = windows.get(thumb.card) else {
                    continue;
                };
                let decoration = window.toplevel().and_then(|toplevel| {
                    state.decorations.get(toplevel.wl_surface())
                });
                elements.extend(thumbnail_elements(
                    renderer,
                    effects,
                    window,
                    thumb,
                    decoration,
                ));
            }
            for thumb in &thumbs {
                if thumb.card_width <= 0 || thumb.card_height <= 0 {
                    continue;
                }
                let hovered = preview.hover_card == Some(thumb.card)
                    && preview.hover_close != Some(thumb.card);
                let dark = state.shell.snapshot.dark;
                // Light: soft white over the blurred scene. Dark: graphite
                // glass. Tint alpha is the fraction mixed over the blur.
                let tint = if dark {
                    [
                        0.16,
                        0.17,
                        0.21,
                        if hovered { 0.74 } else { 0.66 },
                    ]
                } else {
                    [1.0, 1.0, 1.0, if hovered { 0.70 } else { 0.62 }]
                };
                let dst = Rectangle::new(
                    Point::from((thumb.card_x, thumb.card_y)),
                    Size::from((thumb.card_width, thumb.card_height)),
                );
                let src = Rectangle::new(
                    Point::from((f64::from(thumb.card_x), f64::from(thumb.card_y))),
                    Size::from((f64::from(thumb.card_width), f64::from(thumb.card_height))),
                );
                elements.push(JiuXiaoRenderElement::Glass(GlassCardElement::new(
                    snapshot.clone(),
                    src,
                    dst,
                    thumb.card_radius,
                    tint,
                    18.0,
                    if hovered { 0.96 } else { 0.92 },
                    effects.glass_program(),
                )));
            }
            let full_src = Rectangle::new(
                Point::from((0.0, 0.0)),
                Size::from((f64::from(size.w), f64::from(size.h))),
            );
            elements.push(JiuXiaoRenderElement::Preview(
                RoundedTextureElement::new(
                    snapshot,
                    full_src,
                    Rectangle::from_size(size),
                    0.0,
                    1.0,
                    Transform::Normal,
                    effects.corner_program(),
                ),
            ));
        } else if let Some((texture, small)) = launcher_blur {
            elements.push(JiuXiaoRenderElement::Glass(GlassCardElement::new(
                texture,
                Rectangle::from_size(Size::from((f64::from(small.w), f64::from(small.h)))),
                Rectangle::from_size(size),
                0.0,
                [0.08, 0.10, 0.15, 0.22],
                1.5,
                1.0,
                effects.glass_program(),
            )));
        } else {
            elements.extend(background_elements);
        }

        // Task View replaces the desktop scene.
        if let (Some(view), Some(buffers)) = (&state.task_view, &state.shell.buffers) {
            elements = task_view_elements(state, view, buffers, effects, renderer)?;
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
    let _ = display_handle.flush_clients();
}

/// Front to back: taskbar, titles and dim layer, live thumbnails, wallpaper.
fn task_view_elements(
    state: &JiuXiaoState,
    view: &crate::task_view::TaskView,
    buffers: &crate::shell::ShellBuffers,
    effects: &RenderEffects,
    renderer: &mut GlesRenderer,
) -> anyhow::Result<Vec<JiuXiaoRenderElement>> {
    let mut elements = Vec::new();
    for (y, buffer) in [
        (buffers.taskbar_y, &buffers.taskbar),
        (buffers.taskbar_y, &buffers.taskbar_tint),
        (0, &view.buffer),
    ] {
        elements.push(JiuXiaoRenderElement::Memory(
            MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (0.0, f64::from(y)),
                buffer,
                None,
                None,
                None,
                Kind::Unspecified,
            )?,
        ));
    }
    for (index, (window, card)) in view.windows.iter().zip(&view.cards).enumerate() {
        let thumb = jiuxiao_ui::PreviewThumbnail {
            card: index,
            x: card.x,
            y: card.y,
            width: card.width,
            height: card.height,
            radius: jiuxiao_ui::TASK_VIEW_RADIUS,
            card_x: card.x,
            card_y: card.y,
            card_width: card.width,
            card_height: card.height,
            card_radius: jiuxiao_ui::TASK_VIEW_RADIUS,
        };
        let decoration = window
            .toplevel()
            .and_then(|toplevel| state.decorations.get(toplevel.wl_surface()));
        elements.extend(thumbnail_elements(renderer, effects, window, &thumb, decoration));
    }
    elements.push(JiuXiaoRenderElement::Memory(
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
    Ok(elements)
}

/// Render the scene behind the shell into one offscreen texture. The texture
/// is sampled by the preview-card glass shader and then blitted back as the
/// main output background, so the preview costs one extra full-screen blit
/// rather than a second full scene draw.
fn render_preview_snapshot(
    renderer: &mut GlesRenderer,
    elements: &[JiuXiaoRenderElement],
    size: Size<i32, Physical>,
) -> anyhow::Result<GlesTexture> {
    let mut texture = renderer.create_buffer(Fourcc::Abgr8888, Size::from((size.w, size.h)))?;
    {
        let mut target = renderer.bind(&mut texture)?;
        let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
        frame.clear(
            [0.02, 0.02, 0.03, 1.0].into(),
            &[Rectangle::from_size(size)],
        )?;
        draw_render_elements(
            &mut frame,
            Scale::from(1.0),
            elements,
            &[Rectangle::from_size(size)],
        )?;
        let sync = frame.finish()?;
        renderer.wait(&sync)?;
    }
    Ok(texture)
}

/// Draw `source` into a smaller texture with linear filtering.
fn downsample(
    renderer: &mut GlesRenderer,
    source: &GlesTexture,
    from: Size<i32, Physical>,
    to: Size<i32, Physical>,
) -> anyhow::Result<GlesTexture> {
    let mut texture: GlesTexture =
        renderer.create_buffer(Fourcc::Abgr8888, Size::from((to.w, to.h)))?;
    {
        let mut target = renderer.bind(&mut texture)?;
        let mut frame = renderer.render(&mut target, to, Transform::Normal)?;
        let dst = [Rectangle::from_size(to)];
        frame.render_texture_from_to(
            source,
            Rectangle::from_size(Size::from((f64::from(from.w), f64::from(from.h)))),
            dst[0],
            &dst,
            &[],
            Transform::Normal,
            1.0,
            None,
            &[],
        )?;
        let sync = frame.finish()?;
        renderer.wait(&sync)?;
    }
    Ok(texture)
}

/// Build scaled live-thumbnail elements for one preview card. The client's
/// toplevel texture is sampled directly (no CPU readback, no screenshot), and
/// a server-side titlebar buffer is drawn above it when the window uses SSD.
fn thumbnail_elements(
    renderer: &mut GlesRenderer,
    effects: &RenderEffects,
    window: &smithay::desktop::Window,
    thumb: &jiuxiao_ui::PreviewThumbnail,
    decoration: Option<&crate::decorations::SystemDecoration>,
) -> Vec<JiuXiaoRenderElement> {
    let Some(toplevel) = window.toplevel() else {
        return Vec::new();
    };
    let surface = toplevel.wl_surface().clone();
    let surface_elements =
        render_elements_from_surface_tree::<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>(
            renderer,
            &surface,
            (0, 0),
            1.0,
            1.0,
            Kind::Unspecified,
        );
    // The card is shaped from the window geometry, so the content must be too:
    // a single surface of the tree can be larger or smaller than the window.
    let geometry = window.geometry();
    let content_w = geometry.size.w.max(1);
    let content_h = geometry.size.h.max(1);
    let deco_logical = decoration.map(|decoration| decoration.height.max(0)).unwrap_or(0);
    let full_h = content_h.saturating_add(deco_logical);
    if surface_elements.is_empty() || thumb.width <= 0 || thumb.height <= 0 {
        return Vec::new();
    }
    let scale = (thumb.height as f32 / full_h as f32).min(thumb.width as f32 / content_w as f32);
    let target_w = (content_w as f32 * scale).round().max(1.0) as i32;
    let target_h = (content_h as f32 * scale).round().max(1.0) as i32;
    let deco_h = (deco_logical as f32 * scale).round().max(0.0) as i32;
    let total_h = target_h + deco_h;
    let x = thumb.x + (thumb.width - target_w).max(0) / 2;
    let y = thumb.y + (thumb.height - total_h).max(0) / 2;
    let mut elements = Vec::new();

    if deco_h > 0 {
        if let Some(decoration) = decoration {
            if let Ok(element) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (f64::from(x), f64::from(y)),
                &decoration.buffer,
                None,
                // Without a source rectangle smithay crops the buffer to the
                // destination size; name the whole titlebar so it is scaled.
                Some(Rectangle::from_size(
                    (f64::from(decoration.width), f64::from(decoration.height)).into(),
                )),
                Some(Size::from((target_w, deco_h))),
                Kind::Unspecified,
            ) {
                elements.push(JiuXiaoRenderElement::Memory(element));
            }
        }
    }

    let content = Rectangle::<i32, Physical>::new(
        Point::from((x, y + deco_h)),
        Size::from((target_w, target_h)),
    );
    let window_box = Rectangle::<f64, Physical>::new(
        Point::from((f64::from(geometry.loc.x), f64::from(geometry.loc.y))),
        Size::from((f64::from(content_w), f64::from(content_h))),
    );
    // Front to back, like the surface tree itself.
    for layer in &surface_elements {
        let WaylandSurfaceTexture::Texture(texture) = layer.texture() else {
            continue;
        };
        let area = layer.geometry(Scale::from(1.0)).to_f64();
        // Drop what lies outside the window, such as client-drawn shadows.
        let Some(visible) = area.intersection(window_box) else {
            continue;
        };
        if area.size.w <= 0.0 || area.size.h <= 0.0 {
            continue;
        }
        let src = layer.src();
        let (kx, ky) = (src.size.w / area.size.w, src.size.h / area.size.h);
        let cropped = Rectangle::new(
            Point::from((
                src.loc.x + (visible.loc.x - area.loc.x) * kx,
                src.loc.y + (visible.loc.y - area.loc.y) * ky,
            )),
            Size::from((visible.size.w * kx, visible.size.h * ky)),
        );
        let place = |value: f64| (value * f64::from(scale)).round() as i32;
        let left = place(visible.loc.x - window_box.loc.x);
        let top = place(visible.loc.y - window_box.loc.y);
        let right = place(visible.loc.x + visible.size.w - window_box.loc.x);
        let bottom = place(visible.loc.y + visible.size.h - window_box.loc.y);
        let dst = Rectangle::new(
            Point::from((content.loc.x + left, content.loc.y + top)),
            Size::from((right - left, bottom - top)),
        );
        elements.push(JiuXiaoRenderElement::Preview(
            RoundedTextureElement::new(
                texture.clone(),
                cropped,
                dst,
                thumb.radius,
                1.0,
                layer.transform(),
                effects.corner_program(),
            )
            .within(Rectangle::new(
                Point::from((x, y)),
                Size::from((target_w, total_h)),
            )),
        ));
    }
    elements
}

/// Render the mapped windows of an output in front-to-back order.
///
/// Smithay's stock `space_render_elements` draws each client as a rectangle.
/// This compositor-owned path keeps the same stacking and popup placement but
/// wraps each toplevel surface tree in a rounded GLES mask. Popups are
/// intentionally not masked: their client-defined shapes and placement must
/// remain intact.
fn window_render_elements(
    state: &JiuXiaoState,
    output: &Output,
    effects: &RenderEffects,
    renderer: &mut GlesRenderer,
    scale: Scale<f64>,
) -> Vec<JiuXiaoRenderElement> {
    let mut elements = Vec::new();

    // Space stores back-to-front z-order; render elements are front-to-back.
    for window in state.space.elements_for_output(output).rev() {
        let location = state.space.element_location(window).unwrap_or_default();
        let geometry = window.geometry();
        // Surface origin = element origin - window geometry origin. This is
        // exactly what Space uses when it cannot apply compositor effects.
        let logical_window =
            Rectangle::new(location - geometry.loc, geometry.size);
        let window_rect = logical_window.to_physical_precise_round(scale);
        let render_location = window_rect.loc;

        let Some(toplevel) = window.toplevel() else {
            // XWayland is not enabled in this milestone. Keep any future
            // non-xdg window visible with stock rectangular rendering.
            let stock =
                AsRenderElements::<GlesRenderer>::render_elements::<
                    WaylandSurfaceRenderElement<GlesRenderer>,
                >(window, renderer, render_location, scale, 1.0);
            elements.extend(stock.into_iter().map(|element| {
                JiuXiaoRenderElement::Window(WindowRenderElement::Surface(element))
            }));
            continue;
        };
        let surface = toplevel.wl_surface();
        let toplevel_state = toplevel.current_state();
        let decoration = state
            .decorations
            .get(surface)
            .filter(|decoration| decoration.height > 0 && state.fullscreen.as_ref() != Some(window));
        let titlebar_logical = decoration.map_or(0, |decoration| decoration.height);
        let titlebar_physical =
            (titlebar_logical as f64 * scale.y).round() as i32;
        // The shader rectangle spans from the titlebar top to the client
        // bottom. That rounds the titlebar's top corners (drawn by the cached
        // strip) and the client's bottom corners while keeping the seam
        // between titlebar and content square.
        let full_window_rect = Rectangle::new(
            Point::from((
                window_rect.loc.x,
                window_rect.loc.y - titlebar_physical,
            )),
            Size::from((
                window_rect.size.w,
                window_rect.size.h + titlebar_physical,
            )),
        );
        let full_logical = Rectangle::new(
            Point::from((
                logical_window.loc.x,
                logical_window.loc.y - titlebar_logical,
            )),
            Size::from((
                logical_window.size.w,
                logical_window.size.h + titlebar_logical,
            )),
        );
        // Geometry fallback for clients that have not yet updated their
        // reported state: a window covering the exact usable work area is
        // maximized in practice and must not get rounded corners.
        let fills_work_area = state
            .usable_geometry()
            .is_some_and(|area| full_logical == area);
        let radius = window_radius(
            state.fullscreen.as_ref() == Some(window)
                || fills_work_area
                || toplevel_state
                    .states
                    .contains(xdg_toplevel::State::Maximized)
                || toplevel_state
                    .states
                    .contains(xdg_toplevel::State::Fullscreen),
        );
        // Popups belong to the window and are stacked above its surface.
        for (popup, popup_offset) in PopupManager::popups_for_surface(surface) {
            let offset = (geometry.loc + popup_offset - popup.geometry().loc)
                .to_physical_precise_round(scale);
            let popup_elements =
                render_elements_from_surface_tree::<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>(
                    renderer,
                    popup.wl_surface(),
                    render_location + offset,
                    scale,
                    1.0,
                    Kind::Unspecified,
                );
            elements.extend(popup_elements.into_iter().map(|element| {
                JiuXiaoRenderElement::Window(WindowRenderElement::Surface(element))
            }));
        }

        // Draw the cached SSD titlebar between popups (front) and the client
        // surface (behind, no overlap with the strip itself).
        if let Some(decoration) = decoration {
            if let Ok(element) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (
                    full_window_rect.loc.x as f64,
                    full_window_rect.loc.y as f64,
                ),
                &decoration.buffer,
                None,
                None,
                None,
                Kind::Unspecified,
            ) {
                elements.push(JiuXiaoRenderElement::Memory(element));
            }
        }

        let surface_elements =
            render_elements_from_surface_tree::<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>(
                renderer,
                surface,
                render_location,
                scale,
                1.0,
                Kind::Unspecified,
            );
        for element in surface_elements {
            let clipped = radius > 0.0
                && element.transform() == Transform::Normal
                && matches!(element.texture(), WaylandSurfaceTexture::Texture(_));
            let element = if clipped {
                WindowRenderElement::Rounded(RoundedSurfaceElement::new(
                    element,
                    effects.corner_program(),
                    full_window_rect,
                    radius * scale.x as f32,
                ))
            } else {
                WindowRenderElement::Surface(element)
            };
            elements.push(JiuXiaoRenderElement::Window(element));
        }

    }

    elements
}

/// Render one or more layer-shell groups for an output.
///
/// The LayerMap guard is deliberately confined to this function so callers do
/// not hold the map lock across other rendering work.
fn layer_render_elements(
    renderer: &mut GlesRenderer,
    output: &smithay::output::Output,
    layers: &[WlrLayer],
    scale: Scale<f64>,
) -> Vec<WaylandSurfaceRenderElement<GlesRenderer>> {
    let layer_map = layer_map_for_output(output);
    let mut elements = Vec::new();
    for layer in layers {
        // `layers_on` is bottom-to-top; render elements are front-to-back.
        for surface in layer_map.layers_on(*layer).rev() {
            let location = layer_map
                .layer_geometry(surface)
                .map(|geometry| {
                    geometry
                        .loc
                        .to_f64()
                        .to_physical(scale)
                        .to_i32_round()
                })
                .unwrap_or_default();
            elements.extend(AsRenderElements::<GlesRenderer>::render_elements::<
                WaylandSurfaceRenderElement<GlesRenderer>,
            >(surface, renderer, location, scale, 1.0));
        }
    }
    elements
}
