# Performance

## Measured baseline (nested winit backend, software rendering)

Measured 2026-12-29 on the Arch Linux development VM (VMware Workstation,
4 vCPU, 1280x800): a debug build running nested inside Weston kiosk
(`--renderer=pixman`). VMware rejects the host GPU for 3D acceleration, so the
compositor's EGL/GLES renderer runs on Mesa `llvmpipe` (CPU rasterization).

| Workload | Result |
|---|---:|
| Idle desktop, no client windows | ~0.25% CPU (2 CPU ticks over 8 s at 100 Hz) |
| Same workload before on-demand redraw | ~96% CPU (`ps` %CPU), continuous 60 Hz repaint |

These are compositor-process figures from one VM, not frame-time budgets for
a DRM/KMS or GPU-backed session. CPU load rises with rendered frames: every
frame is still a full-output composite, so on `llvmpipe` pointer motion over
animating UI remains CPU-bound and can feel laggy even when idle is quiet.

The compositor renders a frame when Wayland clients commit or otherwise
dispatch requests, on input, on resize, and from a timer that polls the clock,
configuration and preview hide deadline (100 ms idle, 16 ms while a hover
preview is about to close). It no longer requests a redraw after every frame.

## Native DRM/KMS baseline (software GL)

Measured 2026-12-29 in the same Arch VM using a debug build on the native
DRM/KMS backend: VMware `vmwgfx` virtual display `Virtual-1`, 1280 x 800 at
60 Hz, Mesa `llvmpipe`, one compositor process.

| Workload | Result |
|---|---:|
| Idle desktop | 4 CPU ticks over 5 s at 100 Hz (~0.8% of one core) |
| VBlank pacing | Real VBlank events are used; the refresh-rate fallback logged once at ~18.7 ms under load |

The native path queues at most one frame and waits for VBlank before composing
the next. The fallback timer releases a late frame after one refresh period
plus 2 ms. Idle CPU is low because a static desktop never requests a frame;
interaction frames on `llvmpipe` are a different workload.

On software GL the launcher's multi-pass blur is skipped, and each needed
frame is a full-output clear/redraw. Before `queue_frame`, the compositor
calls `glFinish` so `llvmpipe` workers finish all tiles before scan-out. These
choices fixed black partial-damage rectangles at translucent window edges on
the virtual driver. They are deliberately not used on the hardware-GL branch,
which keeps partial damage tracking and does not block on `glFinish`.

## Frame budgets

| Refresh rate | Budget per frame |
|---:|---:|
| 60 Hz | 16.67 ms |
| 90 Hz | 11.11 ms |
| 120 Hz | 8.33 ms |
| 144 Hz | 6.94 ms |

These are end-to-end budgets: input handling, shell animation, client texture
import, composition, and presentation must fit inside one frame. A software
rasterized shell can easily consume a large share of that budget or more; it
must be measured before any target is claimed.

## What the current implementation does

- The UI is rendered by `jiuxiao-ui` through `framework/jiuxiao-gfx`
  (`skia-safe 0.159`). By default the surface is Skia's CPU raster (tests and
  previews); app windows use Skia's GLES GPU backend and present through
  Wayland-EGL. The compositor draws every shell surface (wallpaper, taskbar,
  tint, launcher/Control Center overlay, desktop, lock screen, Task View, SSD
  titlebars, menus, drag feedback and cursor) into Skia GPU pixmaps and
  submits them as GLES textures. It is not a display-list/SDF GPU widget
  toolkit yet.
- When the Skia GPU context is unavailable those shell pixmaps fall back to
  `MemoryRenderBuffer`s uploaded as textures and composited by the EGL/GLES
  renderer alongside client surfaces. Shell GPU textures are cached by
  `(cache_id, revision)` and reused across scene builds until the pixmap is
  redrawn (any canvas access bumps the revision); entries unused for 120
  builds are dropped. There are no hit-rate/upload counters or release-build
  measurements yet, so no upload-cache performance claim is made.
- The taskbar, launcher, and Control Center scenes are rebuilt in software
  when the snapshot changes; the compositor repaints only on demand. The
  native DRM/KMS path now adds VBlank-paced presentation with a
  refresh-rate-bounded fallback for virtual drivers.
- The nested winit path submits the whole output as damage. The DRM path uses
  partial damage on hardware GL, but on software GL it forces full-output
  damage and calls `glFinish` before page flip. There is no occlusion culling
  yet. Backdrop blur is cached and used only behind the launcher and window
  previews; window-preview thumbnails reuse one scene snapshot, and the
  launcher multi-pass blur is skipped under software GL.
- Wallpaper uses a bundled image (or a configured path) with a generated
  gradient fallback.

## Further measurement plan

1. Build release on Linux: `cargo build --release -p jiuxiao-compositor`.
2. Record frame pacing from presentation feedback and compositor timestamps
   with real GTK/Qt/Electron/Wayland test clients.
3. Repeat the idle CPU and memory measurements on release builds for named
   hardware and drivers (the nested VM figures above are only a starting point).
4. Profile shell redraws (taskbar hover, launcher search, Control Center
   toggles) separately from client composition.
5. Add regression thresholds only after stable baselines exist on named
   hardware and driver versions.

## Software preview generation

`cargo run -p jiuxiao-ui --example render_preview -- docs/screenshots` is an
offline render of four fixed scenes. It is used for design review, not as a
performance or frame-rate measurement, and it does not exercise the
compositor.
