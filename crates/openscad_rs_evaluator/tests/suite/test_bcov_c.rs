//! Odd corners of the language, of the importers, of the debugger and of the profiler.

use crate::common::*;
use crate::test_use::FileRun;
use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugHooks, DebugStop};
use openscad_rs_evaluator::profile::ProfileResult;
use openscad_rs_parser::get_ast_from_file;
use std::collections::BTreeMap;

// Branch-coverage tests for the language core: builtin functions, values,
// the compiler/VM, user calls, the debugger and the profiler. Every expected
// echo/warning text below was checked against OpenSCAD 2026.11-RC1 unless a
// comment says the behaviour is ours alone.

// Every ECHO/WARNING line the script prints, with the " in file ..." tail
// cut off so the expectations read like the script's own output.
fn run(code: &str) -> Vec<String> {
    eval_src(code).messages().iter().map(|m| cut(m)).collect()
}
fn cut(message: &str) -> String {
    message.split(" in file ").next().unwrap().into()
}

// -- builtin functions: argument checks and edge values -------------------

#[test]
fn BcovFunctionBuiltins__MinMaxRejectBoolsEmptiesAndMixedArguments() {
    assert_eq!(
        run("echo(max(true), min([1,true]), max([]), max(5), min(\"a\"), max(1,true), min(1,[2]), max());"),
        [
            "WARNING: max() parameter could not be converted: argument 0: expected number, found bool (true)",
            "WARNING: min() parameter could not be converted: vector element 1: expected \
                       number, found bool (true)",
            "WARNING: max() number of parameters does not match: expected at least 1 vector element, found 0",
            "WARNING: min() parameter could not be converted: argument 0: expected number, \
                       found string (\"a\")",
            "WARNING: max() parameter could not be converted: argument 1: expected number, found bool (true)",
            "WARNING: min() parameter could not be converted: argument 1: expected number, found vector ([2])",
            "WARNING: max() number of parameters does not match: expected at least 1, found 0",
            "ECHO: undef, undef, undef, 5, undef, undef, undef, undef",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__PowTanAndInverseTrigEdgeValues() {
    assert_eq!(
        run("echo(pow(-8, 1/3), pow(0,-1), pow(-2, 2));echo(tan(-30), tan(60), tan(-90), tan(180+30), \
         tan(1e300), tan(120), tan(0), tan(-45));echo(tan(30), tan(-60), tan(210), tan(-120));\
         echo(asin(0.5), acos(0.5), atan2(1,1), atan2(1,0.0001));echo(sign(-2), sign(0/0), ceil(0/0), \
         floor(1/0), floor(0/0), ln(-1), exp(1), exp(0));"),
        [
            "ECHO: nan, inf, 4",
            "ECHO: -0.57735, 1.73205, -inf, 0.57735, nan, -1.73205, 0, -1",
            "ECHO: 0.57735, -1.73205, 0.57735, 1.73205",
            "ECHO: 30, 60, 45, 89.9943",
            "ECHO: -1, 0, nan, inf, nan, nan, 2.71828, 1",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__OrdChrAndUtf8Decoding() {
    assert_eq!(
        run("echo(ord(\"é\"), ord(\"€\"), ord(\"😀\"), ord(\"\"), ord(5));echo(chr(0), chr(-1), \
         chr(1e9), chr(55296), chr([65,[66]]), chr([65:67]), chr(\"x\"), chr(65.7));echo(chr([0:0]), \
         chr(-5,66));"),
        [
            "WARNING: ord() parameter could not be converted: argument 0: expected string, found number (5)",
            "ECHO: 233, 8364, 128512, undef, undef",
            "ECHO: \"\", \"\", \"\", \"\", \"AB\", \"ABC\", \"\", \"A\"",
            "ECHO: \"\", \"B\"",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__RandsSeedsFromNonFiniteAndNegativeNumbers() {
    // Same seed, same sequence -- including the seeds that need special
    // hashing (infinities, negatives, NaN).
    assert_eq!(
        run("echo(rands(0,1,1,1/0)[0] == rands(0,1,1,1/0)[0], rands(0,1,1,-1/0)[0] == rands(0,1,1,-1/0)[0], \
         rands(0,1,1,-5.5)[0] == rands(0,1,1,-5.5)[0], rands(0,1,1,1/0)[0] != rands(0,1,1,-1/0)[0], \
         len(rands(0,1,2,0/0)));"),
        ["ECHO: true, true, true, true, 2"]
    );
}

#[test]
fn BcovFunctionBuiltins__SearchCountsColumnsAndNamedArguments() {
    assert_eq!(
        run("echo(search(\"a\", \"banana\", 0), search(\"a\",\"banana\",2), search(\"x\",[\"xa\",\"b\"]), \
         search([1,2],[[1,\"a\"],[2,\"b\"],[1,\"c\"]], 0), search(3, [[1],[2],\"x\"]), search(\"q\", \
         \"abc\"), search([], [1]), search(1,[1,2],-1), search(1,[1,1,1],1e19));echo(search(\"ab\", \
         [\"a\",\"b\",[1]], 1), search(\"z\", [[\"a\",1]], 1, 1), search(1,[[0,1],[1,2]],0,1), search(5, \
         undef));echo(search(match_value=\"a\", string_or_vector=\"abca\", num_returns_per_match=0), \
         search(\"a\",\"abca\",index_col_num=0), search(\"a\",\"abca\",\"x\"), \
         search(\"a\",\"abca\",0/0));"),
        [
            "WARNING: Invalid entry in search vector at index 0, required number of values in the \
                 entry: 1. Invalid entry: \"xa\"",
            "ECHO: [[1, 3, 5]], [[1, 3]], [], [[0, 2], [1]], [], [], [], [0], [0, 1, 2]",
            "WARNING: Invalid entry in search vector at index 0, required number of values in the \
                 entry: 1. Invalid entry: \"a\"",
            "ECHO: [], [], [0], []",
            "ECHO: [[0, 3]], [[0, 3]], [[0, 3]], [[0, 3]]",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__LookupAndCrossRejectBadTables() {
    assert_eq!(
        run("echo(lookup(1.5, [[2,20],[1,10],[3,30]]), lookup(0, [[1,10],[2,20]]), lookup(5, \
         [[1,10],[2,20]]), lookup(1, []), lookup(1, [[1,2,3]]), lookup(1, [1]), lookup(2, \
         [[1,\"a\"],[3,30]]), lookup(2, [[1,10],[2,15],[2,25],[3,30]]), lookup(1,[[1,2],[2]]));\
         echo(cross([1,2],[3,4]), cross([1,\"a\",3],[1,2,3]), cross([1,0/0,3],[1,2,3]), \
         cross([1,2,3],[1,1/0,3]), cross([1,2],[1,2,3]), cross([1/0,0,0],[0,1,0]));"),
        [
            "ECHO: 15, 10, 20, undef, undef, undef, undef, 15, 2",
            "WARNING: Invalid value in parameter vector for cross()",
            "WARNING: Invalid value (NaN) in parameter vector for cross()",
            "WARNING: Invalid value (INF) in parameter vector for cross()",
            "WARNING: Invalid vector size of parameter for cross()",
            "WARNING: Invalid value (INF) in parameter vector for cross()",
            "ECHO: -2, undef, undef, undef, undef, undef",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__ConcatLenTypeTestsAndHasKey() {
    assert_eq!(
        run("echo(concat([1],[2,3,4]), concat(1,[2,3]), concat([1,2,3],[4]), concat([1],2,[3]), concat(), \
         concat(\"a\",\"b\"), concat(1,2));echo(len([1,2]), len(object(a=1)), len(undef), len(5));\
         echo(is_num(0/0), is_list(undef), is_function(undef), is_function(function(x) x), is_object(5), \
         is_object(object()));echo(has_key(5, \"a\"), has_key(object(a=1), 5), has_key(object(a=1), \
         \"a\"));echo(str(1/0), str(-1/0), str(0/0), str(1e21), str(1e-7), str(-0));"),
        [
            "ECHO: [1, 2, 3, 4], [1, 2, 3], [1, 2, 3, 4], [1, 2, 3], [], [\"a\", \"b\"], [1, 2]",
            "WARNING: len() parameter could not be converted: argument 0: expected string, \
                       found undefined (undef)",
            "WARNING: len() parameter could not be converted: argument 0: expected string, found number (5)",
            "ECHO: 2, 1, undef, undef",
            "ECHO: false, false, false, true, false, true",
            "WARNING: has_key() parameter could not be converted: argument 0: expected object, \
                       found number (5)",
            "WARNING: has_key() parameter could not be converted: argument 1: expected string, \
                       found number (5)",
            "ECHO: undef, undef, true",
            "ECHO: \"inf\", \"-inf\", \"nan\", \"1e+21\", \"1e-7\", \"0\"",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__IsModuleIsOursAlone() {
    // is_module() is not in OpenSCAD (RC1 warns "Ignoring unknown function").
    assert_eq!(
        run("m = module(x) { cube(x); }; f = function(x) x; echo(is_module(undef), is_module(f), \
         is_module(m), is_function(m));"),
        ["ECHO: false, false, true, false"]
    );
}

#[test]
fn BcovFunctionBuiltins__ObjectRejectsBadUnnamedArguments() {
    assert_eq!(
        run("echo(object(5), object([1]), object([[1,2]]), object(object(a=1), [[\"b\",2]]));"),
        [
            "WARNING: object(Argument 0 <number>) An unnamed argument must be either <object> \
                       or <list>, it is <number>. ",
            "WARNING: object( Argument 0 [Element 0 <number>] ) Entry type is not a list, it is \
                       <number>. In an unnamed list, entries must be [key,value] to set or [key] to \
                       delete. The key must be <string>.",
            "WARNING: object(Argument 0 [Element 0 [<number>,value]]) The key of the entry is \
                       not <string> but <number>. In an unnamed list, entries must be [key,value] to set \
                       or [key] to delete. The key must be <string>.",
            "ECHO: undef, undef, undef, { a : 1, b : 2 }",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__TypeNamesOfRangesFunctionsAndUndefInWarnings() {
    assert_eq!(
        run("echo(sin([0:1]), sin(function(x) x), sin(undef));"),
        [
            "WARNING: sin() parameter could not be converted: argument 0: expected number, \
                       found range ([0 : 1 : 1])",
            "WARNING: sin() parameter could not be converted: argument 0: expected number, \
                       found function (function(x) x)",
            "WARNING: sin() parameter could not be converted: argument 0: expected number, \
                       found undefined (undef)",
            "ECHO: undef, undef, undef",
        ]
    );
}

// -- SVG import: path commands, shapes, page mapping, strokes -------------

#[derive(Debug)]
struct SvgResult {
    area: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

// Imports `svg` and returns the area and bounds of what it drew. Areas and
// bounds were read off OpenSCAD RC1's STL of linear_extrude(1) import().
fn import_svg(svg: &str) -> SvgResult {
    let e = eval_src(&format!("import(\"{}\");", fixture("bcov.svg", svg)));
    let section = match &e.bodies[..] {
        [b] => b.section.as_ref(),
        _ => None,
    };
    let section = section.expect("one flat shape");
    let b = section.bounds();
    SvgResult { area: section.area(), x0: b.min.x, y0: b.min.y, x1: b.max.x, y1: b.max.y }
}

fn expect_svg(r: SvgResult, area: f64, x0: f64, y0: f64, x1: f64, y1: f64) {
    assert_near!(r.area, area, 1e-3);
    assert_near!(r.x0, x0, 1e-3);
    assert_near!(r.y0, y0, 1e-3);
    assert_near!(r.x1, x1, 1e-3);
    assert_near!(r.y1, y1, 1e-3);
}

#[test]
fn BcovSvgImport__RelativeAndSmoothPathCommandsWithPrologAndSingleQuotes() {
    expect_svg(
        import_svg(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg>\n\
         <!-- a comment -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" width='30' height='30'>\n\
         <path d=\"m 1 1 h 10 v 10 h -10 z m 12 0 l 5 0 l 0 5 l -5 0 z\"/>\n\
         <path d=\"M 20 1 q 2 4 4 0 t 4 0 T 32 1 v 3 h -12 z\"/>\n\
         <path d=\"M 1 15 c 1 3 3 3 4 0 s 3 -3 4 0 S 12 18 13 15 v 4 h -12 z\"/>\n\
         </svg>\n",
        ),
        197.3987,
        1.0,
        -8.417,
        32.0,
        11.583,
    );
}

#[test]
fn BcovSvgImport__ArcsEllipsesAndRoundedRects() {
    // Large arc with sweep, then a relative small arc against the sweep.
    expect_svg(
        import_svg(r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 A 5 5 0 1 1 10 0 Z"/></svg>"#),
        38.9412,
        0.0,
        0.0,
        10.0,
        5.0,
    );
    expect_svg(
        import_svg(r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M 20 0 a 5 3 0 0 0 10 0 z"/></svg>"#),
        23.3647,
        20.0,
        -3.0,
        30.0,
        0.0,
    );
    // An arc ending where it starts draws nothing.
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M 60 0 A 5 5 0 0 1 60 0 L 70 0 L 70 10 Z"/></svg>"#,
        ),
        50.0,
        60.0,
        -10.0,
        70.0,
        0.0,
    );
    // A zero radius is a straight line, as the SVG spec has it. Deliberately
    // NOT RC1, whose libsvg divides by zero and puts the vertex at the origin
    // (area 200, from x=0).
    expect_svg(
        import_svg(r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M 40 0 A 0 5 0 0 1 50 10 L 40 10 Z"/></svg>"#),
        50.0,
        40.0,
        -10.0,
        50.0,
        0.0,
    );
    expect_svg(
        import_svg(r#"<svg xmlns="http://www.w3.org/2000/svg"><ellipse cx="5" cy="30" rx="4" ry="2"/></svg>"#),
        25.0295,
        1.0,
        -32.0,
        9.0,
        -28.0,
    );
    // Rounded rects with only one radius given use it for both.
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="20" y="25" width="10" height="8" rx="2"/></svg>"#,
        ),
        76.5027,
        20.0,
        -33.0,
        30.0,
        -25.0,
    );
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="40" y="25" width="10" height="8" ry="3"/></svg>"#,
        ),
        72.1310,
        40.0,
        -33.0,
        50.0,
        -25.0,
    );
}

#[test]
fn BcovSvgImport__PageUnitsAspectRatiosAndSingleArgumentTransforms() {
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="2cm" height="40pt" viewBox="0 0 20 10" preserveAspectRatio="xMinYMax slice">
  <rect x="0" y="0" width="5" height="5"/>
  <g transform="translate(10) scale(2) rotate(30, 1, 1) skewY(10)"><rect width="2" height="2"/></g>
</svg>"#,
        ),
        81.6406,
        0.0,
        6.572,
        20.291,
        15.144,
    );
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="3pc" height="1in" viewBox="0 0 20 10" preserveAspectRatio="defer none">
  <rect x="0" y="0" width="5" height="5"/>
</svg>"#,
        ),
        40.3225,
        0.0,
        12.7,
        3.175,
        25.4,
    );
}

#[test]
fn BcovSvgImport__StrokeJoinsCapsTextContainersAndCharacterReferences() {
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\">\n\
         <path d=\"M 0 0 L 10 0 L 10 10\" fill=\"none\" stroke=\"black\" stroke-width=\"2\" \
         stroke-linejoin=\"bevel\" stroke-linecap=\"round\"/>\n\
         <path d=\"M 20 0 L 30 0 L 30 10\" fill=\"none\" stroke=\"black\" stroke-width=\"2\" \
         stroke-linejoin=\"round\" stroke-linecap=\"square\"/>\n\
         <text x=\"0\" y=\"0\"><tspan><rect x=\"40\" y=\"0\" width=\"3\" height=\"3\"/></tspan></text>\n\
         <rect id=\"&#x41;&#66;\" x='50' y='0' width='4'\n\
         \theight='4'/>\n</svg>\n",
        ),
        111.7451,
        -0.999,
        -11.0,
        54.0,
        1.0,
    );
}
// -- values: equality, arithmetic, matrix products, escapes, formatting ---

// Matches RC1 except that RC1 also prints a second, unlocated copy of a
// vector*matrix failure ("Matrix must be rectangular. Problem at row 1").
#[test]
fn BcovValues__OperatorsComparisonsEscapesAndFormatting() {
    assert_eq!(
        run("echo(object(a=1) == object(a=1,b=2), object(a=1) == [1], object(a=1) == object(b=1), \
         object(a=[1,2]) == object(a=[1,2]));f = function(x) x; g = function(x) x;echo(f == 5, f == f, f \
         == g, 5 == f);echo(true + 1, [1,true] + [1,2], [1,2] - [true,1], \"a\" + 1, 1 + \"a\", [1,2] + \
         \"ab\");echo(true * 2, 2 * [true, 1], [1,2]/true, [1,true]/2, 2/[1,true], 3/[0,1], 0/[0], \
         [0,1]/0, [1,\"a\"]*2);echo([] * [], [1,2] * [1,2,3], [1,\"a\"] * [1,2], [1,2] * \
         [[1,2],[3,4],[5,6]], [1,2] * [[1,2],[3]], [\"x\",2] * [[1,2],[3,4]], [1,2] * [[1,\"z\"],[3,4]]);\
         echo([[1,2],[3,4]] * [1,2,3], [[1,2],[3]] * [1,2], [[1,\"a\"],[3,4]] * [1,2], [[1,2],[3,4]] * \
         [1,\"b\"], [[1,2],5] * [1,2]);echo([[1,2],[3,4]] * [[1,2]], [[1,2],[3]] * [[1,2],[3,4]], \
         [[1,2],[3,4]] * [[1,2],[3]], [[\"a\"]] * [[1]], [\"a\"] * [\"b\"]);\
         echo(\"\\x41\\x4a\\x4A\\x7F\\x80\", \"\\u00e9\\u00E9\\U01F600\", \"\\q\\u12\", \"\\x0\", \
         \"\\u0000\" == \" \");echo(1e15, 1e16, 5e-7, 123456789012, 0.1+0.2, 1/3, -1e-300, 2^60);\
         echo(object(a=1), object(), object([\"1a\", 2]), object([\"a b\",2]), object([\"é\",1]), \
         object([\"_x\",1]));echo(f, function(x) x+1, len);echo([for (x=[0:0:1]) x], [for (x=[1:1/0]) \
         x][0]);echo([for (o = object(a=1,b=2)) o], [each object(a=1)], [for (i=undef) i]);"),
        [
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "ECHO: false, false, false, true",
            "ECHO: false, true, false, false",
            "WARNING: undefined operation (bool + number)",
            "WARNING: undefined operation (string + number)",
            "WARNING: undefined operation (number + string)",
            "WARNING: undefined operation (vector + string)",
            "ECHO: undef, [2, undef], [undef, 1], undef, undef, undef",
            "WARNING: undefined operation (bool * number)",
            "WARNING: undefined operation (vector / bool)",
            "ECHO: undef, [undef, 2], undef, [0.5, undef], [2, undef], [inf, 3], [nan], [nan, inf], [2, undef]",
            "WARNING: Multiplication is undefined on empty vectors",
            "WARNING: vector*vector requires matching lengths (2 != 3)",
            "WARNING: undefined operation (string * number)",
            "WARNING: vector*matrix requires vector length to match matrix row count (2 != 3)",
            "WARNING: Matrix must be rectangular. Problem at row 1",
            "WARNING: undefined vector*vector multiplication where first elements are types string and vector",
            "WARNING: Matrix must contain only numbers. Problem at row 0, col 1",
            "ECHO: undef, undef, undef, undef, undef, undef, undef",
            "WARNING: matrix*vector requires matrix column count to match vector length (2 != 3)",
            "WARNING: Matrix must be rectangular. Problem at row 1",
            "WARNING: Matrix must contain only numbers. Problem at row 0, col 1",
            "WARNING: Vector must contain only numbers. Problem at index 1",
            "WARNING: Matrix must be rectangular. Problem at row 1",
            "ECHO: undef, undef, undef, undef, undef",
            "WARNING: matrix*matrix requires left operand column count to match right operand \
                       row count (2 != 1)",
            "WARNING: matrix*matrix left operand row length does not match right operand row \
                       count (1 != 2) at row 1",
            "WARNING: Matrix must be rectangular. Problem at row 1\n\twhile processing left operand at row 0",
            "WARNING: Vector must contain only numbers. Problem at index 0\n\
                       \twhile processing left operand at row 0",
            "WARNING: undefined vector*vector multiplication where first elements are types string and string",
            "ECHO: undef, undef, undef, undef, undef",
            "ECHO: \"AJJx80\", \"éé😀\", \"qu12\", \"x0\", true",
            "ECHO: 1e+15, 1e+16, 5e-7, 1.23457e+11, 0.3, 0.333333, -1e-300, 1.15292e+18",
            "WARNING: object( Argument 0 [Element 0 <string>] ) Entry type is not a list, it is \
                       <string>. In an unnamed list, entries must be [key,value] to set or [key] to \
                       delete. The key must be <string>.",
            "WARNING: object( Argument 0 [Element 0 <string>] ) Entry type is not a list, it is \
                       <string>. In an unnamed list, entries must be [key,value] to set or [key] to \
                       delete. The key must be <string>.",
            "WARNING: object( Argument 0 [Element 0 <string>] ) Entry type is not a list, it is \
                       <string>. In an unnamed list, entries must be [key,value] to set or [key] to \
                       delete. The key must be <string>.",
            "WARNING: object( Argument 0 [Element 0 <string>] ) Entry type is not a list, it is \
                       <string>. In an unnamed list, entries must be [key,value] to set or [key] to \
                       delete. The key must be <string>.",
            "ECHO: { a : 1 }, { }, undef, undef, undef, undef",
            "WARNING: Ignoring unknown variable \"len\"",
            "ECHO: function(x) x, function(x) (x + 1), undef",
            "WARNING: Bad range parameter in for statement: too many elements (4294967295)",
            "WARNING: Bad range parameter in for statement: too many elements (4294967295)",
            "ECHO: [], undef",
            "ECHO: [\"a\", \"b\"], [{ a : 1 }], []",
        ]
    );
}

#[test]
fn BcovExprEval__OperatorsIndexingAndMemberAccess() {
    assert_eq!(
        run("t = true; f = false; l1 = [1,2]; l2 = [1,\"a\"]; l3 = [1,[2]]; s = \"abc\";echo(t > f, f < t, t \
         >= t, f <= t, [1,2] < [1,3], [1,2] < [1], [1,2] >= [1,2], [] < [1], [1,[2]] <= [1,[2]]);echo(l1 \
         < l1, \"a\" >= \"b\", 1 > \"a\", t <= 1, undef < 1, [0:1] > 1);echo(5 | t, t & 1, \"a\" << 1, 1 \
         >> \"b\", 1 << -1, 1 >> 64, 1 << 64, -8 >> 1, ~t, ~5, -\"a\", -[1,[2]], !s);echo(5 % t, t ^ 2, 7 \
         % 0, -7 % 3, 2 ^ -1, [1] - 1, 1 - [1], s - 1, t / 2, [1,2]/[1]);echo(s[1], s[-1], s[10], \
         s[\"a\"], [0:2:6][0], [0:2:6][1], [0:2:6][2], [0:2:6][3], [0:2:6][\"a\"], object(a=1)[\"a\"], \
         object(a=1)[0], 5[0], l1[-1], l1[\"x\"]);echo(l1.x, l1.y, l1.z, l1.w, object(b=3).b, \
         object(b=3).c, t.x, s.x);echo(l1 * t, t * l1, \"a\" * 2, [1,2] * undef);"),
        [
            "ECHO: true, true, true, true, true, false, true, true, true",
            "WARNING: undefined operation (number > string)",
            "WARNING: undefined operation (bool <= number)",
            "WARNING: undefined operation (undefined < number)",
            "WARNING: undefined operation (range > number)",
            "ECHO: false, false, undef, undef, undef, undef",
            "WARNING: undefined operation (number | bool)",
            "WARNING: undefined operation (bool & number)",
            "WARNING: undefined operation (string << number)",
            "WARNING: undefined operation (number >> string)",
            "WARNING: negative shift",
            "WARNING: shift too large",
            "WARNING: shift too large",
            "WARNING: undefined operation (~bool)",
            "WARNING: undefined operation (-string)",
            "ECHO: undef, undef, undef, undef, undef, undef, undef, -4, undef, -6, undef, [-1, [-2]], false",
            "WARNING: undefined operation (number % bool)",
            "WARNING: undefined operation (bool ^ number)",
            "WARNING: undefined operation (vector - number)",
            "WARNING: undefined operation (number - vector)",
            "WARNING: undefined operation (string - number)",
            "WARNING: undefined operation (bool / number)",
            "WARNING: undefined operation (vector / vector)",
            "ECHO: undef, undef, nan, -1, 0.5, undef, undef, undef, undef, undef",
            "ECHO: \"b\", undef, undef, undef, 0, 2, 6, undef, undef, 1, undef, undef, undef, undef",
            "ECHO: 1, 2, undef, undef, 3, undef, undef, undef",
            "WARNING: undefined operation (vector * bool)",
            "WARNING: undefined operation (bool * vector)",
            "WARNING: undefined operation (string * number)",
            "WARNING: undefined operation (vector * undefined)",
            "ECHO: undef, undef, undef, undef",
        ]
    );
}

// -- import(): centring, repair, hull, and the expression form -------------

const CLOSED_CUBE_OFF: &str = "OFF\n8 12 0\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n\
     0 0 1\n1 0 1\n1 1 1\n0 1 1\n3 0 2 1\n3 0 3 2\n\
     3 4 5 6\n3 4 6 7\n3 0 1 5\n3 0 5 4\n3 1 2 6\n\
     3 1 6 5\n3 2 3 7\n3 2 7 6\n3 3 0 4\n3 3 4 7\n";
const OPEN_CUBE_OFF: &str = "OFF\n8 10 0\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n\
     0 0 1\n1 0 1\n1 1 1\n0 1 1\n3 0 2 1\n3 0 3 2\n\
     3 0 1 5\n3 0 5 4\n3 1 2 6\n3 1 6 5\n3 2 3 7\n\
     3 2 7 6\n3 3 0 4\n3 3 4 7\n";
// A 4x3 rectangle at (10,10), plus an entity DXF import does not support.
const SQUARE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n\
     0\n90\n4\n70\n1\n10\n10.0\n20\n10.0\n10\n\
     14.0\n20\n10.0\n10\n14.0\n20\n13.0\n10\n10.0\n\
     20\n13.0\n0\nSPLINE\n8\n0\n0\nENDSEC\n0\n\
     EOF\n";

fn fixture(name: &str, text: &str) -> String {
    let path = temp_path(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn BcovImport__CenteredMeshAndDxfAndAnEmptySvg() {
    // All three checked against RC1 (bounds of the STL it writes).
    let off = fixture("cube.off", CLOSED_CUBE_OFF);
    let dxf = fixture("sq.dxf", SQUARE_DXF);
    let svg = fixture("empty.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>\n");
    let e = eval_src(&format!("import(\"{off}\", center=true); import(\"{dxf}\", center=true); import(\"{svg}\");"));
    let log = e.messages();
    // The empty SVG adds an empty section: nothing drawn, as in RC1.
    assert_eq!(e.bodies.len(), 3);
    assert!(e.bodies[2].section.is_some());
    assert!(e.bodies[2].section.as_ref().unwrap().is_empty());
    assert!(e.bodies[0].body.is_some());
    let b = e.bodies[0].body.as_ref().unwrap().bounding_box();
    assert_eq!(b.min, Vec3::new(-0.5, -0.5, -0.5));
    assert_eq!(b.max, Vec3::new(0.5, 0.5, 0.5));
    assert!(e.bodies[1].section.is_some());
    let r = e.bodies[1].section.as_ref().unwrap().bounds();
    assert_eq!(r.min, Vec2::new(-2.0, -1.5));
    assert_eq!(r.max, Vec2::new(2.0, 1.5));
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("WARNING: Unsupported DXF Entity 'SPLINE' (1) in \""));
}

#[test]
fn BcovImport__RepairOfASoundMeshIsSilentAndHullTakesAnOpenMeshQuietly() {
    let closed = fixture("closed.off", CLOSED_CUBE_OFF);
    let open = fixture("open.off", OPEN_CUBE_OFF);
    let e = eval_src(&format!("import(\"{closed}\", repair=true); translate([3,0,0]) hull() import(\"{open}\");"));
    let log = e.messages();
    assert!(log.is_empty());
    assert_eq!(e.bodies.len(), 2);
    assert_near!(e.bodies[0].body.as_ref().unwrap().volume(), 1.0, 1e-9);
    assert_near!(e.bodies[1].body.as_ref().unwrap().volume(), 1.0, 1e-9);
}

#[test]
fn BcovImport__ExpressionFormReadsJsonDxfOptionsAndSvgCentring() {
    let json = fixture("d.json", r#"{"on": true, "off": false, "n": null, "v": [1, "x"]}"#);
    let dxf = fixture("expr.dxf", SQUARE_DXF);
    let svg =
        fixture("c.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="10" y="10" width="4" height="2"/></svg>"#);
    let amf = fixture(
        "c.amf",
        "<?xml version=\"1.0\"?>\n<amf><object id=\"1\"><mesh><vertices><vertex><coordinates><x>0</x>\
             <y>0</y><z>0</z></coordinates></vertex><vertex><coordinates><x>1</x><y>0</y><z>0</z>\
             </coordinates></vertex><vertex><coordinates><x>0</x><y>1</y><z>0</z></coordinates></vertex>\
             </vertices><volume><triangle><v1>0</v1><v2>1</v2><v3>2</v3></triangle></volume></mesh>\
             </object><constellation id=\"2\"><instance objectid=\"1\"/></constellation></amf>",
    );
    let log = run(&format!(
        "j = import(\"{json}\"); echo(j.on, j.off, j.n, j.v);\
         echo(import(\"{dxf}\", layer=\"\"));\
         echo(import(\"{dxf}\", origin=[1,2], scale=2));\
         echo(import(\"{dxf}\", origin=[1,\"a\"]));\
         echo(import(\"{svg}\", center=true));\
         echo(len(import(\"{amf}\")[1]));"
    ));
    let expected = [
        "ECHO: true, false, undef, [1, \"x\"]",
        "ECHO: [[[10, 10], [14, 10], [14, 13], [10, 13]]]",
        "ECHO: [[[18, 16], [26, 16], [26, 22], [18, 22]]]",
        "WARNING: Unable to convert import(..., origin=[1, \"a\"]) parameter to vec2",
        "ECHO: [[[10, 10], [14, 10], [14, 13], [10, 13]]]",
        "ECHO: [[[2, -1], [2, 1], [-2, 1], [-2, -1]]]",
        "ECHO: 1",
    ];
    // Each of the three DXF reads also reports its SPLINE, and the AMF its constellation.
    let known = ["Unsupported DXF Entity 'SPLINE'", "AMF constellations are not applied"];
    let rest: Vec<&String> = log.iter().filter(|m| !known.iter().any(|k| m.contains(k))).collect();
    assert_eq!(rest, expected);
    assert_eq!(log.len(), expected.len() + 4);
}

// -- debugger seam: step depth, child targets, frames, slot writes ---------

/// Runs `code` with `debug` as its hook; `setup` is done before.
fn run_hooked(
    code: &str,
    debug: impl Fn(&DebugStop) -> DebugAction + 'static,
    setup: impl Fn(&mut Evaluator),
) -> Evaluated {
    let hooks = DebugHooks { debug: Some(Rc::new(debug)), ..Default::default() };
    let mut e = prepare(code, EvalOptions { hooks, ..Default::default() });
    setup(&mut e.ev);
    e.bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
    e
}

#[test]
fn BcovDebugSeam__StepDepthSkipsDeeperStopsWithoutCallingTheHook() {
    let src = "function f(x) = x + 1;\na = f(1);\nb = f(a);\necho(a, b);\n";
    for with_depth in [false, true] {
        let stops = Rc::new(RefCell::new(vec![]));
        let to = stops.clone();
        let hook = move |s: &DebugStop| {
            if !s.expr_level {
                to.borrow_mut().push((s.line, s.depth));
            }
            DebugAction::default()
        };
        // A step over from depth 0: only stops at depth 0 can end it.
        run_hooked(src, hook, |ev| ev.set_fast_continue(Some(Default::default()), false, with_depth.then_some(0)));
        if with_depth {
            assert_eq!(*stops.borrow(), [(2, 0), (3, 0), (4, 0)]);
        } else {
            assert_eq!(*stops.borrow(), [(2, 0), (1, 1), (3, 0), (1, 1), (4, 0)]);
        }
    }
}

#[test]
fn BcovDebugSeam__ChildTargetsSkipDeclarationsAndNeedForwardedChildren() {
    // Line 3: children() inside w() called with no children -- nothing to aim
    // at. Line 4: a block of nothing but assignments -- nothing either (a
    // child block cannot declare a module or function: a parse error).
    // Line 5: a real child.
    let src = "module w() { children(); }\nmodule d() { cube(1); }\nw();\nw() { y = 2; z = 3; }\nw() d();\n";
    let got = Rc::new(RefCell::new(vec![]));
    let to = got.clone();
    let hook = move |s: &DebugStop| {
        if !s.expr_level {
            let lines = s.children_positions.map(|p| p.iter().map(|(_, l)| format!(" {l}")).collect::<String>());
            to.borrow_mut().push(format!("{}:{}", s.line, lines.unwrap_or("none".into())));
        }
        DebugAction::default()
    };
    run_hooked(src, hook, |_| {});
    // children() forwards every child node, assignments included, and each
    // assignment stops (line 4, twice) as the forwarded child runs.
    assert_eq!(
        *got.borrow(),
        ["3:none", "1:none", "4:none", "1: 4 4", "4:none", "4:none", "5: 5", "1: 5", "5:none", "2:none"]
    );
}

#[test]
fn BcovDebugSeam__FramesInsideNestedCallsAndWritesToNamesNoSlotHolds() {
    // Paused in g() (called from f's let), frame 0 is g's: y in a slot,
    // the global k reachable as an outer variable. Setting a name no live
    // slot of g holds walks past f's frame (another call) and lands in the
    // context instead.
    let src = "k = 5;\nfunction g(y) = y * 2;\nfunction f(x) = let(t = x + 1) g(t) + 0;\n\
         function h(z = g(3)) = z;\na = f(1);\nb = h();\n\
         echo(a, b);\n";
    let notes = Log::default();
    let to = notes.clone();
    let hook = move |s: &DebugStop| {
        let mut action = DebugAction::default();
        if s.expr_level || s.line != 2 {
            return action;
        }
        let frames = (s.frames)();
        let mut note = format!("d{} {} frames={}", s.depth, s.call_stack.last().unwrap().name, frames.len());
        for name in ["y", "t", "x", "z", "k"] {
            if let Some(v) = frames[0].locals.get(name) {
                note += &format!(" {name}={}", fmt_value(v));
            }
        }
        to.borrow_mut().push(note);
        action.mods.insert("unused_name".into(), num(1.0));
        action
    };
    let said = run_hooked(src, hook, |_| {}).messages();
    // The script speaks last, once all stops are over.
    let notes = [notes.borrow().clone(), said].concat();
    assert_eq!(notes, ["d2 g frames=3 y=2 k=5", "d1 g frames=2 y=3 k=5", "ECHO: 4, 6"]);
}

#[test]
fn BcovProfiling__PathTreeStopsGrowingAtItsNodeCapButKeepsCounting() {
    // 2^18 distinct calling contexts: every f_i calls f_{i+1} from two
    // sites, so the tree would want 2^19 - 1 nodes. It stops at its cap
    // and folds the rest onto the deepest node it has, while every call is
    // still counted.
    let functions = (0..18).map(|i| format!("function f{i}(x) = f{0}(x) + f{0}(x + 1);\n", i + 1));
    let (r, log) = profile(&(functions.collect::<String>() + "function f18(x) = x;\necho(f0(0));"));
    assert_eq!(log, ["ECHO: 2.3593e+6"]);
    assert_eq!(r.paths.len(), 200000);
    let calls: u64 = r.paths.iter().map(|n| n.call_count as u64).sum();
    assert_eq!(calls, (1 << 19) - 1);
}
/// The profile of a run, and what the script said.
fn profile(code: &str) -> (ProfileResult, Vec<String>) {
    let mut e = prepare(code, EvalOptions { profiling: true, ..Default::default() });
    e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
    assert!(e.ev.profile_result.is_some());
    (e.ev.profile_result.take().unwrap(), e.messages())
}
#[test]
fn BcovVm__ClosureFunctionAndModuleArgumentBinding() {
    assert_eq!(
        run("$q = 0;f = function(a, b=2) [a, b, $q];echo(f(1, a=5));echo(f(b=3, 1));echo(f(1, 2, 3));\
         echo(f(1, c=4));echo(f(1, $q=7));echo(f(1, b=1, b=2));function h(a, b=2) = [a, b, $q];\
         echo(h(b=3, 1), h(1, 2, 3, 4), h(1, $q=8), h(1, c=4));module m(a, b=2) echo(a, b, $q);m(b=3, 1); \
         m(1, 2, 3); m(1, $q=9); m(1, c=5);g = function(n) n == 0 ? 0 : 1 + g(n - 1);echo(g(10));"),
        [
            "WARNING: argument \"a\" overrides positional argument",
            "ECHO: [5, 2, 0]",
            "ECHO: [1, 3, 0]",
            "WARNING: Too many unnamed arguments supplied",
            "ECHO: [1, 2, 0]",
            "WARNING: variable \"c\" not specified as parameter",
            "ECHO: [1, 2, 0]",
            "ECHO: [1, 2, 7]",
            "WARNING: argument \"b\" supplied more than once",
            "ECHO: [1, 2, 0]",
            "WARNING: Too many unnamed arguments supplied",
            "WARNING: variable \"c\" not specified as parameter",
            "ECHO: [1, 3, 0], [1, 2, 0], [1, 2, 8], [1, 2, 0]",
            "ECHO: 1, 3, 0",
            "WARNING: Too many unnamed arguments supplied",
            "ECHO: 1, 2, 0",
            "ECHO: 1, 2, 9",
            "WARNING: variable \"c\" not specified as parameter",
            "ECHO: 1, 2, 0",
            "ECHO: 10",
        ]
    );
}

#[test]
fn BcovVm__RunawayRecursionStopsWithAnError() {
    // RC1 stops each of these too, in these words -- except that it names
    // the literal 'g', the variable holding it.
    let cases = [
        (
            "g = function(n) n == 0 ? 0 : 1 + g(n - 1);\necho(g(1000000));\n",
            "ERROR: Recursion detected calling function '<function literal>'",
        ),
        (
            "function g(n) = n == 0 ? 0 : 1 + g(n - 1);\necho(g(1000000));\n",
            "ERROR: Recursion detected calling function 'g'",
        ),
        ("module m(n) { if (n > 0) m(n - 1); }\nm(1000000);\n", "ERROR: Recursion detected calling module 'm'"),
        (
            "module r(n) { if (n > 0) r(n - 1) children(); else children(); }\nr(1000000) cube(1);\n",
            "ERROR: Recursion detected calling module 'r'",
        ),
    ];
    for (src, headline) in cases {
        let (e, result) = try_eval_src(&format!("{src}echo(\"after\");"), EvalOptions::default());
        let mut log = e.messages();
        if let Err(error) = result {
            log.insert(0, error.to_string());
        }
        assert!(!log.is_empty());
        assert!(log[0].starts_with(headline), "{}", log[0]);
        assert!(!any_contains(&log, "ECHO: \"after\""));
    }
}

#[test]
fn BcovFunctionBuiltins__LinearSolveNonSquareShapesAndRightHandSides() {
    // linear_solve() is ours (RC1 has none); every answer here is worked by
    // hand: least squares for the tall systems, minimum norm for the wide.
    assert_eq!(
        run("echo(linear_solve([[1,0],[0,1],[1,1]], [[1,2],[3,4],[4,6]]));\
         echo(linear_solve([[-1,0],[0,1],[1,1]], [1,1,0]));echo(linear_solve([[1,0],[0,1],[1,1]]));\
         echo(linear_solve([[1,0,1],[0,1,1]]));echo(linear_solve([[1,2,3],[2,4,6]], [1,2]));s = \
         linear_solve([[1,0,1],[0,1,1]], [[1,2],[3,4]]).x;echo(norm(s[0] - [-1/3, 0]) < 1e-12, norm(s[1] \
         - [5/3, 2]) < 1e-12, norm(s[2] - [4/3, 2]) < 1e-12);echo(linear_solve([[1,2],[2,4],[3,6]], \
         [1,2,3]));echo(linear_solve([[2,0],[0,4]], [[2,4],[4,8]]));echo(linear_solve([[1,2],[3,4]], \
         [1/0, 1]));"),
        [
            "ECHO: { x : [[1, 2], [3, 4]], det : undef, singular : false }",
            "ECHO: { x : [-1, 1], det : undef, singular : false }",
            "ECHO: { x : undef, det : undef, singular : false }",
            "ECHO: { x : undef, det : undef, singular : false }",
            "ECHO: { x : undef, det : undef, singular : true }",
            "ECHO: true, true, true",
            "ECHO: { x : undef, det : undef, singular : true }",
            "ECHO: { x : [[1, 2], [1, 2]], det : 8, singular : false }",
            "WARNING: linear_solve() right-hand side contains a non-finite value",
            "ECHO: undef",
        ]
    );
}

#[test]
fn BcovFunctionBuiltins__ParentModuleDefaultsToOneAndInverseTrigOffTheTable() {
    assert_eq!(
        run("echo(parent_module(), asin(0.3), acos(-0.3), atan2(-1,-1), sign(5), ln(5));module pm() \
         echo(parent_module(), parent_module(0));pm();"),
        [
            "WARNING: Parent module index (1) greater than the number of modules on the stack",
            "ECHO: undef, 17.4576, 107.458, -135, 1, 1.60944",
            "WARNING: Parent module index (1) greater than the number of modules on the stack",
            "ECHO: undef, \"pm\"",
        ]
    );
}
// Matches RC1, except that RC1 places the children(5) warning on the
// children() line in ch(), where we name the ch() call (cut off here).
#[test]
fn BcovUserCalls__DollarParametersLetsEmptyLoopsAndChildren() {
    assert_eq!(
        run("module q($x = 1, y = 2) echo($x, y);q(); q(5); q($x = 7);function fd($a, b = 2) = [$a, b, $c];$c \
         = 0;echo(fd(1), fd($a = 3), fd(4, $c = 9));echo(let(a = 1, a = 2) a, let($d = 4) $d, [for (i = \
         [0:1]) let($e = i) $e], [let(b = 1, b = b + 1) b]);for (i = [0:1]) {}for (i = [0:1]) { x = i; }\
         module w() { children(); }module n() echo($children, $parent_modules);module p() n() children();\
         p() { cube(1); cube(2); }module ch() { children(0); children([0:1]); children(5); }ch() { \
         echo(\"c0\"); echo(\"c1\"); }module cd() { $z = 3; children(); }cd() echo($z);"),
        [
            "ECHO: 1, 2",
            "ECHO: 5, 2",
            "ECHO: 7, 2",
            "ECHO: [1, 2, 0], [3, 2, 0], [4, 2, 9]",
            "WARNING: Ignoring duplicate variable assignment \"a\" = 2",
            "WARNING: Ignoring duplicate variable assignment \"b\" = 2",
            "ECHO: 1, 4, [0, 1], [1]",
            "ECHO: 1, 2",
            "ECHO: \"c0\"",
            "ECHO: \"c0\"",
            "ECHO: \"c1\"",
            "WARNING: Children index (5) out of bounds (2 children)",
            "ECHO: 3",
        ]
    );
}

// -- our extensions: function_ref/module_ref, children(separate), profile_time

#[test]
fn BcovExtensions__FunctionAndModuleRefsRejectBadNames() {
    assert_eq!(
        run("echo(function_ref(5), function_ref(\"nope\"), function_ref(\"a\", \"b\"), module_ref(name = \
         \"cube\"), module_ref(\"nope\"));echo(module_ref(\"cube\")(1), function_ref(\"sin\")(30), \
         is_module(module_ref(\"cube\")));"),
        [
            "WARNING: function_ref() takes one argument, a function's name as a string",
            "WARNING: function_ref(): no function named 'nope'",
            "WARNING: function_ref() takes one argument, a function's name as a string",
            "WARNING: module_ref() takes one argument, a module's name as a string",
            "WARNING: module_ref(): no module named 'nope'",
            "ECHO: undef, undef, undef, undef, undef",
            "WARNING: A module cannot be called as a function; call it as a statement",
            "ECHO: undef, 0.5, true",
        ]
    );
}

#[test]
fn BcovExtensions__SeparateChildrenFalseyPositionalAndOutOfRange() {
    let kids = "{ cube(4); translate([1,1,1]) cube(4); }";
    let volume_and_log = |body: &str| {
        let e = eval_src(&format!(
            "module s() {body}
s() {kids}"
        ));
        let volume: f64 = e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum();
        (volume, e.messages().iter().map(|m| cut(m)).collect::<Vec<_>>())
    };
    let volume_of = |body: &str| volume_and_log(body).0;
    // A falsey separate= is an ordinary children(): one operand, the union.
    assert_near!(volume_of("difference() children(separate = false);"), 101, 1e-9);
    // separate given positionally, after a range index.
    assert_near!(volume_of("difference() children([0:1], true);"), 37, 1e-9);
    assert_near!(volume_of("difference() children(0, true);"), 64, 1e-9);
    let (volume, log) = volume_and_log("difference() children(5, separate = true);");
    assert_eq!(volume, 0.0);
    assert_eq!(log, ["WARNING: Children index (5) out of bounds (2 children)"]);
}

#[test]
fn BcovExtensions__ProfileTimeLabelFromNamedOrFirstPositional() {
    let log = run("x = profile_time(z = 1, label = \"L\") 5;\ny = profile_time(\"P\", \"Q\") 6;\necho(x, y);");
    assert_eq!(log.len(), 5);
    assert_eq!(log[0], "WARNING: variable \"z\" not specified as parameter");
    assert!(log[1].starts_with("PROFILE: L: "));
    assert_eq!(log[2], "WARNING: Too many unnamed arguments supplied");
    assert!(log[3].starts_with("PROFILE: P: "));
    assert_eq!(log[4], "ECHO: 5, 6");
}

#[test]
fn BcovValues__ObjectKeyQuotingSmallNumbersZeroStepRangesAndCallableNames() {
    // The first three lines as RC1 prints them.
    assert_eq!(
        run("echo(object([[\"1a\", 2], [\"a b\", 3], [\"_x\", 4], [\"x1\", 5], [\"\", 6]]));echo(1e-5, 5e-5, \
         0.00005, 1.5e-5, 123456.5, 1234567, 0.000001);echo([0:0:1], len([for (x=[0:0:1]) x]));echo(-0.0, \
         [1/0, -1/0], 1e100);"),
        [
            "ECHO: { \"1a\" : 2, \"a b\" : 3, _x : 4, x1 : 5,  : 6 }",
            "ECHO: 0.00001, 0.00005, 0.00005, 0.000015, 123457, 1.23457e+6, 1e-6",
            "WARNING: Bad range parameter in for statement: too many elements (4294967295)",
            "ECHO: [0 : 0 : 1], 0",
            "ECHO: 0, [inf, -inf], 1e+100",
        ]
    );
    // References and literals are ours: each prints the way it was made.
    assert_eq!(
        run("function fz(x) = x; module mz() {} mm = module(x) { cube(x); };echo(function_ref(\"sin\"), \
         function_ref(\"fz\"), module_ref(\"mz\"), module_ref(\"cube\"), mm, function(x) x);"),
        ["ECHO: function sin, function fz, module mz, module cube, module(x) { cube(x); }, function(x) x"]
    );
}

#[test]
fn BcovSvgImport__UseCloneCharacterReferencesBadTransformsAndPercentPages() {
    // <use> by xlink:href and href (a missing id, an id without '#'),
    // decimal and hex character references, exponents and implicit
    // line-tos in paths, an <image> beside shapes, malformed transforms, a
    // percent/em page and a malformed preserveAspectRatio. Checked against RC1.
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"50%\" height=\"2em\" viewBox=\"0 0 20 10\" preserveAspectRatio=\"xFooYMid\">\n  <defs>\
         <rect id=\"r\" width=\"2\" height=\"2\"/><circle id=\"c\" r=\"1\"/></defs>\n  <use \
         xlink:href=\"#r\" x=\"5\" y=\"1\"/>\n  <use href=\"#nope\"/>\n  <use href=\"r\"/>\n  <use \
         href=\"#c\" transform=\"translate(10)\" x=\"1\"/>\n  <rect x=\"0\" y=\"0\" width=\"&#51;\" \
         height=\"&#x34;\" fill=\"a&amp;b\"/>\n  <path d=\"M 0 6 L 1e1 6 L 10 7e-0 L 0 7 Z\"/>\n  <path \
         d=\"M0,8-1,9-2,8z\"/>\n  <image x=\"0\" y=\"0\" width=\"1\" height=\"1\" href=\"a.png\"/>\n  \
         <rect transform=\"matrix(1 2 3)\" x=\"15\" y=\"0\" width=\"1\" height=\"1\"/>\n  <rect \
         transform=\"translate(1 2 3) foo(1)\" x=\"17\" y=\"0\" width=\"1\" height=\"1\"/>\n\
         </svg>\n",
        ),
        0.9996,
        -0.353,
        4.294,
        3.175,
        6.058,
    );
}

// Imports `svg` with `args`, returning (area, messages).
fn import_svg_with(svg: &str, args: &str) -> (f64, Vec<String>) {
    let e = eval_src(&format!("import(\"{}\"{args});", fixture("bcov_args.svg", svg)));
    let area = e.bodies.iter().filter_map(|b| b.section.as_ref()).map(|s| s.area()).sum();
    (area, e.messages().iter().map(|m| cut(m)).collect())
}

#[test]
fn BcovSvgImport__LayerAndIdFiltersDpiAndBadViewBoxes() {
    // Areas and the no-match warning checked against RC1.
    let layers = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" viewBox=\"0 0 -5 5\">\n  <g \
         inkscape:groupmode=\"layer\" inkscape:label=\"L1\"><rect id=\"a\" width=\"2\" height=\"2\"/>\
         <rect id=\"b\" x=\"3\" width=\"1\" height=\"1\"/></g>\n  <g inkscape:groupmode=\"layer\" \
         inkscape:label=\"L2\"><rect id=\"a2\" x=\"5\" width=\"3\" height=\"3\"/></g>\n  <g \
         inkscape:groupmode=\"layer\"><rect x=\"9\" width=\"3\" height=\"3\"/></g>\n\
         </svg>\n";
    assert_eq!(import_svg_with(&layers, ", layer=\"L1\""), (5.0, vec![]));
    assert_eq!(import_svg_with(&layers, ", id=\"b\", layer=\"L1\""), (1.0, vec![]));
    assert_eq!(
        import_svg_with(&layers, ", id=\"a2\", layer=\"L1\""),
        (0.0, vec!["WARNING: import() filter id = \"a2\", layer = \"L1\" did not match anything".to_string()])
    );
    // A dpi of 0 falls back to 72 (RC1 words the warning differently).
    let (area, log) = import_svg_with(&layers, ", dpi=0");
    assert_near!(area, 23, 1e-9);
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("WARNING: Invalid dpi value given, using default of 72 dpi."));
    // A viewBox that is not four numbers is none; so is a bad aspect ratio.
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 a 5" preserveAspectRatio="xMidYMid foo"><rect width="2" height="2"/></svg>"#,
        ),
        4.0,
        0.0,
        1.528,
        2.0,
        3.528,
    );
    expect_svg(
        import_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 20 5" preserveAspectRatio="a b c"><rect width="2" height="2"/></svg>"#,
        ),
        0.1245,
        0.0,
        1.852,
        0.353,
        2.205,
    );
}

#[test]
fn BcovSvgImport__AnImageAloneSaysWhyNothingWasImported() {
    // Ours alone: RC1 imports nothing silently.
    let (area, log) = import_svg_with(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><image x="0" y="0" width="1" height="1" href="a.png"/></svg>"#,
        "",
    );
    assert_eq!(area, 0.0);
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("the SVG holds only a bitmap <image>, which has no outline to import"));
}
// RC1 prints both escape warnings first, at parse time, and once each.
#[test]
fn BcovExprEval__NonNumericOperandsAndEscapesWarnedOncePerLiteral() {
    assert_eq!(
        run("t = true;echo(2 ^ t, t | 5, \"a\" >> 1, t / [1], [1] / [1]);for (i = [0:1]) echo(str(\"\\q\", \
         i));function u(x) = \"\\w\";echo(u(1), u(2));"),
        [
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "WARNING: undefined operation (number ^ bool)",
            "WARNING: undefined operation (bool | number)",
            "WARNING: undefined operation (string >> number)",
            "WARNING: undefined operation (bool / vector)",
            "WARNING: undefined operation (vector / vector)",
            "ECHO: undef, undef, undef, undef, undef",
            "ECHO: \"q0\"",
            "ECHO: \"q1\"",
            "ECHO: \"w\", \"w\"",
        ]
    );
}

#[test]
fn BcovUserCalls__GlobalsOfTwoUsedFilesEachReadByTheirOwnFunctions() {
    // RC1: ECHO: 3, 1.
    let a = fixture("use_a.scad", "ga = 1;\nfunction fa() = ga;\n");
    let b = fixture("use_b.scad", "gb = 2;\nfunction fb() = gb + 1;\n");
    let main = fixture("use_main.scad", &format!("use <{a}>\nuse <{b}>\necho(fb(), fa());\n"));
    let ast = get_ast_from_file(&main, false, true).unwrap();
    let mut run = FileRun::new(&ast, &main, EvalOptions::default());
    run.run(true);
    assert_eq!(*run.log.borrow(), ["ECHO: 3, 1"]);
}

#[test]
fn BcovProfiling__RecursionThroughAlternatingSitesGetsANodePerLevel() {
    // f recurses from line 2 (even n) and line 3 (odd n), alternately, so no
    // level is a direct self-call of its parent's site; and line 4 calls it
    // twice, at two columns, and line 5 once more.
    let (r, _) = profile(
        "function f(n) = n <= 0 ? 0 :\n    n % 2 == 0 ? 1 + f(n - 1) :\n    1 + f(n - 1);\n\
         x = f(4) + f(3);\ny = f(1);\n",
    );
    // <toplevel>, then f(4)'s chain of 5, f(3)'s of 4 and f(1)'s of 2.
    assert_eq!(r.paths.len(), 12);
    assert_eq!(r.paths[0].children.len(), 3);
    let mut calls_by_line = BTreeMap::new();
    for s in &r.call_sites {
        *calls_by_line.entry(s.call_line).or_insert(0) += s.call_count;
    }
    assert_eq!(calls_by_line, BTreeMap::from([(2, 3), (3, 5), (4, 2), (5, 1)]));
    for path in &r.paths[1..] {
        assert_eq!(path.call_count, 1);
    }
}

#[test]
fn BcovCompiler__EmptyLoopBodiesDynamicLetsAndRecursiveLetLiterals() {
    assert_eq!(
        run("module e() { for (i = [0:1]) {} intersection_for (i = [0:1]) {} echo(\"e\"); }e();module l() { \
         let($v = 2) echo($v); let(a = 1, a = 2) echo(a); }l();function lc() = [for (i = [0:0]) let($w = \
         i + 5, b = 1, b = 2) [$w, b]];echo(lc());c = true;echo(let(g = c ? function(n) n <= 0 ? 0 : 1 + \
         g(n - 1) : function(n) -1) g(3));echo(let(g = /* note */ function(n) n <= 0 ? 0 : 2 + g(n - 1)) \
         g(3));echo(let(g = c ? function(n) 1 : 5) g(0));function h(a) = [a, $zz];echo(h(1, $zz = 3));"),
        [
            "ECHO: \"e\"",
            "ECHO: 2",
            "WARNING: Ignoring duplicate variable assignment \"a\" = 2",
            "ECHO: 1",
            "WARNING: Ignoring duplicate variable assignment \"b\" = 2",
            "ECHO: [[5, 1]]",
            "ECHO: 3",
            "ECHO: 6",
            "ECHO: 1",
            "ECHO: [1, 3]",
        ]
    );
}

#[test]
fn BcovVm__AssertWithChildrenAndCallsOfNonCallableVariables() {
    assert_eq!(
        run("module m() { assert(true) echo(\"child\"); }m();function k(a) = let(q = 5) q(a);echo(k(1));\
         module w() { z = 3; z(); }w();"),
        [
            "ECHO: \"child\"",
            "WARNING: Ignoring unknown function 'q'",
            "ECHO: undef",
            "WARNING: Ignoring unknown module 'z'",
        ]
    );
}

#[test]
fn BcovValues__EscapesTiesObjectKeysAndOperandShapes() {
    assert_eq!(
        run("echo(\"\\x4g|\\x4G|\\xAf|é|\\uZZZZ|\\ud83d|\\U110000|\\U01F600\");echo(1.0000051, 2.0000049, \
         1.2345650001);echo(object(), object([[\"é\", 1], [\"x_1\", 2], [\"a-b\", 3]]));echo([1/0:0:1]);\
         echo([true] + [1], [1] + [true]);echo([1, 2] * [\"a\", [1]], [[1]] * [\"a\"], [[1, 2], 5] * \
         [[1], [2]]);echo(\"a\" | 1, 1 & \"a\", \"a\" << 1, 1 >> \"a\", 1 << -1, 1 << 64);echo([1, \
         2][-1], [1, 2][1.5]);echo(is_undef(1, 2), is_undef(x = 1));echo([each []], [for (i = [0:1]) each \
         [], 1]);echo(-[1, \"a\"], -\"a\", ![], !object(), ![1]);"),
        [
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "WARNING: Undefined escape sequence",
            "ECHO: \"x4g|x4G|xAf|é|uZZZZ| | |😀\"",
            "ECHO: 1.00001, 2, 1.23457",
            "ECHO: { }, { \"é\" : 1, x_1 : 2, \"a-b\" : 3 }",
            "ECHO: [inf : 0 : 1]",
            "ECHO: [undef], [undef]",
            "WARNING: undefined vector*vector multiplication where first elements are types number and string",
            "WARNING: undefined vector*vector multiplication where first elements are types vector and string",
            "WARNING: matrix*matrix left operand row length does not match right operand row \
                       count (0 != 2) at row 1",
            "ECHO: undef, undef, undef",
            "WARNING: undefined operation (string | number)",
            "WARNING: undefined operation (number & string)",
            "WARNING: undefined operation (string << number)",
            "WARNING: undefined operation (number >> string)",
            "WARNING: negative shift",
            "WARNING: shift too large",
            "ECHO: undef, undef, undef, undef, undef, undef",
            "ECHO: undef, 2",
            "WARNING: is_undef() number of parameters does not match: expected 1, found 2",
            "ECHO: undef, false",
            "ECHO: [], [1]",
            "WARNING: undefined operation (-string)",
            "ECHO: [-1, undef], undef, true, true, false",
        ]
    );
}

#[test]
fn BcovUserCalls__ChildrenIndexNamedUnknownArgsAndDollarLiteralParams() {
    assert_eq!(
        run("module pm() echo(parent_module(5));pm();module ci() children(index = 0);ci() echo(\"ci\");module \
         cn() children(foo = 1);cn() echo(\"cn\");children();g = function($a) $a + 1;echo(g(3));\
         echo(g());"),
        [
            "WARNING: Parent module index (5) greater than the number of modules on the stack",
            "ECHO: undef",
            "ECHO: \"ci\"",
            "WARNING: variable \"foo\" not specified as parameter",
            "ECHO: \"cn\"",
            "ECHO: 4",
            "WARNING: undefined operation (undefined + number)",
            "ECHO: undef",
        ]
    );
}

#[test]
fn BcovUserCalls__OursOnlyFunctionRefOverflowAndSeparateWithoutChildren() {
    // function_ref() and children(separate=) are ours: a named argument then
    // two positionals overflow the parameters; a separating forward with no
    // children, or at top level, contributes nothing.
    assert_eq!(
        run("function f(a, b) = [a, b];\necho(function_ref(\"f\")(b = 1, 2, 3));\n\
         module cs() { union() children(separate = true); }\n\
         cs();\nchildren(separate = true);\n"),
        ["WARNING: Too many unnamed arguments supplied", "ECHO: [2, 1]"]
    );
}

#[test]
fn BcovVm__DollarDefaultsDuplicateParametersAndRandsUnderWrappers() {
    // RC1: the same echoes. A repeated parameter name binds every copy.
    assert_eq!(
        run("function fd($a = 2, b) = [$a, b];\necho(fd(), fd(b = 1));\n\
         module md($a = 3) echo($a);\nmd();\nfunction dd($x, $x) = $x;\n\
         echo(dd(5));\nfunction de(x, x) = x;\necho(de(6));\n\
         module dm($y, $y) echo($y);\ndm(7);\n"),
        ["ECHO: [2, undef], [2, 1]", "ECHO: 3", "ECHO: 5", "ECHO: 6", "ECHO: 7"]
    );
    // rands() under a transform, a nested transform, color(), a modifier and
    // render(): each node is built, and RC1 places all five cubes at x 0..1.
    let e = eval_src(
        "module r() {\n    translate([rands(0, 0, 1)[0], 0, 0]) cube(1);\n    translate([1, 0, 0]) \
         translate([rands(0, 0, 1)[0], 0, 0]) cube(1);\n    color(\"red\") translate([rands(0, 0, 1)[0], \
         0, 0]) cube(1);\n    # translate([rands(0, 0, 1)[0], 0, 0]) cube(1);\n    render() \
         translate([rands(0, 0, 1)[0], 0, 0]) cube(1);\n\
         }\nr();\n",
    );
    let (mut volume, mut min_x, mut max_x) = (0.0, 1e9_f64, -1e9_f64);
    for body in e.bodies.iter().filter_map(|b| b.body.as_ref()) {
        volume += body.volume();
        min_x = min_x.min(body.bounding_box().min.x);
        max_x = max_x.max(body.bounding_box().max.x);
    }
    assert_eq!(min_x, 0.0);
    assert_eq!(max_x, 2.0);
    assert_near!(volume, 5, 1e-9); // five unit cubes, not yet unioned
}

#[test]
fn BcovVm__AssertWithAnExtraArgumentWarnsThenFails() {
    let (e, result) = try_eval_src("module a() assert(false, \"msg\", 3);\na();\n", EvalOptions::default());
    let mut log = e.messages();
    log.extend(result.err().map(|e| e.to_string()));
    let log: Vec<String> = log.iter().map(|m| cut(m)).collect();
    assert_eq!(log, ["WARNING: Too many unnamed arguments supplied", "ERROR: Assertion 'false' failed: \"msg\""]);
}

#[test]
fn BcovFunctionBuiltins__ZeroTurnsEmptyOrdSearchShapesUnorderedLookupAndBadChr() {
    assert_eq!(
        run("echo(sin(180), sin(-180), cos(90), cos(270), sin(0));echo(ord(\"\"), pow(0, 2), pow(0, -1));\
         echo(search(\"a\", \"aba\", 0), search([5, 1], [1, 2]), search(\"a\", [[\"a\"], [1], \"b\"], 0, \
         1));echo(search(match_value = \"a\", string_or_vector = \"abc\"), search(\"x\", [\"a\", \
         [\"x\"]], 0, 0));echo(lookup(1.5, [[3, 30], [2, 20], [0, 0]]), lookup(2.5, [[3, 30], [2, 20], \
         [4, 40]]));echo(cross([1, \"a\", 0], [0, 1, 0]), cross([0/0, 0, 0], [1, 0, 0]));echo(chr(0), \
         chr(55296), chr(1114112), chr(65));"),
        [
            "ECHO: 0, 0, 0, 0, 0",
            "ECHO: undef, 0, inf",
            "WARNING: Invalid entry in search vector at index 0, required number of values in \
                       the entry: 2. Invalid entry: [\"a\"]",
            "ECHO: [[0, 2]], [[], 0], []",
            "WARNING: Invalid entry in search vector at index 0, required number of values in \
                       the entry: 1. Invalid entry: \"a\"",
            "ECHO: [0], []",
            "ECHO: 15, 25",
            "WARNING: Invalid value in parameter vector for cross()",
            "WARNING: Invalid value (NaN) in parameter vector for cross()",
            "ECHO: undef, undef",
            "ECHO: \"\", \"\", \"\", \"A\"",
        ]
    );
}

#[test]
fn BcovSvgImport__WhitespaceQuotingBadTransformArgsPageUnitsAndAspectRatios() {
    // Each checked against RC1, except k1's arc with ry=0, which follows the
    // SVG spec (a straight line) where RC1 puts a vertex at the origin: RC1
    // gives 7.25 there. The rest: tab/newline/CR in attributes, single quotes,
    // T with no Q before it, an empty polygon, a <use>/<image>/unnamed shape
    // in <defs>, wrong argument counts for transforms, a hidden <image>, a
    // percent/em page with no viewBox, a negative viewBox, malformed
    // preserveAspectRatio values, and a width with a leading space.
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><rect \
         x=\"20\" width=\"1\" height=\"1\"/><rect x='0' width=\"2\" height=\"1\"/><path d=\"M0 3\tL1 3\n\
         L1 4\rz\"/><path d=\"M0 6 T 2 8 L 0 8 z\"/><path d=\"M3 0 A 1 0 0 0 1 5 2 L 3 2 z\"/><polygon \
         points=\"\"/><defs><rect width=\"9\" height=\"9\"/><use href=\"#q\"/><image width=\"1\" \
         height=\"1\"/></defs></svg>",
        ),
        7.5,
        0.0,
        -8.0,
        21.0,
        0.0,
    ); // k1
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><rect \
         x=\"20\" width=\"1\" height=\"1\"/><rect transform=\"scale(1 2 3)\" width=\"1\" height=\"1\"/>\
         <rect transform=\"rotate(1 2)\" x=\"2\" width=\"1\" height=\"1\"/><rect transform=\"skewX(1 2)\" \
         x=\"4\" width=\"1\" height=\"1\"/><rect transform=\"skewY(1 2)\" x=\"6\" width=\"1\" \
         height=\"1\"/><g style=\"display:none\"><image width=\"1\" height=\"1\"/></g></svg>",
        ),
        5.0,
        0.0,
        -1.0,
        21.0,
        0.0,
    ); // k2
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10%\" height=\"2em\"><rect x=\"20\" width=\"1\" height=\"1\"/></svg>",
        ),
        1.0,
        20.0,
        -1.0,
        21.0,
        0.0,
    ); // k3
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10\" height=\"10\" viewBox=\"0 0 5 -5\"><rect x=\"20\" width=\"1\" height=\"1\"/></svg>",
        ),
        1.0,
        20.0,
        2.528,
        21.0,
        3.528,
    ); // k4
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10\" height=\"10\" viewBox=\"0 0 40 5\" preserveAspectRatio=\"xMidYMi\"><rect x=\"20\" \
         width=\"1\" height=\"1\"/></svg>",
        ),
        0.0078,
        1.764,
        1.896,
        1.852,
        1.984,
    ); // k5
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10\" height=\"10\" viewBox=\"0 0 40 5\" preserveAspectRatio=\"yMidxMid\"><rect x=\"20\" \
         width=\"1\" height=\"1\"/></svg>",
        ),
        0.0078,
        1.764,
        1.896,
        1.852,
        1.984,
    ); // k6
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10\" height=\"10\" viewBox=\"0 0 40 5\" preserveAspectRatio=\"xMidXMid\"><rect x=\"20\" \
         width=\"1\" height=\"1\"/></svg>",
        ),
        0.0078,
        1.764,
        1.896,
        1.852,
        1.984,
    ); // k7
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"10\" height=\"10\" viewBox=\"0 0 40 5\" preserveAspectRatio=\"xMidYFoo\"><rect x=\"20\" \
         width=\"1\" height=\"1\"/></svg>",
        ),
        0.0078,
        1.764,
        1.896,
        1.852,
        1.984,
    ); // k8
    expect_svg(
        import_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\" \
         10\" height=\"10\"><rect x=\"20\" width=\"1\" height=\"1\"/></svg>",
        ),
        1.0,
        20.0,
        2.528,
        21.0,
        3.528,
    ); // k9
}

// A step too small to move the start (1 at 1e17, where doubles are 16
// apart) used to leave the walk stuck, hanging uncancellably. It now
// stops at the range's element count, as OpenSCAD 2026.11-RC1 does:
// 97 elements, and 1 for [1e17:1:1e17+3] (whose end rounds to the start).
#[test]
fn BcovExprEval__ARangeWhoseStepCannotMoveItsStartEndsAtItsCount() {
    assert_eq!(
        run("x = [for (i = [1e17:1:1e17+96]) i]; echo(len(x), x[96]);for (i = [1e17:1:1e17+3]) echo(i);"),
        ["ECHO: 97, 1e+17", "ECHO: 1e+17"]
    );
}

// Nested echo() children at top level re-enter the VM once each with no
// call running and a children-list chunk (no selfDecl): the native-depth
// guard then had no node to report at and dereferenced null. Audit
// F-c0a08b6f5a.
#[test]
fn BcovExprEval__NativeDepthGuardWithNoCallRunningReportsInsteadOfCrashing() {
    let error = eval_error(&("echo(1) ".repeat(60) + "cube(1);"));
    assert!(error.contains("Recursion too deep (native call stack)"), "{error}");
}
