# Shell integration

## How the built-in shell is hosted

`compositor/harmony-compositor/src/shell.rs` defines `ShellHost`. It owns:

- the loaded `HarmonyConfig`,
- the `ApplicationRuntime` and its catalog,
- a `ShellSnapshot` built from the catalog, config, clock, and window state,
- `ShellUi` (fonts/icon cache) and the latest rendered buffers and hit regions.

`ShellHost` contains no Wayland protocol state. On each redraw,
`HarmonyState::sync_shell_windows()` copies running/active app IDs into the
snapshot, `refresh_clock()` updates time/date, and `ensure_buffers()` re-renders
when the output size or a shell revision changes.

The taskbar, launcher, and Control Center are **not** `wlr-layer-shell`
surfaces and are not a separate client. They are RGBA pixmaps composited
directly by the compositor's renderer. External layer-shell clients are
supported separately (see below).

## Rendering z-order

Smithay expects elements in front-to-back order. The compositor currently
provides:

1. taskbar (when not fullscreen),
2. launcher/Control Center overlay (when not fullscreen),
3. external `wlr-layer-shell` surfaces on `Overlay` and `Top`,
4. ordinary windows from the `Space`,
5. external layer-shell surfaces on `Bottom` and `Background`,
6. wallpaper.

The taskbar is above the overlay so the launcher cannot hide it; this matches
the hit-test precedence in `ShellHost::hit_test`. The built-in shell is hidden
while any window is fullscreen. External layer-shell surfaces are still drawn
in fullscreen; their visibility is controlled by their own layer, not by the
built-in shell policy.

## Supported pointer and keyboard behaviour

- Taskbar clicks: launcher, search area (opens the launcher), app activation
  (raise/focus or launch/restore), and the status cluster (opens Control
  Center).
- Launcher: pointer hover/selection, launch cells, search focus is implied by
  the open launcher, page arrows and page dots when results exceed one page.
  Typing uses the compositor keyboard filter; arrows/Tab move selection,
  Enter launches, Escape closes, Backspace edits, PageUp/PageDown change page.
- Control Center: toggles for dark mode, Do Not Disturb, and taskbar edge are
  persisted to config. The "Media" tile and the information card explicitly
  state that the service is unavailable; they perform no action.
- Launcher opens on `Super_L`/`Super_R` when no overlay is open. Alt+F4 asks
  the focused window to close.
- The shell consumes pointer and keyboard input while it owns the point or
  overlay. Input does not fall through to windows under the taskbar or scrim.

Keyboard focus for external layer-shell surfaces is **not implemented**: a
click can hit a layer surface and the pointer is routed, but this compositor
does not give layer surfaces the keyboard focus. This is a known protocol
completeness gap.

## Layer-shell support

The `zwlr_layer_shell_v1` protocol is implemented for external clients:
`new_layer_surface` maps the surface with its namespace on the output,
`layer_destroyed` removes it, and input routing checks `Overlay`/`Top` before
windows and `Bottom`/`Background` after. Layer surfaces are also included in
the render element list now. Arrangement is delegated to Smithay's layer map
and re-run on resize; there is no extra custom exclusive-zone policy or
hotplug handling, and only one output exists.

## Scaling and sizing

The output is created with scale factor 1.0 in the nested backend, and the
shell buffer is rendered at the winit window size in pixels. The fractional
scale and viewporter protocols are registered for clients, but there is no
multi-monitor or dynamic-fractional-scale shell layout yet. A 4K output will
therefore get a physically larger shell rather than a DPI-scaled one unless
this code is extended.

## Configuration and app launch path

`harmony-core` parses and validates TOML. The shell quick actions call
`ShellHost` methods that update both the live config and the snapshot, then
`save_atomic()`. Launches go through `ApplicationRuntime::build_command` /
`launch`, which use parsed `.desktop` argv (no shell) and set
`WAYLAND_DISPLAY`, `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=Harmony`,
`XDG_SESSION_DESKTOP=harmony`, and `HARMONY_DESKTOP=1`.

Unknown window app IDs may not match a catalog entry. Such windows remain
managed and visible but may not appear correctly grouped or labelled on the
taskbar; there is no PID-based fallback heuristic, so a taskbar tile for an
unmatched app ID is not guaranteed.

## Not integrated yet

- No D-Bus service, notification daemon, portals, system tray, or media
  controls.
- No `xdg-activation`, idle inhibition, lock screen, or session shutdown.
- No GTK/Qt/Electron specific restyling or toolkit hooks.
