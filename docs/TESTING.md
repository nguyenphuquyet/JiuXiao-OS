# Testing

This page records what was actually run, on which machine, and what remains
unverified. Results below are from 2026-12-29 through 2026-12-31 on the Windows
development host and the Arch Linux guest described in
[`ENVIRONMENT.md`](ENVIRONMENT.md), through the Skia GPU work on top of
JiuXiao OS 1.3.8 (branch `feat/skia-gpu`).

## Host test results (last recorded run: 1.1.1)

| Crate | Tests | Result | Log |
|---|---:|---|---|
| `jiuxiao-core` | 46 | passed | [`test-reports/2026-12-29-jiuxiao-1.1.1-host-tests.log`](test-reports/2026-12-29-jiuxiao-1.1.1-host-tests.log) |
| `jiuxiao-ui` | 79 | passed | same |
| `jiuxiao-sdk` | 6 | passed | same |
| `jiuxiao-runtime` | 3 | passed | same |
| `jiuxiao-cli` | 5 | passed | same |
| **Total** | **139** | **139 passed, 0 failed** | |

The Windows host suite was not re-run after 1.1.1. The complete 1.1.2, 1.1.5,
1.1.9 and 1.2.0 workspaces, including the host-testable crates, were instead
built and tested in the Arch Linux guest (162, 164, 167 and 168 passed
respectively; see the checks below). For 1.2.1 the guest ran the changed
compositor and File Manager suites (17 and 15 tests, 32 passed) rather than a
fresh full-workspace run; see the 1.2.1 check below. The complete 1.2.2
workspace was then built and tested in the guest: **172 passed, 0 failed**
(see the 1.2.2 check below). The complete 1.2.3 workspace was then built and
tested in the guest: **172 passed, 0 failed** (see the 1.2.3 check below).
The complete 1.2.5 workspace was built there in 9m 17s; after the one-file
1.2.6 view update the complete workspace passed **179 tests, 0 failed**; 1.2.7
built in 4m 59s; and after the 1.2.8 File Manager update the complete workspace
passed **185 tests, 0 failed** (see the 1.2.5-1.2.8 checks below). The complete
1.3.0 workspace (including the File Manager/Settings `WouldBlock` fix) passed
**187 tests, 0 failed** (see the 1.3.0 check below). The complete 1.3.4 and
1.3.5 workspaces passed **187 tests, 0 failed** each (see the 1.3.2/1.3.4 and
1.3.5 checks below). The 1.3.6 test build `bl1` built in 2m 10s and passed
**187 tests, 0 failed** (see the 1.3.6 check below).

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
crates were linked and run in the guest as described below. No separate
Windows-to-Linux cross-check was repeated for 1.1.2; the matching source tree
was compiled and tested natively in the guest.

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
release-build frame-time/VRAM budget. At the time of this run the shell UI was
still CPU-rasterized; the later Skia GPU migration supersedes that (see
[SKIA_GPU.md](SKIA_GPU.md)), while the display-list/SDF/Dual Kawase GPU UI
redesign is still not implemented.

### JiuXiao OS 1.1.2 check (2026-12-30)

The 1.1.2 source archive was extracted into a separate tree on the same Arch
Linux guest (`/home/arch/harmony-1.1.2`). The VM was running with VMware
SVGA3D hardware GL on the native DRM/KMS backend: the log reported
`GPU renderer detected renderer=SVGA3D; build: RELEASE;  LLVM;` and
`Virtual-1` at 1280 x 800 @ 60 Hz. The 1.1.2 compositor and both applications
were built and started from that tree.

- **Build.** `cargo build --locked -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 13m 05s with **0 warnings and 0 errors** (`BUILD_RC=0`). Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.2-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.1.2-vm-build.log).
- **Workspace tests.** `cargo test --locked --workspace` finished with
  `TEST_RC=0`: **162 passed, 0 failed**. Breakdown: CLI 5, compositor 11,
  core 46, File Manager 12, runtime 3, SDK 6, Settings 0, UI 79 (the remaining
  runs were doc-tests with 0 tests). Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.2-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.1.2-vm-tests.log).
- **Lock screen.** `Super+L` from the File Manager/Settings desktop showed the
  lock screen over the wallpaper with the clock, localized date, avatar
  placeholder, `arch` display name and status symbols; the two client windows
  were hidden. Clicking the avatar revealed the password field. A wrong
  password showed `Sai mật khẩu` and kept the session locked; the correct local
  account password returned to the desktop with both applications still
  running. PAM ran against the `/etc/pam.d/system-auth` fallback because
  `/etc/pam.d/jiuxiao-lock` was not installed on the VM. Screenshots:
  [`locked`](test-reports/2026-12-30-jiuxiao-1.1.2-lock.png),
  [`wrong password`](test-reports/2026-12-30-jiuxiao-1.1.2-lock-wrong-password.png)
  and [`unlocked`](test-reports/2026-12-30-jiuxiao-1.1.2-unlocked.png).
- **Lock idle behavior.** With the lock screen left idle for 5 seconds, a
  `drm_mode_atomic_ioctl` kprobe recorded **0 calls** and the debug compositor
  used 14 CPU ticks (HZ=100, about 2.8% of one core). With the desktop
  unlocked and idle it recorded **0 calls** and 16 ticks (about 3.2%),
  with both clients still alive.
- **Account page.** The Settings **Tài khoản cục bộ** page rendered the login
  name `arch`, standard-user type, UID 1000, home `/home/arch`, shell
  `/usr/bin/bash`, the display-name field, the avatar path field and the
  password section. Clicking **Lưu** with the existing name `arch` created
  `~/.config/jiuxiao-os/display-name` containing `arch` (4 bytes) and showed
  `Đã lưu`. Writing `Demo 112` to that file and locking showed `Demo 112` on
  the lock screen; the file was restored to `arch`, Settings was reopened
  under the `arch` user, and the sidebar and page again showed `arch`.
  Screenshots:
  [`saved account page`](test-reports/2026-12-30-jiuxiao-1.1.2-account-saved.png)
  and [`display name on the lock screen`](test-reports/2026-12-30-jiuxiao-1.1.2-lock-display-name.png).
- **Not exercised end to end in 1.1.2.** Setting or removing an avatar,
  changing the account password through Settings, the optional AccountsService
  `busctl` calls and auto-lock were not performed. Synthetic `ydotool` typing
  into the display-name field was unreliable (dropped keys and Telex
  composition), so the changed-name path was checked at the file-to-lock
  boundary; the run does not establish whether that synthetic-input behavior
  is an application issue.

The runtime log is
[`test-reports/2026-12-30-jiuxiao-1.1.2-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.1.2-drm-runtime.log).
The earlier hardware-GL verification (launcher blur, window-preview hover and
window drag) remains in [`DRM.md`](DRM.md); its source tree was the 1.1.1
baseline.

### JiuXiao OS 1.1.5 check (2026-12-30)

The 1.1.5 source archive was extracted into `/home/arch/harmony-1.1.5` on the
same Arch Linux guest. The previous 1.1.4 `target/` directory was reused for an
incremental build, and the five source files changed from 1.1.4 were touched so
Cargo did not reuse stale artifacts for them (the archive preserves older
mtimes).

- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 6m 26s with **0 warnings and 0 errors** (`BUILD_RC=0`). Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.5-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.1.5-vm-build.log).
  The rebuilt `jiuxiao-settings` contains the new 1.1.5 strings (for example
  `Manage storage` / `Quản lý dung lượng` and `App details`).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **164 passed, 0 failed**. Breakdown: CLI 5, compositor 11,
  core 46, File Manager 12, runtime 3, SDK 6, Settings 0, UI 81 (the remaining
  runs were doc-tests with 0 tests). Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.5-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.1.5-vm-tests.log).
- **Visible DRM session.** The running `tty2` session was switched from the
  1.1.3 unit (`jiuxiao-drm-113.service`) to the 1.1.5 build
  (`jiuxiao-drm-115.service`). The log reported the SVGA3D hardware GL
  renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and `JiuXiao compositor is
  ready`. The 1.1.5 File Manager and Settings were launched on `wayland-1`
  from `/home/arch/harmony-1.1.5/target/debug`. Runtime log:
  [`test-reports/2026-12-30-jiuxiao-1.1.5-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.1.5-drm-runtime.log).
- **Not exercised end to end in 1.1.5.** The new Apps page (icons, `pacman -Qo`
  package versions, detail subpage and launch), the Storage page's background
  scan and manage-storage action, the volume slider, the display preview and
  the Wi-Fi/Bluetooth device rows were compiled and unit-tested but not driven
  through the visible VM UI in this run.

### JiuXiao OS 1.1.9 check (2026-12-30)

The 1.1.9 source archive was extracted into `/home/arch/harmony-1.1.9` on the
same Arch Linux guest, reusing the `target/` directory from the 1.1.7 build.
It is the cumulative tree: the 1.1.6 taskbar network indicator, the 1.1.7 live
Control Center and the 1.1.8/1.1.9 File Manager changes are all present.

- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 9m 39s with **0 errors and 2 dead-code warnings**
  (`shrink_to_fit` and `label_lines` in `jiuxiao-ui`, inherited from the
  1.1.7 source) and `BUILD_RC=0`. The rebuilt binaries contain `dnd_icon`
  (compositor), `brightnessctl` (Settings) and `file-manager-pins` (File
  Manager). Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.9-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.1.9-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **167 passed, 0 failed**. Breakdown: CLI 5, compositor 13
  (including the two `network.rs` tests), core 46, File Manager 14 (including
  Quick access pin persistence and the folder drop rules), runtime 3, SDK 6,
  Settings 0, UI 80. Log:
  [`test-reports/2026-12-30-jiuxiao-1.1.9-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.1.9-vm-tests.log).
- **Visible DRM session.** The running `tty2` session was switched from
  `jiuxiao-drm-115.service` to the 1.1.9 build
  (`jiuxiao-drm-119.service`). The log reported the SVGA3D hardware GL
  renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and `JiuXiao compositor is
  ready`; the 1.1.9 File Manager and Settings were launched on `wayland-1`.
  The guest's only physical link is `eth0` (`type=1`, `carrier=1`, no wireless
  directory), so `network::status()` selects the wired taskbar glyph there.
  Runtime log:
  [`test-reports/2026-12-30-jiuxiao-1.1.9-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.1.9-drm-runtime.log).
- **Not exercised end to end in 1.1.9.** The 1.1.7 Control Center's live
  WLAN/Bluetooth/airplane toggles, brightness and volume sliders, Sound/WLAN
  subpages and shortcuts; the 1.1.6 Wi-Fi signal-bar levels and offline glyph
  (unit-tested only); and the 1.1.9 File Manager pin/unpin menus and
  cross-window drag ghost (pin persistence and drop rules are unit-tested).
  All were compiled and covered by the unit tests noted above, not driven
  through the visible VM UI in this run.

### JiuXiao OS 1.2.0 check (2026-12-30)

The 1.2.0 archive was extracted into `/home/arch/harmony-1.2.0` and reused the
1.1.9 `target/` directory. It differs from 1.1.9 in one source file,
`applications/file-manager/src/app.rs`: Quick access tiles now open the same
pin/open/unpin menu as sidebar folders, and toolbars, headings and blank
window chrome no longer open the background menu.

- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 14m 36s with **0 errors and the same two dead-code warnings** in
  `jiuxiao-ui` (`shrink_to_fit`, `label_lines`); `BUILD_RC=0`. Log:
  [`test-reports/2026-12-30-jiuxiao-1.2.0-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.2.0-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **168 passed, 0 failed**. Breakdown: CLI 5, compositor 13,
  core 46, File Manager 15 (adds `right_click_on_blank_chrome_opens_nothing`),
  runtime 3, SDK 6, Settings 0, UI 80. Log:
  [`test-reports/2026-12-30-jiuxiao-1.2.0-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.2.0-vm-tests.log).
- **Visible DRM session.** The running `tty2` session was switched from
  `jiuxiao-drm-119.service` to the 1.2.0 build
  (`jiuxiao-drm-120.service`). The log reported the SVGA3D hardware GL
  renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and `JiuXiao compositor is
  ready`; the 1.2.0 File Manager and Settings were launched on `wayland-1`.
  Runtime log:
  [`test-reports/2026-12-30-jiuxiao-1.2.0-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.2.0-drm-runtime.log).
- **Not exercised end to end in 1.2.0.** The Quick access tile right-click
  menu and the absence of a background menu on toolbars, headings and blank
  chrome are covered by unit tests only (see above). The cumulative
  1.1.6-1.1.9 runtime gaps listed in the 1.1.9 check remain for this build.

### JiuXiao OS 1.2.1 check (2026-12-30)

The 1.2.1 archive was extracted into `/home/arch/harmony-1.2.1` and reused the
1.2.0 `target/` directory. The baseline 1.2.1 zip built in 25m 00s
(`BUILD_RC=0`) with the same two `jiuxiao-ui` dead-code warnings. The desktop
work below was then layered onto that tree and rebuilt incrementally.

- **Desktop extension.** The compositor has `src/desktop.rs`; this tree adds
  inline rename, Cut/Copy/Paste, icon drag repositioning persisted to
  `~/.config/jiuxiao/desktop-positions`, PNG/JPEG thumbnails, an
  interface-language context menu, and desktop/File Manager drag-and-drop.
  Input, state, handlers and the backend are wired to it. The File Manager
  accepts external `text/uri-list` offers and publishes its outgoing drag
  paths for desktop drops. The supplied `view.rs` layout update (full-width
  listing, list header under the toolbar, scrollbar at `right - 7`) is
  applied. `jiuxiao-compositor` now depends on the workspace `image` crate
  with the `jpeg` feature.
- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager`
  finished the compositor in 9m 16s after two compile fixes (the `keysyms`
  path and `mut` rename state), `BUILD_RC=0`. The File Manager was then
  rebuilt alone after the supplied `view.rs` update: 16m 12s, `BUILD_RC=0`,
  0 errors and the two existing `jiuxiao-ui` dead-code warnings. Logs:
  [`test-reports/2026-12-30-jiuxiao-1.2.1-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.2.1-vm-build.log)
  and
  [`test-reports/2026-12-30-jiuxiao-1.2.1-file-manager-view-build.log`](test-reports/2026-12-30-jiuxiao-1.2.1-file-manager-view-build.log).
- **Targeted tests.** `cargo test --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager`
  passed: **17 compositor tests** (13 from 1.2.0 plus four new desktop tests:
  unique names, copy/move into a directory, URI-list round-trip and icon-cell
  collision) and **15 File Manager tests**, 0 failed, `TEST_RC=0`. Log:
  [`test-reports/2026-12-30-jiuxiao-1.2.1-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.2.1-vm-tests.log).
  The full workspace suite was not re-run for 1.2.1.
- **Visible DRM session and synthetic input.** `tty2` was switched from
  `jiuxiao-drm-120.service` to `jiuxiao-drm-121.service`; the log reported the
  SVGA3D hardware GL renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and
  `JiuXiao compositor is ready` on `wayland-1`. With demo files in
  `/home/arch/Desktop`, synthetic pointer input opened the Vietnamese desktop
  context menu and created `Thư mục mới`, dragged an icon to a new grid cell
  and persisted its position in `~/.config/jiuxiao/desktop-positions`, and
  exercised the inline rename editor with synthetic keyboard input (the key
  injector only sends lowercase characters, so the test file ended up as
  `ewame.txt`). The rebuilt File Manager was launched on the same session at
  16:15. Runtime log:
  [`test-reports/2026-12-30-jiuxiao-1.2.1-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.2.1-drm-runtime.log).
- **Not exercised end to end in 1.2.1.** Cross-window drag-and-drop between
  the desktop and File Manager in either direction, visual image-thumbnail
  rendering, and desktop Cut/Copy/Paste through the UI were compiled and
  covered only by the unit tests above (copy/move tree, URI list, unique
  names); they were not driven end to end in the visible VM.

### JiuXiao OS 1.2.2 check (2026-12-30)

The 1.2.2 archive was overlaid onto `/home/arch/harmony-1.2.1` so Cargo could
reuse the 1.2.1 `target/`, after stopping the visible DRM session to avoid
starving the compositor during the rebuild. The Rust sources, manifests and
`Cargo.lock` match the 1.2.2 zip.

- **Changes.** New shared `controls::menu` component used by the Desktop and
  File Manager menus; Desktop dark mode and dirty/flush repaint at most once
  per frame; dragging moves all selected icons; Enter opens the selection, F5
  refreshes and Ctrl+A selects all; the background menu adds Paste alongside
  New folder, New text file and Refresh. The File Manager `view.rs` uses the
  compact list/menu layout. The earlier `docs/LOCK_SCREEN.md` is part of the
  archive again.
- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 8m 58s with **0 errors and the same two `jiuxiao-ui` dead-code
  warnings** (`shrink_to_fit`, `label_lines`); `BUILD_RC=0`. Log:
  [`test-reports/2026-12-30-jiuxiao-1.2.2-vm-build.log`](test-reports/2026-12-30-jiuxiao-1.2.2-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **172 passed, 0 failed**. Breakdown: CLI 5, compositor 17
  (13 plus four desktop tests), core 46, File Manager 15, runtime 3, SDK 6,
  Settings 0, UI 80. Log:
  [`test-reports/2026-12-30-jiuxiao-1.2.2-vm-tests.log`](test-reports/2026-12-30-jiuxiao-1.2.2-vm-tests.log).
- **Visible DRM session.** The display was restarted as
  `jiuxiao-drm-122.service` on `tty2` (binary built in the overlaid
  `harmony-1.2.1` tree; `/home/arch/harmony-1.2.2` is a symlink to it). The log
  reported the SVGA3D hardware GL renderer, `Virtual-1` at 1280 x 800 @ 60 Hz
  and `JiuXiao compositor is ready` on `wayland-1`. The 1.2.2 binaries were
  copied into `/home/arch/.local/bin`, replacing older installed copies used
  by the taskbar launcher; a synthetic taskbar click then started
  `jiuxiao-file-manager` (PID 61613), which stayed running, and the session
  logged no DRM page-flip or vblank errors during the check. Runtime log:
  [`test-reports/2026-12-30-jiuxiao-1.2.2-drm-runtime.log`](test-reports/2026-12-30-jiuxiao-1.2.2-drm-runtime.log).
- **VM freeze note.** During earlier 1.2.1 testing the visible display froze
  while Cargo was rebuilding `jiuxiao-ui` with the DRM compositor running
  (repeated `could not queue the DRM frame` page-flip warnings, low CPU);
  restarting the compositor restored it. The final 1.2.2 build stopped the
  DRM session first, and the restarted session reported zero DRM errors.
- **Not exercised end to end in 1.2.2.** The shared menu component, dark mode
  and per-frame repaint are covered by the compositor/UI tests and the visible
  session, but the new Enter/F5/Ctrl+A shortcuts, multi-icon dragging,
  cross-window drag-and-drop, visual thumbnails and desktop Cut/Copy/Paste
  were not all driven in the visible VM in this run.

### JiuXiao OS 1.2.3 check (2026-12-31)

The 1.2.3 archive was extracted and compared against 1.2.2. Only five source
files differ: `applications/file-manager/src/view.rs`,
`compositor/jiuxiao-compositor/src/desktop.rs`,
`compositor/jiuxiao-compositor/src/input.rs`,
`framework/jiuxiao-ui/src/components/flyouts.rs` and
`framework/jiuxiao-ui/src/controls/menu.rs`. They replace the ad-hoc menu
state with a reusable `ContextMenu<A>` (auto-width panels, Up/Down/Enter
navigation) shared by the desktop, File Manager and shell taskbar right-click
menus.

The workspace Rust sources, manifests and `Cargo.lock` were hash-compared with
the 1.2.3 zip and match; the source declares 172 `#[test]` functions. The VM
had gone offline overnight and was started again with VMware
(`HarmonyArch.vmx`) before this run. The 1.2.3 tree was overlaid onto the
`/home/arch/harmony-1.2.1` build directory to reuse its `target/`, with the
DRM session stopped during the rebuild.

- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli`
  finished in 8m 12s with **0 errors and the same two `jiuxiao-ui` dead-code
  warnings** (`shrink_to_fit`, `label_lines`); `BUILD_RC=0`. Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.3-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.2.3-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **172 passed, 0 failed**. Breakdown: CLI 5, compositor 17,
  core 46, File Manager 15, runtime 3, SDK 6, Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.3-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.2.3-vm-tests.log).
- **Visible DRM session.** `tty2` was started as `jiuxiao-drm-123.service`
  (binary built in the overlaid `harmony-1.2.1` tree;
  `/home/arch/harmony-1.2.3` is a symlink to it). The log reported the SVGA3D
  hardware GL renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and `JiuXiao
  compositor is ready` on `wayland-1`. The 1.2.3 binaries were copied into
  `/home/arch/.local/bin`; a synthetic taskbar click launched File Manager
  (PID 2851), which stayed running, and the session logged zero DRM page-flip
  or vblank errors during the check. Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.2.3-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.2.3-drm-runtime.log).
- **Not exercised end to end in 1.2.3.** The new Up/Down/Enter menu
  navigation, auto-width panels and shared taskbar right-click menus were
  compiled and covered only by the existing 172-test workspace run; they were
  not separately driven in the visible VM.

### JiuXiao OS 1.2.5 and 1.2.6 check (2026-12-31)

The 1.2.5 archive was extracted and compared with 1.2.3: 29 source files
changed, adding the `applications/viewer` crate (`jiuxiao-viewer`, an image
viewer/audio player with a **Mở bằng…** chooser) and
`compositor/src/dnd.rs` (drag drop verdict, cursor shape, Trash drop zone,
taskbar-app drop targets and the desktop-drop freeze fix). File Manager gains
Open with, compositor-drawn remote menus and `file://` / `jiuxiao-files://`
deep links; Settings accepts `jiuxiao-settings://<page>`; core/runtime gain
`MimeType` parsing and `%f/%F/%u/%U` file-argument launch plans.

The VM (restarted with VMware) had its DRM session stopped for the build. The
first offline build stopped on the missing `gif v0.14.2` crate required by
the viewer's image features; it was downloaded directly into the VM cargo
cache from crates.io and its SHA-256 matched `Cargo.lock` before the build
was restarted.

- **Build.** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-viewer -p jiuxiao-cli`
  finished in 9m 17s with 0 errors and the same two `jiuxiao-ui` dead-code
  warnings (`BUILD_RC=0`). Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.5-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.2.5-vm-build.log).
- **1.2.6 delta.** Only `applications/file-manager/src/view.rs` changed:
  `LIST_TOP_GAP = 6` below the list header and matching scroll metrics. The
  File Manager alone was rebuilt in 50.70s, `BUILD_RC=0`. Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.6-file-manager-build.log`](test-reports/2026-12-31-jiuxiao-1.2.6-file-manager-build.log).
- **Workspace tests (1.2.6).** `cargo test --locked --offline --workspace`
  finished with `TEST_RC=0`: **179 passed, 0 failed**. Breakdown: CLI 5,
  compositor 23, core 47, File Manager 15, runtime 3, SDK 6, viewer 0,
  Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.6-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.2.6-vm-tests.log).
- **Visible DRM session.** `jiuxiao-drm-126.service` started on `tty2` with
  the SVGA3D hardware GL renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and
  `JiuXiao compositor is ready` on `wayland-1`. The File Manager, Settings and
  viewer binaries were copied into `/home/arch/.local/bin` and their desktop
  entries into `~/.local/share/applications`. A synthetic taskbar click
  launched File Manager (PID 18062) and `jiuxiao-viewer` opened the sample
  `~/Desktop/Hình nền mẫu.png` (PID 18074); the session reported zero DRM
  errors. Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.2.6-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.2.6-drm-runtime.log).
- **Not exercised end to end.** The drag verdict labels/cursor, Trash zone,
  dropping files on taskbar app buttons, File Manager's Open with chooser,
  viewer audio playback and keyboard shortcuts, and the deep-link arguments
  were compiled and unit-tested where applicable but not driven in the
  visible VM in this run.

### JiuXiao OS 1.2.7 and 1.2.8 check (2026-12-31)

1.2.7 changed seven files (File Manager `app`/`dnd`/`main`/`view` and
`jiuxiao-ui` window `header`/`mod`/`model`): real caret/selection editing in
address and search fields (click, Shift selection, character/word movement,
Home/End, Backspace/Delete, Ctrl+A/C/X/V, text clipboard publishing, clear
search), clickable address breadcrumbs, and hiding the gallery sidebar entry
unless a gallery application is installed. 1.2.8 added
`applications/file-manager/src/providers.rs` and changed four File Manager
source files for opt-in **Từ ứng dụng khác** sidebar providers
(`X-JiuXiao-Sidebar=true`, `X-JiuXiao-SidebarPath=...`) and independent
sidebar scrolling.

- **Build.** With the DRM session stopped, the 1.2.7 build finished in 4m 59s
  (`BUILD_RC=0`, the same two UI dead-code warnings); the 1.2.8 File Manager
  rebuild alone finished in 1m 19s (`BUILD_RC=0`). Logs:
  [`test-reports/2026-12-31-jiuxiao-1.2.7-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.2.7-vm-build.log)
  and
  [`test-reports/2026-12-31-jiuxiao-1.2.8-file-manager-build.log`](test-reports/2026-12-31-jiuxiao-1.2.8-file-manager-build.log).
- **Workspace tests (1.2.8).** `cargo test --locked --offline --workspace`
  finished with `TEST_RC=0`: **185 passed, 0 failed**. Breakdown: CLI 5,
  compositor 23, core 47, File Manager 21, runtime 3, SDK 6, viewer 0,
  Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.2.8-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.2.8-vm-tests.log).
- **Visible DRM session.** `jiuxiao-drm-128.service` started on `tty2` with
  the SVGA3D renderer and `JiuXiao compositor is ready` on `wayland-1`. The
  installed copies in `~/.local/bin` were refreshed and a synthetic taskbar
  click launched File Manager (PID 21055), though repeated launches from the
  compositor then reproduced the `WouldBlock` exit described under 1.3.0.
  Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.2.8-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.2.8-drm-runtime.log).
- **Not exercised end to end in 1.2.7/1.2.8.** Address/search editing keys,
  breadcrumb clicks and the **Từ ứng dụng khác** rows (no opt-in provider app
  is installed in the VM) were covered by the 185-test run but not driven
  separately through the visible UI.

### JiuXiao OS 1.3.0 file dialog and WouldBlock fix (2026-12-31)

The 1.3.0 archive was compared with 1.2.8: eight files are new (the File
Manager `src/picker.rs`, the new `applications/file-portal` crate using
zbus/blocking, `applications/portal-test/` QML client and
`packaging/portal/` registration files) and twelve changed (File Manager
`app`/`main`/`view`, compositor `main`, core i18n, UI window
`header`/`model`/`render`/`titlebar`, workspace manifests and PKGBUILD). The
new zbus ecosystem crates were downloaded from crates.io in the guest during
the build.

- **File Manager crash fixed.** File Manager opened from the compositor was
  intermittently exiting with `Error: Io(Os { code: 11, kind: WouldBlock })`
  while a manual SSH launch stayed up. `wayland-backend`'s
  `EventQueue::flush` reports a full outgoing socket buffer as
  `WaylandError::Io(WouldBlock)`, and the File Manager used
  `event_queue.flush()?`; Settings had the same `connection.flush()?` in its
  background-result loop. Both now ignore `WouldBlock` and retry on the next
  loop. This is a deliberate source difference from the 1.3.0 zip (the first
  patch used the private `wayland_client::WaylandError` path and failed to
  compile; it was corrected to `wayland_client::backend::WaylandError`).
- **Build.** `cargo build --locked -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-viewer -p jiuxiao-cli -p jiuxiao-file-portal`
  finished in 7m 07s with 0 errors and the same two `jiuxiao-ui` dead-code
  warnings; `BUILD_RC=0`. The picker, the viewer and the new portal binary were
  all linked. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.0-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.3.0-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **187 passed, 0 failed**. Breakdown: CLI 5, compositor 23,
  core 47, File Manager 23, file-portal 0, runtime 3, SDK 6, viewer 0,
  Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.0-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.3.0-vm-tests.log).
- **Visible session and crash-fix check.** `jiuxiao-drm-130.service` started
  on `tty2` with the SVGA3D renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and
  `JiuXiao compositor is ready` on `wayland-1`. The rebuilt File Manager,
  Settings, viewer and portal were copied into `~/.local/bin`. File Manager
  was launched from the compositor (log `launched application
  id=org.jiuxiao.files.desktop pid=27817`) and also manually; the launches
  remained alive and later File Manager openings/exits logged `exit status:
  0`, with **no `Error: Io(...WouldBlock)`** in the 1.3.0 session. The session
  reported zero DRM page-flip/vblank errors. Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.3.0-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.3.0-drm-runtime.log).
- **Not exercised end to end in 1.3.0.** The File Manager `--pick open|save`
  dialog was compiled and covered by picker unit tests but not driven through
  the visible UI. The xdg-desktop-portal/DBus flow (installing
  `packaging/portal/`, `xdg-desktop-portal` selecting the JiuXiao backend and
  a client calling `org.freedesktop.impl.portal.FileChooser`) was not
  exercised; `applications/portal-test/` was not built or run.

### JiuXiao OS 1.3.2 and 1.3.4 check (2026-12-31)

The 1.3.2 archive was compared with 1.3.0: five files added (Gallery/Music
desktop entries, viewer `src/media.rs` and two app icons) and nine changed
(viewer `Cargo.toml`/`main`/viewer desktop entry, File Manager and Settings
`main` flush handling, compositor `shell` FIRST_PARTY, UI builtin icons,
README/TESTING). The compositor now bundles four first-party entries (File
Manager, Settings, Gallery, Music) and the viewer crate builds three binaries
(`jiuxiao-viewer`, `jiuxiao-gallery`, `jiuxiao-music`). The upstream flush fix
used the private `wayland_client::WaylandError` path; the workspace keeps
`wayland_client::backend::WaylandError`. A 1.3.2 build was started in the
guest (UI, File Manager, Settings and viewer compiled) but was stopped after
~17 minutes when 1.3.4 arrived; it was not tested or launched.

1.3.4 changes seven files: File Manager `fs.rs`/`main.rs`, viewer
`content.rs`/`main.rs`/`media.rs`, compositor `desktop.rs`/`state.rs`. It
routes file opening through `jiuxiao-viewer --open`, falls back to `gio info`
for unknown MIME types, filters Open-with entries by MIME, adds a no-handler
notice, passes `WAYLAND_DISPLAY` to programs started from the desktop and
resolves sibling tools next to the compositor; upstream also corrected the
public `WaylandError` path.

- **Build (1.3.4).** `cargo build --locked --offline -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-viewer -p jiuxiao-file-portal -p jiuxiao-cli`
  finished in 4m 08s with 0 errors; `BUILD_RC=0`. Warnings: the two
  `jiuxiao-ui` dead-code functions (`shrink_to_fit`, `label_lines`), a Cargo
  warning that `applications/viewer/src/main.rs` is shared by three `[[bin]]`
  targets, and an unused `mut` warning in the viewer (reported for each of the
  three viewer binaries). Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.4-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.3.4-vm-build.log).
- **Workspace tests (1.3.4).** `cargo test --locked --offline --workspace`
  finished with `TEST_RC=0`: **187 passed, 0 failed**. Breakdown: CLI 5,
  compositor 23, core 47, File Manager 23, file-portal 0, runtime 3, SDK 6,
  viewer 0, Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.4-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.3.4-vm-tests.log).
- **Visible DRM session.** `jiuxiao-drm-134.service` started on `tty2` with
  the SVGA3D hardware GL renderer, `Virtual-1` at 1280 x 800 @ 60 Hz and
  `JiuXiao compositor is ready` on `wayland-1`. The 1.3.4 File Manager,
  Settings, viewer, Gallery, Music and portal binaries were copied into
  `/home/arch/.local/bin`, and the Gallery/Music plus the updated hidden
  **Mở bằng** desktop entries into `~/.local/share/applications`. Gallery
  (PID 33444), Music (PID 33451) and File Manager (PID 33458) were launched on
  `wayland-1` and were all still running at the check; the session had zero
  `WouldBlock` errors and zero DRM page-flip/vblank errors. Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.3.4-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.3.4-drm-runtime.log).
- **Not exercised end to end in 1.3.2/1.3.4.** Gallery browsing and ffmpeg
  video thumbnails, Music playback, the `jiuxiao-viewer --open` dispatcher,
  the **Mở bằng** dialog, the File Manager picker UI and the portal/DBus flow
  were compiled and covered by the existing unit tests only.

### JiuXiao OS 1.3.5 native Terminal (2026-12-31)

The 1.3.5 archive adds the `applications/terminal` crate, its desktop entry
and app icon, and changes the workspace Cargo manifest/lock, compositor
`state.rs`, UI builtin icons, `packaging/arch/PKGBUILD` and
`runtime/jiuxiao-runtime/src/lib.rs`. The native terminal runs a PTY-backed
shell (`$SHELL` or `/bin/sh`, `TERM=xterm-256color`), has tabs, mouse
selection/scrollback, Ctrl+Shift+C/V, Ctrl+Shift+T/W and Ctrl+Tab shortcuts,
a right-click menu, text-input-v3 IME preedit/commit and light/dark colors.
The compositor's launch-terminal action and the runtime's `Terminal=true`
handling now use `jiuxiao-terminal` instead of probing other terminal
emulators or `$TERMINAL`.

- **Build.** The build downloaded `vt100 0.15.2`, `vte 0.11.1`,
  `vte_generate_state_changes 0.1.2`, `utf8parse 0.2.2` and
  `unicode-width 0.1.14` online and finished in **5m 05s** with `BUILD_RC=0`.
  The `jiuxiao-terminal` crate compiled cleanly; the remaining warnings were
  the two `jiuxiao-ui` dead-code functions (`shrink_to_fit`, `label_lines`),
  the viewer manifest warning about `src/main.rs` shared by three binaries,
  and the viewer's unused `mut`. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.5-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.3.5-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **187 passed, 0 failed**. Breakdown: CLI 5, compositor 23,
  core 47, File Manager 23, file-portal 0, runtime 3, SDK 6, viewer 0,
  terminal 0, Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.5-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.3.5-vm-tests.log).
- **Visible DRM session and Terminal.** `jiuxiao-drm-135.service` ran on
  `tty2` with the SVGA3D hardware GL renderer, `Virtual-1` at 1280 x 800 @
  60 Hz and `JiuXiao compositor is ready` on `wayland-1`. The Terminal,
  Gallery, Music, viewer and portal binaries were copied to
  `/home/arch/.local/bin`. `jiuxiao-terminal -e sh -c '...; sleep 3600'` ran a
  child process through the PTY with `TERM=xterm-256color` and
  `SHELL=/usr/bin/bash`; the checked session had zero `WouldBlock` and zero
  DRM page-flip/vblank errors. The compositor then launched Terminal from
  `org.jiuxiao.terminal.desktop` and a prompt was visible in the VM. Runtime
  log:
  [`test-reports/2026-12-31-jiuxiao-1.3.5-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.3.5-drm-runtime.log).
- **Launchpad/PATH finding.** The compositor service's `PATH` did not include
  `/home/arch/.local/bin`, while the desktop entry uses `Exec=jiuxiao-terminal`;
  the first launch therefore logged `failed to start 'jiuxiao-terminal': No
  such file or directory`. Terminal, Gallery, Music, viewer and the portal
  were symlinked into `/usr/local/bin`, after which Terminal launched from the
  launcher. This is a guest deployment detail, not a source change.
- **Foot removal.** `pacman -Rns --noconfirm foot` removed `foot 1.29.0-2`,
  `fcft 3.3.3-1` and `libutf8proc 2.12.0-1`; the Foot, Foot Client and Foot
  Server desktop entries and processes were gone. The compositor was
  restarted to discard its cached application list (it reads desktop entries
  at startup); the refreshed launcher grid was not separately captured.
- **`WouldBlock` handling.** The zip's terminal used `queue.flush()?` in its
  main loop. This tree applies the same transient-`WouldBlock` retry as the
  File Manager and Settings, using the public
  `wayland_client::backend::WaylandError` path. The staged 1.3.5 tree also
  keeps that public path in Settings, where the zip uses the private
  `wayland_client::WaylandError`. These are deliberate source differences
  from the 1.3.5 archive.
- **Not exercised end to end in 1.3.5.** Interactive typing/editing, new,
  closed and switched tabs, mouse selection, scrollback, clipboard shortcuts
  and context menu, IME preedit/commit and window resize were compiled but not
  driven separately. The refreshed launcher grid after removing Foot was not
  captured. Gallery browsing, Music playback, `--open`, **Mở bằng**, the File
  Manager picker UI and the portal/DBus flow were not exercised in this run.

### JiuXiao OS 1.3.6 Gallery/Music titlebar test (bl1) (2026-12-31)

The 1.3.6 archive differs from 1.3.5 in five files (`Cargo.lock`, viewer
`Cargo.toml`/`main.rs`/`media.rs` and `packaging/arch/PKGBUILD`). The initial
1.3.6 variant drew its own client-side window chrome in Gallery and Music.
The supplied test archive `JiuXiao_OS_1.3.6 (bl1).zip` differs from that
variant in the three viewer files: it enables the `unstable` feature of
`wayland-protocols`, binds `zxdg_decoration_manager_v1`, requests
`ServerSide` decoration for the two media windows before the first commit,
and removes the custom chrome/hover handling from `media.rs`. The 560 x 420
minimum size, dark-aware viewer colors, `jiuxiao-viewer --open` routing and
the PKGBUILD packaging of `jiuxiao-viewer`, `jiuxiao-gallery` and
`jiuxiao-music` remain. The compositor already implements
`XdgDecorationHandler` and replies `ServerSide`; no compositor source changed.
Only the `bl1` tree was tested.

- **Build.** `cargo build --locked -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-viewer -p jiuxiao-file-portal -p jiuxiao-cli -p jiuxiao-terminal`
  finished in **2m 10s** with `BUILD_RC=0`. Warnings were the two
  `jiuxiao-ui` dead-code functions (`shrink_to_fit`, `label_lines`), the
  viewer manifest warning about `src/main.rs` shared by three binaries, and
  the viewer's unused `mut` in `content.rs`. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.6-bl1-vm-build.log`](test-reports/2026-12-31-jiuxiao-1.3.6-bl1-vm-build.log).
- **Workspace tests.** `cargo test --locked --offline --workspace` finished
  with `TEST_RC=0`: **187 passed, 0 failed**. Breakdown: CLI 5, compositor 23,
  core 47, File Manager 23, file-portal 0, runtime 3, SDK 6, viewer 0,
  terminal 0, Settings 0, UI 80. Log:
  [`test-reports/2026-12-31-jiuxiao-1.3.6-bl1-vm-tests.log`](test-reports/2026-12-31-jiuxiao-1.3.6-bl1-vm-tests.log).
- **Visible DRM session.** The rebuilt viewer, Gallery and Music binaries
  were installed into `/home/arch/.local/bin` and tested on the continuing
  `jiuxiao-drm-135.service` session (SVGA3D, `Virtual-1` 1280 x 800 @ 60 Hz,
  `wayland-1`; the compositor source is unchanged by 1.3.6). Gallery rendered
  a single compositor-drawn titlebar labelled **Thư viện** with
  minimize/maximize/close controls and no second client-drawn titlebar; the
  screenshot was inspected. The owner opened Music from its desktop entry and
  confirmed the test build runs well. The runtime log records both Music
  launches (PIDs 42652 and 43060), each followed by exit status 0. Runtime log:
  [`test-reports/2026-12-31-jiuxiao-1.3.6-bl1-drm-runtime.log`](test-reports/2026-12-31-jiuxiao-1.3.6-bl1-drm-runtime.log).
- **Session notes.** This runtime log continues the 1.3.5 DRM session and
  includes owner interaction outside the 1.3.6 check: four DRM page-flip
  `Device or resource busy` warnings, and a `kbd-layout-viewer5` launch
  followed by a SIGABRT. No `WouldBlock` or `Error: Io` appeared.
- **Not exercised separately in 1.3.6.** Minimize/maximize/drag/close
  interactions, the 560 x 420 minimum size, light/dark switching, video
  thumbnails and audio/video playback were not recorded by an automated check.
  The owner confirmed the `bl1` test build runs well.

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

### JiuXiao OS 1.3.7/1.3.8 and Skia GPU migration (2026-12-31)

- **1.3.7** added 21 changed files plus `crates/jiuxiao-core/src/open_with.rs`:
  the shared "Mở bằng" submenu in the File Manager and desktop, the hidden
  `org.jiuxiao.openwith` chooser, real file icons/counts in the drag tile,
  the lifted-icon taskbar drag effect, the 2×2 Control Center layout and a
  year in the taskbar date. The VM build took 19m 04s (`BUILD_RC=0`). The
  workspace test then failed one UI test,
  `taskbar_overflow_never_draws_past_available_space` (79/80 passed): the
  wider clock left no room for an app at width 900. A fallback in
  `framework/jiuxiao-ui/src/components/taskbar.rs` keeps the centred layout
  while it fits anything and otherwise uses the real gap between the left
  cluster and the tray; 1280/1618 layouts are unchanged.
- **1.3.8_settings** added 9 changed files plus
  `packaging/portal/org.jiuxiao.FileManager1.service`: Settings subpages
  (display name, avatar, password, language, time zone), storage large-items
  list, app detail uninstall flow, dropdown numeric settings, the
  `org.freedesktop.FileManager1` DBus service and `jiuxiao-file-manager
  --show`. The first build failed with E0603 because Settings used the private
  `wayland_client::WaylandError` path; the tree keeps the public
  `wayland_client::backend::WaylandError` path and rebuilt in 38.25s. The
  workspace test passed **187 tests, 0 failed**.
- **Skia migration on branch `feat/skia-gpu`.** `framework/jiuxiao-gfx` is a
  Skia-backed drawing surface with the tiny-skia API subset; all 29 files that
  imported `tiny_skia` now use it. `framework/jiuxiao-gpu` adds the EGL/
  Wayland-EGL presenter used by Settings, File Manager, Viewer/Gallery/Music
  and Terminal; the compositor advertises `zwp_linux_dmabuf_v1`. With the
  Skia CPU path the workspace passed **187 tests, 0 failed**
  ([log](test-reports/2026-12-31-jiuxiao-skia-vm-tests.log)). VM builds:
  compositor+Settings 2m 54s, apps 2m 55s, both `BUILD_RC=0`.
  Runtime session `jiuxiao-drm-139` logged SVGA3D, `1280x800` and
  `zwp_linux_dmabuf_v1 global advertised`; the apps' stderr logs had no wl_shm
  fallback line and the Settings/Terminal processes mapped libEGL and
  libwayland-egl. Screenshots:
  [Settings](test-reports/2026-12-31-jiuxiao-skia-settings-gpu.png),
  [File Manager](test-reports/2026-12-31-jiuxiao-skia-file-manager-gpu.png).
  GitHub Actions run 52997242634 built the first WIP push in 4m 58s and
  uploaded binaries + logs. The app-EGL commit (7402936) initially failed
  before compiling because the host lock file was stale; `Cargo.lock` was
  synced from the VM and run 52999649880 rebuilt the branch successfully in
  9m 59s (build, workspace tests, artifact upload).
- **Shell GPU follow-up (2026-12-31):** the compositor now draws wallpaper,
  taskbar, taskbar tint and launcher/Control Center overlay into Skia GPU
  surfaces and submits them as `GlesTexture` / `TextureRenderElement`. Session
  `jiuxiao-drm-158` was verified with a clean app log, and a fresh session
  `jiuxiao-drm-159` showed the taskbar upright from the first frame before any
  pointer input
  ([shell GPU](test-reports/2026-12-31-jiuxiao-shell-gpu.png)). The VM workspace
  test run passed **187 tests, 0 failed**
  ([log](test-reports/2026-12-31-jiuxiao-shell-gpu-tests.log)). At that point
  desktop icons/selection, lock screen, server-side titlebar, task view,
  compositor menus, drag labels/ghosts and cursor were still on the CPU path;
  the follow-up below moves them onto Skia GPU surfaces; shell textures were
  created per scene build at that point (later cached, see below). Some VM
  starts still print a single
  Mesa `GL_INVALID_OPERATION` warning during the first seconds while Smithay
  and Skia share one GL context; the captured frames were correct.
  The display-list/SDF/Dual
  Kawase renderer redesign is not implemented. The EGL fallback, bare-metal
  GPUs, CI-built binaries in the VM and release-build frame-time measurements
  were not exercised. The viewer still has no `WouldBlock` flush retry (only
  File Manager, Settings and Terminal do).
- **All-shell Skia GPU follow-up (2027-01-01):** the compositor's desktop,
  lock screen, Task View, SSD titlebars, menus, drag feedback and cursor now
  also go through Skia GPU pixmaps → `GlesTexture` / `TextureRenderElement`
  (the CPU `MemoryRenderBuffer` fallback is kept). `Flipped180` accounts for
  the GL FBO bottom-left origin, and the lock overlay is ordered in front of
  the opaque wallpaper. The 1.3.9+add sources were applied unchanged; the VM
  build of compositor/viewer/file-manager took 16m01s (`BUILD_RC=0`), and the
  final clean compositor rebuild 4m13s. In the DRM VM: the lock screen was
  visible and unlocked with the account password (session 162), Task View
  thumbnails were upright (161), the desktop icon menu opened at the pointer
  and the Files taskbar menu stayed anchored to its icon (165), and the new
  Open-with chooser listed default/suggested/other apps; selecting Gallery +
  “Chỉ một lần” spawned `jiuxiao-gallery <file>` with the compositor SSD
  titlebar whose close button worked (166). The final clean session 167
  rendered desktop, taskbar, icons and cursor with no temporary pointer
  logging. An intermediate full run on the all-GPU tree before the 1.3.9 add
  sources also passed **187 tests, 0 failed**
  ([log](test-reports/2026-12-31-jiuxiao-all-gpu-tests.log)).
  Final workspace test: **187 passed, 0 failed** (`TEST_RC=0`)
  ([log](test-reports/2027-01-01-jiuxiao-workspace-tests.log)); GitHub Actions
  run 53077046622 on `main` for commit `67aa2c0` passed (`linux-build`,
  1m 48s). Screenshots:
  [desktop](test-reports/2027-01-01-all-gpu-desktop.png),
  [lock](test-reports/2027-01-01-lock-screen-gpu.png),
  [Task View](test-reports/2027-01-01-task-view-gpu.png),
  [desktop menu](test-reports/2027-01-01-desktop-menu-at-pointer.png),
  [taskbar menu](test-reports/2027-01-01-taskbar-menu-anchored.png),
  [chooser](test-reports/2027-01-01-open-with-chooser.png),
  [Gallery SSD](test-reports/2027-01-01-open-with-gallery-ssd.png).
  Still open: the intermittent Mesa `GL_INVALID_OPERATION` warning from the
  shared GL context and the display-list/SDF/Dual Kawase redesign.
- **Shell texture cache (2027-01-01):** `Pixmap` now carries a process-unique
  `cache_id` and a `revision` bumped by `data_mut()`/`with_canvas()`;
  `ShellTextureCache` in `JiuXiaoState::shell_textures` keys `GlesTexture`s on
  `(cache_id, revision)`, drops entries unused for 120 scene builds and is
  cleared on DRM GL teardown. The cursor uses the same cache. VM build
  `cargo build --locked -p jiuxiao-compositor`: **BUILD_RC=0**, 7m04s;
  incremental check 1.54s
  ([build log](test-reports/2027-01-01-gpu-shell-168-build.log)). Session
  `jiuxiao-drm-168` ran on SVGA3D: the
  desktop icon menu opened at the pointer and its hover highlight updated
  after the menu repainted, Gallery's SSD close button showed its red hover
  state and the click exited Gallery cleanly. Workspace test:
  **187 passed, 0 failed** (`TEST_RC=0`,
  [log](test-reports/2027-01-01-jiuxiao-texture-cache-tests.log)).
  Evidence:
  [menu hover](test-reports/2027-01-01-shell-texture-cache-menu-hover.png),
  [Gallery SSD](test-reports/2027-01-01-shell-texture-cache-gallery.png),
  [close hover](test-reports/2027-01-01-shell-texture-cache-titlebar-hover.png),
  [runtime log](test-reports/2027-01-01-gpu-shell-168-runtime.log).
  No hit-rate or frame-time numbers were measured, so the cache is not yet a
  claimed performance win. GitHub Actions run 53081653126 on `main` for commit
  `9c966c1` passed (`linux-build`, 1m 59s).
- **Desktop icon startup sync (2027-01-01):** `prepare_frame` now calls
  `sync_desktop()` after `ensure_buffers`, so the icon layer no longer waits
  for the first pointer event. Rebuild `cargo build --locked -p
  jiuxiao-compositor`: **BUILD_RC=0**, 2m34s
  ([build log](test-reports/2027-01-01-gpu-shell-169-build.log)). A fresh
  session `jiuxiao-drm-169` showed both desktop icons on the wallpaper before
  any pointer input
  ([screenshot](test-reports/2027-01-01-startup-icons-without-pointer.png),
  [runtime log](test-reports/2027-01-01-gpu-shell-169-runtime.log)). Workspace
  test after the fix: **187 passed, 0 failed** (`TEST_RC=0`,
  [log](test-reports/2027-01-01-jiuxiao-startup-icon-tests.log)); GitHub
  Actions run 53083052876 on `main` for commit `8ea9958` passed
  (`linux-build`, 1m 45s).
- **1.4.0 design-language update merged into the repo (2027-01-01):** the
  supplied `JiuXiao_OS_1.4.0` archive was diffed against git. It was commit
  `67aa2c0` plus 15 new files and edits to five shared files, with no overlap
  with the later cache/icon-sync commits. The 20 files were imported into the
  working tree: `controls::{data,extras,files,harmony,interact,layout,media,overlay,settings_kit}`,
  `tokens::harmony`, the revised light/dark palette and `#0A59F7` default
  accent, `components/settings.rs`, `config.rs`, QML tokens, the `dls_showcase`
  example, the `qml_tokens` test, and `docs/design/DESIGN_LANGUAGE.md` /
  `COMPONENT_STATUS.md`. Building the extracted archive tree (same sources as
  the merged working tree) ran `cargo build --locked -p jiuxiao-compositor`:
  **BUILD_RC=0**, 9m25s
  ([build log](test-reports/2027-01-01-merged-140-build.log)). Session
  `jiuxiao-drm-170` ran on SVGA3D with the merged build: both desktop icons
  were visible at startup and the shell rendered with the 1.4.0 palette
  ([screenshot](test-reports/2027-01-01-merged-140-startup.png),
  [runtime log](test-reports/2027-01-01-gpu-shell-170-runtime.log)).
  Workspace test on the merged repo: **192 passed, 0 failed** (22 result
  lines, `TEST_RC=0`; five new tests in `layout`, `interact` and
  `qml_tokens`, [log](test-reports/2027-01-01-merged-140-tests.log)).
  Making `JiuXiaoState::shell_textures` crate-private removed the
  `private_interfaces` warning; the final incremental compositor build
  (`BUILD_RC=0`, 7m13s) and workspace test rerun still passed **192 tests,
  0 failed**. GitHub Actions run 53088468503 on `main` for commit `51b1541`
  passed (`linux-build`, 1m 52s).
- **1.4.1/1.4.2/1.4.3 review candidates (2027-01-01):** the three supplied
  archives were prepared on review branches only; `main` stayed at `8ed86df`
  until the owner approved the merge (see the final two bullets).
  `JiuXiao_OS_1.4.1.patch` (33 files) added
  AccessKit a11y (`framework/jiuxiao-a11y`), `framework/jiuxiao-system`
  (files, MPRIS, notifications), notification/media/files tabs in Center,
  stateful `jiuxiao-ui` widgets plus QML components/tests and the
  `dls_showcase` example — branch `review/1.4.1` (`b3a0690`, CI run
  53093362792 passed). `JiuXiao_OS_1.4.2.zip` (full snapshot) added
  compositor-owned notification popups (`popup.rs`), the redesigned Control
  Center, and a virtual desktop Trash icon with `trash:///` and DnD support —
  branch `review/1.4.2` (`51ab4ef`, CI 53095864272 passed).
  `JiuXiao_OS_1.4.3.zip` is built from `main`, not 1.4.2: it replaces the
  virtual Trash with a real `~/.local/share/Trash` folder icon (embedded
  `user-trash*.png`), a saved `::trash` position, a modal `controls/dialog.rs`
  confirmation, the File Manager Trash sidebar/Empty Trash menu and a new
  Settings icon; its six mojibake-named duplicate files under
  `docs/references` and `.cache-fetch.log` were ignored.
  `review/1.4.3` (`4c3fc36`) merges 1.4.3's changes on top of
  `review/1.4.2` (3-way merge, base `main`); `desktop.rs` takes 1.4.3's real
  Trash, `dnd.rs` keeps 1.4.2's popup hit-testing, `render.rs` keeps popups
  and drops the drag-time trash tile, and the File Manager accepts any
  `trash:` argument. CI run 53104102646 passed in 2m 51s. VM build
  `cargo build --locked --workspace` on the merged tree: **BUILD_RC=0**,
  6m 36s ([build log](test-reports/2027-01-01-review-143-build.log)). Session
  `jiuxiao-drm-172` ran on SVGA3D; the real Trash icon was visible at
  startup
  ([screenshot](test-reports/2027-01-01-review-143-desktop.png)), a `gdbus`
  notification showed the 1.4.2 bottom-right popup
  ([screenshot](test-reports/2027-01-01-review-143-notification.png)), the
  Trash context menu listed "Mở"/"Dọn sạch thùng rác"
  ([screenshot](test-reports/2027-01-01-review-143-trash-menu.png)), "Dọn
  sạch thùng rác" opened the 1.4.3 modal confirmation with "Hủy" focused
  ([screenshot](test-reports/2027-01-01-review-143-trash-dialog.png)), and
  Esc dismissed it without deleting the eight entries in
  `~/.local/share/Trash/files`
  ([screenshot](test-reports/2027-01-01-review-143-trash-dialog-dismissed.png),
  [runtime log](test-reports/2027-01-01-review-143-runtime.log)). QML
  `tst_controls.qml` via `qmltestrunner -platform offscreen`: **5 passed, 0
  failed** ([log](test-reports/2027-01-01-review-142-qml-tests.log)).
  Workspace test on the merged tree: **209 passed, 0 failed**, 1 ignored,
  27 result lines, `TEST_RC=0`
  ([log](test-reports/2027-01-01-review-143-tests.log)). **Center
  notification conflict (resolved below):** at this point `jiuxiao-center`
  started its own `org.freedesktop.Notifications` server while the 1.4.2
  compositor already owned that name; Center logged `name already taken on
  the bus` and its Notifications tab showed "Đã có dịch vụ thông báo khác
  đang chạy"
  ([screenshot](test-reports/2027-01-01-review-142-center-notification-conflict.png)).
  Stale app processes from earlier sessions slowed the session-172 start;
  not a merged-tree regression.
- **Standalone Center app removed; review merged (2027-01-01):** the owner
  chose to remove the app entirely instead of fixing the clash. Deleted
  `applications/center` (5 files), its workspace member and `Cargo.lock`
  entry, the launcher's first-party entry and name override, and its
  `PKGBUILD` build/install lines; the remaining design-language notes were
  updated. `jiuxiao-a11y` and `jiuxiao-system` are kept, and the interim
  D-Bus control interface added only for Center was reverted, so
  notifications are owned solely by the compositor (popups, Control Center
  and the calendar flyout). VM `cargo build --locked --workspace` on the
  cleaned tree: **BUILD_RC=0**, 4m 20s
  ([log](test-reports/2027-01-01-review-143-remove-center-build.log)).
  Session `jiuxiao-drm-174` ran on SVGA3D and the launcher showed no
  "Trung tâm" entry
  ([screenshot](test-reports/2027-01-01-review-143-launcher-without-center.png),
  [desktop](test-reports/2027-01-01-review-143-remove-center-desktop.png);
  the earlier conflict screenshot is kept as history). Workspace test after
  removal: **205 passed, 0 failed**, 1 ignored, 26 result lines, `TEST_RC=0`
  ([log](test-reports/2027-01-01-review-143-remove-center-tests.log)).
  After this the `review/1.4.3` branch was merged into `main` and pushed.
- **1.4.6 review candidate (2027-01-01):** `JiuXiao_OS_1.4.6.zip` is an overlay
  of 6 compositor source files applied on `main` at `60c8476`; it is not based
  on the 1.4.4 review branch. It replaces the 1.4.4 splash/cascade/outline/
  single-window direction with skeleton launch placeholders (`launch.rs`): a
  rounded loading frame is drawn for `launch_app` launches, the new toplevel
  adopts the frame's size on its first commit and lands there on its first
  buffer, and placeholders expire after 10 s or when a crashed child is reaped.
  The `60c8476` File Manager launch warning is preserved. GitHub Actions
  `linux-build` run 53155639019 passed the workspace build and tests: **205
  passed, 0 failed**, 1 ignored, 26 result lines
  ([test log](test-reports/2027-01-01-review-146-ci-tests.log),
  [build log](test-reports/2027-01-01-review-146-ci-build.log)). No VM runtime
  smoke check was run for this candidate. Merged into `main` at `7dcbe8d`.
- **1.4.6 fix overlay (2027-01-01):** `JiuXiao_OS_1_4_6_fix.zip` refines the
  launch placeholders: caches each app's outer window size across sessions
  (`$XDG_CACHE_HOME/jiuxiao/window-sizes`), clamps the placeholder to the
  client's min/max size, retargets the frame for maximized/fullscreen states,
  draws fullscreen placeholders above the taskbar, and only shows a placeholder
  for `launch_with_args` when no window exists yet. Code commit `ee23152` passed
  CI run 53157422583 (build + workspace tests); merged into `main` at
  `5cde6e6`. A VM runtime check followed after the merge (see next bullet).
- **1.4.7 update (2027-01-01):** `JiuXiao_OS_1.4.7.zip` replaces the launch
  placeholder's skeleton bars with the app icon centred in the frame (shrunk
  for small frames) and adds `ShellUi::app_icon` for shared icon lookup with
  the monogram fallback. Code commit `fee1a7f` passed CI run 53160894502;
  merged into `main` at `bdae5f3`. VM session 177 ran a compositor-only build
  from `main` 1.4.6 + the fix overlay (before 1.4.7): a delayed Settings
  launch showed the skeleton placeholder
  ([screenshot](test-reports/2027-01-01-review-146-fix-placeholder.png)); the
  real Settings window had not mapped when the 10 s placeholder expired, so
  handoff and the 1.4.7 icon placeholder were not verified in the VM.
- **1.4.8 update (2027-01-01):** `JiuXiao_OS_1.4.8.zip` removes the launch
  placeholder completely (deletes `launch.rs`, drops the placeholder hooks from
  the compositor state/render/backend) and adds cascade placement for new
  top-level windows: dialogs stay centred while ordinary windows take the first
  free slot stepping down/right from the work area, wrapping on each axis and
  reusing freed slots. Maximized/fullscreen initial placement stays in
  `state.rs` (`place_stateful_window`, `initial_window_frame`). Code commit
  `e6206ac` passed CI run 53164629974: **208 passed, 0 failed**, 1 ignored,
  26 result lines
  ([test log](test-reports/2027-01-01-review-148-ci-tests.log),
  [build log](test-reports/2027-01-01-review-148-ci-build.log)); merged into
  `main` at `b3ec286`. VM session `jiuxiao-drm-178` ran the compositor built on
  the VM from that tree: Settings alone opened as a real window at the
  top-left `(0,0)` with no launch placeholder
  ([screenshot](test-reports/2027-01-01-review-148-vm-settings-top-left.png));
  launching Terminal afterwards produced the cascade — Terminal at `(0,0)`,
  Settings at `(40,40)`
  ([screenshot](test-reports/2027-01-01-review-148-vm-cascade.png)).
- **1.4.9 update (2027-01-02):** `JiuXiao_OS_1.4.9.zip` is a 24-file overlay
  (19 modified, 5 new) applied directly on `main` and pushed as `7c877d5`.
  It adds the private `jiuxiao_placement_v1` Wayland protocol and the
  `jiuxiao-protocols` crate, and an opt-in `WindowMemory` in `jiuxiao-core`
  that stores each app's unmaximized size, maximized state and position in
  `$XDG_STATE_HOME/jiuxiao-os/windows/<app-id>.toml`. Settings, Terminal,
  File Manager and Viewer use it; dialogs are not remembered. The compositor
  restores saved positions but keeps a 120×40 titlebar grip reachable, centres
  the first system window and dialogs, and cascades the remaining windows.
  Code CI run `53228643770` succeeded: **215 passed, 0 failed**, 1 ignored,
  28 result lines, build 28.20s
  ([test log](test-reports/2027-01-02-review-149-ci-tests.log),
  [build log](test-reports/2027-01-02-review-149-ci-build.log)).
  The VM check used the CI artifact `jiuxiao-linux-x86_64-skia-gpu` (9
  binaries, no missing libraries in `ldd`) instead of a local VM build; the
  compositor ran `--backend drm` on 1280×800 SVGA3D with socket `wayland-1`
  and exposed `jiuxiao_placement_manager_v1` v1; state was isolated under
  `/home/arch/review149-state`. Results:
  - clean state: the first Settings window opened at `(150,28)` and wrote
    `width=980, height=680, maximized=false, x=150, y=28`
    ([screenshot](test-reports/2027-01-02-review-149-vm-settings-centered.png));
  - with the file set to `x=230, y=100`, Settings reopened at `(230,100)`
    instead of being centred
    ([screenshot](test-reports/2027-01-02-review-149-vm-restored.png));
  - Maximize wrote `maximized=true` while keeping the floating
    `980×680` size and `x=230, y=100`
    ([screenshot](test-reports/2027-01-02-review-149-vm-maximized.png));
  - closing and reopening restored the maximized state with the same floating
    size ([screenshot](test-reports/2027-01-02-review-149-vm-maximized-reopen.png));
  - Restore wrote `maximized=false` and put the window back at `(230,100)`
    ([screenshot](test-reports/2027-01-02-review-149-vm-unmaximized.png));
  - dragging the titlebar updated the saved position to `x=313, y=183`
    ([screenshot](test-reports/2027-01-02-review-149-vm-dragged.png)).
  Not checked on the VM for 1.4.9: multi-window cascade, dialog centring, and
  per-app persistence for Terminal/File Manager/Viewer. The VM was left
  running after this check.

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
- Automated coverage for the built-in lock screen and local account page. The
  1.1.2 archive added no dedicated unit tests for `lock.rs` or `account.rs`;
  PAM acceptance/rejection, display-name persistence, avatar editing and
  password change remain manual or untested as described above.
- End-to-end coverage for the 1.1.5 Settings content components (Apps,
  Storage, volume slider, display preview, Wi-Fi/Bluetooth device rows) and
  the host tools behind them (`pacman -Qo`, `gio launch`, `wpctl`, `nmcli`,
  `bluetoothctl`). The `AppItem`, storage-scan and hit-region code has only
  compile-time and existing UI-test coverage.
- End-to-end coverage for the 1.1.6 taskbar network indicator, the 1.1.7
  Control Center actions (`wpctl`, `nmcli`, `rfkill`, `brightnessctl`) and
  the 1.1.9/1.2.0 File Manager pin menus, cross-window drag ghost and
  right-click menu rules. The status mapping, control state reduction, pin
  persistence, drop rules and blank-chrome menu behavior are unit-tested; the
  visible VM exercised only its wired `eth0` link.
- End-to-end coverage for the 1.2.1-1.2.2 desktop layer and its File Manager
  integration: inline rename, Cut/Copy/Paste, multi-icon reposition
  persistence, Enter/F5/Ctrl+A shortcuts, image thumbnails and cross-window
  drag-and-drop. The pure file, URI and position helpers are unit-tested; the
  UI interactions are only partly exercised with synthetic input.
- A PAM stack installed as `/etc/pam.d/jiuxiao-lock` with multi-factor or other
  custom conversation items, logind lock signals and automatic idle locking.
- Sound volume/mute was implemented through `wpctl`; the PulseAudio fallback
  and a machine with no audio server remain untested.
- Background-application detection in the tray chevron reads `/proc` and
  matches program names; false positives/negatives are not yet tested broadly.
