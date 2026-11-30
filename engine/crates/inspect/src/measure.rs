//! Whole-mesh measurements: deviation of one mesh from another, wall thickness, sections through a
//! plane, and the plane a shape is most nearly mirror-symmetric about.

use fixedhash::HashMap;

use crate::curve2d::{fit_chain, nest, Element, P2};
use crate::la::*;
use crate::mesh::Mesh;

/// `f(i)` for i in 0..n on every core.
pub fn par_map<T: Send + Default + Clone>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get()).min(32);
    let mut out = vec![T::default(); n];
    if n < 2048 || threads == 1 {
        for (i, o) in out.iter_mut().enumerate() {
            *o = f(i);
        }
        return out;
    }
    let chunk = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (c, slice) in out.chunks_mut(chunk).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (k, o) in slice.iter_mut().enumerate() {
                    *o = f(c * chunk + k);
                }
            });
        }
    });
    out
}

#[derive(Clone, Debug, Default)]
pub struct Deviation {
    /// Signed distance of each vertex of the measured mesh from the reference surface (positive
    /// outside it: extra material).
    pub per_vertex: Vec<f64>,
    pub max_out: f64,
    pub max_in: f64,
    pub rms: f64,
    pub mean: f64,
    /// Largest distance either way between the surfaces (both directions sampled at vertices).
    pub hausdorff: f64,
    pub volume: f64,
    pub reference_volume: f64,
}

/// How far `m` is from `reference`.
pub fn deviation(m: &Mesh, reference: &Mesh) -> Deviation {
    let d: Vec<f64> = par_map(m.v.len(), |i| reference.nearest(m.v[i]).map_or(0.0, |x| x.2));
    let back: Vec<f64> = par_map(reference.v.len(), |i| m.nearest(reference.v[i]).map_or(0.0, |x| x.2.abs()));
    let n = d.len().max(1) as f64;
    let max_out = d.iter().copied().fold(0.0, f64::max);
    let max_in = d.iter().copied().fold(0.0, f64::min);
    let rms = (d.iter().map(|x| x * x).sum::<f64>() / n).sqrt();
    let mean = d.iter().sum::<f64>() / n;
    let hausdorff = max_out.max(-max_in).max(back.iter().copied().fold(0.0, f64::max));
    Deviation { per_vertex: d, max_out, max_in, rms, mean, hausdorff, volume: m.volume(), reference_volume: reference.volume() }
}

/// Wall thickness of each face: how far a ray from its middle, straight into the material,
/// travels before it leaves again (infinite where it never does: an open mesh, a sliver).
pub fn face_thickness(m: &Mesh) -> Vec<f64> {
    let eps = 1e-9 * m.diagonal().max(1e-9);
    par_map(m.t.len(), |f| {
        if m.area[f] <= 0.0 {
            return f64::INFINITY;
        }
        let d = mul(m.face_normal[f], -1.0);
        match m.ray(m.centroid(f), d, eps, |g| g == f) {
            Some((g, t)) if dot(m.face_normal[g], d) > 0.0 => t,
            _ => f64::INFINITY,
        }
    })
}

/// Wall thickness at each vertex: the thinnest of the faces around it (see face_thickness;
/// measuring from the vertices themselves would read slanted corners of a coarse mesh as thick).
pub fn thickness(m: &Mesh) -> Vec<f64> {
    let per_face = face_thickness(m);
    let mut v = vec![f64::INFINITY; m.v.len()];
    for (f, t) in m.t.iter().enumerate() {
        for &i in t {
            let c = m.canon[i as usize] as usize;
            v[c] = v[c].min(per_face[f]);
        }
    }
    (0..m.v.len()).map(|i| v[m.canon[i] as usize]).collect()
}

pub struct Section {
    pub origin: V3,
    pub u: V3,
    pub w: V3,
    pub normal: V3,
    pub loops: Vec<SectionLoop>,
}

pub struct SectionLoop {
    /// In plane coordinates (along u, w from origin); outer loops anticlockwise, holes clockwise.
    pub points: Vec<P2>,
    pub closed: bool,
    /// For a hole, the outer loop it is in.
    pub parent: Option<usize>,
    pub length: f64,
    pub area: f64,
}

/// The mesh cut by the plane through `point` facing `normal`: its outline loops.
pub fn section(m: &Mesh, point: V3, normal: V3) -> Section {
    let normal = unit(normal);
    let (u, w) = basis(normal);
    let side: Vec<f64> = m.v.iter().map(|p| dot(sub(*p, point), normal)).collect();
    let up = |i: u32| side[i as usize] >= 0.0;
    let key = |a: u32, b: u32| {
        let (a, b) = (m.canon[a as usize], m.canon[b as usize]);
        (a.min(b), a.max(b))
    };
    let cross_at = |a: u32, b: u32| {
        let (da, db) = (side[a as usize], side[b as usize]);
        let t = da / (da - db);
        add(m.v[a as usize], mul(sub(m.v[b as usize], m.v[a as usize]), t))
    };
    // one segment per face the plane passes through, from edge to edge, the material on its left
    let mut next: HashMap<(u32, u32), (u32, u32)> = HashMap::default();
    let mut at: HashMap<(u32, u32), V3> = HashMap::default();
    for t in &m.t {
        // walking the face's edges in winding order, the plane is crossed once going down and
        // once coming back up: the segment runs from the one to the other, so neighbouring faces
        // always agree (even when the plane runs exactly through corners)
        let (mut down, mut back_up) = (None, None);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if up(a) != up(b) {
                let kk = key(a, b);
                at.entry(kk).or_insert_with(|| cross_at(a, b));
                if up(a) { down = Some(kk) } else { back_up = Some(kk) }
            }
        }
        if let (Some(from), Some(to)) = (down, back_up) {
            next.insert(from, to);
        }
    }
    let to2 = |p: V3| -> P2 {
        let d = sub(p, point);
        [dot(d, u), dot(d, w)]
    };
    let mut has_prev: fixedhash::HashSet<(u32, u32)> = next.values().copied().collect();
    let mut loops_raw: Vec<(Vec<P2>, bool)> = Vec::new();
    let mut used: fixedhash::HashSet<(u32, u32)> = fixedhash::HashSet::default();
    // open chains first (from starts nothing leads to), then the closed loops
    let mut starts: Vec<(u32, u32)> = next.keys().filter(|k| !has_prev.contains(k)).copied().collect();
    starts.sort_unstable();
    let mut rest: Vec<(u32, u32)> = next.keys().copied().collect();
    rest.sort_unstable();
    for (s, open) in starts.into_iter().map(|s| (s, true)).chain(rest.into_iter().map(|s| (s, false))) {
        if used.contains(&s) {
            continue;
        }
        let mut pts = Vec::new();
        let mut k = s;
        loop {
            used.insert(k);
            pts.push(to2(at[&k]));
            match next.get(&k) {
                Some(n) if *n == s => break,
                Some(n) if !used.contains(n) => k = *n,
                Some(n) => {
                    pts.push(to2(at[n]));
                    break;
                }
                None => break,
            }
        }
        let closed = !open && next.get(&k) == Some(&s);
        if pts.len() >= 2 {
            loops_raw.push((pts, closed));
        }
    }
    has_prev.clear();
    let mut rings: Vec<Vec<P2>> = loops_raw.iter().map(|(p, _)| p.clone()).collect();
    let closed_flags: Vec<bool> = loops_raw.iter().map(|(_, c)| *c).collect();
    // nesting only means something for closed loops; keep the open ones' order
    let mut closed_rings: Vec<Vec<P2>> = rings.iter().zip(&closed_flags).filter(|(_, c)| **c).map(|(r, _)| r.clone()).collect();
    let parents = nest(&mut closed_rings);
    let mut ci = 0;
    let mut loops = Vec::new();
    let closed_index: Vec<usize> = (0..rings.len()).filter(|&i| closed_flags[i]).collect();
    for (i, r) in rings.iter_mut().enumerate() {
        let parent = if closed_flags[i] {
            *r = closed_rings[ci].clone();
            let p = parents[ci].map(|j| closed_index[j]);
            ci += 1;
            p
        } else {
            None
        };
        let n = r.len();
        let segs = if closed_flags[i] { n } else { n - 1 };
        let length = (0..segs).map(|k| {
            let (a, b) = (r[k], r[(k + 1) % n]);
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
        }).sum();
        let area = if closed_flags[i] { crate::curve2d::area(r) } else { 0.0 };
        loops.push(SectionLoop { points: r.clone(), closed: closed_flags[i], parent, length, area });
    }
    Section { origin: point, u, w, normal, loops }
}

/// A section loop read as lines, arcs and circles.
pub fn read_loop(l: &SectionLoop, tol: f64) -> (Vec<Element>, Vec<P2>) {
    let f = fit_chain(&l.points, l.closed, tol);
    (f.elements, f.polyline)
}

/// The ellipse that best matches a closed outline: (center, semi-axes a >= b, angle of a).
pub fn ellipse(points: &[P2]) -> Option<(P2, f64, f64, f64)> {
    if points.len() < 5 {
        return None;
    }
    let n = points.len() as f64;
    let c = [points.iter().map(|p| p[0]).sum::<f64>() / n, points.iter().map(|p| p[1]).sum::<f64>() / n];
    // start from the outline's second moments
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in points {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    let theta = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (s, co) = theta.sin_cos();
    let (mut a, mut b) = (0.0f64, 0.0f64);
    for p in points {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        a = a.max((x * co + y * s).abs());
        b = b.max((-x * s + y * co).abs());
    }
    let (x, _) = levenberg_marquardt(vec![c[0], c[1], a, b, theta], points.len(), 60, |x, out| {
        let (s, co) = x[4].sin_cos();
        let (a, b) = (x[2].abs().max(1e-12), x[3].abs().max(1e-12));
        for (o, p) in out.iter_mut().zip(points) {
            let (dx, dy) = (p[0] - x[0], p[1] - x[1]);
            let (u, v) = (dx * co + dy * s, -dx * s + dy * co);
            // approximately the distance from the ellipse
            let k = ((u / a).powi(2) + (v / b).powi(2)).sqrt();
            *o = (k - 1.0) * (u * u + v * v).sqrt() / k.max(1e-12);
        }
    });
    let (a, b, t) = (x[2].abs(), x[3].abs(), x[4]);
    let (a, b, t) = if a >= b { (a, b, t) } else { (b, a, t + std::f64::consts::FRAC_PI_2) };
    Some(([x[0], x[1]], a, b, t.rem_euclid(std::f64::consts::PI)))
}

/// The plane `m` is most nearly mirror-symmetric about, refined from a first guess: each vertex's
/// mirror image is matched to the nearest surface point, the plane moved to halve those pairs, the
/// worst quarter of pairs ignored (where the shape really is lopsided). Returns (point, normal,
/// RMS mismatch of the pairs kept).
pub fn symmetry(m: &Mesh, point: V3, normal: V3, iterations: usize) -> (V3, V3, f64) {
    let step = (m.v.len() / 6000).max(1);
    let sample: Vec<V3> = m.v.iter().step_by(step).copied().collect();
    let (mut p, mut n) = (point, unit(normal));
    let mut rms = f64::INFINITY;
    for _ in 0..iterations {
        let pairs: Vec<(V3, V3, f64)> = par_map(sample.len(), |i| {
            let s = sample[i];
            let mirrored = sub(s, mul(n, 2.0 * dot(sub(s, p), n)));
            match m.nearest(mirrored) {
                // q, the surface point nearest s's mirror image, is s's partner across the plane
                Some((_, q, _)) => (s, q, dist(q, mirrored)),
                None => (s, s, f64::INFINITY),
            }
        });
        let mut err: Vec<f64> = pairs.iter().map(|x| x.2).collect();
        err.sort_by(f64::total_cmp);
        let cut = err[(err.len() * 3 / 4).min(err.len() - 1)];
        let kept: Vec<&(V3, V3, f64)> = pairs.iter().filter(|x| x.2 <= cut && x.2.is_finite()).collect();
        if kept.len() < 10 {
            break;
        }
        // the plane halves each pair: square to s - q, through their middle
        let mut nsum = [0.0; 3];
        let mut psum = [0.0; 3];
        for (s, partner, _) in &kept {
            let mut d = sub(*s, *partner);
            if dot(d, n) < 0.0 {
                d = mul(d, -1.0);
            }
            nsum = add(nsum, d);
            psum = add(psum, mul(add(*s, *partner), 0.5));
        }
        let new_n = unit(nsum);
        let new_p = mul(psum, 1.0 / kept.len() as f64);
        let new_rms = (kept.iter().map(|x| x.2 * x.2).sum::<f64>() / kept.len() as f64).sqrt();
        let moved = dist(new_p, p) + norm(sub(new_n, n));
        if norm(nsum) > 0.0 && dot(new_n, n) > 0.9 {
            n = new_n;
            // keep the plane's point near the first guess (it may slide along the plane)
            p = add(point, mul(n, dot(sub(new_p, point), n)));
        }
        rms = new_rms;
        if moved < 1e-9 * m.diagonal().max(1e-9) {
            break;
        }
    }
    (p, n, rms)
}
