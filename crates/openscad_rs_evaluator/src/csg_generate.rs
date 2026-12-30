//! From the tree to geometry.

use crate::call_args::param;
use crate::colored_body::*;
use crate::csg_node::{CsgNode, CsgRef};
use crate::dispatch::generate_fn;
use crate::eval_error::EvalResult;
use crate::evaluator::{flatten_bodies, Evaluator};
use crate::export_csg::keeps_bodies_for_csg;
use crate::geom::*;
use crate::manifold_cache::{cache_key, CachedSubtree};
use crate::value::Value;
use openscad_rs_parser::{always_some, NodeRef};
use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

pub fn reserve_id() -> u32 {
    manifold_rust::manifold::Manifold::reserve_ids(1)
}

/// Which dimension the children of a node must have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DimRule {
    /// That of the first child that has any.
    Group,
    Only2D,
    Only3D,
    None,
}

/// A node whose children are being generated.
struct Frame {
    node: CsgRef,
    start: Instant,
    key: Option<Rc<str>>,
    saved_inside_hull: bool,
    saved_capture: Option<Vec<String>>,
    mint_start: usize,
    next_child: usize,
}

fn is_profile(n: &CsgNode) -> bool {
    n.kind == "profile_time"
}
/// Nodes that leave a 2D shape where it is shown, out of its plane.
fn carries_section_xform(kind: &str) -> bool {
    matches!(
        kind,
        "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" | "color" | "highlight" | "background"
            | "show_only" | "children"
    )
}

fn dimension(b: &ColoredBody) -> u8 {
    if b.body.is_some() { 3 } else { 2 * b.section.is_some() as u8 }
}
fn is_empty(b: &mut ColoredBody) -> bool {
    if b.body.is_some() { b.body_is_empty() } else { b.section.as_ref().is_none_or(Section::is_empty) }
}
fn any_dimension(b: &ColoredBody) -> bool {
    b.is_modifier_ghost() || dimension(b) == 0
}

/// Gives the parts of a union new mesh ids.
fn remap_parts(parts: &[ColoredBody], remap: &FxHashMap<u32, u32>) -> Arc<Vec<ColoredBody>> {
    let one = |part: &ColoredBody| {
        let mut part = part.clone();
        part.merged_from = part.merged_from.map(|m| remap_parts(&m, remap));
        if let Some(body) = part.body.as_mut().filter(|b| !b.is_empty()) {
            let mut mesh = body.get_mesh_gl64(-1);
            for id in &mut mesh.run_original_id {
                *id = *remap.get(id).unwrap_or(id);
            }
            *body = Solid::from_mesh64(&mesh);
        }
        part
    };
    Arc::new(parts.iter().map(one).collect())
}

impl Evaluator {
    fn node_cache_key(&self, n: &CsgRef) -> EvalResult<Option<Rc<str>>> {
        if self.cache.is_none() || n.uncacheable {
            return Ok(None);
        }
        let key = cache_key(n)?;
        Ok((!key.has_closure).then(|| {
            if self.keep_minuend_color { format!("{};keepMinuendColor", key.text).into() } else { key.text.clone() }
        }))
    }
    /// What is under a node that came from the cache stays in it, and the bodies that a .csg export
    /// asks for are put back.
    fn touch_cached_descendants(&mut self, n: &CsgRef) -> EvalResult<()> {
        let cache = self.cache.clone().expect("a hit has a cache");
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            for c in &n.children {
                // What keeps a node out of the cache keeps those above it out too.
                if let Some(key) = always_some(self.node_cache_key(c)?) {
                    cache.touch(&key);
                    if c.kind == "offset" || keeps_bodies_for_csg(c) {
                        c.bodies.replace(cache.get(&key).map(|hit| hit.bodies).unwrap_or_default());
                        // For an offset() the answer depends on the bodies.
                        if !keeps_bodies_for_csg(c) {
                            c.bodies.take();
                        }
                    }
                }
                stack.push(c);
            }
        }
        Ok(())
    }

    pub(crate) fn generate_nodes(&mut self, tree: &[CsgRef]) -> EvalResult<()> {
        // A debugger that pauses during this asks for the partial tree, which is empty then.
        if self.cache.is_some() && !tree.is_empty() {
            self.preorder_nodes.clear();
            let mut stack: Vec<&CsgRef> = tree.iter().rev().collect();
            while let Some(n) = stack.pop() {
                n.preorder.set(Some(self.preorder_nodes.len() as u32));
                self.preorder_nodes.push(n.clone());
                stack.extend(n.children.iter().rev());
            }
        }
        let saved_hull = self.inside_hull;
        let r = tree.iter().try_for_each(|top| self.generate_node(top));
        self.inside_hull = saved_hull;
        self.warn_capture = None; // An error leaves it.
        r
    }
    fn generate_node(&mut self, top: &CsgRef) -> EvalResult<()> {
        let mut stack = vec![];
        self.begin_node(top, &mut stack)?;
        while let Some(f) = stack.last_mut() {
            if let Some(child) = f.node.children.get(f.next_child).cloned() {
                f.next_child += 1;
                self.begin_node(&child, &mut stack)?;
            } else {
                let f = stack.pop().unwrap();
                self.finish_node(f)?;
            }
        }
        Ok(())
    }
    fn begin_node(&mut self, n: &CsgRef, stack: &mut Vec<Frame>) -> EvalResult<()> {
        self.check_cancel()?;
        let start = Instant::now();
        let key = self.node_cache_key(n)?;
        if let Some((key, hit)) = key.as_ref().and_then(|k| Some((k, self.cache.as_ref()?.get(k)?))) {
            self.touch_cached_descendants(n)?;
            for w in hit.warnings {
                self.emit_warning(w);
            }
            if self.profile_node_count > 0 {
                self.report_cached_profiles(n);
            }
            let mut bodies = hit.bodies;
            // Measuring is without a cache, and the tree is made of nodes of the script.
            if let Some(node) = always_some(n.node.as_ref()) {
                let producer = self.cache_producer.get(key).cloned();
                self.restamp_cached_ids(&mut bodies, n, node, producer.as_ref(), &hit.attribution);
            }
            n.bodies.replace(bodies);
            if is_profile(n) {
                self.report_profile(n, Some(start.elapsed().as_secs_f64() * 1000.0), true);
            }
            return Ok(());
        }
        let saved_inside_hull = self.inside_hull;
        self.inside_hull |= n.kind == "hull";
        let saved_capture = if key.is_some() { self.warn_capture.replace(vec![]) } else { None };
        let mint_start = self.mint_log.len();
        stack.push(Frame { node: n.clone(), start, key, saved_inside_hull, saved_capture, mint_start, next_child: 0 });
        Ok(())
    }
    /// All children have their geometry: now the node's own.
    fn finish_node(&mut self, f: Frame) -> EvalResult<()> {
        let n = &f.node;
        self.inside_hull = f.saved_inside_hull;
        self.apply_dimension_rules(n);
        self.generated_node_count += 1;
        let generate = generate_fn(n.kind).filter(|_| !n.is_group);
        let bodies = if let (Some(generate), Some(node)) = (generate, &n.node) {
            let saved_entry = std::mem::replace(&mut self.generate_warn_entry, n.warn_entry.clone());
            let saved_chain = std::mem::replace(&mut self.generate_call_chain, n.call_chain);
            let saved_node = self.generating_node.replace(n.clone());
            if !carries_section_xform(n.kind) {
                for b in n.children.iter().flat_map(|c| c.bodies.borrow_mut().iter_mut().map(project_section_xform).collect::<Vec<_>>()) {
                    if !b {
                        self.warn(ZERO_SCALE_2D_WARNING, None);
                    }
                }
            }
            take_range_error();
            let mut bodies = generate(self, &n.params, &n.children, node)?;
            if take_range_error() {
                let text = format!("{}(): {RANGE_ERROR} -- coordinates too large for 2D geometry; skipped", n.kind);
                self.warn(&text, Some(&node.position));
                bodies.clear();
            }
            if !self.measuring() {
                self.tag_sections(&mut bodies, node, n.call_chain);
            }
            self.generate_warn_entry = saved_entry;
            self.generate_call_chain = saved_chain;
            self.generating_node = saved_node;
            bodies
        } else {
            flatten_bodies(&n.children)
        };
        n.bodies.replace(bodies);
        if let (Some(key), Some(cache)) = (&f.key, self.cache.clone()) {
            let warnings = std::mem::replace(&mut self.warn_capture, f.saved_capture).unwrap_or_default();
            if let Some(outer) = &mut self.warn_capture {
                outer.extend(warnings.iter().cloned());
            }
            let place = |(id, minter): &(u32, CsgRef)| {
                Some((*id, minter.preorder.get()?.checked_sub(n.preorder.get()?)?))
            };
            let attribution = self.mint_log[f.mint_start..].iter().filter_map(place).collect();
            let bodies = n.bodies.borrow().clone();
            cache.put(key, CachedSubtree { bodies, warnings, attribution });
            if let Some(node) = always_some(n.node.as_ref()) {
                self.cache_producer.insert(key.clone(), node.clone());
            }
        }
        for c in n.children.iter().filter(|c| !keeps_bodies_for_csg(c)) {
            c.bodies.take();
        }
        if is_profile(n) {
            self.report_profile(n, Some(f.start.elapsed().as_secs_f64() * 1000.0), false);
        }
        Ok(())
    }

    fn apply_dimension_rules(&mut self, n: &CsgNode) {
        let (rule, keep_mixed) = match n.kind {
            "linear_extrude" | "rotate_extrude" => (DimRule::Only2D, false),
            "projection" => (DimRule::Only3D, false),
            "roof" => (DimRule::None, false),
            "union" | "color" | "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" => {
                (DimRule::Group, true)
            }
            _ => (DimRule::Group, false),
        };
        self.apply_dimension_rule(&n.children, rule, keep_mixed);
    }
    /// Drops the children of the wrong dimension, with warnings. `keep_mixed`: only looks.
    pub(crate) fn apply_dimension_rule(&mut self, children: &[CsgRef], rule: DimRule, keep_mixed: bool) {
        let mut target = match rule {
            DimRule::None => return,
            DimRule::Group => 0,
            DimRule::Only2D => 2,
            DimRule::Only3D => 3,
        };
        let pos = |n: &CsgRef| n.node.clone();
        if rule == DimRule::Group && !keep_mixed {
            let mut dim = 0;
            let mixed = children.iter().find(|c| {
                c.bodies.borrow_mut().iter_mut().filter(|b| !any_dimension(b)).any(|b| {
                    if dim == 0 {
                        dim = dimension(b);
                    }
                    dimension(b) != dim && !is_empty(b)
                })
            });
            if let Some(n) = mixed {
                self.warn("Mixing 2D and 3D objects is not supported", pos(n).as_ref().map(|n| &n.position));
            }
        }
        for c in children {
            let mut dropped = vec![];
            c.bodies.borrow_mut().retain_mut(|b| {
                if any_dimension(b) {
                    return true;
                }
                is_empty(b); // Kept with the body: it is asked for again.
                let dim = dimension(b);
                if target == 0 {
                    target = dim;
                }
                let keep = dim == target || keep_mixed;
                if !keep {
                    dropped.push(dim);
                }
                keep
            });
            for dim in dropped {
                let text = format!("Ignoring {dim}D child object for {target}D operation");
                self.warn(&text, pos(c).as_ref().map(|n| &n.position));
            }
        }
    }

    pub fn generate_tree(&mut self, tree: &[CsgRef]) -> EvalResult<Vec<ColoredBody>> {
        if let Some(cache) = &self.cache {
            cache.begin_render();
        }
        self.generate_nodes(tree)?;
        self.apply_dimension_rule(tree, DimRule::Group, true);
        Ok(flatten_bodies(tree))
    }
    /// What there is of the tree of a run that failed.
    pub fn generate_partial_tree(&mut self) -> EvalResult<Vec<ColoredBody>> {
        let tree: Vec<CsgRef> = self.tree_stack.iter().flatten().cloned().collect();
        self.generate_nodes(&tree)?;
        Ok(flatten_bodies(&tree))
    }

    // --- mesh ids ---

    /// Each use of cached geometry gets ids of its own, so that a picked triangle leads to this use.
    fn restamp_cached_ids(
        &mut self,
        bodies: &mut [ColoredBody],
        hit: &CsgRef,
        node: &NodeRef,
        producer: Option<&NodeRef>,
        attribution: &[(u32, u32)],
    ) {
        let places: FxHashMap<u32, u32> = attribution.iter().copied().collect();
        let stamp = |ev: &mut Evaluator, old: u32, fresh: u32| {
            let place = hit.preorder.get().zip(places.get(&old)).map(|(at, rel)| (at + rel) as usize);
            let target = place.and_then(|p| ev.preorder_nodes.get(p)).filter(|t| t.node.is_some()).cloned();
            let known = || ev.id_to_node.get(&old).filter(|n| !producer.is_some_and(|p| Arc::ptr_eq(p, n)));
            let of = match &target {
                Some(t) => t.node.clone().unwrap(),
                None => known().unwrap_or(node).clone(),
            };
            let minter = target.as_ref().unwrap_or(hit);
            ev.id_to_node.insert(fresh, of);
            ev.id_to_call_chain.insert(fresh, minter.call_chain);
            ev.note_minted(fresh, Some(minter));
        };
        for cb in bodies {
            if let Some(old) = cb.section_id {
                let fresh = reserve_id();
                stamp(self, old, fresh);
                self.id_to_color.insert(fresh, cb.color);
                cb.section_id = Some(fresh);
            }
            let Some(body) = cb.body.as_ref().filter(|b| !b.is_empty()) else { continue };
            let mut mesh = body.get_mesh_gl64(-1);
            // Its ids are of an earlier render: they are free here.
            let reuse = !mesh.run_original_id.iter().any(|id| self.id_to_node.contains_key(id));
            let mut remap = FxHashMap::default();
            let mut run_color = FxHashMap::default();
            for run in 0..mesh.run_original_id.len() {
                let id = mesh.run_original_id[run];
                let fresh = *remap.entry(id).or_insert_with(|| {
                    let fresh = if reuse { id } else { reserve_id() };
                    stamp(self, id, fresh);
                    let tri = || mesh.run_index.get(run + 1).map(|_| mesh.run_index[run] as usize / 3);
                    let own = cb.tri_colors.as_ref().and_then(|c| c.get(tri()?)).copied();
                    let color = self.id_to_color.get(&id).copied().unwrap_or(own.or(cb.color));
                    self.id_to_color.insert(fresh, color);
                    if let Some(own) = own {
                        run_color.insert(fresh, own);
                    }
                    fresh
                });
                mesh.run_original_id[run] = fresh;
            }
            if reuse {
                continue;
            }
            let body = Solid::from_mesh64(&mesh);
            cb.merged_from = cb.merged_from.take().map(|m| remap_parts(&m, &remap));
            if let Some(colors) = &mut cb.tri_colors {
                // The triangles may come out in another order.
                let mesh = body.get_mesh_gl(-1);
                *colors = vec![cb.color.unwrap_or(THEME_BODY_COLOR); mesh.num_tri()];
                for (id, run) in mesh.run_original_id.iter().zip(mesh.run_index.windows(2)) {
                    if let Some(c) = run_color.get(id) {
                        let end = (run[1] as usize / 3).min(colors.len());
                        colors[(run[0] as usize / 3).min(end)..end].fill(*c);
                    }
                }
            }
            cb.body = Some(body);
        }
    }
    /// The colour that the triangles of `b` have from now on.
    pub(crate) fn record_run_colors(&mut self, b: &mut ColoredBody, rgba: Option<Rgba>) {
        if let Some(id) = b.section_id {
            self.id_to_color.insert(id, rgba);
        }
        if b.body.is_none() || b.body_is_empty() {
            return;
        }
        for id in run_ids(b.body.as_ref().unwrap()) {
            self.id_to_color.insert(id, rgba);
        }
    }
    pub(crate) fn note_minted(&mut self, id: u32, minter: Option<&CsgRef>) {
        if let Some(minter) = minter.filter(|_| self.cache.is_some()) {
            self.mint_log.push((id, minter.clone()));
            self.id_to_minter.insert(id, minter.clone());
        }
    }
    /// The geometry with this mesh id comes from `node`.
    fn tag_id(&mut self, id: u32, node: &NodeRef, color: Option<Rgba>, chain: Option<u32>) {
        self.id_to_node.insert(id, node.clone());
        self.id_to_color.insert(id, color);
        self.id_to_call_chain.insert(id, chain);
        let minter = self.generating_node.clone();
        self.note_minted(id, minter.as_ref());
    }
    fn tag_sections(&mut self, bodies: &mut [ColoredBody], node: &NodeRef, chain: Option<u32>) {
        for cb in bodies {
            if cb.section.is_some() && cb.section_id.is_none() {
                let id = reserve_id();
                self.tag_id(id, node, cb.color, chain);
                cb.section_id = Some(id);
            }
        }
    }
    /// A new solid made by `node`.
    pub fn tag_generated(&mut self, body: Solid, node: &NodeRef, color: &Value) -> ColoredBody {
        let color = value_to_color(color);
        if !self.measuring() {
            for id in body.get_mesh_gl(-1).run_original_id {
                self.tag_id(id, node, color, self.generate_call_chain);
            }
        }
        ColoredBody { color, ..ColoredBody::solid(body) }
    }
    /// A new mesh that is no closed solid.
    pub fn tag_display_only(&mut self, mut mesh: MeshGL, node: &NodeRef, color: &Value) -> ColoredBody {
        let color = value_to_color(color);
        let id = reserve_id();
        mesh.run_original_id = vec![id];
        mesh.run_index = vec![0, mesh.tri_verts.len() as u32];
        if !self.measuring() {
            self.tag_id(id, node, color, self.generate_call_chain);
        }
        ColoredBody { color, raw_mesh: Some(Arc::new(mesh)), ..ColoredBody::solid(Solid::default()) }
    }

    // --- profile_time() ---

    /// `geometry_ms`: `None` when no geometry was asked for.
    pub(crate) fn report_profile(&self, n: &CsgNode, geometry_ms: Option<f64>, cached: bool) {
        let Some(node) = always_some(n.node.as_ref()) else { return };
        let label = profile_label(param(&n.params, "label"), node);
        let script_ms = n.profile_script_ms.unwrap_or(0.0);
        let script = format_ms(script_ms);
        self.echo_line(&match geometry_ms {
            None => format!("PROFILE: {label}: script {script} (no geometry built)"),
            Some(_) if cached => format!("PROFILE: {label}: {script} (script {script}, geometry cached)"),
            Some(ms) => {
                let (all, geometry) = (format_ms(script_ms + ms), format_ms(ms));
                format!("PROFILE: {label}: {all} (script {script}, geometry {geometry})")
            }
        });
    }
    fn report_cached_profiles(&self, n: &CsgRef) {
        let mut stack: Vec<&CsgRef> = n.children.iter().rev().collect();
        while let Some(c) = stack.pop() {
            if is_profile(c) {
                self.report_profile(c, Some(0.0), true);
            }
            stack.extend(c.children.iter().rev());
        }
    }
}

/// The mesh ids that a solid is made of.
pub(crate) fn run_ids(body: &Solid) -> Vec<u32> {
    match u32::try_from(body.original_id()) {
        Ok(id) => vec![id],
        Err(_) => body.get_mesh_gl(-1).run_original_id,
    }
}

pub fn format_ms(ms: f64) -> String {
    if ms < 1.0 { format!("{:.1} \u{b5}s", ms * 1000.0) } else { format!("{ms:.2} ms") }
}
/// What a profile_time() calls itself: its label, or its place.
pub fn profile_label(label: &Value, node: &NodeRef) -> String {
    match label {
        Value::Str(s) => s.to_string(),
        Value::Undef => {
            let pos = &node.position;
            let file = pos.origin.rsplit(['/', '\\']).next().filter(|f| !f.is_empty());
            let line = format!("line {}", pos.line);
            file.map_or(line.clone(), |f| format!("{line} of {f}"))
        }
        v => crate::value::fmt_value(v),
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::eval_context::EvalContext;
    use crate::evaluator::EvalOptions;
    use openscad_rs_parser::{build_scopes, get_ast_from_string};

    fn with_cache() -> Evaluator {
        Evaluator::new(EvalOptions { cache: Some(Arc::default()), ..Default::default() })
    }
    fn cube() -> Solid {
        manifold_rust::manifold::Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false).as_original().into()
    }

    #[test]
    fn BcovGenerate__AReusedBodysFacesFallToTheLineThatReusedIt() {
        // Without an attribution: the shape's own line, unless that is the one
        // whose body was cached, or unknown, which are the reusing node's to claim.
        let ast = get_ast_from_string("cube(1);\nsphere(1);\ncylinder(1);\n", false, "<string>").unwrap();
        let mut ev = with_cache();
        let tree = ev.resolve_tree(&ast, &EvalContext::make_root(&build_scopes(&ast))).unwrap();
        ev.generate_tree(&tree).unwrap();
        let (producer, inner, reuser) = (&ast[0], &ast[1], &ast[2]);
        let mut hit = CsgNode::default();
        hit.node = Some(reuser.clone());
        let hit = Rc::new(hit);
        let mut restamped = |at: &CsgRef, was: Option<&NodeRef>, place: Option<u32>| {
            // Two copies of one original, so one id on two runs.
            let cube = cube();
            let id = cube.original_id() as u32;
            if let Some(was) = was {
                ev.id_to_node.insert(id, was.clone());
            }
            let away = cube.transform(&Mat3x4 { w: Vec3::new(5.0, 0.0, 0.0), ..NO_TURN });
            let mut bodies = [ColoredBody::solid(cube.plus(&away))];
            let attribution: Vec<_> = place.map(|p| (id, p)).into_iter().collect();
            ev.restamp_cached_ids(&mut bodies, at, at.node.as_ref().unwrap(), Some(producer), &attribution);
            let body = bodies[0].body.as_ref().unwrap();
            let ids = body.get_mesh_gl(-1).run_original_id;
            assert_eq!(ids.len(), 2);
            assert_eq!(ids[0], ids[1]);
            assert!((body.volume() - 2.0).abs() < 1e-9);
            ev.id_to_node[&ids[0]].clone()
        };
        let mut expect = |at: &CsgRef, was: Option<&NodeRef>, place: Option<u32>, want: &NodeRef| {
            assert!(Arc::ptr_eq(&restamped(at, was, place), want), "{place:?}");
        };
        expect(&hit, Some(inner), None, inner);
        expect(&hit, Some(producer), None, reuser);
        expect(&hit, None, None, reuser);
        // In a numbered tree an attribution names a node by its place after the
        // hit's; one past the end of the tree names none.
        let first = &tree[0];
        assert_eq!(first.preorder.get(), Some(0));
        expect(first, Some(inner), Some(2), tree[2].node.as_ref().unwrap());
        expect(first, Some(inner), Some(1000), inner);
        expect(first, Some(inner), None, inner);
    }

    #[test]
    fn BcovGenerate__AShapeMadeOutsideAnyNodeHasNoMinter() {
        let ast = get_ast_from_string("cube(1);", false, "<string>").unwrap();
        let mut ev = with_cache();
        let made = ev.tag_generated(cube(), &ast[0], &Value::Undef);
        let id = made.body.unwrap().original_id() as u32;
        assert!(Arc::ptr_eq(&ev.id_to_node[&id], &ast[0]));
        assert!(ev.id_to_minter.is_empty());
        let node = CsgRef::default();
        ev.note_minted(id, Some(&node));
        assert!(Rc::ptr_eq(&ev.id_to_minter[&id], &node));
    }
}
