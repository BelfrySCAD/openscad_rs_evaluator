use crate::bytecode::*;
use crate::call_args::BoundArgs;
use crate::eval_context::EvalContext;
use crate::eval_error::EvalResult;
use crate::evaluator::Evaluator;
use crate::value::Value;
use std::rc::Rc;
#[derive(Default)]
pub struct VmFrame {
    chunk: Option<Rc<CompiledChunk>>,
    /// The parameter whose default is running, instead of the body.
    pub code: Option<usize>,
    pub pc: usize,
    pub slots: Vec<Value>,
    pub call_index: Option<usize>,
}
impl VmFrame { pub fn chunk(&self) -> &Rc<CompiledChunk> { self.chunk.as_ref().unwrap() } }
pub fn run_function(_: &mut Evaluator, _: Rc<CompiledChunk>, _: BoundArgs, _: &EvalContext, _: &EvalContext) -> EvalResult<Value> { todo!() }
pub fn run_expr_chunk(_: &mut Evaluator, _: Rc<CompiledChunk>, _: &EvalContext) -> EvalResult<Value> { todo!() }
pub fn run_module_body(_: &mut Evaluator, _: Rc<CompiledChunk>, _: &EvalContext) -> EvalResult<()> { todo!() }
