//! GPU compositor effects for client windows.
//!
//! Smithay's stock surface elements draw rectangular textures. JiuXiao clips
//! normal windows to a rounded outer silhouette with a small GLES shader.
//! Backdrop blur is used only behind the launcher and window previews.

use jiuxiao_ui::tokens::RADIUS_WINDOW;
use smithay::{
    backend::renderer::{
        element::{
            surface::{WaylandSurfaceRenderElement, WaylandSurfaceTexture},
            Element, Id, Kind, RenderElement, UnderlyingStorage,
        },
        gles::{
            GlesError, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName,
            UniformType, UniformValue,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
        Texture,
    },
    utils::{Buffer, Physical, Rectangle, Scale, Transform},
};

/// GLES programs compiled once against the active nested renderer.
pub struct RenderEffects {
    window_corner: GlesTexProgram,
    glass: GlesTexProgram,
}

impl RenderEffects {
    pub fn compile(renderer: &mut GlesRenderer) -> Result<Self, GlesError> {
        let corner_uniforms = [
            UniformName::new("uv_rect", UniformType::_4f),
            UniformName::new("dest_size", UniformType::_2f),
            UniformName::new("window_offset", UniformType::_2f),
            UniformName::new("window_size", UniformType::_2f),
            UniformName::new("radius", UniformType::_1f),
        ];
        let window_corner =
            renderer.compile_custom_texture_shader(ROUNDED_WINDOW_SHADER, &corner_uniforms)?;

        let glass_uniforms = [
            UniformName::new("uv_rect", UniformType::_4f),
            UniformName::new("dest_size", UniformType::_2f),
            UniformName::new("window_offset", UniformType::_2f),
            UniformName::new("window_size", UniformType::_2f),
            UniformName::new("radius", UniformType::_1f),
            UniformName::new("tint", UniformType::_4f),
            UniformName::new("texel", UniformType::_2f),
            UniformName::new("blur", UniformType::_1f),
        ];
        let glass = renderer.compile_custom_texture_shader(GLASS_CARD_SHADER, &glass_uniforms)?;

        Ok(Self { window_corner, glass })
    }

    pub fn corner_program(&self) -> GlesTexProgram {
        self.window_corner.clone()
    }

    pub fn glass_program(&self) -> GlesTexProgram {
        self.glass.clone()
    }

}

/// A texture element clipped to the rounded outer rectangle of its window.
///
/// `uv_rect` lets the shader recover the destination-local pixel position even
/// when a client uses a viewport crop. The mask is anti-aliased in fragment
/// space and applied after texture alpha, so corners blend with whatever is
/// behind the window rather than producing black corner artefacts.
pub struct RoundedSurfaceElement {
    inner: WaylandSurfaceRenderElement<GlesRenderer>,
    program: GlesTexProgram,
    window_rect: Rectangle<i32, Physical>,
    radius: f32,
}

impl std::fmt::Debug for RoundedSurfaceElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundedSurfaceElement")
            .field("geometry", &self.inner.geometry(Scale::from(1.0)))
            .field("window_rect", &self.window_rect)
            .field("radius", &self.radius)
            .finish()
    }
}

impl RoundedSurfaceElement {
    pub fn new(
        inner: WaylandSurfaceRenderElement<GlesRenderer>,
        program: GlesTexProgram,
        window_rect: Rectangle<i32, Physical>,
        radius: f32,
    ) -> Self {
        Self {
            inner,
            program,
            window_rect,
            radius,
        }
    }
}

impl Element for RoundedSurfaceElement {
    fn id(&self) -> &Id {
        self.inner.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }

    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        // The rounded corners are transparent, so the element as a whole must
        // not be advertised as opaque to the damage tracker.
        OpaqueRegions::default()
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl RenderElement<GlesRenderer> for RoundedSurfaceElement {
    fn draw(
        &self,
        frame: &mut <GlesRenderer as smithay::backend::renderer::RendererSuper>::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        if let WaylandSurfaceTexture::Texture(texture) = self.inner.texture() {
            if self.inner.transform() == Transform::Normal {
                let texture_size = texture.size();
                let tw = texture_size.w.max(1) as f32;
                let th = texture_size.h.max(1) as f32;
                let uniforms = [
                    Uniform::new(
                        "uv_rect",
                        UniformValue::_4f(
                            src.loc.x as f32 / tw,
                            src.loc.y as f32 / th,
                            src.size.w as f32 / tw,
                            src.size.h as f32 / th,
                        ),
                    ),
                    Uniform::new(
                        "dest_size",
                        UniformValue::_2f(dst.size.w as f32, dst.size.h as f32),
                    ),
                    Uniform::new(
                        "window_offset",
                        UniformValue::_2f(
                            (dst.loc.x - self.window_rect.loc.x) as f32,
                            (dst.loc.y - self.window_rect.loc.y) as f32,
                        ),
                    ),
                    Uniform::new(
                        "window_size",
                        UniformValue::_2f(
                            self.window_rect.size.w as f32,
                            self.window_rect.size.h as f32,
                        ),
                    ),
                    Uniform::new("radius", UniformValue::_1f(self.radius)),
                ];
                // Opaque regions are deliberately empty: the mask can make
                // corner pixels translucent even for an opaque client buffer.
                return frame.render_texture_from_to(
                    texture,
                    src,
                    dst,
                    damage,
                    &[],
                    Transform::Normal,
                    self.inner.alpha(),
                    Some(&self.program),
                    &uniforms,
                );
            }
        }

        // Single-pixel surfaces and rotated buffers have no useful rectangular
        // texture mapping for this mask. Fall back to the stock element so the
        // window remains visible and correct instead of being clipped wrongly.
        self.inner
            .draw(frame, src, dst, damage, opaque_regions)
    }

    fn underlying_storage(&self, _renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        // Scan-out bypass would skip the shader mask.
        None
    }
}

/// A window surface element is either clipped to its window's rounded
/// silhouette or, for popups, drawn with the client's own shape.
#[derive(Debug)]
pub enum WindowRenderElement {
    Surface(WaylandSurfaceRenderElement<GlesRenderer>),
    Rounded(RoundedSurfaceElement),
}

impl Element for WindowRenderElement {
    fn id(&self) -> &Id {
        match self {
            Self::Surface(element) => element.id(),
            Self::Rounded(element) => element.id(),
        }
    }

    fn current_commit(&self) -> CommitCounter {
        match self {
            Self::Surface(element) => element.current_commit(),
            Self::Rounded(element) => element.current_commit(),
        }
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        match self {
            Self::Surface(element) => element.src(),
            Self::Rounded(element) => element.src(),
        }
    }

    fn transform(&self) -> Transform {
        match self {
            Self::Surface(element) => element.transform(),
            Self::Rounded(element) => element.transform(),
        }
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match self {
            Self::Surface(element) => element.geometry(scale),
            Self::Rounded(element) => element.geometry(scale),
        }
    }

    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        match self {
            Self::Surface(element) => element.damage_since(scale, commit),
            Self::Rounded(element) => element.damage_since(scale, commit),
        }
    }

    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        match self {
            Self::Surface(element) => element.opaque_regions(scale),
            Self::Rounded(element) => element.opaque_regions(scale),
        }
    }

    fn alpha(&self) -> f32 {
        match self {
            Self::Surface(element) => element.alpha(),
            Self::Rounded(element) => element.alpha(),
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Self::Surface(element) => element.kind(),
            Self::Rounded(element) => element.kind(),
        }
    }
}

impl RenderElement<GlesRenderer> for WindowRenderElement {
    fn draw(
        &self,
        frame: &mut <GlesRenderer as smithay::backend::renderer::RendererSuper>::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        match self {
            Self::Surface(element) => element.draw(frame, src, dst, damage, opaque_regions),
            Self::Rounded(element) => element.draw(frame, src, dst, damage, opaque_regions),
        }
    }

    fn underlying_storage(&self, renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        match self {
            Self::Surface(element) => element.underlying_storage(renderer),
            Self::Rounded(element) => element.underlying_storage(renderer),
        }
    }
}

/// Logical outer radius for a normal window, or zero for maximized/fullscreen.
pub fn window_radius(fullscreen_or_maximized: bool) -> f32 {
    if fullscreen_or_maximized {
        0.0
    } else {
        RADIUS_WINDOW
    }
}

const ROUNDED_WINDOW_SHADER: &str = r#"
precision mediump float;

//_DEFINES_

uniform sampler2D tex;
uniform float alpha;
uniform vec4 uv_rect;
uniform vec2 dest_size;
uniform vec2 window_offset;
uniform vec2 window_size;
uniform float radius;
varying vec2 v_coords;

void main() {
    vec4 color = texture2D(tex, v_coords);
    vec2 uv = (v_coords - uv_rect.xy) / uv_rect.zw;
    vec2 p = uv * dest_size + window_offset;
    vec2 half_size = window_size * 0.5;
    vec2 q = abs(p - half_size) - (half_size - vec2(radius));
    float distance_to_edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float mask = 1.0 - smoothstep(-0.75, 0.75, distance_to_edge);
    gl_FragColor = color * alpha * mask;
}
"#;

/// A texture (a frozen output snapshot or a live toplevel texture) drawn
/// into an arbitrary destination rectangle with a rounded anti-aliased mask.
/// Unlike `RoundedSurfaceElement`, the destination size is independent of the
/// source size, which is what lets the taskbar draw live window thumbnails.
pub struct RoundedTextureElement {
    id: Id,
    texture: GlesTexture,
    src: Rectangle<f64, Buffer>,
    dst: Rectangle<i32, Physical>,
    window_rect: Rectangle<i32, Physical>,
    radius: f32,
    alpha: f32,
    transform: Transform,
    program: GlesTexProgram,
}

impl std::fmt::Debug for RoundedTextureElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundedTextureElement")
            .field("dst", &self.dst)
            .field("radius", &self.radius)
            .finish()
    }
}

impl RoundedTextureElement {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        texture: GlesTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        radius: f32,
        alpha: f32,
        transform: Transform,
        program: GlesTexProgram,
    ) -> Self {
        Self {
            id: Id::new(),
            texture,
            src,
            dst,
            window_rect: dst,
            radius,
            alpha,
            transform,
            program,
        }
    }

    /// Round the corners of `window_rect` rather than of this layer alone, so
    /// the layers of one surface tree share a single outline.
    pub fn within(mut self, window_rect: Rectangle<i32, Physical>) -> Self {
        self.window_rect = window_rect;
        self
    }
}

impl Element for RoundedTextureElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        CommitCounter::default()
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.src
    }

    fn transform(&self) -> Transform {
        self.transform
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.dst
    }
}

impl RenderElement<GlesRenderer> for RoundedTextureElement {
    fn draw(
        &self,
        frame: &mut <GlesRenderer as smithay::backend::renderer::RendererSuper>::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        let texture_size = self.texture.size();
        let tw = texture_size.w.max(1) as f32;
        let th = texture_size.h.max(1) as f32;
        let uniforms = [
            Uniform::new(
                "uv_rect",
                UniformValue::_4f(
                    src.loc.x as f32 / tw,
                    src.loc.y as f32 / th,
                    src.size.w as f32 / tw,
                    src.size.h as f32 / th,
                ),
            ),
            Uniform::new(
                "dest_size",
                UniformValue::_2f(dst.size.w as f32, dst.size.h as f32),
            ),
            Uniform::new(
                "window_offset",
                UniformValue::_2f(
                    (dst.loc.x - self.window_rect.loc.x) as f32,
                    (dst.loc.y - self.window_rect.loc.y) as f32,
                ),
            ),
            Uniform::new(
                "window_size",
                UniformValue::_2f(
                    self.window_rect.size.w as f32,
                    self.window_rect.size.h as f32,
                ),
            ),
            Uniform::new("radius", UniformValue::_1f(self.radius)),
        ];
        frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            &[],
            self.transform,
            self.alpha,
            Some(&self.program),
            &uniforms,
        )
    }
}

/// One frosted-glass taskbar preview card. The shader samples a single
/// full-output snapshot of everything behind the shell, blurs it with a
/// compact nine-tap kernel, mixes in the theme tint and clips the result to
/// the card's rounded silhouette. No separate blur passes or extra FBOs are
/// needed, so the preview remains cheap on software GL in the VM.
pub struct GlassCardElement {
    id: Id,
    texture: GlesTexture,
    src: Rectangle<f64, Buffer>,
    dst: Rectangle<i32, Physical>,
    window_rect: Rectangle<i32, Physical>,
    radius: f32,
    tint: [f32; 4],
    blur: f32,
    alpha: f32,
    program: GlesTexProgram,
}

impl std::fmt::Debug for GlassCardElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlassCardElement")
            .field("dst", &self.dst)
            .field("radius", &self.radius)
            .field("blur", &self.blur)
            .finish()
    }
}

impl GlassCardElement {
    pub fn new(
        texture: GlesTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        radius: f32,
        tint: [f32; 4],
        blur: f32,
        alpha: f32,
        program: GlesTexProgram,
    ) -> Self {
        Self {
            id: Id::new(),
            texture,
            src,
            dst,
            window_rect: dst,
            radius,
            tint,
            blur,
            alpha,
            program,
        }
    }
}

impl Element for GlassCardElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        CommitCounter::default()
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.src
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.dst
    }
}

impl RenderElement<GlesRenderer> for GlassCardElement {
    fn draw(
        &self,
        frame: &mut <GlesRenderer as smithay::backend::renderer::RendererSuper>::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        let texture_size = self.texture.size();
        let tw = texture_size.w.max(1) as f32;
        let th = texture_size.h.max(1) as f32;
        let uniforms = [
            Uniform::new(
                "uv_rect",
                UniformValue::_4f(
                    src.loc.x as f32 / tw,
                    src.loc.y as f32 / th,
                    src.size.w as f32 / tw,
                    src.size.h as f32 / th,
                ),
            ),
            Uniform::new(
                "dest_size",
                UniformValue::_2f(dst.size.w as f32, dst.size.h as f32),
            ),
            Uniform::new(
                "window_offset",
                UniformValue::_2f(
                    (dst.loc.x - self.window_rect.loc.x) as f32,
                    (dst.loc.y - self.window_rect.loc.y) as f32,
                ),
            ),
            Uniform::new(
                "window_size",
                UniformValue::_2f(
                    self.window_rect.size.w as f32,
                    self.window_rect.size.h as f32,
                ),
            ),
            Uniform::new("radius", UniformValue::_1f(self.radius)),
            Uniform::new(
                "tint",
                UniformValue::_4f(self.tint[0], self.tint[1], self.tint[2], self.tint[3]),
            ),
            Uniform::new("texel", UniformValue::_2f(1.0 / tw, 1.0 / th)),
            Uniform::new("blur", UniformValue::_1f(self.blur)),
        ];
        frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            &[],
            Transform::Normal,
            self.alpha,
            Some(&self.program),
            &uniforms,
        )
    }
}

const GLASS_CARD_SHADER: &str = r#"
precision mediump float;

//_DEFINES_

uniform sampler2D tex;
uniform float alpha;
uniform vec4 uv_rect;
uniform vec2 dest_size;
uniform vec2 window_offset;
uniform vec2 window_size;
uniform float radius;
uniform vec4 tint;
uniform vec2 texel;
uniform float blur;
varying vec2 v_coords;

void main() {
    vec2 step_px = texel * blur;
    vec4 blurred = texture2D(tex, v_coords) * 0.20;
    blurred += texture2D(tex, v_coords + vec2(step_px.x, 0.0)) * 0.12;
    blurred += texture2D(tex, v_coords - vec2(step_px.x, 0.0)) * 0.12;
    blurred += texture2D(tex, v_coords + vec2(0.0, step_px.y)) * 0.12;
    blurred += texture2D(tex, v_coords - vec2(0.0, step_px.y)) * 0.12;
    blurred += texture2D(tex, v_coords + step_px) * 0.08;
    blurred += texture2D(tex, v_coords - step_px) * 0.08;
    blurred += texture2D(tex, v_coords + vec2(step_px.x, -step_px.y)) * 0.08;
    blurred += texture2D(tex, v_coords + vec2(-step_px.x, step_px.y)) * 0.08;
    vec3 glass = mix(blurred.rgb, tint.rgb, tint.a);
    vec2 uv = (v_coords - uv_rect.xy) / uv_rect.zw;
    vec2 p = uv * dest_size + window_offset;
    vec2 half_size = window_size * 0.5;
    vec2 q = abs(p - half_size) - (half_size - vec2(radius));
    float distance_to_edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float mask = 1.0 - smoothstep(-0.75, 0.75, distance_to_edge);
    gl_FragColor = vec4(glass, 1.0) * alpha * mask;
}
"#;
