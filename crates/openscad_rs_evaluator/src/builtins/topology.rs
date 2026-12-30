//! hull(), minkowski(), fill(), and those that OpenSCAD does not have: minkowski_difference(),
//! simplify() and mesh_repair().

use super::booleans::{split_by_role, to_section, RoleSplit};
use super::eval_block;
use super::prelude::*;
use crate::geom::contour_area;
use crate::mesh_check::{repair_mesh, DEFAULT_WELD_TOLERANCE};
use clipper2_rust::FillRule;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::manifold::Manifold;
use manifold_rust::polygon::triangulate;

/// The bodies that an operation leaves alone go after its result.
fn with_others(mut result: Vec<ColoredBody>, split: RoleSplit) -> Vec<ColoredBody> {
    result.extend(split.background);
    result.extend(split.highlight);
    result.extend(split.show_only);
    result.extend(split.display_only);
    result
}
/// Of a builtin with children and no parameters.
pub fn resolve_block(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (_, inner) = resolve_call_args(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(CsgParams::new())
}
/// Of simplify() and mesh_repair().
pub fn resolve_with_tolerance(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    eval_block(ev, call, &inner)?;
    Ok(CsgParams::from([("tolerance", args.get(0, "tolerance"))]))
}

// --- hull() ---

fn points_of(mesh: &MeshGL) -> impl Iterator<Item = Vec3> + '_ {
    let stride = mesh.num_prop as usize;
    // Every vertex has a place.
    let verts = if never(stride < 3) { &[][..] } else { &mesh.vert_properties[..] };
    verts.chunks(stride.max(3)).filter(|p| p.len() >= 3).map(|p| Vec3::new(p[0].into(), p[1].into(), p[2].into()))
}
fn flat_hull<'a>(points: impl IntoIterator<Item = &'a Vec2>) -> Section {
    CrossSection::hull_points(&points.into_iter().copied().collect::<Vec<_>>()).into()
}

pub fn generate_hull(
    _: &mut Evaluator,
    _: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let mut split = split_by_role(flatten_bodies(children));
    // A mesh with holes is no solid, but it has points.
    let mut loose: Vec<Vec3> =
        split.display_only.iter().flat_map(|b| b.raw_mesh.as_deref()).flat_map(points_of).collect();
    let solids: Vec<&Solid> = split.foreground.iter().filter_map(|b| b.body.as_ref()).collect();
    let sections: Vec<&Section> = split.foreground.iter().filter_map(|b| b.section.as_ref()).collect();
    let mut result = if !loose.is_empty() {
        for s in &solids {
            loose.extend(points_of(&s.get_mesh_gl(-1)));
        }
        Some(ColoredBody::solid(Manifold::hull(&loose).into()))
    } else if !solids.is_empty() {
        let all: Vec<Manifold> = solids.iter().map(|s| (***s).clone()).collect();
        Some(ColoredBody::solid(Manifold::hull_manifolds(&all).into()))
    } else if !sections.is_empty() {
        Some(ColoredBody::flat(flat_hull(sections.iter().flat_map(|s| s.polygons()).flatten())))
    } else {
        None
    };
    if let Some(hull) = &mut result {
        hull.color = split.foreground.first().unwrap_or_else(|| &split.display_only[0]).color;
        // The hull of flat things is nothing, not a solid without volume.
        if let Some(body) = hull.body.as_mut().filter(|b| !(b.volume() > 0.0)) {
            *body = Solid::default();
        }
        // Points in one line leave a contour of two points or none.
        if let Some(section) = hull.section.as_mut().filter(|s| !(s.area() > 0.0)) {
            *section = Section::default();
        }
    }
    if !loose.is_empty() {
        split.display_only.clear();
    }
    Ok(with_others(result.into_iter().collect(), split))
}

// --- fill() ---

/// `shape` without its holes: the contours that run counter-clockwise.
fn without_holes(shape: &Section) -> Section {
    let outlines = shape.polygons().iter().filter(|ring| contour_area(ring) > 0.0).cloned().collect();
    Section::new(&outlines, FillRule::NonZero)
}

/// The outlines of the flat children's union, without its holes, which also covers what stands in them.
/// A bay that is open to the outside stays open, and so does the space between pieces that touch only
/// at points. A hole that touches the top of its outline is left as it is: Clipper2 makes it a part of
/// that outline, and OpenSCAD gives the same. Solids add nothing but a warning. Written from a behaviour
/// specification, not from OpenSCAD's source.
pub fn generate_fill(
    ev: &mut Evaluator,
    _: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let split = split_by_role(flatten_bodies(children));
    if split.foreground.iter().any(|b| b.body.is_some()) {
        ev.warn("fill() not yet implemented for 3D", Some(&node.position));
    }
    let filled = to_section(&split.foreground).filter(|s| !s.is_empty()).map(|s| ColoredBody {
        color: split.foreground[0].color,
        ..ColoredBody::flat(without_holes(&s))
    });
    Ok(with_others(filled.into_iter().collect(), split))
}

// --- minkowski() ---

fn is_convex(ring: &SimplePolygon) -> bool {
    let n = ring.len();
    let turns = (0..n).filter_map(|i| {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        let turn = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        (!(turn.abs() < 1e-12)).then_some(turn > 0.0)
    });
    // A contour of a section is that long.
    always(n >= 3) && (turns.clone().all(|left| left) || turns.clone().all(|left| !left))
}
fn convex_pieces(s: &Section) -> Polygons {
    let rings = s.polygons();
    if rings.len() == 1 && is_convex(&rings[0]) {
        return rings.clone();
    }
    let flat: Vec<Vec2> = rings.concat();
    triangulate(rings, -1.0, true).iter().map(|t| [t.x, t.y, t.z].map(|i| flat[i as usize]).to_vec()).collect()
}
/// `b` is cut into convex pieces. The sum of `a` and such a piece, moved so that it holds the origin,
/// is `a` and, for each edge of `a`, the hull of the piece at both ends of the edge.
fn minkowski_2d(a: &Section, b: &Section) -> Section {
    let sum_with = |piece: &SimplePolygon| {
        let shift = piece[0];
        let mut swept = vec![a.clone()];
        for ring in a.polygons() {
            for (i, &from) in ring.iter().enumerate() {
                let to = ring[(i + 1) % ring.len()];
                let ends: Vec<Vec2> = piece.iter().flat_map(|q| [from + (*q - shift), to + (*q - shift)]).collect();
                swept.push(flat_hull(&ends));
            }
        }
        Section::batch(&swept).translate(shift)
    };
    let sums: Vec<Section> = convex_pieces(b).iter().filter(|p| p.len() >= 3).map(sum_with).collect();
    Section::batch(&sums)
}

/// Any vertex of a solid; the origin for an empty one.
fn some_vertex(s: &Solid) -> Vec3 {
    let v = s.get_mesh_gl64(-1).vert_properties;
    if v.len() < 3 {
        Vec3::new(0.0, 0.0, 0.0)
    } else {
        Vec3::new(v[0], v[1], v[2])
    }
}
/// The library's sum holds its operands too, which is right only when both hold the origin. So each
/// is moved to have a vertex there.
pub fn minkowski_sum_3d(a: &Solid, b: &Solid) -> Solid {
    let (u, v) = (some_vertex(a), some_vertex(b));
    a.translate(-u).minkowski_sum(&b.translate(-v)).translate(u + v).into()
}

/// The solids of `foreground` put together two by two, the first one's colour on the result.
fn fold_solids(
    ev: &mut Evaluator,
    foreground: &[ColoredBody],
    node: &NodeRef,
    name: &str,
    op: impl Fn(&Solid, &Solid) -> Solid,
) -> Option<ColoredBody> {
    let mut solids = foreground.iter().filter(|b| b.body.is_some());
    let first = solids.next()?;
    let Some(second) = solids.next() else { return Some(first.clone()) };
    let rest = std::iter::once(second).chain(solids).filter_map(|b| b.body.as_ref());
    let sum = rest.fold(first.body.clone()?, |a, b| op(&a, b));
    if sum.status() != MeshError::NoError {
        ev.warn(&format!("{name}: result is not manifold"), Some(&node.position));
    }
    Some(ColoredBody { color: first.color, ..ColoredBody::solid(sum) })
}

pub fn generate_minkowski(
    ev: &mut Evaluator,
    _: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let split = split_by_role(flatten_bodies(children));
    let sum = fold_solids(ev, &split.foreground, node, "minkowski", minkowski_sum_3d).or_else(|| {
        let mut flat = split.foreground.iter().filter(|b| b.section.is_some());
        let first = flat.next()?;
        let mut rest = flat.filter_map(|b| b.section.as_ref()).peekable();
        if rest.peek().is_none() {
            return Some(first.clone());
        }
        let sum = rest.fold(first.section.clone()?, |a, b| minkowski_2d(&a, b));
        Some(ColoredBody { color: first.color, ..ColoredBody::flat(sum) })
    });
    Ok(with_others(sum.into_iter().collect(), split))
}

/// The first solid worn away by each of the others.
pub fn generate_minkowski_difference(
    ev: &mut Evaluator,
    _: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let split = split_by_role(flatten_bodies(children));
    // C++ gives the other one when the first is empty.
    let wear = |a: &Solid, b: &Solid| {
        let nothing = a.is_empty() && a.status() == MeshError::NoError;
        if nothing { b.clone() } else { a.minkowski_difference(b).into() }
    };
    let left = fold_solids(ev, &split.foreground, node, "minkowski_difference", wear);
    Ok(with_others(left.into_iter().collect(), split))
}

// --- simplify() ---

pub fn generate_simplify(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    /// Of the size of the body, when no tolerance is given.
    const DEFAULT_FRACTION: f64 = 0.001;
    let mut bodies = flatten_bodies(children);
    if bodies.is_empty() {
        return Ok(bodies);
    }
    let given = param(params, "tolerance");
    let tolerance = given.as_num();
    if tolerance.is_none() && !given.is_undef() {
        ev.warn("simplify: tolerance must be a number", Some(&node.position));
    }
    if tolerance.is_some_and(|t| t < 0.0) {
        ev.warn("simplify: tolerance must not be negative", Some(&node.position));
        return Ok(bodies);
    }
    for b in bodies.iter_mut().filter(|b| b.role == BodyRole::Normal) {
        if let Some(body) = &mut b.body {
            let tol = tolerance.unwrap_or_else(|| {
                let d = body.bounding_box().size();
                DEFAULT_FRACTION * (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
            });
            if tol > 0.0 {
                *body = body.simplify(tol);
                b.tri_colors = None;
            }
        } else if let Some(section) = always_some(b.section.as_mut()) {
            // What is no solid is flat.
            let tol = tolerance.unwrap_or_else(|| {
                let d = section.bounds().size();
                DEFAULT_FRACTION * (d.x * d.x + d.y * d.y).sqrt()
            });
            if tol > 0.0 {
                *section = section.simplify(tol);
            }
        }
    }
    Ok(bodies)
}

// --- mesh_repair() ---

fn to_mesh64(m: &MeshGL) -> MeshGL64 {
    MeshGL64 {
        num_prop: m.num_prop.into(),
        vert_properties: m.vert_properties.iter().map(|v| f64::from(*v)).collect(),
        tri_verts: m.tri_verts.iter().map(|v| u64::from(*v)).collect(),
        ..Default::default()
    }
}

pub fn generate_mesh_repair(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let pos = Some(&node.position);
    let mut bodies = flatten_bodies(children);
    if bodies.is_empty() {
        return Ok(bodies);
    }
    let tolerance = match param(params, "tolerance") {
        Value::Num(t) if *t < 0.0 => {
            ev.warn("mesh_repair: tolerance must not be negative", pos);
            return Ok(bodies);
        }
        Value::Num(t) => *t,
        Value::Undef => DEFAULT_WELD_TOLERANCE,
        _ => {
            ev.warn("mesh_repair: tolerance must be a number", pos);
            DEFAULT_WELD_TOLERANCE
        }
    };
    for b in bodies.iter_mut().filter(|b| b.role == BodyRole::Normal) {
        // A mesh that is no solid has an empty body next to it.
        let mesh = match (&b.raw_mesh, &b.body) {
            (Some(raw), _) => to_mesh64(raw),
            (None, Some(body)) => body.get_mesh_gl64(-1),
            (None, None) => continue,
        };
        let (fixed, report) = repair_mesh(&mesh, tolerance);
        if report.did_anything() {
            let rebuilt = Solid::from_mesh64(&fixed);
            match rebuilt.status() {
                MeshError::NoError => {
                    b.body = Some(rebuilt);
                    b.raw_mesh = None;
                    b.tri_colors = None;
                    ev.warn(&format!("mesh_repair: {}", report.summary()), pos);
                }
                e => {
                    let text = "mesh_repair: could not rebuild the repaired mesh";
                    ev.warn(&format!("{text} ({}); geometry left unchanged", error_name(e)), pos);
                }
            }
        }
        if report.unfilled_holes > 0 {
            let why = "its rim runs into an edge with three or more faces, or the faces cannot be wound one way";
            ev.warn(&format!("mesh_repair: {} hole(s) left open -- {why}", report.unfilled_holes), pos);
        }
    }
    Ok(bodies)
}
