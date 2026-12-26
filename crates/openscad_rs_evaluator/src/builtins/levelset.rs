//! levelset(): the surface where a field of numbers crosses a level. The field is an array of
//! samples, or a function that is sampled here.

use super::eval_block;
use super::prelude::*;
use clipper2_rust::FillRule;
use manifold_rust::manifold::Manifold;
use std::collections::{BTreeMap, HashSet};

pub fn resolve_levelset(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let params = CsgParams::from([
        ("field", args.get(0, "field")),
        ("bounds", args.get(1, "bounds")),
        ("isovalue", args.get_or(2, "isovalue", Value::Num(0.0))),
        ("invert", args.get_or(3, "invert", Value::Bool(false))),
        ("edge", args.get(4, "edge")),
    ]);
    eval_block(ev, call, &inner)?;
    Ok(params)
}

/// Asked before anything is allocated. Not a number is too big too.
fn grid_too_big(dims: &[f64]) -> bool {
    const MAX_SAMPLES: f64 = 1e8;
    let samples: f64 = dims.iter().product();
    samples.is_nan() || samples > MAX_SAMPLES
}
/// Infinity becomes a number so large that it is as good, but can be computed with.
fn field_sample(v: &Value) -> Option<f64> {
    const HUGE: f64 = f64::MAX / 4.0;
    v.as_num().filter(|d| !d.is_nan()).map(|d| d.clamp(-HUGE, HUGE))
}
fn numbers_or_inf(v: &Value) -> Option<Vec<f64>> {
    v.as_list()?.iter().map(|v| v.as_num().filter(|d| !d.is_nan())).collect()
}
fn filled_list(v: &Value) -> Option<&List> {
    v.as_list().filter(|l| !l.is_empty())
}
/// The same spacing, but for rounding.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.max(b)
}

/// The place of an array whose samples are `edge` apart: round the origin.
fn bounds_from_edge(field: &Value, edge: &Value) -> Option<(Vec<f64>, Vec<f64>)> {
    let mut dims = vec![];
    let mut cur = Some(field);
    while let Some(l) = cur.and_then(filled_list).filter(|_| dims.len() < 3) {
        dims.push(l.len());
        cur = l.first();
    }
    if dims.len() < 2 {
        return None;
    }
    let step: Vec<f64> = match edge {
        Value::Num(e) => vec![*e; dims.len()],
        Value::List(l) if l.len() == dims.len() => l.iter().map(Value::as_num).collect::<Option<_>>()?,
        _ => return None,
    };
    let mut hi = vec![];
    for (&step, &n) in step.iter().zip(&dims) {
        if !step.is_finite() || step <= 0.0 || n < 2 {
            return None;
        }
        hi.push(0.5 * step * (n - 1) as f64);
    }
    Some((hi.iter().map(|h| -h).collect(), hi))
}

/// field[i][j][k]
struct Field {
    v: Vec<f64>,
    n: [usize; 3],
}
impl Field {
    fn at(&self, i: usize, j: usize, k: usize) -> f64 {
        self.v[(i * self.n[1] + j) * self.n[2] + k]
    }
    /// `None` unless it is a full block of numbers.
    fn read(v: &Value) -> Option<Field> {
        let xs = filled_list(v)?;
        let ny = filled_list(&xs[0])?.len();
        let nz = filled_list(&filled_list(&xs[0])?[0])?.len();
        if grid_too_big(&[xs.len() as f64, ny as f64, nz as f64]) {
            return None;
        }
        let mut f = Field { v: Vec::with_capacity(xs.len() * ny * nz), n: [xs.len(), ny, nz] };
        for ys in xs.iter() {
            for zs in ys.as_list().filter(|l| l.len() == ny)?.iter() {
                for item in zs.as_list().filter(|l| l.len() == nz)?.iter() {
                    f.v.push(field_sample(item)?);
                }
            }
        }
        Some(f)
    }
}
/// field[i][j]
fn read_plane(v: &Value) -> Option<Vec<Vec<f64>>> {
    let xs = filled_list(v)?;
    let ny = filled_list(&xs[0])?.len();
    let row = |ys: &Value| ys.as_list().filter(|l| l.len() == ny)?.iter().map(field_sample).collect();
    xs.iter().map(row).collect()
}

/// What counts as inside: the values from `lo` to `hi`, or with `invert` all others.
#[derive(Clone, Copy)]
struct Band {
    lo: f64,
    hi: f64,
    invert: bool,
}
impl Band {
    /// How far within the band: positive inside, 0 on its surface.
    fn depth(self, v: f64) -> f64 {
        let d = match (self.lo.is_finite(), self.hi.is_finite()) {
            (true, true) => (v - self.lo).min(self.hi - v),
            (false, true) => self.hi - v,
            (true, false) => v - self.lo,
            (false, false) => 1.0,
        };
        if self.invert {
            -d
        } else {
            d
        }
    }
}

/// The outlines of what is positive in `v`, a grid of `nx` by `ny` samples that is negative all round.
fn marching_squares(v: &[f64], [nx, ny]: [usize; 2], origin: Vec2, spacing: Vec2) -> Polygons {
    let at = |i: usize, j: usize| v[j * nx + i];
    // A corner is known by the grid edge it lies on, so that two cells agree on it.
    let horizontal = |i: usize, j: usize| j * (nx - 1) + i;
    let vertical = |i: usize, j: usize| (nx - 1) * ny + j * nx + i;
    struct Corner {
        at: Vec2,
        next: Vec<usize>,
    }
    let mut corners: BTreeMap<usize, Corner> = BTreeMap::new();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let d = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let mask = (0..4).fold(0, |m, c| m | usize::from(d[c] > 0.0) << c);
            let bottom = (horizontal(i, j), (i, j), (i + 1, j));
            let top = (horizontal(i, j + 1), (i, j + 1), (i + 1, j + 1));
            let left = (vertical(i, j), (i, j), (i, j + 1));
            let right = (vertical(i + 1, j), (i + 1, j), (i + 1, j + 1));
            let mut add = |a: (usize, (usize, usize), (usize, usize)), b: (usize, (usize, usize), (usize, usize))| {
                for ((id, p, q), to) in [(a, b.0), (b, a.0)] {
                    let corner = corners.entry(id).or_insert_with(|| {
                        let (a, b) = (at(p.0, p.1), at(q.0, q.1));
                        let t = if a == b { 0.5 } else { a / (a - b) };
                        let along = |p: usize, q: usize| p as f64 + t * (q as f64 - p as f64);
                        let at =
                            Vec2::new(origin.x + along(p.0, q.0) * spacing.x, origin.y + along(p.1, q.1) * spacing.y);
                        Corner { at, next: vec![] }
                    });
                    corner.next.push(to);
                }
            };
            match mask {
                1 | 14 => add(left, bottom),
                2 | 13 => add(bottom, right),
                3 | 12 => add(left, right),
                4 | 11 => add(right, top),
                6 | 9 => add(bottom, top),
                8 | 7 => add(top, left),
                5 | 10 => {
                    // Two ways to join: the middle of the cell decides.
                    let centre = 0.25 * (d[0] + d[1] + d[2] + d[3]);
                    if (mask == 5) == (centre > 0.0) {
                        add(left, bottom);
                        add(right, top);
                    } else {
                        add(left, top);
                        add(bottom, right);
                    }
                }
                _ => {}
            }
        }
    }
    let mut used = HashSet::new();
    let mut out = vec![];
    for &start in corners.keys() {
        let mut ring = vec![];
        let mut cur = Some(start);
        while let Some(id) = cur.filter(|id| used.insert(*id)) {
            ring.push(corners[&id].at);
            cur = corners[&id].next.iter().copied().find(|n| !used.contains(n));
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// The surface of what is positive in `d`, a grid of samples that is negative all round.
///
/// Each face of a cell joins its crossings by its own four values alone, so the cells on both sides of
/// it agree and the mesh is closed. The pieces of a cell's faces make rings, and each ring a polygon.
fn marching_cubes(d: &[f64], n: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> MeshGL64 {
    // Corner c of a cell is at (c & 1, c >> 1 & 1, c >> 2 & 1). Counter-clockwise from outside.
    const FACES: [[usize; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3]];
    const NONE: u32 = u32::MAX;
    let mut mesh = MeshGL64 { num_prop: 3, ..Default::default() };
    // The vertex on each grid edge.
    let mut edge_vert = vec![NONE; 3 * d.len()];
    let point = |m: &MeshGL64, v: u32| [0, 1, 2].map(|a| m.vert_properties[v as usize * 3 + a]);
    let add_vert = |m: &mut MeshGL64, p: [f64; 3]| {
        m.vert_properties.extend(p);
        (m.vert_properties.len() / 3 - 1) as u32
    };
    let cells = (0..n[2] - 1).flat_map(|k| (0..n[1] - 1).flat_map(move |j| (0..n[0] - 1).map(move |i| [i, j, k])));
    for cell in cells {
        let corner = |c: usize, axis: usize| cell[axis] + (c >> axis & 1);
        let p: [usize; 8] = std::array::from_fn(|c| (corner(c, 2) * n[1] + corner(c, 1)) * n[0] + corner(c, 0));
        let v = p.map(|p| d[p]);
        let inside = v.iter().filter(|v| **v > 0.0).count();
        if inside == 0 || inside == 8 {
            continue;
        }
        let mut vert = |a: usize, b: usize| {
            let (a, b) = (a.min(b), a.max(b));
            let axis = (b - a) / 2;
            let id = &mut edge_vert[3 * p[a] + axis];
            if *id == NONE {
                let t = v[a] / (v[a] - v[b]);
                let along = |x: usize| origin[x] + spacing[x] * (corner(a, x) as f64 + if axis == x { t } else { 0.0 });
                *id = add_vert(&mut mesh, [along(0), along(1), along(2)]);
            }
            *id
        };
        // From where the edge of a face enters the inside to where it leaves it.
        let mut pieces: Vec<(u32, u32)> = Vec::with_capacity(12);
        for f in FACES {
            let mut crossings = [(0, false); 4];
            let mut count = 0;
            for m in 0..4 {
                let (a, b) = (f[m], f[(m + 1) % 4]);
                if (v[a] > 0.0) != (v[b] > 0.0) {
                    crossings[count] = (vert(a, b), v[b] > 0.0);
                    count += 1;
                }
            }
            // With two inside corners on a diagonal, the middle of the face decides if they are joined.
            let joined = count == 4 && v[f[0]] + v[f[1]] + v[f[2]] + v[f[3]] > 0.0;
            for m in (0..count).filter(|m| crossings[*m].1) {
                pieces.push((crossings[m].0, crossings[(m + if joined { count - 1 } else { 1 }) % count].0));
            }
        }
        while !pieces.is_empty() {
            let (first, mut to) = pieces.remove(0);
            let mut ring = vec![first];
            while let Some(next) = pieces.iter().position(|p| p.0 == to) {
                let piece = pieces.remove(next);
                ring.push(piece.0);
                to = piece.1;
            }
            add_polygon(&mut mesh, &ring, point, add_vert);
        }
    }
    mesh
}
fn add_polygon(
    mesh: &mut MeshGL64,
    ring: &[u32],
    point: impl Fn(&MeshGL64, u32) -> [f64; 3],
    add_vert: impl Fn(&mut MeshGL64, [f64; 3]) -> u32,
) {
    let tri = |m: &mut MeshGL64, t: [u32; 3]| m.tri_verts.extend(t.map(u64::from));
    match *ring {
        [a, b, c] => tri(mesh, [a, b, c]),
        [a, b, c, d] => {
            let dist2 = |p: u32, q: u32| {
                let (p, q) = (point(mesh, p), point(mesh, q));
                (0..3).fold(0.0, |s, x| s + (p[x] - q[x]) * (p[x] - q[x]))
            };
            // Cut along the shorter diagonal.
            let cut = if dist2(a, c) <= dist2(b, d) { [[a, b, c], [a, c, d]] } else { [[b, c, d], [b, d, a]] };
            for t in cut {
                tri(mesh, t);
            }
        }
        [_, _, _, _, _, ..] => {
            // It is not flat: a fan from one of its corners could fold over, one from its middle cannot.
            let sum = ring.iter().map(|v| point(mesh, *v)).fold([0.0; 3], |s, p| [0, 1, 2].map(|x| s[x] + p[x]));
            let centre = add_vert(mesh, sum.map(|s| s / ring.len() as f64));
            for (i, &v) in ring.iter().enumerate() {
                tri(mesh, [v, ring[(i + 1) % ring.len()], centre]);
            }
        }
        _ => {}
    }
}

/// The field, as far as it is known before its dimension is.
struct Input<'a> {
    field: &'a Value,
    /// A field that is a function, how many parameters it has, and what it is called in.
    function: Option<(&'a Closure, usize, EvalContext)>,
    lo: Vec<f64>,
    hi: Vec<f64>,
    band: Band,
    /// The sample spacing along each axis, if a usable one is given.
    edge: Option<Vec<f64>>,
}
impl Input<'_> {
    /// The depth of the function's value at a point. What is no number is far off.
    fn call(&self, ev: &mut Evaluator, at: &[f64], node: &NodeRef) -> EvalResult<f64> {
        let (f, _, ctx) = self.function.as_ref().expect("only asked of a function");
        let v = ev.call_closure(f, at.iter().map(|x| (None, Value::Num(*x))).collect(), ctx, node)?;
        Ok(self.band.depth(field_sample(&v).unwrap_or(f64::MAX)))
    }
}

/// The warning for what cannot be used.
type Checked<T> = Result<T, &'static str>;
const TOO_MANY: &str = "levelset(): too many samples; use a larger edge= or smaller bounds";

fn read_input<'a>(ev: &mut Evaluator, params: &'a CsgParams, node: &NodeRef) -> Checked<Input<'a>> {
    let field = param(params, "field");
    let bounds = param(params, "bounds");
    let edge_arg = param(params, "edge");
    let literal = match field.as_closure() {
        None => None,
        Some(c) => Some(
            c.node
                .as_ref()
                .map(|n| (&**c, n.as_::<FunctionLiteral>().parameters.len()))
                .filter(|(_, count)| *count >= 2)
                .ok_or("levelset(): the field function needs function(x,y) for 2D or function(x,y,z) for 3D")?,
        ),
    };
    let from_array = bounds.is_undef() && literal.is_none();
    let given = match bounds.as_list().filter(|l| l.len() == 2) {
        Some(b) => numbers_or_inf(&b[0]).zip(numbers_or_inf(&b[1])),
        None if from_array => bounds_from_edge(field, edge_arg),
        None => None,
    };
    let (lo, hi) = given.filter(|(lo, hi)| lo.len() == hi.len() && matches!(lo.len(), 2 | 3)).ok_or(if from_array {
        "levelset(): a field array needs bounds=, or edge= (its sample spacing) to place it"
    } else {
        "levelset(): bounds must be [[x0,y0],[x1,y1]] or [[x0,y0,z0],[x1,y1,z1]]"
    })?;
    if !lo.iter().zip(&hi).all(|(lo, hi)| hi > lo) {
        return Err("levelset(): bounds must be increasing along every axis");
    }

    let iso = param(params, "isovalue");
    let (mut from, mut to) = (f64::NEG_INFINITY, 0.0);
    match (iso, numbers_or_inf(iso).as_deref()) {
        (Value::Undef, _) => {}
        (Value::Num(v), _) => to = *v,
        (_, Some(&[a, b])) if b > a => (from, to) = (a, b),
        (_, Some([_, _])) => return Err("levelset(): isovalue range must be increasing"),
        _ => return Err("levelset(): isovalue must be a number or a [low, high] range"),
    }
    let band = Band { lo: from, hi: to, invert: truthy(param(params, "invert")) };

    let edge = match edge_arg {
        Value::Undef => None,
        Value::Num(e) if *e > 0.0 => Some(vec![*e; lo.len()]),
        Value::Num(_) => {
            ev.warn("levelset(): edge must be positive", Some(&node.position));
            None
        }
        v => {
            let usable = |e: &Vec<f64>| e.len() == lo.len() && e.iter().all(|e| e.is_finite() && *e > 0.0);
            let edge = numbers_or_inf(v).filter(usable);
            if edge.is_none() {
                let axes = if lo.len() == 2 { "[ex, ey]" } else { "[ex, ey, ez]" };
                let text = format!("levelset(): edge must be a positive number or {axes}");
                ev.warn(&text, Some(&node.position));
            }
            edge
        }
    };
    if edge.is_none() && literal.is_some() {
        return Err("levelset(): a function field needs edge= (the sample spacing)");
    }
    // No context lives this long. The function sees the scope it was written in and the default
    // $-variables.
    let function = literal.map(|(c, count)| {
        let scopes = ev.scopes.clone().expect("a run has scopes");
        // One that captures nothing is a constant, which has no scope noted.
        let written_in = || scopes.borrow().get(c.node.as_ref()?);
        let id = c.scope.or_else(written_in).expect("a function literal is in a scope");
        let root = EvalContext::make_root(&Scope { table: scopes.borrow().clone(), id });
        (c, count, EvalContext { scopes, ..root })
    });
    Ok(Input { field, function, lo, hi, band, edge })
}

pub fn generate_levelset(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let made = match read_input(ev, params, node) {
        Ok(input) if input.lo.len() == 2 => flat_levelset(ev, &input, node)?,
        Ok(input) => solid_levelset(ev, &input, node)?,
        Err(text) => Err(text),
    };
    Ok(match made {
        Ok(body) => body.into_iter().collect(),
        Err(text) => {
            ev.warn(text, Some(&node.position));
            vec![]
        }
    })
}

fn flat_levelset(ev: &mut Evaluator, input: &Input, node: &NodeRef) -> EvalResult<Checked<Option<ColoredBody>>> {
    let (x0, y0) = (input.lo[0], input.lo[1]);
    let (wx, wy) = (input.hi[0] - x0, input.hi[1] - y0);
    let mut plane = None;
    let mut own_samples = false;
    if input.function.is_none() {
        let Some(p) = read_plane(input.field).filter(|p| p.len() >= 2 && p[0].len() >= 2) else {
            return Ok(Err("levelset(): 2D field must be a rectangular field[i][j] of numbers"));
        };
        let (gx, gy) = (wx / (p.len() - 1) as f64, wy / (p[0].len() - 1) as f64);
        own_samples = input.edge.as_ref().is_none_or(|e| same(e[0], gx) && same(e[1], gy));
        plane = Some(p);
    }
    let (fx, fy) = match (&plane, &input.edge) {
        (Some(p), _) if own_samples => (p.len() as f64, p[0].len() as f64),
        (_, Some(e)) => ((wx / e[0]).floor() + 1.0, (wy / e[1]).floor() + 1.0),
        _ => unreachable!("a function has an edge"),
    };
    if grid_too_big(&[fx + 2.0, fy + 2.0]) {
        return Ok(Err(TOO_MANY));
    }
    let (nx, ny) = (fx as usize, fy as usize);
    if nx < 2 || ny < 2 {
        return Ok(Err("levelset(): edge is larger than the bounds"));
    }
    let (sx, sy) = (wx / (nx - 1) as f64, wy / (ny - 1) as f64);

    // With a ring of "outside" round it, so that every outline closes.
    let mut v = vec![-1.0; (nx + 2) * (ny + 2)];
    for i in 0..nx {
        ev.check_cancel()?;
        for j in 0..ny {
            let (x, y) = (x0 + i as f64 * sx, y0 + j as f64 * sy);
            v[(j + 1) * (nx + 2) + i + 1] = match &plane {
                Some(p) if own_samples => input.band.depth(p[i][j]),
                Some(p) => {
                    let u = (x - x0) / wx * (p.len() - 1) as f64;
                    let w = (y - y0) / wy * (p[0].len() - 1) as f64;
                    input.band.depth(bilinear(p, u, w))
                }
                None => input.call(ev, &[x, y], node)?,
            };
        }
    }
    let outlines = marching_squares(&v, [nx + 2, ny + 2], Vec2::new(x0 - sx, y0 - sy), Vec2::new(sx, sy));
    if outlines.is_empty() {
        return Ok(Ok(None));
    }
    let (x1, y1) = (input.hi[0], input.hi[1]);
    let bounds = Section::raw(vec![vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]]);
    let section = Section::new(&outlines, FillRule::EvenOdd).meet(&bounds);
    Ok(Ok((!section.is_empty()).then(|| ColoredBody::flat(section))))
}
/// The value between the samples, at a place counted in samples.
fn bilinear(p: &[Vec<f64>], u: f64, w: f64) -> f64 {
    let cell = |u: f64, n: usize| {
        let i = u.floor().clamp(0.0, (n - 2) as f64);
        (i as usize, (u - i).clamp(0.0, 1.0))
    };
    let ((i, tx), (j, ty)) = (cell(u, p.len()), cell(w, p[0].len()));
    (1.0 - tx) * ((1.0 - ty) * p[i][j] + ty * p[i][j + 1]) + tx * ((1.0 - ty) * p[i + 1][j] + ty * p[i + 1][j + 1])
}

fn solid_levelset(ev: &mut Evaluator, input: &Input, node: &NodeRef) -> EvalResult<Checked<Option<ColoredBody>>> {
    let axes = [0, 1, 2];
    let origin = axes.map(|a| input.lo[a]);
    let width = axes.map(|a| input.hi[a] - origin[a]);
    let mut field = None;
    if let Some((_, count, _)) = &input.function {
        if *count < 3 {
            return Ok(Err("levelset(): a 3D field function needs three parameters, as in function(x,y,z) ..."));
        }
    } else {
        let Some(f) = Field::read(input.field) else {
            let text = "levelset(): field must be a function(x,y,z) or a rectangular field[i][j][k] of numbers";
            return Ok(Err(text));
        };
        if f.n.iter().any(|n| *n < 2) {
            return Ok(Err("levelset(): the field needs at least 2 samples along each axis"));
        }
        let spacing = axes.map(|a| width[a] / (f.n[a] - 1) as f64);
        field = Some((f, spacing));
    }
    // An array at its own spacing is taken as it is.
    let own_samples =
        field.as_ref().filter(|(_, s)| input.edge.as_ref().is_none_or(|e| axes.iter().all(|&a| same(e[a], s[a]))));
    let count = match (own_samples, &input.edge) {
        (Some((_, spacing)), _) => axes.map(|a| (width[a] / spacing[a]).round()),
        // Never coarser than asked.
        (None, Some(edge)) => axes.map(|a| (width[a] / edge[a] - 1e-9).ceil().max(1.0)),
        _ => unreachable!("a function has an edge"),
    };
    if grid_too_big(&count.map(|c| c + 3.0)) {
        return Ok(Err(TOO_MANY));
    }
    let h = own_samples.map_or_else(|| axes.map(|a| width[a] / count[a]), |(_, spacing)| *spacing);

    // With one more sample on each side that is "outside", so that the surface closes.
    let n = count.map(|c| c as usize + 3);
    let mut d = vec![-1.0; n[0] * n[1] * n[2]];
    for k in 0..n[2] - 2 {
        for j in 0..n[1] - 2 {
            for i in 0..n[0] - 2 {
                let at = [i, j, k];
                let p = axes.map(|a| origin[a] + h[a] * at[a] as f64);
                d[((k + 1) * n[1] + j + 1) * n[0] + i + 1] = match (&field, own_samples) {
                    (_, Some((f, _))) => input.band.depth(f.at(i, j, k)),
                    (Some((f, spacing)), _) => {
                        input.band.depth(trilinear(f, axes.map(|a| (p[a] - origin[a]) / spacing[a])))
                    }
                    (None, _) => input.call(ev, &p, node)?,
                };
            }
        }
        ev.check_cancel()?;
    }
    let mesh = marching_cubes(&d, n, axes.map(|a| origin[a] - h[a]), h);
    let solid = Solid::from_mesh64(&mesh);
    if solid.status() != MeshError::NoError {
        return Ok(Err("levelset(): could not build a closed mesh from this field"));
    }
    if solid.is_empty() {
        return Ok(Ok(None));
    }
    let vec3 = |v: [f64; 3]| Vec3::new(v[0], v[1], v[2]);
    let bounds = Manifold::cube(vec3(width), false).translate(vec3(origin));
    let solid = solid.meet(&bounds.into());
    Ok(Ok((!solid.is_empty()).then(|| ColoredBody::solid(solid))))
}
/// The value between the samples, at a place counted in samples.
fn trilinear(f: &Field, g: [f64; 3]) -> f64 {
    let cell = |a: usize| {
        let g = g[a].max(0.0).min((f.n[a] - 1) as f64);
        let i = (g as usize).min(f.n[a] - 2);
        (i, g - i as f64)
    };
    let c = [cell(0), cell(1), cell(2)];
    let mut sum = 0.0;
    for corner in 0..8usize {
        let up = [0, 1, 2].map(|a| corner >> a & 1);
        let w = [0, 1, 2].map(|a| if up[a] == 1 { c[a].1 } else { 1.0 - c[a].1 });
        sum += w[0] * w[1] * w[2] * f.at(c[0].0 + up[0], c[1].0 + up[1], c[2].0 + up[2]);
    }
    sum
}
