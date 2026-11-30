//! Closed, outward-facing primitive solids, centred on the origin (Z up, millimetres).

use std::f64::consts::PI;

use crate::profile::{fill, solid, Fill, TOL};
use crate::{P2, P3, Solid};

pub fn cube(x: f64, y: f64, z: f64) -> Solid {
    let c = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
    let v = c.iter().map(|p| [(p[0] - 0.5) * x, (p[1] - 0.5) * y, (p[2] - 0.5) * z]).collect();
    let f = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    Solid::new(v, f, "Cube")
}

fn angles(n: usize) -> Vec<f64> {
    (0..n).map(|k| 2.0 * PI * k as f64 / n as f64).collect()
}

/// A frustum when `top_radius` differs from `radius`; a cone when it is 0.
pub fn cylinder(radius: f64, height: f64, segments: usize, top_radius: Option<f64>, name: &str) -> Solid {
    let top_r = top_radius.unwrap_or(radius);
    let s = segments as u32;
    let ring: Vec<P2> = angles(segments).iter().map(|t| [t.cos(), t.sin()]).collect();
    let h = height / 2.0;
    let mut v: Vec<P3> = ring.iter().map(|p| [p[0] * radius, p[1] * radius, -h]).collect();
    v.push([0.0, 0.0, -h]);
    let mut f: Vec<[u32; 3]> = (0..s).map(|j| [s, (j + 1) % s, j]).collect();
    if top_r > 0.0 {
        let top = s + 1;
        v.extend(ring.iter().map(|p| [p[0] * top_r, p[1] * top_r, h]));
        v.push([0.0, 0.0, h]);
        let top_c = 2 * s + 1;
        f.extend((0..s).map(|j| [j, (j + 1) % s, top + (j + 1) % s]));
        f.extend((0..s).map(|j| [j, top + (j + 1) % s, top + j]));
        f.extend((0..s).map(|j| [top_c, top + j, top + (j + 1) % s]));
    } else {
        v.push([0.0, 0.0, h]);
        f.extend((0..s).map(|j| [j, (j + 1) % s, s + 1]));
    }
    Solid::new(v, f, name)
}

pub fn cone(radius: f64, height: f64, segments: usize) -> Solid {
    cylinder(radius, height, segments, Some(0.0), "Cone")
}

pub fn sphere(radius: f64, segments: usize) -> Solid {
    let rings = (segments / 2).max(2);
    let s = segments as u32;
    let th = angles(segments);
    let mut v: Vec<P3> = vec![[0.0, 0.0, radius]];
    for i in 1..rings {
        let p = PI * i as f64 / rings as f64;
        for t in &th {
            v.push([p.sin() * t.cos() * radius, p.sin() * t.sin() * radius, p.cos() * radius]);
        }
    }
    v.push([0.0, 0.0, -radius]);
    let ring = |i: u32, j: u32| 1 + (i - 1) * s + j % s;
    let mut f: Vec<[u32; 3]> = (0..s).map(|j| [0, ring(1, j), ring(1, j + 1)]).collect();
    for i in 1..rings as u32 - 1 {
        f.extend((0..s).map(|j| [ring(i, j), ring(i + 1, j), ring(i + 1, j + 1)]));
        f.extend((0..s).map(|j| [ring(i, j), ring(i + 1, j + 1), ring(i, j + 1)]));
    }
    let south = v.len() as u32 - 1;
    let last = rings as u32 - 1;
    f.extend((0..s).map(|j| [south, ring(last, j + 1), ring(last, j)]));
    Solid::new(v, f, "Sphere")
}

pub fn torus(radius: f64, tube: f64, segments: usize, sides: usize) -> Solid {
    let (us, vs) = (angles(segments), angles(sides));
    let mut v = Vec::with_capacity(segments * sides);
    for u in &us {
        for w in &vs {
            let r = radius + tube * w.cos();
            v.push([r * u.cos(), r * u.sin(), tube * w.sin()]);
        }
    }
    let (sg, sd) = (segments as u32, sides as u32);
    let idx = |a: u32, b: u32| (a % sg) * sd + b % sd;
    let mut f = Vec::with_capacity(2 * segments * sides);
    for i in 0..sg {
        for j in 0..sd {
            f.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
        }
    }
    for i in 0..sg {
        for j in 0..sd {
            f.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    Solid::new(v, f, "Torus")
}

/// A box with every edge and corner rounded to `radius` (at most half the smallest side): the
/// hull of a sphere in each corner.
pub fn rounded_box(x: f64, y: f64, z: f64, radius: f64, segments: usize) -> Result<Solid, String> {
    let r = radius.max(0.0).min(x.min(y).min(z) / 2.0);
    if r <= 0.0 {
        let mut b = cube(x, y, z);
        b.name = "Rounded box".into();
        return Ok(b);
    }
    let ball = sphere(r, segments).v;
    let mut pts = Vec::with_capacity(8 * ball.len());
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let c = [sx * (x / 2.0 - r), sy * (y / 2.0 - r), sz * (z / 2.0 - r)];
                pts.extend(ball.iter().map(|p| [p[0] + c[0], p[1] + c[1], p[2] + c[2]]));
            }
        }
    }
    convex_hull(&pts, "Rounded box")
}

/// A round tube: outer `diameter`, `wall` thick, open at both ends.
pub fn tube(diameter: f64, wall: f64, height: f64, segments: usize) -> Result<Solid, String> {
    let r = diameter / 2.0;
    if !(0.0 < wall && wall < r) {
        return Err("the wall must be thinner than half the diameter".into());
    }
    let ring: Vec<P2> = angles(segments).iter().map(|t| [t.cos(), t.sin()]).collect();
    let outer: Vec<P2> = ring.iter().map(|p| [p[0] * r, p[1] * r]).collect();
    let inner: Vec<P2> = ring.iter().rev().map(|p| [p[0] * (r - wall), p[1] * (r - wall)]).collect();
    let mut m = solid(&fill(&[outer, inner], Fill::NonZero, TOL), height, "Tube")?;
    m.v.iter_mut().for_each(|p| p[2] -= height / 2.0);
    Ok(m)
}

/// The smallest convex solid around `points` (OpenSCAD's hull), every face turned outward.
pub fn convex_hull(points: &[P3], name: &str) -> Result<Solid, String> {
    let tri = spatial::hull::hull3d(points).map_err(|_| "the points are flat or in a line: there is no solid around them".to_string())?;
    let mut used: Vec<u32> = tri.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let mut remap = fixedhash::HashMap::with_capacity_and_hasher(used.len(), Default::default());
    for (k, &i) in used.iter().enumerate() {
        remap.insert(i, k as u32);
    }
    let v = used.iter().map(|&i| points[i as usize]).collect();
    let f = tri.iter().map(|t| [remap[&t[0]], remap[&t[1]], remap[&t[2]]]).collect();
    Ok(Solid::new(v, f, name))
}

/// The convex outline around 2D `points`, anticlockwise.
pub fn convex_hull_2d(points: &[P2]) -> Result<Vec<P2>, String> {
    let idx = spatial::hull::hull2d(points).map_err(|_| "the shapes are in a line: there is no outline around them".to_string())?;
    Ok(idx.iter().map(|&i| points[i as usize]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(m: &Solid) {
        let c = check::diagnose(&m.v, &m.f, None);
        assert!(c.valid(), "{}: {c:?}", m.name);
        assert!(m.volume6() > 0.0, "{} faces inward", m.name);
    }

    #[test]
    fn every_primitive_is_a_closed_outward_solid() {
        valid(&cube(10.0, 20.0, 30.0));
        valid(&cylinder(10.0, 20.0, 64, None, "Cylinder"));
        valid(&cone(10.0, 20.0, 64));
        valid(&sphere(10.0, 64));
        valid(&torus(15.0, 5.0, 64, 32));
        valid(&rounded_box(20.0, 20.0, 20.0, 3.0, 32).unwrap());
        valid(&tube(20.0, 2.0, 20.0, 96).unwrap());
    }
}
