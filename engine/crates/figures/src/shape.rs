//! A body's own proportions beyond height, weight and muscle (3DTools FigureBuilder): limb and
//! torso lengths, girths, the head's length and width, the face, and the bust.
//!
//! Everything here is a setting on the stock body, never an edited mesh, so a figure is still the
//! stock model plus numbers and keeps its skeleton (clothes, hats, hands and poses all fit it).
//! Three kinds of change:
//!
//! - **Lengths** (upper and lower arm, torso, upper and lower leg, foot): the bone is stretched
//!   along its own axis. In the rest pose, what lies along the bone is drawn out, and everything
//!   beyond its far end (the joints below it and their skin) moves on by the extra length; the
//!   skeleton's rest transforms and the joints' own offsets are moved to match, so the skeleton
//!   is the same joints, only longer. Skin is moved by its share of weight on the stretched
//!   bone and the bones below it, so the blend at a joint stays smooth.
//! - **Girths** (neck, chest, waist, hips, thigh, calf, foot width, head width and length): the
//!   cross-section factors the weight and muscle already set (see `girths` in the crate root),
//!   multiplied.
//! - **Face and bust**: the skin in a small region moved smoothly (a falloff to nothing at the
//!   region's edge), in the rest pose, by how much of it hangs on the head (or the chest).
//!   Regions are placed from the head's box and the chest's own shape, so they fit each body.
//!
//! All of it is worked out on the original rest pose and added up, so the changes don't depend
//! on each other's order.

use std::sync::Arc;

use crate::math::{Mat4, V3, add, dot, norm, scale, sub};
use crate::{Body, Template};

/// The settings, as factors of the stock body's own (1: unchanged). `bust`: None leaves the chest
/// as modelled; Some(size) sets the bust, 1 being the female model's, 0 none.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub upper_arm: f64,
    pub lower_arm: f64,
    pub torso: f64,
    pub upper_leg: f64,
    pub lower_leg: f64,
    pub foot_length: f64,
    pub foot_width: f64,
    pub hand_width: f64,
    pub neck: f64,
    pub chest: f64,
    pub waist: f64,
    pub hip: f64,
    pub thigh: f64,
    pub calf: f64,
    pub head_length: f64,
    pub head_width: f64,
    pub eye_distance: f64,
    pub eye_height: f64,
    pub cheekbones: f64,
    pub jaw_width: f64,
    pub jaw_depth: f64,
    pub bust: Option<f64>,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            upper_arm: 1.0, lower_arm: 1.0, torso: 1.0, upper_leg: 1.0, lower_leg: 1.0, foot_length: 1.0, foot_width: 1.0,
            hand_width: 1.0, neck: 1.0, chest: 1.0, waist: 1.0, hip: 1.0, thigh: 1.0, calf: 1.0, head_length: 1.0,
            head_width: 1.0, eye_distance: 1.0, eye_height: 1.0, cheekbones: 1.0, jaw_width: 1.0, jaw_depth: 1.0, bust: None,
        }
    }
}

/// The factor settings by key (`bust` apart): what the makers and files call them.
pub const KEYS: &[&str] = &[
    "upper_arm", "lower_arm", "torso", "upper_leg", "lower_leg", "foot_length", "foot_width", "hand_width", "neck", "chest",
    "waist", "hip", "thigh", "calf", "head_length", "head_width", "eye_distance", "eye_height", "cheekbones", "jaw_width", "jaw_depth",
];

impl Shape {
    fn field(&mut self, key: &str) -> Option<&mut f64> {
        Some(match key {
            "upper_arm" => &mut self.upper_arm,
            "lower_arm" => &mut self.lower_arm,
            "torso" => &mut self.torso,
            "upper_leg" => &mut self.upper_leg,
            "lower_leg" => &mut self.lower_leg,
            "foot_length" => &mut self.foot_length,
            "foot_width" => &mut self.foot_width,
            "hand_width" => &mut self.hand_width,
            "neck" => &mut self.neck,
            "chest" => &mut self.chest,
            "waist" => &mut self.waist,
            "hip" => &mut self.hip,
            "thigh" => &mut self.thigh,
            "calf" => &mut self.calf,
            "head_length" => &mut self.head_length,
            "head_width" => &mut self.head_width,
            "eye_distance" => &mut self.eye_distance,
            "eye_height" => &mut self.eye_height,
            "cheekbones" => &mut self.cheekbones,
            "jaw_width" => &mut self.jaw_width,
            "jaw_depth" => &mut self.jaw_depth,
            _ => return None,
        })
    }

    /// Set a factor by key: false if there is no such setting.
    pub fn set(&mut self, key: &str, value: f64) -> bool {
        match self.field(key) {
            Some(f) => {
                *f = value;
                true
            }
            None => false,
        }
    }

    pub fn get(&self, key: &str) -> Option<f64> {
        self.clone().field(key).map(|f| *f)
    }

    /// Whether the skin or skeleton itself changes (the girths alone don't need a new template).
    pub(crate) fn moves_skin(&self) -> bool {
        let one = |x: f64| (x - 1.0).abs() < 1e-12;
        !(one(self.upper_arm) && one(self.lower_arm) && one(self.torso) && one(self.upper_leg) && one(self.lower_leg) && one(self.foot_length)
            && one(self.hand_width) && one(self.eye_distance) && one(self.eye_height) && one(self.cheekbones) && one(self.jaw_width)
            && one(self.jaw_depth) && self.bust.is_none())
    }

    /// The girth factors (side to side, front to back) for a bone (by its name without _l/_r).
    pub(crate) fn girth(&self, key: &str) -> (f64, f64) {
        match key {
            "neck_01" => (self.neck, self.neck),
            "spine_03" => (self.chest, self.chest),
            "spine_01" | "spine_02" => (self.waist, self.waist),
            "pelvis" => (self.hip, self.hip),
            "thigh" => (self.thigh, self.thigh),
            "calf" => (self.calf, self.calf),
            "foot" | "ball" => (self.foot_width, 1.0),
            "Head" => (self.head_width, self.head_length),
            _ => (1.0, 1.0),
        }
    }
}

/// A bone drawn out: from `o` along unit `u` for `len`, by factor `k`; `members` the joints at
/// and below it.
#[derive(Clone, Debug)]
struct Stretch {
    o: V3,
    u: V3,
    len: f64,
    k: f64,
    members: Vec<bool>,
}

/// The stock body's face, from its head's box (rest pose, the model's units).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face {
    /// The head's middle (x), its chin (lowest y), height, width and depth.
    pub cx: f64,
    pub chin: f64,
    pub h: f64,
    pub w: f64,
    pub d: f64,
    pub zc: f64,
    /// Each eye's centre, left (+x) first; each cheekbone's.
    pub eyes: [V3; 2],
    pub cheeks: [V3; 2],
    /// Height of the jaw's top.
    pub jaw_top: f64,
}

impl Face {
    pub(crate) fn of(t: &Template) -> Option<Face> {
        let head = t.names.iter().position(|n| n == "Head")?;
        // the head's own skin: the box of what hangs mostly on the head
        let pts: Vec<V3> = t.positions.iter().zip(&t.skin).filter(|(_, sk)| dominant(sk) == head).map(|(p, _)| *p).collect();
        if pts.is_empty() {
            return None;
        }
        let lo = pts.iter().fold([f64::MAX; 3], |a, p| [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])]);
        let hi = pts.iter().fold([f64::MIN; 3], |a, p| [a[0].max(p[0]), a[1].max(p[1]), a[2].max(p[2])]);
        let (w, h, d) = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
        let cx = (lo[0] + hi[0]) / 2.0;
        let zc = (lo[2] + hi[2]) / 2.0;
        let eye_y = lo[1] + EYE_UP * h;
        let eye_x = EYE_OUT * w;
        let eye_z = hi[2] - EYE_IN * d;
        let cheek_y = eye_y - CHEEK_DOWN * h;
        Some(Face {
            cx,
            chin: lo[1],
            h,
            w,
            d,
            zc,
            eyes: [[cx + eye_x, eye_y, eye_z], [cx - eye_x, eye_y, eye_z]],
            cheeks: [[cx + CHEEK_OUT * w, cheek_y, hi[2] - CHEEK_IN * d], [cx - CHEEK_OUT * w, cheek_y, hi[2] - CHEEK_IN * d]],
            jaw_top: lo[1] + JAW_TOP * h,
        })
    }
}

// Where the face's parts are, as shares of the head's box (chin to crown, ear to ear, back to
// front): set once from the four bodies (they share these closely; see the tests' renders).
const EYE_UP: f64 = 0.47;
const EYE_OUT: f64 = 0.155;
const EYE_IN: f64 = 0.16;
const EYE_R: f64 = 0.17;
const CHEEK_DOWN: f64 = 0.1;
const CHEEK_OUT: f64 = 0.31;
const CHEEK_IN: f64 = 0.3;
const CHEEK_R: f64 = 0.2;
const JAW_TOP: f64 = 0.3;

/// The stock body's bust: each side's centre on the chest, how far it reaches, the way it faces,
/// and how far the female model's stands out (what a size of 1 is).
#[derive(Clone, Copy, Debug)]
struct Bust {
    centres: [V3; 2],
    r: f64,
    proud: f64,
    /// The body's own bust size, on the same scale (the female model's 1).
    own: f64,
}

impl Bust {
    fn of(t: &Template) -> Option<Bust> {
        let at = |n: &str| t.names.iter().position(|x| x == n).map(|j| t.rest[j].origin());
        let (s2, s3, neck) = (at("spine_02")?, at("spine_03")?, at("neck_01")?);
        let chest_j: Vec<usize> = ["spine_02", "spine_03"].iter().filter_map(|n| t.names.iter().position(|x| x == n)).collect();
        let (y0, y1) = (s2[1], (s3[1] + neck[1]) / 2.0);
        // the shoulders' span: what the bust's size goes by
        let width = norm(sub(at("upperarm_l")?, at("upperarm_r")?));
        // the front-most chest point each side, off the middle line
        let mut best = [None::<V3>; 2];
        for (p, sk) in t.positions.iter().zip(&t.skin) {
            if !chest_j.contains(&dominant(sk)) || p[1] < y0 || p[1] > y1 || p[0].abs() < 0.12 * width {
                continue;
            }
            let i = usize::from(p[0] < 0.0);
            if best[i].is_none_or(|b| p[2] > b[2]) {
                best[i] = Some(*p);
            }
        }
        let (l, r) = (best[0]?, best[1]?);
        let r_ = 0.3 * width;
        let own = match t.body {
            Body::Female => 1.0,
            Body::MannequinFemale => 0.6,
            _ => 0.0,
        };
        Some(Bust { centres: [l, r], r: r_, proud: 0.2 * width, own })
    }
}

/// The skin moved by a body's settings, for any points skinned to its bones (the body's own, and
/// anything fitted to it: clothes). Worked out on the stock rest pose.
#[derive(Clone, Debug)]
pub(crate) struct Field {
    stretches: Vec<Stretch>,
    head: Option<usize>,
    chest: Vec<usize>,
    face: Option<Face>,
    bust: Option<Bust>,
    s: Shape,
}

/// The joint a vertex hangs on most.
pub(crate) fn dominant(sk: &[(u16, f64); 4]) -> usize {
    sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |e| e.0 as usize)
}

/// A smooth falloff: 1 at the centre, 0 at `r` and beyond.
fn fall(d: f64, r: f64) -> f64 {
    if d >= r {
        0.0
    } else {
        let x = 1.0 - (d / r) * (d / r);
        x * x
    }
}

/// 0 below `a`, 1 above `b`, smoothly between (a > b turns it round).
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Field {
    fn new(t: &Template, s: &Shape) -> Field {
        let j = |n: &str| t.names.iter().position(|x| x == n);
        let mut stretches = Vec::new();
        let mut bone = |from: &str, to: &str, k: f64| {
            if (k - 1.0).abs() < 1e-12 {
                return;
            }
            let (Some(a), Some(b)) = (j(from), j(to)) else { return };
            let o = t.rest[a].origin();
            let along = sub(t.rest[b].origin(), o);
            let len = norm(along);
            if len < 1e-9 {
                return;
            }
            let mut members = vec![false; t.names.len()];
            for i in crate::subtree(t, a) {
                members[i] = true;
            }
            stretches.push(Stretch { o, u: scale(along, 1.0 / len), len, k, members });
        };
        for side in ["l", "r"] {
            bone(&format!("upperarm_{side}"), &format!("lowerarm_{side}"), s.upper_arm);
            bone(&format!("lowerarm_{side}"), &format!("hand_{side}"), s.lower_arm);
            bone(&format!("thigh_{side}"), &format!("calf_{side}"), s.upper_leg);
            bone(&format!("calf_{side}"), &format!("foot_{side}"), s.lower_leg);
            bone(&format!("foot_{side}"), &format!("ball_{side}"), s.foot_length);
            bone(&format!("ball_{side}"), &format!("ball_leaf_{side}"), s.foot_length);
        }
        bone("spine_01", "neck_01", s.torso);
        // the trunk: what the bust may move (not the arms)
        let chest = ["pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "clavicle_l", "clavicle_r"].iter().filter_map(|n| j(n)).collect();
        Field { stretches, head: j("Head"), chest, face: Face::of(t), bust: if s.bust.is_some() { Bust::of(t) } else { None }, s: s.clone() }
    }

    /// How far a joint moves (rest pose): by the bones stretched above it.
    fn joint(&self, t: &Template, j: usize) -> V3 {
        let p = t.rest[j].origin();
        self.stretches.iter().filter(|s| s.members[j]).fold([0.0; 3], |acc, s| add(acc, scale(s.u, dot(sub(p, s.o), s.u).clamp(0.0, s.len) * (s.k - 1.0))))
    }

    /// How far a point skinned with `sk` moves (rest pose).
    pub(crate) fn displace(&self, p: V3, sk: &[(u16, f64); 4]) -> V3 {
        let total: f64 = sk.iter().filter(|e| e.1 > 0.0).map(|e| e.1).sum();
        if total <= 0.0 {
            return [0.0; 3];
        }
        let share = |f: &dyn Fn(usize) -> bool| sk.iter().filter(|e| e.1 > 0.0 && f(e.0 as usize)).map(|e| e.1).sum::<f64>() / total;
        let mut d = [0.0; 3];
        for s in &self.stretches {
            let w = share(&|j| s.members[j]);
            if w > 0.0 {
                d = add(d, scale(s.u, w * dot(sub(p, s.o), s.u).clamp(0.0, s.len) * (s.k - 1.0)));
            }
        }
        if let (Some(head), Some(f)) = (self.head, self.face) {
            let w = share(&|j| j == head);
            if w > 0.0 {
                d = add(d, scale(self.face_move(&f, p), w));
            }
        }
        if let (Some(b), Some(size)) = (self.bust, self.s.bust) {
            let w = share(&|j| self.chest.contains(&j));
            let change = size - b.own;
            if w > 0.0 && change.abs() > 1e-12 {
                for c in b.centres {
                    // a dome: forward most at the centre, a little down
                    let f = fall(norm(sub(p, c)), b.r);
                    if f > 0.0 {
                        d = add(d, scale([0.0, -0.25, 1.0], w * f * change * b.proud));
                    }
                }
            }
        }
        d
    }

    /// The face's moves at `p` (as if it hung on the head alone).
    fn face_move(&self, f: &Face, p: V3) -> V3 {
        let s = &self.s;
        let mut d = [0.0; 3];
        // the eyes apart (each toward its own side) and up or down
        for (i, e) in f.eyes.iter().enumerate() {
            let k = fall(norm(sub(p, *e)), EYE_R * f.w);
            if k > 0.0 {
                let side = if i == 0 { 1.0 } else { -1.0 };
                d[0] += k * side * (s.eye_distance - 1.0) * (e[0] - f.cx).abs();
                d[1] += k * (s.eye_height - 1.0) * (e[1] - f.chin);
            }
        }
        // the cheekbones out from the middle
        for c in &f.cheeks {
            let k = fall(norm(sub(p, *c)), CHEEK_R * f.w);
            if k > 0.0 {
                d[0] += k * (s.cheekbones - 1.0) * (p[0] - f.cx);
            }
        }
        // the jaw: the lower face, in front, wider or deeper
        let low = smooth(f.jaw_top + 0.1 * f.h, f.jaw_top - 0.15 * f.h, p[1]);
        let ahead = smooth(f.zc - 0.1 * f.d, f.zc + 0.15 * f.d, p[2]);
        let k = low * ahead;
        if k > 0.0 {
            d[0] += k * (s.jaw_width - 1.0) * (p[0] - f.cx);
            d[2] += k * (s.jaw_depth - 1.0) * (p[2] - f.zc).max(0.0);
        }
        d
    }
}

/// The body's template with its skin and skeleton changed by the settings (see the module notes).
pub(crate) fn apply(t: &Template, s: &Shape) -> Template {
    let field = Field::new(t, s);
    let mut n = t.clone();
    let moved: Vec<V3> = (0..t.names.len()).map(|j| field.joint(t, j)).collect();
    // the rest pose's joints, moved
    for j in 0..t.names.len() {
        n.rest[j] = Mat4::translation(moved[j]).mul(&t.rest[j]);
    }
    // and each joint's own offset from its parent, so posing builds the same rest pose
    for c in 0..t.names.len() {
        let (above, d_above) = match t.parent[c] {
            Some(p) => (t.rest[p], moved[p]),
            None => (t.base[c], [0.0; 3]),
        };
        let d = sub(moved[c], d_above);
        if norm(d) > 0.0 {
            let inv = above.inverse();
            let o = t.rest[c].origin();
            n.local[c].0 = add(t.local[c].0, sub(inv.point(add(o, d)), inv.point(o)));
        }
    }
    n.positions = t.positions.iter().zip(&t.skin).map(|(&p, sk)| add(p, field.displace(p, sk))).collect();
    // the boxes hats and shoes are fitted to, over the moved skin
    let rebox = |b: (V3, V3)| -> (V3, V3) {
        let inside = |p: &V3| (0..3).all(|i| p[i] >= b.0[i] && p[i] <= b.1[i]);
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for (p, q) in t.positions.iter().zip(&n.positions) {
            if inside(p) {
                for i in 0..3 {
                    lo[i] = lo[i].min(q[i]);
                    hi[i] = hi[i].max(q[i]);
                }
            }
        }
        if lo[0] <= hi[0] { (lo, hi) } else { b }
    };
    n.head_box = rebox(t.head_box);
    n.foot_box = rebox(t.foot_box);
    n.hand_width = s.hand_width;
    n.field = Some(Arc::new(field));
    n
}
