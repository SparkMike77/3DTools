//! A figure's bare body as a rigged glTF 2.0 binary (.glb), for use outside 3DTools (Blender, a
//! game engine, an animation tool): the body as its settings make it, life size in metres, Y up,
//! facing +Z, with its whole skeleton and the skin weights it is moved by, standing in its pose
//! on the ground. A scanned head goes in place of the body's own, moved by the head bone.
//!
//! The skin is bound at rest (the model's T-pose, reshaped by the settings); the joints' own
//! transforms are the pose's, so the file opens posed and can be posed again. The made hands,
//! smoothing, clothes and base of the printable figure are left out: this is a body to animate,
//! with its own fingers.

use serde_json::{Value, json};

use crate::math::{Mat4, add, norm, scale, sub};
use crate::{V3, cross};
use crate::{Body, Build, Family, HeadSwap, Pose, Template, dress, girths, locals, pose, reshape, skin, skin_points, span_y, template_for, wear};

/// The body's mesh as bound to the skeleton: rest positions (model units), triangles and skin.
struct Bound {
    positions: Vec<V3>,
    triangles: Vec<[u32; 3]>,
    skin: Vec<[(u16, f64); 4]>,
}

/// The body (and a scanned head in place of its own) at rest, as the skin binds it.
fn bound(t: &Template, b: &Build, k: f64) -> Result<Bound, String> {
    let girth = girths(t, b);
    let mut out = Bound { positions: reshape(t, &girth), triangles: t.triangles.clone(), skin: t.skin.clone() };
    if let HeadSwap::Scan { positions, triangles, size, turn, tilt, lift, true_size } = &b.head_swap {
        let (mut v, mut tris, mut sk) = dress::scan_head(t, positions, triangles, *size, *turn, *tilt, *lift, true_size.map(|u| u / k))?;
        for (_, from) in wear::cap(&mut v, &mut tris) {
            sk.push(sk[from as usize]);
        }
        // the body's own head off (as one surface along its texture seams), the neck closed
        out.triangles = out.triangles.iter()
            .map(|tr| tr.map(|i| t.same.get(i as usize).copied().unwrap_or(i)))
            .filter(|tr| tr.iter().map(|&i| dress::head_weight(t, &t.skin[i as usize])).sum::<f64>() / 3.0 < 0.5)
            .collect();
        for (_, from) in wear::cap(&mut out.positions, &mut out.triangles) {
            out.skin.push(out.skin[from as usize]);
        }
        let at = out.positions.len() as u32;
        out.positions.extend(v);
        out.skin.extend(sk);
        out.triangles.extend(tris.into_iter().map(|tr| tr.map(|i| i + at)));
    }
    Ok(out)
}

/// The figure as a .glb file.
pub fn glb(b: &Build) -> Result<Vec<u8>, String> {
    if b.body.family() != Family::Base {
        return Err("a rigged export is made of the male, female and mannequin bodies".into());
    }
    if !(b.height > 0.0 && b.weight > 0.0) {
        return Err("height and weight must be more than 0".into());
    }
    let shaped_template = template_for(b)?;
    let t: &Template = &shaped_template;
    // the scale, as the printed figure's: standing, it is the character's height
    let shaped = reshape(t, &girths(t, b));
    let standing = skin(t, &shaped, &pose(t, b, &Pose::Standing { arms_down: 75.0 })?);
    let (lo, hi) = span_y(&standing);
    let k = b.height / (hi - lo);
    // the pose as each joint's own transform (a standing pose's lowered arms as turns of them)
    let p = crate::standing_as_custom(b)?;
    let local = locals(t, b, &p)?;
    let world = pose(t, b, &p)?;
    let body = bound(t, b, k)?;
    // on the ground, centred between the feet when they are on it (as the printed figure)
    let posed = skin_points(t, &body.positions, &body.skin, &world);
    let low = span_y(&posed).0;
    let feet: Vec<V3> = ["foot_l", "foot_r"].iter().filter_map(|n| t.names.iter().position(|x| x == n)).map(|j| world[j].origin()).collect();
    let centre = if feet.len() == 2 && feet.iter().all(|f| (f[1] - low) * k < 0.15 * b.height) {
        scale(add(feet[0], feet[1]), 0.5)
    } else {
        let (x0, x1, z0, z1) = posed.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0]), a.2.min(p[2]), a.3.max(p[2])));
        [(x0 + x1) / 2.0, 0.0, (z0 + z1) / 2.0]
    };
    let name = match b.body { Body::Female => "Female", Body::Mannequin => "Mannequin", Body::MannequinFemale => "Female mannequin", _ => "Male" };
    Ok(write(t, &body, &local, [-centre[0] * k, -low * k, -centre[2] * k], k, name))
}

/// A little-endian binary buffer of accessors, each on a 4-byte boundary.
#[derive(Default)]
struct Bin {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Bin {
    /// Adds a view of `data` and an accessor of `count` items; gives the accessor's index.
    fn add(&mut self, data: Vec<u8>, count: usize, component: u32, kind: &str, extra: Value) -> usize {
        while self.bytes.len() % 4 != 0 {
            self.bytes.push(0);
        }
        let mut view = json!({"buffer": 0, "byteOffset": self.bytes.len(), "byteLength": data.len()});
        if component == 5125 && kind == "SCALAR" {
            view["target"] = json!(34963);   // indices
        } else if kind != "MAT4" {
            view["target"] = json!(34962);   // vertex attributes
        }
        self.bytes.extend(data);
        self.views.push(view);
        let mut a = json!({"bufferView": self.views.len() - 1, "componentType": component, "count": count, "type": kind});
        if let Value::Object(m) = extra {
            for (key, v) in m {
                a[key] = v;
            }
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
}

fn f32s(xs: impl Iterator<Item = f64>) -> Vec<u8> {
    xs.flat_map(|x| (x as f32).to_le_bytes()).collect()
}

fn write(t: &Template, body: &Bound, local: &[(V3, [f64; 4], V3)], at: V3, k: f64, name: &str) -> Vec<u8> {
    let n = body.positions.len();
    let mut bin = Bin::default();
    // positions (and their box, which glTF wants), smooth normals, joints and weights, triangles
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in &body.positions {
        for c in 0..3 {
            lo[c] = lo[c].min(p[c] as f32 as f64);
            hi[c] = hi[c].max(p[c] as f32 as f64);
        }
    }
    let position = bin.add(f32s(body.positions.iter().flatten().copied()), n, 5126, "VEC3", json!({"min": lo, "max": hi}));
    let mut normals = vec![[0.0; 3]; n];
    for tr in &body.triangles {
        let [a, b, c] = tr.map(|i| body.positions[i as usize]);
        let face = cross(sub(b, a), sub(c, a));   // (its length weighs it by area)
        for &i in tr {
            normals[i as usize] = add(normals[i as usize], face);
        }
    }
    let normal = bin.add(f32s(normals.iter().flat_map(|v| {
        let l = norm(*v);
        if l > 0.0 { scale(*v, 1.0 / l) } else { [0.0, 1.0, 0.0] }
    })), n, 5126, "VEC3", json!({}));
    let root = t.parent.iter().position(|p| p.is_none()).unwrap_or(0) as u16;
    let weights: Vec<[(u16, f64); 4]> = body.skin.iter().map(|sk| {
        let total: f64 = sk.iter().map(|&(_, w)| w.max(0.0)).sum();
        if total <= 0.0 {
            return [(root, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        }
        sk.map(|(j, w)| if w > 0.0 { (j, w / total) } else { (0, 0.0) })
    }).collect();
    let joints = bin.add(weights.iter().flatten().flat_map(|(j, _)| j.to_le_bytes()).collect(), n, 5123, "VEC4", json!({}));
    let weight = bin.add(f32s(weights.iter().flatten().map(|&(_, w)| w)), n, 5126, "VEC4", json!({}));
    let indices = bin.add(body.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect(), body.triangles.len() * 3, 5125, "SCALAR", json!({}));
    let inverse_bind = bin.add(f32s(t.rest.iter().flat_map(|m| m.inverse().0)), t.rest.len(), 5126, "MAT4", json!({}));

    // nodes: the figure (placed on the ground, scaled to life size), the body's mesh, what the
    // top joints hang from (the model's armature) where that is not nothing, then the joints
    let mut nodes = vec![
        json!({"name": name, "translation": at, "scale": [k, k, k], "children": []}),
        json!({"name": format!("{name} body"), "mesh": 0, "skin": 0}),
    ];
    let first_joint = |j: usize| j + 2 + 1;   // (after one armature node; see below)
    let mut armature: Option<Mat4> = None;
    let mut figure_children = vec![json!(1)];
    let mut armature_children = Vec::new();
    for j in 0..t.names.len() {
        if t.parent[j].is_none() {
            if t.base[j].0 == Mat4::IDENTITY.0 {
                figure_children.push(json!(first_joint(j)));
            } else {
                armature.get_or_insert(t.base[j]);
                armature_children.push(json!(first_joint(j)));
            }
        }
    }
    figure_children.push(json!(2));
    nodes.push(match armature {
        Some(m) => json!({"name": "Armature", "matrix": m.0, "children": armature_children}),
        None => json!({"name": "Armature", "children": []}),
    });
    nodes[0]["children"] = Value::Array(figure_children);
    for (j, (tr, q, s)) in local.iter().enumerate() {
        let mut node = json!({"name": t.names[j], "translation": tr, "rotation": q, "scale": s});
        if !t.children[j].is_empty() {
            node["children"] = json!(t.children[j].iter().map(|&c| first_joint(c)).collect::<Vec<_>>());
        }
        nodes.push(node);
    }
    let gltf = json!({
        "asset": {"version": "2.0", "generator": "3DTools FigureBuilder"},
        "scene": 0,
        "scenes": [{"name": name, "nodes": [0]}],
        "nodes": nodes,
        "meshes": [{"name": format!("{name} body"), "primitives": [{
            "attributes": {"POSITION": position, "NORMAL": normal, "JOINTS_0": joints, "WEIGHTS_0": weight},
            "indices": indices, "material": 0,
        }]}],
        "materials": [{"name": "Skin", "pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.8, 0.8, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8}}],
        "skins": [{"name": "Skeleton", "joints": (0..t.names.len()).map(first_joint).collect::<Vec<_>>(), "inverseBindMatrices": inverse_bind,
                   "skeleton": first_joint(root as usize)}],
        "buffers": [{"byteLength": bin.bytes.len()}],
        "bufferViews": bin.views,
        "accessors": bin.accessors,
    });
    container(&serde_json::to_vec(&gltf).unwrap(), bin.bytes)
}

/// The .glb container: header, then the JSON chunk (padded with spaces) and the binary one.
fn container(json: &[u8], mut data: Vec<u8>) -> Vec<u8> {
    let mut json = json.to_vec();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + data.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb;

    /// The file read back as any glTF reader would: each joint's world transform from the nodes,
    /// and the vertices moved by the skin.
    fn posed_from_file(bytes: &[u8]) -> (Vec<V3>, Vec<[u32; 3]>) {
        let s = glb::read(bytes).unwrap();
        let mut parent = vec![None; s.nodes.len()];
        for (i, n) in s.nodes.iter().enumerate() {
            for &c in &n.children {
                parent[c] = Some(i);
            }
        }
        let world = |mut i: usize| {
            let mut m = s.nodes[i].local;
            while let Some(p) = parent[i] {
                m = s.nodes[p].local.mul(&m);
                i = p;
            }
            m
        };
        let moves: Vec<Mat4> = s.joints.iter().zip(&s.inverse_bind).map(|(&j, ib)| world(j).mul(ib)).collect();
        let v = s.positions.iter().zip(&s.skin)
            .map(|(&p, sk)| sk.iter().fold([0.0; 3], |acc, &(j, w)| add(acc, scale(moves[j as usize].point(p), w))))
            .collect();
        (v, s.triangles)
    }

    /// The extent of `v` on each axis.
    fn spans(v: &[V3]) -> V3 {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in v {
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
        sub(hi, lo)
    }

    #[test]
    fn the_file_skins_to_the_figure_life_size_on_the_ground() {
        let poses = [
            Pose::Standing { arms_down: 45.0 },
            Pose::Animation { name: "Idle_Loop".into(), moment: 0.3 },
            Pose::Custom { from: None, turns: vec![("lowerarm_l".into(), [0.0, 0.0, 0.5f64.sin(), 0.5f64.cos()])], pelvis: None },
        ];
        for body in [Body::Male, Body::Female, Body::Mannequin, Body::MannequinFemale] {
            for p in &poses {
                let b = Build { body, height: 1.68, hands: 1.1, head: 0.95, pose: p.clone(), ..Build::default() };
                let (v, tris) = posed_from_file(&glb(&b).unwrap());
                assert!(!tris.is_empty() && v.iter().all(|p| p.iter().all(|c| c.is_finite())), "{body:?}");
                assert!(span_y(&v).0.abs() < 1e-4, "{body:?} {p:?}: lowest point {}", span_y(&v).0);
                // the same body as the engine poses it (bare, before its hands are made), at the
                // figure's scale: as tall, wide and deep
                let t = template_for(&b).unwrap();
                let shaped = reshape(&t, &girths(&t, &b));
                let (lo, hi) = span_y(&skin(&t, &shaped, &pose(&t, &b, &Pose::Standing { arms_down: 75.0 }).unwrap()));
                let k = 1.68 / (hi - lo);
                let mine = skin(&t, &shaped, &pose(&t, &b, &b.pose).unwrap());
                let (want, got) = (scale(spans(&mine), k), spans(&v));
                assert!(norm(sub(want, got)) < 1e-3, "{body:?} {p:?}: {got:?}, the figure {want:?}");
            }
        }
    }

    #[test]
    fn a_scanned_head_goes_on_in_place_of_the_body_s() {
        // an egg of a head
        let mut positions = Vec::new();
        let mut triangles = Vec::new();
        let (rings, segs) = (16usize, 24usize);
        for i in 0..=rings {
            let a = std::f64::consts::PI * i as f64 / rings as f64;
            for j in 0..segs {
                let b = std::f64::consts::TAU * j as f64 / segs as f64;
                positions.push([0.08 * a.sin() * b.cos(), 0.1 * a.cos(), 0.09 * a.sin() * b.sin()]);
            }
        }
        for i in 0..rings {
            for j in 0..segs {
                let (a, b) = (i * segs + j, i * segs + (j + 1) % segs);
                let (c, d) = (a + segs, b + segs);
                triangles.push([a as u32, c as u32, b as u32]);
                triangles.push([b as u32, c as u32, d as u32]);
            }
        }
        let scan = HeadSwap::Scan { positions, triangles, size: 1.0, turn: 0.0, tilt: 0.0, lift: 0.0, true_size: None };
        let (own, _) = posed_from_file(&glb(&Build::default()).unwrap());
        let (swapped, _) = posed_from_file(&glb(&Build { head_swap: scan, ..Build::default() }).unwrap());
        assert_ne!(own.len(), swapped.len());
        // the crown where the body's was: the same height, give or take a little
        let (top, top2) = (span_y(&own).1, span_y(&swapped).1);
        assert!((top - top2).abs() < 0.05, "{top} vs {top2}");
    }
}
