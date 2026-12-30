//! alpha_wrap(alpha, offset): shrink-wraps the children, or a cloud of points, in a closed skin.
//!
//! The skin follows every hollow that a ball of radius `alpha` can enter, bridges what it cannot, and
//! lies `offset` outside the input. After Portaneri, Rouxel-Labbe, Hemmer, Cohen-Steiner and Alliez,
//! "Alpha Wrapping with an Offset" (SIGGRAPH 2022): the cells of a Delaunay triangulation round the
//! input are carved away from outside, through every face that the ball can pass, widest first. A cell
//! that touches the input is not carved but split by a new point on the offset surface.
//!
//! It ends because no new point is nearer to another than alpha or offset, whichever is less: only so
//! many fit round the input. Rounding can break that, so `insert` checks it.

use super::eval_block;
use super::prelude::*;
use crate::heap::Heap;
use robust::Coord3D;
use std::cell::Cell;
use std::collections::HashMap;
use std::f64::consts::PI;

/// Of the size of the input.
const DEFAULT_ALPHA: f64 = 1.0 / 20.0;
/// Of alpha: small, so that sharp features stay.
const DEFAULT_OFFSET: f64 = 1.0 / 30.0;
/// For a cloud, alpha is at least this many times its usual spacing, or the ball falls through.
const CLOUD_ALPHA: f64 = 1.5;
/// More would run out of memory long before the end.
const MAX_POINTS: usize = if cfg!(test) { 2_000 } else { 5_000_000 };
const TOO_FINE: &str = "alpha or offset is too small for the precision of numbers this large";
/// Of the offset: how far apart faces may lie and still be merged at the end.
const MERGE: f64 = 1.0 / 100.0;

/// The square of a triangle's height over its length: below this it is a sliver, and below the next its
/// corners are in line as far as an f32 says.
const SLIVER2: f64 = 1e-6;
const IN_LINE2: f64 = 1e-14;
/// How well a distance is known, in the unit that `generate_alpha_wrap` works in.
const PRECISION: f64 = 1e-15;
/// An offset less than this, in the same unit, is refused: Manifold merges points 1e-12 of the size apart,
/// and before that rounding decides where the new points go, which may take any number of them.
const LEAST_OFFSET: f64 = 1e-11;

type Tri = [Vec3; 3];

fn vec3(v: f64) -> Vec3 {
    Vec3::new(v, v, v)
}
fn coord(p: Vec3) -> Coord3D<f64> {
    Coord3D { x: p.x, y: p.y, z: p.z }
}
fn orient(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    robust::orient3d(coord(a), coord(b), coord(c), coord(d))
}

/// After Ericson, Real-Time Collision Detection, 5.1.5.
fn closest_on_tri(p: Vec3, &[a, b, c]: &Tri) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let den = 1.0 / (va + vb + vc);
    // The weights of a sliver are off by far more than its width, so only the one across it is used: the
    // place along it is measured afresh.
    let ab2 = dot(ab, ab);
    if va + vb + vc < SLIVER2 * ab2 * ab2 {
        let q = a + ac * (vc * den);
        return q + ab * (dot(ab, p - q) / ab2);
    }
    a + ab * (vb * den) + ac * (vc * den)
}

/// What `closest_on_tri` needs of a triangle much longer than it is wide: its longest side first. One
/// whose corners are in line but for rounding is that side alone, as the sums there would be nothing
/// but rounding.
fn tidied(t: Tri) -> Tri {
    let [a, b, c] = t;
    let length2 = |t: &Tri| dot(t[1] - t[0], t[1] - t[0]);
    let turned = [[b, c, a], [c, a, b]].iter().fold(t, |l, x| if length2(&l) < length2(x) { *x } else { l });
    let [a, b, c] = turned;
    let normal = cross(b - a, c - a);
    let (n2, ab4) = (dot(normal, normal), length2(&turned) * length2(&turned));
    if n2 <= IN_LINE2 * ab4 {
        [a, b, a]
    } else if n2 < SLIVER2 * ab4 {
        turned
    } else {
        t
    }
}

/// Whether a tetrahedron and a triangle overlap: no direction holds them apart.
fn tet_overlaps_tri(q: &[Vec3; 4], t: &Tri) -> bool {
    let apart = |axis: Vec3| {
        let span = |pts: &[Vec3]| {
            pts.iter().map(|p| dot(axis, *p)).fold((1e300f64, -1e300f64), |(lo, hi), d| (lo.min(d), hi.max(d)))
        };
        let ((a0, a1), (b0, b1)) = (span(q), span(t));
        a1 < b0 || b1 < a0
    };
    let faces = [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]];
    let edges = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
    let sides = [t[1] - t[0], t[2] - t[1], t[0] - t[2]];
    !(faces.iter().any(|f| apart(cross(q[f[1]] - q[f[0]], q[f[2]] - q[f[0]])))
        || apart(cross(t[1] - t[0], t[2] - t[0]))
        || edges.iter().any(|e| sides.iter().any(|d| apart(cross(q[e[1]] - q[e[0]], *d)))))
}

enum Kids {
    Tris(std::ops::Range<usize>),
    Nodes(usize, usize),
}
struct BoxNode {
    lo: Vec3,
    hi: Vec3,
    kids: Kids,
}
impl BoxNode {
    fn dist2(&self, p: Vec3) -> f64 {
        (0..3).fold(0.0, |d, k| {
            let e = (self.lo[k] - p[k]).max(0.0).max(p[k] - self.hi[k]);
            d + e * e
        })
    }
}
/// The input as a tree of boxes, to ask how far away it is.
struct Oracle {
    tris: Vec<Tri>,
    nodes: Vec<BoxNode>,
}
impl Oracle {
    fn new(tris: Vec<Tri>) -> Oracle {
        let count = tris.len();
        let tris = tris.into_iter().map(tidied).collect();
        let mut o = Oracle { tris, nodes: vec![] };
        o.build(0..count);
        o
    }
    fn build(&mut self, range: std::ops::Range<usize>) -> usize {
        let (mut lo, mut hi) = (vec3(1e300), vec3(-1e300));
        for p in self.tris[range.clone()].iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let id = self.nodes.len();
        self.nodes.push(BoxNode { lo, hi, kids: Kids::Tris(range.clone()) });
        if range.len() > 4 {
            let size = hi - lo;
            let axis = (1..3).fold(0, |best, k| if size[k] > size[best] { k } else { best });
            let half = range.len() / 2;
            let at = |t: &Tri| t[0][axis] + t[1][axis] + t[2][axis];
            self.tris[range.clone()].select_nth_unstable_by(half, |a, b| at(a).total_cmp(&at(b)));
            let mid = range.start + half;
            let (left, right) = (self.build(range.start..mid), self.build(mid..range.end));
            self.nodes[id].kids = Kids::Nodes(left, right);
        }
        id
    }
    /// Goes through the boxes that `enter` lets through. The triangles in them go to `see`, until it
    /// says that it is enough.
    fn visit(&self, enter: impl Fn(&BoxNode) -> bool, mut see: impl FnMut(&Tri) -> bool) {
        let mut stack = vec![0];
        while let Some(n) = stack.pop() {
            let node: &BoxNode = &self.nodes[n];
            if !enter(node) {
                continue;
            }
            match &node.kids {
                Kids::Nodes(left, right) => stack.extend([*left, *right]),
                Kids::Tris(range) => {
                    if self.tris[range.clone()].iter().any(&mut see) {
                        return;
                    }
                }
            }
        }
    }
    /// The nearest point of the input and its squared distance, without those whose distance is to be
    /// skipped.
    fn nearest(&self, p: Vec3, skip: impl Fn(f64) -> bool) -> (Vec3, f64) {
        let best = Cell::new((vec3(0.0), 1e300));
        let see = |t: &Tri| {
            let c = closest_on_tri(p, t);
            let d = dot(c - p, c - p);
            if d < best.get().1 && !skip(d) {
                best.set((c, d));
            }
            false
        };
        self.visit(|n| n.dist2(p) < best.get().1, see);
        best.get()
    }
    fn closest(&self, p: Vec3) -> Vec3 {
        self.nearest(p, |_| false).0
    }
    fn dist(&self, p: Vec3) -> f64 {
        length(self.closest(p) - p)
    }
    /// How far the nearest input point is that is not at `p` itself.
    fn nearest_other(&self, p: Vec3) -> f64 {
        self.nearest(p, |d| d <= 0.0).1.sqrt()
    }
    fn overlaps_tet(&self, q: &[Vec3; 4]) -> bool {
        let (mut lo, mut hi) = (q[0], q[0]);
        for p in q {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mut found = false;
        let near = |n: &BoxNode| (0..3).all(|k| n.hi[k] >= lo[k] && hi[k] >= n.lo[k]);
        self.visit(near, |t| {
            found = tet_overlaps_tri(q, t);
            found
        });
        found
    }
}

/// A tetrahedron of the triangulation. The first four points stand for infinity.
struct Tet {
    v: [usize; 4],
    /// The neighbour across the face opposite to each corner.
    n: [Option<usize>; 4],
    alive: bool,
    outside: bool,
    infinite: bool,
    /// Another one each time the place is used again.
    generation: u32,
    centre: Vec3,
    /// Squared radius of the sphere through the corners.
    r2: f64,
}
impl Tet {
    fn new(v: [usize; 4], pts: &[Vec3], generation: u32, offset: f64) -> Tet {
        let a = pts[v[0]];
        let [b, d, e] = [1, 2, 3].map(|i| pts[v[i]] - a);
        let den = 2.0 * dot(b, cross(d, e));
        let solve = |x: f64, y: f64, z: f64| (cross(d, e) * x + cross(e, b) * y + cross(b, d) * z) * (1.0 / den);
        let mut o = solve(dot(b, b), dot(d, d), dot(e, e));
        // In a thin cell rounding can leave the corners unequally far from that, by as much as counts next
        // to the offset: correct it once.
        let [x, y, z] = [b, d, e].map(|v| dot(v, v - o * 2.0));
        let most = x.abs().max(y.abs()).max(z.abs());
        if most * most > 1e-6 * offset * offset * dot(o, o) {
            o = o + solve(x, y, z);
        }
        let infinite = v.iter().any(|v| *v < 4);
        Tet { v, n: [None; 4], alive: true, outside: false, infinite, generation, centre: a + o, r2: dot(o, o) }
    }
}
/// A face between an outside cell and an inside one that the ball can pass.
struct Gate {
    width: f64,
    cell: usize,
    face: usize,
    generation: u32,
}
struct Wrapper<'a> {
    oracle: &'a Oracle,
    alpha: f64,
    offset: f64,
    max_points: usize,
    pts: Vec<Vec3>,
    cells: Vec<Tet>,
    free: Vec<usize>,
    gates: Heap<Gate>,
    /// Where the last point went in.
    hint: usize,
    /// For each cell, the last point whose cavity it was in.
    in_cavity: Vec<usize>,
}
impl Wrapper<'_> {
    fn new_cell(&mut self, v: [usize; 4]) -> usize {
        let Some(id) = self.free.pop() else {
            self.cells.push(Tet::new(v, &self.pts, 1, self.offset));
            return self.cells.len() - 1;
        };
        self.cells[id] = Tet::new(v, &self.pts, self.cells[id].generation + 1, self.offset);
        id
    }
    /// The cell that `p` is in: walks towards it.
    fn locate(&self, p: Vec3) -> usize {
        let mut t = self.hint;
        for _ in 0..self.cells.len() + 16 {
            let c = &self.cells[t];
            let next = (0..4).find_map(|f| {
                let mut q = c.v.map(|v| self.pts[v]);
                q[f] = p;
                c.n[f].filter(|_| orient(q[0], q[1], q[2], q[3]) < 0.0)
            });
            match next {
                Some(n) => t = n,
                None => break,
            }
        }
        t
    }
    /// Adds a point (Bowyer-Watson): the cells whose sphere it is in make way. Returns the new ones. None:
    /// it is so near another point that only rounding can have put it there, and the triangulation is no
    /// longer good for anything.
    fn insert(&mut self, p: Vec3) -> Vec<usize> {
        let first = self.locate(p);
        let point = self.pts.len();
        self.pts.push(p);
        self.in_cavity.resize(self.cells.len(), 0);
        self.in_cavity[first] = point;
        let mut cavity = vec![first];
        let mut k = 0;
        while k < cavity.len() {
            for nb in self.cells[cavity[k]].n.into_iter().flatten() {
                if self.in_cavity[nb] == point {
                    continue;
                }
                let [a, b, c, d] = self.cells[nb].v.map(|v| coord(self.pts[v]));
                if robust::insphere(a, b, c, d, coord(p)) > 0.0 {
                    self.in_cavity[nb] = point;
                    cavity.push(nb);
                }
            }
            k += 1;
        }
        struct Rim {
            cell: usize,
            face: usize,
            outer: Option<usize>,
            v: [usize; 4],
        }
        let mut rim = vec![];
        for &cell in &cavity {
            for face in 0..4 {
                let outer = self.cells[cell].n[face];
                if outer.is_some_and(|nb| self.in_cavity[nb] == point) {
                    continue;
                }
                let mut v = self.cells[cell].v;
                v[face] = point;
                // The nearest point of all is a corner here, and the least gap should be 1 of these, not
                // 1/100. False for a NaN too.
                let apart = |i: usize| length(self.pts[v[i]] - p) > self.alpha.min(self.offset) / 100.0;
                if !(0..4).all(|i| i == face || apart(i)) {
                    return vec![];
                }
                rim.push(Rim { cell, face, outer, v });
            }
        }
        for &c in &cavity {
            self.cells[c].alive = false;
            self.cells[c].outside = true; // no part of the skin
            self.free.push(c);
        }
        let mut made = vec![];
        // The faces still without a neighbour, by the edge they share with it.
        let mut open: HashMap<[usize; 2], (usize, usize)> = HashMap::new();
        for r in rim {
            let id = self.new_cell(r.v);
            made.push(id);
            self.cells[id].n[r.face] = r.outer;
            if let Some(outer) = r.outer {
                let o = &mut self.cells[outer];
                let f = (0..4).find(|&f| o.n[f] == Some(r.cell) && !r.v.contains(&o.v[f])).expect("they share it");
                o.n[f] = Some(id);
            }
            for f in (0..4).filter(|f| *f != r.face) {
                let mut edge = [0; 2];
                (0..4).filter(|i| *i != f && *i != r.face).zip(&mut edge).for_each(|(i, e)| *e = r.v[i]);
                edge.sort_unstable();
                match open.remove(&edge) {
                    None => {
                        open.insert(edge, (id, f));
                    }
                    Some((other, g)) => {
                        self.cells[id].n[f] = Some(other);
                        self.cells[other].n[g] = Some(id);
                    }
                }
            }
        }
        self.hint = *made.first().unwrap_or(&self.hint);
        made
    }

    /// Squared radius of the smallest sphere through a face with no point in it.
    fn min_empty_r2(&self, cell: &Tet, f: usize) -> f64 {
        let mut corners = (0..4).filter(|i| *i != f).map(|i| self.pts[cell.v[i]]);
        let a = corners.next().unwrap();
        let (b, d) = (corners.next().unwrap() - a, corners.next().unwrap() - a);
        let normal = cross(b, d);
        let o = (cross(normal, b) * dot(d, d) + cross(d, normal) * dot(b, b)) * (1.0 / (2.0 * dot(normal, normal)));
        let (centre, r2) = (a + o, dot(o, o));
        // push_gates_of() has seen that there is one.
        let Some(nb) = always_some(cell.n[f].map(|n| &self.cells[n])) else { return r2 };
        let along = nb.centre - cell.centre;
        let s = dot(centre - cell.centre, along) / dot(along, along).max(1e-300);
        if (0.0..=1.0).contains(&s) {
            r2
        } else if s < 0.0 {
            cell.r2
        } else {
            nb.r2
        }
    }
    fn push_gates_of(&mut self, id: usize) {
        let cell = &self.cells[id];
        if !cell.outside {
            return;
        }
        for face in 0..4 {
            let inside = |n: usize| !self.cells[n].outside && !self.cells[n].infinite;
            if !cell.n[face].is_some_and(inside) {
                continue;
            }
            let width = self.min_empty_r2(cell, face);
            if width > self.alpha * self.alpha {
                self.gates.push(Gate { width, cell: id, face, generation: cell.generation });
            }
        }
    }

    /// Where the way from `a` to `b` first comes as near as the offset. No step of the distance that
    /// is left can go past it.
    fn first_offset_hit(&self, a: Vec3, b: Vec3) -> Option<Vec3> {
        let way = length(b - a);
        if way <= 0.0 {
            return None;
        }
        let d = (b - a) * (1.0 / way);
        let eps = (self.offset * 1e-6).max(PRECISION).max(way * 3e-16); // no less than what moves the point on
        let mut s = 0.0;
        for _ in 0..100_000 {
            if !(s <= way) {
                break; // NaN too
            }
            let p = a + d * s;
            let gap = self.oracle.dist(p) - self.offset;
            if gap <= eps {
                return (s != 0.0).then_some(p);
            }
            s += gap;
        }
        None
    }
    /// The point that splits a cell that is not to be carved.
    fn split_point(&self, from: &Tet, into: &Tet) -> Option<Vec3> {
        let near = self.oracle.dist(into.centre) < self.offset;
        let hit = if near { self.first_offset_hit(from.centre, into.centre) } else { None };
        if hit.is_some() {
            return hit;
        }
        if !self.oracle.overlaps_tet(&into.v.map(|v| self.pts[v])) {
            return None;
        }
        let c = self.oracle.closest(into.centre);
        let away = into.centre - c;
        let l = length(away);
        Some(c + away * (self.offset / l))
    }

    /// Why it had to stop, unfinished; None when done.
    fn run(&mut self, ev: &Evaluator) -> EvalResult<Option<String>> {
        if self.offset < LEAST_OFFSET {
            return Ok(Some(TOO_FINE.into()));
        }
        // Room for the skin, and for the ball to pass all round it.
        let margin = 2.0 * (self.alpha + self.offset);
        let (lo, hi) = (self.oracle.nodes[0].lo - vec3(margin), self.oracle.nodes[0].hi + vec3(margin));
        let mid = (lo + hi) * 0.5;
        let far = length(hi - lo) * 1000.0;
        let corners = [(far, far, far), (-far, -far, far), (-far, far, -far), (far, -far, -far)];
        self.pts = corners.iter().map(|&(x, y, z)| mid + Vec3::new(x, y, z)).collect();
        self.new_cell([0, 1, 3, 2]); // the way round that `orient` calls positive

        // The corners of the box, each moved a hair so that no sphere goes through more than four.
        let mut seed: u32 = 12345;
        let mut jitter = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            f64::from((seed >> 8) % 1000) * 1e-9
        };
        let size = length(hi - lo).min(1e5 * margin); // so a corner keeps outside the skin
        for i in 0..8 {
            let p = [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] });
            let moved = Vec3::new(jitter(), jitter(), jitter());
            self.insert(Vec3::new(p[0], p[1], p[2]) + moved * size);
        }
        self.cells.iter_mut().filter(|c| c.alive).for_each(|c| c.outside = c.infinite);
        let alive: Vec<usize> = (0..self.cells.len()).filter(|c| self.cells[*c].alive).collect();
        alive.into_iter().for_each(|c| self.push_gates_of(c));

        let (mut seen, mut added) = (0usize, 0);
        while let Some(g) = self.gates.pop() {
            seen += 1;
            if seen & 0xFF == 0 {
                ev.check_cancel()?;
            }
            let from = &self.cells[g.cell];
            // A cell that was outside when its gate was queued stays that until it dies.
            if !from.alive || from.generation != g.generation || never(!from.outside) {
                continue;
            }
            let Some(into) = from.n[g.face].filter(|n| !self.cells[*n].outside && !self.cells[*n].infinite) else {
                continue;
            };
            let Some(p) = self.split_point(from, &self.cells[into]) else {
                self.cells[into].outside = true;
                self.push_gates_of(into);
                continue;
            };
            added += 1;
            if added > self.max_points {
                let why = "alpha or offset is too small for this model: it takes more than";
                return Ok(Some(format!("{why} {MAX_POINTS} points")));
            }
            self.hint = into; // p is a step or two away
            let made = self.insert(p);
            if made.is_empty() {
                return Ok(Some(TOO_FINE.into()));
            }
            for &c in &made {
                self.cells[c].outside = self.cells[c].infinite;
            }
            for &c in &made {
                self.push_gates_of(c);
                for nb in self.cells[c].n.into_iter().flatten() {
                    self.push_gates_of(nb);
                }
            }
        }
        Ok(None)
    }

    /// The faces between inside and outside.
    fn skin(&self) -> MeshGL64 {
        let mut mesh = MeshGL64 { num_prop: 3, ..Default::default() };
        let mut index: HashMap<usize, u64> = HashMap::new();
        for c in self.cells.iter().filter(|c| !c.outside) {
            for f in (0..4).filter(|f| c.n[*f].is_none_or(|nb| self.cells[nb].outside)) {
                let mut r = [0; 3];
                (0..4).filter(|i| *i != f).zip(&mut r).for_each(|(i, r)| *r = c.v[i]);
                if orient(self.pts[r[0]], self.pts[r[1]], self.pts[r[2]], self.pts[c.v[f]]) < 0.0 {
                    r.swap(1, 2);
                }
                for v in r {
                    let next = index.len() as u64;
                    let id = *index.entry(v).or_insert_with(|| {
                        mesh.vert_properties.extend([0, 1, 2].map(|k| self.pts[v][k]));
                        next
                    });
                    mesh.tri_verts.push(id);
                }
            }
        }
        mesh
    }
}

/// The points of a cloud, if it is one.
fn read_points(v: &Value) -> Option<Vec<Vec3>> {
    let point = |v: &Value| {
        let [x, y, z] = v.as_list()?.as_slice() else { return None };
        let number = |v: &Value| v.as_num().filter(|n| n.is_finite());
        Some(Vec3::new(number(x)?, number(y)?, number(z)?))
    };
    v.as_list()?.iter().map(point).collect()
}
fn tris_of(m: &MeshGL) -> impl Iterator<Item = Tri> + '_ {
    let at = |v: u32| {
        let p = &m.vert_properties[v as usize * m.num_prop as usize..];
        Vec3::new(p[0].into(), p[1].into(), p[2].into())
    };
    m.tri_verts.chunks_exact(3).map(move |t| [at(t[0]), at(t[1]), at(t[2])])
}

pub fn resolve_alpha_wrap(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let points = args.get(None, "points");
    if !points.is_undef() && !call.children.is_empty() {
        return Err(ev.error("alpha_wrap: give points= or children, not both", call.node()));
    }
    eval_block(ev, call, &inner)?;
    Ok(CsgParams::from([("alpha", args.get(0, "alpha")), ("offset", args.get(1, "offset")), ("points", points)]))
}

/// The default `alpha`, if there is a size to work it out from.
fn default_alpha(oracle: &Oracle, cloud: &[Vec3], offset: Option<f64>) -> Option<f64> {
    let size = length(oracle.nodes[0].hi - oracle.nodes[0].lo);
    // The offset is the size of an input that has next to none itself.
    let alpha = DEFAULT_ALPHA * size.max(offset.unwrap_or(0.0));
    if cloud.is_empty() || size == 0.0 {
        return (alpha > 0.0).then_some(alpha);
    }
    let mut gaps: Vec<f64> = cloud.iter().map(|p| oracle.nearest_other(*p)).collect();
    let half = gaps.len() / 2;
    let (_, median, _) = gaps.select_nth_unstable_by(half, f64::total_cmp);
    Some(alpha.max(CLOUD_ALPHA * *median))
}

pub fn generate_alpha_wrap(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let pos = Some(&node.position);
    let bodies = flatten_bodies(children);
    let points = param(params, "points");
    let mut cloud = vec![];
    if !points.is_undef() {
        let Some(pts) = read_points(points) else {
            ev.warn("alpha_wrap: points must be a list of [x, y, z] points", pos);
            return Ok(vec![]);
        };
        if pts.is_empty() {
            return Ok(vec![]);
        }
        cloud = pts;
    }
    // A point is a triangle with all its corners in one place.
    let mut tris: Vec<Tri> = cloud.iter().map(|p| [*p; 3]).collect();
    let mut color = None;
    let mut flat = false;
    let mut out = vec![];
    for b in &bodies {
        if b.role != BodyRole::Normal || b.body.is_none() {
            flat |= b.role == BodyRole::Normal && b.section.is_some();
            out.push(b.clone());
            continue;
        }
        let before = tris.len();
        for body in b.body.iter().filter(|_| b.raw_mesh.is_none()) {
            tris.extend(tris_of(&body.get_mesh_gl(-1)));
        }
        tris.extend(b.raw_mesh.iter().flat_map(|raw| tris_of(raw)));
        if tris.len() > before {
            color.get_or_insert(b.color);
        }
    }
    if flat {
        ev.warn("alpha_wrap: 2D children are not wrapped", pos);
    }
    if tris.is_empty() {
        return Ok(out);
    }

    let mut given = |name: &str| match param(params, name) {
        Value::Undef => Some(None),
        Value::Num(n) if *n > 0.0 && n.is_finite() => Some(Some(*n)),
        _ => {
            ev.warn(&format!("alpha_wrap: {name} must be a positive number"), pos);
            None
        }
    };
    let Some(alpha) = given("alpha") else { return Ok(bodies) };
    let Some(offset) = given("offset") else { return Ok(bodies) };

    // Worked in a unit just above the largest number there is, so that powers of it neither overflow nor
    // vanish; a power of two, so that nothing is rounded.
    let numbers = tris.iter().flatten().flat_map(|p| [p.x, p.y, p.z]).chain(alpha).chain(offset);
    let largest = numbers.fold(0.0, |l: f64, n| l.max(n.abs()));
    if largest.is_infinite() {
        ev.warn("alpha_wrap: the children are too large to wrap", pos);
        return Ok(bodies);
    }
    let unit = 2f64.powi(((largest.to_bits() >> 52) as i32 - 1022).clamp(-1000, 1000));
    let tris: Vec<Tri> = tris.iter().map(|t| t.map(|p| p * (1.0 / unit))).collect();
    let cloud: Vec<Vec3> = cloud.iter().map(|p| *p * (1.0 / unit)).collect();
    let (alpha, offset) = (alpha.map(|a| a / unit), offset.map(|o| o / unit));
    let area = tris.iter().map(|[a, b, c]| length(cross(*b - *a, *c - *a)) / 2.0).fold(0.0, f64::max);

    let oracle = Oracle::new(tris);
    let Some(alpha) = alpha.or_else(|| default_alpha(&oracle, &cloud, offset)) else {
        let why = "the input has no size to work alpha out from, so alpha or offset must be given";
        ev.warn(&format!("alpha_wrap: {why}"), pos);
        return Ok(bodies);
    };
    let offset = offset.unwrap_or(DEFAULT_OFFSET * alpha);

    // A face of the skin fits in a circle of radius alpha, so its area is under 1.3 alpha^2, and there are
    // two faces to a point. The skin goes round the largest triangle and a ball of the offset: if that
    // alone takes too many points, the first one is one too many.
    let least = (2.0 * area + 4.0 * PI * offset * offset) / (2.6 * alpha * alpha);
    let mut wrap = Wrapper {
        oracle: &oracle,
        alpha,
        offset,
        max_points: if least > MAX_POINTS as f64 { 0 } else { MAX_POINTS },
        pts: vec![],
        cells: vec![],
        free: vec![],
        gates: Heap::new(|a, b| a.width < b.width),
        hint: 0,
        in_cavity: vec![],
    };
    if let Some(why) = wrap.run(ev)? {
        ev.warn(&format!("alpha_wrap: {why}"), pos);
        return Ok(bodies);
    }
    let mut skin = wrap.skin();
    skin.vert_properties.iter_mut().for_each(|c| *c *= unit);
    let mut body = Solid::from_mesh64(&skin);
    if body.status() != MeshError::NoError {
        ev.warn("alpha_wrap: the skin is not manifold", pos);
    } else {
        body = body.simplify(MERGE * (offset * unit)).into();
        // Manifold merges what is within its own precision.
        if body.is_empty() {
            ev.warn("alpha_wrap: alpha or offset is too small or too large: the skin is lost to rounding", pos);
        }
    }
    let skin = ev.tag_generated(body, node, &Value::Undef);
    out.insert(0, ColoredBody { color: color.flatten(), ..skin });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_that_meets_nothing_has_no_hit() {
        let v = |x: f64, y: f64, z: f64| Vec3::new(x, y, z);
        let oracle = Oracle::new(vec![[v(0., 0., 0.), v(1., 0., 0.), v(0., 1., 0.)]]);
        let wrap = Wrapper {
            oracle: &oracle,
            alpha: 1.0,
            offset: 0.25,
            max_points: 0,
            pts: vec![],
            cells: vec![],
            free: vec![],
            gates: Heap::new(|a, b| a.width < b.width),
            hint: 0,
            in_cavity: vec![],
        };
        let (above, below) = (v(0.2, 0.2, 5.0), v(0.2, 0.2, -5.0));
        let hit = wrap.first_offset_hit(above, below).unwrap();
        assert!((hit.z - 0.25).abs() < 1e-6);
        assert!(wrap.first_offset_hit(above, above).is_none());
        assert!(wrap.first_offset_hit(above, v(9., 9., 5.)).is_none());
    }
    #[test]
    fn a_wrap_that_needs_too_many_points_is_given_up() {
        let ast = openscad_rs_parser::get_ast_from_string("alpha_wrap(alpha=0.02) cube(1);", false, "x").unwrap();
        let ctx = crate::eval_context::EvalContext::make_root(&openscad_rs_parser::build_scopes(&ast));
        let mut ev = Evaluator::new(Default::default());
        let bodies = ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
        assert_eq!(bodies[0].body.as_ref().unwrap().num_tri(), 12); // still the cube
    }
}
