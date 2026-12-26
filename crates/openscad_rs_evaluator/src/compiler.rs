use crate::bytecode::CompiledChunk;
use crate::eval_context::ScopeCell;
use openscad_rs_parser::*;
pub struct Setup { pub scopes: Option<ScopeCell>, pub coverage: bool }
pub fn compile_function(_: &NodeRef, _: &Setup) -> CompiledChunk { todo!() }
pub fn compile_module_body(_: &NodeRef, _: &Setup) -> CompiledChunk { todo!() }
pub fn compile_expr(_: &NodeRef, _: Option<ScopeId>, _: &Setup) -> CompiledChunk { todo!() }
pub fn compile_statements(_: &[NodeRef], _: Option<ScopeId>, _: &Setup) -> CompiledChunk { todo!() }
