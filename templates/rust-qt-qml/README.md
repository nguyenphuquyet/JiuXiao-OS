# {{name}}

A Rust + Qt 6 / QML application template. A Rust `staticlib` is built by Cargo,
linked into the Qt executable, and called through a tiny C ABI. QML receives
the result through a `QObject` bridge.

Requirements: CMake 3.21+, Cargo/Rust, a C++17 compiler, Qt 6.5+ with Quick and
QuickControls2, and a Unix-like target. The template targets Linux and does not
claim Windows support.

```sh
harmony doctor
harmony build
harmony run
```

`harmony package` does not package this CMake/Qt template yet. The manual C ABI
is deliberate and minimal; replace it with a typed generator such as CXX-Qt
when the application's interface grows.

