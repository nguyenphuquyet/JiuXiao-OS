# Packaging

## Decision

Harmony Desktop uses **Arch Linux packages** (`.pkg.tar.zst` via `makepkg` and
`pacman`) rather than inventing a parallel package format. This follows the
project owner's order and Arch's existing dependency/transaction tooling. If a
custom format is ever evaluated, it should only be because it provides a
concrete technical advantage over Arch packages.

Two different things are packaged:

1. **Generated applications** — what `harmony package` does today.
2. **Harmony Desktop itself** (compositor, CLI, templates, session entry) — a
   scaffold exists in [`../../packaging/arch/`](../../packaging/arch/) but is
   untested.

## Packaging a generated application

```sh
harmony package [project-dir] --prepare-only   # stage only, any OS
harmony package [project-dir]                  # stage + makepkg on Linux
harmony install [project-dir]                  # pacman -U the newest package
```

Currently only `tool = "cargo"` projects are supported. CMake/Qt packaging is
rejected with an explicit message; their install rules and runtime assets are
not staged yet. The CLI also builds the release artifact before staging.

### What staging produces

Under `dist/arch/`:

| File | Purpose |
|---|---|
| `app` | the built artifact, copied verbatim (renamed on install) |
| `app.desktop` | desktop entry: `Exec`, `Icon=<app id>`, categories, `StartupNotify=true` |
| `app-icon.<ext>` | optional; copied if `application.icon` exists in the project |
| `PKGBUILD` | generated package recipe |

The generated `PKGBUILD`:

- `pkgname='harmony-<slug>'`, `pkgver` from the manifest, `pkgrel=1`,
  `arch=('x86_64')`, `license` from the manifest, and `depends=('glibc' 'gcc-libs')`
  (deliberately minimal; a Qt app would need its own runtime dependencies,
  which is one reason Qt packaging is not implemented);
- lists the staged files as local `source=(...)` and computes real
  **SHA-256 checksums** at staging time (the earlier `SKIP` placeholder was
  replaced and re-tested);
- installs the binary to `/usr/bin/<binary-name>`, the desktop file to
  `/usr/share/applications/<app-id>.desktop`, and an icon to
  `/usr/share/icons/hicolor/scalable/apps/` for SVG or
  `hicolor/256x256/apps/` for raster files;
- has no signing, no provenance/SBOM, and no pre/post-install scripts.

### Verified vs unverified

Verified on the Windows host: `--prepare-only` staging, valid `PKGBUILD`
content, real checksums, and generated `app.desktop`.

**Not verified:** running `makepkg -f`, installing with `pacman -U`, the
installed application starting under Harmony Desktop, dependency closure for
any real application, and `harmony install` (it intentionally refuses on
non-Arch hosts). A Windows-staged `app` is a PE binary; staging on Windows is
for inspection only and produces a package that cannot run on Arch.

## Packaging Harmony Desktop itself

The scaffold in [`../../packaging/arch/`](../../packaging/arch/) contains a
PKGBUILD, a Wayland session desktop entry, a systemd user unit for a future
session service, and notes. It is **not** a working install: the compositor
has not been linked on Linux, the session is nested rather than a login
session, and no install/uninstall/upgrade path has been executed.

Real Phase 10 work still requires: choosing the session model (standalone
DRM/KMS login vs. nested/dev), packaging templates and the CLI into the
package, validating dependencies, installing the session entry, systemd user
units, and testing `pacman -U`, upgrade, and uninstall.

## Security notes

- Never distribute a generated package with `SKIP` checksums or unreviewed
  local sources. The CLI now hashes staged files, but `makepkg` with local
  sources still trusts whoever prepared the staging directory.
- The CLI has no signing key, reproducible-build guarantee, or provenance
  attestation. Do not describe its output as production-ready.
- `harmony install` invokes `pacman -U --noconfirm`. It does not call `sudo`
  and must be run with appropriate privileges by the user.
