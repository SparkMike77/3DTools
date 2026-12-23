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
    frustum(p, q, w, w, sides, out)
}

/// A strut from `p` to `q` whose section grows from `wa` to `wb` wide (across flats): `sides`
/// sides, one face towards `out`.
fn frustum(p: P3, q: P3, wa: f64, wb: f64, sides: usize, out: P3) -> Solid {
    let d = unit(sub(q, p));
    let a = unit(sub(out, mul(d, dot(out, d))));
    let b = cross(d, a);
    let k = 1.0 / (std::f64::consts::PI / sides as f64).cos() / 2.0;
    let phase = std::f64::consts::PI / sides as f64;
    let ring = |c: P3, w: f64| -> Vec<P3> {
        (0..sides).map(|s| {
            let t = phase + std::f64::consts::TAU * s as f64 / sides as f64;
            add(c, add(mul(a, w * k * t.cos()), mul(b, w * k * t.sin())))
        }).collect()
    };
    prism(&ring(p, wa), &ring(q, wb))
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
    /// a flat ring under the base
    pub ring: bool,
    /// embossed letters on the parts that have room
    pub labels: bool,
    /// how parts join (made in parts only), and the joints' settings (0: worked out)
    pub joint: Joint,
    pub panel_joint: PanelJoint,
    pub clearance: f64,
    pub depth: f64,
    pub wall: f64,
    pub lock_pin: bool,
    pub pin: f64,
    pub bolt: f64,
    pub plate: f64,
    pub screw: f64,
    /// printed struts, or bought ones (then only hubs and, if `print_panels`, panels are made)
    pub stock: Stock,
    pub print_panels: bool,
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
    if b.ring {
        parts.extend(ring_pieces(d, b, -base_lift(b), b.strut / 2.0));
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
    let stock = match v.s("struts") {
        "dowel" => Stock::Dowel,
        "timber" => Stock::Timber,
        "conduit" => Stock::Conduit,
        _ => Stock::Printed,
    };
    let b = Build {
        strut,
        sides: match stock {
            Stock::Timber => 4,
            Stock::Printed if v.s("strut_shape") == "square" => 4,
            _ => 12,
        },
        hub,
        panel: v.f("panel"),
        panel_at: v.s("panel_at").to_string(),
        solid,
        ring: v.b("base_ring"),
        labels: v.b("labels"),
        joint: match v.s("joint") {
            _ if stock == Stock::Conduit => Joint::Plate,
            "socket" => Joint::Socket,
            "plate" => Joint::Plate,
            "snap" => Joint::Snap,
            _ => Joint::Glue,
        },
        panel_joint: match v.s("panel_joint") {
            "tabs" => PanelJoint::Tabs,
            "pegs" => PanelJoint::Pegs,
            _ => PanelJoint::Glue,
        },
        clearance: v.f("clearance"),
        depth: v.f("depth"),
        wall: v.f("wall"),
        lock_pin: v.b("lock_pin"),
        pin: v.f("pin"),
        bolt: if stock == Stock::Conduit { v.f("conduit_bolt") } else { v.f("bolt") },
        plate: if stock == Stock::Conduit { v.f("conduit_plate") } else { v.f("plate") },
        screw: v.f("screw"),
        stock,
        print_panels: v.b("print_panels"),
    };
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
    match v.s("made_as") {
        "types" => parts(&d, &b, false),
        "every" => parts(&d, &b, true),
        _ => {
            let name = format!("Geodesic dome {}V", v.i("frequency").clamp(1, 12));
            Ok(vec![one_piece(&d, &b, &name)?])
        }
    }
}

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("geodesic_dome", "Geodesic dome", "Domes",
        "A geodesic dome: a sphere made of triangles (an icosahedron, each face cut into frequency x frequency triangles), cut off at a level base. Built as an open frame of struts and hubs, or with solid panels in the faces.",
        vec![
            Param::num("diameter", "Diameter", 150.0, 10.0, 20000.0, 1.0).unit("mm").help("The sphere's diameter to the struts' centre lines"),
            Param::int("frequency", "Frequency", 2, 1, 8).help("How many triangles to each edge of the icosahedron: higher is rounder, with more and shorter struts (2V: 2 strut lengths, 3V: 3, 4V: 6)"),
            Param::choice("fraction", "Fraction of a sphere", "1/2", &[("3/8", "3/8"), ("1/2", "1/2"), ("5/8", "5/8"), ("full", "Full sphere")])
                .help("How much of the sphere is kept. The base is always made level: if the triangles do not end on a level ring the lowest points are moved onto one"),
            Param::choice("made_as", "Made as", "one", &[("one", "One piece"), ("types", "One of each"), ("every", "Every part")])
                .help("One piece: the whole dome as one object. One of each, Every part: struts, hubs and panels as separate objects laid flat for printing, then glued together (one of each type, its name saying how many to print, or every part)"),
            Param::choice("struts", "Struts", "printed", &[("printed", "Printed"), ("dowel", "Dowel or tube"), ("timber", "Timber"), ("conduit", "Conduit")])
                .help("Printed, or bought stock for a real dome: then only the hubs (and the panels if you ask) are made, and the struts come from the cut list below. Dowel or tube: round, into sockets or onto glue stubs. Timber: square, the same. Conduit: tube with its ends flattened, bent and bolted to plate hubs. Strut width is the stock's diameter or side"),
            Param::flag("print_panels", "Print the panels", false).show(json!({"struts": ["dowel", "timber", "conduit"], "made_as": ["types", "every"]}))
                .help("Off: the panels' sizes are in the cut list, to cut from sheet"),
            Param::flag("base_ring", "Base ring", false).help("A flat ring under the base, joining the bottom hubs (not on a full sphere)"),
            Param::flag("labels", "Letters on the parts", true).show(json!({"made_as": ["types", "every"]}))
                .help("Each strut's letter on square struts and each panel's number on its panel, where they have room (round struts and hubs are named in the object list)"),
            Param::choice("joint", "Strut joints", "glue", &[("glue", "Glue"), ("socket", "Sockets"), ("plate", "Bolted plates"), ("snap", "Snap-in")])
                .show(json!({"made_as": ["types", "every"], "struts": ["printed", "dowel", "timber"]}))
                .help("Glue: each hub has a short stub along every strut to glue the strut to. Sockets: the struts push into the hubs' sockets (optionally pinned). Bolted plates: flat hubs, and struts with flat ends bolted to them (printed on their sides). Snap-in: sockets with a ridge that clicks into a groove near each strut's end"),
            Param::num("clearance", "Clearance", 0.2, 0.0, 2.0, 0.05).unit("mm").show(json!({"made_as": ["types", "every"]}))
                .help("The gap left all round in each joint so the parts go together"),
            Param::num("depth", "Socket depth", 0.0, 0.0, 300.0, 0.5).unit("mm").show(json!({"made_as": ["types", "every"], "joint": ["socket", "snap"]}))
                .help("0: 1.5 x the strut width, at least 3 mm"),
            Param::num("wall", "Socket wall", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "joint": ["socket", "snap"]}))
                .help("0: a third of the strut width, at least 1 mm"),
            Param::flag("lock_pin", "Lock pins", false).show(json!({"made_as": ["types", "every"], "joint": ["socket"]}))
                .help("A hole across each socket and strut end for a pin, a length of filament or a screw"),
            Param::num("pin", "Pin diameter", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "joint": ["socket"], "lock_pin": [true]}))
                .help("0: a third of the strut width, at least 1 mm (the hole is the pin + the clearance)"),
            Param::num("bolt", "Bolt diameter", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "joint": ["plate"], "struts": ["printed", "dowel", "timber"]}))
                .help("0: 3 mm, or less for thin struts. A strut's flat end needs the bolt + 1.6 mm"),
            Param::num("conduit_bolt", "Bolt diameter", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "struts": ["conduit"]}))
                .help("0: 0.3 x the conduit's diameter, 3 to 10 mm"),
            Param::num("plate", "Plate thickness", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "joint": ["plate"]}))
                .help("The hub plates and the struts' flat ends; 0: half the strut width, at least 1.2 mm"),
            Param::num("conduit_plate", "Plate thickness", 0.0, 0.0, 50.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "struts": ["conduit"]}))
                .help("The printed hub plates; 0: half the conduit's diameter, at least 1.2 mm"),
            Param::choice("panel_joint", "Panel joints", "glue", &[("glue", "Glue"), ("tabs", "Screw tabs"), ("pegs", "Snap pegs")])
                .show(json!({"made_as": ["types", "every"]}))
                .help("Glue: panels are glued in. Screw tabs: each panel edge has a tab over its strut, screwed into a hole in the strut. Snap pegs: the tabs have split pegs that click through holes in the struts. Tabs and pegs need the panels outside or inside the struts; the two panels on a strut take turns, each tab fitting a notch in the next panel"),
            Param::num("screw", "Panel screw", 0.0, 0.0, 20.0, 0.1).unit("mm").show(json!({"made_as": ["types", "every"], "panel_joint": ["tabs"]}))
                .help("0: 2 mm, or less for thin struts; the strut gets a pilot hole of 0.8 x this"),
            Param::choice("faces", "Faces", "open", &[("open", "Open frame"), ("solid", "Solid panels")]).help("Open: struts and hubs only. Solid: a panel fills every triangle"),
            Param::choice("strut_shape", "Strut shape", "round", &[("round", "Round"), ("square", "Square")]).show(json!({"struts": ["printed"]})),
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

// --- parts for assembly ------------------------------------------------------------------------

/// The flat ring's pieces under the base (between heights `z0` and `z1` on the lines' z): a bar
/// along each base edge and a disc at each base point, all `hub` wide.
fn ring_pieces(d: &Dome, b: &Build, z0: f64, z1: f64) -> Vec<Solid> {
    if d.base.is_empty() {
        return vec![];
    }
    let base: std::collections::HashSet<u32> = d.base.iter().copied().collect();
    let mut out = vec![];
    let r = b.hub / 2.0;
    for e in &d.edges {
        if !(base.contains(&e[0]) && base.contains(&e[1])) {
            continue;
        }
        let (p, q) = (d.v[e[0] as usize], d.v[e[1] as usize]);
        let dir = unit(sub(q, p));
        let n = [-dir[1] * r, dir[0] * r, 0.0];
        let rect = |z: f64| vec![[p[0] + n[0], p[1] + n[1], z], [q[0] + n[0], q[1] + n[1], z], [q[0] - n[0], q[1] - n[1], z], [p[0] - n[0], p[1] - n[1], z]];
        out.push(prism(&rect(z0), &rect(z1)));
    }
    for &i in &d.base {
        let p = d.v[i as usize];
        let ring = |z: f64| -> Vec<P3> { (0..24).map(|k| { let a = std::f64::consts::TAU * k as f64 / 24.0; [p[0] + r * a.cos(), p[1] + r * a.sin(), z] }).collect() };
        out.push(prism(&ring(z0), &ring(z1)));
    }
    out
}

/// "A", "B"... "Z", "AA", "AB"...
pub fn letter(i: usize) -> String {
    if i < 26 { ((b'A' + i as u8) as char).to_string() } else { format!("{}{}", letter(i / 26 - 1), letter(i % 26)) }
}

/// A right-handed frame with `z` as its third axis.
fn frame(z: P3) -> (P3, P3, P3) {
    let z = unit(z);
    let t = if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let x = unit(sub(t, mul(z, dot(t, z))));
    (x, cross(z, x), z)
}

fn in_frame(p: P3, o: P3, f: &(P3, P3, P3)) -> P3 {
    let d = sub(p, o);
    [dot(d, f.0), dot(d, f.1), dot(d, f.2)]
}

fn manifold_of(pieces: &[Solid]) -> Result<Manifold, String> {
    let ms = pieces.iter().map(import).collect::<Result<Vec<_>, _>>()?;
    Ok(Manifold::batch_boolean(&ms, OpType::Add))
}

/// Raised letters `text` `size` high, `depth` deep, centred on (x, y) standing on height `z`,
/// turned `angle` (radians). None when no font is installed.
fn letters(text: &str, size: f64, depth: f64, x: f64, y: f64, z: f64, angle: f64) -> Option<Solid> {
    let font = fonts::find_font("Arial", "Bold").ok().or_else(|| fonts::list_fonts().first().and_then(|f| fonts::find_font(&f.family, &f.style).ok()))?;
    let shapes = fonts::text_shapes(text, &font, size, 0.0, 1.3, "center").ok()?;
    let mut t = forms::profile::solid(&shapes, depth + 0.05, "Letters").ok()?;
    let (c, s) = (angle.cos(), angle.sin());
    for p in &mut t.v {
        let (px, py) = (p[0], p[1]);
        *p = [x + c * px - s * py, y + s * px + c * py, z - 0.05 + p[2]];
    }
    Some(t)
}

/// How struts meet their hubs when the dome is made in parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Joint {
    Glue,
    Socket,
    Plate,
    Snap,
}

/// What the struts are: printed, or bought stock (only the hubs, and the panels if asked, are
/// printed; the struts come from a cut list).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stock {
    Printed,
    Dowel,
    Timber,
    Conduit,
}

/// How panels are held when the dome is made in parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelJoint {
    Glue,
    Tabs,
    Pegs,
}

/// The joints' sizes for a whole dome: the same at every hub, so struts of one letter stay alike.
#[derive(Clone, Debug, Default)]
pub struct Joints {
    pub clr: f64,
    /// where each strut part starts, from its hub's point along the strut
    pub end: f64,
    /// how far from its point a hub reaches along a strut, fatter than the strut, and how far out
    /// from the strut's line it is there
    pub reach: f64,
    pub fat: f64,
    /// sockets: floor (from the point), depth, wall, lock pin (0: none)
    pub floor: f64,
    pub depth: f64,
    pub wall: f64,
    pub pin: f64,
    /// plates: bolt hole, plate and flat-end thickness, the holes' distance from the point, radius
    pub hole: f64,
    pub plate: f64,
    pub bolt_at: f64,
    pub plate_r: f64,
    /// panels: screw hole in the tab, pilot hole in the strut, peg diameter, tab width
    pub screw: f64,
    pub pilot: f64,
    pub peg: f64,
    pub lug: f64,
}

/// The snap-in sockets' ridge length.
fn ridge_of(j: &Joints) -> f64 {
    (0.25 * j.depth).clamp(0.6, 2.0)
}

/// Work out the joints for dome `d` built as `b`, or say plainly why they can't be made.
pub fn joints(d: &Dome, b: &Build) -> Result<Joints, String> {
    use std::f64::consts::PI;
    let w = b.strut;
    let clr = b.clearance.max(0.0);
    // the narrowest angle between two struts at a hub, in space and seen from outside
    let c = d.centre();
    let mut nb: Vec<Vec<P3>> = vec![vec![]; d.v.len()];
    for e in &d.edges {
        let (p, q) = (d.v[e[0] as usize], d.v[e[1] as usize]);
        nb[e[0] as usize].push(unit(sub(q, p)));
        nb[e[1] as usize].push(unit(sub(p, q)));
    }
    let (mut a3, mut at) = (PI, PI);
    for (i, dirs) in nb.iter().enumerate() {
        let n = unit(sub(c, d.v[i]));
        let flat: Vec<P3> = dirs.iter().map(|&u| unit(sub(u, mul(n, dot(u, n))))).collect();
        for x in 0..dirs.len() {
            for y in x + 1..dirs.len() {
                a3 = a3.min(dot(dirs[x], dirs[y]).clamp(-1.0, 1.0).acos());
                at = at.min(dot(flat[x], flat[y]).clamp(-1.0, 1.0).acos());
            }
        }
    }
    let kc = 1.0 / (PI / b.sides as f64).cos();
    let mut j = Joints { clr, ..Default::default() };
    if matches!(b.stock, Stock::Dowel | Stock::Timber) && matches!(b.joint, Joint::Plate | Joint::Snap) {
        return Err("bought dowel or timber struts go into sockets or onto glue stubs: bolted plates are for conduit, and snap-in needs a printed groove".into());
    }
    match b.joint {
        Joint::Glue => {
            j.end = b.hub / 2.0 + w;
            j.reach = b.hub / 2.0;
            j.fat = b.hub / 2.0;
        }
        Joint::Socket | Joint::Snap => {
            j.depth = if b.depth > 0.0 { b.depth } else { (1.5 * w).max(3.0) };
            j.wall = if b.wall > 0.0 { b.wall } else { (0.35 * w).max(1.0) };
            j.floor = ((w / 2.0 + clr) * kc + 0.4) / (a3 / 2.0).sin();
            j.end = j.floor + clr;
            j.reach = j.floor + j.depth;
            j.fat = (w / 2.0 + clr + j.wall) * kc;
            if b.joint == Joint::Socket && b.lock_pin {
                j.pin = if b.pin > 0.0 { b.pin } else { (0.35 * w).max(1.0) };
                if j.pin + 1.0 > w + 1e-9 {
                    return Err(format!("a {:.1} mm lock pin needs struts at least {:.1} mm wide", j.pin, j.pin + 1.0));
                }
            }
            if b.joint == Joint::Snap && w < 2.0 {
                return Err("snap-in struts need to be at least 2 mm wide".into());
            }
        }
        Joint::Plate => {
            // conduit's flattened ends are about 1.6 x its diameter wide; printed flat ends are as
            // wide as the strut
            let flat_w = if b.stock == Stock::Conduit { 1.6 * w } else { w };
            let bolt = if b.bolt > 0.0 { b.bolt } else if b.stock == Stock::Conduit { (0.3 * w).clamp(3.0, 10.0) } else { 3.0f64.min(w - 1.6) };
            if bolt < 1.0 || bolt + 1.6 > flat_w + 1e-9 {
                let with = if b.bolt > 0.0 { format!(" for {:.1} mm bolts", b.bolt) } else { String::new() };
                return Err(format!("struts {w:.1} mm wide are too thin{with}: a bolted strut's flat end needs the bolt + 1.6 mm (at least 2.6 mm)"));
            }
            j.hole = bolt + clr;
            j.plate = if b.plate > 0.0 { b.plate } else { (w / 2.0).max(1.2) };
            // steel conduit's flattened end keeps a hole's width of metal round the hole
            let rim = if b.stock == Stock::Conduit { 1.5 * j.hole } else { j.hole / 2.0 + (0.4 * j.hole).max(0.8) };
            j.bolt_at = rim + (flat_w / 2.0 + clr) / (at / 2.0).sin();
            j.plate_r = j.bolt_at + rim;
            j.end = j.plate_r + clr + w / 2.0;
            // the struts' flat ends lie in the plate's plane, which rises above the struts' lines
            // away from the hub: panels outside keep clear to the end of the bend (inside, only
            // the plate's edge matters)
            if b.panel_at == "inner" {
                j.reach = j.plate_r;
            } else {
                j.reach = j.end + w;
                j.fat = w / 2.0;
            }
        }
    }
    if b.panel_joint != PanelJoint::Glue {
        if b.panel_at == "middle" {
            return Err("screw tabs and snap pegs hold panels that sit on the struts: set Panel position to Outside or Inside".into());
        }
        if b.panel_joint == PanelJoint::Tabs {
            j.screw = if b.screw > 0.0 { b.screw } else { 2.0f64.min(w - 1.6 - clr) };
            if j.screw < 0.8 || j.screw + clr + 1.6 > w + 1e-9 {
                return Err(format!("struts {w:.1} mm wide are too narrow for {:.1} mm panel screws (the tab needs the screw + clearance + 1.6 mm)", j.screw.max(0.8)));
            }
            j.pilot = 0.8 * j.screw;
            j.lug = (2.5 * (j.screw + clr)).max(w);
        } else {
            j.peg = 0.45 * w;
            if j.peg < 1.0 {
                return Err("snap pegs need struts at least 2.3 mm wide".into());
            }
            j.lug = (2.5 * j.peg).max(w);
        }
        let shortest = d.strut_types().0.first().map(|t| t.0).unwrap_or(0.0);
        if shortest / 3.0 - j.lug / 2.0 < j.reach.hypot(j.fat) + clr {
            return Err(format!("the panel tabs would meet the hubs on the shortest struts ({shortest:.1} mm): make the dome bigger, the frequency lower or the struts thinner"));
        }
    }
    Ok(j)
}

/// A strut's line: its start, direction, outward direction (square to it) and length.
struct Line {
    p: P3,
    d: P3,
    a: P3,
    len: f64,
}

impl Line {
    fn at(&self, s: f64) -> P3 {
        add(self.p, mul(self.d, s))
    }
    /// The frame a strut prints in: along x, outward up (`side`: on its side, outward along y).
    fn print_frame(&self, side: bool) -> (P3, P3, P3) {
        let b = cross(self.d, self.a);
        if side { (self.d, self.a, b) } else { (self.d, mul(b, -1.0), self.a) }
    }
}

/// The line from point `i` to point `k`.
fn line(dm: &Dome, i: usize, k: usize) -> Line {
    let (p, q) = (dm.v[i], dm.v[k]);
    let d = unit(sub(q, p));
    let o = sub(mul(add(p, q), 0.5), dm.centre());
    Line { p, d, a: unit(sub(o, mul(d, dot(o, d)))), len: len(sub(q, p)) }
}

/// A rod `dia` across, `length` long, centred on `c` along `axis`.
fn rod(c: P3, axis: P3, dia: f64, length: f64) -> Solid {
    let axis = unit(axis);
    frustum(sub(c, mul(axis, length / 2.0)), add(c, mul(axis, length / 2.0)), dia, dia, 12, frame(axis).0)
}

/// A box from `p` to `q`, its section 2 `hx` by 2 `hy` (vectors).
fn slab(p: P3, q: P3, hx: P3, hy: P3) -> Solid {
    let r = |c: P3| vec![sub(sub(c, hx), hy), sub(add(c, hx), hy), add(add(c, hx), hy), add(sub(c, hx), hy)];
    prism(&r(p), &r(q))
}

fn to_print(m: &Manifold, o: P3, f: &(P3, P3, P3)) -> Solid {
    let mut s = export(m, "");
    for p in &mut s.v {
        *p = in_frame(*p, o, f);
    }
    s
}

/// The strut from point `i` to point `k` in place, `ws` wide, with its ends for the joints and
/// its holes (`groove`: the snap-in strut's grooves; false only for the fit check).
fn strut_m(dm: &Dome, b: &Build, j: &Joints, i: usize, k: usize, ws: f64, groove: bool) -> Result<Manifold, String> {
    let g = line(dm, i, k);
    let mut pieces = vec![];
    let ends = [(g.p, g.d), (dm.v[k], mul(g.d, -1.0))];
    match b.joint {
        Joint::Snap => {
            let ridge = ridge_of(j);
            let (g0, g1) = (j.floor + j.depth - 2.0 * ridge - 0.15, j.floor + j.depth - ridge + 0.45);
            let core = if groove { ws - 2.0 * (0.25 + j.clr) } else { ws };
            let (tip, e0, l, o) = (ws - 0.6, j.end, g.len, 0.01);
            for (s0, s1, w0, w1) in [
                (e0, e0 + 0.4, tip, ws),
                (e0 + 0.4 - o, g0 + o, ws, ws),
                (g0, g1, core, core),
                (g1 - o, l - g1 + o, ws, ws),
                (l - g1, l - g0, core, core),
                (l - g0 - o, l - e0 - 0.4 + o, ws, ws),
                (l - e0 - 0.4, l - e0, ws, tip),
            ] {
                pieces.push(frustum(g.at(s0), g.at(s1), w0, w1, b.sides, g.a));
            }
        }
        Joint::Plate => {
            pieces.push(strut(g.at(j.end), g.at(g.len - j.end), ws, b.sides, g.a));
            for (pt, dir) in ends {
                let n = unit(sub(dm.centre(), pt));
                let u = unit(sub(dir, mul(n, dot(dir, n))));
                let v = cross(n, u);
                let flat = |s: f64| -> Vec<P3> {
                    let c = add(pt, mul(u, s));
                    let hv = mul(v, ws / 2.0);
                    vec![sub(c, hv), add(c, hv), add(add(c, hv), mul(n, j.plate)), add(sub(c, hv), mul(n, j.plate))]
                };
                let body = |s: f64| -> Vec<P3> {
                    let c = add(pt, mul(dir, s));
                    let (hv, hn) = (mul(v, 0.45 * ws), mul(n, 0.35 * ws));
                    vec![sub(sub(c, hv), hn), sub(add(c, hv), hn), add(add(c, hv), hn), add(sub(c, hv), hn)]
                };
                let rim = j.plate_r - j.bolt_at;
                pieces.push(prism(&flat(j.bolt_at - rim), &flat(j.end)));
                pieces.push(prism(&flat(j.end), &body(j.end + ws)));
            }
        }
        _ => pieces.push(strut(g.at(j.end), g.at(g.len - j.end), ws, b.sides, g.a)),
    }
    let mut m = manifold_of(&pieces)?;
    let mut holes = vec![];
    if j.pin > 0.0 {
        for s in [j.floor + j.depth / 2.0, g.len - j.floor - j.depth / 2.0] {
            holes.push(rod(g.at(s), g.a, j.pin + j.clr, ws * 3.0));
        }
    }
    if b.joint == Joint::Plate {
        for (pt, dir) in ends {
            let n = unit(sub(dm.centre(), pt));
            let u = unit(sub(dir, mul(n, dot(dir, n))));
            holes.push(rod(add(pt, mul(u, j.bolt_at)), n, j.hole, 4.0 * j.plate + 2.0));
        }
    }
    let ph = match b.panel_joint {
        PanelJoint::Tabs => j.pilot,
        PanelJoint::Pegs => j.peg + 2.0 * j.clr,
        PanelJoint::Glue => 0.0,
    };
    if ph > 0.0 {
        for f in [1.0 / 3.0, 2.0 / 3.0] {
            holes.push(rod(g.at(g.len * f), g.a, ph, ws * 3.0));
        }
    }
    if !holes.is_empty() {
        m = m.difference(&manifold_of(&holes)?);
    }
    Ok(m)
}

/// The hub at point `i` in place (its neighbours `nbrs`: point, strut letter).
fn hub_m(dm: &Dome, b: &Build, j: &Joints, i: usize, nbrs: &[(usize, usize)]) -> Result<Manifold, String> {
    let p = dm.v[i];
    let n = unit(sub(dm.centre(), p)); // inward
    let w = b.strut;
    let keep = |m: Manifold, below: f64| m.trim_by_plane(Vec3::new(n[0], n[1], n[2]), dot(p, n) - below);
    let m = match b.joint {
        Joint::Glue => {
            let mut pieces = vec![crate::geom::translated(forms::shapes::sphere(b.hub / 2.0, 12), p[0], p[1], p[2])];
            for &(k, _) in nbrs {
                let g = line(dm, i, k);
                pieces.push(strut(p, g.at(j.end), w, b.sides, g.a));
            }
            keep(manifold_of(&pieces)?, base_lift(b))
        }
        Joint::Socket | Joint::Snap => {
            let outer = w + 2.0 * j.clr + 2.0 * j.wall;
            let kc = 1.0 / (std::f64::consts::PI / b.sides as f64).cos();
            let mut pieces = vec![crate::geom::translated(forms::shapes::sphere(outer / 2.0 * kc, 12), p[0], p[1], p[2])];
            let mut holes = vec![];
            let hole = w + 2.0 * j.clr;
            for &(k, _) in nbrs {
                let g = line(dm, i, k);
                let mouth = j.floor + j.depth;
                pieces.push(strut(p, g.at(mouth), outer, b.sides, g.a));
                if b.joint == Joint::Snap {
                    let ridge = ridge_of(j);
                    let (ra, rb) = (mouth - 2.0 * ridge, mouth - ridge);
                    holes.push(strut(g.at(j.floor), g.at(ra + 0.01), hole, b.sides, g.a));
                    holes.push(strut(g.at(ra), g.at(rb), w - 0.5, b.sides, g.a));
                    holes.push(frustum(g.at(rb - 0.01), g.at(rb + 0.3), w - 0.5, hole, b.sides, g.a));
                    holes.push(strut(g.at(rb + 0.29), g.at(mouth + 1.0), hole, b.sides, g.a));
                } else {
                    holes.push(strut(g.at(j.floor), g.at(mouth + 1.0), hole, b.sides, g.a));
                }
                if j.pin > 0.0 {
                    holes.push(rod(g.at(j.floor + j.depth / 2.0), g.a, j.pin + j.clr, outer * 3.0));
                }
            }
            let m = manifold_of(&pieces)?.difference(&manifold_of(&holes)?);
            keep(m, outer / 2.0 - j.wall / 2.0)
        }
        Joint::Plate => {
            let f = frame(n);
            let ring = |o: P3| -> Vec<P3> {
                (0..32).map(|s| {
                    let t = std::f64::consts::TAU * s as f64 / 32.0;
                    add(o, add(mul(f.0, j.plate_r * t.cos()), mul(f.1, j.plate_r * t.sin())))
                }).collect()
            };
            let disc = prism(&ring(sub(p, mul(n, j.plate))), &ring(p));
            let mut holes = vec![];
            for &(k, _) in nbrs {
                let dir = unit(sub(dm.v[k], p));
                let u = unit(sub(dir, mul(n, dot(dir, n))));
                holes.push(rod(add(p, mul(u, j.bolt_at)), n, j.hole, 4.0 * j.plate + 2.0));
            }
            manifold_of(&[disc])?.difference(&manifold_of(&holes)?)
        }
    };
    match m.status() {
        Error::NoError => Ok(m),
        e => Err(format!("a hub could not be made: {e:?}")),
    }
}

/// What makes hub `i` the same as another: each strut's letter, dip and the turn to the next,
/// starting anywhere round.
fn hub_key(dm: &Dome, i: usize, nbrs: &[(usize, usize)]) -> String {
    let p = dm.v[i];
    let f = frame(sub(dm.centre(), p));
    let mut sig: Vec<(f64, usize, f64)> = nbrs.iter().map(|&(k, kind)| {
        let l = in_frame(add(p, unit(sub(dm.v[k], p))), p, &f);
        (l[1].atan2(l[0]), kind, l[2].clamp(-1.0, 1.0).asin())
    }).collect();
    sig.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = sig.len();
    let items: Vec<String> = (0..n).map(|k| {
        let gap = (sig[(k + 1) % n].0 - sig[k].0).rem_euclid(std::f64::consts::TAU);
        format!("{}:{}:{}", sig[k].1, (sig[k].2.to_degrees() * 10.0).round(), (gap.to_degrees() * 10.0).round())
    }).collect();
    let key = (0..n).map(|r| (0..n).map(|k| items[(k + r) % n].clone()).collect::<Vec<_>>().join(",")).min().unwrap_or_default();
    format!("{n}|{key}")
}

/// Face `fi`'s points in order round its outward normal, and that normal.
fn face_round(dm: &Dome, fi: usize) -> ([usize; 3], P3) {
    let mut ids = dm.faces[fi].map(|i| i as usize);
    let t = ids.map(|i| dm.v[i]);
    let mut n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    if dot(n, sub(t[0], dm.centre())) < 0.0 {
        ids.swap(1, 2);
        n = mul(n, -1.0);
    }
    (ids, n)
}

/// The panel over face `fi` in its own frame (the side away from the struts on z = 0, so it
/// prints that side down), and that frame (origin; x, y, z) in place.
fn panel_part(dm: &Dome, b: &Build, j: &Joints, fi: usize, label: &str) -> Result<(Solid, P3, (P3, P3, P3), Vec<[f64; 2]>), String> {
    let (ids, nf) = face_round(dm, fi);
    let t = ids.map(|i| dm.v[i]);
    let w = b.strut;
    let held = b.panel_joint != PanelJoint::Glue;
    let clr = if held { j.clr } else { 0.1 };
    let lines: Vec<Line> = (0..3).map(|k| line(dm, ids[k], ids[(k + 1) % 3])).collect();
    // panels on the struts rise clear of the struts' slope under them
    let psi = lines.iter().map(|g| dot(nf, g.a).clamp(-1.0, 1.0).acos()).fold(0.0, f64::max);
    let rise = w / 2.0 + (w / 2.0) * psi.tan() + clr;
    let (ez, off) = match b.panel_at.as_str() {
        "outer" => (mul(nf, -1.0), rise + b.panel),
        "inner" => (nf, -(rise + b.panel)),
        _ => (nf, -b.panel / 2.0),
    };
    let o = add(t[0], mul(nf, off));
    let ex = unit(sub(t[1], t[0]));
    let f = (ex, cross(ez, ex), ez);
    let q: Vec<P3> = t.iter().map(|&p| in_frame(p, o, &f)).collect();
    let side = |a: P3, c: P3| ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
    let (la, lb, lc) = (side(q[1], q[2]), side(q[2], q[0]), side(q[0], q[1]));
    let per = la + lb + lc;
    let inc = [(la * q[0][0] + lb * q[1][0] + lc * q[2][0]) / per, (la * q[0][1] + lb * q[1][1] + lc * q[2][1]) / per];
    let s = per / 2.0;
    let r_in = ((s - la) * (s - lb) * (s - lc) / s).sqrt();
    let inset = if b.panel_at == "middle" { w / 2.0 + 0.1 } else { 0.1 };
    // inside the dome neighbouring panels meet before the strut's line: each edge stops at the
    // plane halfway between the two faces
    let far = rise + b.panel;
    // (half the bend between this face and the next across each edge)
    let phis: Vec<f64> = (0..3).map(|k| {
        let (x, y) = (ids[k] as u32, ids[(k + 1) % 3] as u32);
        let other = (0..dm.faces.len()).find(|&g| g != fi && dm.faces[g].contains(&x) && dm.faces[g].contains(&y));
        other.map(|g| dot(nf, face_round(dm, g).1).clamp(-1.0, 1.0).acos() / 2.0).unwrap_or(0.0)
    }).collect();
    let inner = b.panel_at == "inner";
    let insets: Vec<f64> = phis.iter().map(|phi| if inner { inset + far * phi.tan() } else { inset }).collect();
    let corners = {
        // each edge's line moved in by its inset; the corners where they meet
        let lines2: Vec<([f64; 2], [f64; 2])> = (0..3).map(|k| {
            let (a, c) = (q[k], q[(k + 1) % 3]);
            let l = side(a, c);
            let e = [(c[0] - a[0]) / l, (c[1] - a[1]) / l];
            let mut nin = [-e[1], e[0]];
            if (inc[0] - a[0]) * nin[0] + (inc[1] - a[1]) * nin[1] < 0.0 {
                nin = [-nin[0], -nin[1]];
            }
            ([a[0] + nin[0] * insets[k], a[1] + nin[1] * insets[k]], e)
        }).collect();
        let meet = |(p1, d1): ([f64; 2], [f64; 2]), (p2, d2): ([f64; 2], [f64; 2])| -> [f64; 2] {
            let den = d1[0] * d2[1] - d1[1] * d2[0];
            let t = ((p2[0] - p1[0]) * d2[1] - (p2[1] - p1[1]) * d2[0]) / den;
            [p1[0] + d1[0] * t, p1[1] + d1[1] * t]
        };
        (0..3).map(|k| meet(lines2[(k + 2) % 3], lines2[k])).collect::<Vec<_>>()
    };
    let inner_r = |c: &[[f64; 2]]| {
        let ar = ((c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1])).abs() / 2.0;
        let pr: f64 = (0..3).map(|k| ((c[(k + 1) % 3][0] - c[k][0]).powi(2) + (c[(k + 1) % 3][1] - c[k][1]).powi(2)).sqrt()).sum();
        2.0 * ar / pr
    };
    if insets.iter().cloned().fold(0.0, f64::max) >= r_in * 0.8 || inner_r(&corners) < 0.2 * r_in {
        return Err("the panels would be too small between struts this wide: make the struts thinner or the dome bigger".into());
    }
    let tri = |z: f64| -> Vec<P3> { corners.iter().map(|p| [p[0], p[1], z]).collect() };
    let pz = b.panel;
    let mut add_pieces = vec![prism(&tri(0.0), &tri(pz))];
    let mut cut = vec![];
    // the corners stay clear of hubs fatter than the struts
    let rho = j.reach.hypot(j.fat) + clr;
    if rho * 2.2 > la.min(lb).min(lc) {
        return Err("the panels' corners would be cut away by the hubs: make the dome bigger or the hubs smaller".into());
    }
    for p in &q {
        cut.push(frustum([p[0], p[1], -1.0], [p[0], p[1], pz + 1.0], 2.0 * rho, 2.0 * rho, 24, [1.0, 0.0, 0.0]));
    }
    if held {
        let lug_out = w / 2.0 - 0.2;
        for k in 0..3 {
            let (a, c) = (q[k], q[(k + 1) % 3]);
            let ev = {
                let l = side(a, c);
                [(c[0] - a[0]) / l, (c[1] - a[1]) / l, 0.0]
            };
            let mut ov = [ev[1], -ev[0], 0.0];
            if (inc[0] - a[0]) * ov[0] + (inc[1] - a[1]) * ov[1] > 0.0 {
                ov = mul(ov, -1.0);
            }
            let along = |fr: f64| -> P3 { [a[0] + (c[0] - a[0]) * fr, a[1] + (c[1] - a[1]) * fr, 0.0] };
            // the tab: over the strut from its own side, a third of the way along
            let mid = add(along(1.0 / 3.0), mul(ov, (lug_out - w / 2.0) / 2.0));
            add_pieces.push(slab([mid[0], mid[1], 0.0], [mid[0], mid[1], pz], mul(ev, j.lug / 2.0), mul(ov, (lug_out + w / 2.0) / 2.0)));
            // the notch for the next panel's tab, two thirds of the way along (inside the dome the
            // next panel's own picture of the strut's line sits further over, as the panels hang
            // deep under the strut and lean apart)
            let deep = lug_out + clr + if inner { far * (2.0 * phis[k]).tan() } else { 0.0 };
            let m2 = add(along(2.0 / 3.0), mul(ov, (1.0 - deep) / 2.0));
            cut.push(slab([m2[0], m2[1], -1.0], [m2[0], m2[1], pz + 1.0], mul(ev, j.lug / 2.0 + clr), mul(ov, (1.0 + deep) / 2.0)));
            // the hole or peg on the strut's axis through the tab
            let g = &lines[k];
            let l3 = in_frame(g.at(g.len / 3.0), o, &f);
            let mut dir = [dot(g.a, f.0), dot(g.a, f.1), dot(g.a, f.2)];
            if dir[2] < 0.0 {
                dir = mul(dir, -1.0); // towards the strut
            }
            if b.panel_joint == PanelJoint::Tabs {
                cut.push(rod(l3, dir, j.screw + clr, 4.0 * (w + pz) + 4.0));
            } else {
                let tz = (pz - 0.05 - l3[2]) / dir[2];
                let at = |s: f64| add(l3, mul(dir, s));
                let bead = j.peg + 2.0 * clr + 0.4;
                add_pieces.push(frustum(at(tz), at(w / 2.0 + 0.1), j.peg, j.peg, 12, ex));
                add_pieces.push(frustum(at(w / 2.0 + 0.09), at(w / 2.0 + 0.5), bead, bead, 12, ex));
                add_pieces.push(frustum(at(w / 2.0 + 0.49), at(w / 2.0 + 0.9), bead, j.peg * 0.6, 12, ex));
                // split, so the bead squeezes through the strut's hole
                let across = frame(dir).0;
                cut.push(slab(at(w / 2.0 - 0.6 * w), at(w / 2.0 + 2.0), mul(across, 0.2 * j.peg), mul(cross(dir, across), bead)));
            }
        }
    }
    let size = (inner_r(&corners) * 0.8).min(12.0);
    if b.labels && size >= 2.0 {
        if let Some(l) = letters(label, size, 0.4, inc[0], inc[1], pz, 0.0) {
            add_pieces.push(l);
        }
    }
    let m = manifold_of(&add_pieces)?.difference(&manifold_of(&cut)?);
    match m.status() {
        Error::NoError => Ok((export(&m, ""), o, f, corners)),
        e => Err(format!("a panel could not be made: {e:?}")),
    }
}

/// A local solid put back in place (frame `f` at `o`).
fn placed(s: &Solid, o: P3, f: &(P3, P3, P3)) -> Solid {
    let mut c = s.clone();
    for p in &mut c.v {
        *p = add(o, add(mul(f.0, p[0]), add(mul(f.1, p[1]), mul(f.2, p[2]))));
    }
    c
}

/// Each point's neighbours (point, strut letter).
fn neighbours(d: &Dome, of: &[usize]) -> Vec<Vec<(usize, usize)>> {
    let mut nbrs: Vec<Vec<(usize, usize)>> = vec![vec![]; d.v.len()];
    for (e, &k) in d.edges.iter().zip(of) {
        nbrs[e[0] as usize].push((e[1] as usize, k));
        nbrs[e[1] as usize].push((e[0] as usize, k));
    }
    nbrs
}

/// The struts by letter (bolted ones also by how their ends bend): letter, bend, first edge,
/// how many; in letter order.
fn strut_groups(d: &Dome, b: &Build, of: &[usize]) -> Vec<(usize, String, usize, usize)> {
    let c = d.centre();
    let mut groups: Vec<(usize, String, usize, usize)> = vec![];
    for (ei, (e, &k)) in d.edges.iter().zip(of).enumerate() {
        let key = if b.joint == Joint::Plate {
            let (p, q) = (d.v[e[0] as usize], d.v[e[1] as usize]);
            let dir = unit(sub(q, p));
            let mut dips = [dot(dir, unit(sub(c, p))), dot(mul(dir, -1.0), unit(sub(c, q)))].map(|x| (x.asin().to_degrees() * 10.0).round() as i64);
            dips.sort();
            format!("{dips:?}")
        } else {
            String::new()
        };
        match groups.iter_mut().find(|g| g.0 == k && g.1 == key) {
            Some(g) => g.3 += 1,
            None => groups.push((k, key, ei, 1)),
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    groups
}

/// A strut group's tag: its letter, numbered when its letter is split by how the ends bend.
fn strut_tag(groups: &[(usize, String, usize, usize)], gi: usize) -> String {
    let k = groups[gi].0;
    if groups.iter().filter(|g| g.0 == k).count() > 1 {
        format!("{}{}", letter(k), groups[..gi].iter().filter(|g| g.0 == k).count() + 1)
    } else {
        letter(k)
    }
}

/// The hubs by shape: key, first point, how many.
fn hub_groups(d: &Dome, nbrs: &[Vec<(usize, usize)>]) -> Vec<(String, usize, usize)> {
    let mut hub_types: Vec<(String, usize, usize)> = vec![];
    for i in 0..d.v.len() {
        let key = hub_key(d, i, &nbrs[i]);
        match hub_types.iter_mut().find(|t| t.0 == key) {
            Some(t) => t.2 += 1,
            None => hub_types.push((key, i, 1)),
        }
    }
    hub_types.sort_by(|a, b| a.0.cmp(&b.0));
    hub_types
}

/// The solid faces' panels by their edges' letters (either way round when glued; tabs and pegs
/// have a hand): key, first face, how many.
fn panel_groups(d: &Dome, b: &Build, of: &[usize]) -> Vec<(Vec<usize>, usize, usize)> {
    let kind_of: HashMap<(u32, u32), usize> = d.edges.iter().zip(of).map(|(e, &k)| ((e[0], e[1]), k)).collect();
    let kind = |a: usize, c: usize| kind_of[&(a.min(c) as u32, a.max(c) as u32)];
    let mut panel_types: Vec<(Vec<usize>, usize, usize)> = vec![];
    for fi in 0..d.faces.len() {
        if !b.solid[fi] {
            continue;
        }
        let (t, _) = face_round(d, fi);
        let ks = [kind(t[0], t[1]), kind(t[1], t[2]), kind(t[2], t[0])];
        let mut options: Vec<[usize; 3]> = (0..3).map(|r| [ks[r], ks[(r + 1) % 3], ks[(r + 2) % 3]]).collect();
        if b.panel_joint == PanelJoint::Glue {
            options.extend((0..3).map(|r| [ks[r], ks[(r + 2) % 3], ks[(r + 1) % 3]]));
        }
        let key = options.into_iter().min().unwrap().to_vec();
        match panel_types.iter_mut().find(|p| p.0 == key) {
            Some(p) => p.2 += 1,
            None => panel_types.push((key, fi, 1)),
        }
    }
    panel_types.sort_by(|a, b| a.0.cmp(&b.0));
    panel_types
}

/// What the dome is, for the line under the form: strut letters with counts and lengths
/// (between hub centres), hubs by how many struts meet, faces, height and width (mm), and what
/// to warn about (struts or panels too thin to print, a base that had to be levelled).
pub fn summary(v: &Values) -> Result<serde_json::Value, String> {
    let (d, b) = setup(v)?;
    let (types, _) = d.strut_types();
    let (across, high) = d.footprint();
    let solid = b.solid.iter().filter(|&&s| s).count();
    let mut warnings: Vec<String> = vec![];
    if b.stock == Stock::Printed && b.strut < 1.2 {
        warnings.push(format!("Struts {:.1} mm wide are thinner than most printers make well: 1.2 mm or more is safer.", b.strut));
    }
    if solid > 0 && b.panel < 0.8 && (b.stock == Stock::Printed || b.print_panels) {
        warnings.push(format!("Panels {:.1} mm thick may print with gaps in them: 0.8 mm or more is safer.", b.panel));
    }
    if b.stock == Stock::Printed && v.s("made_as") != "one" {
        if let Some(t) = types.last() {
            if t.0 / b.strut > 60.0 {
                warnings.push(format!("Strut {} is {:.0} mm long and only {:.1} mm wide: printed struts that thin bend easily (a wider strut, or bought dowel, is stiffer).", letter(types.len() - 1), t.0, b.strut));
            }
        }
    }
    if d.levelled > 0.01 {
        let frac = v.s("fraction");
        warnings.push(format!("At {}V {} the triangles don't end on a level ring: the lowest points were moved up to {:.1} mm to give a level base, so the bottom row's struts differ a little from the rest (they have their own letters).", v.i("frequency"), frac, d.levelled));
    }
    let mut hubs: Vec<(usize, usize)> = d.hub_counts();
    hubs.sort();
    Ok(json!({
        "frequency": v.i("frequency"),
        "fraction": v.s("fraction"),
        "struts": types.iter().enumerate().map(|(k, (l, n))| json!({"tag": letter(k), "count": n, "length": l})).collect::<Vec<_>>(),
        "hubs": hubs.iter().map(|(s, n)| json!({"struts": s, "count": n})).collect::<Vec<_>>(),
        "faces": d.faces.len(),
        "solid": solid,
        "across": across + b.strut,
        "high": high + b.strut / 2.0 + base_lift(&b),
        "levelled": d.levelled,
        "bought": b.stock != Stock::Printed,
        "warnings": warnings,
    }))
}

/// The cut list for a dome with bought struts (mm and degrees; the editor shows them in its
/// units): each strut letter's count, length to cut, what to do to its ends and where to drill;
/// the hubs to print; and, unless printed, each panel's sides to cut from sheet.
pub fn cut_list(v: &Values) -> Result<serde_json::Value, String> {
    let (d, b) = setup(v)?;
    if b.stock == Stock::Printed {
        return Ok(json!({"stock": "printed"}));
    }
    let j = joints(&d, &b)?;
    let (_, of) = d.strut_types();
    let groups = strut_groups(&d, &b, &of);
    let c = d.centre();
    let mut rows = vec![];
    let mut total = 0.0;
    for (gi, (_, _, ei, count)) in groups.iter().enumerate() {
        let e = d.edges[*ei];
        let g = line(&d, e[0] as usize, e[1] as usize);
        // where the bought strut starts, from each hub's point along the strut
        let start = if b.joint == Joint::Plate { j.bolt_at - (j.plate_r - j.bolt_at) } else { j.end };
        let length = g.len - 2.0 * start;
        if length < b.strut {
            return Err(format!("strut {} would be only {:.0} mm long between its hubs: make the dome bigger, the frequency lower or the hubs smaller", strut_tag(&groups, gi), length));
        }
        let mut holes = vec![];
        if j.pin > 0.0 {
            holes.push(json!({"what": "lock pin", "dia": j.pin + j.clr, "from_ends": [j.floor + j.depth / 2.0 - start]}));
        }
        match b.panel_joint {
            PanelJoint::Tabs => holes.push(json!({"what": "panel screw pilot", "dia": j.pilot, "from_ends": [g.len / 3.0 - start]})),
            PanelJoint::Pegs => holes.push(json!({"what": "panel peg", "dia": j.peg + 2.0 * j.clr, "from_ends": [g.len / 3.0 - start]})),
            PanelJoint::Glue => {}
        }
        let mut row = json!({
            "tag": strut_tag(&groups, gi),
            "count": count,
            "length": length,
            "between_hubs": g.len,
            "holes": holes,
        });
        if b.joint == Joint::Plate {
            let (p, q) = (d.v[e[0] as usize], d.v[e[1] as usize]);
            let dips = [dot(g.d, unit(sub(c, p))), dot(mul(g.d, -1.0), unit(sub(c, q)))].map(|x| x.asin().to_degrees());
            row["flatten"] = json!(j.end - start);
            row["bolt_hole"] = json!({"dia": j.hole, "from_end": j.plate_r - j.bolt_at});
            row["bend"] = json!(dips);
        }
        total += length * *count as f64;
        rows.push(row);
    }
    let nbrs = neighbours(&d, &of);
    let hubs: Vec<serde_json::Value> = hub_groups(&d, &nbrs).iter().enumerate().map(|(k, (_, i, n))| json!({"name": format!("Hub {} ({} struts)", k + 1, nbrs[*i].len()), "count": n})).collect();
    let mut panels = vec![];
    if !b.print_panels {
        for (k, (_, fi, count)) in panel_groups(&d, &b, &of).iter().enumerate() {
            let (_, _, _, corners) = panel_part(&d, &b, &j, *fi, "")?;
            let sides: Vec<f64> = (0..3).map(|m| {
                let (a, c) = (corners[m], corners[(m + 1) % 3]);
                ((c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2)).sqrt()
            }).collect();
            let notes = if b.panel_joint == PanelJoint::Glue { "" } else { "plus the tabs and notches: print one as a template" };
            panels.push(json!({"name": format!("Panel {}", k + 1), "count": count, "sides": sides, "thick": b.panel, "corner_cut": j.reach.hypot(j.fat) + if b.panel_joint == PanelJoint::Glue { 0.1 } else { j.clr }, "notes": notes}));
        }
    }
    Ok(json!({
        "stock": match b.stock { Stock::Dowel => "dowel", Stock::Timber => "timber", Stock::Conduit => "conduit", Stock::Printed => "printed" },
        "width": b.strut,
        "joint": match b.joint { Joint::Glue => "glue", Joint::Socket => "socket", Joint::Plate => "plate", Joint::Snap => "snap" },
        "rows": rows,
        "total": total,
        "hubs": hubs,
        "panels": panels,
        "diameter": d.radius * 2.0,
        "frequency": v.i("frequency"),
        "fraction": v.s("fraction"),
    }))
}

/// The dome as parts laid out flat on the plate: struts (by letter), hubs and panels (by type,
/// numbered) and the base ring; one of each type with the count in its name, or `every` part.
pub fn parts(d: &Dome, b: &Build, every: bool) -> Result<Vec<Solid>, String> {
    let j = joints(d, b)?;
    let (types, of) = d.strut_types();
    if let Some(t) = types.first() {
        if t.0 - 2.0 * j.end < b.strut {
            return Err(format!("strut A ({:.1} mm between hub centres) is too short for hubs reaching {:.1} mm along it: make the dome bigger, the frequency lower or the struts and hubs thinner", t.0, j.end));
        }
    }
    let solid_faces = if b.stock == Stock::Printed || b.print_panels { b.solid.iter().filter(|&&x| x).count() } else { 0 };
    let struts = if b.stock == Stock::Printed { d.edges.len() } else { 0 };
    let total = if every { struts + d.v.len() + solid_faces + b.ring as usize } else { 0 };
    if total > 600 {
        return Err(format!("every part would be {total} objects, too many to work with: use One of each (each named with how many to print)"));
    }
    let mut items: Vec<(String, Solid, usize)> = vec![];
    let groups = strut_groups(d, b, &of);
    for (gi, (_, _, ei, count)) in groups.iter().enumerate() {
        if b.stock != Stock::Printed {
            break; // bought: see the cut list
        }
        let tag = strut_tag(&groups, gi);
        let e = d.edges[*ei];
        let g = line(d, e[0] as usize, e[1] as usize);
        let m = strut_m(d, b, &j, e[0] as usize, e[1] as usize, b.strut, true)?;
        let mut s = to_print(&m, g.p, &g.print_frame(b.joint == Joint::Plate));
        let size = (b.strut * 0.7).min(8.0).min((g.len - 2.0 * j.end) * 0.3);
        if b.labels && b.sides == 4 && size >= 2.0 {
            if let Some(t) = letters(&tag, size, 0.4, g.len / 2.0, 0.0, b.strut / 2.0, std::f64::consts::FRAC_PI_2) {
                s = export(&manifold_of(&[s, t])?, "");
            }
        }
        items.push((format!("Strut {tag}"), s, *count));
    }
    // hubs: one of each shape, made in parallel
    let nbrs = neighbours(d, &of);
    let hub_types = hub_groups(d, &nbrs);
    let hubs: Vec<Solid> = std::thread::scope(|sc| {
        let hs: Vec<_> = hub_types.iter().map(|(_, i, _)| {
            let (nb, jj, i) = (&nbrs, &j, *i);
            sc.spawn(move || hub_m(d, b, jj, i, &nb[i]).map(|m| to_print(&m, d.v[i], &frame(sub(d.centre(), d.v[i])))))
        }).collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a hub failed".into()))).collect::<Result<Vec<_>, _>>()
    })?;
    for (k, ((_, first, count), s)) in hub_types.iter().zip(hubs).enumerate() {
        items.push((format!("Hub {} ({} struts)", k + 1, nbrs[*first].len()), s, *count));
    }
    let panel_types = panel_groups(d, b, &of);
    for (k, (_, fi, count)) in panel_types.iter().enumerate() {
        if b.stock != Stock::Printed && !b.print_panels {
            break; // cut from sheet: see the cut list
        }
        let (s, _, _, _) = panel_part(d, b, &j, *fi, &(k + 1).to_string())?;
        items.push((format!("Panel {}", k + 1), s, *count));
    }
    if b.ring {
        let pieces = ring_pieces(d, b, 0.0, b.strut);
        if !pieces.is_empty() {
            items.push(("Base ring".into(), export(&union_all(pieces)?, ""), 1));
        }
    }
    let mut out: Vec<Solid> = vec![];
    for (name, s, count) in items {
        if every {
            for _ in 0..count {
                let mut c = s.clone();
                c.name = name.clone();
                out.push(c);
            }
        } else {
            let mut c = s;
            c.name = if count > 1 { format!("{name} x {count}") } else { name };
            out.push(c);
        }
    }
    lay_out(&mut out, 3.0);
    Ok(out)
}

/// How well the joints fit, measured in place on the busiest hub, one of its struts and a solid
/// panel beside it: overlaps (mm^3) that should be nothing, and ones showing the clearance is
/// really there. For the tests.
pub fn fit(v: &Values) -> Result<serde_json::Value, String> {
    let (d, b) = setup(v)?;
    let j = joints(&d, &b)?;
    let (_, of) = d.strut_types();
    let nbrs = neighbours(&d, &of);
    let i = (0..d.v.len()).max_by_key(|&i| (nbrs[i].len(), usize::MAX - i)).unwrap();
    let k = nbrs[i][0].0;
    let w = b.strut;
    let vol = |a: &Manifold, c: &Manifold| a.intersection(c).volume();
    let hub = hub_m(&d, &b, &j, i, &nbrs[i])?;
    let strut = strut_m(&d, &b, &j, i, k, w, true)?;
    let mut out = serde_json::Map::new();
    out.insert("hub_strut".into(), json!(vol(&hub, &strut)));
    if b.joint == Joint::Socket || b.joint == Joint::Snap {
        out.insert("tight".into(), json!(vol(&hub, &strut_m(&d, &b, &j, i, k, w + 2.0 * j.clr - 0.05, true)?)));
        out.insert("loose".into(), json!(vol(&hub, &strut_m(&d, &b, &j, i, k, w + 2.0 * j.clr + 0.1, true)?)));
    }
    let both = hub.union(&strut);
    let g = line(&d, i, k);
    if j.pin > 0.0 {
        out.insert("pin".into(), json!(vol(&both, &import(&rod(g.at(j.floor + j.depth / 2.0), g.a, j.pin + j.clr - 0.05, 4.0 * w))?)));
    }
    if b.joint == Joint::Snap {
        out.insert("no_groove".into(), json!(vol(&hub, &strut_m(&d, &b, &j, i, k, w, false)?)));
    }
    if b.joint == Joint::Plate {
        let n = unit(sub(d.centre(), g.p));
        let u = unit(sub(g.d, mul(n, dot(g.d, n))));
        out.insert("bolt".into(), json!(vol(&both, &import(&rod(add(g.p, mul(u, j.bolt_at)), n, j.hole - 0.05, 4.0 * j.plate + 2.0))?)));
    }
    // a solid panel on that strut, against its struts and hubs, and its neighbour across the strut
    let faces: Vec<usize> = (0..d.faces.len()).filter(|&fi| b.solid[fi] && d.faces[fi].contains(&(i as u32)) && d.faces[fi].contains(&(k as u32))).collect();
    if let Some(&fi) = faces.first() {
        let (s, o, f, _) = panel_part(&d, &b, &j, fi, "1")?;
        let pm = import(&placed(&s, o, &f))?;
        let (ids, _) = face_round(&d, fi);
        let mut frame_parts = vec![];
        for m in 0..3 {
            let (x, y) = (ids[m], ids[(m + 1) % 3]);
            frame_parts.push(strut_m(&d, &b, &j, x, y, w, true)?);
            frame_parts.push(hub_m(&d, &b, &j, x, &nbrs[x])?);
        }
        let fr = Manifold::batch_boolean(&frame_parts, OpType::Add);
        out.insert("panel_frame".into(), json!(vol(&pm, &fr)));
        if let Some(&other) = faces.get(1) {
            let (s2, o2, f2, _) = panel_part(&d, &b, &j, other, "2")?;
            out.insert("panel_panel".into(), json!(vol(&pm, &import(&placed(&s2, o2, &f2))?)));
        }
        if b.panel_joint == PanelJoint::Tabs {
            let g0 = line(&d, ids[0], ids[1]);
            let st = strut_m(&d, &b, &j, ids[0], ids[1], w, true)?;
            let r = import(&rod(g0.at(g0.len / 3.0), g0.a, j.pilot.min(j.screw + j.clr) - 0.05, 4.0 * (w + b.panel) + 4.0))?;
            out.insert("screw".into(), json!(vol(&pm.union(&st), &r)));
        }
    }
    Ok(serde_json::Value::Object(out))
}

/// Lay `parts` out in rows on the plate (in order, `gap` apart), the whole set centred.
fn lay_out(parts: &mut [Solid], gap: f64) {
    let boxes: Vec<(P3, P3)> = parts.iter().map(|s| {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in &s.v {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }).collect();
    let area: f64 = boxes.iter().map(|(lo, hi)| (hi[0] - lo[0] + gap) * (hi[1] - lo[1] + gap)).sum();
    let widest = boxes.iter().map(|(lo, hi)| hi[0] - lo[0]).fold(0.0, f64::max);
    let row_w = widest.max(area.sqrt() * 1.2);
    let (mut x, mut y, mut row_h) = (0.0, 0.0, 0.0f64);
    let mut at: Vec<[f64; 2]> = vec![];
    for (lo, hi) in &boxes {
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        if x > 0.0 && x + w > row_w {
            x = 0.0;
            y += row_h + gap;
            row_h = 0.0;
        }
        at.push([x, y]);
        x += w + gap;
        row_h = row_h.max(h);
    }
    let w_all = at.iter().zip(&boxes).map(|(a, (lo, hi))| a[0] + hi[0] - lo[0]).fold(0.0, f64::max);
    let h_all = y + row_h;
    for ((s, a), (lo, _)) in parts.iter_mut().zip(&at).zip(&boxes) {
        let (dx, dy, dz) = (a[0] - lo[0] - w_all / 2.0, a[1] - lo[1] - h_all / 2.0, -lo[2]);
        for p in &mut s.v {
            *p = [p[0] + dx, p[1] + dy, p[2] + dz];
        }
    }
}
