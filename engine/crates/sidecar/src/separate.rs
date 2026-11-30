//! Splitting a mesh into separate solids. A cavity (or anything else nested inside a shell) stays
//! with the shell around it.

use crate::store::{Mesh, P3};

/// Each face's shell: faces joined across edges that exactly two faces share. (count, labels
/// numbered in order of first face).
fn shells(m: &Mesh) -> (usize, Vec<u32>) {
    let base = m.v.len() as u64;
    let mut key: Vec<(u64, u32)> = Vec::with_capacity(m.f.len() * 3);
    for (fi, t) in m.f.iter().enumerate() {
        for s in 0..3 {
            let (a, b) = (t[s] as u64, t[(s + 1) % 3] as u64);
            key.push((a.min(b) * base + a.max(b), (fi * 3 + s) as u32));
        }
    }
    key.sort_by_key(|k| k.0); // stable: half-edges of one edge stay in order
    let (mut fa, mut fb) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < key.len() {
        let mut j = i + 1;
        while j < key.len() && key[j].0 == key[i].0 {
            j += 1;
        }
        if j - i == 2 {
            fa.push(key[i].1 / 3);
            fb.push(key[i + 1].1 / 3);
        }
        i = j;
    }
    spatial::graph::components(m.f.len(), &fa, &fb)
}

/// Generalised winding number of a triangle set at a point (Jacobson et al. 2013).
fn winding(p: P3, tris: &[[P3; 3]]) -> f64 {
    let sub = |a: P3| [a[0] - p[0], a[1] - p[1], a[2] - p[2]];
    let dot = crate::boolean::einsum_dot; // as numpy's einsum added them
    let norm = |a: P3| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let angles: Vec<f64> = tris
        .iter()
        .map(|t| {
            let (a, b, c) = (sub(t[0]), sub(t[1]), sub(t[2]));
            let (la, lb, lc) = (norm(a), norm(b), norm(c));
            let x = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            let num = dot(a, x);
            let den = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
            num.atan2(den)
        })
        .collect();
    forms::pairwise_sum(&angles) / (2.0 * std::f64::consts::PI)
}

/// The separate solids, each with what is nested inside it; empty when there is only one.
pub fn separate(m: &Mesh) -> Vec<Mesh> {
    let (n, comp) = shells(m);
    if n < 2 {
        return Vec::new();
    }
    let mut owner: Vec<usize> = (0..n).collect();
    if n <= 500 {
        // the nesting test is quadratic in the number of shells
        let tri: Vec<[P3; 3]> = m.f.iter().map(|t| t.map(|i| m.v[i as usize])).collect();
        let mut first = vec![usize::MAX; n];
        for (f, &c) in comp.iter().enumerate() {
            if first[c as usize] == usize::MAX {
                first[c as usize] = f;
            }
        }
        let probe: Vec<P3> = first.iter().map(|&f| std::array::from_fn(|k| (tri[f][0][k] + tri[f][1][k] + tri[f][2][k]) / 3.0)).collect();
        let mut by_shell: Vec<Vec<[P3; 3]>> = vec![Vec::new(); n];
        for (f, &c) in comp.iter().enumerate() {
            by_shell[c as usize].push(tri[f]);
        }
        // inside[r][s]: shell r's probe is inside shell s
        let mut inside = vec![vec![false; n]; n];
        for s in 0..n {
            for r in 0..n {
                inside[r][s] = r != s && winding(probe[r], &by_shell[s]).abs() > 0.5;
            }
        }
        let outermost: Vec<bool> = (0..n).map(|r| !inside[r].iter().any(|&x| x)).collect();
        for s in 0..n {
            if let Some(c) = (0..n).find(|&c| inside[s][c] && outermost[c]) {
                owner[s] = c;
            }
        }
    }
    let mut roots = owner.clone();
    roots.sort_unstable();
    roots.dedup();
    let mut out = Vec::new();
    for (k, &root) in roots.iter().enumerate() {
        let faces: Vec<[u32; 3]> = m.f.iter().zip(&comp).filter(|(_, c)| owner[**c as usize] == root).map(|(t, _)| *t).collect();
        let mut used: Vec<u32> = faces.iter().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        let mut remap = vec![u32::MAX; m.v.len()];
        for (i, &u) in used.iter().enumerate() {
            remap[u as usize] = i as u32;
        }
        let v = used.iter().map(|&u| m.v[u as usize]).collect();
        let f = faces.iter().map(|t| t.map(|i| remap[i as usize])).collect();
        out.push(Mesh::new(v, f, format!("{} {}", m.name, k + 1).trim().to_string()));
    }
    out
}
