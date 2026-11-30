//! Gears and threads, as closed solids standing on z = 0 (millimetres, Z up).
//!
//! Spur gears have true involute flanks from the base circle to the tip, a straight radial flank
//! below the base circle where the root is deeper, and a plain arc at the root and the tip; a
//! helix angle twists the extrusion. Racks have the matching straight flanks. Two gears mesh when
//! they share a module; their centres sit (d1 + d2) / 2 apart, d = module x teeth.
//!
//! Worms and threads are surfaces of revolution whose radius follows a tooth profile along a
//! helix: r(theta, z) = profile((z - lead * theta / 2 pi) mod pitch), built as stations (rings at
//! rising heights) joined by walls, with bores and hexagons as further rings, so each is one clean
//! solid without a boolean. A worm wheel is a helical gear leaning by the worm's lead angle.

use std::f64::consts::PI;

use crate::cap::cap;
use crate::profile::{fill, solid, Fill, TOL};
use crate::stations::{build, turning_extrude};
use crate::{degrees, fmt_g, linspace, np_mod, radians, P2, P3, Ring, Solid};

fn circle(r: f64, n: usize) -> Ring {
    (0..n).map(|k| {
        let t = 2.0 * PI * k as f64 / n as f64;
        [t.cos() * r, t.sin() * r]
    }).collect()
}

/// The outline of an involute spur gear centred on the origin, anticlockwise.
pub fn spur_outline(module: f64, teeth: i64, pressure_angle: f64, backlash: f64, clearance: f64, flank_points: usize) -> Result<Ring, String> {
    let (m, z) = (module, teeth);
    if m <= 0.0 || z < 4 {
        return Err("a gear needs a module above 0 and at least 4 teeth".into());
    }
    let a = radians(pressure_angle);
    let r = m * z as f64 / 2.0;
    let (rb, ra, rf) = (r * a.cos(), r + m, r - (1.0 + clearance) * m);
    if rf <= 0.0 {
        return Err("too few teeth for this module: the root would pass the centre".into());
    }
    let start = rb.max(rf);
    let t = linspace(((start / rb).powi(2) - 1.0).max(0.0).sqrt(), ((ra / rb).powi(2) - 1.0).sqrt(), flank_points);
    let rad: Vec<f64> = t.iter().map(|t| rb * (1.0 + t * t).sqrt()).collect();
    let inv_a = a.tan() - a;
    let psi = (PI * m / 2.0 - backlash) / (2.0 * r);   // half the tooth's angle at the pitch circle
    let ang: Vec<f64> = t.iter().map(|t| psi + inv_a - (t - t.atan())).collect();
    let last = ang[ang.len() - 1];
    if last <= 0.0 {
        return Err("the teeth come to a point before the tip: use more backlash-free settings or fewer teeth".into());
    }
    let pitch = 2.0 * PI / z as f64;
    let mut pts: Ring = Vec::new();
    for k in 0..z {
        let c = k as f64 * pitch;
        let mut rising: Ring = Vec::new();
        if rf < rb {
            // straight down to the root circle below the base circle
            rising.push([rf * (c - ang[0]).cos(), rf * (c - ang[0]).sin()]);
        }
        rising.extend(rad.iter().zip(&ang).map(|(r, g)| [r * (c - g).cos(), r * (c - g).sin()]));
        let tip = &linspace(c - last, c + last, 4)[1..3];
        let (c2, s2) = ((2.0 * c).cos(), (2.0 * c).sin());
        let falling: Ring = rising.iter().rev().map(|p| [p[0] * c2 + p[1] * s2, p[0] * s2 + p[1] * -c2]).collect();
        let (root_from, root_to) = (c + ang[0], c + pitch - ang[0]);
        pts.extend(&rising);
        pts.extend(tip.iter().map(|t| [ra * t.cos(), ra * t.sin()]));
        pts.extend(falling);
        if root_to > root_from {
            pts.extend(linspace(root_from, root_to, 5)[1..4].iter().map(|t| [rf * t.cos(), rf * t.sin()]));
        }
    }
    Ok(pts)
}

/// A spur gear (helical with `helix_angle` degrees) with a round `bore` (0 for none).
pub fn spur_gear(module: f64, teeth: i64, thickness: f64, bore: f64, pressure_angle: f64, helix_angle: f64, backlash: f64) -> Result<Solid, String> {
    let r = module * teeth as f64 / 2.0;
    let mut holes = Vec::new();
    if bore > 0.0 {
        if bore / 2.0 >= r - 1.25 * module - 0.5 {
            return Err("the bore is too big for this gear".into());
        }
        holes.push(circle(bore / 2.0, 64));
    }
    let mut g = gear(module, teeth, thickness, &holes, pressure_angle, helix_angle, false, backlash, 0.0)?;
    g.name = format!("Gear {teeth}T m{}", fmt_g(module));
    Ok(g)
}

/// A gear about the origin standing on z = 0: involute teeth (transverse module), straight,
/// helical (`helix_angle` degrees; negative for the other hand) or herringbone (helical up to
/// half way, then back), turned `phase` degrees. `holes` are cut through it (anticlockwise rings:
/// bores, D flats, hexagons). The twist is about the gear's own axis, whatever the tooth count.
#[allow(clippy::too_many_arguments)]
pub fn gear(module: f64, teeth: i64, thickness: f64, holes: &[Ring], pressure_angle: f64, helix_angle: f64, herringbone: bool, backlash: f64, phase: f64) -> Result<Solid, String> {
    let outer = spur_outline(module, teeth, pressure_angle, backlash, 0.25, 10)?;
    let r = module * teeth as f64 / 2.0;
    let (co, si) = (radians(phase).cos(), radians(phase).sin());
    let mut rings = vec![outer.iter().map(|p| [p[0] * co - p[1] * si, p[0] * si + p[1] * co]).collect::<Ring>()];
    rings.extend(holes.iter().map(|h| h.iter().rev().copied().collect::<Ring>()));
    let shapes = fill(&rings, Fill::NonZero, TOL);
    let name = format!("Gear {teeth}T m{}", fmt_g(module));
    if helix_angle == 0.0 {
        return solid(&shapes, thickness, &name);
    }
    // the turn over the whole height for a helix: arc length t tan(beta) at the pitch radius
    let full = degrees(thickness * radians(helix_angle).tan() / r);
    let (turn, total): (Box<dyn Fn(f64) -> f64>, f64) = if herringbone {
        (Box::new(move |t: f64| full * if t <= 0.5 { t } else { 1.0 - t }), full.abs())
    } else {
        (Box::new(move |t: f64| full * t), full.abs())
    };
    // a station every 2 degrees of turn, an even number so a herringbone's middle is one
    let steps = (((total / 2.0).ceil() as usize).max(2) + 1) / 2 * 2;
    turning_extrude(&shapes, thickness, &*turn, steps, [0.0, 0.0], &name)
}

/// A straight bevel gear, and the heights and radii its mate and mounts need.
pub struct Bevel {
    pub solid: Solid,
    /// Height of the pitch cones' apex on the axis: the mate's axis passes through it.
    pub apex: f64,
    /// Height of the flat inner (toe) face at the centre.
    pub toe_z: f64,
    /// Root radius at the outer end (heel) and at the inner end (toe).
    pub heel_root: f64,
    pub toe_root: f64,
    /// Tip radius at the heel: the widest the gear gets.
    pub tip: f64,
    /// The pitch cone's half angle (degrees) and the cone distance to the heel.
    pub delta: f64,
    pub cone: f64,
}

/// A straight bevel gear meshing at 90° with one of `mate` teeth, standing on z = 0 with its teeth
/// rising toward the pitch cones' apex on its axis. `module` is at the outer end (the heel),
/// `face` the teeth's length along the cone, `back` the solid under the heel's roots; tooth 0 is
/// centred at `phase` degrees.
///
/// Tredgold's approximation: each end's profile is the involute of the virtual spur gear on that
/// end's back cone (pitch radius L tan(delta), teeth / cos(delta) of them) wrapped back onto the
/// cone, and the toe is the heel scaled toward the apex, so every tooth tapers straight to it.
/// The ends close with a ring down to a flat face (the base at z = 0, the toe a little below its
/// roots), so one mesh with no boolean.
#[allow(clippy::too_many_arguments)]
pub fn bevel_gear(module: f64, teeth: i64, mate: i64, face: f64, back: f64, pressure_angle: f64, backlash: f64, phase: f64) -> Result<Bevel, String> {
    let (m, z) = (module, teeth as f64);
    if m <= 0.0 || teeth < 4 || mate < 4 {
        return Err("a bevel gear needs a module above 0 and at least 4 teeth on both gears".into());
    }
    if back < 0.5 {
        return Err("a bevel gear needs at least 0.5 mm behind its teeth".into());
    }
    let delta = z.atan2(mate as f64);
    let (sd, cd, td) = (delta.sin(), delta.cos(), delta.tan());
    let l = m / 2.0 * z.hypot(mate as f64);
    if !(face > 0.0 && face < l / 2.0) {
        return Err("the face width must be more than 0 and under half the cone distance".into());
    }
    let k = (l - face) / l;
    let a = radians(pressure_angle);
    // the virtual spur gear on the heel's back cone
    let r = l * td;
    let (rb, ra, rf) = (r * a.cos(), r + m, r - 1.25 * m);
    if rf <= 0.0 {
        return Err("too few teeth for this module: the root would pass the centre".into());
    }
    let t = linspace(((rb.max(rf) / rb).powi(2) - 1.0).max(0.0).sqrt(), ((ra / rb).powi(2) - 1.0).sqrt(), 10);
    let rad: Vec<f64> = t.iter().map(|t| rb * (1.0 + t * t).sqrt()).collect();
    let psi = (PI * m / 2.0 - backlash) / (2.0 * r);
    let ang: Vec<f64> = t.iter().map(|t| psi + (a.tan() - a) - (t - t.atan())).collect();
    let last = ang[ang.len() - 1];
    if last <= 0.0 {
        return Err("the teeth come to a point before the tip: less backlash or bigger teeth".into());
    }
    // the heel's outline as (distance from the back cone's apex, angle about the axis): the
    // virtual gear's angles open out by 1 / cos(delta) onto the cone
    let w = 1.0 / cd;
    let pitch = 2.0 * PI / z;
    let mut pol: Vec<(f64, f64)> = Vec::new();
    for kk in 0..teeth {
        let c = radians(phase) + kk as f64 * pitch;
        let (from, to) = (c + ang[0] * w, c + pitch - ang[0] * w);
        if to <= from {
            return Err("the teeth are too crowded at the root: more teeth or a smaller pressure angle".into());
        }
        if rf < rb {
            pol.push((rf, c - ang[0] * w));
        }
        pol.extend(rad.iter().zip(&ang).map(|(r, g)| (*r, c - g * w)));
        pol.extend(linspace(c - last * w, c + last * w, 4)[1..3].iter().map(|t| (ra, *t)));
        pol.extend(rad.iter().zip(&ang).rev().map(|(r, g)| (*r, c + g * w)));
        if rf < rb {
            pol.push((rf, c + ang[0] * w));
        }
        pol.extend(linspace(from, to, 5)[1..4].iter().map(|t| (rf, *t)));
    }
    let n = pol.len();
    // the heel's roots stand `back` above the base; the apex is up the axis from there
    let apex = back + l * cd + 1.25 * m * sd;
    let heel = |d: f64, th: f64| -> P3 { [d * cd * th.cos(), d * cd * th.sin(), apex - l / cd + d * sd] };
    let toe = |p: P3| -> P3 { [k * p[0], k * p[1], apex - k * (apex - p[2])] };
    let heel_root = rf * cd;
    let toe_root = k * heel_root;
    let toe_root_z = apex - k * (apex - back);
    // the end faces' inner rings sit just inside the roots and below each end's back cone, so the
    // ring between never rises into the mate's space
    let off_h = 0.5f64.min(0.8 * back / td);
    let off_t = 0.5f64.min((toe_root_z - 0.6) / td);
    if off_t < 0.05 {
        return Err("the face is too wide for the gear's depth: a narrower face".into());
    }
    let (r_ih, r_it, z_ti) = (heel_root - off_h, toe_root - off_t, toe_root_z - off_t * td - 0.1);
    if r_it <= 0.5 {
        return Err("the teeth are too deep for the toe: a narrower face or fewer, bigger teeth".into());
    }
    let nb = (6 * teeth as usize).max(96);
    let th0 = pol[0].1;
    let inner = |j: usize| th0 + 2.0 * PI * j as f64 / nb as f64;

    let mut v: Vec<P3> = pol.iter().map(|&(d, th)| heel(d, th)).collect();
    let toe_rim: Vec<P3> = v.iter().map(|&p| toe(p)).collect();
    v.extend(toe_rim);
    v.extend((0..nb).map(|j| [r_ih * inner(j).cos(), r_ih * inner(j).sin(), 0.0]));
    v.extend((0..nb).map(|j| [r_it * inner(j).cos(), r_it * inner(j).sin(), z_ti]));
    v.push([0.0, 0.0, 0.0]);
    v.push([0.0, 0.0, z_ti]);
    let (hc, tc) = ((2 * n + 2 * nb) as u32, (2 * n + 2 * nb + 1) as u32);
    let mut f: Vec<[u32; 3]> = Vec::new();
    // the teeth's walls, heel to toe
    for i in 0..n {
        let j = (i + 1) % n;
        let (hi, hj, ti, tj) = (i as u32, j as u32, (n + i) as u32, (n + j) as u32);
        f.push([hi, hj, tj]);
        f.push([hi, tj, ti]);
    }
    // each end: the ring between the outline and its inner ring, triangulated as seen from the
    // apex (so lifted onto the end it cannot fold), facing the apex at the toe and away at the
    // heel; then a disc
    for (rim0, in0, toe_end) in [(0, 2 * n, false), (n, 2 * n + nb, true)] {
        let rim: Ring = v[rim0..rim0 + n].iter().map(|p| [p[0], p[1]]).collect();
        let hole: Ring = v[in0..in0 + nb].iter().rev().map(|p| [p[0], p[1]]).collect();
        let at = |q: u32| -> u32 {
            let q = q as usize;
            (if q < n { rim0 + q } else { in0 + nb - 1 - (q - n) }) as u32
        };
        for t in cap(&[rim, hole])? {
            let mut t = [at(t[0]), at(t[1]), at(t[2])];
            let (p, q, r) = (v[t[0] as usize], v[t[1] as usize], v[t[2] as usize]);
            let up = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0;
            if up != toe_end {
                t.swap(1, 2);
            }
            f.push(t);
        }
    }
    for j in 0..nb {
        let jn = (j + 1) % nb;
        f.push([tc, (2 * n + nb + j) as u32, (2 * n + nb + jn) as u32]);
        f.push([hc, (2 * n + jn) as u32, (2 * n + j) as u32]);
    }
    let mut s = Solid::new(v, f, &format!("Bevel gear {teeth}T m{}", fmt_g(m)));
    if s.volume6() < 0.0 {
        s.flip();
    }
    Ok(Bevel { solid: s, apex, toe_z: z_ti, heel_root, toe_root, tip: ra * cd, delta: degrees(delta), cone: l })
}

/// A straight rack meshing with spur gears of the same module: teeth along X, pointing +Y, `base`
/// mm of solid below the tooth roots.
pub fn rack(module: f64, teeth: i64, thickness: f64, base: f64, pressure_angle: f64, backlash: f64, clearance: f64) -> Result<Solid, String> {
    let m = module;
    let p = PI * m;
    let tan_a = radians(pressure_angle).tan();
    let hw = (p / 2.0 - backlash) / 2.0;
    let (tip_hw, root_hw) = (hw - m * tan_a, (hw + (1.0 + clearance) * m * tan_a).min(p / 2.0));
    if tip_hw <= 0.0 {
        return Err("the rack teeth come to a point: lower the pressure angle".into());
    }
    let (ya, yr) = (m, -(1.0 + clearance) * m);
    let mut top: Ring = vec![[0.0, yr]];
    for i in 0..teeth {
        let c = i as f64 * p + p / 2.0;
        top.extend([[c - root_hw, yr], [c - tip_hw, ya], [c + tip_hw, ya], [c + root_hw, yr]]);
    }
    top.push([teeth as f64 * p, yr]);
    let mut kept: Ring = vec![top[0]];
    for i in 1..top.len() {
        let d = [top[i][0] - top[i - 1][0], top[i][1] - top[i - 1][1]];
        if (d[0] * d[0] + d[1] * d[1]).sqrt() > 1e-9 {
            kept.push(top[i]);
        }
    }
    let mut ring: Ring = vec![[0.0, yr - base], [teeth as f64 * p, yr - base]];
    ring.extend(kept.iter().rev());
    solid(&fill(&[ring], Fill::NonZero, TOL), thickness, &format!("Rack m{}", fmt_g(module)))
}

/// numpy's interp over (u, r) knots.
fn interp(x: f64, u: &[f64], r: &[f64]) -> f64 {
    let n = u.len();
    if x < u[0] {
        return r[0];
    }
    if x >= u[n - 1] {
        return r[n - 1];
    }
    let mut j = 0;
    while j + 1 < n && u[j + 1] <= x {
        j += 1;
    }
    let slope = (r[j + 1] - r[j]) / (u[j + 1] - u[j]);
    let y = slope * (x - u[j]) + r[j];
    if y.is_nan() { slope * (x - u[j + 1]) + r[j + 1] } else { y }
}

struct Profile {
    u: Vec<f64>,
    r: Vec<f64>,
    pitch: f64,
}

impl Profile {
    fn at(&self, x: f64) -> f64 {
        interp(np_mod(x, self.pitch), &self.u, &self.r)
    }
}

/// Rings of the helical surface r = profile(z - lead * theta / 2 pi) from z0 to z1, one per
/// height, anticlockwise.
fn helical(prof: &Profile, lead: f64, z0: f64, z1: f64, pitch: f64, n: usize, per_pitch: usize) -> Vec<Vec<P3>> {
    let th: Vec<f64> = (0..n).map(|k| 2.0 * PI * k as f64 / n as f64).collect();
    let rows = (((z1 - z0) / pitch * per_pitch as f64).ceil() as usize + 1).max(2);
    linspace(z0, z1, rows).into_iter().map(|z| {
        th.iter().map(|t| {
            let r = prof.at(z - lead * t / (2.0 * PI));
            [r * t.cos(), r * t.sin(), z]
        }).collect()
    }).collect()
}

/// A hexagon (corners on the X axis) sampled at the `n` angles of a helical ring, so its points
/// pair up with the ring's.
fn hexagon(across_flats: f64, n: usize) -> Ring {
    (0..n).map(|k| {
        let t = 2.0 * PI * k as f64 / n as f64;
        let seg = np_mod(t, PI / 3.0) - PI / 6.0;
        let r = across_flats / 2.0 / seg.cos();
        [r * t.cos(), r * t.sin()]
    }).collect()
}

/// Join stations given as lists of rings (outer anticlockwise, holes clockwise), capping both ends.
fn stack(stations: &[Vec<Vec<P3>>], name: &str) -> Result<Solid, String> {
    let sizes: Vec<usize> = stations[0].iter().map(Vec::len).collect();
    let flat: Vec<Vec<P3>> = stations.iter().map(|s| s.iter().flatten().copied().collect()).collect();
    let face = |s: &Vec<Vec<P3>>| cap(&s.iter().map(|r| r.iter().map(|p| [p[0], p[1]]).collect::<Vec<P2>>()).collect::<Vec<_>>());
    let bottom = face(&stations[0])?;
    let top = face(&stations[stations.len() - 1])?;
    Ok(build(&flat, &sizes, Some((&bottom, &top)), name))
}

/// ISO metric (60 degree) external thread over one pitch, crest centred: (u, r) knots.
fn iso_knots(pitch: f64, major_r: f64) -> (Vec<f64>, Vec<f64>) {
    let depth = 0.61343 * pitch;
    let w = depth * radians(30.0).tan();
    let c = pitch / 8.0;
    let mid = pitch / 2.0;
    let u = vec![0.0, mid - c / 2.0 - w, mid - c / 2.0, mid + c / 2.0, mid + c / 2.0 + w, pitch];
    let lo = major_r - depth;
    (u, vec![lo, lo, major_r, major_r, lo, lo])
}

/// ISO across-flats sizes for common metric nuts, else 1.6 x the diameter.
pub fn nut_size(d: f64) -> f64 {
    let table = [(2.0, 4.0), (2.5, 5.0), (3.0, 5.5), (4.0, 7.0), (5.0, 8.0), (6.0, 10.0), (8.0, 13.0), (10.0, 16.0), (12.0, 18.0), (14.0, 21.0), (16.0, 24.0), (20.0, 30.0), (24.0, 36.0)];
    table.iter().find(|(k, _)| *k == d).map(|(_, s)| *s).unwrap_or_else(|| (1.6 * d * 2.0).round_ties_even() / 2.0)
}

/// `Some(x)` unless missing or 0 (the Python code's `x or default`).
fn or(x: Option<f64>, default: f64) -> f64 {
    match x {
        Some(v) if v != 0.0 => v,
        _ => default,
    }
}

/// An ISO metric external thread (right-handed), `clearance` mm smaller across than nominal so it
/// fits a printed nut; with `head`, a hex head under it (a bolt).
pub fn threaded_rod(diameter: f64, pitch: f64, length: f64, clearance: f64, head: bool, head_height: Option<f64>, across_flats: Option<f64>) -> Result<Solid, String> {
    let (d, p) = (diameter, pitch);
    if !(d > 0.0 && 0.0 < p && p < d / 2.0 && length > 0.0) {
        return Err("check the diameter, pitch and length".into());
    }
    let (u, r) = iso_knots(p, d / 2.0 - clearance / 2.0);
    let prof = Profile { u, r, pitch: p };
    let n = 96;
    let mut hh = 0.0;
    let mut stations: Vec<Vec<Vec<P3>>> = Vec::new();
    if head {
        hh = or(head_height, 0.7 * d);
        let s = or(across_flats, nut_size(d));
        if s / 2.0 <= d / 2.0 {
            return Err("the head must be wider than the thread".into());
        }
        let hexa = hexagon(s, n);
        stations.push(vec![hexa.iter().map(|q| [q[0], q[1], 0.0]).collect()]);
        stations.push(vec![hexa.iter().map(|q| [q[0], q[1], hh]).collect()]);
    }
    stations.extend(helical(&prof, p, hh, hh + length, p, n, 24).into_iter().map(|r| vec![r]));
    stack(&stations, &format!("M{} {}", fmt_g(d), if head { "bolt" } else { "rod" }))
}

/// ISO 4762 socket head cap screw sizes: (size, head diameter, hex key, socket depth), the head
/// as tall as the size.
const CAP_SCREWS: [(f64, f64, f64, f64); 14] = [
    (1.6, 3.0, 1.5, 0.7), (2.0, 3.8, 1.5, 1.0), (2.5, 4.5, 2.0, 1.1), (3.0, 5.5, 2.5, 1.3), (4.0, 7.0, 3.0, 2.0),
    (5.0, 8.5, 4.0, 2.5), (6.0, 10.0, 5.0, 3.0), (8.0, 13.0, 6.0, 4.0), (10.0, 16.0, 8.0, 5.0), (12.0, 18.0, 10.0, 6.0),
    (14.0, 21.0, 12.0, 7.0), (16.0, 24.0, 14.0, 8.0), (20.0, 30.0, 17.0, 10.0), (24.0, 36.0, 19.0, 12.0),
];

/// Head diameter, hex key and socket depth of a socket head cap screw: ISO 4762 for the common
/// sizes, else scaled from the size.
pub fn cap_screw_size(d: f64) -> (f64, f64, f64) {
    CAP_SCREWS.iter().find(|c| c.0 == d).map(|c| (c.1, c.2, c.3)).unwrap_or((1.5 * d, 0.8 * d, 0.5 * d))
}

/// A socket head cap screw (ISO 4762 style): a round head with a hex socket for an Allen key, an
/// ISO metric thread `length` long above it, `clearance` mm smaller across than nominal. The head
/// stands on z = 0 with the socket opening downwards and its rim chamfered, so it prints head
/// down. Missing sizes come from [`cap_screw_size`]; the head is as tall as the size.
pub fn cap_screw(diameter: f64, pitch: f64, length: f64, clearance: f64, head_diameter: Option<f64>, key: Option<f64>) -> Result<Solid, String> {
    let (d, p) = (diameter, pitch);
    if !(d > 0.0 && 0.0 < p && p < d / 2.0 && length > 0.0) {
        return Err("check the diameter, pitch and length".into());
    }
    let (dk0, s0, t0) = cap_screw_size(d);
    let dk = or(head_diameter, dk0);
    let s = or(key, s0);
    let k = d;
    if dk <= d {
        return Err("the head must be wider than the thread".into());
    }
    // the socket's corners need a wall around them; a key changed from the ISO one keeps its depth
    // in proportion
    let corner = s / 2.0 / radians(30.0).cos();
    if dk / 2.0 - corner < 0.4 {
        return Err("the hex key is too big for the head".into());
    }
    let t = if key.is_some_and(|x| x != 0.0) { (t0 * s / s0).min(0.75 * k) } else { t0 };
    let (u, r) = iso_knots(p, d / 2.0 - clearance / 2.0);
    let prof = Profile { u, r, pitch: p };
    let n = 96;
    let chamfer = (0.08 * d).min((dk / 2.0 - corner) / 2.0);
    let ring = |pts: &Ring, z: f64| vec![pts.iter().map(|q| [q[0], q[1], z]).collect::<Vec<P3>>()];
    let (hexa, rim, outer) = (hexagon(s, n), circle(dk / 2.0 - chamfer, n), circle(dk / 2.0, n));
    // one path up the side: the socket's floor (capped), its walls, the head's face, the
    // chamfer, the head's side and top, then the thread
    let mut stations = vec![ring(&hexa, t), ring(&hexa, 0.0), ring(&rim, 0.0), ring(&outer, chamfer), ring(&outer, k)];
    stations.extend(helical(&prof, p, k, k + length, p, n, 24).into_iter().map(|r| vec![r]));
    stack(&stations, &format!("M{}x{} cap screw", fmt_g(d), fmt_g(length)))
}

/// A hex nut with an ISO metric internal thread, `clearance` mm larger across than nominal.
pub fn nut(diameter: f64, pitch: f64, height: Option<f64>, across_flats: Option<f64>, clearance: f64) -> Result<Solid, String> {
    let (d, p) = (diameter, pitch);
    if !(d > 0.0 && 0.0 < p && p < d / 2.0) {
        return Err("check the diameter and pitch".into());
    }
    let h = or(height, 0.8 * d);
    let s = or(across_flats, nut_size(d));
    if s / 2.0 - d / 2.0 < 0.8 {
        return Err("the nut is too narrow for the thread".into());
    }
    let (u, r) = iso_knots(p, d / 2.0 + clearance / 2.0);
    let prof = Profile { u, r, pitch: p };
    let n = 96;
    let hexa = hexagon(s, n);
    let stations: Vec<Vec<Vec<P3>>> = helical(&prof, p, 0.0, h, p, n, 24).into_iter().map(|ring| {
        let z = ring[0][2];
        vec![hexa.iter().map(|q| [q[0], q[1], z]).collect(), ring.into_iter().rev().collect()]
    }).collect();
    stack(&stations, &format!("M{} nut", fmt_g(d)))
}

/// A worm (a screw with gear-tooth threads) for worm wheels of the same module, axis upright.
pub fn worm(module: f64, pitch_diameter: f64, length: f64, starts: i64, bore: f64, pressure_angle: f64, clearance: f64) -> Result<Solid, String> {
    let m = module;
    let p = PI * m;
    let lead = p * starts as f64;
    let r = pitch_diameter / 2.0;
    if r - (1.0 + clearance) * m <= bore / 2.0 + 0.5 {
        return Err("the worm is too thin for this module and bore".into());
    }
    let tan_a = radians(pressure_angle).tan();
    let hw = p / 4.0;
    let (tip, root) = (hw - m * tan_a, (hw + (1.0 + clearance) * m * tan_a).min(p / 2.0));
    let mid = p / 2.0;
    let lo = r - (1.0 + clearance) * m;
    let prof = Profile { u: vec![0.0, mid - root, mid - tip, mid + tip, mid + root, p], r: vec![lo, lo, r + m, r + m, lo, lo], pitch: p };
    let n = 96;
    let hole: Option<Ring> = (bore > 0.0).then(|| {
        let mut h = circle(bore / 2.0, n);
        h.reverse();
        h
    });
    let stations: Vec<Vec<Vec<P3>>> = helical(&prof, lead, 0.0, length, p, n, 24).into_iter().map(|ring| {
        let z = ring[0][2];
        let mut st = vec![ring];
        if let Some(h) = &hole {
            st.push(h.iter().map(|q| [q[0], q[1], z]).collect());
        }
        st
    }).collect();
    stack(&stations, &format!("Worm m{}", fmt_g(module)))
}

/// A capstan drum: a cylinder of `radius` with a helical groove for a cable (`cable` across,
/// `pitch` between turns, as deep as 0.4 of the cable) running `length` mm, between two plain
/// flanges `flange` mm tall that stand `lip` mm proud of the drum. Solid (no bore): the caller cuts
/// one.
pub fn grooved_drum(radius: f64, cable: f64, pitch: f64, length: f64, flange: f64, lip: f64) -> Result<Solid, String> {
    if !(cable > 0.0 && pitch >= cable && length > 0.0 && radius > cable) {
        return Err("check the drum's radius, the cable and the groove pitch".into());
    }
    let (r, d) = (radius, 0.4 * cable);
    let (mid, gw) = (pitch / 2.0, (cable * 1.1).min(pitch));
    // a rounded groove: in steps down to its floor and back
    let u = vec![0.0, mid - gw / 2.0, mid - gw / 3.0, mid - gw / 6.0, mid, mid + gw / 6.0, mid + gw / 3.0, mid + gw / 2.0, pitch];
    let k = |f: f64| r - d * (1.0 - f * f).sqrt();
    let rr = vec![r, r, k(2.0 / 3.0), k(1.0 / 3.0), r - d, k(1.0 / 3.0), k(2.0 / 3.0), r, r];
    let prof = Profile { u, r: rr, pitch };
    let n = 96;
    let rim = circle(r + lip, n);
    let ring = |z: f64| vec![rim.iter().map(|q| [q[0], q[1], z]).collect::<Vec<P3>>()];
    let mut stations = vec![ring(0.0), ring(flange)];
    stations.extend(helical(&prof, pitch, flange, flange + length, pitch, n, 24).into_iter().map(|r| vec![r]));
    stations.push(ring(flange + length));
    stations.push(ring(2.0 * flange + length));
    stack(&stations, "Capstan drum")
}

/// The wheel for a worm: a helical gear whose teeth lean by the worm's lead angle.
pub fn worm_wheel(module: f64, teeth: i64, thickness: f64, bore: f64, worm_diameter: f64, starts: i64, pressure_angle: f64) -> Result<Solid, String> {
    let lead_angle = degrees((PI * module * starts as f64 / (PI * worm_diameter)).atan());
    let mut g = spur_gear(module, teeth, thickness, bore, pressure_angle, lead_angle, 0.1)?;
    g.name = format!("Worm wheel {teeth}T m{}", fmt_g(module));
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(m: &Solid) {
        let c = check::diagnose(&m.v, &m.f, None);
        assert!(c.valid(), "{}: {c:?}", m.name);
        assert!(m.volume6() > 0.0, "{} faces inward", m.name);
    }

    #[test]
    fn a_nut_thread_is_the_bolt_thread_moved_out_evenly() {
        let p = 1.25;
        let (ub, rb) = iso_knots(p, 4.0 - 0.1);
        let (un, rn) = iso_knots(p, 4.0 + 0.1);
        let (bolt, nut) = (Profile { u: ub, r: rb, pitch: p }, Profile { u: un, r: rn, pitch: p });
        for k in 0..2000 {
            let x = -3.0 + k as f64 * 0.0037;
            assert!((nut.at(x) - bolt.at(x) - 0.2).abs() < 1e-12, "{x}");
        }
    }

    #[test]
    fn gears_and_threads_are_closed_solids() {
        valid(&spur_gear(2.0, 20, 8.0, 5.0, 20.0, 0.0, 0.1).unwrap());
        valid(&spur_gear(2.0, 20, 8.0, 5.0, 20.0, 15.0, 0.1).unwrap());
        valid(&rack(2.0, 10, 8.0, 5.0, 20.0, 0.1, 0.25).unwrap());
        valid(&threaded_rod(8.0, 1.25, 20.0, 0.2, false, None, None).unwrap());
        valid(&threaded_rod(8.0, 1.25, 20.0, 0.2, true, None, None).unwrap());
        valid(&nut(8.0, 1.25, None, None, 0.2).unwrap());
        valid(&cap_screw(3.0, 0.5, 16.0, 0.2, None, None).unwrap());
        valid(&cap_screw(8.0, 1.25, 20.0, 0.2, None, None).unwrap());
        valid(&cap_screw(7.0, 1.0, 10.0, 0.2, None, Some(5.0)).unwrap());
        valid(&worm(2.0, 20.0, 30.0, 1, 5.0, 20.0, 0.25).unwrap());
        valid(&grooved_drum(6.0, 1.0, 1.25, 8.0, 1.5, 1.0).unwrap());
        assert_eq!(spur_gear(2.0, 20, 8.0, 5.0, 20.0, 0.0, 0.1).unwrap().name, "Gear 20T m2");
        valid(&gear(1.5, 17, 10.0, &[circle(2.5, 48)], 20.0, 25.0, true, 0.1, 0.0).unwrap());
        valid(&gear(1.5, 13, 10.0, &[], 20.0, -20.0, false, 0.1, 7.0).unwrap());
    }

    #[test]
    fn an_odd_helical_gear_turns_about_its_own_axis() {
        // its outline's bounding box is off centre; the gear must still stay round its axis
        let g = gear(2.0, 9, 20.0, &[], 20.0, 30.0, false, 0.1, 0.0).unwrap();
        let ra = 2.0 * 9.0 / 2.0 + 2.0;
        let far = g.v.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
        assert!(far <= ra + 1e-6, "a tip reaches {far}, past the tip circle {ra}");
    }
}
