# Arch packaging scaffold (Harmony Desktop itself)

**Status: unexecuted scaffold.** None of the files in this directory has been
used to build or install a package. The compositor has never been linked or
run on Linux, and `makepkg`/`pacman` have not been invoked.

## Intended use (not yet validated)

1. Create a source tarball whose top-level directory is
   `harmony-desktop-$pkgver`, including the workspace, `templates/`, this
   `packaging/` directory, `LICENSE`, `THIRD_PARTY.md`, and `README.md`.
2. Put it next to the `PKGBUILD` and replace the placeholder `source` name and
   `sha256sums=('SKIP')` with the real checksum.
3. Review dependencies against the first real Linux link. Current lists are
   expected packages for the winit/GLES stack, not a validated closure.
4. `makepkg -f` in this directory, then inspect the package contents with
   `pacman -Qlp` before considering installation.

## Known blockers

- **No working Linux build yet.** A PKGBUILD cannot fix missing linking or
  runtime validation of the compositor.
- **Session entry is not usable for login.** The only backend is nested winit,
  which needs an existing Wayland/X11 session. A standalone session requires
  DRM/KMS, libinput/udev, and a seat/session model.
- **SDK/templates are not self-contained in an installed package.** Generated
  Rust templates reference a checkout of `harmony-sdk` (and its workspace
  metadata) at `HARMONY_ROOT`. The scaffold installs the template files, but
  does not establish a supported packaged SDK location. Until that is
  designed (publishable crates, a trimmed runtime workspace, or a separate
  `harmony-sdk` package), `harmony create` from the installed binary needs
  `HARMONY_ROOT` to point at a source checkout. `harmony package` is likewise
  limited to Cargo projects.
- **CLI packaging is not a dependency-closed SDK package.** Installing the
  binary alone does not install templates to `<prefix>/share/harmony/templates`
  in the way the CLI searches unless the layout above is used.
- **Checksums/signing/provenance** are not addressed beyond a placeholder.
- **Systemd user unit** is a draft for a future session service; no service
  integration, lifecycle, or restart behaviour has been tested.

The generated-application packager is more developed than this scaffold; see
[`../../docs/developer/PACKAGING.md`](../../docs/developer/PACKAGING.md).
