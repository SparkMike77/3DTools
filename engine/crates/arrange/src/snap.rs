//! Rounding the exact result to floats without its faces crossing.
//!
//! The arrangement decides everything exactly, but its output is floats: every constructed point
//! is rounded to the nearest one. Where a few constructed points lie almost exactly in a line
//! (micrometres apart, ~1e-15 mm off the line), the faces between them are needles with no area
//! to speak of, and rounding can turn one over so it crosses its neighbours. Only faces with a
//! constructed point can move; input points are kept exactly.
//!
//! Each round finds the faces that cross (exactly, on the rounded floats, near faces thin enough
//! to have been folded). Each needle is taken out together with the faces around it, and the
//! hole left (which has area) is filled again with new, well-shaped triangles: the points on the
//! hole's edge stay where they are, so the surface keeps its shape. Where a hole cannot be filled
//! cleanly, the needle's shortest edge is collapsed instead (its tip slides along its own line, at
//! most `max_move`). Rounds repeat until nothing crosses or nothing more can be done.

use fixedhash::HashMap;

use exact::P3;

/// What settling did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    /// Crossing pairs after rounding, and after settling.
    pub crossings_before: usize,
    pub crossings_after: usize,
    /// Needles taken out with the faces around them and the holes filled again, and points
    /// left inside those holes (dropped: they lay on the new surface, within `moved`).
    pub refilled: usize,
    pub dropped: usize,
    /// Edges collapsed where a hole could not be filled, and the furthest any point moved.
    pub collapsed: usize,
    pub moved: f64,
    pub rounds: usize,
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: P3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Twice the area over the longest edge squared: 0 for a face with no area, about 1 for a
/// well-shaped one.
fn thinness(c: [P3; 3]) -> f64 {
    let (e1, e2) = (sub(c[1], c[0]), sub(c[2], c[0]));
    let x = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let longest = (0..3).map(|k| len(sub(c[(k + 1) % 3], c[k]))).fold(0.0, f64::max);
    if longest == 0.0 { 0.0 } else { len(x) / (longest * longest) }
}

/// A face this thin (see [`thinness`]) with a constructed point may have been folded by rounding:
/// a well-shaped face cannot be, rounding moves points by a few parts in 1e16.
const THIN: f64 = 1e-8;

/// The pairs of faces that cross, among those near a face rounding may have folded: a crossing
/// that rounding made always has such a face in it (the rest of the result is exact, and was
/// checked to be a solid before rounding).
fn crossings(v: &[P3], t: &[[u32; 3]], input: &[bool]) -> Vec<(usize, usize)> {
    let corners = |f: usize| t[f].map(|x| v[x as usize]);
    // (faces flatter than rounding can tell from a line bound nothing, and the health check
    // leaves them out: so are they here)
    let thin: Vec<usize> = (0..t.len()).filter(|&f| t[f].iter().any(|&x| !input[x as usize]) && thinness(corners(f)) < THIN && !check::tritri::flat(corners(f))).collect();
    if thin.is_empty() {
        return Vec::new();
    }
    let boxed = |f: usize| {
        let c = corners(f);
        (std::array::from_fn::<f64, 3, _>(|k| c[0][k].min(c[1][k]).min(c[2][k])), std::array::from_fn::<f64, 3, _>(|k| c[0][k].max(c[1][k]).max(c[2][k])))
    };
    // each thin face tested against the faces whose boxes meet its own: thin boxes sorted along x,
    // each face looking only at those starting within the widest thin box of its own start
    let mut thin_boxes: Vec<(P3, P3, usize)> = thin.iter().map(|&f| { let (a, b) = boxed(f); (a, b, f) }).collect();
    thin_boxes.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let widest = thin_boxes.iter().map(|(a, b, _)| b[0] - a[0]).fold(0.0, f64::max);
    let is_thin: fixedhash::HashSet<usize> = thin.iter().copied().collect();
    let mut out = Vec::new();
    for f in 0..t.len() {
        let (lo, hi) = boxed(f);
        let from = thin_boxes.partition_point(|(a, _, _)| a[0] < lo[0] - widest);
        for &(a, b, g) in thin_boxes[from..].iter().take_while(|(a, _, _)| a[0] <= hi[0]) {
            // (a pair of two thin faces once, from the lower one)
            if g == f || (is_thin.contains(&f) && f > g) || !(0..3).all(|k| lo[k] <= b[k] && a[k] <= hi[k]) || check::tritri::flat(corners(f)) {
                continue;
            }
            if check::tritri::contact(v, t[f], t[g]) == Some(check::tritri::Contact::Cross) {
                out.push((f.min(g), f.max(g)));
            }
        }
    }
    out
}

/// The most faces taken out around one needle, and the most corners a hole may have.
const PATCH_FACES: usize = 48;
const HOLE_CORNERS: usize = 40;

/// Distance from `p` to the triangle `c` (closest point by its plane and its edges).
fn to_triangle(p: P3, c: [P3; 3]) -> f64 {
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let to_segment = |a: P3, b: P3| {
        let ab = sub(b, a);
        let l = dot(ab, ab);
        let t = if l > 0.0 { (dot(sub(p, a), ab) / l).clamp(0.0, 1.0) } else { 0.0 };
        len(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
    };
    let (e1, e2) = (sub(c[1], c[0]), sub(c[2], c[0]));
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let nn = dot(n, n);
    if nn > 0.0 {
        // inside the triangle seen along its normal: the distance to its plane
        let d = sub(p, c[0]);
        let inside = (0..3).all(|k| {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            let e = sub(b, a);
            let x = [e[1] * n[2] - e[2] * n[1], e[2] * n[0] - e[0] * n[2], e[0] * n[1] - e[1] * n[0]];
            dot(x, sub(p, a)) <= 0.0
        });
        if inside {
            return dot(d, n).abs() / nn.sqrt();
        }
    }
    to_segment(c[0], c[1]).min(to_segment(c[1], c[2])).min(to_segment(c[2], c[0]))
}

/// The faces taken out around needle `seed`: the thin faces joined to it by edges, and every
/// face sharing an edge with one of those; None if more than PATCH_FACES or any is `used`.
fn patch(t: &[[u32; 3]], v: &[P3], owner: &HashMap<(u32, u32), usize>, seed: usize, used: &[bool]) -> Option<Vec<usize>> {
    let corners = |f: usize| t[f].map(|x| v[x as usize]);
    let mut thin = vec![seed];
    let mut inside = fixedhash::HashSet::default();
    inside.insert(seed);
    let mut k = 0;
    while k < thin.len() {
        let f = thin[k];
        k += 1;
        for e in 0..3 {
            let Some(&g) = owner.get(&(t[f][(e + 1) % 3], t[f][e])) else { return None };
            if inside.insert(g) {
                if thinness(corners(g)) < THIN {
                    thin.push(g);
                }
                if inside.len() > PATCH_FACES {
                    return None;
                }
            }
        }
    }
    let faces: Vec<usize> = inside.into_iter().collect();
    if faces.iter().any(|&f| used[f]) { None } else { Some(faces) }
}

/// The edge of the hole `faces` leave, as one loop of points in the faces' own direction; None if
/// it is not one simple loop.
fn hole(t: &[[u32; 3]], faces: &[usize]) -> Option<Vec<u32>> {
    let mut edges: HashMap<(u32, u32), ()> = HashMap::default();
    for &f in faces {
        for k in 0..3 {
            edges.insert((t[f][k], t[f][(k + 1) % 3]), ());
        }
    }
    let mut next: HashMap<u32, u32> = HashMap::default();
    for &(a, b) in edges.keys() {
        if !edges.contains_key(&(b, a)) && next.insert(a, b).is_some() {
            return None;   // the edge passes through a point twice
        }
    }
    let &start = next.keys().min()?;
    let mut ring = vec![start];
    let mut at = next[&start];
    while at != start {
        if ring.len() > next.len() {
            return None;
        }
        ring.push(at);
        at = *next.get(&at)?;
    }
    (ring.len() == next.len() && ring.len() >= 3 && ring.len() <= HOLE_CORNERS).then_some(ring)
}

/// The hole `ring` filled with triangles (in the ring's direction), the thinnest as thick as it
/// can be; none may add an edge that `taken` (an edge outside the hole) already has. None when
/// every way of filling it has a needle.
fn fill(v: &[P3], ring: &[u32], taken: &dyn Fn(u32, u32) -> bool) -> Option<Vec<[u32; 3]>> {
    let n = ring.len();
    let p = |i: usize| v[ring[i] as usize];
    // best[i][j]: the thinnest triangle of the best filling of ring i..=j (j > i + 1)
    let mut best = vec![vec![f64::NEG_INFINITY; n]; n];
    let mut pick = vec![vec![usize::MAX; n]; n];
    let edge_ok = |i: usize, j: usize| j == i + 1 || (i == 0 && j == n - 1) || !taken(ring[i], ring[j]);
    for i in 0..n.saturating_sub(1) {
        best[i][i + 1] = f64::INFINITY;   // an edge of the ring: nothing to fill
    }
    for span in 2..n {
        for i in 0..n - span {
            let j = i + span;
            if !edge_ok(i, j) {
                continue;
            }
            for k in i + 1..j {
                let worst = best[i][k].min(best[k][j]).min(thinness([p(i), p(k), p(j)]));
                if worst > best[i][j] {
                    best[i][j] = worst;
                    pick[i][j] = k;
                }
            }
        }
    }
    if !(best[0][n - 1] >= THIN * 100.0) {
        return None;
    }
    let mut out = Vec::new();
    let mut stack = vec![(0, n - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let k = pick[i][j];
        out.push([ring[i], ring[k], ring[j]]);
        stack.push((i, k));
        stack.push((k, j));
    }
    Some(out)
}

/// Settle `t` (faces over `v`) so no two faces cross: needles taken out with the faces around
/// them and the holes filled again, or failing that collapsed along an edge no longer than
/// `max_move`. Points marked `input` are the input's own (exact) and are never moved or dropped;
/// the rest were constructed and rounded. The faces are rewritten in place; `v` is left as it is
/// (points no face uses any more are the caller's to drop).
pub fn settle(v: &[P3], t: &mut Vec<[u32; 3]>, input: &[bool], max_move: f64, max_rounds: usize) -> Settled {
    let mut out = Settled::default();
    // each point's stand-in after collapses (itself until merged)
    let mut to: Vec<u32> = (0..v.len() as u32).collect();
    fn find(to: &mut [u32], mut i: u32) -> u32 {
        while to[i as usize] != i {
            to[i as usize] = to[to[i as usize] as usize];
            i = to[i as usize];
        }
        i
    }
    for round in 0..max_rounds {
        let crossing = crossings(v, t, input);
        if round == 0 {
            out.crossings_before = crossing.len();
        } else if crossing.len() >= out.crossings_after && out.crossings_after > 0 && round >= 2 {
            break;   // no better than the round before last: what is left is not rounding's doing
        }
        out.crossings_after = crossing.len();
        if crossing.is_empty() {
            break;
        }
        out.rounds = round + 1;
        let mut owner: HashMap<(u32, u32), usize> = HashMap::default();
        for (f, tr) in t.iter().enumerate() {
            for k in 0..3 {
                owner.insert((tr[k], tr[(k + 1) % 3]), f);
            }
        }
        let mut used = vec![false; t.len()];      // in a patch, or a needle collapsed this round
        let mut removed = vec![false; t.len()];   // taken out (a patch)
        let mut added: Vec<[u32; 3]> = Vec::new();
        let mut merged = 0;
        let mut seeds = Vec::new();
        for (i, j) in crossing {
            let c = |k: usize| t[k].map(|x| v[x as usize]);
            let face = if thinness(c(i)) <= thinness(c(j)) { i } else { j };
            if !seeds.contains(&face) {
                seeds.push(face);
            }
        }
        for face in seeds {
            if used[face] {
                continue;
            }
            // the needle and the faces around it out, the hole filled again
            let refilled = patch(t, v, &owner, face, &used).and_then(|faces| {
                let ring = hole(t, &faces)?;
                let on_ring: fixedhash::HashSet<u32> = ring.iter().copied().collect();
                let inner: Vec<u32> = {
                    let mut x: Vec<u32> = faces.iter().flat_map(|&f| t[f]).filter(|p| !on_ring.contains(p)).collect();
                    x.sort_unstable();
                    x.dedup();
                    x
                };
                if inner.iter().any(|&p| input[p as usize]) {
                    return None;   // the input's own points are never dropped
                }
                let inside: fixedhash::HashSet<(u32, u32)> = faces.iter().flat_map(|&f| (0..3).map(move |k| (f, k))).map(|(f, k)| (t[f][k], t[f][(k + 1) % 3])).collect();
                let taken = |a: u32, b: u32| (owner.contains_key(&(a, b)) && !inside.contains(&(a, b))) || (owner.contains_key(&(b, a)) && !inside.contains(&(b, a)));
                let new = fill(v, &ring, &taken)?;
                // the points dropped lie on the new surface (they were on a needle's line)
                let off = inner.iter().map(|&p| new.iter().map(|tr| to_triangle(v[p as usize], tr.map(|x| v[x as usize]))).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max);
                (off <= max_move).then_some((faces, new, inner.len(), off))
            });
            if let Some((faces, new, dropped, off)) = refilled {
                for f in faces {
                    used[f] = true;
                    removed[f] = true;
                }
                added.extend(new);
                out.refilled += 1;
                out.dropped += dropped;
                out.moved = out.moved.max(off);
                continue;
            }
            // otherwise the needle's shortest edge collapsed, keeping an input point where there
            // is one (input points stay exactly where they are)
            used[face] = true;
            let tr = t[face];
            let k = (0..3).min_by(|&a, &b| {
                let la = len(sub(v[tr[(a + 1) % 3] as usize], v[tr[a] as usize]));
                let lb = len(sub(v[tr[(b + 1) % 3] as usize], v[tr[b] as usize]));
                la.total_cmp(&lb)
            }).unwrap();
            let (a, b) = (find(&mut to, tr[k]), find(&mut to, tr[(k + 1) % 3]));
            if a == b {
                continue;
            }
            let d = len(sub(v[a as usize], v[b as usize]));
            if d > max_move || (input[a as usize] && input[b as usize]) {
                continue;   // a real edge, or two input points: not a rounding artefact
            }
            let (keep, go) = if input[b as usize] { (b, a) } else { (a, b) };
            to[go as usize] = keep;
            out.moved = out.moved.max(d);
            merged += 1;
        }
        let refills = added.len();
        if merged == 0 && refills == 0 {
            break;
        }
        out.collapsed += merged;
        // faces rewritten: those taken out replaced by the fillings; collapsed ones dropped, a
        // face and its reverse cancelled
        let mut k = 0;
        t.retain(|_| {
            k += 1;
            !removed[k - 1]
        });
        t.extend(added);
        let mut seen: HashMap<[u32; 3], usize> = HashMap::default();
        let mut keep = vec![true; t.len()];
        for (fi, tr) in t.iter_mut().enumerate() {
            *tr = tr.map(|x| find(&mut to, x));
            if tr[0] == tr[1] || tr[1] == tr[2] || tr[0] == tr[2] {
                keep[fi] = false;
                continue;
            }
            // the same three points: rotated so the smallest is first, the other way round reversed
            let r = (0..3).min_by_key(|&k| tr[k]).unwrap();
            let fwd = [tr[r], tr[(r + 1) % 3], tr[(r + 2) % 3]];
            let back = [fwd[0], fwd[2], fwd[1]];
            if let Some(other) = seen.remove(&back) {
                keep[fi] = false;
                keep[other] = false;
            } else {
                seen.insert(fwd, fi);
            }
        }
        let mut k = 0;
        t.retain(|_| {
            k += 1;
            keep[k - 1]
        });
    }
    out
}
