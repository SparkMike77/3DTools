//! Gridfinity bins and baseplates (the open 42 mm grid standard by Zack Freedman, MIT licence).
//!
//! Dimensions follow the published spec: 42 mm grid, 7 mm height units, bins 0.5 mm smaller than
//! their cells, the base and baseplate profiles of 45 degree chamfers with a vertical step
//! between, and a stacking lip shaped like the baseplate so bins stack on each other.

use serde_json::json;

use crate::build::Builder;
use crate::cookie::{outers, outline};
use crate::geom::{bounds, circle, extent, rrect, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::profile::{boolean, offset, union, Op, TOL};
use forms::{radians, Ring, Shape, Solid, P2};

const GRID: f64 = 42.0;
const UNIT: f64 = 7.0;
const GAP: f64 = 0.5; // bins are this much smaller than their cells
const R_BIN: f64 = 3.75; // outer corner radius of a bin (and of its feet at the top)
const BASE: f64 = 4.75; // height of a bin's feet
const LIP: f64 = 4.4; // stacking lip, above the bin's nominal height
const N: usize = 10; // points per corner: every inset of a rectangle has the same count

/// Bin foot, from the bottom up: (height, inset from the 41.5 mm cell outline).
const FOOT: [(f64, f64); 4] = [(0.0, 2.95), (0.8, 2.15), (2.6, 2.15), (BASE, 0.0)];
/// Baseplate pocket, from the bottom up (open at the bottom). The spec's pockets meet their
/// neighbours in a knife edge at the top; these stop 0.2 mm short, leaving a 0.4 mm ridge.
const POCKET: [(f64, f64); 5] = [(0.0, 2.85), (0.2, 2.85), (0.9, 2.15), (2.7, 2.15), (4.45, 0.2)];
const PLATE_H: f64 = 4.45;
const R_PLATE: f64 = 4.0;

fn rr(w: f64, h: f64, inset: f64, r: f64, cx: f64, cy: f64) -> Ring {
    rrect(w - 2.0 * inset, h - 2.0 * inset, (r - inset).max(0.25), cx, cy, Some(N))
}

pub fn makers() -> Vec<Maker> {
    vec![
        Maker::new("gridfinity_bin", "Gridfinity bin", "Gridfinity",
            "A storage bin on the 42 mm Gridfinity grid, with a stacking lip and optional magnet holes.",
            vec![
                Param::int("nx", "Width (cells)", 1, 1, 8),
                Param::int("ny", "Depth (cells)", 1, 1, 8),
                Param::int("units", "Height (7 mm units)", 3, 1, 20),
                Param::num("wall", "Wall", 1.2, 0.6, 3.0, 0.1).unit("mm"),
                Param::num("floor", "Floor above the feet", 1.0, 0.4, 5.0, 0.1).unit("mm"),
                Param::flag("lip", "Stacking lip", true),
                Param::flag("magnets", "Magnet holes", false).help("6.5 x 2.4 mm holes under each foot, for 6 x 2 mm magnets"),
                Param::flag("solid", "Solid (no cavity)", false).help("A plain block, to cut your own pockets into"),
            ],
            false, &["Gridfinity bin"], |v, _| {
                Ok(vec![bin(v.i("nx"), v.i("ny"), v.i("units"), v.f("wall"), v.f("floor"), v.b("lip"), v.b("magnets"), v.b("solid"), &[], 0.0, "Gridfinity bin")?])
            }),
        Maker::new("gridfinity_plate", "Gridfinity baseplate", "Gridfinity",
            "A baseplate for Gridfinity bins: an open grid of pockets, nx by ny cells of 42 mm.",
            vec![Param::int("nx", "Width (cells)", 4, 1, 12), Param::int("ny", "Depth (cells)", 4, 1, 12)],
            false, &["Gridfinity baseplate"], |v, _| Ok(vec![plate(v.i("nx"), v.i("ny"))?])),
        Maker::new("gridfinity_tool", "Gridfinity tool holder", "Gridfinity",
            "A solid Gridfinity bin with a pocket shaped like a tool, traced from a photo (tool on a plain sheet of paper, shot from straight above) or taken from the selected 2D shape. Give the tool's real length so the pocket comes out the right size; the bin is sized to fit.",
            vec![
                Param::new("image", "Photo of the tool", "image", json!(null)).help("Dark tool on a light background, from straight above"),
                Param::num("threshold", "Threshold", 50.0, 5.0, 95.0, 5.0).unit("%"),
                Param::flag("invert", "Light tool on dark", false),
                Param::num("length", "Tool length (longest side)", 150.0, 10.0, 600.0, 1.0).unit("mm"),
                Param::num("clearance", "Clearance around it", 1.0, 0.0, 5.0, 0.25).unit("mm"),
                Param::num("depth", "Pocket depth", 12.0, 1.0, 120.0, 1.0).unit("mm"),
                Param::num("finger", "Finger notch", 20.0, 0.0, 50.0, 1.0).unit("mm").help("A round notch in the middle to lift the tool out (0 for none)"),
                Param::num("rotate", "Turn the tool", 0.0, -180.0, 180.0, 15.0).unit("°"),
                Param::int("units", "Height (7 mm units)", 0, 0, 20).help("0 picks the lowest that fits the pocket"),
                Param::flag("lip", "Stacking lip", true),
                Param::flag("magnets", "Magnet holes", false),
            ],
            true, &["Tool holder"], tool),
    ]
}

/// A bin; a solid one can have `pockets` (2D shapes, no holes) sunk `pocket_depth` into its top.
#[allow(clippy::too_many_arguments)]
fn bin(nx: i64, ny: i64, units: i64, wall: f64, floor: f64, lip: bool, magnets: bool, solid: bool, pockets: &[Shape], pocket_depth: f64, name: &str) -> Result<Solid, String> {
    let (w, d) = (GRID * nx as f64 - GAP, GRID * ny as f64 - GAP);
    let top = UNIT * units as f64;
    let z_floor = BASE + floor;
    if !solid && top <= z_floor + 0.5 {
        return Err("the bin is too low for a cavity: add a unit or make it solid".into());
    }
    let mut b = Builder::new();
    let cells: Vec<P2> = (0..nx).flat_map(|i| (0..ny).map(move |j| [(i as f64 - (nx - 1) as f64 / 2.0) * GRID, (j as f64 - (ny - 1) as f64 / 2.0) * GRID])).collect();
    let cell = GRID - GAP;

    // feet
    let mut foot_tops = Vec::new();
    for c in &cells {
        let rings: Vec<Vec<u32>> = FOOT.iter().map(|&(z, inset)| b.ring(&rr(cell, cell, inset, R_BIN, c[0], c[1]), z)).collect();
        for k in 0..rings.len() - 1 {
            b.wall(&rings[k], &rings[k + 1], false);
        }
        let mut holes = Vec::new();
        if magnets {
            for sx in [-1.0, 1.0] {
                for sy in [-1.0, 1.0] {
                    let m = circle(3.25, c[0] + sx * 13.0, c[1] + sy * 13.0, Some(40));
                    let (r0, r1) = (b.ring(&m, 0.0), b.ring(&m, 2.4));
                    b.wall(&r0, &r1, true);
                    b.cap(&r1, &[], false)?;
                    holes.push(r0);
                }
            }
        }
        b.cap(&rings[0], &holes, false)?;
        foot_tops.push(rings[rings.len() - 1].clone());
    }

    // body
    let rim = if lip { top + LIP } else { top };
    let (body, bottom) = if cells.len() == 1 {
        (rr(w, d, 0.0, R_BIN, 0.0, 0.0), foot_tops[0].clone())   // one cell: the foot's top is the body's outline
    } else {
        // The outer feet are flush with the body's sides, so the face underneath the body is
        // what's left between the feet. The body's outline gets a point wherever a foot's
        // straight side starts or ends on it, so both edges line up.
        let tops2d: Vec<Ring> = foot_tops.iter().map(|t| b.at(t).iter().map(|p| [p[0], p[1]]).collect()).collect();
        let body = with_points_on(&rr(w, d, 0.0, R_BIN, 0.0, 0.0), &tops2d.concat(), 1e-5);
        let bottom = b.ring(&body, BASE);
        let feet: Vec<Shape> = tops2d.into_iter().map(shape1).collect();
        b.region(&boolean(&[shape1(body.clone())], &feet, Op::Subtract, TOL), BASE, false)?;
        (body, bottom)
    };
    let outer_top = b.ring(&body, rim);
    b.wall(&bottom, &outer_top, false);
    let lip_profile = |rim: f64| [(rim, 0.4), (rim - 0.3, 0.7), (rim - 2.1, 0.7), (rim - 4.0, 2.6)];
    if solid {
        // the flat top: at the rim, or with a lip, at the bin's nominal height inside the lip
        let (mut face, mut z_face) = (outer_top.clone(), rim);
        if lip {
            let mut prof = lip_profile(rim).to_vec();
            prof.push((top, 2.6));
            let lip_rings: Vec<Vec<u32>> = prof.iter().map(|&(z, inset)| b.ring(&rr(w, d, inset, R_BIN, 0.0, 0.0), z)).collect();
            b.cap(&outer_top, &[lip_rings[0].clone()], true)?;
            for k in 0..lip_rings.len() - 1 {
                b.wall(&lip_rings[k + 1], &lip_rings[k], true);
            }
            face = lip_rings[lip_rings.len() - 1].clone();
            z_face = top;
        }
        let mut holes = Vec::new();
        for p in pockets {
            if z_face - pocket_depth < BASE + 0.6 {
                return Err("the pocket is deeper than the bin allows: make it shallower or the bin taller".into());
            }
            let (r_top, r_bot) = (b.ring(&p.outer, z_face), b.ring(&p.outer, z_face - pocket_depth));
            b.wall(&r_bot, &r_top, true);
            b.cap(&r_bot, &[], true)?;
            holes.push(r_top);
        }
        b.cap(&face, &holes, true)?;
        return Ok(b.mesh(name));
    }

    // cavity, from the rim down: lip profile, then the plain wall down to the floor
    let mut profile: Vec<(f64, f64)> = if lip {
        let mut p = lip_profile(rim).to_vec();
        let under = rim - 4.0 - (2.6 - wall);   // the lip's underside slopes back out to the wall at 45 degrees
        p.push((under.max(z_floor + 0.2), wall));
        p
    } else {
        vec![(rim, wall)]
    };
    profile.push((z_floor, wall));
    let inner: Vec<Vec<u32>> = profile.iter().map(|&(z, inset)| b.ring(&rr(w, d, inset, R_BIN, 0.0, 0.0), z)).collect();
    b.cap(&outer_top, &[inner[0].clone()], true)?;   // the flat top of the rim
    for k in 0..inner.len() - 1 {
        b.wall(&inner[k + 1], &inner[k], true);
    }
    b.cap(&inner[inner.len() - 1], &[], true)?;
    Ok(b.mesh("Gridfinity bin"))
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

/// `ring` with each of `pts` that lies inside one of its edges (not at either end) put in.
fn with_points_on(ring: &[P2], pts: &[P2], tol: f64) -> Ring {
    let ring: Vec<P2> = ring.iter().map(|p| [round6(p[0]), round6(p[1])]).collect();
    let n = ring.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, c) = (ring[i], ring[(i + 1) % n]);
        let d = [c[0] - a[0], c[1] - a[1]];
        let l = d[0].hypot(d[1]);
        out.push(a);
        if l == 0.0 {
            continue;
        }
        let mut q: Vec<P2> = pts.iter().filter(|p| {
            let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (l * l);
            let off = ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]).abs() / l;
            off < tol && t * l > tol && (1.0 - t) * l > tol
        }).map(|p| [round6(p[0]), round6(p[1])]).collect();
        q.sort_by(|x, y| x[0].total_cmp(&y[0]).then(x[1].total_cmp(&y[1])));
        q.dedup();
        q.sort_by(|x, y| {
            let f = |p: &P2| (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
            f(x).total_cmp(&f(y))
        });
        out.extend(q);
    }
    out
}

fn plate(nx: i64, ny: i64) -> Result<Solid, String> {
    let (w, d) = (GRID * nx as f64, GRID * ny as f64);
    let mut b = Builder::new();
    let o0 = b.ring(&rr(w, d, 0.0, R_PLATE, 0.0, 0.0), 0.0);
    let o1 = b.ring(&rr(w, d, 0.0, R_PLATE, 0.0, 0.0), PLATE_H);
    b.wall(&o0, &o1, false);
    let (mut bottoms, mut tops) = (Vec::new(), Vec::new());
    for i in 0..nx {
        for j in 0..ny {
            let (cx, cy) = ((i as f64 - (nx - 1) as f64 / 2.0) * GRID, (j as f64 - (ny - 1) as f64 / 2.0) * GRID);
            let rings: Vec<Vec<u32>> = POCKET.iter().map(|&(z, inset)| b.ring(&rr(GRID, GRID, inset, R_PLATE, cx, cy), z)).collect();
            for k in 0..rings.len() - 1 {
                b.wall(&rings[k], &rings[k + 1], true);
            }
            bottoms.push(rings[0].clone());
            tops.push(rings[rings.len() - 1].clone());
        }
    }
    b.cap(&o0, &bottoms, false)?;
    b.cap(&o1, &tops, true)?;
    Ok(b.mesh("Gridfinity baseplate"))
}

fn tool(v: &Values, inputs: &Inputs) -> Result<Vec<Solid>, String> {
    let out = union(&outers(&outline(v, inputs, 1.0)?));
    let big: Vec<Shape> = out.iter().filter(|s| {
        let e = extent(&s.outer);
        e[0].min(e[1]) >= 2.0
    }).cloned().collect();
    let out = if big.is_empty() { out } else { big };
    let (lo, hi) = bounds(&out);
    let k = v.f("length") / (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let a = radians(v.f("rotate"));
    let (ca, sa) = (a.cos(), a.sin());
    let out: Vec<Shape> = out.iter().map(|s| {
        Shape::new(s.outer.iter().map(|p| {
            let q = [(p[0] - c[0]) * k, (p[1] - c[1]) * k];
            [q[0] * ca + q[1] * -sa, q[0] * sa + q[1] * ca]
        }).collect(), vec![])
    }).collect();
    let clearance = v.f("clearance");
    let mut pocket = if clearance > 0.0 { offset(&out, clearance, TOL)? } else { union(&out) };
    let finger = v.f("finger");
    if finger > 0.0 {
        pocket.push(shape1(circle(finger / 2.0, 0.0, 0.0, Some(64))));
        pocket = union(&pocket);
    }
    let pocket = outers(&pocket);
    let (lo, hi) = bounds(&pocket);
    let lip = v.b("lip");
    let margin = if lip { 2.6 + 1.6 } else { 2.0 };   // the lip's inner edge, plus a wall
    let nx = (((hi[0] - lo[0] + 2.0 * margin + GAP) / GRID).ceil() as i64).max(1);
    let ny = (((hi[1] - lo[1] + 2.0 * margin + GAP) / GRID).ceil() as i64).max(1);
    let depth = v.f("depth");
    let mut units = v.i("units");
    if units <= 0 {
        units = (((BASE + 1.0 + depth) / UNIT).ceil() as i64).max(2);
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let pocket: Vec<Shape> = pocket.iter().map(|s| Shape::new(s.outer.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect(), vec![])).collect();
    Ok(vec![bin(nx, ny, units, 1.2, 1.0, lip, v.b("magnets"), true, &pocket, depth, "Tool holder")?])
}
