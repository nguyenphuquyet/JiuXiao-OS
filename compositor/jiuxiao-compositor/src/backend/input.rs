//! libinput event source and the software cursor images used by the DRM
//! backend. The cursor is always painted as a GLES texture element; no DRM
//! hardware cursor plane is requested.

use smithay::{
    backend::{
        allocator::Fourcc, libinput::LibinputInputBackend,
        renderer::element::memory::MemoryRenderBuffer,
    },
    reexports::{calloop::EventLoop, input::Libinput},
    utils::Transform,
};
use jiuxiao_gfx::{
    Color, FillRule, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform as SkTransform,
};

use crate::CalloopData;

/// Install the libinput source. Pointer, touch and keyboard events go through
/// the same `process_input_event` router as the winit backend.
pub fn install(
    event_loop: &mut EventLoop<CalloopData>,
    context: Libinput,
) -> Result<(), Box<dyn std::error::Error>> {
    let backend = LibinputInputBackend::new(context);
    event_loop
        .handle()
        .insert_source(backend, |event, _, data| {
            data.state.process_input_event(event);
            data.state.refresh_shell_hover();
            // Any input event can change hover, focus, drag or client content.
            if let Some(backend) = data.backend.as_ref() {
                backend.request_redraw();
            }
        })?;
    Ok(())
}

/// Build (or reuse) the software cursor image for `icon`. The returned buffer
/// is a premultiplied RGBA pixmap, imported to a `GlesTexture` by the renderer
/// on first use.
pub fn cursor_buffer(icon: ::winit::window::CursorIcon) -> (MemoryRenderBuffer, (i32, i32)) {
    let (pixmap, hotspot) = cursor_pixmap(icon);
    let buffer = MemoryRenderBuffer::from_slice(
        pixmap.data(),
        // tiny-skia writes premultiplied R,G,B,A bytes. In DRM/smithay terms
        // that is ABGR8888, while the DRM *scanout* formats are XRGB8888 and
        // ARGB8888 (see backend::drm::COLOR_FORMATS).
        Fourcc::Abgr8888,
        (pixmap.width() as i32, pixmap.height() as i32),
        1,
        Transform::Normal,
        None,
    );
    (buffer, hotspot)
}

/// Draw the cursor for a winit cursor-shape request. Shapes match the ones the
/// winit backend asks the host compositor for: arrow, edge/corner resize and a
/// grab arrow.
pub fn cursor_pixmap(icon: ::winit::window::CursorIcon) -> (Pixmap, (i32, i32)) {
    use ::winit::window::CursorIcon as Cursor;

    let mut pixmap = Pixmap::new(24, 24).expect("24x24 cursor pixmap");
    match icon {
        Cursor::EwResize => {
            paint_polygon(
                &mut pixmap,
                &[
                    (2.0, 12.0),
                    (8.0, 6.0),
                    (8.0, 10.0),
                    (14.0, 10.0),
                    (14.0, 6.0),
                    (20.0, 12.0),
                    (14.0, 18.0),
                    (14.0, 14.0),
                    (8.0, 14.0),
                    (8.0, 18.0),
                ],
                SkTransform::identity(),
            );
            (pixmap, (12, 12))
        }
        Cursor::NsResize => {
            paint_polygon(
                &mut pixmap,
                &[
                    (12.0, 2.0),
                    (18.0, 8.0),
                    (14.0, 8.0),
                    (14.0, 14.0),
                    (18.0, 14.0),
                    (12.0, 20.0),
                    (6.0, 14.0),
                    (10.0, 14.0),
                    (10.0, 8.0),
                    (6.0, 8.0),
                ],
                SkTransform::identity(),
            );
            (pixmap, (12, 12))
        }
        Cursor::NwseResize => {
            paint_diagonal_arrow(&mut pixmap, 45.0);
            (pixmap, (12, 12))
        }
        Cursor::NeswResize => {
            paint_diagonal_arrow(&mut pixmap, -45.0);
            (pixmap, (12, 12))
        }
        Cursor::Copy => {
            paint_arrow(&mut pixmap);
            paint_badge(&mut pixmap, [30, 150, 80], Badge::Plus);
            (pixmap, (2, 2))
        }
        Cursor::Move => {
            paint_arrow(&mut pixmap);
            paint_badge(&mut pixmap, [10, 100, 230], Badge::Arrow);
            (pixmap, (2, 2))
        }
        Cursor::NotAllowed => {
            paint_arrow(&mut pixmap);
            paint_badge(&mut pixmap, [210, 45, 45], Badge::Slash);
            (pixmap, (2, 2))
        }
        // Unknown/future shapes fall back to the arrow instead of leaving the
        // desktop without a pointer.
        _ => {
            paint_arrow(&mut pixmap);
            (pixmap, (2, 2))
        }
    }
}

enum Badge {
    Plus,
    Arrow,
    Slash,
}

/// A small round mark at the arrow's lower right.
fn paint_badge(pixmap: &mut Pixmap, [r, g, b]: [u8; 3], badge: Badge) {
    let mut fill = Paint::default();
    fill.anti_alias = true;
    for (radius, color) in [(6.5, Color::WHITE), (5.5, Color::from_rgba8(r, g, b, 255))] {
        let Some(circle) = PathBuilder::from_circle(17.0, 17.0, radius) else { return };
        fill.set_color(color);
        pixmap.fill_path(&circle, &fill, FillRule::Winding, SkTransform::identity(), None);
    }
    let lines: &[[(f32, f32); 2]] = match badge {
        Badge::Plus => &[[(14.0, 17.0), (20.0, 17.0)], [(17.0, 14.0), (17.0, 20.0)]],
        Badge::Arrow => &[
            [(13.8, 17.0), (20.0, 17.0)],
            [(17.6, 14.4), (20.2, 17.0)],
            [(17.6, 19.6), (20.2, 17.0)],
        ],
        Badge::Slash => &[[(14.2, 14.2), (19.8, 19.8)]],
    };
    let mut white = Paint::default();
    white.anti_alias = true;
    white.set_color(Color::WHITE);
    let stroke = Stroke { width: 1.8, ..Stroke::default() };
    for [from, to] in lines {
        let mut path = PathBuilder::new();
        path.move_to(from.0, from.1);
        path.line_to(to.0, to.1);
        if let Some(path) = path.finish() {
            pixmap.stroke_path(&path, &white, &stroke, SkTransform::identity(), None);
        }
    }
}

fn paint_arrow(pixmap: &mut Pixmap) {
    paint_polygon(
        pixmap,
        &[
            (2.0, 2.0),
            (2.0, 19.5),
            (7.0, 15.0),
            (10.8, 21.5),
            (13.8, 20.0),
            (10.0, 13.8),
            (16.5, 13.8),
        ],
        SkTransform::identity(),
    );
}

fn paint_diagonal_arrow(pixmap: &mut Pixmap, degrees: f32) {
    paint_polygon(
        pixmap,
        &[
            (2.0, 12.0),
            (8.0, 6.0),
            (8.0, 10.0),
            (14.0, 10.0),
            (14.0, 6.0),
            (20.0, 12.0),
            (14.0, 18.0),
            (14.0, 14.0),
            (8.0, 14.0),
            (8.0, 18.0),
        ],
        SkTransform::from_rotate_at(degrees, 12.0, 12.0),
    );
}

fn paint_polygon(pixmap: &mut Pixmap, points: &[(f32, f32)], transform: SkTransform) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let mut builder = PathBuilder::new();
    builder.move_to(first.0, first.1);
    for (x, y) in rest {
        builder.line_to(*x, *y);
    }
    builder.close();
    let Some(path) = builder.finish() else {
        return;
    };

    let mut outline = Paint::default();
    outline.anti_alias = true;
    outline.set_color(Color::from_rgba8(255, 255, 255, 255));
    let stroke = Stroke {
        width: 2.0,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &outline, &stroke, transform, None);

    let mut fill = Paint::default();
    fill.anti_alias = true;
    fill.set_color(Color::from_rgba8(22, 22, 26, 255));
    pixmap.fill_path(&path, &fill, FillRule::Winding, transform, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::winit::window::CursorIcon as Cursor;

    #[test]
    fn every_cursor_shape_has_visible_pixels() {
        for icon in [
            Cursor::Default,
            Cursor::EwResize,
            Cursor::NsResize,
            Cursor::NwseResize,
            Cursor::NeswResize,
            Cursor::Grabbing,
            Cursor::Copy,
            Cursor::Move,
            Cursor::NotAllowed,
        ] {
            let (pixmap, hotspot) = cursor_pixmap(icon);
            assert_eq!((pixmap.width(), pixmap.height()), (24, 24));
            assert!(
                pixmap.data().chunks_exact(4).any(|pixel| pixel[3] > 0),
                "cursor shape {icon:?} produced an empty pixmap"
            );
            assert!((0..=24).contains(&hotspot.0));
            assert!((0..=24).contains(&hotspot.1));
        }
    }

    #[test]
    fn directional_cursors_have_distinct_images() {
        let (ew, _) = cursor_pixmap(Cursor::EwResize);
        let (ns, _) = cursor_pixmap(Cursor::NsResize);
        let (nwse, _) = cursor_pixmap(Cursor::NwseResize);
        let (nesw, _) = cursor_pixmap(Cursor::NeswResize);
        assert_ne!(ew.data(), ns.data());
        assert_ne!(nwse.data(), nesw.data());
    }
}
