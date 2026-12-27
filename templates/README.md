# Project templates

`harmony create <name> --template <id>` renders one of these directories,
substituting `{{name}}`, `{{slug}}`, `{{crate}}`, `{{id}}`, and
`{{harmony_root}}`. All six templates have a valid `harmony.toml` manifest
(checked by `harmony-cli`'s unit tests).

| ID | Stack | Scope and honest status |
|---|---|---|
| [`rust-sdk/`](rust-sdk/) | Rust + `harmony-sdk`, Cargo | Console metadata/theme/lifecycle sample. **Generated project built and run on the host.** No live desktop services. |
| [`system-integrated/`](system-integrated/) | Rust + `harmony-sdk`, Cargo | Declares notifications/system-info permissions and demonstrates `UnavailableIntegration`. **Built and run on the host**; the unavailable errors are the intended result. |
| [`qt-qml/`](qt-qml/) | Qt 6 / QML, CMake | Minimal window with Basic style. **Never configured or compiled** (Qt absent on the host). |
| [`rust-qt-qml/`](rust-qt-qml/) | Rust static library + Qt 6/QML, CMake | Minimal C ABI bridge. The **Rust core** was built as a static library; the CMake/Qt bridge is unverified. Targets Unix-like systems. |
| [`file-manager/`](file-manager/) | Qt 6 / QML + C++ `FileBrowser` | Read-only browsing of real directories via `QDir`, Home/Filesystem/Up/Reload, selection reports the entry. **Unverified**; does not use the Harmony SDK and is not the first-party File Explorer. |
| [`settings/`](settings/) | Qt 6 / QML + `QSettings` | Two-pane Appearance/Notifications/Motion scaffold. Values persist **for the generated application only**, not Harmony Desktop. **Unverified.** |

## What is real in the templates

- Generated Rust projects are standalone Cargo workspaces that reference the
  SDK by absolute path (`HARMONY_ROOT` overrides the checkout root at
  `create` time).
- Manifest validation uses the same `harmony-sdk` metadata rules as the CLI.
- The Qt templates use stock Qt 6.5+ Quick Controls; no proprietary HarmonyOS
  assets or `harmony-ui` scenes are embedded. The Basic style is deliberate.
- The settings backend and file browser are small, readable examples.

## Known gaps and review notes

- Qt, QML, and CMake have never been built or run here. Expect to fix compile
  or runtime issues on a machine with Qt 6.5+.
- The file-manager QML originally set `padding` on a `Label` in the footer (not
  a valid Qt Quick Controls property); it now uses a `Rectangle` footer with
  an anchored label. This fix is by inspection, not by running QML.
- The settings sidebar uses a `Repeater` with a Button delegate declaring
  `required property string modelData`. It is believed valid for a Qt 6
  string-list `Repeater`, but unverified without a Qt runtime.
- `rust-qt-qml` is deliberately Unix-only; the CMakeLists rejects other hosts.
  Its C ABI is intentionally minimal and not a general binding generator.
- `harmony package` supports only Cargo projects. Qt templates can be built
  with CMake but are not staged by the CLI packager yet.
- Qt templates declare `license = "MIT"` and ship the same MIT template text.
- Permissions declared in `system-integrated` do not grant anything yet; the
  runtime has no live service implementation.
