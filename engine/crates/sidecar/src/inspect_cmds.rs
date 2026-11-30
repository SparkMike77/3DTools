//! Measuring and inspecting (the `inspect` crate): fitting planes, cylinders, spheres and cones to
//! a picked surface, deviation and wall-thickness maps, sections read as lines and arcs, "clean
//! to CAD shapes", and tracing parts from scans and photos. Positions are in the world unless a
//! command works on a mesh in its own frame (cad_clean, like repair).

use serde_json::{json, Map, Value};

use crate::args::{self, Args};
use crate::commands::{list, p3};
use crate::progress::Step;
use crate::pyfmt::stem;
use crate::store::{health, summary, Engine, Mesh, Res, P3};
use inspect::curve2d::Element;
use inspect::fit::{Kind, Shape};
use inspect::region::{self, SURFACES};

fn im(m: &Mesh) -> inspect::mesh::Mesh {
    inspect::mesh::Mesh::new(&m.v, &m.f)
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// How far a result strays from what it was made from.
pub fn deviation_summary(out: &Mesh, original: &Mesh) -> Value {
    if out.f.is_empty() || original.f.is_empty() {
        return Value::Null;
    }
    let r = inspect::measure::deviation(&im(out), &im(original));
    json!({"hausdorff": r.hausdorff, "rms": r.rms, "max_out": r.max_out, "max_in": r.max_in, "volume": r.volume,
           "reference_volume": r.reference_volume})
}

fn shape_fields(s: &Shape, d: &mut Map<String, Value>) {
    d.insert("kind".into(), json!(s.kind().name()));
    match *s {
        Shape::Plane { point, normal } => {
            d.insert("point".into(), json!(point));
            d.insert("normal".into(), json!(normal));
        }
        Shape::Sphere { center, radius } => {
            d.insert("center".into(), json!(center));
            d.insert("radius".into(), json!(radius));
        }
        Shape::Cylinder { point, axis, radius } => {
            d.insert("point".into(), json!(point));
            d.insert("axis".into(), json!(axis));
            d.insert("radius".into(), json!(radius));
        }
        Shape::Cone { apex, axis, half_angle } => {
            d.insert("apex".into(), json!(apex));
            d.insert("axis".into(), json!(axis));
            d.insert("half_angle".into(), json!(half_angle.to_degrees()));
        }
        Shape::Circle { center, normal, radius } => {
            d.insert("center".into(), json!(center));
            d.insert("normal".into(), json!(normal));
            d.insert("radius".into(), json!(radius));
        }
    }
}

/// The primitive (plane, cylinder, sphere, cone) the surface around `face` is, with its faces
/// (base64 uint32) and, for axes, how far along the axis it runs.
pub fn fit(e: &mut Engine, a: &mut Args) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let face = a.i("face")?;
    let kind = a.s_or("kind", "auto");
    let tol = a.f_blank("tol")?;
    if face < 0 || face as usize >= m.f.len() {
        return Err("face out of range".into());
    }
    let kinds: Vec<Kind> = if kind == "auto" {
        SURFACES.to_vec()
    } else {
        vec![Kind::parse(&kind).ok_or_else(|| format!("unknown shape {kind:?}"))?]
    };
    let mesh = im(&m);
    let Some(r) = region::pick(&mesh, face as u32, &kinds, tol, None) else {
        return Err(format!("no plane, cylinder, sphere or cone fits the surface there{}", if kind == "auto" { String::new() } else { format!(" (as a {kind})") }));
    };
    let mut d = Map::new();
    shape_fields(&r.fit.shape, &mut d);
    d.insert("rms".into(), json!(r.fit.rms));
    d.insert("form".into(), json!(r.fit.form));
    d.insert("count".into(), json!(r.fit.count));
    d.insert("concave".into(), json!(r.fit.concave));
    d.insert("area".into(), json!(r.area));
    d.insert("tol".into(), json!(r.tol));
    d.insert("face_count".into(), json!(r.faces.len()));
    let mut used: Vec<u32> = r.faces.iter().flat_map(|&f| m.f[f as usize]).collect();
    used.sort_unstable();
    used.dedup();
    let pts: Vec<P3> = used.iter().map(|&i| m.v[i as usize]).collect();
    let axis = match r.fit.shape {
        Shape::Cylinder { point, axis, .. } => Some((point, axis)),
        Shape::Cone { apex, axis, .. } => Some((apex, axis)),
        _ => None,
    };
    if let Some((base, ax)) = axis {
        let t: Vec<f64> = pts.iter().map(|p| crate::boolean::gemv_dot([p[0] - base[0], p[1] - base[1], p[2] - base[2]], ax)).collect();
        d.insert("extent".into(), json!([t.iter().copied().fold(f64::INFINITY, f64::min), t.iter().copied().fold(f64::NEG_INFINITY, f64::max)]));
    }
    let mut c = [0.0; 3];
    for p in &pts {
        for k in 0..3 {
            c[k] += p[k];
        }
    }
    d.insert("centroid".into(), json!(c.map(|s| s / pts.len() as f64)));
    d.insert("faces".into(), json!(crate::b64::u32s(&r.faces)));
    Ok(Value::Object(d))
}

/// Signed distance of each vertex of `item` from `reference` (base64 float32), and the report.
pub fn deviation(e: &mut Engine, a: &mut Args) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let r = e.placed(&a.value("reference")?)?;
    let d = inspect::measure::deviation(&im(&m), &im(&r));
    let per: Vec<f32> = d.per_vertex.iter().map(|&x| x as f32).collect();
    Ok(json!({"per_vertex": crate::b64::f32s(&per), "max_out": d.max_out, "max_in": d.max_in, "rms": d.rms, "mean": d.mean,
              "hausdorff": d.hausdorff, "volume": d.volume, "reference_volume": d.reference_volume}))
}

/// Wall thickness at each vertex (base64 float32, -1 where none was found).
pub fn thickness(e: &mut Engine, a: &mut Args) -> Res {
    let m = e.placed(&a.value("item")?)?;
    let t = inspect::measure::thickness(&im(&m));
    let per: Vec<f32> = t.iter().map(|&x| if x.is_finite() { x as f32 } else { -1.0 }).collect();
    let mut ok: Vec<f64> = t.iter().copied().filter(|x| x.is_finite()).collect();
    ok.sort_by(|a, b| a.total_cmp(b));
    let (min, median) = if ok.is_empty() {
        (Value::Null, Value::Null)
    } else {
        let k = ok.len();
        let med = if k % 2 == 1 { ok[k / 2] } else { (ok[k / 2 - 1] + ok[k / 2]) / 2.0 };
        (json!(ok[0]), json!(med))
    };
    let found = if t.is_empty() { 0.0 } else { ok.len() as f64 / t.len() as f64 };
    Ok(json!({"per_vertex": crate::b64::f32s(&per), "min": min, "median": median, "found": found}))
}

/// The plane frame sections come back in: horizontal cuts keep the world's X and Y; others are
/// seen from in front of the arrow with up (Z) kept up as far as the plane allows.
fn frame(normal: P3) -> (P3, P3) {
    let l = norm(normal);
    let mut n = normal.map(|x| x / l);
    if n[2].abs() > 0.9 {
        if n[2] <= 0.0 {
            n = n.map(|x| -x); // seen from above either way
        }
        let u = [1.0 - n[0] * n[0], 0.0 - n[0] * n[1], 0.0 - n[0] * n[2]]; // 0 - x, not -x: zeros keep their sign as in numpy
        let lu = norm(u);
        let u = u.map(|x| x / lu);
        (u, cross(n, u))
    } else {
        let w = [0.0 - n[2] * n[0], 0.0 - n[2] * n[1], 1.0 - n[2] * n[2]];
        let lw = norm(w);
        let w = w.map(|x| x / lw);
        (cross(w, n), w)
    }
}

fn element(e: &Element, to: &dyn Fn([f64; 2]) -> [f64; 2], turn: f64) -> Value {
    let mut d = match *e {
        Element::Line { a, b } => json!({"type": "line", "a": to(a), "b": to(b)}),
        Element::Arc { center, radius, start, sweep } => {
            json!({"type": "arc", "center": to(center), "radius": radius, "start": start.to_degrees() + turn, "sweep": sweep.to_degrees()})
        }
        Element::Circle { center, radius } => json!({"type": "circle", "center": to(center), "radius": radius}),
    };
    d["length"] = json!(e.length());
    d
}

/// Where the plane cuts the objects: closed and open loops in the plane's own 2D frame (`u`, `w`
/// from `origin`), each also read as lines, arcs and circles.
pub fn section(e: &Engine, items: &[Value], point: P3, normal: P3, tol: Option<f64>) -> Res {
    let meshes: Vec<Mesh> = items.iter().map(|x| e.placed(x)).collect::<Result<_, _>>()?;
    let m = crate::boolean::combine(&meshes, "");
    let mesh = im(&m);
    let tol = tol.unwrap_or_else(|| (2e-4 * mesh.diagonal()).max(1e-6));
    let s = inspect::measure::section(&mesh, point, normal);
    // restate in the frame the app shows: horizontal cuts in world X, Y
    let (u, w) = frame(normal);
    let mut o = point;
    if normal[2].abs() > 0.9 * norm(normal) {
        let (ou, ow) = (dot(o, u), dot(o, w));
        o = std::array::from_fn(|k| o[k] - ou * u[k] - ow * w[k]); // so the 2D coordinates are the world's x, y
    }
    let (so, su, sw) = (s.origin, s.u, s.w);
    let to = |p: [f64; 2]| {
        let q: P3 = std::array::from_fn(|k| so[k] + p[0] * su[k] + p[1] * sw[k] - o[k]);
        [dot(q, u), dot(q, w)]
    };
    let turn = dot(su, w).atan2(dot(su, u)).to_degrees(); // how far the engine's u turns in ours
    let mut loops = Vec::new();
    for l in &s.loops {
        let (elements, polyline) = inspect::measure::read_loop(l, tol);
        let mut points: Vec<[f64; 2]> = l.points.iter().map(|p| to(*p)).collect();
        let mut poly: Vec<[f64; 2]> = polyline.iter().map(|p| to(*p)).collect();
        let mut area = l.area;
        if l.closed && !poly.is_empty() {
            // seen from above, a downward cut is mirrored: outlines anticlockwise, holes clockwise
            let k = poly.len();
            let terms: Vec<f64> = (0..k).map(|i| poly[i][0] * poly[(i + 1) % k][1] - poly[(i + 1) % k][0] * poly[i][1]).collect();
            let ccw = forms::pairwise_sum(&terms) > 0.0;
            if ccw != l.parent.is_none() {
                poly.reverse();
                points.reverse();
            }
            area = area.abs() * if l.parent.is_none() { 1.0 } else { -1.0 };
        }
        let mut d = json!({"points": points, "closed": l.closed, "parent": l.parent, "length": l.length, "area": area,
                           "elements": elements.iter().map(|x| element(x, &to, turn)).collect::<Vec<_>>(), "polyline": poly});
        if l.closed
            && let Some((c, ea, eb, ang)) = inspect::measure::ellipse(&l.points)
        {
            d["ellipse"] = json!({"center": to(c), "a": ea, "b": eb, "angle": ang.to_degrees() + turn});
        }
        loops.push(d);
    }
    Ok(json!({"origin": o, "u": u, "w": w, "normal": s.normal, "tol": tol, "loops": loops}))
}

pub fn section_cmd(e: &mut Engine, a: &mut Args) -> Res {
    let items = list(a.value("items")?)?;
    let point = p3(&a.value("point")?)?;
    let normal = p3(&a.value("normal")?)?;
    let tol = a.f_blank("tol")?;
    section(e, &items, point, normal, tol)
}

/// The mesh split into primitive surfaces within `tol`, its vertices snapped onto them, and with
/// `remesh` its flat faces redrawn with the fewest triangles (unused vertices dropped): (mesh,
/// each triangle's region (None: freeform), regions, vertices moved).
fn regularize(m: &Mesh, tol: f64, remesh: bool) -> (Mesh, Vec<Option<usize>>, Vec<inspect::region::Region>, usize) {
    let mesh = im(m);
    let tol = if tol > 0.0 { tol } else { region::mesh_tol(&mesh) };
    let (regions, label) = region::segment(&mesh, tol, 8);
    let (v, moved) = region::snap(&mesh, &regions, &label);
    let (t, label) = if remesh { inspect::remesh::remesh_planes(&inspect::mesh::Mesh::new(&v, &mesh.t), &regions, &label) } else { (mesh.t.clone(), label) };
    let mut map = vec![u32::MAX; v.len()];
    let mut nv = Vec::new();
    let t: Vec<[u32; 3]> = t
        .iter()
        .map(|f| {
            f.map(|i| {
                if map[i as usize] == u32::MAX {
                    map[i as usize] = nv.len() as u32;
                    nv.push(v[i as usize]);
                }
                map[i as usize]
            })
        })
        .collect();
    let labels = label.iter().map(|&l| (l != u32::MAX).then_some(l as usize)).collect();
    (Mesh::new(nv, t, m.name.clone()), labels, regions, moved)
}

fn areas(m: &Mesh) -> Vec<f64> {
    m.f.iter()
        .map(|t| {
            let (a, b, c) = (m.v[t[0] as usize], m.v[t[1] as usize], m.v[t[2] as usize]);
            norm(cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]])) / 2.0
        })
        .collect()
}

/// Snap the mesh onto the planes, cylinders, spheres and cones it is made of (within `tol`, 0 to
/// suit the mesh: its noise) and, with `reduce`, redraw its flat faces with the fewest triangles
/// (as a CAD export would).
pub fn cad_clean(e: &mut Engine, a: &mut Args, progress: &Step) -> Res {
    let m = e.get(&a.value("id")?)?;
    let tol = a.take("tol").filter(args::truthy).map(|v| args::float(&v)).transpose()?.unwrap_or(0.0);
    let reduce = a.b_or("reduce", true);
    progress(0.05, Some("Finding the surfaces"));
    let (mut out, mut labels, mut regions, mut moved) = regularize(&m, tol, reduce);
    if regions.is_empty() {
        return Err("no planes, cylinders, spheres or cones were found in this mesh".into());
    }
    let used_tol = regions.iter().map(|r| r.tol).fold(f64::NEG_INFINITY, f64::max);
    progress(0.6, Some("Checking the result"));
    let mut d = check::diagnose(&out.v, &out.f, None);
    let mut redrawn = reduce;
    let original_valid = || check::diagnose(&m.v, &m.f, None).valid();
    if !d.valid() && reduce && original_valid() {
        // the redrawn flat faces are at fault: snap only
        progress(0.7, Some("Snapping only (the flat faces could not be redrawn cleanly)"));
        (out, labels, regions, moved) = regularize(&m, tol, false);
        d = check::diagnose(&out.v, &out.f, None);
        redrawn = false;
    }
    if !d.valid() && original_valid() {
        return Err(format!("snapping onto the fitted surfaces would leave the mesh broken ({}); try a smaller tolerance", summary(&d)));
    }
    let (before, after) = (areas(&m), areas(&out));
    let covered: Vec<f64> = after.iter().zip(&labels).filter(|(_, l)| l.is_some()).map(|(x, _)| *x).collect();
    let mut kinds = Map::new();
    for r in &regions {
        let k = r.fit.shape.kind().name().to_string();
        let n = kinds.get(&k).and_then(Value::as_u64).unwrap_or(0);
        kinds.insert(k, json!(n + 1));
    }
    let report = json!({"tol": used_tol, "kinds": kinds, "surfaces": regions.len(), "moved": moved,
                        "coverage": forms::pairwise_sum(&covered) / forms::pairwise_sum(&before).max(1e-300),
                        "before": m.f.len(), "after": out.f.len(), "redrawn": redrawn, "deviation": deviation_summary(&out, &m)});
    out.name = m.name.clone();
    let h = health(&out, Some(d));
    let mut res = e.store(out);
    res.insert("health".into(), h);
    res.insert("report".into(), report);
    Ok(Value::Object(res))
}

// --- pictures ---------------------------------------------------------------------------------

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|err| format!("could not read {path}: {err}"))
}

/// The picture's size as traced, the DPI it records (scans), and a preview to click on.
pub fn picture_info(a: &mut Args) -> Res {
    let path = a.s("path")?;
    let max_px = a.i_or("max_px", 4000)?.max(1) as usize;
    let data = read(&path)?;
    let pic = inspect::trace::load(&data, max_px)?;
    Ok(json!({"width": pic.gray.w, "height": pic.gray.h, "dpi": pic.dpi, "file_width": pic.file_w, "file_height": pic.file_h,
              "preview": pictures::data_url(&data, 1600, 88)?, "name": stem(&path)}))
}

/// Outlines of the part(s) in a picture, in mm (y up), read as lines, arcs and circles; with the
/// squared-up picture when it was squared up from a sheet's corners.
pub fn trace_picture(a: &mut Args) -> Res {
    let path = a.s("path")?;
    let scale = match a.value("scale")? {
        Value::Object(s) => s,
        _ => return Err("scale needs mm_per_px or corners".into()),
    };
    let threshold = a.f_blank("threshold")?.map(|x| x as f32);
    let dark_part = match a.take("dark_part") {
        None | Some(Value::Null) => None,
        Some(v) => Some(args::truthy(&v)),
    };
    let blur = a.f_or("blur", 1.0)?;
    let min_size = a.f_or("min_size", 1.0)?;
    let tol = a.f_or("tol", 0.1)?;
    let max_px = a.i_or("max_px", 4000)?.max(1) as usize;
    let scale = if let Some(c) = scale.get("corners") {
        let corners: Vec<[f64; 2]> = list(c.clone())?
            .iter()
            .map(|p| match p {
                Value::Array(q) if q.len() == 2 => Ok([args::float(&q[0])?, args::float(&q[1])?]),
                _ => Err("a corner must be [x, y]".to_string()),
            })
            .collect::<Result<_, _>>()?;
        let corners: [[f64; 2]; 4] = corners.try_into().map_err(|_| "four corners are needed".to_string())?;
        let width = args::float(scale.get("width").ok_or("sheet width missing")?)?;
        let height = args::float(scale.get("height").ok_or("sheet height missing")?)?;
        inspect::trace::Scale::Sheet { corners, width, height }
    } else if let Some(s) = scale.get("mm_per_px") {
        inspect::trace::Scale::PerPixel(args::float(s)?)
    } else {
        return Err("scale needs mm_per_px or corners".into());
    };
    let data = read(&path)?;
    let pic = inspect::trace::load(&data, max_px)?;
    let opt = inspect::trace::TraceOptions { scale, threshold, dark_part, blur, min_size, tol };
    let tr = inspect::trace::trace(&pic, &opt);
    let same = |p: [f64; 2]| p;
    let outlines: Vec<Value> = tr
        .outlines
        .iter()
        .map(|o| json!({"polyline": o.polyline, "elements": o.elements.iter().map(|x| element(x, &same, 0.0)).collect::<Vec<_>>(),
                        "parent": o.parent, "area": o.area}))
        .collect();
    let mut out = json!({"threshold": tr.threshold as f64, "dark_part": tr.dark_part, "width": tr.width, "height": tr.height, "outlines": outlines});
    if let Some(sq) = &tr.squared {
        out["squared"] = json!(format!("data:image/png;base64,{}", crate::b64::encode(&inspect::trace::png(sq))));
    }
    Ok(out)
}
