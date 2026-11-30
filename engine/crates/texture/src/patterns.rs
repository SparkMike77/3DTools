//! Tileable height patterns: h(u, v) in [0, 1], 1 = raised, one tile per unit of u (and ASPECT
//! units of v). Every pattern repeats exactly on the unit square (stone and wood every PERIOD
//! units), so a cylinder wrap with a whole number of tiles has no seam.

const SQ3: f64 = 1.7320508075688772;

fn fract(x: f64) -> f64 {
    x - x.floor()
}

/// Triangle wave, 0 at whole numbers, 1 halfway between.
fn tri(x: f64) -> f64 {
    1.0 - 2.0 * (fract(x) - 0.5).abs()
}

fn smooth(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A repeatable pseudo-random value in [0, 1) per integer cell.
fn hash(ix: f64, iy: f64, seed: i64) -> f64 {
    let (ix, iy) = (ix as i64, iy as i64);
    let mut h = ix.wrapping_mul(374761393).wrapping_add(iy.wrapping_mul(668265263)).wrapping_add(seed.wrapping_mul(2147483647)) & 0xFFFF_FFFF;
    h = ((h ^ (h >> 13)).wrapping_mul(1274126177)) & 0xFFFF_FFFF;
    (h ^ (h >> 16)) as f64 / 4294967296.0
}

/// Diamond knurl: pyramids between two sets of crossing 45 degree grooves.
pub fn knurl(u: f64, v: f64) -> f64 {
    tri(u + v).min(tri(u - v))
}

/// Round domes, rows offset by half a tile (two per tile).
pub fn bumps(u: f64, v: f64) -> f64 {
    let mut best = f64::INFINITY;
    for (cx, cy) in [(0.5, 0.25), (0.0, 0.75), (1.0, 0.75)] {
        for oy in [-1.0, 0.0, 1.0] {
            let du = u - u.floor() - cx;
            let dv = v - v.floor() - cy - oy;
            best = best.min(du * du + dv * dv);
        }
    }
    let r = 0.25 * 0.95;
    (1.0 - best / (r * r)).clamp(0.0, 1.0).sqrt()
}

/// Rounded ribs running along v (upright on the sides of a part).
pub fn ribs(u: f64, _v: f64) -> f64 {
    0.5 - 0.5 * (2.0 * std::f64::consts::PI * u).cos()
}

/// Raised hexagonal tiles with grooves between them; the tile is sqrt(3) tall (see ASPECT).
pub fn hex(u: f64, v: f64) -> f64 {
    let mut best = f64::INFINITY;
    for off in [0.0, 0.5] {
        let cx = (u - off).round_ties_even() + off;
        let cy = ((v / SQ3 - off).round_ties_even() + off) * SQ3;
        let (dx, dy) = (u - cx, v - cy);
        let d = dx.abs().max((0.5 * dx + SQ3 / 2.0 * dy).abs().max((0.5 * dx - SQ3 / 2.0 * dy).abs()));
        best = best.min(d);
    }
    smooth(0.5, 0.38, best)
}

/// Flagstones about one unit across: random Voronoi cells with grooves between them, each a
/// slightly different height. Repeats every 4 units.
pub fn stone(u: f64, v: f64) -> f64 {
    let cells = 4.0;
    let (ix, iy) = (u.floor(), v.floor());
    let (mut f1, mut f2, mut lift) = (f64::INFINITY, f64::INFINITY, 0.0);
    for dx in [-1.0, 0.0, 1.0] {
        for dy in [-1.0, 0.0, 1.0] {
            let (cx, cy) = (ix + dx, iy + dy);
            let (wx, wy) = (cx.rem_euclid(cells), cy.rem_euclid(cells));
            let px = cx + 0.15 + 0.7 * hash(wx, wy, 1);
            let py = cy + 0.15 + 0.7 * hash(wx, wy, 2);
            let d = (u - px).hypot(v - py);
            if d < f1 {
                f2 = f1;
                lift = hash(wx, wy, 3);
                f1 = d;
            } else {
                f2 = f2.min(d);
            }
        }
    }
    smooth(0.0, 0.18, f2 - f1) * (0.75 + 0.25 * lift)
}

fn value_noise(x: f64, y: f64, period: f64, seed: i64) -> f64 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |a: f64, b: f64| hash(a.rem_euclid(period), b.rem_euclid(period), seed);
    let a = h(ix, iy) * (1.0 - sx) + h(ix + 1.0, iy) * sx;
    let b = h(ix, iy + 1.0) * (1.0 - sx) + h(ix + 1.0, iy + 1.0) * sx;
    a * (1.0 - sy) + b * sy
}

/// Wood grain: wavy grain lines one unit apart, running along v. Repeats every 8 units.
pub fn wood(u: f64, v: f64) -> f64 {
    let n = value_noise(u * 0.5, v * 0.25, 2.0, 7) + 0.35 * value_noise(u, v * 0.5, 4.0, 11);
    tri(u + 1.6 * n).powf(1.5)
}

pub const NAMES: [&str; 6] = ["knurl", "hex", "bumps", "ribs", "stone", "wood"];

pub fn by_name(name: &str) -> Option<fn(f64, f64) -> f64> {
    Some(match name {
        "knurl" => knurl,
        "hex" => hex,
        "bumps" => bumps,
        "ribs" => ribs,
        "stone" => stone,
        "wood" => wood,
        _ => return None,
    })
}

/// Tile height / tile width, where it isn't 1.
pub fn aspect(name: &str) -> f64 {
    if name == "hex" { SQ3 } else { 1.0 }
}

/// How many units the pattern takes to repeat (a cylinder wrap uses a multiple of this).
pub fn period(name: &str) -> usize {
    match name {
        "stone" => 4,
        "wood" => 8,
        _ => 1,
    }
}

/// A greyscale picture tiled across the surface: white is raised, black stays flat.
pub struct Picture {
    pub h: Vec<f64>,
    pub w: usize,
    pub hgt: usize,
    /// tile height / tile width
    pub aspect: f64,
}

impl Picture {
    /// The picture upright, transparent parts as black, in grey levels, shrunk to at most
    /// `max_px` on its longer side: as Pillow made it for the Python code (alpha composited on
    /// black, convert("L"), a bicubic thumbnail).
    pub fn load(bytes: &[u8], invert: bool, max_px: u32) -> Result<Picture, String> {
        let g = pictures::to_gray(&pictures::open_over(bytes, 0)?);
        let g = pictures::thumbnail_with(&g, max_px as usize, pictures::Filter::Bicubic);
        let h = g.px.iter().map(|&v| {
            let a = v as f64 / 255.0;
            if invert { 1.0 - a } else { a }
        }).collect();
        Ok(Picture { h, w: g.w, hgt: g.h, aspect: g.h as f64 / g.w as f64 })
    }

    pub fn at(&self, u: f64, v: f64) -> f64 {
        let (wf, hf) = (self.w as f64, self.hgt as f64);
        let x = fract(u) * wf - 0.5;
        let y = (1.0 - fract(v / self.aspect)) * hf - 0.5;
        let (x0f, y0f) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0f, y - y0f);
        let x0 = (x0f as i64).rem_euclid(self.w as i64) as usize;
        let y0 = (y0f as i64).rem_euclid(self.hgt as i64) as usize;
        let (x1, y1) = ((x0 + 1) % self.w, (y0 + 1) % self.hgt);
        let g = |x: usize, y: usize| self.h[y * self.w + x];
        let a = g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx;
        let b = g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx;
        a * (1.0 - fy) + b * fy
    }
}
