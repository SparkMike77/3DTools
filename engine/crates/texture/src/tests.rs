use crate::*;

fn cube(s: f64) -> (Vec<P3>, Vec<Tri>) {
    let v: Vec<P3> = (0..8).map(|i| [s * (i & 1) as f64, s * ((i >> 1) & 1) as f64, s * ((i >> 2) & 1) as f64]).collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ];
    (v, t)
}

#[test]
fn subdivision_is_crack_free_and_fine_enough() {
    let (v, f) = cube(10.0);
    let (nv, nf, parent) = subdivide(&v, &f, 1.0, None, &mut |_| {});
    assert!(check::diagnose(&nv, &nf, None).valid());
    assert!(nf.iter().all(|t| (0..3).all(|k| norm(sub(nv[t[k] as usize], nv[t[(k + 1) % 3] as usize])) <= 1.0 + 1e-9)));
    assert_eq!(parent.len(), nf.len());
    // only the top refined: the rest stays coarse but closed
    let top: Vec<bool> = f.iter().map(|t| t.iter().all(|&i| v[i as usize][2] > 5.0)).collect();
    let (nv, nf, _) = subdivide(&v, &f, 1.0, Some(&top), &mut |_| {});
    assert!(check::diagnose(&nv, &nf, None).valid());
    assert!(nf.len() < 800);
}

#[test]
fn patterns_repeat_and_stay_in_range() {
    for name in patterns::NAMES {
        let p = patterns::by_name(name).unwrap();
        let per = patterns::period(name) as f64;
        let asp = patterns::aspect(name);
        for i in 0..50 {
            let (u, v) = (i as f64 * 0.173, i as f64 * 0.311);
            let h = p(u, v);
            assert!((-1e-12..=1.0 + 1e-12).contains(&h), "{name} {h}");
            assert!((p(u + per, v) - h).abs() < 1e-9, "{name} along u");
            assert!((p(u, v + per * asp) - h).abs() < 1e-9, "{name} along v");
        }
    }
}

#[test]
fn a_textured_box_stays_closed_with_a_flat_bottom() {
    let (v, f) = cube(20.0);
    let pat = Pattern::named("knurl", false).unwrap();
    let o = Options { size: 4.0, depth: 0.6, detail: None, mapping: "box", rotate: 0.0, smooth_bottom: true,
        smooth_top: false, flat_angle: 30.0, faces: None, region_angle: 30.0 };
    let (nv, nf, log) = texture(&v, &f, &pat, &o, &mut |_| {}).unwrap();
    assert_eq!(log.triangles, nf.len());
    let d = check::diagnose(&nv, &nf, None);
    assert!(d.open_edges == 0 && d.nonmanifold_edges == 0, "{d:?}");
    assert!(nv.iter().all(|p| p[2] > -1e-9)); // nothing pushed through the plate
    let raised = nv.iter().filter(|p| p[0] > 20.0 + 0.1).count();
    assert!(raised > 0);
}
