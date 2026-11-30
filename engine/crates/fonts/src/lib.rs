//! Text as outlines and solids, from the system's TrueType / OpenType fonts (read with
//! ttf-parser, MIT or Apache 2.0).
//!
//! Glyph outlines are flattened into polylines (curves split into segments about a sixtieth of an
//! em long), scaled so capital letters come out the asked-for height, merged line by line in 2D
//! (glyph contours may overlap) and centred on the origin.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use forms::profile::{fill, solid, Fill, TOL};
use forms::{Ring, Shape, Solid, P2};
use ttf_parser::{name::PlatformId, Face, GlyphId, OutlineBuilder};

/// An installed font with outlines.
#[derive(Clone, Debug, PartialEq)]
pub struct FontInfo {
    pub family: String,
    pub style: String,
    pub path: PathBuf,
    pub index: u32,
}

pub fn font_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        return vec![Path::new(&windir).join("Fonts"), Path::new(&local).join("Microsoft").join("Windows").join("Fonts")];
    }
    let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
    vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into(), home.join(".fonts"), home.join(".local/share/fonts"),
         "/Library/Fonts".into(), "/System/Library/Fonts".into(), home.join("Library/Fonts")]
}

const MAC_ROMAN: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

fn decode(platform: PlatformId, encoding: u16, bytes: &[u8]) -> Option<String> {
    match platform {
        PlatformId::Unicode | PlatformId::Windows => {
            if bytes.len() % 2 != 0 {
                return None;
            }
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16(&units).ok()
        }
        PlatformId::Macintosh if encoding == 0 => {
            let high: Vec<char> = MAC_ROMAN.chars().collect();
            Some(bytes.iter().map(|&b| if b < 128 { b as char } else { high[b as usize - 128] }).collect())
        }
        _ => None,
    }
}

/// fontTools' getDebugName: the English name with this id, else any.
fn debug_name(face: &Face, id: u16) -> Option<String> {
    let mut some = None;
    for n in face.names() {
        if n.name_id != id {
            continue;
        }
        let Some(s) = decode(n.platform_id, n.encoding_id, n.name) else { continue };
        let english = matches!((n.platform_id, n.language_id), (PlatformId::Macintosh, 0) | (PlatformId::Windows, 0x409));
        if english {
            return (!s.is_empty()).then_some(s);
        }
        some = Some(s);
    }
    some.filter(|s| !s.is_empty())
}

fn best_name(face: &Face, ids: [u16; 3]) -> Option<String> {
    ids.iter().find_map(|&id| debug_name(face, id))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p.clone());
        }
        out.push(p);
    }
    for d in subdirs {
        walk(&d, out);
    }
}

fn scan() -> Vec<FontInfo> {
    let mut found: Vec<FontInfo> = Vec::new();
    let mut seen = fixedhash::HashSet::default();
    for d in font_dirs() {
        if !d.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        walk(&d, &mut files);
        for path in files {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                continue;
            }
            let Ok(data) = std::fs::read(&path) else { continue };
            let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
            for index in 0..count {
                let Ok(face) = Face::parse(&data, index) else { continue };
                let t = face.tables();
                if t.glyf.is_none() && t.cff.is_none() {
                    continue;
                }
                let Some(family) = best_name(&face, [21, 16, 1]) else { continue };
                let style = best_name(&face, [22, 17, 2]).unwrap_or_else(|| "Regular".into());
                if seen.insert((family.clone(), style.clone())) {
                    found.push(FontInfo { family, style, path: path.clone(), index });
                }
            }
        }
    }
    found.sort_by(|a, b| (a.family.to_lowercase(), a.style != "Regular", &a.style).cmp(&(b.family.to_lowercase(), b.style != "Regular", &b.style)));
    found
}

/// Installed fonts with outlines, sorted by family then style (found once, then remembered).
pub fn list_fonts() -> &'static [FontInfo] {
    static FONTS: OnceLock<Vec<FontInfo>> = OnceLock::new();
    FONTS.get_or_init(scan)
}

pub fn find_font(family: &str, style: &str) -> Result<FontInfo, String> {
    let fonts = list_fonts();
    let (fl, sl) = (family.to_lowercase(), style.to_lowercase());
    fonts.iter().find(|f| f.family.to_lowercase() == fl && f.style.to_lowercase() == sl)
        .or_else(|| fonts.iter().find(|f| f.family.to_lowercase() == fl))
        .cloned()
        .ok_or_else(|| format!("font '{family}' is not installed"))
}

/// Glyph outlines as polylines; curves split into segments about `step` font units long.
struct Flatten {
    step: f64,
    rings: Vec<Vec<P2>>,
    cur: Vec<P2>,
}

impl Flatten {
    fn finish(&mut self) {
        if self.cur.len() >= 3 {
            self.rings.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
    }

    fn curve(&mut self, p: &[P2]) {
        let length: f64 = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        let n = (length / self.step).ceil().clamp(2.0, 24.0) as usize;
        for t in forms::linspace(0.0, 1.0, n + 1).into_iter().skip(1) {
            let u = 1.0 - t;
            let q = if p.len() == 3 {
                let (a, b, c) = (u * u, 2.0 * u * t, t * t);
                [a * p[0][0] + b * p[1][0] + c * p[2][0], a * p[0][1] + b * p[1][1] + c * p[2][1]]
            } else {
                let (a, b, c, d) = (u.powf(3.0), 3.0 * (u * u) * t, 3.0 * u * (t * t), t.powf(3.0));
                [a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0], a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1]]
            };
            self.cur.push(q);
        }
    }

    fn last(&self) -> P2 {
        *self.cur.last().unwrap_or(&[0.0, 0.0])
    }
}

impl OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur = vec![[x as f64, y as f64]];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push([x as f64, y as f64]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p = [self.last(), [x1 as f64, y1 as f64], [x as f64, y as f64]];
        self.curve(&p);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p = [self.last(), [x1 as f64, y1 as f64], [x2 as f64, y2 as f64], [x as f64, y as f64]];
        self.curve(&p);
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// The highest point of a glyph's outline (curves' own highest points included).
struct Top {
    top: Option<f64>,
    at: P2,
}

impl Top {
    fn add(&mut self, y: f64) {
        self.top = Some(self.top.map_or(y, |t| t.max(y)));
    }
}

impl OutlineBuilder for Top {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = [x as f64, y as f64];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(self.at[1]);
        self.at = [x as f64, y as f64];
        self.add(self.at[1]);
    }
    fn quad_to(&mut self, _: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at[1], y1 as f64, y as f64);
        self.add(a);
        self.add(c);
        let den = a - 2.0 * b + c;
        if den != 0.0 {
            let t = (a - b) / den;
            if t > 0.0 && t < 1.0 {
                self.add((1.0 - t) * (1.0 - t) * a + 2.0 * (1.0 - t) * t * b + t * t * c);
            }
        }
        self.at = [x as f64, c];
    }
    fn curve_to(&mut self, _: f32, y1: f32, _: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.at[1], y1 as f64, y2 as f64, y as f64);
        self.add(p0);
        self.add(p3);
        // the derivative's roots: a t^2 + b t + c = 0
        let a = 3.0 * (-p0 + 3.0 * p1 - 3.0 * p2 + p3);
        let b = 6.0 * (p0 - 2.0 * p1 + p2);
        let c = 3.0 * (p1 - p0);
        let mut ts = Vec::new();
        if a.abs() < 1e-12 {
            if b.abs() > 1e-12 {
                ts.push(-c / b);
            }
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let r = disc.sqrt();
                ts.push((-b + r) / (2.0 * a));
                ts.push((-b - r) / (2.0 * a));
            }
        }
        for t in ts.into_iter().filter(|t| *t > 0.0 && *t < 1.0) {
            let u = 1.0 - t;
            self.add(u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3);
        }
        self.at = [x as f64, p3];
    }
    fn close(&mut self) {}
}

/// Whether a TrueType glyph is made of other glyphs (its contour count is negative), read from the
/// raw glyf / loca tables.
fn is_composite(face: &Face, gid: GlyphId) -> bool {
    let raw = face.raw_face();
    let (Some(glyf), Some(loca)) = (raw.table(ttf_parser::Tag::from_bytes(b"glyf")), raw.table(ttf_parser::Tag::from_bytes(b"loca"))) else {
        return false;
    };
    let i = gid.0 as usize;
    let start = match face.tables().head.index_to_location_format {
        ttf_parser::head::IndexToLocationFormat::Short => loca.get(2 * i..2 * i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize * 2),
        ttf_parser::head::IndexToLocationFormat::Long => loca.get(4 * i..4 * i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize),
    };
    start.and_then(|s| glyf.get(s..s + 2)).is_some_and(|b| i16::from_be_bytes([b[0], b[1]]) < 0)
}

/// How far fontTools moves a TrueType glyph when drawing it: hmtx's left side bearing minus the
/// left edge stored in the glyph's header. Only glyphs with their own contours move; a composite
/// is drawn from its components, which are placed as they are (and an empty glyph has no edge).
fn glyph_shift(face: &Face, gid: GlyphId) -> f64 {
    if is_composite(face, gid) {
        return 0.0;
    }
    match (face.glyph_hor_side_bearing(gid), face.tables().glyf.and_then(|g| g.bbox(gid))) {
        (Some(lsb), Some(b)) => lsb as f64 - b.x_min as f64,
        _ => 0.0,
    }
}

fn load(font: &FontInfo) -> Result<Vec<u8>, String> {
    std::fs::read(&font.path).map_err(|e| format!("could not read the font {}: {e}", font.path.display()))
}

/// Outlines of `text`, scaled so capital letters are `size` mm tall, centred on the origin.
/// `spacing` adds that many mm between letters; lines are `line_spacing` x size apart and aligned
/// "left", "right" or (anything else) centred.
pub fn text_shapes(text: &str, font: &FontInfo, size: f64, spacing: f64, line_spacing: f64, align: &str) -> Result<Vec<Shape>, String> {
    let data = load(font)?;
    let face = Face::parse(&data, font.index).map_err(|e| format!("could not read the font {}: {e}", font.path.display()))?;
    let upm = face.units_per_em() as f64;
    let mut cap = 0.0;
    if let Some(h) = face.glyph_index('H') {
        // measured: OS/2 cap height is missing or wrong in some fonts
        let mut top = Top { top: None, at: [0.0, 0.0] };
        face.outline_glyph(h, &mut top);
        cap = top.top.unwrap_or(0.0);
    }
    if cap == 0.0 {
        cap = face.capital_height().map(|c| c as f64).filter(|c| *c != 0.0).unwrap_or(0.7 * upm);
    }
    let scale = size / cap;
    let truetype = face.tables().glyf.is_some();
    let mut shapes: Vec<Shape> = Vec::new();
    let text = text.replace("\r\n", "\n");
    for (li, line) in text.split('\n').enumerate() {
        let mut x = 0.0;
        let mut line_rings: Vec<Ring> = Vec::new();
        for ch in line.chars() {
            let gid = face.glyph_index(ch).or_else(|| face.glyph_index('?')).unwrap_or(GlyphId(0));
            let mut pen = Flatten { step: upm / 60.0, rings: Vec::new(), cur: Vec::new() };
            face.outline_glyph(gid, &mut pen);
            pen.finish();
            // TrueType glyphs are placed by their left side bearing in hmtx (as fontTools draws
            // them), which some fonts give differently from the outline's own left edge
            let shift = if truetype { glyph_shift(&face, gid) } else { 0.0 };
            line_rings.extend(pen.rings.into_iter().map(|r| r.into_iter().map(|p| [(p[0] + shift + x) * scale, (p[1] + 0.0) * scale]).collect::<Ring>()));
            x += face.glyph_hor_advance(gid).unwrap_or(0) as f64 + spacing / scale;
        }
        let line_shapes = fill(&line_rings, Fill::NonZero, TOL);   // glyph contours may overlap; merged here
        let width = if line.is_empty() { 0.0 } else { (x - spacing / scale) * scale };
        let dx = match align {
            "left" => 0.0,
            "right" => -width,
            _ => -width / 2.0,
        };
        let dy = -(li as f64) * size * line_spacing;
        let mv = |r: &Ring| r.iter().map(|p| [p[0] + dx, p[1] + dy]).collect::<Ring>();
        shapes.extend(line_shapes.iter().map(|s| Shape::new(mv(&s.outer), s.holes.iter().map(mv).collect())));
    }
    if shapes.is_empty() {
        return Err("the text has no visible characters".into());
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for s in &shapes {
        for p in &s.outer {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mv = |r: &Ring| r.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect::<Ring>();
    Ok(shapes.iter().map(|s| Shape::new(mv(&s.outer), s.holes.iter().map(mv).collect())).collect())
}

/// Text extruded `depth` mm, in an installed font.
pub fn text_solid(text: &str, family: &str, style: &str, size: f64, depth: f64, spacing: f64, align: &str) -> Result<Solid, String> {
    let shapes = text_shapes(text, &find_font(family, style)?, size, spacing, 1.3, align)?;
    let name: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    solid(&shapes, depth, if name.is_empty() { "Text" } else { &name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roman_has_its_128_upper_characters() {
        assert_eq!(MAC_ROMAN.chars().count(), 128);
    }

    #[test]
    fn text_in_an_installed_font_makes_a_solid() {
        let Some(f) = list_fonts().first() else { return };   // no fonts on this machine
        let m = text_solid("Hello", &f.family, &f.style, 10.0, 2.0, 0.0, "center").unwrap();
        assert!(m.volume6() > 0.0);
    }
}
