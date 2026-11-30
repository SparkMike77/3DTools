//! Assemble a closed surface by hand from rings: walls between rings with the same point count,
//! flat caps over rings (with holes), every ring's points shared by all the faces that meet there.

use forms::cap::cap;
use forms::profile::area;
use forms::{P2, P3, Shape, Solid};

fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

#[derive(Default)]
pub struct Builder {
    pub v: Vec<P3>,
    pub f: Vec<[u32; 3]>,
}

pub type Ids = Vec<u32>;

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Place a ring (made anticlockwise) at height z; returns its vertex indices. Points go on
    /// the 2D grid's micron, so 2D results land on them.
    pub fn ring(&mut self, pts: &[P2], z: f64) -> Ids {
        let mut p: Vec<P2> = pts.iter().map(|q| [round6(q[0]), round6(q[1])]).collect();
        if area(&p) < 0.0 {
            p.reverse();
        }
        let start = self.v.len() as u32;
        self.v.extend(p.iter().map(|q| [q[0], q[1], z]));
        (start..self.v.len() as u32).collect()
    }

    pub fn ring3(&mut self, pts: &[P3]) -> Ids {
        let start = self.v.len() as u32;
        self.v.extend_from_slice(pts);
        (start..self.v.len() as u32).collect()
    }

    pub fn at(&self, ids: &[u32]) -> Vec<P3> {
        ids.iter().map(|&i| self.v[i as usize]).collect()
    }

    /// Quads between two anticlockwise rings of the same size, facing away from their centre (or
    /// towards it, for the inside of a pocket or a cavity).
    pub fn wall(&mut self, lower: &[u32], upper: &[u32], inward: bool) {
        let n = lower.len();
        let mut f = Vec::with_capacity(2 * n);
        for k in 0..n {
            f.push([lower[k], lower[(k + 1) % n], upper[(k + 1) % n]]);
        }
        for k in 0..n {
            f.push([lower[k], upper[(k + 1) % n], upper[k]]);
        }
        if inward {
            f.iter_mut().for_each(|t| t.swap(0, 2));
        }
        self.f.extend(f);
    }

    /// A flat face over 2D `shapes` (with holes) at height z.
    pub fn region(&mut self, shapes: &[Shape], z: f64, up: bool) -> Result<(), String> {
        for s in shapes {
            let o = self.ring(&s.outer, z);
            let holes: Vec<Ids> = s.holes.iter().map(|h| self.ring(h, z)).collect();
            self.cap(&o, &holes, up)?;
        }
        Ok(())
    }

    /// A flat face over the ring `outer` (indices, anticlockwise) minus the `holes`.
    pub fn cap(&mut self, outer: &[u32], holes: &[Ids], up: bool) -> Result<(), String> {
        let mut rings: Vec<Ids> = vec![outer.to_vec()];
        rings.extend(holes.iter().map(|h| h.iter().rev().copied().collect::<Ids>()));   // clockwise
        let flat: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|&i| [self.v[i as usize][0], self.v[i as usize][1]]).collect()).collect();
        let tri = cap(&flat)?;
        let all: Ids = rings.concat();
        for t in tri {
            let ids = [all[t[0] as usize], all[t[1] as usize], all[t[2] as usize]];
            self.f.push(if up { ids } else { [ids[2], ids[1], ids[0]] });
        }
        Ok(())
    }

    /// The surface, with points placed twice at the same spot merged into one.
    pub fn mesh(&self, name: &str) -> Solid {
        let v: Vec<P3> = self.v.iter().map(|p| p.map(round6)).collect();
        let mut order: Vec<usize> = (0..v.len()).collect();
        order.sort_by(|&a, &b| {
            let (p, q) = (v[a], v[b]);
            p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])).then(p[2].total_cmp(&q[2]))
        });
        let mut uniq: Vec<P3> = Vec::new();
        let mut inv = vec![0u32; v.len()];
        for &i in &order {
            if uniq.last() != Some(&v[i]) {
                uniq.push(v[i]);
            }
            inv[i] = uniq.len() as u32 - 1;
        }
        let f: Vec<[u32; 3]> = self.f.iter().map(|t| t.map(|i| inv[i as usize]))
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .filter(|t| {
                let (a, b, c) = (uniq[t[0] as usize], uniq[t[1] as usize], uniq[t[2] as usize]);
                let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                let x = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() > 1e-12   // rings shrunk to a point
            })
            .collect();
        Solid::new(uniq, f, name)
    }
}

/// Several solids in one mesh (they must not overlap).
pub fn joined(parts: Vec<Solid>, name: &str) -> Solid {
    forms::merge(parts, name)
}
