# Harmony Desktop

Harmony Desktop is an independent, open-source desktop environment for Arch
Linux. It is built from scratch on Wayland with [Smithay](https://github.com/Smithay/smithay)
and takes visual direction from the design references in
[`docs/references/`](docs/references/). It is **not** affiliated with Huawei and
contains no Huawei proprietary code, assets, logos, or fonts.

The project is at an early, honestly-scoped milestone. The developer platform
(core library, software UI framework, SDK contract, runtime, CLI, templates) is
implemented and tested on the Windows development host. The compositor is
implemented against Smithay 0.7.1 and type-checks for
`x86_64-unknown-linux-gnu`, but it has not yet been linked or run on Linux.
The real Settings, File Explorer, Browser, and other first-party applications
do not exist yet.

## Status at a glance

Updated 2026-12-27. "Host tests" means `cargo test` on the Windows 10
development machine described in [`docs/ENVIRONMENT.md`](docs/ENVIRONMENT.md).

| Area | State | Evidence |
|---|---|---|
| `harmony-core` config, `.desktop` discovery, launch plans, motion/material tokens, icons | Implemented | 31 host tests |
| `harmony-ui` software shell scenes, tokens, themes, typography, controls, window policy | Implemented, not a full application toolkit | 25 host tests; four software previews in [`docs/screenshots/`](docs/screenshots/) |
| `harmony-sdk` public contract | Implemented, runtime services not connected | 6 host tests |
| `harmony-runtime` discovery and launch environment | Implemented | 3 host tests |
| `harmony` CLI and six project templates | Implemented | 5 host tests; generated `rust-sdk` project built and ran end to end |
| `harmony-compositor` nested winit compositor | Type-checked for Linux; **never linked or run** | `cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor` exits 0 with no warnings |
| Shell taskbar/launcher/Control Center rendering and compositor integration | Implemented in code, unverified at runtime | Linux cross-check only |
| Arch packaging for generated applications | Staging implemented, `makepkg`/`pacman` not run | `--prepare-only` smoke test |
| Arch packaging for Harmony Desktop itself | Scaffold only | [`packaging/arch/`](packaging/arch/) |
| Settings, File Explorer, Browser, App Store, System Monitor, other apps | Not implemented | Only scope notes in [`applications/`](applications/) |
| XWayland, server-side decorations, blur, shadows, window animations, DRM/KMS, multi-output, system tray services | Not implemented | See [`docs/roadmap`](docs/ROADMAP.md) |

What has **not** been verified:

- No Linux executable has been linked, installed, or launched from this
  workspace. Every compositor claim is limited to Linux-target type-checking.
- Qt 6/QML, CMake, and Rust+Qt templates have never been configured or built;
  Qt is not installed on the development host.
- No visual-fidelity percentage is claimed. The preview images are offline
  software renders compared against photographed reference material; exact
  pixel matching is neither measured nor achievable without a real display
  capture at a known scale.
- No automatic `.desktop` launch from the compositor has been observed at
  runtime (the launch code is type-checked, the runtime crate is host-tested).

## Quick start

```sh
# Test the host-side crates (compositor is excluded by default)
cargo test

# Run the SDK example (standalone workspace)
cargo run --manifest-path examples/hello-sdk/Cargo.toml

# Regenerate the software shell previews
cargo run -p harmony-ui --example render_preview -- docs/screenshots

# Developer CLI (build first)
cargo build -p harmony-cli
cargo run -p harmony-cli -- templates
cargo run -p harmony-cli -- create "My App" --template rust-sdk
```

On the Linux target, after installing the dependencies listed in
[`docs/BUILDING.md`](docs/BUILDING.md):

```sh
cargo build --release -p harmony-compositor -p harmony-cli
harmony-compositor            # nested inside an existing Wayland or X11 session
```

The compositor is **not** a login session yet. It has no DRM/KMS backend and
must be started from an existing graphical session.

## Repository layout

| Path | Contents |
|---|---|
| [`crates/harmony-core/`](crates/harmony-core/) | Config schema/migration/atomic save, `.desktop` parsing and discovery, token and icon helpers |
| [`framework/harmony-ui/`](framework/harmony-ui/) | Software-rasterized UI primitives and shell scenes |
| [`sdk/harmony-sdk/`](sdk/harmony-sdk/) | Versioned public contract for applications |
| [`runtime/harmony-runtime/`](runtime/harmony-runtime/) | Application discovery and launch environment |
| [`compositor/harmony-compositor/`](compositor/harmony-compositor/) | Smithay Wayland compositor (nested winit backend) |
| [`tools/harmony-cli/`](tools/harmony-cli/) | `harmony` project/build/run/package/diagnose tool |
| [`templates/`](templates/) | Six project templates |
| [`examples/hello-sdk/`](examples/hello-sdk/) | Buildable SDK sample |
| [`applications/`](applications/) | Scope-only placeholders for first-party apps |
| [`packaging/arch/`](packaging/arch/) | Untested scaffold for packaging Harmony Desktop itself |
| [`docs/`](docs/) | Environment, architecture, developer, design, and roadmap documents |

## Documentation

- Project: [Environment](docs/ENVIRONMENT.md) · [Building](docs/BUILDING.md) ·
  [Testing](docs/TESTING.md) · [Performance](docs/PERFORMANCE.md) ·
  [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md)
- Architecture: [Shell integration](docs/architecture/SHELL_INTEGRATION.md) ·
  [Rendering](docs/architecture/RENDERING.md) · [IPC](docs/architecture/IPC.md) ·
  [Window management](docs/architecture/WINDOW_MANAGEMENT.md)
- Developer platform: [Developer docs](docs/developer/README.md) ·
  [SDK](docs/developer/SDK.md) · [UI framework](docs/developer/UI_FRAMEWORK.md) ·
  [App runtime](docs/developer/APP_RUNTIME.md) ·
  [Packaging](docs/developer/PACKAGING.md) ·
  [API compatibility](docs/developer/API_COMPATIBILITY.md)
- Design: [Reference inventory](docs/design/REFERENCE_INVENTORY.md) ·
  [Comparison reports](docs/design/COMPARISON_REPORTS/README.md)

## Visual references

The fourteen supplied references are design inspiration only. They are
inventoried with dimensions and observed component geometry in
[`docs/design/REFERENCE_INVENTORY.md`](docs/design/REFERENCE_INVENTORY.md).
The current shell uses Inter (SIL Open Font License, see
[`assets/fonts/LICENSE-Inter.txt`](assets/fonts/LICENSE-Inter.txt)) as a
visible substitute for the proprietary system font in the references, and
draws simple monogram icons when an XDG icon is missing. The software preview
images are not screenshots of a running desktop.

## License

Project code is MIT licensed; see [`LICENSE`](LICENSE) and
[`THIRD_PARTY.md`](THIRD_PARTY.md) for dependency and font notices.
