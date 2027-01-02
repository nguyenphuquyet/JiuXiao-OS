# Skia GPU UI migration

Status: **in progress** (2027-01-01), on top of the 1.3.7 and 1.3.8 settings
changes. Application windows render through Skia's GLES backend and present
with Wayland-EGL. Every compositor shell surface — wallpaper, taskbar,
taskbar tint, launcher/Control Center overlay, desktop icons and selection,
lock screen, Task View, server-side titlebars, compositor menus, drag
feedback and the cursor — is drawn into a Skia GPU surface and enters the
Smithay scene as `GlesTexture` / `TextureRenderElement`. A CPU fallback
(`MemoryRenderBuffer`) remains for when the Skia GPU context is unavailable.
There is still no display-list/SDF GPU widget-toolkit redesign (see
[Not done yet](#not-done-yet)).

## GPU-first policy

`JIUXIAO_RENDERER=gpu` is the default for the compositor and the four native
applications. The `GL_RENDERER` of the context in use must not be a software
rasterizer, and Skia must initialize on it; otherwise the DRM device is
rejected (others are tried) or the application exits with status 70.
`JIUXIAO_RENDERER=software` is the explicit opt-in for machines without 3D
support (llvmpipe, CPU upload, `wl_shm`). For the systemd service set it with
`Environment=JIUXIAO_RENDERER=software`.
In its own session the compositor shares the policy with D-Bus and systemd
user activation, so activated services and the apps they start use it too.

- Lost or failing context: after three failed frames the DRM backend rebuilds
  the renderer, shaders, Skia context and shell surfaces (at most twice without
  a good frame), then exits with an error. The nested winit backend exits.
  Applications recreate their context and redraw.
- Diagnostics: `jiuxiao-compositor --gpu-info` prints the verified vendor,
  renderer, version, policy and the CPU upload, readback, allocation failure
  and rebuild counters. Applications log one `backend=skia-gl-egl` line.

This policy layer has not been built or run yet; the verification records
below describe earlier builds. Statements below about a silent CPU fallback
apply only to `JIUXIAO_RENDERER=software`.

### Follow-up (not yet built or run)

- Backdrop blur targets are pooled instead of allocated every frame.
- Text is drawn from a coverage atlas (512 px pages, at most four).
- Skia resends GL state before each flush and allocation, which targets the
  suspected cause of the empty GPU-to-GPU draws (stale state on the shared
  context). `--gpu-info` reports `nested_draw`. The raster workarounds stay
  until this is confirmed on hardware.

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
  (`jiuxiao_gpu::install_skia_default`). Shell state keeps its surfaces as
  `Pixmap`s. `backend/render.rs` wraps a GPU pixmap into a temporary FBO on a
  Smithay `GlesTexture`, lets Skia blit the surface into it
  (`Pixmap::present_to_framebuffer`) and submits a `TextureRenderElement`
  through `shell_element_cached` / `shell_element_sized_cached`, which reuse
  the cached texture described under *Shell texture cache* below. When the
  Skia GPU context is unavailable, the same helper uploads the pixels through
  `MemoryRenderBuffer::from_slice`. This now covers the desktop icons and
  selection, lock screen, server-side titlebars, Task View, compositor menus,
  drag labels/ghosts and the cursor as well as the earlier wallpaper, taskbar,
  taskbar tint and launcher/Control Center overlay.
- **Orientation.** Skia renders into the FBO with the OpenGL bottom-left
  origin, while Smithay samples shell textures with a top-left origin.
  The GPU helpers therefore wrap the texture as
  `TextureBuffer::from_texture(..., Transform::Flipped180, ...)`. The app blit
  to framebuffer 0 bypasses Smithay and keeps the native GL orientation.
- **Lock screen element order.** `build_scene` builds a front-to-back list.
  The lock overlay is pushed before the opaque wallpaper so the dimmed lock UI
  is drawn in front of the wallpaper; previously the wallpaper covered it. A
  generated or configured wallpaper image is likewise the opaque base of the
  scene.
- **Server-side titlebars.** The compositor answers `zxdg_decoration_manager_v1`
  with `ServerSide` by default and respects clients that request `ClientSide`.
  JiuXiao applications that never bind the decoration protocol keep their own
  chrome (`org.jiuxiao.` app IDs), while Gallery/Music media windows
  explicitly request `ServerSide`; other external clients get SSD unless they
  ask for CSD. `decorations.rs` renders the titlebar (title, minimize,
  maximize/restore, close, rounded top corners, hover state) into a Skia
  `Pixmap`; the scene builder submits it above the client surface with
  `shell_element_sized_cached` and the same `Flipped180` correction, including scaled
  copies inside Task View thumbnails. Window bodies are corner-rounded by the
  client-mask shader. Titlebar hit-testing, drag-to-move and double-click
  maximize/restore are routed by the compositor's input handlers.
- **Cursor.** The cursor pixmap is cached with its hotspot and submitted
  through the same GPU texture path (with the memory fallback); it no longer
  uses a CPU `MemoryRenderBuffer` in the normal path.
- **Shell texture cache.** `Pixmap` carries a process-unique `cache_id` and a
  `revision` that any `data_mut()` or `with_canvas()` access bumps. The
  compositor's `ShellTextureCache` (in `JiuXiaoState::shell_textures`, cursor
  included) keys a `GlesTexture` on `(cache_id, revision)`: unchanged pixmaps
  are reused across scene builds without a new FBO blit, a changed revision
  replaces its texture on the next build, entries unused for 120 scene builds
  are dropped by `begin_frame()`, and the cache is cleared when the DRM
  backend tears down the GL context. The revision bump is deliberately
  conservative (every canvas access invalidates), so a repainted pixmap is
  always re-uploaded.
- **Desktop icon startup sync.** `prepare_frame` now calls the same
  `sync_desktop()` used by pointer handling right after `ensure_buffers`, so a
  fresh session scans `~/Desktop` and paints the icon layer on its first frame
  instead of waiting for the first pointer move.
- Static art that is drawn or pixel-edited before being uploaded into a GPU
  shell surface (the Launchpad/Task View tiles, monogram fallbacks, the
  hand-drawn taskbar avatar and the Wi-Fi level cutout) starts from
  `Pixmap::new_raster` and is then uploaded. This avoids both the empty nested
  image seen when drawing a GPU-backed pixmap into another GPU surface through
  `draw_pixmap` and the GPU->CPU readback that `data()`/`data_mut()` triggers
  on a GPU pixmap. Drag ghost cells and similar pre-composited art use the same
  raster-then-upload approach. The underlying nested GPU-to-GPU sampling issue
  is not fixed.
- Smithay's renderer and Skia share the compositor's GL context, so the
  compositor resets Skia's cached GL state before each `prepare_frame` and
  before the FBO blit in `Pixmap::present_to_framebuffer`
  (`jiuxiao_gfx::reset_gpu_context` / `context.reset`). The vertically mirrored
  taskbar seen on the first frame of the initial GPU-shell implementation did
  not recur after the `Flipped180` fix; later sessions showed every shell
  surface upright.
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
- Workspace test after the initial shell GPU, static-art and GL-state fixes:
  **187 tests, 0 failed** (Skia CPU path): log
  [`test-reports/2026-12-31-jiuxiao-shell-gpu-tests.log`](test-reports/2026-12-31-jiuxiao-shell-gpu-tests.log).

### All-shell GPU follow-up (2027-01-01)

- **Build.** The 1.3.9+add sources (SSD titlebar, compositor menus, the
  Open-with chooser and File Manager wiring) were built with
  `cargo build --locked -p jiuxiao-compositor -p jiuxiao-viewer -p jiuxiao-file-manager`:
  **16m 01s, BUILD_RC=0** after the source sync, then 11.91s incremental.
  The final clean compositor after removing temporary pointer logging took
  **4m 13s, BUILD_RC=0**. The temporary logging is not present in the committed
  tree or the final session log.
- **Runtime.** Session `jiuxiao-drm-167` (clean final compositor) reports
  `GPU renderer detected renderer=SVGA3D`, `1280x800` on `Virtual-1`,
  `zwp_linux_dmabuf_v1 global advertised` and
  `JiuXiao compositor is ready socket=wayland-1 seat=seat0 backend="drm"`.
  Log: [`test-reports/2027-01-01-gpu-shell-167-runtime.log`](test-reports/2027-01-01-gpu-shell-167-runtime.log).
- **Clean desktop.** Wallpaper, taskbar, desktop icons and the cursor render
  upright through the GPU path
  ([screenshot](test-reports/2027-01-01-all-gpu-desktop.png) — taken after a
  pointer move, see the note below).
- **Lock screen.** Session `jiuxiao-drm-162`: the lock overlay (clock, date,
  avatar, user name, password field and top-right controls) is visible in
  front of the wallpaper; unlocking with the account password returns to the
  desktop
  ([screenshot](test-reports/2027-01-01-lock-screen-gpu.png)).
- **Task View.** Session `jiuxiao-drm-161`: `Super+Tab` shows the Task View
  with upright window thumbnails and scaled GPU titlebars
  ([screenshot](test-reports/2027-01-01-task-view-gpu.png)).
- **Menus.** Session `jiuxiao-drm-165`: a desktop icon context menu opens at
  the pointer ([screenshot](test-reports/2027-01-01-desktop-menu-at-pointer.png)),
  while the Files taskbar-app menu opened with an off-centre right-click stays
  anchored to the app icon
  ([screenshot](test-reports/2027-01-01-taskbar-menu-anchored.png)).
- **Open-with chooser.** Session `jiuxiao-drm-166`: the new `jiuxiao-viewer
  --open-with` dialog shows its sections (default, suggested, other apps) and
  the “Luôn” / “Chỉ một lần” buttons
  ([screenshot](test-reports/2027-01-01-open-with-chooser.png)). Selecting
  Gallery and pressing “Chỉ một lần” closed the chooser and spawned
  `jiuxiao-gallery <file>`; the Gallery window then showed the compositor SSD
  titlebar upright, with working close control
  ([screenshot](test-reports/2027-01-01-open-with-gallery-ssd.png)). A Qt 6
  `fcitx5-configtool` window in the same session also received the compositor
  SSD titlebar. The right-click “Open with” entry in the desktop menu and File
  Manager both spawn the viewer; File Manager opens the chooser as a separate
  window.
- **Final workspace test.** `cargo test --locked --workspace --no-fail-fast`
  on the final tree: **187 passed, 0 failed** (21 test-result lines, `TEST_RC=0`).
  Log: [`test-reports/2027-01-01-jiuxiao-workspace-tests.log`](test-reports/2027-01-01-jiuxiao-workspace-tests.log).
- **Shell texture cache (session `jiuxiao-drm-168`).** `cargo build --locked
  -p jiuxiao-compositor` passed (`BUILD_RC=0`, **7m 04s**; the incremental
  re-check took 1.54 s; [build log](test-reports/2027-01-01-gpu-shell-168-build.log))
  and the new session ran on SVGA3D. A desktop icon
  menu opened at the pointer and its hover highlight updated after the menu
  pixmap was redrawn; Gallery's SSD titlebar showed the close-button hover
  highlight and the close button exited Gallery cleanly. Workspace test:
  **187 passed, 0 failed**
  ([log](test-reports/2027-01-01-jiuxiao-texture-cache-tests.log)).
  Screenshots:
  [menu hover](test-reports/2027-01-01-shell-texture-cache-menu-hover.png),
  [Gallery SSD](test-reports/2027-01-01-shell-texture-cache-gallery.png),
  [titlebar close hover](test-reports/2027-01-01-shell-texture-cache-titlebar-hover.png);
  runtime log
  [`2027-01-01-gpu-shell-168-runtime.log`](test-reports/2027-01-01-gpu-shell-168-runtime.log).
- **Desktop icon startup sync (session `jiuxiao-drm-169`).** Rebuilt
  `jiuxiao-compositor` in **2m 34s** (`BUILD_RC=0`) with the icon-sync change
  in `prepare_frame`; a fresh DRM session then showed both desktop icons on the
  wallpaper before any pointer event
  ([screenshot](test-reports/2027-01-01-startup-icons-without-pointer.png),
  [runtime log](test-reports/2027-01-01-gpu-shell-169-runtime.log)). Workspace
  test after the fix: **187 passed, 0 failed**
  ([log](test-reports/2027-01-01-jiuxiao-startup-icon-tests.log)).
- **GitHub Actions.** The `main` push of commit `67aa2c0` ran `linux-build`
  successfully (run 53077046622, **1m 48s**; build, workspace tests and
  artifact upload). Earlier `feat/skia-gpu` runs 52997242634 (4m 58s) and
  52999649880 (9m 59s) also succeeded. The texture-cache commit `9c966c1`
  passed as run 53081653126 (`linux-build`, **1m 59s**), and the desktop
  icon-sync commit `8ea9958` passed as run 53083052876 (**1m 45s**).

## Not done yet

- **Texture-cache metrics and invalidation granularity.** Shell textures are
  cached per `(cache_id, revision)`, but there is no hit-rate or upload
  counter and no release-build benchmark, so no measured saving is claimed.
  Every canvas access bumps the revision and the whole pixmap is re-uploaded;
  shell pixmaps are still fully re-rasterized when invalidated (no
  damage-aware partial upload).
- **Shared GL context.** Some VM starts print one
  `GL_INVALID_OPERATION in glBufferData(no buffer bound)` line from Mesa during
  the first seconds, even after the FBO and state resets. Rendering is visibly
  correct in the captured sessions, but the shared GL context between Smithay
  and Skia still needs a cleaner ownership split (a shared EGL context or
  equivalent) to remove the warning.
- **Nested GPU-to-GPU drawing.** Drawing one GPU-backed `Pixmap` into another
  GPU `Pixmap` with `draw_pixmap` can produce an empty result. Pre-composited
  art therefore starts as a raster pixmap and is uploaded; the underlying
  Skia Ganesh nested-surface issue is not fixed.
- **No display-list / SDF / Dual Kawase renderer redesign.** The existing
  component drawing code still rasterizes paths through Skia's SkCanvas. The
  shell emits no retained display list and there is no SDF rounded-rect/shadow
  renderer or GPU glyph/icon atlas.
- **Not exercised:** the EGL fallback path, bare-metal GPUs, GPU passthrough,
  multi-output and hotplug. No release-build frame-time or VRAM measurement
  was taken; Skia's CPU raster tests are not a performance measurement.
- Skia's SVG codec was not enabled; SVG icons still go through `resvg` once.
