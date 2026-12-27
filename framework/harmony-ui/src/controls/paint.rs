use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Shader,
    SpreadMode, Stroke, Transform,
};

pub fn rounded_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Option<Path> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let radius = radius.clamp(0.0, width.min(height) * 0.5);
    if radius <= 0.01 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, width, height)?));
    }
    let mut path = PathBuilder::new();
    path.move_to(x + radius, y);
    path.line_to(x + width - radius, y);
    path.quad_to(x + width, y, x + width, y + radius);
    path.line_to(x + width, y + height - radius);
    path.quad_to(x + width, y + height, x + width - radius, y + height);
    path.line_to(x + radius, y + height);
    path.quad_to(x, y + height, x, y + height - radius);
    path.line_to(x, y + radius);
    path.quad_to(x, y, x + radius, y);
    path.close();
    path.finish()
}

pub fn fill_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    color: Color,
) {
    let Some(path) = rounded_rect(x, y, width, height, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

pub fn stroke_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    color: Color,
    stroke_width: f32,
) {
    let Some(path) = rounded_rect(x, y, width, height, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn fill_rounded_rect_gradient(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    shader: Shader<'static>,
) {
    let Some(path) = rounded_rect(x, y, width, height, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

pub fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, color: Color) {
    if radius <= 0.0 {
        return;
    }
    let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

pub fn stroke_circle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Color,
    stroke_width: f32,
) {
    if radius <= 0.0 {
        return;
    }
    let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn draw_line(
    pixmap: &mut Pixmap,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: Color,
    width: f32,
) {
    let mut path = PathBuilder::new();
    path.move_to(x1, y1);
    path.line_to(x2, y2);
    let Some(path) = path.finish() else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn draw_polyline(
    pixmap: &mut Pixmap,
    points: &[(f32, f32)],
    color: Color,
    width: f32,
) {
    if points.len() < 2 {
        return;
    }
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
    let Some(path) = path.finish() else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn linear_shader(
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    stops: Vec<(f32, Color)>,
) -> Option<Shader<'static>> {
    let stops = stops
        .into_iter()
        .map(|(position, color)| tiny_skia::GradientStop::new(position, color))
        .collect();
    tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(x1, y1),
        tiny_skia::Point::from_xy(x2, y2),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
}

pub fn radial_shader(
    cx: f32,
    cy: f32,
    radius: f32,
    stops: Vec<(f32, Color)>,
) -> Option<Shader<'static>> {
    let stops = stops
        .into_iter()
        .map(|(position, color)| tiny_skia::GradientStop::new(position, color))
        .collect();
    tiny_skia::RadialGradient::new(
        tiny_skia::Point::from_xy(cx, cy),
        tiny_skia::Point::from_xy(cx, cy),
        radius,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
}

// -------------------------------------------------------------------------
// Small original vector glyphs used by the shell. They are deliberately simple
// and drawn from primitives rather than copied from an icon set.
// -------------------------------------------------------------------------

pub fn launcher_ring(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, color: Color) {
    stroke_circle(pixmap, cx, cy, radius, color, 2.0);
    fill_circle(pixmap, cx, cy, radius * 0.28, color);
}

pub fn search_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let radius = size * 0.32;
    stroke_circle(pixmap, cx - size * 0.08, cy - size * 0.08, radius, color, 1.8);
    draw_line(
        pixmap,
        cx + radius * 0.68,
        cy + radius * 0.68,
        cx + size * 0.42,
        cy + size * 0.42,
        color,
        1.8,
    );
}

pub fn close_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let half = size * 0.5;
    draw_line(pixmap, cx - half, cy - half, cx + half, cy + half, color, 1.8);
    draw_line(pixmap, cx - half, cy + half, cx + half, cy - half, color, 1.8);
}

pub fn chevron_glyph(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    size: f32,
    color: Color,
    left: bool,
) {
    let direction = if left { -1.0 } else { 1.0 };
    draw_polyline(
        pixmap,
        &[
            (cx - direction * size * 0.25, cy - size * 0.5),
            (cx + direction * size * 0.25, cy),
            (cx - direction * size * 0.25, cy + size * 0.5),
        ],
        color,
        2.0,
    );
}

pub fn sliders_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let half = size * 0.5;
    for (offset, knob) in [(-0.28_f32, -0.22_f32), (0.0, 0.25), (0.28, -0.05)] {
        let y = cy + offset * size;
        draw_line(pixmap, cx - half, y, cx + half, y, color, 1.7);
        fill_circle(pixmap, cx + knob * size, y, 2.7, color);
    }
}

pub fn sun_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let radius = size * 0.24;
    stroke_circle(pixmap, cx, cy, radius, color, 1.9);
    for index in 0..8 {
        let angle = index as f32 * std::f32::consts::TAU / 8.0;
        let (sin, cos) = angle.sin_cos();
        draw_line(
            pixmap,
            cx + cos * radius * 1.65,
            cy + sin * radius * 1.65,
            cx + cos * radius * 2.15,
            cy + sin * radius * 2.15,
            color,
            1.8,
        );
    }
}

pub fn focus_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let radius = size * 0.36;
    stroke_circle(pixmap, cx, cy, radius, color, 1.9);
    let offset = radius * 0.707;
    draw_line(
        pixmap,
        cx - offset,
        cy + offset,
        cx + offset,
        cy - offset,
        color,
        1.9,
    );
}

pub fn taskbar_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color, top: bool) {
    let half_w = size * 0.46;
    let half_h = size * 0.34;
    stroke_rounded_rect(
        pixmap,
        cx - half_w,
        cy - half_h,
        half_w * 2.0,
        half_h * 2.0,
        4.0,
        color,
        1.8,
    );
    let bar_y = if top {
        cy - half_h + 2.0
    } else {
        cy + half_h - 5.0
    };
    fill_rounded_rect(
        pixmap,
        cx - half_w + 2.0,
        bar_y,
        half_w * 2.0 - 4.0,
        3.0,
        1.5,
        color,
    );
}

pub fn bell_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let s = size;
    draw_polyline(
        pixmap,
        &[
            (cx - s * 0.34, cy + s * 0.2),
            (cx - s * 0.27, cy + s * 0.1),
            (cx - s * 0.26, cy - s * 0.04),
            (cx - s * 0.18, cy - s * 0.22),
            (cx, cy - s * 0.36),
            (cx + s * 0.18, cy - s * 0.22),
            (cx + s * 0.26, cy - s * 0.04),
            (cx + s * 0.27, cy + s * 0.1),
            (cx + s * 0.34, cy + s * 0.2),
        ],
        color,
        1.8,
    );
    draw_line(
        pixmap,
        cx - s * 0.34,
        cy + s * 0.2,
        cx + s * 0.34,
        cy + s * 0.2,
        color,
        1.8,
    );
    fill_circle(pixmap, cx, cy + s * 0.32, s * 0.075, color);
    fill_circle(pixmap, cx, cy - s * 0.4, s * 0.05, color);
}

pub fn speaker_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, color: Color) {
    let mut path = PathBuilder::new();
    path.move_to(cx - size * 0.38, cy - size * 0.14);
    path.line_to(cx - size * 0.2, cy - size * 0.14);
    path.line_to(cx + size * 0.02, cy - size * 0.34);
    path.line_to(cx + size * 0.02, cy + size * 0.34);
    path.line_to(cx - size * 0.2, cy + size * 0.14);
    path.line_to(cx - size * 0.38, cy + size * 0.14);
    path.close();
    if let Some(path) = path.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

