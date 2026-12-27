# harmony-sdk

The public Rust contract for Harmony Desktop applications: metadata and
permissions, theme snapshot, lifecycle events, window/notification/shortcut/
menu/file-dialog/clipboard/settings/media/system-info types, and the
`DesktopIntegration` trait.

```toml
harmony-sdk = { path = "../../sdk/harmony-sdk" }  # or an absolute path
```

```rust
use harmony_sdk::{ensure_api_compatible, AppMetadata, API_LEVEL, SDK_VERSION};

let metadata = AppMetadata {
    id: "org.example.demo".into(),
    name: "Demo".into(),
    version: "0.1.0".into(),
    description: "Demo".into(),
    icon: None,
    categories: vec!["Utility".into()],
    permissions: vec![],
    sdk_api: API_LEVEL,
};
ensure_api_compatible(metadata.sdk_api)?;
metadata.validate()?;
```

`UnavailableIntegration` is the only `DesktopIntegration` implementation. It
returns the supplied theme and `IntegrationError::Unavailable` for every
service — it never fakes success. There is no live IPC bridge yet.

## Verification and limits

6 host tests cover metadata/id validation, permissions, API rejection, theme
mapping, request validation, and the unavailable backend. The crate compiled
as a dependency of the generated and example applications.

Not provided: a runtime service bridge, async/callback APIs, C ABI or QML
bindings, permission enforcement at call time, or notification delivery. Read
[`../../docs/developer/SDK.md`](../../docs/developer/SDK.md) and
[`../../docs/developer/API_COMPATIBILITY.md`](../../docs/developer/API_COMPATIBILITY.md)
before depending on it.
