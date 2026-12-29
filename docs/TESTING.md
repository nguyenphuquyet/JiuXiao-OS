# Testing

This page records what was actually run, on which machine, and what remains
unverified. Results below are from 2026-12-29 on the Windows development host
and the Arch Linux guest described in [`ENVIRONMENT.md`](ENVIRONMENT.md), for
JiuXiao OS 1.1.1.

## Host test results

| Crate | Tests | Result | Log |
|---|---:|---|---|
| `jiuxiao-core` | 46 | passed | [`test-reports/2026-12-29-jiuxiao-1.1.1-host-tests.log`](test-reports/2026-12-29-jiuxiao-1.1.1-host-tests.log) |
| `jiuxiao-ui` | 79 | passed | same |
| `jiuxiao-sdk` | 6 | passed | same |
| `jiuxiao-runtime` | 3 | passed | same |
| `jiuxiao-cli` | 5 | passed | same |
| **Total** | **139** | **139 passed, 0 failed** | |

Run the default workspace members with:

```sh
cargo test
```

`jiuxiao-compositor` and `jiuxiao-file-manager` are workspace members but not
default host members because they need Linux/Wayland dependencies. Both were
built and tested in the Arch Linux guest:

- `cargo test -p jiuxiao-file-manager` — 12 filesystem unit tests passed.
- `cargo test -p jiuxiao-compositor` — 9 unit tests passed (input resize zones,
  background-process matching, taskbar drag, decorations and titlebar
  hit-boxes).

Log: [`test-reports/2026-12-29-jiuxiao-1.1.1-vm-tests.log`](test-reports/2026-12-29-jiuxiao-1.1.1-vm-tests.log).

The DRM/KMS + software-GL follow-up on the same day re-ran
`cargo test -p jiuxiao-compositor` in the guest: **11 passed**. The two extra
tests cover directional cursor shapes and visible cursor pixels. Log:
[`test-reports/2026-12-29-drm-software-gl-compositor-tests.log`](test-reports/2026-12-29-drm-software-gl-compositor-tests.log).
The host suite was re-run for the same source tree: **139 passed** (see
[`test-reports/2026-12-29-drm-software-gl-host-tests.log`](test-reports/2026-12-29-drm-software-gl-host-tests.log)).

What the host tests cover:

- Config defaults, migration, validation, and atomic save.
- `.desktop` discovery, tokenization, no-shell launch plans, Exec field codes,
  desktop filtering, TryExec, catalog lookup and matching, and user
  `Hidden=true` overrides claiming an id so a lower-precedence entry stays
  hidden.
- Icon lookup, embedded first-party artwork and the original monogram fallback.
- Central HMSymbol catalog: unique official codepoint plane, every symbol
  renders, and explicit regression checks for the File Manager's filled
  sidebar glyphs and outline quick-tile glyphs.
- Interface translation table completeness (Chinese, Vietnamese, English),
  missing-key fallback, template argument markers and locale mapping.
- Motion/material/token invariants and palette contrast.
- Window chrome geometry, header/toolbar placement, hit regions, focus states,
  light/dark surfaces and reference surface samples.
- Software rendering: wallpaper size/opacity, taskbar hit regions, 13-button
  reference layout, launcher pagination/empty search state, overflow, tray
  cluster and Control Center only exposing real actions.
- Flyouts: app/bar context menus, background-app list, calendar collapse and
  expansion, on-screen keyboard hit regions, and menus that grow for translated
  labels.
- Settings: nested subpages and back navigation, scroll clipping at a 420 px
  window height, restore-defaults preserving pinned apps and language, titlebar
  hit regions, language selection, the **Bàn phím** subpage layout, IME
  toggles, shortcut selection, macro validation and legacy fcitx5 import.
- Shared IME configuration: defaults, JSON round-trip, validation, atomic save,
  legacy fcitx5 profile/macro import, and the pure `apply_ime` action reducer.
- SDK metadata, permissions, API-level rejection, request validation, and
  `UnavailableIntegration` returning errors instead of fake success.
- Runtime argv construction, `WAYLAND_DISPLAY`/`XDG_*` environment, terminal
  wrapping without a shell, and explicit missing-app/missing-terminal errors.
- CLI manifest validation, path-traversal rejection, future API rejection,
  slug rules, and that every bundled template manifest validates.

## Linux target checks

```sh
cargo check -p jiuxiao-compositor -p jiuxiao-file-manager \
  -p jiuxiao-settings -p jiuxiao-ui -p jiuxiao-core \
  --target x86_64-unknown-linux-gnu --offline
```

Result: clean, zero warnings (2026-12-29). Log:
[`test-reports/2026-12-29-jiuxiao-1.1.1-linux-check.log`](test-reports/2026-12-29-jiuxiao-1.1.1-linux-check.log).

This is a Linux-target type check from Windows, not a runtime test. The same
crates were linked and run in the guest as described below.

## Visible VM guest checks

The test VM **must use a visible display**. The recorded run used VMware
Workstation with a visible 1280 x 800 window; Weston kiosk (pixman renderer)
hosted the nested JiuXiao compositor. The host GPU was rejected by VMware's 3D
renderer, so the compositor's EGL/GLES path ran on Mesa `llvmpipe` (software
OpenGL). Do not cite a headless run as UI evidence.

Evidence collected on 2026-12-29:

- **Build and launch (1.1.1).** An offline guest build of the compositor, File
  Manager and Settings finished in 8m 30s with no warnings. The 1.1.1
  compositor and File Manager were restarted (PIDs 22327 and 22630); the
  compositor logged
  `JiuXiao compositor is ready` at 1280 x 800 and showed the desktop, wallpaper
  and taskbar in the visible VM window, with the File Manager interface in
  Vietnamese.
- **File Manager.** Launched as a Wayland client on the nested compositor; the
  window, sidebar, quick-access tiles, recent list and new JiuXiao application
  artwork were visible. It uses the same Rust client code as the earlier
  Harmony builds.
- **Settings.** Opened from the taskbar. The About/Display pages and the
  Language page were inspected; selecting Tiếng Việt saved
  `language = "vi"` in `~/.config/jiuxiao-os/config.toml` and the Settings and
  File Manager text switched to Vietnamese without a restart.
- **Window controls.** The Settings titlebar was checked visually: minimize,
  maximize and close appear in the same order and shape as File Manager.
- **Input methods (1.1.0).** The VM started without any input-method daemon.
  `fcitx5` 5.1.25-1, `fcitx5-unikey` 5.1.13-1, `fcitx5-configtool` 5.1.18-1 and
  `fcitx5-gtk` 5.1.8-1 were installed for the test. On the 1.1.0 run the
  compositor started `fcitx5 -d` after the nested window became ready, created
  `~/.config/fcitx5/profile`, added `ShareInputState=All` to the fcitx5
  configuration, and selected the `unikey` engine. The taskbar badge switched
  from `EN` to `VI`, and the project owner confirmed that Vietnamese Telex
  typing works interactively in `foot`. IBus was not live-tested. An automated
  `wtype` probe typed `tieengs vieetj` literally through the virtual-keyboard
  protocol, so it was not used as evidence of composition.
- **IME settings (1.1.1).** The shared `~/.config/harmony-desktop/ime.json`
  was imported from the existing fcitx5 configuration. `jiuxiao-settings
  --page keyboard` opened **Cài đặt chung > Bàn phím** with Vietnamese labels.
  Clicking **Bật bộ gõ** changed `enabled` to `false`, switched the taskbar
  badge to `EN` and `fcitx5-remote -n` reported `keyboard-us`; clicking again
  restored `enabled=true`, the `VI` badge and `unikey`. The compositor log
  showed the Settings window launched with `--page keyboard`. The macro table
  was rendered in the design preview and covered by unit tests; typing in the
  live test field was not captured in this run.
- **Duplicate File Manager entry (1.1.1).** The VM still had the earlier
  Harmony `~/.local/share/applications/org.harmony.files.desktop` entry
  (`Exec=harmony-file-manager`) alongside JiuXiao's built-in
  `org.jiuxiao.files.desktop`. `an-file-manager.sh` rewrote the legacy entry as
  a `Hidden=true` override and kept the original as
  `org.harmony.files.desktop.bak`. The override file, backup and script output
  were confirmed in the guest. The catalog change is covered by the new
  regression test; the launcher was not re-screenshotted after the override.
- **Preview titlebars (1.1.1).** Window-preview titlebars now pass the full
  source rectangle, so the titlebar bitmap is scaled to the preview width
  instead of cropped; preview content is clipped to the window rectangle. This
  is a source change with unit-test coverage; a new preview screenshot was not
  captured for 1.1.1.
- **Window previews (1.0.2).** Hovering the terminal's taskbar icon showed its
  frosted preview card with title, close button and a live thumbnail. 1.0.2
  shapes thumbnails from whole-window geometry, composites each surface-tree
  layer in front-to-back order and clips layers that fall outside the window
  (such as client-drawn shadows). Screenshot:
  [`screenshots/vmware-jiuxiao-1.0.2-window-preview.png`](screenshots/vmware-jiuxiao-1.0.2-window-preview.png).
- **Idle CPU.** With the desktop left untouched, the compositor used 1 CPU tick
  over 8 seconds at HZ=100 (~0.125%) on the restarted 1.1.1 compositor. Earlier
  runs measured 2 ticks (~0.25%) on 1.0.2 and 1.1.0 with fcitx5, File Manager,
  Settings and foot open.
- **File Manager unit tests** — 12 passed; **compositor unit tests** — 9 passed.
  One stale decoration test expected an empty hit box where the old
  non-scaled controls used to be; the assertion was corrected to match the
  documented scaling behavior.

### Native DRM/KMS software-GL check (2026-12-29 follow-up)

The compositor was built and run on Arch Linux with `--backend drm` on `tty2`
(a transient logind session on seat0); Weston remained on `tty1`. The output
was VMware `vmwgfx`'s `Virtual-1` at 1280 x 800 @ 60 Hz, with GLES on Mesa
`llvmpipe (LLVM 23.1.7, 256 bits)`. Full evidence and limitations are in
[`DRM.md`](DRM.md).

- `cargo check -p jiuxiao-compositor` and `cargo build -p jiuxiao-compositor`
  succeeded; `cargo check --workspace` on Arch also exited 0. Log:
  [`test-reports/2026-12-29-drm-software-gl-linux-workspace-check.log`](test-reports/2026-12-29-drm-software-gl-linux-workspace-check.log).
- The log showed `software GL renderer detected; multi-pass backdrop blur
  disabled` for `llvmpipe`, and `DRM/KMS output initialized ... name=Virtual-1
  width=1280 height=800 refresh=60000 scans_out=[XR24, AR24]`.
- **Black partial-damage rectangles.** The first DRM runs showed black blocks
  at translucent window edges. After changing software GL to reset GBM buffer
  ages before every frame (age 0, full-output damage) and to call `glFinish`
  after rendering and before `queue_frame`, the visible desktop was clean with
  wallpaper, File Manager and Settings open, after pointer movement, and after
  switching `tty2` -> `tty1` -> `tty2`. VBlank arrived normally in most
  frames; the ~18.67 ms timer fallback logged once and kept the display
  pacing bounded. A page-flip permission warning appeared during the VT
  transition, then libseat paused and re-acquired DRM master and the desktop
  resumed.
- **Idle CPU.** After the full-redraw/`glFinish` change and once clients were
  idle, the debug compositor used 4 CPU ticks over 5 seconds at HZ=100
  (~0.8% of one core). Interaction frames are full-screen composites on
  `llvmpipe`; frame time was not measured.
- Screenshot: [`test-reports/2026-12-29-drm-software-gl.png`](test-reports/2026-12-29-drm-software-gl.png).
  Runtime excerpt:
  [`test-reports/2026-12-29-drm-software-gl-runtime.log`](test-reports/2026-12-29-drm-software-gl-runtime.log).

What was not verified in this DRM run: a real hardware GPU, multi-output or
hotplug, hardware-cursor or direct scan-out, XWayland, IME typing, and a
release-build frame-time/VRAM budget. The shell UI is still CPU-rasterized;
the display-list/SDF/Dual Kawase GPU UI redesign is not implemented.

Earlier nested checks on the Harmony builds (same shell code) exercised Task
View, live window previews and closing a window from the preview, launcher
backdrop blur, the power menu, dark mode, taskbar flyout/context menus, the
calendar panel and the on-screen keyboard. Not every one of those flows was
repeated on the final JiuXiao 1.1.1 binary; the 1.1.0 input-method work was
checked interactively as described above, the 1.0.2 preview change was verified
by its unit tests and a live preview card, and the other later changes were
verified by tests and visual inspection of the specific changed screens. The
1.1.1 preview-titlebar scaling and `Hidden=true` precedence fixes are covered
by tests; the 1.1.1 override was applied to the guest and its files inspected.

The VM window is left running and visible for the project owner to inspect.
Helper scripts, VM disks and serial logs live in the ignored `.research/` and
`.toolchains/` directories; they are not part of the repository or a fresh
checkout.

## CLI end-to-end smoke test

Run earlier on the host (2026-12-27) with the pre-rename Harmony CLI. The
JiuXiao CLI has the same code after renaming and passes its 5 host tests, but
the full CLI smoke sequence was not repeated after the rename. Commands as the
current binary is named:

```sh
jiuxiao templates
jiuxiao create "Smoke App" --template rust-sdk --dir <temp-dir>
jiuxiao doctor <temp-dir>
jiuxiao build  <temp-dir>
jiuxiao run    <temp-dir>
jiuxiao package <temp-dir> --prepare-only
```

Observed in that earlier run:

- `create`, `doctor`, `build`, `run`, and `package --prepare-only` all exited 0.
- `run` printed the application metadata, SDK/API versions, theme, and
  lifecycle events.
- `package --prepare-only` staged `dist/arch/app`, `app.desktop`, and a
  generated `PKGBUILD` with real SHA-256 checksums.
- Logs are retained in `docs/test-reports/` (the older files use the former
  binary and crate names).

Additional template smoke tests:

- `system-integrated`: `create`, `build`, and `run` exited 0. The program
  explicitly reported that `system_info` and `notify` are unavailable, which is
  the intended `UnavailableIntegration` behavior, not working notifications.
- `rust-qt-qml`: the Rust static library built; the CMake/Qt half was not
  configured or linked.

### Not smoke-tested

- Qt/QML, file-manager and settings templates, and the Qt half of
  `rust-qt-qml` (Qt 6 and CMake/Qt runtime are not installed on the host).
- `jiuxiao install` (needs `pacman`).
- `jiuxiao package` without `--prepare-only` (needs `makepkg`).
- Arch packaging for JiuXiao OS itself.

## Formatting and lint status

`cargo fmt --all -- --check` could not run because the installed toolchain has
no `cargo-fmt.exe` (`rustfmt` component is not installed). `cargo clippy` was
not run either. No formatting or lint claim is made.

## What is missing from the test strategy

- File Manager filesystem unit tests exist, but end-to-end window interaction
  tests (drag-and-drop, clipboard, external clients) do not.
- Automated Wayland client or virtual-output tests for window lifecycle and
  input routing.
- Automated coverage for taskbar drag-to-reorder, multi-window flows and live
  language switching across all clients.
- A real GTK/Qt/Electron compatibility matrix.
- A visual-regression threshold or pixel-similarity gate. Current UI checks are
  geometry/token tests and manual inspection against supplied references.
- Fuzzing of `.desktop` parsing, config decoding, or protocol input.
- Packaging tests (`makepkg`, install, uninstall, upgrade).
- Sound volume/mute was implemented through `wpctl`; the PulseAudio fallback
  and a machine with no audio server remain untested.
- Background-application detection in the tray chevron reads `/proc` and
  matches program names; false positives/negatives are not yet tested broadly.
