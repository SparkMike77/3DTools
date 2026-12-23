//! Geodesic domes (docs/geodesic-domes): an icosahedron standing on a vertex, each face cut into
//! frequency x frequency triangles pushed out onto the sphere (class I), cut off at a level base,
//! then built from struts along every edge, hubs at every vertex and panels in the solid faces.

use std::collections::HashMap;

use manifold::linalg::Vec3;
use manifold::manifold::Manifold;
use manifold::types::{Error, MeshGLP, OpType};
use serde_json::json;

use crate::{Inputs, Maker, Param, Solid, Values};
use forms::P3;

/// The dome's lines: points (mm, base ring at z = 0 on the struts' centre lines, centred on the
/// z axis), edges, faces (in a fixed order, so face numbers stay the same for the same
/// frequency and fraction), and what levelling the base did.
#[derive(Clone, Debug)]
pub struct Dome {
    pub v: Vec<P3>,
    pub edges: Vec<[u32; 2]>,
    pub faces: Vec<[u32; 3]>,
    /// vertices on the base ring (empty for a full sphere)
    pub base: Vec<u32>,
    /// how far the furthest base vertex moved to make the base level (mm)
    pub levelled: f64,
    pub radius: f64,
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3) -> P3 {
    mul(a, 1.0 / len(a))
}

/// The icosahedron standing on a vertex: 12 unit points, 20 faces wound outward.
fn icosahedron() -> (Vec<P3>, Vec<[u32; 3]>) {
    let z = 1.0 / 5f64.sqrt();
    let r = 2.0 * z;
    let mut v = vec![[0.0, 0.0, 1.0]];
    for k in 0..5 {
        let a = std::f64::consts::TAU * k as f64 / 5.0;
        v.push([r * a.cos(), r * a.sin(), z]);
    }
    for k in 0..5 {
        let a = std::f64::consts::TAU * (k as f64 + 0.5) / 5.0;
        v.push([r * a.cos(), r * a.sin(), -z]);
    }
    v.push([0.0, 0.0, -1.0]);
    let mut f = vec![];
    for k in 0..5u32 {
        let (u, un) = (1 + k, 1 + (k + 1) % 5);
        let (l, ln) = (6 + k, 6 + (k + 1) % 5);
        f.push([0, u, un]);
        f.push([u, l, un]);
        f.push([un, l, ln]);
        f.push([11, ln, l]);
    }
    (v, f)
}

/// The whole sphere, `freq` x `freq` triangles to each icosahedron face, on the unit sphere.
fn sphere(freq: usize) -> (Vec<P3>, Vec<[u32; 3]>) {
    let (iv, ifc) = icosahedron();
    let mut v: Vec<P3> = vec![];
    let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
    let mut point = |p: P3| -> u32 {
        let p = unit(p);
        let key = p.map(|x| (x * 1e9).round() as i64);
        *ids.entry(key).or_insert_with(|| {
            v.push(p);
            (v.len() - 1) as u32
        })
    };
    let mut f = vec![];
    let n = freq as f64;
    for t in &ifc {
        let (a, b, c) = (iv[t[0] as usize], iv[t[1] as usize], iv[t[2] as usize]);
        let at = |i: usize, j: usize| add(a, add(mul(sub(b, a), i as f64 / n), mul(sub(c, a), j as f64 / n)));
        // row i from a towards b, position j towards c
        let mut grid = vec![vec![0u32; freq + 1]; freq + 1];
        for i in 0..=freq {
            for j in 0..=freq - i {
                grid[i][j] = point(at(i, j));
            }
        }
        for i in 0..freq {
            for j in 0..freq - i {
                f.push([grid[i][j], grid[i + 1][j], grid[i][j + 1]]);
                if j + 1 < freq - i + 1 && i + 1 + j < freq {
                    f.push([grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]]);
                }
            }
        }
    }
    (v, f)
}

/// The dome's lines for a sphere of `diameter` (mm), `freq` triangles to an icosahedron edge,
/// `fraction` of the sphere's height kept (1 = the full sphere).
pub fn lines(diameter: f64, freq: usize, fraction: f64) -> Result<Dome, String> {
    if !(1..=12).contains(&freq) {
        return Err("the frequency must be 1 to 12".into());
    }
    if !(diameter > 0.0) {
        return Err("the diameter must be more than 0".into());
    }
    let (mut v, all) = sphere(freq);
    let radius = diameter / 2.0;
    let (faces, base, z0) = if fraction >= 0.999 {
        let low = v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        (all, vec![], low)
    } else {
        // the cut at the ring of vertices that needs the least levelling, close to the fraction
        let target = 1.0 - 2.0 * fraction;
        let mut heights: Vec<f64> = v.iter().map(|p| p[2]).collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let mut best: Option<(f64, Vec<[u32; 3]>, Vec<u32>, f64)> = None;
        for &z in &heights {
            let kept: Vec<[u32; 3]> = all.iter().copied().filter(|t| t.iter().all(|&i| v[i as usize][2] >= z - 1e-9)).collect();
            if kept.is_empty() || kept.len() == all.len() {
                continue;
            }
            let base = boundary(&kept);
            if base.is_empty() {
                continue;
            }
            let shift = base.iter().map(|&i| v[i as usize][2] - z).fold(0.0, f64::max);
            let score = shift + (z - target).abs();
            if best.as_ref().is_none_or(|b| score < b.0 - 1e-9) {
                best = Some((score, kept, base, z));
            }
        }
        let (_, kept, base, z) = best.ok_or("no level cut found")?;
        (kept, base, z)
    };
    let mut levelled = 0.0f64;
    for &i in &base {
        levelled = levelled.max((v[i as usize][2] - z0) * radius);
        v[i as usize][2] = z0;
    }
    // keep only the points used, in first-use order
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut pts = vec![];
    let mut renum = |i: u32| -> u32 {
        *map.entry(i).or_insert_with(|| {
            pts.push(v[i as usize]);
            (pts.len() - 1) as u32
        })
    };
    let faces: Vec<[u32; 3]> = faces.iter().map(|t| t.map(&mut renum)).collect();
    let base: Vec<u32> = base.iter().map(|&i| map[&i]).collect();
    let pts: Vec<P3> = pts.into_iter().map(|p| [p[0] * radius, p[1] * radius, (p[2] - z0) * radius]).collect();
    let mut edges: Vec<[u32; 2]> = vec![];
    let mut seen = std::collections::HashSet::new();
    for t in &faces {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if seen.insert((a.min(b), a.max(b))) {
                edges.push([a.min(b), a.max(b)]);
            }
        }
    }
    Ok(Dome { v: pts, edges, faces, base, levelled, radius })
}

/// The vertices on edges used by only one of `faces`.
fn boundary(faces: &[[u32; 3]]) -> Vec<u32> {
    let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for t in faces {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut out: Vec<u32> = count.iter().filter(|e| *e.1 == 1).flat_map(|(&(a, b), _)| [a, b]).collect();
    out.sort();
    out.dedup();
    out
}

impl Dome {
    /// Strut lengths (mm) A, B, C... from the shortest, with how many of each, and each edge's
    /// letter index.
    pub fn strut_types(&self) -> (Vec<(f64, usize)>, Vec<usize>) {
        let lens: Vec<f64> = self.edges.iter().map(|e| len(sub(self.v[e[0] as usize], self.v[e[1] as usize]))).collect();
        let tol = 1e-6 * self.radius;
        let mut kinds: Vec<f64> = vec![];
        for &l in &lens {
            if !kinds.iter().any(|&k| (k - l).abs() < tol) {
                kinds.push(l);
            }
        }
        kinds.sort_by(f64::total_cmp);
        let of: Vec<usize> = lens.iter().map(|&l| kinds.iter().position(|&k| (k - l).abs() < tol).unwrap()).collect();
        let types = kinds.iter().enumerate().map(|(i, &l)| (l, of.iter().filter(|&&k| k == i).count())).collect();
        (types, of)
    }

    /// How many hubs have 3, 4, 5, 6... struts.
    pub fn hub_counts(&self) -> Vec<(usize, usize)> {
        let mut deg = vec![0usize; self.v.len()];
        for e in &self.edges {
            deg[e[0] as usize] += 1;
            deg[e[1] as usize] += 1;
        }
        let mut out: Vec<(usize, usize)> = vec![];
        for d in deg {
            match out.iter_mut().find(|x| x.0 == d) {
                Some(x) => x.1 += 1,
                None => out.push((d, 1)),
            }
        }
        out.sort();
        out
    }

    /// The footprint diameter (widest base ring point x 2) and the height (centre lines).
    pub fn footprint(&self) -> (f64, f64) {
        let h = self.v.iter().map(|p| p[2]).fold(0.0, f64::max);
        let w = self.v.iter().filter(|p| p[2] < 1e-6).map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt()).fold(0.0, f64::max);
        (if self.base.is_empty() { 2.0 * self.radius } else { 2.0 * w }, h)
    }

    /// Where the sphere's centre is (the struts' outward directions point away from it).
    pub fn centre(&self) -> P3 {
        let top = self.v.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        [0.0, 0.0, top - self.radius]
    }
}

// --- solids ----------------------------------------------------------------------------------

/// A closed solid between two matching convex polygons (`bottom` and `top` in the same order),
/// wound outward.
fn prism(bottom: &[P3], top: &[P3]) -> Solid {
    let n = bottom.len() as u32;
    let mut v: Vec<P3> = bottom.to_vec();
    v.extend_from_slice(top);
    let mut f = vec![];
    for k in 1..n - 1 {
        f.push([0, k + 1, k]);
        f.push([n, n + k, n + k + 1]);
    }
    for k in 0..n {
        let j = (k + 1) % n;
        f.push([k, j, n + j]);
        f.push([k, n + j, n + k]);
    }
    let vol: f64 = f.iter().map(|t| dot(v[t[0] as usize], cross(v[t[1] as usize], v[t[2] as usize]))).sum();
    if vol < 0.0 {
        for t in &mut f {
            t.swap(1, 2);
        }
    }
    Solid::new(v, f, "")
}

/// A strut from `p` to `q`, `w` wide: `sides` sides (4: square, one face towards `out`).
fn strut(p: P3, q: P3, w: f64, sides: usize, out: P3) -> Solid {
    let d = unit(sub(q, p));
    let a = unit(sub(out, mul(d, dot(out, d))));
    let b = cross(d, a);
    let r = if sides == 4 { w / 2.0 * 2f64.sqrt() } else { w / 2.0 / (std::f64::consts::PI / sides as f64).cos() };
    let phase = std::f64::consts::PI / sides as f64;
    let ring = |c: P3| -> Vec<P3> {
        (0..sides).map(|k| {
            let t = phase + std::f64::consts::TAU * k as f64 / sides as f64;
            add(c, add(mul(a, r * t.cos()), mul(b, r * t.sin())))
        }).collect()
    };
    prism(&ring(p), &ring(q))
}

/// A flat triangular panel over face `t`, `thick` thick, its outer face `outer` mm out from the
/// face's plane along the outward normal.
fn panel(t: [P3; 3], thick: f64, outer: f64, centre: P3) -> Solid {
    let mut n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    if dot(n, sub(t[0], centre)) < 0.0 {
        n = mul(n, -1.0);
    }
    let lo: Vec<P3> = t.iter().map(|&p| add(p, mul(n, outer - thick))).collect();
    let hi: Vec<P3> = t.iter().map(|&p| add(p, mul(n, outer))).collect();
    prism(&lo, &hi)
}

fn import(m: &Solid) -> Result<Manifold, String> {
    let mut ids: HashMap<[u64; 3], u32> = HashMap::new();
    let mut verts: Vec<f64> = vec![];
    let remap: Vec<u32> = m.v.iter().map(|p| {
        let key = p.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
        *ids.entry(key).or_insert_with(|| {
            verts.extend_from_slice(p);
            (verts.len() / 3 - 1) as u32
        })
    }).collect();
    let tris: Vec<u32> = m.f.iter().flat_map(|t| t.map(|i| remap[i as usize])).collect();
    let mesh = MeshGLP::<f64, u32> { num_prop: 3, vert_properties: verts, tri_verts: tris, ..Default::default() };
    let out = Manifold::from_mesh_glp(&mesh);
    match out.status() {
        Error::NoError => Ok(out),
        e => Err(format!("a dome piece could not be made: {e:?}")),
    }
}

fn export(x: &Manifold, name: &str) -> Solid {
    let g = x.get_mesh_glp::<f64, u32>(-1);
    let n = g.num_prop as usize;
    let v: Vec<P3> = g.vert_properties.chunks(n).map(|c| [c[0], c[1], c[2]]).collect();
    let f = g.tri_verts.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    Solid::new(v, f, name)
}

/// The union of `parts`, which only overlap their neighbours: split in halves across the widest
/// spread of their centres, each half joined on its own thread (Manifold itself runs on one),
/// then the halves joined.
fn union_all(parts: Vec<Solid>) -> Result<Manifold, String> {
    let mut items: Vec<(P3, Solid)> = parts.into_iter().map(|s| {
        let n = s.v.len().max(1) as f64;
        let c = s.v.iter().fold([0.0; 3], |a, p| add(a, *p));
        (mul(c, 1.0 / n), s)
    }).collect();
    fn go(items: &mut [(P3, Solid)], depth: u32) -> Result<Manifold, String> {
        if items.len() <= 12 {
            let ms = items.iter().map(|(_, s)| import(s)).collect::<Result<Vec<_>, _>>()?;
            return Ok(Manifold::batch_boolean(&ms, OpType::Add));
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for (c, _) in items.iter() {
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
        items.sort_by(|a, b| a.0[axis].total_cmp(&b.0[axis]));
        let mid = items.len() / 2;
        let (left, right) = items.split_at_mut(mid);
        let (a, b) = if depth < 4 {
            std::thread::scope(|s| {
                let h = s.spawn(|| go(left, depth + 1));
                let b = go(right, depth + 1);
                (h.join().unwrap_or_else(|_| Err("a dome piece failed".into())), b)
            })
        } else {
            (go(left, depth + 1), go(right, depth + 1))
        };
        Ok(a?.union(&b?))
    }
    go(&mut items, 0)
}

/// The settings a dome is built with.
#[derive(Clone, Debug)]
pub struct Build {
    pub strut: f64,
    pub sides: usize,
    pub hub: f64,
    pub panel: f64,
    /// "outer" | "middle" | "inner"
    pub panel_at: String,
    /// which faces are solid
    pub solid: Vec<bool>,
}

/// The dome in one piece: struts, hubs and the solid faces' panels unioned, the base cut flat
/// and standing on z = 0.
pub fn one_piece(d: &Dome, b: &Build, name: &str) -> Result<Solid, String> {
    let c = d.centre();
    let mut parts = vec![];
    for e in &d.edges {
        let (p, q) = (d.v[e[0] as usize], d.v[e[1] as usize]);
        let out = sub(mul(add(p, q), 0.5), c);
        parts.push(strut(p, q, b.strut, b.sides, out));
    }
    let hub = forms::shapes::sphere(b.hub / 2.0, 12);
    for p in &d.v {
        parts.push(crate::geom::translated(hub.clone(), p[0], p[1], p[2]));
    }
    let outer = match b.panel_at.as_str() {
        "outer" => b.strut / 2.0,
        "inner" => -b.strut / 2.0 + b.panel,
        _ => b.panel / 2.0,
    };
    for (t, &s) in d.faces.iter().zip(&b.solid) {
        if s {
            parts.push(panel(t.map(|i| d.v[i as usize]), b.panel, outer, c));
        }
    }
    let all = union_all(parts)?;
    // flat base: cut where the base struts have a real flat to stand on
    let cut = -base_lift(b);
    let all = all.trim_by_plane(Vec3::new(0.0, 0.0, 1.0), cut).translate(Vec3::new(0.0, 0.0, -cut));
    match all.status() {
        Error::NoError => Ok(export(&all, name)),
        e => Err(format!("the dome could not be joined: {e:?}")),
    }
}

/// The fraction a setting stands for.
pub fn fraction_of(s: &str) -> f64 {
    match s {
        "3/8" => 0.375,
        "5/8" => 0.625,
        "full" => 1.0,
        _ => 0.5,
    }
}

/// What the face choices were made for: they only apply to the same frequency and fraction
/// (other settings keep the faces' numbers).
pub fn faces_key(v: &Values) -> String {
    format!("{}:{}", v.i("frequency").clamp(1, 12), v.s("fraction"))
}

/// The dome's lines and how it is built, from the maker's settings.
pub fn setup(v: &Values) -> Result<(Dome, Build), String> {
    let freq = v.i("frequency").clamp(1, 12) as usize;
    let d = lines(v.f("diameter"), freq, fraction_of(v.s("fraction")))?;
    let strut = v.f("strut");
    if strut <= 0.0 {
        return Err("the strut width must be more than 0".into());
    }
    let hub = if v.f("hub") > 0.0 { v.f("hub") } else { strut * 1.6 };
    let mut solid = vec![v.s("faces") == "solid"; d.faces.len()];
    if v.s("flip_for") == faces_key(v) {
        for i in v.s("flip").split(',').filter_map(|x| x.trim().parse::<usize>().ok()) {
            if let Some(s) = solid.get_mut(i) {
                *s = !*s;
            }
        }
    }
    let b = Build { strut, sides: if v.s("strut_shape") == "square" { 4 } else { 12 }, hub, panel: v.f("panel"), panel_at: v.s("panel_at").to_string(), solid };
    Ok((d, b))
}

/// How far the one-piece dome is raised after its base is cut flat (the lines' z = 0 is this
/// high above the plate).
pub fn base_lift(b: &Build) -> f64 {
    0.35 * b.strut.max(b.hub.min(b.strut * 1.2))
}

/// Each face's row: faces whose lowest corner is on the same ring of points (a band of up and
/// down triangles round the dome), counted from the bottom.
pub fn face_rows(d: &Dome) -> Vec<usize> {
    let (types, _) = d.strut_types();
    let tol = 0.2 * types.first().map(|t| t.0).unwrap_or(1.0);
    let mut zs: Vec<f64> = d.v.iter().map(|p| p[2]).collect();
    zs.sort_by(f64::total_cmp);
    let mut rings: Vec<f64> = vec![];
    for z in zs {
        if rings.last().is_none_or(|&r| z - r > tol) {
            rings.push(z);
        }
    }
    let ring_of = |z: f64| rings.iter().rposition(|&r| z >= r - tol / 2.0).unwrap_or(0);
    d.faces.iter().map(|t| ring_of(t.iter().map(|&i| d.v[i as usize][2]).fold(f64::MAX, f64::min))).collect()
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (d, b) = setup(v)?;
    let name = format!("Geodesic dome {}V", v.i("frequency").clamp(1, 12));
    Ok(vec![one_piece(&d, &b, &name)?])
}

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("geodesic_dome", "Geodesic dome", "Domes",
        "A geodesic dome: a sphere made of triangles (an icosahedron, each face cut into frequency x frequency triangles), cut off at a level base. Built as an open frame of struts and hubs, or with solid panels in the faces.",
        vec![
            Param::num("diameter", "Diameter", 150.0, 10.0, 20000.0, 1.0).unit("mm").help("The sphere's diameter to the struts' centre lines"),
            Param::int("frequency", "Frequency", 2, 1, 8).help("How many triangles to each edge of the icosahedron: higher is rounder, with more and shorter struts (2V: 2 strut lengths, 3V: 3, 4V: 6)"),
            Param::choice("fraction", "Fraction of a sphere", "1/2", &[("3/8", "3/8"), ("1/2", "1/2"), ("5/8", "5/8"), ("full", "Full sphere")])
                .help("How much of the sphere is kept. The base is always made level: if the triangles do not end on a level ring the lowest points are moved onto one"),
            Param::choice("faces", "Faces", "open", &[("open", "Open frame"), ("solid", "Solid panels")]).help("Open: struts and hubs only. Solid: a panel fills every triangle"),
            Param::choice("strut_shape", "Strut shape", "round", &[("round", "Round"), ("square", "Square")]),
            Param::num("strut", "Strut width", 3.0, 0.4, 200.0, 0.1).unit("mm"),
            Param::num("hub", "Hub diameter", 0.0, 0.0, 400.0, 0.1).unit("mm").help("0: 1.6 x the strut width"),
            Param::num("panel", "Panel thickness", 1.2, 0.4, 100.0, 0.1).unit("mm").help("For the solid faces"),
            Param::choice("panel_at", "Panel position", "middle", &[("outer", "Outside"), ("middle", "Middle"), ("inner", "Inside")])
                .help("Where the panel sits across the struts' width"),
            Param::new("flip", "Faces switched", "text", json!("")).hidden()
                .help("The faces (by number) switched from the Faces setting with Choose faces"),
            Param::new("flip_for", "Faces switched for", "text", json!("")).hidden(),
        ],
        false, &[], make)]
}

/// The faces for choosing them in the editor, in the same place as the made dome: each face's
/// corners (9 numbers a face), whether it is solid, its row, and what the choice is for.
pub fn faces_info(v: &Values) -> Result<serde_json::Value, String> {
    let (d, b) = setup(v)?;
    let lift = base_lift(&b);
    let corners: Vec<f64> = d.faces.iter().flat_map(|t| t.iter().flat_map(|&i| { let p = d.v[i as usize]; [p[0], p[1], p[2] + lift] })).collect();
    Ok(json!({
        "key": faces_key(v),
        "count": d.faces.len(),
        "corners": corners,
        "solid": b.solid,
        "rows": face_rows(&d),
        "default_solid": v.s("faces") == "solid",
    }))
}
