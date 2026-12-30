//! Rare inputs that no C++ test has. The expected texts are those of the C++ program.

use crate::common::*;

fn error_of(code: impl AsRef<[u8]>) -> String {
    try_parse(code).unwrap_err().to_string()
}
fn printed(code: &str) -> String {
    to_openscad(&get_ast_from_string(code, true, "<string>").unwrap(), 4)
}

#[test]
fn Corners__SyntaxErrorsNameWhatTheyMet() {
    for (code, column, reason) in [
        ("x = 0xg;", 6, "syntax error, unexpected NAME, expecting ;"),
        ("x = 1e;", 6, "syntax error, unexpected NAME, expecting ;"),
        ("x = €;", 5, "unexpected character '€'"),
        ("x = 😀;", 5, "unexpected character '😀'"),
        ("x = @;", 5, "unexpected character '@'"),
        ("x = ,;", 5, "syntax error, unexpected \",\""),
        ("x = [1 2];", 8, "syntax error, unexpected NUMBER, expecting ] or \",\""),
        ("use \"foo\" >", 5, "syntax error, unexpected STRING, expecting ."),
        ("use <foo.scad", 13, "syntax error, unexpected end of file, expecting USE_INCLUDE_FILE"),
        ("x = 1; /* never closed", 8, "syntax error, unexpected /, expecting end of file"),
        ("x = \"abc\\", 9, "syntax error, unexpected end of file"),
    ] {
        let caret = " ".repeat(column - 1);
        let want = format!("Syntax error in <string> at line 1, column {column}:\n{code}\n{caret}^\n{reason}");
        assert_eq!(error_of(code), want);
    }
    // the caret stands under it: a tab reaches to the next eighth column
    let want = "Syntax error in <string> at line 1, column 5:\nx\t=\t€;\n                ^\nunexpected character '€'";
    assert_eq!(error_of("x\t=\t€;"), want);
    // text that is cut off in the middle of a character
    for (code, column, byte) in [(&b"// \xe2\nx = 1;"[..], 4, "E2"), (b"// \xe2", 4, "E2"), (b"x = \xc3", 5, "C3")] {
        let error = error_of(code);
        assert!(error.starts_with(&format!("Syntax error in <string> at line 1, column {column}:")), "{error}");
        assert!(error.ends_with(&format!("unexpected character '\\x{byte}'")), "{error}");
    }
}

#[test]
fn Corners__CommentsInRarePlaces() {
    for (code, want) in [
        // an expression that has its comment already takes no second one
        ("x = /*a*/ 1; // b\n", "x = /*a*/ 1;"),
        ("m = module(a = /*c*/ 1) { cube(a); };\n", "m = module(a=/*c*/ 1) {\n    cube(a);\n};"),
        ("v = render() { cube(/*q*/ 3); };\n", "v = render() {\n    cube(/*q*/ 3);\n};"),
        // a lone `;` between two nodes makes no blank line
        ("cube();\n;\n// c\nsphere();\n", "cube();\n// c\nsphere();"),
        ("foo( // only\n 1);\n", "foo(\n    // only\n    1\n);"),
        ("x = [1, /*a*/ 2, // c\n 3];\n", "x = [\n        1,\n        /*a*/ 2,  // c\n        3\n    ];"),
        ("x = [1, 2 // c\n];", "x = [\n        1,\n        2  // c\n    ];"),
        ("/* a */ // b\nx=1;\n", "/* a */\nx = 1;"),
        // a quote in the name of a file opens what looks like a string
        ("use <a\"b.scad>\n// c\nx=1;\n", "use <a\"b.scad>\nx = 1;"),
        ("use <a\"b.scad>\n// c\\", "use <a\"b.scad>"),
        ("module m() {}\n\nx = 1;\n", "module m() {}\n\n\nx = 1;"),
        ("function f() = 1;\n\n// c\ny = 1;\n", "function f() =\n    1;\n\n\n\n// c\ny = 1;"),
    ] {
        assert_eq!(printed(code), want, "{code}");
    }
}

#[test]
fn Corners__PartsThatTakeSeveralLines() {
    let head = |inner: &str, body: &str| format!("x = [\n        for (\n{inner}\n        )\n            {body}\n    ];");
    for (code, want) in [
        ("x = profile_time(\"a\") undef;", "x = profile_time(\"a\")\nundef;".to_string()),
        (
            "x = [for (a = c ? 1 : 2) a];",
            head("            a = c\n                ? 1\n                : 2", "a"),
        ),
        (
            "x = [for (i = c ? 1 : 2; i < 3; i = i + 1) i];",
            head("            i = c\n                ? 1\n                : 2;\n            i < 3;\n            i = i + 1", "i"),
        ),
        (
            "x = [for (i = 0; i < 3; i = d ? 1 : 2) i];",
            head("            i = 0;\n            i < 3;\n            i = d\n                ? 1\n                : 2", "i"),
        ),
        (
            "x = [for (i = 0; i < len(\"a\nb\"); i = i + 1) i];",
            head("            i = 0;\n            i < len(\"a\nb\");\n            i = i + 1", "i"),
        ),
        (
            "x = [1, let(a=1) c ? 1 : 2];",
            "x = [\n        1,\n        let(a = 1)\n        c\n            ? 1\n            : 2\n    ];".into(),
        ),
        ("for (i = c ? 1 : 2) cube(i);", "for (\n    i = c\n        ? 1\n        : 2\n)\n    cube(i);".into()),
        (
            "if (a) { cube(1); sphere(1); } else { cube(2); cube(3); }",
            "if (a) {\n    cube(1);\n    sphere(1);\n} else {\n    cube(2);\n    cube(3);\n}".into(),
        ),
    ] {
        assert_eq!(printed(code), want, "{code}");
    }
}

#[test]
fn Corners__NodesAsText() {
    assert_eq!(parse_src("module m(a=undef, b=2) {}")[0].to_string(), "module m(a, b=2) {}");
    assert!(NodeKind::CommentedExpr.is_expression());
    let ast = parse_src("module m() {}\ntranslate(1) { cube(); sphere(); }\n");
    assert_eq!(ast[0].to_string(), "module m() {}");
    assert_eq!(ast[1].to_string(), "translate(1) { cube() sphere() }");
    assert_eq!(format!("{:?}", ast[0]), format!("ModuleDeclaration@{} module m() {{}}", ast[0].position));
    assert_eq!(ast[0].position.to_string(), "<string>:1:1[0:13]");
    let with_gap = get_ast_from_string("a=1;\n\n// c\nb=2;\n", true, "<string>").unwrap();
    assert!(is!(BlankLine, with_gap[1]));
    assert_eq!(with_gap[1].to_string(), "");
    assert_eq!(to_openscad(&[E("1 + 2")], 4), "1 + 2"); // an expression alone
    assert_eq!(operator_symbol(NodeKind::Identifier), "");
    for (v, text) in [(1e30, "1e+30"), (f64::NAN, "nan"), (f64::INFINITY, "inf"), (-f64::INFINITY, "-inf")] {
        assert_eq!(shortest_number(v), text);
    }
}

#[test]
fn Corners__SharedThings() {
    let ast = parse_src("x = 1; y = 1;");
    let (x, y) = (cast!(Assignment, ast[0]), cast!(Assignment, ast[1]));
    assert!(x.name == x.name.clone() && x.name != y.name);
    assert_eq!(format!("{:?}", x.name.name), "\"x\"");

    let (a, b): (SharedString, SharedString) = (String::from("a").into(), "b".into());
    assert!(a < b && a != b && a == *"a" && a.partial_cmp(&b).is_some());
    assert!(a != SharedString::default() && SharedString::from("") == SharedString::default());

    // comments and render expressions are inside the scope around them
    let ast = get_ast_from_string("v = render(convexity = /*c*/ 2) { cube(1); };", true, "<string>").unwrap();
    let tree = build_scopes(&ast);
    assert!(build_scopes(&ast) != tree); // the same places in another tree
    let render = cast!(RenderExpression, cast!(Assignment, ast[0]).expr);
    let convexity = &cast!(NamedArgument, render.arguments[0]).expr;
    assert!(scope_of(&tree, &cast!(CommentedExpr, convexity).expr) == tree);
    assert!(scope_of(&tree, &render.children[0]).parent() == Some(tree));

    let mut table = ScopeTable::new();
    let root = table.new_root();
    let inner = table.child_scope(root);
    let inner = table.child_scope(inner);
    assert_eq!((table.root_of(inner), table.root_of(root)), (root, root));
    assert_eq!(format!("{:?}", build_scopes(&parse_src(""))), "ScopeId(0)");
}

#[test]
fn Corners__YamlScalars() {
    let mut json = ast_list_to_json(&parse_src("x = \"q\";"), true);
    json[0]["expr"]["val"] = "\\".into();
    let node = |scalar: &str| {
        let yaml = ast_to_yaml_string(&parse_src("x = \"Q\";"), true);
        ast_from_yaml_string(&yaml.replace("val: Q", &format!("val: {scalar}")))
    };
    let value = |scalar: &str| cast!(StringLiteral, cast!(Assignment, node(scalar).unwrap()[0]).expr).val.to_string();
    assert_eq!(value("\"a\\nb\""), "a\nb");
    assert_eq!(value("\"a\\\""), "a\\"); // ends inside an escape
    assert!(node("{}").is_err());
    let x = parse_src("x = \"1a\";");
    assert!(ast_to_yaml_string(&x, false).contains("val: \"1a\"\n"));
    assert_eq!(ast_to_yaml_string(&[], true), "[]\n");
    assert!(ast_from_yaml_string("- 1\n-\n").is_err());
    assert!(ast_from_yaml_string("").unwrap().is_empty());
}

#[test]
fn Corners__IncludesThatAreNone() {
    let dir = TempDir::new();
    dir.write("lib.scad", "y = 2;");
    let main = dir.at("main.scad");
    let spliced = |code: &str| {
        let mut map = SourceMap::new();
        map.add_origin(&main, code);
        process_includes(&mut map, &main, 5).map(|_| map.get_combined_string().to_string())
    };
    for same in ["include <>;\n", "include <lib.scad\n>", "included = 1234;\n"] {
        assert_eq!(spliced(same).unwrap(), same);
    }
    let y = "y = 2;";
    for (code, want) in [
        ("include < lib.scad\t> x = i;", format!("{y} x = i;")),
        ("q = 4/2; /* a*b */ include <lib.scad>", format!("q = 4/2; /* a*b */ {y}")),
        ("s = \"a\\n\"; include <lib.scad>\nx = i", format!("s = \"a\\n\"; {y}x = i")),
        ("s = \"\\\"\"; include <lib.scad>\n", format!("s = \"\\\"\"; {y}")),
    ] {
        assert_eq!(spliced(code).unwrap(), want);
    }
    let missing = spliced("include <none.scad>").unwrap_err().to_string();
    assert_eq!(missing, format!("Included file 'none.scad' not found. Searched relative to: {main}"));
    let mut two = SourceMap::new();
    two.add_origin("a", "x = 1;");
    two.add_origin("b", "y = 2;");
    two.add_origin_at("c", "3", Insert { at: Some(10), replace_length: 1, ..Default::default() });
    assert_eq!(two.get_combined_string(), "x = 1;y = 3;");
    // an apostrophe does not end a string
    assert_eq!(spliced("s = \"it's\"; include <lib.scad>\n").unwrap(), "s = \"it's\"; y = 2;");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.write("locked.scad", "z = 3;");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0)).unwrap();
        if std::fs::read(&locked).is_err() {
            // not for root, who may read everything
            let failed = spliced("include <locked.scad>\n").unwrap_err().to_string();
            assert_eq!(failed, format!("Error reading included file '{locked}'"));
        }
    }
}

#[test]
fn Corners__LibraryFiles() {
    let dir = TempDir::new();
    let lib = dir.write("lib.scad", "y = 2;");
    let main = dir.at("main.scad");
    let found = get_ast_from_library_file(&main, "lib.scad", false, true).unwrap();
    assert_eq!((found.ast.len(), found.resolved_path), (1, lib.clone()));
    let missing = get_ast_from_library_file(&main, "none.scad", false, true).err().unwrap().to_string();
    assert!(missing.contains("none.scad"), "{missing}");

    let before = get_program_from_file(&lib, false).unwrap().nodes;
    assert!(Arc::ptr_eq(&before[0], &get_program_from_file(&lib, false).unwrap().nodes[0]));
    assert!(ast_cache_size() > 0);
    clear_ast_cache();
    let after = get_program_from_file(&lib, false).unwrap().nodes;
    assert!(!Arc::ptr_eq(&before[0], &after[0]));
    assert_eq!(before[0].to_string(), after[0].to_string());
    dir.write("lib.scad", "y = 2; z = 3;"); // an edited file is read again
    assert_eq!(get_program_from_file(&lib, false).unwrap().nodes.len(), 2);
}

/// The folder that a program runs in can be gone.
#[cfg(unix)]
#[test]
fn Corners__NoCurrentFolder() {
    let dir = TempDir::new();
    let script = format!("cd {0} && rmdir {0} && exec {1} gone.scad", dir.at(""), env!("CARGO_BIN_EXE_openscad-rs-parser"));
    let r = std::process::Command::new("sh").args(["-c", &script]).output().unwrap();
    assert_eq!(r.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&r.stderr).contains("gone.scad"));
}
