//! The tree a script resolves to: plain data, from which geometry is generated.

use crate::colored_body::ColoredBody;
use crate::value::Value;
use openscad_rs_parser::NodeRef;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// What a node's builtin was given, by name.
pub type CsgParams = BTreeMap<&'static str, Value>;
pub type CsgRef = Rc<CsgNode>;

#[derive(Default)]
pub struct CsgNode {
    /// "cube", "union", ...
    pub kind: &'static str,
    pub node: Option<NodeRef>,
    /// What one call of a user module made, not a builtin's node.
    pub is_group: bool,
    /// Empty until the geometry is generated.
    pub bodies: RefCell<Vec<ColoredBody>>,
    pub children: Vec<CsgRef>,
    pub params: CsgParams,
    /// It drew random numbers, so the same key does not mean the same geometry.
    pub uncacheable: bool,
    /// The node of the user's own call that led here, which warnings name.
    pub warn_entry: Option<NodeRef>,
    pub call_chain: Option<u32>,
    pub preorder: Cell<Option<u32>>,
    pub tree_depth: usize,
    /// Of a profile_time().
    pub profile_script_ms: Option<f64>,
    pub key: OnceCell<CacheKey>,
}

pub struct CacheKey {
    pub text: Rc<str>,
    /// A function in it has no meaning outside this run, so it is not to be cached.
    pub has_closure: bool,
}

impl CsgNode {
    pub fn new(params: CsgParams, children: Vec<CsgRef>) -> CsgNode {
        let mut n = CsgNode::default();
        (n.params, n.children) = (params, children);
        n
    }
}
impl Drop for CsgNode {
    /// Not by recursion: a tree may be thousands deep.
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.children);
        while let Some(mut n) = pending.pop() {
            if let Some(n) = Rc::get_mut(&mut n) {
                pending.append(&mut n.children);
            }
        }
    }
}
