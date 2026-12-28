//! polyhedron(): splitting its faces into triangles, and saying what is wrong with a bad one.

use super::prelude::*;
use super::primitives_2d::{read_index_lists, read_points};
use crate::eval_error::loc_suffix;
use crate::mesh_check::{check_mesh, weld_points};
use crate::tessellate::tessellate;
use std::collections::{BTreeMap, HashMap};

type Point = [f64; 3];

/// Adds a triangle of a face, turned round: a face is written clockwise seen from outside, a mesh
/// has it the other way.
fn emit(out: &mut Vec<usize>, [a, b, c]: [usize; 3]) {
    if a != b && b != c && a != c {
        out.extend([a, c, b]);
    }
}
fn emit_fan(out: &mut Vec<usize>, face: &[usize]) {
    for i in 1..face.len().saturating_sub(1) {
        emit(out, [face[0], face[i], face[i + 1]]);
    }
}

fn cross_at(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}
/// The face laid flat on its own plane. `None` when it has no area.
fn flatten(points: &[Vec3]) -> Option<Vec<Vec2>> {
    let mut normal = Vec3::default();
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        normal.x += (a.y - b.y) * (a.z + b.z);
        normal.y += (a.z - b.z) * (a.x + b.x);
        normal.z += (a.x - b.x) * (a.y + b.y);
    }
    let unit = |v: Vec3| Some(length(v)).filter(|len| *len > 1e-12).map(|len| v / len);
    let normal = unit(normal)?;
    let [x, y, z] = [normal.x.abs(), normal.y.abs(), normal.z.abs()];
    let main = match x > y {
        true if x > z => 0,
        false if y > z => 1,
        _ => 2,
    };
    let mut axis = Vec3::default();
    axis[(main + 1) % 3] = 1.0;
    let u = unit(cross(axis, normal))?;
    let w = cross(normal, u);
    Some(points.iter().map(|p| Vec2::new(dot(*p, u), dot(*p, w))).collect())
}
/// How near to equal-sided a triangle is.
fn squareness(p: Vec3, q: Vec3, r: Vec3) -> f64 {
    let (e1, e2, e3) = (q - p, r - p, r - q);
    let sides: f64 = [e1, e2, e3].iter().flat_map(|e| [e.x, e.y, e.z]).map(|c| c * c).sum();
    if sides > 1e-18 { length(cross(e1, e2)) / sides } else { 0.0 }
}
/// Cuts off the best ear again and again. For the outlines that cross themselves.
fn ear_clip(verts: &[Point], face: &[usize], out: &mut Vec<usize>) {
    let points: Vec<Vec3> = face.iter().map(|i| verts[*i].into()).collect();
    let Some(flat) = flatten(&points) else { return emit_fan(out, face) };
    let n = face.len();
    // Seen along its own normal it is counter-clockwise.
    let mut left: Vec<usize> = (0..n).collect();
    let inside = |[a, b, c]: [usize; 3], p: usize| {
        [(a, b), (b, c), (c, a)].iter().all(|(from, to)| cross_at(flat[*from], flat[*to], flat[p]) > 1e-12)
    };
    let mut guard = 0;
    while left.len() > 3 && guard < n * n {
        guard += 1;
        let ear = |i: usize| [left[(i + left.len() - 1) % left.len()], left[i], left[(i + 1) % left.len()]];
        let mut best = None;
        let mut best_score = -1.0;
        for i in 0..left.len() {
            let [a, b, c] = ear(i);
            if cross_at(flat[a], flat[b], flat[c]) <= 1e-12
                || left.iter().any(|p| ![a, b, c].contains(p) && inside([a, b, c], *p))
            {
                continue;
            }
            let score = squareness(points[a], points[b], points[c]);
            if score > best_score {
                (best, best_score) = (Some(i), score);
            }
        }
        let Some(i) = best else { break };
        emit(out, ear(i).map(|k| face[k]));
        left.remove(i);
    }
    let rest: Vec<usize> = left.iter().map(|k| face[*k]).collect();
    emit_fan(out, &rest);
}

/// The triangles that fill the outline `face`. `None` when they do not use each of its edges, so
/// that the solid would have a hole.
fn fill_face(points: &[[f32; 3]], face: &[usize]) -> Option<Vec<[usize; 3]>> {
    let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
    for (i, v) in face.iter().enumerate() {
        *edges.entry((*v, face[(i + 1) % face.len()])).or_default() += 1;
    }
    let mut tris = tessellate(points)?;
    for tri in &mut tris {
        *tri = tri.map(|i| face[i]);
        let sides = |[a, b, c]: [usize; 3]| [(a, b), (b, c), (c, a)];
        // The first side that is on the outline says which way round it goes.
        let mut reverse = false;
        for (a, b) in sides(*tri) {
            if edges.contains_key(&(a, b)) {
                reverse = false;
                break;
            }
            reverse |= edges.contains_key(&(b, a));
        }
        if reverse {
            tri.swap(1, 2);
        }
        for side in sides(*tri) {
            if let Some(count) = edges.get_mut(&side) {
                *count -= 1;
                if *count == 0 {
                    edges.remove(&side);
                }
            }
        }
    }
    edges.is_empty().then_some(tris)
}
fn triangulate_face(verts: &[Point], face: &[usize], out: &mut Vec<usize>) {
    if let [a, b, c] = *face {
        return emit(out, [a, b, c]);
    }
    // The tessellator multiplies coordinates in single precision and never ends on an infinity: a face
    // that large is given to it smaller, by a power of two.
    let largest = face.iter().flat_map(|i| verts[*i]).fold(0.0, |m: f64, c| m.max(c.abs()));
    let by = if largest > 1e15 { 0.5f64.powi(largest.log2() as i32) } else { 1.0 };
    // Points that are equal in single precision are one.
    let single = |i: usize| verts[i].map(|c| (c * by) as f32);
    let mut face = face.to_vec();
    face.dedup_by(|b, a| single(*a) == single(*b));
    while face.len() > 1 && single(face[0]) == single(face[face.len() - 1]) {
        face.pop();
    }
    if face.len() <= 3 {
        return emit_fan(out, &face);
    }
    let points: Vec<[f32; 3]> = face.iter().map(|i| single(*i)).collect();
    match fill_face(&points, &face) {
        Some(tris) => tris.into_iter().for_each(|t| emit(out, t)),
        None => ear_clip(verts, &face, out),
    }
}

fn read_input(
    ev: &mut Evaluator,
    points: &Value,
    faces: &Value,
    pos: Option<&Position>,
) -> Option<(Vec<Point>, Vec<Vec<usize>>)> {
    let points = read_points::<3>(ev, points, 2, pos)?;
    let Some(lists) = faces.as_list() else {
        let faces = fmt_value(faces);
        let text = format!("Unable to convert faces = {faces} to a vector of vector of point indices");
        ev.non_fatal_error(&text, pos);
        return None;
    };
    let mut faces = read_index_lists(ev, lists, "faces", points.len(), pos);
    faces.retain(|f| f.len() >= 3);
    Some((points, faces))
}
fn mesh_of(points: &[Point], tris: &[usize]) -> MeshGL64 {
    MeshGL64 {
        num_prop: 3,
        vert_properties: points.as_flattened().to_vec(),
        tri_verts: tris.iter().map(|t| *t as u64).collect(),
        ..Default::default()
    }
}
/// The points and triangles, with equal points made one if the mesh needs that to be closed.
fn build(points: Vec<Point>, faces: &[Vec<usize>]) -> (Vec<Point>, Vec<usize>) {
    let mut tris = vec![];
    for face in faces {
        triangulate_face(&points, face, &mut tris);
    }
    let same = weld_points(points.as_flattened(), points.len(), 3, 1e-6);
    let mut welded = vec![];
    let mut new_index = vec![0; points.len()];
    for (i, p) in points.iter().enumerate() {
        if same[i] == i {
            new_index[i] = welded.len();
            welded.push(*p);
        } else {
            new_index[i] = new_index[same[i]];
        }
    }
    if welded.len() == points.len() || check_mesh(&mesh_of(&points, &tris)).manifold() {
        return (points, tris);
    }
    tris.iter_mut().for_each(|t| *t = new_index[*t]);
    (welded, tris)
}

/// Whether `points` is really [points, faces].
fn split_vnf(points: &Value) -> Option<(Value, Value)> {
    let has_lists = |v: &Value| v.as_list().and_then(|l| l.first()).is_some_and(|first| first.as_list().is_some());
    match &points.as_list()?[..] {
        [verts, faces] if has_lists(verts) && has_lists(faces) => Some((verts.clone(), faces.clone())),
        _ => None,
    }
}
pub fn resolve_polyhedron(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let mut points = args.get(0, "points");
    let mut faces = args.get(1, "faces");
    if faces.is_undef() {
        faces = args.get(None, "triangles");
        if !faces.is_undef() {
            ev.emit_warning(format!(
                "DEPRECATED: polyhedron(triangles=[]) will be removed in future releases. \
                 Use polyhedron(faces=[]) instead.{}",
                loc_suffix(pos)
            ));
        }
    }
    if let Some(o) = points.as_object().cloned() {
        let Some(vertices) = o.find("vertices").or_else(|| o.find("points")) else {
            return Err(ev.error("polyhedron: object has no 'vertices' (or 'points') key", call.node()));
        };
        let Some(its_faces) = o.find("faces") else {
            return Err(ev.error("polyhedron: object has no 'faces' key", call.node()));
        };
        (points, faces) = (vertices.clone(), its_faces.clone());
    }
    if faces.is_undef() {
        if let Some(both) = split_vnf(&points) {
            (points, faces) = both;
        }
    }
    let (verts, tris) = read_input(ev, &points, &faces, pos).map(|(p, f)| build(p, &f)).unwrap_or_default();
    Ok(CsgParams::from([
        ("verts", Value::nums(verts.into_iter().flatten())),
        ("tris", Value::nums(tris.into_iter().map(|t| t as f64))),
        ("color", color_to_value(&inner.color)),
    ]))
}

/// Turns a solid whose faces all point inwards right side out, in `mesh` too.
pub(crate) fn flip_if_inside_out(
    ev: &mut Evaluator,
    body: &mut Solid,
    mesh: &mut MeshGL64,
    what: &str,
    pos: Option<&Position>,
) {
    let volume = body.volume();
    // NaN, from coordinates that are too large, is not inside out.
    if volume.is_nan() || volume >= 0.0 {
        return;
    }
    mesh.tri_verts.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    *body = Solid::from_mesh64(mesh);
    if !ev.inside_hull {
        let text = format!(
            "{what}: the solid is inside out -- every face is wound backwards; drawing it turned right side out. \
             Reverse the point order of every face to fix it"
        );
        ev.warn(&text, pos);
    }
}

/// What keeps a mesh from being a solid, and whether that is a hole in it.
fn describe_fault(mesh: &MeshGL64) -> (String, bool) {
    // For each edge how often it is used, and how often from its lower to its higher vertex.
    let mut uses: BTreeMap<(u64, u64), (usize, usize)> = BTreeMap::new();
    for t in mesh.tri_verts.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let edge = uses.entry((a.min(b), a.max(b))).or_default();
            edge.0 += 1;
            edge.1 += usize::from(a < b);
        }
    }
    let point = |v: u64| {
        let [x, y, z] = [0, 1, 2].map(|i| format_number(mesh.vert_properties[v as usize * 3 + i]));
        format!("[{x}, {y}, {z}]")
    };
    let find = |bad: &dyn Fn(usize, usize) -> bool| {
        let mut edges = uses.iter().filter(|(_, (all, up))| bad(*all, *up)).map(|(edge, _)| *edge);
        let (a, b) = edges.next()?;
        Some((edges.count() + 1, format!("first at {} - {}", point(a), point(b))))
    };
    if let Some((count, first)) = find(&|all, _| all % 2 != 0) {
        return (format!("mesh is not closed -- {count} boundary edge(s), {first}"), true);
    }
    if let Some((count, first)) = find(&|all, up| all % 2 == 0 && up * 2 != all) {
        let text = format!(
            "faces are not consistently wound -- {count} edge(s) run the same way by both faces sharing them, {first}; \
             reverse the point order of the faces on one side of it"
        );
        return (text, false);
    }
    (format!("mesh is not a valid solid ({})", check_mesh(mesh).summary()), false)
}
/// A mesh that is no solid is still drawn, as a surface.
fn open_surface(ev: &mut Evaluator, mesh: &MeshGL64, node: &NodeRef, color: &Value) -> ColoredBody {
    if !ev.inside_hull {
        let (fault, open) = describe_fault(mesh);
        let surface = if open { "an open surface" } else { "a surface" };
        let text = format!(
            "polyhedron: {fault}; drawing the object as {surface} rather than a solid -- nothing is patched. \
             hull() can still use its points, but it cannot take part in union/difference/intersection"
        );
        ev.warn(&text, Some(node.position()));
    }
    let soup = MeshGL {
        num_prop: 3,
        vert_properties: mesh.vert_properties.iter().map(|v| *v as f32).collect(),
        tri_verts: mesh.tri_verts.iter().map(|t| *t as u32).collect(),
        ..Default::default()
    };
    ev.tag_display_only(soup, node, color)
}
pub fn generate_polyhedron(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let nums = |name| param(params, name).as_list().unwrap().iter().filter_map(Value::as_num);
    let color = param(params, "color");
    let mut mesh = MeshGL64 {
        num_prop: 3,
        vert_properties: nums("verts").collect(),
        tri_verts: nums("tris").map(|t| t as u64).collect(),
        ..Default::default()
    };
    if mesh.tri_verts.is_empty() {
        return Ok(vec![ev.tag_generated(Solid::default(), node, color)]);
    }
    let mut body = Solid::from_mesh64(&mesh);
    match body.status() {
        MeshError::NoError => flip_if_inside_out(ev, &mut body, &mut mesh, "polyhedron", Some(node.position())),
        MeshError::NotManifold if mesh.vert_properties.iter().all(|v| (*v as f32).is_finite()) => {
            return Ok(vec![open_surface(ev, &mesh, node, color)]);
        }
        e => ev.warn(&format!("polyhedron: {}; geometry discarded", error_name(e)), Some(node.position())),
    }
    Ok(vec![ev.tag_generated(body, node, color)])
}
