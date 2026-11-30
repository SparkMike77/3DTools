use crate::*;

/// A UV sphere: closed, curved everywhere.
fn sphere(nu: usize, nv: usize) -> (Vec<P3>, Vec<Tri>) {
    let mut v = vec![[0.0, 0.0, 1.0]];
    for i in 1..nv {
        let th = std::f64::consts::PI * i as f64 / nv as f64;
        for j in 0..nu {
            let ph = 2.0 * std::f64::consts::PI * j as f64 / nu as f64;
            v.push([th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()]);
        }
    }
    v.push([0.0, 0.0, -1.0]);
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
    (v, f)
}

fn volume(v: &[P3], f: &[Tri]) -> f64 {
    f.iter().map(|t| dot(v[t[0] as usize], cross(v[t[1] as usize], v[t[2] as usize]))).sum::<f64>() / 6.0
}

#[test]
fn a_sphere_halves_and_stays_a_sound_sphere() {
    let (v, f) = sphere(48, 24);
    let before = volume(&v, &f);
    let (v2, f2, log) = simplify(&v, &f, f.len() / 4, None, &mut |_| {});
    assert_eq!(log.stopped, "target");
    assert!(f2.len() <= f.len() / 4 && f2.len() >= f.len() / 4 - 2, "{}", f2.len());
    assert!(check::diagnose(&v2, &f2, None).valid());
    assert!((volume(&v2, &f2) - before).abs() < 0.02 * before);
    // every vertex still on (near) the sphere
    assert!(v2.iter().all(|p| (norm(*p) - 1.0).abs() < 0.03));
}

#[test]
fn a_flat_grid_with_an_open_edge_keeps_its_outline() {
    // a 10 x 10 grid of squares: open all round
    let n = 11;
    let v: Vec<P3> = (0..n * n).map(|k| [(k % n) as f64, (k / n) as f64, 0.0]).collect();
    let mut f = Vec::new();
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let a = (y * n + x) as u32;
            f.push([a, a + 1, a + n as u32 + 1]);
            f.push([a, a + n as u32 + 1, a + n as u32]);
        }
    }
    let (v2, f2, log) = simplify(&v, &f, 8, None, &mut |_| {});
    assert!(f2.len() < 50, "{} {:?}", f2.len(), log);
    // the corners are still there, and nothing left the square
    for c in [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0]] {
        assert!(v2.iter().any(|p| (p[0] - c[0]).abs() < 1e-9 && (p[1] - c[1]).abs() < 1e-9), "{c:?}");
    }
    assert!(v2.iter().all(|p| p[0] > -1e-9 && p[0] < 10.0 + 1e-9 && p[1] > -1e-9 && p[1] < 10.0 + 1e-9 && p[2].abs() < 1e-9));
    let area: f64 = f2.iter().map(|t| 0.5 * norm(cross(sub(v2[t[1] as usize], v2[t[0] as usize]), sub(v2[t[2] as usize], v2[t[0] as usize])))).sum();
    assert!((area - 100.0).abs() < 1e-6, "{area}");
}

#[test]
fn max_error_stops_early() {
    let (v, f) = sphere(48, 24);
    let (_, f2, log) = simplify(&v, &f, 8, Some(1e-3), &mut |_| {});
    assert_eq!(log.stopped, "max error");
    assert!(log.max_error <= 1e-3);
    assert!(f2.len() > 8);
}
