//! Evaluates OpenSCAD scripts to 3D geometry. A Rust port of openscad_cpp_evaluator.

pub mod builtins;
pub mod bytecode;
pub mod call_args;
pub mod colored_body;
pub mod compiler;
pub mod coverage;
pub mod csg_generate;
pub mod csg_node;
pub mod csg_resolve;
pub mod css_colors;
pub mod debug_hooks;
pub mod debug_profile;
pub mod debug_repl;
pub mod dispatch;
pub mod eval_context;
pub mod eval_error;
pub mod eval_use;
pub mod evaluator;
pub mod export;
pub mod export_csg;
pub mod font_match;
pub mod font_provider;
pub mod format_closure;
pub mod function_builtins;
pub mod geom;
pub mod hash_order;
mod heap;
pub mod host;
pub mod import_dxf;
pub mod import_json;
pub mod import_mesh;
pub mod import_scene;
pub mod import_surface;
pub mod import_svg;
pub mod import_text;
pub mod linear_solve;
pub mod list;
pub mod manifold_cache;
pub mod measure;
pub mod mesh_check;
pub mod profile;
pub mod rands;
pub mod reassign;
pub mod scope_trail;
pub mod segments;
pub mod tessellate;
pub mod text_metrics;
pub mod trig;
pub mod user_calls;
pub mod utf8;
pub mod value;
pub mod vm;
pub mod walk;
pub mod welded_union;
pub mod xkcd_colors;
pub mod xml_tree;
pub mod zip_stored;

const fn number(s: &str) -> u32 {
    let (b, mut n, mut i) = (s.as_bytes(), 0, 0);
    while i < b.len() {
        n = n * 10 + (b[i] - b'0') as u32;
        i += 1;
    }
    n
}
/// [major, minor, patch].
pub const VERSION: [u32; 3] = [
    number(env!("CARGO_PKG_VERSION_MAJOR")),
    number(env!("CARGO_PKG_VERSION_MINOR")),
    number(env!("CARGO_PKG_VERSION_PATCH")),
];

#[test]
fn a_version_part_is_read_as_a_number() {
    assert_eq!([number("0"), number("7"), number("175")], [0, 7, 175]);
}
