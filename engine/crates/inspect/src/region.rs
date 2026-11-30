//! Finding the surface a primitive describes: grow a region over neighbouring faces from a picked
//! face while they fit (refitting as it grows), choose the primitive that covers the most, split a
//! whole mesh into such regions, and snap vertices onto their regions' surfaces (the edges and
//! corners between regions onto where the surfaces meet).

use std::collections::VecDeque;
use fixedhash::{HashMap, HashSet};

use crate::fit::{fit, stats, Fit, Kind, Shape};
use crate::la::*;
use crate::mesh::{Mesh, NONE};

/// Faces bend by more than this across an edge: a crease, which a seed patch does not cross.
const CREASE_COS: f64 = 0.866; // 30 degrees
/// A face joins a region only if it faces the way the surface does at its middle, within this.
const FACING_COS: f64 = 0.906; // 25 degrees
const SEED_FACES: usize = 30;

#[derive(Clone, Debug)]
pub struct Region {
    pub faces: Vec<u32>,
    pub fit: Fit,
    pub area: f64,
    pub tol: f64,
}

/// The vertices of `faces`, each with the average normal of the region faces around it.
pub fn samples(m: &Mesh, faces: &[u32]) -> (Vec<V3>, Vec<V3>) {
    let mut at: HashMap<u32, usize> = HashMap::default();
    let mut p = Vec::new();
    let mut n: Vec<V3> = Vec::new();
    for &f in faces {
        let fnorm = mul(m.face_normal[f as usize], m.area[f as usize]);
        for &i in &m.t[f as usize] {
            let k = *at.entry(m.canon[i as usize]).or_insert_with(|| {
                p.push(m.v[i as usize]);
                n.push([0.0; 3]);
                p.len() - 1
            });
            n[k] = add(n[k], fnorm);
        }
    }
    for x in n.iter_mut() {
        *x = unit(*x);
    }
    (p, n)
}

/// Faces around `seed` reached without crossing a crease, about `want` of them.
fn seed_patch(m: &Mesh, seed: u32, want: usize, allowed: Option<&[bool]>) -> Vec<u32> {
    let mut seen = HashSet::from_iter([seed]);
    let mut out = vec![seed];
    let mut q = VecDeque::from([seed]);
    while let Some(f) = q.pop_front() {
        if out.len() >= want {
            break;
        }
        for &g in &m.across[f as usize] {
            if g == NONE || seen.contains(&g) || allowed.is_some_and(|a| !a[g as usize]) {
                continue;
            }
            if dot(m.face_normal[f as usize], m.face_normal[g as usize]) < CREASE_COS {
                continue;
            }
            seen.insert(g);
            out.push(g);
            q.push_back(g);
        }
    }
    out
}

/// Does face f lie on the shape within tol, facing the way `sign` says (1: along the shape's
/// normal, as on a boss; -1: against it, as in a hole)?
fn accepts(m: &Mesh, f: usize, shape: &Shape, tol: f64, sign: f64) -> bool {
    if m.area[f] <= 0.0 {
        return true; // a sliver goes with whatever is around it
    }
    let [a, b, c] = m.corners(f);
    if shape.distance(a).abs() > tol || shape.distance(b).abs() > tol || shape.distance(c).abs() > tol {
        return false;
    }
    let mid = m.centroid(f);
    sign * dot(m.face_normal[f], shape.normal(mid)) >= FACING_COS
}

/// Faces connected to `seed` that `shape` accepts.
fn flood(m: &Mesh, seed: u32, shape: &Shape, tol: f64, allowed: Option<&[bool]>, limit: Option<usize>) -> Vec<u32> {
    let sign = if dot(m.face_normal[seed as usize], shape.normal(m.centroid(seed as usize))) < 0.0 { -1.0 } else { 1.0 };
    if !accepts(m, seed as usize, shape, tol, sign) {
        return vec![];
    }
    let mut seen = HashSet::from_iter([seed]);
    let mut out = vec![seed];
    let mut q = VecDeque::from([seed]);
    while let Some(f) = q.pop_front() {
        if limit.is_some_and(|l| out.len() >= l) {
            break;
        }
        for &g in &m.across[f as usize] {
            if g == NONE || seen.contains(&g) || allowed.is_some_and(|a| !a[g as usize]) {
                continue;
            }
            seen.insert(g);
            if accepts(m, g as usize, shape, tol, sign) {
                out.push(g);
                q.push_back(g);
            }
        }
    }
    out
}

fn area_of(m: &Mesh, faces: &[u32]) -> f64 {
    faces.iter().map(|&f| m.area[f as usize]).sum()
}

/// The noise level of the surface around a face: RMS of a plane fit to its small patch. Used to
/// set a tolerance that suits a scan as well as a clean CAD export.
pub fn local_noise(m: &Mesh, seed: u32) -> f64 {
    let patch = seed_patch(m, seed, 16, None);
    let (p, n) = samples(m, &patch);
    [Kind::Plane, Kind::Cylinder, Kind::Sphere]
        .iter()
        .filter_map(|&k| fit(k, &p, &n))
        .map(|f| f.rms)
        .filter(|r| r.is_finite())
        .fold(f64::INFINITY, f64::min)
        .min(fit(Kind::Plane, &p, &n).map_or(0.0, |f| f.rms))
}

/// The tolerance a pick uses when none is given.
pub fn auto_tol(m: &Mesh, seed: u32) -> f64 {
    (3.0 * local_noise(m, seed)).max(2e-4 * m.diagonal()).max(1e-6)
}

/// Grow a region of `kind` from `seed`: fit to the seed patch, take the connected faces that fit,
/// refit to them, and repeat until it stops growing.
pub fn grow(m: &Mesh, seed: u32, kind: Kind, tol: f64, allowed: Option<&[bool]>) -> Option<Region> {
    let mut faces = seed_patch(m, seed, SEED_FACES, allowed);
    let mut last: Option<(Vec<u32>, Fit)> = None;
    for _round in 0..8 {
        let (p, n) = samples(m, &faces);
        let f = fit(kind, &p, &n)?;
        if !(f.rms.is_finite()) {
            return None;
        }
        let grown = flood(m, seed, &f.shape, tol, allowed, None);
        if grown.is_empty() {
            break;
        }
        let done = last.as_ref().is_some_and(|(prev, _)| grown.len() <= prev.len());
        if done {
            break;
        }
        faces = grown.clone();
        last = Some((grown, f));
    }
    let (faces, _) = last?;
    let (p, n) = samples(m, &faces);
    let f = fit(kind, &p, &n)?;
    // the final region is what the final fit accepts
    let faces = flood(m, seed, &f.shape, tol, allowed, None);
    if faces.is_empty() {
        return None;
    }
    let (p, n) = samples(m, &faces);
    let f = stats(f.shape, &p, Some(&n));
    let f = Fit { concave: f.concave, ..f };
    Some(Region { area: area_of(m, &faces), faces, fit: f, tol })
}

/// Sensible shapes only: a cylinder or sphere much larger than the region is really a plane, a
/// cone with a nearly square or nearly flat side is a cylinder or a plane.
fn plausible(r: &Region, m: &Mesh) -> bool {
    let size = {
        let (p, _) = samples(m, &r.faces);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for q in &p {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        dist(lo, hi)
    };
    match r.fit.shape {
        Shape::Cylinder { radius, .. } | Shape::Sphere { radius, .. } => radius < 50.0 * size.max(1e-9),
        Shape::Cone { half_angle, .. } => {
            let deg = half_angle.to_degrees();
            (1.0..89.0).contains(&deg)
        }
        _ => true,
    }
}

/// The primitive that best describes the surface around `seed`: each kind is grown and the one
/// covering the most area wins, a simpler kind (plane, cylinder, sphere, cone) winning ties
/// within 5 %.
pub fn pick(m: &Mesh, seed: u32, kinds: &[Kind], tol: Option<f64>, allowed: Option<&[bool]>) -> Option<Region> {
    let tol = tol.unwrap_or_else(|| auto_tol(m, seed));
    let mut best: Option<Region> = None;
    for &k in kinds {
        let Some(r) = grow(m, seed, k, tol, allowed) else { continue };
        if !plausible(&r, m) {
            continue;
        }
        let better = match &best {
            None => true,
            Some(b) => r.area > 1.05 * b.area,
        };
        if better {
            best = Some(r);
        }
    }
    best
}

pub const SURFACES: [Kind; 4] = [Kind::Plane, Kind::Cylinder, Kind::Sphere, Kind::Cone];

/// Split the mesh into regions that primitives describe within `tol`. Returns the regions and
/// each face's region (u32::MAX for faces no primitive suits: freeform).
pub fn segment(m: &Mesh, tol: f64, min_faces: usize) -> (Vec<Region>, Vec<u32>) {
    let nf = m.t.len();
    // flattest, largest faces seed first
    let smooth: Vec<f64> = (0..nf)
        .map(|f| {
            m.across[f].iter().filter(|&&g| g != NONE).map(|&g| dot(m.face_normal[f], m.face_normal[g as usize])).fold(1.0, f64::min)
        })
        .collect();
    let mut order: Vec<u32> = (0..nf as u32).filter(|&f| m.area[f as usize] > 0.0).collect();
    order.sort_by(|&a, &b| {
        smooth[b as usize].total_cmp(&smooth[a as usize]).then(m.area[b as usize].total_cmp(&m.area[a as usize]))
    });
    let mut label = vec![NONE; nf];
    let mut free = vec![true; nf];
    let mut tried = vec![false; nf];
    let mut regions: Vec<Region> = Vec::new();
    let mut failures = 0usize;
    for &s in &order {
        if !free[s as usize] || tried[s as usize] {
            continue;
        }
        if failures > 4000 {
            break;
        }
        match pick(m, s, &SURFACES, Some(tol), Some(&free)) {
            Some(r) if r.faces.len() >= min_faces => {
                let id = regions.len() as u32;
                for &f in &r.faces {
                    label[f as usize] = id;
                    free[f as usize] = false;
                }
                regions.push(r);
            }
            _ => {
                failures += 1;
                for f in seed_patch(m, s, 6, Some(&free)) {
                    tried[f as usize] = true;
                }
            }
        }
    }
    (regions, label)
}

/// The point nearest `p` on every surface given (where two planes meet, a line; three, a corner):
/// Newton steps on the linearised constraints. None if it does not settle near `p`.
pub fn meet(p: V3, shapes: &[Shape], tol: f64) -> Option<V3> {
    let mut x = p;
    for _ in 0..12 {
        let k = shapes.len();
        let g: Vec<V3> = shapes.iter().map(|s| s.normal(x)).collect();
        let f: Vec<f64> = shapes.iter().map(|s| s.distance(x)).collect();
        if f.iter().all(|d| d.abs() < 1e-12 * (1.0 + norm(x))) {
            break;
        }
        // minimise |y - p|^2 subject to f_i(x) + g_i.(y - x) = 0  ->  y = p + G^T lambda
        let mut a = vec![0.0; k * k];
        let mut b = vec![0.0; k];
        for i in 0..k {
            for j in 0..k {
                a[i * k + j] = dot(g[i], g[j]);
            }
            a[i * k + i] += 1e-10;
            b[i] = dot(g[i], sub(x, p)) - f[i];
        }
        let lam = solve(a, b)?;
        let mut y = p;
        for i in 0..k {
            y = add(y, mul(g[i], lam[i]));
        }
        x = y;
    }
    let ok = shapes.iter().all(|s| s.distance(x).abs() < 1e-3 * tol.max(1e-9)) && dist(x, p) <= 3.0 * tol;
    ok.then_some(x)
}

/// Move each vertex onto the surfaces of the regions around it (vertices only freeform faces
/// touch stay put). A move that would turn a face over, or that does not settle, is not made.
/// Returns the new vertices and how many moved.
pub fn snap(m: &Mesh, regions: &[Region], label: &[u32]) -> (Vec<V3>, usize) {
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); m.v.len()];
    for (f, tri) in m.t.iter().enumerate() {
        if label[f] != NONE {
            for &i in tri {
                let c = m.canon[i as usize] as usize;
                if !around[c].contains(&label[f]) {
                    around[c].push(label[f]);
                }
            }
        }
    }
    let mut v = m.v.clone();
    for i in 0..m.v.len() {
        let labels = &around[m.canon[i] as usize];
        if labels.is_empty() {
            continue;
        }
        let mut ls = labels.clone();
        // a vertex where many regions meet: keep the three largest
        ls.sort_by(|&a, &b| regions[b as usize].area.total_cmp(&regions[a as usize].area));
        ls.truncate(3);
        let shapes: Vec<Shape> = ls.iter().map(|&l| regions[l as usize].fit.shape).collect();
        let tol = ls.iter().map(|&l| regions[l as usize].tol).fold(0.0, f64::max);
        if let Some(x) = meet(m.v[i], &shapes, tol) {
            v[i] = x;
        }
    }
    // undo moves that turn faces over or squash them
    loop {
        let mut undone = 0;
        for (f, tri) in m.t.iter().enumerate() {
            let [a, b, c] = tri.map(|i| v[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let before = m.face_normal[f];
            if m.area[f] > 0.0 && dot(n, before) <= 0.0 {
                for &i in tri {
                    if v[i as usize] != m.v[i as usize] {
                        v[i as usize] = m.v[i as usize];
                        undone += 1;
                    }
                }
            }
        }
        if undone == 0 {
            break;
        }
    }
    // undo moves that make faces pass through each other (where walls nearly touch, a snap of a
    // few microns is enough): the corners of every crossing face that moved go back, and again,
    // until nothing crosses that did not already
    let crossing = |v: &[V3]| -> Vec<(usize, usize)> {
        check::tritri::pairs(v, &m.t, None).into_iter().filter(|x| x.2 == check::tritri::Contact::Cross).map(|x| (x.0, x.1)).collect()
    };
    let before: fixedhash::HashSet<(usize, usize)> = crossing(&m.v).into_iter().collect();
    let mut copies: HashMap<u32, Vec<u32>> = HashMap::default();
    for i in 0..m.v.len() {
        copies.entry(m.canon[i]).or_default().push(i as u32);
    }
    for _ in 0..10 {
        let mut undone = 0;
        for (a, b) in crossing(&v) {
            if before.contains(&(a, b)) {
                continue;
            }
            for f in [a, b] {
                for &i in &m.t[f] {
                    for &k in &copies[&m.canon[i as usize]] {
                        if v[k as usize] != m.v[k as usize] {
                            v[k as usize] = m.v[k as usize];
                            undone += 1;
                        }
                    }
                }
            }
        }
        if undone == 0 {
            break;
        }
    }
    let moved = v.iter().zip(&m.v).filter(|(a, b)| a != b).count();
    (v, moved)
}

/// A tolerance that suits the whole mesh: three times the typical surface noise (the median over
/// a sample of faces), at least 1e-4 of its size.
pub fn mesh_tol(m: &Mesh) -> f64 {
    let n = m.t.len();
    if n == 0 {
        return 1e-6;
    }
    let step = (n / 300).max(1);
    let mut noise: Vec<f64> = (0..n).step_by(step).filter(|&f| m.area[f] > 0.0).map(|f| local_noise(m, f as u32)).collect();
    if noise.is_empty() {
        return (1e-4 * m.diagonal()).max(1e-6);
    }
    noise.sort_by(f64::total_cmp);
    (3.0 * noise[noise.len() / 2]).max(1e-4 * m.diagonal()).max(1e-6)
}
