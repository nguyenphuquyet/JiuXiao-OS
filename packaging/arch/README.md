# Arch packaging scaffold (JiuXiao OS itself)

**Status: unexecuted install scaffold.** The compositor, File Manager and
Settings have been built and run from source in an Arch Linux VM, including the
DRM/KMS backend on VMware SVGA3D hardware GL, but none of the files in this
directory has been used to build or install a package. `makepkg` and `pacman`
have not been invoked, and the dependency list is not a validated package
closure.

## Intended use (not yet validated)

1. Create a source tarball whose top-level directory is
   `jiuxiao-os-$pkgver`, including the workspace, `templates/`, this
   `packaging/` directory, `LICENSE`, `THIRD_PARTY.md`, and `README.md`.
2. Put it next to the `PKGBUILD` and replace the placeholder `source` name and
   `sha256sums=('SKIP')` with the real checksum.
3. Review dependencies against the first real Linux link. Current lists are
   expected packages for the winit/GLES and DRM/KMS stacks, not a validated
   closure. `pam` and `shadow` are included for the 1.1.2 lock screen and
   Settings password change; `accountsservice` is optional. The PKGBUILD
   installs `jiuxiao-lock.pam` as `/etc/pam.d/jiuxiao-lock`.
4. `makepkg -f` in this directory, then inspect the package contents with
   `pacman -Qlp` before considering installation.

## Known blockers

- **Package build and install are not validated.** Source builds and runtime
  behavior have been checked, but the source tarball, checksums, installed file
  set, upgrade path and dependency closure have not been tested with
  `makepkg`/`pacman`.
- **Session entry is not a display-manager login.** The compositor has nested
  winit and native DRM/KMS backends and can run from an active TTY/seat, but
  this scaffold's systemd user unit is a draft. Display-manager/greeter
  integration, session lifecycle and restart behaviour are not implemented or
  tested. The built-in lock screen is not a substitute for logind session
  locking or a display-manager greeter.
- **SDK/templates are not self-contained in an installed package.** Generated
  Rust templates reference a checkout of `jiuxiao-sdk` (and its workspace
  metadata) at `JIUXIAO_ROOT`. The scaffold installs the template files, but
  does not establish a supported packaged SDK location. Until that is
  designed (publishable crates, a trimmed runtime workspace, or a separate
  `jiuxiao-sdk` package), `jiuxiao create` from the installed binary needs
  `JIUXIAO_ROOT` to point at a source checkout. `jiuxiao package` is likewise
  limited to Cargo projects.
- **CLI packaging is not a dependency-closed SDK package.** Installing the
  binary alone does not install templates to `<prefix>/share/jiuxiao/templates`
  in the way the CLI searches unless the layout above is used.
- **Checksums/signing/provenance** are not addressed beyond a placeholder.
- **Systemd user unit** is a draft for a future session service; no service
  integration, lifecycle, or restart behaviour has been tested.

The generated-application packager is more developed than this scaffold; see
[`../../docs/developer/PACKAGING.md`](../../docs/developer/PACKAGING.md).
