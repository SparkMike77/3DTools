//! 4x4 transforms (column-major, as glTF writes them) and the few operations figures need.

pub type V3 = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [f64; 16]);

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]);

    pub fn mul(&self, b: &Mat4) -> Mat4 {
        let a = &self.0;
        let b = &b.0;
        let mut m = [0.0; 16];
        for c in 0..4 {
            for r in 0..4 {
                m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
            }
        }
        Mat4(m)
    }

    pub fn point(&self, p: V3) -> V3 {
        let m = &self.0;
        [
            m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
            m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
            m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        ]
    }

    pub fn origin(&self) -> V3 {
        [self.0[12], self.0[13], self.0[14]]
    }

    /// Column `i` (0..3) of the 3x3 part: where the local axis `i` points.
    pub fn axis(&self, i: usize) -> V3 {
        [self.0[i * 4], self.0[i * 4 + 1], self.0[i * 4 + 2]]
    }

    pub fn translation(t: V3) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        m.0[12] = t[0];
        m.0[13] = t[1];
        m.0[14] = t[2];
        m
    }

    pub fn scaling(s: f64) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        m.0[0] = s;
        m.0[5] = s;
        m.0[10] = s;
        m
    }

    /// Rotation by `angle` (radians) about the unit `axis`.
    pub fn rotation(axis: V3, angle: f64) -> Mat4 {
        let (s, c) = (angle / 2.0).sin_cos();
        compose([0.0; 3], [axis[0] * s, axis[1] * s, axis[2] * s, c], [1.0; 3])
    }

    /// `self` applied about the point `p` instead of the origin.
    pub fn about(&self, p: V3) -> Mat4 {
        Mat4::translation(p).mul(self).mul(&Mat4::translation([-p[0], -p[1], -p[2]]))
    }

    /// Inverse of an affine transform.
    pub fn inverse(&self) -> Mat4 {
        let m = &self.0;
        let (a, b, c) = (m[0], m[4], m[8]);
        let (d, e, f) = (m[1], m[5], m[9]);
        let (g, h, i) = (m[2], m[6], m[10]);
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        let k = 1.0 / det;
        let r = [
            (e * i - f * h) * k, (c * h - b * i) * k, (b * f - c * e) * k,
            (f * g - d * i) * k, (a * i - c * g) * k, (c * d - a * f) * k,
            (d * h - e * g) * k, (b * g - a * h) * k, (a * e - b * d) * k,
        ];
        let t = [m[12], m[13], m[14]];
        let ti = [
            -(r[0] * t[0] + r[1] * t[1] + r[2] * t[2]),
            -(r[3] * t[0] + r[4] * t[1] + r[5] * t[2]),
            -(r[6] * t[0] + r[7] * t[1] + r[8] * t[2]),
        ];
        Mat4([r[0], r[3], r[6], 0., r[1], r[4], r[7], 0., r[2], r[5], r[8], 0., ti[0], ti[1], ti[2], 1.])
    }
}

/// Translation, rotation (unit quaternion x, y, z, w) and scale as one transform: T R S.
pub fn compose(t: V3, q: [f64; 4], s: V3) -> Mat4 {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    let [x, y, z, w] = if n > 0.0 { q.map(|c| c / n) } else { [0.0, 0.0, 0.0, 1.0] };
    let r = [
        1. - 2. * (y * y + z * z), 2. * (x * y + z * w), 2. * (x * z - y * w),
        2. * (x * y - z * w), 1. - 2. * (x * x + z * z), 2. * (y * z + x * w),
        2. * (x * z + y * w), 2. * (y * z - x * w), 1. - 2. * (x * x + y * y),
    ];
    Mat4([
        r[0] * s[0], r[1] * s[0], r[2] * s[0], 0.,
        r[3] * s[1], r[4] * s[1], r[5] * s[1], 0.,
        r[6] * s[2], r[7] * s[2], r[8] * s[2], 0.,
        t[0], t[1], t[2], 1.,
    ])
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n > 0.0 { scale(a, 1.0 / n) } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_a_transform() {
        let m = compose([1.0, -2.0, 3.0], [0.3, -0.2, 0.5, 0.8], [1.5, 0.7, 2.0]);
        let p = [0.4, 5.0, -1.2];
        let back = m.inverse().point(m.point(p));
        assert!(norm(sub(back, p)) < 1e-12, "{back:?}");
    }

    #[test]
    fn rotation_turns_x_toward_y_about_z() {
        let p = Mat4::rotation([0.0, 0.0, 1.0], std::f64::consts::FRAC_PI_2).point([1.0, 0.0, 0.0]);
        assert!(norm(sub(p, [0.0, 1.0, 0.0])) < 1e-12, "{p:?}");
    }
}
