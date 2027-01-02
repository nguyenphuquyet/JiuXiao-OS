//! Skia-backed drawing surface with the subset of the `tiny-skia` API that
//! JiuXiao UI uses.
//!
//! `Pixmap` keeps the tiny-skia-compatible method names, but rasterizes with
//! Skia. When a GPU [`DirectContext`] is installed for the current thread,
//! `Pixmap::new` returns a Skia GPU surface backed by OpenGL/GLES; otherwise it
//! uses Skia's CPU raster surface. Geometry, colours and paint descriptors are
//! still the plain data types re-exported from `tiny-skia`; no tiny-skia
//! rasterizer is involved.

use std::{
    cell::{Cell, RefCell, UnsafeCell},
    ffi::c_void,
    fmt,
    marker::PhantomData,
    path::Path as FsPath,
    sync::atomic::{AtomicU64, Ordering},
};

use skia_safe::{
    gradient, gpu::backend_render_targets, gpu::gl::FramebufferInfo, AlphaType, Canvas, ClipOp,
    Color as SkColor, Color4f, ColorType, FilterMode, Image, ImageInfo, PaintCap, PaintJoin,
    PaintStyle, Path as SkPath, PathBuilder as SkPathBuilder, PathFillType, Rect as SkRect,
    SamplingOptions, Surface, TileMode,
};
pub use skia_safe::gpu;
use skia_safe::gpu::{Budgeted, DirectContext, SurfaceOrigin};

pub use tiny_skia::{
    BlendMode, Color, ColorU8, FillRule, FilterQuality, IntRect, IntSize, LineCap, LineJoin, Path,
    PathBuilder, PathSegment, PixmapPaint, Point, PremultipliedColorU8, Rect, SpreadMode, Stroke,
    Transform,
};
/// The geometry/data crate is re-exported for CPU-only asset pipelines such as
/// `resvg`, which render into a `tiny_skia::Pixmap` before its pixels are
/// uploaded as a Skia image.
pub use tiny_skia;

/// Error returned by PNG decoding/encoding helpers.
#[derive(Debug, Clone)]
pub struct GfxError(pub String);

impl fmt::Display for GfxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GfxError {}

thread_local! {
    static GPU: RefCell<Option<DirectContext>> = const { RefCell::new(None) };
}

/// Process-unique allocation id for [`Pixmap`]s. The compositor uses it with
/// [`Pixmap::revision`] as a texture-cache key: a recreated pixmap always gets
/// a new id, so a reused heap address can never alias a stale cached texture.
static NEXT_PIXMAP_ID: AtomicU64 = AtomicU64::new(1);

fn next_pixmap_id() -> u64 {
    NEXT_PIXMAP_ID.fetch_add(1, Ordering::Relaxed)
}

static GPU_READBACKS: AtomicU64 = AtomicU64::new(0);
static GPU_ALLOC_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Process-wide counters of the paths that leave the GPU. Both should stay at
/// zero in a healthy GPU session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceStats {
    /// GPU pixmaps read back into CPU memory (`data()` and friends).
    pub readbacks: u64,
    /// GPU surface allocations that failed and produced a raster pixmap.
    pub alloc_failures: u64,
}

pub fn surface_stats() -> SurfaceStats {
    SurfaceStats {
        readbacks: GPU_READBACKS.load(Ordering::Relaxed),
        alloc_failures: GPU_ALLOC_FAILURES.load(Ordering::Relaxed),
    }
}

/// Install the Skia GL context used by [`Pixmap::new`] on this thread.
pub fn install_gpu_context(context: DirectContext) {
    GPU.with(|gpu| *gpu.borrow_mut() = Some(context));
}

/// Remove the thread's GPU context (subsequent pixmaps use CPU raster).
pub fn remove_gpu_context() {
    GPU.with(|gpu| *gpu.borrow_mut() = None);
}

/// True when `Pixmap::new` creates GPU-backed surfaces on this thread.
pub fn gpu_available() -> bool {
    GPU.with(|gpu| gpu.borrow().is_some())
}

/// Create a Skia OpenGL interface from an EGL/WGL/GLX proc-address loader.
pub fn make_gl_interface<F>(load: F) -> Option<gpu::gl::Interface>
where
    F: FnMut(&str) -> *const c_void,
{
    gpu::gl::Interface::new_load_with(load)
}

/// Create a Skia Ganesh DirectContext on the current GL context.
pub fn make_direct_context(interface: gpu::gl::Interface) -> Option<DirectContext> {
    gpu::direct_contexts::make_gl(interface, None)
}

/// Flush and submit pending Skia GPU work so the GL texture is ready for other
/// GL users (Smithay's renderer, EGL swap, ...).
pub fn gpu_flush() {
    GPU.with(|gpu| {
        if let Some(context) = gpu.borrow_mut().as_mut() {
            let _ = context.flush_and_submit();
        }
    });
}

/// Tell Skia that GL state was changed outside its knowledge (for example by
/// Smithay's renderer sharing the same context) so it resends bindings and
/// buffer state before its next draw.
pub fn reset_gpu_context() {
    GPU.with(|gpu| {
        if let Some(context) = gpu.borrow_mut().as_mut() {
            context.reset(None);
        }
    });
}

#[derive(Clone, Debug)]
pub struct GradientStop {
    pub position: f32,
    pub color: Color,
}

impl GradientStop {
    pub fn new(position: f32, color: Color) -> Self {
        Self {
            position: position.clamp(0.0, 1.0),
            color,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LinearGradient {
    start: Point,
    end: Point,
    stops: Vec<GradientStop>,
    mode: SpreadMode,
    transform: Transform,
}

impl LinearGradient {
    pub fn new(
        start: Point,
        end: Point,
        stops: Vec<GradientStop>,
        mode: SpreadMode,
        transform: Transform,
    ) -> Option<Shader<'static>> {
        (!stops.is_empty()).then(|| {
            Shader::LinearGradient(LinearGradient {
                start,
                end,
                stops,
                mode,
                transform,
            })
        })
    }
}

#[derive(Clone, Debug)]
pub struct RadialGradient {
    start: Point,
    end: Point,
    radius: f32,
    stops: Vec<GradientStop>,
    mode: SpreadMode,
    transform: Transform,
}

impl RadialGradient {
    pub fn new(
        start: Point,
        end: Point,
        radius: f32,
        stops: Vec<GradientStop>,
        mode: SpreadMode,
        transform: Transform,
    ) -> Option<Shader<'static>> {
        (!stops.is_empty() && radius > 0.0).then(|| {
            Shader::RadialGradient(RadialGradient {
                start,
                end,
                radius,
                stops,
                mode,
                transform,
            })
        })
    }
}

#[derive(Clone, Debug)]
pub enum Shader<'a> {
    SolidColor(Color),
    LinearGradient(LinearGradient),
    RadialGradient(RadialGradient),
    #[doc(hidden)]
    _Phantom(PhantomData<&'a ()>),
}

impl Default for Shader<'_> {
    fn default() -> Self {
        Shader::SolidColor(Color::BLACK)
    }
}

#[derive(Clone, Debug)]
pub struct Paint {
    pub shader: Shader<'static>,
    pub blend_mode: BlendMode,
    pub anti_alias: bool,
    pub force_hairline: bool,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            shader: Shader::SolidColor(Color::BLACK),
            blend_mode: BlendMode::SourceOver,
            anti_alias: true,
            force_hairline: false,
        }
    }
}

impl Paint {
    pub fn set_color(&mut self, color: Color) {
        self.shader = Shader::SolidColor(color);
    }
}

/// Mask compatible with tiny-skia's `Mask`: a clip path in device space.
pub struct Mask {
    #[allow(dead_code)]
    width: u32,
    #[allow(dead_code)]
    height: u32,
    path: Option<SkPath>,
    anti_alias: bool,
}

impl Mask {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        (width > 0 && height > 0).then(|| Self {
            width,
            height,
            path: None,
            anti_alias: true,
        })
    }

    pub fn fill_path(
        &mut self,
        path: &Path,
        fill_rule: FillRule,
        anti_alias: bool,
        transform: Transform,
    ) -> Option<()> {
        let mut sk = to_skia_path(path)?;
        sk.set_fill_type(match fill_rule {
            FillRule::Winding => PathFillType::Winding,
            FillRule::EvenOdd => PathFillType::EvenOdd,
        });
        if !transform.is_identity() {
            sk = sk.make_transform(&to_skia_matrix(transform));
        }
        self.path = Some(sk);
        self.anti_alias = anti_alias;
        Some(())
    }
}

struct CpuPixels {
    data: Vec<u8>,
    /// Last image handed to Skia for this exact pixel buffer.
    image: Option<Image>,
}

enum Inner {
    Cpu(CpuPixels),
    Gpu(Surface),
}

/// Drawing target with a tiny-skia-compatible API, backed by Skia.
pub struct Pixmap {
    width: u32,
    height: u32,
    inner: UnsafeCell<Inner>,
    /// Active device-space clip rectangles (`push_clip_rect`).
    clips: Vec<Rect>,
    /// Unique per pixmap allocation; see [`Pixmap::cache_id`].
    id: u64,
    /// Incremented whenever the pixels may have changed.
    revision: Cell<u64>,
}

impl fmt::Debug for Pixmap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pixmap")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("gpu", &self.is_gpu())
            .finish()
    }
}

impl Clone for Pixmap {
    fn clone(&self) -> Self {
        match unsafe { &*self.inner.get() } {
            Inner::Cpu(cpu) => Pixmap {
                width: self.width,
                height: self.height,
                inner: UnsafeCell::new(Inner::Cpu(CpuPixels {
                    data: cpu.data.clone(),
                    image: None,
                })),
                clips: Vec::new(),
                id: next_pixmap_id(),
                revision: Cell::new(1),
            },
            Inner::Gpu(_) => {
                if let Some(mut copy) = Pixmap::new(self.width, self.height) {
                    if let Some(image) = self.skia_image() {
                        copy.with_canvas(|canvas| {
                            canvas.draw_image(&image, (0.0, 0.0), None);
                        });
                    }
                    copy
                } else {
                    let data = self.copy_rgba();
                    Pixmap::from_vec(data, IntSize::from_wh(self.width, self.height).unwrap())
                        .expect("pixmap dimensions are valid")
                }
            }
        }
    }
}

impl Pixmap {
    /// Allocate a zeroed pixmap: GPU-backed when a GPU context is installed on
    /// this thread, CPU-raster otherwise.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        if let Some(gpu) = Self::new_gpu_offscreen(width, height) {
            return Some(gpu);
        }
        if gpu_available() && GPU_ALLOC_FAILURES.fetch_add(1, Ordering::Relaxed) == 0 {
            eprintln!(
                "jiuxiao-gfx: GPU surface allocation {width}x{height} failed; using a CPU raster surface (reported once, see surface_stats)"
            );
        }
        Self::new_raster(width, height)
    }

    /// Allocate a CPU-raster Skia pixmap even when a GPU context is installed.
    /// Used for one-time static art (icons) that is cached and later uploaded.
    pub fn new_raster(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let len = usize::try_from(width).ok()? * usize::try_from(height).ok()? * 4;
        Some(Self {
            width,
            height,
            inner: UnsafeCell::new(Inner::Cpu(CpuPixels {
                data: vec![0; len],
                image: None,
            })),
            clips: Vec::new(),
            id: next_pixmap_id(),
            revision: Cell::new(1),
        })
    }

    fn new_gpu_offscreen(width: u32, height: u32) -> Option<Self> {
        let w = i32::try_from(width).ok()?;
        let h = i32::try_from(height).ok()?;
        let surface = GPU.with(|gpu| {
            let mut borrow = gpu.borrow_mut();
            let context = borrow.as_mut()?;
            let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
            gpu::surfaces::render_target(
                context,
                Budgeted::Yes,
                &info,
                0usize,
                SurfaceOrigin::BottomLeft,
                None,
                false,
                false,
            )
        })?;
        Some(Self {
            width,
            height,
            inner: UnsafeCell::new(Inner::Gpu(surface)),
            clips: Vec::new(),
            id: next_pixmap_id(),
            revision: Cell::new(1),
        })
    }

    /// Wrap an existing OpenGL framebuffer (RGBA8 texture attachment) as a GPU
    /// pixmap. The caller owns the texture and framebuffer ids.
    pub fn new_framebuffer(width: u32, height: u32, fboid: u32) -> Option<Self> {
        let w = i32::try_from(width).ok()?;
        let h = i32::try_from(height).ok()?;
        let surface = GPU.with(|gpu| {
            let mut borrow = gpu.borrow_mut();
            let context = borrow.as_mut()?;
            let target = backend_render_targets::make_gl(
                (w, h),
                0usize,
                0,
                FramebufferInfo {
                    fboid,
                    format: gpu::gl::Format::RGBA8.into(),
                    ..Default::default()
                },
            );
            gpu::surfaces::wrap_backend_render_target(
                context,
                &target,
                SurfaceOrigin::BottomLeft,
                ColorType::RGBA8888,
                None,
                None,
            )
        })?;
        Some(Self {
            width,
            height,
            inner: UnsafeCell::new(Inner::Gpu(surface)),
            clips: Vec::new(),
            id: next_pixmap_id(),
            revision: Cell::new(1),
        })
    }

    pub fn from_vec(data: Vec<u8>, size: IntSize) -> Option<Self> {
        let (width, height) = (size.width(), size.height());
        let len = usize::try_from(width).ok()? * usize::try_from(height).ok()? * 4;
        (data.len() >= len && width > 0 && height > 0).then(|| Self {
            width,
            height,
            inner: UnsafeCell::new(Inner::Cpu(CpuPixels {
                data,
                image: None,
            })),
            clips: Vec::new(),
            id: next_pixmap_id(),
            revision: Cell::new(1),
        })
    }

    /// True when this pixmap draws through Skia's GPU backend.
    pub fn is_gpu(&self) -> bool {
        matches!(unsafe { &*self.inner.get() }, Inner::Gpu(_))
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Unique identity of this pixmap allocation. It changes when a pixmap is
    /// cloned into a new allocation, while the original keeps its id.
    pub fn cache_id(&self) -> u64 {
        self.id
    }

    /// Revision of the pixel contents. Every drawing call that mutates the
    /// pixmap increments it, so `(cache_id, revision)` names one exact image
    /// version.
    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    /// Borrow premultiplied RGBA pixels. A GPU pixmap is read back to CPU once
    /// and continues as a CPU raster surface afterwards.
    pub fn data(&self) -> &[u8] {
        self.ensure_cpu();
        match unsafe { &*self.inner.get() } {
            Inner::Cpu(cpu) => &cpu.data,
            Inner::Gpu(_) => unreachable!(),
        }
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        self.ensure_cpu();
        self.revision.set(self.revision.get().wrapping_add(1));
        let inner = self.inner.get_mut();
        match inner {
            Inner::Cpu(cpu) => {
                cpu.image = None;
                &mut cpu.data
            }
            Inner::Gpu(_) => unreachable!(),
        }
    }

    pub fn take(self) -> Vec<u8> {
        self.ensure_cpu();
        match self.inner.into_inner() {
            Inner::Cpu(cpu) => cpu.data,
            Inner::Gpu(_) => unreachable!(),
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<PremultipliedColorU8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let offset = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let data = self.data();
        PremultipliedColorU8::from_rgba(data[offset], data[offset + 1], data[offset + 2], data[offset + 3])
    }

    pub fn as_ref(&self) -> PixmapRef<'_> {
        PixmapRef { pixmap: self }
    }

    /// Restrict subsequent drawing to `rect` (device coordinates) until the
    /// matching [`Pixmap::pop_clip`].
    pub fn push_clip_rect(&mut self, rect: Rect) {
        self.clips.push(rect);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// Copy the rectangle `rect` into a new pixmap. `None` when the rectangle
    /// is empty or not fully inside this pixmap.
    pub fn clone_rect(&self, rect: IntRect) -> Option<Pixmap> {
        let (x, y) = (rect.x(), rect.y());
        let (width, height) = (rect.width() as i32, rect.height() as i32);
        if x < 0
            || y < 0
            || width <= 0
            || height <= 0
            || x + width > self.width as i32
            || y + height > self.height as i32
        {
            return None;
        }
        let image = self.skia_image()?;
        let mut copy = Pixmap::new(width as u32, height as u32)?;
        copy.with_canvas(|canvas| {
            canvas.draw_image(&image, (-x as f32, -y as f32), None);
        });
        Some(copy)
    }

    /// Replace a device-space region with the same region of `source` using
    /// the Source blend mode. Both pixmaps must have the same size.
    pub fn copy_region_from(
        &mut self,
        source: &Pixmap,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Option<()> {
        if width <= 0 || height <= 0 {
            return Some(());
        }
        let image = source.skia_image()?;
        let src = SkRect::from_xywh(x as f32, y as f32, width as f32, height as f32);
        let dst = src;
        self.with_canvas(|canvas| {
            let mut paint = skia_safe::Paint::default();
            paint.set_blend_mode(skia_safe::BlendMode::Src);
            canvas.draw_image_rect(
                &image,
                Some((&src, skia_safe::canvas::SrcRectConstraint::Fast)),
                dst,
                &paint,
            );
        });
        Some(())
    }

    /// Copy the full image into a fresh premultiplied RGBA buffer.
    pub fn copy_rgba(&self) -> Vec<u8> {
        if self.is_gpu() {
            let mut buf = vec![0u8; (self.width as usize) * (self.height as usize) * 4];
            self.read_pixels(&mut buf);
            buf
        } else {
            self.data().to_vec()
        }
    }

    fn ensure_cpu(&self) {
        let inner = unsafe { &mut *self.inner.get() };
        if let Inner::Gpu(surface) = inner {
            GPU_READBACKS.fetch_add(1, Ordering::Relaxed);
            let mut buf = vec![0u8; (self.width as usize) * (self.height as usize) * 4];
            let info = ImageInfo::new(
                (self.width as i32, self.height as i32),
                ColorType::RGBA8888,
                AlphaType::Premul,
                None,
            );
            gpu_flush();
            let _ = surface.read_pixels(&info, &mut buf, self.width as usize * 4, (0, 0));
            *inner = Inner::Cpu(CpuPixels {
                data: buf,
                image: None,
            });
        }
    }

    fn read_pixels(&self, buf: &mut [u8]) {
        if let Inner::Cpu(cpu) = unsafe { &*self.inner.get() } {
            buf.copy_from_slice(&cpu.data);
            return;
        }
        let surface = unsafe { &mut *self.inner.get() };
        if let Inner::Gpu(surface) = surface {
            let info = ImageInfo::new(
                (self.width as i32, self.height as i32),
                ColorType::RGBA8888,
                AlphaType::Premul,
                None,
            );
            gpu_flush();
            let _ = surface.read_pixels(&info, buf, self.width as usize * 4, (0, 0));
        }
    }

    fn with_canvas<R>(&mut self, draw: impl FnOnce(&Canvas) -> R) -> R {
        let (width, height) = (self.width, self.height);
        let clips = self.clips.clone();
        let run = |canvas: &Canvas| -> R {
            if clips.is_empty() {
                return draw(canvas);
            }
            canvas.save();
            for clip in &clips {
                canvas.clip_rect(
                    SkRect::from_ltrb(clip.left(), clip.top(), clip.right(), clip.bottom()),
                    ClipOp::Intersect,
                    false,
                );
            }
            let output = draw(canvas);
            canvas.restore();
            output
        };
        let result = match self.inner.get_mut() {
            Inner::Cpu(cpu) => {
                cpu.image = None;
                let info = ImageInfo::new(
                    (width as i32, height as i32),
                    ColorType::RGBA8888,
                    AlphaType::Premul,
                    None,
                );
                let mut surface = Surface::new_raster_direct(
                    &info,
                    cpu.data.as_mut_slice(),
                    Some(width as usize * 4),
                    None,
                )
                .expect("CPU pixmap must form a valid Skia raster surface");
                run(surface.canvas())
            }
            Inner::Gpu(surface) => run(surface.canvas()),
        };
        // Conservative: any canvas access may have changed pixels (or the
        // clip stack), so texture caches keyed on the revision must re-upload.
        self.revision.set(self.revision.get().wrapping_add(1));
        result
    }

    /// Skia image for this pixmap (GPU snapshot or cached raster upload).
    fn skia_image(&self) -> Option<Image> {
        match unsafe { &mut *self.inner.get() } {
            Inner::Cpu(cpu) => {
                if let Some(image) = cpu.image.clone() {
                    return Some(image);
                }
                let info = ImageInfo::new(
                    (self.width as i32, self.height as i32),
                    ColorType::RGBA8888,
                    AlphaType::Premul,
                    None,
                );
                let image = Image::from_raster_data(
                    &info,
                    skia_safe::Data::new_copy(&cpu.data),
                    self.width as usize * 4,
                )?;
                cpu.image = Some(image.clone());
                Some(image)
            }
            Inner::Gpu(surface) => {
                // Make pending draws (including nested GPU pixmaps) visible to
                // the snapshot before another surface samples it.
                gpu_flush();
                Some(surface.image_snapshot())
            }
        }
    }

    // ---- tiny-skia-compatible drawing API ----

    /// Fill the whole image with `color`, replacing every pixel.
    pub fn fill(&mut self, color: Color) {
        self.with_canvas(|canvas| {
            canvas.clear(to_skia_color(color));
        });
    }

    pub fn fill_rect(
        &mut self,
        rect: Rect,
        paint: &Paint,
        transform: Transform,
        mask: Option<&Mask>,
    ) -> Option<()> {
        let skpaint = to_skia_paint(paint);
        let skrect = SkRect::from_ltrb(rect.left(), rect.top(), rect.right(), rect.bottom());
        let matrix = to_skia_matrix(transform);
        self.with_canvas(|canvas| {
            let saved = begin_mask(canvas, mask)?;
            canvas.save();
            if !transform.is_identity() {
                canvas.concat(&matrix);
            }
            canvas.draw_rect(skrect, &skpaint);
            canvas.restore();
            if saved {
                canvas.restore();
            }
            Some(())
        })
    }

    pub fn fill_path(
        &mut self,
        path: &Path,
        paint: &Paint,
        fill_rule: FillRule,
        transform: Transform,
        mask: Option<&Mask>,
    ) -> Option<()> {
        let mut skpath = to_skia_path(path)?;
        skpath.set_fill_type(match fill_rule {
            FillRule::Winding => PathFillType::Winding,
            FillRule::EvenOdd => PathFillType::EvenOdd,
        });
        let skpaint = to_skia_paint(paint);
        let matrix = to_skia_matrix(transform);
        self.with_canvas(|canvas| {
            let saved = begin_mask(canvas, mask)?;
            canvas.save();
            if !transform.is_identity() {
                canvas.concat(&matrix);
            }
            canvas.draw_path(&skpath, &skpaint);
            canvas.restore();
            if saved {
                canvas.restore();
            }
            Some(())
        })
    }

    pub fn stroke_path(
        &mut self,
        path: &Path,
        paint: &Paint,
        stroke: &Stroke,
        transform: Transform,
        mask: Option<&Mask>,
    ) -> Option<()> {
        let skpath = to_skia_path(path)?;
        let mut skpaint = to_skia_paint(paint);
        skpaint.set_style(PaintStyle::Stroke);
        skpaint.set_stroke_width(stroke.width);
        skpaint.set_stroke_miter(stroke.miter_limit);
        skpaint.set_stroke_cap(match stroke.line_cap {
            LineCap::Butt => PaintCap::Butt,
            LineCap::Round => PaintCap::Round,
            LineCap::Square => PaintCap::Square,
        });
        skpaint.set_stroke_join(match stroke.line_join {
            LineJoin::Miter | LineJoin::MiterClip => PaintJoin::Miter,
            LineJoin::Round => PaintJoin::Round,
            LineJoin::Bevel => PaintJoin::Bevel,
        });
        let matrix = to_skia_matrix(transform);
        self.with_canvas(|canvas| {
            let saved = begin_mask(canvas, mask)?;
            canvas.save();
            if !transform.is_identity() {
                canvas.concat(&matrix);
            }
            canvas.draw_path(&skpath, &skpaint);
            canvas.restore();
            if saved {
                canvas.restore();
            }
            Some(())
        })
    }

    pub fn draw_pixmap(
        &mut self,
        x: i32,
        y: i32,
        source: PixmapRef<'_>,
        paint: &PixmapPaint,
        transform: Transform,
        mask: Option<&Mask>,
    ) -> Option<()> {
        let image = source.pixmap.skia_image()?;
        let matrix = to_skia_matrix(transform);
        let opacity = paint.opacity.clamp(0.0, 1.0);
        let blend = blend_mode(paint.blend_mode);
        let sampling = match paint.quality {
            FilterQuality::Nearest => SamplingOptions::from(FilterMode::Nearest),
            FilterQuality::Bilinear | FilterQuality::Bicubic => {
                SamplingOptions::from(FilterMode::Linear)
            }
        };
        self.with_canvas(|canvas| {
            let saved = begin_mask(canvas, mask)?;
            let mut skpaint = skia_safe::Paint::default();
            skpaint.set_alpha_f(opacity);
            skpaint.set_blend_mode(blend);
            canvas.save();
            if !transform.is_identity() {
                canvas.concat(&matrix);
            }
            canvas.draw_image_with_sampling_options(
                &image,
                (x as f32, y as f32),
                sampling,
                Some(&skpaint),
            );
            canvas.restore();
            if saved {
                canvas.restore();
            }
            Some(())
        })
    }

    /// Multiply every premultiplied channel by `alpha`. Runs on whichever
    /// device backs the pixmap, so fading a GPU surface needs no readback.
    pub fn fade(&mut self, alpha: f32) {
        let mut paint = skia_safe::Paint::default();
        paint.set_alpha_f(alpha.clamp(0.0, 1.0));
        paint.set_blend_mode(skia_safe::BlendMode::DstIn);
        self.with_canvas(|canvas| {
            canvas.draw_paint(&paint);
        });
    }

    /// Blend an 8-bit coverage bitmap (for example a fontdue glyph) with a
    /// solid colour. GPU pixmaps draw the glyph through a Skia A8 image.
    pub fn blend_coverage(
        &mut self,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        coverage: &[u8],
        color: Color,
    ) {
        if width == 0 || height == 0 || coverage.len() < width * height {
            return;
        }
        let Some(image) = a8_image(coverage, width, height) else {
            return;
        };
        let skcolor = to_skia_color(color);
        let mut skpaint = skia_safe::Paint::default();
        skpaint.set_color(skcolor);
        self.with_canvas(|canvas| {
            canvas.draw_image(&image, (x as f32, y as f32), Some(&skpaint));
        });
    }

    /// Copy a premultiplied RGBA buffer into this pixmap at `(x, y)`.
    pub fn blend_rgba(
        &mut self,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        pixels: &[u8],
    ) {
        if width == 0 || height == 0 || pixels.len() < width * height * 4 {
            return;
        }
        let info = ImageInfo::new(
            (width as i32, height as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None,
        );
        let Some(image) =
            Image::from_raster_data(&info, skia_safe::Data::new_copy(pixels), width * 4)
        else {
            return;
        };
        self.with_canvas(|canvas| {
            canvas.draw_image(&image, (x as f32, y as f32), None);
        });
    }

    /// Draw this pixmap into an OpenGL framebuffer (for example an EGL window
    /// surface's default framebuffer 0) with a single GPU blit.
    pub fn present_to_framebuffer(&self, width: i32, height: i32, fboid: u32) -> bool {
        let Some(image) = self.skia_image() else {
            return false;
        };
        GPU.with(|gpu| {
            let mut borrow = gpu.borrow_mut();
            let Some(context) = borrow.as_mut() else {
                return false;
            };
            // The caller may have bound this FBO and changed GL state outside
            // Skia (the compositor's Smithay renderer does exactly that).
            context.reset(None);
            let target = backend_render_targets::make_gl(
                (width, height),
                None,
                0,
                FramebufferInfo {
                    fboid,
                    format: gpu::gl::Format::RGBA8.into(),
                    ..Default::default()
                },
            );
            let Some(mut surface) = gpu::surfaces::wrap_backend_render_target(
                context,
                &target,
                SurfaceOrigin::BottomLeft,
                ColorType::RGBA8888,
                None,
                None,
            ) else {
                return false;
            };
            let canvas = surface.canvas();
            canvas.clear(SkColor::TRANSPARENT);
            let src = SkRect::from_iwh(image.width(), image.height());
            let dst = SkRect::from_iwh(width, height);
            let mut paint = skia_safe::Paint::default();
            paint.set_blend_mode(skia_safe::BlendMode::Src);
            canvas.draw_image_rect(
                &image,
                Some((&src, skia_safe::canvas::SrcRectConstraint::Fast)),
                dst,
                &paint,
            );
            let _ = context.flush_and_submit();
            true
        })
    }

    // ---- PNG helpers ----

    pub fn decode_png(data: &[u8]) -> Result<Self, GfxError> {
        let image = image::load_from_memory(data).map_err(|e| GfxError(e.to_string()))?;
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let mut raw = rgba.into_raw();
        premultiply(&mut raw);
        let size = IntSize::from_wh(width, height)
            .ok_or_else(|| GfxError("invalid PNG dimensions".into()))?;
        Self::from_vec(raw, size).ok_or_else(|| GfxError("invalid PNG pixel buffer".into()))
    }

    pub fn load_png(path: impl AsRef<FsPath>) -> Result<Self, GfxError> {
        let bytes = std::fs::read(path).map_err(|e| GfxError(e.to_string()))?;
        Self::decode_png(&bytes)
    }

    pub fn save_png(&self, path: impl AsRef<FsPath>) -> Result<(), GfxError> {
        let mut data = self.copy_rgba();
        unpremultiply(&mut data);
        let image = image::RgbaImage::from_raw(self.width, self.height, data)
            .ok_or_else(|| GfxError("invalid pixmap dimensions".into()))?;
        image.save(path).map_err(|e| GfxError(e.to_string()))
    }
}

/// Borrowed view passed to [`Pixmap::draw_pixmap`].
pub struct PixmapRef<'a> {
    pixmap: &'a Pixmap,
}

pub fn to_skia_color(color: Color) -> SkColor {
    let c = color.to_color_u8();
    SkColor::from_argb(c.alpha(), c.red(), c.green(), c.blue())
}

fn to_color4f(color: Color) -> Color4f {
    let c = color.to_color_u8();
    Color4f::new(
        f32::from(c.red()) / 255.0,
        f32::from(c.green()) / 255.0,
        f32::from(c.blue()) / 255.0,
        f32::from(c.alpha()) / 255.0,
    )
}

fn to_skia_matrix(transform: Transform) -> skia_safe::Matrix {
    skia_safe::Matrix::new_all(
        transform.sx,
        transform.kx,
        transform.tx,
        transform.ky,
        transform.sy,
        transform.ty,
        0.0,
        0.0,
        1.0,
    )
}

fn to_skia_path(path: &Path) -> Option<SkPath> {
    let mut builder = SkPathBuilder::new();
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => builder.move_to((p.x, p.y)),
            PathSegment::LineTo(p) => builder.line_to((p.x, p.y)),
            PathSegment::QuadTo(a, b) => builder.quad_to((a.x, a.y), (b.x, b.y)),
            PathSegment::CubicTo(a, b, c) => {
                builder.cubic_to((a.x, a.y), (b.x, b.y), (c.x, c.y))
            }
            PathSegment::Close => builder.close(),
        };
    }
    Some(builder.detach())
}

fn tile_mode(mode: SpreadMode) -> TileMode {
    match mode {
        SpreadMode::Pad => TileMode::Clamp,
        SpreadMode::Reflect => TileMode::Mirror,
        SpreadMode::Repeat => TileMode::Repeat,
    }
}

fn gradient_shader(
    stops: &[GradientStop],
    mode: SpreadMode,
    transform: Transform,
    linear: Option<(Point, Point)>,
    radial: Option<(Point, f32)>,
) -> Option<skia_safe::Shader> {
    let colors: Vec<Color4f> = stops.iter().map(|s| to_color4f(s.color)).collect();
    let positions: Vec<f32> = stops.iter().map(|s| s.position).collect();
    let colors = gradient::Colors::new(&colors, Some(&positions), tile_mode(mode), None);
    let gradient = gradient::Gradient::new(colors, gradient::Interpolation::default());
    let matrix = (!transform.is_identity()).then(|| to_skia_matrix(transform));
    if let Some((start, end)) = linear {
        gradient::shaders::linear_gradient(
            ((start.x, start.y), (end.x, end.y)),
            &gradient,
            matrix.as_ref(),
        )
    } else if let Some((center, radius)) = radial {
        gradient::shaders::radial_gradient(((center.x, center.y), radius), &gradient, matrix.as_ref())
    } else {
        None
    }
}

fn to_skia_paint(paint: &Paint) -> skia_safe::Paint {
    let mut out = skia_safe::Paint::default();
    out.set_anti_alias(paint.anti_alias);
    out.set_blend_mode(blend_mode(paint.blend_mode));
    match &paint.shader {
        Shader::SolidColor(color) => {
            out.set_color(to_skia_color(*color));
        }
        Shader::LinearGradient(gradient) => {
            if let Some(shader) = gradient_shader(
                &gradient.stops,
                gradient.mode,
                gradient.transform,
                Some((gradient.start, gradient.end)),
                None,
            ) {
                out.set_shader(shader);
            }
        }
        Shader::RadialGradient(gradient) => {
            if let Some(shader) = gradient_shader(
                &gradient.stops,
                gradient.mode,
                gradient.transform,
                None,
                Some((gradient.start, gradient.radius)),
            ) {
                out.set_shader(shader);
            }
        }
        Shader::_Phantom(_) => {}
    }
    out
}

fn blend_mode(mode: BlendMode) -> skia_safe::BlendMode {
    use skia_safe::BlendMode as Sk;
    match mode {
        BlendMode::Clear => Sk::Clear,
        BlendMode::Source => Sk::Src,
        BlendMode::Destination => Sk::Dst,
        BlendMode::SourceOver => Sk::SrcOver,
        BlendMode::DestinationOver => Sk::DstOver,
        BlendMode::SourceIn => Sk::SrcIn,
        BlendMode::DestinationIn => Sk::DstIn,
        BlendMode::SourceOut => Sk::SrcOut,
        BlendMode::DestinationOut => Sk::DstOut,
        BlendMode::SourceAtop => Sk::SrcATop,
        BlendMode::DestinationAtop => Sk::DstATop,
        BlendMode::Xor => Sk::Xor,
        BlendMode::Plus => Sk::Plus,
        BlendMode::Modulate => Sk::Modulate,
        BlendMode::Screen => Sk::Screen,
        BlendMode::Overlay => Sk::Overlay,
        BlendMode::Darken => Sk::Darken,
        BlendMode::Lighten => Sk::Lighten,
        BlendMode::ColorDodge => Sk::ColorDodge,
        BlendMode::ColorBurn => Sk::ColorBurn,
        BlendMode::HardLight => Sk::HardLight,
        BlendMode::SoftLight => Sk::SoftLight,
        BlendMode::Difference => Sk::Difference,
        BlendMode::Exclusion => Sk::Exclusion,
        BlendMode::Multiply => Sk::Multiply,
        BlendMode::Hue => Sk::Hue,
        BlendMode::Saturation => Sk::Saturation,
        BlendMode::Color => Sk::Color,
        BlendMode::Luminosity => Sk::Luminosity,
    }
}

/// Set up an optional device-space mask clip. `Ok(true)` means the caller must
/// restore the canvas, `Ok(false)` means no mask, and `None` means an empty
/// mask (nothing should be drawn).
fn begin_mask(canvas: &Canvas, mask: Option<&Mask>) -> Option<bool> {
    let Some(mask) = mask else {
        return Some(false);
    };
    let path = mask.path.as_ref()?;
    canvas.save();
    canvas.clip_path(path, ClipOp::Intersect, mask.anti_alias);
    Some(true)
}

fn a8_image(coverage: &[u8], width: usize, height: usize) -> Option<Image> {
    let info = ImageInfo::new(
        (width as i32, height as i32),
        ColorType::Alpha8,
        AlphaType::Premul,
        None,
    );
    Image::from_raster_data(&info, skia_safe::Data::new_copy(coverage), width)
}

fn premultiply(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

fn unpremultiply(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    #[test]
    fn fade_scales_every_premultiplied_channel() {
        let mut pixmap = Pixmap::new_raster(2, 2).unwrap();
        pixmap.fill(Color::WHITE);
        pixmap.fade(0.5);
        assert!(pixmap.data().iter().all(|&v| (126..=129).contains(&v)));
        pixmap.fade(0.0);
        assert!(pixmap.data().iter().all(|&v| v == 0));
    }
}
