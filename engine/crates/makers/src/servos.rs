//! Servos (the Modules menu): the 9 g micro servo (SG90 size) and the standard servo (MG996R /
//! S3003 size), each with a horn on its output shaft and the cut-out for mounting it through a
//! panel. Drawn from the published datasheet drawings (TowerPro / Luxorparts SG90, TowerPro
//! MG996R) as plain shapes: right where a design meets the servo (body, ears and their holes,
//! the shaft's place and height), not a replica. Clone servos vary a little: check yours.
//!
//! Coordinates: x along the servo, y across it, its underside at z = 0, the shaft end of the body
//! at x = 0. Everything is one layer stack, so overlapping pieces join exactly.

use std::f64::consts::PI;

use serde_json::json;

use crate::geom::{circle, minus, plus, rrect, shape, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::{Ring, Shape, Solid, P2};

struct Spec {
    name: &'static str,
    /// body length, width, height to the case's top
    l: f64,
    w: f64,
    top: f64,
    /// the shaft's distance from the body's end at x = 0
    shaft: f64,
    /// ears: overall length, underside and top heights, hole spacing along x, holes' y offsets
    /// from the middle, hole diameter
    ear_len: f64,
    ear: (f64, f64),
    hole_pitch: f64,
    hole_ys: &'static [f64],
    hole_d: f64,
    /// round towers on the case top: (x, radius, top)
    towers: &'static [(f64, f64, f64)],
    /// the output spline: diameter, teeth, top
    spline: (f64, usize, f64),
    /// where the cable leaves: the end (x = 0 or l) and the height range of its grommet
    cable_at_shaft_end: bool,
    cable_z: (f64, f64),
    /// the horn: hub radius and its underside, the arm plate's thickness, arm length (centre to
    /// the end's centre), the arm end's radius, the hole spacing and diameter, the screw hole
    hub: (f64, f64),
    plate: f64,
    arm: f64,
    end_r: f64,
    pitch: f64,
    arm_hole: f64,
    screw: f64,
}

/// TowerPro SG90 (and the many 9 g clones): 22.2 x 11.8 body, ears 32.2 long, 31 high over the horn.
const MICRO: Spec = Spec {
    name: "Micro servo (9 g)",
    l: 22.5,
    w: 11.8,
    top: 22.7,
    shaft: 5.9,
    ear_len: 32.2,
    ear: (13.4, 15.9),
    hole_pitch: 27.8,
    hole_ys: &[0.0],
    hole_d: 2.0,
    towers: &[(5.9, 5.6, 26.7), (13.2, 2.6, 26.7)],
    spline: (4.8, 21, 29.5),
    cable_at_shaft_end: false,
    cable_z: (1.5, 5.0),
    hub: (3.4, 27.0),
    plate: 1.5,
    arm: 14.0,
    end_r: 2.0,
    pitch: 2.0,
    arm_hole: 1.0,
    screw: 2.0,
};

/// TowerPro MG996R (the common standard size, as Futaba's S3003): 40.3 x 20 body, ears 53.6 long,
/// 47.6 high over the horn.
const STANDARD: Spec = Spec {
    name: "Standard servo",
    l: 40.3,
    w: 19.7,
    top: 36.6,
    shaft: 10.0,
    ear_len: 53.6,
    ear: (24.1, 26.6),
    hole_pitch: 48.0,
    hole_ys: &[-5.0, 5.0],
    hole_d: 4.4,
    towers: &[(10.0, 6.5, 38.6)],
    spline: (5.9, 25, 43.1),
    cable_at_shaft_end: true,
    cable_z: (2.0, 7.0),
    hub: (5.0, 39.1),
    plate: 2.5,
    arm: 18.0,
    end_r: 3.0,
    pitch: 3.0,
    arm_hole: 1.6,
    screw: 3.0,
};

fn params(s: &Spec) -> Vec<Param> {
    let horns: &[(&str, &str)] = &[("double", "Double arm"), ("single", "Single arm"), ("cross", "Cross"), ("disc", "Disc"), ("none", "None")];
    let arm_horn = json!({"horn": ["double", "single", "cross", "disc"]});
    vec![
        Param::flag("servo", "Servo", true).help("The servo itself, to place in your design"),
        Param::choice("horn", "Horn", "double", horns).help("A horn on the output shaft, as its own object (print it, or design around it)"),
        Param::num("arm", "Arm length", s.arm, 4.0, 60.0, 0.5).unit("mm").show(arm_horn.clone())
            .help("From the shaft to the middle of the arm's rounded end (the disc's radius to its outer holes)"),
        Param::num("arm_hole", "Arm holes", s.arm_hole, 0.0, 4.0, 0.1).unit("mm").show(arm_horn.clone())
            .help("Diameter of the holes along the arms; 0 for none"),
        Param::num("pitch", "Hole spacing", s.pitch, 1.0, 10.0, 0.5).unit("mm").show(arm_horn.clone()),
        Param::choice("bore", "Horn bore", "spline", &[("spline", "Splined"), ("round", "Round")]).show(arm_horn.clone())
            .help("Splined to fit the servo's output shaft (print it fine, with clearance), or a plain round hole"),
        Param::num("bore_clearance", "Bore clearance", 0.15, 0.0, 1.0, 0.05).unit("mm").show(arm_horn.clone())
            .help("Added to the bore's radius, so the printed horn slides on"),
        Param::flag("lay_flat", "Horn laid flat for printing", false).show(arm_horn)
            .help("Turn the horn over and stand it beside the servo, arms on the build plate"),
        Param::flag("cutouts", "Cut-out for a panel", false)
            .help("One more object, in the same place: subtract it from a panel the servo drops through, ears resting on top. Opens the body, the cable and the screw holes"),
        Param::num("clearance", "Clearance", 0.3, 0.0, 3.0, 0.1).unit("mm").show(json!({"cutouts": [true]}))
            .help("How much bigger than the body the opening is, all round"),
        Param::num("reach", "Cut-out reach", 10.0, 1.0, 50.0, 1.0).unit("mm").show(json!({"cutouts": [true]}))
            .help("How far below the ears the cut-out goes: at least through your panel"),
        Param::num("pilot", "Screw pilot holes", s.hole_d * 0.75, 0.0, 6.0, 0.1).unit("mm").show(json!({"cutouts": [true]}))
            .help("Holes under the ears' screw holes for the screws to tap into; 0 for none"),
    ]
}

pub fn makers() -> Vec<Maker> {
    vec![
        Maker::new("mod_servo_micro", "Micro servo (9 g)", "Servos",
            "The 9 g micro servo (SG90 size, 22.5 x 11.8 mm) with a horn and a panel cut-out, from TowerPro's and Luxorparts' datasheet drawings. Clones vary a little: check yours.",
            params(&MICRO), false, &[], |v, i| servo(&MICRO, v, i)).module(),
        Maker::new("mod_servo_std", "Standard servo", "Servos",
            "The standard-size servo (MG996R / S3003 size, 40.3 x 20 mm) with a horn and a panel cut-out, from TowerPro's datasheet drawing. Brands vary a little: check yours.",
            params(&STANDARD), false, &[], |v, i| servo(&STANDARD, v, i)).module(),
    ]
}

fn servo(s: &Spec, v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    if v.b("servo") {
        let mut m = body(s)?;
        m.name = s.name.to_string();
        out.push(m);
    }
    if v.s("horn") != "none" {
        let mut m = horn(s, v)?;
        if v.b("lay_flat") {
            // half a turn about x (faces keep their winding), then beside the servo on the plate
            let lo = m.v.iter().map(|p| -p[2]).fold(f64::INFINITY, f64::min);
            let dy = s.w / 2.0 + v.f("arm") + s.end_r + 5.0 + s.w / 2.0;
            m.v = m.v.iter().map(|p| [p[0], s.w - p[1] + dy, -p[2] - lo]).collect();
        }
        m.name = format!("{} horn", s.name);
        out.push(m);
    }
    if v.b("cutouts") {
        let mut m = cutout(s, v)?;
        m.name = format!("{} cut-out", s.name);
        out.push(m);
    }
    if out.is_empty() {
        return Err("choose at least one of the servo, a horn or its cut-out".into());
    }
    Ok(out)
}

/// The ears' screw holes: (x, y).
fn holes(s: &Spec) -> Vec<P2> {
    let (a, b) = (s.l / 2.0 - s.hole_pitch / 2.0, s.l / 2.0 + s.hole_pitch / 2.0);
    [a, b].iter().flat_map(|&x| s.hole_ys.iter().map(move |&y| [x, s.w / 2.0 + y])).collect()
}

fn rect(x0: f64, x1: f64, y0: f64, y1: f64) -> Ring {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The cable's grommet, standing out of the body's end.
fn grommet(s: &Spec, grow: f64) -> Ring {
    let (x0, x1) = if s.cable_at_shaft_end { (-2.5, 0.5) } else { (s.l - 0.5, s.l + 2.5) };
    let half = s.w * 0.22 + grow;
    rect(x0 - grow, x1 + grow, s.w / 2.0 - half, s.w / 2.0 + half)
}

fn body(s: &Spec) -> Result<Solid, String> {
    let (l, w) = (s.l, s.w);
    let mut layers: Vec<Layer> = vec![(0.0, s.top, vec![shape1(rrect(l, w, 0.6, l / 2.0, w / 2.0, None))])];
    // the ears, a little narrower than the body, each screw hole a slot open to the end
    let e = (s.ear_len - l) / 2.0;
    let ears = vec![shape1(rect(-e, l + e, 0.3, w - 0.3))];
    let r = s.hole_d / 2.0;
    let slots: Vec<Shape> = holes(s).iter().flat_map(|&[x, y]| {
        let end = if x < l / 2.0 { -e - 1.0 } else { l + e + 1.0 };
        [shape1(circle(r, x, y, None)), shape1(rect(x.min(end), x.max(end), y - r * 0.8, y + r * 0.8))]
    }).collect();
    layers.push((s.ear.0, s.ear.1, minus(&ears, &[&slots])));
    for &(x, r, z1) in s.towers {
        layers.push((s.top - 0.1, z1, vec![shape1(circle(r, x, w / 2.0, None))]));
    }
    let (d, teeth, z1) = s.spline;
    let tower = s.towers.iter().map(|t| t.2).fold(s.top, f64::max);
    layers.push((tower - 0.1, z1, vec![shape1(spline(d / 2.0, teeth, s.shaft, w / 2.0, 0.0))]));
    let (c0, c1) = s.cable_z;
    layers.push((c0, c1, vec![shape1(grommet(s, 0.0))]));
    stack(&layers, "")
}

/// A splined shaft (or bore, grown by `grow`): `teeth` small triangular teeth around radius r.
fn spline(r: f64, teeth: usize, cx: f64, cy: f64, grow: f64) -> Ring {
    let depth = (r * 0.12).max(0.25);
    (0..2 * teeth).map(|k| {
        let a = PI * k as f64 / teeth as f64;
        let rr = if k % 2 == 0 { r } else { r - depth } + grow;
        [cx + rr * a.cos(), cy + rr * a.sin()]
    }).collect()
}

/// The convex hull of a ring of points, anticlockwise.
fn hull(mut p: Vec<P2>) -> Ring {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: P2, a: P2, b: P2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<P2> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let pts: Vec<P2> = if pass == 0 { p.clone() } else { p.iter().rev().cloned().collect() };
        for q in pts {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 1e-12 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

fn horn(s: &Spec, v: &Values) -> Result<Solid, String> {
    let kind = v.s("horn");
    let (cx, cy) = (s.shaft, s.w / 2.0);
    let (hub_r, hub_z) = s.hub;
    let arm = v.f("arm");
    let (d, teeth, z1) = s.spline;
    let plate0 = z1 + 0.5;
    if hub_r * 2.0 <= d + 1.0 {
        return Err("the horn's hub is too small for the shaft".into());
    }
    // the arm plate: arms (each the hull of the hub and its rounded end) or a disc
    let arms: Vec<(f64, f64)> = match kind {
        "single" => vec![(0.0, arm)],
        "double" => vec![(0.0, arm), (PI, arm)],
        "cross" => vec![(0.0, arm), (PI, arm), (PI / 2.0, arm * 0.7), (-PI / 2.0, arm * 0.7)],
        _ => vec![],
    };
    let hub = circle(hub_r, cx, cy, None);
    let mut plate: Vec<Shape> = if kind == "disc" {
        vec![shape1(circle(arm + s.end_r, cx, cy, None))]
    } else {
        let pieces: Vec<Shape> = arms.iter().map(|&(a, len)| {
            let mut pts = hub.clone();
            let end_r = if len >= arm { s.end_r } else { s.end_r * 0.85 };
            pts.extend(circle(end_r, cx + len * a.cos(), cy + len * a.sin(), None));
            shape1(hull(pts))
        }).collect();
        plus(&[&pieces])
    };
    // holes along each arm (on a disc, four ways round at each radius), and the screw's hole
    let hd = v.f("arm_hole");
    let mut cuts = vec![shape1(circle(s.screw / 2.0 + 0.1, cx, cy, None))];
    if hd > 0.0 {
        let p = v.f("pitch");
        let dirs: Vec<(f64, f64)> = if kind == "disc" { (0..4).map(|k| (PI / 2.0 * k as f64, arm)).collect() } else { arms.clone() };
        for (a, len) in dirs {
            let mut rr = len;
            while rr > hub_r + hd / 2.0 + 0.6 {
                cuts.push(shape1(circle(hd / 2.0, cx + rr * a.cos(), cy + rr * a.sin(), Some(16))));
                rr -= p;
            }
        }
    }
    plate = minus(&plate, &[&cuts]);
    let bore = if v.s("bore") == "round" {
        circle(d / 2.0 + v.f("bore_clearance"), cx, cy, None)
    } else {
        spline(d / 2.0, teeth, cx, cy, v.f("bore_clearance"))
    };
    let layers: Vec<Layer> = vec![
        (hub_z, plate0, vec![shape(hub.clone(), vec![bore])]),
        (plate0, plate0 + s.plate, plate),
    ];
    stack(&layers, "")
}

fn cutout(s: &Spec, v: &Values) -> Result<Solid, String> {
    let (c, reach) = (v.f("clearance"), v.f("reach"));
    let (z0, z1) = (s.ear.0 - reach, s.ear.0 + 0.5);
    let opening = vec![shape1(rrect(s.l + 2.0 * c, s.w + 2.0 * c, 0.6 + c, s.l / 2.0, s.w / 2.0, None)), shape1(grommet(s, c))];
    let mut layers: Vec<Layer> = vec![(z0, z1, plus(&[&opening]))];
    let pilot = v.f("pilot");
    if pilot > 0.0 {
        let posts: Vec<Shape> = holes(s).iter().map(|&[x, y]| shape1(circle(pilot / 2.0, x, y, Some(24)))).collect();
        layers.push((z0, z1, posts));
    }
    stack(&layers, "")
}
