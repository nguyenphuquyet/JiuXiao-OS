# API compatibility

## Current contract

```text
SDK crate:         harmony-sdk 0.1.0
API_LEVEL:         1
MIN_SUPPORTED:     1
```

`harmony-sdk` is pre-1.0. The API level is an integer negotiated through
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
| Native Wayland | xdg-shell + CSD expected; type-checked, not runtime-tested |
| GTK | Should use its Wayland backend/CSD; not tested here |
| Qt | Wayland platform plugin with CSD; not tested here |
| Electron | Must use native Wayland (`--ozone-platform=wayland` / Electron's Wayland switch as supported by its version); no XWayland fallback here; not tested |
| X11-only applications | **Cannot run** — no XWayland |
| Clients requiring SSD | **No usable decorations** — the compositor only answers ClientSide and draws no frame |

`xdg-decoration` always answers `ClientSide`. There are no server-side
decorations, no shadows, no rounded clipping, and no animations. Toolkits that
draw CSD (GTK, Qt, modern Electron) are the target; they are not restyled by
the compositor. No compatibility matrix has been executed — only Linux-target
type-checking and host unit tests exist.

## Protocol compatibility gaps (relevant to applications)

The compositor does not provide `wp_presentation`, primary selection,
`xdg_activation`, text-input, relative pointer, pointer constraints,
linux-dmabuf, screencopy, idle-inhibit, or session-lock. Applications and
toolkits that require these must degrade or are unsupported. See
[`../architecture/IPC.md`](../architecture/IPC.md).

## First-party applications

The first-party apps (Settings, File Explorer, Browser, etc.) do not exist.
`applications/*/README.md` records scope only. When they are built they must
consume the public SDK contract and the runtime's permission checks, not
compositor internals. Until then there is no "app compatibility" to claim.
