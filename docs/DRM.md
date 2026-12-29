# DRM/KMS backend

JiuXiao's compositor can present either through Smithay's nested `winit`
backend or directly on a Linux DRM/KMS output. The native path was measured on
the Arch development VM (VMware `vmwgfx`, virtual `Virtual-1` display) without
3D acceleration, so its GLES renderer runs on Mesa `llvmpipe`.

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
  cursor is a premultiplied RGBA `MemoryRenderBufferRenderElement` painted
  topmost in the GLES scene. The same buffer id moves with the pointer, which
  lets damage tracking cover both the old and new cursor rectangles.
- Shell pixmaps and real Wayland surfaces are turned into one front-to-back
  element list by `backend/render.rs`; this scene builder is shared with the
  winit backend.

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
The VM reports `llvmpipe (LLVM 23.1.7, 256 bits)`.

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
stall. It has not been exercised on a real GPU in this environment. The
compositor still does not implement direct scan-out or a hardware cursor
plane.

## What the GPU UI work is not

The shell UI in `framework/jiuxiao-ui` is still drawn by CPU rasterization
(`tiny-skia`, `fontdue`, `resvg`) into RGBA pixmaps, which are uploaded as
textures and composited by GLES. There is no `DrawCommand` display-list layer,
no SDF rounded-rect/shadow shader, no Dual Kawase FBO blur chain and no GPU
glyph/icon atlas engine. The blur that exists is the launcher/preview snapshot
path described above. That larger redesign remains outstanding.

## Verification (2026-12-29)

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

## Known limits

- Real GPU/EGL/GBM hardware, multi-output, and hotplug are untested; only the
  virtual display and `llvmpipe` were verified.
- The compositor is not yet packaged as a display-manager login session and has
  no XWayland.
- A software cursor costs a GLES draw each frame. There is no hardware cursor
  plane fallback.
- On software GL, each interaction frame is a full-output composite plus a
  blocking `glFinish`. This trades some interaction throughput for correct
  scan-out contents; no release-build frame-time or VRAM budget is claimed.
- The IME stack was not re-verified under the DRM backend in this run; its
  last verified session was the nested backend.
