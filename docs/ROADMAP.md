# Harmony Desktop roadmap

The delivery order below is the one specified by the project owner on
2026-12-27. It supersedes the earlier phase numbering in the master brief.
Each phase ends with a runnable deliverable and an honest test report.

| Phase | Deliverable | Exit criteria | Current status |
|---:|---|---|---|
| 1 | **Wayland compositor** | Independent Smithay compositor starts, exports core protocols, accepts xdg-shell clients, handles focus/pointer/keyboard, move/resize/maximize/fullscreen/minimize, clipboard, output changes, and composites windows with damage tracking. | **Nested MVP code written; Linux type-check passes; never linked or run.** xdg-shell, xdg-decoration (CSD only), layer-shell (input + rendering), seat/pointer/keyboard, data device, xdg-output, fractional-scale/viewporter are registered. No DRM/KMS, XWayland, or runtime validation. Linux link + real-client test is the exit gate. |
| 2 | **Shell + Taskbar** | Wallpaper/desktop surface, taskbar with discovered pinned/running applications, running/active indicators, launcher with search and keyboard navigation, application launching, basic persisted configuration, notification surface, and real quick controls where the service exists. | **In progress.** Software taskbar/launcher/Control Center, app discovery, launch plans, persisted dark-mode/DND/taskbar-edge, and compositor integration code exist and type-check on Linux. Runtime session not tested. No notification surface and no network/audio/Bluetooth/power controls; those are shown only as unavailable. |
| 3 | **Window decorations** | CSD is respected; optional SSD is implemented only when the compositor can render and route its chrome; shadows, focus rings, rounded clipping where compatible, minimize/maximize/fullscreen transitions, stacking, popup placement, and toolkit compatibility matrix are documented and tested. | **Planned.** Policy/tokens exist; `xdg-decoration` always answers ClientSide. No SSD, shadows, rounded clipping, focus rings, or animations. |
| 4 | **Harmony UI Framework** | Stable `framework/harmony-ui` component API: window chrome, navigation, controls, dialogs, themes, typography, tokens, focus management, and reduced-motion/accessibility primitives, reusable by Settings and native apps. | **Foundation only.** `framework/harmony-ui` has tokens, themes, typography, controls, window policy, navigation, and software shell scenes. It is not a complete app framework; dialogs are a placeholder, there is no accessibility tree, and 25 host tests cover what exists. |
| 5 | **Settings + File Explorer** | Native Settings application editing real Harmony/system configuration with migrations and validation; functional file explorer with XDG user directories, file operations, and desktop integration. | **Planned.** Config schema and XDG discovery primitives exist; only Qt/QML scaffolds in `templates/` (unverified) exist. No first-party app. |
| 6 | **Browser** | Native/embedded browser application with tabbed browsing, navigation, downloads, history, and safe sandboxing strategy. | **Planned.** No browser code in this milestone. |
| 7 | **App Store + System Monitor** | Package-backed application catalog/install flow (no fake installs) and a real process/resource monitor. | **Planned.** |
| 8 | **Remaining system applications** | Gallery, media player, text editor, calculator, calendar, screenshot, archive manager, and terminal. | **Planned.** Directory placeholders and scope notes exist under `applications/`. |
| 9 | **Effects and GPU optimization** | GPU blur/material passes, cached offscreen surfaces, rounded clipping, shadows, animation scheduling, damage/occlusion tuning, measured frame pacing, idle CPU/RAM, and multi-monitor scaling. | **Planned.** Software shell; translucent scrims only; no blur; no measurements. |
| 10 | **Arch Linux packaging** | PKGBUILD, dependency validation, systemd user services, Wayland session entry, install/uninstall/upgrade paths, and independent login session without requiring KDE. | **Scaffold only.** CLI can stage Arch sources for Cargo applications (plus real checksums); `packaging/arch/` for Harmony Desktop is untested. No `makepkg`/`pacman`, no working session entry, standalone DRM/KMS session not implemented. |

## Cross-cutting tracks

These tracks run alongside the phase order but never replace a phase's
deliverable:

- **Correctness and security:** protocol validation, no shell execution for
  desktop entries, safe config recovery, crash containment, and useful logs.
- **Accessibility:** keyboard navigation, focus visibility, reduced motion,
  high contrast, text scaling, and scalable layout.
- **Performance measurement:** measure before claiming improvements. Frame
  budgets are 16.67 ms at 60 Hz, 11.11 ms at 90 Hz, 8.33 ms at 120 Hz, and
  6.94 ms at 144 Hz.
- **Compatibility:** GTK, Qt, Electron, native Wayland, and XWayland are
  tracked separately. A single visual treatment is never forced on toolkits
  that cannot support it.
- **Developer platform (parallel, pulled forward):** public SDK contract,
  runtime discovery/launch, `harmony` CLI, six templates, and developer docs.
  Current verified state: 70 host tests pass across core/UI/SDK/runtime/CLI;
  the CLI `create → doctor → build → run → package --prepare-only` flow and the
  `rust-sdk` / `system-integrated` / `rust-qt-qml` Rust core were exercised on
  Windows. Qt templates, live desktop services, and Linux behavior remain
  unverified. See [`developer/README.md`](developer/README.md).

## Interface gates pulled ahead of phases 5–6

To avoid building applications against fake or private interfaces, these
contracts should be decided and validated early, even while their UI work stays
in phase order:

- **Settings contract (before phase 5):** define the public SDK settings/theme
  schema and runtime service for read/write, validation, reset, and change
  notifications. The current config schema and `ThemeSnapshot` are inputs, not
  the finished contract.
- **File access and dialogs (before phase 5):** define XDG user-directory and
  portal/file-dialog request semantics, path permission boundaries, and
  cancellation/error behaviour. `FileDialog*` types exist; no dialog service
  or file-permission model is implemented.
- **Browser embedding/sandboxing decision (before phase 6):** choose an
  engine/embedding strategy and its security model, and decide how downloads,
  URLs, and tabs are surfaced through the SDK/runtime without giving apps raw
  compositor access.
- **Toolkit compatibility gate (before phase 3 UI work):** confirm CSD
  behaviour and unsupported protocol requirements for GTK/Qt/Electron native
  Wayland clients on a real Linux session; XWayland remains absent until
  explicitly scheduled.

## Milestone 0 — repository and feasibility (complete for this host)

- Inspect the empty workspace and all supplied reference images.
- Pin Smithay `0.7.1` and verify the Linux target can be type-checked from this
  host.
- Record the host limitation: this Windows machine has no Linux kernel, WSL,
  Wayland session, or GPU access for the compositor. It cannot provide a
  runtime compositor test.
- Deliver the environment report, architecture documents, and dependency
  inventory in `docs/`.

## Snapshot — 2026-12-27 (this milestone)

Implemented and verified on the Windows host:

- `harmony-core` (31 tests), `harmony-ui` (25), `harmony-sdk` (6),
  `harmony-runtime` (3), `harmony-cli` (5): **70 host tests pass**.
- CLI end-to-end for `rust-sdk`: create, doctor, build, run, package
  `--prepare-only`; `system-integrated` built and run; `rust-qt-qml` Rust core
  built as a static library.
- Linux-target `cargo check` for `harmony-compositor` passes with no warnings.

Written but **not verified at runtime**:

- Nested Smithay compositor (never linked/run), shell integration, taskbar,
  launcher, Control Center, window operations, layer-shell rendering.
- Four Qt/QML-related templates, Arch package build/install, standalone
  session packaging, all desktop services behind the SDK.
- Visual comparisons are software previews vs. reference photographs; no
  live screenshots or pixel similarity score exist.

## Immediate next milestone

1. Build/link the compositor on Arch Linux with real system libraries and
   record the linker result.
2. Run it nested under an existing Wayland/X11 session, connect real clients
   (`foot`, a GTK app, a Qt app, an Electron app with native Wayland), and test
   focus, pointer/keyboard routing, move/resize, maximize, fullscreen,
   minimize/restore, popups, clipboard, layer surfaces, and launching from the
   taskbar/launcher. Capture runtime logs and real screenshots from that
   session.
3. Add automated headless/virtual-output tests for client connection,
   toplevel lifecycle, focus, and launch state.
4. Fix runtime defects found there, then start Phase 3 with an explicit
   CSD/SSD and shadow/animation scope decision.
5. In parallel, verify the Qt templates on a machine with Qt 6.5+ and start
   the Settings and file-dialog interface gates above.
