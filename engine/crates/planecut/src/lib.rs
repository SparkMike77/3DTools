//! Cutting a solid in two along a plane.
//!
//! Every triangle the plane crosses is split where its edges cross it. Each crossing point is
//! computed once per edge, so both halves share them exactly. Vertices within a millionth of the
//! model's size of the plane count as lying on it and are used as they are, so a cut through
//! existing corners or along existing edges adds no slivers. A face lying in the plane goes with
//! the half it bounds.
//!
//! The cut outline is then the open boundary of the half above. It is triangulated once to close
//! both halves: the half above gets that cap as is, the other gets it reversed.
//!
//! If the outline is not a set of separate closed loops (two loops meeting at a single vertex),
//! the plane is moved a hair off the vertices on it and the cut is tried again. If that fails too
//! the caller repairs the solid (closing holes, merging overlaps) and cuts again.

use fixedhash::{HashMap, HashSet};

#[cfg(test)]
mod tests;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

pub const ON_PLANE: f64 = 1e-6; // of the bounding-box diagonal

/// The cut outline is not a set of separate closed loops, or its cap would be wrong.
#[derive(Debug, PartialEq)]
pub struct Unclean(pub &'static str);

pub struct Half {
    pub vertices: Vec<P3>,
    pub triangles: Vec<Tri>,
}

pub struct Cut {
    pub above: Half,
    pub below: Half,
    pub loops: usize,
    pub nudge: f64,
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
fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    a.map(|x| x / l)
}

/// Two unit vectors (u, v) with u x v = -n: outlines on the cut face of the half above run
/// anticlockwise in (u, v).
fn plane_basis(n: P3) -> (P3, P3) {
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = unit(cross(a, n));
    (u, cross(n.map(|x| -x), u))
}

fn area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    0.5 * (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>()
}

/// Whether `pt` is inside `ring` (even-odd).
fn inside(pt: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let n = ring.len();
    let mut c = 0;
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        if (p[1] > pt[1]) != (q[1] > pt[1]) {
            let xs = p[0] + (pt[1] - p[1]) * (q[0] - p[0]) / (q[1] - p[1]);
            if xs > pt[0] {
                c += 1;
            }
        }
    }
    c % 2 == 1
}

/// Each edge used exactly once each way (and no face with a corner repeated).
fn closed_manifold(f: &[Tri]) -> bool {
    if f.iter().any(|t| t[0] == t[1] || t[1] == t[2] || t[2] == t[0]) {
        return false;
    }
    let mut count: HashMap<(u32, u32), i32> = HashMap::default();
    for t in f {
        for k in 0..3 {
            *count.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    count.iter().all(|(&(a, b), &c)| c == 1 && count.get(&(b, a)) == Some(&1))
}

/// Split the faces at the plane. `sg` is each vertex's side: +1, -1, or 0 on the plane.
/// Returns (vertices with the crossing points added, faces above, faces below).
fn split(v: &[P3], f: &[Tri], n: P3, d: &[f64], sg: &[i8]) -> (Vec<P3>, Vec<Tri>, Vec<Tri>) {
    let (mut above, mut below) = (Vec::new(), Vec::new());
    let (mut flat_up, mut flat_down) = (Vec::new(), Vec::new());
    let mut mixed = Vec::new();
    for t in f {
        let s = t.map(|i| sg[i as usize]);
        let (pos, neg) = (s.iter().any(|&x| x > 0), s.iter().any(|&x| x < 0));
        match (pos, neg) {
            (true, false) => above.push(*t),
            (false, true) => below.push(*t),
            (false, false) => {
                // faces in the plane bound the half on their inner side
                let p = t.map(|i| v[i as usize]);
                if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0 {
                    flat_down.push(*t);
                } else {
                    flat_up.push(*t);
                }
            }
            (true, true) => mixed.push(*t),
        }
    }
    above.extend(flat_up);
    below.extend(flat_down);
    if mixed.is_empty() {
        return (v.to_vec(), above, below);
    }
    // rotate each face (keeping its winding) so the vertex that matters comes first: the one on
    // the plane, or else the one alone on its side
    let mut zs: Vec<([u32; 3], [i8; 3])> = Vec::new();
    let mut ls: Vec<([u32; 3], [i8; 3])> = Vec::new();
    for t in mixed {
        let s = t.map(|i| sg[i as usize]);
        let lead = if s.contains(&0) {
            s.iter().position(|&x| x == 0).unwrap()
        } else if s.iter().filter(|&&x| x > 0).count() == 1 {
            s.iter().position(|&x| x > 0).unwrap()
        } else {
            s.iter().position(|&x| x < 0).unwrap()
        };
        let r = [0, 1, 2].map(|k| (lead + k) % 3);
        let (tt, ss) = (r.map(|k| t[k]), r.map(|k| s[k]));
        if s.contains(&0) { zs.push((tt, ss)) } else { ls.push((tt, ss)) }
    }
    // one crossing point per crossed edge, computed from the same end (the lower index) each time
    let nv = v.len() as u64;
    let key = |a: u32, b: u32| a.min(b) as u64 * nv + a.max(b) as u64;
    let mut edges: Vec<u64> = Vec::new();
    for (t, _) in &zs {
        edges.push(key(t[1], t[2]));
    }
    for (t, _) in &ls {
        edges.push(key(t[0], t[1]));
    }
    for (t, _) in &ls {
        edges.push(key(t[0], t[2]));
    }
    let mut uniq = edges.clone();
    uniq.sort_unstable();
    uniq.dedup();
    let id_of: HashMap<u64, u32> = uniq.iter().enumerate().map(|(i, &k)| (k, (v.len() + i) as u32)).collect();
    let mut nvtx = v.to_vec();
    for &k in &uniq {
        let (p, q) = ((k / nv) as usize, (k % nv) as usize);
        let w = d[p] / (d[p] - d[q]);
        nvtx.push([0, 1, 2].map(|j| v[p][j] + w * (v[q][j] - v[p][j])));
    }
    let id = |a: u32, b: u32| id_of[&key(a, b)];
    // on the plane at a: (a, b, x) on b's side, (a, x, c) on c's side
    let (mut t1u, mut t2u, mut t1d, mut t2d) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (t, s) in &zs {
        let x = id(t[1], t[2]);
        let (t1, t2) = ([t[0], t[1], x], [t[0], x, t[2]]);
        if s[1] > 0 {
            t1u.push(t1);
            t2d.push(t2);
        } else {
            t1d.push(t1);
            t2u.push(t2);
        }
    }
    above.extend(t1u);
    above.extend(t2u);
    below.extend(t1d);
    below.extend(t2d);
    // a alone on its side: the triangle at a, and the quad left on the other side
    let (mut lone_u, mut lone_d) = (Vec::new(), Vec::new());
    let (mut q1u, mut q2u, mut q1d, mut q2d) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (t, s) in &ls {
        let (pab, pac) = (id(t[0], t[1]), id(t[0], t[2]));
        let lone = [t[0], pab, pac];
        let (q1, q2) = ([pab, t[1], t[2]], [pab, t[2], pac]);
        if s[0] > 0 {
            lone_u.push(lone);
            q1d.push(q1);
            q2d.push(q2);
        } else {
            lone_d.push(lone);
            q1u.push(q1);
            q2u.push(q2);
        }
    }
    above.extend(lone_u);
    above.extend(q1u);
    above.extend(q2u);
    below.extend(lone_d);
    below.extend(q1d);
    below.extend(q2d);
    (nvtx, above, below)
}

/// The open boundary of `f`, reversed (the way a cap closing it runs), as vertex loops.
fn loops(f: &[Tri]) -> Result<Vec<Vec<u32>>, Unclean> {
    let mut keys: HashSet<(u32, u32)> = HashSet::default();
    let he: Vec<(u32, u32)> = f.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
    for &e in &he {
        if !keys.insert(e) {
            return Err(Unclean("a cut edge is used twice the same way"));
        }
    }
    let mut start = Vec::new();
    let mut nxt: HashMap<u32, u32> = HashMap::default();
    for &(a, b) in &he {
        if !keys.contains(&(b, a)) {
            start.push(b);
            if nxt.insert(b, a).is_some() {
                return Err(Unclean("two outline loops meet at a vertex")); // loops meeting at a vertex
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::default();
    for &s in &start {
        if seen.contains(&s) {
            continue;
        }
        let mut lp = vec![s];
        seen.insert(s);
        let mut j = nxt.get(&s).copied();
        while j != Some(s) {
            let Some(x) = j else { return Err(Unclean("an outline does not close")) };
            if !seen.insert(x) {
                return Err(Unclean("an outline runs into itself"));
            }
            lp.push(x);
            j = nxt.get(&x).copied();
        }
        out.push(lp);
    }
    Ok(out)
}

/// Triangles closing the outline (vertex indices), anticlockwise in 2D.
fn cap(p: &[[f64; 2]], loops: &[Vec<u32>], scale: f64) -> Result<Vec<Tri>, Unclean> {
    let rings: Vec<Vec<[f64; 2]>> = loops.iter().map(|lp| lp.iter().map(|&i| p[i as usize]).collect()).collect();
    let areas: Vec<f64> = rings.iter().map(|r| area(r)).collect();
    // Separate loops never cross, so their filled area (non-zero rule) is the plain sum of their
    // signed areas; crossing loops mean the solid overlaps itself there. (On a grid of 1e-6 x the
    // model's size: the 2D engine's 1 nm grid, scaled.)
    let grid: Vec<flat::Ring> = rings.iter().map(|r| r.iter().map(|q| flat::to_grid([q[0] / scale, q[1] / scale])).collect()).collect();
    let shapes = flat::fill(&grid, flat::Fill::NonZero);
    let ring_area = |r: &flat::Ring| area(&r.iter().map(|&q| flat::from_grid(q)).collect::<Vec<_>>());
    let filled = shapes.iter().map(|s| s.iter().map(ring_area).sum::<f64>()).sum::<f64>().abs() * scale * scale;
    let total: f64 = areas.iter().sum();
    if total <= 0.0 || (filled - total).abs() > 1e-4 * total + (1e-5 * scale).powi(2) {
        return Err(Unclean("the outline crosses itself (the solid overlaps itself)"));
    }
    let outers: Vec<usize> = (0..rings.len()).filter(|&i| areas[i] > 0.0).collect();
    let mut by_area = outers.clone();
    by_area.sort_by(|&a, &b| areas[a].total_cmp(&areas[b]));
    let mut holes: HashMap<usize, Vec<usize>> = outers.iter().map(|&i| (i, Vec::new())).collect();
    for h in (0..rings.len()).filter(|&i| areas[i] <= 0.0) {
        let r = &rings[h];
        let probe = if r.len() < 3 {
            let m = r.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]);
            [m[0] / r.len() as f64, m[1] / r.len() as f64]
        } else {
            r[0]
        };
        let owner = by_area.iter().find(|&&i| inside(probe, &rings[i])).ok_or(Unclean("a hole in the outline is in no outer loop"))?;
        holes.get_mut(owner).unwrap().push(h);
    }
    let mut tris = Vec::new();
    for &o in &outers {
        let group: Vec<usize> = std::iter::once(o).chain(holes[&o].iter().copied()).collect();
        let rs: Vec<Vec<[f64; 2]>> = group.iter().map(|&i| rings[i].clone()).collect();
        let pts: Vec<[f64; 2]> = rs.iter().flatten().copied().collect();
        let idx: Vec<u32> = group.iter().flat_map(|&i| loops[i].iter().copied()).collect();
        let tri = flat::earcut_all(&rs).map_err(|_| Unclean("the cap could not be triangulated"))?;
        let expect: f64 = group.iter().map(|&i| areas[i]).sum();
        let signed: Vec<f64> = tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| pts[i as usize]);
                (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
            })
            .collect();
        if (signed.iter().map(|s| s.abs()).sum::<f64>() / 2.0 - expect).abs() > 1e-6 * expect + (1e-6 * scale).powi(2) {
            return Err(Unclean("the cap's triangles do not cover it"));
        }
        let full = flat::restore_left_out(&rs, tri, true).ok_or(Unclean("the outline could not be triangulated cleanly"))?;
        for t in full {
            tris.push(t.map(|i| idx[i as usize]));
        }
    }
    Ok(tris)
}

fn half(v: &[P3], f: &[Tri]) -> Half {
    let mut used: Vec<u32> = f.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let mut remap = vec![u32::MAX; v.len()];
    for (k, &u) in used.iter().enumerate() {
        remap[u as usize] = k as u32;
    }
    Half { vertices: used.iter().map(|&u| v[u as usize]).collect(), triangles: f.iter().map(|t| t.map(|i| remap[i as usize])).collect() }
}

/// One attempt. Ok(None): the plane misses the solid. Err(Unclean): not a clean cut.
/// With a nudge, Ok(Some(None)) isn't used: a vertex still on the moved plane gives `Skip`.
enum Try {
    Done(Cut),
    Misses,
    Skip,
}

fn try_cut(v: &[P3], f: &[Tri], point: P3, n: P3, scale: f64, nudge: f64) -> Result<Try, Unclean> {
    let d: Vec<f64> = v.iter().map(|&p| dot(sub(p, point), n) - nudge).collect();
    let tol = ON_PLANE * scale;
    if nudge != 0.0 && d.iter().any(|x| x.abs() <= tol) {
        return Ok(Try::Skip);
    }
    let sg: Vec<i8> = d.iter().map(|&x| if x.abs() <= tol { 0 } else if x > 0.0 { 1 } else { -1 }).collect();
    if !sg.iter().any(|&s| s > 0) || !sg.iter().any(|&s| s < 0) {
        return Ok(Try::Misses);
    }
    let (v2, mut fa, mut fb) = split(v, f, n, &d, &sg);
    if fa.is_empty() || fb.is_empty() {
        return Ok(Try::Misses);
    }
    let lps = loops(&fa)?;
    let on = |i: u32| (i as usize) >= v.len() || sg[i as usize] == 0;
    if !lps.iter().all(|lp| lp.iter().all(|&i| on(i))) {
        return Err(Unclean("an opening that is not on the cut (the solid is not closed)")); // an opening that is not on the cut: the input was not closed
    }
    if !lps.is_empty() {
        // none: the plane runs through the empty space between separate pieces
        let (u, w) = plane_basis(n);
        let p2: Vec<[f64; 2]> = v2.iter().map(|&p| [dot(p, u), dot(p, w)]).collect();
        let c = cap(&p2, &lps, scale)?;
        fb.extend(c.iter().map(|t| [t[2], t[1], t[0]]));
        fa.extend(c);
    }
    if !(closed_manifold(&fa) && closed_manifold(&fb)) {
        return Err(Unclean("a half is not closed after capping"));
    }
    Ok(Try::Done(Cut { above: half(&v2, &fa), below: half(&v2, &fb), loops: lps.len(), nudge }))
}

/// Cut with the plane through `point` facing `normal` (a unit vector), moving the plane a hair off
/// the vertices on it if the exact cut is not clean. Ok(None): the plane misses the solid.
/// Err(Unclean): no clean cut (the caller may repair the solid and try again).
pub fn cut_clean(v: &[P3], f: &[Tri], point: P3, n: P3, scale: f64) -> Result<Option<Cut>, Unclean> {
    let mut why = match try_cut(v, f, point, n, scale, 0.0) {
        Ok(Try::Done(c)) => return Ok(Some(c)),
        Ok(_) => return Ok(None),
        Err(u) => u,
    };
    for k in [3.0, -3.0, 7.0, -7.0, 15.0, -15.0] {
        match try_cut(v, f, point, n, scale, k * ON_PLANE * scale) {
            Ok(Try::Done(c)) => return Ok(Some(c)),
            Ok(Try::Misses) => return Ok(None),
            Ok(Try::Skip) => continue,
            Err(u) => why = u,
        }
    }
    Err(why)
}
