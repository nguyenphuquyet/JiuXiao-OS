//! The Settings window: account and category sidebar on the left, a title and
//! rounded cards on the right. Flat surfaces only (no drop shadows).
//!
//! This module is pure: it paints a pixmap and reports hit regions. The
//! `jiuxiao-settings` client owns Wayland, persistence and system probing.

use jiuxiao_core::i18n::{current as current_language, tr, trf, Language};
use jiuxiao_core::config::{JiuXiaoConfig, TaskbarPosition, ThemeMode};
use jiuxiao_core::ime::{ImeConfig, ImeInputMethod, ImeShortcut, ImeToneStyle};
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

use crate::window::tokens::{
    WINDOW_CONTROL_HEIGHT, WINDOW_CONTROL_RIGHT_INSET, WINDOW_CONTROL_TOP, WINDOW_CONTROL_WIDTH,
};
use crate::{
    controls::paint,
    symbols::{self, Symbol},
    themes::{parse_hex, rgba, with_alpha},
    typography::{FontWeight, Fonts, TextAlign},
};

use super::shell::GRADIENT_WALLPAPER;

pub const ACCENTS: [&str; 6] = [
    "#3B82F6", "#7C5CFF", "#EC486C", "#F97316", "#16A34A", "#0D9488",
];
const TEXT_SCALES: [(u32, &str); 4] = [(90, "小"), (100, "标准"), (115, "大"), (130, "特大")];
pub const SIDEBAR_WIDTH: i32 = 252;
const HEADER_HEIGHT: i32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    General,
    Wlan,
    Network,
    Display,
    Sound,
    Notifications,
    Desktop,
    Storage,
    Battery,
    Language,
    Accessibility,
    #[default]
    About,
    /// Opened from the account card, not the category list.
    Account,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 12] = [
        Self::About,
        Self::General,
        Self::Wlan,
        Self::Network,
        Self::Display,
        Self::Sound,
        Self::Notifications,
        Self::Desktop,
        Self::Storage,
        Self::Battery,
        Self::Language,
        Self::Accessibility,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Account => tr("本地账户"),
            Self::About => tr("关于本机"),
            Self::General => tr("通用设置"),
            Self::Wlan => "WLAN",
            Self::Network => tr("网络"),
            Self::Display => tr("显示和亮度"),
            Self::Sound => tr("声音"),
            Self::Notifications => tr("通知"),
            Self::Desktop => tr("桌面和任务栏"),
            Self::Storage => tr("存储"),
            Self::Battery => tr("电源和电池"),
            Self::Language => tr("语言"),
            Self::Accessibility => tr("辅助功能"),
        }
    }

    fn badge(self) -> (Symbol, [u8; 3]) {
        match self {
            Self::Account => (Symbol::User, [20, 96, 246]),
            Self::About => (Symbol::Info, [95, 108, 130]),
            Self::General => (Symbol::Settings, [95, 108, 130]),
            Self::Wlan => (Symbol::Wifi, [20, 96, 246]),
            Self::Network => (Symbol::Hotspot, [45, 190, 96]),
            Self::Display => (Symbol::SunFill, [45, 190, 96]),
            Self::Sound => (Symbol::Speaker, [120, 86, 240]),
            Self::Notifications => (Symbol::Bell, [120, 86, 240]),
            Self::Desktop => (Symbol::Desktop, [20, 96, 246]),
            Self::Storage => (Symbol::Drive, [45, 190, 96]),
            Self::Battery => (Symbol::Battery, [88, 184, 80]),
            Self::Language => (Symbol::Keyboard, [20, 96, 246]),
            Self::Accessibility => (Symbol::User, [20, 96, 246]),
        }
    }
}

/// Second-level screen inside a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubPage {
    Theme,
    TextSize,
    Wallpaper,
    Taskbar,
    AppGrid,
    Reset,
    Keyboard,
    /// Index into [`SystemInfo::interfaces`].
    Interface(usize),
}

impl SubPage {
    fn title(self) -> &'static str {
        match self {
            Self::Theme => tr("外观模式"),
            Self::TextSize => tr("字体大小"),
            Self::Wallpaper => tr("壁纸"),
            Self::Taskbar => tr("任务栏"),
            Self::AppGrid => tr("应用网格"),
            Self::Reset => tr("恢复默认设置"),
            Self::Keyboard => tr("键盘"),
            Self::Interface(_) => tr("网络详情"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImeField {
    #[default]
    None,
    Test,
    MacroFrom,
    MacroTo,
    DisplayName,
    AvatarPath,
    OldPassword,
    NewPassword,
    ConfirmPassword,
}

impl ImeField {
    pub fn is_password(self) -> bool {
        matches!(self, Self::OldPassword | Self::NewPassword | Self::ConfirmPassword)
    }
}

#[derive(Debug, Clone, Default)]
pub struct AccountForm {
    pub info: jiuxiao_core::account::Account,
    pub avatar: Option<Pixmap>,
    pub candidates: Vec<std::path::PathBuf>,
    pub name: String,
    pub path: String,
    pub old: String,
    pub new: String,
    pub confirm: String,
    pub message: String,
}

impl AccountForm {
    pub fn field_mut(&mut self, field: ImeField) -> Option<&mut String> {
        match field {
            ImeField::DisplayName => Some(&mut self.name),
            ImeField::AvatarPath => Some(&mut self.path),
            ImeField::OldPassword => Some(&mut self.old),
            ImeField::NewPassword => Some(&mut self.new),
            ImeField::ConfirmPassword => Some(&mut self.confirm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImeMacroEditor {
    pub from: String,
    pub to: String,
    /// `Some(index)` when editing an existing row, `None` for a new row.
    pub index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    Open(SubPage),
    SaveDisplayName,
    SetAvatarFromPath,
    UseAvatar(usize),
    RemoveAvatar,
    ChangePassword,
    Back,
    ToggleAutoHide,
    ToggleReduceMotion,
    AdjustOpacity(i32),
    ResetDefaults,
    /// Handled by the client, not stored in the configuration.
    AdjustVolume(i32),
    ToggleMute,
    Select(SettingsPage),
    SetTheme(ThemeMode),
    SetLanguage(Language),
    /// Text scale in percent.
    SetTextScale(u32),
    SetAccent(usize),
    SetGradientWallpaper(bool),
    SetTaskbarPosition(TaskbarPosition),
    ToggleSearch,
    ToggleDoNotDisturb,
    ToggleImeEnabled,
    SetImeInputMethod(ImeInputMethod),
    SetImeToneStyle(ImeToneStyle),
    ToggleImeAutoRestore,
    SetImeShortcut(ImeShortcut),
    ToggleImeShortcuts,
    DeleteImeMacro(usize),
    AddImeMacro,
    EditImeMacro(usize),
    SaveImeMacro,
    CancelImeMacro,
    FocusImeField(ImeField),
    AdjustIconSize(i32),
    AdjustColumns(i32),
    AdjustRows(i32),
    Minimize,
    Maximize,
    Close,
    /// Empty header space: drag to move the window.
    Drag,
}

/// Apply a preference to the configuration. Returns whether it changed.
pub fn apply(action: SettingsAction, config: &mut JiuXiaoConfig) -> bool {
    let before = config.clone();
    match action {
        SettingsAction::ToggleAutoHide => config.taskbar.auto_hide = !config.taskbar.auto_hide,
        SettingsAction::ToggleReduceMotion => {
            config.appearance.reduce_motion = !config.appearance.reduce_motion
        }
        SettingsAction::AdjustOpacity(step) => {
            let percent = (config.taskbar.opacity * 100.0).round() as i32 + step * 5;
            config.taskbar.opacity = percent.clamp(35, 100) as f32 / 100.0;
        }
        SettingsAction::ResetDefaults => {
            // Pinned apps and language are the user's content, not preferences to wipe.
            let pinned = std::mem::take(&mut config.taskbar.pinned);
            let language = config.appearance.language;
            *config = JiuXiaoConfig::default();
            config.taskbar.pinned = pinned;
            config.appearance.language = language;
        }
        SettingsAction::SetTheme(theme) => config.appearance.theme = theme,
        SettingsAction::SetLanguage(language) => config.appearance.language = language,
        SettingsAction::SetTextScale(percent) => {
            config.appearance.text_scale = (percent as f32 / 100.0).clamp(0.75, 2.0)
        }
        SettingsAction::SetAccent(index) => {
            if let Some(accent) = ACCENTS.get(index) {
                config.appearance.accent = (*accent).into();
            }
        }
        SettingsAction::SetGradientWallpaper(gradient) => {
            config.appearance.wallpaper = if gradient {
                GRADIENT_WALLPAPER.into()
            } else {
                String::new()
            }
        }
        SettingsAction::SetTaskbarPosition(position) => config.taskbar.position = position,
        SettingsAction::ToggleSearch => config.taskbar.show_search = !config.taskbar.show_search,
        SettingsAction::ToggleDoNotDisturb => {
            config.notifications.do_not_disturb = !config.notifications.do_not_disturb
        }
        SettingsAction::AdjustIconSize(step) => {
            config.taskbar.icon_size = (config.taskbar.icon_size + step * 4).clamp(28, 48)
        }
        SettingsAction::AdjustColumns(step) => {
            config.launcher.columns =
                (config.launcher.columns as i32 + step).clamp(4, 10) as usize
        }
        SettingsAction::AdjustRows(step) => {
            config.launcher.rows = (config.launcher.rows as i32 + step).clamp(3, 8) as usize
        }
        _ => {}
    }
    *config != before
}

/// Apply a shared IME preference. The caller persists the JSON and notifies
/// the compositor; this function only owns the pure state transition.
pub fn apply_ime(action: SettingsAction, ime: &mut ImeConfig) -> bool {
    let before = ime.clone();
    match action {
        SettingsAction::ToggleImeEnabled => ime.enabled = !ime.enabled,
        SettingsAction::SetImeInputMethod(method) => ime.input_method = method,
        SettingsAction::SetImeToneStyle(style) => ime.tone_style = style,
        SettingsAction::ToggleImeAutoRestore => {
            ime.auto_restore_english = !ime.auto_restore_english
        }
        SettingsAction::SetImeShortcut(shortcut) => ime.shortcut = shortcut,
        SettingsAction::ToggleImeShortcuts => ime.shortcuts_enabled = !ime.shortcuts_enabled,
        SettingsAction::DeleteImeMacro(index) => {
            if index < ime.macro_table.len() {
                ime.macro_table.remove(index);
            }
        }
        _ => {}
    }
    *ime != before
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInterface {
    pub name: String,
    pub wireless: bool,
    pub up: bool,
    pub mac: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryInfo {
    pub name: String,
    pub percent: Option<u8>,
    pub charging: bool,
}

/// Facts read from the host. `None` or empty means "not available".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemInfo {
    pub device_name: String,
    pub user_name: String,
    pub os_name: Option<String>,
    pub kernel: Option<String>,
    pub processor: Option<String>,
    pub memory_bytes: Option<u64>,
    /// Free and total bytes of the root filesystem.
    pub storage: Option<(u64, u64)>,
    pub resolution: Option<(i32, i32)>,
    pub interfaces: Vec<NetworkInterface>,
    pub batteries: Vec<BatteryInfo>,
    /// Output volume in percent and mute state.
    pub volume: Option<(u32, bool)>,
}

pub fn format_bytes(bytes: u64) -> String {
    let gib = bytes as f64 / (1u64 << 30) as f64;
    if gib >= 100.0 {
        format!("{gib:.0} GB")
    } else {
        format!("{gib:.2} GB")
    }
}

#[derive(Debug, Clone, Default)]
pub struct SettingsModel {
    pub page: SettingsPage,
    pub sub: Option<SubPage>,
    pub config: JiuXiaoConfig,
    pub ime: ImeConfig,
    pub ime_editor: Option<ImeMacroEditor>,
    pub ime_focus: ImeField,
    pub ime_test: String,
    pub ime_test_cursor: usize,
    pub ime_macro_cursor: usize,
    pub ime_preedit: String,
    pub system: SystemInfo,
    pub account: AccountForm,
    /// Content scroll offset in pixels.
    pub scroll: f32,
    pub hover: Option<SettingsAction>,
    pub maximized: bool,
    /// Shown under the cards, e.g. when saving failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsHit {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub action: SettingsAction,
}

pub struct SettingsFrame {
    pub pixmap: Pixmap,
    pub hits: Vec<SettingsHit>,
    /// Largest useful value for [`SettingsModel::scroll`].
    pub max_scroll: f32,
    /// Window-space rectangle of the focused IME field, for candidate popups.
    pub text_cursor_rect: Option<(i32, i32, i32, i32)>,
}

impl SettingsFrame {
    /// Later regions are drawn on top, so they win.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<SettingsAction> {
        self.hits
            .iter()
            .rev()
            .find(|hit| {
                x >= hit.x as f32
                    && y >= hit.y as f32
                    && x < (hit.x + hit.width) as f32
                    && y < (hit.y + hit.height) as f32
            })
            .map(|hit| hit.action)
    }
}

enum Row {
    Info(&'static str, String),
    Note(String),
    Toggle(&'static str, bool, SettingsAction),
    Choice(&'static str, Vec<(&'static str, bool, SettingsAction)>),
    Accents(usize),
    Stepper(&'static str, String, SettingsAction, SettingsAction),
    /// Opens a sub-page: label, current value.
    Link(String, String, SubPage),
    Button(&'static str, SettingsAction),
    Pick(String, SettingsAction),
    Macro { index: usize, from: String, to: String },
    TextField {
        label: &'static str,
        value: String,
        placeholder: &'static str,
        field: ImeField,
        focused: bool,
        cursor: usize,
    },
    ImeTestBox {
        text: String,
        preedit: String,
        focused: bool,
        cursor: usize,
    },
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Self::Choice(..) => 92.0,
            Self::Accents(_) => 92.0,
            Self::TextField { .. } => 76.0,
            Self::ImeTestBox { .. } => 112.0,
            Self::Macro { .. } => 50.0,
            _ => 48.0,
        }
    }
}

fn cards(model: &SettingsModel) -> Vec<Vec<Row>> {
    use SettingsAction as A;
    let config = &model.config;
    let system = &model.system;
    let unknown = || tr("不可用").to_string();
    match model.page {
        SettingsPage::Account => {
            let a = &model.account;
            let field = |label, value: &str, field: ImeField| Row::TextField {
                label,
                value: if field.is_password() { "•".repeat(value.chars().count()) } else { value.into() },
                placeholder: "",
                field,
                focused: model.ime_focus == field,
                cursor: model.ime_macro_cursor,
            };
            let mut avatar = vec![field(tr("图片路径"), &a.path, ImeField::AvatarPath),
                Row::Button(tr("使用此图片"), A::SetAvatarFromPath)];
            for (i, path) in a.candidates.iter().enumerate() {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                avatar.push(Row::Pick(name, A::UseAvatar(i)));
            }
            if a.avatar.is_some() {
                avatar.push(Row::Button(tr("移除头像"), A::RemoveAvatar));
            }
            let mut cards = vec![
                vec![
                    Row::Info(tr("用户名"), a.info.user.clone()),
                    Row::Info(tr("账户类型"), if a.info.admin { tr("管理员") } else { tr("标准用户") }.into()),
                    Row::Info("UID", a.info.uid.clone()),
                    Row::Info(tr("主目录"), a.info.home.clone()),
                    Row::Info("Shell", a.info.shell.clone()),
                ],
                vec![field(tr("显示名称"), &a.name, ImeField::DisplayName), Row::Button(tr("保存"), A::SaveDisplayName)],
                avatar,
                vec![
                    field(tr("当前密码"), &a.old, ImeField::OldPassword),
                    field(tr("新密码"), &a.new, ImeField::NewPassword),
                    field(tr("确认新密码"), &a.confirm, ImeField::ConfirmPassword),
                    Row::Button(tr("修改密码"), A::ChangePassword),
                ],
            ];
            if !a.message.is_empty() {
                cards.insert(0, vec![Row::Note(a.message.clone())]);
            }
            cards
        }
        SettingsPage::General => vec![vec![
            Row::Link(
                tr("键盘").into(),
                model.ime.input_method.label().into(),
                SubPage::Keyboard,
            ),
        ]],
        SettingsPage::About => vec![
            vec![Row::Info(tr("设备名称"), system.device_name.clone())],
            vec![
                Row::Info(tr("操作系统"), system.os_name.clone().unwrap_or_else(unknown)),
                Row::Info(tr("内核版本"), system.kernel.clone().unwrap_or_else(unknown)),
                Row::Info(tr("桌面版本"), option_env!("CARGO_PKG_VERSION").unwrap_or("dev").to_string()),
                Row::Info(tr("处理器"), system.processor.clone().unwrap_or_else(unknown)),
            ],
            vec![
                Row::Info(
                    tr("运行内存"),
                    system.memory_bytes.map(format_bytes).unwrap_or_else(unknown),
                ),
                Row::Info(
                    tr("存储"),
                    system.storage.map_or_else(unknown, |(free, total)| {
                        trf("可用 {0} / 共 {1}", &[&format_bytes(free), &format_bytes(total)])
                    }),
                ),
                Row::Info(
                    tr("屏幕分辨率"),
                    system
                        .resolution
                        .map_or_else(unknown, |(w, h)| format!("{w} × {h}")),
                ),
            ],
        ],
        SettingsPage::Wlan | SettingsPage::Network => {
            let wireless = model.page == SettingsPage::Wlan;
            let mut rows: Vec<Row> = system
                .interfaces
                .iter()
                .enumerate()
                .filter(|(_, item)| item.wireless == wireless)
                .map(|(index, item)| {
                    let state = if item.up { tr("已连接") } else { tr("未连接") };
                    Row::Link(item.name.clone(), state.into(), SubPage::Interface(index))
                })
                .collect();
            if rows.is_empty() {
                rows.push(Row::Note(tr("未检测到网络设备").into()));
            }
            vec![rows, vec![Row::Note(tr("暂不支持在此配置网络").into())]]
        }
        SettingsPage::Display => vec![vec![
            link(SubPage::Theme, match config.appearance.theme {
                ThemeMode::Dark => tr("深色"),
                // An unset theme renders light.
                ThemeMode::Light | ThemeMode::System => tr("浅色"),
            }.into()),
            link(SubPage::TextSize, format!("{}%", (config.appearance.text_scale * 100.0).round())),
            link(SubPage::Wallpaper, if config.appearance.wallpaper == GRADIENT_WALLPAPER {
                tr("渐变色").into()
            } else {
                tr("默认图片").into()
            }),
        ]],
        SettingsPage::Sound => vec![match system.volume {
            Some((percent, muted)) => vec![
                Row::Stepper(tr("音量"), format!("{percent}%"), A::AdjustVolume(-1), A::AdjustVolume(1)),
                Row::Toggle(tr("静音"), muted, A::ToggleMute),
            ],
            None => vec![Row::Note(tr("声音服务暂不可用").into())],
        }],
        SettingsPage::Notifications => vec![vec![Row::Toggle(
            tr("勿扰模式"),
            config.notifications.do_not_disturb,
            A::ToggleDoNotDisturb,
        )]],
        SettingsPage::Desktop => vec![vec![
            link(SubPage::Taskbar, String::new()),
            link(SubPage::AppGrid, format!("{} × {}", config.launcher.columns, config.launcher.rows)),
        ]],
        SettingsPage::Accessibility => vec![vec![Row::Toggle(
            tr("减少动态效果"),
            config.appearance.reduce_motion,
            A::ToggleReduceMotion,
        )]],
        SettingsPage::Storage => vec![match system.storage {
            Some((free, total)) => vec![
                Row::Info(tr("总容量"), format_bytes(total)),
                Row::Info(tr("已用空间"), format_bytes(total.saturating_sub(free))),
                Row::Info(tr("可用空间"), format_bytes(free)),
            ],
            None => vec![Row::Note(tr("无法读取存储信息").into())],
        }],
        SettingsPage::Battery => vec![if system.batteries.is_empty() {
            vec![Row::Note(tr("未检测到电池").into())]
        } else {
            system
                .batteries
                .iter()
                .map(|battery| {
                    let level = battery
                        .percent
                        .map_or_else(unknown, |value| format!("{value}%"));
                    let state = if battery.charging { tr("充电中") } else { "" };
                    Row::Note(format!("{}    {level}  {state}", battery.name))
                })
                .collect()
        }],
        SettingsPage::Language => vec![vec![Row::Choice(
            tr("界面语言"),
            Language::ALL
                .into_iter()
                .filter(|&language| language != Language::System)
                .map(|language| {
                    // An unset language shows the one actually in use.
                    let active = current_language() == language;
                    (language.label(), active, A::SetLanguage(language))
                })
                .collect(),
        )]],
    }
}

fn link(sub: SubPage, value: String) -> Row {
    Row::Link(sub.title().into(), value, sub)
}

fn split_at_char(text: &str, index: usize) -> (&str, &str) {
    let byte = text
        .char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte);
    text.split_at(byte)
}

fn sub_cards(model: &SettingsModel, sub: SubPage) -> Vec<Vec<Row>> {
    use SettingsAction as A;
    let config = &model.config;
    match sub {
        SubPage::Theme => {
            let accent = ACCENTS
                .iter()
                .position(|item| item.eq_ignore_ascii_case(&config.appearance.accent))
                .unwrap_or(ACCENTS.len());
            let dark = config.dark_mode(false);
            let options = [("浅色", false, ThemeMode::Light), ("深色", true, ThemeMode::Dark)]
                .map(|(label, is_dark, mode)| (tr(label), dark == is_dark, A::SetTheme(mode)));
            vec![vec![Row::Choice(tr("外观模式"), options.to_vec())], vec![Row::Accents(accent)]]
        }
        SubPage::TextSize => {
            let percent = (config.appearance.text_scale * 100.0).round() as u32;
            let options = TEXT_SCALES.map(|(value, label)| (tr(label), percent == value, A::SetTextScale(value)));
            vec![vec![Row::Choice(tr("字体大小"), options.to_vec())]]
        }
        SubPage::Wallpaper => {
            let gradient = config.appearance.wallpaper == GRADIENT_WALLPAPER;
            vec![vec![Row::Choice(tr("壁纸"), vec![
                (tr("默认图片"), !gradient, A::SetGradientWallpaper(false)),
                (tr("渐变色"), gradient, A::SetGradientWallpaper(true)),
            ])]]
        }
        SubPage::Taskbar => {
            let position = config.taskbar.position;
            let options = [("底部", TaskbarPosition::Bottom), ("顶部", TaskbarPosition::Top)]
                .map(|(label, p)| (tr(label), position == p, A::SetTaskbarPosition(p)));
            vec![
                vec![Row::Choice(tr("任务栏位置"), options.to_vec())],
                vec![
                    Row::Toggle(tr("自动隐藏"), config.taskbar.auto_hide, A::ToggleAutoHide),
                    Row::Toggle(tr("显示搜索"), config.taskbar.show_search, A::ToggleSearch),
                    Row::Stepper(tr("图标大小"), config.taskbar.icon_size.to_string(), A::AdjustIconSize(-1), A::AdjustIconSize(1)),
                    Row::Stepper(tr("不透明度"), format!("{:.0}%", config.taskbar.opacity * 100.0), A::AdjustOpacity(-1), A::AdjustOpacity(1)),
                ],
            ]
        }
        SubPage::AppGrid => vec![vec![
            Row::Stepper(tr("应用列表列数"), config.launcher.columns.to_string(), A::AdjustColumns(-1), A::AdjustColumns(1)),
            Row::Stepper(tr("应用列表行数"), config.launcher.rows.to_string(), A::AdjustRows(-1), A::AdjustRows(1)),
        ]],
        SubPage::Reset => vec![vec![
            Row::Note(tr("固定的应用和语言会保留").into()),
            Row::Button(tr("恢复默认设置"), A::ResetDefaults),
        ]],
        SubPage::Keyboard => {
            let ime = &model.ime;
            let method = [ImeInputMethod::Telex, ImeInputMethod::Vni]
                .map(|method| (method.label(), ime.input_method == method, A::SetImeInputMethod(method)))
                .to_vec();
            let tone = [
                (ImeToneStyle::Modern, tr("现代")),
                (ImeToneStyle::Traditional, tr("传统")),
            ]
            .map(|(style, label)| (label, ime.tone_style == style, A::SetImeToneStyle(style)))
            .to_vec();
            let shortcuts = ImeShortcut::ALL
                .into_iter()
                .map(|shortcut| {
                    (
                        shortcut.label(),
                        ime.shortcut == shortcut,
                        A::SetImeShortcut(shortcut),
                    )
                })
                .collect();
            let mut cards = vec![
                vec![
                    Row::Toggle(tr("启用输入法"), ime.enabled, A::ToggleImeEnabled),
                    Row::Choice(tr("输入方式"), method),
                ],
                vec![
                    Row::Choice(tr("声调样式"), tone),
                    Row::Toggle(
                        tr("自动恢复英文"),
                        ime.auto_restore_english,
                        A::ToggleImeAutoRestore,
                    ),
                    Row::Choice(tr("切换快捷键"), shortcuts),
                    Row::Toggle(tr("启用缩写替换"), ime.shortcuts_enabled, A::ToggleImeShortcuts),
                ],
            ];
            let mut macros: Vec<Row> = ime
                .macro_table
                .iter()
                .enumerate()
                .map(|(index, entry)| Row::Macro {
                    index,
                    from: entry.from.clone(),
                    to: entry.to.clone(),
                })
                .collect();
            if macros.is_empty() {
                macros.push(Row::Note(tr("暂无缩写词").into()));
            }
            macros.push(Row::Button(tr("添加缩写词"), A::AddImeMacro));
            cards.push(macros);
            if let Some(editor) = &model.ime_editor {
                cards.push(vec![
                    Row::TextField {
                        label: tr("缩写"),
                        value: editor.from.clone(),
                        placeholder: "vn",
                        field: ImeField::MacroFrom,
                        focused: model.ime_focus == ImeField::MacroFrom,
                        cursor: model.ime_macro_cursor,
                    },
                    Row::TextField {
                        label: tr("替换为"),
                        value: editor.to.clone(),
                        placeholder: "Việt Nam",
                        field: ImeField::MacroTo,
                        focused: model.ime_focus == ImeField::MacroTo,
                        cursor: model.ime_macro_cursor,
                    },
                    Row::Button(tr("保存"), A::SaveImeMacro),
                    Row::Button(tr("取消"), A::CancelImeMacro),
                ]);
            }
            cards.push(vec![
                Row::ImeTestBox {
                    text: model.ime_test.clone(),
                    preedit: model.ime_preedit.clone(),
                    focused: model.ime_focus == ImeField::Test,
                    cursor: model.ime_test_cursor,
                },
                Row::Note(tr("在此输入文字以测试当前输入法设置").into()),
            ]);
            cards
        }
        SubPage::Interface(index) => vec![match model.system.interfaces.get(index) {
            Some(item) => vec![
                Row::Info(tr("设备名称"), item.name.clone()),
                Row::Info(tr("状态"), if item.up { tr("已连接") } else { tr("未连接") }.into()),
                Row::Info(tr("MAC 地址"), item.mac.clone().unwrap_or_else(|| tr("不可用").into())),
            ],
            None => vec![Row::Note(tr("未检测到网络设备").into())],
        }],
    }
}

struct Theme {
    window: Color,
    card: Color,
    selected: Color,
    hover: Color,
    text: Color,
    muted: Color,
    line: Color,
    control: Color,
    raised: Color,
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            window: rgba([24, 25, 29], 255),
            card: rgba([38, 40, 46], 255),
            selected: rgba([52, 58, 74], 255),
            hover: rgba([255, 255, 255], 14),
            text: rgba([240, 242, 247], 255),
            muted: rgba([150, 156, 170], 255),
            line: rgba([255, 255, 255], 20),
            control: rgba([255, 255, 255], 22),
            raised: rgba([86, 90, 102], 255),
        }
    } else {
        Theme {
            window: rgba([241, 243, 245], 255),
            card: rgba([255, 255, 255], 255),
            selected: rgba([219, 228, 245], 255),
            hover: rgba([0, 0, 0], 12),
            text: rgba([24, 28, 36], 255),
            muted: rgba([118, 124, 136], 255),
            line: rgba([0, 0, 0], 18),
            control: rgba([0, 0, 0], 16),
            raised: rgba([255, 255, 255], 255),
        }
    }
}

/// Painting surface for one region, collecting hit boxes in window space.
struct Canvas<'a> {
    pixmap: &'a mut Pixmap,
    hits: &'a mut Vec<SettingsHit>,
    fonts: &'a Fonts,
    scale: f32,
    text_cursor_rect: Option<(f32, f32, f32, f32)>,
}

impl Canvas<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) {
        paint::fill_rounded_rect(self.pixmap, x, y, w, h, radius, color);
    }

    fn text(&mut self, weight: FontWeight, value: &str, x: f32, cy: f32, px: f32, color: Color, align: TextAlign, max: f32) {
        let px = px * self.scale;
        let fitted = self.fonts.fit(weight, value, px, max.max(8.0));
        self.fonts
            .draw_centered(self.pixmap, weight, &fitted, x, cy, px, color, align);
    }

    fn symbol(&mut self, symbol: Symbol, cx: f32, cy: f32, size: f32, color: Color) {
        symbols::draw(self.pixmap, symbol, cx, cy, size, color, self.fonts);
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, action: SettingsAction) {
        self.hits.push(SettingsHit {
            x: x.round() as i32,
            y: y.round() as i32,
            width: w.round() as i32,
            height: h.round() as i32,
            action,
        });
    }

    fn row(&mut self, row: &Row, x: f32, y: f32, w: f32, t: &Theme, accent: Color, hover: Option<SettingsAction>) {
        let (left, right) = (x + 18.0, x + w - 18.0);
        let mid = y + row.height() * 0.5;
        match row {
            Row::Link(label, value, sub) => {
                let action = SettingsAction::Open(*sub);
                if hover == Some(action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w * 0.55);
                self.text(FontWeight::Regular, value, right - 18.0, mid, 13.0, t.muted, TextAlign::Right, w * 0.35);
                paint::draw_line(self.pixmap, right - 6.0, mid - 5.0, right - 1.0, mid, t.muted, 1.6);
                paint::draw_line(self.pixmap, right - 1.0, mid, right - 6.0, mid + 5.0, t.muted, 1.6);
                self.hit(x, y, w, row.height(), action);
            }
            Row::Button(label, action) => {
                if hover == Some(*action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::SemiBold, label, x + w * 0.5, mid, 13.5, accent, TextAlign::Center, w - 36.0);
                self.hit(x, y, w, row.height(), *action);
            }
            Row::Pick(name, action) => {
                if hover == Some(*action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::Regular, name, left, mid, 13.0, t.text, TextAlign::Left, w - 36.0);
                self.hit(x, y, w, row.height(), *action);
            }
            Row::Info(label, value) => {
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w * 0.34);
                self.text(FontWeight::Regular, value, right, mid, 13.0, t.muted, TextAlign::Right, w * 0.6);
            }
            Row::Note(value) => {
                self.text(FontWeight::Regular, value, left, mid, 13.5, t.text, TextAlign::Left, w - 36.0);
            }
            Row::Toggle(label, on, action) => {
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w - 100.0);
                let (tw, th) = (40.0, 22.0);
                let tx = right - tw;
                self.rect(tx, mid - th * 0.5, tw, th, th * 0.5, if *on { accent } else { t.control });
                let knob = if *on { tx + tw - 11.0 } else { tx + 11.0 };
                paint::fill_circle(self.pixmap, knob, mid, 8.5, rgba([255, 255, 255], 255));
                self.hit(x, y, w, row.height(), *action);
            }
            Row::Choice(label, options) => {
                self.text(FontWeight::Medium, label, left, y + 24.0, 13.5, t.text, TextAlign::Left, w - 36.0);
                let (bar_y, bar_h, bar_w) = (y + 46.0, 34.0, w - 36.0);
                self.rect(left, bar_y, bar_w, bar_h, 12.0, t.control);
                let segment = bar_w / options.len().max(1) as f32;
                for (index, (name, active, action)) in options.iter().enumerate() {
                    let sx = left + index as f32 * segment;
                    if *active {
                        self.rect(sx + 3.0, bar_y + 3.0, segment - 6.0, bar_h - 6.0, 10.0, t.raised);
                    } else if hover == Some(*action) {
                        self.rect(sx + 3.0, bar_y + 3.0, segment - 6.0, bar_h - 6.0, 10.0, t.hover);
                    }
                    let color = if *active { t.text } else { t.muted };
                    self.text(FontWeight::Medium, name, sx + segment * 0.5, bar_y + bar_h * 0.5, 13.0, color, TextAlign::Center, segment - 8.0);
                    self.hit(sx, bar_y, segment, bar_h, *action);
                }
            }
            Row::Accents(selected) => {
                self.text(FontWeight::Medium, tr("强调色"), left, y + 24.0, 13.5, t.text, TextAlign::Left, w - 36.0);
                for (index, hex) in ACCENTS.iter().enumerate() {
                    let cx = left + 15.0 + index as f32 * 44.0;
                    let cy = y + 62.0;
                    let color = rgba(parse_hex(hex, [59, 130, 246]), 255);
                    let action = SettingsAction::SetAccent(index);
                    if *selected == index {
                        paint::stroke_circle(self.pixmap, cx, cy, 16.0, color, 2.0);
                    } else if hover == Some(action) {
                        paint::fill_circle(self.pixmap, cx, cy, 18.0, t.hover);
                    }
                    paint::fill_circle(self.pixmap, cx, cy, 12.0, color);
                    self.hit(cx - 20.0, cy - 20.0, 40.0, 40.0, action);
                }
            }
            Row::Stepper(label, value, minus, plus) => {
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w - 170.0);
                for (cx, sign, action) in [(right - 96.0, "−", *minus), (right - 14.0, "+", *plus)] {
                    let fill = if hover == Some(action) { with_alpha(accent, 60) } else { t.control };
                    paint::fill_circle(self.pixmap, cx, mid, 14.0, fill);
                    paint::draw_line(self.pixmap, cx - 5.0, mid, cx + 5.0, mid, t.text, 1.6);
                    if sign == "+" {
                        paint::draw_line(self.pixmap, cx, mid - 5.0, cx, mid + 5.0, t.text, 1.6);
                    }
                    self.hit(cx - 16.0, mid - 16.0, 32.0, 32.0, action);
                }
                self.text(FontWeight::Medium, value, right - 55.0, mid, 14.0, t.text, TextAlign::Center, 48.0);
            }
            Row::Macro { index, from, to } => {
                let edit = SettingsAction::EditImeMacro(*index);
                let delete = SettingsAction::DeleteImeMacro(*index);
                let summary = format!("{from}  →  {to}");
                self.text(FontWeight::Medium, &summary, left, mid, 13.0, t.text, TextAlign::Left, w - 190.0);
                for (label, action, cx, color) in [
                    (tr("编辑"), edit, right - 86.0, accent),
                    (tr("删除"), delete, right - 26.0, rgba([229, 72, 77], 255)),
                ] {
                    if hover == Some(action) {
                        self.rect(cx - 26.0, mid - 15.0, 52.0, 30.0, 8.0, t.hover);
                    }
                    self.text(FontWeight::Medium, label, cx, mid, 12.5, color, TextAlign::Center, 50.0);
                    self.hit(cx - 26.0, mid - 15.0, 52.0, 30.0, action);
                }
            }
            Row::TextField { label, value, placeholder, field, focused, cursor } => {
                self.text(FontWeight::Medium, label, left, y + 19.0, 12.5, t.text, TextAlign::Left, w - 36.0);
                let (field_y, field_h, field_w) = (y + 32.0, 32.0, w - 36.0);
                self.rect(left, field_y, field_w, field_h, 10.0, t.control);
                if *focused {
                    paint::stroke_rounded_rect(
                        self.pixmap,
                        left + 0.75,
                        field_y + 0.75,
                        field_w - 1.5,
                        field_h - 1.5,
                        9.25,
                        accent,
                        1.5,
                    );
                    self.text_cursor_rect = Some((left, field_y, field_w, field_h));
                }
                let empty = value.is_empty();
                let display = if empty { *placeholder } else { value.as_str() };
                self.text(
                    FontWeight::Regular,
                    display,
                    left + 12.0,
                    field_y + field_h * 0.5,
                    13.0,
                    if empty { t.muted } else { t.text },
                    TextAlign::Left,
                    field_w - 24.0,
                );
                if *focused {
                    let (before, _) = split_at_char(value, *cursor);
                    let width = self
                        .fonts
                        .measure(FontWeight::Regular, before, 13.0 * self.scale)
                        .min(field_w - 28.0);
                    paint::draw_line(
                        self.pixmap,
                        left + 12.0 + width,
                        field_y + 8.0,
                        left + 12.0 + width,
                        field_y + field_h - 8.0,
                        accent,
                        1.5,
                    );
                }
                self.hit(x, y, w, row.height(), SettingsAction::FocusImeField(*field));
            }
            Row::ImeTestBox { text, preedit, focused, cursor } => {
                self.text(FontWeight::Medium, tr("输入测试"), left, y + 16.0, 12.5, t.text, TextAlign::Left, w - 36.0);
                let (box_y, box_h, box_w) = (y + 28.0, 72.0, w - 36.0);
                self.rect(left, box_y, box_w, box_h, 14.0, t.control);
                if *focused {
                    paint::stroke_rounded_rect(
                        self.pixmap,
                        left + 0.75,
                        box_y + 0.75,
                        box_w - 1.5,
                        box_h - 1.5,
                        13.25,
                        accent,
                        1.5,
                    );
                    self.text_cursor_rect = Some((left, box_y, box_w, box_h));
                }
                let (before, after) = split_at_char(text, *cursor);
                let display = format!("{before}{preedit}{after}");
                if display.is_empty() {
                    self.text(
                        FontWeight::Regular,
                        tr("在这里输入..."),
                        left + 14.0,
                        box_y + box_h * 0.5,
                        13.5,
                        t.muted,
                        TextAlign::Left,
                        box_w - 28.0,
                    );
                } else {
                    self.text(
                        FontWeight::Regular,
                        &display,
                        left + 14.0,
                        box_y + box_h * 0.5,
                        15.0,
                        t.text,
                        TextAlign::Left,
                        box_w - 28.0,
                    );
                }
                if *focused {
                    let cursor_text = format!("{before}{preedit}");
                    let width = self
                        .fonts
                        .measure(FontWeight::Regular, &cursor_text, 15.0 * self.scale)
                        .min(box_w - 28.0);
                    paint::draw_line(
                        self.pixmap,
                        left + 14.0 + width,
                        box_y + 18.0,
                        left + 14.0 + width,
                        box_y + box_h - 18.0,
                        accent,
                        1.6,
                    );
                }
                self.hit(x, y, w, row.height(), SettingsAction::FocusImeField(ImeField::Test));
            }
        }
    }
}

/// Paint the whole window.
pub fn render(model: &SettingsModel, width: i32, height: i32, fonts: &Fonts) -> Option<SettingsFrame> {
    let mut pixmap = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
    let mut hits = Vec::new();
    let (w, h) = (width as f32, height as f32);
    let dark = model.config.dark_mode(false);
    let t = theme(dark);
    let accent = rgba(parse_hex(&model.config.appearance.accent, [59, 130, 246]), 255);
    let scale = model.config.appearance.text_scale.clamp(0.75, 1.3);
    let radius = if model.maximized { 0.0 } else { 18.0 };
    paint::fill_rounded_rect(&mut pixmap, 0.0, 0.0, w, h, radius, t.window);
    if !model.maximized {
        paint::stroke_rounded_rect(&mut pixmap, 0.5, 0.5, w - 1.0, h - 1.0, radius, t.line, 1.0);
    }

    let side = SIDEBAR_WIDTH as f32;
    let mut canvas = Canvas { pixmap: &mut pixmap, hits: &mut hits, fonts, scale, text_cursor_rect: None };
    canvas.hit(0.0, 0.0, w, HEADER_HEIGHT as f32, SettingsAction::Drag);

    // Sidebar: window label, account card, categories.
    canvas.rect(20.0, 18.0, 22.0, 22.0, 7.0, rgba([108, 116, 132], 255));
    canvas.symbol(Symbol::Settings, 31.0, 29.0, 15.0, rgba([255, 255, 255], 255));
    canvas.text(FontWeight::SemiBold, tr("设置"), 52.0, 29.0, 15.0, t.text, TextAlign::Left, side - 70.0);

    paint::fill_circle(canvas.pixmap, 42.0, 82.0, 22.0, t.control);
    canvas.symbol(Symbol::User, 42.0, 82.0, 24.0, t.muted);
    if let Some(image) = &model.account.avatar {
        if let (Some(mut mask), Some(circle)) = (
            tiny_skia::Mask::new(canvas.pixmap.width(), canvas.pixmap.height()),
            tiny_skia::PathBuilder::from_circle(42.0, 82.0, 22.0),
        ) {
            mask.fill_path(&circle, tiny_skia::FillRule::Winding, true, Transform::identity());
            let scale = 44.0 / image.width().max(1) as f32;
            let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
            canvas.pixmap.draw_pixmap(0, 0, image.as_ref(), &paint,
                Transform::from_row(scale, 0.0, 0.0, scale, 20.0, 60.0), Some(&mask));
        }
    }
    canvas.hit(12.0, 56.0, side - 24.0, 54.0, SettingsAction::Select(SettingsPage::Account));
    let name = if model.account.info.display_name.is_empty() { &model.system.user_name } else { &model.account.info.display_name };
    canvas.text(FontWeight::SemiBold, name, 74.0, 73.0, 16.0, t.text, TextAlign::Left, side - 86.0);
    canvas.text(FontWeight::Regular, tr("本地账户"), 74.0, 94.0, 11.5, t.muted, TextAlign::Left, side - 86.0);

    let list_top = 122.0;
    let row_h = ((h - list_top - 12.0 - 8.0) / SettingsPage::ALL.len() as f32).clamp(24.0, 40.0);
    let mut y = list_top;
    for (index, page) in SettingsPage::ALL.into_iter().enumerate() {
        let action = SettingsAction::Select(page);
        if model.page == page {
            canvas.rect(12.0, y + 1.0, side - 24.0, row_h - 2.0, 13.0, t.selected);
        } else if model.hover == Some(action) {
            canvas.rect(12.0, y + 1.0, side - 24.0, row_h - 2.0, 13.0, t.hover);
        }
        let (symbol, color) = page.badge();
        let cy = y + row_h * 0.5;
        paint::fill_circle(canvas.pixmap, 34.0, cy, 12.0, rgba(color, 255));
        canvas.symbol(symbol, 34.0, cy, 14.0, rgba([255, 255, 255], 255));
        canvas.text(FontWeight::Medium, page.title(), 56.0, cy, 13.5, t.text, TextAlign::Left, side - 76.0);
        canvas.hit(12.0, y, side - 24.0, row_h, action);
        y += row_h;
        // Group separator after the device entry.
        if index == 0 {
            paint::draw_line(canvas.pixmap, 24.0, y + 4.0, side - 24.0, y + 4.0, t.line, 1.0);
            y += 8.0;
        }
    }

    // Content pane, painted separately so scrolling clips cleanly.
    let pane_w = (width - SIDEBAR_WIDTH).max(1);
    let pane_h = (height - HEADER_HEIGHT - 10).max(1);
    let mut pane = Pixmap::new(pane_w as u32, pane_h as u32)?;
    let mut pane_hits = Vec::new();
    let card_x = 8.0;
    let card_w = (pane_w as f32 - card_x - 20.0).max(80.0);
    let content_height;
    let pane_cursor;
    {
        let mut body = Canvas { pixmap: &mut pane, hits: &mut pane_hits, fonts, scale, text_cursor_rect: None };
        let mut y = -model.scroll;
        if model.page == SettingsPage::About && model.sub.is_none() {
            hero(&mut body, card_x, y, card_w, dark, accent);
            y += 176.0 + 12.0;
        }
        let mut list = match model.sub {
            Some(sub) => sub_cards(model, sub),
            None => cards(model),
        };
        if model.page == SettingsPage::About && model.sub.is_none() {
            list.push(vec![link(SubPage::Reset, String::new())]);
        }
        for card in list {
            let card_h: f32 = card.iter().map(Row::height).sum::<f32>() + 8.0;
            body.rect(card_x, y, card_w, card_h, 18.0, t.card);
            let mut row_y = y + 4.0;
            for (index, row) in card.iter().enumerate() {
                if index > 0 {
                    paint::draw_line(body.pixmap, card_x + 18.0, row_y, card_x + card_w - 18.0, row_y, t.line, 1.0);
                }
                body.row(row, card_x, row_y, card_w, &t, accent, model.hover);
                row_y += row.height();
            }
            y += card_h + 12.0;
        }
        if let Some(error) = &model.error {
            body.text(FontWeight::Medium, error, card_x + 8.0, y + 12.0, 12.5, rgba([229, 72, 77], 255), TextAlign::Left, card_w);
            y += 32.0;
        }
        content_height = y + model.scroll;
        pane_cursor = body.text_cursor_rect;
    }
    canvas.pixmap.draw_pixmap(
        SIDEBAR_WIDTH,
        HEADER_HEIGHT,
        pane.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    for mut hit in pane_hits {
        let top = hit.y.max(0);
        let bottom = (hit.y + hit.height).min(pane_h);
        if bottom > top {
            hit.x += SIDEBAR_WIDTH;
            hit.y = top + HEADER_HEIGHT;
            hit.height = bottom - top;
            canvas.hits.push(hit);
        }
    }
    let text_cursor_rect = pane_cursor.and_then(|(x, y, field_w, field_h)| {
        let top = y.max(0.0);
        let bottom = (y + field_h).min(pane_h as f32);
        (bottom > top).then(|| {
            (
                SIDEBAR_WIDTH + x.round() as i32,
                HEADER_HEIGHT + top.round() as i32,
                field_w.round() as i32,
                (bottom - top).round() as i32,
            )
        })
    });

    let mut title_x = side + 26.0;
    if model.sub.is_some() {
        if model.hover == Some(SettingsAction::Back) {
            paint::fill_circle(canvas.pixmap, title_x + 8.0, 36.0, 15.0, t.control);
        }
        paint::draw_line(canvas.pixmap, title_x + 11.0, 29.0, title_x + 4.0, 36.0, t.text, 2.0);
        paint::draw_line(canvas.pixmap, title_x + 4.0, 36.0, title_x + 11.0, 43.0, t.text, 2.0);
        canvas.hit(title_x - 8.0, 20.0, 32.0, 32.0, SettingsAction::Back);
        title_x += 34.0;
    }
    let title = model.sub.map_or_else(|| model.page.title(), SubPage::title);
    canvas.text(FontWeight::SemiBold, title, title_x, 36.0, 19.0, t.text, TextAlign::Left, w - title_x - 130.0);
    // Same order, position and hover shape as the shared window chrome used by
    // File Manager: minimize, maximize, close.
    for (index, (symbol, action)) in [
        (Symbol::Minimize, SettingsAction::Minimize),
        (Symbol::Maximize, SettingsAction::Maximize),
        (Symbol::Close, SettingsAction::Close),
    ]
    .into_iter()
    .enumerate()
    {
        let x = w - WINDOW_CONTROL_RIGHT_INSET - (3 - index) as f32 * WINDOW_CONTROL_WIDTH;
        let y = WINDOW_CONTROL_TOP;
        let hovered = model.hover == Some(action);
        let close = action == SettingsAction::Close;
        if hovered {
            let fill = match (close, dark) {
                (true, false) => rgba([232, 17, 35], 255),
                (true, true) => rgba([196, 43, 28], 255),
                _ => t.control,
            };
            paint::fill_rounded_rect(canvas.pixmap, x + 4.0, y + 3.0, WINDOW_CONTROL_WIDTH - 8.0, WINDOW_CONTROL_HEIGHT - 6.0, 7.0, fill);
        }
        let color = if hovered && close { rgba([255, 255, 255], 255) } else { t.text };
        let (cx, cy) = (x + WINDOW_CONTROL_WIDTH * 0.5, y + WINDOW_CONTROL_HEIGHT * 0.5);
        canvas.symbol(symbol, cx, cy, 15.0, color);
        canvas.hit(x, y, WINDOW_CONTROL_WIDTH, WINDOW_CONTROL_HEIGHT, action);
    }

    let max_scroll = (content_height - pane_h as f32).max(0.0);
    Some(SettingsFrame { pixmap, hits, max_scroll, text_cursor_rect })
}

/// Soft gradient banner with the product name.
fn hero(canvas: &mut Canvas<'_>, x: f32, y: f32, w: f32, dark: bool, accent: Color) {
    let (from, to) = if dark {
        (rgba([44, 52, 78], 255), rgba([34, 36, 46], 255))
    } else {
        (rgba([214, 226, 250], 255), rgba([246, 243, 250], 255))
    };
    if let Some(shader) = paint::linear_shader(x, y, x + w, y + 176.0, vec![(0.0, from), (1.0, to)]) {
        paint::fill_rounded_rect_gradient(canvas.pixmap, x, y, w, 176.0, 22.0, shader);
    }
    // Two translucent discs that stay inside the banner.
    paint::fill_circle(canvas.pixmap, x + w - 92.0, y + 72.0, 66.0, with_alpha(accent, 26));
    paint::fill_circle(canvas.pixmap, x + 74.0, y + 118.0, 48.0, rgba([255, 255, 255], if dark { 12 } else { 110 }));
    let ink = if dark { rgba([240, 242, 247], 255) } else { rgba([18, 22, 32], 255) };
    canvas.text(FontWeight::SemiBold, "JiuXiao OS", x + w * 0.5, y + 86.0, 30.0, ink, TextAlign::Center, w - 24.0);
    canvas.rect(x + w * 0.5 - 16.0, y + 114.0, 32.0, 5.0, 2.5, accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(page: SettingsPage) -> SettingsModel {
        SettingsModel { page, ..SettingsModel::default() }
    }

    #[test]
    fn every_page_renders_with_window_controls_and_sidebar() {
        let fonts = Fonts::new();
        for page in SettingsPage::ALL {
            let frame = render(&model(page), 960, 640, &fonts).unwrap();
            let has = |action| frame.hits.iter().any(|hit| hit.action == action);
            assert!(has(SettingsAction::Close) && has(SettingsAction::Minimize));
            for other in SettingsPage::ALL {
                assert!(has(SettingsAction::Select(other)), "{page:?} lacks {other:?}");
            }
        }
    }

    #[test]
    fn hits_stay_inside_the_window_while_scrolled() {
        let fonts = Fonts::new();
        let mut model = model(SettingsPage::About);
        let top = render(&model, 720, 420, &fonts).unwrap();
        assert!(top.max_scroll > 0.0);
        model.scroll = top.max_scroll;
        let frame = render(&model, 720, 420, &fonts).unwrap();
        assert!(frame.hits.iter().all(|hit| hit.y >= 0 && hit.y + hit.height <= 420));
        assert_eq!(frame.hit_test(622.0, 20.0), Some(SettingsAction::Minimize));
    }

    #[test]
    fn preferences_change_the_configuration_and_stay_valid() {
        let mut config = JiuXiaoConfig::default();
        assert!(apply(SettingsAction::SetTheme(ThemeMode::Dark), &mut config));
        assert!(!apply(SettingsAction::SetTheme(ThemeMode::Dark), &mut config));
        for _ in 0..20 {
            apply(SettingsAction::AdjustColumns(1), &mut config);
            apply(SettingsAction::AdjustRows(-1), &mut config);
        }
        assert_eq!((config.launcher.columns, config.launcher.rows), (10, 3));
        apply(SettingsAction::SetAccent(2), &mut config);
        apply(SettingsAction::SetTextScale(130), &mut config);
        assert!(config.validate().is_ok());
        assert!(!apply(SettingsAction::Close, &mut config));
    }

    #[test]
    fn sub_pages_render_and_reset_keeps_pinned_apps() {
        let fonts = Fonts::new();
        let mut m = model(SettingsPage::Desktop);
        m.sub = Some(SubPage::Taskbar);
        let frame = render(&m, 960, 640, &fonts).unwrap();
        assert!(frame.hits.iter().any(|hit| hit.action == SettingsAction::Back));
        let mut config = JiuXiaoConfig::default();
        config.taskbar.pinned = vec!["a.desktop".into()];
        assert!(apply(SettingsAction::ToggleAutoHide, &mut config));
        assert!(apply(SettingsAction::ResetDefaults, &mut config));
        assert!(!config.taskbar.auto_hide);
        assert_eq!(config.taskbar.pinned.len(), 1);
    }

    #[test]
    fn general_page_links_to_the_keyboard_subpage() {
        let fonts = Fonts::new();
        let frame = render(&model(SettingsPage::General), 960, 640, &fonts).unwrap();
        assert!(frame.hits.iter().any(|hit| hit.action == SettingsAction::Open(SubPage::Keyboard)));
    }

    #[test]
    fn ime_actions_update_the_shared_preferences() {
        let mut ime = ImeConfig::default();
        assert!(apply_ime(SettingsAction::ToggleImeEnabled, &mut ime));
        assert!(ime.enabled);
        assert!(apply_ime(SettingsAction::SetImeInputMethod(ImeInputMethod::Vni), &mut ime));
        assert_eq!(ime.input_method, ImeInputMethod::Vni);
        assert!(apply_ime(SettingsAction::SetImeToneStyle(ImeToneStyle::Traditional), &mut ime));
        assert!(apply_ime(SettingsAction::ToggleImeAutoRestore, &mut ime));
        assert!(!ime.auto_restore_english);
        assert!(apply_ime(SettingsAction::SetImeShortcut(ImeShortcut::AltZ), &mut ime));
        assert_eq!(ime.shortcut, ImeShortcut::AltZ);
        assert!(apply_ime(SettingsAction::ToggleImeShortcuts, &mut ime));
        assert!(!ime.shortcuts_enabled);
        ime.macro_table.push(jiuxiao_core::ime::ImeMacro {
            from: "vn".into(),
            to: "Việt Nam".into(),
        });
        assert!(apply_ime(SettingsAction::DeleteImeMacro(0), &mut ime));
        assert!(ime.macro_table.is_empty());
        ime.validate().unwrap();
    }

    #[test]
    fn keyboard_page_renders_controls_macro_editor_and_test_box() {
        let fonts = Fonts::new();
        let mut m = model(SettingsPage::General);
        m.sub = Some(SubPage::Keyboard);
        m.ime.enabled = true;
        m.ime.macro_table.push(jiuxiao_core::ime::ImeMacro {
            from: "vn".into(),
            to: "Việt Nam".into(),
        });
        m.ime_editor = Some(ImeMacroEditor {
            from: "vn".into(),
            to: "Việt Nam".into(),
            index: Some(0),
        });
        m.ime_focus = ImeField::MacroFrom;
        m.ime_test = "Tiếng Việt".into();
        let frame = render(&m, 960, 1200, &fonts).unwrap();
        let has = |action| frame.hits.iter().any(|hit| hit.action == action);
        assert!(has(SettingsAction::ToggleImeEnabled));
        assert!(has(SettingsAction::SetImeInputMethod(ImeInputMethod::Vni)));
        assert!(has(SettingsAction::SetImeToneStyle(ImeToneStyle::Traditional)));
        assert!(has(SettingsAction::ToggleImeAutoRestore));
        assert!(has(SettingsAction::SetImeShortcut(ImeShortcut::SuperSpace)));
        assert!(has(SettingsAction::ToggleImeShortcuts));
        assert!(has(SettingsAction::AddImeMacro));
        assert!(has(SettingsAction::EditImeMacro(0)));
        assert!(has(SettingsAction::DeleteImeMacro(0)));
        assert!(has(SettingsAction::SaveImeMacro));
        assert!(has(SettingsAction::CancelImeMacro));
        assert!(has(SettingsAction::FocusImeField(ImeField::Test)));
        assert!(has(SettingsAction::FocusImeField(ImeField::MacroFrom)));
        assert!(frame.text_cursor_rect.is_some());
    }

    #[test]
    fn formats_capacity() {
        assert_eq!(format_bytes(6 << 30), "6.00 GB");
        assert_eq!(format_bytes(512 << 30), "512 GB");
    }
}
