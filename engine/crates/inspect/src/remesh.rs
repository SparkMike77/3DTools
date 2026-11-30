//! Flat faces drawn with the fewest triangles, as a CAD export would: each region a plane fits is
//! re-triangulated from its outline (and its holes' outlines) alone, and the points along a
//! straight crease between two such regions are dropped from both. Everything else is kept as it
//! is. A region whose outline cannot be followed or triangulated cleanly keeps its triangles (and
//! its outline's points), so the result stays watertight wherever the input was.

use fixedhash::{HashMap, HashSet};

use crate::fit::Shape;
use crate::la::*;
use crate::mesh::{Mesh, NONE};
use crate::region::Region;

type P2 = [f64; 2];

fn cross2(o: P2, a: P2, b: P2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Is q inside or on triangle abc (anticlockwise)?
fn in_triangle(q: P2, a: P2, b: P2, c: P2) -> bool {
    cross2(a, b, q) >= 0.0 && cross2(b, c, q) >= 0.0 && cross2(c, a, q) >= 0.0
}

fn signed_area(p: &[P2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Join each hole to the outline by a bridge (to a vertex it can see), giving one polygon
/// (indices into `pts`, the bridge's two ends appearing twice).
fn bridge(pts: &[P2], outer: Vec<usize>, mut holes: Vec<Vec<usize>>) -> Option<Vec<usize>> {
    let mut poly = outer;
    // rightmost holes first, so each bridge can only cross what is already joined
    holes.sort_by(|a, b| {
        let ma = a.iter().map(|&i| pts[i][0]).fold(f64::NEG_INFINITY, f64::max);
        let mb = b.iter().map(|&i| pts[i][0]).fold(f64::NEG_INFINITY, f64::max);
        mb.total_cmp(&ma)
    });
    for hole in holes {
        let (hk, &h) = hole.iter().enumerate().max_by(|x, y| pts[*x.1][0].total_cmp(&pts[*y.1][0]))?;
        let m = pts[h];
        // the nearest outline edge a ray to +x from m crosses
        let n = poly.len();
        let mut best: Option<(f64, usize)> = None;
        for k in 0..n {
            let (a, b) = (pts[poly[k]], pts[poly[(k + 1) % n]]);
            if (a[1] > m[1]) == (b[1] > m[1]) {
                continue;
            }
            let x = a[0] + (m[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x >= m[0] && best.is_none_or(|(bx, _)| x < bx) {
                best = Some((x, k));
            }
        }
        let (x, k) = best?;
        let (a, b) = (poly[k], poly[(k + 1) % n]);
        let mut cand = if pts[a][0] > pts[b][0] { (k, a) } else { ((k + 1) % n, b) };
        let hitp = [x, m[1]];
        // any reflex outline vertex inside triangle (m, hit, candidate) blocks the view: take the
        // one making the smallest angle with the ray instead
        let c = pts[cand.1];
        let tri = if cross2(m, hitp, c) >= 0.0 { (m, hitp, c) } else { (m, c, hitp) };
        let mut best_angle = f64::INFINITY;
        for (j, &v) in poly.iter().enumerate() {
            if v == cand.1 {
                continue;
            }
            let p = pts[v];
            let prev = pts[poly[(j + n - 1) % n]];
            let next = pts[poly[(j + 1) % n]];
            let reflex = cross2(prev, p, next) <= 0.0;
            if reflex && p[0] >= m[0] && in_triangle(p, tri.0, tri.1, tri.2) {
                let ang = (p[1] - m[1]).abs().atan2(p[0] - m[0]);
                if ang < best_angle {
                    best_angle = ang;
                    cand = (j, v);
                }
            }
        }
        // outline ... cand, hole from h round to h, cand ...
        let mut joined = Vec::with_capacity(poly.len() + hole.len() + 2);
        joined.extend_from_slice(&poly[..=cand.0]);
        for i in 0..=hole.len() {
            joined.push(hole[(hk + i) % hole.len()]);
        }
        joined.push(cand.1);
        joined.extend_from_slice(&poly[cand.0 + 1..]);
        poly = joined;
    }
    Some(poly)
}

/// Ear clipping of a simple anticlockwise polygon (indices into pts, bridge ends may repeat):
/// triangles as index triples, or None if it gets stuck.
fn ear_clip(pts: &[P2], poly: &[usize]) -> Option<Vec<[usize; 3]>> {
    let mut v: Vec<usize> = poly.to_vec();
    let mut out = Vec::with_capacity(v.len());
    let mut guard = 0usize;
    let mut i = 0usize;
    while v.len() > 3 {
        let n = v.len();
        if guard > 2 * n {
            return None;
        }
        let (ia, ib, ic) = ((i + n - 1) % n, i % n, (i + 1) % n);
        let (a, b, c) = (pts[v[ia]], pts[v[ib]], pts[v[ic]]);
        let mut ear = cross2(a, b, c) > 0.0;
        if ear {
            for (k, &w) in v.iter().enumerate() {
                if k == ia || k == ib || k == ic || w == v[ia] || w == v[ib] || w == v[ic] {
                    continue;
                }
                if in_triangle(pts[w], a, b, c) {
                    ear = false;
                    break;
                }
            }
        }
        if ear {
            out.push([v[ia], v[ib], v[ic]]);
            v.remove(ib);
            guard = 0;
            i = if ib == 0 { 0 } else { ib - 1 };
        } else {
            i = (i + 1) % n;
            guard += 1;
        }
    }
    if cross2(pts[v[0]], pts[v[1]], pts[v[2]]) <= 0.0 {
        return None;
    }
    out.push([v[0], v[1], v[2]]);
    Some(out)
}

/// The region's outline loops (directed: region on the left looking down its normal), as
/// canonical vertex ids. None if they do not form simple loops.
fn outline(m: &Mesh, faces: &[u32]) -> Option<Vec<Vec<u32>>> {
    let inside: HashSet<u32> = faces.iter().copied().collect();
    let mut next: HashMap<u32, u32> = HashMap::default();
    for &f in faces {
        let t = m.t[f as usize];
        for k in 0..3 {
            let g = m.across[f as usize][k];
            if g != NONE && inside.contains(&g) {
                continue;
            }
            let (a, b) = (m.canon[t[k] as usize], m.canon[t[(k + 1) % 3] as usize]);
            if next.insert(a, b).is_some() {
                return None; // a vertex the outline passes twice
            }
        }
    }
    let mut loops = Vec::new();
    let mut seen = HashSet::default();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for s in starts {
        if seen.contains(&s) {
            continue;
        }
        let mut lp = vec![s];
        seen.insert(s);
        let mut k = *next.get(&s)?;
        while k != s {
            if !seen.insert(k) {
                return None;
            }
            lp.push(k);
            k = *next.get(&k)?;
        }
        loops.push(lp);
    }
    Some(loops)
}

/// Re-triangulate the plane regions. Returns the new triangles (vertex indices into m.v) and,
/// per triangle, its region (u32::MAX for freeform).
pub fn remesh_planes(m: &Mesh, regions: &[Region], label: &[u32]) -> (Vec<[u32; 3]>, Vec<u32>) {
    let is_plane = |l: u32| l != NONE && matches!(regions[l as usize].fit.shape, Shape::Plane { .. });
    // which regions touch each vertex, and whether anything but planes does
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); m.v.len()];
    let mut other = vec![false; m.v.len()];
    for (f, t) in m.t.iter().enumerate() {
        for &i in t {
            let c = m.canon[i as usize] as usize;
            if is_plane(label[f]) {
                if !around[c].contains(&label[f]) {
                    around[c].push(label[f]);
                }
            } else {
                other[c] = true;
            }
        }
    }
    let mut faces_of: Vec<Vec<u32>> = vec![Vec::new(); regions.len()];
    for (f, &l) in label.iter().enumerate() {
        if is_plane(l) {
            faces_of[l as usize].push(f as u32);
        }
    }
    let outlines: Vec<Option<Vec<Vec<u32>>>> = (0..regions.len())
        .map(|r| if faces_of[r].is_empty() { None } else { outline(m, &faces_of[r]) })
        .collect();
    let mut keep_region = vec![false; regions.len()];
    for r in 0..regions.len() {
        if !faces_of[r].is_empty() && outlines[r].is_none() {
            keep_region[r] = true;
        }
    }
    let diag = m.diagonal().max(1e-12);
    // edges of faces that are not flat-region faces: a new diagonal must not coincide with one
    let mut fixed_edges: HashSet<(u32, u32)> = HashSet::default();
    for (f, t) in m.t.iter().enumerate() {
        if !is_plane(label[f]) {
            for k in 0..3 {
                let (a, b) = (m.canon[t[k] as usize], m.canon[t[(k + 1) % 3] as usize]);
                fixed_edges.insert((a.min(b), a.max(b)));
            }
        }
    }
    loop {
        // a point on a straight crease between exactly two remeshed planes can go
        let mut pinned = vec![false; m.v.len()];
        for r in 0..regions.len() {
            if keep_region[r] {
                for &f in &faces_of[r] {
                    for &i in &m.t[f as usize] {
                        pinned[m.canon[i as usize] as usize] = true;
                    }
                }
            }
        }
        let mut drop = vec![false; m.v.len()];
        for r in 0..regions.len() {
            let Some(loops) = &outlines[r] else { continue };
            if keep_region[r] {
                continue;
            }
            for lp in loops {
                let n = lp.len();
                for k in 0..n {
                    let c = lp[k] as usize;
                    if other[c] || pinned[c] || around[c].len() != 2 {
                        continue;
                    }
                    let (a, b, p) = (m.v[lp[(k + n - 1) % n] as usize], m.v[lp[(k + 1) % n] as usize], m.v[c]);
                    let ab = sub(b, a);
                    let off = norm(cross(ab, sub(p, a))) / norm(ab).max(1e-300);
                    let between = dot(sub(p, a), ab) > 0.0 && dot(sub(p, b), ab) < 0.0;
                    if off <= 1e-9 * diag && between {
                        drop[c] = true;
                    }
                }
            }
        }
        // a dropped point must be droppable from both its regions' outlines (same neighbours)
        let mut agreed = drop.clone();
        for r in 0..regions.len() {
            let Some(loops) = &outlines[r] else { continue };
            if keep_region[r] {
                for lp in loops {
                    for &c in lp {
                        agreed[c as usize] = false;
                    }
                }
            }
        }
        let mut tris: Vec<[u32; 3]> = Vec::new();
        let mut labels: Vec<u32> = Vec::new();
        let mut failed = false;
        for r in 0..regions.len() {
            if faces_of[r].is_empty() {
                continue;
            }
            if keep_region[r] {
                for &f in &faces_of[r] {
                    tris.push(m.t[f as usize]);
                    labels.push(r as u32);
                }
                continue;
            }
            let Shape::Plane { point, normal } = regions[r].fit.shape else { unreachable!() };
            let (u, w) = basis(normal);
            let loops: Vec<Vec<u32>> = outlines[r]
                .as_ref()
                .unwrap()
                .iter()
                .map(|lp| lp.iter().copied().filter(|&c| !agreed[c as usize]).collect::<Vec<u32>>())
                .filter(|lp| lp.len() >= 3)
                .collect();
            let mut ids: Vec<u32> = Vec::new();
            let mut pts: Vec<P2> = Vec::new();
            let mut idx_loops: Vec<Vec<usize>> = Vec::new();
            for lp in &loops {
                let mut il = Vec::with_capacity(lp.len());
                for &c in lp {
                    let d = sub(m.v[c as usize], point);
                    pts.push([dot(d, u), dot(d, w)]);
                    ids.push(c);
                    il.push(pts.len() - 1);
                }
                idx_loops.push(il);
            }
            let areas: Vec<f64> = idx_loops.iter().map(|l| signed_area(&l.iter().map(|&i| pts[i]).collect::<Vec<_>>())).collect();
            let outer_k = (0..idx_loops.len()).max_by(|&a, &b| areas[a].abs().total_cmp(&areas[b].abs()));
            let ok = outer_k.and_then(|ok| {
                // outline anticlockwise, holes clockwise (as the faces wind them)
                if areas[ok] <= 0.0 || areas.iter().enumerate().any(|(k, a)| k != ok && *a >= 0.0) {
                    return None;
                }
                let holes: Vec<Vec<usize>> = (0..idx_loops.len()).filter(|&k| k != ok).map(|k| idx_loops[k].clone()).collect();
                let poly = bridge(&pts, idx_loops[ok].clone(), holes)?;
                ear_clip(&pts, &poly)
            });
            // accept the new triangles only if they cover exactly the outline: every corner
            // distinct, the same area, and the same edges left open
            let ok = ok.filter(|t2| {
                let want: f64 = areas.iter().map(|a| a.abs()).fold(0.0, f64::max) * 2.0
                    - areas.iter().map(|a| a.abs()).sum::<f64>();
                let got: f64 = t2.iter().map(|t| cross2(pts[t[0]], pts[t[1]], pts[t[2]]) / 2.0).sum();
                if t2.iter().any(|t| {
                    let c = t.map(|i| ids[i]);
                    c[0] == c[1] || c[1] == c[2] || c[0] == c[2] || cross2(pts[t[0]], pts[t[1]], pts[t[2]]) <= 0.0
                }) || (got - want).abs() > 1e-9 * want.abs().max(1e-300)
                {
                    return false;
                }
                let mut open: HashMap<(u32, u32), i32> = HashMap::default();
                for t in t2 {
                    for k in 0..3 {
                        let (a, b) = (ids[t[k]], ids[t[(k + 1) % 3]]);
                        *open.entry((a, b)).or_insert(0) += 1;
                        *open.entry((b, a)).or_insert(0) -= 1;
                    }
                }
                let mut outline_edges: HashSet<(u32, u32)> = HashSet::default();
                for lp in &loops {
                    for k in 0..lp.len() {
                        outline_edges.insert((lp[k], lp[(k + 1) % lp.len()]));
                    }
                }
                open.iter().all(|(e, &n)| match n {
                    // inside the face: a new edge, which no other face may already have
                    0 => !outline_edges.contains(e) && !fixed_edges.contains(&(e.0.min(e.1), e.0.max(e.1))),
                    1 => outline_edges.contains(e),
                    -1 => outline_edges.contains(&(e.1, e.0)),
                    _ => false,
                })
            });
            match ok {
                Some(t2) => {
                    for t in t2 {
                        tris.push(t.map(|i| ids[i]));
                        labels.push(r as u32);
                    }
                }
                None => {
                    keep_region[r] = true;
                    failed = true;
                }
            }
        }
        if failed {
            continue; // try again with that region kept as it was
        }
        let redrawn = tris.len();
        for (f, &l) in label.iter().enumerate() {
            if !is_plane(l) {
                tris.push(m.t[f]);
                labels.push(l);
            }
        }
        // a redrawn face whose new triangles pass through another face (a neighbour folded close
        // over it) is kept as it was
        let mut crossing = false;
        for (a, b, c) in check::tritri::pairs(&m.v, &tris, None) {
            if c != check::tritri::Contact::Cross {
                continue;
            }
            for t in [a, b] {
                let r = labels[t] as usize;
                if t < redrawn && !keep_region[r] {
                    keep_region[r] = true;
                    crossing = true;
                }
            }
        }
        if crossing {
            continue;
        }
        return (tris, labels);
    }
}
