//! Tessellation of B-rep solids.

mod cdt;
mod check;
mod edges;
mod face;
mod param;
mod seam;
mod solid;

pub(crate) use check::{closed_oriented, signed_volume};
pub use edges::discretize_edge;
pub use face::{FaceMesh, VRef, tessellate_face};
pub(crate) use solid::{LocalMesh, mesh_brep, triangle_area};
pub use solid::{edge_polylines, mesh_faces};
