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
