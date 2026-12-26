//! The tree as an OpenSCAD .csg file.

use crate::call_args::param;
use crate::csg_node::CsgNode;

fn number(n: &CsgNode, key: &str) -> f64 {
    param(&n.params, key).as_num().unwrap_or_else(|| panic!("{}() has no number {key}", n.kind))
}

/// Whether OpenSCAD or FreeCAD could not rebuild the node from its arguments. Such a node keeps its
/// bodies after generation, to be written as a finished shape.
pub fn keeps_bodies_for_csg(n: &CsgNode) -> bool {
    if n.is_group {
        return false;
    }
    match n.kind {
        "alpha_wrap" | "minkowski_difference" | "simplify" | "mesh_repair" | "levelset" => true, // ours
        "roof" | "fill" => true,                                                                 // experimental there
        "text" | "import" | "surface" => true, // need a font or a file
        "offset" => n.bodies.borrow().iter().any(|b| b.body.is_some()), // that of a solid is ours
        "rotate_extrude" | "linear_extrude" => {
            let curved = n.kind == "rotate_extrude"
                || number(n, "twist") != 0.0
                || number(n, "scale_x") != number(n, "scale_y");
            curved && number(n, "fe") > 0.0 && number(n, "fn") == 0.0
        }
        _ => false,
    }
}
