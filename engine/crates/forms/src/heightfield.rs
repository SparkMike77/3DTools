//! Solids whose top follows a height grid, cut to any outline (a map square, a circle, a puzzle
//! piece), with straight sides down to a flat bottom.
//!
//! The grid's cells wholly inside the outline become two triangles each; cells the outline
//! crosses are clipped to it in 2D and triangulated. The outline is given a point wherever it
//! crosses a grid line, so the sides (from the bottom up to the surface, point for point) meet the
//! clipped cells edge to edge; points are then merged by their place on the 1 nm grid.

use fixedhash::HashMap;

use crate::cap::cap;
use crate::layers::grid;
use crate::profile::{boolean, oriented, Op, TOL};
use crate::{has_area, P2, P3, Ring, Shape, Solid};

/// Bilinear heights over a grid: z[j][i] at (i * step, j * step), row 0 at y = 0.
pub struct Heights {
    pub z: Vec<f64>,
    pub nx: usize,
    pub ny: usize,
    pub step: f64,
}

impl Heights {
    pub fn new(z: Vec<f64>, nx: usize, ny: usize, step: f64) -> Result<Self, String> {
        if nx < 2 || ny < 2 || z.len() != nx * ny {
            return Err("the height grid needs at least 2 x 2 heights".into());
        }
        Ok(Heights { z, nx, ny, step })
    }

    pub fn size(&self) -> (f64, f64) {
        ((self.nx - 1) as f64 * self.step, (self.ny - 1) as f64 * self.step)
    }

    fn at(&self, i: usize, j: usize) -> f64 {
        self.z[j * self.nx + i]
    }

    pub fn height(&self, p: P2) -> f64 {
        let g = [p[0] / self.step, p[1] / self.step];
        let i = (g[0].floor() as i64).clamp(0, self.nx as i64 - 2) as usize;
        let j = (g[1].floor() as i64).clamp(0, self.ny as i64 - 2) as usize;
        let fx = (g[0] - i as f64).clamp(0.0, 1.0);
        let fy = (g[1] - j as f64).clamp(0.0, 1.0);
        self.at(i, j) * (1.0 - fx) * (1.0 - fy) + self.at(i + 1, j) * fx * (1.0 - fy)
            + self.at(i, j + 1) * (1.0 - fx) * fy + self.at(i + 1, j + 1) * fx * fy
    }
}

/// Cells (row-major, ny-1 by nx-1) whose centre is inside the rings (even-odd, by row).
fn inside_cells(rings: &[Ring], nx: usize, ny: usize, step: f64) -> Vec<bool> {
    let (cw, ch) = (nx - 1, ny - 1);
    let mut inside = vec![false; cw * ch];
    let edges: Vec<(P2, P2)> = rings.iter().flat_map(|r| (0..r.len()).map(move |k| (r[k], r[(k + 1) % r.len()]))).collect();
    for j in 0..ch {
        let y = (j as f64 + 0.5) * step;
        let mut xs: Vec<f64> = edges.iter().filter(|(a, b)| (a[1] > y) != (b[1] > y))
            .map(|(a, b)| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1])).collect();
        if xs.is_empty() {
            continue;
        }
        xs.sort_by(f64::total_cmp);
        for i in 0..cw {
            let cx = (i as f64 + 0.5) * step;
            inside[j * cw + i] = xs.partition_point(|&x| x < cx) % 2 == 1;
        }
    }
    inside
}

/// Every cell an outline passes through, and its neighbours (a generous superset).
fn boundary_cells(rings: &[Ring], nx: usize, ny: usize, step: f64) -> Vec<bool> {
    let (cw, ch) = (nx - 1, ny - 1);
    let mut mark = vec![false; cw * ch];
    for r in rings {
        for s in 0..r.len() {
            let (a, b) = (r[s], r[(s + 1) % r.len()]);
            let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let n = ((l / (step / 3.0)).ceil() as usize).max(1);
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let (ci, cj) = ((p[0] / step).floor() as i64, (p[1] / step).floor() as i64);
                for di in -1..=1 {
                    for dj in -1..=1 {
                        let (ii, jj) = (ci + di, cj + dj);
                        if ii >= 0 && (ii as usize) < cw && jj >= 0 && (jj as usize) < ch {
                            mark[jj as usize * cw + ii as usize] = true;
                        }
                    }
                }
            }
        }
    }
    mark
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

/// `ring` with a point wherever it crosses a grid line, placed exactly on that line.
fn with_grid_crossings(ring: &[P2], step: f64) -> Ring {
    let n = ring.len();
    let mut out: Vec<P2> = Vec::new();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        out.push(a);
        let mut found: Vec<(f64, P2)> = Vec::new();
        for ax in 0..2 {
            let (lo, hi) = if a[ax] <= b[ax] { (a[ax], b[ax]) } else { (b[ax], a[ax]) };
            let g0 = (lo / step).floor() as i64 + 1;
            let g1 = (hi / step).ceil() as i64 - 1;
            if g1 < g0 || a[ax] == b[ax] {
                continue;
            }
            for g in g0..=g1 {
                let line = g as f64 * step;
                let t = (line - a[ax]) / (b[ax] - a[ax]);
                let mut p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                p[ax] = line;   // exactly on the line
                found.push((t, p));
            }
        }
        found.retain(|(t, _)| *t > 1e-9 && *t < 1.0 - 1e-9);
        found.sort_by(|x, y| x.0.total_cmp(&y.0));
        out.extend(found.into_iter().map(|(_, p)| p));
    }
    let r: Vec<P2> = out.iter().map(|p| [round6(p[0]), round6(p[1])]).collect();
    let mut kept: Ring = Vec::with_capacity(r.len());
    for (i, p) in r.iter().enumerate() {
        if i == 0 || *p != r[i - 1] {
            kept.push(*p);
        }
    }
    kept
}

/// The solid between z = 0 and the height surface, inside `shapes` (default: the whole grid).
/// Heights must be above 0 everywhere inside.
pub fn heightfield_solid(h: &Heights, shapes: Option<&[Shape]>, name: &str) -> Result<Solid, String> {
    let (w, d) = h.size();
    let step = h.step;
    let whole = vec![Shape::new(vec![[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]], vec![])];
    let shapes = boolean(shapes.unwrap_or(&whole), &whole, Op::Intersect, TOL);
    if shapes.is_empty() {
        return Err("the outline lies outside the height map".into());
    }
    let (nx, ny) = (h.nx, h.ny);
    let cw = nx - 1;
    let mut top_xy: Vec<P2> = Vec::new();
    let mut top_tri: Vec<[u32; 3]> = Vec::new();
    let mut walls: Vec<Vec<Ring>> = Vec::new();
    let add = |xy: Vec<P2>, tri: Vec<[u32; 3]>, top_xy: &mut Vec<P2>, top_tri: &mut Vec<[u32; 3]>| {
        let base = top_xy.len() as u32;
        top_xy.extend(xy);
        top_tri.extend(tri.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    };
    for sh in &shapes {
        let rings: Vec<Ring> = oriented(std::slice::from_ref(sh)).iter().map(|r| with_grid_crossings(r, step)).collect();
        let clipped = Shape::new(rings[0].clone(), rings[1..].to_vec());
        let edge = boundary_cells(&rings, nx, ny, step);
        let inside = inside_cells(&rings, nx, ny, step);
        let inner: Vec<(usize, usize)> = (0..edge.len()).filter(|&c| inside[c] && !edge[c]).map(|c| (c % cw, c / cw)).collect();
        if !inner.is_empty() {
            let mut xy = Vec::with_capacity(4 * inner.len());
            for &(i, j) in &inner {
                for (di, dj) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    xy.push([(i + di) as f64 * step, (j + dj) as f64 * step]);
                }
            }
            let mut tri: Vec<[u32; 3]> = (0..inner.len() as u32).map(|c| [4 * c, 4 * c + 1, 4 * c + 2]).collect();
            tri.extend((0..inner.len() as u32).map(|c| [4 * c, 4 * c + 2, 4 * c + 3]));
            add(xy, tri, &mut top_xy, &mut top_tri);
        }
        for c in (0..edge.len()).filter(|&c| edge[c]) {
            let (i, j) = ((c % cw) as f64, (c / cw) as f64);
            let sq = Shape::new(vec![[i * step, j * step], [(i + 1.0) * step, j * step], [(i + 1.0) * step, (j + 1.0) * step], [i * step, (j + 1.0) * step]], vec![]);
            for part in boolean(&[sq], std::slice::from_ref(&clipped), Op::Intersect, TOL) {
                let rr = part.rings();
                let tri = cap(&rr)?;
                add(rr.concat(), tri, &mut top_xy, &mut top_tri);
            }
        }
        walls.push(rings);
    }

    // merge the top's points by their place on the 1 nm grid
    let keys: Vec<[i64; 2]> = top_xy.iter().map(|p| grid(*p)).collect();
    let mut ukey = keys.clone();
    ukey.sort_unstable();
    ukey.dedup();
    let index: HashMap<[i64; 2], u32> = ukey.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
    let top_tri: Vec<[u32; 3]> = top_tri.iter().map(|t| t.map(|i| index[&keys[i as usize]])).collect();
    let xy: Vec<P2> = ukey.iter().map(|k| [k[0] as f64 / flat::SCALE, k[1] as f64 / flat::SCALE]).collect();

    // The bottom is the top's triangulation laid flat (so it matches the sides point for point);
    // the sides join each outline point's top to its bottom. Outline points the surface doesn't
    // have (straight-through ones the 2D clipping dropped) are left out: they change nothing.
    let n = xy.len() as u32;
    let mut v: Vec<P3> = xy.iter().map(|p| [p[0], p[1], h.height(*p)]).collect();
    v.extend(xy.iter().map(|p| [p[0], p[1], 0.0]));
    let mut f = top_tri.clone();
    f.extend(top_tri.iter().map(|t| [t[2] + n, t[1] + n, t[0] + n]));
    for rings in &walls {
        for r in rings {
            let mut ids: Vec<u32> = r.iter().filter_map(|p| index.get(&grid(*p)).copied()).collect();
            ids.dedup();
            if ids.len() > 1 && ids[0] == ids[ids.len() - 1] {
                ids.pop();
            }
            let m = ids.len();
            f.extend((0..m).map(|k| [ids[k] + n, ids[(k + 1) % m] + n, ids[(k + 1) % m]]));
            f.extend((0..m).map(|k| [ids[k] + n, ids[(k + 1) % m], ids[k]]));
        }
    }
    f.retain(|t| has_area(&v, t));
    Ok(Solid::new(v, f, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bumpy_square_cut_to_a_circle_is_closed() {
        let (nx, ny) = (21, 21);
        let z: Vec<f64> = (0..nx * ny).map(|k| 2.0 + ((k % nx) as f64 * 0.7).sin() + ((k / nx) as f64 * 0.4).cos()).collect();
        let h = Heights::new(z, nx, ny, 1.0).unwrap();
        let circle: Ring = (0..60).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 60.0;
            [10.0 + 8.0 * a.cos(), 10.0 + 8.0 * a.sin()]
        }).collect();
        let m = heightfield_solid(&h, Some(&[Shape::new(circle, vec![])]), "t").unwrap();
        let c = check::diagnose(&m.v, &m.f, None);
        assert!(c.valid(), "{c:?}");
        assert!(m.volume6() > 0.0);
    }
}
