# harmony-core

Platform-independent building blocks shared by the compositor and shell. This
crate never opens a Wayland display, talks to D-Bus, or renders pixels, which
keeps its behaviour unit-testable on any host.

## Modules

| Module | Contents |
|---|---|
| `config` | `HarmonyConfig` schema, defaults, legacy migration, validation, TOML decode, atomic save. Path: `$XDG_CONFIG_HOME/harmony-desktop/config.toml`. |
| `apps` | XDG `.desktop` discovery and parsing, localized-name handling, Exec tokenization without a shell, field codes, `TryExec`, session filtering, `ApplicationCatalog`, desktop-ID matching. |
| `material` | Material/tint tokens for taskbar, Control Center, notifications, widgets; sanitization and opacity helpers. |
| `motion` | Duration/easing tokens, reduced-motion sampling. |

Fonts are embedded in `harmony-ui` from `assets/fonts/`; icon lookup lives in
`harmony-ui`.

## Verification

31 host tests cover config migration/save, `.desktop` parsing and discovery,
catalog matching, token invariants, and icon lookup. Run:

```sh
cargo test -p harmony-core
```

The config schema includes `wallpaper`, but no image loader consumes it yet;
the shell always renders its generated gradient wallpaper.
