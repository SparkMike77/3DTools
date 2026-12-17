//! Miniatures: human figures for tabletop games, from the `figures` crate's rigged bodies, at a
//! wargaming scale, optionally on a round base, dressed and equipped from the crate's items.

use std::f64::consts::TAU;
use std::path::Path;

use serde_json::json;

use crate::{Inputs, Maker, Param, Values};
use figures::{Body, Build, HeadSwap, Pose, Slot};
use forms::Solid;

/// A scale's millimetres are the foot-to-eye height of a man 1.8 m tall, whose eyes are this
/// high, metres (the hobby's usual reading of "28 mm").
const SCALE_EYE: f64 = 1.68;

/// How far the figure stands in its base, mm, so the two join.
const SINK: f64 = 0.4;

/// The body's own proportions (figures::shape): key, label, least and most (%), help.
const PROPORTIONS: &[(&str, &str, f64, f64, &str)] = &[
    ("head_length", "Head length", 85.0, 120.0, "Front to back"),
    ("head_width", "Head width", 85.0, 120.0, "Ear to ear"),
    ("eye_distance", "Eye distance", 85.0, 120.0, "Between the eyes' centres (PD)"),
    ("eye_height", "Eye height", 90.0, 110.0, "The eyes' height above the chin"),
    ("cheekbones", "Cheekbones", 85.0, 120.0, "How far the cheekbones stand out"),
    ("jaw_width", "Jaw width", 85.0, 120.0, ""),
    ("jaw_depth", "Jaw depth", 85.0, 120.0, "How far the chin comes forward"),
    ("upper_arm", "Upper arm length", 80.0, 125.0, "Shoulder to elbow"),
    ("lower_arm", "Lower arm length", 80.0, 125.0, "Elbow to wrist"),
    ("hand_width", "Hand width", 80.0, 130.0, "Across the palm"),
    ("torso", "Torso length", 85.0, 120.0, "Waist to neck"),
    ("neck", "Neck diameter", 75.0, 140.0, ""),
    ("chest", "Chest diameter", 75.0, 140.0, ""),
    ("waist", "Waist diameter", 70.0, 150.0, ""),
    ("hip", "Hip diameter", 75.0, 140.0, ""),
    ("upper_leg", "Upper leg length", 80.0, 125.0, "Hip to knee"),
    ("thigh", "Upper leg diameter", 70.0, 150.0, "The thigh"),
    ("lower_leg", "Lower leg length", 80.0, 125.0, "Knee to ankle"),
    ("calf", "Lower leg diameter", 70.0, 150.0, "The calf"),
    ("foot_length", "Foot length", 80.0, 125.0, ""),
    ("foot_width", "Foot width", 80.0, 130.0, ""),
];

/// The poses besides the animations: standing, the arms lowered this far from the T-pose.
/// A custom pose to start from: the start of the idle animation, nothing turned.
const DEFAULT_POSE: &str = r#"{"format":"3dtools-pose","version":1,"name":"","from":{"clip":"Idle_Loop","moment":0},"joints":{}}"#;

const STANDING: &[(&str, &str, f64)] = &[("stand", "Standing, arms at the sides", 75.0), ("a_pose", "A-pose", 45.0), ("t_pose", "T-pose", 0.0)];

/// Heads that can stand in for the body's own, besides a scan.
const HEADS: &[(&str, &str)] = &[("own", "The body's own"), ("suit", "Modular man"), ("scan", "A head scan (file)")];

/// The bodies that take clothes grown from them and worn items (the modular characters wear their
/// own pieces).
const BASE_BODIES: &[&str] = &["male", "female", "mannequin", "mannequin_female"];

/// A modular body's pieces: the setting, the body, the slot.
const PIECES: &[(&str, &str, Slot)] = &[
    ("m_head", "modular_man", Slot::Head), ("m_top", "modular_man", Slot::Top), ("m_legs", "modular_man", Slot::Legs), ("m_feet", "modular_man", Slot::Feet),
    ("w_head", "modular_woman", Slot::Head), ("w_top", "modular_woman", Slot::Top), ("w_legs", "modular_woman", Slot::Legs), ("w_feet", "modular_woman", Slot::Feet),
];

/// The colour each part is shown in: the body a skin tone, the base grey, each slot its own.
const BODY_COLOUR: u32 = 0xd9c3a5;
const BASE_COLOUR: u32 = 0x8c8c92;

fn colour(slot: Slot) -> u32 {
    match slot {
        // a modular character's hair or headgear (its face goes with the body)
        Slot::Head => 0xe8b830,
        Slot::Top => 0xd9574a,
        Slot::Coat => 0x4a78d0,
        Slot::Legs => 0x4f9e5b,
        Slot::Feet => 0x8a5a2b,
        Slot::Hat => 0x9b59b6,
        Slot::Hair => 0xe8b830,
        Slot::Beard => 0xd0802c,
        Slot::Back => 0x1f9e95,
        Slot::Belt => 0x3c4a5c,
        Slot::Gloves => 0x8c99a6,
        Slot::HipLeft => 0xe67e22,
        Slot::HipRight => 0xe0609a,
        Slot::HandLeft => 0xa7b4c8,
        Slot::HandRight => 0x6f7dff,
    }
}

pub fn makers() -> Vec<Maker> {
    let animations = figures::animations().unwrap_or_default();
    let mut poses: Vec<(serde_json::Value, String)> = STANDING.iter().map(|&(id, label, _)| (json!(id), label.to_string())).collect();
    poses.extend(animations.iter().map(|(id, label)| (json!(id), label.clone())));
    poses.push((json!("custom"), "Custom".to_string()));
    let moving: Vec<&str> = animations.iter().map(|(id, _)| id.as_str()).collect();
    let scan = || json!({"head_swap": ["scan"]});
    let mut params = vec![
        Param::choice("scale", "Scale", "32", &[("28", "28 mm"), ("32", "32 mm"), ("35", "35 mm"), ("54", "54 mm"), ("75", "75 mm"), ("ratio", "1 : N"), ("full", "Full size (1 : 1)")])
            .help("Wargaming scales are measured from the feet to the eyes of a man 1.8 m tall: at 32 mm he is about 34 mm to the top of his head"),
        Param::int("ratio", "1 :", 56, 6, 300).show(json!({"scale": ["ratio"]})),
        Param { choices: Some(poses), ..Param::new("pose", "Pose", "choice", json!("stand")) }
            .help("Standing, or a moment of one of Quaternius's Universal Animation Library animations (CC0)"),
        Param::num("moment", "Moment", 50.0, 0.0, 100.0, 5.0).unit("%").show(json!({"pose": moving})).slider()
            .help("How far through the animation the figure is caught: 0 its start, 100 its end"),
        Param::new("pose_data", "Pose data", "text", json!(DEFAULT_POSE)).show(json!({"pose": ["custom"]}))
            .help("The custom pose, as the text of a .pose.json file: a moment of an animation to start from, then the joints turned from it"),
        // the body
        Param::choice("body", "Body", "male", &[("male", "Male"), ("female", "Female"), ("mannequin", "Mannequin"), ("mannequin_female", "Mannequin, female"), ("modular_man", "Modular man"), ("modular_woman", "Modular woman")])
            .help("The base characters (male, female) and the mannequins wear clothes, hair and beards grown from their own bodies; the modular man and woman are made of a character's head, body, legs and feet, each from any of their pack's characters")
            .dropdown().section("Body"),
        Param::num("height", "Height", 175.0, 80.0, 260.0, 1.0).unit("cm").slider().section("Body").help("The character's own height, feet to crown"),
        Param::num("weight", "Weight", 75.0, 25.0, 300.0, 1.0).unit("kg").slider().section("Body")
            .help("With the height this gives the body mass index, which sets how much girth the body carries and where (most at the waist)"),
        Param::num("muscle", "Muscle", 50.0, 0.0, 100.0, 5.0).unit("%").slider().section("Body").help("0 slight, 50 ordinarily fit, 100 a bodybuilder"),
        Param::num("shoulders", "Shoulders", 100.0, 80.0, 125.0, 1.0).unit("%").slider().section("Body").help("Shoulder span"),
        Param::num("hips", "Hips", 100.0, 80.0, 125.0, 1.0).unit("%").slider().section("Body").help("Hip span"),
        Param::num("head", "Head size", 100.0, 80.0, 150.0, 1.0).unit("%").slider().section("Body")
            .help("Miniatures often have heads and hands larger than life (heroic proportions), which print and paint better"),
        Param::num("hands", "Hands", 100.0, 80.0, 150.0, 1.0).unit("%").slider().section("Body"),
        Param::choice("head_swap", "Head", "own", HEADS).dropdown().section("Body").show(json!({"body": BASE_BODIES}))
            .help("Another head in place of the body's own: a modular character's, or a head scan (STL, OBJ or 3MF; Z up, facing -Y as 3DTools shows it). The scan is sized to the head and cut off at the middle of the neck"),
    ];
    let mut file = Param::new("head_file", "Head scan", "file", json!(null)).show(json!({"head_swap": ["scan"], "body": BASE_BODIES})).section("Body")
        .help("The head scan: STL, OBJ or 3MF, Z up and facing -Y (the front view), any size. Clean it up first if it needs it (Makers > Head scan...)");
    file.extensions = Some(vec!["stl", "obj", "3mf"]);
    params.push(file);
    params.push(Param::num("head_size", "Scan size", 100.0, 50.0, 200.0, 1.0).unit("%").show(scan()).slider().section("Body")
        .help("How wide the scanned head is against the body's own"));
    params.push(Param::num("head_turn", "Scan turn", 0.0, -180.0, 180.0, 5.0).unit("°").show(scan()).slider().section("Body")
        .help("Turns the scan about the vertical, for a scan not facing the front"));
    params.push(Param::num("head_tilt", "Scan tilt", 0.0, -90.0, 90.0, 5.0).unit("°").show(scan()).slider().section("Body")
        .help("Nods the scan forward (positive) or back, for a scan whose face is not level"));
    params.push(Param::new("head_true", "Scan at its real size", "bool", json!(false)).show(scan()).section("Body")
        .help("On: the scan keeps the size it was scanned at (a scan of a person on a figure of their height). Off: it is made as wide as the body's own head"));
    params.push(Param::num("head_lift", "Scan raise", 0.0, -20.0, 20.0, 0.5).unit("cm").show(scan()).slider().section("Body")
        .help("Raises (or lowers) the scan from where it is put: its top on the crown of the body's head"));
    // the body's own proportions (3DTools FigureBuilder sets these in centimetres): shares of the
    // stock body's, on the base bodies
    let base_body = || json!({"body": BASE_BODIES});
    for &(key, label, lo, hi, help) in PROPORTIONS {
        params.push(Param::num(key, label, 100.0, lo, hi, 1.0).unit("%").slider().section("Proportions").show(base_body()).help(help));
    }
    params.push(Param::new("bust_on", "Set the bust", "bool", json!(false)).section("Proportions").show(base_body())
        .help("Off: the chest as the body is modelled"));
    params.push(Param::num("bust", "Bust", 100.0, 0.0, 200.0, 1.0).unit("%").slider().section("Proportions").show(json!({"bust_on": [true]}))
        .help("100: the female body's; 0: none"));
    // what it wears: a modular body's pieces, or the base bodies' grown clothes and what goes over
    // them; then what it carries
    for &(key, body, slot) in PIECES {
        let family = Body::from_id(body).map(Body::family).unwrap_or(figures::Family::Base);
        let choices: Vec<(serde_json::Value, String)> = figures::wear::items(slot, family).into_iter().map(|(id, label)| (json!(id), label)).collect();
        let default = Body::from_id(body).map(Body::default_piece).unwrap_or("casual");
        params.push(Param { choices: Some(choices), ..Param::new(key, slot.label(), "choice", json!(default)) }.dropdown().section("Clothing")
            .show(json!({"body": [body]})).help("Any of the pack's characters' pieces: they are made to fit together"));
    }
    for slot in Slot::ALL {
        if slot == Slot::Head {
            continue;
        }
        let mut choices: Vec<(serde_json::Value, String)> = vec![(json!("none"), "None".to_string())];
        choices.extend(figures::wear::items(slot, figures::Family::Base).into_iter().map(|(id, label)| (json!(id), label)));
        let gear = matches!(slot, Slot::Back | Slot::HipLeft | Slot::HipRight | Slot::HandLeft | Slot::HandRight);
        let mut p = Param { choices: Some(choices), ..Param::new(slot.id(), slot.label(), "choice", json!("none")) }.dropdown()
            .section(if gear { "Gear" } else { "Clothing" }).help(slot_help(slot));
        if !gear {
            p = p.show(json!({"body": BASE_BODIES}));
        }
        params.push(p);
    }
    // gear in the order it reads best: the back, the hips, the hands
    let order = |p: &Param| match p.section { "Gear" => 2, "Clothing" => 1, "Body" => 0, _ => -1 };
    params.sort_by_key(order);
    params.push(Param::choice("parts", "Parts", "separate", &[("separate", "Separate, coloured"), ("one", "One solid")])
        .help("Each item (and the base) as its own part, in its own colour, to see and paint them apart; or everything merged into one solid to print (slower: up to a minute for a figure with a lot on; Detail: Smooth is quicker)"));
    params.push(Param::choice("detail", "Detail", "normal", &DETAIL.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>())
        .help("How finely a dressed figure is rebuilt: Fine keeps the most detail; Smooth gives fewer, larger facets and softer shapes (lighter files, a more cartoonish look)"));
    params.push(Param::num("wall", "Thin parts at least", 0.6, 0.2, 3.0, 0.1).unit("mm")
        .help("Sleeves, brims, capes and other open surfaces of the items are made solid this thick (at the print's size)"));
    params.push(Param::choice("base", "Base", "25", &[("none", "None"), ("25", "25 mm round"), ("28.5", "28.5 mm round"), ("32", "32 mm round"), ("40", "40 mm round"), ("50", "50 mm round"), ("60", "60 mm round")]));
    params.push(Param::num("base_height", "Base height", 3.0, 1.0, 10.0, 0.5).unit("mm").show(json!({"base": ["25", "28.5", "32", "40", "50", "60"]})));
    vec![Maker::new("figure", "Figure", "Figures",
        "A human figure for tabletop games, reshaped to the character's height, weight, muscle and proportions, standing or caught in any of 84 animations, dressed and equipped (clothes, hair, hats, a pack, a belt and what hangs on it, something in each hand), at a wargaming scale and optionally on a round base. Bodies, animations and items: Quaternius's CC0 packs.",
        params, false, &["Figure"], figure).miniature(), model_maker()]
}

// --- models: creatures, mechs and machines (not human figures) -----------------------------------

/// The models that float (drones, aliens): they go on a flying stand, a post from the base.
const FLYING: &[&str] = &["cyber_flyer", "cyber_flyer_gun", "alien_cyclop", "alien_oculichrysalis", "alien_scolitex", "scifi_eye_drone"];

/// The round bases a model can stand on, mm; "auto" picks the smallest its footprint fits.
const BASES: &[f64] = &[25.0, 28.5, 32.0, 40.0, 50.0, 60.0, 80.0, 100.0, 120.0, 160.0];

/// The key of model `id`'s pose setting (made once, kept for the program's life).
fn pose_key(id: &str) -> &'static str {
    static KEYS: std::sync::OnceLock<Vec<(String, &'static str)>> = std::sync::OnceLock::new();
    let keys = KEYS.get_or_init(|| figures::models::list().unwrap_or_default().into_iter()
        .map(|m| { let k: &'static str = Box::leak(format!("pose_{}", m.id).into_boxed_str()); (m.id, k) }).collect());
    keys.iter().find(|(m, _)| m == id).map_or("pose", |(_, k)| *k)
}

fn model_maker() -> Maker {
    let models = figures::models::list().unwrap_or_default();
    let choices: Vec<(serde_json::Value, String)> = models.iter().map(|m| (json!(m.id), format!("{}: {}", m.group, m.label))).collect();
    let animated: Vec<&str> = models.iter().filter(|m| !m.clips.is_empty()).map(|m| m.id.as_str()).collect();
    let mut params = vec![
        Param { choices: Some(choices), ..Param::new("model", "Model", "choice", json!(models.first().map_or("", |m| m.id.as_str()))) }.dropdown()
            .help("Quaternius's CC0 mechs, cyberpunk drones and turrets, aliens and sci-fi creatures, each with its own skeleton and animations"),
    ];
    for m in &models {
        if m.clips.is_empty() {
            continue;
        }
        let mut poses: Vec<(serde_json::Value, String)> = vec![(json!("rest"), "As modelled".to_string())];
        let mut clips = m.clips.clone();
        clips.sort_by(|a, b| a.1.cmp(&b.1));
        poses.extend(clips.iter().map(|(n, l)| (json!(n), l.clone())));
        let default = m.clips.iter().find(|c| c.0.contains("Idle")).map_or("rest", |c| c.0.as_str());
        params.push(Param { choices: Some(poses), ..Param::new(pose_key(&m.id), "Pose", "choice", json!(default)) }.dropdown()
            .show(json!({"model": [m.id]})).help("As modelled, or a moment of one of the model's own animations"));
    }
    params.push(Param::num("moment", "Moment", 50.0, 0.0, 100.0, 5.0).unit("%").show(json!({"model": animated})).slider()
        .help("How far through the animation the model is caught: 0 its start, 100 its end"));
    params.push(Param::choice("scale", "Scale", "32", &[("28", "28 mm"), ("32", "32 mm"), ("35", "35 mm"), ("54", "54 mm"), ("75", "75 mm"), ("ratio", "1 : N")])
        .help("The scale the figures are made at: a model is taken as its pack made it, in metres (a mech some 5 to 6 m tall, a drone 1 m), then sized by Size"));
    params.push(Param::int("ratio", "1 :", 56, 6, 300).show(json!({"scale": ["ratio"]})));
    params.push(Param::num("size", "Size", 100.0, 10.0, 400.0, 5.0).unit("%").slider()
        .help("Larger or smaller than the pack made it (at the scale above)"));
    params.push(Param::choice("stand", "Stand", "auto", &[("auto", "Flyers on a post"), ("ground", "On the base"), ("post", "On a post")])
        .help("A flying stand: a post from the base up into the model, to hold a flyer in the air (drones and aliens float; the others stand)"));
    params.push(Param::num("post_height", "Post height", 20.0, 5.0, 80.0, 1.0).unit("mm").slider().show(json!({"stand": ["auto", "post"]}))
        .help("How high the post holds the model off the base"));
    params.push(Param::choice("parts", "Parts", "separate", &[("separate", "Separate, by colour"), ("one", "One solid")])
        .help("Each colour of the model (and the base) as its own part, to see and paint them apart; or everything merged into one solid to print"));
    params.push(Param::choice("detail", "Detail", "normal", &DETAIL.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>())
        .help("How finely the model is rebuilt: Fine keeps the most detail; Smooth gives fewer, larger facets and softer shapes"));
    params.push(Param::num("wall", "Thin parts at least", 0.6, 0.2, 3.0, 0.1).unit("mm")
        .help("Open surfaces of the model (fins, thin plates) are made solid this thick (at the print's size)"));
    let sized: Vec<String> = BASES.iter().map(|b| format!("{b}")).collect();
    let mut base: Vec<(String, String)> = vec![("none".into(), "None".into()), ("auto".into(), "Round, to fit".into())];
    base.extend(sized.iter().map(|b| (b.clone(), format!("{b} mm round"))));
    let base_refs: Vec<(&str, &str)> = base.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    params.push(Param::choice("base", "Base", "auto", &base_refs));
    let with_base: Vec<&str> = base.iter().map(|(a, _)| a.as_str()).filter(|a| *a != "none").collect();
    params.push(Param::num("base_height", "Base height", 3.0, 1.0, 10.0, 0.5).unit("mm").show(json!({"base": with_base})));
    Maker::new("model", "Model", "Creatures and machines",
        "A mech, drone, turret, alien or sci-fi creature for tabletop games, standing or caught at a moment of its own animations, at a wargaming scale, by colour or as one solid, on a round base (flyers on a post). Models and animations: Quaternius's CC0 packs.",
        params, false, &["Model"], model).miniature()
}

fn model(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let id = v.s("model");
    let info = figures::models::list()?.into_iter().find(|m| m.id == id).ok_or_else(|| format!("unknown model '{id}'"))?;
    let pose = if info.clips.is_empty() { "rest" } else { v.s(pose_key(id)) };
    let clip = if pose == "rest" || pose.is_empty() { None } else { Some(pose) };
    let parts = figures::models::posed(id, clip, v.f("moment") / 100.0)?;
    let k = mm_per_metre(v) * v.f("size") / 100.0;
    // Z up, facing -Y (toward the default view), mm
    let mut placed: Vec<(String, u32, Vec<[f64; 3]>, Vec<[u32; 3]>)> = parts.into_iter()
        .map(|p| (p.name, p.rgb, p.positions.iter().map(|q| [q[0] * k, -q[2] * k, q[1] * k]).collect(), p.triangles)).collect();
    let all = || placed.iter().flat_map(|p| p.2.iter());
    let lo: [f64; 3] = std::array::from_fn(|c| all().map(|q| q[c]).fold(f64::MAX, f64::min));
    let hi: [f64; 3] = std::array::from_fn(|c| all().map(|q| q[c]).fold(f64::MIN, f64::max));
    if !lo[0].is_finite() {
        return Err("the model came out empty".into());
    }
    let height = hi[2] - lo[2];
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let post = match v.s("stand") {
        "post" => true,
        "ground" => false,
        _ => FLYING.contains(&id),
    };
    let base = match v.s("base") {
        "none" => None,
        "auto" => {
            // the smallest base the model's footprint (most of its width) fits on
            let want = (hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.85;
            Some(*BASES.iter().find(|b| **b >= want).unwrap_or(BASES.last().unwrap()))
        }
        b => Some(b.parse::<f64>().map_err(|_| "unknown base")?),
    };
    let top = base.map_or(0.0, |_| v.f("base_height"));
    // on the base (its lowest point a little into it), or held over it on the post; centred on it
    let lift = if post { top + v.f("post_height") } else { (top - SINK).max(0.0) };
    for p in &mut placed {
        for q in &mut p.2 {
            *q = [q[0] - mid[0], q[1] - mid[1], q[2] - lo[2] + lift];
        }
    }
    let wall = v.f("wall");
    // open surfaces (a fin, a plate) given the least wall all round; closed ones as they are
    let least: Vec<f64> = placed.iter().map(|p| if open(&p.3) { wall / 2.0 } else { 0.0 }).collect();
    let mut extra: Vec<(String, u32, Vec<[f64; 3]>, Vec<[u32; 3]>)> = Vec::new();
    if post {
        // up from the base into the middle of the model, a third of its height (to hold it fast)
        let r = (wall * 2.0).max(1.2);
        let (pv, pt) = rod(r, (top - SINK).max(0.0), lift + height / 3.0);
        extra.push(("Stand".into(), BASE_COLOUR, pv, pt));
    }
    let disc = base.map(|d| base_disc(d / 2.0, v.f("base_height")));
    let (steps, smooth) = DETAIL.iter().find(|d| d.0 == v.s("detail")).map_or((300.0, 0.35), |d| (d.2, d.3));
    // the grid: the detail's steps over the model's widest, fine enough for the thinnest wall but
    // no finer than 400 cells across nor than a printer can show (a mech is several times a
    // figure's size, a drone a fraction of it)
    let widest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(height);
    let grid = (widest / steps).min(wall / 4.0).max(widest / 400.0).clamp(MODEL_GRID, 0.6);
    let strut = (wall * 1.5).max(0.8) / 2.0;
    if v.s("parts") == "one" {
        // as one, over the whole: the base and the stand too
        let span = widest.max(lift + height).max(base.unwrap_or(0.0));
        let one_grid = (span / steps).max(span / 400.0).clamp(MODEL_GRID, 0.6);
        let mut surfaces: Vec<(&[[f64; 3]], &[[u32; 3]])> = Vec::new();
        let mut thick: Vec<f64> = Vec::new();
        if let Some((bv, bt)) = &disc {
            surfaces.push((bv, bt));
            thick.push(0.0);
        }
        for (_, _, pv, pt) in &extra {
            surfaces.push((pv, pt));
            thick.push(0.0);
        }
        surfaces.extend(placed.iter().map(|(_, _, pv, pt)| (pv.as_slice(), pt.as_slice())));
        thick.extend(&least);
        let (mut rv, mut rt) = crate::voxel::layered_thick(&surfaces, &thick, one_grid, smooth, true).pop().unwrap_or_default();
        if rt.is_empty() {
            return Err("the model came out empty".into());
        }
        // pieces left loose (the models are made of pieces that need not touch) joined to the rest
        // by struts, and the whole made again with them
        let joins = struts(&[(&rv, &rt)], one_grid * 1.5, strut, &|_| false);
        if !joins.is_empty() {
            for (sv, st) in &joins {
                surfaces.push((sv, st));
                thick.push(0.0);
            }
            (rv, rt) = crate::voxel::layered_thick(&surfaces, &thick, one_grid, smooth, true).pop().unwrap_or_default();
        }
        return Ok(vec![Solid::new(rv, rt, &info.label).colored(placed[0].1)]);
    }
    // by colour: on one grid, each part where it is the outermost, so none passes through another
    let surfaces: Vec<(&[[f64; 3]], &[[u32; 3]])> = placed.iter().map(|(_, _, pv, pt)| (pv.as_slice(), pt.as_slice())).collect();
    let made = crate::voxel::layered_thick(&surfaces, &least, grid, smooth, false);
    let mut out = Vec::new();
    for ((name, rgb, _, _), (rv, rt)) in placed.iter().zip(made) {
        if !rt.is_empty() {
            out.push(Solid::new(rv, rt, name).colored(*rgb));
        }
    }
    if out.is_empty() {
        return Err("the model came out empty".into());
    }
    for (name, rgb, pv, pt) in extra {
        out.push(Solid::new(pv, pt, &name).colored(rgb));
    }
    if let Some((bv, bt)) = disc {
        out.push(Solid::new(bv, bt, "Base").colored(BASE_COLOUR));
    }
    // pieces that touch nothing (of any colour, the stand or the base) held by struts
    let all: Vec<(&[[f64; 3]], &[[u32; 3]])> = out.iter().filter(|s| s.name != "Base" && s.name != "Stand").map(|s| (s.v.as_slice(), s.f.as_slice())).collect();
    let (floor, reach, post_r, post_top) = (lift.min(top) + grid * 1.5, base.map_or(0.0, |d| d / 2.0), (wall * 2.0).max(1.2) + grid, lift + height / 3.0);
    let on = |p: &[f64; 3]| (base.is_some() && p[2] <= floor && p[0].hypot(p[1]) <= reach)
        || (post && p[2] <= post_top && p[0].hypot(p[1]) <= post_r);
    let joins = struts(&all, grid * 1.5, strut, &on);
    if !joins.is_empty() {
        let (mut sv, mut st) = (Vec::new(), Vec::new());
        for (v, t) in joins {
            let at = sv.len() as u32;
            sv.extend(v);
            st.extend(t.into_iter().map(|x| x.map(|i| i + at)));
        }
        // (each strut a solid of its own; together one part)
        out.push(Solid::new(sv, st, "Struts").colored(BASE_COLOUR));
    }
    Ok(out)
}

/// The finest grid a model is rebuilt on, mm: finer than a printer shows is wasted time.
const MODEL_GRID: f64 = 0.08;

/// Struts (round rods `r` across) joining the islands of `meshes` into one: where two meshes'
/// vertices come within `snap` they are taken as joined, and all that `anchored` holds; each loose island is joined to the
/// nearest of the rest, nearest pairs first, each strut running a little into both.
fn struts(meshes: &[(&[[f64; 3]], &[[u32; 3]])], snap: f64, r: f64, anchored: &dyn Fn(&[f64; 3]) -> bool) -> Vec<(Vec<[f64; 3]>, Vec<[u32; 3]>)> {
    let points: Vec<[f64; 3]> = meshes.iter().flat_map(|m| m.0.iter().copied()).collect();
    let mut parent: Vec<usize> = (0..points.len()).collect();
    // what rests on the base or the stand is held by it: all one island
    let mut anchor: Option<usize> = None;
    for (i, p) in points.iter().enumerate() {
        if anchored(p) {
            match anchor {
                Some(a) => join(&mut parent, i, a),
                None => anchor = Some(i),
            }
        }
    }
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    fn join(p: &mut [usize], a: usize, b: usize) {
        let (a, b) = (root(p, a), root(p, b));
        if a != b {
            p[a] = b;
        }
    }
    let mut at = 0;
    for (v, t) in meshes {
        for tri in t.iter() {
            join(&mut parent, at + tri[0] as usize, at + tri[1] as usize);
            join(&mut parent, at + tri[1] as usize, at + tri[2] as usize);
        }
        at += v.len();
    }
    // across meshes (and seams): points within snap of each other
    let key = |p: &[f64; 3]| p.map(|c| (c / snap).floor() as i64);
    let mut cells: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, p) in points.iter().enumerate() {
        cells.entry(key(p)).or_default().push(i);
    }
    for (i, p) in points.iter().enumerate() {
        let k = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = cells.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                        for &j in list {
                            if j < i && dist2(points[i], points[j]) <= snap * snap {
                                join(&mut parent, i, j);
                            }
                        }
                    }
                }
            }
        }
    }
    // the islands, each as a sample of its points (enough to find where it comes nearest another)
    let mut islands: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for i in 0..points.len() {
        let r0 = root(&mut parent, i);
        islands.entry(r0).or_default().push(i);
    }
    // (a void inside the solid is an island facing inward: nothing to hold)
    let mut volume: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    let mut at = 0;
    for (v, t) in meshes {
        for tri in t.iter() {
            let (a, b, c) = (v[tri[0] as usize], v[tri[1] as usize], v[tri[2] as usize]);
            let six = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
            *volume.entry(root(&mut parent, at + tri[0] as usize)).or_default() += six;
        }
        at += v.len();
    }
    islands.retain(|r0, _| volume.get(r0).copied().unwrap_or(0.0) > 0.0 || anchor.is_some_and(|a| root(&mut parent, a) == *r0));
    if islands.len() < 2 {
        return Vec::new();
    }
    let mut islands: Vec<Vec<[f64; 3]>> = islands.into_values().map(|ix| {
        let step = (ix.len() / 1500).max(1);
        ix.iter().step_by(step).map(|&i| points[i]).collect()
    }).collect();
    islands.sort_by_key(|x| std::cmp::Reverse(x.len()));
    // nearest pairs first (a spanning tree of the islands by their nearest points)
    let n = islands.len();
    let mut pairs: Vec<(f64, usize, usize, [f64; 3], [f64; 3])> = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            let mut best = (f64::MAX, [0.0; 3], [0.0; 3]);
            for p in &islands[a] {
                for q in &islands[b] {
                    let d = dist2(*p, *q);
                    if d < best.0 {
                        best = (d, *p, *q);
                    }
                }
            }
            pairs.push((best.0, a, b, best.1, best.2));
        }
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut group: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    for (_, a, b, p, q) in pairs {
        let (ga, gb) = (root(&mut group, a), root(&mut group, b));
        if ga == gb {
            continue;
        }
        group[ga] = gb;
        out.push(rod_between(p, q, r));
    }
    out
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// A round rod `r` across from a to b, run on past each end by its own width (into what it joins).
fn rod_between(a: [f64; 3], b: [f64; 3], r: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = dist2(a, b).sqrt().max(1e-9);
    let u = d.map(|c| c / len);
    let (a, b) = ([a[0] - u[0] * 2.0 * r, a[1] - u[1] * 2.0 * r, a[2] - u[2] * 2.0 * r], [b[0] + u[0] * 2.0 * r, b[1] + u[1] * 2.0 * r, b[2] + u[2] * 2.0 * r]);
    // two axes square to it
    let other = if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let cross = |x: [f64; 3], y: [f64; 3]| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let e1 = { let c = cross(u, other); let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt(); c.map(|x| x / l) };
    let e2 = cross(u, e1);
    let n = 12u32;
    let mut v = vec![a, b];
    for i in 0..n {
        let t = TAU * i as f64 / n as f64;
        let o: [f64; 3] = std::array::from_fn(|k| r * (t.cos() * e1[k] + t.sin() * e2[k]));
        v.push([a[0] + o[0], a[1] + o[1], a[2] + o[2]]);
        v.push([b[0] + o[0], b[1] + o[1], b[2] + o[2]]);
    }
    let mut t = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (b0, t0, b1, t1) = (2 + 2 * i, 3 + 2 * i, 2 + 2 * j, 3 + 2 * j);
        t.push([0, b1, b0]);
        t.push([1, t0, t1]);
        t.push([b0, b1, t1]);
        t.push([b0, t1, t0]);
    }
    (v, t)
}

/// Whether a surface has edges on one triangle only (an open shell).
fn open(t: &[[u32; 3]]) -> bool {
    let mut count: std::collections::HashMap<(u32, u32), i32> = std::collections::HashMap::new();
    for tri in t {
        for e in 0..3 {
            let (a, b) = (tri[e], tri[(e + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    count.values().any(|&c| c == 1)
}

/// A round rod `r` across from z0 up to z1, on the Z axis.
fn rod(r: f64, z0: f64, z1: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let n = 24u32;
    let mut v = vec![[0.0, 0.0, z0], [0.0, 0.0, z1]];
    for i in 0..n {
        let a = TAU * i as f64 / n as f64;
        v.push([r * a.cos(), r * a.sin(), z0]);
        v.push([r * a.cos(), r * a.sin(), z1]);
    }
    let mut t = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (b0, t0, b1, t1) = (2 + 2 * i, 3 + 2 * i, 2 + 2 * j, 3 + 2 * j);
        t.push([0, b1, b0]);
        t.push([1, t0, t1]);
        t.push([b0, b1, t1]);
        t.push([b0, t1, t0]);
    }
    (v, t)
}

fn slot_help(slot: Slot) -> &'static str {
    match slot {
        Slot::Top => "Grown from the body itself: closed, printable, following it into any pose",
        Slot::Legs => "Trousers, breeches and plate leg armour are grown from the legs; skirts hang from the waist round the legs, wherever the pose puts them",
        Slot::Feet => "Shoes and boots grown from the feet, with a sole",
        Slot::Coat => "Worn over the shirt: coats, a robe and a jerkin (their tails hang from the waist) and plate, grown from the body",
        Slot::Hair => "Grown from the scalp; long hair hangs down the back, a ponytail or bun rides on the head. Not with another head in place of the body's own (it brings its own)",
        Slot::Beard => "Grown from the jaw and lip; a long beard hangs down the chest. Not with another head in place of the body's own",
        Slot::Hat => "Made round the head (or the head in its place): a crown, helms, a ball cap, a fedora, a top hat, a peaked hood; the plain hood is grown from the head and shoulders (the body's own head only) and tucks long hair, a ponytail or a bun in",
        Slot::Back => "A pack strapped to the back, a cape, or wings",
        Slot::Belt => "Worn at the hips, over the trousers and shirt",
        Slot::HipLeft | Slot::HipRight => "Hung at the belt line on that side",
        Slot::Gloves => "Gauntlets over both hands, in the hands' pose (a fist holding something or punching, otherwise open), with a cuff flaring up the forearm",
        Slot::HandLeft | Slot::HandRight => "Held in that hand, which closes into a solid fist round it (an empty hand is a solid open hand); a blade is held just under its guard; a shield stands along the forearm on the outside of the fist",
        _ => "",
    }
}

/// Millimetres per metre of the character at the chosen scale.
fn mm_per_metre(v: &Values) -> f64 {
    match v.s("scale") {
        "ratio" => 1000.0 / v.i("ratio").max(1) as f64,
        // life size, for fitting gear to a body (3DTools FigureBuilder)
        "full" => 1000.0,
        s => s.parse::<f64>().unwrap_or(32.0) / SCALE_EYE,
    }
}

/// A head scan from a mesh file, in the figures crate's frame (Y up, facing +Z) from 3DTools'
/// (Z up, facing -Y).
fn scan(path: &str) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>), String> {
    if path.is_empty() {
        return Err("pick the head scan's file".into());
    }
    let meshes = meshio::read_mesh(Path::new(path))?;
    let (mut v, mut t) = (Vec::new(), Vec::new());
    for m in meshes {
        let at = v.len() as u32;
        v.extend(m.vertices.iter().map(|p| [p[0], p[2], -p[1]]));
        t.extend(m.triangles.iter().map(|tr| tr.map(|i| i + at)));
    }
    Ok((v, t))
}

fn figure(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let k = mm_per_metre(v);
    let build = build_of(v)?;
    // nothing worn: merged exactly (with another head, if that can be done exactly; otherwise on a grid)
    let plain = build.wear.is_empty();
    let swapped = !matches!(build.head_swap, HeadSwap::Own);
    let f = figures::figure(&build)?;
    rest_of_figure(v, k, f, plain, swapped, build.height)
}

/// The body's own proportions from the settings (the stock body's, for a modular body).
fn shape_of(v: &Values, body: Body) -> figures::Shape {
    let mut s = figures::Shape::default();
    if body.family() != figures::Family::Base {
        return s;
    }
    for &(key, ..) in PROPORTIONS {
        if v.0.contains_key(key) {
            s.set(key, v.f(key) / 100.0);
        }
    }
    if v.0.get("bust_on").is_some_and(|x| x.as_bool() == Some(true)) {
        s.bust = Some(v.f("bust") / 100.0);
    }
    s
}

/// The figure the maker's settings describe.
fn build_of(v: &Values) -> Result<Build, String> {
    let k = mm_per_metre(v);
    let body = Body::from_id(v.s("body")).ok_or("unknown body")?;
    let head_swap = match v.s("head_swap") {
        _ if body.family() != figures::Family::Base => HeadSwap::Own,
        "own" => HeadSwap::Own,
        "scan" => {
            let (positions, triangles) = scan(v.s("head_file"))?;
            HeadSwap::Scan {
                positions, triangles, size: v.f("head_size") / 100.0, turn: v.f("head_turn"), tilt: v.f("head_tilt"), lift: v.f("head_lift") / 100.0,
                // (scans are in millimetres)
                true_size: v.b("head_true").then_some(0.001),
            }
        }
        id => HeadSwap::Item(id.to_string()),
    };
    let mut wear: Vec<(Slot, String)> = Vec::new();
    for slot in Slot::ALL {
        let offered = match slot {
            Slot::Head => false,
            Slot::Top | Slot::Legs | Slot::Feet | Slot::Coat | Slot::Hat | Slot::Hair | Slot::Beard | Slot::Belt | Slot::Gloves => body.family() == figures::Family::Base,
            _ => true,
        };
        let id = v.s(slot.id());
        if offered && id != "none" && !id.is_empty() {
            wear.push((slot, id.to_string()));
        }
    }
    for &(key, b, slot) in PIECES {
        if b == body.id() {
            wear.push((slot, v.s(key).to_string()));
        }
    }
    let build = Build {
        body,
        height: v.f("height") / 100.0,
        weight: v.f("weight"),
        muscle: v.f("muscle") / 100.0,
        shoulders: v.f("shoulders") / 100.0,
        hips: v.f("hips") / 100.0,
        head: v.f("head") / 100.0,
        hands: v.f("hands") / 100.0,
        pose: match STANDING.iter().find(|s| s.0 == v.s("pose")) {
            Some(&(_, _, arms_down)) => Pose::Standing { arms_down },
            None if v.s("pose") == "custom" => figures::custom::read(v.s("pose_data"))?.1,
            None => Pose::Animation { name: v.s("pose").to_string(), moment: v.f("moment") / 100.0 },
        },
        wear,
        head_swap,
        // the least wall, at the character's size
        thickness: v.f("wall") / k,
        // the models' facets rounded off
        smoothing: 1,
        shape: shape_of(v, body),
    };
    Ok(build)
}

/// The rig of the figure the settings describe, for the editor's pose editor (see
/// [`figures::rig`]); the animation moment its pose starts from (none: the rest pose); and, for a
/// standing figure, what it stands in (the editor opens on that pose, written as turns from the
/// rest pose, and its Reset goes back to it).
pub fn rig(values: &serde_json::Map<String, serde_json::Value>) -> Result<(figures::Rig, Option<(String, f64)>, Option<String>), String> {
    let mut kw = crate::coerce("figure", values)?;
    // (a head swap doesn't change the pose; a scan would need its file read)
    kw.insert("head_swap".into(), json!("own"));
    let mut build = build_of(&Values(kw))?;
    let mut standing = None;
    if let Pose::Standing { .. } = build.pose {
        standing = STANDING.iter().find(|s| Pose::Standing { arms_down: s.2 } == build.pose).map(|s| s.1.to_string()).or(Some("standing".into()));
        build.pose = figures::standing_as_custom(&build)?;
    }
    let from = match &build.pose {
        Pose::Custom { from, .. } => from.clone(),
        Pose::Animation { name, moment } => Some((name.clone(), *moment)),
        Pose::Standing { .. } => None,
    };
    Ok((figures::rig(&build)?, from, standing))
}

/// The bare body (with a scanned head, if it has one) rigged, as a .glb file; its triangles and joints.
pub fn glb(values: &serde_json::Map<String, serde_json::Value>) -> Result<(Vec<u8>, usize, usize), String> {
    let kw = crate::coerce("figure", values)?;
    let build = build_of(&Values(kw))?;
    let bytes = figures::rigged::glb(&build)?;
    let s = figures::glb::read(&bytes)?;
    Ok((bytes, s.triangles.len(), s.joints.len()))
}

/// The settings changed so the body gives a person's measurements (`want`: the tape's keys,
/// metres; see figures::fit), and how each came out: (key, wanted, got, reached, why not).
#[allow(clippy::type_complexity)]
pub fn fit(values: &serde_json::Map<String, serde_json::Value>, want: &[(String, f64)])
           -> Result<(serde_json::Map<String, serde_json::Value>, Vec<(String, f64, f64, bool, Option<String>)>), String> {
    let kw = crate::coerce("figure", values)?;
    let v = Values(kw.clone());
    let build = build_of(&v)?;
    let mut ranges: Vec<(&'static str, f64, f64)> = vec![("head", 0.8, 1.5), ("shoulders", 0.8, 1.25)];
    ranges.extend(PROPORTIONS.iter().map(|&(k, _, lo, hi, _)| (k, lo / 100.0, hi / 100.0)));
    let (b, report) = figures::fit(&build, want, &figures::FitLimits { ranges })?;
    let mut out = values.clone();
    out.insert("height".into(), json!(b.height * 100.0));
    out.insert("head".into(), json!(b.head * 100.0));
    out.insert("shoulders".into(), json!(b.shoulders * 100.0));
    for &(k, ..) in PROPORTIONS {
        if let Some(f) = b.shape.get(k) {
            out.insert(k.into(), json!(f * 100.0));
        }
    }
    Ok((out, report.into_iter().map(|r| (r.key, r.want, r.got, r.reached, r.why)).collect()))
}

/// The bare figure the settings describe, as it is posed, in millimetres (Z up, facing -Y, its
/// feet at Z 0), before it is made into a printable solid: quick (tens of milliseconds), for a
/// live view while settings change (3DTools FigureBuilder). Nothing it wears is included.
#[allow(clippy::type_complexity)]
pub fn preview(values: &serde_json::Map<String, serde_json::Value>) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>, Vec<(&'static str, f64)>, Vec<figures::tape::Entry>), String> {
    let mut kw = crate::coerce("figure", values)?;
    // only the body: what it wears is never shown here
    for slot in Slot::ALL {
        if slot != Slot::Head {
            kw.insert(slot.id().into(), json!("none"));
        }
    }
    let v = Values(kw);
    let k = mm_per_metre(&v);
    let build = build_of(&v)?;
    let f = figures::figure(&build)?;
    // the body's measurements (metres, life size) for the settings shown in centimetres
    let (mut measures, natural) = figures::measure(&build)?;
    // (and the model's own standing height, in its units: what a height that follows the
    // lengths is worked out from)
    measures.push(("natural", natural));
    // and a tailor's (the measurement sheet)
    let tape = figures::tape(&build)?;
    let mut pts: Vec<[f64; 3]> = f.positions.iter().map(|p| [p[0] * k, -p[2] * k, p[1] * k]).collect();
    let low = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    if low.is_finite() {
        for p in &mut pts {
            p[2] -= low;
        }
    }
    Ok((pts, f.triangles, measures, tape))
}

/// The figure made into printable parts, in millimetres, on its base. `plain`: the bare body.
#[allow(clippy::too_many_arguments)]
fn rest_of_figure(v: &Values, k: f64, f: figures::Figure, plain: bool, swapped: bool, height: f64) -> Result<Vec<Solid>, String> {
    let base = v.s("base").parse::<f64>().ok();
    let lift = base.map_or(0.0, |_| v.f("base_height") - SINK);
    // Z up, facing -Y (toward the default view)
    let place = |p: &[f64; 3]| [p[0] * k, -p[2] * k, p[1] * k + lift];
    let mut parts: Vec<(String, u32, Vec<[f64; 3]>, Vec<[u32; 3]>)> = vec![("Figure".into(), BODY_COLOUR, f.positions.iter().map(place).collect(), f.triangles)];
    // straps (a belt and what hangs off it) made at least the thinnest wall thick all round, so
    // they print whole however thin the model made them
    let mut least = vec![0.0];
    // (what is held in a hand: it stays whole where the fist closes round it, see below)
    let mut held = vec![false];
    for p in f.parts {
        held.push(matches!(p.slot, Slot::HandLeft | Slot::HandRight));
        // (the plain belt is made the wall thick already)
        least.push(if p.slot == Slot::Belt && p.name != "Plain belt" { v.f("wall") / 2.0 } else { 0.0 });
        parts.push((p.name, colour(p.slot), p.positions.iter().map(place).collect(), p.triangles));
    }
    let disc = base.map(|d| base_disc(d / 2.0, v.f("base_height")));
    // the bare body is merged exactly, as it can be
    if plain && (v.s("parts") == "one" || disc.is_none()) {
        let (mut verts, mut tris) = (Vec::new(), Vec::new());
        for (_, _, pv, pt) in parts.iter().cloned().chain(disc.clone().map(|(bv, bt)| (String::new(), 0, bv, bt))) {
            let at = verts.len() as u32;
            verts.extend(pv);
            tris.extend(pt.into_iter().map(|t| t.map(|i| i + at)));
        }
        match solid(&verts, &tris) {
            Ok((rv, rt)) => return Ok(vec![Solid::new(rv, rt, "Figure").colored(BODY_COLOUR)]),
            Err(left) if !swapped => return Err(format!("the figure could not be made into one solid ({left} triangles still cross or touch)")),
            // (another head that can't be joined exactly: on the grid below)
            Err(_) => {}
        }
    } else if plain {
        let (_, _, pv, pt) = parts.last().cloned().ok_or("no figure")?;
        match solid(&pv, &pt) {
            Ok((rv, rt)) => {
                let mut out = vec![Solid::new(rv, rt, "Figure").colored(BODY_COLOUR)];
                if let Some((bv, bt)) = disc {
                    out.push(Solid::new(bv, bt, "Base").colored(BASE_COLOUR));
                }
                return Ok(out);
            }
            Err(left) if !swapped => return Err(format!("the figure could not be made into one solid ({left} triangles still cross or touch)")),
            Err(_) => {}
        }
    }
    // a dressed figure: on one grid, each part where it is the outermost (the body under its
    // clothes, the clothes under what is worn and carried over them), so none passes through
    // another; or everything as one solid
    let (steps, smooth) = DETAIL.iter().find(|d| d.0 == v.s("detail")).map_or((300.0, 0.35), |d| (d.2, d.3));
    // and a quarter of the thinnest wall at most, so thin parts (a hood, a cape) span cells enough
    // to come out smooth
    // (and no finer than a few hundred cells over its height: a life-size figure would need billions)
    let grid = (height * k / steps).min(v.f("wall") / 4.0).clamp(0.02, 0.6).max(height * k / 700.0);
    if v.s("parts") == "one" {
        let mut all: Vec<(&[[f64; 3]], &[[u32; 3]])> = Vec::new();
        let mut thick: Vec<f64> = Vec::new();
        if let Some((bv, bt)) = &disc {
            all.push((bv, bt));
            thick.push(0.0);
        }
        all.extend(parts.iter().map(|(_, _, pv, pt)| (pv.as_slice(), pt.as_slice())));
        thick.extend(&least);
        // as one, thin parts are held up by what they are joined to: the grid need not follow them
        let one_grid = (height * k / steps).clamp(0.02, 0.6).max(height * k / 700.0);
        let (rv, rt) = crate::voxel::layered_thick(&all, &thick, one_grid, smooth, true).pop().unwrap_or_default();
        return Ok(vec![Solid::new(rv, rt, "Figure").colored(BODY_COLOUR)]);
    }
    // the bare body after what it wears: where anything worn passes into it, the body keeps its
    // shape (a hood or a collar must not cut into the face); what it wears covers it. What is held
    // after the body: whole where the fist closes round it (a sword's grip not cut in two by the
    // hand; the fist keeps a channel the grip fits in)
    let order: Vec<usize> = (1..parts.len()).filter(|&i| !held[i]).chain([0]).chain((1..parts.len()).filter(|&i| held[i])).collect();
    let surfaces: Vec<(&[[f64; 3]], &[[u32; 3]])> = order.iter().map(|&i| (parts[i].2.as_slice(), parts[i].3.as_slice())).collect();
    let thick: Vec<f64> = order.iter().map(|&i| least[i]).collect();
    let layered = crate::voxel::layered_thick(&surfaces, &thick, grid, smooth, false);
    let mut made = vec![Default::default(); parts.len()];
    for (&i, m) in order.iter().zip(layered) {
        made[i] = m;
    }
    let mut out = Vec::new();
    for ((name, rgb, _, _), (rv, rt)) in parts.iter().zip(made) {
        // an item wholly covered by others (a beard under a mask) has nothing left to show
        if !rt.is_empty() {
            out.push(Solid::new(rv, rt, name).colored(*rgb));
        }
    }
    // (a modular character in a space suit and helmet shows no skin: no body part)
    if out.is_empty() {
        return Err("the figure came out empty".into());
    }
    if let Some((bv, bt)) = disc {
        out.push(Solid::new(bv, bt, "Base").colored(BASE_COLOUR));
    }
    Ok(out)
}

/// How fine a dressed figure is rebuilt: (id, label, grid steps over its height, how far
/// simplifying may move the surface, in grid steps). Smooth: fewer, larger facets, softer shapes.
const DETAIL: &[(&str, &str, f64, f64)] = &[("fine", "Fine", 420.0, 0.15), ("normal", "Normal", 320.0, 0.2), ("smooth", "Smooth", 220.0, 0.35)];

/// A surface that may pass through itself merged into a valid solid. Posing leaves parts passing
/// through each other (and the feet through the base); where surfaces meet at a shallow angle
/// (thighs pressed together, a foot in the base) the exact merge, rounded back to floats, can
/// leave a few triangles crossing; the rounding falls elsewhere once every vertex is nudged a
/// fraction of a micron, so it is tried again so (the same nudges every time, so the same
/// settings give the same figure). Err: how many triangles still cross or touch.
fn solid(verts: &[[f64; 3]], tris: &[[u32; 3]]) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>), usize> {
    let mut left = 0;
    for attempt in 0..=NUDGES {
        let v: Vec<[f64; 3]> = if attempt == 0 { verts.to_vec() } else { nudged(verts, attempt) };
        let r = repair::repair(&v, tris, None, true, &mut |_| {});
        let d = check::diagnose(&r.vertices, &r.triangles, None);
        if d.valid() {
            return Ok((r.vertices, r.triangles));
        }
        left = d.self_intersections + d.touching;
    }
    Err(left)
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
    /// FigureBuilder's settings: the live view (the bare body before it is made solid) stands on
    /// Z 0 at its full height, and the printable body at full size is as tall.
    #[test]
    fn full_size_figures_are_life_size() {
        for (body, cm) in [("female", 160.5), ("mannequin", 190.0)] {
            let values = serde_json::Map::from_iter([
                ("body".to_string(), json!(body)), ("height".to_string(), json!(cm)), ("pose".to_string(), json!("a_pose")),
                ("scale".to_string(), json!("full")), ("base".to_string(), json!("none")), ("parts".to_string(), json!("one")),
            ]);
            let (v, _, _, _) = preview(&values).unwrap();
            let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
            assert!(lo.abs() < 1e-9, "{body}: feet at {lo} mm");
            assert!((hi - cm * 10.0).abs() < cm * 10.0 * 0.01, "{body}: {hi} mm tall in the view for {cm} cm");
            let made = crate::build("figure", &values, &crate::Inputs::default()).unwrap().0;
            assert_eq!(made.len(), 1);
            let (lo, hi) = made[0].v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
            assert!(((hi - lo) - cm * 10.0).abs() < cm * 10.0 * 0.01, "{body}: made {} mm tall for {cm} cm", hi - lo);
        }
    }

    /// A body with its own proportions (every setting moved, the bust set) is still made into
    /// one valid printable solid, on both bodies.
    #[test]
    fn proportions_make_a_valid_solid() {
        for body in ["male", "female"] {
            let mut values = serde_json::Map::from_iter([
                ("body".to_string(), json!(body)), ("pose".to_string(), json!("a_pose")), ("scale".to_string(), json!("32")),
                ("base".to_string(), json!("none")), ("parts".to_string(), json!("one")), ("bust_on".to_string(), json!(true)), ("bust".to_string(), json!(130)),
            ]);
            for (i, &(key, _, lo, hi, _)) in PROPORTIONS.iter().enumerate() {
                values.insert(key.into(), json!(if i % 2 == 0 { (100.0 + hi) / 2.0 } else { (100.0 + lo) / 2.0 }));
            }
            let made = crate::build("figure", &values, &crate::Inputs::default()).unwrap().0;
            assert_eq!(made.len(), 1, "{body}");
            assert!(check::diagnose(&made[0].v, &made[0].f, None).valid(), "{body}: not a valid solid");
        }
    }

    /// The pose editor opens a standing figure on its own pose (the A-pose, say), not an
    /// animation's.
    #[test]
    fn a_standing_figures_rig_is_its_pose() {
        let values = serde_json::Map::from_iter([("body".to_string(), json!("male")), ("pose".to_string(), json!("a_pose"))]);
        let (r, from, standing) = rig(&values).unwrap();
        assert_eq!(from, None);
        assert_eq!(standing.as_deref(), Some("A-pose"));
        let arm = r.names.iter().position(|n| n == "upperarm_l").unwrap();
        assert!((0..4).any(|i| (r.local[arm].1[i] - r.from[arm].1[i]).abs() > 1e-3), "the arm is turned from the rest pose");
    }

    use super::*;
    use serde_json::Map;

    /// A pose that folds a finger into itself, which the merge could not settle before the folds
    /// were opened.
    #[test]
    fn a_hard_pose_still_makes_a_valid_solid() {
        for base in ["25", "none"] {
            let v = Map::from_iter([("body".to_string(), json!("female")), ("pose".to_string(), json!("Zombie_Scratch")), ("base".to_string(), json!(base)), ("parts".to_string(), json!("one"))]);
            let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
            assert!(check::diagnose(&parts[0].v, &parts[0].f, None).valid(), "base {base}");
        }
    }

    /// A custom pose comes in as pose file text: it builds a valid solid (here an arm turned
    /// from a sword stance, holding a sword), the default one builds, and text that isn't a pose
    /// is an error, not a figure.
    #[test]
    fn a_custom_pose_makes_a_valid_solid() {
        let data = r#"{"format":"3dtools-pose","version":1,"name":"Raised","from":{"clip":"Sword_Idle","moment":0.5},"joints":{"upperarm_r":[0.3,0.0,0.4,0.866]}}"#;
        for pose_data in [Some(data), None] {
            let mut v = Map::from_iter([("pose".to_string(), json!("custom")), ("hand_right".to_string(), json!("sword")), ("parts".to_string(), json!("one"))]);
            if let Some(d) = pose_data {
                v.insert("pose_data".into(), json!(d));
            }
            let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
            let d = check::diagnose(&parts[0].v, &parts[0].f, None);
            assert!(d.valid(), "{pose_data:?}: {d:?}");
        }
        let v = Map::from_iter([("pose".to_string(), json!("custom")), ("pose_data".to_string(), json!("{}"))]);
        assert!(crate::build("figure", &v, &Inputs::default()).is_err());
    }

    #[test]
    fn a_figure_on_its_base_is_one_valid_solid_of_the_right_height() {
        let one = Map::from_iter([("parts".to_string(), json!("one"))]);
        let (parts, _) = crate::build("figure", &one, &Inputs::default()).unwrap();
        assert_eq!(parts.len(), 1);
        let s = &parts[0];
        let d = check::diagnose(&s.v, &s.f, None);
        assert!(d.valid(), "{d:?}");
        assert_eq!(d.shells, 1, "figure and base join");
        let top = s.v.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        // 175 cm at 32 mm scale (32 mm to the eyes of 1.68 m) on a 3 mm base, 0.4 mm sunk
        let want = 1.75 * 32.0 / 1.68 + 3.0 - 0.4;
        assert!((top - want).abs() < 0.05, "{top} vs {want}");
        // apart: the figure and its base, each its own colour
        let (parts, _) = crate::build("figure", &Map::new(), &Inputs::default()).unwrap();
        assert_eq!(parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Figure", "Base"]);
        assert!(parts[0].color.is_some() && parts[1].color.is_some() && parts[0].color != parts[1].color);
    }

    /// Dressed and equipped: every item its own valid solid in its own colour, the body too.
    #[test]
    fn a_dressed_figure_comes_apart_in_coloured_valid_parts() {
        let v = Map::from_iter([
            ("body", "female"), ("pose", "Sword_Idle"), ("top", "g_tunic"), ("legs", "g_trousers"), ("feet", "g_boots"),
            ("hair", "g_long"), ("hat", "g_hood"), ("belt", "ranger_belt"), ("hip_left", "pouch"), ("hand_right", "sword"), ("back", "cape"),
        ].map(|(k, v)| (k.to_string(), json!(v))));
        let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        // (the tunic and its skirts two parts; no hair: the hood tucks the long hair in and covers
        // the rest, so none of it shows)
        assert_eq!(parts.len(), 11, "{names:?}");
        // a colour per slot: the figure, eight slots, the base
        let mut colours: Vec<u32> = parts.iter().map(|p| p.color.unwrap()).collect();
        colours.sort();
        colours.dedup();
        assert_eq!(colours.len(), 10, "{names:?}");
        for p in &parts {
            let d = check::diagnose(&p.v, &p.f, None);
            assert!(d.valid() && p.volume6() > 0.0, "{}: {d:?}", p.name);
        }
    }

    /// Clothes grown from the body, on a mannequin (the packs' outfits do not fit one): each a
    /// whole valid solid, a coat's tails apart from it, nothing of the body poking through.
    #[test]
    fn grown_clothes_come_out_whole_on_a_mannequin() {
        let v = Map::from_iter([
            ("body", "mannequin"), ("pose", "Walk_Loop"), ("top", "g_long_shirt"), ("legs", "g_trousers"), ("feet", "g_tall_boots"), ("coat", "g_coat"),
        ].map(|(k, v)| (k.to_string(), json!(v))));
        let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Figure", "Tall boots", "Trousers", "Shirt, long sleeves", "Long coat", "Long coat skirts", "Base"]);
        for p in &parts {
            let d = check::diagnose(&p.v, &p.f, None);
            assert!(d.valid() && p.volume6() > 0.0, "{}: {d:?}", p.name);
            // whole: the coat, its tails, the trousers in one piece each
            if matches!(p.name.as_str(), "Long coat" | "Long coat skirts" | "Trousers") {
                assert_eq!(d.shells, 1, "{} in {} pieces", p.name, d.shells);
            }
        }
    }

    /// Hair comes out one piece: what hangs grown out of the scalp, not resting on it.
    #[test]
    fn grown_hair_comes_out_in_one_piece() {
        for hair in ["g_bob", "g_shoulder", "g_long", "g_ponytail"] {
            let v = Map::from_iter([("hair", hair), ("top", "g_shirt"), ("back", "cape")].map(|(k, v)| (k.to_string(), json!(v))));
            let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
            let p = parts.iter().find(|p| p.color == Some(colour(Slot::Hair))).unwrap_or_else(|| panic!("{hair}: no hair"));
            let d = check::diagnose(&p.v, &p.f, None);
            assert!(d.valid(), "{hair}: {d:?}");
            assert_eq!(d.shells, 1, "{hair} in {} pieces", d.shells);
        }
    }

    /// A blade held or worn at the hip comes out one piece: the fist does not cut the grip in two.
    #[test]
    fn blades_come_out_whole() {
        let v = Map::from_iter([("top", "g_shirt"), ("legs", "g_trousers"), ("hand_right", "sword"), ("hand_left", "dagger"), ("hip_left", "sword"), ("hip_right", "knife")]
            .map(|(k, v)| (k.to_string(), json!(v))));
        let (parts, _) = crate::build("figure", &v, &Inputs::default()).unwrap();
        for name in ["Sword", "Dagger", "Knife"] {
            let found: Vec<_> = parts.iter().filter(|p| p.name == name).collect();
            assert!(!found.is_empty(), "no {name}");
            for p in found {
                let d = check::diagnose(&p.v, &p.f, None);
                assert!(d.valid(), "{name}: {d:?}");
                assert_eq!(d.shells, 1, "{name} in {} pieces", d.shells);
            }
        }
    }
}

#[cfg(test)]
mod models {
    use super::*;
    use serde_json::{Map, Value};

    fn values(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), json!(v))).collect()
    }

    /// A model by colour, on a base that fits it: each colour a valid part, the base under it.
    #[test]
    fn a_model_comes_apart_by_colour_on_its_base() {
        let (parts, _) = crate::build("model", &values(&[("model", "mech_leela"), ("size", "40")]), &Inputs::default()).unwrap();
        assert!(parts.len() >= 3, "{:?}", parts.iter().map(|p| &p.name).collect::<Vec<_>>());
        for p in &parts {
            let d = check::diagnose(&p.v, &p.f, None);
            assert!(d.valid() && p.volume6() > 0.0, "{}: {d:?}", p.name);
        }
        let base = parts.iter().find(|p| p.name == "Base").expect("a base");
        let base_top = base.v.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let low = parts.iter().filter(|p| p.name != "Base").flat_map(|p| p.v.iter()).map(|p| p[2]).fold(f64::MAX, f64::min);
        assert!(low < base_top && low > 0.0, "stands in its base: {low} vs {base_top}");
    }

    /// A flyer as one solid: held up on its post, all one piece with the base.
    #[test]
    fn a_flyer_is_one_piece_on_its_post() {
        let (parts, _) = crate::build("model", &values(&[("model", "scifi_eye_drone"), ("parts", "one"), ("detail", "smooth")]), &Inputs::default()).unwrap();
        assert_eq!(parts.len(), 1);
        let p = &parts[0];
        assert!(check::diagnose(&p.v, &p.f, None).valid());
        assert_eq!(struts(&[(&p.v, &p.f)], 1e-6, 1.0, &|_| false).len(), 0, "one outward piece");
        let top = p.v.iter().map(|q| q[2]).fold(f64::MIN, f64::max);
        // 3 mm base, 20 mm post, a drone 1 m across at 32 mm scale
        assert!(top > 3.0 + 20.0 + 15.0, "{top}");
    }

    /// Loose pieces are joined: two cubes apart become one with a strut.
    #[test]
    fn loose_pieces_get_a_strut() {
        let cube = |o: f64| -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
            let v: Vec<[f64; 3]> = (0..8).map(|i| [o + (i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64]).collect();
            let t = vec![[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
            (v, t)
        };
        let (a, b) = (cube(0.0), cube(3.0));
        assert_eq!(struts(&[(&a.0, &a.1), (&b.0, &b.1)], 0.1, 0.2, &|_| false).len(), 1);
        // or none, both held by the ground
        assert_eq!(struts(&[(&a.0, &a.1), (&b.0, &b.1)], 0.1, 0.2, &|p| p[2] < 0.01).len(), 0);
    }

    /// Every model in its default pose makes valid parts (`cargo test --release -p makers --lib
    /// every_model -- --ignored --nocapture`, several minutes).
    #[test]
    #[ignore]
    fn every_model_makes_valid_parts() {
        for m in figures::models::list().unwrap() {
            let t0 = std::time::Instant::now();
            let (parts, _) = crate::build("model", &values(&[("model", &m.id)]), &Inputs::default()).unwrap_or_else(|e| panic!("{}: {e}", m.id));
            for p in &parts {
                let d = check::diagnose(&p.v, &p.f, None);
                assert!(d.valid() && p.volume6() > 0.0, "{} {}: {d:?}", m.id, p.name);
            }
            eprintln!("{} {:.1} s, {} parts", m.id, t0.elapsed().as_secs_f64(), parts.len());
        }
    }
}

#[cfg(test)]
mod dressed {
    use super::*;
    use serde_json::{Map, Value};

    fn values(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), json!(v))).collect()
    }

    /// Every item of every slot alone on a figure (the women's cut on a female body): each must
    /// come out a valid part (`cargo test --release -p makers --lib every_item -- --ignored
    /// --nocapture`, a few minutes).
    #[test]
    #[ignore]
    fn every_item_makes_valid_parts() {
        let mut bad = Vec::new();
        let mut cases: Vec<(String, String, String, String)> = Vec::new();
        for slot in Slot::ALL.into_iter().filter(|s| *s != Slot::Head) {
            for (id, label) in figures::wear::items(slot, figures::Family::Base) {
                for body in ["male", "female"] {
                    cases.push((body.into(), slot.id().into(), id.clone(), label.clone()));
                }
            }
        }
        for &(key, body, slot) in PIECES {
            let family = Body::from_id(body).unwrap().family();
            for (id, label) in figures::wear::items(slot, family) {
                cases.push((body.into(), key.into(), id, label));
            }
        }
        for (body, key, id, label) in cases {
            let t0 = std::time::Instant::now();
            let v = values(&[("body", &body), (&key, &id), ("base", "none")]);
            match crate::build("figure", &v, &Inputs::default()) {
                Ok((parts, _)) => {
                    let invalid: Vec<&str> = parts.iter().filter(|p| !check::diagnose(&p.v, &p.f, None).valid()).map(|p| p.name.as_str()).collect();
                    eprintln!("{:5.1} s {body:14} {key:10} {label:28} {} parts {invalid:?}", t0.elapsed().as_secs_f64(), parts.len());
                    if !invalid.is_empty() {
                        bad.push(format!("{body} {key} {id}: invalid {invalid:?}"));
                    }
                }
                Err(e) => bad.push(format!("{body} {key} {id}: {e}")),
            }
        }
        eprintln!("{} bad:
{}", bad.len(), bad.join("
"));
        assert!(bad.is_empty());
    }

    /// The figure maker's parts (or with maker=model, the model maker's) for MINI (key=value,...)
    /// as STL files in MINI_OUT, one per part.
    #[test]
    #[ignore]
    fn dump_parts() {
        let spec = std::env::var("MINI").unwrap_or_default();
        let dir = std::path::PathBuf::from(std::env::var("MINI_OUT").expect("MINI_OUT"));
        let _ = std::fs::create_dir_all(&dir);
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        let pairs: Vec<(String, String)> = spec.split(',').filter(|s| !s.is_empty()).map(|kv| { let (k, v) = kv.split_once('=').unwrap(); (k.to_string(), v.to_string()) }).collect();
        let v: serde_json::Map<String, serde_json::Value> = pairs.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        let t0 = std::time::Instant::now();
        // (maker=model for the Models menu's models)
        let maker = v.get("maker").and_then(|m| m.as_str()).unwrap_or("figure").to_string();
        let (parts, _) = crate::build(&maker, &v, &Inputs::default()).unwrap();
        eprintln!("{:.1} s", t0.elapsed().as_secs_f64());
        for (i, p) in parts.iter().enumerate() {
            let d = check::diagnose(&p.v, &p.f, None);
            let pieces = struts(&[(&p.v, &p.f)], 1e-6, 1.0, &|_| false).len() + 1;
            eprintln!("{} {} triangles, {} shells ({pieces} outward), valid {}", p.name, p.f.len(), d.shells, d.valid());
            let mut b = vec![0u8; 80];
            b.extend((p.f.len() as u32).to_le_bytes());
            for t in &p.f {
                b.extend([0u8; 12]);
                for &k in t {
                    for c in p.v[k as usize] {
                        b.extend((c as f32).to_le_bytes());
                    }
                }
                b.extend([0u8; 2]);
            }
            std::fs::write(dir.join(format!("{i:02}_{:06x}.stl", p.color.unwrap_or(0))), b).unwrap();
        }
    }

    /// How long each part's repair takes (`MINI=top=g_shirt,legs=g_trousers cargo test --release -p
    /// makers --lib part_timing -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn part_timing() {
        let spec = std::env::var("MINI").unwrap_or_else(|_| "top=g_shirt".into());
        let mut b = Build::default();
        for kv in spec.split(',') {
            let (k, v) = kv.split_once('=').unwrap();
            match k {
                "pose" => b.pose = Pose::Animation { name: v.into(), moment: 0.5 },
                "body" => b.body = Body::from_id(v).unwrap(),
                _ => b.wear.push((Slot::from_id(k).unwrap(), v.into())),
            }
        }
        b.thickness = 0.6 / (32.0 / SCALE_EYE);
        let t0 = std::time::Instant::now();
        let f = figures::figure(&b).unwrap();
        eprintln!("figure {:.2} s", t0.elapsed().as_secs_f64());
        let k = 32.0 / SCALE_EYE;
        let place = |p: &[f64; 3]| [p[0] * k, -p[2] * k, p[1] * k];
        let mut all = vec![("Figure".to_string(), f.positions.iter().map(place).collect::<Vec<_>>(), f.triangles.clone())];
        for p in &f.parts {
            all.push((p.name.clone(), p.positions.iter().map(place).collect(), p.triangles.clone()));
        }
        let h: f64 = std::env::var("VOXEL").ok().and_then(|s| s.parse().ok()).unwrap_or(0.08);
        for (name, v, t) in all {
            let t0 = std::time::Instant::now();
            let (rv, rt) = crate::voxel::solid(&v, &t, h);
            let t1 = t0.elapsed().as_secs_f64();
            let d = check::diagnose(&rv, &rt, None);
            eprintln!("{name:24} {:6} tris -> {:7}: {:.2} s, check {:.2} s, valid {} shells {}", t.len(), rt.len(), t1, t0.elapsed().as_secs_f64() - t1, d.valid(), d.shells);
            if !d.valid() {
                eprintln!("    {d:?}");
            }
        }
    }

    /// Dressed figures, timed (`cargo test --release -p makers --lib dressed -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn outfits_make_valid_parts() {
        let outfits: &[&[(&str, &str)]] = &[
            &[("top", "g_tunic"), ("legs", "g_trousers"), ("feet", "g_shoes"), ("hair", "g_long"), ("beard", "g_full_beard"), ("hat", "g_ballcap"), ("gloves", "gauntlets"), ("hand_right", "sword"), ("belt", "belt")],
            &[("pose", "Punch_Jab"), ("top", "g_shirt"), ("legs", "g_trousers"), ("feet", "g_boots"), ("gloves", "gauntlets")],
            &[("top", "g_shirt"), ("coat", "g_coat"), ("legs", "g_leg_plate"), ("feet", "g_boots"), ("hat", "g_crown"), ("hair", "g_short"), ("hand_left", "heater_shield"), ("hip_right", "pistol"), ("back", "adventurer_pack")],
            &[("body", "female"), ("pose", "Sword_Idle"), ("coat", "g_robe"), ("feet", "g_boots"), ("hat", "g_peaked_hood"), ("hair", "g_ponytail"), ("hand_right", "greatsword"), ("hand_left", "buckler"), ("back", "cape"), ("hip_left", "pouch")],
            &[("body", "mannequin_female"), ("pose", "Pistol_Aim_Neutral"), ("coat", "g_plate"), ("legs", "g_long_skirt"), ("feet", "g_tall_boots"), ("hair", "g_bun"), ("hat", "g_top_hat"), ("hand_right", "pistol"), ("back", "wings")],
            &[("head_swap", "suit"), ("top", "g_vest"), ("legs", "g_shorts"), ("feet", "g_shoes"), ("hat", "g_great_helm"), ("belt", "ranger_belt"), ("hand_left", "bow"), ("back", "bat_wings"), ("parts", "one")],
        ];
        let only: Option<usize> = std::env::var("OUTFIT").ok().and_then(|s| s.parse().ok());
        for (i, o) in outfits.iter().enumerate() {
            if only.is_some_and(|k| k != i) {
                continue;
            }
            let t0 = std::time::Instant::now();
            match crate::build("figure", &values(o), &Inputs::default()) {
                Ok((parts, _)) => {
                    let bad: Vec<&str> = parts.iter().filter(|p| !check::diagnose(&p.v, &p.f, None).valid()).map(|p| p.name.as_str()).collect();
                    eprintln!("{:.1} s, {} parts, invalid: {bad:?} -- {o:?}", t0.elapsed().as_secs_f64(), parts.len());
                }
                Err(e) => eprintln!("{:.1} s FAILED {e} -- {o:?}", t0.elapsed().as_secs_f64()),
            }
        }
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
            for (body, base) in [("male", "25"), ("male", "none"), ("female", "25"), ("female", "none"), ("mannequin", "25"), ("mannequin", "none"), ("mannequin_female", "25"), ("mannequin_female", "none")] {
                let v = Map::from_iter([("pose".to_string(), json!(id)), ("base".to_string(), json!(base)), ("body".to_string(), json!(body)), ("parts".to_string(), json!("one"))]);
                if let Err(e) = crate::build("figure", &v, &Inputs::default()) {
                    bad.push(format!("{id} {body} base {base}: {e}"));
                }
            }
        }
        eprintln!("{} failures:\n{}", bad.len(), bad.join("\n"));
    }
}



