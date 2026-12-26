//! What a profiled run took, per call site and per path to it.

/// One call site: a place in the source that calls one user module or function, over all the
/// times it ran.
#[derive(Clone, Debug, Default)]
pub struct CallSiteProfile {
    /// "module", "child" (a module forwarded through children()) or "function".
    pub kind: String,
    pub name: String,
    /// The enclosing module or function, or "<toplevel>".
    pub caller_name: String,
    pub call_origin: String,
    pub call_line: i32,
    pub call_column: i32,
    pub decl_origin: String,
    pub decl_line: i32,
    pub call_count: usize,
    /// Seconds in its own code, counted once.
    pub self_time: f64,
    /// Seconds with everything it called; recursion counts once.
    pub cumulative_time: f64,
}

/// One node of the calling-context tree: a call site as reached by one path from the top level.
/// Recursion folds back onto the node already on the path.
#[derive(Clone, Debug, Default)]
pub struct ProfilePathNode {
    /// `None` for the root, whose name is "<toplevel>".
    pub parent: Option<usize>,
    /// In order of first call.
    pub children: Vec<usize>,
    pub kind: String,
    pub name: String,
    pub call_origin: String,
    pub call_line: i32,
    pub call_column: i32,
    pub decl_origin: String,
    pub decl_line: i32,
    pub call_count: usize,
    pub self_time: f64,
    pub cumulative_time: f64,
}

/// `resolve_time` is the sum of every site's `self_time` and `unattributed_time`, so shares add up
/// to 100%.
#[derive(Clone, Debug, Default)]
pub struct ProfileResult {
    pub call_sites: Vec<CallSiteProfile>,
    /// `paths[0]` is the root.
    pub paths: Vec<ProfilePathNode>,
    pub resolve_time: f64,
    pub generate_time: f64,
    pub total_time: f64,
    pub unattributed_time: f64,
}
