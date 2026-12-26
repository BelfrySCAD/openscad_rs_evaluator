use crate::common::*;

// A builtin argument given as undef means "not given" (#680), and the
// height/h and angle/a aliases, as upstream OpenSCAD -- each checked
// against OpenSCAD 2026.02 before being written down here.
//
// Wrappers forward their own optional parameters: BOSL2's rotate_extrude
// override passes angle=angle, undef when the user gave none, and taking
// that undef as 0 degrees flattened every plain rotate_extrude() into its
// profile.

struct Shape {
    volume: f64,
    bounds: manifold_rust::types::Box,
}
fn shape_of(code: &str) -> Shape {
    let e = eval_src(code);
    assert_eq!(e.bodies.len(), 1);
    let body = e.bodies[0].body.as_ref().unwrap();
    Shape { volume: body.volume(), bounds: body.bounding_box() }
}
fn expect_same_shape(a: &str, b: &str) {
    let (x, y) = (shape_of(a), shape_of(b));
    assert!(x.volume > 0.0);
    assert_near!(x.volume, y.volume, 1e-6);
    assert_near!(x.bounds.max.x, y.bounds.max.x, 1e-6);
    assert_near!(x.bounds.max.y, y.bounds.max.y, 1e-6);
    assert_near!(x.bounds.max.z, y.bounds.max.z, 1e-6);
    assert_near!(x.bounds.min.x, y.bounds.min.x, 1e-6);
}

// Every argument that took an explicit undef as a value rather than as absent.
#[test]
fn UndefArgs__AnUndefArgumentIsTheDefault() {
    expect_same_shape("rotate_extrude(angle=undef) translate([10,0]) square(5);",
                    "rotate_extrude() translate([10,0]) square(5);");
    expect_same_shape("linear_extrude(height=undef) square(5);", "linear_extrude() square(5);");
    expect_same_shape("cylinder(h=undef, r=2);", "cylinder(r=2);");
    expect_same_shape("linear_extrude(1) square(size=undef);", "linear_extrude(1) square();");
    expect_same_shape("linear_extrude(1) text(\"A\", size=undef);", "linear_extrude(1) text(\"A\");");
    expect_same_shape("linear_extrude(1) text(\"AB\", spacing=undef);", "linear_extrude(1) text(\"AB\");");
    // Positional undef too.
    expect_same_shape("rotate_extrude(undef) translate([10,0]) square(5);",
                    "rotate_extrude() translate([10,0]) square(5);");
}

#[test]
fn UndefArgs__AWrapperForwardingItsOwnOptionalAngleStillRevolvesFully() {
    expect_same_shape("module re(angle) rotate_extrude(angle=angle) children();\nre() translate([10,0]) square(5);",
                    "rotate_extrude() translate([10,0]) square(5);");
}

#[test]
fn UndefArgs__LinearExtrudeDefaultsToAHeightOfOneHundred() {
    assert_near!(shape_of("linear_extrude() square(5);").bounds.max.z, 100.0, 1e-9);
    let centred = shape_of("linear_extrude(center=true) square(5);");
    assert_near!(centred.bounds.min.z, -50.0, 1e-9);
    assert_near!(centred.bounds.max.z, 50.0, 1e-9);
}

#[test]
fn UndefArgs__HIsHeightAndAIsAngle() {
    assert_near!(shape_of("linear_extrude(h=7) square(5);").bounds.max.z, 7.0, 1e-9);
    expect_same_shape("rotate_extrude(a=90) translate([10,0]) square(5);",
                    "rotate_extrude(angle=90) translate([10,0]) square(5);");
    assert!(warnings_for("linear_extrude(h=7) square(5);").is_empty());
    assert!(warnings_for("rotate_extrude(a=90) translate([10,0]) square(5);").is_empty());
}

#[test]
fn UndefArgs__BothNamesGivenWarnsAndThePrimaryWins() {
    assert_near!(shape_of("linear_extrude(height=3, h=7) square(5);").bounds.max.z, 3.0, 1e-9);
    let w = warnings_for("linear_extrude(height=3, h=7) square(5);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("Specified both \"height\" and \"h\""));
    expect_same_shape("rotate_extrude(angle=45, a=90) translate([10,0]) square(5);",
                    "rotate_extrude(angle=45) translate([10,0]) square(5);");
    let wa = warnings_for("rotate_extrude(angle=45, a=90) translate([10,0]) square(5);");
    assert_eq!(wa.len(), 1);
    assert!(wa[0].contains("Specified both \"angle\" and \"a\""));
}
