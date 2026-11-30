//! GoPro mounts: the camera side (two fingers) and the base side (three fingers) of the standard
//! GoPro mount, on a plate to join onto your own part. Drawn from the interface's common
//! dimensions: 3 mm fingers 15 mm wide with rounded ends, about 3.2 mm gaps, a 5 mm screw.
//!
//! Each finger is a flat profile (a rounded tab with the screw hole) stacked along the screw's
//! axis, so the part comes straight out of the layer stack; it is then turned so the plate lies
//! on the build plate, the screw runs along X and the fingers stand up in Z.

use std::f64::consts::PI;

use serde_json::json;

use crate::geom::{circle, rrect, shape, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::{Ring, Solid};

/// A finger's width, and the radius of its rounded end.
const WIDTH: f64 = 15.0;

fn params(nut: bool) -> Vec<Param> {
    let mut p = vec![
        Param::num("finger", "Finger thickness", 3.0, 2.0, 5.0, 0.1).unit("mm").help("GoPro's fingers are 3 mm thick"),
        Param::num("gap", "Gap between fingers", 3.2, 2.0, 6.0, 0.1).unit("mm")
            .help("Room for the other side's fingers: a little more than their thickness. Use the same values on both sides"),
        Param::num("hole", "Screw hole", 5.2, 3.0, 8.0, 0.1).unit("mm").help("For GoPro's M5 thumb screw"),
        Param::num("height", "Hole height", 9.0, 8.0, 40.0, 0.5).unit("mm")
            .help("From the top of the plate to the middle of the hole. At least 8 mm, so the other side can swing past the plate"),
        Param::num("length", "Plate length", 20.0, 0.0, 200.0, 1.0).unit("mm").help("Along the screw. Never shorter than the fingers need"),
        Param::num("plate_width", "Plate width", 20.0, 0.0, 200.0, 1.0).unit("mm").help("Across the fingers. Never narrower than the fingers"),
        Param::num("thickness", "Plate thickness", 3.0, 1.0, 20.0, 0.5).unit("mm"),
    ];
    if nut {
        p.push(Param::flag("nut", "Nut trap", true).help("A round boss on the outside of an outer finger, with a hexagonal pocket that holds an M5 nut"));
        p.push(Param::flag("strong", "Stronger trap", false).show(json!({"nut": [true]}))
            .help("Thicken the whole outer finger instead of adding a boss: more material where these mounts usually break"));
        p.push(Param::num("nut_size", "Nut across flats", 8.2, 6.0, 12.0, 0.1).unit("mm")
            .help("8 mm for an M5 nut, plus a little room").show(json!({"nut": [true]})));
    }
    p
}

pub fn makers() -> Vec<Maker> {
    vec![
        Maker::new("gopro_cam", "Camera Side", "GoPro",
            "The camera side of a GoPro mount (two fingers, as on the camera's frame) on a plate: join it onto your part.",
            params(false), false, &["GoPro mount (camera side)"], cam_side),
        Maker::new("gopro_base", "Base Side", "GoPro",
            "The base side of a GoPro mount (three fingers, as on a stick, clip or helmet mount) on a plate: join it onto your part.",
            params(true), false, &["GoPro mount (base side)"], base_side),
    ]
}

fn cam_side(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (t, g) = sizes(v)?;
    // two fingers either side of a gap that takes the base side's middle finger
    let fingers = vec![(-g / 2.0 - t, -g / 2.0), (g / 2.0, g / 2.0 + t)];
    Ok(vec![mount(v, &fingers, None)?])
}

fn base_side(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (t, g) = sizes(v)?;
    let mut fingers = vec![(-t / 2.0 - g - t, -t / 2.0 - g), (-t / 2.0, t / 2.0), (t / 2.0 + g, t / 2.0 + g + t)];
    let mut nut = None;
    if v.b("nut") {
        // a boss (or, stronger, the whole finger) reaching 4 mm past the last finger, the pocket
        // running from 1.2 mm into the finger out through it
        let af = v.f("nut_size");
        let depth = 4.0;
        let outer = fingers[2].1;
        let boss = if v.b("strong") {
            fingers[2].1 = outer + depth;
            None
        } else {
            Some((outer, outer + depth))
        };
        nut = Some(Nut { w0: outer - t + 1.2, w1: outer + depth, af, boss });
    }
    Ok(vec![mount(v, &fingers, nut)?])
}

fn sizes(v: &Values) -> Result<(f64, f64), String> {
    let (t, g) = (v.f("finger"), v.f("gap"));
    if g < t {
        return Err("the gap must be at least the finger thickness, or the two sides will not fit together".into());
    }
    Ok((t, g))
}

/// A hexagonal pocket around the hole from w0 to w1 along the screw, and the round boss it may sit in.
struct Nut {
    w0: f64,
    w1: f64,
    /// across flats
    af: f64,
    boss: Option<(f64, f64)>,
}

/// Fingers at these spans along the screw (w), on the plate, with an optional nut trap.
fn mount(v: &Values, fingers: &[(f64, f64)], nut: Option<Nut>) -> Result<Solid, String> {
    let base = v.f("thickness");
    let centre = base + v.f("height");
    let hole = vec![circle(v.f("hole") / 2.0, 0.0, centre, None)];
    let tab = finger(centre);
    let (lo, hi) = (fingers[0].0, fingers[fingers.len() - 1].1);
    let half = v.f("length") / 2.0;
    let (w0, w1) = (lo.min(-half), hi.max(half));
    let width = v.f("plate_width").max(WIDTH);
    let plate = vec![shape1(rrect(width, base, 0.0, 0.0, base / 2.0, None))];
    let mut layers: Vec<Layer> = vec![(w0, w1, plate)];
    let mut pieces: Vec<(f64, f64, Ring)> = fingers.iter().map(|&(a, b)| (a, b, tab.clone())).collect();
    if let Some(Nut { af, boss: Some((b0, b1)), .. }) = nut {
        // round, a wall of 1.6 mm around the nut's corners
        let r = (af / 2.0 / (PI / 6.0).cos() + 1.6).min(WIDTH / 2.0);
        pieces.push((b0, b1, circle(r, 0.0, centre, None)));
    }
    for (a, b, outline) in pieces {
        match &nut {
            Some(n) if a < n.w1 && n.w0 < b => {
                // in pieces: plain, then with the nut's pocket
                if a < n.w0 {
                    layers.push((a, n.w0, vec![shape(outline.clone(), hole.clone())]));
                }
                layers.push((n.w0.max(a), n.w1.min(b), vec![shape(outline, vec![hexagon(n.af, 0.0, centre)])]));
            }
            _ => layers.push((a, b, vec![shape(outline, hole.clone())])),
        }
    }
    let flat = stack(&layers, "")?;
    // (across, up, along the screw) -> (x along the screw, y across, z up): a turn, faces keep their winding
    Ok(Solid::new(flat.v.iter().map(|p| [p[2], p[0], p[1]]).collect(), flat.f, ""))
}

/// A finger's outline, anticlockwise: straight sides from the plate's underside up to the hole's
/// centre, then a half circle over the top.
fn finger(centre: f64) -> Ring {
    let r = WIDTH / 2.0;
    let n = 48;
    let mut ring: Ring = vec![[-r, 0.0]];
    ring.extend((0..=n).map(|k| {
        let a = PI * k as f64 / n as f64;
        [r * a.cos(), centre + r * a.sin()]
    }));
    ring.insert(1, [r, 0.0]);
    ring
}

/// A hexagon this far across its flats, anticlockwise, flats top and bottom.
fn hexagon(af: f64, cx: f64, cy: f64) -> Ring {
    let r = af / 2.0 / (PI / 6.0).cos();
    (0..6).map(|k| {
        let a = PI / 3.0 * k as f64;
        [cx + r * a.cos(), cy + r * a.sin()]
    }).collect()
}
