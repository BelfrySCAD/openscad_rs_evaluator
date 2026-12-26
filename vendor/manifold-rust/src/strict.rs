// Strict topology check, linear in the edges and on all cores.
use super::halfedge::{consistent_halfedges, triangle_next, Halfedge};

/// Whether the edges are consistent, every used vertex has one closed fan of triangles, and no
/// directed edge occurs twice.
pub(crate) fn strict_manifold(edges: &[Halfedge], vertices: usize) -> bool {
    if !consistent_halfedges(edges, vertices) {
        return false;
    }
    let out = outgoing(edges, vertices);
    crate::par::maybe_par_all(vertices, 5_000, Vec::new, |v, ends| {
        is_simple(edges, out[v], ends)
    })
}

/// The edges, ascending, that leave a vertex with more than one fan or with two edges to the same
/// vertex. `None` when the edges are not consistent.
pub(crate) fn edges_of_odd_vertices(edges: &[Halfedge], vertices: usize) -> Option<Vec<usize>> {
    if !consistent_halfedges(edges, vertices) {
        return None;
    }
    let out = outgoing(edges, vertices);
    let odd = |v: usize| !is_simple(edges, out[v], &mut Vec::new());
    let odd = crate::par::maybe_par_filter(vertices, 5_000, odd);
    if odd.is_empty() {
        return Some(Vec::new());
    }
    let mut is_odd = vec![false; vertices];
    odd.into_iter().for_each(|v| is_odd[v] = true);
    Some(crate::par::maybe_par_filter(edges.len(), 10_000, |i| {
        edges[i].start_vert >= 0 && is_odd[edges[i].start_vert as usize]
    }))
}

/// For each vertex, how many edges leave it, and one of them.
fn outgoing(edges: &[Halfedge], vertices: usize) -> Vec<(u32, u32)> {
    let mut out = vec![(0, 0); vertices];
    for (i, e) in edges.iter().enumerate() {
        if e.start_vert >= 0 {
            let o = &mut out[e.start_vert as usize];
            *o = (o.0 + 1, i as u32);
        }
    }
    out
}

/// Whether the edges that leave a vertex are one fan and end at different vertices. `ends` is scratch.
fn is_simple(edges: &[Halfedge], (degree, first): (u32, u32), ends: &mut Vec<i32>) -> bool {
    if degree == 0 {
        return true;
    }
    // The edges are consistent, so this walk stays on the vertex and comes back to `first`.
    ends.clear();
    let mut i = first as usize;
    loop {
        ends.push(edges[i].end_vert);
        i = triangle_next(edges[i].paired_halfedge as usize, edges.len());
        if i == first as usize {
            break;
        }
    }
    ends.sort_unstable();
    ends.len() == degree as usize && ends.windows(2).all(|w| w[0] != w[1])
}
