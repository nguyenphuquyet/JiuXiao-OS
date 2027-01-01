//! CPU material engine: drop shadow, blurred and saturated backdrop, tint and
//! grain, clipped to a rounded rectangle. The compositor's GPU path is separate.

use jiuxiao_gfx::Pixmap;

use crate::tokens::Material;
use crate::window::geometry::RectF;

/// Pixels the shadow reaches outside the surface.
const SHADOW_EXTENT: f32 = 24.0;

/// Signed distance to a rounded rectangle, negative inside.
fn distance(x: f32, y: f32, r: RectF, radius: f32) -> f32 {
    let radius = radius.min(r.width * 0.5).min(r.height * 0.5);
    let dx = (x - (r.x + r.width * 0.5)).abs() - (r.width * 0.5 - radius);
    let dy = (y - (r.y + r.height * 0.5)).abs() - (r.height * 0.5 - radius);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
}

/// One box-blur pass along lines of `len` pixels, clamped at the edges.
fn blur_line(src: &[[f32; 3]], dst: &mut [[f32; 3]], len: usize, step: usize, radius: usize) {
    let at = |i: isize| src[i.clamp(0, len as isize - 1) as usize * step];
    let r = radius as isize;
    let mut sum = [0.0_f32; 3];
    for i in -r..=r {
        for c in 0..3 {
            sum[c] += at(i)[c];
        }
    }
    let n = (radius * 2 + 1) as f32;
    for i in 0..len as isize {
        dst[i as usize * step] = sum.map(|v| v / n);
        let (add, drop) = (at(i + r + 1), at(i - r));
        for c in 0..3 {
            sum[c] += add[c] - drop[c];
        }
    }
}

/// Three box passes approximate a Gaussian.
fn blur(buf: &mut Vec<[f32; 3]>, w: usize, h: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    let mut tmp = buf.clone();
    for _ in 0..3 {
        for y in 0..h {
            blur_line(&buf[y * w..], &mut tmp[y * w..], w, 1, radius);
        }
        for x in 0..w {
            blur_line(&tmp[x..], &mut buf[x..], h, w, radius);
        }
    }
}

/// Paint `material` over whatever is already in `pm` under `r`.
/// `strength` fades the whole surface in (0..=1).
pub fn apply(pm: &mut Pixmap, r: RectF, material: Material, strength: f32) {
    let m = material.sanitized();
    let strength = strength.clamp(0.0, 1.0);
    let (width, height) = (pm.width() as usize, pm.height() as usize);
    if strength == 0.0 || r.width <= 0.0 || r.height <= 0.0 {
        return;
    }
    let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let data = pm.data_mut();

    if m.shadow_intensity > 0.0 {
        let drop = RectF::new(r.x, r.y + 6.0, r.width, r.height);
        for y in clamp(r.y - SHADOW_EXTENT, height)..clamp(r.y + r.height + SHADOW_EXTENT + 6.0, height) {
            for x in clamp(r.x - SHADOW_EXTENT, width)..clamp(r.x + r.width + SHADOW_EXTENT, width) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                if distance(px, py, r, m.corner_radius) <= 0.0 {
                    continue;
                }
                let far = 1.0 - (distance(px, py, drop, m.corner_radius) / SHADOW_EXTENT).clamp(0.0, 1.0);
                let alpha = m.shadow_intensity * far * far * strength;
                let i = (y * width + x) * 4;
                for c in 0..3 {
                    data[i + c] = (data[i + c] as f32 * (1.0 - alpha)).round() as u8;
                }
                let a = data[i + 3] as f32;
                data[i + 3] = (a + (255.0 - a) * alpha).round() as u8;
            }
        }
    }

    // Sample a margin around the surface so its edges blur with real content.
    let radius = (m.blur_radius / 3.0).round() as usize;
    let margin = (radius * 3) as f32;
    let (x0, y0) = (clamp(r.x - margin, width), clamp(r.y - margin, height));
    let (x1, y1) = (clamp(r.x + r.width + margin, width), clamp(r.y + r.height + margin, height));
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if w == 0 || h == 0 {
        return;
    }
    let mut backdrop: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let at = ((y0 + i / w) * width + x0 + i % w) * 4;
            [data[at] as f32, data[at + 1] as f32, data[at + 2] as f32]
        })
        .collect();
    blur(&mut backdrop, w, h, radius);

    let tint = [m.tint[0], m.tint[1], m.tint[2]].map(|v| (v as f32 * m.brightness).min(255.0));
    let opacity = m.opacity * (m.tint[3] as f32 / 255.0);
    for y in clamp(r.y.floor(), height)..clamp((r.y + r.height).ceil(), height) {
        for x in clamp(r.x.floor(), width)..clamp((r.x + r.width).ceil(), width) {
            let cover = (0.5 - distance(x as f32 + 0.5, y as f32 + 0.5, r, m.corner_radius)).clamp(0.0, 1.0)
                * strength;
            if cover == 0.0 {
                continue;
            }
            let src = backdrop[(y - y0) * w + x - x0];
            let grey = 0.2126 * src[0] + 0.7152 * src[1] + 0.0722 * src[2];
            // Fixed per-pixel grain, so a static surface does not shimmer.
            let hash = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
            let grain = ((hash >> 24) as f32 / 255.0 - 0.5) * 255.0 * m.noise_intensity;
            let i = (y * width + x) * 4;
            for c in 0..3 {
                let saturated = (grey + (src[c] - grey) * m.saturation).clamp(0.0, 255.0);
                let out = (saturated + (tint[c] - saturated) * opacity + grain).clamp(0.0, 255.0);
                data[i + c] = (data[i + c] as f32 + (out - data[i + c] as f32) * cover).round() as u8;
            }
            let a = data[i + 3] as f32;
            data[i + 3] = (a + (255.0 - a) * cover).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::MaterialTokens;
    use jiuxiao_gfx::Color;

    fn stripes() -> Pixmap {
        let mut pm = Pixmap::new(200, 120).unwrap();
        pm.fill(Color::WHITE);
        let data = pm.data_mut();
        for (i, px) in data.chunks_exact_mut(4).enumerate() {
            if (i % 200) / 4 % 2 == 0 {
                px[..3].fill(0);
            }
        }
        pm
    }

    #[test]
    fn blurs_inside_and_leaves_distant_pixels_alone() {
        let mut pm = stripes();
        let mut material = MaterialTokens::default().widget_light;
        material.opacity = 0.0;
        material.noise_intensity = 0.0;
        material.shadow_intensity = 0.0;
        apply(&mut pm, RectF::new(40.0, 20.0, 120.0, 80.0), material, 1.0);
        let inside = |x| pm.pixel(x, 60).unwrap().red();
        assert!((inside(100) as i32 - inside(104) as i32).abs() < 40, "stripes should merge");
        assert_eq!(pm.pixel(2, 2).unwrap().red(), 0);
        assert_eq!(pm.pixel(5, 2).unwrap().red(), 255);
    }

    #[test]
    fn output_stays_premultiplied() {
        let mut pm = Pixmap::new(80, 80).unwrap();
        apply(&mut pm, RectF::new(30.0, 30.0, 20.0, 20.0), MaterialTokens::default().notification_dark, 1.0);
        assert!(pm.data().chunks_exact(4).all(|p| p[..3].iter().all(|&c| c <= p[3])));
        assert_eq!(pm.pixel(40, 40).unwrap().alpha(), 255);
    }
}
