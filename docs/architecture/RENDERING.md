# Rendering

## Pipeline

```text
jiuxiao-ui (Skia skia-safe + fontdue + resvg)
        │  premultiplied RGBA pixmap (Skia GPU surface in the compositor)
        ▼
Pixmap::present_to_framebuffer into a GlesTexture (shell: wallpaper, taskbar,
taskbar tint, overlay), or MemoryRenderBuffer::from_slice (remaining surfaces)
        │  TextureRenderElement / MemoryRenderBufferRenderElement
        ▼
OutputDamageTracker::render_output(elements, clear colour)
        │  front-to-back element list
        ▼
winit nested surface (EGL/GLES)
```

Client windows are rendered by Smithay's `WaylandSurfaceRenderElement` through
`space_render_elements`; layer-shell surfaces use `AsRenderElements` for
`LayerSurface`. GPU shell pixmaps are blitted into a Smithay-owned GL texture
and submitted as `TextureRenderElement`; CPU fallback pixmaps are uploaded as
memory elements.

## Element order

The render list is constructed front-to-back: taskbar, launcher/Control Center
overlay, `Overlay`/`Top` layer-shell surfaces, windows, `Bottom`/`Background`
layer-shell surfaces, wallpaper. Fullscreen hides the built-in shell
(taskbar and overlay); external layer surfaces remain.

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

- `xdg-decoration` always answers client-side; no server-side decorations are
  rendered. Clients that support CSD (e.g. GTK, Qt, Electron on Wayland) draw
  their own chrome. Clients that require SSD have no usable window frame.
- The compositor does not draw shadows, focus rings, or rounded clipping for
  client windows.
- The only shadows are those painted inside the shell scenes (Control Center).
- No window animations or transitions exist.

## Wallpaper

`jiuxiao-ui::render_wallpaper` generates an opaque gradient with radial colour
blobs and a top sheen, in light and dark variants. The config schema has a
`wallpaper` field, but this milestone has no image loader; the generated
wallpaper is always used.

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
