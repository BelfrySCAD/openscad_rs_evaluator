//! roof(): over an outline, as high at each point as the outline is far away.
//!
//! It is built from the Voronoi diagram of the outline's edges. In the cell of an edge the roof is a
//! plane that rises at 45 degrees, in the cell of an inward corner a cone round the corner. The other
//! method, "straight", has no cones: see `straight_skeleton`.

use super::booleans::to_section;
use super::straight_skeleton::StraightSkeleton;
use super::{eval_block, param, prelude::*};
use crate::segments::Discretizer;
use boostvoronoi::prelude::{BvError, Line, Point, SourceCategory};
use clipper2_rust::{union_subjects_64, FillRule, Point64};
use manifold_rust::linalg::{cross2, dot2, length_2};
use manifold_rust::polygon::triangulate_idx;
use manifold_rust::types::PolyVert;
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;

/// Contours whose coordinates are whole numbers: the diagram needs a grid.
pub(super) type Contours = Vec<Vec<Vec2>>;

/// Exact places as a key.
type Place = [u64; 2];
fn place(p: Vec2) -> Place {
    [p.x + 0.0, p.y + 0.0].map(f64::to_bits) // no -0
}

/// The mesh as it grows, in steps of the grid.
pub(super) struct RoofMesh {
    to_world: f64,
    at: HashMap<Place, usize>,
    points: Vec<Vec3>,
    /// Each from its least vertex on.
    triangles: BTreeSet<[usize; 3]>,
}
impl RoofMesh {
    pub fn new(to_world: f64) -> Self {
        RoofMesh { to_world, at: HashMap::new(), points: vec![], triangles: BTreeSet::new() }
    }
    /// The one vertex at this place.
    pub fn vertex(&mut self, p: Vec2, z: f64) -> usize {
        if let Some(i) = self.at.get(&place(p)) {
            return *i;
        }
        let i = self.add_vertex(p, z);
        self.at.insert(place(p), i);
        i
    }
    /// A new vertex, even where there is one.
    pub fn add_vertex(&mut self, p: Vec2, z: f64) -> usize {
        self.points.push(Vec3::new(p.x, p.y, z) * self.to_world);
        self.points.len() - 1
    }
    pub fn height(&self, i: usize) -> f64 {
        self.points[i].z / self.to_world
    }
    pub fn position(&self, i: usize) -> Vec2 {
        Vec2::new(self.points[i].x, self.points[i].y) / self.to_world
    }
    /// One that meets its own reverse cancels it: the two enclose nothing.
    pub fn triangle(&mut self, a: usize, b: usize, c: usize) {
        if a == b || b == c || c == a {
            return;
        }
        let key = |mut t: [usize; 3]| {
            let least = if t[1] < t[0] && t[1] < t[2] { 1 } else { 2 * usize::from(t[2] < t[0] && t[2] < t[1]) };
            t.rotate_left(least);
            t
        };
        if !self.triangles.remove(&key([a, c, b])) {
            self.triangles.insert(key([a, b, c]));
        }
    }
    pub fn fill(&mut self, loops: &[Vec<usize>], up: bool) {
        let mut polygons = vec![];
        for l in loops {
            let mut ids = l.clone();
            ids.dedup();
            while ids.len() > 1 && ids.first() == ids.last() {
                ids.pop();
            }
            if ids.len() >= 3 {
                polygons.push(ids.iter().map(|i| PolyVert { pos: self.position(*i), idx: *i as i32 }).collect());
            }
        }
        if polygons.is_empty() {
            return;
        }
        for t in triangulate_idx(&polygons, -1.0, true) {
            let [a, b, c] = [t.x, t.y, t.z].map(|i| i as usize);
            if up {
                self.triangle(a, b, c)
            } else {
                self.triangle(a, c, b)
            }
        }
    }
    pub fn build(self) -> Solid {
        let mut used = vec![false; self.points.len()];
        self.triangles.iter().flatten().for_each(|i| used[*i] = true);
        let mut bounds = Box3::default();
        self.points.iter().zip(&used).filter(|(_, used)| **used).for_each(|(p, _)| bounds.union_point(*p));
        // An unused vertex far out would make the library's tolerance so large that the roof collapses.
        let far = |p: &Vec3| p.x.abs().max(p.y.abs()).max(p.z.abs()) > 16.0 * bounds.scale();
        let stray = self.points.iter().zip(&used).any(|(p, used)| !used && far(p));
        let mut to = vec![0; self.points.len()];
        let mut kept = vec![];
        for (i, p) in self.points.iter().enumerate() {
            to[i] = kept.len() as u64 / 3;
            if used[i] || !stray {
                kept.extend([p.x, p.y, p.z]);
            }
        }
        let mut mesh = MeshGL64 {
            num_prop: 3,
            vert_properties: kept,
            tri_verts: self.triangles.iter().flatten().map(|i| to[*i]).collect(),
            ..Default::default()
        };
        let body = Solid::from_mesh64(&mesh);
        if body.status() == MeshError::NoError {
            return body;
        }
        mesh.merge();
        Solid::from_mesh64(&mesh)
    }
}

// --- the Voronoi roof ---

struct HalfEdge {
    cell: usize,
    twin: usize,
    next: usize,
    prev: usize,
    /// Its vertex, unless it comes from infinity.
    start: Option<usize>,
    curved: bool,
}
struct Cell {
    source: usize,
    category: SourceCategory,
    edge: Option<usize>,
}
impl Cell {
    fn is_corner(&self) -> bool {
        self.category != SourceCategory::Segment
    }
}
/// Each vertex with an edge that starts there.
type Vertices = Vec<(Vec2, usize)>;

fn diagram(edges: &[OutlineEdge]) -> Result<(Vec<Cell>, Vec<HalfEdge>, Vertices), BvError> {
    let point = |p: Vec2| Point::new(p.x as i32, p.y as i32);
    let lines = edges.iter().map(|e| Line::new(point(e.a), point(e.b)));
    let d = boostvoronoi::prelude::Builder::<i32>::default().with_segments(lines)?.build()?;
    let cell = |c: &boostvoronoi::prelude::Cell| {
        let (source, category) = c.source_index_2();
        Cell { source: source.usize(), category, edge: c.get_incident_edge().map(|e| e.usize()) }
    };
    let half_edge = |e: &boostvoronoi::prelude::Edge| {
        Ok(HalfEdge {
            cell: e.cell()?.usize(),
            twin: e.twin()?.usize(),
            next: e.next()?.usize(),
            prev: e.prev()?.usize(),
            start: e.vertex0().map(|v| v.usize()),
            curved: e.is_curved(),
        })
    };
    let half_edges = d.edges().iter().map(half_edge).collect::<Result<_, BvError>>()?;
    let vertex = |v: &boostvoronoi::prelude::Vertex| Ok((Vec2::new(v.x(), v.y()), v.get_incident_edge()?.usize()));
    let vertices = d.vertices().iter().map(vertex).collect::<Result<_, BvError>>()?;
    Ok((d.cells().iter().map(cell).collect(), half_edges, vertices))
}

/// The inside is on the left of it.
struct OutlineEdge {
    a: Vec2,
    b: Vec2,
}
#[derive(Clone, Copy)]
struct Top {
    p: Vec2,
    z: f64,
}
struct VoronoiRoof {
    contours: Contours,
    edges: Vec<OutlineEdge>,
    /// The outline's edges at each of its corners.
    corner_edges: HashMap<Place, Vec<usize>>,
    fa: f64,
    fs: f64,
    mesh: RoofMesh,
    cells: Vec<Cell>,
    half_edges: Vec<HalfEdge>,
    tops: Vec<Top>,
    /// The roof's vertices along the edges asked for so far, by the first of the two half edges.
    paths: HashMap<usize, Vec<usize>>,
}
impl VoronoiRoof {
    /// 2^-20 of the outline's size.
    const TOLERANCE: f64 = 1024.0;

    fn build(contours: Contours, to_world: f64, fa: f64, fs: f64) -> Result<Solid, BvError> {
        let mut edges = vec![];
        let mut corner_edges: HashMap<Place, Vec<usize>> = HashMap::new();
        for c in &contours {
            for (i, a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                corner_edges.entry(place(*a)).or_default().push(edges.len());
                corner_edges.entry(place(b)).or_default().push(edges.len());
                edges.push(OutlineEdge { a: *a, b });
            }
        }
        let (cells, half_edges, vertices) = diagram(&edges)?;
        let mesh = RoofMesh::new(to_world);
        let (tops, paths) = (vec![], HashMap::new());
        let mut roof = VoronoiRoof { contours, edges, corner_edges, fa, fs, mesh, cells, half_edges, tops, paths };
        roof.place_vertices(&vertices);
        for c in 0..roof.cells.len() {
            let Some(first) = roof.cells[c].edge else { continue };
            let ring = roof.ring(first);
            if roof.cells[c].is_corner() {
                roof.corner_cone(c, &ring);
            } else {
                roof.edge_slope(c, &ring);
            }
        }
        let floor: Vec<Vec<usize>> =
            roof.contours.iter().map(|c| c.iter().map(|p| roof.mesh.vertex(*p, 0.0)).collect()).collect();
        roof.mesh.fill(&floor, false);
        Ok(roof.mesh.build())
    }

    fn ring(&self, first: usize) -> Vec<usize> {
        let next = |e: &usize| Some(self.half_edges[*e].next).filter(|e| *e != first);
        std::iter::successors(Some(first), next).collect()
    }
    /// The vertices at the ends of an edge, unless it is without end.
    fn ends(&self, e: usize) -> Option<(usize, usize)> {
        self.half_edges[e].start.zip(self.half_edges[self.half_edges[e].twin].start)
    }
    fn corner(&self, c: &Cell) -> Vec2 {
        let e = &self.edges[c.source];
        if c.category == SourceCategory::SegmentStart {
            e.a
        } else {
            e.b
        }
    }
    fn distance(&self, c: &Cell, p: Vec2) -> f64 {
        if c.is_corner() {
            return length_2(p - self.corner(c));
        }
        let e = &self.edges[c.source];
        let d = e.b - e.a;
        let t = (dot2(p - e.a, d) / dot2(d, d)).clamp(0.0, 1.0);
        length_2(p - (e.a + d * t))
    }

    /// Where each vertex of the diagram is on the roof. Those that a hairline joins share one place:
    /// under an apex the grid scatters the one point into a knot of them.
    fn place_vertices(&mut self, vertices: &Vertices) {
        let raw: Vec<Top> = vertices.iter().map(|(p, first)| self.top(*p, *first)).collect();
        let mut parent: Vec<usize> = (0..raw.len()).collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for e in 0..self.half_edges.len() {
            let Some((i0, i1)) = self.ends(e).filter(|_| e <= self.half_edges[e].twin) else { continue };
            let (a, b) = (root(&mut parent, i0), root(&mut parent, i1));
            if a == b || length_2(raw[i0].p - raw[i1].p) >= Self::TOLERANCE {
                continue;
            }
            // A corner of the outline stays, or else the highest.
            if raw[a].z == 0.0 || (raw[b].z != 0.0 && raw[a].z > raw[b].z) {
                parent[b] = a;
            } else {
                parent[a] = b;
            }
        }
        self.tops = (0..raw.len()).map(|i| raw[root(&mut parent, i)]).collect();
    }
    fn top(&self, p: Vec2, first: usize) -> Top {
        let mut z = f64::INFINITY;
        let mut e = first;
        loop {
            let cell = &self.cells[self.half_edges[e].cell];
            if cell.is_corner() && length_2(p - self.corner(cell)) < Self::TOLERANCE {
                return Top { p: self.corner(cell), z: 0.0 };
            }
            z = z.min(self.distance(cell, p));
            e = self.half_edges[self.half_edges[e].prev].twin;
            if e == first {
                return Top { p, z };
            }
        }
    }

    fn roof_vertex(&mut self, v: usize) -> usize {
        self.mesh.vertex(self.tops[v].p, self.tops[v].z)
    }
    /// The roof's vertices along an edge; none if it is without end.
    fn path(&mut self, e: usize) -> Vec<usize> {
        let key = e.min(self.half_edges[e].twin);
        if !self.paths.contains_key(&key) {
            let Some((v0, v1)) = self.ends(key) else { return vec![] };
            let mut path = vec![self.roof_vertex(v0)];
            if self.half_edges[key].curved && self.tops[v0].p != self.tops[v1].p {
                self.parabola(key, self.tops[v0].p, self.tops[v1].p, &mut path);
            }
            path.push(self.roof_vertex(v1));
            self.paths.insert(key, path);
        }
        let mut path = self.paths[&key].clone();
        if key != e {
            path.reverse();
        }
        path
    }
    /// The edge between a corner's cell and an edge's. A piece of it turns by at most twice $fa, seen
    /// from the corner, and is at most $fs long.
    fn parabola(&mut self, e: usize, from: Vec2, to: Vec2, path: &mut Vec<usize>) {
        let mut corner = &self.cells[self.half_edges[e].cell];
        let mut side = &self.cells[self.half_edges[self.half_edges[e].twin].cell];
        if !corner.is_corner() {
            (corner, side) = (side, corner);
        }
        let focus = self.corner(corner);
        let line = &self.edges[side.source];
        let d = line.b - line.a;
        let mut n = Vec2::new(-d.y, d.x) / length_2(d);
        let mut h = dot2(focus - line.a, n);
        if h < 0.0 {
            (n, h) = (-n, -h);
        }
        if h < Self::TOLERANCE {
            return;
        }
        let (a, b) = (from - focus, to - focus);
        let sweep = cross2(a, b).atan2(dot2(a, b));
        let by_angle = sweep.abs() * 180.0 / PI / (2.0 * self.fa);
        let by_length = length_2(b - a) * self.mesh.to_world / self.fs;
        let pieces = (larger(by_angle, by_length).ceil() as i32).max(1);
        let start = a.y.atan2(a.x);
        for i in 1..pieces {
            let angle = start + sweep * f64::from(i) / f64::from(pieces);
            let u = Vec2::new(angle.cos(), angle.sin());
            // As far from the focus as from the line.
            let t = h / (1.0 - dot2(u, n));
            path.push(self.mesh.vertex(focus + u * t, t));
        }
    }
    /// A point on an edge, away from its ends.
    fn sample(&mut self, e: usize) -> Option<Vec2> {
        match self.path(e)[..] {
            [] => None,
            [a, b] => Some((self.mesh.position(a) + self.mesh.position(b)) * 0.5),
            ref path => Some(self.mesh.position(path[path.len() / 2])),
        }
    }
    /// Whether `p`, nearer to this corner than to any edge, is inside the outline: the next edge
    /// clockwise round the corner says so.
    fn is_inside_at_corner(&self, corner: Vec2, p: Vec2) -> bool {
        let w = p - corner;
        let (mut best, mut inside) = (f64::INFINITY, false);
        for id in &self.corner_edges[&place(corner)] {
            let e = &self.edges[*id];
            let leaves = e.a == corner;
            let u = if leaves { e.b - e.a } else { e.a - e.b };
            let turn = positive(cross2(u, w).atan2(dot2(u, w)));
            if turn < best {
                (best, inside) = (turn, leaves);
            }
        }
        inside
    }
    fn corner_cone(&mut self, cell: usize, ring: &[usize]) {
        let corner = self.corner(&self.cells[cell]);
        let apex = self.mesh.vertex(corner, 0.0);
        for &e in ring {
            if self.sample(e).is_some_and(|p| self.is_inside_at_corner(corner, p)) {
                for w in self.path(e).windows(2) {
                    self.mesh.triangle(apex, w[0], w[1]);
                }
            }
        }
    }
    /// Over an edge of the outline: what is between it and the run of the cell's edges inside.
    fn edge_slope(&mut self, cell: usize, ring: &[usize]) {
        let OutlineEdge { a, b } = self.edges[self.cells[cell].source];
        let mut is_inner = |e: &usize| self.sample(*e).is_some_and(|p| cross2(b - a, p - a) > 0.0);
        let inner: Vec<bool> = ring.iter().map(&mut is_inner).collect();
        let n = ring.len();
        let starts = (0..n).filter(|i| inner[*i] && !inner[(i + n - 1) % n]);
        let mut facets: Vec<Vec<usize>> = vec![];
        for i in starts {
            let run = (i..i + n).map(|j| j % n).take_while(|j| inner[*j]);
            facets.push(run.flat_map(|j| self.path(ring[j])).collect());
        }
        for f in facets {
            self.mesh.fill(&[f], true);
        }
    }
}

/// Unlike f64::max, the first wins when either is NaN.
fn larger(a: f64, b: f64) -> f64 {
    if a < b {
        b
    } else {
        a
    }
}
/// An angle in [0, 2 pi).
pub(super) fn positive(angle: f64) -> f64 {
    if angle < 0.0 {
        angle + 2.0 * PI
    } else {
        angle
    }
}

// --- the outline ---

/// Drops the corners where a contour runs straight on or doubles back.
fn drop_straight_corners(c: &mut Vec<Vec2>) {
    let steps = |p: Vec2, q: Vec2| (q.x as i64 - p.x as i64, q.y as i64 - p.y as i64);
    let mut changed = true;
    while changed && c.len() >= 3 {
        changed = false;
        let mut i = 0;
        while i < c.len() && c.len() >= 3 {
            let (prev, next) = (c[(i + c.len() - 1) % c.len()], c[(i + 1) % c.len()]);
            let ((ax, ay), (bx, by)) = (steps(prev, c[i]), steps(prev, next));
            if ax * by == ay * bx {
                c.remove(i);
                changed = true;
            }
            i += 1;
        }
    }
}
/// Drops the spikes that a union can leave, which are not always quite straight.
fn drop_spikes(c: &mut Vec<Vec2>) {
    let mut changed = true;
    while changed && c.len() >= 3 {
        changed = false;
        let mut i = 0;
        while i < c.len() && c.len() >= 3 {
            let m = c.len();
            let next = (i + 1) % m;
            let (into, out) = (c[i] - c[(i + m - 1) % m], c[next] - c[i]);
            let (a, b) = (length_2(into), length_2(out));
            if dot2(into, out) < (-1.0 + 1e-12) * a * b {
                // Sides of the same length leave nothing at their far end either.
                if (a - b).abs() <= 1e-9 * a.max(b) {
                    c.remove(i.max(next));
                    c.remove(i.min(next));
                } else {
                    c.remove(i);
                }
                changed = true;
            }
            i += 1;
        }
    }
}

/// The outline on a grid of 2^(bits + 1) steps across its largest coordinate, and the steps in 1.
fn grid_contours(section: &Section, bits: i32) -> (Contours, f64) {
    let polygons = section.polygons();
    let extent = polygons.iter().flatten().fold(0.0, |e, p| larger(larger(e, p.x.abs()), p.y.abs()));
    let exponent = (extent.to_bits() >> 52) as i32 - 1023;
    let to_grid = 2f64.powi(bits - exponent);
    if extent == 0.0 || !extent.is_finite() || !to_grid.is_finite() {
        return (vec![], 1.0);
    }
    let mut contours = vec![];
    for polygon in polygons {
        let snapped = polygon.iter().map(|p| Vec2::new((p.x * to_grid).round(), (p.y * to_grid).round()));
        let mut c: Vec<Vec2> = snapped.collect();
        c.dedup();
        while c.len() > 1 && c.first() == c.last() {
            c.pop();
        }
        drop_straight_corners(&mut c);
        if c.len() >= 3 {
            contours.push(c);
        }
    }
    (contours, to_grid)
}

/// Joins what touches: a union can leave parts of the outline a hairline apart. A corner close to
/// another moves there, an edge close to a corner goes through it, and then all is united.
fn weld_contours(mut contours: Contours) -> Contours {
    const WELD: f64 = 1024.0;
    let mut seen: HashMap<(i64, i64), Vec<Vec2>> = HashMap::new();
    let mut corners = vec![];
    for p in contours.iter_mut().flatten() {
        let (cx, cy) = ((p.x / WELD).floor() as i64, (p.y / WELD).floor() as i64);
        let cells = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
        let mut near = cells.filter_map(|cell| seen.get(&cell)).flatten();
        if let Some(q) = near.find(|q| length_2(**q - *p) <= WELD) {
            *p = *q;
        } else {
            seen.entry((cx, cy)).or_default().push(*p);
            corners.push(*p);
        }
    }
    corners.sort_by(by_x);
    let grid_point = |p: Vec2| Point64::new(p.x as i64, p.y as i64);
    let mut paths = vec![];
    for c in &contours {
        let mut path = vec![];
        for (i, &a) in c.iter().enumerate() {
            let b = c[(i + 1) % c.len()];
            let d = b - a;
            let len = length_2(d);
            path.push(grid_point(a));
            if len == 0.0 {
                continue;
            }
            let (lo_x, hi_x) = (a.x.min(b.x) - WELD, a.x.max(b.x) + WELD);
            let (lo_y, hi_y) = (a.y.min(b.y) - WELD, a.y.max(b.y) + WELD);
            // ponytail: O(n^2) for many long edges side by side; a grid of edges if that ever matters.
            let first = corners.partition_point(|q| q.x < lo_x);
            let mut on = vec![];
            for &q in corners[first..].iter().take_while(|q| q.x <= hi_x) {
                if q.y < lo_y || q.y > hi_y || q == a || q == b {
                    continue;
                }
                let t = dot2(q - a, d) / len;
                if t > 0.0 && t < len && cross2(d, q - a).abs() / len <= WELD {
                    on.push((t, q));
                }
            }
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            path.extend(on.iter().map(|(_, q)| grid_point(*q)));
        }
        paths.push(path);
    }
    let mut welded = vec![];
    for path in union_subjects_64(&paths, FillRule::Positive) {
        let mut c: Vec<Vec2> = path.iter().map(|p| Vec2::new(p.x as f64, p.y as f64)).collect();
        drop_straight_corners(&mut c);
        drop_spikes(&mut c);
        welded.push(c);
    }
    welded.retain(|c| c.len() >= 3);
    welded
}
fn by_x(a: &Vec2, b: &Vec2) -> std::cmp::Ordering {
    a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
}
/// The same for two outlines that differ only in where their contours start and in their order.
fn canonical(contours: &Contours) -> Contours {
    let mut out: Contours =
        contours.iter().map(|c| c.iter().map(|p| Vec2::new(p.x + 0.0, p.y + 0.0)).collect()).collect();
    for c in &mut out {
        let least = (0..c.len()).min_by(|i, j| by_x(&c[*i], &c[*j])).unwrap_or(0);
        c.rotate_left(least);
    }
    let order = |a: &Vec<Vec2>, b: &Vec<Vec2>| {
        let differ = a.iter().zip(b).map(|(p, q)| by_x(p, q)).find(|o| o.is_ne());
        differ.unwrap_or(a.len().cmp(&b.len()))
    };
    out.sort_by(order);
    out
}

fn voronoi_roof(section: &Section, fa: f64, fs: f64) -> Result<Solid, String> {
    let mut last = Ok(Solid::default());
    // The diagram sometimes comes out wrong where many edges are almost as near as each other. On a
    // coarser grid the outline is another one, so that is tried next.
    for bits in (25..=29).rev() {
        let (mut contours, to_grid) = grid_contours(section, bits);
        // Edges that cross or overlap are too much for the diagram.
        let welded = weld_contours(contours.clone());
        if canonical(&welded) != canonical(&contours) {
            contours = welded;
        }
        if contours.is_empty() {
            return Ok(Solid::default());
        }
        last = VoronoiRoof::build(contours, 1.0 / to_grid, larger(fa, 0.01), larger(fs, 0.01));
        if last.as_ref().is_ok_and(|body| body.status() == MeshError::NoError && !body.is_empty()) {
            break;
        }
    }
    last.map_err(|e| e.to_string())
}
fn straight_roof(section: &Section) -> Result<Solid, String> {
    let (contours, to_grid) = grid_contours(section, 29);
    let contours = weld_contours(contours);
    if contours.is_empty() {
        return Ok(Solid::default());
    }
    StraightSkeleton::new(&contours, 1.0 / to_grid).build().map_err(str::to_string)
}

// --- the builtin ---

/// Read before the children are run: the warnings here come ahead of what a child echoes.
pub fn roof_params(
    ev: &mut Evaluator,
    args: &CallArgs,
    ctx: &EvalContext,
    pos: Option<&Position>,
) -> EvalResult<CsgParams> {
    let d = Discretizer::from_ctx(ctx, |m| ev.warn(m, pos));
    let method = args.get(None, "method");
    let mut name = if method.is_undef() { "voronoi".to_string() } else { fmt_value(&method) };
    if let Value::Str(s) = &method {
        name = s.to_string();
    }
    if name != "voronoi" && name != "straight" {
        ev.warn(&format!("Unknown roof method '{name}'. Using 'voronoi'."), pos);
        name = "voronoi".to_string();
    }
    Ok(CsgParams::from([
        ("method", Value::from(name)),
        ("fa", Value::Num(d.fa)),
        ("fs", Value::Num(d.fs)),
        ("color", color_to_value(&ctx.color)),
    ]))
}
pub fn resolve_roof(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let params = roof_params(ev, &args, &inner, Some(call.position()))?;
    eval_block(ev, call, &inner)?;
    Ok(params)
}
pub fn generate_roof(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let Some(section) = to_section(&flatten_bodies(children)) else { return Ok(vec![]) };
    if section.polygons().is_empty() {
        return Ok(vec![]);
    }
    let number = |name| param(params, name).as_num().unwrap_or(0.0);
    let body = if matches!(param(params, "method"), Value::Str(s) if &**s == "straight") {
        straight_roof(&section)
    } else {
        voronoi_roof(&section, number("fa"), number("fs"))
    };
    let body = body.map_err(|e| ev.error(&format!("roof: {e}"), node))?;
    if body.is_empty() {
        return Ok(vec![]);
    }
    Ok(vec![ev.tag_generated(body, node, param(params, "color"))])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &[(f64, f64)]) -> Vec<Vec2> {
        p.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
    }
    #[test]
    fn a_loop_that_names_its_start_twice_is_filled_once() {
        let mut mesh = RoofMesh::new(1.0);
        let l: Vec<usize> = at(&[(0., 0.), (1., 0.), (0., 1.)]).into_iter().map(|p| mesh.vertex(p, 0.0)).collect();
        mesh.fill(&[vec![l[0], l[1]]], true); // no area
        assert!(mesh.triangles.is_empty());
        mesh.fill(&[vec![l[0], l[1], l[2], l[0]]], true);
        assert_eq!(mesh.triangles.into_iter().collect::<Vec<_>>(), [[0, 1, 2]]);
    }
    #[test]
    fn spikes_go() {
        let mut c = at(&[(0., 0.), (8., 0.), (12., 0.), (8., 0.), (8., 8.)]);
        drop_spikes(&mut c);
        assert_eq!(c, at(&[(0., 0.), (8., 0.), (8., 8.)]));
        let mut c = at(&[(0., 0.), (8., 0.), (8., 4.), (8., 1.), (0., 8.)]);
        drop_spikes(&mut c);
        assert_eq!(c, at(&[(0., 0.), (8., 0.), (8., 1.), (0., 8.)]));
    }
    #[test]
    fn an_outline_of_nothing_has_no_grid_and_no_roof() {
        let flat = |c: &[(f64, f64)]| Section::raw(vec![at(c)]);
        assert_eq!(grid_contours(&flat(&[(0., 0.)]), 4), (vec![], 1.0));
        // One that ends where it starts, and one that is only a line.
        let closed = flat(&[(0., 0.), (1., 0.), (1., 1.), (0., 0.)]);
        assert_eq!(grid_contours(&closed, 4).0, [at(&[(0., 0.), (16., 0.), (16., 16.)])]);
        let line = flat(&[(0., 0.), (1., 0.)]);
        assert!(grid_contours(&line, 4).0.is_empty());
        assert!(voronoi_roof(&line, 12.0, 2.0).unwrap().is_empty());
        assert!(straight_roof(&line).unwrap().is_empty());
    }
}
