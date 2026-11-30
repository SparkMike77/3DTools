//! What the engine tests share: test meshes (clean shapes and deliberately broken ones), a client
//! speaking the editor's messages to the engine in this process, and measurements.
#![allow(dead_code)]

use serde_json::{json, Value};
use sidecar::store::{Mesh, P3, Tri};

// --- meshes ----------------------------------------------------------------------------------

pub fn cube(size: f64) -> Mesh {
    let v = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
    let f = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    Mesh::new(v.iter().map(|p| p.map(|x| x * size)).collect(), f.to_vec(), "cube")
}

/// A box from the origin to (lx, ly, lz).
pub fn boxm(lx: f64, ly: f64, lz: f64) -> Mesh {
    let mut m = cube(1.0);
    for p in &mut m.v {
        *p = [p[0] * lx, p[1] * ly, p[2] * lz];
    }
    m
}

/// Closed, outward-facing UV sphere with 2 * segments * (rings - 1) triangles.
pub fn sphere(radius: f64, rings: u32, segments: u32) -> Mesh {
    use std::f64::consts::PI;
    let mut v = vec![[0.0, 0.0, radius]];
    for i in 1..rings {
        let phi = PI * i as f64 / rings as f64;
        for j in 0..segments {
            let th = 2.0 * PI * j as f64 / segments as f64;
            v.push([radius * phi.sin() * th.cos(), radius * phi.sin() * th.sin(), radius * phi.cos()]);
        }
    }
    v.push([0.0, 0.0, -radius]);
    let bottom = v.len() as u32 - 1;
    let ring = |i: u32, j: u32| 1 + (i - 1) * segments + j % segments;
    let mut f: Vec<Tri> = (0..segments).map(|j| [0, ring(1, j), ring(1, j + 1)]).collect();
    for i in 1..rings - 1 {
        for j in 0..segments {
            let (a, b, c, d) = (ring(i, j), ring(i, j + 1), ring(i + 1, j), ring(i + 1, j + 1));
            f.push([a, c, d]);
            f.push([a, d, b]);
        }
    }
    f.extend((0..segments).map(|j| [bottom, ring(rings - 1, j + 1), ring(rings - 1, j)]));
    Mesh::new(v, f, "sphere")
}

/// One flipped triangle and one missing (a hole).
pub fn broken_cube() -> Mesh {
    let mut m = cube(10.0);
    m.f[2] = [m.f[2][2], m.f[2][1], m.f[2][0]];
    m.f.remove(11);
    m.name = "broken_cube".into();
    m
}

/// A small fixed-seed generator (the tests need variety, not quality).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 31) as f64
    }
}

/// Sphere with a few patches removed, a band of flipped faces, degenerates and duplicates.
pub fn holey_sphere(seed: u64) -> Mesh {
    let m = sphere(20.0, 32, 48);
    let mut rng = Rng::new(seed);
    let centres: Vec<P3> = (0..4).map(|_| m.v[rng.below(m.v.len())]).collect();
    let mut f: Vec<Tri> = m
        .f
        .iter()
        .copied()
        .filter(|t| {
            let c = centroid(&m.v, *t);
            centres.iter().all(|p| dist(c, *p) > 4.0)
        })
        .collect();
    for _ in 0..f.len() / 20 {
        let k = rng.below(f.len());
        f[k] = [f[k][2], f[k][1], f[k][0]];
    }
    let dup: Vec<Tri> = f[..10].to_vec();
    f.extend(dup);
    f.push([0, 0, 1]);
    f.push([5, 6, 5]);
    Mesh::new(m.v, f, "holey_sphere")
}

pub fn inverted(m: &Mesh) -> Mesh {
    Mesh::new(m.v.clone(), m.f.iter().map(|t| [t[2], t[1], t[0]]).collect(), m.name.clone())
}

/// Two cubes sharing one vertex (a non-manifold vertex), plus a fin face on an edge.
pub fn bowtie() -> Mesh {
    let (a, b) = (cube(10.0), cube(10.0));
    let mut v = a.v.clone();
    v.extend(b.v.iter().map(|p| p.map(|x| x + 10.0)));
    v.push([5.0, 5.0, 20.0]);
    let mut f = a.f.clone();
    f.extend(b.f.iter().map(|t| t.map(|i| i + 8)));
    f.push([4, 5, 16]); // fin hanging off edge 4-5
    let f = f.into_iter().map(|t| t.map(|i| if i == 8 { 6 } else { i })).collect(); // b's corner onto a's vertex 6
    Mesh::new(v, f, "bowtie")
}

pub fn moved(m: &Mesh, d: P3) -> Mesh {
    Mesh::new(m.v.iter().map(|p| [p[0] + d[0], p[1] + d[1], p[2] + d[2]]).collect(), m.f.clone(), m.name.clone())
}

/// `m` resting on z = 0, then moved by `d`.
pub fn placed(m: &Mesh, d: P3) -> Mesh {
    let z = m.v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    moved(m, [d[0], d[1], d[2] - z])
}

/// The meshes, moved, as one mesh.
pub fn combine(parts: &[(&Mesh, P3)]) -> Mesh {
    let (mut v, mut f) = (Vec::new(), Vec::new());
    for (m, d) in parts {
        let n = v.len() as u32;
        v.extend(m.v.iter().map(|p| [p[0] + d[0], p[1] + d[1], p[2] + d[2]]));
        f.extend(m.f.iter().map(|t| t.map(|i| i + n)));
    }
    Mesh::new(v, f, "combined")
}

// --- head-like ---------------------------------------------------------------------------------

pub fn ellipsoid(a: f64, b: f64, c: f64, n: usize, centre: [f64; 3]) -> Mesh {
    let th: Vec<f64> = (1..n).map(|i| std::f64::consts::PI * i as f64 / n as f64).collect();
    let ph: Vec<f64> = (0..2 * n).map(|j| 2.0 * std::f64::consts::PI * j as f64 / (2 * n) as f64).collect();
    let (nt, np) = (th.len(), ph.len());
    let mut v: Vec<[f64; 3]> = Vec::new();
    for &t in &th {
        for &p in &ph {
            v.push([a * t.sin() * p.cos() + centre[0], b * t.sin() * p.sin() + centre[1], c * t.cos() + centre[2]]);
        }
    }
    let idx = |i: usize, j: usize| (i * np + j % np) as u32;
    let (top, bot) = (v.len() as u32, v.len() as u32 + 1);
    v.push([centre[0], centre[1], c + centre[2]]);
    v.push([centre[0], centre[1], -c + centre[2]]);
    let mut f = Vec::new();
    for j in 0..np {
        f.push([top, idx(0, j), idx(0, j + 1)]);
    }
    for i in 0..nt - 1 {
        for j in 0..np {
            f.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
        }
    }
    for i in 0..nt - 1 {
        for j in 0..np {
            f.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    for j in 0..np {
        f.push([idx(nt - 1, j), bot, idx(nt - 1, j + 1)]);
    }
    Mesh::new(v, f, "")
}

/// An egg-ish head 152 wide, 196 long, sitting on z = 0 (cut flat at the neck).
pub fn head() -> Mesh {
    ellipsoid(76.0, 98.0, 115.0, 80, [0.0, 0.0, 75.0])
}

// --- measuring -------------------------------------------------------------------------------

pub fn volume(m: &Mesh) -> f64 {
    m.f.iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.v[i as usize]);
            let cr = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            a[0] * cr[0] + a[1] * cr[1] + a[2] * cr[2]
        })
        .sum::<f64>()
        / 6.0
}

pub fn bounds(m: &Mesh) -> (P3, P3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in &m.f {
        for &i in t {
            for k in 0..3 {
                lo[k] = lo[k].min(m.v[i as usize][k]);
                hi[k] = hi[k].max(m.v[i as usize][k]);
            }
        }
    }
    (lo, hi)
}

pub fn size(m: &Mesh) -> P3 {
    let (lo, hi) = bounds(m);
    [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
}

pub fn centroid(v: &[P3], t: Tri) -> P3 {
    let [a, b, c] = t.map(|i| v[i as usize]);
    [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
}

pub fn dist(a: P3, b: P3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub fn diagnose(m: &Mesh) -> check::Diagnosis {
    check::diagnose(&m.v, &m.f, None)
}

/// `a` within `rel` of `b` (relative), as pytest.approx.
pub fn approx(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-300) || (a - b).abs() < 1e-12
}

#[macro_export]
macro_rules! assert_approx {
    ($a:expr, $b:expr, $rel:expr) => {{
        let (a, b): (f64, f64) = ($a, $b);
        assert!($crate::common::approx(a, b, $rel), "{} = {a}, expected {b} (rel {})", stringify!($a), $rel);
    }};
}

// --- the engine, as the editor speaks to it --------------------------------------------------

pub const IDENTITY: [f64; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// Column-major, as three.js sends it.
pub fn translate(x: f64, y: f64, z: f64) -> Value {
    json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1])
}

pub fn rotz(deg: f64, x: f64, y: f64, z: f64) -> Value {
    let (s, c) = deg.to_radians().sin_cos();
    json!([c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, x, y, z, 1])
}

pub fn item(id: &Value, matrix: Value) -> Value {
    json!({"id": id, "matrix": matrix})
}

pub struct Client {
    engine: sidecar::Local,
    /// Every message of the last request, progress first.
    pub sent: Vec<Value>,
}

impl Client {
    pub fn new() -> Client {
        Client { engine: sidecar::Local::new(), sent: Vec::new() }
    }

    /// The final reply: {"result": ...} or {"error": ...}.
    pub fn request(&mut self, cmd: &str, args: Value) -> Value {
        self.sent = self.engine.request(cmd, args);
        self.sent.last().cloned().unwrap_or(Value::Null)
    }

    pub fn call(&mut self, cmd: &str, args: Value) -> Result<Value, String> {
        let r = self.request(cmd, args);
        match r.get("error") {
            Some(e) => Err(e.as_str().unwrap_or("").to_string()),
            None => Ok(r["result"].clone()),
        }
    }

    /// `call`, failing the test on an error.
    pub fn ok(&mut self, cmd: &str, args: Value) -> Value {
        self.call(cmd, args.clone()).unwrap_or_else(|e| panic!("{cmd} {args}: {e}"))
    }

    pub fn err(&mut self, cmd: &str, args: Value) -> String {
        match self.call(cmd, args) {
            Err(e) => e,
            Ok(r) => panic!("{cmd} should have failed, gave {}", &r.to_string()[..r.to_string().len().min(200)]),
        }
    }

    /// Hand the engine a mesh (full precision): its reply.
    pub fn put(&mut self, m: &Mesh) -> Value {
        let v: Vec<f64> = m.v.iter().flatten().copied().collect();
        let f: Vec<u32> = m.f.iter().flatten().copied().collect();
        self.ok("put", json!({"vertices": sidecar::b64::f64s(&v), "triangles": sidecar::b64::u32s(&f), "precision": "f8", "name": m.name}))
    }

    pub fn progress(&self) -> Vec<(f64, Option<String>)> {
        self.sent
            .iter()
            .filter(|m| m.get("progress").is_some())
            .map(|m| (m["progress"].as_f64().unwrap(), m.get("detail").and_then(Value::as_str).map(String::from)))
            .collect()
    }
}

/// A mesh the engine sent, in the frame of the request ("center" added back).
pub fn mesh_of(res: &Value) -> Mesh {
    let vb = sidecar::b64::decode(res["vertices"].as_str().expect("a mesh")).unwrap();
    let tb = sidecar::b64::decode(res["triangles"].as_str().unwrap()).unwrap();
    let c: Vec<f64> = res["center"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect()).unwrap_or(vec![0.0; 3]);
    let f8 = res.get("precision").and_then(Value::as_str) != Some("f4");
    let v: Vec<P3> = if f8 {
        vb.chunks(24).map(|p| std::array::from_fn(|k| f64::from_le_bytes(p[k * 8..k * 8 + 8].try_into().unwrap()) + c[k])).collect()
    } else {
        vb.chunks(12).map(|p| std::array::from_fn(|k| f32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().unwrap()) as f64 + c[k])).collect()
    };
    let f: Vec<Tri> = tb.chunks(12).map(|p| std::array::from_fn(|k| u32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().unwrap()))).collect();
    Mesh::new(v, f, res.get("name").and_then(Value::as_str).unwrap_or(""))
}

pub fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tools3d-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn write_stl(path: &std::path::Path, meshes: &[&Mesh]) {
    let ms: Vec<meshio::Mesh> = meshes.iter().map(|m| meshio::Mesh { vertices: m.v.clone(), triangles: m.f.clone(), name: m.name.clone() }).collect();
    std::fs::write(path, meshio::write_stl_bytes(&ms)).unwrap();
}

pub fn read_mesh(path: &std::path::Path) -> Vec<Mesh> {
    meshio::read_mesh(path).unwrap().into_iter().map(|m| Mesh::new(m.vertices, m.triangles, m.name)).collect()
}
