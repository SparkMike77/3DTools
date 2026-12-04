//! Round holes found in a solid's exact geometry: STEP files say nothing about holes, but a
//! cylindrical face with the material outside it, going all the way round, is one. Coaxial faces
//! of the same radius (CAD often splits a hole into two halves) are one hole.
//!
//! A hole's ends are what decide whether 3DTools can change its size cleanly: each end opens into
//! a flat face square to the axis (the hole comes out there), is a flat bottom square to the axis,
//! or is something else (a drill point, a countersink, a slanted face).

use std::collections::HashMap;
use std::f64::consts::PI;

use crate::geom::{Curve, Surface};
use crate::model::{Brep, Decoder, Face, Loop, P3, add, cross, decode_model, dot, mul, norm, sub, unit};
use crate::read::placed_solids;
use crate::{Error, p21};

/// How a hole ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    /// It comes out through a flat face square to its axis.
    Open,
    /// It stops at a flat bottom square to its axis.
    Bottom,
    /// It widens in a cone (`length` mm along the axis) to `diameter` where it comes out through a
    /// flat face square to its axis.
    Countersink { length: f64, diameter: f64 },
    /// It narrows in a cone (`length` mm along the axis) to a point, or to a flat bottom
    /// `tip` across.
    DrillPoint { length: f64, tip: f64 },
    /// Anything else: a slanted or curved face, a cone that ends some other way.
    Other,
}

impl End {
    /// The hole comes out here (straight, or through a countersink).
    pub fn opens(self) -> bool {
        matches!(self, End::Open | End::Countersink { .. })
    }
}

/// A round hole, in the file's placed coordinates (millimetres).
#[derive(Debug, Clone, PartialEq)]
pub struct Hole {
    /// The STEP id of its first cylindrical face: the same hole has the same id every time the
    /// file is read.
    pub id: u64,
    /// Axis points at the two ends.
    pub start: P3,
    pub end: P3,
    pub diameter: f64,
    pub ends: [End; 2],
}

impl Hole {
    pub fn depth(&self) -> f64 {
        norm(sub(self.end, self.start))
    }

    /// Comes out at both ends.
    pub fn through(&self) -> bool {
        self.ends.iter().all(|e| e.opens())
    }

    /// Whether its size can be changed exactly: it comes out at one end or both, and no end is
    /// "other".
    pub fn resizable(&self) -> bool {
        self.ends.iter().any(|e| e.opens()) && !self.ends.contains(&End::Other)
    }
}

/// Same axis and radius: within this many mm.
const SAME: f64 = 1e-4;
/// An arc set within this share of a full turn counts as going all the way round.
const FULL_TURN: f64 = 1e-6;

/// The round holes of solid `index` of a STEP file (numbered as `read_step`'s solids), largest
/// first.
pub fn find_holes(bytes: &[u8], index: usize) -> Result<Vec<Hole>, Error> {
    let mut all = holes_in(bytes, Some(index))?;
    all.pop().ok_or(Error::Invalid { id: 0, msg: format!("the file has no solid {}", index + 1) })
}

/// The round holes of every solid of a STEP file, in `read_step`'s order.
pub fn find_all_holes(bytes: &[u8]) -> Result<Vec<Vec<Hole>>, Error> {
    holes_in(bytes, None)
}

fn holes_in(bytes: &[u8], only: Option<usize>) -> Result<Vec<Vec<Hole>>, Error> {
    let x = p21::parse(bytes)?;
    let model = decode_model(&x)?;
    let d = Decoder::new(&x);
    let placed = placed_solids(&model)?;
    let mut cache: HashMap<u64, Vec<Hole>> = HashMap::new();
    let mut out = Vec::new();
    for (k, (brep, units, transform, _)) in placed.iter().enumerate() {
        if only.is_some_and(|i| i != k) {
            continue;
        }
        let local = match cache.get(brep) {
            Some(h) => h.clone(),
            None => {
                let h = if d.first(*brep)?.name == "TESSELLATED_SOLID" {
                    Vec::new() // triangles only: no exact surfaces to find holes in
                } else {
                    holes_of(&d.brep(*brep, *units)?)
                };
                cache.insert(*brep, h.clone());
                h
            }
        };
        out.push(placed_holes(local, transform));
    }
    Ok(out)
}

fn placed_holes(mut holes: Vec<Hole>, transform: &crate::model::Transform) -> Vec<Hole> {
    for h in &mut holes {
        h.start = transform.apply(h.start);
        h.end = transform.apply(h.end);
        let scale = norm(sub(transform.apply([1.0, 0.0, 0.0]), transform.apply([0.0; 3])));
        h.diameter *= scale;
    }
    holes.sort_by(|a, b| b.diameter.total_cmp(&a.diameter).then(a.id.cmp(&b.id)));
    holes
}

/// One cylindrical face facing its axis: a piece of a hole.
struct Piece<'a> {
    face: &'a Face,
    origin: P3,
    axis: P3,
    r: f64,
    /// Its extent along the axis from `origin`.
    t: (f64, f64),
}

pub(crate) fn holes_of(b: &Brep) -> Vec<Hole> {
    // which faces use each edge
    let mut users: HashMap<u64, Vec<&Face>> = HashMap::new();
    for f in b.shells.iter().flat_map(|s| &s.faces) {
        for (l, _) in &f.loops {
            if let Loop::Edges(list) = l {
                for &(e, _) in list {
                    users.entry(e).or_default().push(f);
                }
            }
        }
    }
    let mut pieces: Vec<Piece> = Vec::new();
    for s in b.shells.iter().filter(|s| !s.void) {
        for f in &s.faces {
            let Surface::Cylinder { frame, r } = &f.surface else { continue };
            // The cylinder's own normal points away from its axis; the face's points out of the
            // material. Material outside: the face turned round.
            let natural = f.same_sense != s.reversed;
            if natural {
                continue;
            }
            let axis = frame.z;
            let along = |p: P3| dot(sub(p, frame.origin), axis);
            let mut t = (f64::INFINITY, f64::NEG_INFINITY);
            for (l, _) in &f.loops {
                if let Loop::Edges(list) = l {
                    for &(e, _) in list {
                        let e = &b.edges[&e];
                        for p in [e.start, e.end] {
                            let a = along(p);
                            t = (t.0.min(a), t.1.max(a));
                        }
                    }
                }
            }
            if t.0.is_finite() && t.1 > t.0 {
                pieces.push(Piece { face: f, origin: frame.origin, axis, r: *r, t });
            }
        }
    }
    // pieces on the same axis with the same radius, touching along it: one hole
    let mut used = vec![false; pieces.len()];
    let mut holes = Vec::new();
    for i in 0..pieces.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut group = vec![i];
        let mut grew = true;
        while grew {
            grew = false;
            for j in 0..pieces.len() {
                if used[j] {
                    continue;
                }
                let (a, c) = (&pieces[i], &pieces[j]);
                let parallel = norm(cross(a.axis, c.axis)) < 1e-9;
                let on_axis = {
                    let d = sub(c.origin, a.origin);
                    norm(sub(d, mul(a.axis, dot(d, a.axis)))) < SAME
                };
                if !(parallel && on_axis && (a.r - c.r).abs() < SAME) {
                    continue;
                }
                let shift = dot(sub(c.origin, a.origin), a.axis);
                let sign = dot(a.axis, c.axis).signum();
                let ct = {
                    let (x, y) = (shift + sign * c.t.0, shift + sign * c.t.1);
                    (x.min(y), x.max(y))
                };
                let span = group.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |s, &k| {
                    let t = extent(&pieces[k], a);
                    (s.0.min(t.0), s.1.max(t.1))
                });
                if ct.0 <= span.1 + SAME && ct.1 >= span.0 - SAME {
                    used[j] = true;
                    group.push(j);
                    grew = true;
                }
            }
        }
        if let Some(h) = hole_of(b, &users, &pieces, &group) {
            holes.push(h);
        }
    }
    holes
}

/// Piece `p`'s extent along `base`'s axis, from `base`'s origin.
fn extent(p: &Piece, base: &Piece) -> (f64, f64) {
    let shift = dot(sub(p.origin, base.origin), base.axis);
    let sign = dot(base.axis, p.axis).signum();
    let (x, y) = (shift + sign * p.t.0, shift + sign * p.t.1);
    (x.min(y), x.max(y))
}

fn hole_of(b: &Brep, users: &HashMap<u64, Vec<&Face>>, pieces: &[Piece], group: &[usize]) -> Option<Hole> {
    let base = &pieces[group[0]];
    let (t0, t1) = group.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |s, &k| {
        let t = extent(&pieces[k], base);
        (s.0.min(t.0), s.1.max(t.1))
    });
    // the edges at each end, with the faces across them
    let mut at_end: [Vec<u64>; 2] = [Vec::new(), Vec::new()];
    for &k in group {
        for (l, _) in &pieces[k].face.loops {
            let Loop::Edges(list) = l else { continue };
            for &(id, _) in list {
                let e = &b.edges[&id];
                let ts = [e.start, e.end].map(|p| dot(sub(p, base.origin), base.axis));
                for (side, t) in [(0, t0), (1, t1)] {
                    if ts.iter().all(|&x| (x - t).abs() < SAME) && !at_end[side].contains(&id) {
                        at_end[side].push(id);
                    }
                }
            }
        }
    }
    let faces: Vec<&Face> = group.iter().map(|&k| pieces[k].face).collect();
    // All the way round: a hole, not a concave fillet or a slot's end. Lengthwise edges (a split
    // hole's seams) are shared by the hole's own faces only; a part-round face has lengthwise
    // edges along other faces.
    for f in &faces {
        for (l, _) in &f.loops {
            let Loop::Edges(list) = l else { continue };
            for &(id, _) in list {
                let lengthwise = matches!(&b.edges[&id].curve, Curve::Line { dir, .. } if norm(cross(*dir, base.axis)) < 1e-9);
                if lengthwise && users[&id].iter().any(|u| !faces.iter().any(|g| g.id == u.id)) {
                    return None;
                }
            }
        }
    }
    // an end made of circles square to the axis must make a full turn too
    for side in &at_end {
        let circles = side.iter().all(|&id| ring(b, id, base).is_some());
        let turn: f64 = side.iter().map(|&id| arc_angle(b, id, base)).sum();
        if !side.is_empty() && circles && (turn - 2.0 * PI).abs() > FULL_TURN * 2.0 * PI + 1e-6 {
            return None;
        }
    }
    let ends = [0, 1].map(|side| end_kind(b, users, &faces, &at_end[side], base, [t0, t1][side], side));
    Some(Hole {
        id: faces.iter().map(|f| f.id).min().unwrap_or(0),
        start: add(base.origin, mul(base.axis, t0)),
        end: add(base.origin, mul(base.axis, t1)),
        diameter: 2.0 * base.r,
        ends,
    })
}

/// Whether edge `id` is a circle (or an arc of one) round `base`'s axis, square to it, whatever
/// curve the file uses for it (CIRCLE, or a B-spline as some exporters write circles): its
/// position along the axis, radius and the angle it sweeps.
fn ring(b: &Brep, id: u64, base: &Piece) -> Option<(f64, f64, f64)> {
    let e = &b.edges[&id];
    let pts: Vec<P3> = match &e.curve {
        Curve::Line { .. } => return None,
        _ => {
            let o = crate::Options { linear_deflection: 0.002, ..crate::Options::default() };
            crate::mesh::discretize_edge(e, &o).ok()?
        }
    };
    let (x, y) = (crate::holes::square_to(base.axis), cross(base.axis, crate::holes::square_to(base.axis)));
    let local = |p: P3| {
        let d = sub(p, base.origin);
        (dot(d, base.axis), dot(d, x), dot(d, y))
    };
    let first = local(pts[0]);
    let r = first.1.hypot(first.2);
    let mut sweep = 0.0;
    let mut last = first.2.atan2(first.1);
    for &p in &pts[1..] {
        let (t, u, v) = local(p);
        if (t - first.0).abs() > SAME || (u.hypot(v) - r).abs() > SAME {
            return None;
        }
        let a = v.atan2(u);
        let mut d = a - last;
        while d > PI {
            d -= 2.0 * PI;
        }
        while d < -PI {
            d += 2.0 * PI;
        }
        sweep += d;
        last = a;
    }
    Some((first.0, r, sweep.abs()))
}

/// The angle an edge sweeps round the hole's axis (nothing for edges along it, such as the seam
/// line of a split cylinder).
fn arc_angle(b: &Brep, id: u64, base: &Piece) -> f64 {
    ring(b, id, base).map_or(0.0, |(_, _, a)| a)
}

/// How the hole ends at the edges `edges` (at `t` along `base`'s axis; `side` 0 is the low end):
/// what the faces on the other side of them are.
fn end_kind(b: &Brep, users: &HashMap<u64, Vec<&Face>>, hole: &[&Face], edges: &[u64], base: &Piece, t: f64, side: usize) -> End {
    let axis = base.axis;
    let mut kind: Option<End> = None;
    for id in edges {
        if ring(b, *id, base).is_none() {
            return End::Other;
        }
        for f in users.get(id).into_iter().flatten() {
            if hole.iter().any(|h| h.id == f.id) {
                continue;
            }
            let k = match &f.surface {
                Surface::Plane(frame) if norm(cross(frame.z, axis)) < 1e-9 => plane_end(b, f, *id),
                Surface::Cone { frame, .. } if coaxial(frame.origin, frame.z, base) => cone_end(b, users, f, edges, base, t, side),
                _ => End::Other,
            };
            if kind.is_some_and(|x| x != k) {
                return End::Other;
            }
            kind = Some(k);
        }
    }
    kind.unwrap_or(End::Other)
}

/// A plane square to the hole at circle edge `edge`: the hole's bottom (the plane is a disc
/// inside that circle) or where it comes out (the circle is a hole in the plane).
fn plane_end(b: &Brep, f: &Face, edge: u64) -> End {
    let outer = outer_loop(b, f);
    let in_outer = outer.is_some_and(|i| match &f.loops[i].0 {
        Loop::Edges(list) => list.iter().any(|&(e, _)| e == edge),
        Loop::Vertex(_) => false,
    });
    if in_outer && f.loops.len() == 1 { End::Bottom } else { End::Open }
}

fn coaxial(origin: P3, dir: P3, base: &Piece) -> bool {
    let d = sub(origin, base.origin);
    norm(cross(dir, base.axis)) < 1e-9 && norm(sub(d, mul(base.axis, dot(d, base.axis)))) < SAME
}

/// A cone on the hole's axis at its end: a countersink when it widens away from the hole and
/// comes out through a flat face, a drill point when it narrows to a point or a flat bottom.
fn cone_end(b: &Brep, users: &HashMap<u64, Vec<&Face>>, cone: &Face, near: &[u64], base: &Piece, t: f64, side: usize) -> End {
    let along = |p: P3| dot(sub(p, base.origin), base.axis);
    let radius = |p: P3| {
        let d = sub(p, base.origin);
        norm(sub(d, mul(base.axis, dot(d, base.axis))))
    };
    // the cone's far boundary: edges not shared with the hole, or a single point (its apex)
    let mut far: Vec<u64> = Vec::new();
    let mut apex: Option<P3> = None;
    for (l, _) in &cone.loops {
        match l {
            Loop::Edges(list) => {
                for &(e, _) in list {
                    if !near.contains(&e) && !far.contains(&e) {
                        far.push(e);
                    }
                }
            }
            Loop::Vertex(p) => apex = Some(*p),
        }
    }
    // a seam line along the cone joins its two ends: not part of the far end
    far.retain(|e| {
        let e = &b.edges[e];
        (along(e.start) - along(e.end)).abs() < SAME
    });
    let outward = |x: f64| if side == 0 { t - x } else { x - t };
    let r = base.r;
    if far.is_empty() {
        let Some(p) = apex.or_else(|| {
            // a cone closing to a point: its seam's far end
            cone.loops.iter().find_map(|(l, _)| match l {
                Loop::Edges(list) => list.iter().map(|(e, _)| &b.edges[e]).find_map(|e| {
                    [e.start, e.end].into_iter().find(|&q| radius(q) < SAME)
                }),
                Loop::Vertex(_) => None,
            })
        }) else {
            return End::Other;
        };
        let length = outward(along(p));
        return if length > SAME && radius(p) < SAME { End::DrillPoint { length, tip: 0.0 } } else { End::Other };
    }
    let pts: Vec<P3> = far.iter().flat_map(|e| [b.edges[e].start, b.edges[e].end]).collect();
    let ts: Vec<f64> = pts.iter().map(|&p| along(p)).collect();
    if ts.iter().any(|&x| (x - ts[0]).abs() > SAME) || !far.iter().all(|&e| ring(b, e, base).is_some()) {
        return End::Other; // the cone ends on something slanted or curved
    }
    let length = outward(ts[0]);
    let rf = pts.iter().map(|&p| radius(p)).fold(0.0, f64::max);
    if length <= SAME {
        return End::Other;
    }
    // what lies past the cone's far circle
    let beyond: Vec<End> = far
        .iter()
        .flat_map(|e| users.get(e).into_iter().flatten().filter(|f| f.id != cone.id).map(move |f| (e, f)))
        .map(|(e, f)| match &f.surface {
            Surface::Plane(frame) if norm(cross(frame.z, base.axis)) < 1e-9 => plane_end(b, f, *e),
            _ => End::Other,
        })
        .collect();
    let all = |k: End| !beyond.is_empty() && beyond.iter().all(|&x| x == k);
    if rf > r + SAME && all(End::Open) {
        End::Countersink { length, diameter: 2.0 * rf }
    } else if rf < r - SAME && all(End::Bottom) {
        End::DrillPoint { length, tip: 2.0 * rf }
    } else {
        End::Other
    }
}

/// The face's outer boundary: the one the file marks, or the only one, or the widest.
fn outer_loop(b: &Brep, f: &Face) -> Option<usize> {
    if f.outer.is_some() {
        return f.outer;
    }
    if f.loops.len() == 1 {
        return Some(0);
    }
    let size = |l: &Loop| match l {
        Loop::Edges(list) => {
            let pts: Vec<P3> = list.iter().flat_map(|(e, _)| [b.edges[e].start, b.edges[e].end]).collect();
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in &pts {
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            norm(sub(hi, lo))
        }
        Loop::Vertex(_) => 0.0,
    };
    (0..f.loops.len()).max_by(|&i, &j| size(&f.loops[i].0).total_cmp(&size(&f.loops[j].0)))
}

/// A direction square to `axis` (for building the frame a hole is drilled in).
pub fn square_to(axis: P3) -> P3 {
    let pick = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit(cross(axis, pick)).unwrap_or([0.0, 0.0, 1.0])
}
