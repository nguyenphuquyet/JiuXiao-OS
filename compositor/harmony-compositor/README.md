# harmony-compositor

An independent Wayland compositor built on **Smithay 0.7.1**. The only backend
enabled in this milestone is the nested **winit** backend with EGL/GLES
rendering: it must be started inside an existing Wayland or X11 session. There
is no DRM/KMS backend, no login session, and no XWayland.

**Status: Linux type-check only.** `cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor`
passes with no warnings. The binary has never been linked or run on Linux, no
client has connected, and no visual/interaction claim is backed by a live
session.

## What the code implements

- Wayland globals: `wl_compositor` (+subcompositor), `wl_shm`, `wl_seat`,
  `wl_output` + xdg-output, `xdg_wm_base`, `zxdg_decoration_manager_v1`,
  `zwlr_layer_shell_v1`, `wp_fractional_scale_manager_v1`, `wp_viewporter`,
  and `wl_data_device_manager`.
- Toplevels via `Space<Window>`: focus/raise, interactive move and resize
  grabs, maximize/unmaximize, fullscreen, minimize with taskbar restore,
  close, popups with keyboard/pointer grabs and basic repositioning,
  client-side decorations only.
- Layer-shell surfaces: mapping, input routing, rendering order; keyboard
  focus for layer surfaces is not implemented.
- In-process shell host: config load/save, XDG app discovery via
  `harmony-runtime`, software taskbar/launcher/Control Center buffers from
  `harmony-ui`, hit testing, keyboard search, persisted quick actions (dark
  mode, DND, taskbar edge), clock, app launch.
- Rendering: front-to-back elements (taskbar, overlay, layer-shell, windows,
  wallpaper), damage tracker, GLES renderer, frame callbacks, full-frame
  redraw while the nested backend is active.

## Not implemented

DRM/KMS, libinput/udev, XWayland, server-side decorations, shadows, window
animations, rounded/clipped client corners, backdrop blur, multi-output/
hotplug, D-Bus/system tray/notifications/media services, pointer constraints,
text input, session management, lock screen, shutdown UI, GPU shell rendering.
The shell's runtime service indicators are absent rather than fake.

## Running (intended, unverified)

```sh
cargo build --release -p harmony-compositor   # on Linux with system libs
harmony-compositor                            # inside a Wayland/X11 session
harmony-compositor --command foot
harmony-compositor --desktop org.harmony.files.desktop
```

`--command PROGRAM [ARGS...]` and `--desktop ID` spawn after the socket is
ready. The compositor sets `WAYLAND_DISPLAY` and `XDG_CURRENT_DESKTOP=Harmony`
for its own discovery/launch environment and for children. Logs use `tracing`;
set `RUST_LOG`.

See [`../../docs/architecture/`](../../docs/architecture/) for protocol,
rendering, and window-management details.
