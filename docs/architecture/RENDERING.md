# Rendering

## Pipeline

```text
jiuxiao-ui (Skia skia-safe + fontdue + resvg)
        │  premultiplied RGBA pixmap (Skia GPU surface in the compositor)
        ▼
Pixmap::present_to_framebuffer into a cached GlesTexture (all compositor shell
surfaces; keyed by pixmap cache_id + revision), or
MemoryRenderBuffer::from_slice when the Skia GPU context is unavailable
(CPU fallback)
        │  TextureRenderElement / MemoryRenderBufferRenderElement
        ▼
OutputDamageTracker::render_output(elements, clear colour)
        │  front-to-back element list
        ▼
winit nested surface (EGL/GLES)
```

Client windows are rendered by Smithay's `WaylandSurfaceRenderElement` through
`space_render_elements`; layer-shell surfaces use `AsRenderElements` for
`LayerSurface`. Every compositor shell pixmap (wallpaper, taskbar, overlays,
desktop icons and selection, lock screen, Task View, SSD titlebars, menus,
drag ghosts and the cursor) is blitted into a Smithay-owned GL texture and
submitted as a `TextureRenderElement` when the Skia GPU context is available.
The texture is cached in `JiuXiaoState::shell_textures` under
`(cache_id, revision)` and reused on later scene builds while the pixmap is
unchanged; `Pixmap` bumps its revision on `data_mut()`/`with_canvas()`, and
cache entries unused for 120 scene builds are dropped.
The same helper uploads the pixmap through `MemoryRenderBuffer` when GPU Skia
is unavailable.

## Render policy

CPU paths above are used only with `JIUXIAO_RENDERER=software`; see
[GPU-first policy](../SKIA_GPU.md#gpu-first-policy).

## Element order

The render list is constructed front-to-back: compositor context menu, taskbar
and launcher/Control Center overlay, `Overlay`/`Top` layer-shell surfaces,
windows, `Bottom`/`Background` layer-shell surfaces, wallpaper. Fullscreen
hides the built-in shell (taskbar and overlay); external layer surfaces
remain. The lock screen is its own list with only the lock overlay and the
wallpaper; the overlay must be pushed before the opaque wallpaper because the
list is front-to-back.

The wallpaper element is full-output and opaque, so the damage tracker has an
opaque base. The shell taskbar and overlay are translucent; blending is done by
the GLES renderer. The current winit loop
reports the full window as damage each frame and requests a redraw after each
frame; damage tracking is wired but not yet exploited for partial updates.

## Shell materials

The taskbar tint is `jiuxiao_core::material`-derived and alpha-blended with the
configured opacity. The launcher scrim is a translucent dark gradient over the
wallpaper; it is **not** a backdrop blur. The Control Center panel is an opaque
near-white/near-dark rounded rectangle with a drawn drop shadow. Palette,
alpha, radius, and spacing values live in `jiuxiao-ui` themes/tokens and
`jiuxiao-core` material tokens.

Fonts are embedded Inter Regular/Medium/SemiBold loaded from `assets/fonts/`.
The references use a proprietary system typeface, so text shape and metrics
are intentionally different. Icons are resolved from XDG icon directories
(PNG/SVG via `resvg`) with an original coloured-monogram fallback.

## CSD, shadows, clipping

- `xdg-decoration` advertises server-side mode by default and answers
  ServerSide for clients that request it or state no preference. External
  clients without a CSD preference get the compositor-drawn SSD titlebar
  (38 px at text scale 1.0, scaled with the text scale); first-party
  `org.jiuxiao.*` applications that never bind `xdg-decoration` keep their own
  chrome, while the Gallery/Music viewer windows explicitly request ServerSide
  and receive the shared titlebar. Clients that request ClientSide draw their
  own chrome.
- The window effects shader rounds the corners of decorated and CSD windows;
  the compositor does not draw window shadows, focus rings, or animations.
- The only shadows are those painted inside the shell scenes (Control Center).
- No window animations or transitions exist.

## Wallpaper

`jiuxiao-ui::render_wallpaper` draws the configured wallpaper image, or a
generated opaque gradient with radial colour blobs and a top sheen, in light
and dark variants.

## Presentation and frame callbacks

After each rendered frame the compositor calls `send_frame` for every mapped
window and layer surface with the elapsed time, and flushes clients.
The nested winit backend is paced by the host's redraw events. The DRM/KMS
backend allows at most one queued frame, waits for the previous buffer's
VBlank, and falls back to a refresh-rate timer when a virtual driver does not
deliver VBlank. On software GL it forces full-output damage, skips the
launcher's multi-pass blur, and calls `glFinish` before page flip. There is
still no `wp_presentation` feedback protocol and no instrumented frame-time
measurement.

## Scale

The nested output is created at scale 1.0. Shell pixmaps are sized to the winit
window pixel size. Fractional-scale/viewporter globals exist for clients, but
the shell itself does not yet have DPI-aware layout.
