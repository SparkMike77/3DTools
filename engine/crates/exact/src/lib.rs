//! Exact geometry for the 3DTools mesh engine.
//!
//! The engine never decides anything about the geometry (which side, crossing or not, on an edge
//! or not) with a tolerance. Input coordinates are taken as the exact binary numbers they are,
//! constructed points are kept exactly (homogeneous, see [`point`]), and every predicate returns
//! the true sign. Floats appear only as a fast first try that defers when it cannot be sure.

pub mod dyadic;
pub mod interval;
pub mod point;

pub use dyadic::Dyadic;
pub use interval::Interval;
pub use point::{cmp_coord, orient2d, orient2d_exact, orient2d_filter, orient3d, orient3d_exact, Plane, Point, P3};
