//! `read_step`: from file bytes to placed solid meshes.

use std::collections::HashMap;
use std::rc::Rc;

use crate::mesh::{LocalMesh, closed_oriented, mesh_brep, signed_volume, triangle_area};
use crate::model::{Decoder, Model, Transform, Units, decode_model};
use crate::{Error, Options, p21};

/// One placed solid, in millimetres. Triangles are counter-clockwise seen from outside.
#[derive(Debug, Clone, PartialEq)]
pub struct SolidMesh {
    /// Name of the product the solid belongs to, when the file gives one.
    pub name: Option<String>,
    pub positions: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// The STEP id of the face each triangle belongs to (the solid's own id for a solid given
    /// as triangles).
    pub faces: Vec<u64>,
}

impl SolidMesh {
    /// Enclosed volume in mm³ (voids subtracted).
    pub fn volume(&self) -> f64 {
        signed_volume(&self.positions, &self.triangles)
    }

    /// Surface area in mm².
    pub fn area(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                triangle_area(a, b, c)
            })
            .sum()
    }

    /// Smallest and largest coordinates.
    pub fn bounds(&self) -> [[f64; 3]; 2] {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &self.positions {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        [lo, hi]
    }
}

/// Every solid of a STEP file, one per placed instance.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StepMesh {
    pub solids: Vec<SolidMesh>,
}

/// Reads a STEP file and meshes each of its B-rep solids (assembly placements and units applied).
///
/// A solid whose mesh would not be closed and consistently oriented, or that uses an entity this
/// crate does not read, fails the whole call: no partial or approximate result is returned.
pub fn read_step(bytes: &[u8], options: &Options) -> Result<StepMesh, Error> {
    read_step_with_progress(bytes, options, &|_| {})
}

/// [`read_step`], calling `progress(share done)` as it goes (0 to 1, by faces meshed within
/// solids meshed; a solid placed again costs nothing).
pub fn read_step_with_progress(
    bytes: &[u8],
    options: &Options,
    progress: &dyn Fn(f64),
) -> Result<StepMesh, Error> {
    read(bytes, options, progress, None)
}

/// Solid `index` of the file alone (as numbered in [`read_step`]'s `solids`), the others not
/// meshed: for meshing one part again.
pub fn read_step_solid(
    bytes: &[u8],
    options: &Options,
    index: usize,
    progress: &dyn Fn(f64),
) -> Result<SolidMesh, Error> {
    let mut m = read(bytes, options, progress, Some(index))?;
    m.solids.pop().ok_or(Error::Invalid { id: 0, msg: format!("the file has no solid {}", index + 1) })
}

/// The placed solids of a parsed file: B-rep id, units, placement, product name.
pub(crate) fn placed_solids(model: &Model) -> Result<Vec<Placed>, Error> {
    let mut placed = Vec::new();
    for root in &model.roots {
        collect(model, root.part, &root.transform, &mut placed)?;
    }
    Ok(placed)
}

fn read(
    bytes: &[u8],
    options: &Options,
    progress: &dyn Fn(f64),
    only: Option<usize>,
) -> Result<StepMesh, Error> {
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !positive(options.linear_deflection) {
        return Err(Error::InvalidOptions(
            "linear_deflection must be finite and positive",
        ));
    }
    if !positive(options.angular_deflection) || options.angular_deflection > std::f64::consts::PI {
        return Err(Error::InvalidOptions(
            "angular_deflection must be in (0, pi]",
        ));
    }
    if !(options.gap_tolerance.is_finite() && options.gap_tolerance >= 0.0) {
        return Err(Error::InvalidOptions(
            "gap_tolerance must be finite and not negative",
        ));
    }
    let x = p21::parse(bytes)?;
    let model = decode_model(&x)?;
    let d = Decoder::new(&x);
    let placed = placed_solids(&model)?;
    let mut cache: HashMap<(u64, u64, u64), Rc<LocalMesh>> = HashMap::new();
    let mut out = StepMesh::default();
    let mut total = 0usize;
    let count = placed.len().max(1) as f64;
    for (solid, (brep, units, transform, name)) in placed.into_iter().enumerate() {
        if only.is_some_and(|k| k != solid) {
            continue;
        }
        let (at, count) = if only.is_some() { (0.0, 1.0) } else { (solid as f64 / count, count) };
        progress(at);
        let key = (brep, units.length_mm.to_bits(), units.angle_rad.to_bits());
        let local = match cache.get(&key) {
            Some(m) => m.clone(),
            None => {
                let m = if d.first(brep)?.name == "TESSELLATED_SOLID" {
                    Rc::new(tessellated_mesh(&d, brep, units, solid)?)
                } else {
                    let b = d.brep(brep, units)?;
                    let budget = options.max_triangles.map(|l| l.saturating_sub(total));
                    let within = |f: f64| progress(at + f / count);
                    mesh_brep(&b, options, solid, budget, &within)?.into()
                };
                cache.insert(key, m.clone());
                m
            }
        };
        total += local.triangles.len();
        if let Some(limit) = options.max_triangles {
            if total > limit {
                return Err(Error::TriangleLimit {
                    count: total,
                    limit,
                });
            }
        }
        let mesh = SolidMesh {
            name,
            positions: local
                .positions
                .iter()
                .map(|&p| transform.apply(p))
                .collect(),
            triangles: local.triangles.clone(),
            faces: local.faces.clone(),
        };
        if mesh.positions.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Error::Invalid {
                id: brep,
                msg: "placed coordinate out of range".into(),
            });
        }
        let volume = mesh.volume();
        if !volume.is_finite() || volume <= 0.0 {
            return Err(Error::Invalid {
                id: brep,
                msg: "placement collapses the solid or its volume is out of range".into(),
            });
        }
        out.solids.push(mesh);
    }
    progress(1.0);
    Ok(out)
}

/// A TESSELLATED_SOLID's triangles as they are: they must close, and are turned outward.
fn tessellated_mesh(d: &Decoder, id: u64, units: Units, solid: usize) -> Result<LocalMesh, Error> {
    let (positions, mut triangles) = d.tessellated(id, units)?;
    if triangles.is_empty() || !closed_oriented(&triangles) {
        return Err(Error::NotWatertight { solid });
    }
    if signed_volume(&positions, &triangles) < 0.0 {
        for t in &mut triangles {
            t.swap(1, 2);
        }
    }
    let faces = vec![id; triangles.len()];
    Ok(LocalMesh { positions, triangles, faces })
}

pub(crate) type Placed = (u64, Units, Transform, Option<String>);

fn collect(m: &Model, part: usize, t: &Transform, out: &mut Vec<Placed>) -> Result<(), Error> {
    if t.m.iter().flatten().any(|v| !v.is_finite()) {
        return Err(Error::Invalid {
            id: 0,
            msg: "assembly transformation out of range".into(),
        });
    }
    let p = &m.parts[part];
    out.extend(
        p.breps
            .iter()
            .map(|&(id, units)| (id, units, t.clone(), p.name.clone())),
    );
    for c in &p.children {
        collect(m, c.part, &t.compose(&c.transform), out)?;
    }
    Ok(())
}
