//! Booleans by Manifold (the vendored `manifold` crate): every result is a closed manifold solid
//! by construction, with ties (touching, flush, coplanar faces) broken one consistent way (as if
//! the first object were grown a hair for a union and shrunk for a difference or intersection),
//! so touching solids merge, flush cuts go through and nothing is left zero-thick.

use manifold::manifold::Manifold;
use manifold::types::{Error, MeshGLP, OpType};

use crate::boolean::Op;
use crate::store::{Mesh, P3};

/// `m` as a Manifold: points at the same place made one (meshes repeat them), then imported
/// strictly; Err when it is not a closed manifold solid.
pub fn import(m: &Mesh) -> Result<Manifold, String> {
    let mut ids: fixedhash::HashMap<[u64; 3], u32> = fixedhash::HashMap::default();
    let mut verts: Vec<f64> = Vec::new();
    let remap: Vec<u32> = m.v.iter().map(|p| {
        let key = p.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
        *ids.entry(key).or_insert_with(|| {
            verts.extend_from_slice(p);
            (verts.len() / 3 - 1) as u32
        })
    }).collect();
    let tris: Vec<u32> = m.f.iter().flat_map(|t| t.map(|i| remap[i as usize])).filter(|_| true).collect();
    let mesh = MeshGLP::<f64, u32> { num_prop: 3, vert_properties: verts, tri_verts: tris, ..Default::default() };
    let out = Manifold::from_mesh_glp(&mesh);
    match out.status() {
        // ties within a millionth of the object's size (what repair welds at) count as touching:
        // objects a hair apart or a hair off level merge cleanly, and the cleanup after each
        // boolean removes slivers that thin
        Error::NoError => Ok(out.set_tolerance(1e-6 * repair::diagonal(&m.v))),
        Error::NotManifold => Err(format!("{} is not a closed manifold solid", if m.name.is_empty() { "an object" } else { &m.name })),
        e => Err(format!("{} could not be read: {e:?}", m.name)),
    }
}

/// The Manifold back as a mesh.
pub fn export(x: &Manifold, name: &str) -> Mesh {
    let g = x.get_mesh_glp::<f64, u32>(-1);
    let n = g.num_prop as usize;
    let v: Vec<P3> = g.vert_properties.chunks(n).map(|c| [c[0], c[1], c[2]]).collect();
    let f = g.tri_verts.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    Mesh::new(v, f, name)
}

/// `op` of solid A (the union of `a`) and solid B (the union of `b`).
pub fn boolean(a: &[Mesh], b: &[Mesh], op: Op, name: &str) -> Result<Mesh, String> {
    let side = |ms: &[Mesh]| -> Result<Manifold, String> {
        let parts = ms.iter().map(import).collect::<Result<Vec<_>, _>>()?;
        Ok(if parts.len() == 1 { parts.into_iter().next().unwrap() } else { Manifold::batch_boolean(&parts, OpType::Add) })
    };
    let (ma, mb) = (side(a)?, side(b)?);
    let r = ma.boolean(&mb, match op { Op::Union => OpType::Add, Op::Subtract => OpType::Subtract, Op::Intersect => OpType::Intersect });
    match r.status() {
        Error::NoError => Ok(export(&r, name)),
        e => Err(format!("the {op:?} failed: {e:?}")),
    }
}

/// `m` cut by the plane through `point` facing `normal` (a unit vector): (the half the normal
/// points to, the other half), or None when the plane misses it. Faces lying in the plane go
/// one consistent way, so a cut through existing corners or along a flat face adds no slivers.
pub fn cut(m: &Mesh, point: P3, normal: P3) -> Result<Option<(Mesh, Mesh)>, String> {
    let x = import(m)?;
    let offset = normal[0] * point[0] + normal[1] * point[1] + normal[2] * point[2];
    let (above, below) = x.split_by_plane(manifold::linalg::Vec3::new(normal[0], normal[1], normal[2]), offset);
    for h in [&above, &below] {
        if h.status() != Error::NoError {
            return Err(format!("the cut failed: {:?}", h.status()));
        }
    }
    if above.is_empty() || below.is_empty() {
        return Ok(None);
    }
    Ok(Some((export(&above, &m.name), export(&below, &m.name))))
}

/// How much of `a` and `b` lies inside both (mm^3): 0 when they only touch or miss.
pub fn overlap(a: &Mesh, b: &Mesh) -> Result<f64, String> {
    let r = import(a)?.boolean(&import(b)?, OpType::Intersect);
    match r.status() {
        Error::NoError => Ok(r.volume().max(0.0)),
        e => Err(format!("the overlap check failed: {e:?}")),
    }
}
