//! Bezier paths: the data behind shape/path layers (and later, masks).

use serde::{Deserialize, Serialize};

use crate::property::Animatable;
use crate::types::Vec2;

/// One vertex of a bezier path. Tangents are offsets relative to `pos` (as in After
/// Effects), so moving a vertex carries its handles with it:
/// in-handle point = `pos + in_tangent`, out-handle point = `pos + out_tangent`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BezierVertex {
    pub pos: Vec2,
    pub in_tangent: Vec2,
    pub out_tangent: Vec2,
}

impl BezierVertex {
    pub fn new(pos: Vec2) -> Self {
        Self {
            pos,
            in_tangent: Vec2::ZERO,
            out_tangent: Vec2::ZERO,
        }
    }

    pub fn in_handle(&self) -> Vec2 {
        Vec2::new(
            self.pos.x + self.in_tangent.x,
            self.pos.y + self.in_tangent.y,
        )
    }

    pub fn out_handle(&self) -> Vec2 {
        Vec2::new(
            self.pos.x + self.out_tangent.x,
            self.pos.y + self.out_tangent.y,
        )
    }
}

/// A closed or open bezier path, centred on local (0,0) like the other shapes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BezierPath {
    pub vertices: Vec<BezierVertex>,
    pub closed: bool,
}

impl Default for BezierPath {
    fn default() -> Self {
        Self::rectangle(Vec2::new(320.0, 180.0))
    }
}

impl BezierPath {
    /// An axis-aligned rectangle path of the given size, centred on local (0,0),
    /// corner vertices with zero tangents (straight segments).
    pub fn rectangle(size: Vec2) -> Self {
        let (hx, hy) = (size.x.abs() / 2.0, size.y.abs() / 2.0);
        Self {
            vertices: vec![
                BezierVertex::new(Vec2::new(-hx, -hy)),
                BezierVertex::new(Vec2::new(hx, -hy)),
                BezierVertex::new(Vec2::new(hx, hy)),
                BezierVertex::new(Vec2::new(-hx, hy)),
            ],
            closed: true,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Flatten to a polyline (for hit-testing). Each cubic segment is sampled evenly;
    /// 16 samples per segment is plenty for picking at editor zoom levels.
    pub fn flatten(&self) -> Vec<Vec2> {
        const STEPS: usize = 16;
        let n = self.vertices.len();
        if n == 0 {
            return Vec::new();
        }
        if n == 1 {
            return vec![self.vertices[0].pos];
        }
        let segments = if self.closed { n } else { n - 1 };
        let mut out = Vec::with_capacity(segments * STEPS + 1);
        for i in 0..segments {
            let a = &self.vertices[i];
            let b = &self.vertices[(i + 1) % n];
            let p0 = a.pos;
            let p1 = a.out_handle();
            let p2 = b.in_handle();
            let p3 = b.pos;
            for s in 0..STEPS {
                let t = s as f32 / STEPS as f32;
                let u = 1.0 - t;
                out.push(Vec2::new(
                    u * u * u * p0.x
                        + 3.0 * u * u * t * p1.x
                        + 3.0 * u * t * t * p2.x
                        + t * t * t * p3.x,
                    u * u * u * p0.y
                        + 3.0 * u * u * t * p1.y
                        + 3.0 * u * t * t * p2.y
                        + t * t * t * p3.y,
                ));
            }
        }
        out.push(self.vertices[if self.closed { 0 } else { n - 1 }].pos);
        out
    }
}

impl Animatable for BezierPath {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        // Same topology: blend per-vertex. Different vertex counts cannot morph
        // sensibly here, so switch halfway (deterministic, never panics).
        if self.vertices.len() != other.vertices.len() || self.closed != other.closed {
            return if t < 0.5 { self.clone() } else { other.clone() };
        }
        let blend = |a: Vec2, b: Vec2| Vec2::new(a.x.lerp(&b.x, t), a.y.lerp(&b.y, t));
        Self {
            closed: self.closed,
            vertices: self
                .vertices
                .iter()
                .zip(&other.vertices)
                .map(|(a, b)| BezierVertex {
                    pos: blend(a.pos, b.pos),
                    in_tangent: blend(a.in_tangent, b.in_tangent),
                    out_tangent: blend(a.out_tangent, b.out_tangent),
                })
                .collect(),
        }
    }
}
