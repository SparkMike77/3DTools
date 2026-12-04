//! Rounded edges (fillets) found in a solid's exact geometry, described so that 3DTools can put
//! the sharp corner back and round it again at another radius.
//!
//! Every round is a 2D corner swept along a path. In its section, the two faces it joins are two
//! lines meeting at the sharp corner (the section's origin) along unit directions `dirs`; a round of
//! radius R touches them R / tan(θ/2) from the corner (θ the angle between them), its centre on the
//! bisector R / sin(θ/2) out. The path is a straight line (a round along a straight edge between two
//! flat faces) or a ring about an axis (a round along a circular edge, such as the foot or top of a
//! round boss or the edge of a hole: a torus between faces that are flat, cylindrical or conical
//! about that axis).
//!
//! Straight rounds that meet at rounded corners (the corner a piece of a ball where three rounds of
//! one radius meet, as on a rounded box) belong together: they change as one set, their corners
//! with them. A round whose radius changes along it (a variable fillet, which the file gives as a
//! freeform surface with no radius in it) is kept as the sections where it meets its faces, so the
//! sharp corner under it can be put back; it can then be rounded again at one radius, or left sharp.

use std::collections::HashMap;
use std::f64::consts::PI;

use crate::geom::{Curve, Surface};
use crate::mesh::discretize_edge;
use crate::model::{Brep, Face, Loop, P3, add, cross, dot, mul, norm, sub, unit};
use crate::Options;

const SAME: f64 = 1e-4;

/// Where a round runs.
#[derive(Debug, Clone, PartialEq)]
pub enum RoundPath {
    /// Along a straight edge: the section's origin (the sharp corner) from `start`, along `dir`,
    /// for `length`.
    Line { start: P3, dir: P3, length: f64 },
    /// All the way round `axis` through `center`: the section is in (distance from the axis,
    /// height along it), the sharp corner at `corner` there.
    Ring { center: P3, axis: P3, corner: (f64, f64) },
}

/// How a straight round ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RoundEnd {
    /// At a flat face square to it.
    Flat,
    /// At a rounded corner (a ball of its radius), by the STEP id of the corner's face.
    Corner(u64),
    /// Anything else.
    Other,
}

/// A rounded edge, in the file's placed coordinates (millimetres).
#[derive(Debug, Clone, PartialEq)]
pub struct Fillet {
    /// The STEP id of its face.
    pub id: u64,
    /// Its radius; for a variable round, the largest.
    pub radius: f64,
    /// A variable round: its smallest and largest radius.
    pub variable: Option<(f64, f64)>,
    /// Rounding an outside edge (material inside the round); else an inside corner.
    pub convex: bool,
    pub path: RoundPath,
    /// The section's axes in 3D (for a ring: away from the axis and along it, at angle 0).
    pub x: P3,
    pub y: P3,
    /// In the section, from the sharp corner: unit directions along the two faces.
    pub dirs: [(f64, f64); 2],
    /// The STEP ids of the two faces it joins.
    pub faces: [u64; 2],
    /// How a straight round ends (a ring has no ends: both `Flat`).
    pub ends: [RoundEnd; 2],
    /// The flat face at each `Flat` end (outward normal, a point on it).
    pub end_planes: [Option<(P3, P3)>; 2],
    /// A variable round: (sharp corner, where it meets face 1, where it meets face 2) along it.
    pub sections: Vec<[P3; 3]>,
    /// The largest radius that fits on its faces; `None` when it cannot be resized.
    pub max_radius: Option<f64>,
    /// Rounds that change together share this: the smallest STEP id among them.
    pub group: u64,
}

impl Fillet {
    pub fn length(&self) -> f64 {
        match &self.path {
            RoundPath::Line { length, .. } => *length,
            RoundPath::Ring { corner, .. } => 2.0 * PI * corner.0,
        }
    }

    pub fn resizable(&self) -> bool {
        self.max_radius.is_some()
    }

    /// The angle between the two faces at the sharp corner.
    pub fn angle(&self) -> f64 {
        let [a, b] = self.dirs;
        (a.0 * b.0 + a.1 * b.1).clamp(-1.0, 1.0).acos()
    }

    /// For radius `r`, in the section: where it touches each face and its centre.
    pub fn tangents(&self, r: f64) -> [(f64, f64); 3] {
        let half = self.angle() / 2.0;
        let t = r / half.tan();
        let [a, b] = self.dirs;
        let bis = {
            let (x, y) = (a.0 + b.0, a.1 + b.1);
            let n = x.hypot(y);
            (x / n, y / n)
        };
        let c = r / half.sin();
        [(a.0 * t, a.1 * t), (b.0 * t, b.1 * t), (bis.0 * c, bis.1 * c)]
    }
}

/// A rounded corner: a piece of a ball where three straight rounds of one radius meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    /// The STEP id of its face.
    pub id: u64,
    /// The sharp corner it replaces.
    pub vertex: P3,
    /// The three flat faces meeting there: (normal pointing into the material, a point on it).
    pub planes: [(P3, P3); 3],
    /// A ball's radius; a blend: its rounds' largest.
    pub radius: f64,
    pub convex: bool,
    /// A piece of a ball (rounds of one radius meeting); else some other blend surface.
    pub ball: bool,
    /// How far the corner's face reaches from each of the three faces (at least `radius`).
    pub extent: f64,
}

/// A face of the solid as a plane: outward normal and a point, or `None`.
fn plane_of(f: &Face, reversed: bool) -> Option<(P3, P3)> {
    match &f.surface {
        Surface::Plane(frame) => Some((if f.same_sense != reversed { frame.z } else { mul(frame.z, -1.0) }, frame.origin)),
        _ => None,
    }
}

fn edges_of(f: &Face) -> Vec<u64> {
    f.loops
        .iter()
        .flat_map(|(l, _)| match l {
            Loop::Edges(list) => list.iter().map(|&(e, _)| e).collect::<Vec<_>>(),
            Loop::Vertex(_) => Vec::new(),
        })
        .collect()
}

fn points_of(b: &Brep, f: &Face) -> Vec<P3> {
    let o = Options { linear_deflection: 0.05, ..Options::default() };
    edges_of(f).iter().flat_map(|e| discretize_edge(&b.edges[e], &o).unwrap_or_default()).collect()
}

/// Rounds and rounded corners of a solid.
pub(crate) fn rounds_of(b: &Brep) -> (Vec<Fillet>, Vec<Corner>) {
    let mut users: HashMap<u64, Vec<&Face>> = HashMap::new();
    let mut reversed: HashMap<u64, bool> = HashMap::new();
    for s in &b.shells {
        for f in &s.faces {
            reversed.insert(f.id, s.reversed);
            for e in edges_of(f) {
                users.entry(e).or_default().push(f);
            }
        }
    }
    let ctx = Ctx { b, users, reversed };
    let mut fillets = Vec::new();
    for s in b.shells.iter().filter(|s| !s.void) {
        for f in &s.faces {
            let found = match &f.surface {
                Surface::Cylinder { frame, r } => ctx.straight(f, frame.origin, frame.z, *r),
                Surface::Torus { frame, major, minor } => ctx.ring(f, frame.origin, frame.z, frame.x, *major, *minor),
                Surface::Plane(_) | Surface::Sphere { .. } | Surface::Cone { .. } => None,
                _ => ctx.variable(f),
            };
            if let Some(r) = found {
                fillets.push(r);
            }
        }
    }
    let corners = ctx.corners(&mut fillets);
    (fillets, corners)
}

struct Ctx<'a> {
    b: &'a Brep,
    users: HashMap<u64, Vec<&'a Face>>,
    reversed: HashMap<u64, bool>,
}

impl<'a> Ctx<'a> {
    /// The faces across `f`'s edges, by edge.
    fn across(&self, f: &Face) -> Vec<(u64, &'a Face)> {
        edges_of(f)
            .into_iter()
            .flat_map(|e| self.users.get(&e).into_iter().flatten().filter(|g| g.id != f.id).map(move |g| (e, *g)))
            .collect()
    }

    fn plane(&self, f: &Face) -> Option<(P3, P3)> {
        plane_of(f, self.reversed[&f.id])
    }

    /// Whether the material is inside the corner between directions `u1`, `u2` (3D) from the
    /// sharp corner, given the two faces' outward normals there.
    fn convex(u1: P3, u2: P3, n1: P3, n2: P3) -> bool {
        let b = add(u1, u2);
        dot(b, n1) < 0.0 && dot(b, n2) < 0.0
    }

    /// How far each face reaches from the sharp corner `l` along `u`: the largest radius that
    /// still fits is the round's own scaled by the smaller room.
    fn room(&self, f: &Face, l: P3, u: P3) -> f64 {
        points_of(self.b, f).iter().map(|&p| dot(sub(p, l), u)).fold(0.0, f64::max)
    }

    /// A cylindrical round along a straight edge between two flat faces it touches.
    fn straight(&self, f: &Face, origin: P3, axis: P3, r: f64) -> Option<Fillet> {
        let along = |p: P3| dot(sub(p, origin), axis);
        let mut sides: Vec<&Face> = Vec::new();
        let mut t = (f64::INFINITY, f64::NEG_INFINITY);
        let mut end_edges: Vec<u64> = Vec::new();
        for (e, g) in self.across(f) {
            let edge = &self.b.edges[&e];
            for p in [edge.start, edge.end] {
                t = (t.0.min(along(p)), t.1.max(along(p)));
            }
            match &edge.curve {
                Curve::Line { dir, .. } if norm(cross(*dir, axis)) < 1e-9 => {
                    if !sides.iter().any(|s| s.id == g.id) {
                        sides.push(g);
                    }
                }
                _ => end_edges.push(e),
            }
        }
        if sides.len() != 2 || !(t.1 - t.0 > SAME) {
            return None;
        }
        let planes = [self.plane(sides[0])?, self.plane(sides[1])?];
        // tangent to both: each flat face square to the section and r from the axis
        if !planes.iter().all(|&(n, o)| dot(n, axis).abs() < 1e-9 && (dot(sub(origin, o), n).abs() - r).abs() < SAME) {
            return None;
        }
        if norm(cross(planes[0].0, planes[1].0)) < 1e-9 {
            return None; // parallel faces: a slot's end, not a corner
        }
        let c0 = add(origin, mul(axis, t.0));
        let touch = planes.map(|(n, o)| sub(c0, mul(n, dot(sub(c0, o), n))));
        let l = corner_point(c0, touch, planes);
        let u = touch.map(|p| unit(sub(p, l)).unwrap_or([1.0, 0.0, 0.0]));
        let x = u[0];
        let y = cross(axis, x);
        let flat = |v: P3| (dot(v, x), dot(v, y));
        let dirs = [flat(u[0]), flat(u[1])];
        let convex = Self::convex(u[0], u[1], planes[0].0, planes[1].0);
        // each end: square flat faces, or a ball corner of this radius centred on the axis there
        let ends = [t.0, t.1].map(|te| {
            let here: Vec<u64> = end_edges
                .iter()
                .copied()
                .filter(|e| {
                    let edge = &self.b.edges[e];
                    (along(edge.start) - te).abs() < SAME && (along(edge.end) - te).abs() < SAME
                })
                .collect();
            self.end_kind(f, &here, add(origin, mul(axis, te)), axis, r)
        });
        let end_planes = [t.0, t.1].map(|te| {
            end_edges
                .iter()
                .filter(|e| {
                    let edge = &self.b.edges[*e];
                    (along(edge.start) - te).abs() < SAME && (along(edge.end) - te).abs() < SAME
                })
                .flat_map(|e| self.users.get(e).into_iter().flatten().filter(|g| g.id != f.id))
                .find_map(|g| self.plane(g).filter(|(n, _)| norm(cross(*n, axis)) < 1e-9))
        });
        let mut out = Fillet {
            id: f.id,
            radius: r,
            variable: None,
            convex,
            path: RoundPath::Line { start: l, dir: axis, length: t.1 - t.0 },
            x,
            y,
            dirs,
            faces: [sides[0].id, sides[1].id],
            ends,
            end_planes,
            sections: Vec::new(),
            max_radius: None,
            group: f.id,
        };
        let fit = [0, 1].map(|i| self.room(sides[i], l, u[i]) / norm(sub(touch[i], l)));
        if ends.iter().all(|e| *e != RoundEnd::Other) {
            out.max_radius = Some(r * fit[0].min(fit[1]) * 0.999);
        }
        Some(out)
    }

    fn end_kind(&self, f: &Face, edges: &[u64], c: P3, axis: P3, r: f64) -> RoundEnd {
        let mut kind = None;
        for e in edges {
            for g in self.users.get(e).into_iter().flatten().filter(|g| g.id != f.id) {
                let k = match &g.surface {
                    Surface::Plane(frame) if norm(cross(frame.z, axis)) < 1e-9 => RoundEnd::Flat,
                    Surface::Sphere { frame, r: rs } if (rs - r).abs() < SAME && norm(sub(frame.origin, c)) < 10.0 * SAME => RoundEnd::Corner(g.id),
                    Surface::Plane(_) => RoundEnd::Other,
                    // a blend where rounds meet (checked in `corners`)
                    _ => RoundEnd::Corner(g.id),
                };
                if kind.is_some_and(|x| x != k) {
                    return RoundEnd::Other;
                }
                kind = Some(k);
            }
        }
        kind.unwrap_or(RoundEnd::Other)
    }

    /// A toroidal round all the way round its axis, between faces flat, cylindrical or conical
    /// about that axis.
    fn ring(&self, f: &Face, center: P3, axis: P3, x0: P3, major: f64, minor: f64) -> Option<Fillet> {
        // the section: (distance from the axis, height along it)
        let sect = |p: P3| {
            let d = sub(p, center);
            let h = dot(d, axis);
            (norm(sub(d, mul(axis, h))), h)
        };
        let across = self.across(f);
        let mut sides: Vec<(&Face, f64)> = Vec::new();
        for (e, g) in &across {
            let turn = self.sweep(*e, center, axis, x0);
            match sides.iter_mut().find(|(s, _)| s.id == g.id) {
                Some((_, t)) => *t += turn,
                None => sides.push((g, turn)),
            }
        }
        // the round goes all the way round: each side's edges make a full turn
        if sides.len() != 2 || sides.iter().any(|(_, t)| (t.abs() - 2.0 * PI).abs() > 1e-3) {
            return None;
        }
        let sides: Vec<&Face> = sides.into_iter().map(|(g, _)| g).collect();
        // each face as a line in the section, with its outward normal there
        let line = |g: &Face| -> Option<((f64, f64), (f64, f64), (f64, f64))> {
            let flip = if g.same_sense != self.reversed[&g.id] { 1.0 } else { -1.0 };
            match &g.surface {
                Surface::Plane(fr) if norm(cross(fr.z, axis)) < 1e-9 => {
                    let h = dot(sub(fr.origin, center), axis);
                    Some(((0.0, h), (1.0, 0.0), (0.0, flip * dot(fr.z, axis))))
                }
                Surface::Cylinder { frame, r } if norm(cross(frame.z, axis)) < 1e-9 && on_axis(frame.origin, center, axis) => {
                    Some(((*r, 0.0), (0.0, 1.0), (flip, 0.0)))
                }
                Surface::Cone { frame, r, half_angle } if norm(cross(frame.z, axis)) < 1e-9 && on_axis(frame.origin, center, axis) => {
                    let s = dot(frame.z, axis).signum();
                    let h0 = dot(sub(frame.origin, center), axis);
                    let (t, c) = (half_angle.tan(), half_angle.cos());
                    // origin + (r + v·tan α)·radial + v·z: in the section, (r + v t, h0 + s v)
                    let dir = (t * c, s * c);
                    let n = (c * flip, -s * t * c * flip);
                    Some(((*r, h0), dir, n))
                }
                _ => None,
            }
        };
        let (l1, l2) = (line(sides[0])?, line(sides[1])?);
        let cen = (major, 0.0);
        let foot = |l: ((f64, f64), (f64, f64), (f64, f64))| {
            let (p, d, _) = l;
            let s = (cen.0 - p.0) * d.0 + (cen.1 - p.1) * d.1;
            (p.0 + d.0 * s, p.1 + d.1 * s)
        };
        let (t1, t2) = (foot(l1), foot(l2));
        let dist = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        if (dist(t1, cen) - minor).abs() > SAME || (dist(t2, cen) - minor).abs() > SAME {
            return None;
        }
        // the sharp corner: where the two lines meet
        let ((p1, d1, n1), (p2, d2, n2)) = (l1, l2);
        let det = d1.0 * (-d2.1) - d1.1 * (-d2.0);
        if det.abs() < 1e-9 {
            return None;
        }
        let s = ((p2.0 - p1.0) * (-d2.1) - (p2.1 - p1.1) * (-d2.0)) / det;
        let l = (p1.0 + d1.0 * s, p1.1 + d1.1 * s);
        let u = |t: (f64, f64)| {
            let (x, y) = (t.0 - l.0, t.1 - l.1);
            let n = x.hypot(y);
            (x / n, y / n)
        };
        let dirs = [u(t1), u(t2)];
        let to3 = |v: (f64, f64)| add(mul(x0, v.0), mul(axis, v.1));
        let convex = Self::convex(to3(dirs[0]), to3(dirs[1]), to3(n1), to3(n2));
        // room along each face from the corner, in the section
        let room = |g: &Face, d: (f64, f64)| {
            points_of(self.b, g).iter().map(|&p| {
                let q = sect(p);
                (q.0 - l.0) * d.0 + (q.1 - l.1) * d.1
            }).fold(0.0, f64::max)
        };
        let fit = (room(sides[0], dirs[0]) / dist(t1, l)).min(room(sides[1], dirs[1]) / dist(t2, l));
        // the new round's centre must stay off the axis
        let half = (dirs[0].0 * dirs[1].0 + dirs[0].1 * dirs[1].1).clamp(-1.0, 1.0).acos() / 2.0;
        let bis = {
            let (x, y) = (dirs[0].0 + dirs[1].0, dirs[0].1 + dirs[1].1);
            let n = x.hypot(y);
            (x / n, y / n)
        };
        let off_axis = if bis.0 < 0.0 { l.0 * half.sin() / -bis.0 } else { f64::INFINITY };
        let max = (minor * fit).min(off_axis * 0.98) * 0.999;
        Some(Fillet {
            id: f.id,
            radius: minor,
            variable: None,
            convex,
            path: RoundPath::Ring { center, axis, corner: l },
            x: x0,
            y: axis,
            dirs,
            faces: [sides[0].id, sides[1].id],
            ends: [RoundEnd::Flat, RoundEnd::Flat],
            end_planes: [None, None],
            sections: Vec::new(),
            max_radius: Some(max),
            group: f.id,
        })
    }

    /// The angle edge `e` turns through about `axis` (through `center`, from `x0`).
    fn sweep(&self, e: u64, center: P3, axis: P3, x0: P3) -> f64 {
        let o = Options { linear_deflection: 0.002, ..Options::default() };
        let y0 = cross(axis, x0);
        let pts = discretize_edge(&self.b.edges[&e], &o).unwrap_or_default();
        let ang = |p: P3| {
            let d = sub(p, center);
            dot(d, y0).atan2(dot(d, x0))
        };
        let mut total = 0.0;
        for w in pts.windows(2) {
            let mut d = ang(w[1]) - ang(w[0]);
            while d > PI {
                d -= 2.0 * PI;
            }
            while d < -PI {
                d += 2.0 * PI;
            }
            total += d;
        }
        total
    }

    /// A freeform face blending two flat faces along their straight edge (a variable fillet):
    /// it meets each along a curve, and ends at flat faces square to the edge.
    fn variable(&self, f: &Face) -> Option<Fillet> {
        let across = self.across(f);
        let mut by_face: Vec<(&Face, Vec<u64>)> = Vec::new();
        for (e, g) in &across {
            match by_face.iter_mut().find(|(h, _)| h.id == g.id) {
                Some((_, es)) => es.push(*e),
                None => by_face.push((g, vec![*e])),
            }
        }
        let planes: Vec<(&Face, Vec<u64>, (P3, P3))> = by_face.into_iter().filter_map(|(g, es)| self.plane(g).map(|p| (g, es, p))).collect();
        if planes.len() != across.iter().map(|(_, g)| g.id).collect::<std::collections::HashSet<_>>().len() {
            return None; // something beside it is not flat
        }
        // the two sides: the pair of non-parallel planes whose line the others are square to
        for i in 0..planes.len() {
            for j in i + 1..planes.len() {
                let (n1, n2) = (planes[i].2 .0, planes[j].2 .0);
                let Some(dir) = unit(cross(n1, n2)) else { continue };
                let ends: Vec<usize> = (0..planes.len()).filter(|&k| k != i && k != j).collect();
                if ends.len() != 2 || !ends.iter().all(|&k| norm(cross(planes[k].2 .0, dir)) < 1e-6) {
                    continue;
                }
                return self.variable_between(f, [&planes[i], &planes[j]], [&planes[ends[0]], &planes[ends[1]]], dir);
            }
        }
        None
    }

    #[allow(clippy::type_complexity)]
    fn variable_between(&self, f: &Face, sides: [&(&Face, Vec<u64>, (P3, P3)); 2], ends: [&(&Face, Vec<u64>, (P3, P3)); 2], dir: P3) -> Option<Fillet> {
        let o = Options { linear_deflection: 0.01, ..Options::default() };
        let (pl1, pl2) = (sides[0].2, sides[1].2);
        // a point on the line where the two planes meet
        let base = corner_point(mul(add(pl1.1, pl2.1), 0.5), [pl1.1, pl2.1], [pl1, pl2]);
        let curve = |es: &[u64]| -> Vec<P3> { es.iter().flat_map(|e| discretize_edge(&self.b.edges[e], &o).unwrap_or_default()).collect() };
        let (c1, c2) = (curve(&sides[0].1), curve(&sides[1].1));
        if c1.len() < 2 || c2.len() < 2 {
            return None;
        }
        let along = |p: P3| dot(sub(p, base), dir);
        let t_of_plane = |pl: (P3, P3)| dot(sub(pl.1, base), pl.0) / dot(dir, pl.0);
        let (mut ta, mut tb) = (t_of_plane(ends[0].2), t_of_plane(ends[1].2));
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        // a point of a curve at a position along the edge, between its samples
        let at = |c: &[P3], t: f64| -> P3 {
            let mut best = c[0];
            for w in c.windows(2) {
                let (a, b) = (along(w[0]), along(w[1]));
                if (a - t) * (b - t) <= 0.0 && (a - b).abs() > 1e-12 {
                    let s = (t - a) / (b - a);
                    return add(w[0], mul(sub(w[1], w[0]), s));
                }
                if (along(best) - t).abs() > (a - t).abs() {
                    best = w[0];
                }
            }
            best
        };
        let n = ((c1.len().max(c2.len())) * 2).clamp(8, 400);
        let mut sections = Vec::with_capacity(n + 1);
        let mut radii = (f64::INFINITY, 0.0f64);
        let mut dirs = [(1.0, 0.0), (0.0, 1.0)];
        let x = {
            let p = at(&c1, (ta + tb) / 2.0);
            let l = add(base, mul(dir, along(p)));
            unit(sub(p, l))?
        };
        let y = cross(dir, x);
        for k in 0..=n {
            let t = ta + (tb - ta) * k as f64 / n as f64;
            let l = add(base, mul(dir, t));
            let (a, b) = (at(&c1, t), at(&c2, t));
            let (ua, ub) = (unit(sub(a, l))?, unit(sub(b, l))?);
            let half = dot(ua, ub).clamp(-1.0, 1.0).acos() / 2.0;
            let r = norm(sub(a, l)).min(norm(sub(b, l))) * half.tan();
            radii = (radii.0.min(r), radii.1.max(r));
            if k == n / 2 {
                dirs = [(dot(ua, x), dot(ua, y)), (dot(ub, x), dot(ub, y))];
            }
            sections.push([l, a, b]);
        }
        let l0 = sections[0][0];
        let to3 = |v: (f64, f64)| add(mul(x, v.0), mul(y, v.1));
        let convex = Self::convex(to3(dirs[0]), to3(dirs[1]), pl1.0, pl2.0);
        let half = (dirs[0].0 * dirs[1].0 + dirs[0].1 * dirs[1].1).clamp(-1.0, 1.0).acos() / 2.0;
        let room = [0, 1].map(|i| self.room(sides[i].0, sections[n / 2][0], to3(dirs[i])));
        let max = room[0].min(room[1]) * half.tan() * 0.999;
        Some(Fillet {
            id: f.id,
            radius: radii.1,
            variable: Some(radii),
            convex,
            path: RoundPath::Line { start: l0, dir, length: tb - ta },
            x,
            y,
            dirs,
            faces: [sides[0].0.id, sides[1].0.id],
            ends: [RoundEnd::Flat, RoundEnd::Flat],
            end_planes: [ends[0].2, ends[1].2].map(|(n, p)| Some((n, p))),
            sections,
            max_radius: Some(max),
            group: f.id,
        })
    }

    /// Ball corners where three straight rounds of one radius meet: they and their rounds become
    /// one set. A set with anything it cannot rebuild cannot be resized.
    fn corners(&self, fillets: &mut [Fillet]) -> Vec<Corner> {
        let mut at: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, f) in fillets.iter().enumerate() {
            for e in f.ends {
                if let RoundEnd::Corner(c) = e {
                    at.entry(c).or_default().push(i);
                }
            }
        }
        let mut corners = Vec::new();
        let mut good: HashMap<u64, bool> = HashMap::new();
        let mut ids: Vec<u64> = at.keys().copied().collect();
        ids.sort_unstable();
        for c in ids {
            let members = &at[&c];
            let Some(face) = self.b.shells.iter().flat_map(|s| &s.faces).find(|f| f.id == c) else { continue };
            let mut planes: Vec<u64> = members.iter().flat_map(|&i| fillets[i].faces).collect();
            planes.sort_unstable();
            planes.dedup();
            let faces: Vec<(P3, P3)> = planes
                .iter()
                .filter_map(|id| self.b.shells.iter().flat_map(|s| &s.faces).find(|f| f.id == *id))
                .filter_map(|f| self.plane(f))
                .collect();
            let convex = members.iter().all(|&i| fillets[i].convex);
            let alike = members.iter().all(|&i| fillets[i].convex == convex && fillets[i].variable.is_none());
            // two or three rounds of one kind, among three flat faces
            let ok = (2..=3).contains(&members.len()) && planes.len() == 3 && faces.len() == 3 && alike;
            good.insert(c, ok);
            if !ok {
                continue;
            }
            // into the material: against the outward normals
            let planes3 = [0, 1, 2].map(|k| (mul(faces[k].0, -1.0), faces[k].1));
            let Some(vertex) = solve3(planes3.map(|(n, p)| (n, dot(n, p)))) else {
                good.insert(c, false);
                continue;
            };
            let s = if convex { 1.0 } else { -1.0 };
            let largest = members.iter().map(|&i| fillets[i].radius).fold(0.0, f64::max);
            // a ball: its rounds' radius, centred that far into the material from each face (or out
            // of it, inside)
            let ball = match &face.surface {
                Surface::Sphere { frame, r } => {
                    let centre = solve3(planes3.map(|(n, p)| (n, dot(n, p) + s * r)));
                    members.iter().all(|&i| (fillets[i].radius - r).abs() < SAME) && centre.is_some_and(|q| norm(sub(q, frame.origin)) < 10.0 * SAME)
                }
                _ => false,
            };
            // how far the corner's own face reaches from the faces (a blend can reach past its rounds)
            let reach = points_of(self.b, face)
                .iter()
                .map(|&p| planes3.iter().map(|&(n, q)| s * dot(n, sub(p, q))).fold(0.0, f64::max))
                .fold(largest, f64::max);
            corners.push(Corner { id: c, vertex, planes: planes3, radius: largest, convex, ball, extent: reach });
        }
        // sets: rounds joined through their corners
        let mut parent: Vec<usize> = (0..fillets.len()).collect();
        fn root(p: &mut [usize], i: usize) -> usize {
            if p[i] != i {
                let r = root(p, p[i]);
                p[i] = r;
            }
            p[i]
        }
        for members in at.values() {
            for w in members.windows(2) {
                let (a, b) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
                parent[a] = b;
            }
        }
        let mut sets: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..fillets.len() {
            let r = root(&mut parent, i);
            sets.entry(r).or_default().push(i);
        }
        for members in sets.values() {
            let group = members.iter().map(|&i| fillets[i].id).min().unwrap();
            let corners_ok = members.iter().all(|&i| {
                fillets[i].ends.iter().all(|e| match e {
                    RoundEnd::Corner(c) => good.get(c).copied().unwrap_or(false),
                    _ => true,
                })
            });
            let all_fit = members.iter().all(|&i| fillets[i].max_radius.is_some());
            for &i in members {
                fillets[i].group = group;
                if !(corners_ok && all_fit) {
                    fillets[i].max_radius = None;
                }
            }
        }
        corners
    }
}

fn on_axis(p: P3, center: P3, axis: P3) -> bool {
    let d = sub(p, center);
    norm(sub(d, mul(axis, dot(d, axis)))) < SAME
}

/// Where the two planes meet, nearest `c` (a point square to both through `c`'s line).
pub(crate) fn corner_point(c: P3, touch: [P3; 2], planes: [(P3, P3); 2]) -> P3 {
    let (n0, n1) = (planes[0].0, planes[1].0);
    let axis = unit(cross(n0, n1)).unwrap_or([0.0, 0.0, 1.0]);
    let u = crate::holes::square_to(axis);
    let v = cross(axis, u);
    let rhs = [dot(n0, sub(touch[0], c)), dot(n1, sub(touch[1], c))];
    let m = [[dot(n0, u), dot(n0, v)], [dot(n1, u), dot(n1, v)]];
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    let a = (rhs[0] * m[1][1] - m[0][1] * rhs[1]) / det;
    let b = (m[0][0] * rhs[1] - rhs[0] * m[1][0]) / det;
    add(c, add(mul(u, a), mul(v, b)))
}

/// The point on three planes (normal, offset: n·p = offset).
pub(crate) fn solve3(p: [(P3, f64); 3]) -> Option<P3> {
    let [(a, da), (b, db), (c, dc)] = p;
    let det = dot(a, cross(b, c));
    if det.abs() < 1e-12 {
        return None;
    }
    let x = add(add(mul(cross(b, c), da), mul(cross(c, a), db)), mul(cross(a, b), dc));
    Some(mul(x, 1.0 / det))
}
