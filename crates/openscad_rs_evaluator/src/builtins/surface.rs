//! surface(file, center, convexity, invert): a height map as a solid.

use super::import::resolve_file_path;
use super::prelude::*;
use crate::import_surface::load_surface;
use manifold_rust::polygon::triangulate_idx;
use manifold_rust::types::PolyVert;

pub fn resolve_surface(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let file = args.get_or(0, "file", "");
    // Only a real true counts.
    let is_true = |pos: usize, name: &str| args.get(pos, name).as_bool() == Some(true);
    // No file at all is told of as '', not as the script's own directory.
    let no_file = file.as_str().is_some_and(|s| s.is_empty());
    let path = if no_file { String::new() } else { resolve_file_path(ev, &file, call.node())? };
    let data = load_surface(&path, is_true(3, "invert"));
    data.warnings.iter().for_each(|w| ev.warn(w, None));
    Ok(CsgParams::from([
        ("center", is_true(1, "center").into()),
        ("color", color_to_value(&inner.color)),
        ("rows", (data.rows as f64).into()),
        ("cols", (data.cols as f64).into()),
        ("min", data.min.into()),
        ("heights", Value::nums(data.heights)),
    ]))
}

/// The heights on top, each cell cut into four triangles that meet in its middle, then walls, and a
/// flat base 1 below the lowest height.
pub fn generate_surface(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let number = |name| param(params, name).as_num().unwrap_or(0.0);
    let (rows, cols) = (number("rows") as usize, number("cols") as usize);
    let heights = param(params, "heights").as_list().filter(|_| rows >= 2 && cols >= 2);
    let Some(heights) = heights else { return Ok(vec![]) };
    let heights: Vec<f64> = heights.iter().filter_map(Value::as_num).collect();
    let is_centered = truthy(param(params, "center"));
    let shift = |n: usize| if is_centered { -((n - 1) as f64) / 2.0 } else { 0.0 };
    let (dx, dy) = (shift(cols), shift(rows));

    let mut mesh = MeshGL64 { num_prop: 3, ..Default::default() };
    let mut add_vert = |x: f64, y: f64, z: f64| {
        mesh.vert_properties.extend([x + dx, y + dy, z]);
        mesh.vert_properties.len() as u64 / 3 - 1
    };
    let mut tris: Vec<[u64; 3]> = vec![];
    let at = |i: usize, j: usize| i * cols + j;
    for i in 0..rows {
        for j in 0..cols {
            add_vert(j as f64, i as f64, heights[at(i, j)]);
        }
    }
    for i in 1..rows {
        for j in 1..cols {
            let corners = [at(i - 1, j - 1), at(i - 1, j), at(i, j), at(i, j - 1)];
            let [a, b, c, d] = corners.map(|k| heights[k]);
            let middle = add_vert(j as f64 - 0.5, i as f64 - 0.5, (a + b + c + d) / 4.0);
            let [a, b, c, d] = corners.map(|k| k as u64);
            tris.extend([[a, b, middle], [b, c, middle], [c, d, middle], [d, a, middle]]);
        }
    }

    // The edge of the grid, counter-clockwise from above.
    let ring: Vec<(usize, usize)> = (0..cols - 1)
        .map(|j| (0, j))
        .chain((0..rows - 1).map(|i| (i, cols - 1)))
        .chain((1..cols).rev().map(|j| (rows - 1, j)))
        .chain((1..rows).rev().map(|i| (i, 0)))
        .collect();
    let base = number("min") - 1.0;
    let bottom: Vec<u64> = ring.iter().map(|&(i, j)| add_vert(j as f64, i as f64, base)).collect();
    for k in 0..ring.len() {
        let n = (k + 1) % ring.len();
        let [top_k, top_n] = [k, n].map(|k| at(ring[k].0, ring[k].1) as u64);
        tris.extend([[bottom[k], bottom[n], top_n], [bottom[k], top_n, top_k]]);
    }
    let floor = ring.iter().zip(&bottom);
    let floor = floor.map(|(&(i, j), v)| PolyVert { pos: Vec2::new(j as f64, i as f64), idx: *v as i32 }).collect();
    // The base faces down.
    tris.extend(triangulate_idx(&vec![floor], -1.0, true).iter().map(|t| [t[0], t[2], t[1]].map(|v| v as u64)));
    mesh.tri_verts = tris.into_flattened();
    Ok(vec![ev.tag_generated(Solid::from_mesh64(&mesh), node, param(params, "color"))])
}
