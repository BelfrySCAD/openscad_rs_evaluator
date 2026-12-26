//! Which builtin does what, and the parameters each has.

use crate::builtins as b;
use crate::call_args::Call;
use crate::colored_body::ColoredBody;
use crate::csg_node::{CsgParams, CsgRef};
use crate::eval_context::EvalContext;
use crate::eval_error::EvalResult;
use crate::evaluator::Evaluator;
use openscad_rs_parser::NodeRef;

/// Evaluates a builtin's arguments and children; its result is the parameters of the tree node.
pub type ResolveFn = fn(&mut Evaluator, &Call, &EvalContext) -> EvalResult<CsgParams>;
/// Builds the geometry of a tree node from its parameters and its children's geometry.
pub type GenerateFn = fn(&mut Evaluator, &CsgParams, &[CsgRef], &NodeRef) -> EvalResult<Vec<ColoredBody>>;

pub fn resolve_fn(name: &str) -> Option<ResolveFn> {
    Some(match name {
        "cube" => b::primitives_3d::resolve_cube,
        "sphere" => b::primitives_3d::resolve_sphere,
        "cylinder" => b::primitives_3d::resolve_cylinder,
        "polyhedron" => b::primitives_3d::resolve_polyhedron,
        "circle" | "square" | "polygon" => b::primitives_2d::resolve_2d,
        "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" => b::transforms::resolve_transform,
        "color" => b::color::resolve_color,
        "union" | "difference" | "intersection" => b::booleans::resolve_csg,
        "children" => b::control::resolve_children,
        "render" => b::control::resolve_render,
        "profile_time" => b::profile_time::resolve_profile_time,
        "breakpoint" => b::control::resolve_breakpoint,
        "import" => b::import::resolve_import,
        "hull" => b::topology::resolve_hull,
        "minkowski" => b::topology::resolve_minkowski,
        "linear_extrude" => b::extrude::resolve_linear_extrude,
        "rotate_extrude" => b::extrude::resolve_rotate_extrude,
        "projection" => b::extrude::resolve_projection,
        "roof" => b::roof::resolve_roof,
        "fill" => b::topology::resolve_fill,
        "minkowski_difference" => b::topology::resolve_minkowski_difference,
        "simplify" => b::topology::resolve_simplify,
        "mesh_repair" => b::topology::resolve_mesh_repair,
        "alpha_wrap" => b::alpha_wrap::resolve_alpha_wrap,
        "export_as" => b::export_as::resolve_export_as,
        "levelset" => b::topology::resolve_levelset,
        "offset" => b::extrude::resolve_offset,
        "surface" => b::surface::resolve_surface,
        "text" => b::text::resolve_text,
        _ => return None,
    })
}
pub fn generate_fn(name: &str) -> Option<GenerateFn> {
    Some(match name {
        "cube" => b::primitives_3d::generate_cube,
        "sphere" => b::primitives_3d::generate_sphere,
        "cylinder" => b::primitives_3d::generate_cylinder,
        "polyhedron" => b::primitives_3d::generate_polyhedron,
        "circle" | "square" | "polygon" => b::primitives_2d::generate_2d,
        "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" => b::transforms::generate_transform,
        "color" => b::color::generate_color,
        "union" | "difference" | "intersection" => b::booleans::generate_csg,
        "highlight" => b::modifiers::generate_highlight,
        "background" => b::modifiers::generate_background,
        "show_only" => b::modifiers::generate_show_only,
        "children" => b::control::generate_children,
        "intersection_for" => b::control::generate_intersection_for,
        "import" => b::import::generate_import,
        "hull" => b::topology::generate_hull,
        "minkowski" => b::topology::generate_minkowski,
        "linear_extrude" => b::extrude::generate_linear_extrude,
        "rotate_extrude" => b::extrude::generate_rotate_extrude,
        "projection" => b::extrude::generate_projection,
        "roof" => b::roof::generate_roof,
        "fill" => b::topology::generate_fill,
        "minkowski_difference" => b::topology::generate_minkowski_difference,
        "simplify" => b::topology::generate_simplify,
        "mesh_repair" => b::topology::generate_mesh_repair,
        "alpha_wrap" => b::alpha_wrap::generate_alpha_wrap,
        "export_as" => b::export_as::generate_export_as,
        "levelset" => b::topology::generate_levelset,
        "offset" => b::extrude::generate_offset,
        "surface" => b::surface::generate_surface,
        "text" => b::text::generate_text,
        _ => return None,
    })
}

/// Every parameter a builtin knows.
pub fn builtin_param_names(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "cube" => &["size", "center"],
        "sphere" => &["r", "d", "style"],
        "cylinder" => &["h", "r1", "r2", "center", "r", "d", "d1", "d2"],
        "polyhedron" => &["points", "faces", "convexity", "triangles"],
        "square" => &["size", "center"],
        "circle" => &["r", "d"],
        "polygon" => &["points", "paths", "convexity"],
        "translate" => &["v"],
        "rotate" => &["a", "v"],
        "scale" => &["v"],
        "mirror" => &["v"],
        "multmatrix" => &["m"],
        "resize" => &["newsize", "auto", "convexity"],
        "color" => &["c", "alpha"],
        "union" => &[],
        "difference" => &[],
        "intersection" => &[],
        "hull" => &[],
        "minkowski" => &["convexity"],
        "children" => &["index", "separate"],
        "render" => &["convexity"],
        "profile_time" => &["label"],
        "import" => &[
            "file",
            "layer",
            "convexity",
            "origin",
            "scale",
            "width",
            "height",
            "filename",
            "layername",
            "center",
            "dpi",
            "id",
            "class",
            "repair",
            "tolerance",
            "privates",
        ],
        "linear_extrude" => &["height", "h", "v", "scale", "center", "twist", "slices", "segments", "convexity"],
        "rotate_extrude" => &["angle", "a", "start", "convexity"],
        "projection" => &["cut", "convexity"],
        "roof" => &["method", "convexity"],
        "fill" => &[],
        "minkowski_difference" => &[],
        "simplify" => &["tolerance"],
        "mesh_repair" => &["tolerance"],
        "alpha_wrap" => &["alpha", "offset", "points"],
        "export_as" => &["name"],
        "levelset" => &["field", "bounds", "isovalue", "invert", "edge"],
        "offset" => &["r", "delta", "chamfer"],
        "surface" => &["file", "center", "convexity", "invert"],
        "text" => &["text", "size", "font", "direction", "language", "script", "halign", "valign", "spacing", "em"],
        "breakpoint" => &["condition"],
        "textmetrics" => {
            &["text", "size", "font", "direction", "language", "script", "halign", "valign", "spacing", "em"]
        }
        "fontmetrics" => &["size", "font", "em"],
        _ => return None,
    })
}

/// Those that arguments without a name go to, in order.
pub fn builtin_positional_params(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "cube" => &["size", "center"],
        "sphere" => &["r"],
        "cylinder" => &["h", "r1", "r2", "center"],
        "polyhedron" => &["points", "faces", "convexity"],
        "square" => &["size", "center"],
        "circle" => &["r"],
        "polygon" => &["points", "paths", "convexity"],
        "translate" => &["v"],
        "rotate" => &["a", "v"],
        "scale" => &["v"],
        "mirror" => &["v"],
        "multmatrix" => &["m"],
        "resize" => &["newsize", "auto", "convexity"],
        "color" => &["c", "alpha"],
        "minkowski" => &["convexity"],
        "children" => &["index"],
        "render" => &["convexity"],
        "import" => &["file", "layer", "convexity", "origin", "scale"],
        "linear_extrude" => &["height", "v", "scale", "center", "twist", "slices", "segments"],
        "rotate_extrude" => &["angle", "start"],
        "projection" => &["cut"],
        "roof" => &["method"],
        "offset" => &["r"],
        "surface" => &["file", "center", "convexity"],
        "text" => &["text", "size", "font"],
        "profile_time" => &["label"],
        "breakpoint" => &["condition"],
        "export_as" => &["name"],
        "alpha_wrap" => &["alpha", "offset"],
        "simplify" => &["tolerance"],
        "mesh_repair" => &["tolerance"],
        "levelset" => &["field", "bounds", "isovalue", "invert", "edge"],
        _ => return None,
    })
}

/// The name as a `CsgNode` keeps it.
pub fn builtin_kind(name: &str) -> Option<&'static str> {
    const KINDS: &[&str] = &["alpha_wrap", "background", "breakpoint", "children", "circle", "color", "cube", "cylinder", "difference", "export_as", "fill", "highlight", "hull", "import", "intersection", "intersection_for", "levelset", "linear_extrude", "mesh_repair", "minkowski", "minkowski_difference", "mirror", "multmatrix", "offset", "polygon", "polyhedron", "profile_time", "projection", "render", "resize", "roof", "rotate", "rotate_extrude", "scale", "show_only", "simplify", "sphere", "square", "surface", "text", "translate", "union"];
    KINDS.iter().find(|k| **k == name).copied()
}
