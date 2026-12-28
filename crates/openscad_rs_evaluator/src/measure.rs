//! render() and render_module() in an expression: geometry measured, as an object.

use crate::builtins::booleans::split_by_role;
use crate::builtins::control::combine_bodies;
use crate::call_args::*;
use crate::colored_body::Rgba;
use crate::csg_generate::DimRule;
use crate::csg_node::CsgRef;
use crate::eval_context::EvalContext;
use crate::eval_error::EvalResult;
use crate::evaluator::{flatten_bodies, Evaluator};
use crate::geom::*;
use crate::mesh_check::check_mesh;
use crate::value::Value;
use crate::welded_union::union_welded;
use openscad_rs_parser::*;
use rustc_hash::FxHashMap;
use std::collections::HashMap;
use std::rc::Rc;

/// What the evaluator knows of where geometry came from.
#[derive(Default)]
struct Provenance {
    id_to_node: FxHashMap<u32, NodeRef>,
    id_to_color: FxHashMap<u32, Option<Rgba>>,
    id_to_call_chain: FxHashMap<u32, Option<u32>>,
    cache_producer: HashMap<Rc<str>, NodeRef>,
    mint_log: Vec<(u32, CsgRef)>,
    id_to_minter: FxHashMap<u32, CsgRef>,
    preorder_nodes: Vec<CsgRef>,
}

fn geom(items: Vec<(&str, Value)>) -> Value {
    let mut all = vec![("_type".into(), "geom".into())];
    all.extend(items.into_iter().map(|(k, v)| (k.into(), v)));
    Value::object(all)
}
fn empty() -> Value {
    let none = || Value::list(vec![]);
    geom(vec![
        ("vertices", none()),
        ("faces", none()),
        ("volume", 0.0.into()),
        ("area", 0.0.into()),
        ("genus", 0.0.into()),
        ("boundingbox", Value::Undef),
        ("dim", 0.0.into()),
        ("vnf", Value::list(vec![none(), none()])),
    ])
}

/// Vertices, those in one place made one unless that breaks the solid, and faces turned the way
/// polyhedron() takes them.
fn verts_and_faces(positions: Vec<[f64; 3]>, tris: &[usize]) -> (Value, Value) {
    let mut seen: HashMap<[u64; 3], usize> = HashMap::new();
    let mut welded: Vec<[f64; 3]> = vec![];
    let remap: Vec<usize> = positions
        .iter()
        .map(|p| {
            // -0 is 0
            *seen.entry(p.map(|c| (c + 0.0).to_bits())).or_insert_with(|| {
                welded.push(*p);
                welded.len() - 1
            })
        })
        .collect();
    let weld = welded.len() != positions.len() && {
        let probe = MeshGL64 {
            num_prop: 3,
            vert_properties: welded.iter().flatten().copied().collect(),
            tri_verts: tris.iter().map(|t| remap.get(*t).copied().unwrap_or(0) as u64).collect(),
            ..Default::default()
        };
        check_mesh(&probe).manifold()
    };
    let verts = if weld { &welded } else { &positions };
    let index = |v: usize| if weld { remap[v] as f64 } else { v as f64 };
    let faces = tris.chunks_exact(3).filter(|t| t.iter().all(|v| *v < positions.len()));
    (
        verts.iter().map(|v| Value::nums(*v)).collect::<Vec<_>>().into(),
        faces.map(|t| Value::nums([index(t[0]), index(t[2]), index(t[1])])).collect::<Vec<_>>().into(),
    )
}

impl Evaluator {
    /// render_module(module, args...): calls the module and measures what it makes.
    pub(crate) fn eval_render_module(
        &mut self,
        mut args: Vec<NamedValue>,
        ctx: &EvalContext,
        node: &NodeRef,
        scope: Option<ScopeId>,
    ) -> EvalResult<Value> {
        let pos = Some(&node.position);
        if !self.in_resolve_pass || self.tree_stack.is_empty() {
            self.warn("render_module(): geometry is only available during evaluation", pos);
            return Ok(Value::Undef);
        }
        let first = args.first().filter(|(name, _)| name.is_none()).map_or(Value::Undef, |(_, v)| v.clone());
        let module = first.as_closure().filter(|c| c.is_module());
        if first.as_str().is_none() && module.is_none() {
            self.warn("render_module(): the first argument must be a module or a module's name", pos);
            return Ok(Value::Undef);
        }
        let name = first.as_str().or(module.map(|m| &m.builtin_module)).cloned().unwrap_or_default();
        let decl = match module {
            Some(m) => m.module_decl.clone(),
            None => {
                let scopes = ctx.scopes.borrow();
                scope.or(ctx.scope).and_then(|s| scopes.lookup_module(s, &name)).cloned()
            }
        };
        let Some(decl) = decl.filter(|d| d.kind() == NodeKind::ModuleDeclaration) else {
            self.warn(&format!("render_module(): no user-defined module named '{name}'"), pos);
            return Ok(Value::Undef);
        };
        args.remove(0);
        let d = decl.as_::<ModuleDeclaration>();
        let bound = self.bind_values(&d.parameters, args, pos);
        let captured = module.and_then(|m| m.captured_let.clone());
        let shown = if d.name.name.is_empty() { "<module literal>".into() } else { d.name.name.clone() };
        let saved = std::mem::replace(&mut self.measuring, true);
        self.tree_stack.push(vec![]);
        let run = self
            .module_ctx(&decl, &[], ctx, bound, captured.as_ref())
            .and_then(|mut inner| self.run_user_module(&decl, &mut inner, node, &shown));
        let tree = self.tree_stack.pop().unwrap_or_default();
        // Asks once more: a warning during the measuring is a place where a host may cancel.
        let r = run.and_then(|()| self.measure_tree(&tree, node)).and_then(|v| self.check_cancel().map(|()| v));
        self.measuring = saved;
        r
    }

    fn swap_provenance(&mut self, p: &mut Provenance) {
        use std::mem::swap;
        swap(&mut self.id_to_node, &mut p.id_to_node);
        swap(&mut self.id_to_color, &mut p.id_to_color);
        swap(&mut self.id_to_call_chain, &mut p.id_to_call_chain);
        swap(&mut self.cache_producer, &mut p.cache_producer);
        swap(&mut self.mint_log, &mut p.mint_log);
        swap(&mut self.id_to_minter, &mut p.id_to_minter);
        swap(&mut self.preorder_nodes, &mut p.preorder_nodes);
    }
    pub(crate) fn measure_tree(&mut self, tree: &[CsgRef], node: &NodeRef) -> EvalResult<Value> {
        let pos = Some(&node.position);
        // What a cache keeps of this has to say what made each part, as if it were drawn. The tables
        // of the drawing itself must not.
        let mut own = Default::default();
        self.swap_provenance(&mut own);
        let run = self.generate_nodes(tree);
        self.swap_provenance(&mut own);
        run?;
        self.apply_dimension_rule(tree, DimRule::Group, false);
        let split = split_by_role(flatten_bodies(tree));
        if let (true, Some(raw)) =
            (split.foreground.is_empty(), split.display_only.first().and_then(|b| b.raw_mesh.clone()))
        {
            let positions: Vec<[f64; 3]> = (0..raw.num_vert()).map(|v| raw.get_vert_pos(v).map(f64::from)).collect();
            let mut bounds: Option<[[f64; 3]; 2]> = None;
            for p in &positions {
                let [lo, hi] = bounds.get_or_insert([*p, *p]);
                for k in 0..3 {
                    lo[k] = if p[k] < lo[k] { p[k] } else { lo[k] };
                    hi[k] = if p[k] > hi[k] { p[k] } else { hi[k] };
                }
            }
            let tris: Vec<usize> = raw.tri_verts.iter().map(|t| *t as usize).collect();
            let (verts, faces) = verts_and_faces(positions, &tris);
            self.warn("render(): result is not a closed solid; volume and genus are unavailable", pos);
            let bounds = bounds.map(|b| Value::list(b.map(Value::nums).to_vec()));
            return Ok(geom(vec![
                ("vertices", verts.clone()),
                ("faces", faces.clone()),
                ("volume", 0.0.into()),
                ("area", 0.0.into()),
                ("genus", Value::Undef),
                ("boundingbox", bounds.unwrap_or(Value::Undef)),
                ("dim", 3.0.into()),
                ("vnf", Value::list(vec![verts, faces])),
            ]));
        }
        let status = |b: &crate::colored_body::ColoredBody| b.body.as_ref().map_or(MeshError::NoError, |b| b.status());
        let (usable, broken): (Vec<_>, Vec<_>) =
            split.foreground.into_iter().partition(|b| status(b) == MeshError::NoError);
        if usable.is_empty() {
            if let Some(b) = broken.first() {
                self.warn(&format!("render(): {}; nothing to measure", error_name(status(b))), pos);
            }
            return Ok(empty());
        }
        let merged = combine_bodies(&usable);
        if let Some(s) = &merged.section {
            let (mut verts, mut paths, mut perimeter) = (vec![], vec![], 0.0);
            for c in s.polygons() {
                paths.push(Value::nums((verts.len()..verts.len() + c.len()).map(|i| i as f64)));
                for (i, p) in c.iter().enumerate() {
                    let next = c[(i + 1) % c.len()];
                    verts.push(Value::nums([p.x, p.y]));
                    perimeter += (next.x - p.x).hypot(next.y - p.y);
                }
            }
            let r = s.bounds();
            let bounds = Value::list(vec![Value::nums([r.min.x, r.min.y]), Value::nums([r.max.x, r.max.y])]);
            return Ok(geom(vec![
                ("vertices", verts.into()),
                ("paths", paths.into()),
                ("area", s.area().into()),
                ("perimeter", perimeter.into()),
                ("boundingbox", if s.is_empty() { Value::Undef } else { bounds }),
                ("dim", 2.0.into()),
            ]));
        }
        if merged.body.as_ref().is_none_or(|b| b.is_empty()) {
            return Ok(empty());
        }
        let solid = union_welded(usable.into_iter().filter_map(|b| b.body).collect());
        let mesh = solid.get_mesh_gl64(-1);
        let tris: Vec<usize> = mesh.tri_verts.iter().map(|t| *t as usize).collect();
        let (verts, faces) = verts_and_faces((0..mesh.num_vert()).map(|v| mesh.get_vert_pos(v)).collect(), &tris);
        let b = solid.bounding_box();
        let bounds = [b.min, b.max].map(|p| Value::nums([p.x, p.y, p.z]));
        Ok(geom(vec![
            ("vertices", verts.clone()),
            ("faces", faces.clone()),
            ("volume", solid.volume().into()),
            ("area", solid.surface_area().into()),
            ("genus", f64::from(solid.genus()).into()),
            ("boundingbox", Value::list(bounds.to_vec())),
            ("dim", 3.0.into()),
            ("vnf", Value::list(vec![verts, faces])),
        ]))
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::evaluator::EvalOptions;
    use openscad_rs_parser::{build_scopes, get_ast_from_string};
    use std::cell::RefCell;

    #[test]
    fn BcovRenderModule__WithNoLookupScopeItSearchesTheContexts() {
        let ast = get_ast_from_string("module m(s) cube(s);", false, "<string>").unwrap();
        let log = Rc::new(RefCell::new(vec![]));
        let said = log.clone();
        let echo = Rc::new(move |m: &str| said.borrow_mut().push(m.to_string()));
        let mut ev = Evaluator::new(EvalOptions { echo: Some(echo), ..Default::default() });
        let mut ctx = EvalContext::make_root(&build_scopes(&ast));
        // Geometry can only be measured while a script runs.
        ev.in_resolve_pass = true;
        ev.tree_stack.push(vec![]);
        let args = || vec![(None, Value::from("m")), (None, Value::Num(2.0))];
        let found = ev.eval_render_module(args(), &ctx, &ast[0], None).unwrap();
        ctx.scope = None;
        let lost = ev.eval_render_module(args(), &ctx, &ast[0], None).unwrap();
        let volume = found.as_object().expect("an object").find("volume").and_then(Value::as_num).unwrap();
        assert!((volume - 8.0).abs() < 1e-9);
        assert!(lost.is_undef());
        assert!(log.borrow().iter().any(|m| m.contains("no user-defined module named 'm'")), "{log:?}");
    }
}
