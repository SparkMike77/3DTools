//! Project boxes: an open box, or one with a lift-off or screw-down lid, optionally with standoffs
//! for a circuit board on the floor.

use serde_json::json;

use crate::geom::{circle, disc, minus, plus, rrect, shape1, translated};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::profile::{boolean, Op, TOL};
use forms::{Shape, Solid};

pub const LIDS: &[(&str, &str)] = &[("none", "No lid"), ("lift", "Lift-off lid"), ("screw", "Screw-down lid")];

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("box", "Box / enclosure", "Boxes",
        "A project box sized by its inside, with a lift-off or screw-down lid and posts for a circuit board. The lid comes out beside the box, top face down, ready to print.",
        vec![
            Param::choice("lid", "Lid", "lift", LIDS),
            Param::num("width", "Inside width (X)", 80.0, 5.0, 400.0, 1.0).unit("mm"),
            Param::num("depth", "Inside depth (Y)", 60.0, 5.0, 400.0, 1.0).unit("mm"),
            Param::num("height", "Inside height", 30.0, 2.0, 300.0, 1.0).unit("mm"),
            Param::num("wall", "Wall", 2.0, 0.8, 10.0, 0.2).unit("mm"),
            Param::num("floor", "Floor and lid", 2.0, 0.6, 10.0, 0.2).unit("mm"),
            Param::num("radius", "Corner radius (outside)", 4.0, 0.0, 50.0, 0.5).unit("mm"),
            Param::num("clearance", "Lid fit clearance", 0.25, 0.0, 1.0, 0.05).unit("mm").show(json!({"lid": ["lift", "screw"]}))
                .help("Gap around the lid's lip: more is looser"),
            Param::num("lip", "Lid lip height", 4.0, 0.0, 20.0, 0.5).unit("mm").show(json!({"lid": ["lift", "screw"]}))
                .help("How far the lid's rim reaches into the box (0 for a flat lid)"),
            Param::num("screw", "Lid screws", 3.0, 2.0, 6.0, 0.5).unit("M").show(json!({"lid": ["screw"]}))
                .help("Screw size (M3 = 3): posts in the corners get a pilot hole, the lid a clearance hole"),
            Param::flag("standoffs", "Board standoffs", false),
            Param::num("so_x", "Standoff spacing X", 58.0, 2.0, 400.0, 0.5).unit("mm").show(json!({"standoffs": [true]}))
                .help("Hole centre to hole centre, e.g. 58 x 49 for a Raspberry Pi"),
            Param::num("so_y", "Standoff spacing Y", 49.0, 2.0, 400.0, 0.5).unit("mm").show(json!({"standoffs": [true]})),
            Param::num("so_height", "Standoff height", 5.0, 1.0, 50.0, 0.5).unit("mm").show(json!({"standoffs": [true]})),
            Param::num("so_hole", "Standoff hole", 2.2, 0.0, 6.0, 0.1).unit("mm").show(json!({"standoffs": [true]}))
                .help("Pilot hole diameter: 2.2 for M2.5, 2.5 for M3 self-tapping screws"),
            Param::num("so_dia", "Standoff diameter", 6.0, 2.0, 15.0, 0.5).unit("mm").show(json!({"standoffs": [true]})),
        ],
        false, &["Box", "Lid"], make)]
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let b = BoxSettings {
        lid: v.s("lid").to_string(), width: v.f("width"), depth: v.f("depth"), height: v.f("height"), wall: v.f("wall"),
        floor: v.f("floor"), radius: v.f("radius"), clearance: v.f("clearance"), lip: v.f("lip"), screw: v.f("screw"),
        standoffs: v.b("standoffs"), so_x: v.f("so_x"), so_y: v.f("so_y"), so_height: v.f("so_height"),
        so_hole: v.f("so_hole"), so_dia: v.f("so_dia"), standoff_spots: None,
    };
    make_box(&b)
}

pub struct BoxSettings {
    pub lid: String,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub wall: f64,
    pub floor: f64,
    pub radius: f64,
    pub clearance: f64,
    pub lip: f64,
    pub screw: f64,
    pub standoffs: bool,
    pub so_x: f64,
    pub so_y: f64,
    pub so_height: f64,
    pub so_hole: f64,
    pub so_dia: f64,
    /// (x, y, hole diameter, post diameter) from the box's centre, instead of the rectangle of
    /// four that so_x / so_y describe
    pub standoff_spots: Option<Vec<[f64; 4]>>,
}

fn round_post(pr: f64, x: f64, y: f64, sx: f64, sy: f64, grow: f64) -> Vec<Shape> {
    // a round post, joined to its corner by a square block so it can't stand loose
    let r = pr + grow;
    vec![shape1(circle(r, x, y, None)), shape1(rrect(r, r, 0.0, x + sx * r / 2.0, y + sy * r / 2.0, None))]
}

pub fn make_box(s: &BoxSettings) -> Result<Vec<Solid>, String> {
    let (width, depth, wall) = (s.width, s.depth, s.wall);
    let (w, d) = (width + 2.0 * wall, depth + 2.0 * wall);
    let r_out = s.radius.min(w / 2.0).min(d / 2.0);
    let r_in = if r_out > 0.0 { (r_out - wall).max(0.5) } else { 0.0 };
    let outer = vec![shape1(rrect(w, d, r_out, 0.0, 0.0, None))];
    let inner = vec![shape1(rrect(width, depth, r_in, 0.0, 0.0, None))];
    let top = s.floor + s.height;

    let mut layers: Vec<Layer> = vec![(0.0, s.floor, outer.clone())];
    let walls = minus(&outer, &[&inner]);
    let mut holes: Vec<Shape> = Vec::new();
    let mut posts: Vec<Shape> = Vec::new();
    let mut spots: Vec<[f64; 4]> = Vec::new();
    let pr = (s.screw * 1.2).max(s.screw / 2.0 + 1.6);   // screw post radius
    if s.lid == "screw" {
        let (px, py) = (width / 2.0 - pr + 0.5, depth / 2.0 - pr + 0.5);   // tucked into the corners
        if px <= pr || py <= pr {
            return Err("the box is too small for screw posts: make it bigger or use a lift-off lid".into());
        }
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                spots.push([sx * px, sy * py, sx, sy]);
            }
        }
        let all: Vec<Shape> = spots.iter().flat_map(|q| round_post(pr, q[0], q[1], q[2], q[3], 0.0)).collect();
        posts = boolean(&plus(&[&all]), &outer, Op::Intersect, TOL);
        // a pilot hole for a self-tapping screw
        holes = spots.iter().map(|q| shape1(circle(s.screw * 0.42, q[0], q[1], None))).collect();
    }
    layers.push((s.floor, top, minus(&plus(&[&walls, &posts]), &[&holes])));
    if s.standoffs {
        let spots_so: Vec<[f64; 4]> = match &s.standoff_spots {
            Some(x) => x.clone(),
            None => {
                if s.so_x / 2.0 + s.so_dia / 2.0 > width / 2.0 || s.so_y / 2.0 + s.so_dia / 2.0 > depth / 2.0 {
                    return Err("the standoffs don't fit inside the box: reduce their spacing or enlarge the box".into());
                }
                let mut v = Vec::new();
                for sx in [-1.0, 1.0] {
                    for sy in [-1.0, 1.0] {
                        v.push([sx * s.so_x / 2.0, sy * s.so_y / 2.0, s.so_hole, s.so_dia]);
                    }
                }
                v
            }
        };
        let posts_so: Vec<Shape> = spots_so.iter().map(|q| disc(q[3] / 2.0, q[0], q[1], 0.0)).collect();
        let holes_so: Vec<Shape> = spots_so.iter().filter(|q| q[2] > 0.0).map(|q| disc(q[2] / 2.0, q[0], q[1], 0.0)).collect();
        layers.push((s.floor, s.floor + s.so_height, minus(&posts_so, &[&holes_so])));
    }
    let mut parts = vec![stack(&layers, "Box")?];

    if s.lid != "none" {
        let c = s.clearance;
        let plate = if s.lid == "screw" {
            let h: Vec<Shape> = spots.iter().map(|q| shape1(circle(s.screw / 2.0 + 0.2, q[0], q[1], None))).collect();
            minus(&outer, &[&h])
        } else {
            outer.clone()
        };
        let mut l: Vec<Layer> = vec![(0.0, s.floor, plate)];
        if s.lip > 0.0 {
            if width - 2.0 * c - 2.0 * wall <= 0.0 || depth - 2.0 * c - 2.0 * wall <= 0.0 {
                return Err("the box is too small for a lid lip: set the lip height to 0".into());
            }
            let ro = if r_in > 0.0 { (r_in - c).max(0.3) } else { 0.0 };
            let ri = if r_in > 0.0 { (r_in - c - wall).max(0.3) } else { 0.0 };
            let ring_out = vec![shape1(rrect(width - 2.0 * c, depth - 2.0 * c, ro, 0.0, 0.0, None))];
            let ring_in = vec![shape1(rrect(width - 2.0 * c - 2.0 * wall, depth - 2.0 * c - 2.0 * wall, ri, 0.0, 0.0, None))];
            let mut lip_ring = minus(&ring_out, &[&ring_in]);
            if s.lid == "screw" {
                // the lip goes around the posts
                let all: Vec<Shape> = spots.iter().flat_map(|q| round_post(pr, q[0], q[1], q[2], q[3], c)).collect();
                lip_ring = minus(&lip_ring, &[&plus(&[&all])]);
            }
            l.push((s.floor, s.floor + s.lip, lip_ring));
        }
        parts.push(translated(stack(&l, "Lid")?, w + 10.0, 0.0, 0.0));   // symmetric, so face down still fits
    }
    Ok(parts)
}
