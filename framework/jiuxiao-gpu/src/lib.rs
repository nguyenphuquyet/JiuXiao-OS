//! EGL/Wayland-EGL glue for rendering JiuXiao UI with Skia's GPU backend.
//!
//! Apps create one [`WaylandGpu`] after their `wl_surface` exists. It creates
//! an EGL/GLES context, installs Skia's Ganesh DirectContext on the thread,
//! and presents [`jiuxiao_gfx::Pixmap`] frames into the Wayland window with a
//! GPU-to-GPU blit and `eglSwapBuffers` (no `wl_shm` staging).

use std::cell::RefCell;
use std::ffi::{c_void, CStr};
use std::os::raw::c_char;
use std::sync::{Arc, OnceLock};

use khronos_egl as egl;
use wayland_client::backend::ObjectId;
use wayland_egl::WlEglSurface;

pub type Egl = egl::DynamicInstance<egl::EGL1_5>;

const EGL_NONE: egl::Int = egl::NONE;

thread_local! {
    static DEFAULT_EGL: RefCell<Option<Arc<Egl>>> = const { RefCell::new(None) };
}

/// `gpu` (default) requires hardware GL. `software` is an explicit opt-in that
/// permits llvmpipe and CPU presentation, for machines without 3D support.
pub const RENDERER_ENV: &str = "JIUXIAO_RENDERER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderPolicy {
    Gpu,
    Software,
}

impl RenderPolicy {
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("software") => Self::Software,
            _ => Self::Gpu,
        }
    }

    /// The process-wide policy, read once from [`RENDERER_ENV`].
    pub fn current() -> Self {
        static POLICY: OnceLock<RenderPolicy> = OnceLock::new();
        *POLICY.get_or_init(|| Self::parse(std::env::var(RENDERER_ENV).ok().as_deref()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Gpu => "gpu",
            Self::Software => "software",
        }
    }

    /// Accept or reject the `GL_RENDERER` of the context actually in use.
    pub fn check(self, renderer: &str) -> Result<(), String> {
        if self == Self::Software {
            return Ok(());
        }
        if renderer.is_empty() {
            return Err("the GL context reports no GL_RENDERER".into());
        }
        if is_software_renderer(renderer) {
            return Err(format!(
                "GL_RENDERER \"{renderer}\" is a software rasterizer; enable a GPU driver or set {RENDERER_ENV}=software"
            ));
        }
        Ok(())
    }
}

pub fn is_software_renderer(renderer: &str) -> bool {
    let lower = renderer.to_ascii_lowercase();
    ["llvmpipe", "softpipe", "swrast", "software rasterizer", "swiftshader"]
        .iter()
        .any(|needle| lower.contains(needle))
}

pub const GL_VENDOR: u32 = 0x1F00;
pub const GL_RENDERER: u32 = 0x1F01;
pub const GL_VERSION: u32 = 0x1F02;

/// `glGetString` on the context current on this thread; empty when unavailable.
fn gl_string(egl: &Egl, name: u32) -> String {
    type GetString = unsafe extern "system" fn(u32) -> *const c_char;
    let Some(function) = egl.get_proc_address("glGetString") else {
        return String::new();
    };
    // SAFETY: the address was resolved for `glGetString`, which has this ABI.
    let get_string: GetString = unsafe { std::mem::transmute(function) };
    let pointer = unsafe { get_string(name) };
    if pointer.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
}

/// Install Skia's GPU context on this thread using a lazily loaded `libEGL`.
/// The compositor calls this with its GlesRenderer context current.
pub fn install_skia_default() -> Result<(), String> {
    if jiuxiao_gfx::gpu_available() {
        return Ok(());
    }
    let egl = DEFAULT_EGL.with(|slot| -> Result<Arc<Egl>, String> {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(load_egl()?);
        }
        slot.clone().ok_or_else(|| "libEGL is not loaded".to_string())
    })?;
    install_skia_from_egl(&egl)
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
        // Judge the context that will really draw, not the libraries present.
        let renderer = gl_string(&gpu.egl, GL_RENDERER);
        RenderPolicy::current().check(&renderer)?;
        install_skia_from_egl(&gpu.egl)?;
        eprintln!(
            "jiuxiao-gpu: backend=skia-gl-egl policy={} vendor=\"{}\" renderer=\"{renderer}\" version=\"{}\"",
            RenderPolicy::current().name(),
            gl_string(&gpu.egl, GL_VENDOR),
            gl_string(&gpu.egl, GL_VERSION),
        );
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
    ///
    /// A lost context surfaces here as a failed `eglMakeCurrent` or
    /// `eglSwapBuffers`.
    pub fn present(&mut self, pixmap: &mut jiuxiao_gfx::Pixmap) -> Result<(), String> {
        self.make_current()?;
        if !pixmap.present_to_framebuffer(self.width, self.height, 0) {
            return Err("Skia could not draw into the window framebuffer".into());
        }
        self.egl
            .swap_buffers(self.display, self.surface)
            .map_err(|error| format!("eglSwapBuffers: {error:?}"))
    }
}

impl Drop for WaylandGpu {
    fn drop(&mut self) {
        // Release Skia's context while its GL context is still current, so a
        // later window never inherits a context that no longer exists.
        let _ = self.make_current();
        jiuxiao_gfx::remove_gpu_context();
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

const MAX_PRESENT_FAILURES: u32 = 3;
/// Exit status of an application that cannot render under the `gpu` policy.
const EXIT_NO_GPU: i32 = 70;

/// What the application has to do after [`GpuWindow::present`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presented {
    /// The frame is on screen.
    Gpu,
    /// The GPU context was dropped: discard the frame and draw it again.
    Retry,
    /// Software was explicitly allowed: present the frame through `wl_shm`.
    Software,
}

/// GPU presentation state of one application window, including the policy and
/// recovery after a lost context.
#[derive(Debug, Default)]
pub struct GpuWindow {
    gpu: Option<WaylandGpu>,
    failures: u32,
    software: bool,
}

impl GpuWindow {
    /// Create or resize the GPU surface. Call this before rasterizing, so the
    /// frame (including the first one) is drawn on the GPU.
    pub fn prepare(
        &mut self,
        app: &str,
        wl_display: *mut c_void,
        wl_surface: ObjectId,
        width: i32,
        height: i32,
    ) {
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(width, height);
            // A failure is reported, and recovered from, by `present`.
            let _ = gpu.make_current();
            return;
        }
        if self.software || width <= 0 || height <= 0 {
            return;
        }
        match WaylandGpu::new(wl_display, wl_surface, width, height) {
            Ok(gpu) => self.gpu = Some(gpu),
            Err(error) => self.give_up(app, &error),
        }
    }

    pub fn present(&mut self, app: &str, pixmap: &mut jiuxiao_gfx::Pixmap) -> Presented {
        let Some(gpu) = self.gpu.as_mut() else {
            return Presented::Software;
        };
        match gpu.present(pixmap) {
            Ok(()) => {
                self.failures = 0;
                Presented::Gpu
            }
            Err(error) => {
                self.failures += 1;
                eprintln!("{app}: GPU present failed ({error}); recreating the context");
                self.gpu = None;
                if self.failures >= MAX_PRESENT_FAILURES {
                    self.give_up(app, &error);
                }
                Presented::Retry
            }
        }
    }

    fn give_up(&mut self, app: &str, error: &str) {
        if RenderPolicy::current() == RenderPolicy::Gpu {
            eprintln!(
                "{app}: GPU rendering unavailable ({error}). Set {RENDERER_ENV}=software to allow CPU rendering."
            );
            std::process::exit(EXIT_NO_GPU);
        }
        eprintln!("{app}: CPU presentation through wl_shm ({error})");
        self.software = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_is_the_default_and_software_needs_an_explicit_value() {
        for value in [None, Some(""), Some("gpu"), Some("auto"), Some("softwar")] {
            assert_eq!(RenderPolicy::parse(value), RenderPolicy::Gpu);
        }
        assert_eq!(RenderPolicy::parse(Some(" Software ")), RenderPolicy::Software);
    }

    #[test]
    fn gpu_policy_rejects_software_rasterizers() {
        let llvmpipe = "llvmpipe (LLVM 19.1.0, 256 bits)";
        assert!(RenderPolicy::Gpu.check(llvmpipe).is_err());
        assert!(RenderPolicy::Gpu.check("").is_err());
        assert!(RenderPolicy::Software.check(llvmpipe).is_ok());
        assert!(RenderPolicy::Gpu.check("SVGA3D; build: RELEASE;  LLVM;").is_ok());
        assert!(RenderPolicy::Gpu.check("Mesa Intel(R) UHD Graphics 620").is_ok());
    }
}
