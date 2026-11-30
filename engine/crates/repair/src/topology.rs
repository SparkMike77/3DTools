//! Stages 1-7 of the repair: weld, drop degenerate and duplicate faces, resolve non-manifold
//! edges and vertices, make winding consistent, fill holes, turn shells outward (cavities stay
//! cavities), drop zero-volume debris.
//!
//! Half-edge h belongs to face h / 3 and runs from corner h to the next corner of that face, so
//! corner and half-edge numbers coincide: corner 3f+s is vertex F[f][s].

use fixedhash::{HashMap, HashSet};

use spatial::graph::{bfs_predecessors, components};
use spatial::kdtree::KdTree;

use crate::{Log, P3, Tri};

pub const MAX_DP_LOOP: usize = 400; // holes with more edges than this get a centroid fan
pub const DEBRIS_RATIO: f64 = 1e-6; // |volume| / area^1.5 below this is a zero-thickness shell
pub const CRUMB_RATIO: f64 = 1e-12; // |volume| / diagonal^3 of the whole model below this is a crumb

pub(crate) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn c3(p: P3) -> robust::Coord3D<f64> {
    robust::Coord3D { x: p[0], y: p[1], z: p[2] }
}

pub(crate) fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn half_edges(f: &[Tri]) -> Vec<[u32; 2]> {
    f.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).collect()
}

fn end_corner(h: usize) -> usize {
    h - h % 3 + (h % 3 + 1) % 3
}

/// Half-edges grouped by undirected edge, groups in order of edge key (min * base + max), and
/// within a group in order of half-edge number.
pub(crate) struct Groups {
    pub order: Vec<u32>,
    pub start: Vec<usize>,
    pub count: Vec<usize>,
    pub keys: Vec<u64>,
}

pub(crate) fn edge_groups(he: &[[u32; 2]], base: u64) -> Groups {
    let key: Vec<u64> = he.iter().map(|e| e[0].min(e[1]) as u64 * base + e[0].max(e[1]) as u64).collect();
    let mut order: Vec<u32> = (0..he.len() as u32).collect();
    order.sort_by_key(|&h| key[h as usize]); // stable
    let (mut start, mut count, mut keys) = (Vec::new(), Vec::new(), Vec::new());
    for (i, &h) in order.iter().enumerate() {
        let k = key[h as usize];
        if keys.last() != Some(&k) {
            keys.push(k);
            start.push(i);
            count.push(0);
        }
        *count.last_mut().unwrap() += 1;
    }
    Groups { order, start, count, keys }
}

impl Groups {
    pub fn members(&self, g: usize) -> &[u32] {
        &self.order[self.start[g]..self.start[g] + self.count[g]]
    }
    /// The two half-edges of every edge with exactly two.
    pub fn pairs_of_two(&self) -> (Vec<u32>, Vec<u32>) {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for g in 0..self.keys.len() {
            if self.count[g] == 2 {
                a.push(self.order[self.start[g]]);
                b.push(self.order[self.start[g] + 1]);
            }
        }
        (a, b)
    }
}

fn cmp_p(a: &P3, b: &P3) -> std::cmp::Ordering {
    for k in 0..3 {
        match a[k].partial_cmp(&b[k]) {
            Some(std::cmp::Ordering::Equal) | None => continue,
            Some(o) => return o,
        }
    }
    std::cmp::Ordering::Equal
}

/// The sorted distinct values.
pub(crate) fn unique(x: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut v: Vec<u32> = x.into_iter().collect();
    v.sort_unstable();
    v.dedup();
    v
}

// --- stage 1: welding -----------------------------------------------------------

/// Merge vertices within `tol` of each other (transitively): (vertices, faces, vertices merged).
pub fn weld(v: &[P3], f: &[Tri], tol: f64) -> (Vec<P3>, Vec<Tri>, usize) {
    let used = unique(f.iter().flatten().copied());
    // distinct positions in lexicographic order
    let mut idx: Vec<usize> = (0..used.len()).collect();
    idx.sort_by(|&i, &j| cmp_p(&v[used[i] as usize], &v[used[j] as usize])); // stable
    let mut pts: Vec<P3> = Vec::new();
    let mut inverse = vec![0u32; used.len()];
    for &i in &idx {
        let p = v[used[i] as usize];
        if pts.last().is_none_or(|q| cmp_p(q, &p) != std::cmp::Ordering::Equal) {
            pts.push(p);
        }
        inverse[i] = pts.len() as u32 - 1;
    }
    let mut labels: Vec<u32> = (0..pts.len() as u32).collect();
    if tol > 0.0 && pts.len() > 1 {
        let flat: Vec<f64> = pts.iter().flatten().copied().collect();
        let pairs = KdTree::new(&flat, 3).pairs(tol);
        if !pairs.is_empty() {
            let (a, b): (Vec<u32>, Vec<u32>) = pairs.into_iter().unzip();
            labels = components(pts.len(), &a, &b).1;
        }
    }
    // each cluster's first (lowest) position stands for it; labels count up from 0 in that order
    let mut reps: Vec<P3> = Vec::new();
    for (i, &l) in labels.iter().enumerate() {
        if l as usize == reps.len() {
            reps.push(pts[i]);
        }
    }
    let mut remap = vec![u32::MAX; v.len()];
    for (k, &u) in used.iter().enumerate() {
        remap[u as usize] = labels[inverse[k] as usize];
    }
    let nf = f.iter().map(|t| t.map(|i| remap[i as usize])).collect();
    let merged = used.len() - reps.len();
    (reps, nf, merged)
}

// --- stage 2: duplicates --------------------------------------------------------

/// Identical faces: copies with the same winding collapse to one, while a pair with opposite
/// windings is an internal double wall (two solids touching face to face) and cancels out.
pub fn drop_duplicates(f: &[Tri]) -> (Vec<Tri>, usize) {
    let sign = |t: &Tri| -> i64 {
        let mut s = *t;
        s.sort_unstable();
        let rot = (0..3).min_by_key(|&k| t[k]).unwrap();
        if t[(rot + 1) % 3] == s[1] { 1 } else { -1 }
    };
    let key = |t: &Tri| {
        let mut s = *t;
        s.sort_unstable();
        s
    };
    let mut net: HashMap<Tri, i64> = HashMap::default();
    for t in f {
        *net.entry(key(t)).or_insert(0) += sign(t);
    }
    let mut taken: HashSet<Tri> = HashSet::default();
    let mut out = Vec::with_capacity(f.len());
    for t in f {
        let k = key(t);
        if sign(t) == net[&k].signum() && taken.insert(k) {
            out.push(*t);
        }
    }
    let removed = f.len() - out.len();
    (out, removed)
}

// --- stage 3: non-manifold edges and vertices -----------------------------------

/// Pair up the faces around one edge shared by more than two of them.
fn pair_ring(v: &[P3], f: &[Tri], he: &[[u32; 2]], members: &[u32], comp: &[u32], size: &[usize]) -> Vec<(u32, u32)> {
    let [a, b] = he[members[0] as usize];
    let mut axis = sub(v[b as usize], v[a as usize]);
    let l = norm(axis);
    let l = if l == 0.0 { 1.0 } else { l };
    axis = axis.map(|x| x / l);
    let pick = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let mut u1 = cross(axis, pick);
    let l1 = norm(u1);
    u1 = u1.map(|x| x / l1);
    let u2 = cross(axis, u1);
    let angle = |h: u32| {
        let (fi, s) = (h as usize / 3, h as usize % 3);
        let third = f[fi][(s + 2) % 3];
        let mut w = sub(v[third as usize], v[a as usize]);
        let d = dot(w, axis);
        w = [w[0] - d * axis[0], w[1] - d * axis[1], w[2] - d * axis[2]];
        dot(w, u2).atan2(dot(w, u1))
    };
    let third = |h: u32| v[f[h as usize / 3][(h as usize % 3 + 2) % 3] as usize];
    // The order around the edge is decided exactly: the float angle only picks where the ring
    // starts (the face at the smallest angle, as before), so faces that really are at the same
    // angle (coplanar) tie, and keep their order, instead of being ordered by rounding.
    let (pa, pb) = (v[a as usize], v[b as usize]);
    // > 0 when y is anticlockwise of x looking down the edge from b to a (as the angle counts)
    let turn = |x: P3, y: P3| -robust::orient3d(c3(pa), c3(pb), c3(x), c3(y));
    let start = *members.iter().min_by(|&&x, &&y| angle(x).total_cmp(&angle(y))).unwrap();
    let r = third(start);
    let rp = sub(r, pa);
    // 0: the half turn from r (r itself included), 1: the other half
    let half = |x: P3| {
        let t = turn(r, x);
        if t > 0.0 {
            0
        } else if t < 0.0 {
            1
        } else {
            // in line with the edge and r: on r's side, or opposite it
            let xp = sub(x, pa);
            let d = dot(rp, xp) - dot(rp, axis) * dot(xp, axis);
            if d > 0.0 { 0 } else { 1 }
        }
    };
    let cmp = |x: u32, y: u32| {
        let (px, py) = (third(x), third(y));
        half(px).cmp(&half(py)).then_with(|| {
            let t = turn(px, py);
            if t > 0.0 {
                std::cmp::Ordering::Less
            } else if t < 0.0 {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
    };
    let mut ring: Vec<u32> = members.to_vec();
    ring.sort_by(|&x, &y| cmp(x, y));
    // Faces exactly at the same angle (lying on each other) may go in either order: try each
    // order of every such group, and keep the best pairing over all of them (the order they came
    // in first, so nothing changes where the ties do not matter).
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for &h in &ring {
        match groups.last_mut() {
            Some(g) if cmp(g[0], h) == std::cmp::Ordering::Equal => g.push(h),
            _ => groups.push(vec![h]),
        }
    }
    let mut rings: Vec<Vec<u32>> = vec![Vec::new()];
    for g in &groups {
        let perms = permutations(g);
        if rings.len() * perms.len() > 720 {
            for r in rings.iter_mut() {
                r.extend(g);
            }
            continue;
        }
        rings = rings.iter().flat_map(|r| perms.iter().map(move |p| [r.as_slice(), p.as_slice()].concat())).collect();
    }
    let k = ring.len();
    let score = |pairs: &Vec<(u32, u32)>| {
        let consistent = pairs.iter().filter(|&&(x, y)| he[x as usize][0] != he[y as usize][0]).count();
        let same_shell = pairs.iter().filter(|&&(x, y)| comp[x as usize / 3] == comp[y as usize / 3]).count();
        let weight: usize = pairs.iter().map(|&(x, y)| size[comp[x as usize / 3] as usize] + size[comp[y as usize / 3] as usize]).sum();
        (consistent, same_shell, weight)
    };
    let mut best: Option<(Vec<(u32, u32)>, (usize, usize, usize))> = None;
    for ring in &rings {
        // only neighbours in angular order can enclose a region together: try each consistent rotation
        let mut options: Vec<Vec<(u32, u32)>> = Vec::new();
        if k % 2 == 0 {
            for o in 0..2 {
                options.push((0..k / 2).map(|i| (ring[(o + 2 * i) % k], ring[(o + 2 * i + 1) % k])).collect());
            }
        } else {
            for r in 0..k {
                let seq: Vec<u32> = (0..k - 1).map(|t| ring[(r + 1 + t) % k]).collect();
                options.push(seq.chunks_exact(2).map(|c| (c[0], c[1])).collect());
            }
        }
        // the first of the best
        for o in options {
            let sc = score(&o);
            if best.as_ref().is_none_or(|b| sc > b.1) {
                best = Some((o, sc));
            }
        }
    }
    best.unwrap().0
}

/// Every order of `g` (the given order first).
fn permutations(g: &[u32]) -> Vec<Vec<u32>> {
    if g.len() <= 1 {
        return vec![g.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..g.len() {
        let mut rest = g.to_vec();
        let x = rest.remove(i);
        for mut p in permutations(&rest) {
            p.insert(0, x);
            out.push(p);
        }
    }
    out
}

/// Merge corners across paired half-edges: (new faces, the original vertex of each new vertex).
pub(crate) fn glue(f: &[Tri], h1: &[u32], h2: &[u32]) -> (Vec<Tri>, Vec<u32>) {
    let he = half_edges(f);
    let n = h1.len();
    let (mut a, mut b) = (Vec::with_capacity(2 * n), Vec::with_capacity(2 * n));
    for i in 0..n {
        let (x, y) = (h1[i] as usize, h2[i] as usize);
        let same = he[x][0] == he[y][0];
        a.push(x as u32);
        b.push(if same { y } else { end_corner(y) } as u32);
    }
    for i in 0..n {
        let (x, y) = (h1[i] as usize, h2[i] as usize);
        let same = he[x][0] == he[y][0];
        a.push(end_corner(x) as u32);
        b.push(if same { end_corner(y) } else { y } as u32);
    }
    let (k, labels) = components(3 * f.len(), &a, &b);
    let mut orig = vec![0u32; k];
    for (c, &l) in labels.iter().enumerate() {
        orig[l as usize] = f[c / 3][c % 3];
    }
    (labels.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(), orig)
}

pub fn make_manifold(v: &[P3], f: &[Tri]) -> (Vec<Tri>, Vec<u32>, usize) {
    let he = half_edges(f);
    let g = edge_groups(&he, v.len() as u64);
    let (mut h1, mut h2) = g.pairs_of_two();
    let nonmanifold: Vec<usize> = (0..g.keys.len()).filter(|&i| g.count[i] > 2).collect();
    if !nonmanifold.is_empty() {
        let f1: Vec<u32> = h1.iter().map(|h| h / 3).collect();
        let f2: Vec<u32> = h2.iter().map(|h| h / 3).collect();
        let (nc, comp) = components(f.len(), &f1, &f2);
        let mut size = vec![0usize; nc];
        for &c in &comp {
            size[c as usize] += 1;
        }
        for &gi in &nonmanifold {
            for (x, y) in pair_ring(v, f, &he, g.members(gi), &comp, &size) {
                h1.push(x);
                h2.push(y);
            }
        }
    }
    let (nf, orig) = glue(f, &h1, &h2);
    (nf, orig, nonmanifold.len())
}

// --- stage 4: consistent winding ------------------------------------------------

fn components_of_faces(m: usize, g: &Groups) -> (usize, Vec<u32>, Vec<u32>, Vec<u32>) {
    let (h1, h2) = g.pairs_of_two();
    let f1: Vec<u32> = h1.iter().map(|h| h / 3).collect();
    let f2: Vec<u32> = h2.iter().map(|h| h / 3).collect();
    let (n, comp) = components(m, &f1, &f2);
    (n, comp, h1, h2)
}

/// Flip faces so neighbours agree, keeping the winding most of each shell already had:
/// (faces, how many were flipped).
pub fn orient(f: &[Tri]) -> (Vec<Tri>, usize) {
    let m = f.len();
    let he = half_edges(f);
    let base = f.iter().flatten().max().map_or(1, |&x| x as u64 + 1);
    let g = edge_groups(&he, base);
    let (ncomp, comp, h1, h2) = components_of_faces(m, &g);
    let f1: Vec<u32> = h1.iter().map(|h| h / 3).collect();
    let f2: Vec<u32> = h2.iter().map(|h| h / 3).collect();
    let same: Vec<bool> = h1.iter().zip(&h2).map(|(&x, &y)| he[x as usize][0] == he[y as usize][0]).collect();

    // one breadth-first walk from a virtual root tied to the first face of every shell
    let root = m as u32;
    let mut seeds = vec![u32::MAX; ncomp];
    for (i, &c) in comp.iter().enumerate() {
        if seeds[c as usize] == u32::MAX {
            seeds[c as usize] = i as u32;
        }
    }
    let mut rows = f1.clone();
    rows.extend(std::iter::repeat_n(root, ncomp));
    let mut cols = f2.clone();
    cols.extend(&seeds);
    let pred = bfs_predecessors(m + 1, &rows, &cols, root);
    let parent: Vec<u32> = (0..m).map(|i| if pred[i] >= 0 { pred[i] as u32 } else { root }).collect();

    // each face's relation to its parent (the first pair between them)
    let mut rel: HashMap<(u32, u32), bool> = HashMap::default();
    for i in 0..f1.len() {
        rel.entry((f1[i].min(f2[i]), f1[i].max(f2[i]))).or_insert(same[i]);
    }
    let step: Vec<bool> = (0..m)
        .map(|i| parent[i] != root && *rel.get(&((i as u32).min(parent[i]), (i as u32).max(parent[i]))).unwrap_or(&false))
        .collect();
    // flip = XOR of the relations along the path to the root
    let mut flip: Vec<Option<bool>> = vec![None; m];
    for i in 0..m {
        let mut path = Vec::new();
        let mut x = i as u32;
        while x != root && flip[x as usize].is_none() {
            path.push(x);
            x = parent[x as usize];
        }
        let mut acc = if x == root { false } else { flip[x as usize].unwrap() };
        for &p in path.iter().rev() {
            acc ^= step[p as usize];
            flip[p as usize] = Some(acc);
        }
    }
    let mut flip: Vec<bool> = flip.into_iter().map(|x| x.unwrap()).collect();
    let mut size = vec![0usize; ncomp];
    let mut flipped = vec![0usize; ncomp];
    for i in 0..m {
        size[comp[i] as usize] += 1;
        flipped[comp[i] as usize] += flip[i] as usize;
    }
    for i in 0..m {
        let c = comp[i] as usize;
        if 2 * flipped[c] > size[c] {
            flip[i] = !flip[i];
        }
    }
    let out = f.iter().zip(&flip).map(|(t, &x)| if x { [t[2], t[1], t[0]] } else { *t }).collect();
    (out, flip.iter().filter(|&&x| x).count())
}

// --- stage 5: hole filling ------------------------------------------------------

fn newell_normal(pts: &[P3]) -> P3 {
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        n[0] += (p[1] - q[1]) * (p[2] + q[2]);
        n[1] += (p[2] - q[2]) * (p[0] + q[0]);
        n[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    let l = norm(n);
    if l > 0.0 { n.map(|x| x / l) } else { n }
}

/// Minimum-weight triangulation of one hole, or None if it cannot be done without re-using an
/// edge the mesh already has. Weight is area, doubled to tripled for triangles that fold against
/// the hole's overall direction.
fn fill_loop(v: &[P3], lp: &[u32], edges: &HashSet<u64>, base: u64) -> Option<Vec<Tri>> {
    let k = lp.len();
    if k == 3 {
        return Some(vec![[lp[0], lp[1], lp[2]]]);
    }
    if k > MAX_DP_LOOP {
        return None;
    }
    let pts: Vec<P3> = lp.iter().map(|&i| v[i as usize]).collect();
    let normal = newell_normal(&pts);
    let allowed = |i: usize, j: usize| {
        if i == 0 && j == k - 1 {
            return true;
        }
        let (a, b) = (lp[i].min(lp[j]) as u64, lp[i].max(lp[j]) as u64);
        !edges.contains(&(a * base + b))
    };
    let mut w = vec![f64::INFINITY; k * k];
    let mut kk = vec![0usize; k * k];
    for i in 0..k - 1 {
        w[i * k + i + 1] = 0.0;
    }
    for d in 2..k {
        for i in 0..k - d {
            let j = i + d;
            let ij = sub(pts[j], pts[i]);
            // argmin: the first of the smallest (a NaN counts as smallest, as in numpy)
            let mut best = (f64::NAN, 0usize);
            for m in i + 1..j {
                let c = cross(sub(pts[m], pts[i]), ij);
                let area2 = norm(c);
                let cos = dot(c, normal) / area2.max(1e-300);
                let cost = w[i * k + m] + w[m * k + j] + area2 * (2.0 - cos);
                if m == i + 1 || (!best.0.is_nan() && (cost.is_nan() || cost < best.0)) {
                    best = (cost, m);
                }
            }
            w[i * k + j] = if allowed(i, j) { best.0 } else { f64::INFINITY };
            kk[i * k + j] = best.1;
        }
    }
    if !w[k - 1].is_finite() {
        return None;
    }
    let mut tris = Vec::new();
    let mut stack = vec![(0usize, k - 1)];
    while let Some((i, j)) = stack.pop() {
        if j - i < 2 {
            continue;
        }
        let mid = kk[i * k + j];
        tris.push([lp[i], lp[mid], lp[j]]);
        stack.push((i, mid));
        stack.push((mid, j));
    }
    Some(tris)
}

/// (vertices, faces, holes filled, triangles added, holes left open).
pub fn fill_holes(v: &[P3], f: &[Tri], progress: &mut dyn FnMut(f64)) -> (Vec<P3>, Vec<Tri>, usize, usize, usize) {
    let n = v.len();
    let he = half_edges(f);
    let g = edge_groups(&he, n as u64);
    let boundary: Vec<u32> = (0..g.keys.len()).filter(|&i| g.count[i] == 1).map(|i| g.order[g.start[i]]).collect();
    if boundary.is_empty() {
        return (v.to_vec(), f.to_vec(), 0, 0, 0);
    }
    let edges: HashSet<u64> = g.keys.iter().copied().collect();
    // a hole runs against its faces' edges
    let src: Vec<u32> = boundary.iter().map(|&h| he[h as usize][1]).collect();
    let dst: Vec<u32> = boundary.iter().map(|&h| he[h as usize][0]).collect();
    let mut nxt = vec![-1i64; n];
    let mut outs = vec![0u32; n];
    for (&s, &d) in src.iter().zip(&dst) {
        nxt[s as usize] = d as i64;
        outs[s as usize] += 1;
    }
    let mut seen = vec![false; n];
    let mut loops: Vec<Vec<u32>> = Vec::new();
    let mut unfilled = 0;
    for &s in &src {
        if seen[s as usize] {
            continue;
        }
        let mut lp = Vec::new();
        let mut x = s as i64;
        while x >= 0 && !seen[x as usize] && outs[x as usize] <= 1 {
            seen[x as usize] = true;
            lp.push(x as u32);
            x = nxt[x as usize];
        }
        if x == s as i64 && lp.len() >= 3 {
            loops.push(lp);
        } else {
            unfilled += 1;
        }
    }
    let mut nv = v.to_vec();
    let mut nf = f.to_vec();
    let mut added = 0;
    for (done, lp) in loops.iter().enumerate() {
        let tris = fill_loop(v, lp, &edges, n as u64).unwrap_or_else(|| {
            let c = nv.len() as u32;
            let mut mean = [0.0; 3];
            for &i in lp {
                for k in 0..3 {
                    mean[k] += v[i as usize][k];
                }
            }
            nv.push(mean.map(|x| x / lp.len() as f64));
            (0..lp.len()).map(|i| [lp[i], lp[(i + 1) % lp.len()], c]).collect()
        });
        added += tris.len();
        nf.extend(tris);
        progress((done + 1) as f64 / loops.len() as f64);
    }
    let filled = loops.len();
    (nv, nf, filled, added, unfilled)
}

// --- stages 6-7: shell orientation and debris -----------------------------------

/// Generalised winding number of a triangle set at a point (Jacobson et al. 2013).
pub fn winding_number(p: P3, tris: &[[P3; 3]]) -> f64 {
    let mut s = 0.0;
    for t in tris {
        let (a, b, c) = (sub(t[0], p), sub(t[1], p), sub(t[2], p));
        let (la, lb, lc) = (norm(a), norm(b), norm(c));
        let num = dot(a, cross(b, c));
        let den = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        s += num.atan2(den);
    }
    s / (2.0 * std::f64::consts::PI)
}

pub struct Shells {
    pub comp: Vec<u32>,
    pub closed: Vec<bool>,
    pub consistent: Vec<bool>,
    pub volume: Vec<f64>,
    pub debris: Vec<bool>,
    pub parity: Vec<usize>,
    pub container: Vec<i64>,
}

impl Shells {
    /// Per shell: whether to reverse it. Top-level shells must face outward; a nested shell keeps
    /// its orientation relative to its container, so a cavity stays a cavity when the whole model
    /// was inside out, and a solid stays a solid.
    pub fn outward_flips(&self) -> Vec<bool> {
        let n = self.closed.len();
        let mut flip = vec![false; n];
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&s| self.parity[s]);
        for s in order {
            if !(self.closed[s] && self.consistent[s] && !self.debris[s]) {
                continue;
            }
            flip[s] = if self.container[s] >= 0 { flip[self.container[s] as usize] } else { self.volume[s] < 0.0 };
        }
        flip
    }
}

pub fn shells(v: &[P3], f: &[Tri]) -> Shells {
    let m = f.len();
    let he = half_edges(f);
    let g = edge_groups(&he, v.len() as u64);
    let (ncomp, comp, h1, h2) = components_of_faces(m, &g);
    let mut closed = vec![true; ncomp];
    for gi in 0..g.keys.len() {
        if g.count[gi] != 2 {
            closed[comp[g.order[g.start[gi]] as usize / 3] as usize] = false;
        }
    }
    let mut consistent = vec![true; ncomp];
    for (&x, &y) in h1.iter().zip(&h2) {
        if he[x as usize][0] == he[y as usize][0] {
            consistent[comp[x as usize / 3] as usize] = false;
        }
    }
    let tri: Vec<[P3; 3]> = f.iter().map(|t| t.map(|i| v[i as usize])).collect();
    let mut volume = vec![0.0; ncomp];
    let mut area = vec![0.0; ncomp];
    for (i, t) in tri.iter().enumerate() {
        let c = comp[i] as usize;
        volume[c] += dot(t[0], cross(t[1], t[2]));
        area[c] += 0.5 * norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    }
    for x in volume.iter_mut() {
        *x /= 6.0;
    }
    // debris: shells with no thickness to speak of, and crumbs far too small to matter beside
    // the model (an exact arrangement leaves such where surfaces cross almost tangentially)
    let crumb = CRUMB_RATIO * crate::diagonal(v).powi(3);
    let debris: Vec<bool> = (0..ncomp)
        .map(|s| closed[s] && (volume[s].abs() <= DEBRIS_RATIO * area[s].powf(1.5) || volume[s].abs() <= crumb))
        .collect();

    let mut parity = vec![0usize; ncomp];
    let mut container = vec![-1i64; ncomp];
    let cand: Vec<usize> = (0..ncomp).filter(|&s| closed[s] && consistent[s] && !debris[s]).collect();
    if cand.len() > 1 {
        let mut lo = vec![[f64::INFINITY; 3]; ncomp];
        let mut hi = vec![[f64::NEG_INFINITY; 3]; ncomp];
        let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); ncomp];
        for (i, t) in tri.iter().enumerate() {
            let c = comp[i] as usize;
            faces_of[c].push(i);
            for p in t {
                for k in 0..3 {
                    lo[c][k] = lo[c][k].min(p[k]);
                    hi[c][k] = hi[c][k].max(p[k]);
                }
            }
        }
        for &a in &cand {
            for &b in &cand {
                if a == b || !(0..3).all(|k| lo[a][k] >= lo[b][k] && hi[a][k] <= hi[b][k]) {
                    continue;
                }
                let fa = &faces_of[a];
                let ns = fa.len().min(8);
                let tb: Vec<[P3; 3]> = faces_of[b].iter().map(|&i| tri[i]).collect();
                let step = if ns > 1 { (fa.len() - 1) as f64 / (ns - 1) as f64 } else { 0.0 };
                let inside = (0..ns).all(|s| {
                    let at = if s + 1 == ns && ns > 1 { fa.len() - 1 } else { (s as f64 * step) as usize };
                    let t = tri[fa[at]];
                    let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                    winding_number(c, &tb).abs() > 0.5
                });
                if inside {
                    parity[a] += 1;
                    if container[a] < 0 || volume[b].abs() < volume[container[a] as usize].abs() {
                        container[a] = b as i64;
                    }
                }
            }
        }
    }
    Shells { comp, closed, consistent, volume, debris, parity, container }
}

/// Stages 1-7: everything except merging overlaps.
pub fn repair_topology(v: &[P3], f: &[Tri], weld_tolerance: Option<f64>, step: &mut dyn FnMut(f64)) -> (Vec<P3>, Vec<Tri>, Log) {
    let mut log = Log::default();
    if f.is_empty() {
        return (v.to_vec(), Vec::new(), log);
    }
    let tol = weld_tolerance.unwrap_or_else(|| 1e-6 * crate::diagonal(v));

    let (v, f, merged) = weld(v, f, tol);
    log.welded_vertices = merged;
    step(0.05);

    let before = f.len();
    let f: Vec<Tri> = f.into_iter().filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    log.degenerate_removed = before - f.len();
    let (f, dup) = drop_duplicates(&f);
    log.duplicates_removed = dup;
    if f.is_empty() {
        return (Vec::new(), Vec::new(), log);
    }
    step(0.1);

    let (f, orig, nm) = make_manifold(&v, &f);
    log.nonmanifold_edges_resolved = nm;
    log.vertices_split = orig.len() - unique(orig.iter().copied()).len();
    let v: Vec<P3> = orig.iter().map(|&i| v[i as usize]).collect();
    step(0.2);

    let (f, flipped) = orient(&f);
    log.faces_flipped = flipped;
    step(0.3);

    let (v, f, filled, added, left) = fill_holes(&v, &f, &mut |x| step(0.3 + 0.6 * x));
    log.holes_filled = filled;
    log.triangles_added = added;
    log.holes_left_open = left;

    let s = shells(&v, &f);
    let invert = s.outward_flips();
    log.shells_turned_outward = invert.iter().filter(|&&x| x).count();
    log.debris_shells_removed = s.debris.iter().filter(|&&x| x).count();
    let f: Vec<Tri> = f
        .iter()
        .zip(&s.comp)
        .filter(|(_, c)| !s.debris[**c as usize])
        .map(|(t, &c)| if invert[c as usize] { [t[2], t[1], t[0]] } else { *t })
        .collect();
    let (v, f) = crate::compact(&v, &f);
    step(1.0);
    (v, f, log)
}
