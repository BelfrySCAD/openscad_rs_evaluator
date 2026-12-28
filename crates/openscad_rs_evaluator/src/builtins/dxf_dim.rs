//! dxf_dim() and dxf_cross(): numbers measured in a DXF file. They read the file in a way of their
//! own; only what counts as a number is the same as for import().

use super::import::{resolve_file_path, text_of};
use super::prelude::*;
use crate::import_text::{is_dxf_number, parse_dxf_number, read_text};
use std::f64::consts::PI;

/// The group values of an entity that the two functions use.
#[derive(Default)]
struct DxfEntity {
    kind: String,
    layer: String,
    name: String,
    flags: i32,
    angle: f64,
    end_angle: f64,
    radius: f64,
    /// Groups 10 to 16 and 20 to 26.
    x: [f64; 7],
    y: [f64; 7],
}
type Pt = [f64; 2];
type Line = (Pt, Pt);

/// What both functions are told, and what they read by it.
struct Query {
    /// The file as the script wrote it, for messages.
    label: String,
    layer: String,
    entities: Vec<DxfEntity>,
}
impl Query {
    fn on_layer(&self) -> impl Iterator<Item = &DxfEntity> {
        self.entities.iter().filter(|e| self.layer.is_empty() || e.layer == self.layer)
    }
}

fn string_or_empty(v: &Value) -> String {
    v.as_str().map(|s| s.to_string()).unwrap_or_default()
}

/// Every entity in the order of the file, its points moved to (v - origin) * scale. Points 1, 2 and
/// 6 of a DIMENSION are offsets, so they are only scaled.
fn read_dxf(ev: &mut Evaluator, text: &str, path: &str, origin: Pt, scale: f64) -> Vec<DxfEntity> {
    let mut entities: Vec<DxfEntity> = vec![];
    let mut lines = text.split_terminator('\n').map(|l| l.trim_matches([' ', '\t', '\r', '\n']));
    while let (Some(id), Some(value)) = (lines.next(), lines.next()) {
        let Some(code) = id.parse::<i32>().ok().filter(|_| !id.starts_with('+')) else {
            ev.emit_warning(format!("WARNING: Illegal ID '{id}' in `{path}'"));
            entities.pop(); // OpenSCAD keeps an entity only when the next one begins
            break;
        };
        if code == 0 {
            entities.push(DxfEntity { kind: value.to_string(), ..Default::default() });
            continue;
        }
        let parsed = parse_dxf_number(code.into(), value);
        if is_dxf_number(code.into()) && parsed.is_none() {
            ev.emit_warning(format!("WARNING: Illegal value '{value}'in `{path}'"));
            continue;
        }
        let n = parsed.unwrap_or(0.0);
        let Some(e) = entities.last_mut() else { continue };
        match code {
            8 => e.layer = value.to_string(),
            1 => e.name = value.to_string(),
            70 => e.flags = n as i32,
            50 => e.angle = n,
            51 => e.end_angle = n,
            40 => e.radius = n * scale,
            10..=16 | 20..=26 => {
                let (slot, axis) = (code as usize % 10, code as usize / 10 - 1);
                let is_offset = e.kind == "DIMENSION" && matches!(slot, 1 | 2 | 6);
                let from = if is_offset { 0.0 } else { origin[axis] };
                [&mut e.x, &mut e.y][axis][slot] = (n - from) * scale;
            }
            _ => {}
        }
    }
    entities
}
/// `None`, with a warning, when the file cannot be read.
fn query(ev: &mut Evaluator, args: &CallArgs, node: &NodeRef, function: &str) -> EvalResult<Option<Query>> {
    let pos = Some(&node.position);
    let mut place = [0.0; 2];
    let origin = args.get(2, "origin");
    match origin.as_list().map(|l| l.iter().map(Value::as_num).collect::<Vec<_>>()).as_deref() {
        Some([Some(x), Some(y)]) => place = [*x, *y],
        _ if origin.is_undef() => {}
        _ => {
            let given = fmt_value(&origin);
            ev.warn(&format!("{function}(..., origin={given}) could not be converted"), pos);
        }
    }
    let scale = args.get(3, "scale").as_num().unwrap_or(1.0);
    let file = args.get(0, "file");
    let label = if file.is_undef() { String::new() } else { text_of(&file) };
    let path = resolve_file_path(ev, &file, node)?;
    let Ok(text) = read_text(&path) else {
        ev.warn(&format!("Can't open DXF file '{label}'!"), pos);
        return Ok(None);
    };
    let entities = read_dxf(ev, &text, &path, place, scale);
    Ok(Some(Query { label, layer: string_or_empty(&args.get(1, "layer")), entities }))
}

/// Which way (dx, dy) points, in degrees from +y towards +x.
fn bearing(dx: f64, dy: f64) -> f64 {
    dx.atan2(dy) * 180.0 / PI
}
/// dxf_dim(file, layer, origin, scale, name)
pub fn builtin_dxf_dim(ev: &mut Evaluator, args: &CallArgs, node: &NodeRef) -> EvalResult<Value> {
    let Some(q) = query(ev, args, node, "dxf_dim")? else { return Ok(Value::Undef) };
    let name = string_or_empty(&args.get(4, "name"));
    let what = format!("'{name}' in '{}', layer '{}'", q.label, q.layer);
    let Some(e) = q.on_layer().find(|e| e.kind == "DIMENSION" && (name.is_empty() || e.name == name)) else {
        ev.warn(&format!("Can't find dimension {what}!"), Some(&node.position));
        return Ok(Value::Undef);
    };
    let (dx, dy) = (e.x[4] - e.x[3], e.y[4] - e.y[3]);
    let size = match e.flags & 7 {
        0 => {
            let a = e.angle * PI / 180.0;
            (dx * a.cos() + dy * a.sin()).abs()
        }
        1 => dx.hypot(dy),
        2 => (bearing(e.x[0] - e.x[5], e.y[0] - e.y[5]) - bearing(dx, dy)).abs(),
        3 | 4 => (e.x[5] - e.x[0]).hypot(e.y[5] - e.y[0]),
        6 if e.flags & 64 != 0 => e.x[3],
        6 => e.y[3],
        _ => {
            ev.warn(&format!("Dimension {what} has unsupported type!"), Some(&node.position));
            return Ok(Value::Undef);
        }
    };
    Ok(Value::Num(size))
}

fn same(p: Pt, q: Pt) -> bool {
    (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6
}
/// Where the lines cross, however far they must be drawn on.
fn crossing(l: Line, m: Line) -> Option<Pt> {
    let (rx, ry) = (l.1[0] - l.0[0], l.1[1] - l.0[1]);
    let (sx, sy) = (m.1[0] - m.0[0], m.1[1] - m.0[1]);
    let denominator = rx * sy - ry * sx;
    let t = ((m.0[0] - l.0[0]) * sy - (m.0[1] - l.0[1]) * sx) / denominator;
    (denominator.abs() > 1e-12).then(|| [l.0[0] + t * rx, l.0[1] + t * ry])
}
/// dxf_cross(file, layer, origin, scale): where the first two lines cross that stand alone. A line
/// that touches another one or an arc is part of an outline.
pub fn builtin_dxf_cross(ev: &mut Evaluator, args: &CallArgs, node: &NodeRef) -> EvalResult<Value> {
    let Some(q) = query(ev, args, node, "dxf_cross")? else { return Ok(Value::Undef) };
    let mut lines: Vec<Line> = vec![];
    let mut arc_ends: Vec<Pt> = vec![];
    for e in q.on_layer() {
        match e.kind.as_str() {
            "LINE" => lines.push(([e.x[0], e.y[0]], [e.x[1], e.y[1]])),
            "ARC" => arc_ends.extend([e.angle, e.end_angle].map(|degrees| {
                let a = degrees * PI / 180.0;
                [e.x[0] + e.radius * a.cos(), e.y[0] + e.radius * a.sin()]
            })),
            _ => {}
        }
    }
    let touches = |i: usize| {
        [lines[i].0, lines[i].1].iter().any(|p| {
            let on_line = |(j, l): (usize, &Line)| j != i && (same(*p, l.0) || same(*p, l.1));
            lines.iter().enumerate().any(on_line) || arc_ends.iter().any(|q| same(*p, *q))
        })
    };
    let mut alone = (0..lines.len()).filter(|i| !touches(*i)).map(|i| lines[i]);
    if let (Some(l), Some(m)) = (alone.next(), alone.next()) {
        if let Some(p) = crossing(l, m) {
            return Ok(Value::nums(p));
        }
    }
    let text = format!("Can't find cross in '{}', layer '{}'!", q.label, q.layer);
    ev.warn(&text, Some(&node.position));
    Ok(Value::Undef)
}
