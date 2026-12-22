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
    /// Where the axis goes: through the corner, in the inside corner, or outside it.
    pub placement: Placement,
}

/// Where the hinge's axis sits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Placement {
    /// Through the middle of the corner where the walls cross; the knuckles round the corner.
    Corner,
    /// In the inside corner, the knuckles touching both inner faces.
    Inside,
    /// Outside the corner, the knuckles touching both outer faces (extended).
    Outside,
}

impl Placement {
    pub fn parse(s: &str) -> Result<Placement, String> {
        match s {
            "corner" | "" => Ok(Placement::Corner),
            "inside" => Ok(Placement::Inside),
            "outside" => Ok(Placement::Outside),
            _ => Err(format!("unknown hinge placement '{s}': corner, inside or outside")),
        }
    }
}

impl Default for Spec {
    fn default() -> Self {
        Spec { pin: 1.75, pin_clearance: 0.25, knuckle: None, count: None, gap: 0.4, clearance: 0.4, placement: Placement::Corner }
    }
}

/// A made hinge: the two walls with their knuckles, and where the hinge is (`h.point` etc.
/// reach the layout).
#[derive(Clone)]
pub struct Made {
    pub a: Mesh,
    pub b: Mesh,
    pub layout: Layout,
}

impl std::ops::Deref for Made {
    type Target = Layout;
    fn deref(&self) -> &Layout {
        &self.layout
    }
}

/// Where a hinge goes and how it is divided, worked out without making it (for the preview).
#[derive(Clone, Debug)]
pub struct Layout {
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
    /// The smallest knuckle diameter these walls and pin allow.
    pub min_knuckle: f64,
    /// Each knuckle's extent along the axis (from `point`); A has the even ones.
    pub knuckles: Vec<[f64; 2]>,
    /// What will work but is worth knowing (knuckles standing out of the walls, thin walls,
    /// fragile knuckles), to show before the hinge is made.
    pub warnings: Vec<String>,
}

/// The knuckles' extents: `count` equal segments of from..to less half the gap at inner ends.
fn extents(from: f64, to: f64, count: usize, gap: f64) -> Vec<[f64; 2]> {
    let seg = |i: usize| from + (to - from) * i as f64 / count as f64;
    (0..count).map(|i| [if i > 0 { seg(i) + gap / 2.0 } else { seg(i) }, if i + 1 < count { seg(i + 1) - gap / 2.0 } else { seg(i + 1) }]).collect()
}

/// Where the hinge would go and its knuckles, without making it: fast, for the preview.
pub fn plan(a: &Mesh, b: &Mesh, edge_a: P3, edge_b: P3, spec: &Spec, names: (&str, &str)) -> Result<Layout, String> {
    Ok(hinge(a, b, edge_a, edge_b, spec, names, false)?.0)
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

fn strip(pts: &[V2], flat: Option<(V2, f64, f64)>, what: &str) -> Result<Strip, String> {
    let outline = forms::shapes::convex_hull_2d(pts).map_err(|_| format!("{what} is flat when seen along the edge"))?;
    if let Some((n, lo, hi)) = flat {
        let middle = centroid(&outline);
        return Ok(Strip { n, lo, hi, outline, middle });
    }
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
    let middle = centroid(&outline);
    Ok(Strip { n, lo, hi, outline, middle })
}

/// The wall's broad faces seen along the axis: the direction across them (its thickness) and
/// where they lie along it. Taken from the flat faces level with the hinge that run along the
/// axis, by area, so knuckles of other hinges on the wall (round, small) don't tilt it as they
/// would its outline. None when it has no such faces.
fn broad_faces(m: &Mesh, origin: P3, dir: P3, e1: P3, e2: P3, from: f64, to: f64) -> Option<(V2, f64, f64)> {
    const BINS: usize = 720;   // quarter degrees over half a turn (a face and its back are one way)
    let mut area = vec![0.0f64; BINS];
    let mut faces: Vec<(usize, V2, f64, [V2; 3])> = Vec::new();
    for f in &m.f {
        let [p, q, r] = [m.v[f[0] as usize], m.v[f[1] as usize], m.v[f[2] as usize]];
        let s = [p, q, r].map(|x| dot3(sub3(x, origin), dir));
        if s.iter().copied().fold(f64::INFINITY, f64::min) > to + 1e-6 || s.iter().copied().fold(f64::NEG_INFINITY, f64::max) < from - 1e-6 {
            continue;
        }
        let c = cross3(sub3(q, p), sub3(r, p));
        let a2 = dot3(c, c).sqrt();
        if a2 == 0.0 || (dot3(c, dir) / a2).abs() > 0.01 {
            continue;   // not running along the axis
        }
        let mut n = [dot3(c, e1) / a2, dot3(c, e2) / a2];
        let l = (n[0] * n[0] + n[1] * n[1]).sqrt();
        n = [n[0] / l, n[1] / l];
        let mut t = n[1].atan2(n[0]);
        if t < 0.0 { t += std::f64::consts::PI; }
        if t >= std::f64::consts::PI { t -= std::f64::consts::PI; }
        if t < 0.0 || t >= std::f64::consts::PI { t = 0.0; }
        let bin = ((t / std::f64::consts::PI * BINS as f64) as usize).min(BINS - 1);
        area[bin] += a2;
        let flat = [p, q, r].map(|x| { let w = sub3(x, origin); [dot3(w, e1), dot3(w, e2)] });
        faces.push((bin, n, a2, flat));
    }
    let (best, &most) = area.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if most <= 0.0 {
        return None;
    }
    // the faces within a degree of it, averaged by area (backs turned round to face the same way)
    let near = |b: usize| { let d = (b as i64 - best as i64).rem_euclid(BINS as i64); d <= 4 || d >= BINS as i64 - 4 };
    let lead = faces.iter().find(|f| f.0 == best)?.1;
    let mut n = [0.0, 0.0];
    for (_, fnl, a2, _) in faces.iter().filter(|f| near(f.0)) {
        let sgn = if fnl[0] * lead[0] + fnl[1] * lead[1] >= 0.0 { 1.0 } else { -1.0 };
        n = [n[0] + sgn * fnl[0] * a2, n[1] + sgn * fnl[1] * a2];
    }
    let l = (n[0] * n[0] + n[1] * n[1]).sqrt();
    let n = [n[0] / l, n[1] / l];
    let along = faces.iter().filter(|f| near(f.0)).flat_map(|f| f.3.iter().map(|r| r[0] * n[0] + r[1] * n[1]).collect::<Vec<_>>());
    let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (hi - lo > 1e-6).then_some((n, lo, hi))
}

/// The middle of a polygon by area (an average of its corners leans towards wherever it has many,
/// such as the round knuckles of another hinge on the wall).
fn centroid(poly: &[V2]) -> V2 {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let w = p[0] * q[1] - q[0] * p[1];
        a += w;
        cx += (p[0] + q[0]) * w;
        cy += (p[1] + q[1]) * w;
    }
    if a.abs() < 1e-12 {
        let n = poly.len() as f64;
        return [poly.iter().map(|r| r[0]).sum::<f64>() / n, poly.iter().map(|r| r[1]).sum::<f64>() / n];
    }
    [cx / (3.0 * a), cy / (3.0 * a)]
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
    let (layout, made) = hinge(a, b, edge_a, edge_b, spec, names, true)?;
    let (a, b) = made.expect("built");
    Ok(Made { a, b, layout })
}

type Walls = Option<(Mesh, Mesh)>;

/// The hinge's layout, and (`build`) the two walls made with it.
fn hinge(a: &Mesh, b: &Mesh, edge_a: P3, edge_b: P3, spec: &Spec, names: (&str, &str), build: bool) -> Result<(Layout, Walls), String> {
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
    // the wall seen along the axis, only the part level with the hinge: each face cut to that
    // stretch (its corners inside it and where its sides cross the stretch's ends), so a big face
    // with no corner level with the hinge still counts
    let view = |m: &Mesh| -> Vec<V2> {
        let mut out = Vec::new();
        let flat = |w: P3| [dot3(w, e1), dot3(w, e2)];
        for f in &m.f {
            let w = [0, 1, 2].map(|i| sub3(m.v[f[i] as usize], edge_a));
            let s = w.map(|x| dot3(x, dir));
            for i in 0..3 {
                if s[i] >= from - 1e-6 && s[i] <= to + 1e-6 {
                    out.push(flat(w[i]));
                }
                let j = (i + 1) % 3;
                for cut in [from, to] {
                    if (s[i] - cut) * (s[j] - cut) < 0.0 {
                        let t = (cut - s[i]) / (s[j] - s[i]);
                        out.push(flat([0, 1, 2].map(|k| w[i][k] + t * (w[j][k] - w[i][k]))));
                    }
                }
            }
        }
        out
    };
    let flat = |m: &Mesh| broad_faces(m, edge_a, dir, e1, e2, from, to);
    let (sa, sb) = (strip(&view(a), flat(a), names.0)?, strip(&view(b), flat(b), names.1)?);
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
    // which way B turns to lie flat: away from A, opening the corner
    let turn = |v: V2, deg: f64| { let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin()); [c * v[0] - s * v[1], s * v[0] + c * v[1]] };
    let opened = |deg: f64| { let w = turn(vb, deg); (va[0] * w[0] + va[1] * w[1]).clamp(-1.0, 1.0).acos().to_degrees() };
    let open = if opened(1.0) > angle { 180.0 - angle } else { -(180.0 - angle) };
    if spec.placement != Placement::Corner {
        let frame = Frame { edge_a, dir, e1, e2, from, to };
        return offset_hinge(a, b, &frame, (&sa, &sb), (va, vb), angle, open, spec, names, build);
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
    let count = knuckle_count(spec, length)?;
    let point = [0, 1, 2].map(|i| edge_a[i] + e1[i] * centre[0] + e2[i] * centre[1]);
    let knuckles = extents(from, to, count, spec.gap);
    let warnings = notes(spec, (&sa, &sb), 2.0 * r, &knuckles, names);
    let layout = Layout { point, dir, from, to, angle, knuckle: 2.0 * r, count, open, min_knuckle: 2.0 * need, knuckles, warnings };
    if !build {
        return Ok((layout, None));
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
    Ok((layout, Some((a2, b2))))
}

/// How many knuckles: as asked (odd, 3 or more), or odd and about 10 mm each.
/// Walls thinner than this (mm) make a weak hinge where they join the knuckles.
const THIN_WALL: f64 = 1.2;
/// Knuckles shorter than this along the pin (mm) break easily.
const SHORT_KNUCKLE: f64 = 2.0;

/// The warnings for a hinge that can be made (see `Layout::warnings`).
fn notes(spec: &Spec, (sa, sb): (&Strip, &Strip), knuckle: f64, knuckles: &[[f64; 2]], (na, nb): (&str, &str)) -> Vec<String> {
    let mut out = Vec::new();
    for (s, name) in [(sa, na), (sb, nb)] {
        let t = s.hi - s.lo;
        if t < THIN_WALL {
            out.push(format!("{name} is only {t:.1} mm thick: the hinge will be weak where it joins it."));
        } else if spec.placement == Placement::Corner && knuckle > t + 0.05 {
            out.push(format!("The knuckles ({knuckle:.2} mm) are wider than {name} ({t:.1} mm), so on the corner they stand out past its faces."));
        }
    }
    let shortest = knuckles.iter().map(|k| k[1] - k[0]).fold(f64::INFINITY, f64::min);
    if shortest < SHORT_KNUCKLE {
        out.push(format!("Each knuckle is only {shortest:.1} mm long and could snap: use fewer knuckles."));
    }
    out
}

fn knuckle_count(spec: &Spec, length: f64) -> Result<usize, String> {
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
    Ok(count)
}

/// The view along the hinge: 2D points (e1, e2) across the axis, `s` along it from `edge_a`.
struct Frame {
    edge_a: P3,
    dir: P3,
    e1: P3,
    e2: P3,
    from: f64,
    to: f64,
}

impl Frame {
    fn at(&self, q: V2, s: f64) -> P3 {
        [0, 1, 2].map(|i| self.edge_a[i] + self.dir[i] * s + self.e1[i] * q[0] + self.e2[i] * q[1])
    }
    /// The convex outline `poly` stood up along the axis from `s0` to `s1`.
    fn prism(&self, poly: &[V2], s0: f64, s1: f64) -> Result<Mesh, String> {
        let pts: Vec<P3> = [s0, s1].iter().flat_map(|&s| poly.iter().map(move |&q| (q, s))).map(|(q, s)| self.at(q, s)).collect();
        let m = forms::shapes::convex_hull(&pts, "")?;
        Ok(Mesh::new(m.v, m.f, ""))
    }
}

/// How far the inside and outside hinges' cuts run beyond the hinge's ends.
const PAST: f64 = 0.05;

fn dot2(a: V2, b: V2) -> f64 { a[0] * b[0] + a[1] * b[1] }

/// `p` turned `deg` degrees about `c` (e1 towards e2, which is the right-hand turn about the axis).
fn rot2(p: V2, c: V2, deg: f64) -> V2 {
    let (co, si) = (deg.to_radians().cos(), deg.to_radians().sin());
    let (x, y) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + co * x - si * y, c[1] + si * x + co * y]
}

/// The part of convex `poly` where `n . p >= k`.
fn clip(poly: &[V2], n: V2, k: f64) -> Vec<V2> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dp, dq) = (dot2(n, p) - k, dot2(n, q) - k);
        if dp >= 0.0 {
            out.push(p);
        }
        if (dp >= 0.0) != (dq >= 0.0) {
            let t = dp / (dp - dq);
            out.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
        }
    }
    out
}

fn area2(poly: &[V2]) -> f64 {
    (0..poly.len()).map(|i| { let (p, q) = (poly[i], poly[(i + 1) % poly.len()]); p[0] * q[1] - p[1] * q[0] }).sum::<f64>().abs() / 2.0
}

/// A `sides`-gon round `c`: its corners on radius `r`, or (`outside`) its flats on it.
fn disc(c: V2, r: f64, sides: usize, outside: bool) -> Vec<V2> {
    let rr = if outside { r / (std::f64::consts::PI / sides as f64).cos() } else { r };
    (0..sides).map(|k| { let t = 2.0 * std::f64::consts::PI * k as f64 / sides as f64; [c[0] + rr * t.cos(), c[1] + rr * t.sin()] }).collect()
}

/// Convex `poly` grown by `d` all round (its corners rounded, the result holds the true offset).
fn grow(poly: &[V2], d: f64) -> Result<Vec<V2>, String> {
    if d <= 0.0 {
        return Ok(poly.to_vec());
    }
    let pts: Vec<V2> = poly.iter().flat_map(|&p| disc(p, d, 16, true)).collect();
    forms::shapes::convex_hull_2d(&pts)
}

/// Inside or outside: the axis moved off the corner so the knuckles touch both walls' inner (or
/// outer) faces. Each wall is cut back to the axis (nothing of it beyond the axis, which would
/// swing into the other wall), gets a leaf joining it to its knuckles, and over the other wall's
/// knuckles is cut by everything the other wall sweeps through while folding flat.
#[allow(clippy::too_many_arguments)]
fn offset_hinge(a: &Mesh, b: &Mesh, f: &Frame, (sa, sb): (&Strip, &Strip), (va, vb): (V2, V2), angle: f64, open: f64, spec: &Spec, names: (&str, &str), build: bool) -> Result<(Layout, Walls), String> {
    if spec.pin <= 0.0 || spec.gap < 0.0 || spec.clearance < 0.0 {
        return Err("the pin must be thicker than 0 and the gaps can't be negative".into());
    }
    let hole = spec.pin + spec.pin_clearance;
    let need = hole / 2.0 + 1.2;
    let r = match spec.knuckle {
        Some(d) if d / 2.0 + 1e-9 < need => {
            return Err(format!("the knuckles need to be at least {:.2} mm across for this pin", 2.0 * need));
        }
        Some(d) => d / 2.0,
        None => need.max(spec.pin / 2.0 + 1.6),
    };
    // each wall's faces: the inner one is on the other wall's side
    let side = |s: &Strip, towards: V2| if dot2(s.n, towards) >= 0.0 { 1.0 } else { -1.0 };
    let (ka, kb) = (side(sa, vb), side(sb, va));
    let face = |s: &Strip, k: f64, inner: bool| if (k > 0.0) == inner { s.hi } else { s.lo };
    // the axis: r in from both inner faces, or r out from both outer faces
    let (inner, off) = if spec.placement == Placement::Inside { (true, r) } else { (false, -r) };
    let (ma, mb) = (face(sa, ka, inner) + ka * off, face(sb, kb, inner) + kb * off);
    let det = sa.n[0] * sb.n[1] - sa.n[1] * sb.n[0];
    let c = [(ma * sb.n[1] - mb * sa.n[1]) / det, (sa.n[0] * mb - sb.n[0] * ma) / det];
    // each wall cut back to the plane through the axis across it, and its leaf: a web from its end
    // to the knuckle
    let wall = |s: &Strip, v: V2| -> Result<(Vec<V2>, Vec<Vec<V2>>, Vec<V2>), String> {
        let kept = clip(&s.outline, v, dot2(v, c));
        if kept.len() < 3 || area2(&kept) < 1e-6 {
            return Err("a wall doesn't reach past the hinge's axis".into());
        }
        let near = kept.iter().map(|&p| dot2(v, p)).fold(f64::INFINITY, f64::min);
        let thick = s.hi - s.lo;
        let end = clip(&kept, [-v[0], -v[1]], -(near + thick.max(r)));
        let mut pts = disc(c, r, 64, false);
        pts.extend(end.iter().copied());
        let leaf = forms::shapes::convex_hull_2d(&pts)?;
        // everything of the wall's that swings: the wall itself and its leaf
        let body = vec![kept, leaf.clone()];
        // what is cut off: past the axis plane, grown a little so the cut goes clean through
        let stub = clip(&grow(&s.outline, 1.0)?, [-v[0], -v[1]], -dot2(v, c));
        Ok((leaf, body, stub))
    };
    let (leaf_a, body_a, stub_a) = wall(sa, va)?;
    let (leaf_b, body_b, stub_b) = wall(sb, vb)?;
    let (from, to) = (f.from, f.to);
    let length = to - from;
    let count = knuckle_count(spec, length)?;
    let knuckles = extents(from, to, count, spec.gap);
    let warnings = notes(spec, (sa, sb), 2.0 * r, &knuckles, names);
    let layout = Layout { point: f.at(c, 0.0), dir: f.dir, from, to, angle, knuckle: 2.0 * r, count, open, min_knuckle: 2.0 * need, knuckles, warnings };
    if !build {
        return Ok((layout, None));
    }
    // what `body` sweeps through turning about the axis from 0 to `deg`, grown by the clearance:
    // hulls of neighbouring turned copies, 3 degrees apart (the chord error is far under the clearance)
    // Only what lands on the other wall matters, so each piece is clipped to the slab that wall's
    // outline fills across its thickness (and a little more) and dropped when nothing is left.
    // (Just the slab's two sides: clipping to the outline itself, once that wall has knuckles of
    // another hinge, left pieces full of tiny edges that the union then choked on.)
    let sweep = |body: &[Vec<V2>], deg: f64, other: &Strip| -> Result<Vec<Vec<V2>>, String> {
        let n = ((deg.abs() / 3.0).ceil() as usize).max(1);
        let along = other.outline.iter().map(|&p| dot2(other.n, p));
        let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let mut out = Vec::new();
        for part in body {
            let grown = grow(part, spec.clearance)?;
            for k in 0..n {
                let (d0, d1) = (deg * k as f64 / n as f64, deg * (k + 1) as f64 / n as f64);
                let pts: Vec<V2> = grown.iter().flat_map(|&p| [rot2(p, c, d0), rot2(p, c, d1)]).collect();
                let mut piece = forms::shapes::convex_hull_2d(&pts)?;
                piece = clip(&piece, other.n, lo - 0.5);
                if piece.len() >= 3 {
                    piece = clip(&piece, [-other.n[0], -other.n[1]], -(hi + 0.5));
                }
                if piece.len() >= 3 && area2(&piece) > 1e-6 {
                    out.push(piece);
                }
            }
        }
        Ok(out)
    };
    // B turns +open from A's point of view; A turns -open from B's
    let (sweep_b, sweep_a) = (sweep(&body_b, open, sa)?, sweep(&body_a, -open, sb)?);
    let seg = |i: usize| from + length * i as f64 / count as f64;
    let (mut add_a, mut add_b) = (Vec::new(), Vec::new());
    // the stubs past the axis (none when the axis is outside)
    // (cuts run a little past the hinge's ends, so a wall ending flush with the hinge is cut
    // clean through rather than left with a skin where the faces lie flush)
    let stub = |p: &[V2]| -> Result<Vec<Mesh>, String> { if p.len() >= 3 && area2(p) > 1e-6 { Ok(vec![f.prism(p, from - PAST, to + PAST)?]) } else { Ok(vec![]) } };
    let (trim_a, trim_b) = (stub(&stub_a)?, stub(&stub_b)?);
    // the swept pieces stood up along the whole hinge, then kept only over the owner's knuckles
    use crate::boolean::Op;
    use crate::manifold_ops::boolean;
    let (mut slabs_a, mut slabs_b) = (Vec::new(), Vec::new());
    let big = disc(c, 1e4, 4, true);
    for i in 0..count {
        let (s0, s1) = (seg(i), seg(i + 1));
        let k0 = if i > 0 { s0 + spec.gap / 2.0 } else { s0 };
        let k1 = if i + 1 < count { s1 - spec.gap / 2.0 } else { s1 };
        let (leaf, add, slabs) = if i % 2 == 0 { (&leaf_a, &mut add_a, &mut slabs_a) } else { (&leaf_b, &mut add_b, &mut slabs_b) };
        add.push(f.prism(leaf, k0, k1)?);
        // (the other wall is cut over the whole segment and the gaps either side, so where the
        // walls first overlapped the pieces end up a gap apart too, like the knuckles)
        slabs.push(f.prism(&big, if i == 0 { s0 - PAST } else { s0 - spec.gap / 2.0 }, if i + 1 == count { s1 + PAST } else { s1 + spec.gap / 2.0 })?);
    }
    let swept = |pieces: &[Vec<V2>], slabs: &[Mesh], name: &str| -> Result<Vec<Mesh>, String> {
        if pieces.is_empty() {
            return Ok(vec![]);
        }
        let solids = pieces.iter().map(|p| f.prism(p, from - 1.0, to + 1.0)).collect::<Result<Vec<_>, _>>()?;
        Ok(vec![boolean(&solids, slabs, Op::Intersect, name)?])
    };
    // A is cut where B sweeps over B's knuckles, and the other way round
    let mut cut_a = swept(&sweep_b, &slabs_b, names.0)?;
    let mut cut_b = swept(&sweep_a, &slabs_a, names.1)?;
    let pin = f.prism(&disc(c, hole / 2.0, 64, true), from - 1.0, to + 1.0)?;
    cut_a.push(pin.clone());
    cut_b.push(pin);
    // cut back first, then the leaves, then the other wall's swing and the pin hole
    let finish = |w: &Mesh, trim: &[Mesh], add: &[Mesh], cut: &[Mesh], name: &str| -> Result<Mesh, String> {
        let w = if trim.is_empty() { w.clone() } else { boolean(&[w.clone()], trim, Op::Subtract, name)? };
        boolean(&[boolean(&[w], add, Op::Union, name)?], cut, Op::Subtract, name)
    };
    let a2 = finish(a, &trim_a, &add_a, &cut_a, names.0)?;
    let b2 = finish(b, &trim_b, &add_b, &cut_b, names.1)?;
    Ok((layout, Some((a2, b2))))
}
