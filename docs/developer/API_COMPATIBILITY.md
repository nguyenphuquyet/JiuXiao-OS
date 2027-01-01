# API compatibility

## Current contract

```text
SDK crate:         jiuxiao-sdk 0.1.0
API_LEVEL:         1
MIN_SUPPORTED:     1
```

`jiuxiao-sdk` is pre-1.0. The API level is an integer negotiated through
`AppMetadata::sdk_api` and `ensure_api_compatible`. The CLI rejects project
manifests targeting an API level outside the supported range.

## Rules

1. A change that old applications can observe as breaking (removed fields,
   changed semantics, new mandatory error paths) increments `API_LEVEL` and
   the SDK crate's minor version.
2. Additive changes (new optional fields, new methods with defaulted
   behaviour, new enum variants in types applications only consume) should be
   documented and may keep the API level; if adding an enum variant would
   break exhaustive client matches, treat it as breaking.
3. `MIN_SUPPORTED_API_LEVEL` moves only when support for an old level is
   deliberately dropped; the release notes must say so.
4. Version strings, IDs, permission ids, and `.desktop` identity must remain
   stable across upgrades.
5. Runtime service availability is independent of API level. A valid API level
   does not promise that a service is implemented; applications must handle
   `IntegrationError::Unavailable` and `PermissionDenied`.

## Toolkit compatibility policy

A single visual treatment is never forced on toolkits that cannot support it.
The current concrete state:

| Client type | Current situation |
|---|---|
| Native Wayland | xdg-shell + JiuXiao clients' own chrome; JiuXiao's first-party clients runtime-tested on nested and DRM |
| GTK | Should use its Wayland backend/CSD; not tested here |
| Qt | Qt 6 Wayland platform plugin observed in the VM with the compositor SSD titlebar (`fcitx5-configtool`); general Qt CSD/SSD behavior not matrix-tested |
| Electron | Must use native Wayland (`--ozone-platform=wayland` / Electron's Wayland switch as supported by its version); no XWayland fallback here; not tested |
| X11-only applications | **Cannot run** — no XWayland |
| Clients requiring SSD | **Supported** — compositor-drawn GPU Skia titlebar (minimize/maximize/close, drag, maximize gesture), exercised with Gallery/Music and Qt `fcitx5-configtool` in the Arch VM; no shadows or focus rings |

The compositor honors `ClientSide` decoration requests and otherwise answers
`ServerSide` (its default); it draws the titlebar itself for SSD windows (see
[`../architecture/WINDOW_MANAGEMENT.md`](../architecture/WINDOW_MANAGEMENT.md)).
There are no shadows, no focus rings, and no window animations. No general
toolkit compatibility matrix has been executed; runtime evidence is limited
to JiuXiao's own Wayland clients and Qt `fcitx5-configtool`. GTK/Electron
behavior was not tested; only Linux-target type-checking and host unit tests
exist for those.

## Protocol compatibility gaps (relevant to applications)

The compositor does not provide `wp_presentation`, primary selection,
`xdg_activation`, relative pointer, pointer constraints, screencopy,
idle-inhibit or an ext-session-lock protocol; the PAM lock screen is built
into the compositor (see [`../LOCK_SCREEN.md`](../LOCK_SCREEN.md)). It does
advertise `zwp_linux_dmabuf_v1`, text-input/input-method/virtual-keyboard,
layer-shell and fractional-scale/viewporter. Applications and toolkits that
require the missing protocols must degrade or are unsupported. See
[`../architecture/IPC.md`](../architecture/IPC.md).

## First-party applications

The first-party apps (Settings, File Explorer, Browser, etc.) do not exist.
`applications/*/README.md` records scope only. When they are built they must
consume the public SDK contract and the runtime's permission checks, not
compositor internals. Until then there is no "app compatibility" to claim.
