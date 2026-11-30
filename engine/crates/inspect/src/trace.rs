//! Tracing parts from pictures: a flatbed scan (scaled by the DPI it was saved with) or a photo
//! (scaled by two points a known distance apart, or squared up from the four corners of a sheet of
//! known size). The picture is smoothed, split into part and background at a threshold (Otsu's,
//! unless given), and the boundary traced with sub-pixel precision (marching squares on the
//! smoothed grey levels), then read as lines, arcs and circles.

use fixedhash::HashMap;

use crate::curve2d::{fit_chain, nest, Element, P2};

pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Gray {
    fn at(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.w + x]
    }
    fn sample(&self, x: f64, y: f64) -> f32 {
        if x < 0.0 || y < 0.0 || x > (self.w - 1) as f64 || y > (self.h - 1) as f64 {
            return f32::NAN;
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let top = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let bot = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        top * (1.0 - fy) + bot * fy
    }
}

pub struct Picture {
    pub gray: Gray,
    /// The file's own size (the grey copy may be smaller).
    pub file_w: usize,
    pub file_h: usize,
    /// Dots per inch the file says it was scanned at (of its own pixels), if it says and it is
    /// plausible: phones and screenshots write a meaningless 72 or 96.
    pub dpi: Option<f64>,
}

/// Decode a PNG or JPEG upright (alpha laid over white), at most `max_px` on its longer side.
pub fn load(bytes: &[u8], max_px: usize) -> Result<Picture, String> {
    use image::ImageDecoder;
    let bad = |e: image::ImageError| format!("cannot read the picture: {e}");
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("cannot read the picture: {e}"))?
        .into_decoder()
        .map_err(bad)?;
    // a camera's "this way up" tag turns the picture upright
    let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(bad)?;
    img.apply_orientation(orientation);
    let mut rgba = img.to_rgba8();
    let mut scale = 1.0;
    let (w0, h0) = rgba.dimensions();
    let long = w0.max(h0) as usize;
    if long > max_px {
        scale = max_px as f64 / long as f64;
        let (w, h) = (((w0 as f64) * scale).round() as u32, ((h0 as f64) * scale).round() as u32);
        rgba = image::imageops::resize(&rgba, w.max(1), h.max(1), image::imageops::FilterType::Triangle);
    }
    let (w, h) = rgba.dimensions();
    let px = rgba
        .pixels()
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            let l = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
            l * a + (1.0 - a)
        })
        .collect();
    let _ = scale;
    let dpi = file_dpi(bytes).filter(|d| *d >= 150.0);
    Ok(Picture { gray: Gray { w: w as usize, h: h as usize, px }, file_w: w0 as usize, file_h: h0 as usize, dpi })
}

/// The resolution a PNG (pHYs) or JPEG (JFIF or EXIF) file records.
pub fn file_dpi(b: &[u8]) -> Option<f64> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut i = 8;
        while i + 8 <= b.len() {
            let len = u32::from_be_bytes(b[i..i + 4].try_into().ok()?) as usize;
            let kind = &b[i + 4..i + 8];
            if kind == b"pHYs" && i + 8 + 9 <= b.len() {
                let d = &b[i + 8..];
                let x = u32::from_be_bytes(d[0..4].try_into().ok()?) as f64;
                return (d[8] == 1 && x > 0.0).then_some(x * 0.0254);
            }
            if kind == b"IDAT" {
                return None;
            }
            i += 12 + len;
        }
        return None;
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        let mut found = None;
        while i + 4 <= b.len() && b[i] == 0xFF {
            let marker = b[i + 1];
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            let seg = b.get(i + 4..i + 2 + len)?;
            if marker == 0xE0 && seg.starts_with(b"JFIF\0") && seg.len() >= 12 {
                let units = seg[7];
                let x = u16::from_be_bytes([seg[8], seg[9]]) as f64;
                match units {
                    1 => found = found.or(Some(x)),
                    2 => found = found.or(Some(x * 2.54)),
                    _ => {}
                }
            }
            if marker == 0xE1 && seg.starts_with(b"Exif\0\0")
                && let Some(d) = exif_dpi(&seg[6..])
            {
                found = Some(d);
            }
            if marker == 0xDA {
                break;
            }
            i += 2 + len;
        }
        return found;
    }
    None
}

fn exif_dpi(t: &[u8]) -> Option<f64> {
    let le = match t.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| t.get(o..o + 2).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) });
    let u32_at = |o: usize| {
        t.get(o..o + 4).map(|s| {
            let a = [s[0], s[1], s[2], s[3]];
            if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) }
        })
    };
    let ifd = u32_at(4)? as usize;
    let n = u16_at(ifd)? as usize;
    let (mut res, mut unit) = (None, 2u16);
    for k in 0..n {
        let e = ifd + 2 + 12 * k;
        let tag = u16_at(e)?;
        if tag == 0x011A {
            let off = u32_at(e + 8)? as usize;
            let (num, den) = (u32_at(off)? as f64, u32_at(off + 4)? as f64);
            if den > 0.0 {
                res = Some(num / den);
            }
        } else if tag == 0x0128 {
            unit = u16_at(e + 8)?;
        }
    }
    res.map(|r| if unit == 3 { r * 2.54 } else { r })
}

/// A plane projective map (3x3, row major), from the unit square's corners to four points.
pub fn square_to(q: [[f64; 2]; 4]) -> [f64; 9] {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = q.map(|p| (p[0], p[1]));
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let den = dx1 * dy2 - dx2 * dy1;
    let g = (dx3 * dy2 - dx2 * dy3) / den;
    let h = (dx1 * dy3 - dx3 * dy1) / den;
    [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h, 1.0]
}

fn apply(m: &[f64; 9], x: f64, y: f64) -> (f64, f64) {
    let w = m[6] * x + m[7] * y + m[8];
    ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w)
}

/// How the picture maps to millimetres.
pub enum Scale {
    /// Millimetres per pixel.
    PerPixel(f64),
    /// Corners of a sheet (picture pixels, going round: top left, top right, bottom right, bottom
    /// left) and its size in mm.
    Sheet { corners: [[f64; 2]; 4], width: f64, height: f64 },
}

/// The picture squared up to a sheet: its corners fill the result, at `px_per_mm`.
pub fn rectify(g: &Gray, corners: [[f64; 2]; 4], width: f64, height: f64, px_per_mm: f64) -> Gray {
    let m = square_to(corners);
    let (w, h) = (((width * px_per_mm).round() as usize).max(2), ((height * px_per_mm).round() as usize).max(2));
    let mut px = vec![1.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = apply(&m, (x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let v = g.sample(sx - 0.5, sy - 0.5);
            px[y * w + x] = if v.is_nan() { 1.0 } else { v };
        }
    }
    Gray { w, h, px }
}

/// A sensible resolution for squaring up: about the picture's own along the sheet's edges.
pub fn sheet_resolution(corners: [[f64; 2]; 4], width: f64, height: f64) -> f64 {
    let d = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let across = (d(corners[0], corners[1]) + d(corners[3], corners[2])) / 2.0 / width;
    let down = (d(corners[0], corners[3]) + d(corners[1], corners[2])) / 2.0 / height;
    across.max(down).clamp(1.0, 40.0)
}

pub fn blur(g: &Gray, sigma: f64) -> Gray {
    if sigma <= 0.0 {
        return Gray { w: g.w, h: g.h, px: g.px.clone() };
    }
    let r = (3.0 * sigma).ceil() as isize;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
    let ks: f32 = k.iter().sum();
    let k: Vec<f32> = k.iter().map(|x| x / ks).collect();
    let (w, h) = (g.w as isize, g.h as isize);
    let mut tmp = vec![0f32; g.px.len()];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let xx = (x + j as isize - r).clamp(0, w - 1);
                s += kv * g.px[(y * w + xx) as usize];
            }
            tmp[(y * w + x) as usize] = s;
        }
    }
    let mut out = vec![0f32; g.px.len()];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let yy = (y + j as isize - r).clamp(0, h - 1);
                s += kv * tmp[(yy * w + x) as usize];
            }
            out[(y * w + x) as usize] = s;
        }
    }
    Gray { w: g.w, h: g.h, px: out }
}

/// Otsu's threshold: the grey level that best splits the picture into two classes.
pub fn otsu(g: &Gray) -> f32 {
    let mut hist = [0u64; 256];
    for &v in &g.px {
        hist[(v.clamp(0.0, 1.0) * 255.0).round() as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut wb, mut sb, mut best, mut at) = (0f64, 0f64, -1f64, 127usize);
    for (t, &c) in hist.iter().enumerate() {
        wb += c as f64;
        if wb == 0.0 {
            continue;
        }
        let wf = total as f64 - wb;
        if wf == 0.0 {
            break;
        }
        sb += t as f64 * c as f64;
        let (mb, mf) = (sb / wb, (sum - sb) / wf);
        let between = wb * wf * (mb - mf).powi(2);
        if between > best {
            best = between;
            at = t;
        }
    }
    (at as f32 + 0.5) / 255.0
}

/// Whether the part is the dark side of the threshold: the background is what the picture's
/// border mostly shows.
pub fn part_is_dark(g: &Gray, threshold: f32) -> bool {
    let mut light = 0usize;
    let mut n = 0usize;
    for x in 0..g.w {
        for y in [0, g.h - 1] {
            n += 1;
            light += (g.at(x, y) > threshold) as usize;
        }
    }
    for y in 0..g.h {
        for x in [0, g.w - 1] {
            n += 1;
            light += (g.at(x, y) > threshold) as usize;
        }
    }
    light * 2 >= n
}

/// Closed outlines where `field` crosses zero (part positive), in pixel coordinates (x right,
/// y down, pixel centres at whole numbers), the part on the left going round.
pub fn contours(field: &Gray) -> Vec<Vec<P2>> {
    let (w, h) = (field.w + 2, field.h + 2);
    // pad with background so every outline closes
    let f = |x: usize, y: usize| -> f32 {
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 { -1.0 } else { field.at(x - 1, y - 1) }
    };
    // edge ids: horizontal (x,y)-(x+1,y) = y*w + x; vertical (x,y)-(x,y+1) = w*h + y*w + x
    let hid = |x: usize, y: usize| (y * w + x) as u64;
    let vid = |x: usize, y: usize| (w * h + y * w + x) as u64;
    let point = |id: u64| -> P2 {
        let id = id as usize;
        let (x0, y0, x1, y1) = if id < w * h {
            let (y, x) = (id / w, id % w);
            (x, y, x + 1, y)
        } else {
            let id = id - w * h;
            let (y, x) = (id / w, id % w);
            (x, y, x, y + 1)
        };
        let (a, b) = (f(x0, y0), f(x1, y1));
        let t = (a / (a - b)) as f64;
        [x0 as f64 + t * (x1 as f64 - x0 as f64) - 1.0, y0 as f64 + t * (y1 as f64 - y0 as f64) - 1.0]
    };
    let mut next: HashMap<u64, u64> = HashMap::default();
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let (a, b, c, d) = (f(x, y), f(x + 1, y), f(x + 1, y + 1), f(x, y + 1)); // tl tr br bl
            let case = (a > 0.0) as u8 | ((b > 0.0) as u8) << 1 | ((c > 0.0) as u8) << 2 | ((d > 0.0) as u8) << 3;
            let (top, right, bottom, left) = (hid(x, y), vid(x + 1, y), hid(x, y + 1), vid(x, y));
            // segments with the part on their left as seen on screen (y down); `nest` orients the
            // rings properly once they are flipped to y up
            let mut seg = |s: u64, e: u64| {
                next.insert(s, e);
            };
            match case {
                0 | 15 => {}
                1 => seg(left, top),
                2 => seg(top, right),
                3 => seg(left, right),
                4 => seg(right, bottom),
                6 => seg(top, bottom),
                7 => seg(left, bottom),
                8 => seg(bottom, left),
                9 => seg(bottom, top),
                11 => seg(bottom, right),
                12 => seg(right, left),
                13 => seg(right, top),
                14 => seg(top, left),
                5 | 10 => {
                    let centre = (a + b + c + d) / 4.0 > 0.0;
                    if case == 5 {
                        if centre { seg(left, bottom); seg(right, top); } else { seg(left, top); seg(right, bottom); }
                    } else if centre {
                        seg(top, left); seg(bottom, right);
                    } else {
                        seg(top, right); seg(bottom, left);
                    }
                }
                _ => unreachable!(),
            }
        }
    }
    let mut out = Vec::new();
    let mut keys: Vec<u64> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut used = fixedhash::HashSet::default();
    for s in keys {
        if used.contains(&s) {
            continue;
        }
        let mut ring = Vec::new();
        let mut k = s;
        loop {
            used.insert(k);
            ring.push(point(k));
            match next.get(&k) {
                Some(&n) if n != s && !used.contains(&n) => k = n,
                _ => break,
            }
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

pub struct TraceOptions {
    pub scale: Scale,
    /// None: Otsu's.
    pub threshold: Option<f32>,
    /// None: decided from the picture's border.
    pub dark_part: Option<bool>,
    /// Smoothing, in pixels.
    pub blur: f64,
    /// Outlines smaller across than this (mm) are dust and are dropped.
    pub min_size: f64,
    /// Tolerance for reading outlines as lines and arcs (mm).
    pub tol: f64,
}

pub struct Outline {
    /// mm, y up, outer outlines anticlockwise and holes clockwise.
    pub raw: Vec<P2>,
    pub elements: Vec<Element>,
    pub polyline: Vec<P2>,
    pub parent: Option<usize>,
    pub area: f64,
}

pub struct Trace {
    pub outlines: Vec<Outline>,
    pub threshold: f32,
    pub dark_part: bool,
    /// Size of the (squared-up) picture in mm, and its pixels when it was squared up.
    pub width: f64,
    pub height: f64,
    pub squared: Option<Gray>,
}

pub fn trace(pic: &Picture, opt: &TraceOptions) -> Trace {
    let (src, mm_per_px, squared) = match opt.scale {
        Scale::PerPixel(s) => (None, s, false),
        Scale::Sheet { corners, width, height } => {
            let r = sheet_resolution(corners, width, height);
            (Some(rectify(&pic.gray, corners, width, height, r)), 1.0 / r, true)
        }
    };
    let g = src.as_ref().unwrap_or(&pic.gray);
    let smooth = blur(g, opt.blur);
    let threshold = opt.threshold.unwrap_or_else(|| otsu(&smooth));
    let dark = opt.dark_part.unwrap_or_else(|| part_is_dark(&smooth, threshold));
    let field = Gray {
        w: smooth.w,
        h: smooth.h,
        px: smooth.px.iter().map(|v| if dark { threshold - v } else { v - threshold }).map(|v| if v == 0.0 { 1e-7 } else { v }).collect(),
    };
    let height = g.h as f64 * mm_per_px;
    let mut rings: Vec<Vec<P2>> = contours(&field)
        .into_iter()
        .map(|r| r.into_iter().map(|p| [(p[0] + 0.5) * mm_per_px, height - (p[1] + 0.5) * mm_per_px]).collect::<Vec<P2>>())
        .filter(|r: &Vec<P2>| {
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in r {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (hi[0] - lo[0]).max(hi[1] - lo[1]) >= opt.min_size
        })
        .collect();
    let parents = nest(&mut rings);
    let outlines = rings
        .into_iter()
        .zip(parents)
        .map(|(raw, parent)| {
            let f = fit_chain(&raw, true, opt.tol);
            let area = crate::curve2d::area(&raw);
            Outline { raw, elements: f.elements, polyline: f.polyline, parent, area }
        })
        .collect();
    Trace {
        outlines,
        threshold,
        dark_part: dark,
        width: g.w as f64 * mm_per_px,
        height,
        squared: if squared { src } else { None },
    }
}

/// PNG bytes of a grey picture (for showing a squared-up photo behind its outline).
pub fn png(g: &Gray) -> Vec<u8> {
    let buf: Vec<u8> = g.px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    use image::ImageEncoder;
    let _ = enc.write_image(&buf, g.w as u32, g.h as u32, image::ExtendedColorType::L8);
    out
}

/// Outlines where the picture crosses `threshold`, around its dark (or light) parts: rings in
/// pixels (y up, outer anticlockwise, holes clockwise) with the index of the outline each hole is
/// in, and the traced picture's width and height in pixels.
pub fn picture_contours(data: &[u8], max_px: usize, blur_px: f64, threshold: f32, dark: bool) -> Result<(Vec<(Vec<P2>, Option<usize>)>, usize, usize), String> {
    let pic = load(data, max_px)?;
    let g = blur(&pic.gray, blur_px);
    let field = Gray {
        w: g.w,
        h: g.h,
        px: g.px.iter().map(|v| if dark { threshold - v } else { v - threshold }).map(|v| if v == 0.0 { 1e-7 } else { v }).collect(),
    };
    let hh = g.h as f64;
    let mut rings: Vec<Vec<P2>> = contours(&field).into_iter().map(|r| r.into_iter().map(|p| [p[0] + 0.5, hh - (p[1] + 0.5)]).collect()).collect();
    let parents = crate::curve2d::nest(&mut rings);
    Ok((rings.into_iter().zip(parents).collect(), g.w, g.h))
}
