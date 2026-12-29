# Development environment

This document records the machines, toolchain and VM setup used for the
results in this repository, so that "tested" has a precise meaning.

## Host

| Item | Value |
|---|---|
| OS | Windows 10 (x64), 8 GB RAM, no administrator rights |
| Rust | `rustc 1.101.0`, `cargo 1.101.0` |
| Linux check target | `x86_64-unknown-linux-gnu` (installed through rustup) |
| C toolchain for host crates | MinGW-w64 (winlibs) under `C:\jiuxiao-tools\winlibs` |
| Linux runtime | Arch Linux guest in QEMU, TCG acceleration, 1280 x 800 virtual display |
| Git | 2.56.1 for Windows |
| Qt | Not installed (`qmake6` and `qmake` not found); Qt templates are unbuilt |
| Fonts | Inter Regular/Medium/SemiBold, Noto Sans SC subsets, official HMSymbolVF |

The workspace lives at `E:\HarmoneyOS Dessktop Linux`. Because the path contains
spaces, the development sessions used a `subst` drive mapping `H:` to the
workspace root for Cargo and MinGW commands. Rust and Cargo homes are local
under the ignored `.toolchains/` directory.

```powershell
$env:RUSTUP_HOME='H:\.toolchains\rustup'
$env:CARGO_HOME='H:\.toolchains\cargo'
$env:CARGO_TARGET_DIR='H:\target'
$env:Path="H:\.toolchains\cargo\bin;C:\jiuxiao-tools\winlibs\mingw64\bin;$env:Path"
Set-Location 'H:\'
```

These paths are specific to the development machine. A fresh checkout only
needs a Rust toolchain (1.85 or newer per `rust-version`) and, for the Linux
build on Arch, the system libraries listed in [`BUILDING.md`](BUILDING.md).

## What the Windows host can validate

| Check | Possible here | Result |
|---|---|---|
| Host unit tests for core, UI, SDK, runtime, CLI | Yes | Passing; see [`TESTING.md`](TESTING.md) |
| `cargo build`/`run` of generated Rust projects | Yes | Smoke-tested for the `rust-sdk` template |
| Type-check Linux crates with `--target x86_64-unknown-linux-gnu` | Yes | Passes for compositor and File Manager |
| Link or run Linux binaries directly on Windows | No | Use the QEMU guest |
| Build/run Qt or QML templates | No | Qt 6 SDK/CMake/Qt runtime absent |
| `makepkg`, `pacman`, systemd user service, Wayland session entry | Not run | Packaging remains unverified |
| Pixel-exact visual comparison against a live desktop | No | Layout measurements plus manual inspection of guest captures |

The Linux cross-check proves the Rust code type-checks against Smithay 0.7.1
for that target. Linking, display output and runtime behavior are verified only
inside the QEMU guest, and only to the extent recorded in
[`TESTING.md`](TESTING.md).

## Visible QEMU development VM

VM testing **must show the guest display**. Do not start the test VM with
`-display none` or `-nographic`; the owner must be able to watch the desktop.
The Windows development VM is started with the GUI-subsystem QEMU binary and a
GTK window:

```powershell
# Example only. Paths are local and ignored; adapt them to your checkout.
$qemu = 'H:\.toolchains\vm\qemu-official\qemu-system-x86_64w.exe'
$args = @(
  '-machine','q35','-accel','tcg','-cpu','max','-smp','4','-m','3072',
  '-drive','file=H:\.toolchains\vm\arch-work.qcow2,if=virtio,format=qcow2',
  '-netdev','user,id=net0,hostfwd=tcp:127.0.0.1:2222-:22',
  '-device','virtio-net-pci,netdev=net0',
  '-display','gtk','-monitor','none',
  '-serial','file:H:\.research\vm-serial-visible.log'
)
Start-Process -FilePath $qemu -ArgumentList $args
```

This leaves a window titled `QEMU - Press Ctrl+Alt+G to release grab` on the
host desktop. The guest is not usable as evidence while that window is absent.
The serial log is intentionally in the ignored `.research/` directory.

Guest access used during development:

- SSH: `127.0.0.1:2222`, user `arch`, password `arch` (development VM only;
  root commands via `echo arch | sudo -S ...`).
- Guest source checkout: `/home/arch/jiuxiao`; debug binaries in
  `target/debug/`.

### Guest display path

1. QEMU boots Arch Linux to the console (`tty1`). The guest has `/dev/dri/card0`
   (`virtio-gpu`/QEMU monitor) and `/dev/fb0`; the virtual display reports
   1280 x 800.
2. The seat manager is started manually because the packaged `seatd.service`'s
   strict filesystem sandbox made its socket read-only in this VM image:
   `seatd -g seat` as root, with `arch` in the `seat` group. This is a
   development-VM workaround, not a finished session setup.
3. Weston 16 runs on the KMS/DRM backend with the pixman renderer:
   `weston --backend=drm-backend.so --renderer=pixman --socket=wayland-qemu --idle-time=0`.
   Weston 16 does not accept `--tty=1`; omit it. `XDG_RUNTIME_DIR` is
   `/run/user/1000` and `WAYLAND_DISPLAY` is `wayland-qemu`.
4. The visible desktop is Weston's shell. The native File Manager is launched
   from the guest source tree or installed at `~/.local/bin/jiuxiao-file-manager`,
   with its desktop entry installed before the compositor starts so
   `Icon=org.jiuxiao.files` resolves to the supplied folder artwork.
5. The JiuXiao compositor itself is a nested winit client. It has been launched
   with `WAYLAND_DISPLAY=wayland-qemu` and reached its ready state at
   1280 x 800, but its nested window was not observed on the QEMU display in the
   recorded run. It is not yet the guest's visible daily driver; Weston is only
   the test host for the File Manager.

   Later on 2026-12-29 the development VM was VMware Workstation rather than
   QEMU, and the compositor was run directly on DRM/KMS from `tty2` as a
   transient logind session on seat0 while Weston stayed on `tty1`. Its
   desktop, File Manager and Settings windows were visible on the VMware
   display. That setup and its limits are documented in [`DRM.md`](DRM.md).

Do not replace or close the QEMU window to run a headless test. For automated
layout captures, render the software previews on the host or capture the guest's
Weston output without disturbing the visible VM.

## Ignored local material

Machine-specific material is excluded from version control: `.toolchains/`
(including the VM disk and QEMU), `.research/` (reference crops and helper
scripts), `target/`, and `target-linux/`. The repository records the evidence
that matters in [`docs/test-reports/`](test-reports/).
