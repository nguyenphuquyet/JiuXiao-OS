# Hello SDK

This sample is included in the repository and can also be built directly:

```sh
cargo run --manifest-path examples/hello-sdk/Cargo.toml
```

It demonstrates stable metadata validation, explicit permissions, API-level
negotiation, the theme snapshot contract, and lifecycle events.

It does not call `DesktopIntegration`: the runtime service bridge is not
implemented yet. The SDK's `UnavailableIntegration` exists so applications can
fail visibly instead of receiving fake success responses.

