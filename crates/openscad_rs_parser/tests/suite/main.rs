//! The C++ parser suite, one module per C++ test file, one test per TEST(Suite, Name).
#![allow(non_snake_case)]

#[macro_use]
mod common;
mod test_assignments;
mod test_ast_generation;
mod test_cli;
mod test_comments_and_files;
mod test_concurrent_parse;
mod test_const_borrow;
mod test_control;
mod test_corners;
mod test_expressions;
mod test_function_reference;
mod test_functions;
mod test_include_cycle;
mod test_inline_comments;
mod test_lexical;
mod test_module_values;
mod test_modules;
mod test_nesting_limit;
mod test_node_str;
mod test_pretty_print;
mod test_profile_time;
mod test_read_policy;
mod test_render_expression;
mod test_scope;
mod test_serialization;
mod test_smoke;
mod test_source_map;
mod test_strict_commas;
mod test_use_include;
mod test_utf8_paths;
mod test_vectors;
