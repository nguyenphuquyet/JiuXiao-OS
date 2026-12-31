//! Tab strip and window-control rendering.

use jiuxiao_gfx::{Pixmap, PixmapPaint, Transform};

use crate::{
    controls::icons::IconCache,
    typography::{FontWeight, Fonts, TextAlign},
};

use super::{
    geometry::{ChromeLayout, RectF},
    icons::{draw_glyph, ChromeGlyph},
    model::{ChromeAction, TabIcon, WindowChromeState},
    theme::ChromeTheme,
    tokens::*,
    ChromeHit,
};

pub(crate) fn render(
    pixmap: &mut Pixmap,
    state: &WindowChromeState,
    layout: &ChromeLayout,
    fonts: &Fonts,
    icons: &mut IconCache,
    theme: &ChromeTheme,
) -> Vec<ChromeHit> {
    let mut hits = vec![ChromeHit {
        rect: layout.tab_bar,
        action: ChromeAction::BeginWindowDrag,
    }];

    if let Some(title) = &state.dialog_title {
        let y = layout.close.y + layout.close.height * 0.5;
        let fitted = fonts.fit(FontWeight::SemiBold, title, 14.0, layout.close.x - 30.0);
        fonts.draw_centered(pixmap, FontWeight::SemiBold, &fitted, 22.0, y, 14.0, theme.text, TextAlign::Left);
        let close = (layout.close, ChromeGlyph::Close, ChromeAction::CloseWindow);
        draw_control(pixmap, close.0, close.1, close.2, state, theme, y, fonts, &mut hits);
        return hits;
    }

    for placement in &layout.tabs {
        let index = placement.index;
        let tab = &state.tabs[index];
        let active = state.active_tab == index;
        let hovered = state.hover == Some(ChromeAction::ActivateTab(index))
            || state.hover == Some(ChromeAction::CloseTab(index));
        let center_y = placement.rect.y + placement.rect.height * 0.5 + 1.5;
        let surface = if active {
            theme.tab_active
        } else {
            theme.tab_hover
        };
        if active || hovered {
            // The active tab continues down to the header so it reads as one
            // connected surface. Inactive/hover tabs keep their compact shape.
            let height = if active {
                (HEADER_TOP - placement.rect.y).max(placement.rect.height)
            } else {
                placement.rect.height
            };
            fill_top_rounded(
                pixmap,
                RectF::new(
                    placement.rect.x,
                    placement.rect.y,
                    placement.rect.width,
                    height,
                ),
                TAB_RADIUS,
                surface,
            );
        }

        let icon_center = (
            placement.icon_rect.x + placement.icon_rect.width * 0.5,
            center_y,
        );
        match &tab.icon {
            TabIcon::Home => draw_glyph(
                pixmap,
                ChromeGlyph::Home,
                icon_center.0,
                icon_center.1,
                TAB_ICON_SIZE,
                theme.accent,
                fonts,
            ),
            TabIcon::Folder => draw_glyph(
                pixmap,
                ChromeGlyph::Folder,
                icon_center.0,
                icon_center.1,
                TAB_ICON_SIZE,
                theme.accent,
                fonts,
            ),
            TabIcon::Document => draw_glyph(
                pixmap,
                ChromeGlyph::Document,
                icon_center.0,
                icon_center.1,
                TAB_ICON_SIZE,
                theme.icon,
                fonts,
            ),
            TabIcon::SmartFolder => draw_glyph(
                pixmap,
                ChromeGlyph::SmartFolder,
                icon_center.0,
                icon_center.1,
                TAB_ICON_SIZE,
                theme.accent,
                fonts,
            ),
            TabIcon::Trash => draw_glyph(
                pixmap,
                ChromeGlyph::Recycle,
                icon_center.0,
                icon_center.1,
                TAB_ICON_SIZE,
                theme.accent,
                fonts,
            ),
            TabIcon::App(name) => {
                let icon = icons.get(Some(name), name, 20, fonts);
                pixmap.draw_pixmap(
                    placement.icon_rect.x.round() as i32 - 1,
                    (center_y - 10.0).round() as i32,
                    icon.as_ref().as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            TabIcon::None => {}
        }

        let label = fonts.fit(
            FontWeight::Medium,
            &tab.title,
            TAB_LABEL_PX,
            placement.label_rect.width,
        );
        fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &label,
            placement.label_rect.x,
            center_y,
            TAB_LABEL_PX,
            theme.text,
            TextAlign::Left,
        );

        if let Some(close) = placement.close {
            let close_hovered = state.hover == Some(ChromeAction::CloseTab(index));
            let (cx, cy) = close.center();
            if close_hovered {
                crate::controls::paint::fill_rounded_rect(
                    pixmap,
                    cx - 11.0,
                    cy - 11.0,
                    22.0,
                    22.0,
                    11.0,
                    theme.close_hover,
                );
            }
            draw_glyph(
                pixmap,
                ChromeGlyph::Close,
                cx,
                cy,
                12.0,
                if close_hovered {
                    theme.close_icon_hover
                } else {
                    theme.text_secondary
                },
                fonts,
            );
        }

        hits.push(ChromeHit {
            rect: placement.rect,
            action: ChromeAction::ActivateTab(index),
        });
        if let Some(close) = placement.close {
            hits.push(ChromeHit {
                rect: close,
                action: ChromeAction::CloseTab(index),
            });
        }
    }

    let new_center = layout.new_tab.center();
    if state.hover == Some(ChromeAction::NewTab) {
        crate::controls::paint::fill_rounded_rect(
            pixmap,
            layout.new_tab.x + 2.0,
            layout.new_tab.y + 4.0,
            layout.new_tab.width - 4.0,
            layout.new_tab.height - 8.0,
            6.0,
            theme.hover,
        );
    }
    draw_glyph(
        pixmap,
        ChromeGlyph::Plus,
        new_center.0,
        new_center.1 + 1.5,
        15.0,
        theme.text_secondary,
        fonts,
    );
    hits.push(ChromeHit {
        rect: layout.new_tab,
        action: ChromeAction::NewTab,
    });

    if let Some(overflow) = layout.tab_overflow {
        if state.hover == Some(ChromeAction::ToggleTabMenu) {
            crate::controls::paint::fill_rounded_rect(
                pixmap,
                overflow.x,
                overflow.y + 4.0,
                overflow.width,
                overflow.height - 8.0,
                6.0,
                theme.hover,
            );
        }
        let (cx, cy) = overflow.center();
        draw_glyph(
            pixmap,
            ChromeGlyph::More,
            cx,
            cy + 1.0,
            15.0,
            theme.text_secondary,
            fonts,
        );
        hits.push(ChromeHit {
            rect: overflow,
            action: ChromeAction::ToggleTabMenu,
        });
    }

    if state.tab_menu_open && !layout.hidden_tabs.is_empty() {
        let rows = layout.hidden_tabs.len().min(9);
        let row_height = 32.0;
        let panel_width = 228.0;
        let panel_height = rows as f32 * row_height + 8.0;
        let anchor_x = layout
            .tab_overflow
            .map(|rect| rect.right())
            .unwrap_or(layout.new_tab.right());
        let panel_x = (anchor_x - panel_width + 12.0).clamp(8.0, layout.width - panel_width - 8.0);
        let panel = RectF::new(panel_x, TAB_BAR_HEIGHT + 4.0, panel_width, panel_height);
        crate::controls::paint::fill_rounded_rect(
            pixmap,
            panel.x,
            panel.y,
            panel.width,
            panel.height,
            10.0,
            theme.tab_active,
        );
        crate::controls::paint::stroke_rounded_rect(
            pixmap,
            panel.x,
            panel.y,
            panel.width,
            panel.height,
            10.0,
            theme.divider,
            1.0,
        );
        for (row, index) in layout.hidden_tabs.iter().take(rows).enumerate() {
            let row_rect = RectF::new(
                panel.x + 4.0,
                panel.y + 4.0 + row as f32 * row_height,
                panel.width - 8.0,
                row_height,
            );
            if state.hover == Some(ChromeAction::ActivateHiddenTab(*index)) {
                crate::controls::paint::fill_rounded_rect(
                    pixmap,
                    row_rect.x,
                    row_rect.y,
                    row_rect.width,
                    row_rect.height,
                    6.0,
                    theme.hover,
                );
            }
            let title = state
                .tabs
                .get(*index)
                .map(|tab| tab.title.as_str())
                .unwrap_or("");
            let fitted = fonts.fit(FontWeight::Regular, title, 14.0, row_rect.width - 20.0);
            fonts.draw_centered(
                pixmap,
                FontWeight::Regular,
                &fitted,
                row_rect.x + 12.0,
                row_rect.y + row_rect.height * 0.5,
                14.0,
                theme.text,
                TextAlign::Left,
            );
            hits.push(ChromeHit {
                rect: row_rect,
                action: ChromeAction::ActivateHiddenTab(*index),
            });
        }
    }

    let control_center_y = layout.close.y + layout.close.height * 0.5;
    draw_control(
        pixmap,
        layout.minimize,
        ChromeGlyph::Minimize,
        ChromeAction::MinimizeWindow,
        state,
        theme,
        control_center_y,
        fonts,
        &mut hits,
    );
    draw_control(
        pixmap,
        layout.maximize,
        ChromeGlyph::Maximize,
        ChromeAction::ToggleMaximizeWindow,
        state,
        theme,
        control_center_y,
        fonts,
        &mut hits,
    );
    draw_control(
        pixmap,
        layout.close,
        ChromeGlyph::Close,
        ChromeAction::CloseWindow,
        state,
        theme,
        control_center_y,
        fonts,
        &mut hits,
    );

    hits
}

#[allow(clippy::too_many_arguments)]
fn draw_control(
    pixmap: &mut Pixmap,
    rect: RectF,
    glyph: ChromeGlyph,
    action: ChromeAction,
    state: &WindowChromeState,
    theme: &ChromeTheme,
    center_y: f32,
    fonts: &Fonts,
    hits: &mut Vec<ChromeHit>,
) {
    let hovered = state.hover == Some(action.clone());
    let pressed = state.pressed == Some(action.clone());
    let close = matches!(action, ChromeAction::CloseWindow);
    if hovered || pressed {
        let background = if close {
            theme.close_hover
        } else if pressed {
            theme.pressed
        } else {
            theme.hover
        };
        crate::controls::paint::fill_rounded_rect(
            pixmap,
            rect.x + 4.0,
            rect.y + 3.0,
            rect.width - 8.0,
            rect.height - 6.0,
            7.0,
            background,
        );
    }
    let (cx, _) = rect.center();
    draw_glyph(
        pixmap,
        glyph,
        cx,
        center_y,
        15.0,
        if close && hovered {
            theme.close_icon_hover
        } else {
            theme.icon
        },
        fonts,
    );
    hits.push(ChromeHit { rect, action });
}

/// Fill a rectangle with rounded top corners and square bottom corners. This
/// is the active-tab shape in the reference: it merges into the white header
/// below without a seam.
pub(crate) fn fill_top_rounded(
    pixmap: &mut Pixmap,
    rect: RectF,
    radius: f32,
    color: jiuxiao_gfx::Color,
) {
    let radius = radius.clamp(0.0, rect.width * 0.5).min(rect.height);
    let mut path = jiuxiao_gfx::PathBuilder::new();
    path.move_to(rect.x + radius, rect.y);
    path.line_to(rect.right() - radius, rect.y);
    path.quad_to(rect.right(), rect.y, rect.right(), rect.y + radius);
    path.line_to(rect.right(), rect.bottom());
    path.line_to(rect.x, rect.bottom());
    path.line_to(rect.x, rect.y + radius);
    path.quad_to(rect.x, rect.y, rect.x + radius, rect.y);
    path.close();
    if let Some(path) = path.finish() {
        let mut paint = jiuxiao_gfx::Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            jiuxiao_gfx::FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}
