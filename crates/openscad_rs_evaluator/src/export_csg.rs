//! The tree as an OpenSCAD .csg file.
//!
//! Every other format writes meshes and outlines. This one writes the calls, so a cylinder is still a
//! radius and a height, and FreeCAD can build a true cylinder from it. The layout is that of
//! OpenSCAD's own .csg export, which FreeCAD's importer is a parser for. Where it differs, it is for
//! that importer too: a plain grouping is union(), a part that draws nothing is left out, and a
//! polygon has one path.

use crate::builtins::transforms::resize_args;
use crate::call_args::{param, CallArgs};
use crate::colored_body::value_to_color;
use crate::csg_node::{CsgNode, CsgRef};
use crate::function_builtins::{cos_deg, sin_deg};
use crate::geom::*;
use crate::mesh_check::check_mesh;
use crate::value::Value;
use crate::zip_stored::write_file;
use clipper2_rust::FillRule;
use std::collections::HashSet;
use std::fmt::Display;

/// The shortest text that reads back as the same number. Never "e+": FreeCAD's numbers have no plus sign.
fn num(v: f64) -> String {
    if v == 0.0 {
        return "0".into(); // -0 too
    }
    if !v.is_finite() {
        return v.to_string().to_lowercase();
    }
    // Above 2^53, Display puts zeros for the digits that are not needed.
    let plain = if v.abs() < 9007199254740992.0 { v.to_string() } else { format!("{v:.0}") };
    let scientific = format!("{v:e}");
    let (digits, exponent) = scientific.split_once('e').unwrap();
    let (minus, exponent) = exponent.strip_prefix('-').map_or(("", exponent), |e| ("-", e));
    let scientific_len = digits.len() + 2 + exponent.len().max(2); // with the sign, which may be a plus
    if plain.len() <= scientific_len { plain } else { format!("{digits}e{minus}{exponent:0>2}") }
}
fn vec<T: Into<f64>>(items: impl IntoIterator<Item = T>) -> String {
    let items: Vec<String> = items.into_iter().map(|v| num(v.into())).collect();
    format!("[{}]", items.join(", "))
}

fn number(n: &CsgNode, key: &str) -> f64 {
    param(&n.params, key).as_num().unwrap_or_else(|| panic!("{}() has no number {key}", n.kind))
}
fn flag(n: &CsgNode, key: &str) -> bool {
    param(&n.params, key).as_bool().unwrap_or_else(|| panic!("{}() has no flag {key}", n.kind))
}
fn text<'a>(n: &'a CsgNode, key: &str) -> &'a str {
    param(&n.params, key).as_str().unwrap_or_else(|| panic!("{}() has no text {key}", n.kind))
}
fn list<'a>(n: &'a CsgNode, key: &str) -> &'a [Value] {
    param(&n.params, key).as_list().unwrap_or_else(|| panic!("{}() has no list {key}", n.kind))
}
fn numbers(items: &[Value]) -> Vec<f64> {
    items.iter().map(|v| v.as_num().expect("a list of numbers")).collect()
}
fn positive(v: f64) -> bool {
    v > 0.0 && v.is_finite()
}

fn settings(fn_: f64, fa: f64, fs: f64) -> String {
    format!("$fn = {}, $fa = {}, $fs = {}", num(fn_), num(fa), num(fs))
}
/// The settings a primitive was drawn with.
fn own_settings(n: &CsgNode) -> String {
    let d = numbers(list(n, "$disc"));
    settings(d[0], d[1], d[2])
}
fn extrude_settings(n: &CsgNode) -> String {
    settings(number(n, "fn"), number(n, "fa"), number(n, "fs"))
}
fn matrix(rows: [[f64; 4]; 3]) -> String {
    let [x, y, z] = rows.map(vec);
    format!("multmatrix([{x}, {y}, {z}, [0, 0, 0, 1]])")
}

/// OpenSCAD wants faces clockwise from outside; the triangles here run counter-clockwise.
fn polyhedron<T: Copy + Into<f64>>(verts: &[T], tris: &[impl Display], convexity: i32) -> String {
    let points: Vec<String> = verts.chunks_exact(3).map(|p| vec(p.iter().copied())).collect();
    let faces: Vec<String> = tris.chunks_exact(3).map(|t| format!("[{}, {}, {}]", t[0], t[2], t[1])).collect();
    let (points, faces) = (points.join(", "), faces.join(", "));
    format!("polyhedron(points = [{points}], faces = [{faces}], convexity = {convexity})")
}
/// A polyhedron() that is inside out was turned round when it was drawn, so it is written turned round.
fn polyhedron_node(n: &CsgNode) -> String {
    let verts = numbers(list(n, "verts"));
    let mut tris: Vec<u64> = numbers(list(n, "tris")).iter().map(|&t| t as u64).collect();
    if tris.is_empty() {
        return String::new();
    }
    let at = |i: u64| Vec3::new(verts[i as usize * 3], verts[i as usize * 3 + 1], verts[i as usize * 3 + 2]);
    let volume = tris.chunks_exact(3).fold(0.0, |v, t| v + dot(at(t[0]), cross(at(t[1]), at(t[2]))));
    if volume < 0.0 {
        let mesh = MeshGL64 {
            num_prop: 3,
            vert_properties: verts.clone(),
            tri_verts: tris.clone(),
            ..Default::default()
        };
        if check_mesh(&mesh).manifold() {
            tris.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        }
    }
    polyhedron(&verts, &tris, 1)
}
/// The surface of a finished solid. Vertices kept apart only for their properties are one point here.
fn finished_solid(body: &Solid) -> String {
    let mesh = body.get_mesh_gl64(-1);
    let stride = mesh.num_prop as usize;
    let mut to: Vec<usize> = (0..mesh.vert_properties.len() / stride).collect();
    for (&from, &into) in mesh.merge_from_vert.iter().zip(&mesh.merge_to_vert) {
        to[from as usize] = into as usize;
    }
    let mut verts: Vec<f64> = vec![];
    let mut index = vec![None; to.len()];
    let mut tris = vec![];
    for &t in &mesh.tri_verts {
        let v = to[t as usize];
        tris.push(*index[v].get_or_insert_with(|| {
            verts.extend(&mesh.vert_properties[v * stride..][..3]);
            verts.len() / 3 - 1
        }));
    }
    polyhedron(&verts, &tris, 10)
}
fn outline(contour: &[Vec2]) -> String {
    let points: Vec<String> = contour.iter().map(|p| vec([p.x, p.y])).collect();
    format!("polygon(points = [{}], paths = undef, convexity = 1)", points.join(", "))
}
fn points_of(polygon: &CsgNode) -> SimplePolygon {
    let point = |v: &Value| {
        let p = numbers(v.as_list().expect("a point"));
        Vec2::new(p[0], p[1])
    };
    list(polygon, "pts").iter().map(point).collect()
}

fn is_leaf(kind: &str) -> bool {
    matches!(kind, "cube" | "sphere" | "cylinder" | "circle" | "square" | "polygon" | "polyhedron")
}
/// The call of a shape without children; empty when it draws nothing.
fn leaf(n: &CsgNode) -> String {
    let center = || if flag(n, "center") { "true" } else { "false" };
    match n.kind {
        "cube" => {
            let size = numbers(list(n, "size"));
            if size.iter().all(|&s| positive(s)) {
                return format!("cube(size = {}, center = {})", vec(size), center());
            }
        }
        "sphere" if positive(number(n, "r")) => {
            let style = match text(n, "style") {
                "orig" => String::new(),
                style => format!(", style = \"{style}\""),
            };
            return format!("sphere({}, r = {}{style})", own_settings(n), num(number(n, "r")));
        }
        "cylinder" => {
            let (h, r1, r2) = (number(n, "h"), number(n, "r1"), number(n, "r2"));
            if positive(h) && r1 >= 0.0 && r2 >= 0.0 && positive(r1 + r2) {
                let (h, r1, r2) = (num(h), num(r1), num(r2));
                return format!("cylinder({}, h = {h}, r1 = {r1}, r2 = {r2}, center = {})", own_settings(n), center());
            }
        }
        "circle" if positive(number(n, "r")) => {
            return format!("circle({}, r = {})", own_settings(n), num(number(n, "r")));
        }
        "square" => {
            let size = [number(n, "size_x"), number(n, "size_y")];
            if size.iter().all(|&s| positive(s)) {
                return format!("square(size = {}, center = {})", vec(size), center());
            }
        }
        "polygon" => return outline(&points_of(n)),
        "polyhedron" => return polyhedron_node(n),
        _ => {}
    }
    String::new()
}
fn is_transform(kind: &str) -> bool {
    matches!(kind, "translate" | "rotate" | "scale" | "mirror" | "multmatrix")
}

/// One thing still to write.
enum Task<'a> {
    Node(&'a CsgNode),
    /// A call round its items; `call();` when there are none.
    Call(String, Vec<Task<'a>>),
    /// The closing brace of a block.
    Close,
}

/// One polygon for each outline, with its holes cut out: FreeCAD reads only one path of a polygon().
fn outlines<'a>(section: &Section) -> Vec<Task<'a>> {
    let shape = |part: &Section| {
        let mut items = vec![];
        for contour in part.polygons() {
            let next = contour.iter().cycle().skip(1);
            let area = contour.iter().zip(next).fold(0.0, |s, (a, b)| s + (a.x * b.y - a.y * b.x));
            let at = if area < 0.0 { items.len() } else { 0 };
            items.insert(at, Task::Call(outline(contour), vec![]));
        }
        match items.len() {
            0 | 1 => items.pop(),
            _ => Some(Task::Call("difference()".into(), items)),
        }
    };
    section.decompose().iter().filter_map(shape).collect()
}
fn finished_shapes<'a>(n: &CsgNode) -> Vec<Task<'a>> {
    let own = n.params.get("color").map(value_to_color);
    let mut shapes = vec![];
    for b in n.bodies.borrow().iter().filter(|b| !b.is_modifier_ghost()) {
        let made = if let Some(raw) = &b.raw_mesh {
            vec![Task::Call(polyhedron(&raw.vert_properties, &raw.tri_verts, 10), vec![])]
        } else if let Some(section) = &b.section {
            outlines(section)
        } else {
            let solid = b.body.iter().filter(|s| !s.is_empty());
            solid.map(|s| Task::Call(finished_solid(s), vec![])).collect()
        };
        match b.color {
            _ if made.is_empty() => {}
            Some(color) if own != Some(b.color) => shapes.push(Task::Call(format!("color({})", vec(color)), made)),
            _ => shapes.extend(made),
        }
    }
    shapes
}

/// A tree may be thousands deep, so the walk keeps its own stack.
#[derive(Default)]
struct Writer<'a> {
    out: String,
    todo: Vec<(Task<'a>, usize)>,
    /// The kinds written as finished shapes.
    finished: Vec<String>,
    /// The nodes that draw nothing.
    blank: HashSet<*const CsgNode>,
}

impl<'a> Writer<'a> {
    fn indent(&mut self, depth: usize) {
        self.out.extend(std::iter::repeat_n('\t', depth.min(64)));
    }
    fn block(&mut self, call: impl Into<String>, mut items: Vec<Task<'a>>, depth: usize) {
        let call = call.into();
        let boolean = matches!(&*call, "union()" | "difference()" | "intersection()");
        if boolean && items.len() == 1 {
            // A wrapper that does nothing.
            self.todo.extend(items.pop().map(|item| (item, depth)));
            return;
        }
        self.indent(depth);
        self.out += &call;
        if items.is_empty() {
            self.out += ";\n";
            return;
        }
        self.out += " {\n";
        self.todo.push((Task::Close, depth));
        self.todo.extend(items.into_iter().rev().map(|item| (item, depth + 1)));
    }

    fn drawn(&self, nodes: &'a [CsgRef]) -> Vec<Task<'a>> {
        nodes.iter().filter(|c| !self.blank.contains(&std::rc::Rc::as_ptr(c))).map(|c| Task::Node(c)).collect()
    }
    fn children_of(&self, n: &'a CsgNode) -> Vec<Task<'a>> {
        self.drawn(&n.children)
    }
    /// What a boolean works on: each statement is one operand, however many nodes it made.
    fn operands_of(&self, n: &'a CsgNode) -> Vec<Task<'a>> {
        let set = |key: &str, i: usize| {
            param(&n.params, key).as_list().and_then(|l| l.get(i)?.as_bool()).unwrap_or(false)
        };
        let mut items = vec![];
        let mut rest = &n.children[..];
        for (i, size) in numbers(list(n, "group_sizes")).into_iter().enumerate() {
            let (group, after) = rest.split_at(size as usize);
            rest = after;
            if group.is_empty() && !set("empty_is_a_group", i) || set("background_stmt", i) {
                continue;
            }
            let drawn = self.drawn(group);
            let needed = n.kind.starts_with("intersection") || n.kind == "difference" && items.is_empty();
            if !drawn.is_empty() {
                items.push(Task::Call("union()".into(), drawn));
            } else if needed {
                return vec![];
            }
        }
        items
    }

    fn draws_nothing(&self, n: &'a CsgNode) -> bool {
        if n.is_group {
            return self.children_of(n).is_empty();
        }
        if n.kind == "background" {
            return true; // scenery, never exported
        }
        if keeps_bodies_for_csg(n) {
            return !n.bodies.borrow().iter().any(|b| {
                !b.is_modifier_ghost()
                    && (b.raw_mesh.is_some()
                        || b.section.as_ref().is_some_and(|s| !s.is_empty())
                        || b.body.as_ref().is_some_and(|s| !s.is_empty()))
            });
        }
        match n.kind {
            "polyhedron" => list(n, "tris").is_empty(),
            "polygon" => list(n, "pts").is_empty(),
            k if is_leaf(k) => leaf(n).is_empty(),
            "union" | "difference" | "intersection" | "intersection_for" => self.operands_of(n).is_empty(),
            k if is_transform(k) && flag(n, "remove") => true,
            "offset" if !number(n, "delta").is_finite() => true,
            "linear_extrude" if !positive(number(n, "height")) => true,
            "rotate_extrude" if number(n, "angle") == 0.0 => true,
            _ => self.children_of(n).is_empty(),
        }
    }

    fn node(&mut self, n: &'a CsgNode, depth: usize) {
        let children = self.children_of(n);
        if n.is_group {
            return self.block("union()", children, depth);
        }
        if keeps_bodies_for_csg(n) {
            let name = if n.kind == "offset" { "offset() in 3D".into() } else { format!("{}()", n.kind) };
            if !self.finished.contains(&name) {
                self.finished.push(name);
            }
            return self.block("union()", finished_shapes(n), depth);
        }
        let call = match n.kind {
            "polygon" if param(&n.params, "paths").as_list().is_some() => return self.path_polygon(n, depth),
            k if is_leaf(k) => return self.block(leaf(n), vec![], depth),
            "union" | "difference" => return self.block(format!("{}()", n.kind), self.operands_of(n), depth),
            "intersection" | "intersection_for" => return self.intersection(self.operands_of(n), depth),
            "linear_extrude" => return self.linear_extrude(n, depth),
            "rotate_extrude" => return self.rotate_extrude(n, depth),
            "hull" => "hull()".into(),
            "minkowski" => "minkowski(convexity = 0)".into(),
            k if is_transform(k) => {
                let m = numbers(list(n, "m"));
                let row = |r: usize| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2], m[r * 4 + 3]];
                let is_identity = m.len() == 16 && m.iter().enumerate().all(|(i, &v)| v == f64::from(i % 5 == 0));
                if is_identity { "union()".into() } else { matrix([row(0), row(1), row(2)]) }
            }
            "resize" => {
                let (size, auto) = resize_args(&CallArgs::from_value(param(&n.params, "args")));
                format!("resize(newsize = {}, auto = {}, convexity = 0)", vec(size), vec(auto))
            }
            "color" => match value_to_color(param(&n.params, "rgba")) {
                Some(rgba) => format!("color({})", vec(rgba)),
                None => "union()".into(),
            },
            "projection" => format!("projection(cut = {}, convexity = 0)", flag(n, "cut")),
            "offset" => {
                let (delta, join) = (num(number(n, "delta")), text(n, "join"));
                let how = match join {
                    "round" => format!("r = {delta}"),
                    _ => format!("delta = {delta}, chamfer = {}", join == "square"),
                };
                format!("offset({how}, {})", own_settings(n))
            }
            _ => "union()".into(),
        };
        self.block(call, children, depth);
    }
    /// Two at a time: FreeCAD stops at an intersection() of any other number.
    fn intersection(&mut self, mut items: Vec<Task<'a>>, depth: usize) {
        while items.len() > 2 {
            let mut pairs = vec![];
            let mut rest = items.into_iter();
            while let Some(a) = rest.next() {
                pairs.push(match rest.next() {
                    Some(b) => Task::Call("intersection()".into(), vec![a, b]),
                    None => a,
                });
            }
            items = pairs;
        }
        self.block("intersection()", items, depth);
    }
    fn linear_extrude(&mut self, n: &'a CsgNode, depth: usize) {
        let mut call = format!("linear_extrude(height = {}", num(number(n, "height")));
        if flag(n, "center") {
            call += ", center = true";
        }
        if number(n, "twist") != 0.0 {
            call += &format!(", twist = {}", num(number(n, "twist")));
        }
        for name in ["slices", "segments"] {
            if let Some(count) = param(&n.params, name).as_num() {
                call += &format!(", {name} = {}", num(count));
            }
        }
        let scale = [number(n, "scale_x"), number(n, "scale_y")];
        if scale != [1.0, 1.0] {
            call += &format!(", scale = {}", vec(scale));
        }
        call += &format!(", {})", extrude_settings(n));
        let (sx, sy) = (number(n, "shear_x"), number(n, "shear_y"));
        let children = self.children_of(n);
        if sx == 0.0 && sy == 0.0 {
            return self.block(call, children, depth);
        }
        let shear = matrix([[1.0, 0.0, sx, 0.0], [0.0, 1.0, sy, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        self.block(shear, vec![Task::Call(call, children)], depth);
    }
    fn rotate_extrude(&mut self, n: &'a CsgNode, depth: usize) {
        let (angle, start) = (number(n, "angle"), number(n, "start"));
        let call = |from: f64| {
            let (angle, from) = (num(angle), num(from));
            format!("rotate_extrude(angle = {angle}, start = {from}, convexity = 2, {})", extrude_settings(n))
        };
        let children = self.children_of(n);
        if angle >= 360.0 || start == 0.0 {
            return self.block(call(start), children, depth);
        }
        let (c, s) = (cos_deg(start), sin_deg(start));
        let turn = matrix([[c, -s, 0.0, 0.0], [s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        self.block(turn, vec![Task::Call(call(0.0), children)], depth);
    }
    fn path_polygon(&mut self, n: &'a CsgNode, depth: usize) {
        let points = points_of(n);
        let contour = |path: &Value| -> SimplePolygon {
            numbers(path.as_list().expect("a path")).iter().map(|&i| points[i as usize]).collect()
        };
        let contours: Polygons = list(n, "paths").iter().map(contour).collect();
        if let [one] = &contours[..] {
            return self.block(outline(one), vec![], depth);
        }
        self.block("union()", outlines(&Section::new(&contours, FillRule::EvenOdd)), depth);
    }

    fn run(&mut self, tree: &'a [CsgRef]) {
        let mut order: Vec<&CsgRef> = tree.iter().collect();
        let mut i = 0;
        while let Some(n) = order.get(i).copied() {
            order.extend(&n.children);
            i += 1;
        }
        // Children first: what a node draws depends on them.
        for n in order.into_iter().rev() {
            if self.draws_nothing(n) {
                self.blank.insert(std::rc::Rc::as_ptr(n));
            }
        }
        let top = self.drawn(tree);
        self.todo.extend(top.into_iter().rev().map(|t| (t, 0)));
        while let Some((task, depth)) = self.todo.pop() {
            match task {
                Task::Node(n) => self.node(n, depth),
                Task::Call(call, items) => self.block(call, items, depth),
                Task::Close => {
                    self.indent(depth);
                    self.out += "}\n";
                }
            }
        }
    }
}

/// Whether OpenSCAD or FreeCAD could not rebuild the node from its arguments. Such a node keeps its
/// bodies after generation, to be written as a finished shape.
pub fn keeps_bodies_for_csg(n: &CsgNode) -> bool {
    if n.is_group {
        return false;
    }
    match n.kind {
        "alpha_wrap" | "minkowski_difference" | "simplify" | "mesh_repair" | "levelset" => true, // ours
        "roof" | "fill" => true,                                                                 // experimental there
        "text" | "import" | "surface" => true, // need a font or a file
        "offset" => n.bodies.borrow().iter().any(|b| b.body.is_some()), // that of a solid is ours
        "rotate_extrude" | "linear_extrude" => {
            let curved = n.kind == "rotate_extrude"
                || number(n, "twist") != 0.0
                || number(n, "scale_x") != number(n, "scale_y");
            curved && number(n, "fe") > 0.0 && number(n, "fn") == 0.0
        }
        _ => false,
    }
}

/// Leaves in the tree only what `write_csg` reads, for a host that keeps the tree from render to export.
pub fn trim_csg_tree(tree: &mut Vec<CsgRef>) {
    // A copy, since an evaluator may still hold nodes of the old one.
    let mut order: Vec<(CsgRef, Option<usize>)> = tree.drain(..).map(|n| (n, None)).collect();
    let mut i = 0;
    while let Some(n) = order.get(i).map(|(n, _)| n.clone()) {
        if !keeps_bodies_for_csg(&n) {
            order.extend(n.children.iter().map(|c| (c.clone(), Some(i))));
        }
        i += 1;
    }
    let mut children: Vec<Vec<CsgRef>> = vec![vec![]; order.len()];
    while let Some((n, parent)) = order.pop() {
        let mut own = children.pop().unwrap();
        own.reverse(); // they came last to first
        let mut params = n.params.clone();
        let keeps = keeps_bodies_for_csg(&n);
        params.retain(|k, v| match keeps {
            true => *k == "color" || v.as_num().is_some(),
            false => *k != "args" || n.kind == "resize",
        });
        let mut copy = CsgNode::new(params, own);
        copy.kind = n.kind;
        copy.node = n.node.clone();
        copy.is_group = n.is_group;
        if keeps {
            copy.bodies = n.bodies.clone();
        }
        parent.map_or(&mut *tree, |p| &mut children[p]).push(copy.into());
    }
    tree.reverse();
}

/// Writes the tree as OpenSCAD source; the result is the warnings.
pub fn write_csg(path: &str, tree: &[CsgRef]) -> Result<Vec<String>, String> {
    let mut w = Writer::default();
    w.run(tree);
    write_file(path, w.out.as_bytes())?;
    if w.finished.is_empty() {
        return Ok(vec![]);
    }
    Ok(vec![format!("written as finished shapes, not editable steps: {}.", w.finished.join(", "))])
}

#[cfg(test)]
mod tests {
    use super::num;
    #[test]
    fn numbers_are_as_short_as_can_be() {
        for (v, text) in [
            (-0.0, "0"), (0.1, "0.1"), (1e-7, "1e-07"), (1e21, "1e21"), (1e5, "1e05"), (1e4, "10000"),
            (120000.0, "120000"), (-1.5e-100, "-1.5e-100"), (0.0001, "1e-04"), (0.00012, "0.00012"),
            (123456789012345680000.0, "123456789012345683968"), (f64::INFINITY, "inf"),
        ] {
            assert_eq!(num(v), text);
        }
    }
}
