# harmony-ui

Reusable Harmony Desktop shell and application UI primitives. The crate
renders to premultiplied RGBA pixmaps that the compositor uploads as GPU
textures; it does not open a Wayland connection or capture the desktop.

## Module layout

```text
framework/harmony-ui/
├── src/
│   ├── components/     shell scenes and shell hit regions
│   ├── window/         decoration policy and window-chrome tokens
│   ├── navigation/     keyboard/grid navigation helpers
│   ├── controls/       vector glyphs, drawing primitives, icon cache
│   ├── dialogs/        modal dialog contract (planned; no fake UI)
│   ├── themes/         light/dark palettes and accent resolution
│   ├── typography/     embedded Inter faces, measuring, text rendering
│   └── tokens/         material/motion/spacing/radius facade
├── examples/
│   └── render_preview.rs
└── Cargo.toml
```

The module tree matches the project structure requested by the owner; the
`src/` directory is the conventional Rust location for those modules.

## Current components

- `ShellUi::render_taskbar`: full-width translucent taskbar with a circular
  launcher button, hairline divider, unfilled search entry, pinned/running
  application group, active/running indicators, a Do Not Disturb bell, and
  clock/date plus the Control Center button. A compact layout is used below
  760 px.
- `ShellUi::render_overlay`: launcher grid and the Control Center. The Control
  Center is a 2×2 tile grid for Dark mode, Do Not Disturb, Taskbar edge, and an
  explicit non-interactive **Media — Not available** tile, followed by an
  information card that lists unconnected services. Only real persisted
  actions are clickable.
- `ShellUi::render_wallpaper`: original built-in gradient wallpaper. The config
  schema reserves a `wallpaper` path, but no image loader is implemented.
- `IconCache`: XDG icon lookup (PNG/SVG) with an original monogram fallback.
- `navigation`: clamped list/grid focus movement for keyboard use.
- `window`: CSD/SSD negotiation policy that never claims unsupported SSD.

## Deliberate limitations

- No fake backdrop blur: the current launcher uses a translucent scrim until
  the compositor's blur pass is implemented in phase 9.
- No fake network/audio/Bluetooth tiles: the Control Center exposes only
  controls that modify real persisted configuration, and labels media as
  unavailable.
- Qt/QML is not used for this MVP shell; see
  [`docs/architecture/SHELL_INTEGRATION.md`](../../docs/architecture/SHELL_INTEGRATION.md).

## Preview

From the repository root:

```sh
cargo run -p harmony-ui --example render_preview -- docs/screenshots
```

Preview images use explicit sample data and are not screenshots of a running
compositor.
