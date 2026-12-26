use crate::common::*;

// StrictCommaScope: a trailing comma in a call argument list is an error,
// matching OpenSCAD 2021.01 (BelfrySCAD issue #362).
//
// The scope is deliberately narrow. Measured against 2021.01 itself, it
// rejected a trailing comma in CALL ARGUMENTS and accepted one everywhere
// else -- list literals, list comprehensions, and module/function parameter
// declarations all take one, in 2021.01 as in every version since. Rejecting
// those would fail files 2021.01 loads happily, so they are left alone and
// this file says so case by case.

// Two productions carry it: `arguments` (every call form) and
// `assignments_expr` (let/for/intersection_for). `let` is NOT a call in this
// grammar -- it has its own assignment list -- which the first draft of this
// feature got wrong and this test caught.
const REJECTED: &[&str] = &[
    "cube(1,);",                            // module instantiation
    "translate([0,0,0],) cube(1);",         // ...with a child
    "function g(x) = x; y = g(1,);",        // user function call
    "y = max(1, 2,);",                      // builtin function call
    "y = str(\"a\", \"b\",);",
    "echo(1, 2,);",
    "assert(true, \"m\",);",
    // assignments_expr, not arguments
    "y = let(x = 1, y = 2,) x + y;",
    "let(x = 1,) cube(x);",
    "for (i = [0:2],) cube(i);",
    "intersection_for (i = [0:1],) cube(1);",
    "a = [for (i = [0:1],) i];",
];

// Accepted by 2021.01, so accepted here even under the scope.
const ACCEPTED: &[&str] = &[
    "a = [2, 4,];",                         // list literal
    "a = [for (i = [0:2]) i,];",            // list comprehension
    "a = [each [1, 2],];",
    "module m(a, b,) {} m(1, 2);",          // module parameter declaration
    "function f(a, b,) = a + b;",           // function parameter declaration
    "cube(1);",                             // no trailing comma at all
    "y = max(1, 2);",
];

#[test]
fn StrictCommas__CallArgumentTrailingCommaIsAnErrorInScope() {
    let _strict = StrictCommaScope::new();
    for src in REJECTED {
        assert!(try_parse(src).is_err());
    }
}

#[test]
fn StrictCommas__EverythingElseKeepsItsTrailingComma() {
    let _strict = StrictCommaScope::new();
    for src in ACCEPTED {
        parse_src(src);
    }
}

#[test]
fn StrictCommas__OffByDefault() {
    // The whole set parses without the scope -- this is opt-in, and every
    // existing caller must be unaffected.
    for src in REJECTED {
        parse_src(src);
    }
}

#[test]
fn StrictCommas__ScopeNestsAndRestores() {
    assert!(!(strict_commas_enabled()));
    {
        let _outer = StrictCommaScope::new();
        assert!(strict_commas_enabled());
        {
            let _inner = StrictCommaScope::new();
            assert!(strict_commas_enabled());
        }
        assert!(strict_commas_enabled());
    }
    assert!(!(strict_commas_enabled()));
}

#[test]
fn StrictCommas__RestoresWhenAParseThrows() {
    {
        let _strict = StrictCommaScope::new();
        assert!(try_parse("cube(1,);").is_err());
    }
    assert!(!(strict_commas_enabled()));
}

#[test]
fn StrictCommas__TheErrorPointsAtTheComma() {
    let _strict = StrictCommaScope::new();
    let e = try_parse("cube(1,);").err().expect("expected ParseError");
    assert!(e.to_string().contains("trailing comma in argument list"), "{e}");
}

#[test]
fn StrictCommas__AnAssignmentListSaysSo() {
    let _strict = StrictCommaScope::new();
    let e = try_parse("y = let(x = 1,) x;").err().expect("expected ParseError");
    assert!(e.to_string().contains("trailing comma in assignment list"), "{e}");
}
