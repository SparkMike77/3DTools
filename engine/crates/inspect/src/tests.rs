use crate::curve2d::{fit_chain, Element};
use crate::fit::{fit, Kind, Shape};
use crate::la::*;
use crate::measure::{deviation, ellipse, section, symmetry, thickness};
use crate::mesh::Mesh;
use crate::region::{pick, segment, snap, SURFACES};
use crate::trace::{self, Scale, TraceOptions};

use std::f64::consts::{PI, TAU};

type M = (Vec<V3>, Vec<[u32; 3]>);

fn boxy(lo: V3, hi: V3) -> M {
    let v: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ];
    (v, t)
}

/// Closed cylinder about z, radius r, from z0 to z1, n sides, `rings` bands up the side.
fn cylinder(r: f64, z0: f64, z1: f64, n: usize, rings: usize) -> M {
    let mut v = Vec::new();
    for k in 0..=rings {
        let z = z0 + (z1 - z0) * k as f64 / rings as f64;
        for i in 0..n {
            let a = TAU * i as f64 / n as f64;
            v.push([r * a.cos(), r * a.sin(), z]);
        }
    }
    let bottom = v.len() as u32;
    v.push([0.0, 0.0, z0]);
    let top = v.len() as u32;
    v.push([0.0, 0.0, z1]);
    let mut t = Vec::new();
    let id = |k: usize, i: usize| (k * n + i % n) as u32;
    for k in 0..rings {
        for i in 0..n {
            t.push([id(k, i), id(k, i + 1), id(k + 1, i + 1)]);
            t.push([id(k, i), id(k + 1, i + 1), id(k + 1, i)]);
        }
    }
    for i in 0..n {
        t.push([bottom, id(0, i + 1), id(0, i)]);
        t.push([top, id(rings, i), id(rings, i + 1)]);
    }
    (v, t)
}

fn sphere(r: f64, c: V3, n: usize) -> M {
    let mut v = vec![add(c, [0.0, 0.0, r])];
    for k in 1..n {
        let th = PI * k as f64 / n as f64;
        for i in 0..2 * n {
            let ph = TAU * i as f64 / (2 * n) as f64;
            v.push(add(c, [r * th.sin() * ph.cos(), r * th.sin() * ph.sin(), r * th.cos()]));
        }
    }
    v.push(add(c, [0.0, 0.0, -r]));
    let m = 2 * n;
    let id = |k: usize, i: usize| (1 + (k - 1) * m + i % m) as u32;
    let south = (v.len() - 1) as u32;
    let mut t = Vec::new();
    for i in 0..m {
        t.push([0, id(1, i), id(1, i + 1)]);
        t.push([south, id(n - 1, i + 1), id(n - 1, i)]);
    }
    for k in 1..n - 1 {
        for i in 0..m {
            t.push([id(k, i), id(k + 1, i), id(k + 1, i + 1)]);
            t.push([id(k, i), id(k + 1, i + 1), id(k, i + 1)]);
        }
    }
    (v, t)
}

/// Cone, apex up at z = h, base radius r at z = 0, closed.
fn cone(r: f64, h: f64, n: usize, rings: usize) -> M {
    let mut v = Vec::new();
    for k in 0..rings {
        let f = 1.0 - k as f64 / rings as f64;
        for i in 0..n {
            let a = TAU * i as f64 / n as f64;
            v.push([r * f * a.cos(), r * f * a.sin(), h * (1.0 - f)]);
        }
    }
    let apex = v.len() as u32;
    v.push([0.0, 0.0, h]);
    let base = v.len() as u32;
    v.push([0.0, 0.0, 0.0]);
    let id = |k: usize, i: usize| (k * n + i % n) as u32;
    let mut t = Vec::new();
    for k in 0..rings - 1 {
        for i in 0..n {
            t.push([id(k, i), id(k, i + 1), id(k + 1, i + 1)]);
            t.push([id(k, i), id(k + 1, i + 1), id(k + 1, i)]);
        }
    }
    for i in 0..n {
        t.push([id(rings - 1, i), id(rings - 1, i + 1), apex]);
        t.push([base, id(0, i + 1), id(0, i)]);
    }
    (v, t)
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) - 0.5
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn fits_recover_exact_primitives() {
    let mut rng = Lcg(7);
    // cylinder axis (1, 1, 0.2), radius 4, through (1, 2, 3), with 1 um noise
    let axis = unit([1.0, 1.0, 0.2]);
    let (u, w) = basis(axis);
    let (mut p, mut n) = (vec![], vec![]);
    for k in 0..400 {
        let a = 1.7 * k as f64;
        let h = 10.0 * rng.next();
        let radial = add(mul(u, a.cos()), mul(w, a.sin()));
        p.push(add(add([1.0, 2.0, 3.0], mul(axis, h)), mul(radial, 4.0 + 1e-3 * rng.next())));
        n.push(radial);
    }
    let f = fit(Kind::Cylinder, &p, &n).unwrap();
    let Shape::Cylinder { radius, axis: a, .. } = f.shape else { panic!() };
    assert!(close(radius, 4.0, 1e-3), "{radius}");
    assert!(dot(a, axis).abs() > 0.99999);
    assert!(f.rms < 1e-3 && !f.concave);

    // sphere
    let (mut p, mut n) = (vec![], vec![]);
    for k in 0..300 {
        let d = unit([rng.next(), rng.next(), rng.next()]);
        p.push(add([5.0, -1.0, 2.0], mul(d, 7.5)));
        n.push(mul(d, -1.0)); // a socket
        let _ = k;
    }
    let f = fit(Kind::Sphere, &p, &n).unwrap();
    let Shape::Sphere { center, radius } = f.shape else { panic!() };
    assert!(close(radius, 7.5, 1e-9) && dist(center, [5.0, -1.0, 2.0]) < 1e-9);
    assert!(f.concave);

    // cone: apex (0,0,10), axis -z (opening downward), half angle 20 deg
    let th = 20f64.to_radians();
    let (mut p, mut n) = (vec![], vec![]);
    for k in 0..300 {
        let a = 2.3 * k as f64;
        let h = 2.0 + 6.0 * (rng.next() + 0.5);
        let radial = [a.cos(), a.sin(), 0.0];
        p.push(add([0.0, 0.0, 10.0 - h], mul(radial, h * th.tan())));
        n.push(unit(add(mul(radial, th.cos()), [0.0, 0.0, th.sin()])));
    }
    let f = fit(Kind::Cone, &p, &n).unwrap();
    let Shape::Cone { apex, axis, half_angle } = f.shape else { panic!() };
    assert!(close(half_angle, th, 1e-6), "{}", half_angle.to_degrees());
    assert!(dist(apex, [0.0, 0.0, 10.0]) < 1e-6 && axis[2] < -0.99999);

    // circle
    let p: Vec<V3> = (0..50).map(|k| { let a = 0.3 * k as f64; [2.0 + 3.0 * a.cos(), 3.0 * a.sin(), 1.0] }).collect();
    let f = fit(Kind::Circle, &p, &[]).unwrap();
    let Shape::Circle { center, radius, .. } = f.shape else { panic!() };
    assert!(close(radius, 3.0, 1e-9) && dist(center, [2.0, 0.0, 1.0]) < 1e-9);
}

#[test]
fn picking_finds_the_whole_surface() {
    let (v, t) = cylinder(5.0, 0.0, 20.0, 64, 4);
    let m = Mesh::new(&v, &t);
    let side = pick(&m, 3, &SURFACES, None, None).unwrap();
    let Shape::Cylinder { radius, axis, .. } = side.fit.shape else { panic!("{:?}", side.fit.shape) };
    assert!(close(radius, 5.0, 1e-6) && axis[2].abs() > 0.99999);
    assert_eq!(side.faces.len(), 64 * 4 * 2);
    let top = pick(&m, (64 * 8 + 1) as u32, &SURFACES, None, None).unwrap();
    assert_eq!(top.fit.shape.kind(), Kind::Plane);
    assert_eq!(top.faces.len(), 64);

    // a bore: the same cylinder turned inside out
    let (v, t) = cylinder(5.0, 0.0, 20.0, 64, 4);
    let t: Vec<[u32; 3]> = t.iter().map(|f| [f[0], f[2], f[1]]).collect();
    let m = Mesh::new(&v, &t);
    let bore = pick(&m, 3, &SURFACES, None, None).unwrap();
    assert_eq!(bore.fit.shape.kind(), Kind::Cylinder);
    assert!(bore.fit.concave && bore.faces.len() == 64 * 4 * 2);

    let (v, t) = sphere(6.0, [1.0, 2.0, 3.0], 24);
    let m = Mesh::new(&v, &t);
    let s = pick(&m, 100, &SURFACES, None, None).unwrap();
    let Shape::Sphere { radius, .. } = s.fit.shape else { panic!("{:?}", s.fit.shape) };
    assert!(close(radius, 6.0, 1e-6));
    assert_eq!(s.faces.len(), t.len());

    let (v, t) = cone(5.0, 10.0, 64, 5);
    let m = Mesh::new(&v, &t);
    let c = pick(&m, 10, &SURFACES, None, None).unwrap();
    let Shape::Cone { half_angle, .. } = c.fit.shape else { panic!("{:?}", c.fit.shape) };
    assert!(close(half_angle, (0.5f64).atan(), 1e-6), "{}", half_angle.to_degrees());
}

#[test]
fn segmenting_and_snapping_square_up_a_noisy_box() {
    let (v, t) = boxy([0.0; 3], [20.0, 10.0, 5.0]);
    // subdivide each face so there are vertices inside faces to snap
    let (mut v, mut t) = (v, t);
    for _ in 0..3 {
        let mut nt = Vec::new();
        let mut mid = fixedhash::HashMap::default();
        for f in &t {
            let mut m = [0u32; 3];
            for k in 0..3 {
                let (a, b) = (f[k].min(f[(k + 1) % 3]), f[k].max(f[(k + 1) % 3]));
                m[k] = *mid.entry((a, b)).or_insert_with(|| {
                    v.push(mul(add(v[a as usize], v[b as usize]), 0.5));
                    (v.len() - 1) as u32
                });
            }
            nt.push([f[0], m[0], m[2]]);
            nt.push([m[0], f[1], m[1]]);
            nt.push([m[2], m[1], f[2]]);
            nt.push([m[0], m[1], m[2]]);
        }
        t = nt;
    }
    let mut rng = Lcg(3);
    let noisy: Vec<V3> = v.iter().map(|p| add(*p, [2e-3 * rng.next(), 2e-3 * rng.next(), 2e-3 * rng.next()])).collect();
    let m = Mesh::new(&noisy, &t);
    let (regions, label) = segment(&m, 0.01, 4);
    assert_eq!(regions.len(), 6, "{:?}", regions.iter().map(|r| r.faces.len()).collect::<Vec<_>>());
    assert!(label.iter().all(|&l| l != u32::MAX));
    let (snapped, moved) = snap(&m, &regions, &label);
    assert_eq!(moved, v.len());
    for (a, b) in snapped.iter().zip(&v) {
        assert!(dist(*a, *b) < 3e-3, "{a:?} {b:?}");
    }
    // the corners land where the three planes meet: nearly exactly the true corner
    let corner = snapped.iter().min_by(|a, b| norm(**a).total_cmp(&norm(**b))).unwrap();
    assert!(norm(*corner) < 2e-3);

    // flat faces drawn with the fewest triangles: a box is 12
    let sm = Mesh::new(&snapped, &t);
    let (tris, labels) = crate::remesh::remesh_planes(&sm, &regions, &label);
    assert_eq!(tris.len(), 12, "{}", tris.len());
    assert_eq!(labels.len(), 12);
    let mut edges = fixedhash::HashMap::default();
    for f in &tris {
        for k in 0..3 {
            *edges.entry((sm.canon[f[k] as usize], sm.canon[f[(k + 1) % 3] as usize])).or_insert(0) += 1;
        }
    }
    assert!(edges.keys().all(|&(a, b)| edges.get(&(b, a)) == Some(&1)), "not watertight");
    let out = Mesh::new(&snapped, &tris);
    assert!((out.volume() - 1000.0).abs() < 0.5, "{}", out.volume());
}

#[test]
fn deviation_thickness_and_sections() {
    let (v, t) = sphere(10.0, [0.0; 3], 32);
    let (v2, _) = sphere(10.1, [0.0; 3], 32);
    let a = Mesh::new(&v2, &t);
    let b = Mesh::new(&v, &t);
    let d = deviation(&a, &b);
    assert!(close(d.max_out, 0.1, 1e-9) && d.max_in >= 0.0, "{} {}", d.max_out, d.max_in);
    assert!(d.volume > d.reference_volume);

    let (v, t) = boxy([0.0; 3], [10.0, 10.0, 2.0]);
    let th = thickness(&Mesh::new(&v, &t));
    // every corner of a 2 mm plate is on a face 2 mm from the other side
    assert!(th.iter().all(|x| close(*x, 2.0, 1e-9)), "{th:?}");

    let (v, t) = cylinder(5.0, 0.0, 20.0, 128, 2);
    let s = section(&Mesh::new(&v, &t), [0.0, 0.0, 7.0], [0.0, 0.0, 1.0]);
    assert_eq!(s.loops.len(), 1);
    assert!(s.loops[0].closed && s.loops[0].area > 0.0);
    let f = fit_chain(&s.loops[0].points, true, 0.01);
    let [Element::Circle { radius, .. }] = f.elements[..] else { panic!("{:?}", f.elements) };
    assert!(close(radius, 5.0, 0.01));

    // exactly through a ring of vertices (z = 10 is one of them): still one closed loop
    let s = section(&Mesh::new(&v, &t), [0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
    assert_eq!(s.loops.len(), 1);
    assert!(s.loops[0].closed);

    let (v, t) = boxy([0.0; 3], [20.0, 10.0, 5.0]);
    let s = section(&Mesh::new(&v, &t), [0.0, 5.0, 0.0], [0.0, 1.0, 0.0]);
    assert_eq!(s.loops.len(), 1);
    let f = fit_chain(&s.loops[0].points, true, 0.01);
    assert_eq!(f.elements.len(), 4, "{:?}", f.elements);
    assert!(f.elements.iter().all(|e| matches!(e, Element::Line { .. })));
    assert!(close(s.loops[0].length, 50.0, 1e-9));
}

#[test]
fn chains_read_as_lines_and_arcs() {
    // a slot: two straight sides 30 long, round ends radius 5
    let mut p = vec![];
    for i in 0..=30 { p.push([i as f64, -5.0]); }
    for i in 1..40 { let a = -PI / 2.0 + PI * i as f64 / 40.0; p.push([30.0 + 5.0 * a.cos(), 5.0 * a.sin()]); }
    for i in (0..=30).rev() { p.push([i as f64, 5.0]); }
    for i in 1..40 { let a = PI / 2.0 + PI * i as f64 / 40.0; p.push([5.0 * a.cos(), 5.0 * a.sin()]); }
    let f = fit_chain(&p, true, 0.01);
    let lines = f.elements.iter().filter(|e| matches!(e, Element::Line { .. })).count();
    let arcs: Vec<f64> = f.elements.iter().filter_map(|e| if let Element::Arc { radius, .. } = e { Some(*radius) } else { None }).collect();
    assert_eq!((lines, arcs.len()), (2, 2), "{:?}", f.elements);
    assert!(arcs.iter().all(|r| close(*r, 5.0, 1e-6)));
    let total: f64 = f.elements.iter().map(|e| e.length()).sum();
    assert!(close(total, 60.0 + TAU * 5.0, 1e-3), "{total}");

    let pts: Vec<[f64; 2]> = (0..200).map(|k| { let a = TAU * k as f64 / 200.0; let (x, y) = (30.0 * a.cos(), 20.0 * a.sin()); [1.0 + x * 0.6 - y * 0.8, 2.0 + x * 0.8 + y * 0.6] }).collect();
    let (c, a, b, _) = ellipse(&pts).unwrap();
    assert!(close(a, 30.0, 1e-3) && close(b, 20.0, 1e-3) && close(c[0], 1.0, 1e-6), "{a} {b} {c:?}");
}

#[test]
fn symmetry_settles_on_the_middle() {
    let (v, t) = sphere(10.0, [3.0, 0.0, 0.0], 24);
    let m = Mesh::new(&v, &t);
    let (p, n, rms) = symmetry(&m, [1.5, 0.0, 0.0], unit([1.0, 0.2, 0.0]), 40);
    // any plane through the centre is a mirror of a sphere; the x-ish one must pass through it
    assert!(dot(sub([3.0, 0.0, 0.0], p), n).abs() < 0.05, "{p:?} {n:?}");
    assert!(rms < 0.05);
}

fn png_with_dpi(w: u32, h: u32, f: impl Fn(u32, u32) -> u8, dpi: Option<f64>) -> Vec<u8> {
    let mut img = image::GrayImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.put_pixel(x, y, image::Luma([f(x, y)]));
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    if let Some(d) = dpi {
        let ppm = (d / 0.0254).round() as u32;
        let mut chunk = 9u32.to_be_bytes().to_vec();
        chunk.extend(b"pHYs");
        chunk.extend(ppm.to_be_bytes());
        chunk.extend(ppm.to_be_bytes());
        chunk.push(1);
        chunk.extend([0, 0, 0, 0]); // CRC (not checked by readers of this)
        let at = 8 + 25; // after the signature and IHDR
        out.splice(at..at, chunk);
    }
    out
}

#[test]
fn tracing_a_scan() {
    // 300 dpi "scan": a dark disc radius 120 px and a dark 200 x 100 px rectangle on white
    let png = png_with_dpi(700, 400, |x, y| {
        let (dx, dy) = (x as f64 + 0.5 - 150.0, y as f64 + 0.5 - 200.0);
        let disc = dx * dx + dy * dy <= 120.0 * 120.0;
        let rect = (400..600).contains(&x) && (150..250).contains(&y);
        if disc || rect { 20 } else { 235 }
    }, Some(300.0));
    let pic = trace::load(&png, 4000).unwrap();
    assert!(close(pic.dpi.unwrap(), 300.0, 0.01));
    let mm = 25.4 / 300.0;
    let tr = trace::trace(&pic, &TraceOptions { scale: Scale::PerPixel(mm), threshold: None, dark_part: None, blur: 1.0, min_size: 1.0, tol: 0.05 });
    assert!(tr.dark_part);
    assert_eq!(tr.outlines.len(), 2);
    let circle = tr.outlines.iter().find_map(|o| if let [Element::Circle { radius, .. }] = o.elements[..] { Some(radius) } else { None }).expect("a circle");
    assert!(close(circle, 120.0 * mm, 0.03), "{circle} vs {}", 120.0 * mm);
    let rect = tr.outlines.iter().find(|o| o.elements.len() == 4).unwrap_or_else(|| panic!("a rectangle: {:?}", tr.outlines.iter().map(|o| &o.elements).collect::<Vec<_>>()));
    let lengths: Vec<f64> = rect.elements.iter().map(|e| e.length()).collect();
    assert!(lengths.iter().all(|l| close(*l, 200.0 * mm, 0.05) || close(*l, 100.0 * mm, 0.05)), "{lengths:?}");
    assert!(tr.outlines.iter().all(|o| o.parent.is_none() && o.area > 0.0));
}

#[test]
fn squaring_up_a_photo() {
    // a sheet 100 x 50 mm seen in perspective, a black 20 mm square in its middle
    let corners = [[100.0, 80.0], [520.0, 60.0], [560.0, 330.0], [70.0, 300.0]];
    // the map takes the unit square's corners to the sheet's
    let m = trace::square_to(corners);
    for (k, (s, t)) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().enumerate() {
        let w = m[6] * s + m[7] * t + m[8];
        let q = [(m[0] * s + m[1] * t + m[2]) / w, (m[3] * s + m[4] * t + m[5]) / w];
        assert!(close(q[0], corners[k][0], 1e-9) && close(q[1], corners[k][1], 1e-9));
    }
    let png = png_with_dpi(640, 400, |x, y| {
        let p = [x as f64 + 0.5, y as f64 + 0.5];
        let st = inverse_sheet(corners, p);
        match st {
            Some((s, t)) if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) => {
                let (mx, my) = (s * 100.0, t * 50.0);
                if (40.0..60.0).contains(&mx) && (15.0..35.0).contains(&my) { 10 } else { 245 }
            }
            _ => 120,
        }
    }, None);
    let pic = trace::load(&png, 4000).unwrap();
    assert!(pic.dpi.is_none());
    let tr = trace::trace(&pic, &TraceOptions { scale: Scale::Sheet { corners, width: 100.0, height: 50.0 }, threshold: None, dark_part: Some(true), blur: 1.0, min_size: 5.0, tol: 0.2 });
    assert!(close(tr.width, 100.0, 0.5) && close(tr.height, 50.0, 0.5));
    let sq = tr.outlines.iter().find(|o| o.elements.len() == 4).expect("the square");
    for e in &sq.elements {
        assert!(close(e.length(), 20.0, 0.4), "{:?}", sq.elements);
    }
}

/// Sheet coordinates of a picture point (Newton on the forward map), for drawing test pictures.
fn inverse_sheet(c: [[f64; 2]; 4], p: [f64; 2]) -> Option<(f64, f64)> {
    let fwd = |s: f64, t: f64| {
        let m = trace::square_to(c);
        let w = m[6] * s + m[7] * t + m[8];
        [(m[0] * s + m[1] * t + m[2]) / w, (m[3] * s + m[4] * t + m[5]) / w]
    };
    let (mut s, mut t) = (0.5, 0.5);
    for _ in 0..30 {
        let f = fwd(s, t);
        let (h, fs, ft) = (1e-6, fwd(s + 1e-6, t), fwd(s, t + 1e-6));
        let j = [(fs[0] - f[0]) / h, (ft[0] - f[0]) / h, (fs[1] - f[1]) / h, (ft[1] - f[1]) / h];
        let det = j[0] * j[3] - j[1] * j[2];
        let (ex, ey) = (p[0] - f[0], p[1] - f[1]);
        s += (j[3] * ex - j[1] * ey) / det;
        t += (-j[2] * ex + j[0] * ey) / det;
    }
    (s.is_finite() && t.is_finite()).then_some((s, t))
}


