//! openGrid boards, snaps and connectors.
//!
//! openGrid is a wall and desk mounting system on a 28 mm grid by David D, published under CC BY
//! 4.0 (https://www.printables.com/model/1214361, https://www.opengrid.world). This is our own
//! implementation of its published interface dimensions; it is openGrid compatible, not official.
//!
//! Boards come Full (6.8 mm, the same from both faces) or Lite (4 mm: the front of a Full board,
//! flat at the back, screwed to the wall). Each cell is an octagonal opening: a 25 mm land behind
//! a 0.4 mm 45-degree face chamfer, widening by a 35-degree ramp into a 26.4 mm groove that snaps
//! catch in, and a 45-degree corner face that a snap's capture cone sits against. Boards join edge
//! to edge with connectors: small dog-bone pieces in slots at mid-thickness on the edges, one at
//! each grid line. A border (solid frame) can pad a board out, or fit it to a given size.

use std::f64::consts::{PI, SQRT_2};

use crate::boolean::subtract;
use crate::build::Builder;
use crate::geom::linspace_open;
use crate::{Maker, Param, Values};
use forms::profile::{offset, TOL};
use forms::{fmt_g, linspace, Ring, Shape, Solid, P2};

const PITCH: f64 = 28.0;
const FULL: f64 = 6.8;
const LITE: f64 = 4.0;
const CORNER_CUT: f64 = 4.2; // the board's outer corners are cut off this far along each edge
const SQ2: f64 = SQRT_2;

// The cell opening against depth from the front face: half the width across flats, and the
// distance of the 45-degree corner face from the cell centre.
const HALF_FLATS: [(f64, f64); 4] = [(0.0, 12.9), (0.4, 12.5), (1.4, 12.5), (2.4, 13.2)];
const CORNER: [(f64, f64); 2] = [(0.0, 15.629), (1.4, 14.229)];

// Slots for connectors, at each grid line on an edge: 5.2 wide, reaching 5.1 into the board with a
// round end, narrowed to 4.8 at the mouth (the waist a connector's bulge snaps past); 2.4 high.
const SLOT_HALF: f64 = 2.6;
const SLOT_MOUTH: f64 = 2.4;
const SLOT_REACH: f64 = 5.1;
const SLOT_H: f64 = 2.4;
const LITE_SLOT_FROM_FRONT: f64 = 1.0; // on a Lite board the slots sit this far behind the front face

// Countersunk wood screws (4 mm) through the board at grid nodes, the head 1 mm below the face.
const SCREW_R: f64 = 2.05;
const HEAD_R: f64 = 3.6;
const HEAD_INSET: f64 = 1.0;

/// Piecewise-linear value of `table` at depth d (held flat past its last entry).
fn interp(table: &[(f64, f64)], d: f64) -> f64 {
    if d <= table[0].0 {
        return table[0].1;
    }
    for w in table.windows(2) {
        let ((d0, v0), (d1, v1)) = (w[0], w[1]);
        if d <= d1 {
            return v0 + (v1 - v0) * (d - d0) / (d1 - d0);
        }
    }
    table[table.len() - 1].1
}

/// (half flats, corner distance) of the opening at `depth` behind the front face. A Full board is
/// the same seen from the back.
fn cell(depth: f64, thickness: f64, full: bool) -> (f64, f64) {
    let d = if full { depth.min(thickness - depth) } else { depth };
    (interp(&HALF_FLATS, d), interp(&CORNER, d))
}

/// A square of half-width h with its corners cut by 45-degree faces at distance c from the
/// centre, anticlockwise from the right side's lower end.
fn octagon(h: f64, c: f64, cx: f64, cy: f64) -> Ring {
    let s = c * SQ2 - h;
    [(h, -s), (h, s), (s, h), (-s, h), (-h, s), (-h, -s), (-s, -h), (s, -h)].iter().map(|&(x, y)| [x + cx, y + cy]).collect()
}

fn depths(thickness: f64, full: bool) -> Vec<f64> {
    let mut marks = vec![0.0, thickness];
    for (d, _) in HALF_FLATS.iter().chain(&CORNER) {
        if *d < thickness {
            marks.push(*d);
            if full {
                marks.push(thickness - d);
            }
        }
    }
    marks.retain(|m| (0.0..=thickness).contains(m));
    marks.sort_by(f64::total_cmp);
    marks.dedup();
    marks
}

/// Tiles across and up, and the border on each side (left, right, bottom, top).
fn layout(mut nx: i64, mut ny: i64, fit_w: f64, fit_h: f64, border: f64) -> Result<(i64, i64, [f64; 4]), String> {
    let (mut bx, mut by) = ((border, border), (border, border));
    if fit_w > 0.0 {
        nx = ((fit_w + 1e-9) / PITCH).floor() as i64;
        if nx < 1 {
            return Err(format!("{} mm is narrower than one 28 mm tile", fmt_g(fit_w)));
        }
        let rest = (fit_w - nx as f64 * PITCH) / 2.0;
        bx = (rest, rest);
    }
    if fit_h > 0.0 {
        ny = ((fit_h + 1e-9) / PITCH).floor() as i64;
        if ny < 1 {
            return Err(format!("{} mm is shorter than one 28 mm tile", fmt_g(fit_h)));
        }
        let rest = (fit_h - ny as f64 * PITCH) / 2.0;
        by = (rest, rest);
    }
    Ok((nx, ny, [bx.0, bx.1, by.0, by.1]))
}

fn outline(x0: f64, x1: f64, y0: f64, y1: f64, cut: f64) -> Ring {
    if cut <= 0.0 {
        return vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    }
    vec![[x0 + cut, y0], [x1 - cut, y0], [x1, y0 + cut], [x1, y1 - cut], [x1 - cut, y1], [x0 + cut, y1], [x0, y1 - cut], [x0, y0 + cut]]
}

/// A connector slot seen from above, mouth on x = 0, reaching in along +x (anticlockwise). The
/// mouth is narrowed by a waist; the far end is round.
fn slot_plan(reach_extra: f64, n: usize) -> Ring {
    let mut pts = Vec::new();
    // waist: from the mouth (half SLOT_MOUTH) out to the full half-width over 1 mm
    for t in linspace(0.0, 1.0, 5) {
        pts.push([t * 1.0 - reach_extra, -(SLOT_MOUTH + (SLOT_HALF - SLOT_MOUTH) * (t * PI / 2.0).sin())]);
    }
    let cx = SLOT_REACH - SLOT_HALF;
    for a in linspace(-PI / 2.0, PI / 2.0, n + 1) {
        pts.push([cx + SLOT_HALF * a.cos(), SLOT_HALF * a.sin()]);
    }
    for t in linspace(1.0, 0.0, 5) {
        pts.push([t * 1.0 - reach_extra, SLOT_MOUTH + (SLOT_HALF - SLOT_MOUTH) * (t * PI / 2.0).sin()]);
    }
    pts
}

fn prism(plan: &[P2], z0: f64, z1: f64, name: &str) -> Result<Solid, String> {
    let mut b = Builder::new();
    let (lo, hi) = (b.ring(plan, z0), b.ring(plan, z1));
    b.wall(&lo, &hi, false);
    b.cap(&lo, &[], false)?;
    b.cap(&hi, &[], true)?;
    Ok(b.mesh(name))
}

fn turn(pts: &[P2], angle: f64, at: P2) -> Ring {
    let (c, s) = (angle.cos(), angle.sin());
    pts.iter().map(|p| [p[0] * c + p[1] * -s + at[0], p[0] * s + p[1] * c + at[1]]).collect()
}

fn circle(r: f64, cx: f64, cy: f64) -> Ring {
    linspace_open(0.0, 2.0 * PI, 32).iter().map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
}

const SCREW_CHOICES: &[(&str, &str)] = &[("none", "None"), ("1", "Every node"), ("2", "Every 2nd node"), ("3", "Every 3rd node")];

pub fn makers() -> Vec<Maker> {
    vec![
        Maker::new("opengrid_board", "openGrid board", "openGrid",
            "An openGrid board (28 mm grid): Full (6.8 mm, mounted with mounting snaps or screws) or Lite (4 mm, screwed to the wall). A border pads it out, or fits it to a size; connector slots on the edges join boards side by side.",
            vec![
                Param::choice("kind", "Board", "full", &[("full", "Full (6.8 mm)"), ("lite", "Lite (4 mm)")]),
                Param::int("nx", "Width (tiles)", 4, 1, 24).help("28 mm each"),
                Param::int("ny", "Height (tiles)", 4, 1, 24),
                Param::num("fit_w", "Fit to width", 0.0, 0.0, 700.0, 1.0).unit("mm")
                    .help("Instead of a tile count: as many tiles as fit, and a border on both sides making up the rest (0: off)"),
                Param::num("fit_h", "Fit to height", 0.0, 0.0, 700.0, 1.0).unit("mm").help("As for width (0: off)"),
                Param::num("border", "Border", 0.0, 0.0, 50.0, 0.5).unit("mm")
                    .help("A solid frame all round the grid (sides fitted to a size get theirs from the fit)"),
                Param::flag("corners", "Cut corners", true).help("The board's outer corners cut off, as openGrid's are"),
                Param::choice("screws", "Screw holes", "none", SCREW_CHOICES).help("Countersunk holes for 4 mm screws where grid lines cross (never on the edge)"),
                Param::flag("connectors", "Connector slots", true).help("Slots on every edge without a border, one at each grid line, for joining boards"),
            ],
            false, &["openGrid board"], |v, _| Ok(vec![board(v)?])),
        Maker::new("opengrid_snap", "openGrid snap", "openGrid",
            "Snaps that push into openGrid cells: Full (6.8 mm) or Lite (3.4 mm, for Lite boards and both kinds). Flexing nubs hold them in the groove; a mounting snap has a countersunk screw hole through the middle, to screw a Full board to the wall. Print front face down.",
            vec![
                Param::choice("kind", "Snap", "full", &[("full", "Full (6.8 mm)"), ("lite", "Lite (3.4 mm)")]),
                Param::int("count", "How many", 4, 1, 36),
                Param::flag("screw", "Screw hole (mounting snap)", false).help("Countersunk, for 4 mm screws"),
                Param::flag("nubs", "Flexing nubs", true).help("Off: a plain plug that only locates"),
                Param::num("corner_clear", "Corner clearance", 0.0, 0.0, 0.3, 0.05).unit("mm")
                    .help("Eases the fit in the cell's corners: try 0.05 to 0.1 if snaps go in too hard"),
            ],
            false, &["openGrid snap"], |v, _| {
                let depth = if v.s("kind") == "full" { FULL } else { 3.4 };
                let one = snap(depth, v.b("screw"), v.b("nubs"), v.f("corner_clear"))?;
                Ok(vec![laid_out(&one, v.i("count"), PITCH + 4.0, "openGrid snap")])
            }),
        Maker::new("opengrid_connector", "openGrid connector", "openGrid",
            "Connectors that join openGrid boards edge to edge: each fills a slot on both boards. Push them into one board's edge, then press the next board on.",
            vec![
                Param::int("count", "How many", 6, 1, 60),
                Param::num("clearance", "Clearance", 0.15, 0.0, 0.5, 0.05).unit("mm")
                    .help("Taken off every side, so they slide into the slots: raise it if they are too tight"),
                Param::choice("kind", "For boards", "full", &[("full", "Full or Lite")]).help("The slots are the same in both: 2.4 mm high"),
            ],
            false, &["openGrid connector"], |v, _| Ok(vec![connector(v.i("count"), v.f("clearance"))?])),
    ]
}

fn board(v: &Values) -> Result<Solid, String> {
    let full = v.s("kind") == "full";
    let t = if full { FULL } else { LITE };
    let (nx, ny, [bl, br, bb, bt]) = layout(v.i("nx"), v.i("ny"), v.f("fit_w"), v.f("fit_h"), v.f("border"))?;
    let (gx0, gy0) = (-(nx as f64) * PITCH / 2.0, -(ny as f64) * PITCH / 2.0);   // the grid's lower left corner
    let (x0, x1, y0, y1) = (gx0 - bl, -gx0 + br, gy0 - bb, -gy0 + bt);
    let mut cut = if v.b("corners") { CORNER_CUT } else { 0.0 };
    if cut != 0.0 && (x1 - x0).min(y1 - y0) < 3.0 * cut {
        cut = 0.0;
    }
    let mut b = Builder::new();
    let o = outline(x0, x1, y0, y1, cut);
    let (o0, o1) = (b.ring(&o, 0.0), b.ring(&o, t));
    b.wall(&o0, &o1, false);

    let ds = depths(t, full);
    let (mut bottoms, mut tops) = (Vec::new(), Vec::new());
    for i in 0..nx {
        for j in 0..ny {
            let (cx, cy) = (gx0 + (i as f64 + 0.5) * PITCH, gy0 + (j as f64 + 0.5) * PITCH);
            // the front face is up (z = t): depth d is at z = t - d
            let rings: Vec<Vec<u32>> = ds.iter().rev().map(|&d| {
                let (h, c) = cell(d, t, full);
                b.ring(&octagon(h, c, cx, cy), t - d)
            }).collect();
            for k in 0..rings.len() - 1 {
                b.wall(&rings[k], &rings[k + 1], true);
            }
            bottoms.push(rings[0].clone());
            tops.push(rings[rings.len() - 1].clone());
        }
    }
    let screws = v.s("screws");
    if screws != "none" {
        let k: i64 = screws.parse().map_err(|_| "bad screw spacing".to_string())?;
        let head_z = t - HEAD_INSET;
        let cone_z = head_z - (HEAD_R - SCREW_R);   // 90-degree countersink
        if cone_z <= 0.4 {
            return Err("the board is too thin for countersunk screw holes".into());
        }
        for i in 1..nx {
            for j in 1..ny {
                if i % k != 0 || j % k != 0 {
                    continue;
                }
                let (px, py) = (gx0 + i as f64 * PITCH, gy0 + j as f64 * PITCH);
                let prof = [(0.0, SCREW_R), (cone_z, SCREW_R), (head_z, HEAD_R), (t, HEAD_R)];
                let rings: Vec<Vec<u32>> = prof.iter().map(|&(z, r)| b.ring(&circle(r, px, py), z)).collect();
                for q in 0..rings.len() - 1 {
                    b.wall(&rings[q], &rings[q + 1], true);
                }
                bottoms.push(rings[0].clone());
                tops.push(rings[rings.len() - 1].clone());
            }
        }
    }
    b.cap(&o0, &bottoms, false)?;
    b.cap(&o1, &tops, true)?;
    let board = b.mesh("openGrid board");

    let mut cutters = Vec::new();
    if v.b("connectors") {
        let zc = if full { t / 2.0 } else { t - LITE_SLOT_FROM_FRONT - SLOT_H / 2.0 };
        let (za, zb) = (zc - SLOT_H / 2.0, zc + SLOT_H / 2.0);
        let plan = slot_plan(0.5, 12);   // starts 0.5 outside the edge, so the cut is clean
        let mut sides: Vec<(P2, f64)> = Vec::new();
        if bb == 0.0 {
            sides.extend((1..nx).map(|i| ([gx0 + i as f64 * PITCH, gy0], PI / 2.0)));
        }
        if bt == 0.0 {
            sides.extend((1..nx).map(|i| ([gx0 + i as f64 * PITCH, -gy0], -PI / 2.0)));
        }
        if bl == 0.0 {
            sides.extend((1..ny).map(|j| ([gx0, gy0 + j as f64 * PITCH], 0.0)));
        }
        if br == 0.0 {
            sides.extend((1..ny).map(|j| ([-gx0, gy0 + j as f64 * PITCH], PI)));
        }
        for (at, a) in sides {
            cutters.push(prism(&turn(&plan, a, at), za, zb, "")?);
        }
    }
    subtract(board, cutters, true, "openGrid board").map(|mut m| {
        m.name = "openGrid board".into();
        m
    })
}

// --- snaps ------------------------------------------------------------------------------------

const SNAP_HALF: f64 = 12.4; // body: 24.8 across flats, 0.1 clear of the 25.0 land each side
const SNAP_CORNER: f64 = 14.129;
const PLATE: f64 = 0.4; // front plate, in the face chamfer
const PLATE_CORNER: f64 = 15.229;
const CONE_END: f64 = 1.5; // the capture cone narrows the corners from the plate to the body by here
const NUB: [(f64, f64); 4] = [(1.4, 0.0), (2.0, 0.4), (2.6, 0.4), (3.2, 0.0)]; // nub height against depth
const NUB_ROOT: f64 = 11.0;
const NUB_TIP: f64 = 7.1;
const SKIN: f64 = 0.7;
const SLOT: f64 = 0.6;
const SLIT: f64 = 0.4;
const ANCHOR: f64 = 0.6;

/// The snap's outline at depth d: an octagon, each side with a nub's four points (flat where
/// there is no nub, so every depth has the same points).
fn snap_ring(d: f64, nubs: bool, corner_clear: f64) -> Ring {
    let (h, mut c) = if d <= PLATE {
        (SNAP_HALF + 0.4 * (1.0 - d / PLATE), PLATE_CORNER)   // follows the face chamfer, 0.1 clear
    } else {
        (SNAP_HALF, PLATE_CORNER + (SNAP_CORNER - PLATE_CORNER) * ((d - PLATE) / (CONE_END - PLATE)).min(1.0))
    };
    c -= corner_clear;
    let p = if nubs && (1.4..=3.2).contains(&d) { interp(&NUB, d) } else { 0.0 };
    let s = c * SQ2 - h;
    let side = [[h, -s], [h, -NUB_ROOT / 2.0], [h + p, -NUB_TIP / 2.0], [h + p, NUB_TIP / 2.0], [h, NUB_ROOT / 2.0], [h, s]];
    let mut pts = Vec::with_capacity(24);
    for k in 0..4 {
        pts.extend(turn(&side, k as f64 * PI / 2.0, [0.0, 0.0]));
    }
    pts
}

fn snap(depth: f64, screw: bool, nubs: bool, corner_clear: f64) -> Result<Solid, String> {
    let mut marks = vec![0.0, PLATE, CONE_END, depth];
    marks.extend(NUB.iter().map(|(d, _)| *d).filter(|d| *d < depth));
    marks.sort_by(f64::total_cmp);
    marks.dedup();
    let mut b = Builder::new();
    let rings: Vec<Vec<u32>> = marks.iter().map(|&d| b.ring(&snap_ring(d, nubs, corner_clear), d)).collect();
    for k in 0..rings.len() - 1 {
        b.wall(&rings[k], &rings[k + 1], false);
    }
    if screw {
        let cone = HEAD_R - SCREW_R;
        let prof = [(0.0, HEAD_R), (cone, SCREW_R), (depth, SCREW_R)];
        let hole: Vec<Vec<u32>> = prof.iter().map(|&(z, r)| b.ring(&circle(r, 0.0, 0.0), z)).collect();
        for k in 0..hole.len() - 1 {
            b.wall(&hole[k], &hole[k + 1], true);
        }
        b.cap(&rings[0], &[hole[0].clone()], false)?;
        b.cap(&rings[rings.len() - 1], &[hole[hole.len() - 1].clone()], true)?;
    } else {
        b.cap(&rings[0], &[], false)?;
        b.cap(&rings[rings.len() - 1], &[], true)?;
    }
    let snap = b.mesh("openGrid snap");
    if !nubs {
        return Ok(snap);
    }
    // Free each nub's side on a thin skin: a slot behind it, a slit down each side and across its
    // far end, anchored only over the front ANCHOR mm.
    let end = (3.2f64 + 0.6).min(depth);
    let w = NUB_ROOT / 2.0 + 0.6;
    let x_in = SNAP_HALF - SKIN;
    let top = (end + SLIT).min(depth + 0.5);
    let mut cuts = Vec::new();
    for k in 0..4 {
        let mut boxes = vec![
            (x_in - SLOT, x_in, -w, w, ANCHOR, top),                              // slot behind the skin
            (x_in - SLOT, SNAP_HALF + 1.0, -w - SLIT, -w, ANCHOR, top),           // slit, one side
            (x_in - SLOT, SNAP_HALF + 1.0, w, w + SLIT, ANCHOR, top),             // slit, other side
        ];
        if end < depth {
            boxes.push((x_in - SLOT, SNAP_HALF + 1.0, -w - SLIT, w + SLIT, end, end + SLIT));   // across the end
        }
        for (xa, xb, ya, yb, za, zb) in boxes {
            let plan = [[xa, ya], [xb, ya], [xb, yb], [xa, yb]];
            cuts.push(prism(&turn(&plan, -(k as f64) * PI / 2.0, [0.0, 0.0]), za, zb, "")?);
        }
    }
    subtract(snap, cuts, true, "openGrid snap").map(|mut m| {
        m.name = "openGrid snap".into();
        m
    })
}

/// `count` copies in rows, as one object (they print together).
fn laid_out(one: &Solid, count: i64, step: f64, name: &str) -> Solid {
    let cols = ((count as f64).sqrt().ceil() as i64).max(1);
    let rows = (count + cols - 1) / cols;
    let mut out = Solid::new(Vec::new(), Vec::new(), name);
    for i in 0..count {
        let cx = ((i % cols) as f64 - (cols - 1) as f64 / 2.0) * step;
        let cy = ((rows - 1) as f64 / 2.0 - (i / cols) as f64) * step;
        let base = out.v.len() as u32;
        out.v.extend(one.v.iter().map(|p| [p[0] + cx, p[1] + cy, p[2] + 0.0]));
        out.f.extend(one.f.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    }
    out
}

// --- connectors -------------------------------------------------------------------------------

fn connector(count: i64, clearance: f64) -> Result<Solid, String> {
    // the two boards' slots mouth to mouth: this side reaching +x, its mirror image -x
    let plan = slot_plan(0.0, 12);
    let mut both = plan.clone();
    both.extend(plan.iter().rev().map(|p| [-p[0], p[1]]));
    let shapes = offset(&[Shape::new(both, vec![])], -clearance, TOL)?;
    if shapes.is_empty() {
        return Err("the clearance leaves nothing of the connector".into());
    }
    let h = SLOT_H - 2.0 * clearance;
    let one = prism(&shapes[0].outer, 0.0, h, "openGrid connector")?;
    Ok(laid_out(&one, count, 2.0 * SLOT_REACH + 4.0, "openGrid connector"))
}
