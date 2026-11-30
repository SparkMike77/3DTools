//! Repair merging overlapping solids into one: the exact union, every time.
mod common;
use common::*;
use sidecar::store::Mesh;

fn repair(m: &Mesh, merge: bool) -> (Mesh, repair::Log) {
    let r = repair::repair(&m.v, &m.f, None, merge, &mut |_| {});
    (Mesh::new(r.vertices, r.triangles, ""), r.log)
}

fn exact_cases() -> Vec<(&'static str, Mesh, f64)> {
    let c = cube(10.0);
    vec![
        ("overlapping cubes", combine(&[(&c, [0.; 3]), (&c, [5.; 3])]), 1875.0),
        ("cross of bars", combine(&[(&boxm(30., 10., 10.), [0.; 3]), (&boxm(10., 30., 14.), [10., -10., -2.])]), 6200.0),
        ("cross sharing face planes", combine(&[(&boxm(30., 10., 10.), [0.; 3]), (&boxm(10., 30., 10.), [10., -10., 0.])]), 5000.0),
        ("stacked, identical contact face", combine(&[(&c, [0.; 3]), (&c, [0., 0., 10.])]), 2000.0),
        ("small box on a big one", combine(&[(&cube(20.0), [0.; 3]), (&c, [5., 5., 20.])]), 9000.0),
        ("side by side, partial contact", combine(&[(&c, [0.; 3]), (&c, [10., 4., 3.])]), 2000.0),
        ("cubes sharing four face planes", combine(&[(&c, [0.; 3]), (&c, [5., 0., 0.])]), 1500.0),
        ("solid buried in a solid", combine(&[(&cube(30.0), [0.; 3]), (&c, [10.; 3])]), 27000.0),
        ("inside-out cube overlapping a cube", combine(&[(&c, [0.; 3]), (&inverted(&c), [5.; 3])]), 1875.0),
        (
            "bar through a hollow cube's wall",
            combine(&[(&cube(30.0), [0.; 3]), (&inverted(&c), [10.; 3]), (&boxm(40., 4., 4.), [-5., 13., 13.])]),
            26320.0,
        ),
    ]
}

#[test]
fn merge_gives_exact_union() {
    for (name, mesh, expected) in exact_cases() {
        let d0 = diagnose(&mesh); // resting on each other is touching to the exact check
        assert!(d0.self_intersections > 0 || d0.touching > 0 || name.starts_with("stacked") || name.starts_with("solid buried"), "{name}");
        let (fixed, log) = repair(&mesh, true);
        assert_eq!(log.merges_abandoned, 0, "{name}");
        // Stacked cubes are one shell once welded: nothing to join.
        assert_eq!(log.overlapping_shells_joined > 0 || log.intersecting_pairs_resolved > 0, !name.contains("stacked"), "{name}");
        let d = diagnose(&fixed);
        assert!(d.valid(), "{name}: {d:?}");
        assert!(d.shells == 1 || name.starts_with("bar through"), "{name}"); // a cavity stays a shell of its own
        assert_approx!(volume(&fixed), expected, 1e-9);
    }
}

#[test]
fn overlapping_spheres_match_the_lens_formula() {
    use std::f64::consts::PI;
    let (r, d) = (20.0, 25.0);
    let s = sphere(r, 96, 192);
    let (fixed, _) = repair(&combine(&[(&s, [0.; 3]), (&s, [d, 0., 0.])]), true);
    assert!(diagnose(&fixed).valid());
    // the exact union of two spheres, scaled by how much the polygonal sphere under-fills a true one
    let lens = PI * (4.0 * r + d) * (2.0 * r - d).powi(2) / 12.0;
    let fill = volume(&s) / (4.0 / 3.0 * PI * r.powi(3));
    assert_approx!(volume(&fixed), (2.0 * 4.0 / 3.0 * PI * r.powi(3) - lens) * fill, 2e-3);
}

#[test]
fn three_spheres_with_triple_points() {
    let s = sphere(20.0, 24, 48);
    let (fixed, log) = repair(&combine(&[(&s, [0.; 3]), (&s, [25., 0.3, 0.2]), (&s, [12., 20., 0.1])]), true);
    assert_eq!(log.merges_abandoned, 0);
    let d = diagnose(&fixed);
    assert!(d.valid() && d.shells == 1);
    assert_approx!(volume(&fixed), 81714.0, 5e-3); // Monte Carlo reference
}

#[test]
fn float32_stl_round_trip() {
    let dir = tmpdir("merge-f32");
    let s = sphere(20.0, 32, 64);
    write_stl(&dir.join("two.stl"), &[&combine(&[(&s, [0.; 3]), (&s, [25., 0.3, 0.2])])]);
    let (fixed, log) = repair(&read_mesh(&dir.join("two.stl"))[0], true);
    assert!(log.merges_abandoned == 0 && diagnose(&fixed).valid());
}

#[test]
fn no_merge_leaves_overlaps() {
    let c = cube(10.0);
    let (fixed, log) = repair(&combine(&[(&c, [0.; 3]), (&c, [5.; 3])]), false);
    assert_eq!(log.intersecting_pairs_resolved, 0);
    assert!(diagnose(&fixed).self_intersections > 0);
}

#[test]
fn clean_closed_mesh_has_no_intersections() {
    assert_eq!(diagnose(&sphere(20.0, 128, 256)).self_intersections, 0);
}

// Solids that touch exactly: faces in common planes, an edge lying across another face, corners
// landing on edges. Each case once failed (merge abandoned, or a wrong solid accepted).
fn boxes(specs: &[([f64; 3], [f64; 3])]) -> Mesh {
    let parts: Vec<Mesh> = specs.iter().map(|(_, s)| boxm(s[0], s[1], s[2])).collect();
    let placed: Vec<(&Mesh, [f64; 3])> = parts.iter().zip(specs).map(|(m, (lo, _))| (m, *lo)).collect();
    combine(&placed)
}

#[test]
fn merge_of_touching_solids_is_exact() {
    let cases = [
        ("box on box sharing two side planes", boxes(&[([0., 1., 4.], [2., 3., 1.]), ([0., 1., 3.], [3., 2., 1.])]), 12.0),
        ("three boxes meeting at one corner", boxes(&[([3., 2., 4.], [2., 2., 2.]), ([4., 0., 3.], [2., 4., 1.]), ([2., 0., 2.], [3., 4., 2.])]), 36.0),
        ("corner touching a face in a shared plane", boxes(&[([3., 6., 1.], [4., 2., 4.]), ([2., 6., 3.], [4., 1., 4.]), ([0., 2., 4.], [3., 4., 2.])]), 66.0),
        ("box overlapping another's top edge", boxes(&[([4., 3., 2.], [2., 3., 4.]), ([4., 4., 5.], [3., 3., 1.])]), 29.0),
        ("staircase of touching boxes", boxes(&[([2., 5., 3.], [2., 3., 3.]), ([3., 4., 3.], [3., 2., 3.]), ([3., 5., 1.], [2., 3., 2.])]), 45.0),
    ];
    for (name, mesh, expected) in cases {
        let (fixed, log) = repair(&mesh, true);
        assert_eq!(log.merges_abandoned, 0, "{name}");
        let d = diagnose(&fixed);
        assert!(d.valid(), "{name}: {d:?}");
        assert!((volume(&fixed) - expected).abs() < 1e-9, "{name}: {}", volume(&fixed));
    }
}

#[test]
fn corner_on_another_outline_merges() {
    // Two prisms whose outlines overlap, one's corner lying exactly on the other's edge (as in
    // font glyphs with overlapping contours): that edge-on-face contact must cut the face.
    let a = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
    let b = [[5., 5.], [10., 7.], [14., 12.], [6., 14.]]; // (10, 7) lies on a's right edge
    let prism = |r: &[[f64; 2]]| {
        let n = r.len() as u32;
        let mut v: Vec<[f64; 3]> = r.iter().map(|p| [p[0], p[1], 0.0]).collect();
        v.extend(r.iter().map(|p| [p[0], p[1], 2.0]));
        let mut f = Vec::new();
        for k in 1..n - 1 {
            f.push([0, k + 1, k]);
            f.push([n, n + k, n + k + 1]);
        }
        for i in 0..n {
            let j = (i + 1) % n;
            f.push([i, j, j + n]);
            f.push([i, j + n, i + n]);
        }
        Mesh::new(v, f, "")
    };
    let (fixed, log) = repair(&combine(&[(&prism(&a), [0.; 3]), (&prism(&b), [0.; 3])]), true);
    assert!(log.merges_abandoned == 0 && diagnose(&fixed).valid());
    let ring = |r: &[[f64; 2]]| r.iter().map(|p| flat::to_grid(*p)).collect::<flat::Ring>();
    let area = |r: &flat::Ring| {
        let p: Vec<[f64; 2]> = r.iter().map(|q| flat::from_grid(*q)).collect();
        (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
    };
    let union: f64 = flat::fill(&[ring(&a), ring(&b)], flat::Fill::NonZero).iter().flat_map(|s| s.iter().map(area)).sum();
    assert_approx!(volume(&fixed), union * 2.0, 1e-6); // the 2D fill rounds to 1 nm
}
