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

/// Every kind of node that JSON keeps.
const EVERYTHING: &str = r#"
use <a.scad>
// a comment

/* a span */
x = 1 + 2 - 3 * 4 / 5 % 6 ^ 7;
b = [1 < 2, 1 <= 2, 1 > 2, 1 >= 2, 1 == 2, 1 != 2, !true && false || undef];
c = [1 & 2, 1 | 2, ~1, 1 << 2, 1 >> 2, -x];
d = x > 1 ? "a \"quote\", a \\ and: a #" : "";
e = [0:2:10];
f = let(a = 1) echo(a) assert(a) a;
g = function (a, b = 2) a + b;
h = g(1, b = 3) + e[0] + e.x;
i = [for (i = [0:2]) if (i > 0) i, for (i = 0; i < 2; i = i + 1) if (i > 0) i else -i, let (a = 1) a, each [1, 2]];
j = /* before */ 5 /* after */;
function k(a, b = 1) = a;
module l(a, b = 1) { children(); }
l(1, b = 2) { cube(1); sphere(2); }
for (i = [0:2]) cube(i);
intersection_for (i = [0:2]) cube(3);
let (a = 1) cube(a);
echo("x") cube(1);
assert(true) cube(1);
if (x) cube(1);
if (x) cube(1); else { cube(2); }
!cube(1);
#cube(1);
%cube(1);
*cube(1);
"#;

#[test]
fn Serialization__EveryNodeComesBackFromJsonAndYaml() {
    let ast = get_ast_from_string(EVERYTHING, true, "<string>").unwrap();
    let json = ast_list_to_json(&ast, true);
    for back in [
        ast_from_json_string(&ast_to_json_string(&ast, true, 2)).unwrap(),
        ast_from_json_string(&ast_to_json_string(&ast, true, -1)).unwrap(),
        ast_from_yaml_string(&ast_to_yaml_string(&ast, true)).unwrap(),
    ] {
        assert_eq!(ast_list_to_json(&back, true), json);
    }
}

#[test]
fn Serialization__WithoutPositions() {
    let back = ast_from_json_string(&ast_to_json_string(&parse_src("x = 1;"), false, 0)).unwrap();
    assert_eq!((back[0].position.origin.as_str(), back[0].position.line), ("<unknown>", 0));
    assert_eq!(back[0].to_string(), "x = 1");
}

#[test]
fn Serialization__BadJsonIsAnError() {
    let failed = |text: &str| ast_from_json_string(text).err().unwrap_or_else(|| panic!("{text}")).to_string();
    assert_eq!(failed("{}"), "expected an array of nodes");
    assert!(failed(r#"[{"name": 1}]"#).contains("_type"));
    assert_eq!(failed(r#"[{"_type": "Identifier"}]"#), "key 'name' not found");
    assert_eq!(failed(r#"[{"_type": "Identifier", "name": 1}]"#), "'name' must be a string");
    assert_eq!(failed(r#"[{"_type": "UnaryMinusOp"}]"#), "missing node 'expr'");
    let wrong = r#"{"_type": "UndefinedLiteral"}"#;
    assert_eq!(failed(&format!(r#"[{{"_type": "UseStatement", "filepath": {wrong}}}]"#)), "wrong node type for 'filepath'");
    assert_eq!(
        failed(&format!(r#"[{{"_type": "LetOp", "assignments": [{wrong}], "body": {wrong}}}]"#)),
        "wrong node type in 'assignments'"
    );
    failed("[");
    failed("[] []");
    assert!(ast_from_json_string("null").unwrap().is_empty());
}

#[test]
fn Serialization__FormatG() {
    // As C's printf("%.*g").
    for (v, digits, text) in [
        (0.1, 6, "0.1"), (100000.0, 6, "100000"), (1e6, 6, "1e+06"), (1.25e-5, 6, "1.25e-05"), (2.0 / 3.0, 3, "0.667"),
        (f64::NAN, 6, "nan"), (f64::INFINITY, 6, "inf"), (f64::NEG_INFINITY, 6, "-inf"),
    ] {
        assert_eq!(format_g(v, digits), text);
    }
}

#[test]
fn Serialization__YamlKeepsEveryText() {
    // Spaces at the ends, and text that reads as a number.
    for src in [
        "// a comment \ncube(1);", "/* a span */ cube(1);", "x = \" \";", "x = \"\ta\t\";", "x = \"\t5\";", "x = \".5\";",
        "x = \"+5\";", "x = \"inf\";", "inf = nan;", "x = \"a\r\";",
    ] {
        let ast = get_ast_from_string(src, true, "<string>").unwrap();
        let back = ast_from_yaml_string(&ast_to_yaml_string(&ast, true));
        assert_eq!(back.map(|b| ast_list_to_json(&b, true)), Ok(ast_list_to_json(&ast, true)), "{src}");
    }
}
