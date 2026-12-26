//! import() of DXF files, as OpenSCAD 2026.02.01 does it.
//!
//! Every entity becomes straight segments, each point is moved to a grid of 1/1024, and the
//! segments are chained end to end into paths. Every path is a polygon: an open one is closed by a
//! straight edge. origin= and scale= come before the grid and the segment counts.

use crate::geom::{SimplePolygon, Vec2};
use crate::hash_order::hash_order;
use crate::import_text::*;
use crate::segments::Discretizer;
use openscad_rs_parser::utf8_path;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, VecDeque};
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
        let (a, b) = (self.align(a), self.align(b));
        if a != b {
            self.count_one()?;
            out.push((a, b));
        }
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

/// Points on the grid are equal when their bits are: none is -0 or NaN.
fn key(p: Pt) -> [u64; 2] {
    p.map(f64::to_bits)
}
struct Joiner<'a> {
    segments: &'a [Segment],
    used: Vec<bool>,
    /// The segments that end at a point, in file order.
    by_end: FxHashMap<[u64; 2], Vec<usize>>,
}
impl Joiner<'_> {
    /// Uses the first segment left that goes on from `p`, and gives its far end. With `visited`,
    /// the path may not come back to a point it goes through, except to `other`, its other end.
    fn take(&mut self, p: Pt, other: Pt, visited: Option<&mut FxHashSet<[u64; 2]>>) -> Option<Pt> {
        let segments = self.segments;
        let far = |i: usize| if segments[i].0 == p { segments[i].1 } else { segments[i].0 };
        let allowed = |i: &usize| {
            let end = far(*i);
            !self.used[*i] && (end == other || !visited.as_ref().is_some_and(|v| v.contains(&key(end))))
        };
        let next = self.by_end.get(&key(p))?.iter().copied().find(allowed)?;
        self.used[next] = true;
        if let Some(visited) = visited {
            visited.insert(key(far(next)));
        }
        Some(far(next))
    }
    fn walk(&mut self, first: usize, from: Pt, to: Pt, simple: bool) -> SimplePolygon {
        self.used[first] = true;
        let mut path = VecDeque::from([from, to]);
        let mut visited = simple.then(|| FxHashSet::from_iter([key(from), key(to)]));
        let (mut start, mut end) = (from, to);
        let mut closed = false;
        while let Some(next) = self.take(end, start, visited.as_mut()) {
            if next == start {
                closed = true;
                break;
            }
            path.push_back(next);
            end = next;
        }
        while !closed {
            match self.take(start, end, visited.as_mut()) {
                Some(previous) if previous != end => {
                    path.push_front(previous);
                    start = previous;
                }
                _ => break,
            }
        }
        path.into_iter().map(|[x, y]| Vec2::new(x, y)).collect()
    }
}
/// First the chains with a loose end, from that end; then the rest.
fn join_segments(segments: &[Segment]) -> Vec<SimplePolygon> {
    let mut by_end: FxHashMap<_, Vec<usize>> = FxHashMap::default();
    for (i, (a, b)) in segments.iter().enumerate() {
        by_end.entry(key(*a)).or_default().push(i);
        by_end.entry(key(*b)).or_default().push(i);
    }
    let mut joiner = Joiner { segments, used: vec![false; segments.len()], by_end };
    let mut paths = vec![];
    for (i, &(a, b)) in segments.iter().enumerate() {
        let loose = |p| joiner.by_end[&key(p)].len() == 1;
        if joiner.used[i] {
            continue;
        }
        if loose(a) {
            paths.push(joiner.walk(i, a, b, false));
        } else if loose(b) {
            paths.push(joiner.walk(i, b, a, false));
        }
    }
    for (i, &(a, b)) in segments.iter().enumerate() {
        if !joiner.used[i] {
            paths.push(joiner.walk(i, a, b, true));
        }
    }
    paths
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
            let numeric = matches!(number, 10..=16 | 20..=26 | 40..=42 | 50 | 51 | 70);
            let n = strtod(value.as_bytes());
            if numeric && (value.is_empty() || n.used != value.len()) {
                self.warnings.push(format!("Illegal value '{value}'in `{path}'"));
                continue;
            }
            match number {
                2 => e.name = value.to_string(),
                8 => e.layer = value.to_string(),
                10 | 11 => e.xs.push(n.value),
                20 | 21 => e.ys.push(n.value),
                40 => e.g40 = Some(n.value),
                41 => e.g41 = Some(n.value),
                42 => e.g42 = Some(n.value),
                50 => e.g50 = Some(n.value),
                51 => e.g51 = Some(n.value),
                70 => e.flags = n.value as i32,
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
