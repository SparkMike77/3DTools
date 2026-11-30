//! 2D shapes: resolving outlines under a fill rule, booleans and offsets, and triangulating faces.
//!
//! Everything works on a 1 nm integer grid (coordinates in millimetres times 1e6), as the Python
//! code did with Clipper, so results land exactly on that grid and the 3D meshers built on them
//! can match points exactly. Booleans and offsets are i_overlay's (MIT / Apache 2.0, its 64-bit
//! integer engine); triangulation is the `earcut` crate's (MIT or Apache 2.0), a port of Mapbox's earcut (ISC)
//! that gives the same triangles as the C++ earcut.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::{IntOverlayOptions, Overlay, ShapeType};
use i_overlay::core::solver::Solver;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::arc::ArcOptions;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};

/// Grid units per millimetre.
pub const SCALE: f64 = 1e6;

/// A closed ring on the grid (no repeated closing point).
pub type Ring = Vec<[i64; 2]>;
/// An outer ring (anticlockwise) and its holes (clockwise).
pub type Shape = Vec<Ring>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    Subtract,
    Intersect,
}

pub fn to_grid(p: [f64; 2]) -> [i64; 2] {
    [(p[0] * SCALE).round() as i64, (p[1] * SCALE).round() as i64]
}

pub fn from_grid(p: [i64; 2]) -> [f64; 2] {
    [p[0] as f64 / SCALE, p[1] as f64 / SCALE]
}

fn contour(r: &Ring) -> Vec<IntPoint<i64>> {
    r.iter().map(|p| IntPoint::new(p[0], p[1])).collect()
}

fn shapes_out(found: Vec<Vec<Vec<IntPoint<i64>>>>) -> Vec<Shape> {
    found
        .into_iter()
        .map(|s| s.into_iter().map(|c| c.into_iter().map(|p| [p.x, p.y]).collect::<Ring>()).filter(|r| r.len() >= 3).collect::<Shape>())
        .filter(|s: &Shape| !s.is_empty())
        .collect()
}

fn rule(f: Fill) -> FillRule {
    match f {
        Fill::NonZero => FillRule::NonZero,
        Fill::EvenOdd => FillRule::EvenOdd,
    }
}

/// An overlay whose results are simple rings (OGC-valid): shapes that touch at a point come out
/// as separate shapes, never as one ring passing through the point twice (Clipper's
/// "strictly simple"), so no face ever gets a repeated corner.
fn overlay(capacity: usize) -> Overlay<i64> {
    Overlay::new_custom(capacity, IntOverlayOptions::ogc(), Solver::default())
}

/// The area `rings` fill under a fill rule, as disjoint shapes.
pub fn fill(rings: &[Ring], fill: Fill) -> Vec<Shape> {
    let mut ov = overlay(rings.iter().map(Vec::len).sum());
    for r in rings.iter().filter(|r| r.len() >= 3) {
        ov.add_contour(&contour(r), ShapeType::Subject);
    }
    shapes_out(ov.overlay(OverlayRule::Subject, rule(fill)))
}

/// Union, difference (a minus b) or intersection of two sets of rings (each filled non-zero).
pub fn boolean(a: &[Ring], b: &[Ring], op: Op) -> Vec<Shape> {
    let mut ov = overlay(a.iter().chain(b).map(Vec::len).sum());
    for r in a.iter().filter(|r| r.len() >= 3) {
        ov.add_contour(&contour(r), ShapeType::Subject);
    }
    for r in b.iter().filter(|r| r.len() >= 3) {
        ov.add_contour(&contour(r), ShapeType::Clip);
    }
    let rule_op = match op {
        Op::Union => OverlayRule::Union,
        Op::Subtract => OverlayRule::Difference,
        Op::Intersect => OverlayRule::Intersect,
    };
    shapes_out(ov.overlay(rule_op, FillRule::NonZero))
}

/// Shapes grown by `delta` grid units (shrunk when negative), with round corners where they grow
/// (arcs within `arc_tol` grid units of round). The input is resolved non-zero first, so its rings
/// may overlap or run either way.
pub fn offset(rings: &[Ring], delta: i64, arc_tol: f64) -> Result<Vec<Shape>, String> {
    let shapes = fill(rings, Fill::NonZero);
    if delta == 0 || shapes.is_empty() {
        return Ok(shapes);
    }
    // the largest angle per arc step that stays within arc_tol of a circle of radius |delta|
    let r = (delta.unsigned_abs() as f64).max(1.0);
    let step = 2.0 * (1.0 - (arc_tol / r).min(1.0)).acos();
    let step = step.clamp(ArcOptions::MIN_STEP.to_radians(), ArcOptions::MAX_STEP.to_radians());
    let max_step = Angle::from_radians(step).unwrap_or(ArcOptions::MIN_STEP);
    let arcs = ArcOptions { max_step, rotation_precision: 32 };
    let style = IntOutlineStyle::new(delta).line_join(IntLineJoin::Round(arcs));
    let input: Vec<Vec<Vec<IntPoint<i64>>>> = shapes.iter().map(|s| s.iter().map(contour).collect()).collect();
    let out = input.outline(&style).map_err(|e| format!("offset failed: {e:?}"))?;
    // Where an arc meets a straight edge the outline can get two points a hair apart; within the
    // arc tolerance they are one (and a pair under a micron apart makes slivers downstream).
    let gap = (arc_tol / 4.0).max(1.0);
    let rings: Vec<Ring> = shapes_out(out).into_iter().flatten().map(|r| thin(r, gap)).filter(|r| r.len() >= 3).collect();
    // resolved once more, so the result has the same simple rings as every other result
    Ok(fill(&rings, Fill::NonZero))
}

/// The ring without points closer than `gap` to the point kept before them.
fn thin(r: Ring, gap: f64) -> Ring {
    let close = |a: [i64; 2], b: [i64; 2]| (((a[0] - b[0]) as f64).powi(2) + ((a[1] - b[1]) as f64).powi(2)).sqrt() < gap;
    let mut out: Ring = Vec::with_capacity(r.len());
    for p in r {
        if out.last().is_none_or(|&l| !close(l, p)) {
            out.push(p);
        }
    }
    while out.len() > 3 && close(out[0], *out.last().unwrap()) {
        out.pop();
    }
    out
}

fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    robust::orient2d(robust::Coord { x: a[0], y: a[1] }, robust::Coord { x: b[0], y: b[1] }, robust::Coord { x: c[0], y: c[1] })
}

/// Triangles filling a face: an outer ring (anticlockwise) and its holes (clockwise), in
/// millimetres. Indices run over the rings' points in order (outer first); every point is used
/// and every triangle is anticlockwise. Points lying straight between their neighbours are left
/// out of the ear clipping (they make slivers there) and fanned back in afterwards.
pub fn triangulate(rings: &[Vec<[f64; 2]>]) -> Result<Vec<[u32; 3]>, String> {
    let tris = triangulate_core(rings)?;
    Ok(restore_left_out(rings, tris, false).expect("lenient restore always gives triangles"))
}

/// The ear clipping alone: anticlockwise triangles over the rings' corners, leaving out points
/// lying straight between their neighbours (and any earcut drops itself). `restore_left_out`
/// puts those back.
pub fn triangulate_core(rings: &[Vec<[f64; 2]>]) -> Result<Vec<[u32; 3]>, String> {
    clip(rings, true)
}

/// Plain earcut over every point (it still drops points exactly in line, and repeated ones),
/// wound anticlockwise as a whole (a sliver may come out the other way by rounding, and is left
/// so: turning it would reverse the outline's edges), for `restore_left_out` to complete. Where an outline has points
/// almost in line, earcut fans them from a corner across the face rather than joining them to
/// each other in slivers along the line.
pub fn earcut_all(rings: &[Vec<[f64; 2]>]) -> Result<Vec<[u32; 3]>, String> {
    clip(rings, false)
}

fn clip(rings: &[Vec<[f64; 2]>], skip_straight: bool) -> Result<Vec<[u32; 3]>, String> {
    let pts: Vec<[f64; 2]> = rings.iter().flatten().copied().collect();
    let mut starts = Vec::with_capacity(rings.len());
    let mut at = 0usize;
    for r in rings {
        starts.push(at);
        at += r.len();
    }
    // which points are corners (straight-through points are not; hairpin turns are)
    let mut keep = vec![true; pts.len()];
    for (k, r) in rings.iter().enumerate() {
        let n = r.len();
        if n < 4 || !skip_straight {
            continue;
        }
        let s = starts[k];
        let mut kept = n;
        for i in 0..n {
            let (a, p, c) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            let (u, v) = ([p[0] - a[0], p[1] - a[1]], [c[0] - p[0], c[1] - p[1]]);
            let scale = (u[0].abs() + u[1].abs() + v[0].abs() + v[1].abs()).powi(2);
            let straight = orient(a, p, c).abs() <= 1e-12 * scale && u[0] * v[0] + u[1] * v[1] > 0.0;
            if straight && kept > 3 {
                keep[s + i] = false;
                kept -= 1;
            }
        }
    }
    let mut coords: Vec<[f64; 2]> = Vec::new();
    let mut holes: Vec<u32> = Vec::new();
    let mut back: Vec<u32> = Vec::new(); // index in the clipped list -> index in pts
    for (k, r) in rings.iter().enumerate() {
        if k > 0 {
            holes.push(back.len() as u32);
        }
        for i in 0..r.len() {
            if keep[starts[k] + i] {
                coords.push(r[i]);
                back.push((starts[k] + i) as u32);
            }
        }
    }
    let mut idx: Vec<u32> = Vec::new();
    if coords.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
        return Err("triangulation failed: a point is not a number".into());
    }
    earcut::Earcut::new().earcut(coords.iter().copied(), &holes, &mut idx);
    let tris: Vec<[u32; 3]> = idx
        .chunks_exact(3)
        .map(|t| {
            let t = [back[t[0] as usize], back[t[1] as usize], back[t[2] as usize]];
            if skip_straight && orient(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]) < 0.0 { [t[0], t[2], t[1]] } else { t }
        })
        .collect();
    if !skip_straight {
        // earcut winds every triangle the same way: turn them all if that way is clockwise (one
        // decision for all, as single slivers' signs are only rounding)
        let total: f64 = tris.iter().map(|t| orient(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize])).sum();
        if total < 0.0 {
            return Ok(tris.into_iter().map(|t| [t[0], t[2], t[1]]).collect());
        }
    }
    Ok(tris)
}

/// `tris` (over the rings' points in order) with every point no triangle uses put back: each run
/// of such points along a ring is fanned into the triangle on the edge that skips it, from that
/// triangle's third corner. The fan keeps the way the outline runs, so a run that is not straight
/// (a point repeated, an outline doubling back) gives triangles turned the other way: they are
/// left so, as turning them would reverse the outline's edges.
///
/// `strict`: only an edge running the way the outline does takes a fan (the triangles are known
/// to be anticlockwise), and None when some point is still unused afterwards.
pub fn restore_left_out(rings: &[Vec<[f64; 2]>], mut tris: Vec<[u32; 3]>, strict: bool) -> Option<Vec<[u32; 3]>> {
    let total: usize = rings.iter().map(Vec::len).sum();
    let mut starts = Vec::with_capacity(rings.len());
    let mut at = 0usize;
    for r in rings {
        starts.push(at);
        at += r.len();
    }
    // Fan each run of left-out points into the triangle on the edge that skips them. A point is
    // left out when no triangle uses it: those set aside above, and any earcut drops itself (it
    // filters out points exactly in line with their neighbours, and repeated ones).
    let mut used = vec![false; total];
    for t in &tris {
        for &i in t {
            used[i as usize] = true;
        }
    }
    let mut runs: fixedhash::HashMap<(u32, u32), Vec<u32>> = fixedhash::HashMap::default();
    for (k, r) in rings.iter().enumerate() {
        let (s, n) = (starts[k], r.len());
        if !(0..n).any(|i| used[s + i]) {
            continue;
        }
        for i in 0..n {
            if !used[s + i] || used[s + (i + 1) % n] {
                continue;
            }
            let mut j = (i + 1) % n;
            let mut skipped = Vec::new();
            while !used[s + j] {
                skipped.push((s + j) as u32);
                j = (j + 1) % n;
            }
            runs.insert(((s + i) as u32, (s + j) as u32), skipped);
        }
    }
    if runs.is_empty() {
        return if strict && used.iter().any(|&u| !u) { None } else { Some(tris) };
    }
    let mut out = Vec::with_capacity(tris.len() + total);
    let mut done = 0usize;
    while let Some(t) = tris.pop() {
        let mut split = false;
        for e in 0..3 {
            let (a, c, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            // an outline edge appears in the triangle the way the outline runs, or the other way
            // when the ring was given the other way round
            let (chain, rev) = match (runs.get(&(a, c)), runs.get(&(c, a))) {
                (Some(r), _) => (r.clone(), false),
                (None, Some(r)) if !strict => (r.clone(), true),
                _ => continue,
            };
            let mut line = vec![a];
            if rev {
                line.extend(chain.iter().rev());
            } else {
                line.extend(chain.iter());
            }
            line.push(c);
            for w in line.windows(2) {
                tris.push([w[0], w[1], o]);
            }
            runs.remove(&if rev { (c, a) } else { (a, c) });
            done += 1;
            split = true;
            break;
        }
        if !split {
            out.push(t);
        }
    }
    let _ = done;
    if strict {
        let mut now = vec![false; total];
        for t in &out {
            for &i in t {
                now[i as usize] = true;
            }
        }
        if now.iter().any(|&u| !u) {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
