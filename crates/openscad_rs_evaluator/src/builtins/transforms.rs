//! translate(), rotate(), scale(), mirror(), multmatrix() and resize().

use super::prelude::*;
use super::WrapParams;
use crate::function_builtins::{cos_deg, sin_deg};
use std::sync::Arc;

/// Rows of columns.
type Mat4 = [[f64; 4]; 4];
const IDENTITY: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Reads a vector of 2 or 3 numbers over `xyz`. One of 2 that are not both numbers counts, but
/// leaves x and y as they are; one of 3 is read up to its first bad item. False if it is no vector.
fn read_vec3(v: &Value, xyz: &mut [f64; 3], default_z: f64) -> bool {
    match v.as_list().map(|l| &l[..]) {
        Some([x, y]) => {
            if let (Some(x), Some(y)) = (x.as_num(), y.as_num()) {
                (xyz[0], xyz[1]) = (x, y);
            }
            xyz[2] = default_z;
            true
        }
        Some(items @ [_, _, _]) => {
            for (to, item) in xyz.iter_mut().zip(items) {
                let Some(n) = item.as_num() else { return false };
                *to = n;
            }
            true
        }
        _ => false,
    }
}

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [[0.0; 4]; 4];
    for (out, a) in out.iter_mut().zip(a) {
        for (j, out) in out.iter_mut().enumerate() {
            *out = (0..4).fold(0.0, |sum, k| sum + a[k] * b[k][j]);
        }
    }
    out
}
/// `axis`: 0 for x, 1 for y, 2 for z.
fn axis_rotation(axis: usize, deg: f64) -> Mat4 {
    let (c, s) = (cos_deg(deg), sin_deg(deg));
    let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = IDENTITY;
    (m[p][p], m[p][q]) = (c, -s);
    (m[q][p], m[q][q]) = (s, c);
    m
}
fn axis_angle_rotation(deg: f64, axis: [f64; 3]) -> Mat4 {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if len == 0.0 {
        return IDENTITY;
    }
    let k = axis.map(|x| x / len);
    let (c, s) = (cos_deg(deg), sin_deg(deg));
    let t = 1.0 - c;
    [
        [c + t * k[0] * k[0], t * k[0] * k[1] - s * k[2], t * k[0] * k[2] + s * k[1], 0.0],
        [t * k[1] * k[0] + s * k[2], c + t * k[1] * k[1], t * k[1] * k[2] - s * k[0], 0.0],
        [t * k[2] * k[0] - s * k[1], t * k[2] * k[1] + s * k[0], c + t * k[2] * k[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

type Pos<'a> = Option<&'a Position>;

fn translate_matrix(ev: &mut Evaluator, args: &CallArgs, pos: Pos) -> Mat4 {
    let v = args.get(0, "v");
    let mut t = [0.0; 3];
    let mut m = IDENTITY;
    if !read_vec3(&v, &mut t, 0.0) || !t.iter().all(|x| x.is_finite()) {
        let text = format!("Unable to convert translate({}) parameter to a vec3 or vec2 of numbers", fmt_value(&v));
        ev.warn(&text, pos);
        return m;
    }
    for (row, t) in m.iter_mut().zip(t) {
        row[3] = t;
    }
    m
}
fn scale_matrix(ev: &mut Evaluator, args: &CallArgs, pos: Pos) -> Mat4 {
    let v = args.get(0, "v");
    let mut k = [1.0; 3];
    if !read_vec3(&v, &mut k, 1.0) {
        match v {
            Value::Num(s) => k = [s; 3],
            _ => {
                let v = fmt_value(&v);
                let wanted = "a number, a vec3 or vec2 of numbers or a number";
                ev.warn(&format!("Unable to convert scale({v}) parameter to {wanted}"), pos);
            }
        }
    }
    let mut m = IDENTITY;
    (0..3).for_each(|i| m[i][i] = k[i]);
    m
}
fn mirror_matrix(ev: &mut Evaluator, args: &CallArgs, pos: Pos) -> Mat4 {
    let v = args.get(0, "v");
    let mut n = [1.0, 0.0, 0.0];
    if !read_vec3(&v, &mut n, 0.0) {
        let text = format!("Unable to convert mirror({}) parameter to a vec3 or vec2 of numbers", fmt_value(&v));
        ev.warn(&text, pos);
    }
    let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    let mut m = IDENTITY;
    if len2 == 0.0 {
        return m;
    }
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] -= 2.0 * n[i] * n[j] / len2;
        }
    }
    m
}
fn rotate_matrix(ev: &mut Evaluator, args: &CallArgs, pos: Pos) -> Mat4 {
    let a = args.get(0, "a");
    let v = args.get(1, "v");
    let has_v = !v.is_undef();
    let a_text = format!("rotate(a={}", fmt_value(&a));
    let v_text = if has_v { format!(", v={}", fmt_value(&v)) } else { String::new() };
    if let Some(items) = a.as_list() {
        // Angles about x, then y, then z. One that is no number repeats the one read just before
        // it, from z back to x.
        let mut problem = items.len() > 3;
        let mut angles = [0.0; 3];
        let mut last = 0.0;
        for i in (0..items.len().min(3)).rev() {
            match items[i].as_num() {
                Some(n) => {
                    last = n;
                    problem |= !n.is_finite();
                }
                None => problem = true,
            }
            angles[i] = last;
        }
        if problem {
            ev.warn(&format!("Problem converting {a_text}{v_text}) parameter"), pos);
        } else if has_v {
            ev.warn(&format!("When parameter a is supplied as vector, v is ignored {a_text}{v_text})"), pos);
        }
        let xy = mat_mul(&axis_rotation(1, angles[1]), &axis_rotation(0, angles[0]));
        return mat_mul(&axis_rotation(2, angles[2]), &xy);
    }
    let angle = a.as_num().filter(|a| a.is_finite());
    let mut axis = [0.0, 0.0, 1.0];
    if has_v && !read_vec3(&v, &mut axis, 0.0) {
        let a_text = if angle.is_some() { "rotate(..." } else { &a_text };
        ev.warn(&format!("Problem converting {a_text}{v_text}) parameter"), pos);
    } else if angle.is_none() {
        ev.warn(&format!("Problem converting {a_text}) parameter"), pos);
    }
    axis_angle_rotation(angle.unwrap_or(0.0), axis)
}
fn multmatrix_matrix(args: &CallArgs) -> Mat4 {
    let v = args.get(0, "m");
    let mut m = IDENTITY;
    let Some(rows) = v.as_list() else { return m };
    for (to, row) in m.iter_mut().zip(rows.iter()) {
        for (to, item) in to.iter_mut().zip(row.as_list().into_iter().flat_map(|r| r.iter())) {
            *to = item.as_num().unwrap_or(*to);
        }
    }
    let w = m[3][3];
    if w != 1.0 {
        m.iter_mut().flatten().for_each(|e| *e /= w);
    }
    m
}

/// The size resize() is given for each axis, 0 where there is none, and which axes are to follow.
pub fn resize_args(args: &CallArgs) -> ([f64; 3], [bool; 3]) {
    let (mut size, mut auto) = ([0.0; 3], [false; 3]);
    for (to, item) in size.iter_mut().zip(args.get(0, "newsize").as_list().into_iter().flat_map(|l| l.iter())) {
        *to = item.as_num().unwrap_or(0.0);
    }
    match args.get(1, "auto") {
        Value::Bool(b) => auto = [b; 3],
        Value::List(l) => auto.iter_mut().zip(l.iter()).for_each(|(to, item)| *to = truthy(item)),
        _ => {}
    }
    (size, auto)
}

pub fn transform_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let name = ev.call_name(call);
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let mut params = CsgParams::from([("args", args.to_value())]);
    if name != "resize" {
        let m = match &*name {
            "translate" => translate_matrix(ev, &args, pos),
            "scale" => scale_matrix(ev, &args, pos),
            "mirror" => mirror_matrix(ev, &args, pos),
            "rotate" => rotate_matrix(ev, &args, pos),
            "multmatrix" => multmatrix_matrix(&args),
            _ => IDENTITY,
        };
        let finite = m.iter().flatten().all(|e| e.is_finite());
        if !finite {
            ev.warn("Transformation matrix contains Not-a-Number and/or Infinity - removing object.", pos);
        }
        params.insert("m", Value::nums(m.into_iter().flatten()));
        params.insert("remove", Value::Bool(!finite));
    }
    params.insert("name", Value::Str(name));
    Ok((params, inner))
}
pub fn resolve_transform(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = transform_params(ev, call, ctx)?;
    super::eval_block(ev, call, &inner)?;
    Ok(params)
}

/// The scale that gives each axis the size asked for. An axis without one that is `auto` is scaled
/// like axis `lead`.
fn resize_scale<const N: usize>(extent: [f64; N], size: &[f64; 3], auto: &[bool; 3], lead: usize) -> [f64; N] {
    let mut k = [1.0; N];
    for i in (0..N).filter(|i| size[*i] > 0.0) {
        k[i] = size[i] / extent[i];
    }
    for i in (0..N).filter(|i| size[*i] <= 0.0 && auto[*i]) {
        k[i] = k[lead];
    }
    k
}
fn resize(ev: &mut Evaluator, b: &mut ColoredBody, size: &[f64; 3], auto: &[bool; 3]) {
    if b.section.is_some() && !project_section_xform(b) {
        ev.warn(ZERO_SCALE_2D_WARNING, None);
    }
    if let Some(section) = &mut b.section {
        let extent = section.bounds().size();
        let lead = usize::from(size[1] != 0.0 && size[1] > size[0]);
        let [x, y] = resize_scale([extent.x, extent.y], size, auto, lead);
        *section = section.transform(&Mat2x3::from_cols(Vec2::new(x, 0.0), Vec2::new(0.0, y), Vec2::new(0.0, 0.0)));
    } else if let Some(body) = &b.body {
        let extent = body.bounding_box().size();
        let lead = (1..3).fold(0, |lead, i| if size[i] > size[lead] { i } else { lead });
        let [x, y, z] = resize_scale([extent.x, extent.y, extent.z], size, auto, lead);
        let mut scale = NO_TURN;
        (scale.x.x, scale.y.y, scale.z.z) = (x, y, z);
        transform_solid(b, &scale);
    }
}

/// Moves a solid, and with it the parts it was made of.
fn transform_solid(b: &mut ColoredBody, m: &Mat3x4) {
    b.body = b.body.as_ref().map(|body| body.transform(m));
    if let Some(parts) = &mut b.merged_from {
        let mut moved = (**parts).clone();
        moved.iter_mut().for_each(|p| transform_solid(p, m));
        *parts = Arc::new(moved);
    }
}
fn transform_mesh(mesh: &mut MeshGL, m: &Mat3x4) {
    let stride = mesh.num_prop as usize;
    if stride < 3 {
        return;
    }
    for v in mesh.vert_properties.chunks_mut(stride) {
        let [x, y, z, ..] = v else { break };
        let p = m.x * f64::from(*x) + m.y * f64::from(*y) + m.z * f64::from(*z) + m.w;
        (*x, *y, *z) = (p.x as f32, p.y as f32, p.z as f32);
    }
}

fn has_no_turn(m: &Mat3x4) -> bool {
    (m.x, m.y, m.z) == (NO_TURN.x, NO_TURN.y, NO_TURN.z)
}
fn preserves_xy_plane(m: &Mat3x4) -> bool {
    m.x.z == 0.0 && m.y.z == 0.0 && m.w.z == 0.0 && m.z.x == 0.0 && m.z.y == 0.0
}

/// A flat shape takes a transform into its contours as long as it stays in its plane, so that
/// operations on it still work in 2D. What takes it out of the plane is only remembered, and then
/// everything after it too, or it would come in the wrong order. But a translation of a shape that
/// was only translated can be split: x and y into the contours, z remembered.
fn transform_flat(ev: &mut Evaluator, b: &mut ColoredBody, m: &Mat3x4, is_translate: bool) {
    let Some(section) = &mut b.section else { return };
    if b.section_xform == NO_TURN && preserves_xy_plane(m) {
        if !transform_section(section, m) {
            ev.warn(ZERO_SCALE_2D_WARNING, None);
        }
    } else if is_translate && has_no_turn(&b.section_xform) {
        *section = section.translate(Vec2::new(m.w.x, m.w.y));
        b.section_xform.w.z += m.w.z;
    } else {
        b.section_xform = compose(*m, b.section_xform);
    }
}

/// The matrix of a tree node. The bottom row is dropped: no geometry here can hold a projection.
fn params_matrix(params: &CsgParams) -> Mat3x4 {
    let m = param(params, "m").as_list().unwrap();
    let e = |row: usize, col: usize| m[row * 4 + col].as_num().unwrap();
    let col = |c| Vec3::new(e(0, c), e(1, c), e(2, c));
    Mat3x4::from_cols(col(0), col(1), col(2), col(3))
}

pub fn generate_transform(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let name = param(params, "name").as_str().unwrap();
    if *name == "resize" {
        let (size, auto) = resize_args(&CallArgs::from_value(param(params, "args")));
        let mut bodies = flatten_bodies(children);
        bodies.iter_mut().for_each(|b| resize(ev, b, &size, &auto));
        return Ok(bodies);
    }
    if param(params, "remove").as_bool().unwrap() {
        return Ok(vec![]);
    }
    let m = params_matrix(params);
    let mut bodies = flatten_bodies(children);
    for b in &mut bodies {
        if b.section.is_some() {
            transform_flat(ev, b, &m, *name == "translate");
        } else if b.body.is_some() {
            transform_solid(b, &m);
            if let Some(mesh) = &mut b.raw_mesh {
                transform_mesh(Arc::make_mut(mesh), &m);
            }
        }
    }
    Ok(bodies)
}
