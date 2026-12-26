//! A variable assigned twice in one block has the last value, in the first one's place.

use openscad_rs_parser::{Assignment, NodeList, NodeRef, SharedString};
use std::collections::HashMap;

pub struct Reassignment {
    pub name: SharedString,
    /// Where the variable is evaluated.
    pub first: NodeRef,
    /// The assignment whose value it takes.
    pub here: NodeRef,
}

/// The statements to run, or `None` when no variable is assigned twice.
pub fn merge_reassignments(stmts: &[NodeRef], mut found: Option<&mut Vec<Reassignment>>) -> Option<NodeList> {
    let mut out: NodeList = Vec::with_capacity(stmts.len());
    let mut seen: HashMap<SharedString, (usize, NodeRef)> = HashMap::new();
    let mut merged = false;
    for node in stmts {
        let Some(a) = node.cast::<Assignment>() else {
            out.push(node.clone());
            continue;
        };
        let name = &a.name.name;
        if let Some((at, first)) = seen.get(name) {
            if let Some(found) = found.as_deref_mut() {
                found.push(Reassignment { name: name.clone(), first: first.clone(), here: node.clone() });
            }
            out[*at] = node.clone();
            merged = true;
        } else {
            seen.insert(name.clone(), (out.len(), node.clone()));
            out.push(node.clone());
        }
    }
    merged.then_some(out)
}
