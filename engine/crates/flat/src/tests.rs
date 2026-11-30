use super::*;

const MM: i64 = 1_000_000;

fn square(x: i64, y: i64, s: i64) -> Ring {
    vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
}

fn area(r: &Ring) -> f64 {
    let n = r.len();
    (0..n).map(|i| {
        let (a, b) = (r[i], r[(i + 1) % n]);
        a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64
    }).sum::<f64>() / 2.0
}

fn total(shapes: &[Shape]) -> f64 {
    shapes.iter().flatten().map(area).sum::<f64>() / (MM as f64 * MM as f64)
}

#[test]
fn booleans_of_two_squares() {
    let a = vec![square(0, 0, 10 * MM)];
    let b = vec![square(5 * MM, 5 * MM, 10 * MM)];
    assert!((total(&boolean(&a, &b, Op::Union)) - 175.0).abs() < 1e-9);
    assert!((total(&boolean(&a, &b, Op::Subtract)) - 75.0).abs() < 1e-9);
    assert!((total(&boolean(&a, &b, Op::Intersect)) - 25.0).abs() < 1e-9);
    // outlines anticlockwise, holes clockwise
    let ring_hole = boolean(&vec![square(0, 0, 10 * MM)], &vec![square(3 * MM, 3 * MM, 4 * MM)], Op::Subtract);
    assert_eq!(ring_hole.len(), 1);
    assert_eq!(ring_hole[0].len(), 2);
    assert!(area(&ring_hole[0][0]) > 0.0 && area(&ring_hole[0][1]) < 0.0);
}

#[test]
fn fill_rules() {
    // two nested squares running the same way: non-zero fills the inner one, even-odd leaves a hole
    let rings = vec![square(0, 0, 10 * MM), square(3 * MM, 3 * MM, 4 * MM)];
    assert!((total(&fill(&rings, Fill::NonZero)) - 100.0).abs() < 1e-9);
    assert!((total(&fill(&rings, Fill::EvenOdd)) - 84.0).abs() < 1e-9);
    // a clockwise ring is filled too (non-zero): it comes back anticlockwise
    let cw: Ring = square(0, 0, 2 * MM).into_iter().rev().collect();
    let f = fill(&[cw], Fill::NonZero);
    assert!(area(&f[0][0]) > 0.0);
}

#[test]
fn offsets_grow_round_and_shrink_square() {
    let s = vec![square(0, 0, 10 * MM)];
    let d = 2.0;
    let grown = offset(&s, 2 * MM, 5000.0).unwrap();
    let expect = 100.0 + 4.0 * 10.0 * d + std::f64::consts::PI * d * d;
    // arcs within 5 um of round fall short of a true circle by about 2/3 x 5 um x the arc length
    assert!((total(&grown) - expect).abs() < 0.05, "{} vs {expect}", total(&grown));
    let shrunk = offset(&s, -2 * MM, 5000.0).unwrap();
    assert!((total(&shrunk) - 36.0).abs() < 1e-6, "{}", total(&shrunk));
    assert!(offset(&s, -6 * MM, 5000.0).unwrap().is_empty());
    // no two neighbouring points closer than a quarter of the arc tolerance
    for r in grown.iter().flatten() {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let d = (((a[0] - b[0]) as f64).powi(2) + ((a[1] - b[1]) as f64).powi(2)).sqrt();
            assert!(d >= 1250.0, "points {d} nm apart");
        }
    }
    // results stay on the grid by construction (integers); a grown shape has no point closer to
    // the square than the offset
    for p in grown.iter().flatten().flatten() {
        let (x, y) = (p[0] as f64 / MM as f64, p[1] as f64 / MM as f64);
        let dx = (x - x.clamp(0.0, 10.0)).abs();
        let dy = (y - y.clamp(0.0, 10.0)).abs();
        assert!((dx * dx + dy * dy).sqrt() > d - 0.01, "{x} {y}");
    }
}

#[test]
fn triangulating_a_face_with_a_hole() {
    let outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let hole = vec![[3.0, 3.0], [3.0, 7.0], [7.0, 7.0], [7.0, 3.0]];
    let pts: Vec<[f64; 2]> = outer.iter().chain(&hole).copied().collect();
    let t = triangulate(&[outer, hole]).unwrap();
    let a: f64 = t.iter().map(|t| {
        let [a, b, c] = t.map(|i| pts[i as usize]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
    }).sum();
    assert!((a - 84.0).abs() < 1e-9);
    assert_eq!(t.len(), 8);
}

#[test]
fn shapes_touching_at_a_point_stay_separate() {
    // two squares meeting corner to corner, and an L whose notch closes to a point
    let a = vec![square(0, 0, 10 * MM), square(10 * MM, 10 * MM, 10 * MM)];
    let u = fill(&a, Fill::NonZero);
    assert_eq!(u.len(), 2, "{u:?}");
    for s in &u {
        for r in s {
            let mut p = r.clone();
            p.sort_unstable();
            p.dedup();
            assert_eq!(p.len(), r.len(), "a ring passes a point twice: {r:?}");
        }
    }
    // a square with a hole touching its outline at one point
    let outer = square(0, 0, 10 * MM);
    let hole: Ring = vec![[0, 5 * MM], [5 * MM, 7 * MM], [5 * MM, 3 * MM]];
    let s = boolean(&[outer], &[hole], Op::Subtract);
    for sh in &s {
        for r in sh {
            let mut p = r.clone();
            p.sort_unstable();
            p.dedup();
            assert_eq!(p.len(), r.len(), "a ring passes a point twice: {r:?}");
        }
    }
    assert!((total(&s) - (100.0 - 10.0)).abs() < 1e-9, "{}", total(&s));
}

#[test]
fn points_along_straight_edges_are_fanned_in() {
    // a square with points along its bottom edge, and one only a hair off straight
    let outer = vec![[0.0, 0.0], [2.5, 0.0], [5.0, 1e-13], [7.5, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let t = triangulate(&[outer.clone()]).unwrap();
    let mut used: Vec<u32> = t.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    assert_eq!(used.len(), outer.len(), "every point is used");
    let mut total = 0.0;
    for tr in &t {
        let [a, b, c] = tr.map(|i| outer[i as usize]);
        let o = orient(a, b, c);
        assert!(o > 0.0, "a triangle is flat or turned over: {tr:?}");
        total += o / 2.0;
    }
    assert!((total - 100.0).abs() < 1e-9, "{total}");
}

#[test]
fn repeated_and_in_line_points_are_all_used() {
    // a 32 x 1.5 strip as a plane cut outlines it: points exactly along the long sides, two of
    // them repeated (a vertex on the plane next to a crossing point at the same place)
    let ring: Vec<[f64; 2]> = vec![
        [-32.0, -16.25], [-32.0, -17.75], [-18.6, -17.75], [-1.2, -17.75], [-1.2, -17.75], [-0.6, -17.75],
        [0.0, -17.75], [0.0, -17.0], [0.0, -16.25], [-0.6, -16.25], [-1.2, -16.25], [-1.2, -16.25], [-18.6, -16.25],
    ];
    let tris = triangulate(&[ring.clone()]).unwrap();
    let mut used = vec![false; ring.len()];
    for t in &tris {
        for &i in t {
            used[i as usize] = true;
        }
    }
    assert!(used.iter().all(|&x| x), "{tris:?}");
    // every outline edge is an edge of exactly one triangle, the way the outline runs
    let n = ring.len() as u32;
    for i in 0..n {
        let e = (i, (i + 1) % n);
        let k = tris.iter().filter(|t| (0..3).any(|j| (t[j], t[(j + 1) % 3]) == e)).count();
        assert_eq!(k, 1, "edge {e:?} in {tris:?}");
    }
    let area: f64 = tris.iter().map(|t| {
        let [a, b, c] = t.map(|i| ring[i as usize]);
        0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
    }).sum();
    assert!((area - 48.0).abs() < 1e-9);
}
