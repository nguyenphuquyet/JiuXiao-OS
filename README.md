# JiuXiao OS

JiuXiao OS is an independent, open-source desktop environment for Arch
Linux. It is built from scratch on Wayland with [Smithay](https://github.com/Smithay/smithay)
and takes visual direction from the design references in
[`docs/references/`](docs/references/). It is **not** affiliated with, sponsored
by, or endorsed by Huawei. The repository contains no Huawei proprietary source
code. It embeds the unmodified official **HarmonyOS Symbol** variable font
under the HarmonyOS Sans Fonts License Agreement for its system iconography;
see [`THIRD_PARTY.md`](THIRD_PARTY.md) and
[`assets/fonts/LICENSE_HMSymbol.txt`](assets/fonts/LICENSE_HMSymbol.txt).

The project is an early prototype, not a finished desktop environment. It has
native Rust/Wayland File Manager and Settings clients, a software-rendered
shell (taskbar with auto-hide, pinning, drag-to-reorder, context menus and tray
flyouts including a background-app list and input-method menu;
launcher with backdrop blur; Task View; window previews; power menu; Control
Center; calendar; on-screen keyboard and window chrome) and a Smithay
compositor with nested (`winit`) and native DRM/KMS backends. The interface is
available in Vietnamese, English and Chinese, and
Settings and File Manager follow the chosen language (see
[Interface languages](docs/I18N.md)). Settings adds nested pages for appearance,
text size, wallpaper, taskbar, app grid, network details, volume/mute,
accessibility and restoring defaults. **Cài đặt chung > Bàn phím** manages the
shared input-method configuration (typing method, tone style, English
auto-restore, shortcut and the macro table); input-method support targets
fcitx5 and IBus, with Telex/VNI switching from the taskbar and candidate
popups (see [Input methods](docs/IME.md)). JiuXiao OS 1.1.2 adds a built-in
PAM lock screen (`Super+L` or the power menu) and a **Tài khoản cục bộ**
(local account) page in Settings for the display name, avatar and password
(see [Lock screen and account](docs/LOCK_SCREEN.md)). JiuXiao OS 1.1.5 adds a
**Quản lý ứng dụng** (Apps) page listing installed applications with icons,
package versions and a detail page per application, a **Lưu trữ** (Storage)
page whose segmented bar splits disk usage into applications, documents,
pictures, music and video, and other files (counted in the background), a
volume slider, a display preview and Wi-Fi/Bluetooth device rows with icons and
signal bars (see [Settings content components](docs/design/COMPONENTS.md)).
JiuXiao OS 1.1.6 makes the taskbar's network icon follow the live link: Wi-Fi
signal strength in three arc levels, a custom wired-Ethernet glyph, or
`wifi_slash` when offline, refreshed from `/sys/class/net`, `/proc/net/route`
and `/proc/net/wireless` every two seconds. The taskbar context menu now opens
only on blank parts of the bar, and the launcher no longer paints its ring
highlight while open. JiuXiao OS 1.1.7 makes the Control Center live: WLAN,
Bluetooth and airplane-mode tiles, brightness and volume sliders, Sound and
WLAN subpages and lock-screen/settings shortcuts, driven by `nmcli`, `rfkill`,
`brightnessctl` and `wpctl` and polled off the compositor thread once per
second; the taskbar speaker icon follows volume and mute. JiuXiao OS 1.1.9
expands the File Manager: folders can be pinned or unpinned from Quick access
(persisted in `~/.config/jiuxiao/file-manager-pins`), sidebar folders get their
own context menu with **Mở trong thẻ mới**, menus carry icons, and right-click
on the file area opens the background menu. Dragging files shows a 72x72 ghost
icon with a plus or cross badge, the compositor draws client drag icons above
the whole scene, and a folder cannot be dropped into itself or its parent.
JiuXiao OS 1.2.0 refines those right-click menus: Quick access tiles now open
the same pin/open/unpin menu as sidebar folders, while toolbars, section
headings and blank window chrome no longer open the background menu; it stays
on the file area. JiuXiao OS 1.2.1 draws a Windows-like desktop layer over the
wallpaper: icons for the user's Desktop folder (folders, file types and
`.desktop` launcher icons, PNG/JPEG thumbnails and a symlink badge),
single-click and Ctrl multi-select, rubber-band selection, double-click to open
with `xdg-open` or `gio launch`, inline rename (F2 or the context menu),
Cut/Copy/Paste, and icon dragging whose saved positions live in
`~/.config/jiuxiao/desktop-positions`. Its context menu follows the interface
language and offers Open, Create shortcut, Cut, Copy, Rename, Move to Trash,
New folder, New text file and Refresh. Files can be dragged between the desktop
and the File Manager: a desktop drop into a File Manager window is copied, and
a File Manager drag onto the desktop is moved (hold Ctrl to copy). The File
Manager gains rubber-band selection in its file area too, and Control Center
tiles and rows highlight under the pointer. The compositor, File Manager and
Settings have been built and exercised in an Arch Linux guest VM (VMware
Workstation) at 1280x800. JiuXiao OS 1.2.2 finishes the desktop and menu
layer: the desktop and File Manager share the new `controls::menu` component,
desktop menus follow dark mode and repaint at most once per frame, dragging
moves every selected icon, Enter opens the selection, F5 refreshes and Ctrl+A
selects all; the background menu adds Paste alongside New folder, New text
file and Refresh. The File Manager uses the compact list/menu layout from
`view.rs`. JiuXiao OS 1.2.3 unifies context menus behind the reusable
`ContextMenu<A>` component in `controls/menu.rs`: auto-fitted panel width,
arrow-key navigation with Enter, and the same menu rendering for the desktop,
File Manager and shell taskbar right-click menus. JiuXiao OS 1.2.5 makes drag
and drop report what will really happen: the label and pointer shape follow
whether the app under the pointer accepts the drop; files can be dropped on a
Trash zone that appears during a drag or on a taskbar button to open them with
that app, and other apps' file drags get the same drag tile. It also fixes a
compositor freeze when an app's drag was released on the desktop; drags that
stay inside one app are still drawn by that app. The release adds
`jiuxiao-viewer`, a native image viewer and audio player with an **Mở bằng…**
(Open with) chooser. The File Manager gains Open with, compositor-drawn remote
menus and `file://` / `jiuxiao-files://` deep links; Settings accepts
`jiuxiao-settings://<page>` links, and the app catalogue/runtime expand
`%f/%F/%u/%U` file field codes. JiuXiao OS 1.2.6 adds a 6px gap between the
File Manager list header divider and the first row and includes it in scroll
metrics. JiuXiao OS 1.2.7 gives the File Manager's address and search fields
real text editing: clickable caret placement, character/word navigation with
Shift selection, Home/End, Backspace/Delete, Ctrl+A/C/X/V with text published
to the system clipboard, a clear-search button and clickable address
breadcrumbs. The sidebar gallery entry only appears when a gallery application
is installed. JiuXiao OS 1.2.8 adds a **Từ ứng dụng khác** (From other apps)
section to the File Manager sidebar: applications opt in with
`X-JiuXiao-Sidebar=true` and `X-JiuXiao-SidebarPath=~/...` in their desktop
entry, their folders appear in the sidebar, and the sidebar scrolls
independently of the file list. JiuXiao OS 1.3.0 adds a native file-dialog
path: the File Manager can run as a picker
(`jiuxiao-file-manager --pick open|save [--directory|--multiple|--name|--filter ...]`),
printing NUL-terminated chosen paths and exiting 1 when cancelled, and the new
`jiuxiao-file-portal` crate implements
`org.freedesktop.impl.portal.FileChooser` for xdg-desktop-portal; registration
files live in `packaging/portal/` and a Qt test client in
`applications/portal-test/`. This tree also fixes the File Manager/Settings
crash when a Wayland `flush()` transiently returns `WouldBlock`: both apps now
retry on the next loop instead of exiting. JiuXiao OS 1.3.2 splits the native
viewer into three launcher entries from one crate: **Thư viện**
(`jiuxiao-gallery`) browses images and videos under `~/Pictures` and `~/Videos`
in All/Photos/Video tabs using ffmpeg-generated video thumbnails, **Nhạc**
(`jiuxiao-music`) lists audio under `~/Music` with a player bar, and the hidden
`jiuxiao-viewer` remains the **Mở bằng** chooser. The compositor registers all
four first-party apps (File Manager, Settings, Gallery, Music); the 1.3.2
archive also carries the same Wayland flush fix, kept here with the public
`wayland_client::backend::WaylandError` path. JiuXiao OS 1.3.4 routes opening
files through `jiuxiao-viewer --open FILE`: images and videos go to Gallery,
audio to Music, and other files to `gio open` / `xdg-open`, with a notice when
no handler exists; file-kind detection falls back to `gio info`, the Open-with
list filters by MIME, and chooser/notice window sizes adapt. File Manager's
default open uses that dispatcher instead of raw `xdg-open`, and programs
started from the desktop receive the session's `WAYLAND_DISPLAY` and resolve
sibling tools next to the compositor (including directory double-click into
File Manager). The archive also carries the corrected public
`wayland_client::backend::WaylandError` flush handling. JiuXiao OS 1.3.5 adds
the native **Terminal** (`jiuxiao-terminal [-e command ...]`): a PTY-backed
terminal emulator (default shell from `$SHELL`, `TERM=xterm-256color`) with
tabbed window chrome, mouse-drag selection and scrollback, a right-click menu
and Ctrl+Shift+C/V copy/paste, Ctrl+Shift+T/W new/close tab and Ctrl+Tab
switching, IME input through text-input-v3 with preedit, DejaVu Sans
Mono/Noto CJK fonts, and light/dark colors from the JiuXiao setting. The
compositor's launch-terminal tool and the runtime's `Terminal=true` handling
now use `jiuxiao-terminal` instead of discovering foot/alacritty/kitty/xterm/
gnome-terminal or `$TERMINAL`, and the Arch PKGBUILD builds and installs it
with the font dependencies. This tree also applies the same transient-
`WouldBlock` flush retry to the terminal. JiuXiao OS 1.3.6 gives **Thư viện**
and **Nhạc** the compositor's native window chrome: the test build `bl1`
requests server-side decoration through `zxdg_decoration_manager_v1` instead
of drawing its own titlebar, so both apps use the compositor titlebar with
minimize, maximize and close controls, a 560 x 420 minimum size and
dark-aware viewer colors. The Arch PKGBUILD now also builds and installs
`jiuxiao-viewer`, `jiuxiao-gallery` and `jiuxiao-music` with their desktop
entries. Browser, App Store, System Monitor and the remaining first-party
applications do not exist yet.

**Skia GPU migration (2027-01-01).** The UI no longer
rasterizes with tiny-skia: `framework/jiuxiao-gfx` is a Skia drawing surface
(`skia-safe 0.159`, feature `gl`) with a tiny-skia-compatible API, and every
UI/app drawing call goes through it. Settings, File Manager, Viewer/Gallery/
Music and Terminal create a Wayland-EGL window, install a Skia Ganesh GLES
context and present frames with a GPU blit; the compositor advertises
`zwp_linux_dmabuf_v1`. All compositor shell surfaces — wallpaper, taskbar,
tint, launcher/Control Center overlay, desktop icons and selection, lock
screen, Task View, server-side titlebars, compositor menus, drag feedback and
cursor — are drawn in Skia GPU surfaces and enter the scene as `GlesTexture` /
`TextureRenderElement`, with a `MemoryRenderBuffer` CPU fallback. Clients that
request server-side decorations get the compositor-drawn titlebar; clients
that request client-side decorations keep their own chrome. Per-frame texture
reuse is handled by a shell texture cache keyed on pixmap revision; the
display-list/SDF GPU widget-toolkit redesign is still ahead.
Ubuntu builds run in GitHub Actions (`linux-build`); 192 workspace tests pass
on the Skia CPU path. See
[Skia GPU](docs/SKIA_GPU.md).

**HarmonyOS NEXT-inspired design language (1.4.0 source update).** The 1.4.0
archive adds the design tokens and drawing components under `jiuxiao-ui`:
`tokens::harmony` (brand `#0A59F7`, 20 px cards, capsule controls, 90/60/40 %
text hierarchy), a revised light/dark palette and default accent, nine new
`controls` modules (`harmony`, `layout`, `data`, `overlay`, `extras`, `media`,
`files`, `settings_kit`, `interact`), a QML token export
(`framework/jiuxiao-ui/qml/`), the `dls_showcase` preview example, the
`qml_tokens` integration test, and the `docs/design/DESIGN_LANGUAGE.md` /
`COMPONENT_STATUS.md` status documents. The components are drawing-only; hit
testing and state stay with the caller. See
[Design language](docs/design/DESIGN_LANGUAGE.md).

## Status at a glance

Updated 2027-01-01. "Host tests" means `cargo test` on the Windows development
host described in [`docs/ENVIRONMENT.md`](docs/ENVIRONMENT.md), with the
compositor and File Manager excluded from the default members. The counts in
this table are the last recorded host run (1.1.1); the complete 1.1.2 workspace
was tested in the Arch Linux guest: **162 passed, 0 failed**; the complete
1.1.5 workspace was built and tested there: **164 passed, 0 failed**; and the
1.1.9 workspace: **167 passed, 0 failed**; and the 1.2.0 workspace:
**168 passed, 0 failed**; the 1.2.1 compositor and File Manager suites passed
**32 tests, 0 failed**; the complete 1.2.2 and 1.2.3 workspaces passed
**172 tests, 0 failed** each; the complete 1.2.5 workspace was built in the
guest (9m17s); the complete 1.2.6 workspace passed **179 tests, 0 failed**;
1.2.7 built in 4m59s; the complete 1.2.8 workspace passed **185 tests, 0
failed**; the complete 1.3.0 workspace (with the File Manager/Settings
`WouldBlock` fix) passed **187 tests, 0 failed**; the complete 1.3.4 and 1.3.5
workspaces passed **187 tests, 0 failed** each; and the 1.3.6 test build
`bl1` built in 2m10s and passed **187 tests, 0 failed**; the 1.3.7+1.3.8 tree
with the Skia facade passed **187 tests, 0 failed** on the Skia CPU path and its
VM builds passed; see [Testing](docs/TESTING.md) and
[Skia GPU](docs/SKIA_GPU.md).

| Area | State | Evidence |
|---|---|---|
| `jiuxiao-core` config, `.desktop` discovery (including user `Hidden=true` overrides), launch plans, motion/material tokens, icons, interface translations, shared IME configuration, local account data | Implemented; 1.2.5 adds `MimeType` parsing, `accepts_files` and per-file launch plans for `%f/%F/%u/%U` | 47 tests in the latest guest run; 46 in the 1.1.2 guest workspace run |
| `jiuxiao-ui` software shell scenes, tokens, themes, typography, controls, window chrome, flyouts | Implemented; 1.2.7 adds caret/selection fields, clear-search and breadcrumb rendering in the window header | 79 host tests (1.1.1); 80 `jiuxiao-ui` tests in the latest guest run; taskbar/window-chrome preview examples |
| `jiuxiao-sdk` public contract | Implemented, runtime services not connected | 6 host tests |
| `jiuxiao-runtime` discovery and launch environment | Implemented; 1.2.5 launches applications with file arguments issued by the compositor (taskbar drops); 1.3.5 selects `jiuxiao-terminal` for `Terminal=true` applications | 3 host tests |
| `jiuxiao` CLI and six project templates | Implemented | 5 host tests; generated projects built and ran end to end |
| `jiuxiao-compositor` (winit + DRM/KMS backends) | Runs nested in an existing Wayland/X11 session, or directly on a single Linux DRM/KMS output | Taskbar, launcher blur, Task View, window previews (full surface trees clipped to the window), power menu, context menus, tray flyouts, on-screen keyboard, auto-hide and taskbar drag-to-reorder exercised on the nested backend; input-method switching confirmed with fcitx5/Unikey (candidate-popup support implemented, IBus untested); DRM/KMS verified on the Arch VM with `vmwgfx` on both Mesa `llvmpipe` and VMware SVGA3D hardware GL; the 1.1.2 PAM lock screen (`Super+L` and power menu) was exercised on the DRM backend; 1.1.6 adds the taskbar network indicator (wired, Wi-Fi 1-3 bars, offline) read from sysfs/procfs every 2 s, and 1.2.1 adds the Desktop icon layer (icons, rubber-band selection, context menu); 1.2.2 adds shared dark-aware menus, per-frame desktop repaint and desktop keyboard shortcuts; 1.2.3 unifies menus behind `ContextMenu<A>`; 1.2.5 makes drag-and-drop show the real drop verdict, cursor, Trash zone and taskbar-app targets and fixes a desktop-drop freeze. See [DRM/KMS backend](docs/DRM.md), [Lock screen and account](docs/LOCK_SCREEN.md) and [Performance](docs/PERFORMANCE.md). |
| Shell taskbar, launcher, Control Center and window chrome | Implemented and covered by Skia CPU-path tests; the 1.1.7 Control Center renders live host state; 1.2.3 taskbar right-click menus use the shared `ContextMenu` component; compositor shell surfaces are GPU Skia textures with a CPU fallback; integrated with the nested compositor | 79 host tests (1.1.1) and 81 `jiuxiao-ui` tests in the 1.1.5 guest run; live shell verified in the VM |
| Native File Manager | Implemented and launched on a visible Wayland display | Browsing, search, tabs, lists/grid, rename, copy/cut/paste, drag-and-drop, trash and preview implemented; 1.1.9 adds persisted Quick access pins, a sidebar folder menu, menu icons and a drag ghost with allowed/forbidden badge; 1.2.0 routes Quick access tiles through the same menu and suppresses the background menu on blank chrome and toolbars; 1.2.1 adds rubber-band selection in the file area, accepts file drops from the desktop and publishes outgoing drag paths for desktop drops; 1.2.2 shares the compact menu component and uses the updated `view.rs` list/menu layout; 1.2.3 routes its menus through the shared stateful `ContextMenu<A>` with auto width; 1.2.5 adds **Mở bằng…** (launches `jiuxiao-viewer --open-with`), compositor-drawn remote menus and `file://` / `jiuxiao-files://` deep-link arguments; 1.2.6 adds a 6px gap below the list header; 1.2.7 adds full caret/selection editing in the address and search fields (click/Shift/Ctrl+A/C/X/V, clear button, breadcrumb navigation) and hides the gallery entry unless a gallery app is installed; 1.2.8 adds the opt-in **Từ ứng dụng khác** sidebar providers (`X-JiuXiao-Sidebar*` desktop keys) and independent sidebar scrolling; 1.3.0 adds the `--pick open|save` file-dialog mode with name/type filters, multiple/directory selection and replace confirmation; unit tests cover pins, drop rules, blank-chrome menus, caret/Unicode boundaries, gallery visibility, provider discovery, sidebar scrolling and picker filters, no dedicated end-to-end tests yet |
| Desktop icon layer (`~/Desktop`) | Implemented in the compositor (1.2.1-1.2.6) | Folder, file-type and `.desktop` launcher icons, PNG/JPEG thumbnails, Ctrl multi-select, rubber-band selection, double-click/Enter open, F5 refresh, Ctrl+A select all, inline rename, Cut/Copy/Paste, multi-icon drag repositioning persisted to `~/.config/jiuxiao/desktop-positions`, dark-aware localized shared menu with arrow-key navigation (1.2.3), drag-and-drop with the File Manager, and the 1.2.5 drop verdict/Trash zone/taskbar-app targets; four desktop unit tests plus synthetic-input checks in the Arch VM (1.2.2, 1.2.3 and 1.2.6 guest runs) |
| File dialog portal (`jiuxiao-file-portal`) | Implemented (1.3.0) | `org.freedesktop.impl.portal.FileChooser` DBus backend launches `jiuxiao-file-manager --pick ...` (open/save, folder, multiple, name, glob filters, replace confirmation); registration files live in `packaging/portal/` and a Qt client in `applications/portal-test/`; the portal/DBus integration was not exercised in the guest yet |
| Native Settings app (`jiuxiao-settings`) | Implemented | Launches from the compositor launcher; About, Display (light/dark with a scaled screen preview), Language, **Tài khoản cục bộ** (local account: display name, avatar and password), **Quản lý ứng dụng** (installed apps with icons, package versions and detail pages), **Lưu trữ** (segmented disk-usage bar from a background scan and a manage-storage button), **Cài đặt chung > Bàn phím** (shared IME settings, macros and live fcitx5 test box), a volume slider, Wi-Fi/Bluetooth device rows with badges and nested preference pages; volume/mute uses `wpctl`, application versions come from `pacman -Qo`, and launching uses `gio launch` when available; 1.2.5 also accepts `jiuxiao-settings://<page>` deep links |
| Native media apps (`jiuxiao-gallery`, `jiuxiao-music`, `jiuxiao-viewer`) | Implemented (1.2.5-1.3.6) | **Thư viện** browses images/videos under `~/Pictures` and `~/Videos` (All/Photos/Video tabs, ffmpeg video thumbnails); **Nhạc** lists audio under `~/Music` with a player bar; `jiuxiao-viewer --open FILE` dispatches to Gallery/Music or `gio open`, with a no-handler notice, MIME filters and adaptive window sizes; the hidden `jiuxiao-viewer --open-with` launcher is the **Mở bằng…** dialog grouping installed handlers into default/suggested/other with “Luôn”/“Chỉ một lần” actions (1.3.9 add). The 1.3.6 test build `bl1` requests compositor server-side decoration, giving Thư viện and Nhạc the shared titlebar with minimize/maximize/close, a 560 x 420 minimum size and dark-aware colors; the PKGBUILD packages all three viewer binaries. All three binaries come from the `applications/viewer` crate; no dedicated tests yet |
| Native terminal (`jiuxiao-terminal`) | Implemented (1.3.5) | PTY-backed shell with multiple tabs, mouse selection and scrollback, Ctrl+Shift+C/V copy/paste, Ctrl+Shift+T/W and Ctrl+Tab tab shortcuts, a right-click menu, text-input-v3 IME preedit/commit and dark mode; the runtime/compositor launch it for terminal applications and the Arch PKGBUILD installs it with the font dependencies; no dedicated tests yet |
| Browser, App Store, System Monitor and other first-party apps | Not implemented | Scope notes only in [`applications/`](applications/) |
| XWayland, window shadows, window animations, multi-output, StatusNotifier tray services | Not implemented | Blur is limited to the launcher and window previews; the tray chevron lists background applications found in `/proc`, not a real tray protocol; see [`docs/ROADMAP.md`](docs/ROADMAP.md) |

What has **not** been verified:

- The compositor's wallpaper, taskbar, taskbar tint and launcher/Control
  Center overlay run through Skia GPU and `TextureRenderElement`. Desktop,
  lock screen, task view, server-side titlebar, compositor menus, drag ghosts
  and cursor are still rasterized by Skia on the CPU before GLES composition.
  The CI-built artifacts were not downloaded and run in the VM (runtime checks
  used the VM build).
- The DRM/KMS path was exercised only on a virtual display (`vmwgfx` /
  `Virtual-1`, 1280 x 800) with Mesa `llvmpipe` and with VMware SVGA3D hardware
  GL; bare-metal PCI GPUs, GPU passthrough, multi-output and hotplug are not
  verified. It is not yet packaged as a display-manager login session, and
  most shell surfaces are still rasterized on the CPU before GLES composition
  (the display-list / SDF / Dual Kawase GPU UI redesign is not implemented).
- The 1.1.2 lock screen was verified for PAM password unlock, wrong-password
  handling, client hiding and idle rendering. Avatar editing and password
  change were not exercised end to end. The display name is stored in
  `~/.config/jiuxiao-os/display-name` and was checked both through **Lưu** in
  Settings and by the name shown on the lock screen.
- The 1.1.5 Apps, Storage, volume-slider, display-preview and device-row views
  were compiled and covered by the existing UI test suite, but were not
  exercised end to end in the visible VM. In particular the `pacman -Qo`
  version lookup, the background disk scan on a populated tree and the
  `gio launch` / manage-storage actions were not separately recorded.
- The 1.1.6 taskbar network indicator was exercised on the VM's wired `eth0`
  link; the Wi-Fi signal-bar levels and the offline glyph are covered by unit
  tests only, not by live wireless hardware. The blank-area taskbar menu and
  the launcher ring change were not driven through the visible VM UI.
- The 1.1.7 Control Center was compiled and covered by the existing UI test
  suite, but its live WLAN/Bluetooth/airplane toggles, brightness and volume
  sliders, Sound/WLAN subpages and shortcut rows were not driven end to end in
  the visible VM in this run.
- The 1.1.9 File Manager pin menus and drag-and-drop ghost were built and
  covered by unit tests (pin persistence and the folder drop rules), but the
  cross-window drag interaction was not driven end to end in the visible VM.
- The 1.2.0 File Manager menu refinements (the Quick access tile menu and the
  absence of a background menu on toolbars, headings and blank chrome) are
  covered by the `right_click_on_blank_chrome_opens_nothing` test and the pin
  tests, but were not driven through the visible VM UI.
- The 1.2.3 menu refactor (`ContextMenu<A>`) was built and covered by the
  172-test guest run; its new Up/Down/Enter menu navigation, auto-width
  placement and shared shell right-click menus were not separately driven in
  the visible VM.
- The 1.2.5 drag verdict (label and cursor), Trash drop zone, dropping files
  on taskbar app buttons and the desktop-drop freeze fix were built and
  covered by the 179-test workspace run (compositor tests 23), and the viewer
  opened a sample PNG in the guest. The drag flows and the viewer's
  **Mở bằng…** chooser, audio playback and keyboard shortcuts (arrows,
  plus/minus, Space) were not separately driven end to end.
- The 1.2.7 address/search text editing and 1.2.8 **Từ ứng dụng khác** sidebar
  providers are covered by File Manager unit tests (21 in the 1.2.8 guest run)
  and the visible session, but the editing keys, breadcrumb clicks and the
  provider rows (no opt-in app is installed in the shared VM) were not driven
  separately end to end.
- The 1.3.0 picker can be launched directly and is covered by unit tests, but
  the full xdg-desktop-portal/DBus flow (installing `packaging/portal/`,
  `xdg-desktop-portal` choosing the JiuXiao backend, and a client asking for a
  file through `org.freedesktop.impl.portal.FileChooser`) was not exercised in
  the guest; the included `applications/portal-test/` client was not built or
  run.
- The 1.3.2-1.3.4 Gallery and Music views are compiled and registered by the
  compositor (desktop entries and icons bundled), but their browsing, ffmpeg
  video-thumbnail rendering and audio/video playback were not driven end to
  end in the visible VM. The 1.3.4 `--open` dispatcher and desktop-launched
  `WAYLAND_DISPLAY` path were built and covered by the existing tests only.
- The 1.3.5 native Terminal reached a live shell when launched from the
  compositor and its PTY test ran `sh -c` with `TERM=xterm-256color` in the
  child. Interactive typing, new/closed/switched tabs, selection, scrollback,
  clipboard shortcuts and context menu, IME composition and resize were not
  exercised. The guest's three Foot desktop entries and package were removed
  and the compositor restarted; the refreshed launcher grid was not separately
  captured after that restart.
- The 1.3.6 `bl1` build was verified in the guest and the project owner
  confirmed it runs well; Gallery showed a single compositor-drawn titlebar.
  Automated minimize/maximize/drag/close interactions, light/dark switching
  and media playback were not separately recorded.
- The 1.2.1-1.2.2 desktop layer has four compositor unit tests (URI lists,
  unique names, copy/move and position collisions) and synthetic-input checks
  in the Arch VM for the localized New folder menu action, icon repositioning
  and inline rename. Cross-window drag-and-drop, visual image thumbnails,
  desktop Cut/Copy/Paste and the Enter/F5/Ctrl+A shortcuts were compiled and
  unit-tested but not all driven end to end in the visible VM.
- No real GTK/Qt/Electron/XWayland compatibility matrix has been run.
- No visual-fidelity percentage is claimed. Pixel measurements inform layout;
  no automated pixel-similarity gate exists.
- Interaction coverage is manual: window drag/resize, drag-and-drop with
  external clients, keyboard shortcuts and multi-window flows do not yet have
  automated end-to-end tests.
- Background-application detection in the tray chevron matches process names
  from `/proc`; it does not provide per-application tray icons or menus.
- Input methods were verified with fcitx5 + Unikey in the VM. IBus, other
  engines, and text-input compatibility outside the tested terminal are not
  verified. IBus receives only engine switching; tone style, auto-restore,
  macros and the shortcut are synchronised to fcitx5 only. The Settings toggle
  changed the shared file, taskbar badge and fcitx5 engine live; typing in the
  Settings test box and each configured shortcut were not separately recorded.

## Quick start

```sh
# Test the default host crates (compositor and File Manager are not default members)
cargo test

# Run the SDK example (standalone workspace)
cargo run --manifest-path examples/hello-sdk/Cargo.toml

# Regenerate the software shell previews
cargo run -p jiuxiao-ui --example render_preview -- docs/screenshots
cargo run -p jiuxiao-ui --example taskbar_preview -- taskbar-preview.png
cargo run -p jiuxiao-ui --example window_chrome_preview -- window-chrome.png

# Developer CLI (build first)
cargo build -p jiuxiao-cli
cargo run -p jiuxiao-cli -- templates
cargo run -p jiuxiao-cli -- create "My App" --template rust-sdk
```

On Arch Linux, after installing the dependencies listed in
[`docs/BUILDING.md`](docs/BUILDING.md):

```sh
cargo build --release -p jiuxiao-compositor -p jiuxiao-file-manager -p jiuxiao-settings -p jiuxiao-cli
jiuxiao-compositor --backend winit # nested inside an existing Wayland or X11 session
jiuxiao-compositor --backend drm   # from a logged-in TTY/seat session (see docs/DRM.md)
jiuxiao-compositor                 # auto: winit if WAYLAND_DISPLAY or DISPLAY is set
jiuxiao-file-manager               # native File Manager, e.g. on a Wayland display
jiuxiao-settings                   # native Settings client, e.g. on a Wayland display
```

Vietnamese input through fcitx5 (recommended) or IBus needs the corresponding
daemon and Unikey engine installed on the host; the repository does not bundle
them. See [Input methods](docs/IME.md) for the supported shortcuts, the files
the compositor writes, and what has and has not been verified.

The compositor can take over one DRM/KMS output from an active TTY/seat
session through `libseat`; in the VM it was started on `tty2` as a transient
logind session. It is not installed as a display-manager session yet and has
no XWayland. See [DRM/KMS backend](docs/DRM.md) for the presentation pipeline,
software-GL fallback and current limits. A running session can be locked with
`Super+L` or the **Khóa màn hình** power-menu action; unlocking uses PAM and
the local account password. See [Lock screen and account](docs/LOCK_SCREEN.md)
for the PAM service search order, account files and known limits.

### VM testing display policy

VM tests must use a visible VM display (for example QEMU `-display gtk` or a
VMware Workstation window), not `-display none`/`-nographic`, so the desktop
and its clients can be watched while a run is in progress. See
[`docs/ENVIRONMENT.md`](docs/ENVIRONMENT.md) for the launch and guest display
setup. Using a visible display is intentional: a successful headless run is not
enough evidence that the UI is visible or correctly laid out.

## Repository layout

| Path | Contents |
|---|---|
| [`crates/jiuxiao-core/`](crates/jiuxiao-core/) | Config schema/migration/atomic save, `.desktop` parsing and discovery, token and icon helpers |
| [`framework/jiuxiao-ui/`](framework/jiuxiao-ui/) | Software-rasterized UI primitives, window chrome, taskbar/shell rendering and the central symbol catalog |
| [`sdk/jiuxiao-sdk/`](sdk/jiuxiao-sdk/) | Versioned public contract for applications |
| [`runtime/jiuxiao-runtime/`](runtime/jiuxiao-runtime/) | Application discovery and launch environment |
| [`compositor/jiuxiao-compositor/`](compositor/jiuxiao-compositor/) | Smithay Wayland compositor (winit + DRM/KMS backends) |
| [`applications/file-manager/`](applications/file-manager/) | Native Rust/Smithay/Wayland File Manager |
| [`applications/settings/`](applications/settings/) | Native Rust/Smithay/Wayland Settings app |
| [`tools/jiuxiao-cli/`](tools/jiuxiao-cli/) | `jiuxiao` project/build/run/package/diagnose tool |
| [`templates/`](templates/) | Six project templates |
| [`examples/hello-sdk/`](examples/hello-sdk/) | Buildable SDK sample |
| [`assets/`](assets/) | Bundled fonts, font licenses and first-party application artwork |
| [`packaging/arch/`](packaging/arch/) | Untested scaffold for packaging JiuXiao OS itself |
| [`docs/`](docs/) | Environment, architecture, developer, design, and roadmap documents |

## Documentation

- Project: [Environment](docs/ENVIRONMENT.md) - [Building](docs/BUILDING.md) -
  [Testing](docs/TESTING.md) - [Performance](docs/PERFORMANCE.md) -
  [Architecture](docs/ARCHITECTURE.md) - [Roadmap](docs/ROADMAP.md) -
  [DRM/KMS backend](docs/DRM.md) - [Lock screen and account](docs/LOCK_SCREEN.md) -
  [Interface languages](docs/I18N.md)
- Architecture: [Shell integration](docs/architecture/SHELL_INTEGRATION.md) -
  [Rendering](docs/architecture/RENDERING.md) -
  [Window management](docs/architecture/WINDOW_MANAGEMENT.md)
- Developer platform: [Developer docs](docs/developer/README.md) -
  [SDK](docs/developer/SDK.md) - [UI framework](docs/developer/UI_FRAMEWORK.md) -
  [App runtime](docs/developer/APP_RUNTIME.md) -
  [Packaging](docs/developer/PACKAGING.md) -
  [API compatibility](docs/developer/API_COMPATIBILITY.md)
- Design: [Reference inventory](docs/design/REFERENCE_INVENTORY.md) -
  [Content components](docs/design/COMPONENTS.md) -
  [Comparison reports](docs/design/COMPARISON_REPORTS/README.md)

## Visual references and artwork

The supplied references are design inspiration only and are inventoried with
dimensions and observed component geometry in
[`docs/design/REFERENCE_INVENTORY.md`](docs/design/REFERENCE_INVENTORY.md).
The File Manager and shell use these design details:

- 1200 x 804 window geometry, rounded window chrome and a compact left sidebar
  with 54 px primary row rhythm and 50 px quick-access rhythm.
- Colored, official HMSymbol category glyphs: filled symbols for the sidebar
  and outline symbols as amber emblems on yellow quick-access folder tiles.
- A hand-drawn hollow teal taskbar ring, followed by search. The centered group
  starts with the supplied Launchpad and Task View artwork, then applications;
  the tray clusters speaker/WLAN/battery between faint separators.

CJK UI text uses a Noto Sans SC subset (SIL Open Font License). Latin text uses
Inter (SIL Open Font License); see
[`assets/fonts/LICENSE-Inter.txt`](assets/fonts/LICENSE-Inter.txt). System,
navigation, toolbar, taskbar and shell icons use the unmodified official
`HMSymbolVF.ttf` font. Application buttons additionally use first-party PNG
artwork in [`assets/icons/apps/`](assets/icons/apps/); see
[`assets/icons/README.md`](assets/icons/README.md) and
[`THIRD_PARTY.md`](THIRD_PARTY.md).

## License

Project code is MIT licensed; see [`LICENSE`](LICENSE) and
[`THIRD_PARTY.md`](THIRD_PARTY.md) for dependency, font and artwork notices.
