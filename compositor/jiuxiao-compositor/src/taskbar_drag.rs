//! Press, hold and drag to reorder taskbar application buttons.

/// Pointer travel, in logical pixels, that turns a press into a drag.
const THRESHOLD: f64 = 8.0;

/// A left press on a taskbar application button that has not been released.
#[derive(Debug)]
pub struct TaskbarDrag {
    pub id: String,
    start_x: f64,
    pub active: bool,
    /// Pointer offset from the icon centre at the press, so it does not jump.
    pub grab: f64,
    /// Last button the pointer was over. Hit boxes lag one frame behind a
    /// reorder, so a move happens only when this changes.
    last_over: Option<String>,
}

impl TaskbarDrag {
    pub fn new(id: String, start_x: f64) -> Self {
        Self { id, start_x, active: false, grab: 0.0, last_over: None }
    }

    /// Returns true on the motion event that starts the drag.
    pub fn motion(&mut self, x: f64) -> bool {
        let starts = !self.active && (x - self.start_x).abs() > THRESHOLD;
        self.active |= starts;
        starts
    }

    /// The button to move the dragged one onto, if the pointer reached a new one.
    pub fn enter(&mut self, over: Option<String>) -> Option<String> {
        if !self.active || over == self.last_over {
            return None;
        }
        self.last_over = over.clone();
        over.filter(|over| *over != self.id)
    }
}

/// Move `list[from]` to position `to`, shifting the ones in between.
pub fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from < list.len() && to < list.len() {
        let item = list.remove(from);
        list.insert(to, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_movement_stays_a_click() {
        let mut drag = TaskbarDrag::new("a".into(), 100.0);
        assert!(!drag.motion(105.0) && !drag.active);
        assert_eq!(drag.enter(Some("b".into())), None);
        assert!(drag.motion(120.0));
        assert!(!drag.motion(140.0) && drag.active);
    }

    #[test]
    fn each_newly_entered_button_moves_once() {
        let mut drag = TaskbarDrag::new("a".into(), 0.0);
        drag.motion(50.0);
        assert_eq!(drag.enter(Some("b".into())), Some("b".into()));
        assert_eq!(drag.enter(Some("b".into())), None, "stale hit box");
        assert_eq!(drag.enter(Some("a".into())), None);
        assert_eq!(drag.enter(Some("b".into())), Some("b".into()));
    }

    #[test]
    fn move_item_shifts_both_ways() {
        let mut list = vec![1, 2, 3, 4];
        move_item(&mut list, 0, 2);
        assert_eq!(list, [2, 3, 1, 4]);
        move_item(&mut list, 3, 0);
        assert_eq!(list, [4, 2, 3, 1]);
    }
}
