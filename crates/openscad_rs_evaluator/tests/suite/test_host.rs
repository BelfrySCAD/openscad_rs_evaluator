//! `host`: what the Python and the WebAssembly bindings are made of. Their own tests need an
//! interpreter; these do not.

use crate::common::*;
use openscad_rs_evaluator::debug_hooks::*;
use openscad_rs_evaluator::host::{self, Data, Geometry, HostError, Key, RunOptions, StopHandle};
use openscad_rs_parser::serialization::ast_list_to_json;
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicUsize, Ordering};

/// `d` as JSON, with a tag where JSON has no such kind.
fn to_json(d: &Data) -> Json {
    let map = |items: &[(Key, Data)]| Json::Object(items.iter().map(|(k, v)| (k.to_string(), to_json(v))).collect());
    match d {
        Data::Null => Json::Null,
        Data::Bool(b) => json!(b),
        Data::Int(i) => json!(i),
        Data::Num(n) => json!(n),
        Data::Str(s) => json!(s.as_str()),
        Data::List(l) | Data::Tuple(l) => l.iter().map(to_json).collect(),
        Data::Dict(items) => map(items),
        Data::ById(items) => items.iter().map(|(_, v)| to_json(v)).collect(),
        Data::Set(names) => names.iter().map(|n| json!(n.as_str())).collect(),
        Data::Object(items) => json!({ "object": map(items) }),
        Data::Text(t) => json!({ "text": t }),
        Data::Elided(n) => json!({ "elided": n }),
        Data::Position(p) => json!([p.line, p.column]),
        Data::F32(v, width) => json!({ "width": width, "f32": v }),
        Data::U32(v, width) => json!({ "width": width, "u32": v }),
        Data::F64(v) => json!(v),
    }
}
fn dict(items: Vec<(&'static str, Data)>) -> Data {
    Data::Dict(items.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn nums(v: &[f64]) -> Data {
    Data::List(v.iter().map(|n| Data::Num(*n)).collect())
}
/// A new name each time: the parser keeps a file by path, size and time, and on Windows two
/// scripts written in turn can have the same time.
fn script(code: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = temp_path(&format!("script{}.scad", NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, code).unwrap();
    path
}
/// The result, what is left for export, and what the script said.
fn run(code: &str, options: RunOptions) -> (Json, Geometry, Vec<String>) {
    let (path, (log, echo)) = (script(code), new_log());
    let r = host::evaluate(&path, options, echo);
    std::fs::remove_file(&path).unwrap();
    let (result, geometry) = r.unwrap_or_else(|e| panic!("{e:?}"));
    (to_json(&result), geometry, log.take())
}
fn failure(code: &str, options: RunOptions) -> HostError {
    let path = script(code);
    let r = host::evaluate(&path, options, new_log().1);
    std::fs::remove_file(&path).unwrap();
    r.err().expect("an error")
}
fn message<T>(r: Result<T, HostError>) -> String {
    r.err().expect("an error").message().into()
}

#[test]
fn Host__ValuesGoInAndComeOut() {
    let given = dict(vec![
        ("$b", true.into()),
        ("$i", 3usize.into()),
        ("$n", 2.5.into()),
        ("$s", "hi".into()),
        ("$l", Data::Tuple(vec![1.0.into(), Data::F64(vec![2.0, 3.0])])),
        ("$u", Data::Null),
    ]);
    let vars = host::to_vars(&given);
    assert_eq!(vars.len(), 6);
    let out: Vec<Json> =
        ["$b", "$i", "$n", "$s", "$l", "$u"].map(|k| to_json(&host::from_value(&vars[k]).unwrap())).into();
    assert_eq!(json!(out), json!([true, 3.0, 2.5, "hi", [1.0, [2.0, 3.0]], null]));
    assert!(host::to_vars(&Data::Null).is_empty());

    let mut ev = Evaluator::default();
    let mut shown = |code| to_json(&host::from_value(&ev_expr(code, &mut ev)).unwrap());
    assert_eq!(shown("object(a = 1, b = [2])"), json!({"object": {"a": 1.0, "b": [2.0]}}));
    assert_eq!(shown("[0:2:6]"), json!({"text": "[0 : 2 : 6]"}));
    assert_eq!(shown("function (x) x + 1"), json!({"text": "function(x) (x + 1)"}));
}

#[test]
fn Host__EvaluateGivesMeshesNodesAndVariables() {
    let viewport = host::to_vars(&dict(vec![("$t", 0.5.into())]));
    let (r, geometry, said) =
        run("$fn = 8;\ncolor(\"red\") cube([1, 2, 3]);\n%square(4);\necho($t);\n", RunOptions { viewport, ..Default::default() });
    assert_eq!(said, ["ECHO: 0.5"]);
    assert_eq!((geometry.len(), geometry.is_empty()), (2, false));
    let cube = &r["bodies"][0];
    assert_eq!(cube["color"], json!([1.0, 0.0, 0.0, 1.0]));
    assert_eq!((&cube["role"], &cube["flat_preview"]), (&json!("normal"), &json!(false)));
    assert_eq!(cube["tri_verts"]["u32"].as_array().unwrap().len(), 36);
    assert_eq!(cube["vert_properties"]["width"], cube["num_prop"]);
    let square = &r["bodies"][1];
    assert_eq!((&square["role"], &square["flat_preview"]), (&json!("background"), &json!(true)));
    // Which line each mesh came from.
    let lines: Vec<&Json> = r["id_to_node"].as_array().unwrap().iter().map(|n| &n["position"][0]).collect();
    assert!(lines.contains(&&json!(2)) && lines.contains(&&json!(3)), "{lines:?}");
    // The tree is one list; a child names its parent.
    let kinds: Vec<(&str, &Json)> =
        r["csg_tree"].as_array().unwrap().iter().map(|n| (n["kind"].as_str().unwrap(), &n["parent"])).collect();
    assert_eq!(kinds[0], ("color", &Json::Null));
    assert_eq!(kinds[1], ("cube", &json!(0)));
    assert_eq!(r["csg_tree"][1]["params"]["size"], json!([1.0, 2.0, 3.0]));
    assert_eq!((&r["dyn"]["$fn"], &r["dyn"]["$t"]), (&json!(8.0), &json!(0.5)));
    assert_eq!(r["dyn_explicit"], json!(["$fn"]));
    assert_eq!((&r["profile_result"], &r["coverage_result"]), (&Json::Null, &Json::Null));
}

#[test]
fn Host__EvaluateNamesTheCallsThatLedToAMesh() {
    let (r, ..) = run("module a() cube(1);\nmodule b() a();\nb();\n", RunOptions::default());
    let calls = &r["id_to_node"][0]["call_sites"];
    // The innermost first: a() on line 2, then b() on line 3. Both are modules.
    let short: Vec<_> = calls.as_array().unwrap().iter().map(|c| (c[0][0].as_i64().unwrap(), &c[1])).collect();
    assert_eq!(short, [(2, &json!(true)), (3, &json!(true))]);
}

#[test]
fn Host__EvaluateShowsEveryRole() {
    let role = |code| run(code, RunOptions::default()).0["bodies"][0]["role"].clone();
    assert_eq!(role("!cube(1);"), "show_only");
    assert_eq!(role("%cube(1);"), "background");
    let (r, ..) = run("difference() { cube(3); #cube(1); }", RunOptions::default());
    let roles: Vec<&str> = r["bodies"].as_array().unwrap().iter().map(|b| b["role"].as_str().unwrap()).collect();
    assert!(roles.iter().any(|r| r.starts_with("highlight")), "{roles:?}");
}

#[test]
fn Host__EvaluateOptions() {
    // resolve_only: the script runs, but nothing is drawn.
    let (r, geometry, said) = run("cube(1); echo(1);", RunOptions { resolve_only: true, ..Default::default() });
    assert_eq!((&r["bodies"], &r["csg_tree"]), (&json!([]), &json!([])));
    assert!(geometry.is_empty());
    assert_eq!(said, ["ECHO: 1"]);

    // A long list in the tree is only its length.
    let code = "polygon([[0,0],[1,0],[1,1],[0,1]]);";
    let (r, ..) = run(code, RunOptions { longest_param: Some(3), ..Default::default() });
    assert_eq!(r["csg_tree"][0]["params"]["pts"], json!({"elided": 4}));

    // A flat shape has a thickness for the screen only; for a file it is flat.
    let (r, geometry, _) = run("square(2);", RunOptions { flat_preview_height: Some(7.0), ..Default::default() });
    let heights = r["bodies"][0]["vert_properties"]["f32"].as_array().unwrap().iter().skip(2).step_by(3);
    let top = heights.map(|z| z.as_f64().unwrap()).fold(f64::MIN, f64::max);
    assert!((top - 7.0).abs() < 1e-6 || (top - 3.5).abs() < 1e-6, "{top}");
    let file = temp_path("flat.svg");
    geometry.export(&file, &Data::Null).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(message(geometry.export(&temp_path("flat.stl"), &Data::Null)), "Current top level object is not a 3D object.");

    assert!(matches!(failure("cube(1,);", RunOptions { strict_commas: true, ..Default::default() }), HostError::Syntax(_)));
    assert_eq!(run("cube(1,);", RunOptions::default()).1.len(), 1);

    let stop = || Err(EvalError::new("that is enough"));
    let options = RunOptions { checkpoint: Some(Rc::new(stop)), ..Default::default() };
    assert_eq!(failure("cube(1);", options).message(), "that is enough");
}

#[test]
fn Host__EvaluateProfilesAndCovers() {
    let code = "function f(x) = x > 0 ? 1 : 2;\nmodule m() cube(f(1));\nm();\nm();\n";
    let (r, ..) = run(code, RunOptions { profile: true, coverage: true, ..Default::default() });
    let p = &r["profile_result"];
    let sites = p["call_sites"].as_array().unwrap();
    let f = sites.iter().find(|s| s["name"] == "f").unwrap();
    assert_eq!((&f["kind"], &f["call_count"], &f["call_line"], &f["decl_line"]), (&json!("function"), &json!(2), &json!(2), &json!(1)));
    let paths = p["paths"].as_array().unwrap();
    let root = paths.iter().position(|n| n["parent"] == -1).unwrap();
    assert!(!paths[root]["children"].as_array().unwrap().is_empty());
    assert!(p["total_time"].as_f64().unwrap() >= p["resolve_time"].as_f64().unwrap());

    let c = &r["coverage_result"];
    assert_eq!((&c["total"]["branches"], &c["total"]["branches_hit"]), (&json!(2), &json!(1)));
    assert_eq!(c["total"]["branch_percent"], json!(50.0));
    assert_eq!(c["files"].as_array().unwrap().len(), 1);
    let spans = c["spans"].as_array().unwrap();
    assert!(spans.iter().any(|s| s["line"] == 1 && s["hits"] == 0) && spans.iter().any(|s| s["hits"] == 2));
}

#[test]
fn Host__EvaluateErrors() {
    let failed = failure("cube(;", RunOptions::default());
    assert!(matches!(&failed, HostError::Syntax(m) if m.contains("Syntax error")), "{failed:?}");
    let failed = failure("assert(false, \"no\");", RunOptions::default());
    assert!(matches!(&failed, HostError::Other(m) if m.contains("no")), "{failed:?}");
    let missing = temp_path("missing.scad");
    let failed = host::evaluate(&missing, RunOptions::default(), new_log().1).err().unwrap();
    assert!(matches!(&failed, HostError::Other(m) if m.contains("missing.scad")), "{failed:?}");
}

#[test]
fn Host__StopHandleShowsThePausedRun() {
    let (seen, to) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(None)));
    let (log, kept) = (seen.clone(), to.clone());
    let hook = move |stop: &DebugStop| {
        if stop.line != 2 || stop.expr_level {
            return DebugAction::default();
        }
        StopHandle::at_stop(stop, |h| {
            let mut log = log.borrow_mut();
            log.push(to_json(&h.all_frames().unwrap())[0]["local_scope"]["n"].clone());
            log.push(to_json(&h.call_stack().unwrap())[0].clone());
            let frames = to_json(&h.get_frames().unwrap());
            log.push(json!([frames[0][0], frames[0][1][0]["dyn_names"], frames[1][0][1]]));
            log.push(json!(to_json(&h.generate_partial().unwrap()).as_array().unwrap().len()));
            to_json(&h.children_positions().unwrap());

            let set = |d: &Data| h.set_fast_continue(d, false, Some(1));
            set(&Data::Null).unwrap();
            set(&dict(vec![("a.scad", Data::List(vec![1usize.into(), 2.0.into()]))])).unwrap();
            assert_eq!(message(set(&1.0.into())), "breakpoints must be lists of lines by file");
            assert_eq!(message(set(&dict(vec![("a", 1.0.into())]))), "breakpoints must be lists of lines");
            assert_eq!(message(set(&dict(vec![("a", Data::List(vec!["x".into()]))]))), "a breakpoint must be a line number");

            // It is of no use to another thread, nor after the hook.
            let other = h.clone();
            let refused = std::thread::spawn(move || message(other.call_stack())).join().unwrap();
            assert_eq!(refused, "only the debugger's hook can ask this, while it runs");
            *kept.borrow_mut() = Some(h.clone());
        });
        host::debug_action("continue", &dict(vec![("n", 5.0.into())]))
    };
    let hooks = DebugHooks { debug: Some(Rc::new(hook)), ..Default::default() };
    let (r, ..) = run("module m(n, $d) {\n  cube(n);\n}\nsphere(1);\nm(2, $d = 9);\n", RunOptions { hooks, ..Default::default() });
    assert_eq!(r["csg_tree"].as_array().unwrap().iter().find(|n| n["kind"] == "cube").unwrap()["params"]["size"], json!([5.0, 5.0, 5.0]));
    let seen = seen.take();
    assert_eq!(seen[0], json!(2.0));
    assert_eq!(seen[1], json!(["module", "m", [5, 1], [1, 1]]));
    assert_eq!(seen[2], json!([{"n": 2.0}, ["n"], "m"]));
    assert_eq!(seen[3], json!(1)); // the sphere
    assert!(to.take().unwrap().all_frames().is_err());

    assert!(host::debug_action("stop", &Data::Null).stop);
}

#[test]
fn Host__TheCallStackTellsFunctionsFromModules() {
    let kinds = Rc::new(RefCell::new(vec![]));
    let log = kinds.clone();
    let hook = move |stop: &DebugStop| {
        StopHandle::at_stop(stop, |h| {
            let calls = to_json(&h.call_stack().unwrap());
            log.borrow_mut().extend(calls.as_array().unwrap().iter().map(|c| c[0].clone()));
        });
        DebugAction::default()
    };
    let hooks = DebugHooks { debug: Some(Rc::new(hook)), ..Default::default() };
    run("function f(x) =\n  x;\na = f(1);\n", RunOptions { hooks, ..Default::default() });
    let kinds = kinds.take();
    assert!(!kinds.is_empty() && kinds.iter().all(|k| k == "function"), "{kinds:?}");
}

#[test]
fn Host__StopHandleAtAnError() {
    let seen = Rc::new(RefCell::new(vec![]));
    let log = seen.clone();
    let hook = move |stop: &ErrorStop| {
        StopHandle::at_error(stop, |h| {
            log.borrow_mut().push(to_json(&h.call_stack().unwrap())[0][1].clone());
            log.borrow_mut().push(to_json(&h.children_positions().unwrap()));
            h.set_fast_continue(&Data::Null, true, None).unwrap(); // nothing to go on with
        })
    };
    let hooks = DebugHooks { error_break: Some(Rc::new(hook)), ..Default::default() };
    failure("module m() { assert(false); }\nm();", RunOptions { hooks, ..Default::default() });
    assert_eq!(seen.take(), [json!("m"), Json::Null]);
}

#[test]
fn Host__ExportOptionsReachTheFile() {
    let (_, solid, _) = run("color(\"red\") cube(1); translate([5,0,0]) cube(1);", RunOptions::default());
    let (_, flat, _) = run("square(10);", RunOptions::default());
    let written = |g: &Geometry, name: &str, options: Vec<(&'static str, Data)>| {
        let path = temp_path(name);
        g.export(&path, &dict(options)).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    assert!(written(&solid, "a.stl", vec![("ascii_stl", true.into())]).starts_with("solid"));
    assert!(written(&solid, "a.dat", vec![("format", "off".into()), ("svg_fill", Data::Null)]).starts_with("OFF"));
    let objects = |options| written(&solid, "a.obj", options).lines().filter(|l| l.starts_with("o ")).count();
    assert_eq!(objects(vec![("split_colors", true.into()), ("strip_slivers", true.into())]), 2);
    assert_eq!(objects(vec![("split_colors", false.into()), ("split_components", false.into())]), 1);
    assert!(written(&solid, "a.csg", vec![]).contains("cube("));

    let svg = written(&flat, "a.svg", vec![
        ("svg_fill", true.into()), ("svg_fill_color", "blue".into()), ("svg_stroke", true.into()),
        ("svg_stroke_color", "green".into()), ("svg_stroke_width", 3usize.into()),
    ]);
    assert!(svg.contains("fill=\"blue\"") && svg.contains("stroke=\"green\"") && svg.contains("stroke-width=\"3\""), "{svg}");

    let camera = |c| written(&solid, "a.pov", vec![("pov_camera", c)]);
    let eight = [1.0, 2.0, 3.0, 55.0, 0.0, 25.0, 140.0, 22.5];
    assert_eq!(camera(nums(&eight)), camera(Data::F64(eight.into())));
    assert_ne!(camera(nums(&eight)), written(&solid, "a.pov", vec![]));

    let pdf = |o: Vec<(&'static str, Data)>| written(&flat, "a.pdf", vec![("pdf_options", dict(o))]);
    let (on, off) = (|| Data::from(true), || Data::from(false));
    let named = pdf(vec![
        ("add-meta-data", on()), ("title", "My title".into()), ("author", "An author".into()),
        ("subject", "A subject".into()), ("keywords", "some, words".into()),
        ("paper-size", "a5".into()), ("orientation", "landscape".into()),
    ]);
    assert!(named.contains("My title") && named.contains("An author"));
    assert!(named.contains("A subject") && named.contains("some, words"));
    let marks = |on: bool| {
        pdf(vec![
            ("show-scale", on.into()), ("show-scale-message", on.into()), ("show-grid", on.into()),
            ("grid-size", 10.0.into()), ("show-filename", on.into()), ("design-filename", "part.scad".into()),
            ("fill", on.into()), ("fill-color", "red".into()), ("stroke", true.into()),
            ("stroke-color", "blue".into()), ("stroke-width", 1.0.into()), ("add-meta-data", off()),
        ])
    };
    assert!(marks(true).len() > marks(false).len());
}

#[test]
fn Host__ExportOptionsThatCannotBe() {
    let (_, geometry, _) = run("cube(1);", RunOptions::default());
    let refused = |k: &'static str, v: Data| message(geometry.export(&temp_path("never.stl"), &dict(vec![(k, v)])));
    assert_eq!(refused("colour", true.into()), "unknown export option 'colour'");
    for key in ["ascii_stl", "format", "svg_stroke_width", "pdf_options", "pov_camera"] {
        assert_eq!(refused(key, Data::Set(vec![])), format!("option '{key}' has the wrong type"));
    }
    assert_eq!(
        refused("pov_camera", nums(&[1.0, 2.0])),
        "pov_camera takes 8 numbers: $vpt x, y, z, $vpr x, y, z, distance, fov"
    );
    let pdf = |k: &'static str, v: Data| refused("pdf_options", dict(vec![(k, v)]));
    assert_eq!(pdf("paper", "a4".into()), "unknown pdf option 'paper'");
    assert_eq!(pdf("paper-size", "b5".into()), "unknown paper-size 'b5' (a6, a5, a4, a3, letter, legal, tabloid)");
    assert_eq!(pdf("orientation", "up".into()), "unknown orientation 'up' (portrait, landscape, auto)");
    assert_eq!(pdf("grid-size", "wide".into()), "option 'grid-size' has the wrong type");
}

const VERTS: [f32; 12] = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.];
const TRIS: [u32; 12] = [0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2];

#[test]
fn Host__CheckMesh() {
    let whole = to_json(&host::check_mesh(VERTS.into(), TRIS.into()).unwrap());
    assert_eq!((&whole["ok"], &whole["watertight"], &whole["boundary_edges"]), (&json!(true), &json!(true), &json!(0)));
    let open = to_json(&host::check_mesh(VERTS.into(), TRIS[3..].into()).unwrap());
    assert_eq!((&open["ok"], &open["watertight"], &open["boundary_edges"]), (&json!(false), &json!(false), &json!(3)));

    let bad = |verts: &[f32], tris: &[u32]| host::check_mesh(verts.into(), tris.into()).err().unwrap();
    assert!(matches!(bad(&VERTS[1..], &TRIS), HostError::Invalid(m) if m == "verts and tris must each hold triples"));
    assert!(matches!(bad(&VERTS, &TRIS[1..]), HostError::Invalid(m) if m == "verts and tris must each hold triples"));
    assert_eq!(bad(&VERTS, &[0, 1, 4]).message(), "a triangle refers to vertex 4, but there are only 4");
}

#[test]
fn Host__StripSliversAndOffsetMesh() {
    let (verts, tris, report) = host::strip_slivers(VERTS.into(), TRIS.into()).unwrap();
    assert_eq!((verts.len(), tris.len()), (12, 12)); // nothing to strip
    assert_eq!(to_json(&report)["removed"], json!(0));

    let grown = |mode| {
        let (v, t) = (VERTS.map(f64::from).to_vec(), TRIS.map(u64::from).to_vec());
        let (v, t) = host::offset_mesh(v, t, 0.5, mode, 8).unwrap();
        assert!(t.iter().all(|i| (*i as usize) < v.len() / 3));
        v.chunks(3).map(|p| p[0]).fold(f64::MIN, f64::max)
    };
    // The three slanted planes move out by 0.5, so the sharp corner goes far, the round one 0.5.
    let sharp = 1.0 + 0.5 * (2.0 + 3f64.sqrt());
    assert!((grown("delta") - sharp).abs() < 1e-3, "{}", grown("delta"));
    assert!(grown("r") > 1.4 && grown("r") < 1.5 + 1e-3, "{}", grown("r"));
    assert!(grown("chamfer") < sharp - 0.1, "{}", grown("chamfer"));
}

#[test]
fn Host__ListFontsGivesWhatTextTakes() {
    let fonts = to_json(&host::list_fonts());
    let fonts = fonts.as_array().unwrap();
    assert!(!fonts.is_empty());
    for f in fonts {
        let [family, style, spec, path] = ["family", "style", "spec", "path"].map(|k| f[k].as_str().unwrap());
        assert!(!path.is_empty());
        let plain = style.is_empty() || style == "Regular";
        assert_eq!(spec, if plain { family.to_string() } else { format!("{family}:style={style}") });
    }
}

#[test]
fn Host__ParseDeclsListsThoseOfUsedFilesToo() {
    let lib = temp_path("lib.scad");
    std::fs::write(&lib, "function f() = 1;\n").unwrap();
    let main = script(&format!("use <{lib}>\nx = 1;\nmodule m() {{}}\ncube(1);\n"));
    let decls = to_json(&host::parse_decls(&main).unwrap());
    let mut short: Vec<_> =
        decls.as_array().unwrap().iter().map(|d| [d[0].to_string(), d[1].to_string(), d[4].to_string()].join(" ")).collect();
    short.sort();
    assert_eq!(short, ["\"function\" \"f\" 1", "\"module\" \"m\" 3", "\"variable\" \"x\" 2"]);
    [lib, main].iter().for_each(|f| std::fs::remove_file(f).unwrap());
}

/// Every kind of node.
const EVERYTHING: &str = r#"
use <no_such_file.scad>
// a comment
/* a span */
x = 1 + 2 - 3 * 4 / 5 % 6 ^ 7;
b = [1 < 2, 1 <= 2, 1 > 2, 1 >= 2, 1 == 2, 1 != 2, !true && false || undef];
c = [1 & 2, 1 | 2, ~1, 1 << 2, 1 >> 2, -x];
d = x > 1 ? "yes" : "no";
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
fn Host__ParseAstHasEveryFieldOfTheJsonForm() {
    // The parser writes the same tree as JSON: a few names differ, and `implicitStep` is only there.
    fn renamed(v: &Json) -> Json {
        match v {
            Json::Array(a) => a.iter().map(renamed).collect(),
            Json::Object(m) => {
                let name = |k: &str| match k {
                    "_type" => "kind".to_string(),
                    "_position" => "position".into(),
                    "default" => "default_value".into(),
                    _ => k.into(),
                };
                let kept = m.iter().filter(|(k, _)| *k != "implicitStep");
                Json::Object(kept.map(|(k, v)| (name(k), renamed(v))).collect())
            }
            _ => v.clone(),
        }
    }
    let ast = get_ast_from_string(EVERYTHING, true, "<string>").unwrap();
    let ours = to_json(&host::parse_ast_string(EVERYTHING, true).unwrap());
    let theirs = renamed(&ast_list_to_json(&ast, true));
    for (ours, theirs) in ours.as_array().unwrap().iter().zip(theirs.as_array().unwrap()) {
        assert_eq!(ours, theirs);
    }
    assert_eq!(ours.as_array().unwrap().len(), ast.len());

    let path = script(EVERYTHING);
    let of_file = to_json(&host::parse_ast_file(&path, true).unwrap());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(of_file.as_array().unwrap().len(), ast.len());
    assert!(matches!(host::parse_ast_string("x = ;", false), Err(HostError::Syntax(_))));

    // As in C++, only that it is there.
    let timed = to_json(&host::parse_ast_string("x = profile_time(\"p\") 1;", false).unwrap());
    let keys: Vec<&String> = timed[0]["expr"].as_object().unwrap().keys().collect();
    assert_eq!((&timed[0]["expr"]["kind"], keys.len()), (&json!("ProfileTimeOp"), 2));
}

#[test]
fn Host__FormatSource() {
    assert_eq!(host::format_source("cube( 1 );// c", 2, false).unwrap().trim(), "cube(1);");
    assert!(host::format_source("cube(1); // c", 2, true).unwrap().contains("// c"));
}

// -- not in the C++ tests --

#[test]
fn Host__BodiesThatAreNoPlainSolid() {
    let bodies = |code: &str| run(code, RunOptions::default()).0["bodies"].clone();
    let marked = bodies("#cube(1);");
    assert!(marked.as_array().unwrap().iter().any(|b| b["role"] == "highlight"), "{marked}");
    assert_eq!(bodies("cube(0);"), json!([]));
    let open = bodies("polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,1,2],[0,3,1],[1,3,2]]);");
    assert_eq!(open[0]["tri_verts"]["u32"].as_array().unwrap().len(), 9);
}
