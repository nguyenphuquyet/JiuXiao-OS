//! Native Wayland client for the jiuxiao-ui Settings window.
mod live;
mod system;

use jiuxiao_protocols::placement_client::{
    jiuxiao_placement_manager_v1::JiuxiaoPlacementManagerV1 as PlacementManager,
    jiuxiao_placement_v1::{self, JiuxiaoPlacementV1 as Placement},
};
use jiuxiao_core::window_state::{fit, has_state, WindowMemory};
use jiuxiao_core::i18n::{set_language, tr, trf};
use jiuxiao_core::ime::{self, ImeConfig, ImeMacro};
use jiuxiao_gpu::WaylandGpu;
use std::{
    error::Error,
    io::Write,
    os::fd::{AsFd, AsRawFd},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

use jiuxiao_core::{account, config, config::DisplayConfig, default_config_path};
use jiuxiao_ui::{
    components::settings::{
        apply, apply_ime, render, ImeField, ImeMacroEditor, LiveRow, SettingsAction as Action,
        SettingsFrame, SettingsModel, SettingsPage, SubPage, WifiSecurity, SIDEBAR_WIDTH,
    },
    typography::Fonts,
};
use wayland_client::{
    delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::{
    wp::text_input::zv3::client::{zwp_text_input_manager_v3, zwp_text_input_v3},
    xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
};
use xkbcommon::xkb;

const APP_ID: &str = "org.jiuxiao.settings";
const DEFAULT_SIZE: (i32, i32) = (980, 680);
const MIN_SIZE: (i32, i32) = (720, 520);
const EDGE: f64 = 6.0;
const BTN_LEFT: u32 = 0x110;

fn is_ime_action(action: Action) -> bool {
    matches!(
        action,
        Action::ToggleImeEnabled
            | Action::SetImeInputMethod(_)
            | Action::SetImeToneStyle(_)
            | Action::ToggleImeAutoRestore
            | Action::SetImeShortcut(_)
            | Action::ToggleImeShortcuts
    )
}

/// Result of work too slow to run on the UI thread.
enum Done {
    Scanned(Result<Vec<(String, String)>, String>),
    Paired(Result<(), String>),
    Joined(Result<(), String>),
    Removed(Result<(), String>),
}

fn live_info(text: &str) -> LiveRow {
    LiveRow { label: text.to_string(), ..LiveRow::default() }
}

fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(byte, _)| byte)
}

fn insert_at(text: &mut String, cursor: &mut usize, insert: &str) {
    let byte = char_to_byte(text, *cursor);
    text.insert_str(byte, insert);
    *cursor += insert.chars().count();
}

fn delete_before(text: &mut String, cursor: &mut usize) {
    if *cursor == 0 {
        return;
    }
    let start = *cursor - 1;
    text.replace_range(char_to_byte(text, start)..char_to_byte(text, *cursor), "");
    *cursor = start;
}

fn delete_after(text: &mut String, cursor: &mut usize) {
    if *cursor >= text.chars().count() {
        return;
    }
    text.replace_range(char_to_byte(text, *cursor)..char_to_byte(text, *cursor + 1), "");
}

fn delete_before_bytes(text: &mut String, cursor: &mut usize, bytes: u32) {
    let mut start = *cursor;
    let mut removed = 0usize;
    while start > 0 && removed < bytes as usize {
        let ch = text.chars().nth(start - 1).unwrap_or(' ');
        start -= 1;
        removed += ch.len_utf8();
    }
    if start < *cursor {
        text.replace_range(char_to_byte(text, start)..char_to_byte(text, *cursor), "");
        *cursor = start;
    }
}

fn delete_after_bytes(text: &mut String, cursor: &mut usize, bytes: u32) {
    let mut end = *cursor;
    let count = text.chars().count();
    let mut removed = 0usize;
    while end < count && removed < bytes as usize {
        let ch = text.chars().nth(end).unwrap_or(' ');
        end += 1;
        removed += ch.len_utf8();
    }
    if end > *cursor {
        text.replace_range(char_to_byte(text, *cursor)..char_to_byte(text, end), "");
    }
}

fn move_cursor(text: &str, cursor: &mut usize, delta: i32) {
    let count = text.chars().count();
    *cursor = (*cursor as i32 + delta).clamp(0, count as i32) as usize;
}

#[derive(Default)]
struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    surface: Option<wl_surface::WlSurface>,
    toplevel: Option<xdg_toplevel::XdgToplevel>,
    model: SettingsModel,
    fonts: Option<Fonts>,
    frame: Option<SettingsFrame>,
    gpu: Option<WaylandGpu>,
    size: (i32, i32),
    /// Size to return to when a configure leaves the choice to the app.
    floating: (i32, i32),
    bounds: Option<(i32, i32)>,
    memory: WindowMemory,
    placement_manager: Option<PlacementManager>,
    pointer: (f64, f64),
    keyboard: Option<wl_keyboard::WlKeyboard>,
    text_input_manager: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3>,
    text_input: Option<zwp_text_input_v3::ZwpTextInputV3>,
    xkb_context: Option<xkb::Context>,
    xkb_keymap: Option<xkb::Keymap>,
    xkb_state: Option<xkb::State>,
    keyboard_focused: bool,
    text_input_enabled: bool,
    cursor_rect: Option<(i32, i32, i32, i32)>,
    text_input_cursor: Option<(i32, i32, i32, i32)>,
    configured: bool,
    dirty: bool,
    running: bool,
    job: Option<Receiver<Done>>,
    scan: Option<Receiver<[u64; 4]>>,
    large_scan: Option<Receiver<Vec<(String, u64)>>>,
    /// Previous resolution and when to restore it unless confirmed.
    revert: Option<(DisplayConfig, Instant)>,
}

impl State {
    fn reload(&mut self) {
        self.model.config = config::load_or_default(&default_config_path()).0;
        match ime::load_or_import_fcitx(&ime::config_path()) {
            Ok(ime) => self.model.ime = ime,
            Err(error) => {
                self.model.ime = ImeConfig::default();
                self.model.error = Some(trf("保存失败：{0}", &[&error]));
            }
        }
        self.apply_language();
        self.sync_text_input();
        self.dirty = true;
    }

    fn start(&mut self, status: &str, work: impl FnOnce() -> Done + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(work());
        });
        self.job = Some(receive);
        self.model.status = Some(status.into());
        self.model.busy = true;
        self.dirty = true;
    }

    fn scan_bluetooth(&mut self) {
        if self.job.is_none() {
            self.model.found_devices.clear();
        }
        self.start(tr("正在搜索…"), || Done::Scanned(live::scan_bluetooth()));
    }

    fn pair_device(&mut self, index: usize) {
        let Some((mac, _)) = self.model.found_devices.get(index).cloned() else { return };
        self.start(tr("正在配对…"), move || Done::Paired(live::pair_bluetooth(&mac)));
    }

    fn connect_hidden(&mut self) {
        let form = &self.model.account;
        let (ssid, security) = (form.hidden_ssid.clone(), form.hidden_security);
        let password = form.hidden_password.clone();
        if ssid.is_empty() || (security != WifiSecurity::Open && password.chars().count() < 8) {
            self.model.status = Some(tr("请输入网络名称和至少 8 位密码").into());
            return;
        }
        self.start(tr("正在连接…"), move || {
            Done::Joined(live::connect_hidden(&ssid, security.key_mgmt(), &password))
        });
    }

    fn uninstall(&mut self, index: usize) {
        let Some(app) = self.model.apps.get(index) else { return };
        let (removal, path) = (app.removal.clone(), app.path.clone());
        if self.job.is_some() || (removal.needs_password() && self.model.account.remove_password.is_empty()) {
            return;
        }
        let password = std::mem::take(&mut self.model.account.remove_password);
        self.clear_ime_focus();
        self.start(tr("正在卸载…"), move || Done::Removed(live::uninstall(&removal, &path, &password)));
    }

    /// Forget typed passwords and messages when moving between pages.
    fn reset_forms(&mut self) {
        let form = &mut self.model.account;
        form.old.clear();
        form.new.clear();
        form.confirm.clear();
        form.remove_password.clear();
        form.message.clear();
        self.model.confirm_remove = false;
    }

    /// Collect finished background work and run the resolution countdown.
    fn tick(&mut self) {
        if let Some(usage) = self.scan.as_ref().and_then(|scan| scan.try_recv().ok()) {
            self.scan = None;
            self.model.usage = Some(usage);
            self.dirty = true;
        }
        if let Some(items) = self.large_scan.as_ref().and_then(|scan| scan.try_recv().ok()) {
            self.large_scan = None;
            self.model.large = Some(items);
            self.dirty = true;
        }
        if let Some(job) = &self.job {
            let done = match job.try_recv() {
                Ok(done) => Some(done),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.model.busy = false;
                    self.dirty = true;
                    None
                }
            };
            if let Some(done) = done {
                self.job = None;
                self.model.busy = false;
                self.dirty = true;
                let failed = |e: String| trf("保存失败：{0}", &[&e]);
                self.model.status = match done {
                    Done::Scanned(Ok(found)) => {
                        let status = found.is_empty().then(|| tr("未发现新设备").into());
                        self.model.found_devices = found;
                        status
                    }
                    Done::Paired(Ok(())) => {
                        self.model.found_devices.clear();
                        self.refresh_live();
                        Some(tr("配对成功").into())
                    }
                    Done::Joined(Ok(())) => {
                        self.model.account.hidden_password.clear();
                        self.refresh_live();
                        Some(tr("已连接").into())
                    }
                    Done::Removed(Ok(())) => {
                        self.model.confirm_remove = false;
                        if matches!(self.model.sub, Some(SubPage::App(_))) {
                            self.model.sub = None;
                            self.model.scroll = 0.0;
                        }
                        self.refresh_page();
                        None
                    }
                    Done::Removed(Err(e)) => Some(trf("卸载失败：{0}", &[&e])),
                    Done::Scanned(Err(e)) | Done::Paired(Err(e)) | Done::Joined(Err(e)) => Some(failed(e)),
                };
            }
        }
        if let Some((_, deadline)) = self.revert {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.revert_resolution();
            } else {
                let seconds = left.as_secs() + 1;
                self.dirty |= self.model.revert_seconds != Some(seconds);
                self.model.revert_seconds = Some(seconds);
            }
        }
    }

    fn set_resolution(&mut self, width: u32, height: u32) {
        self.reload();
        // A second change before confirming still returns to the confirmed mode.
        let previous = self.revert.map_or(self.model.config.display, |(old, _)| old);
        if self.model.config.display == (DisplayConfig { width, height }) {
            return;
        }
        self.change(Action::SetResolution(width, height));
        if self.model.error.is_none() {
            self.revert = Some((previous, Instant::now() + Duration::from_secs(15)));
            self.model.revert_seconds = Some(15);
            self.model.scroll = 0.0;
        }
    }

    fn keep_resolution(&mut self) {
        self.revert = None;
        self.model.revert_seconds = None;
        self.dirty = true;
    }

    fn revert_resolution(&mut self) {
        if let Some((old, _)) = self.revert {
            self.change(Action::SetResolution(old.width, old.height));
        }
        self.keep_resolution();
    }

    fn refresh_account(&mut self) {
        let form = &mut self.model.account;
        form.info = account::load();
        form.name = form.info.display_name.clone();
        form.avatar = jiuxiao_ui::load_png(&account::avatar_path());
        form.candidates = account::avatar_candidates();
    }

    fn account_action(&mut self, action: Action) {
        let form = &mut self.model.account;
        let result = match action {
            Action::SaveDisplayName => account::set_display_name(&form.name),
            Action::SetAvatarFromPath => {
                let path = match form.path.trim().strip_prefix("~/") {
                    Some(rest) => std::path::Path::new(&form.info.home).join(rest),
                    None => form.path.trim().into(),
                };
                account::set_avatar(&path)
            }
            Action::UseAvatar(i) => match form.candidates.get(i) {
                Some(path) => account::set_avatar(path),
                None => return,
            },
            Action::RemoveAvatar => account::remove_avatar(),
            Action::ChangePassword => {
                if form.new.is_empty() || form.new != form.confirm {
                    form.message = tr("两次输入的新密码不一致或为空").into();
                    return;
                }
                let result = account::change_password(&form.old, &form.new);
                form.old.clear();
                form.new.clear();
                form.confirm.clear();
                result
            }
            _ => return,
        };
        form.message = match result {
            Ok(()) => tr("已保存").into(),
            Err(error) => trf("保存失败：{0}", &[&error]),
        };
        self.clear_ime_focus();
        self.refresh_account();
    }

    /// Load what only the open page needs.
    fn refresh_page(&mut self) {
        if self.model.page == SettingsPage::Apps {
            self.model.apps = live::apps();
        }
        if self.model.page == SettingsPage::Storage && self.scan.is_none() {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = send.send(system::usage());
            });
            self.scan = Some(receive);
        }
    }

    fn refresh_live(&mut self) {
        self.model.live = live::cards(self.model.page);
    }

    fn live_action(&mut self, index: usize) {
        let Some(row) = self.model.live.iter().flatten().nth(index).cloned() else { return };
        // nmcli --ask reads the Wi-Fi password from stdin, keeping it out of `ps`.
        let input = format!("{}\n", self.model.account.wifi);
        let result = live::run(&row.cmd, &input);
        if row.cmd.first().is_some_and(|c| c == "checkupdates") {
            // checkupdates exits with 2 and no message when nothing is pending.
            let found = match result {
                Ok(list) => list.lines().map(|l| live_info(l)).collect(),
                Err(error) if error.is_empty() => vec![live_info(tr("已是最新版本"))],
                Err(error) => vec![live_info(&error)],
            };
            self.model.live.truncate(1);
            self.model.live.push(found);
            return;
        }
        self.model.account.wifi.clear();
        self.refresh_live();
        self.model.error = result.err().map(|e| trf("保存失败：{0}", &[&e]));
    }

    fn apply_static_ip(&mut self) {
        let form = &self.model.account;
        let device = self.model.live.first().and_then(|card| card.first()).map(|row| row.label.clone());
        let Some(device) = device else { return };
        let script = "c=$(nmcli -g GENERAL.CONNECTION device show \"$1\") && nmcli connection modify \"$c\" ipv4.method manual ipv4.addresses \"$2\" ipv4.gateway \"$3\" && nmcli connection up \"$c\"";
        let cmd: Vec<String> = ["sh", "-c", script, "sh", &device, form.ip.trim(), form.gateway.trim()]
            .iter().map(|s| s.to_string()).collect();
        let result = live::run(&cmd, "");
        self.refresh_live();
        self.model.error = result.err().map(|e| trf("保存失败：{0}", &[&e]));
    }

    fn apply_language(&mut self) {
        if set_language(self.model.config.appearance.language) {
            if let Some(toplevel) = &self.toplevel {
                toplevel.set_title(tr("设置").into());
            }
        }
    }

    fn change(&mut self, action: Action) {
        // Start from the file so edits made by the shell are not overwritten.
        self.reload();
        if apply(action, &mut self.model.config) {
            self.apply_language();
            self.model.error = config::save_atomic(&default_config_path(), &self.model.config)
                .err()
                .map(|e| trf("保存失败：{0}", &[&e]));
        } else if apply_ime(action, &mut self.model.ime) {
            self.save_ime();
        }
    }

    fn change_ime(&mut self, action: Action) {
        self.reload();
        if apply_ime(action, &mut self.model.ime) {
            self.save_ime();
        }
    }

    fn save_ime(&mut self) {
        match ime::save_atomic(&ime::config_path(), &self.model.ime) {
            Ok(()) => {
                self.model.error = None;
                ime::notify_changed();
            }
            Err(error) => {
                self.model.error = Some(trf("保存失败：{0}", &[&error]));
            }
        }
        self.sync_text_input();
    }

    fn sync_text_input(&mut self) {
        let Some(text_input) = &self.text_input else {
            return;
        };
        let should_enable = self.keyboard_focused
            && self.model.ime.enabled
            && !self.model.ime_focus.is_password();
        let mut commit = false;
        if should_enable != self.text_input_enabled {
            if should_enable {
                text_input.enable();
            } else {
                text_input.disable();
            }
            self.text_input_enabled = should_enable;
            commit = true;
        }
        if should_enable {
            if let Some(rect) = self.cursor_rect {
                if self.text_input_cursor != Some(rect) {
                    text_input.set_cursor_rectangle(rect.0, rect.1, rect.2.max(1), rect.3.max(1));
                    self.text_input_cursor = Some(rect);
                    commit = true;
                }
            }
        } else {
            self.text_input_cursor = None;
        }
        if commit {
            text_input.commit();
        }
    }

    fn focus_field(&mut self, field: ImeField) {
        if matches!(field, ImeField::MacroFrom | ImeField::MacroTo)
            && self.model.ime_editor.is_none()
        {
            return;
        }
        self.model.ime_focus = field;
        if field == ImeField::Search {
            self.model.side_scroll = 0.0;
        }
        self.model.ime_preedit.clear();
        if let Some(text) = self.model.account.field_mut(field) {
            self.model.ime_macro_cursor = text.chars().count();
        }
        match field {
            ImeField::Test => {
                self.model.ime_test_cursor = self.model.ime_test.chars().count();
            }
            ImeField::MacroFrom => {
                if let Some(editor) = &self.model.ime_editor {
                    self.model.ime_macro_cursor = editor.from.chars().count();
                }
            }
            ImeField::MacroTo => {
                if let Some(editor) = &self.model.ime_editor {
                    self.model.ime_macro_cursor = editor.to.chars().count();
                }
            }
            _ => {}
        }
        self.sync_text_input();
        self.dirty = true;
    }

    fn clear_ime_focus(&mut self) {
        self.model.ime_focus = ImeField::None;
        self.model.ime_preedit.clear();
        self.sync_text_input();
        self.dirty = true;
    }

    fn save_ime_macro(&mut self) {
        self.reload();
        let Some(editor) = self.model.ime_editor.clone() else {
            return;
        };
        let entry = ImeMacro {
            from: editor.from.trim().to_string(),
            to: editor.to.trim().to_string(),
        };
        let mut ime = self.model.ime.clone();
        if let Some(index) = editor.index {
            let Some(existing) = ime.macro_table.get_mut(index) else {
                self.model.error = Some(tr("缩写词无效").into());
                return;
            };
            *existing = entry;
        } else {
            if ime
                .macro_table
                .iter()
                .any(|item| item.from.eq_ignore_ascii_case(&entry.from))
            {
                self.model.error = Some(tr("该缩写词已存在").into());
                return;
            }
            ime.macro_table.push(entry);
        }
        if let Err(error) = ime.validate() {
            self.model.error = Some(format!("{}: {error}", tr("缩写词无效")));
            return;
        }
        self.model.ime = ime;
        self.model.ime_editor = None;
        self.model.ime_focus = ImeField::None;
        self.model.ime_preedit.clear();
        self.save_ime();
        self.dirty = true;
    }

    fn insert_ime_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let focus = self.model.ime_focus;
        if let Some(value) = self.model.account.field_mut(focus) {
            insert_at(value, &mut self.model.ime_macro_cursor, text);
            self.model.ime_preedit.clear();
            self.dirty = true;
            return;
        }
        match self.model.ime_focus {
            ImeField::Test => insert_at(
                &mut self.model.ime_test,
                &mut self.model.ime_test_cursor,
                text,
            ),
            ImeField::MacroFrom => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    insert_at(&mut editor.from, &mut cursor, text);
                }
                self.model.ime_macro_cursor = cursor;
            }
            ImeField::MacroTo => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    insert_at(&mut editor.to, &mut cursor, text);
                }
                self.model.ime_macro_cursor = cursor;
            }
            _ => return,
        }
        self.model.ime_preedit.clear();
        self.dirty = true;
    }

    fn ime_backspace(&mut self) {
        let focus = self.model.ime_focus;
        if let Some(text) = self.model.account.field_mut(focus) {
            let cursor = &mut self.model.ime_macro_cursor;
            delete_before(text, cursor);
            self.dirty = true;
            return;
        }
        match self.model.ime_focus {
            ImeField::Test => {
                delete_before(&mut self.model.ime_test, &mut self.model.ime_test_cursor)
            }
            ImeField::MacroFrom => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_before(&mut editor.from, &mut cursor);
                }
                self.model.ime_macro_cursor = cursor;
            }
            ImeField::MacroTo => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_before(&mut editor.to, &mut cursor);
                }
                self.model.ime_macro_cursor = cursor;
            }
            _ => {}
        }
        self.model.ime_preedit.clear();
        self.dirty = true;
    }

    fn ime_delete(&mut self) {
        let focus = self.model.ime_focus;
        if let Some(text) = self.model.account.field_mut(focus) {
            let cursor = &mut self.model.ime_macro_cursor;
            delete_after(text, cursor);
            self.dirty = true;
            return;
        }
        match self.model.ime_focus {
            ImeField::Test => {
                delete_after(&mut self.model.ime_test, &mut self.model.ime_test_cursor)
            }
            ImeField::MacroFrom => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_after(&mut editor.from, &mut cursor);
                }
                self.model.ime_macro_cursor = cursor;
            }
            ImeField::MacroTo => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_after(&mut editor.to, &mut cursor);
                }
                self.model.ime_macro_cursor = cursor;
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn ime_move(&mut self, delta: i32) {
        let focus = self.model.ime_focus;
        if let Some(text) = self.model.account.field_mut(focus) {
            let cursor = &mut self.model.ime_macro_cursor;
            move_cursor(text, cursor, delta);
            self.dirty = true;
            return;
        }
        match self.model.ime_focus {
            ImeField::Test => {
                move_cursor(&self.model.ime_test, &mut self.model.ime_test_cursor, delta)
            }
            ImeField::MacroFrom => {
                if let Some(editor) = &self.model.ime_editor {
                    move_cursor(&editor.from, &mut self.model.ime_macro_cursor, delta);
                }
            }
            ImeField::MacroTo => {
                if let Some(editor) = &self.model.ime_editor {
                    move_cursor(&editor.to, &mut self.model.ime_macro_cursor, delta);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn ime_home_end(&mut self, end: bool) {
        let focus = self.model.ime_focus;
        if let Some(text) = self.model.account.field_mut(focus) {
            let cursor = &mut self.model.ime_macro_cursor;
            *cursor = if end { text.chars().count() } else { 0 };
            self.dirty = true;
            return;
        }
        let field_len = match self.model.ime_focus {
            ImeField::Test => self.model.ime_test.chars().count(),
            ImeField::MacroFrom => self
                .model
                .ime_editor
                .as_ref()
                .map_or(0, |editor| editor.from.chars().count()),
            ImeField::MacroTo => self
                .model
                .ime_editor
                .as_ref()
                .map_or(0, |editor| editor.to.chars().count()),
            _ => return,
        };
        let position = if end { field_len } else { 0 };
        match self.model.ime_focus {
            ImeField::Test => self.model.ime_test_cursor = position,
            ImeField::MacroFrom | ImeField::MacroTo => {
                self.model.ime_macro_cursor = position
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn delete_surrounding(&mut self, before: u32, after: u32) {
        let focus = self.model.ime_focus;
        if let Some(text) = self.model.account.field_mut(focus) {
            let cursor = &mut self.model.ime_macro_cursor;
            delete_before_bytes(text, cursor, before);
            delete_after_bytes(text, cursor, after);
            self.dirty = true;
            return;
        }
        match self.model.ime_focus {
            ImeField::Test => {
                delete_before_bytes(&mut self.model.ime_test, &mut self.model.ime_test_cursor, before);
                delete_after_bytes(&mut self.model.ime_test, &mut self.model.ime_test_cursor, after);
            }
            ImeField::MacroFrom => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_before_bytes(&mut editor.from, &mut cursor, before);
                    delete_after_bytes(&mut editor.from, &mut cursor, after);
                }
                self.model.ime_macro_cursor = cursor;
            }
            ImeField::MacroTo => {
                let mut cursor = self.model.ime_macro_cursor;
                if let Some(editor) = self.model.ime_editor.as_mut() {
                    delete_before_bytes(&mut editor.to, &mut cursor, before);
                    delete_after_bytes(&mut editor.to, &mut cursor, after);
                }
                self.model.ime_macro_cursor = cursor;
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn handle_raw_key(&mut self, key: u32) {
        let Some(state) = self.xkb_state.as_ref() else {
            return;
        };
        let keycode = xkb::Keycode::new(key + 8);
        let keysym = state.key_get_one_sym(keycode);
        match keysym.raw() {
            xkb::keysyms::KEY_BackSpace => self.ime_backspace(),
            xkb::keysyms::KEY_Delete => self.ime_delete(),
            xkb::keysyms::KEY_Left => self.ime_move(-1),
            xkb::keysyms::KEY_Right => self.ime_move(1),
            xkb::keysyms::KEY_Home => self.ime_home_end(false),
            xkb::keysyms::KEY_End => self.ime_home_end(true),
            xkb::keysyms::KEY_Escape => {
                if self.model.ime_editor.is_some() {
                    self.model.ime_editor = None;
                }
                self.clear_ime_focus();
            }
            xkb::keysyms::KEY_Return | xkb::keysyms::KEY_KP_Enter => {
                if self.model.ime_editor.is_some() {
                    self.save_ime_macro();
                } else if matches!(self.model.ime_focus, ImeField::HiddenSsid | ImeField::HiddenPassword) {
                    self.connect_hidden();
                    self.dirty = true;
                } else if matches!(
                    self.model.ime_focus,
                    ImeField::OldPassword | ImeField::NewPassword | ImeField::ConfirmPassword
                ) {
                    self.account_action(Action::ChangePassword);
                } else if self.model.ime_focus == ImeField::RemovePassword {
                    if let Some(SubPage::App(index)) = self.model.sub {
                        self.uninstall(index);
                    }
                } else if self.model.ime_focus == ImeField::DisplayName {
                    self.account_action(Action::SaveDisplayName);
                }
            }
            _ => {
                if !self.text_input_enabled {
                    let text = state.key_get_utf8(keycode);
                    if !text.is_empty() && !text.chars().any(char::is_control) {
                        self.insert_ime_text(&text);
                    }
                }
            }
        }
    }

    fn edge(&self) -> Option<xdg_toplevel::ResizeEdge> {
        use xdg_toplevel::ResizeEdge as E;
        if self.model.maximized {
            return None;
        }
        let (x, y) = self.pointer;
        let (l, r) = (x < EDGE, x > self.size.0 as f64 - EDGE);
        let (t, b) = (y < EDGE, y > self.size.1 as f64 - EDGE);
        Some(match (l, r, t, b) {
            (true, _, true, _) => E::TopLeft,
            (_, true, true, _) => E::TopRight,
            (true, _, _, true) => E::BottomLeft,
            (_, true, _, true) => E::BottomRight,
            (true, ..) => E::Left,
            (_, true, ..) => E::Right,
            (_, _, true, _) => E::Top,
            (_, _, _, true) => E::Bottom,
            _ => return None,
        })
    }

    fn click(&mut self, serial: u32) {
        let (Some(toplevel), Some(seat)) = (self.toplevel.clone(), self.seat.clone()) else {
            return;
        };
        if let Some(edge) = self.edge() {
            toplevel.resize(&seat, serial, edge);
            return;
        }
        let (x, y) = (self.pointer.0 as f32, self.pointer.1 as f32);
        self.dirty = true;
        // Any click closes an open drop-down list.
        let open_menu = self.model.menu.take();
        match self.frame.as_ref().and_then(|f| f.hit_test(x, y)) {
            Some(Action::ToggleMenu(label)) => {
                self.model.menu = (open_menu != Some(label)).then_some(label);
                self.clear_ime_focus();
            }
            Some(Action::Close) => self.running = false,
            Some(Action::Minimize) => toplevel.set_minimized(),
            Some(Action::Maximize) if self.model.maximized => toplevel.unset_maximized(),
            Some(Action::Maximize) => toplevel.set_maximized(),
            Some(Action::Drag) => toplevel._move(&seat, serial),
            Some(Action::Select(page)) => {
                self.model.page = page;
                self.model.error = None;
                self.model.sub = None;
                self.model.ime_editor = None;
                self.model.scroll = 0.0;
                self.model.status = None;
                // Never keep typed passwords around after leaving the page.
                self.model.account = Default::default();
                self.model.confirm_remove = false;
                self.refresh_account();
                self.refresh_live();
                self.refresh_page();
                self.model.system = system::gather(self.model.system.resolution);
                self.reload();
                self.clear_ime_focus();
            }
            Some(Action::Open(sub)) => {
                self.reset_forms();
                self.model.sub = Some(sub);
                self.model.scroll = 0.0;
                self.clear_ime_focus();
                if self.job.is_none() {
                    self.model.status = None;
                }
                if sub == SubPage::LargeItems && self.large_scan.is_none() {
                    // Rescan on every visit; files may have changed.
                    self.model.large = None;
                    let (send, receive) = mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = send.send(system::large_items());
                    });
                    self.large_scan = Some(receive);
                }
                if sub == SubPage::PairBluetooth {
                    self.scan_bluetooth();
                }
            }
            Some(Action::Back) => {
                self.reset_forms();
                self.model.sub = None;
                self.model.ime_editor = None;
                self.model.scroll = 0.0;
                self.clear_ime_focus();
            }
            Some(Action::AddImeMacro) => {
                self.reload();
                self.model.ime_editor = Some(ImeMacroEditor::default());
                self.focus_field(ImeField::MacroFrom);
            }
            Some(Action::EditImeMacro(index)) => {
                self.reload();
                if let Some(entry) = self.model.ime.macro_table.get(index).cloned() {
                    self.model.ime_editor = Some(ImeMacroEditor {
                        from: entry.from,
                        to: entry.to,
                        index: Some(index),
                    });
                    self.focus_field(ImeField::MacroFrom);
                }
            }
            Some(Action::SaveImeMacro) => self.save_ime_macro(),
            Some(Action::CancelImeMacro) => {
                self.model.ime_editor = None;
                self.clear_ime_focus();
            }
            Some(Action::FocusImeField(field)) => self.focus_field(field),
            Some(action @ Action::DeleteImeMacro(_)) => {
                self.model.ime_editor = None;
                self.clear_ime_focus();
                self.change_ime(action);
            }
            Some(action) if is_ime_action(action) => {
                self.change_ime(action);
            }
            Some(action @ (Action::AdjustVolume(_) | Action::ToggleMute)) => {
                system::set_volume(action);
                self.model.system.volume = system::volume();
            }
            Some(
                action @ (Action::SaveDisplayName | Action::SetAvatarFromPath | Action::UseAvatar(_)
                | Action::RemoveAvatar | Action::ChangePassword),
            ) => self.account_action(action),
            Some(Action::Live(index)) => self.live_action(index),
            Some(Action::ApplyStaticIp) => self.apply_static_ip(),
            Some(Action::SetResolution(width, height)) => self.set_resolution(width, height),
            Some(Action::KeepResolution) => self.keep_resolution(),
            Some(Action::RevertResolution) => self.revert_resolution(),
            Some(Action::SetWifiSecurity(security)) => {
                self.model.account.hidden_security = security;
                self.clear_ime_focus();
            }
            Some(Action::ConnectHiddenWifi) => self.connect_hidden(),
            Some(Action::SetVolume(percent)) => {
                system::set_volume(Action::SetVolume(percent));
                self.model.system.volume = system::volume();
            }
            Some(Action::AskRemove) => {
                self.model.confirm_remove = true;
                self.model.status = None;
            }
            Some(Action::CancelRemove) => {
                self.reset_forms();
                self.clear_ime_focus();
            }
            Some(Action::ConfirmRemove(index)) => self.uninstall(index),
            Some(Action::LaunchItem(index)) => {
                if let Some(app) = self.model.apps.get(index) {
                    let cmd = ["sh", "-c", "gio launch \"$1\" >/dev/null 2>&1 &", "sh", &app.path].map(String::from);
                    self.model.error = live::run(&cmd, "").err();
                }
            }
            Some(Action::ScanBluetooth) => self.scan_bluetooth(),
            Some(Action::PairDevice(index)) => self.pair_device(index),
            Some(action) => self.change(action),
            None => {}
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>, connection: &Connection) -> Result<(), Box<dyn Error>> {
        let (w, h) = self.size;
        let fonts = self.fonts.get_or_insert_with(Fonts::new);
        let mut frame = render(&self.model, w, h, fonts).ok_or("could not render")?;
        self.cursor_rect = frame.text_cursor_rect;
        self.sync_text_input();
        if self.gpu.is_none() {
            if let Some(surface) = &self.surface {
                let display = connection.display().id().as_ptr() as *mut std::ffi::c_void;
                match WaylandGpu::new(display, surface.id(), w, h) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => eprintln!(
                        "jiuxiao-settings: GPU presentation unavailable ({error}); using wl_shm"
                    ),
                }
            }
        }
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
            if gpu.present(&mut frame.pixmap) {
                self.model.scroll = self.model.scroll.min(frame.max_scroll);
                self.frame = Some(frame);
                return Ok(());
            }
        }
        // RGBA to the BGRA byte order wl_shm ARGB8888 expects.
        let pixels: Vec<u8> = frame
            .pixmap
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let mut file = tempfile::tempfile()?;
        file.write_all(&pixels)?;
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else {
            return Err("missing wl_shm or surface".into());
        };
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        self.model.scroll = self.model.scroll.min(frame.max_scroll);
        self.frame = Some(frame);
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
                "jiuxiao_placement_manager_v1" => s.placement_manager = Some(r.bind(name, 1, qh, ())),
                "xdg_wm_base" => s.wm_base = Some(r.bind(name, version.min(4), qh, ())),
                "wl_seat" => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                "zwp_text_input_manager_v3" => {
                    s.text_input_manager = Some(r.bind(name, version.min(1), qh, ()));
                }
                "wl_output" => {
                    // A replaced monitor brings its own list.
                    s.model.modes.clear();
                    r.bind::<wl_output::WlOutput, _, _>(name, version.min(2), qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(s: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Geometry { model, .. } = &e {
            s.model.nested = model.starts_with("Winit");
        }
        if let wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. } = e {
            let modes = &mut s.model.modes;
            if !modes.contains(&(width, height)) {
                modes.push((width, height));
                modes.sort_by_key(|&(w, h)| std::cmp::Reverse((w * h, w)));
            }
            if flags.contains(wl_output::Mode::Current) {
                s.model.system.resolution = Some((width, height));
                s.dirty = true;
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(s: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                s.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_pointer::Event as E;
        match e {
            E::Enter { surface_x, surface_y, .. } => {
                s.pointer = (surface_x, surface_y);
                s.reload();
            }
            E::Motion { surface_x, surface_y, .. } => {
                s.pointer = (surface_x, surface_y);
                let hover = s.frame.as_ref().and_then(|f| f.hit_test(surface_x as f32, surface_y as f32));
                s.dirty |= hover != s.model.hover;
                s.model.hover = hover;
            }
            E::Leave { .. } => {
                s.model.hover = None;
                s.dirty = true;
            }
            E::Button { serial, button: BTN_LEFT, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                s.click(serial);
                s.dirty = true;
            }
            E::Axis { axis: WEnum::Value(wl_pointer::Axis::VerticalScroll), value, .. } => {
                if s.pointer.0 < f64::from(SIDEBAR_WIDTH) {
                    let max = s.frame.as_ref().map_or(0.0, |f| f.side_max_scroll);
                    s.model.side_scroll = (s.model.side_scroll + value as f32 * 3.0).clamp(0.0, max);
                    s.dirty = true;
                    return;
                }
                let max = s.frame.as_ref().map_or(0.0, |f| f.max_scroll);
                s.model.scroll = (s.model.scroll + value as f32 * 3.0).clamp(0.0, max);
                s.dirty = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event as E;
        match e {
            E::Keymap { format, fd, size } => {
                if let (WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), Some(context)) =
                    (format, s.xkb_context.as_ref())
                {
                    let keymap = unsafe {
                        xkb::Keymap::new_from_fd(
                            context,
                            fd,
                            size as usize,
                            xkb::KEYMAP_FORMAT_TEXT_V1,
                            xkb::KEYMAP_COMPILE_NO_FLAGS,
                        )
                    };
                    if let Ok(Some(keymap)) = keymap {
                        s.xkb_state = Some(xkb::State::new(&keymap));
                        s.xkb_keymap = Some(keymap);
                    }
                }
            }
            E::Enter { .. } => {
                s.keyboard_focused = true;
                s.sync_text_input();
                s.dirty = true;
            }
            E::Leave { .. } => {
                s.keyboard_focused = false;
                s.model.ime_preedit.clear();
                s.sync_text_input();
                s.dirty = true;
            }
            E::Key { key, state, .. } => {
                if state == WEnum::Value(wl_keyboard::KeyState::Pressed) {
                    s.handle_raw_key(key);
                }
            }
            E::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(state) = s.xkb_state.as_mut() {
                    state.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_text_input_v3::ZwpTextInputV3,
        e: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event as E;
        match e {
            E::CommitString { text } => {
                if let Some(text) = text {
                    s.insert_ime_text(&text);
                }
            }
            E::PreeditString { text, .. } => {
                s.model.ime_preedit = text.unwrap_or_default();
                s.dirty = true;
            }
            E::DeleteSurroundingText { before_length, after_length } => {
                s.delete_surrounding(before_length, after_length);
            }
            E::Leave { .. } => {
                s.model.ime_preedit.clear();
                s.dirty = true;
            }
            E::Done { .. } => s.dirty = true,
            _ => {}
        }
    }
}

impl Dispatch<Placement, ()> for State {
    fn event(s: &mut Self, _: &Placement, event: jiuxiao_placement_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let jiuxiao_placement_v1::Event::Position { x, y } = event {
            s.memory.record_position(x, y);
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(_: &mut Self, base: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(s: &mut Self, surface: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            surface.ack_configure(serial);
            s.configured = true;
            s.dirty = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(s: &mut Self, _: &xdg_toplevel::XdgToplevel, e: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            xdg_toplevel::Event::Configure { width, height, states } => {
                let maximized = xdg_toplevel::State::Maximized as u32;
                s.model.maximized = has_state(&states, maximized);
                s.size = if width > 0 && height > 0 { (width, height) } else { fit(s.floating, MIN_SIZE, s.bounds) };
                if !s.model.maximized {
                    s.floating = s.size;
                }
                let resizing = has_state(&states, xdg_toplevel::State::Resizing as u32);
                s.memory.record(s.size, s.model.maximized, resizing);
            }
            xdg_toplevel::Event::ConfigureBounds { width, height } => s.bounds = Some((width, height)),
            xdg_toplevel::Event::Close => s.running = false,
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(_: &mut Self, buffer: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            buffer.destroy();
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let memory = WindowMemory::load(APP_ID);
    let size = memory.size().unwrap_or(DEFAULT_SIZE);
    let mut state = State { size, floating: size, memory, running: true, ..State::default() };
    state.xkb_context = Some(xkb::Context::new(xkb::CONTEXT_NO_FLAGS));
    state.model.system = system::gather(None);
    state.reload();
    state.refresh_account();
    state.refresh_live();
    queue.roundtrip(&mut state)?;
    state.text_input = match (state.text_input_manager.as_ref(), state.seat.as_ref()) {
        (Some(manager), Some(seat)) => Some(manager.get_text_input(seat, &qh, ())),
        _ => None,
    };

    // `--page sound` or the deep link `jiuxiao-settings://sound`.
    let page = args
        .iter()
        .position(|arg| arg == "--page")
        .and_then(|i| args.get(i + 1).map(String::as_str))
        .or_else(|| args.iter().find_map(|a| a.strip_prefix("jiuxiao-settings://")))
        .map(|p| p.trim_end_matches('/').to_ascii_lowercase());
    if let Some(page) = page {
        if page == "keyboard" {
            state.model.page = SettingsPage::Language;
            state.model.sub = Some(SubPage::Keyboard);
        } else if let Some(found) = SettingsPage::ALL.into_iter().find(|p| format!("{p:?}").to_ascii_lowercase() == page) {
            state.model.page = found;
            state.model.sub = None;
        }
    }

    let surface = state.compositor.as_ref().ok_or("no wl_compositor")?.create_surface(&qh, ());
    let xdg = state.wm_base.as_ref().ok_or("no xdg_wm_base")?.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_title(tr("设置").into());
    toplevel.set_app_id(APP_ID.into());
    toplevel.set_min_size(MIN_SIZE.0, MIN_SIZE.1);
    // Without the protocol (another compositor) only size and state return.
    if let Some(manager) = &state.placement_manager {
        let placement = manager.get_placement(&toplevel, &qh, ());
        if let Some((x, y)) = state.memory.position() {
            placement.restore(x, y);
        }
    }
    if state.memory.maximized() {
        toplevel.set_maximized();
    }
    surface.commit();
    state.surface = Some(surface);
    state.toplevel = Some(toplevel);
    state.sync_text_input();

    while state.running {
        if state.job.is_none() && state.scan.is_none() && state.large_scan.is_none() && state.revert.is_none() {
            queue.blocking_dispatch(&mut state)?;
        } else {
            // Wake regularly for background results and the countdown.
            queue.dispatch_pending(&mut state)?;
            // A full outgoing buffer is transient backpressure; retry next
            // turn instead of treating WouldBlock as a fatal error.
            match connection.flush() {
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                result => result?,
            }
            if let Some(guard) = queue.prepare_read() {
                let mut fd = libc::pollfd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd that lives across the call.
                if unsafe { libc::poll(&mut fd, 1, 200) } > 0 {
                    guard.read()?;
                }
            }
            queue.dispatch_pending(&mut state)?;
            state.tick();
        }
        if state.configured && state.dirty {
            state.dirty = false;
            state.draw(&qh, &connection)?;
        }
    }
    // Closing the window without confirming restores the old resolution.
    if state.revert.is_some() {
        state.revert_resolution();
    }
    Ok(())
}
delegate_noop!(State: ignore PlacementManager);
