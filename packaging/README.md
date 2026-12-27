# Packaging

This directory contains an **untested scaffold** for packaging Harmony Desktop
itself on Arch Linux. It is not part of the verified milestone and must not be
presented as installable or production-ready.

- [`arch/PKGBUILD`](arch/) — builds the compositor and CLI from a source
  tarball, installs binaries, templates, session entry, and a user unit.
- [`arch/README.md`](arch/README.md) — exact status, regeneration steps, and
  the unresolved gaps.

For packaging *generated applications*, use `harmony package` and read
[`../docs/developer/PACKAGING.md`](../docs/developer/PACKAGING.md).
