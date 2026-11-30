//! Measuring through the editor's engine: surface fits, deviation and thickness maps, sections,
//! "clean to CAD shapes", how far a simplify strayed, tracing parts from pictures, and measuring
//! round a head.
mod common;
use common::*;
use serde_json::{json, Value};
use sidecar::store::Mesh;
use std::collections::HashMap;
use std::f64::consts::PI;

fn shape(c: &mut Client, kind: &str, params: Value) -> Mesh {
    mesh_of(&c.ok("shape", json!({"kind": kind, "params": params})))
}

fn f32s(b64: &Value) -> Vec<f32> {
    sidecar::b64::decode(b64.as_str().unwrap()).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Each triangle split in four (shared edges split once): points inside the faces.
fn split(m: &Mesh) -> Mesh {
    let mut v = m.v.clone();
    let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
    let mut f = Vec::new();
    for t in &m.f {
        let mut mid = [0u32; 3];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            mid[k] = *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let (p, q) = (v[a as usize], v[b as usize]);
                v.push([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0]);
                v.len() as u32 - 1
            });
        }
        f.extend([[t[0], mid[0], mid[2]], [mid[0], t[1], mid[1]], [mid[2], mid[1], t[2]], mid]);
    }
    Mesh::new(v, f, m.name.clone())
}

fn normal(m: &Mesh, t: [u32; 3]) -> [f64; 3] {
    let [a, b, c] = t.map(|i| m.v[i as usize]);
    let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
}

#[test]
fn fit_finds_a_bore_and_a_face() {
    let mut c = Client::new();
    let tube = shape(&mut c, "tube", json!({"diameter": 20, "wall": 3, "height": 15, "segments": 96}));
    let r = c.put(&tube);
    let local = mesh_of(&json!({"vertices": r["vertices"], "triangles": r["triangles"]}));
    let radial = |t: [u32; 3]| {
        let p = centroid(&local.v, t);
        p[0].hypot(p[1])
    };
    // a face on the inside wall: its normal points at the axis
    let inner = local.f.iter().position(|t| {
        let n = normal(&local, *t);
        n[2].abs() < 1e-9 * dist(n, [0.; 3]) && radial(*t) < 8.0
    });
    let fit = c.ok("fit", json!({"item": item(&r["id"], translate(5., 0., 0.)), "face": inner.unwrap()}));
    assert_eq!(fit["kind"], json!("cylinder"));
    assert!((num(&fit["radius"]) - 7.0).abs() < 1e-6 && fit["concave"] == json!(true));
    assert!((num(&fit["axis"][2]).abs() - 1.0).abs() < 1e-9);
    assert!((num(&fit["point"][0]) - 5.0).abs() < 1e-6); // in the world
    assert!((num(&fit["extent"][1]) - num(&fit["extent"][0]) - 15.0).abs() < 1e-6);
    let top = local.f.iter().position(|t| centroid(&local.v, *t)[2] > 7.4 && radial(*t) > 8.0 && radial(*t) < 9.9).unwrap();
    let plane = c.ok("fit", json!({"item": item(&r["id"], IDENTITY.into()), "face": top}));
    assert!(plane["kind"] == json!("plane") && num(&plane["form"]) < 1e-9);
}

#[test]
fn deviation_and_thickness_maps() {
    let mut c = Client::new();
    let a = c.ok("shape", json!({"kind": "sphere", "params": {"radius": 10.2, "segments": 48}}));
    let b = c.ok("shape", json!({"kind": "sphere", "params": {"radius": 10.0, "segments": 48}}));
    let d = c.ok("deviation", json!({"item": item(&a["id"], IDENTITY.into()), "reference": item(&b["id"], IDENTITY.into())}));
    let per = f32s(&d["per_vertex"]);
    let (lo, hi) = (per.iter().copied().fold(f32::INFINITY, f32::min), per.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    assert!((hi as f64 - 0.2).abs() < 1e-3 && lo > 0.0);
    assert!(num(&d["volume"]) > num(&d["reference_volume"]));
    let mut plate = shape(&mut c, "box", json!({"x": 30, "y": 30, "z": 2}));
    for _ in 0..3 {
        plate = split(&plate); // vertices inside the faces, where the normal is square to the wall
    }
    let p = c.put(&plate);
    let t = c.ok("thickness", json!({"item": item(&p["id"], IDENTITY.into())}));
    assert!((num(&t["min"]) - 2.0).abs() < 1e-6 && num(&t["found"]) == 1.0);
    assert!(f32s(&t["per_vertex"]).iter().all(|&x| x >= 2.0 - 1e-5)); // corners read thicker
}

#[test]
fn section_comes_back_in_world_xy_with_arcs() {
    let mut c = Client::new();
    let r = c.ok("shape", json!({"kind": "tube", "params": {"diameter": 20, "wall": 3, "height": 10, "segments": 128}}));
    let section = |c: &mut Client, m: Value, p: [f64; 3], n: [f64; 3]| c.ok("section", json!({"items": [item(&r["id"], m)], "point": p, "normal": n}));
    let s = section(&mut c, translate(30., 40., 0.), [0.; 3], [0., 0., 1.]);
    let loops = s["loops"].as_array().unwrap();
    assert_eq!(loops.len(), 2);
    let outer = loops.iter().find(|l| l["parent"].is_null()).unwrap();
    let hole = loops.iter().find(|l| !l["parent"].is_null()).unwrap();
    assert!(num(&outer["area"]) > 0.0 && 0.0 > num(&hole["area"]));
    let mean = |l: &Value, k: usize| {
        let p = l["points"].as_array().unwrap();
        p.iter().map(|q| num(&q[k])).sum::<f64>() / p.len() as f64
    };
    assert!((mean(outer, 0) - 30.0).abs() < 0.01 && (mean(outer, 1) - 40.0).abs() < 0.01);
    let els = outer["elements"].as_array().unwrap();
    assert_eq!(els.len(), 1);
    assert!(els[0]["type"] == json!("circle") && (num(&els[0]["radius"]) - 10.0).abs() < 0.01);
    assert!((num(&els[0]["center"][0]) - 30.0).abs() < 0.01 && (num(&els[0]["center"][1]) - 40.0).abs() < 0.01);
    // a cut from below gives the same outline (not mirrored)
    let s2 = section(&mut c, translate(30., 40., 0.), [0.; 3], [0., 0., -1.]);
    let o2 = s2["loops"].as_array().unwrap().iter().find(|l| l["parent"].is_null()).unwrap().clone();
    assert!((mean(&o2, 0) - 30.0).abs() < 0.01 && num(&o2["area"]) > 0.0);
    // exactly through the top face's corners: still two closed outlines
    let s3 = section(&mut c, IDENTITY.into(), [0., 0., 5.], [0., 0., 1.]);
    let l3 = s3["loops"].as_array().unwrap();
    assert!(l3.len() == 2 && l3.iter().all(|l| l["closed"] == json!(true)));
}

#[test]
fn cad_clean_squares_up_a_noisy_box() {
    let mut c = Client::new();
    let mut m = shape(&mut c, "box", json!({"x": 20, "y": 10, "z": 6}));
    for _ in 0..3 {
        m = split(&m);
    }
    let mut rng = Rng::new(1);
    for p in &mut m.v {
        for x in p.iter_mut() {
            *x += (rng.unit() - 0.5) * 0.01; // shaken: a "scan" of a box
        }
    }
    let r = c.put(&m);
    let out = c.ok("cad_clean", json!({"id": r["id"], "tol": 0.02}));
    let rep = &out["report"];
    assert_eq!(rep["kinds"], json!({"plane": 6}));
    assert!((num(&rep["coverage"]) - 1.0).abs() < 1e-3);
    assert_eq!(rep["after"], json!(12)); // flat faces need the fewest triangles
    assert_eq!(out["health"]["valid"], json!(true));
    let (lo, hi) = bounds(&mesh_of(&out));
    for (k, (l, h)) in [(-10.0, 10.0), (-5.0, 5.0), (-3.0, 3.0)].iter().enumerate() {
        assert!((lo[k] - l).abs() < 0.01 && (hi[k] - h).abs() < 0.01);
    }
    assert!(num(&rep["deviation"]["hausdorff"]) < 0.02);
}

#[test]
fn cad_clean_keeps_holes_and_bores() {
    let mut c = Client::new();
    let tube = shape(&mut c, "tube", json!({"diameter": 20, "wall": 3, "height": 10, "segments": 64}));
    let r = c.put(&split(&tube));
    let out = c.ok("cad_clean", json!({"id": r["id"]}));
    let rep = &out["report"];
    assert_eq!(rep["kinds"], json!({"plane": 2, "cylinder": 2}));
    let res = mesh_of(&out);
    assert!(out["health"]["valid"] == json!(true) && diagnose(&res).valid());
    // the walls keep their facets (512 each); each ring needs one triangle per rim point
    assert_eq!(rep["after"], json!(2 * 512 + 2 * 256));
    assert_approx!(volume(&res), volume(&tube), 1e-6);
}

#[test]
fn simplify_reports_how_far_it_strayed() {
    let mut c = Client::new();
    let r = c.ok("shape", json!({"kind": "sphere", "params": {"radius": 10, "segments": 64}}));
    let out = c.ok("simplify", json!({"id": r["id"], "ratio": 0.2}));
    let h = num(&out["deviation"]["hausdorff"]);
    assert!(0.0 < h && h < 0.5);
}

#[test]
fn tracing_a_scanned_part() {
    // 600 dpi scan of a 40 x 20 mm plate with a 10 mm hole, dark on a light lid
    let px = 600.0 / 25.4;
    let (w, h) = ((60.0 * px) as usize, (40.0 * px) as usize);
    let mut img = vec![230u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let (xx, yy) = (x as f64 + 0.5, y as f64 + 0.5);
            let plate = xx > 10.0 * px && xx < 50.0 * px && yy > 10.0 * px && yy < 30.0 * px;
            let hole = (xx - 30.0 * px).hypot(yy - 20.0 * px) < 5.0 * px;
            if plate && !hole {
                img[y * w + x] = 30;
            }
        }
    }
    let dir = tmpdir("scan");
    let path = dir.join("scan.png");
    {
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut enc = png::Encoder::new(file, w as u32, h as u32);
        enc.set_color(png::ColorType::Grayscale);
        let ppm = (600.0 / 0.0254f64).round() as u32;
        enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
    let mut c = Client::new();
    let info = c.ok("picture_info", json!({"path": path}));
    assert!((num(&info["dpi"]) - 600.0).abs() < 1.0);
    let mm = 25.4 / num(&info["dpi"]) * w as f64 / num(&info["width"]);
    let r = c.ok("trace_picture", json!({"path": path, "scale": {"mm_per_px": mm}, "tol": 0.05}));
    assert_eq!(r["dark_part"], json!(true));
    let all = r["outlines"].as_array().unwrap();
    let outer: Vec<&Value> = all.iter().filter(|o| o["parent"].is_null()).collect();
    let holes: Vec<&Value> = all.iter().filter(|o| !o["parent"].is_null()).collect();
    assert_eq!((outer.len(), holes.len()), (1, 1));
    let mut lines: Vec<f64> = outer[0]["elements"].as_array().unwrap().iter().filter(|e| e["type"] == json!("line")).map(|e| (num(&e["length"]) * 10.0).round() / 10.0).collect();
    lines.sort_by(f64::total_cmp);
    assert_eq!(lines, [20.0, 20.0, 40.0, 40.0]);
    let circ = &holes[0]["elements"][0];
    assert!(circ["type"] == json!("circle") && (num(&circ["radius"]) - 5.0).abs() < 0.02);
    assert!((num(&circ["center"][0]) - 30.0).abs() < 0.05 && (num(&circ["center"][1]) - 20.0).abs() < 0.05); // y up from the bottom
}

#[test]
fn head_section_measures_round_the_head() {
    let mut c = Client::new();
    let r = c.put(&head());
    let ctr: Vec<f64> = r["center"].as_array().unwrap().iter().map(num).collect();
    let s = c.ok("head_section", json!({"item": item(&r["id"], translate(ctr[0], ctr[1], ctr[2])), "height": 115})); // the egg's widest band
    assert!((num(&s["breadth"]) - 152.0).abs() < 0.5 && (num(&s["length"]) - 196.0).abs() < 0.5);
    let (a, b) = (76.0, 98.0f64);
    let perim = PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt()); // Ramanujan's ellipse perimeter
    assert_approx!(num(&s["circumference"]), perim, 0.002);
}
