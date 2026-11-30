//! Solids made of flat layers: a stack of 2D outlines, each filling a range of heights.
//!
//! A box with a floor, walls and screw posts, a pulley with flanges and a hub, a medallion with
//! raised text: all are prisms stacked in Z. Building them with 3D booleans is slow and fragile
//! where faces meet in a plane; here the solid is meshed directly and exactly.
//!
//! Between consecutive heights the solid's cross-section is one region (the union of the layers
//! covering that range). Walls run around each region's outline; at each height the faces looking
//! up are where the region below sticks out past the one above, and the faces looking down the
//! other way round (on the 1 nm grid, so shared corners agree exactly). Every outline taking part
//! at a height is split at every point any other one has on it there, so the walls, the faces and
//! the next walls up meet edge to edge, with no cracks.

use fixedhash::HashMap;

use crate::cap::cap;
use crate::profile::{boolean, oriented, union, Op, TOL};
use crate::{P2, P3, Shape, Solid};

/// (z from, z to, shapes)
pub type Layer = (f64, f64, Vec<Shape>);

const NEAR: f64 = 1.5; // grid units (nm): how close a point must be to an edge to sit on it
const SCALE: f64 = flat::SCALE;

pub(crate) fn grid(p: P2) -> [i64; 2] {
    [(p[0] * SCALE).round_ties_even() as i64, (p[1] * SCALE).round_ties_even() as i64]
}

/// Points sorted by x, for finding the ones near a segment.
pub(crate) struct Sorted<'a> {
    pts: &'a [P2],
    order: Vec<usize>,
    xs: Vec<f64>,
}

impl<'a> Sorted<'a> {
    pub(crate) fn new(pts: &'a [P2]) -> Self {
        let mut order: Vec<usize> = (0..pts.len()).collect();
        order.sort_by(|&a, &b| pts[a][0].total_cmp(&pts[b][0]));   // stable
        let xs = order.iter().map(|&i| pts[i][0]).collect();
        Sorted { pts, order, xs }
    }

    /// Every (segment, point, distance along) with a point strictly inside segment a[s]-b[s]
    /// (within NEAR), segment by segment, the points of each in x order.
    pub(crate) fn on_segments(&self, a: &[P2], b: &[P2]) -> Vec<(usize, usize, f64)> {
        let mut out = Vec::new();
        for s in 0..a.len() {
            let (p, q) = (a[s], b[s]);
            let lo = [p[0].min(q[0]) - NEAR, p[1].min(q[1]) - NEAR];
            let hi = [p[0].max(q[0]) + NEAR, p[1].max(q[1]) + NEAR];
            let s0 = self.xs.partition_point(|&x| x < lo[0]);
            let s1 = self.xs.partition_point(|&x| x <= hi[0]);
            if s1 <= s0 {
                continue;
            }
            let d = [q[0] - p[0], q[1] - p[1]];
            let l = d[0].hypot(d[1]);
            for &k in &self.order[s0..s1] {
                let c = self.pts[k];
                if !(c[1] >= lo[1] && c[1] <= hi[1]) {
                    continue;
                }
                let rel = [c[0] - p[0], c[1] - p[1]];
                let off = (rel[0] * d[1] - rel[1] * d[0]).abs() / l;
                let along = (rel[0] * d[0] + rel[1] * d[1]) / l;
                if l > 2.0 * NEAR && off <= NEAR && along > NEAR && along < l - NEAR {
                    out.push((s, k, along));
                }
            }
        }
        out
    }
}

/// The points every outline at one height must pass through, in grid units.
struct Level {
    pts: Vec<[i64; 2]>,
    f: Vec<P2>,
}

impl Level {
    fn new(rings: &[Vec<P2>]) -> Self {
        let mut pts: Vec<[i64; 2]> = rings.iter().flatten().map(|p| grid(*p)).collect();
        pts.sort_unstable();
        pts.dedup();
        let f = pts.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        Level { pts, f }
    }

    /// Per edge of the ring (grid units): its points from start to end inclusive, split at the
    /// level's points.
    fn refined(&self, ring: &[[i64; 2]]) -> Vec<Vec<[i64; 2]>> {
        let n = ring.len();
        let a: Vec<P2> = ring.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let b: Vec<P2> = (0..n).map(|i| a[(i + 1) % n]).collect();
        let mut hits = Sorted::new(&self.f).on_segments(&a, &b);
        hits.sort_by(|x, y| x.0.cmp(&y.0).then(x.2.total_cmp(&y.2)));   // stable, as numpy's lexsort
        let mut out: Vec<Vec<[i64; 2]>> = (0..n).map(|s| vec![ring[s]]).collect();
        for (s, k, _) in hits {
            out[s].push(self.pts[k]);
        }
        for s in 0..n {
            out[s].push(ring[(s + 1) % n]);
        }
        out
    }
}

/// Triangles with an outline point lying inside one of their edges (earcut can bridge straight
/// along a row of collinear hole edges) split into a fan through it, until none has.
fn split_on_edges(mut tri: Vec<[u32; 3]>, pts: &[P2]) -> Vec<[u32; 3]> {
    let sorted = Sorted::new(pts);
    for _ in 0..200 {
        let t_n = tri.len();
        let mut a = Vec::with_capacity(3 * t_n);
        let mut b = Vec::with_capacity(3 * t_n);
        for e in 0..3 {
            for t in &tri {
                a.push(pts[t[e] as usize]);
                b.push(pts[t[(e + 1) % 3] as usize]);
            }
        }
        let all: Vec<(usize, usize, usize, f64)> = sorted.on_segments(&a, &b).into_iter().map(|(s, k, along)| (s % t_n, s / t_n, k, along)).collect();
        // a sliver: a triangle whose own third corner lies on its long edge (three points in a
        // line, which earcut can join). It covers nothing, and the triangle across that edge is
        // split at the corner below, so it must go; kept, that spot would be covered twice.
        let mut shared: HashMap<(u32, u32), u32> = HashMap::default();
        for t in &tri {
            for e in 0..3 {
                let (p, q) = (t[e], t[(e + 1) % 3]);
                *shared.entry((p.min(q), p.max(q))).or_default() += 1;
            }
        }
        let slivers: Vec<usize> = all.iter().filter(|&&(t, e, k, _)| {
            let (p, q) = (tri[t][e], tri[t][(e + 1) % 3]);
            tri[t].contains(&(k as u32)) && shared[&(p.min(q), p.max(q))] > 1
        }).map(|h| h.0).collect();
        let mut hits: Vec<(usize, usize, usize, f64)> = all.into_iter()
            // a thin triangle's own third corner can lie within the tolerance of its long edge
            .filter(|&(t, _, k, _)| !tri[t].contains(&(k as u32)))
            .collect();
        if hits.is_empty() && slivers.is_empty() {
            return tri;
        }
        // one split per triangle per round: the point nearest the start of its first such edge
        hits.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)).then(x.3.total_cmp(&y.3)));
        hits.dedup_by_key(|h| h.0);
        hits.retain(|h| !slivers.contains(&h.0));
        let mut keep = vec![true; t_n];
        for &t in &slivers {
            keep[t] = false;
        }
        let mut first = Vec::with_capacity(hits.len());
        let mut second = Vec::with_capacity(hits.len());
        for &(t, e, k, _) in &hits {
            keep[t] = false;
            let (p, q, r) = (tri[t][e], tri[t][(e + 1) % 3], tri[t][(e + 2) % 3]);
            first.push([p, k as u32, r]);
            second.push([k as u32, q, r]);
        }
        let mut next: Vec<[u32; 3]> = tri.iter().zip(&keep).filter(|(_, k)| **k).map(|(t, _)| *t).collect();
        next.extend(first);
        next.extend(second);
        tri = next;
    }
    tri
}

#[derive(Default)]
struct Verts {
    index: HashMap<(i64, i64, usize), u32>,
    xyz: Vec<P3>,
}

impl Verts {
    fn at(&mut self, g: [i64; 2], level: usize, z: f64) -> u32 {
        let n = self.xyz.len() as u32;
        *self.index.entry((g[0], g[1], level)).or_insert_with(|| {
            self.xyz.push([g[0] as f64 / SCALE, g[1] as f64 / SCALE, z]);
            n
        })
    }
}

/// A ring with its spikes taken out: a corner the ring runs into and straight back out of (where
/// a 2D boolean met an edge lying along one of its inputs' edges, it can leave a sliver of no
/// width running out along that edge and back). Meshed, a spike is a wall folded onto itself.
/// None if nothing with an area is left.
fn despike(ring: &[P2]) -> Option<Vec<P2>> {
    let near = NEAR / SCALE;
    let mut r: Vec<P2> = ring.to_vec();
    loop {
        let n = r.len();
        if n < 3 {
            return None;
        }
        let spike = (0..n).find(|&i| {
            let (p, b, q) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            let (u, v) = ([b[0] - p[0], b[1] - p[1]], [q[0] - b[0], q[1] - b[1]]);
            let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
            if lu <= near || lv <= near {
                return true;   // a repeated point
            }
            // b off the line p-q by no more than the tolerance, and the ring turning back at b
            let off = (u[0] * v[1] - u[1] * v[0]).abs() / lu.max(lv);
            off <= near && u[0] * v[0] + u[1] * v[1] < 0.0
        });
        match spike {
            Some(i) => {
                r.remove(i);
            }
            None => break,
        }
    }
    let area: f64 = (0..r.len()).map(|i| {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        a[0] * b[1] - a[1] * b[0]
    }).sum::<f64>() / 2.0;
    let (lo, hi) = r.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
    // no area to speak of: no wider than the tolerance anywhere
    if area.abs() <= near * (hi[0] - lo[0]).max(hi[1] - lo[1]) {
        return None;
    }
    Some(r)
}

fn despiked(shapes: Vec<Shape>) -> Vec<Shape> {
    shapes.into_iter().filter_map(|s| {
        let outer = despike(&s.outer)?;
        Some(Shape::new(outer, s.holes.iter().filter_map(|h| despike(h)).collect()))
    }).collect()
}

/// Python's round(x, 9).
fn round9(x: f64) -> f64 {
    format!("{x:.9}").parse().unwrap()
}

/// One mesh for the solid the layers fill together (layers may overlap and need not touch).
pub fn stack(layers: &[Layer], name: &str) -> Result<Solid, String> {
    let layers: Vec<&Layer> = layers.iter().filter(|(z0, z1, s)| z1 > z0 && !s.is_empty()).collect();
    if layers.is_empty() {
        return Err("nothing to build: every layer is empty".into());
    }
    let mut zs: Vec<f64> = layers.iter().flat_map(|(z0, z1, _)| [round9(*z0), round9(*z1)]).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup();
    let regions: Vec<Vec<Shape>> = zs.windows(2).map(|w| {
        let (lo, hi) = (w[0], w[1]);
        let inside: Vec<Shape> = layers.iter().filter(|(z0, z1, _)| *z0 <= lo + 1e-9 && *z1 >= hi - 1e-9).flat_map(|(_, _, s)| s.iter().cloned()).collect();
        if inside.is_empty() { Vec::new() } else { despiked(union(&inside)) }
    }).collect();

    let mut levels = Vec::with_capacity(zs.len());
    let mut caps = Vec::with_capacity(zs.len());
    for k in 0..zs.len() {
        let below: &[Shape] = if k > 0 { &regions[k - 1] } else { &[] };
        let above: &[Shape] = if k < regions.len() { &regions[k] } else { &[] };
        let up = if below.is_empty() { Vec::new() } else { despiked(boolean(below, above, Op::Subtract, TOL)) };
        let down = if above.is_empty() { Vec::new() } else { despiked(boolean(above, below, Op::Subtract, TOL)) };
        let mut rings = oriented(below);
        rings.extend(oriented(above));
        rings.extend(oriented(&up));
        rings.extend(oriented(&down));
        levels.push(Level::new(&rings));
        caps.push((up, down));
    }

    let mut verts = Verts::default();
    let mut faces: Vec<[u32; 3]> = Vec::new();
    // flat faces: looking up where the solid ends, down where it starts
    for (k, &z) in zs.iter().enumerate() {
        for (shapes, facing_up) in [(&caps[k].0, true), (&caps[k].1, false)] {
            for s in shapes {
                let rings: Vec<Vec<[i64; 2]>> = oriented(std::slice::from_ref(s)).iter().map(|r| {
                    let g: Vec<[i64; 2]> = r.iter().map(|p| grid(*p)).collect();
                    levels[k].refined(&g).into_iter().flat_map(|c| c[..c.len() - 1].to_vec()).collect()
                }).collect();
                let fr: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect();
                let tri = cap(&fr)?;
                let pts: Vec<P2> = fr.concat();
                let tri = split_on_edges(tri, &pts);
                let flat_g: Vec<[i64; 2]> = rings.concat();
                let ids: Vec<u32> = flat_g.iter().map(|g| verts.at(*g, k, z)).collect();
                for t in tri {
                    let t = [ids[t[0] as usize], ids[t[1] as usize], ids[t[2] as usize]];
                    faces.push(if facing_up { t } else { [t[2], t[1], t[0]] });
                }
            }
        }
    }
    // walls: each region's outline from its bottom height to its top, zipped between the points
    // each end has to pass through
    for (j, shapes) in regions.iter().enumerate() {
        let (z0, z1) = (zs[j], zs[j + 1]);
        for r in oriented(shapes) {
            let g: Vec<[i64; 2]> = r.iter().map(|p| grid(*p)).collect();
            let bottom = levels[j].refined(&g);
            let top = levels[j + 1].refined(&g);
            for (bs, ts) in bottom.iter().zip(&top) {
                let a = [bs[0][0] as f64, bs[0][1] as f64];
                let last = bs[bs.len() - 1];
                let d = [last[0] as f64 - a[0], last[1] as f64 - a[1]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let along = |p: &[i64; 2]| ((p[0] as f64 - a[0]) * d[0] + (p[1] as f64 - a[1]) * d[1]) / l2;
                let tb: Vec<f64> = bs.iter().map(along).collect();
                let tt: Vec<f64> = ts.iter().map(along).collect();
                let bi: Vec<u32> = bs.iter().map(|p| verts.at(*p, j, z0)).collect();
                let ti: Vec<u32> = ts.iter().map(|p| verts.at(*p, j + 1, z1)).collect();
                let (mut i, mut m) = (0, 0);
                while i < bi.len() - 1 || m < ti.len() - 1 {
                    if m == ti.len() - 1 || (i < bi.len() - 1 && tb[i + 1] <= tt[m + 1]) {
                        faces.push([bi[i], bi[i + 1], ti[m]]);
                        i += 1;
                    } else {
                        faces.push([bi[i], ti[m + 1], ti[m]]);
                        m += 1;
                    }
                }
            }
        }
    }
    Ok(Solid::new(verts.xyz, faces, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Shape {
        Shape::new(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], vec![])
    }

    #[test]
    fn a_post_on_a_plate_is_one_closed_solid() {
        let m = stack(&[(0.0, 2.0, vec![rect(0.0, 0.0, 20.0, 10.0)]), (2.0, 7.0, vec![rect(5.0, 0.0, 10.0, 5.0)])], "t").unwrap();
        let c = check::diagnose(&m.v, &m.f, None);
        assert!(c.valid(), "{c:?}");
        assert!((m.volume6() / 6.0 - (400.0 + 125.0)).abs() < 1e-6);
    }

    /// A rounded rectangle: corners of radius r, n segments each.
    fn rounded(x0: f64, y0: f64, x1: f64, y1: f64, r: f64, n: usize) -> Shape {
        let mut pts = Vec::new();
        for (k, (cx, cy)) in [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)].into_iter().enumerate() {
            for i in 0..=n {
                let a = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::FRAC_PI_2 + std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
                pts.push([cx + r * a.cos(), cy + r * a.sin()]);
            }
        }
        Shape::new(pts, vec![])
    }

    #[test]
    fn a_sliver_along_a_split_edge_is_dropped() {
        // earcut can join three points in a line into a triangle of no area; the triangle across
        // its long edge is split at the middle point, so the sliver must go, or that spot is
        // covered twice and the solid's surface is no longer closed
        let pts: Vec<P2> = vec![[0.0, 0.0], [10.0, 0.0], [5.0, 0.0], [5.0, 5.0], [5.0, -5.0]];
        let tri = vec![[0, 1, 3], [1, 2, 0], [0, 4, 2], [2, 4, 1]];
        let out = split_on_edges(tri, &pts);
        let area = |t: &[u32; 3]| {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        };
        assert!(out.iter().all(|t| area(t).abs() > 1e-9), "a sliver is left: {out:?}");
        assert!((out.iter().map(area).sum::<f64>() - 50.0).abs() < 1e-9, "{out:?}");
        assert!(!out.iter().any(|t| t.contains(&0) && t.contains(&1)), "the long edge is still there: {out:?}");
    }

    #[test]
    fn a_layer_crossing_a_rounded_corner_stays_closed() {
        // ears through a servo body: the ears' edges cut across the body's rounded corners
        for (r, n, inset) in [(0.6, 4, 0.3), (0.6, 4, 0.1), (2.0, 8, 0.7), (1.0, 6, 0.5)] {
            let body = rounded(0.0, 0.0, 22.5, 11.8, r, n);
            let ears = rect(-4.85, inset, 27.35, 11.8 - inset);
            let m = stack(&[(0.0, 22.7, vec![body]), (13.4, 15.9, vec![ears])], "t").unwrap();
            let c = check::diagnose(&m.v, &m.f, None);
            assert!(c.valid() && c.shells == 1, "r {r} inset {inset}: {c:?}");
        }
    }
}
