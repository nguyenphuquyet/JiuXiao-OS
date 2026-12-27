# {{name}}

A Rust SDK scaffold for an application that needs gated desktop services. It
declares `notifications` and `system-info` permissions and uses the SDK's
`UnavailableIntegration` to show explicit unavailability until a runtime bridge
exists.

This is intentionally not a fake working integration. The runtime and
compositor do not yet expose a notification or system-information service to
untrusted applications. When they do, the same public SDK trait will be backed
by the real permission-checked implementation.

