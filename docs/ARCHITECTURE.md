# Architecture

JiuXiao OS is a small Rust workspace. Each crate has one job, and the
public SDK is deliberately independent of compositor internals.

## Layers

```text
          first-party applications (File Manager today; others planned)
                                │  jiuxiao-sdk contract
                                ▼
  ┌──────────────────────────────────────────────────────────────┐
  │ jiuxiao-compositor (Smithay, nested winit backend today)     │
  │  wayland protocols · window management · input · rendering   │
  │  ShellHost: config + catalog + software shell buffers        │
  └───────────────┬───────────────────────────┬──────────────────┘
                  │ uses                      │ spawns through
                  ▼                           ▼
        ┌──────────────────┐        ┌─────────────────────┐
        │ jiuxiao-ui       │        │ jiuxiao-runtime     │
        │ software scenes  │        │ catalog + launch    │
        │ tokens/themes    │        │ environment/argv    │
        └────────┬─────────┘        └──────────┬──────────┘
                 │                             │
                 └───────────┬─────────────────┘
                             ▼
                    ┌──────────────────┐
                    │ jiuxiao-core     │
                    │ config, .desktop │
                    │ tokens, icons    │
                    └──────────────────┘

  jiuxiao-cli (jiuxiao) ── creates/builds/runs/packages projects, validates
  manifests through jiuxiao-sdk and copies templates.
```

## Crates and responsibilities

| Crate / directory | Responsibility | What it does not do |
|---|---|---|
| `crates/jiuxiao-core` | Config schema, migration, validation, atomic save; XDG `.desktop` parsing/discovery; no-shell launch plans; motion/material tokens; icon lookup | No rendering or Wayland state |
| `framework/jiuxiao-ui` | Software-rasterized RGBA scenes for taskbar, launcher, Control Center, wallpaper, window chrome and File Manager; palette, typography, official HMSymbol catalog and first-party app artwork; navigation helpers; decoration policy tokens | No Wayland connection; not a retained-mode application toolkit; no blur |
| `sdk/jiuxiao-sdk` | Versioned public data types and the `DesktopIntegration` trait; permission and API validation | No runtime implementation of privileged services |
| `runtime/jiuxiao-runtime` | `ApplicationRuntime`: catalog + environment, argv construction, terminal wrapping, controlled environment, spawning | No shell invocation, no DBus activation, no sandbox, no permission mediation |
| `compositor/jiuxiao-compositor` | Wayland compositor, window management, input routing, shell state and rendering integration | No DRM/KMS, no XWayland, no session management |
| `applications/file-manager` | Native Wayland File Manager with XDG locations, tabs/history, search, sorted list/grid views, clipboard operations, trash/delete, previews, recent files and desktop entry | No SDK service integration, sandbox, removable-media abstraction or translation layer yet |
| `tools/jiuxiao-cli` | `jiuxiao create/build/run/package/install/doctor/templates` | Does not install itself; packaging is cargo-only today |

## Compositor startup (nested backend)

1. `main` creates a calloop `EventLoop` and a wayland-server `Display`.
2. `JiuXiaoState::new` registers the Wayland globals listed in
   [`architecture/IPC.md`](architecture/IPC.md), creates the seat and keyboard,
   binds a `WAYLAND_DISPLAY` socket, sets `WAYLAND_DISPLAY` and (before catalog
   discovery) `XDG_CURRENT_DESKTOP=JiuXiao`.
3. `ShellHost::new` loads `$XDG_CONFIG_HOME/jiuxiao-os/config.toml`
   (default `~/.config/jiuxiao-os/config.toml`, or defaults),
   validates it, discovers `.desktop` entries for this session, and builds the
   initial `ShellSnapshot`.
4. `init_winit` initialises Smithay's winit backend with a GLES renderer,
   creates a single output at the window size, maps it in the `Space`, and
   installs the winit event source.
5. Optional `--command` and `--desktop` arguments spawn one program / launch
   one XDG desktop ID after the socket exists. These are startup conveniences,
   not a general IPC mechanism.
6. On each winit redraw, shell buffers are regenerated if the scene revision
   changed, shell state is synced from the `Space`, and elements are rendered
   with `OutputDamageTracker`.

The compositor is one process. Launched applications are separate,
unprivileged child processes with no handle to compositor memory.

## Shell state and data flow

- **Config:** `jiuxiao-core` reads/writes the TOML file atomically
  (temporary file + rename where supported by the OS). Shell quick actions
  mutate `ShellHost.config` and persist it.
- **Catalog:** `jiuxiao-core::apps::ApplicationCatalog` discovers entries from
  XDG data directories, filtered for the current desktop. `jiuxiao-runtime`
  turns an entry into argv/environment without a shell.
- **Snapshot:** `ShellSnapshot` is the plain-data view of apps, pinned/running
  state, clock, palette, DND, launcher/quick-settings state, and layout
  parameters. `jiuxiao-ui` renders it; it never reads config or the catalog.
- **Rendering:** `ShellUi` returns `Pixmap`s and hit regions. `ShellHost`
  converts them to Smithay `MemoryRenderBuffer`s, which are uploaded by the
  GLES renderer. See [`architecture/RENDERING.md`](architecture/RENDERING.md).
- **Input:** the pointer first leaves the shell when taskbar or an open overlay
  covers the point; otherwise the surface under the pointer is computed from
  layer-shell surfaces and windows (in that z-order). Keyboard shortcuts are
  intercepted before clients while overlays are open or when they are
  compositor bindings. See [`architecture/SHELL_INTEGRATION.md`](architecture/SHELL_INTEGRATION.md)
  and [`architecture/WINDOW_MANAGEMENT.md`](architecture/WINDOW_MANAGEMENT.md).

## Application and SDK boundary

`jiuxiao-sdk` is the public Rust contract: metadata, permissions, theme
snapshot, lifecycle events, and `DesktopIntegration` request types. The
`UnavailableIntegration` implementation returns explicit errors for every
unimplemented service. No first-party application uses a private compositor
API, and no fake success path exists in the SDK.

The native File Manager is the first application outside the SDK-only plan. It
is a normal xdg-shell client that links `jiuxiao-ui` for shared window chrome
and the central symbol catalog, and uses its own Wayland client event loop for
its client-side window. It does not call private compositor internals and does
not yet use an SDK desktop-service layer.

There is **no application-to-runtime IPC channel yet**. Applications launched
by the compositor receive a controlled environment and a `WAYLAND_DISPLAY`
connection; that is the only real integration. The SDK service layer (D-Bus
or another mechanism) is still to be designed; see
[`architecture/IPC.md`](architecture/IPC.md).

## Current architectural limitations

- The built-in shell is **not** a Wayland client and does not use layer-shell.
  It is in-process state rendered to memory buffers. Layer-shell is implemented
  for external clients, including rendering and pointer hit-testing.
- No session manager, systemd unit, lock screen, login, or shutdown flow is
  integrated. `jiuxiao-compositor` is nested and stops when its winit window
  closes.
- Only one output exists. Multi-output/hotplug is not modeled in this
  milestone.
- The software shell recreates full-output pixmaps when its revision changes;
  there is no damage-aware shell invalidation or cached layer compositing yet.
- XWayland does not exist, so many unmodified X11 applications cannot start.
- Shadows, rounded clipping of client surfaces, blur, and animations are not
  implemented. CSD clients draw their own decorations.

These limits are intentional statements of the current code, not a list of
future promises.
