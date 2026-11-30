//! The makers: layered solids, every maker's parts valid, the sizes that matter, parts from
//! pictures, shapes, elevation tiles and circuit boards, and openGrid parts that fit each other.
mod common;
use common::*;
use forms::{Ring, Shape};
use serde_json::{json, Value};
use sidecar::store::Mesh;
use std::f64::consts::PI;
use std::path::Path;

fn circle(r: f64, cx: f64, cy: f64) -> Ring {
    (0..64).map(|i| 2.0 * PI * i as f64 / 64.0).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
}

fn rrect(w: f64, h: f64, r: f64, cx: f64, cy: f64) -> Ring {
    let mut pts = Vec::new();
    for (k, (sx, sy)) in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().enumerate() {
        for i in 0..9 {
            let a = -PI / 2.0 + k as f64 * PI / 2.0 + PI / 2.0 * i as f64 / 8.0;
            pts.push([cx + sx * (w / 2.0 - r) + r * a.cos(), cy + sy * (h / 2.0 - r) + r * a.sin()]);
        }
    }
    pts
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Ring {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn rev(mut r: Ring) -> Ring {
    r.reverse();
    r
}

fn shp(outer: Ring, holes: Vec<Ring>) -> Shape {
    Shape::new(outer, holes.into_iter().map(rev).collect())
}

fn as_mesh(s: forms::Solid) -> Mesh {
    Mesh::new(s.v, s.f, s.name)
}

/// The parts a maker makes, as the editor asks for them.
fn build(c: &mut Client, maker: &str, params: Value) -> Result<Vec<Mesh>, String> {
    c.call("make", json!({"maker": maker, "params": params})).map(|r| r.as_array().unwrap().iter().map(mesh_of).collect())
}

fn build_with(c: &mut Client, maker: &str, params: Value, shapes: &[Shape]) -> Vec<Mesh> {
    let s: Vec<Value> = shapes.iter().map(|s| json!([s.outer, s.holes])).collect();
    let r = c.ok("make", json!({"maker": maker, "params": params, "shapes": s}));
    r.as_array().unwrap().iter().map(mesh_of).collect()
}

fn one(c: &mut Client, maker: &str, params: Value) -> Mesh {
    let mut parts = build(c, maker, params.clone()).unwrap_or_else(|e| panic!("{maker} {params}: {e}"));
    assert_eq!(parts.len(), 1, "{maker}");
    parts.remove(0)
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// --- layered solids ------------------------------------------------------------------------------

#[test]
fn stack_is_exact() {
    let sq = || vec![shp(rect(0., 0., 10., 10.), vec![])];
    let cases: Vec<(&str, Vec<forms::layers::Layer>, f64)> = vec![
        ("continuing wall", vec![(0., 5., sq()), (5., 10., sq())], 1000.0),
        ("partly overlapping", vec![(0., 5., sq()), (5., 10., vec![shp(rect(5., 0., 20., 10.), vec![])])], 1250.0),
        ("standing inside", vec![(0., 5., sq()), (5., 10., vec![shp(rect(3., 3., 7., 12.), vec![])])], 680.0),
        ("apart", vec![(0., 5., sq()), (8., 10., sq())], 700.0),
        ("overlapping layers", vec![(0., 10., sq()), (2., 4., vec![shp(rect(5., 5., 15., 15.), vec![])])], 1150.0),
        (
            "posts in a cavity",
            vec![
                (0., 2., vec![shp(rect(-10., -10., 10., 10.), vec![])]),
                (2., 12., vec![shp(rect(-10., -10., 10., 10.), vec![rect(-8., -8., 8., 8.)])]),
                (2., 6., vec![shp(rect(-5., -5., -3., -3.), vec![]), shp(rect(3., 3., 5., 5.), vec![])]),
            ],
            800.0 + (400.0 - 256.0) * 10.0 + 2.0 * 4.0 * 4.0,
        ),
    ];
    for (name, layers, vol) in cases {
        let m = as_mesh(forms::layers::stack(&layers, "").unwrap());
        assert!(diagnose(&m).valid(), "{name}: {:?}", diagnose(&m));
        assert_approx!(volume(&m), vol, 1e-9);
    }
}

#[test]
fn stack_text_on_a_disc() {
    let Ok(font) = fonts::find_font("Arial", "Bold") else { return }; // Arial not installed
    let letters = fonts::text_shapes("Hello lil", &font, 6.0, 0.0, 1.3, "center").unwrap();
    let m = as_mesh(forms::layers::stack(&[(0., 2., vec![shp(circle(25., 0., 0.), vec![])]), (2., 3., letters)], "").unwrap());
    assert!(diagnose(&m).valid());
}

#[test]
fn heightfield_cut_to_outlines() {
    let n = 121;
    let z: Vec<f64> = (0..n * n).map(|k| 4.0 + ((k % n) as f64 / 9.0).sin() * ((k / n) as f64 / 11.0).cos()).collect();
    let h = forms::heightfield::Heights::new(z, n, n, 0.5).unwrap();
    let outlines: Vec<Option<Vec<Shape>>> = vec![
        None,
        Some(vec![shp(circle(25., 30., 30.), vec![])]),
        Some(vec![shp(circle(25., 30., 30.), vec![circle(8., 30., 30.)])]),
        Some(vec![shp(rrect(40., 20., 4., 31.3, 29.9), vec![])]),
    ];
    for sh in outlines {
        let m = as_mesh(forms::heightfield::heightfield_solid(&h, sh.as_deref(), "").unwrap());
        assert!(diagnose(&m).valid(), "{:?}", diagnose(&m));
        assert_eq!(bounds(&m).0[2], 0.0);
    }
}

// --- the makers ----------------------------------------------------------------------------------

#[test]
fn makers_make_valid_solids() {
    let mut c = Client::new();
    let mut cases: Vec<(&str, Value)> = ["box", "gridfinity_bin", "gridfinity_plate", "bracket", "medallion", "vase", "pulley", "gopro_cam", "gopro_base"].iter().map(|m| (*m, json!({}))).collect();
    cases.extend([
        ("box", json!({"lid": "screw", "standoffs": true})),
        ("box", json!({"lid": "none", "radius": 0})),
        ("gridfinity_bin", json!({"nx": 2, "ny": 3, "magnets": true})),
        ("gridfinity_bin", json!({"nx": 3, "solid": true})),
        ("gridfinity_bin", json!({"units": 1, "lip": false})),
        ("bracket", json!({"kind": "tee"})),
        ("bracket", json!({"kind": "straight", "counterbore": 1.5})),
        ("bracket", json!({"kind": "corner", "rows": 2})),
        ("bracket", json!({"kind": "angle", "rows": 2, "a": 2, "b": 2})),
        ("medallion", json!({"separate": true, "rim": 0, "hole": 0})),
        ("vase", json!({"texture": "twist", "vase_mode": true, "height": 60})),
        ("vase", json!({"texture": "stone", "height": 60})),
        ("pulley", json!({"kind": "vgroove"})),
        ("pulley", json!({"kind": "vgroove", "bearing": "none"})),
        ("pulley", json!({"kind": "wheel", "diameter": 60})),
        ("gopro_base", json!({"nut": false})),
        ("gopro_base", json!({"strong": true})),
        ("mod_lora32", json!({"model": "v3", "cutouts": true})),
        ("mod_lora32", json!({"model": "v4", "cutouts": true, "pins": "up"})),
        ("mod_stick", json!({"cutouts": true})),
        ("mod_xiao_s3", json!({"model": "sense", "cutouts": true, "pins": "down"})),
        ("mod_pi_b", json!({"model": "pi4", "cutouts": true, "standoffs": true})),
        ("mod_pi_b", json!({"model": "pi3", "cutouts": true, "standoffs": true})),
        ("mod_pi_zero", json!({"model": "zero2w", "cutouts": true, "standoffs": true})),
        ("mod_pi_zero", json!({"model": "zero", "pins": "none"})),
        ("mod_respeaker2", json!({"cutouts": true, "standoffs": true})),
        ("mod_c3_supermini", json!({"cutouts": true})),
        ("mod_tdisplay", json!({"cutouts": true})),
        ("gopro_cam", json!({"height": 15, "length": 0, "plate_width": 0})),
        ("mod_servo_micro", json!({"cutouts": true})),
        ("mod_servo_std", json!({"cutouts": true})),
        ("mod_servo_micro", json!({"horn": "single", "bore": "round", "lay_flat": true})),
        ("mod_servo_micro", json!({"horn": "cross"})),
        ("mod_servo_std", json!({"horn": "disc", "pilot": 0})),
        ("mod_servo_std", json!({"horn": "cross", "arm_hole": 0, "servo": false})),
        ("ext_2020", json!({})),
        ("ext_2020", json!({"profile": "vslot", "bore": 0, "axis": "x", "length": 1000})),
        ("ext_2040", json!({})),
        ("ext_2040", json!({"profile": "vslot", "axis": "x"})),
        ("ext_4040", json!({})),
        ("ext_4040", json!({"profile": "vslot", "bore": 0})),
        ("tnut", json!({})),
        ("tnut", json!({"kind": "hammer"})),
        ("tnut", json!({"kind": "hammer", "thread": "m3"})),
        ("tnut", json!({"thread": "m4", "length": 20})),
    ]);
    for (maker, params) in cases {
        let parts = build(&mut c, maker, params.clone()).unwrap_or_else(|e| panic!("{maker} {params}: {e}"));
        assert!(!parts.is_empty());
        for m in parts {
            assert!(diagnose(&m).valid(), "{maker} {params} {}: {:?}", m.name, diagnose(&m));
            assert!(volume(&m) > 0.0);
        }
    }
}

fn write_png(path: &Path, w: u32, h: u32, color: png::ColorType, px: &[u8]) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(color);
    enc.write_header().unwrap().write_image_data(px).unwrap();
}

#[test]
fn cookie_cutter_from_a_picture_and_from_a_shape() {
    let dir = tmpdir("cookie");
    let p = dir.join("shape.png");
    let mut px = vec![255u8; 60 * 80];
    for y in 10..50 {
        for x in 10..70 {
            px[y * 80 + x] = 0;
        }
    }
    write_png(&p, 80, 60, png::ColorType::Grayscale, &px);
    let mut c = Client::new();
    let m = one(&mut c, "cookie", json!({"image": p, "size": 60}));
    assert!(diagnose(&m).valid());
    let s = size(&m);
    assert!(near(s[0], 60.0 + 2.0 * (1.2 + 4.0), 0.3) && near(s[2], 15.0, 1e-9), "{s:?}"); // size + blade + lip each side
    let m2 = build_with(&mut c, "cookie", json!({"lip": 0}), &[shp(rrect(30., 20., 3., 0., 0.), vec![])]);
    assert!(m2.len() == 1 && diagnose(&m2[0]).valid());
    assert!(build(&mut c, "cookie", json!({})).is_err());
}

#[test]
fn gridfinity_dimensions() {
    let mut c = Client::new();
    let b = one(&mut c, "gridfinity_bin", json!({"nx": 2, "ny": 1, "units": 3}));
    let s = size(&b);
    assert!(near(s[0], 2.0 * 42.0 - 0.5, 1e-9) && near(s[1], 41.5, 1e-9));
    assert!(near(s[2], 3.0 * 7.0 + 4.4, 1e-9)); // the stacking lip
    let foot: Vec<f64> = b.v.iter().filter(|p| p[2].abs() < 1e-9).map(|p| p[1]).collect();
    let span = foot.iter().copied().fold(f64::NEG_INFINITY, f64::max) - foot.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(near(span, 41.5 - 2.0 * 2.95, 1e-9)); // the foot's bottom
    let p = one(&mut c, "gridfinity_plate", json!({"nx": 3, "ny": 2}));
    let s = size(&p);
    assert!(near(s[0], 126.0, 1e-9) && near(s[1], 84.0, 1e-9) && near(s[2], 4.45, 1e-9));
}

#[test]
fn box_inside_matches_the_settings() {
    let mut c = Client::new();
    let parts = build(&mut c, "box", json!({"width": 50, "depth": 40, "height": 20, "wall": 2, "floor": 2, "radius": 0})).unwrap();
    let (bx, lid) = (&parts[0], &parts[1]);
    let s = size(bx);
    assert!(near(s[0], 54.0, 1e-9) && near(s[1], 44.0, 1e-9) && near(s[2], 22.0, 1e-9));
    assert_approx!(volume(bx), 54.0 * 44.0 * 22.0 - 50.0 * 40.0 * 20.0, 1e-6);
    assert!(bounds(lid).0[0] > bounds(bx).1[0]); // beside it, not overlapping
}

#[test]
fn gt2_pulley_size() {
    let m = one(&mut Client::new(), "pulley", json!({"kind": "gt2", "teeth": 20, "flanges": false, "hub": 0, "bore": 5}));
    let r = m.v.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    assert!(near(r, (20.0 * 2.0 / PI - 0.508) / 2.0, 0.01));
}

#[test]
fn schema_describes_every_maker() {
    let mut c = Client::new();
    let list = c.ok("makers", json!({}));
    let list = list.as_array().unwrap();
    assert!(list.len() >= 15);
    for m in list {
        let params = m["params"].as_array().unwrap();
        assert!(!params.is_empty() && params.iter().all(|p| p.get("key").is_some() && p.get("label").is_some()), "{}", m["id"]);
    }
    assert!(build(&mut c, "box", json!({"wall": -1})).is_err());
}

#[test]
fn puzzle_and_terrain_from_a_picture() {
    let dir = tmpdir("heightmap");
    let p = dir.join("hm.png");
    let px: Vec<u8> = (0..100 * 150).map(|k| (127.0 + 120.0 * ((k % 150) as f64 / 15.0).sin()) as u8).collect();
    write_png(&p, 150, 100, png::ColorType::Grayscale, &px);
    let mut c = Client::new();
    let parts = build(&mut c, "puzzle", json!({"source": "picture", "image": p, "cols": 2, "rows": 2, "width": 60, "depth": 40, "detail": 1.0})).unwrap();
    assert_eq!(parts.len(), 4);
    assert!(parts.iter().all(|m| diagnose(m).valid()));
    let t = one(&mut c, "terrain", json!({"source": "picture", "image": p, "shape": "circle", "width": 50, "detail": 1.0}));
    assert!(diagnose(&t).valid());
}

#[test]
fn terrain_from_elevation_tiles() {
    // tiles come from the cache when they are there (here: made up, a slope eastwards)
    let dir = tmpdir("tiles");
    unsafe { std::env::set_var("THREEDTOOLS_TILE_CACHE", &dir) }; // only this test reads it
    let mut px = Vec::with_capacity(256 * 256 * 3);
    for _ in 0..256 {
        for i in 0..256 {
            let metres = 100.0 + i as f64 + 32768.0;
            px.extend([(metres / 256.0).floor() as u8, (metres % 256.0) as u8, 0]);
        }
    }
    let z = 13; // 0.5 km across at this detail needs zoom 13
    let n = 1i64 << z;
    let (lat, lon) = (46.85f64.to_radians(), -121.76f64);
    let x = ((lon + 180.0) / 360.0 * n as f64) as i64;
    let y = ((1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / PI) / 2.0 * n as f64) as i64;
    for dx in -1..=1 {
        for dy in -1..=1 {
            let d = dir.join(z.to_string()).join(((x + dx).rem_euclid(n)).to_string());
            std::fs::create_dir_all(&d).unwrap();
            write_png(&d.join(format!("{}.png", y + dy)), 256, 256, png::ColorType::Rgb, &px);
        }
    }
    let mut c = Client::new();
    let t = one(&mut c, "terrain", json!({"place": "46.85, -121.76", "area": 0.5, "width": 60, "detail": 1.0, "exaggeration": 1}));
    assert!(diagnose(&t).valid());
    assert!(build(&mut c, "terrain", json!({"place": "somewhere"})).is_err());
}

const GERBER: &str = "G04 test board*
%FSLAX46Y46*%
%MOMM*%
%ADD10C,0.100000*%
D10*
G75*
X3000000Y0D02*
G01*
X57000000Y0D01*
G03*
X60000000Y3000000I0J3000000D01*
G01*
X60000000Y37000000D01*
G03*
X57000000Y40000000I-3000000J0D01*
G01*
X3000000Y40000000D01*
G03*
X0Y37000000I0J-3000000D01*
G01*
X0Y3000000D01*
G03*
X3000000Y0I3000000J0D01*
M02*
";

const DRILL: &str = "M48
; DRILL file
;FORMAT={-:-/ absolute / metric / decimal}
METRIC,TZ
T1C0.800
T2C3.200
%
G90
G05
T1
X10.0Y10.0
X12.54Y10.0
T2
X3.5Y3.5
X56.5Y3.5
X3.5Y36.5
X56.5Y36.5
M30
";

#[test]
fn gerber_outline_and_drill_holes() {
    // A board read from a zip of Gerbers: 60 x 40 with four 3.2 mm mounting holes, so a box
    // 2 + 4 mm bigger with standoffs.
    let dir = tmpdir("pcb");
    let path = dir.join("board.zip");
    {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in [
            ("board-Edge_Cuts.gm1", GERBER),
            ("board-F_Cu.gtl", "%FSLAX46Y46*%\n%MOMM*%\nX0Y0D02*\nX1000000Y0D01*\nM02*\n"),
            ("board-PTH.drl", DRILL),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    let parts = build(&mut Client::new(), "pcb_box", json!({"file": path, "gap": 1, "wall": 2})).unwrap();
    let (bx, lid) = (&parts[0], &parts[1]);
    assert!(diagnose(bx).valid() && diagnose(lid).valid());
    let s = size(bx);
    assert!(near(s[0], 66.0, 1e-6) && near(s[1], 46.0, 1e-6), "{s:?}");
}

#[test]
fn tool_holder_pocket() {
    let mut c = Client::new();
    let parts = build_with(&mut c, "gridfinity_tool", json!({"length": 100, "depth": 10}), &[shp(rrect(50., 12., 3., 0., 0.), vec![])]);
    assert!(diagnose(&parts[0]).valid());
    assert!(near(size(&parts[0])[0], 3.0 * 42.0 - 0.5, 1e-9)); // 100 mm + clearance + margins needs 3 cells
}

// --- openGrid ------------------------------------------------------------------------------------

#[test]
fn opengrid_boards_are_solids_of_the_right_size() {
    let mut c = Client::new();
    for kw in [
        json!({}),
        json!({"kind": "lite"}),
        json!({"kind": "lite", "screws": "2"}),
        json!({"screws": "1", "nx": 3, "ny": 2}),
        json!({"border": 5, "corners": false}),
        json!({"fit_w": 100, "fit_h": 61}),
        json!({"nx": 1, "ny": 1}),
    ] {
        let m = one(&mut c, "opengrid_board", kw.clone());
        let d = diagnose(&m);
        assert!(d.valid() && d.shells == 1, "{kw}: {d:?}");
        let s = size(&m);
        let t = if kw["kind"] == json!("lite") { 4.0 } else { 6.8 };
        assert!(near(s[2], t, 1e-9), "{kw}");
        let (w, h) = if kw.get("fit_w").is_some() {
            (100.0, 61.0)
        } else {
            let g = |k: &str, d: f64| kw.get(k).and_then(Value::as_f64).unwrap_or(d);
            (28.0 * g("nx", 4.0) + 2.0 * g("border", 0.0), 28.0 * g("ny", 4.0) + 2.0 * g("border", 0.0))
        };
        assert!(near(s[0], w, 1e-9) && near(s[1], h, 1e-9), "{kw}: {s:?}");
    }
}

#[test]
fn opengrid_screw_holes_and_slots_take_material_away() {
    let mut c = Client::new();
    let mut vol = |kw: Value| volume(&one(&mut c, "opengrid_board", kw));
    let plain = vol(json!({"connectors": false}));
    assert!(vol(json!({"screws": "1", "connectors": false})) < plain);
    assert!(vol(json!({})) < plain);
    // a border has no slots: the same volume with or without them
    assert_approx!(vol(json!({"border": 4})), vol(json!({"border": 4, "connectors": false})), 1e-9);
}

#[test]
fn opengrid_snaps_are_solids() {
    let mut c = Client::new();
    for (kw, shells) in [(json!({}), 4), (json!({"kind": "lite"}), 4), (json!({"screw": true}), 4), (json!({"nubs": false}), 4), (json!({"count": 5}), 5)] {
        let d = diagnose(&one(&mut c, "opengrid_snap", kw.clone()));
        assert!(d.valid() && d.shells == shells, "{kw}: {d:?}");
    }
}

/// A snap (front face on z = 0, pointing up) pushed into the cell at (14, 14) of a board whose
/// front face is at z = t, `at` mm short of fully home.
fn seat(snap: &Mesh, t: f64, at: f64) -> Mesh {
    let v = snap.v.iter().map(|p| [p[0] + 14.0, p[1] + 14.0, t + at - p[2]]).collect();
    Mesh::new(v, snap.f.iter().map(|t| [t[2], t[1], t[0]]).collect(), "")
}

fn overlap(a: &[&Mesh], b: &[&Mesh]) -> f64 {
    let (mut v, mut f, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for (i, m) in a.iter().chain(b).enumerate() {
        let n = v.len() as u32;
        v.extend_from_slice(&m.v);
        f.extend(m.f.iter().map(|t| t.map(|x| x + n)));
        parts.extend(std::iter::repeat_n(i as u32, m.f.len()));
    }
    let (out, _) = arrange::run_parts(&v, &f, &parts, a.len() as u32, arrange::Op::Intersect).unwrap();
    if out.triangles.is_empty() { 0.0 } else { volume(&Mesh::new(out.vertices, out.triangles, "")) }
}

#[test]
fn opengrid_snaps_fit_and_hold() {
    let mut c = Client::new();
    for (board, snap) in [("full", "full"), ("full", "lite"), ("lite", "lite")] {
        let t = if board == "full" { 6.8 } else { 4.0 };
        let b = one(&mut c, "opengrid_board", json!({"kind": board, "nx": 2, "ny": 2}));
        let s = one(&mut c, "opengrid_snap", json!({"kind": snap, "count": 1}));
        assert!(overlap(&[&b], &[&seat(&s, t, 0.0)]).abs() < 1e-6, "{board}/{snap}");
        assert!(overlap(&[&b], &[&seat(&s, t, 0.3)]) > 0.5, "{board}/{snap}: the nubs catch the groove's ramp");
    }
}

#[test]
fn opengrid_connector_joins_two_boards() {
    let mut c = Client::new();
    for (kind, mid) in [("full", 3.4), ("lite", 1.8)] {
        let a = one(&mut c, "opengrid_board", json!({"kind": kind, "nx": 2, "ny": 2}));
        let b = moved(&a, [56., 0., 0.]);
        let con = one(&mut c, "opengrid_connector", json!({"count": 1}));
        assert!(diagnose(&con).valid());
        let top = bounds(&con).1[2];
        let placed = moved(&con, [28., 0., mid - top / 2.0]);
        assert!(overlap(&[&a, &b], &[&placed]).abs() < 1e-6, "{kind}");
        // it really is in both: moved half its length along the edge, it hits material
        assert!(overlap(&[&a, &b], &[&moved(&placed, [0., 6., 0.])]) > 1.0, "{kind}");
    }
}

#[test]
fn modules_are_one_clean_solid_with_their_helpers() {
    // every module board is a single shell with nothing resting on anything; cut-outs and
    // standoffs come as their own objects, in the board's frame
    let mut c = Client::new();
    let cases = [
        ("mod_lora32", json!({"model": "v3"})),
        ("mod_lora32", json!({"model": "v4"})),
        ("mod_stick", json!({})),
        ("mod_xiao_s3", json!({"model": "plain"})),
        ("mod_xiao_s3", json!({"model": "sense"})),
        ("mod_pi_b", json!({"model": "pi4"})),
        ("mod_pi_b", json!({"model": "pi3"})),
        ("mod_pi_zero", json!({"model": "zero2w"})),
        ("mod_respeaker2", json!({})),
        ("mod_c3_supermini", json!({"pins": "down"})),
        ("mod_tdisplay", json!({"pins": "up"})),
    ];
    for (maker, params) in cases {
        let board = &build(&mut c, maker, params.clone()).unwrap()[0];
        let d = diagnose(board);
        assert!(d.shells == 1 && d.touching == 0, "{maker} {params}: {d:?}");
    }
    let parts = build(&mut c, "mod_pi_b", json!({"model": "pi4", "cutouts": true, "standoffs": true})).unwrap();
    let names: Vec<&str> = parts.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["Raspberry Pi 4 B", "Raspberry Pi 4 B cut-outs", "Raspberry Pi 4 B standoffs"]);
    assert_eq!(diagnose(&parts[2]).shells, 4);   // one post per mounting hole
    let (lo, hi) = bounds(&parts[2]);
    assert!((lo[2] + 5.0).abs() < 1e-9 && hi[2].abs() < 1e-9);   // under the board
    assert!(build(&mut c, "mod_pi_b", json!({"board": false})).is_err());   // nothing asked for
}

#[test]
fn servos_and_their_horns_are_single_solids() {
    let mut c = Client::new();
    for maker in ["mod_servo_micro", "mod_servo_std"] {
        for horn in ["double", "single", "cross", "disc"] {
            let parts = build(&mut c, maker, json!({"horn": horn, "cutouts": true})).unwrap();
            let names: Vec<&str> = parts.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(names.len(), 3, "{maker} {horn}: {names:?}");
            for m in &parts[..2] {
                let d = diagnose(m);
                assert!(d.shells == 1 && d.touching == 0, "{maker} {horn} {}: {d:?}", m.name);
            }
            // the horn sits on the shaft, above the servo's case
            assert!(bounds(&parts[1]).0[2] > bounds(&parts[0]).0[2] + 20.0);
        }
        // laid flat, the horn stands on the plate beside the servo
        let parts = build(&mut c, maker, json!({"servo": false, "lay_flat": true})).unwrap();
        assert_eq!(parts.len(), 1);
        assert!(bounds(&parts[0]).0[2].abs() < 1e-9);
        assert!(build(&mut c, maker, json!({"servo": false, "horn": "none"})).is_err());
    }
}

#[test]
fn extrusion_2020_is_cut_to_length() {
    let mut c = Client::new();
    for profile in ["tslot", "vslot"] {
        let m = &build(&mut c, "ext_2020", json!({"profile": profile, "length": 250})).unwrap()[0];
        let d = diagnose(m);
        assert!(d.valid() && d.shells == 1, "{profile}: {d:?}");
        let (lo, hi) = bounds(m);
        assert!((hi[0] - lo[0] - 20.0).abs() < 1e-6 && (hi[1] - lo[1] - 20.0).abs() < 1e-6);
        assert!(lo[2].abs() < 1e-9 && (hi[2] - 250.0).abs() < 1e-9);
        // the slots take a good part of the square away, but far from all of it
        let a = volume(m) / 250.0;
        assert!(a > 120.0 && a < 250.0, "{profile}: section {a} mm²");
    }
    // the bigger sizes: one solid each, with hollows inside where the cells meet
    for (maker, w, h) in [("ext_2040", 20.0, 40.0), ("ext_4040", 40.0, 40.0)] {
        for profile in ["tslot", "vslot"] {
            let m = &build(&mut c, maker, json!({"profile": profile, "length": 100})).unwrap()[0];
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1, "{maker} {profile}: {d:?}");
            let (lo, hi) = bounds(m);
            assert!((hi[0] - lo[0] - w).abs() < 1e-6 && (hi[1] - lo[1] - h).abs() < 1e-6, "{maker}");
            let a = volume(m) / 100.0;
            assert!(a > 0.3 * w * h && a < 0.7 * w * h, "{maker} {profile}: section {a} mm²");
        }
    }
    // lying down: along x, resting on the plate
    let m = &build(&mut c, "ext_2020", json!({"axis": "x", "length": 60})).unwrap()[0];
    let (lo, hi) = bounds(m);
    assert!((hi[0] - lo[0] - 60.0).abs() < 1e-9 && lo[2].abs() < 1e-9 && (hi[2] - 20.0).abs() < 1e-9);
}

#[test]
fn tnuts_fit_the_slot() {
    let mut c = Client::new();
    for kind in ["sliding", "hammer"] {
        for thread in ["m3", "m4", "m5"] {
            let m = &build(&mut c, "tnut", json!({"kind": kind, "thread": thread})).unwrap()[0];
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1, "{kind} {thread}: {d:?}");
            let (lo, hi) = bounds(m);
            // under the slot's face, through the 6.2 mm opening (the neck) and inside the 11.2 mm cavity
            assert!(hi[2] < 0.0 && lo[2] > -6.1, "{kind}: {lo:?} {hi:?}");
            assert!(hi[1] - lo[1] < 11.2 && hi[0] - lo[0] < 11.2 || kind == "sliding", "{kind}: {lo:?} {hi:?}");
        }
    }
    // a hammer-head nut drops through the opening one way: 5.8 mm across
    let m = &build(&mut c, "tnut", json!({"kind": "hammer"})).unwrap()[0];
    let (lo, hi) = bounds(m);
    assert!(hi[1] - lo[1] < 6.2 && (hi[0] - lo[0] - 10.4).abs() < 1e-6);
}

#[test]
fn motors_and_hardware_are_clean_and_to_size() {
    let mut c = Client::new();
    let size = |m: &Mesh| { let (lo, hi) = bounds(m); [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]] };
    let near = |a: f64, b: f64| (a - b).abs() < 0.05;
    let one = |c: &mut Client, maker: &str, p: Value| {
        let parts = build(c, maker, p.clone()).unwrap_or_else(|e| panic!("{maker} {p}: {e}"));
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid() && d.touching == 0, "{maker} {p} {}: {d:?}", m.name);
        }
        parts
    };
    for len in ["34", "40", "48"] {
        let m = &one(&mut c, "mod_nema17", json!({"length": len, "cutouts": true}))[0];
        let s = size(m);
        assert!(near(s[0], 42.3) && near(s[2], len.parse::<f64>().unwrap() + 24.0), "NEMA 17 {len}: {s:?}");
        assert_eq!(diagnose(m).shells, 1);
    }
    let n20 = &one(&mut c, "mod_n20", json!({"cutouts": true}))[0];
    assert!(near(size(n20)[0], 25.6 + 10.7) && near(size(n20)[1], 12.0) && near(size(n20)[2], 10.0), "N20 {:?}", size(n20));
    assert_eq!(diagnose(n20).shells, 1);
    let tt = &one(&mut c, "mod_tt", json!({"cutouts": true}))[0];
    assert!(near(size(tt)[0], 70.0) && near(size(tt)[1], 36.6) && near(size(tt)[2], 22.44), "TT {:?}", size(tt));
    assert_eq!(diagnose(tt).shells, 1);

    let b = &one(&mut c, "bearing_608", json!({"pocket": true}));
    assert!(near(size(&b[0])[0], 22.0) && near(size(&b[0])[2], 7.0) && diagnose(&b[0]).shells == 1);
    let b = &one(&mut c, "bearing_lm8uu", json!({"axis": "x"}))[0];
    assert!(near(size(b)[0], 24.0) && near(size(b)[2], 15.0) && bounds(b).0[2].abs() < 1e-9);
    let r = &one(&mut c, "rod_smooth", json!({"length": 300, "pocket": true}))[0];
    assert!(near(size(r)[2], 300.0) && near(size(r)[0], 8.0));
    for t in ["m2", "m2_5", "m3", "m4", "m5"] {
        let p = one(&mut c, "heat_insert", json!({"thread": t}));
        assert_eq!(p.len(), 2);
        assert!(bounds(&p[0]).1[2].abs() < 1e-9 && size(&p[1])[0] < size(&p[0])[0], "{t}: the pocket is narrower than the insert");
    }
    let z = &one(&mut c, "zip_anchor", json!({}))[0];
    assert!(near(size(z)[0], 20.0) && diagnose(z).shells == 1);
    for id in ["ext_bracket", "mk_ext_bracket"] {
        let m = &one(&mut c, id, json!({}))[0];
        assert_eq!(diagnose(m).shells, 1);
        assert!(near(bounds(m).1[0], 20.0) && near(bounds(m).1[2], 20.0) && near(size(m)[1], 20.0));
    }
    for (sz, w, h) in [("2020", 20.0, 20.0), ("2040", 20.0, 40.0), ("4040", 40.0, 40.0)] {
        let m = &one(&mut c, "ext_endcap", json!({"size": sz}))[0];
        assert!(diagnose(m).shells == 1 && near(size(m)[0], w) && near(size(m)[1], h) && near(size(m)[2], 7.0), "{sz}: {:?}", size(m));
    }
}

#[test]
fn gears_print_mesh_and_keep_their_ratio() {
    let mut c = Client::new();
    // each kind, with bores and a hub: one clean solid
    for kind in ["spur", "helical", "herringbone"] {
        for (teeth, shape) in [(20, "round"), (13, "d"), (31, "hex"), (14, "round")] {
            let p = json!({"kind": kind, "teeth": teeth, "bore_shape": shape, "hub": 5, "set_screw": true});
            let g = &build(&mut c, "gear", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"))[0];
            let d = diagnose(g);
            assert!(d.valid() && d.shells == 1 && d.touching == 0, "{p}: {d:?}");
            // a tooth tip reaches the tip circle and no further, even twisted
            let ra = 1.5 * teeth as f64 / 2.0 + 1.5;
            let far = g.v.iter().map(|q| q[0].hypot(q[1])).fold(0.0, f64::max);
            assert!((far - ra).abs() < 0.05, "{p}: tips at {far}, not {ra}");
        }
    }
    // too fine for a 0.4 nozzle: refused, naming a module that works, which then builds
    let err = build(&mut c, "gear", json!({"module": 0.5})).err().expect("refused");
    assert!(err.contains("too small to print") && err.contains("use module"), "{err}");
    let m: f64 = err.rsplit("use module ").next().unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(m > 0.5 && m < 1.0, "{m}");
    build(&mut c, "gear", json!({"module": m})).unwrap();
    assert!(build(&mut c, "gear", json!({"module": m - 0.05})).is_err());
    // a finer nozzle allows finer teeth
    build(&mut c, "gear", json!({"module": 0.6, "nozzle": 0.2})).unwrap();

    // a pair from ratio and pinion teeth: 12 and 36, meshed 36 mm apart, not overlapping
    for kind in ["spur", "helical", "herringbone"] {
        let parts = build(&mut c, "gear_pair", json!({"kind": kind, "ratio": 3, "pinion_teeth": 12, "module": 1.5})).unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts[1].name.contains("36T") && parts[1].name.contains("3:1") && parts[1].name.contains("36 mm apart"), "{}", parts[1].name);
        let (lo, hi) = bounds(&parts[1]);
        assert!(((lo[0] + hi[0]) / 2.0 - 36.0).abs() < 0.2, "the gear sits 36 mm along x");
        let both = overlap(&[&parts[0]], &[&parts[1]]);
        assert!(both.abs() < 1e-6, "{kind}: the meshed gears overlap by {both} mm³");
        for g in &parts {
            assert!(diagnose(g).valid(), "{kind} {}", g.name);
        }
    }
    // by distance: whole teeth, close to the ratio, exactly that far apart, printable
    let parts = build(&mut c, "gear_pair", json!({"mode": "distance", "ratio": 2.5, "distance": 50})).unwrap();
    let name = &parts[1].name;
    assert!(name.contains("50 mm apart"), "{name}");
    let (lo, hi) = bounds(&parts[1]);
    assert!(((lo[0] + hi[0]) / 2.0 - 50.0).abs() < 0.3, "{name}");
    assert!(build(&mut c, "gear_pair", json!({"mode": "distance", "ratio": 10, "distance": 10})).is_err());
}

#[test]
fn capstan_drive_is_laid_out_to_its_ratio() {
    let mut c = Client::new();
    for p in [json!({}), json!({"travel": 360, "ratio": 6, "cable": 0.8}), json!({"travel": 60, "ratio": 20, "drum": 8, "bore": 3, "bore_shape": "round", "plate": false})] {
        let parts = build(&mut c, "capstan", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"));
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1 && d.touching == 0, "{p} {}: {d:?}", m.name);
        }
        // nothing runs into anything else
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let o = overlap(&[&parts[i]], &[&parts[j]]);
                assert!(o.abs() < 1e-6, "{p}: {} and {} overlap by {o}", parts[i].name, parts[j].name);
            }
        }
        // the output's radius at the cable over the drive's is the ratio
        let ratio = p.get("ratio").and_then(Value::as_f64).unwrap_or(10.0);
        let cable = p.get("cable").and_then(Value::as_f64).unwrap_or(1.0);
        let drum = p.get("drum").and_then(Value::as_f64).unwrap_or(12.0);
        let rc1 = drum / 2.0 - 0.4 * cable + cable / 2.0;
        let (lo, hi) = bounds(&parts[1]);
        let r2 = if p.get("travel").and_then(Value::as_f64) == Some(360.0) { (hi[0] - lo[0]) / 2.0 } else { (hi[0] - lo[0]).max(0.0) };
        let _ = r2;
        let a: f64 = parts[1].name.rsplit('(').next().unwrap().split(", ").nth(1).unwrap().trim_end_matches(" mm apart)").parse().unwrap();
        let r2 = ratio * rc1 - cable / 2.0;
        assert!((a - (r2 + drum / 2.0 + cable.max(1.0) + 1.0)).abs() < 0.01, "{p}: {a}");
        assert!(parts[1].name.contains(&format!("{}:1", ratio)), "{}", parts[1].name);
    }
    assert!(build(&mut c, "capstan", json!({"drum": 5, "bore": 5})).is_err());   // too thin around the bore
}

#[test]
fn cycloidal_drive_parts_fit_together() {
    let mut c = Client::new();
    for p in [json!({}), json!({"pin_kind": "dowel", "pins": 21, "diameter": 80, "eccentricity": 1.5}), json!({"pins": 11, "motor_mount": false, "out_pins": 4})] {
        let parts = build(&mut c, "cycloid", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert_eq!(parts.len(), 4, "{p}");
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid(), "{p} {}: {d:?}", m.name);
        }
        assert_eq!(diagnose(&parts[1]).shells, 1, "{p}: the disc");
        // assembled, no part runs into another
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let o = overlap(&[&parts[i]], &[&parts[j]]);
                assert!(o.abs() < 1e-6, "{p}: {} and {} overlap by {o}", parts[i].name, parts[j].name);
            }
        }
        let pins = p.get("pins").and_then(Value::as_u64).unwrap_or(16);
        assert!(parts[3].name.contains(&format!("{}:1", pins - 1)), "{}", parts[3].name);
        // the disc almost touches the pins: moved by twice the clearance toward them, it hits
        let o = overlap(&[&parts[0]], &[&moved(&parts[1], [0.4, 0., 0.])]);
        assert!(o > 0.0, "{p}: the disc is loose in the pins");
    }
    // too much eccentricity, lobes too shallow to print, pins too fat for the lobes: refused
    assert!(build(&mut c, "cycloid", json!({"eccentricity": 2.0})).is_err());
    assert!(build(&mut c, "cycloid", json!({"eccentricity": 0.3})).is_err());
    assert!(build(&mut c, "cycloid", json!({"pin_d": 12})).is_err());
}

#[test]
fn geared_capstan_multiplies_its_ratios_and_fits() {
    let mut c = Client::new();
    let cases = [
        json!({}),
        json!({"kind": "helical", "gear_ratio": 2.5, "pinion_teeth": 14, "module": 1.0, "travel": 90}),
        json!({"kind": "herringbone", "mode": "distance", "distance": 36, "gear_ratio": 3}),
        json!({"travel": 360, "ratio": 5, "plate": false, "bridge": false}),
    ];
    for p in cases {
        let parts = build(&mut c, "geared_capstan", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"));
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1 && d.touching == 0, "{p} {}: {d:?}", m.name);
        }
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let o = overlap(&[&parts[i]], &[&parts[j]]);
                assert!(o.abs() < 1e-6, "{p}: {} and {} overlap by {o}", parts[i].name, parts[j].name);
            }
        }
        // the output's name gives the overall ratio: the gears' times the cable's
        let out = &parts[2].name;
        let num = |s: &str| -> f64 { s.parse().unwrap() };
        let total = num(out.split('(').nth(1).unwrap().split(':').next().unwrap());
        let gears = num(out.split("gears ").nth(1).unwrap().split(':').next().unwrap());
        let cable = num(out.split("cable ").nth(1).unwrap().split(':').next().unwrap());
        assert!((total - gears * cable).abs() < 0.01 + 0.005 * total, "{out}");
        // set by distance: the pinion sits that far from the drum's shaft
        if p.get("mode").is_some() {
            assert!(parts[0].name.contains("36 mm to the drum"), "{}", parts[0].name);
        }
    }
    // the gear stage keeps the nozzle check
    assert!(build(&mut c, "geared_capstan", json!({"module": 0.4})).is_err());
    // the plain capstan is unchanged by sharing its core
    assert_eq!(build(&mut c, "capstan", json!({})).unwrap().len(), 3);
}

#[test]
fn bevel_gears_mesh_at_right_angles_and_print() {
    let mut c = Client::new();
    let cases = [
        json!({}),
        json!({"ratio": 1, "face": 4.5}),
        json!({"ratio": 3, "pinion_teeth": 12, "module": 1.25, "face": 5, "hub": 6, "set_screw": true, "bore_shape": "d"}),
        json!({"ratio": 4.5, "pinion_teeth": 10, "module": 2, "face": 10, "pressure_angle": 25, "gear_bore_shape": "hex"}),
    ];
    for p in cases {
        let parts = build(&mut c, "bevel_pair", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert_eq!(parts.len(), 2, "{p}");
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1 && d.touching == 0, "{p} {}: {d:?}", m.name);
        }
        // meshed with play: clear as placed, but pushed 0.4 mm deeper into the gear they hit
        let o = overlap(&[&parts[0]], &[&parts[1]]);
        assert!(o.abs() < 1e-6, "{p}: the pinion and gear overlap by {o}");
        let o = overlap(&[&moved(&parts[0], [0.0, 0.0, -0.4])], &[&parts[1]]);
        assert!(o > 0.0, "{p}: the pinion is loose on the gear");
    }
    // a face over a third of the cone, and teeth too small at their inner end: refused
    assert!(build(&mut c, "bevel_pair", json!({"face": 30})).is_err());
    assert!(build(&mut c, "bevel_pair", json!({"module": 0.5})).is_err());
}

#[test]
fn right_angle_capstan_lays_the_motor_down() {
    let mut c = Client::new();
    let cases = [
        json!({}),
        json!({"gear_ratio": 1, "module": 1.5, "pinion_teeth": 16, "face": 5.5, "travel": 90}),
        json!({"gear_ratio": 3, "pinion_teeth": 12, "face": 5, "ratio": 12, "set_screw": false}),
        json!({"travel": 360, "ratio": 5, "plate": false, "bridge": false}),
    ];
    for p in cases {
        let parts = build(&mut c, "right_angle_capstan", p.clone()).unwrap_or_else(|e| panic!("{p}: {e}"));
        for m in &parts {
            let d = diagnose(m);
            assert!(d.valid() && d.shells == 1 && d.touching == 0, "{p} {}: {d:?}", m.name);
        }
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let o = overlap(&[&parts[i]], &[&parts[j]]);
                assert!(o.abs() < 1e-6, "{p}: {} and {} overlap by {o}", parts[i].name, parts[j].name);
            }
        }
        let out = &parts[2].name;
        let num = |s: &str| -> f64 { s.parse().unwrap() };
        let total = num(out.split('(').nth(1).unwrap().split(':').next().unwrap());
        let bevels = num(out.split("bevels ").nth(1).unwrap().split(':').next().unwrap());
        let cable = num(out.split("cable ").nth(1).unwrap().split(':').next().unwrap());
        assert!((total - bevels * cable).abs() < 0.01 + 0.005 * total, "{out}");
    }
    assert!(build(&mut c, "right_angle_capstan", json!({"module": 0.4})).is_err());
    // a drum shaft through the cable's groove, or through the bevel gear's inner end; no motor bore
    for (bad, why) in [(json!({"drum": 12, "cable": 3, "shaft": 10}), "too thick for the drum"),
                       (json!({"gear_ratio": 1, "pinion_teeth": 12, "module": 1.5, "face": 4, "drum": 20, "shaft": 10}), "too thick for the bevel gear"),
                       (json!({"bore": 0}), "Motor bore")] {
        let e = build(&mut c, "right_angle_capstan", bad.clone()).err().unwrap_or_else(|| panic!("{bad} should be refused"));
        assert!(e.contains(why), "{bad}: {e}");
    }
    // the module advice stays within the field
    let e = build(&mut c, "right_angle_capstan", json!({"nozzle": 1.2, "pinion_teeth": 12})).err().expect("refused");
    if let Some(m) = e.split("use module ").nth(1) {
        let m: f64 = m.split(' ').next().unwrap().parse().unwrap();
        assert!(m <= 5.0, "{e}");
    }
    // a set screw with no collar asked for gets one (and the hole), as a gear's does; too short a
    // collar is refused
    let plain = build(&mut c, "bevel_pair", json!({})).unwrap();
    let screwed = build(&mut c, "bevel_pair", json!({"set_screw": true})).unwrap();
    assert!(screwed[0].f.len() > plain[0].f.len(), "no collar or screw hole");
    let e = build(&mut c, "bevel_pair", json!({"set_screw": true, "hub": 2})).err().expect("refused");
    assert!(e.contains("3.6 mm"), "{e}");
}

#[test]
fn set_screw_hubs_are_clean_and_find_the_flat() {
    let mut c = Client::new();
    for shape in ["round", "d", "hex"] {
        let g = one(&mut c, "gear", json!({"bore_shape": shape, "hub": 8, "set_screw": true}));
        let d = diagnose(&g);
        assert!(d.valid() && d.shells == 1 && d.touching == 0, "{shape}: {d:?}");
    }
}