//! Hardware for the Structural menu: bearings (608, LM8UU), smooth rod, heat-set inserts and
//! zip-tie anchors. Bearings and rod are standard sizes (608: 8 x 22 x 7; LM8UU: 8 x 15 x 24
//! with its retaining-ring grooves); the inserts use common published sizes for 3D printing
//! (check your brand's), each with the pocket to print for it. The anchor is a printable part.

use std::f64::consts::PI;

use serde_json::json;

use crate::geom::{circle, shape, shape1};
use crate::motors::onto_x;
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::{Ring, Shape, Solid};

fn ring(r_out: f64, r_in: f64) -> Shape {
    shape(circle(r_out, 0.0, 0.0, None), vec![circle(r_in, 0.0, 0.0, None)])
}

fn disc(r: f64) -> Shape {
    shape1(circle(r, 0.0, 0.0, None))
}

fn axis_param() -> Param {
    Param::choice("axis", "Lying along", "z", &[("z", "Z (standing)"), ("x", "X (lying on the plate)")])
}

/// A part built standing along z, laid along x (resting on the plate) if asked; `r` is its
/// largest radius.
fn laid(m: Solid, v: &Values, r: f64) -> Solid {
    if v.s("axis") != "x" {
        return m;
    }
    let m = onto_x(m);
    // onto_x takes (u, v, w) to (w, u, v): the axis is now x, the old x is y, the old y is z
    Solid::new(m.v.iter().map(|p| [p[0], p[1], p[2] + r]).collect(), m.f, "")
}

fn pocket_params(label: &'static str, help: &'static str, fit: f64) -> Vec<Param> {
    vec![
        Param::flag("pocket", label, false).help(help),
        Param::num("fit", "Pocket clearance", fit, -0.5, 1.0, 0.05).unit("mm").show(json!({"pocket": [true]}))
            .help("Added to the diameter: a little for a press fit in a print, more to slide in"),
        Param::num("reach", "Reach", 10.0, 0.0, 100.0, 1.0).unit("mm").show(json!({"pocket": [true]}))
            .help("How far the pocket's opening and the shaft's clearance hole reach past the part"),
    ]
}

pub fn makers() -> Vec<Maker> {
    let mut b608 = vec![Param::flag("bearing", "Bearing", true)];
    b608.extend(pocket_params("Pocket", "One more object, in the same place: subtract it from your part for the bearing's seat, open on top, with a clearance hole for the shaft through it", 0.1));
    let mut lm8 = vec![Param::flag("bearing", "Bearing", true), axis_param()];
    lm8.extend(pocket_params("Pocket", "One more object, in the same place: subtract it from your clamp for the bearing's seat, with a clearance hole for the rod through both ends", 0.2));
    let mut rod = vec![
        Param::num("length", "Length", 200.0, 5.0, 2000.0, 1.0).unit("mm"),
        Param::num("diameter", "Diameter", 8.0, 2.0, 25.0, 0.5).unit("mm"),
        axis_param(),
        Param::flag("rod", "Rod", true),
    ];
    rod.extend(pocket_params("Hole for it", "One more object, in the same place: a clearance hole for the rod to subtract from your parts, reaching past both ends", 0.2));
    vec![
        Maker::new("bearing_608", "608 bearing", "Bearings",
            "The 608 skate bearing: 8 mm bore, 22 mm across, 7 mm thick, shields recessed. Optionally the press-fit pocket for it.",
            b608, false, &[], bearing_608).structural(),
        Maker::new("bearing_lm8uu", "LM8UU linear bearing", "Bearings",
            "The LM8UU linear ball bearing for 8 mm rod: 15 mm across, 24 mm long, with its retaining-ring grooves. Optionally the pocket for it.",
            lm8, false, &[], lm8uu).structural(),
        Maker::new("rod_smooth", "Smooth rod", "Rod",
            "Smooth (linear) rod, 8 mm by default, cut to length, ends chamfered. Optionally a clearance hole to subtract.",
            rod, false, &[], smooth_rod).structural(),
        Maker::new("heat_insert", "Heat-set insert", "Inserts",
            "A brass heat-set threaded insert (M2 to M5, common 3D-printing sizes: check your brand's) sitting in a hole whose top is at z = 0, and the pocket to print for it.",
            vec![
                Param::choice("thread", "Thread", "m3", &[("m2", "M2"), ("m2_5", "M2.5"), ("m3", "M3"), ("m4", "M4"), ("m5", "M5")]),
                Param::num("length", "Length", 0.0, 0.0, 20.0, 0.1).unit("mm").help("0 for the common length for the thread"),
                Param::flag("insert", "Insert", true),
                Param::flag("pocket", "Pocket", true).help("One more object, in the same place: the hole to print, a little deeper than the insert, to subtract from your part"),
                Param::num("hole", "Pocket diameter", 0.0, 0.0, 12.0, 0.05).unit("mm").show(json!({"pocket": [true]}))
                    .help("0 for the usual size for the thread"),
                Param::num("reach", "Reach", 5.0, 0.0, 50.0, 1.0).unit("mm").show(json!({"pocket": [true]}))
                    .help("How far the pocket's opening reaches up past the part's face"),
            ],
            false, &[], insert).structural(),
        Maker::new("zip_anchor", "Zip-tie anchor", "Cable",
            "A printable zip-tie anchor: a pad with a bridge the tie threads under, screw holes either side (or none, to glue it down).",
            vec![
                Param::num("tie_width", "Tie width", 4.8, 1.5, 12.0, 0.1).unit("mm").help("2.5, 3.6, 4.8 and 7.6 mm are the common sizes"),
                Param::num("tie_thickness", "Tie thickness", 1.3, 0.5, 3.0, 0.1).unit("mm"),
                Param::num("size", "Pad size", 20.0, 8.0, 60.0, 0.5).unit("mm"),
                Param::num("base", "Pad thickness", 2.0, 0.8, 6.0, 0.2).unit("mm"),
                Param::num("screw", "Screw holes", 3.4, 0.0, 6.0, 0.1).unit("mm").help("Diameter of the two holes either side of the bridge; 0 for none"),
            ],
            false, &[], zip_anchor).structural(),
    ]
}

fn finish(parts: Vec<(bool, Box<dyn FnOnce() -> Result<Solid, String> + '_>, String)>) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    for (want, make, name) in parts {
        if want {
            let mut m = make()?;
            m.name = name;
            out.push(m);
        }
    }
    if out.is_empty() {
        return Err("choose at least one thing to make".into());
    }
    Ok(out)
}

fn bearing_608(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (ro, ri, w) = (11.0, 4.0, 7.0);
    let body = move || {
        let layers: Vec<Layer> = vec![
            (0.0, w, vec![ring(ro, 9.4)]),          // outer race
            (0.0, w, vec![ring(5.6, ri)]),          // inner race
            (0.3, w - 0.3, vec![ring(9.5, 5.5)]),   // the shields, a little in
        ];
        stack(&layers, "")
    };
    let (fit, reach) = (v.f("fit"), v.f("reach"));
    let seat = move || {
        let layers: Vec<Layer> = vec![
            (0.0, w + reach, vec![disc(ro + fit / 2.0)]),
            (-reach, w + reach, vec![disc(ri + 1.0)]),
        ];
        stack(&layers, "")
    };
    finish(vec![
        (v.b("bearing"), Box::new(body), "608 bearing".into()),
        (v.b("pocket"), Box::new(seat), "608 bearing pocket".into()),
    ])
}

fn lm8uu(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (ro, ri, l) = (7.5, 4.0, 24.0);
    // the grooves: 1.1 wide, down to 14.3 across, their outer edges 17.5 apart
    let (g0, g1) = ((l - 17.5) / 2.0, (l + 17.5) / 2.0);
    let body = move || {
        let layers: Vec<Layer> = vec![
            (0.0, g0, vec![ring(ro, ri)]),
            (g0, g0 + 1.1, vec![ring(7.15, ri)]),
            (g0 + 1.1, g1 - 1.1, vec![ring(ro, ri)]),
            (g1 - 1.1, g1, vec![ring(7.15, ri)]),
            (g1, l, vec![ring(ro, ri)]),
        ];
        stack(&layers, "")
    };
    let (fit, reach) = (v.f("fit"), v.f("reach"));
    let seat = move || {
        let layers: Vec<Layer> = vec![
            (0.0, l, vec![disc(ro + fit / 2.0)]),
            (-reach, l + reach, vec![disc(ri + 0.5)]),
        ];
        stack(&layers, "")
    };
    finish(vec![
        (v.b("bearing"), Box::new(move || Ok(laid(body()?, v, ro))), "LM8UU linear bearing".into()),
        (v.b("pocket"), Box::new(move || Ok(laid(seat()?, v, ro))), "LM8UU pocket".into()),
    ])
}

fn smooth_rod(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (l, d) = (v.f("length"), v.f("diameter"));
    let r = d / 2.0;
    let ch = (d * 0.06).clamp(0.2, 0.8);
    let rod = move || {
        // the chamfers as a small step each end
        let layers: Vec<Layer> = vec![(ch, l - ch, vec![disc(r)]), (0.0, l, vec![disc(r - ch)])];
        stack(&layers, "")
    };
    let (fit, reach) = (v.f("fit"), v.f("reach"));
    let hole = move || stack(&[(-reach, l + reach, vec![disc(r + fit / 2.0)])], "");
    let name = format!("{} mm smooth rod {} mm", trim(d), trim(l));
    finish(vec![
        (v.b("rod"), Box::new(move || Ok(laid(rod()?, v, r))), name.clone()),
        (v.b("pocket"), Box::new(move || Ok(laid(hole()?, v, r + fit / 2.0))), format!("{name} hole")),
    ])
}

fn trim(x: f64) -> String {
    format!("{x:.1}").trim_end_matches(".0").to_string()
}

/// (thread, outer diameter, length, pocket diameter): common sizes for 3D printing.
const INSERTS: &[(&str, f64, f64, f64, f64)] = &[
    ("m2", 2.0, 3.6, 4.0, 3.2),
    ("m2_5", 2.5, 4.0, 5.7, 3.6),
    ("m3", 3.0, 4.6, 5.7, 4.0),
    ("m4", 4.0, 6.3, 8.1, 5.6),
    ("m5", 5.0, 7.1, 9.5, 6.4),
];

fn insert(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let &(_, thread, od, std_len, std_hole) = INSERTS.iter().find(|t| t.0 == v.s("thread")).unwrap_or(&INSERTS[2]);
    let l = if v.f("length") > 0.0 { v.f("length") } else { std_len };
    let hole = if v.f("hole") > 0.0 { v.f("hole") } else { std_hole };
    let label = v.s("thread").replace('_', ".").to_uppercase();
    let body = move || {
        // knurled: a fine star, plainer at the lead-in end
        let teeth = 24;
        let star: Ring = (0..2 * teeth).map(|k| {
            let a = PI * k as f64 / teeth as f64;
            let r = if k % 2 == 0 { od / 2.0 } else { od / 2.0 - 0.25 };
            [r * a.cos(), r * a.sin()]
        }).collect();
        let bore = circle(thread / 2.0, 0.0, 0.0, None);
        let lead = (l * 0.2).min(1.0);
        let layers: Vec<Layer> = vec![
            (-l, -l + lead, vec![shape(circle(od / 2.0 - 0.3, 0.0, 0.0, None), vec![bore.clone()])]),
            (-l + lead, 0.0, vec![shape(star, vec![bore])]),
        ];
        stack(&layers, "")
    };
    let reach = v.f("reach");
    let pocket = move || stack(&[(-l - 1.0, reach.max(0.0) + 0.01, vec![disc(hole / 2.0)])], "");
    finish(vec![
        (v.b("insert"), Box::new(body), format!("{label} heat-set insert")),
        (v.b("pocket"), Box::new(pocket), format!("{label} heat-set insert pocket")),
    ])
}

fn zip_anchor(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (tw, tt, size, base, screw) = (v.f("tie_width") + 0.6, v.f("tie_thickness") + 0.5, v.f("size"), v.f("base"), v.f("screw"));
    let wall = 2.0;
    let half = tw / 2.0 + wall;
    if half * 2.0 >= size {
        return Err("the pad is too small for a bridge over this tie".into());
    }
    let rect = |x0: f64, x1: f64, y0: f64, y1: f64| -> Ring { vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]] };
    let s = size / 2.0;
    let mut holes = Vec::new();
    let flange = s - half;
    if screw > 0.0 {
        if screw + 1.6 > flange {
            return Err("no room for screw holes beside the bridge: make the pad bigger or the holes smaller (0 for none)".into());
        }
        let x = half + flange / 2.0;
        holes = vec![circle(screw / 2.0, -x, 0.0, None), circle(screw / 2.0, x, 0.0, None)];
    }
    // the tie runs along y, under the bridge (along x the bridge is `half` each side)
    let layers: Vec<Layer> = vec![
        (0.0, base, vec![shape(rect(-s, s, -s, s), holes)]),
        (base - 0.01, base + tt, vec![shape1(rect(-half, -tw / 2.0, -s, s)), shape1(rect(tw / 2.0, half, -s, s))]),
        (base + tt, base + tt + 1.6, vec![shape1(rect(-half, half, -s, s))]),
    ];
    let mut m = stack(&layers, "")?;
    m.name = format!("Zip-tie anchor ({} mm tie)", trim(v.f("tie_width")));
    Ok(vec![m])
}
