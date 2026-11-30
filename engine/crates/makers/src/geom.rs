//! 2D building blocks for the makers: rings and shapes in millimetres, outer rings anticlockwise.

use std::f64::consts::PI;

use forms::profile::{boolean, offset, union, Op, TOL};
use forms::{P2, Ring, Shape, Solid};

/// Points for a quarter (or full) circle of this radius: about 0.25 mm apart, 4..32 a quarter.
pub fn arc_steps(radius: f64, quarter: bool) -> usize {
    let n = (radius * PI / 2.0 / 0.25).ceil().clamp(4.0, 32.0) as usize;
    if quarter { n } else { 4 * n }
}

/// numpy's linspace without the end point.
pub fn linspace_open(a: f64, b: f64, n: usize) -> Vec<f64> {
    let step = (b - a) / n as f64;
    (0..n).map(|k| k as f64 * step + a).collect()
}

pub fn circle(r: f64, cx: f64, cy: f64, n: Option<usize>) -> Ring {
    let n = n.unwrap_or_else(|| arc_steps(r, false));
    linspace_open(0.0, 2.0 * PI, n).iter().map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
}

/// A w x h rectangle centred on (cx, cy) with corners rounded to r. The point count depends only
/// on `n` (default from r), so insets of one rectangle line up point for point.
pub fn rrect(w: f64, h: f64, r: f64, cx: f64, cy: f64, n: Option<usize>) -> Ring {
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if r <= 1e-9 && n.is_none() {
        let (x, y) = (w / 2.0, h / 2.0);
        return vec![[cx - x, cy - y], [cx + x, cy - y], [cx + x, cy + y], [cx - x, cy + y]];
    }
    let n = n.unwrap_or_else(|| arc_steps(r, true));
    let mut pts = Vec::with_capacity(4 * (n + 1));
    for (k, (sx, sy)) in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].into_iter().enumerate() {
        let (ox, oy) = (cx + sx * (w / 2.0 - r), cy + sy * (h / 2.0 - r));
        let a0 = -PI / 2.0 + k as f64 * PI / 2.0;
        for t in forms::linspace(0.0, PI / 2.0, n + 1) {
            let a = a0 + t;
            pts.push([ox + r * a.cos(), oy + r * a.sin()]);
        }
    }
    pts
}

/// An outer ring and hole rings given anticlockwise (turned clockwise here).
pub fn shape(outer: Ring, holes: Vec<Ring>) -> Shape {
    Shape::new(outer, holes.into_iter().map(|mut h| {
        h.reverse();
        h
    }).collect())
}

pub fn shape1(outer: Ring) -> Shape {
    Shape::new(outer, vec![])
}

/// A disc of radius r, with a round hole of radius `hole` in the middle (0 for none).
pub fn disc(r: f64, cx: f64, cy: f64, hole: f64) -> Shape {
    let holes = if hole > 0.0 { vec![circle(hole, cx, cy, None)] } else { vec![] };
    shape(circle(r, cx, cy, None), holes)
}

pub fn moved(shapes: &[Shape], dx: f64, dy: f64) -> Vec<Shape> {
    let m = |r: &Ring| r.iter().map(|p| [p[0] + dx, p[1] + dy]).collect::<Ring>();
    shapes.iter().map(|s| Shape::new(m(&s.outer), s.holes.iter().map(m).collect())).collect()
}

/// `a` minus each of `bs` in turn.
pub fn minus(a: &[Shape], bs: &[&[Shape]]) -> Vec<Shape> {
    let mut out = union(a);
    for b in bs {
        if !b.is_empty() {
            out = boolean(&out, b, Op::Subtract, TOL);
        }
    }
    out
}

pub fn plus(sets: &[&[Shape]]) -> Vec<Shape> {
    union(&sets.iter().flat_map(|s| s.iter().cloned()).collect::<Vec<_>>())
}

pub fn grow(shapes: &[Shape], d: f64) -> Result<Vec<Shape>, String> {
    if d != 0.0 { offset(shapes, d, TOL) } else { Ok(union(shapes)) }
}

pub fn bounds(shapes: &[Shape]) -> (P2, P2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for s in shapes {
        for p in &s.outer {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo, hi)
}

pub fn translated(mut m: Solid, dx: f64, dy: f64, dz: f64) -> Solid {
    for p in &mut m.v {
        p[0] += dx;
        p[1] += dy;
        p[2] += dz;
    }
    m
}

/// Each shape scaled about `c` by k and moved so c lands on the origin.
pub fn centred(shapes: &[Shape], c: P2, k: f64) -> Vec<Shape> {
    let m = |r: &Ring| r.iter().map(|p| [(p[0] - c[0]) * k, (p[1] - c[1]) * k]).collect::<Ring>();
    shapes.iter().map(|s| Shape::new(m(&s.outer), s.holes.iter().map(m).collect())).collect()
}

/// The size of a ring's bounding box: (width, height).
pub fn extent(r: &Ring) -> P2 {
    let (lo, hi) = bounds(&[Shape::new(r.clone(), vec![])]);
    [hi[0] - lo[0], hi[1] - lo[1]]
}
