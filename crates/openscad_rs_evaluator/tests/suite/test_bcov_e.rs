//! The export writers and their object split, mesh checks and repair, the geometry cache, and the rare
//! paths of resolving and generating the tree.

use crate::common::*;
use crate::test_manifold_cache::node;
use crate::test_use::{Dir, FileRun};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::coverage::CoverageKind;
use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugHooks};
use openscad_rs_evaluator::export::*;
use openscad_rs_evaluator::export_csg::write_csg;
use openscad_rs_evaluator::manifold_cache::{cache_key, CachedSubtree};
use openscad_rs_evaluator::mesh_check::*;
use openscad_rs_evaluator::welded_union::union_welded;
use openscad_rs_parser::get_ast_from_file;
use std::collections::BTreeMap;

const INF: f64 = f64::INFINITY;
const RED: Rgba = [1.0, 0.0, 0.0, 1.0];
const BLUE: Rgba = [0.0, 0.0, 1.0, 1.0];
const LIME: Rgba = [0.0, 1.0, 0.0, 1.0];

/// What `write` puts in a file with that extension.
fn written_bytes(ext: &str, write: impl FnOnce(&str)) -> Vec<u8> {
    let path = temp_path(&format!("out{ext}"));
    write(&path);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    bytes
}
/// One character for each byte.
fn written(ext: &str, write: impl FnOnce(&str)) -> String {
    written_bytes(ext, write).into_iter().map(char::from).collect()
}
fn exported_with(ext: &str, bodies: &[ColoredBody], opts: &ExportOptions) -> (Vec<u8>, Vec<String>) {
    let mut warnings = vec![];
    let bytes = written_bytes(ext, |path| warnings = export_model(path, bodies, opts).unwrap());
    (bytes, warnings)
}
fn exported(ext: &str, bodies: &[ColoredBody]) -> String {
    exported_with(ext, bodies, &Default::default()).0.into_iter().map(char::from).collect()
}
fn split(bodies: &[ColoredBody]) -> Vec<ExportObject> {
    split_bodies_for_export(bodies, false, true).unwrap().0
}

fn cuboid(x: f64, y: f64, z: f64, sx: f64, sy: f64, sz: f64) -> Solid {
    Manifold::cube(Vec3::new(sx, sy, sz), false).translate(Vec3::new(x, y, z)).into()
}
fn solid(body: impl Into<Solid>) -> ColoredBody {
    ColoredBody::solid(body.into())
}
fn painted(body: impl Into<Solid>, color: Rgba) -> ColoredBody {
    ColoredBody { color: Some(color), ..solid(body) }
}
fn square(x: f64, y: f64) -> Section {
    CrossSection::square_vec2(Vec2::new(x, y), false).into()
}
fn polygon(points: &[(f64, f64)]) -> Section {
    Section::new(&vec![points.iter().map(|p| Vec2::new(p.0, p.1)).collect()], clipper2_rust::FillRule::Positive)
}
fn flat(section: Section) -> ColoredBody {
    ColoredBody::flat(section)
}
/// Triangles no solid could be built from, as an open polyhedron() leaves them.
fn loose(verts: &[f32], tris: &[u32]) -> ColoredBody {
    let mesh = MeshGL { num_prop: 3, vert_properties: verts.into(), tri_verts: tris.into(), ..Default::default() };
    ColoredBody { raw_mesh: Some(Arc::new(mesh)), ..solid(Solid::default()) }
}
fn one_triangle() -> ColoredBody {
    loose(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], &[0, 1, 2])
}
fn object(verts: &[f32], tris: &[u32]) -> ExportObject {
    ExportObject { verts: verts.into(), tris: tris.into(), ..Default::default() }
}
/// The bodies a host hands to export: 2D shapes already thickened for display.
fn renderable(bodies: &[ColoredBody]) -> Vec<ColoredBody> {
    to_renderable_bodies(bodies, TOP_LEVEL_2D_HEIGHT)
}
fn host_bodies(code: &str) -> Vec<ColoredBody> {
    renderable(&eval_src(code).bodies)
}
/// Binary STL: each triangle's normal and corners.
fn stl_triangles(stl: &[u8]) -> Vec<[f32; 12]> {
    let word = |at: usize| stl[at..at + 4].try_into().unwrap();
    let n = u32::from_le_bytes(word(80)) as usize;
    (0..n).map(|t| std::array::from_fn(|i| f32::from_le_bytes(word(84 + 50 * t + 4 * i)))).collect()
}
fn stl_volume(stl: &[u8]) -> f64 {
    let six = |t: &[f32; 12]| {
        let [a, b, c] = [3, 6, 9].map(|i| Vec3::new(t[i].into(), t[i + 1].into(), t[i + 2].into()));
        dot(a, cross(b, c))
    };
    stl_triangles(stl).iter().map(six).sum::<f64>() / 6.0
}
/// A PDF's page content, inflated when it was compressed.
fn pdf_stream(pdf: &str) -> String {
    let start = pdf.find("stream\n").unwrap() + 7;
    let raw = &pdf[start..start + pdf[start..].find("\nendstream").unwrap()];
    if !pdf.contains("/FlateDecode") {
        return raw.into();
    }
    let bytes: Vec<u8> = raw.chars().map(|c| c as u8).collect();
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec_zlib(&bytes).unwrap()).unwrap()
}
fn mesh64(verts: &[f64], tris: &[u64]) -> MeshGL64 {
    MeshGL64 { num_prop: 3, vert_properties: verts.into(), tri_verts: tris.into(), ..Default::default() }
}
fn count(text: &str, what: &str) -> usize {
    text.matches(what).count()
}

// -- colored_body -------------------------------------------------------------

#[test]
fn BcovColoredBody__OnlyFourNumbersAreAColour() {
    assert_eq!(value_to_color(&Value::nums([1.0, 0.5, 0.25, 1.0])), Some([1.0, 0.5, 0.25, 1.0]));
    assert_eq!(value_to_color(&Value::nums([1.0, 0.5, 0.25])), None);
    let with_a_bool = vec![num(1.0), Value::Bool(true), num(0.25), num(1.0)];
    assert_eq!(value_to_color(&Value::list(with_a_bool)), None);
    assert_eq!(value_to_color(&num(1.0)), None);
    assert_eq!(value_to_color(&Value::list(vec![])), None);
}

#[test]
fn BcovColoredBody__ABodyWithNoSolidIsEmptyAndValid() {
    let mut none = ColoredBody::default();
    assert!(none.body_is_empty());
    assert_eq!(none.body_status(), MeshError::NoError);
    assert!(!solid(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)).body_is_empty());
}

#[test]
fn BcovColoredBody__AUnionsEmptinessFollowsFromItsKnownOperands() {
    let union_of = |known: &[Option<bool>]| {
        let bodies: Vec<_> =
            known.iter().map(|k| ColoredBody { known_empty: *k, ..Default::default() }).collect();
        union_empty_of(&bodies)
    };
    assert_eq!(union_of(&[Some(true), Some(true)]), Some(true));
    assert_eq!(union_of(&[Some(true), Some(false)]), Some(false));
    assert_eq!(union_of(&[None, Some(false)]), Some(false)); // one solid settles it
    assert_eq!(union_of(&[Some(true), None]), None); // the unknown one could be either
}

#[test]
fn BcovColoredBody__A2dShapeWithNoIdStillGetsItsSlab() {
    let empty = ColoredBody { section_id: Some(Manifold::reserve_ids(1)), ..flat(Section::default()) };
    let out = to_renderable_bodies(&[flat(square(4.0, 3.0)), empty, ColoredBody::default()], 2.0);
    assert_eq!(out.len(), 3);
    assert_near!(out[0].solid().volume(), 24, 1e-9);
    assert!(out[0].flat_preview);
    assert!(out[1].flat_preview);
    assert!(out[1].solid().is_empty());
    assert!(!out[2].flat_preview);
    assert!(out[2].body.is_none());
}

#[test]
fn BcovUnionWelded__InvalidAndEmptyPartsAreSkipped() {
    let cube = cuboid(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
    let invalid = cube.transform(&Mat3x4 { x: Vec3::new(f64::NAN, 0.0, 0.0), ..NO_TURN });
    assert_ne!(invalid.status(), MeshError::NoError);
    assert_near!(union_welded(vec![invalid.clone(), cube, Solid::default()]).volume(), 8, 1e-9);
    let nothing = union_welded(vec![invalid, Solid::default()]);
    assert!(nothing.is_empty());
    assert_eq!(nothing.status(), MeshError::NoError);
}

#[test]
fn BcovUnionWelded__PartsWithVertexNormalsStillWeld() {
    // calculate_normals keeps each corner once per face, merged by index only.
    let a = cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0).calculate_normals(0, 60.0);
    let b = cuboid(1.0, 0.0, 0.0, 1.0, 1.0, 1.0).calculate_normals(0, 60.0);
    assert!(!a.get_mesh_gl64(-1).merge_from_vert.is_empty());
    let both = union_welded(vec![a.into(), b.into()]);
    assert_near!(both.volume(), 2, 1e-6);
    assert_near!(both.surface_area(), 10, 1e-6); // a 2x1x1 box: no wall inside
}

#[test]
fn BcovUnionWelded__ASmallPartOnABigTiltedFaceLeavesNoWall() {
    // The tilt is far below the contact reach over the small face, and far
    // above it over the big one, so only the big plane sees the contact.
    let small = cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    let big = cuboid(-50.0, -50.0, -100.0, 100.0, 100.0, 100.0).rotate(0.0, 5e-8f64.to_degrees(), 0.0);
    let both = union_welded(vec![small, big.into()]);
    assert_near!(both.volume(), 1e6 + 1.0, 1e-3);
    assert_near!(both.surface_area(), 60000 + 4, 1e-3); // the 1x1 contact is on neither side
}

#[test]
fn BcovUnionWelded__AZeroAreaFaceOnTheContactDoesNoHarm() {
    // A corner tetrahedron with a vertex half way up its edge on the z axis,
    // joined in by a face of no area, against the unit cube beside it.
    // Moved onto the edge afterwards: Manifold turns such a face away itself
    // when it is given one.
    let verts = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, -0.2, -0.2, 0.5];
    let whole = Solid::from_mesh64(&mesh64(&verts, &[0, 2, 1, 0, 1, 4, 4, 1, 3, 1, 2, 3, 0, 3, 2, 0, 4, 3]));
    let tetra: Solid = whole
        .warp(|p| {
            if p.z == 0.5 {
                *p = Vec3::new(0.0, 0.0, 0.5);
            }
        })
        .into();
    assert_ne!(check_mesh(&tetra.get_mesh_gl64(-1)).degenerate_faces, 0);
    let cube = cuboid(-1.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    for both in [union_welded(vec![tetra.clone(), cube.clone()]), union_welded(vec![cube, tetra])] {
        assert_near!(both.volume(), 1.0 + 1.0 / 6.0, 1e-6);
        // Each loses the half square they share: 6 - 1/2, and 3/2 + sqrt(3)/2 - 1/2.
        assert_near!(both.surface_area(), 6.5 + 3f64.sqrt() / 2.0, 1e-6);
    }
}

/// A square of half-diagonal `r` that is `thickness` deep at its middle and nothing at its edge, where
/// its upper and lower faces cancel out.
fn lens(x: f64, y: f64, z: f64, r: f64, thickness: f64) -> Solid {
    let corners =
        [[x + r, y, z], [x, y + r, z], [x - r, y, z], [x, y - r, z], [x, y, z + 1.0], [x, y, z - 1.0]].concat();
    let faces = [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4, 1, 0, 5, 2, 1, 5, 3, 2, 5, 0, 3, 5];
    Solid::from_mesh64(&mesh64(&corners, &faces)).warp(|p| p.z = z + (p.z - z) * thickness / 2.0).into()
}

#[test]
fn BcovUnionWelded__ASheetWithNoThicknessLeavesASolidAsItWas() {
    let cube = cuboid(-1.0, -1.0, -2.0, 2.0, 2.0, 2.0);
    let sheet = || lens(0.0, 0.0, 0.0, 0.5, 0.0);
    assert!(!sheet().is_empty());
    for both in [union_welded(vec![cube.clone(), sheet()]), union_welded(vec![sheet(), cube])] {
        assert_eq!(both.status(), MeshError::NoError);
        assert_near!(both.volume(), 8, 1e-9);
        assert_near!(both.surface_area(), 24, 1e-9);
    }
}

#[test]
fn BcovUnionWelded__SheetsInOnePlaneAreStillNothing() {
    // The whole model has no height to divide into cells.
    let both = union_welded(vec![lens(0.0, 0.0, 3.0, 1.0, 0.0), lens(0.5, 0.0, 3.0, 1.0, 0.0)]);
    assert_eq!(both.status(), MeshError::NoError);
    assert_eq!(both.volume(), 0.0);
}

// -- export -------------------------------------------------------------------

#[test]
fn BcovExportStl__WriteStlSkipsBodiesWithNoSolid() {
    let bodies = [flat(square(9.0, 9.0)), solid(Solid::default()), solid(cuboid(0.0, 0.0, 0.0, 2.0, 2.0, 2.0))];
    assert_near!(stl_volume(&written_bytes(".stl", |p| write_stl(p, &bodies).unwrap())), 8, 1e-6);
    assert_eq!(write_stl(&temp_path("none.stl"), &bodies[..2]).unwrap_err(), "No geometry to export");
}

#[test]
fn BcovExportStl__AZeroAreaFaceKeepsAZeroNormalWhenSliversAreKept() {
    // The second triangle's corners are in line.
    let verts = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0];
    let keep = ExportOptions { strip_slivers: false, ..Default::default() };
    let tris = stl_triangles(&exported_with(".stl", &[loose(&verts, &[0, 1, 2, 0, 1, 3])], &keep).0);
    assert_eq!(tris.len(), 2);
    assert_eq!(tris[0][..3], [0.0, 0.0, 1.0]);
    assert_eq!(tris[1][..3], [0.0, 0.0, 0.0]);
}

#[test]
fn BcovExportObj__APathWithNoExtensionGetsMtlAppended() {
    // temp_path has a dot in it.
    let name = format!("oscad_rs_eval_bcov_obj_no_extension_{}", std::process::id());
    let path = std::env::temp_dir().join(&name).to_str().unwrap().to_string();
    write_obj(&path, &split(&[painted(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), RED)])).unwrap();
    let mtl_path = path.clone() + ".mtl";
    let (obj, mtl) = (std::fs::read_to_string(&path).unwrap(), std::fs::read_to_string(&mtl_path).unwrap());
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&mtl_path).unwrap();
    assert_eq!(obj.lines().next().unwrap(), format!("mtllib {name}.mtl"));
    assert_eq!(mtl, "newmtl color_1\nKd 1 0 0\n\n");
}

#[test]
fn BcovExportObj__AMtlThatCannotBeWrittenIsAnError() {
    let (obj, mtl) = (temp_path("m.obj"), temp_path("m.mtl"));
    std::fs::create_dir(&mtl).unwrap(); // a directory where the file should go
    let error = write_obj(&obj, &split(&[solid(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0))])).unwrap_err();
    let _ = std::fs::remove_file(&obj);
    std::fs::remove_dir(&mtl).unwrap();
    assert_eq!(error, format!("Could not open '{mtl}' for writing"));
}

#[test]
fn BcovExportDimension__TheFirstBodyDrawnDecides() {
    let (sq, no_sq) = (flat(square(1.0, 1.0)), flat(Section::default()));
    let (cube, no_cube) = (solid(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)), solid(Solid::default()));
    let no_slab = renderable(&[no_sq.clone()]).remove(0);
    assert!(no_slab.flat_preview);
    let ghost = ColoredBody { role: BodyRole::HighlightGhost, ..cube.clone() };
    let cases = [
        (vec![cube.clone(), sq.clone()], Some(3)),
        (vec![sq.clone(), cube], Some(2)),
        (vec![ghost, sq.clone()], Some(2)),
        (vec![no_sq.clone(), sq.clone()], Some(2)),
        (vec![one_triangle(), sq.clone()], Some(3)),
        (vec![ColoredBody::default(), sq.clone()], Some(2)),
        (vec![no_slab.clone(), sq], Some(2)),
        (vec![no_sq, no_slab, no_cube, loose(&[], &[])], None),
    ];
    for (i, (bodies, dim)) in cases.iter().enumerate() {
        assert_eq!(top_level_dimension(bodies), *dim, "{i}");
    }
}

#[test]
fn BcovExportDimension__MixingIsSaidOnceAndEachDroppedObjectNamed() {
    let (sq, no_sq) = (flat(square(1.0, 1.0)), flat(Section::default()));
    let (cube, no_cube) = (solid(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)), solid(Solid::default()));
    let mixing = "Mixing 2D and 3D objects is not supported";
    let warnings = |bodies: &[&ColoredBody]| {
        mixed_dimension_warnings(&bodies.iter().map(|b| (*b).clone()).collect::<Vec<_>>())
    };
    let nothing: [&str; 0] = [];
    assert_eq!(warnings(&[&no_sq, &no_cube]), nothing);
    let no_slab = renderable(&[no_sq.clone()]).remove(0);
    assert_eq!(warnings(&[&cube, &no_sq, &no_slab, &ColoredBody::default(), &cube]), nothing);
    let flat_left_out = "Ignoring 2D child object for 3D operation";
    assert_eq!(warnings(&[&cube, &sq, &no_cube, &sq]), [mixing, flat_left_out, flat_left_out]);
    assert_eq!(
        warnings(&[&sq, &no_cube, &loose(&[], &[]), &one_triangle()]),
        [mixing, "Ignoring 3D child object for 2D operation"]
    );
}

#[test]
fn BcovExportSplit__OpenShellsAreWrittenWithTheirColoursAndEmptyOnesAreNot() {
    let shell = ColoredBody { tri_colors: Some(vec![THEME_BODY_COLOR]), ..one_triangle() };
    let bodies = [ColoredBody::default(), loose(&[], &[]), shell, solid(Solid::default())];
    let (out, open) = split_bodies_for_export(&bodies, false, true).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].tris, [0, 1, 2]);
    // The theme's stand-in is written as the colour it stands for.
    assert_eq!(out[0].tri_colors, [DEFAULT_GEOMETRY_COLOR]);
    assert_eq!(open, [3]);
}

#[test]
fn BcovExportSplit__ANumPropOfZeroMeansBarePositions() {
    let mut b = one_triangle();
    Arc::make_mut(b.raw_mesh.as_mut().unwrap()).num_prop = 0;
    let out = split(&[b.clone()]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].verts, b.raw_mesh.as_ref().unwrap().vert_properties);
    assert_eq!(exported(".off", &[b]), "OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n");
}

#[test]
fn BcovExportSplit__InterleavedPartsOfTheSameNameAreGathered() {
    // Each part is two bodies, one of them in two colours, so each is one object.
    let e = eval_src(
        "module two(x) translate([x,0,0]) union() { color(\"red\") cube(1); color(\"blue\") translate([1,0,0]) cube(1); }\
         export_as(\"a\") two(0); export_as(\"b\") two(10); export_as(\"a\") two(3); export_as(\"b\") two(13);",
    );
    let out = split(&e.bodies);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].name, "a");
    assert_eq!(out[1].name, "b");
    for o in &out {
        assert_eq!(o.tri_colors.len(), o.tris.len() / 3);
    }
}

#[test]
fn BcovExportSplit__APartWhoseSurfaceIsAllOneColourIsOneColour() {
    // The two-tone piece is buried in the red block, so no blue is left to see.
    let e = eval_src(
        "export_as(\"p\") { union() { color(\"lime\") cube(1); color(\"blue\") translate([1,0,0]) cube(1); }\
         color(\"red\") translate([-1,-1,-1]) cube(5); }",
    );
    let out = split(&e.bodies);
    assert_eq!(out.len(), 1);
    assert!(out[0].tri_colors.is_empty());
    assert_eq!(out[0].color, RED);
}

#[test]
fn BcovExportSplit__ASheetWithNoThicknessIsNotAnObject() {
    let bodies =
        [solid(cuboid(0.0, 0.0, 0.0, 10.0, 10.0, 10.0)), solid(cuboid(20.0, 0.0, 0.0, 10.0, 10.0, 1e-8))];
    let (out, _) = split_bodies_for_export(&bodies, true, true).unwrap();
    assert_eq!(out.len(), 1);
    assert_float_eq!(out[0].verts.iter().copied().fold(f32::MIN, f32::max), 10);
    let error = export_model(&temp_path("sheet.3mf"), &bodies[1..], &Default::default()).unwrap_err();
    assert_eq!(error, "No geometry to export");
}

#[test]
fn BcovExportSplit__SheetsThatJoinToNothingAreNotAnObject() {
    // Two overlapping sheets, a hair thick or not at all: their union has no faces left.
    for thickness in [0.0, 2e-14] {
        let mut two_tone = painted(lens(0.0, 0.0, 0.0, 1.0, thickness), RED);
        let mut plain = painted(lens(0.5, 0.0, 0.0, 1.0, thickness), RED);
        for name in ["", "part"] {
            if !name.is_empty() {
                two_tone.export_name = Some(name.into());
                plain.export_name = Some(name.into());
                let mut colors = vec![RED; two_tone.solid().num_tri()];
                colors[0] = BLUE;
                two_tone.tri_colors = Some(colors);
            }
            let cube = painted(cuboid(5.0, 5.0, 5.0, 1.0, 1.0, 1.0), RED);
            let out = split(&[two_tone.clone(), plain.clone(), cube]);
            assert_eq!(out.len(), 1, "{name} {thickness}");
            assert_eq!(out[0].verts.iter().copied().fold(f32::MAX, f32::min), 5.0);
            assert!(split(&[two_tone.clone(), plain.clone()]).is_empty(), "{name} {thickness}");
        }
    }
}
#[test]
fn Corners__ASheetOfAnotherColorIsNotAnObject() {
    let sheet = painted(lens(0.0, 0.0, 0.0, 1.0, 1e-8), RED);
    assert!(!sheet.solid().is_empty());
    let out = split(&[sheet, painted(cuboid(5.0, 5.0, 5.0, 1.0, 1.0, 1.0), BLUE)]);
    assert_eq!(out.iter().map(|o| o.color).collect::<Vec<_>>(), [BLUE]);
}

#[test]
fn BcovExportSplit__ALaterBodyCanTakeAwayAWholeColour() {
    // The two-tone body's blue half is inside the later green block and its
    // red half is not, so what is left of it is plain red.
    let e = eval_src(
        "union() { color(\"red\") cube(1); color(\"blue\") translate([5,0,0]) cube(1); }\
         color(\"lime\") translate([4,-1,-1]) cube(3);",
    );
    let out = split(&e.bodies);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].color, RED);
    assert!(out[0].tri_colors.is_empty());
    assert_eq!(out[1].color, LIME);
}

#[test]
fn BcovExportFormats__FaceColoursAreToldApartByEachChannel() {
    let mut o = object(
        &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        &[0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2],
    );
    o.tri_colors = vec![RED, [1.0, 1.0, 0.0, 1.0], [1.0; 4], [1.0, 1.0, 0.0, 1.0]];
    let o = [o];
    let wrl = written(".wrl", |p| write_vrml(p, &o).unwrap());
    assert!(wrl.contains("color [\n        1 0 0,\n        1 1 0,\n        1 1 1,\n      ]"), "{wrl}");
    assert!(wrl.contains("colorIndex [\n      0,\n      1,\n      2,\n      1,\n    ]"), "{wrl}");
    let x3d = written(".x3d", |p| write_x3d(p, &o).unwrap());
    assert!(x3d.contains("colorIndex=\"0 1 2 1\""), "{x3d}");
    assert!(x3d.contains("<Color color=\"1 0 0 1 1 0 1 1 1\" />"), "{x3d}");
}

#[test]
fn BcovExportFormats__TheExtensionIsReadFromTheFileNameAlone() {
    let cube = [solid(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0))];
    let error = |path: &str| export_model(path, &cube, &Default::default()).unwrap_err();
    assert_eq!(error("model"), "Unsupported export format ''");
    assert_eq!(error("model.xyz"), "Unsupported export format '.xyz'");
    assert_eq!(error("dir.stl/model"), "Unsupported export format ''");
}

#[test]
fn BcovExportFormats__AMeshFileHoldsOnlyThe3dPartsOfAMixedModel() {
    // By OpenSCAD: the first object makes it 3D, and the square is ignored.
    let code = "cube(2); translate([10,0]) square(5);";
    let (stl, warnings) = exported_with(".stl", &host_bodies(code), &Default::default());
    assert_near!(stl_volume(&stl), 8, 1e-6);
    assert_eq!(
        warnings,
        ["Mixing 2D and 3D objects is not supported", "Ignoring 2D child object for 3D operation"]
    );
    // The same before a host thickens the square, and with bodies that hold nothing.
    let mut bodies = eval_src(code).bodies;
    bodies.extend([ColoredBody::default(), solid(Solid::default()), loose(&[], &[])]);
    let (stl, warnings) = exported_with(".stl", &bodies, &Default::default());
    assert_near!(stl_volume(&stl), 8, 1e-6);
    assert_eq!(warnings.len(), 2);
    let (amf, warnings) = exported_with(".amf", &bodies, &Default::default());
    assert_eq!(count(&String::from_utf8(amf).unwrap(), "<object"), 1);
    assert_eq!(warnings.len(), 2);
}

#[test]
fn BcovExport2d__SceneryIsLeftOutOfADrawing() {
    let svg = exported(".svg", &host_bodies("%square(50); square([4,3]);"));
    assert_eq!(count(&svg, "<path"), 1);
    assert!(svg.contains("viewBox=\"-1 -4 6 5\""), "{svg}");
}

#[test]
fn BcovExport2d__AModelWithNoAreaIsRefused() {
    let error = |bodies: &[ColoredBody]| write_svg(&temp_path("no.svg"), bodies, &Default::default()).unwrap_err();
    assert_eq!(error(&[solid(Solid::default()), ColoredBody::default()]), "No geometry to export");
    assert_eq!(error(&[loose(&[], &[])]), "Current top level object is not a 2D object.");
}

fn plain_pdf() -> ExportPdfOptions {
    ExportPdfOptions { add_meta_data: false, ..Default::default() }
}
fn pdf_of(bodies: &[ColoredBody], opts: &ExportPdfOptions) -> String {
    written(".pdf", |p| drop(write_pdf(p, bodies, opts).unwrap()))
}

#[test]
fn BcovExport2d__AnEmptyShapeAddsNothingToThePdf() {
    let opts = ExportPdfOptions { show_scale: false, ..plain_pdf() };
    let (sq, none) = (flat(square(10.0, 10.0)), flat(Section::default()));
    assert_eq!(pdf_of(&[sq.clone(), none], &opts), pdf_of(&[sq], &opts));
}

#[test]
fn BcovExport2d__AHullWithNoAreaIsWrittenAsWhatIsLeftOfIt() {
    // The library's hull of fewer than three points is one contour with no points,
    // and of points in a line one with the line's two ends.
    let hull = |points: &[(f64, f64)]| {
        let points: Vec<Vec2> = points.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        flat(CrossSection::hull_points(&points).into())
    };
    let none = hull(&[(0.0, 0.0), (1.0, 1.0)]);
    let line = hull(&[(1.0, 2.0), (3.0, 4.0), (5.0, 6.0)]);
    assert_eq!(none.flat().polygons()[0].len(), 0);
    assert_eq!(line.flat().polygons()[0].len(), 2);
    let sq = flat(square(10.0, 10.0));
    let opts = ExportOptions { pdf: plain_pdf(), ..Default::default() };
    let both = [sq.clone(), none];
    let alone = [sq.clone()];
    assert_eq!(count(&exported(".svg", &both), "M "), 1);
    assert!(exported_with(".pdf", &both, &opts).0 == exported_with(".pdf", &alone, &opts).0);
    assert_eq!(exported(".dxf", &both), exported(".dxf", &alone));
    let dxf = exported(".dxf", &[sq, line]);
    assert!(dxf.contains("LWPOLYLINE\n"));
    let entity = "  0\nLINE\n100\nAcDbEntity\n  8\n0\n100\nAcDbLine\n 10\n1\n 20\n2\n 11\n5\n 21\n6\n";
    assert!(dxf.contains(entity), "{dxf}");
}

#[test]
fn BcovExport2d__ADxfCoordinateReadsBackAsTheSameNumber() {
    // 0.1 + 0.2 needs all 17 digits.
    let dxf = exported(".dxf", &[flat(square(0.1 + 0.2, 1.5))]);
    assert!(dxf.contains(" 10\n0.30000000000000004\n 20\n1.5\n"), "{dxf}");
}

#[test]
fn BcovExport2d__AModelTooBigForThePaperSaysSo() {
    let (pdf, warnings) = exported_with(".pdf", &[flat(square(500.0, 10.0))], &Default::default());
    assert_eq!(
        warnings,
        ["The model is 500 x 10 mm, larger than the printable area of 188.736 x 275.872 mm: \
          it will run off the page. Choose a larger paper size, turn the page or scale the model down."]
    );
    assert!(pdf.starts_with(b"%PDF-1.4"));
}

#[test]
fn BcovExport2d__AGridSizeThatIsNoSizeMeansTwoMillimetres() {
    let grid = |grid_size: f64| {
        pdf_of(&[flat(square(10.0, 10.0))], &ExportPdfOptions { show_grid: true, grid_size, ..plain_pdf() })
    };
    let two = grid(2.0);
    assert!(grid(5.0) != two);
    for size in [0.0, 0.5, -3.0, f64::NAN] {
        assert!(grid(size) == two, "{size}");
    }
}

#[test]
fn BcovExport2d__AStreamDeflateCannotShrinkIsWrittenRaw() {
    // Neither stroked nor filled: a few dozen characters of path and no more,
    // ended with `n`, which paints nothing.
    let opts = ExportPdfOptions { show_scale: false, stroke: false, ..Default::default() };
    // Coordinates with nothing in common, so there is nothing to compress. Our deflate still takes a few
    // bytes off the triangle of the C++ test, but not off a line.
    let line = CrossSection::hull_points(&[(0.0, 0.0), (11.5, 16.0), (23.0, 32.0)].map(|p| Vec2::new(p.0, p.1)));
    let pdf = pdf_of(&[flat(line.into())], &opts);
    assert!(!pdf.contains("/FlateDecode"), "{pdf}");
    let stream = pdf_stream(&pdf);
    assert!(pdf.contains(&format!("/Length {} >>", stream.len())), "{pdf}");
    assert!(stream.ends_with("h\nn\nQ\n"), "{stream}");
    let shape = flat(polygon(&[(0.0, 0.0), (23.7193, 4.8261), (9.0467, 31.5982)]));
    let stream = pdf_stream(&pdf_of(&[shape], &opts));
    // 23.7193 x 31.5982 mm about the page's middle, (297.5, 421) points.
    for part in ["263.882", "331.117", "376.215", "465.784", "h\nn\nQ\n"] {
        assert!(stream.contains(part), "{part} in {stream}");
    }
}

#[test]
fn BcovExport2d__PdfNumbersAreNeverMinusZeroOrInfinite() {
    let opts = ExportPdfOptions { show_scale: false, stroke_width: INF, ..Default::default() };
    // A hair wider than A4's 595 points, so its left edge is at -0.00002.
    let shape = flat(polygon(&[(0.0, 0.0), (209.90279, 0.0), (0.0, 25.4)]));
    let stream = pdf_stream(&pdf_of(&[shape], &opts));
    assert!(stream.contains("\n0 w\n"), "{stream}");
    assert!(stream.contains("\n0 385 "), "{stream}");
    assert!(!stream.contains("-0"), "{stream}");
}

#[test]
fn BcovExportPov__AnObjectWithNoFacesIsNeitherWrittenNorMeasured() {
    let tri = object(&[0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0], &[0, 1, 2]);
    let pov = |objects: &[ExportObject]| written(".pov", |p| write_pov(p, objects, None).unwrap());
    assert_eq!(pov(&[object(&[100.0; 3], &[]), tri.clone()]), pov(&[tri]));
}

#[test]
fn BcovExportPov__ACoordinateReadsBackAsTheSameFloat() {
    // This float needs all nine digits: with eight, 0.11862504, it is the one below.
    let tri = object(&[0.118625045, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0], &[0, 1, 2]);
    assert_ne!(0.11862504f32, 0.118625045f32);
    let pov = written(".pov", |p| write_pov(p, &[tri], None).unwrap());
    assert!(pov.contains("<0.118625045, 0, 0>"), "{pov}");
}

#[test]
fn BcovExportPov__NumbersThatAreNotFiniteAreWrittenAsZero() {
    let camera = ExportPovCamera { distance: INF, vpt: [f64::NAN, 0.0, 0.0], ..Default::default() };
    let mut tri = object(&[0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0], &[0, 1, 2]);
    tri.color = [f32::NAN, 0.5, 1.0, 1.0];
    let pov = written(".pov", |p| write_pov(p, &[tri], Some(&camera)).unwrap());
    assert!(pov.contains(" location <0, 0, 0>\n"), "{pov}");
    assert!(pov.contains("translate <0, 0, 0>\n"), "{pov}");
    assert!(pov.contains("rgbf <0, 0.5, 1, 0>"), "{pov}");
}

// -- mesh_check ---------------------------------------------------------------

/// A tetrahedron with vertex 4 half way along the edge from 0 to 3: the face on one side of the edge is
/// split there, the face `back` on the other side is whole, and the zero-area face `sliver` joins them.
fn t_joint(axis: usize, back: [u64; 3], sliver: [u64; 3]) -> MeshGL64 {
    let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.5]];
    let verts = points.map(|p| [0, 1, 2].map(|k| p[(k + axis) % 3])).concat();
    mesh64(&verts, &[&[0, 2, 1, 0, 1, 4, 4, 1, 3, 1, 2, 3], &back[..], &sliver].concat())
}
fn turned(f: [u64; 3], by: usize) -> [u64; 3] {
    [0, 1, 2].map(|k| f[(k + by) % 3])
}

#[test]
fn BcovSliverStrip__ATJointIsClosedWhateverItsAxisAndHoweverItsFacesStart() {
    for axis in 0..3 {
        for r in 0..3 {
            let mesh = t_joint(axis, turned([0, 3, 2], r), turned([0, 4, 3], r));
            assert_eq!(check_mesh(&mesh).summary(), "1 degenerate face");
            let (out, report) = strip_slivers(&mesh);
            assert_eq!(check_mesh(&out).summary(), "", "{axis}{r}");
            assert_eq!(out.tri_verts.len(), 6 * 3); // the whole face became two
            assert_eq!((report.removed, report.restitched, report.needles), (1, 1, 0));
        }
    }
}

#[test]
fn BcovSliverStrip__AReversedNeighbourIsSplitWithoutBeingTurnedRound() {
    for r in 0..3 {
        // The whole face is wound against the rest.
        let (out, report) = strip_slivers(&t_joint(0, turned([3, 0, 2], r), [0, 4, 3]));
        assert_eq!(report.restitched, 1);
        // Still closed, and the two halves disagree with their neighbours on
        // their outer edges: 0-4, 4-3, 3-2 and 2-0.
        assert_eq!(check_mesh(&out).summary(), "4 inconsistently wound edges");
    }
}

#[test]
fn BcovSliverStrip__AStackOfSliversNeverLeavesAHole() {
    // An edge halved again and again towards one end, each half joined to the
    // last by a zero-area face, so they clear a layer at a time. A stack deeper
    // than the twelve passes allowed is left with some, but still closed.
    for n in [5, 13] {
        let mut verts = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let mut tris = vec![0, 2, 1, 1, 2, 3, 0, 3, 2];
        let mut outer = 1;
        for i in 0..n {
            let mid = 4 + i as u64;
            verts.extend([0.5f64.powi(i + 1), 0.0, 0.0]);
            tris.extend([0, outer, mid, mid, outer, 3]);
            outer = mid;
        }
        tris.extend([0, outer, 3]);
        let mesh = mesh64(&verts, &tris);
        assert!(check_mesh(&mesh).ok());
        assert_eq!(check_mesh(&mesh).degenerate_faces, n as usize);
        let (out, report) = strip_slivers(&mesh);
        let after = check_mesh(&out);
        assert!(after.ok(), "{}", after.summary());
        if n == 5 {
            assert_eq!(after.degenerate_faces, 0);
        } else {
            assert_eq!(report.passes, 12);
        }
    }
}

#[test]
fn BcovSliverStrip__ACornerInTwoCopiesBecomesOne() {
    // The tetrahedron's top is vertex 3 for two faces and vertex 4 for the
    // third, with a needle along each edge between them.
    let mesh = mesh64(
        &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        &[0, 2, 1, 0, 1, 3, 1, 2, 4, 0, 3, 2, 3, 1, 4, 4, 2, 3],
    );
    assert_eq!(check_mesh(&mesh).summary(), "2 degenerate faces, 1 unwelded vertex");
    let (out, report) = strip_slivers(&mesh);
    assert_eq!(out.tri_verts, [0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2]);
    assert_eq!((report.needles, report.restitched), (2, 0));
}

#[test]
fn BcovMeshCheck__AFaceNamingAVertexThatDoesNotExistIsReported() {
    // A whole tetrahedron and one face too many, naming the first vertex past the
    // end or one far past it.
    let tetra = mesh64(
        &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        &[0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2],
    );
    for missing in [4, 1_000_000, (1 << 32) + 1] {
        for corner in 0..3 {
            let mut mesh = tetra.clone();
            mesh.tri_verts.extend((0..3).map(|i| if i == corner { missing } else { i }));
            let d = check_mesh(&mesh);
            assert_eq!(d.summary(), "1 face naming a missing vertex", "{missing} {corner}");
            assert!(!d.manifold());
            // Repair drops it; strip has no business with it and leaves it be.
            let (out, repaired) = repair_mesh(&mesh, DEFAULT_WELD_TOLERANCE);
            assert_eq!(out.tri_verts, tetra.tri_verts);
            assert_eq!(repaired.summary(), "1 degenerate face dropped");
            let (out, stripped) = strip_slivers(&mesh);
            assert_eq!(out.tri_verts.len(), 15);
            assert_eq!(stripped.passes, 0);
        }
    }
}

#[test]
fn BcovMeshCheck__CopiesOfAVertexThatManifoldNamesAreOneVertex() {
    // A cube with normals has three copies of each corner, one for each face there.
    let cube = cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0).calculate_normals(0, 60.0);
    let mut mesh = cube.get_mesh_gl64(-1);
    assert_eq!(mesh.num_vert(), 24);
    assert_eq!(check_mesh(&mesh).summary(), "");
    assert_eq!(check_mesh(&cube.get_mesh_gl(-1)).summary(), "");
    assert!(check_export_bodies(&[solid(cube)]).is_empty());
    // A hole is still a hole, and a copy of nothing is a missing vertex.
    let mut open = mesh.clone();
    open.tri_verts.truncate(open.tri_verts.len() - 3);
    assert_eq!(check_mesh(&open).summary(), "3 boundary edges");
    let corner = mesh.merge_from_vert[0];
    let faces = mesh.tri_verts.iter().filter(|v| **v == corner).count();
    let missing = |faces: usize| match faces {
        1 => "1 face naming a missing vertex".to_string(),
        n => format!("{n} faces naming a missing vertex"),
    };
    for nowhere in [24, 1 << 40] {
        let mut lost = mesh.clone();
        lost.merge_to_vert[0] = nowhere;
        let said = check_mesh(&lost).summary();
        assert!(said.contains(&missing(faces)), "{said}");
    }
    // One that names no vertex is no copy, nor is one whose other half is missing.
    mesh.merge_from_vert.push(24);
    mesh.merge_to_vert.push(0);
    mesh.merge_from_vert.push(mesh.merge_to_vert[0]);
    assert_eq!(check_mesh(&mesh).summary(), "");
    mesh.tri_verts[0] = 24;
    let said = check_mesh(&mesh).summary();
    assert!(said.contains(&missing(1)), "{said}");
}

#[test]
fn BcovMeshCheck__AMeshWithNoRoomForAPositionHasNoVertices() {
    // Fewer than three values a vertex cannot be read as positions two or one apart.
    let mesh = MeshGL64 { num_prop: 1, ..mesh64(&[0.0, 0.0, 0.0, 1.0], &[0, 1, 3]) };
    assert_eq!(check_mesh(&mesh).summary(), "1 face naming a missing vertex");
}

#[test]
fn BcovMeshRepair__AHoleOfAnySizeIsClosed() {
    // A cone without its base, whose rim has more than 100,000 edges.
    let rim = 100_002;
    let (mut points, mut faces) = (vec![], vec![]);
    for i in 0..rim {
        let a = 2.0 * std::f64::consts::PI * i as f64 / rim as f64;
        points.extend([1000.0 * a.cos(), 1000.0 * a.sin(), 0.0]);
        faces.extend([i, (i + 1) % rim, rim]);
    }
    points.extend([0.0, 0.0, 1000.0]);
    let cone = mesh64(&points, &faces);
    assert_eq!(check_mesh(&cone).summary(), "100002 boundary edges");
    let (out, report) = repair_mesh(&cone, DEFAULT_WELD_TOLERANCE);
    assert_eq!(check_mesh(&out).summary(), "");
    assert_eq!(report.summary(), "1 hole filled (100000 triangles)");
}

#[test]
fn BcovMeshRepair__AHoleWithNoRimOfItsOwnIsReportedOpen() {
    // A whole tetrahedron with a fin on its edge from 1 to 2: that edge has three
    // faces, so the fin's other two edges are open and lead back to nothing.
    let points = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let faces = [0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2, 1, 2, 4];
    let (out, report) = repair_mesh(&mesh64(&points, &faces), DEFAULT_WELD_TOLERANCE);
    assert_eq!(out.tri_verts, faces);
    assert_eq!(report.summary(), "1 hole left open");
    assert!(!report.did_anything());
    // Without the face 0 3 2 there is a hole to fill as well.
    let faces = [&faces[..9], &faces[12..]].concat();
    let (out, report) = repair_mesh(&mesh64(&points, &faces), DEFAULT_WELD_TOLERANCE);
    assert_eq!(check_mesh(&out).summary(), "2 boundary edges, 1 non-manifold edge");
    assert_eq!(report.summary(), "1 hole filled (1 triangles), 1 hole left open");
}

#[test]
fn BcovMeshRepair__AMeshOfNothingButDegenerateFacesComesOutEmpty() {
    let mesh = mesh64(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0, 1, 2]);
    let (out, report) = repair_mesh(&mesh, 1e-6);
    assert!(out.tri_verts.is_empty());
    assert_eq!((report.dropped_degenerate, report.filled_holes), (1, 0));
}

// -- manifold_cache -----------------------------------------------------------

#[test]
fn BcovCache__EntriesNoRecentRenderUsedAreDropped() {
    let cache = ManifoldCache::new(2);
    for key in ["idle", "touched", "read"] {
        cache.put(key, CachedSubtree::default());
    }
    for render in 0..5 {
        cache.begin_render();
        cache.touch("touched");
        cache.touch("no such key"); // and does not make one
        assert!(cache.get("read").is_some());
        assert_eq!(cache.size(), if render < 2 { 3 } else { 2 }, "{render}");
    }
    assert!(cache.get("idle").is_none());
    assert!(cache.get("touched").is_some());
}

#[test]
fn BcovCache__AnAnimationKeepsItsStillPartsAndForgetsTheRest() {
    let cache = Arc::new(ManifoldCache::new(1));
    let mut size = 0;
    for frame in 0..6 {
        let code = format!("sphere(5); translate([{},0,0]) cube(2);", 20 + frame);
        let e = eval_src_with_cache(&code, &cache);
        // The sphere and the cube are hits from the second frame on.
        assert_eq!(e.ev.generated_node_count, if frame == 0 { 3 } else { 1 });
        if frame == 2 {
            size = cache.size();
        }
        if frame > 2 {
            assert_eq!(cache.size(), size);
        }
    }
}

#[test]
fn BcovCache__AFunctionAnywhereInAParameterKeepsANodeOut() {
    let function = || Value::Closure(Rc::new(Closure::default()));
    let has_closure = |v: Value| {
        let parent = node("union", [], vec![node("cube", [("size", v)], vec![]), node("cube", [], vec![])]);
        let of = |n: &CsgRef| cache_key(n).unwrap().has_closure;
        let all = of(&parent);
        assert_eq!(all, of(&parent.children[0]));
        assert!(!of(&parent.children[1]));
        all
    };
    let object = |v: Value| Value::object(vec![("a".into(), num(1.0)), ("b".into(), v)]);
    assert!(!has_closure(num(1.0)));
    assert!(has_closure(function()));
    assert!(has_closure(Value::list(vec![num(1.0), function()])));
    assert!(!has_closure(Value::nums([1.0, 2.0])));
    assert!(has_closure(object(function())));
    assert!(!has_closure(object(num(2.0))));
}

// -- csg_generate -------------------------------------------------------------

/// The source line each solid's surface is attributed to, one per run.
fn lines_of(e: &Evaluated) -> Vec<i32> {
    let ids = e.bodies.iter().flat_map(|b| b.solid().get_mesh_gl(-1).run_original_id);
    let mut lines: Vec<i32> = ids.map(|id| e.ev.id_to_node.get(&id).map_or(0, |n| n.position.line)).collect();
    lines.sort_unstable();
    lines
}
fn cached() -> EvalOptions {
    EvalOptions { cache: Some(Arc::default()), ..Default::default() }
}
/// How much of a body's surface each colour covers.
fn areas_by_color(b: &ColoredBody) -> Vec<(Rgba, f64)> {
    let m = b.solid().get_mesh_gl(-1);
    let mut areas: Vec<(Rgba, f64)> = vec![];
    for (t, tri) in m.tri_verts.chunks_exact(3).enumerate() {
        let [p, q, r] = [0, 1, 2].map(|k| {
            let v = m.get_vert_pos(tri[k] as usize).map(f64::from);
            Vec3::new(v[0], v[1], v[2])
        });
        let color = b.tri_colors.as_ref().map_or(b.color.unwrap_or(THEME_BODY_COLOR), |c| c[t]);
        let area = length(cross(q - p, r - p)) / 2.0;
        match areas.iter_mut().find(|a| a.0 == color) {
            Some(a) => a.1 += area,
            None => areas.push((color, area)),
        }
    }
    areas
}
/// These colours and no others, each with its area.
fn expect_areas(b: &ColoredBody, want: &[(Rgba, f64)]) {
    let areas = areas_by_color(b);
    assert_eq!(areas.len(), want.len(), "{areas:?}");
    for (color, area) in want {
        assert_near!(areas.iter().find(|a| a.0 == *color).expect("no such colour").1, *area, 1e-3);
    }
}

#[test]
fn BcovGenerate__ACachedOffsetUnderAnotherOpIsNotKeptIn2d() {
    // Only a solid's offset() writes its body to .csg; a 2D one is written as
    // the call, whether it was just built or came from the cache.
    for (code, kept, volume) in [
        ("linear_extrude(2) offset(delta=1) square(5);", 0, 7 * 7 * 2),
        ("translate([1,0,0]) offset(delta=1) cube(5);", 1, 7 * 7 * 7),
    ] {
        let cache = Arc::default();
        let (first, again) = (eval_src_with_cache(code, &cache), eval_src_with_cache(code, &cache));
        assert_eq!(again.ev.generated_node_count, 0);
        for e in [first, again] {
            let offset = &e.tree[0].children[0];
            assert_eq!(offset.kind, "offset");
            assert_eq!(offset.bodies.borrow().len(), kept);
            assert_near!(e.bodies[0].solid().volume(), volume, 1e-6);
        }
    }
}

#[test]
fn BcovGenerate__AnErrorRaisedWhileBuildingGeometryIsNotSwallowed() {
    // The field function runs while the surface is built, not while the script is read.
    let error =
        eval_error("levelset(function(x,y,z) assert(x < 0, \"field failed\") x, [[-1,-1,-1],[1,1,1]], 0, edge=1);");
    assert!(error.contains("field failed"), "{error}");
}

#[test]
fn BcovGenerate__ACachedMinuendUsedTwiceCutsInEachPartsOwnColour() {
    // Three blocks in a row, the last merged onto the union of the first two,
    // with an empty part and one buried in the last. The second use is a
    // cache hit, and is notched across the red and blue ones.
    let mut e = prepare(
        "module row() union() {\
           union() { color(\"red\") cube(10); color(\"blue\") translate([10,0,0]) cube(10); }\
           color(\"white\") cube(0);\
           color(\"lime\") translate([20,0,0]) cube(10);\
           color(\"white\") translate([22,2,2]) cube(2);\
         }\
         row(); translate([0,30,0]) difference() { row(); translate([5,2,5]) cube([10,6,10]); }\
         translate([0,60,0]) row();",
        cached(),
    );
    e.ev.keep_minuend_color = true;
    e.tree = e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    e.bodies = e.ev.generate_tree(&e.tree).unwrap();
    assert_eq!(e.bodies.len(), 3);
    for i in [0, 2] {
        assert_near!(e.bodies[i].solid().volume(), 3000, 1e-6);
        expect_areas(&e.bodies[i], &[(RED, 500.0), (BLUE, 400.0), (LIME, 500.0)]);
    }
    assert_near!(e.bodies[1].solid().volume(), 2700, 1e-6);
    // Each half loses 5x6 of its top and gains a 6x5 end, 5x6 floor and two 5x5 sides.
    expect_areas(&e.bodies[1], &[(RED, 500.0 - 30.0 + 110.0), (BLUE, 400.0 - 30.0 + 110.0), (LIME, 500.0)]);
}

#[test]
fn BcovGenerate__PausingToLookAtAPartialModelChangesNoAttribution() {
    // A debugger draws what is resolved so far, which fills the cache before
    // the tree is numbered. The finished model must still know its lines.
    let code = "sphere(5, $fn=8);\n\
                translate([20,0,0])\n  \
                  sphere(5, $fn=8);\n\
                union() {\n  \
                  translate([40,0,0]) cube(4);\n  \
                  translate([60,0,0]) cube(5);\n\
                }\n\
                cube(1);\n";
    let partial = Rc::new(Cell::new(0));
    let drawn = partial.clone();
    let hooks = DebugHooks {
        debug: Some(Rc::new(move |stop| {
            if stop.line == 8 && !stop.expr_level {
                drawn.set((stop.generate_partial)().unwrap().len());
            }
            DebugAction::default()
        })),
        ..Default::default()
    };
    let mut e = prepare(code, EvalOptions { hooks, ..cached() });
    e.bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
    assert_eq!(partial.get(), 3);
    assert_eq!(lines_of(&e), [1, 3, 5, 6, 8]);
}

#[test]
fn BcovGenerate__AShapeFirstBuiltToBeMeasuredBelongsToTheLineThatDrawsIt() {
    // The measured sphere is never drawn, but it is what the cache holds.
    let cache = Arc::default();
    for render in 0..2 {
        let e = eval_src_with_cache("x = render() { sphere(5, $fn=8); };\n\nsphere(5, $fn=8);\n", &cache);
        assert_eq!(lines_of(&e), [3], "{render}");
    }
}

#[test]
fn BcovGenerate__AShapeMeasuredTwiceIsAttributedToNoLine() {
    // The second measurement comes from the cache, and is thrown away like the first.
    let e = eval_src_with(
        "x = render() { sphere(5, $fn=8); };\n\
         y = render() { sphere(5, $fn=8); };\n\
         if (x.volume == y.volume && x.volume > 0) cube(1);\n",
        cached(),
    );
    assert_eq!(lines_of(&e), [3]);
    assert_eq!(e.ev.id_to_node.len(), 1);
}

#[test]
fn BcovGenerate__AStepWhoseOwnBodyLeftTheCacheStillExportsAsACall() {
    // Two caches, one holding only what the whole model came to.
    let code = "linear_extrude(5) offset(r=1) square(10);";
    let (all, top) = (Arc::default(), Arc::<ManifoldCache>::default());
    let first = eval_src_with_cache(code, &all);
    let key = &cache_key(&first.tree[0]).unwrap().text;
    top.put(key, all.get(key).unwrap());
    let again = eval_src_with_cache(code, &top);
    assert_eq!(again.ev.generated_node_count, 0);
    assert_eq!(csg_text(&again.tree), csg_text(&first.tree));
    assert!(csg_text(&first.tree).contains("offset("));
}

#[test]
fn BcovGenerate__ACachedCutKeepsItsColoursWhenOneOperandNeverTouchedIt() {
    // The green cylinder is nowhere near the cut, so it has no face to colour.
    let code = "difference() {\n  color(\"red\") cube(10);\n  color(\"blue\") translate([5,5,5]) cube(10);\n  \
                color(\"lime\") translate([50,0,0]) cylinder(r=1, h=1);\n}\n";
    let cache = Arc::default();
    for _ in 0..2 {
        let e = eval_src_with_cache(&format!("{code}translate([30,0,0]) {code}"), &cache);
        assert_eq!(e.bodies.len(), 2);
        for b in &e.bodies {
            expect_areas(b, &[(RED, 600.0 - 75.0), (BLUE, 75.0)]);
        }
    }
}

// -- csg_resolve --------------------------------------------------------------

#[test]
fn BcovResolve__TheRootModifierKeepsAHighlightInsideIt() {
    let e = evaluate_src("module m() { cube(5); #translate([10,0,0]) cube(2); } cube(50); !m();");
    assert_eq!(e.bodies.len(), 2);
    assert_eq!(e.bodies[0].role, BodyRole::ShowOnly);
    assert_near!(e.bodies[0].solid().volume(), 125, 1e-9);
    assert_eq!(e.bodies[1].role, BodyRole::Highlight);
    assert_near!(e.bodies[1].solid().volume(), 8, 1e-9);
}

#[test]
fn BcovResolve__CoverageListsAnImportedLibrarysDeclarations() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "g = 1;\nfunction hit(x) = x + g;\nfunction miss(x) = x;\n");
    let main = dir.write("main.scad", &format!("b = import(\"{lib}\");\necho(b.hit(1), b.hit(2));\n"));
    let ast = get_ast_from_file(&main, false, true).unwrap();
    let mut run = FileRun::new(&ast, &main, EvalOptions { coverage: true, ..Default::default() });
    run.run(false);
    assert_eq!(*run.log.borrow(), ["ECHO: 2, 3"]);
    let result = run.ev.coverage_result.expect("coverage is on");
    let hits = |kind: CoverageKind| -> BTreeMap<i32, u32> {
        let spans = result.spans.iter().filter(|s| s.position.origin.ends_with("lib.scad") && s.kind == kind);
        spans.map(|s| (s.position.line, s.hits)).collect()
    };
    assert_eq!(hits(CoverageKind::Body), BTreeMap::from([(2, 2), (3, 0)]));
    assert_eq!(hits(CoverageKind::Statement).get(&1), Some(&1));
}

// -- export_csg ---------------------------------------------------------------

fn csg_text(tree: &[CsgRef]) -> String {
    written(".csg", |p| drop(write_csg(p, tree).unwrap()))
}
fn csg_of(code: &str) -> String {
    csg_text(&eval_src(code).tree)
}
fn volume_of(code: &str) -> f64 {
    let e = eval_src(code);
    e.bodies.iter().filter(|b| !b.is_modifier_ghost()).filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum()
}
const SQUARE_CALL: &str = "square(size = [1, 1], center = false);\n";

#[test]
fn BcovExportCsg__WhatDrawsNothingIsLeftOut() {
    // Each of these is an empty object in OpenSCAD 2026.11-RC1.
    for nothing in [
        "cube([1/0,1,1]);",
        "cube([1,-1,1]);",
        "sphere(0);",
        "circle(0);",
        "circle(-3);",
        "square([0,1]);",
        "square([1,-1]);",
        "square([1/0,1]);",
        "cylinder(h=1, r1=-1, r2=2);",
        "cylinder(h=1, r1=1, r2=-2);",
        "cylinder(h=1, r=0);",
        "rotate_extrude(angle=0) translate([2,0]) square(1);",
        "intersection_for(i=[0,1]) cube([i,1,1]);",
        "fill() %square(9);",
        "mesh_repair() difference() { #cube(1); translate([-1,-1,-1]) cube(5); }",
    ] {
        assert_eq!(csg_of(&format!("{nothing} square(1);")), SQUARE_CALL, "{nothing}");
    }
}

#[test]
fn BcovExportCsg__AnOffsetByInfinityIsLeftOutAsItIsNotDrawn() {
    assert!(eval_src("offset(r=1/0) square(1);").bodies.is_empty());
    assert_eq!(csg_of("offset(r=1/0) square(1); square(1);"), SQUARE_CALL);
}

#[test]
fn BcovExportCsg__AnOpenInsideOutSurfaceKeepsTheFacesTheScriptGave() {
    // Closed, it would have been turned round when drawn, and written so.
    let points = "[[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 5]]";
    for faces in ["[[0, 2, 1], [0, 1, 3], [1, 2, 3]]", "[[0, 1, 2], [0, 3, 1], [1, 3, 2]]"] {
        let text = csg_of(&format!("polyhedron({points}, {faces});"));
        assert!(text.contains(&format!("faces = {faces}")), "{text}");
    }
}

#[test]
fn BcovExportCsg__AFinishedShapeIsWrittenWithoutItsScenery() {
    for (code, volume) in [
        ("mesh_repair() { cube(2); %cube(9); }", 8),
        ("mesh_repair() difference() { cube(2); #translate([1,1,1]) cube(9); }", 7),
        ("mesh_repair() { cube(0); cube(2); }", 8),
    ] {
        let text = csg_of(code);
        assert_near!(volume_of(&text), volume, 1e-6);
        assert_eq!(count(&text, "polyhedron("), 1, "{text}");
    }
}

#[test]
fn BcovExportCsg__AnOpenShellIsWrittenAsItsTriangles() {
    assert_eq!(
        csg_of("minkowski_difference() polyhedron([[0,0,0],[1,0,0],[0,1,0]], [[0,1,2]]);"),
        "polyhedron(points = [[0, 0, 0], [1, 0, 0], [0, 1, 0]], faces = [[0, 1, 2]], convexity = 10);\n"
    );
}

#[test]
fn BcovExportCsg__AColourInsideAFinishedShapeIsWritten() {
    let inside = csg_of("simplify() color(\"red\") cube(1);");
    assert!(inside.starts_with("color([1, 0, 0, 1]) {\n\tpolyhedron("), "{inside}");
    // One outside is written once, by the color() itself.
    assert_eq!(count(&csg_of("color(\"red\") roof() square(4);"), "color("), 1);
}

/// What import() makes, with these bodies.
fn imported(color: Value, bodies: Vec<ColoredBody>) -> [CsgRef; 1] {
    let n = node("import", [("color", color)], vec![]);
    n.bodies.replace(bodies);
    [n]
}

#[test]
fn BcovExportCsg__ACornerKeptOncePerFaceIsOnePoint() {
    let cube = cuboid(0.0, 0.0, 0.0, 2.0, 2.0, 2.0).calculate_normals(0, 60.0);
    assert!(cube.get_mesh_gl64(-1).num_vert() > 8);
    let text = csg_text(&imported(Value::Undef, vec![solid(cube)]));
    let points = &text[..text.find("faces").unwrap()];
    assert_eq!(count(points, "["), 8 + 1, "{text}");
    assert_near!(volume_of(&text), 8, 1e-6);
}

#[test]
fn BcovExportCsg__AFinishedShapeOfAnotherColourSaysWhich() {
    // As a file with its own colours, imported inside a color(), and a body with nothing in it.
    let red = painted(cuboid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), RED);
    let blue = painted(cuboid(2.0, 0.0, 0.0, 1.0, 1.0, 1.0), BLUE);
    let text = csg_text(&imported(Value::nums([1.0, 0.0, 0.0, 1.0]), vec![ColoredBody::default(), red, blue]));
    assert_eq!(count(&text, "polyhedron("), 2, "{text}");
    assert_eq!(count(&text, "color("), 1, "{text}");
    assert!(text.contains("color([0, 0, 1, 1])"), "{text}");
}

#[test]
fn BcovExportCsg__PathsThatCancelOutLeaveNoOutline() {
    // Drawn twice, a path is inside an even number of outlines.
    let code = "polygon([[0,0],[4,0],[0,4]], paths=[[0,1,2],[0,1,2]]);";
    for b in &eval_src(code).bodies {
        assert!(b.section.as_ref().is_none_or(|s| s.is_empty()));
    }
    assert_eq!(csg_of(&format!("{code} square(1);")), format!("union();\n{SQUARE_CALL}"));
}

#[test]
fn BcovExportCsg__AColourThatCannotBeReadChangesNothing() {
    assert_eq!(csg_of("color(\"nosuch\") cube(1);"), "cube(size = [1, 1, 1], center = false);\n");
}

#[test]
fn BcovExportCsg__EachAxisOfAnExtrusionsScaleAndSlantIsWritten() {
    assert!(csg_of("linear_extrude(2, scale=[1,2]) square(1);").contains("scale = [1, 2]"));
    // `v` leans the extrusion: half a unit sideways per unit up.
    let slant = |v: &str| csg_of(&format!("linear_extrude(v={v}) square(1);"));
    assert!(slant("[0,1,2]").starts_with("multmatrix([[1, 0, 0, 0], [0, 1, 0.5, 0], "));
    assert!(slant("[1,0,2]").starts_with("multmatrix([[1, 0, 0.5, 0], [0, 1, 0, 0], "));
}

#[test]
fn BcovExportCsg__AnExplicitFnKeepsACurveEditableDespiteFe() {
    // $fn wins over $fe, so the side count does not hang on the outline.
    let text = csg_of("rotate_extrude($fe=0.05, $fn=8) translate([2,0]) square(1);");
    assert!(text.starts_with("rotate_extrude(angle = 360, "), "{text}");
    assert!(text.contains("$fn = 8"), "{text}");
}

#[test]
fn BcovExportCsg__AFileThatCannotBeWrittenIsAnError() {
    let dir = Dir::new();
    let error = write_csg(dir.path(), &eval_src("cube(1);").tree).unwrap_err();
    assert_eq!(error, format!("Could not open '{}' for writing", dir.path()));
}
