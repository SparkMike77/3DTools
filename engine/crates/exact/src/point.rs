//! Points held exactly: input vertices (`f64` triples) and constructed points kept in homogeneous
//! form `(x, y, z, w)` meaning `(x/w, y/w, z/w)`, so building them needs no division and loses
//! nothing. A point where an edge crosses a plane is exactly on that plane, which a rounded
//! coordinate never is.
//!
//! Every point and plane also carries an interval approximation, so predicates first try floats
//! and only fall back to big-number arithmetic when the floats cannot tell.

use std::cmp::Ordering;

use crate::dyadic::{scaled, Dyadic};
use crate::interval::Interval;

/// An input vertex.
pub type P3 = [f64; 3];

type V3 = [Dyadic; 3];

#[derive(Clone, Debug)]
pub struct Point {
    pub x: Dyadic,
    pub y: Dyadic,
    pub z: Dyadic,
    pub w: Dyadic,
    /// Certain bounds on the actual coordinates, when floats can hold them.
    iv: Option<[Interval; 3]>,
    /// The coordinates, when this is an input point (exactly floats).
    input: Option<P3>,
}

/// The plane `n . X = d`, exactly.
#[derive(Clone, Debug)]
pub struct Plane {
    pub n: V3,
    pub d: Dyadic,
    iv: Option<([Interval; 3], Interval)>,
}

/// Bounds on a dyadic number, or None when floats cannot hold it.
fn bound(x: &Dyadic) -> Option<Interval> {
    let (t, k) = x.top();
    let v = scaled(t, k)?;
    Some(Interval::around(v, v.abs() * 2f64.powi(-50)))
}

/// Bounds on `x / w`.
fn bound_ratio(x: &Dyadic, w: &Dyadic) -> Option<Interval> {
    let (tx, kx) = x.top();
    if tx == 0.0 {
        return Some(Interval::point(0.0));
    }
    let (tw, kw) = w.top();
    let v = scaled(tx / tw, kx - kw)?;
    Some(Interval::around(v, v.abs() * 2f64.powi(-48)))
}

impl Point {
    fn homogeneous(x: Dyadic, y: Dyadic, z: Dyadic, w: Dyadic) -> Point {
        let iv = (|| Some([bound_ratio(&x, &w)?, bound_ratio(&y, &w)?, bound_ratio(&z, &w)?]))();
        Point { x, y, z, w, iv, input: None }
    }

    pub fn from_f64(p: P3) -> Point {
        Point {
            x: Dyadic::from_f64(p[0]),
            y: Dyadic::from_f64(p[1]),
            z: Dyadic::from_f64(p[2]),
            w: Dyadic::from_f64(1.0),
            iv: Some(p.map(Interval::point)),
            input: Some(p),
        }
    }

    /// Where segment `p`-`q` meets `plane`. The caller has established that `p` and `q` are
    /// strictly on opposite sides, so the point exists and is unique.
    pub fn segment_plane(p: P3, q: P3, plane: &Plane) -> Point {
        let dp = plane.value_f64(p);
        let dq = plane.value_f64(q);
        let [px, py, pz] = p.map(Dyadic::from_f64);
        let [qx, qy, qz] = q.map(Dyadic::from_f64);
        // p + (q - p) * dp / (dp - dq)  =  (q * dp - p * dq) / (dp - dq)
        Point::homogeneous(
            &(&qx * &dp) - &(&px * &dq),
            &(&qy * &dp) - &(&py * &dq),
            &(&qz * &dp) - &(&pz * &dq),
            &dp - &dq,
        )
    }

    /// The point shared by three planes, or None when they do not meet in a single point.
    pub fn three_planes(a: &Plane, b: &Plane, c: &Plane) -> Option<Point> {
        // Cramer: X = (da (nb x nc) + db (nc x na) + dc (na x nb)) / (na . (nb x nc))
        let bc = cross(&b.n, &c.n);
        let ca = cross(&c.n, &a.n);
        let ab = cross(&a.n, &b.n);
        let w = dot(&a.n, &bc);
        if w.is_zero() {
            return None;
        }
        let coord = |k: usize| &(&(&a.d * &bc[k]) + &(&b.d * &ca[k])) + &(&c.d * &ab[k]);
        Some(Point::homogeneous(coord(0), coord(1), coord(2), w))
    }

    /// The centroid of three points, exactly.
    pub fn centroid(a: &Point, b: &Point, c: &Point) -> Point {
        let (ab, ac, bc) = (&a.w * &b.w, &a.w * &c.w, &b.w * &c.w);
        let mix = |xa: &Dyadic, xb: &Dyadic, xc: &Dyadic| &(&(xa * &bc) + &(xb * &ac)) + &(xc * &ab);
        Point::homogeneous(
            mix(&a.x, &b.x, &c.x),
            mix(&a.y, &b.y, &c.y),
            mix(&a.z, &b.z, &c.z),
            &Dyadic::from_f64(3.0) * &(&ab * &c.w),
        )
    }

    /// The midpoint of two points, exactly.
    pub fn midpoint(a: &Point, b: &Point) -> Point {
        let mix = |xa: &Dyadic, xb: &Dyadic| &(xa * &b.w) + &(xb * &a.w);
        Point::homogeneous(
            mix(&a.x, &b.x),
            mix(&a.y, &b.y),
            mix(&a.z, &b.z),
            &Dyadic::from_f64(2.0) * &(&a.w * &b.w),
        )
    }

    pub fn coord(&self, k: usize) -> &Dyadic {
        [&self.x, &self.y, &self.z][k]
    }

    /// A byte string that is equal for two points exactly when they are the same point.
    pub fn key(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for k in 0..3 {
            let (n, d, e) = self.coord(k).ratio(&self.w);
            for big in [n.to_signed_bytes_le(), d.to_signed_bytes_le()] {
                out.extend((big.len() as u32).to_le_bytes());
                out.extend(big);
            }
            out.extend(e.to_le_bytes());
        }
        out
    }

    /// Nearest `f64` coordinates, for output and display only.
    pub fn to_f64(&self) -> P3 {
        if let Some(iv) = self.iv {
            if iv.iter().all(|i| i.lo == i.hi) {
                return iv.map(|i| i.lo);
            }
        }
        std::array::from_fn(|k| {
            let (n, d, e) = self.coord(k).ratio(&self.w);
            let (tn, kn) = Dyadic::from_bigint(n).top();
            let (td, kd) = Dyadic::from_bigint(d).top();
            if tn == 0.0 { 0.0 } else { scaled(tn / td, kn - kd + e).unwrap_or(f64::NAN) }
        })
    }

    fn approx(&self) -> Option<&[Interval; 3]> {
        self.iv.as_ref()
    }

    /// Certain bounds on the coordinates, when floats can hold them.
    pub fn bounds(&self) -> Option<[Interval; 3]> {
        self.iv
    }
}

impl Plane {
    /// The plane through three input points; its normal is (b - a) x (c - a).
    pub fn through(a: P3, b: P3, c: P3) -> Plane {
        let [a, b, c] = [a, b, c].map(|p| p.map(Dyadic::from_f64));
        let n = cross(&sub(&b, &a), &sub(&c, &a));
        let d = dot(&n, &a);
        Plane::new(n, d)
    }

    /// The plane containing input points `r` and `s` and the direction `normal`: in a face whose
    /// normal that is, it cuts the face along the line through `r` and `s`.
    pub fn along(r: P3, s: P3, normal: &[Dyadic; 3]) -> Plane {
        let [r, s] = [r, s].map(|p| p.map(Dyadic::from_f64));
        let n = cross(&sub(&s, &r), normal);
        let d = dot(&n, &r);
        Plane::new(n, d)
    }

    fn new(n: V3, d: Dyadic) -> Plane {
        let iv = (|| Some(([bound(&n[0])?, bound(&n[1])?, bound(&n[2])?], bound(&d)?)))();
        Plane { n, d, iv }
    }

    /// n . p - d, exactly, for an input point.
    fn value_f64(&self, p: P3) -> Dyadic {
        let p = p.map(Dyadic::from_f64);
        &dot(&self.n, &p) - &self.d
    }

    /// Which side `p` is on: `Greater` along the normal, `Less` against it, `Equal` on the plane.
    pub fn side(&self, p: &Point) -> Ordering {
        if let (Some((n, d)), Some(x)) = (&self.iv, p.approx()) {
            let v = n[0] * x[0] + n[1] * x[1] + n[2] * x[2] - *d;
            if let Some(s) = v.sign() {
                return s;
            }
        }
        let v = &(&(&(&self.n[0] * &p.x) + &(&self.n[1] * &p.y)) + &(&self.n[2] * &p.z)) - &(&self.d * &p.w);
        if p.w.sign() == Ordering::Less { v.sign().reverse() } else { v.sign() }
    }

    pub fn side_f64(&self, p: P3) -> Ordering {
        self.side(&Point::from_f64(p))
    }

    /// The axis along which the normal is largest (in floats; any axis with a non-zero component
    /// would do, and the largest is non-zero for any real plane), and that component's sign.
    pub fn dominant_axis(&self) -> (usize, Ordering) {
        let a = self.n.each_ref().map(|c| {
            let (t, k) = c.top();
            scaled(t, k.clamp(-900, 900)).unwrap_or(if t == 0.0 { 0.0 } else { t.signum() * f64::MAX })
        });
        let k = (0..3).max_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs())).unwrap();
        (k, self.n[k].sign())
    }

    pub fn is_degenerate(&self) -> bool {
        self.n.iter().all(Dyadic::is_zero)
    }
}

fn sub(a: &V3, b: &V3) -> V3 {
    [&a[0] - &b[0], &a[1] - &b[1], &a[2] - &b[2]]
}

fn cross(u: &V3, v: &V3) -> V3 {
    [
        &(&u[1] * &v[2]) - &(&u[2] * &v[1]),
        &(&u[2] * &v[0]) - &(&u[0] * &v[2]),
        &(&u[0] * &v[1]) - &(&u[1] * &v[0]),
    ]
}

fn dot(u: &V3, v: &V3) -> Dyadic {
    &(&(&u[0] * &v[0]) + &(&u[1] * &v[1])) + &(&u[2] * &v[2])
}

/// det[b - a, c - a, d - a] exactly, for input points.
pub fn orient3d_exact(a: P3, b: P3, c: P3, d: P3) -> Dyadic {
    let [a, b, c, d] = [a, b, c, d].map(|p| p.map(Dyadic::from_f64));
    dot(&sub(&d, &a), &cross(&sub(&b, &a), &sub(&c, &a)))
}

/// Which side of the plane through input points `a`, `b`, `c` the input point `d` is on:
/// `Greater` along the normal (b - a) x (c - a), `Less` against it, `Equal` exactly on it.
pub fn orient3d(a: P3, b: P3, c: P3, d: P3) -> Ordering {
    let r = robust::orient3d(c3(a), c3(b), c3(c), c3(d));
    // robust computes det[a - d, b - d, c - d], which is minus ours.
    0.0f64.partial_cmp(&r).expect("finite input")
}

fn c3(p: P3) -> robust::Coord3D<f64> {
    robust::Coord3D { x: p[0], y: p[1], z: p[2] }
}

/// Orientation of three points seen along `axis` (the projection keeps coordinates
/// `axis + 1` and `axis + 2`, cyclically): `Greater` when counter-clockwise there.

pub fn orient2d(a: &Point, b: &Point, c: &Point, axis: usize) -> Ordering {
    orient2d_filter(a, b, c, axis).unwrap_or_else(|| orient2d_exact(a, b, c, axis))
}

/// The float try alone: `Some` when it is certain.
pub fn orient2d_filter(a: &Point, b: &Point, c: &Point, axis: usize) -> Option<Ordering> {
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let (pa, pb, pc) = (a.approx()?, b.approx()?, c.approx()?);
    let v = (pb[i] - pa[i]) * (pc[j] - pa[j]) - (pb[j] - pa[j]) * (pc[i] - pa[i]);
    v.sign()
}

/// Always exact (adaptive floats for input points, big numbers otherwise).
pub fn orient2d_exact(a: &Point, b: &Point, c: &Point, axis: usize) -> Ordering {
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    if let (Some(pa), Some(pb), Some(pc)) = (a.input, b.input, c.input) {
        let c2 = |p: P3| robust::Coord { x: p[i], y: p[j] };
        let r = robust::orient2d(c2(pa), c2(pb), c2(pc));
        return r.partial_cmp(&0.0).expect("finite input");
    }
    orient2d_big(a, b, c, i, j)
}

fn orient2d_big(a: &Point, b: &Point, c: &Point, i: usize, j: usize) -> Ordering {
    // det of rows (x_i, x_j, w) = wa wb wc * orient2d of the actual points; by the first column.
    let (xa, ya, wa) = (a.coord(i), a.coord(j), &a.w);
    let (xb, yb, wb) = (b.coord(i), b.coord(j), &b.w);
    let (xc, yc, wc) = (c.coord(i), c.coord(j), &c.w);
    let m1 = &(yb * wc) - &(wb * yc);
    let m2 = &(xb * wc) - &(wb * xc);
    let m3 = &(xb * yc) - &(yb * xc);
    let det = &(&(xa * &m1) - &(ya * &m2)) + &(wa * &m3);
    let mut s = det.sign();
    for p in [a, b, c] {
        if p.w.sign() == Ordering::Less {
            s = s.reverse();
        }
    }
    s
}

/// Compares two points' coordinate `k`.
pub fn cmp_coord(a: &Point, b: &Point, k: usize) -> Ordering {
    if let (Some(pa), Some(pb)) = (a.approx(), b.approx()) {
        if let Some(s) = (pa[k] - pb[k]).sign() {
            return s;
        }
    }
    // xa/wa - xb/wb has the sign of (xa wb - xb wa) * wa * wb.
    let v = &(a.coord(k) * &b.w) - &(b.coord(k) * &a.w);
    let flip = (a.w.sign() == Ordering::Less) != (b.w.sign() == Ordering::Less);
    if flip { v.sign().reverse() } else { v.sign() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 200.0 - 100.0
    }

    fn pt(seed: &mut u64) -> P3 {
        [lcg(seed), lcg(seed), lcg(seed)]
    }

    #[test]
    fn adaptive_and_exact_orient_agree() {
        let mut s = 7;
        for _ in 0..2000 {
            let (a, b, c, d) = (pt(&mut s), pt(&mut s), pt(&mut s), pt(&mut s));
            assert_eq!(orient3d(a, b, c, d), orient3d_exact(a, b, c, d).sign());
            assert_eq!(orient3d(a, b, c, d), Plane::through(a, b, c).side_f64(d));
        }
    }

    #[test]
    fn orientation_sign_convention() {
        let o = [0.0, 0.0, 0.0];
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert_eq!(orient3d(o, x, y, [0.0, 0.0, 1.0]), Ordering::Greater); // along x cross y = +z
        assert_eq!(orient3d(o, x, y, [0.3, 0.3, -1e-300]), Ordering::Less);
        assert_eq!(orient3d(o, x, y, [5.0, -2.0, 0.0]), Ordering::Equal);
        let [po, px, py] = [o, x, y].map(Point::from_f64);
        assert_eq!(orient2d(&po, &px, &py, 2), Ordering::Greater); // seen down z: x, y counter-clockwise
    }

    #[test]
    fn nearly_flat_cases_are_decided_exactly() {
        let (a, b, c) = ([0.1, 0.2, 0.3], [1.7, -0.3, 0.9], [-0.4, 1.1, 0.25]);
        let plane = Plane::through(a, b, c);
        let mut s = 3;
        for _ in 0..500 {
            let (u, v) = (lcg(&mut s) * 0.01, lcg(&mut s) * 0.01);
            let d: P3 = std::array::from_fn(|k| a[k] + u * (b[k] - a[k]) + v * (c[k] - a[k]));
            assert_eq!(orient3d(a, b, c, d), orient3d_exact(a, b, c, d).sign());
            assert_eq!(plane.side_f64(d), orient3d_exact(a, b, c, d).sign());
        }
    }

    #[test]
    fn a_crossing_point_is_exactly_on_its_plane() {
        let mut s = 11;
        let mut rounded_off_plane = 0;
        for _ in 0..300 {
            let (a, b, c) = (pt(&mut s), pt(&mut s), pt(&mut s));
            let (p, q) = (pt(&mut s), pt(&mut s));
            let (sp, sq) = (orient3d(a, b, c, p), orient3d(a, b, c, q));
            if sp == Ordering::Equal || sq == Ordering::Equal || sp == sq {
                continue;
            }
            let plane = Plane::through(a, b, c);
            let x = Point::segment_plane(p, q, &plane);
            assert_eq!(plane.side(&x), Ordering::Equal);
            if orient3d(a, b, c, x.to_f64()) != Ordering::Equal {
                rounded_off_plane += 1; // what a float coordinate does to the same point
            }
        }
        assert!(rounded_off_plane > 0, "rounded points should usually miss the plane");
    }

    #[test]
    fn three_planes_meet_exactly_on_all_three() {
        let mut s = 5;
        for _ in 0..200 {
            let t: [Plane; 3] = std::array::from_fn(|_| Plane::through(pt(&mut s), pt(&mut s), pt(&mut s)));
            let Some(x) = Point::three_planes(&t[0], &t[1], &t[2]) else { continue };
            for plane in &t {
                assert_eq!(plane.side(&x), Ordering::Equal);
            }
        }
    }

    #[test]
    fn keys_identify_points_however_they_were_built() {
        // The same point as an input vertex, as an edge crossing, and as a midpoint.
        let a = Point::from_f64([1.0, 2.0, 3.0]);
        let plane = Plane::through([0.0, 0.0, 3.0], [1.0, 0.0, 3.0], [0.0, 1.0, 3.0]); // z = 3
        let crossing = Point::segment_plane([1.0, 2.0, 1.0], [1.0, 2.0, 7.0], &plane);
        let mid = Point::midpoint(&Point::from_f64([0.0, 1.0, 2.0]), &Point::from_f64([2.0, 3.0, 4.0]));
        assert_eq!(a.key(), crossing.key());
        assert_eq!(a.key(), mid.key());
        assert_ne!(a.key(), Point::from_f64([1.0, 2.0, 3.0000000000000004]).key());
        assert_eq!(crossing.to_f64(), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn coordinate_comparison_and_2d_orientation_on_built_points() {
        let plane = Plane::through([0.0, 0.0, 0.1], [1.0, 0.0, 0.1], [0.0, 1.0, 0.1]);
        let x = Point::segment_plane([0.2, 0.3, 0.0], [0.2, 0.3, 1.0], &plane);
        let y = Point::from_f64([0.2, 0.3, 0.1]);
        assert_eq!(cmp_coord(&x, &y, 2), Ordering::Equal);
        let (o, e) = (Point::from_f64([0.0, 0.0, 0.0]), Point::from_f64([1.0, 1.0, 0.0]));
        let on_line = Point::midpoint(&o, &e);
        assert_eq!(orient2d(&o, &e, &on_line, 2), Ordering::Equal);
    }
}
