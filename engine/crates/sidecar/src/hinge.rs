//! Folding hinges (see docs/folding-hinges): finding the walls that meet along a picked edge.

use crate::store::{Mesh, P3};

/// The stretch of the edge `a`-`b` that runs alongside `m`, within `tol` of its surface: the
/// longest unbroken run, as fractions (t0, t1) of the way from a to b, and the nearest `m` comes
/// to that run. None when no stretch of it does. A wall standing against another wall's inside
/// face is a wall's thickness from that wall's outside corner edge, so `tol` is about that.
/// The edge is sampled every quarter millimetre (at most 4000 samples) against the triangles
/// near it.
pub fn shared_run(m: &Mesh, a: P3, b: P3, tol: f64) -> Option<(f64, f64, f64)> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= 0.0 {
        return None;
    }
    let (lo, hi) = ((0..3).map(|k| a[k].min(b[k]) - tol).collect::<Vec<_>>(), (0..3).map(|k| a[k].max(b[k]) + tol).collect::<Vec<_>>());
    // only triangles whose box meets the edge's box can be within tol of it
    let near: Vec<[P3; 3]> = m.f.iter().map(|t| t.map(|i| m.v[i as usize])).filter(|t| {
        (0..3).all(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) <= hi[k] && t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) >= lo[k])
    }).collect();
    if near.is_empty() {
        return None;
    }
    let n = ((len / 0.25).ceil() as usize).clamp(8, 4000);
    let step = len / n as f64;
    let u = [d[0] / len, d[1] / len, d[2] / len];
    // the nearest `m` comes to each sample, counting only surface straight across from it (no
    // further along the edge than a sample step): past the end of a wall its corner is near, but
    // not beside the edge
    let beside = |s: f64, reach: f64| -> f64 {
        let p = [a[0] + d[0] * s, a[1] + d[1] * s, a[2] + d[2] * s];
        near.iter().filter_map(|t| {
            let q = closest_on_triangle(p, t[0], t[1], t[2]);
            let w = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let along = w[0] * u[0] + w[1] * u[1] + w[2] * u[2];
            (along.abs() <= reach).then(|| w[0] * w[0] + w[1] * w[1] + w[2] * w[2])
        }).fold(f64::INFINITY, f64::min).sqrt()
    };
    let dist: Vec<f64> = (0..=n).map(|i| beside(i as f64 / n as f64, step + 1e-9)).collect();
    let on: Vec<bool> = dist.iter().map(|&x| x <= tol).collect();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i <= n {
        if !on[i] {
            i += 1;
            continue;
        }
        let j0 = i;
        while i <= n && on[i] {
            i += 1;
        }
        if best.map_or(true, |(b0, b1)| i - 1 - j0 > b1 - b0) {
            best = Some((j0, i - 1));
        }
    }
    // each end of the run found exactly: halve the step between its last sample beside the wall
    // and the first one not, counting only surface square across from the point
    let exact = 1e-9 * len.max(1.0);
    let end = |inside: usize, outside: usize| -> f64 {
        // the coarse samples allow a step's slack: step back in until a sample is square beside it
        let back = |k: usize| if outside > inside { k - 1 } else { k + 1 };
        let (mut inside, mut outside) = (inside, outside);
        for _ in 0..4 {
            if beside(inside as f64 / n as f64, exact) <= tol || inside == 0 || inside == n {
                break;
            }
            outside = inside;
            inside = back(inside);
        }
        let (mut i, mut o) = (inside as f64 / n as f64, outside as f64 / n as f64);
        for _ in 0..40 {
            let m = 0.5 * (i + o);
            if beside(m, exact) <= tol { i = m } else { o = m }
        }
        i
    };
    best.filter(|(b0, b1)| b1 > b0).map(|(b0, b1)| {
        let gap = dist[b0..=b1].iter().copied().fold(f64::INFINITY, f64::min);
        let t0 = if b0 > 0 { end(b0, b0 - 1) } else { 0.0 };
        let t1 = if b1 < n { end(b1, b1 + 1) } else { 1.0 };
        (t0, t1, gap)
    })
}

/// The point of triangle a b c nearest p (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(p: P3, a: P3, b: P3, c: P3) -> P3 {
    let sub = |x: P3, y: P3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: P3, y: P3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let along = |o: P3, d: P3, s: f64| [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s];
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return along(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return along(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return along(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        return a;
    }
    let (v, w) = (vb / denom, vc / denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
}
