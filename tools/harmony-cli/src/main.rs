//! `harmony-cli`: create, build, run, diagnose, and prepare Arch packages for
//! Harmony Desktop applications.
//!
//! The CLI deliberately uses the existing Arch package format instead of
//! inventing a parallel package manager. A custom format may be evaluated
//! later only if it provides a concrete technical advantage.

use std::{
    env,
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, ExitCode},
};

use anyhow::{bail, Context, Result};
use harmony_sdk::{ensure_api_compatible, validate_app_id, AppMetadata, Permission, API_LEVEL};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const TEMPLATES: &[(&str, &str)] = &[
    ("rust-sdk", "Console application using the public Harmony SDK crate"),
    ("qt-qml", "Qt 6 / QML application with a CMake build"),
    ("rust-qt-qml", "Qt 6 / QML front end linked to a Rust static library"),
    ("system-integrated", "Rust SDK scaffold that declares gated desktop permissions"),
    ("file-manager", "File-manager-style Qt 6 / QML browser over XDG user folders"),
    ("settings", "Settings-style Qt 6 / QML two-pane application scaffold"),
];

#[derive(Debug, Deserialize)]
struct Project {
    application: Application,
    build: Build,
}

#[derive(Debug, Deserialize)]
struct Application {
    id: String,
    name: String,
    version: String,
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    permissions: Vec<Permission>,
    #[serde(default = "default_api", rename = "api")]
    sdk_api: u32,
    #[serde(default = "default_license")]
    license: String,
}

#[derive(Debug, Deserialize)]
struct Build {
    tool: String,
    #[serde(default)]
    manifest: Option<String>,
    #[serde(default)]
    source_dir: Option<String>,
    #[serde(default)]
    build_dir: Option<String>,
    artifact: String,
}

fn default_api() -> u32 {
    API_LEVEL
}

fn default_license() -> String {
    "MIT".into()
}

impl Project {
    fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("harmony.toml");
        let text = fs::read_to_string(&path)
            .with_context(|| format!("could not read {}", path.display()))?;
        let project: Project = toml::from_str(&text)
            .with_context(|| format!("could not parse {}", path.display()))?;
        project.validate()?;
        Ok(project)
    }

    fn validate(&self) -> Result<()> {
        let metadata = AppMetadata {
            id: self.application.id.clone(),
            name: self.application.name.clone(),
            version: self.application.version.clone(),
            description: self.application.description.clone(),
            icon: self.application.icon.clone(),
            categories: self.application.categories.clone(),
            permissions: self.application.permissions.clone(),
            sdk_api: self.application.sdk_api,
        };
        metadata.validate()?;
        ensure_api_compatible(self.application.sdk_api)?;
        if !matches!(self.build.tool.as_str(), "cargo" | "cmake") {
            bail!(
                "unsupported build.tool `{}`; supported values are cargo and cmake",
                self.build.tool
            );
        }
        validate_relative("build.artifact", &self.build.artifact, true)?;
        if let Some(value) = &self.build.manifest {
            validate_relative("build.manifest", value, false)?;
        }
        if let Some(value) = &self.build.source_dir {
            validate_relative("build.source_dir", value, true)?;
        }
        if let Some(value) = &self.build.build_dir {
            validate_relative("build.build_dir", value, true)?;
        }
        if let Some(value) = &self.application.icon {
            validate_relative("application.icon", value, false)?;
        }
        Ok(())
    }
}

fn validate_relative(field: &str, value: &str, allow_dot: bool) -> Result<()> {
    let path = Path::new(value);
    if value.trim().is_empty() || path.is_absolute() {
        bail!("{field} must be a relative path, got `{value}`");
    }
    for component in path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("{field} must stay inside the project directory, got `{value}`")
            }
            Component::CurDir if !allow_dot => {
                bail!("{field} must name a file, got `{value}`")
            }
            _ => {}
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("harmony: {error:#}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let command = args.next();
    let rest = args.collect::<Vec<_>>();

    match command.as_deref() {
        Some("create") => create_command(&rest),
        Some("build") => {
            let dir = directory_argument(&rest, "build")?;
            build_project(&dir)
        }
        Some("run") => run_command(&rest),
        Some("package") => package_command(&rest),
        Some("install") => install_command(&rest),
        Some("doctor") => doctor_command(rest.first().map(String::as_str)),
        Some("templates") => {
            for (name, description) in TEMPLATES {
                println!("{name:<20} {description}");
            }
            Ok(())
        }
        Some("--help") | Some("-h") | Some("help") | None => {
            print_help();
            Ok(())
        }
        Some("--version") | Some("-V") => {
            println!("harmony {} (SDK API level {})", env!("CARGO_PKG_VERSION"), API_LEVEL);
            Ok(())
        }
        Some(other) => bail!("unknown command `{other}`; run `harmony --help`"),
    }
}

fn print_help() {
    println!(
        "harmony — Harmony Desktop developer tool\n\n\
         USAGE:\n\
           harmony create <name> [--template <id>] [--id <reverse.dns.id>] [--dir <path>]\n\
           harmony build [project-dir]\n\
           harmony run [project-dir] [-- <args>...]\n\
           harmony package [project-dir] [--prepare-only]\n\
           harmony install [project-dir]\n\
           harmony doctor [project-dir]\n\
           harmony templates\n\n\
         COMMANDS:\n\
           create     Copy a template and render project identity placeholders.\n\
           build      Build with the configured cargo or cmake tool.\n\
           run        Build, then run the configured artifact.\n\
           package    Stage an Arch PKGBUILD and run makepkg on Arch Linux.\n\
           install    Install the most recently built package with pacman.\n\
           doctor     Check the host toolchain and validate a project.\n\
           templates  List bundled templates.\n\n\
         Templates are resolved from HARMONY_TEMPLATE_DIR, an installed\n\
         <prefix>/share/harmony/templates directory, or this repository checkout."
    );
}

fn directory_argument(rest: &[String], command: &str) -> Result<PathBuf> {
    if rest.len() > 1 {
        bail!("{command} accepts at most one project directory");
    }
    let dir = rest
        .first()
        .map(PathBuf::from)
        .unwrap_or(env::current_dir()?);
    if !dir.is_dir() {
        bail!("project directory does not exist: {}", dir.display());
    }
    Ok(dir)
}

fn create_command(rest: &[String]) -> Result<()> {
    if rest.first().is_some_and(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }
    let name = rest
        .first()
        .filter(|arg| !arg.starts_with("--"))
        .context("usage: harmony create <name> [--template <id>] [--id <reverse.dns.id>] [--dir <path>]")?
        .clone();
    validate_display_name(&name)?;

    let mut template = "rust-sdk".to_string();
    let mut id = None;
    let mut target = None;
    let mut index = 1;
    while index < rest.len() {
        match rest[index].as_str() {
            "--template" => {
                index += 1;
                template = rest
                    .get(index)
                    .cloned()
                    .context("--template requires a template id")?;
            }
            "--id" => {
                index += 1;
                id = Some(
                    rest.get(index)
                        .cloned()
                        .context("--id requires an application id")?,
                );
            }
            "--dir" => {
                index += 1;
                target = Some(PathBuf::from(
                    rest.get(index).context("--dir requires a path")?,
                ));
            }
            other => bail!("unknown create option `{other}`"),
        }
        index += 1;
    }

    if !TEMPLATES.iter().any(|(name, _)| *name == template) {
        bail!("unknown template `{template}`; run `harmony templates`");
    }
    let root = template_root()?;
    let source = root.join(&template);
    if !source.is_dir() {
        bail!("template `{template}` is missing at {}", source.display());
    }

    let slug = slugify(&name);
    if slug.is_empty() {
        bail!("application name must contain at least one ASCII letter or digit");
    }
    let id = id.unwrap_or_else(|| format!("org.harmony.{slug}"));
    validate_app_id(&id)?;
    let destination = target.unwrap_or(env::current_dir()?.join(&slug));
    if destination.exists() {
        let empty = destination.is_dir()
            && fs::read_dir(&destination)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
        if !empty {
            bail!("destination already exists and is not empty: {}", destination.display());
        }
    }

    let repository = repository_root()?;
    let crate_name = slug.replace('-', "_");
    let replace = |text: &str| {
        text.replace("{{name}}", &name)
            .replace("{{slug}}", &slug)
            .replace("{{crate}}", &crate_name)
            .replace("{{id}}", &id)
            .replace(
                "{{harmony_root}}",
                &repository.to_string_lossy().replace('\\', "/"),
            )
    };
    copy_template(&source, &destination, &replace)?;
    println!(
        "Created {} using template `{template}` (id {}).\nNext: cd {} && harmony doctor",
        name,
        id,
        destination.display()
    );
    Ok(())
}

fn validate_display_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 64 {
        bail!("application name must contain 1..=64 characters");
    }
    if !name.chars().all(|ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.')
    }) {
        bail!("application name may use only ASCII letters, digits, spaces, `.`, `-`, and `_`");
    }
    Ok(())
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

fn template_root() -> Result<PathBuf> {
    if let Some(path) = env::var_os("HARMONY_TEMPLATE_DIR") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Ok(path);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            let installed = prefix.join("share").join("harmony").join("templates");
            if installed.is_dir() {
                return Ok(installed);
            }
        }
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("templates");
    if repository.is_dir() {
        return Ok(repository);
    }
    bail!("templates were not found; set HARMONY_TEMPLATE_DIR")
}

fn repository_root() -> Result<PathBuf> {
    if let Some(path) = env::var_os("HARMONY_ROOT") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Ok(clean_path(fs::canonicalize(&path).unwrap_or(path)));
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    if !root.is_dir() {
        bail!(
            "Harmony checkout root was not found at {}; set HARMONY_ROOT",
            root.display()
        );
    }
    Ok(clean_path(fs::canonicalize(&root).unwrap_or(root)))
}

/// `fs::canonicalize` returns verbatim paths on Windows (`\\?\C:\...`). Those
/// are valid for the OS but hostile to Cargo manifests and CMake, so strip the
/// prefix and map verbatim UNC paths back to ordinary UNC paths.
fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

fn copy_template(
    source: &Path,
    destination: &Path,
    replace: &dyn Fn(&str) -> String,
) -> Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_str(), Some("target" | "build")) {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(&name);
        if entry.file_type()?.is_dir() {
            copy_template(&source_path, &destination_path, replace)?;
        } else if let Ok(text) = fs::read_to_string(&source_path) {
            fs::write(&destination_path, replace(&text))?;
        } else {
            fs::copy(&source_path, &destination_path)?;
        }
    }
    Ok(())
}

fn build_project(dir: &Path) -> Result<()> {
    let project = Project::load(dir)?;
    match project.build.tool.as_str() {
        "cargo" => {
            let manifest = dir.join(project.build.manifest.as_deref().unwrap_or("Cargo.toml"));
            run_status(
                Command::new("cargo")
                    .arg("build")
                    .arg("--release")
                    .arg("--manifest-path")
                    .arg(&manifest),
                "cargo build",
            )
        }
        "cmake" => {
            let source = dir.join(project.build.source_dir.as_deref().unwrap_or("."));
            let build_dir = dir.join(project.build.build_dir.as_deref().unwrap_or("build"));
            run_status(
                Command::new("cmake")
                    .arg("-S")
                    .arg(&source)
                    .arg("-B")
                    .arg(&build_dir)
                    .arg("-DCMAKE_BUILD_TYPE=Release"),
                "cmake configure",
            )?;
            run_status(
                Command::new("cmake")
                    .arg("--build")
                    .arg(&build_dir)
                    .arg("--config")
                    .arg("Release")
                    .arg("--parallel"),
                "cmake build",
            )
        }
        other => bail!("unsupported build tool `{other}`"),
    }
}

fn run_status(command: &mut Command, label: &str) -> Result<()> {
    let display = format!("{command:?}");
    let status = command
        .status()
        .with_context(|| format!("could not start {label}: {display}"))?;
    if !status.success() {
        bail!("{label} failed with {status}");
    }
    Ok(())
}

fn run_command(rest: &[String]) -> Result<()> {
    let separator = rest.iter().position(|arg| arg == "--");
    let project_args = separator.map(|index| &rest[..index]).unwrap_or(rest);
    let app_args = separator
        .map(|index| &rest[index + 1..])
        .unwrap_or(&[]);
    let dir = directory_argument(project_args, "run")?;
    let project = Project::load(&dir)?;
    build_project(&dir)?;
    let artifact = artifact_path(&dir, &project);
    if !artifact.is_file() {
        bail!(
            "build finished, but manifest artifact `{}` was not found at {}",
            project.build.artifact,
            artifact.display()
        );
    }
    run_status(
        Command::new(&artifact).args(app_args),
        "application",
    )
}

fn artifact_path(dir: &Path, project: &Project) -> PathBuf {
    let mut path = dir.join(&project.build.artifact);
    if cfg!(windows) && !path.to_string_lossy().ends_with(".exe") {
        path = PathBuf::from(format!("{}.exe", path.display()));
    }
    path
}

fn package_command(rest: &[String]) -> Result<()> {
    let prepare_only = rest.iter().any(|arg| arg == "--prepare-only");
    let project_args = rest
        .iter()
        .filter(|arg| *arg != "--prepare-only")
        .cloned()
        .collect::<Vec<_>>();
    let dir = directory_argument(&project_args, "package")?;
    let project = Project::load(&dir)?;
    if project.build.tool != "cargo" {
        bail!(
            "Arch packaging is currently implemented only for cargo artifacts; \
             the cmake template's install rules and runtime assets are not staged yet"
        );
    }
    build_project(&dir)?;
    let artifact = artifact_path(&dir, &project);
    if !artifact.is_file() {
        bail!("built artifact is missing: {}", artifact.display());
    }

    let arch_dir = dir.join("dist").join("arch");
    fs::create_dir_all(&arch_dir)?;
    let binary_name = Path::new(&project.build.artifact)
        .file_name()
        .and_then(OsStr::to_str)
        .context("build.artifact must name a file")?
        .trim_end_matches(".exe");
    let app_id = &project.application.id;
    let slug = slugify(&project.application.name);
    let pkgname = format!("harmony-{slug}");
    let version = project.application.version.trim_start_matches('v');
    if !version
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_'))
    {
        bail!("application version is not safe for a PKGBUILD: {}", version);
    }
    let description = project.application.description.replace('\'', "'\\''");
    let categories = if project.application.categories.is_empty() {
        vec!["Utility".to_string()]
    } else {
        project.application.categories.clone()
    };

    fs::copy(&artifact, arch_dir.join("app"))?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec={}\nIcon={}\nTerminal=false\nCategories={};\nStartupNotify=true\n",
        project.application.name,
        project.application.description,
        binary_name,
        app_id,
        categories.join(";")
    );
    fs::write(arch_dir.join("app.desktop"), desktop)?;

    let mut sources = vec!["app".to_string(), "app.desktop".to_string()];
    let mut install_icon = String::new();
    if let Some(icon) = &project.application.icon {
        let icon_path = dir.join(icon);
        if icon_path.is_file() {
            let extension = icon_path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or("svg");
            let staged = format!("app-icon.{extension}");
            fs::copy(&icon_path, arch_dir.join(&staged))?;
            sources.push(staged.clone());
            // SVG icons belong in the scalable directory; raster icons are
            // installed in a fixed-size hicolor directory.
            let icon_dir = if extension.eq_ignore_ascii_case("svg") {
                "usr/share/icons/hicolor/scalable/apps"
            } else {
                "usr/share/icons/hicolor/256x256/apps"
            };
            install_icon = format!(
                "  install -Dm644 \"$srcdir/{staged}\" \"$pkgdir/{icon_dir}/{app_id}.{extension}\"\n"
            );
        }
    }
    let source_list = sources
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(" ");
    let checksum_list = sources
        .iter()
        .map(|name| sha256_hex(&arch_dir.join(name)).map(|hash| format!("'{hash}'")))
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    let pkgbuild = format!(
        "# Generated by harmony-cli. Review before installation.\n\
         pkgname='{pkgname}'\n\
         pkgver='{version}'\n\
         pkgrel=1\n\
         pkgdesc='{description}'\n\
         arch=('x86_64')\n\
         license=('{license}')\n\
         depends=('glibc' 'gcc-libs')\n\
         options=('!emptydirs')\n\
         source=({source_list})\n\
         sha256sums=({checksum_list})\n\n\
         package() {{\n\
           install -Dm755 \"$srcdir/app\" \"$pkgdir/usr/bin/{binary_name}\"\n\
           install -Dm644 \"$srcdir/app.desktop\" \"$pkgdir/usr/share/applications/{app_id}.desktop\"\n\
         {install_icon}}}\n",
        license = sanitize_single_line(&project.application.license),
    );
    fs::write(arch_dir.join("PKGBUILD"), pkgbuild)?;
    println!("Staged Arch package sources in {}", arch_dir.display());

    if prepare_only {
        return Ok(());
    }
    if !cfg!(target_os = "linux") {
        bail!(
            "package sources were staged, but makepkg can only run on Arch Linux; \
             use --prepare-only to acknowledge staging on this host"
        );
    }
    if which("makepkg").is_none() {
        bail!(
            "package sources were staged, but `makepkg` is not installed; \
             install base-devel on Arch Linux or use --prepare-only"
        );
    }
    run_status(
        Command::new("makepkg").arg("-f").current_dir(&arch_dir),
        "makepkg",
    )?;
    let package = latest_package(&arch_dir)?;
    println!("Built {}", package.display());
    Ok(())
}

fn sha256_hex(path: &Path) -> Result<String> {
    let bytes = fs::read(path)
        .with_context(|| format!("could not read staged file {}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

fn sanitize_single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .replace('\'', "'\\''")
}

fn install_command(rest: &[String]) -> Result<()> {
    let dir = directory_argument(rest, "install")?;
    let _project = Project::load(&dir)?;
    if !cfg!(target_os = "linux") {
        bail!("harmony install uses pacman and is only available on Arch Linux");
    }
    if which("pacman").is_none() {
        bail!("`pacman` was not found on PATH");
    }
    let package = latest_package(&dir.join("dist").join("arch"))?;
    run_status(
        Command::new("pacman").arg("-U").arg("--noconfirm").arg(&package),
        "pacman -U",
    )
}

fn latest_package(dir: &Path) -> Result<PathBuf> {
    let mut packages = fs::read_dir(dir)
        .with_context(|| format!("could not read {}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(OsStr::to_str).unwrap_or("");
            name.ends_with(".pkg.tar.zst")
        })
        .collect::<Vec<_>>();
    packages.sort();
    packages
        .pop()
        .with_context(|| {
            format!(
                "no Arch package was found in {}; run `harmony package` first",
                dir.display()
            )
        })
}

fn doctor_command(dir: Option<&str>) -> Result<()> {
    println!("Harmony doctor");
    println!("  CLI version: {}", env!("CARGO_PKG_VERSION"));
    println!("  SDK API level: {API_LEVEL}");
    for variable in ["WAYLAND_DISPLAY", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP"] {
        println!(
            "  {variable}: {}",
            env::var(variable).unwrap_or_else(|_| "<unset>".into())
        );
    }
    let tools = [
        ("cargo", &["--version"][..]),
        ("rustc", &["--version"][..]),
        ("cmake", &["--version"][..]),
        ("qmake6", &["-v"][..]),
        ("qmake", &["-v"][..]),
        ("makepkg", &["--version"][..]),
        ("pacman", &["--version"][..]),
        ("weston", &["--version"][..]),
    ];
    for (tool, args) in tools {
        match tool_version(tool, args) {
            Some(version) => println!("  {tool}: {}", version.trim().replace('\n', " / ")),
            None => println!("  {tool}: not found (optional except for the chosen build tool)"),
        }
    }

    let dir = dir.map(PathBuf::from).unwrap_or(env::current_dir()?);
    let manifest = dir.join("harmony.toml");
    if manifest.is_file() {
        let project = Project::load(&dir)?;
        println!(
            "  project: {} {} ({}) via {}",
            project.application.name,
            project.application.version,
            project.application.id,
            project.build.tool
        );
        let needed = if project.build.tool == "cargo" {
            "cargo"
        } else {
            "cmake"
        };
        if which(needed).is_none() {
            bail!("project requires `{needed}`, but it was not found on PATH");
        }
        if !artifact_path(&dir, &project).is_file() {
            println!("  artifact: not built yet (run `harmony build`)");
        } else {
            println!("  artifact: {}", artifact_path(&dir, &project).display());
        }
    } else {
        println!("  project: no harmony.toml in {}", dir.display());
    }
    Ok(())
}

fn tool_version(tool: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(tool).args(args).output().ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    (!text.is_empty()).then_some(text)
}

fn which(tool: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        vec![
            format!("{tool}.exe"),
            format!("{tool}.cmd"),
            format!("{tool}.bat"),
            tool.to_string(),
        ]
    } else {
        vec![tool.to_string()]
    };
    for dir in env::split_paths(&path) {
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_manifest(artifact: &str) -> String {
        format!(
            "[application]\n\
             id = \"org.example.hello\"\n\
             name = \"Hello\"\n\
             version = \"0.1.0\"\n\
             description = \"Test\"\n\
             api = 1\n\n\
             [build]\n\
             tool = \"cargo\"\n\
             artifact = \"{artifact}\"\n"
        )
    }

    #[test]
    fn manifest_round_trip_and_validation() {
        let project: Project = toml::from_str(&valid_manifest("target/release/hello")).unwrap();
        project.validate().unwrap();
        assert_eq!(project.application.id, "org.example.hello");
    }

    #[test]
    fn absolute_and_parent_artifacts_are_rejected() {
        for artifact in ["../escape", "/usr/bin/escape", "build/../../escape"] {
            let project: Project = toml::from_str(&valid_manifest(artifact)).unwrap();
            assert!(project.validate().is_err(), "{artifact} should be rejected");
        }
    }

    #[test]
    fn future_api_level_is_rejected() {
        let manifest = valid_manifest("target/release/hello").replace("api = 1", "api = 999");
        let project: Project = toml::from_str(&manifest).unwrap();
        assert!(project.validate().is_err());
    }

    #[test]
    fn all_bundled_templates_validate() {
        let templates = template_root().unwrap();
        for (name, _) in TEMPLATES {
            let dir = templates.join(name);
            let text = fs::read_to_string(dir.join("harmony.toml"))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let rendered = text
                .replace("{{name}}", "Example App")
                .replace("{{slug}}", "example-app")
                .replace("{{crate}}", "example_app")
                .replace("{{id}}", "org.harmony.example-app")
                .replace("{{harmony_root}}", ".");
            let project: Project = toml::from_str(&rendered)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            project
                .validate()
                .unwrap_or_else(|error| panic!("{name}: {error:#}"));
        }
    }

    #[test]
    fn slugs_are_usable_identifiers() {
        assert_eq!(slugify("My Notes App"), "my-notes-app");
        assert_eq!(slugify("  Hi!  "), "hi");
        assert!(slugify("***").is_empty());
    }

}
