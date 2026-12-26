//! 3MF: XML in a ZIP archive, with colours by triangle.

use super::mesh_formats::{channel, xml_escape};
use super::number::g6;
use super::split::ExportObject;
use super::{index_of, NO_GEOMETRY};
use crate::colored_body::Rgba;
use crate::zip_stored::{write_deflate_zip, ZipEntry};
use std::collections::BTreeMap;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;
const RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
const MODEL_START: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"><resources>"#;

fn hex_color(c: &Rgba) -> String {
    let [r, g, b, a] = c.map(channel);
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

/// The colours of the object as a group of id `color_id`, then its mesh.
fn mesh_object(o: &ExportObject, color_id: usize, object_id: usize) -> String {
    let mut palette = vec![];
    if o.tri_colors.is_empty() {
        palette.push(hex_color(&o.color));
    }
    let of_triangle: Vec<usize> = o.tri_colors.iter().map(|c| index_of(&mut palette, hex_color(c))).collect();
    let mut out = format!(r#"<m:colorgroup id="{color_id}">"#);
    for color in palette {
        out += &format!(r#"<m:color color="{color}"/>"#);
    }
    out += &format!(r#"</m:colorgroup><object id="{object_id}" type="model""#);
    if !o.name.is_empty() {
        out += &format!(r#" name="{}""#, xml_escape(&o.name));
    }
    out += &format!(r#" pid="{color_id}" pindex="0"><mesh><vertices>"#);
    for v in o.verts.chunks_exact(3) {
        out += &format!(r#"<vertex x="{}" y="{}" z="{}"/>"#, g6(v[0]), g6(v[1]), g6(v[2]));
    }
    out += "</vertices><triangles>";
    for (i, t) in o.tris.chunks_exact(3).enumerate() {
        out += &format!(r#"<triangle v1="{}" v2="{}" v3="{}""#, t[0], t[1], t[2]);
        if let Some(color) = of_triangle.get(i) {
            out += &format!(r#" pid="{color_id}" p1="{color}""#);
        }
        out += "/>";
    }
    out + "</triangles></mesh></object>"
}

/// An object with owners is a component of the part they name; only the outermost parts are placed.
pub fn write_three_mf(path: &str, objects: &[ExportObject]) -> Result<(), String> {
    let (mut resources, mut build) = (String::new(), String::new());
    let mut next_id = 1;
    let mut new_id = || {
        next_id += 1;
        next_id - 1
    };
    // By the names that lead to a part: the ids of its components. And every such part, as they come.
    let mut components: BTreeMap<&[String], Vec<usize>> = BTreeMap::new();
    let mut groups: Vec<&[String]> = vec![];
    let mut nested = vec![];
    for o in objects.iter().filter(|o| o.tris.len() >= 3) {
        let (color_id, id) = (new_id(), new_id());
        resources += &mesh_object(o, color_id, id);
        if o.owners.is_empty() {
            build += &format!(r#"<item objectid="{id}"/>"#);
            continue;
        }
        components.entry(&o.owners).or_default().push(id);
        nested.push((&o.owners[0], id, &o.name));
        for n in 1..=o.owners.len() {
            index_of(&mut groups, &o.owners[..n]);
        }
    }
    if resources.is_empty() {
        return Err(NO_GEOMETRY.into());
    }
    // Deepest first: an object must come before what it is a component of.
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let mut settings = String::new();
    for g in groups {
        let id = new_id();
        let (name, outer) = g.split_last().unwrap();
        let name = xml_escape(name);
        resources += &format!(r#"<object id="{id}" type="model" name="{name}"><components>"#);
        for c in &components[g] {
            resources += &format!(r#"<component objectid="{c}"/>"#);
        }
        resources += "</components></object>";
        if !outer.is_empty() {
            components.entry(outer).or_default().push(id);
            continue;
        }
        build += &format!(r#"<item objectid="{id}"/>"#);
        // OrcaSlicer and Bambu Studio take the names of components from this file alone.
        settings += &format!("  <object id=\"{id}\">\n    <metadata key=\"name\" value=\"{name}\"/>\n");
        for (_, part, name) in nested.iter().filter(|p| *p.0 == g[0]) {
            let name = xml_escape(name);
            settings += &format!("    <part id=\"{part}\" subtype=\"normal_part\">\n");
            settings += &format!("      <metadata key=\"name\" value=\"{name}\"/>\n    </part>\n");
        }
        settings += "  </object>\n";
    }
    let model = format!("{MODEL_START}{resources}</resources><build>{build}</build></model>");
    let entry = |name: &str, text: String| ZipEntry { name: name.into(), data: text.into_bytes() };
    let mut entries = vec![
        entry("[Content_Types].xml", CONTENT_TYPES.into()),
        entry("_rels/.rels", RELATIONSHIPS.into()),
        entry("3D/3dmodel.model", model),
    ];
    if !settings.is_empty() {
        let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n{settings}</config>\n");
        entries.push(entry("Metadata/model_settings.config", text));
    }
    write_deflate_zip(path, &entries)
}
