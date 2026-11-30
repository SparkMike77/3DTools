//! Convex hulls: quickhull in 3D (which side of a face a point is on decided exactly), and
//! Andrew's monotone chain in 2D.

use fixedhash::HashMap;

type P3 = [f64; 3];

fn c3(p: P3) -> robust::Coord3D<f64> {
    robust::Coord3D { x: p[0], y: p[1], z: p[2] }
}

/// Positive when d is above the plane of a, b, c (seen from above, a b c anticlockwise).
fn above(a: P3, b: P3, c: P3, d: P3) -> f64 {
    -robust::orient3d(c3(a), c3(b), c3(c), c3(d))
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

struct Face {
    v: [u32; 3],
    alive: bool,
    outside: Vec<u32>,
}

/// The triangles of the convex hull of `pts`, each anticlockwise seen from outside. Err when
/// the points are all in one plane (or on a line, or one point).
pub fn hull3d(pts: &[P3]) -> Result<Vec<[u32; 3]>, String> {
    let n = pts.len();
    if n < 4 {
        return Err("fewer than four points".into());
    }
    // a first tetrahedron: two points far apart, the farthest from their line, the farthest
    // from that plane (any point not exactly in it will do)
    let ext = |k: usize, max: bool| -> usize {
        (0..n).max_by(|&i, &j| if max { pts[i][k].total_cmp(&pts[j][k]) } else { pts[j][k].total_cmp(&pts[i][k]) }).unwrap()
    };
    let mut best = (0usize, 0usize, -1.0f64);
    for k in 0..3 {
        let (i, j) = (ext(k, false), ext(k, true));
        let d = dot(sub(pts[i], pts[j]), sub(pts[i], pts[j]));
        if d > best.2 {
            best = (i, j, d);
        }
    }
    let (a, b) = (best.0, best.1);
    if best.2 <= 0.0 {
        return Err("all the points are the same".into());
    }
    let ab = sub(pts[b], pts[a]);
    let c = (0..n)
        .max_by(|&i, &j| {
            let x = cross(ab, sub(pts[i], pts[a]));
            let y = cross(ab, sub(pts[j], pts[a]));
            dot(x, x).total_cmp(&dot(y, y))
        })
        .unwrap();
    let nrm = cross(ab, sub(pts[c], pts[a]));
    if dot(nrm, nrm) <= 0.0 {
        return Err("the points are in a line".into());
    }
    let d = (0..n)
        .filter(|&i| above(pts[a], pts[b], pts[c], pts[i]) != 0.0)
        .max_by(|&i, &j| dot(nrm, sub(pts[i], pts[a])).abs().total_cmp(&dot(nrm, sub(pts[j], pts[a])).abs()))
        .ok_or("the points are all in one plane")?;
    let (a, b, c, d) = (a as u32, b as u32, c as u32, d as u32);
    let mut tet = [[a, b, c], [a, d, b], [b, d, c], [c, d, a]];
    if above(pts[a as usize], pts[b as usize], pts[c as usize], pts[d as usize]) > 0.0 {
        for f in tet.iter_mut() {
            f.swap(1, 2);
        }
    }
    let mut faces: Vec<Face> = Vec::new();
    let mut edge: HashMap<(u32, u32), usize> = HashMap::default();
    let add = |faces: &mut Vec<Face>, edge: &mut HashMap<(u32, u32), usize>, v: [u32; 3]| -> usize {
        let i = faces.len();
        for k in 0..3 {
            edge.insert((v[k], v[(k + 1) % 3]), i);
        }
        faces.push(Face { v, alive: true, outside: Vec::new() });
        i
    };
    let out_of = |v: [u32; 3], p: u32| above(pts[v[0] as usize], pts[v[1] as usize], pts[v[2] as usize], pts[p as usize]) > 0.0;
    let height = |v: [u32; 3], p: u32| {
        let (pa, pb, pc) = (pts[v[0] as usize], pts[v[1] as usize], pts[v[2] as usize]);
        let nn = cross(sub(pb, pa), sub(pc, pa));
        dot(nn, sub(pts[p as usize], pa)) / dot(nn, nn).sqrt().max(1e-300)
    };
    for f in tet {
        add(&mut faces, &mut edge, f);
    }
    for p in 0..n as u32 {
        if [a, b, c, d].contains(&p) {
            continue;
        }
        if let Some(f) = (0..4).find(|&f| out_of(faces[f].v, p)) {
            faces[f].outside.push(p);
        }
    }
    let mut todo: Vec<usize> = (0..4).collect();
    while let Some(f) = todo.pop() {
        if !faces[f].alive || faces[f].outside.is_empty() {
            continue;
        }
        let v = faces[f].v;
        let eye = *faces[f].outside.iter().max_by(|&&x, &&y| height(v, x).total_cmp(&height(v, y))).unwrap();
        // the faces the eye sees, found by spreading from this one
        let mut visible = vec![f];
        let mut seen = fixedhash::HashSet::from_iter([f]);
        let mut k = 0;
        while k < visible.len() {
            let g = visible[k];
            k += 1;
            let gv = faces[g].v;
            for e in 0..3 {
                let h = edge[&(gv[(e + 1) % 3], gv[e])];
                if !seen.contains(&h) && out_of(faces[h].v, eye) {
                    seen.insert(h);
                    visible.push(h);
                }
            }
        }
        // the horizon: edges of visible faces whose other face is not visible
        let mut horizon = Vec::new();
        let mut orphans = Vec::new();
        for &g in &visible {
            let gv = faces[g].v;
            for e in 0..3 {
                let (p, q) = (gv[e], gv[(e + 1) % 3]);
                if !seen.contains(&edge[&(q, p)]) {
                    horizon.push((p, q));
                }
            }
        }
        for &g in &visible {
            let gv = faces[g].v;
            faces[g].alive = false;
            orphans.extend(std::mem::take(&mut faces[g].outside));
            for e in 0..3 {
                edge.remove(&(gv[e], gv[(e + 1) % 3]));
            }
        }
        let new: Vec<usize> = horizon.iter().map(|&(p, q)| add(&mut faces, &mut edge, [p, q, eye])).collect();
        for p in orphans {
            if p == eye {
                continue;
            }
            if let Some(&g) = new.iter().find(|&&g| out_of(faces[g].v, p)) {
                faces[g].outside.push(p);
            }
        }
        todo.extend(new);
    }
    Ok(faces.iter().filter(|f| f.alive).map(|f| f.v).collect())
}

/// The convex outline of 2D points, anticlockwise, as indices (points along an edge left out).
pub fn hull2d(pts: &[[f64; 2]]) -> Result<Vec<u32>, String> {
    let mut idx: Vec<u32> = (0..pts.len() as u32).collect();
    idx.sort_by(|&i, &j| pts[i as usize][0].total_cmp(&pts[j as usize][0]).then(pts[i as usize][1].total_cmp(&pts[j as usize][1])));
    idx.dedup_by(|a, b| pts[*a as usize] == pts[*b as usize]);
    if idx.len() < 3 {
        return Err("fewer than three distinct points".into());
    }
    let turn = |o: u32, a: u32, b: u32| {
        let (o, a, b) = (pts[o as usize], pts[a as usize], pts[b as usize]);
        robust::orient2d(robust::Coord { x: o[0], y: o[1] }, robust::Coord { x: a[0], y: a[1] }, robust::Coord { x: b[0], y: b[1] })
    };
    let mut lower: Vec<u32> = Vec::new();
    for &p in &idx {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<u32> = Vec::new();
    for &p in idx.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    if lower.len() < 3 {
        return Err("the points are in a line".into());
    }
    Ok(lower)
}
