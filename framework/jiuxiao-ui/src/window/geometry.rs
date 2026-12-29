//! Layout of every chrome region, shared by rendering and hit testing.

use super::{
    model::WindowChromeState,
    tokens::*,
};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn inset(self, amount: f32) -> Self {
        Self {
            x: self.x + amount,
            y: self.y + amount,
            width: (self.width - amount * 2.0).max(0.0),
            height: (self.height - amount * 2.0).max(0.0),
        }
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabPlacement {
    pub index: usize,
    pub rect: RectF,
    pub close: Option<RectF>,
    pub icon_rect: RectF,
    pub label_rect: RectF,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChromeLayout {
    pub width: f32,
    pub height: f32,
    pub tab_bar: RectF,
    pub tabs: Vec<TabPlacement>,
    pub hidden_tabs: Vec<usize>,
    pub new_tab: RectF,
    pub tab_overflow: Option<RectF>,
    pub minimize: RectF,
    pub maximize: RectF,
    pub close: RectF,
    pub header: RectF,
    pub address: RectF,
    pub address_refresh: RectF,
    pub search: RectF,
    pub back: RectF,
    pub forward: RectF,
    pub up: RectF,
    pub toolbar: Option<RectF>,
    pub content: RectF,
    pub sidebar: RectF,
    pub content_main: RectF,
}

impl ChromeLayout {
    pub fn new(state: &WindowChromeState, width: f32, height: f32) -> Self {
        let width = width.max(1.0);
        let height = height.max(1.0);
        let controls_left = (width - WINDOW_CONTROL_CLUSTER).max(TAB_LEFT + 64.0);
        let new_tab_width = NEW_TAB_WIDTH;
        let available = (controls_left - TAB_LEFT - NEW_TAB_GAP - new_tab_width - 8.0).max(0.0);

        let tab_count = state.tabs.len();
        let mut tab_width = TAB_MAX_WIDTH;
        let mut visible_count = tab_count;
        let mut hidden_tabs = Vec::new();

        if tab_count > 0 {
            let preferred = tab_count as f32 * TAB_MAX_WIDTH + (tab_count.saturating_sub(1)) as f32 * TAB_GAP;
            if preferred > available {
                let distributed =
                    (available - (tab_count.saturating_sub(1)) as f32 * TAB_GAP) / tab_count as f32;
                if distributed >= TAB_MIN_WIDTH {
                    tab_width = distributed.min(TAB_MAX_WIDTH);
                } else {
                    let with_overflow = (available - 28.0 - TAB_GAP).max(0.0);
                    visible_count = ((with_overflow + TAB_GAP) / (TAB_MIN_WIDTH + TAB_GAP))
                        .floor()
                        .max(1.0) as usize;
                    visible_count = visible_count.min(tab_count);
                    tab_width = TAB_MIN_WIDTH;
                }
            }
        }

        let start = if tab_count == 0 {
            0
        } else if state.active_tab < visible_count {
            0
        } else {
            (state.active_tab + 1 - visible_count).min(tab_count - visible_count)
        };
        let visible_end = (start + visible_count).min(tab_count);
        let visible: Vec<usize> = (start..visible_end).collect();
        if visible_count < tab_count {
            hidden_tabs = (0..tab_count)
                .filter(|index| !visible.contains(index))
                .collect();
        }

        let mut tabs = Vec::new();
        let mut cursor_x = TAB_LEFT;
        for index in visible {
            let rect = RectF::new(cursor_x, TAB_TOP, tab_width, TAB_HEIGHT);
            let close = state.tabs[index].closeable.then(|| {
                RectF::new(
                    rect.right() - TAB_CLOSE_INSET,
                    TAB_TOP + (TAB_HEIGHT - TAB_CLOSE_HIT) * 0.5,
                    TAB_CLOSE_HIT,
                    TAB_CLOSE_HIT,
                )
            });
            let icon_rect = RectF::new(
                rect.x + TAB_ICON_INSET - TAB_ICON_SIZE * 0.5,
                TAB_TOP + (TAB_HEIGHT - TAB_ICON_SIZE) * 0.5,
                TAB_ICON_SIZE,
                TAB_ICON_SIZE,
            );
            let label_rect = RectF::new(
                rect.x + TAB_LABEL_INSET,
                TAB_TOP,
                (rect.right() - TAB_CLOSE_INSET - 4.0 - (rect.x + TAB_LABEL_INSET)).max(0.0),
                TAB_HEIGHT,
            );
            tabs.push(TabPlacement {
                index,
                rect,
                close,
                icon_rect,
                label_rect,
            });
            cursor_x = rect.right() + TAB_GAP;
        }

        let tab_overflow = (visible_count < tab_count).then(|| {
            let rect = RectF::new(cursor_x, TAB_TOP, 28.0, TAB_HEIGHT);
            cursor_x = rect.right() + TAB_GAP;
            rect
        });
        let new_tab = RectF::new(cursor_x, TAB_TOP, NEW_TAB_WIDTH, NEW_TAB_HEIGHT);

        let control_y = WINDOW_CONTROL_TOP;
        let close = RectF::new(
            width - WINDOW_CONTROL_RIGHT_INSET - WINDOW_CONTROL_WIDTH,
            control_y,
            WINDOW_CONTROL_WIDTH,
            WINDOW_CONTROL_HEIGHT,
        );
        let maximize = RectF::new(
            close.x - WINDOW_CONTROL_WIDTH - WINDOW_CONTROL_GAP,
            control_y,
            WINDOW_CONTROL_WIDTH,
            WINDOW_CONTROL_HEIGHT,
        );
        let minimize = RectF::new(
            maximize.x - WINDOW_CONTROL_WIDTH - WINDOW_CONTROL_GAP,
            control_y,
            WINDOW_CONTROL_WIDTH,
            WINDOW_CONTROL_HEIGHT,
        );

        let content_top = if state.show_toolbar {
            CONTENT_TOP
        } else {
            CONTENT_TOP_NO_TOOLBAR
        };
        let header = RectF::new(0.0, HEADER_TOP, width, content_top - HEADER_TOP);
        let search_width = if width >= 1000.0 { SEARCH_WIDTH } else { 260.0 };
        let search = RectF::new(
            (width - FIELD_RIGHT_INSET - search_width).max(FIELD_LEFT + 220.0),
            FIELD_TOP,
            search_width,
            FIELD_HEIGHT,
        );
        let address = RectF::new(
            FIELD_LEFT,
            FIELD_TOP,
            (search.x - FIELD_GAP - FIELD_LEFT).max(120.0),
            FIELD_HEIGHT,
        );
        let address_refresh = RectF::new(
            address.right() - FIELD_REFRESH_WIDTH,
            address.y,
            FIELD_REFRESH_WIDTH,
            address.height,
        );

        let nav_y = FIELD_TOP + (FIELD_HEIGHT - NAV_BUTTON_SIZE) * 0.5;
        let back = RectF::new(NAV_BACK_X - NAV_BUTTON_SIZE * 0.5, nav_y, NAV_BUTTON_SIZE, NAV_BUTTON_SIZE);
        let forward = RectF::new(
            NAV_FORWARD_X - NAV_BUTTON_SIZE * 0.5,
            nav_y,
            NAV_BUTTON_SIZE,
            NAV_BUTTON_SIZE,
        );
        let up = RectF::new(NAV_UP_X - NAV_BUTTON_SIZE * 0.5, nav_y, NAV_BUTTON_SIZE, NAV_BUTTON_SIZE);

        let toolbar = state
            .show_toolbar
            .then(|| RectF::new(0.0, TOOLBAR_TOP, width, TOOLBAR_HEIGHT));
        let content = RectF::new(0.0, content_top, width, (height - content_top).max(0.0));
        let sidebar_width = if width >= 800.0 { SIDEBAR_WIDTH } else { 200.0 };
        let sidebar = RectF::new(0.0, content_top, sidebar_width, content.height);
        let content_main = RectF::new(
            sidebar.right() + SIDEBAR_DIVIDER,
            content_top,
            (width - sidebar.right() - SIDEBAR_DIVIDER).max(0.0),
            content.height,
        );

        Self {
            width,
            height,
            tab_bar: RectF::new(0.0, 0.0, width, TAB_BAR_HEIGHT),
            tabs,
            hidden_tabs,
            new_tab,
            tab_overflow,
            minimize,
            maximize,
            close,
            header,
            address,
            address_refresh,
            search,
            back,
            forward,
            up,
            toolbar,
            content,
            sidebar,
            content_main,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::model::{ChromeTab, WindowChromeState};

    #[test]
    fn reference_width_matches_measured_rectangles() {
        let state = WindowChromeState::default();
        let layout = ChromeLayout::new(&state, 1200.0, 804.0);
        assert_eq!(layout.tabs.len(), 1);
        assert_eq!(layout.tabs[0].rect, RectF::new(12.0, 6.0, 220.0, 32.0));
        assert_eq!(layout.new_tab, RectF::new(234.0, 6.0, 28.0, 32.0));
        assert_eq!(layout.address, RectF::new(144.0, 49.0, 704.0, 38.0));
        assert_eq!(layout.search, RectF::new(856.0, 49.0, 320.0, 38.0));
        assert_eq!(layout.content, RectF::new(0.0, 138.0, 1200.0, 666.0));
        assert_eq!(layout.sidebar.width, 184.0);
        assert_eq!(layout.close.x, 1156.0);
        assert_eq!(layout.maximize.x, 1120.0);
        assert_eq!(layout.minimize.x, 1084.0);
    }

    #[test]
    fn tab_overflow_shrinks_then_hides_without_losing_active_tab() {
        let mut state = WindowChromeState::default();
        state.tabs = (0..20).map(|i| ChromeTab::home(format!("tab {i}"))).collect();
        state.active_tab = 15;
        let layout = ChromeLayout::new(&state, 1200.0, 804.0);
        assert!(layout.hidden_tabs.len() > 0);
        assert!(layout.tabs.iter().any(|tab| tab.index == 15));
        assert!(layout.tabs.iter().all(|tab| tab.rect.width >= TAB_MIN_WIDTH));
        assert!(layout.tabs.iter().all(|tab| tab.rect.right() <= layout.tab_overflow.unwrap().x + 0.01));
    }
}
