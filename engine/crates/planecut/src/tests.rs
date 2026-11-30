use crate::*;

fn cube(s: f64) -> (Vec<P3>, Vec<Tri>) {
    let v: Vec<P3> = (0..8).map(|i| [s * (i & 1) as f64, s * ((i >> 1) & 1) as f64, s * ((i >> 2) & 1) as f64]).collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ];
    (v, t)
}

fn volume(h: &Half) -> f64 {
    h.triangles.iter().map(|t| {
        let [a, b, c] = t.map(|i| h.vertices[i as usize]);
        dot(a, cross(b, c))
    }).sum::<f64>() / 6.0
}

#[test]
fn a_cube_cut_across_and_on_the_slant() {
    let (v, f) = cube(2.0);
    for (point, n, va) in [
        ([1.0, 1.0, 0.5], [0.0, 0.0, 1.0], 6.0),
        ([1.0, 1.0, 1.0], unit([1.0, 1.0, 1.0]), 4.0),
        ([0.0, 0.0, 0.0], unit([1.0, -1.0, 0.0]), 4.0), // through two edges and four corners
    ] {
        let c = cut_clean(&v, &f, point, n, 2.0 * 3f64.sqrt()).unwrap().unwrap();
        assert_eq!(c.loops, 1);
        assert!((volume(&c.above) - va).abs() < 1e-9, "{}", volume(&c.above));
        assert!((volume(&c.below) - (8.0 - va)).abs() < 1e-9);
        for h in [&c.above, &c.below] {
            assert!(check::diagnose(&h.vertices, &h.triangles, None).valid());
        }
    }
    // a plane past the solid misses it
    assert!(cut_clean(&v, &f, [0.0, 0.0, 5.0], [0.0, 0.0, 1.0], 3.4).unwrap().is_none());
    // an open box does not cut cleanly
    assert!(cut_clean(&v, &f[2..], [1.0, 1.0, 1.0], [0.0, 0.0, 1.0], 3.4).is_err());
}
