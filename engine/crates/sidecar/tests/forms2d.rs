//! Flat shapes and the solids made from them: 2D booleans, offsets and rounding, extrusions with
//! a twist or taper, lofts, sweeps, revolving, and the rounded box and tube.
mod common;
use common::*;
use serde_json::{json, Value};
use std::f64::consts::PI;

type Pts = Vec<[f64; 2]>;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Pts {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn circle(r: f64, n: usize) -> Pts {
    (0..n).map(|i| 2.0 * PI * i as f64 / n as f64).map(|t| [r * t.cos(), r * t.sin()]).collect()
}

fn reversed(mut p: Pts) -> Pts {
    p.reverse();
    p
}

/// A shape as the editor sends it: [outer, [holes]].
fn shp(outer: Pts, holes: Vec<Pts>) -> Value {
    json!([outer, holes])
}

fn area(ring: &Value) -> f64 {
    let p: Vec<[f64; 2]> = ring.as_array().unwrap().iter().map(|q| [q[0].as_f64().unwrap(), q[1].as_f64().unwrap()]).collect();
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Outer areas less holes (holes come back clockwise, so adding their signed areas takes them away).
fn total_area(shapes: &Value) -> f64 {
    shapes.as_array().unwrap().iter().map(|s| area(&s[0]) + s[1].as_array().unwrap().iter().map(area).sum::<f64>()).sum()
}

fn solid(c: &mut Client, cmd: &str, args: Value) -> sidecar::store::Mesh {
    let r = c.ok(cmd, args);
    assert_eq!(r["health"]["valid"], json!(true), "{cmd}: {}", r["health"]["summary"]);
    mesh_of(&r)
}

#[test]
fn booleans_2d() {
    let mut c = Client::new();
    let (a, b) = (json!([shp(rect(0., 0., 10., 10.), vec![])]), json!([[shp(rect(5., 5., 15., 15.), vec![])]]));
    for (op, expected) in [("union", 175.0), ("intersect", 25.0), ("subtract", 75.0)] {
        assert_approx!(total_area(&c.ok("shapes2d", json!({"op": op, "a": a, "b": b}))), expected, 1e-9);
    }
    let ring = c.ok("shapes2d", json!({"op": "subtract", "a": a, "b": [[shp(rect(3., 3., 7., 7.), vec![])]]}));
    assert_eq!((ring.as_array().unwrap().len(), ring[0][1].as_array().unwrap().len()), (1, 1));
    assert_approx!(total_area(&ring), 84.0, 1e-9);
    // nothing left is an error the editor shows
    c.err("shapes2d", json!({"op": "intersect", "a": [shp(rect(0., 0., 1., 1.), vec![])], "b": [[shp(rect(5., 5., 6., 6.), vec![])]]}));
}

#[test]
fn offsets_grow_with_round_corners_and_shrink_holes() {
    let mut c = Client::new();
    let sq = shp(rect(0., 0., 10., 10.), vec![]);
    let grown = c.ok("offset2d", json!({"shapes_sets": [[sq]], "delta": 2}));
    assert_approx!(area(&grown[0][0][0]), 100.0 + 4.0 * 20.0 + PI * 4.0, 1e-3);
    let ring = shp(rect(0., 0., 20., 20.), vec![reversed(rect(5., 5., 15., 15.))]);
    let r = c.ok("offset2d", json!({"shapes_sets": [[ring]], "delta": 1}));
    assert_approx!(-area(&r[0][0][1][0]), 64.0, 1e-3); // the 10 mm hole is now 8 mm
    assert_eq!(c.ok("offset2d", json!({"shapes_sets": [[sq]], "delta": -6})), json!([[]])); // shrunk away
}

#[test]
fn rounding_corners_works_both_ways() {
    let mut c = Client::new();
    let r = c.ok("offset2d", json!({"shapes_sets": [[shp(rect(0., 0., 10., 10.), vec![])]], "round_radius": 2}));
    assert_approx!(area(&r[0][0][0]), 100.0 - (4.0 - PI) * 4.0, 1e-3);
    let l = shp(vec![[0., 0.], [20., 0.], [20., 5.], [5., 5.], [5., 20.], [0., 20.]], vec![]);
    let r = c.ok("offset2d", json!({"shapes_sets": [[l]], "round_radius": 1}));
    // five outward corners lose (1 - pi/4) each, the inward one gains the same
    assert_approx!(area(&r[0][0][0]), 175.0 - 4.0 * (1.0 - PI / 4.0), 1e-3);
}

#[test]
fn twist_keeps_volume_and_taper_makes_a_frustum() {
    let mut c = Client::new();
    let m = solid(&mut c, "extrude", json!({"shapes": [shp(rect(-10., -10., 10., 10.), vec![])], "height": 30, "twist": 90}));
    assert_approx!(volume(&m), 400.0 * 30.0, 3e-3); // walls are chords between stations
    let top = m.v.iter().filter(|p| p[2] > 29.9 + m.v.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min));
    let reach = top.map(|p| p[0].abs().max(p[1].abs())).fold(0.0, f64::max);
    assert_approx!(reach, 10.0, 1e-9); // turned a quarter: corners back on the axes' box
    let f = solid(&mut c, "extrude", json!({"shapes": [shp(circle(10.0, 96), vec![])], "height": 10, "scale": 0.5}));
    let (r1, r2) = (10.0, 5.0);
    assert_approx!(volume(&f), PI * 10.0 / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2), 2e-3);
    let ring = shp(rect(-10., -10., 10., 10.), vec![reversed(rect(-4., -4., 4., 4.))]);
    let m = solid(&mut c, "extrude", json!({"shapes": [ring], "height": 20, "twist": -45, "scale": 1.5}));
    assert!(volume(&m) > 0.0);
}

#[test]
fn loft_square_to_circle() {
    let mut c = Client::new();
    let m = solid(&mut c, "loft", json!({"bottom": [shp(rect(-10., -10., 10., 10.), vec![])], "top": [shp(circle(6.0, 96), vec![])], "height": 25}));
    assert_approx!(size(&m)[2], 25.0, 1e-9);
    let z0 = bounds(&m).0[2];
    let reach = m.v.iter().filter(|p| p[2] == z0).map(|p| p[0].abs().max(p[1].abs())).fold(0.0, f64::max);
    assert_approx!(reach, 10.0, 1e-9); // square corners kept
    let holed = shp(rect(0., 0., 9., 9.), vec![reversed(rect(3., 3., 5., 5.))]);
    assert!(c.err("loft", json!({"bottom": [holed], "top": [shp(circle(3.0, 96), vec![])], "height": 5})).contains("without holes"));
}

#[test]
fn sweeps_make_a_mitred_frame_and_a_ring() {
    let mut c = Client::new();
    let m = solid(&mut c, "sweep", json!({"profile": [shp(rect(0., 0., 4., 6.), vec![])], "path": [shp(rect(-20., -20., 20., 20.), vec![])]}));
    assert_approx!(volume(&m), (44.0 * 44.0 - 36.0 * 36.0) * 6.0, 1e-6); // outer 44, inner 36, 6 high
    let s = size(&m);
    assert!((s[0] - 44.0).abs() < 1e-6 && (s[1] - 44.0).abs() < 1e-6 && (s[2] - 6.0).abs() < 1e-6);
    let m = solid(&mut c, "sweep", json!({"profile": [shp(circle(2.0, 32), vec![])], "path": [shp(circle(20.0, 128), vec![])]}));
    assert_approx!(volume(&m), 2.0 * PI * 20.0 * PI * 4.0, 0.01); // a torus
}

fn revolve(c: &mut Client, shapes: Value, dir: [f64; 2], angle: f64, upright: bool) -> Result<Value, String> {
    c.call("revolve", json!({"shapes": shapes, "axis_point": [0, 0], "axis_dir": dir, "angle": angle, "segments": 256, "upright": upright}))
}

fn revolved(c: &mut Client, shapes: Value, angle: f64, expected: f64) -> sidecar::store::Mesh {
    let r = revolve(c, shapes, [0., 1.], angle, true).unwrap();
    assert_eq!(r["health"]["valid"], json!(true));
    let m = mesh_of(&r);
    assert_approx!(volume(&m), expected, 2e-3); // polygonal circles
    m
}

#[test]
fn revolving() {
    let mut c = Client::new();
    let m = revolved(&mut c, json!([shp(rect(0., 0., 5., 20.), vec![])]), 360.0, PI * 25.0 * 20.0); // a cylinder
    assert!(bounds(&m).0[2].abs() < 1e-9 && (bounds(&m).1[2] - 20.0).abs() < 1e-9);
    revolved(&mut c, json!([shp(rect(5., 0., 8., 10.), vec![])]), 360.0, PI * (64.0 - 25.0) * 10.0); // a tube
    // across the axis: x from -3 to 5 folds to r 0..5, a plain cylinder of radius 5
    revolved(&mut c, json!([shp(rect(-3., 0., 5., 10.), vec![])]), 360.0, PI * 25.0 * 10.0);
    let tri = json!([shp(vec![[0., 0.], [6., 0.], [0., 9.]], vec![])]);
    revolved(&mut c, tri.clone(), 360.0, PI * 36.0 * 9.0 / 3.0); // a cone
    revolved(&mut c, tri, 90.0, PI * 36.0 * 9.0 / 3.0 / 4.0); // a quarter turn, with ends
    for angle in [0.0, -10.0, 400.0] {
        assert!(revolve(&mut c, json!([shp(rect(0., 0., 5., 10.), vec![])]), [0., 1.], angle, true).is_err(), "{angle}");
    }
}

#[test]
fn a_ring_with_a_hole_revolved_about_x_lies_down() {
    let mut c = Client::new();
    let shapes = c.ok("shapes2d", json!({"op": "subtract", "a": [shp(rect(0., 2., 10., 8.), vec![])], "b": [[shp(rect(3., 4., 7., 6.), vec![])]]}));
    let r = revolve(&mut c, shapes, [1., 0.], 360.0, false).unwrap();
    let m = mesh_of(&r);
    assert!(diagnose(&m).valid());
    assert_approx!(volume(&m), PI * (64.0 - 4.0) * 10.0 - PI * (36.0 - 16.0) * 4.0, 2e-3); // hole: r 4 to 6
    assert_approx!(bounds(&m).0[2], -8.0, 1e-3); // around a line on the plate
}

#[test]
fn extrude_and_revolve_as_the_editor_asks() {
    let mut c = Client::new();
    let sq = shp(rect(0., 0., 10., 10.), vec![]);
    let merged = c.ok("shapes2d", json!({"op": "union", "a": [sq], "b": [[shp(rect(5., 0., 15., 10.), vec![])]]}));
    assert_eq!(merged.as_array().unwrap().len(), 1);
    let ext = c.ok("extrude", json!({"shapes": merged, "height": 3}));
    assert_eq!(ext["health"]["valid"], json!(true));
    assert_eq!(ext["center"], json!([7.5, 5.0, 1.5]));
    let rev = c.ok("revolve", json!({"shapes": [sq], "axis_point": [0, 0], "axis_dir": [0, 1], "angle": 180}));
    assert_eq!(rev["health"]["valid"], json!(true));
}

#[test]
fn rounded_box_keeps_its_size() {
    let mut c = Client::new();
    for r in [0.0, 2.0, 5.0, 10.0] {
        let m = solid(&mut c, "shape", json!({"kind": "rounded_box", "params": {"x": 30, "y": 20, "z": 20, "radius": r}}));
        let s = size(&m);
        assert!((s[0] - 30.0).abs() < 1e-9 && (s[1] - 20.0).abs() < 1e-9 && (s[2] - 20.0).abs() < 1e-9, "{r}");
        assert!(volume(&m) <= 30.0 * 20.0 * 20.0 + 1e-6);
        if r > 0.0 {
            // Minkowski sum of the inner box and a ball (a polygon ball, so a little less)
            let (x, y, z) = (30.0 - 2.0 * r, 20.0 - 2.0 * r, 20.0 - 2.0 * r);
            let exact = x * y * z + 2.0 * r * (x * y + y * z + x * z) + PI * r * r * (x + y + z) + 4.0 / 3.0 * PI * r.powi(3);
            assert_approx!(volume(&m), exact, 0.02);
        }
    }
}

#[test]
fn tube() {
    let mut c = Client::new();
    let m = solid(&mut c, "shape", json!({"kind": "tube", "params": {"diameter": 20, "wall": 2, "height": 10}}));
    assert_approx!(volume(&m), PI * (100.0 - 64.0) * 10.0, 2e-3);
    assert!(c.err("shape", json!({"kind": "tube", "params": {"diameter": 10, "wall": 5}})).contains("thinner"));
}
