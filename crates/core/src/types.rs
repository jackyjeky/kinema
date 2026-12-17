//! Core scalar/vector types.

use serde::{Deserialize, Serialize};

pub type Id = u64;

/// Time in fixed ticks (60_000 ticks per second).
pub type Tick = i64;
pub const TICKS_PER_SECOND: i64 = 60_000;

pub fn seconds_to_tick(seconds: f64) -> Tick {
    (seconds * TICKS_PER_SECOND as f64).round() as Tick
}

pub fn tick_to_seconds(tick: Tick) -> f64 {
    tick as f64 / TICKS_PER_SECOND as f64
}

/// A 2D point or offset (composition pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}
