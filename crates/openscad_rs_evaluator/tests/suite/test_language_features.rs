//! Every feature of the language that no other test runs as a script: the forms of
//! an expression, and the parameters of the built-in modules, by name and by
//! position. The same tables are in openscad_cpp_evaluator's test_language_features.cpp.
//!
//! The values agree with OpenSCAD 2022.08.22 where it has the feature.

use crate::common::*;

/// Code, and its value as echo() prints it.
#[rustfmt::skip]
const EXPRESSIONS: &[(&str, &str)] = &[
    // literals
    (r#".5"#, r#"0.5"#),
    (r#"5."#, r#"5"#),
    (r#"0x1F"#, r#"31"#),
    (r#"1e3"#, r#"1000"#),
    (r#"2.5E-1"#, r#"0.25"#),
    (r#"[1,2,]"#, r#"[1, 2]"#),
    (r#"let() 7"#, r#"7"#),
    (r#"let(a=1,b=a+1,) b"#, r#"2"#),
    (r#""a\tb""#, r#""a	b""#),
    (r#"len("a\tb\nc\rd")"#, r#"7"#),
    (r#"ord("\r")"#, r#"13"#),
    (r#""say \"hi\"""#, r#""say "hi"""#),
    (r#""back\\slash""#, r#""back\slash""#),
    (r#""\x41""#, r#""A""#),
    (r#""\u00e9""#, r#""é""#),
    (r#""\U01F600""#, r#""😀""#),
    // operators
    (r#"[[1,2],[3,4]] + [[10,20],[30,40]]"#, r#"[[11, 22], [33, 44]]"#),
    (r#"[[1,2],[3,4]] - [[1,1],[1,1]]"#, r#"[[0, 1], [2, 3]]"#),
    (r#"[[1,2],[3,4]] * [[0,1],[1,0]]"#, r#"[[2, 1], [4, 3]]"#),
    (r#"[[1,2],[3,4]] * [1,1]"#, r#"[3, 7]"#),
    (r#"[1,1] * [[1,2],[3,4]]"#, r#"[4, 6]"#),
    (r#"[1,2,3] * [4,5,6]"#, r#"32"#),
    (r#"2 * [1,2]"#, r#"[2, 4]"#),
    (r#"[1,2] * 2"#, r#"[2, 4]"#),
    (r#"[2,4] / 2"#, r#"[1, 2]"#),
    (r#"2 / [1,2]"#, r#"[2, 1]"#),
    (r#"-[1,[2]]"#, r#"[-1, [-2]]"#),
    (r#"+3"#, r#"3"#),
    (r#"7 % 4"#, r#"3"#),
    (r#"-7 % 4"#, r#"-3"#),
    (r#"2 ^ 10"#, r#"1024"#),
    (r#"2 ^ 3 ^ 2"#, r#"512"#),
    (r#"-2 ^ 2"#, r#"-4"#),
    (r#"1 + 2 * 3 - 4 / 2"#, r#"5"#),
    (r#"(1 + 2) * 3"#, r#"9"#),
    (r#"1 < 2"#, r#"true"#),
    (r#"2 < 1"#, r#"false"#),
    (r#"2 > 1"#, r#"true"#),
    (r#"1 > 1"#, r#"false"#),
    (r#"1 <= 1"#, r#"true"#),
    (r#"2 <= 1"#, r#"false"#),
    (r#"1 >= 1"#, r#"true"#),
    (r#"1 >= 2"#, r#"false"#),
    (r#""a" < "b""#, r#"true"#),
    (r#""b" > "a""#, r#"true"#),
    (r#""b" <= "a""#, r#"false"#),
    (r#""a" >= "a""#, r#"true"#),
    (r#"false < true"#, r#"true"#),
    (r#"1 == 1"#, r#"true"#),
    (r#"1 == "1""#, r#"false"#),
    (r#"1 != 2"#, r#"true"#),
    (r#""a" == "a""#, r#"true"#),
    (r#""a" != "a""#, r#"false"#),
    (r#"[1,[2]] == [1,[2]]"#, r#"true"#),
    (r#"[1,2] != [1,3]"#, r#"true"#),
    (r#"undef == undef"#, r#"true"#),
    (r#"true == true"#, r#"true"#),
    (r#"true != false"#, r#"true"#),
    (r#"[0:2] == [0:1:2]"#, r#"true"#),
    (r#"[0:2] != [0:3]"#, r#"true"#),
    (r#"true && false"#, r#"false"#),
    (r#"true && true"#, r#"true"#),
    (r#"false || true"#, r#"true"#),
    (r#"false || false"#, r#"false"#),
    (r#"!true"#, r#"false"#),
    (r#"!0"#, r#"true"#),
    (r#"!"""#, r#"true"#),
    (r#"![]"#, r#"true"#),
    (r#"6 & 3"#, r#"2"#),
    (r#"6 | 3"#, r#"7"#),
    (r#"~5"#, r#"-6"#),
    (r#"1 << 4"#, r#"16"#),
    (r#"256 >> 4"#, r#"16"#),
    (r#"true ? "yes" : "no""#, r#""yes""#),
    (r#"false ? 1 : true ? 2 : 3"#, r#"2"#),
    // indexing
    (r#"[10,20,30][1]"#, r#"20"#),
    (r#""hello"[1]"#, r#""e""#),
    (r#"[0:5:20][1]"#, r#"5"#),
    (r#"[7,8,9].x"#, r#"7"#),
    (r#"[7,8,9].y"#, r#"8"#),
    (r#"[7,8,9].z"#, r#"9"#),
    (r#"[7,8,9][5]"#, r#"undef"#),
    // comprehensions
    (r#"[for (c = "abc") c]"#, r#"["a", "b", "c"]"#),
    (r#"[for (i = [0:2]) i * i]"#, r#"[0, 1, 4]"#),
    (r#"[for (i = [5:-2:0]) i]"#, r#"[5, 3, 1]"#),
    (r#"[for (i = [1,2], j = [10,20]) i + j]"#, r#"[11, 21, 12, 22]"#),
    (r#"[for (i = 0, j = 1; i < 3; i = i + 1, j = j * 2) j]"#, r#"[1, 2, 4]"#),
    (r#"[for (i = [0:4]) if (i % 2 == 0) i]"#, r#"[0, 2, 4]"#),
    (r#"[for (i = [0:2]) if (i == 1) "one" else i]"#, r#"[0, "one", 2]"#),
    (r#"[for (i = [0:2]) let (k = i * 10) k]"#, r#"[0, 10, 20]"#),
    (r#"[each [1,2], each [3:4], 5]"#, r#"[1, 2, 3, 4, 5]"#),
    (r#"[for (i = [0:1]) each [i, i]]"#, r#"[0, 0, 1, 1]"#),
    // functions
    (r#"(function (x, y = 2) x * y)(5)"#, r#"10"#),
    (r#"let (f = function (n) n <= 1 ? 1 : n * f(n - 1)) f(5)"#, r#"120"#),
    // constants
    (r#"PI"#, r#"3.14159"#),
    (r#"undef"#, r#"undef"#),
    (r#"1/0"#, r#"inf"#),
    (r#"-1/0"#, r#"-inf"#),
    (r#"0/0"#, r#"nan"#),
    (r#"[]"#, r#"[]"#),
    (r#""""#, r#""""#),
    // types
    (r#"is_string("a")"#, r#"true"#),
    (r#"is_string(1)"#, r#"false"#),
    (r#"is_bool(false)"#, r#"true"#),
    (r#"is_bool(0)"#, r#"false"#),
    (r#"is_num(1)"#, r#"true"#),
    (r#"is_num("1")"#, r#"false"#),
    (r#"is_undef(undef)"#, r#"true"#),
    (r#"is_undef(0)"#, r#"false"#),
    (r#"is_list([])"#, r#"true"#),
    (r#"is_list("ab")"#, r#"false"#),
    (r#"is_function(function (x) x)"#, r#"true"#),
    (r#"is_function(1)"#, r#"false"#),
    // mathematics
    (r#"abs(-3)"#, r#"3"#),
    (r#"sign(-2)"#, r#"-1"#),
    (r#"sign(0)"#, r#"0"#),
    (r#"ceil(1.2)"#, r#"2"#),
    (r#"floor(-1.2)"#, r#"-2"#),
    (r#"round(2.5)"#, r#"3"#),
    (r#"round(-2.5)"#, r#"-3"#),
    (r#"sqrt(16)"#, r#"4"#),
    (r#"ln(1)"#, r#"0"#),
    (r#"log(1000)"#, r#"3"#),
    (r#"exp(0)"#, r#"1"#),
    (r#"sin(30)"#, r#"0.5"#),
    (r#"cos(60)"#, r#"0.5"#),
    (r#"tan(45)"#, r#"1"#),
    (r#"asin(1)"#, r#"90"#),
    (r#"acos(0)"#, r#"90"#),
    (r#"atan(1)"#, r#"45"#),
    (r#"atan2(1, -1)"#, r#"135"#),
    (r#"max(1, 5, 3)"#, r#"5"#),
    (r#"max([4, 9])"#, r#"9"#),
    (r#"min(1, 5, 3)"#, r#"1"#),
    (r#"min([4, 9])"#, r#"4"#),
    (r#"pow(2, 8)"#, r#"256"#),
    (r#"norm([3, 4])"#, r#"5"#),
    (r#"cross([1,0,0], [0,1,0])"#, r#"[0, 0, 1]"#),
    (r#"cross([1,2], [3,4])"#, r#"-2"#),
    // lists and strings
    (r#"concat([1], 2, [3,[4]])"#, r#"[1, 2, 3, [4]]"#),
    (r#"len([1,2,3])"#, r#"3"#),
    (r#"len("héllo")"#, r#"5"#),
    (r#"str("a", 1, [true, "b"], undef)"#, r#""a1[true, "b"]undef""#),
    (r#"chr(65)"#, r#""A""#),
    (r#"chr([72, 105])"#, r#""Hi""#),
    (r#"chr([48:50])"#, r#""012""#),
    (r#"ord("A")"#, r#"65"#),
    (r#"search("b", "abcb")"#, r#"[1]"#),
    (r#"search("ab", "abcb", 0)"#, r#"[[0], [1, 3]]"#),
    (r#"search(2, [1, 2, 3])"#, r#"[1]"#),
    (r#"search("b", [["a", 1], ["b", 2]])"#, r#"[1]"#),
    (r#"lookup(1.5, [[1, 10], [2, 20]])"#, r#"15"#),
    (r#"lookup(9, [[1, 10], [2, 20]])"#, r#"20"#),
    (r#"len(rands(0, 1, 4))"#, r#"4"#),
    (r#"rands(1, 5, 3, 42) == rands(1, 5, 3, 42)"#, r#"true"#),
    (r#"len(version())"#, r#"3"#),
    (r#"version_num() > 20210000"#, r#"true"#),
    (r#"is_num(version()[0])"#, r#"true"#),
    // special variables
    (r#"$fn"#, r#"0"#),
    (r#"$fa"#, r#"12"#),
    (r#"$fs"#, r#"2"#),
    (r#"$t"#, r#"0"#),
    (r#"$preview"#, r#"false"#),
];

/// Script, volume, and the two corners of the box around it.
type Shape = (&'static str, f64, [f64; 3], [f64; 3]);
#[rustfmt::skip]
const SHAPES: &[Shape] = &[
    (r#"scale(v=[1,2,3]) cube(1);"#, 6.0, [0.0, 0.0, 0.0], [1.0, 2.0, 3.0]),
    (r#"mirror(v=[1,0,0]) cube([1,2,3]);"#, 6.0, [-1.0, 0.0, 0.0], [0.0, 2.0, 3.0]),
    (r#"multmatrix(m=[[1,0,0,5],[0,1,0,0],[0,0,1,0]]) cube(1);"#, 1.0, [5.0, 0.0, 0.0], [6.0, 1.0, 1.0]),
    (r#"resize(newsize=[3,4,5]) cube(1);"#, 60.0, [0.0, 0.0, 0.0], [3.0, 4.0, 5.0]),
    (r#"resize([2,0,0], true, 4) cube(1);"#, 8.0, [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]),
    (r#"cube([2,4,6], true);"#, 48.0, [-1.0, -2.0, -3.0], [1.0, 2.0, 3.0]),
    (r#"polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]], [[0,1,2],[0,3,1],[1,3,2],[0,2,3]], 3);"#, 0.16667, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    (r#"render(convexity=2) cube(1);"#, 1.0, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    (r#"render(2) cube(1);"#, 1.0, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    (r#"minkowski(3) { cube(1); cube(2); }"#, 27.0, [0.0, 0.0, 0.0], [3.0, 3.0, 3.0]),
    (r#"linear_extrude(1) circle(d=6, $fn=4);"#, 18.0, [-3.0, -3.0, 0.0], [3.0, 3.0, 1.0]),
    (r#"linear_extrude(1) square([2,4], true);"#, 8.0, [-1.0, -2.0, 0.0], [1.0, 2.0, 1.0]),
    (r#"linear_extrude(1) polygon([[0,0],[4,0],[0,4]], [[0,1,2]], 3);"#, 8.0, [0.0, 0.0, 0.0], [4.0, 4.0, 1.0]),
    (r#"linear_extrude(4, [0,0,1], 1, false, 90, 4, 8) square(2);"#, 16.615, [0.0, -2.0, 0.0], [2.828, 2.0, 4.0]),
    (r#"linear_extrude(4, twist=90, slices=4) square(2);"#, 17.635, [0.0, -2.0, 0.0], [2.828, 2.0, 4.0]),
    (r#"linear_extrude(1) projection(true) translate([0,0,1]) cylinder(h=4, r1=4, r2=0, center=true, $fn=4);"#, 18.0, [-3.0, -3.0, 0.0], [3.0, 3.0, 1.0]),
    (r#"rotate_extrude(angle=-90, $fn=8) translate([2,0]) square(1);"#, 3.536, [0.0, -3.0, 0.0], [3.0, 0.0, 1.0]),
    (r#"roof("straight") square(4);"#, 10.667, [0.0, 0.0, 0.0], [4.0, 4.0, 2.0]),
    (r#"roof(method="voronoi", convexity=2) square(4);"#, 10.667, [0.0, 0.0, 0.0], [4.0, 4.0, 2.0]),
    (r#"simplify(tolerance=1) linear_extrude(10) polygon([[0,0],[5,-0.5],[10,0],[10,10],[0,10]]);"#, 1000.0, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
    (r#"alpha_wrap(alpha=2, offset=0.1) cube(4);"#, 71.584, [-0.1, -0.1, -0.1], [4.1, 4.1, 4.1]),
    (r#"export_as(name="part") cube(2);"#, 8.0, [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]),
    (r#"levelset(field=function(x,y,z) norm([x,y,z]), bounds=[[-3,-3,-3],[3,3,3]], isovalue=2, invert=false, edge=0.5);"#, 32.292, [-2.0, -2.0, -2.0], [2.0, 2.0, 2.0]),
    (r#"levelset(function(x,y,z) norm([x,y,z]), [[-3,-3,-3],[3,3,3]], 2, true, 0.5);"#, 183.709, [-3.0, -3.0, -3.0], [3.0, 3.0, 3.0]),
    (r#"linear_extrude(1) text(text="Hi", size=10, language="en", script="latin", direction="ltr");"#, 40.743, [1.14, 0.0, 0.0], [12.18, 10.06, 1.0]),
    (r#"linear_extrude(1) text("Hi", 10, direction="rtl");"#, 40.743, [0.93, 0.0, 0.0], [11.98, 10.06, 1.0]),
    (r#"linear_extrude(1) text("Hi", 10, direction="ttb");"#, 40.743, [-3.87, -24.58, 0.0], [3.89, -1.74, 1.0]),
    (r#"linear_extrude(1) text("Hi", 10, direction="btt");"#, 40.743, [-3.87, -24.33, 0.0], [3.89, -1.49, 1.0]),
    (r#"linear_extrude(1) text("Hi", 10, valign="top");"#, 40.743, [1.14, -10.07, 0.0], [12.18, 0.0, 1.0]),
    (r#"linear_extrude(1) text("Hi", 10, valign="center", halign="center");"#, 40.743, [-5.42, -5.03, 0.0], [5.62, 5.03, 1.0]),
    (r#"linear_extrude(1) text("Hg", 10, valign="bottom", halign="right");"#, 61.299, [-16.62, 0.0, 0.0], [-0.9, 12.44, 1.0]),
    (r#"linear_extrude(1) text("Hg", 10, valign="baseline", halign="left");"#, 61.299, [1.14, -2.88, 0.0], [16.86, 9.56, 1.0]),
    (r#"module m() children([0:1]); m() { cube(1); translate([2,0,0]) cube(1); translate([9,0,0]) cube(1); }"#, 2.0, [0.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
    (r#"for (c = "ab") translate([ord(c),0,0]) cube(1);"#, 2.0, [97.0, 0.0, 0.0], [99.0, 1.0, 1.0]),
    (r#"{ { cube(1); } translate([2,0,0]) cube(1); }"#, 2.0, [0.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
    (r#"x = 2; if (x == 1) cube(1); else if (x == 2) cube(2); else cube(3);"#, 8.0, [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]),
    (r#"$q = 2; module m() cube($q); m($q = 3);"#, 27.0, [0.0, 0.0, 0.0], [3.0, 3.0, 3.0]),
    (r#"/* one */ cube(2,); // two"#, 8.0, [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]),
];

/// These read the files that `write_files` makes.
#[rustfmt::skip]
const FILE_SHAPES: &[Shape] = &[
    (r#"surface("t.dat", true, 3);"#, 7.0, [-1.0, -0.5, 0.0], [1.0, 0.5, 6.0]),
    (r#"surface(file="t.txt", convexity=3);"#, 7.0, [0.0, 0.0, 0.0], [2.0, 1.0, 6.0]),
    (r#"surface("p.bmp");"#, 102.196, [0.0, 0.0, -1.0], [2.0, 1.0, 100.0]),
    (r#"surface("p.gif");"#, 102.196, [0.0, 0.0, -1.0], [2.0, 1.0, 100.0]),
    (r#"surface("p.jpg");"#, 1.0, [0.0, 0.0, 49.2], [1.0, 1.0, 50.2]),
    (r#"surface("p.jpeg");"#, 1.0, [0.0, 0.0, 49.2], [1.0, 1.0, 50.2]),
    (r#"import(file="c.off", convexity=3);"#, 0.16667, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    (r#"linear_extrude(1) import("d.svg", undef, 2);"#, 8.0, [1.0, 7.0, 0.0], [5.0, 9.0, 1.0]),
    (r#"linear_extrude(1) import("d.svg", width=20, height=10);"#, 8.0, [1.0, 7.0, 0.0], [5.0, 9.0, 1.0]),
    (r#"linear_extrude(1) import(file="l.dxf");"#, 18.0, [1.0, 1.0, 0.0], [14.0, 14.0, 1.0]),
    (r#"linear_extrude(1) import("l.dxf", "a");"#, 2.0, [1.0, 1.0, 0.0], [3.0, 2.0, 1.0]),
    (r#"linear_extrude(1) import("l.dxf", "a", 1, [1,1], 2);"#, 8.0, [0.0, 0.0, 0.0], [4.0, 2.0, 1.0]),
];

/// Runs one row; a warning is a failure too.
fn check(shape: &Shape, script: &str) {
    let (name, volume, lo, hi) = *shape;
    let e = eval_src(script);
    assert!(!e.said("WARNING"), "{name}: {:?}", e.messages());
    let (mut total, mut min, mut max) = (0.0, [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for body in &e.bodies {
        total += body.solid().volume();
        let b = body.solid().bounding_box();
        for (i, (l, h)) in [(b.min.x, b.max.x), (b.min.y, b.max.y), (b.min.z, b.max.z)].into_iter().enumerate() {
            min[i] = f64::min(min[i], l);
            max[i] = f64::max(max[i], h);
        }
    }
    assert!((total - volume).abs() <= 0.01 * volume, "{name}: volume {total}, not {volume}");
    for i in 0..3 {
        assert!((min[i] - lo[i]).abs() <= 0.02, "{name}: min {min:?}, not {lo:?}");
        assert!((max[i] - hi[i]).abs() <= 0.02, "{name}: max {max:?}, not {hi:?}");
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

fn dxf_box(layer: &str, [x0, y0, x1, y1]: [i32; 4]) -> String {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
    p.windows(2)
        .map(|w| {
            let ((a, b), (c, d)) = (w[0], w[1]);
            format!("0\nLINE\n8\n{layer}\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n")
        })
        .collect()
}

fn write_files(dir: &str) {
    let write = |name: &str, content: &[u8]| std::fs::write(format!("{dir}/{name}"), content).unwrap();
    write("t.dat", b"1 2 3\n4 5 6\n");
    write("t.txt", b"1 2 3\n4 5 6\n");
    // Black, grey, white; twice.
    let bmp = bytes(
        "424d4e0000000000000036000000280000000300000002000000010018000000000018000000000000000000000000000000\
         00000000000000808080ffffff000000000000808080ffffff000000",
    );
    write("p.bmp", &bmp);
    let gif = bytes(
        "47494638376103000200810000000000808080ffffff0000002c00000000030002000008080001041020504040003b",
    );
    write("p.gif", &gif);
    // 2x2, all of it grey 128.
    let jpeg = bytes(
        "ffd8ffe000104a46494600010100000100010000ffdb0043000302020302020303030304030304050805050404050a070706\
         080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f171816141812141514ffc0000b08000200020101\
         1100ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b51000020103030204030505\
         04040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a\
         25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a8384858687\
         88898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2\
         e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffda0008010100003f002bffd9",
    );
    write("p.jpg", &jpeg);
    write("p.jpeg", &jpeg);
    write("c.off", b"OFF\n4 4 0\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 0 3 2\n");
    write(
        "d.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect x="1" y="1" width="4" height="2"/></svg>"#,
    );
    let boxes = dxf_box("a", [1, 1, 3, 2]) + &dxf_box("b", [10, 10, 14, 14]);
    write("l.dxf", format!("0\nSECTION\n2\nENTITIES\n{boxes}0\nENDSEC\n0\nEOF\n").as_bytes());
}

#[test]
fn LanguageFeatures__Expressions() {
    for (code, value) in EXPRESSIONS {
        assert_eq!(eval_src(&format!("echo({code});")).last_message(), format!("ECHO: {value}"), "{code}");
    }
}

#[test]
fn LanguageFeatures__ModulesAndTheirParameters() {
    for shape in SHAPES {
        check(shape, shape.0);
    }
}

#[test]
fn LanguageFeatures__FilesAndTheirParameters() {
    let dir = temp_path("files").replace('\\', "/");
    std::fs::create_dir_all(&dir).unwrap();
    write_files(&dir);
    for shape in FILE_SHAPES {
        // Each script names one file, in the first quotes.
        check(shape, &shape.0.replacen('"', &format!("\"{dir}/"), 1));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn LanguageFeatures__ColorByName() {
    let e = eval_src("color(c=\"red\", alpha=0.5) cube(1);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].color.unwrap(), [1.0, 0.0, 0.0, 0.5]);
}

#[test]
fn LanguageFeatures__ViewportVariablesCanBeRead() {
    let (log, mut ev) = logged_ev();
    let ast = parse_src("echo($vpr, $vpt, $vpd, $vpf);");
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let camera = [
        ("$vpr".into(), Value::nums([55.0, 0.0, 25.0])),
        ("$vpt".into(), Value::nums([1.0, 2.0, 3.0])),
        ("$vpd".into(), Value::Num(140.0)),
        ("$vpf".into(), Value::Num(22.5)),
    ];
    ev.evaluate(&ast, &ctx, &camera.into(), true).unwrap();
    assert_eq!(log.all(), ["ECHO: [55, 0, 25], [1, 2, 3], 140, 22.5"]);
}

// The host names the exported file after it, so it only has to reach the host.
#[test]
fn LanguageFeatures__ExportNameReachesTheHost() {
    let mut ev = Evaluator::default();
    let ast = parse_src("$export_name = \"lid\"; cube(1);");
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    assert!(ctx.dyn_.is_explicit("$export_name"));
    assert_eq!(as_str(ctx.dyn_.find("$export_name").unwrap()), "lid");
}
