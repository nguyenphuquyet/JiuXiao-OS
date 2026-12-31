//! EGL/Wayland-EGL glue for rendering JiuXiao UI with Skia's GPU backend.
//!
//! Apps create one [`WaylandGpu`] after their `wl_surface` exists. It creates
//! an EGL/GLES context, installs Skia's Ganesh DirectContext on the thread,
//! and presents [`jiuxiao_gfx::Pixmap`] frames into the Wayland window with a
//! GPU-to-GPU blit and `eglSwapBuffers` (no `wl_shm` staging).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;

use khronos_egl as egl;
use wayland_client::backend::ObjectId;
use wayland_egl::WlEglSurface;

pub type Egl = egl::DynamicInstance<egl::EGL1_5>;

const EGL_NONE: egl::Int = egl::NONE;

thread_local! {
    static DEFAULT_EGL: RefCell<Option<Arc<Egl>>> = const { RefCell::new(None) };
}

/// Install Skia's GPU context on this thread using a lazily loaded `libEGL`.
/// The compositor calls this after binding its GlesRenderer; when it returns
/// false the caller keeps the CPU raster fallback.
pub fn install_skia_default() -> bool {
    if jiuxiao_gfx::gpu_available() {
        return true;
    }
    let egl = DEFAULT_EGL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = load_egl().ok();
        }
        slot.clone()
    });
    let Some(egl) = egl else {
        return false;
    };
    install_skia_from_egl(&egl).is_ok()
}

pub fn load_egl() -> Result<Arc<Egl>, String> {
    let instance = unsafe { Egl::load_required().map_err(|error| error.to_string())? };
    Ok(Arc::new(instance))
}

fn egl_interface(egl: &Arc<Egl>) -> Option<jiuxiao_gfx::gpu::gl::Interface> {
    let loader = egl.clone();
    jiuxiao_gfx::make_gl_interface(move |name| match loader.get_proc_address(name) {
        Some(function) => function as *const c_void,
        None => std::ptr::null(),
    })
}

/// Build a Skia Ganesh DirectContext for the current EGL context.
pub fn skia_direct_context(egl: &Arc<Egl>) -> Option<jiuxiao_gfx::gpu::DirectContext> {
    let interface = egl_interface(egl)?;
    jiuxiao_gfx::make_direct_context(interface)
}

/// Install Skia's GPU context for the current thread (once).
pub fn install_skia_from_egl(egl: &Arc<Egl>) -> Result<(), String> {
    if jiuxiao_gfx::gpu_available() {
        return Ok(());
    }
    let context = skia_direct_context(egl).ok_or("Skia could not create a GL DirectContext")?;
    jiuxiao_gfx::install_gpu_context(context);
    Ok(())
}

/// An EGL window surface attached to a Wayland surface, plus the Skia GPU
/// context installed on the calling thread.
pub struct WaylandGpu {
    egl: Arc<Egl>,
    display: egl::Display,
    context: egl::Context,
    config: egl::Config,
    surface: egl::Surface,
    wl_egl: WlEglSurface,
    width: i32,
    height: i32,
}

impl std::fmt::Debug for WaylandGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaylandGpu")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

impl WaylandGpu {
    /// Create an EGL window surface for `wl_surface` and the compositor's
    /// `wl_display` pointer. The surface must already be committed once (for
    /// example after `xdg_surface` creation); call after the first configure
    /// when the real window size is known.
    pub fn new(
        wl_display: *mut c_void,
        wl_surface: ObjectId,
        width: i32,
        height: i32,
    ) -> Result<Self, String> {
        if width <= 0 || height <= 0 {
            return Err("invalid EGL window size".into());
        }
        let egl = load_egl()?;
        let native_display = wl_display as egl::NativeDisplayType;
        let display = unsafe { egl.get_display(native_display) }
            .ok_or("eglGetDisplay returned EGL_NO_DISPLAY")?;
        egl.initialize(display).map_err(|error| format!("eglInitialize: {error:?}"))?;
        egl.bind_api(egl::OPENGL_ES_API)
            .map_err(|error| format!("eglBindAPI: {error:?}"))?;
        let config_attribs = [
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_ES2_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            EGL_NONE,
        ];
        let config = egl
            .choose_first_config(display, &config_attribs)
            .map_err(|error| format!("eglChooseConfig: {error:?}"))?
            .ok_or("no EGL config with RGBA8888 GLES support")?;
        let context_attribs = [egl::CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let context = egl
            .create_context(display, config, None, &context_attribs)
            .map_err(|error| format!("eglCreateContext: {error:?}"))?;
        let wl_egl = WlEglSurface::new(wl_surface, width, height)
            .map_err(|error| format!("wl_egl_window_create: {error:?}"))?;
        let surface = unsafe {
            egl.create_window_surface(
                display,
                config,
                wl_egl.ptr() as egl::NativeWindowType,
                None,
            )
        }
        .map_err(|error| format!("eglCreateWindowSurface: {error:?}"))?;
        let gpu = Self {
            egl,
            display,
            context,
            config: config,
            surface,
            wl_egl,
            width,
            height,
        };
        gpu.make_current()?;
        install_skia_from_egl(&gpu.egl)?;
        Ok(gpu)
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn make_current(&self) -> Result<(), String> {
        self.egl
            .make_current(
                self.display,
                Some(self.surface),
                Some(self.surface),
                Some(self.context),
            )
            .map_err(|error| format!("eglMakeCurrent: {error:?}"))
    }

    /// Resize the EGL window surface when the compositor configured a new
    /// window size.
    pub fn resize(&mut self, width: i32, height: i32) {
        if width <= 0 || height <= 0 || (width, height) == (self.width, self.height) {
            return;
        }
        self.wl_egl.resize(width, height, 0, 0);
        self.width = width;
        self.height = height;
    }

    /// Present a rendered pixmap to the window: GPU blit into framebuffer 0
    /// followed by `eglSwapBuffers` (which commits the Wayland surface).
    pub fn present(&mut self, pixmap: &mut jiuxiao_gfx::Pixmap) -> bool {
        if self.make_current().is_err() {
            return false;
        }
        if !pixmap.present_to_framebuffer(self.width, self.height, 0) {
            return false;
        }
        let _ = self.egl.swap_buffers(self.display, self.surface);
        true
    }
}

impl Drop for WaylandGpu {
    fn drop(&mut self) {
        let _ = self.egl.make_current(
            self.display,
            None,
            None,
            None,
        );
        let _ = self.egl.destroy_surface(self.display, self.surface);
        let _ = self.egl.destroy_context(self.display, self.context);
        let _ = self.config;
    }
}
