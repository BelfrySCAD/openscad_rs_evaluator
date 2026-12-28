//! A union in which solids that only touch become one.
//!
//! Faces that should lie on one plane are a rounding error apart, which leaves a thin gap or a sliver
//! between two solids. So the faces that touch another solid are first pushed out a tiny bit, and
//! after the union every point is put back where it was.

use crate::geom::*;
use manifold_rust::linalg::{max3, min3};
use rayon::prelude::*;
use rustc_hash::FxHashMap;

type Point = [f64; 3];
type Cell = [i64; 3];

/// A position as a key; 0 and -0 are the same.
fn key(p: Point) -> [u64; 3] {
    p.map(|c| (c + 0.0).to_bits())
}
type PointMap = FxHashMap<[u64; 3], Point>;

fn near_box(a: &Box3, b: &Box3, reach: f64) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] + reach && b.min[k] <= a.max[k] + reach)
}
fn box_of(a: Vec3, b: Vec3, c: Vec3) -> Box3 {
    let mut out = Box3::from_points(a, b);
    out.union_point(c);
    out
}
fn cell_of(p: Vec3, size: f64) -> Cell {
    [p.x, p.y, p.z].map(|c| (c / size).floor() as i64)
}

struct Part {
    mesh: MeshGL64,
}
impl Part {
    fn at(&self, v: usize) -> Vec3 {
        point_of(&self.mesh, v).into()
    }
    fn tris(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.mesh.tri_verts.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|v| v as usize))
    }

    /// `solid` with the vertices of `moves` moved outwards by `eps`. `moved_from` learns where they
    /// were.
    fn grow(&self, solid: &Solid, moves: &[bool], eps: f64, moved_from: &mut PointMap) -> Solid {
        // The normals of the faces around a vertex, each weighed by its angle there.
        let mut normals = vec![Vec3::default(); self.mesh.num_vert()];
        for t in self.tris().filter(|t| t.iter().any(|v| moves[*v])) {
            let p = t.map(|v| self.at(v));
            let face = cross(p[1] - p[0], p[2] - p[0]);
            let len = length(face);
            if len == 0.0 {
                continue;
            }
            for k in 0..3 {
                let (a, b) = (p[(k + 1) % 3] - p[k], p[(k + 2) % 3] - p[k]);
                let (len_a, len_b) = (length(a), length(b));
                let angle = (dot(a, b) / (len_a * len_b)).clamp(-1.0, 1.0).acos();
                normals[t[k]] += face / len * angle;
            }
        }
        let mut move_to = PointMap::default();
        for (v, n) in normals.into_iter().enumerate().filter(|(v, _)| moves[*v]) {
            let len = length(n);
            if len != 0.0 {
                let was = point_of(&self.mesh, v);
                let to = [0, 1, 2].map(|k| was[k] + eps * n[k] / len);
                move_to.insert(key(was), to);
                moved_from.insert(key(to), was);
            }
        }
        if move_to.is_empty() {
            return solid.clone();
        }
        let grown = solid.warp(|p| {
            if let Some(to) = move_to.get(&key((*p).into())) {
                *p = (*to).into();
            }
        });
        if grown.status() == MeshError::NoError { grown.into() } else { solid.clone() }
    }
}
fn point_of(mesh: &MeshGL64, v: usize) -> Point {
    let at = v * mesh.num_prop as usize;
    [0, 1, 2].map(|k| mesh.vert_properties[at + k])
}

struct Tri {
    points: [Vec3; 3],
    normal: Vec3,
    /// How far its plane is from the origin.
    dist: f64,
    bounds: Box3,
}
impl Tri {
    fn new(points: [Vec3; 3]) -> Option<Tri> {
        let [a, b, c] = points;
        let face = cross(b - a, c - a);
        let len = length(face);
        let normal = face / len;
        (len != 0.0).then(|| Tri { points, normal, dist: dot(normal, a), bounds: box_of(a, b, c) })
    }
    fn is_plane_of(&self, o: &Tri, reach: f64) -> bool {
        o.points.iter().all(|p| (dot(self.normal, *p) - self.dist).abs() <= reach)
    }
}
/// Triangles by the cells of a grid they are in.
struct ContactGrid {
    cell_size: f64,
    origin: Vec3,
    tris: Vec<Tri>,
    cells: FxHashMap<Cell, Vec<usize>>,
    /// Those in too many cells.
    big: Vec<usize>,
}
impl ContactGrid {
    /// `None` when they are too many.
    fn cells_of(&self, b: &Box3) -> Option<impl Iterator<Item = Cell>> {
        const TOO_MANY: i64 = 4096;
        let (lo, hi) = (cell_of(b.min - self.origin, self.cell_size), cell_of(b.max - self.origin, self.cell_size));
        let all = move || (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).map(move |y| (x, y)));
        ((0..3).map(|k| hi[k] - lo[k] + 1).product::<i64>() <= TOO_MANY)
            .then(|| all().flat_map(move |(x, y)| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
    }
    fn add(&mut self, points: [Vec3; 3], reach: f64) {
        let Some(mut tri) = Tri::new(points) else { return };
        (tri.bounds.min, tri.bounds.max) = (tri.bounds.min - reach, tri.bounds.max + reach);
        let id = self.tris.len();
        match self.cells_of(&tri.bounds) {
            Some(cells) => cells.for_each(|c| self.cells.entry(c).or_default().push(id)),
            None => self.big.push(id),
        }
        self.tris.push(tri);
    }
    /// Whether one of the first `n` triangles in the grid faces this one on the same plane.
    fn touches(&self, n: usize, points: [Vec3; 3], reach: f64) -> bool {
        let Some(tri) = Tri::new(points) else { return false };
        let against = |id: &usize| {
            let t = &self.tris[*id];
            *id < n
                && dot(tri.normal, t.normal) <= -0.5
                && t.bounds.does_overlap_box(&tri.bounds)
                && (t.is_plane_of(&tri, reach) || tri.is_plane_of(t, reach))
        };
        self.big.iter().any(against)
            || self.cells_of(&tri.bounds).is_none_or(|mut cells| {
                cells.any(|c| self.cells.get(&c).is_some_and(|ids| ids.iter().any(against)))
            })
    }
}

/// Finds quickly which of many boxes a point is near.
struct BoxIndex {
    bounds: Box3,
    boxes: Vec<Box3>,
    reach: f64,
    cells: Vec<Vec<usize>>,
}
impl BoxIndex {
    const N: usize = 16;

    fn new(bounds: Box3, boxes: Vec<Box3>, reach: f64) -> BoxIndex {
        let mut index = BoxIndex { bounds, boxes, reach, cells: vec![vec![]; Self::N * Self::N * Self::N] };
        for i in 0..index.boxes.len() {
            let lo = index.cell(index.boxes[i].min - reach);
            let hi = index.cell(index.boxes[i].max + reach);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    (lo[2]..=hi[2]).for_each(|z| index.cells[(x * Self::N + y) * Self::N + z].push(i));
                }
            }
        }
        index
    }
    fn cell(&self, p: Vec3) -> [usize; 3] {
        let size = self.bounds.size() / Self::N as f64;
        let axis = |k| if size[k] > 0.0 { ((p[k] - self.bounds.min[k]) / size[k]) as usize } else { 0 };
        [0, 1, 2].map(|k| axis(k).min(Self::N - 1))
    }
    fn is_near(&self, p: Vec3) -> bool {
        let [x, y, z] = self.cell(p);
        let at = Box3::from_point(p);
        self.cells[(x * Self::N + y) * Self::N + z].iter().any(|i| near_box(&at, &self.boxes[*i], self.reach))
    }
}

/// Puts the vertices that were moved back, and those that the union made near them onto them. The
/// result is what they were, to undo it.
fn restore(mesh: &mut MeshGL64, moved_from: &PointMap, meets: &BoxIndex) -> Vec<(usize, Point)> {
    let snap = meets.reach;
    let mut undo = vec![];
    let mut move_to = |mesh: &mut MeshGL64, v: usize, to: Point| {
        undo.push((v, point_of(mesh, v)));
        set_point(mesh, v, to);
    };
    let mut restored: FxHashMap<Cell, Vec<Point>> = FxHashMap::default();
    let mut done = vec![false; mesh.num_vert()];
    for (v, done) in done.iter_mut().enumerate() {
        if let Some(was) = moved_from.get(&key(point_of(mesh, v))) {
            move_to(mesh, v, *was);
            restored.entry(cell_of((*was).into(), snap)).or_default().push(*was);
            *done = true;
        }
    }
    for v in (0..done.len()).filter(|v| !done[*v]) {
        let p = point_of(mesh, v);
        if !meets.is_near(p.into()) {
            continue;
        }
        let [x, y, z] = cell_of(p.into(), snap);
        let mut best = None;
        let mut best_dist = snap * snap;
        for i in 0..27 {
            let near = [x + i / 9 - 1, y + i / 3 % 3 - 1, z + i % 3 - 1];
            for q in restored.get(&near).into_iter().flatten() {
                let d = [0, 1, 2].map(|k| q[k] - p[k]);
                let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if dist < best_dist {
                    (best, best_dist) = (Some(*q), dist);
                }
            }
        }
        match best {
            Some(q) => move_to(mesh, v, q),
            None => restored.entry([x, y, z]).or_default().push(p),
        }
    }
    undo
}
fn set_point(mesh: &mut MeshGL64, v: usize, to: Point) {
    let at = v * mesh.num_prop as usize;
    mesh.vert_properties[at..at + 3].copy_from_slice(&to);
}

pub fn union_welded(mut parts: Vec<Solid>) -> Solid {
    parts.retain(|p| p.status() == MeshError::NoError && !p.is_empty());
    if parts.len() < 2 {
        return parts.pop().unwrap_or_default();
    }
    let boxes: Vec<Box3> = parts.iter().map(|p| p.bounding_box()).collect();
    let whole = boxes.iter().fold(Box3::new(), |all, b| all.union_box(b));
    let size = whole.size();
    let eps = 1e-9 * length(size);
    if !eps.is_finite() {
        // Past 1e153 or so the size has no square, and no hair to grow by.
        return Solid::batch(OpType::Add, parts);
    }
    let reach = 10.0 * eps;
    let mut grid = ContactGrid {
        cell_size: size.x.max(size.y).max(size.z).max(1e-9) / 64.0,
        origin: whole.min,
        tris: vec![],
        cells: FxHashMap::default(),
        big: vec![],
    };
    let mut moved_from = PointMap::default();
    let mut meets = vec![];
    for i in 0..parts.len() {
        // Where this part meets those before it and those after it.
        let meet = |others: std::ops::Range<usize>| -> Vec<Box3> {
            let near = others.filter(|j| near_box(&boxes[i], &boxes[*j], reach));
            let common = |j: usize| Box3 {
                min: max3(boxes[i].min, boxes[j].min) - reach,
                max: min3(boxes[i].max, boxes[j].max) + reach,
            };
            near.map(common).collect()
        };
        let (before, after) = (meet(0..i), meet(i + 1..parts.len()));
        if before.is_empty() && after.is_empty() {
            continue;
        }
        let part = Part { mesh: parts[i].get_mesh_gl64(-1) };
        // Each triangle that can touch those before it, with how many the grid had then. That lets all
        // of them be tested at once.
        let mut tests = vec![];
        for t in part.tris() {
            let points = t.map(|v| part.at(v));
            let bounds = box_of(points[0], points[1], points[2]);
            let in_any = |boxes: &[Box3]| boxes.iter().any(|b| b.does_overlap_box(&bounds));
            if in_any(&before) {
                tests.push((t, grid.tris.len()));
            }
            if in_any(&after) {
                grid.add(points, reach);
            }
        }
        let touching: Vec<[usize; 3]> = tests
            .into_par_iter()
            .with_min_len(256)
            .filter(|(t, n)| grid.touches(*n, t.map(|v| part.at(v)), reach))
            .map(|(t, _)| t)
            .collect();
        if !touching.is_empty() {
            let mut moves = vec![false; part.mesh.num_vert()];
            touching.into_iter().flatten().for_each(|v| moves[v] = true);
            parts[i] = part.grow(&parts[i], &moves, eps, &mut moved_from);
            meets.extend(before);
        }
    }
    let out = Solid::batch(OpType::Add, parts);
    if moved_from.is_empty() {
        return out;
    }
    let mut mesh = out.get_mesh_gl64(-1);
    drop(out);
    let undo = restore(&mut mesh, &moved_from, &BoxIndex::new(whole, meets, 100.0 * eps));
    let restored = Solid::from_mesh64(&mesh);
    if restored.status() != MeshError::NoError {
        undo.into_iter().for_each(|(v, was)| set_point(&mut mesh, v, was));
        return Solid::from_mesh64(&mesh);
    }
    Solid::from(restored.as_original()).simplify(10.0 * eps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(points: &[Point], tris: &[u64]) -> MeshGL64 {
        MeshGL64 { num_prop: 3, vert_properties: points.concat(), tri_verts: tris.to_vec(), ..Default::default() }
    }
    #[test]
    fn a_triangle_without_area_has_no_say_in_where_a_vertex_goes() {
        let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [2.0, 0.0, 0.0]];
        let part = Part { mesh: mesh(&points, &[0, 1, 2, 0, 1, 3]) };
        let solid = Solid::default();
        let mut moved_from = PointMap::default();
        part.grow(&solid, &[true; 4], 0.5, &mut moved_from);
        let mut from: Vec<Point> = moved_from.values().copied().collect();
        from.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(from, [points[0], points[2], points[1]]); // the last is in no face
        assert_eq!(moved_from[&key([0.0, 0.0, 0.5])], points[0]);

        moved_from.clear();
        part.grow(&solid, &[false; 4], 0.5, &mut moved_from);
        assert!(moved_from.is_empty());
    }
    #[test]
    fn a_new_vertex_goes_to_the_nearest_restored_one() {
        let was = [[0.0, 0.0, 0.0], [0.5, 0.0, 0.0]];
        let moved = [[0.0, 0.0, 0.1], [0.5, 0.0, 0.1]];
        let moved_from: PointMap = moved.iter().zip(was).map(|(m, w)| (key(*m), w)).collect();
        let whole = Box3 { min: Vec3::new(-1.0, -1.0, -1.0), max: Vec3::new(1.0, 1.0, 1.0) };
        for (x, to) in [(0.1, was[0]), (0.4, was[1])] {
            let mut m = mesh(&[moved[0], moved[1], [x, 0.0, 0.0]], &[0, 1, 2]);
            let undo = restore(&mut m, &moved_from, &BoxIndex::new(whole, vec![whole], 1.0));
            assert_eq!(m.vert_properties, [was[0], was[1], to].concat());
            assert_eq!(undo, [(0, moved[0]), (1, moved[1]), (2, [x, 0.0, 0.0])]);
        }
    }
}
