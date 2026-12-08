//! Miniatures: human figures for tabletop games, from the `figures` crate's rigged bodies, at a
//! wargaming scale, optionally on a round base.

use std::f64::consts::TAU;

use serde_json::json;

use crate::{Inputs, Maker, Param, Values};
use figures::{Body, Build, Pose};
use forms::Solid;

/// A scale's millimetres are the foot-to-eye height of a man 1.8 m tall, whose eyes are this
/// high, metres (the hobby's usual reading of "28 mm").
const SCALE_EYE: f64 = 1.68;

/// How far the figure stands in its base, mm, so the two join.
const SINK: f64 = 0.4;

/// The poses besides the animations: standing, the arms lowered this far from the T-pose.
const STANDING: &[(&str, &str, f64)] = &[("stand", "Standing, arms at the sides", 75.0), ("a_pose", "A-pose", 45.0), ("t_pose", "T-pose", 0.0)];

pub fn makers() -> Vec<Maker> {
    let animations = figures::animations().unwrap_or_default();
    let mut poses: Vec<(serde_json::Value, String)> = STANDING.iter().map(|&(id, label, _)| (json!(id), label.to_string())).collect();
    poses.extend(animations.iter().map(|(id, label)| (json!(id), label.clone())));
    let moving: Vec<&str> = animations.iter().map(|(id, _)| id.as_str()).collect();
    vec![Maker::new("figure", "Figure", "Figures",
        "A human figure for tabletop games, reshaped to the character's height, weight, muscle and proportions, standing or caught in any of 84 animations, at a wargaming scale and optionally on a round base. Bodies and animations: Quaternius's CC0 base characters and Universal Animation Library.",
        vec![
            Param::choice("body", "Body", "male", &[("male", "Male"), ("female", "Female"), ("mannequin", "Mannequin")]),
            Param::choice("scale", "Scale", "32", &[("28", "28 mm"), ("32", "32 mm"), ("35", "35 mm"), ("54", "54 mm"), ("75", "75 mm"), ("ratio", "1 : N")])
                .help("Wargaming scales are measured from the feet to the eyes of a man 1.8 m tall: at 32 mm he is about 34 mm to the top of his head"),
            Param::int("ratio", "1 :", 56, 6, 300).show(json!({"scale": ["ratio"]})),
            Param::num("height", "Height", 175.0, 80.0, 260.0, 1.0).unit("cm").help("The character's own height, feet to crown"),
            Param::num("weight", "Weight", 75.0, 25.0, 300.0, 1.0).unit("kg")
                .help("With the height this gives the body mass index, which sets how much girth the body carries and where (most at the waist)"),
            Param::num("muscle", "Muscle", 50.0, 0.0, 100.0, 5.0).unit("%").help("0 slight, 50 ordinarily fit, 100 a bodybuilder"),
            Param::num("shoulders", "Shoulders", 100.0, 80.0, 125.0, 1.0).unit("%").help("Shoulder span"),
            Param::num("hips", "Hips", 100.0, 80.0, 125.0, 1.0).unit("%").help("Hip span"),
            Param::num("head", "Head", 100.0, 80.0, 150.0, 1.0).unit("%").help("Miniatures often have heads and hands larger than life (heroic proportions), which print and paint better"),
            Param::num("hands", "Hands", 100.0, 80.0, 150.0, 1.0).unit("%"),
            Param { choices: Some(poses), ..Param::new("pose", "Pose", "choice", json!("stand")) }
                .help("Standing, or a moment of one of Quaternius's Universal Animation Library animations (CC0)"),
            Param::num("moment", "Moment", 50.0, 0.0, 100.0, 5.0).unit("%").show(json!({"pose": moving}))
                .help("How far through the animation the figure is caught: 0 its start, 100 its end"),
            Param::choice("base", "Base", "25", &[("none", "None"), ("25", "25 mm round"), ("28.5", "28.5 mm round"), ("32", "32 mm round"), ("40", "40 mm round"), ("50", "50 mm round"), ("60", "60 mm round")]),
            Param::num("base_height", "Base height", 3.0, 1.0, 10.0, 0.5).unit("mm").show(json!({"base": ["25", "28.5", "32", "40", "50", "60"]})),
        ],
        false, &["Figure"], figure).miniature()]
}

/// Millimetres per metre of the character at the chosen scale.
fn mm_per_metre(v: &Values) -> f64 {
    match v.s("scale") {
        "ratio" => 1000.0 / v.i("ratio").max(1) as f64,
        s => s.parse::<f64>().unwrap_or(32.0) / SCALE_EYE,
    }
}

fn figure(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let build = Build {
        body: Body::from_id(v.s("body")).ok_or("unknown body")?,
        height: v.f("height") / 100.0,
        weight: v.f("weight"),
        muscle: v.f("muscle") / 100.0,
        shoulders: v.f("shoulders") / 100.0,
        hips: v.f("hips") / 100.0,
        head: v.f("head") / 100.0,
        hands: v.f("hands") / 100.0,
        pose: match STANDING.iter().find(|s| s.0 == v.s("pose")) {
            Some(&(_, _, arms_down)) => Pose::Standing { arms_down },
            None => Pose::Animation { name: v.s("pose").to_string(), moment: v.f("moment") / 100.0 },
        },
    };
    let f = figures::figure(&build)?;
    let k = mm_per_metre(v);
    let base = v.s("base").parse::<f64>().ok();
    let lift = base.map_or(0.0, |_| v.f("base_height") - SINK);
    // Z up, facing -Y (toward the default view)
    let mut verts: Vec<[f64; 3]> = f.positions.iter().map(|p| [p[0] * k, -p[2] * k, p[1] * k + lift]).collect();
    let mut tris = f.triangles;
    if let Some(d) = base {
        let h = v.f("base_height");
        let at = verts.len() as u32;
        let (bv, bt) = base_disc(d / 2.0, h);
        verts.extend(bv);
        tris.extend(bt.into_iter().map(|t| t.map(|i| i + at)));
    }
    // posing leaves parts passing through each other (and the feet through the base): merged
    // into one surface. Where surfaces meet at a shallow angle (thighs pressed together, a foot in
    // the base) the exact merge, rounded back to floats, can leave a few triangles crossing; the
    // rounding falls elsewhere once every vertex is nudged a fraction of a micron, so it is tried
    // again so (the same nudges every time, so the same settings give the same figure).
    let mut left = 0;
    for attempt in 0..=NUDGES {
        let v: Vec<[f64; 3]> = if attempt == 0 { verts.clone() } else { nudged(&verts, attempt) };
        let r = repair::repair(&v, &tris, None, true, &mut |_| {});
        let d = check::diagnose(&r.vertices, &r.triangles, None);
        if d.valid() {
            return Ok(vec![Solid::new(r.vertices, r.triangles, "")]);
        }
        left = d.self_intersections + d.touching;
    }
    Err(format!("the figure could not be made into one solid ({left} triangles still cross or touch)"))
}

/// Tries of the merge with the vertices nudged.
const NUDGES: u32 = 4;

/// The vertices each moved up to 0.1 µm, four times that on each further attempt (0.4, 1.6,
/// 6.4 µm: still far below what prints), in a direction fixed by its index and the attempt.
fn nudged(v: &[[f64; 3]], attempt: u32) -> Vec<[f64; 3]> {
    let step = 1e-4 * 4f64.powi(attempt as i32 - 1);
    v.iter().enumerate().map(|(i, p)| {
        let mut h = (i as u64 ^ ((attempt as u64) << 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut c = [0.0; 3];
        for x in &mut c {
            h ^= h >> 29;
            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            *x = ((h >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * step;
        }
        [p[0] + c[0], p[1] + c[1], p[2] + c[2]]
    }).collect()
}

/// A round base `radius` across at the bottom, `h` high, its edge bevelled in as wargaming bases
/// are; its top at z = h.
fn base_disc(radius: f64, h: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let n = ((radius * 4.0).ceil() as usize).max(48);
    let top = radius - (h * 0.35).min(1.2);
    let mut v = vec![[0.0, 0.0, 0.0], [0.0, 0.0, h]];
    for i in 0..n {
        let a = TAU * i as f64 / n as f64;
        v.push([radius * a.cos(), radius * a.sin(), 0.0]);
        v.push([top * a.cos(), top * a.sin(), h]);
    }
    let mut t = Vec::new();
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (b0, t0, b1, t1) = (2 + 2 * i, 3 + 2 * i, 2 + 2 * j, 3 + 2 * j);
        t.push([0, b1, b0]);
        t.push([1, t0, t1]);
        t.push([b0, b1, t1]);
        t.push([b0, t1, t0]);
    }
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    /// A pose that folds a finger into itself, which the merge could not settle before the folds
    /// were opened.
    #[test]
    fn a_hard_pose_still_makes_a_valid_solid() {
        for base in ["25", "none"] {
            let v = Map::from_iter([("body".to_string(), json!("female")), ("pose".to_string(), json!("Zombie_Scratch")), ("base".to_string(), json!(base))]);
            let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
            assert!(check::diagnose(&parts[0].v, &parts[0].f, None).valid(), "base {base}");
        }
    }

    #[test]
    fn a_figure_on_its_base_is_one_valid_solid_of_the_right_height() {
        let (parts, _) = crate::build("figure", &Map::new(), &Inputs::default()).unwrap();
        let s = &parts[0];
        let d = check::diagnose(&s.v, &s.f, None);
        assert!(d.valid(), "{d:?}");
        assert_eq!(d.shells, 1, "figure and base join");
        let top = s.v.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        // 175 cm at 32 mm scale (32 mm to the eyes of 1.68 m) on a 3 mm base, 0.4 mm sunk
        let want = 1.75 * 32.0 / 1.68 + 3.0 - 0.4;
        assert!((top - want).abs() < 0.05, "{top} vs {want}");
    }
}

#[cfg(test)]
mod survey {
    use super::*;
    use serde_json::Map;

    /// Every pose on every body, with and without a base: which do not come out as one valid
    /// solid (`cargo test --release -p makers --lib survey -- --ignored --nocapture`, ~20 min).
    #[test]
    #[ignore]
    fn which_poses_fail() {
        let mut bad = vec![];
        for (id, _) in figures::animations().unwrap() {
            for (body, base) in [("male", "25"), ("male", "none"), ("female", "25"), ("female", "none"), ("mannequin", "25"), ("mannequin", "none")] {
                let v = Map::from_iter([("pose".to_string(), json!(id)), ("base".to_string(), json!(base)), ("body".to_string(), json!(body))]);
                if let Err(e) = crate::build("figure", &v, &Inputs::default()) {
                    bad.push(format!("{id} {body} base {base}: {e}"));
                }
            }
        }
        eprintln!("{} failures:\n{}", bad.len(), bad.join("\n"));
    }
}



