//! Header fields and navigation toolbar rendering.

use tiny_skia::Pixmap;

use crate::{
    controls::paint,
    typography::{FontWeight, Fonts, TextAlign},
};

use super::{
    geometry::{ChromeLayout, RectF},
    icons::{draw_glyph, ChromeGlyph},
    model::{ChromeAction, ChromeFocus, ToolbarAction, WindowChromeState},
    theme::ChromeTheme,
    tokens::*,
    ChromeHit,
};

pub(crate) fn render(
    pixmap: &mut Pixmap,
    state: &WindowChromeState,
    layout: &ChromeLayout,
    fonts: &Fonts,
    theme: &ChromeTheme,
) -> Vec<ChromeHit> {
    let mut hits = Vec::new();
    render_navigation(pixmap, state, layout, fonts, theme, &mut hits);
    render_fields(pixmap, state, layout, fonts, theme, &mut hits);
    if let Some(toolbar) = layout.toolbar {
        render_toolbar(pixmap, state, toolbar, fonts, theme, &mut hits);
        paint::draw_line(
            pixmap,
            0.0,
            TOOLBAR_BOTTOM,
            layout.width,
            TOOLBAR_BOTTOM,
            theme.divider,
            1.0,
        );
    }
    hits
}

fn render_navigation(
    pixmap: &mut Pixmap,
    state: &WindowChromeState,
    layout: &ChromeLayout,
    fonts: &Fonts,
    theme: &ChromeTheme,
    hits: &mut Vec<ChromeHit>,
) {
    for (rect, glyph, action, enabled) in [
        (layout.back, ChromeGlyph::ArrowLeft, ChromeAction::Back, state.can_go_back),
        (
            layout.forward,
            ChromeGlyph::ArrowRight,
            ChromeAction::Forward,
            state.can_go_forward,
        ),
        (layout.up, ChromeGlyph::ArrowUp, ChromeAction::Up, state.can_go_up),
    ] {
        let hovered = state.hover == Some(action.clone());
        let pressed = state.pressed == Some(action.clone());
        if enabled && (hovered || pressed) {
            let (cx, cy) = rect.center();
            paint::fill_rounded_rect(
                pixmap,
                cx - 18.0,
                cy - 18.0,
                36.0,
                36.0,
                8.0,
                if pressed { theme.pressed } else { theme.hover },
            );
        }
        let (cx, cy) = rect.center();
        draw_glyph(
            pixmap,
            glyph,
            cx,
            cy,
            17.0,
            if enabled { theme.icon } else { theme.text_disabled },
            fonts,
        );
        if enabled {
            hits.push(ChromeHit {
                rect,
                action,
            });
        }
    }
}

fn render_fields(
    pixmap: &mut Pixmap,
    state: &WindowChromeState,
    layout: &ChromeLayout,
    fonts: &Fonts,
    theme: &ChromeTheme,
    hits: &mut Vec<ChromeHit>,
) {
    for (rect, focus, action, icon) in [
        (
            layout.address,
            ChromeFocus::Address,
            ChromeAction::FocusAddress,
            ChromeGlyph::Home,
        ),
        (
            layout.search,
            ChromeFocus::Search,
            ChromeAction::FocusSearch,
            ChromeGlyph::Search,
        ),
    ] {
        let focused = state.focus == focus;
        let hovered = state.hover == Some(action.clone());
        paint::fill_rounded_rect(
            pixmap,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            FIELD_RADIUS,
            if hovered && !focused {
                theme.field_hover
            } else {
                theme.field
            },
        );
        if focused {
            paint::stroke_rounded_rect(
                pixmap,
                rect.x + 0.5,
                rect.y + 0.5,
                rect.width - 1.0,
                rect.height - 1.0,
                FIELD_RADIUS,
                theme.accent,
                1.5,
            );
        }
        let center_y = rect.y + rect.height * 0.5;
        let icon_cx = rect.x + FIELD_ICON_INSET;
        let leading_icon = if matches!(focus, ChromeFocus::Address) {
            state.address_icon
        } else {
            icon
        };
        if matches!(focus, ChromeFocus::Address) {
            // The address field uses the same filled home glyph as the tab.
            draw_glyph(
                pixmap,
                leading_icon,
                icon_cx,
                center_y,
                FIELD_LABEL_PX + 2.0,
                theme.accent,
                fonts,
            );
        } else {
            draw_glyph(
                pixmap,
                leading_icon,
                icon_cx,
                center_y,
                FIELD_LABEL_PX + 2.0,
                theme.text_secondary,
                fonts,
            );
        }

        let text_x = rect.x + FIELD_TEXT_INSET;
        let trailing = if matches!(focus, ChromeFocus::Address) {
            FIELD_REFRESH_WIDTH + 6.0
        } else {
            12.0
        };
        let max_width = (rect.width - FIELD_TEXT_INSET - trailing).max(0.0);
        let (text, color) = if matches!(focus, ChromeFocus::Search) {
            if state.search.is_empty() {
                (state.search_placeholder.as_str(), theme.text_secondary)
            } else {
                (state.search.as_str(), theme.text)
            }
        } else if state.address.is_empty() {
            ("", theme.text)
        } else {
            (state.address.as_str(), theme.text)
        };
        let fitted = fonts.fit(FontWeight::Medium, text, FIELD_LABEL_PX, max_width);
        let advance = fonts.draw_centered(
            pixmap,
            FontWeight::Medium,
            &fitted,
            text_x,
            center_y,
            FIELD_LABEL_PX,
            color,
            TextAlign::Left,
        );
        if focused {
            let caret_x = (text_x + advance + 2.0).min(rect.right() - 10.0);
            paint::draw_line(
                pixmap,
                caret_x,
                rect.y + 12.0,
                caret_x,
                rect.bottom() - 12.0,
                theme.accent,
                1.5,
            );
        }
        hits.push(ChromeHit {
            rect,
            action,
        });
        if matches!(focus, ChromeFocus::Address) {
            let refresh = layout.address_refresh;
            let hovered = state.hover == Some(ChromeAction::Refresh);
            if hovered {
                paint::fill_rounded_rect(
                    pixmap,
                    refresh.x + 3.0,
                    refresh.y + 3.0,
                    refresh.width - 6.0,
                    refresh.height - 6.0,
                    FIELD_RADIUS - 2.0,
                    theme.hover,
                );
            }
            let (cx, cy) = refresh.center();
            draw_glyph(
                pixmap,
                ChromeGlyph::Refresh,
                cx,
                cy,
                FIELD_LABEL_PX + 2.0,
                if hovered {
                    theme.text
                } else {
                    theme.text_secondary
                },
                fonts,
            );
            hits.push(ChromeHit {
                rect: refresh,
                action: ChromeAction::Refresh,
            });
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ToolbarPlacement {
    index: usize,
    rect: RectF,
}

fn toolbar_layout(state: &WindowChromeState, toolbar: RectF) -> (Vec<ToolbarPlacement>, Vec<f32>) {
    let mut placements = Vec::new();
    let mut separators = Vec::new();
    let mut right = Vec::new();
    let mut x = TOOLBAR_LEFT;
    let item_y = toolbar.y + (toolbar.height - TOOLBAR_ICON_BUTTON) * 0.5;
    for (index, item) in state.toolbar.iter().enumerate() {
        if item.right_aligned {
            right.push(index);
            continue;
        }
        let rect = RectF::new(x, item_y, item.width, TOOLBAR_ICON_BUTTON);
        placements.push(ToolbarPlacement { index, rect });
        match item.action {
            ToolbarAction::New => {
                let separator = x + item.width + 8.0;
                separators.push(separator);
                x = separator + 13.0;
            }
            ToolbarAction::Delete => {
                x += item.width + 17.0;
            }
            ToolbarAction::Select => {
                let separator = x + item.width + 19.0;
                separators.push(separator);
                x = separator + 16.0;
            }
            ToolbarAction::View => {
                let separator = x + item.width + 8.0;
                separators.push(separator);
                x = separator + 13.0;
            }
            _ => {
                x += item.width + item.gap_after;
            }
        }
    }
    for index in right {
        let item = &state.toolbar[index];
        let rect = RectF::new(
            toolbar.right() - TOOLBAR_RIGHT - item.width,
            item_y,
            item.width,
            TOOLBAR_ICON_BUTTON,
        );
        placements.push(ToolbarPlacement { index, rect });
    }
    placements.sort_by_key(|placement| placement.index);
    (placements, separators)
}

fn render_toolbar(
    pixmap: &mut Pixmap,
    state: &WindowChromeState,
    toolbar: RectF,
    fonts: &Fonts,
    theme: &ChromeTheme,
    hits: &mut Vec<ChromeHit>,
) {
    let (placements, separators) = toolbar_layout(state, toolbar);
    for separator in separators {
        if separator < toolbar.right() - TOOLBAR_RIGHT {
            paint::draw_line(
                pixmap,
                separator,
                TOOLBAR_CENTER_Y - TOOLBAR_SEPARATOR_HEIGHT * 0.5,
                separator,
                TOOLBAR_CENTER_Y + TOOLBAR_SEPARATOR_HEIGHT * 0.5,
                theme.divider,
                1.0,
            );
        }
    }
    for placement in placements {
        let item = &state.toolbar[placement.index];
        let action = ChromeAction::Toolbar(item.action);
        let hovered = state.hover == Some(action.clone());
        let pressed = state.pressed == Some(action.clone());
        if item.enabled && (hovered || pressed) {
            paint::fill_rounded_rect(
                pixmap,
                placement.rect.x,
                placement.rect.y,
                placement.rect.width,
                placement.rect.height,
                TOOLBAR_BUTTON_RADIUS,
                if pressed { theme.pressed } else { theme.hover },
            );
        }
        let color = if item.enabled {
            theme.icon
        } else {
            theme.text_disabled
        };
        let label_color = if item.enabled {
            theme.text
        } else {
            theme.text_disabled
        };
        let has_label = item.label.is_some();
        let icon_center_x = if !has_label {
            placement.rect.x + placement.rect.width * 0.5
        } else if item.right_aligned {
            placement.rect.x + 40.0
        } else if item.action == ToolbarAction::New {
            placement.rect.x + 14.0
        } else {
            placement.rect.x + 12.0
        };
        if let Some(icon) = item.icon {
            draw_glyph(
                pixmap,
                icon,
                icon_center_x,
                TOOLBAR_CENTER_Y,
                TOOLBAR_ICON_SIZE,
                color,
                fonts,
            );
        }
        if let Some(label) = &item.label {
            let label_x = if item.right_aligned {
                placement.rect.x + 58.0
            } else if item.action == ToolbarAction::New {
                placement.rect.x + 36.0
            } else {
                placement.rect.x + 29.0
            };
            fonts.draw_centered(
                pixmap,
                FontWeight::Regular,
                label,
                label_x,
                TOOLBAR_CENTER_Y,
                TOOLBAR_LABEL_PX,
                label_color,
                TextAlign::Left,
            );
        }
        if item.chevron {
            // Never let the chevron sit on top of a long translated label.
            let (label_x, chevron_x) = if item.action == ToolbarAction::New {
                (36.0, 88.0)
            } else {
                (29.0, 85.0)
            };
            let label_end = item.label.as_ref().map_or(0.0, |label| {
                label_x + fonts.measure(FontWeight::Regular, label, TOOLBAR_LABEL_PX)
            });
            let chevron_x = placement.rect.x + f32::max(chevron_x, label_end + 8.0);
            draw_glyph(
                pixmap,
                ChromeGlyph::ChevronDown,
                chevron_x,
                TOOLBAR_CENTER_Y + 1.0,
                11.0,
                color,
                fonts,
            );
        }
        if item.enabled {
            hits.push(ChromeHit {
                rect: placement.rect,
                action,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::model::WindowChromeState;

    #[test]
    fn toolbar_placement_matches_reference_item_order() {
        let state = WindowChromeState::default();
        let layout = ChromeLayout::new(&state, 1200.0, 804.0);
        let (placements, separators) = toolbar_layout(&state, layout.toolbar.unwrap());
        assert!((placements[0].rect.center().1 - TOOLBAR_CENTER_Y).abs() < 0.01);
        let by_action = |action: ToolbarAction| {
            placements
                .iter()
                .find(|placement| state.toolbar[placement.index].action == action)
                .map(|placement| placement.rect)
                .unwrap()
        };
        assert_eq!(by_action(ToolbarAction::New).x, 18.0);
        assert_eq!(by_action(ToolbarAction::Cut).center().0, 165.0);
        assert_eq!(by_action(ToolbarAction::Copy).center().0, 217.0);
        assert_eq!(by_action(ToolbarAction::Select).center().0, 486.0);
        assert_eq!(by_action(ToolbarAction::Sort).x, 543.0);
        assert_eq!(by_action(ToolbarAction::View).x, 643.0);
        assert_eq!(by_action(ToolbarAction::Preview).x, 1082.0);
        assert!(separators.iter().any(|x| (*x - 130.0).abs() < 0.01));
        assert!(separators.iter().any(|x| (*x - 527.0).abs() < 0.01));
    }
}
