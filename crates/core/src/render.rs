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
        LayerKind::Rect { size } | LayerKind::Image { size, .. } => {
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

fn build_path(p: &crate::path::BezierPath) -> Option<tiny_skia::Path> {
    if p.vertices.len() < 2 {
        return None;
    }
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
    pb.finish()
}

/// Fill one layer's shape onto `target` (comp-sized pixmap, premultiplied data).
#[allow(clippy::too_many_arguments)]
fn fill_shape(
    target: &mut Pixmap,
    layer: &Layer,
    time: f64,
    transform: Transform,
    ts: Transform,
    paint: &Paint,
    w: u32,
    h: u32,
    opacity: f32,
) {
    match &layer.kind {
        LayerKind::Solid => {
            let mut pb = PathBuilder::new();
            pb.move_to(0.0, 0.0);
            pb.line_to(w as f32, 0.0);
            pb.line_to(w as f32, h as f32);
            pb.line_to(0.0, h as f32);
            pb.close();
            if let Some(path) = pb.finish() {
                target.fill_path(&path, paint, tiny_skia::FillRule::Winding, ts, None);
            }
        }
        LayerKind::Rect { size } => {
            // Shapes live around local (0,0); the anchor is the pivot `transform` subtracts.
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
                target.fill_path(&path, paint, tiny_skia::FillRule::Winding, transform, None);
            }
        }
        LayerKind::Ellipse { size } => {
            let s = size.at(time);
            let rx = (s.x / 2.0).abs();
            let ry = (s.y / 2.0).abs();
            let kappa = 0.5522848f32;
            let ox = rx * kappa;
            let oy = ry * kappa;
            let mut pb = PathBuilder::new();
            pb.move_to(0.0, -ry);
            pb.cubic_to(ox, -ry, rx, -oy, rx, 0.0);
            pb.cubic_to(rx, oy, ox, ry, 0.0, ry);
            pb.cubic_to(-ox, ry, -rx, oy, -rx, 0.0);
            pb.cubic_to(-rx, -oy, -ox, -ry, 0.0, -ry);
            pb.close();
            if let Some(path) = pb.finish() {
                target.fill_path(&path, paint, tiny_skia::FillRule::Winding, transform, None);
            }
        }
        LayerKind::Path { path } => {
            if let Some(sk_path) = build_path(&path.at(time)) {
                target.fill_path(
                    &sk_path,
                    paint,
                    tiny_skia::FillRule::Winding,
                    transform,
                    None,
                );
            }
        }
        LayerKind::Image { asset, size } => {
            // Nearest-neighbour sampling through the inverse layer transform (v1 quality).
            // A missing/undecodable file draws nothing rather than failing the frame.
            let s = size.at(time);
            let (sw, sh) = (s.x.abs(), s.y.abs());
            if sw <= 0.0 || sh <= 0.0 {
                return;
            }
            let Ok(img) = image::open(asset) else { return };
            let rgba = img.to_rgba8();
            let (iw, ih) = (rgba.width(), rgba.height());
            if iw == 0 || ih == 0 {
                return;
            }
            let Some(inv) = transform.invert() else {
                return;
            };
            let (tw, th) = (target.width(), target.height());
            let data = target.data_mut();
            for y in 0..th {
                for x in 0..tw {
                    let mut pt = tiny_skia::Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
                    inv.map_point(&mut pt);
                    if pt.x.abs() > sw / 2.0 || pt.y.abs() > sh / 2.0 {
                        continue;
                    }
                    let sx = (((pt.x + sw / 2.0) / sw) * iw as f32)
                        .floor()
                        .clamp(0.0, (iw - 1) as f32) as u32;
                    let sy = (((pt.y + sh / 2.0) / sh) * ih as f32)
                        .floor()
                        .clamp(0.0, (ih - 1) as f32) as u32;
                    let px = rgba.get_pixel(sx, sy);
                    let a_norm = px[3] as f32 / 255.0;
                    let sa = a_norm * opacity;
                    if sa <= 0.0 {
                        continue;
                    }
                    let base = ((y * tw + x) * 4) as usize;
                    let Some(d) = data.get_mut(base..base + 4) else {
                        continue;
                    };
                    let inv_sa = 1.0 - sa;
                    for c in 0..3 {
                        let src = px[c] as f32 * a_norm * opacity;
                        d[c] = (src + d[c] as f32 * inv_sa).round().clamp(0.0, 255.0) as u8;
                    }
                    d[3] = (sa * 255.0 + d[3] as f32 * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Separable box blur (prefix-sum based, O(n) per pass regardless of radius).
fn box_blur(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0_f32; src.len()];
    let mut prefix = vec![0.0_f32; w + 1];
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        prefix[0] = 0.0;
        for (x, v) in row.iter().enumerate() {
            prefix[x + 1] = prefix[x] + v;
        }
        for x in 0..w {
            let lo = x.saturating_sub(radius);
            let hi = (x + radius + 1).min(w);
            tmp[y * w + x] = (prefix[hi] - prefix[lo]) / (hi - lo) as f32;
        }
    }
    let mut out = vec![0.0_f32; src.len()];
    let mut col_prefix = vec![0.0_f32; h + 1];
    for x in 0..w {
        col_prefix[0] = 0.0;
        for y in 0..h {
            col_prefix[y + 1] = col_prefix[y] + tmp[y * w + x];
        }
        for y in 0..h {
            let lo = y.saturating_sub(radius);
            let hi = (y + radius + 1).min(h);
            out[y * w + x] = (col_prefix[hi] - col_prefix[lo]) / (hi - lo) as f32;
        }
    }
    out
}

/// Per-pixel mask factor (0..1) for a layer at output resolution, masks applied in order.
fn mask_factor(
    layer: &Layer,
    time: f64,
    transform: Transform,
    rw: u32,
    rh: u32,
    scale: f32,
) -> Vec<f32> {
    use crate::project::MaskMode;
    let n = (rw * rh) as usize;
    let mut factor: Option<Vec<f32>> = None;
    for mask in layer.masks.iter().filter(|m| m.enabled) {
        let opacity_raw = mask.opacity.at(time);
        let opacity = if opacity_raw.is_finite() {
            (opacity_raw / 100.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let Some(sk_path) = build_path(&mask.path.at(time)) else {
            continue;
        };
        let Some(mut mp) = Pixmap::new(rw, rh) else {
            continue;
        };
        let mut paint = Paint::default();
        paint.set_color(color(1.0, 1.0, 1.0, opacity));
        paint.anti_alias = true;
        mp.fill_path(
            &sk_path,
            &paint,
            tiny_skia::FillRule::Winding,
            transform,
            None,
        );
        let mut alpha: Vec<f32> = mp
            .data()
            .iter()
            .skip(3)
            .step_by(4)
            .map(|a| *a as f32 / 255.0)
            .collect();
        let radius = if mask.feather.is_finite() {
            ((mask.feather * scale).round() as i32).clamp(0, 32) as usize
        } else {
            0
        };
        if radius > 0 {
            alpha = box_blur(&alpha, rw as usize, rh as usize, radius);
        }
        if mask.inverted {
            for a in alpha.iter_mut() {
                *a = 1.0 - *a;
            }
        }
        factor = Some(match (factor, mask.mode) {
            (None, MaskMode::Add | MaskMode::Intersect) => alpha,
            (None, MaskMode::Subtract) => alpha.iter().map(|a| 1.0 - a).collect(),
            (Some(f), MaskMode::Add) => f.iter().zip(&alpha).map(|(cur, a)| cur.max(*a)).collect(),
            (Some(f), MaskMode::Subtract) => f
                .iter()
                .zip(&alpha)
                .map(|(cur, a)| cur * (1.0 - a))
                .collect(),
            (Some(f), MaskMode::Intersect) => {
                f.iter().zip(&alpha).map(|(cur, a)| cur * a).collect()
            }
        });
    }
    factor.unwrap_or_else(|| vec![1.0; n])
}

/// Scalar version of the mask rules for one local point (hit-testing; feather ignored).
fn mask_allows(layer: &Layer, local: Vec2, time: f64) -> bool {
    use crate::project::MaskMode;
    let mut factor: Option<f32> = None;
    for mask in layer.masks.iter().filter(|m| m.enabled) {
        let raw = mask.opacity.at(time);
        let opacity = if raw.is_finite() {
            (raw / 100.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mut a = if point_in_polygon(local, &mask.path.at(time).flatten()) {
            opacity
        } else {
            0.0
        };
        if mask.inverted {
            a = 1.0 - a;
        }
        factor = Some(match (factor, mask.mode) {
            (None, MaskMode::Add | MaskMode::Intersect) => a,
            (None, MaskMode::Subtract) => 1.0 - a,
            (Some(f), MaskMode::Add) => f.max(a),
            (Some(f), MaskMode::Subtract) => f * (1.0 - a),
            (Some(f), MaskMode::Intersect) => f * a,
        });
    }
    factor.is_none_or(|f| f > 0.0)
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

        let has_masks = layer.masks.iter().any(|m| m.enabled);
        if !has_masks {
            fill_shape(
                &mut pixmap,
                layer,
                time,
                transform,
                ts,
                &paint,
                w,
                h,
                opacity,
            );
        } else if let Some(mut layer_pix) = Pixmap::new(rw, rh) {
            fill_shape(
                &mut layer_pix,
                layer,
                time,
                transform,
                ts,
                &paint,
                w,
                h,
                opacity,
            );
            let factor = mask_factor(layer, time, transform, rw, rh, scale);
            let src = layer_pix.data().to_vec();
            let dst = pixmap.data_mut();
            for (i, f) in factor.iter().enumerate() {
                let base = i * 4;
                let Some(s) = src.get(base..base + 4) else {
                    break;
                };
                let Some(d) = dst.get_mut(base..base + 4) else {
                    break;
                };
                let sa = s[3] as f32 / 255.0 * f;
                if sa <= 0.0 {
                    continue;
                }
                let inv = 1.0 - sa;
                for c in 0..3 {
                    d[c] = (s[c] as f32 * f + d[c] as f32 * inv)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                d[3] = (sa * 255.0 + d[3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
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
            if !(l.visible_at(time) && l.transform.opacity.at(time) > 0.0) {
                return false;
            }
            let local = Inverse::new(l, time).apply(point);
            coverage(&l.kind, local, time) > 0.0 && mask_allows(l, local, time)
        })
        .map(|l| l.id)
}
