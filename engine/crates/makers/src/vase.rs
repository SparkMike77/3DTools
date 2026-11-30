//! Vases: a smooth profile spun around the vertical axis, with ribs, a twist or stone outside.

use std::f64::consts::PI;

use serde_json::json;

use crate::build::Builder;
use crate::geom::linspace_open;
use crate::{Inputs, Maker, Param, Values};
use forms::{linspace, radians, Solid};

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("vase", "Vase", "Home",
        "A vase from a profile you shape by dragging its points, with a smooth, ribbed, twisted or stone outside. \"Solid for vase mode\" makes a closed solid for a slicer's spiral vase mode; otherwise it has its own walls and floor.",
        vec![
            Param::new("profile", "Profile", "profile", json!([30, 42, 46, 36, 26, 30])).help("Radius from the bottom (left) to the top (right), mm"),
            Param::num("height", "Height", 150.0, 10.0, 400.0, 5.0).unit("mm"),
            Param::choice("texture", "Outside", "ribs", &[("smooth", "Smooth"), ("ribs", "Ribs"), ("twist", "Twisted ribs"), ("stone", "Stone")]),
            Param::int("count", "Ribs", 24, 3, 200).show(json!({"texture": ["ribs", "twist"]})),
            Param::num("twist", "Twist", 90.0, -720.0, 720.0, 15.0).unit("°").show(json!({"texture": ["twist"]})),
            Param::num("depth", "Texture depth", 2.0, 0.2, 10.0, 0.2).unit("mm").show(json!({"texture": ["ribs", "twist", "stone"]})),
            Param::num("stone", "Stone size", 12.0, 3.0, 60.0, 1.0).unit("mm").show(json!({"texture": ["stone"]})),
            Param::flag("vase_mode", "Solid for vase mode", false),
            Param::num("wall", "Wall", 2.0, 0.8, 10.0, 0.2).unit("mm").show(json!({"vase_mode": [false]})),
            Param::num("floor", "Floor", 2.0, 0.6, 10.0, 0.2).unit("mm").show(json!({"vase_mode": [false]})),
        ],
        false, &["Vase"], make)]
}

/// The radius at height z through control radii spread evenly from the bottom (first) to the top
/// (last): a smooth curve through every one (Catmull-Rom).
pub fn profile_radius(radii: &[f64], height: f64, z: f64) -> f64 {
    let n = radii.len();
    if n < 2 {
        return if n == 1 { radii[0] } else { 1.0 };
    }
    let t = (z / height).clamp(0.0, 1.0) * (n - 1) as f64;
    let i = (t.floor() as usize).min(n - 2);
    let f = t - i as f64;
    let p = |k: usize| -> f64 {
        // mirrored ends
        if k == 0 { 2.0 * radii[0] - radii[1] } else if k == n + 1 { 2.0 * radii[n - 1] - radii[n - 2] } else { radii[k - 1] }
    };
    let (p0, p1, p2, p3) = (p(i), p(i + 1), p(i + 2), p(i + 3));
    0.5 * (2.0 * p1 + (-p0 + p2) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f.powi(2) + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f.powf(3.0))
}

/// numpy's median.
fn median(x: &[f64]) -> f64 {
    let mut s = x.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 }
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let profile = v.list("profile");
    let (height, texture, depth) = (v.f("height"), v.s("texture"), v.f("depth"));
    if profile.iter().copied().fold(f64::INFINITY, f64::min) <= 0.0 {
        return Err("every point of the profile needs a radius above 0".into());
    }
    let rows = (height / if matches!(texture, "twist" | "stone") { 1.0 } else { 1.5 }).clamp(40.0, 500.0) as usize;
    let z = linspace(0.0, height, rows + 1);
    let r: Vec<f64> = z.iter().map(|&zz| profile_radius(&profile, height, zz)).collect();
    let (rmin, rmax) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)));
    if rmin <= depth {
        return Err("the profile gets too thin for the texture somewhere: widen it or lower the depth".into());
    }
    let mut seg = (2.0 * PI * rmax / if texture == "smooth" { 1.2 } else { 0.9 }).ceil().clamp(96.0, 600.0) as usize;
    let count = v.i("count").max(1) as usize;
    if matches!(texture, "ribs" | "twist") {
        seg = seg.div_ceil(count) * count;   // whole ribs, each the same
    }
    let th = linspace_open(0.0, 2.0 * PI, seg);
    let bump: Box<dyn Fn(f64, f64) -> f64> = match texture {
        "ribs" => Box::new(move |t, _| texture::patterns::ribs(t / (2.0 * PI) * count as f64, 0.0)),
        "twist" => {
            let tw = radians(v.f("twist"));
            Box::new(move |t, zz| texture::patterns::ribs((t + tw * zz / height) / (2.0 * PI) * count as f64, 0.0))
        }
        "stone" => {
            let med = median(&r);
            let tiles = ((2.0 * PI * med / v.f("stone") / 4.0).round_ties_even() as i64 * 4).max(4) as f64;
            let tile = 2.0 * PI * med / tiles;
            Box::new(move |t, zz| texture::patterns::stone(t / (2.0 * PI) * tiles, zz / tile))
        }
        _ => Box::new(|_, _| 0.0),
    };
    let (vase_mode, wall, floor) = (v.b("vase_mode"), v.f("wall"), v.f("floor"));
    if !vase_mode && r.iter().map(|x| x - wall).fold(f64::INFINITY, f64::min) <= 0.5 {
        return Err("the wall is thicker than the vase is narrow somewhere".into());
    }

    let mut b = Builder::new();
    let ring = |b: &mut Builder, rad: &dyn Fn(usize) -> f64, zz: f64| {
        let pts: Vec<[f64; 3]> = th.iter().enumerate().map(|(k, t)| [rad(k) * t.cos(), rad(k) * t.sin(), zz]).collect();
        b.ring3(&pts)
    };
    let outer: Vec<Vec<u32>> = (0..z.len()).map(|k| ring(&mut b, &|j| r[k] + depth * bump(th[j], z[k]), z[k])).collect();
    b.cap(&outer[0], &[], false)?;
    for w in outer.windows(2) {
        b.wall(&w[0], &w[1], false);
    }
    if vase_mode {
        b.cap(&outer[outer.len() - 1], &[], true)?;
        return Ok(vec![b.mesh("Vase")]);
    }
    let mut zi: Vec<f64> = z.iter().copied().filter(|&x| x >= floor - 1e-9).collect();
    if zi.is_empty() || zi[0] > floor + 1e-9 {
        zi.insert(0, floor);
    } else {
        zi[0] = floor;
    }
    let ri: Vec<f64> = zi.iter().map(|&x| profile_radius(&profile, height, x) - wall).collect();
    let inner: Vec<Vec<u32>> = (0..zi.len()).map(|k| ring(&mut b, &|_| ri[k], zi[k])).collect();
    let (top_o, top_i) = (&outer[outer.len() - 1], &inner[inner.len() - 1]);
    let n = top_o.len();
    // the rim, facing up
    let mut rim: Vec<[u32; 3]> = (0..n).map(|k| [top_o[k], top_o[(k + 1) % n], top_i[(k + 1) % n]]).collect();
    rim.extend((0..n).map(|k| [top_o[k], top_i[(k + 1) % n], top_i[k]]));
    b.f.extend(rim);
    for w in inner.windows(2) {
        b.wall(&w[0], &w[1], true);
    }
    b.cap(&inner[0], &[], true)?;
    Ok(vec![b.mesh("Vase")])
}
