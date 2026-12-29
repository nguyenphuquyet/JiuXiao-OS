# Input methods

JiuXiao OS 1.1.0 added the Wayland text-input, input-method and
virtual-keyboard globals plus a taskbar control for English and Vietnamese
input. The compositor prefers **fcitx5** with the Unikey engine and also detects
**IBus**. JiuXiao OS 1.1.1 adds a shared configuration file and a **Settings >
Cài đặt chung > Bàn phím** page for typing method, tone style, English
auto-restore, the switching shortcut and text macros.

## Requirements

The repository does not bundle or install an input-method daemon. On Arch Linux
install one of:

```sh
# Recommended: verified in the VM
sudo pacman -S fcitx5 fcitx5-unikey fcitx5-gtk

# Alternative: detected by the compositor, only basic engine switching exists
sudo pacman -S ibus ibus-unikey
```

`fcitx5-configtool` is optional. The compositor opens the built-in Settings
page by default; `fcitx5-configtool` is only a fallback when Settings cannot
be launched. The compositor looks for `fcitx5`, `fcitx5-remote`, `ibus-daemon`
and `ibus` on `PATH` when it starts. Install the packages before starting the
compositor.

## Shared configuration

Both the compositor and Settings read and write
`~/.config/harmony-desktop/ime.json` (honouring `XDG_CONFIG_HOME`). The file is
created on first start. If it does not exist, values are imported from the old
fcitx5 files (`~/.config/fcitx5/profile`, `conf/unikey.conf` and
`unikey/macro`) before the first save.

```json
{
  "enabled": true,
  "input_method": "Telex",
  "tone_style": "Modern",
  "auto_restore_english": true,
  "shortcut": "Ctrl+Space",
  "shortcuts_enabled": true,
  "macro_table": [{ "from": "vn", "to": "Việt Nam" }]
}
```

- `enabled` — Vietnamese input on/off (the taskbar `VI`/`EN` badge).
- `input_method` — `Telex` or `VNI`.
- `tone_style` — `Modern` or `Traditional`.
- `auto_restore_english` — restore the original English word when it is not
  valid Vietnamese.
- `shortcut` — `Ctrl+Space`, `Super+Space` or `Alt+Z`.
- `shortcuts_enabled` — enable the macro table (gõ tắt).
- `macro_table` — ordered `from`/`to` replacements. Entries must have a
  non-empty `from`, may not contain `:` or newlines in the shortcut fields and
  are limited to 64 and 512 characters; duplicate `from` values are rejected
  case-insensitively.

Saving is atomic. After a successful save, Settings sends a datagram to
`$XDG_RUNTIME_DIR/harmony-desktop-ime.sock`. The compositor listens on that
socket and applies the change immediately; a 100 ms stat check while the event
loop is awake is the fallback when the socket is unavailable.

## Settings page

Open **Settings > Cài đặt chung > Bàn phím**, or choose **Cài đặt bộ gõ...**
from the taskbar input-method flyout. `jiuxiao-settings --page keyboard`
opens the page directly.

The page contains:

- **Bật bộ gõ** and **Kiểu gõ** (Telex/VNI).
- **Kiểu đặt dấu**, **Tự động khôi phục từ tiếng Anh**, the switching
  shortcut and **Bật gõ tắt**.
- **Bảng gõ tắt** with inline Add/Edit/Delete. Enter saves the editor,
  Escape cancels it.
- **Gõ thử**, a live test field. When fcitx5 is running and Vietnamese input
  is enabled, the field receives real fcitx5 commits and preedit through
  `zwp_text_input_v3`; it is not a local Telex reimplementation. With input
  disabled or no text-input manager, keys are inserted directly with xkb.

Settings applies the language switch in its own UI immediately. When an
external program changes the JSON file, Settings picks the new value up the
next time the page performs an action; it does not watch the file by itself.

## fcitx5 synchronisation

The compositor writes the shared values to fcitx5 before switching engines:

- `~/.config/fcitx5/conf/unikey.conf` — `InputMethod` (`Telex`/`VNI`),
  `ModernStyle`, `AutoNonVnRestore` and `Macro`. Other keys are preserved.
- `~/.config/fcitx5/unikey/macro` — the macro table, one `from:to` line per
  entry after the fcitx header line.
- `~/.config/fcitx5/profile` — `DefaultIM` is `unikey` while enabled and
  `keyboard-us` while disabled. The `keyboard-us` and `unikey` engines are
  added on first run.

The engine is selected with `fcitx5-remote -r` and `-s unikey` or
`keyboard-us`. On startup the compositor waits for `fcitx5-remote -n` (up to
20 seconds, off the UI thread) before selecting the engine, so the first
state matches the configuration. While the daemon is not ready the taskbar
still reflects the saved preference.

## Switching

The taskbar `EN`/`VI` badge and the input-method flyout are global:

- Left-click the badge toggles English and the last Vietnamese method used.
- Right-click the badge opens the flyout, which lists **English (US)**,
  **Tiếng Việt - Telex**, **Tiếng Việt - VNI** and **Cài đặt bộ gõ...**.
  Selecting a language switches the engine immediately.
- The keyboard shortcut configured in Settings performs the same global
  toggle. The default is `Ctrl+Space`; `Super+Space` and `Alt+Z` are
  selectable. With `Super+Space`, the launcher opens on Super release only
  when the chord was not used.

With fcitx5, selecting Telex or VNI writes the shared file and the fcitx
configuration, reloads the engine and selects `unikey`; English selects
`keyboard-us`. These daemon commands run on a short-lived thread so a busy
input method cannot block the compositor. With IBus the commands are
`ibus engine Unikey` and `ibus engine xkb:us::eng`. Without a daemon, the old
XKB layout fallback is used.

## Candidate popup

The compositor registers text-input and input-method support, tracks the
candidate popup in its popup manager, and places it below the client's text
cursor. The popup is clamped to the output edges and flips above the caret when
there is no room below. Candidate surfaces are rendered and routed like other
Wayland popups.

## Scope and limitations

- The taskbar switch is global; there is no per-window input state.
- Applications must connect to the JiuXiao compositor and support Wayland
  text-input. Toolkit behaviour outside the tested clients is not covered.
- The compositor starts the daemon once. It does not use systemd user
  activation, and restarting a crashed daemon requires restarting the
  compositor or starting the daemon manually.
- **IBus does not receive the tone style, auto-restore, macro table or
  shortcut settings**; only engine switching is sent to it. The IBus path
  compiles but has not been verified live.
- A virtual-keyboard-only client (one without a real seat keyboard) may not
  receive the switching shortcut through fcitx5.
- The macro editor was verified against fcitx5's Unikey macro file in the VM;
  typing every configured shortcut was not separately captured.
- The candidate-list popup with multiple suggestions was not separately
  captured; the recorded live checks confirmed Vietnamese Telex typing through
  fcitx5 and the taskbar `EN`/`VI` switch. See [Testing](TESTING.md).
