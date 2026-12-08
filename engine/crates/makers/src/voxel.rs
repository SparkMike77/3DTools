//! Any closed surface, however it crosses itself or overlaps other shells, as one valid solid:
//! what it encloses (a non-zero winding number) found on a grid, and the boundary of that rebuilt
//! by marching tetrahedra. Written for 3DTools.
//!
//! Each grid line along x, y and z is cut by the surface exactly (where it crosses each triangle,
//! and which way); along z the crossings, counted up with their directions, give the winding
//! number at every grid point. The new surface's vertices lie on the grid's edges where the inside
//! changes: on the line's own crossing there, so the shape keeps the original's surfaces to well
//! under the grid's spacing; on a diagonal of the cells (the tetrahedra's), at its middle. Each
//! cube is split into six tetrahedra the same way everywhere (Kuhn's), so neighbouring cells agree
//! and the result is closed and manifold, and no two of its triangles cross: each lies in its own
//! tetrahedron.

use std::collections::HashMap;

type P3 = [f64; 3];

/// What a surface encloses, on a grid: which grid points are inside, and the exact crossings of
/// every grid line.
struct Grid {
    origin: P3,
    h: f64,
    n: [usize; 3],
    inside: Vec<bool>,
    /// per axis, per grid line along it: (position along it, +1 / -1)
    cuts: [Vec<Vec<(f64, i8)>>; 3],
}

impl Grid {
    fn at(&self, k: usize, i: usize) -> f64 {
        self.origin[k] + i as f64 * self.h
    }

    fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.n[0] * (j + self.n[1] * k)
    }

    fn point(&self, g: [usize; 3]) -> P3 {
        [self.at(0, g[0]), self.at(1, g[1]), self.at(2, g[2])]
    }

    /// Where the surface crosses the edge from grid point `g` to its neighbour along axis `a`:
    /// the line's own crossing nearest the edge's middle, or the middle.
    fn crossing(&self, g: [usize; 3], a: usize) -> P3 {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let list = &self.cuts[a][g[b] + g[c] * self.n[b]];
        let (s, e) = (self.at(a, g[a]), self.at(a, g[a] + 1));
        let mid = (s + e) / 2.0;
        let x = list.iter().filter(|x| x.0 >= s && x.0 <= e).map(|x| x.0)
            .min_by(|p, q| (p - mid).abs().total_cmp(&(q - mid).abs()))
            .unwrap_or(mid)
            .clamp(s + 0.02 * self.h, e - 0.02 * self.h);
        let mut p = self.point(g);
        p[a] = x;
        p
    }
}

/// The solid `v`, `t` encloses (every shell closed; overlapping and self-crossing allowed), at
/// grid spacing `h`, by marching tetrahedra (see the module notes). Its triangles face out.
pub fn solidify(v: &[P3], t: &[[u32; 3]], h: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    match grid(v, t, h) {
        Some(g) => tetrahedra(&g),
        None => (Vec::new(), Vec::new()),
    }
}

fn grid(v: &[P3], t: &[[u32; 3]], h: f64) -> Option<Grid> {
    if v.is_empty() || t.is_empty() || !(h > 0.0) {
        return None;
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // off any round numbers the model's coordinates sit on, so grid lines miss its edges
    let jitter = [0.318_309_886, 0.271_828_182, 0.141_421_356];
    let origin: P3 = std::array::from_fn(|k| lo[k] - 2.0 * h + jitter[k] * h);
    let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - origin[k]) / h).ceil() as usize + 3);
    let at = |k: usize, i: usize| origin[k] + i as f64 * h;
    let tris: Vec<[P3; 3]> = t.iter().map(|tr| tr.map(|i| v[i as usize])).collect();

    // crossings of every grid line along axis `a`: (position along it, +1 or -1)
    let lines = |a: usize| -> Vec<Vec<(f64, i8)>> {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let mut out = vec![Vec::new(); n[b] * n[c]];
        for tri in &tris {
            let (mut bl, mut bh, mut cl, mut ch) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for p in tri {
                bl = bl.min(p[b]);
                bh = bh.max(p[b]);
                cl = cl.min(p[c]);
                ch = ch.max(p[c]);
            }
            let i0 = ((bl - origin[b]) / h).ceil().max(0.0) as usize;
            let i1 = (((bh - origin[b]) / h).floor().max(-1.0) as isize).min(n[b] as isize - 1);
            let j0 = ((cl - origin[c]) / h).ceil().max(0.0) as usize;
            let j1 = (((ch - origin[c]) / h).floor().max(-1.0) as isize).min(n[c] as isize - 1);
            if i1 < i0 as isize || j1 < j0 as isize {
                continue;
            }
            let [p, q, r] = *tri;
            // twice the signed area in the (b, c) plane: which way the triangle faces along a
            let area = (q[b] - p[b]) * (r[c] - p[c]) - (r[b] - p[b]) * (q[c] - p[c]);
            if area == 0.0 {
                continue;
            }
            let sign: i8 = if area > 0.0 { 1 } else { -1 };
            for i in i0..=i1 as usize {
                let yb = at(b, i);
                for j in j0..=j1 as usize {
                    let yc = at(c, j);
                    // barycentric weights of (yb, yc) in the projected triangle
                    let w0 = ((q[b] - yb) * (r[c] - yc) - (r[b] - yb) * (q[c] - yc)) / area;
                    let w1 = ((r[b] - yb) * (p[c] - yc) - (p[b] - yb) * (r[c] - yc)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    out[i + j * n[b]].push((w0 * p[a] + w1 * q[a] + w2 * r[a], sign));
                }
            }
        }
        for l in &mut out {
            l.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        out
    };
    let cuts: [Vec<Vec<(f64, i8)>>; 3] = [lines(0), lines(1), lines(2)];

    // inside: where the winding number is not zero, counted from below along each axis and taken
    // by majority (two of three): a small hole the surface was left with lets the count along
    // the lines through it run on wrong, but only along one axis
    let idx = |i: usize, j: usize, k: usize| i + n[0] * (j + n[1] * k);
    let mut votes = vec![0u8; n[0] * n[1] * n[2]];
    for a in 0..3 {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        for jc in 0..n[c] {
            for ib in 0..n[b] {
                let list = &cuts[a][ib + jc * n[b]];
                let mut w = 0i32;
                let mut next = 0;
                for ka in 0..n[a] {
                    let x = at(a, ka);
                    while next < list.len() && list[next].0 < x {
                        w += list[next].1 as i32;
                        next += 1;
                    }
                    if w != 0 {
                        let mut g = [0usize; 3];
                        g[a] = ka;
                        g[b] = ib;
                        g[c] = jc;
                        votes[idx(g[0], g[1], g[2])] += 1;
                    }
                }
            }
        }
    }
    let mut inside = vec![false; n[0] * n[1] * n[2]];
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                // the grid's own boundary is outside, so nothing can leak out of it
                let edge = i == 0 || j == 0 || k == 0 || i == n[0] - 1 || j == n[1] - 1 || k == n[2] - 1;
                inside[idx(i, j, k)] = votes[idx(i, j, k)] >= 2 && !edge;
            }
        }
    }
    Some(Grid { origin, h, n, inside, cuts })
}

/// Grid points made inside until no two inside points (nor two outside ones) meet only across
/// a diagonal: a square of the grid with one diagonal in and the other out, or a cube with only
/// two opposite corners in (or out). Such a grid is "well-composed", and the surface between its
/// inside and outside is a manifold (no pinched edges or corners). Only ever fills, a cell or two
/// at a time, so the shape grows by at most a grid step there. The grid's boundary stays out.
fn well_composed(g: &mut Grid) {
    let n = g.n;
    let border = |i: usize, j: usize, k: usize| i == 0 || j == 0 || k == 0 || i == n[0] - 1 || j == n[1] - 1 || k == n[2] - 1;
    let cell = |c: usize| (c % n[0], (c / n[0]) % n[1], c / (n[0] * n[1]));
    // the cells the surface passes through (corners both in and out): only these can be wrong,
    // and after that only the cells round a point that was filled
    let mut todo: Vec<usize> = Vec::new();
    for k in 0..n[2] - 1 {
        for j in 0..n[1] - 1 {
            for i in 0..n[0] - 1 {
                let first = g.inside[g.idx(i, j, k)];
                if (0..8).any(|d| g.inside[g.idx(i + (d & 1), j + ((d >> 1) & 1), k + ((d >> 2) & 1))] != first) {
                    todo.push(g.idx(i, j, k));
                }
            }
        }
    }
    for _ in 0..32 {
        if todo.is_empty() {
            break;
        }
        let mut filled: Vec<[usize; 3]> = Vec::new();
        for &c in &todo {
            let (i, j, k) = cell(c);
            if i + 1 >= n[0] || j + 1 >= n[1] || k + 1 >= n[2] {
                continue;
            }
            let corners: [usize; 8] = std::array::from_fn(|d| g.idx(i + (d & 1), j + ((d >> 1) & 1), k + ((d >> 2) & 1)));
            let ins: [bool; 8] = corners.map(|x| g.inside[x]);
            let count = ins.iter().filter(|&&x| x).count();
            if count == 0 || count == 8 {
                continue;
            }
            let mut fill: Vec<usize> = Vec::new();
            // the six faces: corner sets differing in two of the three bits
            for (fixed, val) in [(0usize, 0usize), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)] {
                let f: Vec<usize> = (0..8).filter(|d| (d >> fixed) & 1 == val).collect();
                // f in bit order: 00, 01, 10, 11 of the other two bits: diagonals (0,3), (1,2)
                if ins[f[0]] == ins[f[3]] && ins[f[1]] == ins[f[2]] && ins[f[0]] != ins[f[1]] {
                    fill.extend(f.iter().filter(|&&d| !ins[d]));
                }
            }
            // two opposite corners alone, in (joined along an edge path) or out (filled)
            for d in 0..4usize {
                let e = 7 - d;
                if count == 2 && ins[d] && ins[e] {
                    fill.push(d ^ 1);
                    fill.push(e ^ 4);
                } else if count == 6 && !ins[d] && !ins[e] {
                    fill.push(d);
                    fill.push(e);
                }
            }
            for d in fill {
                let (x, y, z) = (i + (d & 1), j + ((d >> 1) & 1), k + ((d >> 2) & 1));
                if !border(x, y, z) && !g.inside[corners[d]] {
                    g.inside[corners[d]] = true;
                    filled.push([x, y, z]);
                }
            }
        }
        let mut next: Vec<usize> = Vec::new();
        for p in filled {
            for d in 0..8 {
                let (dx, dy, dz) = (d & 1, (d >> 1) & 1, (d >> 2) & 1);
                if p[0] >= dx && p[1] >= dy && p[2] >= dz {
                    next.push(g.idx(p[0] - dx, p[1] - dy, p[2] - dz));
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        todo = next;
    }
}

/// The boundary of the grid's inside as a surface net: a vertex in every cell the boundary
/// passes through (at the middle of where it crosses the cell's edges), and for every grid edge
/// it crosses, a quad (two triangles) joining the four cells round that edge.
fn nets(g: &Grid) -> (Vec<P3>, Vec<[u32; 3]>) {
    let n = g.n;
    let mut cell_vertex: HashMap<usize, u32> = HashMap::new();
    let mut verts: Vec<P3> = Vec::new();
    let mut vertex = |c: [usize; 3], verts: &mut Vec<P3>| -> u32 {
        let key = g.idx(c[0], c[1], c[2]);
        *cell_vertex.entry(key).or_insert_with(|| {
            let mut sum = [0.0f64; 3];
            let mut m = 0.0f64;
            for a in 0..3 {
                let (b, cc) = ((a + 1) % 3, (a + 2) % 3);
                for db in 0..2 {
                    for dc in 0..2 {
                        let mut p = c;
                        p[b] += db;
                        p[cc] += dc;
                        let mut q = p;
                        q[a] += 1;
                        if g.inside[g.idx(p[0], p[1], p[2])] != g.inside[g.idx(q[0], q[1], q[2])] {
                            let x = g.crossing(p, a);
                            for k in 0..3 {
                                sum[k] += x[k];
                            }
                            m += 1.0;
                        }
                    }
                }
            }
            verts.push(sum.map(|x| x / m.max(1.0)));
            verts.len() as u32 - 1
        })
    };
    let mut tris = Vec::new();
    for k in 1..n[2] - 1 {
        for j in 1..n[1] - 1 {
            for i in 1..n[0] - 1 {
                let p = [i, j, k];
                let here = g.inside[g.idx(i, j, k)];
                for a in 0..3 {
                    let mut q = p;
                    q[a] += 1;
                    if q[a] >= n[a] || g.inside[g.idx(q[0], q[1], q[2])] == here {
                        continue;
                    }
                    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                    // the four cells round the edge, counter-clockwise about +a
                    let cell = |db: usize, dc: usize| {
                        let mut x = p;
                        x[b] -= db;
                        x[c] -= dc;
                        x
                    };
                    let mut quad = [vertex(cell(0, 0), &mut verts), vertex(cell(1, 0), &mut verts), vertex(cell(1, 1), &mut verts), vertex(cell(0, 1), &mut verts)];
                    if !here {
                        // inside beyond: the surface faces back along -a
                        quad.reverse();
                    }
                    let d02 = dist2(verts[quad[0] as usize], verts[quad[2] as usize]);
                    let d13 = dist2(verts[quad[1] as usize], verts[quad[3] as usize]);
                    if d02 <= d13 {
                        tris.push([quad[0], quad[1], quad[2]]);
                        tris.push([quad[0], quad[2], quad[3]]);
                    } else {
                        tris.push([quad[1], quad[2], quad[3]]);
                        tris.push([quad[1], quad[3], quad[0]]);
                    }
                }
            }
        }
    }
    (verts, tris)
}

fn dist2(a: P3, b: P3) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The boundary of the grid's inside by marching tetrahedra.
fn tetrahedra(gr: &Grid) -> (Vec<P3>, Vec<[u32; 3]>) {
    let (n, inside) = (gr.n, &gr.inside);
    let at = |k: usize, i: usize| gr.at(k, i);
    let idx = |i: usize, j: usize, k: usize| gr.idx(i, j, k);
    let crossing = |g: [usize; 3], a: usize| gr.crossing(g, a);
    // Kuhn's six tetrahedra of the unit cube: one per order of stepping along x, y, z
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let mut verts: Vec<P3> = Vec::new();
    let mut tris_out: Vec<[u32; 3]> = Vec::new();
    let mut edge_vertex: HashMap<(usize, usize), u32> = HashMap::new();
    let key = |g: [usize; 3]| idx(g[0], g[1], g[2]);
    for k in 0..n[2] - 1 {
        for j in 0..n[1] - 1 {
            for i in 0..n[0] - 1 {
                let base = [i, j, k];
                let corner = |d: [usize; 3]| inside[idx(i + d[0], j + d[1], k + d[2])];
                let mut any = false;
                let mut all = true;
                for d in 0..8 {
                    let c = corner([d & 1, (d >> 1) & 1, (d >> 2) & 1]);
                    any |= c;
                    all &= c;
                }
                if !any || all {
                    continue;
                }
                for order in ORDERS {
                    let mut g = base;
                    let mut tet = [base; 4];
                    for (s, &ax) in order.iter().enumerate() {
                        g[ax] += 1;
                        tet[s + 1] = g;
                    }
                    let ins: [bool; 4] = tet.map(|g| inside[key(g)]);
                    let count = ins.iter().filter(|&&x| x).count();
                    if count == 0 || count == 4 {
                        continue;
                    }
                    let mut vertex = |a: [usize; 3], b: [usize; 3]| -> u32 {
                        let (ka, kb) = (key(a), key(b));
                        let e = (ka.min(kb), ka.max(kb));
                        *edge_vertex.entry(e).or_insert_with(|| {
                            let diff: Vec<usize> = (0..3).filter(|&x| a[x] != b[x]).collect();
                            let p = if diff.len() == 1 {
                                let ax = diff[0];
                                crossing(if a[ax] < b[ax] { a } else { b }, ax)
                            } else {
                                let pa = [at(0, a[0]), at(1, a[1]), at(2, a[2])];
                                let pb = [at(0, b[0]), at(1, b[1]), at(2, b[2])];
                                std::array::from_fn(|x| (pa[x] + pb[x]) / 2.0)
                            };
                            verts.push(p);
                            verts.len() as u32 - 1
                        })
                    };
                    let (inn, out): (Vec<usize>, Vec<usize>) = (0..4).partition(|&x| ins[x]);
                    let mut faces: Vec<[u32; 3]> = Vec::new();
                    if inn.len() == 1 || out.len() == 1 {
                        let (lone, rest) = if inn.len() == 1 { (inn[0], &out) } else { (out[0], &inn) };
                        let e: Vec<u32> = rest.iter().map(|&r| vertex(tet[lone], tet[r])).collect();
                        faces.push([e[0], e[1], e[2]]);
                    } else {
                        let (a, b) = (inn[0], inn[1]);
                        let (c, d) = (out[0], out[1]);
                        let (ac, ad, bc, bd) = (vertex(tet[a], tet[c]), vertex(tet[a], tet[d]), vertex(tet[b], tet[c]), vertex(tet[b], tet[d]));
                        faces.push([ac, ad, bd]);
                        faces.push([ac, bd, bc]);
                    }
                    // facing out: away from the tetrahedron's inside corners
                    let pc = |gs: &[usize]| -> P3 {
                        let m = gs.len() as f64;
                        std::array::from_fn(|x| gs.iter().map(|&s| at(x, tet[s][x])).sum::<f64>() / m)
                    };
                    let towards = { let (a, b) = (pc(&out), pc(&inn)); [a[0] - b[0], a[1] - b[1], a[2] - b[2]] };
                    for f in faces {
                        let (p, q, r) = (verts[f[0] as usize], verts[f[1] as usize], verts[f[2] as usize]);
                        let u = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
                        let w = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
                        let nrm = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                        let d = nrm[0] * towards[0] + nrm[1] * towards[1] + nrm[2] * towards[2];
                        tris_out.push(if d >= 0.0 { f } else { [f[0], f[2], f[1]] });
                    }
                }
            }
        }
    }
    (verts, tris_out)
}

/// [`solidify`] made light enough to work with: shells smaller than a few grid cells (crumbs left
/// by surfaces that only just touched) dropped, then simplified to about `h / 4` of the grid's
/// surface, and any crossing the simplification made settled by an exact repair. If that does
/// not give a valid solid, the grid's own surface (valid by construction).
pub fn solid(v: &[P3], t: &[[u32; 3]], h: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    let Some(mut g) = grid(v, t, h) else { return (Vec::new(), Vec::new()) };
    well_composed(&mut g);
    let (nv, nt) = nets(&g);
    let nt = drop_crumbs(&nv, &nt, 8.0 * h * h * h);
    let (sv, st, _) = simplify::simplify(&nv, &nt, nt.len() / 6, Some(h * 0.25), &mut |_| {});
    let d = check::diagnose(&sv, &st, None);
    if d.valid() {
        return (sv, st);
    }
    // a few crossings where a collapse folded a thin part through itself: settled exactly (few,
    // so quickly), else simplified less, else the net as it was
    if d.degenerate + d.duplicate + d.open_edges + d.nonmanifold_edges + d.nonmanifold_vertices + d.flipped_edges == 0 {
        // one exact merge, without the repair's ladder of coarser retries (each as slow again)
        let once = repair::Settings { coarse_weld: false, flatten: false, ..repair::Settings::default() };
        let r = repair::repair_with(&sv, &st, &once, true, &mut |_| {}, &|_, _| true);
        if check::diagnose(&r.vertices, &r.triangles, None).valid() {
            return (r.vertices, r.triangles);
        }
    }
    let (sv2, st2, _) = simplify::simplify(&nv, &nt, nt.len() / 3, Some(h * 0.08), &mut |_| {});
    if check::diagnose(&sv2, &st2, None).valid() {
        return (sv2, st2);
    }
    let (cv, ct) = compact(&nv, &nt);
    if check::diagnose(&cv, &ct, None).valid() {
        return (cv, ct);
    }
    // the tetrahedra's surface, valid by construction
    let (tv, tt) = tetrahedra(&g);
    let tt = drop_crumbs(&tv, &tt, 8.0 * h * h * h);
    compact(&tv, &tt)
}

/// The triangles of the shells (sets of triangles joined at corners) enclosing at least `least`.
fn drop_crumbs(v: &[P3], t: &[[u32; 3]], least: f64) -> Vec<[u32; 3]> {
    let mut parent: Vec<u32> = (0..v.len() as u32).collect();
    fn find(p: &mut [u32], mut x: u32) -> u32 {
        while p[x as usize] != x {
            p[x as usize] = p[p[x as usize] as usize];
            x = p[x as usize];
        }
        x
    }
    for tr in t {
        let a = find(&mut parent, tr[0]);
        for &o in &tr[1..] {
            let b = find(&mut parent, o);
            if a != b {
                parent[b as usize] = a;
            }
        }
    }
    let mut volume: HashMap<u32, f64> = HashMap::new();
    for tr in t {
        let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]);
        let vol = (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0;
        *volume.entry(find(&mut parent, tr[0])).or_default() += vol;
    }
    t.iter().filter(|tr| volume[&find(&mut parent, tr[0])].abs() >= least).copied().collect()
}

/// The vertices the triangles use, renumbered.
fn compact(v: &[P3], t: &[[u32; 3]]) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut new = vec![u32::MAX; v.len()];
    let mut out = Vec::new();
    let tris = t.iter().map(|tr| tr.map(|i| {
        if new[i as usize] == u32::MAX {
            new[i as usize] = out.len() as u32;
            out.push(v[i as usize]);
        }
        new[i as usize]
    })).collect();
    (out, tris)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(c: P3, s: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
        let v: Vec<P3> = (0..8).map(|i| [c[0] + if i & 1 == 0 { -s } else { s }, c[1] + if i & 2 == 0 { -s } else { s }, c[2] + if i & 4 == 0 { -s } else { s }]).collect();
        let t = vec![[0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5]];
        (v, t)
    }

    #[test]
    fn overlapping_cubes_become_one_valid_solid() {
        let (mut v, mut t) = cube([0.0; 3], 1.0);
        let (v2, t2) = cube([0.9, 0.7, 0.4], 1.0);
        let at = v.len() as u32;
        v.extend(v2);
        t.extend(t2.into_iter().map(|tr| tr.map(|i| i + at)));
        let (rv, rt) = solidify(&v, &t, 0.1);
        let d = check::diagnose(&rv, &rt, None);
        assert!(d.valid(), "{d:?}");
        assert_eq!(d.shells, 1);
        // the union's volume: two 8-unit cubes overlapping in 1.1 x 1.3 x 1.6
        let vol: f64 = rt.iter().map(|tr| {
            let (a, b, c) = (rv[tr[0] as usize], rv[tr[1] as usize], rv[tr[2] as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        }).sum();
        let want = 16.0 - 1.1 * 1.3 * 1.6;
        assert!((vol - want).abs() < 0.15, "{vol} vs {want}");
    }
}
