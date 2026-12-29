# Building

## Host-side crates (Windows, macOS, Linux)

The default workspace members are the host-testable crates and tools. The
compositor is a member but is deliberately not a default member because it
needs Linux/Wayland system libraries.

```sh
cargo test                       # core, UI, SDK, runtime, CLI
cargo build -p jiuxiao-cli       # produces target/debug/jiuxiao (jiuxiao.exe on Windows)
cargo run -p jiuxiao-ui --example render_preview -- docs/screenshots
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

`compositor/jiuxiao-compositor` uses Smithay `=0.7.1`. The winit backend
requires a running Wayland or X11 session on the target machine. On Linux the
crate also enables `backend_drm`, `backend_gbm`, `backend_libinput`,
`backend_udev`, `backend_session_libseat`, `backend_egl`, `renderer_gl`,
`wayland_frontend` and `desktop` for the native DRM/KMS backend; no
`smithay-drm-extras` dependency is used.

Install the Rust toolchain and the native libraries needed by the winit
backend. On Arch Linux the following packages are the baseline used by the
development VM; QEMU validation also needs Weston and a seat manager:

```sh
sudo pacman -S --needed rust cargo pkgconf wayland wayland-protocols \
    libxkbcommon mesa libglvnd libx11 libxcursor libxi libxrandr \
    libinput libseat libudev
```

For the visible VM display path add `weston` and `seatd` (and a QEMU build
with GTK display support on the host). Running the native backend also needs
an active local seat/logind session that grants DRM master and input access;
see [`DRM.md`](DRM.md).

Then:

```sh
cargo build --release -p jiuxiao-compositor
cargo build -p jiuxiao-file-manager
cargo test -p jiuxiao-core -p jiuxiao-ui -p jiuxiao-sdk -p jiuxiao-runtime -p jiuxiao-cli
```

The Linux binaries have been linked and launched inside the Arch guest. The
File Manager has been displayed on Weston and on JiuXiao's own DRM/KMS
backend; the native backend was verified on a single `vmwgfx`/`llvmpipe`
output. See [`DRM.md`](DRM.md) and [`TESTING.md`](TESTING.md) for what remains
unverified. If a native library is missing, adjust the package list against
the linker message.

### Cross-checking from a non-Linux host

With the Linux target installed:

```sh
cargo check --target x86_64-unknown-linux-gnu -p jiuxiao-compositor -p jiuxiao-file-manager --tests
```

This exits 0 (the File Manager still has two dead-code warnings). It proves
type-checking only; linking and runtime behavior require the Linux guest.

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
