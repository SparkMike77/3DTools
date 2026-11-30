//! PCB enclosures from fabrication files: the board outline from its Gerber outline layer, the
//! mounting holes from its Excellon drill file, either loose or in the .zip sent to a board house.
//!
//! Only what an enclosure needs is read: the outline's line and arc draws (RS-274X, G01/G02/G03,
//! mm or inch) chained into closed loops, and the drill file's holes with their tool sizes.

use fixedhash::HashMap;
use std::f64::consts::PI;
use std::io::Read;
use std::path::Path;

use regex::Regex;
use serde_json::json;

use crate::enclosure::{make_box, BoxSettings, LIDS};
use crate::{Inputs, Maker, Param, Values};
use forms::{Ring, Solid, P2};

fn outline_names() -> Regex {
    Regex::new(r"(?i)(edge[_.-]?cuts|\.gko$|\.gm1$|\.gml$|outline|boardoutline|\.oln$|profile|-edge)").unwrap()
}

fn drill_names() -> Regex {
    Regex::new(r"(?i)(\.drl$|\.xln$|\.drd$|\.exc$|drill|\.txt$|\.nc$)").unwrap()
}

pub fn makers() -> Vec<Maker> {
    let mut file = Param::new("file", "Gerber files", "file", json!(null)).help("A .zip of Gerbers, or the outline layer (Edge_Cuts, .gko, .gm1)");
    file.extensions = Some(vec!["zip", "gbr", "gm1", "gml", "gko", "oln", "ger", "drl", "xln", "txt"]);
    vec![Maker::new("pcb_box", "PCB enclosure", "Boxes",
        "An enclosure fitted to a circuit board, from its Gerber files: the board outline sizes the box and its mounting holes become standoffs. Pick the .zip you'd send to a board house, or the outline Gerber (the drill file next to it is found by itself).",
        vec![
            file,
            Param::choice("lid", "Lid", "lift", LIDS),
            Param::num("gap", "Gap around the board", 1.0, 0.0, 20.0, 0.25).unit("mm"),
            Param::num("below", "Standoff height", 5.0, 1.0, 50.0, 0.5).unit("mm").help("Space under the board"),
            Param::num("thickness", "Board thickness", 1.6, 0.4, 5.0, 0.1).unit("mm"),
            Param::num("above", "Room above the board", 15.0, 1.0, 200.0, 1.0).unit("mm").help("For the tallest part on it"),
            Param::num("min_hole", "Mounting holes from", 2.5, 1.0, 10.0, 0.1).unit("mm").help("Holes at least this wide get a standoff (smaller ones are for parts)"),
            Param::num("max_hole", "Mounting holes up to", 4.5, 1.0, 12.0, 0.1).unit("mm"),
            Param::num("wall", "Wall", 2.0, 0.8, 10.0, 0.2).unit("mm"),
            Param::num("floor", "Floor and lid", 2.0, 0.6, 10.0, 0.2).unit("mm"),
            Param::num("radius", "Corner radius (outside)", 3.0, 0.0, 30.0, 0.5).unit("mm"),
        ],
        false, &["PCB box", "Lid"], make)]
}

// --- Gerber -------------------------------------------------------------------------------------

/// Matches of `<letter>0?[123]` not followed by another digit, as (position, digit).
fn op_codes(cmd: &str, letter: u8) -> Vec<(usize, u8)> {
    let s = cmd.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == letter {
            let mut j = i + 1;
            if j < s.len() && s[j] == b'0' && j + 1 < s.len() && matches!(s[j + 1], b'1'..=b'3') && !(j + 2 < s.len() && s[j + 2].is_ascii_digit()) {
                j += 1;
            }
            if j < s.len() && matches!(s[j], b'1'..=b'3') && !(j + 1 < s.len() && s[j + 1].is_ascii_digit()) {
                out.push((i, s[j]));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn arc(start: P2, end: P2, centre: P2, clockwise: bool, step: f64) -> Vec<P2> {
    let (cx, cy) = (centre[0], centre[1]);
    let r = (start[0] - cx).hypot(start[1] - cy);
    let a0 = (start[1] - cy).atan2(start[0] - cx);
    let a1 = (end[1] - cy).atan2(end[0] - cx);
    let or_full = |x: f64| if x == 0.0 { 2.0 * PI } else { x };
    let sweep = if clockwise { -or_full(forms::np_mod(a0 - a1, 2.0 * PI)) } else { or_full(forms::np_mod(a1 - a0, 2.0 * PI)) };
    let n = ((sweep.abs() * r / step).ceil() as usize).max(2);
    let mut pts: Vec<P2> = (1..=n).map(|k| {
        let a = a0 + sweep * k as f64 / n as f64;
        [cx + r * a.cos(), cy + r * a.sin()]
    }).collect();
    *pts.last_mut().unwrap() = end;
    pts
}

/// Every drawn path (polyline, mm) in a Gerber file.
pub fn gerber_paths(text: &str, arc_step: f64) -> Vec<Vec<P2>> {
    let fs = Regex::new(r"X(\d)(\d)Y(\d)(\d)").unwrap();
    let xy = Regex::new(r"([XYIJ])([+-]?\d+)").unwrap();
    let (mut unit, mut fx, mut fy) = (1.0, (2u32, 4u32), (2u32, 4u32));
    let (mut x, mut y) = (0.0, 0.0);
    let mut mode = b'1';
    let mut paths: Vec<Vec<P2>> = Vec::new();
    let mut current: Option<usize> = None;
    let flat = text.replace('\r', "").replace('\n', "");
    for raw in flat.split('*') {
        let cmd = raw.trim().trim_start_matches('%');
        if cmd.is_empty() {
            continue;
        }
        if cmd.starts_with("FS") {
            if let Some(m) = fs.captures(cmd) {
                let d = |k: usize| m[k].parse::<u32>().unwrap();
                fx = (d(1), d(2));
                fy = (d(3), d(4));
            }
            continue;
        }
        if cmd.starts_with("MO") {
            unit = if cmd.contains("IN") { 25.4 } else { 1.0 };
            continue;
        }
        if ["AD", "AM", "LP", "TF", "TA", "TO", "TD", "G04", "SR", "IP", "LN", "OF"].iter().any(|p| cmd.starts_with(p)) {
            continue;
        }
        for (_, g) in op_codes(cmd, b'G') {
            mode = g;
        }
        if cmd.starts_with("G70") || cmd.starts_with("G71") {
            unit = if cmd.starts_with("G70") { 25.4 } else { 1.0 };
        }
        let mut coords: HashMap<char, i64> = HashMap::default();
        for c in xy.captures_iter(cmd) {
            coords.insert(c[1].chars().next().unwrap(), c[2].parse().unwrap_or(0));
        }
        let d = op_codes(cmd, b'D').first().map(|&(_, k)| k);
        if coords.is_empty() && d.is_none() {
            continue;
        }
        let scale = |k: char, digits: u32| coords.get(&k).map(|&n| n as f64 / 10f64.powi(digits as i32) * unit);
        let nx = scale('X', fx.1).unwrap_or(x);
        let ny = scale('Y', fy.1).unwrap_or(y);
        match d.unwrap_or(b'1') {
            b'2' => current = None,
            b'1' => {
                let k = *current.get_or_insert_with(|| {
                    paths.push(vec![[x, y]]);
                    paths.len() - 1
                });
                if mode == b'1' {
                    paths[k].push([nx, ny]);
                } else {
                    let i = scale('I', fx.1).unwrap_or(0.0);
                    let j = scale('J', fy.1).unwrap_or(0.0);
                    paths[k].extend(arc([x, y], [nx, ny], [x + i, y + j], mode == b'2', arc_step));
                }
            }
            _ => {}
        }
        x = nx;
        y = ny;
    }
    paths.into_iter().filter(|p| p.len() >= 2).collect()
}

fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Chain paths that meet end to end into closed rings.
pub fn loops(paths: Vec<Vec<P2>>, tol: f64) -> Vec<Ring> {
    let mut open = paths;
    let mut rings = Vec::new();
    while let Some(mut cur) = open.pop() {
        let mut changed = true;
        while changed && dist(cur[0], cur[cur.len() - 1]) > tol {
            changed = false;
            for k in 0..open.len() {
                let p = &open[k];
                let (first, last) = (cur[0], cur[cur.len() - 1]);
                if dist(last, p[0]) <= tol {
                    cur.extend_from_slice(&p[1..]);
                } else if dist(last, p[p.len() - 1]) <= tol {
                    cur.extend(p.iter().rev().skip(1));
                } else if dist(first, p[p.len() - 1]) <= tol {
                    let mut n = p.clone();
                    n.extend_from_slice(&cur[1..]);
                    cur = n;
                } else if dist(first, p[0]) <= tol {
                    let mut n: Vec<P2> = p.iter().rev().copied().collect();
                    n.extend_from_slice(&cur[1..]);
                    cur = n;
                } else {
                    continue;
                }
                open.remove(k);
                changed = true;
                break;
            }
        }
        if dist(cur[0], cur[cur.len() - 1]) <= tol && cur.len() >= 4 {
            cur.pop();
            rings.push(cur);
        }
    }
    rings
}

// --- Excellon -----------------------------------------------------------------------------------

fn drill_num(s: &str, fmt: (u32, u32), zeros: &str, unit: f64) -> f64 {
    if s.contains('.') {
        return s.parse::<f64>().unwrap_or(0.0) * unit;
    }
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let mut digits = s.trim_start_matches(['+', '-']).to_string();
    if zeros == "TZ" {
        // trailing zeros kept: pad on the right to the full width
        while digits.len() < (fmt.0 + fmt.1) as usize {
            digits.push('0');
        }
    }
    let n: i64 = digits.parse().unwrap_or(0);
    sign * n as f64 / 10f64.powi(fmt.1 as i32) * unit
}

/// (x, y, diameter) of every hole in an Excellon drill file (or several, one after another), mm.
pub fn drill_holes(text: &str) -> Vec<[f64; 3]> {
    let format = Regex::new(r"^;\s*FILE_FORMAT\s*=\s*(\d):(\d)").unwrap();
    let tool_def = Regex::new(r"^T(\d+)(?:F\d+)?(?:S\d+)?C([\d.]+)").unwrap();
    let tool_sel = Regex::new(r"^T(\d+)$").unwrap();
    let coord = Regex::new(r"^(?:G0?5)?(?:X([+-]?[\d.]+))?(?:Y([+-]?[\d.]+))?$").unwrap();
    let (mut unit, mut zeros, mut fmt) = (1.0, "LZ", (3u32, 3u32));
    let mut tools: HashMap<String, f64> = HashMap::default();
    let mut tool: Option<String> = None;
    let mut holes = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut in_header = false;
    for line in text.replace('\r', "").split('\n') {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(m) = format.captures(line) {
            fmt = (m[1].parse().unwrap(), m[2].parse().unwrap());
        }
        if line.starts_with(';') {
            continue;
        }
        if line == "M48" {
            // a new file: its own tools
            in_header = true;
            tools.clear();
            tool = None;
            continue;
        }
        if line.starts_with("METRIC") || line.starts_with("INCH") {
            unit = if line.starts_with("INCH") { 25.4 } else { 1.0 };
            if line.contains("TZ") {
                zeros = "TZ";
            }
            if line.starts_with("INCH") && fmt == (3, 3) {
                fmt = (2, 4);
            }
            continue;
        }
        if line == "M71" {
            unit = 1.0;
        }
        if line == "M72" {
            unit = 25.4;
        }
        if line == "%" || line == "M95" {
            in_header = false;
            continue;
        }
        if let Some(m) = tool_def.captures(line) {
            tools.insert(m[1].parse::<u64>().unwrap_or(0).to_string(), m[2].parse::<f64>().unwrap_or(0.0) * unit);
            continue;
        }
        if let Some(m) = tool_sel.captures(line) {
            if !in_header {
                tool = Some(m[1].parse::<u64>().unwrap_or(0).to_string());
                continue;
            }
        }
        if in_header {
            continue;
        }
        if let Some(m) = coord.captures(line) {
            let (mx, my) = (m.get(1).map(|g| g.as_str()), m.get(2).map(|g| g.as_str()));
            if let (true, Some(d)) = (mx.is_some() || my.is_some(), tool.as_ref().and_then(|t| tools.get(t))) {
                if let Some(s) = mx {
                    x = drill_num(s, fmt, zeros, unit);
                }
                if let Some(s) = my {
                    y = drill_num(s, fmt, zeros, unit);
                }
                holes.push([x, y, *d]);
            }
        }
    }
    holes
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The outline rings and the holes of a board, from an outline Gerber, a drill file, or a .zip
/// holding both (found by their usual names).
pub fn read_board(path: &Path) -> Result<(Vec<Ring>, Vec<[f64; 3]>), String> {
    let (on, dn) = (outline_names(), drill_names());
    let mut outline: Option<String> = None;
    let mut drill: Option<String> = None;
    let open_err = |e: std::io::Error| format!("could not read {}: {e}", path.display());
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        let file = std::fs::File::open(path).map_err(open_err)?;
        let mut z = zip::ZipArchive::new(file).map_err(|e| format!("not a zip file: {e}"))?;
        let mut drills = Vec::new();
        for k in 0..z.len() {
            let mut f = z.by_index(k).map_err(|e| e.to_string())?;
            if f.is_dir() {
                continue;
            }
            let name = f.name().map(|n| n.to_string()).unwrap_or_default();
            let base = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_string();
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            let text = text_of(&bytes);
            if outline.is_none() && on.is_match(&base) && text.contains("%FS") {
                outline = Some(text);
            } else if dn.is_match(&base) && text.contains("M48") {
                drills.push(text);   // plated and non-plated holes often come in separate files
            }
        }
        if !drills.is_empty() {
            drill = Some(drills.join("\n"));
        }
    } else {
        let text = text_of(&std::fs::read(path).map_err(open_err)?);
        if text.contains("M48") {
            drill = Some(text);
        } else {
            outline = Some(text);
        }
        // look for the other file beside it
        if let Some(dir) = path.parent().and_then(|d| std::fs::read_dir(if d.as_os_str().is_empty() { Path::new(".") } else { d }).ok()) {
            for entry in dir.flatten() {
                let other = entry.path();
                if other == path || !other.is_file() || entry.metadata().map(|m| m.len() > 20_000_000).unwrap_or(true) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if outline.is_none() && on.is_match(&name) {
                    let t = text_of(&std::fs::read(&other).unwrap_or_default());
                    if t.contains("%FS") {
                        outline = Some(t);
                    }
                } else if drill.is_none() && dn.is_match(&name) {
                    let t = text_of(&std::fs::read(&other).unwrap_or_default());
                    if t.contains("M48") {
                        drill = Some(t);
                    }
                }
            }
        }
    }
    let outline = outline.ok_or("no board outline found: pick the outline Gerber (Edge_Cuts / .gko / .gm1) or a .zip with it")?;
    let rings = loops(gerber_paths(&outline, 0.3), 0.02);
    if rings.is_empty() {
        return Err("the outline layer has no closed outline".into());
    }
    Ok((rings, drill.map(|d| drill_holes(&d)).unwrap_or_default()))
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let file = v.s("file");
    if file.is_empty() {
        return Err("pick the board's Gerber files (a .zip, or the outline layer)".into());
    }
    let (rings, holes) = read_board(Path::new(file))?;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in rings.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let gap = v.f("gap");
    let (width, depth) = ((hi[0] - lo[0]) + 2.0 * gap, (hi[1] - lo[1]) + 2.0 * gap);
    let (min_hole, max_hole) = (v.f("min_hole"), v.f("max_hole"));
    // pilot hole, post diameter
    let spots: Vec<[f64; 4]> = holes.iter().filter(|h| min_hole - 1e-6 <= h[2] && h[2] <= max_hole + 1e-6)
        .map(|h| [h[0] - c[0], h[1] - c[1], (h[2] * 0.8).max(h[2] - 0.6), h[2] + 3.2]).collect();
    let below = v.f("below");
    make_box(&BoxSettings {
        lid: v.s("lid").to_string(), width, depth, height: below + v.f("thickness") + v.f("above"), wall: v.f("wall"),
        floor: v.f("floor"), radius: v.f("radius"), clearance: 0.25, lip: 4.0, screw: 3.0, standoffs: !spots.is_empty(),
        so_x: 58.0, so_y: 49.0, so_height: below, so_hole: 2.2, so_dia: 6.0, standoff_spots: Some(spots),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GERBER: &str = "G04 test board*
%FSLAX46Y46*%
%MOMM*%
%ADD10C,0.100000*%
D10*
G75*
X3000000Y0D02*
G01*
X57000000Y0D01*
G03*
X60000000Y3000000I0J3000000D01*
G01*
X60000000Y37000000D01*
G03*
X57000000Y40000000I-3000000J0D01*
G01*
X3000000Y40000000D01*
G03*
X0Y37000000I0J-3000000D01*
G01*
X0Y3000000D01*
G03*
X3000000Y0I3000000J0D01*
M02*
";
    const DRILL: &str = "M48
; DRILL file
;FORMAT={-:-/ absolute / metric / decimal}
METRIC,TZ
T1C0.800
T2C3.200
%
G90
G05
T1
X10.0Y10.0
X12.54Y10.0
T2
X3.5Y3.5
X56.5Y3.5
X3.5Y36.5
X56.5Y36.5
M30
";

    #[test]
    fn a_board_outline_with_round_corners_and_its_holes() {
        let rings = loops(gerber_paths(GERBER, 0.3), 0.02);
        assert_eq!(rings.len(), 1);
        let r = &rings[0];
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in r {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        assert!((hi[0] - lo[0] - 60.0).abs() < 1e-6 && (hi[1] - lo[1] - 40.0).abs() < 1e-6);
        let a = forms::profile::area(r).abs();
        let want = 60.0 * 40.0 - (4.0 - PI) * 9.0;   // rounded corners
        assert!((a - want).abs() < 1e-3 * want, "{a}");
        let holes = drill_holes(DRILL);
        assert_eq!(holes.len(), 6);
        let mut sizes: Vec<f64> = holes.iter().map(|h| h[2]).collect();
        sizes.sort_by(f64::total_cmp);
        sizes.dedup();
        assert_eq!(sizes, [0.8, 3.2]);
    }

    #[test]
    fn a_gerber_rectangle_with_a_rounded_corner_closes() {
        let g = "%FSLAX46Y46*%\n%MOMM*%\nG01*\nX0Y0D02*\nX10000000Y0D01*\nX10000000Y5000000D01*\nG03*\nX5000000Y10000000I-5000000J0D01*\nG01*\nX0Y10000000D01*\nX0Y0D01*\nM02*\n";
        let rings = loops(gerber_paths(g, 0.3), 0.02);
        assert_eq!(rings.len(), 1);
        assert!(rings[0].len() > 10);
        let holes = drill_holes("M48\nMETRIC,LZ\nT1C3.200\n%\nT1\nX5.0Y5.0\nX-1.5Y2.\nM30\n");
        assert_eq!(holes, vec![[5.0, 5.0, 3.2], [-1.5, 2.0, 3.2]]);
    }
}
