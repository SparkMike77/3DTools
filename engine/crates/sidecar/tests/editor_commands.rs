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
fn step_files_open_as_solids_named_after_the_file() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stepfile/tests/fixtures");
    let dir = tmpdir("step");
    // one solid: named after the file, whatever the file calls it inside
    std::fs::copy(fixtures.join("box.step"), dir.join("Bracket.step")).unwrap();
    let mut c = Client::new();
    let objs = c.ok("open", json!({"path": dir.join("Bracket.step")}));
    assert_eq!(objs.as_array().unwrap().len(), 1);
    assert_eq!(objs[0]["name"], json!("Bracket"));
    let m = mesh_of(&objs[0]);
    assert!(diagnose(&m).valid());
    assert!(approx(volume(&m), 6000.0, 1e-9), "{}", volume(&m));
    // inches come out in mm; .stp works too
    std::fs::copy(fixtures.join("box_inch.step"), dir.join("inch.stp")).unwrap();
    let m = mesh_of(&c.ok("open", json!({"path": dir.join("inch.stp")}))[0]);
    assert!(approx(volume(&m), 16387.064, 1e-6), "{}", volume(&m));
    // an assembly: one part per placed solid, with the assembly's names
    let objs = c.ok("open", json!({"path": fixtures.join("assembly_two_boxes.step")}));
    assert_eq!(objs.as_array().unwrap().len(), 2);
    assert!(objs.as_array().unwrap().iter().all(|o| o["name"] == json!("a")));
    // a finer mesh on request; a broken file is reported, not raised
    let coarse = mesh_of(&c.ok("open", json!({"path": fixtures.join("cylinder.step")}))[0]).f.len();
    let fine = mesh_of(&c.ok("open", json!({"path": fixtures.join("cylinder.step"), "fineness": 0.002}))[0]).f.len();
    assert!(fine > coarse, "{fine} > {coarse}");
    std::fs::write(dir.join("broken.step"), "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=PLANE(;\nENDSEC;\nEND-ISO-10303-21;\n").unwrap();
    assert!(c.err("open", json!({"path": dir.join("broken.step")})).contains("could not read this STEP file"));
}

#[test]
fn step_parts_mesh_again_and_their_holes_change_size() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stepfile/tests/fixtures/box_with_hole.step");
    let mut c = Client::new();
    let objs = c.ok("open", json!({"path": path}));
    // the part remembers the file, and the file comes once, for the app to keep
    let r = &objs[0]["recipe"];
    assert_eq!((r["kind"].as_str(), r["solid"].as_u64(), r["of"].as_u64()), (Some("step"), Some(0), Some(1)));
    let source = objs[0]["step_source"]["data"].as_str().unwrap().to_string();
    assert_eq!(objs[0]["step_source"]["key"], r["source"]);
    // a 20 x 20 x 10 block with one 5 mm hole through it
    let found = r["found"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    let h = &found[0];
    assert_eq!((h["diameter"].as_f64(), h["through"].as_bool(), h["resizable"].as_bool()), (Some(5.0), Some(true), Some(true)));
    let id = h["id"].as_str().unwrap().to_string();
    let part = |c: &mut Client, holes: Value, fineness: f64| {
        let o = c.ok("step_part", json!({"source": source, "solid": 0, "fineness": fineness, "holes": holes, "file": "box_with_hole.step"}));
        let m = mesh_of(&o);
        assert!(diagnose(&m).valid(), "{holes}");
        (o, volume(&m), m.f.len())
    };
    let area = |d: f64| std::f64::consts::PI * d * d / 4.0;
    // meshed again, finer
    let (o, v, fine) = part(&mut c, json!({}), 0.002);
    assert!(approx(v, 4000.0 - 10.0 * area(5.0), 1e-4), "{v}");
    assert!(fine > mesh_of(&objs[0]).f.len());
    assert_eq!(o["recipe"]["found"].as_array().unwrap().len(), 1);
    assert_eq!(o["name"], json!("box_with_hole"));
    let named = c.ok("step_part", json!({"source": source, "solid": 0, "file": "box_with_hole.step", "name": "Kept"}));
    assert_eq!(named["name"], json!("Kept"));
    // bigger, smaller, filled: never smaller than asked, by at most the fineness
    for (d, filled) in [(8.0, false), (3.0, false), (0.0, true)] {
        let (o, v, _) = part(&mut c, json!({ (id.clone()): d }), 0.02);
        let expected = if filled { 4000.0 } else { 4000.0 - 10.0 * area(d) };
        assert!(v <= expected + 1e-6 && v > expected - 10.0 * (area(d + 0.08) - area(d)), "Ø{d}: {v} against {expected}");
        assert_eq!(o["recipe"]["holes"][&id], json!(d));
        assert_eq!(o["name"], json!("box_with_hole"));
    }
    assert!(c.err("step_part", json!({"source": source, "solid": 0, "holes": {"12345": 3.0}})).contains("no hole 12345"));
    assert!(c.err("step_part", json!({"source": source, "solid": 3})).contains("no solid 4"));
}

#[test]
fn step_countersinks_drill_points_fillets_and_faces_change_by_the_right_amount() {
    // modelled in SolidCraft: an L-shaped block 10 mm thick, an outside edge rounded R4, the
    // inside corner R3, a Ø4 hole with a 90° countersink to Ø8, a Ø5 blind hole 6 deep with a 118°
    // drill point (SolidCraft writes circles as B-splines)
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stepfile/tests/fixtures/features_block.step");
    let mut c = Client::new();
    let o = &c.ok("open", json!({"path": path}))[0];
    let source = o["step_source"]["data"].as_str().unwrap().to_string();
    let r = &o["recipe"];
    let holes = r["found"].as_array().unwrap();
    let rounds = r["rounds"].as_array().unwrap();
    let hole = |d: f64| holes.iter().find(|h| h["diameter"] == json!(d)).unwrap();
    let (cs, dp) = (hole(4.0), hole(5.0));
    assert_eq!(cs["ends"][1]["kind"], json!("countersink"));
    assert_eq!(cs["ends"][1]["diameter"], json!(8.0));
    assert_eq!(dp["ends"][0]["kind"], json!("drill point"));
    assert!((dp["ends"][0]["angle"].as_f64().unwrap() - 118.0).abs() < 1e-6, "{}", dp["ends"][0]);
    let round = |radius: f64| rounds.iter().find(|f| f["radius"] == json!(radius)).unwrap();
    let (outside, inside) = (round(4.0), round(3.0));
    assert_eq!((outside["convex"].as_bool(), inside["convex"].as_bool()), (Some(true), Some(false)));
    assert!(outside["resizable"].as_bool().unwrap() && inside["resizable"].as_bool().unwrap());
    let base = volume(&mesh_of(o));
    let id = |v: &Value| v["id"].as_str().unwrap().to_string();
    let edit = |c: &mut Client, what: &str, changes: Value| {
        let mut args = json!({"source": source, "solid": 0, "file": "features_block.step", "fineness": 0.005});
        args[what] = changes.clone();
        let o = c.ok("step_part", args);
        let m = mesh_of(&o);
        let dg = diagnose(&m);
        assert!(dg.valid(), "{what} {changes}: open {} nonmanifold {}/{} flipped {} shells {} open {} inverted {} crossing {} degenerate {} duplicate {}", dg.open_edges, dg.nonmanifold_edges, dg.nonmanifold_vertices, dg.flipped_edges, dg.shells, dg.open_shells, dg.inverted_shells, dg.self_intersections, dg.degenerate, dg.duplicate);
        volume(&m) - base
    };
    let pi = std::f64::consts::PI;
    let near = |got: f64, want: f64| (got - want).abs() <= 0.03 * want.abs() + 0.5;
    // the countersunk hole Ø4 to Ø5: its 8 mm straight part, and a sliver of the countersink
    let got = edit(&mut c, "holes", json!({ (id(cs)): 5.0 }));
    // (the 90° countersink widens 1 mm per mm: the Ø5 cut takes its first 0.5 mm too)
    let sliver = pi * (6.25 * 0.5 - (2.5f64.powi(3) - 2f64.powi(3)) / 3.0);
    assert!(near(got, -(pi / 4.0 * (25.0 - 16.0) * 8.0 + sliver)), "countersunk Ø5: {got}");
    // the drilled hole Ø5 to Ø6 and to Ø3: the straight part and the 118° point together
    let slope = 2.5 / dp["ends"][0]["length"].as_f64().unwrap();
    let drilled = |r: f64| pi * r * r * 6.0 + pi * r * r * (r / slope) / 3.0;
    let got = edit(&mut c, "holes", json!({ (id(dp)): 6.0 }));
    assert!(near(got, -(drilled(3.0) - drilled(2.5))), "drilled Ø6: {got}");
    let got = edit(&mut c, "holes", json!({ (id(dp)): 3.0 }));
    assert!(near(got, drilled(2.5) - drilled(1.5)), "drilled Ø3: {got}");
    // a 90° corner rounded R: (1 - π/4)·R² less than the sharp corner, along its 10 mm
    let corner = |r: f64| (1.0 - pi / 4.0) * r * r * 10.0;
    let got = edit(&mut c, "fillets", json!({ (id(outside)): 6.0 }));
    assert!(near(got, -(corner(6.0) - corner(4.0))), "outside R6: {got}");
    let got = edit(&mut c, "fillets", json!({ (id(outside)): 0.0 }));
    assert!(near(got, corner(4.0)), "outside sharp: {got}");
    let got = edit(&mut c, "fillets", json!({ (id(inside)): 5.0 }));
    assert!(near(got, corner(5.0) - corner(3.0)), "inside R5: {got}");
    let got = edit(&mut c, "fillets", json!({ (id(inside)): 1.0 }));
    assert!(near(got, -(corner(3.0) - corner(1.0))), "inside R1: {got}");
    // the top face, out 2 and in 1.5: its area each way
    let faces = c.ok("step_faces", json!({"source": source, "solid": 0}));
    let top = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap().clone();
    let at = c.ok("step_face_at", json!({"source": source, "solid": 0, "point": [30.0, 5.0, 10.0], "normal": [0.0, 0.0, 1.0]}));
    assert_eq!(at["id"], top["id"]);
    let area = top["area"].as_f64().unwrap();
    // stretched as CAD does: the 90° countersink (Ø4 widening 1 mm per mm, Ø8 at the top) carries
    // on with the face, wider going up, narrower going down
    let cone = |from: f64, to: f64| pi * ((2.0 + to).powi(3) - (2.0 + from).powi(3)) / 3.0; // ∫πr² along it
    let got = edit(&mut c, "faces", json!({ (id(&top)): 2.0 }));
    let want = 2.0 * area - (cone(2.0, 4.0) - pi * 16.0 * 2.0);
    assert!(near(got, want), "top out 2: {got} against {want}");
    let got = edit(&mut c, "faces", json!({ (id(&top)): -1.5 }));
    let want = -(1.5 * (area + pi * 16.0) - cone(0.5, 2.0));
    assert!(near(got, want), "top in 1.5: {got} against {want}");
    // without stretching: the face's own outline swept
    let mut args = json!({"source": source, "solid": 0, "file": "features_block.step", "fineness": 0.005, "stretch": false});
    args["faces"] = json!({ (id(&top)): 2.0 });
    let swept = volume(&mesh_of(&c.ok("step_part", args))) - base;
    assert!(near(swept, 2.0 * area), "swept out 2: {swept} for {area} mm²");
    // moved, it is still found where it now is
    let at = c.ok("step_face_at", json!({"source": source, "solid": 0, "point": [30.0, 5.0, 12.0], "normal": [0.0, 0.0, 1.0], "faces": { (id(&top)): 2.0 }}));
    assert_eq!(at["id"], top["id"]);
    // too big a round, and a face that is not flat, are refused
    let max = outside["max_radius"].as_f64().unwrap();
    assert!(c.err("step_part", json!({"source": source, "solid": 0, "fillets": { (id(outside)): max + 1.0 }})).contains("at most"));
    assert!(c.err("step_face_at", json!({"source": source, "solid": 0, "point": [8.0, 8.0, 5.0], "normal": [1.0, 0.0, 0.0]})).contains("not a flat face"));
}

/// A STEP fixture opened: its recipe, its file for step_part, and its volume.
fn step_fixture(c: &mut Client, name: &str) -> (Value, String, f64) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stepfile/tests/fixtures").join(name);
    let o = c.ok("open", json!({"path": path}))[0].clone();
    let source = o["step_source"]["data"].as_str().unwrap().to_string();
    (o["recipe"].clone(), source, volume(&mesh_of(&o)))
}

/// The volume of a STEP fixture's solid with `changes` made (valid, or the test fails).
fn step_volume(c: &mut Client, source: &str, changes: Value) -> f64 {
    let mut args = json!({"source": source, "solid": 0, "fineness": 0.005});
    for (k, v) in changes.as_object().unwrap() {
        args[k] = v.clone();
    }
    let o = c.ok("step_part", args);
    let m = mesh_of(&o);
    let d = diagnose(&m);
    assert!(d.valid(), "{changes}: open {} crossing {} nonmanifold {}/{} flipped {} shells {}", d.open_edges, d.self_intersections, d.nonmanifold_edges, d.nonmanifold_vertices, d.flipped_edges, d.shells);
    volume(&m)
}

fn near(got: f64, want: f64) -> bool {
    (got - want).abs() <= 0.01 * want.abs() + 0.5
}

#[test]
fn step_rounds_meeting_at_rounded_corners_change_together() {
    // a 30 x 20 x 10 block, its four top edges and four upright edges rounded R3, ball corners
    let mut c = Client::new();
    let (r, source, _) = step_fixture(&mut c, "corners_block.step");
    let rounds = r["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 8, "{rounds:?}");
    assert!(rounds.iter().all(|f| f["members"] == json!(8) && f["corners"] == json!(4) && f["resizable"] == json!(true)), "{rounds:?}");
    let all = |r: f64| Value::Object(rounds.iter().map(|f| (f["id"].as_str().unwrap().to_string(), json!(r))).collect());
    // a rounded box: the sharp block less the edges' corner pieces and the corners' cube-less-ball
    let pi = std::f64::consts::PI;
    let rounded = |r: f64| {
        6000.0 - (1.0 - pi / 4.0) * r * r * (4.0 * (10.0 - r) + 2.0 * (30.0 - 2.0 * r) + 2.0 * (20.0 - 2.0 * r)) - 4.0 * r.powi(3) * (1.0 - pi / 6.0)
    };
    for r in [5.0, 1.0, 0.0] {
        let got = step_volume(&mut c, &source, json!({"fillets": all(r)}));
        assert!(near(got, rounded(r)), "R{r}: {got} against {}", rounded(r));
    }
}

/// A 30 x 20 x 10 box, its upright edges rounded `rv` and its top edges `rt`, mitred where they
/// meet (each round runs on through the corner): the corners integrated on a fine grid.
fn mitred_box(rv: f64, rt: f64) -> f64 {
    let piece = |r: f64| (1.0 - std::f64::consts::PI / 4.0) * r * r;
    let b = rv.max(rt);
    // edges outside the top corners' blocks, straight
    let mut removed = 4.0 * piece(rv) * (10.0 - b) + 2.0 * piece(rt) * (30.0 - 2.0 * b) + 2.0 * piece(rt) * (20.0 - 2.0 * b);
    // a top corner's block: depths into the material from the top (t) and the two sides (x, y)
    let out = |r: f64, a: f64, b: f64| a < r && b < r && (r - a).powi(2) + (r - b).powi(2) > r * r;
    let n = 240;
    let h = b / n as f64;
    let mut cut = 0usize;
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let (x, y, t) = ((i as f64 + 0.5) * h, (j as f64 + 0.5) * h, (k as f64 + 0.5) * h);
                if out(rv, x, y) || out(rt, t, x) || out(rt, t, y) {
                    cut += 1;
                }
            }
        }
    }
    removed += 4.0 * cut as f64 * h * h * h;
    6000.0 - removed
}

#[test]
fn step_corners_of_rounds_of_different_radii() {
    // a 30 x 20 x 10 block: its upright edges rounded R4, its top edges R2, blended at the corners
    let mut c = Client::new();
    let (r, source, _) = step_fixture(&mut c, "mixed_corners.step");
    let rounds = r["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 8);
    assert!(rounds.iter().all(|f| f["resizable"] == json!(true) && f["members"] == json!(8)), "{rounds:?}");
    let ids = |radius: f64| rounds.iter().filter(|f| f["radius"] == json!(radius)).map(|f| f["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let set = |pairs: &[(f64, f64)]| Value::Object(pairs.iter().flat_map(|&(from, to)| ids(from).into_iter().map(move |id| (id, json!(to)))).collect());
    let pi = std::f64::consts::PI;
    // all one radius: ball corners, a rounded box
    let rounded = |r: f64| 6000.0 - (1.0 - pi / 4.0) * r * r * (4.0 * (10.0 - r) + 2.0 * (30.0 - 2.0 * r) + 2.0 * (20.0 - 2.0 * r)) - 4.0 * r.powi(3) * (1.0 - pi / 6.0);
    let got = step_volume(&mut c, &source, json!({"fillets": set(&[(4.0, 2.0)])}));
    assert!(near(got, rounded(2.0)), "all R2: {got} against {}", rounded(2.0));
    // still different: the corners mitred
    let got = step_volume(&mut c, &source, json!({"fillets": set(&[(4.0, 3.0)])}));
    assert!(near(got, mitred_box(3.0, 2.0)), "R3 upright, R2 top: {got} against {}", mitred_box(3.0, 2.0));
}

#[test]
fn step_rounds_taper_from_one_radius_to_another() {
    // the variable round (R2 at the bottom to R5 at the top) made R1 to R4
    let mut c = Client::new();
    let (r, source, _) = step_fixture(&mut c, "variable_round.step");
    let id = r["rounds"][0]["id"].as_str().unwrap().to_string();
    let got = step_volume(&mut c, &source, json!({"fillets": { (id): [1.0, 4.0] }}));
    // the corner piece's area (1 - π/4)r², r straight from 1 to 4 along 10 mm
    let want = 6000.0 - (1.0 - std::f64::consts::PI / 4.0) * 10.0 * (1.0 + 4.0 + 16.0) / 3.0;
    assert!(near(got, want), "R1 to R4: {got} against {want}");
}

#[test]
fn step_curved_rounds_change_round_their_axis() {
    // a 40 x 40 x 5 plate, a Ø20 boss 10 high with a Ø6 hole through: its foot rounded R2 (inside),
    // its top edge R1.5 and the hole's edge R0.5 (outside)
    let mut c = Client::new();
    let (r, source, base) = step_fixture(&mut c, "curved_rounds.step");
    let rounds = r["rounds"].as_array().unwrap();
    let by = |radius: f64| rounds.iter().find(|f| f["radius"] == json!(radius)).unwrap()["id"].as_str().unwrap().to_string();
    assert!(rounds.iter().all(|f| f["kind"] == json!("ring") && f["resizable"] == json!(true)), "{rounds:?}");
    // Pappus: a 90° corner piece of radius R (area (1 - π/4)R², its centroid 0.2234R from the
    // corner along each face) turned round the axis
    let pi = std::f64::consts::PI;
    let k = (10.0 - 3.0 * pi) / (3.0 * (4.0 - pi));
    let ring = |rho: f64, r: f64, outward: bool| 2.0 * pi * (if outward { rho + k * r } else { rho - k * r }) * (1.0 - pi / 4.0) * r * r;
    let got = step_volume(&mut c, &source, json!({"fillets": { (by(2.0)): 3.0 }}));
    assert!(near(got - base, ring(10.0, 3.0, true) - ring(10.0, 2.0, true)), "foot R3: {}", got - base);
    let got = step_volume(&mut c, &source, json!({"fillets": { (by(1.5)): 3.0 }}));
    assert!(near(got - base, -(ring(10.0, 3.0, false) - ring(10.0, 1.5, false))), "top R3: {}", got - base);
    let got = step_volume(&mut c, &source, json!({"fillets": { (by(0.5)): 1.0 }}));
    assert!(near(got - base, -(ring(3.0, 1.0, true) - ring(3.0, 0.5, true))), "hole edge R1: {}", got - base);
}

#[test]
fn step_variable_rounds_become_one_radius_or_sharp() {
    // a 30 x 20 x 10 block, one upright edge rounded from R2 at the bottom to R5 at the top
    let mut c = Client::new();
    let (r, source, _) = step_fixture(&mut c, "variable_round.step");
    let f = &r["rounds"][0];
    assert_eq!((f["kind"].as_str(), f["variable"].clone()), (Some("variable"), json!([2.0, 5.0])));
    let id = f["id"].as_str().unwrap().to_string();
    let pi = std::f64::consts::PI;
    let got = step_volume(&mut c, &source, json!({"fillets": { (id.clone()): 3.0 }}));
    assert!(near(got, 6000.0 - (1.0 - pi / 4.0) * 9.0 * 10.0), "R3: {got}");
    let got = step_volume(&mut c, &source, json!({"fillets": { (id): 0.0 }}));
    assert!(near(got, 6000.0), "sharp: {got}");
}

#[test]
fn step_faces_stretch_their_neighbours() {
    // a 30 x 20 x 10 block: its front top edge chamfered 3 at 45°, its back top edge rounded R2,
    // a Ø5 hole down through the top
    let mut c = Client::new();
    let (_, source, base) = step_fixture(&mut c, "stretch_block.step");
    let faces = c.ok("step_faces", json!({"source": source, "solid": 0}));
    let top = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["id"].as_str().unwrap().to_string();
    let hole = |h: f64| std::f64::consts::PI * 2.5 * 2.5 * h;
    // up 2: the chamfer runs on up (the top 2 mm narrower at the front), the round rides up, the
    // back and sides and the hole reach up: 32 mm² of section along 30 mm, less the hole
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): 2.0 }}));
    assert!(near(got - base, 32.0 * 30.0 - hole(2.0)), "up 2: {}", got - base);
    // down 1: 17.5 mm² of section
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): -1.0 }}));
    assert!(near(got - base, -(17.5 * 30.0 - hole(1.0))), "down 1: {}", got - base);
    // without stretching: the top's own outline swept up (15 mm wide)
    let got = step_volume(&mut c, &source, json!({"faces": { (top): 2.0 }, "stretch": false}));
    assert!(near(got - base, 15.0 * 30.0 * 2.0 - hole(2.0)), "swept up 2: {}", got - base);
}

#[test]
fn step_faces_stretch_into_holes() {
    // a 30 x 20 x 10 block, its front top edge chamfered 3 (the plane y = z - 7), a Ø6 hole down
    // through it at (10, 4) that cuts into the chamfer; the file gives the hole's walls as freeform
    // surfaces, so they are known as walls by their shape
    let mut c = Client::new();
    let (_, source, base) = step_fixture(&mut c, "chamfer_hole.step");
    let faces = c.ok("step_faces", json!({"source": source, "solid": 0}));
    let top = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["id"].as_str().unwrap().to_string();
    // the part of the hole (r 3 round y = 4) behind the chamfer at height z: a circle's segment
    let segment = |z: f64| {
        let h: f64 = (z - 7.0 - 4.0).clamp(-3.0, 3.0);
        9.0 * (h / 3.0).acos() - h * (9.0 - h * h).sqrt()
    };
    let through = |a: f64, b: f64| (0..2000).map(|k| segment(a + (b - a) * (k as f64 + 0.5) / 2000.0)).sum::<f64>() * (b - a) / 2000.0;
    // up 2: its front edge slides up the chamfer, across where the hole cuts into it, and the hole
    // carries on up through what the top gains
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): 2.0 }}));
    assert!(near(got - base, 32.0 * 30.0 - through(10.0, 12.0)), "up 2: {}", got - base);
    // down 1: the hole was air already
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): -1.0 }}));
    assert!(near(got - base, -(17.5 * 30.0 - through(9.0, 10.0))), "down 1: {}", got - base);
    // stretch_block (Ø5 hole at the middle of its top, chamfer 3 at the front) up 5: the front edge
    // reaches the hole
    let (_, source, base) = step_fixture(&mut c, "stretch_block.step");
    let faces = c.ok("step_faces", json!({"source": source, "solid": 0}));
    let top = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["id"].as_str().unwrap().to_string();
    let got = step_volume(&mut c, &source, json!({"faces": { (top): 5.0 }}));
    assert!(near(got - base, 2076.9), "stretch_block up 5: {}", got - base);
}

#[test]
fn step_faces_stretch_where_a_slanted_face_meets_a_curved_one() {
    // a Ø30 x 10 disc, cut off on one side by the plane through (y 5, z 10) and (y 20, z 0): the
    // top's corners are where that plane, the cylinder and the top meet
    let mut c = Client::new();
    let (_, source, base) = step_fixture(&mut c, "slant_disc.step");
    // the disc at height z, less what lies beyond the cut (y > 20 - 1.5 z): a circle's segment
    let section = |z: f64| {
        let h: f64 = (20.0 - 1.5 * z).clamp(-15.0, 15.0);
        std::f64::consts::PI * 225.0 - (225.0 * (h / 15.0).acos() - h * (225.0 - h * h).sqrt())
    };
    let between = |a: f64, b: f64| (0..4000).map(|k| section(a + (b - a) * (k as f64 + 0.5) / 4000.0)).sum::<f64>() * (b - a) / 4000.0;
    assert!(near(base, between(0.0, 10.0)), "as made: {base}");
    let faces = c.ok("step_faces", json!({"source": source, "solid": 0}));
    let top = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["id"].as_str().unwrap().to_string();
    // up 2 and down 2: the cylinder carries on, the cut runs on, its corners stay on both
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): 2.0 }}));
    assert!(near(got - base, between(10.0, 12.0)), "up 2: {}", got - base);
    let got = step_volume(&mut c, &source, json!({"faces": { (top.clone()): -2.0 }}));
    assert!(near(got - base, -between(8.0, 10.0)), "down 2: {}", got - base);
    // up 5: the corners run past y = 0, where the cylinder's two halves meet
    let got = step_volume(&mut c, &source, json!({"faces": { (top): 5.0 }}));
    assert!(near(got - base, between(10.0, 15.0)), "up 5: {}", got - base);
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
    cut(m, p, n, false, &sidecar::boolean::RepairOpts::default(), &|_| {}).unwrap_or_else(|(e, _)| panic!("{e}")).map(|(a, b, log)| (a, b, log.repaired))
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

/// Slow: every kind of round at many sizes, at the default fineness; each must come out a valid
/// solid. `cargo test --release -p sidecar --test editor_commands step_round_sizes -- --ignored`
#[test]
#[ignore]
fn step_round_sizes() {
    let mut c = Client::new();
    let sizes = vec![0.3, 0.75, 1.25, 2.25, 3.0, 4.5, 5.0, 5.5, 7.0, 9.0];
    for (file, pick) in [("corners_block.step", 0.0), ("mixed_corners.step", 4.0), ("features_block.step", 4.0), ("features_block.step", 3.0), ("curved_rounds.step", 1.5), ("curved_rounds.step", 2.0), ("curved_rounds.step", 0.5)] {
        let (r, source, _) = step_fixture(&mut c, file);
        let rounds = r["rounds"].as_array().unwrap().clone();
        for &v in &sizes {
            // all of them (pick 0), else the rounds of radius `pick`, to v
            let map: serde_json::Map<String, Value> = rounds.iter().filter(|f| pick == 0.0 || f["radius"] == json!(pick)).filter(|f| f["max_radius"].as_f64().is_some_and(|m| v <= m)).map(|f| (f["id"].as_str().unwrap().to_string(), json!(v))).collect();
            if map.is_empty() { continue; }
            let file = format!("{file} (R{pick} rounds)");
            let res = c.call("step_part", json!({"source": source, "solid": 0, "fillets": map}));
            match res {
                Ok(o) => {
                    let d = diagnose(&mesh_of(&o));
                    assert!(d.valid(), "{file} R{v}: crossing {} open {}", d.self_intersections, d.open_edges);
                }
                Err(e) => panic!("{file} R{v}: {e}"),
            }
        }
    }
}


/// Distance from `p` inside convex `m` to its nearest face plane.
fn depth_inside(m: &Mesh, p: [f64; 3]) -> f64 {
    m.f.iter().map(|t| {
        let [a, b, c] = t.map(|i| m.v[i as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        -((p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1] + (p[2] - a[2]) * n[2]) / l
    }).fold(f64::INFINITY, f64::min)
}

#[test]
fn shell_keeps_its_standoff_and_thickness() {
    // two cubes apart: the shell wraps both, hollow, with the clearances asked for
    let mut pts = Vec::new();
    for o in [0.0, 30.0] {
        for i in 0..8 {
            pts.push([o + 10.0 * (i & 1) as f64, 10.0 * ((i >> 1) & 1) as f64, 10.0 * ((i >> 2) & 1) as f64]);
        }
    }
    for (thick, stand) in [(2.0, 1.5), (1.2, 0.0), (0.8, 5.0)] {
        let shell = sidecar::commands::hollow_hull(&pts, thick, stand, sidecar::commands::Bottom::Rounded, "Shell").unwrap();
        assert!(check::diagnose(&shell.v, &shell.f, None).valid(), "shell {thick}/{stand} is not a clean solid");
        // every cube corner sits at least `stand` inside the inside wall: the inside wall is the
        // hull grown by `stand`, so check it on its own
        let inner = sidecar::commands::grown(&pts, stand).unwrap();
        for p in &pts {
            assert!(depth_inside(&inner, *p) >= stand - 1e-9, "a corner is {} from the inside wall, want {stand}", depth_inside(&inner, *p));
        }
        let outer = sidecar::commands::grown(&pts, sidecar::commands::reach(stand) + thick).unwrap();
        for p in &inner.v {
            assert!(depth_inside(&outer, *p) >= thick - 1e-9, "the wall is {} thick, want {thick}", depth_inside(&outer, *p));
        }
        // and the shell is the space between them
        let vol = |m: &Mesh| m.f.iter().map(|t| {
            let [a, b, c] = t.map(|i| m.v[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        }).sum::<f64>();
        let want = vol(&outer) - vol(&inner);
        assert!((vol(&shell) - want).abs() < 1e-6 * want.max(1.0), "shell volume {} vs {want}", vol(&shell));
        eprintln!("shell {thick}/{stand}: {} triangles, {:.1} mm3", shell.f.len(), vol(&shell));
    }
}

#[test]
fn shell_bottoms_are_flat_or_open() {
    use sidecar::commands::{hollow_hull, Bottom};
    let pts: Vec<[f64; 3]> = (0..8).map(|i| [20.0 * (i & 1) as f64, 10.0 * ((i >> 1) & 1) as f64, 5.0 + 8.0 * ((i >> 2) & 1) as f64]).collect();
    let low = |m: &Mesh| m.v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let (thick, stand) = (1.5, 2.0);
    let round = hollow_hull(&pts, thick, stand, Bottom::Rounded, "s").unwrap();
    let flat = hollow_hull(&pts, thick, stand, Bottom::Flat, "s").unwrap();
    let open = hollow_hull(&pts, thick, stand, Bottom::Open, "s").unwrap();
    for (what, m) in [("rounded", &round), ("flat", &flat), ("open", &open)] {
        assert!(check::diagnose(&m.v, &m.f, None).valid(), "{what} shell is not a clean solid");
    }
    // flat: a floor underneath, its underside level and at least the thickness below the inside wall
    let under = sidecar::commands::reach(stand) + thick;
    assert!((low(&flat) - (5.0 - under)).abs() < 1e-6, "flat bottom at {}", low(&flat));
    assert!(low(&round) < low(&flat), "the rounded shell should reach lower than the flat cut");
    let inner_low = sidecar::commands::grown(&pts, stand).unwrap();
    assert!(low(&inner_low) - low(&flat) >= thick - 1e-9, "the floor is {} thick", low(&inner_low) - low(&flat));
    // open: cut level with the objects' underside, one piece, its inside open to the plate
    assert!((low(&open) - 5.0).abs() < 1e-6, "open bottom at {}", low(&open));
    let shells = |m: &Mesh| check::diagnose(&m.v, &m.f, None).shells;
    assert_eq!(shells(&open), 1, "an open shell is one surface, not an inside and an outside");
    assert_eq!(shells(&flat), 2);
}

fn block(lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let pts: Vec<[f64; 3]> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
    let s = forms::shapes::convex_hull(&pts, "block").unwrap();
    Mesh::new(s.v, s.f, "block")
}

#[test]
fn edge_partners_find_the_stretch_two_walls_share() {
    use sidecar::hinge::shared_run;
    // wall A along X, wall B along Y standing against A's inside face, 10 mm shorter
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0]);
    // A's inside corner edge, 50 mm tall: B lies along the bottom 40 mm of it
    let (t0, t1, gap) = shared_run(&b, [0.0, 3.0, 0.0], [0.0, 3.0, 50.0], 0.05).unwrap();
    assert!(t0.abs() < 1e-9 && (t1 - 0.8).abs() < 1e-6 && gap < 1e-9, "shared {t0}..{t1} gap {gap}");
    // A's outside corner edge is A's thickness (3 mm) from B: found within a wall's reach only
    assert!(shared_run(&b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], 0.05).is_none());
    let (t0, t1, gap) = shared_run(&b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], 10.0).unwrap();
    assert!(t0.abs() < 1e-9 && (t1 - 0.8).abs() < 1e-6 && (gap - 3.0).abs() < 1e-9, "outside corner {t0}..{t1} gap {gap}");
    // a hair off (0.03 mm) still counts, 0.2 mm off doesn't
    assert!(shared_run(&b, [-0.03, 3.0, 0.0], [-0.03, 3.0, 50.0], 0.05).is_some());
    assert!(shared_run(&b, [-0.2, 3.0, 0.0], [-0.2, 3.0, 50.0], 0.05).is_none());
}

#[test]
fn regular_polygons_have_equal_sides_and_sit_square() {
    let mut c = Client::new();
    for (sides, name) in [(5, "Pentagon"), (6, "Hexagon"), (9, "9-sided prism")] {
        let r = shape(&mut c, "polygon", json!({"sides": sides, "side": 12.0, "height": 4.0}));
        assert_eq!(r["name"], name);
        assert_eq!(r["recipe"]["shape"], "polygon");
        assert_eq!(r["recipe"]["sides"], sides as f64);
        let m = mesh_of(&r);
        assert!(volume(&m) > 0.0);
        // the bottom ring: every side 12 mm, one lying along X at the front
        let mut ring: Vec<[f64; 3]> = m.v.iter().copied().filter(|p| p[2] < -1.9 && (p[0].abs() > 1e-9 || p[1].abs() > 1e-9)).collect();
        assert_eq!(ring.len(), sides);
        ring.sort_by(|a, b| a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0])));
        for i in 0..sides {
            let (p, q) = (ring[i], ring[(i + 1) % sides]);
            assert!(((p[0] - q[0]).hypot(p[1] - q[1]) - 12.0).abs() < 1e-9, "{name}: side {i}");
        }
        let low = ring.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        assert_eq!(ring.iter().filter(|p| (p[1] - low).abs() < 1e-9).count(), 2, "{name}: a flat side at the front");
    }
    assert!(c.err("shape", json!({"kind": "polygon", "params": {"sides": 2}})).contains("whole number of sides"));
}
