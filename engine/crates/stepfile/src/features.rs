//! What 3DTools can change in a solid from a STEP file, found in its exact geometry: round holes
//! (`holes.rs`), rounded edges and their rounded corners (`rounds.rs`), and flat faces with what
//! lies beside each (for pushing or pulling them while stretching their neighbours).

use std::collections::HashMap;

use crate::geom::Surface;
use crate::holes::{Hole, holes_of};
use crate::mesh::discretize_edge;
use crate::model::{Brep, Decoder, Face, Loop, P3, Transform, add, cross, decode_model, dot, mul, norm, sub, unit};
use crate::read::placed_solids;
use crate::rounds::{Corner, Fillet, RoundPath, rounds_of};
use crate::{Error, Options, p21};

/// What lies across one edge of a flat face, for stretching it when the face moves.
#[derive(Debug, Clone, PartialEq)]
pub enum Beside {
    /// A flat face (its outward normal and a point on it): it is extended or cut back.
    Plane { normal: P3, point: P3 },
    /// A cylinder or cone about an axis square to the face (through `origin`, `radius` there,
    /// widening by `slope` mm per mm along `axis`; a cone's `apex`): it is extended or cut back
    /// along its own lines.
    Axial { axis: P3, origin: P3, radius: f64, slope: f64, apex: Option<P3> },
    /// A rounded edge (by its face's STEP id): it moves with the face.
    Round { id: u64 },
    /// Any other surface made of straight lines along the face's normal (an extrusion along it,
    /// or a freeform surface that is one, as some programs write cylinders): it is extended or
    /// cut back along them.
    Wall,
    /// Anything else: the face cannot stretch it.
    Other,
}

/// Whether a freeform surface is made of straight lines along `n`: along one of its directions,
/// its control points differ only along `n` (and share a weight), so each line of it there is
/// straight along `n`.
fn ruled_along(s: &crate::geom::Nurbs2, n: P3) -> bool {
    let point = |c: &[f64; 4]| [c[0] / c[3], c[1] / c[3], c[2] / c[3]];
    let same = |a: &[f64; 4], b: &[f64; 4]| {
        let d = sub(point(b), point(a));
        (a[3] - b[3]).abs() < 1e-9 * a[3].abs().max(1.0) && norm(sub(d, mul(n, dot(d, n)))) < 1e-7
    };
    let rows = !s.ctrl.is_empty() && s.ctrl.iter().all(|r| r.windows(2).all(|w| same(&w[0], &w[1])));
    let cols = s.ctrl.windows(2).all(|w| w[0].len() == w[1].len() && w[0].iter().zip(&w[1]).all(|(a, b)| same(a, b)));
    (rows && s.dv >= 1) || (cols && s.ctrl.len() >= 2 && s.du >= 1)
}

/// A flat face, in the file's placed coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatFace {
    pub id: u64,
    /// Pointing out of the material.
    pub normal: P3,
    /// The middle of its outline.
    pub center: P3,
    pub area: f64,
    /// Its boundaries as closed polylines (the outer one first).
    pub loops: Vec<Vec<P3>>,
    /// The faces across its edges (by STEP id), and what each is.
    pub beside: Vec<(u64, Beside)>,
}

impl FlatFace {
    /// Whether `p` lies on the face: within `tol` of its plane and inside its outline.
    pub fn contains(&self, p: P3, tol: f64) -> bool {
        if dot(sub(p, self.center), self.normal).abs() > tol {
            return false;
        }
        let (x, y) = plane_axes(self.normal);
        let flat = |q: P3| (dot(sub(q, self.center), x), dot(sub(q, self.center), y));
        let (px, py) = flat(p);
        let mut inside = false;
        for l in &self.loops {
            let pts: Vec<(f64, f64)> = l.iter().map(|&q| flat(q)).collect();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

/// Everything changeable in one solid.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Features {
    /// Largest first.
    pub holes: Vec<Hole>,
    /// Largest first.
    pub fillets: Vec<Fillet>,
    /// Rounded corners joining sets of rounds.
    pub corners: Vec<Corner>,
    pub faces: Vec<FlatFace>,
}

/// The features of solid `index` of a STEP file (numbered as `read_step`'s solids).
pub fn find_features(bytes: &[u8], index: usize) -> Result<Features, Error> {
    let mut all = features_in(bytes, Some(index))?;
    all.pop().ok_or(Error::Invalid { id: 0, msg: format!("the file has no solid {}", index + 1) })
}

/// The features of every solid of a STEP file, in `read_step`'s order.
pub fn find_all_features(bytes: &[u8]) -> Result<Vec<Features>, Error> {
    features_in(bytes, None)
}

fn features_in(bytes: &[u8], only: Option<usize>) -> Result<Vec<Features>, Error> {
    let x = p21::parse(bytes)?;
    let model = decode_model(&x)?;
    let d = Decoder::new(&x);
    let placed = placed_solids(&model)?;
    let mut out = Vec::new();
    for (k, (brep, units, transform, _)) in placed.iter().enumerate() {
        if only.is_some_and(|i| i != k) {
            continue;
        }
        if d.first(*brep)?.name == "TESSELLATED_SOLID" {
            out.push(Features::default()); // triangles only: no exact surfaces to find things in
            continue;
        }
        let b = d.brep(*brep, *units)?;
        out.push(placed_features(&b, transform));
    }
    Ok(out)
}

fn placed_features(b: &Brep, t: &Transform) -> Features {
    let dir = |v: P3| sub(t.apply(v), t.apply([0.0; 3]));
    let scale = norm(dir([1.0, 0.0, 0.0]));
    let mut holes = holes_of(b);
    for h in &mut holes {
        h.start = t.apply(h.start);
        h.end = t.apply(h.end);
        h.diameter *= scale;
    }
    holes.sort_by(|a, b| b.diameter.total_cmp(&a.diameter).then(a.id.cmp(&b.id)));
    let (mut fillets, mut corners) = rounds_of(b);
    let round_faces: HashMap<u64, u64> = fillets.iter().map(|f| (f.id, f.id)).collect();
    for f in &mut fillets {
        f.path = match &f.path {
            RoundPath::Line { start, dir: d, length } => RoundPath::Line { start: t.apply(*start), dir: unit(dir(*d)).unwrap_or(*d), length: length * scale },
            RoundPath::Ring { center, axis, corner } => RoundPath::Ring { center: t.apply(*center), axis: unit(dir(*axis)).unwrap_or(*axis), corner: (corner.0 * scale, corner.1 * scale) },
        };
        f.x = unit(dir(f.x)).unwrap_or(f.x);
        f.y = unit(dir(f.y)).unwrap_or(f.y);
        f.radius *= scale;
        f.variable = f.variable.map(|(a, b)| (a * scale, b * scale));
        f.max_radius = f.max_radius.map(|r| r * scale);
        for s in &mut f.sections {
            *s = s.map(|p| t.apply(p));
        }
        f.end_planes = f.end_planes.map(|e| e.map(|(n, p)| (unit(dir(n)).unwrap_or(n), t.apply(p))));
    }
    fillets.sort_by(|a, b| b.radius.total_cmp(&a.radius).then(a.id.cmp(&b.id)));
    for c in &mut corners {
        c.vertex = t.apply(c.vertex);
        c.planes = c.planes.map(|(n, p)| (unit(dir(n)).unwrap_or(n), t.apply(p)));
        c.radius *= scale;
    }
    let mut faces = flat_faces(b, &round_faces);
    for f in &mut faces {
        f.normal = unit(dir(f.normal)).unwrap_or(f.normal);
        f.center = t.apply(f.center);
        f.area *= scale * scale;
        for l in &mut f.loops {
            for p in l.iter_mut() {
                *p = t.apply(*p);
            }
        }
        for (_, beside) in &mut f.beside {
            match beside {
                Beside::Plane { normal, point } => {
                    *normal = unit(dir(*normal)).unwrap_or(*normal);
                    *point = t.apply(*point);
                }
                Beside::Axial { axis, origin, radius, apex, .. } => {
                    *axis = unit(dir(*axis)).unwrap_or(*axis);
                    *origin = t.apply(*origin);
                    *radius *= scale;
                    *apex = apex.map(|p| t.apply(p));
                }
                _ => {}
            }
        }
    }
    Features { holes, fillets, corners, faces }
}

fn edges_of(f: &Face) -> impl Iterator<Item = u64> + '_ {
    f.loops.iter().flat_map(|(l, _)| match l {
        Loop::Edges(list) => list.iter().map(|&(e, _)| e).collect::<Vec<_>>(),
        Loop::Vertex(_) => Vec::new(),
    })
}

/// The face's normal pointing out of the material, for a plane.
fn plane_normal(f: &Face, reversed: bool) -> Option<(P3, P3)> {
    match &f.surface {
        Surface::Plane(frame) => Some((frame.origin, if f.same_sense != reversed { frame.z } else { mul(frame.z, -1.0) })),
        _ => None,
    }
}

/// Two directions square to `n` and to each other.
pub fn plane_axes(n: P3) -> (P3, P3) {
    let x = crate::holes::square_to(n);
    (x, cross(n, x))
}

fn flat_faces(b: &Brep, rounds: &HashMap<u64, u64>) -> Vec<FlatFace> {
    let o = Options { linear_deflection: 0.05, ..Options::default() };
    let mut users: HashMap<u64, Vec<(&Face, bool)>> = HashMap::new();
    for s in &b.shells {
        for f in &s.faces {
            for e in edges_of(f) {
                users.entry(e).or_default().push((f, s.reversed));
            }
        }
    }
    let mut out = Vec::new();
    for s in &b.shells {
        for f in &s.faces {
            let Some((origin, normal)) = plane_normal(f, s.reversed) else { continue };
            let mut loops = Vec::new();
            for (l, _) in &f.loops {
                let Loop::Edges(list) = l else { continue };
                let mut pts: Vec<P3> = Vec::new();
                for &(id, forward) in list {
                    let Ok(mut seg) = discretize_edge(&b.edges[&id], &o) else { continue };
                    if !forward {
                        seg.reverse();
                    }
                    if !pts.is_empty() {
                        seg.remove(0);
                    }
                    pts.extend(seg);
                }
                if pts.len() >= 3 {
                    loops.push(pts);
                }
            }
            if loops.is_empty() {
                continue;
            }
            let (x, y) = plane_axes(normal);
            let area_of = |l: &Vec<P3>| {
                let q: Vec<(f64, f64)> = l.iter().map(|&p| (dot(sub(p, origin), x), dot(sub(p, origin), y))).collect();
                (0..q.len()).map(|i| q[i].0 * q[(i + 1) % q.len()].1 - q[(i + 1) % q.len()].0 * q[i].1).sum::<f64>().abs() / 2.0
            };
            loops.sort_by(|a, b| area_of(b).total_cmp(&area_of(a)));
            let area = area_of(&loops[0]) - loops[1..].iter().map(area_of).sum::<f64>();
            let n = loops[0].len() as f64;
            let center = mul(loops[0].iter().fold([0.0; 3], |a, &p| add(a, p)), 1.0 / n);
            let center = sub(center, mul(normal, dot(sub(center, origin), normal)));
            // what lies across each edge
            let mut beside: Vec<(u64, Beside)> = Vec::new();
            for e in edges_of(f) {
                for &(g, rev) in users.get(&e).into_iter().flatten() {
                    if g.id == f.id || beside.iter().any(|(id, _)| *id == g.id) {
                        continue;
                    }
                    let kind = if rounds.contains_key(&g.id) {
                        Beside::Round { id: g.id }
                    } else {
                        match &g.surface {
                            Surface::Plane(_) => {
                                let (p, n) = plane_normal(g, rev).unwrap();
                                Beside::Plane { normal: n, point: p }
                            }
                            Surface::Cylinder { frame, r } if norm(cross(frame.z, normal)) < 1e-9 => {
                                Beside::Axial { axis: frame.z, origin: frame.origin, radius: *r, slope: 0.0, apex: None }
                            }
                            Surface::Cone { frame, r, half_angle } if norm(cross(frame.z, normal)) < 1e-9 && half_angle.tan().abs() > 1e-12 => {
                                let slope = half_angle.tan();
                                Beside::Axial { axis: frame.z, origin: frame.origin, radius: *r, slope, apex: Some(add(frame.origin, mul(frame.z, -r / slope))) }
                            }
                            Surface::Extrusion { dir, .. } if norm(cross(*dir, normal)) < 1e-9 => Beside::Wall,
                            Surface::Nurbs(s) if ruled_along(s, normal) => Beside::Wall,
                            _ => Beside::Other,
                        }
                    };
                    beside.push((g.id, kind));
                }
            }
            out.push(FlatFace { id: f.id, normal, center, area, loops, beside });
        }
    }
    out
}
