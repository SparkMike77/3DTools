//! Pictures, read and resampled the way Pillow does it, so results match what the Python code
//! made with Pillow: turned upright by their EXIF orientation, transparent areas laid on white
//! (Pillow's integer alpha compositing), grey levels by ITU-R 601-2 in Pillow's fixed point, and
//! resampling with Pillow's filters and 22-bit fixed-point coefficients (and its `reduce` box
//! averaging before a `thumbnail`). Decoding is the `image` crate's: lossless formats give the
//! same pixels as Pillow; JPEG decoders differ from libjpeg by a level here and there.

pub mod solids;

use image::ImageDecoder;

/// 8-bit pixels, channels interleaved (1 grey, 3 RGB).
#[derive(Clone, Debug, PartialEq)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub ch: usize,
    pub px: Vec<u8>,
}

impl Img {
    pub fn at(&self, x: usize, y: usize, c: usize) -> u8 {
        self.px[(y * self.w + x) * self.ch + c]
    }
}

/// Decoded and turned upright, in the mode Pillow would open it as: (pixels, channels) where
/// channels is 1 (L), 2 (LA), 3 (RGB) or 4 (RGBA). 16-bit grey is clipped to 255 (Pillow's
/// I;16 to 8-bit conversion); 16-bit colour keeps its high byte (Pillow's PNG unpacking).
fn decode(bytes: &[u8]) -> Result<Img, String> {
    let bad = |e: image::ImageError| format!("cannot read the picture: {e}");
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("cannot read the picture: {e}"))?
        .into_decoder()
        .map_err(bad)?;
    let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(bad)?;
    img.apply_orientation(orientation);
    let (w, h) = (img.width() as usize, img.height() as usize);
    use image::DynamicImage as D;
    let (ch, px): (usize, Vec<u8>) = match img {
        D::ImageLuma8(b) => (1, b.into_raw()),
        D::ImageLumaA8(b) => (2, b.into_raw()),
        D::ImageRgb8(b) => (3, b.into_raw()),
        D::ImageRgba8(b) => (4, b.into_raw()),
        D::ImageLuma16(b) => (1, b.into_raw().into_iter().map(|v| v.min(255) as u8).collect()),
        D::ImageLumaA16(b) => (2, b.into_raw().into_iter().map(|v| (v >> 8) as u8).collect()),
        D::ImageRgb16(b) => (3, b.into_raw().into_iter().map(|v| (v >> 8) as u8).collect()),
        D::ImageRgba16(b) => (4, b.into_raw().into_iter().map(|v| (v >> 8) as u8).collect()),
        other => (4, other.to_rgba8().into_raw()),
    };
    Ok(Img { w, h, ch, px })
}

/// The picture's size once upright, without decoding all of it where the format allows.
pub fn size(bytes: &[u8]) -> Result<(usize, usize), String> {
    let bad = |e: image::ImageError| format!("cannot read the picture: {e}");
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("cannot read the picture: {e}"))?
        .into_decoder()
        .map_err(bad)?;
    let (w, h) = dec.dimensions();
    use image::metadata::Orientation as O;
    let turned = matches!(dec.orientation().unwrap_or(O::NoTransforms), O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH);
    Ok(if turned { (h as usize, w as usize) } else { (w as usize, h as usize) })
}

/// Pillow's `(a / 255)` for alpha compositing: ((a >> 8) + a) >> 8.
fn shift_div255(a: u32) -> u32 {
    ((a >> 8) + a) >> 8
}

/// The picture upright, transparent areas on white, as RGB (the Python code's `_open`).
pub fn open_rgb(bytes: &[u8]) -> Result<Img, String> {
    open_over(bytes, 255)
}

/// The picture upright, transparent areas laid on an opaque grey level `bg` (Pillow's
/// alpha_composite), as RGB.
pub fn open_over(bytes: &[u8], bg: u8) -> Result<Img, String> {
    let im = decode(bytes)?;
    let n = im.w * im.h;
    let mut px = Vec::with_capacity(3 * n);
    for i in 0..n {
        let p = &im.px[i * im.ch..(i + 1) * im.ch];
        let (rgb, a) = match im.ch {
            1 => ([p[0]; 3], None),
            2 => ([p[0]; 3], Some(p[1])),
            3 => ([p[0], p[1], p[2]], None),
            _ => ([p[0], p[1], p[2]], Some(p[3])),
        };
        match a {
            None => px.extend(rgb),
            Some(0) => px.extend([bg; 3]),
            Some(a) => {
                // Pillow's alpha_composite over opaque white, with its 7 extra bits of precision
                let a = a as u32;
                let outa255 = a * 255 + 255 * (255 - a);
                let coef1 = a * 255 * 255 * 128 / outa255;
                let coef2 = 255 * 128 - coef1;
                for c in rgb {
                    let t = c as u32 * coef1 + bg as u32 * coef2;
                    px.push((shift_div255(t + (0x80 << 7)) >> 7) as u8);
                }
            }
        }
    }
    Ok(Img { w: im.w, h: im.h, ch: 3, px })
}

/// The picture as RGB with any alpha dropped (Pillow's convert("RGB")).
pub fn open_rgb_plain(bytes: &[u8]) -> Result<Img, String> {
    let im = decode(bytes)?;
    let px = im.px.chunks_exact(im.ch).flat_map(|p| match im.ch {
        1 | 2 => [p[0]; 3],
        _ => [p[0], p[1], p[2]],
    }).collect();
    Ok(Img { w: im.w, h: im.h, ch: 3, px })
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

/// Grey levels (Pillow's convert("L")): alpha, if any, is ignored.
pub fn to_gray(im: &Img) -> Img {
    let px = im.px.chunks_exact(im.ch).map(|p| match im.ch {
        1 | 2 => p[0],
        _ => luma(p[0], p[1], p[2]),
    }).collect();
    Img { w: im.w, h: im.h, ch: 1, px }
}

/// The picture upright in grey levels, alpha ignored (Pillow: exif_transpose, then convert("L")).
pub fn open_gray(bytes: &[u8]) -> Result<Img, String> {
    Ok(to_gray(&decode(bytes)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Bicubic,
    Lanczos,
}

impl Filter {
    fn support(self) -> f64 {
        match self {
            Filter::Bicubic => 2.0,
            Filter::Lanczos => 3.0,
        }
    }
    fn weight(self, x: f64) -> f64 {
        match self {
            Filter::Bicubic => {
                let a = -0.5;
                let x = x.abs();
                if x < 1.0 {
                    ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0
                } else if x < 2.0 {
                    (((x - 5.0) * x + 8.0) * x - 4.0) * a
                } else {
                    0.0
                }
            }
            Filter::Lanczos => {
                let sinc = |x: f64| if x == 0.0 { 1.0 } else { let x = x * std::f64::consts::PI; x.sin() / x };
                if (-3.0..3.0).contains(&x) { sinc(x) * sinc(x / 3.0) } else { 0.0 }
            }
        }
    }
}

const PRECISION_BITS: u32 = 32 - 8 - 2;

/// Pillow's precompute_coeffs + normalize_coeffs_8bpc: for each output pixel, the first input
/// pixel used, how many, and their fixed-point weights.
fn coeffs(in_size: usize, in0: f64, in1: f64, out_size: usize, f: Filter) -> (usize, Vec<(usize, usize)>, Vec<i32>) {
    let scale = (in1 - in0) / out_size as f64;
    let filterscale = scale.max(1.0);
    let support = f.support() * filterscale;
    let ksize = support.ceil() as usize * 2 + 1;
    let mut bounds = Vec::with_capacity(out_size);
    let mut kk = vec![0i32; out_size * ksize];
    let mut k = vec![0.0f64; ksize];
    for xx in 0..out_size {
        let center = in0 + (xx as f64 + 0.5) * scale;
        let ss = 1.0 / filterscale;
        let xmin = ((center - support + 0.5) as i64).max(0) as usize;
        let xmax = ((center + support + 0.5) as i64).min(in_size as i64) as usize;
        let n = xmax.saturating_sub(xmin);
        let mut ww = 0.0;
        for x in 0..n {
            let w = f.weight(((x + xmin) as f64 - center + 0.5) * ss);
            k[x] = w;
            ww += w;
        }
        for (x, out) in kk[xx * ksize..xx * ksize + n].iter_mut().enumerate() {
            let w = if ww != 0.0 { k[x] / ww } else { k[x] };
            let s = w * (1u32 << PRECISION_BITS) as f64;
            *out = if w < 0.0 { (-0.5 + s) as i32 } else { (0.5 + s) as i32 };
        }
        bounds.push((xmin, n));
    }
    (ksize, bounds, kk)
}

fn clip8(v: i32) -> u8 {
    (v >> PRECISION_BITS).clamp(0, 255) as u8
}

/// Pillow's resize of `im` to w x h from the source box (x0, y0, x1, y1), which Pillow passes as
/// single-precision floats.
pub fn resample(im: &Img, w: usize, h: usize, f: Filter, bx: [f64; 4]) -> Img {
    let bx = bx.map(|v| v as f32 as f64);
    let need_h = w != im.w || bx[0] != 0.0 || bx[2] != w as f64;
    let need_v = h != im.h || bx[1] != 0.0 || bx[3] != h as f64;
    let (kh, bounds_h, kk_h) = coeffs(im.w, bx[0], bx[2], w, f);
    let (kv, mut bounds_v, kk_v) = coeffs(im.h, bx[1], bx[3], h, f);
    // Pillow (10.4 on) runs the vertical pass first when the height shrinks by more than twice
    // as many pixels as the width does; otherwise the horizontal pass, over only the rows the
    // vertical pass will use
    let (dh, dw) = (im.h as i64 - h as i64, im.w as i64 - w as i64);
    let horizontal_first = !(dh > 0 && dh > dw * 2);
    if horizontal_first {
        let mut cur = im.clone();
        if need_h {
            let first = bounds_v[0].0;
            let last = bounds_v[h - 1].0 + bounds_v[h - 1].1;
            for b in &mut bounds_v {
                b.0 -= first;
            }
            cur = pass_h(im, first, last - first, w, kh, &bounds_h, &kk_h);
        }
        if need_v {
            cur = pass_v(&cur, h, kv, &bounds_v, &kk_v);
        }
        cur
    } else {
        let mut cur = im.clone();
        if need_v {
            cur = pass_v(&cur, h, kv, &bounds_v, &kk_v);
        }
        if need_h {
            cur = pass_h(&cur, 0, cur.h, w, kh, &bounds_h, &kk_h);
        }
        cur
    }
}

fn pass_h(im: &Img, first: usize, rows: usize, w: usize, kh: usize, bounds_h: &[(usize, usize)], kk_h: &[i32]) -> Img {
    let ch = im.ch;
    let mut out = vec![0u8; w * rows * ch];
    for y in 0..rows {
        let src = &im.px[(y + first) * im.w * ch..(y + first + 1) * im.w * ch];
        for (xx, &(xmin, n)) in bounds_h.iter().enumerate() {
            let k = &kk_h[xx * kh..xx * kh + n];
            for c in 0..ch {
                let mut ss: i32 = 1 << (PRECISION_BITS - 1);
                for (x, &kx) in k.iter().enumerate() {
                    ss = ss.wrapping_add(src[(x + xmin) * ch + c] as i32 * kx);
                }
                out[(y * w + xx) * ch + c] = clip8(ss);
            }
        }
    }
    Img { w, h: rows, ch, px: out }
}

fn pass_v(cur: &Img, h: usize, kv: usize, bounds_v: &[(usize, usize)], kk_v: &[i32]) -> Img {
    let ch = cur.ch;
    let mut out = vec![0u8; cur.w * h * ch];
    for (yy, &(ymin, n)) in bounds_v.iter().enumerate() {
        let k = &kk_v[yy * kv..yy * kv + n];
        for x in 0..cur.w {
            for c in 0..ch {
                let mut ss: i32 = 1 << (PRECISION_BITS - 1);
                for (y, &ky) in k.iter().enumerate() {
                    ss = ss.wrapping_add(cur.px[((y + ymin) * cur.w + x) * ch + c] as i32 * ky);
                }
                out[(yy * cur.w + x) * ch + c] = clip8(ss);
            }
        }
    }
    Img { w: cur.w, h, ch, px: out }
}

/// Pillow's resize to w x h over the whole picture (a copy when the size is the same).
pub fn resize(im: &Img, w: usize, h: usize, f: Filter) -> Img {
    if (w, h) == (im.w, im.h) {
        return im.clone();
    }
    resample(im, w, h, f, [0.0, 0.0, im.w as f64, im.h as f64])
}

/// Pillow's division_UINT32(n, 8): 2^32 / (256 n), worked out in single precision.
fn multiplier(n: u32) -> u32 {
    (4294967296.0f32 / ((256 * n) as f32)) as u32
}

/// Pillow's reduce: each fx x fy block averaged (partial blocks at the right and bottom too).
pub fn reduce(im: &Img, fx: usize, fy: usize) -> Img {
    let (w, h) = (im.w.div_ceil(fx), im.h.div_ceil(fy));
    let ch = im.ch;
    let mut px = vec![0u8; w * h * ch];
    for y in 0..h {
        let (y0, y1) = (y * fy, ((y + 1) * fy).min(im.h));
        for x in 0..w {
            let (x0, x1) = (x * fx, ((x + 1) * fx).min(im.w));
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let (m, amend) = (multiplier(n), n / 2);
            for c in 0..ch {
                let mut ss = amend;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        ss += im.px[(yy * im.w + xx) * ch + c] as u32;
                    }
                }
                px[(y * w + x) * ch + c] = (ss.wrapping_mul(m) >> 24) as u8;
            }
        }
    }
    Img { w, h, ch, px }
}

/// Pillow's thumbnail((max, max), LANCZOS).
pub fn thumbnail(im: &Img, max: usize) -> Img {
    thumbnail_with(im, max, Filter::Lanczos)
}

/// Pillow's thumbnail((max, max), filter): the largest size within max x max keeping the aspect
/// (rounded as Pillow rounds it), reduced by whole factors first while the picture is more than
/// twice as big (reducing_gap 2), then resampled. Unchanged when already small enough.
pub fn thumbnail_with(im: &Img, max: usize, filter: Filter) -> Img {
    let (mut x, mut y) = (max, max);
    if x >= im.w && y >= im.h {
        return im.clone();
    }
    let aspect = im.w as f64 / im.h as f64;
    let pick = |n: f64, key: &dyn Fn(f64) -> f64| {
        let (lo, hi) = (n.floor(), n.ceil());
        (if key(hi) < key(lo) { hi } else { lo }).max(1.0) as usize
    };
    if x as f64 / y as f64 >= aspect {
        let yf = y as f64;
        x = pick(yf * aspect, &|n| (aspect - n / yf).abs());
    } else {
        let xf = x as f64;
        y = pick(xf / aspect, &|n| if n == 0.0 { 0.0 } else { (aspect - xf / n).abs() });
    }
    if (x, y) == (im.w, im.h) {
        return im.clone();
    }
    let fx = ((im.w as f64 / x as f64 / 2.0) as usize).max(1);
    let fy = ((im.h as f64 / y as f64 / 2.0) as usize).max(1);
    if fx > 1 || fy > 1 {
        let r = reduce(im, fx, fy);
        return resample(&r, x, y, filter, [0.0, 0.0, im.w as f64 / fx as f64, im.h as f64 / fy as f64]);
    }
    resample(im, x, y, filter, [0.0, 0.0, im.w as f64, im.h as f64])
}

/// The picture as a JPEG data URL, longest side at most `max_px`, for showing on a plate.
pub fn data_url(bytes: &[u8], max_px: usize, quality: u8) -> Result<String, String> {
    let im = thumbnail(&open_rgb(bytes)?, max_px);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(&im.px, im.w as u32, im.h as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("could not encode the preview: {e}"))?;
    Ok(format!("data:image/jpeg;base64,{}", base64(&out)))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn reduce_averages_with_rounding() {
        let im = Img { w: 3, h: 1, ch: 1, px: vec![0, 255, 100] };
        let r = reduce(&im, 2, 1);
        assert_eq!(r.px, vec![128, 100]);
    }

    #[test]
    fn a_flat_picture_stays_flat_when_resampled() {
        let im = Img { w: 50, h: 30, ch: 1, px: vec![77; 1500] };
        assert!(thumbnail(&im, 20).px.iter().all(|&v| v == 77));
        assert!(resize(&im, 7, 90, Filter::Bicubic).px.iter().all(|&v| v == 77));
    }
}
