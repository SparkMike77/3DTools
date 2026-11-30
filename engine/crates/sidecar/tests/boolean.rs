//! Booleans: exact volumes, operands repaired or trusted, faces almost level lined up, and the
//! progress they report.
mod common;
use common::*;
use serde_json::{json, Value};
use sidecar::boolean::{boolean, snap_flush, Op, RepairOpts};
use sidecar::store::Mesh;
use std::cell::RefCell;

fn run(a: &Mesh, b: &Mesh, op: Op, clean: (bool, bool)) -> Result<Mesh, String> {
    boolean(&[a.clone()], &[b.clone()], op, "", &|_, _| {}, clean, &RepairOpts::default()).map(|(m, _)| m)
}

fn ok(a: &Mesh, b: &Mesh, op: Op) -> Mesh {
    run(a, b, op, (false, false)).unwrap_or_else(|e| panic!("{e}"))
}

/// A primitive from the engine, as the editor adds it (centred on the origin).
fn shape(kind: &str, params: Value) -> Mesh {
    mesh_of(&Client::new().ok("shape", json!({"kind": kind, "params": params})))
}

fn spur_gear() -> Mesh {
    mesh_of(&Client::new().ok("gear", json!({"type": "spur", "params": {}})))
}

fn exact_cases() -> Vec<(&'static str, Mesh, Mesh, Op, f64, usize)> {
    let c = cube(10.0);
    let c5 = moved(&c, [5.; 3]);
    let (bar_a, bar_b) = (boxm(30., 10., 10.), moved(&boxm(10., 30., 14.), [10., -10., -2.]));
    vec![
        ("cubes: union", c.clone(), c5.clone(), Op::Union, 1875.0, 1),
        ("cubes: intersect", c.clone(), c5.clone(), Op::Intersect, 125.0, 1),
        ("cubes: subtract", c.clone(), c5.clone(), Op::Subtract, 875.0, 1),
        ("bars: intersect", bar_a.clone(), bar_b.clone(), Op::Intersect, 1000.0, 1),
        ("bars: A minus B", bar_a.clone(), bar_b.clone(), Op::Subtract, 2000.0, 2), // cut in two
        ("bars: B minus A", bar_b.clone(), bar_a.clone(), Op::Subtract, 3200.0, 1), // B is taller: bridged
        ("hole through a block", cube(20.0), moved(&boxm(4., 4., 40.), [8., 8., -10.]), Op::Subtract, 7680.0, 1),
        ("pocket flush with the top", cube(20.0), moved(&boxm(10., 10., 5.), [5., 5., 15.]), Op::Subtract, 7500.0, 1),
        ("tool sharing four face planes", c.clone(), moved(&c, [5., 0., 0.]), Op::Subtract, 500.0, 1),
        ("tool sitting on top", c.clone(), moved(&c, [0., 0., 10.]), Op::Subtract, 1000.0, 1),
        ("buried tool leaves a cavity", cube(30.0), moved(&c, [10.; 3]), Op::Subtract, 26000.0, 2),
        ("intersect with a buried solid", cube(30.0), moved(&c, [10.; 3]), Op::Intersect, 1000.0, 1),
    ]
}

#[test]
fn boolean_volume_is_exact_repaired_or_trusted() {
    for (name, a, b, op, expected, shells) in exact_cases() {
        for clean in [(false, false), (true, true)] {
            let (out, log) = boolean(&[a.clone()], &[b.clone()], op, "", &|_, _| {}, clean, &RepairOpts::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
            let d = diagnose(&out);
            assert!(d.valid(), "{name}: {d:?}");
            assert_eq!(d.shells, shells, "{name}");
            assert_approx!(volume(&out), expected, 1e-9);
            if let Some(ld) = log.diagnosis {
                // the region-limited check the editor reports agrees with a full one
                assert!(ld.valid() && ld.shells == d.shells, "{name}");
            }
        }
    }
}

#[test]
fn apart_subtract_keeps_a_and_intersect_is_empty() {
    let c = cube(10.0);
    let far = moved(&c, [50.; 3]);
    assert_approx!(volume(&ok(&c, &far, Op::Subtract)), 1000.0, 1e-9);
    assert!(ok(&c, &far, Op::Intersect).f.is_empty());
}

#[test]
fn spheres_intersect_to_a_lens() {
    use std::f64::consts::PI;
    let (r, d) = (20.0, 25.0);
    let s = sphere(r, 96, 192);
    let out = ok(&s, &moved(&s, [d, 0., 0.]), Op::Intersect);
    assert!(diagnose(&out).valid());
    let lens = PI * (4.0 * r + d) * (2.0 * r - d).powi(2) / 12.0;
    let fill = volume(&s) / (4.0 / 3.0 * PI * r.powi(3));
    assert_approx!(volume(&out), lens * fill, 5e-3);
}

#[test]
fn operands_are_repaired_first_even_if_called_clean() {
    for clean in [(false, false), (true, true)] {
        let out = run(&broken_cube(), &moved(&cube(10.0), [5.; 3]), Op::Subtract, clean).unwrap();
        assert!(diagnose(&out).valid());
        assert_approx!(volume(&out), 875.0, 1e-9);
    }
}

// --- faces almost level ----------------------------------------------------------------------

/// `m` with a zero-area face closing a point added part way along its steepest edge, the way
/// some exporters close a T-junction.
fn with_needle(m: &Mesh) -> Mesh {
    let mut f = m.f.clone();
    let mut best = (f64::NEG_INFINITY, 0, 0);
    for t in &f {
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            let dz = (m.v[q as usize][2] - m.v[p as usize][2]).abs();
            if dz > best.0 {
                best = (dz, p, q);
            }
        }
    }
    let (_, p, q) = best;
    let r = m.v.len() as u32;
    let i = f.iter().position(|c| (0..3).any(|k| (c[k], c[(k + 1) % 3]) == (p, q))).unwrap();
    let a = *f[i].iter().find(|&&v| v != p && v != q).unwrap();
    f.splice(i..i + 1, [[p, r, a], [r, q, a]]);
    f.push([p, q, r]);
    let mut v = m.v.clone();
    let (pp, qq) = (m.v[p as usize], m.v[q as usize]);
    v.push(std::array::from_fn(|k| (pp[k] * 3.0 + qq[k]) / 4.0));
    Mesh::new(v, f, m.name.clone())
}

fn bx() -> Mesh {
    shape("box", json!({}))
}

#[test]
fn merge_survives_a_zero_area_face() {
    let a = with_needle(&placed(&bx(), [0.; 3]));
    assert!(diagnose(&a).valid());
    for x in [2.0, -2.0] {
        for y in [2.0, -2.0] {
            // each way, so the cut crosses the faces beside the needle
            let m = ok(&a, &placed(&bx(), [x, y, 3.0]), Op::Union);
            assert!(diagnose(&m).valid());
        }
    }
}

#[test]
fn merge_of_several_almost_level_objects() {
    let (a, b, c) = (placed(&bx(), [0.; 3]), placed(&bx(), [6., 0., 1e-5]), placed(&bx(), [12., 0., -1e-5]));
    let (m, _) = boolean(&[a], &[b, c], Op::Union, "", &|_, _| {}, (false, false), &RepairOpts::default()).unwrap();
    let d = diagnose(&m);
    assert!(d.valid() && d.shells == 1);
}

#[test]
fn removing_a_needle_keeps_the_surface() {
    let a = with_needle(&placed(&bx(), [0.; 3]));
    let (m, log) = sidecar::boolean::repair_mesh(&a, &RepairOpts::default(), &|_| {});
    assert_eq!(log.log.needles_removed, 1);
    assert_eq!(m.f.len(), a.f.len());
    let thinnest = m
        .f
        .iter()
        .map(|t| {
            let [p, q, r] = t.map(|i| m.v[i as usize]);
            let (u, w) = ([q[0] - p[0], q[1] - p[1], q[2] - p[2]], [r[0] - p[0], r[1] - p[1], r[2] - p[2]]);
            dist([u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]], [0.; 3])
        })
        .fold(f64::INFINITY, f64::min);
    assert!(thinnest > 1e-3);
    assert!(diagnose(&m).valid());
    assert_approx!(volume(&m), volume(&a), 1e-12);
}

#[test]
fn merge_with_almost_level_bases() {
    // rounding in the app leaves objects a hair off level: these all failed to merge
    for dz in [1e-9, 4e-7, -1e-3] {
        let (a, b) = (placed(&bx(), [0.; 3]), placed(&shape("cylinder", json!({})), [3.3, 0., dz]));
        let u = ok(&a, &b, Op::Union);
        assert!(diagnose(&u).valid(), "{dz}");
        assert!(bounds(&u).0[2].abs() < 1e-9, "{dz}: no hairline step left");
        let low: Vec<i64> = u.v.iter().filter(|p| p[2] < 0.1).map(|p| (p[2] * 1e9).round() as i64).collect();
        assert!(low.iter().all(|&z| z == low[0]), "{dz}: one level at the bottom");
        assert!(diagnose(&ok(&a, &b, Op::Subtract)).valid(), "{dz}");
    }
}

#[test]
fn boxes_almost_flush_side_by_side() {
    for dx in [1e-7, -1e-4] {
        let m = ok(&placed(&bx(), [0.; 3]), &placed(&bx(), [20.0 + dx, 3., 2.]), Op::Union);
        let d = diagnose(&m);
        assert!(d.valid() && d.shells == 1, "{dx}");
        assert_approx!(volume(&m), 16000.0, 1e-3);
    }
}

#[test]
fn a_face_already_level_stays_put() {
    // A face exactly level with one plane of `a` is not bent onto a neighbouring plane of `a` a
    // hair off and a hair tilted (the laptop stand: rotated copies, many near-level faces).
    let base = placed(&bx(), [0.; 3]);
    let mut plate = placed(&shape("box", json!({"x": 4, "y": 4, "z": 1})), [30., 0., 19.]);
    let top = plate.v.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let t = 5e-5; // radians: tilted under FLUSH_ANGLE, and 3 um higher, under the flush distance
    for p in &mut plate.v {
        if p[2] == top {
            p[2] = 20.003 + t * (p[0] - 30.0);
        }
    }
    let a = combine(&[(&base, [0.; 3]), (&plate, [0.; 3])]);
    let b = placed(&bx(), [5., 5., 0.]); // its top exactly level with the base's
    assert_eq!(snap_flush(&a, &b).v, b.v);
}

#[test]
fn a_real_step_is_kept() {
    let (a, b) = (placed(&bx(), [0.; 3]), placed(&shape("cylinder", json!({})), [3.3, 0., 0.2]));
    assert_approx!(bounds(&snap_flush(&a, &b)).0[2], 0.2, 1e-12);
    let m = ok(&a, &b, Op::Union);
    assert!(diagnose(&m).valid() && bounds(&m).0[2] == 0.0);
}

#[test]
fn only_flush_faces_move() {
    let (a, b) = (placed(&bx(), [0.; 3]), placed(&shape("cylinder", json!({"height": 12})), [3.3, 0., 1e-4]));
    let m = snap_flush(&a, &b);
    assert!(bounds(&m).0[2].abs() < 1e-12);
    assert_approx!(bounds(&m).1[2], bounds(&b).1[2], 1e-12);
    assert!(m.v.iter().zip(&b.v).all(|(p, q)| (p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12));
}

#[test]
fn merge_survives_slivers_in_a_flat_face() {
    let m = ok(&placed(&bx(), [0.; 3]), &placed(&spur_gear(), [-7.0, 0., 0.]), Op::Union);
    assert!(diagnose(&m).valid());
}

#[test]
fn merges_where_unflush_was_needed_are_still_validated() {
    // two boxes resting side by side, overlapping in y, their x = 20 ends flush
    let a = placed(&shape("box", json!({"x": 20, "y": 20, "z": 10})), [10., 10., 0.]);
    let b = placed(&shape("box", json!({"x": 20, "y": 20, "z": 6})), [10., 25., 0.]);
    let out = ok(&a, &b, Op::Union);
    assert!(diagnose(&out).valid());
    assert_approx!(volume(&out), 20. * 20. * 10. + 20. * 15. * 6., 1e-3);
}

/// A 90 x 40 x 3 slab whose underside steps up `h` at y = 20, the way an earlier boolean can leave
/// it: the step's wall is one fan from a far corner up to `n` points along its top edge, so it is
/// all triangles tens of mm long and microns high, and its bottom edge has no points.
fn stepped_slab(h: f64, n: usize, seed: u64) -> Mesh {
    let mut rng = Rng::new(seed);
    let mut xs: Vec<f64> = (0..n).map(|_| 1.0 + 88.0 * rng.unit()).collect();
    xs.sort_by(f64::total_cmp);
    let (mut v, mut f): (Vec<[f64; 3]>, Vec<[u32; 3]>) = (Vec::new(), Vec::new());
    let mut add = |tris: Vec<[u32; 3]>, pts: Vec<[f64; 3]>, out: [f64; 3]| {
        let base = v.len() as u32;
        v.extend(pts);
        let tris: Vec<[u32; 3]> = tris.into_iter().map(|t| t.map(|i| i + base)).collect();
        let [p, q, r] = tris[0].map(|i| v[i as usize]);
        let (u, w) = ([q[0] - p[0], q[1] - p[1], q[2] - p[2]], [r[0] - p[0], r[1] - p[1], r[2] - p[2]]);
        let cr = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let flip = cr[0] * out[0] + cr[1] * out[1] + cr[2] * out[2] <= 0.0;
        f.extend(tris.into_iter().map(|t| if flip { [t[2], t[1], t[0]] } else { t }));
    };
    // a face fanned from a point inside (it must see every edge)
    let face = |add: &mut dyn FnMut(Vec<[u32; 3]>, Vec<[f64; 3]>, [f64; 3]), pts: Vec<[f64; 3]>, out: [f64; 3], centre: Option<[f64; 3]>| {
        let n = pts.len();
        let c = centre.unwrap_or_else(|| std::array::from_fn(|k| pts.iter().map(|p| p[k]).sum::<f64>() / n as f64));
        let tris = (0..n).map(|i| [n as u32, i as u32, ((i + 1) % n) as u32]).collect();
        let mut all = pts;
        all.push(c);
        add(tris, all, out);
    };
    let top: Vec<[f64; 3]> = xs.iter().map(|&x| [x, 20., h]).collect();
    face(&mut add, vec![[0., 0., 0.], [90., 0., 0.], [90., 20., 0.], [0., 20., 0.]], [0., 0., -1.], None);
    let mut wall = vec![[90., 20., 0.], [90., 20., h]];
    wall.extend(top.iter().rev());
    wall.extend([[0., 20., h], [0., 20., 0.]]);
    let wt = (1..wall.len() as u32 - 1).map(|i| [0, i, i + 1]).collect();
    add(wt, wall, [0., 1., 0.]);
    let mut under = vec![[0., 20., h]];
    under.extend(top.iter().copied());
    under.extend([[90., 20., h], [90., 40., h], [0., 40., h]]);
    face(&mut add, under, [0., 0., -1.], None);
    face(&mut add, vec![[0., 0., 3.], [90., 0., 3.], [90., 40., 3.], [0., 40., 3.]], [0., 0., 1.], None);
    face(&mut add, vec![[0., 0., 0.], [90., 0., 0.], [90., 0., 3.], [0., 0., 3.]], [0., -1., 0.], None);
    face(&mut add, vec![[0., 40., h], [90., 40., h], [90., 40., 3.], [0., 40., 3.]], [0., 1., 0.], None);
    for (x, s) in [(0.0, -1.0), (90.0, 1.0)] {
        let pts = vec![[x, 0., 0.], [x, 20., 0.], [x, 20., h], [x, 40., h], [x, 40., 3.], [x, 0., 3.]];
        face(&mut add, pts, [s, 0., 0.], Some([x, 10., 1.5]));
    }
    let (m, _) = sidecar::boolean::repair_mesh(&Mesh::new(v, f, "slab"), &RepairOpts::default(), &|_| {}); // welds the shared corners
    assert!(diagnose(&m).valid());
    m
}

#[test]
fn a_cut_across_a_micron_step_fanned_from_afar() {
    let slab = stepped_slab(0.005, 150, 0);
    let cutter = moved(&shape("box", json!({"x": 2, "y": 30, "z": 5})), [41., 20., 1.5]);
    let m = run(&slab, &cutter, Op::Subtract, (true, true)).unwrap();
    assert!(diagnose(&m).valid());
    // y 5..20 the full 3 mm, y 20..35 above the step
    assert_approx!(volume(&slab) - volume(&m), 2.0 * (15.0 * 3.0 + 15.0 * (3.0 - 0.005)), 1e-9);
}

// --- progress ----------------------------------------------------------------------------------

#[test]
fn span_places_fractions_and_prefixes_details() {
    let got = RefCell::new(Vec::new());
    let outer = |f: f64, d: Option<&str>| got.borrow_mut().push((f, d.map(String::from)));
    let part = sidecar::progress::span(&outer, 0.5, 1.0, "Retry 1 · ");
    part(0.5, Some("cutting"));
    part(1.0, None);
    assert_eq!(*got.borrow(), vec![(0.75, Some("Retry 1 · cutting".to_string())), (1.0, None)]);
}

#[test]
fn a_boolean_reports_its_steps_with_counts() {
    let log = RefCell::new(Vec::new());
    let step = |f: f64, d: Option<&str>| log.borrow_mut().push((f, d.map(String::from)));
    let (a, b) = (placed(&bx(), [0.; 3]), placed(&shape("cylinder", json!({})), [3.3, 0., 0.]));
    boolean(&[a], &[b], Op::Subtract, "", &step, (true, true), &RepairOpts::default()).unwrap();
    let log = log.into_inner();
    let details: Vec<&String> = log.iter().filter_map(|(_, d)| d.as_ref()).collect();
    assert!(details.iter().any(|d| d.starts_with("Cutting") && d.contains("triangles exactly")));
    assert!(details.iter().any(|d| d.starts_with("Result checked")));
    assert!(log.windows(2).all(|w| w[0].0 <= w[1].0)); // nothing retried: only forward
    assert_eq!(log.last().unwrap().0, 1.0);
}

#[test]
fn the_engine_sends_what_it_is_doing() {
    let mut c = Client::new();
    let a = c.ok("shape", json!({"kind": "box", "params": {"x": 10, "y": 10, "z": 10}}));
    let r = c.ok("boolean", json!({"op": "subtract", "a": [item(&a["id"], translate(5., 5., 5.))], "b": [item(&a["id"], translate(10., 10., 10.))]}));
    assert!(r["health"]["valid"].as_bool().unwrap());
    assert_approx!(volume(&mesh_of(&r)), 875.0, 1e-6);
    assert!(c.progress().iter().any(|(_, d)| d.is_some()));
}

// --- the user's repair settings ----------------------------------------------------------------

#[test]
fn repair_before_a_boolean_or_a_cut_can_be_switched_off() {
    let off = RepairOpts { before_boolean: false, before_cut: false, ..RepairOpts::default() };
    let tool = moved(&cube(10.0), [5.; 3]);
    for clean in [(false, false), (true, true)] {
        let e = boolean(&[broken_cube()], &[tool.clone()], Op::Subtract, "", &|_, _| {}, clean, &off).map(|_| ()).unwrap_err();
        assert!(e.contains("switched off in Repair settings"), "{e}");
    }
    // clean solids do not need it
    let (out, _) = boolean(&[cube(10.0)], &[tool], Op::Subtract, "", &|_, _| {}, (false, false), &off).unwrap();
    assert_approx!(volume(&out), 875.0, 1e-9);
    let open = Mesh::new(cube(10.0).v, cube(10.0).f[2..].to_vec(), "open");
    let e = sidecar::boolean::cut(&open, [5.; 3], [0., 0., 1.], &off, &|_| {}).map(|_| ()).unwrap_err();
    assert!(e.0.contains("switched off in Repair settings"), "{}", e.0);
}

#[test]
fn repair_settings_come_with_the_request() {
    let mut c = Client::new();
    let m = holey_sphere(1);
    let id = c.put(&m)["id"].clone();
    // filling the holes moves the surface: refused under a tight limit, the mesh left as it was
    let e = c.err("repair", json!({"id": id, "repair": {"max_deviation": 1e-6}}));
    assert!(e.contains("allowed in Repair settings") && e.contains("nothing was changed"), "{e}");
    let r = c.ok("repair", json!({"id": id, "repair": {"max_deviation": null, "coarse_weld": false}}));
    assert_eq!(r["health"]["valid"], json!(true));
    for bad in [json!({"coarse_weld_steps": 0}), json!({"flatten_passes": 2.5}), json!({"weld": -1}), json!(3)] {
        c.err("repair", json!({"id": id, "repair": bad}));
    }
}

#[test]
fn an_unmerged_repair_says_why() {
    // two cubes overlapping, merged under a limit too tight for any merge to meet
    let a = cube(10.0);
    let b = moved(&cube(10.0), [5.; 3]);
    let both = Mesh::new(
        a.v.iter().chain(&b.v).copied().collect(),
        a.f.iter().copied().chain(b.f.iter().map(|t| t.map(|i| i + a.v.len() as u32))).collect(),
        "both",
    );
    let mut c = Client::new();
    let id = c.put(&both)["id"].clone();
    let r = c.ok("repair", json!({"id": id, "repair": {"max_deviation": 1e-9, "coarse_weld": false, "flatten": false}}));
    assert_eq!(r["merge_abandoned"], json!(true));
    let why = r["merge_reasons"].as_str().unwrap();
    assert!(why.contains("more than the 1e-09 mm allowed") && why.contains("switched off"), "{why}");
    let r = c.ok("repair", json!({"id": id, "repair": {"max_deviation": 1e-9}}));
    let why = r["merge_reasons"].as_str().unwrap();
    assert!(why.contains("allowed in Repair settings") && why.contains("retr"), "{why}");
    // and a boolean that had to repair says the same
    let opts = RepairOpts { max_deviation: Some(1e-9), ..RepairOpts::default() };
    let e = boolean(&[both], &[moved(&cube(4.0), [1.; 3])], Op::Subtract, "", &|_, _| {}, (false, false), &opts).map(|_| ()).unwrap_err();
    assert!(e.contains("could not be repaired into a clean solid: merging would move the surface"), "{e}");
}
