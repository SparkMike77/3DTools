//! Texturize a solid: wrap a tileable height pattern around its surface.
//!
//! 1. Subdivide until no edge is longer than the detail size (longest-edge bisection with the
//!    red-green templates for 1, 2 or 3 halved edges, so neighbours always agree: no cracks).
//! 2. Vertex normals, weighted by corner angle.
//! 3. A pattern height per vertex: "box" mapping projects the pattern along X, Y and Z and blends
//!    by the normal; "cylinder" wraps it around the vertical axis with a whole number of tiles.
//! 4. Each vertex moves out along its normal by depth x height, faded out near masked areas (a
//!    flat bottom that must stay on the plate, the top, faces not picked).
//!
//! The surface keeps the subdivided mesh's topology, so it stays closed.

pub mod patterns;

#[cfg(test)]
mod tests;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

pub const MAX_TRIANGLES: usize = 3_000_000;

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

#[derive(Debug, Default, Clone)]
pub struct Log {
    pub detail: f64,
    pub triangles: usize,
    pub coarsened: bool,
    pub tiles_around: usize,
    pub notes: Vec<String>,
}

/// Unique undirected edges (lo, hi), sorted, and per triangle the index of its edge k (corner k
/// to corner k+1).
fn edges(f: &[Tri]) -> (Vec<(u32, u32)>, Vec<[u32; 3]>) {
    let n = f.iter().flatten().max().map_or(1, |&x| x as u64 + 1);
    let key = |a: u32, b: u32| a.min(b) as u64 * n + a.max(b) as u64;
    let mut keys: Vec<u64> = f.iter().flat_map(|t| (0..3).map(move |k| key(t[k], t[(k + 1) % 3]))).collect();
    keys.sort_unstable();
    keys.dedup();
    let idx = f
        .iter()
        .map(|t| [0, 1, 2].map(|k| keys.binary_search(&key(t[k], t[(k + 1) % 3])).unwrap() as u32))
        .collect();
    ((keys.iter().map(|&k| ((k / n) as u32, (k % n) as u32)).collect()), idx)
}

fn rotate<T: Copy>(x: [T; 3], k: usize) -> [T; 3] {
    [x[k % 3], x[(k + 1) % 3], x[(k + 2) % 3]]
}

/// Split triangles until every edge is at most `max_edge` long: (vertices, triangles, the input
/// triangle each comes from). With `active`, only those input triangles are refined; their
/// neighbours are split just enough to stay crack-free.
pub fn subdivide(v: &[P3], f: &[Tri], max_edge: f64, active: Option<&[bool]>, progress: &mut dyn FnMut(f64)) -> (Vec<P3>, Vec<Tri>, Vec<u32>) {
    let mut v = v.to_vec();
    let mut f = f.to_vec();
    let mut parent: Vec<u32> = (0..f.len() as u32).collect();
    let act = |p: u32| active.is_none_or(|a| a[p as usize]);
    for _ in 0..200 {
        let (e, eidx) = edges(&f);
        let length: Vec<f64> = e.iter().map(|&(a, b)| norm(sub(v[b as usize], v[a as usize]))).collect();
        // Halve only edges that are the longest of a triangle they bound (longest-edge
        // bisection): halving every long edge at once keeps a sliver's shape.
        let mut split = vec![false; e.len()];
        for (fi, ix) in eidx.iter().enumerate() {
            if !act(parent[fi]) {
                continue;
            }
            let mut best = 0;
            for k in 1..3 {
                if length[ix[k] as usize] > length[ix[best] as usize] {
                    best = k;
                }
            }
            split[ix[best] as usize] = true;
        }
        for (s, &l) in split.iter_mut().zip(&length) {
            *s &= l > max_edge;
        }
        if !split.iter().any(|&s| s) {
            break;
        }
        let longest = length.iter().cloned().fold(0.0, f64::max);
        progress((max_edge / longest.max(1e-12)).min(0.95));
        let mut mid = vec![-1i64; e.len()];
        for (i, &(a, b)) in e.iter().enumerate() {
            if split[i] {
                mid[i] = v.len() as i64;
                let (pa, pb) = (v[a as usize], v[b as usize]);
                v.push([0, 1, 2].map(|k| (pa[k] + pb[k]) / 2.0));
            }
        }
        let m: Vec<[i64; 3]> = eidx.iter().map(|ix| ix.map(|i| mid[i as usize])).collect();
        let count = |fi: usize| m[fi].iter().filter(|&&x| x >= 0).count();
        let (mut out, mut par): (Vec<Tri>, Vec<u32>) = (Vec::new(), Vec::new());
        for fi in 0..f.len() {
            if count(fi) == 0 {
                out.push(f[fi]);
                par.push(parent[fi]);
            }
        }
        // one edge split: rotate so it is edge 0 (a -> b), then (a, m, c) and (m, b, c)
        let ones: Vec<usize> = (0..f.len()).filter(|&fi| count(fi) == 1).collect();
        let rot1: Vec<([u32; 3], [i64; 3])> = ones.iter().map(|&fi| {
            let k = m[fi].iter().position(|&x| x >= 0).unwrap();
            (rotate(f[fi], k), rotate(m[fi], k))
        }).collect();
        for (t, mm) in &rot1 {
            out.push([t[0], mm[0] as u32, t[2]]);
        }
        for (t, mm) in &rot1 {
            out.push([mm[0] as u32, t[1], t[2]]);
        }
        for _ in 0..2 {
            par.extend(ones.iter().map(|&fi| parent[fi]));
        }
        // two edges split: rotate so the unsplit edge is edge 2 (c -> a); the corner triangle at
        // b, and the quad (a, m0, m1, c) cut along its shorter diagonal
        let twos: Vec<usize> = (0..f.len()).filter(|&fi| count(fi) == 2).collect();
        let rot2: Vec<([u32; 3], [i64; 3])> = twos.iter().map(|&fi| {
            let u = m[fi].iter().position(|&x| x < 0).unwrap();
            let k = (u + 1) % 3;
            (rotate(f[fi], k), rotate(m[fi], k))
        }).collect();
        for (t, mm) in &rot2 {
            out.push([mm[0] as u32, t[1], mm[1] as u32]);
        }
        let quads: Vec<[Tri; 2]> = rot2.iter().map(|(t, mm)| {
            let (a, c, m0, m1) = (t[0], t[2], mm[0] as u32, mm[1] as u32);
            let d1 = norm(sub(v[m1 as usize], v[a as usize]));
            let d2 = norm(sub(v[m0 as usize], v[c as usize]));
            if d1 <= d2 { [[a, m0, m1], [a, m1, c]] } else { [[a, m0, c], [m0, m1, c]] }
        }).collect();
        out.extend(quads.iter().map(|q| q[0]));
        out.extend(quads.iter().map(|q| q[1]));
        for _ in 0..3 {
            par.extend(twos.iter().map(|&fi| parent[fi]));
        }
        let threes: Vec<usize> = (0..f.len()).filter(|&fi| count(fi) == 3).collect();
        let tm = |fi: usize| (f[fi], m[fi].map(|x| x as u32));
        for block in 0..4 {
            for &fi in &threes {
                let ([a, b, c], [m0, m1, m2]) = tm(fi);
                out.push(match block {
                    0 => [a, m0, m2],
                    1 => [m0, b, m1],
                    2 => [m2, m1, c],
                    _ => [m0, m1, m2],
                });
            }
            par.extend(threes.iter().map(|&fi| parent[fi]));
        }
        f = out;
        parent = par;
    }
    (v, f, parent)
}

fn face_normals(v: &[P3], f: &[Tri]) -> Vec<P3> {
    f.iter()
        .map(|t| {
            let n = cross(sub(v[t[1] as usize], v[t[0] as usize]), sub(v[t[2] as usize], v[t[0] as usize]));
            let l = norm(n);
            let l = if l > 0.0 { l } else { 1.0 };
            n.map(|x| x / l)
        })
        .collect()
}

/// Angle-weighted vertex normals.
pub fn vertex_normals(v: &[P3], f: &[Tri]) -> Vec<P3> {
    let fnrm = face_normals(v, f);
    let mut n = vec![[0.0; 3]; v.len()];
    for k in 0..3 {
        for (fi, t) in f.iter().enumerate() {
            let p = v[t[k] as usize];
            let e1 = sub(v[t[(k + 1) % 3] as usize], p);
            let e2 = sub(v[t[(k + 2) % 3] as usize], p);
            let c = dot(e1, e2) / (norm(e1) * norm(e2)).max(1e-30);
            let ang = c.clamp(-1.0, 1.0).acos();
            let x = &mut n[t[k] as usize];
            for j in 0..3 {
                x[j] += fnrm[fi][j] * ang;
            }
        }
    }
    n.into_iter()
        .map(|x| {
            let l = norm(x);
            let l = if l > 0.0 { l } else { 1.0 };
            x.map(|c| c / l)
        })
        .collect()
}

/// A pattern by name, or a picture.
pub enum Pattern {
    Named(fn(f64, f64) -> f64, usize, bool),
    Picture(patterns::Picture),
}

impl Pattern {
    pub fn named(name: &str, invert: bool) -> Result<Pattern, String> {
        let p = patterns::by_name(name).ok_or_else(|| {
            format!("unknown pattern {name:?} (choose {} or a picture)", patterns::NAMES.join(", "))
        })?;
        Ok(Pattern::Named(p, patterns::period(name), invert))
    }
    fn at(&self, u: f64, v: f64) -> f64 {
        match self {
            Pattern::Named(p, _, inv) => {
                let h = p(u, v);
                if *inv { 1.0 - h } else { h }
            }
            Pattern::Picture(p) => p.at(u, v),
        }
    }
    fn period(&self) -> usize {
        match self {
            Pattern::Named(_, k, _) => *k,
            Pattern::Picture(_) => 1,
        }
    }
}

fn turn(u: f64, v: f64, degrees: f64) -> (f64, f64) {
    if degrees == 0.0 {
        return (u, v);
    }
    let a = degrees.to_radians();
    let (c, s) = (a.cos(), a.sin());
    (c * u - s * v, s * u + c * v)
}

/// The pattern height (0..1) at each vertex.
pub fn heights(v: &[P3], n: &[P3], pattern: &Pattern, size: f64, mapping: &str, rotate: f64, log: &mut Log) -> Result<Vec<f64>, String> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    match mapping {
        "cylinder" => {
            let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            let mut r: Vec<f64> = v.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1])).collect();
            let radius = if r.is_empty() {
                1.0
            } else {
                r.sort_by(f64::total_cmp);
                let k = r.len();
                if k % 2 == 1 { r[k / 2] } else { (r[k / 2 - 1] + r[k / 2]) / 2.0 }
            };
            let period = pattern.period();
            let tau = 2.0 * std::f64::consts::PI;
            let tiles = period.max(((tau * radius / size / period as f64).round_ties_even() as usize) * period);
            log.tiles_around = tiles;
            let tile = tau * radius / tiles as f64; // the tile width actually used: no seam
            Ok(v.iter()
                .zip(n)
                .map(|(p, q)| {
                    let theta = (p[1] - c[1]).atan2(p[0] - c[0]);
                    let (u, w) = (theta / tau * tiles as f64, (p[2] - lo[2]) / tile);
                    // faces looking up or down get the pattern from above, blended in
                    let side = (q[0] * q[0] + q[1] * q[1]).powi(2);
                    let cap = q[2].powi(4);
                    let wc = cap / (side + cap).max(1e-30);
                    let (tu, tv) = turn(u, w, rotate);
                    let mut h = (1.0 - wc) * pattern.at(tu, tv);
                    if wc > 1e-3 {
                        let (tu, tv) = turn(p[0] / tile, p[1] / tile, rotate);
                        h += wc * pattern.at(tu, tv);
                    }
                    h
                })
                .collect())
        }
        "box" => Ok(v.iter()
            .zip(n)
            .map(|(p, q)| {
                // side views keep Z as "up" so ribs and grain stand upright
                let w4 = q.map(|x| x.abs().powi(4));
                let s = (w4[0] + w4[1] + w4[2]).max(1e-30);
                let w = w4.map(|x| x / s);
                let pp = p.map(|x| x / size);
                let mut h = 0.0;
                for (axis, (ua, va)) in [(1, 2), (0, 2), (0, 1)].into_iter().enumerate() {
                    if w[axis] > 1e-3 {
                        let (tu, tv) = turn(pp[ua], pp[va], rotate);
                        h += w[axis] * pattern.at(tu, tv);
                    }
                }
                h
            })
            .collect()),
        _ => Err(format!("unknown mapping {mapping:?} (box or cylinder)")),
    }
}

/// The faces reachable from `seeds` without crossing an edge sharper than `angle` degrees.
pub fn region(v: &[P3], f: &[Tri], seeds: &[i64], angle: f64) -> Result<Vec<bool>, String> {
    let fnrm = face_normals(v, f);
    let (_, eidx) = edges(f);
    let mut by_edge: Vec<(u32, u32)> = eidx.iter().enumerate().flat_map(|(fi, ix)| ix.map(|e| (e, fi as u32))).collect();
    by_edge.sort_by_key(|x| x.0); // stable: faces in order along each edge
    let lim = angle.to_radians().cos();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for w in by_edge.windows(2) {
        if w[0].0 == w[1].0 && dot(fnrm[w[0].1 as usize], fnrm[w[1].1 as usize]) >= lim {
            a.push(w[0].1);
            b.push(w[1].1);
        }
    }
    let (_, comp) = spatial::graph::components(f.len(), &a, &b);
    let seeds: Vec<usize> = seeds.iter().filter(|&&s| s >= 0 && (s as usize) < f.len()).map(|&s| s as usize).collect();
    if seeds.is_empty() {
        return Err("none of the picked faces belong to this object".into());
    }
    let mut picked = vec![false; f.len()];
    for &s in &seeds {
        picked[comp[s] as usize] = true;
    }
    Ok(comp.iter().map(|&c| picked[c as usize]).collect())
}

/// Per-vertex weight 0..1: 0 on the `keep` faces (left as they are), fading in over `fade`.
fn mask(v: &[P3], f: &[Tri], keep: &[bool], fade: f64) -> Vec<f64> {
    let mut w = vec![1.0; v.len()];
    if !keep.iter().any(|&k| k) {
        return w;
    }
    let mut fixed = vec![false; v.len()];
    for (t, &k) in f.iter().zip(keep) {
        if k {
            for &i in t {
                fixed[i as usize] = true;
            }
        }
    }
    let pts: Vec<f64> = v.iter().zip(&fixed).filter(|(_, x)| **x).flat_map(|(p, _)| *p).collect();
    let tree = spatial::kdtree::KdTree::new(&pts, 3);
    for (i, p) in v.iter().enumerate() {
        if fixed[i] {
            w[i] = 0.0;
        } else if fade > 0.0 {
            let d = tree.nearest(p, fade).map_or(fade, |x| x.0);
            let t = (d / fade).clamp(0.0, 1.0);
            w[i] = t * t * (3.0 - 2.0 * t);
        }
    }
    w
}

pub struct Options<'a> {
    pub size: f64,
    pub depth: f64,
    pub detail: Option<f64>,
    pub mapping: &'a str,
    pub rotate: f64,
    pub smooth_bottom: bool,
    pub smooth_top: bool,
    pub flat_angle: f64,
    pub faces: Option<&'a [i64]>,
    pub region_angle: f64,
}

/// A textured copy of the mesh (units as the mesh, normally mm). `size`: one tile of the
/// pattern; `depth`: how far white (1) stands out; `detail`: target edge length (default size/8).
pub fn texture(v: &[P3], f: &[Tri], pattern: &Pattern, o: &Options, progress: &mut dyn FnMut(f64)) -> Result<(Vec<P3>, Vec<Tri>, Log), String> {
    if f.is_empty() {
        return Err("the model has no triangles".into());
    }
    if !(o.size > 0.0) {
        return Err("the pattern size must be more than 0".into());
    }
    let mut log = Log::default();
    let mut detail = o.detail.filter(|&d| d > 0.0).unwrap_or(o.size / 8.0);
    // which input triangles get the texture
    let fnrm = face_normals(v, f);
    let lim = o.flat_angle.to_radians().cos();
    let mut act = match o.faces {
        Some(s) if !s.is_empty() => region(v, f, s, o.region_angle)?,
        _ => vec![true; f.len()],
    };
    for (a, nz) in act.iter_mut().zip(fnrm.iter().map(|n| n[2])) {
        if o.smooth_bottom && !(nz > -lim) {
            *a = false;
        }
        if o.smooth_top && !(nz < lim) {
            *a = false;
        }
    }
    if !act.iter().any(|&a| a) {
        return Err("no surface is left to texture (is everything flat top or bottom?)".into());
    }
    let area: f64 = f
        .iter()
        .zip(&act)
        .filter(|(_, a)| **a)
        .map(|(t, _)| 0.5 * norm(cross(sub(v[t[1] as usize], v[t[0] as usize]), sub(v[t[2] as usize], v[t[0] as usize]))))
        .sum();
    // halving leaves triangles of about detail^2 / 3 on average
    let est = area / (detail * detail / 3.0);
    if est > MAX_TRIANGLES as f64 {
        detail *= (est / MAX_TRIANGLES as f64).sqrt();
        log.coarsened = true;
        log.notes.push(format!("detail raised to {detail:.2} mm to stay under 3,000,000 triangles"));
    }
    log.detail = detail;
    let (nv, nf, parent) = subdivide(v, f, detail, Some(&act), &mut |x| progress(0.8 * x));
    progress(0.85);
    let n = vertex_normals(&nv, &nf);
    let h = heights(&nv, &n, pattern, o.size, o.mapping, o.rotate, &mut log)?;
    let keep: Vec<bool> = parent.iter().map(|&p| !act[p as usize]).collect();
    let w = mask(&nv, &nf, &keep, (o.size / 2.0).min(2.0 * detail + o.depth));
    progress(0.95);
    let out: Vec<P3> = nv
        .iter()
        .zip(&n)
        .zip(h.iter().zip(&w))
        .map(|((p, q), (&hh, &ww))| {
            let s = o.depth * hh.clamp(0.0, 1.0) * ww;
            [p[0] + q[0] * s, p[1] + q[1] * s, p[2] + q[2] * s]
        })
        .collect();
    log.triangles = nf.len();
    Ok((out, nf, log))
}
