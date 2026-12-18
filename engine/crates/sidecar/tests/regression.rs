//! The regression set: real operations that went wrong before (see docs/geometry-robustness).
//! The meshes are the user's and are not in this public repo: each JSON file in the folder named
//! by THREEDTOOLS_REGRESSION (default: ~/3DTools-regression) holds cases
//! {name, op, a: [{vertices, triangles, matrix}], b: [...]}, placed as the editor places them.
//! Run with: cargo test --release -p sidecar --test regression -- --ignored --nocapture

use serde_json::Value;
use sidecar::boolean::{self, Op, RepairOpts};
use sidecar::store::Mesh;

type P3 = [f64; 3];

fn placed(o: &Value) -> Mesh {
    let num = |v: &Value| v.as_f64().unwrap();
    let fl: Vec<f64> = o["vertices"].as_array().unwrap().iter().map(num).collect();
    let tri: Vec<u32> = o["triangles"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
    let mat: Vec<f64> = o["matrix"].as_array().unwrap().iter().map(num).collect();
    let r = |i: usize, j: usize| mat[j * 4 + i];
    // (as store.rs places a mesh)
    let v: Vec<P3> = fl.chunks(3).map(|p| std::array::from_fn(|i| p[2].mul_add(r(i, 2), p[1].mul_add(r(i, 1), p[0] * r(i, 0))) + r(i, 3))).collect();
    let det = r(0, 0) * (r(1, 1) * r(2, 2) - r(1, 2) * r(2, 1)) - r(0, 1) * (r(1, 0) * r(2, 2) - r(1, 2) * r(2, 0)) + r(0, 2) * (r(1, 0) * r(2, 1) - r(1, 1) * r(2, 0));
    let f = tri.chunks(3).map(|t| if det < 0.0 { [t[2], t[1], t[0]] } else { [t[0], t[1], t[2]] }).collect();
    Mesh::new(v, f, o["name"].as_str().unwrap_or(""))
}

#[test]
#[ignore]
fn regression_set() {
    let dir = std::env::var("THREEDTOOLS_REGRESSION").unwrap_or_else(|_| {
        format!("{}/3DTools-regression", std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap())
    });
    let mut files: Vec<_> = std::fs::read_dir(&dir).expect("no regression folder").filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let mut failed = Vec::new();
    for file in files {
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        for case in d["cases"].as_array().unwrap() {
            if std::env::var("CASE").is_ok_and(|c| !case["name"].as_str().unwrap().contains(&c)) { continue; }
            let name = case["name"].as_str().unwrap();
            if case["op"] == "repair" {
                if !repair_case(case, name) {
                    failed.push(name.to_string());
                }
                continue;
            }
            if case["op"] == "cut" {
                if !cut_case(case, name) {
                    failed.push(name.to_string());
                }
                continue;
            }
            let op = Op::parse(case["op"].as_str().unwrap()).unwrap();
            let a: Vec<Mesh> = case["a"].as_array().unwrap().iter().map(placed).collect();
            let b: Vec<Mesh> = case["b"].as_array().unwrap().iter().map(placed).collect();
            // the arrangement on its own: crossings left by rounding
            let all: Vec<&Mesh> = a.iter().chain(&b).collect();
            let (mut v, mut f, mut parts) = (Vec::new(), Vec::new(), Vec::new());
            for (i, m) in all.iter().enumerate() {
                let n = v.len() as u32;
                v.extend_from_slice(&m.v);
                f.extend(m.f.iter().map(|t| t.map(|x| x + n)));
                parts.extend(std::iter::repeat_n(i as u32, m.f.len()));
            }
            let aop = match op { Op::Union => arrange::Op::Union, Op::Intersect => arrange::Op::Intersect, Op::Subtract => arrange::Op::Subtract };
            let t = std::time::Instant::now();
            let raw = match arrange::run_parts(&v, &f, &parts, a.len() as u32, aop) {
                Ok((out, log)) => {
                    let settle = log.iter().find(|(w, _)| w.starts_with("settle")).map(|(w, s)| format!("{w} in {s:.2}s")).unwrap_or_default();
                    let (rv, rf, _) = repair::topology::repair_topology(&out.vertices, &out.triangles, Some(0.0), &mut |_| {});
                    let dd = check::diagnose(&rv, &rf, None);
                    format!("arrange {:.1}s, crossings {} [{settle}]", t.elapsed().as_secs_f64(), dd.self_intersections)
                }
                Err(e) => format!("arrange failed: {e}"),
            };
            // the whole Boolean as the editor runs it
            let t = std::time::Instant::now();
            let step = |_: f64, _: Option<&str>| {};
            let r = boolean::boolean(&a, &b, op, name, &step, (true, true), &RepairOpts::default());
            let whole = match &r {
                Ok((m, log)) => format!("boolean {:.1}s, {} tris, {}", t.elapsed().as_secs_f64(), m.f.len(),
                    log.diagnosis.as_ref().map_or("not checked".into(), |d| if d.valid() { "valid".to_string() } else { format!("INVALID ({} crossings)", d.self_intersections) })),
                Err(e) => format!("boolean FAILED after {:.1}s: {e}", t.elapsed().as_secs_f64()),
            };
            // Manifold
            let t = std::time::Instant::now();
            let mf = match sidecar::manifold_ops::boolean(&a, &b, op, name) {
                Ok(m) => {
                    let secs = t.elapsed().as_secs_f64();
                    let dd = check::diagnose(&m.v, &m.f, None);
                    let vol = boolean::signed_volume(&m);
                    let dev = r.as_ref().ok().map(|(old, _)| sidecar::inspect_cmds::deviation_summary(&m, old).get("hausdorff").and_then(|x| x.as_f64()).unwrap_or(f64::NAN));
                    format!("manifold {secs:.2}s, {} tris, vol {vol:.1}, {}, furthest from the old result {:?} mm", m.f.len(), sidecar::store::summary(&dd), dev)
                }
                Err(e) => format!("manifold FAILED: {e}"),
            };
            let old_vol = r.as_ref().map_or(f64::NAN, |(m, _)| boolean::signed_volume(m));
            println!("{name}:\n  {raw}\n  {whole}, vol {old_vol:.1}\n  {mf}");
            if r.as_ref().map_or(true, |(_, l)| l.diagnosis.as_ref().is_some_and(|d| !d.valid())) {
                failed.push(name.to_string());
            }
        }
    }
    assert!(failed.is_empty(), "not clean: {failed:?}");
}


/// How long the health check takes on each object of the regression set, part by part.
#[test]
#[ignore]
fn check_timing() {
    let dir = std::env::var("THREEDTOOLS_REGRESSION").unwrap_or_else(|_| {
        format!("{}/3DTools-regression", std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap())
    });
    let mut seen = std::collections::HashSet::new();
    for e in std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()) {
        let d: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
        for case in d["cases"].as_array().unwrap() {
            for side in ["a", "b"] {
                for o in case[side].as_array().unwrap() {
                    let name = o["name"].as_str().unwrap_or("").to_string();
                    if !seen.insert(name.clone()) {
                        continue;
                    }
                    let m = placed(o);
                    let t = std::time::Instant::now();
                    let pairs = check::tritri::pairs(&m.v, &m.f, None);
                    let tp = t.elapsed().as_secs_f64();
                    let t = std::time::Instant::now();
                    let d = check::diagnose(&m.v, &m.f, None);
                    println!("{name:.30}: {} tris, pairs {} in {tp:.2}s, whole check {:.2}s, valid {}", m.f.len(), pairs.len(), t.elapsed().as_secs_f64(), d.valid());
                }
            }
        }
    }
}

/// A cut case: the old plane cut and Manifold's, each half checked. True when Manifold's halves
/// are both clean solids (or the plane misses).
fn cut_case(case: &Value, name: &str) -> bool {
    let m = placed(&case["a"][0]);
    let p3 = |v: &Value| -> P3 { std::array::from_fn(|k| v[k].as_f64().unwrap()) };
    let (point, normal) = (p3(&case["point"]), p3(&case["normal"]));
    let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    let n = normal.map(|x| x / len);
    let show = |halves: &Option<(Mesh, Mesh)>| match halves {
        None => "missed".to_string(),
        Some((a, b)) => [a, b].iter().map(|h| {
            let d = check::diagnose(&h.v, &h.f, None);
            format!("{} tris {} vol {:.1}", h.f.len(), if d.valid() { "valid".to_string() } else { sidecar::store::summary(&d) }, boolean::signed_volume(h))
        }).collect::<Vec<_>>().join(" / "),
    };
    let scale = repair::diagonal(&m.v);
    let t = std::time::Instant::now();
    let old = planecut::cut_clean(&m.v, &m.f, point, n, scale).map(|c| c.map(|c| (Mesh::new(c.above.vertices, c.above.triangles, ""), Mesh::new(c.below.vertices, c.below.triangles, ""))));
    let old_s = match &old { Ok(h) => format!("{:.2}s {}", t.elapsed().as_secs_f64(), show(h)), Err(e) => format!("FAILED ({})", e.0) };
    let t = std::time::Instant::now();
    let new = sidecar::manifold_ops::cut(&m, point, n);
    let ok = match &new { Ok(h) => h.as_ref().is_none_or(|(a, b)| [a, b].iter().all(|h| check::diagnose(&h.v, &h.f, None).valid())), Err(_) => false };
    let new_s = match &new { Ok(h) => format!("{:.2}s {}", t.elapsed().as_secs_f64(), show(h)), Err(e) => format!("FAILED ({e})") };
    println!("{name}:\n  planecut {old_s}\n  manifold {new_s}");
    if std::env::var("REFEREE").is_ok() {
        // the exact arrangement as referee: the solid intersected with a big box above the plane
        let (lo, hi) = (m.v.iter().fold([f64::INFINITY; 3], |a, p| std::array::from_fn(|k| a[k].min(p[k]))), m.v.iter().fold([f64::NEG_INFINITY; 3], |a, p| std::array::from_fn(|k| a[k].max(p[k]))));
        let r = 4.0 * scale;
        // an axis frame with n as its third axis
        let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let cr = |x: P3, y: P3| -> P3 { [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]] };
        let u = cr(n, a); let ul = (u[0]*u[0]+u[1]*u[1]+u[2]*u[2]).sqrt(); let u = u.map(|x| x / ul);
        let w = cr(n, u);
        let corner = |su: f64, sw: f64, sn: f64| -> P3 { std::array::from_fn(|k| point[k] + su * r * u[k] + sw * r * w[k] + sn * r * n[k]) };
        let v: Vec<P3> = (0..8).map(|i| corner(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { 0.0 } else { 1.0 })).collect();
        let f: Vec<[u32; 3]> = vec![[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
        let bx = Mesh::new(v, f, "box");
        let bx = if boolean::signed_volume(&bx) < 0.0 { Mesh::new(bx.v.clone(), bx.f.iter().map(|t| [t[0], t[2], t[1]]).collect(), "box") } else { bx };
        let mut vv = m.v.clone(); let nn = vv.len() as u32; vv.extend_from_slice(&bx.v);
        let mut ff = m.f.clone(); ff.extend(bx.f.iter().map(|t| t.map(|i| i + nn)));
        let labels: Vec<u8> = (0..ff.len()).map(|i| (i >= m.f.len()) as u8).collect();
        let _ = (lo, hi);
        match arrange::run(&vv, &ff, &labels, arrange::Op::Intersect) {
            Ok(o) => println!("  exact referee: above vol {:.1}", boolean::signed_volume(&Mesh::new(o.vertices, o.triangles, ""))),
            Err(e) => println!("  exact referee failed: {e}"),
        }
        let d = check::diagnose(&m.v, &m.f, None);
        println!("  input: {}", sidecar::store::summary(&d));
    }
    ok
}

/// A repair case: the meshes of "a" as one mesh, repaired as the editor repairs. True when the
/// result is a clean solid.
fn repair_case(case: &Value, name: &str) -> bool {
    let parts: Vec<Mesh> = case["a"].as_array().unwrap().iter().map(placed).collect();
    let m = boolean::combine(&parts, name);
    let before = check::diagnose(&m.v, &m.f, None);
    let t = std::time::Instant::now();
    let (fixed, log) = boolean::repair_mesh(&m, &RepairOpts::default(), &|_| {});
    let secs = t.elapsed().as_secs_f64();
    let d = check::diagnose(&fixed.v, &fixed.f, None);
    let dev = sidecar::inspect_cmds::deviation_summary(&fixed, &m).get("hausdorff").and_then(|x| x.as_f64()).unwrap_or(f64::NAN);
    println!("{name}:\n  input {}\n  repair {secs:.2}s: {}, vol {:.1} (input {:.1}), moved up to {dev:.2e} mm; {}",
        sidecar::store::summary(&before), sidecar::store::summary(&d), boolean::signed_volume(&fixed), boolean::signed_volume(&m), log.lines().join(", "));
    d.valid()
}

/// Repair of an STL file named by REPAIR_STL, as the app reads it.
#[test]
#[ignore]
fn repair_stl() {
    let path = std::env::var("REPAIR_STL").expect("REPAIR_STL");
    let ms = meshio::read_mesh(std::path::Path::new(&path)).unwrap();
    let m = Mesh::new(ms[0].vertices.clone(), ms[0].triangles.clone(), "stl");
    let t = std::time::Instant::now();
    let (fixed, log) = boolean::repair_mesh(&m, &RepairOpts::default(), &|_| {});
    let d = check::diagnose(&fixed.v, &fixed.f, None);
    println!("stl repair {:.2}s: {}; {}", t.elapsed().as_secs_f64(), sidecar::store::summary(&d), log.lines().join(", "));
}

/// Rebuild by slicing on the regression meshes (REBUILD_LAYER mm, default 0.02): estimate, time,
/// result health, volume against the input's.
#[test]
#[ignore]
fn rebuild_by_slicing() {
    let layer: f64 = std::env::var("REBUILD_LAYER").ok().and_then(|x| x.parse().ok()).unwrap_or(0.02);
    let dir = std::env::var("THREEDTOOLS_REGRESSION").unwrap_or_else(|_| {
        format!("{}/3DTools-regression", std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap())
    });
    let d: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/pibox_repair.json")).unwrap()).unwrap();
    for case in d["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        if std::env::var("CASE").is_ok_and(|c| !name.contains(&c)) {
            continue;
        }
        let parts: Vec<Mesh> = case["a"].as_array().unwrap().iter().map(placed).collect();
        let mut m = boolean::combine(&parts, name);
        if std::env::var("ON_SIDE").is_ok() {
            // as an OBJ file of it opens: turned about X
            m = Mesh::new(m.v.iter().map(|p| [p[0], -p[2], p[1]]).collect(), m.f.clone(), name);
        }
        let t = std::time::Instant::now();
        let est = sidecar::slices::estimate(&m, layer).unwrap();
        let te = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let r = sidecar::slices::rebuild(&m, layer, &|_, _| {});
        let secs = t.elapsed().as_secs_f64();
        match r {
            Ok(out) => {
                let dd = check::diagnose(&out.v, &out.f, None);
                if std::env::var("WHERE").is_ok() {
                    // where the touching pairs are: their heights, and whether flat or upright
                    let mut zs: std::collections::BTreeMap<i64, usize> = Default::default();
                    for (i, j, c) in check::tritri::pairs(&out.v, &out.f, None) {
                        if c != check::tritri::Contact::Touch { continue; }
                        let zi = out.f[i].iter().map(|&k| out.v[k as usize][2]).fold(f64::INFINITY, f64::min);
                        let flat_i = out.f[i].iter().all(|&k| (out.v[k as usize][2] - zi).abs() < 1e-9);
                        let flat_j = out.f[j].iter().all(|&k| (out.v[k as usize][2] - out.v[out.f[j][0] as usize][2]).abs() < 1e-9);
                        *zs.entry((zi * 100.0).round() as i64 * 10 + (flat_i as i64) * 2 + flat_j as i64).or_default() += 1;
                    }
                    println!("  touching by height (z*100, flat flags): {:?}", zs.iter().take(12).collect::<Vec<_>>());
                    let sh = repair::topology::shells(&out.v, &out.f);
                    println!("  shell volumes: {:?}", sh.volume.iter().map(|v| (v * 100.0).round() / 100.0).collect::<Vec<_>>());
                }
                println!("{name} at {layer} mm: estimate {} layers, ~{} tris ({te:.2}s); rebuilt in {secs:.1}s: {}, vol {:.1}", est.layers, est.triangles, sidecar::store::summary(&dd), boolean::signed_volume(&out));
            }
            Err(e) => println!("{name}: FAILED {e}"),
        }
    }
}
