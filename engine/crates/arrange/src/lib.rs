//! Exact mesh arrangements: booleans of closed solids, and resolving a mesh whose shells overlap
//! or cross themselves into the solid its winding number describes.
//!
//! Implemented from the published method (Zhou, Grinspun, Zorin, Jacobson, "Mesh Arrangements
//! for Solid Geometry", 2016): every triangle is cut where others cross it, with each point
//! decided exactly (see the `exact` crate) and stored once; the pieces are then kept or dropped
//! by winding number. Nothing is decided with a tolerance.

mod classify;
mod mesh;
mod pairs;
mod triangulate;

use fixedhash::HashMap;

pub use classify::Op;
pub use exact::P3;

use classify::Piece;
use mesh::Loc;
use pairs::Found;

pub struct Output {
    pub vertices: Vec<P3>,
    pub triangles: Vec<[u32; 3]>,
}

/// `op` of the solids described by `triangles`: label 0 is the first operand, 1 the second
/// (ignored for `Op::Resolve`). Each operand must be closed and consistently oriented outward;
/// for booleans each must also be free of self-crossings (use `Op::Resolve` first otherwise).
pub fn run(vertices: &[P3], triangles: &[[u32; 3]], labels: &[u8], op: Op) -> Result<Output, String> {
    let parts: Vec<u32> = labels.iter().map(|&l| l as u32).collect();
    run_parts(vertices, triangles, &parts, 1, op).map(|(o, _)| o)
}

/// `run` for operands made of several meshes: `parts` says which input mesh each triangle is
/// from, and parts from `b_from` on make up the second operand. Each mesh must be a clean solid;
/// they may overlap each other (an operand is the union of its meshes). Also reports how long
/// each stage took (seconds) and how much it handled.
/// Every input mesh must be closed: each edge run once each way (inside and outside mean nothing
/// for a mesh with a hole in it, and the result would depend on which way a ray happened to go).
fn closed_check(vertices: &[P3], triangles: &[[u32; 3]], parts: &[u32]) -> Result<(), String> {
    // points at the same place are one point (meshes often repeat them)
    let mut ids: HashMap<[u64; 3], u32> = HashMap::default();
    let id: Vec<u32> = vertices
        .iter()
        .map(|p| {
            let key = p.map(|x| if x == 0.0 { 0u64 } else { x.to_bits() });
            let n = ids.len() as u32;
            *ids.entry(key).or_insert(n)
        })
        .collect();
    let mut count: HashMap<(u32, u32, u32), i32> = HashMap::default();
    for (i, t) in triangles.iter().enumerate() {
        let part = parts.get(i).copied().unwrap_or(0);
        for k in 0..3 {
            let (a, b) = (id[t[k] as usize], id[t[(k + 1) % 3] as usize]);
            if a == b {
                continue;
            }
            let (key, d) = if a < b { ((part, a, b), 1) } else { ((part, b, a), -1) };
            *count.entry(key).or_insert(0) += d;
        }
    }
    let open = count.values().filter(|&&n| n != 0).count();
    if open > 0 {
        return Err(format!("an operand is not closed ({open} edges without a partner): repair it first"));
    }
    Ok(())
}

pub fn run_parts(
    vertices: &[P3],
    triangles: &[[u32; 3]],
    parts: &[u32],
    b_from: u32,
    op: Op,
) -> Result<(Output, Vec<(String, f64)>), String> {
    let mut log: Vec<(String, f64)> = Vec::new();
    let mut clock = std::time::Instant::now();
    let mut lap = |what: String, log: &mut Vec<(String, f64)>| {
        log.push((what, clock.elapsed().as_secs_f64()));
        clock = std::time::Instant::now();
    };
    let parts: Vec<u32> = if op == Op::Resolve { vec![0; triangles.len()] } else { parts.to_vec() };
    closed_check(vertices, triangles, &parts)?;
    let (welded, faces, mut store) = mesh::build(vertices, triangles, &parts, b_from);
    lap(format!("build ({} faces)", faces.len()), &mut log);

    // 1. Where triangles meet.
    let across = op != Op::Resolve;
    let mut found: Vec<Found> = (0..faces.len()).map(|_| Found::default()).collect();
    let cand = pairs::candidates(&welded, &faces, across);
    lap(format!("candidate pairs ({})", cand.len()), &mut log);
    for &(a, b) in &cand {
        pairs::intersect(&welded, &faces, &mut store, &mut found, a, b);
    }
    lap(format!("pair intersections ({} points so far)", store.pts.len()), &mut log);

    // 2. Points on an edge belong to both faces sharing it.
    let mut on_edge: HashMap<(u32, u32), Vec<u32>> = HashMap::default();
    for (fi, f) in faces.iter().enumerate() {
        for &p in &found[fi].pts {
            if let Loc::Edge(k) = f.locate(&store, p) {
                let (a, b) = (f.v[k], f.v[(k + 1) % 3]);
                on_edge.entry((a.min(b), a.max(b))).or_default().push(p);
            }
        }
    }

    lap("points on edges".into(), &mut log);

    // 3. Cut every face that has anything on it.
    let mut pieces = Vec::new();
    let mut cut_faces = 0;
    for (fi, f) in faces.iter().enumerate() {
        let mut pts = std::mem::take(&mut found[fi].pts);
        for k in 0..3 {
            let (a, b) = (f.v[k], f.v[(k + 1) % 3]);
            if let Some(extra) = on_edge.get(&(a.min(b), a.max(b))) {
                pts.extend(extra);
            }
        }
        let segs = std::mem::take(&mut found[fi].segs);
        let tris = if pts.is_empty() && segs.is_empty() {
            vec![f.v]
        } else {
            cut_faces += 1;
            triangulate::cut(&mut store, f, &pts, &segs)?
        };
        pieces.extend(tris.into_iter().map(|v| Piece { v, face: fi as u32 }));
    }

    lap(format!("cut {cut_faces} faces into {} pieces", pieces.len()), &mut log);

    // 4. Keep what bounds the result.
    let partners: Vec<Vec<u32>> = found.iter_mut().map(|f| std::mem::take(&mut f.partners)).collect();
    let (kept, patches) = classify::select(&welded, &faces, &store, &pieces, &partners, op);
    lap(format!("classify ({patches} patches)"), &mut log);

    // 5. Output in floats: exact points rounded, any that round together welded, triangles that
    //    collapse dropped.
    let mut ids: HashMap<[u64; 3], u32> = HashMap::default();
    let mut remap: HashMap<u32, u32> = HashMap::default();
    let mut out = Output { vertices: Vec::new(), triangles: Vec::new() };
    for t in kept {
        let v = t.map(|p| {
            *remap.entry(p).or_insert_with(|| {
                let c = store.coords(p);
                let key = c.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
                *ids.entry(key).or_insert_with(|| {
                    out.vertices.push(c);
                    (out.vertices.len() - 1) as u32
                })
            })
        });
        if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
            out.triangles.push(v);
        }
    }
    lap("output".into(), &mut log);
    Ok((out, log))
}

#[cfg(test)]
mod tests;
