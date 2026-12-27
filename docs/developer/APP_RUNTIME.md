# Application runtime (`harmony-runtime`)

`runtime/harmony-runtime` is the one place that should know how to discover and
launch applications. It wraps `harmony-core`'s catalog and launch plans with a
session environment.

## API

```rust
pub struct RuntimeEnvironment {
    pub wayland_display: Option<OsString>,
    pub desktop_name: String,
    pub terminal: Option<String>,
    pub path_env: Option<OsString>,
}

pub struct ApplicationRuntime { /* catalog + environment */ }

impl ApplicationRuntime {
    pub fn new(catalog: ApplicationCatalog, environment: RuntimeEnvironment) -> Self;
    pub fn discover(environment: RuntimeEnvironment) -> Self;
    pub fn catalog(&self) -> &ApplicationCatalog;
    pub fn environment(&self) -> &RuntimeEnvironment;
    pub fn launch_plan(&self, id: &str) -> Result<LaunchPlan, RuntimeError>;
    pub fn build_command(&self, id: &str) -> Result<Command, RuntimeError>;
    pub fn launch(&self, id: &str) -> Result<Child, RuntimeError>;
}
```

`RuntimeEnvironment::for_compositor(socket_name)` sets the Wayland display and
desktop name `Harmony`. `Default` reads `WAYLAND_DISPLAY` from the process.
`terminal` overrides `$TERMINAL`; otherwise the first available of `foot`,
`alacritty`, `kitty`, `xterm`, `gnome-terminal` is used for
`Terminal=true` entries.

Errors (`RuntimeError`) are: `ApplicationNotFound`, `InvalidEntry`
(with the `.desktop` error), `TerminalUnavailable`, and `Spawn` (program +
`io::Error`). Nothing is swallowed.

## Launch behaviour

`build_command` is public for diagnostics/tests. The resulting command:

- uses the parsed `Exec` argv (from `harmony-core`; no shell, no string
  re-parsing by the runtime, `%f`/`%u` style field codes resolved to empty or
  supported arguments, `TryExec` checked);
- for `Terminal=true`, runs a terminal with its understood separator
  (`xterm`/`konsole`: `-e`; `gnome-terminal`/`kgx`: `--`; others: append argv);
- sets `WAYLAND_DISPLAY` when provided, `XDG_SESSION_TYPE=wayland`,
  `XDG_CURRENT_DESKTOP=<desktop_name>`, `XDG_SESSION_DESKTOP=harmony`, and
  `HARMONY_DESKTOP=1`.

`launch` spawns and immediately returns the `Child`. The compositor stores
children and reaps finished ones. Window identity is matched by Wayland
`app_id` against the catalog, **not** by PID, so a child process is not assumed
to equal a window.

## How the compositor uses it

`ShellHost` creates `ApplicationRuntime::discover(RuntimeEnvironment::for_compositor(socket))`
after setting `XDG_CURRENT_DESKTOP=Harmony` (so session filtering sees
Harmony, not the host desktop). `ShellHost::launch_app` resolves a catalog
entry and calls `launch`; failures are logged. The taskbar/launcher use the
catalog for display and activation.

Because the compositor has only been type-checked on Linux, none of this
launch path has been observed end to end from the shell. The runtime crate's
argv/environment behaviour is covered by 3 host tests using synthetic entries.

## What is missing

- No D-Bus activation, desktop-file `DBusActivatable` support, or single
  instance handling.
- No startup notification (`StartupNotify`), no PID↔window correlation, and no
  cgroup/sandbox isolation.
- No portal/file-dialog integration, no permission mediation, no application
  service bridge — those are SDK design goals only.
- No tracking of app crashes or exit codes beyond reaping; no restart UI.
- No `.desktop` `Actions` menus exposed in the shell, no desktop "Open With"
  handling, no URL scheme ownership.
- Terminal selection is a short hard-coded fallback list and ignores
  desktop-specific configuration.

## Launching from a test or tool

```rust
use harmony_runtime::{ApplicationRuntime, RuntimeEnvironment};
use harmony_core::apps::ApplicationCatalog;

let runtime = ApplicationRuntime::new(
    ApplicationCatalog::discover(),
    RuntimeEnvironment::for_compositor("wayland-1".into()),
);
let command = runtime.build_command("firefox.desktop")?; // inspect, don't run
```

`build_command` is the safe way to inspect argv/environment without spawning.
