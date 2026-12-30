//! Splits a polygon in space into triangles: libtess2 of 2015-01-13 (its commit c655ece with its own
//! e8cac53, 7e004eb and d7c34ac), for one contour, the odd winding rule and constrained Delaunay output.
//! It works in single precision, and the order of everything matters: a face that is not flat has
//! no one right split, so any other tessellator folds it differently.
//!
//! Derived from libtess2 and the SGI tessellator, SGI Free Software License B, Version 2.0:
//!
//! Copyright (C) [dates of first publication] Silicon Graphics, Inc. All Rights Reserved.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this software
//! and associated documentation files (the "Software"), to deal in the Software without restriction,
//! including without limitation the rights to use, copy, modify, merge, publish, distribute,
//! sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice including the dates of first publication and either this permission
//! notice or a reference to http://oss.sgi.com/projects/FreeB/ shall be included in all copies or
//! substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
//! NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! NONINFRINGEMENT. IN NO EVENT SHALL SILICON GRAPHICS, INC. BE LIABLE FOR ANY CLAIM, DAMAGES OR
//! OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
//! CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! Except as contained in this notice, the name of Silicon Graphics, Inc. shall not be used in
//! advertising or otherwise to promote the sale, use or other dealings in this Software without
//! prior written authorization from Silicon Graphics, Inc.

use openscad_rs_parser::{always, never};

/// The triangles of a closed outline, as indices into `points`. Those with a corner that is not in
/// `points`, where the outline crosses itself, are left out. `None` when there are too many
/// crossings.
pub fn tessellate(points: &[[f32; 3]]) -> Option<Vec<[usize; 3]>> {
    let mut mesh = Mesh::default();
    mesh.add_contour(points);
    let bounds = project(&mut mesh);
    let mut sweep = Sweep::new(mesh, bounds);
    sweep.compute_interior()?;
    let mut mesh = sweep.mesh;
    mesh.tessellate_interior();
    mesh.refine_delaunay();
    let mut out = vec![];
    for f in mesh.face_list() {
        if mesh.faces[f].inside {
            let corners: Vec<usize> = mesh.face_edges(f).iter().map(|e| mesh.verts[mesh.org(*e)].idx).collect();
            out.extend(<[usize; 3]>::try_from(corners).ok().filter(|t| !t.contains(&NONE)));
        }
    }
    Some(out)
}

const NONE: usize = usize::MAX;

/// A point of the plane that the sweep line runs over, along the first coordinate.
type P = [f32; 2];

fn leq(u: P, v: P) -> bool {
    u[0] < v[0] || (u[0] == v[0] && u[1] <= v[1])
}
/// How far `v` lies above the edge from `u` to `w`, where it passes `v`.
fn edge_eval(u: P, v: P, w: P) -> f32 {
    let (left, right) = (v[0] - u[0], w[0] - v[0]);
    if left + right > 0.0 {
        if left < right {
            (v[1] - u[1]) + (u[1] - w[1]) * (left / (left + right))
        } else {
            (v[1] - w[1]) + (w[1] - u[1]) * (right / (left + right))
        }
    } else {
        0.0
    }
}
/// The same, but only its sign is right, which is cheaper and more exact.
fn edge_sign(u: P, v: P, w: P) -> f32 {
    let (left, right) = (v[0] - u[0], w[0] - v[0]);
    if left + right > 0.0 { (v[1] - w[1]) * left + (v[1] - u[1]) * right } else { 0.0 }
}
/// Between `x` and `y`, as `a` is to `b`.
fn interpolate(a: f32, x: f32, b: f32, y: f32) -> f32 {
    let a = if a < 0.0 { 0.0 } else { a };
    let b = if b < 0.0 { 0.0 } else { b };
    if a <= b {
        if b == 0.0 { (x + y) / 2.0 } else { x + (y - x) * (a / (a + b)) }
    } else {
        y + (x - y) * (b / (a + b))
    }
}
/// The first coordinate of the point where two edges cross. Puts their ends in order.
fn crossing([o1, d1, o2, d2]: &mut [P; 4]) -> f32 {
    use std::mem::swap;
    if !leq(*o1, *d1) {
        swap(o1, d1);
    }
    if !leq(*o2, *d2) {
        swap(o2, d2);
    }
    if !leq(*o1, *o2) {
        swap(o1, o2);
        swap(d1, d2);
    }
    let (o1, d1, o2, d2) = (*o1, *d1, *o2, *d2);
    if !leq(o2, d1) {
        return (o2[0] + d1[0]) / 2.0; // They do not cross.
    }
    let (mut z1, mut z2, end) = if leq(d1, d2) {
        (edge_eval(o1, o2, d1), edge_eval(o2, d1, d2), d1)
    } else {
        (edge_sign(o1, o2, d1), -edge_sign(o1, d2, d1), d2)
    };
    if z1 + z2 < 0.0 {
        (z1, z2) = (-z1, -z2);
    }
    interpolate(z1, o2[0], z2, end[0])
}
fn intersection(up: [P; 2], low: [P; 2]) -> P {
    let mut ends = [up[0], up[1], low[0], low[1]];
    let x = crossing(&mut ends);
    [x, crossing(&mut ends.map(|p| [p[1], p[0]]))]
}

/// The angle at `at`, in radians.
fn angle(p: P, at: P, q: P) -> f32 {
    let (a, b) = ([q[0] - at[0], q[1] - at[1]], [p[0] - at[0], p[1] - at[1]]);
    let len = |v: P| f64::from(v[0] * v[0] + v[1] * v[1]).sqrt();
    let mut cos = a[0] * b[0] + a[1] * b[1];
    let lens = (len(a) * len(b)) as f32;
    if lens > 0.0 {
        cos /= lens;
    }
    f64::from(cos.clamp(-1.0, 1.0)).acos() as f32
}

struct Vertex {
    prev: usize,
    next: usize,
    edge: usize,
    coords: [f32; 3],
    at: P,
    pq_handle: i32,
    /// Its index in the input.
    idx: usize,
}
struct Face {
    prev: usize,
    next: usize,
    edge: usize,
    inside: bool,
}
/// One direction of an edge; the other one is `e ^ 1`.
struct HalfEdge {
    /// In the list of all edges. The even ones are in order; the odd ones run backwards.
    next: usize,
    /// The next one counter-clockwise around the origin.
    onext: usize,
    /// The next one counter-clockwise around the face on the left.
    lnext: usize,
    org: usize,
    face: usize,
    region: usize,
    winding: i32,
    mark: bool,
}
impl HalfEdge {
    fn new(e: usize, next: usize) -> Self {
        HalfEdge { next, onext: e, lnext: e ^ 1, org: NONE, face: NONE, region: NO_REGION, winding: 0, mark: false }
    }
}
/// The half-edge structure of Guibas and Stolfi. Each list has a head, element 0, that is no part
/// of it.
struct Mesh {
    verts: Vec<Vertex>,
    faces: Vec<Face>,
    edges: Vec<HalfEdge>,
}
impl Default for Mesh {
    fn default() -> Self {
        let head = Vertex { prev: 0, next: 0, edge: NONE, coords: [0.0; 3], at: [0.0; 2], pq_handle: 0, idx: NONE };
        Mesh {
            verts: vec![head],
            faces: vec![Face { prev: 0, next: 0, edge: NONE, inside: false }],
            edges: vec![HalfEdge::new(0, 0), HalfEdge::new(1, 1)],
        }
    }
}

impl Mesh {
    fn org(&self, e: usize) -> usize {
        self.edges[e].org
    }
    fn dst(&self, e: usize) -> usize {
        self.edges[e ^ 1].org
    }
    fn org_at(&self, e: usize) -> P {
        self.verts[self.org(e)].at
    }
    fn dst_at(&self, e: usize) -> P {
        self.verts[self.dst(e)].at
    }
    fn onext(&self, e: usize) -> usize {
        self.edges[e].onext
    }
    fn lnext(&self, e: usize) -> usize {
        self.edges[e].lnext
    }
    fn oprev(&self, e: usize) -> usize {
        self.edges[e ^ 1].lnext
    }
    fn lprev(&self, e: usize) -> usize {
        self.edges[e].onext ^ 1
    }
    fn rprev(&self, e: usize) -> usize {
        self.edges[e ^ 1].onext
    }
    fn goes_left(&self, e: usize) -> bool {
        leq(self.dst_at(e), self.org_at(e))
    }
    fn goes_right(&self, e: usize) -> bool {
        leq(self.org_at(e), self.dst_at(e))
    }
    fn is_internal(&self, e: usize) -> bool {
        self.faces[self.edges[e ^ 1].face].inside
    }
    fn vert_list(&self) -> Vec<usize> {
        std::iter::successors(Some(self.verts[0].next), |v| Some(self.verts[*v].next)).take_while(|v| *v != 0).collect()
    }
    fn face_list(&self) -> Vec<usize> {
        std::iter::successors(Some(self.faces[0].next), |f| Some(self.faces[*f].next)).take_while(|f| *f != 0).collect()
    }
    fn face_edges(&self, f: usize) -> Vec<usize> {
        let start = self.faces[f].edge;
        let mut out = vec![start];
        let mut e = self.lnext(start);
        while e != start {
            out.push(e);
            e = self.lnext(e);
        }
        out
    }

    fn new_edge(&mut self, before: usize) -> usize {
        let next = before & !1;
        let prev = self.edges[next ^ 1].next;
        let e = self.edges.len();
        self.edges.push(HalfEdge::new(e, next));
        self.edges.push(HalfEdge::new(e ^ 1, prev));
        self.edges[prev ^ 1].next = e;
        self.edges[next ^ 1].next = e ^ 1;
        e
    }
    fn swap_onext(&mut self, a: usize, b: usize) {
        let (a_next, b_next) = (self.onext(a), self.onext(b));
        self.edges[a_next ^ 1].lnext = b;
        self.edges[b_next ^ 1].lnext = a;
        self.edges[a].onext = b_next;
        self.edges[b].onext = a_next;
    }
    fn set_org(&mut self, start: usize, v: usize) {
        let mut e = start;
        loop {
            self.edges[e].org = v;
            e = self.onext(e);
            if e == start {
                return;
            }
        }
    }
    fn set_face(&mut self, start: usize, f: usize) {
        let mut e = start;
        loop {
            self.edges[e].face = f;
            e = self.lnext(e);
            if e == start {
                return;
            }
        }
    }
    fn new_vertex(&mut self, edge: usize, next: usize) {
        let (v, prev) = (self.verts.len(), self.verts[next].prev);
        self.verts.push(Vertex { prev, next, edge, coords: [0.0; 3], at: [0.0; 2], pq_handle: 0, idx: NONE });
        self.verts[prev].next = v;
        self.verts[next].prev = v;
        self.set_org(edge, v);
    }
    fn new_face(&mut self, edge: usize, next: usize) {
        let (f, prev) = (self.faces.len(), self.faces[next].prev);
        self.faces.push(Face { prev, next, edge, inside: self.faces[next].inside });
        self.faces[prev].next = f;
        self.faces[next].prev = f;
        self.set_face(edge, f);
    }
    fn kill_edge(&mut self, e: usize) {
        let e = e & !1;
        let (next, prev) = (self.edges[e].next, self.edges[e ^ 1].next);
        self.edges[next ^ 1].next = prev;
        self.edges[prev ^ 1].next = next;
    }
    fn kill_vertex(&mut self, v: usize, new_org: usize) {
        self.set_org(self.verts[v].edge, new_org);
        let Vertex { prev, next, .. } = self.verts[v];
        self.verts[next].prev = prev;
        self.verts[prev].next = next;
    }
    fn kill_face(&mut self, f: usize, new_face: usize) {
        self.set_face(self.faces[f].edge, new_face);
        let Face { prev, next, .. } = self.faces[f];
        self.faces[next].prev = prev;
        self.faces[prev].next = next;
    }

    /// An edge with its two ends and a face around it.
    fn make_edge(&mut self) -> usize {
        let e = self.new_edge(0);
        self.new_vertex(e, 0);
        self.new_vertex(e ^ 1, 0);
        self.new_face(e, 0);
        e
    }
    /// Exchanges what follows the two edges around their origins: this joins two vertices into one
    /// or splits one, and joins or splits faces likewise.
    fn splice(&mut self, org: usize, dst: usize) {
        if org == dst {
            return;
        }
        let join_verts = self.org(dst) != self.org(org);
        if join_verts {
            self.kill_vertex(self.org(dst), self.org(org));
        }
        let join_faces = self.edges[dst].face != self.edges[org].face;
        if join_faces {
            self.kill_face(self.edges[dst].face, self.edges[org].face);
        }
        self.swap_onext(dst, org);
        if !join_verts {
            let v = self.org(org);
            self.new_vertex(dst, v);
            self.verts[v].edge = org;
        }
        if !join_faces {
            let f = self.edges[org].face;
            self.new_face(dst, f);
            self.faces[f].edge = org;
        }
    }
    fn delete(&mut self, e: usize) {
        let sym = e ^ 1;
        let join_faces = self.edges[e].face != self.edges[sym].face;
        if join_faces {
            self.kill_face(self.edges[e].face, self.edges[sym].face);
        }
        if self.onext(e) == e {
            self.kill_vertex(self.org(e), NONE);
        } else {
            let (right, org) = (self.edges[sym].face, self.org(e));
            self.faces[right].edge = self.oprev(e);
            self.verts[org].edge = self.onext(e);
            self.swap_onext(e, self.oprev(e));
            if !join_faces {
                self.new_face(e, self.edges[e].face);
            }
        }
        if self.onext(sym) == sym {
            self.kill_vertex(self.org(sym), NONE);
            self.kill_face(self.edges[sym].face, NONE);
        } else {
            let (left, org) = (self.edges[e].face, self.org(sym));
            self.faces[left].edge = self.oprev(sym);
            self.verts[org].edge = self.onext(sym);
            self.swap_onext(sym, self.oprev(sym));
        }
        self.kill_edge(e);
    }
    /// Splits `e` at a new vertex; the result is its second half.
    fn split_edge(&mut self, e: usize) -> usize {
        // First a new edge from where `e` ends to a new vertex ...
        let new = self.new_edge(e);
        self.swap_onext(new, self.lnext(e));
        self.edges[new].org = self.dst(e);
        self.new_vertex(new ^ 1, self.org(new));
        let face = self.edges[e].face;
        self.edges[new].face = face;
        self.edges[new ^ 1].face = face;
        // ... which is then moved to lie between the two.
        let new = new ^ 1;
        self.swap_onext(e ^ 1, self.oprev(e ^ 1));
        self.swap_onext(e ^ 1, new);
        self.edges[e ^ 1].org = self.org(new);
        let dst = self.dst(new);
        self.verts[dst].edge = new ^ 1;
        self.edges[new ^ 1].face = self.edges[e ^ 1].face;
        self.edges[new].winding = self.edges[e].winding;
        self.edges[new ^ 1].winding = self.edges[e ^ 1].winding;
        new
    }
    /// A new edge from the end of `org` to the start of `dst`.
    fn connect(&mut self, org: usize, dst: usize) -> usize {
        let new = self.new_edge(org);
        let face = self.edges[org].face;
        let join_faces = self.edges[dst].face != face;
        if join_faces {
            self.kill_face(self.edges[dst].face, face);
        }
        self.swap_onext(new, self.lnext(org));
        self.swap_onext(new ^ 1, dst);
        self.edges[new].org = self.dst(org);
        self.edges[new ^ 1].org = self.org(dst);
        self.edges[new].face = face;
        self.edges[new ^ 1].face = face;
        self.faces[face].edge = new ^ 1;
        if !join_faces {
            self.new_face(new, face);
        }
        new
    }
    fn add_winding(&mut self, to: usize, from: usize) {
        self.edges[to].winding += self.edges[from].winding;
        self.edges[to ^ 1].winding += self.edges[from ^ 1].winding;
    }

    fn add_contour(&mut self, points: &[[f32; 3]]) {
        let mut e = NONE;
        for (idx, p) in points.iter().enumerate() {
            if e == NONE {
                e = self.make_edge();
                self.splice(e, e ^ 1);
            } else {
                self.split_edge(e);
                e = self.lnext(e);
            }
            let v = self.org(e);
            (self.verts[v].coords, self.verts[v].idx) = (*p, idx);
            self.edges[e].winding = 1;
            self.edges[e ^ 1].winding = -1;
        }
    }

    /// Splits a face that every vertical line meets in one stretch at most.
    fn tessellate_region(&mut self, f: usize) {
        let mut up = self.faces[f].edge;
        while self.goes_left(up) {
            up = self.lprev(up);
        }
        while self.goes_right(up) {
            up = self.lnext(up);
        }
        let mut lo = self.lprev(up);
        while self.lnext(up) != lo {
            if leq(self.dst_at(up), self.org_at(lo)) {
                while self.lnext(lo) != up && {
                    let next = self.lnext(lo);
                    self.goes_left(next) || edge_sign(self.org_at(lo), self.dst_at(lo), self.dst_at(next)) <= 0.0
                } {
                    lo = self.connect(self.lnext(lo), lo) ^ 1;
                }
                lo = self.lprev(lo);
            } else {
                while self.lnext(lo) != up && {
                    let prev = self.lprev(up);
                    self.goes_right(prev) || edge_sign(self.dst_at(up), self.org_at(up), self.org_at(prev)) >= 0.0
                } {
                    up = self.connect(up, self.lprev(up)) ^ 1;
                }
                up = self.lnext(up);
            }
        }
        while self.lnext(self.lnext(lo)) != up {
            lo = self.connect(self.lnext(lo), lo) ^ 1;
        }
    }
    fn tessellate_interior(&mut self) {
        for f in self.face_list() {
            if self.faces[f].inside {
                self.tessellate_region(f);
            }
        }
    }

    fn is_locally_delaunay(&self, e: usize) -> bool {
        let opposite = |e: usize| {
            let next = self.lnext(e);
            angle(self.org_at(next), self.org_at(self.lnext(next)), self.org_at(e))
        };
        f64::from(opposite(e) + opposite(e ^ 1)) < std::f64::consts::PI + 0.01
    }
    /// Replaces the edge between two triangles by the other diagonal of the two.
    fn flip(&mut self, a0: usize) {
        let (a1, b0) = (self.lnext(a0), a0 ^ 1);
        let (a2, b1) = (self.lnext(a1), self.lnext(b0));
        let b2 = self.lnext(b1);
        let (a_org, a_opp) = (self.org(a0), self.org(a2));
        let (b_org, b_opp) = (self.org(b0), self.org(b2));
        let (fa, fb) = (self.edges[a0].face, self.edges[b0].face);
        self.edges[a0].org = b_opp;
        self.edges[b0].org = a_opp;
        for (e, onext) in [(a0, b1 ^ 1), (b0, a1 ^ 1), (a2, b0), (b2, a0), (b1, a2 ^ 1), (a1, b2 ^ 1)] {
            self.edges[e].onext = onext;
        }
        for (e, lnext) in [(a0, a2), (a2, b1), (b1, a0), (b0, b2), (b2, a1), (a1, b0)] {
            self.edges[e].lnext = lnext;
        }
        (self.edges[a1].face, self.edges[b1].face) = (fb, fa);
        (self.faces[fa].edge, self.faces[fb].edge) = (a0, b0);
        if self.verts[a_org].edge == a0 {
            self.verts[a_org].edge = b1;
        }
        if self.verts[b_org].edge == b0 {
            self.verts[b_org].edge = a1;
        }
    }
    fn refine_delaunay(&mut self) {
        let mut stack = vec![];
        for f in self.face_list() {
            if !self.faces[f].inside {
                continue;
            }
            for e in self.face_edges(f) {
                self.edges[e].mark = self.is_internal(e);
                if self.edges[e].mark && !self.edges[e ^ 1].mark {
                    stack.push(e);
                }
            }
        }
        while let Some(e) = stack.pop() {
            self.edges[e].mark = false;
            self.edges[e ^ 1].mark = false;
            if self.is_locally_delaunay(e) {
                continue;
            }
            self.flip(e);
            // Not the fourth neighbour, self.lprev(e ^ 1): libtess2 forgets it.
            for near in [self.lnext(e), self.lprev(e), self.lnext(e ^ 1)] {
                if !self.edges[near].mark && self.is_internal(near) {
                    self.edges[near].mark = true;
                    self.edges[near ^ 1].mark = true;
                    stack.push(near);
                }
            }
        }
    }
}

fn longest_axis(v: [f32; 3]) -> usize {
    let first = usize::from(v[1].abs() > v[0].abs());
    if v[2].abs() > v[first].abs() { 2 } else { first }
}
fn shortest_axis(v: [f32; 3]) -> usize {
    let first = usize::from(v[1].abs() < v[0].abs());
    if v[2].abs() < v[first].abs() { 2 } else { first }
}
/// The normal of the largest triangle on the two points that are farthest apart on some axis.
fn normal(points: &[[f32; 3]]) -> [f32; 3] {
    let (mut min, mut max) = ([points[0]; 3], [points[0]; 3]);
    for p in points {
        for i in 0..3 {
            if p[i] < min[i][i] {
                min[i] = *p;
            }
            if p[i] > max[i][i] {
                max[i] = *p;
            }
        }
    }
    let size = |i: usize| max[i][i] - min[i][i];
    let mut i = usize::from(size(1) > size(0));
    if size(2) > size(i) {
        i = 2;
    }
    if min[i][i] >= max[i][i] {
        return [0.0, 0.0, 1.0];
    }
    let to = max[i];
    let sub = |a: [f32; 3]| [a[0] - to[0], a[1] - to[1], a[2] - to[2]];
    let d1 = sub(min[i]);
    let mut longest = 0.0;
    let mut out = [0.0; 3];
    for p in points {
        let d2 = sub(*p);
        let n = [d1[1] * d2[2] - d1[2] * d2[1], d1[2] * d2[0] - d1[0] * d2[2], d1[0] * d2[1] - d1[1] * d2[0]];
        let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        if len2 > longest {
            (longest, out) = (len2, n);
        }
    }
    if longest <= 0.0 {
        // All on one line: any normal will do.
        out[shortest_axis(d1)] = 1.0;
    }
    out
}
/// Puts the vertices on the plane of two coordinate axes that shows the polygon largest. The result
/// is their bounds.
fn project(mesh: &mut Mesh) -> [P; 2] {
    let verts = mesh.vert_list();
    let points: Vec<[f32; 3]> = verts.iter().map(|v| mesh.verts[*v].coords).collect();
    let norm = normal(&points);
    let axis = longest_axis(norm);
    let (mut s, mut t) = ([0.0; 3], [0.0; 3]);
    s[(axis + 1) % 3] = 1.0;
    t[(axis + 2) % 3] = if norm[axis] > 0.0 { 1.0 } else { -1.0 };
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    for v in &verts {
        let v = &mut mesh.verts[*v];
        v.at = [dot(v.coords, s), dot(v.coords, t)];
    }
    let mut area = 0.0;
    for f in mesh.face_list() {
        if mesh.edges[mesh.faces[f].edge].winding > 0 {
            for e in mesh.face_edges(f) {
                let (a, b) = (mesh.org_at(e), mesh.dst_at(e));
                area += (a[0] - b[0]) * (a[1] + b[1]);
            }
        }
    }
    if area < 0.0 {
        verts.iter().for_each(|v| mesh.verts[*v].at[1] *= -1.0);
    }
    let first = mesh.verts[verts[0]].at;
    let [mut min, mut max] = [first, first];
    for v in &verts {
        let at = mesh.verts[*v].at;
        for i in 0..2 {
            if at[i] < min[i] {
                min[i] = at[i];
            }
            if at[i] > max[i] {
                max[i] = at[i];
            }
        }
    }
    [min, max]
}

/// The vertices still to come, leftmost first. Those there from the start are sorted once; those
/// that crossings add are in a heap. A handle below 0 is one of `keys`.
#[derive(Default)]
struct Queue {
    keys: Vec<usize>,
    /// Indices into `keys`, the leftmost vertex last.
    order: Vec<usize>,
    max: usize,
    /// Of the heap.
    size: usize,
    /// Handles, from place 1 on.
    nodes: Vec<usize>,
    /// (vertex, its place in `nodes`; for a free handle the next free one)
    handles: Vec<(usize, usize)>,
    free: usize,
}
impl Queue {
    /// With more of them OpenSCAD's own tessellation fails too.
    const ROOM_FOR_CROSSINGS: usize = 256;

    fn new(verts: &mut [Vertex], list: Vec<usize>) -> Queue {
        for (i, v) in list.iter().enumerate() {
            verts[*v].pq_handle = -(i as i32) - 1;
        }
        let max = list.len() + Self::ROOM_FOR_CROSSINGS;
        let mut order: Vec<usize> = (0..list.len()).collect();
        sort_backwards(&mut order, |x, y| leq(verts[list[x]].at, verts[list[y]].at));
        let (nodes, handles) = (vec![0; max + 2], vec![(NONE, 0); max + 2]);
        Queue { keys: list, order, max, nodes, handles, ..Default::default() }
    }

    fn key(&self, node: usize) -> usize {
        self.handles[self.nodes[node]].0
    }
    fn place(&mut self, node: usize, handle: usize) {
        self.nodes[node] = handle;
        self.handles[handle].1 = node;
    }
    fn float_down(&mut self, verts: &[Vertex], mut node: usize) {
        let handle = self.nodes[node];
        let key = self.handles[handle].0;
        loop {
            let mut child = node * 2;
            if child < self.size && leq(verts[self.key(child + 1)].at, verts[self.key(child)].at) {
                child += 1;
            }
            if child > self.size || leq(verts[key].at, verts[self.key(child)].at) {
                return self.place(node, handle);
            }
            self.place(node, self.nodes[child]);
            node = child;
        }
    }
    fn float_up(&mut self, verts: &[Vertex], mut node: usize) {
        let handle = self.nodes[node];
        let key = self.handles[handle].0;
        loop {
            let parent = node / 2;
            if parent == 0 || leq(verts[self.key(parent)].at, verts[key].at) {
                return self.place(node, handle);
            }
            self.place(node, self.nodes[parent]);
            node = parent;
        }
    }
    /// `None` when it is full.
    fn insert(&mut self, verts: &[Vertex], v: usize) -> Option<i32> {
        self.size += 1;
        if self.size * 2 > self.max {
            return None;
        }
        let handle = if self.free == 0 { self.size } else { self.free };
        if self.free != 0 {
            self.free = self.handles[handle].1;
        }
        self.place(self.size, handle);
        self.handles[handle].0 = v;
        self.float_up(verts, self.size);
        Some(handle as i32)
    }
    fn release(&mut self, handle: usize) {
        self.handles[handle] = (NONE, self.free);
        self.free = handle;
    }
    fn sorted_min(&self) -> Option<usize> {
        self.order.last().map(|i| self.keys[*i])
    }
    /// The leftmost vertex, and whether it is in the heap.
    fn min(&self, verts: &[Vertex]) -> Option<(usize, bool)> {
        let heap = (self.size > 0).then(|| self.key(1));
        match (self.sorted_min(), heap) {
            (Some(s), Some(h)) if !leq(verts[h].at, verts[s].at) => Some((s, false)),
            (Some(s), None) => Some((s, false)),
            (_, h) => h.map(|h| (h, true)),
        }
    }
    fn drop_deleted(&mut self) {
        while self.sorted_min() == Some(NONE) {
            self.order.pop();
        }
    }
    fn extract_min(&mut self, verts: &[Vertex]) -> Option<usize> {
        let (v, in_heap) = self.min(verts)?;
        if in_heap {
            let handle = self.nodes[1];
            self.place(1, self.nodes[self.size]);
            self.release(handle);
            self.size -= 1;
            if self.size > 0 {
                self.float_down(verts, 1);
            }
        } else {
            self.order.pop();
            self.drop_deleted();
        }
        Some(v)
    }
    fn delete(&mut self, verts: &[Vertex], handle: i32) {
        if handle < 0 {
            self.keys[(-handle - 1) as usize] = NONE;
            return self.drop_deleted();
        }
        let handle = handle as usize;
        let node = self.handles[handle].1;
        self.place(node, self.nodes[self.size]);
        self.size -= 1;
        if node <= self.size {
            if node <= 1 || leq(verts[self.key(node / 2)].at, verts[self.key(node)].at) {
                self.float_down(verts, node);
            } else {
                self.float_up(verts, node);
            }
        }
        self.release(handle);
    }
}

/// Sorts from last to first. Which of two equal ones comes first is part of the result, so no other
/// sort will do.
fn sort_backwards(order: &mut [usize], leq: impl Fn(usize, usize) -> bool) {
    let mut seed = 2016473283_u32;
    let mut stack = vec![(0, order.len() as isize - 1)];
    while let Some((mut p, mut r)) = stack.pop() {
        while r > p + 10 {
            seed = seed.wrapping_mul(1539415821).wrapping_add(1);
            order.swap(p as usize, (p + seed as isize % (r - p + 1)) as usize);
            let pivot = order[p as usize];
            let (mut i, mut j) = (p - 1, r + 1);
            loop {
                i += 1;
                while !leq(order[i as usize], pivot) {
                    i += 1;
                }
                j -= 1;
                while !leq(pivot, order[j as usize]) {
                    j -= 1;
                }
                if i >= j {
                    break;
                }
                order.swap(i as usize, j as usize);
            }
            if i - p < r - j {
                stack.push((j + 1, r));
                r = i - 1;
            } else {
                stack.push((p, i - 1));
                p = j + 1;
            }
        }
        for i in p + 1..=r {
            let mut j = i;
            while j > p && !leq(order[i as usize], order[j as usize - 1]) {
                j -= 1;
            }
            order[j as usize..=i as usize].rotate_right(1);
        }
    }
}

/// The space between two edges that the sweep line crosses, named by the upper one.
struct Region {
    up: usize,
    /// The regions above and below it.
    above: usize,
    below: usize,
    winding: i32,
    inside: bool,
    dirty: bool,
    /// The upper edge is only for the time being, till there is a real one to put in its place.
    fix_upper: bool,
}
/// The head of the list of regions, and so what lies beyond the topmost and the lowest.
const NO_REGION: usize = 0;

struct Sweep {
    mesh: Mesh,
    regions: Vec<Region>,
    queue: Queue,
    /// The vertex the sweep line is at.
    event: usize,
}
impl Sweep {
    fn new(mesh: Mesh, [min, max]: [P; 2]) -> Sweep {
        let head = Region { up: 0, above: 0, below: 0, winding: 0, inside: false, dirty: false, fix_upper: false };
        let mut s = Sweep { mesh, regions: vec![head], queue: Queue::default(), event: 0 };
        s.remove_degenerate_edges();
        let list = s.mesh.vert_list();
        s.queue = Queue::new(&mut s.mesh.verts, list);
        // An edge below everything and one above. The margin must be one that rounding does not take away.
        let margin = |i: usize| {
            let size = f64::from(max[i] - min[i]);
            let least = 1e-6 * f64::from(max[i].abs().max(min[i].abs()));
            if size > least { size } else if least > 0.0 { least } else { 0.01 }
        };
        let low = |i: usize| (f64::from(min[i]) - margin(i)) as f32;
        let high = |i: usize| (f64::from(max[i]) + margin(i)) as f32;
        for t in [low(1), high(1)] {
            let e = s.mesh.make_edge();
            let (org, dst) = (s.mesh.org(e), s.mesh.dst(e));
            s.mesh.verts[org].at = [high(0), t];
            s.mesh.verts[dst].at = [low(0), t];
            s.event = dst;
            s.insert_region(NO_REGION, e);
        }
        s
    }

    fn at(&self, v: usize) -> P {
        self.mesh.verts[v].at
    }
    fn above(&self, r: usize) -> usize {
        self.regions[r].above
    }
    fn below(&self, r: usize) -> usize {
        self.regions[r].below
    }
    fn up(&self, r: usize) -> usize {
        self.regions[r].up
    }
    fn mark_dirty(&mut self, regions: [usize; 2]) {
        regions.iter().for_each(|r| self.regions[*r].dirty = true);
    }

    /// Whether edge `e1` is below `e2` at the sweep line, or no higher.
    fn edge_leq(&self, e1: usize, e2: usize) -> bool {
        let m = &self.mesh;
        let event = self.at(self.event);
        let (org1, dst1, org2, dst2) = (m.org_at(e1), m.dst_at(e1), m.org_at(e2), m.dst_at(e2));
        match (m.dst(e1) == self.event, m.dst(e2) == self.event) {
            (true, true) if leq(org1, org2) => edge_sign(dst2, org1, org2) <= 0.0,
            (true, true) => edge_sign(dst1, org2, org1) >= 0.0,
            (true, false) => edge_sign(dst2, event, org2) <= 0.0,
            (false, true) => edge_sign(dst1, event, org1) >= 0.0,
            (false, false) => edge_eval(dst1, event, org1) >= edge_eval(dst2, event, org2),
        }
    }
    /// A new region for `up`, somewhere under region `under`.
    fn insert_region(&mut self, under: usize, up: usize) -> usize {
        let mut below = self.below(under);
        while below != NO_REGION && !self.edge_leq(self.up(below), up) {
            below = self.below(below);
        }
        let (r, above) = (self.regions.len(), self.above(below));
        self.regions.push(Region { up, above, below, winding: 0, inside: false, dirty: false, fix_upper: false });
        self.regions[above].below = r;
        self.regions[below].above = r;
        r
    }
    fn add_region_below(&mut self, above: usize, up: usize) -> usize {
        let r = self.insert_region(above, up);
        self.mesh.edges[up].region = r;
        r
    }
    fn delete_region(&mut self, r: usize) {
        let Region { up, above, below, .. } = self.regions[r];
        self.mesh.edges[up].region = NO_REGION;
        self.regions[above].below = below;
        self.regions[below].above = above;
    }
    fn fix_upper_edge(&mut self, r: usize, e: usize) {
        self.mesh.delete(self.up(r));
        self.regions[r].fix_upper = false;
        self.regions[r].up = e;
        self.mesh.edges[e].region = r;
    }
    fn top_left_region(&mut self, mut r: usize) -> usize {
        let org = self.mesh.org(self.up(r));
        loop {
            r = self.above(r);
            if self.mesh.org(self.up(r)) != org {
                break;
            }
        }
        if self.regions[r].fix_upper {
            let e = self.mesh.connect(self.up(self.below(r)) ^ 1, self.mesh.lnext(self.up(r)));
            self.fix_upper_edge(r, e);
            r = self.above(r);
        }
        r
    }
    fn top_right_region(&self, mut r: usize) -> usize {
        let dst = self.mesh.dst(self.up(r));
        loop {
            r = self.above(r);
            if self.mesh.dst(self.up(r)) != dst {
                return r;
            }
        }
    }
    fn set_winding(&mut self, r: usize, winding: i32) {
        self.regions[r].winding = winding;
        self.regions[r].inside = winding & 1 != 0;
    }
    fn finish_region(&mut self, r: usize) {
        let e = self.up(r);
        let f = self.mesh.edges[e].face;
        self.mesh.faces[f].inside = self.regions[r].inside;
        self.mesh.faces[f].edge = e;
        self.delete_region(r);
    }
    /// Finishes the regions left of the event, from `first` down to `last`. The result is the
    /// lowest edge.
    fn finish_left_regions(&mut self, first: usize, last: usize) -> usize {
        let mut prev = first;
        let mut e_prev = self.up(first);
        // It ends at a region whose edge begins elsewhere, which comes first.
        while always(prev != last) {
            self.regions[prev].fix_upper = false;
            let r = self.below(prev);
            let mut e = self.up(r);
            if self.mesh.org(e) != self.mesh.org(e_prev) {
                if !self.regions[r].fix_upper {
                    self.finish_region(prev);
                    break;
                }
                e = self.mesh.connect(self.mesh.lprev(e_prev), e ^ 1);
                self.fix_upper_edge(r, e);
            }
            if self.mesh.onext(e_prev) != e {
                self.mesh.splice(self.mesh.oprev(e), e);
                self.mesh.splice(e_prev, e);
            }
            self.finish_region(prev);
            e_prev = self.up(r);
            prev = r;
        }
        e_prev
    }
    /// Adds regions for the edges that leave the event to the right, from `first` up to but not
    /// including `last`.
    fn add_right_edges(
        &mut self,
        up: usize,
        first: usize,
        last: usize,
        top_left: Option<usize>,
        clean_up: bool,
    ) -> Option<()> {
        let mut e = first;
        loop {
            self.add_region_below(up, e ^ 1);
            e = self.mesh.onext(e);
            if e == last {
                break;
            }
        }
        let mut e_prev = top_left.unwrap_or_else(|| self.mesh.rprev(self.up(self.below(up))));
        let mut prev = up;
        let mut first_time = true;
        loop {
            let r = self.below(prev);
            let e = self.up(r) ^ 1;
            if self.mesh.org(e) != self.mesh.org(e_prev) {
                break;
            }
            if self.mesh.onext(e) != e_prev {
                self.mesh.splice(self.mesh.oprev(e), e);
                self.mesh.splice(self.mesh.oprev(e_prev), e);
            }
            self.set_winding(r, self.regions[prev].winding - self.mesh.edges[e].winding);
            self.regions[prev].dirty = true;
            if !first_time && self.check_right_splice(prev) {
                self.mesh.add_winding(e, e_prev);
                self.delete_region(prev);
                self.mesh.delete(e_prev);
            }
            first_time = false;
            (prev, e_prev) = (r, e);
        }
        self.regions[prev].dirty = true;
        if clean_up {
            self.walk_dirty_regions(prev)?;
        }
        Some(())
    }

    /// Puts right the upper and lower edge of `up` if they are the wrong way round at their right
    /// ends. The result says if they were.
    fn check_right_splice(&mut self, up: usize) -> bool {
        let lo = self.below(up);
        let (e_up, e_lo) = (self.up(up), self.up(lo));
        let (org_up, org_lo) = (self.mesh.org(e_up), self.mesh.org(e_lo));
        let (at_up, at_lo) = (self.at(org_up), self.at(org_lo));
        if leq(at_up, at_lo) {
            if edge_sign(self.mesh.dst_at(e_lo), at_up, at_lo) > 0.0 {
                return false;
            }
            if at_up != at_lo {
                self.mesh.split_edge(e_lo ^ 1);
                self.mesh.splice(e_up, self.mesh.oprev(e_lo));
                self.mark_dirty([up, lo]);
            } else if org_up != org_lo {
                self.queue.delete(&self.mesh.verts, self.mesh.verts[org_up].pq_handle);
                self.mesh.splice(self.mesh.oprev(e_lo), e_up);
            }
        } else {
            if edge_sign(self.mesh.dst_at(e_up), at_lo, at_up) < 0.0 {
                return false;
            }
            self.mark_dirty([self.above(up), up]);
            self.mesh.split_edge(e_up ^ 1);
            self.mesh.splice(self.mesh.oprev(e_lo), e_up);
        }
        true
    }
    /// The same for their left ends.
    fn check_left_splice(&mut self, up: usize) -> bool {
        let lo = self.below(up);
        let (e_up, e_lo) = (self.up(up), self.up(lo));
        let (at_up, at_lo) = (self.mesh.dst_at(e_up), self.mesh.dst_at(e_lo));
        let face = if leq(at_up, at_lo) {
            if edge_sign(at_up, at_lo, self.mesh.org_at(e_up)) < 0.0 {
                return false;
            }
            self.mark_dirty([self.above(up), up]);
            let e = self.mesh.split_edge(e_up);
            self.mesh.splice(e_lo ^ 1, e);
            self.mesh.edges[e].face
        } else {
            if edge_sign(at_lo, at_up, self.mesh.org_at(e_lo)) > 0.0 {
                return false;
            }
            self.mark_dirty([up, lo]);
            let e = self.mesh.split_edge(e_lo);
            self.mesh.splice(self.mesh.lnext(e_up), e_lo ^ 1);
            self.mesh.edges[e ^ 1].face
        };
        self.mesh.faces[face].inside = self.regions[up].inside;
        true
    }
    /// Splits the upper and lower edge of `up` where they cross. True when the regions were
    /// changed so much that a walk over them has been done already.
    fn check_intersect(&mut self, mut up: usize) -> Option<bool> {
        let mut lo = self.below(up);
        let (e_up, e_lo) = (self.up(up), self.up(lo));
        let (org_up, org_lo) = (self.mesh.org(e_up), self.mesh.org(e_lo));
        let (dst_up, dst_lo) = (self.mesh.dst(e_up), self.mesh.dst(e_lo));
        if org_up == org_lo {
            return Some(false);
        }
        let (at_org_up, at_org_lo) = (self.at(org_up), self.at(org_lo));
        let (at_dst_up, at_dst_lo) = (self.at(dst_up), self.at(dst_lo));
        if at_org_up[1].min(at_dst_up[1]) > at_org_lo[1].max(at_dst_lo[1]) {
            return Some(false);
        }
        let up_first = leq(at_org_up, at_org_lo);
        if up_first && edge_sign(at_dst_lo, at_org_up, at_org_lo) > 0.0
            || !up_first && edge_sign(at_dst_up, at_org_lo, at_org_up) < 0.0
        {
            return Some(false);
        }
        let event = self.at(self.event);
        let mut at = intersection([at_dst_up, at_org_up], [at_dst_lo, at_org_lo]);
        // Rounding may put it left of the event or right of both edges.
        if leq(at, event) {
            at = event;
        }
        let first_org = if up_first { at_org_up } else { at_org_lo };
        if leq(first_org, at) {
            at = first_org;
        }
        if at == at_org_up || at == at_org_lo {
            self.check_right_splice(up);
            return Some(false);
        }
        let up_wrong = edge_sign(at_dst_up, event, at) >= 0.0;
        let lo_wrong = edge_sign(at_dst_lo, event, at) <= 0.0;
        if at_dst_up != event && up_wrong || at_dst_lo != event && lo_wrong {
            // An edge would pass the event on its other side: it has to go through the event.
            if dst_lo == self.event {
                self.mesh.split_edge(e_up ^ 1);
                self.mesh.splice(e_lo ^ 1, e_up);
                up = self.top_left_region(up);
                let e_up = self.up(self.below(up));
                self.finish_left_regions(self.below(up), lo);
                self.add_right_edges(up, self.mesh.oprev(e_up), e_up, Some(e_up), true)?;
                return Some(true);
            }
            if dst_up == self.event {
                self.mesh.split_edge(e_lo ^ 1);
                self.mesh.splice(self.mesh.lnext(e_up), self.mesh.oprev(e_lo));
                lo = up;
                up = self.top_right_region(up);
                let e = self.mesh.rprev(self.up(self.below(up)));
                self.regions[lo].up = self.mesh.oprev(e_lo);
                let e_lo = self.finish_left_regions(lo, NO_REGION);
                self.add_right_edges(up, self.mesh.onext(e_lo), self.mesh.rprev(e_up), Some(e), true)?;
                return Some(true);
            }
            if up_wrong {
                self.mark_dirty([self.above(up), up]);
                self.mesh.split_edge(e_up ^ 1);
                let v = self.mesh.org(e_up);
                self.mesh.verts[v].at = event;
            }
            if lo_wrong {
                self.mark_dirty([up, lo]);
                self.mesh.split_edge(e_lo ^ 1);
                let v = self.mesh.org(e_lo);
                self.mesh.verts[v].at = event;
            }
            return Some(false);
        }
        self.mesh.split_edge(e_up ^ 1);
        self.mesh.split_edge(e_lo ^ 1);
        self.mesh.splice(self.mesh.oprev(e_lo), e_up);
        let v = self.mesh.org(e_up);
        self.mesh.verts[v].at = at;
        self.mesh.verts[v].pq_handle = self.queue.insert(&self.mesh.verts, v)?;
        self.mark_dirty([self.above(up), up]);
        self.regions[lo].dirty = true;
        Some(false)
    }

    /// Looks at each region whose edges changed, from `up` down, till all is in order again.
    fn walk_dirty_regions(&mut self, mut up: usize) -> Option<()> {
        let mut lo = self.below(up);
        loop {
            while self.regions[lo].dirty {
                up = lo;
                lo = self.below(lo);
            }
            if !self.regions[up].dirty {
                lo = up;
                up = self.above(up);
                if up == NO_REGION || !self.regions[up].dirty {
                    return Some(());
                }
            }
            self.regions[up].dirty = false;
            let (mut e_up, mut e_lo) = (self.up(up), self.up(lo));
            if self.mesh.dst(e_up) != self.mesh.dst(e_lo) && self.check_left_splice(up) {
                if self.regions[lo].fix_upper {
                    self.delete_region(lo);
                    self.mesh.delete(e_lo);
                    lo = self.below(up);
                    e_lo = self.up(lo);
                } else if self.regions[up].fix_upper {
                    self.delete_region(up);
                    self.mesh.delete(e_up);
                    up = self.above(lo);
                    e_up = self.up(up);
                }
            }
            if self.mesh.org(e_up) != self.mesh.org(e_lo) {
                let (dst_up, dst_lo) = (self.mesh.dst(e_up), self.mesh.dst(e_lo));
                if dst_up != dst_lo
                    && !self.regions[up].fix_upper
                    && !self.regions[lo].fix_upper
                    && (dst_up == self.event || dst_lo == self.event)
                {
                    if self.check_intersect(up)? {
                        return Some(());
                    }
                } else {
                    self.check_right_splice(up);
                }
            }
            if self.mesh.org(e_up) == self.mesh.org(e_lo) && self.mesh.dst(e_up) == self.mesh.dst(e_lo) {
                self.mesh.add_winding(e_lo, e_up);
                self.delete_region(up);
                self.mesh.delete(e_up);
                up = self.above(lo);
            }
        }
    }

    /// The event has edges to the left only: joins it to a vertex further right.
    fn connect_right_vertex(&mut self, mut up: usize, mut bottom_left: usize) -> Option<()> {
        let mut top_left = self.mesh.onext(bottom_left);
        let lo = self.below(up);
        let (e_up, e_lo) = (self.up(up), self.up(lo));
        if self.mesh.dst(e_up) != self.mesh.dst(e_lo) {
            self.check_intersect(up)?;
        }
        let event = self.at(self.event);
        let mut degenerate = false;
        if self.mesh.org_at(e_up) == event {
            self.mesh.splice(self.mesh.oprev(top_left), e_up);
            up = self.top_left_region(up);
            top_left = self.up(self.below(up));
            self.finish_left_regions(self.below(up), lo);
            degenerate = true;
        }
        if self.mesh.org_at(e_lo) == event {
            self.mesh.splice(bottom_left, self.mesh.oprev(e_lo));
            bottom_left = self.finish_left_regions(lo, NO_REGION);
            degenerate = true;
        }
        if degenerate {
            return self.add_right_edges(up, self.mesh.onext(bottom_left), top_left, Some(top_left), true);
        }
        let lo_first = leq(self.mesh.org_at(e_lo), self.mesh.org_at(e_up));
        let to = if lo_first { self.mesh.oprev(e_lo) } else { e_up };
        let new = self.mesh.connect(self.mesh.lprev(bottom_left), to);
        let next = self.mesh.onext(new);
        self.add_right_edges(up, new, next, Some(next), false)?;
        let r = self.mesh.edges[new ^ 1].region;
        self.regions[r].fix_upper = true;
        self.walk_dirty_regions(up)
    }
    /// The event lies on an edge.
    fn connect_left_degenerate(&mut self, up: usize, v: usize) -> Option<()> {
        let e = self.up(up);
        let v_edge = self.mesh.verts[v].edge;
        // Not at an end of it: vertices in one place are one event.
        self.mesh.split_edge(e ^ 1);
        if self.regions[up].fix_upper {
            self.mesh.delete(self.mesh.onext(e));
            self.regions[up].fix_upper = false;
        }
        self.mesh.splice(v_edge, e);
        self.sweep_event(v)
    }
    /// The event has edges to the right only.
    fn connect_left_vertex(&mut self, v: usize) -> Option<()> {
        let v_edge = self.mesh.verts[v].edge;
        // From the lowest region up.
        let mut up = self.above(NO_REGION);
        while always(up != NO_REGION) && !self.edge_leq(v_edge ^ 1, self.up(up)) {
            up = self.above(up);
        }
        let lo = self.below(up);
        // Every vertex is between the edges that new() put round all.
        if never(up == NO_REGION || lo == NO_REGION) {
            return Some(());
        }
        let (e_up, e_lo) = (self.up(up), self.up(lo));
        if edge_sign(self.mesh.dst_at(e_up), self.at(v), self.mesh.org_at(e_up)) == 0.0 {
            return self.connect_left_degenerate(up, v);
        }
        let r = if leq(self.mesh.dst_at(e_lo), self.mesh.dst_at(e_up)) { up } else { lo };
        if !self.regions[up].inside && !self.regions[r].fix_upper {
            return self.add_right_edges(up, v_edge, v_edge, None, true);
        }
        let new = if r == up {
            self.mesh.connect(v_edge ^ 1, self.mesh.lnext(e_up))
        } else {
            self.mesh.connect(self.mesh.rprev(e_lo) ^ 1, v_edge) ^ 1
        };
        if self.regions[r].fix_upper {
            self.fix_upper_edge(r, new);
        } else {
            let r = self.add_region_below(up, new);
            self.set_winding(r, self.regions[self.above(r)].winding + self.mesh.edges[new].winding);
        }
        self.sweep_event(v)
    }
    fn sweep_event(&mut self, v: usize) -> Option<()> {
        self.event = v;
        let start = self.mesh.verts[v].edge;
        let mut e = start;
        while self.mesh.edges[e].region == NO_REGION {
            e = self.mesh.onext(e);
            if e == start {
                return self.connect_left_vertex(v);
            }
        }
        let up = self.top_left_region(self.mesh.edges[e].region);
        let r = self.below(up);
        let top_left = self.up(r);
        let bottom_left = self.finish_left_regions(r, NO_REGION);
        let next = self.mesh.onext(bottom_left);
        if next == top_left {
            self.connect_right_vertex(up, bottom_left)
        } else {
            self.add_right_edges(up, next, top_left, Some(top_left), true)
        }
    }

    fn remove_degenerate_edges(&mut self) {
        let m = &mut self.mesh;
        let mut e = m.edges[0].next;
        while e != 0 {
            let mut next = m.edges[e].next;
            let mut lnext = m.lnext(e);
            // The outline has three points or more, and a loop of two is gone at once.
            if m.org_at(e) == m.dst_at(e) && always(m.lnext(lnext) != e) {
                m.splice(lnext, e);
                m.delete(e);
                e = lnext;
                lnext = m.lnext(e);
            }
            if m.lnext(lnext) == e {
                m.delete(lnext); // the one before `e`, so not `next`
                if e & !1 == next & !1 {
                    next = m.edges[next].next;
                }
                m.delete(e);
            }
            e = next;
        }
    }
    /// Cuts the polygon into regions and finds which of them are inside.
    fn compute_interior(&mut self) -> Option<()> {
        while let Some(v) = self.queue.extract_min(&self.mesh.verts) {
            while let Some((same, _)) = self.queue.min(&self.mesh.verts).filter(|(o, _)| self.at(*o) == self.at(v)) {
                self.queue.extract_min(&self.mesh.verts);
                self.mesh.splice(self.mesh.verts[v].edge, self.mesh.verts[same].edge);
            }
            self.sweep_event(v)?;
        }
        for f in self.mesh.face_list() {
            let e = self.mesh.faces[f].edge;
            if self.mesh.lnext(self.mesh.lnext(e)) == e {
                self.mesh.add_winding(self.mesh.onext(e), e);
                self.mesh.delete(e);
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verts(at: &[f32]) -> Vec<Vertex> {
        let mut mesh = Mesh::default();
        for _ in 0..at.len().div_ceil(2) {
            mesh.make_edge();
        }
        let mut verts: Vec<Vertex> = mesh.verts.drain(1..).take(at.len()).collect();
        verts.iter_mut().zip(at).for_each(|(v, x)| v.at = [*x, 0.0]);
        verts
    }
    #[test]
    fn numbers_without_an_answer_give_one_that_is_finite() {
        assert_eq!(crossing(&mut [[0.0, 0.0], [1.0, 0.0], [3.0, 0.0], [4.0, 0.0]]), 2.0);
        assert_eq!(angle([1.0, 1.0], [1.0, 1.0], [2.0, 1.0]), std::f32::consts::FRAC_PI_2);
        assert_eq!(normal(&[[1.0; 3]; 4]), [0.0, 0.0, 1.0]);
    }
    #[test]
    fn an_edge_is_not_spliced_to_itself() {
        let mut mesh = Mesh::default();
        let e = mesh.make_edge();
        mesh.splice(e, e);
        assert_eq!((mesh.onext(e), mesh.lnext(e)), (e, e ^ 1));
    }
    #[test]
    fn the_queue_stays_in_order_and_gets_full() {
        // As a heap: 0 over 10 and 1, 10 over 11 and 12, 1 over 2.
        let mut v = verts(&[0.0, 10.0, 1.0, 11.0, 12.0, 2.0, 3.0]);
        let mut q = Queue::new(&mut v, vec![]);
        let handles: Vec<i32> = (0..7).map(|i| q.insert(&v, i).unwrap()).collect();
        q.delete(&v, handles[3]); // the last, 3, takes the place under 10
        let order: Vec<usize> = std::iter::from_fn(|| q.extract_min(&v)).collect();
        assert_eq!(order, [0, 2, 5, 6, 1, 4]);
        let room = (0..1000).take_while(|_| q.insert(&v, 0).is_some()).count();
        assert_eq!(room, Queue::ROOM_FOR_CROSSINGS / 2);
    }
}
