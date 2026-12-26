use crate::common::*;

// Structural round-trip proxy: since C++ has no dataclass-style structural
// equality, compare the pretty-printed text of the original AST against
// the pretty-printed text of the AST rebuilt from JSON/YAML. If
// serialization dropped or corrupted a field, formatting will differ.
fn expect_json_round_trip(src: &str) {
    let ast = parse_ast(&src, "<string>", None).unwrap();
    let before = to_openscad(&ast, 4);
    let json_str = ast_to_json_string(&ast, true, 2);
    let rebuilt = ast_from_json_string(&json_str).unwrap();
    let after = to_openscad(&rebuilt, 4);
    assert_eq!(before, after);
}

fn expect_yaml_round_trip(src: &str) {
    let ast = parse_ast(&src, "<string>", None).unwrap();
    let before = to_openscad(&ast, 4);
    let yaml_str = ast_to_yaml_string(&ast, true);
    let rebuilt = ast_from_yaml_string(&yaml_str).unwrap();
    let after = to_openscad(&rebuilt, 4);
    assert_eq!(before, after);
}

#[test]
fn Serialization__JsonRoundTripSimple() {
    expect_json_round_trip("x = 42;");
}

#[test]
fn Serialization__JsonRoundTripModuleAndFunction() {
    expect_json_round_trip("module box(w, h=2) { cube([w, h, 1]); }\nfunction add(a, b) = a + b;");
}

#[test]
fn Serialization__JsonRoundTripControlStructures() {
    expect_json_round_trip("if (true) { cube(1); } else { sphere(1); }\nfor (i = [0:5]) cube(i);");
}

#[test]
fn Serialization__JsonRoundTripListComprehension() {
    expect_json_round_trip("x = [for (i = [0:5]) if (i % 2 == 0) i];");
}

#[test]
fn Serialization__JsonRoundTripLetAndModifiers() {
    expect_json_round_trip("x = let(a = 1, b = a + 1) a + b;\n#!cube(1);");
}

#[test]
fn Serialization__JsonRoundTripUseInclude() {
    expect_json_round_trip("use <shapes.scad>\ninclude <lib.scad>\nx = 1;");
}

#[test]
fn Serialization__JsonPreservesNumericValue() {
    let ast = parse_ast("x = 3.5;", "<string>", None).unwrap();
    let j = ast_list_to_json(&ast, true);
    let rebuilt = ast_from_json_array(&j).unwrap();
    let a = cast!(Assignment, rebuilt[0]);
    let num = cast!(NumberLiteral, a.expr);
    assert_eq!(num.val, 3.5);
}

#[test]
fn Serialization__YamlRoundTripSimple() {
    expect_yaml_round_trip("x = 42;");
}

#[test]
fn Serialization__YamlRoundTripComplex() {
    expect_yaml_round_trip(
        "module shelf(width=60, depth=30) {\n    cube([width, depth, 3]);\n}\nshelf(width=80);\n");
}

#[test]
fn Serialization__YamlRoundTripStringEscaping() {
    expect_yaml_round_trip("x = \"hello: world, \\\"quoted\\\"\";");
}
