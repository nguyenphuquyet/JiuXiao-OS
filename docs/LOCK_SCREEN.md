# Lock screen and local account

JiuXiao OS 1.1.2 adds a lock screen built into the compositor and local-account
controls in Settings. The lock screen authenticates with PAM against the Linux
account that owns the session; there is no separate JiuXiao password.

## Locking and unlocking

Lock the running session with **Super+L**, with the power menu's **Khóa màn
hình** (Lock screen) action, or with the power menu's Sleep action, which locks
before calling `systemctl suspend`. The locked state exists only in the
compositor: it is not registered with logind, and the compositor does not lock
automatically after idle time.

While locked:

- Client surfaces are removed from the scene, so only the wallpaper and the
  lock-screen foreground are drawn. The client processes stay alive.
- Pointer and keyboard grabs are dropped and keyboard focus is cleared. Other
  input is swallowed; VT-switch keys remain forwarded so the user can change
  virtual terminals.
- The foreground shows the clock, localized date, display name, the avatar
  from `~/.face` when it is a readable PNG, a status line and the
  battery/Wi-Fi/keyboard symbol cluster.

Click the avatar to reveal the password field and the Unlock button. Typing appends characters,
Backspace deletes, Escape hides the field, and Enter submits a non-empty
password. PAM runs on a worker thread so its failure delay does not block
rendering. While authentication is pending the status reads
`Đang xác thực…` / `Checking…` and further keys are ignored. A rejected
password clears the field and shows `Sai mật khẩu` / `Wrong password`; a
successful check removes the lock overlay and the existing clients reappear
without a logout.

## PAM configuration

The compositor links `libpam` and looks for a service file in this order:

1. `/etc/pam.d/jiuxiao-lock`
2. `/etc/pam.d/system-auth`
3. `/etc/pam.d/login`

The repository ships [`packaging/arch/jiuxiao-lock.pam`](../packaging/arch/jiuxiao-lock.pam),
which includes `system-auth` for the `auth` and `account` stacks. The Arch
PKGBUILD installs it as `/etc/pam.d/jiuxiao-lock` and declares `pam` (the
library used at link and run time) and `shadow` (the `passwd` tool used by
Settings) as dependencies. `accountsservice` is an optional dependency for
sharing the name and avatar with other desktops.

Only `pam_authenticate` and `pam_acct_mgmt` are called; no PAM session is
opened. The conversation answers hidden (`PAM_PROMPT_ECHO_OFF`) prompts with
the password. Stacks that require echo-on prompts, a second factor or other
custom conversation items are not supported by this lock screen.

On the development VM `/etc/pam.d/jiuxiao-lock` was not installed, so the
lock screen used the `/etc/pam.d/system-auth` fallback. That is expected for a
source build that did not install the packaging file.

## Local account page

In Settings, click the account card in the sidebar to open **Tài khoản cục bộ**
(Local account). The page reads the login name (`id -un`), passwd fields from
`getent passwd` (UID, home and shell), and treats membership of `wheel` or
`sudo` as an administrator account.

| Item | Storage and behavior |
|---|---|
| Display name | `$XDG_CONFIG_HOME/jiuxiao-os/display-name` (default `~/.config/jiuxiao-os/display-name`). **Lưu** trims the value, requires 1–64 characters and rejects `:`, `,` and newlines, then writes the file. If the file is missing or empty, loading falls back to the GECOS name and then the login name. A change is read when Settings reloads the page and when the next lock screen is created; an already locked screen keeps its existing name. |
| Avatar | `~/.face`. **Dùng ảnh này** / a candidate button decodes a PNG or JPEG, center-crops and scales it to 256×256, and writes a PNG to `~/.face`; **Xóa ảnh** removes the file. The candidate list scans `~/Pictures`, `~/Ảnh` and `~/Downloads` for up to eight `.png`, `.jpg` or `.jpeg` files. |
| Password | **Đổi mật khẩu** requires a non-empty new password that matches the confirmation, then drives the setuid `passwd` tool with `LC_ALL=C` and feeds current, new and repeated password on stdin. On failure the last non-empty stderr line is shown. This changes the real login password used by the lock screen. |

After a successful account action the page shows `Đã lưu` / `Saved`. Both the
display-name save and the avatar save also attempt a best-effort AccountsService
call with `busctl` (`SetRealName` or `SetIconFile`); when AccountsService is
absent the call is ignored and does not turn the local save into an error.

## Verification and limits

The 1.1.2 lock screen, PAM unlock, account page and display-name path were
checked in the Arch Linux VM on the DRM/KMS backend with VMware SVGA3D
hardware GL on 2026-12-30. Evidence and the exact scope are recorded in
[Testing](TESTING.md):

- [`lock` screenshot](test-reports/2026-12-30-jiuxiao-1.1.2-lock.png),
  [`wrong password`](test-reports/2026-12-30-jiuxiao-1.1.2-lock-wrong-password.png)
  and [`unlocked desktop`](test-reports/2026-12-30-jiuxiao-1.1.2-unlocked.png).
- [`display name on the lock screen`](test-reports/2026-12-30-jiuxiao-1.1.2-lock-display-name.png)
  and [`account page after saving`](test-reports/2026-12-30-jiuxiao-1.1.2-account-saved.png).
- [`workspace tests`](test-reports/2026-12-30-jiuxiao-1.1.2-vm-tests.log) and
  [`build`](test-reports/2026-12-30-jiuxiao-1.1.2-vm-build.log).

Not verified end to end in that run: setting or removing an avatar, changing a
password through Settings, the AccountsService `busctl` integration,
auto-lock/logind lock signals, multi-output lock screens and PAM configurations
that need more than a password.

The feature is a convenience lock inside the compositor, not a hardened
display-manager greeter. It does not start a fresh session, block VT switching
(which is also a recovery path), or protect a session from a compromised
compositor or a privileged local process.
