use super::*;

fn cube(lo: P3, hi: P3, n: u32) -> (Vec<P3>, Vec<[u32; 3]>) {
    let v: Vec<P3> = (0..8)
        .map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }])
        .collect();
    let t: Vec<[u32; 3]> = [
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ]
    .iter()
    .map(|t| t.map(|k| k + n))
    .collect();
    (v, t)
}

fn both(a: (Vec<P3>, Vec<[u32; 3]>), b: (Vec<P3>, Vec<[u32; 3]>)) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut v = a.0;
    v.extend(b.0);
    let mut t = a.1;
    t.extend(b.1);
    (v, t)
}

fn flipped(mut m: (Vec<P3>, Vec<[u32; 3]>)) -> (Vec<P3>, Vec<[u32; 3]>) {
    for t in &mut m.1 {
        t.swap(1, 2);
    }
    m
}

#[test]
fn a_cube_is_valid() {
    let (v, t) = cube([0.0; 3], [10.0; 3], 0);
    let d = diagnose(&v, &t, None);
    assert!(d.valid(), "{d:?}");
    assert_eq!(d.shells, 1);
}

#[test]
fn overlapping_cubes_cross() {
    let (v, t) = both(cube([0.0; 3], [10.0; 3], 0), cube([5.0; 3], [15.0; 3], 8));
    let d = diagnose(&v, &t, None);
    assert!(d.self_intersections > 0 && !d.valid());
}

#[test]
fn cubes_apart_are_valid_and_touching_ones_are_not() {
    let (v, t) = both(cube([0.0; 3], [10.0; 3], 0), cube([20.0; 3], [30.0; 3], 8));
    assert!(diagnose(&v, &t, None).valid());
    let (v, t) = both(cube([0.0; 3], [10.0; 3], 0), cube([10.0, 0.0, 0.0], [20.0, 10.0, 10.0], 8));
    let d = diagnose(&v, &t, None);
    assert!(d.touching > 0 && d.self_intersections == 0, "{d:?}");
    // pushed 1 into each other: crossing
    let (v, t) = both(cube([0.0; 3], [10.0; 3], 0), cube([9.0, 0.5, 0.5], [20.0, 9.5, 9.5], 8));
    assert!(diagnose(&v, &t, None).self_intersections > 0);
}

#[test]
fn a_cavity_is_fine_and_an_inside_out_solid_is_not() {
    let hollow = both(cube([0.0; 3], [30.0; 3], 0), flipped(cube([10.0; 3], [20.0; 3], 8)));
    let d = diagnose(&hollow.0, &hollow.1, None);
    assert!(d.valid(), "{d:?}");
    assert_eq!(d.shells, 2);
    let inside_out = flipped(cube([0.0; 3], [10.0; 3], 0));
    assert_eq!(diagnose(&inside_out.0, &inside_out.1, None).inverted_shells, 1);
}

#[test]
fn holes_and_flipped_faces() {
    let (v, mut t) = cube([0.0; 3], [10.0; 3], 0);
    t.pop();
    let d = diagnose(&v, &t, None);
    assert_eq!((d.open_edges, d.open_shells), (3, 1));
    let (v, mut t) = cube([0.0; 3], [10.0; 3], 0);
    t[0].swap(1, 2);
    assert_eq!(diagnose(&v, &t, None).flipped_edges, 3);
}

#[test]
fn a_hair_apart_is_apart() {
    // Two triangles sharing a corner, one edge running alongside the other's a tiny distance
    // outside it (the case a tolerance-based check calls a crossing).
    let c = [127.16652207, -20.87115534, 19.312561988830566];
    let flat = [[127.16652207, -20.8993699, 19.312561988830566], [127.16690557, -20.87145911, 19.312561988830566], c];
    let e = 1e-10;
    let w = [127.16690557 - 0.0000001 + e, -20.87145911 + 0.0000000788, 19.312561988830566];
    let slanted = [[127.08852021, -20.80936971, 16.77565587], c, w];
    let v: Vec<P3> = flat.iter().chain(slanted.iter()).copied().collect();
    let side = robust::orient2d(
        robust::Coord { x: flat[1][0], y: flat[1][1] },
        robust::Coord { x: c[0], y: c[1] },
        robust::Coord { x: w[0], y: w[1] },
    );
    let t = [[0, 1, 2], [3, 2, 4]];
    let crosses = tritri::improper(&v, t[0], t[1]);
    assert_ne!(tritri::contact(&v, t[0], t[1]), Some(tritri::Contact::Cross));
    // whichever side of the edge w landed on, the answer follows it exactly
    let flat_turn = robust::orient2d(
        robust::Coord { x: flat[0][0], y: flat[0][1] },
        robust::Coord { x: flat[1][0], y: flat[1][1] },
        robust::Coord { x: c[0], y: c[1] },
    );
    assert_eq!(crosses, side != 0.0 && (side > 0.0) == (flat_turn > 0.0), "side {side}, turn {flat_turn}");
}

#[test]
fn a_flat_triangle_crosses_nothing() {
    // a zero-area triangle lying in a cube's face plane, inside the face
    let (mut v, mut t) = cube([0.0; 3], [10.0; 3], 0);
    v.extend([[2.0, 2.0, 0.0], [4.0, 4.0, 0.0], [6.0, 6.0, 0.0]]);
    t.push([8, 9, 10]);
    assert_eq!(diagnose(&v, &t, None).self_intersections, 0);
}

#[test]
fn a_crossing_the_size_of_rounding_is_touching() {
    // a triangle dipping 1e-15 through another's plane, and one dipping 0.01 through it
    let base = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    for (dip, cross) in [(1e-15, false), (0.01, true)] {
        let other = [[2.0, 2.0, -dip], [3.0, 2.0, 5.0], [2.0, 3.0, 5.0]];
        let other2 = [[2.0, 2.0, -dip], [6.0, 6.0, -dip], [2.0, 3.0, 5.0]];
        for o in [other, other2] {
            let v: Vec<P3> = base.iter().chain(o.iter()).copied().collect();
            let c = tritri::contact(&v, [0, 1, 2], [3, 4, 5]);
            if cross {
                assert_eq!(c, Some(tritri::Contact::Cross), "dip {dip}");
            } else {
                assert_ne!(c, Some(tritri::Contact::Cross), "dip {dip}");
            }
        }
    }
}
