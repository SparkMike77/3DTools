use crate::*;

/// A UV sphere of radius `r` around `c`, open at the bottom below `cut_z` if given.
fn sphere(r: f64, c: P3, nu: usize, nv: usize, cut_z: Option<f64>) -> (Vec<P3>, Vec<Tri>) {
    let mut v = vec![[c[0], c[1], c[2] + r]];
    for i in 1..nv {
        let th = PI * i as f64 / nv as f64;
        for j in 0..nu {
            let ph = 2.0 * PI * j as f64 / nu as f64;
            v.push([c[0] + r * th.sin() * ph.cos(), c[1] + r * th.sin() * ph.sin(), c[2] + r * th.cos()]);
        }
    }
    v.push([c[0], c[1], c[2] - r]);
    let bottom = (v.len() - 1) as u32;
    let at = |i: usize, j: usize| (1 + (i - 1) * nu + j % nu) as u32;
    let mut f = Vec::new();
    for j in 0..nu {
        f.push([0, at(1, j), at(1, j + 1)]);
        f.push([bottom, at(nv - 1, j + 1), at(nv - 1, j)]);
    }
    for i in 1..nv - 1 {
        for j in 0..nu {
            f.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            f.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    if let Some(z) = cut_z {
        f.retain(|t| t.iter().any(|&i| v[i as usize][2] > z));
    }
    (v, f)
}

#[test]
fn rebuild_closes_an_open_scan_flat() {
    let (v, f) = sphere(80.0, [0.0, 0.0, 80.0], 64, 32, Some(30.0));
    let (v2, f2, log) = rebuild(&v, &f, 4.0, true, 2, None, &mut |_| {}).unwrap();
    assert!(check::diagnose(&v2, &f2, None).valid());
    assert_eq!(log.bottom, "flat");
    assert!(log.filled > 0.0);
    let zmin = v2.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!((zmin - v.iter().filter(|p| p[2] > -1.0).map(|p| p[2]).fold(f64::INFINITY, f64::min)).abs() < 1e-6 || zmin >= 0.0);
    assert!(signed_volume(&v2, &f2) > 0.0);
}

#[test]
fn the_middle_of_an_ellipsoid_off_centre_is_found() {
    // narrower across X than along Y: the only mirror plane within 35 degrees of facing X is x = 7
    let (v, f) = sphere(60.0, [0.0, 0.0, 60.0], 64, 32, None);
    let v: Vec<P3> = v.iter().map(|p| [7.0 + 0.7 * p[0], p[1], p[2]]).collect();
    let m = find_middle(&v, &f);
    assert!(m.angle.abs() < 2.0, "{}", m.angle);
    assert!((m.point[0] - 7.0).abs() < 1.0, "{:?}", m.point);
    assert!(m.mismatch < 0.5, "{}", m.mismatch);
}

#[test]
fn measure_and_reshape_a_sphere() {
    let (v, f) = sphere(50.0, [0.0, 0.0, 50.0], 64, 32, None);
    let m = measure(&v, &f, 7, 90).unwrap();
    assert!((m.breadth - 100.0).abs() < 1.0 && (m.length - 100.0).abs() < 1.0);
    let w: Vec<f64> = m.width.iter().map(|x| x * 1.2).collect();
    let (v2, f2) = reshape(&v, &f, &w, &m.depth, 1.0, &mut |_| {}).unwrap();
    let m2 = measure(&v2, &f2, 7, 90).unwrap();
    assert!((m2.breadth / m.breadth - 1.2).abs() < 0.03, "{}", m2.breadth / m.breadth);
    assert!((m2.length / m.length - 1.0).abs() < 0.02);
}

#[test]
fn nelder_mead_finds_a_bowl_minimum() {
    let (x, f) = nelder_mead(&mut |x: &[f64]| (x[0] - 3.0).powi(2) + (x[1] + 1.0).powi(2), &[0.0, 0.0], 1e-6, 1e-10, 400);
    assert!((x[0] - 3.0).abs() < 1e-3 && (x[1] + 1.0).abs() < 1e-3 && f < 1e-6);
}
