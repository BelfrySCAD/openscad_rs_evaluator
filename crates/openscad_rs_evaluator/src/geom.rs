//! Solids and flat shapes: a thin layer over manifold-rust and clipper2-rust that keeps what the
//! C++ Manifold library does and the Rust one does not. A `Solid` is cheap to copy and builds its
//! mesh when first read, so a chain of unions is one n-ary union. A `Section` keeps the contours it
//! is given.

use clipper2_rust as c2;
use manifold_rust::csg_tree::{CsgLeafNode, CsgNode as LazyNode};
pub use manifold_rust::linalg::{cross, dot, length, mat3x4_to_mat4, mat4_to_mat3x4, Mat2x3, Mat3x4, Vec2, Vec3};
use manifold_rust::linalg::length_2;
use manifold_rust::manifold::Manifold;
use manifold_rust::properties::Property;
pub use manifold_rust::types::{Error as MeshError, MeshGL, MeshGL64, OpType, Polygons, Rect, SimplePolygon};
pub use manifold_rust::types::Box as Box3;
use std::sync::{Arc, Mutex, OnceLock};

pub const NO_TURN: Mat3x4 = Mat3x4 {
    x: Vec3::new(1.0, 0.0, 0.0),
    y: Vec3::new(0.0, 1.0, 0.0),
    z: Vec3::new(0.0, 0.0, 1.0),
    w: Vec3::new(0.0, 0.0, 0.0),
};

/// `a` after `b`.
pub fn compose(a: Mat3x4, b: Mat3x4) -> Mat3x4 {
    mat4_to_mat3x4(mat3x4_to_mat4(a) * mat3x4_to_mat4(b))
}

/// The library measures the box of a mesh before it drops vertices, unused or simplified away. This
/// measures what is left. The mesh's tolerance stays that of the first box.
fn fit_box(m: Manifold) -> Manifold {
    let (points, old) = (&m.as_impl().vert_pos, m.bounding_box());
    let mut fitted = Box3::default();
    points.iter().for_each(|p| fitted.union_point(*p));
    if points.is_empty() || (fitted.min == old.min && fitted.max == old.max) {
        return m;
    }
    let mut mesh = m.as_impl().clone();
    mesh.calculate_bbox();
    Manifold::from_impl(mesh)
}

enum Lazy {
    Op(OpType, Vec<Solid>),
    Moved(Solid, Mat3x4),
}
struct SolidInner {
    lazy: Mutex<Option<Lazy>>,
    mesh: OnceLock<Manifold>,
}

/// Reads as a `Manifold`; the first read builds the mesh.
#[derive(Clone)]
pub struct Solid(Arc<SolidInner>);

impl From<Manifold> for Solid {
    fn from(m: Manifold) -> Self {
        Solid(Arc::new(SolidInner { lazy: Mutex::new(None), mesh: OnceLock::from(m) }))
    }
}
impl Default for Solid {
    fn default() -> Self {
        Manifold::empty().into()
    }
}
impl std::ops::Deref for Solid {
    type Target = Manifold;
    fn deref(&self) -> &Manifold {
        self.0.mesh.get().unwrap_or_else(|| self.build())
    }
}

impl Solid {
    fn lazy(l: Lazy) -> Solid {
        Solid(Arc::new(SolidInner { lazy: Mutex::new(Some(l)), mesh: OnceLock::new() }))
    }
    pub fn from_mesh64(m: &MeshGL64) -> Solid {
        fit_box(Manifold::from_mesh_gl64(m)).into()
    }
    /// For a subtraction, the first less all the others.
    pub fn batch(op: OpType, mut parts: Vec<Solid>) -> Solid {
        match parts.len() {
            0 => Solid::default(),
            1 => parts.pop().unwrap(),
            _ => Solid::lazy(Lazy::Op(op, parts)),
        }
    }
    fn with(self, op: OpType, other: &Solid) -> Solid {
        // A chain of one operation grows one list, as long as nobody else holds the chain.
        let grown = Arc::strong_count(&self.0) == 1
            && match &mut *self.0.lazy.lock().unwrap() {
                Some(Lazy::Op(o, parts)) if *o == op => {
                    parts.push(other.clone());
                    true
                }
                _ => false,
            };
        if grown { self } else { Solid::batch(op, vec![self, other.clone()]) }
    }
    pub fn plus(self, other: &Solid) -> Solid {
        self.with(OpType::Add, other)
    }
    pub fn minus(self, other: &Solid) -> Solid {
        self.with(OpType::Subtract, other)
    }
    pub fn meet(self, other: &Solid) -> Solid {
        self.with(OpType::Intersect, other)
    }
    pub fn transform(&self, m: &Mat3x4) -> Solid {
        let (of, m) = match &*self.0.lazy.lock().unwrap() {
            Some(Lazy::Moved(of, first)) => (of.clone(), compose(*m, *first)),
            _ => (self.clone(), *m),
        };
        // The library gives an empty mesh without an error for this one, which C++ does not.
        if ![m.x, m.y, m.z, m.w].iter().flat_map(|c| [c.x, c.y, c.z]).all(f64::is_finite) {
            return Manifold::make_empty(MeshError::NonFiniteVertex).into();
        }
        Solid::lazy(Lazy::Moved(of, m))
    }

    /// The library keeps the box of the solid from before.
    pub fn simplify(&self, tolerance: f64) -> Solid {
        fit_box(Manifold::simplify(self, tolerance)).into()
    }

    /// Negative for a solid that is inside out. That of `Manifold` has no sign.
    pub fn volume(&self) -> f64 {
        self.as_impl().get_property(Property::Volume)
    }

    fn is_built(&self) -> bool {
        self.0.mesh.get().is_some()
    }
    /// The operands of an n-ary operation, those of a nested one of the same kind among them.
    /// A nested one that somebody else holds stays whole: it is then built only once.
    fn operands(op: OpType, parts: &[Solid], keep: &mut Vec<Solid>, drop: &mut Vec<Solid>) {
        // (where it goes, what it is under)
        let mut todo: Vec<(Solid, bool, OpType)> = vec![];
        for (i, p) in parts.iter().enumerate().rev() {
            let neg = op == OpType::Subtract && i > 0;
            let under = if neg { OpType::Add } else { op };
            todo.push((p.clone(), neg, under));
        }
        while let Some((s, neg, under)) = todo.pop() {
            // Two holders: the list it is in, and `s`.
            if !s.is_built() && Arc::strong_count(&s.0) == 2 {
                if let Some(Lazy::Op(o, kids)) = &*s.0.lazy.lock().unwrap() {
                    if *o == under {
                        for (i, k) in kids.iter().enumerate().rev() {
                            let kid_neg = neg || (under == OpType::Subtract && i > 0);
                            todo.push((k.clone(), kid_neg, if kid_neg { OpType::Add } else { under }));
                        }
                        continue;
                    }
                }
            }
            if neg { &mut *drop } else { &mut *keep }.push(s);
        }
    }

    fn build(&self) -> &Manifold {
        // A stack of its own: a chain of operations may be thousands deep.
        let mut todo = vec![self.clone()];
        while let Some(top) = todo.last().cloned() {
            let lazy = top.0.lazy.lock().unwrap();
            let Some(work) = &*lazy else {
                todo.pop(); // built already
                continue;
            };
            let missing = |s: &Solid| match &*s.0.lazy.lock().unwrap() {
                Some(Lazy::Moved(of, _)) if !of.is_built() => Some(of.clone()),
                Some(Lazy::Op(..)) => Some(s.clone()),
                _ => None,
            };
            let mesh = match work {
                Lazy::Moved(of, m) => match of.is_built() {
                    true => of.0.mesh.get().unwrap().transform(m),
                    false => {
                        todo.push(of.clone());
                        continue;
                    }
                },
                Lazy::Op(op, parts) => {
                    let (mut keep, mut less) = (vec![], vec![]);
                    Self::operands(*op, parts, &mut keep, &mut less);
                    let wait: Vec<Solid> = keep.iter().chain(&less).filter_map(missing).collect();
                    if !wait.is_empty() {
                        todo.extend(wait);
                        continue;
                    }
                    Self::combine(*op, &keep, &less)
                }
            };
            drop(lazy);
            let _ = top.0.mesh.set(mesh);
            // Bound first: what it drops must not run its own drop under the lock.
            let done = top.0.lazy.lock().unwrap().take();
            drop(done);
            todo.pop();
        }
        self.0.mesh.get().unwrap()
    }

    fn combine(op: OpType, keep: &[Solid], less: &[Solid]) -> Manifold {
        // C++ hands an operand's error on; an errored mesh is an empty one with a status.
        let leaf = |s: &Solid| {
            let (of, transform) = match &*s.0.lazy.lock().unwrap() {
                Some(Lazy::Moved(of, m)) => (of.clone(), *m),
                _ => (s.clone(), NO_TURN),
            };
            let mesh = of.0.mesh.get().expect("operands are built first").as_impl().clone();
            LazyNode::leaf_node(CsgLeafNode { p_impl: Arc::new(mesh), transform })
        };
        let node = if less.is_empty() {
            LazyNode::op_n(op, keep.iter().map(leaf).collect())
        } else {
            LazyNode::op_n(OpType::Subtract, keep.iter().chain(less).map(leaf).collect())
        };
        Manifold::from_impl(node.evaluate())
    }
}

/// Clipper2 works on a grid of this many decimals.
const PRECISION: i32 = 8;

/// A flat shape: contours, outer ones counter-clockwise and holes clockwise.
#[derive(Clone, Default, Debug)]
pub struct Section(Arc<Polygons>);

/// How C++ Clipper2 words the error of coordinates that do not fit its grid.
pub const RANGE_ERROR: &str = "Values exceed permitted range";
thread_local! {
    static OUT_OF_RANGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Whether a flat shape on this thread was too large since the last time this was asked. It then
/// became nothing.
pub fn take_range_error() -> bool {
    OUT_OF_RANGE.take()
}

fn to_paths(p: &Polygons) -> c2::PathsD {
    // i64::MAX / 4, on the grid
    let limit = (i64::MAX >> 2) as f64 / 10f64.powi(PRECISION);
    if p.iter().flatten().any(|v| v.x.abs() > limit || v.y.abs() > limit) {
        OUT_OF_RANGE.set(true);
        return c2::PathsD::new();
    }
    p.iter().map(|c| c.iter().map(|p| c2::Point::new(p.x, p.y)).collect()).collect()
}
fn from_paths(p: &c2::PathsD) -> Section {
    Section::raw(p.iter().map(|c| c.iter().map(|p| Vec2::new(p.x, p.y)).collect()).collect())
}
pub fn contour_area(p: &[Vec2]) -> f64 {
    let mut prev = p.last().copied().unwrap_or_default();
    let mut sum = 0.0;
    for &c in p {
        sum += (prev.y + c.y) * (prev.x - c.x);
        prev = c;
    }
    sum * 0.5
}

impl Section {
    /// The contours as they are: no overlap is resolved.
    pub fn raw(p: Polygons) -> Section {
        Section(Arc::new(p))
    }
    /// The contours made clean: overlaps merged, each kind of winding counted by `rule`.
    pub fn new(p: &Polygons, rule: c2::FillRule) -> Section {
        from_paths(&c2::union_subjects_d(&to_paths(p), rule, PRECISION))
    }
    pub fn polygons(&self) -> &Polygons {
        &self.0
    }
    /// A contour with no points counts, as in C++.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn num_vert(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }
    pub fn num_contour(&self) -> usize {
        self.0.len()
    }
    pub fn area(&self) -> f64 {
        self.0.iter().fold(0.0, |a, p| a + contour_area(p))
    }
    pub fn bounds(&self) -> Rect {
        let mut r = Rect::new();
        self.0.iter().flatten().for_each(|p| r.union_point(*p));
        r
    }
    fn combine(&self, kind: c2::ClipType, clips: &c2::PathsD) -> Section {
        from_paths(&c2::boolean_op_d(kind, c2::FillRule::Positive, &to_paths(&self.0), clips, PRECISION))
    }
    pub fn plus(&self, o: &Section) -> Section {
        self.combine(c2::ClipType::Union, &to_paths(&o.0))
    }
    pub fn minus(&self, o: &Section) -> Section {
        self.combine(c2::ClipType::Difference, &to_paths(&o.0))
    }
    pub fn meet(&self, o: &Section) -> Section {
        self.combine(c2::ClipType::Intersection, &to_paths(&o.0))
    }
    /// The union of all.
    pub fn batch(parts: &[Section]) -> Section {
        match parts {
            [] => Section::default(),
            [one] => one.clone(),
            [first, rest @ ..] => first.combine(c2::ClipType::Union, &rest.iter().flat_map(|s| to_paths(&s.0)).collect()),
        }
    }
    /// A mirroring one turns each contour round, so outlines stay counter-clockwise.
    pub fn transform(&self, m: &Mat2x3) -> Section {
        let turn = m.x.x * m.y.y - m.x.y * m.y.x < 0.0;
        let moved = |c: &SimplePolygon| {
            let mut out: SimplePolygon = c.iter().map(|p| *m * Vec3::new(p.x, p.y, 1.0)).collect();
            if turn {
                out.reverse();
            }
            out
        };
        Section::raw(self.0.iter().map(moved).collect())
    }
    pub fn translate(&self, v: Vec2) -> Section {
        self.transform(&Mat2x3::from_cols(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), v))
    }
    fn tree(&self) -> c2::PolyTreeD {
        let mut tree = c2::PolyTreeD::new();
        let none = c2::PathsD::new();
        let paths = to_paths(&self.0);
        c2::boolean_op_tree_d(c2::ClipType::Union, c2::FillRule::Positive, &paths, &none, &mut tree, PRECISION);
        tree
    }
    /// One section for each outline, with its holes.
    pub fn decompose(&self) -> Vec<Section> {
        if self.0.len() < 2 {
            return vec![self.clone()];
        }
        fn outlines(t: &c2::PolyTreeD, node: usize, out: &mut Vec<c2::PathsD>) {
            for &outline in t.nodes[node].children() {
                let mut one = vec![t.nodes[outline].polygon().clone()];
                for &hole in t.nodes[outline].children() {
                    outlines(t, hole, out);
                    one.push(t.nodes[hole].polygon().clone());
                }
                out.push(one);
            }
        }
        let mut out = vec![];
        outlines(&self.tree(), 0, &mut out);
        out.iter().rev().map(from_paths).collect()
    }
    /// Drops slivers and points that lie within `epsilon` of the line past them.
    pub fn simplify(&self, epsilon: f64) -> Section {
        fn flatten(t: &c2::PolyTreeD, node: usize, out: &mut c2::PathsD) {
            for &child in t.nodes[node].children() {
                flatten(t, child, out);
                out.push(t.nodes[child].polygon().clone());
            }
        }
        let mut all = c2::PathsD::new();
        flatten(&self.tree(), 0, &mut all);
        all.retain(|p| {
            let contour: SimplePolygon = p.iter().map(|p| Vec2::new(p.x, p.y)).collect();
            let mut r = Rect::new();
            contour.iter().for_each(|p| r.union_point(*p));
            contour_area(&contour).abs() > r.size().x.max(r.size().y) * epsilon
        });
        from_paths(&c2::simplify_paths(&all, epsilon, true))
    }
    /// `segments`: of a full circle, for round corners; at least 3.
    pub fn offset(&self, delta: f64, join: c2::JoinType, miter_limit: f64, segments: i32) -> Section {
        // A shape of holes alone has nothing to grow. "Clockwise" by more than the grid can explain.
        let grid = 10f64.powi(-PRECISION);
        let hole = |c: &SimplePolygon| {
            let last = c.last().copied().unwrap_or_default();
            let (perimeter, _) = c.iter().fold((0.0, last), |(s, prev), &p| (s + length_2(p - prev), p));
            contour_area(c) < -(perimeter * grid)
        };
        if self.0.iter().all(hole) {
            return Section::default();
        }
        if delta == 0.0 {
            return self.clone();
        }
        let arc = match join {
            c2::JoinType::Round => {
                debug_assert!(segments > 2);
                (manifold_rust::math::cos(std::f64::consts::PI / f64::from(segments)) - 1.0) * -delta.abs()
            }
            _ => 0.0,
        };
        let polygon = c2::EndType::Polygon;
        from_paths(&c2::inflate_paths_d(&to_paths(&self.0), delta, join, polygon, miter_limit, PRECISION, arc))
    }
}
impl From<manifold_rust::cross_section::CrossSection> for Section {
    fn from(c: manifold_rust::cross_section::CrossSection) -> Self {
        Section::raw(c.to_polygons())
    }
}

/// `s` made `height` thick, straight up from the ground.
pub fn extrude(s: &Section, height: f64) -> Solid {
    Manifold::extrude(s.polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0)).into()
}

/// The name of a mesh error, as the C++ library's enum has it.
pub fn error_name(e: MeshError) -> String {
    match e {
        MeshError::FaceIdWrongLength => "FaceIDWrongLength".into(),
        e => format!("{e:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_of_operations_is_built_whole() {
        let cube = |x: f64| {
            let at = Mat3x4 { w: Vec3::new(x, 0.0, 0.0), ..NO_TURN };
            Solid::from(Manifold::cube(Vec3::new(2.0, 2.0, 2.0), false)).transform(&at)
        };
        let first = Solid::batch(OpType::Subtract, vec![cube(0.0), cube(1.0)]);
        let near = |s: Solid, volume: f64| assert!((s.volume() - volume).abs() < 1e-9, "{}", s.volume());
        near(Solid::batch(OpType::Subtract, vec![first, cube(-1.5)]), 2.0);
        // One that was moved before it was built.
        let far = Mat3x4 { w: Vec3::new(10.0, 0.0, 0.0), ..NO_TURN };
        let moved = Solid::batch(OpType::Add, vec![cube(0.0), cube(1.0)]).transform(&far);
        near(Solid::batch(OpType::Add, vec![moved, cube(0.0)]), 20.0);
    }
}
