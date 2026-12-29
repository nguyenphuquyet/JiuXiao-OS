# Settings

Planned for roadmap phase 5. Edits real JiuXiao OS and system
configuration with validation, schema migrations, and safe persistence.

Scope: Appearance, Wallpaper, Taskbar, Desktop, Display, Sound, Network,
Bluetooth, Power, Notifications, Widgets, Keyboard Shortcuts, Accessibility,
and About. System controls must use real D-Bus/system services and show
accurate unavailable states.

Status: first version (`jiuxiao-settings`): About, WLAN, Network, Display, Sound,
Notifications, Desktop and taskbar, Storage, Power, Language and General >
Keyboard (shared IME configuration, macro editor and live fcitx5 test box).
`jiuxiao-settings --page keyboard` opens the keyboard page directly. Run
`cargo build -p jiuxiao-settings`.
