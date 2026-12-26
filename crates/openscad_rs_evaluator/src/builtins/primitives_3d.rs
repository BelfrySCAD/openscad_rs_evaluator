//! cube(), sphere(), cylinder() and polyhedron().

pub use super::polyhedron::*;
use super::prelude::*;
use super::sphere_mesh::sphere_mesh;
use crate::segments::{fn_segments_from_ctx, written_settings};
use manifold_rust::manifold::Manifold;

/// A radius given as itself or as a diameter; the diameter wins. What is no number is not given.
pub fn lookup_radius(
    ev: &mut Evaluator,
    args: &CallArgs,
    r_pos: Option<usize>,
    d_pos: Option<usize>,
    r: &str,
    d: &str,
    pos: Option<&Position>,
) -> Option<f64> {
    let radius = args.get(r_pos, r).as_num();
    let Some(diameter) = args.get(d_pos, d).as_num() else { return radius };
    if radius.is_some() {
        ev.warn(&format!("Ignoring radius argument \"{r}\" as diameter \"{d}\" is defined too."), pos);
    }
    Some(diameter / 2.0)
}

fn num(params: &CsgParams, name: &str) -> f64 {
    param(params, name).as_num().unwrap()
}
fn positive(x: f64) -> bool {
    x > 0.0 && x.is_finite()
}

pub fn resolve_cube(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let arg = args.get(0, "size");
    let mut size = [1.0; 3];
    match &arg {
        Value::Undef => {}
        Value::Num(n) => size = [*n; 3],
        _ => {
            let items = arg.as_list().filter(|l| l.len() == 3).map_or(&[][..], |l| l);
            let read: Vec<f64> = items.iter().map_while(Value::as_num).collect();
            size[..read.len()].copy_from_slice(&read);
            if read.len() < 3 {
                let text = format!(
                    "Unable to convert cube(size={}, ...) parameter to a number or a vec3 of numbers",
                    fmt_value(&arg)
                );
                ev.warn(&text, Some(call.position()));
            }
        }
    }
    Ok(CsgParams::from([
        ("size", Value::nums(size)),
        ("center", Value::Bool(args.get(1, "center").as_bool() == Some(true))),
        ("color", color_to_value(&inner.color)),
    ]))
}
pub fn generate_cube(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let size = param(params, "size").as_list().unwrap();
    let [x, y, z] = [0, 1, 2].map(|i| size[i].as_num().unwrap());
    let center = param(params, "center").as_bool().unwrap();
    let valid = [x, y, z].into_iter().all(positive);
    let body = if valid { Manifold::cube(Vec3::new(x, y, z), center).into() } else { Solid::default() };
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}

pub fn resolve_sphere(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let r = lookup_radius(ev, &args, Some(0), Some(1), "r", "d", pos).unwrap_or(1.0);
    let mut style = SharedString::from("orig");
    match args.get(2, "style") {
        Value::Undef => {}
        Value::Str(s) if ["orig", "aligned", "stagger", "octa", "icosa"].contains(&&*s) => style = s,
        Value::Str(s) => {
            let text = format!("sphere: unknown style \"{s}\"; expected one of orig, aligned, stagger, octa, icosa");
            ev.warn(&text, pos);
        }
        _ => ev.warn("sphere: style must be a string", pos),
    }
    let segs = fn_segments_from_ctx(&inner, r, |m| ev.warn(m, pos));
    Ok(CsgParams::from([
        ("style", Value::Str(style)),
        ("r", Value::Num(r)),
        ("segs", Value::Num(f64::from(segs))),
        ("$disc", written_settings(&inner, segs)),
        ("color", color_to_value(&inner.color)),
    ]))
}
pub fn generate_sphere(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let r = num(params, "r");
    let body = if positive(r) {
        Solid::from_mesh64(&sphere_mesh(param(params, "style").as_str().unwrap(), r, num(params, "segs") as usize))
    } else {
        Solid::default()
    };
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}

pub fn resolve_cylinder(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let r = lookup_radius(ev, &args, Some(4), Some(5), "r", "d", pos);
    let bottom = lookup_radius(ev, &args, Some(1), Some(6), "r1", "d1", pos);
    let top = lookup_radius(ev, &args, Some(2), Some(7), "r2", "d2", pos);
    if r.is_some() && (bottom.is_some() || top.is_some()) {
        ev.warn("Cylinder parameters ambiguous", pos);
    }
    let r1 = bottom.or(r).unwrap_or(1.0);
    let r2 = top.or(r).unwrap_or(1.0);
    let segs = fn_segments_from_ctx(&inner, if r1 < r2 { r2 } else { r1 }, |m| ev.warn(m, pos));
    Ok(CsgParams::from([
        ("h", Value::Num(args.get(0, "h").as_num().unwrap_or(1.0))),
        ("r1", Value::Num(r1)),
        ("r2", Value::Num(r2)),
        ("center", Value::Bool(args.get(3, "center").as_bool() == Some(true))),
        ("segs", Value::Num(f64::from(segs))),
        ("$disc", written_settings(&inner, segs)),
        ("color", color_to_value(&inner.color)),
    ]))
}
pub fn generate_cylinder(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let [h, r1, r2] = ["h", "r1", "r2"].map(|name| num(params, name));
    let center = param(params, "center").as_bool().unwrap();
    let radius = |r: f64| r >= 0.0 && r.is_finite();
    let body = if positive(h) && radius(r1) && radius(r2) && (r1 > 0.0 || r2 > 0.0) {
        Manifold::cylinder_centered(h, r1, r2, num(params, "segs") as i32, center).into()
    } else {
        Solid::default()
    };
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}
