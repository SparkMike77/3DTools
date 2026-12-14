//! A tailor's measurements of a body (3DTools FigureBuilder's measurement sheet): round the head,
//! neck, chest, waist, hips, thigh, calf and upper arm as a tape lies (the convex hull of the
//! body's cross-section there: a tape bridges hollows), and the height, inseam, arm length and
//! shoulder width. Taken on the body in its rest pose (a T-pose, the arms out level), where the
//! arms are clear of the trunk.

use crate::math::{Mat4, V3};

/// A measurement: key, label, metres.
pub type Entry = (&'static str, &'static str, f64);

/// The points where the triangles cross the plane `axis` = `value`, as the other two
/// coordinates (for x: (y, z); y: (x, z); z: (x, y)).
pub fn slice(v: &[V3], tris: &[[u32; 3]], axis: usize, value: f64) -> Vec<[f64; 2]> {
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let mut out = Vec::new();
    for t in tris {
        let p = t.map(|i| v[i as usize]);
        for e in 0..3 {
            let (p0, p1) = (p[e], p[(e + 1) % 3]);
            let (d0, d1) = (p0[axis] - value, p1[axis] - value);
            if (d0 < 0.0) != (d1 < 0.0) {
                let s = d0 / (d0 - d1);
                out.push([p0[a] + (p1[a] - p0[a]) * s, p0[b] + (p1[b] - p0[b]) * s]);
            }
        }
    }
    out
}

/// The length round the convex hull of `pts` (a tape pulled round them).
pub fn hull_perimeter(pts: &[[f64; 2]]) -> f64 {
    let mut p: Vec<[f64; 2]> = pts.to_vec();
    if p.len() < 3 {
        return 0.0;
    }
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut hull: Vec<[f64; 2]> = Vec::with_capacity(p.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in iter {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0 {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    let n = hull.len();
    (0..n).map(|i| {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }).sum()
}

/// The tape round the points of the slice that `keep` takes.
fn round(v: &[V3], tris: &[[u32; 3]], axis: usize, value: f64, keep: &dyn Fn([f64; 2]) -> bool) -> f64 {
    let pts: Vec<[f64; 2]> = slice(v, tris, axis, value).into_iter().filter(|p| keep(*p)).collect();
    hull_perimeter(&pts)
}

/// The largest (or, `least`, smallest) tape over `steps` levels from `y0` to `y1`.
fn over(y0: f64, y1: f64, steps: usize, least: bool, f: &dyn Fn(f64) -> f64) -> f64 {
    let mut best = if least { f64::INFINITY } else { 0.0 };
    for i in 0..=steps {
        let m = f(y0 + (y1 - y0) * i as f64 / steps as f64);
        if m > 0.0 {
            best = if least { best.min(m) } else { best.max(m) };
        }
    }
    if best.is_finite() { best } else { 0.0 }
}

/// The measurements of the body `v` (rest pose, the model's units, Y up, facing +Z, its left +X),
/// its joints in `world` by name `at`, scaled by `k` to metres. `head`: the points of its head.
pub(crate) fn measure(v: &[V3], tris: &[[u32; 3]], at: &dyn Fn(&str) -> Option<Mat4>, head: &[V3], k: f64, height: f64) -> Vec<Entry> {
    let y = |n: &str| at(n).map_or(0.0, |m| m.origin()[1]);
    let x = |n: &str| at(n).map_or(0.0, |m| m.origin()[0]);
    let dist = |a: &str, b: &str| match (at(a), at(b)) {
        (Some(p), Some(q)) => {
            let (p, q) = (p.origin(), q.origin());
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        }
        _ => 0.0,
    };
    let floor = v.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let knee = y("calf_l");
    let ankle = y("foot_l");
    // the crotch: the lowest of the body on its middle, above the knees
    let crotch = v.iter().filter(|p| p[0].abs() < 0.006 && p[1] > knee).map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let crotch = if crotch.is_finite() { crotch } else { y("pelvis") - 0.1 };
    // the trunk, clear of the arms: within the shoulders
    let trunk = 0.95 * x("upperarm_l").abs();
    let in_trunk = move |p: [f64; 2]| p[0].abs() < trunk;
    let mut out: Vec<Entry> = vec![("height", "Height", height)];
    // round the head: the largest above the ears, below the crown
    if !head.is_empty() {
        let (lo, hi) = head.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let (hx0, hx1) = head.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        let (cx, half) = ((hx0 + hx1) / 2.0, (hx1 - hx0) / 2.0 + 0.01);
        let h = hi - lo;
        let near = move |p: [f64; 2]| (p[0] - cx).abs() < half;
        out.push(("head", "Head (round)", k * over(lo + 0.62 * h, hi - 0.03 * h, 12, false, &|yy| round(v, tris, 1, yy, &near))));
        // the neck, halfway up it: what is within a neck's reach of its middle line (the slice
        // also cuts the shoulders' slope behind and the jaw in front)
        let ny = (y("neck_01") + y("Head")) / 2.0;
        let nz = at("neck_01").zip(at("Head")).map_or(0.0, |(a, b)| (a.origin()[2] + b.origin()[2]) / 2.0);
        let reach = 0.42 * (hx1 - hx0);
        out.push(("neck", "Neck (round)", k * round(v, tris, 1, ny, &move |p| ((p[0] - cx).powi(2) + (p[1] - nz).powi(2)).sqrt() < reach)));
    }
    let (s1, s2, s3, nk) = (y("spine_01"), y("spine_02"), y("spine_03"), y("neck_01"));
    out.push(("chest", "Chest / bust (round, fullest)", k * over(s2, s3 + 0.25 * (nk - s3), 16, false, &|yy| round(v, tris, 1, yy, &in_trunk))));
    out.push(("waist", "Waist (round, narrowest)", k * over(s1, s2 + 0.3 * (s3 - s2), 16, true, &|yy| round(v, tris, 1, yy, &in_trunk))));
    out.push(("hip", "Hips (round, fullest)", k * over(crotch + 0.01, y("pelvis") + 0.3 * (s1 - y("pelvis")), 16, false, &|yy| round(v, tris, 1, yy, &in_trunk))));
    let left_leg = |p: [f64; 2]| p[0] > 0.004 && p[0] < 0.4;
    out.push(("thigh", "Thigh (round, fullest)", k * over(crotch - 0.25 * (crotch - knee), crotch - 0.01, 10, false, &|yy| round(v, tris, 1, yy, &left_leg))));
    out.push(("calf", "Calf (round, fullest)", k * over(ankle + 0.3 * (knee - ankle), knee, 12, false, &|yy| round(v, tris, 1, yy, &left_leg))));
    // the upper arm, across it halfway out (the arms lie along x)
    let mid = (x("upperarm_l") + x("lowerarm_l")) / 2.0;
    out.push(("upper_arm", "Upper arm (round)", k * round(v, tris, 0, mid, &|_| true)));
    out.push(("inseam", "Inseam (crotch to floor)", k * (crotch - floor)));
    out.push(("arm", "Arm length (shoulder to wrist)", k * dist("upperarm_l", "hand_l")));
    out.push(("shoulders", "Shoulder width (joint to joint)", k * dist("upperarm_l", "upperarm_r")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed cylinder: radius `r`, from y 0 to `h`, `n` sides.
    fn cylinder(r: f64, h: f64, n: usize) -> (Vec<V3>, Vec<[u32; 3]>) {
        let mut v = Vec::new();
        for ring in [0.0, h] {
            for i in 0..n {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                v.push([r * a.cos(), ring, r * a.sin()]);
            }
        }
        let mut t = Vec::new();
        for i in 0..n {
            let (a, b) = (i as u32, ((i + 1) % n) as u32);
            t.push([a, b + n as u32, b]);
            t.push([a, a + n as u32, b + n as u32]);
        }
        (v, t)
    }

    #[test]
    fn a_tape_round_known_shapes() {
        // a cylinder: 2 pi r, to within 0.5 % (its many sides' polygon is a little shorter)
        let (v, t) = cylinder(0.15, 1.0, 96);
        let c = hull_perimeter(&slice(&v, &t, 1, 0.5));
        let want = std::f64::consts::TAU * 0.15;
        assert!((c - want).abs() < 0.005 * want, "cylinder {c}, want {want}");
        // a square's corners and a hollow (a star): the tape bridges the hollow, round the corners
        let star: Vec<[f64; 2]> = (0..10).map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 10.0;
            let r = if i % 2 == 0 { 1.0 } else { 0.4 };
            [r * a.cos(), r * a.sin()]
        }).collect();
        let pentagon = 5.0 * 2.0 * (std::f64::consts::PI / 5.0).sin();
        assert!((hull_perimeter(&star) - pentagon).abs() < 1e-9);
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0], [1.0, 1.0], [1.0, 0.0]];
        assert!((hull_perimeter(&square) - 8.0).abs() < 1e-12);
        // across the cylinder's axis: its side, a rectangle 2r by h
        let side = hull_perimeter(&slice(&v, &t, 0, 0.0));
        assert!((side - (2.0 * 0.3 + 2.0 * 1.0)).abs() < 0.005 * 2.6, "side {side}");
    }
}
