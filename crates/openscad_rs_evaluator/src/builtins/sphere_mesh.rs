//! The vertices and triangles of a sphere in each of its styles.

use super::prelude::*;
use std::collections::HashMap;
use std::f64::consts::PI;

pub fn sphere_mesh(style: &str, r: f64, segs: usize) -> MeshGL64 {
    let stacks = 2.max(segs.div_ceil(2));
    let mut mesh = MeshGL64 { num_prop: 3, ..Default::default() };
    match style {
        "aligned" => aligned(&mut mesh, r, segs, stacks, false),
        "stagger" => aligned(&mut mesh, r, segs, stacks, true),
        "icosa" => icosa(&mut mesh, r, segs),
        "octa" => octa(&mut mesh, r, segs),
        _ => rings(&mut mesh, r, segs, stacks),
    }
    mesh
}

fn push_vert(m: &mut MeshGL64, p: Vec3) -> usize {
    m.vert_properties.extend([p.x, p.y, p.z]);
    m.vert_properties.len() / 3 - 1
}
fn push_tri(m: &mut MeshGL64, corners: [usize; 3]) {
    m.tri_verts.extend(corners.map(|v| v as u64));
}

/// OpenSCAD's own sphere: rings with a flat cap at each end and no vertex at the poles.
fn rings(m: &mut MeshGL64, r: f64, n: usize, stacks: usize) {
    let step = PI / stacks as f64;
    for s in 0..stacks {
        let lat = -PI / 2.0 + (s as f64 + 0.5) * step;
        let ring_r = r * lat.cos();
        for seg in 0..n {
            let angle = 2.0 * PI * seg as f64 / n as f64;
            push_vert(m, Vec3::new(ring_r * angle.cos(), ring_r * angle.sin(), r * lat.sin()));
        }
    }
    for i in 1..n - 1 {
        push_tri(m, [0, i + 1, i]);
    }
    for lo in (0..stacks - 1).map(|s| s * n) {
        let hi = lo + n;
        for seg in 0..n {
            let next = (seg + 1) % n;
            push_tri(m, [lo + seg, lo + next, hi + next]);
            push_tri(m, [lo + seg, hi + next, hi + seg]);
        }
    }
    let top = (stacks - 1) * n;
    for i in 1..n - 1 {
        push_tri(m, [top, top + i, top + i + 1]);
    }
}

fn spherical(r: f64, theta: f64, phi: f64) -> Vec3 {
    let (th, ph) = (theta * PI / 180.0, phi * PI / 180.0);
    Vec3::new(r * ph.sin() * th.cos(), r * ph.sin() * th.sin(), r * ph.cos())
}
/// Rings between two poles; with `stagger` every other ring is turned by half a segment.
fn aligned(m: &mut MeshGL64, r: f64, n: usize, stacks: usize, stagger: bool) {
    push_vert(m, spherical(r, 0.0, 0.0));
    for i in 1..stacks {
        let phi = i as f64 * 180.0 / stacks as f64;
        let turn = if stagger && i % 2 != 0 { 0.5 } else { 0.0 };
        for j in 0..n {
            push_vert(m, spherical(r, (j as f64 + turn) * 360.0 / n as f64, phi));
        }
    }
    let south = push_vert(m, spherical(r, 0.0, 180.0));
    for i in 0..n {
        let (next, last_ring) = ((i + 1) % n, south - n);
        push_tri(m, [i + 1, next + 1, 0]);
        push_tri(m, [south, last_ring + next, last_ring + i]);
    }
    for i in 0..stacks - 2 {
        let hi = 1 + n * i;
        let lo = hi + n;
        for j in 0..n {
            let next = (j + 1) % n;
            if stagger && i % 2 != 0 {
                push_tri(m, [hi + j, lo + (j + n - 1) % n, lo + j]);
                push_tri(m, [hi + j, lo + j, hi + next]);
            } else {
                push_tri(m, [hi + j, lo + next, hi + next]);
                push_tri(m, [hi + j, lo + j, lo + next]);
            }
        }
    }
}

/// The point `m` of `n` steps along a quarter of the unit circle, the same bits seen from both ends.
fn quarter_arc(m: usize, n: usize) -> [f64; 2] {
    if 2 * m == n {
        return [0.5_f64.sqrt(); 2];
    }
    if 2 * m > n {
        let [x, y] = quarter_arc(n - m, n);
        return [y, x];
    }
    let t = (PI / 2.0) * m as f64 / n as f64;
    [t.cos(), t.sin()]
}
/// The direction with the weights a >= b >= c (a + b + c = n) towards the x, y and z axis.
fn octa_direction(a: usize, b: usize, c: usize, n: usize) -> Vec3 {
    if b == 0 {
        return Vec3::new(1.0, 0.0, 0.0);
    }
    let xy = |m| Vec3::new(quarter_arc(m, n)[0], quarter_arc(m, n)[1], 0.0);
    let xz = |m| Vec3::new(quarter_arc(m, n)[0], 0.0, quarter_arc(m, n)[1]);
    let yz = |m| Vec3::new(0.0, quarter_arc(m, n)[0], quarter_arc(m, n)[1]);
    if c == 0 {
        return xy(b);
    }
    let normalised = |v: Vec3| v / length(v);
    let c_level = cross(xz(c), yz(c));
    let b_level = cross(xy(b), yz(n - b));
    let a_level = cross(xy(n - a), xz(n - a));
    let meet = |u, v| {
        let p = normalised(cross(u, v));
        if p.x + p.y + p.z < 0.0 { -p } else { p }
    };
    let mut v = normalised(meet(c_level, b_level) + meet(b_level, a_level) + meet(a_level, c_level));
    if a == b {
        v.y = v.x;
    }
    if b == c {
        v.z = v.y;
    }
    v
}
/// The eight faces of an octahedron, each split into a triangular grid.
fn octa(m: &mut MeshGL64, r: f64, segs: usize) {
    let n = 1.max(segs.div_ceil(4));
    let mut index = HashMap::new();
    for signs in [1, -1].into_iter().flat_map(|x| [1, -1].map(|y| (x, y))).flat_map(|(x, y)| [1, -1].map(|z| [x, y, z])) {
        let mut vertex = |m: &mut MeshGL64, weights: [usize; 3]| {
            let key = [0, 1, 2].map(|i| signs[i] * weights[i] as i32);
            *index.entry(key).or_insert_with(|| {
                let mut axes = [0, 1, 2];
                axes.sort_by_key(|i| std::cmp::Reverse(weights[*i]));
                let [a, b, c] = axes.map(|i| weights[i]);
                let direction = octa_direction(a, b, c, n);
                let mut p = Vec3::default();
                for (rank, axis) in axes.into_iter().enumerate() {
                    p[axis] = r * f64::from(signs[axis]) * direction[rank];
                }
                push_vert(m, p)
            })
        };
        let mut tri = |a, b, c| {
            let [a, b, c] = [a, b, c].map(|w| vertex(m, w));
            push_tri(m, if signs.iter().product::<i32>() < 0 { [a, c, b] } else { [a, b, c] });
        };
        for i in 0..n {
            for j in 0..n - i {
                let k = n - 1 - i - j;
                tri([i + 1, j, k], [i, j + 1, k], [i, j, k + 1]);
                if k >= 1 {
                    tri([i, j + 1, k], [i + 1, j, k], [i + 1, j + 1, k - 1]);
                }
            }
        }
    }
}

/// The faces of a convex solid with triangular faces.
fn hull_faces(points: &[Vec3]) -> Vec<[usize; 3]> {
    let n = points.len();
    let mut faces = vec![];
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                let normal = cross(points[b] - points[a], points[c] - points[a]);
                let others = (0..n).filter(|k| ![a, b, c].contains(k));
                let sides: Vec<f64> = others.map(|k| dot(normal, points[k] - points[a])).collect();
                match (sides.iter().any(|d| *d > 1e-9), sides.iter().any(|d| *d < -1e-9)) {
                    (true, true) => {}
                    (_, false) => faces.push([a, c, b]),
                    _ => faces.push([a, b, c]),
                }
            }
        }
    }
    faces
}
/// An icosahedron whose faces are split into triangular grids, as BOSL2 does it.
fn icosa(m: &mut MeshGL64, r: f64, segs: usize) {
    let phi = (1.0 + 5.0_f64.sqrt()) / 2.0;
    let mut corners = vec![];
    for i in [-1.0, 1.0] {
        for j in [-1.0, 1.0] {
            corners.extend([Vec3::new(0.0, i, j * phi), Vec3::new(i, j * phi, 0.0), Vec3::new(j * phi, 0.0, i)]);
        }
    }
    let steps = 1.max((segs.max(5) as f64 / 5.0).round() as usize);
    let mut welded = HashMap::new();
    let mut add = |m: &mut MeshGL64, p: Vec3| {
        let u = r * p / length(p);
        let key = [u.x, u.y, u.z].map(|c| (c * 1e9).round() as i64);
        *welded.entry(key).or_insert_with(|| push_vert(m, u))
    };
    for [p0, p1, p2] in hull_faces(&corners).into_iter().map(|f| f.map(|i| corners[i])) {
        let mut grid = vec![];
        for i in 0..=steps {
            let mut row = vec![];
            for j in 0..=steps - i {
                let (a, b) = (i as f64 / steps as f64, j as f64 / steps as f64);
                row.push(add(m, p0 + (p1 - p0) * a + (p2 - p0) * b));
            }
            grid.push(row);
        }
        for i in 0..steps {
            for j in 0..steps - i {
                push_tri(m, [grid[i][j], grid[i + 1][j], grid[i][j + 1]]);
                if j + 1 < steps - i {
                    push_tri(m, [grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]]);
                }
            }
        }
    }
}
