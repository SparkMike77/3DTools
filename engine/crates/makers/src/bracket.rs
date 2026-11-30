//! Brackets for 20 mm aluminium extrusion (2020 / 2040 / 4040): flat corner and tee plates that
//! screw onto the face of the profile, and 90 degree angle brackets for inside corners.

use std::collections::BTreeSet;

use serde_json::json;

use crate::boolean::subtract;
use crate::geom::{circle, minus, plus, rrect, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::profile::round_corners;
use forms::shapes::cylinder;
use forms::{Shape, Solid};

const SLOT: f64 = 20.0;

pub fn makers() -> Vec<Maker> {
    let flat = json!({"kind": ["corner", "tee", "straight"]});
    vec![Maker::new("bracket", "2020 bracket", "Hardware",
        "Brackets for 20 mm aluminium extrusion: flat plates (L, T, straight) that screw onto the profile's face, one hole per 20 mm, or a 90° angle bracket for inside corners.",
        vec![
            Param::choice("kind", "Kind", "corner", &[("corner", "Flat corner (L)"), ("tee", "Flat tee (T)"), ("straight", "Flat straight"), ("angle", "90° angle bracket")]),
            Param::int("a", "Leg 1 (holes)", 3, 1, 20).help("Length in 20 mm steps, one hole each"),
            Param::int("b", "Leg 2 (holes)", 3, 1, 20).show(json!({"kind": ["corner", "tee", "angle"]})),
            Param::int("rows", "Profile width (holes across)", 1, 1, 4).help("1 for 2020, 2 for 4040 faces"),
            Param::num("thickness", "Thickness", 4.0, 1.5, 12.0, 0.5).unit("mm"),
            Param::num("hole", "Hole", 5.5, 2.0, 10.0, 0.1).unit("mm").help("5.5 for M5 screws"),
            Param::num("counterbore", "Recess for screw heads", 0.0, 0.0, 8.0, 0.5).unit("mm")
                .help("Depth of a wider recess so button heads sit flush (0 for none)").show(flat.clone()),
            Param::num("radius", "Corner radius", 2.0, 0.0, 9.0, 0.5).unit("mm").show(flat),
            Param::flag("gusset", "Gusset", true).show(json!({"kind": ["angle"]})).help("A triangular web between the legs"),
        ],
        false, &["Bracket"], make)]
}

/// A flat plate covering the given 20 mm cells, with a hole in the middle of each.
fn plate(cells: &[(i64, i64)], thickness: f64, hole: f64, radius: f64, counterbore: f64) -> Result<Solid, String> {
    let at = |i: i64, j: i64| ((i as f64 + 0.5) * SLOT, (j as f64 + 0.5) * SLOT);
    let sq: Vec<Shape> = cells.iter().map(|&(i, j)| {
        let (x, y) = at(i, j);
        shape1(rrect(SLOT, SLOT, 0.0, x, y, None))
    }).collect();
    let body = if radius > 0.0 { round_corners(&plus(&[&sq]), radius)? } else { plus(&[&sq]) };
    let holes: Vec<Shape> = cells.iter().map(|&(i, j)| {
        let (x, y) = at(i, j);
        shape1(circle(hole / 2.0, x, y, None))
    }).collect();
    let mut layers: Vec<Layer> = vec![(0.0, thickness, minus(&body, &[&holes]))];
    if counterbore > 0.0 && counterbore < thickness {
        let heads: Vec<Shape> = cells.iter().map(|&(i, j)| {
            let (x, y) = at(i, j);
            shape1(circle(hole * 0.9 + 0.2, x, y, None))
        }).collect();
        layers = vec![(0.0, thickness - counterbore, minus(&body, &[&holes])), (thickness - counterbore, thickness, minus(&body, &[&heads]))];
    }
    let mut m = stack(&layers, "")?;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &m.v {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let shift = [lo[0] + (hi[0] - lo[0]) / 2.0, lo[1] + (hi[1] - lo[1]) / 2.0];
    for p in &mut m.v {
        p[0] -= shift[0];
        p[1] -= shift[1];
    }
    Ok(m)
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (kind, a, b, rows) = (v.s("kind"), v.i("a"), v.i("b"), v.i("rows"));
    if kind == "angle" {
        return Ok(vec![angle(a, b, rows, v.f("thickness"), v.f("hole"), v.b("gusset"))?]);
    }
    let mut cells: BTreeSet<(i64, i64)> = BTreeSet::new();
    match kind {
        "corner" => {
            cells.extend((0..a).flat_map(|i| (0..rows).map(move |j| (i, j))));
            cells.extend((0..rows).flat_map(|i| (0..b).map(move |j| (i, j))));
        }
        "tee" => {
            let mid = (a - rows).div_euclid(2);
            cells.extend((0..a).flat_map(|i| (b - 1..b - 1 + rows).map(move |j| (i, j))));
            cells.extend((mid..mid + rows).flat_map(|i| (0..b - 1).map(move |j| (i, j))));
        }
        _ => cells.extend((0..a).flat_map(|i| (0..rows).map(move |j| (i, j)))),
    }
    let cells: Vec<(i64, i64)> = cells.into_iter().collect();
    let mut m = plate(&cells, v.f("thickness"), v.f("hole"), v.f("radius"), v.f("counterbore"))?;
    m.name = "Bracket".into();
    Ok(vec![m])
}

/// Leg 1 flat on the plate along X, leg 2 standing up at x = 0, both rows x 20 mm wide (Y). The L
/// (with its gussets) is a stack of layers across the width, built with Y as the stacking axis;
/// the screw holes are then cut in one go.
fn angle(a: i64, b: i64, rows: i64, t: f64, hole: f64, gusset: bool) -> Result<Solid, String> {
    let w = rows as f64 * SLOT;
    let (l1, l2) = (a as f64 * SLOT + t, b as f64 * SLOT + t);
    let ell = plus(&[&[shape1(rrect(l1, t, 0.0, l1 / 2.0, t / 2.0, None))], &[shape1(rrect(t, l2, 0.0, t / 2.0, l2 / 2.0, None))]]);
    let mut layers: Vec<Layer> = vec![(0.0, w, ell)];
    if gusset {
        let g = a.min(b) as f64 * SLOT * 0.6;
        let gw = 4.0f64.min(w / 4.0);
        let web = vec![shape1(vec![[t, t], [t + g, t], [t, t + g]])];
        let mut ys = vec![0.0, w - gw];
        ys.extend((0..rows - 1).map(|j| (j + 1) as f64 * SLOT - gw / 2.0));   // sides, between rows
        for y in ys {
            layers.push((y, y + gw, web.clone()));
        }
    }
    let flat = stack(&layers, "")?;
    // (x, z, across) -> (x, y, z)
    let body = Solid::new(flat.v.iter().map(|p| [p[0], p[2], p[1]]).collect(), flat.f.iter().map(|t| [t[2], t[1], t[0]]).collect(), "");
    let mut cut = Vec::new();
    for j in 0..rows {
        let y = (j as f64 + 0.5) * SLOT;
        for i in 0..a {
            // down through leg 1
            let c = cylinder(hole / 2.0, t + 2.0, 32, None, "Cylinder");
            let x = t + (i as f64 + 0.5) * SLOT;
            cut.push(Solid::new(c.v.iter().map(|p| [p[0] + x, p[1] + y, p[2] + t / 2.0]).collect(), c.f, ""));
        }
        for i in 0..b {
            // across through leg 2
            let c = cylinder(hole / 2.0, t + 2.0, 32, None, "Cylinder");
            let z = t + (i as f64 + 0.5) * SLOT;
            cut.push(Solid::new(c.v.iter().map(|p| [p[2] + t / 2.0, p[1] + y, p[0] + z]).collect(), c.f.iter().map(|q| [q[2], q[1], q[0]]).collect(), ""));
        }
    }
    let mut out = subtract(body, cut, false, "")?;
    for p in &mut out.v {
        p[0] -= l1 / 2.0;
        p[1] -= w / 2.0;
    }
    out.name = "Bracket".into();
    Ok(out)
}
