//! Geodesic domes (docs/geodesic-domes): the published strut and hub counts and chord factors,
//! a level base at every fraction, and clean one-piece solids standing on the plate.
mod common;
use common::*;
use makers::dome;
use serde_json::json;

fn bbox(m: &sidecar::store::Mesh) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &m.v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

#[test]
fn domes_match_the_published_counts_and_chord_factors() {
    // radius 1: lengths are chord factors
    let d = dome::lines(2.0, 2, 0.5).unwrap();
    let (types, _) = d.strut_types();
    assert_eq!((d.edges.len(), d.v.len(), d.faces.len()), (65, 26, 40));
    assert_eq!(types.len(), 2, "{types:?}");
    assert!((types[0].0 - 0.54653).abs() < 1e-4 && types[0].1 == 30, "{types:?}");
    assert!((types[1].0 - 0.61803).abs() < 1e-4 && types[1].1 == 35, "{types:?}");
    assert_eq!(d.levelled, 0.0);

    let d = dome::lines(2.0, 4, 0.5).unwrap();
    assert_eq!((d.edges.len(), d.v.len(), d.faces.len()), (250, 91, 160));
    assert_eq!(d.strut_types().0.len(), 6);
    assert_eq!(d.levelled, 0.0);

    let d = dome::lines(2.0, 3, 1.0).unwrap();
    let (types, _) = d.strut_types();
    assert_eq!((d.edges.len(), d.v.len(), d.faces.len()), (270, 92, 180));
    for (got, want) in types.iter().zip([0.34862, 0.40355, 0.41241]) {
        assert!((got.0 - want).abs() < 1e-4, "{types:?}");
    }
}

#[test]
fn every_dome_has_a_level_base() {
    for freq in 1..=6 {
        for frac in [0.375, 0.5, 0.625, 1.0] {
            if freq == 1 && frac != 1.0 { continue; }
            let d = dome::lines(200.0, freq, frac).unwrap();
            let low = d.v.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
            assert!(low.abs() < 1e-9, "{freq}V {frac}: lowest point {low}");
            for &i in &d.base {
                assert!(d.v[i as usize][2].abs() < 1e-9, "{freq}V {frac}: base point off level");
            }
            if frac < 1.0 {
                assert!(d.base.len() >= 3, "{freq}V {frac}");
                // the dome keeps roughly the fraction asked for
                let (_, h) = d.footprint();
                assert!((h / 200.0 - frac).abs() < 0.2, "{freq}V {frac}: height {h}");
            }
            // every face has three distinct edges and every edge is in one or two faces
            let mut uses = std::collections::HashMap::new();
            for t in &d.faces {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            assert!(uses.values().all(|&n| n == 1 || n == 2));
            assert_eq!(uses.len(), d.edges.len());
        }
    }
}

#[test]
fn one_piece_domes_are_clean_solids_on_the_plate() {
    let mut c = Client::new();
    for params in [
        json!({}),
        json!({"frequency": 3, "fraction": "5/8"}),
        json!({"frequency": 4, "fraction": "3/8", "strut_shape": "square"}),
        json!({"frequency": 2, "faces": "solid"}),
        json!({"frequency": 3, "faces": "solid", "panel_at": "outer", "fraction": "full"}),
        json!({"frequency": 1, "faces": "solid", "panel_at": "inner"}),
        json!({"frequency": 6, "faces": "solid", "diameter": 300}),
        json!({"frequency": 8, "fraction": "full", "diameter": 300}),
    ] {
        let t = std::time::Instant::now();
        let r = c.ok("make", json!({"maker": "geodesic_dome", "params": params}));
        let parts: Vec<_> = r.as_array().unwrap().iter().map(mesh_of).collect();
        assert_eq!(parts.len(), 1);
        let m = &parts[0];
        assert!(diagnose(m).valid(), "{params}: {:?}", diagnose(m));
        let (lo, hi) = bbox(m);
        assert!(lo[2].abs() < 1e-6, "{params}: bottom at {}", lo[2]);
        // a real flat to stand on: many points on the plate
        let on = m.v.iter().filter(|p| p[2].abs() < 1e-6).count();
        assert!(on >= 6, "{params}: {on} points on the plate");
        let r = params["diameter"].as_f64().unwrap_or(150.0) / 2.0;
        assert!(hi[0] > 0.8 * r && hi[0] < 1.07 * r, "{params}: {hi:?}");
        eprintln!("{params}: {} triangles in {:.2}s", m.f.len(), t.elapsed().as_secs_f64());
    }
}

#[test]
fn chosen_faces_switch_and_line_up_with_the_dome() {
    let mut c = Client::new();
    let info = c.ok("dome_faces", json!({"params": {"frequency": 2}}));
    assert_eq!(info["key"], json!("2:1/2"));
    assert_eq!(info["count"], json!(40));
    assert!(info["solid"].as_array().unwrap().iter().all(|s| s == &json!(false)));
    let rows: Vec<u64> = info["rows"].as_array().unwrap().iter().map(|r| r.as_u64().unwrap()).collect();
    let mut distinct = rows.clone();
    distinct.sort();
    distinct.dedup();
    assert!(distinct.len() >= 2 && distinct.len() <= 4, "{distinct:?}");
    // the bottom row is a whole band: 10 up and 10 down triangles
    assert_eq!(rows.iter().filter(|&&r| r == 0).count(), 20, "{rows:?}");

    // two faces switched: solid there, and only for the frequency and fraction they were chosen for
    let flip = json!({"frequency": 2, "flip": "0, 7", "flip_for": "2:1/2"});
    let info = c.ok("dome_faces", json!({"params": flip}));
    let solid: Vec<usize> = info["solid"].as_array().unwrap().iter().enumerate().filter(|(_, s)| s == &&json!(true)).map(|(i, _)| i).collect();
    assert_eq!(solid, vec![0, 7]);
    let other = c.ok("dome_faces", json!({"params": {"frequency": 3, "flip": "0, 7", "flip_for": "2:1/2"}}));
    assert!(other["solid"].as_array().unwrap().iter().all(|s| s == &json!(false)));

    // the face corners sit on the made dome's struts
    let r = c.ok("make", json!({"maker": "geodesic_dome", "params": flip}));
    let m = mesh_of(&r[0]);
    assert!(diagnose(&m).valid());
    let (lo, hi) = bbox(&m);
    let corners: Vec<f64> = info["corners"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let cz: Vec<f64> = corners.chunks(3).map(|p| p[2]).collect();
    let (czlo, czhi) = (cz.iter().cloned().fold(f64::MAX, f64::min), cz.iter().cloned().fold(f64::MIN, f64::max));
    // lines run through the struts' middles: within half a strut (plus the hub) of the solid's top and bottom
    assert!(czlo - lo[2] > 0.5 && czlo - lo[2] < 2.5, "{czlo} vs {}", lo[2]);
    assert!(hi[2] - czhi > 0.5 && hi[2] - czhi < 3.0, "{czhi} vs {}", hi[2]);
    // and the solid faces made it heavier than the open frame
    let open = c.ok("make", json!({"maker": "geodesic_dome", "params": {"frequency": 2}}));
    assert!(volume(&m) > volume(&mesh_of(&open[0])) + 100.0);
}
