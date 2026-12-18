// manifold_shape.rs — shape-producing constructors on Manifold: primitives
// (tetrahedron, cube, cylinder, sphere, extrude, revolve), convex hulls,
// SDF level sets, Minkowski sums and 2D cross-section helpers.
//
// Extracted from manifold.rs for file size management; a child module of
// `manifold` so these methods keep access to the private `imp` field and
// callers keep the same `Manifold::cube(...)` paths. Ports the corresponding
// static constructors of C++ Manifold (constructors.cpp, sdf.cpp,
// quickhull.cpp, minkowski.cpp).

use super::Manifold;
use crate::constructors;
use crate::impl_mesh::ManifoldImpl;
use crate::linalg::{
    mat4_to_mat3x4, normalize, scaling_matrix, translation_matrix, Mat3x4, Vec2, Vec3,
};
use crate::math;
use crate::types::{Error, Polygons};

impl Manifold {
    pub fn tetrahedron() -> Self {
        Self::from_impl(ManifoldImpl::tetrahedron(&Mat3x4::identity()))
    }

    pub fn cube(size: Vec3, center: bool) -> Self {
        if size.x < 0.0 || size.y < 0.0 || size.z < 0.0 || crate::linalg::length(size) == 0.0 {
            return Self::make_empty(crate::types::Error::InvalidConstruction);
        }
        let translation = if center {
            translation_matrix(-size * 0.5)
        } else {
            translation_matrix(Vec3::new(0.0, 0.0, 0.0))
        };
        let transform = mat4_to_mat3x4(translation * scaling_matrix(size));
        Self::from_impl(ManifoldImpl::cube(&transform))
    }

    pub fn cylinder(
        height: f64,
        radius_low: f64,
        radius_high: f64,
        circular_segments: i32,
    ) -> Self {
        Self::cylinder_centered(height, radius_low, radius_high, circular_segments, false)
    }

    pub fn cylinder_centered(
        height: f64,
        radius_low: f64,
        radius_high: f64,
        circular_segments: i32,
        center: bool,
    ) -> Self {
        if height <= 0.0 || radius_low < 0.0 {
            return Self::make_empty(crate::types::Error::InvalidConstruction);
        }
        if radius_low == 0.0 && radius_high <= 0.0 {
            return Self::make_empty(crate::types::Error::InvalidConstruction);
        }
        Self::from_impl(constructors::cylinder(
            height,
            radius_low,
            radius_high,
            circular_segments,
            center,
        ))
    }


    pub fn extrude(
        cross_section: &Polygons,
        height: f64,
        n_divisions: i32,
        twist_degrees: f64,
        scale_top: Vec2,
    ) -> Self {
        if cross_section.is_empty() || height <= 0.0 {
            return Self::make_empty(crate::types::Error::InvalidConstruction);
        }
        Self::from_impl(constructors::extrude(
            cross_section,
            height,
            n_divisions,
            twist_degrees,
            scale_top,
        ))
    }

    pub fn revolve(cross_section: &Polygons, circular_segments: i32, revolve_degrees: f64) -> Self {
        if cross_section.is_empty() {
            return Self::make_empty(crate::types::Error::InvalidConstruction);
        }
        Self::from_impl(constructors::revolve(
            cross_section,
            circular_segments,
            revolve_degrees,
        ))
    }

}
