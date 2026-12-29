# Third-party notices

JiuXiao OS is an original implementation. The following externally
maintained works are used as dependencies, references, or bundled assets.

## Smithay

- Project: <https://github.com/Smithay/smithay>
- Version studied: `v0.7.1` (commit `0d24b4a3989d3ffc7c558e702732f0534cd86f25`)
- License: MIT
- Use: runtime library for Wayland protocol state, rendering, and the winit
  backend. The pointer move/resize grab implementations in
  `compositor/jiuxiao-compositor/src/grabs.rs` are adapted from Smithay's
  `smallvil` example and remain under Smithay's MIT license. They were
  reviewed and adapted to JiuXiao OS's state type; they are not a copy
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

## HarmonyOS Symbol font (HM Symbol)

- Font: `assets/fonts/HMSymbolVF.ttf` (HM Symbol Regular, version 2.3,
  variable `wght` axis 40-900; SHA-256
  `ba3479903cef82ccae3fce8eb989e3299754ff0f1aba16e21dcbc1df5632cdd1`)
- Copyright: Huawei Device Co., Ltd. and the OpenHarmony project.
- Source: OpenHarmony `global_system_resources/fonts/HMSymbolVF.ttf`
  (<https://github.com/openharmony/global_system_resources>), mirrored
  byte-for-byte by <https://github.com/ErBWs/hm-symbol>.
- License: the OpenHarmony system-resource repository is Apache-2.0, but its
  `OAT.xml` and `LICENSE_Fonts` identify fonts as **HarmonyOS Sans Fonts
  Software** under the **HarmonyOS Sans Fonts License Agreement**. The full
  agreement is bundled verbatim at
  [`assets/fonts/LICENSE_HMSymbol.txt`](assets/fonts/LICENSE_HMSymbol.txt).
- Use here: the complete font file is embedded unmodified as the single system
  icon source for `jiuxiao-ui` (chrome, launcher, taskbar and Control Center).
  It is not subset, altered, sold, or distributed as a standalone font. The
  hash above matches the upstream OpenHarmony Git LFS object.
- Symbol names and codepoints were cross-checked against the HarmonyOS Symbol
  catalog metadata published by <https://github.com/shaohushuo/ohos_icons>
  (HarmonyOS Symbol 2.3). The project's central mapping is
  `framework/jiuxiao-ui/src/symbols.rs`.

## Noto Sans SC subsets

- Files: `assets/fonts/NotoSansSC-Regular-subset.otf` and
  `assets/fonts/NotoSansSC-Bold-subset.otf`
- Upstream: Noto Sans CJK SC, licensed under the SIL Open Font License 1.1;
  the upstream license text is at
  [`assets/fonts/LICENSE-NotoSansSC.txt`](assets/fonts/LICENSE-NotoSansSC.txt).
- Use here: subsets containing the CJK characters found in the Rust UI and
  localization sources, generated from the local Noto Sans CJK SC source fonts
  with fontTools. They provide Chinese fallback glyphs for UI labels and do not
  replace Inter, which still supplies Latin text including Vietnamese.

## Design reference images

The files under `docs/references/` were supplied by the project owner as visual
direction. They are third-party screenshots and photographs and remain the
property of their respective owners. They are kept only for design
traceability, are not compiled into binaries, and are not installed as desktop
assets. Their presence does not grant a license; remove or replace them before
redistribution if the necessary rights are not available.

## First-party application artwork

- Files: `assets/icons/apps/org.jiuxiao.launchpad.png`,
  `org.jiuxiao.taskview.png`, `org.jiuxiao.files.png` and
  `org.jiuxiao.browser.png`.
- Origin: extracted for this project from the application artwork supplied by
  the project owner in the visual references (Launchpad, Task View, File
  Manager and Browser icons). The crops retain each icon's tile rim and are
  embedded by `jiuxiao-ui` for desktop-entry lookup and taskbar rendering.
- License status: the project owner supplied these as first-party visual
  assets, but no separate third-party license text accompanies them. If the
  owner does not hold redistribution rights, replace these PNG files before
  redistribution. They are not Huawei proprietary source code and no Huawei
  trademark license is claimed.
- Scope: these are the only raster application icons embedded as built-ins.
  The taskbar ring/avatar are drawn by code and all other symbols come from
  the official HMSymbol font described above.

## Rust crates

All other Rust dependencies retain their own licenses. Run
`cargo deny check licenses` (after installing `cargo-deny`) or inspect
`cargo metadata` before redistribution. A release process must produce a
complete license bundle for the resolved dependency graph.
