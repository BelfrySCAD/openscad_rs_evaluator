//! Which statements, branches and bodies ran.

use crate::walk::{walk, Next, Visit};
use openscad_rs_parser::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum CoverageKind {
    Statement,
    /// An arm of `?:` or of a list comprehension's `if`, or the right side of `&&` and `||`.
    Branch,
    /// Of a function, a module or a function literal: whether it was ever called.
    Body,
}
impl CoverageKind {
    pub fn name(self) -> &'static str {
        match self {
            CoverageKind::Statement => "statement",
            CoverageKind::Branch => "branch",
            CoverageKind::Body => "body",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoverageSpan {
    pub position: Position,
    pub kind: CoverageKind,
    /// The first statement of an arm of `if`. It counts as a statement and as a branch.
    pub arm: bool,
    pub hits: u32,
}

/// The counts of one file, or of all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoverageFileSummary {
    pub origin: SharedString,
    pub statements: u32,
    pub statements_hit: u32,
    pub branches: u32,
    pub branches_hit: u32,
    pub bodies: u32,
    pub bodies_hit: u32,
    pub spans: u32,
    pub spans_hit: u32,
}
fn percent(hit: u32, of: u32) -> f64 {
    if of == 0 { 100.0 } else { 100.0 * hit as f64 / of as f64 }
}
impl CoverageFileSummary {
    /// Of everything in the file, whatever its kind.
    pub fn percent(&self) -> f64 {
        percent(self.spans_hit, self.spans)
    }
    pub fn statement_percent(&self) -> f64 {
        percent(self.statements_hit, self.statements)
    }
    pub fn branch_percent(&self) -> f64 {
        percent(self.branches_hit, self.branches)
    }
    pub fn body_percent(&self) -> f64 {
        percent(self.bodies_hit, self.bodies)
    }
    fn add(&mut self, s: &CoverageSpan) {
        let hit = (s.hits > 0) as u32;
        let count = |all: &mut u32, hits: &mut u32| {
            *all += 1;
            *hits += hit;
        };
        count(&mut self.spans, &mut self.spans_hit);
        if s.kind == CoverageKind::Statement {
            count(&mut self.statements, &mut self.statements_hit);
        }
        if s.kind == CoverageKind::Branch || s.arm {
            count(&mut self.branches, &mut self.branches_hit);
        }
        if s.kind == CoverageKind::Body {
            count(&mut self.bodies, &mut self.bodies_hit);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CoverageResult {
    pub spans: Vec<CoverageSpan>,
    /// By name.
    pub files: Vec<CoverageFileSummary>,
    /// All files together, with no name.
    pub total: CoverageFileSummary,
}
impl CoverageResult {
    /// Makes the summaries anew from `spans`.
    pub fn summarize(&mut self) {
        let mut files: BTreeMap<SharedString, CoverageFileSummary> = BTreeMap::new();
        self.total = Default::default();
        for s in &self.spans {
            let origin = &s.position.origin;
            let file = files.entry(origin.clone()).or_default();
            file.origin = origin.clone();
            file.add(s);
            self.total.add(s);
        }
        self.files = files.into_values().collect();
    }
}

/// Counts, by the number of the tree and of the node in it.
#[derive(Default)]
pub struct CoverageRecorder {
    hits: Vec<Vec<u32>>,
}
impl CoverageRecorder {
    pub fn clear(&mut self) {
        self.hits.clear();
    }
    pub fn hit(&mut self, n: &Node) {
        let (tree, slot) = (n.tree_id() as usize, n.slot() as usize);
        if tree >= self.hits.len() {
            self.hits.resize(tree + 1, vec![]);
        }
        let slots = &mut self.hits[tree];
        if slot >= slots.len() {
            slots.resize(slot + 1, 0);
        }
        slots[slot] += 1;
    }
    pub fn hits_for(&self, n: &Node) -> u32 {
        let slots = self.hits.get(n.tree_id() as usize);
        slots.and_then(|s| s.get(n.slot() as usize)).copied().unwrap_or(0)
    }
}

/// Something that can run or not.
#[derive(Clone)]
pub struct Coverable {
    pub node: NodeRef,
    pub kind: CoverageKind,
    pub arm: bool,
}

/// What the nodes that are still to be visited count as. The first mark of a node stays.
#[derive(Default)]
struct Marks(HashMap<*const Node, (CoverageKind, bool)>);
impl Marks {
    fn mark(&mut self, n: &NodeRef, kind: CoverageKind, arm: bool) {
        self.0.entry(Arc::as_ptr(n)).or_insert((kind, arm));
    }
    fn statement(&mut self, n: &NodeRef, arm: bool) {
        if n.kind() == NodeKind::Assignment || n.kind().is_module_instantiation() {
            self.mark(n, CoverageKind::Statement, arm);
        }
    }
    fn arm(&mut self, stmts: &[NodeRef]) {
        if let Some(first) = stmts.first() {
            self.statement(first, true);
        }
    }
    fn branch(&mut self, n: &NodeRef) {
        self.mark(n, CoverageKind::Branch, false);
    }
    /// Marks `n` itself, if it is a body, and its branches.
    fn look_into(&mut self, n: &NodeRef) {
        match &n.data {
            NodeData::ModuleDeclaration(_) | NodeData::FunctionDeclaration(_) | NodeData::FunctionLiteral(_) => {
                self.mark(n, CoverageKind::Body, false)
            }
            NodeData::BinaryOp(b) if matches!(n.kind(), NodeKind::LogicalAndOp | NodeKind::LogicalOrOp) => {
                self.branch(&b.right)
            }
            NodeData::TernaryOp(t) => {
                self.branch(&t.true_expr);
                self.branch(&t.false_expr);
            }
            NodeData::ListCompIf(i) => self.branch(&i.true_expr),
            NodeData::ListCompIfElse(i) => {
                self.branch(&i.true_expr);
                self.branch(&i.false_expr);
            }
            NodeData::ModularIf(i) => self.arm(&i.true_branch),
            NodeData::ModularIfElse(i) => {
                self.arm(&i.true_branch);
                self.arm(&i.false_branch);
            }
            _ => {}
        }
    }
}

/// Everything under `roots`, the statements to run, and `extra`, the variables of used files, that
/// can run. In source order within each tree, each node once.
pub fn collect_coverable(roots: &[NodeRef], extra: &[NodeRef]) -> Vec<Coverable> {
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut marks = Marks::default();
    for root in roots.iter().chain(extra) {
        marks.statement(root, false);
        let _ = walk(root, &mut |v| {
            match v {
                Visit::Block(stmts) => stmts.iter().for_each(|s| marks.statement(s, false)),
                // ponytail: what a module literal holds is not reported; walk into it to change that.
                Visit::Node(n) if n.kind() == NodeKind::ModuleLiteral => return Next::Past,
                Visit::Node(n) => {
                    marks.look_into(n);
                    if let Some((kind, arm)) = marks.0.remove(&Arc::as_ptr(n)) {
                        if seen.insert(Arc::as_ptr(n)) {
                            out.push(Coverable { node: n.clone(), kind, arm });
                        }
                    }
                }
            }
            Next::Into
        });
    }
    out
}

pub fn build_coverage_result(roots: &[NodeRef], extra: &[NodeRef], recorder: &CoverageRecorder) -> CoverageResult {
    let mut result = CoverageResult::default();
    // A file may have been parsed more than once: the counts of its copies go together.
    let mut index: HashMap<(SharedString, i32, i32, CoverageKind), usize> = HashMap::new();
    for Coverable { node, kind, arm } in collect_coverable(roots, extra) {
        let (p, hits) = (&node.position, recorder.hits_for(&node));
        let at = *index.entry((p.origin.clone(), p.start_offset, p.end_offset, kind)).or_insert(result.spans.len());
        if let Some(s) = result.spans.get_mut(at) {
            s.hits += hits;
            s.arm |= arm;
        } else {
            result.spans.push(CoverageSpan { position: p.clone(), kind, arm, hits });
        }
    }
    result.summarize();
    result
}
