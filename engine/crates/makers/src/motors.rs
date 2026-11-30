//! Motors (the Modules menu): NEMA 17 steppers, the N20 micro gear motor and the yellow "TT"
//! gear motor, each with the cut-outs a mount needs. Plain shapes from published drawings:
//! NEMA 17 from the NEMA frame size (42.3 mm square, 31 mm M3 pattern, 22 mm pilot, 5 mm
//! shaft), the N20 from Pololu's micro metal gearmotor drawing, the TT from Adafruit's drawing.

use serde_json::json;

use crate::boolean::boolean;
use crate::geom::{circle, shape, shape1};
use crate::{Inputs, Maker, Param, Values};
use arrange::Op;
use forms::layers::{stack, Layer};
use forms::{Ring, Solid, P2};

/// A circle of radius r about c, flattened to |y - cy| <= h (a D or double-D shaft, a flat can):
/// `two` flattens both sides, else only the +y side.
pub(crate) fn flattened(r: f64, c: P2, h: f64, two: bool) -> Ring {
    circle(r, c[0], c[1], None).into_iter().map(|p| {
        let dy = (p[1] - c[1]).min(h);
        [p[0], c[1] + if two { dy.max(-h) } else { dy }]
    }).collect()
}

fn rect(x0: f64, x1: f64, y0: f64, y1: f64) -> Ring {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A stack built along its third axis turned onto x: (u, v, w) -> (w, u, v), a turn.
pub(crate) fn onto_x(m: Solid) -> Solid {
    Solid::new(m.v.iter().map(|p| [p[2], p[0], p[1]]).collect(), m.f, "")
}

/// A stack built along its third axis turned onto y: (u, v, w) -> (u, -w, v), a turn.
pub(crate) fn onto_y(m: Solid) -> Solid {
    Solid::new(m.v.iter().map(|p| [p[0], -p[2], p[1]]).collect(), m.f, "")
}

fn params(extra: Vec<Param>) -> Vec<Param> {
    let mut p = extra;
    p.push(Param::flag("motor", "Motor", true).help("The motor itself, to place in your design"));
    p.push(Param::flag("cutouts", "Cut-outs for a mount", false)
        .help("One more object, in the same place: subtract it from your mount for the shaft, the screws and (where it sits in a pocket) the body"));
    p.push(Param::num("clearance", "Clearance", 0.3, 0.0, 3.0, 0.1).unit("mm").show(json!({"cutouts": [true]}))
        .help("How much bigger than the motor the cut-outs are, all round"));
    p.push(Param::num("reach", "Cut-out reach", 10.0, 1.0, 50.0, 1.0).unit("mm").show(json!({"cutouts": [true]}))
        .help("How far the shaft and screw holes reach out past the motor: at least through your wall"));
    p
}

pub fn makers() -> Vec<Maker> {
    vec![
        Maker::new("mod_nema17", "NEMA 17 stepper", "Motors",
            "The NEMA 17 stepper motor (42.3 mm square, 31 mm M3 screw pattern, 22 mm pilot, 5 mm D shaft), its face at z = 0 and the shaft up. Cut-outs: the pilot and the screw holes, up through a plate on the face.",
            params(vec![Param::choice("length", "Body length", "40", &[("34", "34 mm (short)"), ("40", "40 mm"), ("48", "48 mm (long)")])]),
            false, &[], nema17).module(),
        Maker::new("mod_n20", "N20 gear motor", "Motors",
            "The N20 micro metal gear motor (12 x 10 mm, 3 mm D shaft, two M1.6 holes), from Pololu's drawing; the shaft along +x. Cut-outs: a pocket for the body, the shaft and screw holes out through the wall in front.",
            params(vec![]), false, &[], n20).module(),
        Maker::new("mod_tt", "TT gear motor", "Motors",
            "The yellow TT gear motor (70 x 22.4 x 18.6 mm, double-D shaft out both sides), from Adafruit's drawing; lying on its side, the shafts along y. Cut-outs: the two mounting holes, the tab's hole and the shafts, out through both sides.",
            params(vec![]), false, &[], tt).module(),
    ]
}

fn finish(name: &str, v: &Values, body: impl FnOnce() -> Result<Solid, String>, cut: impl FnOnce(f64, f64) -> Result<Solid, String>) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    if v.b("motor") {
        let mut m = body()?;
        m.name = name.to_string();
        out.push(m);
    }
    if v.b("cutouts") {
        let mut m = cut(v.f("clearance"), v.f("reach"))?;
        m.name = format!("{name} cut-outs");
        out.push(m);
    }
    if out.is_empty() {
        return Err("choose the motor, its cut-outs or both".into());
    }
    Ok(out)
}

// --- NEMA 17 -----------------------------------------------------------------------------------

const NEMA_SIDE: f64 = 42.3;
const NEMA_HOLES: f64 = 31.0;

fn nema17(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let l: f64 = v.s("length").parse().unwrap_or(40.0);
    let holes = |r: f64| -> Vec<Ring> {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(sx, sy)| circle(r, sx * NEMA_HOLES / 2.0, sy * NEMA_HOLES / 2.0, Some(24))).collect()
    };
    let body = || {
        // the square with its corners cut off: 50 mm across them
        let h = NEMA_SIDE / 2.0;
        let c = (2.0 * h - 25.0 * 2f64.sqrt()).max(0.0);   // how far each corner is cut back along a side
        let sq: Ring = vec![[-h + c, -h], [h - c, -h], [h, -h + c], [h, h - c], [h - c, h], [-h + c, h], [-h, h - c], [-h, -h + c]];
        let layers: Vec<Layer> = vec![
            (-l, -4.5, vec![shape1(sq.clone())]),
            (-4.5, 0.0, vec![shape(sq.clone(), holes(1.5))]),                       // M3, tapped 4.5 deep
            (-0.1, 2.0, vec![shape1(circle(11.0, 0.0, 0.0, None))]),                 // pilot
            (1.9, 24.0, vec![shape1(flattened(2.5, [0.0, 0.0], 2.0, false))]),       // 5 mm D shaft
            (-l + 1.5, -l + 9.5, vec![shape1(rect(-8.0, 8.0, h - 0.5, h + 3.5))]), // connector
        ];
        stack(&layers, "")
    };
    let cut = |c: f64, reach: f64| {
        let mut rings = vec![circle(11.0 + c, 0.0, 0.0, None)];
        rings.extend(holes(1.7 + c / 2.0));
        stack(&[(-0.5, reach, rings.into_iter().map(shape1).collect())], "")
    };
    finish(&format!("NEMA 17 stepper ({l} mm)"), v, body, cut)
}

// --- N20 -----------------------------------------------------------------------------------------

/// Built along x (u = y, v = z about the shaft, w = x), the gearbox face at x = 0, then lifted
/// so the motor rests on the plate.
fn n20(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let lift = |m: Solid| {
        let m = onto_x(m);
        Solid::new(m.v.iter().map(|p| [p[0], p[1], p[2] + 5.0]).collect(), m.f, "")
    };
    let screws = |r: f64| vec![circle(r, -4.5, 0.0, Some(16)), circle(r, 4.5, 0.0, Some(16))];
    let body = || {
        let gearbox = rect(-6.0, 6.0, -5.0, 5.0);
        let layers: Vec<Layer> = vec![
            (-9.0, -3.0, vec![shape1(gearbox.clone())]),
            (-3.0, 0.0, vec![shape(gearbox, screws(0.8))]),                          // 2 x M1.6
            (-24.1, -8.9, vec![shape1(flattened(6.0, [0.0, 0.0], 5.0, true))]),      // the can
            (-25.6, -24.0, vec![shape1(rect(-4.5, 4.5, -3.5, 3.5))]),                // end cap
            (-0.1, 0.7, vec![shape1(circle(2.0, 0.0, 0.0, None))]),                  // bushing
            (0.6, 10.7, vec![shape1(flattened(1.5, [0.0, 0.0], 1.0, false))]),       // 3 mm D shaft
        ];
        Ok(lift(stack(&layers, "")?))
    };
    let cut = |c: f64, reach: f64| {
        let mut front = vec![shape1(circle(2.0 + c + 0.2, 0.0, 0.0, None))];
        front.extend(screws(0.9 + c / 2.0).into_iter().map(shape1));
        let layers: Vec<Layer> = vec![
            (-25.6 - c, 0.05, vec![shape1(rect(-6.0 - c, 6.0 + c, -5.0 - c, 5.0 + c))]),
            (-0.5, reach, front),
        ];
        Ok(lift(stack(&layers, "")?))
    };
    finish("N20 gear motor", v, body, cut)
}

// --- TT ------------------------------------------------------------------------------------------

/// Adafruit's drawing: the motor's back at x = 0, the can to 28.2, the gearbox 37 long, the tab
/// 4.8 more; 22.44 tall (z), 18.6 thick (y), the shafts through it 8.7 and 9.3 out.
const TT_BOX: (f64, f64) = (28.2, 65.2);
const TT_H: f64 = 22.44;
const TT_T: f64 = 18.6;
const TT_SHAFT: P2 = [50.75, TT_H / 2.0];
const TT_MOUNTS: [P2; 2] = [[39.5, TT_H / 2.0 - 8.8], [39.5, TT_H / 2.0 + 8.8]];
const TT_TAB_HOLE: P2 = [67.6, 12.3];

fn tt(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let body = || {
        // gearbox, tab and shafts, built across the thickness (u = x, v = z, w = y)
        let mounts: Vec<Ring> = TT_MOUNTS.iter().map(|p| circle(1.5, p[0], p[1], Some(20))).collect();
        let layers: Vec<Layer> = vec![
            (-TT_T / 2.0, TT_T / 2.0, vec![shape(rect(TT_BOX.0, TT_BOX.1, 0.0, TT_H), mounts)]),
            (-1.4, 1.4, vec![shape(rect(TT_BOX.1 - 0.1, 70.0, 7.3, 17.3), vec![circle(1.5, TT_TAB_HOLE[0], TT_TAB_HOLE[1], Some(20))])]),
            (-TT_T / 2.0 - 9.3, TT_T / 2.0 + 8.7, vec![shape1(flattened(2.7, TT_SHAFT, 1.85, true))]),
        ];
        let gearbox = onto_y(stack(&layers, "")?);
        // the motor's can and end cap, built along x (u = y, v = z, w = x)
        let can: Vec<Layer> = vec![
            (3.0, TT_BOX.0 + 0.2, vec![shape1(flattened_y(10.2, TT_H / 2.0, 9.5))]),
            (0.0, 3.1, vec![shape1(rect(-7.5, 7.5, TT_H / 2.0 - 6.37, TT_H / 2.0 + 6.37))]),
        ];
        let can = onto_x(stack(&can, "")?);
        boolean(&[gearbox], &[can], Op::Union, true, "")
    };
    let cut = |c: f64, reach: f64| {
        let side = TT_T / 2.0 + reach;
        let mut through: Vec<Ring> = TT_MOUNTS.iter().map(|p| circle(1.6 + c / 2.0, p[0], p[1], Some(20))).collect();
        through.push(circle(2.7 + 1.0 + c, TT_SHAFT[0], TT_SHAFT[1], None));
        let layers: Vec<Layer> = vec![
            (-side, side, through.into_iter().map(shape1).collect()),
            (-1.4 - reach, 1.4 + reach, vec![shape1(circle(1.6 + c / 2.0, TT_TAB_HOLE[0], TT_TAB_HOLE[1], Some(20)))]),
        ];
        Ok(onto_y(stack(&layers, "")?))
    };
    finish("TT gear motor", v, body, cut)
}

/// The TT's can across its axis (u = y, v = z): round, flattened to |y| <= h.
fn flattened_y(r: f64, cz: f64, h: f64) -> Ring {
    circle(r, 0.0, cz, None).into_iter().map(|p| [p[0].clamp(-h, h), p[1]]).collect()
}

