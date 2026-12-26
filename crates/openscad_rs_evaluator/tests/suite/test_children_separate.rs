use crate::common::*;

// children(separate=true) -- hand the forwarded children to the enclosing
// union/difference/intersection as SEPARATE operands instead of as the one
// grouped operand a statement normally contributes.
//
// Every test runs under BOTH engines. That is the standing rule in this
// repo, and here it is load-bearing rather than ceremonial: "group_sizes"
// is built in completely separate code per engine (resolveCsg in
// booleans.cpp vs Op::CsgGroupEnd in bytecode_vm.cpp), and the splice
// itself has three call sites across the two.

fn total_volume(bodies: &[ColoredBody]) -> f64 {
    bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum()
}

// One big cube with two small cubes fully INSIDE it, disjoint from each
// other. Deliberate: the two subtrahends contribute nothing to a union, so
// the union answer (125000) and each partially-wrong grouping (124000) are
// all numerically distinct from the right one (123000). Overlapping shapes
// would have made several wrong answers land on the same number.
const K_THREE_CHILDREN: &str = "{ cube(50, center=true);  translate([-15,0,0]) cube(10, center=true);  translate([ 15,0,0]) cube(10, center=true); }";

const K_CUBE: f64 = 125000.0;   // 50^3
const K_SMALL: f64 = 1000.0;    // 10^3

// -- The feature ----------------------------------------------------------

#[test]
fn ChildrenSeparate__DifferenceSubtractsEachForwardedChild() {
    let e = eval_src(&("module frame() { difference() children(separate=true); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    assert_near!(total_volume(&e.bodies), K_CUBE - 2.0 * K_SMALL, 1e-6);
}

#[test]
fn ChildrenSeparate__MatchesTheHandWrittenDifference() {
    // The oracle: the same shape spelled out. These must agree exactly --
    // that is the whole claim of the feature.
    let sep = eval_src(&("module frame() { difference() children(separate=true); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    let hand = eval_src(&("difference() ".to_owned() + K_THREE_CHILDREN));
    assert_near!(total_volume(&sep.bodies), total_volume(&hand.bodies), 1e-6);
}

#[test]
fn ChildrenSeparate__WithoutTheFlagNothingChanges() {
    // Pins the default. A regression here means every existing script that
    // forwards children through a difference() silently changed meaning.
    let e = eval_src(&("module frame() { difference() children(); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    assert_near!(total_volume(&e.bodies), K_CUBE, 1e-6);
}

#[test]
fn ChildrenSeparate__IntersectionIntersectsEachForwardedChild() {
    // The case with no workaround at all: for difference, A-(B|C) == A-B-C,
    // so a union of the subtrahends happens to be right. For intersection
    // it is not -- A&(B|C) != A&B&C.
    let kids = "{ cube([10,10,10]); translate([5,0,0]) cube([10,10,10]); }";
    let sep = eval_src(&("module m() { intersection() children(separate=true); }\nm() ".to_owned() + kids));
    let off = eval_src(&("module m() { intersection() children(); }\nm() ".to_owned() + kids));
    assert_near!(total_volume(&sep.bodies), 500.0, 1e-6);   // the overlap
    assert_near!(total_volume(&off.bodies), 1500.0, 1e-6);  // the union
}

#[test]
fn ChildrenSeparate__HonorsAnIndexSelection() {
    // The 4th child would change the volume visibly if the selection leaked.
    let e = eval_src("module frame() { difference() children([0:2], separate=true); }\nframe() { cube(50, center=true);          translate([-15,0,0]) cube(10, center=true);          translate([ 15,0,0]) cube(10, center=true);          translate([  0,0,0]) cube(20, center=true); }");
    assert_near!(total_volume(&e.bodies), K_CUBE - 2.0 * K_SMALL, 1e-6);
}

// -- Tree shape: the mechanism itself -------------------------------------

#[test]
fn ChildrenSeparate__SplicesInsteadOfWrappingAndSplitsGroupSizes() {
    let e = eval_src(&("module frame() { difference() children(separate=true); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    assert_eq!(e.tree.len(), 1);
    let diff = &e.tree[0];
    assert_eq!(diff.kind, "difference");
    // The grouping wrapper would hide the marks from the group walk, so
    // it must not be there: three children, three groups of one.
    assert_eq!(diff.children.len(), 3);
    for c in &diff.children {
        assert_ne!(c.kind, "union");
    }
    let sizes = as_list(&diff.params["group_sizes"]);
    assert_eq!(sizes.len(), 3);
    for s in sizes {
        assert_eq!(as_num(s), 1.0);
    }
}

#[test]
fn ChildrenSeparate__WithoutTheFlagStillWrapsIntoOneGroup() {
    let e = eval_src(&("module frame() { difference() children(); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    assert_eq!(e.tree.len(), 1);
    let diff = &e.tree[0];
    assert_eq!(diff.children.len(), 1);
    assert_eq!(diff.children[0].kind, "union");
    assert!(diff.children[0].is_group);
    let sizes = as_list(&diff.params["group_sizes"]);
    assert_eq!(sizes.len(), 1);
    assert_eq!(sizes[0].as_num().unwrap(), 1.0);
}

// -- Degradation: it must not leak ----------------------------------------

#[test]
fn ChildrenSeparate__UnderATransformDegradesToOneOperand() {
    // The children land in translate()'s own frame, so difference() sees the
    // single translate node. Nothing to separate -- the union is correct.
    let e = eval_src(&("module frame() { difference() translate([0,0,0]) children(separate=true); }\nframe() ".to_owned() + K_THREE_CHILDREN));
    assert_near!(total_volume(&e.bodies), K_CUBE, 1e-6);
}

#[test]
fn ChildrenSeparate__DoesNotAffectALaterUnrelatedDifference() {
    // A separated splice under a non-CSG parent must not colour the grouping
    // of a difference() elsewhere in the same evaluation -- including one
    // whose first statement happens to produce the same number of nodes.
    let e = eval_src("module m() { translate([200,0,0]) children(separate=true); }\nm() { cube(1); cube(2); cube(3); }\ndifference() { cube(50, center=true); translate([-15,0,0]) cube(10, center=true); }");
    // 1 + 8 + 27 from the spliced group, plus a normal difference.
    assert_near!(total_volume(&e.bodies), 36.0 + K_CUBE - K_SMALL, 1e-6);
}

#[test]
fn ChildrenSeparate__StopsAtAUserModuleBoundary() {
    // separate=true applies to the operator enclosing THAT children() call,
    // not to whatever encloses the module the call sits in. pass() is its
    // own shape; that it forwards its children separately is its business,
    // and difference() outside it still sees one operand.
    //
    // Mechanically: a user module's splice wraps its children as usual,
    // which hides the marks from the group walk. Only the children() call's
    // own splice honours them (spliceModuleChildren's honorSeparateMarks).
    let e = eval_src(&("module pass() { children(separate=true); }\ndifference() pass() ".to_owned() + K_THREE_CHILDREN));
    assert_near!(total_volume(&e.bodies), K_CUBE, 1e-6);
}

#[test]
fn ChildrenSeparate__StillWorksInsideTheModuleThatAsksForIt() {
    // The other half of the boundary rule: a module that puts the operator
    // and the children(separate=true) call together still works, however
    // deeply that module is itself nested.
    let e = eval_src("module frame() { difference() children(separate=true); }\nmodule outer() { frame() { cube(50, center=true);                           translate([-15,0,0]) cube(10, center=true);                           translate([ 15,0,0]) cube(10, center=true); } }\nouter();");
    assert_near!(total_volume(&e.bodies), K_CUBE - 2.0 * K_SMALL, 1e-6);
}

// -- Degenerate cases -----------------------------------------------------

#[test]
fn ChildrenSeparate__OneChildIsASilentNoOp() {
    let e = eval_src("module frame() { difference() children(separate=true); }\nframe() { cube(3); }");
    let warnings = e.messages();
    assert_near!(total_volume(&e.bodies), 27.0, 1e-6);
    assert!(warnings.is_empty());
}

#[test]
fn ChildrenSeparate__NoChildrenIsASilentNoOp() {
    let e = eval_src("module frame() { difference() children(separate=true); }\nframe();");
    let warnings = e.messages();
    assert!(e.bodies.is_empty());
    assert!(warnings.is_empty());
}

#[test]
fn ChildrenSeparate__LeavesUnionAndHullUnchanged() {
    // union() gives the same geometry either way, and hull()/minkowski()
    // read bodies rather than groups -- the wrapper they used to receive was
    // plain concatenation, so they already saw the children separately.
    // This is the executable form of that claim.
    for op in ["union", "hull"] {
        let a = eval_src(&format!("module m() {{ {op}() children(separate=true); }}
m() {K_THREE_CHILDREN}"));
        let b = eval_src(&format!("module m() {{ {op}() children(); }}
m() {K_THREE_CHILDREN}"));
        assert_near!(total_volume(&a.bodies), total_volume(&b.bodies), 1e-6);
    }
}

// -- The argument itself --------------------------------------------------

#[test]
fn ChildrenSeparate__TheArgumentIsAccepted() {
    let warnings = eval_src("module m() { children(separate=true); }\nm() { cube(1); cube(2); }").messages();
    assert!(warnings.is_empty());
}

#[test]
fn ChildrenSeparate__AMisspelledArgumentStillWarnsUnderBothEngines() {
    // Op::CallChildren did not call warnUnexpectedBuiltinArgs, so a typo was
    // silent on the compiled path only. That gap is why this test can exist.
    let warnings = eval_src("module m() { children(seperate=true); }\nm() { cube(1); cube(2); }").messages();
    let mut found = false;
    for w in warnings {
        if w.contains("seperate") { found = true; }
    }
    assert!(found);
}

#[test]
fn ChildrenSeparate__AcceptsThePositionalSecondArgument() {
    // Adding "separate" to the builtin's parameter list already silences the
    // "Too many unnamed arguments" warning for this shape, so it must be
    // read rather than silently ignored.
    let e = eval_src("module frame() { difference() children([0:2], true); }\nframe() { cube(50, center=true);          translate([-15,0,0]) cube(10, center=true);          translate([ 15,0,0]) cube(10, center=true); }");
    assert_near!(total_volume(&e.bodies), K_CUBE - 2.0 * K_SMALL, 1e-6);
}

// -- Statement-level splicing ---------------------------------------------
//
// separate=true expands the forward into one real `children(k)` statement
// per child at the call site. These pin the consequences of that, which is
// everything the feature actually is.

fn echoes_from(src: &str) -> Vec<String> {
    let out = eval_src(src).messages();
    return out;
}

#[test]
fn ChildrenSeparate__ForwardedChildrenBecomeCountableStatements() {
    // The divergence from OpenSCAD, stated as a test: $children counts child
    // STATEMENTS, and a separating forward now IS several of them. Every
    // other shape keeps counting exactly as OpenSCAD does -- verified
    // against the reference binary, which reports 1/1/2/1 here.
    let e = echoes_from(
        "module inner() { echo($children); }\nmodule plain() { inner() { children([0:2]); }; }\nmodule sep()   { inner() { children([0:2], separate=true); }; }\nmodule mixed() { inner() { cube(1); children([0:1], separate=true); }; }\nplain() { cube(1); cube(2); cube(3); }\nsep()   { cube(1); cube(2); cube(3); }\nmixed() { cube(1); cube(2); cube(3); }\ninner() { for (i=[0:9]) cube(1); }\n");
    assert_eq!(e.len(), 4);
    assert!(e[0].contains("1"));   // a forward is one statement
    assert!(e[1].contains("3"));     // <- the divergence
    assert!(e[2].contains("3"));   // 1 written + 2 spliced
    assert!(e[3].contains("1"));
}

#[test]
fn ChildrenSeparate__SplicedChildrenAreIndexableIndividually() {
    // If they count as statements they must also index as statements.
    let e = eval_src("module pick1() { children(1); }\nmodule fwd()   { pick1() { children([0:2], separate=true); }; }\nfwd() { cube(1); cube(10); cube(100); }");
    assert_near!(total_volume(&e.bodies), 1000.0, 1e-6);  // the middle one
}

#[test]
fn ChildrenSeparate__OneStatementStaysOneOperandHoweverManyBodiesItMakes() {
    // The bug that motivated the redesign. A `for` child is ONE statement, so
    // it is ONE operand -- the same "statements, not bodies" rule that lets
    // BOSL2's attachable() return parent+attachments as a single operand.
    // The old per-body marking made it three, so the first cube alone became
    // the positive operand and the volume came out 875 instead of 2875.
    let kids = "{ for (i=[0:2]) translate([i*20,0,0]) cube(10); cube(5); }";
    let sep = eval_src(&("module m() { difference() children(separate=true); }\nm() ".to_owned() + kids));
    let hand = eval_src(&("difference() ".to_owned() + kids));
    assert_near!(total_volume(&sep.bodies), 2875.0, 1e-6);
    assert_near!(total_volume(&sep.bodies), total_volume(&hand.bodies), 1e-6);
}

#[test]
fn ChildrenSeparate__SelectingNothingContributesNoStatements() {
    // A forward that picks nothing expands to zero statements, so the block
    // can hold FEWER statements than it has lines. Deliberate: the count has
    // to describe what is really there for indexing to stay honest.
    // A parent with no children at all, so the forward selects nothing
    // without also warning about anything -- echoesFrom sees warnings
    // too, and a backwards range would have put one first.
    let e = echoes_from(
        "module inner() { echo($children); }\nmodule outer() { inner() { cube(1); children(separate=true); }; }\nouter();\n");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("1"));
}

#[test]
fn ChildrenSeparate__SurvivesARecursiveForward() {
    // The shape the whole redesign exists for: a module forwarding "all the
    // rest" to itself. It only terminates correctly because $children sees
    // the spliced members, so each level really does peel one child off.
    let e = echoes_from(
        "module peel() {\n    echo($children);\n    if ($children > 1) peel() { children([1:$children-1], separate=true); }\n}\npeel() { cube(1); cube(2); cube(3); cube(4); }\n");
    assert_eq!(e.len(), 4);   // 4, 3, 2, 1 -- one per level
    for i in 0..4 {
        assert!(e[i].contains(&(4 - i).to_string()));
    }
}

#[test]
fn ChildrenSeparate__ASeparatingForwardInsideALoopStillGroupsPerStatement() {
    // Exercises Op::CsgGroupChildren's own loop:
    // the expansion happens per evaluation, inside a construct that is
    // itself transparent in the CSG tree.
    let e = eval_src("module m() { difference() { children(0); children([1:2], separate=true); } }\nm() { cube(50, center=true);      translate([-15,0,0]) cube(10, center=true);      translate([ 15,0,0]) cube(10, center=true); }");
    assert_near!(total_volume(&e.bodies), 125000.0 - 2000.0, 1e-6);
}
