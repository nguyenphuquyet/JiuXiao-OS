# Skia GPU UI migration

Status: **in progress** (2026-12-31), on top of the 1.3.7 and 1.3.8 settings
changes. The application windows render through Skia's GLES backend and present
with Wayland-EGL. The compositor's wallpaper, taskbar, taskbar tint and
launcher/Control Center overlay are now drawn into Skia GPU surfaces and enter
the Smithay scene as `GlesTexture` / `TextureRenderElement`; the remaining
shell surfaces are still CPU-rasterized.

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
- **Compositor shell GPU path.** After binding its `GlesRenderer`, the winit or
  DRM backend installs a Skia DirectContext for the current EGL context
  (`jiuxiao_gpu::install_skia_default`). `ShellBuffers` keeps the wallpaper,
  taskbar, taskbar tint and overlay as `Pixmap`s. `backend/render.rs` wraps a
  GPU pixmap into a temporary FBO on a Smithay `GlesTexture`, lets Skia blit
  the surface into it (`Pixmap::present_to_framebuffer`) and submits a
  `TextureRenderElement`. When the Skia GPU context is unavailable, the same
  helper falls back to `MemoryRenderBuffer::from_slice`.
- Static art that is drawn or pixel-edited before being uploaded into a GPU
  shell surface (the Launchpad/Task View tiles, monogram fallbacks, the
  hand-drawn taskbar avatar and the Wi-Fi level cutout) starts from
  `Pixmap::new_raster` and is then uploaded. This avoids both the empty nested
  image seen when drawing a GPU-backed pixmap into another GPU surface through
  `draw_pixmap` and the GPU->CPU readback that `data()`/`data_mut()` triggers
  on a GPU pixmap. The underlying nested GPU-to-GPU sampling issue is not
  fixed.
- Smithay's renderer and Skia share the compositor's GL context, so the
  compositor resets Skia's cached GL state before each `prepare_frame` and
  before the FBO blit in `Pixmap::present_to_framebuffer`
  (`jiuxiao_gfx::reset_gpu_context` / `context.reset`). The vertically mirrored
  taskbar seen on the first frame of the initial GPU-shell implementation was
  not reproduced in the fresh sessions captured after these changes.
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
- Shell GPU runtime: session `jiuxiao-drm-158` (final GPU-shell build) ran the
  compositor with SVGA3D, `zwp_linux_dmabuf_v1` advertised and Settings
  presented without a wl_shm fallback; its log is
  [`test-reports/2026-12-31-jiuxiao-shell-gpu-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-shell-gpu-drm-runtime.log).
  A fresh session `jiuxiao-drm-159` was captured before any pointer input and
  showed the taskbar upright from the first frame; the screenshot is
  [`test-reports/2026-12-31-jiuxiao-shell-gpu.png`](test-reports/2026-12-31-jiuxiao-shell-gpu.png).
  The build log is
  [`test-reports/2026-12-31-jiuxiao-shell-gpu-build.log`](test-reports/2026-12-31-jiuxiao-shell-gpu-build.log).
- Final workspace test run after the shell GPU, static-art and GL-state fixes:
  **187 tests, 0 failed** (Skia CPU path): log
  [`test-reports/2026-12-31-jiuxiao-shell-gpu-tests.log`](test-reports/2026-12-31-jiuxiao-shell-gpu-tests.log).
- GitHub Actions: the first `feat/skia-gpu` push run
  (`linux-build`, 52997242634) completed successfully in **4m 58s** and
  uploaded `jiuxiao-linux-x86_64-skia-gpu` and `jiuxiao-linux-build-logs`.
  The CI-built binaries were not downloaded into the VM; runtime checks used
  the VM build. The 7402936 app-EGL run failed before compiling because the
  host `Cargo.lock` was stale; the lock was then synced from the VM and run
  52999649880 rebuilt the branch with `--locked`: build, workspace tests and
  artifact upload succeeded in 9m 59s.

## Not done yet

- The compositor-owned desktop icons and selection, lock screen, server-side
  titlebar, task view, compositor-drawn context menus, drag labels/ghosts and
  cursor bitmaps still use Skia's **CPU raster** path and upload
  `MemoryRenderBuffer`s. The GPU shell path also creates fresh shell textures
  while building each scene rather than caching them across frames, so texture
  churn is expected and has not been measured.
- Some VM starts still print one
  `GL_INVALID_OPERATION in glBufferData(no buffer bound)` line from Mesa during
  the first seconds (session `jiuxiao-drm-159` did; session 158 did not), even
  after the FBO and state resets. Rendering is visibly correct in the captured
  sessions, but the shared GL context between Smithay and Skia still needs a
  cleaner ownership split (a shared EGL context or equivalent) to remove the
  warning.
- There is no display-list / SDF / Dual Kawase renderer redesign: the existing
  component drawing code still rasterizes paths through Skia's SkCanvas.
- The EGL fallback path, bare-metal GPUs, GPU passthrough, multi-output and
  hotplug were not exercised. No release-build frame-time or VRAM measurement
  was taken; Skia's CPU raster tests are not a performance measurement.
- Skia's SVG codec was not enabled; SVG icons still go through `resvg` once.
