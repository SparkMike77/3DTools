//! What the Python engine took from SciPy, written for the compiled engine: a k-d tree (nearest
//! point within a bound, every pair within a distance, every point within a distance of another),
//! connected parts and breadth-first trees of a graph, convex hulls (quickhull in 3D with exact
//! predicates, monotone chain in 2D), and the harmonic fill (each unknown the mean of its
//! neighbours) solved by conjugate gradients.

pub mod graph;
pub mod hull;
pub mod kdtree;
pub mod solve;

#[cfg(test)]
mod tests;
