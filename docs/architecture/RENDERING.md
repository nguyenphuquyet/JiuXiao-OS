# Rendering

## Pipeline

```text
harmony-ui (tiny-skia + fontdue + resvg)
        │  premultiplied RGBA pixmap
        ▼
MemoryRenderBuffer::from_slice (Fourcc::Abgr8888)
        │  uploaded by GlesRenderer
        ▼
OutputDamageTracker::render_output(elements, clear colour)
        │  front-to-back element list
        ▼
winit nested surface (EGL/GLES)
```

Client windows are rendered by Smithay's `WaylandSurfaceRenderElement` through
`space_render_elements`; layer-shell surfaces use `AsRenderElements` for
`LayerSurface`. Shell memory elements are uploaded from the pixmaps produced
by `harmony-ui`.

## Element order

The render list is constructed front-to-back: taskbar, launcher/Control Center
overlay, `Overlay`/`Top` layer-shell surfaces, windows, `Bottom`/`Background`
layer-shell surfaces, wallpaper. Fullscreen hides the built-in shell
(taskbar and overlay); external layer surfaces remain.

The `MemoryRenderBuffer` for the wallpaper is full-output and opaque, so the
damage tracker has an opaque base. The shell taskbar and overlay are
translucent; blending is done by the GLES renderer. The current winit loop
reports the full window as damage each frame and requests a redraw after each
frame; damage tracking is wired but not yet exploited for partial updates.

## Shell materials

The taskbar tint is `harmony_core::material`-derived and alpha-blended with the
configured opacity. The launcher scrim is a translucent dark gradient over the
wallpaper; it is **not** a backdrop blur. The Control Center panel is an opaque
near-white/near-dark rounded rectangle with a drawn drop shadow. Palette,
alpha, radius, and spacing values live in `harmony-ui` themes/tokens and
`harmony-core` material tokens.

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

`harmony-ui::render_wallpaper` generates an opaque gradient with radial colour
blobs and a top sheen, in light and dark variants. The config schema has a
`wallpaper` field, but this milestone has no image loader; the generated
wallpaper is always used.

## Presentation and frame callbacks

After each rendered frame the compositor calls `send_frame` for every mapped
window and layer surface with the elapsed time, and flushes clients.
There is no `wp_presentation` feedback protocol, no explicit pacing beyond the
winit backend, and no measured frame time. The nested backend is a development
target only.

## Scale

The nested output is created at scale 1.0. Shell pixmaps are sized to the winit
window pixel size. Fractional-scale/viewporter globals exist for clients, but
the shell itself does not yet have DPI-aware layout.
