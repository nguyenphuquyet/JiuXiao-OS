# Skia GPU UI migration

Status: **in progress** on branch `feat/skia-gpu` (2026-12-31), on top of the
1.3.7 and 1.3.8 settings changes. The application windows render through Skia's
GLES backend and present with Wayland-EGL; the compositor-owned shell surfaces
are still Skia CPU-rasterized before GLES composition.

## What changed

- **`framework/jiuxiao-gfx`** replaces `tiny-skia` rasterization with
  `skia-safe 0.159` (feature `gl`). It keeps the subset of the tiny-skia API the
  codebase uses (`Pixmap`, `Paint`, `Shader`, gradients, `Mask`, `PixmapPaint`)
  so the UI component code stays the same. Geometry and colour descriptors
  (`Path`, `Transform`, `Color`, ...) are still the plain data types
  re-exported from tiny-skia; no tiny-skia rasterizer is called.
- A `Pixmap` is a Skia raster surface by default (tests, offline previews and
  the CPU fallback). When a Skia Ganesh `DirectContext` is installed on the
  thread, `Pixmap::new` returns a GPU surface.
- All 29 files that imported `tiny_skia` now import `jiuxiao_gfx`. Typography
  draws fontdue coverage bitmaps as Skia A8 images; SVG icons are still
  rasterized once with `resvg` and uploaded as cached Skia images. The
  file-manager scroll clipping uses Skia clips / `copy_region_from` instead of
  reading pixels back and restoring buffer regions.
- **`framework/jiuxiao-gpu`** creates an EGL/GLES 3 window surface from the
  app's `wl_surface` (`wayland-egl`, `khronos-egl` with the `dynamic` feature),
  installs a Skia GL DirectContext and presents each frame with a GPU blit into
  framebuffer 0 followed by `eglSwapBuffers`. The existing `wl_shm` path
  remains as a fallback when EGL is unavailable and prints one line to stderr.
- **Settings, File Manager, Viewer/Gallery/Music and Terminal** use
  `WaylandGpu` in their draw path.
- **Compositor** advertises `zwp_linux_dmabuf_v1` (formats from
  `GlesRenderer::dmabuf_formats`) and implements `DmabufHandler`, so EGL
  clients can submit dmabuf frames. On the DRM backend the log reports
  `zwp_linux_dmabuf_v1 global advertised`.
- **GitHub Actions** workflow [`.github/workflows/linux-build.yml`](../.github/workflows/linux-build.yml)
  builds on `ubuntu-24.04` with clang/LLVM, ninja, Python 3 and the
  Wayland/EGL/X11 headers, runs `cargo build --locked` for the eight binaries
  and `cargo test --locked --workspace --no-fail-fast`, and uploads the
  binaries plus `build.log`/`test.log`. `skia-bindings` uses a prebuilt Skia
  when the feature configuration matches, otherwise it builds Skia from source
  in the runner.

## Verification in the Arch VM

- `cargo check --workspace` with the Skia facade passed (3m 54s).
- `cargo test --workspace --no-fail-fast` with the Skia CPU path: **187 passed,
  0 failed**. Log: [`test-reports/2026-12-31-jiuxiao-skia-vm-tests.log`](test-reports/2026-12-31-jiuxiao-skia-vm-tests.log).
- VM builds: compositor + Settings **2m 54s, BUILD_RC=0**; File Manager,
  Viewer/Gallery/Music and Terminal **2m 55s, BUILD_RC=0**. Logs:
  [`compositor+settings`](test-reports/2026-12-31-jiuxiao-skia-vm-build-compositor-settings.log),
  [`apps`](test-reports/2026-12-31-jiuxiao-skia-vm-build-apps.log).
- Runtime: compositor session `jiuxiao-drm-139` reported
  `GPU renderer detected renderer=SVGA3D`, `1280x800` on `Virtual-1` and
  `zwp_linux_dmabuf_v1 global advertised`
  ([runtime log](test-reports/2026-12-31-jiuxiao-skia-drm-runtime.log)).
  Settings, File Manager, Gallery and Terminal were launched on `wayland-1`;
  their stderr logs were empty (no wl_shm fallback line). The Settings and
  Terminal processes had `libEGL.so.1`, `libEGL_mesa` and `libwayland-egl`
  mapped. Screenshots:
  [Settings](test-reports/2026-12-31-jiuxiao-skia-settings-gpu.png),
  [File Manager](test-reports/2026-12-31-jiuxiao-skia-file-manager-gpu.png).
- GitHub Actions: the first `feat/skia-gpu` push run
  (`linux-build`, 52997242634) completed successfully in **4m 58s** and
  uploaded `jiuxiao-linux-x86_64-skia-gpu` and `jiuxiao-linux-build-logs`.
  The CI-built binaries were not downloaded into the VM; runtime checks used
  the VM build. The 7402936 app-EGL run failed before compiling because the
  host `Cargo.lock` was stale; the lock was then synced from the VM and run
  52999649880 rebuilt the branch with `--locked`: build, workspace tests and
  artifact upload succeeded in 9m 59s.

## Not done yet

- The compositor-owned UI still uses Skia's **CPU raster** path and uploads
  `MemoryRenderBuffer`s: taskbar, taskbar tint, launcher/Control Center
  overlay, desktop icons and selection, lock screen, server-side titlebar,
  compositor-drawn menus, drag labels/ghosts and cursor bitmaps. To finish the
  GPU UI, these must render into GL textures (or the compositor's own Skia
  GPU surfaces) and enter the Smithay scene as `GlesTexture` /
  `TextureRenderElement` instead of memory buffers.
- There is no display-list / SDF / Dual Kawase renderer redesign: the existing
  component drawing code still rasterizes paths through Skia's SkCanvas.
- The EGL fallback path, bare-metal GPUs, GPU passthrough, multi-output and
  hotplug were not exercised. No release-build frame-time or VRAM measurement
  was taken; Skia's CPU raster tests are not a performance measurement.
- Skia's SVG codec was not enabled; SVG icons still go through `resvg` once.
