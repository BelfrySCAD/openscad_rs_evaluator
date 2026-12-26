use crate::common::*;

// `module NAME` and `module(...) { ... }`: modules as values (BelfrySCAD
// #1190). Like their function counterparts, both are only ever the whole of
// `expr`.

macro_rules! rhs_of {
    ($k:ident, $ast:expr) => {
        cast!($k, cast!(Assignment, $ast[0]).expr)
    };
}

#[test]
fn ModuleReference__ParsesAName() {
    let ast = parse_src("m = module cube;");
    let r = rhs_of!(ModuleReference, ast);
    assert_eq!(r.name, "cube");
}

#[test]
fn ModuleReference__SitsBesideTheDeclaration() {
    parse_src("module foo() cube(1); m = module foo; apply(module foo) sphere(1);");
    parse_src("ms = [module cube, module sphere]; t = c ? module cube : module sphere;");
}

#[test]
fn ModuleReference__IsTheWholeOfAnExpression() {
    assert!(try_parse("x = module cube == m;").is_err());
    parse_src("x = (module cube) == m;");
}

#[test]
fn ModuleReference__RoundTrips() {
    let ast = parse_src("m = module cube;");
    assert_eq!(ast[0].to_string(), "m = module cube");
}

#[test]
fn ModuleLiteral__ParsesParametersAndABody() {
    let ast = parse_src("m = module(x, y = 2) { cube(x); translate([y, 0, 0]) children(); };");
    let l = rhs_of!(ModuleLiteral, ast);
    assert_eq!(l.decl.parameters.len(), 2);
    assert_eq!(l.decl.parameters[1].name.name, "y");
    assert_eq!(l.decl.children.len(), 2);
}

#[test]
fn ModuleLiteral__NeedsBraces() {
    assert!(try_parse("m = module(x) cube(x);").is_err());
    parse_src("m = module() {};");
    parse_src("apply(module(s) { cube(s); }, 3);");
}

#[test]
fn ModuleLiteral__IsNotHoistedAsAModule() {
    // Its nameless declaration must not land in any scope.
    let ast = parse_src("m = module() { cube(1); };");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_module("").is_none());
}

#[test]
fn ModuleLiteral__BodySeesItsParametersAndTheEnclosingScope() {
    let ast = parse_src("k = 1; m = module(x) { y = x + k; cube(y); };");
    let scope = build_scopes(&ast);
    let l = cast!(ModuleLiteral, cast!(Assignment, ast[1]).expr);
    let s = scope_of(&scope, &l.decl.children[1]);
    assert!(s.lookup_variable("x").is_some());
    assert!(s.lookup_variable("y").is_some());
    assert!(s.lookup_variable("k").is_some());
}

#[test]
fn ModuleLiteral__RoundTrips() {
    let ast = parse_src("m = module(x) { cube(x); sphere(x); };");
    let s = ast[0].to_string();
    assert_eq!(s, "m = module(x) { cube(x); sphere(x); }");
    rhs_of!(ModuleLiteral, parse_src(format!("{s};")));
    let back = ast_from_json_string(&ast_to_json_string(&ast, true, 2)).unwrap();
    let l = rhs_of!(ModuleLiteral, back);
    assert_eq!(l.decl.children.len(), 2);
    let out = to_openscad(&ast, 4);
    let reparsed = parse_src(out);
    let p = rhs_of!(ModuleLiteral, reparsed);
    assert_eq!(p.decl.children.len(), 2);
}

// `lib.mod.shape(10);`: a module call on a member (#1190). `name` is the
// member key and `receiver` the object it is read from.

#[test]
fn MemberModularCall__ParsesADottedChain() {
    let ast = parse_src("lib.mod.shape(10) cube(1);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.name.name, "shape");
    assert_eq!(c.arguments.len(), 1);
    assert_eq!(c.children.len(), 1);
    let m = cast!(PrimaryMember, c.receiver);
    assert_eq!(m.member.name, "mod");
    let root = cast!(Identifier, m.left);
    assert_eq!(root.name, "lib");
}

#[test]
fn MemberModularCall__OneDot() {
    let ast = parse_src("o.draw();");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.name.name, "draw");
    assert!(is!(Identifier, c.receiver));
}

#[test]
fn MemberModularCall__PlainCallHasNoReceiver() {
    let ast = parse_src("cube(1);");
    assert!(cast!(ModularCall, ast[0]).receiver.is_none());
}

#[test]
fn MemberModularCall__NamesOnly() {
    assert!(try_parse("f().g();").is_err());
    assert!(try_parse("a[0].g();").is_err());
    parse_src("module m() { a.b.c(); } if (x) o.p(); else o.q(); for (i = [1:2]) lib.box(i); #o.p();");
}

#[test]
fn MemberModularCall__AssignmentsStillParse() {
    parse_src("x = lib.val.UP; y = lib.fn.f(1); lib.mod.box(1);");
}

#[test]
fn MemberModularCall__RoundTrips() {
    let ast = parse_src("lib.mod.shape(10) cube(1);");
    assert_eq!(ast[0].to_string(), "lib.mod.shape(10) cube(1)");
    for back in [ast_from_json_string(&ast_to_json_string(&ast, true, 2)).unwrap(), parse_src(to_openscad(&ast, 4))] {
        let c = cast!(ModularCall, back[0]);
        assert_eq!(c.name.name, "shape");
        assert!(is!(PrimaryMember, c.receiver));
    }
    assert_eq!(to_openscad(&ast, 4), to_openscad(&parse_src(to_openscad(&ast, 4)), 4));
}
