# jiuxiao-cli

The `jiuxiao` command: create projects from six templates, build with Cargo or
CMake, run, diagnose, and stage/install Arch packages.

```sh
cargo build -p jiuxiao-cli
./target/debug/jiuxiao templates
./target/debug/jiuxiao create "My App" --template rust-sdk
./target/debug/jiuxiao doctor my-app
./target/debug/jiuxiao run my-app
./target/debug/jiuxiao package my-app --prepare-only
```

The binary reads `jiuxiao.toml`, validates it through `jiuxiao-sdk`, rejects
absolute/parent-escaping paths, unsupported tools/API levels, and unknown
options. `create` resolves templates from `JIUXIAO_TEMPLATE_DIR`, an installed
`<prefix>/share/jiuxiao/templates`, or the checkout; set `JIUXIAO_ROOT` to
override the SDK path written into generated projects.

## Packaging

`package` supports Cargo artifacts only. It builds the release binary, stages
`dist/arch/{app,app.desktop,app-icon.*,PKGBUILD}`, computes real SHA-256
checksums, and runs `makepkg -f` on Linux (or stops with `--prepare-only`).
`install` runs `pacman -U --noconfirm` on Linux. Neither `makepkg`, `pacman`,
nor `jiuxiao install` has been run in this workspace. See
[`../../docs/developer/PACKAGING.md`](../../docs/developer/PACKAGING.md).

## Verification

- `cargo test -p jiuxiao-cli`: 5 tests pass (manifest/path/API/slug rules and
  all template manifests).
- Host smoke test: `create → doctor → build → run → package --prepare-only`
  for `rust-sdk`; `system-integrated` create/build/run; `rust-qt-qml` Rust
  core build. See [`../../docs/TESTING.md`](../../docs/TESTING.md).
- Qt templates and Linux behavior of the CLI remain unverified.
