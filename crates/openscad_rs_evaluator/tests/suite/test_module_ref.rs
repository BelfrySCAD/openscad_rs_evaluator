use crate::common::*;
use openscad_rs_evaluator::bytecode::*;
use openscad_rs_evaluator::compiler::*;

// Modules as values (BelfrySCAD #1190): `module NAME`, module_ref("name") and
// module literals `module(...) { ... }`. A module call naming no module runs
// the module a variable of that name holds.

/// It is real code: something runs, and nothing of it natively.
fn compiled(chunk: &CompiledChunk) -> bool {
    !chunk.body.is_empty() && chunk.body.iter().all(|i| i.op != Op::NativeStatement)
}

fn output_of(code: &str) -> Vec<String> {
    eval_src(code).messages()
}

#[test]
fn ModuleRef__CallsAUserModuleWithArgumentsAndChildren() {
    assert_eq!(output_of("module box(s) { cube(s); children(); }\nm = module box;\nv = render() { m(2) translate([5, 0, 0]) cube(1); };\necho(v.volume, is_module(m), is_function(m), m, m == module_ref(\"box\"));"), ["ECHO: 9, true, false, module box, true"]);
}

#[test]
fn ModuleRef__CallsBuiltinModules() {
    assert_eq!(output_of("c = module cube; t = module translate; d = module difference;\nv = render() { c(2); t([5, 0, 0]) c(1); };\nw = render() { d() { c(2); c(1); } };\necho(v.volume, w.volume, c, c == (module cube), c == (module sphere));"), ["ECHO: 9, 7, module cube, true, false"]);
}

// render() written as a call is compiled to a passthrough; reached through a
// module value it runs its resolve function instead, with the same result.
#[test]
fn ModuleRef__CallsRenderThroughAValue() {
    assert_eq!(output_of("r = module_ref(\"render\");  // `render` is a keyword, so no `module render`\nv = render() { r() { cube(2); translate([5, 0, 0]) cube(1); } };\necho(v.volume);"), ["ECHO: 9"]);
}

#[test]
fn ModuleRef__IsPassedToAModule() {
    assert_eq!(output_of("module box(s) cube(s);\nmodule row(m, n) for (i = [0:n-1]) translate([3*i, 0, 0]) m(1);\na = render() { row(module cube, 3); };\nb = render() { row(module box, 2); };\nc = render() { row(module(s) { cube(2*s); }, 2); };\necho(a.volume, b.volume, c.volume);"), ["ECHO: 3, 2, 16"]);
}

#[test]
fn ModuleLiteral__CapturesItsEnvironment() {
    assert_eq!(output_of("function scaled(k) = module(s) { cube(s*k); children(); };\nm = scaled(2);\nv = render() { m(1) translate([5, 0, 0]) cube(1); };\necho(v.volume);"), ["ECHO: 9"]);
}

// Inside two and three function literals: each hands on what the module reads.
#[test]
fn ModuleLiteral__CapturesTheVariablesOfOuterFunctionLiterals() {
    let code = "f = function(a) function(b) module(s) { echo(a, b, s); };
                m = f(2)(3); m(4);
                g = function(a) function(b) function(c) let(d = 9) module(s) { echo(a, b, c, d, s); };
                n = g(1)(2)(3); n(4);
                h = function(a, b) function(a) module() { echo(a, b); };
                k = h(1, 2)(3); k();";
    assert_eq!(output_of(code), ["ECHO: 2, 3, 4", "ECHO: 1, 2, 3, 9, 4", "ECHO: 3, 2"]);
    // And the module body around them, once that is over.
    let code = "module M(p) { $r = function(a) module() { echo(p, a); }; children(); }
                M(5) { m = $r(1); m(); }";
    assert_eq!(output_of(code), ["ECHO: 5, 1"]);
}

#[test]
fn ModuleLiteral__SeesItsChildren() {
    assert_eq!(output_of("m = module() { echo($children); children(1); };\nv = render() { m() { cube(1); cube(2); } };\necho(v.volume);"), ["ECHO: 2", "ECHO: 8"]);
}

#[test]
fn ModuleLiteral__PrintsAsItsSource() {
    assert_eq!(output_of("m = module(x) { cube(x); };\necho(m, is_module(m));"), ["ECHO: module(x) { cube(x); }, true"]);
}

#[test]
fn ModuleLiteral__EachLiteralDrawsItsOwnBody() {
    // The same call site, two different modules: nothing cached may cross.
    assert_eq!(output_of("module apply(m) m();\na = render() { apply(module() { cube(1); }); };\nb = render() { apply(module() { cube(2); }); };\necho(a.volume, b.volume);"), ["ECHO: 1, 8"]);
}

#[test]
fn ModuleRef__ModulesWinOverVariables() {
    assert_eq!(output_of("module two() cube(2);\ntwo = module(s) { cube(5); };\ncube = module sphere;\nv = render() { two(); translate([5, 0, 0]) cube(1); };\necho(v.volume);"), ["ECHO: 9"]);
}

#[test]
fn ModuleRef__RejectsWhatIsNotAModule() {
    let out = output_of("f = function(x) x;\nf();\nm = module cube;\necho(m(1));");
    assert!(!(out.is_empty()));
    assert_eq!(out.last().unwrap(), "ECHO: undef");
    assert!(any_contains(&out, "Ignoring unknown module 'f'"));
    assert!(any_contains(&out, "A module cannot be called as a function"));
}

#[test]
fn ModuleRef__WarnsAboutAnUnknownName() {
    let out = output_of("echo(module nope, module children, module_ref(\"nope\"), module_ref(3));");
    assert!(!(out.is_empty()));
    assert_eq!(out.last().unwrap(), "ECHO: undef, undef, undef, undef");
    assert!(any_contains(&out, "Ignoring unknown module 'nope'"));
    assert!(any_contains(&out, "module_ref(): no module named 'nope'"));
    assert!(any_contains(&out, "module_ref() takes one argument"));
}

#[test]
fn ModuleRef__WorksInsideFunctionsAndModules() {
    // References and a literal, used inside function and module bodies.
    assert_eq!(output_of("module box(s) cube(s);\nfunction pick(i) = [module box, module_ref(\"cube\"), module(s) { cube(3*s); }][i];\nmodule run(i) { m = pick(i); m(1); }\nv = render() { run(0); translate([5, 0, 0]) run(1); translate([10, 0, 0]) run(2); };\necho(v.volume);"), ["ECHO: 29"]);
}

// Declared in a module and called from outside its body: it still reads the
// variables of the module call it was taken from.
#[test]
fn ModuleRef__KeepsTheVariablesOfTheModuleItIsDeclaredIn() {
    for r in ["module_ref(\"g\")", "module g"] {
        let code = format!(
            "module M(p) {{ $r = {r}; q = p + 1; module g(x) echo(p, q, x); children(); }}
             M(5) M(7) $r(1);
             M(5) {{ $r(2); }}"
        );
        assert_eq!(output_of(&code), ["ECHO: 7, 8, 1", "ECHO: 5, 6, 2"]);
    }
}

#[test]
fn ModuleRef__IsAnnouncedAsAFeature() {
    assert_eq!(output_of("echo(supported_feature(\"module-ref\"));"), ["ECHO: 1"]);
}

#[test]
fn ModuleLiteral__GoesByTheNameItIsCalledThrough() {
    assert_eq!(output_of("m = module() { echo(parent_module(0), $parent_modules); };\nmodule outer() m();\nouter();"), ["ECHO: \"m\", 2"]);
}

// Module literals run on the VM: a body holding one still compiles (the
// literal becomes Op::MakeModuleClosure), and so does the literal's own body.
#[test]
fn ModuleLiteral__CompilesToBytecode() {
    let ast = parse_src("function scaled(k) = let(j = k + 1) module(s) { cube(s*k*j); children(); };\nmodule run(n) { m = module() { cube(n); }; m(); }");
    let scope = build_scopes(&ast);
    let setup = Setup { scopes: Some(EvalContext::make_root(&scope).scopes), coverage: false };
    let function = cast!(FunctionDeclaration, ast[0]);
    assert!(compiled(&compile_function(&ast[0], &setup)));
    assert!(compiled(&compile_module_body(&ast[1], &setup)));
    let bound = cast!(LetOp, function.expr);
    let lit = cast!(ModuleLiteral, bound.body);
    assert!(compiled(&compile_module_body(lit.decl.node(), &setup)));
}

#[test]
fn ModuleLiteral__CapturesSlotLocalsOnTheVm() {
    // k is a function parameter and j a let: both live in VM slots, which
    // the literal must carry with it once the function has returned.
    assert_eq!(output_of("function scaled(k) = let(j = k + 1) module(s) { cube(s*k*j); children(); };\nfunction pick(i) = [for (t = [1, 2]) scaled(t)][i];\nm = pick(1);\nv = render() { m(1) translate([10, 0, 0]) cube(1); };\necho(v.volume);"), ["ECHO: 217"]);
}

// A leaf builtin module call gets its own op, its resolve function found at
// compile time.
#[test]
fn ModuleBodyCompiles__BuiltinModuleCallsGetTheirOwnOp() {
    let ast = parse_src("module m(r) { cube(r); polygon([[0, 0], [1, 0], [0, 1]]); text(\"a\"); nope(); }");
    let scope = build_scopes(&ast);
    let chunk = compile_module_body(&ast[0], &Setup { scopes: Some(EvalContext::make_root(&scope).scopes), coverage: false });
    assert!(compiled(&chunk));
    let (mut builtin, mut module_value, mut native) = (0, 0, 0);
    for ins in &chunk.body {
        builtin += (ins.op == Op::CallBuiltinModule) as i32;
        module_value += (ins.op == Op::CallModuleValue) as i32;
        native += (ins.op == Op::NativeStatement) as i32;
    }
    assert_eq!(builtin, 3);
    assert_eq!(module_value, 1); // nope(): perhaps a module value; warned about at runtime if not
    assert_eq!(native, 0);
}

// Recursion through a module value is as deep on the VM as through a named
// module (Op::CallModuleValue): it used to stop at kMaxUserCallDepth (30),
// every hop a native call.
#[test]
fn ModuleRef__RecursesAsDeepAsANamedModuleOnTheVm() {
    assert_eq!(output_of("m = module(self, n) { if (n > 0) self(self, n - 1); else echo(parent_module(0)); };\nmodule via(n) { r = module via; if (n > 0) r(n - 1); else echo(\"ref\"); }\nm(m, 2000); via(2000);"), ["ECHO: \"self\"", "ECHO: \"ref\""]);
}
