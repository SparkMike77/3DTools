//! Best-fit primitives: plane, sphere, cylinder, cone (to surface points with normals) and circle
//! (to points along a curve), each a least-squares geometric fit with its RMS (sigma) and form
//! error (the spread of the signed distances: flatness for a plane, cylindricity for a cylinder).

use crate::la::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Plane { point: V3, normal: V3 },
    Sphere { center: V3, radius: f64 },
    /// `point` is the point on the axis nearest the fitted points' centroid.
    Cylinder { point: V3, axis: V3, radius: f64 },
    /// `axis` points from the apex into the opening; `half_angle` in radians.
    Cone { apex: V3, axis: V3, half_angle: f64 },
    Circle { center: V3, normal: V3, radius: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Plane,
    Sphere,
    Cylinder,
    Cone,
    Circle,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Plane => "plane",
            Kind::Sphere => "sphere",
            Kind::Cylinder => "cylinder",
            Kind::Cone => "cone",
            Kind::Circle => "circle",
        }
    }
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "plane" => Kind::Plane,
            "sphere" => Kind::Sphere,
            "cylinder" => Kind::Cylinder,
            "cone" => Kind::Cone,
            "circle" => Kind::Circle,
            _ => return None,
        })
    }
}

impl Shape {
    pub fn kind(&self) -> Kind {
        match self {
            Shape::Plane { .. } => Kind::Plane,
            Shape::Sphere { .. } => Kind::Sphere,
            Shape::Cylinder { .. } => Kind::Cylinder,
            Shape::Cone { .. } => Kind::Cone,
            Shape::Circle { .. } => Kind::Circle,
        }
    }

    /// Signed distance from the surface (positive on the side its normal points to: away from
    /// the axis for a cylinder or cone, out of a sphere); unsigned for a circle.
    pub fn distance(&self, p: V3) -> f64 {
        match *self {
            Shape::Plane { point, normal } => dot(sub(p, point), normal),
            Shape::Sphere { center, radius } => dist(p, center) - radius,
            Shape::Cylinder { point, axis, radius } => {
                let d = sub(p, point);
                norm(sub(d, mul(axis, dot(d, axis)))) - radius
            }
            Shape::Cone { apex, axis, half_angle } => {
                let d = sub(p, apex);
                let h = dot(d, axis);
                let rho = norm(sub(d, mul(axis, h)));
                rho * half_angle.cos() - h * half_angle.sin()
            }
            Shape::Circle { center, normal, radius } => {
                let d = sub(p, center);
                let z = dot(d, normal);
                let rho = norm(sub(d, mul(normal, z)));
                ((rho - radius).powi(2) + z * z).sqrt()
            }
        }
    }

    /// The direction the distance grows in at `p` (unit).
    pub fn normal(&self, p: V3) -> V3 {
        match *self {
            Shape::Plane { normal, .. } => normal,
            Shape::Sphere { center, .. } => unit(sub(p, center)),
            Shape::Cylinder { point, axis, .. } => {
                let d = sub(p, point);
                unit(sub(d, mul(axis, dot(d, axis))))
            }
            Shape::Cone { apex, axis, half_angle } => {
                let d = sub(p, apex);
                let radial = unit(sub(d, mul(axis, dot(d, axis))));
                unit(sub(mul(radial, half_angle.cos()), mul(axis, half_angle.sin())))
            }
            Shape::Circle { center, normal, radius } => {
                let d = sub(p, center);
                let z = dot(d, normal);
                let radial = unit(sub(d, mul(normal, z)));
                unit(sub(p, add(center, mul(radial, radius))))
            }
        }
    }

    /// The nearest point on the surface (for the cone, the step along its normal).
    pub fn project(&self, p: V3) -> V3 {
        match *self {
            Shape::Circle { center, normal, radius } => {
                let d = sub(p, center);
                let radial = unit(sub(d, mul(normal, dot(d, normal))));
                add(center, mul(radial, radius))
            }
            _ => sub(p, mul(self.normal(p), self.distance(p))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub shape: Shape,
    /// RMS of the signed distances (the fit's sigma).
    pub rms: f64,
    /// Largest minus smallest signed distance.
    pub form: f64,
    pub count: usize,
    /// Cylinder, cone, sphere: the material is outside it (a hole or socket) rather than inside
    /// (a boss or ball), judged from the points' normals.
    pub concave: bool,
}

pub fn stats(shape: Shape, p: &[V3], n: Option<&[V3]>) -> Fit {
    let (mut s2, mut lo, mut hi) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
    let mut agree = 0.0;
    for (i, q) in p.iter().enumerate() {
        let d = shape.distance(*q);
        s2 += d * d;
        lo = lo.min(d);
        hi = hi.max(d);
        if let Some(n) = n {
            agree += dot(n[i], shape.normal(*q));
        }
    }
    let count = p.len();
    Fit {
        shape,
        rms: (s2 / count.max(1) as f64).sqrt(),
        form: if count > 0 { hi - lo } else { 0.0 },
        count,
        concave: n.is_some() && agree < 0.0 && shape.kind() != Kind::Plane,
    }
}

/// Fit `kind` to points (with outward surface normals for the surface kinds, used to start the
/// fit and to orient it). None when there are too few points or the shape does not suit them.
pub fn fit(kind: Kind, p: &[V3], n: &[V3]) -> Option<Fit> {
    let shape = match kind {
        Kind::Plane => plane(p, n)?,
        Kind::Sphere => sphere(p)?,
        Kind::Cylinder => cylinder(p, n)?,
        Kind::Cone => cone(p, n)?,
        Kind::Circle => circle(p)?,
    };
    let nn = (kind != Kind::Circle && n.len() == p.len()).then_some(n);
    Some(stats(shape, p, nn))
}

fn plane(p: &[V3], n: &[V3]) -> Option<Shape> {
    if p.len() < 3 {
        return None;
    }
    let c = centroid(p);
    let (vals, vecs) = eigen_sym3(scatter(p, c));
    if vals[1] <= 0.0 {
        return None; // collinear
    }
    let mut normal = vecs[0];
    let avg = n.iter().fold([0.0; 3], |a, b| add(a, *b));
    if dot(avg, normal) < 0.0 {
        normal = mul(normal, -1.0);
    }
    Some(Shape::Plane { point: c, normal })
}

fn sphere(p: &[V3]) -> Option<Shape> {
    if p.len() < 4 {
        return None;
    }
    let c0 = centroid(p);
    // algebraic start: |x|^2 = 2 c.x + k, about the centroid
    let mut a = vec![0.0; 16];
    let mut b = vec![0.0; 4];
    for q in p {
        let d = sub(*q, c0);
        let row = [2.0 * d[0], 2.0 * d[1], 2.0 * d[2], 1.0];
        let rhs = dot(d, d);
        for i in 0..4 {
            b[i] += row[i] * rhs;
            for j in 0..4 {
                a[i * 4 + j] += row[i] * row[j];
            }
        }
    }
    let s = solve(a, b)?;
    let c = [s[0], s[1], s[2]];
    let r = (s[3] + dot(c, c)).sqrt();
    if !r.is_finite() {
        return None;
    }
    let (x, _) = levenberg_marquardt(vec![c[0], c[1], c[2], r], p.len(), 30, |x, out| {
        for (o, q) in out.iter_mut().zip(p) {
            *o = dist(sub(*q, c0), [x[0], x[1], x[2]]) - x[3];
        }
    });
    Some(Shape::Sphere { center: add(c0, [x[0], x[1], x[2]]), radius: x[3].abs() })
}

/// Circle through 2D points: (center, radius, rms) - algebraic start, then geometric fit.
pub fn circle2d(p: &[[f64; 2]]) -> Option<([f64; 2], f64, f64)> {
    if p.len() < 3 {
        return None;
    }
    let m = p.len() as f64;
    let c0 = [p.iter().map(|q| q[0]).sum::<f64>() / m, p.iter().map(|q| q[1]).sum::<f64>() / m];
    let mut a = vec![0.0; 9];
    let mut b = vec![0.0; 3];
    for q in p {
        let d = [q[0] - c0[0], q[1] - c0[1]];
        let row = [2.0 * d[0], 2.0 * d[1], 1.0];
        let rhs = d[0] * d[0] + d[1] * d[1];
        for i in 0..3 {
            b[i] += row[i] * rhs;
            for j in 0..3 {
                a[i * 3 + j] += row[i] * row[j];
            }
        }
    }
    let s = solve(a, b)?;
    let r = (s[2] + s[0] * s[0] + s[1] * s[1]).sqrt();
    if !r.is_finite() {
        return None;
    }
    let (x, rms) = levenberg_marquardt(vec![s[0], s[1], r], p.len(), 30, |x, out| {
        for (o, q) in out.iter_mut().zip(p) {
            *o = ((q[0] - c0[0] - x[0]).powi(2) + (q[1] - c0[1] - x[1]).powi(2)).sqrt() - x[2];
        }
    });
    Some(([c0[0] + x[0], c0[1] + x[1]], x[2].abs(), rms))
}

/// A frame and the parameterisation shared by the cylinder and cone fits:
/// axis = unit(axis0 + s u + t w), point = p0 + a u + b w.
struct AxisFrame {
    p0: V3,
    a0: V3,
    u: V3,
    w: V3,
}

impl AxisFrame {
    fn new(p0: V3, a0: V3) -> Self {
        let (u, w) = basis(a0);
        AxisFrame { p0, a0: unit(a0), u, w }
    }
    fn axis(&self, s: f64, t: f64) -> V3 {
        unit(add(self.a0, add(mul(self.u, s), mul(self.w, t))))
    }
    fn point(&self, a: f64, b: f64) -> V3 {
        add(self.p0, add(mul(self.u, a), mul(self.w, b)))
    }
}

/// The direction the normals are all square to (a cylinder's axis).
fn normals_axis(n: &[V3]) -> Option<V3> {
    if n.len() < 3 {
        return None;
    }
    let (_, vecs) = eigen_sym3(scatter(n, [0.0; 3]));
    Some(vecs[0])
}

fn cylinder(p: &[V3], n: &[V3]) -> Option<Shape> {
    if p.len() < 5 || n.len() != p.len() {
        return None;
    }
    let axis0 = normals_axis(n)?;
    let c = centroid(p);
    let (u, w) = basis(axis0);
    let flat: Vec<[f64; 2]> = p
        .iter()
        .map(|q| {
            let d = sub(*q, c);
            [dot(d, u), dot(d, w)]
        })
        .collect();
    let (c2, r0, _) = circle2d(&flat)?;
    let p0 = add(c, add(mul(u, c2[0]), mul(w, c2[1])));
    let f = AxisFrame::new(p0, axis0);
    let (x, _) = levenberg_marquardt(vec![0.0, 0.0, 0.0, 0.0, r0], p.len(), 40, |x, out| {
        let a = f.axis(x[0], x[1]);
        let o = f.point(x[2], x[3]);
        for (r, q) in out.iter_mut().zip(p) {
            let d = sub(*q, o);
            *r = norm(sub(d, mul(a, dot(d, a)))) - x[4];
        }
    });
    let axis = f.axis(x[0], x[1]);
    let o = f.point(x[2], x[3]);
    let point = add(o, mul(axis, dot(sub(c, o), axis)));
    let radius = x[4].abs();
    (radius.is_finite() && radius > 0.0).then_some(Shape::Cylinder { point, axis, radius })
}

fn cone(p: &[V3], n: &[V3]) -> Option<Shape> {
    if p.len() < 6 || n.len() != p.len() {
        return None;
    }
    // A cone's normals all make the same angle with its axis: they lie on a plane (n.axis = -sin)
    let mean = centroid(n);
    let (_, vecs) = eigen_sym3(scatter(n, mean));
    let mut axis = vecs[0];
    if dot(axis, mean) > 0.0 {
        axis = mul(axis, -1.0);
    }
    let sin = -dot(axis, mean);
    if !(0.01..0.999).contains(&sin) {
        return None; // too close to a cylinder or a plane
    }
    // every generator runs through the apex: n.(x - apex) = 0
    let mut a = vec![0.0; 9];
    let mut b = vec![0.0; 3];
    for (q, m) in p.iter().zip(n) {
        let k = dot(*m, *q);
        for i in 0..3 {
            b[i] += m[i] * k;
            for j in 0..3 {
                a[i * 3 + j] += m[i] * m[j];
            }
        }
    }
    let apex = solve(a, b)?;
    let apex = [apex[0], apex[1], apex[2]];
    let f = AxisFrame::new(apex, axis);
    let (x, _) = levenberg_marquardt(vec![0.0, 0.0, 0.0, 0.0, 0.0, sin.asin()], p.len(), 40, |x, out| {
        let ax = f.axis(x[0], x[1]);
        let o = add(f.point(x[2], x[3]), mul(f.a0, x[4]));
        let (s, c) = x[5].sin_cos();
        for (r, q) in out.iter_mut().zip(p) {
            let d = sub(*q, o);
            let h = dot(d, ax);
            *r = norm(sub(d, mul(ax, h))) * c - h * s;
        }
    });
    let ax = f.axis(x[0], x[1]);
    let apex = add(f.point(x[2], x[3]), mul(f.a0, x[4]));
    let half_angle = x[5];
    (half_angle > 0.0 && half_angle < std::f64::consts::FRAC_PI_2).then_some(Shape::Cone { apex, axis: ax, half_angle })
}

fn circle(p: &[V3]) -> Option<Shape> {
    let Some(Shape::Plane { point, normal }) = plane(p, &[]) else { return None };
    let (u, w) = basis(normal);
    let flat: Vec<[f64; 2]> = p
        .iter()
        .map(|q| {
            let d = sub(*q, point);
            [dot(d, u), dot(d, w)]
        })
        .collect();
    let (c, radius, _) = circle2d(&flat)?;
    Some(Shape::Circle { center: add(point, add(mul(u, c[0]), mul(w, c[1]))), normal, radius })
}
