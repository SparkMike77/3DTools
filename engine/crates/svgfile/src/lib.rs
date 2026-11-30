//! SVG drawings read as filled 2D outlines, for extruding.
//!
//! The drawing is read the way the svgelements library read it for this app before, so files come
//! in at the same size and place: lengths in CSS pixels (96 per inch, a millimetre taken as
//! 0.0393701 in as it did), the root viewBox mapped onto the given width and height (its scale
//! written to 12 decimals and read back, as it did), styles from attributes, <style> rules (*,
//! tag, #id, .class, tag.class, for the elements after the rule) and style attributes, <use>
//! copies, and every filled shape (fill other than "none", black by default) with its fill rule.
//! Arcs, quadratic and cubic Béziers are flattened in drawing pixels to pieces about half a pixel
//! long (2 to 64 per curve).
//!
//! Where svgelements dropped a rectangle's or ellipse's transform (rotated, skewed or mirrored
//! ones), the transform is applied here; and shapes inside <symbol>, <mask> and <marker> are only
//! drawn where a <use> places them.

use forms::profile::{self, Fill};
use forms::{Ring, Shape};
use regex::Regex;
use fixedhash::HashMap;
use std::f64::consts::TAU;
use std::sync::OnceLock;

type P = [f64; 2];

const PPI: f64 = 96.0;
const ERROR: f64 = 1e-12;
/// SVG user units are CSS pixels.
pub const MM_PER_PX: f64 = 25.4 / 96.0;
const FLOAT: &str = r"[-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_HREF: &str = "{http://www.w3.org/1999/xlink}href";

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

// --- the affine matrix, composed as svgelements composed it --------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Matrix {
    const I: Matrix = Matrix { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Matrix {
        Matrix { a, b, c, d, e, f }
    }

    /// `m` first, then `s`.
    fn multiply(m: &Matrix, s: &Matrix) -> Matrix {
        Matrix {
            a: s.a * m.a + s.c * m.b + s.e * 0.0,
            b: s.b * m.a + s.d * m.b + s.f * 0.0,
            c: s.a * m.c + s.c * m.d + s.e * 0.0,
            d: s.b * m.c + s.d * m.d + s.f * 0.0,
            e: s.a * m.e + s.c * m.f + s.e * 1.0,
            f: s.b * m.e + s.d * m.f + s.f * 1.0,
        }
    }

    /// `mx` before what this matrix does.
    fn pre_cat(&mut self, mx: Matrix) {
        *self = Matrix::multiply(&mx, self);
    }

    /// `mx` after what this matrix does.
    fn post_cat(&mut self, mx: Matrix) {
        *self = Matrix::multiply(self, &mx);
    }

    fn translate(tx: f64, ty: f64) -> Matrix {
        Matrix::new(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    fn rotate(angle: f64) -> Matrix {
        let (ct, st) = (angle.cos(), angle.sin());
        Matrix::new(ct, st, -st, ct, 0.0, 0.0)
    }

    fn pre_translate(&mut self, tx: f64, ty: f64) {
        self.pre_cat(Matrix::translate(tx, ty));
    }

    fn pre_scale(&mut self, sx: f64, sy: f64, x: f64, y: f64) {
        if x == 0.0 && y == 0.0 {
            self.pre_cat(Matrix::new(sx, 0.0, 0.0, sy, 0.0, 0.0));
        } else {
            self.pre_translate(x, y);
            self.pre_scale(sx, sy, 0.0, 0.0);
            self.pre_translate(-x, -y);
        }
    }

    fn pre_rotate(&mut self, angle: f64, x: f64, y: f64) {
        if x == 0.0 && y == 0.0 {
            self.pre_cat(Matrix::rotate(angle));
        } else {
            self.pre_translate(x, y);
            self.pre_rotate(angle, 0.0, 0.0);
            self.pre_translate(-x, -y);
        }
    }

    fn pre_skew(&mut self, aa: f64, bb: f64, x: f64, y: f64) {
        if x == 0.0 && y == 0.0 {
            self.pre_cat(Matrix::new(1.0, bb.tan(), aa.tan(), 1.0, 0.0, 0.0));
        } else {
            self.pre_translate(x, y);
            self.pre_skew(aa, bb, 0.0, 0.0);
            self.pre_translate(-x, -y);
        }
    }

    fn post_rotate(&mut self, angle: f64, x: f64, y: f64) {
        if x == 0.0 && y == 0.0 {
            self.post_cat(Matrix::rotate(angle));
        } else {
            let mut m = Matrix::I;
            m.post_cat(Matrix::translate(-x, -y));
            m.post_cat(Matrix::rotate(angle));
            m.post_cat(Matrix::translate(x, y));
            self.post_cat(m);
        }
    }

    fn apply(&self, p: P) -> P {
        [p[0] * self.a + p[1] * self.c + 1.0 * self.e, p[0] * self.b + p[1] * self.d + 1.0 * self.f]
    }

    fn det(&self) -> f64 {
        self.a * self.d - self.c * self.b
    }

    /// A transform attribute's operations, each before what is there already (so the string reads
    /// as SVG means it: the last operation acts first).
    fn parse_into(&mut self, text: &str, vw: f64, vh: f64) {
        static TEMPLATE: OnceLock<Regex> = OnceLock::new();
        static PARAM: OnceLock<Regex> = OnceLock::new();
        let template = re(&TEMPLATE, r"(matrix|translate|translatex|translatey|scale|scalex|scaley|rotate|skew|skewx|skewy)[\s\t\n]*\(([^)]+)\)");
        let param = re(&PARAM, &format!(r"({FLOAT})[\s\t\n]*(cm|mm|Q|in|pt|pc|px|em|cx|ch|rem|vw|vh|vmin|vmax|deg|grad|rad|turn|%)?"));
        let lower = text.to_lowercase();
        for cap in template.captures_iter(&lower) {
            let name = &cap[1];
            let params: Vec<String> = param.captures_iter(&cap[2]).map(|p| format!("{}{}", &p[1], p.get(2).map_or("", |m| m.as_str()))).collect();
            let num = |i: usize| params.get(i).and_then(|s| s.parse::<f64>().ok());
            let len = |i: usize, rel: f64| params.get(i).map(|s| Length::parse(s).value(rel));
            let angle = |i: usize| params.get(i).map(|s| parse_angle(s));
            match name {
                "matrix" => {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (num(0), num(1), num(2), num(3), num(4), num(5)) {
                        self.pre_cat(Matrix::new(a, b, c, d, e, f));
                    }
                }
                "translate" => {
                    if let Some(x) = len(0, vw) {
                        self.pre_translate(x, len(1, vh).unwrap_or(0.0));
                    }
                }
                "translatex" => self.pre_translate(len(0, vw).unwrap_or(0.0), 0.0),
                "translatey" => self.pre_translate(0.0, len(0, vh).unwrap_or(0.0)),
                "scale" => {
                    if let Some(sx) = num(0) {
                        self.pre_scale(sx, num(1).unwrap_or(sx), num(2).unwrap_or(0.0), num(3).unwrap_or(0.0));
                    }
                }
                "scalex" => self.pre_scale(num(0).unwrap_or(1.0), 1.0, 0.0, 0.0),
                "scaley" => self.pre_scale(1.0, num(0).unwrap_or(1.0), 0.0, 0.0),
                "rotate" => {
                    if let Some(a) = angle(0) {
                        self.pre_rotate(a, len(1, vw).unwrap_or(0.0), len(2, vh).unwrap_or(0.0));
                    }
                }
                "skew" => {
                    if let (Some(a), Some(b)) = (angle(0), angle(1)) {
                        self.pre_skew(a, b, len(2, vw).unwrap_or(0.0), len(3, vh).unwrap_or(0.0));
                    }
                }
                "skewx" => {
                    if let Some(a) = angle(0) {
                        self.pre_skew(a, 0.0, len(1, vw).unwrap_or(0.0), len(2, vh).unwrap_or(0.0));
                    }
                }
                _ => {
                    if let Some(b) = angle(0) {
                        self.pre_skew(0.0, b, len(1, vw).unwrap_or(0.0), len(2, vh).unwrap_or(0.0));
                    }
                }
            }
        }
    }
}

/// An angle as written ("30", "30deg", "1rad", "0.5turn", "100grad"), in radians.
fn parse_angle(s: &str) -> f64 {
    let s = s.to_lowercase();
    let n = |t: &str| t.trim().parse::<f64>().unwrap_or(0.0);
    if let Some(t) = s.strip_suffix("deg") {
        TAU * n(t) / 360.0
    } else if let Some(t) = s.strip_suffix("grad") {
        TAU * n(t) / 400.0
    } else if let Some(t) = s.strip_suffix("rad") {
        n(t)
    } else if let Some(t) = s.strip_suffix("turn") {
        TAU * n(t)
    } else if let Some(t) = s.strip_suffix('%') {
        TAU * (n(t) / 100.0)
    } else {
        TAU * n(&s) / 360.0
    }
}

// --- lengths --------------------------------------------------------------------------------

struct Length {
    amount: f64,
    units: String,
}

impl Length {
    /// The first number in the text and the letters after it (0 when there is no number).
    fn parse(text: &str) -> Length {
        static LEN: OnceLock<Regex> = OnceLock::new();
        let r = re(&LEN, &format!(r"({FLOAT})([A-Za-z%]*)"));
        match r.captures(text) {
            Some(c) => Length { amount: c[1].parse().unwrap_or(0.0), units: c[2].to_string() },
            None => Length { amount: 0.0, units: String::new() },
        }
    }

    /// In pixels; percentages of `relative`.
    fn value(&self, relative: f64) -> f64 {
        let a = self.amount;
        match self.units.as_str() {
            "%" => a / 100.0 * relative,
            "mm" => a * PPI * 0.0393701,
            "cm" => a * PPI * 0.393701,
            "in" => a * PPI,
            "pt" => a * 4.0 / 3.0,
            "pc" => a * 16.0,
            "em" | "rem" => a * 16.0,
            "ex" => a * 8.0,
            _ => a,
        }
    }
}

/// Python's "%.12f" with trailing zeros dropped (how svgelements wrote the viewBox transform).
fn str12(x: f64) -> String {
    let s = format!("{x:.12}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// The transform an <svg> element's viewBox implies (SVG 2.0 8.2), as transform text.
#[allow(clippy::too_many_arguments)]
fn viewbox_transform(ex: f64, ey: f64, ew: f64, eh: f64, vx: f64, vy: f64, vw: f64, vh: f64, aspect: Option<&str>) -> String {
    let (align, meet) = match aspect {
        Some(a) => {
            let parts: Vec<&str> = a.split(' ').collect();
            (parts[0].to_string(), parts.get(1).unwrap_or(&"meet").to_string())
        }
        None => ("xMidyMid".to_string(), "meet".to_string()),
    };
    let (mut sx, mut sy) = (ew / vw, eh / vh);
    if align != "none" && meet == "meet" {
        sx = sx.min(sy);
        sy = sx;
    } else if align != "none" && meet == "slice" {
        sx = sx.max(sy);
        sy = sx;
    }
    let mut tx = ex - vx * sx;
    let mut ty = ey - vy * sy;
    let al = align.to_lowercase();
    if al.contains("xmid") {
        tx += (ew - vw * sx) / 2.0;
    }
    if al.contains("xmax") {
        tx += ew - vw * sx;
    }
    if al.contains("ymid") {
        ty += (eh - vh * sy) / 2.0;
    }
    if al.contains("ymax") {
        ty += eh - vh * sy;
    }
    if tx == 0.0 && ty == 0.0 {
        if sx == 1.0 && sy == 1.0 { String::new() } else { format!("scale({}, {})", str12(sx), str12(sy)) }
    } else if sx == 1.0 && sy == 1.0 {
        format!("translate({}, {})", str12(tx), str12(ty))
    } else {
        format!("translate({}, {}) scale({}, {})", str12(tx), str12(ty), str12(sx), str12(sy))
    }
}

// --- path segments ----------------------------------------------------------------------------

fn same(p: P, q: P) -> bool {
    (p[0] - q[0]).abs() <= ERROR && (p[1] - q[1]).abs() <= ERROR
}

fn dist(p: P, q: P) -> f64 {
    let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
    (dx * dx + dy * dy).sqrt()
}

fn hypot(p: P) -> f64 {
    p[0].hypot(p[1])
}

fn angle(p: P, q: P) -> f64 {
    (q[1] - p[1]).atan2(q[0] - p[0])
}

/// An elliptical arc as svgelements kept it: the points at t = 0 (`prx`) and t = tau / 4 (`pry`)
/// of its ellipse, and the sweep in t.
#[derive(Clone, Copy, Debug)]
struct Arc {
    start: P,
    end: P,
    center: P,
    prx: P,
    pry: P,
    sweep: f64,
}

impl Arc {
    /// From SVG's parameters (rx ry x-axis-rotation large-arc-flag sweep-flag x y).
    fn svg(start: P, mut rx: f64, mut ry: f64, rotation: f64, large: bool, sweep_flag: bool, end: P) -> Arc {
        if same(start, end) || rx == 0.0 || ry == 0.0 {
            return Arc { start, end, center: start, prx: start, pry: start, sweep: 0.0 };
        }
        let (cosr, sinr) = (rotation.to_radians().cos(), rotation.to_radians().sin());
        let dx = (start[0] - end[0]) / 2.0;
        let dy = (start[1] - end[1]) / 2.0;
        let x1 = cosr * dx + sinr * dy;
        let x1sq = x1 * x1;
        let y1 = -sinr * dx + cosr * dy;
        let y1sq = y1 * y1;
        let mut rxsq = rx * rx;
        let mut rysq = ry * ry;
        let check = (x1sq / rxsq) + (y1sq / rysq);
        if check > 1.0 {
            rx *= check.sqrt();
            ry *= check.sqrt();
            rxsq = rx * rx;
            rysq = ry * ry;
        }
        let t1 = rxsq * y1sq;
        let t2 = rysq * x1sq;
        let mut c = ((rxsq * rysq - t1 - t2) / (t1 + t2)).abs().sqrt();
        if large == sweep_flag {
            c = -c;
        }
        let cxp = c * rx * y1 / ry;
        let cyp = -c * ry * x1 / rx;
        let center = [(cosr * cxp - sinr * cyp) + ((start[0] + end[0]) / 2.0), (sinr * cxp + cosr * cyp) + ((start[1] + end[1]) / 2.0)];
        let ux = (x1 - cxp) / rx;
        let uy = (y1 - cyp) / ry;
        let vx = (-x1 - cxp) / rx;
        let vy = (-y1 - cyp) / ry;
        let n = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
        let p = ux * vx + uy * vy;
        let d = (p / n).clamp(-1.0, 1.0);
        let mut delta = d.acos().to_degrees();
        if (ux * vy - uy * vx) < 0.0 {
            delta = -delta;
        }
        delta = delta.rem_euclid(360.0);
        if !sweep_flag {
            delta -= 360.0;
        }
        let mut rot = Matrix::I;
        rot.post_rotate(TAU * rotation / 360.0, center[0], center[1]);
        let prx = rot.apply([center[0] + rx, center[1]]);
        let pry = rot.apply([center[0], center[1] + ry]);
        Arc { start, end, center, prx, pry, sweep: TAU * delta / 360.0 }
    }

    /// From its ends and centre, its radii (with the rotation of its x axis) and its sweep.
    fn with(start: P, end: P, center: P, rx: f64, ry: f64, rotation: f64, sweep: f64) -> Arc {
        let polar = |a: f64, r: f64| [center[0] + a.cos() * r, center[1] + a.sin() * r];
        Arc { start, end, center, prx: polar(rotation, rx), pry: polar(rotation + TAU / 4.0, ry), sweep }
    }

    /// A rounded corner of a rectangle: a quarter of the ellipse with these radii.
    fn corner(start: P, end: P, rx: f64, ry: f64) -> Arc {
        let mut center = [start[0], end[1]];
        let o = (center[1] - start[1]) * (end[0] - center[0]) - (center[0] - start[0]) * (end[1] - center[1]);
        let cw = o > 0.0;
        if !cw {
            center = [end[0], start[1]];
        }
        Arc { start, end, center, prx: [center[0] + rx, center[1]], pry: [center[0], center[1] + ry], sweep: TAU / 4.0 }
    }

    fn transform(&mut self, m: &Matrix) {
        for p in [&mut self.start, &mut self.end, &mut self.center, &mut self.prx, &mut self.pry] {
            *p = m.apply(*p);
        }
        if m.det() < 0.0 {
            self.sweep = -self.sweep;
        }
    }

    fn rx(&self) -> f64 {
        dist(self.center, self.prx)
    }

    fn ry(&self) -> f64 {
        dist(self.center, self.pry)
    }

    fn rotation(&self) -> f64 {
        angle(self.center, self.prx)
    }

    fn t_of(&self, angle: f64) -> f64 {
        let (a, b) = (self.rx(), self.ry());
        let mut t = (a * angle.tan()).atan2(b);
        let m = angle.abs() % TAU;
        if TAU / 4.0 * 3.0 >= m && m > TAU / 4.0 {
            t += TAU / 2.0;
        }
        t
    }

    fn point_at_t(&self, t: f64) -> P {
        let rot = self.rotation();
        let (a, b) = (self.rx(), self.ry());
        let (cr, sr) = (rot.cos(), rot.sin());
        let (ct, st) = (t.cos(), t.sin());
        [self.center[0] + a * ct * cr - b * st * sr, self.center[1] + a * ct * sr + b * st * cr]
    }

    fn start_t(&self) -> f64 {
        // t at the point of the ellipse in the direction of the start, as svgelements found it
        let mut ang = angle(self.center, self.start) - self.rotation();
        let p = if self.rx() == self.ry() { self.point_at_t(ang) } else { self.point_at_t(self.t_of(ang)) };
        ang = angle(self.center, p) - self.rotation();
        self.t_of(ang)
    }

    fn points(&self, positions: &[f64]) -> Vec<P> {
        if same(self.start, self.end) && self.sweep == 0.0 {
            return vec![self.start; positions.len()];
        }
        let t0 = self.start_t();
        positions
            .iter()
            .map(|&pos| {
                if pos == 0.0 {
                    self.start
                } else if pos == 1.0 {
                    self.end
                } else {
                    self.point_at_t(t0 + self.sweep * pos)
                }
            })
            .collect()
    }

    fn length(&self) -> f64 {
        if self.sweep == 0.0 {
            return 0.0;
        }
        let (a, b) = (self.rx(), self.ry());
        if (a - b).abs() < ERROR {
            return (a * self.sweep).abs();
        }
        let t0 = self.start_t();
        segment_length(&|pos: f64| if pos == 0.0 { self.start } else if pos == 1.0 { self.end } else { self.point_at_t(t0 + self.sweep * pos) })
    }
}

#[derive(Clone, Copy, Debug)]
enum Seg {
    Move(P),
    Line(P),
    Close(P),
    Quad(P, P, P),
    Cubic(P, P, P, P),
    Arc(Arc),
}

impl Seg {
    fn end(&self) -> P {
        match *self {
            Seg::Move(p) | Seg::Line(p) | Seg::Close(p) => p,
            Seg::Quad(_, _, e) | Seg::Cubic(_, _, _, e) => e,
            Seg::Arc(a) => a.end,
        }
    }

    fn transform(&mut self, m: &Matrix) {
        match self {
            Seg::Move(p) | Seg::Line(p) | Seg::Close(p) => *p = m.apply(*p),
            Seg::Quad(a, b, c) => {
                for p in [a, b, c] {
                    *p = m.apply(*p);
                }
            }
            Seg::Cubic(a, b, c, d) => {
                for p in [a, b, c, d] {
                    *p = m.apply(*p);
                }
            }
            Seg::Arc(a) => a.transform(m),
        }
    }
}

fn quad_at(p0: P, p1: P, p2: P, t: f64) -> P {
    let n = 1.0 - t;
    let (t2, n2, nt) = (t * t, n * n, n * t);
    std::array::from_fn(|k| n2 * p0[k] + 2.0 * nt * p1[k] + t2 * p2[k])
}

fn cubic_at(p0: P, p1: P, p2: P, p3: P, t: f64) -> P {
    let t3 = t * t * t;
    let n = 1.0 - t;
    let n3 = n * n * n;
    let t2n = t * t * n;
    let n2t = n * n * t;
    std::array::from_fn(|k| n3 * p0[k] + 3.0 * (n2t * p1[k] + t2n * p2[k]) + t3 * p3[k])
}

/// Length by halving until the chords agree within 1e-3 (at least 5 levels deep).
fn segment_length(at: &dyn Fn(f64) -> P) -> f64 {
    fn go(at: &dyn Fn(f64) -> P, s: f64, e: f64, ps: P, pe: P, depth: u32) -> f64 {
        let mid = (s + e) / 2.0;
        let pm = at(mid);
        let length = hypot([pe[0] - ps[0], pe[1] - ps[1]]);
        let length2 = hypot([pm[0] - ps[0], pm[1] - ps[1]]) + hypot([pe[0] - pm[0], pe[1] - pm[1]]);
        if length2 - length > 1e-3 || depth < 5 {
            go(at, s, mid, ps, pm, depth + 1) + go(at, mid, e, pm, pe, depth + 1)
        } else {
            length2
        }
    }
    go(at, 0.0, 1.0, at(0.0), at(1.0), 0)
}

fn quad_length(p0: P, p1: P, p2: P) -> f64 {
    let a = [p0[0] - 2.0 * p1[0] + p2[0], p0[1] - 2.0 * p1[1] + p2[1]];
    let b = [2.0 * (p1[0] - p0[0]), 2.0 * (p1[1] - p0[1])];
    let aa = 4.0 * (a[0] * a[0] + a[1] * a[1]);
    let bb = 4.0 * (a[0] * b[0] + a[1] * b[1]);
    let cc = b[0] * b[0] + b[1] * b[1];
    let closed = (|| {
        let abc = aa + bb + cc;
        if abc < 0.0 || aa <= 0.0 {
            return None;
        }
        let sabc = 2.0 * abc.sqrt();
        let a2 = aa.sqrt();
        let a32 = 2.0 * aa * a2;
        let c2 = 2.0 * cc.sqrt();
        let ba = bb / a2;
        let den = ba + c2;
        if den == 0.0 {
            return None;
        }
        let arg = (2.0 * a2 + ba + sabc) / den;
        if arg <= 0.0 {
            return None;
        }
        Some((a32 * sabc + a2 * bb * (sabc - c2) + (4.0 * cc * aa - bb * bb) * arg.ln()) / (4.0 * a32))
    })();
    closed.unwrap_or_else(|| {
        let (la, lb) = (hypot(a), hypot(b));
        if la < 1e-10 {
            lb
        } else {
            let k = lb / la;
            if k >= 2.0 { lb - la } else { la * (k * k / 2.0 - k + 1.0) }
        }
    })
}

// --- path data ---------------------------------------------------------------------------------

struct PathData<'a> {
    d: &'a str,
    pos: usize,
    segs: Vec<Seg>,
    /// Where the current subpath starts (the last move).
    close_to: bool,
}

impl<'a> PathData<'a> {
    fn skip(&mut self) {
        while self.pos < self.d.len() && matches!(self.d.as_bytes()[self.pos], b' ' | b',' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r') {
            self.pos += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.d.as_bytes().get(self.pos)?;
        if b"MmZzLlHhVvCcSsQqTtAa".contains(&c) {
            self.pos += 1;
            Some(c)
        } else {
            None
        }
    }

    fn float_here(&self) -> Option<usize> {
        static NUM: OnceLock<Regex> = OnceLock::new();
        let r = re(&NUM, &format!("^{FLOAT}"));
        r.find(&self.d[self.pos..]).map(|m| m.end())
    }

    /// Whether a number comes next (a "z" in its place closes the subpath).
    fn more(&mut self) -> bool {
        self.skip();
        if matches!(self.d.as_bytes().get(self.pos), Some(b'z' | b'Z')) {
            self.close_to = true;
            return false;
        }
        self.float_here().is_some()
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        if matches!(self.d.as_bytes().get(self.pos), Some(b'z' | b'Z')) {
            self.close_to = true;
            return None;
        }
        let n = self.float_here()?;
        let v = self.d[self.pos..self.pos + n].parse().ok();
        self.pos += n;
        v
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.d.as_bytes().get(self.pos)?;
        if c == b'0' || c == b'1' {
            self.pos += 1;
            Some(c == b'1')
        } else {
            None
        }
    }

    fn current(&self) -> Option<P> {
        self.segs.last().map(|s| s.end())
    }

    fn z_point(&self) -> Option<P> {
        self.segs.iter().rev().find_map(|s| if let Seg::Move(p) = s { Some(*p) } else { None }).or_else(|| self.segs.first().map(|s| s.end()))
    }

    /// A point (relative to the current point if `rel`), or the subpath's start where a "z"
    /// stands for it; Err on anything else.
    fn coord(&mut self, rel: bool) -> Result<Option<P>, ()> {
        let Some(x) = self.number() else {
            if self.close_to {
                return Ok(self.z_point());
            }
            return Ok(None);
        };
        let y = self.number().ok_or(())?;
        let c = if rel { self.current() } else { None };
        Ok(Some(match c {
            Some(c) => [x + c[0], y + c[1]],
            None => [x, y],
        }))
    }

    fn need(&mut self, rel: bool) -> Result<P, ()> {
        self.coord(rel)?.ok_or(())
    }

    fn smooth_point(&self) -> P {
        let cur = self.current().unwrap_or([0.0, 0.0]);
        match self.segs.last() {
            Some(Seg::Quad(_, c, _)) | Some(Seg::Cubic(_, _, c, _)) => [cur[0] + (cur[0] - c[0]), cur[1] + (cur[1] - c[1])],
            _ => cur,
        }
    }

    fn parse(&mut self) -> Result<(), ()> {
        while let Some(cmd) = self.command() {
            let rel = cmd.is_ascii_lowercase();
            match cmd.to_ascii_uppercase() {
                b'Z' => {
                    if self.more() {
                        return Err(());
                    }
                    let z = self.z_point();
                    self.segs.push(Seg::Close(z.unwrap_or([0.0, 0.0])));
                    self.close_to = false;
                }
                b'M' => {
                    if !self.more() {
                        return Err(());
                    }
                    let p = self.need(rel)?;
                    self.segs.push(Seg::Move(p));
                    while self.more() {
                        let p = self.need(rel)?;
                        self.segs.push(Seg::Line(p));
                    }
                }
                b'L' | b'T' => loop {
                    let p = self.need(rel)?;
                    if cmd.eq_ignore_ascii_case(&b'L') {
                        self.segs.push(Seg::Line(p));
                    } else {
                        let (s, c) = (self.current().unwrap_or([0.0, 0.0]), self.smooth_point());
                        self.segs.push(Seg::Quad(s, c, p));
                    }
                    if !self.more() {
                        break;
                    }
                },
                b'H' | b'V' => loop {
                    let v = self.number().ok_or(())?;
                    let s = self.current().ok_or(())?;
                    let p = match (cmd.to_ascii_uppercase(), rel) {
                        (b'H', true) => [s[0] + v, s[1]],
                        (b'H', false) => [v, s[1]],
                        (_, true) => [s[0], s[1] + v],
                        _ => [s[0], v],
                    };
                    self.segs.push(Seg::Line(p));
                    if !self.more() {
                        break;
                    }
                },
                b'C' => loop {
                    let (c1, c2, e) = (self.need(rel)?, self.need(rel)?, self.need(rel)?);
                    let s = self.current().unwrap_or([0.0, 0.0]);
                    self.segs.push(Seg::Cubic(s, c1, c2, e));
                    if !self.more() {
                        break;
                    }
                },
                b'Q' | b'S' => loop {
                    let (c, e) = (self.need(rel)?, self.need(rel)?);
                    let s = self.current().unwrap_or([0.0, 0.0]);
                    if cmd.eq_ignore_ascii_case(&b'Q') {
                        self.segs.push(Seg::Quad(s, c, e));
                    } else {
                        let c1 = self.smooth_point();
                        self.segs.push(Seg::Cubic(s, c1, c, e));
                    }
                    if !self.more() {
                        break;
                    }
                },
                _ => {
                    while self.more() {
                        let (rx, ry, rot) = (self.number().ok_or(())?, self.number().ok_or(())?, self.number().ok_or(())?);
                        let (large, sweep) = (self.flag().ok_or(())?, self.flag().ok_or(())?);
                        let e = self.need(rel)?;
                        let s = self.current().unwrap_or([0.0, 0.0]);
                        self.segs.push(Seg::Arc(Arc::svg(s, rx.abs(), ry.abs(), rot, large, sweep, e)));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The segments of path data, as far as it could be read.
fn path_segments(d: &str) -> Vec<Seg> {
    let mut p = PathData { d, pos: 0, segs: Vec::new(), close_to: false };
    let _ = p.parse();
    p.segs
}

// --- shapes ------------------------------------------------------------------------------------

/// Closed rings (y down, as drawn) from segments: curves cut into pieces about `tol` long.
fn rings(segs: &[Seg], tol: f64) -> Vec<Ring> {
    let mut out = Vec::new();
    let mut cur: Vec<P> = Vec::new();
    for s in segs {
        match *s {
            Seg::Move(p) => {
                if cur.len() >= 3 {
                    out.push(std::mem::take(&mut cur));
                }
                cur = vec![p];
            }
            Seg::Close(_) => {
                if cur.len() >= 3 {
                    out.push(std::mem::take(&mut cur));
                }
                cur = Vec::new();
            }
            Seg::Line(p) => cur.push(p),
            _ => {
                let length = match *s {
                    Seg::Quad(a, b, c) => quad_length(a, b, c),
                    Seg::Cubic(a, b, c, d) => segment_length(&|t| cubic_at(a, b, c, d, t)),
                    Seg::Arc(a) => a.length(),
                    _ => 0.0,
                };
                let n = (length / tol).ceil().clamp(2.0, 64.0) as usize;
                let ts: Vec<f64> = forms::linspace(0.0, 1.0, n + 1)[1..].to_vec();
                match *s {
                    Seg::Quad(a, b, c) => cur.extend(ts.iter().map(|&t| quad_at(a, b, c, t))),
                    Seg::Cubic(a, b, c, d) => cur.extend(ts.iter().map(|&t| cubic_at(a, b, c, d, t))),
                    Seg::Arc(a) => cur.extend(a.points(&ts)),
                    _ => {}
                }
            }
        }
    }
    if cur.len() >= 3 {
        out.push(cur);
    }
    out
}

/// Rectangle (with rounded corners when rx / ry are given).
fn rect_segments(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> Vec<Seg> {
    if rx == 0.0 && ry == 0.0 {
        return vec![Seg::Move([x, y]), Seg::Line([x + w, y]), Seg::Line([x + w, y + h]), Seg::Line([x, y + h]), Seg::Close([x, y])];
    }
    vec![
        Seg::Move([x + rx, y]),
        Seg::Line([x + w - rx, y]),
        Seg::Arc(Arc::corner([x + w - rx, y], [x + w, y + ry], rx, ry)),
        Seg::Line([x + w, y + h - ry]),
        Seg::Arc(Arc::corner([x + w, y + h - ry], [x + w - rx, y + h], rx, ry)),
        Seg::Line([x + rx, y + h]),
        Seg::Arc(Arc::corner([x + rx, y + h], [x, y + h - ry], rx, ry)),
        Seg::Line([x, y + ry]),
        Seg::Arc(Arc::corner([x, y + ry], [x + rx, y], rx, ry)),
        Seg::Close([x + rx, y]),
    ]
}

/// An ellipse as four quarter arcs, starting at its +x end.
fn ellipse_segments(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<Seg> {
    let at = |t: f64| [cx + rx * t.cos() * 1.0 - ry * t.sin() * 0.0, cy + rx * t.cos() * 0.0 + ry * t.sin() * 1.0];
    let step = TAU / 4.0;
    let mut segs = vec![Seg::Move(at(0.0))];
    let (mut t0, mut t1) = (0.0, step);
    for _ in 0..4 {
        segs.push(Seg::Arc(Arc::with(at(t0), at(t1), [cx, cy], rx, ry, 0.0, step)));
        t0 = t1;
        t1 += step;
    }
    segs.push(Seg::Close(at(0.0)));
    segs
}

fn coord_pairs(text: &str) -> Vec<P> {
    static PAIR: OnceLock<Regex> = OnceLock::new();
    let r = re(&PAIR, &format!(r"({FLOAT})(?:\s*,\s*|\s+)({FLOAT})|({FLOAT})({FLOAT})"));
    // (?=-) in svgelements' pattern: a pair may run together when the second starts with a sign
    r.captures_iter(text)
        .filter_map(|c| match (c.get(1), c.get(2), c.get(3), c.get(4)) {
            (Some(a), Some(b), _, _) => Some([a.as_str().parse().ok()?, b.as_str().parse().ok()?]),
            (_, _, Some(a), Some(b)) if b.as_str().starts_with('-') => Some([a.as_str().parse().ok()?, b.as_str().parse().ok()?]),
            _ => None,
        })
        .collect()
}

// --- the document ------------------------------------------------------------------------------

struct Walk<'a> {
    ids: HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    styles: HashMap<String, String>,
    width: f64,
    height: f64,
    stop: bool,
    shapes: Vec<Shape>,
    error: Option<String>,
}

#[derive(Clone)]
struct Ctx {
    values: HashMap<String, String>,
    m: Matrix,
    rendered: bool,
    root_seen: bool,
}

fn tag_of(n: &roxmltree::Node) -> String {
    match n.tag_name().namespace() {
        None => n.tag_name().name().to_string(),
        Some(ns) if ns == SVG_NS => n.tag_name().name().to_string(),
        Some(ns) => format!("{{{ns}}}{}", n.tag_name().name()),
    }
}

impl<'a> Walk<'a> {
    fn visit(&mut self, node: roxmltree::Node<'a, 'a>, parent: &Ctx, via_use: bool, depth: usize) {
        if self.stop || depth > 64 || self.error.is_some() {
            return;
        }
        let none = |v: &HashMap<String, String>| v.get("display").is_some_and(|d| d.to_lowercase() == "none");
        if none(&parent.values) {
            return;
        }
        let tag = tag_of(&node);
        let mut attrs: HashMap<String, String> = HashMap::default();
        for a in node.attributes() {
            let k = match a.namespace() {
                None => a.name().to_string(),
                Some(ns) => format!("{{{ns}}}{}", a.name()),
            };
            attrs.insert(k, a.value().to_string());
        }
        // style rules, then the style attribute: later ones win
        let mut style = String::new();
        fn add(s: &str, style: &mut String, sep: bool) {
            if sep && !style.is_empty() {
                style.push(';');
            }
            style.push_str(s);
        }
        if let Some(s) = self.styles.get("*") {
            add(s, &mut style, false);
        }
        if let Some(s) = self.styles.get(&tag) {
            add(s, &mut style, false);
        }
        if let Some(id) = attrs.get("id")
            && let Some(s) = self.styles.get(&format!("#{id}"))
        {
            add(s, &mut style, true);
        }
        if let Some(class) = attrs.get("class").cloned() {
            for c in class.split(' ') {
                for sel in [format!(".{c}"), format!("{tag}.{c}")] {
                    if let Some(s) = self.styles.get(&sel) {
                        add(s, &mut style, true);
                    }
                }
            }
        }
        if let Some(s) = attrs.get("style").cloned() {
            add(&s, &mut style, true);
        }
        for item in style.split(';') {
            let kv: Vec<&str> = item.split(':').collect();
            if kv.len() == 2 {
                attrs.insert(kv[0].trim().to_string(), kv[1].trim().to_string());
            }
        }
        let mut ctx = parent.clone();
        for k in ["preserveAspectRatio", "viewBox", "id", "class", "clip-path"] {
            ctx.values.remove(k);
        }
        if let Some(t) = attrs.get("transform") {
            ctx.m.parse_into(t, self.width, self.height);
        }
        ctx.values.extend(attrs.clone());
        if none(&ctx.values) {
            return;
        }
        let num = |v: &HashMap<String, String>, k: &str, default: &str, rel: f64| Length::parse(v.get(k).map_or(default, |s| s.as_str())).value(rel);
        let mut follow: Option<roxmltree::Node> = None;
        match tag.as_str() {
            "svg" => {
                let first = !ctx.root_seen;
                let (rel_w, rel_h) = if first {
                    let vb = ctx.values.get("viewBox").map(|s| viewbox(s));
                    match vb {
                        Some(Some(v)) => (v[2], v[3]),
                        _ => (1000.0, 1000.0),
                    }
                } else {
                    (self.width, self.height)
                };
                let x = num(&ctx.values, "x", "0", rel_w);
                let y = num(&ctx.values, "y", "0", rel_h);
                let w = num(&ctx.values, "width", "100%", rel_w);
                let h = num(&ctx.values, "height", "100%", rel_h);
                // (svgelements swaps the two here; kept, as nested sizes follow from it)
                self.height = w;
                self.width = h;
                if let Some(Some(vb)) = ctx.values.get("viewBox").map(|s| viewbox(s)) {
                    if w == 0.0 || h == 0.0 {
                        self.stop = true;
                        return;
                    }
                    let t = viewbox_transform(x, y, w, h, vb[0], vb[1], vb[2], vb[3], ctx.values.get("preserveAspectRatio").map(|s| s.as_str()));
                    ctx.m.parse_into(&t, self.width, self.height);
                    self.width = vb[2];
                    self.height = vb[3];
                }
                ctx.root_seen = true;
            }
            "defs" | "clipPath" | "pattern" => ctx.rendered = false,
            "symbol" | "mask" | "marker" if !via_use => ctx.rendered = false,
            "use" => {
                let x = num(&ctx.values, "x", "0", self.width);
                let y = num(&ctx.values, "y", "0", self.height);
                if x != 0.0 || y != 0.0 {
                    ctx.m.parse_into(&format!("translate({x:?}, {y:?})"), self.width, self.height);
                }
                for k in ["x", "y", "width", "height"] {
                    ctx.values.remove(k);
                }
                let href = attrs.get("href").or_else(|| attrs.get(XLINK_HREF));
                follow = href.and_then(|h| h.strip_prefix('#').or(Some(h.get(1..).unwrap_or("")))).and_then(|id| self.ids.get(id).copied());
            }
            "path" | "circle" | "ellipse" | "polyline" | "polygon" | "rect" if ctx.rendered => self.shape(&tag, &ctx),
            _ => {}
        }
        for child in node.children().filter(|c| c.is_element()) {
            self.visit(child, &ctx, false, depth + 1);
        }
        if let Some(target) = follow {
            self.visit(target, &ctx, true, depth + 1);
        }
        if tag == "style" {
            let text: String = node.children().filter(|c| c.is_text()).map(|c| c.text().unwrap_or("")).collect();
            self.add_styles(&text);
        }
    }

    fn add_styles(&mut self, text: &str) {
        static COMMENT: OnceLock<Regex> = OnceLock::new();
        static RULE: OnceLock<Regex> = OnceLock::new();
        let text = re(&COMMENT, r"(?m)/\*[\s\S]*?\*/|//.*$").replace_all(text, "");
        for c in re(&RULE, r"([^{]+)\s*\{\s*([^}]+)\s*\}").captures_iter(text.trim()) {
            let value = c[2].trim().to_string();
            for sel in c[1].trim().split(',') {
                let sel = sel.trim().to_string();
                match self.styles.get_mut(&sel) {
                    None => {
                        self.styles.insert(sel, value.clone());
                    }
                    Some(s) => {
                        if !s.ends_with(';') {
                            s.push(';');
                        }
                        s.push_str(&value);
                    }
                }
            }
        }
    }

    fn shape(&mut self, tag: &str, ctx: &Ctx) {
        let v = &ctx.values;
        if v.get("fill").is_some_and(|f| f.trim().eq_ignore_ascii_case("none")) {
            return;
        }
        let (w, h) = (self.width, self.height);
        let len = |k: &str, rel: f64| v.get(k).map(|s| Length::parse(s).value(rel));
        let m = &ctx.m;
        let reifiable = m.a * m.d >= 0.0 && m.b == 0.0 && m.c == 0.0 && m.a != 0.0 && m.d != 0.0;
        let mut segs = match tag {
            "path" => path_segments(v.get("d").map_or("", |s| s.as_str())),
            "polyline" | "polygon" => {
                let pts = coord_pairs(v.get("points").map_or("", |s| s.as_str()));
                if pts.is_empty() {
                    return;
                }
                let mut s = vec![Seg::Move(pts[0])];
                s.extend(pts[1..].iter().map(|p| Seg::Line(*p)));
                if tag == "polygon" {
                    s.push(Seg::Close(pts[0]));
                }
                s
            }
            "rect" => {
                let (mut x, mut y) = (len("x", w).unwrap_or(0.0), len("y", h).unwrap_or(0.0));
                let (mut rw, mut rh) = (len("width", w).unwrap_or(1.0), len("height", h).unwrap_or(1.0));
                let (rx, ry) = match (len("rx", w), len("ry", h)) {
                    (None, None) => (0.0, 0.0),
                    (Some(a), None) => (a, a),
                    (None, Some(b)) => (b, b),
                    (Some(a), Some(b)) => (a, b),
                };
                let (mut rx, mut ry) = if rx == 0.0 || ry == 0.0 { (0.0, 0.0) } else { (rx.min(rw / 2.0), ry.min(rh / 2.0)) };
                if rx < 0.0 && 0.0 < rw || ry < 0.0 && 0.0 < rh {
                    rx = 0.0;
                    ry = 0.0;
                }
                if rw == 0.0 || rh == 0.0 {
                    return;
                }
                if reifiable {
                    x = x * m.a + m.e;
                    y = y * m.d + m.f;
                    rx *= m.a;
                    ry *= m.d;
                    rw *= m.a;
                    rh *= m.d;
                    let s = rect_segments(x, y, rw, rh, rx, ry);
                    return self.add(&s, v);
                }
                rect_segments(x, y, rw, rh, rx, ry)
            }
            _ => {
                let (mut cx, mut cy) = (len("cx", w).unwrap_or(0.0), len("cy", h).unwrap_or(0.0));
                let (mut rx, mut ry) = match len("r", w) {
                    Some(r) => (r, v.get("r").map_or(r, |s| Length::parse(s).value(h))),
                    None => (len("rx", w).unwrap_or(1.0), len("ry", h).unwrap_or(1.0)),
                };
                if rx == 0.0 || ry == 0.0 {
                    return;
                }
                if reifiable {
                    cx = cx * m.a + m.e;
                    cy = cy * m.d + m.f;
                    rx *= m.a;
                    ry *= m.d;
                    let s = ellipse_segments(cx, cy, rx, ry);
                    return self.add(&s, v);
                }
                ellipse_segments(cx, cy, rx, ry)
            }
        };
        for s in segs.iter_mut() {
            s.transform(m);
        }
        self.add(&segs, v);
    }

    fn add(&mut self, segs: &[Seg], v: &HashMap<String, String>) {
        let rule = v.get("fill-rule").map_or("nonzero".to_string(), |s| s.to_lowercase());
        let rule = match rule.as_str() {
            "nonzero" => Fill::NonZero,
            "evenodd" => Fill::EvenOdd,
            other => {
                self.error = Some(format!("unknown fill rule {other:?}"));
                return;
            }
        };
        let rings: Vec<Ring> = rings(segs, 0.5)
            .into_iter()
            .filter_map(|r| profile::clean(&r.iter().map(|p| [p[0], -p[1]]).collect::<Vec<_>>(), 1e-9)) // SVG y points down
            .filter(|r| r.len() >= 3)
            .collect();
        if !rings.is_empty() {
            self.shapes.extend(profile::fill(&rings, rule, 1e-6));
        }
    }
}

fn viewbox(s: &str) -> Option<[f64; 4]> {
    static F: OnceLock<Regex> = OnceLock::new();
    let v: Vec<f64> = re(&F, FLOAT).find_iter(s).filter_map(|m| m.as_str().parse().ok()).collect();
    (v.len() >= 4).then(|| [v[0], v[1], v[2], v[3]])
}

/// Every filled shape of the drawing, in its own units (CSS pixels) with y up.
pub fn svg_shapes(text: &str) -> Result<Vec<Shape>, String> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, opt).map_err(|e| format!("not a readable SVG file ({e})"))?;
    let mut ids = HashMap::default();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attribute("id") {
            ids.insert(id, n); // the last of the same id wins, as it did
        }
    }
    let mut w = Walk { ids, styles: HashMap::default(), width: 1000.0, height: 1000.0, stop: false, shapes: Vec::new(), error: None };
    let mut values = HashMap::default();
    values.insert("color".to_string(), "black".to_string());
    values.insert("fill".to_string(), "black".to_string());
    values.insert("stroke".to_string(), "none".to_string());
    let ctx = Ctx { values, m: Matrix::I, rendered: true, root_seen: false };
    w.visit(doc.root_element(), &ctx, false, 0);
    if let Some(e) = w.error {
        return Err(e);
    }
    Ok(w.shapes)
}

/// The drawing's filled area in millimetres, centred on the origin, merged into separate shapes:
/// at its own size, or scaled to `width` mm across.
pub fn svg_outline(text: &str, width: Option<f64>) -> Result<Vec<Shape>, String> {
    let shapes = svg_shapes(text)?;
    if shapes.is_empty() {
        return Err("the SVG has no filled shapes (outlines drawn only as strokes are not used)".into());
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for s in &shapes {
        for p in &s.outer {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let k = match width {
        Some(wd) => wd / (hi[0] - lo[0]),
        None => MM_PER_PX,
    };
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let map = |r: &Ring| -> Ring { r.iter().map(|p| [(p[0] - c[0]) * k, (p[1] - c[1]) * k]).collect() };
    let scaled: Vec<Shape> = shapes.iter().map(|s| Shape::new(map(&s.outer), s.holes.iter().map(map).collect())).collect();
    Ok(profile::union(&scaled))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(shapes: &[Shape]) -> f64 {
        shapes.iter().map(|s| profile::area(&s.outer) + s.holes.iter().map(|h| profile::area(h)).sum::<f64>()).sum()
    }

    #[test]
    fn a_square_with_a_hole() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <path fill-rule="evenodd" d="M10 10 H90 V90 H10 Z M30 30 h40 v40 h-40 z"/></svg>"#;
        let s = svg_outline(svg, None).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].holes.len(), 1);
        assert!((area(&s) - (6400.0 - 1600.0)).abs() < 0.1, "{}", area(&s));
    }

    #[test]
    fn circles_rects_and_transforms() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">
            <style>.a { fill: red } #gone { display: none }</style>
            <circle class="a" cx="50" cy="50" r="40"/>
            <rect id="gone" x="0" y="0" width="10" height="10"/>
            <g transform="translate(100 0) rotate(45 50 50)"><rect x="25" y="25" width="50" height="50" rx="5"/></g>
            <rect x="0" y="0" width="5" height="5" fill="none"/></svg>"#;
        let s = svg_shapes(svg).unwrap();
        assert_eq!(s.len(), 2);
        let circle = profile::area(&s[0].outer);
        assert!((circle - std::f64::consts::PI * 1600.0).abs() < 10.0, "{circle}");
        let square = profile::area(&s[1].outer);
        assert!((square - (2500.0 - (4.0 - std::f64::consts::PI) * 25.0)).abs() < 1.0, "{square}");
        // the rotated square stands on its (rounded) corner
        let ys: Vec<f64> = s[1].outer.iter().map(|p| p[1]).collect();
        let span = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - ys.iter().cloned().fold(f64::INFINITY, f64::min);
        assert!((span - 2.0 * (20.0 * 2f64.sqrt() + 5.0)).abs() < 0.05, "{span}");
    }

    #[test]
    fn path_commands() {
        let segs = path_segments("M0,0 l10-5.5.5.5 Q 20 20 30 0 T 50 0 c1 2 3 4 5 6 s 1 1 2 2 a5 5 0 01 10 0 z m1 1 2 2");
        assert!(segs.len() >= 9);
        assert!(matches!(segs[1], Seg::Line(p) if p == [10.0, -5.5]));
        assert!(matches!(segs[2], Seg::Line(p) if p == [10.5, -5.0]));
    }

    #[test]
    fn pairs_run_together() {
        assert_eq!(coord_pairs("1,2 3 4 5-6"), vec![[1.0, 2.0], [3.0, 4.0], [5.0, -6.0]]);
    }
}
