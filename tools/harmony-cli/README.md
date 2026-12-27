# harmony-cli

The `harmony` command: create projects from six templates, build with Cargo or
CMake, run, diagnose, and stage/install Arch packages.

```sh
cargo build -p harmony-cli
./target/debug/harmony templates
./target/debug/harmony create "My App" --template rust-sdk
./target/debug/harmony doctor my-app
./target/debug/harmony run my-app
./target/debug/harmony package my-app --prepare-only
```

The binary reads `harmony.toml`, validates it through `harmony-sdk`, rejects
absolute/parent-escaping paths, unsupported tools/API levels, and unknown
options. `create` resolves templates from `HARMONY_TEMPLATE_DIR`, an installed
`<prefix>/share/harmony/templates`, or the checkout; set `HARMONY_ROOT` to
override the SDK path written into generated projects.

## Packaging

`package` supports Cargo artifacts only. It builds the release binary, stages
`dist/arch/{app,app.desktop,app-icon.*,PKGBUILD}`, computes real SHA-256
checksums, and runs `makepkg -f` on Linux (or stops with `--prepare-only`).
`install` runs `pacman -U --noconfirm` on Linux. Neither `makepkg`, `pacman`,
nor `harmony install` has been run in this workspace. See
[`../../docs/developer/PACKAGING.md`](../../docs/developer/PACKAGING.md).

## Verification

- `cargo test -p harmony-cli`: 5 tests pass (manifest/path/API/slug rules and
  all template manifests).
- Host smoke test: `create → doctor → build → run → package --prepare-only`
  for `rust-sdk`; `system-integrated` create/build/run; `rust-qt-qml` Rust
  core build. See [`../../docs/TESTING.md`](../../docs/TESTING.md).
- Qt templates and Linux behavior of the CLI remain unverified.
