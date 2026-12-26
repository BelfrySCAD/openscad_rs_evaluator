//! import() of meshes and JSON files, repair of meshes, and the readers of mesh files.

use crate::common::*;
use openscad_rs_evaluator::export::{export_model, ExportOptions};
use openscad_rs_evaluator::import_mesh::{load_obj, load_off, load_stl, load_three_mf, LoadedMesh};
use openscad_rs_evaluator::import_scene::{load_amf, load_vrml, load_x3d};
use openscad_rs_evaluator::zip_stored::{write_deflate_zip, write_stored_zip, ZipEntry};

/// What `import(file, args)` makes of a file with this content.
pub fn import_file(name: &str, content: impl AsRef<[u8]>, args: &str) -> Evaluated {
    let path = temp_path(name);
    std::fs::write(&path, content).unwrap();
    let e = eval_src(&format!("import(\"{path}\"{args});"));
    std::fs::remove_file(&path).unwrap();
    e
}
/// The ERROR line of an import of a file with this content.
pub fn failure_of(name: &str, content: impl AsRef<[u8]>) -> String {
    let path = temp_path(name);
    std::fs::write(&path, content).unwrap();
    let error = import_failure(&format!("import(\"{path}\");"));
    std::fs::remove_file(&path).unwrap();
    error
}
pub fn entry(name: &str, text: &str) -> ZipEntry {
    ZipEntry { name: name.into(), data: text.into() }
}
/// What a reader makes of a file with this content.
fn try_load<T>(load: impl Fn(&str) -> Result<T, String>, name: &str, text: impl AsRef<[u8]>) -> Result<T, String> {
    let path = temp_path(name);
    std::fs::write(&path, text).unwrap();
    let read = load(&path);
    std::fs::remove_file(&path).unwrap();
    read
}
pub fn load_text<T>(load: impl Fn(&str) -> Result<T, String>, name: &str, text: impl AsRef<[u8]>) -> T {
    try_load(load, name, text).unwrap()
}
/// "" when the file is read.
pub fn load_error<T>(load: impl Fn(&str) -> Result<T, String>, name: &str, text: impl AsRef<[u8]>) -> String {
    try_load(load, name, text).err().unwrap_or_default()
}

/// A cube of size 2 written by the exporter in the format that the name says.
fn write_cube_as(path: &str) {
    let e = eval_src("cube(2, center=true);");
    export_model(path, &e.bodies, &ExportOptions::default()).unwrap();
}
fn round_trip(name: &str) -> Evaluated {
    let path = temp_path(name);
    write_cube_as(&path);
    let e = eval_src(&format!("import(\"{path}\");"));
    std::fs::remove_file(&path).unwrap();
    e
}
fn value_of(code: &str) -> EvalResult<Value> {
    let (_, mut ev) = logged_ev();
    try_ev_expr(code, &mut ev)
}

// -- Module-context import() (geometry statement) --------------------------

#[test]
fn ImportModuleContext__StlRoundTripPreservesVolume() {
    let e = round_trip("cube.stl");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ImportModuleContext__ObjRoundTripPreservesVolume() {
    let e = round_trip("cube.obj");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ImportModuleContext__OffRoundTripPreservesVolume() {
    let e = round_trip("cube.off");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ImportModuleContext__ThreeMfRoundTripPreservesVolume() {
    let e = round_trip("cube.3mf");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

// The .3mf writeThreeMf() produces is DEFLATE-compressed, not stored. The
// round-trip test above passes either way -- the reader accepts both
// methods -- so without this a regression to STORED would show up only as
// files several times bigger than they need to be.
#[test]
fn ImportModuleContext__ThreeMfIsDeflateCompressed() {
    let path = &temp_path("cube_compressed.3mf");
    write_cube_as(path);
    let buf = std::fs::read(path).unwrap();
    std::fs::remove_file(path).unwrap();

    let u16_at = |at: usize| u16::from_le_bytes(buf[at..at + 2].try_into().unwrap());
    let u32_at = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
    let mut saw_model = false;
    for i in 0..buf.len().saturating_sub(45) {
        if !buf[i..].starts_with(b"PK\x01\x02") {
            continue;
        }
        let name = buf.get(i + 46..i + 46 + u16_at(i + 28) as usize).unwrap_or_default();
        if !String::from_utf8_lossy(name).contains("3dmodel.model") {
            continue;
        }
        saw_model = true;
        assert_eq!(u16_at(i + 10), 8, "3dmodel.model stored uncompressed");
        let (compressed, raw) = (u32_at(i + 20), u32_at(i + 24));
        assert!(compressed < raw, "compressed {compressed} vs raw {raw}");
    }
    assert!(saw_model, "no 3dmodel.model entry in the archive");
}

// -- AMF, X3D, VRML: the multi-object formats export writes ------------------

#[test]
fn ImportModuleContext__AmfRoundTripPreservesVolume() {
    let e = round_trip("cube.amf");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ImportModuleContext__X3dRoundTripPreservesVolume() {
    let e = round_trip("cube.x3d");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ImportModuleContext__VrmlRoundTripPreservesVolume() {
    let e = round_trip("cube.wrl");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

// A unit cube as six quads; the last polygon deliberately has no closing -1,
// which both specs allow.
const CUBE_POINTS: &str = "0 0 0, 1 0 0, 1 1 0, 0 1 0, 0 0 1, 1 0 1, 1 1 1, 0 1 1";
const CUBE_QUADS: &str = "0 3 2 1 -1 4 5 6 7 -1 0 1 5 4 -1 1 2 6 5 -1 2 3 7 6 -1 3 0 4 7";

/// The first solid that an import drew, and what it said.
struct Imported {
    /// 0 when nothing was drawn.
    volume: f64,
    bounds: Option<manifold_rust::types::Box>,
    messages: Vec<String>,
}
fn import_with(name: &str, text: impl AsRef<[u8]>, args: &str) -> Imported {
    let e = import_file(name, text, args);
    let solid = e.bodies.first().and_then(|b| b.body.as_ref());
    Imported {
        volume: solid.map_or(0.0, |s| s.volume()),
        bounds: solid.map(|s| s.bounding_box()),
        messages: e.messages(),
    }
}
fn import_text(name: &str, text: impl AsRef<[u8]>) -> Imported {
    import_with(name, text, "")
}
impl Imported {
    fn min_x(&self) -> f64 {
        self.bounds.as_ref().unwrap().min.x
    }
    fn max_x(&self) -> f64 {
        self.bounds.as_ref().unwrap().max.x
    }
}

// A cube scaled x2 and moved, the same cube USEd again under a 90-degree
// rotation, a tetrahedron written clockwise with ccw="false", and a Box
// primitive that is skipped with a warning. 8 + 1 + 4.5 = 13.5.
#[test]
fn ImportModuleContext__X3dAppliesTransformsDefUseAndCcw() {
    let x3d = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE X3D PUBLIC "ISO//Web3D//DTD X3D 3.3//EN" "x">
<X3D><Scene>
  <!-- <Shape> in a comment is not a shape -->
  <Transform translation="10 0 0" scale="2 2 2">
    <Shape DEF="CUBE">
      <IndexedFaceSet coordIndex="{CUBE_QUADS}"><Coordinate point="{CUBE_POINTS}"/></IndexedFaceSet></Shape>
  </Transform>
  <Transform translation="30 0 0" rotation="0 0 1 1.5707963267948966"><Shape USE="CUBE"/></Transform>
  <Shape><IndexedTriangleSet ccw="false" index="0 1 2 0 3 1 0 2 3 1 3 2">
    <Coordinate point="50 0 0, 53 0 0, 50 3 0, 50 0 3"/></IndexedTriangleSet></Shape>
  <Shape><Box size="4 4 4"/></Shape>
</Scene></X3D>"#
    );
    let r = import_text("hand.x3d", x3d);
    assert_near!(r.volume, 13.5, 1e-9);
    assert_near!(r.min_x(), 10, 1e-9);   // the scaled cube
    assert_near!(r.max_x(), 53, 1e-9);   // the tetrahedron
    assert!(any_contains(&r.messages, "skipped what is not a mesh: 1 Box"));
}

/// The unit cube as one VRML node.
fn wrl_cube(def: &str) -> String {
    format!(
        "{def}Shape {{ geometry IndexedFaceSet {{ coord Coordinate {{ point [ {CUBE_POINTS} ] }} \
         coordIndex [ {CUBE_QUADS} ] }} }}"
    )
}
// The same scene in VRML97, plus a PROTO, a ROUTE and comments the parser
// has to step over. The rotated cube spans x 29..30 -- 31 would mean the
// rotation was ignored.
#[test]
fn ImportModuleContext__VrmlAppliesTransformsAndSkipsProtoAndRoute() {
    let cube = wrl_cube("DEF CUBE ");
    let wrl = format!(
        "#VRML V2.0 utf8\n# a comment\nPROTO Unused [ field SFFloat x 1 ] {{ Group {{ }} }}\n\
         Transform {{ translation 10 0 0 scale 2 2 2 children [\n  {cube}\n] }}\n\
         Transform {{ translation 30 0 0 rotation 0 0 1 1.5707963267948966 children [ USE CUBE ] }}\n\
         Group {{ children [ Shape {{ geometry Sphere {{ radius 2 }} }} ] }}\nDEF T TimeSensor {{ }}\n\
         ROUTE T.fraction_changed TO T.set_startTime\n"
    );
    let r = import_text("hand.wrl", wrl);
    assert_near!(r.volume, 9.0, 1e-9);
    assert_near!(r.max_x(), 30, 1e-9);
    assert!(any_contains(&r.messages, "skipped what is not a mesh: 1 Sphere"));
}

#[test]
fn ImportModuleContext__VrmlIndexPastItsPointsErrors() {
    let text = "#VRML V2.0 utf8\nShape { geometry IndexedFaceSet { coord Coordinate { \
                point [ 0 0 0, 1 0 0, 0 1 0 ] } coordIndex [ 0 1 7 -1 ] } }\n";
    assert!(failure_of("bad.wrl", text).starts_with("ERROR: "));
}

/// The unit cube moved by `x`, as one X3D or VRML node.
fn x3d_cube_at(x: i32) -> String {
    format!(
        "<Transform translation=\"{x} 0 0\"><Shape><IndexedFaceSet coordIndex=\"{CUBE_QUADS}\">\
         <Coordinate point=\"{CUBE_POINTS}\"/></IndexedFaceSet></Shape></Transform>"
    )
}
fn wrl_cube_at(x: i32) -> String {
    format!("Transform {{ translation {x} 0 0 children [ {} ] }}\n", wrl_cube(""))
}

// Switch draws only its whichChoice child, and nothing at -1 (the default);
// LOD draws only its first level. Every child was imported before: 7 cubes.
// Here: Switch 1 -> the cube at 3; Switch -1 and a bare Switch -> nothing;
// LOD -> the cube at 9. Two cubes, x 3..10.
#[test]
fn ImportModuleContext__X3dSwitchAndLodImportOnlyTheSelectedChild() {
    let at = x3d_cube_at;
    let x3d = [
        "<X3D><Scene><Switch whichChoice=\"1\">",
        &(at(0) + &at(3)),
        "</Switch><Switch whichChoice=\"-1\">",
        &at(6),
        "</Switch><Switch>",
        &at(6),
        "</Switch><Switch whichChoice=\"5\">",
        &at(6),
        "</Switch><LOD>",
        &(at(9) + &at(12)),
        "</LOD></Scene></X3D>",
    ];
    let r = import_text("switch.x3d", x3d.concat());
    assert_near!(r.volume, 2.0, 1e-9);
    assert_near!(r.min_x(), 3, 1e-9);
    assert_near!(r.max_x(), 10, 1e-9);
}

#[test]
fn ImportModuleContext__VrmlSwitchAndLodImportOnlyTheSelectedChild() {
    let at = wrl_cube_at;
    let wrl = [
        "#VRML V2.0 utf8\nSwitch { whichChoice 1 choice [ ",
        &(at(0) + &at(3)),
        " ] }\nSwitch { whichChoice -1 choice [ ",
        &at(6),
        " ] }\nSwitch { choice [ ",
        &at(6),
        " ] }\nSwitch { whichChoice 5 choice [ ",
        &at(6),
        " ] }\nLOD { level [ ",
        &(at(9) + &at(12)),
        " ] }\n",
    ];
    let r = import_text("switch.wrl", wrl.concat());
    assert_near!(r.volume, 2.0, 1e-9);
    assert_near!(r.min_x(), 3, 1e-9);
    assert_near!(r.max_x(), 10, 1e-9);
}

// Prototypes are not expanded. An X3D ProtoDeclare's body is a template, so
// it is no longer imported as if it were geometry (it was: a cube at the
// origin), and the declaration and the instance are both reported.
#[test]
fn ImportModuleContext__X3dPrototypesAreSkippedWithAWarning() {
    let x3d = format!(
        "<X3D><Scene><ProtoDeclare name=\"Box1\"><ProtoInterface><field name=\"t\" type=\"SFVec3f\" \
         accessType=\"initializeOnly\" value=\"0 0 0\"/></ProtoInterface><ProtoBody>{}</ProtoBody></ProtoDeclare>\
         <ProtoInstance name=\"Box1\"><fieldValue name=\"t\" value=\"5 0 0\"/></ProtoInstance>{}</Scene></X3D>",
        x3d_cube_at(0),
        x3d_cube_at(20)
    );
    let r = import_text("proto.x3d", x3d);
    assert_near!(r.volume, 1.0, 1e-9);
    assert_near!(r.min_x(), 20, 1e-9);
    assert!(any_contains(&r.messages, "skipped what is not a mesh: 1 ProtoDeclare, 1 ProtoInstance"));
}

// A VRML PROTO instance's geometry is lost; it used to be lost silently.
#[test]
fn ImportModuleContext__VrmlProtoInstanceIsReported() {
    let wrl = format!(
        "#VRML V2.0 utf8\nPROTO Box1 [ field SFVec3f t 0 0 0 ] {{ {} }}\nEXTERNPROTO Far [ ] \"far.wrl\"\n\
         Box1 {{ t 5 0 0 }}\nFar {{ }}\n{}",
        wrl_cube_at(0),
        wrl_cube_at(20)
    );
    let r = import_text("proto.wrl", wrl);
    assert_near!(r.volume, 1.0, 1e-9);
    assert!(any_contains(&r.messages, "skipped what is not a mesh: 2 PROTO instance"));
}

const CUBE_CORNERS: [[i32; 3]; 8] =
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
/// Two a face, the faces in the order -z, +z, -y, +x, +y, -x.
#[rustfmt::skip]
const CUBE_TRIS: [[usize; 3]; 12] = [
    [0, 3, 2], [0, 2, 1], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4],
    [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7],
];

fn amf_vertex([x, y, z]: [impl std::fmt::Display; 3]) -> String {
    format!("<vertex><coordinates><x>{x}</x><y>{y}</y><z>{z}</z></coordinates></vertex>")
}
fn amf_triangle([a, b, c]: [usize; 3]) -> String {
    format!("<triangle><v1>{a}</v1><v2>{b}</v2><v3>{c}</v3></triangle>")
}
fn inch_cube_amf() -> String {
    let (points, faces) = (CUBE_CORNERS.map(amf_vertex).concat(), CUBE_TRIS.map(amf_triangle).concat());
    format!(
        "<?xml version=\"1.0\"?>\n<amf unit=\"inch\"><object id=\"1\"><mesh><vertices>{points}</vertices><volume>\
         {faces}</volume></mesh></object><constellation id=\"2\"><instance objectid=\"1\"/></constellation></amf>"
    )
}

// unit="inch" is ignored; a constellation is not applied, and says so.
#[test]
fn ImportModuleContext__AmfUnitIsIgnoredAsInOpenSCAD() {
    // OpenSCAD reads an AMF's numbers as millimetres whatever its unit says
    // (checked, 2026.02.01: a unit="inch" unit cube imports as a unit cube),
    // and says AMF import is deprecated.
    let r = import_text("inch.amf", inch_cube_amf());
    assert_near!(r.volume, 1.0, 1e-9);
    assert_near!(r.max_x(), 1.0, 1e-9);
    assert!(any_contains(&r.messages, "AMF constellations are not applied"));
    assert!(any_contains(&r.messages, "DEPRECATED: AMF import is deprecated. Please use 3MF instead."));
}

// Compressed AMF: a zip holding one .amf, deflated.
#[test]
fn ImportModuleContext__ZippedAmfImports() {
    let path = &temp_path("zipped.amf");
    write_deflate_zip(path, &[entry("model.amf", &inch_cube_amf())]).unwrap();
    let e = eval_src(&format!("import(\"{path}\");"));
    std::fs::remove_file(path).unwrap();
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
}

type Tri = [[f64; 3]; 3];

/// The unit cube at a place as 12 outward triangles, two a face.
fn cube_tris(at: [i32; 3]) -> Vec<Tri> {
    let corner = |i: usize| std::array::from_fn(|k| (CUBE_CORNERS[i][k] + at[k]) as f64);
    CUBE_TRIS.iter().map(|t| t.map(corner)).collect()
}

/// An <object> for each entry, every triangle with its own three vertices: a triangle soup, as an
/// exporter that never shares vertices writes it.
fn soup_amf(objects: &[Vec<Tri>]) -> String {
    let mut amf = String::from("<?xml version=\"1.0\"?>\n<amf unit=\"millimeter\">");
    for tris in objects {
        let points: String = tris.iter().flatten().map(|p| amf_vertex(*p)).collect();
        let faces: String = (0..tris.len()).map(|i| amf_triangle([3 * i, 3 * i + 1, 3 * i + 2])).collect();
        amf += &format!(
            "<object id=\"1\"><mesh><vertices>{points}</vertices><volume>{faces}</volume></mesh></object>"
        );
    }
    amf + "</amf>"
}

// OpenSCAD treats an AMF object's vertices at exactly the same position as
// one vertex (checked, 2026.02.01), so a closed object written as a soup
// imports as a closed solid. Without the weld it was an open surface with
// 36 boundary edges, drawn but unable to take part in CSG.
#[test]
fn ImportModuleContext__AmfTriangleSoupWeldsIntoAClosedSolid() {
    let r = import_text("soup.amf", soup_amf(&[cube_tris([0, 0, 0])]));
    assert_near!(r.volume, 1.0, 1e-9);
    assert!(!any_contains(&r.messages, "not a closed solid"));
}

// A 3x3x1 slab with a 1x1 hole through it (eight unit cubes around the
// middle, the faces between neighbours left out), as a soup: closed, genus 1.
#[test]
fn ImportModuleContext__AmfSoupWithAThroughHoleWeldsClosed() {
    // The triangles of each face by its corners; a face that two cubes share is left out.
    let mut faces: std::collections::BTreeMap<Vec<[i64; 3]>, Vec<Vec<Tri>>> = Default::default();
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))).filter(|c| *c != (1, 1)) {
        for face in cube_tris([i, j, 0]).chunks(2) {
            let mut key: Vec<_> = face.iter().flatten().map(|p| p.map(|c| c as i64)).collect();
            key.sort();
            key.dedup();
            faces.entry(key).or_default().push(face.to_vec());
        }
    }
    let ring: Vec<Tri> = faces.into_values().filter(|uses| uses.len() == 1).flatten().flatten().collect();
    let e = import_file("ring.amf", soup_amf(&[ring]), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
    assert_eq!(e.bodies[0].solid().genus(), 1);
    assert!(!e.said("not a closed solid"));
}

// The weld is per object, as in OpenSCAD: a cube split into two objects,
// each half its triangles, is two open surfaces, not one closed cube.
#[test]
fn ImportModuleContext__AmfWeldsWithinAnObjectOnly() {
    let r = import_text("halves.amf", soup_amf(&cube_halves()));
    assert!(any_contains(&r.messages, "not a closed solid"));
}

/// `objects` as a triangle soup, each what the format calls an object: an `o` group for OBJ, an
/// <object> for 3MF, a Shape for X3D and VRML. OFF has no objects, so there they follow each other.
fn import_soup(ext: &str, objects: &[Vec<Tri>]) -> Imported {
    let points = |tris: &[Tri], write: &dyn Fn([f64; 3]) -> String| -> String {
        tris.iter().flatten().map(|p| write(*p)).collect()
    };
    let faces = |from: usize, n: usize, write: &dyn Fn(usize, usize, usize) -> String| -> String {
        (0..n).map(|i| from + 3 * i).map(|i| write(i, i + 1, i + 2)).collect()
    };
    let name = format!("soup.{ext}");
    let mut text = String::new();
    match ext {
        "off" => {
            let all = objects.concat();
            text = format!("OFF\n{} {} 0\n", 3 * all.len(), all.len());
            text += &points(&all, &|[x, y, z]| format!("{x} {y} {z}\n"));
            text += &faces(0, all.len(), &|a, b, c| format!("3 {a} {b} {c}\n"));
        }
        "obj" => {
            let mut base = 1;
            for (k, tris) in objects.iter().enumerate() {
                text += &format!("o part{k}\n");
                text += &points(tris, &|[x, y, z]| format!("v {x} {y} {z}\n"));
                text += &faces(base, tris.len(), &|a, b, c| format!("f {a} {b} {c}\n"));
                base += 3 * tris.len();
            }
        }
        "3mf" => {
            for (k, tris) in objects.iter().enumerate() {
                let points = points(tris, &|[x, y, z]| format!("<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>"));
                let faces = faces(0, tris.len(), &|a, b, c| format!("<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>"));
                text += &format!(
                    "<object id=\"{}\" type=\"model\"><mesh><vertices>{points}</vertices><triangles>{faces}\
                     </triangles></mesh></object>",
                    k + 1
                );
            }
            let text = format!(
                "<?xml version=\"1.0\"?><model unit=\"millimeter\"><resources>{text}</resources><build/></model>"
            );
            let path = temp_path("zipped.3mf");
            write_deflate_zip(&path, &[entry("3D/3dmodel.model", &text)]).unwrap();
            let zip = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            return import_text(&name, zip);
        }
        _ => {
            for tris in objects {
                let points = points(tris, &|[x, y, z]| format!("{x} {y} {z}, "));
                let faces = faces(0, tris.len(), &|a, b, c| format!("{a} {b} {c} -1 "));
                text += &if ext == "x3d" {
                    format!(
                        "<Shape><IndexedFaceSet coordIndex=\"{faces}\"><Coordinate point=\"{points}\"/>\
                         </IndexedFaceSet></Shape>"
                    )
                } else {
                    format!(
                        "Shape {{ geometry IndexedFaceSet {{ coord Coordinate {{ point [ {points}] }} \
                         coordIndex [ {faces}] }} }}\n"
                    )
                };
            }
            text = if ext == "x3d" {
                format!("<?xml version=\"1.0\"?><X3D><Scene>{text}</Scene></X3D>")
            } else {
                format!("#VRML V2.0 utf8\n{text}")
            };
        }
    }
    import_text(&name, text)
}
fn cube_halves() -> [Vec<Tri>; 2] {
    let cube = cube_tris([0, 0, 0]);
    [cube[..6].to_vec(), cube[6..].to_vec()]
}

/// The unit cube [0,1]^3 as a 3MF object.
fn three_mf_cube(id: i32) -> String {
    let points = CUBE_CORNERS.map(|[x, y, z]| format!("<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>")).concat();
    let faces = CUBE_TRIS.map(|[a, b, c]| format!("<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>")).concat();
    format!(
        "<object id=\"{id}\" type=\"model\"><mesh><vertices>{points}</vertices><triangles>{faces}</triangles></mesh>\
         </object>"
    )
}
/// Everything that a 3MF file placed.
struct Placed {
    lo: Vec3,
    hi: Vec3,
    volume: f64,
    messages: Vec<String>,
}
fn import_three_mf(resources: &str, build: &str) -> Placed {
    let text = format!(
        "<?xml version=\"1.0\"?><model unit=\"millimeter\"><resources>{resources}</resources><build>{build}</build>\
         </model>"
    );
    let path = temp_path("placed.3mf");
    write_stored_zip(&path, &[entry("3D/3dmodel.model", &text)]).unwrap();
    let e = eval_src(&format!("import(\"{path}\");"));
    std::fs::remove_file(&path).unwrap();
    let inf = f64::INFINITY;
    let (lo, hi) = (Vec3::new(inf, inf, inf), Vec3::new(-inf, -inf, -inf));
    let mut out = Placed { lo, hi, volume: 0.0, messages: e.messages() };
    for solid in e.bodies.iter().filter_map(|b| b.body.as_ref()) {
        let bounds = solid.bounding_box();
        for k in 0..3 {
            out.lo[k] = out.lo[k].min(bounds.min[k]);
            out.hi[k] = out.hi[k].max(bounds.max[k]);
        }
        out.volume += solid.volume();
    }
    out
}
fn expect_box(p: &Placed, lo: [i32; 3], hi: [i32; 3]) {
    for i in 0..3 {
        assert_near!(p.lo[i], lo[i], 1e-9);
        assert_near!(p.hi[i], hi[i], 1e-9);
    }
}
/// Object 2, which holds object 1 under a transform.
fn component(transform: &str) -> String {
    format!(
        "{}<object id=\"2\" type=\"model\"><components><component objectid=\"1\" transform=\"{transform}\"/>\
         </components></object>",
        three_mf_cube(1)
    )
}

// What a 3MF places is what <build> lists, each <item> and <component>
// applying its own transform (BelfrySCAD#1175: an OrcaSlicer file whose
// mesh sits under a component, placed by the item's transform, came in
// rotated and off its bed). The transform is twelve numbers for a ROW
// vector, so its last three are the translation.
#[test]
fn ImportModuleContext__ThreeMfBuildItemTransformIsApplied() {
    let item = "<item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 10 20 30\"/>";
    expect_box(&import_three_mf(&three_mf_cube(1), item), [10, 20, 30], [11, 21, 31]);
}

// The component's transform first, then the item's -- OpenSCAD 2026.02.01 and 2026.11-RC1
// composes them the other way round, putting this cube at x 4..5.
#[test]
fn ImportModuleContext__ThreeMfComponentTransformComposesInsideTheItems() {
    // Item: 90 degrees about z, x -> y.
    let item = "<item objectid=\"2\" transform=\"0 1 0 -1 0 0 0 0 1 0 0 0\"/>";
    let p = import_three_mf(&component("1 0 0 0 1 0 0 0 1 5 0 0"), item);
    expect_box(&p, [-1, 5, 0], [0, 6, 1]);
}

// BelfrySCAD#1175's own matrices: an identity component under an item that
// stands the part up (y -> z) and lifts it by half its height.
#[test]
fn ImportModuleContext__ThreeMfOrcaSlicerPlacement() {
    let item = "<item objectid=\"2\" transform=\"1 -1.19248804e-08 -9.92616735e-24 1.25740227e-23 2.22044605e-16 1 \
                -1.19248804e-08 -1 2.22044605e-16 0 0 77.25\" printable=\"1\"/>";
    let p = import_three_mf(&component("1 0 0 0 1 0 0 0 1 0 0 0"), item);
    assert_near!(p.lo.x, 0, 1e-6);
    assert_near!(p.lo.y, -1, 1e-6); // y' = -z
    assert_near!(p.lo.z, 77.25, 1e-6); // z' = y + 77.25
    assert_near!(p.volume, 1.0, 1e-6);
}

// An object no item reaches is not part of the model; one reached twice is
// placed twice.
#[test]
fn ImportModuleContext__ThreeMfImportsWhatTheBuildListsOnly() {
    let items = "<item objectid=\"1\"/><item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 3 0 0\"/>";
    let p = import_three_mf(&(three_mf_cube(1) + &three_mf_cube(3)), items);
    expect_box(&p, [0, 0, 0], [4, 1, 1]);
    assert_near!(p.volume, 2.0, 1e-9);
}

// A mirroring transform keeps the solid right side out (OpenSCAD 2026.02.01 and RC1
// imports it inside out, volume -1).
#[test]
fn ImportModuleContext__ThreeMfMirroringItemStaysRightSideOut() {
    let item = "<item objectid=\"1\" transform=\"-1 0 0 0 1 0 0 0 1 0 0 0\"/>";
    let p = import_three_mf(&three_mf_cube(1), item);
    expect_box(&p, [-1, 0, 0], [0, 1, 1]);
    assert_near!(p.volume, 1.0, 1e-9);
    assert!(!any_contains(&p.messages, "inside out"));
}

#[test]
fn ImportModuleContext__ThreeMfBadTransformIsAnError() {
    let p = import_three_mf(&three_mf_cube(1), "<item objectid=\"1\" transform=\"1 0 0\"/>");
    assert!(any_contains(&p.messages, "is not twelve numbers"));
}

// Every mesh format welds exactly-equal vertices, as AMF and STL do, so a
// closed solid written as a triangle soup imports closed. OpenSCAD
// 2026.02.01 imports such an OFF, OBJ or 3MF as a solid that takes part in
// CSG; X3D and VRML (which it cannot import) follow AMF. Without the weld
// each was an open surface with 36 boundary edges.
#[test]
fn ImportModuleContext__EveryMeshFormatWeldsATriangleSoupClosed() {
    for ext in ["off", "obj", "3mf", "x3d", "wrl"] {
        let r = import_soup(ext, &[cube_tris([0, 0, 0])]);
        assert_near!(r.volume, 1.0, 1e-9);
        assert!(!any_contains(&r.messages, "not a closed solid"), "{ext}");
    }
}

// Where the weld stops. OFF is one mesh, and OBJ welds across its `o`
// groups (checked, 2026.02.01: two cube halves in separate `o` groups, each
// with its own vertex copies, import as one closed cube) -- so the halves
// close. 3MF welds each object on its own (OpenSCAD reports both halves
// not closed), and X3D/VRML each Shape, as AMF does -- so they stay open.
#[test]
fn ImportModuleContext__MeshWeldObjectBoundaryRule() {
    for ext in ["off", "obj"] {
        let r = import_soup(ext, &cube_halves());
        assert_near!(r.volume, 1.0, 1e-9);
        assert!(!any_contains(&r.messages, "not a closed solid"), "{ext}");
    }
    for ext in ["3mf", "x3d", "wrl"] {
        assert!(any_contains(&import_soup(ext, &cube_halves()).messages, "not a closed solid"), "{ext}");
    }
}

// A cube whose eight vertices are listed twice, plus a triangle naming a
// vertex and its copy: welded, that triangle has two equal corners and
// drops out, leaving the closed cube (as OpenSCAD has it).
#[test]
fn ImportModuleContext__OffDuplicatedVerticesAndATriangleDegenerateAfterWelding() {
    let r = import_text("dup.off",
                                  "OFF\n16 13 0\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n0 0 1\n1 0 1\n1 1 1\n0 1 1\n0 0 0\n1 0 \
                                      0\n1 1 0\n0 1 0\n0 0 1\n1 0 1\n1 1 1\n0 1 1\n3 0 11 2\n3 8 2 1\n3 4 13 6\n3 12 \
                                      6 7\n3 0 9 5\n3 8 5 4\n3 1 10 6\n3 9 6 5\n3 2 11 7\n3 10 7 6\n3 3 8 4\n3 11 4 \
                                      7\n3 0 8 1\n");
    assert_near!(r.volume, 1.0, 1e-9);
    assert!(!any_contains(&r.messages, "not a closed solid"));
}

// A face index outside the vertices read so far skips that face with a
// warning naming the line, as OpenSCAD 2026.11 does; the rest imports.
#[test]
fn ImportModuleContext__ObjFaceIndexOutOfRangeWarnsAndSkipsTheFace() {
    let r = import_text("range.obj", "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 9\n");
    assert!(any_contains(&r.messages, "line 8: index 9 out of range"));
}

#[test]
fn ImportModuleContext__UnsupportedExtensionErrors() {
    let err = failure_of("unsupported.xyz", "x");
    let path = temp_path("unsupported.xyz");
    let expected = format!("Unsupported file format while trying to import file '\"{path}\"', import() at line 1");
    assert!(err.contains(&expected));
}

#[test]
fn ImportModuleContext__MissingFileArgumentErrors() {
    assert_eq!(import_failure("import();"), "ERROR: Unsupported file format while trying to import file '\"\"', \
        import() at line 1");
}

const TETRA_FACES: &str = "3 0 2 1\n3 0 1 3\n3 1 2 3\n3 0 3 2\n";

// filename= still works, with OpenSCAD's deprecation notice.
#[test]
fn ImportModuleContext__FilenameIsADeprecatedSpellingOfFile() {
    let path = &temp_path("legacy.off");
    std::fs::write(path, format!("OFF\n4 4 0\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n{TETRA_FACES}")).unwrap();
    let e = eval_src(&format!("import(filename=\"{path}\");"));
    std::fs::remove_file(path).unwrap();
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 1.0 / 6.0, 1e-9);
    assert!(e.said("DEPRECATED: filename= is deprecated. Please use file="));
}

// COFF (per-vertex colours) and counts on the header line both import.
#[test]
fn ImportModuleContext__OffVariantsImport() {
    let coloured = "COFF\n4 4 0\n0 0 0 1 0 0 1\n1 0 0 1 0 0 1\n0 1 0 1 0 0 1\n0 0 1 1 0 0 1\n";
    for off in [coloured, "OFF 4 4 0\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n"] {
        let e = import_file("variant.off", format!("{off}{TETRA_FACES}"), "");
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume(), 1.0 / 6.0, 1e-9);
    }
}

// A truncated OFF read past the end of its lines.
#[test]
fn ImportModuleContext__TruncatedOffFailsCleanly() {
    let err = failure_of("trunc.off", "OFF\n4 4 0\n0 0 0\n");
    assert!(err.contains("file is truncated"));
}

#[test]
fn ImportModuleContext__JsonExtensionErrorsAsGeometryStatement() {
    let err = failure_of("data_as_module.json", r#"{"a": 1}"#);
    assert!(err.contains("Unsupported file format"));
}

#[test]
fn ImportModuleContext__MalformedMeshFileErrors() {
    // OpenSCAD's wording, and the render goes on.
    let err = failure_of("malformed.stl", "this is not a valid STL file at all");
    assert!(err.contains("STL format not recognized in '"));
}

#[test]
fn ImportModuleContext__NonManifoldMeshWarns() {
    // One triangle on its own.
    let e = import_file("nonmanifold.off", "OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n", "");
    assert!(e.last_message().contains("import: mesh is not a closed solid"));
    // It is drawn, not dropped: a file that warns once and then shows nothing gives no way to see what
    // is wrong with it. It has no solid, so it cannot take part in a CSG operation.
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].is_display_only());
    assert_eq!(e.bodies[0].raw_mesh.as_ref().unwrap().tri_verts.len(), 3);
}

#[test]
fn ImportModuleContext__EmptyMeshDrawsNothing() {
    let e = import_file("empty.off", "OFF\n0 0 0\n", "");
    assert!(e.bodies.is_empty());
    assert!(e.messages().is_empty());
}

// -- Expression-context import() -------------------------------------------

/// What import() of a file with this content gives in an expression.
fn value_in(name: &str, content: &str) -> EvalResult<Value> {
    let path = temp_path(name);
    std::fs::write(&path, content).unwrap();
    let v = value_of(&format!("import(\"{path}\")"));
    std::fs::remove_file(&path).unwrap();
    v
}

#[test]
fn ImportExpressionContext__StlReturnsVnfShape() {
    let path = &temp_path("cube_vnf.stl");
    write_cube_as(path);
    let outer = as_list(value_of(&format!("import(\"{path}\")")).unwrap());
    std::fs::remove_file(path).unwrap();
    assert_eq!(outer.len(), 2);
    assert_eq!(as_list(&outer[0]).len(), 8); // a welded cube has 8 corners
    assert!(!as_list(&outer[1]).is_empty());
}

#[test]
fn ImportExpressionContext__JsonReturnsNativeValues() {
    let text = r#"{"name": "x", "n": 3, "nested": {"a": 1, "b": 2}, "list": [1, 2, 3]}"#;
    let v = value_in("data.json", text).unwrap();
    let obj = v.as_object().unwrap().items();
    assert_eq!(obj.len(), 4);
    assert_eq!(obj[0].0, "name");
    assert_eq!(as_str(&obj[0].1), "x");
    assert_eq!(obj[1].0, "n");
    assert_double_eq!(as_num(&obj[1].1), 3.0);
    let nested = obj[2].1.as_object().unwrap().items();
    assert_eq!(nested.len(), 2);
    assert_eq!(nested[0].0, "a");
    let list = as_list(&obj[3].1);
    assert_eq!(list.len(), 3);
    assert_double_eq!(as_num(&list[2]), 3.0);
}

#[test]
fn ImportExpressionContext__JsonNullValueBecomesUndef() {
    let v = value_in("data_null.json", r#"{"x": null}"#).unwrap();
    let obj = v.as_object().unwrap().items();
    assert_eq!(obj.len(), 1);
    assert!(obj[0].1.is_undef());
}

#[test]
fn ImportExpressionContext__DxfReturnsRegionContours() {
    let text = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0.0\n20\n0.0\n10\n1.0\n20\n0.0\n\
                10\n1.0\n20\n1.0\n10\n0.0\n20\n1.0\n0\nENDSEC\n0\nEOF\n";
    assert_eq!(as_list(value_in("square_expr_ie.dxf", text).unwrap()).len(), 1);
}

#[test]
fn ImportExpressionContext__MissingFileArgumentErrors() {
    assert!(value_of("import()").is_err());
}

#[test]
fn ImportExpressionContext__UnsupportedExtensionErrors() {
    assert!(value_in("unsupported_expr.xyz", "x").is_err());
}

// A missing file warns and carries on, in OpenSCAD 2026.02.01's words; it
// aborted the render. The module form warns at generate, after the echoes.
#[test]
fn ImportMissingFile__ModuleFormWarnsAndImportsNothing() {
    let (stl, dxf) = (temp_path("nope.stl"), temp_path("nope.dxf"));
    let e = evaluate_src(&format!("import(\"{stl}\");\nimport(\"{dxf}\");\necho(1);\ncube(1);\n"));
    assert_eq!(e.bodies.len(), 1);
    let log = e.messages();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0], "ECHO: 1");
    assert_eq!(log[1], format!("WARNING: Can't open import file '{stl}', import() at line 1"));
    assert_eq!(log[2], format!("WARNING: Can't open DXF file '{dxf}'."));
}

#[test]
fn ImportMissingFile__ExpressionFormWarnsAndIsUndef() {
    let (log, mut ev) = logged_ev();
    let path = temp_path("nope_expr.json");
    assert!(is_undef(ev_expr(&format!("import(\"{path}\")"), &mut ev)));
    assert!(log.last().starts_with(&format!("WARNING: Could not read file '{path}'")));
}

#[test]
fn ImportExpressionContext__MalformedMeshFileErrors() {
    assert!(value_in("malformed_expr.stl", "not a valid STL file").is_err());
}

// -- object()/is_object()/has_key() ----------------------------------------

#[test]
fn ObjectBuiltin__ConstructsOrderedMapFromNamedArgs() {
    let v = value_of("object(b=2, a=1)").unwrap();
    assert_eq!(v.as_object().unwrap().items().len(), 2);
    assert!(as_bool(value_of("is_object(object(a=1))").unwrap()));
}

#[test]
fn ObjectBuiltin__PositionalMergesExistingObject() {
    let v = value_of("object(object(a=1,b=2), c=3)").unwrap();
    assert_eq!(v.as_object().unwrap().items().len(), 3);
}

// polyhedron(), sphere(), roof(), surface() and import() build their solid from a mesh in double
// precision. In single precision nearly equal coordinates became equal ones, and a later difference()
// could leave a membrane without thickness that sealed a hole. The file was a valid closed solid that
// passed every check; only the genus gave it away. What is guarded here is the cause: that geometry
// built from a mesh keeps the precision it was given.
#[test]
fn MeshPrecision__PolyhedronKeepsCoordinatesFloatWouldRound() {
    // 0.1 + 0.2 style values a float cannot hold: at float32 these two
    // vertices would land on the same coordinate and the solid would
    // degenerate. In doubles they stay apart.
    let e = eval_src(r#"
        polyhedron(
            points = [[0,0,0],[10.000000123,0,0],[10.000000123,10,0],[0,10,0],
                      [0,0,10],[10.000000123,0,10],[10.000000123,10,10],[0,10,10]],
            faces  = [[1,2,3,0],[7,6,5,4],[4,5,1,0],
                      [5,6,2,1],[6,7,3,2],[7,4,0,3]]);
    "#);
    assert!(!(e.bodies.is_empty()));
    let mesh = e.bodies[0].solid().get_mesh_gl64(-1);
    let max_x = mesh.vert_properties.iter().step_by(mesh.num_prop as usize).fold(0.0, |a: f64, b| a.max(*b));
    // float32 would round this to 10.0 exactly; double keeps the tail.
    assert!(max_x > 10.0);
    assert_near!(max_x, 10.000000123, 1e-9);
}

// -- import(repair=true, tolerance=) -----------------------------------------

// A unit cube with its top face (two triangles) missing.
const OPEN_CUBE_OFF: &str = "OFF\n8 10 0\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n0 0 1\n1 0 1\n1 1 1\n0 1 1\n3 0 2 1\n3 0 3 2\n\
    3 0 1 5\n3 0 5 4\n3 1 2 6\n3 1 6 5\n3 2 3 7\n3 2 7 6\n3 3 0 4\n3 3 4 7\n";

#[test]
fn ImportRepair__FillsAHoleAndSaysSo() {
    let r = import_with("open.off", OPEN_CUBE_OFF, ", repair=true");
    assert_eq!(r.messages.len(), 1);
    assert!(r.messages[0].starts_with("WARNING: import: repaired the mesh -- 1 hole filled (2 triangles)"));
    assert_near!(r.volume, 1.0, 1e-9);
}

#[test]
fn ImportRepair__WithoutRepairTheOpenMeshIsDrawnAsASurfaceAndRepairIsSuggested() {
    let r = import_with("open_norepair.off", OPEN_CUBE_OFF, "");
    assert_eq!(r.messages.len(), 1);
    assert!(r.messages[0].contains("WARNING: import: mesh is not a closed solid ("));
    assert!(r.messages[0].contains(". Try import(..., repair=true)"));
    assert_eq!(r.volume, 0.0);
}

#[test]
fn ImportRepair__BadToleranceWarnsAndUsesTheDefault() {
    for (arg, warning) in [
        ("-1", "WARNING: import: tolerance must not be negative; using the default"),
        ("\"x\"", "WARNING: import: tolerance must be a number"),
    ] {
        let r = import_with("open_tol.off", OPEN_CUBE_OFF, &format!(", repair=true, tolerance={arg}"));
        assert_eq!(r.messages.len(), 2);
        assert!(r.messages[0].starts_with(warning));
        assert!(r.messages[1].contains("repaired the mesh -- 1 hole filled"));
        assert_near!(r.volume, 1.0, 1e-9);
    }
    // A valid tolerance is taken silently, undef is the default.
    for arg in ["0.001", "undef"] {
        let r = import_with("open_tol_ok.off", OPEN_CUBE_OFF, &format!(", repair=true, tolerance={arg}"));
        assert_eq!(r.messages.len(), 1);
        assert_near!(r.volume, 1.0, 1e-9);
    }
}

// Two tetrahedra sharing one edge: a non-manifold edge no repair can undo.
// What is left is said, and the not-closed warning no longer suggests the
// repair that was just tried.
#[test]
fn ImportRepair__WhatRepairCannotFixIsReported() {
    let bowtie = "OFF\n6 8 0\n0 0 0\n1 0 0\n0.5 1 0\n0.5 0.5 1\n0.5 -1 0\n0.5 -0.5 -1\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 \
        0 3 2\n3 0 1 4\n3 0 5 1\n3 1 5 4\n3 0 4 5\n";
    let r = import_with("bowtie.off", bowtie, ", repair=true");
    assert!(!(r.messages.is_empty()));
    assert!(any_contains(&r.messages, "WARNING: import: still not manifold after repair -- 1 non-manifold edge"));
    let last = r.messages.last().unwrap();
    assert!(last.contains("mesh is not a closed solid (1 non-manifold edge"));
    assert!(!last.contains("Try import(..., repair=true)"));
    assert_eq!(r.volume, 0.0);
}

// A non-finite coordinate is no defect checkMesh counts, so the warning
// names Manifold's own status instead.
#[test]
fn ImportModuleContext__NonFiniteVertexIsNamedByManifoldsStatus() {
    let r = import_text("inf.off", "OFF\n4 4 0\n0 0 0\n1 0 0\n0 1 0\ninf 0 1\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 0 3 2\n");
    assert_eq!(r.messages.len(), 1);
    assert!(r.messages[0].contains("WARNING: import: mesh is not a closed solid (NonFiniteVertex); drawing the \
        object as an open surface"));
}

// The warnings name a Manifold status by its enumerator, since Manifold's
// own ToString exists only in MANIFOLD_DEBUG builds.
#[test]
fn ImportModuleContext__ManifoldErrorNamesAreTheEnumeratorNames() {
    use MeshError::*;
    let names = [
        (NoError, "NoError"),
        (NonFiniteVertex, "NonFiniteVertex"),
        (NotManifold, "NotManifold"),
        (VertexOutOfBounds, "VertexOutOfBounds"),
        (PropertiesWrongLength, "PropertiesWrongLength"),
        (MissingPositionProperties, "MissingPositionProperties"),
        (MergeVectorsDifferentLengths, "MergeVectorsDifferentLengths"),
        (MergeIndexOutOfBounds, "MergeIndexOutOfBounds"),
        (TransformWrongLength, "TransformWrongLength"),
        (RunIndexWrongLength, "RunIndexWrongLength"),
        (FaceIdWrongLength, "FaceIDWrongLength"),
        (InvalidConstruction, "InvalidConstruction"),
        (ResultTooLarge, "ResultTooLarge"),
        (InvalidTangents, "InvalidTangents"),
        (Cancelled, "Cancelled"),
    ];
    for (e, name) in names {
        assert_eq!(error_name(e), name);
    }
    // The C++ also names a number that is no status "Unknown"; an enum cannot hold one here.
}

// -- the mesh loaders called directly, for what import() reports ------------

fn try_load_3mf(xml: &str) -> Result<LoadedMesh, String> {
    let path = temp_path("probe.3mf");
    write_stored_zip(&path, &[entry("3D/3dmodel.model", xml)]).unwrap();
    let mesh = load_three_mf(&path);
    std::fs::remove_file(&path).unwrap();
    mesh
}
fn load_3mf(xml: &str) -> LoadedMesh {
    try_load_3mf(xml).unwrap()
}
fn load_3mf_error(xml: &str) -> String {
    try_load_3mf(xml).err().unwrap_or_default()
}

// A tetrahedron's vertices and faces as 3MF markup; the origin vertex is
// written `<vertex/>`, every coordinate of it defaulting to 0, and so is a
// fifth whose x is never closed -- welding it onto the origin, so 4 remain.
const TETRA_MESH: &str = "<mesh><vertices><vertex/><vertex x=\"1\" y=\"0\" z=\"0\"/><vertex x=\"0\" y=\"1\" \
    z=\"0\"/><vertex x=\"0\" y=\"0\" z=\"1\"/><vertex x=\"5/></vertices><triangles><triangle v1=\"0\" v2=\"2\" \
    v3=\"1\"/><triangle v1=\"0\" v2=\"1\" v3=\"3\"/><triangle v1=\"1\" v2=\"2\" v3=\"3\"/><triangle v1=\"0\" \
    v2=\"3\" v3=\"2\"/></triangles></mesh>";

#[test]
fn MeshImport__OffRefusesEachMalformationWithItsReason() {
    let cases = [
        ("# nothing but a comment\n\n", "empty file"),
        ("OFF\n", "missing the vertex/face count line"),
        ("OFF 3\n", "malformed vertex/face count line"),
        ("OFF\nx 1 0\n", "'x' is not a count or index"),
        ("OFF\n3x 1 0\n", "'3x' is not a count or index"),
        ("OFF\n-1 1 0\n", "'-1' is not a count or index"),
        ("OFF\n3 1 0\n", "file is truncated"),
        ("OFF\n1 0 0\n0 0\n", "a vertex needs three coordinates"),
        ("OFF\n1 0 0\na 0 0\n", "'a' is not a number"),
        ("OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1\n", "a face lists fewer indices than its count"),
        ("OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 5\n", "face index 5 is out of range"),
    ];
    for (text, why) in cases {
        let err = load_error(load_off, "bad.off", text);
        assert!(err.contains("OFF file '"), "{err}");
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn MeshImport__StlTooShortOrTruncatedIsNotRecognised() {
    assert!(load_error(load_stl, "short.stl", [0; 82]).contains("STL format not recognized"));
    let mut truncated = [0; 84];
    truncated[80] = 2; // two triangles promised, none present
    assert!(load_error(load_stl, "trunc.stl", truncated).contains("STL format not recognized"));
    assert!(load_error(load_stl, "empty.stl", "").contains("STL format not recognized"));
    assert!(load_stl(&temp_path("no_such.stl")).is_err());
}

// CRLF line ends, and a malformed vertex line skipped rather than fatal.
#[test]
fn MeshImport__AsciiStlWithCrlfAndAShortVertexLine() {
    let stl = "solid t\r\n facet normal 0 0 1\r\n  outer loop\r\n   vertex 0 0 0\r\n   vertex 1 2\r\n   vertex 1 0 \
        0\r\n   vertex 0 1 0\r\n  endloop\r\n endfacet\r\nendsolid t\r\n";
    let m = load_text(load_stl, "crlf.stl", stl);
    assert_eq!(m.verts.len(), 3);
    assert_eq!(m.tris.len(), 1);
    assert_eq!(m.verts[1], [1.0, 0.0, 0.0]);
}

#[test]
fn MeshImport__ObjSlashedFaceIndicesShortVertexAndBadIndex() {
    let m = load_text(load_obj, "slash.obj", "v 0 0 0\nv 1 0\nv 1 0 0\nv 0 1 0\nf 1/1/1 2/2/2 3/3/3\n");
    assert_eq!(m.verts.len(), 3);
    assert_eq!(m.tris.len(), 1);
    assert_eq!(m.verts[m.tris[0][2] as usize], [0.0, 1.0, 0.0]);
    assert_eq!(m.warnings, ["line 2: unrecognized line 'v 1 0'"]);
    // Out of range, zero, or counting back past the first vertex: the face
    // is skipped, one warning per bad index, as OpenSCAD 2026.11 does.
    let r = load_text(load_obj, "range.obj", "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 9\nf 0 1 2\nf -4 1 2\nf 1 2 3\n");
    assert_eq!(r.tris.len(), 1);
    assert_eq!(r.warnings, ["line 4: index 9 out of range", "line 5: index 0 out of range",
                                                    "line 6: index -4 out of range"]);
}

// #344: tabs separate fields; a negative index counts back from the last
// vertex read so far; a number that does not parse is an error naming the
// line, not a bare "stoi: no conversion".
#[test]
fn MeshImport__ObjTabsNegativeIndicesAndUnparsableNumbers() {
    let tetra = "v\t0 0 0\nv\t1 0 0\nv \t0 1 0\nv\t0 0 1\n";
    let with = |faces: &str| format!("{tetra}{faces}");
    let tab = load_text(load_obj, "tab.obj", with("f\t1 3 2\nf\t1 2 4\nf\t1 4 3\nf\t2 3 4\n"));
    assert_eq!(tab.verts.len(), 4);
    assert_eq!(tab.tris.len(), 4);
    assert!(tab.warnings.is_empty());
    let neg = load_text(load_obj, "neg.obj", with("f -4 -2 -3\nf -4 -3 -1\nf -4 -1 -2\nf -3 -2 -1\n"));
    assert_eq!(neg.tris, tab.tris);
    // relative to the vertices read so far, not the whole file
    let mid = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\nv 0 0 1\nf -1 -2 -3\n";
    let mid = load_text(load_obj, "mid.obj", mid);
    assert_eq!(mid.tris.len(), 2);
    assert_eq!(mid.tris[0], [0, 1, 2]);
    assert_eq!(mid.tris[1], [3, 2, 1]);
    let err = load_error(load_obj, "bad.obj", with("f 1 3 2\nf 2 3 x\n"));
    assert!(err.contains("line 6: can't parse face line 'f 2 3 x'"));
    let err = load_error(load_obj, "badv.obj", "v 0 0 0\nv 1 0 x\n");
    assert!(err.contains("line 2: can't parse vertex line 'v 1 0 x'"));
    assert!(load_error(load_obj, "half.obj", with("f 1 2 3x\n")).contains("can't parse face line"));
}

// A component or item pointing into another part of the package (p:path,
// as Bambu Studio writes) instances the object of that id in that part: ids
// are local to a part, so both parts' object 1 are placed, each once per
// reference. `pid` is not mistaken for `id`. A part the package lacks is an
// error naming it.
#[test]
fn MeshImport__ThreeMfProductionPathReachesAnotherPart() {
    let root = format!(
        "<model><resources><object pid=\"9\" id=\"1\">{TETRA_MESH}</object><object id=\"2\"><components>\
         <component p:path=\"/3D/Objects/object_1.model\" objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 20 0 0\"/>\
         <component objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 10 0 0\"/></components></object></resources><build>\
         <item objectid=\"2\"/><item p:path=\"/3D/Objects/object_1.model\" objectid=\"1\" \
         transform=\"1 0 0 0 1 0 0 0 1 0 50 0\"/></build></model>"
    );
    let part = format!("<model><resources><object id=\"1\">{TETRA_MESH}</object></resources></model>");
    let p = temp_path("production.3mf");
    let entries = [entry("3D/3dmodel.model", &root), entry("3D/Objects/object_1.model", &part)];
    write_stored_zip(&p, &entries).unwrap();
    let m = load_three_mf(&p).unwrap();
    std::fs::remove_file(p).unwrap();
    assert_eq!(m.verts.len(), 12);
    assert_eq!(m.tris.len(), 12);
    assert!(m.warnings.is_empty());
    // two tetras, x origin 10 and 20
    assert_eq!(m.verts.iter().filter(|v| v[0] == 10.0 || v[0] == 20.0).count(), 6);
    assert_eq!(m.verts.iter().filter(|v| v[1] == 50.0).count(), 3); // the item placed at y 50

    let missing = "<model><resources></resources><build><item p:path=\"/3D/missing.model\" \
        objectid=\"1\"/></build></model>";
    assert!(load_3mf_error(missing).contains("no entry named '3D/missing.model'"));
}

// No <build>: every mesh object as it stands, a components-only object
// contributing nothing of its own. The last object is never closed and the
// file ends mid-tag.
#[test]
fn MeshImport__ThreeMfWithoutBuildImportsEachMeshOnce() {
    let m = load_3mf(&format!(
        "<model><resources><object id=\"1\"><components><component objectid=\"2\"/></components></object>\
         <object id=\"2\">{TETRA_MESH}<vertex"
    ));
    assert_eq!(m.verts.len(), 4);
    assert_eq!(m.tris.len(), 4);
    assert_double_eq!(m.verts.iter().map(|v| v[0]).fold(1e300, f64::min), 0.0);
}

// An <item> with no attributes instances the object whose id is missing
// (here an unterminated attribute) -- both read as "".
#[test]
fn MeshImport__ThreeMfAttributelessItemAndUnterminatedId() {
    let m = load_3mf(&format!(
        "<model><build><item></build><resources><object id=\"1>{TETRA_MESH}</object></resources><item "
    ));
    assert_eq!(m.tris.len(), 4);
}

#[test]
fn MeshImport__ThreeMfUndefinedOrCyclicObjectsAreErrors() {
    let undefined = "<model><build><item objectid=\"5\"/></build></model>";
    assert!(load_3mf_error(undefined).contains("object 5 is used but never defined"));
    let cyclic = "<model><object id=\"1\"><components><component objectid=\"1\"/></components></object>\
                  <build><item objectid=\"1\"/></build></model>";
    assert!(load_3mf_error(cyclic).contains("nest more than 64 deep"));
}

// Markup the X3D reader has to step over or accept: CDATA, single-quoted and
// entity-escaped attributes, a valueless attribute, an Inline and an
// ExternProtoDeclare (reported), a zero-axis rotation (no rotation), an empty
// LOD, a Normal before the Coordinate, CoordinateDouble, TriangleSet, and a
// geometry with no coordinates at all.
#[test]
fn MeshImport__X3dReadsTheLessCommonMarkup() {
    let x3d = "<X3D><Scene><![CDATA[ <Shape> ]]><WorldInfo title='a &amp; b &lt;c&gt;' info=\"&quot;&apos;\"/><Group \
        bboxDisplay><Inline url=\"x.x3d\"/></Group><ExternProtoDeclare name=\"E\" \
        url=\"e.x3d\"></ExternProtoDeclare><Transform rotation=\"0 0 0 1.5\" translation=\"5 0 \
        0\"><Shape><TriangleSet ccw='true'><CoordinateDouble point=\"0 0 0 1 0 0 0 1 \
        0\"/></TriangleSet></Shape></Transform><Shape><IndexedFaceSet coordIndex=\"0 1 2\"><Normal vector=\"0 0 \
        1\"/><Coordinate point=\"0 0 0 0 0 1 0 1 0\"/></IndexedFaceSet></Shape><Shape><IndexedFaceSet \
        coordIndex=\"\"></IndexedFaceSet></Shape><LOD/><LOD></LOD></Scene></X3D>";
    let m = load_text(load_x3d, "odd.x3d", x3d);
    assert_eq!(m.tris.len(), 2);
    assert_eq!(m.verts.len(), 6);
    assert_eq!(m.verts[0], [5.0, 0.0, 0.0]);  // translated, not rotated
    assert_eq!(m.verts[2], [5.0, 1.0, 0.0]);
    assert_eq!(m.warnings.len(), 1);
    assert_eq!(m.warnings[0], "skipped what is not a mesh: 1 ExternProtoDeclare, 1 Inline");
}

#[test]
fn MeshImport__X3dRefusesBrokenMarkupWithTheReason() {
    let cases = [
        ("<X3D><Scene>", "X3D: <Scene> is never closed"),
        ("<X3D></Scene>", "X3D: </Scene> closes <X3D>"),
        ("<X3D><!-- unterminated", "X3D: unterminated '-->'"),
        ("<X3D a=b/>", "X3D: unquoted attribute 'a'"),
        ("<X3D a=\"b/>", "X3D: unterminated attribute 'a'"),
        ("<X3D><Scene", "X3D: unterminated <Scene>"),
        ("<X3D a", "X3D: unterminated <X3D>"),
        ("<X3D><Shape USE=\"NOPE\"/></X3D>", "X3D: USE='NOPE' has no DEF"),
    ];
    for (text, why) in cases {
        assert_eq!(load_error(load_x3d, "bad.x3d", text), why);
    }
    assert!(load_x3d(&temp_path("no_such.x3d")).is_err());
}

// VRML forms the reader has to accept: NULL nodes and fields, an Inline
// (reported), a string with an escaped quote, an EXTERNPROTO with a list of
// URLs, numbers written with a leading + or ., a FALSE flag, `ccw FALSE`
// (winding reversed), an empty `ccw [ ]` (the default), a Transform with no
// children, an empty LOD, a geometry that is no mesh and no primitive
// (ignored), tokens run up against brackets, braces, quotes and comments,
// a comment running to a bare CR, and a trailing comment.
#[test]
fn MeshImport__VrmlReadsTheLessCommonForms() {
    let wrl = "#VRML V2.0 utf8\rEXTERNPROTO Far [ ] [ \"far.wrl\" \"alt.wrl\" ]\nNULL\nGroup { children [ NULL \
        Inline { url \"a\\\"b.wrl\" } Shape { geometry NULL } ] }\nTransform { translation +1 .5 0 }\nTransform { \
        translation +1 .5 0 children [ Shape { geometry IndexedFaceSet { convex FALSE ccw FALSE coord Coordinate { \
        point [ 0 0 0, 1 0 0, 0 1 0 ] } coordIndex [ 0 1 2 ] } } ] }\nShape{geometry IndexedFaceSet{ccw[]coord \
        Coordinate{point[0 0 5,1 0 5,0 1 5]}coordIndex[0 1 2]}}#tight\nLOD { }\nShape { geometry IndexedLineSet { \
        coordIndex [ 0 1 ] } }\nAnchor{url\"x.wrl\"}\nWorldInfo{info 1}\nWorldInfo{info 2#c\n}\n# trailing comment";
    let m = load_text(load_vrml, "odd.wrl", wrl);
    assert_eq!(m.tris.len(), 2);
    assert_eq!(m.verts[0], [1.0, 0.5, 0.0]);
    assert_eq!(m.tris[0], [0, 2, 1]);  // ccw FALSE flips it
    assert_eq!(m.tris[1], [3, 4, 5]);
    assert_eq!(m.warnings.len(), 1);
    assert_eq!(m.warnings[0], "skipped what is not a mesh: 1 Inline");
}

// A file cut short anywhere is an error or an empty scene, never a read
// past the end.
#[test]
fn MeshImport__VrmlTruncatedOrBrokenFiles() {
    let errors = [
        ("#VRML V1.0 ascii\nSeparator { }\n", "VRML 1.0 is not supported, only VRML97 (V2.0)"),
        ("#VRML V2.0 utf8\nShape { geometry USE NOPE }\n", "VRML: USE NOPE has no DEF"),
        ("#VRML V2.0 utf8\nGroup }\n", "VRML: expected '{', found '}'"),
        ("#VRML V2.0 utf8\nGroup { ", "VRML: expected '}', found ''"),
        ("#VRML V2.0 utf8\nGroup { children [ ", "VRML: expected ']', found ''"),
        ("#VRML V2.0 utf8\nTransform { translation 1 2 3", "VRML: expected '}', found ''"),
        ("#VRML V2.0 utf8\nWorldInfo { title \"open", "VRML: expected '}', found ''"),
    ];
    for (text, why) in errors {
        assert_eq!(load_error(load_vrml, "bad.wrl", text), why);
    }
    for text in ["#VRML V2.0 utf8\nPROTO", "#VRML V2.0 utf8\nEXTERNPROTO X [ ]", "#VRML V2.0 utf8\nPROTO P [ field"] {
        assert!(load_text(load_vrml, "cut.wrl", text).tris.is_empty());
    }
    assert!(load_vrml(&temp_path("no_such.wrl")).is_err());
}

#[test]
fn MeshImport__AmfRefusesBrokenMarkupWithTheReason() {
    let amf = |coords: &str, tri: &str| {
        format!(
            "<amf><object id=\"1\"><mesh><vertices><vertex><coordinates>{coords}</coordinates></vertex></vertices>\
             <volume><triangle>{tri}</triangle></volume></mesh></object></amf>"
        )
    };
    let ok = "<x>0</x><y>0</y><z>0</z>";
    let tri = "<v1>0</v1><v2>0</v2><v3>0</v3>";
    let past = |v: i32| format!("AMF: triangle vertex {v} is past its object's 1 vertices");
    let cases = [
        ("<object></object>".to_string(), "AMF: no <amf> element".to_string()),
        (amf("<x>abc</x><y>0</y><z>0</z>", tri), "AMF: missing or bad <x>".to_string()),
        (amf("<x>0</x><z>0</z>", tri), "AMF: missing or bad <y>".to_string()),
        (amf("<x>0</x><y>0</y><z>0", tri), "AMF: missing or bad <z>".to_string()),
        (amf(ok, "<v1>0</v1><v2>1</v2><v3>0</v3>"), past(1)),
        (amf(ok, "<v1>-1</v1><v2>0</v2><v3>0</v3>"), past(-1)),
    ];
    for (text, why) in cases {
        assert_eq!(load_error(load_amf, "bad.amf", text), why);
    }
    assert!(load_amf(&temp_path("no_such.amf")).is_err());
}

// An <object> left open at the end of the file is not read; neither is a
// `<vertexnormal>`-style element that only starts like `<vertex`.
#[test]
fn MeshImport__AmfUnclosedObjectAndLookalikeTagsAreIgnored() {
    let amf = "<amf><object id=\"1\"><mesh><vertices><vertexdata/><vertex><coordinates>\
        <x>1</x><y>2</y><z>3</z></coordinates></vertex></vertices><volume><triangle>\
        <v1>0</v1><v2>0</v2><v3>0</v3></triangle></volume></mesh></object><object id=\"2\"><mesh><vertices>";
    let m = load_text(load_amf, "open.amf", amf);
    assert_eq!(m.verts.len(), 1);
    assert_eq!(m.verts[0], [1.0, 2.0, 3.0]);
    assert_eq!(m.tris.len(), 1);
}
