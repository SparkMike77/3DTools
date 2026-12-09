//! Clothes grown from the body itself: printable by construction.
//!
//! The packs' clothes are game meshes: thin single surfaces, open at necks, cuffs and hems, with
//! gaps wherever a camera would not look; made solid, they come out lumpy and holed. These are
//! made out of the figure's own surface instead. A garment that fits close (a shirt, trousers,
//! boots, a breastplate) is the part of the body it covers, cut out at clean lines (the bodies
//! are made in a T-pose, so a cuff is a plane across the arm and a hem a level plane), moved out
//! along the body's smoothed normals by the cloth's thickness and closed with an inner copy inside
//! the body and a wall along the cut: a closed shell, following the body into any pose since it
//! is the body's own vertices. What hangs free (a skirt, a coat's tails, a robe) is a tube
//! made round the hips and legs, hung from the waist and swinging with the thighs; it goes on
//! like the packs' worn items (pushed out of what is under it, posed, thickened).

use crate::math::{V3, add, dot, norm, scale, sub, unit};
use crate::wear::{self, Slot};
use crate::Template;

/// How far a garment's cut goes along the arm, in arm levels (see [`Marks::arm_level`]).
#[derive(Clone, Copy)]
pub(crate) enum Arm {
    /// No cut along the arms (for what is worn below them).
    Any,
    /// Sleeves as far as this (0 the shoulder joint, 1 the elbow, 2 the wrist).
    Upto(f64),
    /// None: cut down the side, this far out from the side of the ribcage (metres; less than 0:
    /// in from it).
    Sleeveless(f64),
    /// Only the top of the shoulder, between these levels (a pauldron).
    Cap(f64, f64),
}

/// A close-fitting shell: what of the body lies between two body levels (see [`Marks::y`]) and
/// within the arm cut, below a neckline at the front and back of the neck.
#[derive(Clone, Copy)]
pub(crate) struct Shell {
    pub lo: f64,
    pub hi: f64,
    pub arm: Arm,
    /// The neckline: the body level it is cut at round the neck (None: no neckline, the shell
    /// does not reach the neck).
    pub neck: Option<f64>,
    /// How far out from the body (metres of the character).
    pub thick: f64,
    /// Rounds its outside is smoothed (more: smoother, hiding the body's shape under it).
    pub smooth: usize,
    /// How much thicker it is along its cut edges (a cuff, a hem, a boot's top), as a share of `thick`.
    pub lip: f64,
    /// How much thicker it is underneath (a sole), metres.
    pub sole: f64,
    /// The least its outside stands off the body once smoothed, as a share of its thickness.
    pub floor: f64,
}

/// A hanging tube from `top` to `hem` (body levels), widening `flare` metres per metre down.
#[derive(Clone, Copy)]
pub(crate) struct Skirt {
    pub top: f64,
    pub hem: f64,
    pub flare: f64,
}

pub(crate) struct Garment {
    pub slot: Slot,
    pub id: &'static str,
    pub label: &'static str,
    pub shells: &'static [Shell],
    pub skirt: Option<Skirt>,
}

// body levels: 0 the soles, 1 the ankle, 2 the knee, 3 the hip joint, 4 the small of the back,
// 5 the lower chest, 6 the upper chest, 7 the base of the neck (neck joint), 8 the jaw (head joint)
const NONE: Option<f64> = None;
const TOP: f64 = 7.4;
const SHIRT_NECK: Option<f64> = Some(6.9);
const COAT_NECK: Option<f64> = Some(7.05);
const CLOTH: f64 = 0.014;
const COAT: f64 = 0.024;
const PLATE: f64 = 0.03;

const fn shell(lo: f64, hi: f64, arm: Arm, neck: Option<f64>, thick: f64) -> Shell {
    Shell { lo, hi, arm, neck, thick, smooth: 6, lip: 0.6, sole: 0.0, floor: 0.85 }
}

impl Shell {
    const fn smooth(self, smooth: usize) -> Shell {
        Shell { smooth, ..self }
    }
    const fn lip(self, lip: f64) -> Shell {
        Shell { lip, ..self }
    }
    const fn sole(self, sole: f64) -> Shell {
        Shell { sole, floor: 0.4, ..self }
    }
}

pub(crate) const GARMENTS: &[Garment] = &[
    Garment { slot: Slot::Top, id: "g_shirt", label: "Shirt", shells: &[shell(3.15, TOP, Arm::Upto(0.45), SHIRT_NECK, CLOTH)], skirt: None },
    Garment { slot: Slot::Top, id: "g_long_shirt", label: "Shirt, long sleeves", shells: &[shell(3.15, TOP, Arm::Upto(1.93), SHIRT_NECK, CLOTH)], skirt: None },
    Garment { slot: Slot::Top, id: "g_vest", label: "Sleeveless top", shells: &[shell(3.15, TOP, Arm::Sleeveless(0.012), SHIRT_NECK, CLOTH)], skirt: None },
    Garment { slot: Slot::Top, id: "g_tunic", label: "Tunic", shells: &[shell(3.4, TOP, Arm::Upto(1.9), SHIRT_NECK, CLOTH * 1.2)],
              skirt: Some(Skirt { top: 3.75, hem: 2.45, flare: 0.12 }) },
    Garment { slot: Slot::Legs, id: "g_trousers", label: "Trousers", shells: &[shell(1.15, 3.7, Arm::Any, NONE, CLOTH).lip(0.4)], skirt: None },
    Garment { slot: Slot::Legs, id: "g_breeches", label: "Knee breeches", shells: &[shell(1.8, 3.7, Arm::Any, NONE, CLOTH).lip(0.4)], skirt: None },
    Garment { slot: Slot::Legs, id: "g_shorts", label: "Shorts", shells: &[shell(2.25, 3.7, Arm::Any, NONE, CLOTH).lip(0.4)], skirt: None },
    Garment { slot: Slot::Legs, id: "g_skirt", label: "Skirt", shells: &[], skirt: Some(Skirt { top: 3.6, hem: 1.85, flare: 0.2 }) },
    Garment { slot: Slot::Legs, id: "g_long_skirt", label: "Long skirt", shells: &[], skirt: Some(Skirt { top: 3.6, hem: 0.3, flare: 0.22 }) },
    Garment { slot: Slot::Feet, id: "g_shoes", label: "Shoes", shells: &[shell(-9.0, 1.1, Arm::Any, NONE, 0.016).sole(0.012).smooth(40)], skirt: None },
    Garment { slot: Slot::Feet, id: "g_boots", label: "Boots", shells: &[shell(-9.0, 1.55, Arm::Any, NONE, 0.026).sole(0.018).lip(0.8).smooth(40)], skirt: None },
    Garment { slot: Slot::Feet, id: "g_tall_boots", label: "Tall boots", shells: &[shell(-9.0, 1.9, Arm::Any, NONE, 0.026).sole(0.018).lip(0.8).smooth(40)], skirt: None },
    Garment { slot: Slot::Coat, id: "g_coat", label: "Long coat", shells: &[shell(3.3, TOP, Arm::Upto(1.9), COAT_NECK, COAT).smooth(10)],
              skirt: Some(Skirt { top: 3.6, hem: 1.7, flare: 0.25 }) },
    Garment { slot: Slot::Coat, id: "g_robe", label: "Robe", shells: &[shell(3.3, TOP, Arm::Upto(1.85), COAT_NECK, COAT).smooth(10)],
              skirt: Some(Skirt { top: 3.6, hem: 0.2, flare: 0.2 }) },
    Garment { slot: Slot::Coat, id: "g_jerkin", label: "Jerkin", shells: &[shell(3.3, TOP, Arm::Sleeveless(0.015), COAT_NECK, COAT).smooth(10)],
              skirt: Some(Skirt { top: 3.6, hem: 2.5, flare: 0.15 }) },
    Garment { slot: Slot::Coat, id: "g_breastplate", label: "Breastplate", shells: &[shell(3.5, TOP, Arm::Sleeveless(-0.008), SHIRT_NECK, PLATE).smooth(24).lip(0.35)], skirt: None },
    Garment { slot: Slot::Coat, id: "g_plate", label: "Breastplate and pauldrons", skirt: None,
              shells: &[shell(3.5, TOP, Arm::Sleeveless(-0.008), SHIRT_NECK, PLATE).smooth(24).lip(0.35), shell(-9.0, 9.0, Arm::Cap(-0.2, 0.55), NONE, PLATE * 1.6).smooth(40).lip(0.5)] },
];

/// The garment `id` of `slot`, if it is grown.
pub(crate) fn find(slot: Slot, id: &str) -> Option<&'static Garment> {
    GARMENTS.iter().find(|g| g.slot == slot && g.id == id)
}

/// The parts of the body (by the bones they hang on) a garment of `slot` takes the place of: the
/// body is taken off there, so the garment need not follow it (a boot, not the toes in it).
pub(crate) fn replaces(slot: Slot) -> &'static [&'static str] {
    match slot {
        Slot::Feet => &["foot", "ball", "ball_leaf"],
        _ => &[],
    }
}

/// Where a body's levels are (rest pose).
pub(crate) struct Marks {
    ys: [f64; 9],
    /// Left arm: shoulder, elbow, wrist joints and the middle fingertip.
    arm: [V3; 4],
    /// Half the neck's width, and how far out the side of the ribcage is (under the arm).
    neck_w: f64,
    rib: f64,
    pub pelvis: V3,
}

impl Marks {
    pub fn of(t: &Template) -> Result<Marks, String> {
        let at = |n: &str| t.names.iter().position(|x| x == n).map(|j| t.rest[j].origin()).ok_or_else(|| format!("the body has no joint {n}"));
        let ys = [t.foot_box.0[1], at("foot_l")?[1], at("calf_l")?[1], at("pelvis")?[1], at("spine_01")?[1], at("spine_02")?[1], at("spine_03")?[1], at("neck_01")?[1], at("Head")?[1]];
        let arm = [at("upperarm_l")?, at("lowerarm_l")?, at("hand_l")?, at("middle_04_leaf_l")?];
        // the side of the ribcage: the furthest out the chest reaches, between the lower and upper chest
        let (y0, y1) = (ys[5], ys[6]);
        let rib = t.positions.iter().zip(&t.skin).filter(|(p, sk)| {
            let j = sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize;
            t.names[j].starts_with("spine") && p[1] >= y0 && p[1] <= y1
        }).map(|(p, _)| p[0].abs()).fold(0.0, f64::max);
        let rib = if rib > 0.0 { rib } else { arm[0][0] * 0.75 };
        Ok(Marks { ys, arm, neck_w: 0.45 * (t.head_box.1[0] - t.head_box.0[0]), rib, pelvis: at("pelvis")? })
    }

    /// The height of body level `l` (between two levels in proportion; beyond the ends, on past them).
    pub fn y(&self, l: f64) -> f64 {
        let i = (l.floor() as i64).clamp(0, 7) as usize;
        self.ys[i] + (self.ys[i + 1] - self.ys[i]) * (l - i as f64)
    }

    /// How far along the arm (of its own side) a point is: 0 at the shoulder joint, 1 the elbow, 2
    /// the wrist, 3 the fingertips; less than 0 in toward the body. And the length of the bone it is
    /// along there (metres per level).
    fn arm_level(&self, p: V3) -> (f64, f64) {
        let q = [p[0].abs(), p[1], p[2]];
        for k in 0..3 {
            let (a, b) = (self.arm[k], self.arm[k + 1]);
            let ab = sub(b, a);
            let l = norm(ab);
            let s = dot(sub(q, a), ab) / (l * l);
            if s < 1.0 || k == 2 {
                return (k as f64 + s, l);
            }
        }
        unreachable!()
    }

    /// How far inside shell `s` a point is (metres; less than 0: outside).
    fn inside(&self, s: &Shell, p: V3) -> f64 {
        let (lo, hi) = (self.y(s.lo), self.y(s.hi));
        let mut f = (p[1] - lo).min(hi - p[1]);
        let (a, l) = self.arm_level(p);
        match s.arm {
            Arm::Any => {}
            Arm::Upto(cut) => f = f.min((cut - a) * l),
            Arm::Sleeveless(off) => f = f.min(self.rib + off - p[0].abs()),
            Arm::Cap(from, to) => {
                // the top of the shoulder: over the arm's line
                let up = p[1] - (self.arm[0][1] - 0.025);
                f = f.min((a - from) * l).min((to - a) * l).min(up);
            }
        }
        if let Some(n) = s.neck {
            // round the neck: below the neckline, or out past the neck's sides
            f = f.min((self.y(n) - p[1]).max(p[0].abs() - self.neck_w));
        }
        f
    }
}

/// A surface cut out of a mesh where a field is at least 0: the triangles wholly in, and those
/// crossing the line cut along it (new corners on their edges, shared with the next triangle, so
/// the cut piece is as whole as the mesh was). Each corner of the piece is a mix of two of the
/// mesh's: (a, b, t) is a + (b - a) t.
pub(crate) struct Cut {
    pub corners: Vec<(u32, u32, f64)>,
    pub triangles: Vec<[u32; 3]>,
}

impl Cut {
    pub fn new(tris: &[[u32; 3]], field: &[f64]) -> Cut {
        use std::collections::HashMap;
        // (no corner exactly on the line: it would leave slivers of no area)
        let f = |i: u32| { let x = field[i as usize]; if x.abs() < 1e-7 { 1e-7 } else { x } };
        let mut corners: Vec<(u32, u32, f64)> = Vec::new();
        let mut own: HashMap<u32, u32> = HashMap::new();
        let mut edge: HashMap<(u32, u32), u32> = HashMap::new();
        let mut out = Vec::new();
        let mut vertex = |i: u32, corners: &mut Vec<(u32, u32, f64)>| *own.entry(i).or_insert_with(|| { corners.push((i, i, 0.0)); corners.len() as u32 - 1 });
        let mut cross = |a: u32, b: u32, corners: &mut Vec<(u32, u32, f64)>| {
            let key = (a.min(b), a.max(b));
            *edge.entry(key).or_insert_with(|| {
                let (fa, fb) = (f(key.0), f(key.1));
                corners.push((key.0, key.1, fa / (fa - fb)));
                corners.len() as u32 - 1
            })
        };
        for tr in tris {
            let inside: Vec<bool> = tr.iter().map(|&i| f(i) > 0.0).collect();
            let n = inside.iter().filter(|&&x| x).count();
            if n == 0 {
                continue;
            }
            if n == 3 {
                let t = tr.map(|i| vertex(i, &mut corners));
                out.push(t);
                continue;
            }
            // turned so the odd one out comes first
            let k = (0..3).find(|&k| inside[k] == (n == 1)).unwrap();
            let (a, b, c) = (tr[k], tr[(k + 1) % 3], tr[(k + 2) % 3]);
            let ab = cross(a, b, &mut corners);
            let ca = cross(c, a, &mut corners);
            if n == 1 {
                let a = vertex(a, &mut corners);
                out.push([a, ab, ca]);
            } else {
                let (b, c) = (vertex(b, &mut corners), vertex(c, &mut corners));
                out.push([ab, b, c]);
                out.push([ab, c, ca]);
            }
        }
        Cut { corners, triangles: out }
    }

    /// The cut piece's corners on the mesh's vertices `v`.
    pub fn on(&self, v: &[V3]) -> Vec<V3> {
        self.corners.iter().map(|&(a, b, t)| add(v[a as usize], scale(sub(v[b as usize], v[a as usize]), t))).collect()
    }
}

/// Rounds the normals a shell is grown along are averaged with their neighbours': enough that it
/// does not follow every bump of the body (nipples, knuckles, the folds posing left).
const NORMAL_ROUNDS: usize = 6;

/// Width of the band along a shell's cut edges that its lip thickens (metres).
const LIP_WIDTH: f64 = 0.02;

/// The closed shell `s` grown from the piece `v`, `tris` of the body: its outside out along the
/// smoothed normals by its thickness (more along its cut edges and underneath, as it says),
/// smoothed; its inside half as far in (under the body's surface: the body covers it); walls
/// along the cut.
///
/// `free`: vertices over what the garment takes the place of (the feet in a boot): smoothed
/// harder (shrinking) and not held off the body.
pub(crate) fn grow(v: &[V3], tris: &[[u32; 3]], s: &Shell, free: &[bool]) -> (Vec<V3>, Vec<[u32; 3]>) {
    let near = wear::neighbours(v.len(), tris);
    let mut n = wear::normals(v, tris);
    for _ in 0..NORMAL_ROUNDS {
        n = (0..v.len()).map(|i| {
            let sum = near[i].iter().fold(n[i], |acc, &j| add(acc, n[j as usize]));
            let u = unit(sum);
            if norm(u) > 0.5 { u } else { n[i] }
        }).collect();
    }
    // how far each vertex is from the cut, over the surface (shortest paths along edges)
    let rim = wear::rim(tris);
    let mut dist = vec![f64::MAX; v.len()];
    let mut heap = std::collections::BinaryHeap::new();
    for &(a, _) in &rim {
        dist[a as usize] = 0.0;
        heap.push(std::cmp::Reverse((0u64, a)));
    }
    while let Some(std::cmp::Reverse((d, i))) = heap.pop() {
        let d = f64::from_bits(d);
        if d > dist[i as usize] || d > LIP_WIDTH {
            continue;
        }
        for &j in &near[i as usize] {
            let e = d + norm(sub(v[j as usize], v[i as usize]));
            if e < dist[j as usize] {
                dist[j as usize] = e;
                heap.push(std::cmp::Reverse((e.to_bits(), j)));
            }
        }
    }
    let out: Vec<f64> = n.iter().zip(&dist).map(|(d, &r)| {
        let edge = if r < LIP_WIDTH { let x = 1.0 - r / LIP_WIDTH; x * x * (3.0 - 2.0 * x) } else { 0.0 };
        let under = ((-d[1] - 0.5) / 0.3).clamp(0.0, 1.0);
        s.thick * (1.0 + s.lip * edge) + s.sole * under
    }).collect();
    let mut outer: Vec<V3> = v.iter().zip(&n).zip(&out).map(|((p, d), &o)| add(*p, scale(*d, o))).collect();
    // (the cut edge held where it is: smoothed free, it frays)
    let pinned: Vec<bool> = dist.iter().map(|&r| r == 0.0).collect();
    smooth_pinned(&mut outer, &near, &pinned, free, s.smooth);
    // and never brought in closer to the body than most of its thickness (smoothing takes a
    // breastplate in over the chest, a boot between the toes: what is under would show through)
    for i in (0..v.len()).filter(|&i| !free.get(i).copied().unwrap_or(false)) {
        let gap = dot(sub(outer[i], v[i]), n[i]);
        let least = s.floor * out[i];
        if gap < least {
            outer[i] = add(outer[i], scale(n[i], least - gap));
        }
    }
    smooth_pinned(&mut outer, &near, &pinned, free, 1);
    let inner: Vec<V3> = v.iter().zip(&n).map(|(p, d)| sub(*p, scale(*d, s.thick * 0.5 + 0.002))).collect();
    let base = outer.len() as u32;
    let mut out_t: Vec<[u32; 3]> = tris.to_vec();
    out_t.extend(tris.iter().map(|&[a, b, c]| [c + base, b + base, a + base]));
    for (a, b) in rim {
        out_t.push([b, a, a + base]);
        out_t.push([b, a + base, b + base]);
    }
    outer.extend(inner);
    (outer, out_t)
}

/// Taubin smoothing (each round a step in and a step back out, so it does not shrink) with the
/// pinned vertices left where they are; the `free` ones stepped back out less (see `FREE_BACK`).
/// How far a free vertex steps back out in each round of smoothing (Taubin's is -0.53).
const FREE_BACK: f64 = -0.42;

fn smooth_pinned(v: &mut [V3], near: &[Vec<u32>], pinned: &[bool], free: &[bool], rounds: usize) {
    for _ in 0..rounds {
        for f in [0.5, -0.53] {
            let next: Vec<V3> = (0..v.len()).map(|i| {
                if pinned[i] || near[i].is_empty() {
                    return v[i];
                }
                // (a free vertex steps back out less: a little shrinking each round, which takes out
                // bumps the size of toes and leaves the foot its size)
                let f = if f < 0.0 && free.get(i).copied().unwrap_or(false) { FREE_BACK } else { f };
                let mid = scale(near[i].iter().fold([0.0; 3], |acc, &j| add(acc, v[j as usize])), 1.0 / near[i].len() as f64);
                add(v[i], scale(sub(mid, v[i]), f))
            }).collect();
            v.copy_from_slice(&next);
        }
    }
}

/// The shells of garment `g` cut from the body (its welded triangles `tris`): for each, the cut
/// (made on the rest pose `rest`) and its thickness.
pub(crate) fn cuts(t: &Template, g: &Garment, rest: &[V3], tris: &[[u32; 3]]) -> Result<Vec<(Cut, &'static Shell)>, String> {
    let m = Marks::of(t)?;
    Ok(g.shells.iter().map(|s| {
        let field: Vec<f64> = rest.iter().map(|p| m.inside(s, *p)).collect();
        (Cut::new(tris, &field), s)
    }).filter(|(c, _)| !c.triangles.is_empty()).collect())
}

/// A hanging tube, open at both ends, facing out, on the posed figure: from the waist (`top`,
/// where the pelvis has carried it) straight down as far as it hangs at rest (stopping short of
/// the ground), round whatever `points` there are at each height (the body and what is worn
/// under it: the legs wherever the pose has put them; `under` out from them; at the top, round
/// `waist`, the hips and body alone), never narrowing going down, widening by
/// its flare. Cloth hangs; it does not swing with the thighs.
pub(crate) fn skirt(t: &Template, posed: &[crate::math::Mat4], points: &[V3], waist: &[V3], under: f64, ground: f64, s: &Skirt) -> Result<(Vec<V3>, Vec<[u32; 3]>), String> {
    let m = Marks::of(t)?;
    let pj = t.names.iter().position(|x| x == "pelvis").ok_or("the body has no pelvis")?;
    let (top, hem) = (m.y(s.top), m.y(s.hem));
    let o = posed[pj].mul(&t.rest[pj].inverse()).point([m.pelvis[0], top, m.pelvis[2]]);
    let bottom = (o[1] - (top - hem)).max(ground + 0.01);
    let drop_all = o[1] - bottom;
    if drop_all <= 0.02 {
        return Err("the skirt has nowhere to hang".into());
    }
    let (cols, rows) = (64usize, (drop_all / 0.02).ceil().max(4.0) as usize);
    let dirs: Vec<V3> = (0..cols).map(|i| { let a = std::f64::consts::TAU * i as f64 / cols as f64; [a.sin(), 0.0, a.cos()] }).collect();
    let ys: Vec<f64> = (0..=rows).map(|r| o[1] - drop_all * r as f64 / rows as f64).collect();
    // per row, how far out it must be each way to clear what it goes round
    let need: Vec<Vec<f64>> = ys.iter().enumerate().map(|(r, &y)| {
        // (the top round the waist alone: a thigh raised to it is hung over, not hung from)
        let band: Vec<V3> = (if r == 0 { waist } else { points }).iter().filter(|q| (q[1] - y).abs() < 0.025).map(|q| [q[0] - o[0], 0.0, q[2] - o[2]]).collect();
        // how far out the outline of what it goes round reaches each way (its support: a ring
        // that far out each way encloses it)
        let raw: Vec<f64> = dirs.iter().map(|d| band.iter().map(|q| dot(*q, *d)).fold(0.0, f64::max)).collect();
        let mut radius = raw.clone();
        // rounded round, never in from what it goes round
        for _ in 0..4 {
            let prev = radius.clone();
            for i in 0..cols {
                radius[i] = ((prev[(i + cols - 1) % cols] + 2.0 * prev[i] + prev[(i + 1) % cols]) / 4.0).max(raw[i]);
            }
        }
        radius.iter().map(|r| r + under + 0.008).collect()
    }).collect();
    // hung from the waist: each way down, in a straight line from the waist to whatever it hangs
    // over (a knee), then straight down from there
    let mut v = Vec::new();
    let mut prof = vec![vec![0.0f64; cols]; rows + 1];
    for i in 0..cols {
        let r0 = need[0][i];
        for (k, row) in need.iter().enumerate() {
            for (r, p) in prof.iter_mut().enumerate() {
                let tent = if r >= k { row[i] } else { r0 + (row[i] - r0) * r as f64 / k as f64 };
                p[i] = p[i].max(tent);
            }
        }
    }
    for (r, &y) in ys.iter().enumerate() {
        let flare = s.flare * (o[1] - y);
        for i in 0..cols {
            let rr = prof[r][i] + flare;
            v.push([o[0] + dirs[i][0] * rr, y, o[2] + dirs[i][2] * rr]);
        }
    }
    let mut tris = Vec::new();
    for r in 0..rows {
        for i in 0..cols {
            let j = (i + 1) % cols;
            let (a, b, cc, d) = ((r * cols + i) as u32, (r * cols + j) as u32, ((r + 1) * cols + i) as u32, ((r + 1) * cols + j) as u32);
            // facing out
            tris.push([a, cc, d]);
            tris.push([a, d, b]);
        }
    }
    Ok((v, tris))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_piece_is_whole_and_its_rim_is_on_the_line() {
        // a strip of two triangles cut at x = 0.5
        let v = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let tris = [[0, 1, 2], [0, 2, 3]];
        let field: Vec<f64> = v.iter().map(|p| 0.5 - p[0]).collect();
        let c = Cut::new(&tris, &field);
        let p = c.on(&v);
        assert!(p.iter().all(|q| q[0] <= 0.5 + 1e-9));
        // one new corner per edge crossed (bottom, diagonal, top): the diagonal's is shared
        assert_eq!(p.iter().filter(|q| (q[0] - 0.5).abs() < 1e-9).count(), 3);
        let area: f64 = c.triangles.iter().map(|t| norm(crate::tri_normal_points(p[t[0] as usize], p[t[1] as usize], p[t[2] as usize])) / 2.0).sum();
        assert!((area - 0.5).abs() < 1e-9, "{area}");
    }

    #[test]
    fn a_grown_shell_is_closed() {
        for body in [crate::Body::Male, crate::Body::Female, crate::Body::Mannequin] {
            let t = crate::template(body).unwrap();
            let welded: Vec<[u32; 3]> = t.triangles.iter().map(|tr| tr.map(|i| t.same[i as usize])).collect();
            for g in GARMENTS {
                for (cut, s) in cuts(t, g, &t.positions, &welded).unwrap() {
                    let (v, tris) = grow(&cut.on(&t.positions), &cut.triangles, s, &[]);
                    assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
                    assert!(wear::rim(&tris).is_empty(), "{body:?} {}: open", g.id);
                    assert!(cut.triangles.len() > 50, "{body:?} {}: {} triangles", g.id, cut.triangles.len());
                }
            }
        }
    }
}
