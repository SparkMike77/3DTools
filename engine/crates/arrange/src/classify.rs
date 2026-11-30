//! Which pieces of the cut surface bound the result. Pieces are grouped into patches (connected
//! where exactly two pieces meet at an edge, so the space on either side is the same all along);
//! one exact ray per patch gives the winding number of every operand on each side.

use std::cmp::Ordering;
use fixedhash::HashMap;

use exact::{orient2d, Point, P3};

use crate::mesh::{Face, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    Intersect,
    /// The first operand (label 0) minus the second (label 1).
    Subtract,
    /// One mesh (all labels alike) made into the solid its winding number describes: crossings
    /// and overlaps of its own shells resolved.
    Resolve,
}

impl Op {
    fn inside(self, w: [i64; 2]) -> bool {
        match self {
            Op::Union => w[0] > 0 || w[1] > 0,
            Op::Intersect => w[0] > 0 && w[1] > 0,
            Op::Subtract => w[0] > 0 && w[1] <= 0,
            Op::Resolve => w[0] + w[1] > 0,
        }
    }
}

pub struct Piece {
    pub v: [u32; 3],
    pub face: u32,
}

/// Same three points, either way round: one place on the surface.
fn group_key(v: [u32; 3]) -> [u32; 3] {
    let mut k = v;
    k.sort_unstable();
    k
}

struct Dsu {
    parent: Vec<usize>,
    flip: Vec<bool>, // relative to parent
}

impl Dsu {
    fn find(&mut self, x: usize) -> (usize, bool) {
        if self.parent[x] == x {
            return (x, false);
        }
        let (root, f) = self.find(self.parent[x]);
        self.parent[x] = root;
        self.flip[x] ^= f;
        (root, self.flip[x])
    }

    fn union(&mut self, a: usize, b: usize, flipped: bool) {
        let (ra, fa) = self.find(a);
        let (rb, fb) = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
            self.flip[rb] = fa ^ fb ^ flipped;
        }
    }
}

pub fn select(
    vertices: &[P3],
    faces: &[Face],
    store: &Store,
    pieces: &[Piece],
    partners: &[Vec<u32>],
    op: Op,
) -> (Vec<[u32; 3]>, usize) {
    // Groups: pieces covering the same triangle (coplanar overlaps), the first as reference.
    let mut index: HashMap<[u32; 3], usize> = HashMap::default();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        let g = *index.entry(group_key(p.v)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    let reference = |g: usize| pieces[groups[g][0]].v;

    // Patches across edges shared by exactly two groups.
    let mut by_edge: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::default();
    for g in 0..groups.len() {
        let v = reference(g);
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push((g, a < b));
        }
    }
    let mut dsu = Dsu { parent: (0..groups.len()).collect(), flip: vec![false; groups.len()] };
    for users in by_edge.values() {
        if let [(g1, d1), (g2, d2)] = users.as_slice() {
            // Opposite directions along the edge: the two face the same way.
            dsu.union(*g1, *g2, d1 == d2);
        }
    }

    // One ray per patch, from its root group's reference piece, toward that piece's front.
    let mut front_of_root: HashMap<usize, ([i64; 2], [i64; 2])> = HashMap::default();
    let mut out = Vec::new();
    for g in 0..groups.len() {
        let (root, flipped) = dsu.find(g);
        let (rf, rb) = *front_of_root.entry(root).or_insert_with(|| sides(vertices, faces, store, pieces, &groups[root]));
        let (front, back) = if flipped { (rb, rf) } else { (rf, rb) };
        let (fi, bi) = (op.inside(front), op.inside(back));
        if fi != bi && preferred(vertices, faces, store, &pieces[groups[g][0]], partners) {
            let v = reference(g);
            out.push(if bi { v } else { [v[0], v[2], v[1]] });
        }
    }
    (out, front_of_root.len())
}

/// Winding numbers per label in front of and behind a group's reference piece.
fn sides(vertices: &[P3], faces: &[Face], store: &Store, pieces: &[Piece], group: &[usize]) -> ([i64; 2], [i64; 2]) {
    // Every face through the piece's centre (its own, identical pieces of others, and faces in
    // the same plane covering it however they were cut) counts toward the step from front to back.
    let r = &pieces[group[0]];
    let rf = &faces[r.face as usize];
    let pts = &store.pts;
    let p = Point::centroid(&pts[r.v[0] as usize], &pts[r.v[1] as usize], &pts[r.v[2] as usize]);
    let k = rf.axis;
    let dir = rf.sigma; // the ray goes along +k when the normal does: toward the front
    let pa = p.to_f64();
    let ref_dir = rf.plane.n[k].sign();
    let mut cover = [0i64; 2];

    let mut front = [0i64; 2];
    for f in faces {
        let c = f.corners(vertices);
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        // quick rejections in floats, with a margin far above any rounding of p
        let lo = |d: usize| c[0][d].min(c[1][d]).min(c[2][d]);
        let hi = |d: usize| c[0][d].max(c[1][d]).max(c[2][d]);
        let m = |d: usize| 1e-9 * (pa[d].abs() + 1.0);
        if pa[i] < lo(i) - m(i) || pa[i] > hi(i) + m(i) || pa[j] < lo(j) - m(j) || pa[j] > hi(j) + m(j) {
            continue;
        }
        if dir == Ordering::Greater && hi(k) < pa[k] - m(k) || dir == Ordering::Less && lo(k) > pa[k] + m(k) {
            continue;
        }
        let nk = f.plane.n[k].sign();
        if nk == Ordering::Equal {
            continue; // parallel to the ray
        }
        if !inside_perturbed(f, store, &p, k, c) {
            continue;
        }
        let side = f.plane.side(&p);
        if side == Ordering::Equal {
            // through p itself (the piece's own face, and any other in that plane covering it):
            // crossing it from front to back adds its orientation relative to the piece's
            cover[f.label as usize] += if nk == ref_dir { 1 } else { -1 };
            continue;
        }
        // The plane is ahead along the ray when moving along it brings the side value to zero.
        let toward = if dir == Ordering::Greater { nk } else { nk.reverse() };
        if side == toward {
            continue; // already past p's side: behind
        }
        // Leaving through the face's front counts +1.
        front[f.label as usize] += if toward == Ordering::Greater { 1 } else { -1 };
    }
    let back = [front[0] + cover[0], front[1] + cover[1]];
    (front, back)
}

/// Where faces in one plane overlap, each was cut on its own, so each has pieces there: only one
/// face may give the surface. The first operand's, then the lowest numbered, of those covering
/// the piece's centre.
fn preferred(vertices: &[P3], faces: &[Face], store: &Store, piece: &Piece, partners: &[Vec<u32>]) -> bool {
    let mine = &partners[piece.face as usize];
    if mine.is_empty() {
        return true;
    }
    let pts = &store.pts;
    let p = Point::centroid(&pts[piece.v[0] as usize], &pts[piece.v[1] as usize], &pts[piece.v[2] as usize]);
    let f = &faces[piece.face as usize];
    let rank = |i: u32| (faces[i as usize].label, i);
    !mine.iter().any(|&u| {
        rank(u) < rank(piece.face) && {
            let g = &faces[u as usize];
            g.plane.side(&p) == Ordering::Equal && inside_perturbed(g, store, &p, f.axis, g.corners(vertices))
        }
    })
}

/// Whether the ray's start, nudged by (e, e^2) in the projection (simulation of simplicity),
/// lies inside face `f` projected along `k`. The nudge settles every touch of an edge or corner
/// the same way for all faces sharing it, so each crossing is counted once.
fn inside_perturbed(f: &Face, store: &Store, p: &Point, k: usize, c: [P3; 3]) -> bool {
    let pts = &store.pts;
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let turn = orient2d(&pts[f.v[0] as usize], &pts[f.v[1] as usize], &pts[f.v[2] as usize], k);
    if turn == Ordering::Equal {
        return false;
    }
    (0..3).all(|e| {
        let (a, b) = (f.v[e], f.v[(e + 1) % 3]);
        let mut s = orient2d(&pts[a as usize], &pts[b as usize], p, k);
        if s == Ordering::Equal {
            let (ca, cb) = (c[e], c[(e + 1) % 3]);
            // d/de of orient2d(a, b, p + (e, e^2)) = -(b_j - a_j), then e^2: (b_i - a_i)
            s = if cb[j] != ca[j] { ca[j].partial_cmp(&cb[j]).unwrap() } else { cb[i].partial_cmp(&ca[i]).unwrap() };
        }
        s == turn
    })
}
