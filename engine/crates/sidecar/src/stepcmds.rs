//! STEP files: opening them (each solid a part that remembers the file it came from), meshing one
//! of them again at another fineness, and changing it the way CAD would: round holes resized,
//! rounded edges (fillets) given another radius, flat faces pushed or pulled.
//!
//! A part from a STEP file carries the recipe `{kind: "step", source, file, solid, of, fineness,
//! holes, fillets, faces, found, rounds}`: `source` names the file's bytes (the app keeps them,
//! sent once at opening as `step_source`); `holes` ({hole id: diameter}), `fillets` ({fillet id:
//! radius}) and `faces` ({face id: distance moved}) are the changes asked for; `found` and `rounds`
//! the holes and fillets in the file.
//!
//! Every change is made with exact booleans on the mesh of the file's own shape, in this order:
//! faces, fillets, holes. Each is worked out from the shape as the file has it, so changes that
//! meet (a hole through a face that moved) combine the way the booleans do, not always as CAD would.

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::f64::consts::PI;

use crate::args::{self, Args};
use crate::b64;
use crate::boolean::{self, Op, RepairOpts};
use crate::progress::{span, Step};
use crate::pyfmt::stem;
use crate::store::{Engine, Mesh, Res, P3};
use stepfile::{Beside, Corner, End, Features, Fillet, FlatFace, Hole, RoundEnd, RoundPath};

/// Mesh fineness for STEP files when none is asked for: the mesh stays within this many mm of
/// the exact surfaces, finer than any printer can show.
pub const STEP_FINENESS: f64 = 0.02;
/// A rebuilt round's arc and a rebuilt corner's ball are drawn this share of their radius inside
/// their circle: they then cross the faces they meet (by a step of a few thousandths of a
/// millimetre) rather than touching them exactly, where three surfaces touching at one point would
/// leave the booleans hair-thin slivers.
/// (Each try at a change may use another: see `step_part`.)
const SHY: f64 = 5e-4;
thread_local! {
    static SHY_NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(SHY) };
}
fn shy() -> f64 {
    SHY_NOW.with(|c| c.get())
}
/// How far a cutter reaches past the surface, into the air beyond (mm).
const PAST: f64 = 0.2;
/// How far an added piece reaches into the material it joins (mm).
const INTO: f64 = 0.05;

pub fn is_step(path: &str) -> bool {
    let p = path.to_lowercase();
    p.ends_with(".step") || p.ends_with(".stp")
}

/// A name for a file's bytes: the same bytes, the same name.
fn source_key(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}-{}", bytes.len())
}

fn fineness(a: &mut Args) -> Result<f64, String> {
    let f = a.f_or("fineness", STEP_FINENESS)?;
    if !(f.is_finite() && f > 0.0 && f <= 10.0) {
        return Err("fineness must be more than 0 and at most 10 mm".into());
    }
    Ok(f)
}

fn options(fineness: f64) -> stepfile::Options {
    stepfile::Options { linear_deflection: fineness, ..stepfile::Options::default() }
}

/// To a nanometre: the file's own 5.6999999999999895 is 5.7.
fn nm(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn trim(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn hole_json(h: &Hole) -> Value {
    let end = |e: End| match e {
        End::Open => json!({"kind": "open"}),
        End::Bottom => json!({"kind": "bottom"}),
        End::Countersink { length, diameter } => json!({"kind": "countersink", "diameter": nm(diameter), "length": nm(length)}),
        End::DrillPoint { length, tip } => {
            let r = h.diameter / 2.0 - tip / 2.0;
            json!({"kind": "drill point", "angle": nm(2.0 * r.atan2(length).to_degrees()), "length": nm(length), "tip": nm(tip)})
        }
        End::Other => json!({"kind": "other"}),
    };
    json!({
        "id": h.id.to_string(),
        "diameter": nm(h.diameter),
        "depth": nm(h.depth()),
        "through": h.through(),
        "resizable": h.resizable(),
        "ends": [end(h.ends[0]), end(h.ends[1])],
        "start": h.start,
        "end": h.end,
    })
}

fn fillet_json(f: &Fillet, all: &[Fillet]) -> Value {
    let members = all.iter().filter(|g| g.group == f.group).count();
    let corners = {
        let mut c: Vec<u64> = all.iter().filter(|g| g.group == f.group).flat_map(|g| g.ends).filter_map(|e| match e {
            RoundEnd::Corner(c) => Some(c),
            _ => None,
        }).collect();
        c.sort_unstable();
        c.dedup();
        c.len()
    };
    let kind = match (&f.path, f.variable) {
        (_, Some(_)) => "variable",
        (RoundPath::Ring { .. }, _) => "ring",
        _ => "straight",
    };
    let end = |e: RoundEnd| match e {
        RoundEnd::Flat => "flat",
        RoundEnd::Corner(_) => "corner",
        RoundEnd::Other => "other",
    };
    let mut j = json!({
        "id": f.id.to_string(),
        "group": f.group.to_string(),
        "ends": f.ends.map(end),
        "taper": matches!(f.path, RoundPath::Line { .. }) && f.ends == [RoundEnd::Flat, RoundEnd::Flat],
        "members": members,
        "corners": corners,
        "kind": kind,
        "radius": nm(f.radius),
        "convex": f.convex,
        "length": nm(f.length()),
        "resizable": f.resizable(),
        "max_radius": f.max_radius.map(nm),
    });
    if let Some((a, b)) = f.variable {
        j["variable"] = json!([nm(a), nm(b)]);
    }
    if let RoundPath::Ring { corner, .. } = &f.path {
        j["diameter"] = json!(nm(2.0 * corner.0));
    }
    if let RoundPath::Line { start, dir, length } = &f.path {
        // its ends, for a taper's [from, to]: and which way that runs, by the nearest axis
        j["from"] = json!(start.map(nm));
        j["to"] = json!(add(*start, mul(*dir, *length)).map(nm));
        let k = (0..3).max_by(|&a, &b| dir[a].abs().total_cmp(&dir[b].abs())).unwrap();
        j["toward"] = json!(format!("{}{}", if dir[k] > 0.0 { "+" } else { "-" }, ["X", "Y", "Z"][k]));
    }
    j
}

fn face_json(f: &FlatFace) -> Value {
    json!({"id": f.id.to_string(), "normal": f.normal.map(nm), "center": f.center.map(nm), "area": nm(f.area)})
}

/// A STEP file's solids, meshed from their exact surfaces. A file holding one solid names it
/// after the file (as STL does: the name inside is often in the CAD user's language, or just
/// "Part1"); an assembly keeps the names of its parts.
pub fn open_step(e: &mut Engine, a: &mut Args, path: &str, progress: &Step) -> Res {
    let file = path.rsplit(['/', '\\']).next().unwrap_or("").to_string();
    let fineness = fineness(a)?;
    let bytes = std::fs::read(path).map_err(|err| format!("{file}: {err}"))?;
    let report = |f: f64| progress(f * 0.95, Some("Meshing the exact surfaces"));
    let read = stepfile::read_step_with_progress(&bytes, &options(fineness), &report)
        .map_err(|err| format!("{file}: could not read this STEP file ({err})"))?;
    progress(0.95, Some("Finding holes and rounded edges"));
    let features = stepfile::find_all_features(&bytes).unwrap_or_default();
    let key = source_key(&bytes);
    let st = stem(path).trim().to_string();
    let n = read.solids.len();
    let mut out = Vec::new();
    for (i, s) in read.solids.into_iter().enumerate() {
        let name = match (n, s.name.as_deref().map(str::trim)) {
            (1, _) => st.clone(),
            (_, Some(own)) if !own.is_empty() => own.to_string(),
            _ => format!("{st} {}", i + 1),
        };
        let f = features.get(i).cloned().unwrap_or_default();
        let mut o = e.store(Mesh::new(s.positions, s.triangles, name));
        o.insert("recipe".into(), recipe(&key, &file, i, Some(n), fineness, [Map::new(), Map::new(), Map::new()], &f));
        out.push(Value::Object(o));
    }
    if let Some(Value::Object(first)) = out.first_mut() {
        first.insert("step_source".into(), json!({"key": key, "data": b64::encode(&bytes)}));
    }
    Ok(Value::Array(out))
}

/// The recipe of a STEP part; `asked` is the holes, fillets and faces changes.
fn recipe(key: &str, file: &str, solid: usize, of: Option<usize>, fineness: f64, asked: [Map<String, Value>; 3], f: &Features) -> Value {
    let [holes, fillets, faces] = asked;
    let mut r = json!({
        "kind": "step", "source": key, "file": file, "solid": solid, "fineness": fineness,
        "holes": holes, "fillets": fillets, "faces": faces,
        "found": f.holes.iter().map(hole_json).collect::<Vec<_>>(),
        "rounds": f.fillets.iter().map(|r| fillet_json(r, &f.fillets)).collect::<Vec<_>>(),
    });
    if let Some(n) = of {
        r["of"] = json!(n);
    }
    r
}

/// The STEP file's bytes, solid, file name and features from a request (`source`, `solid`,
/// `file`).
fn source(a: &mut Args) -> Result<(Vec<u8>, usize, String, Features), String> {
    let bytes = b64::decode(&a.s("source")?)?;
    let solid = usize::try_from(a.i("solid")?).map_err(|_| "solid must be 0 or more".to_string())?;
    let file = a.s_or("file", "the STEP file");
    let features = stepfile::find_features(&bytes, solid).map_err(|err| format!("{file}: {err}"))?;
    Ok((bytes, solid, file, features))
}

fn changes(a: &mut Args, key: &str) -> Result<Map<String, Value>, String> {
    match a.take(key) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(format!("{key} must be an object: {{id: value}}")),
    }
}

type Job<'a> = Box<dyn Fn(Mesh, &Step) -> Result<Mesh, String> + 'a>;

/// One solid of a STEP file meshed again and changed: `source` (the file's bytes, base64),
/// `solid`, `fineness`, `holes` ({hole id: diameter}), `fillets` ({fillet id: radius}), `faces`
/// ({flat face id: mm to move it out, negative in}), `file` and `name`.
pub fn step_part(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let fineness = fineness(a)?;
    let (bytes, solid, file, features) = source(a)?;
    let asked = [changes(a, "holes")?, changes(a, "fillets")?, changes(a, "faces")?];
    let stretch = a.b_or("stretch", true);
    let name = a.s_or("name", stem(&file).trim());
    // Exact booleans written back as ordinary numbers can, at an unlucky size, leave a few
    // hair-thin triangles crossing where pieces meet at a grazing angle. Such accidents hang on
    // exact positions: meshed a few percent finer or coarser (invisibly so), they go. The fineness
    // asked for is the one remembered.
    let mut first: Option<(Mesh, Value, [Map<String, Value>; 3])> = None;
    // (and the hair a rebuilt round keeps off its faces, which decides where slivers could form)
    for (k, (factor, hair)) in [(1.0, SHY), (1.0, 4.0 * SHY), (0.93, 8.0 * SHY), (1.07, 12.0 * SHY)].into_iter().enumerate() {
        SHY_NOW.with(|c| c.set(hair));
        let said = |f: f64, d: Option<&str>| {
            let retry = if k > 0 { format!("Try {} of 4 · ", k + 1) } else { String::new() };
            progress(f, Some(&format!("{retry}{}", d.unwrap_or(""))))
        };
        let tried = step_try(fineness * factor, &bytes, solid, &file, &features, &asked, stretch, &name, &said);
        match tried {
            Ok((mesh, h, kept)) if h["valid"] == json!(true) => {
                first = Some((mesh, h, kept));
                break;
            }
            Ok(got) => {
                first.get_or_insert(got);
            }
            // asked for something that cannot be: no retry helps (a boolean that failed might)
            Err(e) if k == 0 && !e.contains("could not be made") && !e.contains("could not be repaired") => return Err(e),
            Err(e) if first.is_none() && k == 3 => return Err(e),
            Err(_) => {}
        }
    }
    SHY_NOW.with(|c| c.set(SHY));
    let (mesh, h, kept) = first.ok_or("the change could not be made")?;
    let mut o = e.store(mesh);
    o.insert("health".into(), h);
    let mut r = recipe(&source_key(&bytes), &file, solid, None, fineness, kept, &features);
    r["stretch"] = json!(stretch);
    o.insert("recipe".into(), r);
    Ok(Value::Object(o))
}

/// One try at a STEP part's changes, at `fineness`: the mesh, its health and the changes as kept.
#[allow(clippy::too_many_arguments)]
fn step_try(fineness: f64, bytes: &[u8], solid: usize, file: &str, features: &Features, asked: &[Map<String, Value>; 3], stretch: bool, name: &str, progress: &Step) -> Result<(Mesh, Value, [Map<String, Value>; 3]), String> {
    let (file, name) = (file.to_string(), name.to_string());
    let mesh_step = span(progress, 0.0, 0.5, "");
    let report = |f: f64| mesh_step(f, Some("Meshing the exact surfaces"));
    let s = stepfile::read_step_solid(bytes, &options(fineness), solid, &report)
        .map_err(|err| format!("{file}: could not read this STEP file ({err})"))?;
    let number = |what: &str, id: &str, v: &Value| args::float(v).map_err(|_| format!("{what} {id}: give a number"));
    // what to do, all of it checked before any of it is done
    let mut jobs: Vec<(String, Job)> = Vec::new();
    let mut kept = [Map::new(), Map::new(), Map::new()];
    let patches = patches_of(&s.triangles, &s.faces);
    for (id, v) in &asked[2] {
        let d = number("face", id, v)?;
        let f = features.faces.iter().find(|f| f.id.to_string() == *id).ok_or(format!("no flat face {id} in this part"))?;
        kept[2].insert(id.clone(), json!(d));
        if d.abs() < 1e-9 {
            continue;
        }
        let patch = patches.get(&f.id).ok_or(format!("face {id} has no triangles"))?;
        let (prism, holes) = if stretch {
            // as CAD does: the faces beside it are extended or cut back, rounds along it move with
            // it, and its holes carry on through what it gains
            stretch_region(&s.positions, &patches, f, &features, d).map_err(|why| {
                format!("this face cannot stretch the faces beside it ({why}); move it without stretching them instead")
            })?
        } else {
            // its outline swept: pushed in, the whole slab under it goes (its holes are air already);
            // pulled out, its holes go up through the new material
            let patch = if d < 0.0 { fill_holes(&s.positions, patch, f.normal) } else { patch.clone() };
            (face_prism(&s.positions, &patch, f.normal, d), Vec::new())
        };
        let op = if d > 0.0 { Op::Union } else { Op::Subtract };
        let label = format!("Face {} {} mm", if d > 0.0 { "out" } else { "in" }, trim(d.abs()));
        jobs.push((label, Box::new(move |m, step| {
            let n = holes.len() as f64 + 1.0;
            let mut out = run(m, prism.clone(), op, &|v: f64, t: Option<&str>| step(v / n, t))?;
            for (k, hole) in holes.iter().enumerate() {
                let s = |v: f64, t: Option<&str>| step((k as f64 + 1.0 + v) / n, t);
                out = run(out, hole.clone(), Op::Subtract, &s).map_err(|e| format!("carrying a hole on: {e}"))?;
            }
            Ok(out)
        })));
    }
    // rounds: each its own radius (or, straight between flat ends, a taper from one to another);
    // rounds meeting at rounded corners are rebuilt together, their corners with them
    let mut laws: HashMap<u64, Law> = HashMap::new();
    for (id, v) in &asked[1] {
        let f = features.fillets.iter().find(|f| f.id.to_string() == *id).ok_or(format!("no rounded edge {id} in this part"))?;
        let law = match v {
            Value::Array(a) if a.len() == 2 => {
                let (x, y) = (args::float(&a[0])?, args::float(&a[1])?);
                if (x - y).abs() < 1e-12 { Law::Const(x) } else { Law::Taper(x, y) }
            }
            v => Law::Const(number("rounded edge", id, v)?),
        };
        let what = format!("the R{} rounded edge", trim(f.radius));
        if !law.values().iter().all(|r| r.is_finite() && *r >= 0.0) {
            return Err(format!("{what}: the radius must be 0 mm or more"));
        }
        if let Law::Taper(..) = law {
            if !matches!(f.path, RoundPath::Line { .. }) || f.ends != [RoundEnd::Flat, RoundEnd::Flat] {
                return Err(format!("{what} can only taper when it runs straight from one flat end to another"));
            }
        }
        let max = f.max_radius.ok_or(format!("{what} cannot be resized: {}", why_not(f, &[f])))?;
        if law.largest() > max {
            return Err(format!("{what} can be at most R{} here (its faces end there)", trim(max)));
        }
        kept[1].insert(id.clone(), law.json());
        laws.insert(f.id, law);
    }
    let mut groups: Vec<u64> = laws.keys().filter_map(|id| features.fillets.iter().find(|f| f.id == *id)).map(|f| f.group).collect();
    groups.sort_unstable();
    groups.dedup();
    for group in groups {
        let members: Vec<&Fillet> = features.fillets.iter().filter(|f| f.group == group).collect();
        let set: Vec<Law> = members.iter().map(|f| laws.get(&f.id).copied().unwrap_or(Law::Const(f.radius))).collect();
        let unchanged = members.iter().zip(&set).all(|(f, l)| f.variable.is_none() && *l == Law::Const(f.radius));
        if unchanged {
            continue;
        }
        if let Some(f) = members.iter().find(|f| f.max_radius.is_none()) {
            return Err(format!("the R{} rounded edge cannot be resized: {}", trim(f.radius), why_not(f, &members)));
        }
        let corners: Vec<&Corner> = features.corners.iter().filter(|c| members.iter().any(|m| m.ends.contains(&RoundEnd::Corner(c.id)))).collect();
        let label = if members.len() > 1 { format!("{} rounded edges meeting at {} corners", members.len(), corners.len()) } else { format!("Rounded edge R{}", trim(members[0].radius)) };
        let faces: Vec<(P3, P3)> = members
            .iter()
            .flat_map(|f| f.faces)
            .filter_map(|id| features.faces.iter().find(|g| g.id == id))
            .map(|g| (g.normal, g.center))
            .collect();
        jobs.push((label, Box::new(move |m, step| {
            match (&members[..], &set[..]) {
                ([f], [law]) if matches!(f.path, RoundPath::Line { .. }) && f.ends == [RoundEnd::Flat, RoundEnd::Flat] => {
                    resize_straight(m, f, *law, &faces, fineness, step)
                }
                _ => resize_rounds(m, &members, &corners, &set, fineness, step),
            }
        })));
    }
    for (id, v) in &asked[0] {
        let d = number("hole", id, v)?;
        let h = features.holes.iter().find(|h| h.id.to_string() == *id).ok_or(format!("no hole {id} in this part"))?;
        if !(d.is_finite() && d >= 0.0) {
            return Err(format!("hole {id}: the diameter must be 0 mm or more"));
        }
        kept[0].insert(id.clone(), json!(d));
        if (d - h.diameter).abs() < 1e-6 {
            continue;
        }
        if !h.resizable() {
            return Err(format!("the Ø{} hole cannot be resized: an end of it is not something 3DTools can rebuild", trim(h.diameter)));
        }
        let label = format!("Hole Ø{} to Ø{}", trim(h.diameter), trim(d));
        jobs.push((label, Box::new(move |m, step| resize_hole(m, h, d, fineness, step))));
    }
    let mut mesh = Mesh::new(s.positions.clone(), s.triangles.clone(), name.clone());
    let n = jobs.len();
    for (k, (label, job)) in jobs.iter().enumerate() {
        let step = span(progress, 0.5 + 0.5 * k as f64 / n as f64, 0.5 + 0.5 * (k + 1) as f64 / n as f64, "");
        let prefix = format!("{} of {n} · {label}", k + 1);
        let say = |f: f64, d: Option<&str>| step(f, Some(&match d { Some(d) => format!("{prefix} · {d}"), None => prefix.clone() }));
        mesh = job(mesh, &say)?;
    }
    mesh.name = name; // the booleans name their result after nothing
    // Where changes meet at a shallow angle (a hole through a countersink, a round beside a face
    // that moved), the exact result written back as ordinary numbers can leave hair-thin slivers
    // crossing: the engine's own repair tidies them, kept when it gives a valid solid.
    // Where three surfaces touch at a point (a round's tangent line meeting another's, or a corner
    // ball, on a face), the booleans leave hair-thin slivers there: welding corners closer than a
    // few thousandths of a millimetre (well under the fineness) closes them.
    // judged as it will be kept: the store moves a mesh to be centred on the origin, and at a
    // hair-thin spot that rounding alone can make two triangles cross
    let judge = |m: &Mesh| crate::store::health(&centred(m), None);
    let mut h = judge(&mesh);
    if n > 0 && h["valid"] != json!(true) {
        progress(0.99, Some("Tidying where the changes meet"));
        for weld in [None, Some(0.001f64.min(fineness / 4.0)), Some((fineness / 4.0).min(0.004))] {
            let mut opts = RepairOpts::default();
            opts.settings.weld = weld;
            let (fixed, _) = boolean::repair_mesh(&mesh, &opts, &|_| {});
            let fixed_health = judge(&fixed);
            if !fixed.f.is_empty() && fixed_health["valid"] == json!(true) {
                mesh = Mesh::new(fixed.v, fixed.f, mesh.name.clone());
                h = fixed_health;
                break;
            }
        }
        if h["valid"] != json!(true) {
            // the slivers collapsed away: edges merged wherever that moves the surface by no more
            // than a thousandth of a millimetre (flat faces lose spare triangles too)
            let (v, f, _) = simplify::simplify(&mesh.v, &mesh.f, 4, Some(0.001f64.min(fineness / 20.0)), &mut |_| {});
            let small = Mesh::new(v, f, mesh.name.clone());
            let small_health = judge(&small);
            if !small.f.is_empty() && small_health["valid"] == json!(true) {
                mesh = small;
                h = small_health;
            }
        }
    }
    Ok((mesh, h, kept))
}

/// The flat face of a STEP part at `point` (on it, `normal` its outward normal, both in the file's
/// coordinates), allowing for faces already moved (`faces`: {id: mm}).
pub fn step_face_at(a: &mut Args) -> Res {
    let (_, _, _, features) = source(a)?;
    let p = crate::commands::p3(&a.value("point")?)?;
    let n = crate::commands::p3(&a.value("normal")?)?;
    let moved = changes(a, "faces")?;
    let offset = |f: &FlatFace| moved.get(&f.id.to_string()).and_then(|v| args::float(v).ok()).unwrap_or(0.0);
    let hit = features.faces.iter().filter(|f| dot(f.normal, n) > 0.99).find(|f| f.contains(sub(p, mul(f.normal, offset(f))), 0.05));
    match hit {
        Some(f) => Ok(face_json(f)),
        None => Err("that is not a flat face of this part (only flat faces can be pushed or pulled)".into()),
    }
}

/// Every flat face of a STEP part, largest first.
pub fn step_faces(a: &mut Args) -> Res {
    let (_, _, _, features) = source(a)?;
    let mut faces = features.faces;
    faces.sort_by(|a, b| b.area.total_cmp(&a.area));
    Ok(Value::Array(faces.iter().map(face_json).collect()))
}

fn run(m: Mesh, other: Mesh, op: Op, step: &Step) -> Result<Mesh, String> {
    Ok(boolean::boolean(&[m], &[other], op, "", step, (true, true), &RepairOpts::default())?.0)
}

// --- flat faces --------------------------------------------------------------------------------

/// The triangles of each face.
fn patches_of(tris: &[[u32; 3]], faces: &[u64]) -> HashMap<u64, Vec<[u32; 3]>> {
    let mut out: HashMap<u64, Vec<[u32; 3]>> = HashMap::new();
    for (t, f) in tris.iter().zip(faces) {
        out.entry(*f).or_default().push(*t);
    }
    out
}

/// `patch` with its holes filled: each inner outline capped with triangles (facing the same way).
fn fill_holes(v: &[P3], patch: &[[u32; 3]], n: P3) -> Vec<[u32; 3]> {
    let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
    for t in patch {
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((x, y)).or_default() += 1;
        }
    }
    let mut next: HashMap<u32, u32> = HashMap::new();
    for &(x, y) in edges.keys() {
        if !edges.contains_key(&(y, x)) {
            next.insert(x, y);
        }
    }
    let (ax, ay) = stepfile::plane_axes(n);
    let flat2 = |i: u32| [dot(v[i as usize], ax), dot(v[i as usize], ay)];
    let area = |l: &[u32]| (0..l.len()).map(|k| {
        let (p, q) = (flat2(l[k]), flat2(l[(k + 1) % l.len()]));
        p[0] * q[1] - q[0] * p[1]
    }).sum::<f64>() / 2.0;
    // the outlines, followed round
    let mut loops: Vec<Vec<u32>> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for s in starts {
        if seen.contains(&s) {
            continue;
        }
        let mut l = vec![s];
        seen.insert(s);
        let mut at = next[&s];
        while at != s && l.len() <= next.len() {
            if !seen.insert(at) {
                break;
            }
            l.push(at);
            match next.get(&at) {
                Some(&n) => at = n,
                None => break,
            }
        }
        if at == s && l.len() >= 3 {
            loops.push(l);
        }
    }
    let mut out = patch.to_vec();
    let Some(outer) = (0..loops.len()).max_by(|&a, &b| area(&loops[a]).abs().total_cmp(&area(&loops[b]).abs())) else { return out };
    for (k, l) in loops.iter().enumerate() {
        if k == outer {
            continue;
        }
        // a hole's outline runs clockwise round the face; its cap runs the other way
        let mut ring: Vec<u32> = l.clone();
        if area(&ring) < 0.0 {
            ring.reverse();
        }
        let pts: Vec<[f64; 2]> = ring.iter().map(|&i| flat2(i)).collect();
        if let Ok(tris) = flat::triangulate(&[pts]) {
            out.extend(tris.iter().map(|t| t.map(|i| ring[i as usize])));
        }
    }
    out
}

/// The face's own triangles swept along its normal: out by `d` (from just inside the material,
/// to join it) or in by -`d` (to just outside, to cut cleanly).
fn face_prism(v: &[P3], patch: &[[u32; 3]], n: P3, d: f64) -> Mesh {
    let (lo, hi) = if d > 0.0 { (-INTO, d) } else { (d, PAST) };
    let mut index: HashMap<u32, u32> = HashMap::new();
    let mut pts: Vec<P3> = Vec::new();
    for t in patch {
        for &i in t {
            index.entry(i).or_insert_with(|| {
                pts.push(v[i as usize]);
                (pts.len() - 1) as u32
            });
        }
    }
    let k = pts.len() as u32;
    let mut out_v: Vec<P3> = pts.iter().map(|&p| add(p, mul(n, lo))).collect();
    out_v.extend(pts.iter().map(|&p| add(p, mul(n, hi))));
    let mut f = Vec::new();
    let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
    for t in patch {
        let [a, b, c] = t.map(|i| index[&i]);
        f.push([a + k, b + k, c + k]); // the far side, facing out as the face did
        f.push([a, c, b]); // the near side, turned round
        for (x, y) in [(a, b), (b, c), (c, a)] {
            *edges.entry((x, y)).or_default() += 1;
        }
    }
    // walls along the outline: edges the face uses one way only
    let mut outline: Vec<(u32, u32)> = edges.keys().copied().filter(|&(x, y)| !edges.contains_key(&(y, x))).collect();
    outline.sort_unstable();
    for (x, y) in outline {
        f.push([x, y, y + k]);
        f.push([x, y + k, x + k]);
    }
    outward(Mesh::new(out_v, f, ""))
}

/// The solid between face `face` (with the rounds along it) where it is and where it goes, `d`
/// along its normal, the faces beside it extended or cut back (as CAD moves a face): a flat face
/// beside it stays where it is and the edge slides along it; a cylinder or cone square to it, along
/// The solid between face `face` (with the rounds along it) where it is and where it goes, `d`
/// along its normal, the faces beside it extended or cut back (as CAD moves a face): a flat face
/// beside it stays where it is and the edge slides along it; a wall square to it (a cylinder, a
/// rounded edge running across, any surface whose lines run along the move) is extended or cut
/// back along itself, as is a cone; a round along the face moves with it. Its holes (walls round
/// air, whole or cutting into its edge) are left out of it: the face is moved as if they were not
/// there, and when it is pulled out each hole comes back as a solid to cut on through the new
/// material (the second part of the answer).
fn stretch_region(v: &[P3], patches: &HashMap<u64, Vec<[u32; 3]>>, face: &FlatFace, features: &Features, d: f64) -> Result<(Mesh, Vec<Mesh>), String> {
    let n = face.normal;
    let (ax, ay) = stepfile::plane_axes(n);
    let flat2 = |q: P3| [dot(q, ax), dot(q, ay)];
    // the rounds along it move with it: each must run square to the move
    let mut moving = vec![face.id];
    for (_, b) in &face.beside {
        if let Beside::Round { id: rid } = b {
            let f = features.fillets.iter().find(|f| f.id == *rid).ok_or("a rounded edge beside it was not understood")?;
            if !f.faces.contains(&face.id) {
                continue; // it ends at the face rather than running along it: it stretches
            }
            let square = match &f.path {
                RoundPath::Line { dir, .. } => dot(*dir, n).abs() < 1e-6 && {
                    let other = if f.faces[0] == face.id { f.faces[1] } else { f.faces[0] };
                    features.faces.iter().find(|g| g.id == other).is_none_or(|g| dot(g.normal, n).abs() < 1e-6)
                },
                RoundPath::Ring { axis, .. } => norm(cross(*axis, n)) < 1e-6,
            };
            if !square {
                return Err("a rounded edge beside it does not run square to the move".into());
            }
            moving.push(*rid);
        }
    }
    let flat_patch = patches.get(&face.id).ok_or("it has no triangles")?;
    let mut round_tris: Vec<[u32; 3]> = Vec::new();
    for id in &moving[1..] {
        round_tris.extend(patches.get(id).ok_or("a rounded edge beside it has no triangles")?.iter().copied());
    }
    let on_round: std::collections::HashSet<u32> = round_tris.iter().flatten().copied().collect();
    // which faces each point belongs to (from the mesh: the faces whose triangles use it)
    let mut faces_at: HashMap<u32, Vec<u64>> = HashMap::new();
    for (id, tris) in patches {
        for &i in tris.iter().flatten() {
            let list = faces_at.entry(i).or_default();
            if !list.contains(id) {
                list.push(*id);
            }
        }
    }
    // what each face beside it is, as the face moves
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Plane(P3),
        Wall,
        Cone(P3),
    }
    let tri_normal = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| v[i as usize]);
        cross(sub(b, a), sub(c, a))
    };
    let kind_of = |id: u64| -> Result<Option<Kind>, String> {
        let beside = face.beside.iter().find(|(g, _)| *g == id).map(|(_, b)| b);
        let Some(beside) = beside else { return Ok(None) }; // touching only at a corner
        Ok(Some(match beside {
            Beside::Plane { normal, .. } => Kind::Plane(*normal),
            Beside::Axial { apex: None, .. } => Kind::Wall,
            Beside::Axial { apex: Some(a), .. } => Kind::Cone(*a),
            Beside::Wall => Kind::Wall,
            // a round ending at the face: straight along the move, it is a wall
            Beside::Round { id: rid } if features.fillets.iter().any(|f| f.id == *rid && matches!(f.path, RoundPath::Line { dir, .. } if norm(cross(dir, n)) < 1e-6)) => Kind::Wall,
            Beside::Round { .. } => return Err("a rounded edge beside it neither runs along it nor straight along the move".into()),
            _ => return Err("something curved beside it is neither a cylinder, cone or wall along the move nor a rounded edge".into()),
        }))
    };
    // a wall or cone round air (a hole) rather than round material: its outward normals point in
    // towards the middle of its outline
    let is_hole = |id: u64| -> bool {
        let Some(tris) = patches.get(&id) else { return false };
        let pts: Vec<[f64; 2]> = tris.iter().flatten().map(|&i| flat2(v[i as usize])).collect();
        let mid = pts.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / pts.len() as f64, a[1] + p[1] / pts.len() as f64]);
        let toward: f64 = tris
            .iter()
            .map(|t| {
                let m = tri_normal(t);
                let c = t.iter().fold([0.0, 0.0], |a, &i| {
                    let q = flat2(v[i as usize]);
                    [a[0] + q[0] / 3.0, a[1] + q[1] / 3.0]
                });
                (mid[0] - c[0]) * dot(m, ax) + (mid[1] - c[1]) * dot(m, ay)
            })
            .sum();
        toward > 0.0
    };
    let mut kinds: HashMap<u64, (Kind, bool)> = HashMap::new();
    for &(id, _) in &face.beside {
        if moving.contains(&id) {
            continue;
        }
        if let Some(k) = kind_of(id)? {
            let hole = matches!(k, Kind::Wall | Kind::Cone(_)) && is_hole(id);
            kinds.insert(id, (k, hole));
        }
    }
    let all_walls: Vec<[u32; 3]> = kinds
        .iter()
        .filter(|(_, (k, hole))| *k == Kind::Wall && !hole)
        .flat_map(|(id, _)| patches.get(id).into_iter().flatten().copied())
        .collect();
    // the walls' outline, seen along the move, as points on the face's plane (more points for it:
    // where a slanted face meets a wall, the moved face may take in a stretch of wall that had none)
    let level = dot(face.center, n);
    let mut vv: Vec<P3> = v.to_vec();
    let mut wall_points: Vec<u32> = Vec::new();
    {
        let mut seen: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
        for (id, (k, hole)) in &kinds {
            if *k != Kind::Wall || *hole {
                continue;
            }
            for &i in patches[id].iter().flatten() {
                let q = v[i as usize];
                let q = sub(q, mul(n, dot(q, n) - level));
                let f = flat2(q);
                if seen.insert(((f[0] * 1e6).round() as i64, (f[1] * 1e6).round() as i64)) {
                    faces_at.insert(vv.len() as u32, vec![*id]);
                    wall_points.push(vv.len() as u32);
                    vv.push(q);
                }
            }
        }
    }
    let v: &[P3] = &vv;
    // a point is on a hole only if everything beside it there (other than the face) is a hole
    let beside_at = |i: u32| -> Vec<(u64, Kind, bool)> {
        faces_at
            .get(&i)
            .into_iter()
            .flatten()
            .filter(|g| !moving.contains(g))
            .filter_map(|g| kinds.get(g).map(|&(k, h)| (*g, k, h)))
            .collect()
    };
    let on_hole = |i: u32| {
        let b = beside_at(i);
        !b.is_empty() && b.iter().all(|x| x.2)
    };
    // where each point goes when the face has moved `dist` (its holes ignored)
    let place = |i: u32, dist: f64| -> Result<P3, String> {
        let p = v[i as usize];
        if on_round.contains(&i) {
            return Ok(add(p, mul(n, dist)));
        }
        let b: Vec<(u64, Kind, bool)> = beside_at(i).into_iter().filter(|x| !x.2).collect();
        if b.is_empty() {
            return Ok(add(p, mul(n, dist))); // inside the face, or on a hole
        }
        let slanted: Vec<P3> = b.iter().filter_map(|x| match x.1 {
            Kind::Plane(m) if dot(m, n).abs() > 1e-9 => Some(m),
            _ => None,
        }).collect();
        let walls: Vec<u64> = b.iter().filter(|x| x.1 == Kind::Wall).map(|x| x.0).collect();
        let cone = b.iter().find_map(|x| match x.1 {
            Kind::Cone(a) => Some(a),
            _ => None,
        });
        if let Some(a) = cone {
            if !slanted.is_empty() {
                return Err("a slanted face and a cone meet beside it".into());
            }
            let g = unit(sub(p, a));
            let lift = dot(g, n);
            if lift.abs() < 1e-9 {
                return Err("a cone beside it lies flat against it".into());
            }
            return Ok(add(p, mul(g, dist / lift)));
        }
        if slanted.len() >= 2 {
            let (m1, m2) = (slanted[0], slanted[1]);
            return stretch_solve([(n, dot(n, p) + dist), (m1, dot(m1, p)), (m2, dot(m2, p))]).ok_or_else(|| "two faces beside a corner of it meet badly".into());
        }
        if let [m] = slanted[..] {
            if !walls.is_empty() {
                // where the slanted face meets the wall at the new height: along the line both
                // planes leave in the moved face's plane, to the wall's outline (any wall beside
                // the face: a cylinder may come in pieces, and the corner cross from one to another)
                return on_wall(v, &all_walls, p, m, n, dist, (ax, ay));
            }
            return slide(p, m, n, dist);
        }
        Ok(add(p, mul(n, dist))) // walls square to it
    };
    // the face's outlines, holes left out: points on a hole dropped (an outline wholly round a
    // hole goes; one cutting into a hole runs straight across it)
    let mut loops: Vec<Vec<u32>> = face_loops(flat_patch)?
        .into_iter()
        .map(|l| l.into_iter().filter(|&i| !on_hole(i)).collect::<Vec<u32>>())
        .filter(|l| l.len() >= 3)
        .collect();
    // where a slanted face meets a wall, the corner runs along the wall: the wall the slanted face
    // cuts off at the new height leaves the outline, and the wall it uncovers comes in
    for &(id, ref b) in &face.beside {
        let Beside::Plane { normal: m, point } = b else { continue };
        if dot(*m, n).abs() < 1e-9 || kinds.get(&id).is_none_or(|k| k.1) {
            continue;
        }
        let o = dot(*m, *point);
        let outside = |q: P3| dot(*m, q) > o + 1e-9;
        let wall_only = |i: u32| {
            let b = beside_at(i);
            !on_round.contains(&i) && !b.is_empty() && b.iter().all(|x| x.1 == Kind::Wall && !x.2)
        };
        let corner = |i: u32| {
            let b = beside_at(i);
            b.iter().any(|x| x.0 == id) && b.iter().any(|x| x.1 == Kind::Wall && !x.2)
        };
        let corners: Vec<u32> = loops.iter().flatten().copied().filter(|&i| corner(i)).collect();
        if corners.is_empty() {
            continue;
        }
        let moved: Vec<P3> = corners.iter().map(|&c| place(c, d)).collect::<Result<_, _>>()?;
        // the wall it uncovers, each point to the nearest corner
        let mut gained: HashMap<u32, Vec<(f64, u32)>> = HashMap::new();
        for &w in &wall_points {
            let q = v[w as usize];
            if outside(q) && !outside(add(q, mul(n, d))) {
                let (k, dist) = moved.iter().enumerate().map(|(k, c)| (k, norm(sub(sub(*c, mul(n, d)), q)))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                gained.entry(corners[k]).or_default().push((dist, w));
            }
        }
        for l in loops.iter_mut() {
            l.retain(|&i| !(wall_only(i) && outside(add(v[i as usize], mul(n, d)))));
            let mut out: Vec<u32> = Vec::with_capacity(l.len());
            for k in 0..l.len() {
                let (i, next, prev) = (l[k], l[(k + 1) % l.len()], l[(k + l.len() - 1) % l.len()]);
                let mut add_here = gained.get(&i).cloned().unwrap_or_default();
                add_here.sort_by(|a, b| a.0.total_cmp(&b.0));
                // on the wall's side of the corner: after it if the wall comes next, before it if before
                if !add_here.is_empty() && wall_only(prev) && !wall_only(next) {
                    out.extend(add_here.iter().rev().map(|x| x.1));
                    out.push(i);
                } else if !add_here.is_empty() && wall_only(next) {
                    out.push(i);
                    out.extend(add_here.iter().map(|x| x.1));
                } else {
                    out.push(i);
                }
            }
            *l = out;
        }
    }
    let loops = loops;
    let used: Vec<u32> = {
        let mut u: Vec<u32> = loops.iter().flatten().chain(round_tris.iter().flatten()).copied().collect();
        u.sort_unstable();
        u.dedup();
        u
    };
    let layer = |dist: f64| -> Result<HashMap<u32, P3>, String> { used.iter().map(|&i| Ok((i, place(i, dist)?))).collect() };
    let fill = |pos: &HashMap<u32, P3>| -> Result<Vec<[u32; 3]>, String> {
        let f2 = |i: u32| flat2(pos[&i]);
        let area = |l: &[u32]| (0..l.len()).map(|k| {
            let (p, q) = (f2(l[k]), f2(l[(k + 1) % l.len()]));
            p[0] * q[1] - q[0] * p[1]
        }).sum::<f64>() / 2.0;
        let outer = (0..loops.len()).max_by(|&a, &b| area(&loops[a]).abs().total_cmp(&area(&loops[b]).abs())).ok_or("it has no outline")?;
        let mut rings: Vec<Vec<u32>> = vec![loops[outer].clone()];
        rings.extend(loops.iter().enumerate().filter(|(k, _)| *k != outer).map(|(_, l)| l.clone()));
        for (k, ring) in rings.iter_mut().enumerate() {
            if (k == 0) != (area(ring) > 0.0) {
                ring.reverse();
            }
            if area(ring).abs() < 1e-12 {
                return Err("the face would shrink to nothing".into());
            }
        }
        let pts: Vec<Vec<[f64; 2]>> = rings.iter().map(|l| l.iter().map(|&i| f2(i)).collect()).collect();
        if outlines_cross(&pts) {
            return Err("moved that far, its edges would run into each other".into());
        }
        let order: Vec<u32> = rings.iter().flatten().copied().collect();
        let tris = flat::triangulate(&pts).map_err(|e| format!("the moved face could not be filled ({e})"))?;
        Ok(tris.iter().map(|t| t.map(|i| order[i as usize])).collect())
    };
    // walls: along the face's outlines (not where it meets a round moving with it) and the rounds'
    // own outer edges
    let round_edges: std::collections::HashSet<(u32, u32)> = round_tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
    let mut walls: Vec<(u32, u32)> = Vec::new();
    for l in &loops {
        for k in 0..l.len() {
            let (a, b) = (l[k], l[(k + 1) % l.len()]);
            if !round_edges.contains(&(b, a)) {
                walls.push((a, b));
            }
        }
    }
    let flat_edges: std::collections::HashSet<(u32, u32)> = flat_patch.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
    for &(a, b) in &round_edges {
        if !round_edges.contains(&(b, a)) && !flat_edges.contains(&(b, a)) {
            walls.push((a, b));
        }
    }
    // the region: a little on the far side of where the face is (out into the air when pushed in,
    // into the material when pulled out, so no surface lies on another), where it goes, and walls
    let near = if d < 0.0 { PAST } else { -INTO };
    let (p0, p1) = (layer(near)?, layer(d)?);
    let (c0, c1) = (fill(&p0)?, fill(&p1)?);
    let index: HashMap<u32, u32> = used.iter().enumerate().map(|(k, &i)| (i, k as u32)).collect();
    let k = used.len() as u32;
    let mut out_v: Vec<P3> = used.iter().map(|&i| p0[&i]).collect();
    out_v.extend(used.iter().map(|&i| p1[&i]));
    let mut f: Vec<[u32; 3]> = Vec::new();
    for t in round_tris.iter().chain(&c0) {
        let [a, b, c] = t.map(|i| index[&i]);
        f.push([a, c, b]);
    }
    for t in round_tris.iter().chain(&c1) {
        f.push(t.map(|i| index[&i] + k));
    }
    for &(x, y) in &walls {
        let (a, b) = (index[&x], index[&y]);
        f.push([a, b, b + k]);
        f.push([a, b + k, a + k]);
    }
    let region = outward(compact(Mesh::new(out_v, f, "")));
    // pulled out, each hole carries on through what the face gains: its outline (projected along
    // the move: a hole cutting into the edge counts whole) swept from just under the face to past
    // where it goes
    let mut holes = Vec::new();
    if d > 0.0 {
        let hole_faces: Vec<u64> = kinds.iter().filter(|(_, (_, h))| *h).map(|(&id, _)| id).collect();
        // walls of one hole share edges
        let mut groups: Vec<Vec<u64>> = Vec::new();
        for id in hole_faces {
            let pts: std::collections::HashSet<u32> = patches[&id].iter().flatten().copied().collect();
            match groups.iter_mut().find(|g| g.iter().any(|o| patches[o].iter().flatten().any(|i| pts.contains(i)))) {
                Some(g) => g.push(id),
                None => groups.push(vec![id]),
            }
        }
        for g in groups {
            let cone = g.iter().find_map(|id| match kinds[id].0 {
                Kind::Cone(a) => Some(a),
                _ => None,
            });
            let base = dot(face.center, n);
            let pts: Vec<P3> = g.iter().flat_map(|id| patches[id].iter().flatten().map(|&i| v[i as usize])).collect();
            // a cone's outline where it meets the face; a wall's, all of it
            let ring: Vec<P3> = match cone {
                Some(_) => pts.into_iter().filter(|q| (dot(*q, n) - base).abs() < 1e-6).collect(),
                None => pts.into_iter().map(|q| sub(q, mul(n, dot(q, n) - base))).collect(),
            };
            let hull = hull2(&ring.iter().map(|&q| flat2(q)).collect::<Vec<_>>());
            if hull.len() < 3 {
                continue;
            }
            let at = |q: P3, dist: f64| match cone {
                Some(a) => {
                    let g = unit(sub(q, a));
                    add(q, mul(g, dist / dot(g, n)))
                }
                None => add(q, mul(n, dist)),
            };
            let bottom: Vec<P3> = hull.iter().map(|&i| at(ring[i], -2.0 * INTO)).collect();
            let top: Vec<P3> = hull.iter().map(|&i| at(ring[i], d + PAST)).collect();
            holes.push(ring_prism(&bottom, &top));
        }
    }
    Ok((region, holes))
}

/// Where a slanted face beside a moving face meets a wall at the face's new height: the point on
/// the line the slanted plane (normal `m`, through `p`) leaves in the moved face's plane (`n`,
/// `dist` on) where it crosses the wall's outline (its triangles' sides, seen along the move),
/// nearest `p`.
fn on_wall(v: &[P3], wall: &[[u32; 3]], p: P3, m: P3, n: P3, dist: f64, (ax, ay): (P3, P3)) -> Result<P3, String> {
    let flat2 = |q: P3| [dot(q, ax), dot(q, ay)];
    // the line in the moved face's plane: through q along e
    let e = unit(cross(m, n));
    let w = unit(sub(m, mul(n, dot(m, n))));
    let q = add(add(p, mul(n, dist)), mul(w, -dot(m, n) * dist / dot(m, w)));
    let (q2, e2) = (flat2(q), [dot(e, ax), dot(e, ay)]);
    let mut best: Option<(f64, f64)> = None;
    for t in wall {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (flat2(v[a as usize]), flat2(v[b as usize]));
            let s = [b[0] - a[0], b[1] - a[1]];
            let den = e2[0] * s[1] - e2[1] * s[0];
            if den.abs() < 1e-15 {
                continue;
            }
            let r = [a[0] - q2[0], a[1] - q2[1]];
            let tt = (r[0] * s[1] - r[1] * s[0]) / den;
            let u = (r[0] * e2[1] - r[1] * e2[0]) / den;
            if (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|(bt, _)| tt.abs() < bt.abs()) {
                best = Some((tt, u));
            }
        }
    }
    let (t, _) = best.ok_or("a slanted face and a wall beside it do not meet where it moves")?;
    Ok(add(q, mul(e, t)))
}

/// The corners (by index) of the convex hull of `pts`, anticlockwise.
fn hull2(pts: &[[f64; 2]]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    idx.sort_by(|&a, &b| pts[a][0].total_cmp(&pts[b][0]).then(pts[a][1].total_cmp(&pts[b][1])));
    idx.dedup_by(|a, b| (pts[*a][0] - pts[*b][0]).abs() < 1e-12 && (pts[*a][1] - pts[*b][1]).abs() < 1e-12);
    let turn = |o: usize, a: usize, b: usize| (pts[a][0] - pts[o][0]) * (pts[b][1] - pts[o][1]) - (pts[a][1] - pts[o][1]) * (pts[b][0] - pts[o][0]);
    let mut lower: Vec<usize> = Vec::new();
    for &i in &idx {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], i) <= 0.0 {
            lower.pop();
        }
        lower.push(i);
    }
    let mut upper: Vec<usize> = Vec::new();
    for &i in idx.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], i) <= 0.0 {
            upper.pop();
        }
        upper.push(i);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The solid between two rings of as many points (a convex outline and the same moved), joined
/// point to point and capped (fans: the outlines are convex).
fn ring_prism(bottom: &[P3], top: &[P3]) -> Mesh {
    let n = bottom.len() as u32;
    let mut v = bottom.to_vec();
    v.extend_from_slice(top);
    let mut f = Vec::new();
    for i in 1..n - 1 {
        f.push([0, i + 1, i]);
        f.push([n, n + i, n + i + 1]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        f.push([i, j, n + j]);
        f.push([i, n + j, n + i]);
    }
    outward(Mesh::new(v, f, ""))
}

/// The outlines of a patch of triangles (its edges with no partner), longest first.
fn face_loops(patch: &[[u32; 3]]) -> Result<Vec<Vec<u32>>, String> {
    let mut e: HashMap<(u32, u32), i32> = HashMap::new();
    for t in patch {
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *e.entry((x, y)).or_default() += 1;
        }
    }
    let mut next: HashMap<u32, u32> = HashMap::new();
    for &(x, y) in e.keys() {
        if !e.contains_key(&(y, x)) {
            next.insert(x, y);
        }
    }
    let mut loops: Vec<Vec<u32>> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for s0 in starts {
        if !seen.insert(s0) {
            continue;
        }
        let mut l = vec![s0];
        let mut at = *next.get(&s0).ok_or("its outline is broken")?;
        while at != s0 {
            if !seen.insert(at) {
                return Err("its outline touches itself".into());
            }
            l.push(at);
            at = *next.get(&at).ok_or("its outline is broken")?;
        }
        loops.push(l);
    }
    loops.sort_by_key(|l| std::cmp::Reverse(l.len()));
    Ok(loops)
}

/// Whether any two sides of these outlines cross (sides sharing a corner aside).
fn outlines_cross(rings: &[Vec<[f64; 2]>]) -> bool {
    let sides: Vec<([f64; 2], [f64; 2], (usize, usize))> = rings
        .iter()
        .enumerate()
        .flat_map(|(r, l)| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()], (r, i))))
        .collect();
    let orient = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for (i, &(a, b, (ra, ia))) in sides.iter().enumerate() {
        for &(c, d, (rc, ic)) in &sides[i + 1..] {
            let len = |r: usize| rings[r].len();
            if ra == rc && (ia + 1) % len(ra) == ic || rc == ra && (ic + 1) % len(rc) == ia {
                continue; // neighbours share a corner
            }
            let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
            if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
                return true;
            }
        }
    }
    false
}

/// The mesh with the points no triangle uses left out.
fn compact(m: Mesh) -> Mesh {
    let mut map = vec![u32::MAX; m.v.len()];
    let mut v = Vec::new();
    let f = m.f.iter().map(|t| t.map(|i| {
        if map[i as usize] == u32::MAX {
            map[i as usize] = v.len() as u32;
            v.push(m.v[i as usize]);
        }
        map[i as usize]
    })).collect();
    Mesh::new(v, f, m.name)
}

/// The mesh moved so its bounding box is centred on the origin, as the store keeps parts.
fn centred(m: &Mesh) -> Mesh {
    let mut center = [0.0; 3];
    if !m.v.is_empty() {
        for (k, c) in center.iter_mut().enumerate() {
            let lo = m.v.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
            let hi = m.v.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
            *c = (lo + hi) / 2.0;
        }
    }
    Mesh::new(m.v.iter().map(|p| [p[0] - center[0], p[1] - center[1], p[2] - center[2]]).collect(), m.f.clone(), m.name.clone())
}

/// `p` on the plane beside a face (normal `m`), slid along that plane until it has moved `d`
/// along the face's normal `n`.
fn slide(p: P3, m: P3, n: P3, d: f64) -> Result<P3, String> {
    let w = sub(n, mul(m, dot(n, m)));
    let along = dot(w, n);
    if along.abs() < 1e-9 {
        return Err("a face beside it is parallel to it".into());
    }
    Ok(add(p, mul(w, d / along)))
}

fn stretch_solve(p: [(P3, f64); 3]) -> Option<P3> {
    solve3(p)
}

// --- rounded edges ---------------------------------------------------------------------------

/// A round's new size: one radius all along, or tapering straight from one radius at its start
/// to another at its end.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Law {
    Const(f64),
    Taper(f64, f64),
}

impl Law {
    fn values(&self) -> Vec<f64> {
        match *self {
            Law::Const(r) => vec![r],
            Law::Taper(a, b) => vec![a, b],
        }
    }
    fn largest(&self) -> f64 {
        self.values().into_iter().fold(0.0, f64::max)
    }
    /// At its start (0) or end (1).
    fn at(&self, end: usize) -> f64 {
        match *self {
            Law::Const(r) => r,
            Law::Taper(a, b) => if end == 0 { a } else { b },
        }
    }
    fn json(&self) -> Value {
        match *self {
            Law::Const(r) => json!(r),
            Law::Taper(a, b) => json!([a, b]),
        }
    }
}

fn why_not(f: &Fillet, members: &[&Fillet]) -> String {
    if members.iter().any(|m| m.ends.contains(&RoundEnd::Other)) {
        "an end of it meets something other than a flat face square to it or a rounded corner".into()
    } else if members.len() > 1 {
        "its rounded corners are not three rounds of one radius meeting".into()
    } else if f.variable.is_some() {
        "its faces do not end square to it".into()
    } else {
        "it does not run straight between two flat faces, nor round an axis".into()
    }
}

/// `m` with a set of rounds (rounds meeting at rounded corners, or one round) at their new sizes
/// `laws` (0: sharp). Each corner of the set is put back sharp, then rounded again: outside edges
/// by adding the corner and cutting the new rounds, inside corners by cutting the old rounds away
/// and adding the new ones. A rounded corner is cleared as far as its own face reaches, then made
/// again: a piece of a ball when its rounds have one radius, else mitred (each round runs on
/// through it, and the corner is where they cross).
fn resize_rounds(m: Mesh, members: &[&Fillet], corners: &[&Corner], laws: &[Law], fineness: f64, step: &Step) -> Result<Mesh, String> {
    if let ([f], [law]) = (members, laws) {
        if matches!(f.path, RoundPath::Ring { .. }) {
            let Law::Const(r) = law else { return Err("a round round an axis takes one radius".into()) };
            return resize_ring(m, f, *r, fineness, step);
        }
    }
    let convex = members[0].convex;
    // each corner's new radius where its rounds agree on one (a ball), else none (a mitre)
    let ball_at: HashMap<u64, Option<f64>> = corners
        .iter()
        .map(|c| {
            let radii: Vec<f64> = members
                .iter()
                .zip(laws)
                .flat_map(|(f, l)| (0..2).filter(|&e| f.ends[e] == RoundEnd::Corner(c.id)).map(move |e| l.at(e)))
                .collect();
            // a ball only where three rounds of one radius meet (two rounds beside a sharp edge
            // cross, as CAD rounds them)
            let one = radii.len() == 3 && radii.iter().all(|r| (r - radii[0]).abs() < 1e-9) && radii[0] > 0.0;
            (c.id, one.then_some(radii[0]))
        })
        .collect();
    let mut restore: Vec<Mesh> = Vec::new();
    let mut rebuild: Vec<Mesh> = Vec::new();
    for (f, law) in members.iter().zip(laws) {
        // pieces made flush with a flat end lie exactly on it (see `snap`)
        let ends: Vec<(P3, P3)> = f.end_planes.iter().flatten().copied().collect();
        let (r0, b0) = (restore.len(), rebuild.len());
        let RoundPath::Line { start, dir, length } = &f.path else {
            return Err("a round round an axis cannot meet others at corners".into());
        };
        let (lo, hi) = ends_along(f, corners, None);
        let old = f.tangents(f.radius);
        if f.sections.is_empty() {
            let tri = vec![(0.0, 0.0), old[0], old[1]];
            // inside corners are cut clean past the ends (air there); outside ones added flush
            let (a, b) = if convex { (lo, length + hi) } else { (lo - past_flat(f, 0), length + hi + past_flat(f, 1)) };
            restore.push(extrude(*start, f.x, f.y, *dir, &tri, a, b));
        } else {
            restore.push(loft(&f.sections, *dir, if convex { 0.0 } else { PAST }));
        }
        if law.largest() <= 0.0 {
            for m in restore[r0..].iter_mut() {
                snap(m, &ends);
            }
            continue;
        }
        // where the new round stops: past a flat end into the air (outside) or flush (inside); at
        // a ball corner, the plane through the ball's centre (the corner piece does the rest, so the
        // two meet along a seam); at a mitred corner, on through the corner
        let reach = |end: usize| -> f64 {
            match f.ends[end] {
                RoundEnd::Corner(id) => {
                    let c = corners.iter().find(|c| c.id == id).unwrap();
                    let to = match ball_at[&id] {
                        Some(r) => corner_centre(c, if c.convex { 1.0 } else { -1.0 }, r).unwrap_or(c.vertex),
                        None => c.vertex,
                    };
                    let t = dot(sub(to, *start), *dir);
                    // a hair into a ball corner, so the round's cut and the corner's do not share a
                    // face on the plane where they meet (the ball, drawn just outside its sphere,
                    // keeps what the round's cut might take there); on through a mitred one
                    let past = if ball_at[&id].is_some() { fineness.max(0.01) } else { PAST };
                    if end == 0 { t - past } else { t + past }
                }
                _ => {
                    let past = if convex { PAST } else { 0.0 };
                    if end == 0 { -past } else { length + past }
                }
            }
        };
        let (a, b) = (reach(0), reach(1));
        let out = if convex { 0.0 } else { -INTO };
        let at_ball = (0..2).any(|e| matches!(f.ends[e], RoundEnd::Corner(id) if ball_at[&id].is_some()));
        match *law {
            Law::Const(r) => {
                // at a ball corner, inside the ball's own polygon too, so at the seam the round's
                // surface lies inside the ball's
                // (an inside round's arc exactly on its circle: drawn inside, it would stand off the
                // faces as a fin; outside, its outline would cross itself)
                let share = if !convex { 1.0 } else if at_ball { (1.0 - shy()) * ball_inside(r, fineness) } else { 1.0 - shy() };
                rebuild.push(extrude(*start, f.x, f.y, *dir, &corner_piece_drawn(f, r, fineness, out, None, share), a, b))
            }
            Law::Taper(ra, rb) => {
                // the round's section grows in step with its radius: a straight taper is ruled
                // exactly between its two ends (extended at the same rate past them)
                let k = arc_steps(f, ra.max(rb), fineness);
                let at = |t: f64| (ra + (rb - ra) * t / length).max(0.0);
                let piece = |r: f64| corner_piece_drawn(f, r, fineness, out, Some(k), if convex { 1.0 - shy() } else { 1.0 });
                let (p0, p1) = (piece(at(a)), piece(at(b)));
                rebuild.push(loft2(*start, f.x, f.y, *dir, &p0, &p1, a, b));
            }
        }
        for m in restore[r0..].iter_mut().chain(rebuild[b0..].iter_mut()) {
            snap(m, &ends);
        }
    }
    for c in corners {
        // the block between the three faces, as deep as the corner's face reaches, on the round's side
        let s = if convex { 1.0 } else { -1.0 };
        restore.push(parallelepiped(c, s, 0.0, c.extent));
        if let Some(r) = ball_at[&c.id] {
            let centre = corner_centre(c, s, r).ok_or("a rounded corner's faces do not meet in a point")?;
            let solid = parallelepiped(c, s, -(if convex { PAST } else { INTO }), r);
            let ball = sphere(centre, r * (1.0 - shy()), fineness);
            // the block less the ball: the corner's piece, made exactly
            rebuild.push(run(solid, ball, Op::Subtract, &|_, _| {})?);
        }
    }
    let total = (restore.len() + rebuild.len()).max(1) as f64;
    let mut done = 0.0;
    let mut out = m;
    let (put_back, round) = if convex { (Op::Union, Op::Subtract) } else { (Op::Subtract, Op::Union) };
    let n_restore = restore.len();
    for (k, piece) in restore.into_iter().enumerate() {
        let s = |f: f64, d: Option<&str>| step((done + f) / total, d);
        out = run(out, piece, put_back, &s).map_err(|e| format!("putting the corner back sharp ({} of {n_restore}): {e}", k + 1))?;
        done += 1.0;
    }
    let n_rebuild = rebuild.len();
    for (k, piece) in rebuild.into_iter().enumerate() {
        let s = |f: f64, d: Option<&str>| step((done + f) / total, d);
        out = run(out, piece, round, &s).map_err(|e| format!("rounding it again ({} of {n_rebuild}): {e}", k + 1))?;
        done += 1.0;
    }
    Ok(out)
}

/// Corners of `m` lying on one of `planes` (within a millionth of a millimetre) put exactly on it,
/// where the plane is square to an axis (the flat end faces of most rounds): flush with a face, a
/// piece then lies exactly on it, not a hair off, which the booleans cannot resolve.
fn snap(m: &mut Mesh, planes: &[(P3, P3)]) {
    for &(n, p) in planes {
        let Some(k) = (0..3).find(|&k| n[k].abs() > 1.0 - 1e-12) else { continue };
        for v in &mut m.v {
            if (v[k] - p[k]).abs() < 1e-6 {
                v[k] = p[k];
            }
        }
    }
}

/// Steps along a round's arc at radius `r`, within `fineness` of the true arc.
fn arc_steps(f: &Fillet, r: f64, fineness: f64) -> usize {
    let sweep = PI - f.angle();
    let step_angle = 2.0 * (1.0 - (fineness / r.max(1e-9)).min(1.0)).acos();
    ((sweep.abs() / step_angle.max(1e-3)).ceil() as usize).clamp(2, 256)
}

/// Two polygons with as many corners (`p0` at `t0`, `p1` at `t1` along `z`, in the plane of `x`,
/// `y` through `o`; fans from their first point cover them) joined corner to corner.
#[allow(clippy::too_many_arguments)]
fn loft2(o: P3, x: P3, y: P3, z: P3, p0: &[(f64, f64)], p1: &[(f64, f64)], t0: f64, t1: f64) -> Mesh {
    let at = |p: (f64, f64), t: f64| add(o, add(add(mul(x, p.0), mul(y, p.1)), mul(z, t)));
    let n = p0.len() as u32;
    let mut v: Vec<P3> = p0.iter().map(|&p| at(p, t0)).collect();
    v.extend(p1.iter().map(|&p| at(p, t1)));
    let mut f = Vec::new();
    for i in 1..n - 1 {
        f.push([0, i + 1, i]);
        f.push([n, n + i, n + i + 1]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        f.push([i, j, n + j]);
        f.push([i, n + j, n + i]);
    }
    outward(Mesh::new(v, f, ""))
}

/// A straight inside round reaches past a flat end by this much when cut (the air there).
fn past_flat(f: &Fillet, end: usize) -> f64 {
    if f.ends[end] == RoundEnd::Flat { PAST } else { 0.0 }
}

/// How far a straight round's pieces reach past its own ends (before its start, after its end):
/// to the sharp corner where it meets a rounded corner, nothing at a flat end.
/// How far a straight round's pieces reach past its own ends (before its start, after its end;
/// negative: short of it) at rounded corners: to the sharp corner, or with `radius`, to the plane
/// through the corner's ball centre at that radius. Nothing at a flat end.
fn ends_along(f: &Fillet, corners: &[&Corner], radius: Option<f64>) -> (f64, f64) {
    let RoundPath::Line { start, dir, length } = &f.path else { return (0.0, 0.0) };
    let reach = |end: usize| -> f64 {
        let RoundEnd::Corner(id) = f.ends[end] else { return 0.0 };
        let Some(c) = corners.iter().find(|c| c.id == id) else { return 0.0 };
        let to = match radius {
            None => c.vertex,
            Some(r) => corner_centre(c, if c.convex { 1.0 } else { -1.0 }, r).unwrap_or(c.vertex),
        };
        let t = dot(sub(to, *start), *dir);
        if end == 0 { t } else { t - length }
    };
    (reach(0), reach(1))
}

/// The new round's corner piece in the section: the sharp corner (moved `out` towards the round's
/// centre, negative away from it), where the round meets each face and the arc between them on
/// the corner's side.
fn corner_piece(f: &Fillet, r: f64, fineness: f64, out: f64, steps: Option<usize>) -> Vec<(f64, f64)> {
    corner_piece_drawn(f, r, fineness, out, steps, 1.0)
}

/// `corner_piece` with the arc drawn at `share` of the radius (from the same centre).
fn corner_piece_drawn(f: &Fillet, r: f64, fineness: f64, out: f64, steps: Option<usize>, share: f64) -> Vec<(f64, f64)> {
    let [a, b, c] = f.tangents(r);
    let ang = |p: (f64, f64)| (p.1 - c.1).atan2(p.0 - c.0);
    let (a0, mut a1) = (ang(a), ang(b));
    while a1 - a0 > PI {
        a1 -= 2.0 * PI;
    }
    while a1 - a0 < -PI {
        a1 += 2.0 * PI;
    }
    let k = steps.unwrap_or_else(|| arc_steps(f, r, fineness));
    let arc = |share: f64| (0..=k).map(move |i| {
        let t = a0 + (a1 - a0) * i as f64 / k as f64;
        (c.0 + share * r * t.cos(), c.1 + share * r * t.sin())
    });
    if out < 0.0 {
        // set into the material (an inside round's piece, added): the corner into both faces, each
        // end straight in from its face, then the arc drawn a hair outside its circle so it crosses
        // the faces just inside its tangent points; no side runs along a face at a shallow angle
        let [u1, u2] = f.dirs;
        let inward = |u: (f64, f64), other: (f64, f64)| {
            let n = (-u.1, u.0);
            if n.0 * other.0 + n.1 * other.1 > 0.0 { (-n.0 * -out, -n.1 * -out) } else { (n.0 * -out, n.1 * -out) }
        };
        let (n1, n2) = (inward(u1, u2), inward(u2, u1));
        let mut poly = vec![(n1.0 + n2.0, n1.1 + n2.1), (a.0 + n1.0, a.1 + n1.1)];
        poly.extend(arc(1.0 + shy()));
        poly.push((b.0 + n2.0, b.1 + n2.1));
        return poly;
    }
    let n = c.0.hypot(c.1).max(1e-12);
    let corner = (c.0 / n * out, c.1 / n * out);
    let mut poly = vec![corner];
    if share < 1.0 {
        poly.push(a); // where it touches the face, then the arc a hair inside the circle
    }
    poly.extend(arc(share));
    if share < 1.0 {
        poly.push(b);
    }
    poly
}

/// `m` with a straight round between flat ends at its new size `law` (0: sharp), the way
/// `resize_ring` does a ring: a prism-shaped zone along it, a little bigger than the old round and
/// the new, is taken out and the new shape within it put back as one outline swept along it, its
/// arc part of the same outline as the faces (never a separate piece meeting a face tangentially,
/// which leaves the booleans slivers). The new shape is put exactly on the part's own faces
/// (`snap`), so where the two overlap they lie exactly on one another. (An inside corner: the
/// zone filled, then the new air within it cut.)
fn resize_straight(m: Mesh, f: &Fillet, law: Law, faces: &[(P3, P3)], fineness: f64, step: &Step) -> Result<Mesh, String> {
    let RoundPath::Line { start, dir, length } = &f.path else { return Err("not a straight round".into()) };
    let length = *length;
    let flat = |p: P3| (dot(sub(p, *start), f.x), dot(sub(p, *start), f.y));
    // the zone, in the section: round the corner, the old round (all along it, if it varies) and
    // the new, with room to spare
    let e = PAST.max(4.0 * fineness);
    let mut pts: Vec<(f64, f64)> = vec![(0.0, 0.0)];
    let old = f.tangents(f.radius);
    pts.extend([old[0], old[1]]);
    for s in &f.sections {
        // a variable round's own edges, relative to its corner there
        let base = flat(s[0]);
        pts.extend([flat(s[1]), flat(s[2])].map(|q| (q.0 - base.0, q.1 - base.1)));
    }
    let new = f.tangents(law.largest());
    pts.extend([new[0], new[1]]);
    let lo = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min) - e, pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min) - e);
    let hi = (pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max) + e, pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) + e);
    let rect = vec![lo, (hi.0, lo.1), hi, (lo.0, hi.1)];
    // the new shape reaches a hair past the zone's walls (they overlap rather than meet face to face)
    let d = fineness.max(0.01);
    let big = vec![(lo.0 - d, lo.1 - d), (hi.0 + d, lo.1 - d), (hi.0 + d, hi.1 + d), (lo.0 - d, hi.1 + d)];
    let [u1, u2] = f.dirs;
    let cross2 = |a: (f64, f64), b: (f64, f64)| a.0 * b.1 - a.1 * b.0;
    let sign = cross2(u1, u2).signum();
    let mut wedge = clip(&big, (0.0, 0.0), u1, sign);
    wedge = clip(&wedge, (0.0, 0.0), u2, -sign);
    let k = wedge.iter().position(|q| q.0.hypot(q.1) < 1e-9).ok_or("the corner is not in its zone")?;
    let prev = wedge[(k + wedge.len() - 1) % wedge.len()];
    let along_first = cross2(u1, prev).abs() < 1e-9 * (1.0 + prev.0.hypot(prev.1)) && prev.0 * u1.0 + prev.1 * u1.1 > 0.0;
    // the outline with the corner replaced by the arc at radius r (as many arc points whatever r)
    let steps = arc_steps(f, law.largest().max(1e-6), fineness);
    let shape_at = |r: f64| -> Vec<(f64, f64)> {
        let mut w = wedge.clone();
        if r > 0.0 {
            let arc: Vec<(f64, f64)> = corner_piece(f, r, fineness, 0.0, Some(steps))[1..].to_vec();
            let path: Vec<(f64, f64)> = if along_first { arc } else { arc.into_iter().rev().collect() };
            w.splice(k..=k, path);
        }
        w
    };
    let mut planes: Vec<(P3, P3)> = f.end_planes.iter().flatten().copied().collect();
    planes.extend_from_slice(faces);
    let first = |v: f64, t: Option<&str>| step(v * 0.5, t);
    let second = |v: f64, t: Option<&str>| step(0.5 + v * 0.5, t);
    let sweep = |t0: f64, t1: f64| -> Mesh {
        match law {
            Law::Const(r) => {
                let p = shape_at(r);
                star_prism(*start, f.x, f.y, *dir, &p, &p, t0, t1)
            }
            Law::Taper(r0, r1) => {
                let at = |t: f64| (r0 + (r1 - r0) * t / length).max(0.0);
                star_prism(*start, f.x, f.y, *dir, &shape_at(at(t0)), &shape_at(at(t1)), t0, t1)
            }
        }
    };
    if f.convex {
        let zone = extrude(*start, f.x, f.y, *dir, &rect, -PAST, length + PAST);
        let opened = run(m, zone, Op::Subtract, &first).map_err(|e| format!("clearing along the edge: {e}"))?;
        let mut shape = sweep(0.0, length);
        snap(&mut shape, &planes);
        run(opened, shape, Op::Union, &second).map_err(|e| format!("rounding it again: {e}"))
    } else {
        let mut zone = extrude(*start, f.x, f.y, *dir, &rect, 0.0, length);
        snap(&mut zone, &planes);
        let filled = run(m, zone, Op::Union, &first).map_err(|e| format!("filling along the edge: {e}"))?;
        let air = sweep(-PAST, length + PAST);
        run(filled, air, Op::Subtract, &second).map_err(|e| format!("rounding it again: {e}"))
    }
}

/// Two outlines with as many corners (`p0` at `t0`, `p1` at `t1` along `z`, in the plane of `x`,
/// `y` through `o`) joined corner to corner, their ends filled by triangulating the outlines
/// (which need not be fans from one point).
#[allow(clippy::too_many_arguments)]
fn star_prism(o: P3, x: P3, y: P3, z: P3, p0: &[(f64, f64)], p1: &[(f64, f64)], t0: f64, t1: f64) -> Mesh {
    let at = |p: (f64, f64), t: f64| add(o, add(add(mul(x, p.0), mul(y, p.1)), mul(z, t)));
    let n = p0.len() as u32;
    let mut v: Vec<P3> = p0.iter().map(|&p| at(p, t0)).collect();
    v.extend(p1.iter().map(|&p| at(p, t1)));
    let mut f = Vec::new();
    let fill = |p: &[(f64, f64)]| -> Vec<[u32; 3]> {
        let ring: Vec<[f64; 2]> = p.iter().map(|q| [q.0, q.1]).collect();
        let area: f64 = (0..ring.len()).map(|i| ring[i][0] * ring[(i + 1) % ring.len()][1] - ring[(i + 1) % ring.len()][0] * ring[i][1]).sum();
        if area >= 0.0 {
            flat::triangulate(&[ring]).unwrap_or_default()
        } else {
            let rev: Vec<[f64; 2]> = ring.iter().rev().copied().collect();
            let m = ring.len() as u32 - 1;
            flat::triangulate(&[rev]).unwrap_or_default().into_iter().map(|t| t.map(|i| m - i)).collect()
        }
    };
    for t in fill(p0) {
        f.push([t[0], t[2], t[1]]);
    }
    for t in fill(p1) {
        f.push([n + t[0], n + t[1], n + t[2]]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        f.push([i, j, n + j]);
        f.push([i, n + j, n + i]);
    }
    outward(Mesh::new(v, f, ""))
}

/// `m` with a round all the way round an axis at radius `r` (0: sharp). A ring-shaped zone round
/// the corner, a little bigger than the old round and the new, is taken out of the part, and the
/// new shape within it put back, turned round the axis: its walls cross the faces beside it
/// squarely, so no surface of the part is cut along its length by a polygon of its own curve.
/// (An inside corner: the zone filled, then the new air within it cut.)
fn resize_ring(m: Mesh, f: &Fillet, r: f64, fineness: f64, step: &Step) -> Result<Mesh, String> {
    let RoundPath::Ring { center, axis, corner } = &f.path else { return Err("not a ring".into()) };
    let at = |p: (f64, f64)| (corner.0 + p.0, corner.1 + p.1);
    let (old, new) = (f.tangents(f.radius), f.tangents(r));
    // the zone, in the section: round the corner and both rounds' ends, with room to spare
    let e = PAST.max(4.0 * fineness);
    let pts = [(0.0, 0.0), old[0], old[1], new[0], new[1]].map(at);
    let lo = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min) - e, pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min) - e);
    let hi = (pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max) + e, pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) + e);
    if lo.0 <= 0.0 {
        return Err("the round is too close to its axis to rebuild".into());
    }
    let rect = vec![lo, (hi.0, lo.1), hi, (lo.0, hi.1)];
    // the new shape reaches a hair past the zone's walls, so where they cut through material the
    // two overlap rather than lying face to face (points along a curved wall are never exactly in
    // line, and the booleans will not guess)
    let d = fineness.max(0.01);
    let big = vec![(lo.0 - d, lo.1 - d), (hi.0 + d, lo.1 - d), (hi.0 + d, hi.1 + d), (lo.0 - d, hi.1 + d)];
    // the corner's wedge within the zone (between the two faces, where the round sits)
    let l = at((0.0, 0.0));
    let [u1, u2] = f.dirs;
    let cross2 = |a: (f64, f64), b: (f64, f64)| a.0 * b.1 - a.1 * b.0;
    let sign = cross2(u1, u2).signum();
    let mut wedge = clip(&big, l, u1, sign);
    wedge = clip(&wedge, l, u2, -sign);
    // the sharp corner replaced by the new round
    if r > 0.0 {
        let k = wedge.iter().position(|q| (q.0 - l.0).hypot(q.1 - l.1) < 1e-9).ok_or("the corner is not in its zone")?;
        let arc: Vec<(f64, f64)> = corner_piece(f, r, fineness, 0.0, None)[1..].iter().map(|&q| at(q)).collect();
        let prev = wedge[(k + wedge.len() - 1) % wedge.len()];
        let d = (prev.0 - l.0, prev.1 - l.1);
        let along_first = cross2(u1, d).abs() < 1e-9 * (1.0 + d.0.hypot(d.1)) && d.0 * u1.0 + d.1 * u1.1 > 0.0;
        let path: Vec<(f64, f64)> = if along_first { arc } else { arc.into_iter().rev().collect() };
        wedge.splice(k..=k, path);
    }
    let rmax = hi.0 + d;
    let n = (((PI / (1.0 - (fineness / rmax).min(1.0)).acos()).ceil()) as usize).clamp(32, 720);
    let zone = revolve_n(*center, *axis, f.x, &rect, n);
    let shape = revolve_n(*center, *axis, f.x, &wedge, n);
    let first = |v: f64, d: Option<&str>| step(v * 0.5, d);
    let second = |v: f64, d: Option<&str>| step(0.5 + v * 0.5, d);
    if f.convex {
        let opened = run(m, zone, Op::Subtract, &first).map_err(|e| format!("clearing round the corner: {e}"))?;
        run(opened, shape, Op::Union, &second).map_err(|e| format!("rounding it again: {e}"))
    } else {
        let filled = run(m, zone, Op::Union, &first).map_err(|e| format!("filling round the corner: {e}"))?;
        run(filled, shape, Op::Subtract, &second).map_err(|e| format!("rounding it again: {e}"))
    }
}

/// The convex polygon `poly` cut to the side of the line through `l` along `u` where
/// `cross(u, x - l)` has the sign `side`.
fn clip(poly: &[(f64, f64)], l: (f64, f64), u: (f64, f64), side: f64) -> Vec<(f64, f64)> {
    let f = |p: (f64, f64)| side * (u.0 * (p.1 - l.1) - u.1 * (p.0 - l.0));
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            let q = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            // the corner itself, exactly, where the cut passes through it
            if (q.0 - l.0).hypot(q.1 - l.1) < 1e-9 { out.push(l) } else { out.push(q) }
        }
    }
    // a corner point cut out exactly lands on a line through l: put l itself in
    out.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-12);
    out
}

/// The section polygon (distance from the axis, height along it) turned all the way round `axis`
/// through `center` (`x` the direction at angle 0), in `n` steps.
fn revolve_n(center: P3, axis: P3, x: P3, poly: &[(f64, f64)], n: usize) -> Mesh {
    let y = cross(axis, x);
    let k = poly.len();
    let mut v = Vec::with_capacity(n * k);
    for j in 0..n {
        let a = 2.0 * PI * j as f64 / n as f64;
        let radial = add(mul(x, a.cos()), mul(y, a.sin()));
        for &(rho, h) in poly {
            v.push(add(center, add(mul(radial, rho), mul(axis, h))));
        }
    }
    let mut f = Vec::new();
    for j in 0..n {
        let j1 = (j + 1) % n;
        for i in 0..k {
            let i1 = (i + 1) % k;
            let (p, q, r, s) = ((j * k + i) as u32, (j * k + i1) as u32, (j1 * k + i1) as u32, (j1 * k + i) as u32);
            f.push([p, q, r]);
            f.push([p, r, s]);
        }
    }
    outward(Mesh::new(v, f, ""))
}

/// The solid through a variable round's sections (sharp corner and where it meets each face),
/// reaching `past` beyond its first and last.
fn loft(sections: &[[P3; 3]], dir: P3, past: f64) -> Mesh {
    let n = sections.len();
    let mut v: Vec<P3> = Vec::with_capacity(3 * n);
    for (k, s) in sections.iter().enumerate() {
        let shift = if k == 0 { -past } else if k == n - 1 { past } else { 0.0 };
        v.extend(s.iter().map(|&p| add(p, mul(dir, shift))));
    }
    let mut f = Vec::new();
    for k in 0..n as u32 - 1 {
        for i in 0..3u32 {
            let j = (i + 1) % 3;
            let (a, b, c, d) = (3 * k + i, 3 * k + j, 3 * (k + 1) + j, 3 * (k + 1) + i);
            f.push([a, b, c]);
            f.push([a, c, d]);
        }
    }
    let last = 3 * (n as u32 - 1);
    f.push([0, 2, 1]);
    f.push([last, last + 1, last + 2]);
    outward(Mesh::new(v, f, ""))
}

/// The point `r` from each of a rounded corner's faces, on the round's side (`s`: 1 into the
/// material, -1 out of it): the centre of its ball.
fn corner_centre(c: &Corner, s: f64, r: f64) -> Option<P3> {
    solve3(c.planes.map(|(n, p)| (n, dot(n, p) + s * r)))
}

/// The block between a corner's three faces from `lo` to `hi` from each (on the round's side,
/// `s`).
fn parallelepiped(c: &Corner, s: f64, lo: f64, hi: f64) -> Mesh {
    let mut v = Vec::with_capacity(8);
    for k in 0..8 {
        let pick = |i: usize| if k >> i & 1 == 1 { hi } else { lo };
        let planes = [0, 1, 2].map(|i| {
            let (n, p) = c.planes[i];
            (n, dot(n, p) + s * pick(i))
        });
        v.push(solve3(planes).unwrap_or(c.vertex));
    }
    // a cube's faces, corner k = bits (x, y, z)
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let mut f = Vec::new();
    for q in quads {
        f.push([q[0], q[1], q[2]]);
        f.push([q[0], q[2], q[3]]);
    }
    outward(Mesh::new(v, f, ""))
}

/// Steps round and rings of a ball of radius `r` (finer than the rounds beside it).
fn ball_steps(r: f64, fineness: f64) -> (usize, usize) {
    let n = (((PI / (1.0 - (fineness / 4.0 / r).min(1.0)).acos()).ceil()) as usize).clamp(24, 360);
    (n, (n / 2).max(4))
}

/// How far in from its sphere a ball's flat sides can lie, as a share of its radius: a round
/// meeting a ball corner draws its arc this much smaller, so at the seam its surface lies inside
/// the ball's (and the ball, on its sphere, never pokes through the faces it touches).
fn ball_inside(r: f64, fineness: f64) -> f64 {
    let (n, rings) = ball_steps(r, fineness);
    (PI / n as f64).cos() * (PI / (2.0 * rings as f64)).cos()
}

/// A ball of radius `r`, its corners on the sphere.
fn sphere(c: P3, r: f64, fineness: f64) -> Mesh {
    let (n, rings) = ball_steps(r, fineness);
    let mut v = vec![add(c, [0.0, 0.0, -r])];
    for i in 1..rings {
        let phi = -PI / 2.0 + PI * i as f64 / rings as f64;
        for j in 0..n {
            let th = 2.0 * PI * j as f64 / n as f64;
            v.push(add(c, [r * phi.cos() * th.cos(), r * phi.cos() * th.sin(), r * phi.sin()]));
        }
    }
    v.push(add(c, [0.0, 0.0, r]));
    let top = (v.len() - 1) as u32;
    let ring = |i: usize, j: usize| (1 + (i - 1) * n + j % n) as u32;
    let mut f = Vec::new();
    for j in 0..n {
        f.push([0, ring(1, j + 1), ring(1, j)]);
        f.push([top, ring(rings - 1, j), ring(rings - 1, j + 1)]);
    }
    for i in 1..rings - 1 {
        for j in 0..n {
            f.push([ring(i, j), ring(i, j + 1), ring(i + 1, j + 1)]);
            f.push([ring(i, j), ring(i + 1, j + 1), ring(i + 1, j)]);
        }
    }
    outward(Mesh::new(v, f, ""))
}

fn solve3(p: [(P3, f64); 3]) -> Option<P3> {
    let [(a, da), (b, db), (c, dc)] = p;
    let det = dot(a, cross(b, c));
    if det.abs() < 1e-12 {
        return None;
    }
    Some(mul(add(add(mul(cross(b, c), da), mul(cross(c, a), db)), mul(cross(a, b), dc)), 1.0 / det))
}

/// The polygon `poly` (in the plane of `x`, `y` through `o`; a fan from its first point covers
/// it) swept along `z` from `t0` to `t1`.
#[allow(clippy::too_many_arguments)]
fn extrude(o: P3, x: P3, y: P3, z: P3, poly: &[(f64, f64)], t0: f64, t1: f64) -> Mesh {
    let at = |p: (f64, f64), t: f64| add(o, add(add(mul(x, p.0), mul(y, p.1)), mul(z, t)));
    let n = poly.len() as u32;
    let mut v: Vec<P3> = poly.iter().map(|&p| at(p, t0)).collect();
    v.extend(poly.iter().map(|&p| at(p, t1)));
    let mut f = Vec::new();
    for i in 1..n - 1 {
        f.push([0, i + 1, i]);
        f.push([n, n + i, n + i + 1]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        f.push([i, j, n + j]);
        f.push([i, n + j, n + i]);
    }
    outward(Mesh::new(v, f, ""))
}

// --- holes -------------------------------------------------------------------------------------

/// `m` with hole `h` made `d` across. Bigger: the new hole cut out. Smaller: the old hole filled
/// (a little into its wall, flush with where it comes out), then the new one cut (0 leaves it
/// filled). The new hole keeps its ends: a countersink stays as it is, a drill point keeps its
/// angle, a flat bottom its depth. Its sides are polygons drawn just outside the circle, so it is
/// never smaller than asked for.
fn resize_hole(m: Mesh, h: &Hole, d: f64, fineness: f64, step: &Step) -> Result<Mesh, String> {
    let (r_old, r_new) = (h.diameter / 2.0, d / 2.0);
    let sides = |r: f64| -> usize {
        let s = (1.0 - (fineness / r).min(1.0)).acos();
        ((PI / s).ceil() as usize).clamp(16, 720)
    };
    let n = sides(r_old.max(r_new) + INTO);
    let cut = |m: Mesh, s: &Step| {
        let r = r_new / (PI / n as f64).cos();
        run(m, revolve(h, &profile(h, r, true), n), Op::Subtract, s)
    };
    if r_new > r_old {
        return cut(m, step);
    }
    let filled = run(m, revolve(h, &profile(h, r_old + INTO, false), n), Op::Union, &|f: f64, t: Option<&str>| step(f * 0.5, t))?;
    if r_new <= 0.0 {
        return Ok(filled);
    }
    cut(filled, &|f: f64, t: Option<&str>| step(0.5 + f * 0.5, t))
}

/// The hole's outline as (distance along it from `start`, radius) points from one end to the
/// other, at radius `r`: a cutter reaches out past where it comes out (through any countersink);
/// a filler stops flush there. A drill point keeps its angle, a flat-tipped one its depth.
fn profile(h: &Hole, r: f64, cutter: bool) -> Vec<(f64, f64)> {
    let len = h.depth();
    let r_file = h.diameter / 2.0;
    let end = |e: End, at: f64, outward: f64| -> Vec<(f64, f64)> {
        let t = |s: f64| at + outward * s;
        match e {
            End::Open if cutter => vec![(t(PAST), r)],
            End::Countersink { length, .. } if cutter => vec![(t(length + PAST), r)],
            End::DrillPoint { length, tip } => {
                let slope = (r_file - tip / 2.0) / length; // radius lost per mm deeper
                let reach = r / slope;
                if tip <= 0.0 || reach <= length {
                    vec![(at, r), (t(reach), 0.0)]
                } else {
                    vec![(at, r), (t(length), r - slope * length)]
                }
            }
            _ => vec![(at, r)],
        }
    };
    let mut p: Vec<(f64, f64)> = end(h.ends[0], 0.0, -1.0);
    p.reverse();
    p.extend(end(h.ends[1], len, 1.0));
    p
}

/// The solid made by turning `profile` (along `h`'s axis from its start, radius) round the axis,
/// with `n` sides: points at radius 0 are tips, ends with a radius are capped flat.
fn revolve(h: &Hole, profile: &[(f64, f64)], n: usize) -> Mesh {
    let z = unit(sub(h.end, h.start));
    let x = stepfile::square_to(z);
    let y = cross(z, x);
    let mut v: Vec<P3> = Vec::new();
    let mut rings: Vec<Vec<u32>> = Vec::new();
    for &(t, r) in profile {
        let c = add(h.start, mul(z, t));
        if r <= 1e-12 {
            v.push(c);
            rings.push(vec![(v.len() - 1) as u32; n]);
        } else {
            let first = v.len() as u32;
            for k in 0..n {
                let a = 2.0 * PI * k as f64 / n as f64;
                v.push(add(c, add(mul(x, r * a.cos()), mul(y, r * a.sin()))));
            }
            rings.push((first..first + n as u32).collect());
        }
    }
    let mut f = Vec::new();
    for w in rings.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        for k in 0..n {
            let j = (k + 1) % n;
            let (p, q, s, t) = (a[k], a[j], b[j], b[k]);
            if p != q {
                f.push([p, q, s]);
            }
            if s != t {
                f.push([p, s, t]);
            }
        }
    }
    for (ring, at_start) in [(&rings[0], true), (&rings[rings.len() - 1], false)] {
        if ring[0] == ring[1] {
            continue; // a tip
        }
        let c = v.len() as u32;
        let t = if at_start { profile[0].0 } else { profile[profile.len() - 1].0 };
        v.push(add(h.start, mul(z, t)));
        for k in 0..n {
            let j = (k + 1) % n;
            f.push(if at_start { [c, ring[j], ring[k]] } else { [c, ring[k], ring[j]] });
        }
    }
    outward(Mesh::new(v, f, ""))
}

/// `m` turned inside out if it encloses negative volume.
fn outward(mut m: Mesh) -> Mesh {
    let vol: f64 = m.f.iter().map(|t| {
        let [a, b, c] = t.map(|i| m.v[i as usize]);
        dot(a, cross(b, c))
    }).sum();
    if vol < 0.0 {
        for t in &mut m.f {
            t.swap(1, 2);
        }
    }
    m
}

fn sub(a: P3, b: P3) -> P3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn add(a: P3, b: P3) -> P3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn mul(a: P3, s: f64) -> P3 { [a[0] * s, a[1] * s, a[2] * s] }
fn dot(a: P3, b: P3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn norm(a: P3) -> f64 { dot(a, a).sqrt() }
fn unit(a: P3) -> P3 { mul(a, 1.0 / norm(a)) }
fn cross(a: P3, b: P3) -> P3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(m: &Mesh) -> f64 {
        m.f.iter().map(|t| {
            let [a, b, c] = t.map(|i| m.v[i as usize]);
            dot(a, cross(b, c)) / 6.0
        }).sum()
    }

    fn closed(m: &Mesh) -> bool {
        let mut edges = HashMap::new();
        for t in &m.f {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        edges.iter().all(|(&(a, b), &c)| c == 1 && edges.get(&(b, a)) == Some(&1))
    }

    fn hole(ends: [End; 2]) -> Hole {
        Hole { id: 1, start: [0.0; 3], end: [0.0, 0.0, 10.0], diameter: 4.0, ends }
    }

    #[test]
    fn hole_shapes_are_closed_and_the_right_size() {
        let n = 64;
        let disc = |r: f64| 0.5 * n as f64 * r * r * (2.0 * PI / n as f64).sin();
        // a through cutter reaches past both ends
        let h = hole([End::Open, End::Open]);
        let m = revolve(&h, &profile(&h, 3.0, true), n);
        assert!(closed(&m));
        assert!((volume(&m) - disc(3.0) * (10.0 + 2.0 * PAST)).abs() < 1e-9);
        // a drill point (to a tip) keeps its angle at a new size: a cone on the end
        let slope = 2.0 / 1.2; // radius lost per mm, from the file's 4 mm hole and 1.2 mm point
        let h = hole([End::Open, End::DrillPoint { length: 1.2, tip: 0.0 }]);
        let m = revolve(&h, &profile(&h, 3.0, true), n);
        assert!(closed(&m));
        let cone = disc(3.0) * (3.0 / slope) / 3.0;
        assert!((volume(&m) - (disc(3.0) * (10.0 + PAST) + cone)).abs() < 1e-9);
        // a filler stops flush at a countersink and a flat bottom
        let h = hole([End::Countersink { length: 2.0, diameter: 8.0 }, End::Bottom]);
        let m = revolve(&h, &profile(&h, 2.05, false), n);
        assert!(closed(&m) && (volume(&m) - disc(2.05) * 10.0).abs() < 1e-9);
    }

    #[test]
    fn face_prisms_and_corner_pieces_are_closed() {
        // a unit square face facing +z, as two triangles
        let v = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let patch = vec![[0, 1, 2], [0, 2, 3]];
        let out = face_prism(&v, &patch, [0.0, 0.0, 1.0], 2.0);
        assert!(closed(&out) && (volume(&out) - (2.0 + INTO)).abs() < 1e-9);
        let inward = face_prism(&v, &patch, [0.0, 0.0, 1.0], -1.5);
        assert!(closed(&inward) && (volume(&inward) - (1.5 + PAST)).abs() < 1e-9);
        let tri = extrude([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], &[(0.0, 0.0), (2.0, 0.0), (0.0, 2.0)], 0.0, 3.0);
        assert!(closed(&tri) && (volume(&tri) - 6.0).abs() < 1e-9);
    }
}
