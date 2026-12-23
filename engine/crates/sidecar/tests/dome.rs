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

/// The parts' names and how many of each (the "x N" in a name; 1 without).
fn counted(parts: &[sidecar::store::Mesh], kind: &str) -> usize {
    parts.iter().filter(|m| m.name.starts_with(kind)).map(|m| m.name.rsplit_once(" x ").map(|(_, n)| n.parse::<usize>().unwrap()).unwrap_or(1)).sum()
}

fn check_flat(parts: &[sidecar::store::Mesh], what: &str) {
    for m in parts {
        assert!(diagnose(m).valid(), "{what} {}: {:?}", m.name, diagnose(m));
        let (lo, _) = bbox(m);
        assert!(lo[2].abs() < 1e-6, "{what} {}: bottom at {}", m.name, lo[2]);
        let on = m.v.iter().filter(|p| p[2].abs() < 1e-6).count();
        assert!(on >= 3, "{what} {}: only {on} points on the plate", m.name);
    }
    // laid out apart: no two boxes overlap
    let boxes: Vec<_> = parts.iter().map(bbox).collect();
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let (a, b) = (&boxes[i], &boxes[j]);
            let apart = (0..2).any(|k| a.1[k] < b.0[k] + 1e-6 || b.1[k] < a.0[k] + 1e-6);
            assert!(apart, "{what}: {} and {} overlap", parts[i].name, parts[j].name);
        }
    }
}

#[test]
fn dome_parts_lie_flat_and_add_up_to_the_dome() {
    let mut c = Client::new();
    let mk = |c: &mut Client, p: serde_json::Value| -> Vec<sidecar::store::Mesh> {
        let t = std::time::Instant::now();
        let r = c.ok("make", json!({"maker": "geodesic_dome", "params": p}));
        let parts: Vec<_> = r.as_array().unwrap().iter().map(mesh_of).collect();
        eprintln!("{p}: {} parts in {:.2}s", parts.len(), t.elapsed().as_secs_f64());
        parts
    };
    // 2V half, solid: 65 struts (A x 30, B x 35), 26 hubs, 40 panels, one of each type
    let p = mk(&mut c, json!({"frequency": 2, "faces": "solid", "made_as": "types"}));
    check_flat(&p, "2V types");
    let names: Vec<&str> = p.iter().map(|m| m.name.as_str()).collect();
    eprintln!("{names:?}");
    assert!(names.contains(&"Strut A x 30") && names.contains(&"Strut B x 35"), "{names:?}");
    assert_eq!((counted(&p, "Strut"), counted(&p, "Hub"), counted(&p, "Panel")), (65, 26, 40));
    // a strut and the two stubs it glues to span the chord between hub centres
    let a = p.iter().find(|m| m.name.starts_with("Strut A")).unwrap();
    let (lo, hi) = bbox(a);
    let stub = 1.6 * 3.0 / 2.0 + 3.0;
    assert!((hi[0] - lo[0] + 2.0 * stub - 0.54653 * 75.0).abs() < 0.01, "strut A {}", hi[0] - lo[0]);
    assert!((hi[1] - lo[1] - 3.0).abs() < 1e-6 && (hi[2] - lo[2] - 3.0).abs() < 1e-6);

    // every part, open frame with the base ring: one object each
    let p = mk(&mut c, json!({"frequency": 2, "made_as": "every", "base_ring": true}));
    check_flat(&p, "2V every");
    assert_eq!(p.len(), 65 + 26 + 1);
    assert_eq!(p.iter().filter(|m| m.name == "Base ring").count(), 1);

    // square struts carry their letter; panels their number; still clean
    let p = mk(&mut c, json!({"frequency": 3, "fraction": "5/8", "faces": "solid", "strut_shape": "square", "strut": 4, "diameter": 300, "made_as": "types"}));
    check_flat(&p, "3V square labelled");
    assert_eq!(counted(&p, "Strut"), dome::lines(300.0, 3, 0.625).unwrap().edges.len());
    let plain = mk(&mut c, json!({"frequency": 3, "fraction": "5/8", "faces": "solid", "strut_shape": "square", "strut": 4, "diameter": 300, "made_as": "types", "labels": false}));
    let tris = |v: &[sidecar::store::Mesh]| v.iter().map(|m| m.f.len()).sum::<usize>();
    assert!(tris(&p) > tris(&plain) + 100, "the letters add detail: {} vs {}", tris(&p), tris(&plain));

    // a full 3V sphere, every part, and 4V refused as too many objects
    let p = mk(&mut c, json!({"frequency": 3, "fraction": "full", "made_as": "every", "diameter": 300}));
    assert_eq!(p.len(), 270 + 92);
    let e = c.err("make", json!({"maker": "geodesic_dome", "params": {"frequency": 4, "fraction": "full", "faces": "solid", "made_as": "every", "diameter": 300}}));
    assert!(e.contains("too many"), "{e}");
    // struts too short for the hubs: said plainly
    let e = c.err("make", json!({"maker": "geodesic_dome", "params": {"frequency": 6, "diameter": 60, "made_as": "types"}}));
    assert!(e.contains("too short"), "{e}");

    // the base ring in one piece
    let p = mk(&mut c, json!({"frequency": 3, "base_ring": true}));
    assert_eq!(p.len(), 1);
    assert!(diagnose(&p[0]).valid());
}

#[test]
fn dome_joints_fit_with_their_clearance() {
    let fit = |p: serde_json::Value| -> serde_json::Map<String, serde_json::Value> {
        let t = std::time::Instant::now();
        let r = makers::dome_fit(p.as_object().unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        eprintln!("{p}: {r} in {:.2}s", t.elapsed().as_secs_f64());
        r.as_object().unwrap().clone()
    };
    let nothing = |r: &serde_json::Map<String, serde_json::Value>, k: &str, what: &str| {
        let v = r[k].as_f64().unwrap();
        assert!(v < 1e-3, "{what}: {k} overlaps {v} mm^3");
    };
    let base = json!({"frequency": 2, "diameter": 300, "strut": 5, "faces": "solid", "panel_at": "outer", "made_as": "types"});
    let with = |extra: serde_json::Value| {
        let mut p = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    // sockets: the strut sits in its socket, still fits grown almost to the clearance, not past it;
    // the lock pin's holes line up; screw tabs clear the frame and the next panel, screw holes line up
    let r = fit(with(json!({"joint": "socket", "lock_pin": true, "panel_joint": "tabs"})));
    for k in ["hub_strut", "tight", "pin", "panel_frame", "panel_panel", "screw"] {
        nothing(&r, k, "sockets + tabs");
    }
    assert!(r["loose"].as_f64().unwrap() > 0.01, "sockets: a strut wider than the clearance should not fit: {r:?}");
    // snap-in: seated in the groove it is clear; without the groove the ridge holds it
    let r = fit(with(json!({"joint": "snap", "panel_joint": "pegs", "panel_at": "inner"})));
    for k in ["hub_strut", "panel_frame", "panel_panel"] {
        nothing(&r, k, "snap + pegs");
    }
    assert!(r["no_groove"].as_f64().unwrap() > 0.01, "snap: the ridge should catch a strut without its groove: {r:?}");
    // bolted plates: the flat ends lie on the plate and the bolt holes line up
    let r = fit(with(json!({"joint": "plate", "panel_joint": "tabs"})));
    for k in ["hub_strut", "bolt", "panel_frame", "panel_panel", "screw"] {
        nothing(&r, k, "plates + tabs");
    }
    // every joint fits at other frequencies too, panels outside and inside
    for freq in [3, 4] {
        for (joint, pj, at) in [("socket", "tabs", "outer"), ("snap", "pegs", "inner"), ("plate", "tabs", "inner"), ("glue", "glue", "middle")] {
            let r = fit(with(json!({"frequency": freq, "diameter": 500, "joint": joint, "panel_joint": pj, "panel_at": at})));
            for (k, v) in &r {
                if !["loose", "no_groove"].contains(&k.as_str()) {
                    assert!(v.as_f64().unwrap() < 1e-3, "{freq}V {joint} {pj} {at}: {k} overlaps {v}");
                }
            }
        }
    }
    // glued (phase 2) panels on the struts no longer sit inside them
    let r = fit(with(json!({"joint": "glue"})));
    nothing(&r, "panel_frame", "glue outer");
    // what can't be made is said plainly
    let e = makers::dome_fit(with(json!({"panel_joint": "tabs", "panel_at": "middle"})).as_object().unwrap()).unwrap_err();
    assert!(e.contains("Outside or Inside"), "{e}");
    let e = makers::dome_fit(with(json!({"joint": "plate", "strut": 2})).as_object().unwrap()).unwrap_err();
    assert!(e.contains("too thin"), "{e}");
}

#[test]
fn dome_connector_parts_are_clean_and_flat() {
    let mut c = Client::new();
    for p in [
        json!({"frequency": 2, "diameter": 300, "strut": 5, "joint": "socket", "lock_pin": true, "made_as": "types"}),
        json!({"frequency": 3, "diameter": 400, "strut": 5, "joint": "snap", "strut_shape": "square", "made_as": "types"}),
        json!({"frequency": 2, "diameter": 300, "strut": 5, "joint": "plate", "faces": "solid", "panel_at": "outer", "panel_joint": "tabs", "made_as": "types"}),
        json!({"frequency": 2, "diameter": 300, "strut": 5, "joint": "socket", "faces": "solid", "panel_at": "inner", "panel_joint": "pegs", "made_as": "every"}),
    ] {
        let t = std::time::Instant::now();
        let r = c.ok("make", json!({"maker": "geodesic_dome", "params": p}));
        let parts: Vec<_> = r.as_array().unwrap().iter().map(mesh_of).collect();
        eprintln!("{p}: {} parts in {:.2}s: {:?}", parts.len(), t.elapsed().as_secs_f64(), parts.iter().take(12).map(|m| m.name.as_str()).collect::<Vec<_>>());
        check_flat(&parts, &p.to_string());
        let d = dome::lines(p["diameter"].as_f64().unwrap(), p["frequency"].as_u64().unwrap() as usize, 0.5).unwrap();
        assert_eq!(counted(&parts, "Strut"), d.edges.len(), "{p}");
        assert_eq!(counted(&parts, "Hub"), d.v.len(), "{p}");
    }
}




#[test]
fn real_size_domes_print_hubs_and_give_a_cut_list() {
    let mut c = Client::new();
    let cut = |p: serde_json::Value| makers::dome_cut_list(p.as_object().unwrap());
    // a 3 m greenhouse on 22 mm dowel in socket hubs
    let p = json!({"diameter": 3000, "frequency": 2, "strut": 22, "struts": "dowel", "joint": "socket", "made_as": "types"});
    let r = cut(p.clone()).unwrap();
    eprintln!("{r}");
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|x| x["tag"].as_str().unwrap()).collect::<Vec<_>>(), ["A", "B"]);
    assert_eq!(rows.iter().map(|x| x["count"].as_u64().unwrap()).collect::<Vec<_>>(), [30, 35]);
    let a = &rows[0];
    assert!((a["between_hubs"].as_f64().unwrap() - 0.54653 * 1500.0).abs() < 0.5, "{a}");
    let len = a["length"].as_f64().unwrap();
    assert!(len < a["between_hubs"].as_f64().unwrap() - 22.0 && len > 0.85 * a["between_hubs"].as_f64().unwrap(), "{a}");
    let total: f64 = rows.iter().map(|x| x["length"].as_f64().unwrap() * x["count"].as_f64().unwrap()).sum();
    assert!((r["total"].as_f64().unwrap() - total).abs() < 1e-6);
    // only the hubs are printed, clean and flat
    let parts: Vec<_> = c.ok("make", json!({"maker": "geodesic_dome", "params": p})).as_array().unwrap().iter().map(mesh_of).collect();
    assert!(parts.iter().all(|m| m.name.starts_with("Hub")), "{:?}", parts.iter().map(|m| &m.name).collect::<Vec<_>>());
    assert_eq!(counted(&parts, "Hub"), 26);
    check_flat(&parts, "dowel hubs");
    // the stock fits its socket: the fit check with the dowel's width
    let f = makers::dome_fit(json!({"diameter": 3000, "frequency": 2, "strut": 22, "struts": "dowel", "joint": "socket", "made_as": "types"}).as_object().unwrap()).unwrap();
    assert!(f["hub_strut"].as_f64().unwrap() < 1e-3 && f["loose"].as_f64().unwrap() > 0.01, "{f}");

    // conduit: plate hubs, flattened and bent ends, bolt holes; struts split if their bends differ
    let p = json!({"diameter": 6000, "frequency": 3, "fraction": "5/8", "strut": 23.4, "struts": "conduit", "made_as": "types"});
    let r = cut(p.clone()).unwrap();
    for row in r["rows"].as_array().unwrap() {
        assert!(row["flatten"].as_f64().unwrap() > 23.4 && row["bend"].as_array().unwrap().len() == 2, "{row}");
        let hole = row["bolt_hole"]["dia"].as_f64().unwrap();
        assert!((7.0..10.5).contains(&hole), "{row}");
    }
    let parts: Vec<_> = c.ok("make", json!({"maker": "geodesic_dome", "params": p})).as_array().unwrap().iter().map(mesh_of).collect();
    check_flat(&parts, "conduit plates");
    assert!(parts.iter().all(|m| m.name.starts_with("Hub")));

    // timber with solid faces: panels cut from sheet, or printed when asked
    let p = json!({"diameter": 2000, "frequency": 2, "strut": 30, "struts": "timber", "joint": "glue", "faces": "solid", "made_as": "types"});
    let r = cut(p.clone()).unwrap();
    let panels = r["panels"].as_array().unwrap();
    assert_eq!(panels.iter().map(|x| x["count"].as_u64().unwrap()).sum::<u64>(), 40);
    assert!(panels.iter().all(|x| x["sides"].as_array().unwrap().iter().all(|s| s.as_f64().unwrap() > 300.0)), "{panels:?}");
    let parts = c.ok("make", json!({"maker": "geodesic_dome", "params": p.clone()}));
    assert!(parts.as_array().unwrap().iter().all(|m| m["name"].as_str().unwrap().starts_with("Hub")));
    let mut q = p.clone();
    q["print_panels"] = json!(true);
    let parts = c.ok("make", json!({"maker": "geodesic_dome", "params": q}));
    assert!(parts.as_array().unwrap().iter().any(|m| m["name"].as_str().unwrap().starts_with("Panel")));
    // one piece is a full-size preview
    let mut q = p.clone();
    q["made_as"] = json!("one");
    let one = c.ok("make", json!({"maker": "geodesic_dome", "params": q}));
    assert_eq!(one.as_array().unwrap().len(), 1);

    // refused plainly: timber on bolted plates, printed struts have no cut list
    let e = cut(json!({"diameter": 2000, "strut": 30, "struts": "timber", "joint": "plate"})).unwrap_err();
    assert!(e.contains("conduit"), "{e}");
    assert_eq!(cut(json!({})).unwrap()["stock"], json!("printed"));
}

#[test]
fn dome_summary_says_what_it_is_and_warns() {
    let sum = |p: serde_json::Value| makers::dome_summary(p.as_object().unwrap()).unwrap();
    let s = sum(json!({}));
    eprintln!("{s}");
    assert_eq!(s["struts"].as_array().unwrap().iter().map(|x| x["count"].as_u64().unwrap()).sum::<u64>(), 65);
    assert_eq!(s["hubs"].as_array().unwrap().iter().map(|x| x["count"].as_u64().unwrap()).sum::<u64>(), 26);
    assert!(s["warnings"].as_array().unwrap().is_empty(), "{s}");
    let s = sum(json!({"strut": 1.0}));
    assert!(s["warnings"][0].as_str().unwrap().contains("thinner"), "{s}");
    let s = sum(json!({"strut": 1.5, "diameter": 300, "made_as": "types"}));
    assert!(s["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("bend")), "{s}");
    // a base that had to be levelled is said
    let mut found = false;
    for freq in 2..=6 {
        for frac in ["3/8", "1/2", "5/8"] {
            let d = dome::lines(150.0, freq, dome::fraction_of(frac)).unwrap();
            let s = sum(json!({"frequency": freq, "fraction": frac}));
            let warned = s["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("level base"));
            assert_eq!(warned, d.levelled > 0.01, "{freq}V {frac}: levelled {} but warned {warned}", d.levelled);
            found |= warned;
        }
    }
    assert!(found, "no dome needed levelling");
}
