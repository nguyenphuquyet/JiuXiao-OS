//! Input method support: the Wayland globals an IME needs, the candidate popup,
//! and the fcitx5 / IBus daemons.

use std::process::{Command, Stdio};

use jiuxiao_core::ime::{ImeConfig, ImeInputMethod, ImeShortcut};
use jiuxiao_ui::InputLayout;
use smithay::{
    delegate_input_method_manager, delegate_text_input_manager, delegate_virtual_keyboard_manager,
    desktop::{utils::bbox_from_surface_tree, PopupKind, PopupManager},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle},
    wayland::input_method::{InputMethodHandler, PopupSurface},
};
use tracing::warn;

use crate::state::JiuXiaoState;

const KEY_SPACE: u32 = 0x0020;
const KEY_Z: u32 = 0x007a;

fn installed(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Call once at startup, before any thread or client process exists.
pub fn set_environment() {
    let module = if installed("fcitx5") {
        "fcitx"
    } else if installed("ibus-daemon") {
        "ibus"
    } else {
        return;
    };
    std::env::set_var("GTK_IM_MODULE", module);
    std::env::set_var("QT_IM_MODULE", module);
    std::env::set_var("XMODIFIERS", format!("@im={module}"));
}

/// Translate the shared preference into the taskbar's three-state indicator.
pub fn layout_for(config: &ImeConfig) -> InputLayout {
    if !config.enabled {
        InputLayout::English
    } else {
        match config.input_method {
            ImeInputMethod::Telex => InputLayout::Telex,
            ImeInputMethod::Vni => InputLayout::Vni,
        }
    }
}

/// Match a configured chord against the modifiers reported by the keyboard.
pub fn shortcut_matches(
    shortcut: ImeShortcut,
    ctrl: bool,
    logo: bool,
    alt: bool,
    keysym: u32,
) -> bool {
    match shortcut {
        ImeShortcut::CtrlSpace => ctrl && !logo && !alt && keysym == KEY_SPACE,
        ImeShortcut::SuperSpace => logo && !ctrl && !alt && keysym == KEY_SPACE,
        ImeShortcut::AltZ => alt && !ctrl && !logo && keysym == KEY_Z,
    }
}

impl JiuXiaoState {
    pub fn start_input_method(&mut self) {
        let (program, args): (&str, &[&str]) = if installed("fcitx5") {
            ("fcitx5", &["-d"])
        } else if installed("ibus-daemon") {
            ("ibus-daemon", &["-dx"])
        } else {
            warn!("no input method installed (fcitx5 or ibus)");
            return;
        };
        if program == "fcitx5" {
            if let Err(error) = write_fcitx_config(&self.ime_config) {
                warn!(%error, "could not prepare the fcitx5 configuration");
            }
        }
        let spawned = Command::new(program)
            .args(args)
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .stdin(Stdio::null())
            .spawn();
        match spawned {
            Ok(child) => self.children.push(child),
            Err(error) => warn!(%error, program, "could not start the input method"),
        }
        // fcitx5 can take several seconds to publish its remote interface.
        // Reconcile the engine with the shared preference once it is ready.
        switch_engine(layout_for(&self.ime_config), self.ime_config.clone());
    }

    /// Put an IME popup under the text cursor, kept on screen.
    pub(crate) fn place_ime_popup(&self, popup: &PopupSurface) {
        let Some(parent) = popup.get_parent().map(|parent| parent.surface.clone()) else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| window.toplevel().is_some_and(|t| t.wl_surface() == &parent))
        else {
            return;
        };
        let origin = self.space.element_location(window).unwrap_or_default();
        let shift = window.geometry().loc;
        let cursor = popup.text_input_rectangle();
        let size = bbox_from_surface_tree(popup.wl_surface(), (0, 0)).size;
        let mut at = Point::<i32, Logical>::from((
            cursor.loc.x - shift.x,
            cursor.loc.y + cursor.size.h - shift.y,
        ));
        if let Some(screen) = self.output_geometry() {
            let right = screen.loc.x + screen.size.w - size.w;
            at.x = (origin.x + at.x).min(right).max(screen.loc.x) - origin.x;
            // No room below: show it above the line being typed.
            if origin.y + at.y + size.h > screen.loc.y + screen.size.h {
                at.y = cursor.loc.y - shift.y - size.h;
            }
            at.y = (origin.y + at.y).max(screen.loc.y) - origin.y;
        }
        popup.set_location(at);
    }
}

impl InputMethodHandler for JiuXiaoState {
    fn new_popup(&mut self, surface: PopupSurface) {
        self.place_ime_popup(&surface);
        if let Err(error) = self.popups.track_popup(PopupKind::from(surface)) {
            warn!(%error, "could not track the input method popup");
        }
    }

    fn popup_repositioned(&mut self, surface: PopupSurface) {
        self.place_ime_popup(&surface);
    }

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        if let Some(parent) = surface.get_parent().map(|parent| parent.surface.clone()) {
            let _ = PopupManager::dismiss_popup(&parent, &PopupKind::from(surface));
        }
    }

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        self.space
            .elements()
            .find(|window| window.toplevel().is_some_and(|t| t.wl_surface() == parent))
            .map(|window| window.geometry())
            .unwrap_or_default()
    }
}

delegate_text_input_manager!(JiuXiaoState);
delegate_input_method_manager!(JiuXiaoState);
delegate_virtual_keyboard_manager!(JiuXiaoState);

/// Ask the daemon to switch. Runs off the compositor thread because fcitx5 is
/// also our Wayland client and waiting on it here could deadlock. Returns
/// whether a daemon tool exists.
pub fn switch_engine(layout: InputLayout, config: ImeConfig) -> bool {
    let fcitx = installed("fcitx5-remote");
    if !fcitx && !installed("ibus") {
        return false;
    }
    std::thread::spawn(move || {
        let run = |program: &str, args: &[&str]| {
            if let Err(error) = Command::new(program).args(args).status() {
                warn!(%error, program, "input method switch failed");
            }
        };
        let vietnamese = layout != InputLayout::English;
        if !fcitx {
            return run("ibus", &["engine", if vietnamese { "Unikey" } else { "xkb:us::eng" }]);
        }
        let mut ready = false;
        for _ in 0..200 {
            if Command::new("fcitx5-remote")
                .arg("-n")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
            {
                ready = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !ready {
            warn!("fcitx5 did not become ready; the configured input method was not selected");
        }
        if let Err(error) = write_fcitx_config(&config) {
            warn!(%error, "could not save the fcitx5 input-method options");
        }
        run("fcitx5-remote", &["-r"]);
        run("fcitx5-remote", &["-s", if vietnamese { "unikey" } else { "keyboard-us" }]);
    });
    true
}

fn fcitx_dir() -> std::io::Result<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))
        .ok_or_else(|| std::io::Error::other("HOME is not set"))?;
    let dir = base.join("fcitx5");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn bool_text(value: bool) -> &'static str {
    if value {
        "True"
    } else {
        "False"
    }
}

fn replace_setting(lines: &mut Vec<String>, key: &str, value: &str) {
    let prefix = format!("{key}=");
    if let Some(line) = lines.iter_mut().find(|line| line.starts_with(&prefix)) {
        *line = format!("{key}={value}");
    } else {
        lines.push(format!("{key}={value}"));
    }
}

/// fcitx5 must share input state between windows; a new user also gets
/// English and Unikey in the input list.
fn write_fcitx_config(config: &ImeConfig) -> std::io::Result<()> {
    let dir = fcitx_dir()?;
    let profile = dir.join("profile");
    let default_im = if config.enabled { "unikey" } else { "keyboard-us" };
    if !profile.exists() {
        std::fs::write(
            profile,
            format!(
                "[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM={default_im}\n\n\
             [Groups/0/Items/0]\nName=keyboard-us\n\n[Groups/0/Items/1]\nName=unikey\n\n\
             [GroupOrder]\n0=Default\n"
            ),
        )?;
    } else {
        let old = std::fs::read_to_string(&profile)?;
        let mut lines: Vec<String> = old.lines().map(String::from).collect();
        replace_setting(&mut lines, "DefaultIM", default_im);
        std::fs::write(profile, lines.join("\n") + "\n")?;
    }

    let config_file = dir.join("config");
    let old = std::fs::read_to_string(&config_file).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.starts_with("ShareInputState=")).collect();
    let at = match lines.iter().position(|l| *l == "[Behavior]") {
        Some(index) => index + 1,
        None => {
            lines.push("[Behavior]");
            lines.len()
        }
    };
    lines.insert(at, "ShareInputState=All");
    std::fs::write(config_file, lines.join("\n") + "\n")?;

    let conf_dir = dir.join("conf");
    std::fs::create_dir_all(&conf_dir)?;
    let path = conf_dir.join("unikey.conf");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().map(String::from).collect();
    replace_setting(&mut lines, "InputMethod", config.input_method.fcitx_name());
    replace_setting(&mut lines, "ModernStyle", bool_text(config.tone_style.fcitx_modern()));
    replace_setting(
        &mut lines,
        "AutoNonVnRestore",
        bool_text(config.auto_restore_english),
    );
    replace_setting(&mut lines, "Macro", bool_text(config.shortcuts_enabled));
    std::fs::write(path, lines.join("\n") + "\n")?;

    let macro_dir = dir.join("unikey");
    std::fs::create_dir_all(&macro_dir)?;
    let mut macros = String::from("DO NOT DELETE THIS LINE*** version=1 ***\n");
    for (index, entry) in config.macro_table.iter().enumerate() {
        if index > 0 {
            macros.push('\n');
        }
        macros.push_str(&format!("{}:{}", entry.from, entry.to));
    }
    std::fs::write(macro_dir.join("macro"), macros)
}
