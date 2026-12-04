//! Constrained Delaunay triangulation of a face's parameter plane: boundary points, the boundary
//! edges between them kept as constraints, refinement points inserted later. Written for 3DTools
//! in place of the `spade` crate, so STEP import depends on nothing outside the engine but the
//! `robust` predicates the rest of the engine already uses.
//!
//! Everything sits inside a large triangle (vertices 0, 1 and 2, never returned by `insert`);
//! the triangles touching it are outside every boundary loop, so `inside` drops them along with
//! the rest of the outside. Triangles are never deleted, only rewritten in place or appended, so
//! a triangle's index stays valid until the next insertion.

use robust::{Coord, incircle, orient2d};
use std::collections::VecDeque;

const NONE: usize = usize::MAX;

/// Where a point lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loc {
    /// On this vertex.
    Vertex(usize),
    /// On side `i` of triangle `t` (the side opposite its corner `i`), not on a corner.
    Edge(usize, usize),
    /// Strictly inside triangle `t`.
    Face(usize),
}

#[derive(Debug, Clone, Copy)]
struct Tri {
    /// Corners, counter-clockwise.
    v: [usize; 3],
    /// Neighbour across the side opposite each corner (`NONE` past the enclosing triangle).
    n: [usize; 3],
    /// Whether the side opposite each corner is a constraint.
    c: [bool; 3],
}

pub struct Cdt {
    pts: Vec<[f64; 2]>,
    tris: Vec<Tri>,
    /// A triangle at each vertex.
    at: Vec<usize>,
    /// The last vertex inserted: where a search without a hint starts.
    last: usize,
    /// For the search's random choice of side (fixed seed: the same input, the same mesh).
    seed: u64,
}

fn c(p: [f64; 2]) -> Coord<f64> {
    Coord { x: p[0], y: p[1] }
}

impl Cdt {
    /// Vertices numbered from here are the caller's (0..3 are the enclosing triangle).
    pub const FIRST: usize = 3;

    /// A triangulation for points within `lo`..`hi`.
    pub fn new(lo: [f64; 2], hi: [f64; 2]) -> Cdt {
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let r = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
        let far = 1000.0 * r;
        let pts = vec![
            [mid[0] - far, mid[1] - far],
            [mid[0] + far, mid[1] - far],
            [mid[0], mid[1] + far],
        ];
        let tris = vec![Tri { v: [0, 1, 2], n: [NONE; 3], c: [false; 3] }];
        Cdt { pts, tris, at: vec![0; 3], last: 0, seed: 0x9E37_79B9_7F4A_7C15 }
    }

    pub fn pos(&self, v: usize) -> [f64; 2] {
        self.pts[v]
    }

    /// Corners of triangle `t`, counter-clockwise.
    pub fn tri(&self, t: usize) -> [usize; 3] {
        self.tris[t].v
    }

    /// Triangles, counting those outside the boundary (indices `0..tri_count()`).
    pub fn tri_count(&self) -> usize {
        self.tris.len()
    }

    /// Triangles not touching the enclosing triangle.
    pub fn inner_count(&self) -> usize {
        self.tris.iter().filter(|t| t.v.iter().all(|&v| v >= Self::FIRST)).count()
    }

    /// Side `i` of triangle `t` (opposite corner `i`), as (from, to) counter-clockwise.
    pub fn edge(&self, t: usize, i: usize) -> (usize, usize) {
        let v = self.tris[t].v;
        (v[(i + 1) % 3], v[(i + 2) % 3])
    }

    pub fn is_constraint(&self, t: usize, i: usize) -> bool {
        self.tris[t].c[i]
    }

    fn orient(&self, a: usize, b: usize, p: [f64; 2]) -> f64 {
        orient2d(c(self.pts[a]), c(self.pts[b]), c(p))
    }

    fn random(&mut self) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % 3) as usize
    }

    fn corner(&self, t: usize, v: usize) -> usize {
        self.tris[t].v.iter().position(|&x| x == v).expect("vertex of triangle")
    }

    /// The side of `t` that faces `u`.
    fn side_to(&self, t: usize, u: usize) -> usize {
        self.tris[t].n.iter().position(|&x| x == u).expect("neighbouring triangle")
    }

    fn relink(&mut self, t: usize, old: usize, new: usize) {
        if t != NONE {
            let i = self.side_to(t, old);
            self.tris[t].n[i] = new;
        }
    }

    /// The triangles around vertex `v`.
    pub fn tris_around(&self, v: usize) -> Vec<usize> {
        let start = self.at[v];
        let mut out = vec![start];
        // counter-clockwise: across the side from v to the corner after the next one
        let mut t = start;
        loop {
            let k = self.corner(t, v);
            t = self.tris[t].n[(k + 1) % 3];
            if t == NONE || t == start {
                break;
            }
            out.push(t);
        }
        if t == NONE {
            // an open fan (a corner of the enclosing triangle): the other way round as well
            let mut t = start;
            loop {
                let k = self.corner(t, v);
                t = self.tris[t].n[(k + 2) % 3];
                if t == NONE {
                    break;
                }
                out.push(t);
            }
        }
        out
    }

    /// Where `p` lies, searching from vertex `hint` (or the last one inserted). `None` when it
    /// is outside the enclosing triangle or not a finite point.
    pub fn locate(&mut self, p: [f64; 2], hint: Option<usize>) -> Option<Loc> {
        if !(p[0].is_finite() && p[1].is_finite()) {
            return None;
        }
        let mut t = self.at[hint.unwrap_or(self.last)];
        let mut steps = 0usize;
        'walk: loop {
            steps += 1;
            if steps > 4 * self.tris.len() + 64 {
                return self.locate_slowly(p);
            }
            let first = self.random();
            for k in 0..3 {
                let i = (first + k) % 3;
                let (a, b) = self.edge(t, i);
                if self.orient(a, b, p) < 0.0 {
                    let u = self.tris[t].n[i];
                    if u == NONE {
                        return None;
                    }
                    t = u;
                    continue 'walk;
                }
            }
            return Some(self.classify_in(t, p));
        }
    }

    /// `p` is in triangle `t` or on its sides.
    fn classify_in(&self, t: usize, p: [f64; 2]) -> Loc {
        let v = self.tris[t].v;
        if let Some(&x) = v.iter().find(|&&x| self.pts[x] == p) {
            return Loc::Vertex(x);
        }
        for i in 0..3 {
            let (a, b) = self.edge(t, i);
            if self.orient(a, b, p) == 0.0 {
                return Loc::Edge(t, i);
            }
        }
        Loc::Face(t)
    }

    /// The search above gave up (it cannot, on a valid triangulation): every triangle in turn.
    fn locate_slowly(&self, p: [f64; 2]) -> Option<Loc> {
        (0..self.tris.len())
            .find(|&t| (0..3).all(|i| {
                let (a, b) = self.edge(t, i);
                self.orient(a, b, p) >= 0.0
            }))
            .map(|t| self.classify_in(t, p))
    }

    /// Inserts `p`, returning its vertex: an existing one at exactly the same place, or a new
    /// one numbered next. `Err` for a point that is not finite or lies outside the
    /// triangulation's range.
    pub fn insert(&mut self, p: [f64; 2]) -> Result<usize, ()> {
        let loc = self.locate(p, None).ok_or(())?;
        let k = match loc {
            Loc::Vertex(v) => return Ok(v),
            Loc::Face(t) => {
                let k = self.add_point(p, t);
                self.split_face(t, k);
                k
            }
            Loc::Edge(t, i) => {
                if self.tris[t].n[i] == NONE {
                    return Err(()); // on the enclosing triangle
                }
                let k = self.add_point(p, t);
                self.split_edge(t, i, k);
                k
            }
        };
        self.last = k;
        Ok(k)
    }

    fn add_point(&mut self, p: [f64; 2], t: usize) -> usize {
        self.pts.push(p);
        self.at.push(t);
        self.pts.len() - 1
    }

    fn push_tri(&mut self, tri: Tri) -> usize {
        self.tris.push(tri);
        self.tris.len() - 1
    }

    fn split_face(&mut self, t: usize, k: usize) {
        let Tri { v: [a, b, cc], n: [n0, n1, n2], c: [c0, c1, c2] } = self.tris[t];
        let tb = self.push_tri(Tri { v: [b, cc, k], n: [NONE; 3], c: [false, false, c0] });
        let tc = self.push_tri(Tri { v: [cc, a, k], n: [NONE; 3], c: [false, false, c1] });
        self.tris[t] = Tri { v: [a, b, k], n: [tb, tc, n2], c: [false, false, c2] };
        self.tris[tb].n = [tc, t, n0];
        self.tris[tc].n = [t, tb, n1];
        self.relink(n0, t, tb);
        self.relink(n1, t, tc);
        self.at[a] = t;
        self.at[b] = tb;
        self.at[cc] = tc;
        self.at[k] = t;
        self.legalize(vec![(t, 2), (tb, 2), (tc, 2)]);
    }

    fn split_edge(&mut self, t: usize, i: usize, k: usize) {
        let tt = self.tris[t];
        let (p, q, r) = (tt.v[i], tt.v[(i + 1) % 3], tt.v[(i + 2) % 3]);
        let (a_rp, a_pq) = (tt.n[(i + 1) % 3], tt.n[(i + 2) % 3]);
        let (c_rp, c_pq, c_qr) = (tt.c[(i + 1) % 3], tt.c[(i + 2) % 3], tt.c[i]);
        let u = tt.n[i];
        let uu = self.tris[u];
        let j = self.side_to(u, t);
        let s = uu.v[j];
        let (b_qs, b_sr) = (uu.n[(j + 1) % 3], uu.n[(j + 2) % 3]);
        let (c_qs, c_sr) = (uu.c[(j + 1) % 3], uu.c[(j + 2) % 3]);
        let t2 = self.push_tri(Tri { v: [p, k, r], n: [NONE; 3], c: [c_qr, c_rp, false] });
        let u2 = self.push_tri(Tri { v: [s, k, q], n: [NONE; 3], c: [c_qr, c_qs, false] });
        self.tris[t] = Tri { v: [p, q, k], n: [u2, t2, a_pq], c: [c_qr, false, c_pq] };
        self.tris[u] = Tri { v: [s, r, k], n: [t2, u2, b_sr], c: [c_qr, false, c_sr] };
        self.tris[t2].n = [u, a_rp, t];
        self.tris[u2].n = [t, b_qs, u];
        self.relink(a_rp, t, t2);
        self.relink(b_qs, u, u2);
        self.at[p] = t;
        self.at[q] = t;
        self.at[r] = t2;
        self.at[s] = u;
        self.at[k] = t;
        self.legalize(vec![(t, 2), (t2, 1), (u, 2), (u2, 1)]);
    }

    /// Flips side `i` of `t` (shared with `u`): corners p (= corner i), q, r of `t` and s of
    /// `u` become `t` = (p, q, s) and `u` = (s, r, p). Returns `u`.
    fn flip(&mut self, t: usize, i: usize) -> usize {
        let tt = self.tris[t];
        let (p, q, r) = (tt.v[i], tt.v[(i + 1) % 3], tt.v[(i + 2) % 3]);
        let (n_rp, n_pq) = (tt.n[(i + 1) % 3], tt.n[(i + 2) % 3]);
        let (c_rp, c_pq) = (tt.c[(i + 1) % 3], tt.c[(i + 2) % 3]);
        let u = tt.n[i];
        let uu = self.tris[u];
        let j = self.side_to(u, t);
        let s = uu.v[j];
        let (n_qs, n_sr) = (uu.n[(j + 1) % 3], uu.n[(j + 2) % 3]);
        let (c_qs, c_sr) = (uu.c[(j + 1) % 3], uu.c[(j + 2) % 3]);
        self.tris[t] = Tri { v: [p, q, s], n: [n_qs, u, n_pq], c: [c_qs, false, c_pq] };
        self.tris[u] = Tri { v: [s, r, p], n: [n_rp, t, n_sr], c: [c_rp, false, c_sr] };
        self.relink(n_qs, u, t);
        self.relink(n_rp, t, u);
        self.at[p] = t;
        self.at[q] = t;
        self.at[s] = u;
        self.at[r] = u;
        u
    }

    /// Whether side `i` of `t` breaks the Delaunay condition (constraints never do).
    fn illegal(&self, t: usize, i: usize) -> bool {
        let tt = &self.tris[t];
        let u = tt.n[i];
        if u == NONE || tt.c[i] {
            return false;
        }
        let s = self.tris[u].v[self.side_to(u, t)];
        let [a, b, d] = tt.v;
        incircle(c(self.pts[a]), c(self.pts[b]), c(self.pts[d]), c(self.pts[s])) > 0.0
    }

    /// Restores the Delaunay condition around a new vertex: each (t, i) has the new vertex at
    /// corner i.
    fn legalize(&mut self, mut stack: Vec<(usize, usize)>) {
        while let Some((t, i)) = stack.pop() {
            if self.illegal(t, i) {
                let u = self.flip(t, i);
                stack.push((t, 0));
                stack.push((u, 2));
            }
        }
    }

    /// The triangle with side from `a` to `b` (counter-clockwise), and which side it is.
    fn find_edge(&self, a: usize, b: usize) -> Option<(usize, usize)> {
        self.tris_around(a).into_iter().find_map(|t| {
            let k = self.corner(t, a);
            (self.tris[t].v[(k + 1) % 3] == b).then_some((t, (k + 2) % 3))
        })
    }

    pub fn exists_constraint(&self, a: usize, b: usize) -> bool {
        self.find_edge(a, b).is_some_and(|(t, i)| self.tris[t].c[i])
    }

    fn mark_constraint(&mut self, a: usize, b: usize) {
        let (t, i) = self.find_edge(a, b).expect("constraint edge in the triangulation");
        self.tris[t].c[i] = true;
        let u = self.tris[t].n[i];
        if u != NONE {
            let j = self.side_to(u, t);
            self.tris[u].c[j] = true;
        }
    }

    /// Follows the segment from vertex `a` to vertex `b`: the vertices it passes through
    /// exactly (`b` last) and, for each stretch between them, the edges it crosses as
    /// (left, right) vertex pairs.
    fn trace(&self, a: usize, b: usize) -> Vec<(usize, Vec<(usize, usize)>)> {
        let pb = self.pts[b];
        let mut out = Vec::new();
        let mut v = a;
        while v != b {
            let pv = self.pts[v];
            let ahead = |w: usize| {
                let pw = self.pts[w];
                (pw[0] - pv[0]) * (pb[0] - pv[0]) + (pw[1] - pv[1]) * (pb[1] - pv[1]) > 0.0
            };
            // the triangle at v whose corner opens towards b
            let mut crossed = Vec::new();
            let mut next = None;
            let mut first = None;
            for t in self.tris_around(v) {
                let k = self.corner(t, v);
                let (x, y) = (self.tris[t].v[(k + 1) % 3], self.tris[t].v[(k + 2) % 3]);
                let ox = orient2d(c(pv), c(self.pts[x]), c(pb));
                let oy = orient2d(c(pv), c(self.pts[y]), c(pb));
                if ox == 0.0 && ahead(x) {
                    next = Some(x);
                    break;
                }
                if oy == 0.0 && ahead(y) {
                    next = Some(y);
                    break;
                }
                if ox > 0.0 && oy < 0.0 {
                    first = Some((t, y, x)); // y on the left of v->b, x on the right
                    break;
                }
            }
            let next = match (next, first) {
                (Some(w), _) => w,
                (None, Some((mut t, mut l, mut r))) => loop {
                    crossed.push((l, r));
                    // across the side (l, r) of t: the corner that is neither
                    let side = (0..3).find(|&i| self.tris[t].v[i] != l && self.tris[t].v[i] != r);
                    let u = self.tris[t].n[side.expect("crossed side")];
                    let o = self.tris[u].v.into_iter().find(|&w| w != l && w != r).expect("third corner");
                    let oo = orient2d(c(pv), c(pb), c(self.pts[o]));
                    if oo == 0.0 {
                        break o;
                    }
                    if oo > 0.0 {
                        l = o;
                    } else {
                        r = o;
                    }
                    t = u;
                },
                (None, None) => unreachable!("no triangle at a vertex opens towards the segment"),
            };
            out.push((next, crossed));
            v = next;
        }
        out
    }

    /// Makes the segment from `a` to `b` a constraint, split at any vertex lying exactly on it.
    /// `Err` with the constraint edges it would cross (as vertex pairs), changing nothing.
    pub fn add_constraint(&mut self, a: usize, b: usize) -> Result<(), Vec<(usize, usize)>> {
        if a == b {
            return Ok(());
        }
        let stretches = self.trace(a, b);
        let conflicts: Vec<(usize, usize)> = stretches
            .iter()
            .flat_map(|(_, crossed)| crossed.iter().copied())
            .filter(|&(l, r)| self.exists_constraint(l, r) || self.exists_constraint(r, l))
            .collect();
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        let mut from = a;
        for (to, crossed) in stretches {
            if !crossed.is_empty() {
                self.force_edge(from, to, crossed);
            }
            self.mark_constraint(from, to);
            from = to;
        }
        Ok(())
    }

    /// Flips the crossed edges away until the edge from `a` to `b` exists (Sloan), then
    /// restores the Delaunay condition on the edges made.
    fn force_edge(&mut self, a: usize, b: usize, crossed: Vec<(usize, usize)>) {
        let (pa, pb) = (self.pts[a], self.pts[b]);
        let crosses = |cdt: &Cdt, x: usize, y: usize| {
            let (ox, oy) = (orient2d(c(pa), c(pb), c(cdt.pts[x])), orient2d(c(pa), c(pb), c(cdt.pts[y])));
            ox * oy < 0.0 && x != a && x != b && y != a && y != b
        };
        let mut queue: VecDeque<(usize, usize)> = crossed.into();
        let mut made = Vec::new();
        let mut stuck = 0usize;
        while let Some((x, y)) = queue.pop_front() {
            let (t, i) = match self.find_edge(x, y) {
                Some(e) => e,
                None => continue, // flipped away already
            };
            let u = self.tris[t].n[i];
            let p = self.tris[t].v[i];
            let s = self.tris[u].v[self.side_to(u, t)];
            // the quadrilateral p, x, s, y must be convex for its diagonal to turn
            let o1 = orient2d(c(self.pts[p]), c(self.pts[s]), c(self.pts[x]));
            let o2 = orient2d(c(self.pts[p]), c(self.pts[s]), c(self.pts[y]));
            if o1 * o2 >= 0.0 {
                queue.push_back((x, y));
                stuck += 1;
                assert!(stuck <= 4 * queue.len() + 64, "constraint edge cannot be forced");
                continue;
            }
            stuck = 0;
            self.flip(t, i);
            if crosses(self, p, s) {
                queue.push_back((p, s));
            } else {
                made.push((p, s));
            }
        }
        // the edges made, other than a-b itself, back to Delaunay where they can be
        loop {
            let mut changed = false;
            for e in made.iter_mut() {
                let (x, y) = *e;
                if (x == a && y == b) || (x == b && y == a) {
                    continue;
                }
                let Some((t, i)) = self.find_edge(x, y) else { continue };
                if self.illegal(t, i) {
                    let p = self.tris[t].v[i];
                    let u = self.tris[t].n[i];
                    let s = self.tris[u].v[self.side_to(u, t)];
                    self.flip(t, i);
                    *e = (p, s);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Per triangle: inside the boundary, an odd number of constraint edges away from the
    /// enclosing triangle.
    pub fn inside(&self) -> Vec<bool> {
        let mut parity: Vec<Option<bool>> = vec![None; self.tris.len()];
        let mut queue = VecDeque::new();
        for (t, tri) in self.tris.iter().enumerate() {
            if tri.n.contains(&NONE) {
                parity[t] = Some(false);
                queue.push_back(t);
            }
        }
        while let Some(t) = queue.pop_front() {
            let odd = parity[t] == Some(true);
            for i in 0..3 {
                let u = self.tris[t].n[i];
                if u == NONE || parity[u].is_some() {
                    continue;
                }
                parity[u] = Some(odd != self.tris[t].c[i]);
                queue.push_back(u);
            }
        }
        parity.into_iter().map(|p| p == Some(true)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(cdt: &Cdt) {
        for (t, tri) in cdt.tris.iter().enumerate() {
            let [a, b, d] = tri.v;
            assert!(orient2d(c(cdt.pts[a]), c(cdt.pts[b]), c(cdt.pts[d])) > 0.0, "triangle {t} not counter-clockwise");
            for i in 0..3 {
                let u = tri.n[i];
                if u != NONE {
                    let j = cdt.side_to(u, t);
                    assert_eq!(tri.c[i], cdt.tris[u].c[j], "constraint flag differs across a side");
                    let (p, q) = cdt.edge(t, i);
                    assert_eq!(cdt.edge(u, j), (q, p), "neighbours do not share the side");
                    assert!(!cdt.illegal(t, i), "side {i} of {t} not Delaunay");
                }
            }
        }
    }

    fn square(cdt: &mut Cdt, lo: f64, hi: f64) -> Vec<usize> {
        let vs: Vec<usize> = [[lo, lo], [hi, lo], [hi, hi], [lo, hi]].iter().map(|&p| cdt.insert(p).unwrap()).collect();
        for i in 0..4 {
            cdt.add_constraint(vs[i], vs[(i + 1) % 4]).unwrap();
        }
        vs
    }

    #[test]
    fn square_with_a_hole() {
        let mut cdt = Cdt::new([0.0, 0.0], [10.0, 10.0]);
        square(&mut cdt, 0.0, 10.0);
        square(&mut cdt, 4.0, 6.0);
        check(&cdt);
        let inside = cdt.inside();
        let area: f64 = (0..cdt.tri_count())
            .filter(|&t| inside[t])
            .map(|t| {
                let [a, b, d] = cdt.tri(t).map(|v| cdt.pos(v));
                ((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])) / 2.0
            })
            .sum();
        assert!((area - 96.0).abs() < 1e-9, "area {area}");
    }

    #[test]
    fn same_point_same_vertex() {
        let mut cdt = Cdt::new([0.0, 0.0], [1.0, 1.0]);
        let a = cdt.insert([0.5, 0.5]).unwrap();
        assert_eq!(a, Cdt::FIRST);
        assert_eq!(cdt.insert([0.5, 0.5]).unwrap(), a);
        assert_eq!(cdt.insert([0.25, 0.5]).unwrap(), a + 1);
        assert!(cdt.insert([f64::NAN, 0.0]).is_err());
    }

    #[test]
    fn crossing_constraints_are_refused() {
        let mut cdt = Cdt::new([0.0, 0.0], [1.0, 1.0]);
        let v: Vec<usize> = [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0], [1.0, 0.0]].iter().map(|&p| cdt.insert(p).unwrap()).collect();
        cdt.add_constraint(v[0], v[1]).unwrap();
        let err = cdt.add_constraint(v[2], v[3]).unwrap_err();
        assert_eq!(err.len(), 1);
        check(&cdt);
    }

    #[test]
    fn constraint_through_a_vertex_and_points_on_constraints() {
        let mut cdt = Cdt::new([0.0, 0.0], [4.0, 4.0]);
        let a = cdt.insert([0.0, 0.0]).unwrap();
        let m = cdt.insert([2.0, 2.0]).unwrap();
        let b = cdt.insert([4.0, 4.0]).unwrap();
        cdt.insert([0.0, 4.0]).unwrap();
        cdt.insert([4.0, 0.0]).unwrap();
        cdt.add_constraint(a, b).unwrap();
        assert!(cdt.exists_constraint(a, m) || cdt.exists_constraint(m, a));
        assert!(cdt.exists_constraint(m, b) || cdt.exists_constraint(b, m));
        // a point on a constraint splits it; both halves stay constraints
        let k = cdt.insert([1.0, 1.0]).unwrap();
        assert!(cdt.exists_constraint(a, k) || cdt.exists_constraint(k, a));
        assert!(cdt.exists_constraint(k, m) || cdt.exists_constraint(m, k));
        check(&cdt);
    }

    #[test]
    fn many_points_and_a_long_constraint() {
        let mut cdt = Cdt::new([0.0, 0.0], [1.0, 1.0]);
        let mut seed = 12345u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..2000 {
            let p = [rnd(), rnd()];
            cdt.insert(p).unwrap();
        }
        let a = cdt.insert([0.0, 0.3]).unwrap();
        let b = cdt.insert([1.0, 0.7]).unwrap();
        cdt.add_constraint(a, b).unwrap();
        assert!(cdt.exists_constraint(a, b) || cdt.exists_constraint(b, a) || {
            // split at a vertex exactly on it: then a chain of constraints from a to b
            cdt.tris_around(a).iter().any(|&t| (0..3).any(|i| cdt.is_constraint(t, i)))
        });
        check(&cdt);
        // locate finds every vertex where it is
        for v in Cdt::FIRST..cdt.pts.len() {
            assert_eq!(cdt.locate(cdt.pos(v), None), Some(Loc::Vertex(v)));
        }
    }
}
