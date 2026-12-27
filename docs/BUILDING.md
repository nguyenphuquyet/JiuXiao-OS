# Building

## Host-side crates (Windows, macOS, Linux)

The default workspace members are the host-testable crates and tools. The
compositor is a member but is deliberately not a default member because it
needs Linux/Wayland system libraries.

```sh
cargo test                       # core, UI, SDK, runtime, CLI
cargo build -p harmony-cli       # produces target/debug/harmony (harmony.exe on Windows)
cargo run -p harmony-ui --example render_preview -- docs/screenshots
cargo run --manifest-path examples/hello-sdk/Cargo.toml
```

Requirements:

- Rust 1.85 or newer (`rust-version` in `Cargo.toml`). The results in
  [`TESTING.md`](TESTING.md) used 1.101.0.
- A C toolchain for host linking (MSVC or MinGW on Windows, system linker on
  Linux).
- No Qt, CMake, Wayland, or GPU is needed for these commands.

On Windows with a space in the workspace path, use a `subst` drive (see
[`ENVIRONMENT.md`](ENVIRONMENT.md)). This is a local workaround, not a project
requirement.

## Compositor on Linux

`compositor/harmony-compositor` uses Smithay `=0.7.1` with only
`backend_winit`, `wayland_frontend`, and `desktop` features enabled. The winit
backend requires a running Wayland or X11 session on the target machine.

Install the Rust toolchain and the native libraries needed by the winit
backend. On Arch Linux the following are the expected packages; **this list has
not yet been validated by a successful Linux link in this workspace**:

```sh
sudo pacman -S --needed rust cargo pkgconf wayland wayland-protocols \
    libxkbcommon mesa libglvnd libx11 libxcursor libxi libxrandr
```

Then:

```sh
cargo build --release -p harmony-compositor
cargo test -p harmony-core -p harmony-ui -p harmony-sdk -p harmony-runtime -p harmony-cli
```

The first command fails with a linker error if a system library is missing;
adjust the package list against the linker message. This is the expected
first piece of real Linux validation, and it is still outstanding.

### Cross-checking from a non-Linux host

With the Linux target installed:

```sh
cargo check --target x86_64-unknown-linux-gnu -p harmony-compositor
```

This is the only check performed so far for the compositor. It exits 0 with no
warnings as recorded in
[`test-reports/2026-12-27-linux-check.log`](test-reports/2026-12-27-linux-check.log).
It does not link and does not run.

## Qt templates

The `qt-qml`, `file-manager`, `settings`, and the Qt half of `rust-qt-qml`
templates need:

- CMake 3.21 or newer,
- Qt 6.5 or newer with the Quick and QuickControls2 modules (for example the
  `qt6-base`, `qt6-declarative` packages on Arch, plus a C++17 compiler),
- Cargo only for `rust-qt-qml`'s Rust static library.

```sh
cd <generated-project>
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --parallel
./build/bin/<artifact>
```

None of these templates was configured or built on the development host: Qt is
absent and the templates are therefore **unverified**. If a Qt template fails
to configure, fix it on a machine with Qt; do not treat the template as
working until it has been built and launched under a Wayland compositor.

## Packaging

See [`developer/PACKAGING.md`](developer/PACKAGING.md). The CLI can prepare
Arch sources for cargo projects; `makepkg` and `pacman` only run on Arch Linux.
The repository-level scaffold in [`../packaging/arch/`](../packaging/arch/) is
untested.
