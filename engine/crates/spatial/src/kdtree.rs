//! A k-d tree over points of any (fixed) dimension.

pub struct KdTree {
    dim: usize,
    pts: Vec<f64>,   // n * dim
    idx: Vec<u32>,   // point order, as the nodes split it
    nodes: Vec<Node>,
}

struct Node {
    start: u32,
    end: u32,
    // inner: split axis and value, children at left/right; leaf: left == u32::MAX
    axis: u32,
    split: f64,
    left: u32,
    right: u32,
    lo: Vec<f64>,
    hi: Vec<f64>,
}

const LEAF: usize = 12;

impl KdTree {
    pub fn new(pts: &[f64], dim: usize) -> KdTree {
        assert!(dim > 0 && pts.len() % dim == 0);
        let n = pts.len() / dim;
        let mut t = KdTree { dim, pts: pts.to_vec(), idx: (0..n as u32).collect(), nodes: Vec::new() };
        if n > 0 {
            t.build(0, n);
        }
        t
    }

    pub fn len(&self) -> usize {
        self.pts.len() / self.dim
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    fn p(&self, i: u32) -> &[f64] {
        &self.pts[i as usize * self.dim..(i as usize + 1) * self.dim]
    }

    fn build(&mut self, start: usize, end: usize) -> u32 {
        let d = self.dim;
        let mut lo = vec![f64::INFINITY; d];
        let mut hi = vec![f64::NEG_INFINITY; d];
        for &i in &self.idx[start..end] {
            for k in 0..d {
                let x = self.pts[i as usize * d + k];
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        let id = self.nodes.len() as u32;
        self.nodes.push(Node { start: start as u32, end: end as u32, axis: 0, split: 0.0, left: u32::MAX, right: u32::MAX, lo: lo.clone(), hi: hi.clone() });
        if end - start <= LEAF {
            return id;
        }
        let axis = (0..d).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
        if hi[axis] - lo[axis] <= 0.0 {
            return id; // all the same point
        }
        let mid = (start + end) / 2;
        let pts = &self.pts;
        self.idx[start..end].select_nth_unstable_by(mid - start, |&a, &b| pts[a as usize * d + axis].total_cmp(&pts[b as usize * d + axis]));
        let split = self.pts[self.idx[mid] as usize * d + axis];
        let l = self.build(start, mid);
        let r = self.build(mid, end);
        let node = &mut self.nodes[id as usize];
        node.axis = axis as u32;
        node.split = split;
        node.left = l;
        node.right = r;
        id
    }

    fn box_dist2(&self, n: &Node, q: &[f64]) -> f64 {
        let mut s = 0.0;
        for k in 0..self.dim {
            let d = if q[k] < n.lo[k] { n.lo[k] - q[k] } else if q[k] > n.hi[k] { q[k] - n.hi[k] } else { 0.0 };
            s += d * d;
        }
        s
    }

    fn d2(&self, a: &[f64], b: &[f64]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
    }

    /// The nearest point to `q` no further than `bound`: (distance, index), or None.
    pub fn nearest(&self, q: &[f64], bound: f64) -> Option<(f64, u32)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best = (bound * bound, u32::MAX);
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if self.box_dist2(node, q) > best.0 {
                continue;
            }
            if node.left == u32::MAX {
                for &i in &self.idx[node.start as usize..node.end as usize] {
                    let d = self.d2(self.p(i), q);
                    if d <= best.0 && (d < best.0 || i < best.1) {
                        best = (d, i);
                    }
                }
            } else {
                let go_left = q[node.axis as usize] < node.split;
                let (near, far) = if go_left { (node.left, node.right) } else { (node.right, node.left) };
                stack.push(far);
                stack.push(near);
            }
        }
        (best.1 != u32::MAX).then(|| (best.0.sqrt(), best.1))
    }

    /// Every point within `r` of `q` (inclusive), in increasing index order.
    pub fn within(&self, q: &[f64], r: f64) -> Vec<u32> {
        let mut out = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let r2 = r * r;
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if self.box_dist2(node, q) > r2 {
                continue;
            }
            if node.left == u32::MAX {
                for &i in &self.idx[node.start as usize..node.end as usize] {
                    if self.d2(self.p(i), q) <= r2 {
                        out.push(i);
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
        out.sort_unstable();
        out
    }

    /// How many pairs `pairs(r)` would return, found without storing them (so a caller can
    /// check the memory they would take first).
    pub fn count_pairs(&self, r: f64) -> u64 {
        (0..self.len() as u32).map(|i| self.within(self.p(i), r).into_iter().filter(|&j| j > i).count() as u64).sum()
    }

    /// Every pair (i < j) of points within `r` of each other, sorted.
    pub fn pairs(&self, r: f64) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for i in 0..self.len() as u32 {
            for j in self.within(self.p(i), r) {
                if j > i {
                    out.push((i, j));
                }
            }
        }
        out.sort_unstable();
        out
    }
}
