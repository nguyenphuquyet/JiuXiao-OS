//! Input method support: the Wayland globals an IME needs, the candidate popup,
//! and the fcitx5 / IBus daemons.

use std::process::{Command, Stdio};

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
            if let Err(error) = prepare_fcitx() {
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
pub fn switch_engine(layout: InputLayout) -> bool {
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
        if vietnamese {
            match set_unikey_method(if layout == InputLayout::Vni { "VNI" } else { "Telex" }) {
                Ok(()) => run("fcitx5-remote", &["-r"]),
                Err(error) => warn!(%error, "could not save the Unikey typing method"),
            }
        }
        run("fcitx5-remote", &["-s", if vietnamese { "unikey" } else { "keyboard-us" }]);
    });
    true
}

/// Change only the typing method, keeping the other Unikey options.
fn fcitx_dir() -> std::io::Result<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))
        .ok_or_else(|| std::io::Error::other("HOME is not set"))?;
    let dir = base.join("fcitx5");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The taskbar switch is global, so fcitx5 must share its state between
/// windows. A new user also gets English and Unikey in the input list.
fn prepare_fcitx() -> std::io::Result<()> {
    let dir = fcitx_dir()?;
    let profile = dir.join("profile");
    if !profile.exists() {
        std::fs::write(
            profile,
            "[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=unikey\n\n\
             [Groups/0/Items/0]\nName=keyboard-us\n\n[Groups/0/Items/1]\nName=unikey\n\n\
             [GroupOrder]\n0=Default\n",
        )?;
    }
    let config = dir.join("config");
    let old = std::fs::read_to_string(&config).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.starts_with("ShareInputState=")).collect();
    let at = match lines.iter().position(|l| *l == "[Behavior]") {
        Some(index) => index + 1,
        None => {
            lines.push("[Behavior]");
            lines.len()
        }
    };
    lines.insert(at, "ShareInputState=All");
    std::fs::write(config, lines.join("\n") + "\n")
}

fn set_unikey_method(method: &str) -> std::io::Result<()> {
    let dir = fcitx_dir()?.join("conf");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("unikey.conf");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines = vec![format!("InputMethod={method}")];
    lines.extend(old.lines().filter(|l| !l.starts_with("InputMethod=")).map(String::from));
    std::fs::write(path, lines.join("\n") + "\n")
}
