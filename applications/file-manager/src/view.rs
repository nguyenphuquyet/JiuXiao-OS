//! Drawing for the native File Manager content area and app-local overlays.
//!
//! The window frame, tab strip, fields and toolbar come from
//! `jiuxiao_ui::window`; this module composes the content below it with the
//! same tokens, fonts and official HarmonyOS Symbol catalog.

use jiuxiao_core::i18n::{tr, trf};
use std::{fs, io::Read, path::PathBuf, sync::atomic::Ordering, time::SystemTime};

use jiuxiao_ui::{
    controls::{dialog, paint},
    symbols::{self, Symbol},
    themes::rgba,
    typography::{FontWeight, Fonts, TextAlign},
    window::{ChromeFrame, ChromeTheme, RectF},
};
use jiuxiao_gfx::{Color, IntSize, Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::{
    app::{
        Transfer,
        FileManagerApp, Menu, Prompt, PromptKind, SortKey, UiAction, UiHit, ViewMode,
    },
    fs::{
        Conflict,
        drives, human_size, is_previewable_text, quick_access, FileCategory, FileKind, Location,
    },
};

const SIDEBAR_ROW_HEIGHT: f32 = 36.0;
/// Quick-access rows sit closer together than the section headings, matching
/// the supplied File Manager reference.
const SIDEBAR_QUICK_STEP: f32 = 40.0;
const LIST_ROW_HEIGHT: f32 = 38.0;
const LIST_HEADER_HEIGHT: f32 = 38.0;
/// Breathing room between the header divider and the first row.
const LIST_TOP_GAP: f32 = 6.0;
const LIST_COLUMN_GAP: f32 = 14.0;
const LIST_MODIFIED_WIDTH: f32 = 156.0;
const LIST_TYPE_WIDTH: f32 = 82.0;
const LIST_SIZE_WIDTH: f32 = 86.0;
const LIST_ROW_INSET: f32 = 12.0;
const LIST_ICON_INSET: f32 = 22.0;
const LIST_NAME_INSET: f32 = 62.0;
const GRID_CELL_HEIGHT: f32 = 94.0;
const PREVIEW_WIDTH: f32 = 260.0;

pub struct ViewCache {
    preview: Option<PreviewLoaded>,
}

impl ViewCache {
    pub fn new() -> Self {
        Self { preview: None }
    }
}

struct PreviewLoaded {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    data: PreviewData,
}

enum PreviewData {
    Image(Pixmap),
    Text(Vec<String>),
    Unavailable(String),
}

fn kind_symbol(kind: FileKind) -> Symbol {
    match kind {
        FileKind::Folder => Symbol::FolderFill,
        FileKind::Image => Symbol::Picture,
        FileKind::Video => Symbol::Video,
        FileKind::Audio => Symbol::Music,
        FileKind::Document | FileKind::Archive | FileKind::Other => Symbol::Document,
    }
}

fn kind_color(kind: FileKind, theme: &ChromeTheme) -> Color {
    let values: [u8; 3] = match kind {
        FileKind::Folder => [238, 181, 54],
        FileKind::Image => [62, 157, 112],
        FileKind::Video => [104, 95, 220],
        FileKind::Audio => [208, 79, 129],
        FileKind::Document => [58, 121, 207],
        FileKind::Archive => [171, 108, 64],
        FileKind::Other => {
            return theme.icon_muted;
        }
    };
    if theme.dark {
        rgba(
            [
                values[0].saturating_add(22),
                values[1].saturating_add(22),
                values[2].saturating_add(22),
            ],
            255,
        )
    } else {
        rgba(values, 255)
    }
}

fn kind_label(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Folder => tr("文件夹"),
        FileKind::Image => tr("图片"),
        FileKind::Video => tr("视频"),
        FileKind::Audio => tr("音频"),
        FileKind::Document => tr("文档"),
        FileKind::Archive => tr("压缩包"),
        FileKind::Other => tr("文件"),
    }
}

/// Reference-coloured sidebar artwork. The colours are sampled from the
/// supplied File Manager screenshot; dark mode lifts them slightly so they
/// retain the same identity without becoming muddy on the dark surface.
fn item_tint(values: [u8; 3], theme: &ChromeTheme) -> Color {
    if theme.dark {
        rgba(
            [
                values[0].saturating_add(18),
                values[1].saturating_add(18),
                values[2].saturating_add(18),
            ],
            255,
        )
    } else {
        rgba(values, 255)
    }
}

fn quick_item_outline(index: usize) -> Symbol {
    match index {
        0 => Symbol::DesktopOutline,
        1 => Symbol::DocumentOutline,
        2 => Symbol::DownloadOutline,
        3 => Symbol::PictureOutline,
        4 => Symbol::MusicOutline,
        5 => Symbol::VideoOutline,
        _ => Symbol::FolderFill,
    }
}

fn quick_item_symbol(index: usize) -> Symbol {
    match index {
        0 => Symbol::Desktop,
        1 => Symbol::Document,
        2 => Symbol::Download,
        3 => Symbol::Picture,
        4 => Symbol::Music,
        5 => Symbol::Video,
        _ => Symbol::FolderFill,
    }
}

fn hover_is(app: &FileManagerApp, action: &UiAction) -> bool {
    app.hover.as_ref() == Some(action)
}

// ---------------------------------------------------------------------------
// Public entry
// ---------------------------------------------------------------------------

pub fn render_content(
    frame: &mut ChromeFrame,
    app: &mut FileManagerApp,
    fonts: &Fonts,
    cache: &mut ViewCache,
) -> Vec<UiHit> {
    let mut hits = Vec::new();
    let theme = ChromeTheme::for_mode(app.dark);
    let content = frame.layout.content;
    let sidebar = frame.layout.sidebar;

    paint::fill_rounded_rect(
        &mut frame.pixmap,
        sidebar.x,
        sidebar.y,
        sidebar.width,
        sidebar.height,
        0.0,
        theme.sidebar,
    );
    paint::draw_line(
        &mut frame.pixmap,
        sidebar.right() + 1.0,
        sidebar.y,
        sidebar.right() + 1.0,
        sidebar.bottom(),
        theme.divider,
        1.0,
    );
    draw_scrolling_sidebar(&mut frame.pixmap, app, sidebar, &theme, fonts, &mut hits);

    let base_main = frame.layout.content_main;
    let preview_rect = (app.preview_open && content.width >= 640.0).then(|| {
        RectF::new(
            content.right() - PREVIEW_WIDTH,
            content.y,
            PREVIEW_WIDTH,
            content.height,
        )
    });
    let main = match preview_rect {
        Some(preview) => RectF::new(
            base_main.x,
            base_main.y,
            (preview.x - 1.0 - base_main.x).max(0.0),
            base_main.height,
        ),
        None => base_main,
    };

    // A dialog keeps its bottom rows for the filter, name and buttons.
    let footer = app.picker.as_ref().map(|p| {
        let rows = 1 + usize::from(p.save) + usize::from(!p.filters.is_empty() || (!p.save && !p.directory));
        RectF::new(main.x, main.bottom() - rows as f32 * 56.0, main.width, rows as f32 * 56.0)
    });
    let main = RectF::new(main.x, main.y, main.width, (main.height - footer.map_or(0.0, |f| f.height)).max(0.0));

    // Breathing room above the listing. It spans the full width so the header
    // line and the scrollbar reach the window edge.
    let main = RectF::new(main.x, main.y + 10.0, main.width, (main.height - 10.0).max(0.0));

    let visible = app.visible_entries();
    let query = app.search_query.trim().to_string();
    let location = app.active_tab().location.clone();
    let mut max_scroll = 0.0;
    // The empty part of the content area is a valid background target for
    // right-click actions. Row, header and card hits are appended later and
    // therefore take precedence in the reverse hit test.
    hits.push(UiHit {
        rect: main,
        action: UiAction::Background,
    });

    match &location {
        Location::Home => {
            draw_home(
                &mut frame.pixmap,
                app,
                main,
                &visible,
                &query,
                &theme,
                fonts,
                &mut hits,
                &mut max_scroll,
            );
        }
        Location::Smart => {
            draw_smart(
                &mut frame.pixmap,
                app,
                main,
                &visible,
                &query,
                &theme,
                fonts,
                &mut hits,
                &mut max_scroll,
            );
        }
        Location::Computer => {
            draw_computer(
                &mut frame.pixmap,
                app,
                main,
                &theme,
                fonts,
                &mut hits,
                &mut max_scroll,
            );
        }
        Location::Directory(_) | Location::Trash | Location::Gallery => {
            draw_directory(
                &mut frame.pixmap,
                app,
                main,
                &visible,
                &query,
                &location,
                &theme,
                fonts,
                &mut hits,
                &mut max_scroll,
            );
        }
    }
    // The per-tab scroll limit is recomputed from the actual laid-out rows.
    app.max_scroll = max_scroll;
    let max_scroll = app.max_scroll;
    let tab = app.active_tab_mut();
    tab.scroll = tab.scroll.clamp(0.0, max_scroll);

    if let Some(preview) = preview_rect {
        paint::fill_rounded_rect(
            &mut frame.pixmap,
            preview.x,
            preview.y,
            preview.width,
            preview.height,
            0.0,
            theme.sidebar,
        );
        paint::draw_line(
            &mut frame.pixmap,
            preview.x,
            preview.y,
            preview.x,
            preview.bottom(),
            theme.divider,
            1.0,
        );
        draw_preview(
            &mut frame.pixmap,
            app,
            &preview,
            &visible,
            &theme,
            fonts,
            cache,
            &mut hits,
        );
    }

    if let Some(footer) = footer {
        draw_picker_footer(&mut frame.pixmap, app, footer, &theme, fonts, &mut hits);
    }

    if let Some((a, b, _)) = &app.band {
        let (x, y) = (a.0.min(b.0).max(main.x), a.1.min(b.1).max(main.y));
        let w = a.0.max(b.0).min(main.right()) - x;
        let h = a.1.max(b.1).min(main.bottom()) - y;
        if w > 1.0 && h > 1.0 {
            let tint = Color::from_rgba8(10, 110, 255, 40);
            paint::fill_rounded_rect(&mut frame.pixmap, x, y, w, h, 2.0, tint);
            for (x1, y1, x2, y2) in [(x, y, x + w, y), (x, y + h, x + w, y + h), (x, y, x, y + h), (x + w, y, x + w, y + h)] {
                paint::draw_line(&mut frame.pixmap, x1, y1, x2, y2, Color::from_rgba8(10, 110, 255, 180), 1.0);
            }
        }
    }
    if let Some(transfer) = &app.transfer {
        draw_progress(&mut frame.pixmap, transfer, &theme, fonts);
    }
    if let Some(toast) = &app.toast {
        draw_toast(&mut frame.pixmap, toast, &theme, fonts);
    }
    if let Some(menu) = &app.menu {
        draw_menu(&mut frame.pixmap, app, menu, &theme, fonts, &mut hits);
    }
    if let Some(prompt) = &app.prompt {
        draw_prompt(&mut frame.pixmap, prompt, app.view_mode, app.prompt_focus_confirm, &theme, fonts, &mut hits);
    }
    hits
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

struct SidebarRow<'a> {
    rect: RectF,
    icon: Symbol,
    tint: Color,
    label: &'a str,
    selected: bool,
    hovered: bool,
    muted: bool,
    pin: bool,
    icon_size: f32,
}

impl<'a> SidebarRow<'a> {
    fn new(rect: RectF, icon: Symbol, tint: Color, label: &'a str) -> Self {
        Self {
            rect,
            icon,
            tint,
            label,
            selected: false,
            hovered: false,
            muted: false,
            pin: false,
            icon_size: 20.0,
        }
    }

    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    fn pin(mut self, pin: bool) -> Self {
        self.pin = pin;
        self
    }
}

fn sidebar_row(
    pixmap: &mut Pixmap,
    row: SidebarRow<'_>,
    theme: &ChromeTheme,
    fonts: &Fonts,
) {
    if row.selected || row.hovered {
        paint::fill_rounded_rect(
            pixmap,
            row.rect.x,
            row.rect.y,
            row.rect.width,
            row.rect.height,
            8.0,
            if row.selected { theme.selected } else { theme.hover },
        );
    }
    let center_y = row.rect.y + row.rect.height * 0.5;
    let icon_x = row.rect.x + 18.0;
    symbols::draw(
        pixmap,
        row.icon,
        icon_x,
        center_y,
        row.icon_size,
        row.tint,
        fonts,
    );
    let label_x = row.rect.x + 38.0;
    let reserve = if row.pin { 30.0 } else { 10.0 };
    let fitted = fonts.fit(
        FontWeight::Medium,
        row.label,
        13.0,
        (row.rect.right() - reserve - label_x).max(24.0),
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &fitted,
        label_x,
        center_y,
        13.0,
        if row.muted { theme.text_secondary } else { theme.text },
        TextAlign::Left,
    );
    if row.pin {
        symbols::draw(
            pixmap,
            Symbol::PinFill,
            row.rect.right() - 18.0,
            center_y,
            14.0,
            theme.icon_muted,
            fonts,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn sidebar_heading(
    pixmap: &mut Pixmap,
    sidebar: &RectF,
    center_y: f32,
    label: &str,
    open: bool,
    show_info: bool,
    action: UiAction,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let text_x = sidebar.x + 24.0;
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        label,
        text_x,
        center_y,
        11.5,
        theme.text_secondary,
        TextAlign::Left,
    );
    if show_info {
        let width = fonts.measure(FontWeight::Medium, label, 11.5);
        symbols::draw(
            pixmap,
            Symbol::Info,
            text_x + width + 17.0,
            center_y,
            13.0,
            theme.icon_muted,
            fonts,
        );
    }
    let toggle = RectF::new(sidebar.right() - 38.0, center_y - 12.0, 24.0, 24.0);
    symbols::draw(
        pixmap,
        if open {
            Symbol::ChevronUp
        } else {
            Symbol::ChevronDown
        },
        toggle.x + 12.0,
        toggle.y + 12.0,
        12.0,
        theme.icon_muted,
        fonts,
    );
    hits.push(UiHit { rect: toggle, action });
}

/// File format (and name when saving) above the Cancel and confirm buttons.
fn draw_picker_footer(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    area: RectF,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let Some(picker) = &app.picker else {
        return;
    };
    let fill = |pixmap: &mut Pixmap, r: RectF, color| {
        paint::fill_rounded_rect(pixmap, r.x, r.y, r.width, r.height, 8.0, color)
    };
    let text = |pixmap: &mut Pixmap, value: &str, x: f32, y: f32, width: f32, color| {
        let fitted = fonts.fit(FontWeight::Medium, value, 13.0, width.max(24.0));
        fonts.draw_centered(pixmap, FontWeight::Medium, &fitted, x, y, 13.0, color, TextAlign::Left);
    };
    paint::draw_line(pixmap, area.x, area.y, area.right(), area.y, theme.divider, 1.0);
    let left = area.x + 20.0;
    let field = |y: f32| RectF::new(left + 80.0, y + 12.0, (area.width - 120.0).max(60.0), 32.0);
    let mut y = area.y;
    if picker.save {
        let name = field(y);
        fill(pixmap, name, theme.hover);
        text(pixmap, tr("文件名"), left, y + 28.0, 76.0, theme.text_secondary);
        let x = name.x + 10.0;
        let width = |end: usize| fonts.measure(FontWeight::Medium, &picker.name[..end], 13.0);
        if let Some((from, to)) = app.name_selection() {
            let limit = name.right() - 10.0;
            let (start, end) = ((x + width(from)).min(limit), (x + width(to)).min(limit));
            let mark = if from == to {
                RectF::new(start, y + 19.0, 1.0, 18.0)
            } else {
                RectF::new(start, y + 18.0, end - start, 20.0)
            };
            let tint = Color::from_rgba8(10, 110, 255, if from == to { 255 } else { 70 });
            paint::fill_rounded_rect(pixmap, mark.x, mark.y, mark.width, mark.height, 1.0, tint);
        }
        text(pixmap, &picker.name, x, y + 28.0, name.width - 20.0, theme.text);
        hits.push(UiHit { rect: name, action: UiAction::PickName });
        y += 56.0;
    }
    let mut format_field = None;
    if !picker.filters.is_empty() || (!picker.save && !picker.directory) {
        let select = field(y);
        fill(pixmap, select, theme.hover);
        text(pixmap, tr("文件格式"), left, y + 28.0, 76.0, theme.text_secondary);
        let label = picker.filters.get(picker.filter).map_or_else(|| format!("{}(*.*)", tr("所有文件")), |f| f.label.clone());
        text(pixmap, &label, select.x + 10.0, y + 28.0, select.width - 40.0, theme.text);
        symbols::draw(pixmap, Symbol::ChevronDown, select.right() - 16.0, y + 28.0, 12.0, theme.icon_muted, fonts);
        if picker.filters.len() > 1 {
            hits.push(UiHit { rect: select, action: UiAction::PickFilterMenu });
            format_field = Some(select);
        }
        y += 56.0;
    }
    let ready = !app.pick_candidates().is_empty();
    let replacing = app.pick_candidates().first() == picker.replace.as_ref() && picker.replace.is_some();
    let accept_label = if replacing {
        tr("替换")
    } else if !picker.accept_label.is_empty() {
        &picker.accept_label
    } else if picker.save {
        tr("保存")
    } else {
        tr("打开")
    };
    let accept = RectF::new(area.right() - 130.0, y + 10.0, 110.0, 36.0);
    let cancel = RectF::new(accept.x - 126.0, accept.y, 110.0, 36.0);
    let blue = if ready { Color::from_rgba8(10, 110, 255, 255) } else { Color::from_rgba8(10, 110, 255, 100) };
    for (rect, label, back, color, action) in [
        (cancel, tr("取消"), theme.hover, theme.text, UiAction::PickCancel),
        (accept, accept_label, blue, Color::WHITE, UiAction::PickAccept),
    ] {
        fill(pixmap, rect, back);
        let width = fonts.measure(FontWeight::Medium, label, 13.0).min(rect.width - 8.0);
        text(pixmap, label, rect.x + (rect.width - width) * 0.5, rect.y + 18.0, width + 1.0, color);
        hits.push(UiHit { rect, action });
    }
    // Drawn last, upward, so it lies over the list and the buttons.
    if let Some(select) = format_field.filter(|_| picker.filter_open) {
        let height = picker.filters.len() as f32 * 32.0;
        let list = RectF::new(select.x, select.y - height - 4.0, select.width, height);
        fill(pixmap, list, theme.sidebar);
        for (index, filter) in picker.filters.iter().enumerate() {
            let row = RectF::new(list.x, list.y + index as f32 * 32.0, list.width, 32.0);
            if index == picker.filter {
                fill(pixmap, row, theme.selected);
            }
            text(pixmap, &filter.label, row.x + 10.0, row.y + 16.0, row.width - 20.0, theme.text);
            hits.push(UiHit { rect: row, action: UiAction::PickFilter(index) });
        }
    }
}

/// Draw the sidebar at its scroll offset, clipped to its own viewport.
fn draw_scrolling_sidebar(
    pixmap: &mut Pixmap,
    app: &mut FileManagerApp,
    area: RectF,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let clean = pixmap.clone();
    // Lay out on an unbounded height so that no row is dropped.
    let draw = |scroll: f32, app: &FileManagerApp| {
        let mut layer = clean.clone();
        let mut rows = Vec::new();
        let tall = RectF::new(area.x, area.y - scroll, area.width, area.height + 100_000.0);
        draw_sidebar(&mut layer, app, &tall, theme, fonts, &mut rows);
        let content = rows.iter().map(|hit| hit.rect.bottom()).fold(tall.y, f32::max) - tall.y + 12.0;
        (layer, rows, (content - area.height).max(0.0).ceil())
    };
    let mut scroll = app.sidebar_scroll.round();
    let (mut layer, mut rows, max_scroll) = draw(scroll, app);
    // A collapsed section or a taller window can leave the offset too large.
    if scroll > max_scroll {
        scroll = max_scroll;
        (layer, rows, _) = draw(scroll, app);
    }
    app.sidebar_scroll = scroll;
    app.sidebar_max_scroll = max_scroll;
    app.sidebar_area = area;

    copy_region(pixmap, &layer, area);
    draw_scrollbar(pixmap, area, scroll, max_scroll, theme);
    hits.extend(rows.into_iter().filter_map(|hit| {
        let rect = clipped(hit.rect, area);
        (rect.height > 0.0).then_some(UiHit { rect, action: hit.action })
    }));
}

/// Copy the pixels inside `area` from `source`, which has the same size.
fn copy_region(target: &mut Pixmap, source: &Pixmap, area: RectF) {
    let (width, height) = (target.width() as usize, target.height() as usize);
    let left = (area.x.max(0.0).ceil() as usize).min(width);
    let right = (area.right().max(0.0) as usize).clamp(left, width);
    let top = (area.y.max(0.0).ceil() as usize).min(height);
    let bottom = (area.bottom().max(0.0) as usize).clamp(top, height);
    target.copy_region_from(
        source,
        left as i32,
        top as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_sidebar(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    sidebar: &RectF,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let row_x = sidebar.x + 12.0;
    let row_width = (sidebar.width - 24.0).max(120.0);
    let row_top = sidebar.y + 12.0;
    let location = &app.active_tab().location;

    let home = RectF::new(row_x, row_top, row_width, SIDEBAR_ROW_HEIGHT);
    sidebar_row(
        pixmap,
        SidebarRow::new(
            home,
            Symbol::Home,
            item_tint([47, 117, 240], theme),
            tr("主页"),
        )
        .selected(matches!(location, Location::Home))
        .hovered(hover_is(app, &UiAction::Sidebar(Location::Home))),
        theme,
        fonts,
    );
    hits.push(UiHit {
        rect: home,
        action: UiAction::Sidebar(Location::Home),
    });

    let quick_heading_y = home.bottom() + 28.0;
    if quick_heading_y + 12.0 > sidebar.bottom() {
        return;
    }
    sidebar_heading(
        pixmap,
        sidebar,
        quick_heading_y,
        tr("快速访问"),
        app.sidebar_quick_open,
        false,
        UiAction::ToggleQuickAccess,
        theme,
        fonts,
        hits,
    );
    let quick_start = quick_heading_y + 28.0;
    let mut quick_bottom = quick_heading_y + 8.0;
    if app.sidebar_quick_open {
        let defaults = quick_access();
        for (slot, path) in app.pins.iter().cloned().enumerate() {
            let known = defaults.iter().position(|item| item.2 == path);
            let index = known.unwrap_or(defaults.len());
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let label: &str = known.map_or(name.as_str(), |i| defaults[i].0);
            let row = RectF::new(
                row_x,
                quick_start + slot as f32 * SIDEBAR_QUICK_STEP,
                row_width,
                SIDEBAR_ROW_HEIGHT,
            );
            if row.bottom() > sidebar.bottom() - 4.0 {
                break;
            }
            let selected = matches!(location, Location::Directory(active) if *active == path);
            let hovered = hover_is(app, &UiAction::QuickAccess(path.clone()));
            let exists = path.is_dir();
            sidebar_row(
                pixmap,
                SidebarRow::new(
                    row,
                    quick_item_symbol(index),
                    item_tint(
                        match index {
                            0 => [112, 132, 164],
                            1 => [54, 131, 229],
                            2 => [35, 113, 238],
                            3 => [93, 183, 103],
                            4 => [229, 91, 128],
                            5 => [248, 135, 31],
                            _ => [130, 130, 130],
                        },
                        theme,
                    ),
                    label,
                )
                .selected(selected)
                .hovered(hovered)
                .muted(!exists)
                .pin(true),
                theme,
                fonts,
            );
            hits.push(UiHit {
                rect: row,
                action: UiAction::QuickAccess(path),
            });
            quick_bottom = row.bottom();
        }
    }

    let storage_heading_y = quick_bottom + 30.0;
    if storage_heading_y + 12.0 > sidebar.bottom() {
        return;
    }
    sidebar_heading(
        pixmap,
        sidebar,
        storage_heading_y,
        tr("存储位置"),
        app.sidebar_storage_open,
        false,
        UiAction::ToggleStorage,
        theme,
        fonts,
        hits,
    );
    let mut storage_bottom = storage_heading_y + 8.0;
    if app.sidebar_storage_open {
        let computer_top = storage_heading_y + 28.0;
        let computer = RectF::new(row_x, computer_top, row_width, SIDEBAR_ROW_HEIGHT);
        if computer.bottom() <= sidebar.bottom() - 4.0 {
            sidebar_row(
                pixmap,
                SidebarRow::new(
                    computer,
                    Symbol::Monitor,
                    theme.icon_muted,
                    tr("电脑"),
                )
                .selected(matches!(location, Location::Computer))
                .hovered(hover_is(app, &UiAction::Storage(Location::Computer))),
                theme,
                fonts,
            );
            hits.push(UiHit {
                rect: computer,
                action: UiAction::Storage(Location::Computer),
            });
            storage_bottom = computer.bottom();
        }
        let trash = RectF::new(row_x, computer.bottom() + 2.0, row_width, SIDEBAR_ROW_HEIGHT);
        if trash.bottom() <= sidebar.bottom() - 4.0 {
            sidebar_row(
                pixmap,
                SidebarRow::new(trash, Symbol::Recycle, theme.icon_muted, tr("回收站"))
                    .selected(matches!(location, Location::Trash))
                    .hovered(hover_is(app, &UiAction::Sidebar(Location::Trash))),
                theme,
                fonts,
            );
            hits.push(UiHit { rect: trash, action: UiAction::Sidebar(Location::Trash) });
            storage_bottom = trash.bottom();
        }
    }

    let apps_heading_y = storage_bottom + 28.0;
    // Only folders that exist: an app that is not set up yet adds no dead row.
    let providers: Vec<_> = app.providers.iter().filter(|p| p.path.is_dir()).collect();
    if (!app.has_gallery_app && providers.is_empty()) || apps_heading_y + 12.0 > sidebar.bottom() {
        return;
    }
    sidebar_heading(
        pixmap,
        sidebar,
        apps_heading_y,
        tr("来自其他应用"),
        app.sidebar_apps_open,
        true,
        UiAction::ToggleOtherApps,
        theme,
        fonts,
        hits,
    );
    if !app.sidebar_apps_open {
        return;
    }
    let mut row = RectF::new(row_x, apps_heading_y + 28.0, row_width, SIDEBAR_ROW_HEIGHT);
    if app.has_gallery_app && row.bottom() <= sidebar.bottom() - 4.0 {
        sidebar_row(
            pixmap,
            SidebarRow::new(
                row,
                Symbol::Gallery,
                item_tint([101, 91, 224], theme),
                tr("图库"),
            )
            .selected(matches!(location, Location::Gallery))
            .hovered(hover_is(app, &UiAction::Sidebar(Location::Gallery))),
            theme,
            fonts,
        );
        hits.push(UiHit {
            rect: row,
            action: UiAction::Sidebar(Location::Gallery),
        });
        row.y += SIDEBAR_QUICK_STEP;
    }
    for provider in providers {
        if row.bottom() > sidebar.bottom() - 4.0 {
            break;
        }
        // `Drive` opens the folder and also accepts dropped files.
        let action = UiAction::Drive(provider.path.clone());
        sidebar_row(
            pixmap,
            SidebarRow::new(
                row,
                Symbol::Folder,
                item_tint([54, 131, 229], theme),
                &provider.name,
            )
            .selected(matches!(location, Location::Directory(active) if *active == provider.path))
            .hovered(hover_is(app, &action)),
            theme,
            fonts,
        );
        hits.push(UiHit { rect: row, action });
        row.y += SIDEBAR_QUICK_STEP;
    }
}

// ---------------------------------------------------------------------------
// Home / Smart folder
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_quick_tiles(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) -> (f32, f32) {
    let left = main.x + 20.0;
    let right = main.right() - 20.0;
    let available = (right - left).max(180.0);
    let columns = ((available + 4.0) / 86.0).floor().clamp(1.0, 6.0) as usize;
    let tile_width = ((available - 4.0 * (columns as f32 - 1.0)) / columns as f32)
        .clamp(60.0, 84.0);
    let tile_top = main.y + 46.0;
    let tile_height = 86.0;
    let items = quick_access();
    let rows = items.len().div_ceil(columns);
    for (index, (label, _key, path)) in items.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let rect = RectF::new(
            left + column as f32 * (tile_width + 4.0),
            tile_top + row as f32 * tile_height,
            tile_width,
            tile_height,
        );
        let hovered = hover_is(app, &UiAction::QuickTile(path.clone()));
        if hovered {
            paint::fill_rounded_rect(
                pixmap,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                12.0,
                theme.hover,
            );
        }
        let color = item_tint([250, 187, 42], theme);
        symbols::draw(
            pixmap,
            Symbol::FolderFill,
            rect.x + rect.width * 0.5,
            rect.y + 36.0,
            48.0,
            color,
            fonts,
        );
        // Every quick-access folder carries its category emblem in a deeper
        // amber, matching the coloured folders in the supplied reference.
        symbols::draw(
            pixmap,
            quick_item_outline(index),
            rect.x + rect.width * 0.5,
            rect.y + 42.0,
            18.0,
            item_tint([202, 132, 22], theme),
            fonts,
        );
        let fitted = fonts.fit(FontWeight::Medium, label, 12.5, rect.width - 6.0);
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &fitted,
            rect.x + rect.width * 0.5,
            rect.y + 72.0,
            12.5,
            if path.is_dir() {
                theme.text
            } else {
                theme.text_secondary
            },
            TextAlign::Center,
        );
        hits.push(UiHit {
            rect,
            action: UiAction::QuickTile(path.clone()),
        });
    }
    (tile_top + rows as f32 * tile_height, rows as f32 * tile_height)
}

#[allow(clippy::too_many_arguments)]
fn draw_home(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    entries: &[crate::fs::Entry],
    query: &str,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
    max_scroll: &mut f32,
) -> RectF {
    let left = main.x + 20.0;
    if query.is_empty() {
        let quick_count = quick_access().len();
        let heading = trf("快速访问 | {0} 项", &[&quick_count]);
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &heading,
            left,
            main.y + 30.0,
            13.0,
            theme.text_secondary,
            TextAlign::Left,
        );
        let (tiles_bottom, _) = draw_quick_tiles(pixmap, app, main, theme, fonts, hits);
        let recent_heading_y = tiles_bottom + 32.0;
        let (area, chips_bottom) = draw_recent_header(
            pixmap,
            app,
            main,
            left,
            recent_heading_y,
            entries,
            theme,
            fonts,
            hits,
        );
        let list_top = chips_bottom + 16.0;
        if entries.is_empty() {
            draw_empty_state(
                pixmap,
                RectF::new(
                    main.x,
                    list_top,
                    main.width,
                    (main.bottom() - 28.0 - list_top).max(40.0),
                ),
                if app.recent_filter != FileCategory::All {
                    tr("此分类下没有最近文件")
                } else {
                    tr("在打开或创建某些文件后，将会在此处显示最近文件")
                },
                theme,
                fonts,
            );
        } else {
            *max_scroll = draw_entries(
                pixmap,
                app,
                RectF::new(
                    main.x,
                    list_top,
                    main.width,
                    (main.bottom() - 28.0 - list_top).max(40.0),
                ),
                entries,
                theme,
                fonts,
                hits,
            );
        }
        let files = entries.iter().filter(|entry| !entry.is_dir).count();
        draw_status_bar(
            pixmap,
            main,
            &trf("共 {0} 个文件，{1} 个文件夹", &[&files, &quick_count]),
            theme,
            fonts,
        );
        let _ = area;
    } else {
        draw_search_results(
            pixmap, app, main, left, entries, theme, fonts, hits, max_scroll, tr("主页"),
        );
    }
    main
}

#[allow(clippy::too_many_arguments)]
fn draw_smart(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    entries: &[crate::fs::Entry],
    query: &str,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
    max_scroll: &mut f32,
) -> RectF {
    let left = main.x + 24.0;
    if query.is_empty() {
        fonts.draw_centered(
            pixmap,
            FontWeight::SemiBold,
            tr("智慧文件夹"),
            left,
            main.y + 34.0,
            18.0,
            theme.text,
            TextAlign::Left,
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            tr("按名称和类型快速找到最近打开的文件"),
            left,
            main.y + 60.0,
            12.5,
            theme.text_secondary,
            TextAlign::Left,
        );
        let (_, chips_bottom) = draw_recent_header(
            pixmap,
            app,
            main,
            left,
            main.y + 100.0,
            entries,
            theme,
            fonts,
            hits,
        );
        let list_top = chips_bottom + 16.0;
        if entries.is_empty() {
            draw_empty_state(
                pixmap,
                RectF::new(
                    main.x,
                    list_top,
                    main.width,
                    (main.bottom() - 28.0 - list_top).max(40.0),
                ),
                if app.recent_filter != FileCategory::All {
                    tr("此分类下没有最近文件")
                } else {
                    tr("还没有最近打开的文件")
                },
                theme,
                fonts,
            );
        } else {
            *max_scroll = draw_entries(
                pixmap,
                app,
                RectF::new(
                    main.x,
                    list_top,
                    main.width,
                    (main.bottom() - 28.0 - list_top).max(40.0),
                ),
                entries,
                theme,
                fonts,
                hits,
            );
        }
        let files = entries.iter().filter(|entry| !entry.is_dir).count();
        let folders = entries.iter().filter(|entry| entry.is_dir).count();
        draw_status_bar(
            pixmap,
            main,
            &trf("共 {0} 个文件，{1} 个文件夹", &[&files, &folders]),
            theme,
            fonts,
        );
    } else {
        draw_search_results(
            pixmap,
            app,
            main,
            left,
            entries,
            theme,
            fonts,
            hits,
            max_scroll,
            tr("智慧文件夹"),
        );
    }
    main
}

#[allow(clippy::too_many_arguments)]
fn draw_recent_header(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    left: f32,
    heading_y: f32,
    entries: &[crate::fs::Entry],
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) -> (RectF, f32) {
    let heading = trf("最近 | {0} 项", &[&entries.len()]);
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &heading,
        left,
        heading_y,
        13.0,
        theme.text_secondary,
        TextAlign::Left,
    );
    let mut chip_y = heading_y + 24.0;
    let mut cursor = left;
    for category in FileCategory::ALL {
        let label = category.label();
        let width = (fonts.measure(FontWeight::Medium, label, 12.0) + 30.0).max(54.0);
        if cursor > left && cursor + width > main.right() - 20.0 {
            cursor = left;
            chip_y += 40.0;
        }
        let rect = RectF::new(cursor, chip_y, width, 32.0);
        let active = app.recent_filter == category;
        let hovered = hover_is(app, &UiAction::Category(category));
        paint::fill_rounded_rect(
            pixmap,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            16.0,
            if active {
                theme.accent_soft
            } else if hovered {
                theme.hover
            } else {
                theme.field
            },
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            label,
            rect.x + rect.width * 0.5,
            rect.y + rect.height * 0.5,
            12.0,
            if active { theme.accent } else { theme.text },
            TextAlign::Center,
        );
        hits.push(UiHit {
            rect,
            action: UiAction::Category(category),
        });
        cursor = rect.right() + 8.0;
    }
    (
        RectF::new(main.x + 20.0, chip_y, (main.width - 40.0).max(1.0), 32.0),
        chip_y + 32.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_search_results(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    left: f32,
    entries: &[crate::fs::Entry],
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
    max_scroll: &mut f32,
    scope: &str,
) {
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &trf("在 {0} 中搜索 | {1} 项", &[&scope, &entries.len()]),
        left,
        main.y + 34.0,
        15.0,
        theme.text_secondary,
        TextAlign::Left,
    );
    let area = RectF::new(
        main.x,
        main.y + 58.0,
        main.width,
        (main.bottom() - 28.0 - (main.y + 58.0)).max(40.0),
    );
    if entries.is_empty() {
        draw_empty_state(pixmap, area, tr("未找到匹配项"), theme, fonts);
    } else {
        *max_scroll = draw_entries(pixmap, app, area, entries, theme, fonts, hits);
    }
    let files = entries.iter().filter(|entry| !entry.is_dir).count();
    let folders = entries.iter().filter(|entry| entry.is_dir).count();
    draw_status_bar(
        pixmap,
        main,
        &trf("共 {0} 个文件，{1} 个文件夹", &[&files, &folders]),
        theme,
        fonts,
    );
}

// ---------------------------------------------------------------------------
// Computer: mounted disks with capacity
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_computer(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
    max_scroll: &mut f32,
) -> RectF {
    let storage = drives();
    let left = main.x + 22.0;
    let right = main.right() - 22.0;
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &trf("存储设备 | {0} 个", &[&storage.len()]),
        left,
        main.y + 30.0,
        13.0,
        theme.text_secondary,
        TextAlign::Left,
    );
    let list_top = main.y + 52.0;
    let area = RectF::new(
        left,
        list_top,
        (right - left).max(240.0),
        (main.bottom() - 28.0 - list_top).max(40.0),
    );
    if storage.is_empty() {
        draw_empty_state(pixmap, area, tr("未检测到可用的存储设备"), theme, fonts);
        *max_scroll = 0.0;
        return main;
    }

    let card_height = 86.0;
    let gap = 10.0;
    let total_height = storage.len() as f32 * card_height
        + storage.len().saturating_sub(1) as f32 * gap;
    let maximum_scroll = (total_height - area.height).max(0.0);
    *max_scroll = maximum_scroll;
    let scroll = app.active_tab().scroll.clamp(0.0, maximum_scroll);

    let storage_clip = Rect::from_ltrb(area.x, area.y, area.right(), area.bottom());
    if let Some(clip) = storage_clip {
        pixmap.push_clip_rect(clip);
    }
    for (index, drive) in storage.iter().enumerate() {
        let card = RectF::new(
            area.x,
            area.y + index as f32 * (card_height + gap) - scroll,
            area.width,
            card_height,
        );
        if card.bottom() <= area.y {
            continue;
        }
        if card.y >= area.bottom() {
            break;
        }
        let action = UiAction::Drive(drive.mount_point.clone());
        let hovered = hover_is(app, &action);
        paint::fill_rounded_rect(
            pixmap,
            card.x,
            card.y,
            card.width,
            card.height,
            14.0,
            if hovered { theme.field_hover } else { theme.field },
        );
        symbols::draw(
            pixmap,
            Symbol::Drive,
            card.x + 32.0,
            card.y + 32.0,
            30.0,
            theme.accent,
            fonts,
        );

        let compact = card.width < 540.0;
        let summary = if compact {
            trf("{0}% · 可用 {1}", &[&drive.used_percent(), &human_size(drive.available)])
        } else {
            trf("已用 {0} / 共 {1} · {2}%", &[&human_size(drive.used()), &human_size(drive.total), &drive.used_percent()])
        };
        let summary_width = (card.width * 0.44).clamp(150.0, 300.0);
        let left_start = card.x + 62.0;
        let left_width = (card.width - 62.0 - summary_width - 30.0).max(70.0);
        let title = fonts.fit(FontWeight::SemiBold, &drive.label, 14.0, left_width);
        fonts.draw_centered(
            pixmap,
            FontWeight::SemiBold,
            &title,
            left_start,
            card.y + 24.0,
            14.0,
            theme.text,
            TextAlign::Left,
        );
        let subtitle = fonts.fit(
            FontWeight::Regular,
            &format!(
                "{} · {} · {}",
                drive.device,
                drive.filesystem,
                drive.mount_point.display()
            ),
            11.5,
            left_width,
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            &subtitle,
            left_start,
            card.y + 44.0,
            11.5,
            theme.text_secondary,
            TextAlign::Left,
        );
        let summary = fonts.fit(FontWeight::Regular, &summary, 12.0, summary_width);
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            &summary,
            card.right() - 18.0,
            card.y + 26.0,
            12.0,
            theme.text_secondary,
            TextAlign::Right,
        );

        let bar_x = card.x + 62.0;
        let bar_y = card.y + 64.0;
        let bar_width = (card.width - 62.0 - 18.0).max(40.0);
        paint::fill_rounded_rect(
            pixmap,
            bar_x,
            bar_y,
            bar_width,
            6.0,
            3.0,
            theme.pressed,
        );
        let progress = f32::from(drive.used_percent()) / 100.0;
        if progress > 0.0 {
            let used_width = (bar_width * progress).clamp(4.0, bar_width);
            paint::fill_rounded_rect(
                pixmap,
                bar_x,
                bar_y,
                used_width,
                6.0,
                3.0,
                theme.accent,
            );
        }

        hits.push(UiHit { rect: clipped(card, area), action });
    }
    if storage_clip.is_some() {
        pixmap.pop_clip();
    }
    draw_scrollbar(pixmap, area, scroll, maximum_scroll, theme);

    let used = storage
        .iter()
        .fold(0u64, |sum, drive| sum.saturating_add(drive.used()));
    let available = storage
        .iter()
        .fold(0u64, |sum, drive| sum.saturating_add(drive.available));
    draw_status_bar(
        pixmap,
        main,
        &trf("已用 {0}，可用 {1}", &[&human_size(used), &human_size(available)]),
        theme,
        fonts,
    );
    main
}

// ---------------------------------------------------------------------------
// Directory / trash list
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_directory(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    main: RectF,
    entries: &[crate::fs::Entry],
    query: &str,
    location: &Location,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
    max_scroll: &mut f32,
) -> RectF {
    let is_trash = matches!(location, Location::Trash);
    let is_gallery = matches!(location, Location::Gallery);
    let tab = app.active_tab();
    if let Some(error) = &tab.load_error {
        draw_empty_state(
            pixmap,
            RectF::new(main.x, main.y, main.width, (main.height - 36.0).max(40.0)),
            error,
            theme,
            fonts,
        );
        return main;
    }
    let top = if query.is_empty() {
        // The list header sits right under the toolbar, so drop the 10px gap.
        if matches!(app.view_mode, ViewMode::List) { main.y - 10.0 } else { main.y }
    } else {
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &trf("在 {0} 中搜索 | {1} 项", &[&crate::fs::display_label(location, &app.home), &entries.len()]),
            main.x + 24.0,
            main.y + 34.0,
            15.0,
            theme.text_secondary,
            TextAlign::Left,
        );
        main.y + 58.0
    };
    // Everything the trash can do, without having to find a context menu.
    let top = if is_trash {
        draw_trash_bar(pixmap, app, main.x + LIST_ROW_INSET, top.max(main.y) + 6.0, theme, fonts, hits)
    } else {
        top
    };
    let area = RectF::new(
        main.x,
        top,
        main.width,
        (main.bottom() - 28.0 - top).max(40.0),
    );
    if entries.is_empty() {
        let message = if !query.is_empty() {
            tr("未找到匹配项")
        } else if is_trash {
            tr("回收站为空")
        } else if is_gallery {
            tr("图库中暂无图片或视频")
        } else {
            tr("此文件夹为空")
        };
        draw_empty_state(pixmap, area, message, theme, fonts);
    } else {
        *max_scroll = draw_entries(pixmap, app, area, entries, theme, fonts, hits);
    }
    let files = entries.iter().filter(|entry| !entry.is_dir).count();
    let folders = entries.iter().filter(|entry| entry.is_dir).count();
    let status = if is_gallery {
        trf("共 {0} 个媒体文件", &[&entries.len()])
    } else {
        trf("共 {0} 个文件，{1} 个文件夹", &[&files, &folders])
    };
    // A selected trash item says where it will be restored to.
    let origin = (is_trash && tab.selected.len() == 1)
        .then(|| jiuxiao_core::trash::Trash::home().info(tab.selected.iter().next()?))
        .flatten()
        .map(|info| trf("原始位置：{0}", &[&info.original.display()]));
    let status = origin.map_or(status, |origin| {
        fonts.fit(FontWeight::Regular, &origin, 12.5, (main.width - 32.0).max(60.0))
    });
    draw_status_bar(pixmap, main, &status, theme, fonts);
    main
}

/// Restore, delete and empty buttons; returns where the list starts.
fn draw_trash_bar(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    mut x: f32,
    y: f32,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) -> f32 {
    let tab = app.active_tab();
    let selected = !tab.selected.is_empty();
    let buttons = [
        (tr("还原"), UiAction::TrashRestore, selected),
        (tr("永久删除"), UiAction::TrashDelete, selected),
        (tr("清空回收站"), UiAction::TrashEmpty, !tab.entries.is_empty()),
    ];
    for (label, action, enabled) in buttons {
        let rect = RectF::new(x, y, fonts.measure(FontWeight::Medium, label, 12.5) + 28.0, 30.0);
        if enabled && app.hover.as_ref() == Some(&action) {
            paint::fill_rounded_rect(pixmap, rect.x, rect.y, rect.width, rect.height, 15.0, theme.divider);
        }
        paint::stroke_rounded_rect(pixmap, rect.x + 0.5, rect.y + 0.5, rect.width - 1.0, rect.height - 1.0, 14.5, theme.field_border, 1.0);
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            label,
            rect.x + rect.width * 0.5,
            rect.y + rect.height * 0.5,
            12.5,
            if enabled { theme.text } else { theme.field_border },
            TextAlign::Center,
        );
        if enabled {
            hits.push(UiHit { rect, action });
        }
        x = rect.right() + 10.0;
    }
    y + 40.0
}

#[derive(Debug, Clone, Copy)]
struct ListColumns {
    name_x: f32,
    name_max: f32,
    modified_x: f32,
    type_x: f32,
    size_right: f32,
    show_modified: bool,
    show_type: bool,
    show_size: bool,
}

impl ListColumns {
    fn for_area(area: RectF) -> Self {
        let show_size = area.width >= 500.0;
        let show_type = area.width >= 640.0;
        let show_modified = area.width >= 400.0;
        let right = area.right() - 18.0;
        let size_left = if show_size {
            right - LIST_SIZE_WIDTH
        } else {
            right
        };
        let type_left = if show_type {
            if show_size {
                size_left - LIST_COLUMN_GAP - LIST_TYPE_WIDTH
            } else {
                right - LIST_TYPE_WIDTH
            }
        } else {
            right
        };
        let modified_left = if show_modified {
            if show_type {
                type_left - LIST_COLUMN_GAP - LIST_MODIFIED_WIDTH
            } else if show_size {
                size_left - LIST_COLUMN_GAP - LIST_MODIFIED_WIDTH
            } else {
                right - LIST_MODIFIED_WIDTH
            }
        } else {
            right
        };
        let name_x = area.x + LIST_NAME_INSET;
        let name_end = if show_modified {
            modified_left - 10.0
        } else if show_type {
            type_left - 10.0
        } else if show_size {
            size_left - 10.0
        } else {
            right
        };
        Self {
            name_x,
            name_max: (name_end - name_x).max(30.0),
            modified_x: modified_left,
            type_x: type_left,
            size_right: right,
            show_modified,
            show_type,
            show_size,
        }
    }

    fn name_right(self) -> f32 {
        self.name_x + self.name_max
    }
}

#[allow(clippy::too_many_arguments)]
fn list_header_cell(
    pixmap: &mut Pixmap,
    hit: RectF,
    label_x: f32,
    arrow_x: f32,
    label: &str,
    right_aligned: bool,
    sort: Option<SortKey>,
    app: &FileManagerApp,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let active = sort.is_some_and(|key| key == app.sort_key);
    let hovered =
        sort.is_some_and(|key| hover_is(app, &UiAction::SortBy(key)));
    if hovered {
        let right_inset = if right_aligned { 0.0 } else { 3.0 };
        paint::fill_rounded_rect(
            pixmap,
            hit.x + 3.0,
            hit.y + 4.0,
            (hit.width - 3.0 - right_inset).max(1.0),
            (hit.height - 8.0).max(1.0),
            7.0,
            theme.selected,
        );
    }
    let label_x = if right_aligned && active {
        label_x - 18.0
    } else {
        label_x
    };
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        label,
        label_x,
        hit.y + hit.height * 0.5,
        12.5,
        if active {
            theme.text
        } else {
            theme.text_secondary
        },
        if right_aligned {
            TextAlign::Right
        } else {
            TextAlign::Left
        },
    );
    if active {
        symbols::draw(
            pixmap,
            if app.descending {
                Symbol::ChevronDown
            } else {
                Symbol::ChevronUp
            },
            arrow_x,
            hit.y + hit.height * 0.5,
            11.0,
            theme.icon_muted,
            fonts,
        );
    }
    if let Some(key) = sort {
        hits.push(UiHit {
            rect: hit,
            action: UiAction::SortBy(key),
        });
    }
}

fn draw_list_header(
    pixmap: &mut Pixmap,
    area: RectF,
    columns: ListColumns,
    app: &FileManagerApp,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    // Opaque square strip glued to the top of the list. It paints over scrolled
    // rows, so the header stays fixed while the list moves underneath it.
    paint::fill_rounded_rect(
        pixmap,
        area.x,
        area.y,
        area.width,
        LIST_HEADER_HEIGHT,
        0.0,
        theme.content,
    );
    let divider_top = area.y + 8.0;
    let divider_bottom = area.y + LIST_HEADER_HEIGHT - 8.0;
    if columns.show_modified {
        let divider_x = columns.modified_x - LIST_COLUMN_GAP * 0.5;
        paint::draw_line(
            pixmap,
            divider_x,
            divider_top,
            divider_x,
            divider_bottom,
            theme.divider,
            1.0,
        );
    }
    if columns.show_type {
        let divider_x = columns.type_x - LIST_COLUMN_GAP * 0.5;
        paint::draw_line(
            pixmap,
            divider_x,
            divider_top,
            divider_x,
            divider_bottom,
            theme.divider,
            1.0,
        );
    }
    if columns.show_size {
        let divider_x = columns.size_right - LIST_SIZE_WIDTH - LIST_COLUMN_GAP * 0.5;
        paint::draw_line(
            pixmap,
            divider_x,
            divider_top,
            divider_x,
            divider_bottom,
            theme.divider,
            1.0,
        );
    }
    paint::draw_line(
        pixmap,
        area.x,
        area.y + LIST_HEADER_HEIGHT,
        area.right(),
        area.y + LIST_HEADER_HEIGHT,
        theme.divider,
        1.0,
    );
    let header_top = area.y;
    let name_right = columns.name_right();
    list_header_cell(
        pixmap,
        RectF::new(
            area.x + LIST_ROW_INSET - 4.0,
            header_top,
            (name_right + 4.0 - (area.x + LIST_ROW_INSET - 4.0)).max(20.0),
            LIST_HEADER_HEIGHT,
        ),
        columns.name_x,
        name_right - 8.0,
        tr("名称"),
        false,
        Some(SortKey::Name),
        app,
        theme,
        fonts,
        hits,
    );
    if columns.show_modified {
        list_header_cell(
            pixmap,
            RectF::new(
                columns.modified_x - 6.0,
                header_top,
                LIST_MODIFIED_WIDTH,
                LIST_HEADER_HEIGHT,
            ),
            columns.modified_x,
            columns.modified_x + LIST_MODIFIED_WIDTH - 14.0,
            if app.active_tab().location == Location::Trash { tr("删除日期") } else { tr("修改日期") },
            false,
            Some(SortKey::Modified),
            app,
            theme,
            fonts,
            hits,
        );
    }
    if columns.show_type {
        list_header_cell(
            pixmap,
            RectF::new(
                columns.type_x - 6.0,
                header_top,
                LIST_TYPE_WIDTH,
                LIST_HEADER_HEIGHT,
            ),
            columns.type_x,
            columns.type_x + LIST_TYPE_WIDTH - 14.0,
            tr("类型"),
            false,
            Some(SortKey::Type),
            app,
            theme,
            fonts,
            hits,
        );
    }
    if columns.show_size {
        list_header_cell(
            pixmap,
            RectF::new(
                columns.size_right - LIST_SIZE_WIDTH - 6.0,
                header_top,
                LIST_SIZE_WIDTH + 6.0,
                LIST_HEADER_HEIGHT,
            ),
            columns.size_right,
            columns.size_right - 8.0,
            tr("大小"),
            true,
            Some(SortKey::Size),
            app,
            theme,
            fonts,
            hits,
        );
    }
}

fn renaming(app: &FileManagerApp, entry: &std::path::Path) -> bool {
    app.prompt.as_ref().is_some_and(|p| matches!(&p.kind, PromptKind::Rename { path, .. } if path == entry))
}

#[allow(clippy::too_many_arguments)]
fn draw_entry_rows(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    area: RectF,
    entries: &[crate::fs::Entry],
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) -> f32 {
    let selected = &app.active_tab().selected;
    let scroll = app.active_tab().scroll;
    let hover = app.hover.clone();
    match app.view_mode {
        ViewMode::List => {
            let columns = ListColumns::for_area(area);
            let rows_area = RectF::new(
                area.x,
                area.y + LIST_HEADER_HEIGHT,
                area.width,
                (area.height - LIST_HEADER_HEIGHT).max(0.0),
            );
            let total = LIST_TOP_GAP + entries.len() as f32 * LIST_ROW_HEIGHT;
            let max_scroll = (total - rows_area.height).max(0.0);
            let scroll = scroll.min(max_scroll);

            // The gap is excluded so keyboard scrolling keeps the selected row fully visible.
            app.metrics.set((1, LIST_ROW_HEIGHT, rows_area.height - LIST_TOP_GAP));
            for (index, entry) in entries.iter().enumerate() {
                let row_y = rows_area.y + LIST_TOP_GAP + index as f32 * LIST_ROW_HEIGHT - scroll;
                let row = RectF::new(
                    rows_area.x + LIST_ROW_INSET,
                    row_y + 2.0,
                    rows_area.width - 2.0 * LIST_ROW_INSET,
                    34.0,
                );
                if row.bottom() <= rows_area.y {
                    continue;
                }
                if row.y >= rows_area.bottom() {
                    break;
                }
                let is_selected = selected.contains(&entry.path);
                let action = UiAction::Entry {
                    index,
                    name: entry.name.clone(),
                };
                let hovered = hover.as_ref() == Some(&action);
                if is_selected || hovered {
                    paint::fill_rounded_rect(
                        pixmap,
                        row.x,
                        row.y,
                        row.width,
                        row.height,
                        9.0,
                        if is_selected { theme.selected } else { theme.hover },
                    );
                }
                let icon = kind_symbol(entry.kind);
                symbols::draw(
                    pixmap,
                    icon,
                    row.x + LIST_ICON_INSET,
                    row.y + row.height * 0.5,
                    18.0,
                    kind_color(entry.kind, theme),
                    fonts,
                );
                let name = fonts.fit(
                    FontWeight::Medium,
                    if renaming(app, &entry.path) { "" } else { &entry.name },
                    13.0,
                    columns.name_max,
                );
                fonts.draw_centered(
                    pixmap,
                    FontWeight::Medium,
                    &name,
                    columns.name_x,
                    row.y + row.height * 0.5,
                    13.0,
                    if is_selected { theme.text } else { theme.text },
                    TextAlign::Left,
                );
                if columns.show_modified {
                    let modified = fonts.fit(
                        FontWeight::Regular,
                        &entry.modified_label,
                        12.0,
                        (LIST_MODIFIED_WIDTH - 8.0).max(24.0),
                    );
                    fonts.draw_centered(
                        pixmap,
                        FontWeight::Regular,
                        &modified,
                        columns.modified_x,
                        row.y + row.height * 0.5,
                        12.0,
                        theme.text_secondary,
                        TextAlign::Left,
                    );
                }
                if columns.show_type {
                    let kind = fonts.fit(
                        FontWeight::Regular,
                        kind_label(entry.kind),
                        12.0,
                        (LIST_TYPE_WIDTH - 8.0).max(24.0),
                    );
                    fonts.draw_centered(
                        pixmap,
                        FontWeight::Regular,
                        &kind,
                        columns.type_x,
                        row.y + row.height * 0.5,
                        12.0,
                        theme.text_secondary,
                        TextAlign::Left,
                    );
                }
                if columns.show_size {
                    fonts.draw_centered(
                        pixmap,
                        FontWeight::Regular,
                        &entry.size_label(),
                        columns.size_right,
                        row.y + row.height * 0.5,
                        12.0,
                        theme.text_secondary,
                        TextAlign::Right,
                    );
                }
                hits.push(UiHit { rect: clipped(row, rows_area), action });
            }
            // Paint the header after the rows so a partially scrolled row is
            // covered by the opaque header instead of bleeding into it.
            draw_list_header(pixmap, area, columns, app, theme, fonts, hits);
            draw_scrollbar(pixmap, rows_area, scroll, max_scroll, theme);
            max_scroll
        }
        ViewMode::Grid => {
            let columns = ((area.width + 8.0) / 112.0).floor().clamp(1.0, 12.0) as usize;
            let cell_width =
                ((area.width - 2.0 * LIST_ROW_INSET) / columns as f32).clamp(72.0, 112.0);
            let rows = entries.len().div_ceil(columns);
            let total = rows as f32 * GRID_CELL_HEIGHT;
            let max_scroll = (total - area.height).max(0.0);
            let scroll = scroll.min(max_scroll);
            app.metrics.set((columns, GRID_CELL_HEIGHT, area.height));
            for (index, entry) in entries.iter().enumerate() {
                let column = index % columns;
                let row = index / columns;
                let x = area.x + LIST_ROW_INSET + column as f32 * cell_width;
                let y = area.y + row as f32 * GRID_CELL_HEIGHT - scroll;
                let rect = RectF::new(x, y, cell_width, GRID_CELL_HEIGHT - 6.0);
                if rect.bottom() <= area.y {
                    continue;
                }
                if rect.y >= area.bottom() {
                    break;
                }
                let action = UiAction::Entry {
                    index,
                    name: entry.name.clone(),
                };
                let is_selected = selected.contains(&entry.path);
                let hovered = hover.as_ref() == Some(&action);
                if is_selected || hovered {
                    paint::fill_rounded_rect(
                        pixmap,
                        rect.x + 2.0,
                        rect.y,
                        rect.width - 4.0,
                        rect.height,
                        14.0,
                        if is_selected { theme.selected } else { theme.hover },
                    );
                }
                symbols::draw(
                    pixmap,
                    kind_symbol(entry.kind),
                    rect.x + rect.width * 0.5,
                    rect.y + 32.0,
                    44.0,
                    kind_color(entry.kind, theme),
                    fonts,
                );
                let name = fonts.fit(
                    FontWeight::Medium,
                    if renaming(app, &entry.path) { "" } else { &entry.name },
                    12.0,
                    rect.width - 12.0,
                );
                fonts.draw_centered(
                    pixmap,
                    FontWeight::Medium,
                    &name,
                    rect.x + rect.width * 0.5,
                    rect.y + 68.0,
                    12.0,
                    theme.text,
                    TextAlign::Center,
                );
                hits.push(UiHit { rect: clipped(rect, area), action });
            }
            draw_scrollbar(pixmap, area, scroll, max_scroll, theme);
            max_scroll
        }
    }
}

fn draw_entries(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    area: RectF,
    entries: &[crate::fs::Entry],
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) -> f32 {
    let list_clip = Rect::from_ltrb(area.x, area.y, area.right(), area.bottom());
    if let Some(clip) = list_clip {
        pixmap.push_clip_rect(clip);
    }
    let max_scroll = draw_entry_rows(pixmap, app, area, entries, theme, fonts, hits);
    if list_clip.is_some() {
        pixmap.pop_clip();
    }
    max_scroll
}

/// The visible part of a partly scrolled item stays clickable.
fn clipped(rect: RectF, area: RectF) -> RectF {
    let top = rect.y.max(area.y);
    RectF::new(rect.x, top, rect.width, (rect.bottom().min(area.bottom()) - top).max(0.0))
}

fn draw_scrollbar(pixmap: &mut Pixmap, area: RectF, scroll: f32, max_scroll: f32, theme: &ChromeTheme) {
    if max_scroll <= 0.0 || area.height <= 1.0 {
        return;
    }
    // Keep the thumb clear of both the rounded window contour and the bottom
    // edge; a bar flush against the 1 px border reads as a bulge in the frame.
    let track_x = area.right() - 7.0;
    let track_top = area.y + 2.0;
    let track_height = (area.height - 10.0).max(0.0);
    if track_height <= 1.0 {
        return;
    }
    let thumb_height = (track_height * track_height / (track_height + max_scroll))
        .max(24.0)
        .min(track_height);
    let thumb_y = track_top + (scroll / max_scroll) * (track_height - thumb_height);
    paint::fill_rounded_rect(
        pixmap,
        track_x,
        thumb_y,
        5.0,
        thumb_height,
        2.5,
        theme.scrollbar,
    );
}

fn draw_empty_state(
    pixmap: &mut Pixmap,
    area: RectF,
    message: &str,
    theme: &ChromeTheme,
    fonts: &Fonts,
) {
    let center_y = area.y + (area.height * 0.48).min(150.0);
    let fitted = fonts.fit(
        FontWeight::Regular,
        message,
        13.0,
        (area.width - 48.0).max(60.0),
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Regular,
        &fitted,
        area.x + area.width * 0.5,
        center_y,
        13.0,
        theme.text_secondary,
        TextAlign::Center,
    );
}

fn draw_status_bar(pixmap: &mut Pixmap, main: RectF, text: &str, theme: &ChromeTheme, fonts: &Fonts) {
    fonts.draw_centered(
        pixmap,
        FontWeight::Regular,
        text,
        main.x + main.width * 0.5,
        main.bottom() - 16.0,
        12.5,
        theme.text_secondary,
        TextAlign::Center,
    );
}

// ---------------------------------------------------------------------------
// Preview pane
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_preview(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    preview: &RectF,
    entries: &[crate::fs::Entry],
    theme: &ChromeTheme,
    fonts: &Fonts,
    cache: &mut ViewCache,
    hits: &mut Vec<UiHit>,
) {
    fonts.draw_centered(
        pixmap,
        FontWeight::SemiBold,
        tr("预览"),
        preview.x + 18.0,
        preview.y + 28.0,
        15.0,
        theme.text,
        TextAlign::Left,
    );
    let close = RectF::new(preview.right() - 42.0, preview.y + 14.0, 28.0, 28.0);
    let close_hover = hover_is(app, &UiAction::PreviewClose);
    if close_hover {
        paint::fill_rounded_rect(
            pixmap,
            close.x + 3.0,
            close.y + 3.0,
            22.0,
            22.0,
            11.0,
            theme.hover,
        );
    }
    symbols::draw(
        pixmap,
        Symbol::Close,
        close.x + 14.0,
        close.y + 14.0,
        12.0,
        theme.text_secondary,
        fonts,
    );
    hits.push(UiHit {
        rect: close,
        action: UiAction::PreviewClose,
    });
    paint::draw_line(
        pixmap,
        preview.x,
        preview.y + 48.0,
        preview.right(),
        preview.y + 48.0,
        theme.divider,
        1.0,
    );

    let selected = &app.active_tab().selected;
    let entry = if selected.len() == 1 {
        entries.iter().find(|entry| selected.contains(&entry.path))
    } else {
        None
    };
    let Some(entry) = entry else {
        symbols::draw(
            pixmap,
            Symbol::Preview,
            preview.x + preview.width * 0.5,
            preview.y + 150.0,
            46.0,
            theme.icon_muted,
            fonts,
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            tr("选择一个文件以预览"),
            preview.x + preview.width * 0.5,
            preview.y + 198.0,
            13.0,
            theme.text_secondary,
            TextAlign::Center,
        );
        return;
    };

    symbols::draw(
        pixmap,
        kind_symbol(entry.kind),
        preview.x + 40.0,
        preview.y + 82.0,
        40.0,
        kind_color(entry.kind, theme),
        fonts,
    );
    let name = fonts.fit(
        FontWeight::Medium,
        if renaming(app, &entry.path) { "" } else { &entry.name },
        14.0,
        (preview.width - 90.0).max(60.0),
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &name,
        preview.x + 72.0,
        preview.y + 70.0,
        14.0,
        theme.text,
        TextAlign::Left,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Regular,
        kind_label(entry.kind),
        preview.x + 72.0,
        preview.y + 93.0,
        12.0,
        theme.text_secondary,
        TextAlign::Left,
    );
    paint::draw_line(
        pixmap,
        preview.x + 16.0,
        preview.y + 124.0,
        preview.right() - 16.0,
        preview.y + 124.0,
        theme.divider,
        1.0,
    );

    let metadata = [
        (tr("类型"), kind_label(entry.kind).to_string()),
        (tr("大小"), entry.size_label()),
        (tr("修改时间"), entry.modified_label.clone()),
        (tr("位置"), entry.path.display().to_string()),
    ];
    for (row, (label, value)) in metadata.into_iter().enumerate() {
        let y = preview.y + 146.0 + row as f32 * 24.0;
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            label,
            preview.x + 18.0,
            y,
            12.0,
            theme.text_secondary,
            TextAlign::Left,
        );
        let value = fonts.fit(
            FontWeight::Regular,
            &value,
            12.0,
            (preview.width - 110.0).max(50.0),
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            &value,
            preview.x + 92.0,
            y,
            12.0,
            theme.text,
            TextAlign::Left,
        );
    }

    let body = RectF::new(
        preview.x + 16.0,
        preview.y + 256.0,
        preview.width - 32.0,
        (preview.height - 326.0).max(80.0),
    );
    if entry.is_dir {
        let message = fonts.fit(
            FontWeight::Regular,
            tr("文件夹没有内置预览"),
            12.5,
            body.width,
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            &message,
            preview.x + preview.width * 0.5,
            body.y + 30.0,
            12.5,
            theme.text_secondary,
            TextAlign::Center,
        );
    } else {
        ensure_preview(cache, entry);
        if let Some(loaded) = &cache.preview {
            if loaded.path == entry.path {
                match &loaded.data {
                    PreviewData::Image(image) => {
                        let scale = (body.width / image.width() as f32)
                            .min(body.height / image.height() as f32)
                            .min(1.0)
                            .max(0.01);
                        let width = image.width() as f32 * scale;
                        let height = image.height() as f32 * scale;
                        let x = body.x + (body.width - width) * 0.5;
                        let y = body.y + (body.height - height) * 0.5;
                        let paint = PixmapPaint {
                            quality: jiuxiao_gfx::FilterQuality::Bilinear,
                            ..PixmapPaint::default()
                        };
                        pixmap.draw_pixmap(
                            0,
                            0,
                            image.as_ref(),
                            &paint,
                            Transform::from_row(scale, 0.0, 0.0, scale, x.round(), y.round()),
                            None,
                        );
                    }
                    PreviewData::Text(lines) => {
                        let line_height = 18.0;
                        let max_lines = ((body.height / line_height).floor() as usize).max(1);
                        for (row, line) in lines.iter().take(max_lines).enumerate() {
                            let text = fonts.fit(
                                FontWeight::Regular,
                                line,
                                11.5,
                                body.width,
                            );
                            fonts.draw_centered(
                                pixmap,
                                FontWeight::Regular,
                                &text,
                                body.x,
                                body.y + 10.0 + row as f32 * line_height,
                                11.5,
                                theme.text,
                                TextAlign::Left,
                            );
                        }
                    }
                    PreviewData::Unavailable(reason) => {
                        let message = fonts.fit(
                            FontWeight::Regular,
                            reason,
                            12.5,
                            body.width,
                        );
                        fonts.draw_centered(
                            pixmap,
                            FontWeight::Regular,
                            &message,
                            preview.x + preview.width * 0.5,
                            body.y + 30.0,
                            12.5,
                            theme.text_secondary,
                            TextAlign::Center,
                        );
                    }
                }
            }
        }
    }

    if !entry.is_dir {
        let button = RectF::new(
            preview.x + 16.0,
            preview.bottom() - 52.0,
            preview.width - 32.0,
            34.0,
        );
        let hovered = hover_is(app, &UiAction::OpenExternal);
        paint::fill_rounded_rect(
            pixmap,
            button.x,
            button.y,
            button.width,
            button.height,
            10.0,
            if hovered { theme.hover } else { theme.field },
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            tr("用默认应用打开"),
            button.x + button.width * 0.5,
            button.y + button.height * 0.5,
            13.0,
            theme.text,
            TextAlign::Center,
        );
        hits.push(UiHit {
            rect: button,
            action: UiAction::OpenExternal,
        });
    }
}

fn ensure_preview(cache: &mut ViewCache, entry: &crate::fs::Entry) {
    let same = cache.preview.as_ref().is_some_and(|loaded| {
        loaded.path == entry.path
            && loaded.modified == entry.modified
            && loaded.len == entry.size
    });
    if same {
        return;
    }
    let data = if entry.is_dir {
        PreviewData::Unavailable(tr("文件夹没有内置预览").into())
    } else if entry.kind == FileKind::Image {
        match image::open(&entry.path) {
            Ok(mut image) => match image_to_pixmap({
                if image.width() > 1024 || image.height() > 1024 {
                    image = image.thumbnail(1024, 1024);
                }
                image.into_rgba8()
            }) {
                Some(pixmap) => PreviewData::Image(pixmap),
                None => PreviewData::Unavailable(tr("无法解码此图片").into()),
            },
            Err(_) => PreviewData::Unavailable(tr("无法解码此图片").into()),
        }
    } else if is_previewable_text(&entry.name) {
        // Read only the head: a multi-gigabyte log must not be loaded whole.
        let mut bytes = Vec::new();
        match fs::File::open(&entry.path).and_then(|file| file.take(96 * 1024).read_to_end(&mut bytes)) {
            Ok(_) => {
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<String> = text.lines().take(180).map(str::to_string).collect();
                PreviewData::Text(lines)
            }
            Err(_) => PreviewData::Unavailable(tr("无法读取此文件").into()),
        }
    } else {
        PreviewData::Unavailable(tr("此文件类型暂无内置预览").into())
    };
    cache.preview = Some(PreviewLoaded {
        path: entry.path.clone(),
        modified: entry.modified,
        len: entry.size,
        data,
    });
}

fn image_to_pixmap(image: image::RgbaImage) -> Option<Pixmap> {
    let (width, height) = image.dimensions();
    let mut data = image.into_raw();
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, IntSize::from_wh(width, height)?)
}

// ---------------------------------------------------------------------------
// Menus, dialogs and toast
// ---------------------------------------------------------------------------

fn menu_icon(action: crate::app::MenuAction) -> Symbol {
    use crate::app::MenuAction as A;
    match action {
        A::NewFolder => Symbol::Folder,
        A::NewTextFile => Symbol::Document,
        A::SortBy(_) | A::ToggleSortDirection => Symbol::Sort,
        A::ViewList => Symbol::List,
        A::ViewGrid => Symbol::Grid,
        A::Refresh => Symbol::Refresh,
        A::NewTab => Symbol::Plus,
        A::TogglePreview | A::Preview => Symbol::Preview,
        A::ToggleHidden => Symbol::Eye,
        A::EmptyTrash | A::Delete => Symbol::Delete,
        A::Open => Symbol::FolderFill,
        A::OpenWith | A::OpenApp(_) => Symbol::Grid,
        A::AlwaysUse => Symbol::Pin,
        A::Rename => Symbol::Rename,
        A::Cut => Symbol::Scissors,
        A::Copy => Symbol::Copy,
        A::Paste => Symbol::Paste,
        A::Restore => Symbol::ArrowUp,
        A::Pin => Symbol::Pin,
        A::Unpin => Symbol::PinFill,
        A::OpenTab => Symbol::Plus,
        _ => Symbol::Info,
    }
}

/// Size of the drag image. The compositor relies on it to put the icon under
/// the pointer, the same way as for desktop icons.
pub const GHOST_SIZE: (u32, u32) = (96, 104);

/// Drag icon that follows the pointer: the dragged entries' own icons, exactly
/// as the current view draws them. `entries` starts with the grabbed one, whose
/// name is shown; several are stacked behind it, with a count. The compositor
/// fades the image and says what a release will do.
pub fn ghost_pixmap(fonts: &Fonts, dark: bool, entries: &[crate::fs::Entry], grid: bool) -> Option<Pixmap> {
    let theme = ChromeTheme::for_mode(dark);
    let first = entries.first()?;
    // The drag icon is handed to the compositor through wl_shm, so rasterize
    // it on the CPU instead of rendering on the GPU and reading it back.
    let mut pixmap = Pixmap::new_raster(GHOST_SIZE.0, GHOST_SIZE.1)?;
    let size = if grid { 44.0 } else { 18.0 };
    let layers = entries.len().min(paint::DRAG_STACK.len());
    let offsets = &paint::DRAG_STACK[paint::DRAG_STACK.len() - layers..];
    // Back to front, so the grabbed entry ends up on top.
    for (entry, &offset) in entries[..layers].iter().rev().zip(offsets) {
        if layers > 1 {
            paint::drag_stack_card(&mut pixmap, offset, theme.header, theme.field_border);
        }
        symbols::draw(&mut pixmap, kind_symbol(entry.kind), 48.0 + offset.0, 38.0 + offset.1, size, kind_color(entry.kind, &theme), fonts);
    }
    let name = fonts.fit(FontWeight::Medium, &first.name, 12.0, 88.0);
    // Readable over the wallpaper and over windows alike.
    for (offset, color) in [(1.0, Color::from_rgba8(0, 0, 0, 190)), (0.0, Color::WHITE)] {
        fonts.draw_centered(&mut pixmap, FontWeight::Medium, &name, 48.0 + offset, 82.0 + offset, 12.0, color, TextAlign::Center);
    }
    if entries.len() > 1 {
        paint::fill_circle(&mut pixmap, 80.0, 62.0, 11.0, Color::from_rgba8(45, 110, 240, 235));
        fonts.draw_centered(&mut pixmap, FontWeight::SemiBold, &entries.len().to_string(), 80.0, 62.0, 12.0, Color::WHITE, TextAlign::Center);
    }
    Some(pixmap)
}

fn draw_menu(
    pixmap: &mut Pixmap,
    app: &FileManagerApp,
    menu: &Menu,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    use jiuxiao_ui::controls::menu as ui_menu;
    if menu.remote {
        return;
    }
    let screen = (pixmap.width() as f32, pixmap.height() as f32);
    let rows: Vec<ui_menu::Row> = menu
        .items
        .iter()
        .map(|item| ui_menu::Row {
            label: &item.label,
            icon: menu_icon(item.action),
            shortcut: item.shortcut,
            enabled: item.enabled,
            checked: item.checked,
        })
        .collect();
    // Right-click menus open at the pointer; only "Open with" stays beside its item.
    let panel = match menu.anchor.filter(|_| matches!(menu.kind, crate::app::MenuKind::OpenWith)) {
        Some(item) => ui_menu::place_beside(item, &rows, screen, fonts),
        None => ui_menu::place(menu.x, menu.y, &rows, screen, fonts),
    };
    let hover = (0..rows.len()).find(|&i| hover_is(app, &UiAction::MenuItem(i)));
    ui_menu::draw(pixmap, panel, &rows, hover, theme, fonts);
    for index in 0..rows.len() {
        hits.push(UiHit { rect: ui_menu::row_rect(panel, index), action: UiAction::MenuItem(index) });
    }
}

fn draw_prompt(
    pixmap: &mut Pixmap,
    prompt: &Prompt,
    view_mode: ViewMode,
    focus_confirm: bool,
    theme: &ChromeTheme,
    fonts: &Fonts,
    hits: &mut Vec<UiHit>,
) {
    let window_w = pixmap.width() as f32;
    let window_h = pixmap.height() as f32;
    if let PromptKind::Rename { path, edit } = &prompt.kind {
        let target = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let place = hits.iter().find_map(|hit| match &hit.action {
            UiAction::Entry { name, .. } if *name == target => Some(hit.rect),
            _ => None,
        });
        if let Some(r) = place {
            let (x, y, centered) = match view_mode {
                ViewMode::Grid => (r.x + r.width * 0.5, r.y + 68.0, true),
                ViewMode::List => (r.x + LIST_NAME_INSET - LIST_ROW_INSET, r.y + r.height * 0.5, false),
            };
            edit.draw(pixmap, fonts, 12.0, x, y, centered);
            let (left, top, w, h) = edit.frame(fonts, 12.0, x, y, centered, window_w);
            hits.push(UiHit { rect: RectF::new(left, top, w, h), action: UiAction::PromptInput });
        }
        return;
    }
    if matches!(prompt.kind, PromptKind::EmptyTrash | PromptKind::ConfirmDelete { .. }) {
        let spec = dialog::Confirm {
            title: &prompt.title,
            body: &prompt.body,
            cancel: tr("取消"),
            confirm: &prompt.confirm_label,
            destructive: prompt.destructive,
        };
        let at = dialog::draw(pixmap, &spec, Some(focus_confirm), theme, fonts);
        hits.push(UiHit { rect: at.cancel, action: UiAction::PromptCancel });
        hits.push(UiHit { rect: at.confirm, action: UiAction::PromptConfirm });
        return;
    }
    let has_input = matches!(prompt.kind, PromptKind::Rename { .. });
    let width = 440.0_f32.min(window_w - 48.0);
    let info = matches!(prompt.kind, PromptKind::Info);
    let height = if has_input {
        236.0
    } else if info {
        260.0
    } else {
        194.0
    };
    let x = (window_w - width) * 0.5;
    let y = (window_h - height) * 0.5;
    paint::fill_rounded_rect(pixmap, x, y, width, height, 20.0, theme.header);
    paint::stroke_rounded_rect(
        pixmap,
        x + 0.5,
        y + 0.5,
        width - 1.0,
        height - 1.0,
        20.0,
        theme.field_border,
        1.0,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::SemiBold,
        &prompt.title,
        x + 28.0,
        y + 38.0,
        18.0,
        theme.text,
        TextAlign::Left,
    );
    for (row, line) in prompt.body.lines().enumerate() {
        let line = fonts.fit(FontWeight::Regular, line, 13.0, width - 56.0);
        fonts.draw_centered(
            pixmap,
            FontWeight::Regular,
            &line,
            x + 28.0,
            y + 68.0 + row as f32 * 21.0,
            13.0,
            theme.text_secondary,
            TextAlign::Left,
        );
    }
    let mut button_top = y + height - 58.0;
    if has_input {
        let field = RectF::new(x + 24.0, y + 94.0, width - 48.0, 42.0);
        paint::fill_rounded_rect(
            pixmap,
            field.x,
            field.y,
            field.width,
            field.height,
            10.0,
            theme.field,
        );
        paint::stroke_rounded_rect(
            pixmap,
            field.x + 0.5,
            field.y + 0.5,
            field.width - 1.0,
            field.height - 1.0,
            10.0,
            theme.accent,
            1.5,
        );
        let mut value = prompt.value.clone();
        if fonts.measure(FontWeight::Medium, &value, 14.0) > field.width - 28.0 {
            while !value.is_empty()
                && fonts.measure(FontWeight::Medium, &format!("…{value}"), 14.0) > field.width - 28.0
            {
                value.remove(0);
            }
            value.insert(0, '…');
        }
        let advance = fonts.measure(FontWeight::Medium, &value, 14.0);
        if prompt.select_all && advance > 0.0 {
            paint::fill_rounded_rect(
                pixmap,
                field.x + 12.0,
                field.y + 8.0,
                advance + 4.0,
                field.height - 16.0,
                5.0,
                theme.accent_soft,
            );
        }
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &value,
            field.x + 14.0,
            field.y + field.height * 0.5,
            14.0,
            theme.text,
            TextAlign::Left,
        );
        if !prompt.select_all {
            let caret_x = (field.x + 16.0 + advance).min(field.right() - 12.0);
            paint::draw_line(
                pixmap,
                caret_x,
                field.y + 10.0,
                caret_x,
                field.bottom() - 10.0,
                theme.accent,
                1.5,
            );
        }
        if let Some(hint) = &prompt.hint {
            fonts.draw_centered(
                pixmap,
                FontWeight::Regular,
                hint,
                x + 28.0,
                y + 152.0,
                11.5,
                theme.text_secondary,
                TextAlign::Left,
            );
        }
        hits.push(UiHit {
            rect: field,
            action: UiAction::PromptInput,
        });
        button_top = y + height - 58.0;
    }
    let confirm = RectF::new(x + width - 28.0 - 104.0, button_top, 104.0, 36.0);
    let cancel = RectF::new(confirm.x - 10.0 - 92.0, button_top, 92.0, 36.0);
    paint::fill_rounded_rect(
        pixmap,
        cancel.x,
        cancel.y,
        cancel.width,
        cancel.height,
        10.0,
        theme.field,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        tr("取消"),
        cancel.x + cancel.width * 0.5,
        cancel.y + cancel.height * 0.5,
        13.5,
        theme.text,
        TextAlign::Center,
    );
    let confirm_color = if prompt.destructive {
        theme.close_hover
    } else {
        theme.accent
    };
    paint::fill_rounded_rect(
        pixmap,
        confirm.x,
        confirm.y,
        confirm.width,
        confirm.height,
        10.0,
        confirm_color,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Medium,
        &prompt.confirm_label,
        confirm.x + confirm.width * 0.5,
        confirm.y + confirm.height * 0.5,
        13.5,
        rgba([255, 255, 255], 255),
        TextAlign::Center,
    );
    hits.push(UiHit {
        rect: cancel,
        action: UiAction::PromptCancel,
    });
    if matches!(prompt.kind, PromptKind::Conflict { .. }) {
        for (slot, label, choice) in [(2.0, tr("跳过"), Conflict::Skip), (1.0, tr("覆盖"), Conflict::Replace)] {
            let button = RectF::new(cancel.x - slot * 86.0, button_top, 80.0, 36.0);
            paint::fill_rounded_rect(pixmap, button.x, button.y, button.width, button.height, 10.0, theme.field);
            fonts.draw_centered(pixmap, FontWeight::Medium, label, button.x + 40.0, button.y + 18.0, 13.5, theme.text, TextAlign::Center);
            hits.push(UiHit { rect: button, action: UiAction::PromptChoice(choice) });
        }
    }
    hits.push(UiHit {
        rect: confirm,
        action: UiAction::PromptConfirm,
    });
}

fn draw_progress(pixmap: &mut Pixmap, transfer: &Transfer, theme: &ChromeTheme, fonts: &Fonts) {
    let done = transfer.job.done.load(Ordering::Relaxed);
    let total = transfer.job.total.load(Ordering::Relaxed);
    let x = (pixmap.width() as f32 - 340.0).max(20.0);
    let y = (pixmap.height() as f32 - 134.0).max(20.0);
    paint::fill_rounded_rect(pixmap, x, y, 320.0, 56.0, 10.0, theme.header);
    paint::stroke_rounded_rect(pixmap, x + 0.5, y + 0.5, 319.0, 55.0, 10.0, theme.field_border, 1.0);
    let verb = if transfer.cut { "正在移动 {0} / {1}（Esc 取消）" } else { "正在复制 {0} / {1}（Esc 取消）" };
    let text = trf(verb, &[&human_size(done), &human_size(total)]);
    fonts.draw_centered(pixmap, FontWeight::Regular, &text, x + 16.0, y + 20.0, 12.5, theme.text, TextAlign::Left);
    paint::fill_rounded_rect(pixmap, x + 16.0, y + 38.0, 288.0, 6.0, 3.0, theme.pressed);
    let ratio = (done as f64 / total.max(1) as f64).min(1.0) as f32;
    if ratio > 0.0 {
        paint::fill_rounded_rect(pixmap, x + 16.0, y + 38.0, (288.0 * ratio).max(6.0), 6.0, 3.0, theme.accent);
    }
}

fn draw_toast(pixmap: &mut Pixmap, text: &str, theme: &ChromeTheme, fonts: &Fonts) {
    let window_w = pixmap.width() as f32;
    let window_h = pixmap.height() as f32;
    let fitted = fonts.fit(FontWeight::Regular, text, 12.5, (window_w - 96.0).max(80.0));
    let width = (fonts.measure(FontWeight::Regular, &fitted, 12.5) + 32.0).max(96.0);
    let x = (window_w - width - 20.0).max(20.0);
    let y = (window_h - 70.0).max(20.0);
    paint::fill_rounded_rect(pixmap, x, y, width, 36.0, 10.0, theme.header);
    paint::stroke_rounded_rect(
        pixmap,
        x + 0.5,
        y + 0.5,
        width - 1.0,
        35.0,
        10.0,
        theme.field_border,
        1.0,
    );
    fonts.draw_centered(
        pixmap,
        FontWeight::Regular,
        &fitted,
        x + width * 0.5,
        y + 18.0,
        12.5,
        theme.text,
        TextAlign::Center,
    );
}

/// Hand a freshly opened right-click menu to the compositor. Toolbar
/// drop-downs stay in the window, as does everything on other compositors.
pub fn send_context_menu(app: &mut FileManagerApp) -> Option<std::os::unix::net::UnixStream> {
    use crate::app::MenuKind as K;
    use jiuxiao_ui::controls::menu as ui_menu;
    let menu = app.menu.as_mut()?;
    if menu.remote || matches!(menu.kind, K::New | K::Sort | K::View | K::More) {
        return None;
    }
    let rows: Vec<ui_menu::Row> = menu
        .items
        .iter()
        .map(|item| ui_menu::Row {
            label: &item.label,
            icon: menu_icon(item.action.clone()),
            shortcut: item.shortcut,
            enabled: item.enabled,
            checked: item.checked,
        })
        .collect();
    // The compositor knows the pointer, not where this window is.
    let anchor = match (menu.kind, menu.anchor) {
        (K::OpenWith, _) => ui_menu::remote::Anchor::Previous,
        (_, Some(item)) => ui_menu::remote::Anchor::Item { dx: item.x - menu.x, dy: item.y - menu.y, width: item.width, height: item.height },
        _ => ui_menu::remote::Anchor::Pointer,
    };
    let stream = ui_menu::remote::request(&rows, anchor)?;
    menu.remote = true;
    Some(stream)
}
