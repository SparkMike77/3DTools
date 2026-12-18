use crate::*;

fn cube(at: P3, s: f64) -> (Vec<P3>, Vec<Tri>) {
    let v: Vec<P3> = (0..8).map(|i| [at[0] + s * (i & 1) as f64, at[1] + s * ((i >> 1) & 1) as f64, at[2] + s * ((i >> 2) & 1) as f64]).collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ];
    (v, t)
}

#[test]
fn a_clean_cube_is_left_alone() {
    let (v, f) = cube([0.0; 3], 1.0);
    let r = repair(&v, &f, None, true, &mut |_| {});
    assert_eq!(r.log, Log::default());
    assert_eq!(r.triangles.len(), 12);
    assert!((signed_volume(&r.vertices, &r.triangles) - 1.0).abs() < 1e-12);
}

#[test]
fn holes_flips_and_inside_out() {
    let (v, mut f) = cube([0.0; 3], 1.0);
    f.remove(3); // a hole
    f[0] = [f[0][2], f[0][1], f[0][0]]; // a flipped face
    let f: Vec<Tri> = f.iter().map(|t| [t[2], t[1], t[0]]).collect(); // the whole thing inside out
    let r = repair(&v, &f, None, true, &mut |_| {});
    assert_eq!(r.log.holes_filled, 1);
    assert_eq!(r.log.faces_flipped, 1);
    assert_eq!(r.log.shells_turned_outward, 1);
    assert!(check::diagnose(&r.vertices, &r.triangles, None).valid());
    assert!((signed_volume(&r.vertices, &r.triangles) - 1.0).abs() < 1e-12);
}

#[test]
fn a_cavity_stays_a_cavity_and_overlaps_merge() {
    let (mut v, mut f) = cube([0.0; 3], 3.0);
    let (vi, fi) = cube([1.0; 3], 1.0);
    let off = v.len() as u32;
    v.extend(vi);
    f.extend(fi.iter().map(|t| [t[2] + off, t[1] + off, t[0] + off])); // inward: a cavity
    let r = repair(&v, &f, None, true, &mut |_| {});
    assert!((signed_volume(&r.vertices, &r.triangles) - 26.0).abs() < 1e-9);
    // two overlapping cubes become one solid
    let (mut v, mut f) = cube([0.0; 3], 2.0);
    let (vb, fb) = cube([1.0; 3], 2.0);
    let off = v.len() as u32;
    v.extend(vb);
    f.extend(fb.iter().map(|t| t.map(|i| i + off)));
    let r = repair(&v, &f, None, true, &mut |_| {});
    assert!(r.merged);
    assert!((signed_volume(&r.vertices, &r.triangles) - 15.0).abs() < 1e-9);
    assert!(check::diagnose(&r.vertices, &r.triangles, None).valid());
}

#[test]
fn duplicates_and_double_walls() {
    let f = vec![[0, 1, 2], [1, 2, 0], [2, 1, 0], [3, 4, 5], [5, 3, 4], [6, 7, 8]];
    let (out, n) = topology::drop_duplicates(&f);
    // 0-1-2 twice one way and once the other: one copy stays; 3-4-5 twice the same way: one stays
    assert_eq!(out, vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]]);
    assert_eq!(n, 3);
}

#[test]
fn faces_around_a_crowded_edge_pair_by_angle() {
    // four fins on the z axis at 0, 90, 180 and 270 degrees, each a closed-ish wedge pair:
    // pairing neighbours keeps opposite fins apart
    let v: Vec<P3> = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.5], [0.0, 1.0, 0.5], [-1.0, 0.0, 0.5], [0.0, -1.0, 0.5]];
    let f: Vec<Tri> = vec![[0, 1, 2], [1, 0, 3], [0, 1, 4], [1, 0, 5]];
    let (_, orig, n) = topology::make_manifold(&v, &f);
    assert_eq!(n, 1);
    // the edge is split into two copies: two pairs of fins
    assert_eq!(orig.len(), 6 + 2);
}

fn layered() -> (Vec<P3>, Vec<Tri>) {
    // A slab, and a block standing out of its side whose floor wobbles a hair (+-1 um) about the
    // slab's floor: the two floors cross each other at a shallow angle.
    let slab = |lo: P3, hi: P3, wobble: [f64; 4]| {
        let (v, f) = cube([0.0; 3], 1.0);
        let v: Vec<P3> = v
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let q: P3 = std::array::from_fn(|k| lo[k] + p[k] * (hi[k] - lo[k]));
                if p[2] == 0.0 { [q[0], q[1], q[2] + wobble[i & 3]] } else { q }
            })
            .collect();
        (v, f)
    };
    let (mut v, mut f) = slab([0.0, 0.0, 0.0], [10.0, 10.0, 1.0], [0.0; 4]);
    let (vb, fb) = slab([5.0, 2.0, 0.0], [15.0, 8.0, 0.5], [0.001, -0.001, -0.0005, 0.0008]);
    let off = v.len() as u32;
    v.extend(vb);
    f.extend(fb.iter().map(|t| t.map(|i| i + off)));

    (v, f)
}

#[test]
fn layers_a_hair_apart_are_laid_onto_one_plane() {
    let (v, f) = layered();
    let d = diagonal(&v);
    let (lv, lf, n) = layers::flatten_layers(&v, &f, (layers::LAYER_REL * d).min(layers::LAYER_MAX), 1e-6 * d);
    assert!(n > 0);
    // every floor corner exactly on the slab's floor (welding renumbers them), nothing else moved
    assert_eq!(lv.len(), 16);
    for q in &lv {
        if q[2].abs() <= 0.001 {
            assert_eq!(q[2], 0.0, "{q:?}");
        }
        assert!(v.iter().any(|p| p[0] == q[0] && p[1] == q[1] && (p[2] == q[2] || p[2].abs() <= 0.001)), "{q:?}");
    }
    let r = repair(&lv, &lf, None, true, &mut |_| {});
    assert!(r.merged && check::diagnose(&r.vertices, &r.triangles, None).valid());
    assert!((signed_volume(&r.vertices, &r.triangles) - (100.0 + 5.0 * 6.0 * 0.5)).abs() < 1e-9);
    // and repair gets there by itself
    let r = repair(&v, &f, None, true, &mut |_| {});
    assert!(r.merged && check::diagnose(&r.vertices, &r.triangles, None).valid(), "{:?}", r.log);
}

#[test]
fn retry_ladders() {
    let close = |a: Vec<f64>, b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-12 * y.abs().max(1.0));
    assert!(close(ladder(1.0, 100.0, 4, false), &[10f64.sqrt(), 10.0, 1000f64.sqrt(), 100.0]));
    assert!(close(ladder(1.0, 100.0, 3, true), &[1.0, 10.0, 100.0]));
    assert!(close(ladder(1.0, 100.0, 1, true), &[1.0]));
    assert!(close(ladder(1.0, 100.0, 1, false), &[100.0]));
    assert!(close(ladder(5.0, 1.0, 3, false), &[5.0]));
    assert!(ladder(1.0, 2.0, 0, true).is_empty());
}

#[test]
fn retries_can_be_switched_off_and_results_refused() {
    let (v, f) = layered();
    // no retries: its pieces are each clean solids, so Manifold joins them, with no retry needed
    let off = Settings { coarse_weld: false, flatten: false, ..Settings::default() };
    let r = repair_with(&v, &f, &off, true, &mut |_| {}, &|_, _| true);
    assert!(r.merged && r.retries == 0 && check::diagnose(&r.vertices, &r.triangles, None).valid(), "{:?}", r.log);
    // refusing every result: nothing merged however hard it tries
    let r = repair_with(&v, &f, &Settings::default(), true, &mut |_| {}, &|_, _| false);
    assert!(!r.merged && r.log.merges_abandoned == 1);
    assert!(r.refused > 0 && r.retries > 0, "{} {}", r.refused, r.retries);
}
