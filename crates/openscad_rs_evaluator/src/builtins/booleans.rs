//! union(), difference() and intersection(), of solids and of flat shapes.

use super::prelude::*;
use crate::csg_generate::{reserve_id, run_ids};
use crate::user_calls::is_declaration;
use clipper2_rust::{FillRule, JoinType};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// Bodies by what becomes of them in an operation.
#[derive(Default)]
pub struct RoleSplit {
    pub foreground: Vec<ColoredBody>,
    pub background: Vec<ColoredBody>,
    pub highlight: Vec<ColoredBody>,
    pub show_only: Vec<ColoredBody>,
    pub display_only: Vec<ColoredBody>,
}
pub fn split_by_role(bodies: Vec<ColoredBody>) -> RoleSplit {
    let mut r = RoleSplit::default();
    let mut ghosts = vec![];
    for b in bodies {
        match b.role {
            BodyRole::Background => r.background.push(b),
            BodyRole::HighlightGhost => ghosts.push(b),
            BodyRole::ShowOnly => r.show_only.push(b),
            _ if b.is_display_only() => r.display_only.push(b),
            role => {
                if role == BodyRole::Highlight {
                    r.highlight.push(ColoredBody { role: BodyRole::HighlightGhost, ..b.clone() });
                }
                r.foreground.push(b);
            }
        }
    }
    r.highlight.append(&mut ghosts);
    r
}

/// The flat shapes as one; `None` when there is none.
pub fn to_section(bodies: &[ColoredBody]) -> Option<Section> {
    let all: Vec<Section> = bodies.iter().filter(|b| !b.is_modifier_ghost()).filter_map(|b| b.section.clone()).collect();
    match &all[..] {
        [] => None,
        [one] => Some(one.clone()),
        _ => Some(close_hairlines(&Section::batch(&all))),
    }
}
/// Closes the gaps that rounding leaves between shapes that share an edge.
pub fn close_hairlines(s: &Section) -> Section {
    const HAIRLINE: f64 = 1e-6;
    const MITER_LIMIT: f64 = 1e6; // Sharp corners stay where they are.
    if s.num_contour() < 2 {
        return s.clone();
    }
    let grown = s.offset(HAIRLINE, JoinType::Miter, MITER_LIMIT, 0).offset(-HAIRLINE, JoinType::Miter, MITER_LIMIT, 0);
    // Growing and shrinking by so little leaves edges of almost no length, whose direction is
    // rounding noise: a later offset(delta=) drew some of them out into spikes that cut through the
    // model (BelfrySCAD#1280). So those go.
    Section::new(grown.polygons(), FillRule::Positive).simplify(HAIRLINE)
}

/// A statement that makes nothing still counts as an operand if it could have made something.
pub fn empty_statement_is_an_operand(stmt: &Node, if_taken: bool) -> bool {
    use NodeKind::*;
    match stmt.kind() {
        ModularCall | ModularFor | ModularIntersectionFor | ModularLet | ModularModifierShowOnly
        | ModularModifierHighlight | ModularIfElse => true,
        ModularIf => if_taken,
        _ => false,
    }
}

pub fn resolve_csg(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let op = ev.call_name(call);
    let (_, inner) = resolve_call_args(ev, call, ctx)?;
    let block = inner.child_ctx(CtxOverrides::default());
    let stmts = ev.expand_child_statements(&call.children, &block)?;
    let (assignments, rest): (NodeList, NodeList) = stmts.into_iter().partition(|c| c.kind() == NodeKind::Assignment);
    ev.eval_children(&assignments, &block)?;
    let (mut sizes, mut empties, mut backgrounds) = (vec![], vec![], vec![]);
    for stmt in rest.iter().filter(|c| !is_declaration(c)) {
        let before = ev.tree_top_len();
        ev.eval_children(std::slice::from_ref(stmt), &block)?;
        sizes.push(Value::Num((ev.tree_top_len() - before) as f64));
        empties.push(Value::Bool(empty_statement_is_an_operand(stmt, ev.last_if_taken)));
        backgrounds.push(Value::Bool(stmt.kind() == NodeKind::ModularModifierBackground));
    }
    Ok(CsgParams::from([
        ("op", Value::Str(op)),
        ("group_sizes", Value::list(sizes)),
        ("empty_is_a_group", Value::list(empties)),
        ("background_stmt", Value::list(backgrounds)),
    ]))
}

/// Gives every triangle the colour of the solid it comes from, when there are several colours.
fn attach_tri_colors(ev: &Evaluator, cb: &mut ColoredBody) {
    let Some(body) = always_some(cb.body.as_ref()) else { return }; // only solids are given
    let mesh = body.get_mesh_gl(-1);
    let count = mesh.num_tri();
    let color_of = |id: &u32| ev.id_to_color.get(id).copied().flatten();
    let per_run: Vec<Option<Rgba>> = mesh.run_original_id.iter().map(color_of).collect();
    if count == 0 || per_run.windows(2).all(|c| c[0] == c[1]) {
        return;
    }
    let mut colors = vec![THEME_BODY_COLOR; count];
    for (run, color) in mesh.run_index.windows(2).zip(&per_run) {
        let end = (run[1] as usize / 3).min(count);
        let start = (run[0] as usize / 3).min(end);
        colors[start..end].fill(color.unwrap_or(THEME_BODY_COLOR));
    }
    cb.tri_colors = Some(colors);
}

fn leaves(b: &ColoredBody, out: &mut Vec<ColoredBody>) {
    match &b.merged_from {
        Some(parts) => parts.iter().for_each(|p| leaves(p, out)),
        None => out.extend(b.body.is_some().then(|| b.clone())),
    }
}
/// A part of the first operand of a difference, cut by itself so that its cut faces take its own
/// colour.
struct KeepPart {
    part: ColoredBody,
    /// The mesh ids it had before it was cut.
    own: Vec<u32>,
}
fn finish_keep_minuend(ev: &mut Evaluator, parts: &[KeepPart]) -> Solid {
    let mut out = vec![];
    for KeepPart { part, own } in parts {
        let Some(body) = always_some(part.body.as_ref()) else { continue }; // leaves() takes solids alone
        let mut mesh = body.get_mesh_gl64(-1);
        let mut remap = FxHashMap::default();
        for id in mesh.run_original_id.iter_mut().filter(|id| !own.contains(id)) {
            let old = *id;
            *id = *remap.entry(old).or_insert_with(|| {
                let fresh = reserve_id();
                let node = ev.id_to_node.get(&old).cloned();
                ev.id_to_node.extend(node.map(|n| (fresh, n)));
                if let Some(m) = ev.id_to_minter.get(&old).cloned() {
                    ev.note_minted(fresh, Some(&m));
                }
                ev.id_to_color.insert(fresh, part.color);
                fresh
            });
        }
        out.push(Solid::from_mesh64(&mesh));
    }
    Solid::batch(OpType::Add, out)
}

/// What there is of one colour of a flat shape.
struct Part2d {
    color: Option<Rgba>,
    section: Section,
}
/// The flat shapes of one colour as one part, each colour where it first came.
fn parts_of(sections: Vec<(Option<Rgba>, Section)>) -> Vec<Part2d> {
    let mut groups: Vec<(Option<Rgba>, Vec<Section>)> = vec![];
    for (color, s) in sections {
        match groups.iter_mut().find(|g| g.0 == color) {
            Some(g) => g.1.push(s),
            None => groups.push((color, vec![s])),
        }
    }
    groups.into_iter().map(|(color, all)| Part2d { color, section: Section::batch(&all) }).collect()
}
/// All that the parts cover, whatever their colours.
fn covered_by(parts: &[Part2d]) -> Section {
    Section::batch(&parts.iter().map(|p| p.section.clone()).collect::<Vec<_>>())
}
/// Adds `pending`, flat operands of a union, to `res`. What comes later covers what is there.
fn add_pending(res: &mut Option<Vec<Part2d>>, pending: &mut Vec<(Option<Rgba>, Section)>) {
    if pending.is_empty() {
        return;
    }
    let added = parts_of(std::mem::take(pending));
    let covered = covered_by(&added);
    let res = res.get_or_insert_default();
    for p in res.iter_mut() {
        p.section = p.section.minus(&covered);
    }
    for new in added {
        match res.iter_mut().find(|p| p.color == new.color) {
            Some(p) => p.section = p.section.plus(&new.section),
            None => res.push(new),
        }
    }
    res.retain(|p| !p.section.is_empty());
}

pub fn generate_csg(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let op = match param(params, "op").as_str().map(|s| &**s) {
        Some("union") => OpType::Add,
        Some("difference") => OpType::Subtract,
        _ => OpType::Intersect,
    };
    let empty = List::default();
    let list = |name| param(params, name).as_list().unwrap_or(&empty);
    let flag = |name, i: usize| list(name).get(i).and_then(Value::as_bool).unwrap_or(false);

    let mut others = RoleSplit::default();
    let mut res3d: Option<ColoredBody> = None;
    let mut res2d: Option<Vec<Part2d>> = None;
    // Flat operands of a union that are not in `res2d` yet. Statements in a row that are all of one
    // colour go in together, in one pass: one by one, each went over all that was there already.
    let mut pending2d: Vec<(Option<Rgba>, Section)> = vec![];
    let mut first_color: Option<Option<Rgba>> = None;
    let mut mixed_colors = false;
    let own_colors = ev.keep_minuend_color && !ev.measuring();
    let keeping = op == OpType::Subtract && own_colors;
    let remember = op == OpType::Add && own_colors;
    let mut keep_parts: Vec<KeepPart> = vec![];
    let mut union_parts: Vec<ColoredBody> = vec![];

    let mut at = 0;
    for (stmt, size) in list("group_sizes").iter().enumerate() {
        let size = to_double_lenient(size) as usize;
        let end = (at + size).min(children.len());
        let mut split = split_by_role(flatten_bodies(&children[at.min(end)..end]));
        at += size;
        if size == 0 && !flag("empty_is_a_group", stmt) {
            continue;
        }
        others.background.append(&mut split.background);
        if flag("background_stmt", stmt) {
            continue;
        }
        others.highlight.append(&mut split.highlight);
        others.show_only.append(&mut split.show_only);
        others.display_only.append(&mut split.display_only);
        let mut solids = vec![];
        let mut sections = vec![];
        for mut b in split.foreground {
            if let Some(s) = &b.section {
                sections.push((b.color, s.clone()));
            }
            if b.body.is_some() && b.body_status() == MeshError::NoError {
                solids.push(b);
            }
        }
        for b in &solids {
            mixed_colors |= b.tri_colors.is_some() || *first_color.get_or_insert(b.color) != b.color;
        }
        if op == OpType::Subtract && res3d.is_some() && !ev.measuring() {
            for b in solids.iter_mut().filter(|b| b.color.is_none() && b.tri_colors.is_none()) {
                ev.record_run_colors(b, Some(THEME_CUT_COLOR));
                mixed_colors = true;
            }
        }
        if solids.is_empty() && sections.is_empty() {
            match op {
                OpType::Intersect => {
                    (res3d, res2d) = (None, None);
                    break;
                }
                OpType::Subtract if res3d.is_none() && res2d.is_none() => break,
                _ => continue,
            }
        }
        if let Some(first) = solids.first() {
            let group = Solid::batch(OpType::Add, solids.iter().filter_map(|b| b.body.clone()).collect());
            let empty = union_empty_of(&solids);
            if remember {
                solids.iter().for_each(|b| leaves(b, &mut union_parts));
            }
            match &mut res3d {
                None => {
                    if keeping {
                        let mut parts = vec![];
                        solids.iter().for_each(|b| leaves(b, &mut parts));
                        keep_parts.extend(parts.into_iter().map(|part| {
                            let own = run_ids(part.body.as_ref().unwrap());
                            KeepPart { part, own }
                        }));
                    }
                    res3d = Some(ColoredBody {
                        color: first.color,
                        known_status: Some(MeshError::NoError),
                        known_empty: empty,
                        ..ColoredBody::solid(group)
                    });
                }
                Some(r) if keeping => {
                    for p in &mut keep_parts {
                        p.part.body = p.part.body.take().map(|b| b.minus(&group));
                    }
                    r.known_empty = None;
                }
                Some(r) => {
                    let body = r.body.take().unwrap_or_default();
                    let (new, known) = match (op, r.known_empty, empty) {
                        (OpType::Add, Some(false), _) | (OpType::Add, _, Some(false)) => (body.plus(&group), Some(false)),
                        (OpType::Add, a, b) => (body.plus(&group), a.and(b)),
                        (OpType::Subtract, Some(true), _) => (body.minus(&group), Some(true)),
                        // To take nothing away changes nothing.
                        (OpType::Subtract, a, b) => (body.minus(&group), a.filter(|_| b == Some(true))),
                        (OpType::Intersect, a, b) => {
                            let none = a == Some(true) || b == Some(true);
                            (body.meet(&group), none.then_some(true))
                        }
                    };
                    (r.body, r.known_empty) = (Some(new), known);
                }
            }
        }
        if !sections.is_empty() && op == OpType::Add {
            let color = sections[0].0;
            if pending2d.iter().chain(&sections).any(|s| s.0 != color) {
                add_pending(&mut res2d, &mut pending2d);
            }
            pending2d.append(&mut sections);
        } else if !sections.is_empty() {
            let parts = parts_of(sections);
            let covered = covered_by(&parts);
            let res = match &mut res2d {
                None => res2d.insert(parts),
                Some(res) => {
                    for p in res.iter_mut() {
                        p.section = if op == OpType::Intersect { p.section.meet(&covered) } else { p.section.minus(&covered) };
                    }
                    res
                }
            };
            res.retain(|p| !p.section.is_empty());
        }
    }

    add_pending(&mut res2d, &mut pending2d);

    let mut result = vec![];
    if let Some(mut r) = res3d {
        if remember && union_parts.len() > 1 {
            r.merged_from = Some(Arc::new(union_parts));
        }
        if keeping {
            r.body = Some(finish_keep_minuend(ev, &keep_parts));
            r.known_empty = None;
            mixed_colors = true;
        }
        if mixed_colors {
            attach_tri_colors(ev, &mut r);
        }
        result.push(r);
    }
    for p in res2d.into_iter().flatten() {
        let section = if op == OpType::Add { close_hairlines(&p.section) } else { p.section };
        result.push(ColoredBody { color: p.color, ..ColoredBody::flat(section) });
    }
    result.append(&mut others.background);
    result.append(&mut others.highlight);
    result.append(&mut others.show_only);
    result.append(&mut others.display_only);
    Ok(result)
}
