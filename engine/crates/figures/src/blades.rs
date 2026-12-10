//! Blades, made here, for either hand: a sword, a greatsword, a dagger and a knife.
//!
//! The packs' blades are game meshes, thin as a real blade, notched and bevelled: made a figure's
//! size they are thinner than a printer can lay down and come out ragged. These are plain and
//! printable by construction: a blade no thinner anywhere than the least wall (its edges that
//! thick, its middle a little more), tapering to a blunt point, a round bar for a crossguard, a
//! round grip and a ball for a pommel. The fist holds the grip just under the guard. Each is a closed solid in the held items' frame (see
//! [`crate::wear`]): metres at its real size, the grip at the origin, the blade along +Y (out past
//! the thumb), its edge forward (+Z), its flat across the fist (X).

use crate::grown::{blob, tube, wedge};
use crate::math::{V3, dot};

/// The blades (id, label).
pub(crate) const BLADES: &[(&str, &str)] = &[
    ("sword", "Sword"),
    ("greatsword", "Greatsword"),
    ("dagger", "Dagger"),
    ("knife", "Knife"),
];

pub(crate) fn label(id: &str) -> Option<&'static str> {
    BLADES.iter().find(|s| s.0 == id).map(|s| s.1)
}

/// What a blade is made of: (metres)
struct Spec {
    /// The grip runs from `grip.0` (below the fist) to `grip.1` (above it), this thick round.
    grip: (f64, f64, f64),
    /// Half the crossguard's length (0: none, a collar for a knife).
    guard: f64,
    /// The blade's length (from the guard) and half its width.
    length: f64,
    width: f64,
    /// Edged on one side only (a knife's back is its spine).
    single: bool,
    pommel: f64,
}

/// How far the fist reaches up the grip from its middle (the held items' origin), toward the
/// thumb: the grip ends there, so the hand is held just under the crossguard, as any blade is.
const FIST: f64 = 0.042;

/// Blade `id`, if it is one, no thinner anywhere than `wall` (metres at its real size).
pub(crate) fn make(id: &str, wall: f64) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    let s = match id {
        "sword" => Spec { grip: (-0.07, FIST, 0.016), guard: 0.1, length: 0.75, width: 0.024, single: false, pommel: 0.022 },
        "greatsword" => Spec { grip: (-0.22, FIST, 0.017), guard: 0.15, length: 1.05, width: 0.03, single: false, pommel: 0.026 },
        "dagger" => Spec { grip: (-0.05, FIST, 0.014), guard: 0.045, length: 0.24, width: 0.017, single: false, pommel: 0.017 },
        "knife" => Spec { grip: (-0.06, FIST, 0.015), guard: 0.0, length: 0.18, width: 0.016, single: true, pommel: 0.0 },
        _ => return None,
    };
    let mut out = Mesh::default();
    let (g0, g1, gr) = s.grip;
    // the guard: a round bar across the edges (or a collar)
    let bar = (0.012f64).max(wall * 0.6);
    let gy = g1 + bar * 0.9;
    if s.guard > 0.0 {
        out.add(wedge(&[([0.0, gy, -s.guard], bar * 1.1, bar), ([0.0, gy, s.guard], bar * 1.1, bar)]));
    } else {
        out.add(tube(&[([0.0, g1 - 0.005, 0.0], gr * 1.15), ([0.0, gy, 0.0], gr * 1.15)]));
    }
    // (in rings all along it, so the fist closes round the grip's surface, not its ends)
    let steps = ((g1 - g0) / 0.015).ceil() as usize;
    out.add(tube(&(0..=steps).map(|i| ([0.0, g0 + (g1 - g0) * i as f64 / steps as f64, 0.0], gr)).collect::<Vec<_>>()));
    if s.pommel > 0.0 {
        let r = s.pommel.max(wall * 0.7);
        out.add(blob([0.0, g0 - r * 0.6, 0.0], [r, r, r]));
    }
    out.add(blade(&s, gy, wall));
    Some((out.v, out.t))
}

/// The blade, from `y0` (in the guard) up its length: its edges `wall` thick, its middle (or a
/// knife's back) half as thick again; straight-sided, then curving in to a blunt point.
fn blade(s: &Spec, y0: f64, wall: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let e = (wall / 2.0).max(0.002);
    let spine = (e * 1.5).max(0.004);
    let w0 = s.width.max(wall * 1.25);
    // across the blade at `u` (0 at the guard, 1 the point): its outline round, (x, z)
    let section = |u: f64| -> Vec<[f64; 2]> {
        let tip = ((u - 0.72) / 0.28).max(0.0);
        let w = (w0 * (1.0 - 0.12 * u) * (1.0 - tip * tip).sqrt()).max(e * 1.2);
        let m = (spine * (1.0 - 0.3 * u)).max(e);
        if s.single {
            // the back straight, the edge curving up to meet it at the point
            let back = -w0 * 0.6;
            let edge = back + 2.0 * w;
            vec![[m, back], [e, edge], [-e, edge], [-m, back]]
        } else {
            vec![[m, 0.0], [e, w], [-e, w], [-m, 0.0], [-e, -w], [e, -w]]
        }
    };
    let rows = 24;
    let rings: Vec<Vec<V3>> = (0..=rows).map(|k| {
        let u = k as f64 / rows as f64;
        let y = y0 + s.length * u;
        section(u).into_iter().map(|[x, z]| [x, y, z]).collect()
    }).collect();
    loft(&rings)
}

/// A closed solid through rings of points (all the same size, in order), capped at both ends with
/// a fan from each end ring's middle. Facing out.
fn loft(rings: &[Vec<V3>]) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (m, n) = (rings.len(), rings[0].len());
    let mut v: Vec<V3> = rings.iter().flatten().copied().collect();
    let mut t = Vec::new();
    for k in 0..m - 1 {
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b, c, d) = ((k * n + i) as u32, (k * n + j) as u32, ((k + 1) * n + i) as u32, ((k + 1) * n + j) as u32);
            t.push([a, b, d]);
            t.push([a, d, c]);
        }
    }
    for (k, flip) in [(0, true), (m - 1, false)] {
        let mut mid = [0.0; 3];
        for p in &rings[k] {
            for c in 0..3 {
                mid[c] += p[c] / n as f64;
            }
        }
        let c = v.len() as u32;
        v.push(mid);
        for i in 0..n {
            let (a, b) = ((k * n + i) as u32, (k * n + (i + 1) % n) as u32);
            t.push(if flip { [c, b, a] } else { [c, a, b] });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_blade_is_closed_and_no_thinner_than_the_wall() {
        for (id, _) in BLADES {
            for wall in [0.004, 0.03] {
                let (v, t) = make(id, wall).unwrap();
                assert!(crate::wear::rim(&t).is_empty(), "{id} is open");
                assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
                // the blade's flat (X) is at least the wall across
                let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
                assert!(hi - lo >= wall * 0.99, "{id} thinner than the wall");
            }
        }
    }
}
