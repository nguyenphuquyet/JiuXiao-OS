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

- The shell is rendered by `jiuxiao-ui` into RGBA pixmaps with `tiny-skia`,
  `fontdue`, and `resvg`. It is not a GPU widget toolkit.
- The compositor uploads shell pixmaps as memory render buffers and composites
  them with the EGL/GLES renderer alongside client surfaces.
- The taskbar, launcher, and Control Center scenes are rebuilt in software
  when the snapshot changes; the compositor repaints only on demand. The
  nested winit path is a development backend, so its pacing is not
  representative of a future DRM/KMS presentation path.
- Each repaint submits the whole output as damage. There is no occlusion
  culling or dirty-region scheduling yet. Backdrop blur is cached and used only
  behind the launcher and window previews; window-preview thumbnails reuse one
  scene snapshot.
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
