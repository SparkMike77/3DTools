//! Hands made printable, and gauntlets made over them.
//!
//! A figure's fingers are far too thin to print apart, and the gaps between them and round what
//! they hold leave slivers. So the body's own hands are taken off at the wrist and made here
//! instead, in one of two poses: a fist (holding something, or punching) or an open hand. Each is
//! a few rounded solids in the posed hand's frame, sized by it: the back of the hand and the palm;
//! for a fist, the fingers curled round where a held item's grip goes (it passes through them,
//! no gap) and the thumb laid across the front of them; for an open hand, the fingers together,
//! a little toward the palm, and the thumb out to the side. A short plug at the wrist joins it to
//! the arm.
//!
//! Gauntlets are the same shapes grown out by the least wall, with plates over them (across the
//! back of the hand and the fingers, a ridge over the knuckles) and a cuff flaring up the forearm.

use crate::Template;
use crate::math::{Mat4, V3, add, dot, norm, scale, sub, unit};

/// Poses whose hands are fists (punches).
pub(crate) const FIST_POSES: &[&str] = &["Punch_Cross", "Punch_Jab", "Melee_Hook", "Melee_Hook_Rec"];

/// A rounded solid in the hand's own measure: x across (toward the index finger, in hand widths),
/// y along the hand (wrist to knuckles) and z out of the palm (both in hand lengths).
#[derive(Clone, Copy)]
enum Shape {
    /// A rounded box: centre, half-sizes, how square (1 an ellipsoid, less squarer).
    Block(V3, V3, f64),
    /// A rod from one point to another, this thick round (in hand lengths), its ends rounded.
    Rod(V3, V3, f64),
}

/// The shapes of a hand (`fist` or open), and, `armour`, a gauntlet's plates over it.
fn shapes(fist: bool, armour: bool) -> Vec<Shape> {
    use Shape::*;
    // a gauntlet's plate: a band round `of` (a block) at `y` along the hand, standing proud of it
    let band = |of: Shape, y: f64, thick: f64| match of {
        Block(c, r, e) => Block([c[0], y, c[2]], [r[0] + 0.035, thick, r[2] + 0.035], e.min(0.6)),
        rod => rod,
    };
    // the wrist, into the arm
    let mut s = vec![Block([0.0, 0.1, 0.0], [0.32, 0.26, 0.17], 0.8)];
    if fist {
        let palm = Block([0.0, 0.45, 0.02], [0.47, 0.5, 0.19], 0.6);
        // the fingers curled round the grip (0.62 along, 0.32 out of the palm)
        let curl = Block([0.0, 0.66, 0.3], [0.5, 0.36, 0.36], 0.7);
        s.extend([
            palm,
            curl,
            // the ball of the thumb, and the thumb across the front of the fingers
            Block([0.38, 0.28, 0.22], [0.16, 0.26, 0.16], 0.9),
            Rod([0.42, 0.36, 0.4], [0.04, 0.64, 0.66], 0.12),
        ]);
        if armour {
            // plates across the back of the hand, and over the curled fingers (a ring round
            // them for each finger)
            s.extend([band(palm, 0.28, 0.06), band(palm, 0.52, 0.06)]);
            for x in [-0.33, -0.11, 0.11, 0.33] {
                s.push(Block([x, 0.66, 0.3], [0.05, 0.39, 0.39], 0.7));
            }
        }
    } else {
        // the palm and the fingers together: one piece, wrist to fingertips (two pieces meeting
        // only at their rounded ends come apart once the figure is smoothed)
        let hand = Block([0.0, 0.9, 0.03], [0.47, 0.95, 0.14], 0.55);
        s.extend([
            hand,
            // the ball of the thumb, and the thumb out to the side and forward, both from well
            // inside the palm
            Block([0.3, 0.32, 0.08], [0.2, 0.26, 0.15], 0.9),
            Rod([0.22, 0.28, 0.08], [0.56, 0.78, 0.18], 0.13),
        ]);
        if armour {
            s.extend([0.3, 0.6, 0.9, 1.12, 1.36, 1.6].map(|y| band(hand, y, 0.06)));
        }
    }
    s
}

/// A hand's frame in the posed body: the wrist; across, along, out of the palm; its length and width.
struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
    len: f64,
    width: f64,
}

impl Frame {
    fn of(t: &Template, posed: &[Mat4], side: &str) -> Option<Frame> {
        let h = crate::hand(t, posed, side)?;
        let at = |n: &str| t.names.iter().position(|x| *x == format!("{n}_{side}")).map(|j| posed[j].origin());
        let width = norm(sub(at("index_01")?, at("pinky_01")?)) * 1.45 * t.hand_width;
        Some(Frame { o: h.wrist, x: h.across, y: h.fingers, z: h.palm, len: h.length, width })
    }
}

/// The made hands (`fists`: left, right) of the posed body.
pub(crate) fn solid(t: &Template, posed: &[Mat4], fists: [bool; 2]) -> Vec<(Vec<V3>, Vec<[u32; 3]>)> {
    let mut out = Vec::new();
    for (side, fist) in [("l", fists[0]), ("r", fists[1])] {
        let Some(f) = Frame::of(t, posed, side) else { continue };
        for s in shapes(fist, false) {
            out.push(mesh(&f, s, 0.0));
        }
    }
    out
}

/// Gauntlets on both hands: the hands grown out by `wall`, plates over them, and a cuff over the
/// wrist widening up the forearm (round the body's posed `points`).
pub(crate) fn gauntlets(t: &Template, points: &[V3], posed: &[Mat4], fists: [bool; 2], wall: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (mut v, mut tris) = (Vec::new(), Vec::new());
    let mut add_mesh = |(hv, ht): (Vec<V3>, Vec<[u32; 3]>)| {
        let at = v.len() as u32;
        v.extend(hv);
        tris.extend(ht.into_iter().map(|tr| tr.map(|i| i + at)));
    };
    let joint = |n: &str| t.names.iter().position(|x| x == n).map(|j| posed[j].origin());
    for (side, fist) in [("l", fists[0]), ("r", fists[1])] {
        let Some(f) = Frame::of(t, posed, side) else { continue };
        for s in shapes(fist, true) {
            add_mesh(mesh(&f, s, wall));
        }
        // the cuff: round the forearm from the wrist a third of the way to the elbow, out from its
        // line by the wall and, toward its top, more
        let (Some(wrist), Some(elbow)) = (joint(&format!("hand_{side}")), joint(&format!("lowerarm_{side}"))) else { continue };
        let up = unit(sub(elbow, wrist));
        let reach = 0.36 * norm(sub(elbow, wrist));
        let arm = format!("lowerarm_{side}");
        let mut cuff = Vec::new();
        for (i, p) in points.iter().enumerate().take(t.skin.len()) {
            let sk = &t.skin[i];
            if t.names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize] != arm {
                continue;
            }
            let s = dot(sub(*p, wrist), up);
            if !(-0.01..=reach).contains(&s) {
                continue;
            }
            let on = add(wrist, scale(up, s));
            let out = sub(*p, on);
            let flare = wall + wall.max(0.01) * (s / reach).max(0.0).powi(2);
            cuff.push(add(on, scale(unit(out), norm(out) + flare)));
        }
        if let Some(h) = hull(&cuff) {
            add_mesh(h);
        }
    }
    (v, tris)
}

/// Shape `s` in frame `f`, grown out `grow` all round. Closed, facing out.
fn mesh(f: &Frame, s: Shape, grow: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let m = |p: V3| [p[0] * f.width, p[1] * f.len, p[2] * f.len];
    let (local, tris) = match s {
        Shape::Block(c, r, e) => {
            let r = m(r);
            block(m(c), [r[0] + grow, r[1] + grow, r[2] + grow], e)
        }
        Shape::Rod(a, b, r) => rod(m(a), m(b), r * f.len + grow),
    };
    let v = local.iter().map(|p| add(f.o, add(scale(f.x, p[0]), add(scale(f.y, p[1]), scale(f.z, p[2]))))).collect();
    outward(v, tris)
}

/// x to the power `e`, keeping its sign.
fn spow(x: f64, e: f64) -> f64 {
    x.signum() * x.abs().powf(e)
}

/// A rounded box (a superellipsoid) at `c`, half-sizes `r`, `e` how square; its poles along y.
fn block(c: V3, r: V3, e: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (rings, segs) = (14usize, 24usize);
    let mut v = vec![[c[0], c[1] + r[1], c[2]]];
    for i in 1..rings {
        let a = std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * i as f64 / rings as f64;
        for j in 0..segs {
            let b = std::f64::consts::TAU * j as f64 / segs as f64;
            let (ca, sa) = (spow(a.cos(), e), spow(a.sin(), e));
            v.push([c[0] + r[0] * ca * spow(b.cos(), e), c[1] + r[1] * sa, c[2] + r[2] * ca * spow(b.sin(), e)]);
        }
    }
    v.push([c[0], c[1] - r[1], c[2]]);
    (v, sphere_tris(rings, segs))
}

/// A rod from `a` to `b`, `r` thick round, its ends rounded (a capsule).
fn rod(a: V3, b: V3, r: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let w = unit(sub(b, a));
    let u = unit(crate::cross(w, if w[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let n = crate::cross(w, u);
    let (rings, segs) = (14usize, 16usize);
    let mut v = vec![add(b, scale(w, r))];
    for i in 1..rings {
        let t = std::f64::consts::PI * i as f64 / rings as f64;
        // the first half round b, the rest round a
        let base = if i * 2 <= rings { b } else { a };
        for j in 0..segs {
            let s = std::f64::consts::TAU * j as f64 / segs as f64;
            let round = add(scale(u, s.cos()), scale(n, s.sin()));
            v.push(add(add(base, scale(w, r * t.cos())), scale(round, r * t.sin())));
        }
    }
    v.push(sub(a, scale(w, r)));
    (v, sphere_tris(rings, segs))
}

/// The triangles of a pole, `rings - 1` rings of `segs` points and a pole.
fn sphere_tris(rings: usize, segs: usize) -> Vec<[u32; 3]> {
    let ring = |i: usize, j: usize| (1 + (i - 1) * segs + j % segs) as u32;
    let last = (1 + (rings - 1) * segs) as u32;
    let mut t = Vec::new();
    for j in 0..segs {
        t.push([0, ring(1, j + 1), ring(1, j)]);
        t.push([last, ring(rings - 1, j), ring(rings - 1, j + 1)]);
    }
    for i in 1..rings - 1 {
        for j in 0..segs {
            let (a, b, c, d) = (ring(i, j), ring(i, j + 1), ring(i + 1, j), ring(i + 1, j + 1));
            t.push([a, b, d]);
            t.push([a, d, c]);
        }
    }
    t
}

/// The convex hull of `pts`, closed, facing out, holding only the points on it.
fn hull(pts: &[V3]) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    if pts.len() < 4 {
        return None;
    }
    let tris = spatial::hull::hull3d(pts).ok()?;
    if tris.is_empty() {
        return None;
    }
    let mut new = vec![u32::MAX; pts.len()];
    let mut v = Vec::new();
    let t: Vec<[u32; 3]> = tris.iter().map(|tr| tr.map(|i| {
        if new[i as usize] == u32::MAX {
            new[i as usize] = v.len() as u32;
            v.push(pts[i as usize]);
        }
        new[i as usize]
    })).collect();
    Some(outward(v, t))
}

/// Facing out: by the sign of the volume it encloses.
fn outward(v: Vec<V3>, t: Vec<[u32; 3]>) -> (Vec<V3>, Vec<[u32; 3]>) {
    let c = scale(v.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / v.len() as f64);
    let vol: f64 = t.iter().map(|tr| { let (a, b, d) = (sub(v[tr[0] as usize], c), sub(v[tr[1] as usize], c), sub(v[tr[2] as usize], c)); dot(a, crate::cross(b, d)) }).sum();
    let t = if vol < 0.0 { t.into_iter().map(|tr| [tr[0], tr[2], tr[1]]).collect() } else { t };
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether hand-measure point `p` is inside shape `s` (x in hand widths; `w` the width over the length).
    fn inside(s: Shape, p: V3, w: f64) -> bool {
        let m = |q: V3| [q[0] * w, q[1], q[2]];
        let p = m(p);
        match s {
            Shape::Block(c, r, e) => {
                let (c, r) = (m(c), m(r));
                let f = |k: usize| ((p[k] - c[k]) / r[k]).abs().powf(2.0 / e);
                (f(0) + f(2)) + f(1) <= 1.0
            }
            Shape::Rod(a, b, r) => {
                let (a, b) = (m(a), m(b));
                let d = sub(b, a);
                let t = (dot(sub(p, a), d) / dot(d, d)).clamp(0.0, 1.0);
                norm(sub(p, add(a, scale(d, t)))) <= r
            }
        }
    }

    /// No narrow neck anywhere from the wrist to the fingertips: across most of the hand's width
    /// it is solid all the way (a neck the smoothing would part, or too thin to print).
    #[test]
    fn hands_are_solid_wrist_to_fingertips() {
        let w = 0.85;
        for (fist, to) in [(false, 1.7), (true, 0.9)] {
            let s = shapes(fist, false);
            let mut y = 0.0;
            while y <= to {
                for x in [-0.3, -0.15, 0.0, 0.15, 0.3] {
                    assert!(s.iter().any(|&sh| inside(sh, [x, y, 0.03], w)), "fist {fist}: a gap at ({x}, {y})");
                }
                y += 0.02;
            }
        }
    }

    #[test]
    fn hands_and_gauntlets_are_closed() {
        let t = crate::template(crate::Body::Male).unwrap();
        for fist in [false, true] {
            for (v, tris) in solid(t, &t.rest, [fist, fist]) {
                assert!(crate::wear::rim(&tris).is_empty());
                assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
            }
            let (v, tris) = gauntlets(t, &t.positions, &t.rest, [fist, fist], 0.01);
            assert!(!v.is_empty() && crate::wear::rim(&tris).is_empty());
        }
    }
}
