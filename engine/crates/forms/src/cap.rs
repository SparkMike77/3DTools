//! Flat faces over outlines, with every outline point used (walls end at all of them).

use crate::profile::{restore_skipped, signed2};
use crate::{norm2, P2};

/// Whether each point of `ring` is a corner (not lying straight between its neighbours).
fn corners(ring: &[P2]) -> Vec<bool> {
    let n = ring.len();
    let mut keep: Vec<bool> = (0..n).map(|i| {
        let (p, q, s) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let a = [q[0] - p[0], q[1] - p[1]];
        let b = [s[0] - q[0], s[1] - q[1]];
        let turn = (a[0] * b[1] - a[1] * b[0]).abs();
        let scale = norm2(a) * norm2(b);
        turn > 1e-9 * scale.max(1e-24)
    }).collect();
    if keep.iter().filter(|&&k| k).count() < 3 {
        keep.iter_mut().for_each(|k| *k = true);   // flat: let earcut decide
    }
    keep
}

/// Anticlockwise triangles over `rings` (outer anticlockwise, holes clockwise), indices over
/// their points in order, every point used.
pub fn cap(rings: &[Vec<P2>]) -> Result<Vec<[u32; 3]>, String> {
    let pts: Vec<P2> = rings.iter().flatten().copied().collect();
    let sizes: Vec<usize> = rings.iter().map(Vec::len).collect();
    // earcut only gets the corners (points between straight neighbours trip it up); the points
    // along straight edges are fanned back in afterwards
    let mut index: Vec<u32> = Vec::new();
    let mut corner_rings: Vec<Vec<P2>> = Vec::new();
    let mut at = 0u32;
    for r in rings {
        let keep = corners(r);
        let mut cr = Vec::new();
        for (i, p) in r.iter().enumerate() {
            if keep[i] {
                index.push(at + i as u32);
                cr.push(*p);
            }
        }
        corner_rings.push(cr);
        at += r.len() as u32;
    }
    let tri = flat::triangulate(&corner_rings)?;
    if tri.is_empty() {
        return Err("the outline could not be triangulated".into());
    }
    let mut tri: Vec<[u32; 3]> = tri.iter().map(|t| [index[t[0] as usize], index[t[1] as usize], index[t[2] as usize]]).collect();
    for t in &mut tri {
        if signed2(&pts, t) < 0.0 {
            t.reverse();
        }
    }
    let tri = match restore_skipped(tri.clone(), &sizes) {
        Ok(t) => t,
        // e.g. a hole bridged along a line through other outline points
        Err(_) => split_at_points(tri, &pts)?,
    };
    Ok(flip_slivers(tri, &pts))
}

/// Flat triangles (a, b, k), k lying between a and b, flipped away with the neighbour across
/// their long edge, (b, a, o): they become (b, k, o) and (k, a, o).
pub fn flip_slivers(mut tri: Vec<[u32; 3]>, pts: &[P2]) -> Vec<[u32; 3]> {
    let flat = |t: &[u32; 3]| {
        let (p, q, r) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
        let d1 = [q[0] - p[0], q[1] - p[1]];
        let d2 = [r[0] - p[0], r[1] - p[1]];
        let size = (d1[0] * d1[0] + d1[1] * d1[1]).max(d2[0] * d2[0] + d2[1] * d2[1]).max(1e-24);
        (d1[0] * d2[1] - d1[1] * d2[0]).abs() <= 1e-9 * size
    };
    for _ in 0..tri.len() {
        let Some(bad) = tri.iter().position(flat) else { break };
        let t = tri[bad];
        let len2 = |e: usize| {
            let (a, b) = (pts[t[e] as usize], pts[t[(e + 1) % 3] as usize]);
            (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)
        };
        let mut e = 0;
        for k in 1..3 {
            if len2(k) > len2(e) {
                e = k;
            }
        }
        let (a, b, k) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
        let found = tri.iter().enumerate().find_map(|(n, u)| {
            if n == bad {
                return None;
            }
            (0..3).find(|&f| u[f] == b && u[(f + 1) % 3] == a).map(|f| (n, f))
        });
        let Some((nb, f)) = found else { break };   // on the outline: nothing to flip with
        let o = tri[nb][(f + 2) % 3];
        tri[bad] = [b, k, o];
        tri[nb] = [k, a, o];
    }
    tri
}

/// Every triangle with an outline point lying inside one of its edges split into a fan through
/// that point, until none has.
fn split_at_points(tri: Vec<[u32; 3]>, pts: &[P2]) -> Result<Vec<[u32; 3]>, String> {
    let mut out = Vec::new();
    let mut todo = tri;
    while let Some(t) = todo.pop() {
        let mut split = false;
        for e in 0..3 {
            let (i, j, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            let a = pts[i as usize];
            let d = [pts[j as usize][0] - a[0], pts[j as usize][1] - a[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let mut best: Option<(f64, u32)> = None;
            for (k, p) in pts.iter().enumerate() {
                let k = k as u32;
                if k == i || k == j || k == o {
                    continue;
                }
                let rel = [p[0] - a[0], p[1] - a[1]];
                let along = rel[0] * d[0] + rel[1] * d[1];
                let off = (rel[0] * d[1] - rel[1] * d[0]).abs();
                if off <= 1e-9 * l2.max(1e-12).sqrt() + 1e-12 && along > 1e-12 * l2 && along < l2 * (1.0 - 1e-12)
                    && best.is_none_or(|(b, _)| along < b) {
                    best = Some((along, k));
                }
            }
            if let Some((_, k)) = best {
                todo.push([i, k, o]);
                todo.push([k, j, o]);
                split = true;
                break;
            }
        }
        if !split {
            out.push(t);
        }
    }
    let mut seen = vec![false; pts.len()];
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

    #[test]
    fn points_along_straight_edges_are_all_used() {
        let ring: Vec<P2> = vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 10.0], [5.0, 10.0], [0.0, 10.0]];
        let t = cap(&[ring]).unwrap();
        assert_eq!(t.len(), 4);
        let mut used = [false; 6];
        t.iter().flatten().for_each(|&i| used[i as usize] = true);
        assert!(used.iter().all(|&u| u));
    }
}
