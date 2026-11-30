//! Solids built by stacking copies of an outline: twisted / tapered extrusion, a loft between two
//! outlines, a sweep along a closed path.
//!
//! Each is a series of stations: the same rings placed in 3D, joined station to station by walls.
//! Open series get a flat cap at each end; a sweep around a closed path joins its last station
//! back to its first. The result is turned outward by the sign of its volume afterwards, so how a
//! station maps the outline (mirrored or not) does not matter.

use crate::cap::cap;
use crate::profile::{area, union};
use crate::{has_area, merge, norm2, pairwise_sum, radians, P2, P3, Ring, Shape, Solid};

/// Join `stations` (the rings of one shape, `sizes` points each, in the same order at every
/// station). `caps` = (bottom, top) triangles over a station's points closes the ends; None joins
/// the last station back to the first.
pub fn build(stations: &[Vec<P3>], sizes: &[usize], caps: Option<(&[[u32; 3]], &[[u32; 3]])>, name: &str) -> Solid {
    let n: usize = sizes.iter().sum();
    let s = stations.len();
    let v: Vec<P3> = stations.iter().flatten().copied().collect();
    let mut ring_i = Vec::with_capacity(n);
    let mut ring_j = Vec::with_capacity(n);
    let mut start = 0;
    for &k in sizes {
        for m in 0..k {
            ring_i.push((start + m) as u32);
            ring_j.push((start + (m + 1) % k) as u32);
        }
        start += k;
    }
    let mut pairs: Vec<(usize, usize)> = (0..s.saturating_sub(1)).map(|k| (k, k + 1)).collect();
    if caps.is_none() {
        pairs.push((s - 1, 0));
    }
    let mut f: Vec<[u32; 3]> = Vec::new();
    for (a, b) in pairs {
        let (oa, ob) = ((a * n) as u32, (b * n) as u32);
        f.extend((0..n).map(|m| [ring_i[m] + oa, ring_j[m] + oa, ring_j[m] + ob]));
        f.extend((0..n).map(|m| [ring_i[m] + oa, ring_j[m] + ob, ring_i[m] + ob]));
    }
    if let Some((bottom, top)) = caps {
        f.extend(bottom.iter().map(|t| [t[2], t[1], t[0]]));
        let o = ((s - 1) * n) as u32;
        f.extend(top.iter().map(|t| [t[0] + o, t[1] + o, t[2] + o]));
    }
    // triangles that collapsed to a line (a ring shrunk to a point at an end) go
    f.retain(|t| has_area(&v, t));
    let mut m = Solid::new(v, f, name);
    if m.volume6() < 0.0 {
        m.flip();
    }
    m
}

fn bbox(shapes: &[Shape]) -> (P2, P2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for s in shapes {
        for p in &s.outer {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo, hi)
}

/// Extrude `height` mm while turning by `twist` degrees and scaling to `scale` at the top, both
/// about the centre of the shapes' bounding box (OpenSCAD's linear_extrude with twist and scale).
pub fn twisted_extrude(shapes: &[Shape], height: f64, twist: f64, scale: f64, name: &str) -> Result<Solid, String> {
    if height <= 0.0 {
        return Err("the height must be more than 0".into());
    }
    if !(scale > 0.0) {
        return Err("the top scale must be more than 0".into());
    }
    let mut shapes = union(shapes);
    if shapes.is_empty() {
        return Err("there is no filled outline to extrude".into());
    }
    let (lo, hi) = bbox(&shapes);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let steps = ((twist.abs() / 4.0).ceil() as usize).max(1);   // a station every 4 degrees of turn
    if twist != 0.0 {
        // long straight edges twist into curved walls: give them points to bend at
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        shapes = shapes.iter().map(|s| Shape::new(split_edges(&s.outer, size / 40.0), s.holes.iter().map(|h| split_edges(h, size / 40.0)).collect())).collect();
    }
    let mut out = Vec::new();
    for s in &shapes {
        let rings = s.rings();
        let sizes: Vec<usize> = rings.iter().map(Vec::len).collect();
        let flat: Vec<P2> = rings.iter().flatten().map(|p| [p[0] - c[0], p[1] - c[1]]).collect();
        let mut stations = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let a = radians(twist * t);
            let sc = 1.0 + (scale - 1.0) * t;
            let (co, si) = (a.cos(), a.sin());
            stations.push(flat.iter().map(|p| [(p[0] * co + p[1] * -si) * sc + c[0], (p[0] * si + p[1] * co) * sc + c[1], height * t]).collect::<Vec<P3>>());
        }
        let cp = cap(&rings)?;
        out.push(build(&stations, &sizes, Some((&cp, &cp)), name));
    }
    Ok(merge(out, name))
}

/// Extrude `height` mm while turning about `centre` by `turn(t)` degrees at each fraction t of
/// the height (0 at the bottom): a helical gear turns steadily, a herringbone one out and back.
/// `steps` stations (at least 1) are spread evenly up the height.
pub fn turning_extrude(shapes: &[Shape], height: f64, turn: &dyn Fn(f64) -> f64, steps: usize, centre: P2, name: &str) -> Result<Solid, String> {
    if height <= 0.0 {
        return Err("the height must be more than 0".into());
    }
    let mut shapes = union(shapes);
    if shapes.is_empty() {
        return Err("there is no filled outline to extrude".into());
    }
    let steps = steps.max(1);
    if steps > 1 {
        let (lo, hi) = bbox(&shapes);
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        shapes = shapes.iter().map(|s| Shape::new(split_edges(&s.outer, size / 40.0), s.holes.iter().map(|h| split_edges(h, size / 40.0)).collect())).collect();
    }
    let c = centre;
    let mut out = Vec::new();
    for s in &shapes {
        let rings = s.rings();
        let sizes: Vec<usize> = rings.iter().map(Vec::len).collect();
        let flat: Vec<P2> = rings.iter().flatten().map(|p| [p[0] - c[0], p[1] - c[1]]).collect();
        let stations: Vec<Vec<P3>> = (0..=steps).map(|k| {
            let t = k as f64 / steps as f64;
            let a = radians(turn(t));
            let (co, si) = (a.cos(), a.sin());
            flat.iter().map(|p| [p[0] * co - p[1] * si + c[0], p[0] * si + p[1] * co + c[1], height * t]).collect()
        }).collect();
        let cp = cap(&rings)?;
        out.push(build(&stations, &sizes, Some((&cp, &cp)), name));
    }
    Ok(merge(out, name))
}

/// `ring` with edges longer than `longest` split evenly.
fn split_edges(ring: &[P2], longest: f64) -> Ring {
    let n = ring.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let m = ((norm2(d) / longest).ceil() as usize).max(1);
        for k in 0..m {
            let t = k as f64 / m as f64;
            out.push([p[0] + d[0] * t, p[1] + d[1] * t]);
        }
    }
    out
}

/// `n` points around `ring`, spread by length, every corner of the ring among them.
fn resample(ring: &[P2], n: usize) -> Ring {
    let len = ring.len();
    let seg: Vec<f64> = (0..len).map(|i| {
        let q = ring[(i + 1) % len];
        norm2([q[0] - ring[i][0], q[1] - ring[i][1]])
    }).collect();
    let total = pairwise_sum(&seg);
    let mut k: Vec<i64> = seg.iter().map(|s| ((s / total * n as f64).round_ties_even() as i64).max(1)).collect();
    loop {
        let sum: i64 = k.iter().sum();
        if sum == n as i64 {
            break;
        }
        // hand the rounding difference to (or take it from) the longest edges
        let pick = |score: &dyn Fn(usize) -> f64| {
            let mut best = 0;
            for i in 1..len {
                if score(i) > score(best) {
                    best = i;
                }
            }
            best
        };
        if sum < n as i64 {
            let i = pick(&|i| seg[i] / k[i] as f64);
            k[i] += 1;
        } else {
            let i = pick(&|i| if k[i] > 1 { seg[i] / ((k[i] - 1).max(1) as f64) } else { -1.0 });
            k[i] -= 1;
        }
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..len {
        let (p, q) = (ring[i], ring[(i + 1) % len]);
        for j in 0..k[i] {
            let t = j as f64 / k[i] as f64;
            out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    out
}

fn single_outline(shapes: &[Shape], what: &str) -> Result<Ring, String> {
    let s = union(shapes);
    if s.len() != 1 || !s[0].holes.is_empty() {
        return Err(format!("the {what} must be one outline without holes"));
    }
    let mut o = s[0].outer.clone();
    if area(&o) <= 0.0 {
        o.reverse();
    }
    Ok(o)
}

fn mean(r: &[P2]) -> P2 {
    let xs: Vec<f64> = r.iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = r.iter().map(|p| p[1]).collect();
    [pairwise_sum(&xs) / r.len() as f64, pairwise_sum(&ys) / r.len() as f64]
}

/// A solid from the `bottom` outline on the plate to the `top` outline `height` mm above it, each
/// where it is on the plate, the sides straight between them.
pub fn loft(bottom: &[Shape], top: &[Shape], height: f64, name: &str) -> Result<Solid, String> {
    if height <= 0.0 {
        return Err("the height must be more than 0".into());
    }
    let a = single_outline(bottom, "bottom shape")?;
    let b = single_outline(top, "top shape")?;
    let n = a.len().max(b.len()).max(128);
    let (a, b) = (resample(&a, n), resample(&b, n));
    // start the top ring where it best matches the bottom one (both seen from their own centres)
    let (ma, mb) = (mean(&a), mean(&b));
    let ra: Vec<P2> = a.iter().map(|p| [p[0] - ma[0], p[1] - ma[1]]).collect();
    let rb: Vec<P2> = b.iter().map(|p| [p[0] - mb[0], p[1] - mb[1]]).collect();
    let mut shift = 0;
    let mut best = f64::INFINITY;
    let mut terms = vec![0.0; 2 * n];
    for s in 0..n {
        for i in 0..n {
            let q = rb[(i + s) % n];
            terms[2 * i] = (q[0] - ra[i][0]).powi(2);
            terms[2 * i + 1] = (q[1] - ra[i][1]).powi(2);
        }
        let d = pairwise_sum(&terms);
        if d < best {
            best = d;
            shift = s;
        }
    }
    let b: Ring = (0..n).map(|i| b[(i + shift) % n]).collect();
    let stations = vec![a.iter().map(|p| [p[0], p[1], 0.0]).collect::<Vec<P3>>(), b.iter().map(|p| [p[0], p[1], height]).collect()];
    let (ca, cb) = (cap(&[a])?, cap(&[b])?);
    Ok(build(&stations, &[n], Some((&ca, &cb)), name))
}

/// `profile` carried around the closed outline of `path`, standing upright on the plate: the
/// profile's X runs outward from the path, its Y becomes height, its bounding box centred on the
/// path. Corners of the path are mitred, like a picture frame.
pub fn sweep(profile: &[Shape], path: &[Shape], name: &str) -> Result<Solid, String> {
    let lp = single_outline(path, "path")?;
    let shapes = union(profile);
    if shapes.is_empty() {
        return Err("there is no filled profile to sweep".into());
    }
    let (lo, hi) = bbox(&shapes);
    let (cx, y0) = ((lo[0] + hi[0]) / 2.0, lo[1]);
    let n = lp.len();
    let unit = |d: P2| {
        let l = norm2(d);
        [d[0] / l, d[1] / l]
    };
    let mut normal = Vec::with_capacity(n);
    let mut miter = Vec::with_capacity(n);
    for i in 0..n {
        let (p, q, r) = (lp[(i + n - 1) % n], lp[i], lp[(i + 1) % n]);
        let din = unit([q[0] - p[0], q[1] - p[1]]);
        let dout = unit([r[0] - q[0], r[1] - q[1]]);
        let t = unit([din[0] + dout[0], din[1] + dout[1]]);
        let nrm = [t[1], -t[0]];   // outward for an anticlockwise loop
        let m = 1.0 / (nrm[0] * din[1] + nrm[1] * -din[0]);
        normal.push(nrm);
        miter.push(m);
    }
    if miter.iter().any(|&m| m > 20.0) {
        return Err("the path turns back on itself too sharply to sweep around".into());
    }
    let mut out = Vec::new();
    for s in &shapes {
        let rings = s.rings();
        let sizes: Vec<usize> = rings.iter().map(Vec::len).collect();
        let flat: Vec<P2> = rings.iter().flatten().copied().collect();
        let stations: Vec<Vec<P3>> = (0..n).map(|i| {
            let (q, nrm, m) = (lp[i], normal[i], miter[i]);
            flat.iter().map(|p| {
                let u = (p[0] - cx) * m;
                [q[0] + u * nrm[0], q[1] + u * nrm[1], p[1] - y0]
            }).collect()
        }).collect();
        out.push(build(&stations, &sizes, None, name));
    }
    Ok(merge(out, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Shape {
        Shape::new(vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]], vec![])
    }

    #[test]
    fn a_twisted_square_keeps_its_volume() {
        let m = twisted_extrude(&[square(10.0)], 20.0, 90.0, 1.0, "t").unwrap();
        let vol = m.volume6() / 6.0;
        assert!((vol - 2000.0).abs() / 2000.0 < 0.02, "{vol}");
    }

    #[test]
    fn a_loft_from_square_to_square_is_a_prism() {
        let m = loft(&[square(10.0)], &[square(10.0)], 5.0, "t").unwrap();
        assert!((m.volume6() / 6.0 - 500.0).abs() < 1e-6);
    }
}
