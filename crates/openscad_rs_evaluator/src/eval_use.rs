//! `use <file>`: which files a script uses, and whose names see which.

use crate::eval_error::EvalResult;
use openscad_rs_parser::*;
use std::rc::Rc;

/// The top level of one file that is used or imported.
#[derive(Clone)]
pub struct UsedFileGlobals {
    pub root: ScopeId,
    pub assignments: NodeList,
    pub declarations: NodeList,
    /// The file's own statements, not those of files it uses.
    pub own: NodeList,
    pub path: String,
}
/// The files that `nodes` brings in, the file itself last.
pub fn resolve_library_scopes(
    _nodes: &[NodeRef],
    _path: &str,
    _table: &mut ScopeTable,
    _preloaded: &[Rc<UsedFileGlobals>],
    _log: &dyn Fn(&str),
) -> EvalResult<Vec<Rc<UsedFileGlobals>>> {
    todo!()
}
pub fn normal_use_path(_path: &str) -> String {
    todo!()
}
pub fn mentions_name(_n: &Node, _name: &str) -> bool {
    todo!()
}
/// What is wrong with a script before it runs: a variable assigned twice, and the like.
pub fn parse_time_warnings(_nodes: &[NodeRef], _main_file: &str) -> Vec<String> {
    todo!()
}
