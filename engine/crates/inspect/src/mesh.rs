//! A triangle mesh prepared for measuring: face normals and areas, angle-weighted vertex normals,
//! edge pseudo-normals (for signed distances), face neighbours, and a bounding volume hierarchy for
//! nearest-point and ray queries.

use fixedhash::HashMap;

use crate::la::*;

pub struct Mesh {
    pub v: Vec<V3>,
    pub t: Vec<[u32; 3]>,
    pub face_normal: Vec<V3>,
    pub area: Vec<f64>,
    pub vertex_normal: Vec<V3>,
    /// Per face, the pseudo-normal of each edge (corner i to i + 1): the sum of its faces' normals.
    pub edge_normal: Vec<[V3; 3]>,
    /// Per face, the face across each edge (corner i to i + 1), u32::MAX on an open or
    /// non-manifold edge.
    pub across: Vec<[u32; 3]>,
    /// Each vertex's first copy (vertices at exactly the same place count as one).
    pub canon: Vec<u32>,
    bvh: Bvh,
}

pub const NONE: u32 = u32::MAX;

impl Mesh {
    pub fn new(v: &[V3], t: &[[u32; 3]]) -> Mesh {
        let mut face_normal = Vec::with_capacity(t.len());
        let mut area = Vec::with_capacity(t.len());
        let mut vertex_normal = vec![[0.0; 3]; v.len()];
        for f in t {
            let [a, b, c] = f.map(|i| v[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let len = norm(n);
            area.push(len / 2.0);
            let n = if len > 0.0 { mul(n, 1.0 / len) } else { [0.0; 3] };
            face_normal.push(n);
            for k in 0..3 {
                let p = v[f[k] as usize];
                let e1 = unit(sub(v[f[(k + 1) % 3] as usize], p));
                let e2 = unit(sub(v[f[(k + 2) % 3] as usize], p));
                let angle = dot(e1, e2).clamp(-1.0, 1.0).acos();
                let vn = &mut vertex_normal[f[k] as usize];
                *vn = add(*vn, mul(n, angle));
            }
        }
        for n in vertex_normal.iter_mut() {
            *n = unit(*n);
        }
        let mut first: HashMap<[u64; 3], u32> = HashMap::with_capacity_and_hasher(v.len(), Default::default());
        let canon: Vec<u32> = v.iter().enumerate().map(|(i, p)| *first.entry(p.map(|x| (x + 0.0).to_bits())).or_insert(i as u32)).collect();
        let mut edges: HashMap<(u32, u32), Vec<(u32, u8)>> = HashMap::with_capacity_and_hasher(t.len() * 3 / 2, Default::default());
        for (i, f) in t.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (canon[f[k] as usize], canon[f[(k + 1) % 3] as usize]);
                edges.entry((a.min(b), a.max(b))).or_default().push((i as u32, k as u8));
            }
        }
        let mut across = vec![[NONE; 3]; t.len()];
        let mut edge_normal: Vec<[V3; 3]> = face_normal.iter().map(|n| [*n; 3]).collect();
        for uses in edges.values() {
            if uses.len() == 2 {
                let ((f, k), (g, l)) = (uses[0], uses[1]);
                across[f as usize][k as usize] = g;
                across[g as usize][l as usize] = f;
                let n = unit(add(face_normal[f as usize], face_normal[g as usize]));
                edge_normal[f as usize][k as usize] = n;
                edge_normal[g as usize][l as usize] = n;
            }
        }
        let bvh = Bvh::new(v, t);
        // copies of a vertex share one normal
        let mut shared = vec![[0.0; 3]; v.len()];
        for (i, n) in vertex_normal.iter().enumerate() {
            let c = canon[i] as usize;
            shared[c] = add(shared[c], *n);
        }
        let vertex_normal = (0..v.len()).map(|i| unit(shared[canon[i] as usize])).collect();
        Mesh { v: v.to_vec(), t: t.to_vec(), face_normal, area, vertex_normal, edge_normal, across, canon, bvh }
    }

    pub fn corners(&self, f: usize) -> [V3; 3] {
        self.t[f].map(|i| self.v[i as usize])
    }

    pub fn centroid(&self, f: usize) -> V3 {
        let [a, b, c] = self.corners(f);
        mul(add(add(a, b), c), 1.0 / 3.0)
    }

    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &self.v {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    pub fn diagonal(&self) -> f64 {
        let (lo, hi) = self.bounds();
        if self.v.is_empty() { 0.0 } else { dist(lo, hi) }
    }

    /// Enclosed volume (signed: negative for an inward-facing shell).
    pub fn volume(&self) -> f64 {
        self.t
            .iter()
            .map(|f| {
                let [a, b, c] = f.map(|i| self.v[i as usize]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// The nearest point on the surface to `p`: (face, point, signed distance). The sign comes
    /// from the pseudo-normal of the feature the point lies on (face, edge or corner), so it is
    /// positive outside a closed outward mesh.
    pub fn nearest(&self, p: V3) -> Option<(usize, V3, f64)> {
        let (f, q, feature) = self.bvh.nearest(&self.v, &self.t, p)?;
        let n = match feature {
            Feature::Face => self.face_normal[f],
            Feature::Corner(k) => self.vertex_normal[self.t[f][k] as usize],
            Feature::Edge(k) => self.edge_normal[f][k],
        };
        let d = dist(p, q);
        Some((f, q, if dot(sub(p, q), n) < 0.0 { -d } else { d }))
    }

    /// The first face a ray from `o` along unit `d` hits beyond `min_t`, skipping `skip(face)`:
    /// (face, distance).
    pub fn ray(&self, o: V3, d: V3, min_t: f64, skip: impl Fn(usize) -> bool) -> Option<(usize, f64)> {
        self.bvh.ray(&self.v, &self.t, o, d, min_t, &skip)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feature {
    Face,
    Corner(usize),
    /// Edge from corner k to k + 1.
    Edge(usize),
}

/// The nearest point on triangle abc to p, and the feature it lies on.
pub fn nearest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, Feature) {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Feature::Corner(0));
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Feature::Corner(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, mul(ab, v)), Feature::Edge(0));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Feature::Corner(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, mul(ac, w)), Feature::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, mul(sub(c, b), w)), Feature::Edge(1));
    }
    let denom = 1.0 / (va + vb + vc);
    if !denom.is_finite() {
        // degenerate triangle: nearest of its corners
        let best = [a, b, c].into_iter().enumerate().min_by(|x, y| dist(p, x.1).total_cmp(&dist(p, y.1))).unwrap();
        return (best.1, Feature::Corner(best.0));
    }
    let v = vb * denom;
    let w = vc * denom;
    (add(a, add(mul(ab, v), mul(ac, w))), Feature::Face)
}

/// Moller-Trumbore: distance along the ray to triangle abc, if it is hit.
fn ray_triangle(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<f64> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-300 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, a);
    let u = dot(s, h) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, q) * inv)
}

struct Node {
    lo: V3,
    hi: V3,
    /// Leaf: faces[start..start + count]; inner: children at `start` and `start + 1`... encoded as
    /// left = start, right = count with `leaf` false.
    start: u32,
    count: u32,
    leaf: bool,
}

struct Bvh {
    nodes: Vec<Node>,
    faces: Vec<u32>,
}

fn box_of(v: &[V3], f: &[u32; 3]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &i in f {
        for k in 0..3 {
            lo[k] = lo[k].min(v[i as usize][k]);
            hi[k] = hi[k].max(v[i as usize][k]);
        }
    }
    (lo, hi)
}

fn box_dist2(lo: V3, hi: V3, p: V3) -> f64 {
    let mut s = 0.0;
    for k in 0..3 {
        let d = if p[k] < lo[k] { lo[k] - p[k] } else if p[k] > hi[k] { p[k] - hi[k] } else { 0.0 };
        s += d * d;
    }
    s
}

fn box_ray(lo: V3, hi: V3, o: V3, inv: V3, max_t: f64) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, max_t);
    for k in 0..3 {
        let a = (lo[k] - o[k]) * inv[k];
        let b = (hi[k] - o[k]) * inv[k];
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        if a.is_nan() || b.is_nan() {
            continue;
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

impl Bvh {
    fn new(v: &[V3], t: &[[u32; 3]]) -> Bvh {
        let boxes: Vec<(V3, V3)> = t.iter().map(|f| box_of(v, f)).collect();
        let mid: Vec<V3> = boxes.iter().map(|(lo, hi)| mul(add(*lo, *hi), 0.5)).collect();
        let mut faces: Vec<u32> = (0..t.len() as u32).collect();
        let mut nodes = Vec::with_capacity(2 * t.len() / 4 + 1);
        if !t.is_empty() {
            Self::build(&mut nodes, &mut faces, 0, t.len(), &boxes, &mid);
        }
        Bvh { nodes, faces }
    }

    fn build(nodes: &mut Vec<Node>, faces: &mut [u32], start: usize, end: usize, boxes: &[(V3, V3)], mid: &[V3]) -> u32 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &f in &faces[start..end] {
            for k in 0..3 {
                lo[k] = lo[k].min(boxes[f as usize].0[k]);
                hi[k] = hi[k].max(boxes[f as usize].1[k]);
            }
        }
        let id = nodes.len() as u32;
        nodes.push(Node { lo, hi, start: start as u32, count: (end - start) as u32, leaf: true });
        if end - start <= 4 {
            return id;
        }
        let ext = sub(hi, lo);
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        let m = (start + end) / 2;
        faces[start..end].select_nth_unstable_by(m - start, |&a, &b| mid[a as usize][axis].total_cmp(&mid[b as usize][axis]));
        let l = Self::build(nodes, faces, start, m, boxes, mid);
        let r = Self::build(nodes, faces, m, end, boxes, mid);
        nodes[id as usize] = Node { lo, hi, start: l, count: r, leaf: false };
        id
    }

    fn nearest(&self, v: &[V3], t: &[[u32; 3]], p: V3) -> Option<(usize, V3, Feature)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best = (f64::INFINITY, 0usize, [0.0; 3], Feature::Face);
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if box_dist2(node.lo, node.hi, p) >= best.0 {
                continue;
            }
            if node.leaf {
                for &f in &self.faces[node.start as usize..(node.start + node.count) as usize] {
                    let [a, b, c] = t[f as usize].map(|i| v[i as usize]);
                    let (q, feat) = nearest_on_triangle(p, a, b, c);
                    let d2 = dot(sub(p, q), sub(p, q));
                    if d2 < best.0 {
                        best = (d2, f as usize, q, feat);
                    }
                }
            } else {
                let (l, r) = (node.start, node.count);
                let dl = box_dist2(self.nodes[l as usize].lo, self.nodes[l as usize].hi, p);
                let dr = box_dist2(self.nodes[r as usize].lo, self.nodes[r as usize].hi, p);
                if dl < dr {
                    stack.push(r);
                    stack.push(l);
                } else {
                    stack.push(l);
                    stack.push(r);
                }
            }
        }
        best.0.is_finite().then_some((best.1, best.2, best.3))
    }

    fn ray(&self, v: &[V3], t: &[[u32; 3]], o: V3, d: V3, min_t: f64, skip: &dyn Fn(usize) -> bool) -> Option<(usize, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = d.map(|x| 1.0 / x);
        let mut best = (f64::INFINITY, usize::MAX);
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if box_ray(node.lo, node.hi, o, inv, best.0).is_none() {
                continue;
            }
            if node.leaf {
                for &f in &self.faces[node.start as usize..(node.start + node.count) as usize] {
                    if skip(f as usize) {
                        continue;
                    }
                    let [a, b, c] = t[f as usize].map(|i| v[i as usize]);
                    if let Some(h) = ray_triangle(o, d, a, b, c)
                        && h > min_t
                        && h < best.0
                    {
                        best = (h, f as usize);
                    }
                }
            } else {
                stack.push(node.start);
                stack.push(node.count);
            }
        }
        best.0.is_finite().then_some((best.1, best.0))
    }
}
