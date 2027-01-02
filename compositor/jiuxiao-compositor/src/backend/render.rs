//! Shared scene construction and GLES drawing for both compositor backends.
//!
//! `jiuxiao-ui` renders into Skia pixmaps. Every pixmap is copied into a cached
//! Smithay `GlesTexture`; `MemoryRenderBuffer` is used only under the explicit
//! `JIUXIAO_RENDERER=software` policy. This module turns those surfaces, real Wayland
//! surface trees and compositor effects into one front-to-back element list.
//! The winit and DRM backends differ only in their render target.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::CStr,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use jiuxiao_gpu::RenderPolicy;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                texture::{TextureBuffer, TextureRenderElement},
                surface::{
                    render_elements_from_surface_tree, WaylandSurfaceRenderElement,
                    WaylandSurfaceTexture,
                },
                AsRenderElements, Element, Kind,
            },
            gles::{ffi, GlesRenderer, GlesTexture},
            utils::draw_render_elements,
            Bind, Frame, Offscreen, Renderer,
        },
        winit::WinitGraphicsBackend,
    },
    desktop::{layer_map_for_output, PopupManager},
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Logical, Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::shell::wlr_layer::Layer as WlrLayer,
};
use tracing::{error, info, warn};

use crate::{
    effects::{
        window_radius, GlassCardElement, RenderEffects, RoundedSurfaceElement,
        RoundedTextureElement, WindowRenderElement,
    },
    state::JiuXiaoState,
};

smithay::backend::renderer::element::render_elements! {
    /// Front-to-back elements for the JiuXiao output: shell chrome, real
    /// Wayland surfaces, and the built-in wallpaper.
    pub JiuXiaoRenderElement<=GlesRenderer>;
    Layer=WaylandSurfaceRenderElement<GlesRenderer>,
    Window=WindowRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Texture=TextureRenderElement<GlesTexture>,
    Preview=RoundedTextureElement,
    Glass=GlassCardElement,
}

/// GPU textures for compositor shell pixmaps, keyed by the pixmap's
/// `(cache_id, revision)`. An unchanged shell surface is uploaded once and
/// reused across scene builds; any redraw bumps the revision and produces a
/// fresh texture. Textures for surfaces that are no longer drawn age out.
#[derive(Default)]
pub(crate) struct ShellTextureCache {
    entries: HashMap<(u64, u64), CachedShellTexture>,
    frame: u64,
    /// Offscreen targets of the backdrop blur, reused between frames. Slot 0
    /// is the scene snapshot, later slots the downsample chain.
    blur: Vec<Option<(Size<i32, Physical>, GlesTexture)>>,
    blur_used: u64,
}

struct CachedShellTexture {
    texture: GlesTexture,
    last_used: u64,
}

impl ShellTextureCache {
    /// Drop every texture. Called when the renderer's GL context is recreated,
    /// because textures from the old context must never be sampled again.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.blur.clear();
    }

    /// The blur target of `slot`, allocated only when missing or resized.
    fn blur_target(
        &mut self,
        renderer: &mut GlesRenderer,
        slot: usize,
        size: Size<i32, Physical>,
    ) -> anyhow::Result<GlesTexture> {
        self.blur_used = self.frame;
        if self.blur.len() <= slot {
            self.blur.resize_with(slot + 1, || None);
        }
        if let Some((cached, texture)) = &self.blur[slot] {
            if *cached == size {
                return Ok(texture.clone());
            }
        }
        let texture: GlesTexture =
            renderer.create_buffer(Fourcc::Abgr8888, Size::from((size.w, size.h)))?;
        self.blur[slot] = Some((size, texture.clone()));
        Ok(texture)
    }

    /// Start a scene build: advance the frame clock and drop textures that
    /// have not been sampled for a while (closed windows, replaced pixmaps).
    fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        let frame = self.frame;
        self.entries
            .retain(|_, entry| frame.wrapping_sub(entry.last_used) < 120);
        if frame.wrapping_sub(self.blur_used) >= 120 {
            self.blur.clear();
        }
    }

    fn texture(
        &mut self,
        renderer: &mut GlesRenderer,
        pixmap: &jiuxiao_gfx::Pixmap,
    ) -> anyhow::Result<GlesTexture> {
        let key = (pixmap.cache_id(), pixmap.revision());
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = self.frame;
            return Ok(entry.texture.clone());
        }
        // A new revision of the same pixmap makes the older texture unreachable.
        self.entries.retain(|(id, _), _| *id != key.0);
        let texture = pixmap_texture(renderer, pixmap)?;
        self.entries.insert(
            key,
            CachedShellTexture {
                texture: texture.clone(),
                last_used: self.frame,
            },
        );
        Ok(texture)
    }
}

/// Submit a shell pixmap as a Smithay `TextureRenderElement`, reusing the GL
/// texture cached for the pixmap's current `(cache_id, revision)`. A failed
/// GPU upload is an error unless software rendering was explicitly allowed.
pub(crate) fn shell_element_cached(
    cache: &mut ShellTextureCache,
    renderer: &mut GlesRenderer,
    pixmap: &jiuxiao_gfx::Pixmap,
    location: (f64, f64),
) -> anyhow::Result<JiuXiaoRenderElement> {
    shell_element_sized_cached(cache, renderer, pixmap, location, None, None)
}

/// Like [`shell_element_cached`], but with an optional source crop and
/// destination size (used for scaled titlebars inside Task View thumbnails).
pub(crate) fn shell_element_sized_cached(
    cache: &mut ShellTextureCache,
    renderer: &mut GlesRenderer,
    pixmap: &jiuxiao_gfx::Pixmap,
    location: (f64, f64),
    src: Option<Rectangle<f64, Logical>>,
    size: Option<Size<i32, Logical>>,
) -> anyhow::Result<JiuXiaoRenderElement> {
    // Raster art (decoded images, icons) takes the same path: Skia uploads it
    // once and the cached texture is reused, instead of a re-upload per frame.
    let uploaded = if jiuxiao_gfx::gpu_available() {
        cache.texture(renderer, pixmap)
    } else {
        Err(anyhow::anyhow!("the Skia GPU context is not installed"))
    };
    match uploaded {
        Ok(texture) => return Ok(textured_shell_element(renderer, texture, location, src, size)),
        Err(error) if RenderPolicy::current() == RenderPolicy::Gpu => return Err(error),
        Err(error) => {
            if MEMORY_UPLOADS.fetch_add(1, Ordering::Relaxed) == 0 {
                warn!(%error, "uploading shell surfaces through CPU memory (software policy)");
            }
        }
    }
    memory_shell_element(renderer, pixmap, location, src, size)
}

fn textured_shell_element(
    renderer: &mut GlesRenderer,
    texture: GlesTexture,
    location: (f64, f64),
    src: Option<Rectangle<f64, Logical>>,
    size: Option<Size<i32, Logical>>,
) -> JiuXiaoRenderElement {
    // Skia renders into the FBO with the OpenGL bottom-left origin,
    // while Smithay samples shell textures with a top-left origin.
    // Account for that here (the app blit to framebuffer 0 does not
    // go through Smithay and uses the native GL orientation).
    let buffer = TextureBuffer::from_texture(renderer, texture, 1, Transform::Flipped180, None);
    let element =
        TextureRenderElement::from_texture_buffer(location, &buffer, None, src, size, Kind::Unspecified);
    JiuXiaoRenderElement::Texture(element)
}

fn memory_shell_element(
    renderer: &mut GlesRenderer,
    pixmap: &jiuxiao_gfx::Pixmap,
    location: (f64, f64),
    src: Option<Rectangle<f64, Logical>>,
    size: Option<Size<i32, Logical>>,
) -> anyhow::Result<JiuXiaoRenderElement> {
    let buffer = MemoryRenderBuffer::from_slice(
        pixmap.data(),
        Fourcc::Abgr8888,
        (pixmap.width() as i32, pixmap.height() as i32),
        1,
        Transform::Normal,
        None,
    );
    Ok(JiuXiaoRenderElement::Memory(
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location,
            &buffer,
            None,
            src,
            size,
            Kind::Unspecified,
        )?,
    ))
}

fn pixmap_texture(
    renderer: &mut GlesRenderer,
    pixmap: &jiuxiao_gfx::Pixmap,
) -> anyhow::Result<GlesTexture> {
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    if width <= 0 || height <= 0 {
        anyhow::bail!("empty shell pixmap");
    }
    let texture: GlesTexture =
        renderer.create_buffer(Fourcc::Abgr8888, Size::from((width, height)))?;
    let texture_id = texture.tex_id();
    let mut fbo: ffi::types::GLuint = 0;
    let mut previous: ffi::types::GLint = 0;
    renderer.with_context(|gl| unsafe {
        gl.GetIntegerv(ffi::FRAMEBUFFER_BINDING, &mut previous);
        gl.GenFramebuffers(1, &mut fbo);
        gl.BindFramebuffer(ffi::FRAMEBUFFER, fbo);
        gl.FramebufferTexture2D(
            ffi::FRAMEBUFFER,
            ffi::COLOR_ATTACHMENT0,
            ffi::TEXTURE_2D,
            texture_id,
            0,
        );
    })?;
    let rendered = pixmap.present_to_framebuffer(width, height, fbo);
    jiuxiao_gfx::gpu_flush();
    renderer.with_context(|gl| unsafe {
        gl.BindFramebuffer(ffi::FRAMEBUFFER, previous as u32);
        gl.DeleteFramebuffers(1, &fbo);
    })?;
    if !rendered {
        anyhow::bail!("Skia could not draw the shell pixmap into a GL texture");
    }
    Ok(texture)
}

/// Update shell state, window decorations and UI buffers before building a
/// frame. `size` is the physical output size.
pub fn prepare_frame(state: &mut JiuXiaoState, size: Size<i32, Physical>) {
    // The previous frame was drawn by Smithay's GLES renderer on the same
    // context that Skia uses. Re-sync Skia's cached GL state before it draws.
    jiuxiao_gfx::reset_gpu_context();
    state.desktop.set_dark(state.shell.snapshot.dark);
    state.desktop.flush();
    state.sync_shell_windows();
    state.tick_window_preview();
    state.shell.refresh_clock();
    state.shell.reload_config_if_changed();
    state.sync_system_decorations();
    state.shell.ensure_buffers(size.w, size.h);
    // Icon sync must not depend on pointer input: a fresh DRM session has to
    // show the desktop folder before the first mouse move.
    state.sync_desktop();
    state.sync_task_view(size.w, size.h);
    // The pointer shape follows the drag, including when only Ctrl changes.
    if let Some(feedback) = state.drag_feedback() {
        state.cursor_icon = feedback.cursor;
    }
}

static MEMORY_UPLOADS: AtomicU64 = AtomicU64::new(0);
static GPU_REBUILDS: AtomicU64 = AtomicU64::new(0);

/// What the compositor's GL context reported when it was created.
#[derive(Clone)]
struct BackendInfo {
    backend: &'static str,
    vendor: String,
    renderer: String,
    version: String,
    software: bool,
    skia_gpu: bool,
    nested_draw: &'static str,
}

thread_local! {
    static BACKEND_INFO: RefCell<Option<BackendInfo>> = const { RefCell::new(None) };
    static LAST_REPORT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn gl_string(renderer: &mut GlesRenderer, name: ffi::types::GLenum) -> String {
    renderer
        .with_context(|gl| unsafe {
            let ptr = gl.GetString(name);
            if ptr.is_null() {
                return String::new();
            }
            CStr::from_ptr(ptr.cast()).to_string_lossy().into_owned()
        })
        .unwrap_or_default()
}

/// Verify the context behind `renderer` against the render policy and install
/// Skia on it. Returns whether it is a software rasterizer.
pub fn init_gpu(renderer: &mut GlesRenderer, backend: &'static str) -> Result<bool, String> {
    let vendor = gl_string(renderer, ffi::VENDOR);
    let name = gl_string(renderer, ffi::RENDERER);
    let version = gl_string(renderer, ffi::VERSION);
    let policy = RenderPolicy::current();
    policy.check(&name)?;
    let software = jiuxiao_gpu::is_software_renderer(&name);
    // `with_context` leaves the context current, which Skia requires.
    renderer
        .with_context(|_| {})
        .map_err(|error| format!("could not make the GL context current: {error}"))?;
    let skia_gpu = match jiuxiao_gpu::install_skia_default() {
        Ok(()) => true,
        Err(error) if policy == RenderPolicy::Gpu => {
            return Err(format!("Skia GPU initialization failed: {error}"));
        }
        Err(error) => {
            warn!(%error, "Skia GPU unavailable; shell surfaces are rasterized on the CPU");
            false
        }
    };
    let nested_draw = jiuxiao_gfx::nested_draw_self_test(|| {
        // Disturb the shared context the way another GL user would.
        let _ = renderer.with_context(|gl| unsafe {
            gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
            gl.BindBuffer(ffi::ELEMENT_ARRAY_BUFFER, 0);
            gl.BindTexture(ffi::TEXTURE_2D, 0);
            gl.BindFramebuffer(ffi::FRAMEBUFFER, 0);
            gl.UseProgram(0);
        });
    });
    let nested_draw = match nested_draw {
        Some(true) => "ok",
        Some(false) => {
            warn!("GPU-to-GPU pixmap drawing self-test failed");
            "failed"
        }
        None => "not run",
    };
    info!(
        nested_draw,
        backend,
        policy = policy.name(),
        %vendor,
        renderer = %name,
        %version,
        software,
        skia_gpu,
        "rendering backend verified"
    );
    if software {
        warn!("software GL renderer in use; multi-pass backdrop blur disabled");
    }
    BACKEND_INFO.with(|info| {
        *info.borrow_mut() = Some(BackendInfo {
            backend,
            vendor,
            renderer: name,
            version,
            software,
            skia_gpu,
            nested_draw,
        });
    });
    refresh_diagnostics();
    Ok(software)
}

/// Install Skia for this frame if needed; fatal for the frame under `gpu`.
pub fn ensure_skia() -> anyhow::Result<()> {
    match jiuxiao_gpu::install_skia_default() {
        Err(error) if RenderPolicy::current() == RenderPolicy::Gpu => {
            Err(anyhow::anyhow!("Skia GPU context: {error}"))
        }
        _ => Ok(()),
    }
}

/// File read by `jiuxiao-compositor --gpu-info`.
pub fn diagnostics_path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join("jiuxiao-renderer.txt"))
}

/// Rewrite the diagnostics file when the backend or a counter changed.
pub fn refresh_diagnostics() {
    let Some(info) = BACKEND_INFO.with(|info| info.borrow().clone()) else {
        return;
    };
    let stats = jiuxiao_gfx::surface_stats();
    let report = format!(
        "pid={}\nbackend={}\npolicy={}\ngl_vendor={}\ngl_renderer={}\ngl_version={}\nsoftware_gl={}\nskia_gpu={}\ncpu_memory_uploads={}\ngpu_readbacks={}\ngpu_alloc_failures={}\ngpu_rebuilds={}\nnested_draw={}\n",
        std::process::id(),
        info.backend,
        RenderPolicy::current().name(),
        info.vendor,
        info.renderer,
        info.version,
        info.software,
        info.skia_gpu,
        MEMORY_UPLOADS.load(Ordering::Relaxed),
        stats.readbacks,
        stats.alloc_failures,
        GPU_REBUILDS.load(Ordering::Relaxed),
        info.nested_draw,
    );
    LAST_REPORT.with(|last| {
        let mut last = last.borrow_mut();
        if *last == report {
            return;
        }
        if let Some(path) = diagnostics_path() {
            if let Err(error) = std::fs::write(&path, &report) {
                warn!(%error, path = %path.display(), "could not write GPU diagnostics");
            }
        }
        *last = report;
    });
}

pub fn count_gpu_rebuild() {
    GPU_REBUILDS.fetch_add(1, Ordering::Relaxed);
}

/// Drop everything that belongs to the current GL context, while it is still
/// current. The next scene build recreates the surfaces on the new context.
pub fn release_gpu_resources(state: &mut JiuXiaoState) {
    state.shell_textures.clear();
    state.shell.buffers = None;
    state.shell.popups.clear();
    state.desktop.reset_gpu_resources();
    state.decorations.clear();
    state.task_view = None;
    if let Some(lock) = state.lock.as_mut() {
        lock.reset_gpu_resources();
    }
    jiuxiao_gfx::remove_gpu_context();
}

/// Block until every queued GL command has completed on the GPU/CPU rasterizer.
///
/// On Mesa's software renderers (`llvmpipe`, `softpipe`) rasterization is
/// performed by worker threads. A frame must not be handed to DRM scan-out
/// until those workers have written every tile, otherwise the display can
/// sample incomplete (black) memory. `glFinish` waits for both the command
/// queue and all rasterizer threads, unlike `glFlush`, which only submits the
/// commands. On hardware GL this stall is unnecessary because page flip
/// fencing handles synchronization, so callers use it only for software GL.
pub fn finish_software_frame(renderer: &mut GlesRenderer) {
    if let Err(error) = renderer.with_context(|gl| unsafe {
        gl.Finish();
    }) {
        warn!(%error, "glFinish failed after a software GL frame");
    }
}

/// Complete one client frame: notify frame callbacks, refresh the desktop and
/// flush protocol replies. Shared by the winit and DRM present paths.
pub fn finish_frame(
    state: &mut JiuXiaoState,
    display_handle: &mut smithay::reexports::wayland_server::DisplayHandle,
    render_output: &Output,
) {
    let elapsed = state.start_time.elapsed();
    state.space.elements().for_each(|window| {
        window.send_frame(render_output, elapsed, Some(Duration::ZERO), |_, _| {
            Some(render_output.clone())
        });
    });
    {
        let layer_map = layer_map_for_output(render_output);
        for layer in layer_map.layers() {
            layer.send_frame(render_output, elapsed, Some(Duration::ZERO), |_, _| {
                Some(render_output.clone())
            });
        }
    }

    state.send_cursor_frames(render_output, elapsed);
    state.space.refresh();
    state.popups.cleanup();
    state.reap_children();
    let _ = display_handle.flush_clients();
}

/// Build the complete front-to-back scene for one output.
///
/// Shell pixmaps enter through `shell_element_cached` /
/// `shell_element_sized_cached`: GPU Skia pixmaps reuse the `GlesTexture`
/// cached for their `(cache_id, revision)` (a fresh one is blitted on a miss
/// or when the pixmap was redrawn) and are wrapped as `TextureRenderElement`
/// with the `Flipped180` orientation correction; CPU fallback pixmaps become
/// `MemoryRenderBuffer`s. Real Wayland surfaces and compositor effects are
/// converted to elements alongside them.
pub fn build_scene(
    state: &mut JiuXiaoState,
    render_output: &Output,
    renderer: &mut GlesRenderer,
    size: Size<i32, Physical>,
) -> anyhow::Result<Vec<JiuXiaoRenderElement>> {
    let mut textures = std::mem::take(&mut state.shell_textures);
    textures.begin_frame();
    let result = build_scene_inner(state, &mut textures, render_output, renderer, size);
    state.shell_textures = textures;
    result
}

fn build_scene_inner(
    state: &mut JiuXiaoState,
    textures: &mut ShellTextureCache,
    render_output: &Output,
    renderer: &mut GlesRenderer,
    size: Size<i32, Physical>,
) -> anyhow::Result<Vec<JiuXiaoRenderElement>> {
    let layer_scale = Scale::from(1.0);

    // Blanked: draw nothing, leaving the clear colour.
    if state.screen_off {
        return Ok(Vec::new());
    }

    // Locked: nothing but the wallpaper and the lock screen is ever drawn.
    if let Some(lock) = state.lock.as_mut() {
        lock.prepare(size.w, size.h);
        let mut elements = Vec::new();
        // The element list is front-to-back: the lock overlay must come
        // before the wallpaper, otherwise the opaque wallpaper hides it.
        if let Some(pixmap) = lock.buffer.as_ref() {
            elements.push(shell_element_cached(textures, renderer, pixmap, (0.0, 0.0))?);
        }
        if let Some(buffers) = state.shell.buffers.as_ref() {
            elements.push(shell_element_cached(
                textures,
                renderer,
                &buffers.wallpaper,
                (0.0, 0.0),
            )?);
        }
        return Ok(elements);
    }

    // Build the scene behind the shell chrome first. Shell surfaces are solid,
    // so no offscreen blur pass is needed (important on GPU-less VMs where a
    // backdrop pass would be pure overhead).
    let mut background_elements: Vec<JiuXiaoRenderElement> = Vec::new();
    background_elements.extend(
        layer_render_elements(
            renderer,
            render_output,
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
        render_output,
        effects,
        textures,
        renderer,
        layer_scale,
    ));

    background_elements.extend(
        layer_render_elements(
            renderer,
            render_output,
            &[WlrLayer::Bottom, WlrLayer::Background],
            layer_scale,
        )
        .into_iter()
        .map(JiuXiaoRenderElement::Layer),
    );

    if let Some(pixmap) = &state.desktop.buffer {
        background_elements.push(shell_element_cached(textures, renderer, pixmap, (0.0, 0.0))?);
    }
    if let Some(buffers) = &state.shell.buffers {
        background_elements.push(shell_element_cached(
            textures,
            renderer,
            &buffers.wallpaper,
            (0.0, 0.0),
        )?);
    }

    // The window-preview flyout is the only shell surface that needs a
    // live backdrop. Capture the scene behind the shell (layers, windows
    // and wallpaper, but not the taskbar) into one cached-size FBO and
    // reuse it both as the blurred glass source and as the main output
    // background. The extra cost is one full-screen texture blit, paid
    // only while a preview card is visible.
    let preview_active = state.fullscreen.is_none()
        && state.shell.buffers.as_ref().is_some_and(|buffers| {
            buffers.overlay_kind == Some(jiuxiao_ui::OverlayKind::WindowPreview)
        });
    let preview_snapshot = if preview_active {
        let target = textures.blur_target(renderer, 0, size)?;
        Some(render_preview_snapshot(
            renderer,
            target,
            &background_elements,
            size,
        )?)
    } else {
        None
    };

    // Frosted glass behind the launcher: shrink the scene in halving steps
    // (each a smooth 2x2 average), then stretch it back over the output.
    let launcher_active =
        state.fullscreen.is_none()
            && state.shell.buffers.as_ref().is_some_and(|buffers| {
                buffers.overlay_kind == Some(jiuxiao_ui::OverlayKind::Launcher)
            });
    // Software GL (llvmpipe/softpipe/swrast) cannot afford the multi-pass
    // downsample chain within a 16.6 ms frame. The launcher panel's own
    // translucent fill then acts as the single-pass frosted tint.
    let launcher_blur = if launcher_active && !state.software_gl {
        let target = textures.blur_target(renderer, 0, size)?;
        let mut texture = render_preview_snapshot(renderer, target, &background_elements, size)?;
        let mut current = size;
        for slot in 1..=4 {
            let next = Size::from(((current.w / 2).max(1), (current.h / 2).max(1)));
            let target = textures.blur_target(renderer, slot, next)?;
            texture = downsample(renderer, target, &texture, current, next)?;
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
            let taskbar_y = f64::from(buffers.taskbar_y);
            elements.push(shell_element_cached(
                textures,
                renderer,
                &buffers.taskbar,
                (0.0, taskbar_y),
            )?);
            elements.push(shell_element_cached(
                textures,
                renderer,
                &buffers.taskbar_tint,
                (0.0, taskbar_y),
            )?);
            if let Some(overlay) = &buffers.overlay {
                elements.push(shell_element_cached(
                    textures,
                    renderer,
                    overlay,
                    (0.0, f64::from(buffers.overlay_y)),
                )?);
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
            let decoration = window
                .toplevel()
                .and_then(|toplevel| state.decorations.get(toplevel.wl_surface()));
            elements.extend(thumbnail_elements(
                textures, renderer, effects, window, thumb, decoration,
            ));
        }
        for thumb in &thumbs {
            if thumb.card_width <= 0 || thumb.card_height <= 0 {
                continue;
            }
            let hovered =
                preview.hover_card == Some(thumb.card) && preview.hover_close != Some(thumb.card);
            let dark = state.shell.snapshot.dark;
            // Light: soft white over the blurred scene. Dark: graphite
            // glass. Tint alpha is the fraction mixed over the blur.
            let tint = if dark {
                [0.16, 0.17, 0.21, if hovered { 0.74 } else { 0.66 }]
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
        elements.push(JiuXiaoRenderElement::Preview(RoundedTextureElement::new(
            snapshot,
            full_src,
            Rectangle::from_size(size),
            0.0,
            1.0,
            Transform::Normal,
            effects.corner_program(),
        )));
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
        elements = task_view_elements(textures, state, view, buffers, effects, renderer)?;
    }

    // Notification popups sit above windows and below drag feedback.
    for (index, x, y) in state.popup_places() {
        if let Some(popup) = state.shell.popups.get(index) {
            elements.insert(0, shell_element_cached(textures, renderer, &popup.pixmap, (x, y))?);
        }
    }

    // The drag icon, then the label above it.
    // A drag image is always the original of what was grabbed: the app's own
    // icon when it gives one, the desktop icon for desktop drags.
    if let (Some(icon), Some(pointer)) = (&state.dnd_icon, state.seat.get_pointer()) {
        let origin = state.space.output_geometry(render_output).map(|g| g.loc.to_f64()).unwrap_or_default();
        let mut location = pointer.current_location() - origin;
        // The File Manager's image is one desktop-sized cell; hold it alike.
        if state.client_drag.as_ref().is_some_and(|drag| drag.own) {
            location.x -= 48.0;
            location.y -= 40.0;
        }
        let location = location.to_physical(layer_scale).to_i32_round();
        let ghost: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                renderer, icon, location, layer_scale, 0.6,
                smithay::backend::renderer::element::Kind::Unspecified,
            );
        elements.splice(0..0, ghost.into_iter().map(JiuXiaoRenderElement::Layer));
    }

    // Drag feedback for desktop icons and files dragged out of apps.
    if let (Some(feedback), Some(pointer)) = (state.drag_feedback(), state.seat.get_pointer()) {
        let pos = pointer.current_location();
        let at = (pos.x - 48.0, pos.y - 40.0);
        // Only when the source brought no image of its own.
        if state.dnd_icon.is_none() {
            let files = state.drag_files();
            if let Some(pixmap) = state.desktop.drag_ghost(&files) {
                elements.insert(0, shell_element_cached(textures, renderer, pixmap, at)?);
            }
        }
        if let Some((pixmap, label)) = state.desktop.drag_label(&feedback.hint) {
            let screen = (f64::from(size.w), f64::from(size.h));
            let at = crate::dnd::label_position((pos.x, pos.y), label, screen);
            elements.insert(0, shell_element_cached(textures, renderer, pixmap, at)?);
        }
    }

    // The context menu is always the topmost layer.
    if let Some(pixmap) = &state.desktop.menu_buffer {
        elements.insert(0, shell_element_cached(textures, renderer, pixmap, (0.0, 0.0))?);
    }

    Ok(elements)
}

/// Consecutive failed frames before the GPU stack is rebuilt or abandoned.
pub const MAX_RENDER_FAILURES: u32 = 3;

/// Paint the complete nested output and present it to the host compositor.
///
/// This is called once during startup and again for every winit redraw. The
/// initial call is important on Wayland: it commits the first surface buffer
/// and installs the frame callback that drives subsequent redraw events.
pub fn render_winit_frame(
    state: &mut JiuXiaoState,
    display_handle: &mut smithay::reexports::wayland_server::DisplayHandle,
    backend: &mut WinitGraphicsBackend<GlesRenderer>,
) {
    let size = backend.window_size();
    let damage = Rectangle::from_size(size);
    // Each repaint is a complete software-friendly frame that submits the
    // whole output as damage. Age 0 is the correct damage-tracker input here.
    let age = 0;

    let Some(render_output) = state.output.clone() else {
        error!("frame render failed: no output");
        return;
    };

    let render_result = (|| -> anyhow::Result<()> {
        let (renderer, mut framebuffer) = backend.bind()?;
        ensure_skia()?;
        prepare_frame(state, size);
        let mut elements = build_scene(state, &render_output, renderer, size)?;
        // Nested: the host draws named shapes; client surfaces are drawn here.
        if let (CursorImageStatus::Surface(surface), Some(pointer), false) = (
            state.effective_cursor(),
            state.seat.get_pointer(),
            state.screen_off,
        ) {
            let origin = state
                .space
                .output_geometry(&render_output)
                .map(|geometry| geometry.loc.to_f64())
                .unwrap_or_default();
            let position = pointer.current_location() - origin;
            elements.splice(0..0, crate::cursor::surface_elements(renderer, &surface, position));
        }
        if let Some(tracker) = state.damage_tracker.as_mut() {
            tracker.render_output(
                renderer,
                &mut framebuffer,
                age,
                &elements,
                if state.screen_off { [0.0, 0.0, 0.0, 1.0] } else { [0.02, 0.02, 0.03, 1.0] },
            )?;
        }
        if state.software_gl {
            finish_software_frame(renderer);
            // `finish_software_frame` leaves the context current without the
            // window surface, which makes the following buffer swap fail with
            // EGL_BAD_SURFACE. Make the surface current again.
            let mut frame = renderer.render(&mut framebuffer, size, Transform::Normal)?;
            let _ = frame.finish()?;
        }
        Ok(())
    })();

    let presented = render_result.and_then(|()| {
        backend
            .submit(Some(&[damage]))
            .map_err(|error| anyhow::anyhow!("frame submit failed: {error}"))
    });
    match presented {
        Ok(()) => state.render_failures = 0,
        Err(error) => {
            error!(%error, "frame render failed");
            state.render_failures += 1;
            if state.render_failures >= MAX_RENDER_FAILURES {
                // The nested host window owns the context; it cannot be
                // rebuilt in place.
                state.fail_gpu(format!("GPU rendering keeps failing: {error}"));
            } else {
                backend.window().request_redraw();
            }
        }
    }

    finish_frame(state, display_handle, &render_output);
}

/// Front to back: taskbar, titles and dim layer, live thumbnails, wallpaper.
fn task_view_elements(
    textures: &mut ShellTextureCache,
    state: &JiuXiaoState,
    view: &crate::task_view::TaskView,
    buffers: &crate::shell::ShellBuffers,
    effects: &RenderEffects,
    renderer: &mut GlesRenderer,
) -> anyhow::Result<Vec<JiuXiaoRenderElement>> {
    let mut elements = Vec::new();
    let taskbar_y = f64::from(buffers.taskbar_y);
    elements.push(shell_element_cached(textures, renderer, &buffers.taskbar, (0.0, taskbar_y))?);
    elements.push(shell_element_cached(
        textures,
        renderer,
        &buffers.taskbar_tint,
        (0.0, taskbar_y),
    )?);
    elements.push(shell_element_cached(textures, renderer, &view.buffer, (0.0, 0.0))?);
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
        elements.extend(thumbnail_elements(
            textures, renderer, effects, window, &thumb, decoration,
        ));
    }
    elements.push(shell_element_cached(
        textures,
        renderer,
        &buffers.wallpaper,
        (0.0, 0.0),
    )?);
    Ok(elements)
}

/// Render the scene behind the shell into one offscreen texture. The texture
/// is sampled by the preview-card glass shader and then blitted back as the
/// main output background, so the preview costs one extra full-screen blit
/// rather than a second full scene draw.
fn render_preview_snapshot(
    renderer: &mut GlesRenderer,
    mut texture: GlesTexture,
    elements: &[JiuXiaoRenderElement],
    size: Size<i32, Physical>,
) -> anyhow::Result<GlesTexture> {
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
    mut texture: GlesTexture,
    source: &GlesTexture,
    from: Size<i32, Physical>,
    to: Size<i32, Physical>,
) -> anyhow::Result<GlesTexture> {
    {
        let mut target = renderer.bind(&mut texture)?;
        let mut frame = renderer.render(&mut target, to, Transform::Normal)?;
        let dst = [Rectangle::from_size(to)];
        // The target is reused: drop the previous frame before blending.
        frame.clear([0.0, 0.0, 0.0, 0.0].into(), &dst)?;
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
    textures: &mut ShellTextureCache,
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
    let surface_elements = render_elements_from_surface_tree::<
        GlesRenderer,
        WaylandSurfaceRenderElement<GlesRenderer>,
    >(renderer, &surface, (0, 0), 1.0, 1.0, Kind::Unspecified);
    // The card is shaped from the window geometry, so the content must be too:
    // a single surface of the tree can be larger or smaller than the window.
    let geometry = window.geometry();
    let content_w = geometry.size.w.max(1);
    let content_h = geometry.size.h.max(1);
    let deco_logical = decoration
        .map(|decoration| decoration.height.max(0))
        .unwrap_or(0);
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
            let titlebar = shell_element_sized_cached(
                textures,
                renderer,
                &decoration.pixmap,
                (f64::from(x), f64::from(y)),
                // Without a source rectangle smithay crops the buffer to the
                // destination size; name the whole titlebar so it is scaled.
                Some(Rectangle::from_size(
                    (f64::from(decoration.width), f64::from(decoration.height)).into(),
                )),
                Some(Size::from((target_w, deco_h))),
            );
            match titlebar {
                Ok(element) => elements.push(element),
                Err(error) => error!(%error, "could not upload a thumbnail titlebar"),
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
    textures: &mut ShellTextureCache,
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
        let logical_window = Rectangle::new(location - geometry.loc, geometry.size);
        let window_rect = logical_window.to_physical_precise_round(scale);
        let render_location = window_rect.loc;

        let Some(toplevel) = window.toplevel() else {
            // XWayland is not enabled in this milestone. Keep any future
            // non-xdg window visible with stock rectangular rendering.
            let stock = AsRenderElements::<GlesRenderer>::render_elements::<
                WaylandSurfaceRenderElement<GlesRenderer>,
            >(window, renderer, render_location, scale, 1.0);
            elements.extend(stock.into_iter().map(|element| {
                JiuXiaoRenderElement::Window(WindowRenderElement::Surface(element))
            }));
            continue;
        };
        let surface = toplevel.wl_surface();
        let toplevel_state = toplevel.current_state();
        let decoration = state.decorations.get(surface).filter(|decoration| {
            decoration.height > 0 && state.fullscreen.as_ref() != Some(window)
        });
        let titlebar_logical = decoration.map_or(0, |decoration| decoration.height);
        let titlebar_physical = (titlebar_logical as f64 * scale.y).round() as i32;
        // The shader rectangle spans from the titlebar top to the client
        // bottom. That rounds the titlebar's top corners (drawn by the cached
        // strip) and the client's bottom corners while keeping the seam
        // between titlebar and content square.
        let full_window_rect = Rectangle::new(
            Point::from((window_rect.loc.x, window_rect.loc.y - titlebar_physical)),
            Size::from((window_rect.size.w, window_rect.size.h + titlebar_physical)),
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
            let popup_elements = render_elements_from_surface_tree::<
                GlesRenderer,
                WaylandSurfaceRenderElement<GlesRenderer>,
            >(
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
            match shell_element_cached(
                textures,
                renderer,
                &decoration.pixmap,
                (full_window_rect.loc.x as f64, full_window_rect.loc.y as f64),
            ) {
                Ok(element) => elements.push(element),
                Err(error) => error!(%error, "could not upload a titlebar"),
            }
        }

        let surface_elements = render_elements_from_surface_tree::<
            GlesRenderer,
            WaylandSurfaceRenderElement<GlesRenderer>,
        >(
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
                .map(|geometry| geometry.loc.to_f64().to_physical(scale).to_i32_round())
                .unwrap_or_default();
            elements.extend(AsRenderElements::<GlesRenderer>::render_elements::<
                WaylandSurfaceRenderElement<GlesRenderer>,
            >(surface, renderer, location, scale, 1.0));
        }
    }
    elements
}
