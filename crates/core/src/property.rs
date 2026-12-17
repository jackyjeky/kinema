//! Animatable properties and keyframes.

use serde::{Deserialize, Serialize};

use crate::types::{seconds_to_tick, Vec2};

/// Values an animatable property can hold: everything that knows how to blend.
/// `Clone` (not `Copy`) so heap values like bezier paths can be keyframed too.
pub trait Animatable: Clone {
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Animatable for f32 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Animatable for Vec2 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Vec2 {
            x: self.x.lerp(&other.x, t),
            y: self.y.lerp(&other.y, t),
        }
    }
}

impl Animatable for [f32; 4] {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        [
            self[0].lerp(&other[0], t),
            self[1].lerp(&other[1], t),
            self[2].lerp(&other[2], t),
            self[3].lerp(&other[3], t),
        ]
    }
}

/// How a key blends into the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interpolation {
    #[default]
    Linear,
    /// The key's value holds until the next key.
    Hold,
    /// Smooth ease in and out (smoothstep).
    Ease,
    /// Cubic bezier easing to the next key, using this key's handles.
    Bezier,
}

/// One keyframe: a value at a layer time (in ticks), and how it blends forward.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key<T> {
    pub time: i64,
    pub value: T,
    pub interpolation: Interpolation,
    /// Optional cubic bezier handles in normalized space [x1,y1,x2,y2] (0..1). Used when interpolation is Bezier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bezier: Option<[f32; 4]>,
}

/// An animatable property: a static value, or a sorted list of keys once it is animated.
/// Keys are kept sorted by time, and one time holds at most one key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Property<T> {
    pub value: T,
    pub keys: Vec<Key<T>>,
}

impl<T: Animatable> Property<T> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            keys: Vec::new(),
        }
    }

    pub fn animated(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The value at `time`: the static value without keys; held before the first key and
    /// after the last; blended between keys by the earlier key's interpolation.
    pub fn at(&self, time_seconds: f64) -> T {
        let time = seconds_to_tick(time_seconds);
        let Some(first) = self.keys.first() else {
            return self.value.clone();
        };
        if time <= first.time {
            return first.value.clone();
        }
        let Some(last) = self.keys.last() else {
            return self.value.clone();
        };
        if time >= last.time {
            return last.value.clone();
        }
        let i = self.keys.partition_point(|k| k.time <= time) - 1;
        let (a, b) = (&self.keys[i], &self.keys[i + 1]);
        let span = b.time - a.time;
        if span <= 0 {
            return b.value.clone();
        }
        let u = ((time - a.time) as f32) / (span as f32);
        match a.interpolation {
            Interpolation::Hold => a.value.clone(),
            Interpolation::Linear => a.value.lerp(&b.value, u),
            Interpolation::Ease => {
                let e = u * u * (3.0 - 2.0 * u);
                a.value.lerp(&b.value, e)
            }
            Interpolation::Bezier => {
                // Handles live on this key; fall back to a classic ease-in-out curve.
                let handles = a.bezier.unwrap_or([0.42, 0.0, 0.58, 1.0]);
                let e = cubic_bezier_ease(u, handles);
                a.value.lerp(&b.value, e)
            }
        }
    }

    /// Sets the static value. An animated property keeps its keys: the value is what it shows
    /// when the keys are removed.
    pub fn set(&mut self, value: T) {
        self.value = value;
    }

    pub fn key_at(&self, time_seconds: f64) -> Option<&Key<T>> {
        let time = seconds_to_tick(time_seconds);
        self.keys.iter().find(|k| k.time == time)
    }

    /// Adds a key at `time` (replacing one already there), keeping the keys sorted.
    /// Replacing an existing key keeps its interpolation and bezier handles.
    pub fn key(&mut self, time_seconds: f64, value: T) {
        let time = seconds_to_tick(time_seconds);
        match self.keys.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => self.keys[i].value = value,
            Err(i) => self.keys.insert(
                i,
                Key {
                    time,
                    value,
                    interpolation: Interpolation::Linear,
                    bezier: None,
                },
            ),
        }
    }

    /// Sets the easing handles (`[x1, y1, x2, y2]`, normalized) of the key at `time` and
    /// switches it to `Bezier` interpolation. `None` clears the handles (back to ease).
    pub fn set_bezier(&mut self, time_seconds: f64, handles: Option<[f32; 4]>) -> bool {
        let time = seconds_to_tick(time_seconds);
        match self.keys.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => {
                self.keys[i].bezier = handles;
                if handles.is_some() {
                    self.keys[i].interpolation = Interpolation::Bezier;
                }
                true
            }
            Err(_) => false,
        }
    }

    /// Sets the interpolation of the key at `time`, if there is one.
    pub fn set_interpolation(&mut self, time_seconds: f64, interp: Interpolation) -> bool {
        let time = seconds_to_tick(time_seconds);
        match self.keys.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => {
                self.keys[i].interpolation = interp;
                true
            }
            Err(_) => false,
        }
    }

    /// Moves the key at `from` to `to` (keeping its value, interpolation and handles).
    /// A key already at `to` is replaced by the moved one. False if there was no key at `from`.
    pub fn move_key(&mut self, from_seconds: f64, to_seconds: f64) -> bool {
        let from = seconds_to_tick(from_seconds);
        let to = seconds_to_tick(to_seconds);
        let Ok(i) = self.keys.binary_search_by_key(&from, |k| k.time) else {
            return false;
        };
        if from == to {
            return true;
        }
        let mut k = self.keys.remove(i);
        k.time = to;
        match self.keys.binary_search_by_key(&to, |k| k.time) {
            Ok(j) => self.keys[j] = k,
            Err(j) => self.keys.insert(j, k),
        }
        true
    }

    /// Removes the key at `time`, if any.
    pub fn remove_key(&mut self, time_seconds: f64) -> bool {
        let time = seconds_to_tick(time_seconds);
        match self.keys.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => {
                self.keys.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// The stopwatch button: adds a key at `time` holding the shown value, or removes it.
    pub fn toggle_key(&mut self, time_seconds: f64) {
        let shown = self.at(time_seconds);
        if self.key_at(time_seconds).is_some() {
            self.remove_key(time_seconds);
        } else {
            self.key(time_seconds, shown);
        }
    }

    /// Sets the property at `time`: with keys, the key at (or nearest to) `time` is written,
    /// inserting one there when none is close; without keys, the static value.
    pub fn write(&mut self, time_seconds: f64, value: T) {
        if self.keys.is_empty() {
            self.value = value;
        } else {
            self.key(time_seconds, value);
        }
    }
}

/// Evaluate a cubic bezier easing curve: solve `x(t) = u` for `t`, then return `y(t)`.
/// Handles are `[x1, y1, x2, y2]` with endpoints fixed at (0,0) and (1,1). `x1`/`x2` are
/// clamped to 0..=1 so `x(t)` stays monotonic; Newton-Raphson with a bisection fallback.
fn cubic_bezier_ease(u: f32, handles: [f32; 4]) -> f32 {
    if u.is_nan() || u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    let x1 = handles[0].clamp(0.0, 1.0);
    let y1 = handles[1];
    let x2 = handles[2].clamp(0.0, 1.0);
    let y2 = handles[3];

    let sample_x = |t: f32| {
        let s = 1.0 - t;
        3.0 * s * s * t * x1 + 3.0 * s * t * t * x2 + t * t * t
    };
    let sample_y = |t: f32| {
        let s = 1.0 - t;
        3.0 * s * s * t * y1 + 3.0 * s * t * t * y2 + t * t * t
    };
    let sample_dx = |t: f32| {
        let s = 1.0 - t;
        3.0 * s * s * x1 + 6.0 * s * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2)
    };

    let mut t = u;
    for _ in 0..8 {
        let err = sample_x(t) - u;
        if err.abs() < 1e-6 {
            return sample_y(t);
        }
        let deriv = sample_dx(t);
        if deriv.abs() < 1e-6 {
            break;
        }
        t -= err / deriv;
        if !t.is_finite() || t < 0.0 || t > 1.0 {
            break;
        }
    }
    // Bisection fallback: x(t) is monotonic for clamped handles.
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    t = u;
    for _ in 0..32 {
        let x = sample_x(t);
        if (x - u).abs() < 1e-6 {
            break;
        }
        if x < u {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    sample_y(t)
}
