//! Just enough of glTF 2.0 binary (.glb) to read a skinned mesh: the node tree, one skin and the
//! triangles, positions, joints and weights of the mesh that uses it. Written for 3DTools.

use serde_json::Value;

use crate::math::{Mat4, compose};

pub struct Node {
    pub name: String,
    pub children: Vec<usize>,
    /// Transform relative to the parent.
    pub local: Mat4,
    /// The same as translation, rotation (x, y, z, w) and scale, when the file gives it so.
    pub trs: Option<([f64; 3], [f64; 4], [f64; 3])>,
}

pub struct Skinned {
    pub nodes: Vec<Node>,
    /// Node of each skin joint.
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
    pub positions: Vec<[f64; 3]>,
    /// Per vertex: up to four skin joints (indices into `joints`) and their weights.
    pub skin: Vec<[(u16, f64); 4]>,
    pub triangles: Vec<[u32; 3]>,
}

fn err(m: &str) -> String {
    format!("glb: {m}")
}

/// The first skinned mesh of a .glb file.
pub fn read(bytes: &[u8]) -> Result<Skinned, String> {
    let u32_at = |o: usize| -> Result<u32, String> {
        bytes.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| err("file ends early"))
    };
    if u32_at(0)? != 0x4654_6C67 {
        return Err(err("not a binary glTF file"));
    }
    let json_len = u32_at(12)? as usize;
    let json = bytes.get(20..20 + json_len).ok_or_else(|| err("file ends early"))?;
    let doc: Value = serde_json::from_slice(json).map_err(|e| err(&e.to_string()))?;
    let bin_at = 20 + json_len;
    let bin_len = u32_at(bin_at)? as usize;
    let bin = bytes.get(bin_at + 8..bin_at + 8 + bin_len).ok_or_else(|| err("file ends early"))?;
    let g = Gltf { doc: &doc, bin };

    let nodes = g.list("nodes")
        .iter()
        .map(|n| {
            let nums = |k: &str| n.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
            let mut trs = None;
            let local = if let Some(m) = nums("matrix") {
                Mat4(m.try_into().map_err(|_| err("a node matrix is not 16 numbers"))?)
            } else {
                let t = nums("translation").unwrap_or(vec![0.0; 3]);
                let r = nums("rotation").unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
                let s = nums("scale").unwrap_or(vec![1.0; 3]);
                if t.len() != 3 || r.len() != 4 || s.len() != 3 {
                    return Err(err("a node transform has the wrong number of values"));
                }
                trs = Some(([t[0], t[1], t[2]], [r[0], r[1], r[2], r[3]], [s[0], s[1], s[2]]));
                compose([t[0], t[1], t[2]], [r[0], r[1], r[2], r[3]], [s[0], s[1], s[2]])
            };
            Ok(Node {
                name: n.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                children: n.get("children").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.as_u64().map(|c| c as usize)).collect()).unwrap_or_default(),
                local,
                trs,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let user = g.list("nodes").iter().find(|n| n.get("mesh").is_some() && n.get("skin").is_some()).ok_or_else(|| err("no skinned mesh"))?;
    let skin = &g.list("skins")[user["skin"].as_u64().unwrap_or(0) as usize];
    let joints: Vec<usize> = skin.get("joints").and_then(Value::as_array).ok_or_else(|| err("a skin without joints"))?
        .iter().filter_map(|j| j.as_u64().map(|j| j as usize)).collect();
    if joints.iter().any(|&j| j >= nodes.len()) {
        return Err(err("a skin joint is not a node"));
    }
    let inverse_bind = match skin.get("inverseBindMatrices").and_then(Value::as_u64) {
        Some(a) => g.floats(a as usize)?.chunks(16).map(|c| Mat4(c.try_into().unwrap())).collect(),
        None => vec![Mat4::IDENTITY; joints.len()],
    };
    let mesh = &g.list("meshes")[user["mesh"].as_u64().unwrap_or(0) as usize];
    let prim = mesh.get("primitives").and_then(|p| p.get(0)).ok_or_else(|| err("a mesh without primitives"))?;
    if prim.get("mode").and_then(Value::as_u64).is_some_and(|m| m != 4) {
        return Err(err("the mesh is not made of triangles"));
    }
    let attr = |k: &str| prim.get("attributes").and_then(|a| a.get(k)).and_then(Value::as_u64).map(|a| a as usize).ok_or_else(|| err(&format!("the mesh has no {k}")));
    let positions: Vec<[f64; 3]> = g.floats(attr("POSITION")?)?.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
    let js = g.floats(attr("JOINTS_0")?)?;
    let ws = g.floats(attr("WEIGHTS_0")?)?;
    if js.len() != positions.len() * 4 || ws.len() != positions.len() * 4 {
        return Err(err("joints or weights do not match the vertices"));
    }
    let skin_w = (0..positions.len())
        .map(|i| std::array::from_fn(|k| (js[i * 4 + k] as u16, ws[i * 4 + k])))
        .collect::<Vec<[(u16, f64); 4]>>();
    if skin_w.iter().flatten().any(|&(j, w)| w > 0.0 && j as usize >= joints.len()) {
        return Err(err("a vertex names a joint the skin does not have"));
    }
    let idx = match prim.get("indices").and_then(Value::as_u64) {
        Some(a) => g.floats(a as usize)?.into_iter().map(|x| x as u32).collect(),
        None => (0..positions.len() as u32).collect::<Vec<_>>(),
    };
    if idx.len() % 3 != 0 || idx.iter().any(|&i| i as usize >= positions.len()) {
        return Err(err("bad triangle indices"));
    }
    let triangles = idx.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
    Ok(Skinned { nodes, joints, inverse_bind, positions, skin: skin_w, triangles })
}

struct Gltf<'a> {
    doc: &'a Value,
    bin: &'a [u8],
}

impl Gltf<'_> {
    fn list(&self, k: &str) -> &[Value] {
        self.doc.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Every component of accessor `i`, as numbers (normalized integers scaled to 0..1).
    fn floats(&self, i: usize) -> Result<Vec<f64>, String> {
        let a = self.list("accessors").get(i).ok_or_else(|| err("missing accessor"))?;
        let n = match a.get("type").and_then(Value::as_str) {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => return Err(err("unsupported accessor type")),
        };
        let ct = a.get("componentType").and_then(Value::as_u64).unwrap_or(0);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(err("unsupported component type")),
        };
        let norm = a.get("normalized").and_then(Value::as_bool).unwrap_or(false);
        let count = a.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
        let view = a.get("bufferView").and_then(Value::as_u64).ok_or_else(|| err("sparse or empty accessors are not read"))?;
        let v = self.list("bufferViews").get(view as usize).ok_or_else(|| err("missing buffer view"))?;
        let base = v.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize + a.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let stride = v.get("byteStride").and_then(Value::as_u64).map(|s| s as usize).unwrap_or(size * n);
        let mut out = Vec::with_capacity(count * n);
        for k in 0..count {
            for c in 0..n {
                let o = base + k * stride + c * size;
                let b = self.bin.get(o..o + size).ok_or_else(|| err("an accessor runs past the buffer"))?;
                let x = match ct {
                    5120 => { let x = b[0] as i8 as f64; if norm { (x / 127.0).max(-1.0) } else { x } }
                    5121 => { let x = b[0] as f64; if norm { x / 255.0 } else { x } }
                    5122 => { let x = i16::from_le_bytes([b[0], b[1]]) as f64; if norm { (x / 32767.0).max(-1.0) } else { x } }
                    5123 => { let x = u16::from_le_bytes([b[0], b[1]]) as f64; if norm { x / 65535.0 } else { x } }
                    5125 => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                    _ => f32::from_le_bytes(b.try_into().unwrap()) as f64,
                };
                out.push(x);
            }
        }
        Ok(out)
    }
}
