//! Structural (its own menu): framing to build with.
//!
//! 20-series aluminium extrusion (2020, 2040, 4040): a grid of 20 mm cells, each with a centre
//! bore, a slot in every outside face (T-slot or V-slot), and a hollow where two cells meet.
//! Drawn from the profile's common dimensions (6.2 mm slot openings, 1.8 mm lips, 4.2 mm bores
//! for an M5 tap): close to every brand's, not any one brand's exact section.
//!
//! T-nuts for the same 6 mm slot: the sliding kind (slid in from an end, a neck in the opening)
//! and the hammer-head kind (dropped in, turned a quarter to lock), M3 to M5.

use std::f64::consts::{FRAC_PI_2, PI};

use crate::boolean::boolean;
use crate::geom::{circle, minus, rrect, shape, shape1};
use crate::motors::{onto_x, onto_y};
use crate::{Inputs, Maker, Param, Values};
use arrange::Op;
use forms::layers::{stack, Layer};
use forms::{Ring, Shape, Solid, P2};

const CELL: f64 = 20.0;

pub fn makers() -> Vec<Maker> {
    let ext = |id, name, help, make| {
        Maker::new(id, name, "Extrusion", help, vec![
            Param::num("length", "Length", 100.0, 1.0, 3000.0, 1.0).unit("mm"),
            Param::choice("profile", "Profile", "tslot", &[("tslot", "T-slot"), ("vslot", "V-slot")])
                .help("T-slot: square slot openings. V-slot: the openings chamfered at 45° for V-wheels to run in"),
            Param::num("bore", "Centre bores", 4.2, 0.0, 8.0, 0.1).unit("mm").help("4.2 mm to tap for an M5 end screw; 0 for solid"),
            Param::choice("axis", "Lying along", "z", &[("z", "Z (standing)"), ("x", "X (lying on the plate)")]),
        ], false, &[], make).structural()
    };
    vec![
        ext("ext_2020", "2020 extrusion",
            "20 x 20 mm aluminium extrusion with a slot in each face (T-slot or V-slot), cut to length. Common dimensions, close to every brand's.",
            e2020 as fn(&Values, &Inputs) -> Result<Vec<Solid>, String>),
        ext("ext_2040", "2040 extrusion",
            "20 x 40 mm aluminium extrusion: six slots (two on each wide face), two bores, cut to length. Common dimensions, close to every brand's.",
            e2040),
        ext("ext_4040", "4040 extrusion",
            "40 x 40 mm aluminium extrusion: eight slots (two on each face), four bores, cut to length. Common dimensions, close to every brand's.",
            e4040),
        Maker::new("tnut", "T-nut", "Extrusion",
            "A T-nut for the 6 mm slot of 2020, 2040 and 4040 extrusion: sliding (in from an end) or hammer-head (dropped in, turned a quarter). Placed as it sits in a slot whose face is at z = 0.",
            vec![
                Param::choice("kind", "Kind", "sliding", &[("sliding", "Sliding"), ("hammer", "Hammer-head (drop-in)")])
                    .help("Sliding: goes in from the end of the extrusion. Hammer-head: drops into the slot anywhere and locks when turned"),
                Param::choice("thread", "Thread", "m5", &[("m3", "M3"), ("m4", "M4"), ("m5", "M5")]).help("The hole is drawn at the thread's size"),
                Param::num("length", "Length", 10.0, 6.0, 40.0, 0.5).unit("mm").show(serde_json::json!({"kind": ["sliding"]})),
            ],
            false, &[], tnut).structural(),
        bracket_maker("ext_bracket").structural(),
        endcap_maker("ext_endcap").structural(),
    ]
}

/// The corner bracket and end cap for the Makers menu too (same makers for now; their settings
/// there may grow apart later).
pub fn for_makers_menu() -> Vec<Maker> {
    vec![bracket_maker("mk_ext_bracket"), endcap_maker("mk_ext_endcap")]
}

fn bracket_maker(id: &'static str) -> Maker {
    Maker::new(id, "Extrusion corner bracket", "Extrusion",
        "A printable L bracket for the inside corner of two 20-series extrusions: a screw hole in each leg, gussets along both sides, keys that sit in the slots. Its outer faces are at x = 0 and z = 0.",
        vec![
            Param::num("leg", "Leg length", 20.0, 10.0, 80.0, 1.0).unit("mm"),
            Param::num("width", "Width", 20.0, 10.0, 60.0, 1.0).unit("mm").help("20 to match a 20 mm face"),
            Param::num("thickness", "Thickness", 4.0, 2.0, 10.0, 0.5).unit("mm"),
            Param::num("hole", "Screw hole", 5.5, 0.0, 8.0, 0.1).unit("mm").help("5.5 mm for M5; 0 for none"),
            Param::flag("gussets", "Gussets", true),
            Param::num("gusset", "Gusset thickness", 2.5, 1.0, 6.0, 0.5).unit("mm").show(serde_json::json!({"gussets": [true]})),
            Param::flag("keys", "Slot keys", true).help("A tongue under each leg that sits in the extrusion's slot opening, keeping the bracket square"),
        ],
        false, &[], bracket)
}

fn endcap_maker(id: &'static str) -> Maker {
    Maker::new(id, "Extrusion end cap", "Extrusion",
        "A printable cap for the end of a 2020, 2040 or 4040 extrusion: a plate the size of the profile with tabs that push into the slot openings. Printed plate down.",
        vec![
            Param::choice("size", "Extrusion", "2020", &[("2020", "2020"), ("2040", "2040"), ("4040", "4040")]),
            Param::num("thickness", "Plate thickness", 2.0, 0.8, 8.0, 0.2).unit("mm"),
            Param::num("depth", "Tab depth", 5.0, 0.0, 20.0, 0.5).unit("mm").help("How far the tabs go into the slots; 0 for a flat plate"),
            Param::num("fit", "Tab clearance", 0.2, -0.2, 1.0, 0.05).unit("mm").help("Taken off each side of the tabs: more for an easier push, less for a tighter grip"),
            Param::flag("holes", "Holes for end screws", false).help("A hole over each centre bore, for a screw into the extrusion's end"),
        ],
        false, &[], endcap)
}

fn bracket(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (l, w, t) = (v.f("leg"), v.f("width"), v.f("thickness"));
    if l < t + 4.0 {
        return Err("the legs must be longer than the bracket is thick".into());
    }
    let rect = |x0: f64, x1: f64, y0: f64, y1: f64| -> Ring { vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]] };
    // built across its width (u = x, v = z, w = y)
    let mut layers: Vec<Layer> = vec![(-w / 2.0, w / 2.0, vec![shape1(rect(0.0, l, 0.0, t)), shape1(rect(0.0, t, 0.0, l))])];
    if v.b("gussets") {
        let g = v.f("gusset").min(w / 2.0);
        let tip = t + (l - t) * 0.85;
        let tri = vec![shape1(vec![[t - 0.1, t - 0.1], [tip, t - 0.1], [t - 0.1, tip]])];
        layers.push((-w / 2.0, -w / 2.0 + g, tri.clone()));
        layers.push((w / 2.0 - g, w / 2.0, tri));
    }
    if v.b("keys") {
        layers.push((-2.9, 2.9, vec![shape1(rect(0.5, l, -1.5, 0.05)), shape1(rect(-1.5, 0.05, 0.5, l))]));
    }
    let mut m = onto_y(stack(&layers, "")?);
    let hole = v.f("hole");
    if hole > 0.0 {
        let at = t + (l - t) / 2.0;
        let down = stack(&[(-2.0, t + 0.5, vec![shape1(circle(hole / 2.0, at, 0.0, None))])], "")?;
        // along x: built with u = y, v = z, w = x
        let across = onto_x(stack(&[(-2.0, t + 0.5, vec![shape1(circle(hole / 2.0, 0.0, at, None))])], "")?);
        m = boolean(&[m], &[down, across], Op::Subtract, true, "")?;
    }
    m.name = "Extrusion corner bracket".into();
    Ok(vec![m])
}

fn endcap(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (nx, ny) = match v.s("size") {
        "2040" => (1, 2),
        "4040" => (2, 2),
        _ => (1, 1),
    };
    let (t, depth, fit) = (v.f("thickness"), v.f("depth"), v.f("fit"));
    let centre = |i: usize, j: usize| [CELL * (i as f64 - (nx as f64 - 1.0) / 2.0), CELL * (j as f64 - (ny as f64 - 1.0) / 2.0)];
    let h = CELL / 2.0;
    let tab: Ring = vec![[-3.1 + fit, h - 1.7], [3.1 - fit, h - 1.7], [3.1 - fit, h - 0.05], [-3.1 + fit, h - 0.05]];
    let (mut tabs, mut holes) = (Vec::new(), Vec::new());
    for i in 0..nx {
        for j in 0..ny {
            let c = centre(i, j);
            for (k, (di, dj)) in [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
                let (ni, nj) = (i as i32 + di, j as i32 + dj);
                let inside = ni >= 0 && nj >= 0 && (ni as usize) < nx && (nj as usize) < ny;
                if !inside {
                    tabs.push(shape1(placed(&tab, FRAC_PI_2 * (k as f64 - 1.0), c)));
                }
            }
            if v.b("holes") {
                holes.push(circle(2.75, c[0], c[1], None));
            }
        }
    }
    let (w, hh) = (CELL * nx as f64, CELL * ny as f64);
    let mut layers: Vec<Layer> = vec![(0.0, t, vec![shape(rrect(w, hh, 1.0, 0.0, 0.0, None), holes)])];
    if depth > 0.0 {
        layers.push((t - 0.01, t + depth, tabs));
    }
    let mut m = stack(&layers, "")?;
    m.name = format!("{} end cap", v.s("size"));
    Ok(vec![m])
}


fn e2020(v: &Values, i: &Inputs) -> Result<Vec<Solid>, String> {
    extrusion(v, i, 1, 1, "2020")
}

fn e2040(v: &Values, i: &Inputs) -> Result<Vec<Solid>, String> {
    extrusion(v, i, 1, 2, "2040")
}

fn e4040(v: &Values, i: &Inputs) -> Result<Vec<Solid>, String> {
    extrusion(v, i, 2, 2, "4040")
}

/// The slot in a cell's face at y = +CELL / 2, as the region to take away (reaching 1 mm past the face).
fn slot(v_slot: bool) -> Ring {
    let h = CELL / 2.0;
    // the cavity behind the lips: widening under them, then narrowing to the floor 6.1 mm in
    let mut right: Vec<P2> = vec![[2.8, h - 6.1], [5.6, h - 3.0], [5.6, h - 1.8], [3.1, h - 1.8]];
    if v_slot {
        // a 45° chamfer from the lip out to the face (the opening 9.2 mm wide there)
        right.extend([[3.1, h - 1.45], [4.6 + 1.0, h + 1.0]]);
    } else {
        right.push([3.1, h + 1.0]);
    }
    // anticlockwise: up the right-hand side, back down the mirrored left
    let mut ring = right.clone();
    ring.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
    ring
}

/// A ring turned by `a` about the origin, then moved to c.
fn placed(r: &Ring, a: f64, c: P2) -> Ring {
    let (cs, sn) = (a.cos(), a.sin());
    r.iter().map(|p| [c[0] + cs * p[0] - sn * p[1], c[1] + sn * p[0] + cs * p[1]]).collect()
}

/// The section of an nx x ny grid of cells, centred on the origin.
fn section(nx: usize, ny: usize, v_slot: bool, bore: f64) -> Vec<Shape> {
    let centre = |i: usize, j: usize| [CELL * (i as f64 - (nx as f64 - 1.0) / 2.0), CELL * (j as f64 - (ny as f64 - 1.0) / 2.0)];
    let (outer, inner) = (slot(v_slot), slot(false));
    let mut cuts: Vec<Shape> = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            let c = centre(i, j);
            // faces +x, +y, -x, -y: turned from the +y face by -90°, 0, 90°, 180°
            for (k, (di, dj)) in [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
                let a = FRAC_PI_2 * (k as f64 - 1.0);
                let (ni, nj) = (i as i32 + di, j as i32 + dj);
                let inside = ni >= 0 && nj >= 0 && (ni as usize) < nx && (nj as usize) < ny;
                // where two cells meet, their facing slots (plain, overlapping) make one hollow
                cuts.push(shape1(placed(if inside { &inner } else { &outer }, a, c)));
            }
            if bore > 0.0 {
                cuts.push(shape1(circle(bore / 2.0, c[0], c[1], None)));
            }
        }
    }
    let (w, h) = (CELL * nx as f64, CELL * ny as f64);
    minus(&[shape1(rrect(w, h, 1.0, 0.0, 0.0, None))], &[&cuts])
}

fn extrusion(v: &Values, _: &Inputs, nx: usize, ny: usize, size: &str) -> Result<Vec<Solid>, String> {
    let length = v.f("length");
    let mut m = stack(&[(0.0, length, section(nx, ny, v.s("profile") == "vslot", v.f("bore")))], "")?;
    if v.s("axis") == "x" {
        // z onto x (a turn: the faces keep their winding), resting on the plate
        m.v = m.v.iter().map(|p| [p[2], p[0], p[1] + CELL * ny as f64 / 2.0]).collect();
    }
    m.name = format!("{size} extrusion {} mm", fmt(length));
    Ok(vec![m])
}

fn fmt(x: f64) -> String {
    let s = format!("{x:.1}");
    s.trim_end_matches(".0").to_string()
}

/// A T-nut's cross-section across the slot (a across, z up, the slot's face at z = 0): a body
/// just under the lips that tapers to fit the cavity, and for a sliding nut a neck up into the
/// opening. `half` is the body's half width.
fn nut_profile(half: f64, neck: bool) -> Ring {
    let mut r: Ring = vec![[-3.0, -4.6], [3.0, -4.6], [half, -3.0], [half, -1.85]];
    if neck {
        r.extend([[2.9, -1.85], [2.9, -0.2], [-2.9, -0.2], [-2.9, -1.85]]);
    }
    r.extend([[-half, -1.85], [-half, -3.0]]);
    r
}

fn tnut(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let hole = match v.s("thread") {
        "m3" => 3.0,
        "m4" => 4.0,
        _ => 5.0,
    };
    let hammer = v.s("kind") == "hammer";
    // the cross-section run along the nut, a little longer than the outline it is then cut to
    let (prism, plan) = if hammer {
        // its length lies across the slot once turned, so the section is taken along it
        let p = stack(&[(-3.4, 3.4, vec![shape1(nut_profile(5.4, false))])], "")?;
        // (a, z, w) -> (x = a, y = -w, z): a turn
        let p = Solid::new(p.v.iter().map(|q| [q[0], -q[2], q[1]]).collect(), p.f, "");
        // 10.4 x 5.8, two opposite corners rounded so it turns one way only
        let (hx, hy) = (5.2, 2.9);
        let n = 16;
        let mut ring: Ring = vec![[hx, -hy]];
        ring.extend((0..=n).map(|k| {
            let a = FRAC_PI_2 * k as f64 / n as f64;
            [hx - hy + hy * a.cos(), hy * a.sin()]
        }));
        ring.push([-hx, hy]);
        ring.extend((0..=n).map(|k| {
            let a = PI + FRAC_PI_2 * k as f64 / n as f64;
            [-hx + hy + hy * a.cos(), hy * a.sin()]
        }));
        (p, ring)
    } else {
        let l = v.f("length");
        let p = stack(&[(-l / 2.0 - 0.5, l / 2.0 + 0.5, vec![shape1(nut_profile(5.2, true))])], "")?;
        // (a, z, w) -> (x = w, y = a, z): a turn
        let p = Solid::new(p.v.iter().map(|q| [q[2], q[0], q[1]]).collect(), p.f, "");
        (p, rrect(l, 11.0, 0.0, 0.0, 0.0, None))
    };
    let cutter = stack(&[(-5.0, 0.5, vec![shape(plan, vec![circle(hole / 2.0, 0.0, 0.0, None)])])], "")?;
    let mut m = boolean(&[prism], &[cutter], Op::Intersect, true, "")?;
    m.name = format!("T-nut {} {}", v.s("thread").to_uppercase(), if hammer { "hammer-head" } else { "sliding" });
    Ok(vec![m])
}
