//! import() of STL, OBJ, OFF and 3MF files.

use crate::import_text::*;
use crate::zip_stored::{read_stored_zip_entry, read_stored_zip_entry_by_suffix};
use openscad_rs_parser::always;
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct LoadedMesh {
    pub verts: Vec<[f64; 3]>,
    pub tris: Vec<[i32; 3]>,
    pub warnings: Vec<String>,
}
type Load<T = LoadedMesh> = Result<T, String>;

/// Equal for points at exactly the same place: adding 0 makes 0 of -0.
pub fn place_key(v: &[f64; 3]) -> [u64; 3] {
    v.map(|c| (c + 0.0).to_bits())
}
/// Merges vertices at exactly the same place, and no others: close ones are for repair=true.
/// A face that names a missing vertex is an error.
pub fn weld_vertices(verts: &[[f64; 3]], tris: &[[i32; 3]]) -> Load {
    let mut seen = FxHashMap::default();
    let mut out = LoadedMesh::default();
    let mut new_index = Vec::with_capacity(verts.len());
    for v in verts {
        let index = *seen.entry(place_key(v)).or_insert(out.verts.len() as i32);
        if index as usize == out.verts.len() {
            out.verts.push(*v);
        }
        new_index.push(index);
    }
    let at = |i: i32| {
        let found = usize::try_from(i).ok().and_then(|i| new_index.get(i).copied());
        found.ok_or_else(|| format!("face index {i} is past its {} vertices", verts.len()))
    };
    out.tris.reserve(tris.len());
    for t in tris {
        out.tris.push([at(t[0])?, at(t[1])?, at(t[2])?]);
    }
    Ok(out)
}
/// Adds `part` to `out`, welded on its own: it never joins what is there already.
pub fn append_welded(out: &mut LoadedMesh, part: &LoadedMesh) -> Load<()> {
    let welded = weld_vertices(&part.verts, &part.tris)?;
    let base = out.verts.len() as i32;
    out.verts.extend(welded.verts);
    out.tris.extend(welded.tris.iter().map(|t| t.map(|i| base + i)));
    Ok(())
}
/// The triangles of a polygon, as a fan around its first corner.
pub fn fan(poly: &[i32]) -> impl Iterator<Item = [i32; 3]> + '_ {
    (2..poly.len()).map(|k| [poly[0], poly[k - 1], poly[k]])
}
fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t'])
}

pub fn load_stl(path: &str) -> Load {
    let bytes = read_bytes(path)?;
    let is_ascii = bytes[..bytes.len().min(336)].windows(12).any(|w| w == b"facet normal");
    let verts = if bytes.len() < 80 {
        None
    } else if is_ascii {
        Some(ascii_stl(&to_text(bytes))?)
    } else {
        binary_stl(&bytes)
    };
    let verts = verts.ok_or_else(|| format!("STL format not recognized in '{path}'."))?;
    let tris: Vec<_> = (0..verts.len() as i32 / 3).map(|t| [t * 3, t * 3 + 1, t * 3 + 2]).collect();
    weld_vertices(&verts, &tris)
}
/// Three vertices for each triangle.
fn ascii_stl(text: &str) -> Load<Vec<[f64; 3]>> {
    let mut verts = vec![];
    for line in lines(text).map(trim).filter(|l| l.starts_with("vertex ")) {
        let parts: Vec<_> = words(line).collect();
        if parts.len() >= 4 {
            verts.push([stod(parts[1])?.0, stod(parts[2])?.0, stod(parts[3])?.0]);
        }
    }
    verts.truncate(verts.len() / 3 * 3);
    Ok(verts)
}
fn binary_stl(bytes: &[u8]) -> Option<Vec<[f64; 3]>> {
    let count = u32::from_le_bytes(bytes.get(80..84)?.try_into().ok()?) as usize;
    let facets = bytes.get(84..84 + count.checked_mul(50)?)?;
    let float = |b: &[u8]| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let vertex = |b: &[u8]| [float(b), float(&b[4..]), float(&b[8..])];
    // Each has its normal first, and two bytes of attributes last.
    Some(facets.chunks_exact(50).flat_map(|f| f[12..48].chunks_exact(12).map(vertex)).collect())
}

/// An index is 1-based, or negative to count back from the last vertex so far. A face with an
/// index out of range is skipped with a warning, and so is a vertex with too few coordinates.
pub fn load_obj(path: &str) -> Load {
    let mut out = LoadedMesh::default();
    for (i, raw) in lines(&read_text(path)?).enumerate() {
        let line_no = i + 1;
        let p: Vec<_> = words(raw).collect();
        let kind = match p.first() {
            Some(&"v") => "vertex",
            Some(&"f") => "face",
            _ => continue,
        };
        let cant_parse =
            || format!("OBJ file '{path}', line {line_no}: can't parse {kind} line '{}'", trim(raw));
        if kind == "vertex" {
            if p.len() < 4 {
                out.warnings.push(format!("line {line_no}: unrecognized line '{}'", trim(raw)));
                continue;
            }
            let number = |s: &str| match stod(s) {
                Ok((v, used)) if used == s.len() => Ok(v),
                _ => Err(cant_parse()),
            };
            // Any further values are w or a color.
            out.verts.push([number(p[1])?, number(p[2])?, number(p[3])?]);
            continue;
        }
        let n = out.verts.len() as i64;
        let mut face = vec![];
        let mut in_range = true;
        for corner in &p[1..] {
            let first = corner.split('/').next().unwrap_or("");
            let index = match stol(first) {
                Ok((v, used)) if used == first.len() => v,
                _ => return Err(cant_parse()),
            };
            let at = if index < 0 { n + index } else { index - 1 };
            if !(0..n).contains(&at) {
                out.warnings.push(format!("line {line_no}: index {first} out of range"));
                in_range = false;
            }
            face.push(at as i32);
        }
        if in_range {
            out.tris.extend(fan(&face));
        }
    }
    let welded = weld_vertices(&out.verts, &out.tris)?;
    Ok(LoadedMesh { warnings: out.warnings, ..welded })
}

pub fn load_off(path: &str) -> Load {
    let bad = |why: &str| format!("OFF file '{path}': {why}");
    let text = read_text(path)?;
    let mut rows = lines(&text)
        .map(|l| words(l.split('#').next().unwrap_or("")).collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .into_iter();
    let mut counts = rows.next().ok_or_else(|| bad("empty file"))?;
    // The keyword may have a prefix (COFF, NOFF), may be missing, and may share its line with the counts.
    if counts[0].ends_with("OFF") {
        counts.remove(0);
        if counts.is_empty() {
            counts = rows.next().ok_or_else(|| bad("missing the vertex/face count line"))?;
        }
    }
    let to_int = |t: &str| match stoi(t) {
        Ok((v, used)) if used == t.len() && v >= 0 => Ok(v),
        _ => Err(bad(&format!("'{t}' is not a count or index"))),
    };
    let to_num = |t: &str| stod(t).map(|n| n.0).map_err(|_| bad(&format!("'{t}' is not a number")));
    if counts.len() < 2 {
        return Err(bad("malformed vertex/face count line"));
    }
    let (nv, nf) = (to_int(counts[0])?, to_int(counts[1])?);
    if rows.len() < nv as usize + nf as usize {
        return Err(bad("file is truncated"));
    }
    let mut verts = Vec::with_capacity(nv as usize);
    for p in rows.by_ref().take(nv as usize) {
        if p.len() < 3 {
            return Err(bad("a vertex needs three coordinates"));
        }
        verts.push([to_num(p[0])?, to_num(p[1])?, to_num(p[2])?]); // any further values are a color
    }
    let mut tris = vec![];
    for p in rows.take(nf as usize) {
        let corners = p[1..]
            .get(..to_int(p[0])? as usize)
            .ok_or_else(|| bad("a face lists fewer indices than its count"))?;
        let mut face = Vec::with_capacity(corners.len());
        for t in corners {
            let v = to_int(t)?;
            if v >= nv {
                return Err(bad(&format!("face index {v} is out of range")));
            }
            face.push(v);
        }
        tris.extend(fan(&face));
    }
    weld_vertices(&verts, &tris)
}

/// The value of an attribute that holds a number; "0" when it is missing.
fn number_attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let value = tag.split_once(&format!("{name}=\"")).and_then(|(_, rest)| rest.split_once('"'));
    value.map_or("0", |(v, _)| v)
}
/// White space must come before the name: `id` is no part of `objectid`. `tag` begins with its `<`.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let own = |(at, _): &(usize, &str)| always(*at > 0) && is_space(tag.as_bytes()[at - 1]);
    let (at, _) = tag.match_indices(&needle).find(own)?;
    tag[at + needle.len()..].split_once('"').map(|(v, _)| v)
}
/// Each `<name ...>` tag with its place in `text`; `<names>` is another tag.
fn start_tags<'a>(text: &'a str, name: &str) -> impl Iterator<Item = (usize, &'a str)> {
    let open = format!("<{name}");
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let start = from + text[from..].find(&open)?;
        let after = start + open.len();
        from = after;
        let next = *text.as_bytes().get(after)?;
        if is_space(next) || next == b'/' || next == b'>' {
            let end = after + text[after..].find('>')? + 1;
            return Some((start, &text[start..end]));
        }
    })
}

/// x -> a x + t
#[derive(Clone, Copy)]
struct Affine3 {
    a: [[f64; 3]; 3],
    t: [f64; 3],
}
const IDENTITY: Affine3 = Affine3 { a: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };

impl Affine3 {
    /// Twelve numbers: the file writes a 4x3 matrix for a row vector, so its rows are columns here.
    fn parse(text: Option<&str>, path: &str) -> Load<Affine3> {
        let Some(text) = text else { return Ok(IDENTITY) };
        let numbers: Result<Vec<f64>, _> = words(text).map(|w| stod(w).map(|n| n.0)).collect();
        match numbers {
            Ok(v) if v.len() == 12 => {
                Ok(Affine3 { a: [0, 1, 2].map(|r| [v[r], v[3 + r], v[6 + r]]), t: [v[9], v[10], v[11]] })
            }
            _ => Err(format!("3MF file '{path}': transform \"{text}\" is not twelve numbers")),
        }
    }
    /// First `inner`, then this one.
    fn after(&self, inner: &Affine3) -> Affine3 {
        let mut m = Affine3 { a: [[0.0; 3]; 3], t: self.t };
        for r in 0..3 {
            for k in 0..3 {
                for c in 0..3 {
                    m.a[r][c] += self.a[r][k] * inner.a[k][c];
                }
                m.t[r] += self.a[r][k] * inner.t[k];
            }
        }
        m
    }
    fn apply(&self, v: &[f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|r| self.a[r][0] * v[0] + self.a[r][1] * v[1] + self.a[r][2] * v[2] + self.t[r])
    }
    fn mirrors(&self) -> bool {
        let a = &self.a;
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        det < 0.0
    }
}

/// Where another object is placed: its model part, its id there, and how it is moved.
struct Instance {
    part: String,
    object_id: String,
    transform: Affine3,
}
#[derive(Default)]
struct ThreeMfObject {
    mesh: Option<LoadedMesh>,
    components: Vec<Instance>,
}

/// Objects go by model part and id, as an id is local to its part. Parts load when first used.
struct ThreeMf<'a> {
    path: &'a str,
    objects: HashMap<(String, String), Rc<ThreeMfObject>>,
    loaded_parts: HashSet<String>,
    /// The objects of the root part, whose name here is "".
    root_ids: Vec<String>,
    /// What <build> lists. A bad one is an error only when its turn comes.
    items: Vec<Load<Instance>>,
    placed: usize,
    out: LoadedMesh,
}

impl ThreeMf<'_> {
    /// `<item>` and `<component>` name an object in the same way.
    fn instance(&self, tag: &str, part: &str) -> Load<Instance> {
        Ok(Instance {
            part: attr(tag, "p:path").unwrap_or(part).to_string(),
            object_id: attr(tag, "objectid").unwrap_or("").to_string(),
            transform: Affine3::parse(attr(tag, "transform"), self.path)?,
        })
    }
    fn load_part(&mut self, part: &str) -> Load<()> {
        if !self.loaded_parts.insert(part.to_string()) {
            return Ok(());
        }
        let bytes = if part.is_empty() {
            read_stored_zip_entry_by_suffix(self.path, "3dmodel.model")
        } else {
            // A part name begins with "/", the name of a zip entry does not.
            read_stored_zip_entry(self.path, part.strip_prefix('/').unwrap_or(part))
        };
        let xml = to_text(bytes?);
        for (start, tag) in start_tags(&xml, "object") {
            let body = &xml[start + tag.len()..];
            let body = body.split_once("</object>").map_or(body, |(b, _)| b);
            let mut object = ThreeMfObject::default();
            if body.contains("<mesh") {
                object.mesh = Some(three_mf_mesh(body)?);
            }
            for (_, tag) in start_tags(body, "component") {
                object.components.push(self.instance(tag, part)?);
            }
            let id = attr(tag, "id").unwrap_or("").to_string();
            if part.is_empty() {
                self.root_ids.push(id.clone());
            }
            self.objects.insert((part.to_string(), id), Rc::new(object));
        }
        if part.is_empty() {
            self.items = start_tags(&xml, "item").map(|(_, tag)| self.instance(tag, "")).collect();
        }
        Ok(())
    }
    fn count(&mut self, n: usize) -> Load<()> {
        if n > MAX_IMPORT_ELEMENTS - self.placed {
            return Err(too_large(&format!("3MF file '{}'", self.path)));
        }
        self.placed += n;
        Ok(())
    }
    /// Each mesh placed is a solid of its own.
    fn place(&mut self, mesh: &LoadedMesh, m: &Affine3) -> Load<()> {
        self.count(mesh.tris.len())?;
        let mut tris = mesh.tris.clone();
        if m.mirrors() {
            tris.iter_mut().for_each(|t| t.swap(1, 2)); // so that it stays right side out
        }
        let verts = mesh.verts.iter().map(|v| m.apply(v)).collect();
        append_welded(&mut self.out, &LoadedMesh { verts, tris, warnings: vec![] })
    }
    fn place_instance(&mut self, i: &Instance, m: &Affine3, depth: usize) -> Load<()> {
        self.load_part(&i.part)?;
        let key = (i.part.clone(), i.object_id.clone());
        let Some(object) = self.objects.get(&key).cloned() else {
            let of = if i.part.is_empty() { String::new() } else { format!(" of {}", i.part) };
            return Err(format!("3MF file '{}': object {}{of} is used but never defined", self.path, i.object_id));
        };
        if depth > 64 {
            return Err(format!("3MF file '{}': components nest more than 64 deep (a cycle?)", self.path));
        }
        self.count(1)?;
        if let Some(mesh) = &object.mesh {
            self.place(mesh, m)?;
        }
        for c in &object.components {
            self.place_instance(c, &m.after(&c.transform), depth + 1)?;
        }
        Ok(())
    }
}
fn three_mf_mesh(body: &str) -> Load {
    let mut mesh = LoadedMesh::default();
    for (_, tag) in start_tags(body, "vertex") {
        let at = |name| stod(number_attr(tag, name)).map(|n| n.0);
        mesh.verts.push([at("x")?, at("y")?, at("z")?]);
    }
    for (_, tag) in start_tags(body, "triangle") {
        let at = |name| stoi(number_attr(tag, name)).map(|n| n.0);
        mesh.tris.push([at("v1")?, at("v2")?, at("v3")?]);
    }
    Ok(mesh)
}

/// Places what <build> lists, with the transforms of every level. Not as OpenSCAD does it: that
/// applies a component's transform on the wrong side of its item's and moves the object up by 1.
/// A file that lists nothing gives all its mesh objects as they are.
pub fn load_three_mf(path: &str) -> Load {
    let mut file = ThreeMf {
        path,
        objects: HashMap::new(),
        loaded_parts: HashSet::new(),
        root_ids: vec![],
        items: vec![],
        placed: 0,
        out: LoadedMesh::default(),
    };
    file.load_part("")?;
    if file.items.is_empty() {
        for id in std::mem::take(&mut file.root_ids) {
            let object = file.objects[&(String::new(), id)].clone();
            if let Some(mesh) = &object.mesh {
                file.place(mesh, &IDENTITY)?;
            }
        }
    }
    for item in std::mem::take(&mut file.items) {
        let item = item?;
        file.place_instance(&item, &item.transform, 0)?;
    }
    Ok(file.out)
}
