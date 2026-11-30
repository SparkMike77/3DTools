//! Pairs of triangles that meet where they should not, found exactly.
//!
//! Neighbours may meet along the edge or at the corner they share and nowhere else; any other two
//! may not meet at all. Meeting is told apart into crossing (passing through each other: the
//! surface is not a solid's boundary there) and touching (meeting only at edges or corners, or
//! resting against each other's surface: non-manifold, but enclosing space correctly).

use std::cmp::Ordering;
use std::cmp::Ordering::{Equal as E, Greater as G, Less as L};

use exact::{orient3d, P3};

type C2 = robust::Coord<f64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    Cross,
    Touch,
}

/// The pairs of faces that meet where they should not, among the faces reaching into `region`
/// (all faces without one).
pub fn pairs(v: &[P3], f: &[[u32; 3]], region: Option<(P3, P3)>) -> Vec<(usize, usize, Contact)> {
    let boxes: Vec<(P3, P3)> = f
        .iter()
        .map(|t| {
            let c = t.map(|k| v[k as usize]);
            (std::array::from_fn(|k| c[0][k].min(c[1][k]).min(c[2][k])), std::array::from_fn(|k| c[0][k].max(c[1][k]).max(c[2][k])))
        })
        .collect();
    let mut order: Vec<usize> = (0..f.len())
        .filter(|&i| !flat(f[i].map(|k| v[k as usize])))
        .filter(|&i| region.is_none_or(|(lo, hi)| (0..3).all(|k| boxes[i].1[k] >= lo[k] && boxes[i].0[k] <= hi[k])))
        .collect();
    order.sort_by(|&a, &b| boxes[a].0[0].total_cmp(&boxes[b].0[0]));
    let mut active: Vec<usize> = Vec::new();
    let mut n = Vec::new();
    for &i in &order {
        let (lo, hi) = boxes[i];
        active.retain(|&j| boxes[j].1[0] >= lo[0]);
        for &j in &active {
            let (lo2, hi2) = boxes[j];
            if (1..3).all(|k| lo[k] <= hi2[k] && lo2[k] <= hi[k]) {
                if let Some(c) = contact(v, f[i], f[j]) {
                    n.push((i.min(j), i.max(j), c));
                }
            }
        }
        active.push(i);
    }
    n
}

/// A triangle whose corners lie on one line: it bounds nothing, and every point would count as
/// "in its plane", so it is left out. Also one thinner than float rounding can tell from that
/// (height under 1e-12 of its longest edge): three points that were on a line before their
/// coordinates were rounded, as a plane cut's cap can have.
fn flat(t: [P3; 3]) -> bool {
    if (0..3).all(|ax| o2(ax, t[0], t[1], t[2]) == E) {
        return true;
    }
    let e = |i: usize, j: usize| [t[j][0] - t[i][0], t[j][1] - t[i][1], t[j][2] - t[i][2]];
    let len = |v: P3| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let (u, v) = (e(0, 1), e(0, 2));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let longest = len(u).max(len(v)).max(len(e(1, 2)));
    len(n) <= 1e-12 * longest * longest
}

/// How two triangles meet beyond what they share, if they do.
pub fn contact(v: &[P3], ti: [u32; 3], ui: [u32; 3]) -> Option<Contact> {
    if !improper(v, ti, ui) {
        return None;
    }
    let t = ti.map(|k| v[k as usize]);
    let u = ui.map(|k| v[k as usize]);
    let su = u.map(|p| orient3d(t[0], t[1], t[2], p));
    let st = t.map(|p| orient3d(u[0], u[1], u[2], p));
    if su.iter().all(|&x| x == E) {
        // In one plane, insides overlapping: facing opposite ways it is two solids pressed
        // together (touching); facing the same way the surface is there twice (crossing).
        let ax = axis(t);
        let same_way = o2(ax, t[0], t[1], t[2]) == o2(ax, u[0], u[1], u[2]);
        return Some(if !apart_2d(t, u) && same_way { Contact::Cross } else { Contact::Touch });
    }
    // Each passing through the other's plane: they cut through each other. One resting against
    // the other's plane from one side: touching. So is passing through by less than float
    // rounding of the corners can account for (points built on a plane and then rounded).
    let straddles = |s: [Ordering; 3]| s.contains(&G) && s.contains(&L);
    if !(straddles(su) && straddles(st)) {
        return Some(Contact::Touch);
    }
    let size = t.iter().chain(u.iter()).flat_map(|a| t.iter().chain(u.iter()).map(move |b| dist(*a, *b))).fold(0.0, f64::max);
    let depth = penetration(t, u).min(penetration(u, t));
    Some(if depth <= 1e-12 * size { Contact::Touch } else { Contact::Cross })
}

fn dist(a: P3, b: P3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// How far `t` reaches through `u`'s plane on its shallower side (in floats; only used to tell a
/// rounding-sized crossing from a real one).
fn penetration(t: [P3; 3], u: [P3; 3]) -> f64 {
    let (a, b) = (sub(u[1], u[0]), sub(u[2], u[0]));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let len = dot(n, n).sqrt();
    if len == 0.0 {
        return 0.0;
    }
    let d = t.map(|p| dot(sub(p, u[0]), n) / len);
    let above = d.iter().copied().fold(0.0, f64::max);
    let below = -d.iter().copied().fold(0.0, f64::min);
    above.min(below)
}

/// In one plane: whether some edge of either has the whole other triangle on its outer side or
/// on its line, so their insides do not overlap.
fn apart_2d(t: [P3; 3], u: [P3; 3]) -> bool {
    let ax = axis(t);
    [(t, u), (u, t)].iter().any(|&(a, b)| {
        let turn = o2(ax, a[0], a[1], a[2]);
        (0..3).any(|e| b.iter().all(|&x| o2(ax, a[e], a[(e + 1) % 3], x) != turn))
    })
}

/// Whether two triangles meet anywhere but what they share.
pub fn improper(v: &[P3], ti: [u32; 3], ui: [u32; 3]) -> bool {
    let t = ti.map(|k| v[k as usize]);
    let u = ui.map(|k| v[k as usize]);
    let shared: Vec<(usize, usize)> =
        (0..3).flat_map(|i| (0..3).filter(move |&j| ti[i] == ui[j]).map(move |j| (i, j))).collect();
    match shared.len() {
        0 => meet(t, u),
        1 => {
            let (i, j) = shared[0];
            beyond_corner(t, i, u, j) || beyond_corner(u, j, t, i)
        }
        2 => {
            // Sharing an edge: wrong only when folded flat onto each other.
            let c = t[(0..3).find(|&k| !shared.iter().any(|s| s.0 == k)).unwrap()];
            let d = u[(0..3).find(|&k| !shared.iter().any(|s| s.1 == k)).unwrap()];
            let (a, b) = (t[shared[0].0], t[shared[1].0]);
            if orient3d(a, b, c, d) != E {
                return false;
            }
            let ax = axis(t);
            o2(ax, a, b, c) == o2(ax, a, b, d)
        }
        _ => false, // the same triangle: counted as a duplicate
    }
}

/// An axis to project a triangle's plane along (any along which it does not collapse).
fn axis(t: [P3; 3]) -> usize {
    (0..3)
        .max_by_key(|&k| {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let n = (t[1][i] - t[0][i]) * (t[2][j] - t[0][j]) - (t[1][j] - t[0][j]) * (t[2][i] - t[0][i]);
            ordered(n.abs())
        })
        .unwrap()
}

fn ordered(x: f64) -> u64 {
    x.to_bits()
}

fn c2(axis: usize, p: P3) -> C2 {
    C2 { x: p[(axis + 1) % 3], y: p[(axis + 2) % 3] }
}

fn o2(axis: usize, a: P3, b: P3, c: P3) -> Ordering {
    robust::orient2d(c2(axis, a), c2(axis, b), c2(axis, c)).partial_cmp(&0.0).unwrap()
}

/// Whether two triangles with no corner in common meet at all (closed).
fn meet(t: [P3; 3], u: [P3; 3]) -> bool {
    let su = u.map(|p| orient3d(t[0], t[1], t[2], p));
    let st = t.map(|p| orient3d(u[0], u[1], u[2], p));
    let apart = |s: [Ordering; 3]| s.iter().all(|&x| x == G) || s.iter().all(|&x| x == L);
    if apart(su) || apart(st) {
        return false;
    }
    if su.iter().all(|&x| x == E) {
        let ax = axis(t);
        return (0..3).any(|k| seg_tri_2d(ax, u[k], u[(k + 1) % 3], t)) || (0..3).any(|k| seg_tri_2d(ax, t[k], t[(k + 1) % 3], u));
    }
    (0..3).any(|k| seg_tri(t[k], t[(k + 1) % 3], u)) || (0..3).any(|k| seg_tri(u[k], u[(k + 1) % 3], t))
}

/// Whether triangle `t` reaches into `u` anywhere but their shared corner (t's corner `i` is
/// u's corner `j`).
fn beyond_corner(t: [P3; 3], i: usize, u: [P3; 3], j: usize) -> bool {
    let c = t[i];
    // the edge of t opposite the shared corner may not touch u at all
    if seg_tri(t[(i + 1) % 3], t[(i + 2) % 3], u) {
        return true;
    }
    // an edge from the shared corner meets u elsewhere only if it lies in u's plane, pointing
    // into u's angle at that corner (an edge of u included)
    let (b, d) = (u[(j + 1) % 3], u[(j + 2) % 3]);
    let ax = axis(u);
    let turn = o2(ax, c, b, d);
    [t[(i + 1) % 3], t[(i + 2) % 3]].iter().any(|&w| {
        orient3d(u[0], u[1], u[2], w) == E && {
            let (s1, s2) = (o2(ax, c, b, w), o2(ax, c, w, d));
            (s1 == turn || s1 == E) && (s2 == turn || s2 == E) && !(s1 == E && s2 == E) && {
                // on the line of c-b or c-d: the same way as that edge, not backwards
                if s1 == E { dot(sub(w, c), sub(b, c)) > 0.0 } else if s2 == E { dot(sub(w, c), sub(d, c)) > 0.0 } else { true }
            }
        }
    })
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether segment p-q meets triangle t (closed).
fn seg_tri(p: P3, q: P3, t: [P3; 3]) -> bool {
    let (sp, sq) = (orient3d(t[0], t[1], t[2], p), orient3d(t[0], t[1], t[2], q));
    if sp == sq && sp != E {
        return false;
    }
    if sp == E && sq == E {
        return seg_tri_2d(axis(t), p, q, t);
    }
    // the line p-q crosses t's plane inside the segment: inside t when it turns the same way (or
    // not at all) round each of t's edges
    let s = [0, 1, 2].map(|k| orient3d(p, q, t[k], t[(k + 1) % 3]));
    !(s.contains(&G) && s.contains(&L))
}

/// In the plane: whether segment p-q meets triangle t (closed).
fn seg_tri_2d(ax: usize, p: P3, q: P3, t: [P3; 3]) -> bool {
    let turn = o2(ax, t[0], t[1], t[2]);
    let inside = |x: P3| (0..3).all(|k| {
        let s = o2(ax, t[k], t[(k + 1) % 3], x);
        s == turn || s == E
    });
    if inside(p) || inside(q) {
        return true;
    }
    (0..3).any(|k| seg_seg_2d(ax, p, q, t[k], t[(k + 1) % 3]))
}

/// In the plane: whether segments a-b and c-d meet (closed).
fn seg_seg_2d(ax: usize, a: P3, b: P3, c: P3, d: P3) -> bool {
    let (d1, d2) = (o2(ax, a, b, c), o2(ax, a, b, d));
    let (d3, d4) = (o2(ax, c, d, a), o2(ax, c, d, b));
    if d1 != E && d1 == d2 || d3 != E && d3 == d4 {
        return false;
    }
    if d1 == E && d2 == E {
        // collinear: overlapping ranges along the line
        let (pa, pb, pc, pd) = (c2(ax, a), c2(ax, b), c2(ax, c), c2(ax, d));
        let key = |p: C2| (p.x, p.y);
        let (lo1, hi1) = if key(pa) <= key(pb) { (key(pa), key(pb)) } else { (key(pb), key(pa)) };
        let (lo2, hi2) = if key(pc) <= key(pd) { (key(pc), key(pd)) } else { (key(pd), key(pc)) };
        return lo1 <= hi2 && lo2 <= hi1;
    }
    true
}
