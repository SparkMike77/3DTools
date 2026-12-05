//! Reads STEP (ISO 10303-21) files and turns their B-rep solids into watertight triangle meshes.
//!
//! ```no_run
//! let bytes = std::fs::read("part.step")?;
//! let mesh = stepfile::read_step(&bytes, &stepfile::Options::default())?;
//! let volume: f64 = mesh.solids.iter().map(|s| s.volume()).sum();
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Every returned solid is closed and consistently oriented, in millimetres, with assembly
//! placements applied. Input that cannot be meshed faithfully (an unsupported entity, an open
//! shell, a face that does not lay out in its parameter space) fails with an [`Error`]; no
//! approximate or partial result is returned.
#![forbid(unsafe_code)]

mod error;
mod features;
mod fxhash;
mod geom;
mod holes;
mod mesh;
mod model;
pub mod p21;
mod read;
mod rounds;

pub use error::Error;
pub use features::{Beside, Features, FlatFace, find_all_features, find_features, plane_axes};
pub use rounds::{Corner, Fillet, RoundEnd, RoundPath};
pub use holes::{End, Hole, find_all_holes, find_holes, square_to};
pub use read::{SolidMesh, StepMesh, read_step, read_step_solid, read_step_with_progress};

/// Tessellation tolerances.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Largest distance between the mesh and the exact surface, in millimetres.
    pub linear_deflection: f64,
    /// Largest angle between neighbouring mesh edges along a curve, in radians.
    pub angular_deflection: f64,
    /// Fail with [`Error::TriangleLimit`] above this many triangles.
    pub max_triangles: Option<usize>,
    /// How far apart, in millimetres, a face and the edges around it may lie before the file
    /// counts as broken. Real files are less exact than they claim: edges up to 0.02 mm off
    /// their faces in files that state 0.005 mm. Kept apart from the deflection, so a fine mesh
    /// does not refuse such files. The larger of the two applies.
    pub gap_tolerance: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            linear_deflection: 0.003,
            angular_deflection: 0.5,
            max_triangles: None,
            gap_tolerance: 0.05,
        }
    }
}

impl Options {
    /// The distance between a face and its edges that still counts as touching.
    pub(crate) fn gap(&self) -> f64 {
        self.gap_tolerance.max(self.linear_deflection)
    }
}

/// Intermediate stages, exposed for the crate's own tests; not a stable interface.
#[doc(hidden)]
pub mod internals {
    pub use crate::geom::{Curve, Nurbs1, Nurbs2, Surface, expand_knots};
    pub use crate::mesh::{FaceMesh, VRef, discretize_edge, edge_polylines, mesh_faces, tessellate_face};
    pub use crate::model::{
        Brep, Edge, Face, Frame, Instance, Loop, Model, P3, Part, Shell, Transform, Units,
        decode_brep, decode_curve, decode_model, decode_surface,
    };
}
