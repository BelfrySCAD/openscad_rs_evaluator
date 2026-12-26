#![allow(non_snake_case)]

#[macro_use]
mod common;

mod test_bytecode_compiler;
mod test_children_separate;
mod test_control_flow;
mod test_coverage;
mod test_deep_values;
mod test_discretizer;
mod test_eval_context;
mod test_expr_eval;
mod test_extrude_roof;
mod test_function_builtins;
mod test_function_ref;
mod test_tail_calls;
mod test_feature_detection;
mod test_include_cache;
mod test_mesh_check;
mod test_module_ref;
mod test_primitives;
mod test_profile_time;
mod test_profiling;
mod test_render_expr;
mod test_render_module;
mod test_scope_trail;
mod test_scoping;
mod test_transforms;
mod test_undef_args;
mod test_unexpected_args;
mod test_use;
mod test_value;
mod test_viewport_params;
mod test_export;
mod test_export_csg;
mod test_export_as;
mod test_zip_stored;
mod test_manifold_cache;
mod test_bcov_c;
mod test_utf8_paths;
