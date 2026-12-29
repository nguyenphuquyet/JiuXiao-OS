//! Task View controller: which windows are shown and what a click does.

use jiuxiao_ui::{task_view_layout, TaskViewCard, TaskViewItem};
use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    desktop::Window,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::state::JiuXiaoState;

pub struct TaskView {
    pub windows: Vec<Window>,
    pub cards: Vec<TaskViewCard>,
    pub buffer: MemoryRenderBuffer,
    titles: Vec<String>,
    size: (i32, i32),
    dark: bool,
}

impl JiuXiaoState {
    pub fn toggle_task_view(&mut self) {
        if self.task_view_open {
            self.close_task_view();
        } else {
            self.close_window_preview();
            self.shell.close_overlays();
            self.task_view_open = true;
        }
    }

    pub fn close_task_view(&mut self) {
        self.task_view_open = false;
        self.task_view = None;
    }

    /// Rebuild the cached scene when windows, titles, theme or size change.
    pub fn sync_task_view(&mut self, width: i32, height: i32) {
        if !self.task_view_open {
            return;
        }
        // Front-most first, then minimized windows.
        let mut windows: Vec<Window> = self.space.elements().rev().cloned().collect();
        windows.extend(self.minimized.iter().map(|entry| entry.window.clone()));
        let titles: Vec<String> = windows.iter().map(|window| self.window_title(window)).collect();
        let dark = self.shell.snapshot.dark;
        if self.task_view.as_ref().is_some_and(|view| {
            view.windows == windows
                && view.titles == titles
                && view.size == (width, height)
                && view.dark == dark
        }) {
            return;
        }
        let items: Vec<TaskViewItem> = windows
            .iter()
            .zip(&titles)
            .map(|(window, title)| {
                let id = self.taskbar_id_for_window(window);
                let app = self
                    .shell
                    .snapshot
                    .apps
                    .iter()
                    .find(|app| Some(&app.id) == id.as_ref());
                TaskViewItem {
                    title: title.clone(),
                    app_name: app.map_or_else(|| title.clone(), |app| app.name.clone()),
                    icon: app.and_then(|app| app.icon.clone()),
                    aspect: self.preview_aspect(window),
                }
            })
            .collect();
        let bar = self.shell.snapshot.taskbar_height.clamp(40, 96);
        let top = if self.shell.snapshot.taskbar_position
            == jiuxiao_core::config::TaskbarPosition::Top
        {
            bar
        } else {
            0
        };
        let aspects: Vec<f32> = items.iter().map(|item| item.aspect).collect();
        let cards = task_view_layout(&aspects, width, top, height - bar);
        let Some(buffer) = self.shell.task_view_buffer(&items, &cards, width, height) else {
            self.close_task_view();
            return;
        };
        self.task_view = Some(TaskView {
            windows,
            cards,
            buffer,
            titles,
            size: (width, height),
            dark,
        });
    }

    /// Left click: close a window, switch to it, or leave Task View.
    pub fn click_task_view(&mut self, pos: Point<f64, Logical>) {
        let Some(view) = self.task_view.as_ref() else {
            return;
        };
        let mut hit = None;
        for (window, card) in view.windows.iter().zip(&view.cards) {
            if card.close_contains(pos.x, pos.y) {
                hit = Some((window.clone(), true));
                break;
            }
            if card.contains_with_title(pos.x, pos.y) {
                hit = Some((window.clone(), false));
                break;
            }
        }
        match hit {
            Some((window, true)) => {
                if let Some(toplevel) = window.toplevel() {
                    toplevel.send_close();
                }
            }
            Some((window, false)) => {
                self.close_task_view();
                if let Some(index) =
                    self.minimized.iter().position(|entry| entry.window == window)
                {
                    let entry = self.minimized.remove(index);
                    self.space.map_element(entry.window, entry.location, true);
                }
                self.focus_window(Some(window), SERIAL_COUNTER.next_serial(), true);
            }
            None => self.close_task_view(),
        }
    }
}
