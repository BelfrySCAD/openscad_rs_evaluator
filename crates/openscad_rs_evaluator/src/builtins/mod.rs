//! The builtin modules, by what they do. `dispatch` says which name leads where.

pub mod alpha_wrap;
pub mod booleans;
pub mod color;
pub mod control;
pub mod dxf_dim;
pub mod export_as;
pub mod extrude;
pub mod import;
pub mod levelset;
pub mod modifiers;
pub mod offset3d;
mod polyhedron;
pub mod primitives_2d;
pub mod primitives_3d;
pub mod profile_time;
pub mod roof;
mod sphere_mesh;
mod straight_skeleton;
pub mod surface;
pub mod text;
pub mod topology;
pub mod transforms;

/// What every resolve and generate function needs.
pub(crate) mod prelude {
    pub use crate::call_args::*;
    pub use crate::colored_body::*;
    pub use crate::csg_node::{CsgNode, CsgParams, CsgRef};
    pub use crate::eval_context::{CtxOverrides, EvalContext};
    pub use crate::eval_error::EvalResult;
    pub use crate::evaluator::{flatten_bodies, Evaluator};
    pub use crate::geom::*;
    pub use crate::value::*;
    pub use openscad_rs_parser::*;
}
use prelude::*;

/// The parameters of a builtin with children, and the context its children see.
pub type WrapParams = (CsgParams, EvalContext);

/// Runs a builtin's children in a block of their own.
pub(crate) fn eval_block(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<()> {
    ev.eval_children(&call.children, &ctx.child_ctx(CtxOverrides::default()))
}
