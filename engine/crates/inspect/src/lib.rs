//! Measuring: best-fit primitives on meshes (click a surface, get the plane, cylinder, sphere or
//! cone it is, with its form error), splitting a mesh into such surfaces and snapping onto them
//! ("CAD-clean"), deviation between meshes, wall thickness, sections read as lines and arcs,
//! mirror symmetry, and tracing parts from flatbed scans and photos.
//!
//! Written from the textbook methods (least squares fits, region growing, marching squares);
//! no other program's source was used.

pub mod curve2d;
pub mod fit;
pub mod la;
pub mod measure;
pub mod mesh;
pub mod region;
pub mod remesh;
pub mod trace;

#[cfg(test)]
mod tests;
