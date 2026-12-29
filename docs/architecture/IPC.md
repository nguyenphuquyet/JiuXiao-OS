# IPC and protocol surface

## Wayland globals registered

The compositor's `JiuXiaoState::new` and delegates currently provide:

| Protocol | State |
|---|---|
| `wl_compositor` (+ `wl_subcompositor`) | Registered (Smithay `CompositorState`) |
| `wl_shm` | Registered; shm buffers are the only client buffer path exercised |
| `wl_seat` | Seat, pointer, and keyboard; no touch |
| `wl_output` + `zxdg_output_manager_v1` | Registered; one nested output |
| `xdg_wm_base` | Toplevels and popups; focus, move/resize/maximize/fullscreen/minimize/close |
| `zxdg_decoration_manager_v1` | Always replies **client-side** |
| `zwlr_layer_shell_v1` | External layer surfaces; pointer routing and rendering implemented |
| `wp_fractional_scale_manager_v1` | Registered |
| `wp_viewporter` | Registered |
| `wl_data_device_manager` | Clipboard and drag-and-drop state (Smithay data device) |

**Not registered/implemented:** `wp_presentation`, primary selection,
`zwlr_data_control`, `xdg_activation`, `xdg_idle`/idle inhibit, pointer
constraints/relative pointer, text-input, linux-dmabuf, screencopy, gamma,
DRM leases, session-lock, and any X11/XWayland bridge. Do not assume these
exist on a client compatibility checklist.

## Application runtime and SDK

The only cross-process integration today is standard Wayland plus the
environment contract described in [`../developer/APP_RUNTIME.md`](../developer/APP_RUNTIME.md).
Applications depend on `jiuxiao-sdk` for types, but there is **no live IPC**
that resolves `DesktopIntegration` calls: the only implementation shipped is
`UnavailableIntegration`, which returns `IntegrationError::Unavailable(...)`.
Notifications, file dialogs, clipboard requests, media controls, and settings
changes are therefore contract definitions, not working services.

## Design constraints for the future service layer

If a runtime daemon or D-Bus interface is added, it must:

- mediate every privileged operation with explicit permission checks based on
  the application's declared metadata;
- report denied/unavailable operations as errors, never as fake success;
- avoid exposing compositor internals (window objects, raw config paths) to
  untrusted applications;
- keep the public request/response types in `jiuxiao-sdk` versioned by API
  level.

No candidate protocol (D-Bus vs. another socket design) is finalized. No
invented "JiuXiao IPC" is claimed.

## Compositor-side data flows

- Launching: `ApplicationRuntime` builds a `Command` from a parsed
  `DesktopEntry`, including `Terminal=true` wrapping without a shell, then
  spawns it. Environment includes the session's `WAYLAND_DISPLAY` and
  `XDG_*` values. The child PID is stored for reaping; window matching uses
  Wayland app IDs, not PIDs.
- Config: read/written directly by the in-process shell; no IPC.
- Input: in-process hit regions for the built-in shell; Wayland pointer/keyboard
  events for clients.
