//! Cuts one face into triangles: its corners, the points on its edges, the points inside it, and
//! the segments it must be cut along, all decided with exact predicates in the face's projection.

use std::cmp::Ordering;
use fixedhash::HashMap;

use exact::{Plane, Point};

use crate::mesh::{cmp_lex, Face, Loc, Store};


const L: Ordering = Ordering::Less;
const E: Ordering = Ordering::Equal;

struct Mesh2<'a> {
    face: &'a Face,
    tris: Vec<Option<[u32; 3]>>,
    edges: HashMap<(u32, u32), usize>, // directed edge -> triangle on its left
}

impl<'a> Mesh2<'a> {
    fn add(&mut self, t: [u32; 3]) {
        let i = self.tris.len();
        for k in 0..3 {
            self.edges.insert((t[k], t[(k + 1) % 3]), i);
        }
        self.tris.push(Some(t));
    }

    fn remove(&mut self, i: usize) -> [u32; 3] {
        let t = self.tris[i].take().expect("alive");
        for k in 0..3 {
            self.edges.remove(&(t[k], t[(k + 1) % 3]));
        }
        t
    }

    fn o(&self, store: &Store, a: u32, b: u32, c: u32) -> Ordering {
        self.face.orient(store, a, b, c)
    }

    fn insert_point(&mut self, store: &Store, p: u32) -> Result<(), String> {
        for i in 0..self.tris.len() {
            let Some(t) = self.tris[i] else { continue };
            let o = [self.o(store, t[0], t[1], p), self.o(store, t[1], t[2], p), self.o(store, t[2], t[0], p)];
            if o.contains(&L) {
                continue;
            }
            let zeros: Vec<usize> = (0..3).filter(|&k| o[k] == E).collect();
            match zeros.as_slice() {
                [] => {
                    self.remove(i);
                    for k in 0..3 {
                        self.add([t[k], t[(k + 1) % 3], p]);
                    }
                }
                [k] => {
                    let (a, b) = (t[*k], t[(*k + 1) % 3]);
                    let c = t[(*k + 2) % 3];
                    self.remove(i);
                    self.add([a, p, c]);
                    self.add([p, b, c]);
                    if let Some(&j) = self.edges.get(&(b, a)) {
                        let u = self.remove(j);
                        let d = *u.iter().find(|&&x| x != a && x != b).unwrap();
                        self.add([b, p, d]);
                        self.add([p, a, d]);
                    }
                }
                _ => {} // already a vertex
            }
            return Ok(());
        }
        Err(format!("point {p} is outside face {}", self.face.source))
    }

    /// Does the open segment p-q pass through edge a-b (at a point inside both)?
    fn crosses(&self, store: &Store, p: u32, q: u32, a: u32, b: u32) -> bool {
        if a == p || a == q || b == p || b == q {
            return false;
        }
        let (oa, ob) = (self.o(store, p, q, a), self.o(store, p, q, b));
        let (op, oq) = (self.o(store, a, b, p), self.o(store, a, b, q));
        oa != E && ob != E && oa != ob && op != E && oq != E && op != oq
    }

    /// Make p-q an edge by flipping the edges it crosses (Sloan's method): an edge whose two
    /// triangles make a convex quadrilateral is swapped for the quadrilateral's other diagonal,
    /// one that does not is tried again after the others. Points never move or go, so the
    /// triangulation stays valid throughout, however thin its triangles.
    fn insert_segment(&mut self, store: &Store, p: u32, q: u32) -> Result<(), String> {
        if self.has_edge(p, q) {
            return Ok(());
        }
        let face = self.face.source;
        let mut queue: std::collections::VecDeque<(u32, u32)> = std::collections::VecDeque::new();
        for t in self.tris.iter().flatten() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if a < b && self.crosses(store, p, q, a, b) {
                    queue.push_back((a, b));
                }
            }
        }
        if queue.is_empty() {
            return Err(format!("segment {p}-{q} crosses nothing in face {face} but is not an edge"));
        }
        let mut stalled = 0;
        while let Some((a, b)) = queue.pop_front() {
            let (Some(&i), Some(&j)) = (self.edges.get(&(a, b)), self.edges.get(&(b, a))) else {
                continue; // no longer an edge (flipped away already)
            };
            let t1 = self.tris[i].unwrap();
            let t2 = self.tris[j].unwrap();
            let c = *t1.iter().find(|&&x| x != a && x != b).unwrap(); // left of a -> b
            let d = *t2.iter().find(|&&x| x != a && x != b).unwrap(); // right of a -> b
            // convex: the other diagonal c-d crosses a-b at a point inside both
            let convex = self.o(store, c, d, a) != E
                && self.o(store, c, d, b) != E
                && self.o(store, c, d, a) != self.o(store, c, d, b);
            if !convex {
                queue.push_back((a, b));
                stalled += 1;
                if stalled > queue.len() + 1 {
                    return Err(format!("segment {p}-{q} in face {face}: no edge in its way can be flipped"));
                }
                continue;
            }
            stalled = 0;
            self.remove(i);
            self.remove(j);
            self.add([a, d, c]);
            self.add([d, b, c]);
            if self.crosses(store, p, q, c, d) {
                queue.push_back((c.min(d), c.max(d)));
            }
        }
        if !self.has_edge(p, q) {
            return Err(format!("segment {p}-{q} in face {face} is still not an edge"));
        }
        Ok(())
    }

    fn has_edge(&self, a: u32, b: u32) -> bool {
        self.edges.contains_key(&(a, b)) || self.edges.contains_key(&(b, a))
    }

}

/// The triangles `face` is cut into, in its own orientation. `pts` must all lie in the face
/// (closed); `segs` are segments in it with planes cutting the face along them.
pub fn cut(store: &mut Store, face: &Face, pts: &[u32], segs: &[(u32, u32, Plane)]) -> Result<Vec<[u32; 3]>, String> {
    let mut points: Vec<u32> = pts.iter().copied().filter(|p| !face.v.contains(p)).collect();
    points.sort_unstable();
    points.dedup();
    points.retain(|&p| face.locate(store, p) != Loc::Outside);

    // Segments not on the face's own boundary.
    let mut cons: Vec<(u32, u32, &Plane)> = Vec::new();
    for (a, b, plane) in segs {
        if a == b {
            continue;
        }
        if !face.along_boundary(store, *a, *b) {
            cons.push((*a, *b, plane));
        }
    }

    // Where two segments cross, the point where the three planes meet.
    for i in 0..cons.len() {
        for j in i + 1..cons.len() {
            let ((a1, b1, s1), (a2, b2, s2)) = (cons[i], cons[j]);
            if a1 == a2 || a1 == b2 || b1 == a2 || b1 == b2 {
                continue;
            }
            let (o1, o2) = (face.orient(store, a1, b1, a2), face.orient(store, a1, b1, b2));
            let (o3, o4) = (face.orient(store, a2, b2, a1), face.orient(store, a2, b2, b1));
            if o1 != E && o2 != E && o1 != o2 && o3 != E && o4 != E && o3 != o4 {
                let x = Point::three_planes(&face.plane, s1, s2)
                    .ok_or_else(|| format!("crossing segments in face {} have parallel planes", face.source))?;
                points.push(store.insert(x));
            }
        }
    }
    points.sort_unstable();
    points.dedup();

    // Each segment split at every point on it.
    let mut all: Vec<u32> = face.v.to_vec();
    all.extend(&points);
    let mut pieces: Vec<(u32, u32)> = Vec::new();
    for &(a, b, _) in &cons {
        let (ba, bb) = (store.pts[a as usize].bounds(), store.pts[b as usize].bounds());
        let near = |x: u32| match (ba, bb, store.pts[x as usize].bounds()) {
            (Some(pa), Some(pb), Some(px)) => (0..3).all(|k| {
                px[k].hi >= pa[k].lo.min(pb[k].lo) && px[k].lo <= pa[k].hi.max(pb[k].hi)
            }),
            _ => true,
        };
        let mut chain: Vec<u32> = all
            .iter()
            .copied()
            .filter(|&x| {
                x != a && x != b && near(x) && face.orient(store, a, b, x) == E && {
                    let (ca, cb) = (cmp_lex(store, x, a), cmp_lex(store, x, b));
                    ca != cb
                }
            })
            .collect();
        chain.push(a);
        chain.push(b);
        chain.sort_by(|&x, &y| cmp_lex(store, x, y));
        for w in chain.windows(2) {
            pieces.push((w[0].min(w[1]), w[0].max(w[1])));
        }
    }
    pieces.sort_unstable();
    pieces.dedup();

    let mut m = Mesh2 { face, tris: Vec::new(), edges: HashMap::default() };
    m.add(face.v);
    for &p in &points {
        m.insert_point(store, p)?;
    }

    // Putting a vertex back after a cavity can take away an earlier segment's edge, so go round
    // until every segment is an edge (each pass can only lose edges near a re-inserted vertex).
    for _ in 0..8 {
        let missing: Vec<(u32, u32)> = pieces.iter().copied().filter(|&(a, b)| !m.has_edge(a, b)).collect();
        if missing.is_empty() {
            return Ok(m.tris.into_iter().flatten().collect());
        }
        for (a, b) in missing {
            if !m.has_edge(a, b) {
                m.insert_segment(store, a, b)?;
            }
        }
    }
    Err(format!("face {}: the cut segments could not all be made edges", face.source))
}
