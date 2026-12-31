# File Manager

A native Rust file manager for JiuXiao OS, built on the shared
`jiuxiao-ui` software renderer and the Smithay Wayland client stack. It is an
XDG desktop application (`org.jiuxiao.files.desktop`) with a real filesystem
model; it is not a mockup.

## Implemented behavior

- Home, Smart Folder and freedesktop.org trash locations, plus XDG Desktop,
  Documents, Downloads, Pictures, Music and Videos directories and arbitrary
  absolute/relative addresses.
- Multi-tab browsing, back/forward/up history, list and grid views, name,
  modification-time and size sorting, and hidden-file filtering.
- Bounded breadth-first filename search from Home/Smart views and filtering in
  ordinary directories.
- Selection, create folder/file, rename, copy, cut, paste (with collision
  handling), move to desktop trash, empty trash, and confirmed permanent
  deletion in the trash.
- File preview panel, recent-file list by category, breadcrumb/address editing,
  keyboard shortcuts and context menus.
- Shared window chrome: 1200 x 804 initial geometry, rounded corners, tab strip,
  toolbar, request/menu prompts, and a compact reference-matched sidebar.

The drawing code is in `src/view.rs`; `src/app.rs` holds interaction/state and
`src/fs.rs` contains all filesystem access. The app draws with the same
`jiuxiao-ui` window chrome tokens as the compositor's own shell.

## File Manager visual direction

The 1216 x 820 supplied reference (`docs/references/Gemini_Generated_Image_ce3323b884ed82fd.png`)
places a 1200 x 804 window inside an 8 px margin. The UI follows its measured
structure:

- Sidebar: Home and Smart Folder rows, a dense quick-access list at a 50 px
  rhythm, and Storage at the bottom.
- Colored official HMSymbol glyphs: Home, Desktop, Documents, Downloads,
  Pictures, Music, Videos, Trash and Monitor use filled symbols; Smart Folder
  uses the pink `star_folder` outline.
- Quick Access: six yellow folder tiles with category emblems. The emblems use
  outline glyphs in deeper amber, matching the reference rather than solid
  shapes. Labels sit under the tiles; category chips are 38 px high with 19 px
  radius.
- Window chrome and sidebar use the measured geometry in
  `framework/jiuxiao-ui/src/window/tokens.rs`; no per-application copy of the
  chrome is painted.

The UI uses Chinese labels because the supplied reference is Chinese. The
current capture is a Linux desktop UI; no translation framework exists yet.

## Build and run

On Arch Linux with the dependencies from `docs/BUILDING.md`:

```sh
cargo build --offline -p jiuxiao-file-manager
./target/debug/jiuxiao-file-manager
```

Install for desktop discovery:

```sh
install -Dm755 target/debug/jiuxiao-file-manager ~/.local/bin/jiuxiao-file-manager
install -Dm644 applications/file-manager/org.jiuxiao.files.desktop \
  ~/.local/share/applications/org.jiuxiao.files.desktop
```

Start it from a Wayland session (`WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR` must
point at the running compositor). Under the QEMU development VM the File
Manager is launched on the DRM Weston display, which is visible in the QEMU GTK
window. See `docs/ENVIRONMENT.md`.

## Verification and limitations

- The Linux target check for the app and tests passes:
  `cargo check -p jiuxiao-file-manager --tests --target x86_64-unknown-linux-gnu --offline`.
- It builds and launches on Arch Linux in QEMU under Weston; a visible light-mode
  sidebar and quick-access layout has been inspected there.
- No dedicated automated File Manager tests exist yet. Broad layout/icon
  coverage comes from `jiuxiao-ui`'s 52 host tests.
- Removable-media detection, portal-based permissions, drag and drop, a
  production async I/O layer, and translation are not implemented.
- The app is tested with `jiuxiao-ui` software rendering; large-directory
  performance and IME behavior have not been benchmarked.

## Drag and drop and clipboard

Drag a file or folder onto a folder, quick-access item or drive to move it
(hold Ctrl while dropping to copy), or onto another Wayland application.
Files dropped in from another application are always copied. Copy and cut use
the system clipboard (`x-special/gnome-copied-files` and `text/uri-list`).

None of this has been compiled or run yet.

## "From other apps" sidebar

An application appears here when its desktop entry allows it:

```ini
X-JiuXiao-Sidebar=true
X-JiuXiao-SidebarPath=~/Nextcloud
```

The path is `~/...`, `$HOME/...` or absolute. The row is shown only while the
folder exists, opens it, and accepts dropped files. `Name[vi]` / `Name[zh_CN]`
are used when present. To enable an app that does not ship these keys, copy its
`.desktop` file to `~/.local/share/applications/` and add them. The list is read
when the File Manager starts.
