//! Exact mesh diagnosis: whether a triangle mesh is a valid solid, and if not, what is wrong.
//!
//! The same report as the Python `diagnose`, but every geometric question (do these triangles
//! cross, is this point inside that shell) is answered exactly on the coordinates as given: a
//! result two triangles apart by 1e-10 mm is valid, and one crossing by 1e-10 mm is not.

pub mod tritri;

use std::cmp::Ordering;
use fixedhash::HashMap;

use exact::{orient3d, P3};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnosis {
    pub vertices: usize,
    pub triangles: usize,
    pub degenerate: usize,
    pub duplicate: usize,
    pub open_edges: usize,
    pub nonmanifold_edges: usize,
    pub nonmanifold_vertices: usize,
    /// Neighbouring faces whose winding disagrees.
    pub flipped_edges: usize,
    pub shells: usize,
    pub open_shells: usize,
    /// Closed shells facing inward that are not cavities.
    pub inverted_shells: usize,
    /// Pairs of triangles passing through each other.
    pub self_intersections: usize,
    /// Pairs of triangles touching where they should not (at an edge or corner, or resting
    /// against each other) without passing through: reported, but the solid is still valid.
    pub touching: usize,
}

impl Diagnosis {
    pub fn valid(&self) -> bool {
        self.degenerate + self.duplicate + self.open_edges + self.nonmanifold_edges + self.nonmanifold_vertices
            + self.flipped_edges + self.open_shells + self.inverted_shells + self.self_intersections
            == 0
    }
}

/// |volume| / area^1.5 below this is a zero-thickness shell (as in the Python repair).
const DEBRIS_RATIO: f64 = 1e-6;

struct Dsu(Vec<usize>);

impl Dsu {
    fn new(n: usize) -> Dsu {
        Dsu((0..n).collect())
    }
    fn find(&mut self, x: usize) -> usize {
        let mut r = x;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut y = x;
        while self.0[y] != r {
            let n = self.0[y];
            self.0[y] = r;
            y = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0[rb] = ra;
        }
    }
}

/// Diagnoses `triangles` over `vertices`. With `region` (lo, hi), self-intersections are only
/// looked for among triangles reaching into that box.
pub fn diagnose(vertices: &[P3], triangles: &[[u32; 3]], region: Option<(P3, P3)>) -> Diagnosis {
    let mut d = Diagnosis { vertices: vertices.len(), triangles: triangles.len(), ..Default::default() };
    let f: Vec<[u32; 3]> = triangles.iter().copied().filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    d.degenerate = triangles.len() - f.len();
    if f.is_empty() {
        return d;
    }
    let mut keys: Vec<[u32; 3]> = f.iter().map(|t| { let mut k = *t; k.sort_unstable(); k }).collect();
    keys.sort_unstable();
    keys.dedup();
    d.duplicate = f.len() - keys.len();

    // Edges: who uses each, and which way round.
    let mut edges: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::default();
    for (i, t) in f.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push((i, a < b));
        }
    }
    let mut shells = Dsu::new(f.len());
    let mut corners = Dsu::new(f.len() * 3); // corner k of face i is 3i + k
    let corner = |i: usize, v: u32| 3 * i + f[i].iter().position(|&x| x == v).unwrap();
    let mut open_face = vec![false; f.len()];
    for (&(a, b), users) in &edges {
        match users.len() {
            1 => {
                d.open_edges += 1;
                open_face[users[0].0] = true;
            }
            2 => {
                let ((i, di), (j, dj)) = (users[0], users[1]);
                if di == dj {
                    d.flipped_edges += 1;
                }
                shells.union(i, j);
                corners.union(corner(i, a), corner(j, a));
                corners.union(corner(i, b), corner(j, b));
            }
            _ => {
                d.nonmanifold_edges += 1;
                for &(i, _) in users {
                    open_face[i] = true;
                }
            }
        }
    }
    // A vertex whose corners form more than one fan is shared by surfaces that only touch there.
    let mut fans: HashMap<u32, Vec<usize>> = HashMap::default();
    for i in 0..f.len() {
        for k in 0..3 {
            let root = corners.find(3 * i + k);
            let list = fans.entry(f[i][k]).or_default();
            if !list.contains(&root) {
                list.push(root);
            }
        }
    }
    d.nonmanifold_vertices = fans.values().filter(|l| l.len() > 1).count();

    // Shells.
    let mut shell_of = vec![0usize; f.len()];
    let mut ids: HashMap<usize, usize> = HashMap::default();
    for i in 0..f.len() {
        let r = shells.find(i);
        let n = ids.len();
        shell_of[i] = *ids.entry(r).or_insert(n);
    }
    let ns = ids.len();
    d.shells = ns;
    let mut closed = vec![true; ns];
    let mut volume = vec![0.0f64; ns];
    let mut area = vec![0.0f64; ns];
    let mut lo = vec![[f64::INFINITY; 3]; ns];
    let mut hi = vec![[f64::NEG_INFINITY; 3]; ns];
    let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); ns];
    for (i, t) in f.iter().enumerate() {
        let s = shell_of[i];
        faces_of[s].push(i);
        if open_face[i] {
            closed[s] = false;
        }
        let [a, b, c] = t.map(|k| vertices[k as usize]);
        volume[s] += det3(a, b, c) / 6.0;
        let n = cross(sub(b, a), sub(c, a));
        area[s] += 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        for p in [a, b, c] {
            for k in 0..3 {
                lo[s][k] = lo[s][k].min(p[k]);
                hi[s][k] = hi[s][k].max(p[k]);
            }
        }
    }
    let mut consistent = vec![true; ns];
    for users in edges.values() {
        if users.len() == 2 && users[0].1 == users[1].1 {
            consistent[shell_of[users[0].0]] = false;
        }
    }
    d.open_shells = closed.iter().filter(|&&c| !c).count();
    let debris: Vec<bool> = (0..ns).map(|s| closed[s] && volume[s].abs() <= DEBRIS_RATIO * area[s].powf(1.5)).collect();
    let ok: Vec<bool> = (0..ns).map(|s| closed[s] && consistent[s] && !debris[s]).collect();

    // Nesting: which shells sit inside which (exact ray casts from their vertices).
    let mut parity = vec![0usize; ns];
    let mut container: Vec<Option<usize>> = vec![None; ns];
    for a in 0..ns {
        if !ok[a] {
            continue;
        }
        for b in 0..ns {
            if a == b || !ok[b] || !(0..3).all(|k| lo[a][k] >= lo[b][k] && hi[a][k] <= hi[b][k]) {
                continue;
            }
            if inside_shell(vertices, &f, &faces_of[a], &faces_of[b]) {
                parity[a] += 1;
                if container[a].is_none_or(|c| volume[b].abs() < volume[c].abs()) {
                    container[a] = Some(b);
                }
            }
        }
    }
    // Top-level shells must face outward; a nested one keeps its orientation relative to its
    // container (a cavity stays a cavity).
    let mut flip = vec![false; ns];
    let mut order: Vec<usize> = (0..ns).collect();
    order.sort_by_key(|&s| parity[s]);
    for s in order {
        if ok[s] {
            flip[s] = match container[s] {
                Some(c) => flip[c],
                None => volume[s] < 0.0,
            };
        }
    }
    d.inverted_shells = flip.iter().filter(|&&x| x).count();

    for (_, _, c) in tritri::pairs(vertices, &f, region) {
        match c {
            tritri::Contact::Cross => d.self_intersections += 1,
            tritri::Contact::Touch => d.touching += 1,
        }
    }
    d
}

/// Whether shell `a` is inside closed shell `b`: the first vertex of `a` not lying on `b` has a
/// non-zero winding number with respect to `b`.
fn inside_shell(vertices: &[P3], f: &[[u32; 3]], a: &[usize], b: &[usize]) -> bool {
    let mut tried = 0;
    for &i in a {
        for &v in &f[i] {
            if tried >= 16 {
                return false;
            }
            tried += 1;
            if let Some(w) = winding(vertices, f, b, vertices[v as usize]) {
                return w != 0;
            }
        }
    }
    false
}

/// Winding number of the faces `of` around `p`, by an exact ray along +x with p nudged by
/// (0, e, e^2); None when p lies on one of the faces.
fn winding(vertices: &[P3], f: &[[u32; 3]], of: &[usize], p: P3) -> Option<i64> {
    let mut w = 0;
    for &i in of {
        let [a, b, c] = f[i].map(|k| vertices[k as usize]);
        if a[0].max(b[0]).max(c[0]) < p[0]
            || a[1].min(b[1]).min(c[1]) > p[1]
            || a[1].max(b[1]).max(c[1]) < p[1]
            || a[2].min(b[2]).min(c[2]) > p[2]
            || a[2].max(b[2]).max(c[2]) < p[2]
        {
            continue;
        }
        let o = |u: P3, v: P3, x: P3| -> Ordering {
            robust::orient2d(robust::Coord { x: u[1], y: u[2] }, robust::Coord { x: v[1], y: v[2] }, robust::Coord { x: x[1], y: x[2] })
                .partial_cmp(&0.0)
                .unwrap()
        };
        let turn = o(a, b, c); // the sign of the normal's x component
        if turn == Ordering::Equal {
            continue;
        }
        let inside = [(a, b), (b, c), (c, a)].iter().all(|&(u, v)| {
            let mut s = o(u, v, p);
            if s == Ordering::Equal {
                // nudge: d/de of orient2d(u, v, p + (e, e^2)) in (y, z) is -(v_z - u_z), then (v_y - u_y)
                s = if v[2] != u[2] { u[2].partial_cmp(&v[2]).unwrap() } else { v[1].partial_cmp(&u[1]).unwrap() };
            }
            s == turn
        });
        if !inside {
            continue;
        }
        let side = orient3d(a, b, c, p);
        if side == Ordering::Equal {
            return None;
        }
        if side == turn {
            continue; // the face's plane is behind p along +x
        }
        w += if turn == Ordering::Greater { 1 } else { -1 };
    }
    Some(w)
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(u: P3, v: P3) -> P3 {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

fn det3(a: P3, b: P3, c: P3) -> f64 {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
}

#[cfg(test)]
mod tests;
