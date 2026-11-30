//! Repairing broken meshes, and simplifying clean ones.
mod common;
use common::*;
use serde_json::json;
use sidecar::store::Mesh;

fn repair(m: &Mesh) -> (Mesh, repair::Log) {
    let r = repair::repair(&m.v, &m.f, None, true, &mut |_| {});
    (Mesh::new(r.vertices, r.triangles, ""), r.log)
}

fn hollow_cube() -> Mesh {
    combine(&[(&cube(30.0), [0.; 3]), (&inverted(&cube(10.0)), [10.; 3])])
}

#[test]
fn broken_fixtures_are_flagged_then_fixed() {
    for m in [broken_cube(), inverted(&cube(10.0)), holey_sphere(1), holey_sphere(2), bowtie()] {
        assert!(!diagnose(&m).valid(), "{}", m.name);
        let (fixed, _) = repair(&m);
        assert!(diagnose(&fixed).valid(), "{}: {:?}", m.name, diagnose(&fixed));
        assert!(volume(&fixed) > 0.0, "{}", m.name);
    }
}

#[test]
fn clean_meshes_are_left_alone() {
    for m in [cube(10.0), sphere(20.0, 64, 128)] {
        let (fixed, log) = repair(&m);
        assert_eq!(log, repair::Log::default(), "{}", m.name);
        assert_eq!(fixed.f.len(), m.f.len());
        assert_approx!(volume(&fixed), volume(&m), 1e-6);
    }
}

#[test]
fn cavity_is_preserved() {
    let (fixed, log) = repair(&hollow_cube());
    assert_eq!(log, repair::Log::default());
    assert_approx!(volume(&fixed), 26000.0, 1e-9);
}

#[test]
fn inside_out_hollow_cube_keeps_its_cavity() {
    let (fixed, log) = repair(&inverted(&hollow_cube()));
    assert_eq!(log.shells_turned_outward, 2);
    assert_approx!(volume(&fixed), 26000.0, 1e-9);
}

#[test]
fn unwelded_noisy_soup_is_welded_not_patched() {
    let s = sphere(20.0, 32, 48);
    let mut rng = Rng::new(0);
    let v: Vec<[f64; 3]> = s.f.iter().flatten().map(|&i| s.v[i as usize].map(|x| x + (rng.unit() - 0.5) * 2e-7)).collect();
    let f = (0..s.f.len() as u32).map(|k| [3 * k, 3 * k + 1, 3 * k + 2]).collect();
    let (fixed, log) = repair(&Mesh::new(v, f, ""));
    assert_eq!(log.holes_filled, 0);
    assert_eq!(fixed.f.len(), s.f.len());
    assert!(diagnose(&fixed).valid());
}

#[test]
fn large_hole() {
    for segments in [300, 512] {
        // minimum-weight triangulation, then the fan fallback
        let s = sphere(20.0, 64, segments);
        let holed = Mesh::new(s.v.clone(), s.f.iter().copied().filter(|t| !t.contains(&0)).collect(), "");
        let (fixed, log) = repair(&holed);
        assert_eq!(log.holes_filled, 1);
        assert!(diagnose(&fixed).valid());
    }
}

#[test]
fn fin_is_removed_as_debris() {
    let (fixed, log) = repair(&bowtie());
    assert_eq!(log.debris_shells_removed, 1);
    assert_eq!(fixed.f.len(), 24);
}

// --- simplify --------------------------------------------------------------------------------

fn simplify(m: &Mesh, target: usize, max_error: Option<f64>) -> (Mesh, simplify::Log) {
    let (v, f, log) = simplify::simplify(&m.v, &m.f, target, max_error, &mut |_| {});
    (Mesh::new(v, f, ""), log)
}

fn radius_range(m: &Mesh) -> (f64, f64) {
    let r: Vec<f64> = m.f.iter().flatten().map(|&i| dist(m.v[i as usize], [0.; 3])).collect();
    (r.iter().copied().fold(f64::INFINITY, f64::min), r.iter().copied().fold(0.0, f64::max))
}

#[test]
fn sphere_keeps_its_shape() {
    for (target, tol) in [(8000, 0.02), (1000, 0.15), (100, 1.0)] {
        let (m, log) = simplify(&sphere(20.0, 64, 128), target, None);
        assert_eq!(m.f.len(), target);
        assert_eq!(log.stopped, "target");
        let (lo, hi) = radius_range(&m);
        assert!(20.0 - tol < lo && hi < 20.0 + tol, "{target}: {lo} .. {hi}");
        assert!(diagnose(&m).valid());
    }
}

#[test]
fn ratio_and_an_already_small_mesh() {
    let mut c = Client::new();
    let s = c.put(&sphere(20.0, 64, 128));
    let r = c.ok("simplify", json!({"id": s["id"], "ratio": 0.25}));
    assert_eq!(r["triangles_count"], 16128 / 4);
    let (m, log) = simplify(&cube(10.0), 100, None); // nothing to take away
    assert_eq!((m.f.len(), log.collapses), (12, 0));
}

#[test]
fn max_error_stops_early() {
    let (m, log) = simplify(&sphere(20.0, 64, 128), 162, Some(0.05));
    assert_eq!(log.stopped, "max error");
    assert!(log.max_error <= 0.05);
    assert!(m.f.len() > 161);
    assert!(diagnose(&m).valid());
}

#[test]
fn box_corners_and_faces_survive() {
    // a sphere's triangulation pushed onto a cube: flat faces, sharp edges and corners
    let s = sphere(20.0, 48, 96);
    let v = s.v.iter().map(|p| {
        let m = p.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        p.map(|x| x / m * 10.0)
    });
    let (m, _) = simplify(&Mesh::new(v.collect(), s.f.clone(), ""), 200, None);
    assert_eq!(m.f.len(), 200);
    let (lo, hi) = bounds(&m);
    for k in 0..3 {
        assert!((lo[k] + 10.0).abs() < 0.05 && (hi[k] - 10.0).abs() < 0.05);
    }
    assert!(diagnose(&m).valid());
}

#[test]
fn open_boundary_stays_in_place() {
    let s = sphere(20.0, 64, 128);
    let upper = Mesh::new(s.v.clone(), s.f.iter().copied().filter(|t| centroid(&s.v, *t)[2] > 0.0).collect(), "");
    let (m, _) = simplify(&upper, 500, None);
    assert!(bounds(&m).0[2].abs() < 1e-3); // held by a weighted plane, not pinned
    let d = diagnose(&m);
    assert_eq!((d.nonmanifold_edges, d.nonmanifold_vertices, d.flipped_edges), (0, 0, 0));
}
