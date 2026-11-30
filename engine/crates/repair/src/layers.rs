//! Near-coincident layers: two skins of a surface lying on each other a hair apart (left by an
//! exporter or an earlier boolean), crossing each other wherever the hair tilts.
//!
//! The exact merge already makes one layer of skins that lie exactly on each other: their
//! coverage is combined into one face per overlap, the walls stay attached, and two skins facing
//! each other (a slit, not a doubled skin) both go. Layers a hair apart instead cross at points too
//! close together to triangulate. So where the surface is in trouble (faces crossing or touching
//! where they should not, edges shared by more than two faces), faces within a small distance of a
//! larger face's plane are moved exactly onto it first, and the merge does the rest.

use fixedhash::HashMap;

use crate::topology::{self, cross, dot, norm, sub};
use crate::{P3, Tri};

pub const LAYER_REL: f64 = 5e-4; // by default faces this close (x model size) to a plane are on it ...
pub const LAYER_MAX: f64 = 0.02; // ... up to this many mm: far below what a printer resolves

/// The surface welded at `weld` (as stage 1 welds it) with the faces of near-coincident layers
/// within `tol` of each other moved onto one plane each, and how many planes gathered faces.
pub fn flatten_layers(v: &[P3], f: &[Tri], tol: f64, weld: f64) -> (Vec<P3>, Vec<Tri>, usize) {
    let (mut v, f, _) = topology::weld(v, f, weld);
    let f: Vec<Tri> = f.into_iter().filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();

    // the trouble spots
    let mut bad = vec![false; f.len()];
    for (i, j, _) in check::tritri::pairs(&v, &f, None) {
        bad[i] = true;
        bad[j] = true;
    }
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::default();
    for (i, t) in f.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    for users in edges.values().filter(|u| u.len() > 2) {
        for &i in users {
            bad[i] = true;
        }
    }
    if !bad.contains(&true) {
        return (v, f, 0);
    }
    // ... and the faces around them
    let mut near = vec![false; v.len()];
    for (t, _) in f.iter().zip(&bad).filter(|(_, b)| **b) {
        for &i in t {
            near[i as usize] = true;
        }
    }
    let region: Vec<usize> = (0..f.len()).filter(|&i| f[i].iter().any(|&k| near[k as usize])).collect();

    let corners = |i: usize| f[i].map(|k| v[k as usize]);
    let area = |i: usize| {
        let c = corners(i);
        norm(cross(sub(c[1], c[0]), sub(c[2], c[0])))
    };
    // a face square to an axis, its corners sharing that coordinate exactly: a designed face
    let level = |i: usize| {
        let c = corners(i);
        (0..3).find(|&k| c[0][k] == c[1][k] && c[1][k] == c[2][k])
    };
    // planes come from the designed faces first, then the largest: a sliver's plane is noise
    let mut reps: Vec<(bool, f64, usize)> = region
        .iter()
        .map(|&i| {
            let c = corners(i);
            let long = norm(sub(c[0], c[1])).max(norm(sub(c[1], c[2]))).max(norm(sub(c[2], c[0])));
            (level(i).is_none(), area(i), i, long)
        })
        .filter(|&(_, a, _, long)| a > crate::NEEDLE_REL * long * long)
        .map(|(l, a, i, _)| (l, a, i))
        .collect();
    reps.sort_by(|x, y| x.0.cmp(&y.0).then(y.1.total_cmp(&x.1)).then(x.2.cmp(&y.2)));

    struct Plane {
        n: P3,
        d: f64,
        axis: Option<(usize, f64)>,
    }
    let mut planes: Vec<Plane> = Vec::new();
    let mut plane_of: Vec<Option<usize>> = vec![None; f.len()];
    for &(_, a, r) in &reps {
        if plane_of[r].is_some() {
            continue;
        }
        let c = corners(r);
        let n = cross(sub(c[1], c[0]), sub(c[2], c[0])).map(|x| x / a);
        let d = dot(n, c[0]);
        let members: Vec<usize> = region
            .iter()
            .copied()
            .filter(|&i| i != r && plane_of[i].is_none())
            .filter(|&i| f[i].iter().all(|&k| (dot(n, v[k as usize]) - d).abs() <= tol))
            .collect();
        if members.is_empty() {
            continue;
        }
        let k = planes.len();
        planes.push(Plane { n, d, axis: level(r).map(|ax| (ax, c[0][ax])) });
        plane_of[r] = Some(k);
        for i in members {
            plane_of[i] = Some(k);
        }
    }

    // each vertex onto every plane among its faces' (in order, each only if it is near: where a
    // wall meets a floor, a corner goes onto both)
    let mut targets: Vec<Vec<usize>> = vec![Vec::new(); v.len()];
    for (t, p) in f.iter().zip(&plane_of) {
        if let Some(k) = *p {
            for &i in t {
                let list = &mut targets[i as usize];
                if !list.contains(&k) {
                    list.push(k);
                }
            }
        }
    }
    let mut used = vec![false; planes.len()];
    for (p, list) in v.iter_mut().zip(targets.iter_mut()) {
        list.sort_unstable();
        for &k in list.iter() {
            let pl = &planes[k];
            let s = dot(pl.n, *p) - pl.d;
            if s == 0.0 || s.abs() > tol {
                continue;
            }
            match pl.axis {
                // exactly there: projecting in floats would leave a 1e-17 tilt for the merge to cut
                Some((ax, value)) => p[ax] = value,
                None => {
                    for c in 0..3 {
                        p[c] -= s * pl.n[c];
                    }
                }
            }
            used[k] = true;
        }
    }
    (v, f, used.iter().filter(|&&u| u).count())
}
