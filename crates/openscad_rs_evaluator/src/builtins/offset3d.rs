//! offset() of a solid: r=, delta= and chamfer=, outward and inward.
//!
//! Outward the result is the solid with a slab on each face, a wedge along each convex edge and a cap
//! on each convex corner. Inward the same pieces, built on the solid turned inside out, are taken away
//! from it. Every piece is convex, so it is exact by itself; what goes wrong is the union of thousands
//! of them. Most of what is here makes that union one to be trusted.

use crate::geom::*;
use manifold_rust::linalg::normalize;
use manifold_rust::manifold::Manifold;
use openscad_rs_parser::always;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Offset3DMode {
    Round,
    Delta,
    Chamfer,
}

/// Two normals this close are of one plane.
const FLAT: f64 = 1.0 - 1e-12;
const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);

/// OFFSET3D_TIMING=1 in the environment prints how long each phase takes.
struct PhaseTimer(Option<Instant>);
impl PhaseTimer {
    fn new() -> Self {
        PhaseTimer(std::env::var_os("OFFSET3D_TIMING").map(|_| Instant::now()))
    }
    fn lap(&mut self, what: &str) {
        if let Some(t) = &mut self.0 {
            eprintln!("offset3d {what:<10} {:8.3} s", t.elapsed().as_secs_f64());
            *t = Instant::now();
        }
    }
}

/// f(0), f(1), ... worked out on all cores.
fn parallel_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = vec![];
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                return done;
            }
            done.push((i, f(i)));
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(n);
    let mut all = std::thread::scope(|s| {
        let pool: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
        let mut all = work();
        for t in pool {
            all.extend(t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        }
        all
    });
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, v)| v).collect()
}

type Tri = [usize; 3];
struct Mesh {
    v: Vec<Vec3>,
    t: Vec<Tri>,
}
fn mesh_of(m: &Manifold) -> Mesh {
    let g = m.get_mesh_gl64(-1);
    Mesh {
        v: g.vert_properties.chunks_exact(g.num_prop as usize).map(|p| Vec3::new(p[0], p[1], p[2])).collect(),
        t: g.tri_verts.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect(),
    }
}
fn from_mesh(m: &Mesh) -> Solid {
    Solid::from_mesh64(&MeshGL64 {
        num_prop: 3,
        vert_properties: m.v.iter().flat_map(|v| [v.x, v.y, v.z]).collect(),
        tri_verts: m.t.iter().flatten().map(|v| *v as u64).collect(),
        ..Default::default()
    })
}
/// Only the vertices and triangles, loaded anew: what was done to a solid before leaves a trace that
/// makes later unions go wrong.
fn bare(m: &Manifold) -> Solid {
    from_mesh(&mesh_of(m))
}

fn largest(v: Vec3) -> f64 {
    v.x.max(v.y).max(v.z)
}
fn smallest(v: Vec3) -> f64 {
    v.x.min(v.y).min(v.z)
}
fn max_abs(pts: &[Vec3]) -> f64 {
    pts.iter().fold(0.0, |s: f64, p| s.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()))
}
fn max_of(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NEG_INFINITY, f64::max)
}
/// The cell of a grid that `p` rounds to.
fn rounded(p: Vec3, grid: f64) -> [i64; 3] {
    [p.x, p.y, p.z].map(|c| (c / grid).round() as i64)
}

/// The planes of a mesh's faces: n.x = c.
fn planes_of(m: &Manifold) -> Vec<(Vec3, f64)> {
    let mesh = mesh_of(m);
    let plane = |t: &Tri| {
        let a = mesh.v[t[0]];
        let n = cross(mesh.v[t[1]] - a, mesh.v[t[2]] - a);
        let l = length(n);
        let n = n / l;
        (l > 0.0 || l.is_nan()).then(|| (n, dot(n, a)))
    };
    mesh.t.iter().filter_map(plane).collect()
}

/// Where three planes meet.
fn solve3(r: [Vec3; 3], b: [f64; 3]) -> Option<Vec3> {
    let (c12, c20, c01) = (cross(r[1], r[2]), cross(r[2], r[0]), cross(r[0], r[1]));
    let det = dot(r[0], c12);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let x = (c12 * b[0] + c20 * b[1] + c01 * b[2]) / det;
    [x.x, x.y, x.z].iter().all(|c| c.is_finite()).then_some(x)
}

/// Eigenvectors, the columns of the first result, and eigenvalues of a symmetric matrix (cyclic Jacobi).
fn eigen_sym3(mut a: [[f64; 3]; 3]) -> ([[f64; 3]; 3], [f64; 3]) {
    let mut vectors = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2];
        if off <= 1e-300 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = if th >= 0.0 { 1.0 } else { -1.0 } / (th.abs() + (th * th + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            let turn = |x: f64, y: f64| (c * x - s * y, s * x + c * y);
            for row in &mut a {
                (row[p], row[q]) = turn(row[p], row[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = turn(a[p][k], a[q][k]);
            }
            for row in &mut vectors {
                (row[p], row[q]) = turn(row[p], row[q]);
            }
        }
    }
    (vectors, [a[0][0], a[1][1], a[2][2]])
}

/// The hull, made where the points spread alike along every axis and moved back: the library loses
/// whole corners of a long thin set.
fn whitened_hull(pts: &[Vec3]) -> Solid {
    let count = pts.len() as f64;
    let c = pts.iter().fold(ZERO, |c, p| c + *p) / count;
    let mut a = [[0.0; 3]; 3];
    for p in pts {
        let q = *p - c;
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += q[i] * q[j];
            }
        }
    }
    let (vectors, values) = eigen_sym3(a.map(|row| row.map(|x| x / count)));
    let s = values.map(|l| l.max(0.0).sqrt());
    let (max, min) = (s[0].max(s[1]).max(s[2]), s[0].min(s[1]).min(s[2]));
    if min <= 1e-12 * max {
        return Manifold::hull(pts).into(); // flat
    }
    let axes = [0, 1, 2].map(|j| Vec3::new(vectors[0][j], vectors[1][j], vectors[2][j]));
    let white = |p: &Vec3| {
        let q = *p - c;
        Vec3::new(dot(axes[0], q) / s[0], dot(axes[1], q) / s[1], dot(axes[2], q) / s[2])
    };
    let hull = Manifold::hull(&pts.iter().map(white).collect::<Vec<_>>());
    bare(&hull.transform(&Mat3x4 { x: axes[0] * s[0], y: axes[1] * s[1], z: axes[2] * s[2], w: c }))
}

/// The hull, checked to hold its points. Points almost in one place made the library's too small, so
/// they are merged, on a coarser grid where that does not help.
fn hull_checked(pts: &[Vec3]) -> Solid {
    if pts.len() < 4 {
        return Solid::default();
    }
    let scale = max_abs(pts).max(1.0);
    let mut hull = Solid::default();
    for grid in [1e-12, 1e-9, 1e-7] {
        let q = scale * grid;
        let keys: BTreeSet<[i64; 3]> = pts.iter().map(|p| rounded(*p, q)).collect();
        if keys.len() < 4 {
            return Solid::default();
        }
        let merged: Vec<Vec3> = keys.iter().map(|k| Vec3::new(k[0] as f64, k[1] as f64, k[2] as f64) * q).collect();
        hull = whitened_hull(&merged);
        let planes = planes_of(&hull);
        // The library drops points within 1e-8 of a face on purpose.
        if merged.iter().all(|p| planes.iter().all(|(n, c)| dot(*p, *n) <= c + 1e-6 * scale)) {
            return hull;
        }
    }
    hull
}

/// A ball of radius 1 with its corners on the true sphere.
fn sphere_dirs(segs: usize) -> Vec<Vec3> {
    let rings = (segs / 2).max(2);
    let mut out = vec![];
    for i in 0..=rings {
        let th = PI * i as f64 / rings as f64;
        for j in 0..segs {
            let ph = 2.0 * PI * j as f64 / segs as f64;
            out.push(Vec3::new(th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()));
        }
    }
    out
}

/// One normal of each direction.
fn distinct(ns: &[Vec3]) -> Vec<Vec3> {
    let mut keep = vec![false; ns.len()];
    for (k, n) in ns.iter().enumerate() {
        keep[ns.iter().position(|m| dot(*n, *m) >= FLAT).unwrap_or(k)] = true;
    }
    ns.iter().zip(keep).filter(|(_, keep)| *keep).map(|(n, _)| *n).collect()
}
/// The point `t` from `p` on the way to `q`, but at most halfway.
fn toward(p: Vec3, q: Vec3, t: f64) -> Vec3 {
    let u = q - p;
    let l = length(u);
    if l > 0.0 {
        p + u * (t.min(0.5 * l) / l)
    } else {
        p
    }
}
fn miter(n1: Vec3, n2: Vec3) -> Vec3 {
    (n1 + n2) / (1.0 + dot(n1, n2))
}

/// The corners of what the planes with normals `ns`, all `d` away from `pv`, bound.
#[doc(hidden)]
pub fn corner_points(pv: Vec3, ns: &[Vec3], d: f64) -> Vec<Vec3> {
    let mut out = vec![];
    if ns.len() > 6 {
        // They are the faces of the dual hull that do not go round the origin.
        let dual_points: Vec<Vec3> = std::iter::once(ZERO).chain(ns.iter().map(|n| *n / d)).collect();
        let dual = mesh_of(&hull_checked(&dual_points));
        for t in &dual.t {
            let r = t.map(|v| dual.v[v]);
            if r.iter().all(|r| length(*r) >= 1e-12) {
                // One in a plane with the origin has none. As the hull's points are on a grid of 1e-12,
                // it can seem to have one very far off.
                out.extend(solve3(r, [1.0; 3]).filter(|x| length(*x) < 1e9 * d).map(|x| pv + x));
            }
        }
        return out;
    }
    for (i, a) in ns.iter().enumerate() {
        for (j, b) in ns.iter().enumerate().skip(i + 1) {
            for c in &ns[j + 1..] {
                let r = [*a, *b, *c];
                let Some(x) = solve3(r, r.map(|n| dot(n, pv) + d)) else { continue };
                if ns.iter().all(|n| dot(*n, x - pv) <= d * (1.0 + 1e-9)) {
                    out.push(x);
                }
            }
        }
    }
    out
}

/// Cuts `w` to n.x <= c for each plane, but only by those that still cut it: the worst one each time.
fn trim_all(mut w: Solid, mut planes: Vec<(Vec3, f64)>, tol: f64) -> Solid {
    while !w.is_empty() && !planes.is_empty() {
        let mesh = mesh_of(&w);
        let (mut best, mut worst) = (0, f64::NEG_INFINITY);
        for (j, (n, c)) in planes.iter().enumerate() {
            let over = max_of(mesh.v.iter().map(|v| dot(*v, *n) - c));
            if over > worst {
                (best, worst) = (j, over);
            }
        }
        if worst <= tol {
            break;
        }
        let (n, c) = planes.remove(best);
        w = w.trim_by_plane(-n, -c).into();
    }
    w
}
/// Keeps what is at most `d` beyond `pv` along each normal.
fn clip_planes(w: Solid, normals: &[Vec3], pv: Vec3, d: f64) -> Solid {
    let planes = distinct(normals).into_iter().map(|n| (n, dot(n, pv) + d)).collect();
    trim_all(w, planes, 1e-12 * max_abs(&[pv]).max(1.0))
}

struct Edge {
    a: usize,
    b: usize,
    /// The triangles at it.
    ts: Vec<usize>,
}
/// How a piece is made: planned one after another, made all at once.
enum Job {
    Hull(Vec<Vec3>),
    /// Along the edge between two vertices, from the triangles beside it.
    Wedge {
        pts: Vec<Vec3>,
        ends: [usize; 2],
        tris: Vec<usize>,
    },
    /// The mitered corner at a vertex.
    Cap {
        pts: Vec<Vec3>,
        v: usize,
    },
}
/// What a convex edge at a vertex has: the normals of its faces, and the vertex at the other end.
struct ConvexEdge {
    n1: Vec3,
    n2: Vec3,
    other: usize,
}

/// Makes the pieces.
struct Builder<'a> {
    v: &'a [Vec3],
    t: Vec<Tri>,
    d: f64,
    mode: Offset3DMode,
    ball: Vec<Vec3>,
    /// The plane of each triangle.
    n: Vec<Vec3>,
    off: Vec<f64>,
    scale: f64,
    /// Each piece starts this far behind the surface, so that no face of it lies on the solid's own.
    e: f64,
    edges: Vec<Edge>,
    edge_index: HashMap<(usize, usize), usize>,
    vert_faces: Vec<Vec<usize>>,
    /// A vertex with a neighbour in front of one of its faces.
    concave_at: Vec<bool>,
    /// The triangles across the convex edges of each triangle.
    convex_nbr: Vec<Vec<usize>>,
    /// The connected part, and the flat face, that each triangle is in.
    part: Vec<usize>,
    flat: Vec<usize>,
    concave_parts: HashSet<usize>,
    /// The triangles of each flat face.
    members: BTreeMap<usize, Vec<usize>>,
    /// Flat faces of which nothing is left at this distance.
    gone: HashSet<usize>,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}
/// The directed edges of a triangle, each with the corner opposite.
fn sides(t: &Tri) -> [(usize, usize, usize); 3] {
    [(t[0], t[1], t[2]), (t[1], t[2], t[0]), (t[2], t[0], t[1])]
}
fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}
fn unite(root: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(root, a), find(root, b));
    root[a] = b;
}

impl<'a> Builder<'a> {
    /// How far a sliver of a neighbour reaches, of `d`: pieces that touch exactly leave cracks.
    const SLIVER: f64 = 1e-3;

    fn new(mesh: &'a Mesh, d: f64, mode: Offset3DMode, segs: usize, flip: bool) -> Self {
        let mut t = mesh.t.clone();
        if flip {
            t.iter_mut().for_each(|t| t.swap(0, 2));
        }
        let v = &mesh.v[..];
        let normal = |t: &Tri| {
            let n = cross(v[t[1]] - v[t[0]], v[t[2]] - v[t[0]]);
            let l = length(n);
            if l > 0.0 {
                n / l
            } else {
                ZERO
            }
        };
        let n: Vec<Vec3> = t.iter().map(normal).collect();
        let off = t.iter().zip(&n).map(|(t, n)| dot(*n, v[t[0]])).collect();
        let scale = max_abs(v).max(1.0);
        let mut b = Builder {
            v,
            t,
            d,
            mode,
            ball: sphere_dirs(segs),
            n,
            off,
            scale,
            e: d.min((1e-5 * d).max(1e-9 * scale)),
            edges: vec![],
            edge_index: HashMap::new(),
            vert_faces: vec![],
            concave_at: vec![],
            convex_nbr: vec![],
            part: vec![],
            flat: vec![],
            concave_parts: HashSet::new(),
            members: BTreeMap::new(),
            gone: HashSet::new(),
        };
        if mode != Offset3DMode::Round {
            b.index_edges();
            b.classify();
        }
        b
    }
    fn build(&self) -> Vec<Solid> {
        let jobs = self.plan();
        let mut made = parallel_map(jobs.len(), |i| bare(&self.make(&jobs[i])));
        made.retain(|m| !m.is_empty());
        made
    }
    fn plan(&self) -> Vec<Job> {
        if self.mode == Offset3DMode::Round {
            // Each triangle swept by the ball.
            let swept = |(t, n): (&Tri, &Vec3)| {
                let corners = t.map(|v| self.v[v]);
                let behind = corners.iter().map(|p| *p - *n * self.e);
                Job::Hull(behind.chain(corners.iter().flat_map(|p| self.ball_at(*p))).collect())
            };
            return self.t.iter().zip(&self.n).map(swept).collect();
        }
        let mut jobs = vec![];
        self.slabs(&mut jobs);
        let convex_edges = self.wedges(&mut jobs);
        self.caps(&convex_edges, &mut jobs);
        jobs
    }
    fn ball_at(&self, p: Vec3) -> impl Iterator<Item = Vec3> + '_ {
        self.ball.iter().map(move |b| p + *b * self.d)
    }

    fn other_vertex(&self, t: usize, a: usize, b: usize) -> usize {
        self.t[t].into_iter().find(|v| *v != a && *v != b).unwrap_or(self.t[t][0])
    }
    fn across(&self, t: usize, a: usize, b: usize) -> usize {
        let ts = &self.edges[self.edge_index[&key(a, b)]].ts;
        if ts[0] == t {
            ts[1]
        } else {
            ts[0]
        }
    }
    fn is_flat(&self, t: usize, u: usize) -> bool {
        dot(self.n[t], self.n[u]) > FLAT
    }
    fn is_convex(&self, t: usize, u: usize, a: usize, b: usize) -> bool {
        !self.is_flat(t, u) && dot(self.n[t], self.v[self.other_vertex(u, a, b)] - self.v[a]) < 0.0
    }
    fn index_edges(&mut self) {
        self.vert_faces = vec![vec![]; self.v.len()];
        for (t, tri) in self.t.iter().enumerate() {
            for (a, b, _) in sides(tri) {
                let at = *self.edge_index.entry(key(a, b)).or_insert(self.edges.len());
                if at == self.edges.len() {
                    self.edges.push(Edge { a: a.min(b), b: a.max(b), ts: vec![] });
                }
                self.edges[at].ts.push(t);
            }
            tri.iter().for_each(|v| self.vert_faces[*v].push(t));
        }
    }

    fn classify(&mut self) {
        let mut nbr = vec![vec![]; self.v.len()];
        for e in &self.edges {
            nbr[e.a].push(e.b);
            nbr[e.b].push(e.a);
        }
        // To have no concave edge is not enough: a neighbour can still stand in front of a face that
        // it has no edge with. By more than the angle that FLAT calls flat, or a cube whose sides are
        // flat to 1e-8 lost its corners.
        let slack = (2.0 * (1.0 - FLAT)).sqrt();
        let concave = |v: usize| {
            let front = |t: &usize| {
                nbr[v].iter().any(|u| {
                    let w = self.v[*u] - self.v[v];
                    dot(self.n[*t], w) > (1e-9 * self.scale).max(slack * length(w))
                })
            };
            self.vert_faces[v].iter().any(front)
        };
        let mut concave_at: Vec<bool> = (0..self.v.len()).map(concave).collect();
        let vanished: Vec<bool> = (0..self.t.len()).map(|t| self.vanishes(t)).collect();

        let count = self.t.len();
        let mut convex_nbr = vec![vec![]; count];
        let (mut part, mut flat): (Vec<usize>, Vec<usize>) = ((0..count).collect(), (0..count).collect());
        for e in &self.edges {
            let (t1, t2) = (e.ts[0], e.ts[1]);
            if self.is_convex(t1, t2, e.a, e.b) {
                convex_nbr[t1].push(t2);
                convex_nbr[t2].push(t1);
            }
            unite(&mut part, t1, t2);
            if self.is_flat(t1, t2) {
                unite(&mut flat, t1, t2);
            }
        }
        self.part = (0..count).map(|t| find(&mut part, t)).collect();
        self.flat = (0..count).map(|t| find(&mut flat, t)).collect();
        let is_concave = |e: &&Edge| !self.is_flat(e.ts[0], e.ts[1]) && !self.is_convex(e.ts[0], e.ts[1], e.a, e.b);
        for e in self.edges.iter().filter(is_concave) {
            (concave_at[e.a], concave_at[e.b]) = (true, true);
        }
        self.concave_parts = self.edges.iter().filter(is_concave).map(|e| self.part[e.ts[0]]).collect();
        for t in 0..count {
            self.members.entry(self.flat[t]).or_default().push(t);
        }
        // Of a whole face: a small triangle of it vanishes long before the face does.
        let gone = self.members.iter().filter(|(_, ts)| ts.iter().all(|t| vanished[*t]));
        self.gone = gone.map(|(g, _)| *g).collect();
        self.concave_at = concave_at;
        self.convex_nbr = convex_nbr;
    }
    /// Whether a triangle moved out by `d`, inside the planes halfway to its neighbours, is inside out.
    fn vanishes(&self, t: usize) -> bool {
        let bounds = sides(&self.t[t]).map(|(a, b, _)| {
            let g = self.across(t, a, b);
            let k = if self.is_convex(t, g, a, b) { self.n[g] - self.n[t] } else { self.away(t, a, b) };
            let k = normalize(k);
            (k, dot(k, self.v[a]))
        });
        let n = self.n[t];
        let corner = |k: usize| {
            let ((k0, c0), (k1, c1)) = (bounds[(k + 2) % 3], bounds[k]);
            solve3([n, k0, k1], [self.off[t] + self.d, c0, c1])
        };
        let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { return true };
        dot(cross(b - a, c - a), n) <= 0.0
    }
    /// In the plane of a triangle, square to its edge and away from its third corner.
    fn away(&self, t: usize, a: usize, b: usize) -> Vec3 {
        cross(self.v[b] - self.v[a], self.n[t])
    }

    // --- slabs ---

    /// Each a little wider than its face past the edges that are not convex. A side wall in the plane
    /// of the next face would leave a fin without thickness.
    fn slabs(&self, jobs: &mut Vec<Job>) {
        let mut slab = |outline: &[Vec3], n: Vec3| {
            let bottom = outline.iter().map(|p| *p - n * self.e);
            let top = outline.iter().map(|p| *p + n * self.d);
            jobs.push(Job::Hull(bottom.chain(top).collect()));
        };
        let mut done = vec![false; self.t.len()];
        for (g, ts) in self.members.iter().filter(|(_, ts)| ts.len() >= 2) {
            if let Some(outline) = self.convex_face(*g, ts) {
                ts.iter().for_each(|t| done[*t] = true);
                slab(&outline, self.n[ts[0]]);
            }
        }
        for t in (0..self.t.len()).filter(|t| !done[*t]) {
            let mut outline = self.t[t].map(|v| self.v[v]).to_vec();
            for (a, b, _) in sides(&self.t[t]) {
                if !self.is_convex(t, self.across(t, a, b), a, b) {
                    let k = normalize(self.away(t, a, b));
                    outline.push(self.v[a] + k * self.e);
                    outline.push(self.v[b] + k * self.e);
                }
            }
            slab(&outline, self.n[t]);
        }
    }
    /// The outline of a flat face, if it is convex and has no hole.
    fn convex_face(&self, g: usize, ts: &[usize]) -> Option<Vec<Vec3>> {
        let n = self.n[ts[0]];
        let corners: BTreeSet<usize> = ts.iter().flat_map(|t| self.t[*t]).collect();
        let mut wide = vec![];
        for &t in ts {
            for (a, b, _) in sides(&self.t[t]) {
                let u = self.across(t, a, b);
                if self.flat[u] == g {
                    continue;
                }
                let inward = cross(n, self.v[b] - self.v[a]);
                let tol = 1e-9 * self.scale * length(inward);
                if corners.iter().any(|v| dot(inward, self.v[*v] - self.v[a]) < -tol) {
                    return None;
                }
                if !self.is_convex(t, u, a, b) {
                    let k = -normalize(inward);
                    wide.push(self.v[a] + k * self.e);
                    wide.push(self.v[b] + k * self.e);
                }
            }
        }
        let all: Vec<Vec3> = corners.iter().map(|v| self.v[*v]).chain(wide).collect();
        Some(self.corners_2d(&all, n)).filter(|q| q.len() >= 3)
    }
    /// The hull of points in one plane, without those on its sides (Andrew's monotone chain).
    fn corners_2d(&self, pts: &[Vec3], n: Vec3) -> Vec<Vec3> {
        let axis = if n.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
        let u = normalize(cross(n, axis));
        let w = cross(n, u);
        let mut flat: Vec<(f64, f64, usize)> =
            pts.iter().enumerate().map(|(i, p)| (dot(*p, u), dot(*p, w), i)).collect();
        flat.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let tol = 1e-12 * self.scale * self.scale;
        let turn = |o: usize, a: usize, b: usize| {
            let (o, a, b) = (flat[o], flat[a], flat[b]);
            (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
        };
        let mut hull: Vec<usize> = vec![];
        let mut add = |i: usize, least: usize| {
            while hull.len() >= least && turn(hull[hull.len() - 2], hull[hull.len() - 1], i) <= 0.0 {
                hull.pop();
            }
            hull.push(i);
            hull.len()
        };
        let lower = (0..flat.len()).fold(0, |_, i| add(i, 2));
        (0..flat.len() - 1).rev().for_each(|i| {
            add(i, lower + 1);
        });
        hull.pop();
        // Only now those on a side but for rounding. The walk above cannot drop them: where a side runs
        // along w its order is up to rounding too, and a midpoint that came before a corner took the
        // corner out.
        let mut i = 0;
        while i < hull.len() && hull.len() > 2 {
            let n = hull.len();
            if turn(hull[(i + n - 1) % n], hull[i], hull[(i + 1) % n]) > tol {
                i += 1;
            } else {
                hull.remove(i);
                i = i.saturating_sub(1);
            }
        }
        hull.iter().map(|i| pts[flat[*i].2]).collect()
    }

    // --- clipping of mitered pieces ---

    /// The triangles whose moved planes may clip a piece built on `start`.
    fn reach(&self, start: &[usize]) -> Vec<bool> {
        let part = self.part[start[0]];
        if !self.concave_parts.contains(&part) {
            // Convex: every plane bounds it.
            return self.part.iter().map(|p| *p == part).collect();
        }
        // Only into faces that vanished, and from those to all their neighbours.
        let mut seen = HashSet::new();
        let mut todo: Vec<usize> = vec![];
        for t in start {
            if seen.insert(self.flat[*t]) {
                todo.extend(&self.members[&self.flat[*t]]);
            }
        }
        while let Some(f) = todo.pop() {
            for g in &self.convex_nbr[f] {
                let face = self.flat[*g];
                if seen.contains(&face) {
                    continue;
                }
                if self.gone.contains(&face) {
                    seen.insert(face);
                    todo.extend(&self.members[&face]);
                } else if self.gone.contains(&self.flat[f]) {
                    seen.insert(face);
                }
            }
        }
        self.flat.iter().map(|f| seen.contains(f)).collect()
    }
    /// Clips a mitered piece by the planes that bound the offset there though they do not meet at its
    /// own vertices.
    fn clip_far(&self, w: Solid, base: &[Vec3], pts: &[Vec3], reach: &[bool]) -> Solid {
        let tol = 1e-9 * self.scale;
        let mut planes = vec![];
        for j in (0..self.t.len()).filter(|j| reach[*j]) {
            let (n, off) = (self.n[j], self.off[j]);
            if base.iter().any(|b| dot(n, *b) - off > tol) {
                continue;
            }
            if max_of(pts.iter().map(|p| dot(n, *p) - off)) > self.d + tol {
                planes.push((n, off + self.d));
            }
        }
        trim_all(w, planes, tol)
    }

    // --- wedges ---

    /// The ends of the straight edge that this one is part of.
    fn chain_ends(&self, e: &Edge) -> (usize, usize) {
        let faces = |e: &Edge| key(self.flat[e.ts[0]], self.flat[e.ts[1]]);
        let want = faces(e);
        let walk = |mut from: usize, mut v: usize| {
            for _ in 0..self.edges.len() {
                let next = self.vert_faces[v].iter().flat_map(|t| sides(&self.t[*t])).find_map(|(a, b, _)| {
                    let other = if a == v { b } else { a };
                    if (a != v && b != v) || other == from {
                        return None;
                    }
                    let x = &self.edges[self.edge_index[&key(a, b)]];
                    // Every edge of a solid has two faces.
                    (always(x.ts.len() == 2) && faces(x) == want).then_some(other)
                });
                match next.filter(|n| *n != e.a && *n != e.b) {
                    Some(next) => (from, v) = (v, next),
                    None => break,
                }
            }
            v
        };
        (walk(e.b, e.a), walk(e.a, e.b))
    }
    /// One for each straight convex edge, however many edges of triangles it is made of. Returns the
    /// convex edges at each vertex.
    fn wedges(&self, jobs: &mut Vec<Job>) -> Vec<Vec<ConvexEdge>> {
        let mut at_vertex: Vec<Vec<ConvexEdge>> = self.v.iter().map(|_| vec![]).collect();
        let mut chains: BTreeMap<(usize, usize), Vec<&Edge>> = BTreeMap::new();
        for e in &self.edges {
            let (t1, t2) = (e.ts[0], e.ts[1]);
            if !self.is_convex(t1, t2, e.a, e.b) {
                continue;
            }
            let (n1, n2) = (self.n[t1], self.n[t2]);
            at_vertex[e.a].push(ConvexEdge { n1, n2, other: e.b });
            at_vertex[e.b].push(ConvexEdge { n1, n2, other: e.a });
            let (a, b) = self.chain_ends(e);
            chains.entry(key(a, b)).or_default().push(e);
        }
        let (d, e_) = (self.d, self.e);
        for ((ea, eb), chain) in chains {
            let (n1, n2) = (self.n[chain[0].ts[0]], self.n[chain[0].ts[1]]);
            let (pa, pb) = (self.v[ea], self.v[eb]);
            let back = (n1 + n2) * e_;
            let mut pts = vec![pa - back, pb - back, pa + n1 * d, pb + n1 * d, pa + n2 * d, pb + n2 * d];
            let mut tris = vec![];
            for e in chain {
                for &t in &e.ts {
                    tris.push(t);
                    // A sliver of the slab beside it.
                    let (c, n) = (self.v[self.other_vertex(t, e.a, e.b)], self.n[t]);
                    for p in [self.v[e.a], self.v[e.b]] {
                        let q = toward(p, c, Self::SLIVER * d);
                        pts.extend([q + -n * e_, q + n * d]);
                    }
                }
            }
            if self.mode != Offset3DMode::Delta {
                jobs.push(Job::Hull(pts));
                continue;
            }
            let m = miter(n1, n2);
            pts.push(pa + m * d);
            pts.push(pb + m * d);
            jobs.push(Job::Wedge { pts, ends: [ea, eb], tris });
        }
        at_vertex
    }

    // --- caps ---

    fn caps(&self, convex_edges: &[Vec<ConvexEdge>], jobs: &mut Vec<Job>) {
        let (d, delta) = (self.d, self.mode == Offset3DMode::Delta);
        for (v, faces) in self.vert_faces.iter().enumerate().filter(|(_, f)| !f.is_empty()) {
            let ns = distinct(&faces.iter().map(|t| self.n[*t]).collect::<Vec<_>>());
            let pv = self.v[v];
            let sum = ns.iter().fold(ZERO, |s, n| s + *n);
            let mut pts = vec![pv - sum * self.e];
            pts.extend(ns.iter().map(|n| pv + *n * d));
            let edges = &convex_edges[v];
            if edges.is_empty() {
                // What is above a concave vertex can lie beside every slab.
                if ns.len() >= 2 {
                    for &t in faces {
                        for c in self.t[t].into_iter().filter(|c| *c != v) {
                            pts.push(toward(pv, self.v[c], Self::SLIVER * d) + self.n[t] * d);
                        }
                    }
                    jobs.push(Job::Hull(pts));
                }
                continue;
            }
            if delta && self.concave_at[v] && ns.len() >= 2 {
                // At a saddle the cap below does not hold the ball, which is always in the offset.
                jobs.push(Job::Hull(self.ball_at(pv).collect()));
            }
            if ns.len() < 3 {
                continue;
            }
            for e in edges {
                let q = toward(pv, self.v[e.other], Self::SLIVER * d);
                pts.push(q + e.n1 * d);
                pts.push(q + e.n2 * d);
                if delta {
                    pts.push(q + miter(e.n1, e.n2) * d);
                }
            }
            if !delta || self.concave_at[v] {
                jobs.push(Job::Hull(pts));
                continue;
            }
            pts.extend(corner_points(pv, &ns, d));
            if ns.len() <= 16 {
                for (i, a) in ns.iter().enumerate() {
                    let opposite = |b: &Vec3| dot(*a, *b) <= -1.0 + 1e-9;
                    pts.extend(ns[i + 1..].iter().filter(|b| !opposite(b)).map(|b| pv + miter(*a, *b) * d));
                }
            } else {
                pts.extend(edges.iter().map(|e| pv + miter(e.n1, e.n2) * d));
            }
            jobs.push(Job::Cap { pts, v });
        }
    }

    fn make(&self, job: &Job) -> Solid {
        let normals = |v: usize| self.vert_faces[v].iter().map(|t| self.n[*t]).collect::<Vec<_>>();
        match job {
            Job::Hull(pts) => hull_checked(pts),
            Job::Wedge { pts, ends, tris } => {
                let mut w = hull_checked(pts);
                for v in ends.iter().filter(|v| !self.concave_at[**v]) {
                    w = clip_planes(w, &normals(*v), self.v[*v], self.d);
                }
                self.clip_far(w, &ends.map(|v| self.v[v]), pts, &self.reach(tris))
            }
            Job::Cap { pts, v } => {
                let pv = self.v[*v];
                let mut cap = hull_checked(pts);
                // The true corner always holds the ball, a hull of a few points of it may not.
                let planes = planes_of(&cap);
                let outside = |p: Vec3| planes.iter().any(|(n, c)| dot(p, *n) > c + 1e-9 * self.scale);
                if self.ball_at(pv).any(outside) {
                    cap = hull_checked(&pts.iter().copied().chain(self.ball_at(pv)).collect::<Vec<_>>());
                }
                let cap = clip_planes(cap, &normals(*v), pv, self.d);
                self.clip_far(cap, &[pv], pts, &self.reach(&self.vert_faces[*v]))
            }
        }
    }
}

// --- the union of the pieces ---

/// Neighbours next to each other (Morton order), so that the first unions are of pieces that overlap.
fn spatial_order(pieces: &[Solid]) -> Vec<Solid> {
    if pieces.len() < 3 {
        return pieces.to_vec();
    }
    let mut all = Box3::default();
    let centres: Vec<Vec3> = pieces
        .iter()
        .map(|p| {
            let b = p.bounding_box();
            let c = (b.min + b.max) / 2.0;
            all.union_point(c);
            c
        })
        .collect();
    let size = all.max - all.min;
    let size = Vec3::new(size.x.max(1e-300), size.y.max(1e-300), size.z.max(1e-300));
    // 21 bits to every third of 63
    let spread = |x: f64| {
        let x = x as u64 & 0x1fffff;
        let x = (x | x << 32) & 0x1f00000000ffff;
        let x = (x | x << 16) & 0x1f0000ff0000ff;
        let x = (x | x << 8) & 0x100f00f00f00f00f;
        let x = (x | x << 4) & 0x10c30c30c30c30c3;
        (x | x << 2) & 0x1249249249249249
    };
    let mut keys: Vec<(u64, usize)> = centres
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = (*c - all.min) / size * f64::from((1 << 21) - 1);
            (spread(f.x) | spread(f.y) << 1 | spread(f.z) << 2, i)
        })
        .collect();
    keys.sort_unstable();
    keys.iter().map(|(_, i)| pieces[*i].clone()).collect()
}
fn union_pieces(pieces: &[Solid]) -> Solid {
    Solid::batch(OpType::Add, spatial_order(pieces))
}

/// The pieces of which the union lost something: outward each must be in the result, inward out of it.
/// Pieces whose boxes do not meet are checked together.
fn lost_pieces(pieces: &[Solid], result: &Solid, want_inside: bool, e: f64) -> Vec<usize> {
    let u = bare(result);
    let boxes: Vec<Box3> = pieces.iter().map(|p| p.bounding_box()).collect();
    let cell = boxes.iter().fold(0.0, |c: f64, b| c.max(largest(b.size())));
    if !(cell > 0.0) {
        return vec![];
    }
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut group_of = vec![0; pieces.len()];
    for (i, b) in boxes.iter().enumerate() {
        let k = [b.min.x, b.min.y, b.min.z].map(|c| (c / cell).floor() as i64);
        let mut used = HashSet::new();
        for near in 0..27 {
            let at = [k[0] + near / 9 - 1, k[1] + near / 3 % 3 - 1, k[2] + near % 3 - 1];
            let others = grid.get(&at).into_iter().flatten();
            used.extend(others.filter(|j| boxes[**j].does_overlap_box(b)).map(|j| group_of[*j]));
        }
        let free = (0..).find(|g| !used.contains(g)).expect("there is always another number");
        if free == groups.len() {
            groups.push(vec![]);
        }
        groups[free].push(i);
        group_of[i] = free;
        grid.entry(k).or_default().push(i);
    }
    let lost = parallel_map(groups.len(), |g| {
        let group: Vec<Manifold> = groups[g].iter().map(|i| (*pieces[*i]).clone()).collect();
        let whole = Solid::from(Manifold::compose(&group));
        let rest = if want_inside { whole.minus(&u) } else { whole.meet(&u) };
        let mut lost = vec![];
        for part in if rest.is_empty() { vec![] } else { rest.decompose() } {
            let (volume, area) = (part.volume().abs(), part.surface_area());
            // The pieces reach `e` behind the surface: what is that thin is no loss.
            if !(2.0 * volume > 10.0 * e * area) {
                continue;
            }
            let b = part.bounding_box();
            lost.extend(groups[g].iter().filter(|i| boxes[**i].does_overlap_box(&b)));
        }
        lost
    });
    lost.into_iter().flatten().collect::<BTreeSet<_>>().into_iter().collect()
}

/// Joins to `result` again what the union lost, at most three times.
fn with_all_pieces(
    mut result: Solid,
    pieces: &[Solid],
    want_inside: bool,
    e: f64,
    join: impl Fn(Solid, &Solid) -> Solid,
) -> Solid {
    for _ in 0..3 {
        let lost = lost_pieces(pieces, &result, want_inside, e);
        if lost.is_empty() {
            break;
        }
        let again: Vec<Solid> = lost.iter().map(|i| pieces[*i].clone()).collect();
        result = join(bare(&result), &union_pieces(&again));
    }
    result
}

// --- the check of what came out ---

/// How often a closed mesh goes round a point, by solid angles.
fn winding(x: Vec3, m: &Mesh) -> f64 {
    let sum = m.t.iter().fold(0.0, |sum, t| {
        let [a, b, c] = t.map(|v| m.v[v] - x);
        let (la, lb, lc) = (length(a), length(b), length(c));
        let num = dot(a, cross(b, c));
        let den = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        sum + num.atan2(den)
    });
    sum / (2.0 * PI)
}
/// A point inside a shell, or inside the hole that it bounds: just off its largest triangle.
fn probe(shell: &Solid) -> Vec3 {
    let m = mesh_of(shell);
    let (mut best, mut area, mut normal) = (0, -1.0, ZERO);
    for (i, t) in m.t.iter().enumerate() {
        let n = cross(m.v[t[1]] - m.v[t[0]], m.v[t[2]] - m.v[t[0]]);
        if length(n) > area {
            (best, area, normal) = (i, length(n), n);
        }
    }
    // A shell with volume has a triangle with area.
    let n = if always(area > 0.0) { normal / area } else { ZERO };
    let step = 1e-3 * (smallest(shell.bounding_box().size()) + 1e-12);
    let [a, b, c] = m.t[best].map(|v| m.v[v]);
    (a + b + c) / 3.0 + n * if shell.volume() < 0.0 { step } else { -step }
}
/// Leaves out the shells and holes that a point inside them shows to be none. The pieces themselves
/// are asked, which are exact, not their union.
#[doc(hidden)]
pub fn clean_shells(out: Solid, a: &Solid, make_pieces: impl Fn() -> Vec<Solid>, d: f64) -> Solid {
    let tiny = 1e-9 * a.volume().abs().max((d * d * d).abs());
    let mut parts: Vec<Solid> =
        out.decompose().into_iter().filter(|p| p.volume().abs() > tiny).map(Solid::from).collect();
    if parts.len() <= 1 && parts.iter().all(|p| p.volume() > 0.0) {
        return parts.pop().unwrap_or(out);
    }
    let pieces: Vec<(Box3, Vec<(Vec3, f64)>)> =
        make_pieces().iter().map(|p| (p.bounding_box(), planes_of(p))).collect();
    let in_pieces = |x: Vec3| {
        pieces.iter().filter(|(b, _)| b.contains_point(x)).any(|(_, planes)| {
            // The normals are rounded: an exact test calls points of a cap outside it.
            let scale = planes.iter().fold(max_abs(&[x]).max(1.0), |s, (_, c)| s.max(c.abs()));
            planes.iter().all(|(n, c)| dot(*n, x) <= c + 1e-9 * scale)
        })
    };
    let mesh = mesh_of(a);
    let in_a = |x: Vec3| winding(x, &mesh) > 0.5;
    struct Shell {
        /// Right side out.
        body: Solid,
        hole: bool,
        inside: Vec3,
        bounds: Box3,
    }
    let mut shells = vec![];
    for p in parts {
        let x = probe(&p);
        let hole = p.volume() < 0.0;
        let real = match (d > 0.0, hole) {
            (true, true) => !in_a(x) && !in_pieces(x),
            (true, false) => !p.clone().meet(a).is_empty(),
            (false, true) => !in_a(x) || in_pieces(x),
            (false, false) => in_a(x) && !in_pieces(x),
        };
        if real {
            let bounds = p.bounding_box();
            let mut body = p;
            if hole {
                let mut m = mesh_of(&body);
                m.t.iter_mut().for_each(|t| t.swap(0, 2));
                body = from_mesh(&m);
            }
            shells.push(Shell { body, hole, inside: x, bounds });
        }
    }
    // From the outside in: a solid inside a hole is added after that hole is taken out, and then its
    // own holes. How deep a shell is, is how many holes it is in.
    let mut levels: Vec<[Vec<Solid>; 2]> = vec![];
    for (i, p) in shells.iter().enumerate() {
        let others = shells.iter().enumerate().filter(|(j, v)| *j != i && v.hole);
        let around = others.filter(|(_, v)| v.bounds.contains_box(&p.bounds));
        let depth = around.filter(|(_, v)| winding(p.inside, &mesh_of(&v.body)) > 0.5).count();
        levels.resize_with(levels.len().max(depth + 1), Default::default);
        levels[depth][usize::from(p.hole)].push(p.body.clone());
    }
    let mut result = Solid::default();
    for (i, [solids, holes]) in levels.iter().enumerate() {
        if !solids.is_empty() {
            let joined = union_pieces(solids);
            result = if i == 0 { joined } else { result.plus(&joined) };
        }
        if !holes.is_empty() {
            result = result.minus(&union_pieces(holes));
        }
    }
    result
}

// --- convex solids ---

fn unit_normal(m: &Mesh, t: &Tri) -> Vec3 {
    normalize(cross(m.v[t[1]] - m.v[t[0]], m.v[t[2]] - m.v[t[0]]))
}
/// One closed surface without a concave edge.
fn is_convex_solid(m: &Mesh) -> bool {
    if m.t.len() < 4 {
        return false;
    }
    let normals: Vec<Vec3> = m.t.iter().map(|t| unit_normal(m, t)).collect();
    let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, t) in m.t.iter().enumerate() {
        for (a, b, _) in sides(t) {
            edges.entry(key(a, b)).or_default().push(i);
        }
    }
    let mut root: Vec<usize> = (0..m.t.len()).collect();
    let tol = 1e-9 * max_abs(&m.v).max(1.0);
    for ((a, _), ts) in &edges {
        let [t1, t2] = ts[..] else { unreachable!("an edge of a solid has two triangles") };
        unite(&mut root, t1, t2);
        let front = |v: &usize| dot(normals[t1], m.v[*v] - m.v[*a]) > tol;
        if dot(normals[t1], normals[t2]) <= FLAT && m.t[t2].iter().any(front) {
            return false;
        }
    }
    let first = find(&mut root, 0);
    (0..m.t.len()).all(|t| find(&mut root, t) == first)
}
/// The mitered offset of a convex solid: the hull of the corners of the pieces that fill it. `None`
/// unless it is shown to be right.
fn convex_offset(mesh: &Mesh, pieces: &[Solid], d: f64) -> Option<Solid> {
    let tol = 1e-9 * max_abs(&mesh.v).max(1.0);
    let face = |t: &Tri| {
        let n = unit_normal(mesh, t);
        (n, dot(n, mesh.v[t[0]]) + d)
    };
    let faces: Vec<(Vec3, f64)> = mesh.t.iter().map(face).collect();
    let mut near: BTreeMap<[i64; 3], Vec3> = BTreeMap::new();
    for v in pieces.iter().flat_map(|p| mesh_of(p).v) {
        near.entry(rounded(v, 10.0 * tol)).or_insert(v);
    }
    let all: Vec<Vec3> = near.into_values().collect();
    // A corner lies on planes that hold it from all sides. More points would only confuse the hull.
    let is_corner = |i: usize| {
        let mut on = vec![];
        for (n, c) in &faces {
            let w = dot(*n, all[i]) - c;
            if w > 10.0 * tol {
                return false;
            }
            if w > -10.0 * tol {
                on.push(*n);
            }
        }
        on.len() >= 3
            && (1..on.len()).any(|i| {
                let c = cross(on[0], on[i]);
                length(c) >= 1e-9 && on[i + 1..].iter().any(|n| dot(c, *n).abs() > 1e-9)
            })
    };
    let corner = parallel_map(all.len(), is_corner);
    let pts: Vec<Vec3> = all.iter().zip(corner).filter(|(_, corner)| *corner).map(|(p, _)| *p).collect();
    if pts.len() < 4 {
        return None;
    }
    let hull = whitened_hull(&pts);
    is_convex_offset(&hull, &all, &faces, tol).then_some(hull)
}
/// Whether `hull` is one solid without a hole that holds all `points` and stays within `planes`.
#[doc(hidden)] // `pub` for the tests: what it refuses comes of rounding, now and then.
pub fn is_convex_offset(hull: &Solid, points: &[Vec3], planes: &[(Vec3, f64)], tol: f64) -> bool {
    let within = |pts: &[Vec3], planes: &[(Vec3, f64)]| {
        parallel_map(pts.len(), |i| planes.iter().all(|(n, c)| dot(pts[i], *n) <= c + 10.0 * tol)).iter().all(|ok| *ok)
    };
    !hull.is_empty()
        && hull.genus() == 0
        && hull.decompose().len() == 1
        && within(points, &planes_of(hull))
        && within(&mesh_of(hull).v, planes)
}

/// Whether a triangle is less than `width` across.
fn has_hairline(mesh: &Mesh, width: f64) -> bool {
    mesh.t.iter().any(|t| {
        let [a, b, c] = t.map(|v| mesh.v[v]);
        length(cross(b - a, c - a)) < width * length(b - a).max(length(c - b)).max(length(a - c))
    })
}

fn offset_centred(given: &Solid, d: f64, mode: Offset3DMode, segs: usize) -> Solid {
    if d.abs() < 1e-7 * largest(given.bounding_box().size()).max(1.0) {
        return given.clone(); // Less than can be told apart in a part of this size.
    }
    let mut timer = PhaseTimer::new();
    let mut mesh = mesh_of(given);
    let scale = max_abs(&mesh.v).max(1.0);
    let tiny = 1e-9 * given.volume().abs().max((d * d * d).abs());
    // The shells with more volume than `least`, and their genus in all.
    let shape = |x: &Manifold, least: f64| {
        let shells: Vec<Manifold> = x.decompose().into_iter().filter(|c| c.volume().abs() > least).collect();
        (shells.len(), shells.iter().map(|c| c.genus()).sum::<i32>())
    };
    let same = |new: &Solid, old: &Solid, off: f64, least: f64| {
        (new.volume() - old.volume()).abs() <= off && shape(new, least) == shape(old, least)
    };
    // The simpler one, if nothing but the triangles changed.
    let if_same = |new: Solid, old: Solid| if same(&new, &old, tiny, tiny) { new } else { old };
    // Every piece is a source of its own, and simplify() merges nothing across sources.
    let simplified = |x: Solid| if_same(x.as_original().simplify(0.0).into(), x);

    // A step narrower than the hair the pieces are grown by has no normal to speak of, or one that has
    // nothing to do with the part, and outward its miter goes anywhere (a 2e-11 nick in a box gave a
    // volume of 3e9). Taken out first, and only as a whole: with the next narrowest left standing, half
    // collapsed, that one's normal is no better.
    let mut m = given.clone();
    if d > 0.0 && has_hairline(&mesh, 1e-9 * scale) {
        for hair in [1e-9 * scale, 1e-8 * scale, 1e-7 * scale] {
            let s: Solid = bare(given).simplify(hair).into();
            let cleaned = mesh_of(&s);
            if !has_hairline(&cleaned, 30.0 * hair) && same(&s, given, tiny + hair * given.surface_area(), 0.0) {
                (m, mesh) = (s, cleaned);
                break;
            }
        }
    }
    let m = &m;

    let mut pieces = vec![];
    let swept = mode == Offset3DMode::Round && d > 0.0;
    let mut simple;
    if swept {
        let ball: Vec<Vec3> = sphere_dirs(segs).iter().map(|b| *b * d).collect();
        simple = simplified(m.minkowski_sum(&hull_checked(&ball)).into());
        timer.lap("simplify");
    } else {
        // Grown by a hair: offsets that meet exactly are then joined, not left to rounding.
        let grown = d.abs() + 1e-9 * scale;
        pieces = Builder::new(&mesh, grown, mode, segs, d < 0.0).build();
        timer.lap("pieces");
        let convex = d > 0.0 && mode == Offset3DMode::Delta && is_convex_solid(&mesh);
        let hull = if convex { convex_offset(&mesh, &pieces, d + 1e-9 * scale) } else { None };
        let tools = match hull {
            Some(hull) => {
                pieces.clear();
                hull
            }
            None => union_pieces(&pieces),
        };
        timer.lap("union");
        let join = |a: Solid, b: &Solid| if d > 0.0 { a.plus(b) } else { a.minus(b) };
        let out = join(m.clone(), &tools);
        out.num_tri(); // builds it
        timer.lap("A+-tools");
        simple = simplified(out);
        timer.lap("simplify");
        let e = grown.min((1e-5 * grown).max(1e-9 * scale));
        simple = with_all_pieces(simple, &pieces, d > 0.0, e, |a, lost| simplified(join(a, lost)));
    }
    timer.lap("lost");
    let make_pieces = || if swept { Builder::new(&mesh, d, mode, segs, false).build() } else { pieces.clone() };
    let res = clean_shells(simple, m, make_pieces, d);
    timer.lap("clean");
    if_same(bare(&res).simplify(1e-9 * scale).into(), res)
}

/// `m` made larger by `d`, or smaller where that is negative. `segs`: of the full circles of round
/// edges.
pub fn offset3d(m: &Solid, d: f64, mode: Offset3DMode, segs: i32) -> Solid {
    if d == 0.0 || m.is_empty() || !d.is_finite() {
        return m.clone();
    }
    // At the origin: far from it the library loses material.
    let b = m.bounding_box();
    let c = (b.min + b.max) / 2.0;
    // And at a size of 1 or more, as the smallest lengths it tells apart are set against that: a power
    // of two moves no digit. Not so large that the rounding of a place far from the origin shows (1e-16
    // of it). A huge part is made smaller, as the squares of 1e160 are infinite.
    let size = max_abs(&[b.max - c]).max(d.abs()).max(1e-6 * max_abs(&[c]));
    let up = if size < 1.0 || size > 1e15 { 2f64.powi((-size.log2()).ceil().min(1000.0) as i32) } else { 1.0 };
    let mut mesh = mesh_of(&m.translate(-c));
    mesh.v.iter_mut().for_each(|v| *v = *v * up);
    let mut mesh = mesh_of(&offset_centred(&from_mesh(&mesh), d * up, mode, segs.max(3) as usize));
    mesh.v.iter_mut().for_each(|v| *v = *v / up + c);
    from_mesh(&mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    const Y: Vec3 = Vec3::new(0.0, 1.0, 0.0);
    const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    #[test]
    fn what_has_no_answer_gives_none() {
        assert!(solve3([X, X, Y], [1.0; 3]).is_none());
        assert_eq!(solve3([X, Y, Z], [1.0, 2.0, 3.0]), Some(Vec3::new(1.0, 2.0, 3.0)));
        // Three planes that have no corner do not take part.
        assert_eq!(corner_points(ZERO, &[X, X * -1.0, Y, Z], 1.0).len(), 2);
        assert_eq!(toward(X, X, 1.0), X);
        assert_eq!(toward(ZERO, X * 4.0, 1.0), X);
    }
    #[test]
    fn a_hull_needs_four_points_that_are_not_flat() {
        assert!(hull_checked(&[ZERO, X, Y]).is_empty());
        assert!(hull_checked(&[ZERO, X, Y, Y]).is_empty());
        assert_eq!(hull_checked(&[ZERO, X, Y, X + Y]).volume(), 0.0);
        assert!((hull_checked(&[ZERO, X, Y, Z]).volume() - 1.0 / 6.0).abs() < 1e-12);
    }
    #[test]
    fn a_mesh_with_too_little_of_it_is_not_convex() {
        let mesh = Mesh { v: vec![ZERO, X, Y], t: vec![[0, 1, 2], [0, 1, 1]] };
        assert!(!is_convex_solid(&mesh));
        // Nor has a triangle without area a normal.
        let b = Builder::new(&mesh, 1.0, Offset3DMode::Round, 8, false);
        assert_eq!(b.n, [Z, ZERO]);
    }
    #[test]
    fn a_vanished_face_is_reached_with_all_round_it() {
        let boxed = |x, y, z| Solid::from(Manifold::cube(Vec3::new(x, y, z), false));
        let mesh = mesh_of(&boxed(3.0, 3.0, 1.0).plus(&boxed(1.0, 3.0, 3.0)));
        let mut b = Builder::new(&mesh, 1.0, Offset3DMode::Delta, 8, false);
        let faces = |b: &Builder, seen: Vec<bool>| {
            seen.iter().zip(&b.flat).filter(|(s, _)| **s).map(|(_, f)| *f).collect::<HashSet<_>>()
        };
        let at = |n: Vec3, off: f64| (0..b.t.len()).find(|t| b.n[*t] == n && b.off[*t] == off).unwrap();
        let (top, end) = (at(Z, 3.0), at(X, 3.0));
        let step = at(Z, 1.0);
        assert_eq!(faces(&b, b.reach(&[end])), HashSet::from([b.flat[end]]));
        // The step touches the end and the two sides, and is not convex to the wall.
        b.gone = HashSet::from([b.flat[step]]);
        let seen = faces(&b, b.reach(&[end]));
        assert_eq!(seen.len(), 4);
        assert!(seen.contains(&b.flat[step]) && !seen.contains(&b.flat[top]));
        // A plane that the piece starts beyond does not cut it.
        let all = vec![true; b.t.len()];
        let far = [Vec3::new(9.0, 9.0, 9.0)];
        assert_eq!(b.clip_far(boxed(1.0, 1.0, 1.0), &far, &far, &all).volume(), 1.0);
    }
    #[test]
    fn a_piece_that_the_union_lost_is_found() {
        let cube = Solid::from(Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false));
        assert_eq!(lost_pieces(&[cube.clone()], &Solid::default(), true, 1e-9), [0]);
        assert!(lost_pieces(&[cube.clone()], &cube, true, 1e-9).is_empty());
    }
    #[test]
    #[allow(non_snake_case)]
    fn Offset3D__APieceTheUnionLostIsAddedAgainThreeTimesAtMost() {
        let cube = Solid::from(Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false));
        let tries = std::cell::Cell::new(0);
        let join = |a: Solid, b: &Solid| {
            tries.set(tries.get() + 1);
            if tries.get() == 2 { a.plus(b) } else { a }
        };
        assert_eq!(with_all_pieces(Solid::default(), &[cube.clone()], true, 1e-9, join).volume(), 1.0);
        assert_eq!(tries.take(), 2);
        assert!(with_all_pieces(Solid::default(), &[cube], true, 1e-9, |a, _| a).is_empty());
    }
    #[test]
    fn a_shell_away_from_the_solid_is_left_out() {
        let cube = Solid::from(Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false));
        let away = cube.transform(&Mat3x4 { w: Vec3::new(9.0, 0.0, 0.0), ..NO_TURN });
        assert_eq!(clean_shells(cube.clone().plus(&away), &cube, Vec::new, 1.0).volume(), 1.0);
    }
    #[test]
    fn corners_that_are_not_those_of_the_offset_make_no_hull() {
        let cube = mesh_of(&Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false));
        let piece = |size: f64| Solid::from(Manifold::cube(Vec3::new(size, size, size), true));
        assert!(convex_offset(&cube, &[], 1.0).is_none());
        assert!(convex_offset(&cube, &[piece(9.0)], 1.0).is_none());
        let right = piece(3.0).transform(&Mat3x4 { w: Vec3::new(0.5, 0.5, 0.5), ..NO_TURN });
        assert!((convex_offset(&cube, &[right], 1.0).unwrap().volume() - 27.0).abs() < 1e-9);
    }
}
