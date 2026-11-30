//! Spinning a flat outline around an axis in its own plane (a lathe).
//!
//! The outline is measured in (r, h): distance from the axis, and position along it. Any part on
//! the far side of the axis is folded over onto the near side (spinning both would make the same
//! solid twice over). Points on the axis stay single vertices, so the solid closes there without
//! slivers. Less than a full turn adds a flat face at each end.

use crate::profile::{boolean, restore_skipped, signed2, union, Op, TOL};
use crate::{cross, det, radians, P2, P3, Shape, Solid};

const BIG: f64 = 1e6;   // mm: a half-plane

/// The part of `shapes` with r * sign >= 0, mirrored onto r >= 0.
fn half(shapes: &[Shape], sign: f64) -> Vec<Shape> {
    let side = Shape::new(vec![[0.0, -BIG], [sign * BIG, -BIG], [sign * BIG, BIG], [0.0, BIG]], vec![]);
    let part = boolean(shapes, &[side], Op::Intersect, TOL);
    if sign > 0.0 {
        return part;
    }
    let m = |r: &Vec<P2>| r.iter().map(|p| [-p[0], p[1]]).collect::<Vec<P2>>();
    part.iter().map(|s| Shape::new(m(&s.outer), s.holes.iter().map(m).collect())).collect()
}

/// Spin `shapes` (on the plate) around the line through `axis_point` along `axis_dir` by `angle`
/// degrees, in `segments` steps per full turn. `upright`: stand the result on the plate with the
/// axis vertical, where the outline was; otherwise the exact solid around the line on the plate.
pub fn revolve(shapes: &[Shape], axis_point: P2, axis_dir: P2, angle: f64, segments: usize, upright: bool, name: &str) -> Result<Solid, String> {
    if !(angle > 0.0 && angle <= 360.0) {
        return Err("the angle must be more than 0 and at most 360 degrees".into());
    }
    let a = axis_point;
    let l = (axis_dir[0] * axis_dir[0] + axis_dir[1] * axis_dir[1]).sqrt();
    if !(l > 0.0) {
        return Err("the axis needs a direction".into());
    }
    let d = [axis_dir[0] / l, axis_dir[1] / l];
    let perp = [d[1], -d[0]];   // r grows to the right of the axis direction
    let rh = |r: &Vec<P2>| r.iter().map(|p| {
        let q = [p[0] - a[0], p[1] - a[1]];
        [q[0] * perp[0] + q[1] * perp[1], q[0] * d[0] + q[1] * d[1]]
    }).collect::<Vec<P2>>();
    let local: Vec<Shape> = shapes.iter().map(|s| Shape::new(rh(&s.outer), s.holes.iter().map(rh).collect())).collect();
    let mut both = half(&local, 1.0);
    both.extend(half(&local, -1.0));
    let profile = union(&both);
    if profile.is_empty() {
        return Err("there is no filled outline to revolve".into());
    }
    if profile.iter().map(|s| s.outer.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max)).fold(f64::NEG_INFINITY, f64::max) <= 1e-6 {
        return Err("the outline lies on the axis, so it has no volume to sweep".into());
    }

    let full = angle >= 360.0 - 1e-9;
    let n = ((segments as f64 * angle / 360.0).ceil() as usize).max(3);
    let steps = if full { n } else { n + 1 };
    let phi: Vec<f64> = (0..steps).map(|k| radians(angle) * k as f64 / n as f64).collect();
    let (cphi, sphi): (Vec<f64>, Vec<f64>) = phi.iter().map(|p| (p.cos(), p.sin())).unzip();

    let mut v: Vec<P3> = Vec::new();
    let mut f: Vec<[u32; 3]> = Vec::new();
    for s in &profile {
        let rings = s.rings();
        let pts: Vec<P2> = rings.iter().flatten().copied().collect();
        let np = pts.len();
        // ids[k * steps + s]: the vertex of outline point k at step s (one shared vertex on the axis)
        let mut ids = vec![0u32; np * steps];
        let on: Vec<bool> = pts.iter().map(|p| p[0].max(0.0) <= 1e-9).collect();
        for k in 0..np {
            if on[k] {
                let id = v.len() as u32;
                v.push([0.0, 0.0, pts[k][1]]);
                ids[k * steps..(k + 1) * steps].iter_mut().for_each(|x| *x = id);
            }
        }
        for k in 0..np {
            if !on[k] {
                let (r, h) = (pts[k][0].max(0.0), pts[k][1]);
                for st in 0..steps {
                    ids[k * steps + st] = v.len() as u32;
                    v.push([r * cphi[st], r * sphi[st], h]);
                }
            }
        }
        let mut start = 0;
        for ring in &rings {
            let len = ring.len();
            let mut a_tris = Vec::new();
            let mut b_tris = Vec::new();
            for m in 0..len {
                let (k, k2) = (start + m, start + (m + 1) % len);
                for st in 0..n {
                    let s2 = (st + 1) % steps;
                    let (p0, q0) = (ids[k * steps + st], ids[k2 * steps + st]);
                    let (p1, q1) = (ids[k * steps + s2], ids[k2 * steps + s2]);
                    a_tris.push([p0, q0, q1]);
                    b_tris.push([p0, q1, p1]);
                }
            }
            f.extend(a_tris);
            f.extend(b_tris);
            start += len;
        }
        if !full {
            // flat ends
            let mut tri = flat::triangulate(&rings)?;
            for t in &mut tri {
                if !(signed2(&pts, t) > 0.0) {
                    t.reverse();
                }
            }
            let sizes: Vec<usize> = rings.iter().map(Vec::len).collect();
            let tri = restore_skipped(tri, &sizes)?;
            f.extend(tri.iter().map(|t| [ids[t[2] as usize * steps], ids[t[1] as usize * steps], ids[t[0] as usize * steps]]));
            f.extend(tri.iter().map(|t| [ids[t[0] as usize * steps + steps - 1], ids[t[1] as usize * steps + steps - 1], ids[t[2] as usize * steps + steps - 1]]));
        }
    }
    f.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);

    // into the world; the local frame has x along r at angle 0 and z along the axis
    let w: Vec<P3> = if upright {
        let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
        let mid = (lo + hi) / 2.0;
        let base = [a[0] + d[0] * mid, a[1] + d[1] * mid];
        let (e1, e2) = ([perp[0], perp[1]], [-perp[1], perp[0]]);
        v.iter().map(|p| [p[0] * e1[0] + p[1] * e2[0] + base[0], p[0] * e1[1] + p[1] * e2[1] + base[1], p[2] - lo]).collect()
    } else {
        let e1 = [perp[0], perp[1], 0.0];
        let dd = [d[0], d[1], 0.0];
        let e2 = cross(dd, e1);
        v.iter().map(|p| {
            let base = [a[0], a[1], 0.0];
            let mut q = [0.0; 3];
            for k in 0..3 {
                q[k] = base[k] + p[0] * e1[k] + p[1] * e2[k] + p[2] * dd[k];
            }
            q
        }).collect()
    };
    let vol: f64 = f.iter().map(|t| det(w[t[0] as usize], w[t[1] as usize], w[t[2] as usize])).sum();
    if vol < 0.0 {
        f.iter_mut().for_each(|t| t.swap(0, 2));
    }
    Ok(Solid::new(w, f, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_beside_the_axis_spins_into_a_ring() {
        let s = Shape::new(vec![[5.0, 0.0], [10.0, 0.0], [10.0, 4.0], [5.0, 4.0]], vec![]);
        let m = revolve(&[s], [0.0, 0.0], [0.0, 1.0], 360.0, 256, true, "t").unwrap();
        let exact = std::f64::consts::PI * (100.0 - 25.0) * 4.0;
        assert!(((m.volume6() / 6.0) - exact).abs() / exact < 0.002);
    }

    #[test]
    fn a_half_turn_is_closed_at_its_ends() {
        let s = Shape::new(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]], vec![]);
        let m = revolve(&[s], [0.0, 0.0], [0.0, 1.0], 180.0, 64, true, "t").unwrap();
        assert!(m.volume6() > 0.0);
        let c = check::diagnose(&m.v, &m.f, None);
        assert!(c.valid(), "{c:?}");
    }
}
