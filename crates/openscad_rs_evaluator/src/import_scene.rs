//! import() of AMF, X3D and VRML97 files: formats that hold several objects.
//!
//! Geometry only, no colors. Vertices at the same place are merged within one object or shape,
//! never across two. What is no mesh (a Box, a prototype, a file to include) is skipped with a
//! warning.

use crate::import_mesh::{append_welded, fan, LoadedMesh};
use crate::import_text::*;
use crate::zip_stored::read_stored_zip_entry_by_suffix;
use std::collections::{BTreeMap, HashMap, HashSet};

type Load<T = LoadedMesh> = Result<T, String>;
type Mat = [[f64; 4]; 4];

/// Numbers with white space or commas between them. What is no number is passed over.
fn parse_numbers(text: &str) -> Vec<f64> {
    let bytes = text.replace(',', " ").into_bytes();
    let mut rest = bytes.split(|b| *b == 0).next().unwrap_or(&[]);
    let mut out = vec![];
    while !rest.is_empty() {
        let n = strtod(rest);
        if n.used > 0 {
            out.push(n.value);
        }
        rest = &rest[n.used.max(1)..];
    }
    out
}

const IDENTITY: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut m = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..4 {
                m[i][j] += a[i][k] * b[k][j];
            }
        }
    }
    m
}
fn translate(x: f64, y: f64, z: f64) -> Mat {
    let mut m = IDENTITY;
    (m[0][3], m[1][3], m[2][3]) = (x, y, z);
    m
}
fn scale(x: f64, y: f64, z: f64) -> Mat {
    let mut m = IDENTITY;
    (m[0][0], m[1][1], m[2][2]) = (x, y, z);
    m
}
/// `angle` is in radians.
fn rotate(x: f64, y: f64, z: f64, angle: f64) -> Mat {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 || angle == 0.0 {
        return IDENTITY;
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (c, s) = (angle.cos(), angle.sin());
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0.0],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0.0],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0],
        IDENTITY[3],
    ]
}
fn apply(m: &Mat, p: &[f64]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}
/// The matrix of a Transform node: T C R SR S -SR -C. `field` gives the numbers of a field.
fn transform_node(field: impl Fn(&str) -> Vec<f64>) -> Mat {
    let at = |v: &[f64], i: usize, default| v.get(i).copied().unwrap_or(default);
    let [t, r, s, c, sr] = ["translation", "rotation", "scale", "center", "scaleOrientation"].map(field);
    let turn = |v: &[f64], angle| rotate(at(v, 0, 0.0), at(v, 1, 0.0), at(v, 2, 1.0), angle);
    let from_center = translate(-at(&c, 0, 0.0), -at(&c, 1, 0.0), -at(&c, 2, 0.0));
    [
        turn(&sr, -at(&sr, 3, 0.0)),
        scale(at(&s, 0, 1.0), at(&s, 1, 1.0), at(&s, 2, 1.0)),
        turn(&sr, at(&sr, 3, 0.0)),
        turn(&r, at(&r, 3, 0.0)),
        translate(at(&c, 0, 0.0), at(&c, 1, 0.0), at(&c, 2, 0.0)),
        translate(at(&t, 0, 0.0), at(&t, 1, 0.0), at(&t, 2, 0.0)),
    ]
    .iter()
    .fold(from_center, |m, outer| mul(outer, &m))
}

/// What walking a scene of either format makes.
#[derive(Default)]
struct Scene {
    out: LoadedMesh,
    skipped: BTreeMap<String, usize>,
    visits: usize,
}
impl Scene {
    fn skip(&mut self, name: &str) {
        *self.skipped.entry(name.to_string()).or_default() += 1;
    }
    fn visit(&mut self, format: &str, depth: usize) -> Load<()> {
        if depth > MAX_IMPORT_DEPTH {
            return Err(too_deep(format));
        }
        self.visits += 1;
        if self.visits > MAX_IMPORT_ELEMENTS || self.out.tris.len() > MAX_IMPORT_ELEMENTS {
            return Err(too_large(format));
        }
        Ok(())
    }
    /// Polygons of indices into `points` (x y z, x y z, ...), with a negative one after each.
    fn indexed_faces(&mut self, points: &[f64], index: &[f64], m: &Mat, ccw: bool, what: &str) -> Load<()> {
        let verts: Vec<_> = points.chunks_exact(3).map(|p| apply(m, p)).collect();
        let polys: Vec<Vec<i32>> =
            index.split(|d| (*d as i32) < 0).map(|p| p.iter().map(|d| *d as i32).collect()).collect();
        if let Some(i) = polys.iter().flatten().find(|i| **i as usize >= verts.len()) {
            return Err(format!("{what}: face index {i} is past its {} points", verts.len()));
        }
        let mut tris: Vec<_> = polys.iter().flat_map(|p| fan(p)).collect();
        if !ccw {
            tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        append_welded(&mut self.out, &LoadedMesh { verts, tris, warnings: vec![] })
    }
    /// Each three indices are a triangle, and so are each three points when there is no index.
    fn triangles(
        &mut self,
        points: &[f64],
        index: Option<&[f64]>,
        m: &Mat,
        ccw: bool,
        what: &str,
    ) -> Load<()> {
        let every_point: Vec<f64>;
        let index = match index {
            Some(index) => index,
            None => {
                every_point = (0..points.len() / 3).map(|i| i as f64).collect();
                &every_point
            }
        };
        let faces: Vec<f64> = index.chunks_exact(3).flat_map(|t| [t[0], t[1], t[2], -1.0]).collect();
        self.indexed_faces(points, &faces, m, ccw, what)
    }
    fn finish(mut self) -> LoadedMesh {
        if !self.skipped.is_empty() {
            let list: Vec<_> = self.skipped.iter().map(|(name, count)| format!("{count} {name}")).collect();
            self.out.warnings.push(format!("skipped what is not a mesh: {}", list.join(", ")));
        }
        self.out
    }
}
/// Shapes without a mesh in the file.
fn is_primitive(name: &str) -> bool {
    let names = [
        "Box", "Sphere", "Cylinder", "Cone", "ElevationGrid", "Extrusion", "Text", "Disk2D", "Rectangle2D",
        "Circle2D", "Arc2D",
    ];
    names.contains(&name)
}
/// The child a Switch shows: none by default.
fn chosen(which: &[f64]) -> Option<usize> {
    which.first().and_then(|w| usize::try_from(*w as i64).ok())
}

#[derive(Default)]
struct XNode<'a> {
    name: &'a str,
    attrs: HashMap<&'a str, String>,
    children: Vec<XNode<'a>>,
}
struct XmlParser<'a> {
    s: &'a str,
    p: usize,
}
impl<'a> XmlParser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.p..]
    }
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.p).copied()
    }
    fn skip_past(&mut self, what: &str) -> Load<()> {
        let at = self.rest().find(what).ok_or_else(|| format!("X3D: unterminated '{what}'"))?;
        self.p += at + what.len();
        Ok(())
    }
    fn take_while(&mut self, wanted: impl Fn(u8) -> bool) -> &'a str {
        let rest = self.rest();
        let len = rest.bytes().take_while(|b| wanted(*b)).count();
        self.p += len;
        &rest[..len]
    }
    fn skip_space(&mut self) {
        self.take_while(is_space);
    }
    fn read_name(&mut self) -> &'a str {
        self.take_while(|b| !is_space(b) && !matches!(b, b'>' | b'/' | b'='))
    }
    /// What comes before the tag that closes `close_name`, or before the end of the file for "".
    fn parse_children(&mut self, close_name: &str, depth: usize) -> Load<Vec<XNode<'a>>> {
        let mut children = vec![];
        loop {
            let Some(at) = self.rest().find('<') else {
                self.p = self.s.len();
                if close_name.is_empty() {
                    return Ok(children);
                }
                return Err(format!("X3D: <{close_name}> is never closed"));
            };
            self.p += at;
            let rest = self.rest();
            if rest.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if rest.starts_with("<![CDATA[") {
                self.skip_past("]]>")?;
            } else if rest.starts_with("<?") {
                self.skip_past("?>")?;
            } else if rest.starts_with("<!") {
                self.skip_past(">")?;
            } else if rest.starts_with("</") {
                self.p += 2;
                let name = self.read_name();
                self.skip_past(">")?;
                if name != close_name {
                    return Err(format!("X3D: </{name}> closes <{close_name}>"));
                }
                return Ok(children);
            } else {
                self.p += 1;
                if depth >= MAX_IMPORT_DEPTH {
                    return Err(too_deep("X3D"));
                }
                children.push(self.parse_element(depth)?);
            }
        }
    }
    fn parse_element(&mut self, depth: usize) -> Load<XNode<'a>> {
        let mut node = XNode { name: self.read_name(), ..Default::default() };
        loop {
            self.skip_space();
            if self.p >= self.s.len() {
                return Err(format!("X3D: unterminated <{}>", node.name));
            }
            if self.rest().starts_with("/>") {
                self.p += 2;
                return Ok(node);
            }
            if self.peek() == Some(b'>') {
                self.p += 1;
                node.children = self.parse_children(node.name, depth + 1)?;
                return Ok(node);
            }
            let key = self.read_name();
            if key.is_empty() {
                return Err(format!("X3D: malformed <{}> tag", node.name));
            }
            let value = self.parse_attr_value(key)?;
            node.attrs.insert(key, value);
        }
    }
    /// Empty when there is no "=".
    fn parse_attr_value(&mut self, key: &str) -> Load<String> {
        self.skip_space();
        if self.peek() != Some(b'=') {
            return Ok(String::new());
        }
        self.p += 1;
        self.skip_space();
        let quote = match self.peek() {
            Some(b'"') => '"',
            Some(b'\'') => '\'',
            _ => return Err(format!("X3D: unquoted attribute '{key}'")),
        };
        self.p += 1;
        let rest = self.rest();
        let end = rest.find(quote).ok_or_else(|| format!("X3D: unterminated attribute '{key}'"))?;
        self.p += end + 1;
        let entities = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")];
        Ok(entities.iter().fold(rest[..end].to_string(), |v, (from, to)| v.replace(from, to)))
    }
}

struct X3dWalker<'a> {
    defs: HashMap<&'a str, &'a XNode<'a>>,
    scene: Scene,
}
impl<'a> X3dWalker<'a> {
    fn collect_defs(&mut self, n: &'a XNode<'a>) {
        if let Some(name) = n.attrs.get("DEF") {
            self.defs.insert(name, n);
        }
        n.children.iter().for_each(|c| self.collect_defs(c));
    }
    /// The node itself, or the one its USE names.
    fn resolve(&self, n: &'a XNode<'a>) -> Load<&'a XNode<'a>> {
        let Some(name) = n.attrs.get("USE") else { return Ok(n) };
        self.defs.get(name.as_str()).copied().ok_or_else(|| format!("X3D: USE='{name}' has no DEF"))
    }
    fn walk(&mut self, raw: &'a XNode<'a>, m: &Mat, depth: usize) -> Load<()> {
        self.scene.visit("X3D", depth)?;
        let n = self.resolve(raw)?;
        let (children, m) = match n.name {
            "Transform" => (&n.children[..], mul(m, &transform_node(|f| x_numbers(n, f)))),
            "Shape" => {
                for c in &n.children {
                    let geometry = self.resolve(c)?;
                    self.geometry(geometry, m)?;
                }
                return Ok(());
            }
            "Switch" => {
                let choice = chosen(&x_numbers(n, "whichChoice")).and_then(|k| n.children.get(k));
                (choice.map_or(&[][..], std::slice::from_ref), *m)
            }
            // The first level is the most detailed one.
            "LOD" => (&n.children[..n.children.len().min(1)], *m),
            "Inline" | "ProtoDeclare" | "ExternProtoDeclare" | "ProtoInstance" => {
                self.scene.skip(n.name);
                return Ok(());
            }
            _ => (&n.children[..], *m),
        };
        children.iter().try_for_each(|c| self.walk(c, &m, depth + 1))
    }
    fn points(&self, geometry: &'a XNode<'a>) -> Load<Vec<f64>> {
        for c in &geometry.children {
            let c = self.resolve(c)?;
            if c.name == "Coordinate" || c.name == "CoordinateDouble" {
                return Ok(x_numbers(c, "point"));
            }
        }
        Ok(vec![])
    }
    fn geometry(&mut self, g: &'a XNode<'a>, m: &Mat) -> Load<()> {
        let ccw = g.attrs.get("ccw").is_none_or(|v| v != "false");
        match g.name {
            "IndexedFaceSet" => {
                let points = self.points(g)?;
                self.scene.indexed_faces(&points, &x_numbers(g, "coordIndex"), m, ccw, "X3D IndexedFaceSet")
            }
            "IndexedTriangleSet" => {
                let (points, index) = (self.points(g)?, x_numbers(g, "index"));
                self.scene.triangles(&points, Some(&index), m, ccw, "X3D IndexedTriangleSet")
            }
            "TriangleSet" => {
                let points = self.points(g)?;
                self.scene.triangles(&points, None, m, ccw, "X3D TriangleSet")
            }
            name => {
                if is_primitive(name) {
                    self.scene.skip(name);
                }
                Ok(())
            }
        }
    }
}
fn x_numbers(n: &XNode, attr: &str) -> Vec<f64> {
    n.attrs.get(attr).map_or(vec![], |v| parse_numbers(v))
}

pub fn load_x3d(path: &str) -> Load {
    let text = read_text(path)?;
    let children = XmlParser { s: &text, p: 0 }.parse_children("", 0)?;
    let document = XNode { children, ..Default::default() };
    let mut walker = X3dWalker { defs: HashMap::new(), scene: Scene::default() };
    walker.collect_defs(&document);
    walker.walk(&document, &IDENTITY, 0)?;
    Ok(walker.scene.finish())
}

/// A node by its place in the list of all nodes: several may share one.
type NodeId = usize;
#[derive(Default)]
struct VField<'a> {
    scalars: Vec<&'a str>,
    nodes: Vec<NodeId>,
}
#[derive(Default)]
struct VNode<'a> {
    kind: &'a str,
    fields: BTreeMap<&'a str, VField<'a>>,
}
impl VNode<'_> {
    fn numbers(&self, field: &str) -> Vec<f64> {
        self.fields.get(field).map_or(vec![], |f| parse_numbers(&f.scalars.join(" ")))
    }
    fn nodes(&self, field: &str) -> &[NodeId] {
        self.fields.get(field).map_or(&[], |f| &f.nodes)
    }
}

#[derive(Default)]
struct VrmlParser<'a> {
    tokens: Vec<&'a str>,
    i: usize,
    nodes: Vec<VNode<'a>>,
    /// NULL can have a name too.
    defs: HashMap<&'a str, Option<NodeId>>,
    protos: HashSet<&'a str>,
}
fn vrml_tokens(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut tokens = vec![];
    let mut p = 0;
    let until = |from: usize, stop: &dyn Fn(u8) -> bool| {
        b[from..].iter().position(|c| stop(*c)).map_or(b.len(), |n| from + n)
    };
    while p < b.len() {
        let start = p;
        match b[p] {
            c if is_space(c) || c == b',' => {
                p += 1;
                continue;
            }
            b'#' => {
                p = until(p, &|c| c == b'\n' || c == b'\r');
                continue;
            }
            b'{' | b'}' | b'[' | b']' => p += 1,
            b'"' => {
                p += 1;
                while p < b.len() && b[p] != b'"' {
                    p += if b[p] == b'\\' { 2 } else { 1 };
                }
                p = (p + 1).min(b.len());
            }
            _ => p = until(p, &|c| is_space(c) || b",#{}[]\"".contains(&c)),
        }
        tokens.push(&s[start..p]);
    }
    tokens
}
fn is_value_token(t: &str) -> bool {
    t.starts_with(|c: char| c.is_ascii_digit() || "-+.\"".contains(c)) || t == "TRUE" || t == "FALSE"
}
impl<'a> VrmlParser<'a> {
    /// "" at the end.
    fn peek(&self, ahead: usize) -> &'a str {
        self.tokens.get(self.i + ahead).copied().unwrap_or("")
    }
    fn next(&mut self) -> &'a str {
        let t = self.peek(0);
        self.i += 1;
        t
    }
    fn at_end(&self) -> bool {
        self.i >= self.tokens.len()
    }
    fn expect(&mut self, t: &str) -> Load<()> {
        match self.next() {
            found if found == t => Ok(()),
            found => Err(format!("VRML: expected '{t}', found '{found}'")),
        }
    }
    fn skip_balanced(&mut self, open: &str, close: &str) {
        if self.peek(0) != open {
            return;
        }
        let mut depth = 0;
        loop {
            let t = self.next();
            depth += i32::from(t == open) - i32::from(t == close);
            if depth <= 0 || self.at_end() {
                return;
            }
        }
    }
    fn parse_scene(&mut self) -> Load<Vec<NodeId>> {
        let mut scene = vec![];
        while !self.at_end() {
            match self.peek(0) {
                "ROUTE" => self.i += 4, // ROUTE a.b TO c.d
                kind @ ("PROTO" | "EXTERNPROTO") => {
                    self.protos.insert(self.peek(1));
                    self.i += 2;
                    self.skip_balanced("[", "]");
                    if kind == "PROTO" {
                        self.skip_balanced("{", "}");
                    } else if self.peek(0) == "[" {
                        self.skip_balanced("[", "]");
                    } else {
                        self.i += 1; // the address of the file
                    }
                }
                _ => scene.extend(self.parse_node(0)?),
            }
        }
        Ok(scene)
    }
    fn at_node(&self) -> bool {
        matches!(self.peek(0), "DEF" | "USE" | "NULL") || self.peek(1) == "{"
    }
    fn parse_node(&mut self, depth: usize) -> Load<Option<NodeId>> {
        if depth > MAX_IMPORT_DEPTH {
            return Err(too_deep("VRML"));
        }
        match self.next() {
            "NULL" => Ok(None),
            "USE" => {
                let name = self.next();
                self.defs.get(name).copied().ok_or_else(|| format!("VRML: USE {name} has no DEF"))
            }
            "DEF" => {
                let name = self.next();
                let node = self.parse_node(depth + 1)?;
                self.defs.insert(name, node);
                Ok(node)
            }
            kind => {
                self.expect("{")?;
                let mut node = VNode { kind, ..Default::default() };
                while !self.at_end() && self.peek(0) != "}" {
                    let name = self.next();
                    self.parse_field(node.fields.entry(name).or_default(), depth)?;
                }
                self.expect("}")?;
                self.nodes.push(node);
                Ok(Some(self.nodes.len() - 1))
            }
        }
    }
    fn parse_field(&mut self, field: &mut VField<'a>, depth: usize) -> Load<()> {
        if self.peek(0) == "[" {
            self.i += 1;
            while !self.at_end() && self.peek(0) != "]" {
                if self.at_node() {
                    field.nodes.extend(self.parse_node(depth + 1)?);
                } else {
                    field.scalars.push(self.next());
                }
            }
            return self.expect("]");
        }
        if self.at_node() {
            field.nodes.extend(self.parse_node(depth + 1)?);
        } else {
            while is_value_token(self.peek(0)) {
                field.scalars.push(self.next());
            }
        }
        Ok(())
    }
    fn walk(&self, id: NodeId, m: &Mat, depth: usize, scene: &mut Scene) -> Load<()> {
        scene.visit("VRML", depth)?;
        let n = &self.nodes[id];
        let mut walk_all = |ids: &[NodeId], m| ids.iter().try_for_each(|c| self.walk(*c, m, depth + 1, scene));
        match n.kind {
            kind if self.protos.contains(kind) => scene.skip("PROTO instance"),
            "Switch" => {
                let choice = chosen(&n.numbers("whichChoice")).and_then(|k| n.nodes("choice").get(k));
                walk_all(choice.map_or(&[], std::slice::from_ref), m)?;
            }
            // The first level is the most detailed one.
            "LOD" => walk_all(&n.nodes("level")[..n.nodes("level").len().min(1)], m)?,
            "Transform" => walk_all(n.nodes("children"), &mul(m, &transform_node(|f| n.numbers(f))))?,
            "Shape" => n.nodes("geometry").iter().try_for_each(|g| self.geometry(&self.nodes[*g], m, scene))?,
            "Inline" => scene.skip("Inline"),
            _ => n.fields.values().try_for_each(|f| walk_all(&f.nodes, m))?,
        }
        Ok(())
    }
    fn geometry(&self, g: &VNode, m: &Mat, scene: &mut Scene) -> Load<()> {
        if g.kind == "IndexedFaceSet" {
            let points = g.nodes("coord").last().map_or(vec![], |c| self.nodes[*c].numbers("point"));
            let ccw = g.fields.get("ccw").and_then(|f| f.scalars.first()).is_none_or(|v| *v != "FALSE");
            scene.indexed_faces(&points, &g.numbers("coordIndex"), m, ccw, "VRML IndexedFaceSet")?;
        } else if is_primitive(g.kind) {
            scene.skip(g.kind);
        }
        Ok(())
    }
}

pub fn load_vrml(path: &str) -> Load {
    let text = read_text(path)?;
    if text.starts_with("#VRML V1.0") {
        return Err("VRML 1.0 is not supported, only VRML97 (V2.0)".into());
    }
    let mut parser = VrmlParser { tokens: vrml_tokens(&text), ..Default::default() };
    let mut scene = Scene::default();
    for id in parser.parse_scene()? {
        parser.walk(id, &IDENTITY, 0, &mut scene)?;
    }
    Ok(scene.finish())
}

/// What stands in the first `<tag>`; empty when there is none.
fn element_text<'a>(s: &'a str, tag: &str) -> &'a str {
    let after_open = s.split_once(&format!("<{tag}>")).map(|(_, rest)| rest);
    after_open.and_then(|rest| rest.split_once(&format!("</{tag}>"))).map_or("", |(text, _)| text)
}
/// Each `<tag ...> ... </tag>`.
fn segments<'a>(s: &'a str, tag: &str) -> impl Iterator<Item = &'a str> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut from = 0;
    std::iter::from_fn(move || {
        // `<vertexes` opens another tag.
        let is_tag = |at: &usize| !s.as_bytes().get(at + open.len()).is_some_and(u8::is_ascii_alphabetic);
        let start = s[from..].match_indices(&open).map(|(at, _)| from + at).find(is_tag)?;
        from = start + s[start..].find(&close)? + close.len();
        Some(&s[start..from])
    })
}
/// The number in `<name>`, which `s` holds.
fn amf_number(s: &str, name: &str) -> Load<f64> {
    let n = strtod(element_text(s, name).as_bytes());
    if n.used == 0 {
        return Err(format!("AMF: missing or bad <{name}>"));
    }
    Ok(n.value)
}

/// The `unit` of the file is not used: OpenSCAD takes every number as millimeters.
pub fn load_amf(path: &str) -> Load {
    let mut bytes = read_bytes(path)?;
    if bytes.starts_with(b"PK") {
        bytes = read_stored_zip_entry_by_suffix(path, ".amf")?;
    }
    let xml = to_text(bytes);
    if !xml.contains("<amf") {
        return Err("AMF: no <amf> element".into());
    }
    let mut out = LoadedMesh::default();
    for object in segments(&xml, "object") {
        let mut mesh = LoadedMesh::default();
        for vertex in segments(element_text(object, "vertices"), "vertex") {
            let c = element_text(vertex, "coordinates");
            mesh.verts.push([amf_number(c, "x")?, amf_number(c, "y")?, amf_number(c, "z")?]);
        }
        let count = mesh.verts.len();
        let corner = |tri: &str, name: &str| match amf_number(tri, name)? as i32 {
            i if i >= 0 && (i as usize) < count => Ok(i),
            i => Err(format!("AMF: triangle vertex {i} is past its object's {count} vertices")),
        };
        for tri in segments(object, "volume").flat_map(|v| segments(v, "triangle")) {
            mesh.tris.push([corner(tri, "v1")?, corner(tri, "v2")?, corner(tri, "v3")?]);
        }
        append_welded(&mut out, &mesh)?;
    }
    if xml.contains("<constellation") {
        let warning = "AMF constellations are not applied: each object is imported where it was modeled";
        out.warnings.push(warning.into());
    }
    Ok(out)
}
