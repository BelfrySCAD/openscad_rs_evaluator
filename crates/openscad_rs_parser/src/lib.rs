//! OpenSCAD parser. A Rust port of openscad_cpp_parser (207b98e); each module keeps the name of
//! the C++ file it comes from.

mod always;
pub mod api;
pub mod ast;
pub mod comments;
mod grammar;
mod inline_comment_attach;
mod position;
pub mod pretty_print;
mod read_policy;
mod scope;
pub mod serialization;
mod shared_string;
pub mod source_map;
pub mod utf8_path;

pub use always::{always, always_some, never};
pub use api::*;
pub use ast::*;
pub use position::Position;
pub use pretty_print::to_openscad;
pub use read_policy::script_read_refusal;
pub use scope::{build_scopes, build_scopes_into, Scope, ScopeId, ScopeTable};
pub use shared_string::SharedString;
