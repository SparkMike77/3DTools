//! Closed surfaces, however they cross themselves and each other, as valid solids: what they
//! enclose (a non-zero winding number) found on a grid, and the boundary of that rebuilt.
//! Written for 3DTools.
//!
//! Each grid line along x, y and z is cut by each surface exactly (where it crosses each
//! triangle, and which way); the crossings counted up along each axis give the winding number at
//! every grid point, taken by majority of the three (so a pinhole a surface was left with only
//! upsets one). Several surfaces in an order (a body, then what it wears over it, then what it
//! carries) share one grid, each grid point going to the last that encloses it: so each one's
//! region meets the next face to face, none passing through another, or all of them make one.
//! A region is made well-composed (nothing meeting only across a diagonal) and its boundary taken
//! as a surface net: a vertex in each cell it passes through, at the middle of where it crosses
//! the cell's edges, which are the crossings of the surface it follows there (the outer one where
//! two meet); so the shape keeps the original's surfaces to well under the grid's spacing. Then
//! simplified. Failing that, marching tetrahedra (Kuhn's six to a cube), valid by construction.

use std::collections::HashMap;

type P3 = [f64; 3];

/// A region on a grid: which grid points are inside, and where the surface crosses each edge.
struct Grid<'a> {
    origin: P3,
    h: f64,
    n: [usize; 3],
    inside: Vec<bool>,
    /// where the surface crosses the edge from grid point g along axis a (its coordinate on a)
    cross: Box<dyn Fn([usize; 3], usize) -> Option<f64> + Sync + 'a>,
}

impl Grid<'_> {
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
    /// the crossing nearest the edge's middle, or the middle.
    fn crossing(&self, g: [usize; 3], a: usize) -> P3 {
        let (s, e) = (self.at(a, g[a]), self.at(a, g[a] + 1));
        let x = (self.cross)(g, a).unwrap_or((s + e) / 2.0).clamp(s + 0.02 * self.h, e - 0.02 * self.h);
        let mut p = self.point(g);
        p[a] = x;
        p
    }
}

/// One surface's crossings of the grid lines through its box: per axis a, per line (b, c index
/// within the box), (position along a, +1 / -1), in order.
struct Cuts {
    lo: [usize; 3],
    hi: [usize; 3],
    lines: [Vec<Vec<(f64, i8)>>; 3],
}

impl Cuts {
    fn line(&self, a: usize, g: [usize; 3]) -> Option<&[(f64, i8)]> {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        if g[b] < self.lo[b] || g[b] > self.hi[b] || g[c] < self.lo[c] || g[c] > self.hi[c] {
            return None;
        }
        let w = self.hi[b] - self.lo[b] + 1;
        Some(&self.lines[a][(g[b] - self.lo[b]) + (g[c] - self.lo[c]) * w])
    }
}

/// The grid shared by the surfaces: its corner, spacing and size.
#[derive(Clone, Copy)]
struct Frame {
    origin: P3,
    h: f64,
    n: [usize; 3],
}

impl Frame {
    fn at(&self, k: usize, i: usize) -> f64 {
        self.origin[k] + i as f64 * self.h
    }
}

fn bounds(v: &[P3]) -> (P3, P3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A surface's crossings of the frame's grid lines through its box (and a cell or two round it).
fn cuts(f: &Frame, v: &[P3], t: &[[u32; 3]]) -> Cuts {
    let (blo, bhi) = bounds(v);
    let lo: [usize; 3] = std::array::from_fn(|k| (((blo[k] - f.origin[k]) / f.h).floor() as isize - 1).max(0) as usize);
    let hi: [usize; 3] = std::array::from_fn(|k| ((((bhi[k] - f.origin[k]) / f.h).ceil() as isize + 1) as usize).min(f.n[k] - 1));
    let lines = std::array::from_fn(|a| {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let w = hi[b] - lo[b] + 1;
        let mut out: Vec<Vec<(f64, i8)>> = vec![Vec::new(); w * (hi[c] - lo[c] + 1)];
        for tr in t {
            let [p, q, r] = tr.map(|i| v[i as usize]);
            let (bl, bh) = (p[b].min(q[b]).min(r[b]), p[b].max(q[b]).max(r[b]));
            let (cl, ch) = (p[c].min(q[c]).min(r[c]), p[c].max(q[c]).max(r[c]));
            let i0 = (((bl - f.origin[b]) / f.h).ceil().max(0.0) as usize).max(lo[b]);
            let i1 = ((((bh - f.origin[b]) / f.h).floor()) as isize).min(hi[b] as isize);
            let j0 = (((cl - f.origin[c]) / f.h).ceil().max(0.0) as usize).max(lo[c]);
            let j1 = ((((ch - f.origin[c]) / f.h).floor()) as isize).min(hi[c] as isize);
            if i1 < i0 as isize || j1 < j0 as isize {
                continue;
            }
            // twice the signed area in the (b, c) plane: which way the triangle faces along a
            let area = (q[b] - p[b]) * (r[c] - p[c]) - (r[b] - p[b]) * (q[c] - p[c]);
            if area == 0.0 {
                continue;
            }
            let sign: i8 = if area > 0.0 { 1 } else { -1 };
            for i in i0..=i1 as usize {
                let yb = f.at(b, i);
                for j in j0..=j1 as usize {
                    let yc = f.at(c, j);
                    // barycentric weights of (yb, yc) in the projected triangle
                    let w0 = ((q[b] - yb) * (r[c] - yc) - (r[b] - yb) * (q[c] - yc)) / area;
                    let w1 = ((r[b] - yb) * (p[c] - yc) - (p[b] - yb) * (r[c] - yc)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    out[(i - lo[b]) + (j - lo[c]) * w].push((w0 * p[a] + w1 * q[a] + w2 * r[a], sign));
                }
            }
        }
        for l in &mut out {
            l.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        out
    });
    Cuts { lo, hi, lines }
}

/// Calls `inside(index)` for the grid points in the surface's box it encloses: the winding
/// number counted along each axis is not zero along at least two of the three.
fn enclosed(f: &Frame, c: &Cuts, mut inside: impl FnMut(usize)) {
    let n = f.n;
    let size: [usize; 3] = std::array::from_fn(|k| c.hi[k] - c.lo[k] + 1);
    let mut votes = vec![0u8; size[0] * size[1] * size[2]];
    let local = |g: [usize; 3]| (g[0] - c.lo[0]) + size[0] * ((g[1] - c.lo[1]) + size[1] * (g[2] - c.lo[2]));
    for a in 0..3 {
        let (b, cc) = ((a + 1) % 3, (a + 2) % 3);
        for jc in c.lo[cc]..=c.hi[cc] {
            for ib in c.lo[b]..=c.hi[b] {
                let mut g = [0usize; 3];
                g[b] = ib;
                g[cc] = jc;
                let list = c.line(a, g).unwrap_or(&[]);
                let mut w = 0i32;
                let mut next = 0;
                for ka in c.lo[a]..=c.hi[a] {
                    let x = f.at(a, ka);
                    while next < list.len() && list[next].0 < x {
                        w += list[next].1 as i32;
                        next += 1;
                    }
                    if w != 0 {
                        g[a] = ka;
                        votes[local(g)] += 1;
                    }
                }
            }
        }
    }
    for k in c.lo[2]..=c.hi[2] {
        for j in c.lo[1]..=c.hi[1] {
            for i in c.lo[0]..=c.hi[0] {
                // the whole grid's boundary is outside, so nothing can leak out of it
                let edge = i == 0 || j == 0 || k == 0 || i == n[0] - 1 || j == n[1] - 1 || k == n[2] - 1;
                if !edge && votes[local([i, j, k])] >= 2 {
                    inside(i + n[0] * (j + n[1] * k));
                }
            }
        }
    }
}

/// Surfaces (each closed; crossing itself and the others as it likes) made solids on one grid
/// of spacing `h`, in order: each its own region (where it is the last to enclose the grid point:
/// later ones are over earlier ones), or, with `merge`, all of them together as one. `smooth`:
/// how far (in grid steps) simplifying may move the surface. Each comes back valid, or empty if
/// nothing of it is left uncovered. Regions are rebuilt in parallel.
pub fn layered(parts: &[(&[P3], &[[u32; 3]])], h: f64, smooth: f64, merge: bool) -> Vec<(Vec<P3>, Vec<[u32; 3]>)> {
    layered_thick(parts, &vec![0.0; parts.len()], h, smooth, merge)
}

/// `layered`, with some parts made at least so thick: each grid point within `least[i]` of
/// part i's surface is in it too (in its turn), so a strap or ribbon thinner than the grid, or
/// than can be printed, comes out a solid band `2 * least[i]` thick instead of falling between
/// the grid points in pieces. 0: as it encloses, no more.
pub fn layered_thick(parts: &[(&[P3], &[[u32; 3]])], least: &[f64], h: f64, smooth: f64, merge: bool) -> Vec<(Vec<P3>, Vec<[u32; 3]>)> {
    let all: Vec<P3> = parts.iter().flat_map(|(v, _)| v.iter().copied()).collect();
    if all.is_empty() || !(h > 0.0) {
        return vec![(Vec::new(), Vec::new()); if merge { 1 } else { parts.len() }];
    }
    let (lo, hi) = bounds(&all);
    // room round everything for the thickest band, and three cells more
    let reach: Vec<usize> = (0..parts.len()).map(|i| (least.get(i).copied().unwrap_or(0.0).max(0.0) / h).ceil() as usize).collect();
    let margin = reach.iter().copied().max().unwrap_or(0) as f64 * h;
    // off any round numbers the models' coordinates sit on, so grid lines miss their edges
    let jitter = [0.318_309_886, 0.271_828_182, 0.141_421_356];
    let origin: P3 = std::array::from_fn(|k| lo[k] - 3.0 * h - margin + jitter[k] * h);
    let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] + margin - origin[k]) / h).ceil() as usize + 4);
    let frame = Frame { origin, h, n };
    // each surface's crossings, made in parallel
    let cuts: Vec<Cuts> = std::thread::scope(|s| {
        let jobs: Vec<_> = parts.iter().map(|(v, t)| s.spawn(move || cuts(&frame, v, t))).collect();
        jobs.into_iter().map(|j| j.join().expect("grid crossings")).collect()
    });
    // which surface each grid point is in, the last one enclosing it (0: none)
    let mut label = vec![0u16; n[0] * n[1] * n[2]];
    // for the parts made thick: how far grid points within a cell of the band are from the
    // surface, so the band's boundary is placed where it is, not at the middles of the cells
    let mut dist: Vec<HashMap<usize, f64>> = vec![HashMap::new(); parts.len()];
    for (p, c) in cuts.iter().enumerate() {
        if reach[p] > 0 {
            // what its closed pieces enclose (an open strap's crossings would count the inside of
            // whatever it passes through out), and everything near its surface
            let (v, t) = parts[p];
            let shut = closed_pieces(t);
            if !shut.is_empty() {
                enclosed(&frame, &self::cuts(&frame, v, &shut), |i| label[i] = p as u16 + 1);
            }
            let r = least[p];
            near(&frame, v, t, r + h, |i, d| {
                let e = dist[p].entry(i).or_insert(f64::MAX);
                if d < *e {
                    *e = d;
                }
            });
            for (&i, &d) in &dist[p] {
                if d <= r {
                    label[i] = p as u16 + 1;
                }
            }
        } else {
            enclosed(&frame, c, |i| label[i] = p as u16 + 1);
        }
    }
    let label = &label;
    let cuts = &cuts;
    let dist = &dist;
    let reach = &reach;
    // a region: the labels it is made of, and the box of grid points it can reach
    let regions: Vec<(Vec<u16>, [usize; 3], [usize; 3])> = if merge {
        vec![((1..=parts.len() as u16).collect(), [0; 3], std::array::from_fn(|k| n[k] - 1))]
    } else {
        cuts.iter().enumerate().map(|(p, c)| {
            let r = reach[p];
            (vec![p as u16 + 1], std::array::from_fn(|k| c.lo[k].saturating_sub(r)), std::array::from_fn(|k| (c.hi[k] + r).min(n[k] - 1)))
        }).collect()
    };
    std::thread::scope(|s| {
        let jobs: Vec<_> = regions.into_iter().map(|(labels, rlo, rhi)| s.spawn(move || {
            // the region's box, a cell bigger all round (its boundary is outside)
            let off: [usize; 3] = std::array::from_fn(|k| rlo[k].saturating_sub(1));
            let end: [usize; 3] = std::array::from_fn(|k| (rhi[k] + 1).min(n[k] - 1));
            let sn: [usize; 3] = std::array::from_fn(|k| end[k] - off[k] + 1);
            let gidx = |g: [usize; 3]| (g[0] + off[0]) + n[0] * ((g[1] + off[1]) + n[1] * (g[2] + off[2]));
            let mut inside = vec![false; sn[0] * sn[1] * sn[2]];
            let mut any = false;
            for k in 1..sn[2] - 1 {
                for j in 1..sn[1] - 1 {
                    for i in 1..sn[0] - 1 {
                        if labels.contains(&label[gidx([i, j, k])]) {
                            inside[i + sn[0] * (j + sn[1] * k)] = true;
                            any = true;
                        }
                    }
                }
            }
            if !any {
                return (Vec::new(), Vec::new());
            }
            let cross = move |g: [usize; 3], a: usize| -> Option<f64> {
                let mut g2 = g;
                g2[a] += 1;
                let (la, lb) = (label[gidx(g)], label[gidx(g2)]);
                // the boundary there is the surface of whichever is over the other
                let owner = la.max(lb);
                if owner == 0 {
                    return None;
                }
                let gg: [usize; 3] = std::array::from_fn(|k| g[k] + off[k]);
                let (s0, e0) = (frame.at(a, gg[a]), frame.at(a, gg[a] + 1));
                // a band's boundary: where the distance from its surface reaches its thickness
                let o = owner as usize - 1;
                if reach[o] > 0 {
                    let r = least[o];
                    let (d0, d1) = (dist[o].get(&gidx(g)).copied(), dist[o].get(&gidx(g2)).copied());
                    if let (Some(d0), Some(d1)) = (d0, d1) {
                        if (d0 <= r) != (d1 <= r) {
                            return Some(s0 + (e0 - s0) * ((r - d0) / (d1 - d0)).clamp(0.0, 1.0));
                        }
                    }
                }
                let list = cuts[o].line(a, gg)?;
                let mid = (s0 + e0) / 2.0;
                list.iter().filter(|x| x.0 >= s0 && x.0 <= e0).map(|x| x.0).min_by(|p, q| (p - mid).abs().total_cmp(&(q - mid).abs()))
            };
            let g = Grid { origin: std::array::from_fn(|k| frame.at(k, off[k])), h, n: sn, inside, cross: Box::new(cross) };
            finish(g, h, smooth)
        })).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
    })
}

/// The triangles of the pieces (connected by shared vertices) with no open edge.
fn closed_pieces(t: &[[u32; 3]]) -> Vec<[u32; 3]> {
    let nv = t.iter().flat_map(|tr| tr.iter()).max().map_or(0, |&m| m as usize + 1);
    let mut up: Vec<usize> = (0..nv).collect();
    fn root(up: &mut [usize], mut x: usize) -> usize {
        while up[x] != x {
            up[x] = up[up[x]];
            x = up[x];
        }
        x
    }
    for tr in t {
        for k in 1..3 {
            let (a, b) = (root(&mut up, tr[0] as usize), root(&mut up, tr[k] as usize));
            up[a] = b;
        }
    }
    // an edge is open when it is not met once each way
    let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
    for tr in t {
        for k in 0..3 {
            let (a, b) = (tr[k], tr[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
    }
    let mut open = vec![false; nv];
    for (&(a, _), &n) in &edges {
        if n != 0 {
            let r = root(&mut up, a as usize);
            open[r] = true;
        }
    }
    t.iter().filter(|tr| !open[root(&mut up, tr[0] as usize)]).copied().collect()
}

/// Calls `inside(index, distance)` for the grid points (not on the grid's boundary) within `r`
/// of the surface, triangle by triangle (the points of its box grown by `r`; a point near
/// several triangles is called for each).
fn near(f: &Frame, v: &[P3], t: &[[u32; 3]], r: f64, mut inside: impl FnMut(usize, f64)) {
    let n = f.n;
    for tr in t {
        let [a, b, c] = tr.map(|i| v[i as usize]);
        let lo: [usize; 3] = std::array::from_fn(|k| (((a[k].min(b[k]).min(c[k]) - r - f.origin[k]) / f.h).ceil().max(1.0)) as usize);
        let hi: [usize; 3] = std::array::from_fn(|k| ((((a[k].max(b[k]).max(c[k]) + r - f.origin[k]) / f.h).floor()) as isize).min(n[k] as isize - 2).max(0) as usize);
        for k in lo[2]..=hi[2] {
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    let p = [f.at(0, i), f.at(1, j), f.at(2, k)];
                    let q = closest_on_triangle(p, a, b, c);
                    let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
                    let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                    if d2 <= r * r {
                        inside(i + n[0] * (j + n[1] * k), d2.sqrt());
                    }
                }
            }
        }
    }
}

/// The point of triangle a b c nearest p (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(p: P3, a: P3, b: P3, c: P3) -> P3 {
    let sub = |x: P3, y: P3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: P3, y: P3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let along = |o: P3, d: P3, s: f64| [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s];
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return along(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return along(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return along(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        return a;
    }
    let (v, w) = (vb / denom, vc / denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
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

/// The solid one closed surface encloses (crossing itself as it likes), at grid spacing `h`:
/// [`layered`] with the one surface.
pub fn solid(v: &[P3], t: &[[u32; 3]], h: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    layered(&[(v, t)], h, 0.25, false).pop().unwrap_or_default()
}

/// A region's boundary made a light, valid solid: well-composed, a surface net, shells too small
/// to matter (crumbs, slivers cut off where something covers most of a part) dropped, simplified
/// up to `smooth` grid steps, and any crossing the simplification made settled by one exact
/// merge; else simplified less, else the net as it was, else marching tetrahedra.
fn finish(mut g: Grid, h: f64, smooth: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    well_composed(&mut g);
    let (mut nv, nt) = nets(&g);
    let nt = drop_crumbs(&nv, &nt, 8.0 * h * h * h, 0.004);
    if nt.is_empty() {
        return (Vec::new(), Vec::new());
    }
    // the grid's steps smoothed off (a surface net of a slanted thin shell climbs in terraces);
    // without shrinking it, and each vertex kept within its cell so nothing can fold far
    let net = nv.clone();
    taubin(&mut nv, &nt, 2, h * 0.5, &net);
    let (sv, st, _) = simplify::simplify(&nv, &nt, nt.len() / 8, Some(h * smooth), &mut |_| {});
    let d = check::diagnose(&sv, &st, None);
    if d.valid() {
        return (sv, st);
    }
    if d.degenerate + d.duplicate + d.open_edges + d.nonmanifold_edges + d.nonmanifold_vertices + d.flipped_edges == 0 {
        // one exact merge, without the repair's ladder of coarser retries (each as slow again)
        let once = repair::Settings { coarse_weld: false, flatten: false, ..repair::Settings::default() };
        let r = repair::repair_with(&sv, &st, &once, true, &mut |_| {}, &|_, _| true);
        if check::diagnose(&r.vertices, &r.triangles, None).valid() {
            return (r.vertices, r.triangles);
        }
    }
    let (sv2, st2, _) = simplify::simplify(&nv, &nt, nt.len() / 3, Some(h * smooth * 0.3), &mut |_| {});
    if check::diagnose(&sv2, &st2, None).valid() {
        return (sv2, st2);
    }
    let (cv, ct) = compact(&nv, &nt);
    if check::diagnose(&cv, &ct, None).valid() {
        return (cv, ct);
    }
    let (tv, tt) = tetrahedra(&g);
    let tt = drop_crumbs(&tv, &tt, 8.0 * h * h * h, 0.004);
    compact(&tv, &tt)
}

/// Taubin's lambda-mu smoothing (shrinks nothing), each vertex kept within `reach` of where it
/// was (`from`).
fn taubin(v: &mut [P3], t: &[[u32; 3]], rounds: usize, reach: f64, from: &[P3]) {
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); v.len()];
    for tr in t {
        for k in 0..3 {
            let (a, b) = (tr[k], tr[(k + 1) % 3]);
            if !near[a as usize].contains(&b) {
                near[a as usize].push(b);
            }
        }
    }
    for _ in 0..rounds {
        for f in [0.5, -0.53] {
            let next: Vec<P3> = (0..v.len()).map(|i| {
                if near[i].is_empty() {
                    return v[i];
                }
                let m = near[i].len() as f64;
                let mid: P3 = std::array::from_fn(|k| near[i].iter().map(|&j| v[j as usize][k]).sum::<f64>() / m);
                let p: P3 = std::array::from_fn(|k| v[i][k] + (mid[k] - v[i][k]) * f);
                std::array::from_fn(|k| p[k].clamp(from[i][k] - reach, from[i][k] + reach))
            }).collect();
            v.copy_from_slice(&next);
        }
    }
}

/// The triangles of the shells (sets of triangles joined at corners) enclosing at least `least`.
fn drop_crumbs(v: &[P3], t: &[[u32; 3]], least: f64, share: f64) -> Vec<[u32; 3]> {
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
    // and at least `share` of the largest shell
    let least = least.max(share * volume.values().fold(0.0f64, |m, v| m.max(v.abs())));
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
        let (rv, rt) = solid(&v, &t, 0.1);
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

    fn volume(v: &[P3], t: &[[u32; 3]]) -> f64 {
        t.iter().map(|tr| {
            let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        }).sum()
    }

    /// Two overlapping cubes, the second over the first: two valid regions that do not overlap
    /// (their volumes add up to the union's), or merged, the union.
    #[test]
    fn layered_regions_meet_without_overlapping() {
        let (v1, t1) = cube([0.0; 3], 1.0);
        let (v2, t2) = cube([0.9, 0.7, 0.4], 1.0);
        let parts = [(v1.as_slice(), t1.as_slice()), (v2.as_slice(), t2.as_slice())];
        let r = layered(&parts, 0.1, 0.25, false);
        assert_eq!(r.len(), 2);
        let mut total = 0.0;
        for (v, t) in &r {
            let d = check::diagnose(v, t, None);
            assert!(d.valid(), "{d:?}");
            total += volume(v, t);
        }
        let want = 16.0 - 1.1 * 1.3 * 1.6;
        assert!((total - want).abs() < 0.3, "{total} vs {want}");
        // the second keeps its whole cube; the first loses what the second covers
        assert!((volume(&r[1].0, &r[1].1) - 8.0).abs() < 0.2);
        let one = layered(&parts, 0.1, 0.25, true);
        assert_eq!(one.len(), 1);
        assert!((volume(&one[0].0, &one[0].1) - want).abs() < 0.15);
    }
}
