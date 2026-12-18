//! Rebuild by slicing: any mesh, however broken, rebuilt as a clean solid from horizontal layers,
//! the way a slicer sees it. Each layer is what the mesh fills just above its bottom or just below
//! its top (see `Sweep::layer`); each cut's segments are filled as one region with an exact integer polygon union (1 nm grid, non-zero
//! fill), so walls and gaps with no area vanish, touching and overlapping parts fuse and holes stay
//! holes. Runs of layers with the same region become one prism each, and Manifold unions the
//! stack: prisms resting on each other merge by its tie rule, so the result is one closed solid.
//!
//! Stair-steps of the layer height stay on slopes; anything thinner than a layer in Z is lost or
//! rounded to a whole layer. XY detail is kept to the grid.

use fixedhash::HashMap;
use manifold::manifold::Manifold;
use manifold::types::{Error, MeshGLP, OpType};

use crate::store::{Mesh, P3};

/// What a rebuild at a layer height would make, worked out from a sample of layers.
pub struct Estimate {
    pub layers: usize,
    pub triangles: usize,
    pub bytes: usize,
}

/// Points at the same place as one, so the cut through a shared edge is one point.
fn welded(m: &Mesh) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut ids: HashMap<[u64; 3], u32> = HashMap::default();
    let mut v: Vec<P3> = Vec::new();
    let remap: Vec<u32> = m.v.iter().map(|p| {
        let key = p.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
        *ids.entry(key).or_insert_with(|| { v.push(*p); (v.len() - 1) as u32 })
    }).collect();
    let f = m.f.iter().map(|t| t.map(|i| remap[i as usize])).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    (v, f)
}

/// The mesh's faces sorted by their lowest point, for sweeping up through the layers.
struct Sweep {
    v: Vec<P3>,
    f: Vec<[u32; 3]>,
    order: Vec<usize>,
    lo: f64,
    hi: f64,
}

impl Sweep {
    fn new(m: &Mesh) -> Sweep {
        let (v, f) = welded(m);
        let zmin = |t: &[u32; 3]| t.iter().map(|&i| v[i as usize][2]).fold(f64::INFINITY, f64::min);
        let mut order: Vec<usize> = (0..f.len()).collect();
        order.sort_by(|&a, &b| zmin(&f[a]).total_cmp(&zmin(&f[b])));
        let lo = v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let hi = v.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        Sweep { v, f, order, lo, hi }
    }

    /// The region the mesh fills at height `z`: its cut segments (solid on the left, seen from
    /// above) chained into rings and filled non-zero on the grid. `faces`: the faces reaching `z`.
    fn region(&self, z: f64, faces: &[usize]) -> Vec<flat::Shape> {
        // a point exactly at z counts as above: every face then crosses cleanly or not at all
        let above = |i: u32| self.v[i as usize][2] >= z;
        let mut next: HashMap<(u32, u32), (u32, u32)> = HashMap::default();
        let mut at: HashMap<(u32, u32), [i64; 2]> = HashMap::default();
        let key = |a: u32, b: u32| (a.min(b), a.max(b));
        let point = |a: u32, b: u32, at: &mut HashMap<(u32, u32), [i64; 2]>| {
            at.entry(key(a, b)).or_insert_with(|| {
                let (p, q) = (self.v[a as usize], self.v[b as usize]);
                let t = (z - p[2]) / (q[2] - p[2]);
                flat::to_grid([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])])
            });
            key(a, b)
        };
        for &fi in faces {
            let t = self.f[fi];
            let up = t.map(above);
            if up.iter().all(|&x| x) || up.iter().all(|&x| !x) {
                continue;
            }
            // walking round the face in its own order, the segment runs from where it goes down
            // through the plane to where it comes back up: that has the solid on the left seen from
            // above for an outward face (decided by order alone, so a face almost level with the
            // plane gets it as right as any other)
            let down = (0..3).find(|&k| up[k] && !up[(k + 1) % 3]).unwrap();
            let rise = (0..3).find(|&k| !up[k] && up[(k + 1) % 3]).unwrap();
            let s = point(t[down], t[(down + 1) % 3], &mut at);
            let e = point(t[rise], t[(rise + 1) % 3], &mut at);
            if s != e {
                next.insert(s, e);
            }
        }
        // chained into rings by position (a point lying exactly on the plane ends one face's
        // segment and starts the next one's under another edge's name); an end left open (a hole
        // in the mesh) is closed straight back
        let mut out_of: HashMap<[i64; 2], Vec<[i64; 2]>> = HashMap::default();
        let mut segs: Vec<([i64; 2], [i64; 2])> = next.iter().map(|(s, e)| (at[s], at[e])).filter(|(a, b)| a != b).collect();
        segs.sort_unstable();
        for &(a, b) in &segs {
            out_of.entry(a).or_default().push(b);
        }
        let mut rings: Vec<flat::Ring> = Vec::new();
        for &(a, _) in &segs {
            while out_of.get(&a).is_some_and(|v| !v.is_empty()) {
                let mut ring = vec![a];
                let mut p = a;
                while let Some(q) = out_of.get_mut(&p).and_then(|v| v.pop()) {
                    if q == a {
                        break;
                    }
                    ring.push(q);
                    p = q;
                }
                if ring.len() >= 3 {
                    rings.push(ring);
                }
            }
        }
        flat::fill(&rings, flat::Fill::NonZero)
    }

    /// Layer `i`'s region (layers `layer` mm thick from the bottom): what the mesh fills just above
    /// the layer's bottom or just below its top, snapped to the grid. Taking both, not the middle,
    /// means two layers both hold what crosses the height between them, so a steep thin wall comes
    /// out as layers that overlap, never as ones meeting only along an edge (a joint with no
    /// thickness); slopes come out up to a layer's height fuller. `active`/`from`: the sweep's
    /// state (layers in order from the bottom).
    fn layer(&self, i: usize, layer: f64, active: &mut Vec<usize>, from: &mut usize) -> Vec<flat::Shape> {
        let d = layer * 1e-3;
        let mut rings: Vec<flat::Ring> = Vec::new();
        for z in [self.lo + i as f64 * layer + d, self.lo + (i + 1) as f64 * layer - d] {
            self.reaching(z, active, from);
            rings.extend(self.region(z, active).into_iter().flatten());
        }
        snapped(&flat::fill(&rings, flat::Fill::NonZero))
    }

    /// The faces reaching height `z`, from `from` in the sorted order on (an active list kept by
    /// the caller as it sweeps up).
    fn reaching(&self, z: f64, active: &mut Vec<usize>, from: &mut usize) {
        while *from < self.order.len() {
            let fi = self.order[*from];
            let lo = self.f[fi].iter().map(|&i| self.v[i as usize][2]).fold(f64::INFINITY, f64::min);
            if lo > z {
                break;
            }
            active.push(fi);
            *from += 1;
        }
        active.retain(|&fi| self.f[fi].iter().any(|&i| self.v[i as usize][2] >= z));
    }
}

fn layers_of(sw: &Sweep, layer: f64) -> usize {
    (((sw.hi - sw.lo) / layer).ceil() as usize).max(1)
}

/// What rebuilding `m` at `layer` mm would make: layers, triangles (from a sample of up to 40
/// layers: about two per outline point on each side wall, more where layers change), memory.
pub fn estimate(m: &Mesh, layer: f64) -> Result<Estimate, String> {
    if !(layer > 0.0) {
        return Err("the layer height must be more than 0".into());
    }
    let sw = Sweep::new(m);
    let n = layers_of(&sw, layer);
    let samples = n.min(40);
    let (mut points, mut active, mut from) = (0usize, Vec::new(), 0usize);
    for s in 0..samples {
        let i = if samples == 1 { 0 } else { s * (n - 1) / (samples - 1) };
        points += sw.layer(i, layer, &mut active, &mut from).iter().flatten().map(Vec::len).sum::<usize>();
    }
    let per_layer = points as f64 / samples as f64;
    // walls (2 triangles per outline point per layer; runs of equal layers make fewer) and the
    // steps between layers: 1.4 to 4.1 per point per layer on the PiBox parts, measured (the
    // high end, so a warning comes early rather than late)
    let triangles = (n as f64 * per_layer * 4.0 + per_layer * 4.0) as usize;
    Ok(Estimate { layers: n, triangles, bytes: triangles * 120 })
}

/// `m` rebuilt from layers `layer` mm thick (see the module notes). `step(fraction, detail)`.
pub fn rebuild(m: &Mesh, layer: f64, step: &dyn Fn(f64, Option<&str>)) -> Result<Mesh, String> {
    if !(layer > 0.0) {
        return Err("the layer height must be more than 0".into());
    }
    let sw = Sweep::new(m);
    if sw.f.is_empty() {
        return Err("there is nothing to slice".into());
    }
    let n = layers_of(&sw, layer);
    // each layer's region, runs of equal ones together: (first layer, layers, region)
    let mut runs: Vec<(usize, usize, Vec<flat::Shape>)> = Vec::new();
    let (mut active, mut from) = (Vec::new(), 0usize);
    for i in 0..n {
        if i % 50 == 0 {
            step(0.6 * i as f64 / n as f64, Some(&format!("Slicing layer {} of {}", i + 1, n)));
        }
        let mut region = sw.layer(i, layer, &mut active, &mut from);
        region.sort();
        match runs.last_mut() {
            Some((_, count, r)) if *r == region => *count += 1,
            _ => runs.push((i, 1, region)),
        }
    }
    // each run a prism; empty runs (gaps between parts) skipped
    let total = runs.len();
    let mut prisms: Vec<Manifold> = Vec::new();
    for (k, (first, count, region)) in runs.into_iter().enumerate() {
        if k % 50 == 0 {
            step(0.6 + 0.2 * k as f64 / total as f64, Some(&format!("Building block {} of {}", k + 1, total)));
        }
        if region.is_empty() {
            continue;
        }
        // the block's heights from the layer numbers, the same way for every block, so one block's
        // top is exactly the next one's bottom
        let (z0, z1) = (sw.lo + first as f64 * layer, sw.lo + (first + count) as f64 * layer);
        let prism = block(&region, z0, z1)?;
        if prism.status() != Error::NoError {
            return Err(format!("a block could not be built: {:?}", prism.status()));
        }
        if !prism.is_empty() {
            prisms.push(prism);
        }
    }
    if prisms.is_empty() {
        return Err("the slices are empty: the mesh encloses nothing".into());
    }
    // the stack unioned pairwise, so no step copies the whole growing result (a tree, not a chain)
    let rounds = (prisms.len() as f64).log2().ceil().max(1.0);
    let mut round = 0.0;
    while prisms.len() > 1 {
        step(0.8 + 0.2 * round / rounds, Some(&format!("Joining {} blocks", prisms.len())));
        let mut next = Vec::with_capacity(prisms.len() / 2 + 1);
        let mut it = prisms.into_iter();
        while let Some(a) = it.next() {
            match it.next() {
                Some(b) => next.push(Manifold::batch_boolean(&[a, b], OpType::Add)),
                None => next.push(a),
            }
        }
        prisms = next;
        round += 1.0;
    }
    let out = prisms.pop().unwrap();
    if out.status() != Error::NoError {
        return Err(format!("the layers could not be joined: {:?}", out.status()));
    }
    step(1.0, Some("Rebuilt"));
    Ok(crate::manifold_ops::export(&out, &m.name))
}

/// The grid every layer's outline is snapped to, in mm: outlines that nearly coincide from layer
/// to layer (a wall a fraction of a micrometre off its neighbour's, as rounding leaves them) then
/// coincide exactly, which Manifold decides cleanly; nearer than this they would be slivers.
pub const XY_GRID: f64 = 0.001;

/// `region` with every point on the XY grid, filled again (what snapping squeezed to nothing goes).
fn snapped(region: &[flat::Shape]) -> Vec<flat::Shape> {
    let g = (XY_GRID * flat::SCALE) as i64;
    let rings: Vec<flat::Ring> = region.iter().flatten().map(|r| {
        let mut ring: flat::Ring = r.iter().map(|p| [(p[0] as f64 / g as f64).round() as i64 * g, (p[1] as f64 / g as f64).round() as i64 * g]).collect();
        ring.dedup();
        while ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        ring
    }).filter(|r| r.len() >= 3).collect();
    // what snapping squeezed to almost nothing goes: shapes on average narrower than two grid
    // steps (twice the area over the perimeter), and holes that narrow are closed
    let narrow = |r: &flat::Ring| {
        let n = r.len();
        let (mut twice, mut around) = (0.0f64, 0.0f64);
        for i in 0..n {
            let (p, q) = (r[i], r[(i + 1) % n]);
            twice += (p[0] as f64) * (q[1] as f64) - (q[0] as f64) * (p[1] as f64);
            around += (((q[0] - p[0]) as f64).powi(2) + ((q[1] - p[1]) as f64).powi(2)).sqrt();
        }
        twice.abs() / around.max(1.0) < 2.0 * g as f64
    };
    flat::fill(&rings, flat::Fill::NonZero)
        .into_iter()
        .filter(|shape| !narrow(&shape[0]))
        .map(|shape| shape.into_iter().enumerate().filter(|(k, r)| *k == 0 || !narrow(r)).map(|(_, r)| r).collect())
        .collect()
}

/// A block standing from `z0` to `z1` on `region` (shapes on the grid): each shape's caps
/// triangulated, a wall on every ring edge; one closed solid, read by Manifold.
fn block(region: &[flat::Shape], z0: f64, z1: f64) -> Result<Manifold, String> {
    let mut v: Vec<f64> = Vec::new();
    let mut f: Vec<u32> = Vec::new();
    for shape in region {
        // the outline anticlockwise and its holes clockwise (seen from above), whatever came in
        let rings: Vec<Vec<[f64; 2]>> = shape.iter().enumerate().map(|(k, r)| {
            let mut ring: Vec<[f64; 2]> = r.iter().map(|&p| flat::from_grid(p)).collect();
            let twice: f64 = (0..ring.len()).map(|i| { let (p, q) = (ring[i], ring[(i + 1) % ring.len()]); p[0] * q[1] - q[0] * p[1] }).sum();
            if (k == 0) != (twice > 0.0) {
                ring.reverse();
            }
            ring
        }).collect();
        let n: usize = rings.iter().map(Vec::len).sum();
        let base = (v.len() / 3) as u32;
        // the points twice: bottom then top
        for z in [z0, z1] {
            for p in rings.iter().flatten() {
                v.extend_from_slice(&[p[0], p[1], z]);
            }
        }
        // (Manifold's triangulator: always the whole face, edges matching the rings, even where
        // a hole touches the outline at a corner)
        let polys: Vec<Vec<manifold::linalg::Vec2>> = rings.iter().map(|r| r.iter().map(|p| manifold::linalg::Vec2::new(p[0], p[1])).collect()).collect();
        let caps: Vec<[u32; 3]> = manifold::polygon::triangulate(&polys, 1e-9, false).iter().map(|t| [t.x as u32, t.y as u32, t.z as u32]).collect();
        for t in &caps {
            f.extend_from_slice(&[base + t[0], base + t[2], base + t[1]]);   // bottom, facing down
            f.extend_from_slice(&[base + n as u32 + t[0], base + n as u32 + t[1], base + n as u32 + t[2]]);   // top, facing up
        }
        // walls: outer rings run anticlockwise and holes clockwise, so each faces out
        let mut at = 0u32;
        for r in &rings {
            let k = r.len() as u32;
            for i in 0..k {
                let (a, b) = (base + at + i, base + at + (i + 1) % k);
                let (ta, tb) = (a + n as u32, b + n as u32);
                f.extend_from_slice(&[a, b, tb, a, tb, ta]);
            }
            at += k;
        }
    }
    let mesh = MeshGLP::<f64, u32> { num_prop: 3, vert_properties: v, tri_verts: f, ..Default::default() };
    let m = Manifold::from_mesh_glp(&mesh);
    match m.status() {
        Error::NoError => Ok(m),
        e => Err(format!("a block could not be built: {e:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lo: f64, hi: f64) -> Vec<flat::Shape> {
        let g = |x: f64, y: f64| flat::to_grid([x, y]);
        vec![vec![vec![g(lo, lo), g(hi, lo), g(hi, hi), g(lo, hi)]]]
    }

    #[test]
    fn caps_tile_a_non_convex_outline() {
        // an L: 10 x 10 less its top-right 6 x 6 (area 64)
        let g = |x: f64, y: f64| flat::to_grid([x, y]);
        let l = vec![vec![vec![g(0.0, 0.0), g(10.0, 0.0), g(10.0, 4.0), g(4.0, 4.0), g(4.0, 10.0), g(0.0, 10.0)]]];
        let b = block(&l, 0.0, 1.0).unwrap();
        let m = crate::manifold_ops::export(&b, "");
        assert!((crate::boolean::signed_volume(&m) - 64.0).abs() < 1e-9, "{}", crate::boolean::signed_volume(&m));
    }

    #[test]
    fn caps_tile_a_bracket() {
        // a real layer of a mounting bracket (grid units): a thin C with small jogs
        let r: flat::Ring = vec![[-48600000, 67784000], [-48600000, 64230000], [43340000, 64230000], [43340000, 20054000], [43299000, 20054000], [43299000, -57839000], [43271000, -57839000], [43271000, -64227000], [-48585000, -64227000], [-48585000, -67492000], [45720000, -67492000], [45720000, 67784000]];
        let n = r.len();
        let area: f64 = (0..n).map(|i| { let (p, q) = (r[i], r[(i + 1) % n]); (p[0] as f64) * (q[1] as f64) - (q[0] as f64) * (p[1] as f64) }).sum::<f64>().abs() / 2.0 / 1e12;
        let b = block(&vec![vec![r]], 0.0, 1.0).unwrap();
        let m = crate::manifold_ops::export(&b, "");
        assert!((crate::boolean::signed_volume(&m) - area).abs() < 1e-6, "{} vs {area}", crate::boolean::signed_volume(&m));
    }

    #[test]
    fn blocks_resting_on_each_other_merge() {
        let a = block(&square(0.0, 10.0), 0.0, 1.0).unwrap();
        let b = block(&square(2.0, 8.0), 1.0, 2.0).unwrap();
        let u = Manifold::batch_boolean(&[a, b], OpType::Add);
        let m = crate::manifold_ops::export(&u, "");
        let d = check::diagnose(&m.v, &m.f, None);
        assert!(d.valid() && d.shells == 1, "{d:?}");
        assert!((crate::boolean::signed_volume(&m) - 136.0).abs() < 1e-9, "{}", crate::boolean::signed_volume(&m));
    }
}
