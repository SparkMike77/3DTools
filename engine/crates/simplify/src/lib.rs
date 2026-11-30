//! Triangle reduction by quadric error edge collapse (Garland & Heckbert 1997), one edge at a time
//! from a priority queue, cheapest first.
//!
//! Each vertex carries the area-weighted squared distances to the planes of its faces (and, for
//! open edges, of a steep plane through the edge, so outlines stay put). An edge collapses to the
//! point minimising the sum of its ends' quadrics, or else to an end or the midpoint, whichever is
//! cheapest and keeps the surface sound:
//!  - the ends share no neighbours other than the edge's own opposite corners (link condition),
//!    are not both of degree 3 (a tetrahedron), and do not pinch two outlines together;
//!  - no triangle left around the collapse turns by more than ~78 degrees or folds flat.
//! A refused edge is tried again once something around it changes.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[cfg(test)]
mod tests;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

pub const FLIP_COS: f64 = 0.2;
pub const BOUNDARY_WEIGHT: f64 = 1e3;
pub const MIN_TRIANGLES: usize = 4;
/// A refused edge is tried again when something next to it changes, up to this many times (CAD
/// meshes with wide fans of thin triangles would otherwise retry the same edges endlessly).
pub const RETRY_LIMIT: u8 = 4;

type Quadric = [[f64; 4]; 4];

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Log {
    pub collapses: usize,
    pub rejected_topology: usize,
    pub rejected_flip: usize,
    /// The largest RMS plane distance of any collapse made (model units).
    pub max_error: f64,
    /// "target", "max error" or "no valid collapses left".
    pub stopped: &'static str,
}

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

fn outer(p: [f64; 4], w: f64) -> Quadric {
    let mut k = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            k[i][j] = w * p[i] * p[j];
        }
    }
    k
}
fn add_q(a: &mut Quadric, b: &Quadric) {
    for i in 0..4 {
        for j in 0..4 {
            a[i][j] += b[i][j];
        }
    }
}
fn sum_q(a: &Quadric, b: &Quadric) -> Quadric {
    let mut r = *a;
    add_q(&mut r, b);
    r
}
fn eval(q: &Quadric, p: P3) -> f64 {
    let v = [p[0], p[1], p[2], 1.0];
    let mut s = 0.0;
    for i in 0..4 {
        for j in 0..4 {
            s += v[i] * q[i][j] * v[j];
        }
    }
    s.max(0.0)
}

fn solve3(a: [[f64; 3]; 3], b: P3) -> Option<P3> {
    let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let col = |k: usize| {
        let mut m = a;
        for r in 0..3 {
            m[r][k] = b[r];
        }
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    Some([col(0) / det, col(1) / det, col(2) / det])
}

/// The best point for collapsing a-b under quadric `q` (regularised towards the midpoint, so flat
/// and straight regions stay solvable; the best of the ends and the midpoint when that lands far).
fn optimal(q: &Quadric, pa: P3, pb: P3) -> P3 {
    let mid = [0, 1, 2].map(|k| (pa[k] + pb[k]) / 2.0);
    let lam = 1e-6 * (q[0][0] + q[1][1] + q[2][2]) + 1e-30;
    let mut a = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            a[i][j] = q[i][j] + if i == j { lam } else { 0.0 };
        }
    }
    let rhs = [0, 1, 2].map(|i| -q[i][3] + lam * mid[i]);
    match solve3(a, rhs) {
        Some(v) if norm(sub(v, mid)) <= norm(sub(pb, pa)) => v,
        _ => *[pa, pb, mid].iter().min_by(|x, y| eval(q, **x).total_cmp(&eval(q, **y))).unwrap(),
    }
}

#[derive(PartialEq)]
struct Cand {
    err: f64,
    a: u32,
    b: u32,
    ver: (u32, u32),
}
impl Eq for Cand {}
impl Ord for Cand {
    fn cmp(&self, o: &Self) -> Ordering {
        // smallest error first; ties by edge, so the order is the same every run
        o.err.total_cmp(&self.err).then_with(|| (o.a, o.b).cmp(&(self.a, self.b)))
    }
}
impl PartialOrd for Cand {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

struct State {
    v: Vec<P3>,
    f: Vec<Tri>,
    alive: Vec<bool>,
    vf: Vec<Vec<u32>>, // faces around each vertex (dead ones dropped as met)
    q: Vec<Quadric>,
    w: Vec<f64>,
    ver: Vec<u32>,
    /// Edges refused at each vertex, tried again when something next to it changes.
    refused: Vec<Vec<(u32, u32)>>,
    /// Scratch marks for counting neighbours: `mark[v] == stamp` means seen this time.
    mark: Vec<u32>,
    hits: Vec<u32>,
    stamp: u32,
}

impl State {
    fn faces_of(&self, x: u32) -> impl Iterator<Item = u32> + '_ {
        self.vf[x as usize].iter().copied().filter(|&fi| self.alive[fi as usize])
    }
    /// The vertices sharing a face with `x`, sorted.
    fn neighbours(&self, x: u32) -> Vec<u32> {
        let mut s: Vec<u32> = self.faces_of(x).flat_map(|fi| self.f[fi as usize]).filter(|&y| y != x).collect();
        s.sort_unstable();
        s.dedup();
        s
    }
    /// Faces using edge a-b.
    fn edge_faces(&self, a: u32, b: u32) -> usize {
        self.faces_of(a).filter(|&fi| self.f[fi as usize].contains(&b)).count()
    }
    /// The link condition and the other topology rules for collapsing a-b (which `shared` faces
    /// use): the ends share no neighbours but the edge's own opposite corners, are not both of
    /// degree 3, and do not pinch two outlines together.
    fn topology_ok(&mut self, a: u32, b: u32, shared: usize) -> bool {
        self.stamp = self.stamp.wrapping_add(2);
        if self.stamp < 2 {
            self.mark.iter_mut().for_each(|m| *m = 0);
            self.stamp = 2;
        }
        let (sa, sb) = (self.stamp - 1, self.stamp); // a's neighbours get sa; then common ones sb
        let mut deg_a = 0;
        for i in 0..self.vf[a as usize].len() {
            let fi = self.vf[a as usize][i] as usize;
            if !self.alive[fi] {
                continue;
            }
            for &y in &self.f[fi] {
                if y != a && self.mark[y as usize] != sa {
                    self.mark[y as usize] = sa;
                    deg_a += 1;
                }
            }
        }
        let (mut deg_b, mut common) = (0, 0);
        for i in 0..self.vf[b as usize].len() {
            let fi = self.vf[b as usize][i] as usize;
            if !self.alive[fi] {
                continue;
            }
            for &y in &self.f[fi] {
                if y == b {
                    continue;
                }
                let m = self.mark[y as usize];
                if m == sa {
                    self.mark[y as usize] = sb;
                    common += 1;
                    deg_b += 1;
                } else if m != sb && m != sb + 1 {
                    // b's own neighbour, not a's: mark it so it counts once
                    self.mark[y as usize] = sb + 1;
                    deg_b += 1;
                }
            }
        }
        // stamp + 1 was used as a third mark above: move past it
        self.stamp = self.stamp.wrapping_add(1);
        if common != shared || (deg_a == 3 && deg_b == 3) {
            return false;
        }
        !(shared == 2 && self.on_boundary(a) && self.on_boundary(b))
    }

    /// Whether `x` is on an open edge: some neighbour shares only one face with it.
    fn on_boundary(&mut self, x: u32) -> bool {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.mark.iter_mut().for_each(|m| *m = 0);
            self.stamp = 1;
        }
        let st = self.stamp;
        let mut seen: Vec<u32> = Vec::new();
        for i in 0..self.vf[x as usize].len() {
            let fi = self.vf[x as usize][i] as usize;
            if !self.alive[fi] {
                continue;
            }
            for &y in &self.f[fi] {
                if y == x {
                    continue;
                }
                if self.mark[y as usize] != st {
                    self.mark[y as usize] = st;
                    self.hits[y as usize] = 0;
                    seen.push(y);
                }
                self.hits[y as usize] += 1;
            }
        }
        seen.iter().any(|&y| self.hits[y as usize] == 1)
    }

    fn rms(&self, q: &Quadric, a: u32, b: u32, p: P3) -> f64 {
        (eval(q, p) / (self.w[a as usize] + self.w[b as usize]).max(1e-300)).sqrt()
    }
    fn candidate(&self, a: u32, b: u32) -> Cand {
        let q = sum_q(&self.q[a as usize], &self.q[b as usize]);
        let p = optimal(&q, self.v[a as usize], self.v[b as usize]);
        Cand { err: self.rms(&q, a, b, p), a, b, ver: (self.ver[a as usize], self.ver[b as usize]) }
    }
}

/// Reduce the mesh to `target` triangles, cheapest collapse first, stopping early if the next one
/// would move the surface by more than `max_error` (RMS plane distance). `progress` hears the
/// fraction done.
pub fn simplify(v: &[P3], f: &[Tri], target: usize, max_error: Option<f64>, progress: &mut dyn FnMut(f64)) -> (Vec<P3>, Vec<Tri>, Log) {
    let mut log = Log::default();
    let target = target.max(MIN_TRIANGLES);
    let start = f.len();
    if start <= target {
        log.stopped = "target";
        return (v.to_vec(), f.to_vec(), log);
    }
    let n = v.len();
    let mut s = State {
        v: v.to_vec(),
        f: f.to_vec(),
        alive: vec![true; f.len()],
        vf: vec![Vec::new(); n],
        q: vec![[[0.0; 4]; 4]; n],
        w: vec![0.0; n],
        ver: vec![0; n],
        refused: vec![Vec::new(); n],
        mark: vec![0; n],
        hits: vec![0; n],
        stamp: 0,
    };
    let mut unit = Vec::with_capacity(f.len());
    for (fi, t) in f.iter().enumerate() {
        let p = t.map(|i| v[i as usize]);
        let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let len = norm(c);
        let u = c.map(|x| x / len.max(1e-300));
        unit.push(u);
        let k = outer([u[0], u[1], u[2], -dot(u, p[0])], len / 2.0);
        for &i in t {
            add_q(&mut s.q[i as usize], &k);
            s.w[i as usize] += len / 2.0;
            s.vf[i as usize].push(fi as u32);
        }
    }
    // open edges: a steep plane through the edge, perpendicular to its face
    let mut count: fixedhash::HashMap<(u32, u32), u32> = fixedhash::HashMap::default();
    for t in f {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    for (fi, t) in f.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if count[&(a.min(b), a.max(b))] != 1 {
                continue;
            }
            let e = sub(v[b as usize], v[a as usize]);
            let bn = cross(e, unit[fi]);
            let bn = bn.map(|x| x / norm(bn).max(1e-300));
            let kb = outer([bn[0], bn[1], bn[2], -dot(bn, v[a as usize])], BOUNDARY_WEIGHT * dot(e, e));
            add_q(&mut s.q[a as usize], &kb);
            add_q(&mut s.q[b as usize], &kb);
        }
    }
    let mut heap = BinaryHeap::new();
    let mut keys: Vec<(u32, u32)> = count.iter().filter(|(_, c)| **c <= 2).map(|(e, _)| *e).collect();
    keys.sort_unstable();
    for (a, b) in keys {
        heap.push(s.candidate(a, b));
    }
    let mut faces = start;
    log.stopped = "no valid collapses left";
    // how often each edge has been refused: one refused again and again stops being retried
    let mut tries: fixedhash::HashMap<(u32, u32), u8> = fixedhash::HashMap::default();

    while faces > target {
        let Some(c) = heap.pop() else { break };
        let (a, b) = (c.a, c.b);
        if (s.ver[a as usize], s.ver[b as usize]) != c.ver {
            continue; // stale: re-queued when its ends changed
        }
        if let Some(m) = max_error {
            if c.err > m {
                log.stopped = "max error";
                break;
            }
        }
        // topology
        let shared = s.edge_faces(a, b);
        if shared == 0 || shared > 2 {
            continue;
        }
        if !s.topology_ok(a, b, shared) {
            log.rejected_topology += 1;
            let k = tries.entry((a, b)).or_insert(0);
            *k = k.saturating_add(1);
            if *k <= RETRY_LIMIT {
                s.refused[a as usize].push((a, b));
                s.refused[b as usize].push((a, b));
            }
            continue;
        }
        // geometry: try the best point, then the ends and the midpoint; keep the cheapest that
        // turns no surviving face too far
        let q = sum_q(&s.q[a as usize], &s.q[b as usize]);
        let (pa, pb) = (s.v[a as usize], s.v[b as usize]);
        let moved: Vec<u32> = s.faces_of(a).chain(s.faces_of(b)).filter(|&fi| {
            let t = s.f[fi as usize];
            !(t.contains(&a) && t.contains(&b))
        }).collect();
        let mut best: Option<(f64, P3)> = None;
        for p in [optimal(&q, pa, pb), pa, pb, [0, 1, 2].map(|k| (pa[k] + pb[k]) / 2.0)] {
            let bad = moved.iter().any(|&fi| {
                let t = s.f[fi as usize];
                let old = t.map(|i| s.v[i as usize]);
                let new = t.map(|i| if i == a || i == b { p } else { s.v[i as usize] });
                let (o, nw) = (cross(sub(old[1], old[0]), sub(old[2], old[0])), cross(sub(new[1], new[0]), sub(new[2], new[0])));
                let (lo, ln) = (norm(o), norm(nw));
                dot(o, nw) / (lo * ln).max(1e-300) < FLIP_COS || ln <= 1e-12 * lo.max(1e-300)
            });
            if bad {
                continue;
            }
            let e = s.rms(&q, a, b, p);
            if best.is_none_or(|bb| e < bb.0) {
                best = Some((e, p));
            }
        }
        let Some((err, p)) = best.filter(|bb| max_error.is_none_or(|m| bb.0 <= m)) else {
            log.rejected_flip += 1;
            let k = tries.entry((a, b)).or_insert(0);
            *k = k.saturating_add(1);
            if *k <= RETRY_LIMIT {
                s.refused[a as usize].push((a, b));
                s.refused[b as usize].push((a, b));
            }
            continue;
        };
        // collapse b into a
        s.v[a as usize] = p;
        let qb = s.q[b as usize];
        add_q(&mut s.q[a as usize], &qb);
        s.w[a as usize] += s.w[b as usize];
        let fb: Vec<u32> = s.faces_of(b).collect();
        for fi in fb {
            let t = &mut s.f[fi as usize];
            if t.contains(&a) {
                s.alive[fi as usize] = false;
                faces -= 1;
            } else {
                for x in t.iter_mut() {
                    if *x == b {
                        *x = a;
                    }
                }
                s.vf[a as usize].push(fi);
            }
        }
        s.vf[b as usize].clear();
        s.vf[a as usize].retain(|&fi| s.alive[fi as usize]);
        log.collapses += 1;
        log.max_error = log.max_error.max(err);
        // The edges at `a` cost something new: queue them again (older entries are now stale).
        // Edges refused near the collapse may be fine now: queue those again too.
        s.ver[a as usize] += 1;
        let ring = s.neighbours(a);
        let mut again: Vec<(u32, u32)> = ring.iter().map(|&x| (a.min(x), a.max(x))).collect();
        for &x in ring.iter().chain(std::iter::once(&a)).chain(std::iter::once(&b)) {
            again.extend(std::mem::take(&mut s.refused[x as usize]));
        }
        again.sort_unstable();
        again.dedup();
        for (u, w) in again {
            if u != b && w != b {
                heap.push(s.candidate(u, w));
            }
        }
        if log.collapses % 256 == 0 {
            progress(((start - faces) as f64 / (start - target) as f64).min(1.0));
        }
    }
    if faces <= target {
        log.stopped = "target";
    }
    // only the faces left, and the vertices they use
    let kept: Vec<Tri> = s.f.iter().zip(&s.alive).filter(|(_, al)| **al).map(|(t, _)| *t).collect();
    let mut used: Vec<u32> = kept.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let mut remap = vec![u32::MAX; n];
    for (k, &u) in used.iter().enumerate() {
        remap[u as usize] = k as u32;
    }
    progress(1.0);
    (used.iter().map(|&u| s.v[u as usize]).collect(), kept.iter().map(|t| t.map(|i| remap[i as usize])).collect(), log)
}
