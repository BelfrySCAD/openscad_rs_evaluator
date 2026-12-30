//! How many pieces a curve is drawn with: what `$fn`, `$fe`, `$fa` and `$fs` mean.

use crate::csg_node::CsgParams;
use crate::eval_context::EvalContext;
use crate::geom::{SimplePolygon, Vec2};
use crate::value::Value;
use manifold_rust::linalg::length_2;
use std::f64::consts::PI;

const MIN_FRAGMENT_SIZE: f64 = 0.01;
const MIN_RADIUS: f64 = 1.0 / 1048576.0;
/// `$fe / r` from which an error that large allows no more than 5 segments.
const FE_FIVE_SEGMENT_RATIO: f64 = 0.1909830056;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Discretizer {
    pub fn_: f64,
    pub fe: f64,
    pub fa: f64,
    pub fs: f64,
}
impl Default for Discretizer {
    fn default() -> Self {
        Discretizer { fn_: 0.0, fe: 0.0, fa: 12.0, fs: 2.0 }
    }
}

/// Unlike f64::max and f64::min, the first value wins when either one is NaN.
fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}
fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
fn min_twist_slices(twist_degrees: f64) -> f64 {
    max((twist_degrees / 120.0).ceil(), 1.0)
}

impl Discretizer {
    /// `warn` is told of each setting that is out of range.
    pub fn from_ctx(ctx: &EvalContext, mut warn: impl FnMut(&str)) -> Discretizer {
        // A setting that is no number counts as 0.
        let read = |name, default| ctx.dyn_.find(name).map_or(default, |v: Value| v.as_num().unwrap_or(0.0));
        let mut d = Discretizer {
            fn_: read("$fn", 0.0),
            fe: read("$fe", 0.0),
            fa: read("$fa", 12.0),
            fs: read("$fs", 2.0),
        };
        if d.fn_ < 0.0 {
            warn("$fn negative - setting to 0");
            d.fn_ = 0.0;
        }
        if d.fe < 0.0 {
            warn("$fe negative - setting to 0");
            d.fe = 0.0;
        }
        if d.fs < MIN_FRAGMENT_SIZE {
            warn("$fs too small - clamping to 0.010000");
            d.fs = MIN_FRAGMENT_SIZE;
        }
        if d.fa < MIN_FRAGMENT_SIZE {
            warn("$fa too small - clamping to 0.010000");
            d.fa = MIN_FRAGMENT_SIZE;
        }
        d
    }
    pub fn from_params(params: &CsgParams) -> Discretizer {
        let read = |name, default| params.get(name).and_then(Value::as_num).unwrap_or(default);
        Discretizer { fn_: read("fn", 0.0), fe: read("fe", 0.0), fa: read("fa", 12.0), fs: read("fs", 2.0) }
    }
    pub fn store(&self, params: &mut CsgParams) {
        for (name, v) in [("fn", self.fn_), ("fe", self.fe), ("fa", self.fa), ("fs", self.fs)] {
            params.insert(name, Value::Num(v));
        }
    }

    /// The segments of an arc; `None` when its radius is nothing or a setting is infinite.
    pub fn circular(&self, r: f64, angle_degrees: f64) -> Option<i32> {
        if r < MIN_RADIUS || !self.fn_.is_finite() || !angle_degrees.is_finite() {
            return None;
        }
        let share = angle_degrees.abs() / 360.0;
        let full = if self.fn_ > 0.0 {
            max(self.fn_, 3.0).ceil()
        } else if !self.fe.is_finite() {
            return None;
        } else if self.fe >= MIN_RADIUS {
            let ratio = self.fe / r;
            if ratio >= FE_FIVE_SEGMENT_RATIO {
                5.0
            } else {
                let cap = max(min(360.0 / MIN_FRAGMENT_SIZE, 2.0 * PI * r / MIN_FRAGMENT_SIZE), 5.0);
                min(cap, PI / (1.0 - ratio).acos())
            }
        } else {
            max(min(360.0 / self.fa, 2.0 * PI * r / self.fs), 5.0).ceil()
        };
        Some(max(1.0, (full * share).ceil()) as i32)
    }

    /// The slices of a twisted extrusion.
    pub fn helix_slices(&self, r_sqr: f64, height: f64, twist_degrees: f64) -> Option<i32> {
        let r = r_sqr.sqrt();
        let twist = twist_degrees.abs();
        if r < MIN_RADIUS || !self.fn_.is_finite() || height.is_nan() || twist.is_nan() {
            return None;
        }
        let least = min_twist_slices(twist);
        if self.fn_ > 0.0 {
            return Some(max((twist / 360.0 * self.fn_).ceil(), least) as i32);
        }
        if self.fe > 0.0 {
            if self.fe >= r {
                return Some(least as i32);
            }
            let step = 2.0 * (PI - (self.fe / r - 1.0).acos());
            return Some(max((deg_to_rad(twist) / step).ceil(), least) as i32);
        }
        let turn = deg_to_rad(twist);
        let helix = turn * (r_sqr + (height / turn) * (height / turn)).sqrt();
        Some(max(min((twist / self.fa).ceil(), (helix / self.fs).ceil()), least) as i32)
    }

    /// The slices of an extrusion that is twisted and scaled alike in x and y.
    pub fn conical_helix_slices(&self, r_sqr: f64, height: f64, twist_degrees: f64, scale: f64) -> Option<i32> {
        let r = r_sqr.sqrt();
        let twist = twist_degrees.abs();
        if r < MIN_RADIUS || !self.fn_.is_finite() {
            return None;
        }
        let least = min_twist_slices(twist);
        if self.fn_ > 0.0 {
            return Some(max((twist * self.fn_ / 360.0).ceil(), least) as i32);
        }
        // Seen from above it is a piece of an Archimedean spiral.
        let turn = deg_to_rad(twist);
        let end = if scale > 1.0 { turn * scale / (scale - 1.0) } else { turn / (1.0 - scale) };
        let begin = end - turn;
        let a = r / end;
        let arc_length = |t: f64| 0.5 * a * (t * (1.0 + t * t).sqrt() + t.asinh());
        let flat = arc_length(end) - arc_length(begin);
        let length = (flat * flat + height * height).sqrt();
        Some(max(min((twist / self.fa).ceil(), (length / self.fs).ceil()), least) as i32)
    }

    /// The slices of an extrusion scaled differently in x and y, whose sides are then not flat.
    pub fn diagonal_slices(&self, delta_sqr: f64, height: f64) -> Option<i32> {
        if delta_sqr.sqrt() < MIN_RADIUS || !self.fn_.is_finite() {
            return None;
        }
        if self.fn_ > 0.0 {
            return Some(max(self.fn_.trunc(), 1.0) as i32);
        }
        Some(max(((delta_sqr + height * height).sqrt() / self.fs).ceil(), 1.0) as i32)
    }

    /// The outline with points added on its edges, so that a twist bends them. `segments`: how many
    /// edges to make at most, or 0 to go by the settings.
    pub fn split_outline(
        &self,
        outline: &SimplePolygon,
        twist_degrees: f64,
        (scale_x, scale_y): (f64, f64),
        slices: u32,
        segments: u32,
    ) -> SimplePolygon {
        let n = outline.len();
        let edges = || (0..n).map(|i| (outline[i], outline[(i + 1) % n]));
        // The longest an edge gets in any slice.
        let longest = |edge: Vec2| {
            if scale_x == scale_y {
                return length_2(edge) * max(scale_x, 1.0);
            }
            (0..=slices).fold(0.0, |longest, j| {
                let t = if slices > 0 { f64::from(j) / f64::from(slices) } else { 0.0 };
                let (s, c) = deg_to_rad(-twist_degrees * t).sin_cos();
                let turned = Vec2::new(c * edge.x - s * edge.y, s * edge.x + c * edge.y);
                let scaled =
                    Vec2::new(turned.x * (1.0 + (scale_x - 1.0) * t), turned.y * (1.0 + (scale_y - 1.0) * t));
                max(longest, length_2(scaled))
            })
        };
        let lengths: Vec<f64> = edges().map(|(a, b)| longest(b - a)).collect();
        let pieces = if segments > 0 {
            pieces_for_target(&lengths, segments as usize)
        } else if self.fn_ > 0.0 {
            pieces_for_target(&lengths, max(self.fn_.trunc(), 3.0) as u32 as usize)
        } else {
            let full = (360.0 / self.fa).ceil();
            if n as f64 >= full {
                return outline.clone();
            }
            let pieces: Vec<u32> = lengths.iter().map(|l| (l / self.fs).ceil() as u32).collect();
            if pieces.iter().map(|p| f64::from(*p)).sum::<f64>() >= full {
                pieces_for_target(&lengths, full as u32 as usize)
            } else {
                pieces
            }
        };
        let split = |((a, b), pieces): ((Vec2, Vec2), u32)| {
            (0..pieces).map(move |k| a + (b - a) * (f64::from(k) / f64::from(pieces)))
        };
        edges().zip(pieces).flat_map(split).collect()
    }
}

fn deg_to_rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// Shares `target` pieces out among edges, always to the longest pieces, equal ones together.
fn pieces_for_target(lengths: &[f64], target: usize) -> Vec<u32> {
    let mut pieces = vec![1; lengths.len()];
    if lengths.is_empty() || lengths.len() >= target {
        return pieces;
    }
    let mut total = pieces.len();
    loop {
        let size: Vec<f64> = lengths.iter().zip(&pieces).map(|(l, n)| l / (f64::from(*n) + 0.5)).collect();
        let longest = size.iter().fold(0.0, |a, b| max(a, *b));
        let group: Vec<usize> = (0..size.len()).filter(|i| size[*i] >= 0.999 * longest).collect();
        if total + group.len() > target {
            return pieces;
        }
        group.iter().for_each(|i| pieces[*i] += 1);
        total += group.len();
    }
}

/// [$fn, $fa, $fs] as a .csg file has them. It knows no `$fe`: the count that came of it is `$fn`.
pub fn written_settings(ctx: &EvalContext, segs: i32) -> Value {
    let d = Discretizer::from_ctx(ctx, |_| {});
    let fn_ = if d.fn_ == 0.0 && d.fe > 0.0 { f64::from(segs) } else { d.fn_ };
    Value::nums([fn_, d.fa, d.fs])
}
/// The segments of a full circle, at least 3.
pub fn fn_segments_from_ctx(ctx: &EvalContext, r: f64, warn: impl FnMut(&str)) -> i32 {
    Discretizer::from_ctx(ctx, warn).circular(r, 360.0).unwrap_or(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_edges_have_no_pieces() {
        assert!(pieces_for_target(&[], 5).is_empty());
        assert_eq!(pieces_for_target(&[1.0, 3.0], 5), [1, 4]);
    }
}
