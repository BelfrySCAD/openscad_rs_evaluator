//! linear_extrude(), rotate_extrude(), projection() and offset().

use super::booleans::{split_by_role, to_section};
use super::control::combine_bodies;
use super::offset3d::{offset3d, Offset3DMode};
use super::prelude::*;
use super::{eval_block, WrapParams};
use crate::segments::{fn_segments_from_ctx, written_settings, Discretizer};
use clipper2_rust::{FillRule, JoinType};
use manifold_rust::manifold::Manifold;
use manifold_rust::polygon::triangulate;
use manifold_rust::types::{cosd, sind};
use std::f64::consts::PI;

fn finite(v: &Value) -> Option<f64> {
    v.as_num().filter(|n| n.is_finite())
}
fn finite_vec<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let items = v.as_list()?;
    let read: Vec<f64> = items.iter().map_while(finite).collect();
    read.try_into().ok().filter(|_| items.len() == N)
}

/// The profile at many places one after the other, joined by walls into a solid.
struct Sweep<'a> {
    profile: &'a Polygons,
    rings: usize,
    /// The last ring joins the first, so there are no end faces.
    closed: bool,
    /// The faces have to be turned round to point outwards.
    inverted: bool,
}
impl Sweep<'_> {
    /// `place`: where a point of the profile is in a ring. `split_a0_b1`: for a wall between two
    /// rings, given the slice, the contour and the corners [a0, b0, a1, b1], which diagonal it gets.
    fn build(
        &self,
        place: impl Fn(usize, Vec2) -> Vec3,
        split_a0_b1: impl Fn(usize, usize, [Vec3; 4]) -> bool,
    ) -> Solid {
        let n: usize = self.profile.iter().map(Vec::len).sum();
        let ring = |r| self.profile.iter().flatten().map(move |p| (r, *p));
        let points: Vec<Vec3> = (0..self.rings).flat_map(ring).map(|(r, p)| place(r, p)).collect();
        let mut tris = vec![];
        let mut add = |[a, b, c]: [usize; 3]| {
            tris.extend((if self.inverted { [a, c, b] } else { [a, b, c] }).map(|v| v as u64));
        };
        if !self.closed {
            let top = n * (self.rings - 1);
            for t in triangulate(self.profile, -1.0, true) {
                let [x, y, z] = [t.x, t.y, t.z].map(|v| v as usize);
                add([x, z, y]);
                add([top + x, top + y, top + z]);
            }
        }
        let mut first = 0;
        for (c, contour) in self.profile.iter().enumerate() {
            for s in 0..if self.closed { self.rings } else { self.rings - 1 } {
                let (lower, upper) = (s * n + first, (s + 1) % self.rings * n + first);
                for i in 0..contour.len() {
                    let j = (i + 1) % contour.len();
                    let [a0, b0, a1, b1] = [lower + i, lower + j, upper + i, upper + j];
                    if split_a0_b1(s, c, [a0, b0, a1, b1].map(|v| points[v])) {
                        add([a0, b0, b1]);
                        add([a0, b1, a1]);
                    } else {
                        add([a0, b0, a1]);
                        add([b0, b1, a1]);
                    }
                }
            }
            first += contour.len();
        }
        let vert_properties = points.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
        Solid::from_mesh64(&MeshGL64 { num_prop: 3, vert_properties, tri_verts: tris, ..Default::default() })
    }
}

fn is_counter_clockwise(contour: &SimplePolygon) -> bool {
    let edge = |(i, a): (usize, &Vec2)| {
        let b = contour[(i + 1) % contour.len()];
        a.x * b.y - b.x * a.y
    };
    contour.iter().enumerate().map(edge).sum::<f64>() > 0.0
}
fn extrude_twisted(polys: &Polygons, height: f64, slices: usize, twist: f64, [scale_x, scale_y]: [f64; 2]) -> Solid {
    let place = |ring, p: Vec2| {
        let t = ring as f64 / slices as f64;
        let angle = -twist * t * PI / 180.0;
        let (s, c) = (angle.sin(), angle.cos());
        Vec3::new(
            (c * p.x - s * p.y) * (1.0 + (scale_x - 1.0) * t),
            (s * p.x + c * p.y) * (1.0 + (scale_y - 1.0) * t),
            height * t,
        )
    };
    let outer: Vec<bool> = polys.iter().map(is_counter_clockwise).collect();
    let pinched_top = scale_x == 0.0 || scale_y == 0.0;
    let split = |slice, contour: usize, [a0, b0, a1, b1]: [Vec3; 4]| {
        let (l1, l2) = (length(b1 - a0), length(a1 - b0));
        // Of two that are as good as equal, the one that bends with the twist.
        let equal = 2.0 * (l1 - l2).abs() * 1e5 <= l1 + l2;
        let shorter = if equal { outer[contour] == (twist > 0.0) } else { l1 < l2 };
        shorter != (pinched_top && slice == slices - 1)
    };
    Sweep { profile: polys, rings: slices + 1, closed: false, inverted: false }.build(place, split)
}

/// How far a linear_extrude() goes, from its `v` and `height`.
fn extrude_vector(ev: &mut Evaluator, args: &CallArgs, pos: Option<&Position>) -> [f64; 3] {
    let mut dir = [0.0, 0.0, 1.0];
    let mut len = 100.0;
    let v = args.get(1, "v");
    if !v.is_undef() {
        match finite_vec(&v) {
            Some(v) => dir = v,
            None => ev.emit_warning("ERROR: v when specified should be a 3d vector.".into()),
        }
        len = 1.0;
    }
    let height = args.get_or_alias(ev, pos, 0, ("height", "h"), Value::Undef);
    if !height.is_undef() {
        len = finite(&height).unwrap_or_else(|| {
            ev.emit_warning("ERROR: height when specified should be a number.".into());
            100.0
        });
        let norm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if norm > 0.0 {
            dir = dir.map(|c| c / norm);
        }
    }
    let dir = dir.map(|c| c * len);
    if dir[2] > 0.0 { dir } else { [0.0; 3] }
}
/// `slices` or `segments`, a whole number of at least `least`; undef when it is not given or bad.
fn read_count(ev: &mut Evaluator, v: &Value, name: &str, least: f64, pos: Option<&Position>) -> Value {
    let problem = match v {
        Value::Undef => return Value::Undef,
        Value::Num(n) if n.is_finite() => return Value::Num(n.trunc().max(least)),
        Value::Num(_) => "argument cannot be infinite or nan".into(),
        _ => format!("Invalid type: expected number, found {}", osc_type_name(v)),
    };
    ev.warn(&format!("linear_extrude(..., {name}={}) {problem}", fmt_value(v)), pos);
    Value::Undef
}
pub fn linear_extrude_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let [x, y, height] = extrude_vector(ev, &args, pos);
    let slices = read_count(ev, &args.get(5, "slices"), "slices", 1.0, pos);
    let segments = read_count(ev, &args.get(6, "segments"), "segments", 0.0, pos);
    let scale = args.get(2, "scale");
    let [scale_x, scale_y] = match finite(&scale).map(|s| [s; 2]).or_else(|| finite_vec(&scale)) {
        Some(s) => s,
        None => {
            if !scale.is_undef() {
                let text = format!("linear_extrude(..., scale={}) could not be converted", fmt_value(&scale));
                ev.warn(&text, pos);
            }
            [1.0; 2]
        }
    }
    .map(|s| s.max(0.0)); // below zero counts as zero, as in OpenSCAD
    let shear = |by: f64| Value::Num(if height > 0.0 { by / height } else { 0.0 });
    let mut params = CsgParams::from([
        ("height", Value::Num(height)),
        ("shear_x", shear(x)),
        ("shear_y", shear(y)),
        ("center", Value::Bool(args.get(3, "center").as_bool() == Some(true))),
        ("twist", Value::Num(finite(&args.get(4, "twist")).unwrap_or(0.0))),
        ("slices", slices),
        ("segments", segments),
        ("scale_x", Value::Num(scale_x)),
        ("scale_y", Value::Num(scale_y)),
        ("color", color_to_value(&inner.color)),
    ]);
    Discretizer::from_ctx(&inner, |m| ev.warn(m, pos)).store(&mut params);
    Ok((params, inner))
}
pub fn resolve_linear_extrude(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = linear_extrude_params(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(params)
}

fn num(params: &CsgParams, name: &str) -> f64 {
    param(params, name).as_num().unwrap()
}
/// How many slices a twist or a scale needs by the settings.
fn default_slices(disc: &Discretizer, polys: &Polygons, height: f64, twist: f64, [sx, sy]: [f64; 2]) -> i32 {
    let (mut r_sqr, mut delta_sqr) = (0.0_f64, 0.0_f64);
    for p in polys.iter().flatten() {
        let delta = Vec2::new(p.x - sx * p.x, p.y - sy * p.y);
        r_sqr = r_sqr.max(p.x * p.x + p.y * p.y);
        delta_sqr = delta_sqr.max(delta.x * delta.x + delta.y * delta.y);
    }
    let least = (twist / 120.0).ceil().max(1.0) as i32;
    let helix = || disc.helix_slices(r_sqr, height, twist).unwrap_or(least);
    let diagonal = || disc.diagonal_slices(delta_sqr, height).unwrap_or(1);
    match (twist != 0.0, sx != sy) {
        (true, true) => diagonal().max(helix()),
        (true, false) if sx == 1.0 => helix(),
        (true, false) => disc.conical_helix_slices(r_sqr, height, twist, sx).unwrap_or(least),
        (false, true) => diagonal(),
        (false, false) => 1,
    }
}
pub fn generate_linear_extrude(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let Some(section) = to_section(&flatten_bodies(children)).filter(|s| !s.is_empty()) else { return Ok(vec![]) };
    let [height, twist, scale_x, scale_y] = ["height", "twist", "scale_x", "scale_y"].map(|name| num(params, name));
    let scale = [scale_x, scale_y];
    let disc = Discretizer::from_params(params);
    let mut polys = section.polygons().clone();
    let slices = match param(params, "slices").as_num() {
        Some(given) => given as i32,
        None => default_slices(&disc, &polys, height, twist, scale),
    };
    let bent = twist != 0.0 || scale_x != scale_y;
    let segments = param(params, "segments").as_num();
    if segments.map_or(bent, |s| s > 0.0) {
        for contour in &mut polys {
            let segments = segments.unwrap_or(0.0) as u32;
            *contour = disc.split_outline(contour, twist, (scale_x, scale_y), slices as u32, segments);
        }
    }
    let mut body = if bent && height > 0.0 {
        extrude_twisted(&polys, height, slices as usize, twist, scale)
    } else {
        Manifold::extrude(&polys, height, slices - 1, -twist, Vec2::new(scale_x, scale_y)).into()
    };
    let moved = |z: Vec3, w: Vec3| Mat3x4 { z, w, ..NO_TURN };
    if param(params, "center").as_bool().unwrap() {
        body = body.transform(&moved(NO_TURN.z, Vec3::new(0.0, 0.0, -height / 2.0)));
    }
    let [shear_x, shear_y] = ["shear_x", "shear_y"].map(|name| num(params, name));
    if shear_x != 0.0 || shear_y != 0.0 {
        body = body.transform(&moved(Vec3::new(shear_x, shear_y, 1.0), NO_TURN.w));
    }
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}

pub fn rotate_extrude_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let disc = Discretizer::from_ctx(&inner, |m| ev.warn(m, pos));
    let given_angle = finite(&args.get_or_alias(ev, pos, 0, ("angle", "a"), Value::Undef));
    let given_start = finite(&args.get(1, "start"));
    let angle = given_angle.filter(|a| *a > -360.0 && *a <= 360.0).unwrap_or(360.0);
    let start = given_start.unwrap_or(if given_angle.is_some() { 0.0 } else { 180.0 });
    if given_angle.is_none() && given_start.is_none() && disc.fn_.trunc() % 2.0 == 1.0 {
        let text = "DEPRECATED: In future releases, rotational extrusion without \"angle\" will start at zero, \
                    the +X axis.  Set start=180 to explicitly start on the -X axis.";
        ev.emit_warning(text.into());
    }
    let mut params = CsgParams::from([
        ("angle", Value::Num(angle)),
        ("start", Value::Num(start)),
        ("color", color_to_value(&inner.color)),
    ]);
    disc.store(&mut params);
    Ok((params, inner))
}
pub fn resolve_rotate_extrude(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = rotate_extrude_params(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(params)
}
pub fn generate_rotate_extrude(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let Some(section) = to_section(&flatten_bodies(children)).filter(|s| !s.is_empty()) else { return Ok(vec![]) };
    let (mut angle, mut start) = (num(params, "angle"), num(params, "start"));
    if angle == 0.0 {
        return Ok(vec![]);
    }
    let bounds = section.bounds();
    let (x_min, x_max) = (bounds.min.x.min(0.0), bounds.max.x.max(0.0));
    if x_min < 0.0 && x_max > 0.0 {
        ev.emit_warning(format!(
            "ERROR: Children of rotate_extrude() may not lie across the Y axis \
             (Range of X coords for all children [{x_min:.2} : {x_max:.2}])"
        ));
        return Ok(vec![]);
    }
    let by_angle = || ((angle.abs() / 360.0 * 3.0).floor() as i32).max(1);
    let sections = Discretizer::from_params(params).circular(x_max - x_min, angle.abs()).unwrap_or_else(by_angle);
    if angle < 0.0 {
        start += angle;
        angle = -angle;
    }
    let mut profile = section.polygons().clone();
    if x_min < 0.0 {
        start += 180.0;
        for contour in &mut profile {
            contour.iter_mut().for_each(|p| p.x = -p.x);
            contour.reverse();
        }
    }
    let closed = angle >= 360.0;
    let step = angle / f64::from(sections);
    let place = |ring, p: Vec2| {
        let theta = start + step * ring as f64;
        Vec3::new(p.x * cosd(theta), p.x * sind(theta), p.y)
    };
    let rings = sections as usize + usize::from(!closed);
    let shorter = |_, _, [a0, b0, a1, b1]: [Vec3; 4]| length(b1 - a0) <= length(a1 - b0);
    let body = Sweep { profile: &profile, rings, closed, inverted: true }.build(place, shorter);
    if body.is_empty() {
        return Ok(vec![]);
    }
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}

pub fn projection_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    Ok((CsgParams::from([("cut", Value::Bool(args.get(0, "cut").as_bool() == Some(true)))]), inner))
}
pub fn resolve_projection(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = projection_params(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(params)
}
pub fn generate_projection(
    _: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let mut bodies = flatten_bodies(children);
    bodies.retain(|b| b.body.is_some() && !b.is_modifier_ghost());
    if bodies.is_empty() {
        return Ok(vec![]);
    }
    let ColoredBody { body, color, .. } = combine_bodies(&bodies);
    let body = body.unwrap_or_default();
    let cut = param(params, "cut").as_bool().unwrap();
    let polys = if cut { body.as_impl().slice(0.0) } else { body.as_impl().project() };
    Ok(vec![ColoredBody { color, ..ColoredBody::flat(Section::new(&polys, FillRule::Positive)) }])
}

pub fn offset_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let (r, delta) = (args.get(0, "r").as_num(), args.get(1, "delta").as_num());
    if r.is_some() && delta.is_some() {
        ev.warn("Ignoring \"delta\" argument as \"r\" is defined too.", Some(call.position()));
    }
    let join = match (r, delta) {
        (None, Some(_)) if args.get(2, "chamfer").as_bool() == Some(true) => "square",
        (None, Some(_)) => "miter",
        _ => "round",
    };
    let delta = r.or(delta).unwrap_or(1.0);
    let segs = fn_segments_from_ctx(&inner, delta.abs(), |_| {});
    let params = CsgParams::from([
        ("delta", Value::Num(delta)),
        ("join", join.into()),
        ("segs", Value::Num(f64::from(segs))),
        ("$disc", written_settings(&inner, segs)),
        ("color", color_to_value(&inner.color)),
    ]);
    Ok((params, inner))
}
pub fn resolve_offset(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = offset_params(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(params)
}
pub fn generate_offset(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let bodies = flatten_bodies(children);
    let (delta, segs) = (num(params, "delta"), num(params, "segs") as i32);
    let (join, mode) = match &**param(params, "join").as_str().unwrap() {
        "round" => (JoinType::Round, Offset3DMode::Round),
        "square" => (JoinType::Square, Offset3DMode::Chamfer),
        _ => (JoinType::Miter, Offset3DMode::Delta),
    };
    let color = value_to_color(param(params, "color"));
    let split = split_by_role(bodies.clone());
    let solids: Vec<Solid> = split.foreground.into_iter().filter_map(|b| b.body).filter(|b| !b.is_empty()).collect();
    if !solids.is_empty() {
        let mut out = vec![];
        if delta.is_finite() {
            let result = offset3d(&Solid::batch(OpType::Add, solids), delta, mode, segs);
            if !result.is_empty() {
                out.push(ColoredBody { color, ..ev.tag_generated(result, node, &Value::Undef) });
            }
        }
        out.extend([split.background, split.highlight, split.show_only, split.display_only].into_iter().flatten());
        return Ok(out);
    }
    let Some(section) = to_section(&bodies).filter(|_| delta.is_finite()) else { return Ok(vec![]) };
    const MITER_LIMIT: f64 = 1e6; // Corners stay sharp.
    let grown = section.offset(delta, join, MITER_LIMIT, segs);
    Ok(vec![ColoredBody { color, ..ColoredBody::flat(Section::new(grown.polygons(), FillRule::Positive)) }])
}
