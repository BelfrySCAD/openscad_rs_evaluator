use crate::common::*;

// function_ref("name"): a declared function, user-defined or builtin, as a
// function value, through an ordinary function call so a library that must
// also load in OpenSCAD can contain it (BelfrySCAD #1190).

fn output_of(code: &str) -> Vec<String> {
    eval_src(code).messages()
}

#[test]
fn FunctionRef__CallsABuiltin() {
    assert_eq!(output_of("c = function_ref(\"cos\");\nfunction f() = function_ref(\"cos\")(60);\necho(c(60), f(), function_ref(\"max\")(1, 5, 3), function_ref(\"str\")(\"a\", 1));"), ["ECHO: 0.5, 0.5, 5, \"a1\""]);
}

#[test]
fn FunctionRef__CallsAUserFunctionBindingArgumentsAsACallDoes() {
    assert_eq!(output_of("function sq(x, k=1) = k*x*x;\ns = function_ref(\"sq\");\nfunction g() = [s(3), s(3, k=2), s(k=3, x=2)];\necho(s(3), s(3, k=2), s(k=3, x=2), g());"), ["ECHO: 9, 18, 12, [9, 18, 12]"]);
}

#[test]
fn FunctionRef__IsAFunctionValue() {
    assert_eq!(output_of("function sq(x) = x*x;\nfunction apply(f, x) = f(x);\necho(is_function(function_ref(\"sin\")), apply(function_ref(\"sq\"), 4), [for (f = [function_ref(\"abs\"), function_ref(\"sq\")]) f(-3)]);"), ["ECHO: true, 16, [3, 9]"]);
}

#[test]
fn FunctionRef__PrintsAndComparesByName() {
    assert_eq!(output_of("function sq(x) = x*x;\nc = function_ref(\"cos\");\necho(c, function_ref(\"sq\"), c == function_ref(\"cos\"), c == function_ref(\"sin\"), function_ref(\"sq\") == function_ref(\"sq\"));"), ["ECHO: function cos, function sq, true, false, true"]);
}

#[test]
fn FunctionRef__AUserFunctionShadowsABuiltin() {
    assert_eq!(output_of("function norm(v) = 999;\necho(function_ref(\"norm\")([3, 4]));"), ["ECHO: 999"]);
}

#[test]
fn FunctionRef__LooksTheFunctionUpFromTheCallSite() {
    assert_eq!(output_of("function sq(x) = x*x;\nmodule m() { function sq(x) = -x; echo(function_ref(\"sq\")(2)); }\nfunction outer() = let(f = function_ref(\"sq\")) f(5);\nm();\necho(function_ref(\"sq\")(2), outer());"), ["ECHO: -2", "ECHO: 4, 25"]);
}

#[test]
fn FunctionRef__ReachesTheSpecialBuiltins() {
    assert_eq!(output_of("module c(s) cube(s);\necho(function_ref(\"object\")(a=1).a, function_ref(\"render_module\")(\"c\", 2).volume, function_ref(\"fragments\")(r=10, $fn=7));"), ["ECHO: 1, 8, 7"]);
}

#[test]
fn FunctionRef__RejectsWhatItCannotReference() {
    let out = output_of("echo(function_ref(\"nope\"), function_ref(3), function_ref(), function_ref(\"import\"));");
    assert!(!(out.is_empty()));
    assert_eq!(out.last().unwrap(), "ECHO: undef, undef, undef, undef");
    assert!(any_contains(&out, "no function named 'nope'"));
    assert!(any_contains(&out, "function_ref() takes one argument"));
}

// Declared in a module and called from outside its body: it still reads the
// variables of the module call it was taken from. So does a literal that
// calls it, or takes the reference later.
#[test]
fn FunctionRef__KeepsTheVariablesOfTheModuleItIsDeclaredIn() {
    for r in [
        "function_ref(\"f\")",
        "function f",
        "function(x) f(x)",
        "(function() function f)()",
        "(function() function_ref(\"f\"))()",
        "(function() function(x) f(x))()",
    ] {
        let code = format!(
            "module M(p) {{ $r = {r}; q = p + 1; function f(x) = [p, q, x]; children(); }}
             M(5) echo($r(1));
             M(5) M(7) echo($r(2));"
        );
        assert_eq!(output_of(&code), ["ECHO: [5, 6, 1]", "ECHO: [7, 8, 2]"], "{r}");
    }
    // Called only once the literal itself is outside.
    let code = "module M(p) { $r = function() function_ref(\"f\"); function f() = p; children(); }
                M(5) echo($r()());";
    assert_eq!(output_of(code), ["ECHO: 5"]);
}

#[test]
fn FunctionRef__IsAnnouncedAsAFeature() {
    assert_eq!(output_of("echo(supported_feature(\"function-ref\"));"), ["ECHO: 1"]);
}

// `function NAME`: the same reference as syntax (needs the parser's
// FunctionReference node). Compiled code resolves it once, to a constant.
#[test]
fn FunctionRef__SyntaxFormIsTheSameReference() {
    assert_eq!(output_of("function sq(x, k=1) = k*x*x;\nc = function cos;\nfunction f() = let(s = function sq) [s(3, k=2), (function sin)(90)];\necho(c(60), f(), c, function sq, c == function_ref(\"cos\"), [function abs, function sq][1](4));"), ["ECHO: 0.5, [18, 1], function cos, function sq, true, 16"]);
}

#[test]
fn FunctionRef__SyntaxFormLooksTheFunctionUpWhereItIsWritten() {
    assert_eq!(output_of("function sq(x) = x*x;\nfunction norm(v) = 999;\nmodule m() { function sq(x) = -x; echo((function sq)(2)); }\nfunction outer() = let(f = function sq) f(5);\nm();\necho(outer(), (function norm)([3, 4]));"), ["ECHO: -2", "ECHO: 25, 999"]);
}

#[test]
fn FunctionRef__SyntaxFormWarnsAboutAnUnknownName() {
    let out = output_of("function f() = function nope;\necho(function nope, f());");
    assert!(!(out.is_empty()));
    assert_eq!(out.last().unwrap(), "ECHO: undef, undef");
    assert!(any_contains(&out, "Ignoring unknown function 'nope'"));
}
