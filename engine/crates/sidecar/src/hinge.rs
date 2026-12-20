//! Folding hinges (see docs/folding-hinges): finding the walls that meet along a picked edge.

use crate::store::{Mesh, P3};

/// The stretch of the edge `a`-`b` that runs alongside `m`, within `tol` of its surface: the
/// longest unbroken run, as fractions (t0, t1) of the way from a to b, and the nearest `m` comes
/// to that run. None when no stretch of it does. A wall standing against another wall's inside
/// face is a wall's thickness from that wall's outside corner edge, so `tol` is about that.
/// The edge is sampled every quarter millimetre (at most 4000 samples) against the triangles
/// near it.
pub fn shared_run(m: &Mesh, a: P3, b: P3, tol: f64) -> Option<(f64, f64, f64)> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= 0.0 {
        return None;
    }
    let (lo, hi) = ((0..3).map(|k| a[k].min(b[k]) - tol).collect::<Vec<_>>(), (0..3).map(|k| a[k].max(b[k]) + tol).collect::<Vec<_>>());
    // only triangles whose box meets the edge's box can be within tol of it
    let near: Vec<[P3; 3]> = m.f.iter().map(|t| t.map(|i| m.v[i as usize])).filter(|t| {
        (0..3).all(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) <= hi[k] && t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) >= lo[k])
    }).collect();
    if near.is_empty() {
        return None;
    }
    let n = ((len / 0.25).ceil() as usize).clamp(8, 4000);
    let step = len / n as f64;
    let u = [d[0] / len, d[1] / len, d[2] / len];
    // the nearest `m` comes to each sample, counting only surface straight across from it (no
    // further along the edge than a sample step): past the end of a wall its corner is near, but
    // not beside the edge
    let beside = |s: f64, reach: f64| -> f64 {
        let p = [a[0] + d[0] * s, a[1] + d[1] * s, a[2] + d[2] * s];
        near.iter().filter_map(|t| {
            let q = closest_on_triangle(p, t[0], t[1], t[2]);
            let w = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let along = w[0] * u[0] + w[1] * u[1] + w[2] * u[2];
            (along.abs() <= reach).then(|| w[0] * w[0] + w[1] * w[1] + w[2] * w[2])
        }).fold(f64::INFINITY, f64::min).sqrt()
    };
    let dist: Vec<f64> = (0..=n).map(|i| beside(i as f64 / n as f64, step + 1e-9)).collect();
    let on: Vec<bool> = dist.iter().map(|&x| x <= tol).collect();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i <= n {
        if !on[i] {
            i += 1;
            continue;
        }
        let j0 = i;
        while i <= n && on[i] {
            i += 1;
        }
        if best.map_or(true, |(b0, b1)| i - 1 - j0 > b1 - b0) {
            best = Some((j0, i - 1));
        }
    }
    // each end of the run found exactly: halve the step between its last sample beside the wall
    // and the first one not, counting only surface square across from the point
    let exact = 1e-9 * len.max(1.0);
    let end = |inside: usize, outside: usize| -> f64 {
        // the coarse samples allow a step's slack: step back in until a sample is square beside it
        let back = |k: usize| if outside > inside { k - 1 } else { k + 1 };
        let (mut inside, mut outside) = (inside, outside);
        for _ in 0..4 {
            if beside(inside as f64 / n as f64, exact) <= tol || inside == 0 || inside == n {
                break;
            }
            outside = inside;
            inside = back(inside);
        }
        let (mut i, mut o) = (inside as f64 / n as f64, outside as f64 / n as f64);
        for _ in 0..40 {
            let m = 0.5 * (i + o);
            if beside(m, exact) <= tol { i = m } else { o = m }
        }
        i
    };
    best.filter(|(b0, b1)| b1 > b0).map(|(b0, b1)| {
        let gap = dist[b0..=b1].iter().copied().fold(f64::INFINITY, f64::min);
        let t0 = if b0 > 0 { end(b0, b0 - 1) } else { 0.0 };
        let t1 = if b1 < n { end(b1, b1 + 1) } else { 1.0 };
        (t0, t1, gap)
    })
}

/// The point of triangle a b c nearest p (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(p: P3, a: P3, b: P3, c: P3) -> P3 {
    let sub = |x: P3, y: P3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: P3, y: P3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let along = |o: P3, d: P3, s: f64| [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s];
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return along(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return along(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return along(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        return a;
    }
    let (v, w) = (vb / denom, vc / denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
}

// --- making the hinge --------------------------------------------------------------------------

/// Hinge settings, in millimetres. `knuckle` and `count` are worked out when None.
#[derive(Clone, Debug)]
pub struct Spec {
    /// Diameter of the rod or filament pushed through.
    pub pin: f64,
    /// Added to the pin's diameter for its hole.
    pub pin_clearance: f64,
    /// Outer diameter of the knuckles.
    pub knuckle: Option<f64>,
    /// Number of knuckles (odd; the first wall takes both ends).
    pub count: Option<usize>,
    /// Gap between neighbouring knuckles.
    pub gap: f64,
    /// Gap round the other wall's knuckles.
    pub clearance: f64,
}

impl Default for Spec {
    fn default() -> Self {
        Spec { pin: 1.75, pin_clearance: 0.25, knuckle: None, count: None, gap: 0.4, clearance: 0.4 }
    }
}

/// A made hinge: the two walls with their knuckles, and where the hinge is.
#[derive(Clone)]
pub struct Made {
    pub a: Mesh,
    pub b: Mesh,
    /// A point on the axis and its direction (unit).
    pub point: P3,
    pub dir: P3,
    /// The hinge runs from `from` to `to` along the axis, measured from `point`.
    pub from: f64,
    pub to: f64,
    /// Angle between the walls as they stand (degrees), and the knuckles chosen.
    pub angle: f64,
    pub knuckle: f64,
    pub count: usize,
    /// Turning B about `dir` by +`open` degrees lays it flat, in line with A (right-hand rule).
    pub open: f64,
}

type V2 = [f64; 2];

fn sub3(a: P3, b: P3) -> P3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn dot3(a: P3, b: P3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross3(a: P3, b: P3) -> P3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit3(a: P3) -> P3 { let l = dot3(a, a).sqrt(); [a[0] / l, a[1] / l, a[2] / l] }

/// A wall seen end on (across the axis): the strip it lies in, from its outline in that view.
struct Strip {
    /// Unit normal across the wall (its thickness direction) and the wall's extent along it.
    n: V2,
    lo: f64,
    hi: f64,
    /// The outline (convex) and its middle.
    outline: Vec<V2>,
    middle: V2,
}

fn strip(pts: &[V2], what: &str) -> Result<Strip, String> {
    let outline = forms::shapes::convex_hull_2d(pts).map_err(|_| format!("{what} is flat when seen along the edge"))?;
    // the thinnest way across the outline is the wall's thickness (rotating calipers over its edges)
    let mut best: Option<(f64, V2)> = None;
    for i in 0..outline.len() {
        let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
        let e = [q[0] - p[0], q[1] - p[1]];
        let l = (e[0] * e[0] + e[1] * e[1]).sqrt();
        if l == 0.0 {
            continue;
        }
        let n = [-e[1] / l, e[0] / l];
        let w = outline.iter().map(|r| ((r[0] - p[0]) * n[0] + (r[1] - p[1]) * n[1]).abs()).fold(0.0, f64::max);
        if best.map_or(true, |(bw, _)| w < bw) {
            best = Some((w, n));
        }
    }
    let (_, n) = best.ok_or_else(|| format!("{what} has no width when seen along the edge"))?;
    let along: Vec<f64> = outline.iter().map(|r| r[0] * n[0] + r[1] * n[1]).collect();
    let (lo, hi) = (along.iter().copied().fold(f64::INFINITY, f64::min), along.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let middle = [outline.iter().map(|r| r[0]).sum::<f64>() / outline.len() as f64, outline.iter().map(|r| r[1]).sum::<f64>() / outline.len() as f64];
    Ok(Strip { n, lo, hi, outline, middle })
}

/// Distance from `p` to the convex `outline` (0 inside).
fn to_outline(p: V2, outline: &[V2]) -> f64 {
    let mut inside = true;
    let mut best = f64::INFINITY;
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let w = [p[0] - a[0], p[1] - a[1]];
        if e[0] * w[1] - e[1] * w[0] < 0.0 {
            inside = false;
        }
        let l2 = e[0] * e[0] + e[1] * e[1];
        let t = if l2 > 0.0 { ((w[0] * e[0] + w[1] * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min(((w[0] - t * e[0]).powi(2) + (w[1] - t * e[1]).powi(2)).sqrt());
    }
    if inside { 0.0 } else { best }
}

/// A round bar along the axis from `s0` to `s1`, `sides`-sided. `outside`: the polygon's flats
/// are at radius `r` (so it holds the whole circle: for holes and clearances); otherwise its
/// corners are (it stays inside the circle: for knuckles).
fn bar(point: P3, dir: P3, e1: P3, e2: P3, centre: V2, r: f64, s0: f64, s1: f64, outside: bool) -> Result<Mesh, String> {
    const SIDES: usize = 64;
    let rr = if outside { r / (std::f64::consts::PI / SIDES as f64).cos() } else { r };
    let mut pts = Vec::with_capacity(2 * SIDES);
    for s in [s0, s1] {
        for k in 0..SIDES {
            let t = 2.0 * std::f64::consts::PI * k as f64 / SIDES as f64;
            let (x, y) = (centre[0] + rr * t.cos(), centre[1] + rr * t.sin());
            pts.push([0, 1, 2].map(|i| point[i] + dir[i] * s + e1[i] * x + e2[i] * y));
        }
    }
    let m = forms::shapes::convex_hull(&pts, "")?;
    Ok(Mesh::new(m.v, m.f, ""))
}

/// The hinge between walls `a` and `b` along the edge `edge_a`-`edge_b` (picked on either wall):
/// knuckles round an axis through the middle of the corner where the walls cross, alternating
/// between the walls (A takes both ends), each wall cut back round the other's knuckles so B can
/// swing from where it stands to flat, and the pin hole through them all.
pub fn make(a: &Mesh, b: &Mesh, edge_a: P3, edge_b: P3, spec: &Spec, names: (&str, &str)) -> Result<Made, String> {
    let dir = unit3(sub3(edge_b, edge_a));
    let len = dot3(sub3(edge_b, edge_a), dir);
    // the stretch both walls share: B beside the edge (within a wall's reach) and A on it or beside it
    let (tb0, tb1, _) = shared_run(b, edge_a, edge_b, 10.0).ok_or_else(|| format!("{} doesn't lie along that edge", names.1))?;
    let (ta0, ta1, _) = shared_run(a, edge_a, edge_b, 10.0).ok_or_else(|| format!("{} doesn't lie along that edge", names.0))?;
    let (t0, t1) = (ta0.max(tb0), ta1.min(tb1));
    if t1 <= t0 {
        return Err("the two walls don't share any of that edge".into());
    }
    let (from, to) = (t0 * len, t1 * len);
    // the view along the axis: e1, e2 across it, measured from edge_a
    let seed = if dir[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let e1 = unit3(cross3(dir, seed));
    let e2 = cross3(dir, e1);
    let view = |m: &Mesh| -> Vec<V2> {
        m.v.iter().filter_map(|p| {
            let w = sub3(*p, edge_a);
            let s = dot3(w, dir);
            // only the part of the wall level with the hinge
            (s >= from - 1e-6 && s <= to + 1e-6).then(|| [dot3(w, e1), dot3(w, e2)])
        }).collect()
    };
    let (sa, sb) = (strip(&view(a), names.0)?, strip(&view(b), names.1)?);
    // the axis: the middle of the block where the two walls' strips cross
    let det = sa.n[0] * sb.n[1] - sa.n[1] * sb.n[0];
    if det.abs() < (5f64).to_radians().sin() {
        return Err(format!("{} and {} are (nearly) parallel: a hinge needs walls meeting at an angle", names.0, names.1));
    }
    let (ma, mb) = (0.5 * (sa.lo + sa.hi), 0.5 * (sb.lo + sb.hi));
    let centre = [(ma * sb.n[1] - mb * sa.n[1]) / det, (sa.n[0] * mb - sb.n[0] * ma) / det];
    // each wall runs away from the corner along its strip, towards its middle
    let leaf = |s: &Strip| -> V2 {
        let v = [-s.n[1], s.n[0]];
        if (s.middle[0] - centre[0]) * v[0] + (s.middle[1] - centre[1]) * v[1] >= 0.0 { v } else { [-v[0], -v[1]] }
    };
    let (va, vb) = (leaf(&sa), leaf(&sb));
    let angle = (va[0] * vb[0] + va[1] * vb[1]).clamp(-1.0, 1.0).acos().to_degrees();
    if angle > 175.0 {
        return Err("the walls are already flat, in line with each other".into());
    }
    // the knuckles: big enough round the pin, to reach into both walls, and to take in the whole
    // corner block (so nothing of either wall is left inside the other's swing)
    let half_diag = {
        let (ta, tb) = ((sa.hi - sa.lo) / 2.0, (sb.hi - sb.lo) / 2.0);
        // corners of the parallelogram the strips make, from its middle
        let (ua, ub) = ([sb.n[1] / det, -sb.n[0] / det], [-sa.n[1] / det, sa.n[0] / det]);
        [[1.0, 1.0], [1.0, -1.0]].iter().map(|[i, j]| {
            let x = i * ta * ua[0] + j * tb * ub[0];
            let y = i * ta * ua[1] + j * tb * ub[1];
            (x * x + y * y).sqrt()
        }).fold(0.0, f64::max)
    };
    let reach = to_outline(centre, &sa.outline).max(to_outline(centre, &sb.outline));
    let hole = spec.pin + spec.pin_clearance;
    let need = (hole / 2.0 + 1.2).max(reach + 0.8).max(half_diag);
    let r = match spec.knuckle {
        Some(d) if d / 2.0 + 1e-9 < need => {
            return Err(format!("the knuckles need to be at least {:.2} mm across for these walls and pin", 2.0 * need));
        }
        Some(d) => d / 2.0,
        None => need.max((spec.pin / 2.0) + 1.6),
    };
    if spec.pin <= 0.0 || spec.gap < 0.0 || spec.clearance < 0.0 {
        return Err("the pin must be thicker than 0 and the gaps can't be negative".into());
    }
    let length = to - from;
    let count = match spec.count {
        Some(n) => {
            if n < 3 || n % 2 == 0 {
                return Err("the number of knuckles must be odd, 3 or more".into());
            }
            n
        }
        None => {
            let n = ((length / 10.0).round() as usize).max(3);
            if n % 2 == 0 { n + 1 } else { n }
        }
    };
    if length / count as f64 <= spec.gap + 1.0 {
        return Err(format!("the shared edge ({length:.1} mm) is too short for {count} knuckles: use fewer or a smaller gap"));
    }
    // the knuckles and the cuts round them
    let seg = |i: usize| from + length * i as f64 / count as f64;
    let (mut knuck_a, mut knuck_b, mut cut_a, mut cut_b) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..count {
        let (s0, s1) = (seg(i), seg(i + 1));
        let k0 = if i > 0 { s0 + spec.gap / 2.0 } else { s0 };
        let k1 = if i + 1 < count { s1 - spec.gap / 2.0 } else { s1 };
        let knuckle = bar(edge_a, dir, e1, e2, centre, r, k0, k1, false)?;
        let cut = bar(edge_a, dir, e1, e2, centre, r + spec.clearance, s0, s1, true)?;
        if i % 2 == 0 {
            knuck_a.push(knuckle);
            cut_b.push(cut);
        } else {
            knuck_b.push(knuckle);
            cut_a.push(cut);
        }
    }
    let pin = bar(edge_a, dir, e1, e2, centre, hole / 2.0, from - 1.0, to + 1.0, true)?;
    cut_a.push(pin.clone());
    cut_b.push(pin);
    use crate::boolean::Op;
    use crate::manifold_ops::boolean;
    let a2 = boolean(&[boolean(&[a.clone()], &knuck_a, Op::Union, names.0)?], &cut_a, Op::Subtract, names.0)?;
    let b2 = boolean(&[boolean(&[b.clone()], &knuck_b, Op::Union, names.1)?], &cut_b, Op::Subtract, names.1)?;
    // which way B turns to lie flat: away from A, opening the corner
    let turn = |v: V2, deg: f64| { let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin()); [c * v[0] - s * v[1], s * v[0] + c * v[1]] };
    let opened = |deg: f64| { let w = turn(vb, deg); (va[0] * w[0] + va[1] * w[1]).clamp(-1.0, 1.0).acos().to_degrees() };
    let open = if opened(1.0) > angle { 180.0 - angle } else { -(180.0 - angle) };
    let point = [0, 1, 2].map(|i| edge_a[i] + e1[i] * centre[0] + e2[i] * centre[1]);
    Ok(Made { a: a2, b: b2, point, dir, from, to, angle, knuckle: 2.0 * r, count, open })
}
