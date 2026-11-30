//! Candidate pairs (boxes that touch) and the exact intersection of each pair of triangles.

use std::cmp::Ordering;

use exact::{orient3d, Plane, Point, P3};

use crate::mesh::{cmp_lex, Face, Loc, Store};

/// What each face collects from the pairs it is in.
#[derive(Default)]
pub struct Found {
    pub pts: Vec<u32>,
    /// Segments it must be cut along, each with a plane that meets the face along that segment.
    pub segs: Vec<(u32, u32, Plane)>,
    /// Faces in the same plane whose insides overlap this one's.
    pub partners: Vec<u32>,
}

/// Pairs of faces whose bounding boxes touch. With `across`, only pairs from different parts.
pub fn candidates(vertices: &[P3], faces: &[Face], across: bool) -> Vec<(u32, u32)> {
    let boxes: Vec<(P3, P3)> = faces
        .iter()
        .map(|f| {
            let c = f.corners(vertices);
            let lo = std::array::from_fn(|k| c[0][k].min(c[1][k]).min(c[2][k]));
            let hi = std::array::from_fn(|k| c[0][k].max(c[1][k]).max(c[2][k]));
            (lo, hi)
        })
        .collect();
    // Sweep along x: sort by the low end, keep the faces whose x-range is still open.
    let mut order: Vec<u32> = (0..faces.len() as u32).collect();
    order.sort_by(|&a, &b| boxes[a as usize].0[0].total_cmp(&boxes[b as usize].0[0]));
    let mut active: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for &i in &order {
        let (lo, hi) = boxes[i as usize];
        active.retain(|&j| boxes[j as usize].1[0] >= lo[0]);
        for &j in &active {
            let (lo2, hi2) = boxes[j as usize];
            if (1..3).all(|k| lo[k] <= hi2[k] && lo2[k] <= hi[k]) {
                let (fi, fj) = (&faces[i as usize], &faces[j as usize]);
                if across && fi.part == fj.part {
                    continue;
                }
                out.push((i.min(j), i.max(j)));
            }
        }
        active.push(i);
    }
    out
}

fn sign_mul(a: Ordering, b: Ordering) -> Ordering {
    match (a, b) {
        (Ordering::Equal, _) | (_, Ordering::Equal) => Ordering::Equal,
        (x, y) if x == y => Ordering::Greater,
        _ => Ordering::Less,
    }
}

/// Intersects faces `ti` and `ui` exactly, recording points and segments in both.
pub fn intersect(vertices: &[P3], faces: &[Face], store: &mut Store, found: &mut [Found], ti: u32, ui: u32) {
    let (t, u) = (&faces[ti as usize], &faces[ui as usize]);
    let (tc, uc) = (t.corners(vertices), u.corners(vertices));
    let su = uc.map(|p| orient3d(tc[0], tc[1], tc[2], p));
    let st = tc.map(|p| orient3d(uc[0], uc[1], uc[2], p));
    let apart = |s: [Ordering; 3]| s.iter().all(|&x| x == Ordering::Greater) || s.iter().all(|&x| x == Ordering::Less);
    if apart(su) || apart(st) {
        return;
    }
    let shared = t.v.iter().filter(|v| u.v.contains(v)).count();
    if su.iter().all(|&x| x == Ordering::Equal) {
        if shared == 3 {
            found[ti as usize].partners.push(ui); // the same triangle twice
            found[ui as usize].partners.push(ti);
            return;
        }
        if separated(store, t, u) {
            // Side by side in one plane (the usual neighbours): only a corner of one resting on
            // an edge of the other matters.
            for (f, other) in [(ti, u), (ui, t)] {
                let face = &faces[f as usize];
                for &v in &other.v {
                    if let Loc::Edge(_) = face.locate(store, v) {
                        found[f as usize].pts.push(v);
                    }
                }
            }
            return;
        }
        found[ti as usize].partners.push(ui);
        found[ui as usize].partners.push(ti);
        coplanar(vertices, faces, store, found, ti, ui);
        coplanar(vertices, faces, store, found, ui, ti);
        return;
    }
    if shared == 2 {
        return; // neighbours across an edge, not in one plane: they meet only along that edge
    }

    let mut cand: Vec<u32> = Vec::new();
    for (a, sa, ac, other, oc) in [(t, st, tc, u, uc), (u, su, uc, t, tc)] {
        // edges of `a` crossing `other`'s plane, inside `other`
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if sign_mul(sa[i], sa[j]) == Ordering::Less {
                // Inside `other` (closed) exactly when the segment turns the same way (or not at
                // all) round each of its edges: decided on input points, before building anything.
                let s = [0, 1, 2].map(|e| orient3d(ac[i], ac[j], oc[e], oc[(e + 1) % 3]));
                if s.contains(&Ordering::Greater) && s.contains(&Ordering::Less) {
                    continue;
                }
                let x = store.insert(Point::segment_plane(ac[i], ac[j], &other.plane));
                store.note_on_edge(x, a.v[i], a.v[j]);
                cand.push(x);
            }
            if sa[k] == Ordering::Equal && other.locate(store, a.v[k]) != Loc::Outside {
                cand.push(a.v[k]);
            }
        }
    }
    cand.sort_by(|&x, &y| cmp_lex(store, x, y));
    cand.dedup();
    match cand.len() {
        0 => {}
        1 => {
            // A corner the two share is already a vertex of both: nothing to cut.
            for f in [ti, ui] {
                if !faces[f as usize].v.contains(&cand[0]) {
                    found[f as usize].pts.push(cand[0]);
                }
            }
        }
        _ => {
            let (a, b) = (cand[0], *cand.last().unwrap());
            for (f, other) in [(ti, ui), (ui, ti)] {
                let fd = &mut found[f as usize];
                fd.pts.extend([a, b]);
                fd.segs.push((a, b, faces[other as usize].plane.clone()));
            }
        }
    }
}

/// Two triangles in one plane whose insides do not overlap: some edge of either has the whole
/// other triangle on its outer side (touching allowed). Input points only, so it is cheap.
fn separated(store: &Store, t: &Face, u: &Face) -> bool {
    let turn = |f: &Face| t.orient(store, f.v[0], f.v[1], f.v[2]);
    for (a, b) in [(t, u), (u, t)] {
        let inward = turn(a);
        for e in 0..3 {
            let (p, q) = (a.v[e], a.v[(e + 1) % 3]);
            if b.v.iter().all(|&x| {
                let o = t.orient(store, p, q, x);
                o == Ordering::Equal || o == inward.reverse()
            }) {
                return true;
            }
        }
    }
    false
}

/// `u` lies in `t`'s plane: cut `t` along the parts of `u`'s edges inside it.
fn coplanar(vertices: &[P3], faces: &[Face], store: &mut Store, found: &mut [Found], ti: u32, ui: u32) {
    let (t, u) = (&faces[ti as usize], &faces[ui as usize]);
    let tc = t.corners(vertices);
    let fd = &mut found[ti as usize];
    for k in 0..3 {
        let (r, s) = (u.v[k], u.v[(k + 1) % 3]);
        let (rp, sp) = (vertices[r as usize], vertices[s as usize]);
        let mut on: Vec<u32> = [r, s].into_iter().filter(|&p| t.locate(store, p) != Loc::Outside).collect();
        let along = Plane::along(rp, sp, &t.plane.n);
        for e in 0..3 {
            let (p, q) = (t.v[e], t.v[(e + 1) % 3]);
            let (orp, osp) = (t.orient(store, p, q, r), t.orient(store, p, q, s));
            let (opr, oqr) = (t.orient(store, r, s, p), t.orient(store, r, s, q));
            if sign_mul(orp, osp) == Ordering::Less && sign_mul(opr, oqr) == Ordering::Less {
                let x = store.insert(Point::segment_plane(rp, sp, &Plane::along(tc[e], tc[(e + 1) % 3], &t.plane.n)));
                store.note_on_edge(x, r, s);
                store.note_on_edge(x, p, q);
                on.push(x);
            }
            // a corner of t lying on u's edge
            if opr == Ordering::Equal
                && cmp_lex(store, p, r) != cmp_lex(store, p, s)
                && cmp_lex(store, p, r) != Ordering::Equal
                && cmp_lex(store, p, s) != Ordering::Equal
            {
                on.push(p);
            }
        }
        on.sort_by(|&x, &y| cmp_lex(store, x, y));
        on.dedup();
        fd.pts.extend(on.iter().copied());
        for w in on.windows(2) {
            if !t.along_boundary(store, w[0], w[1]) {
                fd.segs.push((w[0], w[1], along.clone()));
            }
        }
    }
}
