//! The editor's commands, sent as the editor sends them: opening, repair, booleans and cuts in
//! the world, pictures, separating, export, errors, hulls, gears, precision, memory, and the
//! cut itself (exact halves, repairs first when it must).
mod common;
use common::*;
use serde_json::{json, Value};
use sidecar::boolean::cut;
use sidecar::store::Mesh;

fn shape(c: &mut Client, kind: &str, params: Value) -> Value {
    c.ok("shape", json!({"kind": kind, "params": params}))
}

fn f4(v: &[[f64; 3]]) -> String {
    let x: Vec<f32> = v.iter().flatten().map(|&x| x as f32).collect();
    sidecar::b64::f32s(&x)
}

fn tris(f: &[[u32; 3]]) -> String {
    sidecar::b64::u32s(&f.iter().flatten().copied().collect::<Vec<_>>())
}

#[test]
fn open_centres_meshes_and_reports_where() {
    let dir = tmpdir("open");
    write_stl(&dir.join("c.stl"), &[&cube(10.0)]);
    let mut c = Client::new();
    let objs = c.ok("open", json!({"path": dir.join("c.stl")}));
    let o = &objs[0];
    assert_eq!(objs.as_array().unwrap().len(), 1);
    assert_eq!((o["name"].as_str(), o["triangles_count"].as_u64()), (Some("c"), Some(12)));
    assert_eq!(o["center"], json!([5.0, 5.0, 5.0]));
    let local = mesh_of(&json!({"vertices": o["vertices"], "triangles": o["triangles"], "precision": o["precision"]}));
    assert_eq!(bounds(&local), ([-5.0; 3], [5.0; 3]));
}

#[test]
fn ascii_stl_and_obj_files_open() {
    let dir = tmpdir("ascii");
    let m = cube(10.0);
    let mut s = String::from("solid a\n");
    for t in &m.f {
        s += "facet normal 0 0 0\nouter loop\n";
        for &i in t {
            let p = m.v[i as usize];
            s += &format!("vertex {} {} {}\n", p[0], p[1], p[2]);
        }
        s += "endloop\nendfacet\n";
    }
    s += "endsolid a\n";
    std::fs::write(dir.join("a.stl"), s).unwrap();
    let back = &read_mesh(&dir.join("a.stl"))[0];
    assert_eq!((back.v.len(), back.f.len()), (8, 12));
}

const OBJ_CUBE: &str = "# a cube in metres, Y up, quads, with uv/normal indices and a stray unused vertex
o Scan
v -0.05 0 -0.05
v 0.05 0 -0.05
v 0.05 0 0.05
v -0.05 0 0.05
v -0.05 0.1 -0.05
v 0.05 0.1 -0.05
v 0.05 0.1 0.05
v -0.05 0.1 0.05
v 9 9 9
vt 0 0
vn 0 1 0
f 1/1/1 2/1/1 3/1/1 4/1/1
f 8 7 6 5
f 1 5 6 2
f 2 6 7 3
f 3 7 8 4
f -6 -2 -5 -9
";

#[test]
fn obj_scans_stand_up_in_mm() {
    let dir = tmpdir("obj");
    let p = dir.join("scan.obj");
    std::fs::write(&p, OBJ_CUBE).unwrap();
    let m = &read_mesh(&p)[0];
    assert_eq!((m.name.as_str(), m.f.len()), ("Scan", 12));
    assert!(diagnose(m).valid());
    let res = &Client::new().ok("open", json!({"path": p}))[0];
    assert!(size(&mesh_of(res)).iter().all(|&s| (s - 100.0).abs() < 1e-9));
    assert!(res["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("metres")));
    assert_eq!(res["center"][2], json!(50.0)); // was 0..0.1 along Y, now 0..100 mm up Z
    std::fs::write(&p, format!("{OBJ_CUBE}o Second\nv 1 1 1\nv 2 1 1\nv 1 2 1\nf -3 -2 -1\n")).unwrap();
    let names: Vec<String> = read_mesh(&p).into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["Scan", "Second"]);
}

#[test]
fn repair_and_health() {
    let mut c = Client::new();
    let m = broken_cube();
    let o = c.ok("put", json!({"vertices": f4(&m.v), "triangles": tris(&m.f)}));
    assert_eq!(c.ok("diagnose", json!({"id": o["id"]}))["valid"], json!(false));
    let fixed = c.ok("repair", json!({"id": o["id"]}));
    assert_eq!(fixed["health"]["valid"], json!(true));
    assert!(!fixed["log"].as_array().unwrap().is_empty());
    assert!(!c.progress().is_empty());
}

#[test]
fn cut_in_the_world_keeps_the_halves_asked_for() {
    let mut c = Client::new();
    let s = shape(&mut c, "box", json!({"x": 10, "y": 10, "z": 10}));
    let it = item(&s["id"], translate(0., 0., 5.)); // standing on the plate
    let r = c.ok("cut", json!({"items": [it], "point": [0, 0, 3], "normal": [0, 0, 1]}));
    let (above, below) = (mesh_of(&r[0]["above"]), mesh_of(&r[0]["below"]));
    assert_approx!(volume(&above), 700.0, 1e-6);
    assert_approx!(volume(&below), 300.0, 1e-6);
    assert!(bounds(&below).0[2].abs() < 1e-12);
    let r = c.ok("cut", json!({"items": [it], "point": [0, 0, 3], "normal": [0, 0, 1], "keep": "below"}));
    assert!(r[0]["above"].is_null() && r[0]["below"].is_object());
    assert_eq!(c.ok("cut", json!({"items": [it], "point": [0, 0, 30], "normal": [0, 0, 1]})), json!([null]));
}

#[test]
fn picture_plate_then_lithophane_in_the_same_frame() {
    let dir = tmpdir("picture");
    let path = dir.join("g.png");
    {
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut enc = png::Encoder::new(file, 300, 150);
        enc.set_color(png::ColorType::Grayscale);
        enc.write_header().unwrap().write_image_data(&vec![128u8; 300 * 150]).unwrap();
    }
    let mut c = Client::new();
    let plate = c.ok("image", json!({"path": path, "mode": "plate", "width": 60, "depth": 1}));
    assert!(plate["picture"].as_str().unwrap().starts_with("data:image/jpeg"));
    assert_eq!(plate["recipe"]["mode"], json!("plate"));
    let ctr: Vec<f64> = plate["center"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert!(ctr[0].abs() < 1e-9 && ctr[1].abs() < 1e-9 && (ctr[2] - 0.5).abs() < 1e-9);
    let m = mesh_of(&c.ok("image", json!({"path": path, "mode": "lithophane", "width": 60})));
    assert_approx!(size(&m)[0], 60.0, 1e-9);
    assert!(bounds(&m).0[2].abs() < 1e-6);
}

#[test]
fn intersect_of_three() {
    let mut c = Client::new();
    let s = shape(&mut c, "box", json!({"x": 10, "y": 10, "z": 10}));
    let items: Vec<Value> = [0., 4., 8.].iter().map(|&x| item(&s["id"], translate(x, 0., 0.))).collect();
    let r = c.ok("boolean", json!({"op": "intersect", "a": [items[0]], "b": [items[1], items[2]]}));
    assert_approx!(volume(&mesh_of(&r)), 200.0, 1e-6);
}

#[test]
fn separate_keeps_cavities_with_their_shell() {
    let mut c = Client::new();
    let m = combine(&[(&cube(30.0), [0.; 3]), (&inverted(&cube(10.0)), [10.; 3]), (&cube(5.0), [100.; 3])]);
    let o = c.ok("put", json!({"vertices": f4(&m.v), "triangles": tris(&m.f)}));
    let pieces = c.ok("separate", json!({"id": o["id"]}));
    let mut counts: Vec<u64> = pieces.as_array().unwrap().iter().map(|p| p["triangles_count"].as_u64().unwrap()).collect();
    counts.sort();
    assert_eq!(counts, [12, 24]);
}

#[test]
fn export_applies_mirroring() {
    let dir = tmpdir("export");
    let mut c = Client::new();
    let s = shape(&mut c, "cone", json!({}));
    let mirror = json!([-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
    c.ok("export", json!({"path": dir.join("out.stl"), "items": [item(&s["id"], mirror)]}));
    assert!(volume(&read_mesh(&dir.join("out.stl"))[0]) > 0.0); // winding flipped with the mirror: still outward
    let items = json!([{"id": s["id"], "matrix": IDENTITY, "name": "a"}, {"id": s["id"], "matrix": translate(50., 0., 0.), "name": "b"}]);
    c.ok("export", json!({"path": dir.join("out.3mf"), "items": items}));
    assert_eq!(read_mesh(&dir.join("out.3mf")).len(), 2);
}

#[test]
fn errors_are_reported_not_raised() {
    let mut c = Client::new();
    assert!(c.err("repair", json!({"id": 999})).contains("unknown mesh"));
    assert!(c.err("frobnicate", json!({})).contains("unknown command"));
    let b = shape(&mut c, "box", json!({}));
    assert!(c.err("diagnose", json!({"id": b["id"], "nope": 1})).contains("unexpected keyword argument"));
    assert!(c.err("gear", json!({"type": "bevel", "params": {}})).contains("unknown gear"));
}

#[test]
fn hull_wraps_the_placed_objects() {
    let mut c = Client::new();
    let s = shape(&mut c, "box", json!({"x": 10, "y": 10, "z": 10}));
    let r = c.ok("hull", json!({"items": [item(&s["id"], translate(0., 0., 0.)), item(&s["id"], translate(20., 0., 0.))]}));
    assert_eq!(r["health"]["valid"], json!(true));
    assert_approx!(volume(&mesh_of(&r)), 3000.0, 1e-9);
    let r = c.ok("hull2d", json!({"shapes_sets": [[[[[0, 0], [4, 0], [4, 4], [0, 4]], []]], [[[[6, 1], [8, 1], [7, 2]], []]]]}));
    let (outer, holes) = (&r[0][0], &r[0][1]);
    assert!(holes.as_array().unwrap().is_empty());
    assert_eq!(outer.as_array().unwrap().len(), 6);
}

#[test]
fn gears_and_threads_carry_their_settings() {
    let mut c = Client::new();
    let g = c.ok("gear", json!({"type": "spur", "params": {"module": 1.5, "teeth": 18, "thickness": 5, "bore": 0}}));
    assert_eq!(g["recipe"], json!({"kind": "gear", "type": "spur", "module": 1.5, "teeth": 18, "thickness": 5.0, "bore": 0.0}));
    assert!((size(&mesh_of(&g))[0] - 1.5 * 20.0).abs() < 0.01); // tip circle, sampled
    let n = c.ok("thread", json!({"type": "nut", "params": {"diameter": 5, "pitch": 0.8, "height": null}}));
    assert_eq!((n["recipe"]["type"].as_str(), n["health"]["valid"].as_bool()), (Some("nut"), Some(true)));
}

#[test]
fn vertices_travel_at_full_precision() {
    // What the app saves and hands back is exactly what the engine holds: float32 would move the
    // points of a boolean's thinnest triangles enough to make them cross.
    let mut c = Client::new();
    let v: Vec<[f64; 3]> = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].iter().map(|p| p.map(|x| x / 3.0 + 12.345678901234)).collect();
    let f = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];
    let o = c.put(&Mesh::new(v.clone(), f.to_vec(), ""));
    assert_eq!(o["precision"], json!("f8"));
    assert_eq!(mesh_of(&o).v, v); // not a bit lost, there and back
    let back = c.ok("put", json!({"vertices": o["vertices"], "triangles": o["triangles"], "precision": "f8"}));
    let ctr: Vec<f64> = o["center"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let again: Vec<[f64; 3]> = mesh_of(&back).v.iter().map(|p| [p[0] + ctr[0], p[1] + ctr[1], p[2] + ctr[2]]).collect();
    assert_eq!(again, v);
    let old = c.ok("put", json!({"vertices": f4(&v), "triangles": tris(&f)})); // version 1 projects
    assert!(mesh_of(&old).v.iter().zip(&v).all(|(p, q)| dist(*p, *q) < 1e-5));
}

#[test]
fn the_engine_asks_for_memory_and_runs_when_approved() {
    let mut c = Client::new();
    let r = c.ok("memory", json!({}));
    assert!(r["used"].as_f64().unwrap() > 0.0 && r["used"].as_f64() < r["allowed"].as_f64());
    let err = c.err("memory", json!({"need": 64u64 << 30}));
    assert!(err.starts_with("NEEDS_MEMORY "));
    let total: u64 = err.split(' ').nth(1).unwrap().parse().unwrap();
    // approved, it goes on (with room for what the tests running alongside take meanwhile)
    assert!(c.call("memory", json!({"need": 64u64 << 30, "_memory_ok": total + (1u64 << 30)})).is_ok());
    assert!(c.call("memory", json!({"need": 64u64 << 30})).is_err()); // only for that command
}

// --- the cut ---------------------------------------------------------------------------------

fn box20() -> Mesh {
    mesh_of(&Client::new().ok("shape", json!({"kind": "box", "params": {}})))
}

fn halves(m: &Mesh, p: [f64; 3], n: [f64; 3]) -> Option<(Mesh, Mesh, bool)> {
    cut(m, p, n, &sidecar::boolean::RepairOpts::default(), &|_| {}).unwrap_or_else(|(e, _)| panic!("{e}")).map(|(a, b, log)| (a, b, log.repaired))
}

#[test]
fn cut_halves_are_exact_solids() {
    let bx = box20();
    let hollow = combine(&[(&bx, [0.; 3]), (&inverted(&Mesh::new(bx.v.iter().map(|p| p.map(|x| x * 0.5)).collect(), bx.f.clone(), "")), [0.; 3])]);
    let mut c = Client::new();
    let low = c.ok("shape", json!({"kind": "box", "params": {"x": 20, "y": 20, "z": 10}}));
    let high = c.ok("shape", json!({"kind": "box", "params": {"x": 10, "y": 20, "z": 10}}));
    let l = mesh_of(&c.ok("boolean", json!({"op": "union", "a": [item(&low["id"], IDENTITY.into())], "b": [item(&high["id"], translate(-5., 0., 10.))]})));
    let two = combine(&[(&bx, [0.; 3]), (&bx, [30., 0., 0.])]);
    let cases: Vec<(&str, &Mesh, [f64; 3], [f64; 3], f64, usize)> = vec![
        ("box in half", &bx, [0., 0., 0.], [0., 0., 1.], 4000.0, 1),
        ("box at a slant", &bx, [1., 2., 0.], [0.3, 0.5, 1.], 3480.0, 1),
        ("box through two edges", &bx, [0., 0., 0.], [1., 1., 0.], 4000.0, 1),
        ("box through four corners", &bx, [0., 0., 0.], [0., 1., 1.], 4000.0, 1),
        ("through a cavity", &hollow, [0., 0., 0.3], [0., 0., 1.], 9.7 * 400.0 - 4.7 * 100.0, 1),
        ("along the cavity's ceiling", &hollow, [0., 0., 5.], [0., 0., 1.], 2000.0, 1),
        ("at an L's step", &l, [0., 0., 5.], [0., 0., 1.], 2000.0, 1),
        ("at an L's step, upside down", &l, [0., 0., 5.], [0., 0., -1.], 4000.0, 1),
        ("two solids at once", &two, [0., 0., 0.], [0., 0., 1.], 8000.0, 2),
    ];
    for (name, m, p, n, expected, shells) in cases {
        let (above, below, repaired) = halves(m, p, n).unwrap_or_else(|| panic!("{name}: missed"));
        assert!(diagnose(&above).valid() && diagnose(&below).valid(), "{name}");
        assert_eq!(diagnose(&above).shells, shells, "{name}");
        assert_approx!(volume(&above), expected, 1e-9);
        assert_approx!(volume(&above) + volume(&below), volume(m), 1e-9);
        assert!(!repaired, "{name}");
    }
}

#[test]
fn curved_solids_split_cleanly() {
    for kind in ["sphere", "torus", "cylinder"] {
        let m = mesh_of(&Client::new().ok("shape", json!({"kind": kind, "params": {}})));
        for n in [[0., 0., 1.], [1., 0., 0.], [0.3, -0.2, 1.]] {
            let (a, b, _) = halves(&m, [0.5, 0., 0.], n).unwrap();
            assert!(diagnose(&a).valid() && diagnose(&b).valid(), "{kind} {n:?}");
            assert_approx!(volume(&a) + volume(&b), volume(&m), 1e-9);
        }
    }
}

#[test]
fn plane_that_misses_or_only_touches() {
    let bx = box20();
    assert!(halves(&bx, [0., 0., 30.], [0., 0., 1.]).is_none());
    assert!(halves(&bx, [0., 0., 10.], [0., 0., 1.]).is_none()); // lies on the top face
}

#[test]
fn overlapping_shells_are_merged_before_cutting() {
    let bx = box20();
    let m = combine(&[(&bx, [0.; 3]), (&bx, [3.; 3])]);
    let (a, b, repaired) = halves(&m, [0., 0., 1.], [0., 0., 1.]).unwrap();
    assert!(repaired && diagnose(&a).valid() && diagnose(&b).valid());
    assert_approx!(volume(&a) + volume(&b), 2.0 * 8000.0 - 17f64.powi(3), 1e-9);
}

#[test]
fn open_mesh_is_closed_before_cutting() {
    let bx = box20();
    let open = Mesh::new(bx.v.clone(), bx.f[2..].to_vec(), "open");
    let (a, _, repaired) = halves(&open, [0.; 3], [0., 0., 1.]).unwrap();
    assert!(repaired);
    assert_approx!(volume(&a), 4000.0, 1e-9);
}

#[test]
fn cut_through_the_gap_between_pieces() {
    let bx = box20();
    let m = combine(&[(&bx, [0.; 3]), (&bx, [100., 0., 0.])]);
    let (a, b, repaired) = halves(&m, [50., 0., 0.], [1., 0., 0.]).unwrap();
    assert!(!repaired);
    assert!(bounds(&a).0[0] > 50.0 && bounds(&b).1[0] < 50.0);
    assert_eq!((a.f.len(), b.f.len()), (bx.f.len(), bx.f.len()));
    assert!(diagnose(&a).valid() && diagnose(&b).valid());
}

#[test]
fn keep_lets_go_of_every_other_mesh() {
    let mut c = Client::new();
    let a = shape(&mut c, "box", json!({"x": 10, "y": 10, "z": 10}))["id"].clone();
    let b = shape(&mut c, "box", json!({"x": 5, "y": 5, "z": 5}))["id"].clone();
    let r = c.ok("keep", json!({"ids": [a.clone()]}));
    assert_eq!((r["freed"].as_u64(), r["kept"].as_u64()), (Some(1), Some(1)));
    assert!(c.call("diagnose", json!({"id": a})).is_ok());
    let e = c.call("diagnose", json!({"id": b})).err().expect("b is gone");
    assert!(e.contains("unknown mesh"), "{e}");
}