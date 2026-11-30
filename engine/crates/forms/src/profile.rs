//! Flat outlines: tidying rings, resolving them in 2D, and extruding the result.

use crate::{norm2, pairwise_sum, P2, P3, Ring, Shape, Solid};

/// Signed area: positive when anticlockwise.
pub fn area(r: &[P2]) -> f64 {
    let n = r.len();
    let terms: Vec<f64> = (0..n).map(|i| {
        let j = (i + 1) % n;
        r[i][0] * r[j][1] - r[j][0] * r[i][1]
    }).collect();
    0.5 * pairwise_sum(&terms)
}

fn dist(a: P2, b: P2) -> f64 {
    norm2([a[0] - b[0], a[1] - b[1]])
}

/// The ring without its closing duplicate, repeated points and straight-through points; None if
/// nothing with area is left.
pub fn clean(ring: &[P2], tol: f64) -> Option<Ring> {
    let mut r: Ring = ring.to_vec();
    if r.len() > 1 && dist(r[0], r[r.len() - 1]) <= tol {
        r.pop();
    }
    if r.len() < 3 {
        return None;
    }
    let mut kept = vec![r[0]];
    for i in 1..r.len() {
        if dist(r[i], r[i - 1]) > tol {
            kept.push(r[i]);
        }
    }
    r = kept;
    if r.len() > 1 && dist(r[0], r[r.len() - 1]) <= tol {
        r.pop();
    }
    for _ in 0..3 {
        // removing a point can make its neighbour straight
        if r.len() < 3 {
            return None;
        }
        let n = r.len();
        let straight: Vec<bool> = (0..n).map(|i| {
            let (p, q, s) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            let a = [q[0] - p[0], q[1] - p[1]];
            let b = [s[0] - q[0], s[1] - q[1]];
            let cross = a[0] * b[1] - a[1] * b[0];
            // hairpin turns are real corners: only points carried straight on go
            cross.abs() <= tol * (norm2(a) + norm2(b)) * 1e-3 && a[0] * b[0] + a[1] * b[1] > 0.0
        }).collect();
        if !straight.iter().any(|&s| s) {
            break;
        }
        r = r.iter().zip(&straight).filter(|(_, s)| !**s).map(|(p, _)| *p).collect();
    }
    if r.len() < 3 || area(&r).abs() <= tol * tol {
        return None;
    }
    Some(r)
}

/// Douglas-Peucker on a closed ring, split at the point farthest from its first.
pub fn simplify(ring: &[P2], tol: f64) -> Ring {
    if ring.len() < 8 || tol <= 0.0 {
        return ring.to_vec();
    }
    let mut far = 0;
    let mut best = f64::NEG_INFINITY;
    for (i, p) in ring.iter().enumerate() {
        let d = dist(*p, ring[0]);
        if d > best {
            best = d;
            far = i;
        }
    }
    let dp = |pts: &[P2]| -> Ring {
        let n = pts.len();
        let mut keep = vec![false; n];
        keep[0] = true;
        keep[n - 1] = true;
        let mut stack = vec![(0usize, n - 1)];
        while let Some((i, j)) = stack.pop() {
            if j <= i + 1 {
                continue;
            }
            let d = [pts[j][0] - pts[i][0], pts[j][1] - pts[i][1]];
            let l = d[0].hypot(d[1]);
            let mut k = 0;
            let mut top = f64::NEG_INFINITY;
            for m in i + 1..j {
                let s = [pts[m][0] - pts[i][0], pts[m][1] - pts[i][1]];
                let dd = if l > 0.0 { (d[0] * s[1] - d[1] * s[0]).abs() / l } else { norm2(s) };
                if dd > top {
                    top = dd;
                    k = m - i - 1;
                }
            }
            if top > tol {
                keep[i + 1 + k] = true;
                stack.push((i, i + 1 + k));
                stack.push((i + 1 + k, j));
            }
        }
        pts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
    };
    let a = dp(&ring[..=far]);
    let mut tail: Ring = ring[far..].to_vec();
    tail.push(ring[0]);
    let b = dp(&tail);
    let out: Ring = a[..a.len() - 1].iter().chain(&b[..b.len() - 1]).copied().collect();
    if out.len() >= 3 { out } else { ring.to_vec() }
}

pub use flat::Fill;

fn grid(rings: &[Ring]) -> Vec<flat::Ring> {
    rings.iter().map(|r| r.iter().map(|p| flat::to_grid(*p)).collect()).collect()
}

fn shapes_of(found: Vec<flat::Shape>, tol: f64) -> Vec<Shape> {
    let mut out = Vec::new();
    for s in found {
        let rings: Vec<Ring> = s.iter().map(|r| r.iter().map(|p| flat::from_grid(*p)).collect()).collect();
        let Some(mut outer) = clean(&rings[0], tol) else { continue };
        if area(&outer) <= 0.0 {
            outer.reverse();
        }
        let holes = rings[1..].iter().filter_map(|h| clean(h, tol)).map(|mut h| {
            if area(&h) >= 0.0 {
                h.reverse();
            }
            h
        }).collect();
        out.push(Shape::new(outer, holes));
    }
    out
}

/// The rings of `shapes`, outer ones anticlockwise and holes clockwise.
pub fn oriented(shapes: &[Shape]) -> Vec<Ring> {
    let mut out = Vec::new();
    for s in shapes {
        let mut o = s.outer.clone();
        if area(&o) <= 0.0 {
            o.reverse();
        }
        out.push(o);
        for h in &s.holes {
            let mut h = h.clone();
            if area(&h) >= 0.0 {
                h.reverse();
            }
            out.push(h);
        }
    }
    out
}

/// The filled area of `rings` under a fill rule, as disjoint shapes.
pub fn fill(rings: &[Ring], rule: Fill, tol: f64) -> Vec<Shape> {
    let rings: Vec<Ring> = rings.iter().filter(|r| r.len() >= 3).cloned().collect();
    if rings.is_empty() {
        return Vec::new();
    }
    shapes_of(flat::fill(&grid(&rings), rule), tol)
}

pub const TOL: f64 = 1e-6;

/// Shapes that overlap or touch merged into disjoint ones.
pub fn union(shapes: &[Shape]) -> Vec<Shape> {
    fill(&oriented(shapes), Fill::NonZero, TOL)
}

pub use flat::Op;

/// Union, intersection or difference (a minus b) of two sets of shapes.
pub fn boolean(a: &[Shape], b: &[Shape], op: Op, tol: f64) -> Vec<Shape> {
    let (pa, pb) = (oriented(a), oriented(b));
    if pa.is_empty() {
        return if op == Op::Union { union(b) } else { Vec::new() };
    }
    shapes_of(flat::boolean(&grid(&pa), &grid(&pb), op), tol)
}

/// Shapes grown outward by `delta` mm (shrunk when negative), round where they grow.
pub fn offset(shapes: &[Shape], delta: f64, tol: f64) -> Result<Vec<Shape>, String> {
    let rings = oriented(shapes);
    if rings.is_empty() || delta == 0.0 {
        return Ok(union(shapes));
    }
    let d = (delta * flat::SCALE).round() as i64;
    Ok(shapes_of(flat::offset(&grid(&rings), d, 0.005 * flat::SCALE)?, tol))   // arcs within 5 um of round
}

/// Every corner, outward and inward, rounded to `radius`. Parts thinner than 2 x radius go.
pub fn round_corners(shapes: &[Shape], radius: f64) -> Result<Vec<Shape>, String> {
    if radius <= 0.0 {
        return Ok(union(shapes));
    }
    let a = offset(shapes, -radius, TOL)?;
    let b = offset(&a, radius, TOL)?;
    let c = offset(&b, radius, TOL)?;
    offset(&c, -radius, TOL)
}

/// The sign the Python code used for a flat triangle (same arithmetic, same rounding).
pub(crate) fn signed2(p: &[P2], t: &[u32; 3]) -> f64 {
    let (a, b, c) = (p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

/// Closed prisms from z = 0 to z = height, one per shape (not merged; see `solid`).
pub fn extrude(shapes: &[Shape], height: f64, name: &str) -> Result<Solid, String> {
    let mut v: Vec<P3> = Vec::new();
    let mut f: Vec<[u32; 3]> = Vec::new();
    for s in shapes {
        let rings = s.rings();
        let pts: Vec<P2> = rings.iter().flatten().copied().collect();
        let mut tri = flat::triangulate(&rings)?;
        if tri.is_empty() {
            continue;
        }
        for t in &mut tri {
            if signed2(&pts, t) < 0.0 {
                t.reverse();   // top faces anticlockwise from above
            }
        }
        let base = v.len() as u32;
        let n = pts.len() as u32;
        v.extend(pts.iter().map(|p| [p[0], p[1], 0.0]));
        v.extend(pts.iter().map(|p| [p[0], p[1], height]));
        f.extend(tri.iter().map(|t| [t[2] + base, t[1] + base, t[0] + base]));
        f.extend(tri.iter().map(|t| [t[0] + base + n, t[1] + base + n, t[2] + base + n]));
        let mut start = 0u32;
        for r in &rings {
            // outer rings run anticlockwise and holes clockwise, so these face out of the solid
            let k = r.len() as u32;
            let ij = |m: u32| (start + m, start + (m + 1) % k);
            f.extend((0..k).map(|m| { let (i, j) = ij(m); [i + base, j + base, j + n + base] }));
            f.extend((0..k).map(|m| { let (i, j) = ij(m); [i + base, j + n + base, i + n + base] }));
            start += k;
        }
    }
    Ok(Solid::new(v, f, name))
}

/// Shapes merged in 2D and extruded `height` mm: one clean solid (several shells if apart).
pub fn solid(shapes: &[Shape], height: f64, name: &str) -> Result<Solid, String> {
    if height <= 0.0 {
        return Err("the depth must be more than 0".into());
    }
    let shapes = union(shapes);
    if shapes.is_empty() {
        return Err("there is no filled outline to make a solid from".into());
    }
    let m = extrude(&shapes, height, name)?;
    if m.f.is_empty() {
        return Err("the outline could not be triangulated".into());
    }
    Ok(m)
}

/// Triangles over rings' points (sizes given) with every point no triangle uses fanned back in:
/// each run of skipped points along a ring goes into the triangle on the edge that skips it.
/// The triangles are anticlockwise, so an edge along an outline runs the way the outline does.
pub fn restore_skipped(tri: Vec<[u32; 3]>, sizes: &[usize]) -> Result<Vec<[u32; 3]>, String> {
    let n: usize = sizes.iter().sum();
    let mut used = vec![false; n];
    for t in &tri {
        for &i in t {
            used[i as usize] = true;
        }
    }
    if used.iter().all(|&u| u) {
        return Ok(tri);
    }
    let mut nxt = vec![0u32; n];
    let mut s = 0;
    for &k in sizes {
        for m in 0..k {
            nxt[s + m] = (s + (m + 1) % k) as u32;
        }
        s += k;
    }
    let mut runs: fixedhash::HashMap<(u32, u32), Vec<u32>> = fixedhash::HashMap::default();
    for i in 0..n {
        if !used[i] {
            continue;
        }
        let mut k = nxt[i];
        let mut skipped = Vec::new();
        while !used[k as usize] {
            skipped.push(k);
            k = nxt[k as usize];
        }
        if !skipped.is_empty() {
            runs.insert((i as u32, k), skipped);
        }
    }
    let mut out = Vec::new();
    let mut todo = tri;
    while let Some(t) = todo.pop() {
        let mut split = false;
        for e in 0..3 {
            if let Some(run) = runs.get(&(t[e], t[(e + 1) % 3])) {
                let o = t[(e + 2) % 3];
                let mut chain = vec![t[e]];
                chain.extend(run);
                chain.push(t[(e + 1) % 3]);
                for m in 0..chain.len() - 1 {
                    todo.push([chain[m], chain[m + 1], o]);
                }
                split = true;
                break;
            }
        }
        if !split {
            out.push(t);
        }
    }
    let mut seen = vec![false; n];
    for t in &out {
        for &i in t {
            seen[i as usize] = true;
        }
    }
    if seen.iter().any(|&s| !s) {
        return Err("the outline could not be triangulated cleanly".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, s: f64) -> Ring {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    #[test]
    fn a_square_with_a_hole_extrudes_to_a_closed_solid() {
        let mut hole = square(2.0, 2.0, 3.0);
        hole.reverse();
        let shapes = fill(&[square(0.0, 0.0, 10.0), hole], Fill::NonZero, TOL);
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].holes.len(), 1);
        let m = solid(&shapes, 4.0, "t").unwrap();
        assert!((m.volume6() / 6.0 - (100.0 - 9.0) * 4.0).abs() < 1e-9);
    }

    #[test]
    fn clean_drops_repeats_and_straight_points() {
        let r = vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
        assert_eq!(clean(&r, 1e-9).unwrap().len(), 4);
    }
}
