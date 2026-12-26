//! The model cut into objects that never overlap, for the formats that hold several.
//!
//! The top level of a script is one union, so parts are united, never put side by side: two that touch
//! would each bring the shared face. There is one object for each colour, and where colours overlap,
//! the later one owns the shared volume. Pieces that do not touch stay one object unless asked.

use super::{positions, top_level_dimension, NOT_3D};
use crate::colored_body::*;
use crate::csg_generate::reserve_id;
use crate::geom::*;
use crate::welded_union::union_welded;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Of geometry without a color().
pub const DEFAULT_EXPORT_COLOR: Rgba = [0.8, 0.8, 0.8, 1.0];

#[derive(Clone, Debug)]
pub struct ExportObject {
    /// x, y, z of each vertex.
    pub verts: Vec<f32>,
    pub tris: Vec<u32>,
    pub color: Rgba,
    /// One per triangle, or empty when `color` is that of all.
    pub tri_colors: Vec<Rgba>,
    /// That of its export_as(), numbered when the part is several objects; empty without one.
    pub name: String,
    /// The names of the parts it is in, outermost first. Only 3MF writes them.
    pub owners: Vec<String>,
}
impl Default for ExportObject {
    fn default() -> Self {
        ExportObject {
            verts: vec![],
            tris: vec![],
            color: DEFAULT_EXPORT_COLOR,
            tri_colors: vec![],
            name: String::new(),
            owners: vec![],
        }
    }
}
impl ExportObject {
    fn new(mesh: &MeshGL) -> ExportObject {
        ExportObject { verts: positions(mesh).collect(), tris: mesh.tri_verts.clone(), ..Default::default() }
    }
    fn path(&self) -> Vec<String> {
        [&self.owners[..], std::slice::from_ref(&self.name)].concat()
    }
}

type IdColors = HashMap<u32, Rgba>;

struct Part {
    solid: Solid,
    color: Option<Rgba>,
    tri_colors: Vec<Rgba>,
    /// The colour of each mesh id, set for a part with colours by triangle.
    id_colors: IdColors,
    name: Option<String>,
    owners: Vec<String>,
}

/// Parts with the same key become one object.
#[derive(Clone, PartialEq)]
struct Key {
    name: Option<String>,
    owners: Vec<String>,
    color: KeyColor,
}
#[derive(Clone, PartialEq)]
enum KeyColor {
    Ignored,
    One(Option<Rgba>),
    /// Coloured by triangle: the part of this number stays apart from all others.
    Many(usize),
}

struct Group {
    key: Key,
    solids: Vec<Solid>,
    color: Option<Rgba>,
    id_colors: IdColors,
}

/// A file has no theme, so what stands for a theme's colour becomes a colour.
fn resolve_theme_colors(colors: &[Rgba]) -> Vec<Rgba> {
    let resolve = |c: &Rgba| match *c {
        THEME_BODY_COLOR => DEFAULT_GEOMETRY_COLOR,
        THEME_CUT_COLOR => CUT_FACE_COLOR,
        c => c,
    };
    colors.iter().map(resolve).collect()
}

/// The triangles sorted into one run per colour, each with a new mesh id that `id_colors` knows. The
/// ids say what colour a triangle has after any operation, which mixes the triangles.
fn tag_runs_by_color(solid: &Solid, tri_colors: &[Rgba], base: Rgba, id_colors: &mut IdColors) -> Solid {
    let mut mesh = solid.get_mesh_gl64(-1);
    let n = mesh.tri_verts.len() / 3;
    let (mut colors, mut groups): (Vec<Rgba>, Vec<Vec<usize>>) = (vec![], vec![]);
    for t in 0..n {
        let color = if tri_colors.len() == n { tri_colors[t] } else { base };
        let g = super::index_of(&mut colors, color);
        groups.resize(colors.len(), vec![]);
        groups[g].push(t);
    }
    let mut tris = Vec::with_capacity(mesh.tri_verts.len());
    let (mut starts, mut ids, mut faces) = (vec![0], vec![], vec![]);
    for (color, group) in colors.into_iter().zip(groups) {
        let id = reserve_id();
        id_colors.insert(id, color);
        ids.push(id);
        for t in group {
            tris.extend_from_slice(&mesh.tri_verts[3 * t..][..3]);
            if mesh.face_id.len() == n {
                faces.push(mesh.face_id[t]);
            }
        }
        starts.push(tris.len() as u64);
    }
    mesh.tri_verts = tris;
    mesh.run_index = starts;
    mesh.run_original_id = ids;
    mesh.run_transform.clear();
    mesh.run_flags.clear();
    mesh.face_id = faces;
    mesh.halfedge_tangent.clear();
    Solid::from_mesh64(&mesh)
}
/// The colour of each triangle, by its mesh id. A face that a cut made has `fallback`.
fn run_colors(mesh: &MeshGL, id_colors: &IdColors, fallback: Rgba) -> Vec<Rgba> {
    let mut colors = vec![fallback; mesh.tri_verts.len() / 3];
    for (run, id) in mesh.run_index.windows(2).zip(&mesh.run_original_id) {
        let Some(&color) = id_colors.get(id) else { continue };
        let end = (run[1] as usize / 3).min(colors.len());
        let start = (run[0] as usize / 3).min(end);
        colors[start..end].fill(color);
    }
    colors
}
fn all_one(colors: &[Rgba]) -> bool {
    colors.iter().all(|c| *c == colors[0])
}

/// What a near copy of a body leaves of it: a closed sheet of no thickness.
fn is_sliver(s: &Solid) -> bool {
    // ponytail: a fixed 1e-6 units; such sheets measure about 1e-10, and a printable wall 0.1 mm.
    let area = s.surface_area();
    area > 0.0 && 2.0 * s.volume().abs() / area < 1e-6
}
fn boxes_overlap(a: &Box3, b: &Box3) -> bool {
    !(a.max.x < b.min.x
        || b.max.x < a.min.x
        || a.max.y < b.min.y
        || b.max.y < a.min.y
        || a.max.z < b.min.z
        || b.max.z < a.min.z)
}

/// A named part is one object even when a body in it is coloured by triangle, as the cut faces of a
/// difference() are: its bodies are united, and each triangle keeps its colour.
fn merge_named_parts(parts: Vec<Part>) -> Vec<Part> {
    let mut rest: Vec<Option<Part>> = parts.into_iter().map(Some).collect();
    let mut merged = vec![];
    for i in 0..rest.len() {
        let Some(first) = rest[i].take() else { continue };
        let same = |p: &Part| first.name.is_some() && p.name == first.name && p.owners == first.owners;
        let others: Vec<usize> = (i + 1..rest.len()).filter(|&j| rest[j].as_ref().is_some_and(same)).collect();
        let by_triangle = |j: &usize| rest[*j].as_ref().is_some_and(|p| !p.tri_colors.is_empty());
        if others.is_empty() || first.tri_colors.is_empty() && !others.iter().any(by_triangle) {
            merged.push(first);
            continue;
        }
        let mut id_colors = IdColors::new();
        let mut tag = |p: &Part| {
            tag_runs_by_color(&p.solid, &p.tri_colors, p.color.unwrap_or(DEFAULT_GEOMETRY_COLOR), &mut id_colors)
        };
        let mut tagged = vec![tag(&first)];
        tagged.extend(others.iter().filter_map(|&j| rest[j].take()).map(|p| tag(&p)));
        let mut part = Part { solid: Solid::batch(OpType::Add, tagged), tri_colors: vec![], ..first };
        let colors = run_colors(&part.solid.get_mesh_gl(-1), &id_colors, DEFAULT_GEOMETRY_COLOR);
        if colors.is_empty() {
            continue;
        }
        if all_one(&colors) {
            part.color = Some(colors[0]);
        } else {
            part.tri_colors = colors;
        }
        merged.push(part);
    }
    merged
}

/// Gives each part its volume, less what later parts of another key own.
fn claim_volumes(parts: Vec<Part>, split_colors: bool) -> Vec<Group> {
    let key = |(i, p): (usize, &Part)| Key {
        name: p.name.clone(),
        owners: p.owners.clone(),
        color: match (split_colors, p.tri_colors.is_empty()) {
            (false, _) => KeyColor::Ignored,
            (true, true) => KeyColor::One(p.color),
            (true, false) => KeyColor::Many(i),
        },
    };
    let keys: Vec<Key> = parts.iter().enumerate().map(key).collect();
    let boxes: Vec<Box3> = parts.iter().map(|p| p.solid.bounding_box()).collect();
    let mut owned: Vec<Solid> = vec![];
    for (n, p) in parts.iter().enumerate() {
        // Only what reaches this part: cutting by all later ones at once is quadratic, and even a cut
        // that removes nothing mixes the triangles.
        let blocks = |m: &usize| keys[*m] != keys[n] && boxes_overlap(&boxes[n], &boxes[*m]);
        let blockers: Vec<Solid> = (n + 1..parts.len()).filter(blocks).map(|m| parts[m].solid.clone()).collect();
        owned.push(match blockers.is_empty() {
            true => p.solid.clone(),
            false => p.solid.clone().minus(&Solid::batch(OpType::Add, blockers)),
        });
    }
    let one_key = keys.iter().all(|k| *k == keys[0]);
    let mut groups: Vec<Group> = vec![];
    for ((solid, part), key) in owned.into_iter().zip(parts).zip(keys) {
        if !one_key && (solid.is_empty() || is_sliver(&solid)) {
            continue;
        }
        match groups.iter_mut().find(|g| g.key == key) {
            Some(g) => g.solids.push(solid),
            None => groups.push(Group { key, solids: vec![solid], color: part.color, id_colors: part.id_colors }),
        }
    }
    groups
}

fn write_group(g: Group, split_components: bool, out: &mut Vec<ExportObject>) {
    let mut solids = g.solids;
    let solid = if solids.len() == 1 { solids.pop().unwrap() } else { union_welded(solids) };
    let mut pieces: Vec<Solid> =
        if split_components { solid.decompose().into_iter().map(Solid::from).collect() } else { vec![] };
    if pieces.is_empty() {
        pieces.push(solid);
    }
    for piece in pieces.iter().filter(|p| !p.is_empty() && !is_sliver(p)) {
        let mesh = piece.get_mesh_gl(-1);
        if mesh.tri_verts.is_empty() {
            continue;
        }
        let mut o = ExportObject::new(&mesh);
        o.color = g.color.unwrap_or(DEFAULT_EXPORT_COLOR);
        if !g.id_colors.is_empty() {
            let colors = run_colors(&mesh, &g.id_colors, g.color.unwrap_or(DEFAULT_GEOMETRY_COLOR));
            if all_one(&colors) {
                o.color = colors[0];
            } else {
                o.tri_colors = colors;
            }
        }
        o.name = g.key.name.clone().unwrap_or_default();
        o.owners = g.key.owners.clone();
        out.push(o);
    }
}

fn settle_names(objects: &mut [ExportObject]) {
    let named = |o: &&mut ExportObject| !o.name.is_empty();
    // 3MF has no object with both a mesh and components: the own geometry of a part with parts in it
    // becomes one of those.
    let groups: HashSet<Vec<String>> =
        objects.iter().flat_map(|o| (1..=o.owners.len()).map(|n| o.owners[..n].to_vec())).collect();
    for o in objects.iter_mut().filter(named) {
        if groups.contains(&o.path()) {
            o.owners.push(o.name.clone());
        }
    }
    // A part that came out as several objects has them numbered.
    let mut count: BTreeMap<Vec<String>, (usize, usize)> = BTreeMap::new();
    for o in objects.iter_mut().filter(named) {
        count.entry(o.path()).or_default().0 += 1;
    }
    for o in objects.iter_mut().filter(named) {
        let (total, seen) = count.get_mut(&o.path()).unwrap();
        if *total > 1 {
            *seen += 1;
            o.name += &format!("_{seen}");
        }
    }
}

/// The objects, and the numbers of the bodies that are open surfaces. Those take part in no union: each
/// keeps its triangles and is an object of its own.
pub fn split_bodies_for_export(
    bodies: &[ColoredBody],
    split_components: bool,
    split_colors: bool,
) -> Result<(Vec<ExportObject>, Vec<usize>), String> {
    if top_level_dimension(bodies) == Some(2) {
        return Err(NOT_3D.into());
    }
    let (mut parts, mut loose, mut open) = (vec![], vec![], vec![]);
    for (i, b) in bodies.iter().enumerate().filter(|(_, b)| !b.is_modifier_ghost() && !b.flat_preview) {
        let tri_colors = b.tri_colors.as_deref().map(resolve_theme_colors).unwrap_or_default();
        let owners = b.export_owners.clone();
        if let Some(raw) = &b.raw_mesh {
            if !raw.tri_verts.is_empty() {
                let color = b.color.unwrap_or(DEFAULT_EXPORT_COLOR);
                let name = b.export_name.clone().unwrap_or_default();
                loose.push(ExportObject { color, tri_colors, name, owners, ..ExportObject::new(raw) });
                open.push(i + 1);
            }
        } else if let Some(solid) = b.body.clone().filter(|s| !s.is_empty()) {
            let name = b.export_name.clone();
            parts.push(Part { solid, color: b.color, tri_colors, id_colors: IdColors::new(), name, owners });
        }
    }
    let mut parts = merge_named_parts(parts);
    if split_colors {
        for p in parts.iter_mut().filter(|p| !p.tri_colors.is_empty()) {
            let base = p.color.unwrap_or(DEFAULT_GEOMETRY_COLOR);
            p.solid = tag_runs_by_color(&p.solid, &p.tri_colors, base, &mut p.id_colors);
        }
    }
    let mut out = vec![];
    for g in claim_volumes(parts, split_colors) {
        write_group(g, split_components, &mut out);
    }
    out.extend(loose);
    settle_names(&mut out);
    Ok((out, open))
}
