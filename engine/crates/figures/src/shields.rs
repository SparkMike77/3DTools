//! Shields, made here, for either hand: a buckler, a heater, a round shield and a tower shield.
//!
//! Each is a closed solid in the held items' frame (see [`crate::wear`]): metres at its real size,
//! the grip at the origin running along +Y (the way the fist holds it, out past the thumb). The
//! shield lies in the plane of the grip and the fingers, its top toward the wrist (along the
//! forearm, as a strapped shield is), its face out past the back of the hand. Made facing +Z, up
//! +Y, the grip along X, then turned so (and, where the dress puts it, turned half round so the face
//! is on the outside of the fist, away from the body). The fist closes round a bar on two posts from the back of
//! the shield; the shield's face is curved out (domed, or bent round its upright for a
//! tower shield), with a raised rim and a boss over the fist on the round ones.

use crate::grown::{blob, tube};
use crate::math::{V3, dot};

/// The shields (id, label).
pub(crate) const SHIELDS: &[(&str, &str)] = &[
    ("buckler", "Buckler"),
    ("heater_shield", "Heater shield"),
    ("round_shield", "Round shield"),
    ("tower_shield", "Tower shield"),
];

pub(crate) fn label(id: &str) -> Option<&'static str> {
    SHIELDS.iter().find(|s| s.0 == id).map(|s| s.1)
}

/// How far in front of the grip the back of a shield is (clear of the knuckles round it).
const BACK: f64 = 0.05;

/// Shield `id`, if it is one.
pub(crate) fn make(id: &str) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    let circle = |r: f64| -> Vec<[f64; 2]> { (0..64).map(|i| { let a = std::f64::consts::TAU * i as f64 / 64.0; [r * a.cos(), r * a.sin()] }).collect() };
    let mut out = Mesh::default();
    let (outline, thick, bulge, cyl, rim, boss) = match id {
        "buckler" => (circle(0.17), 0.008, 0.03, false, 0.006, Some(0.06)),
        "round_shield" => (circle(0.38), 0.012, 0.04, false, 0.01, Some(0.075)),
        "heater_shield" => (heater(0.29, 0.3, 0.44), 0.012, 0.05, true, 0.008, None),
        "tower_shield" => (rounded_rect(0.28, 0.56, 0.05), 0.014, 0.07, true, 0.01, None),
        _ => return None,
    };
    let (v, t, front) = plate(&outline, thick, bulge, cyl, rim);
    out.add((v, t));
    if let Some(r) = boss {
        out.add(blob([0.0, 0.0, front - 0.01], [r, r, r * 0.6]));
    }
    // the grip: a bar in the fist, on a post at each end into the back
    let h = 0.055;
    out.add(tube(&[([-h - 0.012, 0.0, 0.0], 0.013), ([h + 0.012, 0.0, 0.0], 0.013)]));
    for x in [-h, h] {
        out.add(tube(&[([x, 0.0, -0.004], 0.011), ([x, 0.0, BACK + thick * 0.5], 0.011)]));
    }
    // into the hand's frame: across (X) along the grip, up (Y) toward the wrist, the face out past
    // the back of the hand (a turn: it stays the right way out)
    Some((out.v.iter().map(|p| [-p[2], p[0], -p[1]]).collect(), out.t))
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

/// A heater's outline: flat across the top (`half` wide either side, `top` up), straight down the
/// sides to the middle, then curving in to a point `point` down.
fn heater(half: f64, top: f64, point: f64) -> Vec<[f64; 2]> {
    let n = 20;
    let mut right = Vec::new();
    for i in 0..n {
        right.push([half, top - top * i as f64 / n as f64]);
    }
    for i in 0..n {
        let a = i as f64 / n as f64;
        right.push([half * (1.0 - a.powf(1.6)), -point * (a * std::f64::consts::FRAC_PI_2).sin()]);
    }
    // down the right side to the point, up the left, back across the top
    let mut p = right.clone();
    p.push([0.0, -point]);
    p.extend(right.iter().rev().map(|q| [-q[0], q[1]]));
    for i in 1..n {
        p.push([-half + 2.0 * half * i as f64 / n as f64, top]);
    }
    p
}

/// A rectangle `w` either side, `h` up and down, its corners rounded `r`.
fn rounded_rect(w: f64, h: f64, r: f64) -> Vec<[f64; 2]> {
    let mut p = Vec::new();
    let corners = [(w - r, h - r, 0.0), (-w + r, h - r, 90.0), (-w + r, -h + r, 180.0), (w - r, -h + r, 270.0)];
    for (k, &(cx, cy, a0)) in corners.iter().enumerate() {
        for i in 0..=8 {
            let a = (a0 + 90.0 * i as f64 / 8.0).to_radians();
            p.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
        // along the side to the next corner
        let (nx, ny, _) = corners[(k + 1) % 4];
        let end = { let a = (a0 + 90.0f64).to_radians(); [cx + r * a.cos(), cy + r * a.sin()] };
        let next = { let a = (a0 + 90.0f64).to_radians(); [nx + r * a.cos(), ny + r * a.sin()] };
        for i in 1..12 {
            let s = i as f64 / 12.0;
            p.push([end[0] + (next[0] - end[0]) * s, end[1] + (next[1] - end[1]) * s]);
        }
    }
    p
}

/// A curved plate of this outline (anticlockwise seen from the front), `thick` thick, its face
/// bowed out `bulge` in the middle (`cyl`: bent round its upright only), a raised rim `rim` round
/// its edge. Closed. Also returns how far forward its face is in the middle.
fn plate(outline: &[[f64; 2]], thick: f64, bulge: f64, cyl: bool, rim: f64) -> (Vec<V3>, Vec<[u32; 3]>, f64) {
    let n = outline.len();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in outline {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let half = [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0];
    let mid = [(hi[0] + lo[0]) / 2.0, (hi[1] + lo[1]) / 2.0];
    // how far out the face is at (x, y): bowed out most in the middle
    let bow = |x: f64, y: f64| -> f64 {
        let q = if cyl { ((x - mid[0]) / half[0]).powi(2) } else { ((x - mid[0]) / half[0]).powi(2) + ((y - mid[1]) / half[1]).powi(2) };
        bulge * (1.0 - q.min(1.0))
    };
    // rings from the edge in: (scale toward the middle, raised by)
    let front_rings = [(1.0, 0.0), (1.0, rim), (0.95, rim), (0.92, 0.0), (0.7, 0.0), (0.45, 0.0), (0.2, 0.0)];
    let back_rings = [(1.0, 0.0), (0.6, 0.0), (0.25, 0.0)];
    let at = |p: [f64; 2], s: f64| [mid[0] + (p[0] - mid[0]) * s, mid[1] + (p[1] - mid[1]) * s];
    let mut v: Vec<V3> = Vec::new();
    for &(s, up) in &front_rings {
        for p in outline {
            let q = at(*p, s);
            v.push([q[0], q[1], BACK + thick + bow(q[0], q[1]) + up]);
        }
    }
    let front_mid = BACK + thick + bow(mid[0], mid[1]);
    v.push([mid[0], mid[1], front_mid]);
    let back0 = v.len();
    for &(s, _) in &back_rings {
        for p in outline {
            let q = at(*p, s);
            v.push([q[0], q[1], BACK + bow(q[0], q[1])]);
        }
    }
    v.push([mid[0], mid[1], BACK + bow(mid[0], mid[1])]);
    let mut t = Vec::new();
    let ring = |base: usize, k: usize, i: usize| (base + k * n + i % n) as u32;
    let fan = |t: &mut Vec<[u32; 3]>, base: usize, rings: usize, centre: usize| {
        for k in 0..rings - 1 {
            for i in 0..n {
                let (a, b, c, d) = (ring(base, k, i), ring(base, k, i + 1), ring(base, k + 1, i), ring(base, k + 1, i + 1));
                t.push([a, b, d]);
                t.push([a, d, c]);
            }
        }
        for i in 0..n {
            t.push([ring(base, rings - 1, i), ring(base, rings - 1, i + 1), centre as u32]);
        }
    };
    fan(&mut t, 0, front_rings.len(), back0 - 1);
    let back_mid = v.len() - 1;
    let before = t.len();
    fan(&mut t, back0, back_rings.len(), back_mid);
    // (the back faces the other way)
    for tr in &mut t[before..] {
        tr.swap(1, 2);
    }
    // the edge: the front's outer ring to the back's
    for i in 0..n {
        let (a, b, c, d) = (ring(0, 0, i), ring(0, 0, i + 1), ring(back0, 0, i), ring(back0, 0, i + 1));
        t.push([a, c, d]);
        t.push([a, d, b]);
    }
    // facing out: by the sign of the volume it encloses
    let vol: f64 = t.iter().map(|tr| { let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]); dot(a, crate::cross(b, c)) }).sum();
    if vol < 0.0 {
        for tr in &mut t {
            tr.swap(1, 2);
        }
    }
    (v, t, front_mid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shield_is_closed() {
        for (id, _) in SHIELDS {
            let (v, t) = make(id).unwrap();
            assert!(crate::wear::rim(&t).is_empty(), "{id} is open");
            assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
        }
    }
}
