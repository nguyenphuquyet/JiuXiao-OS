//! Interaction model for the shared window chrome.
//!
//! `WindowChromeState` is plain data. Rendering produces hit regions whose
//! actions the host application interprets; this crate never performs window
//! management or file-system side effects.

use jiuxiao_core::i18n::{self, tr, trf, Language};
use super::icons::ChromeGlyph;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabIcon {
    Home,
    Folder,
    Document,
    SmartFolder,
    Trash,
    App(String),
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeTab {
    pub title: String,
    pub icon: TabIcon,
    pub closeable: bool,
}

impl ChromeTab {
    pub fn home(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            icon: TabIcon::Home,
            closeable: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarAction {
    New,
    NewFolder,
    Cut,
    Copy,
    Paste,
    Rename,
    Share,
    Delete,
    Select,
    Sort,
    View,
    More,
    Preview,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarItem {
    pub action: ToolbarAction,
    pub label: Option<String>,
    pub icon: Option<ChromeGlyph>,
    pub enabled: bool,
    pub chevron: bool,
    /// Width in logical pixels. The default set uses the measured reference
    /// widths; callers may provide their own items with any width.
    pub width: f32,
    pub gap_after: f32,
    pub right_aligned: bool,
}

impl ToolbarItem {
    pub fn icon(
        action: ToolbarAction,
        icon: ChromeGlyph,
        enabled: bool,
        width: f32,
    ) -> Self {
        Self {
            action,
            label: None,
            icon: Some(icon),
            enabled,
            chevron: false,
            width,
            gap_after: 8.0,
            right_aligned: false,
        }
    }

    pub fn labeled(
        action: ToolbarAction,
        label: impl Into<String>,
        icon: Option<ChromeGlyph>,
        enabled: bool,
        chevron: bool,
        width: f32,
    ) -> Self {
        Self {
            action,
            label: Some(label.into()),
            icon,
            enabled,
            chevron,
            width,
            gap_after: 12.0,
            right_aligned: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChromeFocus {
    None,
    Address,
    Search,
    /// A field the application draws itself, such as a dialog's file name.
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChromeAction {
    ActivateTab(usize),
    CloseTab(usize),
    NewTab,
    ToggleTabMenu,
    ActivateHiddenTab(usize),
    BeginWindowDrag,
    MinimizeWindow,
    ToggleMaximizeWindow,
    CloseWindow,
    Back,
    Forward,
    Up,
    Refresh,
    FocusAddress,
    FocusSearch,
    /// A folder in the address breadcrumbs: byte length of its path prefix.
    Breadcrumb(usize),
    ClearSearch,
    Toolbar(ToolbarAction),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowChromeState {
    pub dark: bool,
    pub tabs: Vec<ChromeTab>,
    pub active_tab: usize,
    pub address: String,
    /// Leading glyph for the address field. File Manager sets a folder glyph
    /// when the active tab shows a directory rather than Home.
    pub address_icon: ChromeGlyph,
    pub search: String,
    pub search_placeholder: String,
    /// Byte offsets into the focused field. They differ while text is selected.
    pub caret: usize,
    pub selection_anchor: usize,
    pub focus: ChromeFocus,
    pub hover: Option<ChromeAction>,
    pub pressed: Option<ChromeAction>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub can_go_up: bool,
    pub toolbar: Vec<ToolbarItem>,
    pub show_toolbar: bool,
    pub tab_menu_open: bool,
    /// True while the client is maximized or fullscreen: the whole surface
    /// fills the work area, so the client-side chrome must paint square
    /// corners instead of rounding the top of the window.
    pub square_corners: bool,
    /// Set for dialogs: a title and close button replace the tab strip.
    pub dialog_title: Option<String>,
}

impl Default for WindowChromeState {
    fn default() -> Self {
        Self {
            dark: false,
            tabs: vec![ChromeTab::home(tr("主页"))],
            active_tab: 0,
            address: tr("主页").into(),
            address_icon: ChromeGlyph::Home,
            search: String::new(),
            caret: 0,
            selection_anchor: 0,
            search_placeholder: trf("在 {0} 中搜索", &[&tr("主页")]),
            focus: ChromeFocus::None,
            hover: None,
            pressed: None,
            can_go_back: false,
            can_go_forward: false,
            can_go_up: false,
            toolbar: default_file_manager_toolbar(),
            show_toolbar: true,
            tab_menu_open: false,
            square_corners: false,
            dialog_title: None,
        }
    }
}

impl WindowChromeState {
    /// Reference File Manager toolbar. The first six edit actions are disabled
    /// because the reference has no selection; the host enables them when a
    /// real selection exists.
    pub fn default_file_manager_toolbar() -> Vec<ToolbarItem> {
        // Chinese keeps the reference geometry; longer words need more room.
        let (sort_width, preview_width) = match i18n::current() {
            Language::Vietnamese => (104.0, 136.0),
            Language::English => (88.0, 120.0),
            _ => (88.0, 100.0),
        };
        vec![
            ToolbarItem::labeled(
                ToolbarAction::New,
                tr("新建"),
                Some(ChromeGlyph::NewItem),
                true,
                true,
                104.0,
            ),
            ToolbarItem::icon(ToolbarAction::Cut, ChromeGlyph::Scissors, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Copy, ChromeGlyph::Copy, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Paste, ChromeGlyph::Paste, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Rename, ChromeGlyph::Rename, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Share, ChromeGlyph::Share, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Delete, ChromeGlyph::Delete, false, 44.0),
            ToolbarItem::icon(ToolbarAction::Select, ChromeGlyph::Select, true, 44.0),
            ToolbarItem::labeled(
                ToolbarAction::Sort,
                tr("排序"),
                Some(ChromeGlyph::Sort),
                true,
                true,
                sort_width,
            ),
            ToolbarItem::labeled(
                ToolbarAction::View,
                tr("查看"),
                Some(ChromeGlyph::View),
                true,
                true,
                100.0,
            ),
            ToolbarItem::icon(ToolbarAction::More, ChromeGlyph::More, true, 44.0),
            ToolbarItem {
                action: ToolbarAction::Preview,
                label: Some(tr("预览").into()),
                icon: Some(ChromeGlyph::Preview),
                enabled: true,
                chevron: false,
                width: preview_width,
                gap_after: 0.0,
                right_aligned: true,
            },
        ]
    }

    pub fn active_tab(&self) -> Option<&ChromeTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn toolbar_enabled(&self, action: ToolbarAction) -> bool {
        self.toolbar
            .iter()
            .find(|item| item.action == action)
            .is_some_and(|item| item.enabled)
    }
}

pub fn default_file_manager_toolbar() -> Vec<ToolbarItem> {
    WindowChromeState::default_file_manager_toolbar()
}
