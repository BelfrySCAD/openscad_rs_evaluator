//! Which statements, branches and bodies ran.

use openscad_rs_parser::*;

#[derive(Clone, Debug, Default)]
pub struct CoverageResult {}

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
pub fn build_coverage_result(_roots: &[NodeRef], _extra: &[NodeRef], _r: &CoverageRecorder) -> CoverageResult {
    todo!()
}
