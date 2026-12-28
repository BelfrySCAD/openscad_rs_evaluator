//! The mesh formats that are a plain file: STL, OFF, OBJ, PLY, VRML, X3D and AMF.

use super::number::{g6, g6s};
use super::split::ExportObject;
use super::{index_of, join_meshes, NO_GEOMETRY};
use crate::colored_body::{ColoredBody, Rgba};
use crate::geom::MeshGL;
use crate::welded_union::union_welded;
use crate::zip_stored::write_file;

pub(super) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// 0 to 255.
pub(super) fn channel(c: f32) -> u8 {
    (c * 255.0).round().clamp(0.0, 255.0) as u8
}
/// "1 2 3", each with `offset` added.
fn indices(tri: &[u32], offset: usize) -> String {
    tri.iter().map(|&i| (i as usize + offset).to_string()).collect::<Vec<_>>().join(" ")
}

// --- one mesh, no colour ---

/// Every body united, `%` ones too.
pub fn write_stl(path: &str, bodies: &[ColoredBody]) -> Result<(), String> {
    let solids: Vec<_> = bodies.iter().filter_map(|b| b.body.clone()).filter(|s| !s.is_empty()).collect();
    let mesh = join_meshes([&union_welded(solids).get_mesh_gl(-1)]);
    if mesh.tri_verts.is_empty() {
        return Err(NO_GEOMETRY.into());
    }
    write_stl_mesh(path, &mesh, false)
}

fn normal([a, b, c]: [[f32; 3]; 3]) -> [f32; 3] {
    let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let (u, v) = (sub(b, a), sub(c, a));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len <= 0.0 { [0.0; 3] } else { n.map(|x| x / len) }
}
/// `mesh` has positions only.
pub(super) fn write_stl_mesh(path: &str, mesh: &MeshGL, ascii: bool) -> Result<(), String> {
    let corner = |i: u32| -> [f32; 3] { mesh.vert_properties[i as usize * 3..][..3].try_into().unwrap() };
    let triangles = mesh.tri_verts.chunks_exact(3).map(|t| [corner(t[0]), corner(t[1]), corner(t[2])]);
    if ascii {
        let mut out = String::from("solid OpenSCAD_Model\n");
        for t in triangles {
            out += &format!("  facet normal {}\n    outer loop\n", g6s(&normal(t)));
            for v in &t {
                out += &format!("      vertex {}\n", g6s(v));
            }
            out += "    endloop\n  endfacet\n";
        }
        out += "endsolid OpenSCAD_Model\n";
        return write_file(path, out.as_bytes());
    }
    let mut out = vec![0; 80];
    out.extend((triangles.len() as u32).to_le_bytes());
    for t in triangles {
        for x in normal(t).iter().chain(t.iter().flatten()) {
            out.extend(x.to_le_bytes());
        }
        out.extend([0; 2]);
    }
    write_file(path, &out)
}
/// `mesh` has positions only.
pub(super) fn write_off(path: &str, mesh: &MeshGL) -> Result<(), String> {
    let mut out = format!("OFF\n{} {} 0\n", mesh.vert_properties.len() / 3, mesh.tri_verts.len() / 3);
    for v in mesh.vert_properties.chunks_exact(3) {
        out += &format!("{}\n", g6s(v));
    }
    for t in mesh.tri_verts.chunks_exact(3) {
        out += &format!("3 {}\n", indices(t, 0));
    }
    write_file(path, out.as_bytes())
}

// --- several objects, with colours ---

/// OBJ knows no colours: `usemtl` names a material of a .mtl file, which is written beside it.
pub fn write_obj(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let name_at = path.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let stem_end = path[name_at..].rfind('.').map_or(path.len(), |i| name_at + i);
    let mtl_path = format!("{}.mtl", &path[..stem_end]);

    let mut materials: Vec<Rgba> = vec![];
    let mut out = String::new();
    let mut offset = 1; // counts from 1, through all objects
    for (i, o) in objects.iter().enumerate() {
        // Readers split a name at white space.
        let is_space = |c: char| matches!(c, ' ' | '\t'..='\r');
        let name = if o.name.is_empty() { format!("object_{}", i + 1) } else { o.name.replace(is_space, "_") };
        out += &format!("o {name}\n");
        for v in o.verts.chunks_exact(3) {
            out += &format!("v {}\n", g6s(v));
        }
        let mut current = None;
        if o.tri_colors.is_empty() {
            current = Some(index_of(&mut materials, o.color));
            out += &format!("usemtl color_{}\n", index_of(&mut materials, o.color) + 1);
        }
        for (t, tri) in o.tris.chunks_exact(3).enumerate() {
            if let Some(color) = o.tri_colors.get(t) {
                let material = Some(index_of(&mut materials, *color));
                if material != current {
                    out += &format!("usemtl color_{}\n", index_of(&mut materials, *color) + 1);
                    current = material;
                }
            }
            out += &format!("f {}\n", indices(tri, offset));
        }
        out += "\n";
        offset += o.verts.len() / 3;
    }
    if materials.is_empty() {
        return write_file(path, out.as_bytes());
    }
    write_file(path, format!("mtllib {}\n\n{out}", &mtl_path[name_at..]).as_bytes())?;

    let mut mtl = String::new();
    for (i, c) in materials.iter().enumerate() {
        let c = c.map(|c| c.clamp(0.0, 1.0));
        mtl += &format!("newmtl color_{}\nKd {}\n", i + 1, g6s(&c[..3]));
        if c[3] < 1.0 {
            mtl += &format!("d {}\n", g6(c[3]));
        }
        mtl += "\n";
    }
    write_file(&mtl_path, mtl.as_bytes())
}

/// Binary, little-endian. PLY has colours by vertex and no objects, so an object coloured by triangle
/// gets three vertices of its own for each triangle.
pub fn write_ply(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let (mut verts, mut faces): (Vec<([f32; 3], Rgba)>, Vec<u32>) = (vec![], vec![]);
    for o in objects {
        let base = verts.len() as u32;
        let corner = |i: usize| -> [f32; 3] { o.verts[i * 3..][..3].try_into().unwrap() };
        if o.tri_colors.is_empty() {
            verts.extend((0..o.verts.len() / 3).map(|i| (corner(i), o.color)));
            faces.extend(o.tris.iter().map(|i| base + i));
        } else {
            let corners = o.tris.iter().enumerate();
            verts.extend(corners.map(|(k, &i)| (corner(i as usize), o.tri_colors[k / 3])));
            faces.extend(base..verts.len() as u32);
        }
    }
    let mut out = format!(
        "ply\nformat binary_little_endian 1.0\ncomment Written by BelfrySCAD\nelement vertex {}\n\
         property float x\nproperty float y\nproperty float z\n\
         property uchar red\nproperty uchar green\nproperty uchar blue\n\
         element face {}\nproperty list uchar int vertex_indices\nend_header\n",
        verts.len(),
        faces.len() / 3
    )
    .into_bytes();
    for (v, color) in &verts {
        out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        out.extend(color[..3].iter().map(|&c| channel(c)));
    }
    for t in faces.chunks_exact(3) {
        out.push(3);
        out.extend(t.iter().flat_map(|i| i.to_le_bytes()));
    }
    write_file(path, &out)
}

/// The different colours of an object coloured by triangle, and which of them each triangle has. Two
/// that differ only in alpha are one. Empty for an object in one colour.
fn face_colors(o: &ExportObject) -> (Vec<Rgba>, Vec<usize>) {
    let mut palette: Vec<Rgba> = vec![];
    let mut place = |c: &Rgba| {
        palette.iter().position(|p| p[..3] == c[..3]).unwrap_or_else(|| {
            palette.push(*c);
            palette.len() - 1
        })
    };
    let index = o.tri_colors.iter().map(&mut place).collect();
    (palette, index)
}

/// VRML97, a Shape for each object. Neither this nor X3D has alpha by triangle.
pub fn write_vrml(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let mut out = String::from("#VRML V2.0 utf8\n# Written by BelfrySCAD\n\n");
    for o in objects {
        let (palette, index) = face_colors(o);
        let transparency = 1.0 - o.color[3];
        out += "Shape {\n  appearance Appearance {\n    material Material {\n";
        out += &format!("      diffuseColor {}\n", g6s(&o.color[..3]));
        if transparency > 0.0 {
            out += &format!("      transparency {}\n", g6(transparency));
        }
        out += "    }\n  }\n  geometry IndexedFaceSet {\n    solid TRUE\n    coord Coordinate {\n      point [\n";
        for v in o.verts.chunks_exact(3) {
            out += &format!("        {},\n", g6s(v));
        }
        out += "      ]\n    }\n";
        if !palette.is_empty() {
            out += "    colorPerVertex FALSE\n    color Color {\n      color [\n";
            for c in &palette {
                out += &format!("        {},\n", g6s(&c[..3]));
            }
            out += "      ]\n    }\n    colorIndex [\n";
            for i in index {
                out += &format!("      {i},\n");
            }
            out += "    ]\n";
        }
        out += "    coordIndex [\n";
        for t in o.tris.chunks_exact(3) {
            out += &format!("      {} -1,\n", indices(t, 0));
        }
        out += "    ]\n  }\n}\n\n";
    }
    write_file(path, out.as_bytes())
}

/// The scene of `write_vrml`, as XML.
pub fn write_x3d(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE X3D PUBLIC \"ISO//Web3D//DTD X3D 3.3//EN\" \"https://www.web3d.org/specifications/x3d-3.3.dtd\">\n\
         <X3D profile=\"Interchange\" version=\"3.3\">\n  \
         <head>\n    <meta name=\"generator\" content=\"BelfrySCAD\" />\n  </head>\n  <Scene>\n",
    );
    for o in objects {
        let (palette, index) = face_colors(o);
        let transparency = 1.0 - o.color[3];
        let color = g6s(&o.color[..3]);
        out += &format!("    <Shape>\n      <Appearance>\n        <Material diffuseColor=\"{color}\"");
        if transparency > 0.0 {
            out += &format!(" transparency=\"{}\"", g6(transparency));
        }
        out += " />\n      </Appearance>\n      <IndexedFaceSet solid=\"true\"";
        if !palette.is_empty() {
            let index: Vec<String> = index.iter().map(usize::to_string).collect();
            out += &format!(" colorPerVertex=\"false\" colorIndex=\"{}\"", index.join(" "));
        }
        let faces: Vec<String> = o.tris.chunks_exact(3).map(|t| format!("{} -1", indices(t, 0))).collect();
        out += &format!(" coordIndex=\"{}\">\n", faces.join(" "));
        let points = g6s(&o.verts[..o.verts.len() / 3 * 3]);
        out += &format!("        <Coordinate point=\"{points}\" />\n");
        if !palette.is_empty() {
            let colors: Vec<String> = palette.iter().map(|c| g6s(&c[..3])).collect();
            out += &format!("        <Color color=\"{}\" />\n", colors.join(" "));
        }
        out += "      </IndexedFaceSet>\n    </Shape>\n";
    }
    out += "  </Scene>\n</X3D>\n";
    write_file(path, out.as_bytes())
}

/// AMF 1.1. Slicers read its colours by volume, not by triangle, so an object has a volume for each of
/// its colours. All objects share the materials. Ids count from 1.
pub fn write_amf(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let mut materials: Vec<Rgba> = vec![];
    let mut body = String::new();
    for (i, o) in objects.iter().enumerate() {
        let (palette, index) = face_colors(o);
        let mut volumes: Vec<(usize, Vec<&[u32]>)> = vec![];
        if palette.is_empty() {
            volumes.push((index_of(&mut materials, o.color), o.tris.chunks_exact(3).collect()));
        } else {
            volumes.extend(palette.iter().map(|c| (index_of(&mut materials, *c), vec![])));
            for (tri, v) in o.tris.chunks_exact(3).zip(index) {
                volumes[v].1.push(tri);
            }
        }
        body += &format!("  <object id=\"{}\">\n", i + 1);
        if !o.name.is_empty() {
            body += &format!("    <metadata type=\"name\">{}</metadata>\n", xml_escape(&o.name));
        }
        body += "    <mesh>\n      <vertices>\n";
        for v in o.verts.chunks_exact(3) {
            let (x, y, z) = (g6(v[0]), g6(v[1]), g6(v[2]));
            body += &format!("        <vertex><coordinates><x>{x}</x><y>{y}</y><z>{z}</z></coordinates></vertex>\n");
        }
        body += "      </vertices>\n";
        for (material, tris) in volumes.iter().filter(|v| !v.1.is_empty()) {
            body += &format!("      <volume materialid=\"{}\">\n", material + 1);
            for t in tris {
                let (a, b, c) = (t[0], t[1], t[2]);
                body += &format!("        <triangle><v1>{a}</v1><v2>{b}</v2><v3>{c}</v3></triangle>\n");
            }
            body += "      </volume>\n";
        }
        body += "    </mesh>\n  </object>\n";
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<amf unit=\"millimeter\" version=\"1.1\">\n  \
         <metadata type=\"cad\">BelfrySCAD</metadata>\n",
    );
    for (i, c) in materials.iter().enumerate() {
        let alpha = if c[3] < 1.0 { format!("<a>{}</a>", g6(c[3])) } else { String::new() };
        let (r, g, b) = (g6(c[0]), g6(c[1]), g6(c[2]));
        out += &format!("  <material id=\"{}\">\n", i + 1);
        out += &format!("    <color><r>{r}</r><g>{g}</g><b>{b}</b>{alpha}</color>\n  </material>\n");
    }
    write_file(path, (out + &body + "</amf>\n").as_bytes())
}
