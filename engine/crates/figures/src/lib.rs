//! Human figures for tabletop miniatures, written for 3DTools.
//!
//! The bodies are Quaternius's rigged "Universal Base Characters" (male and female, both
//! "superhero" proportioned) and the mannequin of his "Universal Animation Library", all CC0 and
//! all on one skeleton (assets/, made by assets/strip.py). A figure is one of them:
//!
//! - reshaped per vertex: each vertex moves toward or away from the axis of each bone it is
//!   skinned to, by that bone's cross-section factor, blended by its skin weights (as the CoD
//!   Character Generator does). Weight (through the body mass index) and muscle set the factors;
//!   bone scale is not used for this, since it would carry on down the limbs;
//! - posed by its skeleton: shoulders and hips moved apart or together and head and hands scaled
//!   (heroic proportions), as changes to those bones' own transforms so they hold in any pose;
//!   then either standing with the arms lowered from the T-pose the models are made in, or a
//!   moment of one of the Universal Animation Library's animations (CC0, same skeleton; see
//!   [`poses`]), each bone turned as the animation has it and the pelvis moved with it. Each vertex
//!   follows its bones (linear blend skinning);
//! - scaled so that, standing, it is the character's height; then put on the ground.
//!
//! The result is in metres in the models' own frame: Y up, the figure facing +Z, its left +X.
//! It is a closed surface, but posing can make parts pass through each other (an arm into the
//! side): callers that need a valid solid merge it (3DTools' repair does).

pub mod glb;
mod blades;
mod grown;
mod hands;
mod hats;
mod shields;
pub mod math;
pub mod models;
pub mod poses;
pub mod wear;
mod dress;
pub mod custom;
pub mod fitted;
pub mod shape;
pub mod tape;
pub mod rigged;

pub use shape::Shape;
pub use wear::{Family, Slot};

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use math::{Mat4, V3, add, dot, norm, scale, sub, unit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Male,
    Female,
    Mannequin,
    MannequinFemale,
    /// Quaternius's modular characters: bodies made of their own pieces (head, body, legs, feet).
    ModularMan,
    ModularWoman,
}

impl Body {
    pub const ALL: [Body; 6] = [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale, Body::ModularMan, Body::ModularWoman];

    pub fn id(self) -> &'static str {
        match self {
            Body::Male => "male",
            Body::Female => "female",
            Body::Mannequin => "mannequin",
            Body::MannequinFemale => "mannequin_female",
            Body::ModularMan => "modular_man",
            Body::ModularWoman => "modular_woman",
        }
    }

    pub fn from_id(id: &str) -> Option<Body> {
        Body::ALL.into_iter().find(|b| b.id() == id)
    }

    /// Made as a woman: wears the women's cut of clothes made in both.
    pub fn female(self) -> bool {
        matches!(self, Body::Female | Body::MannequinFemale | Body::ModularWoman)
    }

    /// The wardrobe it takes.
    pub fn family(self) -> Family {
        match self {
            Body::ModularMan => Family::ModularMen,
            Body::ModularWoman => Family::ModularWomen,
            _ => Family::Base,
        }
    }

    /// The rig its skeleton is in wear.bin, for items made on it (which need no moving onto it).
    pub(crate) fn rig(self) -> Option<&'static str> {
        match self {
            Body::Female => Some("ubc_female"),
            Body::ModularMan => Some("modular_men"),
            Body::ModularWoman => Some("modular_women"),
            _ => None,
        }
    }

    /// The piece of each part a modular body is made of unless another is chosen: the character
    /// its body file is.
    pub fn default_piece(self) -> &'static str {
        match self {
            Body::ModularMan => "casual_2",
            _ => "casual",
        }
    }

    fn glb(self) -> &'static [u8] {
        match self {
            Body::Male => include_bytes!("../assets/body_male.glb"),
            Body::Female => include_bytes!("../assets/body_female.glb"),
            Body::Mannequin => include_bytes!("../assets/body_mannequin.glb"),
            Body::MannequinFemale => include_bytes!("../assets/body_mannequin_female.glb"),
            Body::ModularMan => include_bytes!("../assets/body_modular_men.glb"),
            Body::ModularWoman => include_bytes!("../assets/body_modular_women.glb"),
        }
    }

    /// How muscular the model is as it comes, on the 0..1 scale of [`Build::muscle`].
    fn modelled_muscle(self) -> f64 {
        match self {
            Body::Male | Body::Female => 1.0,
            Body::Mannequin | Body::MannequinFemale | Body::ModularMan | Body::ModularWoman => 0.5,
        }
    }
}

/// What a figure is to look like.
#[derive(Clone, Debug)]
pub struct Build {
    pub body: Body,
    /// The character's height, metres (feet to crown, standing).
    pub height: f64,
    /// Kilograms: with the height, the body mass index sets how much girth the body carries.
    pub weight: f64,
    /// 0 (slight) to 1 (bodybuilder); 0.5 is an ordinarily fit person.
    pub muscle: f64,
    /// Shoulder span, hip span, head size and hand size as shares of the model's own.
    pub shoulders: f64,
    pub hips: f64,
    pub head: f64,
    pub hands: f64,
    pub pose: Pose,
    /// What it wears and carries: an item (by id, see [`wear::items`]) per slot.
    pub wear: Vec<(Slot, String)>,
    /// Its head, or another in its place.
    pub head_swap: HeadSwap,
    /// The least thickness (metres, at the character's size) an open shell (a sleeve, a hat's
    /// brim, a cape) is made solid with.
    pub thickness: f64,
    /// Its own proportions beyond those: limb lengths, girths, head and face, bust (see [`shape`]).
    pub shape: Shape,
    /// Steps of Loop subdivision rounding the body (and one, what it wears; 0: the models' own
    /// facets).
    pub smoothing: usize,
}

impl Default for Build {
    fn default() -> Self {
        Build {
            body: Body::Male, height: 1.75, weight: 75.0, muscle: 0.5, shoulders: 1.0, hips: 1.0, head: 1.0, hands: 1.0,
            pose: Pose::Standing { arms_down: 75.0 }, wear: Vec::new(), head_swap: HeadSwap::Own, thickness: 0.01, smoothing: 0,
            shape: Shape::default(),
        }
    }
}

/// A head in place of the body's own.
#[derive(Clone, Debug, Default)]
pub enum HeadSwap {
    #[default]
    Own,
    /// One of the heads of wear.bin (slot "head" of the data).
    Item(String),
    /// A mesh (a head scan): Y up, the face toward +Z, any size. It is tilted `tilt` degrees
    /// (positive: the face down) and turned `turn` degrees about the vertical, sized so its head is
    /// `size` times as wide as the body's own (or, with `true_size` the metres one of its units
    /// is, `size` times its own real size: a scan of a person, kept that person's size on a
    /// figure of that person's height), its top where the body's crown is (raised by `lift`,
    /// metres) and cut off at the middle of the neck.
    Scan { positions: Vec<V3>, triangles: Vec<[u32; 3]>, size: f64, turn: f64, tilt: f64, lift: f64, true_size: Option<f64> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pose {
    /// Standing as modelled, the arms lowered this many degrees from the T-pose (about 75: at the
    /// sides, 45: an A-pose).
    Standing { arms_down: f64 },
    /// A moment (0..1) of an animation of the library, by name ([`animations`]).
    Animation { name: String, moment: f64 },
    /// A pose made by hand ([`custom`]): from a moment of an animation (or, with none, the rest
    /// pose the bodies are made in), the listed joints' local rotations (x, y, z, w) set, and the
    /// pelvis moved (in the library mannequin's units, as an animation's) if given.
    Custom { from: Option<(String, f64)>, turns: Vec<(String, [f64; 4])>, pelvis: Option<V3> },
}

/// The animations a figure can be posed in: (name, readable label), by label. The library's
/// A-pose to T-pose reference is left out (standing covers it).
pub fn animations() -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = poses::library()?
        .clips
        .iter()
        .filter(|c| c.name != "A_TPose")
        .map(|c| (c.name.clone(), poses::label(&c.name)))
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

/// A figure's surface: metres, Y up, facing +Z, feet on y = 0, centred between the feet. The
/// body (with its head, or the one in its place) and, apart, each item it wears or carries.
pub struct Figure {
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    pub parts: Vec<Part>,
}

/// An item on the figure, in the figure's frame. Closed, but it may pass through itself and the body.
pub struct Part {
    pub slot: Slot,
    pub name: String,
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    /// Grown from the body (see [`grown`]): as smooth as the body already.
    pub fitted: bool,
}

/// The body mass index the models' girth stands for.
const MODEL_BMI: f64 = 23.0;

/// Cross-section factors per bone (keys: bone names without _l/_r) that take the superhero
/// models down to an ordinarily fit person, from the CoD Character Generator. Applied twice over
/// they make a slight build; inverted, a bodybuilder's.
const MUSCLE: &[(&str, f64)] = &[
    ("spine_01", 0.94), ("spine_02", 0.93), ("spine_03", 0.93), ("neck_01", 0.95), ("clavicle", 0.95),
    ("upperarm", 0.86), ("lowerarm", 0.9), ("thigh", 0.92), ("calf", 0.94),
];

/// Where extra weight goes: the share of the body's girth change each bone's cross-section takes.
const FAT: &[(&str, f64)] = &[
    ("pelvis", 1.1), ("spine_01", 1.35), ("spine_02", 1.15), ("spine_03", 0.8), ("neck_01", 0.7), ("Head", 0.15),
    ("clavicle", 0.4), ("upperarm", 0.85), ("lowerarm", 0.55), ("hand", 0.2), ("finger", 0.15),
    ("thigh", 1.0), ("calf", 0.6), ("foot", 0.1), ("ball", 0.05),
];

/// The belly: what of these bones' girth change goes forward on top (fat sits in front).
const BELLY: &[(&str, f64)] = &[("pelvis", 0.4), ("spine_01", 0.9), ("spine_02", 0.6)];

/// The female model's hips are extreme; this is the CoD Character Generator's correction.
const FEMALE_PELVIS: f64 = 0.85;

fn base_name(name: &str) -> &str {
    let n = name.strip_suffix("_l").or_else(|| name.strip_suffix("_r")).unwrap_or(name);
    let finger = ["index_", "middle_", "pinky_", "ring_", "thumb_"].iter().any(|f| n.starts_with(f));
    if finger { "finger" } else { n }
}

fn lookup(table: &[(&str, f64)], key: &str) -> Option<f64> {
    table.iter().find(|(k, _)| *k == key).map(|&(_, v)| v)
}

/// A model read and measured once.
#[derive(Clone)]
struct Template {
    /// The body it is.
    body: Body,
    /// The joints' names in the model (`names` has them as the bodies call them).
    own: Vec<String>,
    names: Vec<String>,
    /// Per joint: its parent and children (joint indices), what it hangs from when its parent is
    /// not a joint (the armature's transform), its own rest transform (translation, rotation,
    /// scale) and its rest transform in the world.
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    base: Vec<Mat4>,
    local: Vec<(V3, [f64; 4], V3)>,
    rest: Vec<Mat4>,
    /// Vertices where the rest pose puts them (world).
    positions: Vec<V3>,
    skin: Vec<[(u16, f64); 4]>,
    triangles: Vec<[u32; 3]>,
    /// Per vertex: the first vertex at the same rest position (copies along texture seams move
    /// as one), and the neighbours of each such first vertex across the surface.
    same: Vec<u32>,
    neighbours: Vec<Vec<u32>>,
    /// The boxes (rest pose) the head and the left foot fill: what hats, hair and shoes are fitted to.
    head_box: (V3, V3),
    foot_box: (V3, V3),
    /// The made hands' width, as a share of the model's (see [`shape`]).
    hand_width: f64,
    /// The skin's moves by the body's own proportions, for points fitted to it (clothes); None
    /// for the stock body (see [`shape`]).
    field: Option<Arc<shape::Field>>,
}

fn template(body: Body) -> Result<&'static Template, String> {
    static CACHE: [OnceLock<Result<Template, String>>; 6] = [const { OnceLock::new() }; 6];
    let i = Body::ALL.iter().position(|&b| b == body).unwrap();
    CACHE[i].get_or_init(|| load(body.glb()).map(|mut t| { t.body = body; t })).as_ref().map_err(Clone::clone)
}

fn load(bytes: &[u8]) -> Result<Template, String> {
    let s = glb::read(bytes)?;
    // world transforms of every node, parents first
    let mut parent = vec![None; s.nodes.len()];
    for (i, n) in s.nodes.iter().enumerate() {
        for &c in &n.children {
            if c < parent.len() {
                parent[c] = Some(i);
            }
        }
    }
    let mut world: Vec<Option<Mat4>> = vec![None; s.nodes.len()];
    fn resolve(i: usize, s: &glb::Skinned, parent: &[Option<usize>], world: &mut Vec<Option<Mat4>>, depth: usize) -> Mat4 {
        if let Some(m) = world[i] {
            return m;
        }
        let m = match parent[i] {
            Some(p) if depth < 256 => resolve(p, s, parent, world, depth + 1).mul(&s.nodes[i].local),
            _ => s.nodes[i].local,
        };
        world[i] = Some(m);
        m
    }
    let rest: Vec<Mat4> = s.joints.iter().map(|&n| resolve(n, &s, &parent, &mut world, 0)).collect();
    let joint_of = |node: usize| s.joints.iter().position(|&n| n == node);
    let children = s.joints.iter().map(|&n| s.nodes[n].children.iter().filter_map(|&c| joint_of(c)).collect()).collect();
    let joint_parent: Vec<Option<usize>> = s.joints.iter().map(|&n| parent[n].and_then(joint_of)).collect();
    let base = s.joints.iter().zip(&joint_parent)
        .map(|(&n, jp)| match (jp, parent[n]) {
            (None, Some(p)) => resolve(p, &s, &parent, &mut world, 0),
            _ => Mat4::IDENTITY,
        })
        .collect();
    let local = s.joints.iter()
        .map(|&n| s.nodes[n].trs.ok_or_else(|| format!("joint {} is given as a matrix, which cannot be posed", s.nodes[n].name)))
        .collect::<Result<Vec<_>, _>>()?;
    let skinning: Vec<Mat4> = rest.iter().zip(&s.inverse_bind).map(|(w, ib)| w.mul(ib)).collect();
    let positions: Vec<V3> = s.positions.iter().zip(&s.skin)
        .map(|(&p, sk)| {
            let total: f64 = sk.iter().map(|&(_, w)| w).sum();
            if total <= 0.0 {
                return p;
            }
            sk.iter().filter(|&&(_, w)| w > 0.0).fold([0.0; 3], |acc, &(j, w)| add(acc, scale(skinning[j as usize].point(p), w / total)))
        })
        .collect();
    let mut first: std::collections::HashMap<[u64; 3], u32> = std::collections::HashMap::new();
    let same: Vec<u32> = positions.iter().enumerate()
        .map(|(i, p): (usize, &V3)| *first.entry(p.map(f64::to_bits)).or_insert(i as u32))
        .collect();
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); positions.len()];
    for t in &s.triangles {
        for k in 0..3 {
            let (a, b) = (same[t[k] as usize], same[t[(k + 1) % 3] as usize]);
            if a != b {
                if !neighbours[a as usize].contains(&b) {
                    neighbours[a as usize].push(b);
                }
                if !neighbours[b as usize].contains(&a) {
                    neighbours[b as usize].push(a);
                }
            }
        }
    }
    // the joints by the bodies' names (a modular character's "UpperArm.L" as "upperarm_l"), so
    // everything that finds a joint by name finds it on any body; the first to take a name keeps
    // it ("Body" and "Hips" both stand for the pelvis)
    let mut names: Vec<String> = Vec::new();
    for &n in &s.joints {
        let own = &s.nodes[n].name;
        let mapped = wear::body_joint(own);
        names.push(if names.contains(&mapped) || own == "Body" { own.clone() } else { mapped });
    }
    let dominant = |sk: &[(u16, f64); 4]| names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize].as_str();
    let fit = |pick: &dyn Fn(&str, V3) -> bool| {
        let mut b = ([f64::MAX; 3], [f64::MIN; 3]);
        for (p, sk) in positions.iter().zip(&s.skin) {
            if pick(dominant(sk), *p) {
                for k in 0..3 {
                    b.0[k] = b.0[k].min(p[k]);
                    b.1[k] = b.1[k].max(p[k]);
                }
            }
        }
        b
    };
    let head_box = fit(&|n, _| n == "Head");
    let foot_box = fit(&|n, p| (n == "foot_l" || n == "ball_l") && p[0] > 0.0);
    if head_box.0[0] > head_box.1[0] || foot_box.0[0] > foot_box.1[0] {
        return Err("the body has no head or no left foot to fit things to".into());
    }
    Ok(Template {
        body: Body::Male,
        own: s.joints.iter().map(|&n| s.nodes[n].name.clone()).collect(),
        head_box,
        foot_box,
        hand_width: 1.0,
        field: None,
        same,
        neighbours,
        names,
        parent: joint_parent,
        children,
        base,
        local,
        rest,
        positions,
        skin: s.skin,
        triangles: s.triangles,
    })
}

/// A bone's cross-section change: width (side to side) and depth (front to back), and how much
/// more what lies in front grows.
#[derive(Clone, Copy)]
struct Girth {
    w: f64,
    d: f64,
    front: f64,
}

fn girths(t: &Template, b: &Build) -> Vec<Girth> {
    let bmi = b.weight / (b.height * b.height);
    // girth goes with the square root of the cross-section, which goes with mass per height
    let fat = (bmi / MODEL_BMI).sqrt() - 1.0;
    let muscle_power = 2.0 * (b.body.modelled_muscle() - b.muscle.clamp(0.0, 1.0));
    t.names.iter().map(|name| {
        let key = base_name(name);
        let mut k = lookup(MUSCLE, key).map_or(1.0, |m| m.powf(muscle_power));
        if b.body == Body::Female && key == "pelvis" {
            k *= FEMALE_PELVIS;
        }
        let share = lookup(FAT, key).unwrap_or(0.0);
        let g = (1.0 + fat * share).max(0.5);
        let front = if fat > 0.0 { 1.0 + fat * lookup(BELLY, key).unwrap_or(0.0) * 2.0 } else { 1.0 };
        let (sw, sd) = b.shape.girth(key);
        Girth { w: k * g * sw, d: k * g * sd, front }
    }).collect()
}

/// The rest-pose vertices with each bone's cross-section changed (see the module notes).
fn reshape(t: &Template, girth: &[Girth]) -> Vec<V3> {
    // (the template's own skin has its proportions' moves already: see [`template_for`])
    girth_points(t, girth, &t.positions, &t.skin)
}

/// Any points skinned to the body's bones (rest pose, fitted to the stock body) reshaped as the
/// body is: moved by its own proportions, then its girths.
fn reshape_points(t: &Template, girth: &[Girth], points: &[V3], skin: &[[(u16, f64); 4]]) -> Vec<V3> {
    match &t.field {
        Some(f) => {
            let moved: Vec<V3> = points.iter().zip(skin).map(|(&p, sk)| add(p, f.displace(p, sk))).collect();
            girth_points(t, girth, &moved, skin)
        }
        None => girth_points(t, girth, points, skin),
    }
}

/// The template the build's body is made from: the stock one, or, with its own proportions
/// changing the skin or skeleton, a copy changed by them (see [`shape`]).
fn template_for(b: &Build) -> Result<Cow<'static, Template>, String> {
    let t = template(b.body)?;
    if b.body.family() != Family::Base || !b.shape.moves_skin() {
        return Ok(Cow::Borrowed(t));
    }
    Ok(Cow::Owned(shape::apply(t, &b.shape)))
}

/// Points skinned to the body's bones with each bone's cross-section changed.
fn girth_points(t: &Template, girth: &[Girth], points: &[V3], skin: &[[(u16, f64); 4]]) -> Vec<V3> {
    // per bone: origin, unit axis (bones run along their local +Y), and the side and forward
    // directions across it; None for bones lying sideways (collarbones, T-posed arms), which
    // change evenly
    let frames: Vec<(V3, V3, Option<(V3, V3)>)> = t.rest.iter().map(|m| {
        let axis = unit(m.axis(1));
        let side = sub([1.0, 0.0, 0.0], scale(axis, axis[0]));
        let fwd = unit(sub([0.0, 0.0, 1.0], scale(axis, axis[2])));
        (m.origin(), axis, (norm(side) > 0.5).then(|| (unit(side), fwd)))
    }).collect();
    points.iter().zip(skin).map(|(&p, sk)| {
        let mut acc = [0.0; 3];
        let mut total = 0.0;
        for &(j, w) in sk.iter().filter(|&&(_, w)| w > 0.0) {
            let g = girth[j as usize];
            total += w;
            if g.w == 1.0 && g.d == 1.0 && g.front == 1.0 {
                acc = add(acc, scale(p, w));
                continue;
            }
            let (o, axis, across) = frames[j as usize];
            let c = add(o, scale(axis, dot(sub(p, o), axis)));
            let r = sub(p, c);
            let moved = match across {
                None => scale(r, (g.w + g.d) / 2.0),
                Some((side, fwd)) => {
                    let s = dot(r, side);
                    let mut m = add(scale(r, g.d), scale(side, s * (g.w - g.d)));
                    let ahead = dot(m, fwd);
                    if ahead > 0.0 {
                        m = add(m, scale(fwd, ahead * (g.front - 1.0)));
                    }
                    m
                }
            };
            acc = add(acc, scale(add(c, moved), w));
        }
        if total > 0.0 { scale(acc, 1.0 / total) } else { p }
    }).collect()
}

/// The posed world transform of every joint (see the module notes).
fn pose(t: &Template, b: &Build, pose: &Pose) -> Result<Vec<Mat4>, String> {
    if t.body.family() != Family::Base {
        // a modular character: posed as the male body is, its own bones turned as his are
        let u = template(Body::Male)?;
        let ub = Build { body: Body::Male, shoulders: 1.0, hips: 1.0, ..b.clone() };
        let posed = pose_of(u, &ub, pose)?;
        return Ok(transfer(t, u, &posed, b));
    }
    pose_of(t, b, pose)
}

/// A skeleton posed as another (with the same joint names, both made in a T-pose facing +Z) is:
/// each joint turned from rest as its namesake is (a joint without one as its parent), each bone
/// keeping its own length, the whole moved as the other's pelvis is (in proportion to the
/// heights of the two pelvises). Shoulder and hip span move the arms and legs out first.
fn transfer(t: &Template, u: &Template, posed: &[Mat4], b: &Build) -> Vec<Mat4> {
    let n = t.names.len();
    let mut rest: Vec<V3> = t.rest.iter().map(Mat4::origin).collect();
    for side in ["l", "r"] {
        for (bone, k) in [("upperarm", b.shoulders), ("thigh", b.hips)] {
            if let Some(j) = t.names.iter().position(|x| *x == format!("{bone}_{side}")) {
                let dx = t.rest[j].origin()[0] * (k - 1.0);
                for i in subtree(t, j) {
                    rest[i][0] += dx;
                }
            }
        }
    }
    let linear = |m: &Mat4| { let mut m = *m; m.0[12] = 0.0; m.0[13] = 0.0; m.0[14] = 0.0; m };
    let turn: Vec<Option<Mat4>> = t.names.iter().map(|name| {
        let k = u.names.iter().position(|x| x == name)?;
        Some(linear(&posed[k].mul(&u.rest[k].inverse())))
    }).collect();
    let pelvis = |tt: &Template| tt.names.iter().position(|x| x == "pelvis");
    let shift = match (pelvis(u), pelvis(t)) {
        (Some(pu), Some(pt)) => {
            let k = t.rest[pt].origin()[1] / u.rest[pu].origin()[1].max(1e-6);
            scale(sub(posed[pu].origin(), u.rest[pu].origin()), k)
        }
        _ => [0.0; 3],
    };
    let mut world: Vec<Option<(V3, Mat4)>> = vec![None; n];
    fn place(j: usize, t: &Template, rest: &[V3], turn: &[Option<Mat4>], shift: V3, world: &mut Vec<Option<(V3, Mat4)>>, depth: usize) -> (V3, Mat4) {
        if let Some(w) = world[j] {
            return w;
        }
        let out = match t.parent[j] {
            Some(p) if depth < 256 => {
                let (pp, pd) = place(p, t, rest, turn, shift, world, depth + 1);
                let d = turn[j].unwrap_or(pd);
                (add(pp, pd.point(sub(rest[j], rest[p]))), d)
            }
            _ => (add(rest[j], shift), turn[j].unwrap_or(Mat4::IDENTITY)),
        };
        world[j] = Some(out);
        out
    }
    (0..n).map(|j| {
        let (p, d) = place(j, t, &rest, &turn, shift, &mut world, 0);
        let mut m = d.mul(&linear(&t.rest[j]));
        m.0[12] = p[0];
        m.0[13] = p[1];
        m.0[14] = p[2];
        m
    }).collect()
}

/// [`pose`] for a body of the base characters' skeleton (the poses' own).
fn pose_of(t: &Template, b: &Build, pose: &Pose) -> Result<Vec<Mat4>, String> {
    let find = |name: &str| t.names.iter().position(|n| n == name);
    let local = locals(t, b, pose)?;
    let mut world: Vec<Option<Mat4>> = vec![None; t.names.len()];
    fn resolve(j: usize, t: &Template, local: &[(V3, [f64; 4], V3)], world: &mut Vec<Option<Mat4>>, depth: usize) -> Mat4 {
        if let Some(m) = world[j] {
            return m;
        }
        let (tr, q, s) = local[j];
        let above = match t.parent[j] {
            Some(p) if depth < 256 => resolve(p, t, local, world, depth + 1),
            _ => t.base[j],
        };
        let m = above.mul(&math::compose(tr, q, s));
        world[j] = Some(m);
        m
    }
    let mut world: Vec<Mat4> = (0..t.names.len()).map(|j| resolve(j, t, &local, &mut world, 0)).collect();
    if let Pose::Standing { arms_down } = pose {
        for (side, sign) in [("l", 1.0), ("r", -1.0)] {
            if let Some(j) = find(&format!("upperarm_{side}")) {
                // the figure faces +Z: turning about it brings the left arm (+X) down to -Y
                let e = Mat4::rotation([0.0, 0.0, 1.0], -sign * arms_down.to_radians()).about(world[j].origin());
                for i in subtree(t, j) {
                    world[i] = e.mul(&world[i]);
                }
            }
        }
    }
    Ok(world)
}

/// Each joint's own transform (translation, rotation, scale; from its parent) in `pose`: the
/// body's proportions, the pose's turns and the hands' grip. (Standing's lowered arms are
/// turned after, in the world.)
fn locals(t: &Template, b: &Build, pose: &Pose) -> Result<Vec<(V3, [f64; 4], V3)>, String> {
    let find = |name: &str| t.names.iter().position(|n| n == name);
    let parent_world = |j: usize| t.parent[j].map_or(t.base[j], |p| t.rest[p]);
    let mut local = t.local.clone();
    for side in ["l", "r"] {
        // spans: the joint moved sideways in the world, as a change of its own position
        for (bone, k) in [("upperarm", b.shoulders), ("thigh", b.hips)] {
            if let Some(j) = find(&format!("{bone}_{side}")) {
                let o = t.rest[j].origin();
                let inv = parent_world(j).inverse();
                let d = sub(inv.point([o[0] * k, o[1], o[2]]), inv.point(o));
                local[j].0 = add(local[j].0, d);
            }
        }
        if let Some(j) = find(&format!("hand_{side}")) {
            local[j].2 = scale(local[j].2, b.hands);
        }
    }
    if let Some(j) = find("Head") {
        local[j].2 = scale(local[j].2, b.head);
    }
    let from = match pose {
        Pose::Animation { name, moment } => Some((name.as_str(), *moment)),
        Pose::Custom { from: Some((name, moment)), .. } => Some((name.as_str(), *moment)),
        _ => None,
    };
    // the library's mannequin's pelvis moves, in proportion to this body
    let move_pelvis = |local: &mut [(V3, [f64; 4], V3)], pelvis: V3| -> Result<(), String> {
        let lib = poses::library()?;
        if let Some(j) = t.names.iter().position(|n| n == "pelvis") {
            let k = norm(t.local[j].0) / norm(lib.rest_pelvis).max(1e-9);
            local[j].0 = scale(pelvis, k);
        }
        Ok(())
    };
    if let Some((name, moment)) = from {
        let lib = poses::library()?;
        let clip = lib.clip(name).ok_or_else(|| format!("no pose '{name}'"))?;
        let (turns, pelvis) = clip.at(moment);
        for (j, n) in t.names.iter().enumerate() {
            if let Some(k) = lib.joints.iter().position(|x| x == n) {
                local[j].1 = turns[k];
            }
        }
        move_pelvis(&mut local, *pelvis)?;
    }
    if let Pose::Custom { turns, pelvis, .. } = pose {
        // a joint this body hasn't (a finger, or a name from elsewhere) is passed over
        for (n, q) in turns {
            if let Some(j) = t.names.iter().position(|x| x == n) {
                local[j].1 = *q;
            }
        }
        if let Some(p) = pelvis {
            move_pelvis(&mut local, *p)?;
        }
    }
    // each hand in one of two poses, whatever the pose had its fingers doing: a fist when it holds
    // something (or punches), straight and a little relaxed when empty (see [`hands`])
    for (side, fist) in [("l", fists(b)[0]), ("r", fists(b)[1])] {
        grip(t, &mut local, side, fist);
    }
    Ok(local)
}

/// What the editor needs to pose a body itself, live, while a custom pose is made: the skeleton,
/// each joint's own transform in the pose and in the pose it starts from, and the bare body
/// (reshaped, at rest) skinned to it. Metres, Y up, facing +Z, as the template. A modular body is
/// posed as the male body is, so it is the male body that is shown.
pub struct Rig {
    pub names: Vec<String>,
    pub parent: Vec<Option<usize>>,
    /// What a joint without a parent hangs from; each joint's rest transform in the world.
    pub base: Vec<[f64; 16]>,
    pub rest: Vec<[f64; 16]>,
    /// Each joint's translation, rotation (x, y, z, w) and scale, in the pose and in its `from`.
    pub local: Vec<(V3, [f64; 4], V3)>,
    pub from: Vec<(V3, [f64; 4], V3)>,
    /// The pelvis's translation is the library's (a pose's `pelvis`) times this.
    pub pelvis_scale: f64,
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    pub skin: Vec<[(u16, f64); 4]>,
}

pub fn rig(b: &Build) -> Result<Rig, String> {
    let b = if b.body.family() != Family::Base { Build { body: Body::Male, shoulders: 1.0, hips: 1.0, ..b.clone() } } else { b.clone() };
    let shaped_template = template_for(&b)?;
    let t: &Template = &shaped_template;
    let from_pose = match &b.pose {
        Pose::Custom { from, .. } => Pose::Custom { from: from.clone(), turns: vec![], pelvis: None },
        p => p.clone(),
    };
    let lib = poses::library()?;
    let pelvis_scale = t.names.iter().position(|n| n == "pelvis").map_or(1.0, |j| norm(t.local[j].0) / norm(lib.rest_pelvis).max(1e-9));
    Ok(Rig {
        names: t.names.clone(),
        parent: t.parent.clone(),
        base: t.base.iter().map(|m| m.0).collect(),
        rest: t.rest.iter().map(|m| m.0).collect(),
        local: locals(t, &b, &b.pose)?,
        from: locals(t, &b, &from_pose)?,
        pelvis_scale,
        positions: reshape(t, &girths(t, &b)),
        triangles: t.triangles.clone(),
        skin: t.skin.clone(),
    })
}

/// The body's measurements (metres, at the character's size, in the rest T-pose), by the keys the
/// settings use (see [`shape::KEYS`]; and "height", "head" for the head's size, "hands" for the
/// hand's length, "shoulders" for the shoulders' span); and the model's own standing height in
/// its units (what the height is made from). Diameters are the width straight across, side to
/// side, as a tape can't measure but calipers can.
pub fn measure(b: &Build) -> Result<(Vec<(&'static str, f64)>, f64), String> {
    let shaped_template = template_for(b)?;
    let t: &Template = &shaped_template;
    let girth = girths(t, b);
    let shaped = reshape(t, &girth);
    let standing = skin(t, &shaped, &pose(t, b, &Pose::Standing { arms_down: 75.0 })?);
    let (lo, hi) = span_y(&standing);
    let natural = hi - lo;
    let k = b.height / natural;
    let world = pose(t, b, &Pose::Custom { from: None, turns: vec![], pelvis: None })?;
    let rest = skin(t, &shaped, &world);
    let j = |n: &str| t.names.iter().position(|x| x == n);
    let at = |n: &str| j(n).map(|i| world[i].origin());
    let dist = |a: &str, c: &str| -> f64 { match (at(a), at(c)) { (Some(p), Some(q)) => norm(sub(p, q)) * k, _ => 0.0 } };
    let dom: Vec<usize> = t.skin.iter().map(shape::dominant).collect();
    // what hangs mostly on these joints, within a band of heights
    let on = |names: &[&str], y0: f64, y1: f64| -> Vec<V3> {
        let js: Vec<usize> = names.iter().filter_map(|n| j(n)).collect();
        rest.iter().zip(&dom).filter(|(p, d)| js.contains(d) && p[1] >= y0.min(y1) && p[1] <= y0.max(y1)).map(|(p, _)| *p).collect()
    };
    let extent = |pts: &[V3], axis: usize| -> f64 {
        if pts.is_empty() { return 0.0; }
        let (a, c) = pts.iter().fold((f64::MAX, f64::MIN), |(a, c), p| (a.min(p[axis]), c.max(p[axis])));
        (c - a) * k
    };
    let y = |n: &str| at(n).map_or(0.0, |p| p[1]);
    let band = 0.02;
    let mut out: Vec<(&'static str, f64)> = vec![("height", b.height)];
    // the head: its box, and the face's points moved as the body moves them
    let head = on(&["Head"], f64::MIN, f64::MAX);
    let (hl, hw) = (extent(&head, 2), extent(&head, 0));
    out.extend([("head", (hl + hw) / 2.0), ("head_length", hl), ("head_width", hw)]);
    if let (Some(f), Some(hj)) = (template(b.body).ok().and_then(shape::Face::of), j("Head")) {
        let skin_head = [(hj as u16, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        let moved = |p: V3| t.field.as_ref().map_or(p, |fd| add(p, fd.displace(p, &skin_head)));
        // (the head's own scale and width, as posing and girth give them)
        let across = b.head * b.shape.head_width * k;
        let (e0, e1) = (moved(f.eyes[0]), moved(f.eyes[1]));
        let (c0, c1) = (moved(f.cheeks[0]), moved(f.cheeks[1]));
        out.push(("eye_distance", (e0[0] - e1[0]).abs() * across));
        out.push(("eye_height", ((e0[1] + e1[1]) / 2.0 - f.chin) * b.head * k));
        out.push(("cheekbones", (c0[0] - c1[0]).abs() * across));
        // the jaw, from the head as it is now
        if !head.is_empty() {
            let (y0, y1) = head.iter().fold((f64::MAX, f64::MIN), |(a, c), p| (a.min(p[1]), c.max(p[1])));
            let (z0, z1) = head.iter().fold((f64::MAX, f64::MIN), |(a, c), p| (a.min(p[2]), c.max(p[2])));
            let zc = (z0 + z1) / 2.0;
            let jaw: Vec<V3> = head.iter().filter(|p| p[1] < y0 + 0.2 * (y1 - y0) && p[2] > zc).copied().collect();
            out.push(("jaw_width", extent(&jaw, 0)));
            out.push(("jaw_depth", jaw.iter().map(|p| p[2]).fold(zc, f64::max).max(zc) * k - zc * k));
        }
    }
    out.push(("upper_arm", dist("upperarm_l", "lowerarm_l")));
    out.push(("lower_arm", dist("lowerarm_l", "hand_l")));
    out.push(("hands", dist("hand_l", "middle_04_leaf_l")));
    out.push(("hand_width", dist("index_01_l", "pinky_01_l") * 1.45 * t.hand_width));
    out.push(("torso", dist("spine_01", "neck_01")));
    out.push(("shoulders", dist("upperarm_l", "upperarm_r")));
    let neck_mid = (y("neck_01") + y("Head")) / 2.0;
    out.push(("neck", extent(&on(&["neck_01"], neck_mid - band, neck_mid + band), 0)));
    let chest_y = y("spine_03");
    out.push(("chest", extent(&on(&["spine_03"], chest_y - band, chest_y + band), 0)));
    let waist_y = (y("spine_01") + y("spine_02")) / 2.0;
    out.push(("waist", extent(&on(&["spine_01", "spine_02"], waist_y - band, waist_y + band), 0)));
    let leg = (y("thigh_l") - y("calf_l")).abs();
    out.push(("hip", extent(&on(&["pelvis", "thigh_l", "thigh_r"], y("thigh_l") - 0.2 * leg, y("pelvis")), 0)));
    let thigh_y = y("thigh_l") - leg / 3.0;
    out.push(("thigh", extent(&on(&["thigh_l"], thigh_y - band, thigh_y + band), 0)));
    let shin = (y("calf_l") - y("foot_l")).abs();
    let calf_y = y("calf_l") - shin / 4.0;
    out.push(("calf", extent(&on(&["calf_l"], calf_y - band, calf_y + band), 0)));
    out.push(("upper_leg", dist("thigh_l", "calf_l")));
    out.push(("lower_leg", dist("calf_l", "foot_l")));
    let foot = on(&["foot_l", "ball_l", "ball_leaf_l"], f64::MIN, f64::MAX);
    out.push(("foot_length", extent(&foot, 2)));
    out.push(("foot_width", extent(&foot, 0)));
    Ok((out, natural))
}

/// A tailor's measurements of the body (metres, life size; see [`tape`]): round the head, neck,
/// chest, waist, hips, thigh, calf and upper arm, and its height, inseam, arm length and shoulder
/// width. (The body's own head: a scanned head is measured by itself.)
pub fn tape(b: &Build) -> Result<Vec<tape::Entry>, String> {
    let shaped_template = template_for(b)?;
    let t: &Template = &shaped_template;
    let girth = girths(t, b);
    let shaped = reshape(t, &girth);
    let standing = skin(t, &shaped, &pose(t, b, &Pose::Standing { arms_down: 75.0 })?);
    let (lo, hi) = span_y(&standing);
    let k = b.height / (hi - lo);
    let world = pose(t, b, &Pose::Custom { from: None, turns: vec![], pelvis: None })?;
    let rest = skin(t, &shaped, &world);
    let head_j = t.names.iter().position(|n| n == "Head");
    let head: Vec<V3> = rest.iter().zip(&t.skin).filter(|(_, sk)| Some(shape::dominant(sk)) == head_j).map(|(p, _)| *p).collect();
    let at = |n: &str| t.names.iter().position(|x| x == n).map(|j| world[j]);
    Ok(tape::measure(&rest, &t.triangles, &at, &head, k, b.height))
}

/// What [`fit`] can set, and how far: the least and most of each setting (as on the makers'
/// sliders). Keys are the tape's ([`tape`]).
pub struct FitLimits {
    /// (setting, least, most): "head", "shoulders" (the build's shares), or a [`Shape`] key.
    pub ranges: Vec<(&'static str, f64, f64)>,
}

/// How a fit came out for one measurement: its key, what was wanted, what the body measures
/// now (metres), and whether that is close enough (within half a percent).
#[derive(Clone, Debug)]
pub struct Fitted {
    pub key: String,
    pub want: f64,
    pub got: f64,
    pub reached: bool,
    /// Why not, when it isn't: a setting at the end of its range, or no setting for it.
    pub why: Option<String>,
}

/// The settings each tape measurement is reached by.
fn fit_settings(key: &str) -> &'static [&'static str] {
    match key {
        "head" => &["head"],
        "neck" => &["neck"],
        "chest" => &["chest"],
        "waist" => &["waist"],
        "hip" => &["hip"],
        "thigh" => &["thigh"],
        "calf" => &["calf"],
        "inseam" => &["upper_leg", "lower_leg"],
        "arm" => &["upper_arm", "lower_arm"],
        "shoulders" => &["shoulders"],
        _ => &[],
    }
}

fn fit_get(b: &Build, k: &str) -> f64 {
    match k {
        "head" => b.head,
        "shoulders" => b.shoulders,
        _ => b.shape.get(k).unwrap_or(1.0),
    }
}

fn fit_set(b: &mut Build, k: &str, v: f64) {
    match k {
        "head" => b.head = v,
        "shoulders" => b.shoulders = v,
        _ => {
            b.shape.set(k, v);
        }
    }
}

/// The body `b` with its settings changed to give a person's measurements (`want`: tape keys and
/// metres; the height, if given, is taken as it is): each setting scaled by how far its
/// measurement is off, measured again, over a few rounds (the settings pull on each other's
/// measurements a little). Settings stay within `limits`; what couldn't be reached is said.
pub fn fit(b: &Build, want: &[(String, f64)], limits: &FitLimits) -> Result<(Build, Vec<Fitted>), String> {
    let mut b = b.clone();
    if let Some((_, h)) = want.iter().find(|(k, _)| k == "height") {
        b.height = *h;
    }
    let range = |k: &str| limits.ranges.iter().find(|r| r.0 == k).map_or((0.5, 2.0), |r| (r.1, r.2));
    let get = |m: &[tape::Entry], k: &str| m.iter().find(|e| e.0 == k).map(|e| e.2);
    let mut m = tape(&b)?;
    for _ in 0..12 {
        let mut moved = false;
        for (key, w) in want {
            if key == "height" || *w <= 0.0 {
                continue;
            }
            let Some(now) = get(&m, key) else { continue };
            if now <= 0.0 || (now - w).abs() / w < 0.002 {
                continue;
            }
            for s in fit_settings(key) {
                let (lo, hi) = range(s);
                let was = fit_get(&b, s);
                let v = (was * w / now).clamp(lo, hi);
                if (v - was).abs() > 1e-9 {
                    fit_set(&mut b, s, v);
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
        m = tape(&b)?;
    }
    let report = want.iter().map(|(key, w)| {
        let got = get(&m, key).unwrap_or(0.0);
        let reached = *w > 0.0 && (got - w).abs() / w < 0.005;
        let why = if reached {
            None
        } else if key != "height" && fit_settings(key).is_empty() {
            Some("no setting changes it".to_string())
        } else {
            let ends: Vec<&str> = fit_settings(key).iter().copied().filter(|s| {
                let (lo, hi) = range(s);
                let v = fit_get(&b, s);
                (v - lo).abs() < 1e-9 || (v - hi).abs() < 1e-9
            }).collect();
            Some(if ends.is_empty() { "the other measurements pull it away".to_string() } else { format!("{} at the end of its range", ends.join(" and ")) })
        };
        Fitted { key: key.clone(), want: *w, got, reached, why }
    }).collect();
    Ok((b, report))
}

/// A standing pose written as a custom one: the rest pose with each upper arm turned down by
/// `arms_down`, as [`Pose::Standing`] turns it (in the world, after the rest of the pose). Any other
/// pose is given back as it is. The pose editor starts from this, so it opens on the pose the
/// figure is in (an A-pose, say) rather than an animation's.
pub fn standing_as_custom(b: &Build) -> Result<Pose, String> {
    let Pose::Standing { arms_down } = b.pose else {
        return Ok(b.pose.clone());
    };
    let b = if b.body.family() != Family::Base { Build { body: Body::Male, shoulders: 1.0, hips: 1.0, ..b.clone() } } else { b.clone() };
    let shaped_template = template_for(&b)?;
    let t: &Template = &shaped_template;
    let rest = Pose::Custom { from: None, turns: vec![], pelvis: None };
    let local = locals(t, &b, &rest)?;
    let world = pose_of(t, &b, &rest)?;
    let mut turns = Vec::new();
    for (side, sign) in [("l", 1.0), ("r", -1.0)] {
        let name = format!("upperarm_{side}");
        let Some(j) = t.names.iter().position(|n| *n == name) else { continue };
        // the world's turn about +Z, seen from the joint's parent: the same angle about that axis
        let above = t.parent[j].map_or(t.base[j], |p| world[p]).inverse();
        let axis = unit(sub(above.point([0.0, 0.0, 1.0]), above.point([0.0, 0.0, 0.0])));
        let half = -sign * arms_down.to_radians() / 2.0;
        let turn = [axis[0] * half.sin(), axis[1] * half.sin(), axis[2] * half.sin(), half.cos()];
        turns.push((name, quat_mul(turn, local[j].1)));
    }
    Ok(Pose::Custom { from: None, turns, pelvis: None })
}

/// Joint `j` and every joint below it.
fn subtree(t: &Template, j: usize) -> Vec<usize> {
    let mut out = vec![j];
    let mut k = 0;
    while k < out.len() {
        out.extend(t.children[out[k]].iter().copied());
        k += 1;
    }
    out
}

/// A hand's frame in `world` (posed joints): the wrist, the way the fingers point, the way the
/// knuckles run from the little finger to the index finger, the way the palm faces, and the
/// hand's length (wrist to knuckles).
pub(crate) struct Hand {
    pub wrist: V3,
    pub fingers: V3,
    pub across: V3,
    pub palm: V3,
    pub length: f64,
}

pub(crate) fn hand(t: &Template, world: &[Mat4], side: &str) -> Option<Hand> {
    let find = |n: &str| t.names.iter().position(|x| *x == format!("{n}_{side}"));
    let (h, m, i, p) = (find("hand")?, find("middle_01")?, find("index_01")?, find("pinky_01")?);
    let frame = |w: &[Mat4]| {
        let wrist = w[h].origin();
        let f = sub(w[m].origin(), wrist);
        let fingers = unit(f);
        let a = sub(w[i].origin(), w[p].origin());
        let across = unit(sub(a, scale(fingers, dot(a, fingers))));
        let c = cross(fingers, across);
        (wrist, fingers, across, c, norm(f))
    };
    // which way the palm faces, from the rest pose: down (the models are made in a T-pose)
    let (_, _, _, c_rest, _) = frame(&t.rest);
    let s = if c_rest[1] < 0.0 { 1.0 } else { -1.0 };
    let (wrist, fingers, across, c, length) = frame(world);
    Some(Hand { wrist, fingers, across, palm: scale(c, s), length })
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Which hands are fists (left, right): those holding something, both in a punch.
fn fists(b: &Build) -> [bool; 2] {
    let punch = custom::clip_of(&b.pose).is_some_and(|name| hands::FIST_POSES.contains(&name));
    [Slot::HandLeft, Slot::HandRight].map(|slot| punch || b.wear.iter().any(|(s, _)| *s == slot))
}

/// The fingers of hand `side` curled into a tight fist (`fist`), or straight and a little
/// relaxed: each finger joint back at rest (the models are made with the hand flat) and bent a
/// set angle about its own knuckle axis, the way it folds toward the palm at rest; the thumb
/// less. Done to the joints' own turns, so it is the same in any pose (and the fingers keep
/// their roll).
fn grip(t: &Template, local: &mut [(V3, [f64; 4], V3)], side: &str, fist: bool) {
    let Some(h) = hand(t, &t.rest, side) else { return };
    let find = |n: String| t.names.iter().position(|x| *x == n);
    let mut bend = |chain: &[(String, f64)]| {
        for w in chain.windows(2) {
            let (Some(j), Some(next)) = (find(w[0].0.clone()), find(w[1].0.clone())) else { return };
            let d = unit(sub(t.rest[next].origin(), t.rest[j].origin()));
            let axis = unit(cross(d, h.palm));
            // the axis in the joint's own frame (a mirrored joint turns the other way)
            let m = t.rest[j];
            let inv = m.inverse();
            let a = unit(sub(inv.point(axis), inv.point([0.0; 3])));
            let mirrored = dot(cross(m.axis(0), m.axis(1)), m.axis(2)) < 0.0;
            let half = 0.5 * w[0].1.to_radians() * if mirrored { -1.0 } else { 1.0 };
            let r = [a[0] * half.sin(), a[1] * half.sin(), a[2] * half.sin(), half.cos()];
            local[j].1 = quat_mul(t.local[j].1, r);
        }
    };
    for finger in ["index", "middle", "ring", "pinky"] {
        let bends = if fist { [(1, 85.0), (2, 100.0), (3, 70.0)] } else { [(1, 8.0), (2, 10.0), (3, 6.0)] };
        let joints: Vec<(String, f64)> = bends.iter().map(|&(k, a)| (format!("{finger}_0{k}_{side}"), a))
            .chain(std::iter::once((format!("{finger}_04_leaf_{side}"), 0.0))).collect();
        bend(&joints);
    }
    let thumb_bends: &[(i32, f64)] = if fist { &[(1, -30.0), (2, -50.0), (3, -45.0)] } else { &[(2, -5.0), (3, -5.0)] };
    let thumb: Vec<(String, f64)> = thumb_bends.iter().map(|&(k, a)| (format!("thumb_0{k}_{side}"), a))
        .chain(std::iter::once((format!("thumb_04_leaf_{side}"), 0.0))).collect();
    bend(&thumb);
}

/// The product of two unit quaternions (x, y, z, w): `b` turned first, then `a`.
fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let (av, bv) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let c = cross(av, bv);
    [
        a[3] * bv[0] + b[3] * av[0] + c[0],
        a[3] * bv[1] + b[3] * av[1] + c[1],
        a[3] * bv[2] + b[3] * av[2] + c[2],
        a[3] * b[3] - dot(av, bv),
    ]
}

/// The vertices `shaped` (rest pose, reshaped) moved with the joints from rest to `posed`.
fn skin(t: &Template, shaped: &[V3], posed: &[Mat4]) -> Vec<V3> {
    skin_points(t, shaped, &t.skin, posed)
}

/// Any points skinned to the body's bones moved with them from rest to `posed`.
fn skin_points(t: &Template, points: &[V3], skin: &[[(u16, f64); 4]], posed: &[Mat4]) -> Vec<V3> {
    let moves: Vec<Mat4> = posed.iter().zip(&t.rest).map(|(p, r)| p.mul(&r.inverse())).collect();
    points.iter().zip(skin).map(|(&p, sk)| {
        let total: f64 = sk.iter().filter(|&&(_, w)| w > 0.0).map(|&(_, w)| w).sum();
        if total <= 0.0 {
            return p;
        }
        sk.iter().filter(|&&(_, w)| w > 0.0).fold([0.0; 3], |acc, &(j, w)| add(acc, scale(moves[j as usize].point(p), w / total)))
    }).collect()
}

fn tri_normal(v: &[V3], t: [u32; 3]) -> V3 {
    tri_normal_points(v[t[0] as usize], v[t[1] as usize], v[t[2] as usize])
}

pub(crate) fn tri_normal_points(a: V3, b: V3, c: V3) -> V3 {
    let (u, w) = (sub(b, a), sub(c, a));
    [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
}

/// The triangles posing turned inside out: their normal points against where their bones,
/// blended as their corners' skin weights blend them, carried it. Linear blend skinning folds
/// the surface so in the crease of a joint bent far (groin, knee, knuckles).
fn folded(t: &Template, shaped: &[V3], posed: &[Mat4], skinned: &[V3]) -> Vec<usize> {
    let moves: Vec<Mat4> = posed.iter().zip(&t.rest).map(|(p, r)| p.mul(&r.inverse())).collect();
    t.triangles.iter().enumerate().filter_map(|(i, &tri)| {
        let n = tri_normal(shaped, tri);
        let mut carried = [0.0; 3];
        for &k in &tri {
            for &(j, w) in t.skin[k as usize].iter().filter(|&&(_, w)| w > 0.0) {
                let m = moves[j as usize];
                carried = add(carried, scale(sub(m.point(n), m.point([0.0; 3])), w));
            }
        }
        (dot(carried, tri_normal(skinned, tri)) < 0.0).then_some(i)
    }).collect()
}

/// Rounds of smoothing that open the folds.
const UNFOLD_ROUNDS: usize = 30;

/// The folds opened: the vertices of folded triangles and their neighbours moved halfway to the
/// middle of the vertices around them, round after round while any is folded (copies along
/// texture seams together, so no crack opens). Folds are weak, crumpled plastic in a print, and
/// a finger folded into itself is what an exact merge, rounded back to floats, cannot always
/// settle. The knuckles open in a round or two; a crease pinched as deep as the groin of a wide
/// squat only partly, which the merge copes with.
fn unfold(t: &Template, shaped: &[V3], posed: &[Mat4], mut v: Vec<V3>) -> Vec<V3> {
    for _ in 0..UNFOLD_ROUNDS {
        let bad = folded(t, shaped, posed, &v);
        if bad.is_empty() {
            break;
        }
        let mut moving: Vec<u32> = Vec::new();
        for &i in &bad {
            for &k in &t.triangles[i] {
                let a = t.same[k as usize];
                moving.push(a);
                moving.extend(t.neighbours[a as usize].iter().copied());
            }
        }
        moving.sort_unstable();
        moving.dedup();
        let moved: Vec<(u32, V3)> = moving.iter().filter(|&&a| !t.neighbours[a as usize].is_empty()).map(|&a| {
            let n = &t.neighbours[a as usize];
            let mid = scale(n.iter().fold([0.0; 3], |s, &b| add(s, v[b as usize])), 1.0 / n.len() as f64);
            (a, scale(add(v[a as usize], mid), 0.5))
        }).collect();
        for (a, p) in moved {
            v[a as usize] = p;
        }
        for (i, &a) in t.same.iter().enumerate() {
            if a as usize != i {
                v[i] = v[a as usize];
            }
        }
    }
    v
}

fn span_y(v: &[V3]) -> (f64, f64) {
    v.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])))
}

/// The figure `b` describes.
pub fn figure(b: &Build) -> Result<Figure, String> {
    if !(b.height > 0.0 && b.weight > 0.0) {
        return Err("height and weight must be more than 0".into());
    }
    let shaped_template = template_for(&b)?;
    let t: &Template = &shaped_template;
    let girth = girths(t, b);
    let shaped = reshape(t, &girth);
    // the scale: standing, the figure is the character's height
    let standing = skin(t, &shaped, &pose(t, b, &Pose::Standing { arms_down: 75.0 })?);
    let (lo, hi) = span_y(&standing);
    let k = b.height / (hi - lo);
    let posed = pose(t, b, &b.pose)?;
    let mut positions = unfold(t, &shaped, &posed, skin(t, &shaped, &posed));
    let mut triangles = t.triangles.clone();
    let mut parts = dress::dress(t, b, &girth, &shaped, &posed, k, &mut positions, &mut triangles)?;
    // the body's own hands taken off at the wrist and made instead, a fist or open (see
    // [`hands`]); gauntlets over them. (Whatever was taken off or put on before, boots for the
    // feet, another head, adds its vertices after the body's own.)
    if positions.len() >= t.skin.len() {
        let fists = fists(b);
        if b.wear.iter().any(|(s, _)| *s == Slot::Gloves) {
            let (v, tris) = hands::gauntlets(t, &positions, &posed, fists, b.thickness.max(0.003));
            parts.push(Part { slot: Slot::Gloves, name: "Gauntlets".into(), positions: v, triangles: tris, fitted: false });
        }
        dress::uncover(t, &mut positions, &mut triangles, &["hand", "finger"]);
        for (v, tris) in hands::solid(t, &posed, fists) {
            let at = positions.len() as u32;
            positions.extend(v);
            triangles.extend(tris.into_iter().map(|tr| tr.map(|i| i + at)));
        }
    }
    // on the ground (the body's or its shoes' lowest point), centred between the feet when they
    // are on it, otherwise on the middle
    let lo = parts.iter().filter(|p| p.slot == Slot::Feet).fold(span_y(&positions).0, |lo, p| lo.min(span_y(&p.positions).0));
    let feet: Vec<V3> = ["foot_l", "foot_r"].iter().filter_map(|n| t.names.iter().position(|x| x == n)).map(|j| posed[j].origin()).collect();
    let centre = if feet.len() == 2 && feet.iter().all(|f| (f[1] - lo) * k < 0.15 * b.height) {
        scale(add(feet[0], feet[1]), 0.5)
    } else {
        let (x0, x1, z0, z1) = positions.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0]), a.2.min(p[2]), a.3.max(p[2])));
        [(x0 + x1) / 2.0, 0.0, (z0 + z1) / 2.0]
    };
    // rounded: the body as one surface (the copies of a vertex along texture seams as the first),
    // and what it wears, subdivided (carried things keep their crisp shapes)
    if b.smoothing > 0 {
        // (a modular body is its pieces, welded already)
        let modular = t.body.family() != Family::Base;
        let welded: Vec<[u32; 3]> = triangles.iter().map(|tr| tr.map(|i| if modular { i } else { t.same.get(i as usize).copied().unwrap_or(i) })).collect();
        let (mut v, mut tr) = (positions.clone(), welded);
        for _ in 0..b.smoothing {
            (v, tr) = wear::loop_subdivide(&v, &tr);
        }
        (positions, triangles) = (v, tr);
        // not belts and packs: subdividing rounds a strap's or a box's edges in to a thread
        for part in parts.iter_mut().filter(|p| p.slot.layer() < 7 && !p.fitted && !matches!(p.slot, Slot::Belt | Slot::Back)) {
            (part.positions, part.triangles) = wear::loop_subdivide(&part.positions, &part.triangles);
        }

    }
    let place = |p: &mut V3| *p = [(p[0] - centre[0]) * k, (p[1] - lo) * k, (p[2] - centre[2]) * k];
    positions.iter_mut().for_each(place);
    for part in &mut parts {
        part.positions.iter_mut().for_each(place);
    }
    Ok(Figure { positions, triangles, parts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_body_reads_with_its_skeleton() {
        for body in Body::ALL {
            let t = template(body).unwrap();
            // (the modular characters' rig has no twist bones; the joints the poses move are named alike)
            assert!(t.names.len() >= 60, "{body:?}: {} joints", t.names.len());
            for n in ["pelvis", "spine_03", "Head", "hand_l", "hand_r", "foot_l", "foot_r"] {
                assert!(t.names.iter().any(|x| x == n), "{body:?} has no {n}");
            }
            let least = if body.family() == Family::Base { 10_000 } else { 2_000 };
            assert!(t.triangles.len() > least, "{body:?}: {} triangles", t.triangles.len());
            let h = t.positions.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
            assert!((1.7..1.9).contains(&h), "{body:?} is {h} m tall at rest");
        }
    }

    #[test]
    fn a_figure_is_as_tall_as_asked_with_its_feet_on_the_ground() {
        for body in Body::ALL {
            let f = figure(&Build { body, height: 1.6, ..Build::default() }).unwrap();
            let (lo, hi) = whole(&f);
            // (a modular character's height is its own with its hair, as its pieces make it)
            let off = if body.family() == Family::Base { 1e-9 } else { 0.03 };
            assert!(lo.abs() < 1e-9 && (hi - 1.6).abs() < off, "{body:?}: {lo}..{hi}");
        }
    }

    /// The height span of the body and everything it is made of or wears.
    fn whole(f: &Figure) -> (f64, f64) {
        f.parts.iter().fold(span_y(&f.positions), |(lo, hi), p| { let (a, b) = span_y(&p.positions); (lo.min(a), hi.max(b)) })
    }

    fn width(f: &Figure) -> f64 {
        let (lo, hi) = f.positions.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        hi - lo
    }

    /// Mean distance of the waist (a band around the middle) from the body's axis.
    fn waist(f: &Figure) -> f64 {
        let band: Vec<&V3> = f.positions.iter().filter(|p| (0.60..0.62).contains(&(p[1] / 1.75)) && p[0].abs() < 0.2).collect();
        band.iter().map(|p| (p[0] * p[0] + p[2] * p[2]).sqrt()).sum::<f64>() / band.len() as f64
    }

    #[test]
    fn weight_and_arms_change_the_figure_as_expected() {
        let t_pose = Pose::Standing { arms_down: 0.0 };
        let lean = figure(&Build { weight: 60.0, pose: t_pose.clone(), ..Build::default() }).unwrap();
        let heavy = figure(&Build { weight: 110.0, pose: t_pose.clone(), ..Build::default() }).unwrap();
        assert!(waist(&heavy) > waist(&lean) * 1.2, "{} vs {}", waist(&heavy), waist(&lean));
        // arms down: from fingertip to fingertip about as wide as the height in a T-pose, less
        // than half that with the arms at the sides (hands a little out from the hips)
        let t = figure(&Build { pose: t_pose, ..Build::default() }).unwrap();
        let down = figure(&Build::default()).unwrap();
        assert!(width(&t) > 1.5 && width(&down) < 0.45 * width(&t), "{} {}", width(&t), width(&down));
    }

    #[test]
    fn every_animation_poses_every_body_on_the_ground() {
        for body in Body::ALL {
            for (name, _) in animations().unwrap() {
                for moment in [0.0, 0.5, 1.0] {
                    let f = figure(&Build { body, pose: Pose::Animation { name: name.clone(), moment }, ..Build::default() }).unwrap();
                    assert!(f.positions.iter().all(|p| p.iter().all(|c| c.is_finite())), "{body:?} {name}");
                    let (lo, hi) = whole(&f);
                    assert!(lo.abs() < 1e-9 && hi < 2.6, "{body:?} {name} {moment}: {lo}..{hi}");
                }
            }
        }
    }

    #[test]
    fn a_crouch_is_lower_than_standing_but_the_same_size() {
        let crouch = figure(&Build { pose: Pose::Animation { name: "Crouch_Idle_Loop".into(), moment: 0.5 }, ..Build::default() }).unwrap();
        let (_, hi) = span_y(&crouch.positions);
        assert!(hi < 1.75 * 0.8, "{hi}");
        // the same body: the head is as big as standing
        let idle = figure(&Build { pose: Pose::Animation { name: "Idle_Loop".into(), moment: 0.0 }, ..Build::default() }).unwrap();
        let (_, h) = span_y(&idle.positions);
        assert!((h - 1.75).abs() < 0.08, "standing idle is {h} m");
    }

    fn far(_: &Figure, part: &Part, p: V3) -> f64 {
        part.positions.iter().map(|q| norm(sub(*q, p))).fold(f64::MAX, f64::min)
    }

    /// Every item a body is offered goes on (bodies taken in turn, posed): finite, closed by
    /// construction (no rim left), on the figure. A modular body's pieces are its own parts.
    #[test]
    fn every_item_goes_on() {
        for body in Body::ALL {
            let family = body.family();
            for slot in Slot::ALL {
                let offered = match slot {
                    Slot::Head => family != Family::Base,
                    Slot::Top | Slot::Legs | Slot::Feet => true,
                    Slot::Coat | Slot::Hat | Slot::Hair | Slot::Beard | Slot::Belt | Slot::Gloves => family == Family::Base,
                    _ => true,
                };
                if !offered {
                    continue;
                }
                for (id, _) in wear::items(slot, family) {
                    let b = Build { body, pose: Pose::Animation { name: "Idle_Loop".into(), moment: 0.3 }, wear: vec![(slot, id.clone())], ..Build::default() };
                    let f = figure(&b).unwrap_or_else(|e| panic!("{slot:?} {id} on {body:?}: {e}"));
                    let mine: Vec<&Part> = f.parts.iter().filter(|p| p.slot == slot).collect();
                    for p in mine {
                        assert!(p.positions.iter().all(|q| q.iter().all(|c| c.is_finite())), "{slot:?} {id} on {body:?}");
                        // (a few source meshes have edges three faces share, where an open edge can end:
                        // the solid is made from what the surface encloses, which a pinhole does not upset)
                        // (a belt's straps are left as cut: the maker gives them the least wall)
                        assert!(slot == Slot::Belt || wear::rim(&p.triangles).len() <= 8, "{slot:?} {id} on {body:?} is left open");
                        // within reach of the body: no item flies off
                        let (lo, hi) = span_y(&p.positions);
                        assert!(lo > -0.05 && hi < 2.4, "{slot:?} {id} on {body:?}: {lo}..{hi}");
                    }
                }
            }
        }
    }

    /// What is held stays in the hand, whatever the pose.
    #[test]
    fn held_items_stay_in_the_hand() {
        let t = template(Body::Male).unwrap();
        for pose in ["Sword_Idle", "Pistol_Aim_Neutral", "Jog_Fwd_Loop"] {
            let b = Build { pose: Pose::Animation { name: pose.into(), moment: 0.5 }, wear: vec![(Slot::HandRight, "sword".into()), (Slot::HandLeft, "pistol".into())], ..Build::default() };
            let f = figure(&b).unwrap();
            for part in &f.parts {
                let side = if part.slot == Slot::HandRight { "r" } else { "l" };
                // the middle of the body's hand (its vertices skinned most to the hand bone), posed
                let hand: Vec<V3> = t.skin.iter().zip(&f.positions)
                    .filter(|(sk, _)| t.names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0 as usize] == format!("hand_{side}"))
                    .map(|x| *x.1).collect();
                let mid = scale(hand.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / hand.len() as f64);
                let d = far(&f, part, mid);
                assert!(d < 0.05, "{pose}: {} is {d} m from the hand", part.name);
            }
        }
    }

    #[test]
    fn a_held_item_closes_the_hand() {
        let t = template(Body::Male).unwrap();
        let open = Build::default();
        let gripping = Build { wear: vec![(Slot::HandRight, "sword".into())], ..Build::default() };
        let tip = |b: &Build| {
            let w = pose(t, b, &b.pose).unwrap();
            let h = hand(t, &w, "r").unwrap();
            let j = t.names.iter().position(|n| n == "middle_03_r").unwrap();
            // how far the fingertip is toward the palm
            dot(sub(w[j].origin(), h.wrist), h.palm)
        };
        assert!(tip(&gripping) > tip(&open) + 0.02, "{} vs {}", tip(&gripping), tip(&open));
    }

    #[test]
    fn another_head_takes_the_heads_place() {
        let b = Build { head_swap: HeadSwap::Item("suit".into()), ..Build::default() };
        let own = figure(&Build::default()).unwrap();
        let other = figure(&b).unwrap();
        // as tall (the new head's crown where the old one's was), the body closed again
        let (_, h0) = span_y(&own.positions);
        let (_, h1) = span_y(&other.positions);
        assert!((h0 - h1).abs() < 0.03, "{h0} vs {h1}");
        assert!(other.triangles.len() != own.triangles.len());
    }

    /// None of the body's own hand is left, whatever else is worn (boots take the feet off, and
    /// the body's vertices are added to): only the made hands.
    #[test]
    fn the_bodys_own_hands_are_always_replaced() {
        let t = template(Body::Male).unwrap();
        for wear in [vec![], vec![(Slot::Feet, "g_boots".to_string()), (Slot::HandRight, "sword".to_string())], vec![(Slot::Top, "g_shirt".to_string()), (Slot::Feet, "g_shoes".to_string())]] {
            let b = Build { wear: wear.clone(), smoothing: 0, ..Build::default() };
            let f = figure(&b).unwrap();
            let hand = |i: u32| (i as usize) < t.skin.len() && {
                let j = t.skin[i as usize].iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0 as usize;
                matches!(base_name(&t.names[j]), "hand" | "finger")
            };
            let left = f.triangles.iter().filter(|tr| tr.iter().all(|&i| hand(i))).count();
            assert_eq!(left, 0, "{wear:?}: {left} triangles of the body's own hands left");
        }
    }

    /// A custom pose that copies an animation's frame joint by joint builds the same figure as
    /// that frame, and so does one that only starts from it.
    #[test]
    fn a_custom_copy_of_a_frame_is_that_frame() {
        let lib = poses::library().unwrap();
        for (body, name, moment) in [(Body::Male, "Sword_Idle", 0.5), (Body::Female, "Crouch_Idle_Loop", 0.3)] {
            let (turns, pelvis) = lib.clip(name).unwrap().at(moment);
            let copy = Pose::Custom {
                from: None,
                turns: lib.joints.iter().cloned().zip(turns.iter().copied()).collect(),
                pelvis: Some(*pelvis),
            };
            let started = Pose::Custom { from: Some((name.into(), moment)), turns: vec![], pelvis: None };
            let wear = vec![(Slot::HandRight, "sword".to_string())];
            let frame = figure(&Build { body, pose: Pose::Animation { name: name.into(), moment }, wear: wear.clone(), ..Build::default() }).unwrap();
            for custom in [copy, started] {
                let f = figure(&Build { body, pose: custom, wear: wear.clone(), ..Build::default() }).unwrap();
                assert_eq!(f.positions.len(), frame.positions.len(), "{body:?} {name}");
                let far = f.positions.iter().zip(&frame.positions).map(|(a, b)| norm(sub(*a, *b))).fold(0.0, f64::max);
                assert!(far < 1e-9, "{body:?} {name}: {far} m off");
            }
        }
    }

    /// A made-up head scan (mm, Y up, facing +Z): an egg 150 wide, 200 deep and 240 tall on a
    /// neck 110 across.
    fn egg_scan() -> (Vec<V3>, Vec<[u32; 3]>) {
        let (rings, around) = (40usize, 48usize);
        let mut v = Vec::new();
        let mut t = Vec::new();
        let radius = |y: f64| -> (f64, f64) {
            // the egg from 0 to 240, a neck below it to -80
            if y >= 0.0 { let u = (y - 120.0) / 120.0; let k = (1.0 - u * u).max(0.0).sqrt(); (75.0 * k.max(0.73 * (y < 60.0) as u8 as f64), 100.0 * k.max(0.55 * (y < 60.0) as u8 as f64)) } else { (55.0, 55.0) }
        };
        for i in 0..=rings {
            let y = 240.0 - 320.0 * i as f64 / rings as f64;
            let (a, c) = if i == 0 { (0.0, 0.0) } else { radius(y) };
            for j in 0..around {
                let th = std::f64::consts::TAU * j as f64 / around as f64;
                v.push([a * th.cos(), y, c * th.sin()]);
            }
        }
        for i in 0..rings {
            for j in 0..around {
                let (a, b) = ((i * around + j) as u32, (i * around + (j + 1) % around) as u32);
                let (c, d) = (a + around as u32, b + around as u32);
                t.push([a, c, b]);
                t.push([b, c, d]);
            }
        }
        (v, t)
    }

    /// A head scan at its real size keeps it, whatever the body's height; fitted, it is as wide as
    /// the body's own head.
    #[test]
    fn a_scanned_head_keeps_its_real_size() {
        let (positions, triangles) = egg_scan();
        for (body, height) in [(Body::Male, 1.85), (Body::Female, 1.6), (Body::Mannequin, 1.75)] {
            for true_size in [Some(0.001), None] {
                let b = Build {
                    body, height,
                    head_swap: HeadSwap::Scan { positions: positions.clone(), triangles: triangles.clone(), size: 1.0, turn: 0.0, tilt: 0.0, lift: 0.0, true_size },
                    ..Build::default()
                };
                let f = figure(&b).unwrap();
                // (the surface: the body's own head is taken off by its triangles)
                let mut used = vec![false; f.positions.len()];
                for t in &f.triangles {
                    for &i in t {
                        used[i as usize] = true;
                    }
                }
                let surface: Vec<V3> = f.positions.iter().zip(&used).filter(|(_, u)| **u).map(|(p, _)| *p).collect();
                let top = span_y(&surface).1;
                // the egg's widest band: 120 mm below its top
                let band: Vec<V3> = surface.iter().filter(|p| (p[1] - (top - 0.12)).abs() < 0.004).copied().collect();
                let ext = |k: usize| band.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - band.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
                let (w, d) = (ext(0), ext(2));
                if true_size.is_some() {
                    assert!((w - 0.15).abs() < 0.0015, "{body:?} at {height} m: {w} m wide, scanned 0.15");
                    assert!((d - 0.2).abs() < 0.002, "{body:?} at {height} m: {d} m deep, scanned 0.2");
                } else {
                    let (own, _) = measure(&Build { body, height, ..Build::default() }).unwrap();
                    let hw = own.iter().find(|m| m.0 == "head_width").unwrap().1;
                    assert!((w - hw).abs() < 0.03 * hw, "{body:?} fitted: {w} m wide, its own head {hw}");
                }
            }
        }
    }

    /// A tailor's measurements of each body are a person's, and scale with it: 1.2 times as tall
    /// at the same build (weight up with the square of the height), each 1.2 times, to 0.5 %.
    #[test]
    fn tape_measures_a_body() {
        for body in [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale] {
            let a = tape(&Build { body, ..Build::default() }).unwrap();
            let b = tape(&Build { body, height: 1.75 * 1.2, weight: 75.0 * 1.44, ..Build::default() }).unwrap();
            for (x, y) in a.iter().zip(&b) {
                assert!(x.2 > 0.0, "{body:?} {} is nothing", x.0);
                let r = y.2 / x.2;
                assert!((r - 1.2).abs() < 0.006, "{body:?} {}: x{r}", x.0);
            }
            let get = |k: &str| a.iter().find(|e| e.0 == k).unwrap().2;
            // within a person's: 1.75 m, 75 kg
            for (k, lo, hi) in [("head", 0.5, 0.64), ("neck", 0.26, 0.45), ("chest", 0.8, 1.2), ("waist", 0.6, 1.0), ("hip", 0.85, 1.2),
                                ("thigh", 0.45, 0.7), ("calf", 0.3, 0.45), ("upper_arm", 0.24, 0.4), ("inseam", 0.7, 0.9), ("arm", 0.45, 0.65)] {
                assert!(get(k) > lo && get(k) < hi, "{body:?} {k}: {} m", get(k));
            }
        }
    }

    /// Fitted to another body's measurements, a body reaches them (to half a percent); a
    /// measurement out of reach is said, with why.
    #[test]
    fn fit_reaches_a_persons_measurements() {
        let limits = FitLimits { ranges: vec![("head", 0.8, 1.5), ("shoulders", 0.8, 1.25), ("neck", 0.75, 1.4), ("chest", 0.75, 1.4), ("waist", 0.7, 1.5),
            ("hip", 0.75, 1.4), ("thigh", 0.7, 1.5), ("calf", 0.7, 1.5), ("upper_leg", 0.8, 1.25), ("lower_leg", 0.8, 1.25), ("upper_arm", 0.8, 1.25), ("lower_arm", 0.8, 1.25)] };
        for body in [Body::Male, Body::Female] {
            // the person: another build of the same body
            let mut sh = Shape::default();
            for (k, v) in [("chest", 1.1), ("waist", 0.9), ("hip", 1.05), ("thigh", 0.95), ("calf", 1.08), ("neck", 1.05), ("upper_leg", 1.06), ("lower_leg", 1.04), ("upper_arm", 0.95), ("lower_arm", 1.03)] {
                sh.set(k, v);
            }
            let person = Build { body, height: 1.68, head: 1.05, shoulders: 1.06, shape: sh, ..Build::default() };
            let want: Vec<(String, f64)> = tape(&person).unwrap().iter().filter(|e| e.0 != "upper_arm").map(|e| (e.0.to_string(), e.2)).collect();
            let (_, report) = fit(&Build { body, ..Build::default() }, &want, &limits).unwrap();
            for r in &report {
                assert!(r.reached, "{body:?} {}: wanted {}, got {} ({:?})", r.key, r.want, r.got, r.why);
            }
            // out of reach: a waist three metres round
            let (_, report) = fit(&Build { body, ..Build::default() }, &[("waist".to_string(), 3.0)], &limits).unwrap();
            assert!(!report[0].reached && report[0].why.as_deref().is_some_and(|w| w.contains("waist")), "{:?}", report[0]);
        }
    }

    /// The body's own proportions (FigureBuilder): a stretched skeleton is still one skeleton
    /// (posing its rest pose from the joints' own offsets gives the moved rest pose exactly).
    #[test]
    fn stretched_bones_keep_one_skeleton() {
        let mut sh = Shape::default();
        for (k, v) in [("upper_arm", 1.2), ("lower_arm", 0.85), ("torso", 1.1), ("upper_leg", 1.15), ("lower_leg", 0.9), ("foot_length", 1.2)] {
            sh.set(k, v);
        }
        for body in [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale] {
            let b = Build { body, shape: sh.clone(), ..Build::default() };
            let tc = template_for(&b).unwrap();
            let t: &Template = &tc;
            // the rest pose from the offsets (no proportions, no grip: the template's own locals)
            let rest = Pose::Custom { from: None, turns: vec![], pelvis: None };
            let plain = Build { body, shape: sh.clone(), ..Build::default() };
            let world = pose_of(t, &plain, &rest).unwrap();
            for (i, n) in t.names.iter().enumerate() {
                if base_name(n) == "finger" {
                    continue;
                }
                let far = norm(sub(world[i].origin(), t.rest[i].origin()));
                assert!(far < 1e-6, "{body:?} {n}: {far} off");
            }
        }
    }

    /// The rest-pose body as `b` shapes it (before posing and scaling), and each vertex's joint.
    fn rest_shaped(b: &Build) -> (Vec<V3>, Vec<String>) {
        let tc = template_for(b).unwrap();
        let t: &Template = &tc;
        let v = reshape(t, &girths(t, b));
        (v, t.skin.iter().map(|sk| base_name(&t.names[shape::dominant(sk)]).to_string()).collect())
    }

    /// Each of the body's own settings moves only its own part of the body.
    #[test]
    fn each_shape_setting_changes_only_its_part() {
        let arms = ["upperarm", "lowerarm", "hand", "finger"];
        let legs = ["thigh", "calf", "foot", "ball", "ball_leaf"];
        let face = ["Head"];
        let cases: Vec<(&str, f64, Vec<&str>)> = vec![
            ("upper_arm", 1.2, [&legs[..], &face, &["neck_01", "pelvis"]].concat()),
            ("lower_arm", 1.2, [&legs[..], &face, &["neck_01", "pelvis", "spine_01"]].concat()),
            ("upper_leg", 1.2, [&arms[..], &face, &["neck_01", "spine_03"]].concat()),
            ("lower_leg", 1.2, [&arms[..], &face, &["neck_01", "spine_03", "spine_02"]].concat()),
            ("torso", 1.15, legs[1..].to_vec()),
            ("foot_length", 1.2, [&arms[..], &face, &["thigh", "pelvis", "spine_01"]].concat()),
            ("neck", 1.2, [&arms[..], &legs[..]].concat()),
            ("chest", 1.2, [&legs[..], &face].concat()),
            ("waist", 1.2, [&face[..], &["lowerarm", "hand", "calf", "foot"]].concat()),
            ("hip", 1.2, [&face[..], &arms, &["calf", "foot"]].concat()),
            ("thigh", 1.2, [&face[..], &arms, &["spine_02", "spine_03"]].concat()),
            ("calf", 1.2, [&face[..], &arms, &["spine_01", "spine_02", "spine_03", "pelvis"]].concat()),
            ("foot_width", 1.2, [&face[..], &arms, &["thigh", "pelvis"]].concat()),
            ("head_length", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("head_width", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("eye_distance", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("eye_height", 1.1, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("cheekbones", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("jaw_width", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
            ("jaw_depth", 1.15, [&arms[..], &legs, &["spine_02", "spine_03"]].concat()),
        ];
        for body in [Body::Male, Body::Female] {
            let (plain, _) = rest_shaped(&Build { body, ..Build::default() });
            for (key, v, far) in &cases {
                let mut sh = Shape::default();
                assert!(sh.set(key, *v), "{key}");
                let (moved, dom) = rest_shaped(&Build { body, shape: sh, ..Build::default() });
                let mut changed = 0;
                for i in 0..plain.len() {
                    let d = norm(sub(moved[i], plain[i]));
                    if d > 1e-3 {
                        changed += 1;
                        assert!(!far.contains(&dom[i].as_str()), "{body:?} {key}: a vertex on {} moved {d}", dom[i]);
                    }
                }
                assert!(changed > 0, "{body:?} {key} changed nothing");
            }
            // the bust: the trunk only
            let (moved, dom) = rest_shaped(&Build { body, shape: Shape { bust: Some(1.5), ..Shape::default() }, ..Build::default() });
            let mut changed = 0;
            for i in 0..plain.len() {
                if norm(sub(moved[i], plain[i])) > 1e-3 {
                    changed += 1;
                    assert!(![&arms[..], &legs, &face].concat().contains(&dom[i].as_str()), "{body:?} bust moved {}", dom[i]);
                }
            }
            assert!(changed > 0, "{body:?} bust changed nothing");
        }
    }

    /// The measurements follow the settings: a length or girth set 20 % up measures about that,
    /// the others stay, and the height holds whatever the legs do.
    #[test]
    fn measurements_follow_the_settings() {
        for body in [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale] {
            let plain = Build { body, ..Build::default() };
            let (base, _) = measure(&plain).unwrap();
            let get = |m: &[(&str, f64)], k: &str| m.iter().find(|x| x.0 == k).map(|x| x.1).unwrap();
            for key in ["upper_arm", "lower_arm", "upper_leg", "lower_leg", "chest", "waist", "thigh", "calf", "neck", "head_width", "head_length", "eye_distance"] {
                let mut sh = Shape::default();
                sh.set(key, 1.2);
                let b = Build { body, shape: sh, ..Build::default() };
                let (m, _) = measure(&b).unwrap();
                // (longer legs at the same height make the rest smaller: legs against the arm)
                let against = if ["upper_leg", "lower_leg"].contains(&key) { get(&m, "upper_arm") / get(&base, "upper_arm") } else { 1.0 };
                let ratio = get(&m, key) / get(&base, key) / against;
                // lengths exactly; girths partly (the widest points hang partly on the next
                // bones), so FigureBuilder corrects a typed value by measuring again
                let girth = ["chest", "waist", "thigh", "calf", "neck", "head_width", "head_length"].contains(&key);
                let ok = if girth { ratio > 1.07 && ratio < 1.25 } else { (ratio - 1.2).abs() < 0.03 };
                assert!(ok, "{body:?} {key}: measured x{ratio}");
                assert!((get(&m, "height") - 1.75).abs() < 1e-9);
                for other in ["upper_arm", "head_width"] {
                    if other != key && !(key == "eye_distance" || key == "head_width" && other == "head_width") {
                        let r = get(&m, other) / get(&base, other);
                        if !["upper_leg", "lower_leg"].contains(&key) {
                            assert!((r - 1.0).abs() < 0.02, "{body:?} {key} moved {other} x{r}");
                        }
                    }
                }
                // standing, it is still the character's height
                let f = figure(&Build { pose: Pose::Standing { arms_down: 75.0 }, ..b.clone() }).unwrap();
                let (lo, hi) = span_y(&f.positions);
                assert!(((hi - lo) - 1.75).abs() < 0.02, "{body:?} {key}: {} m tall", hi - lo);
            }
        }
    }

    /// A body with its own proportions still wears and carries things (its skeleton intact).
    #[test]
    fn a_reshaped_body_still_dresses() {
        let mut sh = Shape::default();
        for (k, v) in [("upper_leg", 1.15), ("torso", 1.1), ("chest", 1.1), ("head_width", 1.1), ("eye_distance", 1.1)] {
            sh.set(k, v);
        }
        sh.bust = Some(1.3);
        let wear = vec![(Slot::Top, "g_shirt".to_string()), (Slot::Legs, "g_trousers".to_string()), (Slot::Hat, "g_hood".to_string()), (Slot::HandRight, "sword".to_string())];
        for body in [Body::Male, Body::Female] {
            let f = figure(&Build { body, shape: sh.clone(), wear: wear.clone(), pose: Pose::Animation { name: "Sword_Idle".into(), moment: 0.5 }, ..Build::default() }).unwrap();
            assert!(f.parts.len() >= 3, "{body:?}: {} parts", f.parts.len());
        }
    }

    /// A standing pose written as a custom one builds the same body, on every body and with the
    /// arms at any angle (the pose editor opens on it).
    #[test]
    fn standing_written_as_custom_is_the_same_pose() {
        for body in [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale] {
            for arms_down in [0.0, 45.0, 75.0] {
                let b = Build { body, pose: Pose::Standing { arms_down }, shoulders: 1.1, hands: 1.2, ..Build::default() };
                let custom = standing_as_custom(&b).unwrap();
                assert!(matches!(custom, Pose::Custom { .. }));
                let a = figure(&b).unwrap();
                let c = figure(&Build { pose: custom, ..b.clone() }).unwrap();
                assert_eq!(a.positions.len(), c.positions.len());
                let far = a.positions.iter().zip(&c.positions).map(|(p, q)| norm(sub(*p, *q))).fold(0.0, f64::max);
                assert!(far < 1e-6, "{body:?} at {arms_down}°: {far} m off");
            }
        }
    }

    /// A custom pose (one upper arm turned from an animation's frame) builds on every body, and
    /// the turned arm's hand moves.
    #[test]
    fn a_custom_pose_builds_on_every_body() {
        let lib = poses::library().unwrap();
        let k = lib.joints.iter().position(|n| n == "upperarm_l").unwrap();
        let q0 = lib.clip("Idle_Loop").unwrap().at(0.0).0[k];
        // 70 degrees more about the joint's own z axis
        let (h, c) = (35f64.to_radians().sin(), 35f64.to_radians().cos());
        let r = [0.0, 0.0, h, c];
        let q = [
            q0[3] * r[0] + q0[0] * r[3] + q0[1] * r[2] - q0[2] * r[1],
            q0[3] * r[1] - q0[0] * r[2] + q0[1] * r[3] + q0[2] * r[0],
            q0[3] * r[2] + q0[0] * r[1] - q0[1] * r[0] + q0[2] * r[3],
            q0[3] * r[3] - q0[0] * r[0] - q0[1] * r[1] - q0[2] * r[2],
        ];
        let from = Some(("Idle_Loop".to_string(), 0.0));
        let plain = Pose::Custom { from: from.clone(), turns: vec![], pelvis: None };
        let turned = Pose::Custom { from, turns: vec![("upperarm_l".into(), q)], pelvis: None };
        for body in Body::ALL {
            let f = figure(&Build { body, pose: turned.clone(), smoothing: 0, ..Build::default() }).unwrap();
            assert!(!f.positions.is_empty(), "{body:?}");
            let t = template(body).unwrap();
            let Some(hj) = t.names.iter().position(|n| n == "hand_l") else { continue };
            let hand = |p: &Pose| {
                let b = Build { body, pose: p.clone(), ..Build::default() };
                pose(t, &b, p).unwrap()[hj].origin()
            };
            let moved = norm(sub(hand(&turned), hand(&plain)));
            assert!(moved > 0.1, "{body:?}: the hand moved only {moved:.3} m");
        }
    }

    /// The rig's joint transforms, chained as the editor chains them, are the posed skeleton.
    #[test]
    fn the_rig_chains_to_the_posed_skeleton() {
        for (body, pose) in [
            (Body::Male, Pose::Animation { name: "Sword_Idle".into(), moment: 0.5 }),
            (Body::Female, Pose::Custom { from: Some(("Crouch_Idle_Loop".into(), 0.3)), turns: vec![("Head".into(), [0.2, 0.0, 0.0, 0.98])], pelvis: Some([0.0, 0.8, 0.1]) }),
        ] {
            let b = Build { body, pose: pose.clone(), ..Build::default() };
            let r = rig(&b).unwrap();
            let t = template(body).unwrap();
            let want = pose_of(t, &b, &pose).unwrap();
            let mut world: Vec<Mat4> = Vec::new();
            for j in 0..r.names.len() {
                // (parents come before their children in the templates)
                let above = r.parent[j].map_or(Mat4(r.base[j]), |p| world[p]);
                let (tr, q, sc) = r.local[j];
                world.push(above.mul(&math::compose(tr, q, sc)));
            }
            for (j, (a, w)) in world.iter().zip(&want).enumerate() {
                let off = a.0.iter().zip(&w.0).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
                assert!(off < 1e-9, "{body:?} {}: {off}", r.names[j]);
            }
            assert_eq!(r.positions.len(), r.skin.len());
        }
    }

    #[test]
    fn posing_opens_the_folds() {
        // (fewer in all: one pose may keep a fold or two in an armpit)
        let (mut all_before, mut all_left) = (0, 0);
        for (body, name) in [(Body::Female, "Zombie_Scratch"), (Body::Male, "Idle_Loop"), (Body::Male, "Crouch_Idle_Loop")] {
            let b = Build { body, pose: Pose::Animation { name: name.into(), moment: 0.5 }, ..Build::default() };
            let t = template(body).unwrap();
            let shaped = reshape(t, &girths(t, &b));
            let posed = pose(t, &b, &b.pose).unwrap();
            let raw = skin(t, &shaped, &posed);
            let before = folded(t, &shaped, &posed, &raw).len();
            let opened = unfold(t, &shaped, &posed, raw);
            let left = folded(t, &shaped, &posed, &opened);
            (all_before, all_left) = (all_before + before, all_left + left.len());
            let in_hands = left.iter().filter(|&&i| {
                let k = t.triangles[i][0] as usize;
                let j = t.skin[k].iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0 as usize;
                let n = base_name(&t.names[j]);
                n == "hand" || n == "finger"
            }).count();
            assert_eq!(in_hands, 0, "{body:?} {name}: folds left in the hands");
        }
        assert!(all_before > 0 && all_left < all_before, "{all_before} folds, {all_left} left");
    }
}
