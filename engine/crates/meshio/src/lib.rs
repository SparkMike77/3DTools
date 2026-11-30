//! Mesh files: STL (binary and ASCII, read and write), 3MF (read the build with its components
//! and transforms flattened; write one object per mesh) and Wavefront OBJ (read).

use fixedhash::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

#[cfg(test)]
mod tests;

pub const NS_CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
pub const REL_3DMODEL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
pub const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// What the tools write, and what they read.
pub const SUPPORTED_EXTS: [&str; 2] = [".stl", ".3mf"];
pub const INPUT_EXTS: [&str; 3] = [".stl", ".3mf", ".obj"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub name: String,
}

/// A triangle soup as an indexed mesh, identical corners merged. Corners are compared as 32-bit
/// floats (what STL holds, -0 taken as 0) and come out sorted on their bits, x first.
pub fn weld(soup: &[[f32; 3]], name: &str) -> Mesh {
    let bits: Vec<[u32; 3]> = soup.iter().map(|p| p.map(|x| (x + 0.0).to_bits())).collect();
    let mut order: Vec<u32> = (0..bits.len() as u32).collect();
    order.sort_unstable_by_key(|&i| bits[i as usize]);
    let mut vertices = Vec::new();
    let mut inverse = vec![0u32; bits.len()];
    let mut last: Option<[u32; 3]> = None;
    for &i in &order {
        let b = bits[i as usize];
        if last != Some(b) {
            vertices.push(b.map(|x| f32::from_bits(x) as f64));
            last = Some(b);
        }
        inverse[i as usize] = vertices.len() as u32 - 1;
    }
    let triangles = inverse.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    Mesh { vertices, triangles, name: name.to_string() }
}

// --- STL --------------------------------------------------------------------

/// The mesh in an STL file's bytes (binary when its size matches its triangle count, else ASCII).
fn binary_stl(data: &[u8], count: usize, name: &str) -> Mesh {
    let mut soup = Vec::with_capacity(count * 3);
    for r in data[84..84 + 50 * count].chunks_exact(50) {
        for k in 0..3 {
            let at = 12 + 12 * k;
            soup.push([0, 1, 2].map(|j| f32::from_le_bytes(r[at + 4 * j..at + 4 * j + 4].try_into().unwrap())));
        }
    }
    weld(&soup, name)
}

pub fn read_stl_bytes(data: &[u8], name: &str) -> Result<Mesh, String> {
    let count = if data.len() >= 84 { u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize } else { 0 };
    if data.len() >= 84 && data.len() as u64 == 84 + 50 * count as u64 {
        return Ok(binary_stl(data, count, name));
    }
    match read_ascii_stl(data, name) {
        Ok(m) => Ok(m),
        // a binary file whose header has the wrong count (some exporters write 0, or leave
        // bytes after the triangles): as many whole triangles as the file holds
        Err(e) => {
            let held = data.len().saturating_sub(84) / 50;
            let n = if count > 0 && count <= held { count } else if held > 0 && (data.len() - 84) % 50 == 0 { held } else { 0 };
            if n == 0 { Err(e) } else { Ok(binary_stl(data, n, name)) }
        }
    }
}

fn read_ascii_stl(data: &[u8], name: &str) -> Result<Mesh, String> {
    // ASCII: every "vertex x y z"
    let mut coords: Vec<[f32; 3]> = Vec::new();
    let mut toks = data.split(|c| c.is_ascii_whitespace()).filter(|t| !t.is_empty());
    while let Some(t) = toks.next() {
        if t.ends_with(b"vertex") {
            let mut p = [0f32; 3];
            for x in p.iter_mut() {
                let s = toks.next().ok_or("not a valid binary or ASCII STL")?;
                *x = std::str::from_utf8(s)
                    .ok()
                    .and_then(|s| s.parse::<f64>().ok())
                    .ok_or("not a valid binary or ASCII STL")? as f32;
            }
            coords.push(p);
        }
    }
    if coords.is_empty() || coords.len() % 3 != 0 {
        return Err("not a valid binary or ASCII STL".into());
    }
    Ok(weld(&coords, name))
}

/// Binary STL bytes of all the meshes together.
pub fn write_stl_bytes(meshes: &[Mesh]) -> Vec<u8> {
    let n: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    let mut out = Vec::with_capacity(84 + 50 * n);
    let mut header = b"3DTools binary STL".to_vec();
    header.resize(80, 0);
    out.extend(header);
    out.extend((n as u32).to_le_bytes());
    for m in meshes {
        for t in &m.triangles {
            let v = t.map(|i| m.vertices[i as usize].map(|x| x as f32));
            let (a, b) = (sub(v[1], v[0]), sub(v[2], v[0]));
            let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            let nrm = if l > 0.0 { c.map(|x| x / l) } else { [0.0; 3] };
            for x in nrm.iter().chain(v.iter().flatten()) {
                out.extend(x.to_le_bytes());
            }
            out.extend([0u8, 0]);
        }
    }
    out
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// --- 3MF --------------------------------------------------------------------

/// 3MF transforms are 12 numbers: a 4x3 matrix applied to row vectors [x y z 1].
type Xf = [[f64; 3]; 4];
const IDENTITY: Xf = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];

fn parse_transform(text: Option<&str>) -> Result<Xf, String> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return Ok(IDENTITY) };
    let v: Vec<f64> = text.split_whitespace().map(|s| s.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("bad transform {text:?}"))?;
    if v.len() != 12 {
        return Err(format!("bad transform {text:?}"));
    }
    Ok([[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]], [v[9], v[10], v[11]]])
}

fn apply(m: &Xf, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j])
}

/// The transform that applies `inner` first, then `outer`.
fn compose(inner: &Xf, outer: &Xf) -> Xf {
    let mut r = [[0.0; 3]; 4];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| inner[i][k] * outer[k][j]).sum();
        }
    }
    for j in 0..3 {
        r[3][j] = (0..3).map(|k| inner[3][k] * outer[k][j]).sum::<f64>() + outer[3][j];
    }
    r
}

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

fn zip_read(z: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut f = z.by_name(name).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn model_path(z: &mut Zip) -> String {
    if let Some(rels) = zip_read(z, "_rels/.rels") {
        if let Ok(doc) = std::str::from_utf8(&rels).map_err(|_| ()).and_then(|s| xml(s).map_err(|_| ())) {
            for r in doc.descendants().filter(|n| n.has_tag_name((NS_RELS, "Relationship"))) {
                if r.attribute("Type") == Some(REL_3DMODEL) {
                    if let Some(t) = r.attribute("Target") {
                        return t.trim_start_matches('/').to_string();
                    }
                }
            }
        }
    }
    "3D/3dmodel.model".into()
}

fn xml(s: &str) -> Result<roxmltree::Document<'_>, String> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(s, opt).map_err(|e| format!("bad XML: {e}"))
}

fn children<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &'static str) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name((NS_CORE, tag)))
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &'static str) -> Option<roxmltree::Node<'a, 'i>> {
    children(n, tag).next()
}

fn num<T: std::str::FromStr>(n: roxmltree::Node, a: &str) -> Result<T, String> {
    n.attribute(a)
        .and_then(|s| s.trim().parse::<T>().ok())
        .ok_or_else(|| format!("a <{}> has a missing or bad {a:?}", n.tag_name().name()))
}

enum Obj {
    Mesh(Mesh),
    /// Its name, and its parts: (the model file they are in, their object id, transform).
    Components(String, Vec<(String, String, Xf)>),
}

/// The production extension's namespace: a component's `p:path` names another model file in the
/// package (Bambu Studio, OrcaSlicer and newer PrusaSlicer keep each object's mesh in its own).
pub const NS_PROD: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";

/// Millimetres per unit of a 3MF model's `unit` attribute (millimetres when it has none).
fn unit_scale(unit: Option<&str>) -> Result<f64, String> {
    Ok(match unit.unwrap_or("millimeter") {
        "micron" => 0.001,
        "millimeter" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        u => return Err(format!("unknown unit {u:?}")),
    })
}

/// A model file's objects by id, with its build items (objectid and transform) and its unit.
type Parsed = (HashMap<String, Obj>, Vec<(String, Xf)>, f64);

fn parse_model(text: &str, path: &str) -> Result<Parsed, String> {
    let doc = xml(text)?;
    let root = doc.root_element();
    let scale = unit_scale(root.attribute("unit"))?;
    let mut objects: HashMap<String, Obj> = HashMap::default();
    if let Some(res) = child(root, "resources") {
        for obj in children(res, "object") {
            let id = obj.attribute("id").unwrap_or("").to_string();
            let name = obj.attribute("name").unwrap_or("").to_string();
            if let Some(m) = child(obj, "mesh") {
                let mut vertices = Vec::new();
                if let Some(vs) = child(m, "vertices") {
                    for v in children(vs, "vertex") {
                        vertices.push([num(v, "x")?, num(v, "y")?, num(v, "z")?]);
                    }
                }
                let mut triangles = Vec::new();
                if let Some(ts) = child(m, "triangles") {
                    for t in children(ts, "triangle") {
                        let tri: [u32; 3] = [num(t, "v1")?, num(t, "v2")?, num(t, "v3")?];
                        if tri.iter().any(|&i| i as usize >= vertices.len()) {
                            return Err(format!("object {id}: a triangle refers to a vertex that isn't there"));
                        }
                        triangles.push(tri);
                    }
                }
                objects.insert(id, Obj::Mesh(Mesh { vertices, triangles, name }));
            } else {
                let mut comps = Vec::new();
                if let Some(cs) = child(obj, "components") {
                    for c in children(cs, "component") {
                        let file = c.attribute((NS_PROD, "path")).map_or(path.to_string(), |f| f.trim_start_matches('/').to_string());
                        comps.push((file, c.attribute("objectid").unwrap_or("").to_string(), parse_transform(c.attribute("transform"))?));
                    }
                }
                objects.insert(id, Obj::Components(name, comps));
            }
        }
    }
    let mut items = Vec::new();
    if let Some(build) = child(root, "build") {
        for item in children(build, "item") {
            items.push((item.attribute("objectid").unwrap_or("").to_string(), parse_transform(item.attribute("transform"))?));
        }
    }
    Ok((objects, items, scale))
}

type Files = HashMap<String, HashMap<String, Obj>>;

fn emit(files: &Files, file: &str, id: &str, xf: &Xf, name: &str, depth: usize, out: &mut Vec<Mesh>) {
    if depth > 32 {
        return;
    }
    match files.get(file).and_then(|o| o.get(id)) {
        Some(Obj::Mesh(m)) => out.push(Mesh {
            vertices: m.vertices.iter().map(|&p| apply(xf, p)).collect(),
            triangles: m.triangles.clone(),
            name: if m.name.is_empty() { name.to_string() } else { m.name.clone() },
        }),
        Some(Obj::Components(own, cs)) => {
            let name = if own.is_empty() { name } else { own };
            for (f, cid, cxf) in cs {
                emit(files, f, cid, &compose(cxf, xf), name, depth + 1, out);
            }
        }
        None => {}
    }
}

/// The build of a 3MF package as world-space meshes in millimetres (components, the model files
/// they live in, and transforms flattened).
pub fn read_3mf_bytes(data: &[u8]) -> Result<Vec<Mesh>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("not a 3MF (zip) file: {e}"))?;
    let main = model_path(&mut z);
    // every model file the build reaches, each read once
    let mut files: Files = HashMap::default();
    let mut items = Vec::new();
    let mut scale = 1.0;
    let mut todo = vec![main.clone()];
    while let Some(path) = todo.pop() {
        if files.contains_key(&path) {
            continue;
        }
        let bytes = zip_read(&mut z, &path).ok_or_else(|| format!("the package has no {path}"))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
        let (objects, its_items, its_scale) = parse_model(text, &path)?;
        if path == main {
            items = its_items;
            scale = its_scale;
        }
        for o in objects.values() {
            if let Obj::Components(_, cs) = o {
                todo.extend(cs.iter().map(|c| c.0.clone()).filter(|f| !files.contains_key(f) && *f != path));
            }
        }
        files.insert(path, objects);
    }
    let to_mm: Xf = [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale], [0.0, 0.0, 0.0]];
    let mut out = Vec::new();
    for (id, xf) in &items {
        emit(&files, &main, id, &compose(xf, &to_mm), "", 0, &mut out);
    }
    Ok(out)
}

pub fn fmt_g(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "nan".into() } else if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let e = format!("{:.*e}", p - 1, x);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let trim = |s: &str| -> String {
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
    };
    if exp < -4 || exp >= p as i32 {
        format!("{}e{}{:02}", trim(mant), if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        trim(&format!("{:.*}", (p as i32 - 1 - exp) as usize, x))
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// A minimal 3MF package: one object and one build item per mesh.
pub fn write_3mf_bytes(meshes: &[Mesh], unit: &str) -> Vec<u8> {
    let mut s = String::new();
    s.push_str(&format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"{unit}\" xml:lang=\"en-US\" xmlns=\"{NS_CORE}\">\n<resources>\n"
    ));
    for (i, m) in meshes.iter().enumerate() {
        s.push_str(&format!("<object id=\"{}\" type=\"model\" name=\"{}\"><mesh><vertices>\n", i + 1, escape(&m.name)));
        for p in &m.vertices {
            s.push_str(&format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n", fmt_g(p[0], 9), fmt_g(p[1], 9), fmt_g(p[2], 9)));
        }
        s.push_str("</vertices><triangles>\n");
        for t in &m.triangles {
            s.push_str(&format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n", t[0], t[1], t[2]));
        }
        s.push_str("</triangles></mesh></object>\n");
    }
    s.push_str("</resources>\n<build>\n");
    for i in 1..=meshes.len() {
        s.push_str(&format!("<item objectid=\"{i}\"/>\n"));
    }
    s.push_str("</build>\n</model>\n");

    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let files = [
            (
                "[Content_Types].xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>"
                    .to_string(),
            ),
            (
                "_rels/.rels",
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"{NS_RELS}\">\
<Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"{REL_3DMODEL}\"/></Relationships>"
                ),
            ),
            ("3D/3dmodel.model", s),
        ];
        for (name, body) in files {
            z.start_file(name, opt).expect("zip entry");
            z.write_all(body.as_bytes()).expect("zip write");
        }
        z.finish().expect("zip finish");
    }
    buf.into_inner()
}

// --- OBJ (read only) ----------------------------------------------------------

/// The geometry of a Wavefront OBJ: one mesh per `o` object. Faces with more than three corners
/// are split into fans; texture coordinates, normals and materials are ignored. Units and axes
/// are left as the file has them.
pub fn read_obj_bytes(data: &[u8], name: &str) -> Result<Vec<Mesh>, String> {
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut groups: Vec<(String, Vec<[u32; 3]>)> = vec![(name.to_string(), Vec::new())];
    let bad = || "a line can't be read (not an OBJ model?)".to_string();
    for line in data.split(|&c| c == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let mut toks = line.split(|c| c.is_ascii_whitespace()).filter(|t| !t.is_empty());
        match toks.next() {
            Some(b"v") => {
                let mut p = [0.0; 3];
                for x in p.iter_mut() {
                    *x = toks.next().and_then(|t| std::str::from_utf8(t).ok()?.parse().ok()).ok_or_else(bad)?;
                }
                verts.push(p);
            }
            Some(b"f") => {
                let n = verts.len() as i64;
                let mut idx = Vec::new();
                for t in toks {
                    let first = t.split(|&c| c == b'/').next().unwrap();
                    let k: i64 = std::str::from_utf8(first).ok().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
                    // negative: counted back from the last vertex so far
                    // (a later vertex is allowed: the indices are checked at the end)
                    let i = if k > 0 { k - 1 } else { n + k };
                    if i < 0 || i > u32::MAX as i64 {
                        return Err("a face refers to a vertex that isn't there".into());
                    }
                    idx.push(i as u32);
                }
                for i in 1..idx.len().saturating_sub(1) {
                    groups.last_mut().unwrap().1.push([idx[0], idx[i], idx[i + 1]]);
                }
            }
            Some(b"o") => {
                let rest = line.splitn(2, |c| c.is_ascii_whitespace()).nth(1).unwrap_or(b"");
                let gname = String::from_utf8_lossy(rest).trim().to_string();
                if groups.last().unwrap().1.is_empty() {
                    groups.last_mut().unwrap().0 = gname;
                } else {
                    groups.push((gname, Vec::new()));
                }
            }
            _ => {}
        }
    }
    if verts.is_empty() {
        return Err("no vertices (not an OBJ model?)".into());
    }
    if groups.iter().flat_map(|g| g.1.iter().flatten()).any(|&i| i as usize >= verts.len()) {
        return Err("a face refers to a vertex that isn't there".into());
    }
    let mut out = Vec::new();
    for (gname, faces) in groups {
        if faces.is_empty() {
            continue;
        }
        let mut used: Vec<u32> = faces.iter().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        let mut remap = vec![u32::MAX; verts.len()];
        for (k, &u) in used.iter().enumerate() {
            remap[u as usize] = k as u32;
        }
        out.push(Mesh {
            vertices: used.iter().map(|&u| verts[u as usize]).collect(),
            triangles: faces.iter().map(|f| f.map(|i| remap[i as usize])).collect(),
            name: gname,
        });
    }
    if out.is_empty() {
        return Err("no faces (a point cloud?): export the scan as a mesh".into());
    }
    Ok(out)
}

// --- files ----------------------------------------------------------------------

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

fn stem_of(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The meshes in `data`, read as the kind of file `path`'s extension names.
pub fn read_mesh_bytes(path: &Path, data: &[u8]) -> Result<Vec<Mesh>, String> {
    let name = stem_of(path);
    let r = match ext_of(path).as_str() {
        ".3mf" => read_3mf_bytes(data),
        ".stl" => read_stl_bytes(data, &name).map(|m| vec![m]),
        ".obj" => read_obj_bytes(data, &name),
        _ => return Err(format!("{}: unsupported format (expected one of {})", path.display(), INPUT_EXTS.join(", "))),
    };
    r.map_err(|e| format!("{}: {e}", path.display()))
}

pub fn read_mesh(path: &Path) -> Result<Vec<Mesh>, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_mesh_bytes(path, &data)
}
