# Input methods

JiuXiao OS 1.1.0 adds the Wayland text-input, input-method and virtual-keyboard
globals plus a taskbar control for English and Vietnamese input. The compositor
prefers **fcitx5** with the Unikey engine and also detects **IBus**.

## Requirements

The repository does not bundle or install an input-method daemon. On Arch Linux
install one of:

```sh
# Recommended: verified in the VM
sudo pacman -S fcitx5 fcitx5-unikey fcitx5-configtool fcitx5-gtk

# Alternative: detected by the compositor, not exercised live yet
sudo pacman -S ibus ibus-unikey
```

`fcitx5-configtool` is only needed for the **Input method settings** menu entry.
The compositor looks for `fcitx5`, `fcitx5-remote`, `ibus-daemon` and `ibus`
on `PATH` when it starts. Install the packages before starting the compositor.

## Startup

Before clients are launched, the compositor sets `GTK_IM_MODULE`,
`QT_IM_MODULE` and `XMODIFIERS` for the framework it found. After the nested
window is initialized it starts `fcitx5 -d` (or `ibus-daemon -dx`) with
`WAYLAND_DISPLAY` pointing at its own socket. If neither daemon is installed it
logs a warning and tray switching falls back to the XKB `us`/`vn` layouts.

For fcitx5 the compositor prepares two files:

- `~/.config/fcitx5/profile` is created only when missing. It contains the
  `keyboard-us` and `unikey` engines.
- `~/.config/fcitx5/config` gets `ShareInputState=All` under `[Behavior]` so
  the taskbar switch applies to every window. Other options are preserved.

## Switching

The tray flyout lists **English (US)**, **Tiếng Việt - Telex** and
**Tiếng Việt - VNI**, followed by **Input method settings** (`fcitx5-configtool`).

- Left-click the taskbar `EN`/`VI` badge toggles English and the last
  Vietnamese method used.
- `Super+Space` and `Ctrl+Space` perform the same global toggle.
- Right-click the badge opens the flyout; selecting a language switches the
  engine immediately.

With fcitx5, selecting Telex or VNI writes `InputMethod=` in
`~/.config/fcitx5/conf/unikey.conf`, keeping the other Unikey options, reloads
the engine and selects `unikey`; English selects `keyboard-us`. These daemon
commands run on a short-lived thread so a busy input method cannot block the
compositor. With IBus the commands are `ibus engine Unikey` and
`ibus engine xkb:us::eng`. Without a daemon, the old XKB layout fallback is
used.

## Candidate popup

The compositor registers text-input and input-method support, tracks the
candidate popup in its popup manager, and places it below the client's text
cursor. The popup is clamped to the output edges and flips above the caret when
there is no room below. Candidate surfaces are rendered and routed like other
Wayland popups.

## Scope and limitations

- The taskbar switch is global; there is no per-window input state.
- Applications must connect to the JiuXiao compositor and support Wayland
  text-input. Toolkit behaviour outside the tested client is not covered.
- The compositor starts the daemon once. It does not use systemd user
  activation, and restarting a crashed daemon requires restarting the
  compositor or starting the daemon manually.
- The IBus path compiles but has not been verified live. Only the fcitx5 path is
  exercised in the development VM; see [Testing](TESTING.md) for the recorded
  run. The live check confirmed Vietnamese Telex typing in fcitx5 and the
  taskbar `EN`/`VI` switch; a candidate-list popup with multiple suggestions was
  not separately captured.
