//! Solids made from flat outlines and from formulas: outlines resolved and extruded (straight,
//! twisted, lofted, swept, revolved), the primitive shapes, gears and threads.
//!
//! An outline is a set of shapes, each an outer ring (anticlockwise) and its holes (clockwise), in
//! millimetres on the plate. 2D work (fill rules, booleans, offsets) is the `flat` crate's, on its
//! 1 nm grid; faces over outlines are triangulated with every outline point used, so walls built
//! along an outline always meet the faces over it point for point.

pub mod cap;
pub mod gears;
pub mod heightfield;
pub mod layers;
pub mod profile;
pub mod revolve;
pub mod shapes;
pub mod stations;

pub type P2 = [f64; 2];
pub type P3 = [f64; 3];
pub type Ring = Vec<P2>;

/// An outer ring and its holes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub outer: Ring,
    pub holes: Vec<Ring>,
}

impl Shape {
    pub fn new(outer: Ring, holes: Vec<Ring>) -> Self {
        Shape { outer, holes }
    }
    /// The outer ring, then the holes.
    pub fn rings(&self) -> Vec<Ring> {
        std::iter::once(self.outer.clone()).chain(self.holes.iter().cloned()).collect()
    }
}

/// A triangle mesh with a name.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub v: Vec<P3>,
    pub f: Vec<[u32; 3]>,
    pub name: String,
    /// The colour (0xRRGGBB) the editor shows it in; None: the editor picks.
    pub color: Option<u32>,
}

impl Solid {
    pub fn new(v: Vec<P3>, f: Vec<[u32; 3]>, name: &str) -> Self {
        Solid { v, f, name: name.to_string(), color: None }
    }

    /// The same solid, shown in colour `rgb` (0xRRGGBB).
    pub fn colored(mut self, rgb: u32) -> Self {
        self.color = Some(rgb);
        self
    }

    /// Six times the signed volume (positive when the faces point outward).
    pub fn volume6(&self) -> f64 {
        self.f.iter().map(|t| det(self.v[t[0] as usize], self.v[t[1] as usize], self.v[t[2] as usize])).sum()
    }

    pub fn flip(&mut self) {
        for t in &mut self.f {
            t.swap(0, 2);
        }
    }
}

/// Separate solids in one mesh.
pub fn merge(parts: Vec<Solid>, name: &str) -> Solid {
    let mut out = Solid::new(Vec::new(), Vec::new(), name);
    for p in parts {
        let base = out.v.len() as u32;
        out.v.extend(p.v);
        out.f.extend(p.f.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    }
    out
}

pub(crate) fn det(a: P3, b: P3, c: P3) -> f64 {
    let x = cross(b, c);
    a[0] * x[0] + a[1] * x[1] + a[2] * x[2]
}

pub(crate) fn cross(b: P3, c: P3) -> P3 {
    [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]]
}

pub(crate) fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn norm3(a: P3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

pub(crate) fn norm2(a: P2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// Whether triangle `t` has an area (a cross product longer than 1e-12).
pub(crate) fn has_area(v: &[P3], t: &[u32; 3]) -> bool {
    let a = v[t[0] as usize];
    norm3(cross(sub3(v[t[1] as usize], a), sub3(v[t[2] as usize], a))) > 1e-12
}

/// A sum added up in pairs, as numpy adds up an array (so totals match the Python code's).
pub fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut r = 0.0;
        for &x in a {
            r += x;
        }
        r
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - n % 8 {
            for j in 0..8 {
                r[j] += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        res
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
    }
}

/// numpy's linspace: `n` values from `a` to `b`, the last exactly `b`.
pub fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![a];
    }
    let step = (b - a) / (n - 1) as f64;
    let mut out: Vec<f64> = (0..n).map(|i| i as f64 * step + a).collect();
    out[n - 1] = b;
    out
}

pub fn radians(d: f64) -> f64 {
    d * (std::f64::consts::PI / 180.0)
}

pub fn degrees(r: f64) -> f64 {
    r * (180.0 / std::f64::consts::PI)
}

/// numpy's float modulo: the result takes the sign of `b`.
pub fn np_mod(a: f64, b: f64) -> f64 {
    let m = a % b;
    if m != 0.0 && ((b < 0.0) != (m < 0.0)) { m + b } else { m }
}

/// Python's "{:g}" (six significant digits, trailing zeros dropped).
pub fn fmt_g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if !x.is_finite() {
        return format!("{x}");
    }
    let e = format!("{:.5e}", x);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let trim = |s: &str| -> String {
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
    };
    if (-4..6).contains(&exp) {
        let decimals = (5 - exp).max(0) as usize;
        trim(&format!("{:.*}", decimals, x))
    } else {
        format!("{}e{}{:02}", trim(mant), if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g_format_matches_python() {
        assert_eq!(fmt_g(2.0), "2");
        assert_eq!(fmt_g(1.25), "1.25");
        assert_eq!(fmt_g(0.5), "0.5");
        assert_eq!(fmt_g(123456.0), "123456");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(0.00001), "1e-05");
        assert_eq!(fmt_g(-3.5), "-3.5");
    }

    #[test]
    fn modulo_takes_the_divisor_sign() {
        assert_eq!(np_mod(-1.0, 3.0), 2.0);
        assert_eq!(np_mod(4.0, 3.0), 1.0);
    }
}
