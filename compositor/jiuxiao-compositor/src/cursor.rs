//! Which pointer image to show: the compositor's own shape or the one the
//! client under the pointer asked for with `wl_pointer.set_cursor`.

use std::time::Duration;

use smithay::{
    backend::renderer::{
        element::{
            surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
            Kind,
        },
        gles::GlesRenderer,
    },
    desktop::utils::send_frames_surface_tree,
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{Logical, Point},
    wayland::compositor::{with_states, SurfaceAttributes},
};
use winit::window::CursorIcon;

use crate::{backend::render::JiuXiaoRenderElement, state::JiuXiaoState};

/// A compositor shape (resize, drag) wins. Otherwise a client that has pointer
/// focus decides, and everywhere else the arrow is shown.
fn choose(own: CursorIcon, over_client: bool, client: &CursorImageStatus) -> CursorImageStatus {
    if own == CursorIcon::Default && over_client {
        client.clone()
    } else {
        CursorImageStatus::Named(own)
    }
}

fn hotspot(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |states| {
        states
            .data_map
            .get::<CursorImageSurfaceData>()
            .and_then(|data| data.lock().ok().map(|data| data.hotspot))
            .unwrap_or_default()
    })
}

impl JiuXiaoState {
    pub(crate) fn effective_cursor(&self) -> CursorImageStatus {
        // Shell-owned screens never show a client's image.
        let over_client = self.lock.is_none()
            && !self.task_view_open
            && self
                .seat
                .get_pointer()
                .is_some_and(|pointer| pointer.current_focus().is_some());
        match choose(self.cursor_icon, over_client, &self.client_cursor) {
            CursorImageStatus::Surface(surface) if !surface.is_alive() => {
                CursorImageStatus::default_named()
            }
            status => status,
        }
    }

    /// `wl_surface.attach` offsets move the hotspot of a cursor surface.
    pub(crate) fn cursor_surface_commit(&mut self, surface: &WlSurface) {
        if !matches!(&self.client_cursor, CursorImageStatus::Surface(cursor) if cursor == surface) {
            return;
        }
        with_states(surface, |states| {
            let delta = states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer_delta
                .take();
            if let (Some(delta), Some(data)) =
                (delta, states.data_map.get::<CursorImageSurfaceData>())
            {
                if let Ok(mut data) = data.lock() {
                    data.hotspot -= delta;
                }
            }
        });
    }

    /// Animated cursors wait for frame callbacks like any other surface.
    pub(crate) fn send_cursor_frames(&self, output: &Output, elapsed: Duration) {
        if let CursorImageStatus::Surface(surface) = self.effective_cursor() {
            send_frames_surface_tree(&surface, output, elapsed, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
    }
}

/// Elements of a client cursor surface for a pointer at `pointer`, relative to
/// the output.
pub(crate) fn surface_elements(
    renderer: &mut GlesRenderer,
    surface: &WlSurface,
    pointer: Point<f64, Logical>,
) -> Vec<JiuXiaoRenderElement> {
    let location = (pointer - hotspot(surface).to_f64())
        .to_physical(1.0)
        .to_i32_round();
    render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<GlesRenderer>>(
        renderer,
        surface,
        location,
        1.0,
        1.0,
        Kind::Cursor,
    )
    .into_iter()
    .map(JiuXiaoRenderElement::Layer)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_cursor_applies_only_over_a_client_without_a_compositor_shape() {
        let text = CursorImageStatus::Named(CursorIcon::Text);
        let arrow = CursorImageStatus::default_named();
        assert_eq!(choose(CursorIcon::Default, true, &text), text);
        assert_eq!(choose(CursorIcon::Default, false, &text), arrow);
        assert_eq!(
            choose(CursorIcon::EwResize, true, &CursorImageStatus::Hidden),
            CursorImageStatus::Named(CursorIcon::EwResize)
        );
    }
}
