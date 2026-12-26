//! What a debugger sees when a run pauses, and how long calls take.

use crate::call_args::Call;
use crate::debug_hooks::*;
use crate::eval_context::EvalContext;
use crate::eval_error::{EvalError, EvalResult};
use crate::evaluator::Evaluator;
use crate::profile::*;
use crate::user_calls::is_geometry_statement;
use crate::value::Value;
use crate::vm::VmFrame;
use openscad_rs_parser::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::time::Instant;

const MAX_PATH_NODES: usize = 200_000;

/// kind, name, file, line, column
type SiteKey = (&'static str, SharedString, String, i32, i32);

#[derive(Default)]
pub struct Profiler {
    sites: BTreeMap<SiteKey, CallSiteProfile>,
    /// The sites with a call running.
    active: BTreeSet<SiteKey>,
    /// Per running call, the time of the calls it made.
    child_time: Vec<f64>,
    paths: Vec<ProfilePathNode>,
    current: usize,
}
pub struct ProfileHandle {
    site: SiteKey,
    /// The same site is running further out, so its total has this time already.
    reentry: bool,
    start: Instant,
    path: usize,
    prev_path: usize,
}

impl Profiler {
    pub(crate) fn begin(&mut self) {
        self.sites.clear();
        self.active.clear();
        self.child_time.clear();
    }
    fn count_call(&mut self, key: &SiteKey, caller: &str, decl: &Position) {
        let site = self.sites.entry(key.clone()).or_insert_with(|| CallSiteProfile {
            kind: key.0.into(),
            name: key.1.to_string(),
            caller_name: caller.into(),
            call_origin: key.2.clone(),
            call_line: key.3,
            call_column: key.4,
            decl_origin: decl.origin.to_string(),
            decl_line: decl.line,
            ..Default::default()
        });
        site.call_count += 1;
    }
    fn path_node(&mut self, key: &SiteKey, decl: &Position) -> usize {
        if self.paths.is_empty() {
            self.paths.push(ProfilePathNode { name: "<toplevel>".into(), ..Default::default() });
            self.current = 0;
        }
        let parent = self.current;
        let is_key = |i: &usize| {
            let n = &self.paths[*i];
            n.kind == key.0
                && n.name == *key.1
                && n.call_line == key.3
                && n.call_column == key.4
                && n.call_origin == key.2
        };
        // A site that calls itself stays on its own node.
        if parent > 0 && is_key(&parent) {
            return parent;
        }
        if let Some(i) = self.paths[parent].children.iter().find(|i| is_key(i)) {
            return *i;
        }
        if self.paths.len() >= MAX_PATH_NODES {
            return parent;
        }
        let at = self.paths.len();
        self.paths.push(ProfilePathNode {
            parent: Some(parent),
            kind: key.0.into(),
            name: key.1.to_string(),
            call_origin: key.2.clone(),
            call_line: key.3,
            call_column: key.4,
            decl_origin: decl.origin.to_string(),
            decl_line: decl.line,
            ..Default::default()
        });
        self.paths[parent].children.push(at);
        at
    }
    pub(crate) fn result(&mut self, resolve_time: f64, generate_time: f64) -> ProfileResult {
        // A child comes after its parent.
        for i in (0..self.paths.len()).rev() {
            let children: f64 = self.paths[i].children.iter().map(|c| self.paths[*c].cumulative_time).sum();
            self.paths[i].cumulative_time = self.paths[i].self_time + children;
        }
        let call_sites: Vec<CallSiteProfile> = self.sites.values().cloned().collect();
        let own: f64 = call_sites.iter().map(|s| s.self_time).sum();
        ProfileResult {
            call_sites,
            paths: self.paths.clone(),
            resolve_time,
            generate_time,
            total_time: resolve_time + generate_time,
            unattributed_time: (resolve_time - own).max(0.0),
        }
    }
}

fn site_key(kind: &'static str, name: &SharedString, call: Option<&NodeRef>) -> SiteKey {
    let (origin, line, column) =
        call.map_or_else(Default::default, |n| (n.position.origin.to_string(), n.position.line, n.position.column));
    (kind, name.clone(), origin, line, column)
}

/// Runs `f` for each slot whose name is in scope where the frame is. A later one hides an earlier
/// one of the same name.
fn live_slots(f: &VmFrame, mut each: impl FnMut(usize)) {
    if f.code.is_some() {
        return; // a parameter's default
    }
    for (i, (start, end)) in f.chunk().slot_ranges.iter().enumerate().take(f.slots.len()) {
        if (*start..*end).contains(&(f.pc as i32)) && *start >= 0 {
            each(i);
        }
    }
}

fn child_positions(node: &NodeRef, ctx: &EvalContext) -> Option<Vec<(String, i32)>> {
    let call = Call::try_new(node)?;
    let at = |n: &NodeRef| (n.position.origin.to_string(), n.position.line);
    let found: Vec<_> = if call.receiver.is_none() && call.name.name == *"children" {
        ctx.children_nodes.iter().map(at).collect()
    } else {
        call.children.iter().filter(|c| is_geometry_statement(c)).map(at).collect()
    };
    (!found.is_empty()).then_some(found)
}

impl Evaluator {
    pub(crate) fn profile_enter(
        &mut self,
        kind: &'static str,
        name: &SharedString,
        call: Option<&NodeRef>,
        decl: &NodeRef,
    ) -> Option<ProfileHandle> {
        let p = self.profiler.as_mut()?;
        let site = site_key(kind, name, call);
        p.count_call(&site, self.call_stack.last().map_or("<toplevel>", |f| &f.name), &decl.position);
        let reentry = !p.active.insert(site.clone());
        p.child_time.push(0.0);
        let prev_path = p.current;
        let path = p.path_node(&site, &decl.position);
        p.paths[path].call_count += 1;
        p.current = path;
        Some(ProfileHandle { site, reentry, start: Instant::now(), path, prev_path })
    }
    pub(crate) fn profile_tail_call(
        &mut self,
        kind: &'static str,
        name: &SharedString,
        call: &NodeRef,
        decl: &NodeRef,
    ) {
        if let Some(p) = &mut self.profiler {
            let caller = self.call_stack.last().map_or("<toplevel>", |f| &f.name);
            p.count_call(&site_key(kind, name, Some(call)), caller, &decl.position);
        }
    }
    pub(crate) fn profile_exit(&mut self, h: ProfileHandle) {
        let Some(p) = &mut self.profiler else { return };
        let elapsed = h.start.elapsed().as_secs_f64();
        let own = elapsed - p.child_time.pop().unwrap_or(0.0);
        if let Some(site) = p.sites.get_mut(&h.site) {
            site.self_time += own;
            if !h.reentry {
                site.cumulative_time += elapsed;
            }
        }
        if !h.reentry {
            p.active.remove(&h.site);
        }
        p.paths[h.path].self_time += own;
        p.current = h.prev_path;
        if let Some(outer) = p.child_time.last_mut() {
            *outer += elapsed;
        }
    }

    fn build_debug_frame(&self, ctx: Option<&EvalContext>, call: Option<usize>, include_outer: bool) -> DebugFrame {
        let mut frame = DebugFrame::default();
        if let Some(ctx) = ctx {
            for (k, v) in ctx.let_.items() {
                frame.dyn_names.push(k.clone());
                frame.local_scope.insert(k, v);
            }
            frame.local_scope.extend(ctx.dyn_.items().into_iter().filter(|(k, _)| k.starts_with('$')));
            if let Some(root) = self.root_ctx.as_ref().filter(|_| include_outer && !self.call_stack.is_empty()) {
                let outer = root.let_.items().into_iter();
                frame.outer_scope.extend(outer.filter(|(k, _)| !frame.local_scope.contains_key(k)));
            }
        }
        frame.locals = frame.outer_scope.clone();
        frame.locals.extend(frame.local_scope.clone());
        for f in self.vm_call_stack.iter().filter(|f| f.call_index == call) {
            live_slots(f, |i| {
                let (name, v) = (&f.chunk().slot_names[i], &f.slots[i]);
                if frame.local_scope.insert(name.clone(), v.clone()).is_none() {
                    frame.dyn_names.push(name.clone());
                }
                frame.locals.insert(name.clone(), v.clone());
                frame.outer_scope.remove(name);
            });
        }
        frame
    }
    /// The running call first, then those further out, then the globals.
    pub(crate) fn build_debug_frames(&self, ctx: Option<&EvalContext>) -> Vec<DebugFrame> {
        let top = self.call_stack.len().checked_sub(1);
        let current = self.build_debug_frame(ctx, top, true);
        let globals = current.outer_scope.clone();
        let mut frames = vec![current];
        for i in (0..top.unwrap_or(0)).rev() {
            frames.push(self.build_debug_frame(self.call_stack[i].body_ctx.as_ref(), Some(i), false));
        }
        if top.is_some() {
            frames.push(DebugFrame { locals: globals.clone(), local_scope: globals, ..Default::default() });
        }
        frames
    }
    /// Sets a variable that lives in a slot of the running call.
    fn set_vm_slot(&mut self, name: &str, v: &Value) -> bool {
        let top = self.call_stack.len().checked_sub(1);
        for f in self.vm_call_stack.iter_mut().rev().filter(|f| f.call_index == top) {
            let mut found = None;
            live_slots(f, |i| {
                if f.chunk().slot_names[i] == *name {
                    found = Some(i);
                }
            });
            if let Some(i) = found {
                f.slots[i] = v.clone();
                return true;
            }
        }
        false
    }

    /// Every statement and every pass of a loop comes through here. It may pause for the debugger.
    pub fn check_debug(
        &mut self,
        node: &NodeRef,
        ctx: &EvalContext,
        forced: bool,
        expr_level: bool,
        call_site: bool,
    ) -> EvalResult<()> {
        self.check_cancel()?;
        let Some(hook) = self.hooks.debug.clone().filter(|_| !self.measuring) else { return Ok(()) };
        let pos = &node.position;
        let depth = self.call_stack.len();
        if self.last_stmt_by_depth.len() <= depth {
            self.last_stmt_by_depth.resize(depth + 1, (-1, String::new()));
        }
        let last = &mut self.last_stmt_by_depth[depth];
        // The call is on the line of its own statement, where the debugger has been already.
        if call_site && !forced && last.0 == pos.line && last.1 == *pos.origin {
            return Ok(());
        }
        if !expr_level && !call_site {
            *last = (pos.line, pos.origin.to_string());
        }
        let skippable = self.fast_hook_skippable || self.fast_step_depth.is_some_and(|d| depth > d);
        if let Some(points) = self.fast_breakpoints.as_ref().filter(|_| !forced && skippable) {
            let interrupted = self.fast_interrupt.as_ref().is_some_and(|f| f.swap(false, Ordering::AcqRel));
            if !interrupted && !points.get(&*pos.origin).is_some_and(|l| l.contains(&pos.line)) {
                return Ok(());
            }
        }
        self.last_children_positions = child_positions(node, ctx);
        let action = hook(&DebugStop {
            line: pos.line,
            depth,
            forced,
            expr_level,
            origin: &pos.origin,
            call_stack: &self.call_stack,
            frames: &|| self.build_debug_frames(Some(ctx)),
            children_positions: self.last_children_positions.as_deref(),
        });
        for (k, v) in action.mods {
            if !self.set_vm_slot(&k, &v) {
                ctx.let_.set(&k, v);
            }
        }
        if action.stop { Err(EvalError::new(DEBUGGING_STOPPED)) } else { Ok(()) }
    }
}
