//! CPU renderer and hit-testing (tiny-skia).

use glam::Mat2;
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Transform};

use crate::project::{Comp, Layer, LayerKind};
use crate::types::Vec2;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    /// Encode as PNG bytes. Pixmap data is premultiplied, so colours are un-multiplied
    /// first (transparent pixels become rgb=0 with alpha 0 — the usual PNG convention).
    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        if self.width == 0 || self.height == 0 {
            return Err("cannot encode an empty frame".to_string());
        }
        let mut rgba: Vec<u8> = Vec::with_capacity(self.pixels.len());
        for start in (0..self.pixels.len()).step_by(4) {
            let Some(px) = self.pixels.get(start..start + 4) else {
                break;
            };
            let a = px[3] as u32;
            if a == 0 || a == 255 {
                rgba.extend_from_slice(if a == 0 { &[0, 0, 0, 0] } else { px });
            } else {
                for c in &px[..3] {
                    rgba.push(((*c as u32 * 255) / a).min(255) as u8);
                }
                rgba.push(px[3]);
            }
        }
        let mut out: Vec<u8> = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| format!("PNG header failed: {e}"))?;
            writer
                .write_image_data(&rgba)
                .map_err(|e| format!("PNG write failed: {e}"))?;
        }
        Ok(out)
    }

    pub fn write_png(&self, path: &str) -> Result<(), String> {
        let bytes = self.encode_png()?;
        std::fs::write(path, bytes).map_err(|e| format!("writing {path}: {e}"))
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let i = ((y * self.width + x) * 4) as usize;
        match self.pixels.get(i..i + 4) {
            Some(p) => [p[0], p[1], p[2], p[3]],
            None => [0, 0, 0, 0],
        }
    }
}

/// A colour channel from untrusted model data (JSON may hold out-of-range / non-finite values).
fn channel(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::from_rgba(channel(r), channel(g), channel(b), channel(a)).unwrap_or(Color::BLACK)
}

#[derive(Clone, Copy)]
struct Inverse {
    anchor: Vec2,
    position: Vec2,
    inv_scale: Vec2,
    rot_inv: Mat2,
}

impl Inverse {
    fn new(layer: &Layer, time: f64) -> Self {
        let t = &layer.transform;
        let s = t.scale.at(time);
        let mut sx = s.x / 100.0;
        let mut sy = s.y / 100.0;
        if sx.abs() < 1e-6 {
            sx = if sx >= 0.0 { 1e-6 } else { -1e-6 };
        }
        if sy.abs() < 1e-6 {
            sy = if sy >= 0.0 { 1e-6 } else { -1e-6 };
        }
        let rad = (-t.rotation.at(time)).to_radians();
        let rot_inv = Mat2::from_angle(rad);
        Self {
            anchor: t.anchor.at(time),
            position: t.position.at(time),
            inv_scale: Vec2::new(1.0 / sx, 1.0 / sy),
            rot_inv,
        }
    }

    fn apply(&self, p: Vec2) -> Vec2 {
        // p in comp space -> local space where shapes are centered at anchor
        let d = glam::Vec2::new(p.x - self.position.x, p.y - self.position.y);
        let r = self.rot_inv * d;
        let local = glam::Vec2::new(r.x * self.inv_scale.x, r.y * self.inv_scale.y);
        Vec2::new(local.x + self.anchor.x, local.y + self.anchor.y)
    }
}

fn coverage(kind: &LayerKind, local: Vec2, time: f64) -> f32 {
    match kind {
        LayerKind::Solid => 1.0,
        LayerKind::Rect { size } => {
            let s = size.at(time);
            let (hx, hy) = (s.x.abs() / 2.0, s.y.abs() / 2.0);
            if local.x.abs() <= hx && local.y.abs() <= hy {
                1.0
            } else {
                0.0
            }
        }
        LayerKind::Ellipse { size } => {
            let s = size.at(time);
            let (rx, ry) = (s.x.abs() / 2.0, s.y.abs() / 2.0);
            let (x, y) = if rx > 0.0 && ry > 0.0 {
                (local.x / rx, local.y / ry)
            } else {
                return 0.0;
            };
            if x * x + y * y <= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        LayerKind::Path { path } => {
            let poly = path.at(time).flatten();
            if point_in_polygon(local, &poly) {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// Even-odd ray cast against a flattened polyline (treated as a closed polygon).
fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    pub scale: f32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

pub fn render(comp: &Comp, time: f64, opts: RenderOptions) -> Frame {
    let scale = if opts.scale.is_finite() {
        opts.scale.clamp(0.1, 1.0)
    } else {
        1.0
    };
    let (w, h) = (comp.width.max(1), comp.height.max(1));
    let rw = ((w as f32) * scale).round().max(1.0) as u32;
    let rh = ((h as f32) * scale).round().max(1.0) as u32;
    let Some(mut pixmap) = Pixmap::new(rw, rh) else {
        // Absurd dimensions from a malformed project: return a 1x1 transparent frame instead of panicking.
        return Frame {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 0],
        };
    };
    // fill background
    let bg = comp.background;
    pixmap.fill(color(bg[0], bg[1], bg[2], bg[3]));
    let ts = Transform::from_scale(scale, scale);

    for layer in &comp.layers {
        if !layer.visible_at(time) {
            continue;
        }
        let opacity = (layer.transform.opacity.at(time) / 100.0).clamp(0.0, 1.0);
        if opacity <= 0.0 {
            continue;
        }
        let t = &layer.transform;
        let anchor = t.anchor.at(time);
        let pos = t.position.at(time);
        let scale_t = t.scale.at(time);
        let rot_deg = t.rotation.at(time);
        let sx = scale_t.x / 100.0;
        let sy = scale_t.y / 100.0;
        let rad = rot_deg.to_radians();
        let cosr = rad.cos();
        let sinr = rad.sin();
        // Local -> comp is `pos + R*S*(local - anchor)`, i.e. matrix R*S with translation
        // `pos - R*S*anchor`. This is the exact inverse of `Inverse::apply` used for hit-testing,
        // so what is drawn and what is picked coincide also for anchor != 0 and negative scale.
        // Preview scale is folded in directly (final = scale * comp) to avoid concat-order surprises.
        let a = cosr * sx;
        let b = sinr * sx;
        let c = -sinr * sy;
        let d = cosr * sy;
        let e = pos.x - (a * anchor.x + c * anchor.y);
        let f = pos.y - (b * anchor.x + d * anchor.y);
        let transform = Transform::from_row(
            a * scale,
            b * scale,
            c * scale,
            d * scale,
            e * scale,
            f * scale,
        );

        let mut paint = Paint::default();
        let lc = layer.color.at(time);
        paint.set_color(color(lc[0], lc[1], lc[2], lc[3] * opacity));
        paint.anti_alias = true;

        match &layer.kind {
            LayerKind::Solid => {
                let mut pb = PathBuilder::new();
                pb.move_to(0.0, 0.0);
                pb.line_to(w as f32, 0.0);
                pb.line_to(w as f32, h as f32);
                pb.line_to(0.0, h as f32);
                pb.close();
                if let Some(path) = pb.finish() {
                    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, ts, None);
                }
            }
            LayerKind::Rect { size } => {
                // Shapes live around local (0,0); the anchor is the pivot `transform` subtracts.
                // Same centre `coverage` uses for hit-testing, so pick and pixels agree.
                let s = size.at(time);
                let half_x = (s.x / 2.0).abs();
                let half_y = (s.y / 2.0).abs();
                let mut pb = PathBuilder::new();
                pb.move_to(-half_x, -half_y);
                pb.line_to(half_x, -half_y);
                pb.line_to(half_x, half_y);
                pb.line_to(-half_x, half_y);
                pb.close();
                if let Some(path) = pb.finish() {
                    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
                }
            }
            LayerKind::Ellipse { size } => {
                let s = size.at(time);
                let rx = (s.x / 2.0).abs();
                let ry = (s.y / 2.0).abs();
                let kappa = 0.5522848f32;
                let ox = rx * kappa;
                let oy = ry * kappa;
                let cx = 0.0;
                let cy = 0.0;
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - ry);
                pb.cubic_to(cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy);
                pb.cubic_to(cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry);
                pb.cubic_to(cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy);
                pb.cubic_to(cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry);
                pb.close();
                if let Some(path) = pb.finish() {
                    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
                }
            }
            LayerKind::Path { path } => {
                let p = path.at(time);
                if p.vertices.len() >= 2 {
                    let mut pb = PathBuilder::new();
                    pb.move_to(p.vertices[0].pos.x, p.vertices[0].pos.y);
                    let segments = if p.closed {
                        p.vertices.len()
                    } else {
                        p.vertices.len() - 1
                    };
                    for i in 0..segments {
                        let a = &p.vertices[i];
                        let b = &p.vertices[(i + 1) % p.vertices.len()];
                        let (c1, c2) = (a.out_handle(), b.in_handle());
                        pb.cubic_to(c1.x, c1.y, c2.x, c2.y, b.pos.x, b.pos.y);
                    }
                    if p.closed {
                        pb.close();
                    }
                    if let Some(sk_path) = pb.finish() {
                        pixmap.fill_path(
                            &sk_path,
                            &paint,
                            tiny_skia::FillRule::Winding,
                            transform,
                            None,
                        );
                    }
                }
            }
        }
    }

    let pixels = pixmap.data().to_vec();
    Frame {
        width: rw,
        height: rh,
        pixels,
    }
}

pub fn hit_test(comp: &Comp, time: f64, point: Vec2) -> Option<crate::types::Id> {
    comp.layers
        .iter()
        .rev()
        .find(|l| {
            l.visible_at(time)
                && l.transform.opacity.at(time) > 0.0
                && coverage(&l.kind, Inverse::new(l, time).apply(point), time) > 0.0
        })
        .map(|l| l.id)
}
