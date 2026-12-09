//! Models: creatures, mechs and machines that are not human figures, each with its own skeleton
//! and its own animations (assets/models.bin, made by assets/extract_models.py from Quaternius's
//! CC0 packs). Posed at a moment of one of its animations, or as modelled, and split by colour.

use std::sync::OnceLock;

use crate::math::{Mat4, V3, compose};

/// What a model is called and where it is listed.
pub struct Info {
    pub id: String,
    pub label: String,
    pub group: String,
    /// Its animations: (name, readable name), in the order the pack gives them.
    pub clips: Vec<(String, String)>,
}

/// A part of a posed model: one colour of it. Metres, Y up, facing +Z.
pub struct ModelPart {
    pub name: String,
    pub rgb: u32,
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

struct Model {
    id: String,
    label: String,
    group: String,
    parent: Vec<i16>,
    rest: Vec<(V3, [f64; 4], V3)>,
    bones: Vec<(usize, Mat4)>,
    materials: Vec<(String, u32)>,
    positions: Vec<V3>,
    skin: Vec<[(u8, f64); 4]>,
    triangles: Vec<[u32; 3]>,
    material: Vec<u8>,
    clips: Vec<Clip>,
}

struct Clip {
    name: String,
    /// (node, what it moves: 1 translation, 2 rotation, 4 scale)
    moved: Vec<(usize, u8)>,
    /// per sample, per moved node: its local translation, rotation and scale (what is not moved
    /// is the rest's)
    frames: Vec<Vec<(Option<V3>, Option<[f64; 4]>, Option<V3>)>>,
}

/// Every model: what it is called, its group and its animations.
pub fn list() -> Result<Vec<Info>, String> {
    Ok(models()?.iter().map(|m| Info {
        id: m.id.clone(),
        label: m.label.clone(),
        group: m.group.clone(),
        clips: m.clips.iter().map(|c| (c.name.clone(), crate::poses::label(&c.name))).collect(),
    }).collect())
}

/// Model `id` posed `moment` (0..1) through its animation `clip` (None: as modelled), each colour
/// of it a part (the colours of the pack's materials; one material, one part).
pub fn posed(id: &str, clip: Option<&str>, moment: f64) -> Result<Vec<ModelPart>, String> {
    let m = models()?.iter().find(|m| m.id == id).ok_or_else(|| format!("no model '{id}'"))?;
    let mut local = m.rest.clone();
    if let Some(name) = clip {
        let c = m.clips.iter().find(|c| c.name == name).ok_or_else(|| format!("{} has no animation '{name}'", m.label))?;
        let k = (moment.clamp(0.0, 1.0) * (c.frames.len() - 1) as f64).round() as usize;
        for (&(node, _), (t, r, s)) in c.moved.iter().zip(&c.frames[k]) {
            let l = &mut local[node];
            if let Some(t) = t {
                l.0 = *t;
            }
            if let Some(r) = r {
                l.1 = *r;
            }
            if let Some(s) = s {
                l.2 = *s;
            }
        }
    }
    // each node's world move (parents come before children or after: resolved as needed)
    let mut world: Vec<Option<Mat4>> = vec![None; local.len()];
    fn world_of(i: usize, parent: &[i16], local: &[(V3, [f64; 4], V3)], world: &mut [Option<Mat4>]) -> Mat4 {
        if let Some(m) = world[i] {
            return m;
        }
        let own = compose(local[i].0, local[i].1, local[i].2);
        let m = if parent[i] < 0 { own } else { world_of(parent[i] as usize, parent, local, world).mul(&own) };
        world[i] = Some(m);
        m
    }
    let moves: Vec<Mat4> = m.bones.iter().map(|(node, ibm)| world_of(*node, &m.parent, &local, &mut world).mul(ibm)).collect();
    let posed: Vec<V3> = m.positions.iter().zip(&m.skin).map(|(p, sk)| {
        let total: f64 = sk.iter().map(|b| b.1).sum();
        if total <= 0.0 {
            return *p;
        }
        let mut q = [0.0; 3];
        for &(b, w) in sk.iter().filter(|b| b.1 > 0.0) {
            let r = moves[b as usize].point(*p);
            for k in 0..3 {
                q[k] += r[k] * w / total;
            }
        }
        q
    }).collect();
    // one part per colour, each with only its own vertices
    let mut colours: Vec<u32> = m.materials.iter().map(|x| x.1).collect();
    colours.sort();
    colours.dedup();
    let mut out = Vec::new();
    for rgb in colours {
        let mut index = vec![u32::MAX; posed.len()];
        let (mut v, mut t) = (Vec::new(), Vec::new());
        for (tri, &mat) in m.triangles.iter().zip(&m.material) {
            if m.materials[mat as usize].1 != rgb {
                continue;
            }
            t.push(tri.map(|i| {
                if index[i as usize] == u32::MAX {
                    index[i as usize] = v.len() as u32;
                    v.push(posed[i as usize]);
                }
                index[i as usize]
            }));
        }
        if t.is_empty() {
            continue;
        }
        let name = m.materials.iter().find(|x| x.1 == rgb).map(|x| x.0.clone()).unwrap_or_default();
        out.push(ModelPart { name: readable(&name), rgb, positions: v, triangles: t });
    }
    Ok(out)
}

/// A material's name as a part's: "Metal_Dark.001" -> "Metal dark".
fn readable(name: &str) -> String {
    let base = name.split('.').next().unwrap_or(name);
    let out = base.replace(['_', '-'], " ").trim().to_lowercase();
    let mut c = out.chars();
    c.next().map_or("Part".to_string(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn models() -> Result<&'static Vec<Model>, String> {
    static MODELS: OnceLock<Result<Vec<Model>, String>> = OnceLock::new();
    MODELS.get_or_init(|| read(include_bytes!("../assets/models.bin"))).as_ref().map_err(Clone::clone)
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.at..self.at + n).ok_or("models.bin is cut short")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f64, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()) as f64)
    }
    fn v3(&mut self) -> Result<V3, String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
    fn quat(&mut self) -> Result<[f64; 4], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
    }
    fn str(&mut self) -> Result<String, String> {
        let n = self.u8()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

fn read(b: &[u8]) -> Result<Vec<Model>, String> {
    let mut r = Reader { b, at: 0 };
    if r.take(4)? != b"FMOD" || r.u32()? != 1 {
        return Err("models.bin: not version 1".into());
    }
    let n = r.u32()? as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (id, label, group) = (r.str()?, r.str()?, r.str()?);
        let nodes = r.u16()? as usize;
        let mut parent = Vec::with_capacity(nodes);
        let mut rest = Vec::with_capacity(nodes);
        for _ in 0..nodes {
            parent.push(r.i16()?);
            rest.push((r.v3()?, r.quat()?, r.v3()?));
        }
        let nb = r.u16()? as usize;
        let mut bones = Vec::with_capacity(nb);
        for _ in 0..nb {
            let node = r.u16()? as usize;
            let mut m = [0.0; 16];
            for x in &mut m {
                *x = r.f32()?;
            }
            bones.push((node, Mat4(m)));
        }
        let nm = r.u8()? as usize;
        let mut materials = Vec::with_capacity(nm);
        for _ in 0..nm {
            materials.push((r.str()?, r.u32()?));
        }
        let nv = r.u32()? as usize;
        let (lo, hi) = (r.v3()?, r.v3()?);
        let mut positions = Vec::with_capacity(nv);
        for _ in 0..nv {
            let mut p = [0.0; 3];
            for k in 0..3 {
                p[k] = lo[k] + (hi[k] - lo[k]) * r.u16()? as f64 / 65535.0;
            }
            positions.push(p);
        }
        let mut skin = Vec::with_capacity(nv);
        for _ in 0..nv {
            let j = r.take(4)?.to_vec();
            let w = r.take(4)?.to_vec();
            skin.push(std::array::from_fn(|k| (j[k], w[k] as f64 / 255.0)));
        }
        let nt = r.u32()? as usize;
        let mut triangles = Vec::with_capacity(nt);
        for _ in 0..nt {
            triangles.push([r.u32()?, r.u32()?, r.u32()?]);
        }
        let material = r.take(nt)?.to_vec();
        if triangles.iter().flatten().any(|&i| i as usize >= nv) || material.iter().any(|&x| x as usize >= nm)
            || skin.iter().flatten().any(|&(j, _)| j as usize >= nb) || bones.iter().any(|b| b.0 >= nodes)
            || parent.iter().any(|&p| p >= nodes as i16) {
            return Err(format!("models.bin: {id} is inconsistent"));
        }
        let nc = r.u16()? as usize;
        let mut clips = Vec::with_capacity(nc);
        for _ in 0..nc {
            let name = r.str()?;
            let na = r.u16()? as usize;
            let mut moved = Vec::with_capacity(na);
            for _ in 0..na {
                let node = r.u16()? as usize;
                if node >= nodes {
                    return Err(format!("models.bin: {id} {name} moves no node"));
                }
                moved.push((node, r.u8()?));
            }
            let mut frames = Vec::with_capacity(SAMPLES);
            for _ in 0..SAMPLES {
                let mut f = Vec::with_capacity(na);
                for &(_, what) in &moved {
                    let t = if what & 1 != 0 { Some(r.v3()?) } else { None };
                    let q = if what & 2 != 0 { Some([r.i16()?, r.i16()?, r.i16()?, r.i16()?].map(|x| x as f64 / 32767.0)) } else { None };
                    let s = if what & 4 != 0 { Some(r.v3()?) } else { None };
                    f.push((t, q, s));
                }
                frames.push(f);
            }
            clips.push(Clip { name, moved, frames });
        }
        out.push(Model { id, label, group, parent, rest, bones, materials, positions, skin, triangles, material, clips });
    }
    Ok(out)
}

/// Each animation is sampled at every 5 % of its length.
const SAMPLES: usize = 21;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_poses_in_every_animation() {
        let all = list().unwrap();
        assert!(all.len() >= 20);
        for m in &all {
            let rest = posed(&m.id, None, 0.0).unwrap();
            assert!(!rest.is_empty(), "{}", m.id);
            let (lo, hi) = bounds(&rest);
            let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
            assert!(size > 0.05 && size < 50.0, "{}: {size}", m.id);
            for (clip, _) in &m.clips {
                for moment in [0.0, 0.5, 1.0] {
                    let p = posed(&m.id, Some(clip), moment).unwrap();
                    let (plo, phi) = bounds(&p);
                    let psize = (0..3).map(|k| phi[k] - plo[k]).fold(0.0, f64::max);
                    // a pose moves the model, but does not blow it apart
                    assert!(psize.is_finite() && psize < size * 6.0, "{} {clip} @{moment}: {psize} vs {size}", m.id);
                }
            }
        }
    }

    fn bounds(parts: &[ModelPart]) -> (V3, V3) {
        parts.iter().flat_map(|p| p.positions.iter()).fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))))
    }
}
