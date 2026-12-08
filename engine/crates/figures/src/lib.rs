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
//! - posed by its skeleton: shoulders and hips moved apart or together, head and hands scaled
//!   about their joints (heroic proportions), the arms lowered from the T-pose they are modelled
//!   in; each vertex then follows its bones (linear blend skinning);
//! - scaled to the character's height, feet on the ground.
//!
//! The result is in metres in the models' own frame: Y up, the figure facing +Z, its left +X.
//! It is a closed surface, but posing can make parts pass through each other (an arm into the
//! side): callers that need a valid solid merge it (3DTools' repair does).

pub mod glb;
pub mod math;

use std::sync::OnceLock;

use math::{Mat4, V3, add, dot, norm, scale, sub, unit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Male,
    Female,
    Mannequin,
}

impl Body {
    pub const ALL: [Body; 3] = [Body::Male, Body::Female, Body::Mannequin];

    pub fn id(self) -> &'static str {
        match self {
            Body::Male => "male",
            Body::Female => "female",
            Body::Mannequin => "mannequin",
        }
    }

    pub fn from_id(id: &str) -> Option<Body> {
        Body::ALL.into_iter().find(|b| b.id() == id)
    }

    fn glb(self) -> &'static [u8] {
        match self {
            Body::Male => include_bytes!("../assets/body_male.glb"),
            Body::Female => include_bytes!("../assets/body_female.glb"),
            Body::Mannequin => include_bytes!("../assets/body_mannequin.glb"),
        }
    }

    /// How muscular the model is as it comes, on the 0..1 scale of [`Build::muscle`].
    fn modelled_muscle(self) -> f64 {
        match self {
            Body::Male | Body::Female => 1.0,
            Body::Mannequin => 0.5,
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
    /// Degrees the arms are lowered from the T-pose (0: T-pose, about 75: at the sides).
    pub arms_down: f64,
}

impl Default for Build {
    fn default() -> Self {
        Build { body: Body::Male, height: 1.75, weight: 75.0, muscle: 0.5, shoulders: 1.0, hips: 1.0, head: 1.0, hands: 1.0, arms_down: 75.0 }
    }
}

/// A figure's surface: metres, Y up, facing +Z, feet on y = 0, centred between the feet.
pub struct Figure {
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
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
struct Template {
    names: Vec<String>,
    /// Per joint: its children (joint indices) and its rest transform in the world.
    children: Vec<Vec<usize>>,
    rest: Vec<Mat4>,
    /// Vertices where the rest pose puts them (world).
    positions: Vec<V3>,
    skin: Vec<[(u16, f64); 4]>,
    triangles: Vec<[u32; 3]>,
}

fn template(body: Body) -> Result<&'static Template, String> {
    static CACHE: [OnceLock<Result<Template, String>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let i = Body::ALL.iter().position(|&b| b == body).unwrap();
    CACHE[i].get_or_init(|| load(body.glb())).as_ref().map_err(Clone::clone)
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
    let skinning: Vec<Mat4> = rest.iter().zip(&s.inverse_bind).map(|(w, ib)| w.mul(ib)).collect();
    let positions = s.positions.iter().zip(&s.skin)
        .map(|(&p, sk)| {
            let total: f64 = sk.iter().map(|&(_, w)| w).sum();
            if total <= 0.0 {
                return p;
            }
            sk.iter().filter(|&&(_, w)| w > 0.0).fold([0.0; 3], |acc, &(j, w)| add(acc, scale(skinning[j as usize].point(p), w / total)))
        })
        .collect();
    Ok(Template {
        names: s.joints.iter().map(|&n| s.nodes[n].name.clone()).collect(),
        children,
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
        Girth { w: k * g, d: k * g, front }
    }).collect()
}

/// The rest-pose vertices with each bone's cross-section changed (see the module notes).
fn reshape(t: &Template, girth: &[Girth]) -> Vec<V3> {
    // per bone: origin, unit axis (bones run along their local +Y), and the side and forward
    // directions across it; None for bones lying sideways (collarbones, T-posed arms), which
    // change evenly
    let frames: Vec<(V3, V3, Option<(V3, V3)>)> = t.rest.iter().map(|m| {
        let axis = unit(m.axis(1));
        let side = sub([1.0, 0.0, 0.0], scale(axis, axis[0]));
        let fwd = unit(sub([0.0, 0.0, 1.0], scale(axis, axis[2])));
        (m.origin(), axis, (norm(side) > 0.5).then(|| (unit(side), fwd)))
    }).collect();
    t.positions.iter().zip(&t.skin).map(|(&p, sk)| {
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
fn pose(t: &Template, b: &Build) -> Vec<Mat4> {
    let mut world = t.rest.clone();
    let find = |name: &str| t.names.iter().position(|n| n == name);
    let subtree = |j: usize| {
        let mut out = vec![j];
        let mut k = 0;
        while k < out.len() {
            out.extend(t.children[out[k]].iter().copied());
            k += 1;
        }
        out
    };
    let apply = |j: usize, e: Mat4, world: &mut Vec<Mat4>| {
        for i in subtree(j) {
            world[i] = e.mul(&world[i]);
        }
    };
    for (side, sign) in [("l", 1.0), ("r", -1.0)] {
        if let Some(j) = find(&format!("upperarm_{side}")) {
            let x = world[j].origin()[0];
            apply(j, Mat4::translation([x * (b.shoulders - 1.0), 0.0, 0.0]), &mut world);
        }
        if let Some(j) = find(&format!("thigh_{side}")) {
            let x = world[j].origin()[0];
            apply(j, Mat4::translation([x * (b.hips - 1.0), 0.0, 0.0]), &mut world);
        }
        if let Some(j) = find(&format!("hand_{side}")) {
            let o = world[j].origin();
            apply(j, Mat4::scaling(b.hands).about(o), &mut world);
        }
        if let Some(j) = find(&format!("upperarm_{side}")) {
            let o = world[j].origin();
            // the figure faces +Z: turning about it brings the left arm (+X) down to -Y
            apply(j, Mat4::rotation([0.0, 0.0, 1.0], -sign * b.arms_down.to_radians()).about(o), &mut world);
        }
    }
    if let Some(j) = find("Head") {
        let o = world[j].origin();
        apply(j, Mat4::scaling(b.head).about(o), &mut world);
    }
    world
}

/// The figure `b` describes.
pub fn figure(b: &Build) -> Result<Figure, String> {
    if !(b.height > 0.0 && b.weight > 0.0) {
        return Err("height and weight must be more than 0".into());
    }
    let t = template(b.body)?;
    let shaped = reshape(t, &girths(t, b));
    let posed = pose(t, b);
    let moves: Vec<Mat4> = posed.iter().zip(&t.rest).map(|(p, r)| p.mul(&r.inverse())).collect();
    let mut positions: Vec<V3> = shaped.iter().zip(&t.skin).map(|(&p, sk)| {
        let total: f64 = sk.iter().filter(|&&(_, w)| w > 0.0).map(|&(_, w)| w).sum();
        if total <= 0.0 {
            return p;
        }
        sk.iter().filter(|&&(_, w)| w > 0.0).fold([0.0; 3], |acc, &(j, w)| add(acc, scale(moves[j as usize].point(p), w / total)))
    }).collect();
    // feet on the ground, centred between them, scaled to the height
    let (lo, hi) = positions.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let k = b.height / (hi - lo);
    let feet: Vec<V3> = ["foot_l", "foot_r"].iter().filter_map(|n| t.names.iter().position(|x| x == n)).map(|j| posed[j].origin()).collect();
    let centre = if feet.is_empty() { [0.0; 3] } else { scale(feet.iter().fold([0.0; 3], |a, &f| add(a, f)), 1.0 / feet.len() as f64) };
    for p in &mut positions {
        *p = [(p[0] - centre[0]) * k, (p[1] - lo) * k, (p[2] - centre[2]) * k];
    }
    Ok(Figure { positions, triangles: t.triangles.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_body_reads_with_its_skeleton() {
        for body in Body::ALL {
            let t = template(body).unwrap();
            assert_eq!(t.names.len(), 65, "{body:?}");
            assert!(t.triangles.len() > 10_000, "{body:?}");
            let h = t.positions.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
            assert!((1.7..1.9).contains(&h), "{body:?} is {h} m tall at rest");
        }
    }

    #[test]
    fn a_figure_is_as_tall_as_asked_with_its_feet_on_the_ground() {
        for body in Body::ALL {
            let f = figure(&Build { body, height: 1.6, ..Build::default() }).unwrap();
            let (lo, hi) = f.positions.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
            assert!(lo.abs() < 1e-9 && (hi - 1.6).abs() < 1e-9, "{body:?}: {lo}..{hi}");
        }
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
        let lean = figure(&Build { weight: 60.0, arms_down: 0.0, ..Build::default() }).unwrap();
        let heavy = figure(&Build { weight: 110.0, arms_down: 0.0, ..Build::default() }).unwrap();
        assert!(waist(&heavy) > waist(&lean) * 1.2, "{} vs {}", waist(&heavy), waist(&lean));
        // arms down: from fingertip to fingertip about as wide as the height in a T-pose, less
        // than half that with the arms at the sides (hands a little out from the hips)
        let t = figure(&Build { arms_down: 0.0, ..Build::default() }).unwrap();
        let down = figure(&Build::default()).unwrap();
        assert!(width(&t) > 1.5 && width(&down) < 0.45 * width(&t), "{} {}", width(&t), width(&down));
    }
}
