//! From statements to the tree, and a whole run.

use crate::call_args::Call;
use crate::colored_body::{BodyRole, ColoredBody};
use crate::csg_node::{CsgNode, CsgRef};
use crate::debug_hooks::Vars;
use crate::dispatch::*;
use crate::eval_context::EvalContext;
use crate::eval_error::*;
use crate::evaluator::Evaluator;
use openscad_rs_parser::*;
use std::rc::Rc;
use std::time::Instant;

pub const MAX_CSG_TREE_DEPTH: usize = 5000;

impl Evaluator {
    /// Puts a finished node on the tree. Its place in the script and among the calls is added here.
    pub(crate) fn add_tree_node(
        &mut self,
        mut n: CsgNode,
        kind: &'static str,
        node: &NodeRef,
        rands_before: u64,
    ) -> EvalResult<CsgRef> {
        n.kind = kind;
        n.node = Some(node.clone());
        n.warn_entry = self.current_warn_entry();
        n.call_chain = self.intern_call_chain();
        n.uncacheable = self.rands_calls != rands_before || n.children.iter().any(|c| c.uncacheable);
        n.tree_depth = 1 + n.children.iter().map(|c| c.tree_depth).max().unwrap_or(0);
        if n.tree_depth > MAX_CSG_TREE_DEPTH {
            return Err(self.error("Recursion too deep while building geometry", node));
        }
        let n = Rc::new(n);
        self.tree_top().push(n.clone());
        Ok(n)
    }
    /// The nodes that the running block has made so far.
    pub fn tree_top(&mut self) -> &mut Vec<CsgRef> {
        self.tree_stack.last_mut().expect("a block is running")
    }
    pub fn tree_top_len(&self) -> usize {
        self.tree_stack.last().map_or(0, Vec::len)
    }
    pub(crate) fn warn_unknown_module(&mut self, name: &str, node: &NodeRef) {
        let pos = Some(&node.position);
        let mut text = format!("WARNING: Ignoring unknown module '{name}'{}", loc_suffix(pos));
        for line in trace_lines(pos, &self.call_stack, "") {
            text = text + "\n" + &line;
        }
        self.echo_line(&text);
    }
    pub(crate) fn warn_unexpected_builtin_args(&mut self, node: &NodeRef) {
        let Some(call) = Call::try_new(node) else { return };
        if let Some(declared) = builtin_param_names(&self.call_name(&call)) {
            let order = builtin_positional_params(&call.name.name);
            self.warn_unexpected_args(declared, &call.arguments, order);
        }
    }

    pub(crate) fn call_builtin_module(
        &mut self,
        f: ResolveFn,
        name: &str,
        call: &Call,
        ctx: &EvalContext,
    ) -> EvalResult<()> {
        let node = call.node();
        let rands_before = self.rands_calls;
        let profiled = name == "profile_time";
        self.tree_stack.push(vec![]);
        self.warn_unexpected_builtin_args(node);
        let start = Instant::now();
        let params = f(self, call, ctx);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let children = self.tree_stack.pop().unwrap_or_default();
        let params = params?;
        if name == "children" {
            return self.splice_module_children(children, rands_before, node);
        }
        let kind = builtin_kind(name).expect("a builtin module");
        let mut n = CsgNode::new(params, children);
        n.profile_script_ms = profiled.then_some(elapsed);
        let n = self.add_tree_node(n, kind, node, rands_before)?;
        if profiled {
            self.profile_node_count += 1;
            if self.generate_off {
                self.report_profile(&n, None, false);
            }
        }
        Ok(())
    }
    /// What a module made goes in the place of its call: several nodes as one group.
    pub(crate) fn splice_module_children(
        &mut self,
        mut children: Vec<CsgRef>,
        rands_before: u64,
        call: &NodeRef,
    ) -> EvalResult<()> {
        if self.rands_calls != rands_before {
            for c in children.iter_mut().filter_map(Rc::get_mut) {
                c.uncacheable = true;
            }
        }
        if children.len() < 2 {
            self.tree_top().append(&mut children);
            return Ok(());
        }
        let rands_now = self.rands_calls;
        let mut n = CsgNode::new(Default::default(), children);
        n.is_group = true;
        self.add_tree_node(n, "union", call, rands_now).map(drop)
    }

    /// Runs the statements; the result is the tree, with no geometry in it yet.
    pub fn resolve_tree(&mut self, nodes: &[NodeRef], ctx: &EvalContext) -> EvalResult<Vec<CsgRef>> {
        self.scopes = Some(ctx.scopes.clone());
        self.id_to_node.clear();
        self.id_to_color.clear();
        self.cache_producer.clear();
        self.mint_log.clear();
        self.id_to_minter.clear();
        self.preorder_nodes.clear();
        self.tree_stack = vec![vec![]];
        self.root_ctx = Some(ctx.clone());
        self.last_ctx = self.hooked().then(|| ctx.clone());
        self.forget_files();
        self.generated_node_count = 0;
        self.clear_pass_caches();
        self.in_resolve_pass = true;
        let r = self.eval_children(nodes, ctx);
        self.in_resolve_pass = false;
        // After an error the tree stays, so what there is of it can still be shown.
        r?;
        Ok(self.tree_stack.pop().unwrap_or_default())
    }

    /// A whole run. `viewport`: $-variables to set first. Without `generate` there is only the tree.
    pub fn evaluate(
        &mut self,
        nodes: &[NodeRef],
        ctx: &EvalContext,
        viewport: &Vars,
        generate: bool,
    ) -> EvalResult<Vec<ColoredBody>> {
        self.generate_off = !generate;
        let r = self.evaluate_inner(nodes, ctx, viewport, generate);
        self.generate_off = false;
        r
    }
    fn evaluate_inner(
        &mut self,
        nodes: &[NodeRef],
        ctx: &EvalContext,
        viewport: &Vars,
        generate: bool,
    ) -> EvalResult<Vec<ColoredBody>> {
        for (k, v) in viewport {
            ctx.dyn_.set(k, v.clone());
        }
        self.profile_result = None;
        self.coverage_result = None;
        self.recorder.clear();
        self.profile_node_count = 0;
        if let Some(p) = &mut self.profiler {
            p.begin();
        }
        let start = Instant::now();
        let mut tree = self.resolve_tree(nodes, ctx)?;
        self.reroot_at_show_only(&mut tree);
        crate::builtins::export_as::check_export_names(self, &tree);
        let resolved = Instant::now();
        let mut result = if generate { self.generate_tree(&tree)? } else { vec![] };
        let done = Instant::now();
        self.csg_tree = tree;
        if let Some(p) = &mut self.profiler {
            self.profile_result =
                Some(p.result((resolved - start).as_secs_f64(), (done - resolved).as_secs_f64()));
        }
        if self.coverage {
            let (mut roots, mut extra) = (nodes.to_vec(), vec![]);
            for f in self.used_files.iter().chain(&self.libraries) {
                extra.extend(f.assignments.iter().cloned());
                roots.extend(f.declarations.iter().cloned());
            }
            self.coverage_result = Some(crate::coverage::build_coverage_result(&roots, &extra, &self.recorder));
        }
        if result.iter().any(|b| b.role == BodyRole::ShowOnly) {
            result.retain(|b| b.role != BodyRole::Normal);
        }
        Ok(result)
    }
    /// `!` makes its operand the whole tree.
    fn reroot_at_show_only(&mut self, tree: &mut Vec<CsgRef>) {
        let mut found: Vec<CsgRef> = vec![];
        let mut stack: Vec<&CsgRef> = tree.iter().rev().collect();
        while let Some(n) = stack.pop() {
            if n.kind == "show_only" {
                found.push(n.clone());
            }
            stack.extend(n.children.iter().rev());
        }
        if let Some(second) = found.get(1).and_then(|n| n.node.clone()) {
            self.warn("More than one Root Modifier (!)", Some(&second.position));
        }
        if let Some(first) = found.into_iter().next() {
            *tree = vec![first];
        }
    }
}
