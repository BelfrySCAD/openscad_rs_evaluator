//! Is a mesh a closed solid, and can it be made one?

#[derive(Clone, Debug, Default)]
pub struct MeshDiagnosis {
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub pinched_vertices: usize,
}
impl MeshDiagnosis {
    pub fn manifold(&self) -> bool {
        self.boundary_edges == 0 && self.non_manifold_edges == 0 && self.pinched_vertices == 0
    }
    pub fn summary(&self) -> String {
        todo!()
    }
}
pub fn check_mesh(_m: &crate::geom::MeshGL64) -> MeshDiagnosis {
    todo!()
}
pub fn weld_points<T>(_data: &[T], _n: usize, _stride: usize, _tolerance: f64) -> Vec<usize> {
    todo!()
}
