//! Machines (their own menu): gears, capstan drives and cycloidal drives, made to print.
//!
//! Gears are involute (forms::gears), straight, helical or herringbone, made one at a time or as
//! a meshing pair from a ratio. Every tooth is checked against the nozzle: wide enough at the
//! pitch circle for three lines, a tip no narrower than one; too small, and the error says which
//! module would print. Modules are transverse (measured across the gear's face), so a helical or
//! herringbone pair sits module x (z1 + z2) / 2 apart like a straight one.

use std::f64::consts::PI;

use serde_json::json;

use crate::boolean::boolean;
use crate::geom::{circle, shape, shape1};
use crate::motors::{onto_x, onto_y};
use crate::{Inputs, Maker, Param, Values};
use arrange::Op;
use forms::gears::{bevel_gear, gear, Bevel};
use forms::layers::stack;
use forms::{Ring, Solid};

/// Fewest teeth offered: below this an involute tooth is badly undercut.
const MIN_TEETH: i64 = 8;

// --- printability ----------------------------------------------------------------------------

/// The tooth's width at the pitch circle and at its tip (mm), as forms::gears draws it.
fn tooth_widths(m: f64, z: f64, pressure_angle: f64, backlash: f64) -> (f64, f64) {
    let a = pressure_angle.to_radians();
    let r = m * z / 2.0;
    let (rb, ra) = (r * a.cos(), r + m);
    let inv = |x: f64| x.tan() - x;
    let psi = (PI * m / 2.0 - backlash) / (2.0 * r);
    let aa = (rb / ra).acos();
    let tip_half = psi + inv(a) - inv(aa);
    (PI * m / 2.0 - backlash, 2.0 * ra * tip_half)
}

fn prints(m: f64, z: f64, pa: f64, backlash: f64, nozzle: f64) -> bool {
    let (pitch, tip) = tooth_widths(m, z, pa, backlash);
    pitch >= 3.0 * nozzle && tip >= nozzle
}

/// The smallest module (0.05 steps) whose teeth print with this nozzle.
fn min_module(z: f64, pa: f64, backlash: f64, nozzle: f64) -> f64 {
    let mut m = 0.2;
    while m < 20.0 && !prints(m, z, pa, backlash, nozzle) {
        m += 0.05;
    }
    (m * 100.0).round() / 100.0
}

fn check(m: f64, z: i64, pa: f64, backlash: f64, nozzle: f64, which: &str) -> Result<(), String> {
    if z < MIN_TEETH {
        return Err(format!("{which} needs at least {MIN_TEETH} teeth"));
    }
    if !prints(m, z as f64, pa, backlash, nozzle) {
        let (pitch, tip) = tooth_widths(m, z as f64, pa, backlash);
        return Err(format!(
            "{which}'s teeth are too small to print with a {nozzle} mm nozzle ({pitch:.2} mm thick, {tip:.2} mm at the tip): use module {} or more",
            min_module(z as f64, pa, backlash, nozzle)
        ));
    }
    Ok(())
}

// --- bores and hubs --------------------------------------------------------------------------

fn bore_ring(shape_: &str, d: f64) -> Ring {
    let r = d / 2.0;
    match shape_ {
        // a D flat: 0.9 of the diameter across the flat, as on a NEMA 17's 5 mm shaft
        "d" => circle(r, 0.0, 0.0, None).into_iter().map(|p| [p[0], p[1].min(r * 0.8)]).collect(),
        "hex" => (0..6).map(|k| {
            let a = PI / 3.0 * k as f64;
            let rc = r / (PI / 6.0).cos();
            [rc * a.cos(), rc * a.sin()]
        }).collect(),
        _ => circle(r, 0.0, 0.0, None),
    }
}

/// The hub a set screw gets when none was asked for (mm).
const SCREW_HUB: f64 = 6.0;

fn bore_params(label: &'static str, keys: [&'static str; 4]) -> Vec<Param> {
    vec![
        Param::num(keys[0], label, 5.0, 0.0, 60.0, 0.1).unit("mm").help("0 for none; across the flats for a hexagon"),
        Param::choice(keys[1], "Bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")])
            .help("D: a flat for a motor shaft like a NEMA 17's. Hexagon: for a hex shaft or a captive nut"),
        Param::num(keys[2], "Hub height", 0.0, 0.0, 40.0, 0.5).unit("mm").help("A collar on one face, for a set screw; 0 for none"),
        Param::flag(keys[3], "Set screw (M3)", false).help("A radial hole through the hub for an M3 set screw (with hub height 0, a 6 mm hub is added for it)"),
    ]
}

/// An M3 set screw's hole across a hub at height z, from the axis out past radius r: hexagonal,
/// 2.6 mm across the flats for the screw to thread into (and flat faces meet a round bore
/// cleanly, where two round holes crossing leave faces touching), aimed at a D bore's flat.
fn set_screw_hole(z: f64, r: f64, bore_shape: &str) -> Result<Solid, String> {
    let rc = 1.3 / (PI / 6.0).cos();
    let hex: Ring = (0..6).map(|k| {
        // turned off the axes, so no corner runs along a D flat's edge or a 3-4-5 point of a bore
        let a = PI / 3.0 * k as f64 + 10f64.to_radians();
        [rc * a.cos(), z + rc * a.sin()]
    }).collect();
    let mut h = onto_x(stack(&[(0.0, r + 1.0, vec![shape1(hex)])], "")?);
    if bore_shape == "d" {
        // the flat faces +y
        h.v.iter_mut().for_each(|p| *p = [-p[1], p[0], p[2]]);
    }
    Ok(h)
}

/// A hub's outline: round, with a flat where a set screw comes out (+x, or +y on a D bore) for
/// the screw's head to seat on and its hole to leave through a plane.
fn collar_ring(r: f64, bore_shape: &str, set_screw: bool) -> Ring {
    let c = circle(r, 0.0, 0.0, None);
    if !set_screw {
        return c;
    }
    let f = r * 0.9;
    if bore_shape == "d" {
        c.into_iter().map(|p| [p[0], p[1].min(f)]).collect()
    } else {
        c.into_iter().map(|p| [p[0].min(f), p[1]]).collect()
    }
}

/// A gear with its bore, and a hub on top with an optional set-screw hole.
#[allow(clippy::too_many_arguments)]
fn make_gear(m: f64, z: i64, thickness: f64, pa: f64, helix: f64, herringbone: bool, backlash: f64, phase: f64,
             bore: f64, bore_shape: &str, hub: f64, set_screw: bool, at: [f64; 2]) -> Result<Solid, String> {
    let root = m * z as f64 / 2.0 - 1.25 * m;
    let holes = if bore > 0.0 { vec![bore_ring(bore_shape, bore)] } else { vec![] };
    if bore > 0.0 && bore / 2.0 / if bore_shape == "hex" { (PI / 6.0).cos() } else { 1.0 } > root - 1.0 {
        return Err("the bore is too big for this gear".into());
    }
    let hub = if set_screw && hub <= 0.0 { SCREW_HUB } else { hub };
    if hub <= 0.0 {
        let g = gear(m, z, thickness, &holes, pa, helix, herringbone, backlash, phase)?;
        return Ok(placed_at(g, at));
    }
    // with a hub: the gear and a solid collar joined, then one bore cut through both (two bores
    // meeting face to face leave touching walls) with the set screw's hole
    let hub_r = (bore / 2.0 + 4.0).max(bore * 0.9).min(root - 0.5);
    if hub_r <= bore / 2.0 + 1.0 {
        return Err("no room for a hub between the bore and the teeth".into());
    }
    if set_screw && hub < 3.6 {
        return Err("the hub must be at least 3.6 mm tall for an M3 set screw".into());
    }
    let g = gear(m, z, thickness, &[], pa, helix, herringbone, backlash, phase)?;
    let collar = stack(&[(thickness - 0.05, thickness + hub, vec![shape1(collar_ring(hub_r, bore_shape, set_screw))])], "")?;
    let mut g = boolean(&[g], &[collar], Op::Union, true, "")?;
    let mut cuts = Vec::new();
    if bore > 0.0 {
        cuts.push(stack(&[(-1.0, thickness + hub + 1.0, vec![shape1(holes[0].clone())])], "")?);
    }
    if set_screw {
        cuts.push(set_screw_hole(thickness + hub / 2.0, hub_r, bore_shape)?);
    }
    if !cuts.is_empty() {
        g = boolean(&[g], &cuts, Op::Subtract, true, "")?;
    }
    Ok(placed_at(g, at))
}

fn placed_at(mut g: Solid, at: [f64; 2]) -> Solid {
    g.v.iter_mut().for_each(|p| {
        p[0] += at[0];
        p[1] += at[1];
    });
    g
}

fn gear_kind(v: &Values) -> (f64, bool) {
    match v.s("kind") {
        "helical" => (v.f("helix"), false),
        "herringbone" => (v.f("helix"), true),
        _ => (0.0, false),
    }
}

fn common_params() -> Vec<Param> {
    vec![
        Param::choice("kind", "Teeth", "spur", &[("spur", "Straight (spur)"), ("helical", "Helical"), ("herringbone", "Herringbone")])
            .help("Helical and herringbone teeth run quieter and smoother; herringbone cancels the sideways push, so it needs no thrust bearing"),
        Param::num("helix", "Helix angle", 25.0, 5.0, 45.0, 1.0).unit("°").show(json!({"kind": ["helical", "herringbone"]})),
        Param::num("thickness", "Thickness", 8.0, 1.0, 100.0, 0.5).unit("mm"),
        Param::num("pressure_angle", "Pressure angle", 20.0, 14.5, 30.0, 0.5).unit("°").help("20° is standard; 25° gives stronger, stubbier teeth"),
        Param::num("backlash", "Backlash", 0.15, 0.0, 1.0, 0.05).unit("mm").help("Play between meshing teeth, taken off each tooth's width: more for a looser printed fit"),
        Param::num("nozzle", "Nozzle", 0.4, 0.1, 1.2, 0.05).unit("mm").help("Teeth are kept wide enough to print with it: three lines at the pitch circle, one at the tip"),
    ]
}

pub fn makers() -> Vec<Maker> {
    let mut single = vec![
        Param::num("module", "Module", 1.5, 0.3, 10.0, 0.05).unit("mm").help("Tooth size: the pitch diameter is module x teeth. Gears mesh only with the same module"),
        Param::num("teeth", "Teeth", 20.0, MIN_TEETH as f64, 400.0, 1.0),
    ];
    single.extend(common_params());
    single.push(Param::flag("left", "Left-handed", false).show(json!({"kind": ["helical", "herringbone"]}))
        .help("Helical gears that mesh have opposite hands"));
    single.extend(bore_params("Bore", ["bore", "bore_shape", "hub", "set_screw"]));

    let mut pair = vec![
        Param::choice("mode", "Set by", "teeth", &[("teeth", "Ratio and pinion teeth"), ("distance", "Ratio and shaft distance")])
            .help("Teeth: you choose the module and the pinion's teeth. Distance: the largest printable teeth that fit the shafts' spacing are worked out for you"),
        Param::num("ratio", "Ratio", 3.0, 0.1, 20.0, 0.01).help("Gear turns per pinion turn are 1 / ratio: 3 makes the gear three times the pinion's teeth"),
        Param::num("pinion_teeth", "Pinion teeth", 12.0, MIN_TEETH as f64, 200.0, 1.0).show(json!({"mode": ["teeth"]})),
        Param::num("module", "Module", 1.5, 0.3, 10.0, 0.05).unit("mm").show(json!({"mode": ["teeth"]})),
        Param::num("distance", "Shaft distance", 40.0, 5.0, 500.0, 0.5).unit("mm").show(json!({"mode": ["distance"]}))
            .help("Centre to centre"),
    ];
    pair.extend(common_params());
    pair.extend(bore_params("Pinion bore", ["bore", "bore_shape", "hub", "set_screw"]));
    pair.push(Param::num("gear_bore", "Gear bore", 8.0, 0.0, 100.0, 0.1).unit("mm").help("0 for none"));
    pair.push(Param::choice("gear_bore_shape", "Gear bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]));

    vec![
        Maker::new("gear", "Gear", "Gears",
            "One involute gear: straight, helical or herringbone, with a bore (round, D or hex) and an optional hub with a set screw. Teeth are kept printable for your nozzle.",
            single, false, &[], gear_one).machine(),
        Maker::new("gear_pair", "Gear pair", "Gears",
            "Two meshing gears from a ratio: set the pinion's teeth and module, or just the distance between the shafts. Placed meshed, the pinion at the origin; their names give the teeth, the exact ratio and the spacing.",
            pair, false, &[], gear_pair).machine(),
        Maker::new("bevel_pair", "Bevel gears", "Gears",
            "Two straight bevel gears turning the drive through 90°, from a ratio (1 for a pair of mitre gears): set the pinion's teeth, the module at the outer end and the face width. Teeth are kept printable at their narrow inner end. Placed meshed, the gear flat at the origin and the pinion lying on its side; lay the pinion on its back to print.",
            {
                let mut p = vec![
                    Param::num("ratio", "Ratio", 2.0, 1.0, 6.0, 0.01).help("Gear turns per pinion turn are 1 / ratio; 1 makes two identical mitre gears"),
                    Param::num("pinion_teeth", "Pinion teeth", 14.0, MIN_TEETH as f64, 100.0, 1.0),
                    Param::num("module", "Module", 1.5, 0.3, 10.0, 0.05).unit("mm").help("At the outer end of the teeth: they shrink toward the apex"),
                    Param::num("face", "Face width", 7.0, 1.0, 60.0, 0.5).unit("mm").help("The teeth's length along the cone: at most a third of the way to the apex"),
                ];
                p.extend(common_params().into_iter().filter(|q| matches!(q.key, "pressure_angle" | "backlash" | "nozzle")));
                p.extend(bore_params("Pinion bore", ["bore", "bore_shape", "hub", "set_screw"]));
                p.push(Param::num("gear_bore", "Gear bore", 8.0, 0.0, 100.0, 0.1).unit("mm").help("0 for none"));
                p.push(Param::choice("gear_bore_shape", "Gear bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]));
                p
            },
            false, &[], bevel_pair).machine(),
    ].into_iter().chain(capstan_makers()).chain(cycloid_makers()).collect()
}

fn gear_one(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (m, z) = (v.f("module"), v.f("teeth").round() as i64);
    let (pa, backlash, nozzle) = (v.f("pressure_angle"), v.f("backlash"), v.f("nozzle"));
    check(m, z, pa, backlash, nozzle, "the gear")?;
    let (mut helix, herring) = gear_kind(v);
    if v.b("left") {
        helix = -helix;
    }
    let mut g = make_gear(m, z, v.f("thickness"), pa, helix, herring, backlash, 0.0, v.f("bore"), v.s("bore_shape"), v.f("hub"), v.b("set_screw"), [0.0, 0.0])?;
    g.name = format!("Gear {z}T m{} ({} mm pitch)", trim(m), trim(m * z as f64));
    Ok(vec![g])
}

fn trim(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Whole tooth counts and the module for a pair set by its shafts' distance: the ratio as near as
/// can be, then the largest teeth that print.
fn by_distance(a: f64, ratio: f64, pa: f64, backlash: f64, nozzle: f64) -> Result<(i64, i64, f64), String> {
    let mut best: Option<(f64, i64, i64, f64)> = None;
    for z1 in MIN_TEETH..=400 {
        let z2 = (ratio * z1 as f64).round() as i64;
        if z2 < MIN_TEETH {
            continue;
        }
        let m = 2.0 * a / (z1 + z2) as f64;
        if !(prints(m, z1 as f64, pa, backlash, nozzle) && prints(m, z2 as f64, pa, backlash, nozzle)) {
            break;   // more teeth only makes them smaller
        }
        let err = (z2 as f64 / z1 as f64 - ratio).abs() / ratio;
        // a meaningfully closer ratio wins; otherwise keep the bigger (earlier) teeth
        if best.is_none_or(|b| err < b.0 - 1e-4) {
            best = Some((err, z1, z2, m));
        }
    }
    best.map(|b| (b.1, b.2, b.3)).ok_or_else(|| {
        format!("no printable gears fit {} mm apart at this ratio with a {nozzle} mm nozzle: move the shafts further apart or lower the ratio", trim(a))
    })
}

fn gear_pair(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (pa, backlash, nozzle, ratio) = (v.f("pressure_angle"), v.f("backlash"), v.f("nozzle"), v.f("ratio"));
    let (z1, z2, m) = if v.s("mode") == "distance" {
        by_distance(v.f("distance"), ratio, pa, backlash, nozzle)?
    } else {
        let z1 = v.f("pinion_teeth").round() as i64;
        (z1, (ratio * z1 as f64).round() as i64, v.f("module"))
    };
    check(m, z1, pa, backlash, nozzle, "the pinion")?;
    check(m, z2, pa, backlash, nozzle, "the gear")?;
    let a = m * (z1 + z2) as f64 / 2.0;
    let (helix, herring) = gear_kind(v);
    let t = v.f("thickness");
    // the pinion's tooth faces +x; the gear, across at (a, 0), shows it a gap
    let phase = if z2 % 2 == 0 { 180.0 / z2 as f64 } else { 0.0 };
    let mut p = make_gear(m, z1, t, pa, helix, herring, backlash, 0.0, v.f("bore"), v.s("bore_shape"), v.f("hub"), v.b("set_screw"), [0.0, 0.0])?;
    let mut g = make_gear(m, z2, t, pa, -helix, herring, backlash, phase, v.f("gear_bore"), v.s("gear_bore_shape"), 0.0, false, [a, 0.0])?;
    let exact = z2 as f64 / z1 as f64;
    p.name = format!("Pinion {z1}T m{}", trim(m));
    g.name = format!("Gear {z2}T m{} ({}:1, {} mm apart)", trim(m), trim(exact), trim(a));
    Ok(vec![p, g])
}

// --- bevel gears ------------------------------------------------------------------------------

/// A bevel gear's checks: whole teeth, a face no longer than a third of the cone distance (the
/// usual limit), and teeth that still print at the narrow inner end, where they are smallest.
#[allow(clippy::too_many_arguments)]
fn bevel_check(m: f64, z: i64, mate: i64, face: f64, pa: f64, backlash: f64, nozzle: f64, max_m: f64, which: &str) -> Result<(), String> {
    if z < MIN_TEETH {
        return Err(format!("{which} needs at least {MIN_TEETH} teeth"));
    }
    let zf = z as f64;
    let cone = |m: f64| m / 2.0 * zf.hypot(mate as f64);
    if face > cone(m) / 3.0 + 1e-9 {
        return Err(format!("the face is too wide: at most a third of the cone distance, {} mm for these gears", trim(cone(m) / 3.0)));
    }
    // the inner end is the virtual spur gear (teeth / cos(delta)) scaled down, backlash and all
    let zv = zf / zf.atan2(mate as f64).cos();
    let toe = |m: f64| {
        let k = 1.0 - face / cone(m);
        (m * k, backlash * k)
    };
    let (mt, bt) = toe(m);
    if !prints(mt, zv, pa, bt, nozzle) {
        let (pitch, tip) = tooth_widths(mt, zv, pa, bt);
        let mut need = None;
        let mut x = m;
        while x < max_m - 1e-9 {
            x = (x + 0.05).min(max_m);
            let (a, b) = toe(x);
            if prints(a, zv, pa, b, nozzle) {
                need = Some(x);
                break;
            }
        }
        let advice = match need {
            Some(x) => format!("use module {} or more, or a narrower face", trim((x * 100.0).round() / 100.0)),
            None => "use a narrower face, more teeth or a finer nozzle".to_string(),
        };
        return Err(format!(
            "{which}'s teeth are too small to print at their inner end with a {nozzle} mm nozzle ({pitch:.2} mm thick, {tip:.2} mm at the tip): {advice}"
        ));
    }
    Ok(())
}

/// A bevel gear standing on z = 0 with its bore and, under its back, an optional collar of `hub`
/// mm with an M3 set screw: one bore cut through both. Heights in the result include the collar.
#[allow(clippy::too_many_arguments)]
fn make_bevel(m: f64, z: i64, mate: i64, face: f64, pa: f64, backlash: f64, phase: f64,
              bore: f64, bore_shape: &str, hub: f64, set_screw: bool) -> Result<Bevel, String> {
    let mut b = bevel_gear(m, z, mate, face, 2.0, pa, backlash, phase)?;
    let reach = bore / 2.0 / if bore_shape == "hex" { (PI / 6.0).cos() } else { 1.0 };
    if bore > 0.0 && reach > b.toe_root - 1.0 {
        return Err("the bore is too big for this bevel gear: more teeth or a bigger module".into());
    }
    let mut g = b.solid.clone();
    let mut cuts = Vec::new();
    let hub = if set_screw && hub <= 0.0 { SCREW_HUB } else { hub.max(0.0) };
    if hub > 0.0 {
        if set_screw && hub < 3.6 {
            return Err("the collar must be at least 3.6 mm long for an M3 set screw".into());
        }
        let hub_r = (reach + 4.0).max(bore * 0.9).min(b.heel_root - 1.0);
        if hub_r <= reach + 1.0 {
            return Err("no room for a collar between the bore and the teeth".into());
        }
        // into the base's flat middle, inside the ring under the teeth
        let collar = stack(&[(-hub, 0.05, vec![shape1(collar_ring(hub_r, bore_shape, set_screw))])], "")?;
        g = boolean(&[g], &[collar], Op::Union, true, "")?;
        if set_screw {
            cuts.push(set_screw_hole(-hub / 2.0, hub_r, bore_shape)?);
        }
    }
    if bore > 0.0 {
        cuts.push(stack(&[(-hub - 1.0, b.apex, vec![shape1(bore_ring(bore_shape, bore))])], "")?);
    }
    if !cuts.is_empty() {
        g = boolean(&[g], &cuts, Op::Subtract, true, "")?;
    }
    b.solid = placed_z(g, hub);
    b.apex += hub;
    b.toe_z += hub;
    Ok(b)
}

/// Turns so a pair meshes, the gear flat and the pinion lying along +x toward it: the gear shows
/// the pinion (toward -x) a tooth, the pinion shows the gear (below it) a gap.
fn bevel_phases(z1: i64) -> (f64, f64) {
    (-90.0 - 180.0 / z1 as f64, 180.0)
}

/// The pinion laid on its side, its axis along x at height `axis_z`, its apex on x = 0.
fn lay_pinion(p: &Bevel, axis_z: f64) -> Solid {
    let mut s = onto_x(p.solid.clone());
    s.v.iter_mut().for_each(|q| {
        q[0] -= p.apex;
        q[2] += axis_z;
    });
    s
}

fn bevel_pair(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (pa, backlash, nozzle, m, face) = (v.f("pressure_angle"), v.f("backlash"), v.f("nozzle"), v.f("module"), v.f("face"));
    let z1 = v.f("pinion_teeth").round() as i64;
    let z2 = (v.f("ratio") * z1 as f64).round() as i64;
    bevel_check(m, z1, z2, face, pa, backlash, nozzle, 10.0, "the pinion")?;
    bevel_check(m, z2, z1, face, pa, backlash, nozzle, 10.0, "the gear")?;
    let (pp, pg) = bevel_phases(z1);
    let gear = make_bevel(m, z2, z1, face, pa, backlash, pg, v.f("gear_bore"), v.s("gear_bore_shape"), 0.0, false)?;
    let pin = make_bevel(m, z1, z2, face, pa, backlash, pp, v.f("bore"), v.s("bore_shape"), v.f("hub"), v.b("set_screw"))?;
    let mut p = lay_pinion(&pin, gear.apex);
    let mut g = gear.solid;
    p.name = format!("Bevel pinion {z1}T m{}", trim(m));
    g.name = format!("Bevel gear {z2}T m{} ({}:1 at 90°)", trim(m), trim(z2 as f64 / z1 as f64));
    Ok(vec![p, g])
}

// --- capstan drive ----------------------------------------------------------------------------

/// A square bar, `w` across, lying in the XY plane from p to q at height z.
fn square_between(p: [f64; 2], q: [f64; 2], z: f64, w: f64) -> Result<Solid, String> {
    let h = w / 2.0;
    bar_between(p, q, z, vec![[-h, -h], [h, -h], [h, h], [-h, h]])
}

/// A bar of this cross-section (u across, v up) lying in the XY plane from p to q at height z.
fn bar_between(p: [f64; 2], q: [f64; 2], z: f64, section: Ring) -> Result<Solid, String> {
    let d = [q[0] - p[0], q[1] - p[1]];
    let l = d[0].hypot(d[1]);
    let (dx, dy) = (d[0] / l, d[1] / l);
    let m = stack(&[(0.0, l, vec![shape1(section)])], "")?;
    // (u, v, w) -> u along (-dy, dx), v up, w along the rod: a turn
    Ok(Solid::new(m.v.iter().map(|a| [p[0] - dy * a[0] + dx * a[2], p[1] + dx * a[0] + dy * a[2], z + a[1]]).collect(), m.f, ""))
}

pub fn capstan_makers() -> Vec<Maker> {
    vec![Maker::new("capstan", "Capstan drive", "Capstan",
        "A cable (capstan) drive: no teeth, no backlash. A small drum with a helical cable groove on the motor shaft turns a big drum or sector, the cable anchored at both ends on M3 screws that wind it tight. Laid out at the right spacing, with an optional plate holding a NEMA 17 and a 608 bearing for the output.",
        vec![
            Param::num("ratio", "Ratio", 10.0, 2.0, 40.0, 0.1).help("Drive turns per output turn"),
            Param::num("cable", "Cable", 1.0, 0.3, 3.0, 0.05).unit("mm").help("Its diameter: braided Dyneema or steel"),
            Param::num("drum", "Drive drum diameter", 12.0, 4.0, 60.0, 0.5).unit("mm").help("At the land between grooves. Bigger is kinder to the cable: about 10x a steel cable's diameter"),
            Param::num("travel", "Output travel", 120.0, 10.0, 360.0, 5.0).unit("°")
                .help("How far the output turns: less than 360 makes a sector, 360 a full drum"),
            Param::num("turns", "Extra wraps", 3.0, 2.0, 8.0, 1.0).help("Turns of cable always on the drive drum for grip, beyond those it winds across"),
            Param::num("bore", "Drive bore", 5.0, 0.0, 20.0, 0.1).unit("mm"),
            Param::choice("bore_shape", "Drive bore shape", "d", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]).help("D for a NEMA 17's shaft"),
            Param::num("out_bore", "Output bore", 8.0, 0.0, 40.0, 0.1).unit("mm").help("8 mm for a shaft through a 608 bearing"),
            Param::choice("out_bore_shape", "Output bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]),
            Param::flag("plate", "Mounting plate", true).help("A plate under both: a NEMA 17's pilot and screws for the drive, a 608 bearing pocket for the output shaft"),
            Param::num("plate_thickness", "Plate thickness", 8.0, 7.5, 20.0, 0.5).unit("mm").show(json!({"plate": [true]})),
            Param::num("nozzle", "Nozzle", 0.4, 0.1, 1.2, 0.05).unit("mm").help("Walls are kept at least three lines thick"),
        ],
        false, &[], capstan).machine(),
        Maker::new("geared_capstan", "Geared capstan drive", "Capstan",
            "A capstan drive with a gear stage in front: a pinion on the NEMA 17 turns a big gear on an intermediate shaft, and the capstan drum under that gear winds the cable onto the output sector. The ratios multiply. With the plate (motor, the intermediate shaft pressed in, a 608 for the output) and a top bridge tying the shafts' tops together.",
            {
                let mut p = vec![
                    Param::choice("mode", "Gears set by", "teeth", &[("teeth", "Ratio and pinion teeth"), ("distance", "Ratio and shaft distance")])
                        .help("Teeth: you choose the module and the pinion's teeth. Distance: the largest printable teeth that fit between the motor and the drum's shaft are worked out for you"),
                    Param::num("gear_ratio", "Gear ratio", 3.0, 1.0, 8.0, 0.1).help("Big gear's teeth per pinion tooth (rounded to whole teeth)"),
                    Param::num("pinion_teeth", "Pinion teeth", 12.0, MIN_TEETH as f64, 60.0, 1.0).show(json!({"mode": ["teeth"]})),
                    Param::num("module", "Module", 1.25, 0.3, 5.0, 0.05).unit("mm").show(json!({"mode": ["teeth"]})),
                    Param::num("distance", "Motor to drum shaft", 30.0, 10.0, 200.0, 0.5).unit("mm").show(json!({"mode": ["distance"]})),
                    Param::num("gear_thickness", "Gear thickness", 6.0, 2.0, 30.0, 0.5).unit("mm"),
                ];
                p.extend(common_params().into_iter().filter(|q| !matches!(q.key, "thickness" | "nozzle")));
                p.extend([
                    Param::num("ratio", "Capstan ratio", 8.0, 2.0, 40.0, 0.1).help("Drum turns per output turn; the overall ratio is this times the gear ratio"),
                    Param::num("cable", "Cable", 1.0, 0.3, 3.0, 0.05).unit("mm"),
                    Param::num("drum", "Drum diameter", 12.0, 4.0, 60.0, 0.5).unit("mm"),
                    Param::num("travel", "Output travel", 120.0, 10.0, 360.0, 5.0).unit("°"),
                    Param::num("turns", "Extra wraps", 3.0, 2.0, 8.0, 1.0),
                    Param::num("shaft", "Intermediate shaft", 5.0, 2.0, 12.0, 0.1).unit("mm").help("A steel pin pressed into the plate; the drum and gear turn on it"),
                    Param::num("bore", "Motor bore", 5.0, 2.0, 20.0, 0.1).unit("mm"),
                    Param::choice("bore_shape", "Motor bore shape", "d", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]),
                    Param::num("out_bore", "Output bore", 8.0, 0.0, 40.0, 0.1).unit("mm").help("8 mm for an M8 bolt or shaft through a 608 bearing"),
                    Param::choice("out_bore_shape", "Output bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]),
                    Param::flag("plate", "Mounting plate", true),
                    Param::num("plate_thickness", "Plate thickness", 8.0, 7.5, 20.0, 0.5).unit("mm").show(json!({"plate": [true]})),
                    Param::flag("bridge", "Top bridge", true).help("A bar over the gears holding the tops of the intermediate and output shafts"),
                    Param::num("nozzle", "Nozzle", 0.4, 0.1, 1.2, 0.05).unit("mm"),
                ]);
                p
            },
            false, &[], geared_capstan).machine(),
        Maker::new("right_angle_capstan", "Right-angle capstan drive", "Capstan",
            "A capstan drive with the motor lying down, its shaft pointing along the drive at the drum: a bevel pinion on the NEMA 17 turns a bevel gear on top of the capstan drum, which winds the cable onto the output sector. The ratios multiply. With the plate (an upright wall the motor bolts to, the drum's shaft pressed in, a 608 for the output) and a top bridge tying the shafts' tops together.",
            {
                let mut p = vec![
                    Param::num("gear_ratio", "Bevel ratio", 2.0, 1.0, 5.0, 0.1).help("Bevel gear's teeth per pinion tooth (rounded to whole teeth); 1 makes a pair of mitre gears"),
                    Param::num("pinion_teeth", "Pinion teeth", 14.0, MIN_TEETH as f64, 40.0, 1.0),
                    Param::num("module", "Module", 1.25, 0.3, 5.0, 0.05).unit("mm").help("At the outer end of the teeth: they shrink toward the apex"),
                    Param::num("face", "Face width", 6.0, 1.0, 30.0, 0.5).unit("mm").help("The teeth's length along the cone: at most a third of the way to the apex"),
                ];
                p.extend(common_params().into_iter().filter(|q| matches!(q.key, "pressure_angle" | "backlash")));
                p.extend([
                    Param::num("ratio", "Capstan ratio", 8.0, 2.0, 40.0, 0.1).help("Drum turns per output turn; the overall ratio is this times the bevel ratio"),
                    Param::num("cable", "Cable", 1.0, 0.3, 3.0, 0.05).unit("mm"),
                    Param::num("drum", "Drum diameter", 12.0, 4.0, 60.0, 0.5).unit("mm"),
                    Param::num("travel", "Output travel", 120.0, 10.0, 360.0, 5.0).unit("°"),
                    Param::num("turns", "Extra wraps", 3.0, 2.0, 8.0, 1.0),
                    Param::num("shaft", "Drum shaft", 5.0, 2.0, 12.0, 0.1).unit("mm").help("A steel pin pressed into the plate; the drum and bevel gear turn on it"),
                    Param::num("bore", "Motor bore", 5.0, 2.0, 20.0, 0.1).unit("mm"),
                    Param::choice("bore_shape", "Motor bore shape", "d", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]),
                    Param::flag("set_screw", "Set screw (M3)", true).help("Through the pinion's collar onto the motor's shaft"),
                    Param::num("out_bore", "Output bore", 8.0, 0.0, 40.0, 0.1).unit("mm").help("8 mm for an M8 bolt or shaft through a 608 bearing"),
                    Param::choice("out_bore_shape", "Output bore shape", "round", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]),
                    Param::flag("plate", "Mounting plate", true).help("With an upright wall the motor bolts to"),
                    Param::num("plate_thickness", "Plate thickness", 8.0, 7.5, 20.0, 0.5).unit("mm").show(json!({"plate": [true]})),
                    Param::flag("bridge", "Top bridge", true).help("A bar over the bevel gear holding the tops of the drum's and the output's shafts"),
                    Param::num("nozzle", "Nozzle", 0.4, 0.1, 1.2, 0.05).unit("mm"),
                ]);
                p
            },
            false, &[], right_angle_capstan).machine()]
}

/// The capstan stage: the drive drum on the origin (bored with `bore`, 0 for none) and the
/// output at (a, 0), both lifted clear of a plate at z = 0. Returns them with a and the drums'
/// height.
struct Capstan {
    drive: Solid,
    out: Solid,
    a: f64,
    top: f64,
    lip_r: f64,
}

fn capstan_core(v: &Values, bore: f64, bore_shape: &str) -> Result<Capstan, String> {
    let (ratio, c, travel, nozzle) = (v.f("ratio"), v.f("cable"), v.f("travel").min(360.0), v.f("nozzle"));
    let r1 = v.f("drum") / 2.0;
    let pitch = c * 1.25;
    // the cable's axis: just above the groove's floor on the drive, on the surface of the output
    let rc1 = r1 - 0.4 * c + c / 2.0;
    let r2 = ratio * rc1 - c / 2.0;
    // the drive winds across travel x ratio of a turn, plus the wraps that always stay on
    let turns = (travel * ratio / 360.0).ceil() + v.f("turns");
    let length = turns * pitch;
    let (flange, lip) = (1.5, c.max(1.0));
    let width = length + 2.0 * flange;
    let gap = 1.0;
    let a = r2 + r1 + lip + gap;
    let lift = 2.0;   // both drums stand clear of the plate
    let wall = 3.0 * nozzle;

    // the drive drum, with its bore and a hole across the middle to lock the cable
    if bore > 0.0 && r1 - 0.4 * c - bore / 2.0 / if bore_shape == "hex" { (PI / 6.0).cos() } else { 1.0 } < wall {
        return Err(format!("the drive drum is too thin around a {} mm bore: make it bigger", trim(bore)));
    }
    let mut drive = forms::gears::grooved_drum(r1, c, pitch, length, flange, lip)?;
    // the cable's locking hole straight across, square so it meets the round bore with flat
    // faces (two round holes crossing leave faces touching along their seam)
    let mut cuts = vec![square_between([-r1 - lip - 1.0, 0.0], [r1 + lip + 1.0, 0.0], width / 2.0, c + 0.4)?];
    if bore > 0.0 {
        cuts.push(stack(&[(-1.0, width + 1.0, vec![shape1(bore_ring(bore_shape, bore))])], "")?);
    }
    drive = boolean(&[drive], &cuts, Op::Subtract, true, "")?;
    drive.v.iter_mut().for_each(|p| p[2] += lift);
    drive.name = "Capstan drive drum".into();

    // the output: a sector facing the drive (or a whole drum), on a hub
    let out_bore = v.f("out_bore");
    let hub = (out_bore / 2.0 + 6.0).min(r2 * 0.6);
    if hub - out_bore / 2.0 < wall || r2 < 12.0 {
        return Err("the output drum is too small: raise the ratio or the drive drum's size".into());
    }
    let toward = PI;   // the drive is at -x from the output
    let half = travel.to_radians() / 2.0;
    let outline = if travel >= 359.9 {
        circle(r2, 0.0, 0.0, None)
    } else {
        let n = ((travel / 3.0).ceil() as usize).max(4);
        let mut w: Ring = vec![[0.0, 0.0]];
        w.extend((0..=n).map(|k| {
            let t = toward - half + 2.0 * half * k as f64 / n as f64;
            [r2 * t.cos(), r2 * t.sin()]
        }));
        w
    };
    let body = crate::geom::plus(&[&[shape1(outline)], &[shape1(circle(hub, 0.0, 0.0, None))]]);
    let mut out = stack(&[(0.0, width, body)], "")?;
    // at each end: an M3 screw down through the drum to wind the cable on, and a channel from
    // the rim to it, at the height the cable leaves the drive's groove at that end
    let post_r = r2 - 5.0;
    let mut cuts = Vec::new();
    for (sign, z) in [(-1.0, flange + pitch), (1.0, flange + length - pitch)] {
        let inset = (12.0f64).to_radians().min(half * 0.4);
        let post_a = toward + sign * (half - inset);
        let entry_a = toward + sign * (half - inset * 0.25);
        let post = [post_r * post_a.cos(), post_r * post_a.sin()];
        let entry = [(r2 + 2.0) * entry_a.cos(), (r2 + 2.0) * entry_a.sin()];
        cuts.push(stack(&[(-1.0, width + 1.0, vec![shape1(circle(1.4, post[0], post[1], Some(24)))])], "")?);
        // square, so it meets the round post hole with flat faces (two round holes crossing
        // leave faces touching along their seam)
        cuts.push(square_between(entry, post, z, c + 0.6)?);
    }
    if out_bore > 0.0 {
        cuts.push(stack(&[(-1.0, width + 1.0, vec![shape1(bore_ring(v.s("out_bore_shape"), out_bore))])], "")?);
    }
    out = boolean(&[out], &cuts, Op::Subtract, true, "")?;
    out.v.iter_mut().for_each(|p| {
        p[0] += a;
        p[2] += lift;
    });
    out.name = format!("Capstan output {} ({}:1, {} mm apart)", if travel >= 359.9 { "drum".to_string() } else { format!("sector {}°", trim(travel)) }, trim(ratio), trim(a));
    Ok(Capstan { drive, out, a, top: lift + width, lip_r: r1 + lip })
}

/// A plate under a drive: a NEMA 17 at the origin (pilot and screws), holes for fixed shafts
/// (x, diameter), and a 608 bearing pocket from underneath for the output shaft at `out_x`.
fn drive_plate(t: f64, shafts: &[(f64, f64)], out_x: f64) -> Result<Solid, String> {
    let half_sq = 42.3 / 2.0 + 3.0;
    let x1 = out_x + 22.0 / 2.0 + 6.0;
    let rect: Ring = crate::geom::rrect(x1 + half_sq, 2.0 * half_sq, 3.0, (x1 - half_sq) / 2.0, 0.0, None);
    let mut through: Vec<Ring> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(sx, sy)| circle(1.7, sx * 15.5, sy * 15.5, Some(24))).collect();
    through.push(circle(11.3, 0.0, 0.0, None));
    through.extend(shafts.iter().map(|&(x, d)| circle(d / 2.0, x, 0.0, None)));
    let mut below = through.clone();
    below.push(circle(11.05, out_x, 0.0, None));
    let mut above = through;
    above.push(circle(5.0, out_x, 0.0, None));
    // the 608 pocket from underneath, 7 deep; the output shaft's hole the rest of the way
    stack(&[(-t, -t + 7.0, vec![shape(rect.clone(), below)]), (-t + 7.0, 0.0, vec![shape(rect, above)])], "")
}

fn capstan(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let cap = capstan_core(v, v.f("bore"), v.s("bore_shape"))?;
    let mut parts = vec![cap.drive, cap.out];
    if v.b("plate") {
        let mut plate = drive_plate(v.f("plate_thickness"), &[], cap.a)?;
        plate.name = "Capstan plate (NEMA 17 + 608)".into();
        parts.push(plate);
    }
    Ok(parts)
}

// --- geared capstan drive ---------------------------------------------------------------------

fn geared_capstan(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (pa, backlash, nozzle) = (v.f("pressure_angle"), v.f("backlash"), v.f("nozzle"));
    // set like a gear pair: by the pinion's teeth and module, or by the motor-to-drum distance
    let (z1, z2, m) = if v.s("mode") == "distance" {
        by_distance(v.f("distance"), v.f("gear_ratio"), pa, backlash, nozzle)?
    } else {
        let z1 = v.f("pinion_teeth").round() as i64;
        (z1, (v.f("gear_ratio") * z1 as f64).round() as i64, v.f("module"))
    };
    check(m, z1, pa, backlash, nozzle, "the pinion")?;
    check(m, z2, pa, backlash, nozzle, "the gear")?;
    let a1 = m * (z1 + z2) as f64 / 2.0;
    let (helix, herring) = gear_kind(v);
    let gt = v.f("gear_thickness");
    let shaft = v.f("shaft");
    let wall = 3.0 * nozzle;

    // the capstan stage on the intermediate shaft, a1 along x from the motor
    let cap = capstan_core(v, 0.0, "round")?;
    let a2 = cap.a;
    let zg = cap.top + 1.0;   // the gears, just above the drums
    let ra2 = m * z2 as f64 / 2.0 + m;
    let out_r = v.f("out_bore") / 2.0;
    if ra2 + 1.0 > a2 - out_r {
        return Err("the big gear would hit the output's shaft: a smaller gear ratio or module, or a bigger capstan ratio".into());
    }

    // the drum, a spacer and the big gear as one part, turning on the intermediate shaft
    let gear2 = gear(m, z2, gt, &[], pa, -helix, herring, backlash, if z2 % 2 == 0 { 180.0 / z2 as f64 } else { 0.0 })?;
    let gear2 = placed_z(gear2, zg);
    let spacer = stack(&[(cap.top - 0.05, zg + 0.05, vec![shape1(circle((cap.lip_r - 1.0).min(m * z2 as f64 / 2.0 - 1.25 * m - 0.5), 0.0, 0.0, None))])], "")?;
    let mut big = boolean(&[cap.drive], &[spacer, gear2], Op::Union, true, "")?;
    if shaft > 0.0 {
        let bore = stack(&[(-1.0, zg + gt + 1.0, vec![shape1(circle(shaft / 2.0 + 0.15, 0.0, 0.0, None))])], "")?;
        big = boolean(&[big], &[bore], Op::Subtract, true, "")?;
    }
    big.v.iter_mut().for_each(|p| p[0] += a1);
    big.name = format!("Capstan drum + gear {z2}T m{}", trim(m));

    // the pinion on the motor's shaft, on a sleeve down to the plate
    let lift = 2.0;
    let root1 = m * z1 as f64 / 2.0 - 1.25 * m;
    let bore = v.f("bore");
    let bore_reach = bore / 2.0 / if v.s("bore_shape") == "hex" { (PI / 6.0).cos() } else { 1.0 };
    let sleeve_r = (bore_reach + 4.0).min(root1 - 0.3);
    if sleeve_r - bore_reach < wall {
        return Err("the pinion is too small around the motor's shaft: more pinion teeth or a bigger module".into());
    }
    if sleeve_r + cap.lip_r + 0.5 > a1 {
        return Err("the pinion's sleeve would rub the capstan drum: a bigger gear ratio or module".into());
    }
    let pinion = placed_z(gear(m, z1, gt, &[], pa, helix, herring, backlash, 0.0)?, zg);
    let sleeve = stack(&[(lift, zg + 0.05, vec![shape1(circle(sleeve_r, 0.0, 0.0, None))])], "")?;
    let mut pinion = boolean(&[pinion], &[sleeve], Op::Union, true, "")?;
    if bore > 0.0 {
        let hole = stack(&[(lift - 1.0, zg + gt + 1.0, vec![shape1(bore_ring(v.s("bore_shape"), bore))])], "")?;
        pinion = boolean(&[pinion], &[hole], Op::Subtract, true, "")?;
    }
    pinion.name = format!("Pinion {z1}T m{} (motor, {} mm to the drum's shaft)", trim(m), trim(a1));

    // the output, beyond the drum
    let mut out = cap.out;
    out.v.iter_mut().for_each(|p| p[0] += a1);
    let gear_ratio = z2 as f64 / z1 as f64;
    let total = gear_ratio * v.f("ratio");
    out.name = format!("Capstan output ({}:1 overall: gears {}:1 x cable {}:1)", trim(total), trim(gear_ratio), trim(v.f("ratio")));

    let mut parts = vec![pinion, big, out];
    if v.b("plate") {
        // the intermediate shaft pressed into the plate
        let mut plate = drive_plate(v.f("plate_thickness"), &[(a1, (shaft - 0.1).max(0.0))], a1 + a2)?;
        plate.name = "Geared capstan plate (NEMA 17 + shaft + 608)".into();
        parts.push(plate);
    }
    if v.b("bridge") {
        // a bar over the gears tying the tops of the intermediate and output shafts together
        let z0 = zg + gt + 1.0;
        let (x0, x1) = (a1, a1 + a2);
        let w = (shaft.max(2.0 * out_r) / 2.0 + 5.0).max(6.0);
        let bar = crate::geom::plus(&[&[shape1(crate::geom::rrect(x1 - x0, 2.0 * w, 0.0, (x0 + x1) / 2.0, 0.0, None))], &[shape1(circle(w, x0, 0.0, None)), shape1(circle(w, x1, 0.0, None))]]);
        let holes: Vec<_> = [(x0, shaft / 2.0 + 0.05), (x1, if out_r > 0.0 { out_r + 0.2 } else { 0.0 })].iter().filter(|h| h.1 > 0.1).map(|&(x, r)| shape1(circle(r, x, 0.0, None))).collect();
        let mut b = stack(&[(z0, z0 + 5.0, crate::geom::minus(&bar, &[&holes]))], "")?;
        b.name = "Top bridge".into();
        parts.push(b);
    }
    Ok(parts)
}

// --- right-angle capstan drive ----------------------------------------------------------------

/// How far a NEMA 17's shaft stands out from its face, and the wall it bolts through.
const NEMA_SHAFT: f64 = 24.0;
const MOTOR_WALL: f64 = 5.0;

fn right_angle_capstan(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (pa, backlash, nozzle, m, face) = (v.f("pressure_angle"), v.f("backlash"), v.f("nozzle"), v.f("module"), v.f("face"));
    let z1 = v.f("pinion_teeth").round() as i64;
    let z2 = (v.f("gear_ratio") * z1 as f64).round() as i64;
    bevel_check(m, z1, z2, face, pa, backlash, nozzle, 5.0, "the pinion")?;
    bevel_check(m, z2, z1, face, pa, backlash, nozzle, 5.0, "the bevel gear")?;
    let shaft = v.f("shaft");
    let out_r = v.f("out_bore") / 2.0;

    // the capstan stage: the drum on the origin, the output at (a, 0)
    let cap = capstan_core(v, 0.0, "round")?;
    let a = cap.a;
    let (pp, pg) = bevel_phases(z1);
    let gear_b = bevel_gear(m, z2, z1, face, 2.0, pa, backlash, pg)?;
    if gear_b.tip + 1.0 > a - out_r {
        return Err("the bevel gear would hit the output's shaft: a smaller bevel ratio or module, or a bigger capstan ratio".into());
    }
    // the pinion: a collar behind its teeth takes the motor's shaft (24 mm from its face, through
    // the wall) nearly to the pinion's inner face
    let bare = bevel_gear(m, z1, z2, face, 2.0, pa, backlash, pp)?;
    let mut hub = (NEMA_SHAFT - MOTOR_WALL - bare.toe_z).max(0.0);
    if v.b("set_screw") {
        hub = hub.max(5.0);
    }
    let pin = make_bevel(m, z1, z2, face, pa, backlash, pp, v.f("bore"), v.s("bore_shape"), hub, v.b("set_screw"))?;

    // the motor's axis runs through the cones' apex: above the gear, which stands on a spacer
    // over the drum, and high enough for the motor and the pinion to clear the plate
    let axis_z = (cap.top + 1.0 + gear_b.apex).max(42.3 / 2.0 + 1.0).max(pin.tip + 1.0);
    let zg = axis_z - gear_b.apex;
    let spacer_r = (cap.lip_r - 1.0).min(gear_b.heel_root - 1.0);
    let hole = shaft / 2.0 + 0.15;
    let groove_floor = v.f("drum") / 2.0 - 0.4 * v.f("cable");
    if hole + 3.0 * nozzle > spacer_r.min(groove_floor) {
        return Err("the drum's shaft is too thick for the drum: a thinner shaft or a bigger drum".into());
    }
    if hole > gear_b.toe_root - 1.0 {
        return Err("the drum's shaft is too thick for the bevel gear: a thinner shaft, more teeth or a bigger module".into());
    }
    let spacer = stack(&[(cap.top - 0.05, zg + 0.05, vec![shape1(circle(spacer_r, 0.0, 0.0, None))])], "")?;
    let mut big = boolean(&[cap.drive], &[spacer, placed_z(gear_b.solid.clone(), zg)], Op::Union, true, "")?;
    if shaft > 0.0 {
        let bore = stack(&[(-1.0, zg + gear_b.apex, vec![shape1(circle(shaft / 2.0 + 0.15, 0.0, 0.0, None))])], "")?;
        big = boolean(&[big], &[bore], Op::Subtract, true, "")?;
    }
    big.name = format!("Capstan drum + bevel gear {z2}T m{}", trim(m));

    let mut pinion = lay_pinion(&pin, axis_z);
    pinion.name = format!("Bevel pinion {z1}T m{} (motor, axis {} mm above the plate)", trim(m), trim(axis_z));

    let mut out = cap.out;
    let bevel_ratio = z2 as f64 / z1 as f64;
    let total = bevel_ratio * v.f("ratio");
    out.name = format!("Capstan output ({}:1 overall: bevels {}:1 x cable {}:1)", trim(total), trim(bevel_ratio), trim(v.f("ratio")));

    let pin_x = pinion.v.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max);
    let big_top = big.v.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
    let mut parts = vec![pinion, big, out];
    if v.b("plate") {
        // the wall's front face 1 mm behind the pinion's collar
        let wall = -pin.apex - 1.0;
        let mut plate = right_angle_plate(v.f("plate_thickness"), axis_z, wall, (shaft - 0.1).max(0.0), a)?;
        plate.name = "Right-angle plate (NEMA 17 wall + shaft + 608)".into();
        parts.push(plate);
    }
    if v.b("bridge") {
        // a bar over the bevel gear tying the tops of the drum's and the output's shafts together
        let w = (shaft.max(2.0 * out_r) / 2.0 + 5.0).max(6.0);
        let mut z0 = big_top + 1.0;
        if -w < pin_x + 1.0 && z0 < axis_z + pin.tip + 1.0 {
            // small gears bring the pinion in under the bar's end: it goes over the pinion
            z0 = axis_z + pin.tip + 1.0;
        }
        let bar = crate::geom::plus(&[&[shape1(crate::geom::rrect(a, 2.0 * w, 0.0, a / 2.0, 0.0, None))], &[shape1(circle(w, 0.0, 0.0, None)), shape1(circle(w, a, 0.0, None))]]);
        let holes: Vec<_> = [(0.0, shaft / 2.0 + 0.05), (a, if out_r > 0.0 { out_r + 0.2 } else { 0.0 })].iter().filter(|h| h.1 > 0.1).map(|&(x, r)| shape1(circle(r, x, 0.0, None))).collect();
        let mut b = stack(&[(z0, z0 + 5.0, crate::geom::minus(&bar, &[&holes]))], "")?;
        b.name = "Top bridge".into();
        parts.push(b);
    }
    Ok(parts)
}

/// The plate for a motor lying down: a base `t` thick from an upright wall (its front face at
/// x = `wall`, the NEMA 17 bolted to its back with its axis at `axis_z`) to past the output at
/// `out_x`; the drum's shaft pressed in at the origin and a 608 pocket from underneath for the
/// output's shaft.
fn right_angle_plate(t: f64, axis_z: f64, wall: f64, shaft_d: f64, out_x: f64) -> Result<Solid, String> {
    let half = 42.3 / 2.0 + 3.0;
    let (x0, x1, top) = (wall - MOTOR_WALL, out_x + 22.0 / 2.0 + 6.0, axis_z + half);
    // the L across, stood up and run across y
    let side: Ring = vec![[x0, -t], [x1, -t], [x1, 0.0], [wall, 0.0], [wall, top], [x0, top]];
    let body = onto_y(stack(&[(-half, half, vec![shape1(side)])], "")?);
    let mut cuts = vec![stack(&[(-t - 1.0, -t + 7.0, vec![shape1(circle(11.05, out_x, 0.0, None))]), (-t + 7.0, 1.0, vec![shape1(circle(5.0, out_x, 0.0, None))])], "")?];
    if shaft_d > 0.0 {
        cuts.push(stack(&[(-t - 1.0, 1.0, vec![shape1(circle(shaft_d / 2.0, 0.0, 0.0, None))])], "")?);
    }
    // the motor's pilot and screws through the wall, along x
    let mut holes = vec![shape1(circle(11.3, 0.0, axis_z, None))];
    holes.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(sy, sz)| shape1(circle(1.7, sy * 15.5, axis_z + sz * 15.5, Some(24)))));
    cuts.push(onto_x(stack(&[(x0 - 1.0, wall + 1.0, holes)], "")?));
    boolean(&[body], &cuts, Op::Subtract, true, "")
}

fn placed_z(mut m: Solid, dz: f64) -> Solid {
    m.v.iter_mut().for_each(|p| p[2] += dz);
    m
}

// --- cycloidal drive --------------------------------------------------------------------------

/// The disc's outline for `n` pins of radius `rr` on a circle of radius `r`, eccentricity `e`
/// (n - 1 lobes), centred on the origin, anticlockwise: the pins all touch it when the disc's
/// centre sits `e` along +x from the ring's.
fn cycloid_outline(n: usize, r: f64, rr: f64, e: f64, per_lobe: usize) -> Ring {
    let nf = n as f64;
    let m = per_lobe * (n - 1);
    let mut pts: Ring = (0..m).map(|i| {
        let t = 2.0 * PI * i as f64 / m as f64;
        let psi = ((1.0 - nf) * t).sin().atan2(r / (e * nf) - ((1.0 - nf) * t).cos());
        [r * t.cos() - rr * (t + psi).cos() - e * (nf * t).cos(), -r * t.sin() + rr * (t + psi).sin() + e * (nf * t).sin()]
    }).collect();
    pts.reverse();
    pts
}

/// Whether a closed ring crosses itself (segments that are not neighbours intersect).
fn crosses_itself(r: &Ring) -> bool {
    let n = r.len();
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    for i in 0..n {
        let (a, b) = (r[i], r[(i + 1) % n]);
        let (lo_x, hi_x) = (a[0].min(b[0]), a[0].max(b[0]));
        let (lo_y, hi_y) = (a[1].min(b[1]), a[1].max(b[1]));
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (r[j], r[(j + 1) % n]);
            if c[0].max(d[0]) < lo_x || c[0].min(d[0]) > hi_x || c[1].max(d[1]) < lo_y || c[1].min(d[1]) > hi_y {
                continue;
            }
            let (d1, d2, d3, d4) = (cross(a, b, c), cross(a, b, d), cross(c, d, a), cross(c, d, b));
            if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
                return true;
            }
        }
    }
    false
}

pub fn cycloid_makers() -> Vec<Maker> {
    vec![Maker::new("cycloid", "Cycloidal drive", "Cycloidal",
        "A cycloidal reducer: a lobed disc rolls round a ring of pins on an eccentric cam, turning the output the other way once for every (pins - 1) turns in. One stage gives 10:1 to 40:1 with little backlash. Parts: the pin ring (pins printed in, or holes for dowels) on a floor that bolts to a NEMA 17, the disc, the eccentric cam and the output plate with its pins, all laid out assembled.",
        vec![
            Param::num("pins", "Pins", 16.0, 6.0, 60.0, 1.0).help("The reduction is pins - 1 to 1 (16 pins: 15:1)"),
            Param::num("diameter", "Pin circle", 60.0, 20.0, 300.0, 1.0).unit("mm").help("Through the pins' centres"),
            Param::num("pin_d", "Pin diameter", 5.0, 1.0, 20.0, 0.1).unit("mm"),
            Param::choice("pin_kind", "Pins", "printed", &[("printed", "Printed into the ring"), ("dowel", "Holes for dowel pins")])
                .help("Dowels (steel pins) wear far better; printed pins need nothing else"),
            Param::num("eccentricity", "Eccentricity", 1.2, 0.3, 10.0, 0.05).unit("mm")
                .help("How far the cam throws the disc: the lobes are twice this tall. It must stay under the pin circle's radius / pins"),
            Param::num("thickness", "Disc thickness", 8.0, 2.0, 40.0, 0.5).unit("mm"),
            Param::num("cam_d", "Cam diameter", 16.0, 4.0, 100.0, 0.5).unit("mm").help("The eccentric the disc turns on (or a bearing's bore)"),
            Param::num("bore", "Input bore", 5.0, 0.0, 30.0, 0.1).unit("mm"),
            Param::choice("bore_shape", "Input bore shape", "d", &[("round", "Round"), ("d", "D (flat)"), ("hex", "Hexagon")]).help("D for a NEMA 17's shaft"),
            Param::num("out_pins", "Output pins", 6.0, 3.0, 12.0, 1.0),
            Param::num("out_pin_d", "Output pin diameter", 5.0, 2.0, 20.0, 0.1).unit("mm"),
            Param::num("clearance", "Clearance", 0.15, 0.0, 1.0, 0.05).unit("mm").help("Running clearance between moving parts"),
            Param::flag("motor_mount", "NEMA 17 mount in the floor", true).help("The motor's pilot and four M3 holes in the pin ring's floor"),
            Param::num("nozzle", "Nozzle", 0.4, 0.1, 1.2, 0.05).unit("mm").help("Lobes, pins and walls are kept printable with it"),
        ],
        false, &[], cycloid).machine()]
}

fn cycloid(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let n = v.f("pins").round() as usize;
    let (r, rr, e, t) = (v.f("diameter") / 2.0, v.f("pin_d") / 2.0, v.f("eccentricity"), v.f("thickness"));
    let (c, nozzle) = (v.f("clearance"), v.f("nozzle"));
    let wall = 3.0 * nozzle;
    if e >= 0.95 * r / n as f64 {
        return Err(format!("the eccentricity must stay under {:.2} mm for {n} pins on this circle: lower it, use fewer pins or a bigger circle", 0.95 * r / n as f64));
    }
    if e < 1.25 * nozzle {
        return Err(format!("lobes this shallow won't print with a {nozzle} mm nozzle: eccentricity {} mm or more", trim(1.25 * nozzle)));
    }
    if rr < 1.25 * nozzle * 2.0 {
        return Err(format!("pins this thin won't print with a {nozzle} mm nozzle: {} mm or more across", trim(2.5 * nozzle * 2.0)));
    }
    if 2.0 * r * (PI / n as f64).sin() < 2.0 * rr + wall {
        return Err("the pins are too close together: fewer or thinner pins, or a bigger circle".into());
    }
    let raw = cycloid_outline(n, r, rr, e, 48);
    if crosses_itself(&raw) {
        return Err("the pins are too fat for these lobes (the disc's outline folds over itself): use thinner pins or less eccentricity".into());
    }
    // the disc, a running clearance smaller than the pins' envelope
    let disc_outline = crate::geom::grow(&[shape1(raw)], -c)?;
    let inner = raw_min_radius(&disc_outline);
    let cam_r = v.f("cam_d") / 2.0;
    let hole_r = v.f("out_pin_d") / 2.0 + e + c / 2.0;
    let k = v.f("out_pins").round() as usize;
    let ro = (cam_r + c + inner) / 2.0;
    if ro - hole_r < cam_r + c + wall || ro + hole_r > inner - wall {
        return Err("the output pins' holes don't fit between the cam and the lobes: smaller cam, thinner output pins, or a bigger disc".into());
    }
    if 2.0 * ro * (PI / k as f64).sin() < 2.0 * hole_r + wall {
        return Err("the output pins' holes run into each other: fewer or thinner output pins".into());
    }
    let bore = v.f("bore");
    let bore_reach = bore / 2.0 / if v.s("bore_shape") == "hex" { (PI / 6.0).cos() } else { 1.0 };
    if bore > 0.0 && cam_r - e - bore_reach < wall {
        return Err("the cam is too thin around the bore at its narrow side: a bigger cam or less eccentricity".into());
    }

    let (z0, z1) = (0.3, 0.3 + t);   // the moving parts, clear of the floor
    let height = t + 0.6;            // the pin ring

    // the disc: lobes, the cam's hole, the output pins' holes; its centre e along +x
    let mut holes = vec![circle(cam_r + c / 2.0, 0.0, 0.0, None)];
    holes.extend((0..k).map(|i| {
        let a = 2.0 * PI * i as f64 / k as f64;
        circle(hole_r, ro * a.cos(), ro * a.sin(), None)
    }));
    let disc_shapes = crate::geom::minus(&disc_outline, &[&holes.into_iter().map(shape1).collect::<Vec<_>>()]);
    let mut disc = stack(&[(z0, z1, crate::geom::moved(&disc_shapes, e, 0.0))], "")?;
    disc.name = format!("Cycloid disc ({} lobes)", n - 1);

    // the pin ring: a band outside the pins, clear of the disc all the way round its orbit, with
    // the pins printed in or holes for dowels
    let reach = disc_outline.iter().flat_map(|s| s.outer.iter()).map(|p| p[0].hypot(p[1])).fold(0.0, f64::max) + e + c;
    let band_in = reach.max(r);
    let dowels = v.s("pin_kind") == "dowel";
    if !dowels && band_in > r + rr - wall {
        return Err("the disc swings out too far to hold printed pins: less eccentricity, thicker pins, or dowels".into());
    }
    let band_out = r + rr + 6.0;
    let ring_shapes = if dowels {
        let mut hs = vec![circle(band_in, 0.0, 0.0, None)];
        hs.extend((0..n).map(|i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            circle(rr + 0.05, r * a.cos(), r * a.sin(), Some(32))
        }));
        let hs: Vec<_> = hs.into_iter().map(shape1).collect();
        crate::geom::minus(&[shape1(circle(band_out, 0.0, 0.0, None))], &[&hs])
    } else {
        let pins: Vec<_> = (0..n).map(|i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            shape1(circle(rr, r * a.cos(), r * a.sin(), Some(32)))
        }).collect();
        let band = vec![shape(circle(band_out, 0.0, 0.0, None), vec![circle(band_in, 0.0, 0.0, None)])];
        crate::geom::plus(&[&band, &pins])
    };
    // the floor: the input shaft's hole (a NEMA 17's pilot and screws, if wanted); dowels sit
    // in blind holes in it
    let mut fh = vec![circle(if v.b("motor_mount") { 11.3 } else { cam_r - e - 0.5 }.max(bore_reach + 0.5), 0.0, 0.0, None)];
    if v.b("motor_mount") {
        fh.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(sx, sy)| circle(1.7, sx * 15.5, sy * 15.5, Some(24))));
    }
    let mut layers = vec![(0.0, height, ring_shapes), (-4.0, -3.0, vec![shape(circle(band_out, 0.0, 0.0, None), fh.clone())])];
    if dowels {
        fh.extend((0..n).map(|i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            circle(rr + 0.05, r * a.cos(), r * a.sin(), Some(32))
        }));
    }
    layers.push((-3.0, 0.05, vec![shape(circle(band_out, 0.0, 0.0, None), fh)]));
    let mut ring = stack(&layers, "")?;
    ring.name = format!("Cycloid pin ring ({n} pins)");

    // the cam: round, e off the input shaft's axis
    let cam_holes = if bore > 0.0 { vec![bore_ring(v.s("bore_shape"), bore)] } else { vec![] };
    let mut cam = stack(&[(z0, z1, vec![shape(circle(cam_r, e, 0.0, None), cam_holes)])], "")?;
    cam.name = format!("Cycloid cam ({} mm eccentric)", trim(e));

    // the output plate above, its pins down through the disc's holes
    let plate_r = r - rr - 1.0;
    let (p0, p1) = (height + 0.3, height + 0.3 + 4.0);
    let out_pins: Vec<_> = (0..k).map(|i| {
        let a = 2.0 * PI * i as f64 / k as f64;
        shape1(circle(v.f("out_pin_d") / 2.0, ro * a.cos(), ro * a.sin(), Some(32)))
    }).collect();
    let mut out = stack(&[(p0, p1, vec![shape1(circle(plate_r, 0.0, 0.0, None))]), (z0 + 0.5, p0 + 0.05, out_pins)], "")?;
    out.name = format!("Cycloid output plate ({}:1, turns backwards)", n - 1);
    Ok(vec![ring, disc, cam, out])
}

/// The smallest distance from the origin to an outline's points.
fn raw_min_radius(shapes: &[forms::Shape]) -> f64 {
    shapes.iter().flat_map(|s| s.outer.iter()).map(|p| p[0].hypot(p[1])).fold(f64::INFINITY, f64::min)
}


