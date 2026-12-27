# harmony-runtime

Application discovery and launch façade used by the compositor and available
to future tools. It owns the session environment and wraps `harmony-core`'s
catalog/launch plans.

```rust
use harmony_runtime::{ApplicationRuntime, RuntimeEnvironment};

let runtime = ApplicationRuntime::discover(
    RuntimeEnvironment::for_compositor("wayland-1".into()),
);
let command = runtime.build_command("firefox.desktop")?; // argv + env, no spawn
```

`build_command` sets `WAYLAND_DISPLAY` (when supplied),
`XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=<desktop>`,
`XDG_SESSION_DESKTOP=harmony`, and `HARMONY_DESKTOP=1`. `Terminal=true` entries
are wrapped with a terminal using its supported separator, never a shell. See
`src/lib.rs` for the terminal fallback list and error types.

## Verification and limits

3 host tests cover argv/env construction, terminal wrapping, and missing
app/terminal errors. The crate is compiled as a compositor dependency
(type-check only for Linux).

Not implemented: D-Bus activation, single-instance handling, startup
notification, PID↔window tracking, sandboxing/portals, permission mediation,
crash reporting, or launching from a real session (never exercised). See
[`../../docs/developer/APP_RUNTIME.md`](../../docs/developer/APP_RUNTIME.md).
