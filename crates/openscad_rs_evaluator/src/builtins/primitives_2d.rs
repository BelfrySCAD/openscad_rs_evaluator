//! circle(), square() and polygon().

use super::prelude::*;
use crate::segments::{fn_segments_from_ctx, written_settings};
use clipper2_rust::FillRule;
use manifold_rust::cross_section::CrossSection;

/// A radius given as itself or as a diameter; the diameter wins. What is no number is not given.
pub(crate) fn lookup_radius(
    ev: &mut Evaluator,
    args: &CallArgs,
    (r_pos, r_name): (usize, &str),
    (d_pos, d_name): (usize, &str),
    pos: Option<&Position>,
) -> Option<f64> {
    let r = args.get(r_pos, r_name).as_num();
    let Some(d) = args.get(d_pos, d_name).as_num() else { return r };
    if r.is_some() {
        ev.warn(&format!("Ignoring radius argument \"{r_name}\" as diameter \"{d_name}\" is defined too."), pos);
    }
    Some(d / 2.0)
}

/// The `paths` of a polygon() or the `faces` of a polyhedron(), without what is no index of a point.
pub(crate) fn read_index_lists(
    ev: &mut Evaluator,
    lists: &List,
    list_name: &str,
    point_count: usize,
    pos: Option<&Position>,
) -> Vec<Vec<usize>> {
    let mut result = vec![];
    for (i, entry) in lists.iter().enumerate() {
        let Some(indices) = entry.as_list() else {
            let entry = fmt_value(entry);
            ev.non_fatal_error(&format!("Unable to convert {list_name}[{i}] = {entry} to a vector of numbers"), pos);
            continue;
        };
        let mut kept = vec![];
        for (k, v) in indices.iter().enumerate() {
            let Some(n) = v.as_num() else {
                let v = fmt_value(v);
                ev.non_fatal_error(&format!("Unable to convert {list_name}[{i}][{k}] = {v} to a number"), pos);
                continue;
            };
            let index = n as u64;
            if index >= point_count as u64 {
                ev.warn(&format!("Point index {index} is out of bounds (from {list_name}[{i}][{k}])"), pos);
                continue;
            }
            kept.push(index as usize);
        }
        result.push(kept);
    }
    result
}

/// The coordinates of `points`, with 0 for those that are left out. A bad point becomes the origin,
/// so that the indices of those after it hold.
pub(crate) fn read_points<const N: usize>(
    ev: &mut Evaluator,
    points: &Value,
    min_coords: usize,
    pos: Option<&Position>,
) -> Option<Vec<[f64; N]>> {
    let Some(items) = points.as_list() else {
        let points = fmt_value(points);
        ev.non_fatal_error(&format!("Unable to convert points = {points} to a vector of coordinates"), pos);
        return None;
    };
    let read = |item: &Value| {
        let coords = item.as_list().filter(|c| (min_coords..=N).contains(&c.len()))?;
        let mut point = [0.0; N];
        for (to, c) in point.iter_mut().zip(coords.iter()) {
            *to = c.as_num().filter(|n| n.is_finite())?;
        }
        Some(point)
    };
    let mut out = vec![];
    for (i, item) in items.iter().enumerate() {
        out.push(read(item).unwrap_or_else(|| {
            let item = fmt_value(item);
            ev.non_fatal_error(&format!("Unable to convert points[{i}] = {item} to a vec{N} of numbers"), pos);
            [0.0; N]
        }));
    }
    Some(out)
}

fn index_lists_value(lists: Vec<Vec<usize>>) -> Value {
    Value::list(lists.into_iter().map(|l| Value::nums(l.into_iter().map(|i| i as f64))).collect())
}
/// "pts": points of 2 numbers. "paths": lists of their indices, undef when they are one outline.
fn read_polygon(ev: &mut Evaluator, points: &Value, paths: &Value, pos: Option<&Position>, params: &mut CsgParams) {
    params.insert("pts", Value::list(vec![]));
    params.insert("paths", Value::Undef);
    let Some(pts) = read_points::<2>(ev, points, 2, pos) else { return };
    let count = pts.len();
    params.insert("pts", Value::list(pts.into_iter().map(Value::nums).collect()));
    if paths.is_undef() {
        return;
    }
    let Some(paths) = paths.as_list() else {
        let text = format!("Unable to convert paths = {} to a vector of vector of point indices", fmt_value(paths));
        return ev.non_fatal_error(&text, pos);
    };
    let contours = read_index_lists(ev, paths, "paths", count, pos);
    if !contours.is_empty() {
        params.insert("paths", index_lists_value(contours));
    }
}

fn square_size(ev: &mut Evaluator, size: &Value, pos: Option<&Position>) -> [f64; 2] {
    match size {
        Value::Undef => return [1.0; 2],
        Value::Num(n) => return [*n; 2],
        Value::List(l) => {
            if let [Value::Num(x), Value::Num(y)] = l[..] {
                return [x, y];
            }
        }
        _ => {}
    }
    let size = fmt_value(size);
    ev.warn(&format!("Unable to convert square(size={size}, ...) parameter to a number or a vec2 of numbers"), pos);
    [1.0; 2]
}

pub fn resolve_2d(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let name = ev.call_name(call);
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let mut params = CsgParams::from([("name", Value::Str(name.clone())), ("color", color_to_value(&inner.color))]);
    match &*name {
        "circle" => {
            let r = lookup_radius(ev, &args, (0, "r"), (1, "d"), pos).unwrap_or(1.0);
            let segs = fn_segments_from_ctx(&inner, r, |m| ev.warn(m, pos));
            params.insert("r", Value::Num(r));
            params.insert("segs", Value::Num(f64::from(segs)));
            params.insert("$disc", written_settings(&inner, segs));
        }
        "square" => {
            let [x, y] = square_size(ev, &args.get(0, "size"), pos);
            params.insert("size_x", Value::Num(x));
            params.insert("size_y", Value::Num(y));
            params.insert("center", Value::Bool(args.get(1, "center").as_bool() == Some(true)));
        }
        _ => {
            let (mut points, mut paths) = (args.get(0, "points"), args.get(1, "paths"));
            // An object with the same parts as polygon() has parameters.
            if let Some(o) = points.as_object().cloned() {
                let Some(vertices) = o.find("vertices").or_else(|| o.find("points")) else {
                    return Err(ev.error("polygon: object has no 'vertices' (or 'points') key", call.node()));
                };
                paths = o.find("paths").cloned().unwrap_or_default();
                points = vertices.clone();
            }
            read_polygon(ev, &points, &paths, pos, &mut params);
        }
    }
    Ok(params)
}

fn polygon(params: &CsgParams) -> Section {
    let list = |v: &Value| v.as_list().cloned().unwrap_or_default();
    let point = |p: &Value| match list(p)[..] {
        [Value::Num(x), Value::Num(y)] => Vec2::new(x, y),
        _ => unreachable!("checked by read_polygon"),
    };
    let points: SimplePolygon = list(param(params, "pts")).iter().map(point).collect();
    let contours = match param(params, "paths") {
        Value::Undef => vec![points],
        paths => {
            let contour = |path: &Value| list(path).iter().map(|i| points[to_double_lenient(i) as usize]).collect();
            list(paths).iter().map(contour).collect()
        }
    };
    // Even-odd, so that a clockwise outline is filled too.
    Section::new(&contours, FillRule::EvenOdd)
}
pub fn generate_2d(_: &mut Evaluator, params: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> {
    let num = |name| param(params, name).as_num().unwrap();
    let positive = |x: f64| x > 0.0 && x.is_finite();
    let section = match &**param(params, "name").as_str().unwrap() {
        "circle" if positive(num("r")) => CrossSection::circle(num("r"), num("segs") as i32).into(),
        "square" if positive(num("size_x")) && positive(num("size_y")) => {
            let center = param(params, "center").as_bool().unwrap();
            CrossSection::square_vec2(Vec2::new(num("size_x"), num("size_y")), center).into()
        }
        "circle" | "square" => Section::default(),
        _ => polygon(params),
    };
    Ok(vec![ColoredBody { color: value_to_color(param(params, "color")), ..ColoredBody::flat(section) }])
}
