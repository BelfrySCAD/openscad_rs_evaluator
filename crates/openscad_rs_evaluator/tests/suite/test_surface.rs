//! surface(): height maps from text files and images.

use crate::common::*;
use manifold_rust::manifold::Manifold;

/// What `surface(file, args)` makes of a file with these bytes.
fn surface(name: &str, bytes: impl AsRef<[u8]>, args: &str) -> Evaluated {
    let path = temp_path(name);
    std::fs::write(&path, bytes).unwrap();
    let e = eval_src(&format!("surface(file=\"{path}\"{args});"));
    std::fs::remove_file(&path).unwrap();
    e
}
/// A grey picture, its top line first.
fn grey_png(w: u32, h: u32, pixels: Vec<u8>) -> Vec<u8> {
    let mut png = std::io::Cursor::new(vec![]);
    image::GrayImage::from_raw(w, h, pixels).unwrap().write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}
fn cube_at(size: Vec3, at: Vec3) -> Solid {
    Solid::from(Manifold::cube(size, false).translate(at))
}

#[test]
fn Surface__DatFileHeightsMatchExactVertexPositions() {
    // The base sits at min(1, lowest height) - 1: -1 here, since the data reaches 0. Checked against
    // OpenSCAD 2026.02.01.
    let e = surface("terrain.dat", "0 0 0\n0 5 0\n0 0 0\n", ", center=false");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.min.x, 0.0, 1e-9);
    assert_near!(bounds.max.x, 2.0, 1e-9);
    assert_near!(bounds.min.z, -1.0, 1e-9);
    assert_near!(bounds.max.z, 5.0, 1e-9);
}

#[test]
fn Surface__DatFirstLineIsYZero() {
    // OpenSCAD puts the FIRST line of the file at y = 0 (checked, 2026.02.01).
    let e = surface("rows.dat", "0 0 0\n9 9 9\n", "");
    assert!(e.bodies[0].body.is_some());
    let edge_top = |y0: f64| {
        let slab = cube_at(Vec3::new(4.0, 0.2, 40.0), Vec3::new(-1.0, y0, -20.0));
        e.bodies[0].solid().clone().meet(&slab).bounding_box().max.z
    };
    assert!(edge_top(-0.1) < 3.0); // y = 0 holds the first line's 0s
    assert_near!(edge_top(0.9), 9.0, 1e-9); // y = 1 holds the 9s
}

#[test]
fn Surface__CenterTrueOffsetsXyAroundOrigin() {
    let e = surface("terrain_center.dat", "1 1 1\n1 1 1\n1 1 1\n", ", center=true");
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.min.x, -1.0, 1e-9); // (cols-1)/2 = 1
    assert_near!(bounds.max.x, 1.0, 1e-9);
}

#[test]
fn Surface__FlatGridVolumeMatchesFootprintTimesHeight() {
    let e = surface("flat.dat", "3 3 3\n3 3 3\n3 3 3\n", "");
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 2.0 * 2.0 * 3.0, 1e-6); // (cols-1)*(rows-1)*height
}

#[test]
fn Surface__EmptyOrMissingFileDrawsNothingAndTheScriptCarriesOn() {
    // An empty file silently, a missing one with a warning.
    let path = temp_path("empty.dat");
    std::fs::write(&path, "").unwrap();
    let e = eval_src(&format!("surface(file=\"{path}\"); surface(\"/nonexistent/nope.dat\"); cube(1);"));
    std::fs::remove_file(&path).unwrap();
    let volume: f64 = e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum();
    assert_near!(volume, 1.0, 1e-9);
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0], "WARNING: The file '/nonexistent/nope.dat' couldn't be opened.");
}

#[test]
fn Surface__UniformGrayImageVolumeMatchesLuminanceFormula() {
    let e = surface("flat.png", grey_png(3, 3, vec![128; 9]), "");
    assert!(e.bodies[0].body.is_some());
    // Grey 128 is 128*257 of 65535: height 50.196. The base sits 1 below the lowest height, so a flat
    // image is a slab 1 thick. Checked against OpenSCAD 2026.02.01: volume 4, z 49.196..50.196.
    let height = 128.0 * 257.0 / 65535.0 * 100.0;
    assert_near!(e.bodies[0].solid().volume(), 2.0 * 2.0 * 1.0, 1e-9);
    assert_near!(e.bodies[0].solid().bounding_box().max.z, height, 1e-9);
}

/// OpenSCAD 2026.11-RC1 goes by the PNG signature alone, whatever the file is called; everything
/// else is a text grid. JPEG, BMP and GIF are ours, and are likewise told by how the file begins.
#[test]
fn Surface__TheFilesContentDecidesBetweenImageAndGrid() {
    for name in ["grid.png", "grid.JPG", "grid.jpeg", "grid.bmp", "grid.gif"] {
        let e = surface(name, "1 2\n3 4\n", "");
        assert!(e.messages().is_empty(), "{name}: {:?}", e.messages());
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume(), 2.5, 1e-9);
    }

    // Each kind of image still reads under its own name, and a PNG under any.
    let gray = image::DynamicImage::from(image::GrayImage::from_raw(3, 3, vec![128; 9]).unwrap());
    let encoded = |format| {
        let mut bytes = std::io::Cursor::new(vec![]);
        gray.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    };
    // A 3x3 GIF, every pixel the same gray.
    let mut gif = b"GIF87a\x03\0\x03\0\x81\0\0\x80\x80\x80".to_vec();
    gif.extend([0; 9]);
    gif.extend(b",\0\0\0\0\x03\0\x03\0\0\x08\x07\0\x01\x08\x1c\x38\x30\x20\0;");
    for (name, bytes) in [
        ("image.dat", grey_png(3, 3, vec![128; 9])),
        ("image.jpg", encoded(image::ImageFormat::Jpeg)),
        ("image.bmp", encoded(image::ImageFormat::Bmp)),
        ("image.gif", gif),
    ] {
        let e = surface(name, bytes, "");
        assert_eq!(e.bodies.len(), 1, "{name}: {:?}", e.messages());
        assert_near!(e.bodies[0].solid().bounding_box().max.z, 50.196, 0.5);
    }

    // The signature with nothing readable after it is a broken PNG.
    let log = surface("broken.dat", b"\x89PNG\r\n\x1a\n1 2\n", "").messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("Can't read PNG image '"), "{}", log[0]);
}

#[test]
fn Surface__InvertFlipsTheHeightMapping() {
    let png = grey_png(3, 3, vec![200; 9]);
    let normal = surface("flat2.png", &png, ", invert=false");
    let inverted = surface("flat2.png", &png, ", invert=true");
    // invert NEGATES the height, as upstream has it since 2026-08; OpenSCAD 2026.02.01 still offsets
    // it by 100. Either way a flat image is a slab 1 thick below its surface.
    let height = 200.0 * 257.0 / 65535.0 * 100.0;
    assert_near!(normal.bodies[0].solid().bounding_box().max.z, height, 1e-9);
    assert_near!(inverted.bodies[0].solid().bounding_box().max.z, -height, 1e-9);
    assert_near!(inverted.bodies[0].solid().volume(), 4.0, 1e-9);
}

#[test]
fn Surface__ImageRowOrderMatchesBottomRowIsYZero() {
    // The top line is black and the bottom line white. y = 0 is the bottom of the picture, so the
    // white line lands at low y.
    let e = surface("rowcheck.png", grey_png(2, 2, vec![0, 0, 255, 255]), "");
    assert!(e.bodies[0].body.is_some());
    let slab = cube_at(Vec3::new(2.0, 0.5, 200.0), Vec3::new(-0.5, 0.0, -50.0));
    let low_y = e.bodies[0].solid().clone().meet(&slab);
    assert_near!(low_y.bounding_box().max.z, 100.0, 1.0);
}

// Rows times columns past the limit, from a file of 18 KB: one row of 5,000 numbers and 4,001 rows of
// one. Refused with a warning before anything is sized.
#[test]
fn Surface__AGridPastTheImportLimitIsRefusedWithAWarning() {
    let e = surface("huge.dat", "1 ".repeat(5000) + "\n" + &"1\n".repeat(4001), "");
    assert!(e.bodies.is_empty() || e.bodies[0].body.as_ref().is_none_or(|b| b.is_empty()));
    let log = e.messages();
    assert!(!log.is_empty());
    assert!(log[0].contains("has more than 20000000 heights"));
}

#[test]
fn BcovSurface__GridsAreReadAsOpenscadReadsThem() {
    for (text, volume, warns) in [
        ("1 2\n3 4", 2.5, false),                // the last line needs no newline
        ("# hi\n1 2\n\n   \n3 4\n", 2.5, false), // comments and blank lines
        ("1\n2\n3\n", 0.0, false),               // one column
        ("1 2\n3 x\n4 5\n", 0.0, true),
        ("1 2x\n3 4\n", 0.0, true),
        ("1 2\n3 1e999\n", 0.0, true),   // a number no double holds, too big
        ("1 2\n3 1e-400\n", 0.0, true),  // or too small
        ("1 2\n3 1e-310\n", 0.0, true),  // or only as a subnormal,
        ("1 2\n3 0x1p-1074\n", 0.0, true), // in hex too, which OpenSCAD does read
        ("1 2\n3 # 4\n", 0.0, true),     // a comment starts a line or nothing
        ("1 2\n3 4\n5 x", 0.0, false),   // silent in an unterminated last line
    ] {
        let e = surface("a.dat", text, "");
        let found: f64 = e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum();
        assert_near!(found, volume, 1e-9);
        let expected = format!(
            "WARNING: Illegal value in '{}': bad lexical cast: source type value could not be interpreted as target",
            temp_path("a.dat")
        );
        assert_eq!(e.messages(), if warns { vec![expected] } else { vec![] }, "{text}");
    }
}
