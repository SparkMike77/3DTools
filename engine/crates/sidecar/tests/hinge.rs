//! Folding hinges: the walls a hinge is made between keep clear of each other through the swing.

use sidecar::boolean::Op;
use sidecar::hinge::{make, Made, Placement, Spec};
use sidecar::manifold_ops::boolean;
use sidecar::store::Mesh;

type P3 = [f64; 3];

/// The convex solid round `pts`.
fn solid(pts: &[P3], name: &str) -> Mesh {
    let s = forms::shapes::convex_hull(pts, name).unwrap();
    Mesh::new(s.v, s.f, name)
}

fn block(lo: P3, hi: P3, name: &str) -> Mesh {
    let pts: Vec<P3> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
    solid(&pts, name)
}

/// A plate `thick` thick standing on the plate, from `origin` along angle `deg` (in XY) for
/// `long`, `tall` high; its thickness to the left of that direction.
fn plate(origin: [f64; 2], deg: f64, long: f64, thick: f64, tall: f64, name: &str) -> Mesh {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    let mut pts = Vec::new();
    for (al, ac) in [(0.0, 0.0), (long, 0.0), (0.0, thick), (long, thick)] {
        for z in [0.0, tall] {
            pts.push([origin[0] + al * c - ac * s, origin[1] + al * s + ac * c, z]);
        }
    }
    solid(&pts, name)
}

fn volume(m: &Mesh) -> f64 {
    m.f.iter().map(|t| {
        let [a, b, c] = t.map(|i| m.v[i as usize]);
        (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
    }).sum()
}

fn inside(m: &Mesh, p: P3) -> bool {
    let tris: Vec<[P3; 3]> = m.f.iter().map(|t| t.map(|i| m.v[i as usize])).collect();
    repair::topology::winding_number(p, &tris).abs() > 0.5
}

/// `m` turned `deg` degrees about the axis through `point` along unit `dir` (right-hand rule).
fn turned(m: &Mesh, point: P3, dir: P3, deg: f64) -> Mesh {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    let v = m.v.iter().map(|p| {
        let w = [p[0] - point[0], p[1] - point[1], p[2] - point[2]];
        let d = w[0] * dir[0] + w[1] * dir[1] + w[2] * dir[2];
        let x = [dir[1] * w[2] - dir[2] * w[1], dir[2] * w[0] - dir[0] * w[2], dir[0] * w[1] - dir[1] * w[0]];
        [0, 1, 2].map(|i| point[i] + w[i] * c + x[i] * s + dir[i] * d * (1.0 - c))
    }).collect();
    Mesh::new(v, m.f.clone(), &m.name)
}

/// Every check a made hinge must pass.
fn check_hinge(h: &Made, spec: &Spec, what: &str) {
    for (m, w) in [(&h.a, "A"), (&h.b, "B")] {
        assert!(check::diagnose(&m.v, &m.f, None).valid(), "{what}: wall {w} is not a clean solid");
    }
    assert!(h.count >= 3 && h.count % 2 == 1, "{what}: {} knuckles", h.count);
    let at = |s: f64, off: [f64; 2], e1: P3, e2: P3| -> P3 { [0, 1, 2].map(|i| h.point[i] + h.dir[i] * s + e1[i] * off[0] + e2[i] * off[1]) };
    let seed = if h.dir[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let e1 = { let c = [h.dir[1] * seed[2] - h.dir[2] * seed[1], h.dir[2] * seed[0] - h.dir[0] * seed[2], h.dir[0] * seed[1] - h.dir[1] * seed[0]]; let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt(); [c[0] / l, c[1] / l, c[2] / l] };
    let e2 = [h.dir[1] * e1[2] - h.dir[2] * e1[1], h.dir[2] * e1[0] - h.dir[0] * e1[2], h.dir[0] * e1[1] - h.dir[1] * e1[0]];
    let hole = (spec.pin + spec.pin_clearance) / 2.0;
    let ring = (hole + h.knuckle / 2.0) / 2.0;
    for i in 0..h.count {
        let s = h.from + (h.to - h.from) * (i as f64 + 0.5) / h.count as f64;
        // the pin hole runs through every knuckle
        assert!(!inside(&h.a, at(s, [0.0, 0.0], e1, e2)) && !inside(&h.b, at(s, [0.0, 0.0], e1, e2)), "{what}: knuckle {i} has no pin hole");
        // the knuckle's ring round the hole belongs to one wall, alternately (A at the ends)
        let mine_a = (0..8).filter(|k| { let t = std::f64::consts::PI * *k as f64 / 4.0; inside(&h.a, at(s, [ring * t.cos(), ring * t.sin()], e1, e2)) }).count();
        let mine_b = (0..8).filter(|k| { let t = std::f64::consts::PI * *k as f64 / 4.0; inside(&h.b, at(s, [ring * t.cos(), ring * t.sin()], e1, e2)) }).count();
        if i % 2 == 0 {
            assert!(mine_a == 8 && mine_b == 0, "{what}: knuckle {i} should be A's ({mine_a}/8 A, {mine_b}/8 B)");
        } else {
            assert!(mine_b == 8 && mine_a == 0, "{what}: knuckle {i} should be B's ({mine_a}/8 A, {mine_b}/8 B)");
        }
    }
    // B swings from where it stands to flat without ever overlapping A
    let steps = ((h.open.abs() / 5.0).ceil() as usize).max(1);
    for k in 0..=steps {
        let deg = h.open * k as f64 / steps as f64;
        let b = turned(&h.b, h.point, h.dir, deg);
        let overlap = volume(&boolean(&[h.a.clone()], &[b], Op::Intersect, "overlap").unwrap());
        assert!(overlap < 1e-3, "{what}: the walls overlap by {overlap:.4} mm3 at {deg:.1} degrees of the swing");
    }
    // and the check can tell: turned the wrong way, into A, they do overlap somewhere (with the
    // axis outside the corner B can fold right under A, so try part of the way too)
    // (and an inside hinge folds flat onto A the wrong way, so past flat too)
    let overlap = [-1.0 / 3.0, -0.5, -1.0, 1.25, 1.5].iter().map(|f| {
        let wrong = turned(&h.b, h.point, h.dir, if *f < 0.0 { -h.open.signum() * h.angle * -f } else { h.open * f });
        volume(&boolean(&[h.a.clone()], &[wrong], Op::Intersect, "overlap").unwrap())
    }).fold(0.0, f64::max);
    assert!(overlap > 1.0, "{what}: turning B into A should overlap, got {overlap:.4} mm3");
}

#[test]
fn square_corner_hinge_alternates_and_swings_clear() {
    // A along X, B standing against A's inside face, 10 mm shorter: picked on A's outside corner
    let a = block([0.0, 0.0, 0.0], [100.0, 3.0, 50.0], "A");
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0], "B");
    let spec = Spec::default();
    let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &spec, ("A", "B")).unwrap();
    assert!((h.angle - 90.0).abs() < 1e-6, "angle {}", h.angle);
    assert!((h.to - h.from - 40.0).abs() < 1e-6, "hinge length {}", h.to - h.from);
    // the axis is the middle of the corner block, whichever edge of the corner was picked
    assert!((h.point[0] - 1.5).abs() < 1e-9 && (h.point[1] - 1.5).abs() < 1e-9, "axis at {:?}", h.point);
    let h2 = make(&a, &b, [3.0, 3.0, 0.0], [3.0, 3.0, 50.0], &spec, ("A", "B")).unwrap();
    assert!((h2.point[0] - 1.5).abs() < 1e-9 && (h2.point[1] - 1.5).abs() < 1e-9, "axis from the inside corner at {:?}", h2.point);
    assert!((h.open.abs() - 90.0).abs() < 1e-6);
    eprintln!("square: {} knuckles of {:.2} mm, A {} triangles, B {}", h.count, h.knuckle, h.a.f.len(), h.b.f.len());
    check_hinge(&h, &spec, "square corner");
}

#[test]
fn hinges_at_other_angles_and_sizes_swing_clear() {
    // a 120 degree corner (the walls overlapping at the corner), thicker walls and a 3 mm rod
    let a = plate([0.0, 0.0], 0.0, 80.0, 4.0, 30.0, "A");
    let b = plate([0.0, 0.0], 120.0, 60.0, -4.0, 30.0, "B");
    let spec = Spec { pin: 3.0, pin_clearance: 0.3, ..Spec::default() };
    let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 30.0], &spec, ("A", "B")).unwrap();
    assert!((h.angle - 120.0).abs() < 1e-6, "angle {}", h.angle);
    eprintln!("120: {} knuckles of {:.2} mm", h.count, h.knuckle);
    check_hinge(&h, &spec, "120 degree corner");
    // an acute 70 degree corner, and a fixed count and knuckle size
    let b = plate([0.0, 0.0], 70.0, 60.0, -4.0, 30.0, "B");
    let spec = Spec { count: Some(5), knuckle: Some(9.0), ..Spec::default() };
    let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 30.0], &spec, ("A", "B")).unwrap();
    assert_eq!(h.count, 5);
    assert!((h.knuckle - 9.0).abs() < 1e-9);
    check_hinge(&h, &spec, "70 degree corner");
}

#[test]
fn hinges_that_cannot_be_made_say_why() {
    let a = block([0.0, 0.0, 0.0], [100.0, 3.0, 50.0], "A");
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0], "B");
    let err = |spec: Spec| make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &spec, ("A", "B")).err().unwrap();
    assert!(err(Spec { knuckle: Some(3.0), ..Spec::default() }).contains("at least"));
    assert!(err(Spec { count: Some(4), ..Spec::default() }).contains("odd"));
    assert!(err(Spec { count: Some(41), ..Spec::default() }).contains("too short"));
    // parallel walls
    let c = block([0.0, 3.0, 0.0], [100.0, 6.0, 50.0], "C");
    let e = make(&a, &c, [0.0, 3.0, 0.0], [0.0, 3.0, 50.0], &Spec::default(), ("A", "C")).err().unwrap();
    assert!(e.contains("parallel"), "{e}");
}

/// How much of the walls' material near the hinge is gone, and whether the box still closes:
/// `probes` are points that must still be solid (in A or B) with the hinge folded as made.
fn still_closed(h: &Made, probes: &[P3], what: &str) {
    for p in probes {
        assert!(inside(&h.a, *p) || inside(&h.b, *p), "{what}: {p:?} should still be wall");
    }
}

#[test]
fn inside_and_outside_hinges_swing_clear() {
    let a = block([0.0, 0.0, 0.0], [100.0, 3.0, 50.0], "A");
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0], "B");
    for placement in [Placement::Outside, Placement::Inside] {
        let spec = Spec { placement, ..Spec::default() };
        let t = std::time::Instant::now();
        let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &spec, ("A", "B")).unwrap();
        let r = h.knuckle / 2.0;
        eprintln!("{placement:?}: axis {:?}, {} knuckles of {:.2} mm, {:.2} s, volumes A {:.0} -> {:.0}, B {:.0} -> {:.0}",
            h.point, h.count, h.knuckle, t.elapsed().as_secs_f64(), volume(&a), volume(&h.a), volume(&b), volume(&h.b));
        let want = if placement == Placement::Outside { -r } else { 3.0 + r };
        assert!((h.point[0] - want).abs() < 1e-9 && (h.point[1] - want).abs() < 1e-9, "{placement:?} axis at {:?}", h.point);
        check_hinge(&h, &spec, &format!("{placement:?} square corner"));
        // folded, the walls still meet: the floor and the side wall are whole away from the knuckles,
        // and outside the knuckles the corner stays closed
        // (in the middle of each knuckle, not in the gaps between them)
        let mid = |i: usize| h.from + (h.to - h.from) * (i as f64 + 0.5) / h.count as f64;
        let probes: Vec<P3> = (0..h.count).flat_map(|i| {
            let z = mid(i);
            if placement == Placement::Outside { vec![[1.5, 1.5, z], [10.0, 1.5, z], [1.5, 10.0, z]] } else { vec![[12.0, 1.5, z], [1.5, 12.0, z]] }
        }).collect();
        still_closed(&h, &probes, &format!("{placement:?}"));
    }
}

#[test]
fn offset_hinges_at_other_angles_swing_clear() {
    let a = plate([0.0, 0.0], 0.0, 80.0, 4.0, 30.0, "A");
    for (deg, placement) in [(120.0, Placement::Outside), (120.0, Placement::Inside), (70.0, Placement::Outside), (70.0, Placement::Inside)] {
        let b = plate([0.0, 0.0], deg, 60.0, -4.0, 30.0, "B");
        let spec = Spec { placement, pin: 3.0, pin_clearance: 0.3, ..Spec::default() };
        let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 30.0], &spec, ("A", "B")).unwrap();
        assert!((h.angle - deg).abs() < 1e-6, "angle {}", h.angle);
        check_hinge(&h, &spec, &format!("{placement:?} {deg} degree corner"));
    }
}



#[test]
fn the_plan_is_what_gets_made() {
    let a = block([0.0, 0.0, 0.0], [100.0, 3.0, 50.0], "A");
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0], "B");
    for placement in [Placement::Corner, Placement::Outside, Placement::Inside] {
        let spec = Spec { placement, ..Spec::default() };
        let t = std::time::Instant::now();
        let p = sidecar::hinge::plan(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &spec, ("A", "B")).unwrap();
        let planned = t.elapsed().as_secs_f64();
        let h = make(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &spec, ("A", "B")).unwrap();
        assert!(planned < 0.05, "{placement:?}: planning took {planned:.3} s");
        assert_eq!(p.count, h.count);
        assert_eq!(p.knuckles, h.knuckles);
        assert!((p.knuckle - h.knuckle).abs() < 1e-12 && (p.min_knuckle - h.min_knuckle).abs() < 1e-12);
        assert!((0..3).all(|i| (p.point[i] - h.point[i]).abs() < 1e-12));
        assert!(p.min_knuckle <= p.knuckle + 1e-12, "{placement:?}: auto knuckle {} under the minimum {}", p.knuckle, p.min_knuckle);
        // knuckles: count of them, inside the hinge, a gap apart
        assert_eq!(p.knuckles.len(), p.count);
        assert!((p.knuckles[0][0] - p.from).abs() < 1e-12 && (p.knuckles[p.count - 1][1] - p.to).abs() < 1e-12);
        for w in p.knuckles.windows(2) {
            assert!((w[1][0] - w[0][1] - spec.gap).abs() < 1e-9);
        }
    }
    // too small a knuckle is refused by the plan too, naming the minimum
    let e = sidecar::hinge::plan(&a, &b, [0.0, 0.0, 0.0], [0.0, 0.0, 50.0], &Spec { knuckle: Some(2.0), ..Spec::default() }, ("A", "B")).err().unwrap();
    assert!(e.contains("at least"), "{e}");
}

#[test]
fn a_wall_with_hinges_already_meets_the_next_wall_square() {
    // a box base with walls standing on it: the base's first hinge puts knuckles along one edge,
    // which must not tilt the base for the hinges on the edges across from it
    let base = block([0.0, 0.0, 0.0], [100.0, 60.0, 3.0], "base");
    let front = block([0.0, 0.0, 3.0], [100.0, 3.0, 43.0], "front");
    let back = block([0.0, 57.0, 3.0], [100.0, 60.0, 43.0], "back");
    let left = block([0.0, 4.0, 3.0], [3.0, 56.0, 43.0], "left");
    for placement in [Placement::Corner, Placement::Outside, Placement::Inside] {
        let spec = Spec { placement, ..Spec::default() };
        let h1 = make(&base, &front, [0.0, 0.0, 3.0], [100.0, 0.0, 3.0], &spec, ("base", "front")).unwrap();
        assert!((h1.angle - 90.0).abs() < 1e-9, "{placement:?}: first hinge at {}", h1.angle);
        let h2 = make(&h1.a, &back, [0.0, 60.0, 3.0], [100.0, 60.0, 3.0], &spec, ("base", "back")).unwrap();
        assert!((h2.angle - 90.0).abs() < 1e-9 && (h2.open.abs() - 90.0).abs() < 1e-9, "{placement:?}: across from a hinge at {} (open {})", h2.angle, h2.open);
        let h3 = make(&h2.a, &left, [0.0, 4.0, 3.0], [0.0, 56.0, 3.0], &spec, ("base", "left")).unwrap();
        assert!((h3.angle - 90.0).abs() < 1e-9, "{placement:?}: beside two hinges at {}", h3.angle);
    }
}

#[test]
fn hinges_that_work_but_are_worth_knowing_about_say_so() {
    let a = block([0.0, 0.0, 0.0], [100.0, 3.0, 50.0], "A");
    let b = block([0.0, 3.0, 0.0], [3.0, 60.0, 40.0], "B");
    let plan = |spec: Spec, a: &Mesh, b: &Mesh| sidecar::hinge::plan(a, b, [0.0, 0.0, 0.0], [0.0, 0.0, 40.0], &spec, ("A", "B")).unwrap();
    // on the corner, knuckles wider than 3 mm walls stand out past them; beside the walls they don't
    let w = plan(Spec::default(), &a, &b).warnings;
    assert!(w.iter().any(|m| m.contains("wider than A")) && w.iter().any(|m| m.contains("wider than B")), "{w:?}");
    assert!(plan(Spec { placement: Placement::Outside, ..Spec::default() }, &a, &b).warnings.is_empty());
    // a thin wall
    let thin = block([0.0, 0.0, 0.0], [100.0, 0.8, 50.0], "A");
    let b2 = block([0.0, 0.8, 0.0], [3.0, 60.0, 40.0], "B");
    let w = plan(Spec { placement: Placement::Outside, ..Spec::default() }, &thin, &b2).warnings;
    assert!(w.iter().any(|m| m.contains("A is only 0.8 mm thick")), "{w:?}");
    // many short knuckles
    let w = plan(Spec { placement: Placement::Outside, count: Some(21), ..Spec::default() }, &a, &b).warnings;
    assert!(w.iter().any(|m| m.contains("could snap")), "{w:?}");
}

#[test]
fn a_wall_opens_away_from_the_other_however_many_knuckles_it_has() {
    // the base already has a hinge's knuckles along part of its front edge; a second wall stands
    // on it just behind them, picked from the base: it must still open away from the base
    let base = block([0.0, 0.0, 0.0], [100.0, 60.0, 3.0], "base");
    let front_a = block([0.0, 0.0, 3.0], [55.0, 3.0, 43.0], "frontA");
    let front_b = block([50.0, 3.0, 3.0], [100.0, 6.0, 43.0], "frontB");
    let h1 = make(&base, &front_a, [0.0, 0.0, 3.0], [55.0, 0.0, 3.0], &Spec::default(), ("base", "frontA")).unwrap();
    for placement in [Placement::Corner, Placement::Outside] {
        let spec = Spec { placement, ..Spec::default() };
        let h = make(&h1.a, &front_b, [50.0, 6.0, 3.0], [100.0, 6.0, 3.0], &spec, ("base", "frontB")).unwrap();
        let flat = turned(&h.b, h.point, h.dir, h.open);
        let ys: Vec<f64> = flat.v.iter().map(|p| p[1]).collect();
        let mid = ys.iter().sum::<f64>() / ys.len() as f64;
        assert!(mid < h.point[1], "{placement:?}: frontB laid flat at y {mid:.1}, over the base (axis at y {:.1})", h.point[1]);
    }
}
