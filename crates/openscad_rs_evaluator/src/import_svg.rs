//! import() of SVG files, as OpenSCAD 2026.02.01 reads them.
//!
//! What becomes geometry -- which elements, how the `d` of a path is read (quirks included), how
//! curves are split, how strokes become outlines, which transforms apply, <use>, display:none and
//! Inkscape layers -- is a port of OpenSCAD's src/libsvg, which is MIT licensed:
//!
//! The MIT License
//!
//! Copyright (c) 2016-2018, Torsten Paul <torsten.paul@gmx.de>,
//! Marius Kintel <marius@kintel.net>
//!
//! Permission is hereby granted, free of charge, to any person obtaining
//! a copy of this software and associated documentation files (the
//! "Software"), to deal in the Software without restriction, including
//! without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to
//! permit persons to whom the Software is furnished to do so, subject to
//! the following conditions:
//!
//! The above copyright notice and this permission notice shall be
//! included in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
//! LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
//! OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
//! WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! The rest -- where the page goes, what a filter selects, how shapes are filled and joined -- was
//! worked out from what OpenSCAD makes of files, not from its source.

use crate::geom::{take_range_error, Polygons, Section, Vec2, RANGE_ERROR};
use crate::import_text::*;
use crate::segments::Discretizer;
use crate::trig::{atan2_deg, cos_deg, sin_deg, tan_deg};
use crate::xml_tree::{parse_xml, XmlNode};
use clipper2_rust::{ClipperOffset, EndType, FillRule, JoinType, Path64, Point64};
use openscad_rs_parser::never;
use std::collections::HashMap;

/// Which elements to import: all of them when nothing is set.
#[derive(Default)]
pub struct SvgFilter {
    pub id: Option<String>,
    pub class: Option<String>,
    pub layer: Option<String>,
}
pub struct SvgOptions {
    pub filter: SvgFilter,
    pub dpi: f64,
    pub center: bool,
    pub disc: Discretizer,
}
impl Default for SvgOptions {
    fn default() -> Self {
        SvgOptions { filter: SvgFilter::default(), dpi: 72.0, center: false, disc: Discretizer::default() }
    }
}
#[derive(Debug, Default)]
pub struct SvgImport {
    pub contours: Polygons,
    /// False when the filter selects nothing.
    pub matched: bool,
    /// The file draws bitmaps and nothing else.
    pub bitmap_only: bool,
}

type Pt = [f64; 2];
type Path = Vec<Pt>;
type Load<T = ()> = Result<T, String>;

/// Unlike f64::max and f64::min, the first value wins when either one is NaN.
fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}
fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// The whole of `s` must be the number, or it is 0: "10px", " 5" and "5\n" all are.
fn parse_double(s: &str) -> f64 {
    let n = strtod(s.as_bytes());
    if n.used < s.len() || s.bytes().next().is_none_or(is_space) { 0.0 } else { n.value }
}
/// Splits at the characters of `drop` and `keep`; those of `keep` are parts of their own.
fn split_tokens<'a>(s: &'a str, drop: &str, keep: &str) -> Vec<&'a str> {
    let mut out = vec![];
    let mut start = 0;
    for (at, c) in s.match_indices(|c| drop.contains(c) || keep.contains(c)) {
        if at > start {
            out.push(&s[start..at]);
        }
        if keep.contains(c) {
            out.push(c);
        }
        start = at + c.len();
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}
fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\r', '\n'])
}
/// A property of the `style` attribute, or "".
fn style_property<'a>(el: &'a XmlNode, name: &str) -> &'a str {
    for declaration in split_tokens(el.attr("style"), ";", "") {
        if let [key, value] = split_tokens(declaration, ":", "")[..] {
            if trim(key) == name {
                return trim(value);
            }
        }
    }
    ""
}
/// The attribute, or else the style property.
fn presentation<'a>(el: &'a XmlNode, name: &str) -> &'a str {
    match el.attr(name) {
        "" => style_property(el, name),
        value => value,
    }
}

/// x' = a x + c y + e, y' = b x + d y + f
#[derive(Clone, Copy)]
struct Mat3 {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}
const IDENTITY: Mat3 = mat3(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
const fn mat3(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Mat3 {
    Mat3 { a, b, c, d, e, f }
}
impl std::ops::Mul for Mat3 {
    type Output = Mat3;
    /// `q` applies first.
    fn mul(self, q: Mat3) -> Mat3 {
        let p = self;
        mat3(
            p.a * q.a + p.c * q.b,
            p.b * q.a + p.d * q.b,
            p.a * q.c + p.c * q.d,
            p.b * q.c + p.d * q.d,
            p.a * q.e + p.c * q.f + p.e,
            p.b * q.e + p.d * q.f + p.f,
        )
    }
}
impl Mat3 {
    fn apply(&self, p: Pt) -> Pt {
        [self.a * p[0] + self.c * p[1] + self.e, self.b * p[0] + self.d * p[1] + self.f]
    }
}
/// One operation; with the wrong number of arguments it does nothing.
fn operation(name: &str, args: &[f64]) -> Mat3 {
    match (name, args) {
        ("matrix", &[a, b, c, d, e, f]) => mat3(a, b, c, d, e, f),
        ("translate", &[x]) => mat3(1.0, 0.0, 0.0, 1.0, x, 0.0),
        ("translate", &[x, y]) => mat3(1.0, 0.0, 0.0, 1.0, x, y),
        ("scale", &[s]) => mat3(s, 0.0, 0.0, s, 0.0, 0.0),
        ("scale", &[x, y]) => mat3(x, 0.0, 0.0, y, 0.0, 0.0),
        ("rotate", &[angle, ref center @ ..]) if center.is_empty() || center.len() == 2 => {
            let (s, c) = (sin_deg(angle), cos_deg(angle));
            let (x, y) = if let &[x, y] = center { (x, y) } else { (0.0, 0.0) };
            let turn = mat3(c, s, -s, c, 0.0, 0.0);
            mat3(1.0, 0.0, 0.0, 1.0, x, y) * turn * mat3(1.0, 0.0, 0.0, 1.0, -x, -y)
        }
        ("skewX", &[angle]) => mat3(1.0, 0.0, tan_deg(angle), 1.0, 0.0, 0.0),
        ("skewY", &[angle]) => mat3(1.0, tan_deg(angle), 0.0, 1.0, 0.0, 0.0),
        _ => IDENTITY,
    }
}
fn parse_transform(text: &str) -> Mat3 {
    let mut m = IDENTITY;
    let mut name = "";
    let mut args = vec![];
    for token in split_tokens(text, " ,()", "") {
        if matches!(token, "matrix" | "translate" | "scale" | "rotate" | "skewX" | "skewY") {
            m = m * operation(name, &args);
            name = token;
            args.clear();
        } else {
            args.push(parse_double(token));
        }
    }
    m * operation(name, &args)
}

#[derive(Clone, Copy)]
struct Stroke {
    width: f64,
    join: JoinType,
    cap: EndType,
}
impl Stroke {
    fn of(el: &XmlNode) -> Stroke {
        let width = parse_double(presentation(el, "stroke-width"));
        Stroke {
            width: if width < 0.01 { 1.0 } else { width },
            join: match presentation(el, "stroke-linejoin") {
                "bevel" => JoinType::Square, // libsvg's choice
                "round" => JoinType::Round,
                _ => JoinType::Miter,
            },
            cap: match presentation(el, "stroke-linecap") {
                "round" => EndType::Round,
                "square" => EndType::Square,
                _ => EndType::Butt,
            },
        }
    }
    /// The outline of an open line. The grid is OpenSCAD's: it decides which points of a nearly
    /// straight outline are dropped.
    fn outline(&self, line: &[Pt], out: &mut Vec<Path>) -> Load {
        const GRID: f64 = (1 << 27) as f64;
        // Clipper's own limit. It panics on what is larger; a miter reaches out by twice the offset.
        const MAX_COORD: f64 = (i64::MAX >> 2) as f64;
        let reach = line.iter().flatten().fold(0.0, |m: f64, c| m.max(c.abs())) + self.width;
        if reach * GRID > MAX_COORD {
            return Err(RANGE_ERROR.into());
        }
        let on_grid = |c: f64| (c * GRID).round() as i64;
        let line: Path64 = line.iter().map(|p| Point64::new(on_grid(p[0]), on_grid(p[1]))).collect();
        let mut offset = ClipperOffset::new_default();
        offset.add_path(&line, self.join, self.cap);
        let mut result = vec![];
        offset.execute(self.width * GRID / 2.0, &mut result);
        // Clipper has no other complaint than the reach.
        if never(offset.error_code() != 0) {
            return Err(RANGE_ERROR.into());
        }
        out.extend(result.iter().map(|r| r.iter().map(|p| [p.x as f64 / GRID, p.y as f64 / GRID]).collect()));
        Ok(())
    }
}

struct Arc {
    from: Pt,
    to: Pt,
    r: Pt,
    angle: f64,
    large: bool,
    sweep: bool,
}
/// The angle from one vector to the other.
fn vector_angle(u: Pt, v: Pt) -> f64 {
    let a = atan2_deg(v[1], v[0]) - atan2_deg(u[1], u[0]);
    if a < 0.0 { a + 360.0 } else { a }
}
/// By the notes on arcs in the SVG standard, F.6.5, with points where libsvg has them.
fn arc_to(path: &mut Path, arc: &Arc, disc: &Discretizer) {
    let ([x1, y1], [x2, y2], [mut rx, mut ry]) = (arc.from, arc.to, arc.r);
    if arc.from == arc.to {
        return;
    }
    // libsvg divides by this zero, and draws points that are not numbers.
    if rx == 0.0 || ry == 0.0 {
        path.push(arc.to);
        return;
    }
    let (cos_r, sin_r) = (cos_deg(arc.angle), sin_deg(arc.angle));
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (px, py) = (cos_r * dx + sin_r * dy, -sin_r * dx + cos_r * dy);
    let d = (px * px) / (rx * rx) + (py * py) / (ry * ry);
    if d > 1.0 {
        rx = (d.sqrt() * rx).abs();
        ry = (d.sqrt() * ry).abs();
    }
    let t1 = max(0.0, rx * rx * ry * ry - rx * rx * py * py - ry * ry * px * px);
    let t2 = rx * rx * py * py + ry * ry * px * px;
    let mut t3 = (t1 / t2).sqrt();
    if arc.large == arc.sweep {
        t3 = -t3;
    }
    let (cx_, cy_) = (t3 * rx * py / ry, t3 * -ry * px / rx);
    let cx = cos_r * cx_ - sin_r * cy_ + (x1 + x2) / 2.0;
    let cy = sin_r * cx_ + cos_r * cy_ + (y1 + y2) / 2.0;
    let u = [(px - cx_) / rx, (py - cy_) / ry];
    let v = [(-px - cx_) / rx, (-py - cy_) / ry];
    let theta = vector_angle([1.0, 0.0], u);
    let mut delta = vector_angle(u, v);
    if !arc.sweep {
        delta -= 360.0;
    }
    let segments = disc.circular(max(rx, ry), delta).unwrap_or(3) as u32;
    let steps = segments.max((delta.abs() * 10.0 / 180.0 + 4.0) as u32);
    for a in 0..=steps {
        let phi = theta + delta * f64::from(a) / f64::from(steps);
        let x = cos_r * cos_deg(phi) * rx - sin_r * sin_deg(phi) * ry;
        let y = sin_r * cos_deg(phi) * rx + cos_r * sin_deg(phi) * ry;
        path.push([x + cx, y + cy]);
    }
}
/// $fn, but at least 20; $fa and $fs play no part. Nor more than 100,000: about where OpenSCAD's
/// own curve stops getting finer, its points snapping together, and where filling one starts to
/// take minutes.
fn curve_segments(disc: &Discretizer) -> i32 {
    if disc.fn_.is_finite() { disc.fn_.clamp(20.0, 100_000.0) as i32 } else { 20 }
}
/// How far along each point of a curve is, and how far from its end.
fn curve_steps(disc: &Discretizer) -> impl Iterator<Item = (f64, f64)> {
    let n = curve_segments(disc);
    (1..=n).map(move |i| {
        let a = f64::from(i) * (1.0 / f64::from(n));
        (a, 1.0 - a)
    })
}
fn quad_to(path: &mut Path, p: Pt, c: Pt, to: Pt, disc: &Discretizer) {
    path.extend(curve_steps(disc).map(|(a, m)| {
        [0, 1].map(|k| p[k] * m * m + c[k] * 2.0 * m * a + to[k] * a * a)
    }));
}
fn cubic_to(path: &mut Path, p: Pt, c1: Pt, c2: Pt, to: Pt, disc: &Discretizer) {
    path.extend(curve_steps(disc).map(|(a, m)| {
        [0, 1].map(|k| {
            p[k] * m * m * m + c1[k] * 3.0 * m * m * a + c2[k] * 3.0 * m * a * a + to[k] * a * a * a
        })
    }));
}
fn is_open(p: &Path) -> bool {
    let (first, last) = (p[0], p[p.len() - 1]);
    (first[0] - last[0]).hypot(first[1] - last[1]) > 0.1
}

/// "1.5.5" is two numbers, 1.5 and .5.
fn split_dots(s: &str) -> Vec<&str> {
    if s.matches('.').count() < 2 {
        return vec![s];
    }
    let mut out = vec![];
    let (mut start, mut end, mut dot_seen) = (0, 0, false);
    for token in split_tokens(s, "", ".") {
        end += token.len();
        if token == "." {
            dot_seen = true;
        } else if dot_seen {
            out.push(&s[start..end]);
            start = end;
        }
    }
    out
}

const COMMANDS: &str = "-zmlcqahvstZMLCQAHVST";

/// Draws the `d` of a path, number by number.
struct PathReader<'a> {
    stroke: Stroke,
    disc: &'a Discretizer,
    /// The last one is being drawn.
    list: Vec<Path>,
    command: char,
    /// How many numbers of the command were read; -1 right after its letter or its last one.
    point: i32,
    /// Where the pen is, and where it goes next.
    at: Pt,
    to: Pt,
    c1: Pt,
    c2: Pt,
    r: Pt,
    angle: f64,
    large: bool,
    sweep: bool,
    last_cubic: bool,
    last_quad: bool,
    closed: bool,
    curve_points: usize,
}
impl PathReader<'_> {
    fn read(&mut self, data: &str) -> Load {
        let mut negate = false;
        // "1e" waits for its exponent: a "-" comes between them.
        let mut mantissa = String::new();
        for token in split_tokens(data, " ,", COMMANDS).into_iter().flat_map(split_dots) {
            if token == "-" {
                negate = true;
                continue;
            }
            let mut number = 0.0;
            if token.len() == 1 && COMMANDS.contains(token) {
                self.point = -1;
                self.command = token.chars().next().unwrap_or(' ');
            } else {
                let sign = if negate { "-" } else { "" };
                negate = false;
                if token.ends_with(['e', 'E']) {
                    mantissa = format!("{sign}{token}");
                    continue;
                }
                if mantissa.is_empty() {
                    number = if sign.is_empty() { parse_double(token) } else { -parse_double(token) };
                } else {
                    number = parse_double(&format!("{mantissa}{sign}{token}"));
                    mantissa.clear();
                }
            }
            self.step(number)?;
            self.point += 1;
        }
        Ok(())
    }
    fn path(&mut self) -> &mut Path {
        self.list.last_mut().expect("a path is always added after one is taken out")
    }
    /// `v` as a place: counted from the pen for a small letter.
    fn place(&self, v: f64, axis: usize) -> f64 {
        if self.command.is_ascii_lowercase() { v + self.at[axis] } else { v }
    }
    fn place_of(&self, p: Pt) -> Pt {
        [self.place(p[0], 0), self.place(p[1], 1)]
    }
    fn end_segment(&mut self) {
        self.at = self.to;
        self.point = -1;
        self.last_cubic = false;
        self.last_quad = false;
    }
    /// The last two numbers of a command are where it ends; `first` is the place of the first.
    /// True when both are read.
    fn read_end(&mut self, first: i32, v: f64) -> bool {
        let axis = self.point - first;
        if axis == 0 || axis == 1 {
            self.to[axis as usize] = self.place(v, axis as usize);
        }
        axis == 1
    }
    /// Counted here, not only once the path is whole: many curves at a huge $fn fill the memory.
    fn count_curve(&mut self) -> Load {
        self.curve_points += curve_segments(self.disc) as usize;
        if self.curve_points > MAX_IMPORT_ELEMENTS { Err(too_large("SVG")) } else { Ok(()) }
    }
    fn draw_cubic(&mut self) -> Load {
        self.count_curve()?;
        let (at, c1, c2, to, disc) = (self.at, self.c1, self.c2, self.to, self.disc);
        cubic_to(self.path(), at, c1, c2, to, disc);
        self.end_segment();
        self.last_cubic = true;
        Ok(())
    }
    fn draw_quad(&mut self) -> Load {
        self.count_curve()?;
        let (at, c1, to, disc) = (self.at, self.c1, self.to, self.disc);
        quad_to(self.path(), at, c1, to, disc);
        self.end_segment();
        self.last_quad = true;
        Ok(())
    }
    fn move_to(&mut self) -> Load {
        self.command = if self.command == 'm' { 'l' } else { 'L' };
        if !self.path().is_empty() {
            self.stroke_last_if_open()?;
            self.list.push(vec![]);
        }
        let to = self.to;
        self.path().push(to);
        self.end_segment();
        Ok(())
    }
    fn stroke_last_if_open(&mut self) -> Load {
        match self.list.pop_if(|p| is_open(p)) {
            Some(open) => self.stroke.outline(&open, &mut self.list),
            None => Ok(()),
        }
    }
    fn step(&mut self, v: f64) -> Load {
        match (self.command.to_ascii_uppercase(), self.point) {
            ('A', p @ (0 | 1)) => self.r[p as usize] = v.abs(),
            ('A', 2) => self.angle = v,
            ('A', 3) => self.large = v > 0.5,
            ('A', 4) => self.sweep = v > 0.5,
            ('A', _) => {
                if self.read_end(5, v) {
                    let (from, to, r) = (self.at, self.to, self.r);
                    let arc = Arc { from, to, r, angle: self.angle, large: self.large, sweep: self.sweep };
                    let disc = self.disc;
                    arc_to(self.path(), &arc, disc);
                    self.end_segment();
                }
            }
            ('L', _) => {
                if self.read_end(0, v) {
                    let to = self.to;
                    self.path().push(to);
                    self.end_segment();
                }
            }
            ('C', p @ (0 | 1)) => self.c1[p as usize] = v,
            ('C', p @ (2 | 3)) => self.c2[p as usize - 2] = v,
            ('C', _) => {
                if self.read_end(4, v) {
                    (self.c1, self.c2) = (self.place_of(self.c1), self.place_of(self.c2));
                    self.draw_cubic()?;
                }
            }
            ('S', 0) => {
                let mirrored = [0, 1].map(|k| 2.0 * self.at[k] - self.c2[k]);
                self.c1 = if self.last_cubic { mirrored } else { self.at };
                self.c2[0] = v;
            }
            ('S', 1) => self.c2[1] = v,
            ('S', _) => {
                if self.read_end(2, v) {
                    self.c2 = self.place_of(self.c2);
                    self.draw_cubic()?;
                }
            }
            ('Q', p @ (0 | 1)) => self.c1[p as usize] = v,
            ('Q', _) => {
                if self.read_end(2, v) {
                    self.c1 = self.place_of(self.c1);
                    self.draw_quad()?;
                }
            }
            ('T', p) => {
                if p == 0 {
                    let mirrored = [0, 1].map(|k| 2.0 * self.at[k] - self.c1[k]);
                    self.c1 = if self.last_quad { mirrored } else { self.at };
                }
                if self.read_end(0, v) {
                    self.draw_quad()?;
                }
            }
            ('M', _) => {
                if self.read_end(0, v) {
                    self.move_to()?;
                }
            }
            (axis @ ('H' | 'V'), 0) => {
                let axis = usize::from(axis == 'V');
                self.to = self.at;
                self.to[axis] = self.place(v, axis);
                let to = self.to;
                self.path().push(to);
                self.end_segment();
            }
            ('Z', _) => {
                if let Some(&first) = self.path().first() {
                    self.path().push(first);
                    self.at = first;
                }
                self.list.push(vec![]);
                self.closed = true;
                self.last_cubic = false;
                self.last_quad = false;
            }
            _ => {}
        }
        Ok(())
    }
    /// Each open path has become its stroke's outline, unless some path was closed and the open
    /// one comes last.
    fn finish(mut self) -> Load<Vec<Path>> {
        while self.list.pop_if(|p| p.is_empty()).is_some() {}
        if !self.closed {
            self.stroke_last_if_open()?;
        }
        Ok(self.list)
    }
}
fn path_data(data: &str, stroke: Stroke, disc: &Discretizer) -> Load<Vec<Path>> {
    let mut reader = PathReader {
        stroke,
        disc,
        list: vec![vec![]],
        command: ' ',
        point: 0,
        at: [0.0; 2],
        to: [0.0; 2],
        c1: [0.0; 2],
        c2: [0.0; 2],
        r: [0.0; 2],
        angle: 0.0,
        large: false,
        sweep: false,
        last_cubic: false,
        last_quad: false,
        closed: false,
        curve_points: 0,
    };
    reader.read(data)?;
    reader.finish()
}

/// "x1,y1 x2,y2 ...". An odd number out is dropped.
fn parse_points(text: &str) -> Path {
    split_tokens(text, " ,", "").chunks_exact(2).map(|p| [parse_double(p[0]), parse_double(p[1])]).collect()
}
/// With 6 significant digits, as libsvg prints numbers that it reads again.
fn six_digits(v: f64) -> String {
    format!("{v:.5e}")
}
fn rect_paths(el: &XmlNode, disc: &Discretizer) -> Load<Vec<Path>> {
    let [x, y, w, h, mut rx, mut ry] = ["x", "y", "width", "height", "rx", "ry"].map(|a| parse_double(el.attr(a)));
    let (has_rx, has_ry) = (rx.abs() >= 1e-8, ry.abs() >= 1e-8);
    if !has_rx && !has_ry {
        return Ok(vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]]);
    }
    if !has_rx {
        rx = ry;
    }
    if !has_ry {
        ry = rx;
    }
    rx = min(rx, w / 2.0);
    ry = min(ry, h / 2.0);
    let [left, right, x1, x2] = [x, x + w, x + rx, x + w - rx].map(six_digits);
    let [top, bottom, y1, y2] = [y, y + h, y + ry, y + h - ry].map(six_digits);
    let arc = format!("A {},{} 0 0,1", six_digits(rx), six_digits(ry));
    let data = format!(
        "M {x1},{top} H {x2} {arc} {right},{y1} V {y2} {arc} {x2},{bottom} \
         H {x1} {arc} {left},{y2} V {y1} {arc} {x1},{top} z"
    );
    path_data(&data, Stroke::of(el), disc)
}
/// The outlines an element draws, in its own coordinates.
fn element_paths(el: &XmlNode, disc: &Discretizer) -> Load<Vec<Path>> {
    let number = |name| parse_double(el.attr(name));
    let stroke_outline = |line: &[Pt]| {
        let mut out = vec![];
        Stroke::of(el).outline(line, &mut out).map(|()| out)
    };
    Ok(match el.tag {
        "path" => path_data(el.attr("d"), Stroke::of(el), disc)?,
        "circle" | "ellipse" => {
            let (cx, cy) = (number("cx"), number("cy"));
            let (rx, ry) =
                if el.tag == "circle" { (number("r"), number("r")) } else { (number("rx"), number("ry")) };
            let n = disc.circular(max(rx, ry), 360.0).unwrap_or(3).max(40);
            let point = |i| {
                let a = f64::from(i) * 360.0 / f64::from(n);
                [rx * sin_deg(a) + cx, ry * cos_deg(a) + cy]
            };
            vec![(1..=n).map(point).collect()]
        }
        "line" => stroke_outline(&[[number("x1"), number("y1")], [number("x2"), number("y2")]])?,
        "polyline" => stroke_outline(&parse_points(el.attr("points")))?,
        "polygon" => {
            let mut path = parse_points(el.attr("points"));
            path.extend(path.first().copied());
            vec![path]
        }
        "rect" => rect_paths(el, disc)?,
        _ => vec![],
    })
}

fn is_shape_tag(tag: &str) -> bool {
    let tags = [
        "svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "use", "text", "tspan",
    ];
    tags.contains(&tag)
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// Inside <defs>: nothing is drawn, only noted.
    Defs,
    /// Inside what a <use> copies.
    Clone,
}
struct Walk<'a> {
    disc: &'a Discretizer,
    filter: &'a SvgFilter,
    /// The shapes in <defs> by id, those read so far.
    defs: HashMap<&'a str, &'a XmlNode<'a>>,
    /// The outlines of each element drawn.
    shapes: Vec<Vec<Path>>,
    matched: bool,
    images: usize,
    /// Elements walked and points drawn, those of copies too.
    emitted: usize,
}
/// Where in the document the walk is.
#[derive(Clone, Copy)]
struct Place<'b> {
    m: Mat3,
    /// The nearest element around that is selected or hidden decides this.
    included: bool,
    /// The Inkscape layers around.
    layers: &'b [&'b str],
    mode: Mode,
}
fn own_layer<'a>(el: &'a XmlNode) -> Option<&'a str> {
    el.find_attr("inkscape:label").filter(|_| el.attr("inkscape:groupmode") == "layer")
}
impl<'a> Walk<'a> {
    /// With an id or a class, those elements, inside the layer if one is given too. With a layer
    /// alone, its own group.
    fn selects(&self, el: &XmlNode, layers: &[&str]) -> bool {
        let SvgFilter { id, class, layer } = self.filter;
        if id.is_none() && class.is_none() {
            return layer.as_deref().is_some_and(|l| layers.last() == Some(&l)) && own_layer(el).is_some();
        }
        let has_id = id.as_deref().is_some_and(|id| el.find_attr("id") == Some(id));
        let has_class = |c: &String| split_tokens(el.attr("class"), " \t\r\n", "").contains(&c.as_str());
        (has_id || class.as_ref().is_some_and(has_class))
            && layer.as_ref().is_none_or(|l| layers.contains(&l.as_str()))
    }
    fn draw(&mut self, el: &XmlNode, m: &Mat3) -> Load {
        let mut paths = element_paths(el, self.disc)?;
        for p in &mut paths {
            self.emitted += p.len();
            if self.emitted > MAX_IMPORT_ELEMENTS {
                return Err(too_large("SVG"));
            }
            p.iter_mut().for_each(|pt| *pt = m.apply(*pt));
        }
        if !paths.is_empty() {
            self.shapes.push(paths);
        }
        Ok(())
    }
    fn walk(&mut self, el: &'a XmlNode<'a>, at: Place) -> Load {
        self.emitted += 1;
        if self.emitted > MAX_IMPORT_ELEMENTS {
            return Err(too_large("SVG"));
        }
        let at = Place { mode: if el.tag == "defs" { Mode::Defs } else { at.mode }, ..at };
        // Not a shape: as if it were not there, its transform too.
        if !is_shape_tag(el.tag) {
            if el.tag == "image" && at.included && at.mode != Mode::Defs {
                self.images += 1;
            }
            return el.children.iter().try_for_each(|c| self.walk(c, at));
        }
        let is_page = el.tag == "svg"; // libsvg reads no id, layer or transform for it
        let layers: Vec<&str>;
        let at = match own_layer(el) {
            Some(own) if !is_page => {
                layers = [at.layers, &[own]].concat();
                Place { layers: &layers, ..at }
            }
            _ => at,
        };
        let selected = !is_page && self.selects(el, at.layers);
        self.matched |= selected;
        let display = match style_property(el, "display") {
            "" => el.attr("display"),
            style => style,
        };
        let hidden = !is_page && display == "none";
        let included = selected || !hidden && at.included;
        let m = if is_page { at.m } else { at.m * parse_transform(el.attr("transform")) };
        if at.mode == Mode::Defs {
            if let Some(id) = el.find_attr("id").filter(|_| !is_page) {
                self.defs.entry(id).or_insert(el);
            }
        } else if included {
            self.draw(el, &m)?;
        }
        if el.tag == "use" && at.mode == Mode::Normal {
            self.walk_use(el, Place { included, ..at })?;
        }
        let is_container = is_page || matches!(el.tag, "g" | "text" | "tspan");
        let inside = if is_container { Place { m, included, ..at } } else { at };
        el.children.iter().try_for_each(|c| self.walk(c, inside))
    }
    /// The copy is moved by the transform of the <use>, then by its x and y, of which libsvg keeps
    /// 6 digits.
    fn walk_use(&mut self, el: &XmlNode, at: Place) -> Load {
        let href = match el.attr("href") {
            "" => el.attr("xlink:href"),
            href => href,
        };
        let Some(shape) = href.strip_prefix('#').and_then(|id| self.defs.get(id).copied()) else { return Ok(()) };
        let [x, y] = ["x", "y"].map(|a| six_digits(parse_double(el.attr(a))));
        let m = at.m * parse_transform(&format!("{} translate({x},{y})", el.attr("transform")));
        self.walk(shape, Place { m, mode: Mode::Clone, ..at })
    }
}

/// The width or height of the page: a number and its unit.
#[derive(Clone, Copy)]
struct PageLength<'a> {
    n: f64,
    unit: &'a str,
}
impl PageLength<'_> {
    fn parse(text: &str) -> Option<PageLength<'_>> {
        let s = trim(text);
        let number = strtod(s.as_bytes());
        let unit = trim(&s[number.used..]);
        let known = ["", "px", "pt", "pc", "in", "cm", "mm", "%", "em", "ex"].contains(&unit);
        (number.used > 0 && known).then_some(PageLength { n: number.value, unit })
    }
}
/// In millimeters. `view_size` is the size of the viewBox along the same axis.
fn page_length_mm(length: Option<PageLength>, view_size: Option<f64>, dpi: f64) -> f64 {
    let Some(PageLength { n, unit }) = length else { return view_size.map_or(0.0, |v| 25.4 * v / dpi) };
    match unit {
        "" => 25.4 * n / dpi,
        "px" => 25.4 * n / 96.0,
        "pt" => 25.4 * n / 72.0,
        "pc" => 25.4 * n / 6.0,
        "in" => 25.4 * n,
        "cm" => 10.0 * n,
        "mm" => n,
        "%" => view_size.map_or(0.0, |v| 25.4 * (n / 100.0) * v / dpi),
        _ => view_size.unwrap_or(0.0), // em and ex, whatever the number
    }
}
/// x, y, width and height.
fn parse_view_box(text: &str) -> Option<[f64; 4]> {
    let tokens: [&str; 4] = split_tokens(text, " ,", "").try_into().ok()?;
    let numbers = tokens.map(|t| Some(strtod(t.as_bytes())).filter(|n| n.used == t.len()).map(|n| n.value));
    let [Some(x), Some(y), Some(w), Some(h)] = numbers else { return None };
    (!(w < 0.0 || h < 0.0)).then_some([x, y, w, h])
}
/// preserveAspectRatio="[defer] <align> [meet|slice]": which part of the space left goes before the
/// drawing, or `None` to stretch it, and whether to slice. All is "xMidYMid meet" when any part is bad.
fn parse_aspect_ratio(text: &str) -> (Option<Pt>, bool) {
    let default = (Some([0.5, 0.5]), false);
    let mut parts = split_tokens(text, " ", "");
    if parts.first() == Some(&"defer") {
        parts.remove(0);
    }
    let (align, slice) = match parts[..] {
        [align] | [align, "meet"] => (align, false),
        [align, "slice"] => (align, true),
        _ => return default,
    };
    let fraction = |s: &str| match s {
        "Min" => Some(0.0),
        "Mid" => Some(0.5),
        "Max" => Some(1.0),
        _ => None,
    };
    if align == "none" {
        return (None, slice);
    }
    let axes = align.strip_prefix('x').and_then(|a| a.split_once('Y'));
    match axes.map(|(x, y)| (fraction(x), fraction(y))) {
        Some((Some(x), Some(y))) => (Some([x, y]), slice),
        _ => default,
    }
}
/// From the units of the file to millimeters, y up, on the page that `root` describes.
fn map_to_page(root: &XmlNode, dpi: f64, center: bool, shapes: &mut [Vec<Path>]) {
    let view = parse_view_box(root.attr("viewBox"));
    let (width, height) = (PageLength::parse(root.attr("width")), PageLength::parse(root.attr("height")));
    let page = [
        page_length_mm(width, view.map(|v| v[2]), dpi),
        page_length_mm(height, view.map(|v| v[3]), dpi),
    ];
    // Without a viewBox a unit is a millimeter.
    let (mut scale, mut origin, mut space) = ([1.0; 2], [0.0; 2], [0.0; 2]);
    if let Some([x, y, w, h]) = view {
        // A length in percent scales the origin too.
        let start = |v: f64, length: Option<PageLength>| match length {
            Some(PageLength { n, unit: "%" }) => v * n / 100.0,
            _ => v,
        };
        origin = [start(x, width), start(y, height)];
        scale = [page[0] / w, page[1] / h]; // a size of 0 gives infinity, which min() drops
        let (align, slice) = parse_aspect_ratio(root.attr("preserveAspectRatio"));
        if let Some(before) = align {
            let s = if slice { max(scale[0], scale[1]) } else { min(scale[0], scale[1]) };
            scale = [s; 2];
            space = [before[0] * (page[0] - s * w), before[1] * (page[1] - s * h)];
        }
    }
    let points = || shapes.iter().flatten().flatten();
    // The y of the origin is added, not subtracted: so OpenSCAD places it.
    let (dx, dy, flip_at) = if center {
        // The middle of the scaled drawing goes to the origin.
        let middle = [0, 1].map(|k| {
            let bounds = points().map(|p| scale[k] * p[k]);
            let (lo, hi) = bounds.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (min(lo, q), max(hi, q)));
            (lo + hi) / 2.0
        });
        (-middle[0], 0.0, middle[1])
    } else {
        (space[0], space[1], page[1])
    };
    for p in shapes.iter_mut().flatten().flatten() {
        *p = [scale[0] * (p[0] - origin[0]) + dx, flip_at - dy - scale[1] * (p[1] + origin[1])];
    }
}

/// Each element is filled even-odd on its own, then all are joined.
fn fill(shapes: &[Vec<Path>]) -> Load<Polygons> {
    let fill_one = |s: &Vec<Path>| {
        let contours: Polygons = s.iter().map(|p| p.iter().map(|p| Vec2::new(p[0], p[1])).collect()).collect();
        Section::new(&contours, FillRule::EvenOdd)
    };
    take_range_error(); // forget one from before
    let all = Section::batch(&shapes.iter().map(fill_one).collect::<Vec<_>>());
    if take_range_error() { Err(RANGE_ERROR.into()) } else { Ok(all.polygons().clone()) }
}

pub fn load_svg(path: &str, options: &SvgOptions) -> Load<SvgImport> {
    let SvgOptions { filter, center, disc, .. } = options;
    let dpi = if options.dpi > 0.0 { options.dpi } else { 72.0 };
    let text = read_text(path)?;
    let root = parse_xml(&text).ok_or_else(|| format!("'{path}' is not a well-formed SVG file"))?;
    let filtered = filter.id.is_some() || filter.class.is_some() || filter.layer.is_some();
    let mut walk =
        Walk { disc, filter, defs: HashMap::new(), shapes: vec![], matched: false, images: 0, emitted: 0 };
    walk.walk(&root, Place { m: IDENTITY, included: !filtered, layers: &[], mode: Mode::Normal })?;
    let bitmap_only = walk.images > 0 && walk.shapes.is_empty();
    map_to_page(&root, dpi, *center, &mut walk.shapes);
    Ok(SvgImport { contours: fill(&walk.shapes)?, matched: !filtered || walk.matched, bitmap_only })
}
