//! The roof whose every face is a plane that rises at 45 degrees from its edge of the outline.
//!
//! Every edge of the outline moves inwards at speed 1, and the roof is as high as the time when this
//! front passes. The front is followed from event to event: an edge that shrinks to nothing, or an
//! inward (reflex) corner that runs into another edge and cuts the front in two. A vertex of the front
//! never changes once it is made. An event takes the ones it is about away and makes new ones, so an
//! event in the queue is good for as long as the vertices it names are there and still neighbours.
//! (Aichholzer, Alberts, Aurenhammer and Gaertner 1995; Felkel and Obdrzalek 1998.)

use super::roof::{positive, Contours, RoofMesh};
use crate::geom::{Solid, Vec2};
use crate::heap::Heap;
use manifold_rust::linalg::{cross2, dot2, length_2, normalize2};
use std::collections::{HashMap, HashSet};

/// An edge of the outline as it moves: at time t it is n.x = c + t, going along d.
struct Side {
    n: Vec2,
    d: Vec2,
    c: f64,
}
struct Vert {
    prev: usize,
    next: usize,
    /// The sides that arrive and leave here.
    into: usize,
    out: usize,
    /// Where and when it was made, and how it moves.
    p0: Vec2,
    t0: f64,
    speed: Vec2,
    /// The node of the roof it came from.
    born: usize,
    alive: bool,
    reflex: bool,
    /// Its two edges lie on each other.
    fold: bool,
    stamp: u32,
    /// The time of its first split.
    best: f64,
}
enum What {
    /// The edge between two vertices has shrunk to nothing.
    Edge { u: usize, v: usize },
    /// A vertex meets the edge from x to y.
    Split { r: usize, x: usize, y: usize, stamp: u32 },
}
struct Event {
    t: f64,
    what: What,
}
impl Event {
    /// Of events at one time, edges come first.
    fn is_after(&self, o: &Event) -> bool {
        if self.t != o.t {
            return self.t > o.t;
        }
        matches!((&self.what, &o.what), (What::Split { .. }, What::Edge { .. }))
    }
}
/// An edge of the front at a point where vertices meet.
struct Spoke {
    angle: f64,
    leaving: bool,
    side: usize,
    /// The vertex at the other end.
    far: usize,
}

/// 2^-21 of the outline's size.
const EPS: f64 = 256.0;
const LOST: &str = "straight skeleton did not converge";

type Segments = Vec<(usize, usize)>;

pub(super) struct StraightSkeleton {
    mesh: RoofMesh,
    sides: Vec<Side>,
    verts: Vec<Vert>,
    reflex: Vec<usize>,
    /// How many of `reflex` are not alive.
    dead: usize,
    /// For each side, the boundary of its face.
    faces: Vec<Segments>,
    /// The outline.
    floor: Vec<Vec<usize>>,
    queue: Heap<Event>,
    now: f64,
    /// The places and heights of the roof.
    nodes: Vec<(Vec2, f64)>,
}

impl StraightSkeleton {
    pub fn new(contours: &Contours, to_world: f64) -> Self {
        let mut s = StraightSkeleton {
            mesh: RoofMesh::new(to_world),
            sides: vec![],
            verts: vec![],
            reflex: vec![],
            dead: 0,
            faces: vec![],
            floor: vec![],
            queue: Heap::new(Event::is_after),
            now: 0.0,
            nodes: vec![],
        };
        for c in contours {
            let (first, m) = (s.sides.len(), c.len());
            let mut corners = vec![];
            for (i, &a) in c.iter().enumerate() {
                let d = normalize2(c[(i + 1) % m] - a);
                let n = Vec2::new(-d.y, d.x);
                s.sides.push(Side { n, d, c: dot2(n, a) });
                corners.push(s.node(a, 0.0));
            }
            s.faces.resize_with(s.sides.len(), Vec::new);
            let (before, after) = (|i: usize| first + (i + m - 1) % m, |i: usize| first + (i + 1) % m);
            for i in 0..m {
                s.add_segment(first + i, corners[i], corners[(i + 1) % m]);
                s.make_vertex(before(i), first + i, c[i], corners[i]);
            }
            for i in 0..m {
                s.link(before(i), first + i, after(i));
            }
            s.floor.push(corners);
        }
        s
    }

    pub fn build(mut self) -> Result<Solid, &'static str> {
        // What doubles back in the outline goes before anything moves.
        self.settle((0..self.verts.len()).filter(|v| self.verts[*v].fold).collect());
        for v in 0..self.verts.len() {
            if self.verts[v].alive {
                self.schedule_edge(v);
                if self.verts[v].reflex {
                    self.reflex.push(v);
                    self.recompute(v);
                }
            }
        }
        let mut budget = 64 * self.verts.len() + 1024;
        while let Some(e) = self.queue.pop() {
            if !self.is_valid(&e) {
                continue;
            }
            budget -= 1;
            if budget == 0 {
                return Err(LOST);
            }
            self.now = self.now.max(e.t);
            match e.what {
                What::Edge { u, v } => self.edge_event(u, v),
                What::Split { r, x, .. } => self.split_event(r, x),
            }
        }
        if self.verts.iter().any(|v| v.alive) {
            return Err(LOST);
        }
        let vertex = self.merge_nodes();
        let cleaned = |loops: &[Vec<usize>], split| {
            let mut out = vec![];
            for l in loops {
                clean_loop(l.iter().map(|i| vertex[*i]).collect(), &mut out, split);
            }
            out
        };
        for segments in &self.faces {
            self.mesh.fill(&cleaned(&self.face_loops(segments), true), true);
        }
        // A hole joined to the outline at a corner stays joined: apart, but touching, it would be filled in.
        self.mesh.fill(&cleaned(&self.floor, false), false);
        Ok(self.mesh.build())
    }

    /// The vertex of the mesh for each node: that of the highest one close by. Events a hair apart
    /// leave knots of nodes.
    fn merge_nodes(&mut self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.nodes.len()).collect();
        order.sort_by(|x, y| self.nodes[*y].1.total_cmp(&self.nodes[*x].1));
        let mut vertex = vec![0; self.nodes.len()];
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for i in order {
            let (p, z) = self.nodes[i];
            let (cx, cy) = ((p.x / EPS).floor() as i64, (p.y / EPS).floor() as i64);
            let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
            let mut near = around.filter_map(|c| cells.get(&c)).flatten().copied();
            let is_close =
                |v: &usize| length_2(self.mesh.position(*v) - p) <= EPS && (self.mesh.height(*v) - z).abs() <= EPS;
            let found = near.find(is_close);
            vertex[i] = found.unwrap_or_else(|| {
                let v = self.mesh.add_vertex(p, z);
                cells.entry((cx, cy)).or_default().push(v);
                v
            });
        }
        vertex
    }

    // --- the front ---

    fn pos_at(&self, v: usize, t: f64) -> Vec2 {
        self.verts[v].p0 + self.verts[v].speed * (t - self.verts[v].t0)
    }
    fn pos(&self, v: usize) -> Vec2 {
        self.pos_at(v, self.now)
    }
    fn node(&mut self, p: Vec2, z: f64) -> usize {
        self.nodes.push((p, z));
        self.nodes.len() - 1
    }
    /// A node where a vertex is now.
    fn node_at(&mut self, v: usize) -> usize {
        self.node(self.pos(v), self.now)
    }
    fn place(&self, node: usize) -> Vec2 {
        self.nodes[node].0
    }
    fn add_segment(&mut self, side: usize, from: usize, to: usize) {
        self.faces[side].push((from, to));
    }
    fn make_vertex(&mut self, into: usize, out: usize, p: Vec2, born: usize) -> usize {
        let (a, b) = (&self.sides[into], &self.sides[out]);
        let cosine = dot2(a.n, b.n);
        let fold = cosine < -1.0 + 1e-12;
        let (mut p0, mut speed, mut reflex) = (p, Vec2::new(0.0, 0.0), false);
        if !fold {
            speed = (a.n + b.n) / (1.0 + cosine);
            reflex = cross2(a.d, b.d) < -1e-12;
            let det = cross2(a.n, b.n);
            if det.abs() > 1e-6 {
                // Where the sides cross, which is better than the event's own point.
                let (ca, cb) = (a.c + self.now, b.c + self.now);
                let meet = Vec2::new((ca * b.n.y - cb * a.n.y) / det, (a.n.x * cb - b.n.x * ca) / det);
                if length_2(meet - p) <= 16.0 * EPS {
                    p0 = meet;
                }
            }
        }
        let (t0, best) = (self.now, f64::INFINITY);
        self.verts.push(Vert {
            prev: 0,
            next: 0,
            into,
            out,
            p0,
            t0,
            speed,
            born,
            alive: true,
            reflex,
            fold,
            stamp: 0,
            best,
        });
        self.verts.len() - 1
    }
    fn link(&mut self, a: usize, z: usize, b: usize) {
        self.verts[a].next = z;
        self.verts[z].prev = a;
        self.verts[z].next = b;
        self.verts[b].prev = z;
    }
    /// The vertex ends at a node. Its way there is a boundary of the faces on both sides.
    fn kill(&mut self, v: usize, at: usize) {
        let x = &mut self.verts[v];
        x.alive = false;
        self.dead += usize::from(x.reflex);
        let (into, out, born) = (x.into, x.out, x.born);
        self.add_segment(into, born, at);
        self.add_segment(out, at, born);
    }

    // --- events ---

    fn is_edge(&self, a: usize, b: usize) -> bool {
        self.verts[a].alive && self.verts[b].alive && self.verts[a].next == b
    }
    fn is_valid(&mut self, e: &Event) -> bool {
        match e.what {
            What::Edge { u, v } => self.is_edge(u, v),
            What::Split { r, x, y, stamp } => {
                if !self.verts[r].alive || self.verts[r].stamp != stamp {
                    return false;
                }
                if !self.is_edge(x, y) {
                    self.recompute(r); // its edge is gone
                    return false;
                }
                true
            }
        }
    }
    fn schedule_edge(&mut self, u: usize) {
        let v = self.verts[u].next;
        let d = self.sides[self.verts[u].out].d;
        let s = dot2(d, self.pos(v) - self.pos(u));
        let rate = dot2(d, self.verts[v].speed - self.verts[u].speed);
        if s <= EPS {
            self.queue.push(Event { t: self.now, what: What::Edge { u, v } });
        } else if rate < 0.0 {
            self.queue.push(Event { t: self.now + s / -rate, what: What::Edge { u, v } });
        }
    }
    /// When `r` meets the edge that leaves `x`.
    fn split_time(&self, r: usize, x: usize) -> Option<f64> {
        let y = self.verts[x].next;
        if r == x || r == y {
            return None;
        }
        let side = &self.sides[self.verts[x].out];
        let dist = dot2(side.n, self.pos(r)) - (side.c + self.now);
        let rate = dot2(side.n, self.verts[r].speed) - 1.0;
        if dist < -EPS || rate >= -1e-12 {
            return None;
        }
        let t = self.now + dist.max(0.0) / -rate;
        let (px, hit) = (self.pos_at(x, t), self.pos_at(r, t));
        let (len, along) = (dot2(side.d, self.pos_at(y, t) - px), dot2(side.d, hit - px));
        if len < -EPS || along < -EPS || along > len + EPS {
            return None;
        }
        // At an end of the edge it meets the vertex there, which can be no more than a touch.
        if (along < EPS && !self.overlaps(r, x)) || (along > len - EPS && !self.overlaps(r, y)) {
            return None;
        }
        Some(t)
    }
    /// Whether the insides of the front at two vertices, seen from one point, overlap or share a side.
    fn overlaps(&self, a: usize, b: usize) -> bool {
        const SLACK: f64 = 1e-9;
        let angle = |u: Vec2, v: Vec2| positive(cross2(u, v).atan2(dot2(u, v)));
        let (a, b) = (&self.verts[a], &self.verts[b]);
        let (a_out, b_out) = (self.sides[a.out].d, self.sides[b.out].d);
        let a_span = angle(a_out, -self.sides[a.into].d);
        let b_span = angle(b_out, -self.sides[b.into].d);
        angle(a_out, b_out) < a_span + SLACK || angle(b_out, a_out) < b_span + SLACK
    }
    fn offer(&mut self, r: usize, x: usize, t: f64) {
        let y = self.verts[x].next;
        let v = &mut self.verts[r];
        if t < v.best {
            v.best = t;
            v.stamp += 1;
            self.queue.push(Event { t, what: What::Split { r, x, y, stamp: v.stamp } });
        }
    }
    /// Finds the first edge that `r` meets.
    fn recompute(&mut self, r: usize) {
        self.verts[r].best = f64::INFINITY;
        let mut first: Option<(f64, usize)> = None;
        for x in (0..self.verts.len()).filter(|x| self.verts[*x].alive) {
            if let Some(t) = self.split_time(r, x) {
                if t < first.map_or(f64::INFINITY, |(t, _)| t) {
                    first = Some((t, x));
                }
            }
        }
        match first {
            Some((t, x)) => self.offer(r, x, t),
            None => self.verts[r].stamp += 1,
        }
    }
    fn edge_event(&mut self, u: usize, v: usize) {
        let at = self.node((self.pos(u) + self.pos(v)) * 0.5, self.now);
        let (a, b) = (self.verts[u].prev, self.verts[v].next);
        self.kill(u, at);
        self.kill(v, at);
        if a == v {
            return; // a loop of two
        }
        let z = self.make_vertex(self.verts[u].into, self.verts[v].out, self.place(at), at);
        self.link(a, z, b);
        self.settle(vec![z]);
    }
    fn split_event(&mut self, v: usize, x: usize) {
        let y = self.verts[x].next;
        let p = self.pos(v);
        if length_2(p - self.pos(x)) <= EPS || length_2(p - self.pos(y)) <= EPS {
            return self.vertex_event(p);
        }
        let at = self.node_at(v);
        let (a, b, side) = (self.verts[v].prev, self.verts[v].next, self.verts[x].out);
        self.kill(v, at);
        let v1 = self.make_vertex(self.verts[v].into, side, p, at);
        let v2 = self.make_vertex(side, self.verts[v].out, p, at);
        self.link(a, v1, y);
        self.link(x, v2, b);
        self.settle(vec![v1, v2]);
    }
    /// Vertices meet in one point. Going round it, each edge that leaves is joined to the next one that
    /// arrives, so that the insides between them no longer overlap.
    fn vertex_event(&mut self, p: Vec2) {
        let is_here = |q: &usize| self.verts[*q].alive && length_2(self.pos(*q) - p) <= EPS;
        let meet: Vec<usize> = (0..self.verts.len()).filter(is_here).collect();
        let mut spokes = vec![];
        for q in &meet {
            let v = &self.verts[*q];
            let (into, out) = (-self.sides[v.into].d, self.sides[v.out].d);
            if !meet.contains(&v.next) {
                spokes.push(Spoke { angle: out.y.atan2(out.x), leaving: true, side: v.out, far: v.next });
            }
            if !meet.contains(&v.prev) {
                spokes.push(Spoke { angle: into.y.atan2(into.x), leaving: false, side: v.into, far: v.prev });
            }
        }
        let at = self.node(p, self.now);
        meet.iter().for_each(|q| self.kill(*q, at));
        spokes.sort_by(|a, b| a.angle.total_cmp(&b.angle));
        // Of two on one ray the leaving one goes first: they are joined, and fold away.
        for i in 1..spokes.len() {
            let (a, b) = (&spokes[i - 1], &spokes[i]);
            if !a.leaving && b.leaving && b.angle - a.angle <= 1e-9 {
                spokes.swap(i - 1, i);
            }
        }
        // Matched like brackets, twice round so that a pair can go past the start.
        let (mut open, mut fresh): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        let mut used = vec![false; spokes.len()];
        for k in 0..2 * spokes.len() {
            let i = k % spokes.len();
            if used[i] {
                continue;
            }
            if spokes[i].leaving {
                open.push(i);
            } else if let Some(o) = open.pop() {
                (used[o], used[i]) = (true, true);
                let z = self.make_vertex(spokes[i].side, spokes[o].side, p, at);
                self.link(spokes[i].far, z, spokes[o].far);
                fresh.push(z);
            }
        }
        self.settle(fresh);
    }
    /// The two edges at `x` lie on each other. Where they do, they become a ridge.
    fn fold(&mut self, x: usize) -> Option<usize> {
        let Vert { prev: p, next: n, into, out, .. } = self.verts[x];
        let (d, px) = (self.sides[into].d, self.pos(x));
        let (a, b) = (dot2(d, px - self.pos(p)), dot2(d, px - self.pos(n)));
        let at = self.node(px, self.now);
        let both = (a - b).abs() <= EPS;
        // Whichever is nearer ends the ridge.
        let end = self.node_at(if !both && a > b { n } else { p });
        self.kill(x, at);
        let (before, after) = (self.verts[p].prev, self.verts[n].next);
        let (from, to, sides) = if both {
            self.kill(p, end);
            self.kill(n, end);
            (before, after, (self.verts[p].into, self.verts[n].out))
        } else if a > b {
            self.kill(n, end);
            (p, after, (into, self.verts[n].out))
        } else {
            self.kill(p, end);
            (before, n, (self.verts[p].into, out))
        };
        self.add_segment(into, at, end);
        self.add_segment(out, end, at);
        if both && before == n {
            return None; // the loop was these three
        }
        let y = self.make_vertex(sides.0, sides.1, self.place(end), end);
        self.link(from, y, to);
        Some(y)
    }
    /// Takes away what the new vertices leave without area, then queues the events of the rest.
    fn settle(&mut self, mut work: Vec<usize>) {
        let mut fresh = vec![];
        while let Some(z) = work.pop() {
            if !self.verts[z].alive {
                continue;
            }
            let o = self.verts[z].next;
            if o == z {
                let at = self.node_at(z);
                self.kill(z, at);
            } else if self.verts[o].next == z {
                let (z_at, o_at) = (self.node_at(z), self.node_at(o));
                self.kill(z, z_at);
                self.kill(o, o_at);
                self.add_segment(self.verts[z].out, o_at, z_at);
                self.add_segment(self.verts[o].out, z_at, o_at);
            } else if self.verts[z].fold {
                work.extend(self.fold(z));
            } else {
                fresh.push(z);
            }
        }
        fresh.retain(|z| self.verts[*z].alive);
        let mut edges: Vec<usize> = fresh.iter().flat_map(|z| [self.verts[*z].prev, *z]).collect();
        edges.sort_unstable();
        edges.dedup();
        if self.reflex.len() > 64 && self.dead * 2 > self.reflex.len() {
            self.reflex.retain(|r| self.verts[*r].alive);
            self.dead = 0;
        }
        for x in edges {
            self.schedule_edge(x);
            for i in 0..self.reflex.len() {
                let r = self.reflex[i];
                if self.verts[r].alive {
                    if let Some(t) = self.split_time(r, x) {
                        self.offer(r, x, t);
                    }
                }
            }
        }
        for z in fresh {
            if self.verts[z].reflex {
                self.reflex.push(z);
                self.recompute(z);
            }
        }
    }

    /// The boundary of a face as loops. Where it touches itself the walk turns as sharply clockwise as
    /// it can.
    fn face_loops(&self, segments: &Segments) -> Vec<Vec<usize>> {
        let mut from: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, (a, _)) in segments.iter().enumerate() {
            from.entry(*a).or_default().push(i);
        }
        let mut used = HashSet::new();
        let mut loops = vec![];
        for s in 0..segments.len() {
            if used.contains(&s) {
                continue;
            }
            let mut l = vec![];
            let mut current = Some(s);
            while let Some(i) = current {
                let (start, at) = segments[i];
                used.insert(i);
                l.push(start);
                if at == segments[s].0 {
                    break;
                }
                let back = self.place(start) - self.place(at);
                let mut sharpest = f64::INFINITY;
                current = None;
                for &j in from.get(&at).into_iter().flatten().filter(|j| !used.contains(j)) {
                    let out = self.place(segments[j].1) - self.place(at);
                    let turn = -cross2(back, out).atan2(dot2(back, out));
                    let turn = if turn <= 0.0 { turn + 2.0 * std::f64::consts::PI } else { turn };
                    if turn < sharpest {
                        (sharpest, current) = (turn, Some(j));
                    }
                }
            }
            loops.push(l);
        }
        loops
    }
}

/// What is left of a loop once vertices were merged: repeats and spikes go, and where it touches itself
/// it is split.
fn clean_loop(l: Vec<usize>, out: &mut Vec<Vec<usize>>, split: bool) {
    let mut kept: Vec<usize> = vec![];
    for v in l {
        if kept.last() == Some(&v) {
            continue;
        }
        if kept.len() >= 2 && kept[kept.len() - 2] == v {
            kept.pop();
            continue;
        }
        kept.push(v);
    }
    // The same where its end meets its start.
    while kept.len() >= 2 {
        let n = kept.len();
        if kept[0] == kept[n - 1] || (n >= 3 && kept[n - 2] == kept[0]) {
            kept.pop();
        } else if n >= 3 && kept[1] == kept[n - 1] {
            kept.remove(0);
        } else {
            break;
        }
    }
    if kept.len() < 3 {
        return;
    }
    let mut seen = HashMap::new();
    for (i, v) in kept.iter().enumerate().filter(|_| split) {
        if let Some(first) = seen.insert(*v, i) {
            let inner = kept[first..i].to_vec();
            let rest = [&kept[..first], &kept[i..]].concat();
            clean_loop(inner, out, split);
            clean_loop(rest, out, split);
            return;
        }
    }
    out.push(kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loops_lose_what_encloses_nothing() {
        let clean = |l: &[usize]| {
            let mut out = vec![];
            clean_loop(l.to_vec(), &mut out, true);
            out
        };
        assert_eq!(clean(&[0, 1, 2, 2, 0]), [[0, 1, 2]]);
        assert_eq!(clean(&[0, 1, 2, 3, 1]), [[1, 2, 3]]);
        assert_eq!(clean(&[0, 1, 2, 1]), [[0; 3]; 0]);
        // Two triangles that touch.
        assert_eq!(clean(&[0, 1, 2, 0, 3, 4]), [[0, 1, 2], [0, 3, 4]]);
    }
    #[test]
    fn an_outline_that_doubles_back_is_folded_first() {
        let outline = |p: &[(f64, f64)]| vec![p.iter().map(|&(x, y)| Vec2::new(x, y) * 65536.0).collect()];
        let square = [(0., 0.), (4., 0.), (4., 4.), (0., 4.)];
        let spike = [(0., 0.), (4., 0.), (4., 4.), (2., 4.), (2., 6.), (2., 4.), (0., 4.)];
        let roof = |p: &[(f64, f64)]| StraightSkeleton::new(&outline(p), 1.0 / 65536.0).build().unwrap().volume();
        assert!((roof(&square) - 32.0 / 3.0).abs() < 1e-9);
        assert!((roof(&spike) - 32.0 / 3.0).abs() < 1e-9);
        assert_eq!(roof(&[(0., 0.), (4., 0.)]), 0.0);
    }
}
