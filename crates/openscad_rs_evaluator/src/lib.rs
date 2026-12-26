//! Evaluates OpenSCAD scripts to 3D geometry. A Rust port of openscad_cpp_evaluator.

pub mod eval_context;
pub mod eval_error;
pub mod format_closure;
pub mod list;
pub mod profile;
pub mod scope_trail;
pub mod utf8;
pub mod value;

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
