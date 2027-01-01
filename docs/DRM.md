# DRM/KMS backend

JiuXiao's compositor can present either through Smithay's nested `winit`
backend or directly on a Linux DRM/KMS output. The native path was measured on
the Arch development VM (VMware `vmwgfx`, virtual `Virtual-1` display) in two
configurations: without 3D acceleration, where the GLES renderer runs on Mesa
`llvmpipe`, and with VMware SVGA3D hardware GL. Both paths are documented
under Verification below.

## Running it

Build the compositor on Linux:

```sh
cargo build --release -p jiuxiao-compositor
```

Choose a backend explicitly, or let `auto` decide:

```sh
# Nested inside an existing Wayland or X11 session.
jiuxiao-compositor --backend winit

# Take over one DRM/KMS output from an active TTY/seat session.
jiuxiao-compositor --backend drm

# auto: winit when WAYLAND_DISPLAY or DISPLAY is set, DRM otherwise.
jiuxiao-compositor
```

`--backend drm` expects a normal user session on an active seat, with
`/dev/dri/card*` and `/dev/input/*` available through `libseat`/logind. Start
it from a TTY login on the seat, not as root and not over an SSH session
(which has no local seat). Another compositor holding the same CRTC must
release DRM master first; switching to the compositor's VT does that.

In the recorded VM run, `tty1` was running Weston and an otherwise-unused
`tty2` had no login shell. The compositor was therefore started on `tty2` as a
transient logind session (`systemd-run -p PAMName=login -p TTYPath=/dev/tty2`)
and `chvt 2` made that VT active. That is a test setup, not a packaged display
manager session.

No `smithay-drm-extras` crate is used. Connector scanning, CRTC selection and
mode choice are implemented in `backend/drm.rs` against the DRM control API
re-exported by Smithay 0.7.1.

## Presentation pipeline

- `backend/udev.rs` opens a `LibSeatSession`, enumerates primary and secondary
  GPUs with `UdevBackend`, creates `libinput` devices, and follows logind
  pause/activate and DRM hotplug events.
- `backend/drm.rs` opens the selected card, creates `DrmDevice::new(fd, false)`
  (so Smithay selects atomic modesetting when available and falls back to
  legacy otherwise), then creates a `GbmDevice`, an EGL display/context and a
  `GlesRenderer`.
- One connected connector with a usable mode is selected; the preferred mode
  is used when the driver reports one. A `DrmOutputManager` owns a
  `DrmCompositor` with a GBM allocator and framebuffer exporter.
- Only `Fourcc::Xrgb8888` and `Fourcc::Argb8888` are offered to the primary
  plane, in that order. `FrameFlags::empty()` disables direct scan-out of
  client buffers, so every frame is composed through GLES into the swapchain.
- The output is initialized with no hardware cursor-plane GBM device. The
  cursor is a premultiplied Skia GPU pixmap wrapped as a
  `TextureRenderElement` (with a `MemoryRenderBuffer` CPU fallback) and painted
  topmost in the GLES scene. The cursor texture lives in the shell texture
  cache, so moving the pointer reuses it; damage tracking still covers both
  the old and new cursor rectangles.
- Every compositor shell pixmap (desktop, lock screen, SSD titlebars, Task
  View, overlays, menus, drag feedback and cursor) and every real Wayland
  surface are turned into one front-to-back element list by
  `backend/render.rs`; this scene builder is shared with the winit backend.

Only one output is active at a time. The code contains output removal and
reconciliation paths, but multi-monitor and live hotplug behavior have not
been exercised.

## VBlank pacing and idle redraw

`ActiveOutput` has an `awaiting_vblank` flag. `render_frame` may build a scene
only when the previous frame has been released, and a queued frame is not
followed by another submission until `DrmEvent::VBlank` arrives or the
fallback timeout expires. `frame_submitted()` releases the swapchain slot; it
does not mark the desktop dirty by itself.

The presentation tick runs every ~16 ms, but it only builds a frame when the
shared redraw flag was set by input, a client commit, an output/state change or
the clock/config poll. A static desktop does no rendering. The measured debug
build on `llvmpipe` used 4 CPU ticks over 5 seconds at HZ=100 after the
full-redraw change, about 0.8% of one core while idle.

For virtual drivers that do not deliver VBlank regularly (`simpledrm`, `bochs`,
`cirrus`, and occasionally `vmwgfx` under load), `poll_vblank_timeout` releases
a submitted frame after the current refresh period plus 2 ms and logs one
warning. Subsequent submissions remain on the timer cadence; they do not
overwrite a buffer faster than the display refresh. VT pause clears both
pacing flags, and resume repaints once.

This provides strict page-flip ordering where VBlank arrives and a
refresh-rate-bounded fallback where it does not. Tearing was judged visually
from the VM display; no `wp_presentation` timestamps or instrumented scan-out
measurements were collected.

## Software GL fallback

`detect_software_renderer` queries `GL_RENDERER` through
`GlesRenderer::with_context` / `ffi::RENDERER`. If the string contains
`llvmpipe`, `softpipe` or `swrast`, the compositor sets `software_gl = true`.
In the 2026-12-29 software-only run the VM reported
`llvmpipe (LLVM 23.1.7, 256 bits)`.

When `software_gl` is true:

- **The launcher's multi-pass downsample blur is skipped.** The existing
  launcher blur takes a full-output snapshot and runs four halving downsamples;
  on `llvmpipe` that does not fit a 16.6 ms frame. The launcher panel's own
  translucent fill provides the flat frosted tint instead. Window-preview
  snapshots still use their one-pass cache.
- **Partial damage is disabled with a full-screen clear and redraw.** GBM
  buffer age was unreliable on this virtual driver: partial redraws left black
  `0x000000` rectangles at translucent window edges and across reused
  swapchain slots. Before each `render_frame`, the compositor calls
  `DrmCompositor::reset_buffer_ages()` through `DrmOutput::with_compositor`.
  Age 0 makes Smithay's `OutputDamageTracker` damage the complete output and
  clear every region not covered by an opaque element. Idle redraw is still
  on demand; this changes only the extent of a frame that is already needed.
- **`glFinish` runs after rendering and before `queue_frame`.** `llvmpipe`
  rasterizes on worker threads, so the compositor calls
  `render::finish_software_frame` after `DrmCompositor::render_frame` returns
  and before the frame is queued for page flip. This waits for the workers to
  write every tile, rather than only submitting commands with `glFlush`.
  The winit backend calls the same helper before `submit`.

The hardware-GL branch keeps partial damage and does not add the `glFinish`
stall. It was exercised in the 2026-12-30 VMware SVGA3D run below. The
compositor still does not implement direct scan-out or a hardware cursor
plane.

## What the GPU UI work is not

The UI drawing backend is now `framework/jiuxiao-gfx` (Skia `skia-safe 0.159`)
instead of tiny-skia. Apps present through Wayland-EGL/Skia GPU, the compositor
advertises `zwp_linux_dmabuf_v1`, and every compositor shell surface
(wallpaper, taskbar, taskbar tint, launcher/Control Center overlay, desktop,
lock screen, Task View, server-side titlebar, compositor menus, drag
feedback and cursor) is drawn into Skia GPU surfaces and composed as
`GlesTexture` / `TextureRenderElement`. When the Skia GPU context is
unavailable the same helper uploads the pixmap through
`MemoryRenderBuffer`. Skia's FBO texture has a bottom-left origin, so the
helper adds `Transform::Flipped180` when Smithay samples it. The locked scene
  is built front-to-back with the lock overlay before the opaque wallpaper.
  Shell textures are cached per pixmap `(cache_id, revision)` and reused across
  scene builds; the cache is cleared when the GL context is torn down. Smithay
  and Skia still share one GL context (an intermittent Mesa
`GL_INVALID_OPERATION in glBufferData(no buffer bound)` warning can appear at
startup). There is no `DrawCommand` display-list layer, no SDF
rounded-rect/shadow renderer, no Dual Kawase FBO chain and no GPU
glyph/icon atlas engine. The blur that exists is the launcher/preview snapshot
path described above. That larger redesign remains outstanding; see
[SKIA_GPU.md](SKIA_GPU.md).

## Verification (2026-12-29, llvmpipe software GL)

Environment: Arch VM, VMware `vmwgfx`, 1280 x 800 @ 60 Hz, Mesa 26.3.3
`llvmpipe`, debug compositor built with Smithay 0.7.1.

Evidence:

- [Runtime log](test-reports/2026-12-29-drm-software-gl-runtime.log): software
  renderer detection, `DRM/KMS output initialized ... Virtual-1 ... 1280 x 800
  ... scans_out=[XR24, AR24]`, VBlank fallback warning, VT pause/resume, idle
  CPU sample.
- [Host tests](test-reports/2026-12-29-drm-software-gl-host-tests.log):
  `cargo test --offline` on Windows, 139 passed.
- [Compositor tests](test-reports/2026-12-29-drm-software-gl-compositor-tests.log):
  `cargo test -p jiuxiao-compositor` in the VM, 11 passed.
- [Linux workspace check](test-reports/2026-12-29-drm-software-gl-linux-workspace-check.log):
  `cargo check --workspace` on Arch, exit 0.
- [Clean frame](test-reports/2026-12-29-drm-software-gl.png): visible VM output
  with Settings and File Manager open after pointer movement. A second clean
  frame was inspected after the VT pause/resume round trip, before windows were
  reopened. The earlier black rectangles at window edges were no longer visible
  in the inspected frames.

The compositor was also restarted with the final binary after the
full-damage/`glFinish` change and inspected at startup, with both applications
open, after pointer movement, and after switching `tty2` -> `tty1` -> `tty2`.
No rendering error appeared after the resume. The VT transition itself can
log one page-flip permission failure between the `chvt` and libseat's pause
event; presentation resumes cleanly once DRM master is re-acquired.

## Verification (2026-12-30, VMware SVGA3D hardware GL)

Environment: the same Arch VM with `vmwgfx` on `Virtual-1`, 1280 x 800 @
60 Hz, Mesa 26.3.3, debug compositor. Guest kernel was `7.3.11-arch1-2`.
The host was VMware Workstation 26.5 with an NVIDIA Quadro K600 (Kepler,
driver 472.12).

### Why the earlier VM had no 3D

The VMX already had `mks.enable3d = "TRUE"`, but Workstation did not select a
working 3D renderer. Host MKS logs from the earlier run show the Vulkan
renderer rejecting the K600 (`Pre-Turing Nvidia GPUs not supported at this
time`, `Device supported= no`) and the fallback selecting
`DX11BasicRenderer` with the `GDI` presentation backend. The guest therefore
had no SVGA3D capability and Mesa fell back to `llvmpipe`.

The working VMX forces the OpenGL path:

```
mks.enable3d = "TRUE"
mks.enableDX11Renderer = "FALSE"
mks.enableGLRenderer = "TRUE"
```

With that configuration the host log records:

```
GL Renderer: Starting on "Quadro K600/PCIe/SSE2"
Started Shim3D
MKS-RenderMain: Found Full Renderer: GLRenderer
SVGA3dDevCaps: replayFifo host
cap[  0]: 0x00000001 (3D)
```

The earlier `mks.vk.allowUnsupportedDevices` / `allowUnsupportedDrivers`
keys were not present in the working VMX after restart and are not needed
for this result. This is a host OpenGL-backed virtual GPU, not PCI
passthrough.

### Guest and compositor evidence

The guest kernel reports `Running on SVGA version 2`, a capability list that
includes `3D`, and `Available shader model: SM_5_1X`. `eglinfo` identifies
the `vmwgfx` device as `SVGA3D; build: RELEASE; LLVM;` with OpenGL 4.3 core
and GLES 3.1 (the separate `swrast` device still reports `llvmpipe`).

The compositor selected the hardware branch:

```
GPU renderer detected renderer=SVGA3D; build: RELEASE;  LLVM;
DRM/KMS output initialized (software-composited, GlesRenderer) name=Virtual-1 width=1280 height=800 refresh=60000 scans_out=[DrmFourcc(XR24), DrmFourcc(AR24)]
JiuXiao compositor is ready socket=wayland-1 seat=seat0 backend="drm"
```

The existing `(software-composited, GlesRenderer)` wording describes GLES
composition instead of direct scan-out; it is not the software-GL fallback.
The `GPU renderer detected` line and the `software_gl` flag are the renderer
decision, and multi-pass launcher blur was active.

[Runtime evidence](test-reports/2026-12-30-drm-hardware-gl-runtime.log)
contains the host/guest excerpts, EGL probe, kprobe counts and VT transition
log.

Evidence from the running desktop:

- [Clean frame](test-reports/2026-12-30-drm-hardware-gl.png): Settings and
  File Manager open after a titlebar drag. The moved window and the
  underlying File Manager redraw without black rectangles or stale regions.
- [Hover preview](test-reports/2026-12-30-drm-hardware-gl-preview.png): the
  File Manager taskbar hover card shows a live window thumbnail and close
  button.
- [Launcher blur](test-reports/2026-12-30-drm-hardware-gl-launcher.png): the
  launcher overlay on the hardware GL path, including the multi-pass
  backdrop blur that is disabled on `llvmpipe`.

Measured on this run with two Wayland apps and fcitx5 running:

- A kprobe on `drm_mode_atomic_ioctl` counted 48 calls during hover preview
  (File Manager and Settings), open/close launcher and a 24-step titlebar
  drag. A following 5 s idle window counted 0 calls. The compositor used 13
  CPU ticks over 5 s at HZ=100 (about 2.6% of one core) while idle.
- Relative `ydotool` pointer motion and absolute uinput pointer events both
  moved the compositor cursor; uinput click, drag, hover and launcher
  open/close were exercised.
- Maximize and restore of Settings worked. A VT switch `tty2` -> `tty1` ->
  `tty2` showed the text console on `tty1`, then restored the desktop and a
  taskbar preview. The log recorded `libseat session paused; DRM master
  released` and `libseat session active; DRM master re-acquired`. One
  page-flip permission warning occurred during the switch, as in the
  software run.
- The only other warnings were the startup unprivileged DRM-master and
  unsupported signaled-syncobj messages; neither stopped rendering.

## Known limits

- VMware SVGA3D virtual GL on a single virtual output is verified
  (2026-12-30). Bare-metal PCI GPUs, GPU passthrough, multi-output and hotplug
  are untested.
- The compositor is not yet packaged as a display-manager login session and has
  no XWayland.
- A software cursor costs a GLES draw each frame. There is no hardware cursor
  plane fallback.
- On software GL, each interaction frame is a full-output composite plus a
  blocking `glFinish`. This trades some interaction throughput for correct
  scan-out contents; no release-build frame-time or VRAM budget is claimed.
- The IME stack was not re-verified under the DRM backend in this run; its
  last verified session was the nested backend.
