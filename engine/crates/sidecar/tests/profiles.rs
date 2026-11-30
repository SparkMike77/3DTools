//! Solids from outlines: fill rules, text, pictures (plates, outlines, reliefs, lithophanes),
//! SVG files, and gears and threads.
mod common;
use common::*;
use forms::{Ring, Shape};
use serde_json::json;
use std::f64::consts::PI;
use std::path::Path;

fn square(x0: f64, y0: f64, s: f64, ccw: bool) -> Ring {
    let mut r = vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s]];
    if !ccw {
        r.reverse();
    }
    r
}

fn solid_of(shapes: &[Shape], h: f64) -> sidecar::store::Mesh {
    let s = forms::profile::solid(shapes, h, "").unwrap();
    sidecar::store::Mesh::new(s.v, s.f, "")
}

fn fill(rings: &[Ring], rule: forms::profile::Fill) -> Vec<Shape> {
    forms::profile::fill(rings, rule, forms::profile::TOL)
}

#[test]
fn fill_rules_and_overlaps() {
    use forms::profile::Fill::{EvenOdd, NonZero};
    let (outer, inner) = (square(0., 0., 10., true), square(3., 3., 4., false));
    assert_approx!(volume(&solid_of(&fill(&[outer.clone(), inner], NonZero), 2.0)), (100.0 - 16.0) * 2.0, 1e-9);
    let same_way = square(3., 3., 4., true); // nonzero: filled; even-odd: a hole
    assert_approx!(volume(&solid_of(&fill(&[outer.clone(), same_way.clone()], NonZero), 1.0)), 100.0, 1e-9);
    assert_approx!(volume(&solid_of(&fill(&[outer, same_way], EvenOdd), 1.0)), 84.0, 1e-9);
    let m = solid_of(&fill(&[square(0., 0., 10., true), square(5., 5., 10., true)], NonZero), 1.0);
    assert!(diagnose(&m).valid());
    assert_approx!(volume(&m), 175.0, 1e-9);
}

#[test]
fn island_inside_a_hole() {
    let rings = [square(0., 0., 30., true), square(5., 5., 20., false), square(10., 10., 10., true)];
    let m = solid_of(&fill(&rings, forms::profile::Fill::NonZero), 1.0);
    let d = diagnose(&m);
    assert!(d.valid() && d.shells == 2);
    assert_approx!(volume(&m), 900.0 - 400.0 + 100.0, 1e-9);
}

#[test]
fn extrude_is_closed_and_outward() {
    let shapes = fill(&[square(0., 0., 10., true), square(2., 2., 3., false)], forms::profile::Fill::NonZero);
    let s = forms::profile::extrude(&shapes, 4.0, "").unwrap();
    let m = sidecar::store::Mesh::new(s.v, s.f, "");
    assert!(diagnose(&m).valid());
    assert_approx!(volume(&m), (100.0 - 9.0) * 4.0, 1e-9);
}

fn families(c: &mut Client) -> Vec<String> {
    c.ok("fonts", json!({})).as_array().unwrap().iter().filter_map(|f| f["family"].as_str().map(String::from)).collect()
}

#[test]
fn text_is_a_valid_solid() {
    let mut c = Client::new();
    let have = families(&mut c);
    // Bahnschrift: overlapping contours
    for (family, style) in [("Arial", "Bold"), ("Times New Roman", "Italic"), ("Bahnschrift", "Regular")] {
        if !have.iter().any(|f| f == family) {
            eprintln!("{family} not installed");
            continue;
        }
        let r = c.ok("text", json!({"text": "Hello, 80% @Bg!\nline 2", "family": family, "style": style, "size": 10, "depth": 2}));
        let m = mesh_of(&r);
        assert!(diagnose(&m).valid(), "{family}");
        let s = size(&m);
        assert!((s[2] - 2.0).abs() < 1e-9 && 80.0 < s[0] && s[0] < 140.0, "{family}: {s:?}"); // 15 characters at 10 mm cap height
    }
}

#[test]
fn text_capital_height_is_the_size() {
    let mut c = Client::new();
    let Some(family) = families(&mut c).into_iter().next() else { return }; // no fonts installed
    let m = mesh_of(&c.ok("text", json!({"text": "H", "family": family, "style": "Regular", "size": 12, "depth": 1})));
    assert_approx!(size(&m)[1], 12.0, 0.02);
}

fn write_png(path: &Path, w: u32, h: u32, color: png::ColorType, px: &[u8]) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(color);
    enc.write_header().unwrap().write_image_data(px).unwrap();
}

#[test]
fn picture_plate_follows_the_picture_shape() {
    let dir = tmpdir("plate");
    let p = dir.join("p.png");
    write_png(&p, 400, 200, png::ColorType::Rgba, &[255, 0, 0, 128].repeat(400 * 200));
    let r = Client::new().ok("image", json!({"path": p, "mode": "plate", "width": 80, "depth": 1}));
    let m = mesh_of(&r);
    assert!(diagnose(&m).valid());
    let (lo, hi) = bounds(&m);
    for (k, want) in [80.0, 40.0, 1.0].iter().enumerate() {
        assert!((hi[k] - lo[k] - want).abs() < 1e-9);
    }
    assert!(lo[2] == 0.0 && (lo[0] + hi[0]).abs() < 1e-9 && (lo[1] + hi[1]).abs() < 1e-9);
    assert!(r["picture"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
}

#[test]
fn image_outline() {
    let dir = tmpdir("outline");
    let p = dir.join("logo.png");
    // a black ring (radius 110 round 150,150, hole radius 50) and a black bar, on white
    let (w, h) = (400usize, 300usize);
    let mut px = vec![255u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x as f64 + 0.5 - 150.0, y as f64 + 0.5 - 150.0);
            let r = (cx * cx + cy * cy).sqrt();
            let bar = (280..=360).contains(&x) && (60..=240).contains(&y);
            if (50.0..=110.0).contains(&r) || bar {
                px[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(0);
            }
        }
    }
    write_png(&p, w as u32, h as u32, png::ColorType::Rgb, &px);
    let mut c = Client::new();
    let m = mesh_of(&c.ok("image", json!({"path": p, "mode": "outline", "width": 50, "depth": 3})));
    let d = diagnose(&m);
    assert!(d.valid() && d.shells == 2);
    let s = 50.0 / 400.0;
    assert_approx!(volume(&m), (PI * (110.0f64.powi(2) - 50.0f64.powi(2)) + 80.0 * 180.0) * s * s * 3.0, 0.02);
    let inv = mesh_of(&c.ok("image", json!({"path": p, "mode": "outline", "width": 50, "depth": 3, "invert": true})));
    assert!(diagnose(&inv).valid());
}

#[test]
fn relief_and_lithophane() {
    let dir = tmpdir("relief");
    let p = dir.join("ramp.png");
    let row: Vec<u8> = (0..200).map(|i| (i as f64 * 255.0 / 199.0) as u8).collect();
    write_png(&p, 200, 100, png::ColorType::Grayscale, &row.repeat(100));
    let mut c = Client::new();
    for (mode, bright_end) in [("relief", 3.0), ("lithophane", 1.0)] {
        // bright is high for a height map, low for a lithophane
        let m = mesh_of(&c.ok("image", json!({"path": p, "mode": mode, "width": 100, "base": 1, "height": 2})));
        assert!(diagnose(&m).valid(), "{mode}");
        let (lo, hi) = bounds(&m);
        assert!((hi[0] - lo[0] - 100.0).abs() < 1e-9 && lo[2] == 0.0 && (hi[2] - 3.0).abs() < 1e-9, "{mode}");
        assert_approx!(volume(&m), (hi[1] - lo[1]) * 100.0 * 2.0, 0.02); // 2 mm thick on average
        let right = m.v.iter().filter(|q| q[0] > hi[0] - 1.0).map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!((right - bright_end).abs() < 0.05, "{mode}: {right}");
    }
}

#[test]
fn svg_solids_and_outlines() {
    let dir = tmpdir("svg");
    let t = dir.join("t.svg");
    std::fs::write(
        &t,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50"><path fill-rule="evenodd" d="M0 0 H40 V40 H0 Z M10 10 H30 V30 H10 Z"/><circle cx="70" cy="20" r="15" fill="red"/><rect x="60" y="45" width="30" height="5" fill="none" stroke="black"/></svg>"#,
    )
    .unwrap();
    let mut c = Client::new();
    let m = mesh_of(&c.ok("svg", json!({"path": t, "depth": 2, "width": 85})));
    assert!(diagnose(&m).valid());
    assert_approx!(volume(&m), (1600.0 - 400.0 + PI * 225.0) * 2.0, 2e-3);
    let s = dir.join("s.svg");
    std::fs::write(&s, r#"<svg xmlns="http://www.w3.org/2000/svg"><line x1="0" y1="0" x2="9" y2="9" stroke="black"/></svg>"#).unwrap();
    c.err("svg", json!({"path": s})); // nothing filled
    // as a 2D outline (to extrude or revolve in the editor): centred, 85 mm wide
    let shapes = c.ok("svg_outline", json!({"path": t, "width": 85}))["shapes"].clone();
    let list = shapes.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().map(|s| s[1].as_array().unwrap().len()).sum::<usize>(), 1);
    let pts: Vec<[f64; 2]> = list.iter().flat_map(|s| s[0].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])).collect();
    let (x0, x1) = (pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max));
    let (y0, y1) = (pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max));
    assert_approx!(x1 - x0, 85.0, 1e-6);
    assert!((x0 + x1).abs() < 1e-6 && (y0 + y1).abs() < 1e-6);
    let r = c.ok("revolve", json!({"shapes": shapes, "axis_point": [-42.5, 0], "axis_dir": [0, 1], "segments": 48}));
    assert_eq!(r["health"]["valid"], json!(true));
}

// --- gears and threads -------------------------------------------------------------------------

fn rotate(pts: &Ring, deg: f64, shift: [f64; 2]) -> Ring {
    let (s, c) = deg.to_radians().sin_cos();
    pts.iter().map(|p| [c * p[0] - s * p[1] + shift[0], s * p[0] + c * p[1] + shift[1]]).collect()
}

fn shifted(pts: &Ring, d: [f64; 2]) -> Ring {
    pts.iter().map(|p| [p[0] + d[0], p[1] + d[1]]).collect()
}

fn overlap(a: &Ring, b: &Ring) -> f64 {
    let g = |r: &Ring| r.iter().map(|p| flat::to_grid(*p)).collect::<flat::Ring>();
    let area = |r: &flat::Ring| {
        let p: Vec<[f64; 2]> = r.iter().map(|q| flat::from_grid(*q)).collect();
        (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
    };
    flat::boolean(&[g(a)], &[g(b)], flat::Op::Intersect).iter().flat_map(|s| s.iter().map(area)).sum()
}

fn outline(m: f64, z: i64) -> Ring {
    forms::gears::spur_outline(m, z, 20.0, 0.1, 0.25, 10).unwrap()
}

#[test]
fn every_gear_and_thread_is_a_valid_solid() {
    let mut c = Client::new();
    for (kind, ty, params) in [
        ("gear", "spur", json!({})),
        ("gear", "rack", json!({})),
        ("gear", "worm", json!({})),
        ("gear", "worm_wheel", json!({})),
        ("thread", "rod", json!({})),
        ("thread", "bolt", json!({})),
        ("thread", "nut", json!({})),
        ("thread", "nut", json!({"diameter": 3, "pitch": 0.5})),
        ("thread", "socket", json!({})),
        ("thread", "socket", json!({"diameter": 3, "pitch": 0.5, "length": 6})),
        ("thread", "socket", json!({"diameter": 2.5, "pitch": 0.45, "length": 10, "head_diameter": 5, "key": 2.5})),
    ] {
        let r = c.ok(kind, json!({"type": ty, "params": params}));
        assert_eq!(r["health"]["valid"], json!(true), "{ty}");
        assert!(volume(&mesh_of(&r)) > 0.0, "{ty}");
    }
}

#[test]
fn a_cap_screw_has_the_iso_head_and_a_socket() {
    // M3 x 16 (ISO 4762): a 5.5 mm head 3 mm tall, 16 mm of thread under it, a 2.5 mm hex socket
    // 1.3 mm deep opening at z = 0
    let mut c = Client::new();
    let r = c.ok("thread", json!({"type": "socket", "params": {"diameter": 3, "pitch": 0.5, "length": 16, "clearance": 0.2}}));
    assert_eq!(r["recipe"]["type"], json!("socket"));
    let m = mesh_of(&r);
    let sz = size(&m);
    assert!((sz[0] - 5.5).abs() < 1e-9 && (sz[2] - 19.0).abs() < 1e-9, "{sz:?}");
    let socket = 3f64.sqrt() / 2.0 * 2.5 * 2.5 * 1.3; // hexagon area x depth
    let plain = c.ok("thread", json!({"type": "socket", "params": {"diameter": 3, "pitch": 0.5, "length": 16, "clearance": 0.2, "key": 0.5}}));
    assert!(volume(&mesh_of(&plain)) - volume(&m) > 0.8 * socket);
}

#[test]
fn two_gears_mesh_without_overlapping() {
    for (z1, z2) in [(20, 20), (12, 31), (9, 40)] {
        let m = 2.0;
        let a = outline(m, z1);
        let centre = m * (z1 + z2) as f64 / 2.0;
        // gear A has a tooth pointing at gear B; B is turned so a gap faces A
        let b = rotate(&outline(m, z2), 180.0 + 180.0 / z2 as f64, [centre, 0.0]);
        assert!(overlap(&a, &b) < 1e-3, "{z1}/{z2}: backlash keeps them apart");
        assert!(overlap(&a, &shifted(&b, [-0.5, 0.0])) > 0.05, "{z1}/{z2}: but only just");
    }
}

#[test]
fn rack_meshes_with_its_pinion() {
    let (m, z) = (2.0, 16);
    let r = m * z as f64 / 2.0;
    let g = rotate(&outline(m, z), -90.0 + 180.0 / z as f64, [PI * m * 3.5, r]); // a gap over a rack tooth
    let rack = forms::gears::rack(m, 6, 8.0, 5.0, 20.0, 0.1, 0.25).unwrap();
    assert!(diagnose(&sidecar::store::Mesh::new(rack.v, rack.f, "")).valid());
    // the outline the rack extrudes
    let p = PI * m;
    let tan_a = 20f64.to_radians().tan();
    let hw = (p / 2.0 - 0.1) / 2.0;
    let (tip, root) = (hw - m * tan_a, (hw + 1.25 * m * tan_a).min(p / 2.0));
    let mut top = vec![[0.0, -1.25 * m]];
    for i in 0..6 {
        let c = i as f64 * p + p / 2.0;
        top.extend([[c - root, -1.25 * m], [c - tip, m], [c + tip, m], [c + root, -1.25 * m]]);
    }
    top.push([6.0 * p, -1.25 * m]);
    let mut ring = vec![[0.0, -10.0], [6.0 * p, -10.0]];
    ring.extend(top.into_iter().rev());
    assert!(overlap(&ring, &g) < 1e-3);
    assert!(overlap(&ring, &shifted(&g, [0.0, -0.5])) > 0.05);
}

#[test]
fn bolt_fits_its_nut() {
    // The nut's thread is the bolt's, `clearance` mm bigger across: the nut's narrowest and the
    // bolt's widest are 0.2 mm either side of the nominal thread.
    let (d, p) = (8.0, 1.25);
    let nut = forms::gears::nut(d, p, None, None, 0.2).unwrap();
    let r = |q: &[f64; 3]| (q[0] * q[0] + q[1] * q[1]).sqrt();
    let inner = nut.v.iter().map(r).filter(|&x| x < 5.0).fold(f64::INFINITY, f64::min);
    assert!((inner - (d / 2.0 + 0.1 - 0.61343 * p)).abs() < 1e-6);
    let bolt = forms::gears::threaded_rod(d, p, 20.0, 0.2, false, None, None).unwrap();
    let rs: Vec<f64> = bolt.v.iter().map(r).collect();
    assert!((rs.iter().copied().fold(0.0, f64::max) - (d / 2.0 - 0.1)).abs() < 1e-6);
    let least = rs.iter().copied().filter(|&x| x > 0.0).fold(f64::INFINITY, f64::min);
    assert!((least - (d / 2.0 - 0.1 - 0.61343 * p)).abs() < 1e-6);
}

#[test]
fn bad_gear_settings_are_explained() {
    let mut c = Client::new();
    c.err("gear", json!({"type": "spur", "params": {"teeth": 3}}));
    c.err("gear", json!({"type": "spur", "params": {"teeth": 10, "bore": 30}}));
}
