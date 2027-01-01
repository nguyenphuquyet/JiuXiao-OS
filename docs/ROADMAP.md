# JiuXiao OS roadmap

The delivery order below is the one specified by the project owner on
2026-12-27. It supersedes the earlier phase numbering in the master brief.
Each phase ends with a runnable deliverable and an honest test report.

| Phase | Deliverable | Exit criteria | Current status |
|---:|---|---|---|
| 1 | **Wayland compositor** | Independent Smithay compositor starts, exports core protocols, accepts xdg-shell clients, handles focus/pointer/keyboard, move/resize/maximize/fullscreen/minimize, clipboard, output changes, and composites windows with damage tracking. | **Nested and single-output DRM/KMS sessions run in the VMware Arch VM.** xdg-shell, xdg-decoration (CSD requests honored; ServerSide titlebars drawn by the compositor), layer-shell (input + rendering), seat/pointer/keyboard, data device, xdg-output, fractional-scale/viewporter are registered, plus text-input, input-method and virtual-keyboard globals for fcitx5/IBus. Taskbar, launcher, Task View, window previews, File Manager and Settings run as clients of the nested compositor; the DRM path initializes `Virtual-1` at 1280 x 800 on `vmwgfx`/`llvmpipe`. XWayland, a hardware-GPU validation, multi-output and a packaged native login/display-manager session remain exit gates. |
| 2 | **Shell + Taskbar** | Wallpaper/desktop surface, taskbar with discovered pinned/running applications, running/active indicators, launcher with search and keyboard navigation, application launching, basic persisted configuration, notification surface, and real quick controls where the service exists. | **Substantially implemented; in progress.** Skia-drawn taskbar/launcher/Control Center (GPU textures in the compositor, CPU fallback) with backdrop blur, Task View, live window previews (window-bound thumbnails composite every surface-tree layer and crop client shadows), app pinning and drag-to-reorder, taskbar and app context menus, auto-hide, show desktop, Super+1..9, calendar flyout, on-screen keyboard, input-method menu with English/Telex/VNI switching and candidate popups, persistent tray/background-app list and Vietnamese/English/Chinese interface. The reference-matched taskbar is covered by Skia CPU-path tests and the shell has been exercised live in the nested VM. A real notification service and network/audio/Bluetooth/power providers are still missing: the notification panel is a placeholder and the calendar bell only toggles Do Not Disturb. The tray chevron reads `/proc`, not StatusNotifierItem. |
| 3 | **Window decorations** | CSD is respected; optional SSD is implemented only when the compositor can render and route its chrome; shadows, focus rings, rounded clipping where compatible, minimize/maximize/fullscreen transitions, stacking, popup placement, and toolkit compatibility matrix are documented and tested. | **Partially implemented.** `xdg-decoration` honors ClientSide requests; ServerSide is answered with a compositor-drawn GPU Skia titlebar (title, minimize, maximize/restore, close, hover, drag-to-move and double-click maximize) used by Gallery/Music and external Qt clients and verified in the Arch VM. Window corners are rounded through the client-mask shader. Shadows, focus rings, window animations and a documented multi-toolkit compatibility matrix are still missing. |
| 4 | **JiuXiao UI Framework** | Stable `framework/jiuxiao-ui` component API: window chrome, navigation, controls, dialogs, themes, typography, tokens, focus management, and reduced-motion/accessibility primitives, reusable by Settings and native apps. | **Foundation only.** `framework/jiuxiao-ui` has tokens, themes, typography, controls, window policy, navigation, official HMSymbol icons, flyouts, and software shell/window-chrome scenes. 76 host tests cover what exists. It is not a complete app framework; dialogs are a placeholder and there is no accessibility tree. |
| 5 | **Settings + File Explorer** | Native Settings application editing real JiuXiao/system configuration with migrations and validation; functional file explorer with XDG user directories, file operations, and desktop integration. | **File Manager and a first Settings version implemented.** The native Rust/Smithay File Manager supports XDG directories, tabs/history, search, sorting, list/grid views, create/rename/copy/cut/paste, drag-and-drop, trash and delete, preview, recent files and `.desktop` integration. The native Settings app edits the real config and exposes About, WLAN, network, display (theme, text size, wallpaper), sound (volume/mute through `wpctl`), notifications, taskbar (position, auto-hide, search, icon size, opacity), app grid, storage, power, language, accessibility and restore-defaults pages, with network interface details. Both are localized in Vietnamese, English and Chinese. Removable media, Wi-Fi connection management, broader Settings coverage and dedicated end-to-end tests remain. |
| 6 | **Browser** | Native/embedded browser application with tabbed browsing, navigation, downloads, history, and safe sandboxing strategy. | **Planned.** No browser code in this milestone. |
| 7 | **App Store + System Monitor** | Package-backed application catalog/install flow (no fake installs) and a real process/resource monitor. | **Planned.** |
| 8 | **Remaining system applications** | Gallery, media player, text editor, calculator, calendar, screenshot, archive manager, and terminal. | **Planned.** Directory placeholders and scope notes exist under `applications/`. |
| 9 | **Effects and GPU optimization** | GPU blur/material passes, cached offscreen surfaces, rounded clipping, shadows, animation scheduling, damage/occlusion tuning, measured frame pacing, idle CPU/RAM, and multi-monitor scaling. | **Partially done.** On-demand redraw replaced the continuous 60 fps repaint (idle CPU measured at ~0.25% nested and ~0.8% on the DRM/llvmpipe path); cached backdrop blur is used only behind the launcher and window previews. On software GL the launcher multi-pass blur is skipped, frames use full-output damage and `glFinish`, and partial damage returns on hardware GL. Still missing: occlusion culling, shadow/animation scheduling, a GPU display-list/SDF/Dual Kawase UI renderer, release-build measurements and multi-output scaling. |
| 10 | **Arch Linux packaging** | PKGBUILD, dependency validation, systemd user services, Wayland session entry, install/uninstall/upgrade paths, and independent login session without requiring KDE. | **Scaffold only.** CLI can stage Arch sources for Cargo applications (plus real checksums); `packaging/arch/` for JiuXiao OS is untested. No `makepkg`/`pacman` or working display-manager session entry; the DRM/KMS backend exists but a packaged independent session is not implemented. |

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
  runtime discovery/launch, `jiuxiao` CLI, six templates, and developer docs.
  Current verified state: 97 host tests pass across core/UI/SDK/runtime/CLI;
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

## Milestone 0 - repository and feasibility (complete for this host)

- Inspect the empty workspace and all supplied reference images.
- Pin Smithay `0.7.1` and verify the Linux target can be type-checked from this
  host.
- Record the host limitation: this Windows machine has no Linux kernel, WSL,
  Wayland session, or GPU access for the compositor. It cannot provide a
  runtime compositor test.
- Deliver the environment report, architecture documents, and dependency
  inventory in `docs/`.

## Snapshot - 2026-12-28 (native File Manager on a visible VM display)

Implemented and evidenced:

- Native File Manager with reference-matched light chrome, colored filled
  sidebar glyphs, yellow quick-access folders with amber outline emblems, and
  38 px category chips. Built and launched under Weston in the visible QEMU
  guest.
- `jiuxiao-ui` taskbar/window-chrome rendering and official HMSymbol catalog
  (52 tests), including the supplied Launchpad, Task View, File Manager and
  Browser artwork.
- QEMU test VM runs with `-display gtk`; no headless `-display none` test is
  accepted as visible-UI evidence.
- Default workspace host tests: 97 passed. Linux target checks pass for
  compositor and File Manager (two dead-code warnings in the File Manager).
- The nested JiuXiao compositor reaches its ready state in the Arch guest,
  using Weston as its host. A visible compositor window was not observed yet.

Still not verified or not implemented:

- A complete compositor desktop/taskbar session visible on the QEMU display.
- Dedicated automated File Manager tests, pointer/keyboard runtime test suite,
  real GTK/Qt/Electron compatibility, packaging, Qt templates, and all system
  services behind the SDK.

## Snapshot - 2026-12-27 (earlier milestone)

Implemented and verified on the Windows host:

- `jiuxiao-core` (31 tests), `jiuxiao-ui` (25 at that time), `jiuxiao-sdk` (6),
  `jiuxiao-runtime` (3), `jiuxiao-cli` (5): **70 host tests pass**.
- CLI end-to-end for `rust-sdk`: create, doctor, build, run, package
  `--prepare-only`; `system-integrated` built and run; `rust-qt-qml` Rust core
  built as a static library.
- Linux-target `cargo check` for `jiuxiao-compositor` passes with no warnings.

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
