//! The editor's commands: opening, making, changing and saving meshes. Measuring and pictures are
//! in `inspect_cmds`.

use serde_json::{json, Map, Value};

use crate::args::{self, Args};
use crate::boolean::{self, Op};
use crate::progress::{span, Step};
use crate::pyfmt::{commas, path_str, repr, stem};
use crate::store::{health, Engine, Mesh, Res, P3};
use forms::{Shape, Solid, P2};

pub fn run(e: &mut Engine, cmd: &str, mut a: Args, progress: &Step) -> Res {
    let out = match cmd {
        "open" => open(e, &mut a, progress),
        "step_part" => crate::stepcmds::step_part(e, &mut a, progress),
        "step_face_at" => crate::stepcmds::step_face_at(&mut a),
        "step_faces" => crate::stepcmds::step_faces(&mut a),
        "put" => put(e, &mut a),
        "shape" => shape(e, &mut a),
        "fonts" => fonts_list(),
        "text" => text(e, &mut a),
        "image" => image(e, &mut a),
        "svg_outline" => svg_outline(&mut a),
        "svg" => svg(e, &mut a),
        "shapes2d" => shapes2d(&mut a),
        "extrude" => extrude(e, &mut a),
        "loft" => loft(e, &mut a),
        "sweep" => sweep(e, &mut a),
        "revolve" => revolve(e, &mut a),
        "hull" => hull(e, &mut a),
        "shell" => shell(e, &mut a),
        "edge_partners" => edge_partners(e, &mut a),
        "hinge_make" => hinge_make(e, &mut a),
        "hinge_plan" => hinge_plan(e, &mut a),
        "overlaps" => overlaps(e, &mut a),
        "hull2d" => hull2d(&mut a),
        "gear" => gear(e, &mut a),
        "thread" => thread(e, &mut a),
        "makers" => Ok(makers::schema()),
        "dome_faces" => { let v = params(&mut a)?; makers::dome_faces(&v) }
        "dome_cut_list" => { let v = params(&mut a)?; makers::dome_cut_list(&v) }
        "dome_summary" => { let v = params(&mut a)?; makers::dome_summary(&v) }
        "make" => make(e, &mut a),
        "figure_rig" => figure_rig(&mut a),
        "figure_preview" => figure_preview(&mut a),
        "figure_fit" => figure_fit(&mut a),
        "figure_glb" => figure_glb(&mut a),
        "rebuild_slices" => rebuild_slices(e, &mut a, progress),
        "offset2d" => offset2d(&mut a),
        "texture" => texture(e, &mut a, progress),
        "texture_region" => texture_region(e, &mut a),
        "head_measure" => head_measure(e, &mut a),
        "head_rebuild" => head_rebuild(e, &mut a, progress),
        "head_middle" => head_middle(e, &mut a),
        "head_section" => head_section(e, &mut a),
        "head_mirror" => head_mirror(e, &mut a, progress),
        "head_reshape" => head_reshape(e, &mut a, progress),
        "diagnose" => diagnose(e, &mut a),
        "repair" => repair(e, &mut a, progress),
        "simplify" => simplify(e, &mut a, progress),
        "boolean" => boolean_cmd(e, &mut a, progress),
        "cut" => cut(e, &mut a, progress),
        "separate" => separate(e, &mut a),
        "keep" => keep(e, &mut a),
        "export" => export(e, &mut a),
        "info" => Ok(info()),
        "memory" => memory(&mut a),
        "fit" => crate::inspect_cmds::fit(e, &mut a),
        "deviation" => crate::inspect_cmds::deviation(e, &mut a),
        "thickness" => crate::inspect_cmds::thickness(e, &mut a),
        "section" => crate::inspect_cmds::section_cmd(e, &mut a),
        "cad_clean" => crate::inspect_cmds::cad_clean(e, &mut a, progress),
        "picture_info" => crate::inspect_cmds::picture_info(&mut a),
        "trace_picture" => crate::inspect_cmds::trace_picture(&mut a),
        _ => return Err(format!("unknown command {}", repr(cmd))),
    }?;
    a.done()?;
    Ok(out)
}

// --- conversions ---------------------------------------------------------------------------

pub fn mesh_of(s: Solid) -> Mesh {
    Mesh::new(s.v, s.f, s.name)
}

fn obj(m: Map<String, Value>) -> Value {
    Value::Object(m)
}

fn p2(v: &Value) -> Result<P2, String> {
    match v {
        Value::Array(a) if a.len() == 2 => Ok([args::float(&a[0])?, args::float(&a[1])?]),
        _ => Err("a point must be [x, y]".into()),
    }
}

pub fn p3(v: &Value) -> Result<P3, String> {
    match v {
        Value::Array(a) if a.len() == 3 => Ok([args::float(&a[0])?, args::float(&a[1])?, args::float(&a[2])?]),
        _ => Err("a point must be [x, y, z]".into()),
    }
}

fn ring(v: &Value) -> Result<Vec<P2>, String> {
    match v {
        Value::Array(a) => a.iter().map(p2).collect(),
        _ => Err("a ring must be a list of points".into()),
    }
}

/// 2D shapes live in the app; they arrive here in plate coordinates as [[outer ring, [holes]],
/// ...] (rings as lists of [x, y]) and go back the same way.
pub fn shapes_in(v: &Value) -> Result<Vec<Shape>, String> {
    let bad = || "shapes must be [[outer ring, [holes]], ...]".to_string();
    let Value::Array(list) = v else { return Err(bad()) };
    list.iter()
        .map(|s| match s {
            Value::Array(p) if p.len() == 2 => {
                let holes = match &p[1] {
                    Value::Array(h) => h.iter().map(ring).collect::<Result<_, _>>()?,
                    _ => return Err(bad()),
                };
                Ok(Shape::new(ring(&p[0])?, holes))
            }
            _ => Err(bad()),
        })
        .collect()
}

pub fn shapes_out(shapes: &[Shape]) -> Value {
    Value::Array(shapes.iter().map(|s| json!([s.outer, s.holes])).collect())
}

// --- files ------------------------------------------------------------------------------------

fn open(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let path = a.s("path")?;
    if crate::stepcmds::is_step(&path) {
        return crate::stepcmds::open_step(e, a, &path, progress);
    }
    let meshes = meshio::read_mesh(std::path::Path::new(&path))?;
    let mut meshes: Vec<Mesh> = meshes.into_iter().filter(|m| !m.triangles.is_empty()).map(|m| Mesh::new(m.vertices, m.triangles, m.name)).collect();
    let st = stem(&path);
    if meshes.is_empty() {
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        return Err(format!("{name} contains no triangles"));
    }
    let n = meshes.len();
    for (i, m) in meshes.iter_mut().enumerate() {
        if m.name.is_empty() {
            m.name = if n == 1 { st.clone() } else { format!("{st} {}", i + 1) };
        }
    }
    let mut notes = Vec::new();
    if path.to_lowercase().ends_with(".obj") {
        notes = from_obj(&mut meshes);
    }
    let mut out: Vec<Value> = meshes.into_iter().map(|m| obj(e.store(m))).collect();
    if !notes.is_empty() {
        out[0]["notes"] = json!(notes);
    }
    Ok(Value::Array(out))
}

/// OBJ files are Y-up and, from phone scanners, in metres: stand them up (Z up, as on the plate)
/// and, when the whole thing is under 3 units across, take the units as metres.
fn from_obj(meshes: &mut [Mesh]) -> Vec<String> {
    let mut notes = vec!["turned upright (OBJ files have Y up)".to_string()];
    for m in meshes.iter_mut() {
        for p in m.v.iter_mut() {
            *p = [p[0], -p[2], p[1]]; // a turn about X: winding is kept
        }
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in meshes.iter().flat_map(|m| &m.v) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = if lo[0].is_finite() { (0..3).map(|k| hi[k] - lo[k]).fold(f64::NEG_INFINITY, f64::max) } else { 0.0 };
    if 0.0 < size && size < 3.0 {
        for m in meshes.iter_mut() {
            for p in m.v.iter_mut() {
                *p = p.map(|x| x * 1000.0);
            }
        }
        notes.push(format!("scaled from metres to mm ({:.0} mm across)", size * 1000.0));
    }
    notes
}

fn put(e: &mut Engine, a: &mut Args) -> Res {
    let vertices = a.s("vertices")?;
    let triangles = a.s("triangles")?;
    let name = a.s_or("name", "");
    let precision = a.s_or("precision", "f4");
    let vb = crate::b64::decode(&vertices)?;
    let v: Vec<f64> = match precision.as_str() {
        "f4" => vb.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect(),
        "f8" => vb.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect(),
        _ => return Err(format!("unknown vertex precision {}", repr(&precision))),
    };
    let t: Vec<u32> = crate::b64::decode(&triangles)?.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    if v.len() % 3 != 0 || t.len() % 3 != 0 {
        return Err("the vertex or triangle data does not come in threes".into());
    }
    let v: Vec<P3> = v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let f: Vec<[u32; 3]> = t.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    if f.iter().flatten().any(|&i| i as usize >= v.len()) {
        return Err("triangle index out of range".into());
    }
    Ok(obj(e.store(Mesh::new(v, f, name))))
}

fn export(e: &mut Engine, a: &mut Args) -> Res {
    let path = a.s("path")?;
    let items = list(a.value("items")?)?;
    let meshes: Vec<Mesh> = items.iter().map(|x| e.placed(x)).collect::<Result<_, _>>()?;
    let io = |m: &Mesh| meshio::Mesh { vertices: m.v.clone(), triangles: m.f.clone(), name: m.name.clone() };
    let bytes = if path.to_lowercase().ends_with(".3mf") {
        meshio::write_3mf_bytes(&meshes.iter().map(io).collect::<Vec<_>>(), "millimeter")
    } else {
        meshio::write_stl_bytes(&[io(&boolean::combine(&meshes, &stem(&path)))])
    };
    std::fs::write(&path, bytes).map_err(|err| format!("could not write {path}: {err}"))?;
    Ok(json!({"path": path_str(&path), "objects": meshes.len(), "triangles": meshes.iter().map(|m| m.f.len()).sum::<usize>()}))
}

pub fn list(v: Value) -> Result<Vec<Value>, String> {
    match v {
        Value::Array(a) => Ok(a),
        _ => Err("expected a list".into()),
    }
}

fn params(a: &mut Args) -> Result<Map<String, Value>, String> {
    match a.take("params") {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m),
        _ => Err("params must be an object".into()),
    }
}

// --- made from settings ---------------------------------------------------------------------

/// Generated solids are valid by construction, so no health check; "recipe" echoes what made
/// them so the app can offer to change it later.
fn generated(e: &mut Engine, m: Mesh, recipe: Value) -> Value {
    let n = m.f.len();
    let mut out = e.store(m);
    out.insert("health".into(), json!({"valid": true, "summary": format!("{} triangles, valid", commas(n)), "shells": null}));
    out.insert("recipe".into(), recipe);
    obj(out)
}

fn checked(e: &mut Engine, m: Mesh) -> Value {
    let h = health(&m, None);
    let mut out = e.store(m);
    out.insert("health".into(), h);
    obj(out)
}

/// The primitive shapes, their settings and defaults (as the Python functions had them).
const SHAPES: &[(&str, &[(&str, f64)])] = &[
    ("box", &[("x", 20.0), ("y", 20.0), ("z", 20.0)]),
    ("cylinder", &[("radius", 10.0), ("height", 20.0), ("segments", 64.0), ("top_radius", f64::NAN)]),
    ("cone", &[("radius", 10.0), ("height", 20.0), ("segments", 64.0)]),
    ("sphere", &[("radius", 10.0), ("segments", 64.0)]),
    ("torus", &[("radius", 15.0), ("tube", 5.0), ("segments", 64.0), ("sides", 32.0)]),
    ("rounded_box", &[("x", 20.0), ("y", 20.0), ("z", 20.0), ("radius", 3.0), ("segments", 32.0)]),
    ("tube", &[("diameter", 20.0), ("wall", 2.0), ("height", 20.0), ("segments", 96.0)]),
    ("polygon", &[("sides", 6.0), ("side", 10.0), ("height", 10.0)]),
];

/// Shapes with settings the editor can change later (their settings travel as a recipe).
const SHAPE_SETTINGS: &[(&str, &[&str])] = &[("rounded_box", &["x", "y", "z", "radius"]), ("tube", &["diameter", "wall", "height"]), ("polygon", &["sides", "side", "height"])];

/// A regular polygon's name by its number of sides.
pub fn polygon_name(sides: usize) -> String {
    match sides {
        3 => "Triangle".into(),
        4 => "Square".into(),
        5 => "Pentagon".into(),
        6 => "Hexagon".into(),
        7 => "Heptagon".into(),
        8 => "Octagon".into(),
        10 => "Decagon".into(),
        12 => "Dodecagon".into(),
        n => format!("{n}-sided prism"),
    }
}

/// A prism on a regular polygon (every side `side` long), `height` tall, centred, with one side
/// lying along X at the front (-Y), so it sits square on the plate in the top view.
fn polygon(sides: f64, side: f64, height: f64) -> Result<forms::Solid, String> {
    if !(sides.fract() == 0.0 && (3.0..=1000.0).contains(&sides)) {
        return Err("a regular polygon needs a whole number of sides, 3 to 1000".into());
    }
    if !(side > 0.0 && height > 0.0) {
        return Err("the side length and height must be more than 0".into());
    }
    let n = sides as usize;
    let r = side / (2.0 * (std::f64::consts::PI / sides).sin());
    let mut m = forms::shapes::cylinder(r, height, n, None, &polygon_name(n));
    // the first corner is on +X: turn so the side between the first two corners faces -Y
    let t = -std::f64::consts::FRAC_PI_2 - std::f64::consts::PI / sides;
    let (c, s) = (t.cos(), t.sin());
    for p in &mut m.v {
        *p = [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]];
    }
    Ok(m)
}

fn shape(e: &mut Engine, a: &mut Args) -> Res {
    let kind = a.s("kind")?;
    let given = params(a)?;
    let Some((_, defaults)) = SHAPES.iter().find(|(k, _)| *k == kind) else {
        return Err(format!("unknown shape {}", repr(&kind)));
    };
    let mut vals: Vec<f64> = defaults.iter().map(|(_, d)| *d).collect();
    for (k, v) in &given {
        let i = defaults.iter().position(|(n, _)| n == k).ok_or_else(|| format!("{kind}() got an unexpected keyword argument {}", repr(k)))?;
        vals[i] = args::float(v)?;
    }
    let seg = |x: f64| x.max(3.0) as usize;
    let m = match kind.as_str() {
        "box" => forms::shapes::cube(vals[0], vals[1], vals[2]),
        "cylinder" => {
            let top = if vals[3].is_nan() && !given.contains_key("top_radius") { vals[0] } else { vals[3] };
            forms::shapes::cylinder(vals[0], vals[1], seg(vals[2]), Some(top), "Cylinder")
        }
        "cone" => forms::shapes::cone(vals[0], vals[1], seg(vals[2])),
        "sphere" => forms::shapes::sphere(vals[0], seg(vals[1])),
        "torus" => forms::shapes::torus(vals[0], vals[1], seg(vals[2]), seg(vals[3])),
        "rounded_box" => forms::shapes::rounded_box(vals[0], vals[1], vals[2], vals[3], seg(vals[4]))?,
        "polygon" => polygon(vals[0], vals[1], vals[2])?,
        _ => forms::shapes::tube(vals[0], vals[1], vals[2], seg(vals[3]))?,
    };
    let m = mesh_of(m);
    if let Some((_, keys)) = SHAPE_SETTINGS.iter().find(|(k, _)| *k == kind) {
        let mut recipe = Map::new();
        recipe.insert("kind".into(), json!("shape"));
        recipe.insert("shape".into(), json!(kind));
        for k in *keys {
            let i = defaults.iter().position(|(n, _)| n == k).unwrap();
            recipe.insert(k.to_string(), json!(vals[i]));
        }
        return Ok(generated(e, m, obj(recipe)));
    }
    Ok(obj(e.store(m)))
}

fn fonts_list() -> Res {
    let mut families: Vec<(String, Vec<String>)> = Vec::new();
    for f in fonts::list_fonts() {
        match families.iter_mut().find(|(k, _)| *k == f.family) {
            Some((_, s)) => s.push(f.style.clone()),
            None => families.push((f.family.clone(), vec![f.style.clone()])),
        }
    }
    Ok(Value::Array(families.into_iter().map(|(k, v)| json!({"family": k, "styles": v})).collect()))
}

fn text(e: &mut Engine, a: &mut Args) -> Res {
    let text = a.s("text")?;
    let family = a.s_or("family", "Arial");
    let style = a.s_or("style", "Bold");
    let size = a.f_or("size", 10.0)?;
    let depth = a.f_or("depth", 2.0)?;
    let spacing = a.f_or("spacing", 0.0)?;
    let align = a.s_or("align", "center");
    let m = fonts::text_solid(&text, &family, &style, size, depth, spacing, &align)?;
    let recipe = json!({"kind": "text", "text": text, "family": family, "style": style, "size": size, "depth": depth,
                        "spacing": spacing, "align": align});
    Ok(generated(e, mesh_of(m), recipe))
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|err| format!("could not read {path}: {err}"))
}

fn image(e: &mut Engine, a: &mut Args) -> Res {
    let path = a.s("path")?;
    let mode = a.s_or("mode", "outline");
    let width = a.f_or("width", 50.0)?;
    let depth = a.f_or("depth", 2.0)?;
    let threshold = a.f_or("threshold", 0.5)?;
    let invert = a.b_or("invert", false);
    let smoothing = a.f_or("smoothing", 1.0)?;
    let base = a.f_or("base", 0.8)?;
    let height = a.f_or("height", 2.2)?;
    let resolution = a.f_or("resolution", 0.25)?;
    let st = stem(&path);
    match mode.as_str() {
        "plate" => {
            // the picture shown on a flat plate
            let data = read(&path)?;
            let m = pictures::solids::plate(&data, width, depth, &st)?;
            let mut out = generated(e, mesh_of(m), json!({"kind": "image", "mode": mode, "path": path, "width": width, "depth": depth}));
            out["picture"] = json!(pictures::data_url(&data, 1024, 88)?);
            Ok(out)
        }
        "outline" => {
            let data = read(&path)?;
            let shapes = makers::cookie::outline_shapes(&data, width, threshold, invert, smoothing, 600)?;
            let m = forms::profile::solid(&shapes, depth, &st)?;
            let recipe = json!({"kind": "image", "mode": mode, "path": path, "width": width, "depth": depth, "threshold": threshold,
                                "invert": invert, "smoothing": smoothing});
            Ok(generated(e, mesh_of(m), recipe))
        }
        "relief" | "lithophane" => {
            let data = read(&path)?;
            let m = pictures::solids::relief(&data, width, base, height, mode == "lithophane", resolution, 800, &format!("{st} {}", if mode == "lithophane" { "lithophane" } else { "relief" }))?;
            let recipe = json!({"kind": "image", "mode": mode, "path": path, "width": width, "base": base, "height": height, "resolution": resolution});
            Ok(generated(e, mesh_of(m), recipe))
        }
        _ => Err(format!("unknown image mode {}", repr(&mode))),
    }
}

fn svg_outline(a: &mut Args) -> Res {
    let path = a.s("path")?;
    let width = a.f_truthy("width")?;
    let shapes = svg_shapes(&path, width)?;
    Ok(json!({"name": stem(&path), "shapes": shapes_out(&shapes)}))
}

/// An SVG's filled area as 2D shapes in mm, centred: at its own size or `width` mm across.
fn svg_shapes(path: &str, width: Option<f64>) -> Result<Vec<Shape>, String> {
    let bytes = read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    svgfile::svg_outline(text.trim_start_matches('\u{feff}'), width)
}

fn svg(e: &mut Engine, a: &mut Args) -> Res {
    let path = a.s("path")?;
    let depth = a.f_or("depth", 2.0)?;
    let width = a.f_truthy("width")?;
    let m = forms::profile::solid(&svg_shapes(&path, width)?, depth, &stem(&path))?;
    Ok(generated(e, mesh_of(m), json!({"kind": "svg", "path": path, "depth": depth, "width": width})))
}

fn shapes2d(a: &mut Args) -> Res {
    let op = a.s("op")?;
    let first = shapes_in(&a.value("a")?)?;
    let others = list(a.value("b")?)?;
    let o = match op.as_str() {
        "union" => forms::profile::Op::Union,
        "subtract" => forms::profile::Op::Subtract,
        "intersect" => forms::profile::Op::Intersect,
        _ => return Err(format!("unknown operation {}", repr(&op))),
    };
    let mut out = first;
    for other in &others {
        out = forms::profile::boolean(&out, &shapes_in(other)?, o, 1e-6);
    }
    if out.is_empty() {
        return Err(if op == "intersect" { "the selected shapes have no area in common" } else { "nothing is left" }.into());
    }
    Ok(shapes_out(&out))
}

fn extrude(e: &mut Engine, a: &mut Args) -> Res {
    let shapes = shapes_in(&a.value("shapes")?)?;
    let height = a.f("height")?;
    let name = a.s_or("name", "");
    let twist = a.f_or("twist", 0.0)?;
    let scale = a.f_or("scale", 1.0)?;
    let m = if twist != 0.0 || scale != 1.0 {
        forms::stations::twisted_extrude(&shapes, height, twist, scale, &name)?
    } else {
        forms::profile::solid(&shapes, height, &name)?
    };
    Ok(checked(e, mesh_of(m)))
}

fn loft(e: &mut Engine, a: &mut Args) -> Res {
    let bottom = shapes_in(&a.value("bottom")?)?;
    let top = shapes_in(&a.value("top")?)?;
    let height = a.f("height")?;
    let name = a.s_or("name", "");
    Ok(checked(e, mesh_of(forms::stations::loft(&bottom, &top, height, &name)?)))
}

fn sweep(e: &mut Engine, a: &mut Args) -> Res {
    let profile = shapes_in(&a.value("profile")?)?;
    let path = shapes_in(&a.value("path")?)?;
    let name = a.s_or("name", "");
    Ok(checked(e, mesh_of(forms::stations::sweep(&profile, &path, &name)?)))
}

fn revolve(e: &mut Engine, a: &mut Args) -> Res {
    let shapes = shapes_in(&a.value("shapes")?)?;
    let point = p2(&a.value("axis_point")?)?;
    let dir = p2(&a.value("axis_dir")?)?;
    let angle = a.f_or("angle", 360.0)?;
    let segments = a.i_or("segments", 64)?;
    let upright = a.b_or("upright", true);
    let name = a.s_or("name", "");
    let m = forms::revolve::revolve(&shapes, point, dir, angle, segments.max(0) as usize, upright, &name)?;
    Ok(checked(e, mesh_of(m)))
}

fn hull(e: &mut Engine, a: &mut Args) -> Res {
    // the convex solid around the placed objects together
    let items = list(a.value("items")?)?;
    let name = a.s_or("name", "");
    let mut pts = Vec::new();
    for x in &items {
        pts.extend(e.placed(x)?.v);
    }
    let m = forms::shapes::convex_hull(&pts, if name.is_empty() { "Hull" } else { &name })?;
    Ok(checked(e, mesh_of(m)))
}

/// The two walls, the edge and the settings a hinge is asked for with.
fn hinge_args(e: &mut Engine, a: &mut Args) -> Result<(Mesh, Mesh, P3, P3, crate::hinge::Spec, (String, String)), String> {
    let (wa, wb) = (a.value("a")?, a.value("b")?);
    let edge = list(a.value("edge")?)?;
    if edge.len() != 2 {
        return Err("the edge needs its two ends".into());
    }
    let (ea, eb) = (p3(&edge[0])?, p3(&edge[1])?);
    let d = crate::hinge::Spec::default();
    let spec = crate::hinge::Spec {
        pin: a.f_or("pin", d.pin)?,
        pin_clearance: a.f_or("pin_clearance", d.pin_clearance)?,
        knuckle: a.f_blank("knuckle")?,
        count: a.f_blank("count")?.map(|n| n.round().max(0.0) as usize),
        gap: a.f_or("gap", d.gap)?,
        clearance: a.f_or("clearance", d.clearance)?,
        placement: crate::hinge::Placement::parse(&a.s_or("placement", "corner"))?,
    };
    let (ma, mb) = (e.placed(&wa)?, e.placed(&wb)?);
    let names = (a.s_or("name_a", &ma.name), a.s_or("name_b", &mb.name));
    Ok((ma, mb, ea, eb, spec, names))
}

fn layout_json(h: &crate::hinge::Layout) -> Value {
    json!({
        "point": h.point, "dir": h.dir, "from": h.from, "to": h.to, "angle": h.angle,
        "knuckle": h.knuckle, "count": h.count, "open": h.open, "min_knuckle": h.min_knuckle,
        "knuckles": h.knuckles, "warnings": h.warnings,
    })
}

fn overlaps(e: &mut Engine, a: &mut Args) -> Res {
    // how much each pair of objects shares (mm^3), nothing made: {items, pairs: [[i, j], ...]}
    let items = list(a.value("items")?)?;
    let meshes: Vec<Mesh> = items.iter().map(|x| e.placed(x)).collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for p in list(a.value("pairs")?)? {
        let p = list(p)?;
        let ij = [0, 1].map(|k| p.get(k).and_then(|v| args::int(v).ok()).map(|v| v as usize));
        let (Some(i), Some(j)) = (ij[0], ij[1]) else { return Err("a pair is two object numbers".into()) };
        let (Some(mi), Some(mj)) = (meshes.get(i), meshes.get(j)) else { return Err("no such object in the pair".into()) };
        out.push(json!(crate::manifold_ops::overlap(mi, mj)?));
    }
    Ok(json!(out))
}

fn hinge_plan(e: &mut Engine, a: &mut Args) -> Res {
    // where the hinge would go and its knuckles, without making it (for the preview)
    let (ma, mb, ea, eb, spec, names) = hinge_args(e, a)?;
    Ok(layout_json(&crate::hinge::plan(&ma, &mb, ea, eb, &spec, (&names.0, &names.1))?))
}

fn hinge_make(e: &mut Engine, a: &mut Args) -> Res {
    // a pinned hinge between two walls along an edge: both walls back with their knuckles
    let (ma, mb, ea, eb, spec, names) = hinge_args(e, a)?;
    let h = crate::hinge::make(&ma, &mb, ea, eb, &spec, (&names.0, &names.1))?;
    let info = layout_json(&h.layout);
    Ok(json!({"a": checked(e, h.a), "b": checked(e, h.b), "hinge": info}))
}

fn edge_partners(e: &mut Engine, a: &mut Args) -> Res {
    // which of the placed objects lie along the edge from a to b, and over what stretch of it
    let (pa, pb) = (p3(&a.value("a")?)?, p3(&a.value("b")?)?);
    let tol = a.f_or("tol", 0.05)?;
    let items = list(a.value("items")?)?;
    let mut out = Vec::new();
    for (i, x) in items.iter().enumerate() {
        if let Some((t0, t1, gap)) = crate::hinge::shared_run(&e.placed(x)?, pa, pb, tol) {
            out.push(json!({"index": i, "t0": t0, "t1": t1, "gap": gap}));
        }
    }
    Ok(json!(out))
}

fn shell(e: &mut Engine, a: &mut Args) -> Res {
    // a hollow hull around the placed objects: the inside wall at least `standoff` from them,
    // the wall at least `thickness` thick
    let items = list(a.value("items")?)?;
    let thickness = a.f("thickness")?;
    let standoff = a.f_or("standoff", 0.0)?;
    let bottom = match a.s_or("bottom", "rounded").as_str() {
        "rounded" => Bottom::Rounded,
        "flat" => Bottom::Flat,
        "open" => Bottom::Open,
        b => return Err(format!("unknown bottom {b:?}: rounded, flat or open")),
    };
    let name = a.s_or("name", "");
    let name = if name.is_empty() { "Shell" } else { &name };
    let mut pts = Vec::new();
    for x in &items {
        pts.extend(e.placed(x)?.v);
    }
    let m = hollow_hull(&pts, thickness, standoff, bottom, name)?;
    Ok(checked(e, m))
}

/// Unit directions spread evenly over the sphere (a Fibonacci spiral).
fn sphere_dirs(n: usize) -> Vec<P3> {
    let g = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..n).map(|i| {
        let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
        let r = (1.0 - z * z).sqrt();
        let t = g * i as f64;
        [r * t.cos(), r * t.sin(), z]
    }).collect()
}

/// The sphere directions grown hulls use, and how far out the polyhedron they make reaches at
/// its faces (1 at its corners).
fn grow_dirs() -> &'static (Vec<P3>, f64) {
    static DIRS: std::sync::OnceLock<(Vec<P3>, f64)> = std::sync::OnceLock::new();
    DIRS.get_or_init(|| {
        let dirs = sphere_dirs(162);
        let unit = forms::shapes::convex_hull(&dirs, "").expect("sphere directions have a hull");
        let inradius = unit.f.iter().map(|t| {
            let [a, b, c] = t.map(|i| unit.v[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            ((n[0] * a[0] + n[1] * a[1] + n[2] * a[2]) / l).abs()
        }).fold(f64::INFINITY, f64::min);
        (dirs, inradius)
    })
}

/// The hull of `pts` grown by `d` in every direction, never less: the hull of every hull corner
/// moved out along each sphere direction, scaled so the polyhedron those directions make holds
/// a ball of radius `d`. The hull of A + B is hull A + hull B, so the result holds the hull grown
/// by a ball of `d`, and reaches at most `reach(d)` out.
pub fn grown(pts: &[P3], d: f64) -> Result<Mesh, String> {
    let corners = forms::shapes::convex_hull(pts, "")?.v;
    if d <= 0.0 {
        return Ok(mesh_of(forms::shapes::convex_hull(&corners, "")?));
    }
    let (dirs, inradius) = grow_dirs();
    let s = d / inradius;
    let mut out = Vec::with_capacity(corners.len() * dirs.len());
    for c in &corners {
        for u in dirs {
            out.push([c[0] + s * u[0], c[1] + s * u[1], c[2] + s * u[2]]);
        }
    }
    Ok(mesh_of(forms::shapes::convex_hull(&out, "")?))
}

/// The furthest a hull grown by `d` reaches out from the hull.
pub fn reach(d: f64) -> f64 {
    if d > 0.0 { d / grow_dirs().1 } else { 0.0 }
}

/// How a shell ends underneath.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bottom {
    /// Closed and rounded like the rest of the shell.
    Rounded,
    /// Closed, cut flat below the inside wall so the floor is still at least the thickness.
    Flat,
    /// Cut off level with the objects' lowest point: a cover that sits over them on the plate.
    Open,
}

/// A hollow shell around `pts`: everything between the hull grown by `standoff` (the inside
/// wall) and the hull grown far enough that the wall is at least `thickness` thick, ending
/// underneath as `bottom` says.
pub fn hollow_hull(pts: &[P3], thickness: f64, standoff: f64, bottom: Bottom, name: &str) -> Result<Mesh, String> {
    if !(thickness > 0.0) {
        return Err("the thickness must be more than 0".into());
    }
    if !(standoff >= 0.0) {
        return Err("the internal standoff can't be negative".into());
    }
    let inner = grown(pts, standoff)?;
    let outer = grown(pts, reach(standoff) + thickness)?;
    let shell = crate::manifold_ops::boolean(&[outer], &[inner], crate::boolean::Op::Subtract, name)?;
    let low = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let level = match bottom {
        Bottom::Rounded => return Ok(shell),
        // the inside wall reaches at most reach(standoff) below the objects
        Bottom::Flat => low - reach(standoff) - thickness,
        Bottom::Open => low,
    };
    match crate::manifold_ops::cut(&shell, [0.0, 0.0, level], [0.0, 0.0, 1.0])? {
        Some((above, _)) => Ok(Mesh::new(above.v, above.f, name)),
        None => Ok(shell),
    }
}

fn hull2d(a: &mut Args) -> Res {
    // the convex outline around sets of 2D shapes, as one 2D shape
    let sets = list(a.value("shapes_sets")?)?;
    let mut pts = Vec::new();
    for s in &sets {
        for sh in shapes_in(s)? {
            pts.extend(sh.outer);
        }
    }
    let r = forms::shapes::convex_hull_2d(&pts)?;
    Ok(json!([[r, []]]))
}

/// Gear settings in, settings echoed: whole numbers stay whole.
fn gear_params(given: &Map<String, Value>, whole: &[&str]) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for (k, v) in given {
        if v.is_null() {
            continue;
        }
        out.insert(k.clone(), if whole.contains(&k.as_str()) { json!(args::int(v)?) } else { json!(args::float(v)?) });
    }
    Ok(out)
}

/// Each setting of a gear-like part with its default (None: no default).
fn pick(p: &Map<String, Value>, names: &[(&str, Option<f64>)], what: &str) -> Result<Vec<Option<f64>>, String> {
    if let Some(k) = p.keys().find(|k| !names.iter().any(|(n, _)| n == k)) {
        return Err(format!("{what}() got an unexpected keyword argument {}", repr(k)));
    }
    Ok(names.iter().map(|(n, d)| p.get(*n).and_then(Value::as_f64).or(*d)).collect())
}

fn gear(e: &mut Engine, a: &mut Args) -> Res {
    // spur / helical gear, rack, worm or worm wheel; editable later
    let kind = a.s("type")?;
    let p = gear_params(&params(a)?, &["teeth", "starts"])?;
    let int = |x: Option<f64>| x.unwrap_or(0.0) as i64;
    let v = |x: Option<f64>| x.unwrap_or(0.0);
    let m = match kind.as_str() {
        "spur" => {
            let s = pick(&p, &[("module", Some(2.0)), ("teeth", Some(20.0)), ("thickness", Some(8.0)), ("bore", Some(5.0)),
                               ("pressure_angle", Some(20.0)), ("helix_angle", Some(0.0)), ("backlash", Some(0.1))], "spur_gear")?;
            forms::gears::spur_gear(v(s[0]), int(s[1]), v(s[2]), v(s[3]), v(s[4]), v(s[5]), v(s[6]))?
        }
        "rack" => {
            let s = pick(&p, &[("module", Some(2.0)), ("teeth", Some(10.0)), ("thickness", Some(8.0)), ("base", Some(5.0)),
                               ("pressure_angle", Some(20.0)), ("backlash", Some(0.1)), ("clearance", Some(0.25))], "rack")?;
            forms::gears::rack(v(s[0]), int(s[1]), v(s[2]), v(s[3]), v(s[4]), v(s[5]), v(s[6]))?
        }
        "worm" => {
            let s = pick(&p, &[("module", Some(2.0)), ("pitch_diameter", Some(20.0)), ("length", Some(30.0)), ("starts", Some(1.0)),
                               ("bore", Some(5.0)), ("pressure_angle", Some(20.0)), ("clearance", Some(0.25))], "worm")?;
            forms::gears::worm(v(s[0]), v(s[1]), v(s[2]), int(s[3]), v(s[4]), v(s[5]), v(s[6]))?
        }
        "worm_wheel" => {
            let s = pick(&p, &[("module", Some(2.0)), ("teeth", Some(30.0)), ("thickness", Some(8.0)), ("bore", Some(5.0)),
                               ("worm_diameter", Some(20.0)), ("starts", Some(1.0)), ("pressure_angle", Some(20.0))], "worm_wheel")?;
            forms::gears::worm_wheel(v(s[0]), int(s[1]), v(s[2]), v(s[3]), v(s[4]), int(s[5]), v(s[6]))?
        }
        _ => return Err(format!("unknown gear type {}", repr(&kind))),
    };
    let mut recipe = Map::new();
    recipe.insert("kind".into(), json!("gear"));
    recipe.insert("type".into(), json!(kind));
    recipe.extend(p);
    Ok(generated(e, mesh_of(m), obj(recipe)))
}

fn thread(e: &mut Engine, a: &mut Args) -> Res {
    // threaded rod, hex bolt, socket head cap screw or nut (ISO metric); editable later
    let kind = a.s("type")?;
    let p = gear_params(&params(a)?, &[])?;
    let v = |x: Option<f64>| x.unwrap_or(0.0);
    let m = match kind.as_str() {
        "rod" | "bolt" => {
            let mut names = vec![("diameter", Some(8.0)), ("pitch", Some(1.25)), ("length", Some(20.0)), ("clearance", Some(0.2)),
                                 ("head_height", None), ("across_flats", None)];
            if kind == "rod" {
                names.push(("head", Some(0.0)));
            } else if p.contains_key("head") {
                return Err("threaded_rod() got multiple values for keyword argument 'head'".into());
            }
            let s = pick(&p, &names, "threaded_rod")?;
            let head = kind == "bolt" || s.get(6).copied().flatten().is_some_and(|x| x != 0.0);
            forms::gears::threaded_rod(v(s[0]), v(s[1]), v(s[2]), v(s[3]), head, s[4], s[5])?
        }
        "socket" => {
            let s = pick(&p, &[("diameter", Some(8.0)), ("pitch", Some(1.25)), ("length", Some(20.0)), ("clearance", Some(0.2)),
                               ("head_diameter", None), ("key", None)], "cap_screw")?;
            forms::gears::cap_screw(v(s[0]), v(s[1]), v(s[2]), v(s[3]), s[4], s[5])?
        }
        "nut" => {
            let s = pick(&p, &[("diameter", Some(8.0)), ("pitch", Some(1.25)), ("height", None), ("across_flats", None), ("clearance", Some(0.2))], "nut")?;
            forms::gears::nut(v(s[0]), v(s[1]), s[2], s[3], v(s[4]))?
        }
        _ => return Err(format!("unknown thread type {}", repr(&kind))),
    };
    let mut recipe = Map::new();
    recipe.insert("kind".into(), json!("thread"));
    recipe.insert("type".into(), json!(kind));
    recipe.extend(p);
    Ok(generated(e, mesh_of(m), obj(recipe)))
}

fn make(e: &mut Engine, a: &mut Args) -> Res {
    // a part (or a box and its lid...) from a maker; each result carries a recipe so it can be
    // changed later. `shapes`: the 2D shapes an outline maker uses instead of a picture.
    let maker = a.s("maker")?;
    let values = params(a)?;
    let shapes = a.take("shapes").filter(args::truthy);
    let schema = makers::schema();
    let entry = schema.as_array().and_then(|l| l.iter().find(|m| m["id"] == json!(maker)));
    let Some(entry) = entry else {
        return Err(format!("unknown maker {}", repr(&maker)));
    };
    let outline = shapes.as_ref().map(shapes_in).transpose()?;
    let inputs = makers::Inputs { shapes: if entry["outline"] == json!(true) { outline } else { None } };
    let (meshes, used) = makers::build(&maker, &values, &inputs)?;
    let mut out = Vec::new();
    for (i, m) in meshes.into_iter().enumerate() {
        let color = m.color;
        let mut res = e.store(mesh_of(m));
        if let Some(c) = color {
            res.insert("color".into(), json!(c));
        }
        // (and what it is, so a remade set's parts are matched to their predecessors by it: one
        // more or fewer part, a hat put on, must not shift a part into another one's place)
        let mut recipe = json!({"kind": "maker", "maker": maker, "params": used, "part": i, "label": res.get("name").cloned().unwrap_or(Value::Null)});
        if let Some(s) = &shapes {
            recipe["shapes"] = s.clone();
        }
        res.insert("recipe".into(), recipe);
        out.push(obj(res));
    }
    Ok(Value::Array(out))
}

fn figure_rig(a: &mut Args) -> Res {
    // a figure's skeleton and bare body, for the editor to pose live (the pose editor); arrays as
    // base64: f32 positions, u32 triangles, four u16 joints and four f32 weights a vertex
    let values = params(a)?;
    let (r, from, standing) = makers::figure_rig(&values)?;
    let b64 = |bytes: Vec<u8>| crate::b64::encode(&bytes);
    let f32s = |xs: Vec<f64>| b64(xs.into_iter().flat_map(|x| (x as f32).to_le_bytes()).collect());
    let tr = |l: &[([f64; 3], [f64; 4], [f64; 3])]| l.iter().map(|(t, q, s)| json!({"t": t, "q": q, "s": s})).collect::<Vec<_>>();
    Ok(json!({
        "names": r.names,
        "parent": r.parent,
        "base": r.base.iter().map(|m| m.to_vec()).collect::<Vec<_>>(),
        "rest": r.rest.iter().map(|m| m.to_vec()).collect::<Vec<_>>(),
        "local": tr(&r.local),
        "from_local": tr(&r.from),
        "from": from.map(|(c, m)| json!({"clip": c, "moment": m})),
        // a standing figure: the editor opens on its standing pose, and Reset goes back to it
        "standing": standing,
        "pelvis_scale": r.pelvis_scale,
        "count": r.positions.len(),
        "positions": f32s(r.positions.iter().flatten().copied().collect()),
        "tris": b64(r.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect()),
        "skin_joints": b64(r.skin.iter().flatten().flat_map(|(j, _)| j.to_le_bytes()).collect()),
        "skin_weights": f32s(r.skin.iter().flatten().map(|(_, w)| *w).collect()),
    }))
}

fn figure_glb(a: &mut Args) -> Res {
    // a figure's bare body, rigged (skeleton and skin weights), as a .glb file at `path`
    let values = params(a)?;
    let path = a.s("path")?;
    let (bytes, triangles, joints) = makers::figure_glb(&values)?;
    std::fs::write(&path, &bytes).map_err(|err| format!("could not write {path}: {err}"))?;
    Ok(json!({"path": path_str(&path), "bytes": bytes.len(), "triangles": triangles, "joints": joints}))
}

fn figure_fit(a: &mut Args) -> Res {
    // a figure's settings fitted to a person's measurements ("want": tape key -> metres)
    let values = params(a)?;
    let want: Vec<(String, f64)> = match a.take("want") {
        Some(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| v.as_f64().map(|x| (k, x))).collect(),
        _ => return Err("want must be an object of measurements".into()),
    };
    let (out, report) = makers::figure_fit(&values, &want)?;
    Ok(json!({
        "params": out,
        "report": report.into_iter().map(|(k, w, g, ok, why)| json!({"key": k, "want": w, "got": g, "reached": ok, "why": why})).collect::<Vec<_>>(),
    }))
}

fn figure_preview(a: &mut Args) -> Res {
    // a figure's bare body as posed, in mm, not made solid: quick, for a live view (FigureBuilder);
    // base64 f32 positions and u32 triangles (not kept in the engine)
    let values = params(a)?;
    let (v, t, measures, tape) = makers::figure_preview(&values)?;
    let b64 = |bytes: Vec<u8>| crate::b64::encode(&bytes);
    Ok(json!({
        "count": v.len(),
        "positions": b64(v.iter().flatten().flat_map(|x| (*x as f32).to_le_bytes()).collect()),
        "tris": b64(t.iter().flatten().flat_map(|i| i.to_le_bytes()).collect()),
        // the body's measurements, metres at life size (see figures::measure)
        "measures": measures.into_iter().map(|(k, m)| (k.to_string(), json!(m))).collect::<Map<String, Value>>(),
        // a tailor's measurements (metres): the measurement sheet
        "tape": tape.into_iter().map(|(k, label, m)| json!({"key": k, "label": label, "m": m})).collect::<Vec<_>>(),
    }))
}

fn offset2d(a: &mut Args) -> Res {
    // grow / shrink each set of 2D shapes, or round its corners; a list of results per set
    let sets = list(a.value("shapes_sets")?)?;
    let delta = a.f_or("delta", 0.0)?;
    let round_radius = a.f_or("round_radius", 0.0)?;
    let mut out = Vec::new();
    for s in &sets {
        let s = shapes_in(s)?;
        let r = if round_radius != 0.0 { forms::profile::round_corners(&s, round_radius)? } else { forms::profile::offset(&s, delta, 1e-6)? };
        out.push(shapes_out(&r));
    }
    Ok(Value::Array(out))
}

// --- surfaces -------------------------------------------------------------------------------

fn texture(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    // wrap a texture around a placed object (in the world, so "bottom" is the plate side)
    let m = e.placed(&a.value("item")?)?;
    let pattern = a.s_or("pattern", "knurl");
    let size = a.f_or("size", 4.0)?;
    let depth = a.f_or("depth", 0.6)?;
    let detail = a.f_truthy("detail")?;
    let mapping = a.s_or("mapping", "box");
    let rotate = a.f_or("rotate", 0.0)?;
    let image = a.take("image").filter(args::truthy).map(|v| args::string(&v));
    let invert = a.b_or("invert", false);
    let smooth_bottom = a.b_or("smooth_bottom", true);
    let smooth_top = a.b_or("smooth_top", false);
    let faces: Option<Vec<i64>> = match a.take("faces") {
        None | Some(Value::Null) => None,
        Some(v) => Some(list(v)?.iter().map(args::int).collect::<Result<_, _>>()?),
    };
    let region_angle = a.f_or("region_angle", 30.0)?;
    let pat = match &image {
        Some(p) => texture::Pattern::Picture(texture::patterns::Picture::load(&read(p)?, invert, 1024)?),
        None => texture::Pattern::named(&pattern, invert)?,
    };
    let o = texture::Options { size, depth, detail, mapping: &mapping, rotate, smooth_bottom, smooth_top, flat_angle: 30.0, faces: faces.as_deref(), region_angle };
    let (v, f, log) = texture::texture(&m.v, &m.f, &pat, &o, &mut |x| progress(x, None))?;
    let mut res = e.store(Mesh::new(v, f, m.name.clone()));
    res.insert("notes".into(), json!(log.notes));
    res.insert("detail".into(), json!(log.detail));
    Ok(obj(res))
}

fn texture_region(e: &mut Engine, a: &mut Args) -> Res {
    // the triangles a texture limited to the picked faces would cover (base64 uint32)
    let m = e.get(&a.value("id")?)?;
    let faces: Vec<i64> = list(a.value("faces")?)?.iter().map(args::int).collect::<Result<_, _>>()?;
    let angle = a.f_or("angle", 30.0)?;
    let r = texture::region(&m.v, &m.f, &faces, angle)?;
    let sel: Vec<u32> = r.iter().enumerate().filter(|(_, x)| **x).map(|(i, _)| i as u32).collect();
    Ok(json!({"faces": crate::b64::u32s(&sel), "count": sel.len()}))
}

// --- heads (scans): closed rebuild, mirror, front/side profiles; in the world frame ------------

fn reshaped(e: &mut Engine, m: Mesh, notes: Vec<String>) -> Value {
    let mut out = checked(e, m);
    out["notes"] = json!(notes);
    out
}

fn head_measure(e: &mut Engine, a: &mut Args) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let controls = a.i_or("controls", 7)?;
    let r = headscan::measure(&m.v, &m.f, controls.max(0) as usize, 90)?;
    Ok(json!({"z0": r.z0, "height": r.height, "t": r.t, "xmin": r.xmin, "xmax": r.xmax, "ymin": r.ymin, "ymax": r.ymax,
              "controls": r.controls, "cx": r.cx, "cy": r.cy, "width": r.width, "depth": r.depth, "breadth": r.breadth,
              "length": r.length, "circumference": r.circumference}))
}

fn head_rebuild(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let resolution = a.f_or("resolution", 2.0)?;
    let flat_bottom = a.b_or("flat_bottom", true);
    let smooth = a.i_or("smooth", 2)?;
    let (v, f, log) = headscan::rebuild(&m.v, &m.f, resolution, flat_bottom, smooth.max(0) as usize, None, &mut |x| progress(x, None))?;
    Ok(reshaped(e, Mesh::new(v, f, m.name.clone()), log.notes))
}

fn head_middle(e: &mut Engine, a: &mut Args) -> Res {
    // the upright mirror plane, then let it tilt to where the two sides match best, if that is
    // closer and still within 10 degrees of upright
    let m = e.placed(&a.value("item")?)?;
    if m.f.is_empty() {
        return Err("the object has no triangles".into());
    }
    let r = headscan::find_middle(&m.v, &m.f);
    let mut out = json!({"point": r.point, "normal": r.normal, "mismatch": r.mismatch, "angle": r.angle});
    let im = inspect::mesh::Mesh::new(&m.v, &m.f);
    let (p, n, rms) = inspect::measure::symmetry(&im, r.point, r.normal, 40);
    let tilt = n[2].abs().min(1.0).asin().to_degrees();
    if tilt <= 10.0 && rms < r.mismatch {
        out["point"] = json!(p);
        out["normal"] = json!(n);
        out["mismatch"] = json!(rms);
        out["tilt"] = json!(tilt);
        out["refined"] = json!(true);
    }
    Ok(out)
}

fn head_section(e: &mut Engine, a: &mut Args) -> Res {
    // round the head at `height` (mm up from its lowest point): circumference, breadth and length
    // of the largest closed loop there
    let item = a.value("item")?;
    let height = a.f("height")?;
    let low = e.placed(&item)?.v.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let z = low + height;
    let s = crate::inspect_cmds::section(e, std::slice::from_ref(&item), [0.0, 0.0, z], [0.0, 0.0, 1.0], None)?;
    let loops: Vec<&Value> = s["loops"].as_array().map(|l| l.iter().filter(|x| x["closed"] == json!(true)).collect()).unwrap_or_default();
    let mut best: Option<&Value> = None;
    for lp in &loops {
        // the first of equals, as max() keeps it
        if best.is_none_or(|b| lp["area"].as_f64().unwrap_or(0.0).abs() > b["area"].as_f64().unwrap_or(0.0).abs()) {
            best = Some(lp);
        }
    }
    let Some(lp) = best else {
        return Err("the head does not reach that height".into());
    };
    let pts: Vec<P2> = lp["points"].as_array().map(|p| p.iter().filter_map(|q| p2(q).ok()).collect()).unwrap_or_default();
    let ptp = |k: usize| pts.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - pts.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    Ok(json!({"height": height, "circumference": lp["length"], "area": lp["area"].as_f64().unwrap_or(0.0).abs(),
              "breadth": ptp(0), "length": ptp(1)}))
}

fn head_mirror(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let point = p3(&a.value("point")?)?;
    let normal = p3(&a.value("normal")?)?;
    let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    let n = normal.map(|x| x / len);
    let keep = boolean::cut(&m, point, n, false, &boolean::RepairOpts::default(), &|f| progress(f, None)).map_err(|(msg, _)| msg)?;
    let Some((keep, _, _)) = keep else {
        return Err("the mirror plane does not go through the object".into());
    };
    let (v, f) = headscan::mirror_join(&keep.v, &keep.f, point, n);
    Ok(reshaped(e, Mesh::new(v, f, m.name.clone()), Vec::new()))
}

fn head_reshape(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let floats = |v: Value| -> Result<Vec<f64>, String> { list(v)?.iter().map(args::float).collect() };
    let width = floats(a.value("width")?)?;
    let depth = floats(a.value("depth")?)?;
    let height_scale = a.f_or("height_scale", 1.0)?;
    let (v, f) = headscan::reshape(&m.v, &m.f, &width, &depth, height_scale, &mut |x| progress(x, None))?;
    Ok(reshaped(e, Mesh::new(v, f, m.name.clone()), Vec::new()))
}

// --- checking and fixing --------------------------------------------------------------------

fn diagnose(e: &mut Engine, a: &mut Args) -> Res {
    let id = a.value("id")?;
    let m = e.get(&id)?;
    let h = health(&m, None);
    if let Ok(k) = args::int(&id) {
        e.valid.insert(k, h["valid"] == json!(true));
    }
    Ok(h)
}

fn repair(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.get(&a.value("id")?)?;
    let opts = boolean::RepairOpts::from_value(a.take("repair"))?;
    let (fixed, log) = boolean::repair_mesh(&m, &opts, &|f| progress(f, None));
    if fixed.f.is_empty() {
        return Err("nothing was left after repair (the mesh had no volume)".into());
    }
    if let Some(why) = opts.moved_too_far(&fixed, &m) {
        return Err(format!("{why}, so nothing was changed"));
    }
    let h = health(&fixed, None);
    let dev = crate::inspect_cmds::deviation_summary(&fixed, &m);
    let mut out = e.store(fixed);
    out.insert("log".into(), json!(log.lines()));
    out.insert("merge_abandoned".into(), json!(log.log.merges_abandoned > 0));
    if log.log.merges_abandoned > 0 {
        out.insert("merge_reasons".into(), json!(opts.why_not_merged(&log)));
    }
    out.insert("health".into(), h);
    out.insert("deviation".into(), dev);
    Ok(obj(out))
}

fn simplify(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.get(&a.value("id")?)?;
    let ratio = a.f_or("ratio", 0.5)?;
    let max_error = a.f_opt("max_error")?;
    let start = m.f.len();
    let target = ((start as f64 * ratio).ceil() as usize).max(4);
    let small = if start <= target {
        (*m).clone()
    } else {
        let (v, f, _) = simplify::simplify(&m.v, &m.f, target, max_error, &mut |x| progress(x, None));
        Mesh::new(v, f, m.name.clone())
    };
    let h = health(&small, None);
    let dev = crate::inspect_cmds::deviation_summary(&small, &m);
    let mut out = e.store(small);
    out.insert("health".into(), h);
    out.insert("deviation".into(), dev);
    Ok(obj(out))
}

fn boolean_cmd(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let op_name = a.s("op")?;
    let ia = list(a.value("a")?)?;
    let ib = list(a.value("b")?)?;
    let name = a.s_or("name", "");
    let op = Op::parse(&op_name)?;
    let opts = boolean::RepairOpts::from_value(a.take("repair"))?;
    let ma: Vec<Mesh> = ia.iter().map(|x| e.placed(x)).collect::<Result<_, _>>()?;
    let mb: Vec<Mesh> = ib.iter().map(|x| e.placed(x)).collect::<Result<_, _>>()?;
    // An operand nobody has checked yet is checked now: Manifold needs solids that do not cross
    // themselves, and a mesh that does is repaired first (see boolean::boolean).
    for x in ia.iter().chain(&ib) {
        if x.get("valid").is_some_and(args::truthy) {
            continue;
        }
        let Some(k) = x.get("id").and_then(|v| args::int(v).ok()) else { continue };
        if e.is_valid(k).is_none() {
            let m = e.get(&json!(k))?;
            let ok = crate::store::health(&m, None).get("valid").is_some_and(args::truthy);
            e.valid.insert(k, ok);
        }
    }
    // Clean operands go to Manifold as they are; the app passes what its health checks found.
    let known = |items: &[Value]| {
        items.iter().all(|x| {
            let id = x.get("id").and_then(|v| args::int(v).ok());
            x.get("valid").is_some_and(args::truthy) || id.and_then(|k| e.is_valid(k)).unwrap_or(false)
        })
    };
    let (out, log) = if ma.len() + mb.len() > 2 {
        // One object at a time into the first (the same solid for every operation): each place
        // they meet gets the boolean's full care, its last resort included, on its own.
        let parts: Vec<Mesh> = ma.iter().chain(&mb).cloned().collect();
        let items: Vec<Value> = ia.iter().chain(&ib).cloned().collect();
        let ok: Vec<bool> = items.iter().map(|x| known(std::slice::from_ref(x))).collect();
        let n = parts.len();
        let mut out = parts[0].clone();
        let mut log = None;
        for (i, other) in parts[1..].iter().enumerate() {
            let prefix = format!("Object {} of {n} · ", i + 2);
            let step = span(progress, i as f64 / (n - 1) as f64, (i + 1) as f64 / (n - 1) as f64, &prefix);
            let (o, l) = boolean::boolean(std::slice::from_ref(&out), std::slice::from_ref(other), op, "", &step, (if i == 0 { ok[0] } else { true }, ok[i + 1]), &opts)?;
            out = o;
            log = Some(l);
            if out.f.is_empty() {
                break;
            }
        }
        (out, log)
    } else {
        let (o, l) = boolean::boolean(&ma, &mb, op, "", progress, (known(&ia), known(&ib)), &opts)?;
        (o, Some(l))
    };
    if out.f.is_empty() {
        return Err(if op == Op::Intersect { "the selected objects have no volume in common" } else { "nothing is left" }.into());
    }
    let mut out = out;
    out.name = if name.is_empty() { ma.first().map(|m| m.name.clone()).unwrap_or_default() } else { name };
    let h = health(&out, log.and_then(|l| l.diagnosis));
    let mut res = e.store(out);
    res.insert("health".into(), h);
    Ok(obj(res))
}

fn cut(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    // each object (in the world) cut with the plane through `point` facing `normal`; per object
    // {"above": mesh or None, "below": ...} for the halves kept, or None if missed
    let items = list(a.value("items")?)?;
    let point = p3(&a.value("point")?)?;
    let normal = p3(&a.value("normal")?)?;
    let keep = a.s_or("keep", "both");
    let opts = boolean::RepairOpts::from_value(a.take("repair"))?;
    let mut out = Vec::new();
    let n = items.len() as f64;
    for (i, item) in items.iter().enumerate() {
        let m = e.placed(item)?;
        // known clean (the app's health check, or the engine's): Manifold cuts it as it is
        let id = item.get("id").and_then(|v| args::int(v).ok());
        let clean = item.get("valid").is_some_and(args::truthy) || id.and_then(|k| e.is_valid(k)).unwrap_or(false);
        let r = boolean::cut(&m, point, normal, clean, &opts, &|f| progress((i as f64 + f) / n, None))
            .map_err(|(msg, own)| if own { format!("{}: {msg}", m.name) } else { msg })?;
        let Some((above, below, log)) = r else {
            out.push(Value::Null);
            continue;
        };
        let mut res = Map::new();
        res.insert("repaired".into(), json!(log.repaired));
        for (side, half) in [("above", above), ("below", below)] {
            let v = if keep == "both" || keep == side { obj(e.store(half)) } else { Value::Null };
            res.insert(side.into(), v);
        }
        out.push(obj(res));
    }
    Ok(Value::Array(out))
}

fn rebuild_slices(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    // an object (in the world) rebuilt from layers `layer` mm thick (see slices); with
    // "estimate": true only what that would make (layers, triangles, bytes)
    let m = e.placed(&a.value("item")?)?;
    let layer = args::float(&a.value("layer")?)?;
    if a.take("estimate").is_some_and(|v| args::truthy(&v)) {
        let est = crate::slices::estimate(&m, layer)?;
        return Ok(json!({"layers": est.layers, "triangles": est.triangles, "bytes": est.bytes}));
    }
    let out = crate::slices::rebuild(&m, layer, progress)?;
    let h = health(&out, None);
    let mut res = e.store(out);
    res.insert("health".into(), h);
    Ok(obj(res))
}

fn separate(e: &mut Engine, a: &mut Args) -> Res {
    // split into separate solids; a cavity (or anything nested inside a shell) stays with it
    let m = e.get(&a.value("id")?)?;
    let parts = crate::separate::separate(&m);
    let out: Vec<Value> = parts.into_iter().map(|p| obj(e.store(p))).collect();
    Ok(Value::Array(if out.len() > 1 { out } else { Vec::new() }))
}

/// {"ids": [...]}: the meshes the editor still has a use for; every other one is let go.
fn keep(e: &mut Engine, a: &mut Args) -> Res {
    let ids = match a.value("ids")? {
        Value::Array(v) => v.iter().map(args::int).collect::<Result<std::collections::HashSet<i64>, _>>()?,
        _ => return Err("ids must be a list".into()),
    };
    let (freed, kept) = e.keep_only(&ids);
    Ok(json!({"freed": freed, "kept": kept}))
}

// --- about the engine -----------------------------------------------------------------------

/// `git` run in the source tree this was built from, when it is still there (a development
/// build); None elsewhere (a copy of the program on its own).
fn git(args: &[&str]) -> Option<String> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if !src.exists() {
        return None;
    }
    let mut c = std::process::Command::new("git");
    c.args(args).current_dir(src);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = c.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Which version is running, and which engine does the geometry.
fn info() -> Value {
    let built = env!("ENGINE_COMMIT");
    // away from its source tree the program is what it was built from
    let commit = git(&["rev-parse", "--short=7", "HEAD"]).filter(|s| !s.is_empty()).unwrap_or_else(|| built.into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    json!({"version": env!("CARGO_PKG_VERSION"), "commit": commit, "dirty": dirty, "engine": "Rust",
           "engine_detail": format!("Rust engine {}, built from {built}", env!("CARGO_PKG_VERSION")),
           "engine_stale": built != commit})
}

/// What the engine is using and allowed (bytes); with `need`, asks for that much more as a heavy
/// step would (for checking the question end to end).
fn memory(a: &mut Args) -> Res {
    let need = a.f_or("need", 0.0)?;
    if need != 0.0 {
        crate::memory::need(need, &format!("A test asking for {:.1} GB more", need / crate::memory::GB as f64))?;
    }
    Ok(json!({"used": crate::memory::used(), "allowed": crate::memory::allowed(), "limit": crate::memory::limit()}))
}
