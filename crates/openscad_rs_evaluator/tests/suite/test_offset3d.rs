//! offset() of a solid: r=, delta= and delta= chamfer=true, outward and inward. Exact cases only: each
//! has an analytic volume or an exact Minkowski sum to compare with.

use crate::common::*;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::builtins::offset3d::{clean_shells, corner_points, is_convex_offset};
use std::f64::consts::PI;

/// An L: a 20x10x10 block with an 11x12x6 step cut out of one end.
const L: &str = "difference() { cube([20, 10, 10]); translate([10, -1, 5]) cube([11, 12, 6]); }";
/// A block with a through hole, a boss on top and a notch out of one edge: saddle vertices everywhere.
const PART: &str = "union() { difference() { cube([20, 20, 10]); translate([7, 7, -1]) cube([6, 6, 12]); \
    translate([16, -1, 7]) cube([4, 22, 3]); } translate([2, 2, 10]) cube([5, 5, 4]);}";
const OCTAHEDRON: &str = "polyhedron([[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]],\
    [[0,2,4],[2,1,4],[1,3,4],[3,0,4],[2,0,5],[1,2,5],[3,1,5],[0,3,5]]);";

fn solid(src: &str) -> Solid {
    Solid::batch(OpType::Add, eval_src(src).bodies.into_iter().filter_map(|b| b.body).collect())
}
fn vol(src: &str) -> f64 {
    solid(src).volume()
}
/// Relative: every piece is grown by 1e-9 of the part's size, so that two offsets meeting exactly
/// overlap rather than touch.
fn expect_vol(src: &str, want: f64) {
    assert_near!(vol(src), want, 1e-6 * want.abs().max(1.0));
}
fn symdiff(a: &Solid, b: &Solid) -> f64 {
    a.clone().minus(b).volume() + b.clone().minus(a).volume()
}

#[test]
fn Offset3D__CubeEveryModeBothWays() {
    expect_vol("offset(delta=1) cube(10);", 1728.0);
    expect_vol("offset(delta=1, chamfer=true) cube(10);", 1000.0 + 600.0 + 60.0 + 8.0 / 6.0);
    // Inward every mode is the same cube: a convex solid has no corner to round.
    expect_vol("offset(delta=-1) cube(10);", 512.0);
    expect_vol("offset(delta=-1, chamfer=true) cube(10);", 512.0);
    expect_vol("offset(r=-1, $fn=24) cube(10);", 512.0);
    // r= outward is the Minkowski sum with an inscribed ball: a little under
    // the true rounded cube. ($fn as for 2D: the default gives r=1 five sides.)
    let exact = 1600.0 + 120.0 * PI / 4.0 + 4.0 / 3.0 * PI;
    let r = vol("offset(r=1, $fn=24) cube(10);");
    assert!(r < exact);
    assert!(r > exact * 0.99);
}

#[test]
fn Offset3D__ConvexMiteredOffsetIsExact() {
    // A convex solid's delta= offset is built as one hull: a 64-sided prism
    // grows to the 64-gon whose apothem is one more, extruded 2 taller.
    let n = 64.0;
    let a = 5.0 * (PI / n).cos() + 1.0;
    expect_vol("offset(delta=1) cylinder(h=10, r=5, $fn=64);", 12.0 * n * a * a * (PI / n).tan());
}

#[test]
fn Offset3D__ThinPlateVanishesInward() {
    assert_near!(vol("offset(delta=-1) cube([10, 10, 1.5]);"), 0, 1e-9);
    assert_near!(vol("offset(r=-1) cube([10, 10, 1.5]);"), 0, 1e-9);
}

#[test]
fn Offset3D__LShapeMatchesAnalyticVolumes() {
    expect_vol(&format!("offset(delta=1) {L}"), 2568.0);
    expect_vol(&format!("offset(delta=-1) {L}"), 752.0);
    expect_vol(&format!("offset(delta=-1, chamfer=true) {L}"), 756.0);
    // r= inward rounds the one concave edge (8 long) with the faceted ball.
    assert_near!(vol(&format!("offset(r=-1, $fn=24) {L}")), (94.0 + 1.0 - PI / 4.0) * 8.0, 2e-3 * 752.0);
}

#[test]
fn Offset3D__OrthogonalPartMatchesMinkowski() {
    for d in [1.0, 2.5] {
        let ds = d.to_string();
        let cube = &format!("cube({}, center=true);", 2.0 * d);
        let octa = &format!("scale({ds}) {OCTAHEDRON}");
        let want = solid(&format!("minkowski() {{ {PART}{cube} }}"));
        assert!(symdiff(&solid(&format!("offset(delta={ds}) {PART}")), &want) < 1e-6 * want.volume());
        let ref_c = solid(&format!("minkowski() {{ {PART}{octa} }}"));
        assert!(symdiff(&solid(&format!("offset(delta={ds}, chamfer=true) {PART}")), &ref_c) < 1e-6 * ref_c.volume());
        let er = solid(&format!("minkowski_difference() {{ {PART}{cube} }}"));
        assert!(symdiff(&solid(&format!("offset(delta=-{ds}) {PART}")), &er) < 1e-6 * er.volume());
        let er_c = solid(&format!("minkowski_difference() {{ {PART}{octa} }}"));
        assert!(symdiff(&solid(&format!("offset(delta=-{ds}, chamfer=true) {PART}")), &er_c) < 1e-6 * er_c.volume());
    }
}

#[test]
fn Offset3D__TopologyChangesAreKept() {
    // A ring with a 4-wide hole: kept at delta=1, closed at delta=2.5.
    let ring = "difference() { cube([12, 12, 4]); translate([4, 4, -1]) cube([4, 4, 6]); }";
    assert_eq!(solid(&format!("offset(delta=1) {ring}")).genus(), 1);
    let closed = solid(&format!("offset(delta=2.5) {ring}"));
    assert_eq!(closed.genus(), 0);
    assert_eq!(closed.decompose().len(), 1);
    // A U whose 3-thick base vanishes at delta=-2: the two arms come apart.
    let U = "difference() { cube([20, 10, 15]); translate([5, -1, 3]) cube([10, 12, 20]); }";
    assert_eq!(solid(&format!("offset(delta=-2) {U}")).decompose().len(), 2);
    assert_eq!(solid(&format!("offset(delta=-1) {U}")).decompose().len(), 1);
}

#[test]
fn Offset3D__TouchingAtExactlyTheDistanceJoinsEveryContact() {
    // Grown by 0.5 with chamfers, two parts of this block meet in two places at
    // once: genus -1 (two shells) just short of 0.5, genus 1 just past it. At
    // exactly 0.5 touching counts as joined, at both contacts -- Manifold's own
    // Minkowski sum joins only one of them there (genus 0).
    let P =
        "difference() { difference() { difference() { union() { union() { union() { cube(8); translate([2, -2, -2]) cube([5, 1, 4]); } translate([3, 3, -2]) cube([5, 4, 6]); } translate([6, 6, -1]) cube([2, 6, 4]); } translate([2, 7, -1]) cube([5, 6, 6]); } translate([4, 2, 5]) cube([3, 1, 3]); } translate([2, -1, -2]) cube([2, 6, 6]); }";
    let o = solid(&format!("offset(delta=0.5, chamfer=true) {P}"));
    assert_eq!(o.decompose().len(), 1);
    assert_eq!(o.genus(), 1);
    assert_near!(o.volume(), 818.75, 1e-6 * 818.75);
}

#[test]
fn Offset3D__SplitEdgesGiveTheSameOffset() {
    // A 10-cube whose faces are each a 2x2 grid: every edge is two triangle
    // edges and every face eight triangles. Its offset is the plain cube's.
    // (The halves of a split edge once got a wedge each, meeting face to face;
    // on t41 seed 18's refine(2) that left a zero-width crack, genus 1, that
    // cost 0.27 of volume. This cube came out right even then: it guards the
    // one-wedge-per-straight-edge path, it does not reproduce that crack.)
    let grid =
    "polyhedron([[0,0,0],[0,0,5],[0,0,10],[0,5,0],[0,5,5],[0,5,10],[0,10,0],[0,10,5],[0,10,10],[5,0,0],[5,0,5],[5,0,10],[5,5,0],[5,5,10],[5,10,0],[5,10,5],[5,10,10],[10,0,0],[10,0,5],[10,0,10],[10,5,0],[10,5,5],[10,5,10],[10,10,0],[10,10,5],[10,10,10]], [[0,3,4],[0,4,1],[1,4,5],[1,5,2],[3,6,7],[3,7,4],[4,7,8],[4,8,5],[18,21,20],[18,20,17],[19,22,21],[19,21,18],[21,24,23],[21,23,20],[22,25,24],[22,24,21],[1,10,9],[1,9,0],[2,11,10],[2,10,1],[10,18,17],[10,17,9],[11,19,18],[11,18,10],[6,14,15],[6,15,7],[7,15,16],[7,16,8],[14,23,24],[14,24,15],[15,24,25],[15,25,16],[0,9,12],[0,12,3],[3,12,14],[3,14,6],[9,17,20],[9,20,12],[12,20,23],[12,23,14],[5,13,11],[5,11,2],[8,16,13],[8,13,5],[13,22,19],[13,19,11],[16,25,22],[16,22,13]]);";
    assert_near!(vol(grid), 1000, 1e-9);
    for mode in ["delta=1", "delta=1, chamfer=true", "delta=-1", "delta=-1, chamfer=true"] {
        let a = solid(&format!("offset({mode}) cube(10);"));
        let b = solid(&format!("offset({mode}) {grid}"));
        assert_near!(b.volume(), a.volume(), 1e-6 * a.volume());
        assert_eq!(b.genus(), 0);
        assert_eq!(b.decompose().len(), 1);
    }
}

/// A cube(2) of 3x3x3 points, each side four squares, with every coordinate moved by up to 2e: what a
/// part made with rotate() or trigonometry is like.
fn uneven(e: &str) -> String {
    format!("e={e}; {}", "D=[[1,0,0],[0,1,0],[0,0,1]];
        function j(q)=let(k=q.x+8*q.y+32*q.z+103)[k%5-2,floor(k/5)%5-2,floor(k/25)%5-2]*e;
        Q=[for(x=[0:1],y=[0:1],z=[0:1],a=[0:2]) let(c=[x,y,z],s=c[a],u=D[(a+1)%3],v=D[(a+2)%3],o=c+s*D[a])
           s==1?[o,o+v,o+u+v,o+u]:[o,o+u,o+u+v,o+v]];
        module part() polyhedron([for(x=[0:2],y=[0:2],z=[0:2])[x,y,z]+j([x,y,z])],
                                 [for(q=Q)[for(p=q)p.x*9+p.y*3+p.z]]);")
}

#[test]
fn Offset3D__SidesFlatToRoundingKeepTheirSlabs() {
    // Points along a side sort by their rounding, and one that came before a corner took the corner out
    // of the slab: 32.94 at 1e-13.
    for e in ["1e-15", "1e-13", "1e-11"] {
        let grown = vol(&format!("{} offset(delta=0.75, chamfer=true) part();", uneven(e)));
        assert_near!(grown, 8.0 + 18.0 + 12.0 * 0.75 * 0.75 + 8.0 * 0.75f64.powi(3) / 6.0, 1e-6);
        assert_near!(vol(&format!("{} offset(delta=-0.5, chamfer=true) part();", uneven(e))), 1.0, 1e-6);
    }
}

#[test]
fn Offset3D__SidesFlatToAHairKeepTheirCorners() {
    // A neighbour 1e-9 in front of a side made the corner a saddle, which has no miter: the corner came
    // out cut off, 0.04 short.
    for e in ["3e-10", "3e-9", "3e-8"] {
        assert_near!(vol(&format!("{} offset(delta=0.5) part();", uneven(e))), 27.0, 1e-5);
    }
}

#[test]
fn Offset3D__AHairlineStepIsNotAFaceOfItsOwn() {
    // Steps of 1e-13 to 1e-8 along an edge: too narrow to have a normal, and the miter on what rounding
    // made of it reached 1e10.
    let nicked = vol("offset(delta=0.5) difference() { cube([2,3,4]);
        translate([2e-11,0,1.5]) rotate(15) translate([-9,-20,0]) cube([9,40,5.5]);
        translate([2,0,0]) mirror([1,0,0]) translate([1e-08,0,3.5]) rotate(70)
            translate([-9,-20,0]) cube([9,40,3.5]); }");
    assert_near!(nicked, 3 * 4 * 5, 1e-4);
    for h in ["1e-13", "2e-12", "3e-11", "4e-10"] {
        let stepped = vol(&format!(
            "h={h}; offset(delta=0.5) union() {{ cube([2,3,4]); translate([1.5,h,-h]) cube([1.5,3,4]); \
             translate([2.5,-2*h,3*h]) cube([1.5,3,4]); }}"
        ));
        assert_near!(stepped, 5 * 4 * 5, 1e-4);
    }
}

#[test]
fn Offset3D__AHairlineStepIsLeftWhereTakingItOutCostsAFeature() {
    // Beside the step a slot, or a sheet, no wider than what has to go with it.
    let step = "cube([2,3,4]); translate([2,1e-10,-1e-10]) cube([1,3,4]);";
    let slot = format!(
        "offset(delta=0.5) difference() {{ union() {{ {step} }} translate([0.5,0.5,-1]) cube([2e-8,1,9]); }}"
    );
    assert_near!(vol(&slot), 4 * 4 * 5, 1e-4);
    let sheet = format!("offset(delta=0.5) union() {{ {step} translate([4,0.5,0]) cube([5e-9,1,1]); }}");
    assert_near!(vol(&sheet), 4 * 4 * 5 + 2 * 2, 1e-4);
}

#[test]
fn Offset3D__ConesAHairApartShrinkAsOne() {
    // Some of the steps between them have an outline without width, and some of the corners planes
    // without a common point.
    let (sin, cos) = (PI / 9.0).sin_cos();
    let a = 2.0 * cos; // the apothem
    let inside = 3.0 * a / (a + (a * a + 9.0).sqrt()); // the inscribed ball
    for at in [
        "[[0,0,0], [1e-14,3e-13,-1e-14], [7e-11,2e-14,-6e-14]]",
        "[[0,0,0], [-2e-12,3e-11,-1e-11], [-3e-13,6e-13,3e-12]]",
    ] {
        let shrunk = vol(&format!(
            "offset(delta=-0.1) union() for (p = {at}) translate(p) cylinder(r1=2, r2=0, h=3, $fn=9);"
        ));
        assert_near!(shrunk, 18.0 * a * sin * (1.0 - 0.1 / inside).powi(3), 1e-4);
    }
}

#[test]
fn Offset3D__CavitiesInOneWallAreKept() {
    let part = "rotate([30,40,20]) difference() { cube(10); \
                for (p = [[1,1,1],[3,1,1],[1,3,1],[1,1,3]]) translate(p) cube(1); }";
    expect_vol(&format!("offset(delta=0.1) {part}"), 10.2f64.powi(3) - 4.0 * 0.8f64.powi(3));
}

#[test]
fn Offset3D__APartOfAnySizeIsOffsetTheSame() {
    // Below 1e-7 the distance was taken for nothing, whatever it is of the part, and from 1e77 the
    // squares of lengths overflow.
    for (s, size) in [("1e-3", 1e-3f64), ("1e-8", 1e-8), ("1e-30", 1e-30), ("1e90", 1e90)] {
        for at in ["[0,0,0]", "[5,0,3]"] {
            let grown = |d: &str| vol(&format!("s={s}; offset(delta={d}) translate(s*{at}) cube(4*s);"));
            assert_near!(grown("s") / size.powi(3), 216, 1e-3);
            assert_near!(grown("-s") / size.powi(3), 8, 1e-3);
        }
    }
    // Still nothing: a billionth of the part.
    assert_eq!(vol("offset(delta=1e-9) cube(1);"), 1.0);
}

#[test]
fn Offset3D__FarFromTheOriginIsTheSame() {
    // The offset runs at the origin: Manifold's union lost 0.35 of this
    // volume at 1e5 from it.
    expect_vol("offset(delta=1, chamfer=true) translate([1e5, 0, 0]) cube(10);", 1000.0 + 600.0 + 60.0 + 8.0 / 6.0);
}

#[test]
fn Offset3D__ASolidInsideACavityIsKept() {
    // Each void was taken out after all solids were joined, and with it whatever stood in it.
    let cubes = |sizes: &[f64]| sizes.iter().map(|s| s.powi(3)).sum::<f64>();
    let two = "{ difference() { cube(20,center=true); cube(10,center=true); } cube(4,center=true); }";
    expect_vol(&format!("offset(delta=1) {two}"), cubes(&[22.0, 6.0]) - cubes(&[8.0]));
    expect_vol(&format!("offset(delta=-1) {two}"), cubes(&[18.0, 2.0]) - cubes(&[12.0]));
    let apart = vol("offset(r=1) difference() { cube(20,center=true); cube(10,center=true); }")
        + vol("offset(r=1) cube(4,center=true);");
    expect_vol(&format!("offset(r=1) {two}"), apart);
    // It grows into the wall round it, and fills the cavity.
    expect_vol(&format!("offset(delta=3.1) {two}"), cubes(&[26.2]));
    // Hollow itself, with another solid in it.
    let three = "{ difference() { cube(40,center=true); cube(30,center=true); } \
                 difference() { cube(20,center=true); cube(10,center=true); } cube(4,center=true); }";
    expect_vol(&format!("offset(delta=1) {three}"), cubes(&[42.0, 22.0, 6.0]) - cubes(&[28.0, 8.0]));
    expect_vol(&format!("offset(delta=-1) {three}"), cubes(&[38.0, 18.0, 2.0]) - cubes(&[32.0, 12.0]));
}

#[test]
fn Offset3D__FeatureLevel() {
    let e = eval_src("echo(supported_feature(\"offset-3d\"));");
    let out = e.messages();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], "ECHO: 1");
}

#[test]
fn Offset3D__TwoDimensionalOffsetIsUnchanged() {
    // A 2D child still takes Clipper's polygon offset, not the solid one.
    let e = eval_src("linear_extrude(1) offset(delta=1) square(10);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 144, 1e-9);
}

// What Manifold's rounding does to a union only now and then, handed over directly.
#[test]
fn Offset3D__FacetsOfTheDualInAPlaneWithTheOriginAreNoCorners() {
    // A prism of seven sides without a floor: the bottom of its dual is flat, with the origin in it,
    // though a tilted one only but for rounding.
    for tilt in 0..20 {
        let (s, c) = f64::from(tilt).sin_cos();
        let up = Vec3::new(0.0, -s, c);
        let mut ns = vec![up];
        ns.extend((0..7).map(|i| 2.0 * PI * f64::from(i) / 7.0).map(|a| Vec3::new(a.cos(), a.sin() * c, a.sin() * s)));
        let at = Vec3::new(1.0, 2.0, 3.0);
        let corners = corner_points(at, &ns, 2.0);
        assert_eq!(corners.len(), 7, "{tilt}");
        for p in corners {
            let z = (p.x - at.x) * up.x + (p.y - at.y) * up.y + (p.z - at.z) * up.z;
            assert_near!(z, 2, 1e-9);
            let out = p - at - up * z;
            assert_near!((out.x * out.x + out.y * out.y + out.z * out.z).sqrt(), 2.0 / (PI / 7.0).cos(), 1e-9);
        }
    }
}
fn boxed(size: [f64; 3], x: f64) -> Solid {
    let at = Mat3x4 { w: Vec3::new(x, 0.0, 0.0), ..NO_TURN };
    Solid::from(Manifold::cube(size.into(), true)).transform(&at)
}

#[test]
fn Offset3D__PlanesThatMeetInALineOrNotAtAllMakeNoCorner() {
    let v = Vec3::new;
    let (o, x, y, z) = (v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0), v(0.0, 0.0, 1.0));
    assert_eq!(corner_points(o, &[x, x * -1.0, y, z], 1.0).len(), 2);
    // Seven and up go by the dual.
    let ns = [z, x, x * -1.0, y, y * -1.0, v(0.6, 0.8, 0.0), v(-0.6, 0.8, 0.0)];
    assert_eq!(corner_points(o, &ns, 1.0).len(), 6);
}

#[test]
fn Offset3D__ShellsTheUnionMadeUpAreDropped() {
    let cube = |size: f64, x: f64| boxed([size; 3], x);
    let part = cube(10.0, 0.0);
    let volume = |out: Solid, pieces: Vec<Solid>, d: f64| clean_shells(out, &part, || pieces.clone(), d).volume();
    // Grown to 12: a void inside the part itself.
    assert_near!(volume(cube(12.0, 0.0).minus(&cube(2.0, 0.0)), vec![], 1.0), 1728, 1e-9);
    // Shrunk to 8: a void in no piece taken out, and a solid outside the part.
    assert_near!(volume(cube(8.0, 0.0).minus(&cube(2.0, 0.0)), vec![], -1.0), 512, 1e-9);
    assert_near!(volume(cube(8.0, 0.0).plus(&cube(2.0, 20.0)), vec![], -1.0), 512, 1e-9);
    // One that a piece does take out stays.
    assert_near!(volume(cube(8.0, 0.0).minus(&cube(2.0, 0.0)), vec![cube(2.0, 0.0)], -1.0), 504, 1e-9);
}

#[test]
fn Offset3D__AHullIsTheOffsetOnlyIfItIsOneSolidThatFits() {
    let v = Vec3::new;
    let normals = [v(1., 0., 0.), v(-1., 0., 0.), v(0., 1., 0.), v(0., -1., 0.), v(0., 0., 1.), v(0., 0., -1.)];
    let planes = normals.map(|n| (n, 1.0));
    let corners = [v(1., 1., 1.), v(-1., -1., -1.)];
    let fits = |h: Solid| is_convex_offset(&h, &corners, &planes, 1e-8);
    let cube = || boxed([2.0; 3], 0.0);
    let tube = || cube().minus(&boxed([1.0, 1.0, 4.0], 0.0));
    let beside = boxed([1.0; 3], 5.0);
    assert!(fits(cube()));
    assert!(!fits(Solid::default()));
    assert!(!fits(tube())); // a hole through it
    assert!(!fits(cube().plus(&beside))); // two solids
    assert!(!fits(tube().plus(&beside))); // two again, whose genus adds up to that of one
    assert!(!fits(boxed([1.0; 3], 0.0))); // short of a corner
    assert!(!fits(boxed([2.0, 2.0, 3.0], 0.0))); // past a plane
}
