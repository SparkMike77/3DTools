//! Terrain models and map jigsaw puzzles, cut to their outline (square, circle, hexagon, or each
//! puzzle piece) by `forms::heightfield`.
//!
//! Elevation comes from the public Terrain Tiles on AWS (Mapzen's "Terrarium" PNG encoding:
//! metres = R * 256 + G + B / 256 - 32768), fetched by tile and cached under ~/.3dtools/tiles
//! (or $THREEDTOOLS_TILE_CACHE), or from a greyscale height-map picture instead.

use fixedhash::HashMap;
use std::f64::consts::PI;

use serde_json::json;

use crate::geom::{circle, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::heightfield::{heightfield_solid, Heights};
use forms::profile::{offset, TOL};
use forms::{linspace, Ring, Shape, Solid, P2};

fn source_params() -> Vec<Param> {
    let map = json!({"source": ["map"]});
    let pic = json!({"source": ["picture"]});
    vec![
        Param::choice("source", "Heights from", "map", &[("map", "A place on Earth"), ("picture", "A height-map picture")]),
        Param::new("place", "Centre (latitude, longitude)", "text", json!("46.8523, -121.7603")).show(map.clone())
            .help("Copy it from a map: right-click a spot in most map apps. Downloads public elevation tiles (Terrain Tiles on AWS)."),
        Param::num("area", "Area across", 12.0, 0.2, 500.0, 0.5).unit("km").show(map.clone()),
        Param::new("image", "Height map", "image", json!(null)).show(pic.clone()).help("Greyscale: white is high"),
        Param::num("relief", "Picture relief", 15.0, 0.5, 200.0, 0.5).unit("mm").show(pic).help("Height from black to white"),
        Param::num("exaggeration", "Height exaggeration", 1.5, 0.1, 20.0, 0.1).show(map.clone())
            .help("1 is true to scale; hills look flat at small scales, so 1.5 to 3 is usual"),
        Param::flag("sea", "Flat sea", true).show(map).help("Everything below sea level is flat"),
    ]
}

pub fn makers() -> Vec<Maker> {
    let mut terrain_params = source_params();
    terrain_params.extend([
        Param::choice("shape", "Shape", "square", &[("square", "Square"), ("rect", "Rectangle"), ("circle", "Circle"), ("hexagon", "Hexagon")]),
        Param::num("width", "Model size", 150.0, 20.0, 600.0, 5.0).unit("mm"),
        Param::num("depth", "Model depth", 100.0, 20.0, 600.0, 5.0).unit("mm").show(json!({"shape": ["rect"]})),
        Param::num("base", "Base thickness", 3.0, 0.6, 50.0, 0.2).unit("mm"),
        Param::num("detail", "Detail", 0.6, 0.2, 5.0, 0.1).unit("mm").help("Distance between height samples"),
    ]);
    let mut puzzle_params = source_params();
    puzzle_params.extend([
        Param::int("cols", "Pieces across", 4, 2, 12),
        Param::int("rows", "Pieces down", 3, 2, 12),
        Param::num("width", "Puzzle width", 180.0, 40.0, 600.0, 5.0).unit("mm"),
        Param::num("depth", "Puzzle depth", 135.0, 40.0, 600.0, 5.0).unit("mm"),
        Param::num("base", "Base thickness", 3.0, 1.0, 20.0, 0.2).unit("mm"),
        Param::num("clearance", "Fit clearance", 0.2, 0.0, 1.0, 0.05).unit("mm").help("Gap between pieces: more is looser"),
        Param::int("seed", "Variation", 1, 1, 9999).help("A different number gives differently shaped pieces"),
        Param::num("detail", "Detail", 0.7, 0.2, 5.0, 0.1).unit("mm").help("Distance between height samples"),
    ]);
    vec![
        Maker::new("terrain", "Terrain model", "Maps",
            "A model of real terrain from a place on Earth (or of any height-map picture), cut to a square, circle or hexagon, on a flat base.",
            terrain_params, false, &["Terrain"], terrain),
        Maker::new("puzzle", "Map puzzle", "Maps",
            "A jigsaw puzzle of real terrain (or of a height-map picture): every piece interlocks with its neighbours, laid out with a small gap so they print apart.",
            puzzle_params, false, &["Piece"], puzzle),
    ]
}

const TILE_URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";
const MAX_TILES: i64 = 64;
const EARTH_R: f64 = 6371008.8;

/// "51.0447, -114.0719" (as copied from a map) -> (lat, lon).
pub fn parse_place(text: &str) -> Result<(f64, f64), String> {
    let t = text.replace(';', ",").replace(' ', ",");
    let parts: Vec<&str> = t.split(',').filter(|p| !p.trim().is_empty()).collect();
    let bad = || "enter the place as latitude, longitude (e.g. 46.8523, -121.7603)".to_string();
    if parts.len() < 2 {
        return Err(bad());
    }
    let num = |s: &str| s.trim().parse::<f64>().map_err(|_| bad());
    let (lat, lon) = (num(parts[0])?, num(parts[1])?);
    if !((-85.0..=85.0).contains(&lat) && (-180.0..=180.0).contains(&lon)) {
        return Err("latitude must be within ±85 and longitude within ±180".into());
    }
    Ok((lat, lon))
}

fn cache_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("THREEDTOOLS_TILE_CACHE") {
        return d.into();
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    std::path::Path::new(&home).join(".3dtools").join("tiles").join("terrarium")
}

/// One tile's elevations (256 x 256, metres, row 0 the north edge), from the cache or
/// downloaded into it.
fn tile(z: i64, x: i64, y: i64) -> Result<Vec<f64>, String> {
    let path = cache_dir().join(z.to_string()).join(x.to_string()).join(format!("{y}.png"));
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(_) => {
            let fail = |e: String| format!("could not download elevation data ({e}); check the internet connection");
            let tls = ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build();
            let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(30))).tls_config(tls).build().into();
            let mut resp = agent.get(&format!("{TILE_URL}/{z}/{x}/{y}.png")).header("User-Agent", "3DTools").call().map_err(|e| fail(e.to_string()))?;
            let d = resp.body_mut().with_config().limit(20_000_000).read_to_vec().map_err(|e| fail(e.to_string()))?;
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, &d);
            d
        }
    };
    let im = pictures::open_rgb_plain(&data)?;
    if im.w != 256 || im.h != 256 {
        return Err("an elevation tile is not 256 x 256 pixels".into());
    }
    Ok(im.px.chunks_exact(3).map(|p| p[0] as f64 * 256.0 + p[1] as f64 + p[2] as f64 / 256.0 - 32768.0).collect())
}

/// Python's float floor division.
fn floordiv(a: f64, b: f64) -> f64 {
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && ((b < 0.0) != (m < 0.0)) {
        div -= 1.0;
    }
    if div != 0.0 {
        let f = div.floor();
        if div - f > 0.5 { f + 1.0 } else { f }
    } else {
        0.0f64.copysign(a / b)
    }
}

/// Metres above sea level on an nx x ny grid covering width_m x depth_m around (lat, lon); row
/// 0 is the south edge.
pub fn elevation_grid(lat: f64, lon: f64, width_m: f64, depth_m: f64, nx: usize, ny: usize) -> Result<Vec<f64>, String> {
    let want = (width_m / (nx - 1) as f64).max(depth_m / (ny - 1) as f64);   // metres per sample
    let mut z = (156543.034 * forms::radians(lat).cos() / want).log2().floor().clamp(0.0, 15.0) as i64;
    let xm = linspace(-width_m / 2.0, width_m / 2.0, nx);
    let ym = linspace(-depth_m / 2.0, depth_m / 2.0, ny);
    let la: Vec<f64> = ym.iter().map(|y| lat + forms::degrees(y / EARTH_R)).collect();
    let lo: Vec<f64> = xm.iter().map(|x| lon + forms::degrees(x / (EARTH_R * forms::radians(lat).cos()))).collect();
    let mn = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let mx = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (px, py, tx0, tx1, ty0, ty1) = loop {
        let n = 2f64.powi(z as i32);
        let px: Vec<f64> = lo.iter().map(|l| (l + 180.0) / 360.0 * n * 256.0).collect();
        let py: Vec<f64> = la.iter().map(|a| {
            let lr = forms::radians(*a);
            (1.0 - (lr.tan() + 1.0 / lr.cos()).ln() / std::f64::consts::PI) / 2.0 * n * 256.0
        }).collect();
        let t = (floordiv(mn(&px), 256.0) as i64, floordiv(mx(&px), 256.0) as i64, floordiv(mn(&py), 256.0) as i64, floordiv(mx(&py), 256.0) as i64);
        if (t.1 - t.0 + 1) * (t.3 - t.2 + 1) <= MAX_TILES || z == 0 {
            break (px, py, t.0, t.1, t.2, t.3);
        }
        z -= 1;
    };
    let n = 1i64 << z;
    let (mw, mh) = (((tx1 - tx0 + 1) * 256) as usize, ((ty1 - ty0 + 1) * 256) as usize);
    let mut mosaic = vec![0.0f64; mw * mh];
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let tl = tile(z, tx.rem_euclid(n), ty)?;
            let (ox, oy) = (((tx - tx0) * 256) as usize, ((ty - ty0) * 256) as usize);
            for r in 0..256 {
                mosaic[(oy + r) * mw + ox..(oy + r) * mw + ox + 256].copy_from_slice(&tl[r * 256..(r + 1) * 256]);
            }
        }
    }
    let mut out = Vec::with_capacity(nx * ny);
    for &pyj in &py {
        for &pxi in &px {
            let u = pxi - (tx0 * 256) as f64 - 0.5;
            let v = pyj - (ty0 * 256) as f64 - 0.5;
            let i0 = (u.floor() as i64).clamp(0, mw as i64 - 2) as usize;
            let j0 = (v.floor() as i64).clamp(0, mh as i64 - 2) as usize;
            let (fu, fv) = ((u - i0 as f64).clamp(0.0, 1.0), (v - j0 as f64).clamp(0.0, 1.0));
            let m = |jj: usize, ii: usize| mosaic[jj * mw + ii];
            out.push(m(j0, i0) * (1.0 - fu) * (1.0 - fv) + m(j0, i0 + 1) * fu * (1.0 - fv) + m(j0 + 1, i0) * (1.0 - fu) * fv + m(j0 + 1, i0 + 1) * fu * fv);
        }
    }
    Ok(out)
}

/// The height grid for a model `width` x `depth` mm: from the elevation tiles or a picture.
pub fn heights(v: &Values, width: f64, depth: f64) -> Result<Heights, String> {
    let detail = v.f("detail");
    let nx = ((width / detail).round_ties_even() + 1.0).clamp(16.0, 800.0) as usize;
    let step = width / (nx - 1) as f64;
    let ny = (depth / step).round_ties_even() as usize + 1;
    let base = v.f("base");
    let z: Vec<f64> = if v.s("source") == "picture" {
        let image = v.s("image");
        if image.is_empty() {
            return Err("pick a height-map picture".into());
        }
        let data = std::fs::read(image).map_err(|e| format!("could not read {image}: {e}"))?;
        let relief = v.f("relief");
        pictures::solids::height_grid(&data, nx, ny)?.into_iter().map(|g| base + relief * g).collect()
    } else {
        let (lat, lon) = parse_place(v.s("place"))?;
        let area_m = v.f("area") * 1000.0;
        let mut e = elevation_grid(lat, lon, area_m, area_m * (ny - 1) as f64 / (nx - 1) as f64, nx, ny)?;
        if v.b("sea") {
            e.iter_mut().for_each(|x| *x = x.max(0.0));
        }
        let emin = e.iter().copied().fold(f64::INFINITY, f64::min);
        let mm_per_m = width / area_m;
        let ex = v.f("exaggeration");
        e.iter().map(|x| base + (x - emin) * mm_per_m * ex).collect()
    };
    Heights::new(z, nx, ny, step)
}




fn cut_outline(kind: &str, w: f64, d: f64) -> Option<Vec<Shape>> {
    let c = [w / 2.0, d / 2.0];
    let r = w.min(d) / 2.0;
    match kind {
        "circle" => Some(vec![shape1(circle(r - 1e-3, c[0], c[1], Some(360)))]),
        "hexagon" => Some(vec![shape1(crate::geom::linspace_open(0.0, 2.0 * PI, 6).iter().map(|a| [c[0] + (r - 1e-3) * a.cos(), c[1] + (r - 1e-3) * a.sin()]).collect())]),
        _ => None,
    }
}

fn terrain(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let d = if v.s("shape") == "rect" { v.f("depth") } else { v.f("width") };
    let h = &heights(v, v.f("width"), d)?;
    let (w, d) = h.size();
    let shapes = cut_outline(v.s("shape"), w, d);
    let mut m = heightfield_solid(h, shapes.as_deref(), "Terrain")?;
    for p in &mut m.v {
        p[0] -= w / 2.0;
        p[1] -= d / 2.0;
    }
    Ok(vec![m])
}

// --- jigsaw ------------------------------------------------------------------------------------

/// numpy's default generator (PCG64 seeded through a SeedSequence), drawing as numpy's `uniform`
/// and `choice` do, so a seed gives the same puzzle as before.
pub struct NpRng {
    state: u128,
    inc: u128,
    buffered: Option<u32>,
}

const MULT: u128 = (2549297995355413924u128 << 64) | 4865540595714422341u128;

impl NpRng {
    pub fn new(seed: u32) -> Self {
        let words = seed_state(seed);
        let s = ((words[0] as u128) << 64) | words[1] as u128;
        let i = ((words[2] as u128) << 64) | words[3] as u128;
        let mut r = NpRng { state: 0, inc: (i << 1) | 1, buffered: None };
        r.step();
        r.state = r.state.wrapping_add(s);
        r.step();
        r
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULT).wrapping_add(self.inc);
    }

    fn next64(&mut self) -> u64 {
        self.step();
        let s = self.state;
        (((s >> 64) as u64) ^ (s as u64)).rotate_right((s >> 122) as u32)
    }

    fn next32(&mut self) -> u32 {
        if let Some(x) = self.buffered.take() {
            return x;
        }
        let n = self.next64();
        self.buffered = Some((n >> 32) as u32);
        n as u32
    }

    pub fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.next64() >> 11) as f64 * (1.0 / 9007199254740992.0);
        lo + (hi - lo) * u
    }

    /// `choice` between two values: the top bit of a 32-bit draw (Lemire's method with range 2).
    pub fn choice2<T: Copy>(&mut self, a: T, b: T) -> T {
        if ((self.next32() as u64 * 2) >> 32) == 0 { a } else { b }
    }
}

/// numpy's SeedSequence(seed).generate_state(4, uint64).
fn seed_state(seed: u32) -> [u64; 4] {
    const INIT_A: u32 = 0x43b0d7e5;
    const MULT_A: u32 = 0x931e8875;
    const INIT_B: u32 = 0x8b51f9dd;
    const MULT_B: u32 = 0x58f38ded;
    const MIX_L: u32 = 0xca01f9dd;
    const MIX_R: u32 = 0x4973f715;
    let mut hc = INIT_A;
    let mut hashmix = |mut v: u32| {
        v ^= hc;
        hc = hc.wrapping_mul(MULT_A);
        v = v.wrapping_mul(hc);
        v ^ (v >> 16)
    };
    let mix = |x: u32, y: u32| {
        let r = MIX_L.wrapping_mul(x).wrapping_sub(MIX_R.wrapping_mul(y));
        r ^ (r >> 16)
    };
    let entropy = [seed];
    let mut pool = [0u32; 4];
    for (i, p) in pool.iter_mut().enumerate() {
        *p = hashmix(if i < entropy.len() { entropy[i] } else { 0 });
    }
    for s in 0..4 {
        for d in 0..4 {
            if s != d {
                let h = hashmix(pool[s]);
                pool[d] = mix(pool[d], h);
            }
        }
    }
    let mut hb = INIT_B;
    let mut words = [0u32; 8];
    for (k, w) in words.iter_mut().enumerate() {
        let mut v = pool[k % 4];
        v ^= hb;
        hb = hb.wrapping_mul(MULT_B);
        v = v.wrapping_mul(hb);
        *w = v ^ (v >> 16);
    }
    std::array::from_fn(|k| words[2 * k] as u64 | ((words[2 * k + 1] as u64) << 32))
}

fn bezier(p: &[P2], n: usize) -> Vec<P2> {
    crate::geom::linspace_open(0.0, 1.0, n).iter().map(|&t| {
        let (a, b, c, d) = ((1.0 - t).powf(3.0), 3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t.powi(2), t.powf(3.0));
        [a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0], a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1]]
    }).collect()
}

/// A jigsaw edge from a to b (both included) with a knob to one side: the classic three-curve
/// tab, jittered so no two pieces are alike.
fn tab_edge(a: P2, b: P2, flip: f64, rng: &mut NpRng) -> Ring {
    let (tab, jitter) = (0.1, 0.04);
    let mut j = || rng.uniform(-jitter, jitter);
    let p = j();
    let q = j();
    let r = j() / 2.0;
    let s = j();
    let e = j();
    let t = tab;
    let mut pts: Vec<P2> = vec![[0.0, 0.0], [0.2, p], [0.5 + q + s, -t + r], [0.5 - t + q, t + r], [0.5 - 2.0 * t + q - s, 3.0 * t + r],
        [0.5 + 2.0 * t + q - s, 3.0 * t + r], [0.5 + t + q, t + r], [0.5 + q + s, -t + r], [0.8, e], [1.0, 0.0]];
    pts.iter_mut().for_each(|p| p[1] *= flip);
    let mut curve = bezier(&pts[0..4], 12);
    curve.extend(bezier(&pts[3..7], 12));
    curve.extend(bezier(&pts[6..10], 12));
    curve.push(pts[9]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let nrm = [-d[1], d[0]];
    curve.iter().map(|c| [a[0] + c[0] * d[0] + c[1] * nrm[0], a[1] + c[0] * d[1] + c[1] * nrm[1]]).collect()
}

/// Piece outlines (anticlockwise) for a cols x rows jigsaw over [0, width] x [0, depth], as
/// [row][column]; neighbours share their edge exactly.
pub fn jigsaw(width: f64, depth: f64, cols: usize, rows: usize, seed: u32) -> Vec<Vec<Ring>> {
    let mut rng = NpRng::new(seed);
    let xs = linspace(0.0, width, cols + 1);
    let ys = linspace(0.0, depth, rows + 1);
    type Corner = (usize, usize);
    let mut edges: HashMap<(Corner, Corner), Ring> = HashMap::default();
    let mut get = |a: Corner, b: Corner, inner: bool, rng: &mut NpRng| -> Ring {
        // the edge from corner a to corner b, all its points but b
        let key = if a < b { (a, b) } else { (b, a) };
        let e = edges.entry(key).or_insert_with(|| {
            let pa = [xs[key.0.0], ys[key.0.1]];
            let pb = [xs[key.1.0], ys[key.1.1]];
            if inner {
                let flip = rng.choice2(-1.0, 1.0);
                tab_edge(pa, pb, flip, rng)
            } else {
                vec![pa, pb]
            }
        });
        let mut pts = e.clone();
        if key != (a, b) {
            pts.reverse();
        }
        pts.pop();
        pts
    };
    let mut pieces = Vec::with_capacity(rows);
    for j in 0..rows {
        let mut row = Vec::with_capacity(cols);
        for i in 0..cols {
            let (c00, c10, c11, c01) = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1));
            let mut ring = get(c00, c10, j > 0, &mut rng);
            ring.extend(get(c10, c11, i + 1 < cols, &mut rng));
            ring.extend(get(c11, c01, j + 1 < rows, &mut rng));
            ring.extend(get(c01, c00, i > 0, &mut rng));
            row.push(ring);
        }
        pieces.push(row);
    }
    pieces
}

fn puzzle(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let h = &heights(v, v.f("width"), v.f("depth"))?;
    let (w, d) = h.size();
    let (cols, rows) = (v.i("cols") as usize, v.i("rows") as usize);
    let outlines = jigsaw(w, d, cols, rows, v.i("seed") as u32);
    let clearance = v.f("clearance");
    let gap = 4.0;
    let mut parts = Vec::new();
    for (j, row) in outlines.into_iter().enumerate() {
        for (i, ring) in row.into_iter().enumerate() {
            let sh = if clearance > 0.0 { offset(&[shape1(ring)], -clearance / 2.0, TOL)? } else { vec![shape1(ring)] };
            let mut m = heightfield_solid(h, Some(&sh), &format!("Piece {}", j * cols + i + 1))?;
            // spread the pieces apart, so they print separately
            let dx = i as f64 * gap - w / 2.0 - (cols - 1) as f64 * gap / 2.0;
            let dy = j as f64 * gap - d / 2.0 - (rows - 1) as f64 * gap / 2.0;
            for p in &mut m.v {
                p[0] += dx;
                p[1] += dy;
            }
            parts.push(m);
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_read_as_copied_from_a_map() {
        assert_eq!(parse_place("46.8523, -121.7603").unwrap(), (46.8523, -121.7603));
        assert_eq!(parse_place("46.8523;-121.7603").unwrap(), (46.8523, -121.7603));
        assert!(parse_place("somewhere").is_err());
        assert!(parse_place("95, 10").is_err());
    }

    #[test]
    fn floor_division_matches_python() {
        assert_eq!(floordiv(-1.5, 256.0), -1.0);
        assert_eq!(floordiv(511.9, 256.0), 1.0);
        assert_eq!(floordiv(512.0, 256.0), 2.0);
    }

    #[test]
    fn jigsaw_pieces_tile_the_rectangle() {
        let pieces: Vec<Shape> = jigsaw(180.0, 135.0, 4, 3, 5).into_iter().flatten().map(|r| Shape::new(r, vec![])).collect();
        let total: f64 = pieces.iter().map(|s| forms::profile::area(&s.outer)).sum();
        assert!((total - 180.0 * 135.0).abs() < 1e-6 * total);
        let u = forms::profile::union(&pieces);
        assert!(u.len() == 1 && u[0].holes.is_empty(), "one piece of card, no gaps");
    }

    #[test]
    fn the_generator_matches_numpy() {
        assert_eq!(seed_state(1), [0x672d8ee56d6791ff, 0x8ae19ca14eb1072c, 0x4915796d1322fc4a, 0xd0cc2bdcaba049bd]);
        let mut r = NpRng::new(1);
        assert_eq!(r.uniform(-0.04, 0.04), 0.0009457299760205345);
        assert_eq!(r.choice2(-1, 1), 1);
        assert_eq!(r.uniform(-0.04, 0.04), -0.0284672309824293);
        assert_eq!(r.choice2(-1, 1), 1);
        assert_eq!(r.choice2(-1, 1), 1);
        assert_eq!(r.uniform(-0.04, 0.04), -0.015053483839161164);
        let mut r = NpRng::new(1234);
        let picks: Vec<i32> = (0..12).map(|_| r.choice2(-1, 1)).collect();
        assert_eq!(picks, [1, 1, 1, -1, -1, 1, -1, -1, -1, -1, 1, -1]);
        assert_eq!(r.uniform(-0.04, 0.04), -0.020658696539777192);
    }
}
