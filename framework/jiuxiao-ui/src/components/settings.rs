//! The Settings window: account and category sidebar on the left, a title and
//! rounded cards on the right. Flat surfaces only (no drop shadows).
//!
//! This module is pure: it paints a pixmap and reports hit regions. The
//! `jiuxiao-settings` client owns Wayland, persistence and system probing.

use jiuxiao_core::i18n::{current as current_language, tr, trf, Language};
use jiuxiao_core::config::{
    DisplayConfig, JiuXiaoConfig, PowerButtonAction, TaskbarPosition, ThemeMode,
};
use jiuxiao_core::ime::{ImeConfig, ImeInputMethod, ImeShortcut, ImeToneStyle};
use jiuxiao_gfx::{Color, Pixmap, PixmapPaint, Transform};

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
    Bluetooth,
    Distributed,
    Apps,
    Permissions,
    Security,
    Update,
    Reset,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 18] = [
        Self::Wlan, Self::Network, Self::Bluetooth, Self::Distributed,
        Self::Display, Self::Sound, Self::Desktop, Self::Language,
        Self::Apps, Self::Notifications, Self::Storage, Self::Battery, Self::Permissions,
        Self::Account, Self::Security,
        Self::Update, Self::About, Self::Reset,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Account => tr("用户中心"),
            Self::Bluetooth => tr("蓝牙"),
            Self::Distributed => tr("分布式能力中心"),
            Self::Apps => tr("应用管理"),
            Self::Permissions => tr("权限管理"),
            Self::Security => tr("安全中心"),
            Self::Update => tr("系统更新"),
            Self::Reset => tr("设备重置"),
            Self::About => tr("关于"),
            Self::General => tr("通用设置"),
            Self::Wlan => "WLAN",
            Self::Network => tr("以太网"),
            Self::Display => tr("显示器"),
            Self::Sound => tr("声音"),
            Self::Notifications => tr("通知管理"),
            Self::Desktop => tr("个性化"),
            Self::Storage => tr("存储管理"),
            Self::Battery => tr("电源管理"),
            Self::Language => tr("时间和语言"),
            Self::Accessibility => tr("辅助功能"),
        }
    }

    fn badge(self) -> (Symbol, [u8; 3]) {
        match self {
            Self::Account => (Symbol::User, [20, 96, 246]),
            Self::Bluetooth => (Symbol::Hotspot, [32, 160, 250]),
            Self::Distributed => (Symbol::Desktop, [232, 156, 20]),
            Self::Apps => (Symbol::Settings, [32, 160, 250]),
            Self::Permissions => (Symbol::Lock, [20, 96, 246]),
            Self::Security => (Symbol::Lock, [45, 190, 96]),
            Self::Update => (Symbol::Info, [232, 156, 20]),
            Self::Reset => (Symbol::Settings, [32, 160, 250]),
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
    Login,
    Keyboard,
    Resolution,
    /// Index into [`SettingsModel::apps`].
    App(usize),
    DisplayName,
    Avatar,
    Password,
    Language,
    Timezone,
    LargeItems,
    PowerButton,
    HiddenWifi,
    PairBluetooth,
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
            Self::Login => tr("登录选项"),
            Self::Resolution => tr("分辨率和比例"),
            Self::App(_) => tr("应用详情"),
            Self::DisplayName => tr("显示名称"),
            Self::Avatar => tr("头像"),
            Self::Password => tr("修改密码"),
            Self::Language => tr("界面语言"),
            Self::Timezone => tr("时区"),
            Self::LargeItems => tr("管理存储空间"),
            Self::PowerButton => tr("电源按钮"),
            Self::HiddenWifi => tr("添加隐藏网络"),
            Self::PairBluetooth => tr("配对新设备"),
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
    Search,
    WifiPassword,
    IpAddress,
    Gateway,
    HiddenSsid,
    HiddenPassword,
    RemovePassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiSecurity {
    Open,
    #[default]
    Wpa2,
    Wpa3,
}

impl WifiSecurity {
    /// NetworkManager's `key-mgmt` value; empty for an open network.
    pub fn key_mgmt(self) -> &'static str {
        match self {
            Self::Open => "",
            Self::Wpa2 => "wpa-psk",
            Self::Wpa3 => "sae",
        }
    }
}

impl ImeField {
    pub fn is_password(self) -> bool {
        matches!(self, Self::WifiPassword | Self::HiddenPassword | Self::RemovePassword | Self::OldPassword | Self::NewPassword | Self::ConfirmPassword)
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
    pub search: String,
    pub wifi: String,
    pub ip: String,
    pub gateway: String,
    pub hidden_ssid: String,
    pub hidden_password: String,
    pub hidden_security: WifiSecurity,
    /// Password typed to confirm an uninstall.
    pub remove_password: String,
}

#[derive(Debug, Clone, Default)]
pub struct LiveRow {
    pub label: String,
    pub value: String,
    /// `Some` draws a switch.
    pub on: Option<bool>,
    /// Empty for read-only rows.
    pub cmd: Vec<String>,
}

impl AccountForm {
    pub fn field_mut(&mut self, field: ImeField) -> Option<&mut String> {
        match field {
            ImeField::Search => Some(&mut self.search),
            ImeField::WifiPassword => Some(&mut self.wifi),
            ImeField::IpAddress => Some(&mut self.ip),
            ImeField::HiddenSsid => Some(&mut self.hidden_ssid),
            ImeField::HiddenPassword => Some(&mut self.hidden_password),
            ImeField::Gateway => Some(&mut self.gateway),
            ImeField::RemovePassword => Some(&mut self.remove_password),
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
    AskRemove,
    /// Open or close the drop-down list with this label.
    ToggleMenu(&'static str),
    SetValue(Number, u32),
    CancelRemove,
    ConfirmRemove(usize),
    SaveDisplayName,
    SetAvatarFromPath,
    UseAvatar(usize),
    RemoveAvatar,
    ChangePassword,
    /// Index into the flattened [`SettingsModel::live`] rows.
    Live(usize),
    ApplyStaticIp,
    ToggleClock12h,
    AdjustLockMinutes(i32),
    AdjustSleepMinutes(i32),
    AdjustScreenOffMinutes(i32),
    SetPowerButton(PowerButtonAction),
    /// Zero by zero selects the monitor's preferred mode.
    SetResolution(u32, u32),
    KeepResolution,
    RevertResolution,
    SetWifiSecurity(WifiSecurity),
    ConnectHiddenWifi,
    ScanBluetooth,
    /// Index into [`SettingsModel::found_devices`].
    PairDevice(usize),
    Back,
    ToggleAutoHide,
    ToggleReduceMotion,
    AdjustOpacity(i32),
    ResetDefaults,
    /// Handled by the client, not stored in the configuration.
    AdjustVolume(i32),
    ToggleMute,
    SetVolume(u32),
    /// Index into [`SettingsModel::apps`].
    LaunchItem(usize),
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

/// Numeric preferences chosen from a drop-down list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    Lock,
    Sleep,
    ScreenOff,
    IconSize,
    Opacity,
    Columns,
    Rows,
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
        SettingsAction::SetValue(number, value) => match number {
            Number::Lock => config.session.lock_minutes = value.min(120),
            Number::Sleep => config.session.sleep_minutes = value.min(240),
            Number::ScreenOff => config.session.screen_off_minutes = value.min(120),
            Number::IconSize => config.taskbar.icon_size = (value as i32).clamp(28, 48) as _,
            Number::Opacity => config.taskbar.opacity = value.clamp(35, 100) as f32 / 100.0,
            Number::Columns => config.launcher.columns = value.clamp(4, 10) as usize,
            Number::Rows => config.launcher.rows = value.clamp(3, 8) as usize,
        },
        SettingsAction::ToggleClock12h => config.session.clock_12h = !config.session.clock_12h,
        SettingsAction::AdjustLockMinutes(step) => {
            config.session.lock_minutes = (config.session.lock_minutes as i32 + step).clamp(0, 120) as u32
        }
        SettingsAction::AdjustSleepMinutes(step) => {
            config.session.sleep_minutes = (config.session.sleep_minutes as i32 + step * 5).clamp(0, 240) as u32
        }
        SettingsAction::AdjustScreenOffMinutes(step) => {
            config.session.screen_off_minutes =
                (config.session.screen_off_minutes as i32 + step).clamp(0, 120) as u32
        }
        SettingsAction::SetPowerButton(action) => config.session.power_button = action,
        SettingsAction::SetResolution(width, height) => {
            config.display = DisplayConfig { width, height }
        }
        _ => {}
    }
    *config != before
}

/// Familiar name of a mode's shape, e.g. 1366 × 768 counts as 16:9.
pub fn aspect_label(width: i32, height: i32) -> String {
    const NAMED: [(i32, i32); 7] = [(16, 9), (16, 10), (4, 3), (5, 4), (3, 2), (21, 9), (32, 9)];
    let (w, h) = (width.max(1), height.max(1));
    let ratio = w as f32 / h as f32;
    for (a, b) in NAMED {
        if (ratio / (a as f32 / b as f32) - 1.0).abs() < 0.03 {
            return format!("{a}:{b}");
        }
    }
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    format!("{}:{}", w / a, h / a)
}

pub const POWER_BUTTON_ACTIONS: [(PowerButtonAction, &str); 6] = [
    (PowerButtonAction::PowerOff, "关机"),
    (PowerButtonAction::Sleep, "睡眠"),
    (PowerButtonAction::Lock, "锁定"),
    (PowerButtonAction::ScreenOff, "关闭屏幕"),
    (PowerButtonAction::Menu, "显示电源菜单"),
    (PowerButtonAction::Nothing, "不执行任何操作"),
];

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

/// One installed application, with its icon already rasterised.
#[derive(Debug, Clone)]
pub struct AppItem {
    pub name: String,
    /// Empty when no package owns the desktop entry.
    pub version: String,
    pub path: String,
    pub icon: Pixmap,
    pub removal: Removal,
}

/// How an application can be uninstalled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Removal {
    /// Part of the system: cannot be removed.
    #[default]
    System,
    /// pacman package name.
    Package(String),
    Flatpak { id: String, user: bool },
    /// A launcher the user added; only the desktop file is deleted.
    Entry,
}

impl Removal {
    pub fn needs_password(&self) -> bool {
        matches!(self, Self::Package(_) | Self::Flatpak { user: false, .. })
    }
}

/// Legend of the storage bar: applications, documents, pictures, media, other.
const STORAGE_KINDS: [(&str, [u8; 3]); 5] = [
    ("应用", [229, 45, 37]),
    ("文档", [232, 198, 70]),
    ("图片", [44, 90, 224]),
    ("音乐和视频", [96, 200, 116]),
    ("其他文件", [86, 86, 88]),
];

#[derive(Debug, Clone, Default)]
pub struct SettingsModel {
    pub apps: Vec<AppItem>,
    /// The open application page is asking to confirm an uninstall.
    pub confirm_remove: bool,
    /// Label of the open drop-down list.
    pub menu: Option<&'static str>,
    /// Bytes used by apps, documents, pictures and media; `None` while counting.
    pub usage: Option<[u64; 4]>,
    /// Biggest folders and files as (path, bytes), largest first; `None` while scanning.
    pub large: Option<Vec<(String, u64)>>,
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
    pub live: Vec<Vec<LiveRow>>,
    pub side_scroll: f32,
    /// Screen sizes the output offers, largest first.
    pub modes: Vec<(i32, i32)>,
    /// The session is a nested window, whose size the host controls.
    pub nested: bool,
    /// Seconds left to confirm a resolution change.
    pub revert_seconds: Option<u64>,
    /// Unpaired Bluetooth devices as (address, name).
    pub found_devices: Vec<(String, String)>,
    /// Progress or result of a background network or Bluetooth task.
    pub status: Option<String>,
    pub busy: bool,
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
    pub side_max_scroll: f32,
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
    /// Label, current value, then (text, selected, action) for each option.
    Dropdown(&'static str, String, Vec<(String, bool, SettingsAction)>),
    /// Opens a sub-page: label, current value.
    Link(String, String, SubPage),
    Button(&'static str, SettingsAction),
    Danger(&'static str, SettingsAction),
    /// Account banner: avatar, name, administrator flag.
    Profile(Option<Pixmap>, String, bool),
    Pick(String, SettingsAction),
    /// One option of a list, ticked when selected.
    Check(String, bool, SettingsAction),
    App(AppItem, usize),
    /// A live Wi-Fi (`true`) or Bluetooth entry with its badge.
    Device(LiveRow, usize, bool),
    Legend,
    /// Path, size and share of the largest entry.
    Size(String, String, f32),
    Disk { title: String, free: u64, total: u64, usage: Option<[u64; 4]> },
    /// Coloured dot, label and size.
    Amount([u8; 3], &'static str, String),
    Slider(&'static str, u32),
    /// Picture of the screen at its current size.
    Screen(i32, i32),
    Live(LiveRow, usize),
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
            Self::App(..) => 46.0,
            Self::Device(..) => 56.0,
            Self::Legend => 40.0,
            Self::Size(..) => 56.0,
            Self::Disk { .. } => 112.0,
            Self::Slider(..) => 80.0,
            Self::Screen(..) => 180.0,
            Self::Profile(..) => 208.0,
            _ => 48.0,
        }
    }
}

fn cards(model: &SettingsModel) -> Vec<Vec<Row>> {
    let mut list = static_cards(model);
    let mut index = 0;
    for card in &model.live {
        // The time zones live in their own sub-page; link to it here.
        if model.page == SettingsPage::Language && card.iter().all(|row| row.on.is_none()) && !card.is_empty() {
            index += card.len();
            let zone = card.iter().find(|row| row.value == "✓").map_or_else(String::new, |row| row.label.clone());
            list.push(vec![link(SubPage::Timezone, zone)]);
        } else if !card.is_empty() {
            list.push(card.iter().map(|row| {
                index += 1;
                let device = matches!(model.page, SettingsPage::Wlan | SettingsPage::Bluetooth) && row.on.is_none();
                if device {
                    Row::Device(row.clone(), index - 1, model.page == SettingsPage::Wlan)
                } else {
                    Row::Live(row.clone(), index - 1)
                }
            }).collect());
        }
    }
    // The switch (WLAN, Bluetooth) or the device (Ethernet) leads, as in the reference layout.
    let fixed = list.len() - model.live.iter().filter(|card| !card.is_empty()).count();
    if fixed > 0 && list.len() > fixed {
        match model.page {
            SettingsPage::Wlan | SettingsPage::Bluetooth => list[..=fixed].rotate_left(fixed),
            SettingsPage::Network => list.rotate_left(fixed),
            _ => {}
        }
    }
    list
}

fn static_cards(model: &SettingsModel) -> Vec<Vec<Row>> {
    let minutes = |m: u32| if m == 0 { tr("从不").to_string() } else { format!("{m} min") };
    use SettingsAction as A;
    let config = &model.config;
    let system = &model.system;
    let unknown = || tr("不可用").to_string();
    match model.page {
        SettingsPage::Account => {
            let a = &model.account;
            let name = if a.info.display_name.is_empty() { a.info.user.clone() } else { a.info.display_name.clone() };
            let mut cards = vec![
                vec![Row::Profile(a.avatar.clone(), name.clone(), a.info.admin)],
                vec![
                    Row::Link(tr("显示名称").into(), name, SubPage::DisplayName),
                    link(SubPage::Avatar, String::new()),
                    link(SubPage::Password, "••••••".into()),
                ],
                vec![
                    Row::Info(tr("用户名"), a.info.user.clone()),
                    Row::Info(tr("主目录"), a.info.home.clone()),
                    Row::Info("Shell", a.info.shell.clone()),
                    Row::Info("UID", a.info.uid.clone()),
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
        SettingsPage::Wlan => {
            let value = "•".repeat(model.account.wifi.chars().count());
            vec![
                vec![text_field(model, tr("WLAN 密码"), value, ImeField::WifiPassword)],
                vec![link(SubPage::HiddenWifi, String::new())],
            ]
        }
        SettingsPage::Network => vec![vec![
            text_field(model, tr("IP地址/前缀"), model.account.ip.clone(), ImeField::IpAddress),
            text_field(model, tr("网关"), model.account.gateway.clone(), ImeField::Gateway),
            Row::Button(tr("设置IP地址"), A::ApplyStaticIp),
        ]],
        SettingsPage::Bluetooth => {
            let on = model.live.iter().flatten().next().is_some_and(|row| row.on == Some(true));
            if on {
                vec![vec![link(SubPage::PairBluetooth, String::new())]]
            } else {
                Vec::new()
            }
        }
        SettingsPage::Distributed
        | SettingsPage::Permissions | SettingsPage::Update => Vec::new(),
        SettingsPage::Security => vec![
            vec![Row::Link(tr("登录选项").into(), String::new(), SubPage::Login)],
            vec![dropdown(tr("无操作时锁定"), Number::Lock, config.session.lock_minutes, &[0, 1, 2, 3, 5, 10, 15, 30, 60, 120], minutes)],
        ],
        SettingsPage::Reset => sub_cards(model, SubPage::Reset),
        SettingsPage::Display => vec![vec![
            Row::Screen(system.resolution.unwrap_or((16, 9)).0, system.resolution.unwrap_or((16, 9)).1),
        ], vec![
            link(SubPage::Resolution, system.resolution.map_or_else(unknown, |(w, h)| {
                format!("{w} × {h} ({})", aspect_label(w, h))
            })),
            dropdown(tr("无操作时关闭屏幕"), Number::ScreenOff, config.session.screen_off_minutes, &[0, 1, 2, 3, 5, 10, 15, 30, 60, 120], minutes),
        ], vec![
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
                Row::Slider(tr("音量"), percent),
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
            link(SubPage::Theme, String::new()),
            link(SubPage::Wallpaper, String::new()),
            link(SubPage::Taskbar, String::new()),
            link(SubPage::AppGrid, format!("{} × {}", config.launcher.columns, config.launcher.rows)),
            Row::Toggle(tr("减少动态效果"), config.appearance.reduce_motion, A::ToggleReduceMotion),
        ]],
        SettingsPage::Accessibility => Vec::new(),
        SettingsPage::Apps => vec![model.apps.iter().enumerate()
            .map(|(index, app)| Row::App(app.clone(), index))
            .collect()],
        SettingsPage::Storage => match system.storage {
            Some((free, total)) => {
                let used = total.saturating_sub(free);
                let amounts = model.usage.map(|u| [u[0], u[1], u[2], u[3], used.saturating_sub(u.iter().sum())]);
                vec![
                    vec![Row::Legend],
                    vec![Row::Disk { title: system.device_name.clone(), free, total, usage: model.usage }],
                    STORAGE_KINDS.iter().enumerate().map(|(i, &(label, color))| {
                        let size = amounts.map_or_else(|| tr("正在计算…").into(), |a| format_bytes(a[i]));
                        Row::Amount(color, tr(label), size)
                    }).collect(),
                    vec![Row::Button(tr("管理存储空间"), A::Open(SubPage::LargeItems))],
                ]
            }
            None => vec![vec![Row::Note(tr("无法读取存储信息").into())]],
        },
        SettingsPage::Battery => vec![vec![
            dropdown(tr("无操作时关闭屏幕"), Number::ScreenOff, config.session.screen_off_minutes, &[0, 1, 2, 3, 5, 10, 15, 30, 60, 120], minutes),
            dropdown(tr("无操作时睡眠"), Number::Sleep, config.session.sleep_minutes, &[0, 5, 10, 15, 30, 60, 120, 240], minutes),
            link(SubPage::PowerButton, POWER_BUTTON_ACTIONS.iter()
                .find(|(action, _)| *action == config.session.power_button)
                .map_or_else(String::new, |(_, label)| tr(label).into())),
        ], if system.batteries.is_empty() {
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
        SettingsPage::Language => vec![vec![
            Row::Toggle(tr("24小时制"), !config.session.clock_12h, A::ToggleClock12h),
            Row::Link(tr("键盘").into(), model.ime.input_method.label().into(), SubPage::Keyboard),
        ], vec![link(SubPage::Language, current_language().label().into())]],
    }
}

fn text_field(model: &SettingsModel, label: &'static str, value: String, field: ImeField) -> Row {
    Row::TextField { label, value, placeholder: "", field, focused: model.ime_focus == field, cursor: model.ime_macro_cursor }
}

fn link(sub: SubPage, value: String) -> Row {
    Row::Link(sub.title().into(), value, sub)
}

/// The three editors opened from the account page.
fn account_cards(model: &SettingsModel, sub: SubPage) -> Vec<Vec<Row>> {
    use SettingsAction as A;
    let a = &model.account;
    let field = |label, value: &str, field: ImeField| {
        let value = if field.is_password() { "•".repeat(value.chars().count()) } else { value.into() };
        text_field(model, label, value, field)
    };
    let mut cards = match sub {
        SubPage::DisplayName => vec![vec![
            field(tr("显示名称"), &a.name, ImeField::DisplayName),
            Row::Button(tr("保存"), A::SaveDisplayName),
        ]],
        SubPage::Avatar => {
            let mut list = Vec::new();
            if !a.candidates.is_empty() {
                list.push(a.candidates.iter().enumerate().map(|(i, path)| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    Row::Pick(name, A::UseAvatar(i))
                }).collect());
            }
            list.push(vec![
                field(tr("图片路径"), &a.path, ImeField::AvatarPath),
                Row::Button(tr("使用此图片"), A::SetAvatarFromPath),
            ]);
            if a.avatar.is_some() {
                list.push(vec![Row::Danger(tr("移除头像"), A::RemoveAvatar)]);
            }
            list.insert(0, vec![Row::Profile(a.avatar.clone(), a.info.display_name.clone(), a.info.admin)]);
            list
        }
        _ => vec![vec![
            field(tr("当前密码"), &a.old, ImeField::OldPassword),
            field(tr("新密码"), &a.new, ImeField::NewPassword),
            field(tr("确认新密码"), &a.confirm, ImeField::ConfirmPassword),
            Row::Button(tr("修改密码"), A::ChangePassword),
        ]],
    };
    if !a.message.is_empty() {
        cards.insert(0, vec![Row::Note(a.message.clone())]);
    }
    cards
}

fn dropdown(label: &'static str, number: Number, current: u32, values: &[u32], show: impl Fn(u32) -> String) -> Row {
    let mut list = values.to_vec();
    // Keep a hand-edited value selectable.
    if !list.contains(&current) {
        list.push(current);
        list.sort_unstable();
    }
    let options = list.into_iter()
        .map(|v| (show(v), v == current, SettingsAction::SetValue(number, v)))
        .collect();
    Row::Dropdown(label, show(current), options)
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
                    dropdown(tr("图标大小"), Number::IconSize, config.taskbar.icon_size as u32, &[28, 32, 36, 40, 44, 48], |v: u32| v.to_string()),
                    dropdown(tr("不透明度"), Number::Opacity, (config.taskbar.opacity * 100.0).round() as u32, &[35, 50, 60, 70, 80, 90, 100], |v: u32| format!("{v}%")),
                ],
            ]
        }
        SubPage::AppGrid => vec![vec![
            dropdown(tr("应用列表列数"), Number::Columns, config.launcher.columns as u32, &[4, 5, 6, 7, 8, 9, 10], |v: u32| v.to_string()),
            dropdown(tr("应用列表行数"), Number::Rows, config.launcher.rows as u32, &[3, 4, 5, 6, 7, 8], |v: u32| v.to_string()),
        ]],
        SubPage::Reset => vec![vec![
            Row::Note(tr("固定的应用和语言会保留").into()),
            Row::Button(tr("恢复默认设置"), A::ResetDefaults),
        ]],
        SubPage::Login => vec![vec![
            Row::Note(tr("使用本地账户密码登录和解锁").into()),
            Row::Button(tr("修改密码"), A::Select(SettingsPage::Account)),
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
        SubPage::Resolution => resolution_cards(model),
        SubPage::Language => vec![Language::ALL.into_iter()
            .filter(|&language| language != Language::System)
            .map(|language| {
                // An unset language shows the one actually in use.
                Row::Check(language.label().into(), current_language() == language, A::SetLanguage(language))
            })
            .collect()],
        SubPage::Timezone => {
            // Indices count across all live cards, as `live_action` expects.
            let mut rows = Vec::new();
            for (index, row) in model.live.iter().flatten().enumerate() {
                if row.on.is_none() {
                    rows.push(Row::Live(row.clone(), index));
                }
            }
            vec![rows]
        }
        SubPage::LargeItems => match &model.large {
            None => vec![vec![Row::Note(tr("正在计算…").into())]],
            Some(items) if items.is_empty() => vec![vec![Row::Note(tr("无法读取存储信息").into())]],
            Some(items) => {
                let biggest = items[0].1.max(1) as f32;
                vec![items.iter()
                    .map(|(path, size)| Row::Size(path.clone(), format_bytes(*size), *size as f32 / biggest))
                    .collect()]
            }
        },
        SubPage::DisplayName | SubPage::Avatar | SubPage::Password => account_cards(model, sub),
        SubPage::App(index) => match model.apps.get(index) {
            Some(app) => {
                let mut remove = Vec::new();
                if app.removal == Removal::System {
                    remove.push(Row::Note(tr("系统应用，无法卸载").into()));
                } else if !model.confirm_remove {
                    remove.push(Row::Danger(tr("卸载"), A::AskRemove));
                } else {
                    let hint = if app.removal == Removal::Entry { tr("仅删除快捷方式") } else { tr("确定要卸载此应用吗？") };
                    remove.push(Row::Note(hint.into()));
                    if app.removal.needs_password() {
                        let dots = "•".repeat(model.account.remove_password.chars().count());
                        remove.push(text_field(model, tr("当前密码"), dots, ImeField::RemovePassword));
                    }
                    if !model.busy {
                        remove.push(Row::Danger(tr("确认卸载"), A::ConfirmRemove(index)));
                        remove.push(Row::Button(tr("取消"), A::CancelRemove));
                    }
                }
                if let Some(status) = &model.status {
                    remove.push(Row::Note(status.clone()));
                }
                vec![
                    vec![Row::App(app.clone(), index)],
                    vec![Row::Info(tr("版本"), if app.version.is_empty() { tr("不可用").into() } else { app.version.clone() })],
                    vec![Row::Button(tr("打开"), A::LaunchItem(index))],
                    remove,
                ]
            }
            None => Vec::new(),
        },
        SubPage::PowerButton => vec![POWER_BUTTON_ACTIONS
            .iter()
            .map(|&(action, label)| {
                Row::Check(tr(label).into(), config.session.power_button == action, A::SetPowerButton(action))
            })
            .collect()],
        SubPage::HiddenWifi => {
            let form = &model.account;
            let security = [
                (tr("无"), WifiSecurity::Open),
                ("WPA2", WifiSecurity::Wpa2),
                ("WPA3", WifiSecurity::Wpa3),
            ]
            .map(|(label, value)| (label, form.hidden_security == value, A::SetWifiSecurity(value)));
            let mut fields = vec![
                text_field(model, tr("网络名称 (SSID)"), form.hidden_ssid.clone(), ImeField::HiddenSsid),
                Row::Choice(tr("安全性"), security.to_vec()),
            ];
            if form.hidden_security != WifiSecurity::Open {
                let masked = "•".repeat(form.hidden_password.chars().count());
                fields.push(text_field(model, tr("密码"), masked, ImeField::HiddenPassword));
            }
            fields.push(Row::Button(tr("连接"), A::ConnectHiddenWifi));
            let mut cards = vec![fields];
            if let Some(status) = &model.status {
                cards.push(vec![Row::Note(status.clone())]);
            }
            cards
        }
        SubPage::PairBluetooth => {
            let mut cards = vec![vec![Row::Note(
                model.status.clone().unwrap_or_else(|| tr("请将设备设为配对模式").into()),
            )]];
            if !model.found_devices.is_empty() {
                cards.push(model.found_devices.iter().enumerate()
                    .map(|(index, (_, name))| Row::Pick(name.clone(), A::PairDevice(index)))
                    .collect());
            }
            if !model.busy {
                cards.push(vec![Row::Button(tr("重新搜索"), A::ScanBluetooth)]);
            }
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

/// Aspect ratios first, then the sizes that share the current one.
fn resolution_cards(model: &SettingsModel) -> Vec<Vec<Row>> {
    use SettingsAction as A;
    if model.nested || model.modes.is_empty() {
        return vec![vec![Row::Note(tr("嵌套窗口模式下无法更改分辨率").into())]];
    }
    let current = model.system.resolution.unwrap_or_default();
    let shape = aspect_label(current.0, current.1);
    let mut ratios: Vec<(String, (i32, i32))> = Vec::new();
    // `modes` is largest first, so each ratio keeps its largest size.
    for &(w, h) in &model.modes {
        let label = aspect_label(w, h);
        if !ratios.iter().any(|(known, _)| *known == label) {
            ratios.push((label, (w, h)));
        }
    }
    let auto = model.config.display == DisplayConfig::default();
    let mut sizes = vec![Row::Check(tr("自动（推荐）").into(), auto, A::SetResolution(0, 0))];
    sizes.extend(model.modes.iter().filter(|&&(w, h)| aspect_label(w, h) == shape).map(|&(w, h)| {
        Row::Check(format!("{w} × {h}"), !auto && (w, h) == current, A::SetResolution(w as u32, h as u32))
    }));
    let ratios = ratios
        .into_iter()
        .map(|(label, (w, h))| {
            let selected = label == shape;
            let size = if selected { current } else { (w, h) };
            Row::Check(
                format!("{} {label}", tr("屏幕比例")),
                selected,
                A::SetResolution(size.0 as u32, size.1 as u32),
            )
        })
        .collect();
    vec![ratios, sizes]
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

/// Round avatar, with a placeholder person when there is no picture.
fn avatar_circle(pixmap: &mut Pixmap, image: Option<&Pixmap>, cx: f32, cy: f32, r: f32, t: &Theme, fonts: &Fonts) {
    paint::fill_circle(pixmap, cx, cy, r, t.control);
    let Some(image) = image else {
        symbols::draw(pixmap, Symbol::User, cx, cy, r * 1.1, t.muted, fonts);
        return;
    };
    if let (Some(mut mask), Some(circle)) = (
        jiuxiao_gfx::Mask::new(pixmap.width(), pixmap.height()),
        jiuxiao_gfx::PathBuilder::from_circle(cx, cy, r),
    ) {
        mask.fill_path(&circle, jiuxiao_gfx::FillRule::Winding, true, Transform::identity());
        let scale = r * 2.0 / image.width().max(1) as f32;
        let paint = PixmapPaint { quality: jiuxiao_gfx::FilterQuality::Bilinear, ..Default::default() };
        pixmap.draw_pixmap(0, 0, image.as_ref(), &paint,
            Transform::from_row(scale, 0.0, 0.0, scale, cx - r, cy - r), Some(&mask));
    }
}

/// Painting surface for one region, collecting hit boxes in window space.
struct Canvas<'a> {
    pixmap: &'a mut Pixmap,
    hits: &'a mut Vec<SettingsHit>,
    fonts: &'a Fonts,
    scale: f32,
    text_cursor_rect: Option<(f32, f32, f32, f32)>,
    /// Label of the open drop-down, and its list to draw above the cards.
    menu: Option<&'static str>,
    popup: Option<(f32, f32, Vec<(String, bool, SettingsAction)>)>,
}

impl Canvas<'_> {
    fn draw_popup(&mut self, t: &Theme, accent: Color, hover: Option<SettingsAction>) {
        let Some((x, mid, options)) = self.popup.take() else { return };
        let item = 32.0;
        let height = options.len() as f32 * item + 12.0;
        let limit = self.pixmap.height() as f32;
        // Drop down when there is room, otherwise open upwards.
        let y = if mid + 20.0 + height <= limit { mid + 20.0 } else { (mid - 20.0 - height).max(0.0) };
        self.rect(x - 1.0, y - 1.0, 152.0, height + 2.0, 13.0, t.line);
        self.rect(x, y, 150.0, height, 12.0, t.card);
        let mut row_y = y + 6.0;
        for (label, selected, action) in options {
            if selected || hover == Some(action) {
                let fill = if hover == Some(action) { with_alpha(accent, 48) } else { t.control };
                self.rect(x + 6.0, row_y + 1.0, 138.0, item - 2.0, 8.0, fill);
            }
            let color = if selected { accent } else { t.text };
            self.text(FontWeight::Medium, &label, x + 16.0, row_y + item * 0.5, 13.0, color, TextAlign::Left, 118.0);
            self.hit(x, row_y, 150.0, item, action);
            row_y += item;
        }
    }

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
            Row::Danger(label, action) => {
                let red = rgba([229, 72, 77], 255);
                if hover == Some(*action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, with_alpha(red, 30));
                }
                self.text(FontWeight::SemiBold, label, x + w * 0.5, mid, 13.5, red, TextAlign::Center, w - 36.0);
                self.hit(x, y, w, row.height(), *action);
            }
            Row::Profile(image, name, admin) => {
                let cx = x + w * 0.5;
                let open = SettingsAction::Open(SubPage::Avatar);
                self.rect(x + 6.0, y + 2.0, w - 12.0, 86.0, 14.0, with_alpha(accent, 48));
                let ring = if hover == Some(open) { accent } else { t.card };
                paint::fill_circle(self.pixmap, cx, y + 86.0, 48.0, ring);
                avatar_circle(self.pixmap, image.as_ref(), cx, y + 86.0, 44.0, t, self.fonts);
                self.hit(cx - 48.0, y + 38.0, 96.0, 96.0, open);
                self.text(FontWeight::SemiBold, name, cx, y + 154.0, 21.0, t.text, TextAlign::Center, w - 36.0);
                let role = if *admin { tr("管理员") } else { tr("标准用户") };
                self.rect(cx - 64.0, y + 173.0, 128.0, 24.0, 12.0, with_alpha(accent, 32));
                self.text(FontWeight::Medium, role, cx, y + 185.0, 12.0, accent, TextAlign::Center, 116.0);
            }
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
            Row::Live(item, index) => {
                let action = SettingsAction::Live(*index);
                let active = !item.cmd.is_empty();
                if active && hover == Some(action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::Medium, &item.label, left, mid, 13.5, t.text, TextAlign::Left, w * 0.55);
                if let Some(on) = item.on {
                    let tx = right - 40.0;
                    self.rect(tx, mid - 11.0, 40.0, 22.0, 11.0, if on { accent } else { t.control });
                    paint::fill_circle(self.pixmap, if on { tx + 29.0 } else { tx + 11.0 }, mid, 8.5, rgba([255, 255, 255], 255));
                } else {
                    self.text(FontWeight::Regular, &item.value, right, mid, 13.0, t.muted, TextAlign::Right, w * 0.38);
                }
                if active {
                    self.hit(x, y, w, row.height(), action);
                }
            }
            Row::Pick(name, action) => {
                if hover == Some(*action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::Regular, name, left, mid, 13.0, t.text, TextAlign::Left, w - 36.0);
                self.hit(x, y, w, row.height(), *action);
            }
            Row::Check(label, selected, action) => {
                if hover == Some(*action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w - 80.0);
                if *selected {
                    paint::draw_line(self.pixmap, right - 14.0, mid, right - 9.0, mid + 5.0, accent, 2.0);
                    paint::draw_line(self.pixmap, right - 9.0, mid + 5.0, right, mid - 5.0, accent, 2.0);
                }
                self.hit(x, y, w, row.height(), *action);
            }
            Row::App(app, index) => {
                if hover == Some(SettingsAction::Open(SubPage::App(*index))) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                self.pixmap.draw_pixmap(left as i32, (mid - 14.0) as i32, app.icon.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                self.text(FontWeight::Medium, &app.name, left + 40.0, mid, 13.5, t.text, TextAlign::Left, w * 0.55);
                if !app.version.is_empty() {
                    self.text(FontWeight::Regular, &trf("版本 {0}", &[&app.version]), right - 16.0, mid, 12.5, t.muted, TextAlign::Right, w * 0.3);
                }
                paint::draw_line(self.pixmap, right - 6.0, mid - 5.0, right - 1.0, mid, t.muted, 1.4);
                paint::draw_line(self.pixmap, right - 1.0, mid, right - 6.0, mid + 5.0, t.muted, 1.4);
                self.hit(x, y, w, row.height(), SettingsAction::Open(SubPage::App(*index)));
            }
            Row::Device(item, index, wifi) => {
                let action = SettingsAction::Live(*index);
                if hover == Some(action) {
                    self.rect(x + 4.0, y + 2.0, w - 8.0, row.height() - 4.0, 12.0, t.hover);
                }
                paint::fill_circle(self.pixmap, left + 16.0, mid, 16.0, with_alpha(accent, 36));
                self.symbol(if *wifi { Symbol::Wifi } else { Symbol::Bluetooth }, left + 16.0, mid, 17.0, accent);
                self.text(FontWeight::Medium, &item.label, left + 44.0, mid, 13.5, t.text, TextAlign::Left, w * 0.5);
                match item.value.strip_suffix('%').and_then(|v| v.parse::<u32>().ok()) {
                    // Signal strength as four bars.
                    Some(signal) => for bar in 0..4 {
                        let height = 5.0 + bar as f32 * 4.0;
                        let color = if signal > bar * 25 { t.text } else { t.control };
                        self.rect(right - 26.0 + bar as f32 * 7.0, mid + 8.0 - height, 4.0, height, 2.0, color);
                    },
                    None => self.text(FontWeight::Medium, &item.value, right, mid, 12.5, accent, TextAlign::Right, w * 0.3),
                }
                self.hit(x, y, w, row.height(), action);
            }
            Row::Size(path, size, share) => {
                self.text(FontWeight::Medium, path, left, mid - 9.0, 13.0, t.text, TextAlign::Left, w - 140.0);
                self.text(FontWeight::Regular, size, right, mid - 9.0, 12.5, t.muted, TextAlign::Right, 96.0);
                let full = right - left;
                self.rect(left, mid + 9.0, full, 5.0, 2.5, t.control);
                self.rect(left, mid + 9.0, (full * share).max(5.0), 5.0, 2.5, accent);
            }
            Row::Legend => {
                let step = (w - 36.0) / STORAGE_KINDS.len() as f32;
                for (i, (label, color)) in STORAGE_KINDS.iter().enumerate() {
                    let cx = left + i as f32 * step;
                    paint::fill_circle(self.pixmap, cx + 6.0, mid, 6.0, rgba(*color, 255));
                    self.text(FontWeight::Regular, tr(label), cx + 18.0, mid, 12.5, t.text, TextAlign::Left, step - 22.0);
                }
            }
            Row::Disk { title, free, total, usage } => {
                self.symbol(Symbol::Monitor, left + 10.0, y + 22.0, 20.0, t.text);
                self.text(FontWeight::SemiBold, title, left + 28.0, y + 22.0, 14.0, t.text, TextAlign::Left, w - 70.0);
                let used = total.saturating_sub(*free);
                let available = format!("{}  {}", tr("系统磁盘"), trf("可用 {0}", &[&format_bytes(*free)]));
                self.text(FontWeight::Regular, &available, left, y + 58.0, 12.5, t.text, TextAlign::Left, w * 0.5);
                let amount = trf("已使用 {0} / {1}", &[&format_bytes(used), &format_bytes(*total)]);
                self.text(FontWeight::Regular, &amount, right, y + 58.0, 12.0, t.muted, TextAlign::Right, w * 0.45);
                let (bar_y, bar_w) = (y + 80.0, w - 36.0);
                let width = |bytes: u64| bar_w * (bytes as f64 / (*total).max(1) as f64).min(1.0) as f32;
                self.rect(left, bar_y, bar_w, 12.0, 6.0, t.control);
                self.rect(left, bar_y, width(used), 12.0, 6.0, rgba(STORAGE_KINDS[4].1, 255));
                // Categories are painted over the "other" base, left to right.
                let mut sx = left;
                for (bytes, (_, color)) in usage.iter().flatten().zip(STORAGE_KINDS) {
                    let segment = width(*bytes).min(left + width(used) - sx);
                    if segment >= 1.0 {
                        let radius = if sx == left { 6.0_f32.min(segment / 2.0) } else { 0.0 };
                        self.rect(sx, bar_y, segment, 12.0, radius, rgba(color, 255));
                        sx += segment;
                    }
                }
            }
            Row::Amount(color, label, size) => {
                paint::fill_circle(self.pixmap, left + 6.0, mid, 6.0, rgba(*color, 255));
                self.text(FontWeight::Medium, label, left + 22.0, mid, 13.5, t.text, TextAlign::Left, w * 0.5);
                self.text(FontWeight::Regular, size, right, mid, 13.0, t.muted, TextAlign::Right, w * 0.35);
            }
            Row::Slider(label, percent) => {
                self.text(FontWeight::Medium, label, left, y + 22.0, 13.5, t.text, TextAlign::Left, w * 0.5);
                self.text(FontWeight::Regular, &format!("{percent}%"), right, y + 22.0, 13.0, t.muted, TextAlign::Right, 60.0);
                let (track_y, track_w) = (y + 52.0, w - 36.0);
                let filled = track_w * (*percent).min(100) as f32 / 100.0;
                self.rect(left, track_y - 3.0, track_w, 6.0, 3.0, t.control);
                self.rect(left, track_y - 3.0, filled, 6.0, 3.0, accent);
                paint::fill_circle(self.pixmap, left + filled, track_y, 9.0, rgba([255, 255, 255], 255));
                paint::stroke_circle(self.pixmap, left + filled, track_y, 9.0, accent, 2.0);
                for step in 0..=20u32 {
                    let cx = left + track_w * step as f32 / 20.0;
                    self.hit(cx - track_w / 40.0, track_y - 14.0, track_w / 20.0, 28.0, SettingsAction::SetVolume(step * 5));
                }
            }
            Row::Screen(sw, sh) => {
                let fit = (260.0 / *sw as f32).min(130.0 / *sh as f32);
                let (mw, mh) = (*sw as f32 * fit, *sh as f32 * fit);
                let (mx, top) = (x + (w - mw) / 2.0, y + 14.0);
                self.rect(mx - 5.0, top - 5.0, mw + 10.0, mh + 10.0, 10.0, rgba([40, 44, 52], 255));
                self.rect(mx, top, mw, mh, 5.0, accent);
                self.text(FontWeight::SemiBold, &format!("{sw} × {sh}"), x + w / 2.0, top + mh / 2.0, 14.0, rgba([255, 255, 255], 255), TextAlign::Center, mw - 10.0);
                self.rect(x + w / 2.0 - 30.0, top + mh + 12.0, 60.0, 6.0, 3.0, t.muted);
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
            Row::Dropdown(label, value, options) => {
                let action = SettingsAction::ToggleMenu(*label);
                let open = self.menu == Some(*label);
                self.text(FontWeight::Medium, label, left, mid, 13.5, t.text, TextAlign::Left, w - 210.0);
                let bx = right - 150.0;
                let fill = if open || hover == Some(action) { with_alpha(accent, 40) } else { t.control };
                self.rect(bx, mid - 16.0, 150.0, 32.0, 10.0, fill);
                self.text(FontWeight::Medium, value, bx + 14.0, mid, 13.0, t.text, TextAlign::Left, 104.0);
                let (cx, tip) = (right - 18.0, if open { -3.0 } else { 3.0 });
                paint::draw_line(self.pixmap, cx - 5.0, mid - tip, cx, mid + tip, t.muted, 1.6);
                paint::draw_line(self.pixmap, cx, mid + tip, cx + 5.0, mid - tip, t.muted, 1.6);
                self.hit(bx, mid - 16.0, 150.0, 32.0, action);
                if open {
                    self.popup = Some((bx, mid, options.clone()));
                }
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
    let mut canvas = Canvas { pixmap: &mut pixmap, hits: &mut hits, fonts, scale, text_cursor_rect: None, menu: model.menu, popup: None };
    canvas.hit(0.0, 0.0, w, HEADER_HEIGHT as f32, SettingsAction::Drag);

    // Sidebar: window label, account card, categories.
    canvas.rect(20.0, 18.0, 22.0, 22.0, 7.0, rgba([108, 116, 132], 255));
    canvas.symbol(Symbol::Settings, 31.0, 29.0, 15.0, rgba([255, 255, 255], 255));
    canvas.text(FontWeight::SemiBold, tr("设置"), 52.0, 29.0, 15.0, t.text, TextAlign::Left, side - 70.0);

    canvas.rect(14.0, 52.0, side - 28.0, 32.0, 10.0, t.control);
    let query = model.account.search.to_lowercase();
    let shown = if query.is_empty() { tr("搜索") } else { model.account.search.as_str() };
    canvas.text(FontWeight::Regular, shown, 28.0, 68.0, 13.0, if query.is_empty() { t.muted } else { t.text }, TextAlign::Left, side - 56.0);
    canvas.hit(14.0, 52.0, side - 28.0, 32.0, SettingsAction::FocusImeField(ImeField::Search));

    let account = SettingsAction::Select(SettingsPage::Account);
    if model.page == SettingsPage::Account {
        canvas.rect(12.0, 92.0, side - 24.0, 52.0, 14.0, t.selected);
    } else if model.hover == Some(account) {
        canvas.rect(12.0, 92.0, side - 24.0, 52.0, 14.0, t.hover);
    }
    avatar_circle(canvas.pixmap, model.account.avatar.as_ref(), 42.0, 118.0, 22.0, &t, fonts);
    canvas.hit(12.0, 92.0, side - 24.0, 52.0, SettingsAction::Select(SettingsPage::Account));
    let name = if model.account.info.display_name.is_empty() { &model.system.user_name } else { &model.account.info.display_name };
    canvas.text(FontWeight::SemiBold, name, 74.0, 109.0, 16.0, t.text, TextAlign::Left, side - 86.0);
    canvas.text(FontWeight::Regular, tr("本地账户"), 74.0, 130.0, 11.5, t.muted, TextAlign::Left, side - 86.0);

    let list_top = 150.0;
    let row_h = 36.0;
    let list_h = (height - list_top as i32 - 8).max(1);
    let mut list = Pixmap::new(SIDEBAR_WIDTH as u32, list_h as u32)?;
    let mut list_hits = Vec::new();
    let side_max_scroll;
    {
        let mut nav = Canvas { pixmap: &mut list, hits: &mut list_hits, fonts, scale, text_cursor_rect: None, menu: model.menu, popup: None };
        let mut y = -model.side_scroll;
        for page in SettingsPage::ALL {
            if !page.title().to_lowercase().contains(&query) {
                continue;
            }
            let action = SettingsAction::Select(page);
            if model.page == page {
                nav.rect(12.0, y + 1.0, side - 24.0, row_h - 2.0, 13.0, t.selected);
            } else if model.hover == Some(action) {
                nav.rect(12.0, y + 1.0, side - 24.0, row_h - 2.0, 13.0, t.hover);
            }
            let (symbol, color) = page.badge();
            let cy = y + row_h * 0.5;
            paint::fill_circle(nav.pixmap, 34.0, cy, 12.0, rgba(color, 255));
            nav.symbol(symbol, 34.0, cy, 14.0, rgba([255, 255, 255], 255));
            nav.text(FontWeight::Medium, page.title(), 56.0, cy, 13.5, t.text, TextAlign::Left, side - 76.0);
            nav.hit(12.0, y, side - 24.0, row_h, action);
            y += row_h;
            use SettingsPage as P;
            if query.is_empty() && matches!(page, P::Distributed | P::Language | P::Permissions | P::Security) {
                paint::draw_line(nav.pixmap, 24.0, y + 4.0, side - 24.0, y + 4.0, t.line, 1.0);
                y += 8.0;
            }
        }
        side_max_scroll = (y + model.side_scroll - list_h as f32).max(0.0);
    }
    canvas.pixmap.draw_pixmap(0, list_top as i32, list.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    for mut hit in list_hits {
        let top = hit.y.max(0);
        let bottom = (hit.y + hit.height).min(list_h);
        if bottom > top {
            hit.y = top + list_top as i32;
            hit.height = bottom - top;
            canvas.hits.push(hit);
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
        let mut body = Canvas { pixmap: &mut pane, hits: &mut pane_hits, fonts, scale, text_cursor_rect: None, menu: model.menu, popup: None };
        let mut y = -model.scroll;
        if model.page == SettingsPage::About && model.sub.is_none() {
            hero(&mut body, card_x, y, card_w, dark, accent);
            y += 176.0 + 12.0;
        }
        let mut list = match model.sub {
            Some(sub) => sub_cards(model, sub),
            None => cards(model),
        };
        if let Some(seconds) = model.revert_seconds {
            list.insert(0, vec![
                Row::Note(trf("保留此分辨率？{0} 秒后还原", &[&seconds])),
                Row::Button(tr("保留"), SettingsAction::KeepResolution),
                Row::Button(tr("还原"), SettingsAction::RevertResolution),
            ]);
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
        body.draw_popup(&t, accent, model.hover);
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
    Some(SettingsFrame { pixmap, hits, max_scroll, side_max_scroll, text_cursor_rect })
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
            let frame = render(&model(page), 960, 900, &fonts).unwrap();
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
    fn display_power_and_device_pages_offer_their_actions() {
        use SettingsAction as A;
        let fonts = Fonts::new();
        let actions = |m: &SettingsModel| -> Vec<SettingsAction> {
            render(m, 980, 900, &fonts).unwrap().hits.iter().map(|h| h.action).collect()
        };
        let mut m = model(SettingsPage::Display);
        m.modes = vec![(1920, 1080), (1600, 900), (1280, 800), (1024, 768)];
        m.system.resolution = Some((1920, 1080));
        m.sub = Some(SubPage::Resolution);
        let shown = actions(&m);
        assert!(shown.contains(&A::SetResolution(1600, 900)));
        // Another ratio is offered at its largest size; its other sizes are hidden.
        assert!(shown.contains(&A::SetResolution(1024, 768)));
        m.revert_seconds = Some(10);
        assert!(actions(&m).contains(&A::KeepResolution));
        m.revert_seconds = None;

        m.sub = Some(SubPage::PowerButton);
        assert!(actions(&m).contains(&A::SetPowerButton(PowerButtonAction::Menu)));
        m.sub = Some(SubPage::HiddenWifi);
        assert!(actions(&m).contains(&A::ConnectHiddenWifi));
        m.sub = Some(SubPage::PairBluetooth);
        m.found_devices = vec![("AA:BB".into(), "Speaker".into())];
        assert!(actions(&m).contains(&A::PairDevice(0)));
    }

    #[test]
    fn new_settings_persist_and_stay_in_range() {
        let mut config = JiuXiaoConfig::default();
        assert!(!apply(SettingsAction::AdjustScreenOffMinutes(-1), &mut config));
        assert!(apply(SettingsAction::AdjustScreenOffMinutes(1), &mut config));
        assert!(apply(SettingsAction::SetPowerButton(PowerButtonAction::ScreenOff), &mut config));
        assert!(apply(SettingsAction::SetResolution(1280, 800), &mut config));
        assert_eq!(aspect_label(1366, 768), "16:9");
        assert_eq!(aspect_label(1280, 800), "16:10");
        assert_eq!(aspect_label(1280, 768), "5:3");
    }

    #[test]
    fn formats_capacity() {
        assert_eq!(format_bytes(6 << 30), "6.00 GB");
        assert_eq!(format_bytes(512 << 30), "512 GB");
    }
}
