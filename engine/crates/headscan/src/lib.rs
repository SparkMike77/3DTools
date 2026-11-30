//! Head clean-up and reshaping, in the object's world frame: Z up, the face towards -Y.
//!
//! Rebuild: rays go out from a centre point over a subdivided cube pushed onto the sphere, and
//! keep the farthest surface they cross. Directions that find nothing (holes) get distances
//! interpolated smoothly from their neighbours (a harmonic fill), so the result is always one
//! closed surface; an open bottom (a scan cut at the neck) can be closed flat instead. Spikes
//! (single directions far from their neighbours) are dropped and refilled.
//!
//! Mirror: keep one half (cut by the caller), reflect it, and join the two along the plane.
//!
//! Reshape: for each height, x and y are scaled about that height's centre by ratios following a
//! smooth curve through the control heights; that never folds the surface over itself.


#[cfg(test)]
mod tests;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

/// The top control point sits this far up; the crown above it follows it.
pub const TOP: f64 = 0.9;

use std::f64::consts::PI;

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn bounds(v: &[P3]) -> (P3, P3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

pub fn signed_volume(v: &[P3], f: &[Tri]) -> f64 {
    f.iter().map(|t| dot(v[t[0] as usize], cross(v[t[1] as usize], v[t[2] as usize]))).sum::<f64>() / 6.0
}

// --- rebuild ---------------------------------------------------------------------------------

/// Directions on a subdivided cube pushed out onto the sphere (equal-angle spacing): even
/// triangles everywhere, no poles. (directions, triangles facing out)
pub fn cube_sphere(g: usize) -> (Vec<P3>, Vec<Tri>) {
    let s: Vec<f64> = (0..=g).map(|i| (-PI / 4.0 + (PI / 2.0) * i as f64 / g as f64).tan()).collect();
    let n1 = g + 1;
    let idx = |i: usize, j: usize| (i * n1 + j) as u32;
    let mut quad: Vec<Tri> = Vec::new();
    for i in 0..g {
        for j in 0..g {
            quad.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
        }
    }
    for i in 0..g {
        for j in 0..g {
            quad.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    let mut pts: Vec<P3> = Vec::new();
    let mut tris: Vec<Tri> = Vec::new();
    for axis in 0..3 {
        for sign in [1.0, -1.0] {
            let base = pts.len() as u32;
            let face: Vec<P3> = (0..n1 * n1)
                .map(|k| {
                    let (i, j) = (k / n1, k % n1);
                    let mut p = [0.0; 3];
                    p[axis] = sign;
                    p[(axis + 1) % 3] = s[i];
                    p[(axis + 2) % 3] = s[j];
                    p
                })
                .collect();
            let inward = quad
                .iter()
                .filter(|q| {
                    let [a, b, c] = q.map(|x| face[x as usize]);
                    dot(cross(sub(b, a), sub(c, a)), a) < 0.0
                })
                .count();
            let flip = inward as f64 / quad.len() as f64 > 0.5;
            tris.extend(quad.iter().map(|q| {
                let t = q.map(|x| x + base);
                if flip { [t[2], t[1], t[0]] } else { t }
            }));
            pts.extend(face);
        }
    }
    // shared corners and edges between the cube's faces: one direction each
    let key = |p: &P3| p.map(|x| (x * (4 * g) as f64).round_ties_even() as i64);
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by_key(|&i| key(&pts[i])); // stable: the first of equal keys stands for them
    let mut inv = vec![0u32; pts.len()];
    let mut dirs: Vec<P3> = Vec::new();
    let mut last: Option<[i64; 3]> = None;
    for &i in &order {
        let k = key(&pts[i]);
        if last != Some(k) {
            let p = pts[i];
            let l = norm(p);
            dirs.push(p.map(|x| x / l));
            last = Some(k);
        }
        inv[i] = dirs.len() as u32 - 1;
    }
    (dirs, tris.iter().map(|t| t.map(|x| inv[x as usize])).collect())
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(2.0 * PI) - PI
}

fn angles(d: P3) -> (f64, f64) {
    let r = norm(d);
    let r = if r == 0.0 { 1e-12 } else { r };
    ((d[2] / r).clamp(-1.0, 1.0).acos(), d[1].atan2(d[0]).rem_euclid(2.0 * PI))
}

/// The farthest hit along each direction from `c` (-inf where nothing is hit). Rays and
/// triangles meet in latitude/longitude bins (nbt x 2 nbt).
fn cast(v: &[P3], f: &[Tri], c: P3, dirs: &[P3], nbt: usize, progress: &mut dyn FnMut(f64)) -> Vec<f64> {
    let nbp = 2 * nbt;
    let (dth, dph) = (PI / nbt as f64, 2.0 * PI / nbp as f64);
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); nbt * nbp];
    for (i, &d) in dirs.iter().enumerate() {
        let (t, p) = angles(d);
        let b = ((t / dth) as usize).min(nbt - 1) * nbp + ((p / dph) as usize).min(nbp - 1);
        bins[b].push(i as u32);
    }
    let ang: Vec<(f64, f64)> = v.iter().map(|&p| angles(sub(p, c))).collect();
    let (lo, hi) = bounds(v);
    let scale = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let eps = 1e-14 * scale * scale;
    let mut best = vec![f64::NEG_INFINITY; dirs.len()];
    for (fi, tri) in f.iter().enumerate() {
        let tt = tri.map(|i| ang[i as usize].0);
        let pp = tri.map(|i| ang[i as usize].1);
        let (q1, q2) = (wrap(pp[1] - pp[0]), wrap(pp[2] - pp[0]));
        let lo_p = pp[0] + 0f64.min(q1.min(q2));
        let hi_p = pp[0] + 0f64.max(q1.max(q2));
        let wind = q1 + wrap(pp[2] - pp[1]) + wrap(pp[0] - pp[2]);
        let pole = wind.abs() > PI; // the triangle goes round the vertical axis
        let mut tlo = tt[0].min(tt[1]).min(tt[2]);
        let mut thi = tt[0].max(tt[1]).max(tt[2]);
        let up = pole && (tt[0] + tt[1] + tt[2]) / 3.0 < PI / 2.0;
        if up {
            tlo = 0.0;
        }
        if pole && !up {
            thi = PI;
        }
        let clip = |x: i64| x.clamp(0, nbt as i64 - 1) as usize;
        let k0 = clip((tlo / dth).floor() as i64 - 1);
        let k1 = clip((thi / dth).floor() as i64 + 1);
        let full = pole || k0 == 0 || k1 == nbt - 1 || hi_p - lo_p > PI / 2.0;
        let (c0, nc) = if full {
            (0i64, nbp as i64)
        } else {
            let c0 = (lo_p / dph).floor() as i64 - 1;
            (c0, ((hi_p / dph).floor() as i64 + 1 - c0 + 1).min(nbp as i64))
        };
        let a = v[tri[0] as usize];
        let e1 = sub(v[tri[1] as usize], a);
        let e2 = sub(v[tri[2] as usize], a);
        let s = sub(c, a);
        let q = cross(s, e1);
        let tq = dot(e2, q);
        for kk in k0..=k1 {
            for j in 0..nc {
                let cell = kk * nbp + (c0 + j).rem_euclid(nbp as i64) as usize;
                for &ry in &bins[cell] {
                    let d = dirs[ry as usize];
                    let p = cross(d, e2);
                    let det = dot(e1, p);
                    if det.abs() <= eps {
                        continue;
                    }
                    let inv = 1.0 / det;
                    let u = dot(s, p) * inv;
                    let vv = dot(d, q) * inv;
                    let t = tq * inv;
                    if u >= -1e-9 && vv >= -1e-9 && u + vv <= 1.0 + 1e-9 && t > 0.0 && t > best[ry as usize] {
                        best[ry as usize] = t;
                    }
                }
            }
        }
        if fi % 4096 == 0 {
            progress(0.8 * fi as f64 / f.len() as f64);
        }
    }
    best
}

/// Unique undirected edges of the triangles.
fn edge_list(f: &[Tri]) -> (Vec<u32>, Vec<u32>) {
    let mut e: Vec<(u32, u32)> = f.iter().flat_map(|t| (0..3).map(move |k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])))).collect();
    e.sort_unstable();
    e.dedup();
    e.into_iter().unzip()
}

fn neighbours(n: usize, a: &[u32], b: &[u32]) -> Vec<Vec<u32>> {
    let mut nb = vec![Vec::new(); n];
    for (&x, &y) in a.iter().zip(b) {
        nb[x as usize].push(y);
        nb[y as usize].push(x);
    }
    nb
}

fn median(mut x: Vec<f64>) -> f64 {
    x.sort_by(f64::total_cmp);
    let k = x.len();
    if k == 0 {
        f64::NAN
    } else if k % 2 == 1 {
        x[k / 2]
    } else {
        (x[k / 2 - 1] + x[k / 2]) / 2.0
    }
}

#[derive(Debug, Default, Clone)]
pub struct RebuildLog {
    pub rays: usize,
    /// fraction of directions that found no surface
    pub filled: f64,
    /// the same within 45 degrees of straight up
    pub top_filled: f64,
    /// "closed" (scanned), "flat" (closed on the base plane), "rounded"
    pub bottom: &'static str,
    pub spikes: usize,
    pub notes: Vec<String>,
}

/// One closed surface through the outermost skin of the mesh, seen from `centre` (the middle of
/// its bounding box by default). `resolution`: the spacing of the new surface in mm at the widest.
pub fn rebuild(v: &[P3], f: &[Tri], resolution: f64, flat_bottom: bool, smooth: usize, centre: Option<P3>, progress: &mut dyn FnMut(f64)) -> Result<(Vec<P3>, Vec<Tri>, RebuildLog), String> {
    if f.is_empty() {
        return Err("the object has no triangles".into());
    }
    let mut log = RebuildLog::default();
    let mut used: Vec<u32> = f.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let (lo, hi) = bounds(&used.iter().map(|&i| v[i as usize]).collect::<Vec<_>>());
    let c = centre.unwrap_or([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0));
    let r_max = v.iter().map(|&p| norm(sub(p, c))).fold(0.0, f64::max);
    let res = resolution.max(r_max / 1000.0);
    let g = ((PI * r_max / (2.0 * res)).ceil() as usize).clamp(16, 400);
    let (dirs, f2) = cube_sphere(g);
    // long edges bend away from the bins their corners land in: split them
    let longest = f.iter().flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3]))).map(|(a, b)| norm(sub(v[a as usize], v[b as usize]))).fold(0.0, f64::max);
    let (vv, ff) = if longest > 4.0 * res {
        let (a, b, _) = texture::subdivide(v, f, 2.0 * res, None, &mut |_| {});
        (a, b)
    } else {
        (v.to_vec(), f.to_vec())
    };
    let best = cast(&vv, &ff, c, &dirs, g.max(8), progress);
    log.rays = dirs.len();
    let mut known: Vec<bool> = best.iter().map(|x| x.is_finite()).collect();
    if !known.iter().any(|&k| k) {
        return Err("the rays from the middle found no surface: is the object hollow or open on every side?".into());
    }
    let (ea, eb) = edge_list(&f2);
    let nb = neighbours(dirs.len(), &ea, &eb);
    let n = dirs.len();
    log.filled = 1.0 - known.iter().filter(|&&k| k).count() as f64 / n as f64;
    let upper: Vec<usize> = (0..n).filter(|&i| dirs[i][2] > (PI / 4.0).cos()).collect();
    log.top_filled = 1.0 - upper.iter().filter(|&&i| known[i]).count() as f64 / upper.len().max(1) as f64;

    // the base plane, and the hole round the lowest direction (a scan open at the neck)
    let plane: Vec<f64> = dirs.iter().map(|d| if d[2] < -1e-9 { (lo[2] - c[2]) / d[2] } else { f64::INFINITY }).collect();
    let mut bottom_hole = vec![false; n];
    let low = (0..n).min_by(|&i, &j| dirs[i][2].total_cmp(&dirs[j][2])).unwrap();
    if !known[low] {
        let ids: Vec<u32> = (0..n as u32).filter(|&i| !known[i as usize]).collect();
        let mut pos = vec![u32::MAX; n];
        for (k, &i) in ids.iter().enumerate() {
            pos[i as usize] = k as u32;
        }
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for (&x, &y) in ea.iter().zip(&eb) {
            if pos[x as usize] != u32::MAX && pos[y as usize] != u32::MAX {
                a.push(pos[x as usize]);
                b.push(pos[y as usize]);
            }
        }
        let (_, lab) = spatial::graph::components(ids.len(), &a, &b);
        let mine = lab[pos[low] as usize];
        for (k, &i) in ids.iter().enumerate() {
            if lab[k] == mine {
                bottom_hole[i as usize] = true;
            }
        }
    }
    let fill = |known: &[bool]| {
        let vals: Vec<f64> = best.iter().zip(known).map(|(&b, &k)| if k { b } else { 0.0 }).collect();
        if known.iter().all(|&k| k) { vals } else { spatial::solve::harmonic(n, &ea, &eb, &vals, known) }
    };
    let mut r = fill(&known);
    // spikes: a direction far from its neighbours' consensus is refilled from them
    let tol = (3.0 * res).max(4.0);
    let spike: Vec<bool> = (0..n).map(|i| known[i] && (r[i] - median(nb[i].iter().map(|&j| r[j as usize]).collect())).abs() > tol).collect();
    let spikes = spike.iter().filter(|&&s| s).count();
    if spikes > 0 {
        log.spikes = spikes;
        for i in 0..n {
            known[i] &= !spike[i];
        }
        r = fill(&known);
    }
    progress(0.9);
    if flat_bottom {
        for i in 0..n {
            if bottom_hole[i] {
                r[i] = r[i].min(plane[i]);
            }
        }
    }
    for _ in 0..smooth {
        let mut sum = vec![0.0; n];
        for (&x, &y) in ea.iter().zip(&eb) {
            sum[x as usize] += r[y as usize];
            sum[y as usize] += r[x as usize];
        }
        for i in 0..n {
            r[i] += 0.5 * (sum[i] / nb[i].len() as f64 - r[i]);
        }
    }
    if flat_bottom {
        for i in 0..n {
            r[i] = r[i].min(plane[i]); // nothing below the base, and the base stays flat
        }
    }
    log.bottom = if !bottom_hole.iter().any(|&b| b) { "closed" } else if flat_bottom { "flat" } else { "rounded" };
    let v2: Vec<P3> = dirs.iter().zip(&r).map(|(d, &x)| [c[0] + d[0] * x, c[1] + d[1] * x, c[2] + d[2] * x]).collect();
    let f2 = if signed_volume(&v2, &f2) < 0.0 { f2.iter().map(|t| [t[2], t[1], t[0]]).collect() } else { f2 };
    if log.filled > 0.001 {
        log.notes.push(format!("filled {:.1}% of the surface that the scan was missing", log.filled * 100.0));
    }
    if log.top_filled > 0.001 {
        log.notes.push(format!("top of the head: {:.0}% filled in", log.top_filled * 100.0));
    } else {
        log.notes.push("top of the head: scanned, closed".into());
    }
    if log.bottom == "flat" {
        log.notes.push("open bottom closed flat".into());
    }
    if log.spikes > 0 {
        log.notes.push(format!("{} spikes smoothed away", log.spikes));
    }
    progress(1.0);
    Ok((v2, f2, log))
}

// --- symmetry --------------------------------------------------------------------------------

/// A small, repeatable random number source (SplitMix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `n` points spread over the surface by area.
fn surface_samples(v: &[P3], f: &[Tri], n: usize, seed: u64) -> Vec<P3> {
    let mut cum = Vec::with_capacity(f.len());
    let mut total = 0.0;
    for t in f {
        let [a, b, c] = t.map(|i| v[i as usize]);
        total += norm(cross(sub(b, a), sub(c, a)));
        cum.push(total);
    }
    let mut rng = Rng(seed);
    (0..n)
        .map(|_| {
            let x = rng.next() * total;
            let fi = cum.partition_point(|&c| c < x).min(f.len() - 1);
            let [a, b, c] = f[fi].map(|i| v[i as usize]);
            let (mut u, mut w) = (rng.next(), rng.next());
            if u + w > 1.0 {
                u = 1.0 - u;
                w = 1.0 - w;
            }
            [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * w)
        })
        .collect()
}

fn reflect(p: P3, point: P3, n: P3) -> P3 {
    let d = 2.0 * dot(sub(p, point), n);
    [p[0] - d * n[0], p[1] - d * n[1], p[2] - d * n[2]]
}

/// Minimise `f` by the Nelder-Mead simplex from `x0`: (best x, its value).
pub fn nelder_mead(f: &mut dyn FnMut(&[f64]) -> f64, x0: &[f64], xatol: f64, fatol: f64, maxiter: usize) -> (Vec<f64>, f64) {
    let n = x0.len();
    let mut simplex: Vec<Vec<f64>> = vec![x0.to_vec()];
    for i in 0..n {
        let mut x = x0.to_vec();
        x[i] += if x0[i] != 0.0 { 0.05 * x0[i] } else { 0.00025 };
        simplex.push(x);
    }
    let mut vals: Vec<f64> = simplex.iter().map(|x| f(x)).collect();
    let lerp = |a: &[f64], b: &[f64], t: f64| -> Vec<f64> { a.iter().zip(b).map(|(x, y)| x + t * (y - x)).collect() };
    for _ in 0..maxiter {
        let mut order: Vec<usize> = (0..=n).collect();
        order.sort_by(|&i, &j| vals[i].total_cmp(&vals[j]));
        simplex = order.iter().map(|&i| simplex[i].clone()).collect();
        vals = order.iter().map(|&i| vals[i]).collect();
        let xs = simplex[1..].iter().map(|s| s.iter().zip(&simplex[0]).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
        let fs = vals[1..].iter().map(|v| (v - vals[0]).abs()).fold(0.0, f64::max);
        if xs <= xatol && fs <= fatol {
            break;
        }
        let centre: Vec<f64> = (0..n).map(|k| simplex[..n].iter().map(|s| s[k]).sum::<f64>() / n as f64).collect();
        let worst = simplex[n].clone();
        let xr = lerp(&centre, &worst, -1.0);
        let fr = f(&xr);
        if fr < vals[0] {
            let xe = lerp(&centre, &worst, -2.0);
            let fe = f(&xe);
            if fe < fr {
                simplex[n] = xe;
                vals[n] = fe;
            } else {
                simplex[n] = xr;
                vals[n] = fr;
            }
        } else if fr < vals[n - 1] {
            simplex[n] = xr;
            vals[n] = fr;
        } else {
            let xc = if fr >= vals[n] { lerp(&centre, &worst, 0.5) } else { lerp(&centre, &xr, 0.5) };
            let fc = f(&xc);
            if fc < fr.min(vals[n]) {
                simplex[n] = xc;
                vals[n] = fc;
            } else {
                for k in 1..=n {
                    simplex[k] = lerp(&simplex[0].clone(), &simplex[k], 0.5);
                    vals[k] = f(&simplex[k]);
                }
            }
        }
    }
    let i = (0..=n).min_by(|&i, &j| vals[i].total_cmp(&vals[j])).unwrap();
    (simplex[i].clone(), vals[i])
}

pub struct Middle {
    pub point: P3,
    pub normal: P3,
    /// the average left-right mismatch in mm
    pub mismatch: f64,
    pub angle: f64,
}

/// The upright plane the object is most nearly mirror-symmetric about, searched within 35
/// degrees of facing X (left-right for a head facing -Y).
pub fn find_middle(v: &[P3], f: &[Tri]) -> Middle {
    let dense = surface_samples(v, f, 60000, 1); // dense: the mismatch is not sample spacing
    let flat: Vec<f64> = dense.iter().flatten().copied().collect();
    let tree = spatial::kdtree::KdTree::new(&flat, 3);
    let s = surface_samples(v, f, 4000, 0);
    let (lo, hi) = bounds(&s);
    let c0 = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let width = if hi[0] - lo[0] > 0.0 { hi[0] - lo[0] } else { 1.0 };
    let cap = 0.1 * (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let keep = (0.75 * s.len() as f64) as usize;
    let mut cost = |x: &[f64]| -> f64 {
        let a = x[0].to_radians();
        let n = [a.cos(), a.sin(), 0.0];
        let p = [c0[0] + x[1] * n[0], c0[1] + x[1] * n[1], c0[2]];
        let mut d: Vec<f64> = s.iter().map(|&q| tree.nearest(&reflect(q, p, n), f64::INFINITY).map_or(cap, |h| h.0.min(cap))).collect();
        d.select_nth_unstable_by(keep, f64::total_cmp); // a dent or bump on one side is ignored
        d[..keep].iter().sum::<f64>() / keep as f64
    };
    let mut grid: Vec<(f64, f64, f64)> = Vec::new();
    for ai in 0..15 {
        let a = -35.0 + 5.0 * ai as f64;
        for oi in 0..17 {
            let o = (-0.2 + 0.4 * oi as f64 / 16.0) * width;
            grid.push((cost(&[a, o]), a, o));
        }
    }
    grid.sort_by(|p, q| p.0.total_cmp(&q.0));
    // refine from the three best starting points: one alone can settle in a poor local minimum
    let mut x = vec![grid[0].1, grid[0].2];
    let mut fun = f64::INFINITY;
    for &(_, a, o) in grid.iter().take(3) {
        let (xi, fi) = nelder_mead(&mut cost, &[a, o], 0.05, 1e-4, 400);
        if fi < fun {
            x = xi;
            fun = fi;
        }
    }
    let a = x[0].to_radians();
    let n = [a.cos(), a.sin(), 0.0];
    Middle { point: [c0[0] + x[1] * n[0], c0[1] + x[1] * n[1], c0[2]], normal: n, mismatch: fun, angle: x[0] }
}

/// `keep` (the half on the side `normal` points into, cut at the plane) mirrored across the plane
/// and joined to itself there.
pub fn mirror_join(v: &[P3], f: &[Tri], point: P3, normal: P3) -> (Vec<P3>, Vec<Tri>) {
    let l = norm(normal);
    let n = normal.map(|x| x / l);
    let mut v = v.to_vec();
    let (lo, hi) = bounds(&v);
    let scale = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let mut on = vec![false; v.len()];
    for (i, p) in v.iter_mut().enumerate() {
        let d = dot(sub(*p, point), n);
        if d.abs() < 1e-6 * scale {
            on[i] = true;
            *p = [p[0] - d * n[0], p[1] - d * n[1], p[2] - d * n[2]]; // exactly on the plane
        }
    }
    // drop the cut face; the mirror closes it
    let f: Vec<Tri> = f
        .iter()
        .filter(|t| {
            let [a, b, c] = t.map(|i| v[i as usize]);
            let fnrm = cross(sub(b, a), sub(c, a));
            !(t.iter().all(|&i| on[i as usize]) && dot(fnrm, n).abs() >= 0.99 * norm(fnrm).max(1e-30))
        })
        .copied()
        .collect();
    let nv = v.len() as u32;
    let vm: Vec<P3> = v.iter().map(|&p| reflect(p, point, n)).collect();
    let fm: Vec<Tri> = f.iter().map(|t| [t[2], t[1], t[0]].map(|i| if on[i as usize] { i } else { i + nv })).collect();
    let all: Vec<Tri> = f.iter().chain(&fm).copied().collect();
    let both: Vec<P3> = v.iter().chain(&vm).copied().collect();
    let mut used: Vec<u32> = all.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let mut remap = vec![u32::MAX; both.len()];
    for (k, &u) in used.iter().enumerate() {
        remap[u as usize] = k as u32;
    }
    (used.iter().map(|&u| both[u as usize]).collect(), all.iter().map(|t| t.map(|i| remap[i as usize])).collect())
}

// --- profiles ----------------------------------------------------------------------------------

fn interp(x: f64, xp: &[f64], fp: &[f64]) -> f64 {
    if x <= xp[0] {
        return fp[0];
    }
    if x >= xp[xp.len() - 1] {
        return fp[fp.len() - 1];
    }
    let j = xp.partition_point(|&a| a <= x).max(1) - 1;
    let t = (x - xp[j]) / (xp[j + 1] - xp[j]);
    fp[j] + t * (fp[j + 1] - fp[j])
}

/// Catmull-Rom through `values` spread evenly over [0, TOP], constant beyond.
pub fn spline(values: &[f64], t: f64) -> f64 {
    let r = values;
    if r.len() < 2 {
        return r.first().copied().unwrap_or(1.0);
    }
    let tt = (t / TOP).clamp(0.0, 1.0) * (r.len() - 1) as f64;
    let i = (tt.floor() as usize).min(r.len() - 2);
    let f = tt - i as f64;
    let p = |k: usize| -> f64 {
        // mirrored ends
        if k == 0 {
            2.0 * r[0] - r[1]
        } else if k == r.len() + 1 {
            2.0 * r[r.len() - 1] - r[r.len() - 2]
        } else {
            r[k - 1]
        }
    };
    let (p0, p1, p2, p3) = (p(i), p(i + 1), p(i + 2), p(i + 3));
    0.5 * (2.0 * p1 + (-p0 + p2) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f * f * f)
}

#[derive(Debug, Clone)]
pub struct Measure {
    pub z0: f64,
    pub height: f64,
    pub t: Vec<f64>,
    pub xmin: Vec<f64>,
    pub xmax: Vec<f64>,
    pub ymin: Vec<f64>,
    pub ymax: Vec<f64>,
    pub controls: Vec<f64>,
    pub cx: Vec<f64>,
    pub cy: Vec<f64>,
    pub width: Vec<f64>,
    pub depth: Vec<f64>,
    pub breadth: f64,
    pub length: f64,
    pub circumference: f64,
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    if n == 1 {
        return vec![a];
    }
    let step = (b - a) / (n - 1) as f64;
    (0..n).map(|i| if i + 1 == n { b } else { a + i as f64 * step }).collect()
}

/// Front and side silhouettes by height, and the head measurements.
pub fn measure(v: &[P3], f: &[Tri], controls: usize, levels: usize) -> Result<Measure, String> {
    if f.is_empty() {
        return Err("the object has no triangles".into());
    }
    let (ea, eb) = edge_list(f);
    let z0 = v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let z1 = v.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let h = z1 - z0;
    if h <= 0.0 {
        return Err("the object is flat".into());
    }
    let t = linspace(0.005, 0.995, levels);
    let mut ext = vec![[f64::NAN; 4]; levels];
    let mut circ: f64 = 0.0;
    let band = if h > 140.0 { (h - 130.0, h - 60.0) } else { (0.35 * h, 0.75 * h) };
    for (i, &ti) in t.iter().enumerate() {
        let z = z0 + ti * h + 1e-9 * h;
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for (&a, &b) in ea.iter().zip(&eb) {
            let (pa, pb) = (v[a as usize], v[b as usize]);
            let (za, zb) = (pa[2] - z, pb[2] - z);
            if za * zb < 0.0 {
                let s = za / (za - zb);
                pts.push([pa[0] + (pb[0] - pa[0]) * s, pa[1] + (pb[1] - pa[1]) * s]);
            }
        }
        if pts.len() < 3 {
            continue;
        }
        let mut e = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
        for p in &pts {
            e[0] = e[0].min(p[0]);
            e[1] = e[1].max(p[0]);
            e[2] = e[2].min(p[1]);
            e[3] = e[3].max(p[1]);
        }
        ext[i] = e;
        if band.0 <= z - z0 && z - z0 <= band.1 {
            if let Ok(ring) = spatial::hull::hull2d(&pts) {
                let k = ring.len();
                let per: f64 = (0..k).map(|j| {
                    let (a, b) = (pts[ring[j] as usize], pts[ring[(j + 1) % k] as usize]);
                    (a[0] - b[0]).hypot(a[1] - b[1])
                }).sum();
                circ = circ.max(per);
            }
        }
    }
    let ok: Vec<usize> = (0..levels).filter(|&i| ext[i][0].is_finite()).collect();
    if ok.len() < 2 {
        return Err("could not slice the object".into());
    }
    let tk: Vec<f64> = ok.iter().map(|&i| t[i]).collect();
    let col = |k: usize| -> Vec<f64> {
        let fk: Vec<f64> = ok.iter().map(|&i| ext[i][k]).collect();
        t.iter().map(|&x| interp(x, &tk, &fk)).collect()
    };
    let (xmin, xmax, ymin, ymax) = (col(0), col(1), col(2), col(3));
    let tc = linspace(0.0, TOP, controls);
    let at = |vals: Vec<f64>| -> Vec<f64> { tc.iter().map(|&x| interp(x, &t, &vals)).collect() };
    let cx = at(xmin.iter().zip(&xmax).map(|(a, b)| (a + b) / 2.0).collect());
    let cy = at(ymin.iter().zip(&ymax).map(|(a, b)| (a + b) / 2.0).collect());
    let width = at(xmin.iter().zip(&xmax).map(|(a, b)| (b - a) / 2.0).collect());
    let depth = at(ymin.iter().zip(&ymax).map(|(a, b)| (b - a) / 2.0).collect());
    let breadth = xmin.iter().zip(&xmax).map(|(a, b)| b - a).fold(f64::NEG_INFINITY, f64::max);
    let length = ymin.iter().zip(&ymax).map(|(a, b)| b - a).fold(f64::NEG_INFINITY, f64::max);
    Ok(Measure { z0, height: h, t, xmin, xmax, ymin, ymax, controls: tc, cx, cy, width, depth, breadth, length, circumference: circ })
}

/// Stretch the mesh so its half-width and half-depth at the control heights become `width` and
/// `depth` (bottom first), and its height scales by `height_scale`.
pub fn reshape(v: &[P3], f: &[Tri], width: &[f64], depth: &[f64], height_scale: f64, progress: &mut dyn FnMut(f64)) -> Result<(Vec<P3>, Vec<Tri>), String> {
    if width.len() != depth.len() || width.len() < 2 {
        return Err("width and depth need the same number of points, at least 2".into());
    }
    if width.iter().chain(depth).any(|&x| !(x > 0.0)) || !(height_scale > 0.0) {
        return Err("every width, depth and the height must be above 0".into());
    }
    let m = measure(v, f, width.len(), 90)?;
    let sx: Vec<f64> = width.iter().zip(&m.width).map(|(w, mw)| w / mw.max(1e-6)).collect();
    let sy: Vec<f64> = depth.iter().zip(&m.depth).map(|(d, md)| d / md.max(1e-6)).collect();
    let close = |a: &[f64]| a.iter().all(|&x| (x - 1.0).abs() <= 1e-8 + 1e-5);
    if close(&sx) && close(&sy) && (height_scale - 1.0).abs() < 1e-9 {
        return Ok((v.to_vec(), f.to_vec()));
    }
    // coarse triangles would stay flat while the shape round them bends: split them first
    let max_edge = m.height / 80.0;
    let longest = f.iter().flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3]))).map(|(a, b)| norm(sub(v[a as usize], v[b as usize]))).fold(0.0, f64::max);
    let (vv, ff) = if longest > 1.5 * max_edge {
        let (a, b, _) = texture::subdivide(v, f, max_edge, None, &mut |x| progress(0.8 * x));
        (a, b)
    } else {
        (v.to_vec(), f.to_vec())
    };
    let out = vv
        .iter()
        .map(|p| {
            let t = (p[2] - m.z0) / m.height;
            let (kx, ky) = (spline(&sx, t).max(0.05), spline(&sy, t).max(0.05));
            let (cx, cy) = (spline(&m.cx, t), spline(&m.cy, t));
            [cx + (p[0] - cx) * kx, cy + (p[1] - cy) * ky, m.z0 + (p[2] - m.z0) * height_scale]
        })
        .collect();
    progress(1.0);
    Ok((out, ff))
}
