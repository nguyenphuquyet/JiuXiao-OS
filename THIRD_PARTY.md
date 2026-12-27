# Third-party notices

Harmony Desktop is an original implementation. The following externally
maintained works are used as dependencies, references, or bundled assets.

## Smithay

- Project: <https://github.com/Smithay/smithay>
- Version studied: `v0.7.1` (commit `0d24b4a3989d3ffc7c558e702732f0534cd86f25`)
- License: MIT
- Use: runtime library for Wayland protocol state, rendering, and the winit
  backend. The pointer move/resize grab implementations in
  `compositor/harmony-compositor/src/grabs.rs` are adapted from Smithay's
  `smallvil` example and remain under Smithay's MIT license. They were
  reviewed and adapted to Harmony Desktop's state type; they are not a copy
  of the Anvil compositor.

## Inter

- Project: <https://rsms.me/inter/> (Inter 4.1)
- Files: `assets/fonts/Inter-Regular.ttf`, `Inter-Medium.ttf`,
  `Inter-SemiBold.ttf`
- License: SIL Open Font License 1.1; the upstream license text is bundled at
  `assets/fonts/LICENSE-Inter.txt`.
- Source archive: <https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip>
- Regular SHA-256:
  `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82`

## Design reference images

The files under `docs/references/` were supplied by the project owner as visual
direction. They are third-party screenshots and photographs and remain the
property of their respective owners. They are kept only for design
traceability, are not compiled into binaries, and are not installed as desktop
assets. Their presence does not grant a license; remove or replace them before
redistribution if the necessary rights are not available.

## Rust crates

All other Rust dependencies retain their own licenses. Run
`cargo deny check licenses` (after installing `cargo-deny`) or inspect
`cargo metadata` before redistribution. A release process must produce a
complete license bundle for the resolved dependency graph.
