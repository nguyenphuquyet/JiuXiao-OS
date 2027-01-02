//! Standalone DRM/KMS backend built directly on Smithay 0.7.1's
//! `DrmDevice`, `DrmOutputManager`, `DrmOutput` and `DrmCompositor`.
//!
//! No external `smithay-drm-extras` dependency is used: connector scanning,
//! mode selection and CRTC assignment are implemented here against the `drm`
//! control API that Smithay already re-exports.
//!
//! Presentation is deliberately composited through `GlesRenderer`:
//! - the DRM output is initialized with `gbm: None`, so no hardware cursor
//!   plane exists;
//! - `FrameFlags::empty()` forbids direct scan-out of overlay/primary planes;
//! - the cursor is a premultiplied RGBA Skia pixmap copied to a `GlesTexture`
//!   and drawn as the topmost `TextureRenderElement`;
//! - scan-out formats fall back between `XRGB8888` and `ARGB8888`, both of
//!   which are supported by vmwgfx (VMware) and virtio-gpu (QEMU).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use smithay::{
    input::pointer::CursorImageStatus,
    backend::{
        allocator::{
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
            DrmDevice, DrmDeviceFd, DrmEvent, DrmNode,
        },
        egl::{EGLContext, EGLDisplay},
        renderer::{ImportDma, gles::GlesRenderer},
        session::{libseat::LibSeatSession, Session},
    },
    output::{Mode as WlMode, Output, PhysicalProperties},
    reexports::{
        calloop::RegistrationToken,
        drm::control::{connector, crtc, Device as ControlDevice, Mode as DrmMode, ModeTypeFlags},
        rustix::fs::OFlags,
        wayland_server::backend::GlobalId,
    },
    utils::DeviceFd,
};
use tracing::{debug, error, info, warn};

use jiuxiao_core::config::DisplayConfig;

use crate::{
    backend::{input, render, Backend},
    effects::RenderEffects,
    state::JiuXiaoState,
    CalloopData,
};

/// Formats offered to the DRM primary plane, in fallback order. The UI itself
/// is rendered as RGBA/ABGR8888 textures; only the scan-out target format is
/// selected from this list. XRGB8888 and ARGB8888 are universal DRM formats
/// and are the safe fallback on vmwgfx and virtio-gpu.
pub const COLOR_FORMATS: &[Fourcc] = &[Fourcc::Xrgb8888, Fourcc::Argb8888];

const CLEAR_COLOR: [f32; 4] = [0.02, 0.02, 0.03, 1.0];

type OutputManager = DrmOutputManager<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;
type OutputHandle =
    DrmOutput<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

pub struct DrmState {
    session: LibSeatSession,
    /// All DRM devices known through udev, keyed by `st_rdev`. Used to pick the
    /// primary node at startup and to fall back after a device is removed.
    devices: HashMap<u64, PathBuf>,
    preferred: Option<u64>,
    gpu: Option<GpuBackend>,
    renderer: Option<GlesRenderer>,
    /// True when the GLES renderer is Mesa llvmpipe/softpipe/swrast.
    software_gl: bool,
    /// True between `SessionEvent::PauseSession` and `ActivateSession`.
    paused: bool,
    vblank_fallback_warned: bool,
    needs_redraw: Arc<AtomicBool>,
    cursor_cache: HashMap<::winit::window::CursorIcon, (jiuxiao_gfx::Pixmap, (i32, i32))>,
    /// True while the CRTC is switched off for the screen-off setting.
    blanked: bool,
    /// Consecutive failed frames, and renderer rebuilds since the last good one.
    render_failures: u32,
    gpu_rebuilds: u32,
    /// Why the most recent device could not be initialized.
    last_error: Option<String>,
}

const MAX_GPU_REBUILDS: u32 = 2;

struct GpuBackend {
    node: DrmNode,
    /// Kept so the renderer can be rebuilt without reopening the device.
    gbm: GbmDevice<DrmDeviceFd>,
    manager: OutputManager,
    notifier_token: RegistrationToken,
    output: Option<ActiveOutput>,
}

struct ActiveOutput {
    connector: connector::Handle,
    crtc: crtc::Handle,
    output: Output,
    global: GlobalId,
    drm_output: OutputHandle,
    /// Every mode the connector offers, and the setting last acted upon.
    modes: Vec<DrmMode>,
    requested: DisplayConfig,
    awaiting_vblank: bool,
    /// When the last frame was queued. Used by the fallback pacing timer when
    /// a virtual DRM driver never delivers a VBlank event.
    submitted_at: Option<Instant>,
}

impl DrmState {
    pub fn new(
        session: LibSeatSession,
        devices: HashMap<u64, PathBuf>,
        preferred: Option<u64>,
    ) -> Self {
        Self {
            session,
            devices,
            preferred,
            gpu: None,
            renderer: None,
            software_gl: false,
            paused: false,
            vblank_fallback_warned: false,
            // Start dirty so the first frame is presented after the output is
            // created.
            needs_redraw: Arc::new(AtomicBool::new(true)),
            cursor_cache: HashMap::new(),
            blanked: false,
            render_failures: 0,
            gpu_rebuilds: 0,
            last_error: None,
        }
    }

    /// Mark the desktop dirty. The 16 ms presentation tick clears the flag and
    /// renders; a static desktop never renders and never re-uploads UI buffers.
    pub fn request_redraw(&self) {
        self.needs_redraw.store(true, Ordering::Release);
    }

    pub fn take_redraw(&self) -> bool {
        self.needs_redraw.swap(false, Ordering::AcqRel)
    }

    pub fn has_output(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.output.is_some())
    }

    pub fn has_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn set_redraw(&self) {
        self.needs_redraw.store(true, Ordering::Release);
    }

    /// Pause presentation and give up DRM master when the VT is switched away.
    pub fn pause(&mut self) {
        self.paused = true;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.manager.pause();
            if let Some(active) = gpu.output.as_mut() {
                // A frame queued before the pause will never produce a VBlank.
                active.awaiting_vblank = false;
                active.submitted_at = None;
            }
        }
    }

    /// Re-acquire DRM master after the VT is active again and repaint.
    pub fn resume(&mut self) {
        self.paused = false;
        if let Some(gpu) = self.gpu.as_mut() {
            if let Err(error) = gpu.manager.activate(false) {
                warn!(%error, "could not reactivate the DRM device");
            }
            if let Some(active) = gpu.output.as_mut() {
                active.awaiting_vblank = false;
                active.submitted_at = None;
            }
        }
        self.set_redraw();
    }

    // ------------------------------------------------------------------
    // udev / device lifecycle
    // ------------------------------------------------------------------

    pub fn on_udev_added(&mut self, state: &mut JiuXiaoState, device_id: u64, path: &Path) {
        self.devices.insert(device_id, path.to_path_buf());
        if self.gpu.is_some() {
            return;
        }
        match DrmNode::from_dev_id(device_id as _) {
            Ok(node) => self.add_device(state, node, path),
            Err(error) => debug!(%error, "ignoring a non-DRM udev device"),
        }
    }

    pub fn on_udev_changed(&mut self, state: &mut JiuXiaoState, device_id: u64) {
        let Ok(node) = DrmNode::from_dev_id(device_id as _) else {
            return;
        };
        if self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.node.dev_id() == node.dev_id())
        {
            self.reconcile_output(state);
        }
    }

    pub fn on_udev_removed(&mut self, state: &mut JiuXiaoState, device_id: u64) {
        self.devices.remove(&device_id);
        let Ok(node) = DrmNode::from_dev_id(device_id as _) else {
            return;
        };
        let is_current = self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.node.dev_id() == node.dev_id());
        if !is_current {
            return;
        }
        self.drop_output(state);
        self.release_renderer(state);
        if let Some(gpu) = self.gpu.take() {
            let _ = state.loop_handle.remove(gpu.notifier_token);
        }
        self.software_gl = false;
        state.software_gl = false;
        state.damage_tracker = None;
        state.output = None;
        state.space.refresh();
        state.shell.invalidate();

        // Try the remaining GPUs, preferring the one reported as primary.
        let mut candidates: Vec<(u64, PathBuf)> = self
            .devices
            .iter()
            .map(|(id, path)| (*id, path.clone()))
            .collect();
        candidates.sort_by_key(|(id, _)| u8::from(Some(*id) != self.preferred));
        for (dev_id, path) in candidates {
            if self.gpu.is_some() {
                break;
            }
            if let Ok(node) = DrmNode::from_dev_id(dev_id as _) {
                self.add_device(state, node, &path);
            }
        }
    }

    fn add_device(&mut self, state: &mut JiuXiaoState, node: DrmNode, path: &Path) {
        if self.gpu.is_some() {
            return;
        }
        if let Err(error) = self.try_add_device(state, node, path) {
            error!(%error, node = ?node, "could not initialize the DRM device");
            jiuxiao_gfx::remove_gpu_context();
            self.last_error = Some(error);
        }
    }

    fn try_add_device(
        &mut self,
        state: &mut JiuXiaoState,
        node: DrmNode,
        path: &Path,
    ) -> Result<(), String> {
        let opened = self
            .session
            .open(
                path,
                OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
            )
            .map_err(|error| format!("could not open {}: {error}", path.display()))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(opened));

        // `false` keeps the connector state as probed by the DRM driver and
        // lets Smithay choose its Atomic (preferred) or Legacy modesetting
        // implementation. We create a surface only for the selected connector.
        let (drm_device, notifier) = DrmDevice::new(fd.clone(), false)
            .map_err(|error| format!("could not initialize the DRM device: {error}"))?;
        let gbm = GbmDevice::new(fd.clone())
            .map_err(|error| format!("could not initialize the GBM device: {error}"))?;

        // A device switch builds a new EGL context; drop any Skia context that
        // referenced the previous one first.
        jiuxiao_gfx::remove_gpu_context();
        let (renderer, effects, is_software_gl) = create_renderer(&gbm)?;
        state.init_dmabuf(renderer.dmabuf_formats());

        // Formats the GLES renderer can target. Combined with COLOR_FORMATS
        // this is intersected against the primary plane inside Smithay.
        let render_formats = renderer
            .egl_context()
            .dmabuf_render_formats()
            .iter()
            .copied()
            .collect::<Vec<_>>();

        let allocator = GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(gbm.clone(), None);
        // `None` for the cursor-plane GBM device disables the hardware cursor
        // plane entirely. The software cursor is drawn by GlesRenderer.
        let manager: OutputManager = DrmOutputManager::new(
            drm_device,
            allocator,
            exporter,
            None::<GbmDevice<DrmDeviceFd>>,
            COLOR_FORMATS.iter().copied(),
            render_formats,
        );

        let loop_handle = state.loop_handle.clone();
        let notifier_token = loop_handle
            .insert_source(
                notifier,
                move |event, _metadata, data: &mut CalloopData| match event {
                    DrmEvent::VBlank(crtc) => {
                        if let Some(Backend::Drm(drm)) = &mut data.backend {
                            drm.frame_finished(node, crtc);
                        }
                    }
                    DrmEvent::Error(error) => {
                        warn!(%error, "DRM device error");
                    }
                },
            )
            .map_err(|error| format!("could not register the DRM event source: {error}"))?;

        self.renderer = Some(renderer);
        self.software_gl = is_software_gl;
        state.software_gl = is_software_gl;
        state.effects = Some(effects);
        self.gpu = Some(GpuBackend {
            node,
            gbm,
            manager,
            notifier_token,
            output: None,
        });
        self.reconcile_output(state);
        Ok(())
    }

    /// Release every object of the current GL context, then the context.
    fn release_renderer(&mut self, state: &mut JiuXiaoState) {
        if let Some(renderer) = self.renderer.as_mut() {
            let _ = renderer.with_context(|_| {});
        }
        self.cursor_cache.clear();
        render::release_gpu_resources(state);
        state.effects = None;
        self.renderer = None;
    }

    /// Recover from a lost or wedged GPU context: new EGL context, renderer,
    /// shaders and Skia context on the same device and DRM output.
    fn rebuild_renderer(&mut self, state: &mut JiuXiaoState) {
        if self.gpu_rebuilds >= MAX_GPU_REBUILDS {
            state.fail_gpu("the GPU still fails after rebuilding the renderer".into());
            return;
        }
        self.gpu_rebuilds += 1;
        render::count_gpu_rebuild();
        warn!(attempt = self.gpu_rebuilds, "rebuilding the GPU renderer");
        self.release_renderer(state);
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        match create_renderer(&gpu.gbm) {
            Ok((renderer, effects, software)) => {
                self.renderer = Some(renderer);
                self.software_gl = software;
                state.software_gl = software;
                state.effects = Some(effects);
                if let Some(active) = gpu.output.as_mut() {
                    active
                        .drm_output
                        .with_compositor(|compositor| compositor.reset_buffer_ages());
                }
                state.shell.invalidate();
                self.set_redraw();
            }
            Err(error) => state.fail_gpu(format!("could not rebuild the GPU renderer: {error}")),
        }
    }

    fn frame_finished(&mut self, node: DrmNode, crtc: crtc::Handle) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        if gpu.node.dev_id() != node.dev_id() {
            return;
        }
        let Some(active) = gpu.output.as_mut() else {
            return;
        };
        if active.crtc != crtc {
            return;
        }
        if let Err(error) = active.drm_output.frame_submitted() {
            debug!(%error, "could not mark the DRM frame as submitted");
        }
        active.awaiting_vblank = false;
        active.submitted_at = None;
        // Do not mark the output dirty here. A pending redraw flag set by
        // input, client commits or UI state changes is consumed by the next
        // presentation tick; a static desktop stays fully idle.
    }

    /// Fallback frame pacing for virtual DRM drivers that do not deliver
    /// regular VBlank events (simpledrm, bochs, cirrus, ...).
    ///
    /// While waiting for a real VBlank the dirty flag simply stays pending and
    /// no frame is built or submitted. If no VBlank arrives within one refresh
    /// interval plus a small grace period, the submitted buffer is released
    /// with `frame_submitted()` and the next presentation tick may composite
    /// the pending frame. This keeps submissions paced to the display refresh
    /// instead of overwriting a front buffer under active scan-out.
    pub fn poll_vblank_timeout(&mut self) {
        if self.paused {
            return;
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let Some(active) = gpu.output.as_mut() else {
            return;
        };
        if !active.awaiting_vblank {
            return;
        }
        let refresh = active
            .output
            .current_mode()
            .map(|mode| mode.refresh.max(1) as u64)
            .unwrap_or(60_000);
        let period = Duration::from_nanos(1_000_000_000_000 / refresh);
        let timeout = period + Duration::from_millis(2);
        if active
            .submitted_at
            .is_some_and(|at| at.elapsed() >= timeout)
        {
            if !self.vblank_fallback_warned {
                self.vblank_fallback_warned = true;
                warn!(
                    ?timeout,
                    "no DRM VBlank arrived in time; using timer-based frame pacing"
                );
            }
            if let Err(error) = active.drm_output.frame_submitted() {
                debug!(%error, "could not release the timed-out DRM frame");
            }
            active.awaiting_vblank = false;
            active.submitted_at = None;
        }
    }

    /// Drop the active output (if any) and release its Smithay global. The
    /// `DrmOutput` destructor removes the compositor entry from the manager,
    /// so a later hotplug can initialize the same CRTC again.
    fn drop_output(&mut self, state: &mut JiuXiaoState) {
        let Some(active) = self.gpu.as_mut().and_then(|gpu| gpu.output.take()) else {
            return;
        };
        state.space.unmap_output(&active.output);
        state
            .display_handle
            .remove_global::<JiuXiaoState>(active.global);
        if state.output.as_ref() == Some(&active.output) {
            state.output = None;
        }
        state.space.refresh();
        state.shell.invalidate();
    }

    // ------------------------------------------------------------------
    // Output management
    // ------------------------------------------------------------------

    fn reconcile_output(&mut self, state: &mut JiuXiaoState) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        let current = gpu.output.as_ref().map(|active| active.connector);
        let still_connected = current.is_some_and(|handle| {
            gpu.manager
                .device()
                .get_connector(handle, false)
                .map(|info| info.state() == connector::State::Connected)
                .unwrap_or(false)
        });
        if !still_connected {
            if let Some(active) = gpu.output.take() {
                state.space.unmap_output(&active.output);
                state
                    .display_handle
                    .remove_global::<JiuXiaoState>(active.global);
                if state.output.as_ref() == Some(&active.output) {
                    state.output = None;
                }
                state.space.refresh();
                state.shell.invalidate();
            }
        }

        if gpu.output.is_some() {
            return;
        }

        let Some((info, crtc, preferred)) = choose_connector(gpu.manager.device()) else {
            info!("no connected DRM connector with a usable mode; waiting for hotplug");
            return;
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };

        let requested = state.shell.config.display;
        let mode = configured_mode(info.modes(), requested).unwrap_or(preferred);
        let wl_mode = WlMode::from(mode);
        let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
        let (phys_w, phys_h) = info.size().unwrap_or((0, 0));
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (phys_w as i32, phys_h as i32).into(),
                subpixel: info.subpixel().into(),
                make: "JiuXiao".into(),
                model: "DRM output".into(),
            },
        );
        let global = output.create_global::<JiuXiaoState>(&state.display_handle);
        // Advertised to clients so Settings can list them.
        for &offered in info.modes() {
            output.add_mode(WlMode::from(offered));
        }
        output.set_preferred(WlMode::from(preferred));
        output.change_current_state(Some(wl_mode), None, None, Some((0, 0).into()));
        state.space.map_output(&output, (0, 0));

        let initialized = gpu
            .manager
            .initialize_output::<GlesRenderer, render::JiuXiaoRenderElement>(
                crtc,
                mode,
                &[info.handle()],
                &output,
                None,
                renderer,
                &DrmOutputRenderElements::default(),
            );
        let drm_output = match initialized {
            Ok(drm_output) => drm_output,
            Err(error) => {
                warn!(%error, %name, "could not initialize the DRM output");
                state.space.unmap_output(&output);
                state.display_handle.remove_global::<JiuXiaoState>(global);
                state.space.refresh();
                return;
            }
        };
        info!(
            %name,
            width = wl_mode.size.w,
            height = wl_mode.size.h,
            refresh = wl_mode.refresh,
            scans_out = ?COLOR_FORMATS,
            "DRM/KMS output initialized (GLES compositing)"
        );

        state.output = Some(output.clone());
        state.shell.invalidate();
        gpu.output = Some(ActiveOutput {
            connector: info.handle(),
            crtc,
            output,
            global,
            drm_output,
            modes: info.modes().to_vec(),
            requested,
            awaiting_vblank: false,
            submitted_at: None,
        });
        self.set_redraw();
    }

    /// Switch modes when the resolution setting changes.
    pub fn apply_display_config(&mut self, state: &mut JiuXiaoState) {
        let wanted = state.shell.config.display;
        if self.paused {
            return;
        }
        let (Some(gpu), Some(renderer)) = (self.gpu.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        let Some(active) = gpu.output.as_mut() else {
            return;
        };
        if active.requested == wanted {
            return;
        }
        active.requested = wanted;
        let Some(mode) = configured_mode(&active.modes, wanted).or_else(|| preferred_mode(&active.modes)) else {
            return;
        };
        let wl_mode = WlMode::from(mode);
        if active.output.current_mode() == Some(wl_mode) {
            return;
        }
        if let Err(error) = active.drm_output.use_mode::<GlesRenderer, render::JiuXiaoRenderElement>(
            mode,
            renderer,
            &DrmOutputRenderElements::default(),
        ) {
            warn!(%error, "could not change the resolution");
            return;
        }
        active.awaiting_vblank = false;
        active.submitted_at = None;
        active.output.change_current_state(Some(wl_mode), None, None, None);
        state.output_resized();
        self.set_redraw();
    }

    // ------------------------------------------------------------------
    // Presentation
    // ------------------------------------------------------------------

    /// Build and present one frame, then queue it for the next VBlank. Called
    /// by the DRM presentation tick only when `needs_redraw` was set.
    pub fn render(&mut self, state: &mut JiuXiaoState) {
        match self.try_render(state) {
            Ok(true) => {
                self.render_failures = 0;
                self.gpu_rebuilds = 0;
            }
            Ok(false) => {}
            Err(error) => {
                error!(%error, "DRM frame failed");
                self.render_failures += 1;
                self.set_redraw();
                if self.render_failures >= render::MAX_RENDER_FAILURES {
                    self.render_failures = 0;
                    self.rebuild_renderer(state);
                }
            }
        }
    }

    /// `Ok(true)` after a complete frame, `Ok(false)` when none was due.
    fn try_render(&mut self, state: &mut JiuXiaoState) -> Result<bool, String> {
        if self.paused {
            return Ok(false);
        }
        let DrmState {
            gpu,
            renderer,
            cursor_cache,
            needs_redraw,
            software_gl,
            blanked,
            ..
        } = self;
        let Some(gpu) = gpu.as_mut() else {
            return Ok(false);
        };
        let Some(renderer) = renderer.as_mut() else {
            return Ok(false);
        };
        let Some(active) = gpu.output.as_mut() else {
            return Ok(false);
        };
        if state.screen_off {
            if !*blanked {
                // Disabling the CRTC lets the monitor enter standby. If the
                // driver refuses, the black scene below is shown instead.
                match active.drm_output.with_compositor(|compositor| compositor.clear()) {
                    Ok(()) => {
                        *blanked = true;
                        active.awaiting_vblank = false;
                        active.submitted_at = None;
                    }
                    Err(error) => debug!(%error, "could not switch the display off"),
                }
            }
            if *blanked {
                return Ok(false);
            }
        } else if std::mem::take(blanked) {
            active.drm_output.with_compositor(|compositor| compositor.reset_buffer_ages());
        }
        if active.awaiting_vblank {
            // Stay dirty; the VBlank notifier will wake us again.
            needs_redraw.store(true, Ordering::Release);
            return Ok(false);
        }
        let Some(mode) = active.output.current_mode() else {
            return Ok(false);
        };
        let size = mode.size;
        let software_gl = *software_gl;

        renderer
            .with_context(|_| {})
            .map_err(|error| format!("GL context lost: {error}"))?;
        render::ensure_skia().map_err(|error| error.to_string())?;
        render::prepare_frame(state, size);
        let mut elements = render::build_scene(state, &active.output, renderer, size)
            .map_err(|error| format!("scene build failed: {error}"))?;

        // Software cursor: a premultiplied RGBA pixmap (cached per shape)
        // imported by GlesRenderer as a texture and painted in the same GL
        // scene, above everything else. No DRM cursor plane is involved.
        // The element keeps its buffer id while moving, so DrmCompositor
        // damages both the old and new cursor rectangle and leaves no ghost.
        if let Some(geometry) = state.space.output_geometry(&active.output).filter(|_| !state.screen_off) {
            if let Some(pointer) = state
                .seat
                .get_pointer()
                .map(|pointer| pointer.current_location())
            {
                if geometry.to_f64().contains(pointer) {
                    let position = pointer - geometry.loc.to_f64();
                    match state.effective_cursor() {
                        CursorImageStatus::Hidden => {}
                        CursorImageStatus::Surface(surface) => {
                            let cursor =
                                crate::cursor::surface_elements(renderer, &surface, position);
                            elements.splice(0..0, cursor);
                        }
                        CursorImageStatus::Named(icon) => {
                            let (pixmap, hotspot) = cursor_cache
                                .entry(icon)
                                .or_insert_with(|| input::cursor_buffer(icon));
                            let location = (
                                position.x - hotspot.0 as f64,
                                position.y - hotspot.1 as f64,
                            );
                            match render::shell_element_cached(
                                &mut state.shell_textures,
                                renderer,
                                pixmap,
                                location,
                            ) {
                                Ok(element) => elements.insert(0, element),
                                Err(error) => {
                                    warn!(%error, "could not import the cursor texture")
                                }
                            }
                        }
                    }
                }
            }
        }

        // Software GL (llvmpipe/softpipe/swrast) cannot trust GBM buffer age:
        // on virtual drivers it frequently reports stale damage and reused
        // swapchain slots expose uninitialised black memory. Resetting the
        // buffer ages makes OutputDamageTracker treat the next frame as age 0,
        // i.e. damage the complete output and clear every uncovered pixel.
        // This deliberate full-frame redraw only affects software GL; hardware
        // GL keeps normal partial damage tracking.
        if software_gl {
            // `DrmOutput` wraps the compositor; reset the swapchain ages on
            // the underlying `DrmCompositor` through its public accessor.
            active.drm_output.with_compositor(|compositor| {
                compositor.reset_buffer_ages();
            });
        }

        // FrameFlags::empty(): never scan out a single client buffer or use a
        // hardware cursor plane; always composite the full scene through GLES
        // into the swapchain (For software GL this is mandatory; for hardware
        // GL it is the conservative default of this milestone).
        // DrmCompositor's own OutputDamageTracker only redraws the regions
        // whose elements or contents changed since the previous frame.
        let rendered =
            active
                .drm_output
                .render_frame(renderer, &elements, CLEAR_COLOR, FrameFlags::empty());
        // On software GL, wait for llvmpipe's worker threads to finish writing
        // all tiles before the buffer can be queued for page flip. Doing this
        // after render_frame (which ends the GL frame) and before queue_frame
        // guarantees scan-out never sees a partially rasterized buffer.
        if software_gl && rendered.is_ok() {
            render::finish_software_frame(renderer);
        }
        let mut failure = None;
        match rendered {
            Ok(frame) => {
                if !frame.is_empty {
                    match active.drm_output.queue_frame(()) {
                        Ok(()) => {
                            active.awaiting_vblank = true;
                            active.submitted_at = Some(Instant::now());
                        }
                        Err(error) => {
                            failure = Some(format!("could not queue the DRM frame: {error}"));
                        }
                    }
                }
            }
            Err(error) => {
                failure = Some(format!("render failed: {error}"));
            }
        }
        let mut display_handle = state.display_handle.clone();
        render::finish_frame(state, &mut display_handle, &active.output);
        match failure {
            Some(failure) => Err(failure),
            None => Ok(true),
        }
    }
}

/// Create a verified renderer for `gbm`: EGL context, GLES renderer, Skia and
/// the compositor shaders.
fn create_renderer(
    gbm: &GbmDevice<DrmDeviceFd>,
) -> Result<(GlesRenderer, RenderEffects, bool), String> {
    let egl_display = unsafe { EGLDisplay::new(gbm.clone()) }
        .map_err(|error| format!("could not initialize the EGL display: {error}"))?;
    let egl_context = EGLContext::new(&egl_display)
        .map_err(|error| format!("could not create the EGL context: {error}"))?;
    let mut renderer = unsafe { GlesRenderer::new(egl_context) }
        .map_err(|error| format!("could not create the GLES renderer: {error}"))?;
    let software = render::init_gpu(&mut renderer, "drm")?;
    let effects = RenderEffects::compile(&mut renderer).map_err(|error| {
        jiuxiao_gfx::remove_gpu_context();
        format!("could not compile window effects: {error}")
    })?;
    Ok((renderer, effects, software))
}

/// Pick the connected connector with the largest/highest-refresh mode. The
/// preferred mode is honoured by `pick_mode`; this ranking only chooses which
/// connector becomes the primary JiuXiao output when several are connected.
fn choose_connector(device: &DrmDevice) -> Option<(connector::Info, crtc::Handle, DrmMode)> {
    let resources = device.resource_handles().ok()?;
    let mut best: Option<connector::Info> = None;
    for &handle in resources.connectors() {
        let Ok(info) = device.get_connector(handle, false) else {
            continue;
        };
        if info.state() != connector::State::Connected || info.modes().is_empty() {
            continue;
        }
        let rank = connector_rank(&info);
        let replace = best
            .as_ref()
            .is_none_or(|current| rank > connector_rank(current));
        if replace {
            best = Some(info);
        }
    }
    let info = best?;
    let crtc = choose_crtc(device, &info, &resources)?;
    let mode = pick_mode(&info)?;
    Some((info, crtc, mode))
}

fn connector_rank(info: &connector::Info) -> (u64, u32, u8) {
    let Some(mode) = pick_mode(info) else {
        return (0, 0, 0);
    };
    let (w, h) = mode.size();
    let preferred = u8::from(mode.mode_type().contains(ModeTypeFlags::PREFERRED));
    (u64::from(w) * u64::from(h), mode.vrefresh(), preferred)
}

/// Prefer the connector's `PREFERRED` mode; otherwise use the largest
/// resolution with the highest refresh rate. VMware's virtual connector
/// reports 1280x800 as preferred, which matches the nested VM target size.
fn pick_mode(info: &connector::Info) -> Option<DrmMode> {
    preferred_mode(info.modes())
}

/// The mode of the requested size with the highest refresh rate, if offered.
fn configured_mode(modes: &[DrmMode], wanted: DisplayConfig) -> Option<DrmMode> {
    modes
        .iter()
        .copied()
        .filter(|mode| {
            let (w, h) = mode.size();
            (u32::from(w), u32::from(h)) == (wanted.width, wanted.height)
        })
        .max_by_key(|mode| mode.vrefresh())
}

fn preferred_mode(modes: &[DrmMode]) -> Option<DrmMode> {
    if modes.is_empty() {
        return None;
    }
    if let Some(preferred) = modes
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
    {
        return Some(*preferred);
    }
    modes.iter().copied().max_by_key(|mode| {
        let (w, h) = mode.size();
        (u64::from(w) * u64::from(h), mode.vrefresh())
    })
}

fn choose_crtc(
    device: &DrmDevice,
    info: &connector::Info,
    resources: &smithay::reexports::drm::control::ResourceHandles,
) -> Option<crtc::Handle> {
    if let Some(encoder) = info.current_encoder() {
        if let Ok(encoder) = device.get_encoder(encoder) {
            if let Some(crtc) = encoder.crtc() {
                if resources.crtcs().contains(&crtc) {
                    return Some(crtc);
                }
            }
        }
    }
    // Current encoder has no CRTC (or is not reported): the first free CRTC is
    // the conventional choice for a single-output session.
    resources.crtcs().first().copied()
}
