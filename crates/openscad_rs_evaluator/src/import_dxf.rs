//! import() of DXF files, as OpenSCAD 2026.02.01 does it.
//!
//! Every entity becomes straight segments, each point is moved to a grid of 1/1024, and the
//! segments are chained end to end into paths, by the rules of `join_segments`. Every path is a
//! polygon: an open one is closed by a straight edge. A segment of no length counts as one: it
//! decides what is a loose end. origin= and scale= come before the grid and the segment counts.

use crate::geom::{SimplePolygon, Vec2};
use crate::hash_order::hash_order;
use crate::import_text::*;
use crate::segments::Discretizer;
use openscad_rs_parser::utf8_path;
use rustc_hash::FxHashMap;
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;
use std::path::is_separator;

pub struct DxfOptions {
    pub layer: Option<String>,
    pub origin: [f64; 2],
    pub scale: f64,
    pub disc: Discretizer,
}
impl Default for DxfOptions {
    fn default() -> Self {
        DxfOptions { layer: None, origin: [0.0; 2], scale: 1.0, disc: Discretizer::default() }
    }
}
#[derive(Debug, Default)]
pub struct DxfImport {
    pub contours: Vec<SimplePolygon>,
    pub warnings: Vec<String>,
}

type Pt = [f64; 2];
type Segment = (Pt, Pt);
type Load<T = ()> = Result<T, String>;
const GRID: f64 = 1024.0;
const SUPPORTED: [&str; 10] = [
    "LINE", "CIRCLE", "ARC", "ELLIPSE", "LWPOLYLINE", "INSERT", "DIMENSION", "POLYLINE", "VERTEX", "SEQEND",
];
const STRUCTURE: [&str; 4] = ["SECTION", "ENDSEC", "BLOCK", "ENDBLK"];
/// Blocks can insert each other, or themselves.
const MAX_INSERT_DEPTH: usize = 32;

/// The group values of an entity as they were read.
#[derive(Clone, Default)]
struct Entity {
    kind: String,
    layer: String,
    /// Group 2: the block of an INSERT, the own name of a BLOCK or a SECTION.
    name: String,
    /// Groups 10 and 11, and 20 and 21, in the order of the file.
    xs: Vec<f64>,
    ys: Vec<f64>,
    g40: Option<f64>,
    g41: Option<f64>,
    g42: Option<f64>,
    g50: Option<f64>,
    g51: Option<f64>,
    /// Group 70.
    flags: i32,
}
impl Entity {
    fn pt(&self, i: usize) -> Pt {
        [self.xs[i], self.ys[i]]
    }
    /// Does it have the coordinates it needs?
    fn is_complete(&self) -> bool {
        let count = self.xs.len().min(self.ys.len());
        match self.kind.as_str() {
            "LINE" | "ELLIPSE" => count >= 2,
            "CIRCLE" | "ARC" | "INSERT" | "VERTEX" => count >= 1,
            "LWPOLYLINE" => self.xs.len() == self.ys.len(),
            _ => true,
        }
    }
}

/// From one angle to the other, whole turns added until it is not negative.
fn sweep(from: f64, to: f64, turn: f64) -> f64 {
    let d = to - from;
    if d < 0.0 {
        let rest = d % turn;
        return if rest < 0.0 { rest + turn } else { rest };
    }
    d
}

/// (v - origin) * scale. The inside of a block is built without it.
#[derive(Clone, Copy)]
struct Frame {
    origin: Pt,
    scale: f64,
}
impl Frame {
    fn pt(&self, p: Pt) -> Pt {
        [(p[0] - self.origin[0]) * self.scale, (p[1] - self.origin[1]) * self.scale]
    }
}

/// center + u cos(t) + v sin(t). The number of segments goes by `r`.
struct Curve {
    center: Pt,
    u: Pt,
    v: Pt,
    r: f64,
    start: f64,
    sweep: f64,
}

struct Builder<'a> {
    disc: Discretizer,
    blocks: &'a HashMap<String, Vec<Entity>>,
    path: &'a str,
    /// Segments made and blocks inserted.
    emitted: usize,
    cells: FxHashMap<(i64, i64), Pt>,
}
impl Builder<'_> {
    fn too_large(&self) -> String {
        too_large(&format!("DXF file '{}'", self.path))
    }
    fn count_one(&mut self) -> Load {
        self.emitted += 1;
        if self.emitted > MAX_IMPORT_ELEMENTS { Err(self.too_large()) } else { Ok(()) }
    }
    /// The point's place on the grid, or a point already seen there or in a cell beside it.
    fn align(&mut self, p: Pt) -> Pt {
        let [kx, ky] = p.map(|c| (c * GRID).round() as i64);
        if let Some(seen) = self.cells.get(&(kx, ky)) {
            return *seen;
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(seen) = self.cells.get(&(kx.wrapping_add(dx), ky.wrapping_add(dy))) {
                    return *seen;
                }
            }
        }
        let snapped = [kx as f64 / GRID, ky as f64 / GRID];
        self.cells.insert((kx, ky), snapped);
        snapped
    }
    fn add(&mut self, a: Pt, b: Pt, out: &mut Vec<Segment>) -> Load {
        if !a.iter().chain(&b).all(|c| c.is_finite()) {
            return Ok(());
        }
        self.count_one()?;
        let segment = (self.align(a), self.align(b));
        out.push(segment);
        Ok(())
    }
    fn curve(&mut self, c: &Curve, out: &mut Vec<Segment>) -> Load {
        if !c.start.is_finite() || !c.sweep.is_finite() {
            return Ok(());
        }
        let n = self.disc.circular(c.r, c.sweep * 180.0 / PI).unwrap_or(3);
        if n as usize > MAX_IMPORT_ELEMENTS - self.emitted {
            return Err(self.too_large());
        }
        let at = |i: i32| {
            let t = c.start + c.sweep * f64::from(i) / f64::from(n);
            [0, 1].map(|k| c.center[k] + c.u[k] * t.cos() + c.v[k] * t.sin())
        };
        (0..n).try_for_each(|i| self.add(at(i), at(i + 1), out))
    }
    fn entity(&mut self, e: &Entity, f: Frame, out: &mut Vec<Segment>, depth: usize) -> Load {
        match e.kind.as_str() {
            "LINE" => self.add(f.pt(e.pt(0)), f.pt(e.pt(1)), out),
            "CIRCLE" | "ARC" => {
                let r = e.g40.unwrap_or(0.0) * f.scale;
                let (mut start, mut turn) = (0.0, 2.0 * PI);
                if e.kind == "ARC" {
                    let from = e.g50.unwrap_or(0.0);
                    turn = sweep(from, e.g51.unwrap_or(0.0), 360.0) * PI / 180.0;
                    start = from * (PI / 180.0);
                }
                let center = f.pt(e.pt(0));
                self.curve(&Curve { center, u: [r, 0.0], v: [0.0, r], r, start, sweep: turn }, out)
            }
            "ELLIPSE" => {
                let u = e.pt(1).map(|c| c * f.scale);
                let ratio = e.g40.unwrap_or(0.0);
                let start = e.g41.unwrap_or(0.0);
                let curve = Curve {
                    center: f.pt(e.pt(0)),
                    u,
                    v: [-u[1] * ratio, u[0] * ratio],
                    r: u[0].hypot(u[1]),
                    start,
                    sweep: sweep(start, e.g42.unwrap_or(0.0), 2.0 * PI), // no angles: an empty arc
                };
                self.curve(&curve, out)
            }
            "LWPOLYLINE" => {
                let n = e.xs.len();
                for i in 1..n {
                    self.add(f.pt(e.pt(i - 1)), f.pt(e.pt(i)), out)?;
                }
                if e.flags & 1 != 0 && n > 1 {
                    self.add(f.pt(e.pt(n - 1)), f.pt(e.pt(0)), out)?;
                }
                Ok(())
            }
            "INSERT" => self.insert(e, f, out, depth),
            _ => Ok(()),
        }
    }
    /// The base point of the block is not used.
    fn insert(&mut self, e: &Entity, f: Frame, out: &mut Vec<Segment>, depth: usize) -> Load {
        let blocks = self.blocks;
        let Some(block) = blocks.get(&e.name).filter(|_| depth <= MAX_INSERT_DEPTH) else { return Ok(()) };
        // Counted too: blocks that insert each other twice take forever even when they draw nothing.
        self.count_one()?;
        let mut inner = vec![];
        for part in block {
            self.entity(part, Frame { origin: [0.0; 2], scale: 1.0 }, &mut inner, depth + 1)?;
        }
        let (sx, sy) = (e.g41.unwrap_or(1.0), e.g42.unwrap_or(1.0));
        let angle = e.g50.unwrap_or(0.0) * PI / 180.0;
        let (c, s) = (angle.cos(), angle.sin());
        let [ox, oy] = e.pt(0);
        let place = |p: Pt| {
            let (x, y) = (p[0] * sx, p[1] * sy);
            f.pt([ox + c * x - s * y, oy + s * x + c * y])
        };
        inner.into_iter().try_for_each(|(a, b)| self.add(place(a), place(b), out))
    }
}

/// Does an open path turn left at its leftmost point (the first, if several are equally far left)?
/// The point before it is then seen steeper than the point after it, straight up being steepest.
/// The path is taken as closed, its last point standing for its first.
fn turns_left(path: &[Pt]) -> bool {
    let n = path.len();
    let i = (1..n).fold(0, |i, k| if path[k][0] < path[i][0] { k } else { i });
    let at = path[i];
    let slope = |p: Pt| {
        if p[0] != at[0] {
            (p[1] - at[1]) / (p[0] - at[0])
        } else if p[1] >= at[1] {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        }
    };
    slope(path[if i == 0 { n - 2 } else { i - 1 }]) > slope(path[if i == n - 1 { 1 } else { i + 1 }])
}

/// A point where segments end.
#[derive(Default)]
struct Point {
    /// In file order; one of no length is there twice.
    segments: Vec<usize>,
    /// How many of them are left, and where to look for the first of those.
    left: usize,
    next: usize,
}
struct Joiner<'a> {
    segments: &'a [Segment],
    /// The points at the two ends of each segment.
    ends: Vec<[usize; 2]>,
    points: Vec<Point>,
    used: Vec<bool>,
    /// The segments that have, or had, a loose end.
    loose: BTreeSet<usize>,
}
impl Joiner<'_> {
    fn first_left(&mut self, point: usize) -> Option<usize> {
        let p = &mut self.points[point];
        while p.segments.get(p.next).is_some_and(|i| self.used[*i]) {
            p.next += 1;
        }
        p.segments.get(p.next).copied()
    }
    fn note_loose(&mut self, point: usize) {
        if self.points[point].left == 1 {
            let last = self.first_left(point);
            self.loose.extend(last);
        }
    }
    /// The path from one end of a segment.
    fn walk(&mut self, first: usize, end: usize) -> Vec<Pt> {
        let at = |i: usize, end: usize| if end == 0 { self.segments[i].0 } else { self.segments[i].1 };
        let mut path = vec![at(first, end)];
        let mut step = Some((first, end));
        while let Some((i, end)) = step {
            path.push(at(i, 1 - end));
            self.used[i] = true;
            let ends = self.ends[i];
            ends.iter().for_each(|p| self.points[*p].left -= 1);
            ends.iter().for_each(|p| self.note_loose(*p));
            let here = ends[1 - end];
            step = self.first_left(here).map(|i| (i, usize::from(self.ends[i][0] != here)));
        }
        path
    }
}
/// Chains segments end to end. The rules were read off OpenSCAD 2026.11-RC1's output for small
/// networks of LINEs:
///
/// - A path takes the first segment left in file order at its end point, until none is left there.
///   It may pass its own start and other points again.
/// - A point where only one segment left ends is a loose end. While there are any, the first
///   segment in the file with one starts a path there; taking a path can leave new loose ends.
/// - Then the first segment left starts a path at its first point. Such a path should end where it
///   began; one that does not loses its last point when it turns left (above), its first when it
///   does not -- and always its first when the file has a path from a loose end.
///
/// Not reproduced: in RC1 a line inside a BLOCK's definition whose raw coordinates meet an open
/// chain's end keeps that end from being loose.
fn join_segments(segments: &[Segment]) -> Vec<SimplePolygon> {
    let mut numbers = FxHashMap::default(); // of the points, by their bits: none is -0 or NaN
    let mut points: Vec<Point> = vec![];
    let mut ends = vec![];
    for (i, &(a, b)) in segments.iter().enumerate() {
        ends.push([a, b].map(|p| {
            let number = *numbers.entry(p.map(f64::to_bits)).or_insert(points.len());
            if number == points.len() {
                points.push(Point::default());
            }
            points[number].segments.push(i);
            points[number].left += 1;
            number
        }));
    }
    let used = vec![false; segments.len()];
    let mut joiner = Joiner { segments, ends, points, used, loose: BTreeSet::new() };
    (0..joiner.points.len()).for_each(|p| joiner.note_loose(p));

    let mut paths = vec![];
    let mut any_loose = false;
    while let Some(i) = joiner.loose.pop_first() {
        if !joiner.used[i] {
            any_loose = true;
            let end = usize::from(joiner.points[joiner.ends[i][0]].left != 1);
            paths.push(joiner.walk(i, end));
        }
    }
    for i in 0..segments.len() {
        if !joiner.used[i] {
            let mut path = joiner.walk(i, 0);
            if path.first() == path.last() || !any_loose && turns_left(&path) {
                path.pop();
            } else {
                path.remove(0);
            }
            paths.push(path);
        }
    }
    paths.retain(|p| p.len() > 2); // fewer points enclose nothing
    paths.into_iter().map(|p| p.into_iter().map(|[x, y]| Vec2::new(x, y)).collect()).collect()
}

/// What the pairs of lines say: a group code, then its value.
#[derive(Default)]
struct Reader {
    top: Vec<Entity>,
    blocks: HashMap<String, Vec<Entity>>,
    section: String,
    block: Option<String>,
    /// POLYLINE ... SEQEND, gathered as one LWPOLYLINE.
    polyline: Option<Entity>,
    /// Counted by type, in the order they came.
    unsupported: Vec<(String, usize)>,
    unsupported_at: HashMap<String, usize>,
    warnings: Vec<String>,
}
impl Reader {
    fn read(&mut self, text: &str, path: &str) {
        let mut e = Entity::default();
        let mut lines = text.split_terminator('\n').map(|l| l.trim_matches([' ', '\t', '\r', '\n']));
        while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
            if code.is_empty() {
                continue;
            }
            let Some(number) = group_code(code) else {
                self.warnings.push(format!("Illegal ID '{code}' in `{path}'"));
                return;
            };
            if number == 0 {
                if !e.is_complete() {
                    // The entity goes on: the values of the next one may complete it.
                    self.warnings.push(format!("Not enough input values for {value}. in '{path}'"));
                    continue;
                }
                self.finish(std::mem::take(&mut e));
                self.begin(value);
                e.kind = value.to_string();
                continue;
            }
            let parsed = parse_dxf_number(number, value);
            if is_dxf_number(number) && parsed.is_none() {
                self.warnings.push(format!("Illegal value '{value}'in `{path}'"));
                continue;
            }
            let n = parsed.unwrap_or(0.0);
            match number {
                2 => e.name = value.to_string(),
                8 => e.layer = value.to_string(),
                10 | 11 => e.xs.push(n),
                20 | 21 => e.ys.push(n),
                40 => e.g40 = Some(n),
                41 => e.g41 = Some(n),
                42 => e.g42 = Some(n),
                50 => e.g50 = Some(n),
                51 => e.g51 = Some(n),
                70 => e.flags = n as i32,
                _ => {}
            }
        }
        if e.is_complete() {
            self.finish(e);
        }
    }
    /// Is this a place where entities are kept?
    fn keeps_entities(&self) -> bool {
        self.section == "ENTITIES" || self.section == "BLOCKS" && self.block.is_some()
    }
    fn begin(&mut self, kind: &str) {
        match kind {
            "ENDSEC" => self.section.clear(),
            "ENDBLK" => self.block = None,
            _ => {}
        }
        if self.keeps_entities() && !SUPPORTED.contains(&kind) && !STRUCTURE.contains(&kind) {
            let at = *self.unsupported_at.entry(kind.to_string()).or_insert(self.unsupported.len());
            if at == self.unsupported.len() {
                self.unsupported.push((kind.to_string(), 0));
            }
            self.unsupported[at].1 += 1;
        }
    }
    fn finish(&mut self, e: Entity) {
        match e.kind.as_str() {
            "SECTION" => self.section = e.name,
            "BLOCK" => self.block = Some(e.name),
            "ENDSEC" | "ENDBLK" => {}
            _ if !self.keeps_entities() => {}
            "POLYLINE" => {
                let (kind, layer, flags) = ("LWPOLYLINE".to_string(), e.layer, e.flags);
                self.polyline = Some(Entity { kind, layer, flags, ..Default::default() });
            }
            "VERTEX" => {
                if let Some(p) = &mut self.polyline {
                    p.xs.push(e.xs[0]);
                    p.ys.push(e.ys[0]);
                }
            }
            "SEQEND" => {
                if let Some(p) = self.polyline.take() {
                    self.keep(p);
                }
            }
            _ => self.keep(e),
        }
    }
    fn keep(&mut self, e: Entity) {
        match &self.block {
            Some(block) if self.section == "BLOCKS" => self.blocks.entry(block.clone()).or_default().push(e),
            _ => self.top.push(e),
        }
    }
}
/// The whole of `s` as a whole number. One too big for an i64 is no code that means anything.
fn group_code(s: &str) -> Option<i64> {
    match stol(s) {
        Ok((v, used)) => (used == s.len()).then_some(v),
        Err(_) => {
            let digits = s.trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8));
            let digits = digits.strip_prefix(['+', '-']).unwrap_or(digits);
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(i64::MAX)
        }
    }
}

/// The path as seen from the current directory, going by its text alone.
fn shown_path(path: &str) -> String {
    let cwd = std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned();
    let full = utf8_path::absolute(path);
    let parts = |p: &'_ str| p.split(is_separator).filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
    let (full, cwd) = (parts(&full), parts(&cwd));
    let shared = full.iter().zip(&cwd).take_while(|(a, b)| a == b).count();
    let up = cwd[shared..].iter().map(|_| "..");
    up.chain(full[shared..].iter().map(String::as_str)).collect::<Vec<_>>().join("/")
}

pub fn load_dxf(path: &str, options: &DxfOptions) -> Load<DxfImport> {
    let mut file = Reader::default();
    file.read(&read_text(path)?, path);
    let mut builder =
        Builder { disc: options.disc, blocks: &file.blocks, path, emitted: 0, cells: FxHashMap::default() };
    let mut segments = vec![];
    let frame = Frame { origin: options.origin, scale: options.scale };
    for e in file.top.iter().filter(|e| options.layer.as_ref().is_none_or(|l| e.layer == *l)) {
        builder.entity(e, frame, &mut segments, 0)?;
    }
    let mut warnings = file.warnings;
    for i in hash_order(file.unsupported.iter().map(|(kind, _)| kind.as_str())) {
        let (kind, count) = &file.unsupported[i];
        warnings.push(format!("Unsupported DXF Entity '{kind}' ({count}) in \"{}\".", shown_path(path)));
    }
    Ok(DxfImport { contours: join_segments(&segments), warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_code_is_a_whole_number() {
        let codes = [" 10", "+7", "10x", "", "x", "é1", "99999999999999999999", "\t-99999999999999999999", "99999999999999999999x"];
        let read = [Some(10), Some(7), None, None, None, None, Some(i64::MAX), Some(i64::MAX), None];
        assert_eq!(codes.map(group_code), read);
    }
}
