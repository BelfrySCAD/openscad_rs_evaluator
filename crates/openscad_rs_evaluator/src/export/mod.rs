//! Writes a model to a file. The extension says which format, unless the options do.

mod flat;
mod mesh_formats;
mod number;
mod pdf;
mod pov;
mod split;
mod three_mf;

pub use flat::{write_dxf, write_svg, ExportSvgOptions};
pub use mesh_formats::{write_amf, write_obj, write_ply, write_stl, write_vrml, write_x3d};
pub use pdf::{orientation_from_name, paper_from_name, write_pdf, ExportPdfOptions, Orientation, Paper};
pub use pov::{write_pov, ExportPovCamera};
pub use split::{split_bodies_for_export, ExportObject, DEFAULT_EXPORT_COLOR};
pub use three_mf::write_three_mf;

use crate::colored_body::ColoredBody;
use crate::csg_node::CsgRef;
use crate::export_csg::write_csg;
use crate::geom::MeshGL;
use crate::mesh_check::{check_mesh, strip_slivers};
use crate::welded_union::union_welded;

const NO_GEOMETRY: &str = "No geometry to export";
const NOT_2D: &str = "Current top level object is not a 2D object.";
const NOT_3D: &str = "Current top level object is not a 3D object.";

pub const EXPORT_EXTENSIONS: [&str; 13] = [
    ".3mf", ".amf", ".csg", ".dxf", ".pdf", ".stl", ".obj", ".off", ".ply", ".pov", ".svg", ".wrl", ".x3d",
];

#[derive(Clone)]
pub struct ExportOptions<'a> {
    /// With or without its dot. Empty: the path says it.
    pub format: String,
    /// For .stl, which is binary otherwise.
    pub ascii_stl: bool,
    /// Takes faces without area out of a .stl or .off file. Slicers discard them, which leaves holes.
    pub strip_slivers: bool,
    /// Every separate piece becomes an object of its own, in the formats that hold several.
    pub split_components: bool,
    /// Every colour becomes an object of its own, for a print in several materials. Without it the
    /// parts are welded into one solid.
    pub split_colors: bool,
    pub svg: ExportSvgOptions,
    pub pdf: ExportPdfOptions,
    /// For .pov: without a camera the scene is framed from the model's bounds.
    pub pov_camera: Option<ExportPovCamera>,
    /// The tree the bodies came from. A .csg file needs it.
    pub csg_tree: Option<&'a [CsgRef]>,
}
impl Default for ExportOptions<'_> {
    fn default() -> Self {
        ExportOptions {
            format: String::new(),
            ascii_stl: false,
            strip_slivers: true,
            split_components: false,
            split_colors: true,
            svg: Default::default(),
            pdf: Default::default(),
            pov_camera: None,
            csg_tree: None,
        }
    }
}

/// A model with nothing in it is `None`; otherwise the first object with geometry decides.
fn dimension(b: &ColoredBody) -> Option<u8> {
    if b.is_modifier_ghost() {
        return None;
    }
    if b.section.as_ref().is_some_and(|s| !s.is_empty()) {
        return Some(2);
    }
    let solid = b.raw_mesh.as_ref().is_some_and(|m| !m.tri_verts.is_empty())
        || b.body.as_ref().is_some_and(|s| !s.is_empty());
    // A flat preview without a section is an empty one made thick.
    (solid && !b.flat_preview).then_some(3)
}
pub fn top_level_dimension(bodies: &[ColoredBody]) -> Option<u8> {
    bodies.iter().find_map(dimension)
}
/// A file holds only objects of the first one's dimension: says which are left out.
pub fn mixed_dimension_warnings(bodies: &[ColoredBody]) -> Vec<String> {
    let mut out = vec![];
    let Some(dim) = top_level_dimension(bodies) else { return out };
    for d in bodies.iter().filter_map(dimension).filter(|d| *d != dim) {
        if out.is_empty() {
            out.push("Mixing 2D and 3D objects is not supported".into());
        }
        out.push(format!("Ignoring {d}D child object for {dim}D operation"));
    }
    out
}
/// One message for each body that is no closed solid.
pub fn check_export_bodies(bodies: &[ColoredBody]) -> Vec<String> {
    let check = |(i, b): (usize, &ColoredBody)| {
        let body = b.body.as_ref().filter(|b| !b.is_empty())?;
        let d = check_mesh(&body.get_mesh_gl(-1));
        let text = || format!("part {} is not a closed manifold solid -- {}", i + 1, d.summary());
        (!d.ok()).then(text)
    };
    bodies.iter().enumerate().filter_map(check).collect()
}

/// The place of `item`, which is added if it is not there.
fn index_of<T: PartialEq>(list: &mut Vec<T>, item: T) -> usize {
    list.iter().position(|x| *x == item).unwrap_or_else(|| {
        list.push(item);
        list.len() - 1
    })
}

fn stride(mesh: &MeshGL) -> usize {
    if mesh.num_prop == 0 { 3 } else { mesh.num_prop as usize }
}
fn positions(mesh: &MeshGL) -> impl Iterator<Item = f32> + '_ {
    mesh.vert_properties.chunks_exact(stride(mesh)).flat_map(|v| v[..3].iter().copied())
}
/// The meshes one after the other, with nothing but positions.
fn join_meshes<'a>(meshes: impl IntoIterator<Item = &'a MeshGL>) -> MeshGL {
    let mut out = MeshGL { num_prop: 3, ..Default::default() };
    for m in meshes {
        let offset = out.vert_properties.len() as u32 / 3;
        out.vert_properties.extend(positions(m));
        out.tri_verts.extend(m.tri_verts.iter().map(|i| i + offset));
    }
    out
}
/// All 3D geometry as one mesh, and the numbers of the parts that are open. Solids are united: side by
/// side, two that touch would each bring the shared face. An open surface cannot be, and is added as it is.
fn merge_bodies(bodies: &[ColoredBody]) -> (MeshGL, Vec<usize>) {
    let (mut solids, mut loose, mut open) = (vec![], vec![], vec![]);
    for (i, b) in bodies.iter().enumerate().filter(|(_, b)| !b.is_modifier_ghost()) {
        if let Some(raw) = &b.raw_mesh {
            if !raw.tri_verts.is_empty() {
                loose.push(&**raw);
                open.push(i + 1);
            }
        } else if !b.flat_preview && b.section.is_none() {
            solids.extend(b.body.clone().filter(|s| !s.is_empty()));
        }
    }
    let united = (!solids.is_empty()).then(|| union_welded(solids).get_mesh_gl(-1));
    (join_meshes(united.iter().chain(loose)), open)
}

/// A mesh file holds single precision, where a larger coordinate is infinite.
fn refuse_infinite(coords: &[f32]) -> Result<(), String> {
    let finite = coords.iter().all(|c| c.is_finite());
    finite.then_some(()).ok_or("The model is too large to export: a coordinate is past 3.4e38".into())
}

/// Lower case, with its dot; empty when the file name has none.
fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rfind('.').map_or(String::new(), |dot| name[dot..].to_ascii_lowercase())
}

/// The result is what to warn about. Nothing is held back for being no closed solid: an open surface
/// may be meant.
pub fn export_model(path: &str, bodies: &[ColoredBody], opts: &ExportOptions) -> Result<Vec<String>, String> {
    let mut ext = if opts.format.is_empty() { extension(path) } else { opts.format.clone() };
    if !ext.is_empty() && !ext.starts_with('.') {
        ext.insert(0, '.');
    }
    if !EXPORT_EXTENSIONS.contains(&&*ext) {
        return Err(format!("Unsupported export format '{ext}'"));
    }
    let Some(dimension) = top_level_dimension(bodies) else {
        let flat = matches!(&*ext, ".svg" | ".pdf" | ".dxf");
        return Err(if flat { NOT_2D } else { "Current top level object is empty." }.into());
    };
    let mut warnings = mixed_dimension_warnings(bodies);
    match &*ext {
        ".csg" => {
            let tree = opts.csg_tree.ok_or("A .csg export needs the CSG tree the model was built from")?;
            return write_csg(path, tree);
        }
        ".pdf" => {
            warnings.extend(write_pdf(path, bodies, &opts.pdf)?);
            return Ok(warnings);
        }
        ".dxf" => return write_dxf(path, bodies).map(|()| warnings),
        ".svg" => return write_svg(path, bodies, &opts.svg).map(|()| warnings),
        _ => {}
    }
    if dimension == 2 {
        return Err(NOT_3D.into());
    }
    let open_warning = |n: usize| {
        format!("part {n} is not a closed solid; its surface is written as-is, and most slicers will reject it.")
    };
    if matches!(&*ext, ".stl" | ".off") {
        let (mut mesh, open) = merge_bodies(bodies);
        refuse_infinite(&mesh.vert_properties)?;
        warnings.extend(open.into_iter().map(open_warning));
        if opts.strip_slivers {
            let (stripped, report) = strip_slivers(&mesh);
            if report.removed > 0 {
                warnings.push(format!("removed {} zero-area face(s) before writing.", report.removed));
                mesh = stripped;
            }
        }
        if mesh.tri_verts.is_empty() {
            return Err(NO_GEOMETRY.into());
        }
        let d = check_mesh(&mesh);
        if !d.ok() {
            warnings.push(format!("exported mesh {}", d.summary()));
        }
        match &*ext {
            ".off" => mesh_formats::write_off(path, &mesh)?,
            _ => mesh_formats::write_stl_mesh(path, &mesh, opts.ascii_stl)?,
        }
        return Ok(warnings);
    }

    warnings.extend(check_export_bodies(bodies));
    let (objects, open) = split_bodies_for_export(bodies, opts.split_components, opts.split_colors)?;
    warnings.extend(open.into_iter().map(open_warning));
    if objects.is_empty() {
        return Err(NO_GEOMETRY.into());
    }
    objects.iter().try_for_each(|o| refuse_infinite(&o.verts))?;
    match &*ext {
        ".3mf" => write_three_mf(path, &objects),
        ".amf" => write_amf(path, &objects),
        ".obj" => write_obj(path, &objects),
        ".ply" => write_ply(path, &objects),
        ".pov" => write_pov(path, &objects, opts.pov_camera.as_ref()),
        ".wrl" => write_vrml(path, &objects),
        _ => write_x3d(path, &objects),
    }?;
    Ok(warnings)
}
