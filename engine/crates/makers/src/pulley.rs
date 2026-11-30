//! Wheels and pulleys: GT2 timing pulleys, V-groove wheels on bearings, and plain spoked wheels.

use std::f64::consts::PI;

use serde_json::json;

use crate::boolean::subtract;
use crate::geom::{circle, disc, minus, plus, rrect, shape, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::profile::round_corners;
use forms::revolve::revolve;
use forms::shapes::cylinder;
use forms::{fmt_g, radians, Ring, Shape, Solid};

/// Bearings for the V-groove wheel: outer diameter, width.
const BEARINGS: &[(&str, Option<(f64, f64)>)] = &[("none", None), ("623", Some((10.0, 4.0))), ("625", Some((16.0, 5.0))), ("608", Some((22.0, 7.0))), ("688", Some((16.0, 5.0)))];

pub fn makers() -> Vec<Maker> {
    let gt2 = json!({"kind": ["gt2"]});
    let vg = json!({"kind": ["vgroove"]});
    let vw = json!({"kind": ["vgroove", "wheel"]});
    let gw = json!({"kind": ["gt2", "wheel"]});
    let wheel = json!({"kind": ["wheel"]});
    let bearings: Vec<(&str, &str)> = BEARINGS.iter().map(|(k, _)| (*k, if *k == "none" { "None" } else { *k })).collect();
    vec![Maker::new("pulley", "Wheel / pulley", "Hardware",
        "GT2 timing pulleys (2 mm pitch belts) with flanges and a hub, V-groove wheels with a seat for a bearing each side, and plain wheels with spokes.",
        vec![
            Param::choice("kind", "Kind", "gt2", &[("gt2", "GT2 timing pulley"), ("vgroove", "V-groove wheel"), ("wheel", "Spoked wheel")]),
            Param::int("teeth", "Teeth", 20, 10, 200).show(gt2.clone()),
            Param::num("belt", "Belt width", 6.0, 3.0, 20.0, 1.0).unit("mm").show(gt2.clone()),
            Param::flag("flanges", "Flanges", true).show(gt2),
            Param::num("diameter", "Diameter", 24.0, 8.0, 400.0, 1.0).unit("mm").show(vw.clone()),
            Param::num("width", "Width", 12.0, 2.0, 100.0, 0.5).unit("mm").show(vw),
            Param::num("groove", "Groove depth", 2.5, 0.5, 20.0, 0.5).unit("mm").show(vg.clone()),
            Param::num("angle", "Groove angle", 90.0, 30.0, 150.0, 5.0).unit("°").show(vg.clone()),
            Param::choice("bearing", "Bearing", "625", &bearings).show(vg)
                .help("A seat for one each side; the bore between them fits the bearing's shaft"),
            Param::int("spokes", "Spokes (0 = solid)", 5, 0, 24).show(wheel.clone()),
            Param::num("rim", "Rim", 4.0, 1.0, 50.0, 0.5).unit("mm").show(wheel),
            Param::num("bore", "Bore", 5.0, 0.0, 100.0, 0.1).unit("mm").help("Shaft hole diameter (0 for none)"),
            Param::num("hub", "Hub height", 7.0, 0.0, 50.0, 0.5).unit("mm").show(gw.clone()),
            Param::num("hub_d", "Hub diameter", 16.0, 4.0, 200.0, 0.5).unit("mm").show(gw.clone()),
            Param::flag("setscrew", "Set screw hole (M3)", false).show(gw).help("A radial hole through the hub; slower to make"),
        ],
        false, &["Pulley"], make)]
}

/// The toothed outline of a GT2 (2 mm pitch) pulley. The pitch line sits 0.254 mm outside the
/// tips; each groove is the belt tooth's 0.555 mm round end, 0.75 mm deep, with eased edges.
pub fn gt2_outline(teeth: i64) -> Result<Vec<Shape>, String> {
    let pd = teeth as f64 * 2.0 / PI;
    let od = pd - 0.508;
    let grooves: Vec<Shape> = (0..teeth).map(|k| {
        let a = 2.0 * PI * k as f64 / teeth as f64;
        let rr = od / 2.0 - 0.75 + 0.555;
        shape1(circle(0.555, rr * a.cos(), rr * a.sin(), Some(24)))
    }).collect();
    let body = minus(&[shape1(circle(od / 2.0, 0.0, 0.0, Some((teeth as usize * 12).max(96))))], &[&grooves]);
    round_corners(&body, 0.12)
}

/// A rectangle from the centre out to `length` along `angle`.
fn bar(length: f64, width: f64, angle: f64) -> Ring {
    let (c, s) = (angle.cos(), angle.sin());
    rrect(length, width, 0.0, length / 2.0, 0.0, None).iter().map(|p| [p[0] * c + p[1] * -s, p[0] * s + p[1] * c]).collect()
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let kind = v.s("kind");
    let bore = v.f("bore");
    let bore_s: Vec<Shape> = if bore > 0.0 { vec![shape1(circle(bore / 2.0, 0.0, 0.0, None))] } else { vec![] };
    if kind == "vgroove" {
        return Ok(vec![vgroove(v.f("diameter"), v.f("width"), v.f("groove"), v.f("angle"), v.s("bearing"), bore)?]);
    }
    let (hub, hub_d, width) = (v.f("hub"), v.f("hub_d"), v.f("width"));
    let mut layers: Vec<Layer> = Vec::new();
    let mut z = 0.0;
    let name;
    if kind == "gt2" {
        let teeth = v.i("teeth");
        let teeth_s = gt2_outline(teeth)?;
        let od = teeth_s.iter().flat_map(|s| s.outer.iter().map(|p| p[0].hypot(p[1]))).fold(f64::NEG_INFINITY, f64::max) * 2.0;
        if hub > 0.0 {
            if hub_d <= bore + 2.0 {
                return Err("the hub must be wider than the bore".into());
            }
            layers.push((z, z + hub, minus(&[disc(hub_d / 2.0, 0.0, 0.0, 0.0)], &[&bore_s])));
            z += hub;
        }
        let flange = minus(&[disc(od / 2.0 + 1.5, 0.0, 0.0, 0.0)], &[&bore_s]);
        let flanges = v.b("flanges");
        if flanges {
            layers.push((z, z + 1.0, flange.clone()));
            z += 1.0;
        }
        let belt = v.f("belt");
        layers.push((z, z + belt + 0.5, minus(&teeth_s, &[&bore_s])));   // a little wider than the belt
        z += belt + 0.5;
        if flanges {
            layers.push((z, z + 1.0, flange));
        }
        name = format!("GT2 {teeth}T pulley");
    } else {
        let r = v.f("diameter") / 2.0;
        let rim = v.f("rim");
        if rim >= r - bore / 2.0 - 1.0 {
            return Err("the rim is wider than the wheel leaves room for".into());
        }
        let ring = vec![shape(circle(r, 0.0, 0.0, None), vec![circle(r - rim, 0.0, 0.0, None)])];
        let hub_r = (hub_d / 2.0).max(bore / 2.0 + 2.0);
        let spokes = v.i("spokes");
        let web = if spokes > 0 {
            let sw = 2.0f64.max((r / 6.0).min(hub_r));
            let arms: Vec<Shape> = (0..spokes).map(|k| shape1(bar(r - rim / 2.0, sw, 2.0 * PI * k as f64 / spokes as f64))).collect();
            plus(&[&ring, &arms, &[disc(hub_r, 0.0, 0.0, 0.0)]])
        } else {
            vec![disc(r, 0.0, 0.0, 0.0)]
        };
        layers.push((0.0, width, minus(&web, &[&bore_s])));
        if hub > width {
            layers.push((0.0, hub, minus(&[disc(hub_r, 0.0, 0.0, 0.0)], &[&bore_s])));
        }
        name = "Wheel".to_string();
    }
    let mut m = stack(&layers, &name)?;
    if v.b("setscrew") && (hub > 0.0 || kind == "wheel") {
        let hz = (if kind == "gt2" { hub } else { width.max(hub) }) / 2.0;
        let reach = (if kind == "gt2" { hub_d / 2.0 } else { (hub_d / 2.0).max(bore / 2.0 + 2.0) }) + 1.0;
        let c = cylinder(1.6, reach + 1.0, 24, None, "Cylinder");
        // along +X, from the centre out
        let cut = Solid::new(c.v.iter().map(|p| [p[2] + (reach + 1.0) / 2.0, p[1], p[0] + hz]).collect(), c.f.iter().map(|t| [t[2], t[1], t[0]]).collect(), "");
        m = subtract(m, vec![cut], false, &name)?;
    }
    m.name = name;
    Ok(vec![m])
}

fn vgroove(diameter: f64, width: f64, groove: f64, angle: f64, bearing: &str, bore: f64) -> Result<Solid, String> {
    let r = diameter / 2.0;
    let half = radians(angle / 2.0);
    let flat = width / 2.0 - groove * half.tan();
    if flat < 0.3 {
        return Err("the groove is too deep or wide for the wheel: narrow the angle or make it wider".into());
    }
    let br = BEARINGS.iter().find(|(k, _)| *k == bearing).and_then(|(_, b)| *b);
    let rb = if bore > 0.0 { bore / 2.0 } else { 0.0 };
    let mut outline: Ring = vec![[r, 0.0], [r, flat], [r - groove, width / 2.0], [r, width - flat], [r, width]];
    if let Some((bod, bw)) = br {
        if 2.0 * bw + 1.0 > width {
            // at least a 1 mm web between the two
            return Err(format!("two {bearing} bearings ({} mm each) don't fit in a {} mm wheel", fmt_g(bw), fmt_g(width)));
        }
        if bod / 2.0 >= r - groove - 1.0 {
            return Err(format!("a {bearing} bearing ({} mm) is too big for this wheel", fmt_g(bod)));
        }
        let inner_r = rb.max(bod / 2.0 - 1.5);   // a 1.5 mm shoulder the bearings sit against
        outline.extend([[bod / 2.0, width], [bod / 2.0, width - bw], [inner_r, width - bw], [inner_r, bw], [bod / 2.0, bw], [bod / 2.0, 0.0]]);
    } else if rb > 0.0 {
        outline.extend([[rb, width], [rb, 0.0]]);
    } else {
        outline.extend([[0.0, width], [0.0, 0.0]]);
    }
    let segments = (diameter * 4.0).clamp(64.0, 256.0) as usize;
    revolve(&[shape1(outline)], [0.0, 0.0], [0.0, 1.0], 360.0, segments, true, "V-groove wheel")
}
