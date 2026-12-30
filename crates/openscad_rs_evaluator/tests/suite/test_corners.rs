//! Odd input. The expected answers are those of the C++ program.

use crate::common::*;
use crate::test_export::bodies_of;
use crate::test_use::{said, Dir};
use openscad_rs_evaluator::export::*;

/// What the script says.
fn says(code: &str) -> Vec<String> {
    eval_src(code).messages()
}
fn volume(e: &Evaluated) -> f64 {
    e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum()
}
fn is_empty(e: &Evaluated) -> bool {
    e.bodies.iter().all(|b| {
        b.body.as_ref().is_none_or(|s| s.is_empty()) && b.section.as_ref().is_none_or(|s| s.is_empty())
    })
}

// -- expressions --

#[test]
fn Corners__ListsCompareItemByItem() {
    assert_eq!(says(r#"echo([2]<[1], [[2]]<[[1]], ["b"]<["a"], 1<2);"#), ["ECHO: false, false, false, true"]);
}
#[test]
fn Corners__ALetInAListSetsASpecialVariable() {
    assert_eq!(says("function f()=$x; echo([let($x=5) f()]);"), ["ECHO: [5]"]);
}
#[test]
fn Corners__AStringIsReadByCharacter() {
    assert_eq!(says(r#"s="héllo"; echo(s[1], s[9], s[0], "abc"[1]);"#), [r#"ECHO: "é", undef, "h", "b""#]);
}
#[test]
fn Corners__EmptyRangesAreEqual() {
    let e = eval_src("echo([1:0]==[5:3], [0:2]==[0:1:2], [1:0]==[0:2], [0:1]==[0:2]);");
    assert_eq!(e.last_message(), "ECHO: true, true, false, false");
}
#[test]
fn Corners__RandsTakesASeedOfZeroAndOneThatIsTiny() {
    let zero = "ECHO: [0.592845, 0.844266]";
    let tiny = "ECHO: [0.616908, 0.843298]";
    assert_eq!(says("echo(rands(0,1,2,0)); echo(rands(0,1,2,1e-310)); echo(rands(0,1,2,-0.0));"), [zero, tiny, zero]);
    assert_eq!(
        says("echo(rands(0,1,2,5e-324)); echo(rands(0,1,2,1/0));"),
        ["ECHO: [0.632398, 0.608402]", "ECHO: [0.0776717, 0.997662]"]
    );
}
#[test]
fn Corners__LinearSolveRefusesInfinity() {
    let e = eval_src("echo(linear_solve([[1/0,0],[0,1]],[1,1])); echo(linear_solve([[1,0],[0,1]],[1/0,1]));");
    assert!(e.said("linear_solve() matrix contains a non-finite value"));
    assert!(e.said("linear_solve() right-hand side contains a non-finite value"));
    assert_eq!(e.last_message(), "ECHO: undef");
}

// -- function_ref() and module_ref() --

#[test]
fn Corners__TheRefFunctionsCanBeHeldInAVariable() {
    let e = eval_src(
        r#"f = function_ref("function_ref"); echo(f("sin")(90));
        m = function_ref("module_ref")("cube"); m(3);"#,
    );
    assert_eq!(e.messages(), ["ECHO: 1"]);
    assert_near!(volume(&e), 27, 1e-9);
}
#[test]
fn Corners__BuiltinModulesWithTheirOwnRulesCanBeHeldInAVariable() {
    let e = eval_src(r#"m = module_ref("color"); m("red") cube(2); r = module_ref("roof"); r() square(4);"#);
    assert_eq!(e.bodies[0].color, Some([1.0, 0.0, 0.0, 1.0]));
    assert_eq!(e.messages(), [""; 0]);
    assert_near!(volume(&e), 8.0 + 32.0 / 3.0, 1e-3);
}

// -- shapes --

#[test]
fn Corners__ASquareOfNoNumberHasTheSizeOne() {
    let e = eval_src(r#"square("a");"#);
    assert!(e.said(r#"Unable to convert square(size="a", ...) parameter to a number or a vec2 of numbers"#));
    assert_double_eq!(e.bodies[0].section.as_ref().unwrap().area(), 1);
}
#[test]
fn Corners__APolygonOfAnObjectNeedsItsVertices() {
    assert!(eval_error("polygon(object(foo=1));").contains("polygon: object has no 'vertices' (or 'points') key"));
}
#[test]
fn Corners__AnExtrusionAlongNothingIsEmpty() {
    assert!(is_empty(&eval_src("linear_extrude(height=5, v=[0,0,0]) square(1);")));
}
#[test]
fn Corners__OperationsOnNothingAreEmpty() {
    let e = eval_src(
        r#"union(){} hull(){} minkowski(){} fill(){} roof(){} roof() square(0); fill() square(0);
        fill() difference(){square(1); square(2);} offset(1) square(0); offset(r=1) difference(){square(1); square(2);}
        projection() cube(0); render(){} intersection(){cube(); translate([3,0,0]) cube();} color("red") union(){}
        rotate_extrude() square(0);"#,
    );
    assert!(is_empty(&e));
    assert_eq!(e.messages(), [""; 0]);
}
#[test]
fn Corners__MinkowskiOfAShapeAndNothingIsTheShape() {
    let one = |code: &str| assert_near!(volume(&eval_src(code)), 1, 1e-9);
    one("minkowski(){cube(1); cube(0);}");
    one("minkowski(){cube(0); cube(1);}");
    one("minkowski_difference(){cube(1); cube(0);}");
    one("minkowski_difference(){cube(0); cube(1);}");
}
#[test]
fn Corners__AnInfiniteFnDrawsLikeNone() {
    let full = volume(&eval_src("rotate_extrude(angle=90, $fn=1/0) translate([2,0]) square(1);"));
    let none = volume(&eval_src("rotate_extrude(angle=90) translate([2,0]) square(1);"));
    assert!(full > 0.0 && none > 0.0, "{full} {none}");
}
#[test]
fn Corners__AFaceThatNamesACornerTwiceIsLeftOut() {
    let e = eval_src(
        "polyhedron([[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1]],
        [[0,0,1],[0,1,2,3],[1,0,4],[2,1,4],[3,2,4],[0,3,4],[3,3,3]]);",
    );
    assert_near!(volume(&e).abs(), 1.0 / 3.0, 1e-6);
}
#[test]
fn Corners__ATwistWithACoarseErrorStillTurns() {
    let e = eval_src("linear_extrude(5, twist=90, $fe=100) circle(1, $fe=0.1);");
    assert!(volume(&e) > 5.0 && volume(&e) < 5.0 * std::f64::consts::PI);
}

// -- more expressions --

#[test]
fn Corners__ALetBeforeAForSetsWhatTheForSees() {
    let e = eval_src("echo([let(a=1,a=2) for(i=[1]) a], [let($x=5) for(i=[1]) $x+i]);");
    assert!(e.said("Ignoring duplicate variable assignment \"a\" = 2"));
    assert_eq!(e.last_message(), "ECHO: [1], [6]");
}
#[test]
fn Corners__AParametersDefaultCanLoop() {
    let code = "function f(a=[for(i=[1:2]) i], b=let(c=3) c, d=[let(e=1) for(i=[1:2]) e+i]) = [a,b,d]; echo(f());";
    assert_eq!(says(code), ["ECHO: [[1, 2], 3, [2, 3]]"]);
}
#[test]
fn Corners__AModuleLiteralInTwoFunctionsSeesTheParametersOfBoth() {
    let e = eval_src("f = function(x) function(y) x>0 ? module() { cube([x,y,4]); } : undef; m = f(2)(3); m();");
    assert_near!(volume(&e), 24, 1e-9);
}
#[test]
fn Corners__CallingWhatIsNoFunctionSaysWhatItIs() {
    let warning = "WARNING: Can't call function on number in file <string>, line 1";
    assert_eq!(says("echo((5)(3)); echo([1][0](2));"), [warning, "ECHO: undef", warning, "ECHO: undef"]);
}
#[test]
fn Corners__ALiteralIsNoDeclaredFunction() {
    let code = "function f(x) = x; g = function(x) x; r = function_ref(\"f\"); echo(g == r, r == g, r == r, g == g);";
    assert_eq!(says(code), ["ECHO: false, false, true, true"]);
}
#[test]
fn Corners__AFunctionPrintsItsDefaultsAndItsLists() {
    assert_eq!(
        says("echo(function(a=1,b) a); echo(function() [let(c=2) for(i=[1]) c]);"),
        ["ECHO: function(a = 1, b) a", "ECHO: function() [let(c = 2) (for(i = [1]) (c))]"]
    );
}
#[test]
fn Corners__CommentsKeptInTheTreeChangeNothing() {
    let code = "// first\nf = /* one */ function(x) /* two */ x + /* three */ 1;\nfunction g(x) = /* four */ x;\n\n\
                echo(/* five */ f, f(2), g(3));\n\
                echo(let(/* six */ h = /* seven */ function(n) n < 2 ? 1 : n * h(n - 1)) h(4));\n// last\ncube(1);\n";
    let ast = get_ast_from_string(code, true, "<string>").unwrap();
    let mut e = prepare("", EvalOptions::default());
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let bodies = e.ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    assert_eq!(e.messages(), ["ECHO: function(x) (x + 1), 3, 3", "ECHO: 24"]);
    assert_eq!(bodies.len(), 1);
}
#[test]
fn Corners__AnArgumentNamedTwiceKeepsItsLastValue() {
    let e = eval_src("f = function_ref(\"max\"); echo(f(a=2,a=3)); cube(size=1,size=3);");
    assert_eq!(e.messages()[0], "ECHO: 3");
    assert!(e.last_message().contains("argument \"size\" supplied more than once"));
}
#[test]
fn Corners__AnErrorInsideACalledFunctionNamesTheFunction() {
    let deep = "function n(k,v=[])=k==0?v:n(k-1,[v]); function e(a,b)=a==b; x=n(20000); echo(e(x,x));";
    let text = eval_error(deep);
    assert!(text.contains("a list or object nested more than 1000 levels deep"), "{text}");
    assert!(text.contains("called by 'e'"), "{text}");

    let text = eval_error("function f(n)=render(){ translate([f(n+1),0,0]) cube(); }; echo(f(0));");
    assert!(text.contains("Recursion too deep (native call stack)"), "{text}");

    let text = eval_error(
        r#"levelset(function(x,y,z) assert(x>100,"no") 1, bounds=[[0,0,0],[2,2,2]], edge=1);"#,
    );
    assert!(text.contains(r#"Assertion '(x > 100)' failed: "no""#), "{text}");
    assert!(text.contains("called by '<function literal>'"), "{text}");
}
#[test]
fn Corners__ASettingOfTheHostIsFoundByItsName() {
    let mut e = prepare("", EvalOptions::default());
    e.ctx.dyn_.set("$mine", num(4.0));
    let mut find = |name: &str| e.ev.eval_identifier(name, None, &e.ctx, true).unwrap();
    assert_eq!((find("$mine").as_num(), find("$other").is_undef()), (Some(4.0), true));
    assert!(e.said("Ignoring unknown variable \"$other\""));
}
#[test]
fn Corners__ASecondRunInTheSameContextIsNoReassignment() {
    let mut e = prepare("a = 1;\n", EvalOptions::default());
    e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    assert_eq!(e.messages(), [""; 0]);
}
#[test]
fn Corners__OperatorsCanBeAppliedToValues() {
    let mut e = prepare("", EvalOptions::default());
    let mut apply = |kind, a: f64, b: f64| e.ev.apply_binary(kind, &num(a), &num(b), None).unwrap();
    assert_eq!(apply(NodeKind::AdditionOp, 7.0, 2.0).as_num(), Some(9.0));
    assert_eq!(apply(NodeKind::SubtractionOp, 7.0, 2.0).as_num(), Some(5.0));
    assert_eq!(apply(NodeKind::MultiplicationOp, 7.0, 2.0).as_num(), Some(14.0));
    assert_eq!(apply(NodeKind::DivisionOp, 7.0, 2.0).as_num(), Some(3.5));
    assert_eq!(apply(NodeKind::LessThanOp, 7.0, 2.0).as_bool(), Some(false));
}
#[test]
fn Corners__BuiltinsThatNeedTheCallGiveNothingWithoutIt() {
    use openscad_rs_evaluator::function_builtins::eval_builtin;
    let mut e = prepare("", EvalOptions::default());
    for name in ["object", "no_such_function"] {
        assert!(eval_builtin(&mut e.ev, name, &Default::default(), &expr_src("1")).unwrap().is_undef());
    }
}
#[test]
fn Corners__AValueShowsAsEchoPrintsIt() {
    assert_eq!(format!("{:?}", Value::nums([1.0, 2.5])), "[1, 2.5]");
    assert_eq!(fmt_value(&Value::Closure(Default::default())), "<function-literal>");
}

// -- render() as an expression --

#[test]
fn Corners__MeasuringNothingGivesNothing() {
    let e = eval_src("echo(render(){cube(0); cube(0);}.dim); echo(render(){color(\"red\") cube();}.volume);");
    assert_eq!(e.messages(), ["ECHO: 0", "ECHO: 1"]);
}
#[test]
fn Corners__AShapeThatIsNotFiniteIsAnError() {
    let e = eval_src("echo(render(){scale(1e200) scale(1e200) cube();}.dim);");
    assert!(e.messages()[0].contains("render(): NonFiniteVertex; nothing to measure"), "{:?}", e.messages());
    assert_eq!(e.last_message(), "ECHO: 0");
    // It spoils a hull and a sum, but a union only leaves it out.
    assert!(is_empty(&eval_src("hull(){cube(); scale(1e200) scale(1e200) cube();}")));
    let e = eval_src("minkowski(){cube(); scale(1e200) scale(1e200) cube();}");
    assert!(is_empty(&e) && e.said("minkowski: result is not manifold"));
    let e = eval_src("cube(2); scale(1e200) scale(1e200) cube();");
    assert_near!(volume(&e), 8, 1e-9);
}

// -- files --

/// What a script says that reads one file of this content.
fn reads(name: &str, content: impl AsRef<[u8]>, code: &str) -> Evaluated {
    let dir = Dir::new();
    let path = format!("{}/{name}", dir.path());
    std::fs::write(&path, content).unwrap();
    eval_src(&code.replace("FILE", &path))
}

#[test]
fn Corners__ALibraryKeepsTheLastOfTwoWithOneName() {
    let lib = "function f()=1; function f()=2; a=1; a=2;";
    let out = said(&[("dup.scad", lib)], "l = import(\"dup.scad\"); echo(l.fn.f(), l.val);");
    assert!(out[0].contains("\"a\" was assigned on line 1 but was overwritten"), "{out:?}");
    assert_eq!(out[1], "ECHO: 2, { a : 2 }");
}
#[test]
fn Corners__ALibraryWithABadUseStillLoads() {
    let files = [("bad.scad", "a = ;\n"), ("lib.scad", "use <bad.scad>\na=3;")];
    let out = said(&files, "l = import(\"lib.scad\"); echo(l.val.a);");
    assert!(out[0].starts_with("use error: Syntax error in "), "{out:?}");
    assert_eq!(out[1], "ECHO: 3");
}
#[test]
fn Corners__AUsedFileWithoutItsIncludeKeepsTheRest() {
    let files = [("lib.scad", "include <nope.scad>\nfunction q()=1;")];
    let out = said(&files, "use <lib.scad>\necho(q());");
    assert!(out[0].starts_with("WARNING: Can't find include file 'nope.scad'. in file "), "{out:?}");
    assert_eq!(out[1], "ECHO: 1");
}
#[test]
fn Corners__ALibraryWithoutItsIncludeEndsTheRun() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "include <nope.scad>\n");
    let text = eval_error(&format!("l = import(\"{lib}\"); echo(l);"));
    assert!(text.starts_with("ERROR: Included file 'nope.scad' not found."), "{text}");
}
#[test]
fn Corners__ALibraryNeedsARunningScript() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "a=1;");
    let mut e = prepare("", EvalOptions::default());
    let r = e.ev.eval_expr(&expr_src(&format!("import(\"{lib}\")")), &e.ctx);
    let text = r.err().expect("an error").to_string();
    assert!(text.contains("import: a library can only be imported while a script runs"), "{text}");
}
#[test]
fn Corners__JsonNumbersOfEveryKind() {
    let text = r#"{"a":-3,"b":1.5,"d":18446744073709551615,"e":-9223372036854775809,"a":4,"f":[true,null,"x"]}"#;
    let e = reads("n.json", text, "echo(import(\"FILE\"));");
    let shown = "ECHO: { a : 4, b : 1.5, d : 1.84467e+19, e : -9.22337e+18, f : [true, undef, \"x\"] }";
    assert_eq!(e.messages(), [shown]);
}
#[test]
fn Corners__AHeightMapMayHaveCommentsButNoWords() {
    let e = reads("a.dat", "# c\n\n1 2\n3 4\n", "surface(\"FILE\");");
    assert!(e.messages().is_empty() && volume(&e) > 0.0);
    let e = reads("a.dat", "1 2\n3 x\n4 5\n", "surface(\"FILE\");");
    assert!(e.last_message().contains("bad lexical cast"), "{:?}", e.messages());
    // On a last line without an end nothing is said.
    let e = reads("a.dat", "1 2\n3 x", "surface(\"FILE\");");
    assert!(e.messages().is_empty() && is_empty(&e));
}
#[test]
fn Corners__AFolderSeenFromItselfIsADot() {
    let dir = Dir::new();
    assert_eq!(relative_to(dir.path(), dir.path()), ".");
}
#[test]
fn Corners__AnSvgThatIsNoneIsAnError() {
    let e = reads("a.svg", "<html><body></html>", "import(\"FILE\");");
    assert!(e.last_message().contains("ERROR: Error parsing file"), "{:?}", e.messages());
}
#[test]
fn Corners__ThePageOfAnSvgIsNoLayer() {
    let layer = |name: &str| format!("xmlns:inkscape=\"i\" inkscape:groupmode=\"layer\" inkscape:label=\"{name}\"");
    let rect = "<rect width=\"5\" height=\"2\"/>";
    let svg = format!("<svg {}>{rect}<g {}>{rect}</g></svg>", layer("L"), layer("M"));
    let e = reads("a.svg", &svg, "import(\"FILE\", layer=\"L\");");
    assert!(e.said("import() filter layer = \"L\" did not match anything") && is_empty(&e));
    assert!(!is_empty(&reads("a.svg", &svg, "import(\"FILE\", layer=\"M\");")));
}
#[test]
fn Corners__AnSvgTooLargeToFillIsAnError() {
    let width = |w: &str| {
        let svg = format!("<svg><rect width=\"{w}\" height=\"2\"/></svg>");
        reads("a.svg", svg, "import(\"FILE\");")
    };
    assert!(!is_empty(&width("1e10")));
    assert!(width("1e11").last_message().contains("ERROR: Error parsing file"));
}
#[test]
fn Corners__SvgPathsWithNothingToDraw() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <path style="junk;fill:none;a:b:c;stroke:red" d="Z M0 0 L5 0 L5 5 Z Z m1 1 l1 0 l0 1 M7 7"/><path d="z"/>
        <path d="M1 1 M2 2 M3 3 L4 4 L5 1 z M"/></svg>"#;
    let e = reads("a.svg", svg, "import(\"FILE\");");
    assert!(e.messages().is_empty() && !is_empty(&e));
}
fn dxf(lines: &[[f64; 4]], more: &str) -> String {
    let line = |[a, b, c, d]: &[f64; 4]| format!("0\nLINE\n8\n0\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n");
    let lines: String = lines.iter().map(line).collect();
    format!("0\nSECTION\n2\nENTITIES\n{lines}{more}0\nENDSEC\n0\nEOF\n")
}
#[test]
fn Corners__ADxfWithLoopsAtBothEndsOfALine() {
    let lines = [
        [0., 0., 5., 0.], [5., 0., 7., 1.], [7., 1., 7., -1.], [7., -1., 5., 0.],
        [0., 0., -2., 1.], [-2., 1., -2., -1.], [-2., -1., 0., 0.],
    ];
    let e = reads("a.dxf", dxf(&lines, ""), "import(\"FILE\");");
    assert_near!(e.bodies[0].section.as_ref().unwrap().area(), 4, 1e-6); // the two loops, as in RC1
}
#[test]
fn Corners__ADxfWithPartsThatAreNotWhole() {
    let square = [[0., 0., 1., 0.], [1., 0., 1., 1.], [1., 1., 0., 0.], [0., 0., f64::INFINITY, 0.]];
    let odd = "0\nVERTEX\n10\n1\n20\n1\n0\nSEQEND\n0\nLINE\n10\n3\n";
    let e = reads("a.dxf", dxf(&square, odd), "import(\"FILE\");");
    let all = e.messages();
    assert!(all[0].contains("Not enough input values for ENDSEC."), "{all:?}");
    assert!(!is_empty(&e));
}

#[test]
fn Corners__ADxfBlockWithoutAnEndEndsWithItsSection() {
    let block = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nb\n10\n0\n20\n0\n0\nENDSEC\n";
    let square = [[0., 0., 1., 0.], [1., 0., 1., 1.], [1., 1., 0., 0.]];
    let e = reads("a.dxf", block.to_string() + &dxf(&square, ""), "import(\"FILE\");");
    assert_near!(e.bodies[0].section.as_ref().unwrap().area(), 0.5, 1e-9);
}

// -- how fine a curve is --

#[test]
fn Corners__SettingsThatSayNothingUseTheDefault() {
    let points = |code: &str| eval_src(code).bodies[0].section.as_ref().unwrap().num_vert();
    assert_eq!(points("circle(3, $fe=1/0);"), points("circle(3, $fn=1/0);"));
    assert_eq!(points("circle(3, $fe=100);"), 5);
}
#[test]
fn Corners__ATwistedExtrusionTakesItsSlicesFromTheSettings() {
    let faces = |code: &str| eval_src(code).bodies[0].solid().num_tri();
    assert!(faces("linear_extrude(5,twist=90,scale=2,$fn=16) square(3);") > faces("linear_extrude(5,twist=90,scale=2,$fn=8) square(3);"));
    assert!(faces("linear_extrude(5,twist=90,$fs=0.1) square(3);") > faces("linear_extrude(5,twist=90,$fs=1) square(3);"));
    assert!(faces("linear_extrude(5,twist=90,$fa=90) circle(3,$fn=8);") > 0);
    // What is too small to see has no solid.
    let tiny = eval_src("linear_extrude(5,twist=90,scale=2) square(0.0000001); linear_extrude(5,twist=90) circle(1e-9);");
    assert!(volume(&tiny) < 1e-12);
}

// -- more shapes --

#[test]
fn Corners__ANumberOfResultsThatNoMemoryHolds() {
    let e = eval_src("x = rands(0,1,1e300); echo(x);");
    assert!(e.messages()[0].contains("ERROR: rands() cannot create 1e+300 results"));
    assert_eq!(e.last_message(), "ECHO: undef");
}
#[test]
fn Corners__PointsTooFarAwayMakeNoSolid() {
    let far = "polyhedron([[0,0,0],[1e200,0,0],[0,1e200,0],[0,0,1e200]],[[0,2,1],[0,1,3],[1,2,3]]);";
    let e = eval_src(far);
    assert!(e.said("polyhedron: NotManifold; geometry discarded"), "{:?}", e.messages());
    let e = eval_src(&format!("echo(render(){{{far}}}.dim);"));
    assert!(e.said("render(): NotManifold; nothing to measure"), "{:?}", e.messages());
}
#[test]
fn Corners__ABlankInATextTakesNoShape() {
    let e = eval_src("text(\"a b\");");
    assert!(!is_empty(&e));
}
#[test]
fn Corners__AnOffsetWithoutANumberLeavesNoSolid() {
    assert!(is_empty(&eval_src("offset(delta=1/0) cube(3);")));
}
#[test]
fn Corners__AUnionOfShapesOnlyLaterKnownToBeEmpty() {
    let e = eval_src(
        "union(){ intersection(){cube(1); translate([0.5,0,0]) cube();} intersection(){cube(1); translate([9,0,0]) cube();} }
        union(){ intersection(){cube(1); translate([9,0,0]) cube();} intersection(){cube(1); translate([9,0,0]) cube();} }",
    );
    assert_near!(volume(&e), 0.5, 1e-9);
}
#[test]
fn Corners__WarningsOnTheLineOfTheCallNameItOnce() {
    let e = eval_src("module m(){hull(){cube(); square();}} m();");
    let all = e.messages();
    assert_eq!(all[0], "WARNING: Mixing 2D and 3D objects is not supported in file <string>, line 1");
}

// -- export --

/// What the export says, and the file.
fn exported(name: &str, code: &str, options: &ExportOptions) -> Result<(Vec<String>, String), String> {
    let e = eval_src(code);
    let path = temp_path(name);
    let r = export_model(&path, &e.bodies, &ExportOptions { csg_tree: Some(&e.tree), ..options.clone() });
    let text = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    r.map(|warnings| (warnings, text))
}
#[test]
fn Corners__ACsgFileOfOddShapes() {
    let csg = |code: &str| exported("a.csg", code, &Default::default()).unwrap().1;
    assert_eq!(csg("cube(1); polyhedron([],[]);").matches("polyhedron").count(), 0);
    assert_eq!(csg("cube(1); square([0,1]);").matches("square").count(), 0);
    assert_eq!(csg("color() cube();"), "cube(size = [1, 1, 1], center = false);\n");
    let open = "polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[2,1,0],[1,3,0],[2,3,1]]);";
    assert_eq!(csg(open).matches("polyhedron(").count(), 1);
}
#[test]
fn Corners__AFileHasOnlyTheDimensionOfTheFirstShape() {
    let (warnings, _) = exported("a.stl", "cube(); square(); translate([3,0]) square(2);", &Default::default()).unwrap();
    assert_eq!(warnings[0], "Mixing 2D and 3D objects is not supported");
    assert_eq!(warnings[1..], ["Ignoring 2D child object for 3D operation"; 2]);
}
#[test]
fn Corners__ASheetOfNoThicknessIsNotExported() {
    let refused = |name| exported(name, "cube([1,1,1e-9]); translate([3,0,0]) cube(0);", &Default::default()).unwrap_err();
    assert_eq!(refused("a.3mf"), "No geometry to export");
    assert_eq!(refused("a.obj"), "No geometry to export");
}
#[test]
fn Corners__SliversStayWhenAskedTo() {
    let keep = ExportOptions { strip_slivers: false, ascii_stl: true, ..Default::default() };
    let (warnings, text) = exported("a.stl", "cube(1);", &keep).unwrap();
    assert_eq!((warnings.len(), text.matches("facet normal").count()), (0, 12));
}
#[test]
fn Corners__AFaceThatCrossesItselfAtItsOwnPoints() {
    for (points, faces) in [
        (
            "[[3,3],[5,5],[1,0],[4,3],[2,5],[3,0],[3,4]]",
            ["[[6, 0, 1], [2, 3, 4], [4, 5, 6], [4, 6, 1], [1, 2, 4]]", "[[1, 0, 6], [4, 3, 2], [6, 5, 4], [1, 6, 4], [4, 2, 1]]"],
        ),
        (
            "[[6,0],[4,5],[2,3],[3,2],[2,5],[1,2],[6,0],[0,4],[5,1],[4,0]]",
            ["[[7, 8, 0], [1, 2, 3], [3, 4, 5], [5, 0, 6], [7, 0, 1], [6, 7, 1], [1, 3, 5], [1, 5, 6]]", "[[0, 8, 7], [3, 2, 1], [5, 4, 3], [6, 0, 5], [1, 0, 7], [1, 7, 6], [6, 5, 3], [6, 3, 1]]"],
        ),
    ] {
        let face = |order: &str| {
            let code = format!(
                "p = {points}; n = len(p); r = render() {{ polyhedron([for (q = p) [q.x, q.y, 0]], [[for (i = [0:n-1]) {order}]]); }}; echo(r.faces);"
            );
            says(&code).pop().unwrap()
        };
        assert_eq!([face("i"), face("n-1-i")], faces.map(|f| format!("ECHO: {f}")));
    }
}
#[test]
fn Corners__ASliverBesideATriangleOfNoVertex() {
    let vert_properties = vec![0., 0., 0., 1., 0., 0., 0., 1., 0., 0.5, 0., 0.];
    let tri_verts = vec![0, 1, 2, 0, 3, 1, 2, 99, 0];
    let mesh = MeshGL { num_prop: 3, vert_properties, tri_verts, ..Default::default() };
    let (mesh, report) = openscad_rs_evaluator::mesh_check::strip_slivers(&mesh);
    assert_eq!((report.removed, mesh.tri_verts), (1, vec![2, 99, 0, 0, 3, 2, 3, 1, 2]));
}
#[test]
fn Corners__AShapeThatIsAlmostCoveredLeavesNoSliver() {
    // All that is left of the red one is a skin of half a millionth.
    let code = "color(\"red\") cube(10); color(\"blue\") translate([5e-7, 0, 0]) cube(10);";
    let (_, text) = exported("a.off", code, &Default::default()).unwrap();
    assert_eq!(text.lines().nth(1), Some("8 12 0"), "{text}");
}
#[test]
fn Corners__AFileThatCannotBeWritten() {
    for ext in ["3mf", "obj", "x3d"] {
        let r = export_model(&format!("/no/such/directory/a.{ext}"), &bodies_of("cube();"), &Default::default());
        assert!(r.is_err());
    }
}
#[test]
fn Corners__NothingToDrawFlat() {
    let path = temp_path("a.svg");
    let refused = |code: &str| write_svg(&path, &bodies_of(code), &Default::default()).unwrap_err();
    assert_eq!(refused("cube(0);"), "No geometry to export");
    assert_eq!(refused("cube(1);"), "Current top level object is not a 2D object.");
}
#[test]
fn Corners__APdfOfEverySize() {
    let pdf = |paper, fill, stroke| {
        let pdf = ExportPdfOptions { paper, fill, stroke, orientation: Orientation::Portrait, ..Default::default() };
        let options = ExportOptions { pdf, ..Default::default() };
        exported("a.pdf", "square(1); offset(1) square(0); translate([3,3]) square(1);", &options).unwrap().1
    };
    for (paper, size) in [
        (Paper::A6, "298 420"), (Paper::A5, "420 595"), (Paper::A4, "595 842"), (Paper::A3, "842 1190"),
        (Paper::Letter, "612 792"), (Paper::Legal, "612 1008"), (Paper::Tabloid, "792 1224"),
    ] {
        assert!(pdf(paper, true, true).contains(size), "{size}");
    }
    assert_ne!(pdf(Paper::A4, false, false), pdf(Paper::A4, false, true));
}
#[test]
fn Corners__AnOpenSurfaceBesideSolidsAndNothing() {
    let open = "polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,1,2],[0,3,1],[1,3,2]]);";
    let code = format!("{open} translate([3,0,0]) cube(); cube(0); square(3);");
    let (warnings, text) = exported("a.obj", &code, &Default::default()).unwrap();
    assert!(warnings.iter().any(|w| w.starts_with("part 1 is not a closed solid")), "{warnings:?}");
    assert_eq!(text.lines().filter(|l| l.starts_with("f ")).count(), 3 + 12);
}
#[test]
fn Corners__ACutPartOfOneColourHasThatColour() {
    let red = "color(\"red\") cube(3); color(\"red\") translate([1,1,1]) cube(3);";
    let (objects, _) = split_bodies_for_export(&bodies_of(&format!("difference(){{{red}}}")), false, true).unwrap();
    assert_eq!((objects.len(), objects[0].color, objects[0].tri_colors.len()), (1, [1.0, 0.0, 0.0, 1.0], 0));

    let code = format!("export_as(\"a\") {{ difference(){{{red}}} color(\"red\") translate([9,0,0]) cube(); }}");
    let (objects, _) = split_bodies_for_export(&bodies_of(&code), false, true).unwrap();
    assert_eq!((objects.len(), objects[0].color, &*objects[0].name), (1, [1.0, 0.0, 0.0, 1.0], "a"));
}

/// Each script, what C++ says, and the volume of its STL file.
#[test]
fn Corners__OddShapesComeOutAsInCpp() {
    let mut lines = include_str!("odd_shapes.txt").lines().peekable();
    while let Some(code) = lines.next() {
        let mut want = vec![];
        while !want.last().is_some_and(|l: &&str| l.starts_with("volume ") || *l == "nothing") {
            want.push(lines.next().unwrap());
        }
        let (e, r) = try_eval_src(code, EvalOptions::default());
        let mut said = e.messages();
        said.extend(r.err().map(|e| e.to_string()));
        let said: Vec<_> = said.iter().map(|m| m.split(" in file ").next().unwrap()).collect();
        let volume = want.pop().unwrap();
        assert_eq!(said, want, "{code}");
        let path = temp_path("odd.stl");
        match export_model(&path, &e.bodies, &ExportOptions::default()) {
            Ok(_) => {
                let got = crate::test_export::stl_volume(&path);
                std::fs::remove_file(&path).unwrap();
                let want: f64 = volume.strip_prefix("volume ").expect(code).parse().unwrap();
                assert!((got - want).abs() < 2e-3, "{got} {want} {code}");
            }
            Err(_) => assert_eq!(volume, "nothing", "{code}"),
        }
    }
}
#[test]
fn Corners__AToleranceOfZeroSimplifiesNothing() {
    let e = eval_src("simplify(tolerance=0) sphere(1, $fn=50); simplify(tolerance=0) circle(1, $fn=50);");
    assert_eq!(e.bodies[1].section.as_ref().unwrap().polygons()[0].len(), 50);
    let triangles = |e: &Evaluated| e.bodies[0].body.as_ref().unwrap().num_tri();
    assert_eq!(triangles(&e), triangles(&eval_src("sphere(1, $fn=50);")));
}
#[test]
fn Corners__AnOpenSurfaceIsWrittenToCsgAsItIs() {
    let open = "polyhedron([[3,0,1],[3,0,2],[2,1,1]],[[0,1,2],[1,2,0],[2,0,1]]);";
    let text = crate::test_export_csg::csg(&format!("polyhedron([[0,0,0]],[]); mesh_repair(tolerance=3) {open} cube(1);"));
    assert_eq!(text.matches("polyhedron(").count(), 1, "{text}");
    assert!(text.contains("points = [[3, 0, 1], [3, 0, 2], [2, 1, 1]]"), "{text}");
}
#[test]
fn Corners__AnEmptySurfaceIsNoOpenPart() {
    let mut bodies = bodies_of("polyhedron([[0,0,0],[1,0,0],[0,1,0]],[[0,1,2]]); cube(1);");
    bodies[0].raw_mesh = Some(Default::default());
    let path = temp_path("empty.stl");
    assert!(export_model(&path, &bodies, &ExportOptions::default()).unwrap().is_empty());
    assert!((crate::test_export::stl_volume(&path) - 1.0).abs() < 1e-6);
    std::fs::remove_file(&path).unwrap();
}
#[test]
fn Corners__ALibraryReadsItsOwnSpecialVariable() {
    let lib = [("lib.scad", "$q=7; function f()=$q; module m() echo($q);")];
    assert_eq!(said(&lib, "L=import(\"lib.scad\"); echo(L.f()); L.m();"), ["ECHO: 7", "ECHO: 7"]);
}

// -- the cache --

#[test]
fn Corners__AUnionCutTwiceKeepsItsColoursFromTheCache() {
    let both = "union(){ color(\"red\") cube(3); color(\"blue\") translate([1,0,0]) cube(4); \
                intersection(){ cube(1); translate([5,0,0]) cube(1); } }";
    let code = format!("{both} translate([9,0,0]) difference(){{ {both} translate([-1,-1,-1]) cube(2); }}");
    let cache = Arc::new(ManifoldCache::new(0));
    let colours = |cache: Option<&Arc<ManifoldCache>>| {
        let mut e = prepare(&code, EvalOptions { cache: cache.cloned(), ..Default::default() });
        e.ev.keep_minuend_color = true;
        e.bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
        let mut all: Vec<_> = e.bodies[1].tri_colors.clone().unwrap().iter().map(|c| c.map(f32::to_bits)).collect();
        all.sort();
        (all, volume(&e))
    };
    let plain = colours(None);
    assert_eq!(colours(Some(&cache)), plain);
    assert_eq!(colours(Some(&cache)), plain);
}

#[test]
fn Corners__TheCacheForgetsWhatIsNotUsed() {
    let cache = Arc::new(ManifoldCache::new(1));
    cache.touch("never kept");
    let made = |code: &str| eval_src_with_cache(code, &cache).ev.generated_node_count;
    assert_eq!(made("cube(1);"), 1);
    assert_eq!(made("cube(1);"), 0);
    made("sphere(1);");
    made("sphere(1);");
    assert_eq!(made("cube(1);"), 1);
}
#[test]
fn Corners__EveryKindOfValueIsInTheKey() {
    use openscad_rs_evaluator::manifold_cache::cache_key;
    let key = |v: Value| {
        let mut n = CsgNode::new(CsgParams::from([("p", v)]), vec![]);
        n.kind = "x";
        cache_key(&Rc::new(n)).unwrap().text.clone()
    };
    assert_ne!(key(range(0.0, 1.0, 5.0)), key(range(0.0, 1.0, 6.0)));
    let object = |k: &str, v: f64| Value::object(vec![(k.into(), num(v))]);
    assert_eq!(key(object("a", 1.0)), key(object("a", 1.0)));
    assert_ne!(key(object("a", 1.0)), key(object("b", 1.0)));
    assert_ne!(key(object("a", 1.0)), key(object("a", 2.0)));
}
#[test]
fn Corners__ACutShapeUsedTwiceKeepsItsColours() {
    let cut = "difference(){ union(){ color(\"red\") cube(3); color(\"blue\") translate([1,0,0]) cube(3); } \
               translate([-1,-1,-1]) color(\"lime\") cube(2); }";
    let part = "union(){ color(\"red\") cube(1); translate([0.5,0,0]) cube(1); }";
    let code = format!("{cut} translate([9,0,0]) {cut} {part} translate([0,9,0]) {part} offset(1) square(2);");
    let colours = |e: &Evaluated| {
        let count = |b: &ColoredBody| {
            let mut all: Vec<_> = b.tri_colors.clone().unwrap_or_default().iter().map(|c| c.map(f32::to_bits)).collect();
            all.sort();
            all
        };
        e.bodies.iter().map(count).collect::<Vec<_>>()
    };
    let plain = eval_src(&code);
    let cache = Arc::new(ManifoldCache::new(0));
    for _ in 0..2 {
        let cached = eval_src_with_cache(&code, &cache);
        assert_eq!(colours(&cached), colours(&plain));
        assert_near!(volume(&cached), volume(&plain), 1e-9);
    }
}

// -- the debugger --

mod debugger {
    use super::*;
    use openscad_rs_evaluator::debug_hooks::*;
    use openscad_rs_evaluator::host::{Data, StopHandle};

    /// Runs `code` and calls `look` at each stop.
    fn stops(code: &str, look: impl Fn(&DebugStop) + 'static) -> Vec<String> {
        let debug = move |s: &DebugStop| {
            look(s);
            DebugAction::default()
        };
        let hooks = DebugHooks { debug: Some(Rc::new(debug)), ..Default::default() };
        let mut e = prepare(code, EvalOptions { hooks, ..Default::default() });
        e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
        e.messages()
    }
    #[test]
    fn Corners__AStopShowsTheInnerOfTwoVariablesWithOneName() {
        let seen = Rc::new(RefCell::new(vec![]));
        let to = seen.clone();
        stops("function f(x) = let(x=2)\necho(\"in\") x;\necho(f(1));", move |s| {
            if s.line == 2 {
                to.borrow_mut().push((s.frames)()[0].locals["x"].as_num());
            }
        });
        assert_eq!(seen.take(), [Some(2.0)]);
    }
    #[test]
    fn Corners__AStopInAParametersDefaultHasFrames() {
        let count = Rc::new(Cell::new(0));
        let to = count.clone();
        let said = stops("function f(b, a=echo(\"in\") 1) = a;\necho(f(3));", move |s| {
            assert!(!(s.frames)().is_empty());
            to.set(to.get() + 1);
        });
        assert_eq!(said, ["ECHO: \"in\"", "ECHO: 1"]);
        assert!(count.get() >= 2);
    }
    #[test]
    fn Corners__AnErrorStopCanDrawWhatIsThere() {
        let count = Rc::new(Cell::new(0));
        let to = count.clone();
        let at_error = move |stop: &ErrorStop| {
            StopHandle::at_error(stop, |h| {
                let Data::List(bodies) = h.generate_partial().unwrap() else { panic!("a list") };
                to.set(bodies.len());
            })
        };
        let hooks = DebugHooks { error_break: Some(Rc::new(at_error)), ..Default::default() };
        let (_, r) = try_eval_src("cube(1); assert(false);", EvalOptions { hooks, ..Default::default() });
        assert!(r.is_err());
        assert_eq!(count.get(), 1);
    }
    #[test]
    fn Corners__AStopKnowsTheChildrenOfACall() {
        let seen = Rc::new(RefCell::new(vec![]));
        let to = seen.clone();
        stops("module m() { children(); }\nm()\ncube(1);", move |s| {
            StopHandle::at_stop(s, |h| {
                if let Data::List(l) = h.children_positions().unwrap() {
                    to.borrow_mut().extend(l.iter().map(|p| match p {
                        Data::Tuple(p) => matches!(p[1], Data::Int(3)),
                        _ => false,
                    }));
                }
            });
        });
        assert_eq!(seen.take(), [true, true]); // at m(), and in it at children()
    }
}

// -- small ones --

#[test]
fn Corners__CoverageOfEmptyBranchesAndOfAFileReadTwice() {
    let options = || EvalOptions { coverage: true, ..Default::default() };
    let mut e = prepare("if (true) {} else { cube(); }", options());
    e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), false).unwrap();
    let spans = e.ev.coverage_result.take().unwrap().spans;
    assert_eq!(spans.iter().map(|s| (s.arm, s.hits)).collect::<Vec<_>>(), [(false, 1), (true, 0)]);

    let dir = Dir::new();
    dir.write("a.scad", "function f() = 1;\n");
    let main = dir.write("main.scad", "use <a.scad>\ninclude <a.scad>\necho(f());\n");
    let ast = openscad_rs_parser::get_ast_from_file(&main, false, true).unwrap();
    let mut run = crate::test_use::FileRun::new(&ast, &main, options());
    run.run(false);
    let spans = run.ev.coverage_result.take().unwrap().spans;
    let bodies: Vec<u32> = spans.iter().filter(|s| s.position.origin.ends_with("a.scad")).map(|s| s.hits).collect();
    assert_eq!(bodies, [1]);
}
#[test]
fn Corners__WithoutAMainFilePathsStayWhole() {
    set_document_root("/tmp/main.scad");
    set_document_root("");
    assert_eq!(relative_to("/tmp/a.scad", &document_root()), "/tmp/a.scad");
}
#[test]
fn Corners__FontWidthsAreThoseOfFontconfig() {
    use openscad_rs_evaluator::font_match::{fontconfig_width, parse_font_spec};
    let all: Vec<f64> = (0..=10).map(fontconfig_width).collect();
    assert_eq!(all, [100.0, 50.0, 63.0, 75.0, 87.0, 100.0, 113.0, 125.0, 150.0, 200.0, 100.0]);
    // A number below 0 is read too.
    assert_ne!(format!("{:?}", parse_font_spec("x:slant=-5")), format!("{:?}", parse_font_spec("x:slant=5")));
}
#[test]
fn Corners__ACameraThatIsNotSetLooksAtTheOrigin() {
    let pov = ExportOptions { pov_camera: Some(ExportPovCamera::default()), ..Default::default() };
    let with = exported("a.pov", "cube();", &pov).unwrap().1;
    assert_ne!(with, exported("a.pov", "cube();", &Default::default()).unwrap().1);
}

#[test]
fn Corners__CopyingBetweenLevelsThatShareNothing() {
    let mut storage = ScopeTrailStorage::new();
    let (src, other) = (storage.open_level(0), storage.open_level(0));
    let dst = storage.open_level(other);
    let _ = storage.set("a", 1, src);
    let _ = storage.set("b", 2, other);
    let _ = storage.set("hidden", 3, src);
    let _ = storage.copy_visible(src, dst, |n| n != "hidden", |v, _| *v);
    let seen = |name: &str| storage.lookup(name, dst).copied();
    assert_eq!((seen("a"), seen("b"), seen("hidden")), (Some(1), Some(2), None));
}
#[test]
fn Corners__AFunctionOfAnotherRunCannotBeCalled() {
    let mut a = prepare("", EvalOptions::default());
    let f = a.ev.eval_expr(&expr_src("function(x) x + 1"), &a.ctx).unwrap();
    let mut b = prepare("", EvalOptions::default());
    b.ctx.let_.set("f", f);
    let text = b.ev.eval_expr(&expr_src("f(1)"), &b.ctx).err().expect("an error").to_string();
    assert!(text.contains("internal error: this code could not be compiled"), "{text}");
}
#[test]
fn Corners__SolidsShareTheirParts() {
    let cube = |x: f64| {
        let e = eval_src(&format!("translate([{x},0,0]) cube(2);"));
        e.bodies[0].solid().clone()
    };
    let (a, b, c) = (cube(0.0), cube(1.0), cube(5.0));
    // A difference in a union, and one part twice.
    assert_near!(c.plus(&a.clone().minus(&b)).volume(), 12, 1e-9);
    let cut = a.minus(&b);
    assert_near!(cut.clone().plus(&cut).volume(), 4, 1e-9);
}
#[test]
fn Corners__AUnionKnowsIfItIsEmptyOnlyWhenItsPartsDo() {
    use openscad_rs_evaluator::colored_body::{to_renderable_bodies, union_empty_of};
    let known = |known_empty| ColoredBody { known_empty, ..Default::default() };
    assert_eq!(union_empty_of(&[known(Some(true)), known(Some(true))]), Some(true));
    assert_eq!(union_empty_of(&[known(None), known(Some(true))]), None);
    assert_eq!(union_empty_of(&[known(None), known(Some(false))]), Some(false));

    let nothing = ColoredBody { section_id: Some(1), section: Some(Default::default()), ..Default::default() };
    assert!(to_renderable_bodies(&[nothing], 1.0)[0].solid().is_empty());
}
#[test]
fn Corners__ASurfaceWithoutTrianglesIsNothingToExport() {
    let bare = ColoredBody { raw_mesh: Some(Default::default()), ..Default::default() };
    let (objects, open) = split_bodies_for_export(std::slice::from_ref(&bare), true, true).unwrap();
    assert!(objects.is_empty() && open.is_empty());
    let path = temp_path("a.stl");
    assert!(export_model(&path, &[bare], &Default::default()).is_err());
}
#[test]
fn Corners__CoverageOfAModuleLiteral() {
    let options = EvalOptions { coverage: true, ..Default::default() };
    let mut e = prepare("m = module() { if (true) cube(); };\nm();", options);
    e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), false).unwrap();
    assert!(!e.ev.coverage_result.take().unwrap().spans.is_empty());
}
#[test]
fn Corners__AnImageThatIsNoneOrHasNoSize() {
    // A bitmap of 24 bits and two rows of no width.
    let mut flat = b"BM\x36\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\0\0\0\0\x02\0\0\0\x01\0\x18\0".to_vec();
    flat.resize(54, 0);
    let jpeg = |h: u8, w: u8| [&b"\xff\xd8\xff\xc0\0\x0b\x08\0"[..], &[h, 0, w], b"\x01\x01\x11\0\xff\xd9"].concat();
    let gif = |w: u8, h: u8| {
        let frame = [0x2c, 0, 0, 0, 0, w, 0, h, 0, 0, 2, 2, 0x44, 1, 0, 0x3b];
        [&b"GIF89a"[..], &[w, 0, h, 0, 0x80, 0, 0], &[0; 6], &frame].concat()
    };
    assert_eq!(reads("a.gif", gif(1, 1), "surface(\"FILE\");").messages(), [""; 0]); // can be read
    let none = [jpeg(0, 2), jpeg(2, 0), gif(0, 2), gif(2, 0), gif(0, 0), flat, b"GIF89a".to_vec(), b"BM, but no image".to_vec()];
    for bytes in none {
        let e = reads("a.gif", bytes, "surface(\"FILE\");");
        assert!(is_empty(&e));
        assert!(e.last_message().contains("Can't read PNG image"), "{:?}", e.messages());
    }
}
#[test]
fn Corners__AnSvgWithAnEntityThatIsNotWhole() {
    let svg = "<!DOCTYPE svg [<!ENTITY bad><!ENTITY w \"4\">]><svg xmlns=\"http://www.w3.org/2000/svg\">\
               <rect width=\"&w;\" height=\"2\"/></svg>";
    let e = reads("a.svg", svg, "import(\"FILE\", dpi=25.4);");
    assert!(e.last_message().contains("ERROR: Error parsing file"), "{:?}", e.messages()); // as RC1
}
#[test]
fn Corners__ExtrusionsThatTurnOrScaleByNothing() {
    let e = eval_src("rotate_extrude(angle=0) translate([2,0]) square(1);");
    assert_eq!(e.bodies.len(), 0);
    let faces = |code: &str| eval_src(code).bodies[0].solid().num_tri();
    assert!(faces("linear_extrude(5,scale=[1,2],$fn=8) square(3);") > faces("linear_extrude(5,scale=[1,2],$fn=2) square(3);"));
    assert!(volume(&eval_src("linear_extrude(5,scale=[1,2]) circle(1e-9);")) < 1e-12);
}
#[test]
fn Corners__AWarningOfAShapeNamesTheCallItCameFrom() {
    let shape = "minkowski() { cube(); scale(1e200) scale(1e200) cube(); }";
    let e = eval_src(&format!("module m() {shape} m();"));
    assert_eq!(e.last_message(), "WARNING: minkowski: result is not manifold in file <string>, line 1");
    let e = eval_src(&format!("module m() {shape}\nm();"));
    assert!(e.last_message().ends_with("line 1, from <string>, line 2"), "{:?}", e.messages());
}
#[test]
fn Corners__FacesThatUseAnEdgeTwice() {
    let e = eval_src("polyhedron([[0,0,0],[4,0,0],[4,4,0],[0,4,0]],[[0,1,2,0,1,3]]);");
    assert!(e.last_message().contains("mesh is not closed"), "{:?}", e.messages());
}
#[test]
fn Corners__PartsJoinedForExportThatEndUpOneColour() {
    // The blue one is over all of the red of the other.
    let two = "difference() { union() { color(\"red\") cube(1); color(\"blue\") translate([0.5,0,0]) cube(1); } \
               translate([9,9,9]) cube(); }";
    let code = format!("export_as(\"a\") {{ {two} color(\"blue\") translate([-1,-1,-1]) cube(5); }}");
    let (objects, _) = split_bodies_for_export(&bodies_of(&code), false, true).unwrap();
    let blue = [0.0, 0.0, 1.0, 1.0];
    assert_eq!(objects.iter().map(|o| (o.color, o.tri_colors.len())).collect::<Vec<_>>(), [(blue, 0)]);

    // Two loose pieces of one body, each of its own colour.
    let two = "difference() { union() { color(\"red\") cube(1); color(\"blue\") translate([3,0,0]) cube(1); } \
               translate([9,9,9]) cube(); }";
    let (objects, _) = split_bodies_for_export(&bodies_of(two), true, true).unwrap();
    let mut colours: Vec<_> = objects.iter().map(|o| (o.color, o.tri_colors.len())).collect();
    colours.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(colours, [(blue, 0), ([1.0, 0.0, 0.0, 1.0], 0)]);
}
#[test]
fn Corners__ACsgFileOfWhatComesFromTheCache() {
    let codes = [
        "translate([1,0,0]) roof() square(4);",
        "union() { mesh_repair() polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,1,2],[0,3,1]]); cube(); }",
        "offset(1) square(3); translate([9,0,0]) offset(1) square(3); offset(1) cube(3);",
        "hull() { fill() square(3); translate([5,5]) fill() square(1); }",
        "polyhedron([[0,0,0],[1,0,0]],[]); cube(1);",
    ];
    let cache = Arc::new(ManifoldCache::new(0));
    let text = |e: &Evaluated| {
        let path = temp_path("a.csg");
        export_model(&path, &e.bodies, &ExportOptions { csg_tree: Some(&e.tree), ..Default::default() }).unwrap();
        std::fs::read_to_string(&path).unwrap()
    };
    for code in codes {
        let plain = text(&eval_src(code));
        for _ in 0..2 {
            assert_eq!(text(&eval_src_with_cache(code, &cache)), plain, "{code}");
        }
    }
}
#[test]
fn Corners__SimplifyLeavesAnOpenSurfaceAsItIs() {
    let e = eval_src("simplify(0.1) polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,1,2],[0,3,1],[1,3,2]]);");
    assert_eq!(e.bodies[0].raw_mesh.as_ref().unwrap().tri_verts.len(), 9);
}

/// `n` tetrahedra; `join` makes the first vertex of each one the same.
fn tetrahedra(n: i32, join: bool) -> manifold_rust::impl_mesh::ManifoldImpl {
    use manifold_rust::{impl_mesh::ManifoldImpl, linalg::Mat3x4};
    let one = ManifoldImpl::tetrahedron(&Mat3x4::identity());
    let mut all = one.clone();
    for i in 1..n {
        all.vert_pos.extend(&one.vert_pos);
        all.halfedge.extend(one.halfedge.iter().map(|e| {
            let vert = |v: i32| if join && v == 0 { 0 } else { v + 4 * i };
            let mut e = *e;
            (e.start_vert, e.end_vert) = (vert(e.start_vert), vert(e.end_vert));
            e.paired_halfedge += 12 * i;
            e
        }));
    }
    all
}

// Few run on one core and many on all.
#[test]
fn Corners__SolidsThatShareAVertexAreTakenApart() {
    for n in [2, 4000] {
        assert!(tetrahedra(n, false).is_2_manifold());
        let mut mesh = tetrahedra(n, true);
        assert!(mesh.is_manifold() && !mesh.is_2_manifold());
        let before = mesh.vert_pos.len();
        manifold_rust::edge_op::cleanup_topology(&mut mesh);
        assert!(mesh.is_2_manifold());
        assert_eq!(mesh.vert_pos.len(), before + n as usize - 1);
        // One edge that does not lead back to its partner.
        mesh.halfedge[5].paired_halfedge = 0;
        assert!(!mesh.is_manifold() && !mesh.is_2_manifold());
    }
}

#[test]
fn Corners__AreasThatAreNotNumbersDoNotStopTheSort() {
    // Squared, these coordinates overflow, and the area of some of the triangles is NaN.
    eval_src(
        "p=[[0,2],[1,3],[2,4],[2,3],[1,4],[1,0],[2,0]]; n=len(p);
         polyhedron(pow(2,900)*[for(z=[0,20]) for(q=p) [q.x,q.y,z]],
             [[for(i=[0:n-1]) i], [for(i=[n-1:-1:0]) n+i], for(i=[0:n-1]) [i,n+i,n+(i+1)%n,(i+1)%n]]);",
    );
}
