//! Is a mesh a closed solid, and can it be made one? Works on 32 and 64 bit meshes.

use manifold_rust::types::{MeshGLP, MeshIndex, MeshPrecision};
use std::collections::{BTreeMap, HashMap, VecDeque};

type Tri = [u32; 3];

/// What is wrong with a mesh. Each count is of one kind of fault, and none implies another.
#[derive(Clone, Debug, Default)]
pub struct MeshDiagnosis {
    /// Edges of one face only: holes.
    pub boundary_edges: usize,
    /// Edges of three faces or more.
    pub non_manifold_edges: usize,
    /// Vertices where parts touch at a point.
    pub pinched_vertices: usize,
    /// Edges whose two faces do not agree on which side is out.
    pub inconsistent_edges: usize,
    pub degenerate_faces: usize,
    pub duplicate_faces: usize,
    /// Vertices at the place of an earlier one.
    pub unwelded_vertices: usize,
    /// Faces naming a vertex the mesh does not have. Nothing else counts them.
    pub missing_vertex_faces: usize,
}
impl MeshDiagnosis {
    pub fn watertight(&self) -> bool {
        self.boundary_edges == 0
    }
    pub fn manifold(&self) -> bool {
        self.boundary_edges + self.non_manifold_edges + self.pinched_vertices + self.missing_vertex_faces == 0
    }
    pub fn orientable(&self) -> bool {
        self.inconsistent_edges == 0
    }
    pub fn ok(&self) -> bool {
        self.manifold() && self.orientable()
    }
    pub fn summary(&self) -> String {
        join_counts(&[
            (self.boundary_edges, "boundary edge", "boundary edges"),
            (self.non_manifold_edges, "non-manifold edge", "non-manifold edges"),
            (self.pinched_vertices, "pinched vertex", "pinched vertices"),
            (self.inconsistent_edges, "inconsistently wound edge", "inconsistently wound edges"),
            (self.degenerate_faces, "degenerate face", "degenerate faces"),
            (self.duplicate_faces, "duplicate face", "duplicate faces"),
            (self.unwelded_vertices, "unwelded vertex", "unwelded vertices"),
            (self.missing_vertex_faces, "face naming a missing vertex", "faces naming a missing vertex"),
        ])
    }
}

/// "1 boundary edge, 2 pinched vertices": what is not zero, in the singular or the plural.
fn join_counts(counts: &[(usize, &str, &str)]) -> String {
    let said = counts.iter().filter(|c| c.0 > 0);
    said.map(|&(n, one, many)| format!("{n} {}", if n == 1 { one } else { many })).collect::<Vec<_>>().join(", ")
}

/// What `repair_mesh` did.
#[derive(Clone, Debug, Default)]
pub struct MeshRepairReport {
    pub welded_vertices: usize,
    pub dropped_degenerate: usize,
    pub dropped_duplicate: usize,
    pub reversed_faces: usize,
    pub filled_holes: usize,
    pub filled_triangles: usize,
    pub split_vertices: usize,
    /// Holes whose rim runs into a third face, or whose faces cannot be wound one way.
    pub unfilled_holes: usize,
    pub stripped_slivers: usize,
}
impl MeshRepairReport {
    pub fn did_anything(&self) -> bool {
        self.welded_vertices > 0
            || self.dropped_degenerate > 0
            || self.dropped_duplicate > 0
            || self.reversed_faces > 0
            || self.filled_holes > 0
            || self.split_vertices > 0
            || self.stripped_slivers > 0
    }
    pub fn summary(&self) -> String {
        let hole = format!("hole filled ({} triangles)", self.filled_triangles);
        let holes = format!("holes filled ({} triangles)", self.filled_triangles);
        join_counts(&[
            (self.welded_vertices, "vertex welded", "vertices welded"),
            (self.dropped_degenerate, "degenerate face dropped", "degenerate faces dropped"),
            (self.dropped_duplicate, "duplicate face dropped", "duplicate faces dropped"),
            (self.reversed_faces, "face re-wound", "faces re-wound"),
            (self.split_vertices, "pinched vertex split", "pinched vertices split"),
            (self.filled_holes, &hole, &holes),
            (self.stripped_slivers, "zero-area face stripped", "zero-area faces stripped"),
            (self.unfilled_holes, "hole left open", "holes left open"),
        ])
    }
}

/// What `strip_slivers` did.
#[derive(Clone, Debug, Default)]
pub struct SliverStripReport {
    /// Faces without area that were taken out.
    pub removed: usize,
    /// Neighbours split to close the gap one left.
    pub restitched: usize,
    /// Those of `removed` that had two corners in one place.
    pub needles: usize,
    /// Slivers with no neighbour to split.
    pub left_behind: usize,
    pub passes: usize,
}

/// An edge whichever way it is walked; sorts by its lower vertex.
fn edge_key(a: u32, b: u32) -> u64 {
    u64::from(a.min(b)) << 32 | u64::from(a.max(b))
}
fn edges(t: &Tri) -> [(u32, u32); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}
fn sorted(mut t: Tri) -> Tri {
    t.sort_unstable();
    t
}
fn repeats_a_vertex(t: &Tri) -> bool {
    t[0] == t[1] || t[1] == t[2] || t[0] == t[2]
}
fn tris_of<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>) -> Vec<Tri> {
    // No mesh has as many vertices as `u32::MAX`, so a number past it still names none.
    let index = |v: I| v.to_u64().min(u32::MAX.into()) as u32;
    m.tri_verts.chunks_exact(3).map(|t| [0, 1, 2].map(|i| index(t[i]))).collect()
}
/// Values per vertex: a position at least, whatever the mesh says.
fn stride_of<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>) -> usize {
    (m.num_prop.to_u64() as usize).max(3)
}
fn vert_count<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>) -> usize {
    m.vert_properties.len() / stride_of(m)
}
/// A face naming a vertex past the last. It has no position, so it can take part in nothing.
fn misses_a_vertex(t: &Tri, vert_count: usize) -> bool {
    t.iter().any(|v| *v as usize >= vert_count)
}
fn pos<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>, v: u32) -> [f64; 3] {
    let at = v as usize * stride_of(m);
    [0, 1, 2].map(|i| m.vert_properties[at + i].to_f64())
}
fn has_no_area<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>, t: &Tri) -> bool {
    let [a, b, c] = t.map(|v| pos(m, v));
    let (ux, uy, uz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let (wx, wy, wz) = (c[0] - a[0], c[1] - a[1], c[2] - a[2]);
    let (cx, cy, cz) = (uy * wz - uz * wy, uz * wx - ux * wz, ux * wy - uy * wx);
    (cx * cx + cy * cy + cz * cz) < 1e-24
}
/// The mesh with other faces. What was known about the old ones is dropped.
fn with_tris<P: MeshPrecision, I: MeshIndex>(mesh: &MeshGLP<P, I>, tris: &[Tri]) -> MeshGLP<P, I> {
    MeshGLP {
        tri_verts: tris.iter().flatten().map(|v| I::from_usize(*v as usize)).collect(),
        run_index: vec![],
        run_original_id: vec![],
        face_id: vec![],
        run_transform: vec![],
        ..mesh.clone()
    }
}

fn root(parent: &mut [usize], mut v: usize) -> usize {
    while parent[v] != v {
        parent[v] = parent[parent[v]];
        v = parent[v];
    }
    v
}

/// The vertices whose faces do not hang together by edges at that vertex.
fn count_pinched(tris: &[Tri], vert_count: usize) -> usize {
    // The far edge of each face at each vertex, one vertex's edges after another's.
    let mut start = vec![0; vert_count + 1];
    let corners = || tris.iter().flat_map(|t| [(t[0], t[1], t[2]), (t[1], t[0], t[2]), (t[2], t[0], t[1])]);
    corners().for_each(|c| start[c.0 as usize + 1] += 1);
    for v in 0..vert_count {
        start[v + 1] += start[v];
    }
    let mut far = vec![(0, 0); start[vert_count]];
    let mut fill = start.clone();
    for (v, a, b) in corners() {
        far[fill[v as usize]] = (a, b);
        fill[v as usize] += 1;
    }

    // Which neighbour of `v` each vertex is, and the `v` that was said for. No scan of the neighbours:
    // the tip of a finely divided cone has as many as the cone has faces.
    let (mut index, mut said_for) = (vec![0; vert_count], vec![usize::MAX; vert_count]);
    let mut parent = vec![];
    let mut pinched = 0;
    for v in 0..vert_count {
        let link = &far[start[v]..start[v + 1]];
        if link.len() < 2 {
            continue;
        }
        parent.clear();
        for &(a, b) in link {
            let [a, b] = [a as usize, b as usize].map(|w| {
                if said_for[w] != v {
                    said_for[w] = v;
                    index[w] = parent.len();
                    parent.push(parent.len());
                }
                index[w]
            });
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a] = b;
        }
        pinched += usize::from(parent.iter().enumerate().filter(|(i, p)| i == *p).count() > 1);
    }
    pinched
}

/// The mesh with each vertex once. Where the values beyond a position differ across an edge, as normals do at a
/// corner, Manifold writes a copy of the vertex for each and says in `merge_from_vert` what it is a copy of.
fn join_copies<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>) -> MeshGLP<P, I> {
    let n = vert_count(m);
    let mut copy_of: Vec<usize> = (0..n).collect();
    for (from, to) in m.merge_from_vert.iter().zip(&m.merge_to_vert) {
        if let Some(c) = copy_of.get_mut(from.to_u64() as usize) {
            *c = to.to_u64() as usize;
        }
    }
    let mut out = MeshGLP { num_prop: I::from_usize(3), ..Default::default() };
    let mut index = vec![n; n]; // `n`: no such vertex
    for v in (0..n).filter(|v| copy_of[*v] == *v) {
        index[v] = vert_count(&out);
        out.vert_properties.extend(&m.vert_properties[v * stride_of(m)..][..3]);
    }
    let joined = |v: &I| copy_of.get(v.to_u64() as usize).and_then(|to| index.get(*to)).copied().unwrap_or(n);
    out.tri_verts = m.tri_verts.iter().map(|v| I::from_usize(joined(v))).collect();
    out
}

pub fn check_mesh<P: MeshPrecision, I: MeshIndex>(mesh: &MeshGLP<P, I>) -> MeshDiagnosis {
    if !mesh.merge_from_vert.is_empty() {
        return check_mesh(&join_copies(mesh));
    }
    let mut d = MeshDiagnosis::default();
    let mut tris = tris_of(mesh);
    let vert_count = vert_count(mesh);
    let all = tris.len();
    tris.retain(|t| !misses_a_vertex(t, vert_count));
    d.missing_vertex_faces = all - tris.len();
    d.degenerate_faces = tris.iter().filter(|t| repeats_a_vertex(t) || has_no_area(mesh, t)).count();
    // A face without area still closes its edges. One that names a vertex twice cannot.
    tris.retain(|t| !repeats_a_vertex(t));

    let mut faces: Vec<Tri> = tris.iter().copied().map(sorted).collect();
    faces.sort_unstable();
    d.duplicate_faces = faces.windows(2).filter(|w| w[0] == w[1]).count();

    let mut uses: Vec<(u64, bool)> = tris.iter().flat_map(edges).map(|(a, b)| (edge_key(a, b), a < b)).collect();
    uses.sort_unstable();
    for used in uses.chunk_by(|a, b| a.0 == b.0) {
        match used {
            [_] => d.boundary_edges += 1,
            [a, b] => d.inconsistent_edges += usize::from(a.1 == b.1),
            _ => d.non_manifold_edges += 1,
        }
    }
    d.pinched_vertices = count_pinched(&tris, vert_count);
    let rep = weld_points(&mesh.vert_properties, vert_count, stride_of(mesh), 1e-6);
    d.unwelded_vertices = rep.iter().enumerate().filter(|(v, r)| v != *r).count();
    d
}

/// The holes, each as the ring of vertices a face to fill it would have, and how many of them stay open. Each edge
/// of a hole is in one ring, so a walk comes back to its start, except where three faces share an edge or the
/// surface cannot be wound one way. Closing off a walk that ends there fills some of the hole, never all.
fn boundary_loops(tris: &[Tri]) -> (Vec<Vec<u32>>, usize) {
    let mut keys: Vec<u64> = tris.iter().flat_map(edges).map(|(a, b)| edge_key(a, b)).collect();
    keys.sort_unstable();
    let used_once = |key: u64| {
        let at = keys.partition_point(|k| *k < key);
        keys.get(at + 1) != Some(&key)
    };
    let mut next: BTreeMap<u32, VecDeque<u32>> = BTreeMap::new();
    for (a, b) in tris.iter().flat_map(edges).filter(|&(a, b)| used_once(edge_key(a, b))) {
        next.entry(b).or_default().push_back(a);
    }
    let (mut loops, mut open) = (vec![], 0);
    while let Some((&start, _)) = next.first_key_value() {
        let (mut ring, mut cur) = (vec![], start);
        while let Some(ways) = next.get_mut(&cur) {
            let to = ways.pop_front().expect("no empty list is kept");
            if ways.is_empty() {
                next.remove(&cur);
            }
            ring.push(cur);
            cur = to;
            if cur == start {
                break;
            }
        }
        open += usize::from(cur != start);
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    (loops, open)
}

/// Turns faces so that neighbours agree. Returns the connected part each face is in, how many
/// parts there are, and each edge with a face on it, sorted.
fn wind_alike(tris: &mut [Tri]) -> (Vec<usize>, usize, Vec<(u64, usize)>) {
    let mut by_edge: Vec<(u64, usize)> = vec![];
    for (i, t) in tris.iter().enumerate() {
        by_edge.extend(edges(t).map(|(a, b)| (edge_key(a, b), i)));
    }
    by_edge.sort_unstable();
    let mut part = vec![usize::MAX; tris.len()];
    let mut parts = 0;
    for seed in 0..tris.len() {
        if part[seed] != usize::MAX {
            continue;
        }
        part[seed] = parts;
        let mut stack = vec![seed];
        while let Some(i) = stack.pop() {
            for (a, b) in edges(&tris[i]) {
                let key = edge_key(a, b);
                let from = by_edge.partition_point(|e| e.0 < key);
                for &(_, j) in by_edge[from..].iter().take_while(|e| e.0 == key) {
                    if part[j] != usize::MAX {
                        continue;
                    }
                    if edges(&tris[j]).contains(&(a, b)) {
                        tris[j].swap(1, 2);
                    }
                    part[j] = parts;
                    stack.push(j);
                }
            }
        }
        parts += 1;
    }
    (part, parts, by_edge)
}

/// Turns the parts that are inside out.
fn face_outward<P: MeshPrecision, I: MeshIndex>(mesh: &MeshGLP<P, I>, tris: &mut [Tri], part: &[usize], parts: usize) {
    let mut volume = vec![0.0; parts];
    for (i, t) in tris.iter().enumerate() {
        let [a, b, c] = t.map(|v| pos(mesh, v));
        volume[part[i]] += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
    }
    for (i, t) in tris.iter_mut().enumerate() {
        if volume[part[i]] < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// The face with its lowest vertex first, wound as before.
fn rotated(f: Tri) -> Tri {
    if f[1] < f[0] && f[1] <= f[2] {
        [f[1], f[2], f[0]]
    } else if f[2] < f[0] && f[2] <= f[1] {
        [f[2], f[0], f[1]]
    } else {
        f
    }
}

pub const DEFAULT_WELD_TOLERANCE: f64 = 1.0 / (1 << 20) as f64;

/// Welds, drops bad faces, winds the rest alike and outward, and fills holes.
pub fn repair_mesh<P: MeshPrecision, I: MeshIndex>(
    mesh: &MeshGLP<P, I>,
    tolerance: f64,
) -> (MeshGLP<P, I>, MeshRepairReport) {
    let mut report = MeshRepairReport::default();
    let vert_count = vert_count(mesh);
    let rep = weld_points(&mesh.vert_properties, vert_count, stride_of(mesh), tolerance);
    report.welded_vertices = rep.iter().enumerate().filter(|(v, r)| v != *r).count();

    let weld = |t: &Tri| if misses_a_vertex(t, vert_count) { [0; 3] } else { t.map(|v| rep[v as usize] as u32) };
    let welded: Vec<Tri> = tris_of(mesh).iter().map(weld).collect();
    let mut by_shape: Vec<(Tri, usize)> =
        welded.iter().enumerate().filter(|(_, t)| !repeats_a_vertex(t)).map(|(i, t)| (sorted(*t), i)).collect();
    report.dropped_degenerate = welded.len() - by_shape.len();
    by_shape.sort_unstable();
    by_shape.dedup_by_key(|s| s.0);
    report.dropped_duplicate = welded.len() - report.dropped_degenerate - by_shape.len();
    let mut kept: Vec<usize> = by_shape.iter().map(|s| s.1).collect();
    kept.sort_unstable();
    let mut tris: Vec<Tri> = kept.iter().map(|i| welded[*i]).collect();

    let (mut part, parts, by_edge) = wind_alike(&mut tris);
    let (rings, open) = boundary_loops(&tris);
    report.unfilled_holes = open;
    for ring in rings {
        // The new faces belong with the one that borders the hole.
        let border = by_edge.partition_point(|e| e.0 < edge_key(ring[0], ring[1]));
        part.extend(std::iter::repeat_n(part[by_edge[border].1], ring.len() - 2));
        tris.extend(ring[1..].windows(2).map(|w| [ring[0], w[0], w[1]]));
        report.filled_triangles += ring.len() - 2;
        report.filled_holes += 1;
    }
    face_outward(mesh, &mut tris, &part, parts);

    // Counted against the mesh as it came: a face turned twice was not turned.
    let mut before: Vec<Tri> = welded.iter().copied().map(rotated).collect();
    before.sort_unstable();
    let known = |f: Tri| before.binary_search(&rotated(f)).is_ok();
    report.reversed_faces = tris.iter().filter(|f| !known(**f) && known([f[0], f[2], f[1]])).count();

    let mut out = with_tris(mesh, &tris);
    out.merge_from_vert.clear();
    out.merge_to_vert.clear();
    let (out, strip) = strip_slivers(&out);
    report.stripped_slivers = strip.removed;
    (out, report)
}

/// How a face without area is taken out.
enum Sliver {
    /// Two corners in one place, which become one.
    Needle(u32, u32),
    /// The corner at this index lies on the edge between the other two.
    Flat(usize),
}
fn kind_of_sliver<P: MeshPrecision, I: MeshIndex>(m: &MeshGLP<P, I>, f: &Tri) -> Sliver {
    let p = f.map(|v| pos(m, v));
    let cell = |i: usize| p[i].map(|c| (c * 1e6).round() as i64);
    if let Some(i) = (0..3).find(|i| cell(*i) == cell((i + 1) % 3)) {
        let (a, b) = (f[i], f[(i + 1) % 3]);
        return Sliver::Needle(a.min(b), a.max(b));
    }
    let d2 = |a: usize, b: usize| (0..3).fold(0.0, |s, k| s + (p[a][k] - p[b][k]) * (p[a][k] - p[b][k]));
    let far = [d2(1, 2), d2(0, 2), d2(0, 1)];
    Sliver::Flat((1..3).fold(0, |best, i| if far[i] > far[best] { i } else { best }))
}

/// Takes out faces without area and splits their neighbours, so that no hole opens and no vertex moves.
pub fn strip_slivers<P: MeshPrecision, I: MeshIndex>(mesh: &MeshGLP<P, I>) -> (MeshGLP<P, I>, SliverStripReport) {
    let mut report = SliverStripReport::default();
    let mut tris = tris_of(mesh);
    let vert_count = vert_count(mesh);
    // One taken out can lay bare another.
    for _ in 0..12 {
        let mut is_sliver = vec![false; tris.len()];
        let mut slivers = vec![];
        let mut owners: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, f) in tris.iter().enumerate() {
            if misses_a_vertex(f, vert_count) || repeats_a_vertex(f) || !has_no_area(mesh, f) {
                continue;
            }
            is_sliver[i] = true;
            let kind = kind_of_sliver(mesh, f);
            if let Sliver::Flat(mid) = kind {
                owners.insert(edge_key(f[(mid + 1) % 3], f[(mid + 2) % 3]), vec![]);
            }
            slivers.push((i, kind));
        }
        if slivers.is_empty() {
            break;
        }
        report.passes += 1;
        if !owners.is_empty() {
            for (i, f) in tris.iter().enumerate() {
                for (a, b) in edges(f) {
                    if let Some(own) = owners.get_mut(&edge_key(a, b)) {
                        own.push(i);
                    }
                }
            }
        }

        let mut dead = vec![false; tris.len()];
        let mut added: Vec<Tri> = vec![];
        // Corners of needles that became one: any number of them can be at one place.
        let mut one: Vec<usize> = (0..vert_count).collect();
        for (i, kind) in slivers {
            if dead[i] {
                continue;
            }
            let mid = match kind {
                Sliver::Needle(keep, gone) => {
                    dead[i] = true;
                    let (a, b) = (root(&mut one, keep as usize), root(&mut one, gone as usize));
                    one[a.max(b)] = a.min(b);
                    report.removed += 1;
                    report.needles += 1;
                    continue;
                }
                Sliver::Flat(mid) => mid,
            };
            let f = tris[i];
            let (m, a, b) = (f[mid], f[(mid + 1) % 3], f[(mid + 2) % 3]);
            // Another sliver only where there is no better neighbour.
            let others = || owners[&edge_key(a, b)].iter().copied().filter(|&o| o != i && !dead[o]);
            let Some(near) = others().find(|&o| !is_sliver[o]).or_else(|| others().next()) else {
                report.left_behind += 1;
                continue;
            };
            let n = tris[near];
            let e = (0..3).find(|&e| edge_key(n[e], n[(e + 1) % 3]) == edge_key(a, b)).expect("it owns the edge");
            let (x, y, apex) = (n[e], n[(e + 1) % 3], n[(e + 2) % 3]);
            dead[i] = true;
            dead[near] = true;
            added.push([x, m, apex]);
            added.push([m, y, apex]);
            report.removed += 1;
            report.restitched += 1;
        }

        let alive = tris.iter().zip(&dead).filter(|(_, dead)| !**dead).map(|(t, _)| t);
        // A vertex the mesh does not have stays as it is.
        let mut one_of = |v: u32| if (v as usize) < vert_count { root(&mut one, v as usize) as u32 } else { v };
        let next: Vec<Tri> = alive.chain(&added).map(|f| f.map(&mut one_of)).collect();
        if next.len() == tris.len() && added.is_empty() {
            break;
        }
        tris = next;
    }
    (with_tris(mesh, &tris), report)
}

/// For each of `n` points, the lowest-numbered one it is welded to. The points are put in cells of
/// `tolerance`; one near the side of its cell also welds to points just across it. A tolerance of 0
/// welds equal points only.
pub fn weld_points<T: MeshPrecision>(data: &[T], n: usize, stride: usize, tolerance: f64) -> Vec<usize> {
    const NEAR: f64 = 1.0 / 64.0;
    let exact = tolerance.is_nan() || tolerance <= 0.0;
    let inv = if exact { 0.0 } else { 1.0 / tolerance };
    let point = |i: usize| [0, 1, 2].map(|a| data[i * stride + a]);

    let mut parent: Vec<usize> = (0..n).collect();
    let mut unite = |a: usize, b: usize| {
        let (a, b) = (root(&mut parent, a), root(&mut parent, b));
        parent[a.max(b)] = a.min(b);
    };
    let mut keyed: Vec<([i64; 3], usize)> = Vec::with_capacity(n);
    let mut leaning = vec![];
    for i in 0..n {
        if exact {
            // -0 and 0 are one place.
            keyed.push((point(i).map(|c| (c.to_f64() + 0.0).to_bits() as i64), i));
            continue;
        }
        let scaled = point(i).map(|c| c.to_f64() * inv);
        // Too far out for its cell to have a number (or NaN): doubles are sparser than cells there,
        // so it welds to its equals only. Its bits are no number a nearer cell has.
        let far = scaled.map(|s| s.is_nan() || s.abs() >= (1u64 << 60) as f64);
        let key = [0, 1, 2].map(|a| if far[a] { scaled[a].to_bits() as i64 } else { scaled[a].round() as i64 });
        let lean = [0, 1, 2].map(|a| {
            if far[a] {
                return 0;
            }
            let f = scaled[a] - key[a] as f64;
            i64::from(f > 0.5 - NEAR) - i64::from(f < -0.5 + NEAR)
        });
        keyed.push((key, i));
        if lean != [0; 3] {
            leaning.push((i, key, lean));
        }
    }
    keyed.sort_unstable();
    for w in keyed.windows(2).filter(|w| w[0].0 == w[1].0) {
        unite(w[0].1, w[1].1);
    }

    let reach = 2.0 * NEAR * tolerance;
    // Rounded to the precision of the points.
    let near = |p: T, q: T| T::from_f64(p.to_f64() - q.to_f64()).to_f64().abs() <= reach;
    for (i, key, lean) in leaning {
        let p = point(i);
        for mask in 1..8 {
            let across = [0, 1, 2].map(|a| mask & (1 << a) != 0);
            if (0..3).any(|a| across[a] && lean[a] == 0) {
                continue;
            }
            let probe = [0, 1, 2].map(|a| if across[a] { key[a].wrapping_add(lean[a]) } else { key[a] });
            let from = keyed.partition_point(|k| k.0 < probe);
            for &(_, j) in keyed[from..].iter().take_while(|k| k.0 == probe) {
                let q = point(j);
                if (0..3).all(|a| near(p[a], q[a])) {
                    unite(i, j);
                }
            }
        }
    }
    (0..n).map(|v| root(&mut parent, v)).collect()
}
