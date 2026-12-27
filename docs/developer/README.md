# Developer platform

Harmony Desktop currently offers a working **build-time** developer platform:
a public SDK contract crate, a project CLI, six templates, and an application
runtime that discovers `.desktop` entries and launches them without a shell.
The desktop services behind the SDK (notifications, settings writes, file
dialogs, media, clipboard through the runtime) are **not implemented yet**.

Read this page end to end before relying on any template. The honest status of
each piece is listed below.

## Status summary

| Piece | Verified on the development host | Not verified |
|---|---|---|
| `harmony` CLI | `cargo test -p harmony-cli`: 5 tests pass; `create → doctor → build → run → package --prepare-only` smoke-tested for `rust-sdk`; `system-integrated` create/build/run tested | `install`, non-`--prepare-only` packaging, Linux behavior of the CLI itself |
| `rust-sdk` template | Generated project built and ran (release) | Running inside Harmony Desktop's session |
| `system-integrated` template | Built and ran; prints explicit "unavailable" errors | Real notifications/system info (intentionally absent) |
| `rust-qt-qml` template | Rust core built as a static library | CMake configure, Qt bridge, QML at runtime |
| `qt-qml`, `file-manager`, `settings` templates | Manifest validation and inspection only | Compilation, QML runtime, Qt behavior everywhere |
| `harmony-sdk` | 6 unit tests | A runtime that satisfies `DesktopIntegration` |
| `harmony-runtime` | 3 unit tests | Launching from a real compositor session |

## Prerequisites (host)

- Rust 1.85+ (the recorded runs used 1.101.0). On Windows a C linker such as
  MinGW-w64 or MSVC is also needed.
- Linux only for the compositor: see [`../BUILDING.md`](../BUILDING.md).
- Qt 6.5+ and CMake 3.21+ only if you want to try the Qt templates; they are
  currently unverified.

## Build and run the CLI

From the repository root:

```sh
cargo build -p harmony-cli
./target/debug/harmony templates
./target/debug/harmony create "My App" --template rust-sdk
```

The binary is named `harmony` (`harmony.exe` on Windows). `cargo install
--path tools/harmony-cli` also works, but the installed binary does not carry
the templates. It looks for them in `HARMONY_TEMPLATE_DIR`, then
`<prefix>/share/harmony/templates`, then the Cargo build-time repository path.
Set `HARMONY_TEMPLATE_DIR` when running an installed binary.

Generated projects reference the SDK through an absolute path resolved at
`harmony create` time (`HARMONY_ROOT` overrides the repository root). They are
standalone Cargo workspaces and do not need to live inside this checkout, but
they do need the SDK checkout at that path.

## Command reference

```text
harmony create <name> [--template <id>] [--id <reverse.dns.id>] [--dir <path>]
harmony build [project-dir]
harmony run [project-dir] [-- <args>...]
harmony package [project-dir] [--prepare-only]
harmony install [project-dir]
harmony doctor [project-dir]
harmony templates
```

- `create` copies a template, substitutes `{{name}}`, `{{slug}}`, `{{crate}}`,
  `{{id}}`, `{{harmony_root}}`, and refuses to overwrite a non-empty
  destination. Names are ASCII letters, digits, spaces, `.`, `-`, `_`.
- `build` runs `cargo build --release --manifest-path ...` or CMake
  configure/build according to `harmony.toml`.
- `run` builds first, locates `build.artifact` (appending `.exe` on Windows if
  needed), and executes it with arguments after `--`.
- `package` stages an Arch package under `dist/arch/` and runs `makepkg -f` on
  Linux. `--prepare-only` stops after staging.
- `install` runs `pacman -U --noconfirm` on the newest package under
  `dist/arch/`. Linux/Arch only; never run as an unprivileged user expecting
  it to elevate automatically.
- `doctor` prints tool versions, session environment variables, and validates
  the project manifest and required build tool.

## `harmony.toml`

```toml
[application]
id = "org.example.hello"        # required, reverse-DNS style
name = "Hello"                  # required, display name
version = "0.1.0"               # required, contains a dot
description = "..."             # required
icon = "assets/icon.svg"        # optional, relative path
categories = ["Utility"]        # optional
permissions = []                # optional, SDK permission ids (kebab-case)
api = 1                         # optional, default 1
license = "MIT"                 # optional, default MIT

[build]
tool = "cargo"                  # "cargo" or "cmake"
manifest = "Cargo.toml"         # optional, cargo
source_dir = "."                # optional, cmake
build_dir = "build"             # optional, cmake
artifact = "target/release/hello"
```

Validation rejects invalid metadata, unsupported API levels, duplicate
permissions, unknown build tools, and absolute/parent-escaping paths.

## Templates

| ID | Stack | State |
|---|---|---|
| `rust-sdk` | Rust + SDK, Cargo | Built and run on host |
| `system-integrated` | Rust + SDK, explicit permissions, `UnavailableIntegration` | Built and run on host |
| `qt-qml` | Qt 6 / QML, CMake | Unverified (Qt absent) |
| `rust-qt-qml` | Rust static library + Qt 6/QML, CMake | Rust core built; Qt bridge unverified |
| `file-manager` | Qt 6/QML file browser over `QDir` | Unverified; read-only, Qt-only |
| `settings` | Qt 6/QML two-pane scaffold with local `QSettings` | Unverified; does not change desktop settings |

The Qt templates use the Basic style as a neutral starting point, not the
Harmony shell style. They do not integrate with `harmony-sdk` permissions or
runtime services. See [`../../templates/README.md`](../../templates/README.md) for
scope notes and known gaps.

## Rules for contributors

- Never make an unimplemented service return success. Use
  `IntegrationError::Unavailable` or an explicit error.
- Do not read compositor internals or private config files from applications.
  Add a public SDK contract and implement it in the runtime first.
- Do not run `.desktop` `Exec` values through a shell. Launch plans are argv.
- Treat reference images as inspiration, not as assets to copy. Brand names,
  logos, fonts, and proprietary icons in the references are not shipped.
- Record what you actually ran. "It compiles" is not "it works".

## Documentation map

[SDK contract](SDK.md) · [UI framework](UI_FRAMEWORK.md) ·
[Application runtime](APP_RUNTIME.md) · [Packaging](PACKAGING.md) ·
[API compatibility](API_COMPATIBILITY.md)
