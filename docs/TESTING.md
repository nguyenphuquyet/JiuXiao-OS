# Testing

This page records what was actually run, on which host, and what remains
unverified. Results below are from 2026-12-27 on the Windows 10 host described
in [`ENVIRONMENT.md`](ENVIRONMENT.md).

## Host test results

| Crate | Tests | Result | Log |
|---|---:|---|---|
| `harmony-core` | 31 | passed | [`test-reports/2026-12-27-host-tests.log`](test-reports/2026-12-27-host-tests.log) |
| `harmony-ui` | 25 | passed | same |
| `harmony-sdk` | 6 | passed | same |
| `harmony-runtime` | 3 | passed | same |
| `harmony-cli` | 5 | passed | same |
| **Total** | **70** | **70 passed, 0 failed** | |

Run them with:

```sh
cargo test
```

`harmony-compositor` is not a default workspace member and has no host unit
tests. Its only check so far is the Linux-target type-check below.

What the host tests cover:

- Config defaults, migration, validation, and atomic save.
- `.desktop` discovery, tokenization, no-shell launch plans, Exec field codes,
  desktop filtering, TryExec, catalog lookup and matching.
- Icon lookup and an original monogram fallback.
- Motion/material/token invariants and palette contrast.
- Software rendering: wallpaper size/opacity, taskbar hit regions, launcher
  cells and pagination, empty search state, overflow, Control Center only
  exposing real actions.
- SDK metadata, permissions, API-level rejection, request validation, and
  `UnavailableIntegration` returning errors instead of fake success.
- Runtime argv construction, `WAYLAND_DISPLAY`/`XDG_*` environment, terminal
  wrapping without a shell, and explicit missing-app/missing-terminal errors.
- CLI manifest validation, path-traversal rejection, future API rejection,
  slug rules, and that every bundled template manifest validates.

## Linux target check

```sh
cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor
```

Result: exit 0, no warnings. Log:
[`test-reports/2026-12-27-linux-check.log`](test-reports/2026-12-27-linux-check.log).

Limitations: this is `cargo check`, not `cargo build`. No Linux executable was
linked or run, no Wayland client connected, and no protocol handler was
exercised. Do not describe the compositor as "working" until a Linux run is
recorded.

## CLI end-to-end smoke test

Run on the host with the `rust-sdk` template, the generated project outside the
repository (under `H:\target\cli-smoke\smoke-app`):

```sh
harmony templates
harmony create "Smoke App" --template rust-sdk --dir H:\target\cli-smoke\smoke-app
harmony doctor H:\target\cli-smoke\smoke-app
harmony build  H:\target\cli-smoke\smoke-app
harmony run    H:\target\cli-smoke\smoke-app
harmony package H:\target\cli-smoke\smoke-app --prepare-only
```

Observed:

- `create`, `doctor`, `build`, `run`, and `package --prepare-only` all exited 0.
- `run` printed the application metadata, SDK/API versions, theme, and
  lifecycle events.
- `package --prepare-only` staged `dist/arch/app`, `app.desktop`, and a
  generated `PKGBUILD` containing real SHA-256 checksums for the staged files
  (not `SKIP`); the generated package was inspected after the checksum change.
- During the first attempt `harmony_root` leaked a Windows verbatim path
  (`//?/E:/...`) into the generated `Cargo.toml`. This was fixed in the CLI
  (`clean_path`) and the smoke test was repeated from `create`; the second run
  produced `E:/HarmoneyOS Dessktop Linux/sdk/harmony-sdk`.

The `examples/hello-sdk` project was also built and run with Cargo: exit 0.

Additional template smoke tests on the same host:

- `system-integrated` (template): `harmony create`, `build`, and `run` all
  exited 0. The program printed that `system_info` and `notify` are
  unavailable, which is the intended behaviour of `UnavailableIntegration` —
  it demonstrates explicit failure, not working notifications.
- `rust-qt-qml`: after rendering the template into a temporary project,
  `cargo build --release --manifest-path core/Cargo.toml` exited 0 and produced
  `librq_app_core.a`. This validates only the Rust static library and its C
  ABI symbol; the CMake/Qt bridge was not configured or linked.

### Not smoke-tested

- Qt/QML, file-manager, and settings templates, and the Qt half of
  `rust-qt-qml` (Qt 6 and CMake/Qt runtime are not installed on the host).
  QML was reviewed by inspection only; one definite bug (`padding` on a
  `Label` in the file-manager footer) was found and replaced with a Rectangle
  footer. Other QML/C++ issues may remain.
- `harmony install` (needs `pacman`).
- `harmony package` without `--prepare-only` (needs `makepkg`).
- Arch packaging for Harmony Desktop itself.

## Formatting and lint status

`cargo fmt --all -- --check` could not run because the installed toolchain has
no `cargo-fmt.exe` (`rustfmt` component is not installed). `cargo clippy` was
not run either. No formatting or lint claim is made for this milestone.

## Reproducing the tests

```sh
cargo test --workspace --exclude harmony-compositor
cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor
```

The second command needs the Linux target installed
(`rustup target add x86_64-unknown-linux-gnu`). Include the log files in any
report that cites them; do not cite test counts from memory.

## What is missing from the test strategy

- No automated Wayland client tests or virtual-output/headless compositor
  tests yet.
- No runtime test under Linux for focus, pointer/keyboard routing,
  move/resize, maximize/fullscreen/minimize, popups, clipboard, or launching
  from the shell.
- No Qt/Electron/GTK compatibility matrix executed.
- No visual-regression metric. The preview renders verify determinism only
  indirectly; see [`design/COMPARISON_REPORTS/README.md`](design/COMPARISON_REPORTS/README.md).
- No fuzzing of `.desktop` parsing, config decoding, or protocol input.
- No packaging test (`makepkg`, install, uninstall, upgrade).
