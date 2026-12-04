//! TESSELLATED_SOLID (AP242 edition 2 on): a solid given as triangles, not exact surfaces.
//! Its faces (TRIANGULATED_FACE, COMPLEX_TRIANGULATED_FACE) index into point lists
//! (COORDINATES_LIST), shared between faces; corners at exactly the same place are one vertex,
//! so faces with separate lists join too.

use std::collections::HashMap;

use super::{Decoder, P3, Units};
use crate::Error;
use crate::p21::Value;

impl Decoder<'_> {
    /// The triangles of TESSELLATED_SOLID `id`, in millimetres, as they are in the file (the
    /// caller checks they close and turns them outward).
    pub(crate) fn tessellated(&self, id: u64, units: Units) -> Result<(Vec<P3>, Vec<[u32; 3]>), Error> {
        let r = self.record(id, "TESSELLATED_SOLID")?;
        let mut weld: HashMap<[u64; 3], u32> = HashMap::new();
        let mut positions: Vec<P3> = Vec::new();
        let mut triangles = Vec::new();
        let mut lists: HashMap<u64, Vec<P3>> = HashMap::new();
        for item in self.references(id, r.params.get(1))? {
            let face = self.first(item)?;
            let (coords, pnindex, strips, fans, plain) = match face.name.as_str() {
                "TRIANGULATED_FACE" => (
                    self.reference(item, face.params.get(1))?,
                    face.params.get(5),
                    None,
                    None,
                    face.params.get(6),
                ),
                "COMPLEX_TRIANGULATED_FACE" => (
                    self.reference(item, face.params.get(1))?,
                    face.params.get(5),
                    face.params.get(6),
                    face.params.get(7),
                    None,
                ),
                // edges and vertices of the tessellation carry nothing to mesh
                "TESSELLATED_EDGE" | "TESSELLATED_CONNECTING_EDGE" | "TESSELLATED_VERTEX" => continue,
                other => {
                    return Err(Error::Unsupported { entity: other.to_string(), id: item });
                }
            };
            if !lists.contains_key(&coords) {
                let c = self.record(coords, "COORDINATES_LIST")?;
                let pts = match c.params.get(2) {
                    Some(Value::List(items)) => items
                        .iter()
                        .map(|p| {
                            let v = self.reals(coords, Some(p))?;
                            match v[..] {
                                [x, y, z] => Ok([x, y, z]),
                                _ => self.invalid(coords, "expected points of three coordinates"),
                            }
                        })
                        .collect::<Result<Vec<P3>, Error>>()?,
                    _ => return self.invalid(coords, "expected a list of points"),
                };
                lists.insert(coords, pts);
            }
            let pts = &lists[&coords];
            // Face indices count from 1, into pnindex when it is given, else into the points.
            let pnindex = match pnindex {
                Some(Value::List(l)) if !l.is_empty() => self.counts(item, pnindex)?,
                _ => Vec::new(),
            };
            let mut vertex = |i: usize| -> Result<u32, Error> {
                let k = if pnindex.is_empty() { i } else {
                    *pnindex.get(i.wrapping_sub(1)).ok_or_else(|| Error::Invalid { id: item, msg: "index past pnindex".into() })?
                };
                let p = *pts.get(k.wrapping_sub(1)).ok_or_else(|| Error::Invalid { id: item, msg: "index past the point list".into() })?;
                let key = p.map(|x| (x + 0.0).to_bits());
                Ok(*weld.entry(key).or_insert_with(|| {
                    positions.push(p.map(|x| x * units.length_mm));
                    (positions.len() - 1) as u32
                }))
            };
            let mut push = |a: usize, b: usize, c: usize, tris: &mut Vec<[u32; 3]>| -> Result<(), Error> {
                let t = [vertex(a)?, vertex(b)?, vertex(c)?];
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    tris.push(t);
                }
                Ok(())
            };
            if let Some(v) = plain {
                for t in self.index_lists(item, Some(v))? {
                    if t.len() != 3 {
                        return self.invalid(item, "a triangle needs three corners");
                    }
                    push(t[0], t[1], t[2], &mut triangles)?;
                }
            }
            if let Some(v) = strips {
                for s in self.index_lists(item, Some(v))? {
                    // (1 2 3), (3 2 4), (3 4 5), ...: every other one turned back
                    for i in 2..s.len() {
                        if i % 2 == 0 {
                            push(s[i - 2], s[i - 1], s[i], &mut triangles)?;
                        } else {
                            push(s[i - 1], s[i - 2], s[i], &mut triangles)?;
                        }
                    }
                }
            }
            if let Some(v) = fans {
                for f in self.index_lists(item, Some(v))? {
                    for i in 2..f.len() {
                        push(f[0], f[i - 1], f[i], &mut triangles)?;
                    }
                }
            }
        }
        Ok((positions, triangles))
    }

    fn counts(&self, id: u64, v: Option<&Value>) -> Result<Vec<usize>, Error> {
        match v {
            Some(Value::List(items)) => items
                .iter()
                .map(|i| match i {
                    Value::Int(n) if *n >= 1 => Ok(*n as usize),
                    _ => self.invalid(id, "expected a positive index"),
                })
                .collect(),
            _ => self.invalid(id, "expected a list of indices"),
        }
    }

    fn index_lists(&self, id: u64, v: Option<&Value>) -> Result<Vec<Vec<usize>>, Error> {
        match v {
            Some(Value::List(items)) => items.iter().map(|l| self.counts(id, Some(l))).collect(),
            Some(Value::Unset) | None => Ok(Vec::new()),
            _ => self.invalid(id, "expected lists of indices"),
        }
    }
}
