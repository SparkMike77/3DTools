//! Surface textures (patterns, subdivision, regions, pictures) and head-scan clean-up (rebuild,
//! symmetry plane, mirror, reshape).
mod common;
use common::*;
use serde_json::json;
use sidecar::store::Mesh;
use std::f64::consts::PI;

fn shape(kind: &str) -> Mesh {
    mesh_of(&Client::new().ok("shape", json!({"kind": kind, "params": {}})))
}

// --- textures --------------------------------------------------------------------------------

#[test]
fn patterns_tile_without_seams() {
    let mut rng = Rng::new(3);
    for name in texture::patterns::NAMES {
        let f = texture::patterns::by_name(name).unwrap();
        let (period, aspect) = (texture::patterns::period(name) as f64, texture::patterns::aspect(name));
        let pts: Vec<(f64, f64)> = (0..2000).map(|_| (rng.unit() * 6.0 - 3.0, rng.unit() * 6.0 - 3.0)).collect();
        let h: Vec<f64> = pts.iter().map(|&(u, v)| f(u, v)).collect();
        let (lo, hi) = (h.iter().copied().fold(f64::INFINITY, f64::min), h.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        assert!(lo >= 0.0 && hi <= 1.0 && hi - lo > 0.5, "{name}: it has relief, within 0..1");
        for (&(u, v), &x) in pts.iter().zip(&h) {
            assert!((f(u + period, v) - x).abs() < 1e-9 && (f(u, v + period * aspect) - x).abs() < 1e-9, "{name}");
        }
    }
}

#[test]
fn subdivision_is_crack_free_and_fine_enough() {
    for m in [shape("box"), shape("cylinder"), shape("torus")] {
        let (v, f, parent) = texture::subdivide(&m.v, &m.f, 1.0, None, &mut |_| {});
        let out = Mesh::new(v, f, "");
        assert!(diagnose(&out).valid());
        let longest = out.f.iter().flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3]))).map(|(a, b)| dist(out.v[a as usize], out.v[b as usize])).fold(0.0, f64::max);
        assert!(longest <= 1.0 + 1e-9);
        assert_approx!(volume(&out), volume(&m), 1e-9);
        assert_eq!((*parent.iter().min().unwrap(), *parent.iter().max().unwrap() as usize), (0, m.f.len() - 1));
    }
}

#[test]
fn subdividing_only_some_faces_still_closes() {
    let m = shape("box");
    let active: Vec<bool> = m.f.iter().map(|t| t.iter().map(|&i| m.v[i as usize][2]).fold(f64::INFINITY, f64::min) > -10.0 + 1e-9).collect(); // all but the bottom
    let (v, f, parent) = texture::subdivide(&m.v, &m.f, 1.0, Some(&active), &mut |_| {});
    assert!(diagnose(&Mesh::new(v, f, "")).valid());
    assert!(parent.iter().filter(|&&p| !active[p as usize]).count() < 200); // the bottom only splits along its rim
}

struct Opt {
    size: f64,
    depth: f64,
    mapping: &'static str,
    smooth_bottom: bool,
    faces: Option<Vec<i64>>,
}

impl Default for Opt {
    fn default() -> Self {
        Opt { size: 4.0, depth: 0.6, mapping: "box", smooth_bottom: true, faces: None }
    }
}

fn textured(m: &Mesh, pattern: &texture::Pattern, o: Opt) -> (Mesh, texture::Log) {
    let opts = texture::Options {
        size: o.size,
        depth: o.depth,
        detail: None,
        mapping: o.mapping,
        rotate: 0.0,
        smooth_bottom: o.smooth_bottom,
        smooth_top: false,
        flat_angle: 30.0,
        faces: o.faces.as_deref(),
        region_angle: 30.0,
    };
    let (v, f, log) = texture::texture(&m.v, &m.f, pattern, &opts, &mut |_| {}).unwrap();
    (Mesh::new(v, f, ""), log)
}

fn named(n: &str) -> texture::Pattern {
    texture::Pattern::named(n, false).unwrap()
}

#[test]
fn textured_solids_stay_valid() {
    let cyl = shape("cylinder");
    for name in texture::patterns::NAMES {
        for mapping in ["box", "cylinder"] {
            let (out, _) = textured(&cyl, &named(name), Opt { size: 5.0, depth: 0.5, mapping, ..Default::default() });
            assert!(diagnose(&out).valid(), "{name} {mapping}: {:?}", diagnose(&out));
            let grow = volume(&out) / volume(&cyl);
            assert!(1.0 < grow && grow < 1.2, "{name} {mapping}: raised, never sunk below the surface");
        }
    }
}

#[test]
fn bottom_stays_flat_on_the_plate() {
    let (out, _) = textured(&shape("box"), &named("knurl"), Opt { depth: 0.8, ..Default::default() });
    assert_approx!(bounds(&out).0[2], -10.0, 1e-12);
    let bottom: Vec<[f64; 3]> = out.v.iter().copied().filter(|p| (p[2] + 10.0).abs() < 1e-9).collect();
    assert!(bottom.len() >= 4);
    let span = |k: usize| bottom.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - bottom.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    assert!((span(0) - 20.0).abs() < 1e-9 && (span(1) - 20.0).abs() < 1e-9);
    let (out2, _) = textured(&shape("box"), &named("knurl"), Opt { depth: 0.8, smooth_bottom: false, ..Default::default() });
    assert!(bounds(&out2).0[2] < -10.2);
}

#[test]
fn wrap_has_whole_tiles_around() {
    let cyl = shape("cylinder");
    let (_, log) = textured(&cyl, &named("ribs"), Opt { mapping: "cylinder", ..Default::default() });
    assert_eq!(log.tiles_around, (2.0 * PI * 10.0 / 4.0).round() as usize);
    let (_, log) = textured(&cyl, &named("stone"), Opt { mapping: "cylinder", ..Default::default() });
    assert_eq!(log.tiles_around % 4, 0);
}

#[test]
fn region_stops_at_sharp_edges() {
    let cyl = shape("cylinder");
    let side: Vec<i64> = cyl
        .f
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            let [a, b, c] = t.map(|i| cyl.v[i as usize]);
            let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            n[2].abs() < 1e-9 * n[0].abs().max(n[1].abs())
        })
        .map(|(i, _)| i as i64)
        .collect();
    let sel = texture::region(&cyl.v, &cyl.f, &[side[0]], 30.0).unwrap();
    let got: Vec<i64> = sel.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i as i64).collect();
    assert_eq!(got, side);
    let (out, _) = textured(&cyl, &named("knurl"), Opt { depth: 0.6, smooth_bottom: false, faces: Some(vec![side[0]]), ..Default::default() });
    assert!(diagnose(&out).valid());
    // the caps were left alone
    assert!(out.v.iter().filter(|p| (p[2].abs() - 10.0).abs() < 1e-6).all(|p| (p[2].abs() - 10.0).abs() < 1e-12));
    assert!(texture::region(&cyl.v, &cyl.f, &[1_000_000], 30.0).is_err());
}

#[test]
fn picture_texture() {
    let mut px = vec![0u8; 32 * 32];
    for y in 8..24 {
        for x in 8..24 {
            px[y * 32 + x] = 255;
        }
    }
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 32, 32);
        enc.set_color(png::ColorType::Grayscale);
        enc.write_header().unwrap().write_image_data(&px).unwrap();
    }
    let pattern = texture::Pattern::Picture(texture::patterns::Picture::load(&png_bytes, false, 1024).unwrap());
    let (out, _) = textured(&shape("box"), &pattern, Opt { size: 5.0, depth: 1.0, ..Default::default() });
    assert!(diagnose(&out).valid());
    assert!((bounds(&out).1[0] - 11.0).abs() < 1e-6); // white raised the full depth
}

// --- head scans ------------------------------------------------------------------------------

fn measure(m: &Mesh) -> headscan::Measure {
    headscan::measure(&m.v, &m.f, 7, 90).unwrap()
}

#[test]
fn rebuild_closes_holes_top_and_drops_junk() {
    let h = head();
    let f: Vec<[u32; 3]> = h.f.iter().copied().filter(|t| (15.0..=175.0).contains(&centroid(&h.v, *t)[2])).collect(); // no crown, open below the neck
    let open = Mesh::new(h.v.clone(), f, "");
    let junk = ellipsoid(8.0, 8.0, 8.0, 10, [35.0, 20.0, 90.0]); // a loose bit inside
    let m = combine(&[(&open, [0.; 3]), (&junk, [0.; 3])]);
    assert!(!diagnose(&m).valid());
    let (v, f2, log) = headscan::rebuild(&m.v, &m.f, 2.0, true, 2, None, &mut |_| {}).unwrap();
    let out = Mesh::new(v, f2, "");
    let d = diagnose(&out);
    assert!(d.valid() && d.shells == 1);
    assert!(log.top_filled > 0.1 && log.bottom == "flat");
    let used_min = open.f.iter().flatten().map(|&i| open.v[i as usize][2]).fold(f64::INFINITY, f64::min);
    let zmin = bounds(&out).0[2];
    assert!((zmin - used_min).abs() < 0.01);
    assert!(out.v.iter().filter(|p| p[2] < zmin + 0.01).count() > 50); // a flat base
    let zmax = bounds(&out).1[2];
    assert!(160.0 < zmax && zmax < 192.0); // the crown is closed, not left open
    let ms = measure(&out);
    assert!((ms.breadth - 152.0).abs() < 3.0 && (ms.length - 196.0).abs() < 3.0);
}

#[test]
fn rebuild_keeps_a_good_mesh_close() {
    let h = head();
    let (v, f, log) = headscan::rebuild(&h.v, &h.f, 2.0, true, 2, None, &mut |_| {}).unwrap();
    assert!(log.filled == 0.0 && log.bottom == "closed");
    let out = Mesh::new(v, f, "");
    assert!(diagnose(&out).valid());
    assert_approx!(volume(&out).abs(), volume(&h).abs(), 0.02);
}

#[test]
fn find_middle_recovers_a_turned_shifted_plane() {
    let h = head();
    let (s, c) = 8f64.to_radians().sin_cos();
    let v: Vec<[f64; 3]> = h.v.iter().map(|p| [c * p[0] - s * p[1] + 5.0, s * p[0] + c * p[1] - 3.0, p[2]]).collect();
    let mid = headscan::find_middle(&v, &h.f);
    assert!((mid.angle - 8.0).abs() < 1.0);
    let d = [5.0 - mid.point[0], -3.0 - mid.point[1], -mid.point[2]];
    assert!((d[0] * mid.normal[0] + d[1] * mid.normal[1] + d[2] * mid.normal[2]).abs() < 1.0); // through the centre
    assert!(mid.mismatch < 0.8);
}

#[test]
fn mirror_copies_the_good_side() {
    let h = head();
    let flattened = Mesh::new(h.v.iter().map(|p| [if p[0] > 0.0 { p[0] * 0.85 } else { p[0] }, p[1], p[2]]).collect(), h.f.clone(), "");
    let mut c = Client::new();
    let o = c.put(&flattened);
    let ctr: Vec<f64> = o["center"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let it = item(&o["id"], translate(ctr[0], ctr[1], ctr[2])); // where it was
    let out = mesh_of(&c.ok("head_mirror", json!({"item": it, "point": [0, 0, 0], "normal": [-1, 0, 0]}))); // keep -X
    let d = diagnose(&out);
    assert!(d.valid() && d.shells == 1);
    let (lo, hi) = bounds(&out);
    assert!((hi[0] + lo[0]).abs() < 0.01 && (hi[0] - 76.0).abs() < 0.5, "{lo:?} {hi:?}");
}

#[test]
fn reshape_changes_width_and_keeps_depth() {
    let h = head();
    let ms = measure(&h);
    let wider: Vec<f64> = ms.width.iter().map(|w| w * 1.1).collect();
    let (v, f) = headscan::reshape(&h.v, &h.f, &wider, &ms.depth, 1.05, &mut |_| {}).unwrap();
    let out = Mesh::new(v, f, "");
    assert!(diagnose(&out).valid());
    let after = measure(&out);
    assert_approx!(after.breadth, ms.breadth * 1.1, 0.01);
    assert_approx!(after.length, ms.length, 0.005);
    assert_approx!(after.height, ms.height * 1.05, 0.001);
    let (v, f) = headscan::reshape(&h.v, &h.f, &ms.width, &ms.depth, 1.0, &mut |_| {}).unwrap();
    assert!(v == h.v && f == h.f); // unchanged: a copy
}
