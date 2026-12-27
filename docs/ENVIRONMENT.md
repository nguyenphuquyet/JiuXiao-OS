# Development environment

This document records the machine and toolchain used for the results in this
repository, so that "tested" has a precise meaning.

## Host

| Item | Value |
|---|---|
| OS | Windows 10 (x64), 8 GB RAM, no administrator rights |
| Linux runtime | None. No Linux kernel, WSL, Wayland session, DRM device, or Linux GPU access |
| Rust | `rustc 1.101.0`, `cargo 1.101.0` |
| Linux check target | `x86_64-unknown-linux-gnu` (installed through rustup) |
| C toolchain for host crates | MinGW-w64 (winlibs) under `C:\harmony-tools\winlibs` |
| Git | 2.56.1 for Windows |
| Qt | Not installed (`qmake6` and `qmake` not found); Qt templates are unbuilt |
| Fonts | Inter Regular/Medium/SemiBold, bundled under `assets/fonts/` |

The workspace lives at `E:\HarmoneyOS Dessktop Linux`. Because the path contains
spaces, the development sessions used a `subst` drive mapping `H:` to the
workspace root for Cargo and MinGW commands. Rust and Cargo homes are local
under the ignored `.toolchains/` directory.

```powershell
$env:RUSTUP_HOME='H:\.toolchains\rustup'
$env:CARGO_HOME='H:\.toolchains\cargo'
$env:CARGO_TARGET_DIR='H:\target'
$env:Path="H:\.toolchains\cargo\bin;C:\harmony-tools\winlibs\mingw64\bin;$env:Path"
Set-Location 'H:\'
```

These paths are specific to the development machine. A fresh checkout only
needs a Rust toolchain (1.85 or newer per `rust-version`) and, for the
compositor build on Linux, the system libraries listed in
[`BUILDING.md`](BUILDING.md).

## What this host can and cannot validate

| Check | Possible here | Result |
|---|---|---|
| Host unit tests for core, UI, SDK, runtime, CLI | Yes | Run and passing; see [`TESTING.md`](TESTING.md) |
| `cargo build`/`run` of generated Rust projects | Yes | Smoke-tested for the `rust-sdk` template |
| Type-check compositor for a Linux target | Yes | Passes (`cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor`) |
| Link a Linux compositor executable | No | Not attempted here; no Linux linker/sysroot |
| Run compositor under Wayland/X11, test clients, focus, rendering | No | Never done |
| Build/run Qt or QML templates | No | Qt 6 SDK/CMake/Qt runtime absent |
| `makepkg`, `pacman`, systemd user service, Wayland session entry | No | None of these tools exist on the host |
| GPU blur/effects, frame timing, idle CPU/RAM | No | No compositor runtime and no reliable GPU in this session |
| Pixel-exact visual comparison against a live desktop | No | Only offline software previews vs. photographed references |

The Linux cross-check is a compile-time check only. It proves the Rust code
type-checks against Smithay 0.7.1 for that target; it does not prove linking,
protocol behaviour, or runtime stability.

Local, machine-specific material is excluded from version control: `.toolchains/`,
`.research/` (reference crops and helper scripts), `target/`, and
`target-linux/`. The repository records the evidence that matters in
[`docs/test-reports/`](test-reports/).
