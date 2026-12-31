//! JiuXiao application runtime façade.
//!
//! Discovery and argv construction live in `jiuxiao-core`; this crate owns the
//! runtime environment (Wayland display, desktop identity, terminal fallback)
//! and is the one place both the compositor and future app-store integrations
//! launch applications from.

use std::{
    env,
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::{Child, Command},
};

use jiuxiao_core::apps::{
    find_executable, ApplicationCatalog, DesktopEntry, DesktopEntryError, LaunchPlan,
};
use thiserror::Error;

const TERMINAL_CANDIDATES: &[&str] = &["foot", "alacritty", "kitty", "xterm", "gnome-terminal"];

/// Environment supplied to launched applications.
#[derive(Debug, Clone)]
pub struct RuntimeEnvironment {
    /// The compositor's Wayland socket name, relative to `XDG_RUNTIME_DIR`.
    pub wayland_display: Option<OsString>,
    /// Value exported as `XDG_CURRENT_DESKTOP`.
    pub desktop_name: String,
    /// Optional terminal emulator used for `Terminal=true` entries.
    pub terminal: Option<String>,
    /// PATH used to resolve `TryExec`, terminal emulators, and `$TERMINAL`.
    /// `None` means the process environment.
    pub path_env: Option<OsString>,
}

impl RuntimeEnvironment {
    pub fn for_compositor(wayland_display: OsString) -> Self {
        Self {
            wayland_display: Some(wayland_display),
            desktop_name: "JiuXiao".into(),
            terminal: None,
            path_env: None,
        }
    }

    fn path(&self) -> Option<OsString> {
        self.path_env.clone().or_else(|| env::var_os("PATH"))
    }
}

impl Default for RuntimeEnvironment {
    fn default() -> Self {
        Self {
            wayland_display: env::var_os("WAYLAND_DISPLAY"),
            desktop_name: "JiuXiao".into(),
            terminal: None,
            path_env: None,
        }
    }
}

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("application `{0}` was not found in the XDG desktop catalog")]
    ApplicationNotFound(String),
    #[error("application `{id}` has an invalid launch entry: {source}")]
    InvalidEntry {
        id: String,
        #[source]
        source: DesktopEntryError,
    },
    #[error("application `{0}` requires a terminal, but no terminal emulator is available")]
    TerminalUnavailable(String),
    #[error("failed to start `{program}`: {source}")]
    Spawn {
        program: String,
        #[source]
        source: std::io::Error,
    },
}

/// Shared application runtime. It never invokes a shell and never parses
/// untrusted strings into command lines.
pub struct ApplicationRuntime {
    catalog: ApplicationCatalog,
    environment: RuntimeEnvironment,
}

impl ApplicationRuntime {
    pub fn new(catalog: ApplicationCatalog, environment: RuntimeEnvironment) -> Self {
        Self {
            catalog,
            environment,
        }
    }

    pub fn discover(environment: RuntimeEnvironment) -> Self {
        Self::new(ApplicationCatalog::discover(), environment)
    }

    pub fn catalog(&self) -> &ApplicationCatalog {
        &self.catalog
    }

    pub fn environment(&self) -> &RuntimeEnvironment {
        &self.environment
    }

    pub fn launch_plan(&self, id: &str) -> Result<LaunchPlan, RuntimeError> {
        let entry = self
            .catalog
            .get(id)
            .ok_or_else(|| RuntimeError::ApplicationNotFound(id.into()))?;
        entry.launch_plan().map_err(|source| RuntimeError::InvalidEntry {
            id: id.into(),
            source,
        })
    }

    /// Build a `Command` without running it. This is public so tests and
    /// diagnostics can verify argv/env construction without spawning.
    pub fn build_command(&self, id: &str) -> Result<Command, RuntimeError> {
        let entry = self
            .catalog
            .get(id)
            .ok_or_else(|| RuntimeError::ApplicationNotFound(id.into()))?;
        let plan = entry
            .launch_plan()
            .map_err(|source| RuntimeError::InvalidEntry {
                id: id.into(),
                source,
            })?;
        self.command_for(entry, &plan)
    }

    /// Open `files` with an application, following its Exec field codes.
    /// Paths that are not valid UTF-8 are rejected.
    pub fn launch_with_files(&self, id: &str, files: &[PathBuf]) -> Result<Vec<Child>, RuntimeError> {
        let entry = self
            .catalog
            .get(id)
            .ok_or_else(|| RuntimeError::ApplicationNotFound(id.into()))?;
        let files: Vec<String> = files.iter().filter_map(|f| f.to_str().map(str::to_string)).collect();
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let plans = entry
            .launch_plans_for(&files)
            .map_err(|source| RuntimeError::InvalidEntry { id: id.into(), source })?;
        plans
            .iter()
            .map(|plan| {
                let mut command = self.command_for(entry, plan)?;
                let program = command.get_program().to_string_lossy().into_owned();
                command.spawn().map_err(|source| RuntimeError::Spawn { program, source })
            })
            .collect()
    }

    fn command_for(&self, entry: &DesktopEntry, plan: &LaunchPlan) -> Result<Command, RuntimeError> {
        let mut command = if plan.terminal {
            let terminal = self
                .terminal_program()
                .ok_or_else(|| RuntimeError::TerminalUnavailable(entry.id.clone()))?;
            let mut command = Command::new(&terminal);
            let name = PathBuf::from(&terminal)
                .file_stem()
                .and_then(OsStr::to_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            match name.as_str() {
                "xterm" | "konsole" => {
                    command.arg("-e");
                }
                "gnome-terminal" | "kgx" => {
                    command.arg("--");
                }
                _ => {}
            }
            command.arg(&plan.program).args(&plan.args);
            command
        } else {
            let mut command = Command::new(&plan.program);
            command.args(&plan.args);
            command
        };

        if let Some(display) = &self.environment.wayland_display {
            command.env("WAYLAND_DISPLAY", display);
        }
        command
            .env("XDG_SESSION_TYPE", "wayland")
            .env("XDG_CURRENT_DESKTOP", &self.environment.desktop_name)
            .env("XDG_SESSION_DESKTOP", "jiuxiao")
            .env("JIUXIAO_OS", "1");
        Ok(command)
    }

    fn terminal_program(&self) -> Option<String> {
        if let Some(configured) = self.environment.terminal.as_deref() {
            if !configured.trim().is_empty() {
                return Some(configured.to_string());
            }
        }
        if let Ok(configured) = env::var("TERMINAL") {
            if !configured.trim().is_empty() {
                return Some(configured);
            }
        }
        let path = self.environment.path();
        TERMINAL_CANDIDATES
            .iter()
            .find(|candidate| find_executable(candidate, path.as_deref()).is_some())
            .map(|candidate| (*candidate).to_string())
    }

    /// Spawn an application and return immediately. Window lifecycle is
    /// observed through the compositor's Wayland state, not by assuming the
    /// child process equals a window.
    pub fn launch(&self, id: &str) -> Result<Child, RuntimeError> {
        let mut command = self.build_command(id)?;
        let program = command.get_program().to_string_lossy().into_owned();
        command.spawn().map_err(|source| RuntimeError::Spawn { program, source })
    }

    /// Spawn an application with extra arguments appended to its desktop
    /// entry command. Used to open Settings on a specific page.
    pub fn launch_with_args(&self, id: &str, args: &[&str]) -> Result<Child, RuntimeError> {
        let mut command = self.build_command(id)?;
        command.args(args);
        let program = command.get_program().to_string_lossy().into_owned();
        command.spawn().map_err(|source| RuntimeError::Spawn { program, source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn catalog_with(contents: &str) -> ApplicationCatalog {
        let dir = tempfile::tempdir().unwrap();
        // The tempdir must outlive catalog discovery; read the entry directly
        // into a catalog-shaped helper instead of keeping the path alive.
        let path = dir.path().join("demo.desktop");
        fs::write(&path, contents).unwrap();
        let entry = DesktopEntry::parse("demo.desktop", &path, contents).unwrap();
        ApplicationCatalog::from_entries_for_test(vec![entry])
    }

    #[test]
    fn builds_argv_and_wayland_environment() {
        let catalog = catalog_with(
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=demo --flag %U\n",
        );
        let runtime = ApplicationRuntime::new(
            catalog,
            RuntimeEnvironment {
                wayland_display: Some(OsString::from("wayland-test")),
                desktop_name: "JiuXiao".into(),
                terminal: None,
                path_env: Some(OsString::new()),
            },
        );
        let command = runtime.build_command("demo.desktop").unwrap();
        assert_eq!(command.get_program(), OsStr::new("demo"));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![OsStr::new("--flag")]
        );
        assert!(command.get_envs().any(|(key, value)| {
            key == OsStr::new("WAYLAND_DISPLAY") && value == Some(OsStr::new("wayland-test"))
        }));
        assert!(command.get_envs().any(|(key, value)| {
            key == OsStr::new("XDG_CURRENT_DESKTOP") && value == Some(OsStr::new("JiuXiao"))
        }));
    }

    #[test]
    fn terminal_entries_are_wrapped_without_a_shell() {
        let catalog = catalog_with(
            "[Desktop Entry]\nType=Application\nName=Demo Terminal\nExec=demo --flag\nTerminal=true\n",
        );
        let runtime = ApplicationRuntime::new(
            catalog,
            RuntimeEnvironment {
                wayland_display: None,
                desktop_name: "JiuXiao".into(),
                terminal: Some("xterm".into()),
                path_env: Some(OsString::new()),
            },
        );
        let command = runtime.build_command("demo.desktop").unwrap();
        assert_eq!(command.get_program(), OsStr::new("xterm"));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![OsStr::new("-e"), OsStr::new("demo"), OsStr::new("--flag")]
        );
    }

    #[test]
    fn missing_application_and_missing_terminal_are_explicit_errors() {
        let catalog = catalog_with(
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=demo\nTerminal=true\n",
        );
        let runtime = ApplicationRuntime::new(
            catalog,
            RuntimeEnvironment {
                wayland_display: None,
                desktop_name: "JiuXiao".into(),
                terminal: None,
                path_env: Some(OsString::new()),
            },
        );
        assert!(matches!(
            runtime.build_command("missing.desktop"),
            Err(RuntimeError::ApplicationNotFound(_))
        ));
        // Empty TERMINAL and an empty PATH cannot resolve a terminal unless
        // the host process exported TERMINAL. Only assert the error when the
        // host has not configured one.
        if env::var_os("TERMINAL").is_none() {
            assert!(matches!(
                runtime.build_command("demo.desktop"),
                Err(RuntimeError::TerminalUnavailable(_))
            ));
        }
    }
}
