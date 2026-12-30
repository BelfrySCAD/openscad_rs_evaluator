use crate::common::*;
use manifold_rust::linalg::{cross, length, Vec3};
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::export::{mixed_dimension_warnings, split_bodies_for_export};
use std::collections::{BTreeSet, HashSet};

const PI_15: f64 = 3.14159265358979;

fn cube_at(size: [f64; 3], at: [f64; 3]) -> Solid {
    Manifold::cube(Vec3::new(size[0], size[1], size[2]), false).translate(Vec3::new(at[0], at[1], at[2])).into()
}
fn draws_a_solid(e: &Evaluated) -> bool {
    e.bodies.iter().any(|b| b.body.as_ref().is_some_and(|b| !b.is_empty()))
}
fn has_role(e: &Evaluated, role: BodyRole) -> usize {
    e.bodies.iter().filter(|b| b.role == role).count()
}

// -- difference / intersection -------------------------------------------

#[test]
fn Difference__SubtractsInnerCubeVolume() {
    // Outer [0,2]^3 (vol 8) minus an inner cube fully inside it, [0.5,1.5]^3
    // (vol 1) -> 7.
    let e = eval_src("difference() { cube(2); translate([0.5,0.5,0.5]) cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 7.0, 1e-6);
}

#[test]
fn Difference__MultipleBodiesInFirstStatementFormOnePositiveOperand() {
    // Two disjoint cubes as the FIRST statement's combined bodies (unioned
    // together, vol 16) minus a third cube overlapping only the first one
    // by 1 -- a flat (non-grouped) evaluation would instead treat the
    // second cube as a subtractor of the first, giving the wrong volume.
    let e = eval_src("difference() {  union() { cube(2); translate([10,0,0]) cube(2); }  translate([1,0,0]) cube(2);}");
    assert_eq!(e.bodies.len(), 1);
    // 16 - overlap(1*2*2=4) = 12
    assert_near!(e.bodies[0].solid().volume(), 12.0, 1e-6);
}

#[test]
fn Intersection__KeepsOnlyOverlappingVolume() {
    let e = eval_src("intersection() { cube(2); translate([1,1,1]) cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-6);
}

#[test]
fn Intersection__ADisabledStatementIsNotAnOperandAtAll() {
    // `*cube(1)` produces no CSGNode, so it is not an operand -- the
    // intersection has one child and returns it. This used to assert an
    // EMPTY result on the reasoning that a statement contributing no bodies
    // is "intersection with nothing"; checking against OpenSCAD showed that
    // is wrong (it gives volume 8, the cube(2)), and the same mistake is
    // what made BOSL2's hirth() render nothing at all: its geometry is
    // `intersection(){ ...; if (crop) tube(...); }` and crop defaults false.
    let e = eval_src("intersection() { cube(2); *cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn Intersection__AnUntakenIfIsNotAnOperandEither() {
    // The reported case, reduced. Verified against OpenSCAD: volume 1000.
    let e = eval_src("intersection() { cube(10); if (false) sphere(6); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-6);
}

#[test]
fn Intersection__EmptyStatementsFollowTheReferenceExactly() {
    // Every row checked against OpenSCAD, not reasoned about. The rule that
    // falls out: a module instantiation or a loop builds a node whatever it
    // contains, so an empty one is an empty operand and annihilates; an
    // `if` with no branch taken, a bare block and a `*`-disabled statement
    // build no node at all and are not operands. An `if` that takes a
    // branch is one, whatever the branch draws.
    let cases = [
        ("if (false) sphere(6);",            true),
        ("if (true) { }",                    false),
        ("if (true) if (false) sphere(6);",  false),
        ("if (true) { x = 1; }",             false),
        ("if (false) sphere(6); else { }",   false),
        ("if (false) sphere(6); else if (false) sphere(6);", false),
        ("{ if (false) sphere(6); }",        true),
        ("{ }",                              true),
        ("*cube(1);",                        true),
        ("for (i = [1:0]) sphere(6);",       false),
        ("union() { }",                      false),
        ("group() { }",                      false),
        ("let(x = 1) { }",                   false),
        ("#union() { }",                     false),
    ];
    // Each at top level and inside a module body.
    for wrap in ["%s", "module w() { %s } w();"] {
        for (stmt, keeps_the_cube) in cases {
            let inner = format!("intersection() {{ cube(10, center=true); {stmt} }}");
            let e = eval_src(&wrap.replace("%s", &inner));
            if keeps_the_cube {
            assert_eq!(e.bodies.len(), 1);
                assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-6);
            } else {
                assert!(!draws_a_solid(&e), "{stmt}");
            }
        }
    }
}

#[test]
fn Intersection__BOSL2PartitionShowsOnlyTheHalfItsChildDraws() {
    // partition()'s own shape: `intersection() { if ($children>0)
    // children(); mask }`, once per half. A child drawing nothing for one
    // half must empty that half, not leave its mask behind -- which is what
    // `partition() if ($idx==0) cylinder(...)` drew. Verified against
    // OpenSCAD: only the cube's own volume.
    let e = eval_src(
        "module m() { intersection() { if ($children > 0) children(); cube(10); } }m() if (false) sphere(5);");
    assert!(!draws_a_solid(&e));
}

#[test]
fn Intersection__AnEmptyUserModuleIsStillAnOperand() {
    // The reference builds a node for a module instantiation whatever the
    // module's body does, so calling one that draws nothing empties the
    // intersection. Verified against OpenSCAD (writes no STL).
    let e = eval_src("module m() { } intersection() { cube(10); m(); }");
    assert!(!draws_a_solid(&e));
}

#[test]
fn Intersection__AnEmptyForLoopIsStillAnOperand() {
    // The one empty statement that DOES annihilate: the reference builds a
    // group node for a for-loop however many times it iterates, so an empty
    // one is an empty operand. Verified against OpenSCAD, which writes no
    // STL at all for this.
    let e = eval_src("intersection() { cube(10); for (i = [1:0]) sphere(6); }");
    assert!(e.bodies.is_empty());
}

#[test]
fn Union__NoChildrenIsEmpty() {
    let e = eval_src("union();");
    assert!(e.bodies.is_empty());
}

#[test]
fn Union__SingleChildPassesThroughUnchanged() {
    let e = eval_src("union() { cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn Union__MultipleBodiesInFirstStatementAllSurvive() {
    // Same "a statement can itself contribute multiple bodies" shape as
    // Difference's own regression test above, but for union() -- both
    // disjoint cubes from the first statement's own union() must appear in
    // the outer union's result, not just the first one.
    let e = eval_src("union() {  union() { cube(2); translate([10,0,0]) cube(2); }  translate([1,0,0]) cube(2);}");
    assert_eq!(e.bodies.len(), 1);
    // [0,2]+[1,3] unioned = [0,3] (vol 3*2*2=12), plus disjoint [10,12] (vol 8) -> 20.
    assert_near!(e.bodies[0].solid().volume(), 20.0, 1e-6);
}

#[test]
fn Intersection__ADisabledFirstStatementLetsTheNextOneLead() {
    // Verified against OpenSCAD: volume 8, not empty.
    let e = eval_src("intersection() { *cube(10); cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn Difference__ADisabledFirstStatementLetsTheNextOneBecomeTheBase() {
    // Verified against OpenSCAD: volume 8 -- cube(2) becomes the base
    // rather than the difference collapsing to nothing.
    let e = eval_src("difference() { *cube(10); cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn Difference__EmptySubtractorLeavesBaseUnchanged() {
    let e = eval_src("difference() { cube(4); *cube(10); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 64.0, 1e-6);
}

#[test]
fn Union__OneInvalidOperandDoesNotDiscardValidSiblings() {
    // Regression: Manifold's own `+` propagates a non-NoError Status()
    // (e.g. NonFiniteVertex, from a degenerate NaN-vertex polyhedron here --
    // in the wild, from an accumulated transform deep in an unrelated
    // ancestor's own positioning math) onto the WHOLE combined result
    // instead of treating the bad operand as a no-op contributor. Before
    // filtering invalid operands out in generateCsg, a single bad part
    // anywhere in a many-operand union() silently discarded every valid
    // sibling too -- found via a real user project (snappy-reprap) where
    // this zeroed out an entire ~65-part extruder assembly with no warning.
    let e = eval_src("union() {  polyhedron(points=[[0,0,0],[2,0,0],[0,2,0],[0/0,0,2]],             faces=[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);  translate([10,0,0]) cube(2);}");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6); // just the valid cube -- the NaN polyhedron is dropped, not fatal
}

// -- 2D-native boolean CSG (union/difference/intersection applied directly
// to 2D children, not mediated through linear_extrude()) -----------------

#[test]
fn TwoDeeBoolean__UnionOfTwoOverlappingCircles() {
    let e = eval_src("union() { circle(2, $fn=64); translate([1,0]) circle(2, $fn=64); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let single_circle = PI_15 * 2.0 * 2.0;
    // Union of two overlapping same-size circles is strictly less than the
    // sum of their areas but strictly more than either alone.
    assert!(e.bodies[0].flat().area() > single_circle);
    assert!(e.bodies[0].flat().area() < single_circle * 2.0);
}

#[test]
fn TwoDeeBoolean__DifferenceSubtractsCircleFromSquare() {
    // square(4, center=true) spans [-2,2]^2; circle(r=1) at the origin is
    // fully inside it, so the whole disc is removed.
    let e = eval_src("difference() { square(4, center=true); circle(1, $fn=64); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let circle_area = PI_15 * 1.0 * 1.0;
    assert_near!(e.bodies[0].flat().area(), 16.0 - circle_area, 0.05);
}

#[test]
fn TwoDeeBoolean__IntersectionOfSquareAndCircle() {
    // square(4, center=true) spans [-2,2]^2; a circle(r=2) at the origin is
    // fully inside it too, so the intersection is the whole disc.
    let e = eval_src("intersection() { square(4, center=true); circle(2, $fn=64); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let circle_area = PI_15 * 2.0 * 2.0;
    assert_near!(e.bodies[0].flat().area(), circle_area, 0.05);
}

#[test]
fn TwoDeeBoolean__ResultCanBeExtrudedAfterward() {
    let e = eval_src("linear_extrude(height=3) union() { circle(2, $fn=32); translate([1,0]) circle(2, $fn=32); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.z - bbox.min.z, 3.0, 1e-6);
}

// -- modifiers (#/%/!/*) --------------------------------------------------

#[test]
fn Modifiers__DisableProducesNoGeometryAndNoCsgNode() {
    let e = eval_src("*cube(1); cube(2);");
    assert_eq!(e.tree.len(), 1); // only cube(2) got a tree node at all
    assert_eq!(e.tree[0].kind, "cube");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9); // cube(2)
}

#[test]
fn Modifiers__HighlightTagsRoleButKeepsGeometry() {
    let e = eval_src("#cube(2);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].role, BodyRole::Highlight);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
}

#[test]
fn Modifiers__BackgroundIsExcludedFromBooleanMergeButStillReturned() {
    let e = eval_src("difference() { cube(2); %translate([0.5,0.5,0.5]) cube(1); }");
    assert_eq!(e.bodies.len(), 2);
    let unaltered = |b: &ColoredBody| b.role == BodyRole::Normal && (b.solid().volume() - 8.0).abs() < 1e-6;
    assert!(e.bodies.iter().any(unaltered)); // the %-tagged cube was never subtracted
    assert!(has_role(&e, BodyRole::Background) > 0);
}

#[test]
fn Modifiers__TopLevelShowOnlyLeavesNothingButItsOwnSubtree() {
    let e = evaluate_src("!cube(1); cube(2); #cube(3);");
    // `!` makes its subtree the whole model, so both siblings go -- the
    // highlighted one included. This test previously expected cube(3) to
    // survive on the strength of its role; the reference implementation
    // renders only cube(1) here (checked against 2021.01).
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].role, BodyRole::ShowOnly);
    assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
}

// The reason a body-role filter could not do this: by the time a body is
// tagged, every operation wrapped around it has already been applied.
#[test]
fn Modifiers__ShowOnlyDiscardsTheOperationsWrappedAroundIt() {
    let moved = evaluate_src("translate([50,0,0]) !cube(5);");
    assert_eq!(moved.bodies.len(), 1);
    let bounds = moved.bodies[0].solid().bounding_box();
    assert_near!(bounds.min.x, 0.0, 1e-9);
    assert_near!(bounds.max.x, 5.0, 1e-9);
}

// The case that prompted this: an extrude is an ancestor like any other,
// so what is left is the 2D circle rather than the cylinder.
#[test]
fn Modifiers__ShowOnlyInsideAnExtrudeLeavesTheProfile() {
    let e = evaluate_src("linear_extrude(height=10) !circle(10);");
    assert_eq!(e.bodies.len(), 1);
    // What survives is 2D: a section, not a solid. Extruding it is what
    // the discarded ancestor would have done.
    assert!(e.bodies[0].section.is_some());
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.max.x, 10.0, 0.1);
    assert_near!(bounds.min.x, -10.0, 0.1);
}

#[test]
fn Modifiers__MoreThanOneShowOnlyTakesTheFirstAndWarns() {
    let e = evaluate_src("translate([50,0,0]) !cube(5);\n!sphere(3);");
    assert_eq!(e.bodies.len(), 1);
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.max.x, 5.0, 1e-9);
    assert!(e.said("More than one Root Modifier"));
}

// BelfrySCAD #912: a `#` operand inside a `!` subtree. The cut still
// happens, and the operand's drawing-only copy stays a HighlightGhost --
// stamped ShowOnly, it was drawn as solid, standing out of the part.
#[test]
fn Modifiers__ShowOnlyKeepsAHighlightedOperandsGhost() {
    let e = evaluate_src(
        "module M() difference() { cube(10); translate([5,5,-5]) #cylinder(h=20, r=2, $fn=16); }\n!M();");
    assert_eq!(e.bodies.len(), 2);
    let solid = e.bodies.iter().find(|b| b.role == BodyRole::ShowOnly).unwrap();
    assert!(e.bodies.iter().any(|b| b.role == BodyRole::HighlightGhost));
    assert!(solid.solid().volume() < 1000.0 - 40.0);
}

// As in OpenSCAD: inside the `!`, `%` and `#` keep their looks; outside it,
// nothing survives.
#[test]
fn Modifiers__ShowOnlyKeepsBackgroundAndHighlightInsideIt() {
    let e = evaluate_src(
        "!union() { cube(10); %translate([15,0,0]) cube(10); #translate([0,15,0]) cube(10); }\ntranslate([-20,0,0]) cube(5);");
    assert_eq!(has_role(&e, BodyRole::Background), 1);
    // A `#` union operand is merged into the solid and drawn by its red copy.
    assert_eq!(has_role(&e, BodyRole::HighlightGhost), 1);
    assert_eq!(has_role(&e, BodyRole::ShowOnly), 1);
    assert_eq!(e.bodies.len(), 3);
}

#[test]
fn Modifiers__NoShowOnlyMeansAllRolesPassThrough() {
    let e = evaluate_src("%cube(1); cube(2);");
    assert_eq!(e.bodies.len(), 2);
}

// -- polyhedron face triangulation ---------------------------------------

// An L-shaped prism: its top and bottom are 6-gons with one reflex corner.
// Fan-triangulating a concave face lays triangles outside the polygon and
// winds some of them inside out, so the solid comes out the wrong size --
// which is how BOSL2's nurbs_sheet() end caps ended up covering 281% of
// their own area with 15 of 32 triangles reversed.
// A U: vertex 0 cannot see the far arm, so a fan anchored there lays
// triangles across the notch, outside the solid. (An L is not enough on
// its own -- it happens to be star-shaped from its first vertex, so even
// a fan triangulates it correctly, which is why the volume check below
// needs this shape too.)
const U_PRISM: &str = r#"
pts = [[0,0],[3,0],[3,3],[2,3],[2,1],[1,1],[1,3],[0,3]];
polyhedron(
  points = concat([for (p=pts) [p[0],p[1],0]], [for (p=pts) [p[0],p[1],1]]),
  faces = concat(
    [[for (i=[0:len(pts)-1]) i]],
    [[for (i=[len(pts)-1:-1:0]) i+len(pts)]],
    [for (i=[0:len(pts)-1]) [i, i+len(pts), (i+1)%len(pts)+len(pts), (i+1)%len(pts)]]
  )
);
"#;

const L_PRISM: &str = r#"
polyhedron(
    points = [
        [0,0,0], [2,0,0], [2,1,0], [1,1,0], [1,2,0], [0,2,0],
        [0,0,1], [2,0,1], [2,1,1], [1,1,1], [1,2,1], [0,2,1]
    ],
    faces = [
        [0,1,2,3,4,5],
        [11,10,9,8,7,6],
        [0,6,7,1], [1,7,8,2], [2,8,9,3],
        [3,9,10,4], [4,10,11,5], [5,11,6,0]
    ]
);
"#;

#[test]
fn PolyhedronFaces__AConcaveFaceGivesTheRightVolume() {
    let e = evaluate_src(L_PRISM);
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    // The L is 3 square units, extruded 1 high.
    assert_near!(e.bodies[0].solid().volume(), 3.0, 1e-9);
}

#[test]
fn PolyhedronFaces__AConcaveFaceGivesTheRightSurfaceArea() {
    let e = evaluate_src(L_PRISM);
    assert_eq!(e.bodies.len(), 1);
    // 2 x 3 for the ends, plus a perimeter of 8 x height 1.
    assert_near!(e.bodies[0].solid().surface_area(), 14.0, 1e-9);
}

#[test]
fn PolyhedronFaces__EachFaceBecomesExactlyNMinusTwoTriangles() {
    let e = evaluate_src(L_PRISM);
    assert_eq!(e.bodies.len(), 1);
    // Two 6-gons (4 each) and six quads (2 each).
    let mesh = e.bodies[0].solid().get_mesh_gl(-1);
    assert_eq!(mesh.tri_verts.len() / 3, 4 + 4 + 6 * 2);
}

// A convex face has to keep working, and a triangle must not be disturbed.
#[test]
fn PolyhedronFaces__AFaceWithAnUnseeableCornerGivesTheRightVolume() {
    let e = evaluate_src(U_PRISM);
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    // 3x3 less the 1x2 notch, one unit high.
    assert_near!(e.bodies[0].solid().volume(), 7.0, 1e-9);
    // Two ends of 7, plus a 16-long perimeter one unit high.
    assert_near!(e.bodies[0].solid().surface_area(), 30.0, 1e-9);
}

#[test]
fn PolyhedronFaces__AConvexFaceIsUnchanged() {
    let e = evaluate_src("cube(2);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
    assert_near!(e.bodies[0].solid().surface_area(), 24.0, 1e-9);
}

#[test]
fn PolyhedronFaces__ADegenerateFaceDoesNotThrowOrHang() {
    // All points collinear: no plane to project onto. It must fall through
    // rather than spin in the ear-clipping loop.
    let e = evaluate_src(r#"
        polyhedron(points=[[0,0,0],[1,0,0],[2,0,0],[0,0,1]],
                   faces=[[0,1,2],[0,2,3],[0,3,1],[1,3,2]]);
    "#);
    assert_eq!(e.bodies.len(), 1);
}

#[test]
fn PolyhedronFaces__FacesTooLargeForSinglePrecisionAreSplit() {
    // The tessellator works in floats: at 1e25 its products overflow, and it went on for ever.
    for s in ["1e10", "1e25", "1e39", "1e150"] {
        let e = eval_src(&format!("s = {s}; {}", r#"
            L = [[0,0],[2,0],[2,1],[1,1],[1,2],[0,2]];
            r = render() { polyhedron([for (z=[0,1], p=L) [p.x, p.y, z] * s],
                [[0,1,2,3,4,5], [11,10,9,8,7,6], for (i=[0:5]) let(j=(i+1)%6) [i, i+6, j+6, j]]); };
            echo(r.genus, r.dim, len(r.faces), abs(r.boundingbox[1].x / s - 2) < 1e-9);"#));
        assert_eq!(e.messages(), ["ECHO: 0, 3, 20, true"], "{s}");
    }
}

#[test]
fn PolyhedronFaces__AFaceAFewFloatStepsWideIsDrawn() {
    // Between 4 and the float below it: the sweep's margin rounded away, and it never came to an end.
    let e = eval_src(
        "p = [[4-pow(2,-22),4,0],[8,4,0],[8,4-pow(2,-22),0],[0,4,0],[2,3,5]];
        polyhedron(p, [[3,2,1,0],[4,0,1],[4,1,2],[4,2,3],[4,3,0]]);",
    );
    assert_eq!(e.bodies.len(), 1);
    assert!(!e.bodies[0].is_display_only());
    assert_eq!(e.bodies[0].solid().num_tri(), 6);
}

#[test]
fn PolyhedronFaces__AThinFaceFarFromTheOriginKeepsItsSide() {
    // Tetrahedra with one edge split into a face 1e-12 wide, which the tessellator cannot cover.
    // |det| / 6, as OpenSCAD has it.
    let solid = "module v(o,A,B,C,d,e,w) let(m = o + A/2) polyhedron([o,m+w*d,o+A,m+w*e,o+B,o+C], \
                 [[4,2,3,0],[5,0,1,2],[3,2,1,0],[5,4,0],[4,5,2]]);";
    for (args, want) in [
        ("[1e4+12,1e4-18,1e4+4], [-8,2,-14], [-8,16,6], [16,-8,10], [2,0,-1], [1,0,-3], pow(2,-36)", 1376.0 / 6.0),
        ("[1e4+11,1e4+14,1e4-5], [-16,-18,-16], [-12,-10,-10], [14,-8,-4], [1,1,3], [-1,-1,-1], pow(2,-40)", 248.0 / 6.0),
        ("[1e3,1e3,1e3], [14,6,2], [0,20,0], [0,0,20], [0,-1,0], [0,0,1], pow(2,-40)", 5600.0 / 6.0),
    ] {
        let e = eval_src(&format!("{solid} v({args});"));
        assert_eq!(e.bodies.len(), 1);
        assert!(!e.bodies[0].is_display_only());
        assert_near!(e.bodies[0].solid().volume(), want, 1e-6);
    }
}

// -- 2D minkowski ---------------------------------------------------------

// minkowski() used to drop 2D sections on the floor, silently: this
// produced no geometry at all where the reference produces the rounded
// square asked for. Manifold has no 2D Minkowski, so it is built from
// convex pieces and hulls -- see minkowski2d().
#[test]
fn Minkowski2D__RoundsAConvexOutline() {
    let e = evaluate_src(
        "linear_extrude(6) minkowski() { square([30,20], center=true); circle(4, $fn=24); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    // A 30x20 rectangle grown by 4: the rectangle, four 4-wide sides, and
    // the corners adding up to one circle. Times 6 high.
    let expected = (30.0 * 20.0 + 2.0 * 4.0 * (30.0 + 20.0) + std::f64::consts::PI * 16.0) * 6.0;
    assert_near!(e.bodies[0].solid().volume(), expected, expected * 0.01);
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.max.x - bounds.min.x, 38.0, 0.01);
    assert_near!(bounds.max.y - bounds.min.y, 28.0, 0.01);
}

// The case a hull cannot fake: a concave outline has to stay concave.
#[test]
fn Minkowski2D__KeepsAConcaveOutlineConcave() {
    let e = evaluate_src(r#"
        linear_extrude(4) minkowski() {
            polygon([[0,0],[40,0],[40,25],[22,25],[22,12],[0,12]]);
            circle(3, $fn=16);
        }
    "#);
    assert_eq!(e.bodies.len(), 1);
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.max.x - bounds.min.x, 46.0, 0.2);
    assert_near!(bounds.max.y - bounds.min.y, 31.0, 0.2);
    // The notch has to still be a notch. A volume bound is too blunt to
    // say so -- hulling the pieces rather than unioning them lands within
    // 1% of the right answer here -- so probe the hole itself: the L is
    // missing the region x 0..22, y 12..25, and rounding by 3 does not
    // reach anywhere near the middle of it.
    // The probe has to sit inside what a hull WOULD cover and outside the
    // real shape, or it proves nothing: the hull runs from (0,12) to
    // (22,25), and the rounded L stops at y=15 for any x below 22.
    let probe = cube_at([1.0, 1.0, 8.0], [17.0, 17.0, -2.0]);
    assert!(e.bodies[0].solid().intersection(&probe).is_empty());
    // ...while somewhere solid is genuinely solid.
    let inside = cube_at([2.0, 2.0, 8.0], [30.0, 5.0, -2.0]);
    assert!(!(e.bodies[0].solid().intersection(&inside).is_empty()));
}

#[test]
fn Minkowski2D__OneSectionIsHandedBackUnchanged() {
    let e = evaluate_src("linear_extrude(3) minkowski() { square([10,10]); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 300.0, 1e-6);
}

#[test]
fn Minkowski2D__ThreeDStillWorksAndStillWins() {
    let a = evaluate_src("minkowski() { cube([30,20,6], center=true); sphere(3, $fn=12); }");
    assert_eq!(a.bodies.len(), 1);
    assert!(a.bodies[0].solid().volume() > 30.0 * 20.0 * 6.0);
}

// The edge sweep is only valid when the shape being swept is convex and
// contains the origin, and when a third operand is folded rather than
// unioned in. Each of these fails, by a measurable amount, if the
// corresponding step is skipped -- so each is here on its own.

#[test]
fn Minkowski2D__SweepsAConcaveSweeperByItsConvexPieces() {
    // Hulling the sweeper instead of decomposing it computes A (+) hull(B)
    // and comes out at 5092 against the reference's 4992.
    let e = evaluate_src(r#"
        linear_extrude(4) minkowski() {
            polygon([[0,0],[40,0],[40,25],[22,25],[22,12],[0,12]]);
            polygon([[0,0],[8,0],[8,8],[5,8],[5,3],[0,3]]);
        }
    "#);
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 4992.0, 5.0);
}

#[test]
fn Minkowski2D__ASweeperAwayFromTheOriginStillLandsInTheRightPlace() {
    // The identity unions A itself, which only holds when the sweeper
    // contains the origin. Without shifting it there and back, the result
    // keeps an untranslated copy of A and starts at x=0 instead of x=16.
    let e = evaluate_src(r#"
        linear_extrude(4) minkowski() {
            polygon([[0,0],[40,0],[40,25],[22,25],[22,12],[0,12]]);
            translate([20,0]) circle(4, $fn=24);
        }
    "#);
    assert_eq!(e.bodies.len(), 1);
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.min.x, 16.0, 0.2);
    assert_near!(e.bodies[0].solid().volume(), 5120.47, 5.0);
}

#[test]
fn Minkowski2D__ThreeOperandsAreSummedInTurnNotUnioned() {
    // A (+) B (+) C, not A (+) (B union C) -- which would give 3711.
    let e = evaluate_src(
        "linear_extrude(4) minkowski() { square([30,20], center=true); circle(3, $fn=16); square([6,2], center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 4670.21, 5.0);
    let bounds = e.bodies[0].solid().bounding_box();
    assert_near!(bounds.max.x - bounds.min.x, 42.0, 0.2);
}

#[test]
fn Minkowski2D__AShapeWithAHoleHasBothItsContoursSwept() {
    // Only the boundary of the shape being swept along is walked, so a
    // hole is not a special case -- it is another contour.
    let e = evaluate_src(r#"
        linear_extrude(3) minkowski() {
            difference() { square([40,30], center=true); circle(8, $fn=24); }
            circle(2, $fn=16);
        }
    "#);
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 4141.98, 5.0);
    // The hole shrinks by the sweep rather than filling in.
    let probe = cube_at([1.0, 1.0, 6.0], [-0.5, -0.5, -1.0]);
    assert!(e.bodies[0].solid().intersection(&probe).is_empty());
}

// -- fill() ---------------------------------------------------------------
//
// Everything the children enclose together. Each area below was
// checked against OpenSCAD 2026.02.01 by extruding the same shape and
// comparing STL volumes -- the filled cases matched to 0.0000.

#[test]
fn Fill__ClosesAHole() {
    // A 10x10 square with a disc punched out fills back to the solid square.
    let e = eval_src(
        "fill() difference() { square(10, center=true); circle(3, $fn=64); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 100.0, 1e-6);
}

#[test]
fn Fill__MergesOverlappingOutlinesIntoOne() {
    // Two holed squares 4 apart make one 14x10 region.
    let e = eval_src(
        "fill() { difference() { square(10, center=true); circle(3, $fn=64); }         translate([4,0]) difference() { square(10, center=true); circle(3, $fn=64); } }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 140.0, 1e-6);
}

#[test]
fn Fill__NestedOutlinesCollapseToTheOutermost() {
    // A ring inside another ring's hole: everything inside the outer one fills.
    let e = eval_src(
        "fill() { difference() { circle(10, $fn=64); circle(8, $fn=64); }         difference() { circle(6, $fn=64); circle(4, $fn=64); } }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    // The 64-segment polygon approximating r=10, not pi*100 exactly.
    assert_near!(e.bodies[0].flat().area(), 313.6548, 0.01);
}

#[test]
fn Fill__LeavesADisjointRegionDisjoint() {
    // Nothing to fill and nothing to merge -- two separate squares stay two
    // separate squares, total area unchanged.
    let e = eval_src("fill() { square(4); translate([10,0]) square(4); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 32.0, 1e-6);
}

#[test]
fn Fill__HoleLeftOpenToTheOutsideIsNotAHole() {
    // A slot through one wall of the ring: a C, whose inside is a bay.
    let e = eval_src("fill() difference() { square(20); translate([2,2]) square(16); translate([9,-1]) square([2,4]); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 400.0 - 256.0 - 4.0, 1e-6);
}

#[test]
fn Fill__SolidShapeIsUnchanged() {
    let e = eval_src("fill() square(4, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 16.0, 1e-9);
}

#[test]
fn Fill__ThreeDeeChildWarnsAndContributesNothing() {
    let e = eval_src("fill() cube(1);");
    let last_warning = e.last_message();
    assert!(last_warning.contains("fill() not yet implemented for 3D"));
    assert!(e.bodies.is_empty());
}

#[test]
fn Fill__NoChildrenIsEmptyNotAnError() {
    let e = eval_src("fill();");
    assert!(e.bodies.is_empty());
}

fn filled_area(code: &str) -> f64 {
    let e = eval_src(code);
    assert_eq!(e.bodies.len(), 1, "{code}");
    e.bodies[0].flat().area()
}

#[test]
fn Fill__AreasAreOpenScads() {
    // From OpenSCAD 2026.11-RC1.
    let shapes = [
        (400.0, "fill() difference(){square(20);translate([5,5])square(5);}"),
        (400.0, "fill() {difference(){square(20);translate([2,2])square(16);} translate([8,8])square(2);}"),
        (460.0, "fill() {difference(){square(20);translate([5,-1])square([10,16]);} translate([0,-3])square([20,4]);}"),
        (250.0, "fill() difference(){square(20);translate([5,-1])square([10,16]);}"),
        (50.0, "fill() {square(5);translate([5,5])square(5);}"),
        (50.0, "fill() polygon([[0,0],[10,10],[10,0],[0,10]]);"),
        (100.0, "fill() difference(){square(10);polygon([[0,5],[5,2],[5,8]]);}"),
        (100.0, "fill() polygon([[0,0],[10,0],[10,10],[0,10],[2,2],[8,2],[8,8],[2,8]],[[0,1,2,3],[4,5,6,7]]);"),
        (144.0, "fill() difference(){square(12);translate([3,3])square(3);translate([6,6])square(3);}"),
    ];
    for (area, code) in shapes {
        assert_near!(filled_area(code), area, 1e-6);
    }
}

#[test]
fn Fill__AHoleThatOtherChildrenCloseIsFilled() {
    // A U and the bar across its mouth: neither has a hole.
    let u = "difference() { square(10); translate([2,2]) square([6,9]); }";
    assert_near!(filled_area(&format!("fill() {u}")), 100.0 - 48.0, 1e-6);
    assert_near!(filled_area(&format!("fill() {{ {u} translate([0,9]) square([10,1]); }}")), 100.0, 1e-6);
}

#[test]
fn Fill__AHoleThatTouchesTheOutlineIsFilledExceptAtTheTop() {
    // From OpenSCAD 2026.11-RC1. A hole that touches the top side is a part of the outline that Clipper2
    // makes, so it stays open. That is a quirk of OpenSCAD, and kept.
    let shapes = [
        (85.0, "fill() difference(){square(10);polygon([[5,10],[2,5],[8,5]]);}"),
        (100.0, "fill() difference(){square(10);polygon([[10,5],[5,8],[5,2]]);}"),
        (100.0, "fill() difference(){square(10);polygon([[5,0],[8,5],[2,5]]);}"),
        (100.0, "fill() difference(){square(10);polygon([[0,0],[6,3],[3,6]]);}"),
        (100.0, "fill() rotate(37) difference(){square(10);polygon([[0,5],[5,2],[5,8]]);}"),
    ];
    for (area, code) in shapes {
        assert_near!(filled_area(code), area, 1e-6);
    }
}

#[test]
fn Fill__PiecesThatTouchOnlyAtPointsEncloseNothing() {
    // From OpenSCAD 2026.11-RC1: what lies between them is open to the outside.
    let shapes = [
        (4.0, "fill() for (p = [[1,0],[0,1],[2,1],[1,2]]) translate(p) square(1);"),
        (50.0, "fill() difference() { square(10); polygon([[0,5],[5,0],[10,5],[5,10]]); }"),
        (100.0, "fill() {square(5);translate([5,5])square(5);translate([10,0])square(5);translate([5,-5])square(5);}"),
    ];
    for (area, code) in shapes {
        assert_near!(filled_area(code), area, 1e-6);
    }
}

#[test]
fn Fill__ChildrenThatMakeNothingGiveNothingAndNoMessage() {
    for code in [
        "fill();",
        "fill() { }",
        "fill() if (false) square(1);",
        "fill() square(0);",
        "fill() difference() { square(1); square(2); }",
    ] {
        let e = eval_src(code);
        assert!(e.bodies.is_empty(), "{code}");
        assert_eq!(e.messages(), Vec::<String>::new(), "{code}");
    }
}

#[test]
fn Fill__SaysOnceThatItTakesNoSolids() {
    let e = eval_src("\nfill() {\n  cube(1);\n  sphere(2);\n}");
    assert!(e.bodies.is_empty());
    let messages = e.messages();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].starts_with("WARNING: fill() not yet implemented for 3D in file "), "{}", messages[0]);
    assert!(messages[0].contains(", line 2"), "{}", messages[0]);
}

#[test]
fn Fill__AnEmptySolidIsASolidToo() {
    let e = eval_src("fill() cube(0);");
    assert!(e.bodies.is_empty());
    assert_eq!(e.messages().len(), 1);
    assert!(e.said("fill() not yet implemented for 3D"));
}

#[test]
fn Fill__AFlatChildBeforeASolidIsStillFilled() {
    let code = "fill() { difference() { square(4); translate([1,1]) square(1); } cube(9); }";
    assert_near!(filled_area(code), 16.0, 1e-6);
}

#[test]
fn Fill__ArgumentsAreUnexpected() {
    let e = eval_src("fill(1, colour=2) square(3);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].flat().area(), 9.0, 1e-9);
    assert_eq!(e.messages().len(), 2);
    assert!(e.said("Too many unnamed arguments supplied"));
    assert!(e.said("variable \"colour\" not specified as parameter"));
}

#[test]
fn Fill__ChildrenAreAScopeOfTheirOwn() {
    let e = eval_src("a = 1; fill() { a = 3; echo(inside=a); square(a); } echo(after=a);");
    assert_eq!(e.messages(), ["ECHO: inside = 3", "ECHO: after = 1"]);
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].flat().area(), 9.0, 1e-9);
}

#[test]
fn Fill__MarkedChildrenComeAfterTheFilledShapeUnchanged() {
    // Each of them a ring of its own size, so that one filled or left out would show.
    let e = eval_src(
        "module ring(s) difference() { square(s); translate([1,1]) square(1); }\
         fill() { !ring(3); #translate([20,0]) ring(4); %ring(5); ring(10); }");
    let expected = [
        (BodyRole::Normal, 116.0), // the `#` one takes part too
        (BodyRole::Background, 24.0),
        (BodyRole::HighlightGhost, 15.0),
        (BodyRole::ShowOnly, 8.0),
    ];
    assert_eq!(e.bodies.len(), expected.len());
    for (b, (role, area)) in e.bodies.iter().zip(expected) {
        assert_eq!(b.role, role);
        assert_near!(b.flat().area(), area, 1e-6);
    }
}

#[test]
fn Fill__AnOpenMeshPassesThrough() {
    let e = eval_src("fill() polyhedron([[0,0,0],[1,0,0],[0,1,0]], [[0,1,2]]);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].is_display_only());
}

#[test]
fn Fill__HasTheColourOfTheFirstChildThatTakesPart() {
    let e = eval_src(
        "fill() { %color(\"lime\") square(1); color(\"red\") square(2); color(\"blue\") translate([5,0]) square(2); }");
    assert_eq!(e.bodies.len(), 2);
    assert_near!(e.bodies[0].flat().area(), 8.0, 1e-6);
    assert_eq!(e.bodies[0].color, Some([1.0, 0.0, 0.0, 1.0]));
    assert!(eval_src("fill() { square(2); color(\"blue\") square(3); }").bodies[0].color.is_none());
}

// -- Mixed 2D/3D children -------------------------------------------------
//
// A node's dimension is fixed by its first real child; children of the other
// dimension are dropped, with the reference's own two warnings. All 25
// module/shape combinations were diffed against OpenSCAD 2026.02.01 warning
// for warning, and the surviving geometry compared by STL volume.
//
// This is not only a diagnostics fix. generateCsg builds one result and
// switches on whether it holds a body or a section, so before this a group
// that changed dimension part-way dereferenced the empty optional --
// `union() { cube(1); square(4); }` took the process down with "mutex lock
// failed: Invalid argument".

fn dim_warnings(code: &str) -> Vec<String> {
    let mut out = eval_src(code).messages();
    out.retain(|m| m.contains("Mixing 2D and 3D") || m.contains("child object for"));
    for m in &mut out {
        *m = m.split(" in file").next().unwrap().into();
    }
    out.sort();
    out
}

// Both dimensions survive a union or a transform, in either order, because
// the reference keeps both -- `translate([9,3]) { cube(10); text("hi"); }`
// renders the cube AND the flat text there, which is how BOSL2's joiners
// figure annotates a part. Checked by running the reference, not assumed.
#[test]
fn MixedDimensions__UnionKeepsBothDimensions() {
    for src in ["union() { cube(1); square(4); }",
                            "union() { square(4); cube(1); }"] {
        let e = eval_src(src);
        assert_eq!(e.bodies.len(), 2);
        let solid = e.bodies.iter().rfind(|b| b.body.is_some()).unwrap();
        let flat = e.bodies.iter().rfind(|b| b.section.is_some()).unwrap();
        assert_near!(solid.solid().volume(), 1.0, 1e-9);
        assert_near!(flat.flat().area(), 16.0, 1e-9);
    }
}

#[test]
fn MixedDimensions__TransformKeepsBothDimensions() {
    // The transform maps over its bodies rather than combining them, so the
    // mix reaches nothing that has to choose.
    let e = eval_src("translate([0,0,0]) { square(4); cube(1); }");
    assert_eq!(e.bodies.len(), 2);
}

#[test]
fn MixedDimensions__KeepingBothIsSilent() {
    // The reference warns for none of these -- verified by running it.
    assert!(dim_warnings("union() { square(4); cube(1); }").is_empty());
    assert!(dim_warnings("union() { cube(1); square(4); }").is_empty());
    assert!(dim_warnings("translate([0,0,0]) { square(4); cube(1); }").is_empty());
    assert!(dim_warnings("scale(2) { square(4); cube(1); }").is_empty());
    assert!(dim_warnings("color(\"red\") { square(4); cube(1); }").is_empty());
    assert!(dim_warnings("for (i = [0:0]) { square(4); cube(1); }").is_empty());
    assert!(dim_warnings("if (true) { square(4); cube(1); }").is_empty());
}

#[test]
fn MixedDimensions__CombiningOperationsStillPickOne() {
    // These collapse to a single result, so a mix has no meaning and the
    // odd child is still dropped, with both warnings.
    let expected = ["WARNING: Ignoring 3D child object for 2D operation",
                                            "WARNING: Mixing 2D and 3D objects is not supported"];
    assert_eq!(dim_warnings("difference() { square(4); cube(1); }"), expected);
    assert_eq!(dim_warnings("intersection() { square(4); cube(1); }"), expected);
    assert_eq!(dim_warnings("hull() { square(4); cube(1); }"), expected);
    // offset() takes either dimension since 3D offset; the first child fixes it.
    assert_eq!(dim_warnings("offset(1) { square(4); cube(1); }"), expected);
    assert!(dim_warnings("offset(1) cube(1);").is_empty());
}

#[test]
fn MixedDimensions__FixedDimensionOperationsWarnOnlyOnce() {
    // These are always 2D input, so there is no "mixing" to report -- just
    // the one dropped child. Same for projection, which is always 3D input.
    assert_eq!(dim_warnings("linear_extrude(1) { square(4); cube(1); }"), ["WARNING: Ignoring 3D child object for 2D operation"]);
    assert_eq!(dim_warnings("projection() { square(4); }"), ["WARNING: Ignoring 2D child object for 3D operation"]);
}

#[test]
fn MixedDimensions__BackgroundChildIsExempt() {
    // A % ghost of the other dimension is not an error -- matching
    // isValidDim's own isBackground() skip.
    assert!(dim_warnings("union() { square(4); %cube(1); }").is_empty());
}

#[test]
fn MixedDimensions__RoofWarnsForNeither() {
    // Deliberate: the reference reports nothing here either.
    assert!(dim_warnings("roof() { square(4); cube(1); }").is_empty());
}

#[test]
fn MixedDimensions__TopLevelKeepsBothDimensionsSilently() {
    // The top level drops NOTHING, and says nothing either: the reference
    // is silent for `square(4); cube(1);` -- verified by running it -- and
    // it draws 2D and 3D side by side in its own preview. Dropping here
    // silently lost the whole of a BOSL2 debug overlay (debug_bezier() of a
    // 2D bezier is entirely 2D) whenever a 3D shape shared the script; the
    // warning went when union and the transforms learned to keep both, so
    // that a docs figure annotating a 3D part with 2D text is not reported
    // as a mistake.
    assert!(dim_warnings("square(4); cube(1);").is_empty());
    let e = eval_src("square(4); cube(1);");
    assert_eq!(e.bodies.len(), 2);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[1].body.is_some());
}

#[test]
fn MixedDimensions__ExportWritesWhatOpenSCADsRenderKeeps() {
    // The viewport keeps a top-level 2D shape beside the 3D ones (as
    // OpenSCAD's preview does, silently). A file holds what OpenSCAD's
    // RENDER holds: the first object decides the dimension, the others are
    // dropped with its two warnings. Checked against 2026.02.01.
    let e = eval_src("cube(1); square(4);");
    let renderable = to_renderable_bodies(&e.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_eq!(renderable.len(), 2);
    let objects = split_bodies_for_export(&renderable, false, false).unwrap().0;
    assert_eq!(objects.len(), 1);
    let z = || objects[0].verts.iter().skip(2).step_by(3).copied();
    let (zmin, zmax) = (z().fold(1e9, f32::min), z().fold(-1e9, f32::max));
    assert_near!(zmax - zmin, 1.0, 1e-5);
    let w = mixed_dimension_warnings(&renderable);
    assert_eq!(w.len(), 2);
    assert_eq!(w[0], "Mixing 2D and 3D objects is not supported");
    assert_eq!(w[1], "Ignoring 2D child object for 3D operation");
}

#[test]
fn MixedDimensions__A2DFirstOr2DOnlyModelIsNotA3DObject() {
    // OpenSCAD refuses a mesh export when the first top-level object is
    // 2D -- including a 2D-only model, which used to be written as a
    // 1-unit slab.
    for src in ["square(4);", "square(4); cube(1);"] {
        let e = eval_src(src);
        assert!(split_bodies_for_export(&to_renderable_bodies(&e.bodies, TOP_LEVEL_2D_HEIGHT), false, false).is_err());
    }
}

#[test]
fn MixedDimensions__ATranslatedTwoDeeShapeKeepsItsZ() {
    // A CrossSection is purely 2D, so `translate([0,0,-1]) square(10)` had
    // nowhere to put the -1 and dropped it. Two 2D shapes meant to be
    // layered then came out exactly coplanar, z-fought, and whichever drew
    // last hid the other -- BOSL2's isosurface contour() Example 1 renders a
    // green contour over a blue backdrop pushed down by 1, and the backdrop
    // covered the contour completely.
    let e = eval_src("translate([0,0,-1]) square(10, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());

    let renderable = to_renderable_bodies(&e.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_eq!(renderable.len(), 1);
    assert!(renderable[0].body.is_some());
    let bounds = renderable[0].solid().bounding_box();
    assert_near!(bounds.min.z, -1.0, 1e-9);
}

#[test]
fn MixedDimensions__ARotatedTwoDeeShapeLeavesTheXYPlane() {
    // `rotate([90,0,0]) square(10)` stands the square up. A CrossSection
    // cannot hold that either, and dropping it left BOSL2's `rotate($vpr)`
    // labels lying flat -- which read as blobs once the preview slab became
    // a full unit tall rather than a 1e-3 sliver.
    let e = eval_src("rotate([90,0,0]) square(10);");
    let renderable = to_renderable_bodies(&e.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_eq!(renderable.len(), 1);
    let bounds = renderable[0].solid().bounding_box();
    // Standing up: 10 tall in Z, and flat (the slab thickness) in Y.
    assert_near!(bounds.max.z - bounds.min.z, 10.0, 1e-6);
    assert_near!(bounds.max.y - bounds.min.y, 1.0, 1e-6);
    assert_near!(bounds.max.x - bounds.min.x, 10.0, 1e-6);
}

#[test]
fn MixedDimensions__TwoDeeTransformsComposeInSourceOrder() {
    // The outer translate must act AFTER the rotation, not before it: with
    // the rotation carried separately, applying a later transform to the
    // CrossSection would silently reorder them.
    let e = eval_src("translate([0,0,7]) rotate([90,0,0]) square(10);");
    let renderable = to_renderable_bodies(&e.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_eq!(renderable.len(), 1);
    let bounds = renderable[0].solid().bounding_box();
    assert_near!(bounds.min.z, 7.0, 1e-6);
    assert_near!(bounds.max.z, 17.0, 1e-6);
}

#[test]
fn MixedDimensions__PlanarTransformsStillGoIntoTheCrossSection() {
    // Anything the CrossSection CAN hold still goes there, so 2D booleans
    // and offset() keep working on real 2D geometry.
    let moved = eval_src("translate([4,5,6]) square(10);");
    assert_eq!(moved.bodies.len(), 1);
    assert!(moved.bodies[0].section.is_some());
    let r = moved.bodies[0].flat().bounds();
    assert_near!(r.min.x, 4.0, 1e-9);
    assert_near!(r.min.y, 5.0, 1e-9);

    // ...and the z rode along, so the extruded slab still lands at 6.
    let renderable = to_renderable_bodies(&moved.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_near!(renderable[0].solid().bounding_box().min.z, 6.0, 1e-9);

    // Two stacked z offsets accumulate rather than the last one winning.
    let stacked = eval_src("translate([0,0,2]) translate([0,0,3]) square(10);");
    let r2 = to_renderable_bodies(&stacked.bodies, TOP_LEVEL_2D_HEIGHT);
    assert_near!(r2[0].solid().bounding_box().min.z, 5.0, 1e-9);
}

// -- transforms on a display-only (open surface) body ---------------------

// A cube with one face left off: Manifold rejects it, so it survives only
// as ColoredBody::rawMesh -- the shape that ignored every transform.
const OPEN_BOX: &str = "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]], faces=[[0,1,2,3],[4,5,1,0],[5,6,2,1],[6,7,3,2],[7,4,0,3]]);";

fn raw_bounds(e: &Evaluated) -> [f64; 6] {
    let mut b = [1e30, 1e30, 1e30, -1e30, -1e30, -1e30];
    for mesh in e.bodies.iter().filter_map(|cb| cb.raw_mesh.as_ref()) {
        for p in mesh.vert_properties.chunks_exact(mesh.num_prop as usize) {
            for k in 0..3 {
                b[k] = f64::min(b[k], p[k] as f64);
                b[k + 3] = f64::max(b[k + 3], p[k] as f64);
            }
        }
    }
    b
}

#[test]
fn DisplayOnlyTransforms__RawTrianglesFollowTheSameTransformAsASolid() {
    // The open box and a closed cube occupy the same 10-cube, so after the
    // SAME transform their bounding boxes must still agree. They did not:
    // the raw triangles were left where they were built, so every copy of
    // an open surface stacked at the origin -- BOSL2's skin() style figure
    // showed one shape where the reference shows seven.
    let xforms = [
        "translate([5,-3,2])",
        "rotate([30,40,50])",
        "scale([2,0.5,1.5])",
        "mirror([1,1,0])",
        "multmatrix([[1,0.2,0,4],[0,1,0,5],[0,0,1,6]])",
        "rotate(35, v=[1,2,3])",
    ];
    for x in xforms {
        let open = eval_src(&format!("{x} {OPEN_BOX}"));
        let solid = eval_src(&format!("{x} cube(10);"));
        assert_eq!(solid.bodies.len(), 1);
        let want = solid.bodies[0].solid().bounding_box();
        let got = raw_bounds(&open);
        assert_near!(got[0], want.min.x, 1e-4);
        assert_near!(got[1], want.min.y, 1e-4);
        assert_near!(got[2], want.min.z, 1e-4);
        assert_near!(got[3], want.max.x, 1e-4);
        assert_near!(got[4], want.max.y, 1e-4);
        assert_near!(got[5], want.max.z, 1e-4);
    }
}

#[test]
fn DisplayOnlyTransforms__EachCopyLandsSomewhereDifferent() {
    let e = eval_src(&["for (i = [0:2]) translate([20*i, 0, 0]) ", OPEN_BOX].concat());
    let b = raw_bounds(&e);
    assert_near!(b[0], 0.0, 1e-6);
    assert_near!(b[3], 50.0, 1e-6);
}

#[test]
fn MixedDimensions__UniformChildrenAreUntouched() {
    assert!(dim_warnings("union() { cube(1); cube(2); }").is_empty());
    assert!(dim_warnings("union() { square(1); square(2); }").is_empty());
    let e = eval_src("union() { cube(1); translate([5,0,0]) cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 2.0, 1e-9);
}

// -- minkowski_difference() -----------------------------------------------
//
// Erosion: the operation minkowski() has no inverse for. A BelfrySCAD
// extension, because OpenSCAD has no equivalent module and no way to spell
// it in the language -- minkowski() only ever sums.
//
// Eroding a cube by a cube is exact (no curved tool to tessellate), so those
// expectations are equalities rather than tolerances.

#[test]
fn MinkowskiDifference__ErodesACubeExactly() {
    // A 10-cube eroded by a 2-cube is an 8-cube: every face moves in by the
    // tool's half-width.
    let e = eval_src("minkowski_difference() { cube(10, center=true); cube(2, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 512.0, 1e-6);
    let bb = e.bodies[0].solid().bounding_box();
    assert_near!(bb.min.x, -4.0, 1e-9);
    assert_near!(bb.max.x, 4.0, 1e-9);
}

#[test]
fn MinkowskiDifference__ErodesByASphereToWithinTessellation() {
    // Same 8-cube, but the tool is a polyhedral sphere whose inradius is a
    // touch under 1, so the result is a touch larger. That gap IS the
    // tessellation and shrinks with $fn -- it is not an error in the erosion.
    let e = eval_src("minkowski_difference() { cube(10, center=true); sphere(1, $fn=64); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 512.0, 1.0);
    assert!(e.bodies[0].solid().volume() > 512.0);
}

#[test]
fn MinkowskiDifference__ShrinksANonConvexBodyOnEverySide() {
    // The case that motivates the module: a plate with holes, shrunk by a
    // clearance. The bounding box must come in by the tool's radius all
    // round -- 20x20x4 becomes 18x18x2.
    let e = eval_src(
        "minkowski_difference() {  difference() { cube([20,20,4], center=true);                 for (x=[-6,0,6]) translate([x,0,0]) cylinder(h=6,r=2.5,center=true,$fn=24); }  sphere(1, $fn=24); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let bb = e.bodies[0].solid().bounding_box();
    assert_near!(bb.max.x, 9.0, 0.05);
    assert_near!(bb.max.y, 9.0, 0.05);
    assert_near!(bb.max.z, 1.0, 0.05);
}

#[test]
fn MinkowskiDifference__SingleChildIsANoOp() {
    // Nothing to erode with, so nothing happens -- the same shape
    // minkowski() gives a lone child back.
    let e = eval_src("minkowski_difference() { cube(10, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-9);
}

#[test]
fn MinkowskiDifference__NoChildrenIsEmpty() {
    let e = eval_src("minkowski_difference();");
    assert!(e.bodies.is_empty());
}

#[test]
fn MinkowskiDifference__ErodesSuccessivelyByEveryToolAfterTheFirst() {
    // Two 2-cube tools take 1 off each side twice: 10 -> 8 -> 6.
    let e = eval_src(
        "minkowski_difference() { cube(10, center=true); cube(2, center=true); cube(2, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 216.0, 1e-6);
}

#[test]
fn MinkowskiDifference__TwoDeeChildrenAreIgnoredLikeMinkowskis() {
    // 3D only, matching minkowski()'s own 3D-wins dispatch. 2D erosion
    // already exists as offset(r=-N).
    let e = eval_src("minkowski_difference() { square(10); square(2); }");
    assert!(e.bodies.is_empty());
}

// -- simplify() -----------------------------------------------------------
//
// Mesh decimation within a tolerance. A BelfrySCAD extension: nothing in the
// OpenSCAD language can reduce a triangle count.

const SIMPLIFY_MODEL: &str = "difference() { sphere(r=20, $fn=64);   for (a=[0:60:359]) rotate([0,0,a]) translate([12,0,0]) cylinder(h=60,r=4,center=true,$fn=32); }";

fn vert(m: &MeshGL, v: usize) -> Vec3 {
    let p = m.get_vert_pos(v);
    Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}
fn sole_body(e: &Evaluated) -> &Solid {
    e.bodies[0].solid()
}

#[test]
fn Simplify__ReducesTriangleCountWithinTolerance() {
    let plain = eval_src(&[SIMPLIFY_MODEL, ";"].concat());
    let cut = eval_src(&["simplify(0.1) ", SIMPLIFY_MODEL, ";"].concat());
    assert_eq!(cut.bodies.len(), 1);
    assert!(sole_body(&cut).num_tri() < sole_body(&plain).num_tri());
    // ...without moving the surface much: 0.1 costs well under 1% of volume.
    assert_near!(sole_body(&cut).volume(), sole_body(&plain).volume(), 0.01 * sole_body(&plain).volume());
}

#[test]
fn Simplify__DefaultTolerandeScalesWithTheModel() {
    // No argument means 0.1% of the bounding-box diagonal. Manifold's own
    // default of 0 falls back to the mesh epsilon and does nothing at all,
    // so a bare simplify() must NOT pass zero through -- silently doing
    // nothing is the worst outcome.
    let plain = eval_src(&[SIMPLIFY_MODEL, ";"].concat());
    let def = eval_src(&["simplify() ", SIMPLIFY_MODEL, ";"].concat());
    assert!(sole_body(&def).num_tri() < sole_body(&plain).num_tri());

    // Scale-independence is the point: the same model 1000x larger must lose
    // the same proportion of its triangles, which an absolute default could
    // never manage.
    let big = eval_src(&["scale(1000) simplify() ", SIMPLIFY_MODEL, ";"].concat());
    let big_plain = eval_src(&["scale(1000) ", SIMPLIFY_MODEL, ";"].concat());
    let ratio_small = sole_body(&def).num_tri() as f64 / sole_body(&plain).num_tri() as f64;
    let ratio_big = sole_body(&big).num_tri() as f64 / sole_body(&big_plain).num_tri() as f64;
    assert_near!(ratio_small, ratio_big, 0.02);
}

#[test]
fn Simplify__KeepsOriginalIdProvenance() {
    // Selection and drag-to-edit map an AST node to geometry through the
    // original-ID runs, so a simplify() in the chain must not drop them.
    let plain = eval_src(&[SIMPLIFY_MODEL, ";"].concat());
    let cut = eval_src(&["simplify(0.1) ", SIMPLIFY_MODEL, ";"].concat());
    let a = sole_body(&plain).get_mesh_gl(-1);
    let b = sole_body(&cut).get_mesh_gl(-1);
    // Compare the SHAPE of the provenance, not the ID values: tagGenerated
    // stamps fresh ids on every evaluation, so the two runs here carry
    // different numbers for the same parts (1 vs 27 in practice). What must
    // survive simplification is that the runs are still there and still
    // distinguish the same number of contributing parts.
    assert_eq!(a.run_original_id.len(), b.run_original_id.len());
    assert!(!b.run_original_id.is_empty());
    let ids_a: HashSet<u32> = a.run_original_id.iter().copied().collect();
    let ids_b: HashSet<u32> = b.run_original_id.iter().copied().collect();
    assert_eq!(ids_a.len(), ids_b.len());
}

#[test]
fn Simplify__KeepsTopology() {
    // Six drilled holes must still be six holes -- a decimation that welds
    // one shut has changed the part, not just its mesh.
    let plain = eval_src(&[SIMPLIFY_MODEL, ";"].concat());
    let cut = eval_src(&["simplify(0.1) ", SIMPLIFY_MODEL, ";"].concat());
    assert_eq!(sole_body(&cut).genus(), sole_body(&plain).genus());
}

#[test]
fn Simplify__WorksOnTwoDeeSections() {
    // The tolerance is in model units here too: on an r=20 circle, 0.1
    // costs 0.5% of the area and 0.5 costs 2.5%.
    let plain = eval_src("circle(r=20, $fn=256);");
    let cut = eval_src("simplify(0.1) circle(r=20, $fn=256);");
    assert!(cut.bodies[0].section.is_some());
    assert_near!(cut.bodies[0].flat().area(), plain.bodies[0].flat().area(), 0.01 * plain.bodies[0].flat().area());
    assert!(cut.bodies[0].flat().area() < plain.bodies[0].flat().area());
}

#[test]
fn Simplify__NegativeToleranceWarnsAndPassesThrough() {
    let e = eval_src(&["simplify(-1) ", SIMPLIFY_MODEL, ";"].concat());
    let last = e.last_message();
    assert!(last.contains("must not be negative"));
    let plain = eval_src(&[SIMPLIFY_MODEL, ";"].concat());
    assert_eq!(sole_body(&e).num_tri(), sole_body(&plain).num_tri());
}

#[test]
fn Simplify__NoChildrenIsEmpty() {
    let e = eval_src("simplify();");
    assert!(e.bodies.is_empty());
}

// -- levelset -------------------------------------------------------------
//
// A solid from a grid of sampled values. Takes a grid rather than an SDF
// callback: measured, building the field in script costs 0.41 us/sample
// against 0.96 us for a closure call, and a grid lets Manifold mesh in
// parallel because nothing re-enters the evaluator.
//
// Accuracy is bounded by the grid, not by Manifold -- it samples on a
// body-centred cubic lattice and the lambda interpolates -- so every
// tolerance here is a percentage, not an epsilon.

// field[i][j][k] of the distance from the origin, over [-half, half]^3.
fn sphere_field_src(n: i32, half: i32) -> String {
    format!(
        "N = {n}; H = {half}.000000;
function co(t) = -H + 2*H*t/(N-1);
f = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])
      sqrt(co(i)*co(i) + co(j)*co(j) + co(k)*co(k)) ]]];
"
    )
}

fn levelset_warnings(code: &str) -> Vec<String> {
    let mut out = eval_src(code).messages();
    out.retain(|m| m.starts_with("WARNING"));
    out
}

#[test]
fn LevelSet__ASphereFieldGivesASphere() {
    let e = eval_src(&[&sphere_field_src(50, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20);"].concat());
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * 20.0 * 20.0 * 20.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.01 * analytic);  // within 1%
    assert_eq!(sole_body(&e).genus(), 0);
}

#[test]
fn LevelSet__AccuracyImprovesWithGridResolution() {
    // The grid is the accuracy limit, so more samples must mean less error.
    // Anything else means the resolution argument is not doing its job.
    let analytic = 4.0 / 3.0 * PI_15 * 20.0 * 20.0 * 20.0;
    let mut prev_err = 1e30;
    for n in [25, 40, 60] {
        let e = eval_src(&[&sphere_field_src(n, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20);"].concat());
        assert_eq!(e.bodies.len(), 1);
        let err = (sole_body(&e).volume() - analytic).abs();
        assert!(err < prev_err);
        prev_err = err;
    }
}

#[test]
fn LevelSet__ATorusFieldHasGenusOne() {
    // The test that catches an implementation producing plausible-looking
    // but topologically wrong output -- volume alone would not.
    let e = eval_src(
        "N = 60; H = 30;\nfunction co(t) = -H + 2*H*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      let(q = sqrt(co(i)*co(i) + co(j)*co(j)) - 15)\n      sqrt(q*q + co(k)*co(k)) ]]];\nlevelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=6);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).genus(), 1);
}

#[test]
fn LevelSet__DisjointBlobsComeOutAsSeparateComponents() {
    // Two spheres: Euler characteristic 4, so genus 1 - 4/2 = -1.
    let e = eval_src(
        "N = 60; H = 30;\nfunction co(t) = -H + 2*H*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      min(sqrt((co(i)-12)*(co(i)-12) + co(j)*co(j) + co(k)*co(k)),\n          sqrt((co(i)+12)*(co(i)+12) + co(j)*co(j) + co(k)*co(k))) ]]];\nlevelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=8);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).genus(), -1);
}

#[test]
fn LevelSet__IndexOrderIsXThenYThenZ() {
    // Deliberately asymmetric: a symmetric field passes even if the axes are
    // transposed, which is the classic marching-cubes bug.
    let e = eval_src(
        "N = 60; H = 30;\nfunction co(t) = -H + 2*H*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      max(abs(co(i))/5, abs(co(j))/10, abs(co(k))/20) ]]];\nlevelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=1);");
    assert_eq!(e.bodies.len(), 1);
    let b = sole_body(&e).bounding_box();
    assert_near!(b.max.x, 5.0, 0.6);
    assert_near!(b.max.y, 10.0, 0.6);
    assert_near!(b.max.z, 20.0, 0.6);
}

#[test]
fn LevelSet__IsovalueSelectsTheSurface() {
    let small = eval_src(&[&sphere_field_src(40, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=10);"].concat());
    let big = eval_src(&[&sphere_field_src(40, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20);"].concat());
    assert!(sole_body(&small).volume() < sole_body(&big).volume());
}

#[test]
fn LevelSet__BoundsPlaceTheResult() {
    let e = eval_src(&[&sphere_field_src(40, 30), "levelset(f, bounds=[[100,-30,-30],[160,30,30]], isovalue=20);"].concat());
    assert_eq!(e.bodies.len(), 1);
    let b = sole_body(&e).bounding_box();
    assert_near!((b.min.x + b.max.x) / 2.0, 130.0, 1.0);
}

#[test]
fn LevelSet__AnIsovalueNothingReachesIsEmpty() {
    // A distance field is never negative, so nothing is inside. Not an
    // error: asking is a fair question.
    let e = eval_src(&[&sphere_field_src(20, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=-1);"].concat());
    assert!(e.bodies.is_empty());
}

#[test]
fn LevelSet__AnIsovalueEverythingSatisfiesFillsTheBounds() {
    // The mirror case, and it is NOT empty: if every sample is inside, the
    // solid is the whole box, clipped at the bounds. Worth pinning, because
    // "nothing crossed the surface" and "everything is inside" look alike
    // from the outside and mean opposite things.
    let e = eval_src(&[&sphere_field_src(20, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=1000);"].concat());
    assert_eq!(e.bodies.len(), 1);
    let b = sole_body(&e).bounding_box();
    assert_near!(b.max.x - b.min.x, 60.0, 1.0);
    assert_near!(sole_body(&e).volume(), 60.0 * 60.0 * 60.0, 0.02 * 60.0 * 60.0 * 60.0);
}

#[test]
fn LevelSet__MalformedFieldsWarn() {
    for code in [
             "levelset([[[1,2],[3,4]],[[5,6],[7]]], bounds=[[0,0,0],[1,1,1]]);",   // ragged
             "levelset([[[1,2],[3,\"x\"]],[[5,6],[7,8]]], bounds=[[0,0,0],[1,1,1]]);", // not numeric
             "levelset(5, bounds=[[0,0,0],[1,1,1]]);",                              // not a field
             "levelset([[[1,2],[3,4]],[[5,6],[7,8]]], bounds=[[0,0,0],[0,1,1]]);",  // empty extent
         ] {
        assert!(!levelset_warnings(code).is_empty());
    }
}

#[test]
fn LevelSet__OversizedGridsWarnInsteadOfOverflowing() {
    // Each of these once wrapped a size_t product into a short buffer that
    // the sample loop wrote past, or asked for tens of GB.
    for code in [
             "levelset(function(x,y,z) -x, bounds=[[0,0,0],[9223372036854775808,1,1]], edge=1);",
             "levelset(function(x,y,z) -x, bounds=[[0,0,0],[1/0,1,1]], edge=1);",
             "levelset(function(x,y,z) -x, bounds=[[0,0,0],[1,1,1]], edge=0.001);",
             "levelset(function(x,y) -x, bounds=[[0,0],[9223372036854775808,1]], edge=1);",
             "r=[for(k=[0:1625]) 0]; p=[for(j=[0:1625]) r];levelset([for(i=[0:1625]) p], bounds=[[0,0,0],[1,1,1]]);",
         ] {
        assert!(!levelset_warnings(code).is_empty());
    }
}

#[test]
fn LevelSet__InfinityIsASampleNotAMalformedField() {
    // INF is BOSL2's name for 1/0, not a builtin, so each script defines it.
    // #744 on BelfrySCAD: a metaball field is 1/0 where a grid point lands on
    // a centre. The field is rectangular; INF made it read as malformed and
    // nothing was drawn. A metaball r/d around the origin, centre sample INF:
    // [1, INF] is the ball of radius r.
    let field = "INF = 1/0; N = 21; H = 10;\nfunction co(t) = -H + 2*H*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      let(d = norm([co(i), co(j), co(k)])) d == 0 ? INF : 6 / d ]]];\n";
    let w = levelset_warnings(&[field, "levelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=[1, INF]);"].concat());
    assert!(w.is_empty());
    let e = eval_src(&[field, "levelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=[1, INF]);"].concat());
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * 6.0 * 6.0 * 6.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.05 * analytic);
    assert_eq!(sole_body(&e).genus(), 0);

    // -INF keeps its sign: the same ball, as a field that is -INF at the centre.
    let neg = eval_src(
        "INF = 1/0; N = 21; H = 10;\nfunction co(t) = -H + 2*H*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      let(d = norm([co(i), co(j), co(k)])) d == 0 ? -INF : -6 / d ]]];\nlevelset(f, bounds=[[-H,-H,-H],[H,H,H]], isovalue=-1);");
    assert_eq!(neg.bodies.len(), 1);
    assert_near!(sole_body(&neg).volume(), analytic, 0.05 * analytic);

    // And the 2D reader the same way.
    assert!(levelset_warnings(
                    "INF = 1/0; f = [for (i=[-5:5]) [for (j=[-5:5]) let(d = norm([i,j])) d == 0 ? INF : 3 / d]];\nlevelset(f, bounds=[[-5,-5],[5,5]], isovalue=[1, INF]);")
                    .is_empty());
}

#[test]
fn LevelSet__NanIsStillAMalformedField() {
    assert!(!(levelset_warnings(
                     "levelset([[[1,2],[3,0/0]],[[5,6],[7,8]]], bounds=[[0,0,0],[1,1,1]]);").is_empty()));
}

#[test]
fn LevelSet__AFunctionReturningMinusInfinityIsFarBelowNotFarAbove() {
    // Every non-finite value used to become +DBL_MAX, so -INF counted as
    // ABOVE every isovalue -- outside a scalar one. -INF over a ball of
    // radius 6 and 0 elsewhere: at or below -1 is that ball, not nothing.
    let src = "INF = 1/0; levelset(function(x,y,z) norm([x,y,z]) < 6 ? -INF : 0,\n         bounds=[[-10,-10,-10],[10,10,10]], isovalue=-1, edge=0.5);";
    assert!(levelset_warnings(src).is_empty());
    let e = eval_src(src);
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * 6.0 * 6.0 * 6.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.1 * analytic);
}

#[test]
fn LevelSet__AnIsovalueNearTheLargestNumberStillCounts() {
    // The distance to it overflowed, and the mesh had points that were no numbers. A corner sample of
    // -INF, or one of INF, in a field of 0.
    let volume = |corner: &str, isovalue: &str| {
        let e = eval_src(&format!(
            "levelset([for(i=[0:2])[for(j=[0:2])[for(k=[0:2]) i+j+k==6 ? {corner} : 0]]], \
             bounds=[[0,0,0],[1,1,1]], isovalue={isovalue});"
        ));
        assert_eq!(e.bodies.len(), 1);
        sole_body(&e).volume()
    };
    assert_near!(volume("-1/0", "1.7e308"), 1.0, 1e-12);
    // Outside at the corner only. Half way at least, so at most a tetrahedron of side 1/2 is cut off,
    // and it is not nothing.
    let most = volume("1/0", "1.5e308");
    assert!(most < 1.0 - 1e-6 && most >= 1.0 - 1.0 / 48.0 - 1e-12, "{most}");
}

#[test]
fn LevelSet__ASampleInsideByNextToNothingIsNoSolid() {
    // The surface goes round the sample at no distance from it: a body of one point, or a sheet,
    // without volume.
    for within in ["i==0&&j==0&&k==0", "i==1&&j==1&&k==1", "k==1"] {
        let e = eval_src(&format!(
            "levelset([for(i=[0:2])[for(j=[0:2])[for(k=[0:2]) {within} ? -1e-300 : 1]]], bounds=[[0,0,0],[1,1,1]]);"
        ));
        assert!(e.bodies.is_empty(), "{within}");
    }
}

#[test]
fn LevelSet__ABoxThatNearlyReachesTheLargestNumberWarns() {
    let w = levelset_warnings("levelset([[[-1,-1],[-1,-1]],[[-1,-1],[-1,-1]]], bounds=[[0,0,0],[1.7e308,1,1]]);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("could not build a closed mesh"), "{}", w[0]);
}

// -- levelset, function form ----------------------------------------------
//
// Same builtin, field given as function(x,y,z) instead of a grid. Slower --
// a closure call per sample, and canParallel must be false because the
// evaluator would otherwise be called back from Manifold's worker threads --
// but MORE accurate, because Manifold picks its own sample points and can
// snap toward the true surface instead of interpolating a fixed lattice.
//
// Measured at matched resolution, sphere against analytic:
//    50^3   grid 0.23s (-0.244%)   function 0.32s (-0.103%)
//   100^3   grid 1.06s (-0.059%)   function 1.91s (-0.025%)

#[test]
fn LevelSetFn__AFunctionFieldGivesTheSameSphere() {
    let e = eval_src(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=1.5);");
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * 20.0 * 20.0 * 20.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.01 * analytic);
    assert_eq!(sole_body(&e).genus(), 0);
}

#[test]
fn LevelSetFn__AgreesWithTheGridFormOnTheSameField() {
    // The two intakes must describe the same solid; they differ only in how
    // finely they can resolve it.
    let grid = eval_src(&[&sphere_field_src(50, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20);"].concat());
    let func = eval_src(&["levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=", &format!("{:.6}", 60.0 / 49.0), ");"].concat());
    assert_eq!(grid.bodies.len(), 1);
    assert_eq!(func.bodies.len(), 1);
    assert_eq!(sole_body(&func).genus(), sole_body(&grid).genus());
    assert_near!(sole_body(&func).volume(), sole_body(&grid).volume(), 0.01 * sole_body(&grid).volume());
}

#[test]
fn LevelSetFn__TopologyIsFoundFromAFunctionToo() {
    let e = eval_src(
        "levelset(function(x,y,z) let(q = sqrt(x*x+y*y) - 15) sqrt(q*q + z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=6, edge=1.2);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).genus(), 1);
}

#[test]
fn LevelSetFn__AFunctionFieldRequiresEdge() {
    // There is no grid to infer spacing from, and the cost is CUBIC in it --
    // guessing would silently produce either a useless mesh or a ten-minute
    // one. Making the caller say is the safer failure.
    let w = levelset_warnings(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-1,-1,-1],[1,1,1]]);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("edge="));
}

// edge= as one spacing per axis (#729 on BelfrySCAD), as BOSL2's
// isosurface() takes voxel_size. LevelSet itself takes one edge length, so
// the field is squashed to unit spacing and the mesh stretched back.

#[test]
fn LevelSetFn__AnEqualVectorEdgeMatchesTheNumber() {
    let f = "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=";
    let num = eval_src(&[f, "1.5);"].concat());
    let vec = eval_src(&[f, "[1.5,1.5,1.5]);"].concat());
    assert_eq!(num.bodies.len(), 1);
    assert_eq!(vec.bodies.len(), 1);
    assert_eq!(sole_body(&vec).num_tri(), sole_body(&num).num_tri());
    assert_near!(sole_body(&vec).volume(), sole_body(&num).volume(), 1e-9 * sole_body(&num).volume());
}

#[test]
fn LevelSetFn__AVectorEdgeIsExactlyAStretchedLattice() {
    // A sphere stretched 4x in z, sampled 4x coarser in z, is the sphere's
    // own mesh stretched: a vertex is a linear interpolation along a lattice
    // edge, and that commutes with an axis scale. So the volume is exactly
    // 4x, not merely close -- anything else means the lattice is not the
    // one asked for.
    let sphere = eval_src(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=1.5);");
    let tall = eval_src(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z/16), bounds=[[-30,-30,-120],[30,30,120]], isovalue=20, edge=[1.5,1.5,6]);");
    assert_eq!(sphere.bodies.len(), 1);
    assert_eq!(tall.bodies.len(), 1);
    assert_eq!(sole_body(&tall).num_tri(), sole_body(&sphere).num_tri());
    assert_near!(sole_body(&tall).volume(), 4.0 * sole_body(&sphere).volume(), 1e-6 * sole_body(&tall).volume());
    assert_eq!(sole_body(&tall).genus(), 0);
}

#[test]
fn LevelSetFn__AVectorEdgeAlsoAppliesToAGrid() {
    // Compared with an isotropic resample, not the default: the default
    // marches the grid itself, which is a different mesher.
    let fine = eval_src(&[&sphere_field_src(50, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=1.2);"].concat());
    let coarse_z = eval_src(&[&sphere_field_src(50, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20, edge=[1.2,1.2,4]);"].concat());
    assert_eq!(coarse_z.bodies.len(), 1);
    assert!(sole_body(&coarse_z).num_tri() < sole_body(&fine).num_tri() * 3 / 4);  // measured 56%
    assert_near!(sole_body(&coarse_z).volume(), sole_body(&fine).volume(), 0.03 * sole_body(&fine).volume());
}

#[test]
fn LevelSetFn__AVectorEdgeIn2DSetsEachAxis() {
    // A circle sampled finely in x and coarsely in y has fewer contour
    // points than one sampled finely in both, and still the circle's area.
    let f = "levelset(function(x,y) sqrt(x*x+y*y), bounds=[[-30,-30],[30,30]], isovalue=20, edge=";
    let fine = eval_src(&[f, "0.5);"].concat());
    let mixed = eval_src(&[f, "[0.5,3]);"].concat());
    assert_eq!(mixed.bodies.len(), 1);
    assert!(mixed.bodies[0].section.is_some());
    assert!(mixed.bodies[0].flat().num_vert() < fine.bodies[0].flat().num_vert());
    let circle = PI_15 * 400.0;
    assert_near!(mixed.bodies[0].flat().area(), circle, 0.02 * circle);
}

#[test]
fn LevelSetFn__AVectorEdgeOfTheWrongSizeWarns() {
    for bad in ["[1,1]", "[1,1,0]", "[1,1,-2]", "[1,\"a\",1]"] {
        let w = levelset_warnings(&["levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-3,-3,-3],[3,3,3]], isovalue=2, edge=", bad, ");"].concat());
        assert!(w.len() >= 1);
        assert!(w[0].contains("[ex, ey, ez]"));
    }
}

#[test]
fn LevelSetFn__SupportedFeatureSaysAVectorEdgeWorks() {
    // Level 2 is how a library such as BOSL2 tells a build with per-axis
    // edge= from one that would reject it; level 3, one that places a
    // field array from edge= alone (#749 on BelfrySCAD).
    let out = eval_src("echo(supported_feature(\"levelset\"));").messages();
    assert_eq!(out.len(), 1);
    assert!(out[0].contains("3"));
}

#[test]
fn LevelSetFn__AFunctionOfTheWrongArityWarns() {
    // One parameter is wrong for either dimension, so the message names both.
    let one = levelset_warnings(
        "levelset(function(p) 1, bounds=[[-1,-1,-1],[1,1,1]], edge=0.5);");
    assert_eq!(one.len(), 1);
    assert!(one[0].contains("function(x,y)"));

    // Two parameters is right for 2D and wrong for 3D, which is only
    // knowable once `bounds` has been read -- hence a second, later check.
    let two = levelset_warnings(
        "levelset(function(x,y) x, bounds=[[-1,-1,-1],[1,1,1]], edge=0.5);");
    assert_eq!(two.len(), 1);
    assert!(two[0].contains("three parameters"));
}

#[test]
fn LevelSetFn__AFieldFunctionCanCaptureOuterVariables() {
    let e = eval_src(
        "r = 20;\nlevelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=r, edge=1.5);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(sole_body(&e).volume(), 4.0 / 3.0 * PI_15 * 8000.0, 400.0);
}

#[test]
fn LevelSet__AnExplicitlyUndefIsovalueFallsBackToTheDefault() {
    // Same rule as linear_solve's b, and for the same reason: a wrapper
    // with a fixed signature forwards every parameter, undef included.
    let with_undef = eval_src(&[&sphere_field_src(30, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=undef);"].concat());
    let with_zero = eval_src(&[&sphere_field_src(30, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=0);"].concat());
    assert_eq!(with_undef.bodies.len(), with_zero.bodies.len());
    assert!(levelset_warnings(&[&sphere_field_src(30, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=undef);"].concat())
                    .is_empty());
}

// -- levelset: bounded isovalue ranges -------------------------------------
//
// isovalue is unified as a band: a scalar v means [-INF, v] ("at or below",
// the distance-field reading), a range means BETWEEN, and [lo, INF] is
// BOSL2's "at or above" idiom. One LevelSet pass either way -- a bounded
// range could be had as difference(levelset(hi), levelset(lo)), but that
// meshes twice and then booleans.

#[test]
fn LevelSetRange__ABoundedRangeGivesAShell() {
    let e = eval_src(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=[15,20], edge=1);");
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * (8000.0 - 3375.0);
    assert_near!(sole_body(&e).volume(), analytic, 0.01 * analytic);
    assert_eq!(sole_body(&e).genus(), -1);   // hollow: a void inside
}

#[test]
fn LevelSetRange__AnOpenEndedRangeIsBosl2sIdiom() {
    // BOSL2 passes [isovalue, INF] to mean "at or above", the opposite of
    // our scalar default. A caller forwarding BOSL2's own argument gets
    // BOSL2's own semantics with no translation and no invert.
    let e = eval_src(
        "levelset(function(x,y,z) sqrt(x*x+y*y+z*z), bounds=[[-30,-30,-30],[30,30,30]], isovalue=[20,1e18], edge=1);");
    assert_eq!(e.bodies.len(), 1);
    let expect = 60.0 * 60.0 * 60.0 - 4.0 / 3.0 * PI_15 * 8000.0;
    assert_near!(sole_body(&e).volume(), expect, 0.01 * expect);
}

#[test]
fn LevelSetRange__ABackwardsRangeWarns() {
    assert!(!(levelset_warnings("levelset(function(x,y,z) x, bounds=[[-1,-1,-1],[1,1,1]], isovalue=[5,1], edge=0.5);")
                     .is_empty()));
}

// -- levelset: 2D ----------------------------------------------------------
//
// CrossSection has no contour extraction, so the contours come from marching
// squares here and are handed to CrossSection(Polygons, FillRule). 2D or 3D
// is decided by `bounds`, not guessed from the field.

#[test]
fn LevelSet2d__AFunctionFieldGivesADisc() {
    let e = eval_src(
        "levelset(function(x,y) sqrt(x*x+y*y), bounds=[[-30,-30],[30,30]], isovalue=20, edge=0.5);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), PI_15 * 400.0, 1.0);
}

#[test]
fn LevelSet2d__AGridFieldGivesTheSameDisc() {
    let e = eval_src(
        "N = 121;\nfunction co(t) = -30 + 60*t/(N-1);\nplane = [for (i=[0:N-1]) [for (j=[0:N-1]) sqrt(co(i)*co(i) + co(j)*co(j)) ]];\nlevelset(plane, bounds=[[-30,-30],[30,30]], isovalue=20);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), PI_15 * 400.0, 1.0);
}

#[test]
fn LevelSet2d__ARangeGivesAnAnnulusWithARealHole() {
    let e = eval_src(
        "levelset(function(x,y) sqrt(x*x+y*y), bounds=[[-30,-30],[30,30]], isovalue=[15,20], edge=0.5);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), PI_15 * 175.0, 1.0);
    assert_eq!(e.bodies[0].flat().num_contour(), 2);   // outer + hole
}

#[test]
fn LevelSet2d__AContourRunningOffTheBoxIsClippedExactly() {
    // The padded ring sits a spacing outside the box, so a contour that meets
    // the edge lands out in the padding. Measured before clipping: a
    // half-plane came out 0.9 * spacing too big along every side it touched,
    // an O(h) error where a closed contour is O(h^2). Clipping to `bounds`
    // removes exactly that, and the answer becomes resolution-independent.
    for edge in ["1", "0.5", "0.25"] {
        let e = eval_src(&["levelset(function(x,y) x, bounds=[[-20,-20],[20,20]], isovalue=[-1e18,0], edge=", edge, ");"].concat());
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].flat().area(), 800.0, 1e-6);
    }
}

#[test]
fn LevelSet2d__IndexOrderIsXThenY() {
    // Asymmetric on purpose: a symmetric field passes even transposed.
    let e = eval_src(
        "levelset(function(x,y) max(abs(x)/5, abs(y)/15), bounds=[[-30,-30],[30,30]], isovalue=1, edge=0.5);");
    assert_eq!(e.bodies.len(), 1);
    let r = e.bodies[0].flat().bounds();
    assert_near!(r.max.x, 5.0, 0.6);
    assert_near!(r.max.y, 15.0, 0.6);
}

#[test]
fn LevelSet2d__SeparateBlobsStaySeparate() {
    let e = eval_src(
        "levelset(function(x,y) min(norm([x-12,y]), norm([x+12,y])), bounds=[[-30,-30],[30,30]], isovalue=8, edge=0.5);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].flat().num_contour(), 2);
    assert_near!(e.bodies[0].flat().area(), 2.0 * PI_15 * 64.0, 1.5);
}

#[test]
fn LevelSet2d__A2dFunctionWithA3dBoundsWarns() {
    assert!(!(levelset_warnings("levelset(function(x,y) x, bounds=[[-1,-1,-1],[1,1,1]], edge=0.5);")
                     .is_empty()));
}

#[test]
fn LevelSet2d__A3dArrayWithA2dBoundsWarns() {
    assert!(!(levelset_warnings("levelset([[[1,2],[3,4]],[[5,6],[7,8]]], bounds=[[0,0],[1,1]]);")
                     .is_empty()));
}

#[test]
fn LevelSet__ASurfaceMeetingTheBoxIsCutCleanly() {
    // Manifold closes the mesh where the surface reaches the edge of the box
    // it is given, and that closure follows the SAMPLE LATTICE -- a visible
    // staircase on anything that touches the boundary. A gyroid touches it
    // everywhere, which is how this was found: the shape looked ragged next
    // to BOSL2's isosurface() of the same field.
    //
    // Sampling a padded box and cutting back makes the cut a plane. The
    // numeric form of that: a half-space is EXACTLY half the box, at every
    // resolution. Before the fix it was resolution-dependent.
    //
    // The 2D path had this fixed already (clipToBounds); 3D did not, because
    // 2D was the case that got measured at the time.
    for edge in ["2", "1", "0.5"] {
        let e = eval_src(&["levelset(function(x,y,z) x, bounds=[[-20,-20,-20],[20,20,20]], isovalue=[-1e18,0], edge=", edge, ");"].concat());
        assert_eq!(e.bodies.len(), 1);
        assert_near!(sole_body(&e).volume(), 32000.0, 1e-6);
    }
}

#[test]
fn LevelSet__PaddingDoesNotDisturbAShapeInsideTheBox() {
    // The padding is sampled outside the requested bounds, so a shape that
    // never reaches the boundary must come out exactly as before.
    let e = eval_src(&[&sphere_field_src(50, 30), "levelset(f, bounds=[[-30,-30,-30],[30,30,30]], isovalue=20);"].concat());
    assert_eq!(e.bodies.len(), 1);
    let analytic = 4.0 / 3.0 * PI_15 * 8000.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.01 * analytic);
    assert_eq!(sole_body(&e).genus(), 0);
}

#[test]
fn LevelSet__AGridFieldIsAlsoCutCleanlyAtTheBox() {
    // The grid intake cannot sample beyond its data, so past the block the
    // sampler clamps -- the edge values run on into the padding -- and the
    // clip to the bounds makes the cut. It used to read "outside" there
    // instead, which closed the surface AT the box face along Manifold's
    // lattice: a waffle-textured staircase inside the bounds that the clip
    // could not reach (#745 on BelfrySCAD). This test then needed one
    // sample layer of slack; a clean cut needs none.
    for edge in ["", ", edge=2", ", edge=[1,2,0.5]"] {
        let e = eval_src(&["N = 41;\nfunction co(t) = -20 + 40*t/(N-1);\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1]) co(i) ]]];\nlevelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=[-1e18,0]", edge, ");"].concat());
        assert_eq!(e.bodies.len(), 1);
        assert_near!(sole_body(&e).volume(), 32000.0, 1e-6);
    }
    // And a curved surface the box cuts through: a sphere of radius 25 in a
    // box of half-width 20. The faces lying flat on x=20 together make the
    // full disc the plane cuts, not a staircase short of it.
    let s = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=25);"].concat());
    assert_eq!(s.bodies.len(), 1);
    let m = sole_body(&s).get_mesh_gl(-1);
    let mut cap_area = 0.0;
    for t in m.tri_verts.chunks_exact(3) {
        let p = [0, 1, 2].map(|k| vert(&m, t[k] as usize));
        if p.iter().all(|p| (p.x - 20.0).abs() < 1e-6) {
            cap_area += 0.5 * length(cross(p[1] - p[0], p[2] - p[0]));
        }
    }
    // The plane x=20 cuts the sphere in a disc of radius sqrt(25^2 - 20^2)
    // = 15, which fits inside the 40x40 face.
    let r = 15.0;
    assert_near!(cap_area, PI_15 * r * r, 0.03 * PI_15 * r * r);
}

#[test]
fn LevelSetFn__VerticesInterpolateAsBOSL2Does() {
    // #745 on BelfrySCAD, second round: a function field is sampled onto a
    // regular grid and marched, as BOSL2's isosurface() does, rather than
    // meshed by Manifold::LevelSet, whose body-centred lattice shaded as
    // dimples. Vertices are interpolated linearly along grid edges, so they
    // are near the surface, not on it: the 1/r field at edge=2 is where that
    // is worst. A per-axis edge must mesh as well as a plain one.
    for edge in ["2", "[1,2,0.4]"] {
        let e = eval_src(&["levelset(function(x,y,z) 5 / norm([x,y,z]), bounds=[[-8,-8,-8],[8,8,8]], isovalue=[1, 1/0], edge=", edge, ");"].concat());
        assert_eq!(e.bodies.len(), 1);
        let m = sole_body(&e).get_mesh_gl(-1);
        let worst = (0..m.num_vert()).map(|v| (length(vert(&m, v)) - 5.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.3);
        assert_eq!(sole_body(&e).genus(), 0);
    }
}

// -- levelset, grid marched directly ---------------------------------------
//
// At its own spacing a grid is marched as it stands (marchingCubes), not
// resampled through Manifold's body-centred lattice -- which meshed a
// trilinear blend of the data and left #745 on BelfrySCAD's metaballs more
// faceted than BOSL2's isosurface(). The signature of marching the grid: a
// vertex sits on a grid EDGE, so at least two of its coordinates are grid
// lines. Manifold's lattice puts most of them on diagonals. The mesher also
// falls back to resampling if Manifold ever refused its mesh, and this is
// what would catch that happening silently.

// Fraction of the body's vertices with two or more coordinates on the grid
// lines lo + i*h. Polygons of 5+ sides get a centroid vertex, which does not
// qualify, so marching the grid scores 0.66-0.81 on the fields below.
// Resampling at an edge 1e-6 away from the grid's scores 0.001-0.024.
fn on_grid_lines(m: &Solid, lo: [f64; 3], h: [f64; 3]) -> f64 {
    let g = m.get_mesh_gl(-1);
    let on_edge = |v: &usize| {
        let p = vert(&g, *v);
        let p = [p.x, p.y, p.z];
        let lines = p.iter().zip(lo.iter().zip(h)).filter(|(p, (lo, h))| {
            let t = (*p - *lo) / h;
            (t - t.round()).abs() < 1e-4
        });
        lines.count() >= 2
    };
    let all = g.num_vert();
    if all == 0 { 0.0 } else { (0..all).filter(on_edge).count() as f64 / all as f64 }
}

#[test]
fn LevelSetGrid__TheDefaultMarchesTheGridItself() {
    let e = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=15);"].concat());
    assert_eq!(e.bodies.len(), 1);
    assert!(on_grid_lines(sole_body(&e), [-20.0; 3], [1.0; 3]) > 0.5);
    assert_eq!(sole_body(&e).genus(), 0);
    let analytic = 4.0 / 3.0 * PI_15 * 15.0 * 15.0 * 15.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.01 * analytic);
    // And edge= naming the grid's own spacing is the same request.
    let same = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=15, edge=[1,1,1]);"].concat());
    assert_eq!(same.bodies.len(), 1);
    assert_eq!(sole_body(&same).num_tri(), sole_body(&e).num_tri());
}

#[test]
fn LevelSetGrid__EdgeWithoutBoundsCentresTheGridOnTheOrigin() {
    // #749 on BelfrySCAD: edge= alone places a field array, its samples
    // edge apart and centred on the origin, as BOSL2's isosurface() places
    // an array given voxel_size. Same mesh as the explicit bounds.
    let e = eval_src(&[&sphere_field_src(41, 20), "levelset(f, isovalue=15, edge=1);"].concat());
    let bounded = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=15);"].concat());
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(bounded.bodies.len(), 1);
    assert_eq!(sole_body(&e).num_tri(), sole_body(&bounded).num_tri());
    assert_near!(sole_body(&e).volume(), sole_body(&bounded).volume(), 1e-9 * sole_body(&bounded).volume());
    assert!(on_grid_lines(sole_body(&e), [-20.0; 3], [1.0; 3]) > 0.5);
}

#[test]
fn LevelSetGrid__AVectorEdgeWithoutBoundsSpacesEachAxis() {
    // Every sample inside, so the solid is the whole box: 5 x 3 x 4 samples
    // at [1, 2, 0.5] span 4 x 4 x 1.5, centred.
    let e = eval_src("f = [for (i=[0:4]) [for (j=[0:2]) [for (k=[0:3]) -1 ]]];\nlevelset(f, edge=[1, 2, 0.5]);");
    assert_eq!(e.bodies.len(), 1);
    let b = sole_body(&e).bounding_box();
    assert_near!(b.min.x, -2.0, 1e-9); assert_near!(b.max.x, 2.0, 1e-9);
    assert_near!(b.min.y, -2.0, 1e-9); assert_near!(b.max.y, 2.0, 1e-9);
    assert_near!(b.min.z, -0.75, 1e-9); assert_near!(b.max.z, 0.75, 1e-9);
}

#[test]
fn LevelSetGrid__AFunctionIsMarchedOnAGridLandingOnTheBounds() {
    // Per-axis edge [1, 2, 0.4] over a 12 x 16 x 7 box: x and y divide it,
    // z does not (17.5 cells), so z is shrunk to 7/18 -- never coarsened --
    // and the grid's last nodes lie exactly on the box. Every vertex is then
    // on a grid edge.
    let e = eval_src("levelset(function(x,y,z) 5 / norm([x,y,z]), isovalue=[1, 1/0], bounds=[[-6,-8,0],[6,8,7]], edge=[1,2,0.4]);");
    assert_eq!(e.bodies.len(), 1);
    assert!(on_grid_lines(sole_body(&e), [-6.0, -8.0, 0.0], [1.0, 2.0, 7.0 / 18.0]) > 0.5);
}

#[test]
fn LevelSetGrid__AnArrayAtAnotherEdgeIsResampledOntoAGridLandingOnTheBounds() {
    // #745 on BelfrySCAD: an array resampled at an edge= not dividing the box
    // cut faces that did not follow the rest of the surface, since
    // LevelSet's lattice did not land on the box. 40/2.7 is 14.8 cells, so
    // the grid is 15 cells of 40/15 and the cut faces are its own.
    let e = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=25, edge=2.7);"].concat());
    assert_eq!(e.bodies.len(), 1);
    assert!(on_grid_lines(sole_body(&e), [-20.0; 3], [40.0 / 15.0; 3]) > 0.5);
}

#[test]
fn LevelSetGrid__A2DFieldArrayIsPlacedByEdgeToo() {
    // field[i][j] says 2D without a bounds to say so.
    let e = eval_src("f = [for (i=[0:4]) [for (j=[0:2]) -1 ]];\nlevelset(f, edge=2);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let r = e.bodies[0].flat().bounds();
    assert_near!(r.min.x, -4.0, 1e-9); assert_near!(r.max.x, 4.0, 1e-9);
    assert_near!(r.min.y, -2.0, 1e-9); assert_near!(r.max.y, 2.0, 1e-9);
}

#[test]
fn LevelSetGrid__A2DGridIsResampledAtADifferentEdge() {
    // As in 3D: edge= beside bounds re-samples the plane (bilinearly), where
    // it used to be ignored. A cone sampled every 2, contoured at r=7.
    let field = "f = [for (i=[0:10]) [for (j=[0:10]) let(x=-10+2*i, y=-10+2*j) sqrt(x*x+y*y) ]];\n";
    let bounds = "bounds=[[-10,-10],[10,10]], isovalue=7";
    let own = eval_src(&[field, "levelset(f, ", bounds, ");"].concat());
    let same = eval_src(&[field, "levelset(f, ", bounds, ", edge=2);"].concat());
    let fine = eval_src(&[field, "levelset(f, ", bounds, ", edge=0.25);"].concat());
    for e in [&own, &same, &fine] {
        assert_eq!(e.bodies.len(), 1);
        assert!(e.bodies[0].section.is_some());
    }
    assert_eq!(same.bodies[0].flat().num_vert(), own.bodies[0].flat().num_vert());
    assert!(fine.bodies[0].flat().num_vert() > 4 * own.bodies[0].flat().num_vert());
    let disc = PI_15 * 49.0;
    assert_near!(fine.bodies[0].flat().area(), disc, 0.03 * disc);
}

#[test]
fn LevelSetGrid__NeitherBoundsNorEdgeSaysWhatIsMissing() {
    let w = levelset_warnings("f = [for (i=[0:4]) [for (j=[0:2]) [for (k=[0:3]) -1 ]]];\nlevelset(f);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("bounds=, or edge="));
    // A function field has no sizes to infer from: bounds stays required.
    let fw = levelset_warnings("levelset(function(x,y,z) x, edge=1);");
    assert_eq!(fw.len(), 1);
    assert!(fw[0].contains("bounds must be"));
}

#[test]
fn LevelSetGrid__ADifferentEdgeStillResamples() {
    let e = eval_src(&[&sphere_field_src(41, 20), "levelset(f, bounds=[[-20,-20,-20],[20,20,20]], isovalue=15, edge=0.7);"].concat());
    assert_eq!(e.bodies.len(), 1);
    assert!(on_grid_lines(sole_body(&e), [-20.0; 3], [1.0; 3]) < 0.1);
}

#[test]
fn LevelSetGrid__SaddlesEverywhereStillCloseTheMesh() {
    // Random samples: ambiguous faces in every direction, which is where a
    // per-cell table cracks. A crack would fail Manifold's check and fall
    // back to resampling, so the vertices would leave the grid lines.
    for iso in ["0", "[-0.3, 0.4], invert=true"] {
        let e = eval_src(&["r = rands(-1, 1, 20*20*20, 42);\nf = [for (i=[0:19]) [for (j=[0:19]) [for (k=[0:19]) r[(i*20+j)*20+k] ]]];\nlevelset(f, bounds=[[0,0,0],[19,19,19]], isovalue=", iso, ");"].concat());
        assert_eq!(e.bodies.len(), 1);
        assert!(on_grid_lines(sole_body(&e), [0.0; 3], [1.0; 3]) > 0.5);
        assert!(sole_body(&e).volume() > 0.0);
    }
}

#[test]
fn LevelSetGrid__SamplesExactlyOnTheIsovalueStayManifold() {
    // Integer data at an integer isovalue: crossings land ON grid corners,
    // so several edges share a vertex position. The old resample of this
    // exported 4 non-manifold edges and 2 duplicate faces.
    let e = eval_src(
        "f = [for (i=[0:9]) [for (j=[0:9]) [for (k=[0:9]) (i+j+k) % 3 ]]];\nlevelset(f, bounds=[[0,0,0],[9,9,9]], isovalue=1);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).status(), MeshError::NoError);
    assert!(on_grid_lines(sole_body(&e), [0.0; 3], [1.0; 3]) > 0.5);
}

#[test]
fn LevelSetGrid__UnequalSpacingPerAxisIsMarchedAsIs() {
    // 31 samples over 20 x 40 x 10: three different spacings, no common edge
    // to resample at. A unit-ball field becomes an ellipsoid of semi-axes
    // 8, 16 and 4 at isovalue 0.8.
    let e = eval_src(
        "N = 31;\nf = [for (i=[0:N-1]) [for (j=[0:N-1]) [for (k=[0:N-1])\n      norm([(i-15)/15, (j-15)/15, (k-15)/15]) ]]];\nlevelset(f, bounds=[[-10,-20,-5],[10,20,5]], isovalue=0.8);");
    assert_eq!(e.bodies.len(), 1);
    assert!(on_grid_lines(sole_body(&e), [-10.0, -20.0, -5.0], [20.0 / 30.0, 40.0 / 30.0, 10.0 / 30.0]) > 0.5);
    let analytic = 4.0 / 3.0 * PI_15 * 8.0 * 16.0 * 4.0;
    assert_near!(sole_body(&e).volume(), analytic, 0.02 * analytic);
}

// -- 2D union keeps every colour (bug report: "multiple colors inside a
// union(), only one color is used") -----------------------------------

// (colour, area) per 2D body, in result order.
fn coloured_areas(bodies: &[ColoredBody]) -> Vec<([f32; 4], f64)> {
    let flat = bodies.iter().filter(|b| b.section.is_some());
    flat.map(|b| (b.color.unwrap_or_default(), b.flat().area())).collect()
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[test]
fn Union2dColor__KeepsOneBodyPerColour() {
    // A CrossSection has no per-edge provenance for attachTriColors to read
    // back afterwards, so 2D keeps colour by staying in separate parts.
    // Before this, both squares came out red -- the first child's colour
    // for the whole merged section, where OpenSCAD draws red AND blue.
    let e = eval_src("union() { color(\"red\") square(10); color(\"blue\") translate([12,0]) square(10); }");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, RED);
    assert_eq!(parts[1].0, BLUE);
    assert_near!(parts[0].1, 100.0, 1e-6);
    assert_near!(parts[1].1, 100.0, 1e-6);
}

#[test]
fn Union2dColor__OneColourStaysOneBody() {
    // Splitting per colour must not split per child: two red squares are
    // one red shape, as they always were.
    let e = eval_src("union() { color(\"red\") square(10); color(\"red\") translate([12,0]) square(10); }");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, RED);
    assert_near!(parts[0].1, 200.0, 1e-6);
}

#[test]
fn Union2dColor__AnUncolouredUnionIsStillASingleBody() {
    let e = eval_src("union() { square(10); translate([12,0]) square(10); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(!e.bodies[0].color.is_some());
}

#[test]
fn Union2dColor__TheLaterColourWinsAnOverlap() {
    // Painter's order, the same rule splitBodiesForExport applies to
    // overlapping 3D solids -- and what OpenSCAD's own preview shows.
    let e = eval_src(
        "union() { color(\"red\") square(10); color(\"blue\") translate([5,5]) square(10); }");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, RED);
    assert_eq!(parts[1].0, BLUE);
    // Blue keeps its whole square; red is notched by the 5x5 overlap.
    assert_near!(parts[1].1, 100.0, 1e-6);
    assert_near!(parts[0].1, 75.0, 1e-6);
}

#[test]
fn Union2dColor__DifferenceCutsEveryColouredPart() {
    let e = eval_src(
        "difference() {  union() { color(\"red\") square(10); color(\"blue\") translate([10,0]) square(10); }  translate([5,0]) square(10);}");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 2);
    // The cut spans both: 5 wide off red's right, 5 off blue's left.
    assert_near!(parts[0].1, 50.0, 1e-6);
    assert_near!(parts[1].1, 50.0, 1e-6);
}

#[test]
fn Union2dColor__IntersectionKeepsColoursToo() {
    let e = eval_src(
        "intersection() {  union() { color(\"red\") square(10); color(\"blue\") translate([10,0]) square(10); }  translate([5,0]) square(10);}");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, RED);
    assert_eq!(parts[1].0, BLUE);
    assert_near!(parts[0].1, 50.0, 1e-6);
    assert_near!(parts[1].1, 50.0, 1e-6);
}

#[test]
fn Union2dColor__APartCutAwayEntirelyIsDropped() {
    let e = eval_src(
        "difference() {  union() { color(\"red\") square(10); color(\"blue\") translate([20,0]) square(10); }  square(10);}");
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, BLUE);
}

#[test]
fn Union2dColor__ExtrudingAColouredUnionStillDropsColour() {
    // Not a bug, and checked against the real binary: OpenSCAD's own
    // linear_extrude of coloured 2D children draws the default colour too.
    // Splitting 2D by colour must not accidentally start colouring these.
    let e = eval_src(
        "linear_extrude(5) union() { color(\"red\") square(10); color(\"blue\") translate([12,0]) square(10); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert!(!e.bodies[0].color.is_some());
    assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-6);
}

// -- 3D colour survives a merge (BelfrySCAD #372) -------------------------

fn distinct_tri_colors(b: &ColoredBody) -> BTreeSet<[u32; 4]> {
    b.tri_colors.iter().flatten().map(|c| c.map(f32::to_bits)).collect()
}

#[test]
fn Union3dColor__ColourAppliedToForwardedChildrenSurvivesTheMerge() {
    // The reported case, reduced out of BOSL2. Its stroke() colours what
    // it draws through exactly this shape -- a module that wraps FORWARDED
    // children in color(). The children were generated in the caller's
    // context, where there is no colour, so tagGenerated() recorded them as
    // uncoloured; color() then stamped cb.color and nothing else. After the
    // merge, attachTriColors had only run IDs to go on, every one of them
    // looked uncoloured, they all "matched", and the union kept the first
    // child's colour -- the whole model came out red.
    let e = eval_src(
        "module setcolor(clr) { color(clr) children(); }\nunion() {  setcolor(\"red\") cube(10);  translate([12,0,0]) cube(10);}");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let colours = distinct_tri_colors(&e.bodies[0]);
    assert_eq!(colours.len(), 2);
    assert!(colours.contains(&RED.map(f32::to_bits)));
}

#[test]
fn Union3dColor__AnUncolouredChildDoesNotInheritTheColouredOne() {
    // perRunColor's fallback used to be cb.color -- the FIRST child's
    // colour -- so an uncoloured sibling looked identically coloured, the
    // "do the colours differ?" test said no, and nothing was tagged at all.
    let e = eval_src(
        "union() { color(\"red\") cube(10); translate([12,0,0]) cube(10); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let colours = distinct_tri_colors(&e.bodies[0]);
    assert_eq!(colours.len(), 2);
    assert!(colours.contains(&RED.map(f32::to_bits)));
    // ... and the other half is the default, not red.
    for c in colours.iter().map(|c| c.map(f32::from_bits)).filter(|c| *c != RED) {
        assert_ne!(c[0], 1.0);
    }
}

#[test]
fn Union3dColor__EveryTriangleIsAccountedFor() {
    // triColors must index the body's CURRENT mesh exactly: the renderer
    // masks its vertex arrays with it, so a stale length is an IndexError
    // and a blank viewport, not a wrong colour.
    let e = eval_src(
        "union() { color(\"red\") cube(10); color(\"blue\") translate([12,0,0]) cube(10); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    assert_eq!(e.bodies[0].tri_colors.as_ref().unwrap().len(), e.bodies[0].solid().get_mesh_gl(-1).tri_verts.len() / 3);
}

#[test]
fn Union3dColor__SimplifyDropsPerTriangleColoursRatherThanKeepingStaleOnes() {
    // Decimation changes the triangle count; an array indexed against the
    // old one cannot be salvaged, and handing it on crashes the renderer.
    let e = eval_src(
        "simplify(0.5) union() {  color(\"red\") sphere(10, $fn=32);  color(\"blue\") translate([25,0,0]) sphere(10, $fn=32);}");
    assert!(!e.bodies.is_empty());
    for b in &e.bodies {
        if let (Some(body), Some(colors)) = (&b.body, &b.tri_colors) {
            assert_eq!(colors.len(), body.get_mesh_gl(-1).tri_verts.len() / 3);
        }
    }
}

// ColoredBody::knownEmpty: the emptiness test asks Manifold once and the
// answer rides along on the copies a transform makes, so a transform chain
// never materialises its child just to be asked "are you empty?". An empty
// body stays exempt from the dimension rules however deep it is buried.
#[test]
fn MixedDimensions__EmptyBodyUnderTransformsStillDoesNotFixTheDimension() {
    assert!(dim_warnings("union() { square(4); translate([0,0,1]) rotate(10) scale(2) difference() { cube(1); cube(3, center=true); } }")
                    .is_empty());
    let e = eval_src("translate([1,0,0]) translate([0,1,0]) cube(1);");
    assert_eq!(e.bodies.len(), 1);
    // Set by the inner translate's own dimension check on the cube, then
    // carried through both transforms' struct copies.
    assert_eq!(e.bodies[0].known_empty, Some(false));
}

#[test]
fn CsgTree__InnerNodeBodiesAreReleasedOnceTheParentHasConsumedThem() {
    let e = eval_src("translate([1,0,0]) union() { cube(1); sphere(1); }");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].bodies.borrow().len(), 1);
    assert_eq!(e.tree[0].children.len(), 1);
    assert!(e.tree[0].children[0].bodies.borrow().is_empty());
    assert!(e.tree[0].children[0].children.iter().all(|leaf| leaf.bodies.borrow().is_empty()));
    let plain = eval_src("union() { cube(1); sphere(1); }"); // the union really was consumed first
    assert_near!(e.bodies[0].solid().volume(), plain.bodies[0].solid().volume(), 1e-9);
}

// -- mesh_repair() ----------------------------------------------------------
//
// Issue #190, out of BelfrySCAD #521: a mesh that is almost closed is not a
// solid, and nothing in the language could make it one. The repair itself is
// repairMesh()'s, already covered in test_mesh_check.cpp; these cover the
// module -- that it reaches the raw soup polyhedron() keeps, that the result
// is a real solid, and that tolerance does what it claims.

// A 20-cube with its lid left off: five faces, four boundary edges.
const OPEN_CUBE: &str = "polyhedron(points=[[-10,-10,-10],[10,-10,-10],[10,10,-10],[-10,10,-10],                   [-10,-10, 10],[10,-10, 10],[10,10, 10],[-10,10, 10]],           faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3]]);";

/// The first message with `needle` in it, or nothing.
fn first_with(e: &Evaluated, needle: &str) -> String {
    e.messages().into_iter().find(|m| m.contains(needle)).unwrap_or_default()
}

#[test]
fn MeshRepairModule__TurnsAnOpenMeshIntoASolid() {
    // Unrepaired, polyhedron() cannot build a Manifold at all: it keeps the
    // triangle soup for display and leaves an EMPTY body behind.
    let broken = eval_src(OPEN_CUBE);
    assert_eq!(broken.bodies.len(), 1);
    assert!(broken.bodies[0].raw_mesh.is_some());
    assert_double_eq!(broken.bodies[0].solid().volume(), 0.0);

    let fixed = eval_src(&["mesh_repair() ", OPEN_CUBE].concat());
    assert_eq!(fixed.bodies.len(), 1);
    // The soup is gone: splitByRole() would otherwise keep pulling this
    // aside as un-CSG-able, which is the thing the repair just fixed.
    assert!(!fixed.bodies[0].raw_mesh.is_some());
    assert_near!(fixed.bodies[0].solid().volume(), 20.0 * 20.0 * 20.0, 1e-6);
    assert_eq!(fixed.bodies[0].solid().status(), MeshError::NoError);
}

#[test]
fn MeshRepairModule__TheResultCanTakePartInCSG() {
    // The whole point. An unrepaired open mesh is display-only.
    let cut = eval_src(&["difference() { mesh_repair() ", OPEN_CUBE, " cube(10, center=true); }"].concat());
    assert_eq!(cut.bodies.len(), 1);
    assert_near!(cut.bodies[0].solid().volume(), 20.0 * 20.0 * 20.0 - 10.0 * 10.0 * 10.0, 1e-6);
}

#[test]
fn MeshRepairModule__SaysWhatItDid() {
    let said = first_with(&eval_src(&format!("mesh_repair() {OPEN_CUBE}")), "mesh_repair");
    assert!(said.contains("hole filled"));
}

#[test]
fn MeshRepairModule__LeavesAClosedMeshAloneAndSaysNothing() {
    let closed = "cube(10, center=true);";
    let e = eval_src(&format!("mesh_repair() {closed}"));
    assert_eq!(first_with(&e, ""), "");
    assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-6);
}

#[test]
fn MeshRepairModule__ToleranceWeldsVerticesThatTheDefaultLeavesSplit() {
    // Two cubes sharing a face, with the shared corners 1e-3 apart -- far
    // above GRID_FINE, so the default welds nothing and only hole filling
    // closes it. A tolerance covering the gap welds instead, and the two
    // routes are distinguishable by triangle count: filling ADDS faces.
    let split = "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],                   [0,0,10],[10,0,10],[10,10,10],[0.001,10,10]],           faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]]);";
    let tight = eval_src(&["mesh_repair() ", split].concat());
    let loose = eval_src(&["mesh_repair(0.01) ", split].concat());
    assert_eq!(tight.bodies.len(), 1);
    assert_eq!(loose.bodies.len(), 1);
    // Both must end up solid; the looser weld should not need more geometry
    // than the tighter one.
    assert_eq!(tight.bodies[0].solid().status(), MeshError::NoError);
    assert_eq!(loose.bodies[0].solid().status(), MeshError::NoError);
    assert!(loose.bodies[0].solid().num_tri() <= tight.bodies[0].solid().num_tri());
    let named = eval_src(&["mesh_repair(tolerance=0.01) ", split].concat());
    assert_eq!(named.bodies.len(), 1);
    assert_eq!(named.bodies[0].solid().num_tri(), loose.bodies[0].solid().num_tri());
}

#[test]
fn MeshRepairModule__RejectsANegativeTolerance() {
    // polyhedron() warns about the open mesh first, so pick out ours.
    let said = first_with(&eval_src(&format!("mesh_repair(-1) {OPEN_CUBE}")), "mesh_repair");
    assert!(said.contains("must not be negative"));
}

#[test]
fn MeshRepairModule__IsAdvertisedBySupportedFeature() {
    // A portable script guards on the capability before calling the module,
    // since mesh_repair() is an extension and will not parse upstream.
    let said = first_with(&eval_src("echo(supported_feature(\"mesh-repair\"));"), "");
    assert!(said.contains("1"));
}

// BelfrySCAD#1261: pieces of a 2D union that miss each other by rounding
// error alone are one shape, as they are on screen; a real gap stays a gap.
#[test]
fn Union2d__PiecesMissingByRoundingErrorAreJoined() {
    let pieces = "square(10); translate([10 + 3e-7, 0]) square([1, 10]);";
    let u = eval_src(&["union() { ", pieces, " }"].concat());
    assert_eq!(u.bodies.len(), 1);
    assert_eq!(u.bodies[0].flat().num_contour(), 1);
    assert_near!(u.bodies[0].flat().area(), 110.0, 1e-4);
    // linear_extrude's own union of its children, too.
    let x = eval_src(&["linear_extrude(1) { ", pieces, " }"].concat());
    assert_eq!(x.bodies.len(), 1);
    assert_eq!(x.bodies[0].solid().decompose().len(), 1);
    let gap = eval_src("union() { square(10); translate([10.001, 0]) square([1, 10]); }");
    assert_eq!(gap.bodies[0].flat().num_contour(), 2);
}

// Not in the C++ tests: clipper2-rust 2.x leaves a spike at each crossing here.
#[test]
fn Union2d__CrossingCirclesLeaveNoSpikes() {
    let u = eval_src("union() { circle(2, $fn=32); translate([1,0]) circle(2, $fn=32); }");
    assert_eq!(u.bodies[0].flat().num_vert(), 40);
}

// Clipper2 filled one of this frame's eight holes: two crossings rounded to
// one point, and the hole they closed off was thrown away as a stray loop
// (vendor/clipper2-rust/PATCH.md). It is the end of BOSL2's sparse_wall().
#[test]
fn Union2d__AHoleClosedByRoundingIsKept() {
    let u = eval_src(
        "k = 0.5428571428571428; h = 5.689230786211394;
        union() {
          difference() { square([40,100],center=true); square([30,90],center=true); }
          for (y=[-38,38]) translate([0,y]) for (s=[-k,k])
            multmatrix([[1,0,0,0],[s,1,0,0],[0,0,1,0],[0,0,0,1]]) square([35,h],center=true);
        }",
    );
    assert_eq!(u.bodies.len(), 1);
    let cs = u.bodies[0].flat();
    // The shape is its own mirror image, so each half covers as much.
    let half = |y: &str| {
        let e = eval_src(&["translate([-20,", y, "]) square([40,50]);"].concat());
        cs.meet(&e.bodies[0].flat()).area()
    };
    assert_near!(half("0"), half("-50"), 1e-4);
    assert_eq!(cs.num_contour(), 8);
}

// Not in the C++ tests: the case above came out right here even before the
// fix, and this one, sparse_wall2d([40,100], strut=2), did not. The area is
// what OpenSCAD 2022.08.22 gives.
#[test]
fn Union2d__TheHolesOfAThinSparseWallAreKept() {
    let u = eval_src(
        "k = 0.5157894736842106;
        union() {
          difference() { square([40,100],center=true); square([36,96],center=true); }
          for (y=[-39.2:19.6:39.2]) translate([0,y]) {
            multmatrix([[1,0,0,0],[-k,1,0,0],[0,0,1,0],[0,0,0,1]]) square([38,2.2503677754211067],center=true);
            multmatrix([[1,0,0,0],[k,1,0,0],[0,0,1,0],[0,0,0,1]]) square([38,2.2503677754211067],center=true);
          }
        }",
    );
    let cs = u.bodies[0].flat();
    assert_near!(cs.area(), 1313.844, 1e-2);
    assert_eq!(cs.num_contour(), 17);
}

// Not in the C++ tests, as Clipper2 is right there: a speck beyond the rest had its area computed
// with the wrong sign at some places, was taken for a hole, and all of the union went.
#[test]
fn Union2d__ASpeckBesideAShapeDoesNotEmptyTheUnion() {
    for x in [721, 805, 833, 850] {
        let u = eval_src(&format!("union() {{ square(500); translate([{x}/3, 900.1]) square(1e-6); }}"));
        assert_eq!(u.bodies.len(), 1, "{x}");
        assert_near!(u.bodies[0].flat().area(), 250000.0, 1e-3);
    }
}

// BelfrySCAD#1280: closing hairlines left edges of almost no length, and
// offset(delta=) drew a long spike from some of them. The parts here are well
// apart, so offsetting their union is offsetting each one.
const PETALS: &str = "module petal(r) rotate(r) hull() {
      translate([14, 0]) square(3.3, center=true);
      translate([35, 0]) circle(d=11.5, $fa=0.5, $fs=0.4); }
    ";

fn one_petal() -> f64 {
    eval_src(&[PETALS, "offset(delta=0.5) petal(0);"].concat()).bodies[0].flat().area()
}

#[test]
fn Union2d__PartsThatDoNotMeetAreLeftAlone() {
    let all = eval_src(&[PETALS, "offset(delta=0.5) for (r = [0:30:359]) petal(r);"].concat());
    assert_eq!(all.bodies.len(), 1);
    assert_eq!(all.bodies[0].flat().num_contour(), 12);
    assert_near!(all.bodies[0].flat().area(), 12.0 * one_petal(), 1e-3);
}

// The same with one real hairline to close elsewhere in the union.
#[test]
fn Union2d__ClosingAHairlineLeavesNoSpikesForOffset() {
    let joined = "translate([100, 0]) { square(10); translate([10 + 3e-7, 0]) square([1, 10]); }";
    let all = eval_src(&[PETALS, "offset(delta=0.5) { for (r = [0:30:359]) petal(r); ", joined, " }"].concat());
    assert_eq!(all.bodies.len(), 1);
    assert_eq!(all.bodies[0].flat().num_contour(), 13);
    assert_near!(all.bodies[0].flat().area(), 12.0 * one_petal() + 12.0 * 11.0, 1e-3);
}

// Two halves of a frame that miss each other at both ends: two contours
// before, and two after (the outline and its hole), but they were joined.
#[test]
fn Union2d__AJoinThatMakesAHoleCounts() {
    let u = eval_src(
        "module half() difference() { square([10, 20]); translate([5, 5]) square([6, 10]); }
        union() { half(); translate([20 + 3e-7, 0]) mirror([1, 0]) half(); }",
    );
    assert_eq!(u.bodies.len(), 1);
    assert_eq!(u.bodies[0].flat().decompose().len(), 1);
    assert_near!(u.bodies[0].flat().area(), 300.0, 1e-4);
}

// A crack with a dead end: closing it changes neither the number of outlines
// nor of holes, only how long the outline is.
#[test]
fn Union2d__ADeadEndHairlineIsClosed() {
    let u = eval_src(
        "union() { square(10); translate([10 + 3e-7, 0]) square(10);
          translate([9, 0]) square([2, 3]); translate([40, 0]) square(10); }",
    );
    assert_eq!(u.bodies.len(), 1);
    let mut around = 0.0;
    for path in u.bodies[0].flat().polygons() {
        for (i, p) in path.iter().enumerate() {
            let q = path[(i + 1) % path.len()];
            around += (p.x - q.x).hypot(p.y - q.y);
        }
    }
    assert_near!(around, 60.0 + 40.0, 1e-3);
}

// A union takes all its parts in one pass. It covers what it did when they
// were added one by one: tiles that share edges are one square ...
#[test]
fn Union2d__TilesThatShareEdgesAreOneShape() {
    let e = eval_src("union() { for (i=[0:19]) for (j=[0:19]) translate([i, j]) square(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].flat().num_contour(), 1);
    assert_near!(e.bodies[0].flat().area(), 400.0, 1e-6);
}

// ... and a hole stays only where no other part covers it: here each frame
// but the first has its hole covered by the frame before it.
#[test]
fn Union2d__OnlyUncoveredHolesAreLeft() {
    let e = eval_src(
        "linear_extrude(1) for (i=[0:9]) translate([i * 5, 0])
        difference() { square(10); translate([1, 4]) square(2); }",
    );
    assert_near!(sole_body(&e).volume(), 550.0 - 4.0, 1e-6);
}

// Statements of one colour in a row are united together; the painter's order
// between colours stays.
#[test]
fn Union2dColor__AColourComesBackAfterAnother() {
    let e = eval_src(
        "union() { color(\"red\") square(10); color(\"red\") translate([5, 0]) square(10);
        color(\"blue\") translate([10, 0]) square(10); color(\"red\") translate([18, 0]) square(10); }",
    );
    let parts = coloured_areas(&e.bodies);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, RED);
    assert_near!(parts[0].1, 100.0 + 100.0, 1e-6);
    assert_near!(parts[1].1, 80.0, 1e-6);
}

// One statement with two colours: it covers what came before it, not itself.
#[test]
fn Union2dColor__AStatementOfTwoColoursCoversWhatCameBefore() {
    // Whichever of the two comes first.
    for order in ["[0, 1]", "[1, 0]"] {
        let e = eval_src(&format!(
            "union() {{ color(\"red\") square(10);
            for (i={order}) color(i == 0 ? \"blue\" : \"red\") translate([i == 0 ? 5 : 12, 0]) square(10); }}"
        ));
        let parts = coloured_areas(&e.bodies);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, RED);
        assert_near!(parts[0].1, 50.0 + 100.0, 1e-6);
        assert_near!(parts[1].1, 100.0, 1e-6);
    }
}
