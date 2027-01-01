# UI framework (`jiuxiao-ui`)

`framework/jiuxiao-ui` renders JiuXiao OS's **shell** and provides
reusable drawing primitives. It is a software rasterizer: it produces
premultiplied RGBA `tiny_skia::Pixmap`s that the compositor uploads as
textures. It does not open a Wayland connection, create windows, or capture
screens.

It is **not** a complete retained-mode application toolkit. First-party
application UI is planned around the public SDK and the framework; today the
Qt templates use stock Qt styles.

## Module layout

```text
framework/jiuxiao-ui/src/
├── components/   shell scenes: wallpaper, taskbar, launcher, Control Center
├── controls/     vector glyphs, drawing helpers, icon cache
├── themes/       light/dark palettes, accent parsing, taskbar tint
├── typography/   embedded Inter faces, measuring, fitting, drawing
├── tokens/       spacing/radius/motion facade over jiuxiao-core
├── window/       decoration policy and chrome tokens
├── navigation/   clamped list/grid focus movement
└── dialogs/      placeholder contract only (no dialog UI yet)
```

## Quick use

```rust
use jiuxiao_ui::{ShellSnapshot, ShellUi};

let mut ui = ShellUi::new(Vec::new());          // XDG data dirs for icons
let snapshot = ShellSnapshot::sample(false);    // explicit sample data

let wallpaper = ui.render_wallpaper(1440, 900, false).unwrap();
let taskbar = ui.render_taskbar(&snapshot, 1440).unwrap();
let overlay = ui.render_overlay(&snapshot, 1440, 900); // None unless open

// taskbar.pixmap / taskbar.hits, overlay.pixmap / overlay.hits
```

`ShellSnapshot` is plain data: apps (`AppView` with id, name, icon, running
count, active flag), pinned ids, active app, time/date, dark flag, DND, accent,
launcher/quick-settings view state, grid dimensions, icon size, taskbar
geometry/position/opacity, search visibility, text scale, and hover state.

Live code builds it in `ShellHost` from config, catalog, clock, and window
state. The preview example uses `ShellSnapshot::sample`, which is **sample
data for design review**, not a list of implemented applications.

## Rendering functions

| Function | Output |
|---|---|
| `render_wallpaper(w, h, dark)` | Opaque gradient wallpaper (generated; no image loader) |
| `render_taskbar(snapshot, width)` | `TaskbarFrame` with pixmap and hit regions |
| `render_overlay(snapshot, width, height)` | Launcher or Control Center `OverlayFrame`, or `None` |

Overlays cover the full output with a scrim/hit region that closes on outside
click. The compositor draws the taskbar above the overlay so the taskbar stays
usable, and hides both when a window is fullscreen.

## Hit testing and actions

`HitRegion { x, y, width, height, action }` and `hit_test(regions, x, y)`
resolve the topmost action (later regions win). `ShellAction` includes:

```text
OpenLauncher, ActivateApp(id), LaunchApp(id), OpenQuickSettings, CloseOverlay,
ToggleDarkMode, ToggleDoNotDisturb, ToggleTaskbarPosition,
ClearSearch, LauncherPage(delta), Consume
```

The compositor's `ShellHost` interprets these; the UI crate performs no side
effects. The Control Center exposes only toggles that change real persisted
config. Its fourth tile ("Media") and the information card state unavailable
services explicitly rather than drawing dead controls.

## Visual system

- **Taskbar:** translucent tint, circular launcher button, hairline, unfilled
  search entry (hover paints a surface), centered pinned/running apps with a
  divider and an active/running indicator, DND bell, clock/date, and Control
  Center button. No large accent tile behind the active app.
- **Launcher:** translucent dark scrim (no blur), centered rounded search
  field, 8×5 grid by default, selection/hover cards, page arrows and dots when
  results exceed one page, empty-search state.
- **Control Center:** 2×2 compact tiles, an explicit "Media — Not available"
  tile, and an information card listing services not connected in this build.
- **Wallpaper:** original gradient with colour blobs; light and dark variants.

Tokens for spacing, radius, motion and material live in `jiuxiao-core`; palettes
and typography in `jiuxiao-ui`. The shell uses Inter Regular/Medium/SemiBold
(OFL) as a substitute for the reference's proprietary typeface. Icons come
from XDG icon lookup (PNG/SVG via `resvg`) with a deterministic monogram
fallback; the preview images therefore show letter tiles for most sample apps.

## Accessibility and motion

`reduce_motion` and `text_scale` are carried through the snapshot and config; the
shell scales text and the config schema is persisted, but there is no animation
engine, no screen-reader accessibility tree, no high-contrast theme, and no
keyboard focus ring for custom-drawn widgets beyond the launcher's selection
card. `navigation` provides clamped list/grid movement used by keyboard search.

## Window decoration policy

`window` exposes chrome tokens and a CSD/SSD negotiation helper
(`negotiate_decoration`, parameterized by whether the compositor can render
and route server-side chrome). The JiuXiao compositor honors `ClientSide`
requests and draws its own GPU Skia titlebar when a client requests or accepts
`ServerSide`; Gallery/Music media windows and external Qt clients exercise
that path in the VM.

## Dialogs

`dialogs` contains only the contract placeholder. No file picker, message
dialog, or permission prompt UI exists.

## Preview and tests

```sh
cargo run -p jiuxiao-ui --example render_preview -- docs/screenshots
```

This writes four fixed 1440×900 scenes. They are **offline software renders**,
not desktop screenshots. 25 host tests cover wallpaper/taskbar/launcher/quick
settings rendering invariants, hit regions, icon fallback, palette contrast,
navigation, and text drawing.

## Limits

- No blur, acrylic, GPU effects, shadows on client windows, or rounded clipping
  of windows.
- No min/maximize animations; `motion` tokens exist but are unused by the shell.
- No multi-line text layout engine, bidi/shaping beyond the font's simple
  glyph rendering, or input method editor integration.
- No localization; shell strings are English.
- Not reusable as a general app widget toolkit today. Applications should use
  their own toolkit (Qt in the templates) and the SDK contract.
