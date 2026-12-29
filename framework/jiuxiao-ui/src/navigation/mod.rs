//! Keyboard and pointer navigation helpers shared by launcher and overview.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDirection {
    Next,
    Previous,
    Left,
    Right,
    Up,
    Down,
}

/// Move a one-dimensional selection, clamping at the ends.
pub fn step_index(current: usize, len: usize, direction: FocusDirection) -> usize {
    if len == 0 {
        return 0;
    }
    let delta = match direction {
        FocusDirection::Next | FocusDirection::Right | FocusDirection::Down => 1,
        FocusDirection::Previous | FocusDirection::Left | FocusDirection::Up => -1,
    };
    let next = current as isize + delta;
    next.clamp(0, len.saturating_sub(1) as isize) as usize
}

/// Move a grid selection in two dimensions, keeping the same row or column
/// when possible. The final row may be shorter than `columns`.
pub fn grid_index(
    current: usize,
    len: usize,
    columns: usize,
    direction: FocusDirection,
) -> usize {
    if len == 0 || columns == 0 {
        return 0;
    }
    let current = current.min(len - 1);
    match direction {
        FocusDirection::Left => {
            if current % columns == 0 {
                current
            } else {
                current - 1
            }
        }
        FocusDirection::Right => {
            if current % columns + 1 < columns && current + 1 < len {
                current + 1
            } else {
                current
            }
        }
        FocusDirection::Up => current.saturating_sub(columns),
        FocusDirection::Down => {
            let next = current + columns;
            if next < len {
                next
            } else {
                // Move to the last item in the final (possibly short) row.
                let last_row_start = ((len - 1) / columns) * columns;
                if current < last_row_start {
                    len - 1
                } else {
                    current
                }
            }
        }
        FocusDirection::Next => (current + 1).min(len - 1),
        FocusDirection::Previous => current.saturating_sub(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_clamps_at_ends() {
        assert_eq!(step_index(0, 5, FocusDirection::Previous), 0);
        assert_eq!(step_index(4, 5, FocusDirection::Next), 4);
        assert_eq!(step_index(2, 5, FocusDirection::Next), 3);
        assert_eq!(step_index(0, 0, FocusDirection::Next), 0);
    }

    #[test]
    fn grid_navigation_keeps_columns_and_handles_short_last_row() {
        // 10 items, 4 columns: last row has 2 items.
        assert_eq!(grid_index(0, 10, 4, FocusDirection::Down), 4);
        assert_eq!(grid_index(7, 10, 4, FocusDirection::Down), 9);
        assert_eq!(grid_index(8, 10, 4, FocusDirection::Down), 8);
        assert_eq!(grid_index(3, 10, 4, FocusDirection::Right), 3);
        assert_eq!(grid_index(4, 10, 4, FocusDirection::Left), 4);
        assert_eq!(grid_index(5, 10, 4, FocusDirection::Up), 1);
    }
}

