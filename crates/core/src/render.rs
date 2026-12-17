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
    /// Straight (un-premultiplied) RGBA bytes, the format PNG and video encoders expect.
    pub fn rgba_unmultiplied(&self) -> Vec<u8> {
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
        rgba
    }

    /// Encode as PNG bytes (un-premultiplied, the usual PNG convention).
    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        if self.width == 0 || self.height == 0 {
            return Err("cannot encode an empty frame".to_string());
        }
        let rgba = self.rgba_unmultiplied();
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

/// A 2D affine transform `p -> M*p + t`, the one matrix both drawing and picking use.
#[derive(Clone, Copy, Debug)]
pub struct Affine {
    pub m: Mat2,
    pub t: Vec2,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        m: Mat2::IDENTITY,
        t: Vec2::ZERO,
    };

    /// The layer's own transform at `time` (local space -> parent space).
    pub fn local(layer: &Layer, time: f64) -> Self {
        let t = &layer.transform;
        let s = t.scale.at(time);
        let rad = t.rotation.at(time).to_radians();
        let (cosr, sinr) = (rad.cos(), rad.sin());
        let (sx, sy) = (s.x / 100.0, s.y / 100.0);
        let m = Mat2::from_cols(
            glam::Vec2::new(cosr * sx, sinr * sx),
            glam::Vec2::new(-sinr * sy, cosr * sy),
        );
        let anchor = t.anchor.at(time);
        let pos = t.position.at(time);
        let offset = m * glam::Vec2::new(anchor.x, anchor.y);
        Self {
            m,
            t: Vec2::new(pos.x - offset.x, pos.y - offset.y),
        }
    }

    /// `self ∘ other`: apply `other` first, then `self`.
    pub fn then(self, other: Affine) -> Affine {
        let m = self.m * other.m;
        let t =
            self.m * glam::Vec2::new(other.t.x, other.t.y) + glam::Vec2::new(self.t.x, self.t.y);
        Affine {
            m,
            t: Vec2::new(t.x, t.y),
        }
    }

    pub fn apply(&self, p: Vec2) -> Vec2 {
        let v = self.m * glam::Vec2::new(p.x, p.y) + glam::Vec2::new(self.t.x, self.t.y);
        Vec2::new(v.x, v.y)
    }

    /// The inverse, or None when the matrix is degenerate (zero scale) or not finite.
    pub fn invert(&self) -> Option<Affine> {
        let det = self.m.determinant();
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let m = self.m.inverse();
        let t = -(m * glam::Vec2::new(self.t.x, self.t.y));
        Some(Affine {
            m,
            t: Vec2::new(t.x, t.y),
        })
    }

    pub fn as_skia(&self) -> Transform {
        Transform::from_row(
            self.m.x_axis.x,
            self.m.x_axis.y,
            self.m.y_axis.x,
            self.m.y_axis.y,
            self.t.x,
            self.t.y,
        )
    }
}

/// The layer's world matrix at `time`: its own transform inside its parents'.
/// Cycles (only possible from hand-edited files) stop after the layer count.
pub fn world_transform(comp: &Comp, layer: &Layer, time: f64) -> Affine {
    let mut world = Affine::local(layer, time);
    let mut cur = layer.parent;
    let mut steps = 0;
    while let Some(pid) = cur {
        steps += 1;
        if steps > comp.layers.len() {
            break;
        }
        let Some(parent) = comp.layers.iter().find(|l| l.id == pid) else {
            break;
        };
        world = Affine::local(parent, time).then(world);
        cur = parent.parent;
    }
    world
}

fn precomp_size(comps: &[Comp], comp_id: crate::types::Id) -> Option<Vec2> {
    comps
        .iter()
        .find(|c| c.id == comp_id)
        .map(|c| Vec2::new(c.width as f32, c.height as f32))
}

fn coverage(kind: &LayerKind, local: Vec2, time: f64, comps: &[Comp]) -> f32 {
    match kind {
        LayerKind::Precomp { comp_id } => {
            let Some(size) = precomp_size(comps, *comp_id) else {
                return 0.0;
            };
            if local.x.abs() <= size.x / 2.0 && local.y.abs() <= size.y / 2.0 {
                1.0
            } else {
                0.0
            }
        }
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
        LayerKind::Text { box_size, .. } => {
            let s = box_size.at(time);
            let (hx, hy) = (s.x.abs() / 2.0, s.y.abs() / 2.0);
            if local.x.abs() <= hx && local.y.abs() <= hy {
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
    /// Average several subframes per layer (motion blur), or None for none.
    pub motion_blur: Option<MotionBlur>,
}

/// Motion blur settings: the shutter open fraction of a frame interval (AE's 180 degree
/// shutter is 0.5) and how many subframes to average (capped at 16 when rendering).
#[derive(Clone, Copy, Debug)]
pub struct MotionBlur {
    pub shutter: f32,
    pub samples: u32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            motion_blur: None,
        }
    }
}

impl RenderOptions {
    pub fn at_scale(scale: f32) -> Self {
        Self {
            scale,
            ..Self::default()
        }
    }
}

/// First usable system font found (desktop MVP; Android will bundle a font instead).
/// Override with the `KINEMA_FONT_PATH` environment variable.
pub fn default_font_path() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    if let Ok(p) = std::env::var("KINEMA_FONT_PATH") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        for name in ["arial.ttf", "segoeui.ttf", "calibri.ttf"] {
            candidates.push(PathBuf::from(&windir).join("Fonts").join(name));
        }
    }
    for p in [
        // Android's system fonts (read through the app sandbox is allowed for /system).
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/Roboto.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial.ttf",
    ] {
        candidates.push(PathBuf::from(p));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn load_font() -> Option<&'static fontdue::Font> {
    static FONT: std::sync::OnceLock<Option<fontdue::Font>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let path = default_font_path()?;
        let bytes = std::fs::read(path).ok()?;
        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
    })
    .as_ref()
}

fn measure_text(font: &fontdue::Font, s: &str, px: f32) -> f32 {
    s.chars().map(|c| font.metrics(c, px).advance_width).sum()
}

/// Split `s` into the longest prefix fitting `max_w` (at least one char) and the rest.
fn split_at_width<'a>(font: &fontdue::Font, s: &'a str, px: f32, max_w: f32) -> (&'a str, &'a str) {
    let mut w = 0.0_f32;
    let mut split = s.char_indices().nth(1).map(|(i, _)| i).unwrap_or(s.len());
    for (i, c) in s.char_indices() {
        let cw = font.metrics(c, px).advance_width;
        if w + cw > max_w {
            break;
        }
        w += cw;
        split = i + c.len_utf8();
    }
    s.split_at(split)
}

/// Word-wrap `content` into lines (hard-breaking words wider than the box).
fn wrap_text(font: &fontdue::Font, content: &str, px: f32, box_w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for para in content.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0.0_f32;
        for word in para.split(' ').filter(|w| !w.is_empty()) {
            let mut rest = word;
            loop {
                if cur.is_empty() {
                    if box_w > 0.0 && measure_text(font, rest, px) > box_w {
                        let (head, tail) = split_at_width(font, rest, px, box_w);
                        lines.push(head.to_string());
                        rest = tail;
                        continue;
                    }
                    cur = rest.to_string();
                    cur_w = measure_text(font, &cur, px);
                    break;
                }
                let need = measure_text(font, " ", px) + measure_text(font, rest, px);
                if box_w > 0.0 && cur_w + need > box_w {
                    lines.push(std::mem::take(&mut cur));
                    cur_w = 0.0;
                    continue;
                }
                cur.push(' ');
                cur.push_str(rest);
                cur_w += need;
                break;
            }
        }
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Rasterize text into an alpha atlas (aw x ah, local box pixels).
fn text_atlas(
    font: &fontdue::Font,
    content: &str,
    px: f32,
    box_size: Vec2,
    align: crate::project::TextAlign,
) -> Option<(Vec<f32>, u32, u32)> {
    use crate::project::TextAlign;
    let bw = if box_size.x.is_finite() {
        box_size.x.abs()
    } else {
        0.0
    };
    let bh = if box_size.y.is_finite() {
        box_size.y.abs()
    } else {
        0.0
    };
    if bw <= 0.0 || bh <= 0.0 {
        return None;
    }
    let aw = (bw.round() as u32).clamp(1, 4096);
    let ah = (bh.round() as u32).clamp(1, 4096);
    let mut atlas = vec![0.0_f32; (aw * ah) as usize];
    let lm = font.horizontal_line_metrics(px);
    let ascent = lm.as_ref().map_or(px * 0.8, |m| m.ascent);
    let line_h = lm.as_ref().map_or(px * 1.2, |m| m.new_line_size).max(1.0);
    let lines = wrap_text(font, content, px, bw);
    for (i, line) in lines.iter().enumerate() {
        let baseline = ascent + i as f32 * line_h;
        let line_w = measure_text(font, line, px);
        let mut pen = match align {
            TextAlign::Left => 0.0,
            TextAlign::Center => ((bw - line_w) / 2.0).max(0.0),
            TextAlign::Right => (bw - line_w).max(0.0),
        };
        for ch in line.chars() {
            let (m, bmp) = font.rasterize(ch, px);
            let gx = pen + m.xmin as f32;
            let gy_top = baseline - m.ymin as f32 - m.height as f32;
            for row in 0..m.height {
                let ay = gy_top.round() as i32 + row as i32;
                if ay < 0 || ay >= ah as i32 {
                    continue;
                }
                for col in 0..m.width {
                    let ax = gx.round() as i32 + col as i32;
                    if ax < 0 || ax >= aw as i32 {
                        continue;
                    }
                    let Some(&cov) = bmp.get(row * m.width + col) else {
                        continue;
                    };
                    let idx = (ay as u32 * aw + ax as u32) as usize;
                    atlas[idx] = atlas[idx].max(cov as f32 / 255.0);
                }
            }
            pen += m.advance_width;
        }
    }
    Some((atlas, aw, ah))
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
    comps: &[Comp],
    layer: &Layer,
    time: f64,
    transform: Transform,
    ts: Transform,
    paint: &Paint,
    w: u32,
    h: u32,
    opacity: f32,
    tint: [f32; 4],
    depth: u32,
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
        LayerKind::Text {
            content,
            font_size,
            box_size,
            align,
        } => {
            let px = font_size.at(time);
            let bv = box_size.at(time);
            let (bw, bh) = (bv.x.abs(), bv.y.abs());
            if !px.is_finite() || px <= 0.0 || bw <= 0.0 || bh <= 0.0 {
                return;
            }
            let Some(font) = load_font() else { return };
            let Some((atlas, aw, ah)) = text_atlas(font, content, px, bv, *align) else {
                return;
            };
            let Some(inv) = transform.invert() else {
                return;
            };
            let tc = [
                channel(tint[0]),
                channel(tint[1]),
                channel(tint[2]),
                channel(tint[3]),
            ];
            if tc[3] <= 0.0 {
                return;
            }
            let (tw, th) = (target.width(), target.height());
            let data = target.data_mut();
            for y in 0..th {
                for x in 0..tw {
                    let mut pt = tiny_skia::Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
                    inv.map_point(&mut pt);
                    if pt.x.abs() > bw / 2.0 || pt.y.abs() > bh / 2.0 {
                        continue;
                    }
                    let ax = (pt.x + bw / 2.0).floor().clamp(0.0, (aw - 1) as f32) as u32;
                    let ay = (pt.y + bh / 2.0).floor().clamp(0.0, (ah - 1) as f32) as u32;
                    let Some(&alpha) = atlas.get((ay * aw + ax) as usize) else {
                        continue;
                    };
                    let sa = alpha * tc[3];
                    if sa <= 0.0 {
                        continue;
                    }
                    let base = ((y * tw + x) * 4) as usize;
                    let Some(d) = data.get_mut(base..base + 4) else {
                        continue;
                    };
                    let inv_sa = 1.0 - sa;
                    for c in 0..3 {
                        d[c] = (tc[c] * sa * 255.0 + d[c] as f32 * inv_sa)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                    d[3] = (sa * 255.0 + d[3] as f32 * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
        LayerKind::Precomp { comp_id } => {
            // Render the nested comp and sample it like an image. The depth limit stops
            // self/mutual references from recursing forever.
            if depth >= 8 {
                return;
            }
            let Some(sub) = comps.iter().find(|c| c.id == *comp_id) else {
                return;
            };
            let (sw, sh) = (sub.width.max(1) as f32, sub.height.max(1) as f32);
            let sub_frame = render_comps(
                comps,
                sub,
                time,
                RenderOptions::at_scale(target.width() as f32 / sw),
                depth + 1,
            );
            let (iw, ih) = (sub_frame.width, sub_frame.height);
            if iw == 0 || ih == 0 {
                return;
            }
            let Some(inv) = transform.invert() else {
                return;
            };
            let tc = [
                channel(tint[0]),
                channel(tint[1]),
                channel(tint[2]),
                channel(tint[3]),
            ];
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
                    let px = sub_frame.pixel(sx, sy);
                    let a_norm = px[3] as f32 / 255.0;
                    let sa = a_norm * tc[3];
                    if sa <= 0.0 {
                        continue;
                    }
                    let base = ((y * tw + x) * 4) as usize;
                    let Some(d) = data.get_mut(base..base + 4) else {
                        continue;
                    };
                    let inv_sa = 1.0 - sa;
                    for c in 0..3 {
                        // The sub-frame is premultiplied: un-premultiply to tint it.
                        let straight = if a_norm > 0.0 {
                            px[c] as f32 / 255.0 / a_norm
                        } else {
                            0.0
                        };
                        let src = straight * tc[c] * a_norm * tc[3];
                        d[c] = (src * 255.0 + d[c] as f32 * inv_sa)
                            .round()
                            .clamp(0.0, 255.0) as u8;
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

fn finite_clamp(v: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        fallback
    }
}

fn radius_px(raw: f32, scale: f32) -> usize {
    (finite_clamp(raw, 0.0, 64.0, 0.0) * scale)
        .round()
        .clamp(0.0, 64.0) as usize
}

/// Box-blur premultiplied RGBA bytes in place (each channel separable via prefix sums).
fn blur_rgba(data: &mut [u8], w: usize, h: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    for c in 0..4 {
        let ch: Vec<f32> = data
            .iter()
            .skip(c)
            .step_by(4)
            .map(|v| *v as f32 / 255.0)
            .collect();
        let blurred = box_blur(&ch, w, h, radius);
        for (i, b) in blurred.iter().enumerate() {
            if let Some(slot) = data.get_mut(i * 4 + c) {
                *slot = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Apply the layer's effect stack (except DropShadow, handled at composite time)
/// to premultiplied RGBA bytes.
fn apply_effects(data: &mut [u8], w: u32, h: u32, layer: &Layer, time: f64, scale: f32) {
    use crate::project::EffectKind;
    let (wu, hu) = (w as usize, h as usize);
    for fx in layer.effects.iter().filter(|e| e.enabled) {
        match fx.kind {
            EffectKind::DropShadow => {}
            EffectKind::Blur => {
                blur_rgba(data, wu, hu, radius_px(fx.amount.at(time), scale));
            }
            EffectKind::Glow => {
                let intensity = finite_clamp(fx.amount.at(time) / 100.0, 0.0, 2.0, 0.0);
                let radius = radius_px(fx.amount2.at(time), scale);
                if intensity <= 0.0 || radius == 0 {
                    continue;
                }
                let mut blurred = data.to_vec();
                blur_rgba(&mut blurred, wu, hu, radius);
                for i in (0..data.len()).step_by(4) {
                    for c in 0..4 {
                        if let (Some(d), Some(b)) = (data.get_mut(i + c), blurred.get(i + c)) {
                            *d = (*d as f32 + *b as f32 * intensity)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
            EffectKind::Brightness => {
                let delta = finite_clamp(fx.amount.at(time), -100.0, 100.0, 0.0) / 100.0 * 255.0;
                if delta == 0.0 {
                    continue;
                }
                for i in (0..data.len()).step_by(4) {
                    let Some(a) = data.get(i + 3).copied() else {
                        break;
                    };
                    let an = a as f32 / 255.0;
                    if an <= 0.0 {
                        continue;
                    }
                    for c in 0..3 {
                        if let Some(d) = data.get_mut(i + c) {
                            *d = (*d as f32 + delta * an).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
            EffectKind::Contrast => {
                let factor =
                    (1.0 + finite_clamp(fx.amount.at(time), -100.0, 100.0, 0.0) / 100.0).max(0.0);
                for i in (0..data.len()).step_by(4) {
                    let Some(a) = data.get(i + 3).copied() else {
                        break;
                    };
                    if a == 0 {
                        continue;
                    }
                    let an = a as f32 / 255.0;
                    for c in 0..3 {
                        if let Some(d) = data.get_mut(i + c) {
                            let straight = *d as f32 / an / 255.0;
                            let adj = ((straight - 0.5) * factor + 0.5).clamp(0.0, 1.0);
                            *d = (adj * an * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
            EffectKind::Invert | EffectKind::Grayscale => {
                let mix = finite_clamp(fx.amount.at(time), 0.0, 100.0, 0.0) / 100.0;
                if mix <= 0.0 {
                    continue;
                }
                let grey = fx.kind == EffectKind::Grayscale;
                for i in (0..data.len()).step_by(4) {
                    let Some(a) = data.get(i + 3).copied() else {
                        break;
                    };
                    if a == 0 {
                        continue;
                    }
                    let an = a as f32 / 255.0;
                    let mut rgb = [0.0_f32; 3];
                    for c in 0..3 {
                        rgb[c] = data[i + c] as f32 / 255.0 / an;
                    }
                    let lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                    for c in 0..3 {
                        let target = if grey { lum } else { 1.0 - rgb[c] };
                        let out = rgb[c] + (target - rgb[c]) * mix;
                        data[i + c] = (out * an * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            EffectKind::DirectionalBlur => {
                let length = radius_px(fx.amount.at(time), scale) as f32;
                if length <= 0.0 {
                    continue;
                }
                let angle = finite_clamp(fx.amount2.at(time), -3600.0, 3600.0, 0.0).to_radians();
                let (dx, dy) = (angle.cos(), angle.sin());
                let src = data.to_vec();
                const TAPS: usize = 8;
                for y in 0..hu {
                    for x in 0..wu {
                        let mut acc = [0.0_f32; 4];
                        let mut n = 0.0_f32;
                        for k in 0..TAPS {
                            let t = (k as f32 / (TAPS - 1) as f32 - 0.5) * length;
                            let sxf = x as f32 + dx * t;
                            let syf = y as f32 + dy * t;
                            if sxf < 0.0 || syf < 0.0 || sxf >= wu as f32 || syf >= hu as f32 {
                                continue;
                            }
                            let si = (syf as usize * wu + sxf as usize) * 4;
                            if let Some(px) = src.get(si..si + 4) {
                                for (c, v) in px.iter().enumerate() {
                                    acc[c] += *v as f32;
                                }
                                n += 1.0;
                            }
                        }
                        if n > 0.0 {
                            let di = (y * wu + x) * 4;
                            for c in 0..4 {
                                data[di + c] = (acc[c] / n).round().clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                }
            }
            EffectKind::Transform => {
                let s = finite_clamp(fx.amount.at(time), 1.0, 1000.0, 100.0) / 100.0;
                let rot = finite_clamp(fx.amount2.at(time), -3600.0, 3600.0, 0.0).to_radians();
                let off = fx.offset.at(time);
                let (ox, oy) = (
                    finite_clamp(off.x, -4096.0, 4096.0, 0.0) * scale,
                    finite_clamp(off.y, -4096.0, 4096.0, 0.0) * scale,
                );
                if (s - 1.0).abs() < 1e-3 && rot.abs() < 1e-4 && ox == 0.0 && oy == 0.0 {
                    continue;
                }
                let src = data.to_vec();
                let (cos, sin) = ((rot.cos() / s), (rot.sin() / s));
                let (cx, cy) = (wu as f32 / 2.0, hu as f32 / 2.0);
                for y in 0..hu {
                    for x in 0..wu {
                        let px = x as f32 - cx - ox;
                        let py = y as f32 - cy - oy;
                        let sxf = cos * px + sin * py + cx;
                        let syf = -sin * px + cos * py + cy;
                        let di = (y * wu + x) * 4;
                        if sxf < 0.0 || syf < 0.0 || sxf >= wu as f32 || syf >= hu as f32 {
                            for c in 0..4 {
                                data[di + c] = 0;
                            }
                            continue;
                        }
                        let si = (syf as usize * wu + sxf as usize) * 4;
                        if let Some(px) = src.get(si..si + 4) {
                            data[di..di + 4].copy_from_slice(px);
                        }
                    }
                }
            }
            EffectKind::Saturation => {
                let factor =
                    (1.0 + finite_clamp(fx.amount.at(time), -100.0, 100.0, 0.0) / 100.0).max(0.0);
                for i in (0..data.len()).step_by(4) {
                    let Some(a) = data.get(i + 3).copied() else {
                        break;
                    };
                    if a == 0 {
                        continue;
                    }
                    let an = a as f32 / 255.0;
                    let mut rgb = [0.0_f32; 3];
                    for c in 0..3 {
                        rgb[c] = data[i + c] as f32 / an / 255.0;
                    }
                    let lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                    for c in 0..3 {
                        let adj = (lum + (rgb[c] - lum) * factor).clamp(0.0, 1.0);
                        data[i + c] = (adj * an * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

/// Premultiplied black shadow pixmap bytes from a layer's alpha (blurred + shifted).
fn shadow_buffer(
    src: &[u8],
    w: u32,
    h: u32,
    offset: Vec2,
    blur_radius: f32,
    opacity: f32,
    scale: f32,
) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let radius = radius_px(blur_radius, scale);
    let mut alpha: Vec<f32> = src
        .iter()
        .skip(3)
        .step_by(4)
        .map(|v| *v as f32 / 255.0)
        .collect();
    if radius > 0 {
        alpha = box_blur(&alpha, wu, hu, radius);
    }
    let op = finite_clamp(opacity, 0.0, 100.0, 0.0) / 100.0;
    let ox = (finite_clamp(offset.x, -4096.0, 4096.0, 0.0) * scale).round() as i32;
    let oy = (finite_clamp(offset.y, -4096.0, 4096.0, 0.0) * scale).round() as i32;
    let mut out = vec![0_u8; wu * hu * 4];
    for y in 0..hu {
        for x in 0..wu {
            let sx = x as i32 - ox;
            let sy = y as i32 - oy;
            if sx < 0 || sy < 0 || sx >= wu as i32 || sy >= hu as i32 {
                continue;
            }
            let a = alpha[(sy as usize) * wu + sx as usize] * op;
            if a > 0.0 {
                out[(y * wu + x) * 4 + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Composite `src` onto `dst` with a blend `mode` (W3C compositing formula), scaled by
/// per-pixel `factor`. Normal falls back to plain source-over.
fn composite_blend(
    dst: &mut [u8],
    src: &[u8],
    factor: Option<&[f32]>,
    mode: crate::project::BlendMode,
) {
    if mode == crate::project::BlendMode::Normal {
        composite_over(dst, src, factor);
        return;
    }
    let count = (src.len() / 4).min(dst.len() / 4);
    for i in 0..count {
        let base = i * 4;
        let (Some(s), Some(d)) = (src.get(base..base + 4), dst.get_mut(base..base + 4)) else {
            break;
        };
        let f = factor.and_then(|v| v.get(i).copied()).unwrap_or(1.0);
        let raw_sa = s[3] as f32 / 255.0;
        let sa = raw_sa * f;
        if sa <= 0.0 {
            continue;
        }
        let da = d[3] as f32 / 255.0;
        let ao = sa + da * (1.0 - sa);
        if ao <= 0.0 {
            continue;
        }
        for c in 0..3 {
            let cs = if raw_sa > 0.0 {
                (s[c] as f32 / 255.0 / raw_sa).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cb = if da > 0.0 {
                (d[c] as f32 / 255.0 / da).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let blended = mode.blend(cb, cs);
            let co = (sa * (1.0 - da) * cs + sa * da * blended + (1.0 - sa) * da * cb) / ao;
            d[c] = (co * ao * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        d[3] = (ao * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// Source-over composite premultiplied `src` onto `dst`, scaled by per-pixel `factor`
/// (`None` = fully opaque factor).
fn composite_over(dst: &mut [u8], src: &[u8], factor: Option<&[f32]>) {
    let count = (src.len() / 4).min(dst.len() / 4);
    for i in 0..count {
        let base = i * 4;
        let (Some(s), Some(d)) = (src.get(base..base + 4), dst.get_mut(base..base + 4)) else {
            break;
        };
        let f = factor.and_then(|v| v.get(i).copied()).unwrap_or(1.0);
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

/// Renders one composition on its own (precomp layers see only it, so nested comps
/// draw nothing). Most callers want [`render_project`].
pub fn render(comp: &Comp, time: f64, opts: RenderOptions) -> Frame {
    render_comps(std::slice::from_ref(comp), comp, time, opts, 0)
}

/// Renders the project's active composition, resolving precomps from all its comps.
pub fn render_project(project: &crate::project::Project, time: f64, opts: RenderOptions) -> Frame {
    render_comps(&project.comps, project.comp(), time, opts, 0)
}

fn render_comps(comps: &[Comp], comp: &Comp, time: f64, opts: RenderOptions, depth: u32) -> Frame {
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
    // Layers used as a track matte are not drawn on their own (as in After Effects).
    let matte_sources: std::collections::HashSet<crate::types::Id> =
        comp.layers.iter().filter_map(|l| l.matte).collect();

    for layer in &comp.layers {
        if !layer.visible_at(time) || matte_sources.contains(&layer.id) {
            continue;
        }
        let opacity = (layer.transform.opacity.at(time) / 100.0).clamp(0.0, 1.0);
        if opacity <= 0.0 {
            continue;
        }
        // World matrix (own transform inside its parents'), preview scale folded in.
        // The hit-test inverts this exact matrix, so pixels and picking always agree.
        let to_transform = |world: Affine| {
            Transform::from_row(
                world.m.x_axis.x * scale,
                world.m.x_axis.y * scale,
                world.m.y_axis.x * scale,
                world.m.y_axis.y * scale,
                world.t.x * scale,
                world.t.y * scale,
            )
        };
        let transform = to_transform(world_transform(comp, layer, time));

        let mut paint = Paint::default();
        let lc = layer.color.at(time);
        paint.set_color(color(lc[0], lc[1], lc[2], lc[3] * opacity));
        paint.anti_alias = true;

        let has_masks = layer.masks.iter().any(|m| m.enabled);
        let has_effects = layer.effects.iter().any(|e| e.enabled);
        let has_blend = layer.blend != crate::project::BlendMode::Normal;
        let has_matte = layer.matte.is_some();
        // Averaging subframes needs the offscreen path.
        let motion = opts
            .motion_blur
            .filter(|m| m.samples > 0 && comp.frame_rate.is_finite() && comp.frame_rate > 0.0)
            .map(|m| {
                (
                    m.samples.clamp(1, 16) as usize,
                    m.shutter.clamp(0.0, 1.0) as f64 / comp.frame_rate,
                )
            });
        if !has_masks && !has_effects && !has_blend && !has_matte && motion.is_none() {
            fill_shape(
                &mut pixmap,
                comps,
                layer,
                time,
                transform,
                ts,
                &paint,
                w,
                h,
                opacity,
                [lc[0], lc[1], lc[2], lc[3] * opacity],
                depth,
            );
        } else if let Some(mut layer_pix) = Pixmap::new(rw, rh) {
            if let Some((n, shutter)) = motion {
                // Motion blur: average n subframes spread over the shutter interval.
                let mut acc = vec![0.0_f32; (rw * rh * 4) as usize];
                for s in 0..n {
                    let t = if n == 1 {
                        time
                    } else {
                        time + ((s as f64 / (n - 1) as f64) - 0.5) * shutter
                    };
                    let Some(mut sub) = Pixmap::new(rw, rh) else {
                        break;
                    };
                    let tr = to_transform(world_transform(comp, layer, t));
                    fill_shape(
                        &mut sub,
                        comps,
                        layer,
                        t,
                        tr,
                        ts,
                        &paint,
                        w,
                        h,
                        opacity,
                        [lc[0], lc[1], lc[2], lc[3] * opacity],
                        depth,
                    );
                    for (a, px) in acc.iter_mut().zip(sub.data()) {
                        *a += *px as f32;
                    }
                }
                let inv = 1.0 / n.max(1) as f32;
                for (i, a) in acc.iter().enumerate() {
                    if let Some(d) = layer_pix.data_mut().get_mut(i) {
                        *d = (a * inv).round().clamp(0.0, 255.0) as u8;
                    }
                }
            } else {
                fill_shape(
                    &mut layer_pix,
                    comps,
                    layer,
                    time,
                    transform,
                    ts,
                    &paint,
                    w,
                    h,
                    opacity,
                    [lc[0], lc[1], lc[2], lc[3] * opacity],
                    depth,
                );
            }
            // Drop shadows are cast from the pristine layer alpha, under the layer.
            let mut shadows: Vec<Vec<u8>> = Vec::new();
            for fx in layer.effects.iter().filter(|e| e.enabled) {
                if fx.kind == crate::project::EffectKind::DropShadow {
                    shadows.push(shadow_buffer(
                        layer_pix.data(),
                        rw,
                        rh,
                        fx.offset.at(time),
                        fx.amount.at(time),
                        fx.amount2.at(time),
                        scale,
                    ));
                }
            }
            apply_effects(layer_pix.data_mut(), rw, rh, layer, time, scale);
            for shadow in &shadows {
                composite_over(pixmap.data_mut(), shadow, None);
            }
            // Track matte: the matte layer's alpha (or luma) scales this layer's pixels.
            if let Some(matte_id) = layer.matte {
                if let Some(matte_layer) = comp.layers.iter().find(|l| l.id == matte_id) {
                    if let Some(mut mp) = Pixmap::new(rw, rh) {
                        let mworld = world_transform(comp, matte_layer, time);
                        let mtransform = Transform::from_row(
                            mworld.m.x_axis.x * scale,
                            mworld.m.x_axis.y * scale,
                            mworld.m.y_axis.x * scale,
                            mworld.m.y_axis.y * scale,
                            mworld.t.x * scale,
                            mworld.t.y * scale,
                        );
                        let mopacity =
                            (matte_layer.transform.opacity.at(time) / 100.0).clamp(0.0, 1.0);
                        let mc = matte_layer.color.at(time);
                        let mut mpaint = Paint::default();
                        mpaint.set_color(color(mc[0], mc[1], mc[2], mc[3] * mopacity));
                        mpaint.anti_alias = true;
                        fill_shape(
                            &mut mp,
                            comps,
                            matte_layer,
                            time,
                            mtransform,
                            ts,
                            &mpaint,
                            w,
                            h,
                            mopacity,
                            [mc[0], mc[1], mc[2], mc[3] * mopacity],
                            depth,
                        );
                        let luma = layer.matte_mode.luma();
                        let inverted = layer.matte_mode.inverted();
                        let matte_data = mp.data();
                        let matte_alpha: Vec<f32> = (0..matte_data.len() / 4)
                            .map(|i| {
                                let px = &matte_data[i * 4..i * 4 + 4];
                                let a = px[3] as f32 / 255.0;
                                let mut f = if luma {
                                    if a > 0.0 {
                                        let r = px[0] as f32 / 255.0 / a;
                                        let g = px[1] as f32 / 255.0 / a;
                                        let b = px[2] as f32 / 255.0 / a;
                                        (0.2126 * r + 0.7152 * g + 0.0722 * b) * a
                                    } else {
                                        0.0
                                    }
                                } else {
                                    a
                                };
                                if inverted {
                                    f = 1.0 - f;
                                }
                                f.clamp(0.0, 1.0)
                            })
                            .collect();
                        let data = layer_pix.data_mut();
                        for (i, f) in matte_alpha.iter().enumerate() {
                            for c in 0..4 {
                                if let Some(d) = data.get_mut(i * 4 + c) {
                                    *d = (*d as f32 * f).round().clamp(0.0, 255.0) as u8;
                                }
                            }
                        }
                    }
                }
            }
            if has_masks {
                let factor = mask_factor(layer, time, transform, rw, rh, scale);
                composite_blend(
                    pixmap.data_mut(),
                    layer_pix.data(),
                    Some(&factor),
                    layer.blend,
                );
            } else {
                composite_blend(pixmap.data_mut(), layer_pix.data(), None, layer.blend);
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

/// Encodes frames into an H.264 MP4 by piping raw RGBA into ffmpeg (which must be on
/// PATH). Desktop only: an Android build would use MediaCodec instead. Returns the
/// number of frames written. Frames whose size does not match are skipped.
pub fn export_mp4(
    path: &str,
    width: u32,
    height: u32,
    fps: f64,
    frames: impl Iterator<Item = Frame>,
) -> Result<usize, String> {
    export_with_ffmpeg(
        path,
        width,
        height,
        fps,
        frames,
        &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18"],
    )
}

/// Encodes frames into a VP9 WebM with an alpha channel (for transparent overlays).
pub fn export_webm(
    path: &str,
    width: u32,
    height: u32,
    fps: f64,
    frames: impl Iterator<Item = Frame>,
) -> Result<usize, String> {
    export_with_ffmpeg(
        path,
        width,
        height,
        fps,
        frames,
        &[
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
            "-b:v",
            "0",
            "-crf",
            "30",
        ],
    )
}

fn export_with_ffmpeg(
    path: &str,
    width: u32,
    height: u32,
    fps: f64,
    frames: impl Iterator<Item = Frame>,
    codec: &[&str],
) -> Result<usize, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    if width == 0 || height == 0 || !fps.is_finite() || fps <= 0.0 {
        return Err("invalid video parameters".to_string());
    }
    let mut args: Vec<String> = [
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgba",
        "-video_size",
        &format!("{width}x{height}"),
        "-framerate",
        &format!("{fps}"),
        "-i",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.extend(codec.iter().map(|s| s.to_string()));
    args.push(path.to_string());
    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start ffmpeg (is it installed?): {e}"))?;
    let mut stdin = child.stdin.take().ok_or("ffmpeg stdin unavailable")?;
    let mut count = 0;
    for frame in frames {
        if frame.width != width || frame.height != height {
            continue;
        }
        if stdin.write_all(&frame.rgba_unmultiplied()).is_err() {
            break;
        }
        count += 1;
    }
    drop(stdin);
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(count)
}

pub fn hit_test(comps: &[Comp], comp: &Comp, time: f64, point: Vec2) -> Option<crate::types::Id> {
    comp.layers
        .iter()
        .rev()
        .find(|l| {
            if !(l.visible_at(time) && l.transform.opacity.at(time) > 0.0) {
                return false;
            }
            let world = world_transform(comp, l, time);
            let Some(inv) = world.invert() else {
                return false; // degenerate (zero scale) layers cover nothing
            };
            let local = inv.apply(point);
            coverage(&l.kind, local, time, comps) > 0.0 && mask_allows(l, local, time)
        })
        .map(|l| l.id)
}
