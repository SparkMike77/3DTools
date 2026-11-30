use fixedhash::HashMap;

use super::*;

/// An axis-aligned box, outward facing.
fn cube(lo: P3, hi: P3) -> (Vec<P3>, Vec<[u32; 3]>) {
    let v: Vec<P3> = (0..8)
        .map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }])
        .collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], // z lo
        [4, 5, 6], [5, 7, 6], // z hi
        [0, 1, 4], [1, 5, 4], // y lo
        [2, 6, 3], [3, 6, 7], // y hi
        [0, 4, 2], [2, 4, 6], // x lo
        [1, 3, 5], [3, 7, 5], // x hi
    ];
    (v, t)
}

/// A cube turned about an arbitrary axis, so no face is axis-aligned.
fn turned(lo: P3, hi: P3, angle: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    let (v, t) = cube(lo, hi);
    let (s, c) = angle.sin_cos();
    let v = v
        .into_iter()
        .map(|p| {
            let (x, y) = (p[0] * c - p[1] * s, p[0] * s + p[1] * c);
            let (y, z) = (y * c - p[2] * s, y * s + p[2] * c);
            [x, y, z]
        })
        .collect();
    (v, t)
}

fn join(parts: &[(Vec<P3>, Vec<[u32; 3]>)]) -> (Vec<P3>, Vec<[u32; 3]>, Vec<u8>) {
    let (mut v, mut t, mut l) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (pv, pt)) in parts.iter().enumerate() {
        let n = v.len() as u32;
        v.extend(pv);
        t.extend(pt.iter().map(|x| x.map(|k| k + n)));
        l.extend(std::iter::repeat_n(i.min(1) as u8, pt.len()));
    }
    (v, t, l)
}

fn volume(o: &Output) -> f64 {
    o.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| o.vertices[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        })
        .sum()
}

/// Every edge used exactly once in each direction: closed and consistently oriented.
fn closed(o: &Output) -> bool {
    let mut uses: HashMap<(u32, u32), i32> = HashMap::default();
    for t in &o.triangles {
        for k in 0..3 {
            *uses.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    uses.iter().all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
}

fn check(parts: &[(Vec<P3>, Vec<[u32; 3]>)], op: Op, expected: f64) {
    let (v, t, l) = join(parts);
    let o = run(&v, &t, &l, op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
    assert!(closed(&o), "{op:?}: result is not closed");
    let vol = volume(&o);
    assert!((vol - expected).abs() <= 1e-9 * expected.abs().max(1.0), "{op:?}: volume {vol}, expected {expected}");
}

#[test]
fn overlapping_cubes() {
    let a = cube([0.0; 3], [10.0; 3]);
    let b = cube([5.0, 5.0, 5.0], [15.0, 15.0, 15.0]);
    check(&[a.clone(), b.clone()], Op::Union, 1875.0);
    check(&[a.clone(), b.clone()], Op::Intersect, 125.0);
    check(&[a.clone(), b.clone()], Op::Subtract, 875.0);
    check(&[a, b], Op::Resolve, 1875.0);
}

#[test]
fn faces_in_the_same_plane() {
    // shares four face planes with the first cube: the case tolerance engines get wrong
    let a = cube([0.0; 3], [10.0; 3]);
    let b = cube([5.0, 0.0, 0.0], [15.0, 10.0, 10.0]);
    check(&[a.clone(), b.clone()], Op::Union, 1500.0);
    check(&[a.clone(), b.clone()], Op::Intersect, 500.0);
    check(&[a, b], Op::Subtract, 500.0);
}

#[test]
fn stacked_and_side_by_side_contact() {
    let a = cube([0.0; 3], [10.0; 3]);
    check(&[a.clone(), cube([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], Op::Union, 2000.0);
    check(&[a.clone(), cube([10.0, 4.0, 3.0], [20.0, 14.0, 13.0])], Op::Union, 2000.0);
    check(&[a.clone(), cube([10.0, 4.0, 3.0], [20.0, 14.0, 13.0])], Op::Subtract, 1000.0);
}

#[test]
fn flush_bottoms_and_through_holes() {
    let plate = cube([0.0; 3], [20.0, 20.0, 2.0]);
    // a cutter flush with the plate's bottom and top: a hole, not a skin
    check(&[plate.clone(), cube([5.0, 5.0, 0.0], [10.0, 10.0, 2.0])], Op::Subtract, 800.0 - 50.0);
    check(&[plate.clone(), cube([5.0, 5.0, -1.0], [10.0, 10.0, 3.0])], Op::Subtract, 750.0);
    // a pocket from the top
    check(&[plate, cube([5.0, 5.0, 1.0], [10.0, 10.0, 5.0])], Op::Subtract, 775.0);
}

#[test]
fn nested_and_apart() {
    let a = cube([0.0; 3], [30.0; 3]);
    check(&[a.clone(), cube([10.0; 3], [20.0; 3])], Op::Union, 27000.0);
    check(&[a.clone(), cube([10.0; 3], [20.0; 3])], Op::Subtract, 26000.0);
    check(&[a, cube([40.0; 3], [50.0; 3])], Op::Union, 28000.0);
}

#[test]
fn turned_cubes_volume_is_conserved() {
    // no axis-aligned faces: every crossing is a constructed point
    let a = turned([-5.0; 3], [5.0; 3], 0.3);
    let b = turned([-2.0, -2.0, -2.0], [8.0, 8.0, 8.0], 0.71);
    let (v, t, l) = join(&[a.clone(), b.clone()]);
    let u = run(&v, &t, &l, Op::Union).unwrap();
    let i = run(&v, &t, &l, Op::Intersect).unwrap();
    let s = run(&v, &t, &l, Op::Subtract).unwrap();
    for o in [&u, &i, &s] {
        assert!(closed(o));
    }
    // |A u B| + |A n B| = |A| + |B|, and |A - B| = |A| - |A n B|
    assert!((volume(&u) + volume(&i) - 2000.0).abs() < 1e-8, "{} {}", volume(&u), volume(&i));
    assert!((volume(&s) + volume(&i) - 1000.0).abs() < 1e-8);
}

#[test]
fn resolve_merges_a_mesh_overlapping_itself() {
    let (v, t, _) = join(&[cube([0.0; 3], [10.0; 3]), cube([5.0; 3], [15.0; 3]), cube([12.0; 3], [20.0; 3])]);
    let o = run(&v, &t, &[], Op::Resolve).unwrap();
    assert!(closed(&o));
    // 1000 + 1000 + 512 - 125 (a n b) - 27 (b n c)
    assert!((volume(&o) - 2360.0).abs() < 1e-9);
}

#[test]
fn a_cut_passing_beside_a_vertex_keeps_it() {
    // c has three triangles round it and the cut (y = 1) crosses all three without touching c:
    // rebuilding the cleared region from its outline alone would drop c.
    let v: Vec<P3> = vec![
        [-10.0, -10.0, 0.0], [10.0, -10.0, 0.0], [0.0, 10.0, 0.0], // the face
        [0.0, 0.0, 0.0], [0.0, -1.0, 0.0], [-1.0, 2.0, 0.0], [1.0, 2.0, 0.0], // c, w0, w1, w2
        [-3.0, 1.0, 0.0], [3.0, 1.0, 0.0], // the cut
    ];
    let (welded, faces, mut store) = mesh::build(&v, &[[0, 1, 2]], &[0], 1);
    let cut_plane = exact::Plane::along(welded[7], welded[8], &faces[0].plane.n);
    // the points go in in an order that leaves c with exactly three triangles
    let pts = [4, 5, 6, 3, 7, 8];
    for order in [pts.to_vec(), vec![3, 4, 5, 6, 7, 8], vec![7, 8, 3, 6, 5, 4]] {
        let tris = triangulate::cut(&mut store, &faces[0], &order, &[(7, 8, cut_plane.clone())]).unwrap();
        let used: fixedhash::HashSet<u32> = tris.iter().flatten().copied().collect();
        assert!((0..9).all(|k| used.contains(&k)), "a point was dropped: {tris:?}");
        let area: f64 = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| welded[i as usize]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
            })
            .sum();
        assert_eq!(area, 200.0);
        assert!(tris.iter().all(|t| {
            let [a, b, c] = t.map(|i| welded[i as usize]);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0
        }));
        // the cut is made of edges: 7 - (crossings of nothing) - 8 split where points lie on it
        let has = |a: u32, b: u32| tris.iter().any(|t| (0..3).any(|k| (t[k], t[(k + 1) % 3]) == (a, b) || (t[k], t[(k + 1) % 3]) == (b, a)));
        assert!(has(7, 8), "the cut is not an edge");
    }
}

#[test]
fn an_operand_of_several_overlapping_meshes() {
    // A = two overlapping cubes (one operand), B = a cube cutting through both
    let (v, t, _) = join(&[cube([0.0; 3], [10.0; 3]), cube([5.0, 0.0, 0.0], [15.0, 10.0, 10.0]), cube([-1.0, 4.0, 4.0], [16.0, 6.0, 6.0])]);
    let parts: Vec<u32> = (0..t.len()).map(|i| (i / 12) as u32).collect();
    let (o, _) = run_parts(&v, &t, &parts, 2, Op::Subtract).unwrap();
    assert!(closed(&o));
    // A is 15 x 10 x 10 = 1500, minus the 15 x 2 x 2 bar inside it
    assert!((volume(&o) - 1440.0).abs() < 1e-9, "{}", volume(&o));
}

/// A prism over a regular n-gon (fan caps from the centre), outward.
fn prism(c: [f64; 2], r: f64, z0: f64, z1: f64, n: usize) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut v: Vec<P3> = vec![[c[0], c[1], z0], [c[0], c[1], z1]];
    for k in 0..n {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        let (x, y) = (c[0] + r * a.cos(), c[1] + r * a.sin());
        v.push([x, y, z0]);
        v.push([x, y, z1]);
    }
    let mut t = Vec::new();
    for k in 0..n {
        let (b0, t0) = (2 + 2 * k as u32, 3 + 2 * k as u32);
        let (b1, t1) = (2 + 2 * ((k + 1) % n) as u32, 3 + 2 * ((k + 1) % n) as u32);
        t.push([0, b1, b0]);
        t.push([1, t0, t1]);
        t.push([b0, b1, t1]);
        t.push([b0, t1, t0]);
    }
    (v, t)
}

fn valid_union(parts: &[(Vec<P3>, Vec<[u32; 3]>)]) -> check::Diagnosis {
    let (v, t, l) = join(parts);
    let o = run(&v, &t, &l, Op::Union).unwrap();
    check::diagnose(&o.vertices, &o.triangles, None)
}

#[test]
fn prism_sharing_top_and_bottom_planes() {
    let b = cube([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]);
    for (label, p) in [
        ("inside", prism([0.0, 0.0], 5.0, 0.0, 20.0, 16)),
        ("crossing a side", prism([8.0, 0.0], 5.0, 0.0, 20.0, 16)),
        ("tangent to two sides", prism([3.3, 0.0], 10.0, 0.0, 20.0, 64)),
        ("crossing, own heights", prism([8.0, 0.0], 5.0, 2.0, 18.0, 16)),
    ] {
        let d = valid_union(&[b.clone(), p]);
        assert!(d.valid(), "{label}: {d:?}");
    }
}
