//! Solids and grids from pictures: a relief or lithophane plate, the plain plate a picture is
//! shown on, and a height grid for terrain.

use forms::profile::solid;
use forms::{Shape, Solid, P3};

use crate::{open_gray, open_rgb, resize, thumbnail, to_gray, Filter, Img};

/// Brightness as Pillow gave it to the Python code: upright, transparent areas white, grey
/// levels, longest side at most `max_px` (a Lanczos thumbnail).
pub fn gray(bytes: &[u8], max_px: usize) -> Result<Img, String> {
    let g = to_gray(&open_rgb(bytes)?);
    Ok(if g.w.max(g.h) > max_px { thumbnail(&g, max_px) } else { g })
}

/// A flat plate the shape of the picture, `width` mm across and `depth` mm thick (the picture
/// itself is only shown on it, by the editor).
pub fn plate(bytes: &[u8], width: f64, depth: f64, name: &str) -> Result<Solid, String> {
    if !(width > 0.0 && depth > 0.0) {
        return Err("the width and thickness must be more than 0".into());
    }
    let (w, h) = crate::size(bytes)?;
    let (hw, hh) = (width / 2.0, width * h as f64 / w as f64 / 2.0);
    solid(&[Shape::new(vec![[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]], vec![])], depth, name)
}

/// A plate `width` mm across whose top follows the picture: bright = high for a height map; dark
/// = thick for a lithophane (which shows the photo when lit from behind). Thickness runs from
/// `base` to `base + height`; `resolution` is mm per sample.
#[allow(clippy::too_many_arguments)]
pub fn relief(bytes: &[u8], width: f64, base: f64, height: f64, lithophane: bool, resolution: f64, max_px: usize, name: &str) -> Result<Solid, String> {
    let px = ((width / resolution).round_ties_even() as i64).min(max_px as i64).max(2) as usize;
    let g = gray(bytes, px)?;
    let (nx, ny) = (g.w, g.h);
    if nx < 2 || ny < 2 {
        return Err("the picture is too small".into());
    }
    let step = width / (nx - 1) as f64;
    let mut v: Vec<P3> = Vec::with_capacity(nx * ny + 2 * (nx + ny));
    for j in 0..ny {
        for i in 0..nx {
            let gv = g.px[(ny - 1 - j) * nx + i] as f64 / 255.0;   // row 0 = bottom edge (y = 0)
            let value = if lithophane { 1.0 - gv } else { gv };
            v.push([i as f64 * step, j as f64 * step, base + height * value]);
        }
    }
    let id = |i: usize, j: usize| (j * nx + i) as u32;
    let mut f: Vec<[u32; 3]> = Vec::with_capacity(2 * nx * ny + 6 * (nx + ny));
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            f.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);   // anticlockwise from above
        }
    }
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            f.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    // the boundary, anticlockwise
    let mut ring: Vec<u32> = (0..nx).map(|i| id(i, 0)).collect();
    ring.extend((1..ny).map(|j| id(nx - 1, j)));
    ring.extend((0..nx - 1).rev().map(|i| id(i, ny - 1)));
    ring.extend((1..ny - 1).rev().map(|j| id(0, j)));
    let n_top = v.len() as u32;
    let centre = [(nx - 1) as f64 * step / 2.0, (ny - 1) as f64 * step / 2.0];
    let bottom: Vec<P3> = ring.iter().map(|&k| {
        let p = v[k as usize];
        [p[0], p[1], 0.0]
    }).collect();
    v.extend(bottom);
    v.push([centre[0], centre[1], 0.0]);
    let m = ring.len() as u32;
    let ci = n_top + m;
    f.extend((0..m).map(|k| [n_top + k, n_top + (k + 1) % m, ring[((k + 1) % m) as usize]]));
    f.extend((0..m).map(|k| [n_top + k, ring[((k + 1) % m) as usize], ring[k as usize]]));
    f.extend((0..m).map(|k| [ci, n_top + (k + 1) % m, n_top + k]));
    for p in &mut v {
        p[0] -= centre[0];
        p[1] -= centre[1];
    }
    Ok(Solid::new(v, f, name))
}

/// A greyscale picture resampled to nx x ny (bicubic), 0 (black) to 1 (white), row 0 the bottom.
pub fn height_grid(bytes: &[u8], nx: usize, ny: usize) -> Result<Vec<f64>, String> {
    let g = resize(&open_gray(bytes)?, nx, ny, Filter::Bicubic);
    let mut out = Vec::with_capacity(nx * ny);
    for j in (0..ny).rev() {
        out.extend(g.px[j * nx..(j + 1) * nx].iter().map(|&v| v as f64 / 255.0));
    }
    Ok(out)
}
