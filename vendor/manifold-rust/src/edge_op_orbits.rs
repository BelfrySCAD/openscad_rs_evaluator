// edge_op_orbits.rs — the per-orbit duplicate search of `dedupe_edges` (edge_op.rs).

use crate::impl_mesh::ManifoldImpl;
use crate::types::next_halfedge;

/// Appends the duplicate edges of the orbit walked from `i`, in walk order:
/// halfedges whose end vertex a smaller halfedge of the orbit also ends at.
/// `mark` sees each halfedge the walk visits.
pub(super) fn dedupe_orbit(
    mesh: &ManifoldImpl,
    i: usize,
    n_edges: usize,
    mut mark: impl FnMut(usize),
    duplicates: &mut Vec<usize>,
) {
    // Track all endVerts seen in this vertex's orbit, keeping smallest edge idx.
    // Uses ForVert traversal: current = next_halfedge(halfedge[current].paired_halfedge)
    let mut end_verts: Vec<(i32, usize)> = Vec::new(); // (endVert, min_edge_idx)
                                                       // Process i itself first
    mark(i);
    let c_ev0 = mesh.halfedge[i].end_vert;
    if c_ev0 >= 0 {
        end_verts.push((c_ev0, i));
    }
    // Then orbit (with safety bound to prevent infinite loops)
    let mut current = i;
    let mut orbit_steps = 0;
    loop {
        let pair = mesh.halfedge[current].paired_halfedge;
        if pair < 0 {
            break;
        }
        current = next_halfedge(pair) as usize;
        if current == i {
            break;
        }
        orbit_steps += 1;
        if orbit_steps > n_edges {
            break;
        } // safety
        mark(current);
        let c_sv = mesh.halfedge[current].start_vert;
        let c_ev = mesh.halfedge[current].end_vert;
        if c_sv >= 0 && c_ev >= 0 {
            if let Some(entry) = end_verts.iter_mut().find(|(v, _)| *v == c_ev) {
                if current < entry.1 {
                    entry.1 = current;
                }
            } else {
                end_verts.push((c_ev, current));
            }
        }
    }

    // Second pass: find edges that aren't the minimum for their endVert
    let c_ev0 = mesh.halfedge[i].end_vert;
    if c_ev0 >= 0 {
        if let Some(&(_, min_edge)) = end_verts.iter().find(|(v, _)| *v == c_ev0) {
            if min_edge != i {
                duplicates.push(i);
            }
        }
    }
    current = i;
    orbit_steps = 0;
    loop {
        let pair = mesh.halfedge[current].paired_halfedge;
        if pair < 0 {
            break;
        }
        current = next_halfedge(pair) as usize;
        if current == i {
            break;
        }
        orbit_steps += 1;
        if orbit_steps > n_edges {
            break;
        } // safety
        let c_ev = mesh.halfedge[current].end_vert;
        if c_ev >= 0 {
            if let Some(&(_, min_edge)) = end_verts.iter().find(|(v, _)| *v == c_ev) {
                if min_edge != current {
                    duplicates.push(current);
                }
            }
        }
    }
}
