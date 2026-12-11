//! Hats made to fit the head they sit on: printable by construction, like the grown clothes.
//!
//! A hat is shaped round the head's own outline. Seen from above, a hat that slides down onto a
//! head can come no further in, each way round, than the furthest the head reaches that way
//! anywhere above where the hat's rim is: that outline (out by the hair under it and a little room,
//! rounded off) is the opening each of these is built up from, ring by ring, as one closed solid
//! (filled: what of it is inside the head is the head's). Domes follow the head over its top at
//! that distance; crowns, a top hat's or a fedora's sides, a helm's walls go straight up or out
//! from it. Brims are sheets round the hat made solid. All of it is made at rest round the head
//! and turns with it, fixed to the head bone.

use crate::math::{V3, add, dot, scale};
use crate::wear;

#[derive(Clone, Copy)]
pub(crate) enum Hat {
    Crown,
    GreatHelm,
    RoundHelm,
    Ballcap,
    Fedora,
    TopHat,
    /// A peaked hood: a roomy cowl round the head, its face opening a pointed arch under a peak
    /// over the brow (its mantle over the shoulders is grown, see [`crate::grown`]).
    PeakedHood,
}

/// Directions round the head the rings are made of (from the way the face looks, +Z, toward +X).
const N: usize = 96;

fn dir(i: usize) -> V3 {
    let a = std::f64::consts::TAU * i as f64 / N as f64;
    [a.sin(), 0.0, a.cos()]
}

/// The angle of direction `i` round from the front (degrees, -180..180).
fn angle(i: usize) -> f64 {
    let a = 360.0 * i as f64 / N as f64;
    if a > 180.0 { a - 360.0 } else { a }
}

/// A head to fit: its points at rest (the head's own, or the head in its place) and the box it fills.
pub(crate) struct Head<'a> {
    points: &'a [V3],
    /// The middle of the head's box.
    c: V3,
    /// Half the box's height.
    hy: f64,
    /// The highest the head (and hair) reaches.
    top: f64,
    lo: V3,
    /// Room left round the head: the hair on it and a little more.
    room: f64,
    /// The neck and shoulders below it (rest pose, no arms), for what comes down onto them.
    body: &'a [V3],
}

impl<'a> Head<'a> {
    pub fn new(points: &'a [V3], (lo, hi): (V3, V3), hair: f64) -> Head<'a> {
        let c = scale(add(lo, hi), 0.5);
        let top = points.iter().map(|p| p[1]).fold(hi[1], f64::max);
        Head { points, c, hy: (hi[1] - lo[1]) / 2.0, top, lo, room: hair + 0.003, body: &[] }
    }

    /// With the neck and shoulders below the head.
    pub fn on(mut self, body: &'a [V3]) -> Head<'a> {
        self.body = body;
        self
    }

    /// How far out from the head's middle line each way round the head's surface is near height
    /// `y`, moved out `r` all over (the head's level slices, each grown by a ball of that size):
    /// following the head in and out, unlike [`Head::fit`]. Rounded off round the ring.
    fn offset(&self, y: f64, r: f64) -> Vec<f64> {
        let mut raw = vec![0.0f64; N];
        let dirs: Vec<V3> = (0..N).map(dir).collect();
        for p in self.points {
            let dy = (p[1] - y).abs();
            if dy > r {
                continue;
            }
            let q = [p[0] - self.c[0], 0.0, p[2] - self.c[2]];
            let reach = (r * r - dy * dy).sqrt();
            for i in 0..N {
                raw[i] = raw[i].max(dot(q, dirs[i]) + reach);
            }
        }
        let mut out = raw.clone();
        for _ in 0..4 {
            let prev = out.clone();
            for i in 0..N {
                out[i] = ((prev[(i + N - 1) % N] + 2.0 * prev[i] + prev[(i + 1) % N]) / 4.0).max(raw[i]);
            }
        }
        out
    }

    /// How far the neck and shoulders reach each way round near height `y` (None: nothing there).
    fn body_reach(&self, y: f64) -> Option<Vec<f64>> {
        let near: Vec<&V3> = self.body.iter().filter(|p| (p[1] - y).abs() < 0.02).collect();
        if near.is_empty() {
            return None;
        }
        Some((0..N).map(|i| near.iter().map(|p| dot([p[0] - self.c[0], 0.0, p[2] - self.c[2]], dir(i))).fold(0.0, f64::max)).collect())
    }

    /// Height `k` of the way up the head's box from its middle (-1 the chin, 1 the crown).
    fn at(&self, k: f64) -> f64 {
        self.c[1] + k * self.hy
    }

    /// How far out from the head's middle line each way round (ring `ys`: the height each way) a
    /// hat must be to clear the head, `room` round it: the furthest out the head reaches that way
    /// anywhere above, or, within `room` below, as far as a ball of that size round it reaches.
    /// Rounded off round the ring, never in from that.
    fn fit(&self, ys: &[f64], room: f64) -> Vec<f64> {
        let mut raw = vec![0.0f64; N];
        let dirs: Vec<V3> = (0..N).map(dir).collect();
        for p in self.points {
            let q = [p[0] - self.c[0], 0.0, p[2] - self.c[2]];
            for i in 0..N {
                let dy = ys[i] - p[1];
                if dy > room {
                    continue;
                }
                let reach = (room * room - dy.max(0.0).powi(2)).sqrt();
                raw[i] = raw[i].max(dot(q, dirs[i]) + reach);
            }
        }
        let mut r = raw.clone();
        for _ in 0..6 {
            let prev = r.clone();
            for i in 0..N {
                r[i] = ((prev[(i + N - 1) % N] + 2.0 * prev[i] + prev[(i + 1) % N]) / 4.0).max(raw[i]);
            }
        }
        r
    }

    fn fit_level(&self, y: f64, room: f64) -> Vec<f64> {
        self.fit(&[y; N], room)
    }

    /// A ring round the head's middle line: each way round at height `y(i)`, `r(i)` out.
    fn ring(&self, y: impl Fn(usize) -> f64, r: impl Fn(usize) -> f64) -> Vec<V3> {
        (0..N).map(|i| { let d = dir(i); [self.c[0] + d[0] * r(i), y(i), self.c[2] + d[2] * r(i)] }).collect()
    }
}

/// Hat `h` on `head`, at rest. `wall`: the thinnest a wall may be.
pub(crate) fn make(h: Hat, head: &Head, wall: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let mut out = Mesh::default();
    match h {
        Hat::Crown => crown(head, wall, &mut out),
        Hat::TopHat => top_hat(head, &mut out),
        Hat::Fedora => fedora(head, &mut out),
        Hat::Ballcap => ballcap(head, &mut out),
        Hat::GreatHelm => helm(head, false, &mut out),
        Hat::RoundHelm => helm(head, true, &mut out),
        Hat::PeakedHood => peaked_hood(head, wall, &mut out),
    }
    (out.v, out.t)
}

#[derive(Default)]
struct Mesh {
    v: Vec<V3>,
    t: Vec<[u32; 3]>,
}

impl Mesh {
    fn add(&mut self, (v, t): (Vec<V3>, Vec<[u32; 3]>)) {
        let at = self.v.len() as u32;
        self.v.extend(v);
        self.t.extend(t.into_iter().map(|tr| tr.map(|i| i + at)));
    }
}

/// A royal crown: a band round the head above the brow, rising to points, a ball on each, a
/// jewel between them. Open on top (the head shows through it).
fn crown(head: &Head, wall: f64, out: &mut Mesh) {
    let y0 = head.at(0.42);
    let rin = head.fit_level(y0, head.room);
    let w = wall.max(0.014);
    let (band, spike, flare, points) = (0.045, 0.05, 0.25, 8.0);
    // the points: one at the front, evenly round
    let peak = |i: usize| { let u = (i as f64 * points / N as f64 + 0.5).fract(); (1.0 - (2.0 * u - 1.0).abs() * 1.3).max(0.0) };
    let ytop = |i: usize| y0 + band + spike * peak(i);
    let rings = vec![
        head.ring(|_| y0, |i| rin[i] + w + 0.006),
        head.ring(|_| y0 + 0.012, |i| rin[i] + w + 0.006),
        head.ring(|_| y0 + 0.016, |i| rin[i] + w + flare * 0.016),
        head.ring(ytop, |i| rin[i] + w + flare * (ytop(i) - y0)),
        head.ring(ytop, |i| rin[i] + flare * (ytop(i) - y0)),
        head.ring(|_| y0, |i| rin[i]),
    ];
    out.add(sweep(&rings, true));
    let step = N / points as usize;
    for i in (0..N).step_by(step) {
        // a ball on each point, a jewel on the band below each dip between them
        let d = dir(i);
        let r = rin[i] + w / 2.0 + flare * (ytop(i) - y0);
        out.add(crate::grown::blob([head.c[0] + d[0] * r, ytop(i) + w * 0.4, head.c[2] + d[2] * r], [w * 0.8; 3]));
        let j = i + step / 2;
        let d = dir(j);
        let r = rin[j] + w + flare * 0.03;
        out.add(crate::grown::blob([head.c[0] + d[0] * r, y0 + 0.03, head.c[2] + d[2] * r], [0.009, 0.009, 0.009]));
    }
}

/// A brim: a sheet round (or, `arc` Some(half-angle, degrees), across the front of) the hat, from
/// `inner` out each way round (or, `forward`, straight ahead: a cap's bill) by `width(i)`, at
/// height `y(i, u)` (`u` 0 at the hat, 1 at the edge), made `thick` thick downward.
#[allow(clippy::too_many_arguments)]
fn brim(head: &Head, arc: Option<f64>, forward: bool, inner: &[f64], width: impl Fn(usize) -> f64, y: impl Fn(usize, f64) -> f64, thick: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let rows = 6usize;
    let cols: Vec<usize> = match arc {
        None => (0..N).collect(),
        Some(half) => (0..N).filter(|&i| angle(i).abs() <= half + 1e-9).collect::<Vec<_>>(),
    };
    // (across the front: in order from one side round to the other)
    let mut cols = cols;
    if arc.is_some() {
        cols.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
    }
    let n = cols.len();
    let mut v = Vec::new();
    for r in 0..=rows {
        let u = r as f64 / rows as f64;
        for &i in &cols {
            let d = dir(i);
            let way = if forward { [0.0, 0.0, 1.0] } else { d };
            let (a, b) = (inner[i], width(i) * u);
            v.push([head.c[0] + d[0] * a + way[0] * b, y(i, u), head.c[2] + d[2] * a + way[2] * b]);
        }
    }
    let mut t = Vec::new();
    let across = if arc.is_none() { n } else { n - 1 };
    for r in 0..rows {
        for k in 0..across {
            let k2 = (k + 1) % n;
            let (a, b, c, d) = ((r * n + k) as u32, (r * n + k2) as u32, ((r + 1) * n + k) as u32, ((r + 1) * n + k2) as u32);
            t.push([a, b, d]);
            t.push([a, d, c]);
        }
    }
    // facing up (thickened down from there)
    let up: f64 = wear::normals(&v, &t).iter().map(|n| n[1]).sum();
    if up < 0.0 {
        for tr in &mut t {
            tr.swap(1, 2);
        }
    }
    wear::thicken(&mut v, &mut t, &mut Vec::new(), thick);
    (v, t)
}

fn top_hat(head: &Head, out: &mut Mesh) {
    let y0 = head.at(0.36);
    let rin = head.fit_level(y0, head.room);
    let r = |i: usize| rin[i] + 0.008;
    let h = 0.19;
    let rings = vec![
        head.ring(|_| y0, |i| r(i) + 0.004),
        head.ring(|_| y0 + 0.035, |i| r(i) + 0.004),
        head.ring(|_| y0 + 0.037, r),
        head.ring(|_| y0 + h * 0.55, |i| r(i) + 0.002),
        head.ring(|_| y0 + h, |i| r(i) + 0.014),
        head.ring(|_| y0 + h + 0.006, |i| r(i) + 0.008),
    ];
    out.add(sweep(&rings, false));
    // the brim, curled up at the sides
    let inner: Vec<f64> = (0..N).map(|i| r(i) * 0.6).collect();
    out.add(brim(head, None, false, &inner, |i| r(i) * 0.4 + 0.048, |i, u| {
        let s = angle(i).to_radians().sin();
        let k = ((u * (r(i) * 0.4 + 0.048) - r(i) * 0.4) / 0.048).max(0.0);
        y0 + 0.004 + k * k * (0.026 * s * s - 0.006 * (1.0 - s * s))
    }, 0.012));
}

fn fedora(head: &Head, out: &mut Mesh) {
    let y0 = head.at(0.34);
    let rin = head.fit_level(y0, head.room);
    let rout = |i: usize| rin[i] + 0.008;
    let h = (head.top + head.room - y0) + 0.04;
    let crease = 0.03;
    // pinched in at the front on either side of the crease
    let bump = |x: f64| (-(x / 18.0).powi(2)).exp();
    let pinch = |i: usize| 0.022 * (bump(angle(i) - 35.0) + bump(angle(i) + 35.0));
    let mut rings = Vec::new();
    for k in 0..=8 {
        let t = k as f64 / 8.0;
        let y = y0 + t * h;
        let clear = head.fit_level(y, head.room);
        let band = if t * h < 0.03 { 0.003 } else { 0.0 };
        rings.push(head.ring(|_| y, |i| (rout(i) * (1.0 - 0.08 * t) - pinch(i) * t * t + band).max(clear[i])));
    }
    // the top: in from the edge, down into the crease (deepest front to back)
    let edge: Vec<V3> = rings.last().unwrap().clone();
    for s in [0.9, 0.7, 0.45, 0.2] {
        rings.push((0..N).map(|i| {
            let c = angle(i).to_radians().cos();
            let p = edge[i];
            let y = y0 + h - 0.004 - crease * (1.0 - s * s) * (0.3 + 0.7 * c * c);
            [head.c[0] + (p[0] - head.c[0]) * s, y, head.c[2] + (p[2] - head.c[2]) * s]
        }).collect());
    }
    out.add(sweep(&rings, false));
    // the brim: snapped down at the front, up behind and at the sides
    let inner: Vec<f64> = (0..N).map(|i| rout(i) - 0.02).collect();
    out.add(brim(head, None, false, &inner, |_| 0.02 + 0.06, |i, u| {
        let a = angle(i).to_radians();
        let (c, s) = (a.cos(), a.sin());
        let k = ((u * 0.08 - 0.02) / 0.06).max(0.0);
        let front = if c > 0.0 { -0.03 } else { 0.012 };
        y0 + 0.002 + k * k * (front * c * c + 0.016 * s * s)
    }, 0.01));
}

fn ballcap(head: &Head, out: &mut Mesh) {
    // its rim: over the ears, lower behind, up on the brow
    let yb: Vec<f64> = (0..N).map(|i| { let c = angle(i).to_radians().cos(); head.at(0.38 + 0.12 * c - 0.04 * c * c) }).collect();
    let room = head.room + 0.012;
    let ytop = head.top + room * 0.98;
    let mut rings = Vec::new();
    let k_max = 14;
    for k in 0..=k_max {
        let t = (std::f64::consts::FRAC_PI_2 * k as f64 / k_max as f64).sin();
        let ys: Vec<f64> = yb.iter().map(|y| y + (ytop - y) * t).collect();
        let r = head.fit(&ys, room);
        rings.push(head.ring(|i| ys[i], |i| r[i]));
    }
    out.add(sweep(&rings, false));
    out.add(crate::grown::blob([head.c[0], ytop, head.c[2]], [0.009, 0.006, 0.009]));
    // the bill, from the rim forward and down
    let rim = head.fit(&yb, room);
    let inner: Vec<f64> = rim.iter().map(|r| r - 0.02).collect();
    let half = 80.0;
    let len = |i: usize| 0.02 + 0.085 * (angle(i) / half * 90.0).to_radians().cos().max(0.0).powf(0.6);
    out.add(brim(head, Some(half), true, &inner, len, |i, u| {
        let a = angle(i) / half;
        let l = (u * len(i) - 0.02).max(0.0);
        yb[i] - 0.15 * l - 0.03 * a * a * l / 0.085
    }, 0.01));
}

/// A knight's closed helm: round the whole head down past the chin, its walls straight, with eye
/// slits and a cross at the front; flat on top (a great helm) or domed (`round`).
fn helm(head: &Head, round: bool, out: &mut Mesh) {
    let room = head.room + 0.008;
    let yb = head.lo[1] - 0.035;
    let r = head.fit_level(yb, room);
    // rounded right round (a helm's walls do not follow the face)
    let mut r_s = r.clone();
    for _ in 0..12 {
        let prev = r_s.clone();
        for i in 0..N {
            r_s[i] = ((prev[(i + N - 1) % N] + 2.0 * prev[i] + prev[(i + 1) % N]) / 4.0).max(r[i]);
        }
    }
    let r = r_s;
    let (s0, s1) = (head.at(0.1), head.at(0.24));
    // eye slits either side of the front, a bar down the middle between them
    let slit = |i: usize| { let a = angle(i).abs(); if a > 5.0 && a < 62.0 { 0.01 } else { 0.0 } };
    let bar = |i: usize| if angle(i).abs() <= 4.0 { 0.005 } else { 0.0 };
    let mut rings = vec![
        head.ring(|_| yb, |i| r[i] + 0.008),
        head.ring(|_| yb + 0.012, |i| r[i] + 0.004 + bar(i)),
        head.ring(|_| yb + 0.03, |i| r[i] + bar(i)),
        head.ring(|_| s0 - 0.004, |i| r[i] + bar(i)),
        head.ring(|_| s0, |i| r[i] - slit(i) + bar(i)),
        head.ring(|_| s1, |i| r[i] - slit(i) + bar(i)),
        head.ring(|_| s1 + 0.004, |i| r[i] + 0.004 + bar(i)),
        head.ring(|_| s1 + 0.014, |i| r[i] + 0.004),
        head.ring(|_| s1 + 0.017, |i| r[i]),
    ];
    let top = head.top + room + 0.008;
    if round {
        let yd = head.at(0.35).max(s1 + 0.02);
        let dome_top = top + 0.02;
        for k in 1..=9 {
            let a = std::f64::consts::FRAC_PI_2 * k as f64 / 9.0;
            let y = yd + (dome_top - yd) * a.sin();
            let clear = head.fit_level(y, room);
            rings.push(head.ring(|_| y, |i| (r[i] * a.cos()).max(clear[i])));
        }
    } else {
        rings.push(head.ring(|_| top - 0.012, |i| r[i]));
        rings.push(head.ring(|_| top, |i| r[i] - 0.012));
    }
    out.add(sweep(&rings, false));
}

/// A peaked hood: cloth `wall` thick (or a little more) lying on the head, following it in and
/// out, the top drawn up into a soft point forward of the crown. The face opening is a rounded
/// triangle, its point on the forehead and widest at the jaw. Just below the jaw it comes in onto
/// the neck and ends in the cowl grown on the body under it (see `grown::cowl`), which closes the
/// front. Below the opening's top it is a sheet round the sides and back, thicker along the
/// opening (a rolled edge); from there up a dome over the head (filled, like the helms: what of it
/// is inside the head is the head's).
fn peaked_hood(head: &Head, wall: f64, out: &mut Mesh) {
    let room = head.room;
    let th = wall.max(0.006);
    let (off, back, lip) = (0.002, 0.003, 0.008);
    let reach = room + off + th;
    let y_p = head.at(0.4);
    let y_lo = head.lo[1];
    let y_c = y_lo;
    let y_bot = y_lo - 0.035;
    // the face opening's half-width (degrees round from the front) at height y: a rounded
    // triangle, its point up on the forehead, widest at the jaw (below it the cowl closes the front)
    let open = |y: f64| {
        if y >= y_c {
            (64.0 * ((y_p - y) / (y_p - y_c)).clamp(0.0, 1.0).powf(0.85)).max(1.5)
        } else {
            64.0
        }
    };
    let wrap = |a: f64| { let a = a.rem_euclid(360.0); if a > 180.0 { a - 360.0 } else { a } };
    // out beyond the head: a little looser behind, and the front edge standing out over the brow
    let extra = |a: f64, y: f64| {
        let a = wrap(a);
        back * (-a.to_radians().cos()).max(0.0) + lip * (-(a / 40.0).powi(2)).exp() * (-((y - y_p) / 0.04).powi(2)).exp()
    };
    let interp = |r: &[f64], a: f64| { let f = a.rem_euclid(360.0) / 360.0 * N as f64; let i = f.floor() as usize % N; let u = f - f.floor(); r[i] * (1.0 - u) + r[(i + 1) % N] * u };
    // (the head's slices, averaged with those just above and below it: a low-poly head ripples)
    // and, below where the head is widest, hanging from it mostly straight down (cloth does not
    // follow in under the jaw and the back of the skull)
    let smooth = |y: f64, r: f64| -> Vec<f64> {
        let (a, b, c) = (head.offset(y - 0.018, r), head.offset(y, r), head.offset(y + 0.018, r));
        let hang = head.fit_level(y, r);
        (0..N).map(|i| { let o = ((a[i] + 2.0 * b[i] + c[i]) / 4.0).max(b[i] * 0.97); o + 0.8 * (hang[i] - o).max(0.0) }).collect()
    };
    // below the jaw: in the front coming in onto the neck and chest, at the sides and behind
    // hanging straight down from the head until the shoulders and back come out under it, then on
    // them; never further out than a cone down from the jaw (what of the shoulders is out beyond
    // that, it goes into)
    let r_lo = smooth(y_lo, reach);
    let radius = |y: f64| -> Vec<f64> {
        if y >= y_lo {
            return smooth(y, reach);
        }
        let d = y_lo - y;
        let s = { let u = (d / 0.035).min(1.0); u * u * (3.0 - 2.0 * u) };
        // (averaged over a little height: the body's slices step)
        let body = match (head.body_reach(y - 0.01), head.body_reach(y), head.body_reach(y + 0.01)) {
            (Some(a), Some(b), Some(c)) => Some((0..N).map(|i| (a[i] + 2.0 * b[i] + c[i]) / 4.0).collect::<Vec<f64>>()),
            (_, b, _) => b,
        };
        let mut on: Vec<f64> = (0..N).map(|i| {
            let cone = r_lo[i] + 1.6 * d;
            body.as_ref().map_or(cone, |b| (b[i] + th * 0.5 + 0.002).min(cone))
        }).collect();
        for _ in 0..3 {
            let prev = on.clone();
            for i in 0..N {
                on[i] = (prev[(i + N - 1) % N] + 2.0 * prev[i] + prev[(i + 1) % N]) / 4.0;
            }
        }
        // (and over the last of it, its edge going in under the body's surface: no ledge)
        let sink = ((d - (y_lo - y_bot) + 0.015) / 0.015).clamp(0.0, 1.0);
        (0..N).map(|i| {
            let r = on[i].max(r_lo[i] * (1.0 - s));
            match &body {
                Some(b) if sink > 0.0 => r.min(b[i] + th * 0.5 + 0.002 - sink * (th * 1.5 + 0.002)),
                _ => r,
            }
        }).collect()
    };
    // the sheet round the sides and back: each level a loop out along its outside, back along its inside
    let m = 48usize;
    let mut ys: Vec<f64> = (0..5).map(|k| y_bot + (y_lo - y_bot) * k as f64 / 5.0).collect();
    ys.extend((0..=16).map(|k| y_lo + (y_p - 0.004 - y_lo) * k as f64 / 16.0));
    // (and each way round averaged with the levels just above and below it, over the head: what
    // is left of the head's steps)
    let mut rs: Vec<Vec<f64>> = ys.iter().map(|&y| radius(y)).collect();
    for _ in 0..3 {
        let prev = rs.clone();
        for k in 1..ys.len() - 1 {
            if ys[k] > y_lo {
                for i in 0..N {
                    rs[k][i] = (prev[k - 1][i] + 2.0 * prev[k][i] + prev[k + 1][i]) / 4.0;
                }
            }
        }
    }
    let mut loops: Vec<Vec<V3>> = Vec::new();
    for (&y, r) in ys.iter().zip(&rs) {
        let a0 = open(y);
        let outer = |i: usize| { let a = a0 + (360.0 - 2.0 * a0) * i as f64 / m as f64; (a, interp(&r, a) + extra(a, y)) };
        let at = |a: f64, rad: f64| { let ar = a.to_radians(); [head.c[0] + ar.sin() * rad, y, head.c[2] + ar.cos() * rad] };
        let mut l: Vec<V3> = (0..=m).map(|i| { let (a, r) = outer(i); at(a, r) }).collect();
        // (thicker along the face opening: a rolled edge)
        let roll = |i: usize| { let e = i.min(m - i) as f64 * (360.0 - 2.0 * a0) / m as f64; 1.0 + 0.9 * (-(e / 8.0).powi(2)).exp() };
        l.extend((0..=m).rev().map(|i| { let (a, r) = outer(i); at(a, (r - th * roll(i)).max(0.0)) }));
        loops.push(l);
    }
    out.add(sheet(&loops));
    // the dome from the opening's top up: close round the head, then the top of it drawn up
    // into a soft point a little forward of the crown, like cloth lifted there
    let yu = y_p + 0.03;
    let under = head.offset(yu, room);
    let mut rings = vec![head.ring(|_| yu, |i| under[i])];
    let y_s = *ys.last().unwrap();
    let last = rs.last().unwrap();
    let start = smooth(y_s, reach);
    let y_t = head.top + reach - 0.002;
    let (tip, wide, fwd) = (0.035, 0.085, 0.035);
    for k in 0..=14 {
        let f = k as f64 / 14.0;
        // (starting a little down inside the sheet's top: overlapping it, no seam)
        let y = y_s - 0.008 + (y_t - y_s + 0.008) * (f * std::f64::consts::FRAC_PI_2).sin();
        let fit = smooth(y, reach);
        rings.push((0..N).map(|i| {
            // (from the sheet's last level, its smoothing let go of on the way up)
            let r = fit[i] + extra(angle(i), y) + (last[i] - start[i]) * (1.0 - f);
            let d = dir(i);
            let p = [head.c[0] + d[0] * r, y, head.c[2] + d[2] * r];
            let off = ((p[0] - head.c[0]).powi(2) + (p[2] - head.c[2] - fwd).powi(2)).sqrt();
            [p[0], y + tip * (1.0 - off / wide).max(0.0).powf(1.6), p[2]]
        }).collect());
    }
    out.add(sweep(&rings, false));
}

/// A closed solid through loops, each out along a sheet's outside and back along its inside (the
/// same number of points each way), in order up: the sides between them, each end closed across
/// the sheet's thickness. Facing out.
fn sheet(loops: &[Vec<V3>]) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (k_n, n) = (loops.len(), loops[0].len());
    let m = n / 2 - 1;
    let v: Vec<V3> = loops.iter().flatten().copied().collect();
    let at = |k: usize, j: usize| (k * n + j % n) as u32;
    let mut t = Vec::new();
    for k in 0..k_n - 1 {
        for j in 0..n {
            let (a, b, c, d) = (at(k, j), at(k, j + 1), at(k + 1, j), at(k + 1, j + 1));
            t.push([a, b, d]);
            t.push([a, d, c]);
        }
    }
    // the ends: across from outside (j = i) to inside (j = n - 1 - i)
    for (k, flip) in [(0, false), (k_n - 1, true)] {
        for i in 0..m {
            let (o0, o1, i0, i1) = (at(k, i), at(k, i + 1), at(k, n - 1 - i), at(k, n - 2 - i));
            let (p, q) = ([o1, o0, i0], [o1, i0, i1]);
            if flip {
                t.push([p[0], p[2], p[1]]);
                t.push([q[0], q[2], q[1]]);
            } else {
                t.push(p);
                t.push(q);
            }
        }
    }
    let vol: f64 = t.iter().map(|tr| { let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]); dot(a, crate::cross(b, c)) }).sum();
    if vol < 0.0 {
        for tr in &mut t {
            tr.swap(1, 2);
        }
    }
    (v, t)
}

/// A closed surface through rings of points (each N round), in order: joined last to first
/// (`looped`: a band), or capped at both ends (a fan from each end ring's middle). Facing out.
fn sweep(rings: &[Vec<V3>], looped: bool) -> (Vec<V3>, Vec<[u32; 3]>) {
    let m = rings.len();
    let mut v: Vec<V3> = rings.iter().flatten().copied().collect();
    let mut t = Vec::new();
    let spans = if looped { m } else { m - 1 };
    for k in 0..spans {
        let k2 = (k + 1) % m;
        for i in 0..N {
            let j = (i + 1) % N;
            let (a, b, c, d) = ((k * N + i) as u32, (k * N + j) as u32, (k2 * N + i) as u32, (k2 * N + j) as u32);
            t.push([a, b, d]);
            t.push([a, d, c]);
        }
    }
    if !looped {
        for (k, flip) in [(0, true), (m - 1, false)] {
            let mid = scale(rings[k].iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / N as f64);
            let c = v.len() as u32;
            v.push(mid);
            for i in 0..N {
                let (a, b) = ((k * N + i) as u32, (k * N + (i + 1) % N) as u32);
                t.push(if flip { [c, b, a] } else { [c, a, b] });
            }
        }
    }
    let vol: f64 = t.iter().map(|tr| { let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]); dot(a, crate::cross(b, c)) }).sum();
    if vol < 0.0 {
        for tr in &mut t {
            tr.swap(1, 2);
        }
    }
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{norm, sub};

    #[test]
    fn every_hat_is_closed_and_clears_the_head() {
        for body in [crate::Body::Male, crate::Body::Female, crate::Body::Mannequin] {
            let t = crate::template(body).unwrap();
            let head_j = t.names.iter().position(|n| n == "Head").unwrap();
            let points: Vec<V3> = t.positions.iter().zip(&t.skin).filter(|(_, sk)| sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0 as usize == head_j).map(|(p, _)| *p).collect();
            let head = Head::new(&points, t.head_box, 0.016);
            for h in [Hat::Crown, Hat::GreatHelm, Hat::RoundHelm, Hat::Ballcap, Hat::Fedora, Hat::TopHat, Hat::PeakedHood] {
                let (v, tris) = make(h, &head, 0.006);
                assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
                assert!(wear::rim(&tris).is_empty(), "{body:?}: a hat is open");
                assert!(norm(sub(v[0], head.c)) < 0.5);
            }
        }
    }
}
