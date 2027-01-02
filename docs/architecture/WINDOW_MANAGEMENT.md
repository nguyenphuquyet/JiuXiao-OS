# Window management

## Policy

- **Decorations:** `xdg-decoration` honors a `ClientSide` request and keeps
  the client's own chrome. Otherwise the compositor uses `ServerSide` and
  draws a GPU Skia titlebar (title, minimize, maximize/restore, close, rounded
  top corners, hover, drag-to-move and double-click maximize). JiuXiao apps
  that do not bind the protocol keep their client-drawn chrome unless they
  request `ServerSide` (Gallery/Music media windows do); external clients get
  SSD unless they ask for CSD. No toolkit is forced to restyle its content.
- **Placement:** a position the app asks to restore wins (see below).
  Otherwise dialogs and the first window of a system app (`org.jiuxiao.*`) are
  centred in the usable area (output minus taskbar height), and everything else
  cascades. Usable area respects a taskbar at the top or bottom.
- **Remembered windows:** like Windows, each app decides. System apps store
  position, unmaximized size and maximized state in
  `$XDG_STATE_HOME/jiuxiao-os/windows/<app-id>.toml`
  (`jiuxiao_core::window_state`). Positions travel over the private
  `jiuxiao_placement_v1` protocol (`framework/jiuxiao-protocols`). The
  compositor stores nothing, and only keeps a restored titlebar reachable.
  Dialogs (file chooser, "Open with") and minimized state are not remembered.
  Third-party apps are unaffected unless they use the protocol.
- **Focus:** clicking a window focuses and raises it; closing/deactivating a
  window restores focus to another mapped window. Activation is sent through
  Smithay's xdg toplevel activation data; this compositor does not implement
  `xdg_activation`.
- **Maximize:** fills the usable area. Unmaximize restores the previous
  geometry. CSD windows keep their own headers; SSD windows use the
  compositor-drawn titlebar for dragging and maximize/restore.
- **Fullscreen:** fills the whole output; the built-in shell is hidden and
  pointer input bypasses the built-in taskbar region. External layer surfaces
  remain as described in [`RENDERING.md`](RENDERING.md).
- **Minimize:** removes the window from the `Space`, stores its geometry and
  its taskbar identity, drops focus if it was focused, and can be restored by
  activating the app in the taskbar. Destroying a minimized window is handled
  (the stored entry is removed).
- **Close:** `Alt+F4` sends `xdg_toplevel.close` to the focused window.
- **Popups:** managed by Smithay `PopupManager`; grabs use the popup keyboard
  and pointer grab helpers; popups are repositioned with basic target
  geometry on output resize. Constrained placement is basic.
- **Layer surfaces:** see [`SHELL_INTEGRATION.md`](SHELL_INTEGRATION.md).
  Keyboard focus for layer surfaces is not implemented.

## Taskbar identity

The taskbar groups windows by matching the Wayland `app_id` against the
application catalog (desktop-entry ID / startup class matching in
`jiuxiao-core`). Windows with an unmatched app ID are still mapped and managed
but may not receive a taskbar tile, a label, or minimize-to-taskbar restore.
There is no PID-based fallback.

## Missing window-management features

- No tiling/snapping, window rules, or workspace concept.
- Server-side titlebars exist and are interactive (GPU Skia), and window
  corners are rounded through the client-mask shader. There are no shadows,
  focus-ring drawing, or open/close animations.
- No multi-output placement or hotplug.
- No `xdg_activation`, idle inhibition, or session lock.
- No XWayland, so X11-only applications cannot be mapped.
- Resize/move grabs exist (adapted from Smithay examples) but have only been
  type-checked, never exercised.

## Key bindings implemented in code

| Binding | Action |
|---|---|
| `Super_L` / `Super_R` | Open the launcher when no overlay is open |
| `Alt+F4` | Ask the focused window to close |
| Launcher: text, Backspace, arrows, Tab, Enter, Escape, PageUp/PageDown | Search/select/launch/page/close |
| Control Center: Escape | Close the overlay |

There is no configurable keybinding layer yet.
