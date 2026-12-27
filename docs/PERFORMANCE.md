# Performance

No performance measurement of Harmony Desktop exists yet. The compositor has
not been run, so there is no frame time, latency, CPU, memory, or power data.
This page records the budgets and the measurement plan instead of inventing
numbers.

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

- The shell is rendered by `harmony-ui` into RGBA pixmaps with `tiny-skia`,
  `fontdue`, and `resvg`. It is not a GPU widget toolkit.
- The compositor uploads shell pixmaps as memory render buffers and composites
  them with the EGL/GLES renderer alongside client surfaces.
- The taskbar, launcher, and Control Center scenes are rebuilt in software
  when the snapshot changes; the compositor also requests a redraw each winit
  iteration. The Nested winit path is a development backend, so its pacing is
  not representative of a future DRM/KMS presentation path.
- A damage tracker is wired into the redraw path, but no occlusion culling,
  blur, cached layer effects, or animation scheduler exists.
- Wallpaper is a generated gradient, not a decoded photograph. The
  configuration schema has a `wallpaper` path field, but no image loader is
  implemented in this milestone, so the generated wallpaper is always used
  (in previews and in the compositor).

## Measurement plan (not yet executed)

1. Build release on Linux: `cargo build --release -p harmony-compositor`.
2. Record frame pacing from presentation feedback and compositor timestamps
   with real GTK/Qt/Electron/Wayland test clients.
3. Measure idle CPU when nothing changes, and memory after a fixed workload.
4. Profile shell redraws (taskbar hover, launcher search, Control Center
   toggles) separately from client composition.
5. Add regression thresholds only after stable baselines exist on named
   hardware and driver versions.

## Software preview generation

`cargo run -p harmony-ui --example render_preview -- docs/screenshots` is an
offline render of four fixed scenes. It is used for design review, not as a
performance or frame-rate measurement, and it does not exercise the
compositor.
