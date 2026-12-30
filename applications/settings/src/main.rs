//! Native Wayland client for the jiuxiao-ui Settings window.
mod system;

use jiuxiao_core::i18n::{set_language, tr, trf};
use jiuxiao_core::ime::{self, ImeConfig, ImeMacro};
use std::{error::Error, io::Write, os::fd::AsFd};

use jiuxiao_core::{account, config, default_config_path};
use jiuxiao_ui::{
    components::settings::{
        apply, apply_ime, render, ImeField, ImeMacroEditor, SettingsAction as Action,
        SettingsFrame, SettingsModel, SettingsPage, SubPage,
    },
    typography::Fonts,
};
use wayland_client::{
    delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols::{
    wp::text_input::zv3::client::{zwp_text_input_manager_v3, zwp_text_input_v3},
    xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
};
use xkbcommon::xkb;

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
    size: (i32, i32),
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
                } else if self.model.ime_focus.is_password() {
                    self.account_action(Action::ChangePassword);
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
        match self.frame.as_ref().and_then(|f| f.hit_test(x, y)) {
            Some(Action::Close) => self.running = false,
            Some(Action::Minimize) => toplevel.set_minimized(),
            Some(Action::Maximize) if self.model.maximized => toplevel.unset_maximized(),
            Some(Action::Maximize) => toplevel.set_maximized(),
            Some(Action::Drag) => toplevel._move(&seat, serial),
            Some(Action::Select(page)) => {
                self.model.page = page;
                self.model.sub = None;
                self.model.ime_editor = None;
                self.model.scroll = 0.0;
                // Never keep typed passwords around after leaving the page.
                self.model.account = Default::default();
                self.refresh_account();
                self.model.system = system::gather(self.model.system.resolution);
                self.reload();
                self.clear_ime_focus();
            }
            Some(Action::Open(sub)) => {
                self.model.sub = Some(sub);
                self.model.scroll = 0.0;
                self.clear_ime_focus();
            }
            Some(Action::Back) => {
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
            Some(action) => self.change(action),
            None => {}
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) -> Result<(), Box<dyn Error>> {
        let (w, h) = self.size;
        let fonts = self.fonts.get_or_insert_with(Fonts::new);
        let frame = render(&self.model, w, h, fonts).ok_or("could not render")?;
        self.cursor_rect = frame.text_cursor_rect;
        self.sync_text_input();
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
                "xdg_wm_base" => s.wm_base = Some(r.bind(name, 1, qh, ())),
                "wl_seat" => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                "zwp_text_input_manager_v3" => {
                    s.text_input_manager = Some(r.bind(name, version.min(1), qh, ()));
                }
                "wl_output" => {
                    r.bind::<wl_output::WlOutput, _, _>(name, version.min(2), qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(s: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. } = e {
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
                s.model.maximized = states.chunks_exact(4).any(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) == maximized);
                s.size = if width > 0 && height > 0 { (width, height) } else { DEFAULT_SIZE };
            }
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
    let mut state = State { size: DEFAULT_SIZE, running: true, ..State::default() };
    state.xkb_context = Some(xkb::Context::new(xkb::CONTEXT_NO_FLAGS));
    state.model.system = system::gather(None);
    state.reload();
    state.refresh_account();
    queue.roundtrip(&mut state)?;
    state.text_input = match (state.text_input_manager.as_ref(), state.seat.as_ref()) {
        (Some(manager), Some(seat)) => Some(manager.get_text_input(seat, &qh, ())),
        _ => None,
    };

    if let Some(position) = args.iter().position(|arg| arg == "--page") {
        match args.get(position + 1).map(String::as_str) {
            Some("keyboard") => {
                state.model.page = SettingsPage::General;
                state.model.sub = Some(SubPage::Keyboard);
            }
            Some("general") => {
                state.model.page = SettingsPage::General;
                state.model.sub = None;
            }
            _ => {}
        }
    }

    let surface = state.compositor.as_ref().ok_or("no wl_compositor")?.create_surface(&qh, ());
    let xdg = state.wm_base.as_ref().ok_or("no xdg_wm_base")?.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_title(tr("设置").into());
    toplevel.set_app_id("org.jiuxiao.settings".into());
    toplevel.set_min_size(MIN_SIZE.0, MIN_SIZE.1);
    surface.commit();
    state.surface = Some(surface);
    state.toplevel = Some(toplevel);
    state.sync_text_input();

    while state.running {
        queue.blocking_dispatch(&mut state)?;
        if state.configured && state.dirty {
            state.dirty = false;
            state.draw(&qh)?;
        }
    }
    Ok(())
}
