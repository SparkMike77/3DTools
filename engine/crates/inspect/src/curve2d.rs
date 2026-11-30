//! Reading a chain of 2D points (a section through a mesh, a traced outline) as lines, arcs and
//! circles within a tolerance: corners split it, each span between corners is a line, an arc, or
//! split further where it strays most, then neighbouring pieces that are one line or one arc are
//! merged back. The result also comes back as a clean polyline (straight lines, evenly stepped arcs).

use crate::fit::circle2d;

pub type P2 = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Line { a: P2, b: P2 },
    /// From angle `start` turning by `sweep` (radians, positive anticlockwise) about `center`.
    Arc { center: P2, radius: f64, start: f64, sweep: f64 },
    Circle { center: P2, radius: f64 },
}

impl Element {
    pub fn length(&self) -> f64 {
        match *self {
            Element::Line { a, b } => d2(a, b),
            Element::Arc { radius, sweep, .. } => radius * sweep.abs(),
            Element::Circle { radius, .. } => std::f64::consts::TAU * radius,
        }
    }
    /// Points along it, the last one excluded (the next element starts there), arcs in steps of
    /// at most `step` radians.
    fn sample(&self, step: f64, out: &mut Vec<P2>) {
        match *self {
            Element::Line { a, .. } => out.push(a),
            Element::Arc { center, radius, start, sweep } => {
                let n = ((sweep.abs() / step).ceil() as usize).max(2);
                for i in 0..n {
                    out.push(on(center, radius, start + sweep * i as f64 / n as f64));
                }
            }
            Element::Circle { center, radius } => {
                let n = ((std::f64::consts::TAU / step).ceil() as usize).max(12);
                for i in 0..n {
                    out.push(on(center, radius, std::f64::consts::TAU * i as f64 / n as f64));
                }
            }
        }
    }
}

fn on(c: P2, r: f64, a: f64) -> P2 {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}
fn d2(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// A circle through the points, if every point is within `tol` of it: (center, radius).
fn circle_fit(p: &[P2], tol: f64) -> Option<(P2, f64)> {
    let (c, r, _) = circle2d(p)?;
    let worst = p.iter().map(|q| (d2(*q, c) - r).abs()).fold(0.0, f64::max);
    (worst <= tol).then_some((c, r))
}

/// Signed area (positive anticlockwise).
pub fn area(p: &[P2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| {
        let (a, b) = (p[i], p[(i + 1) % n]);
        a[0] * b[1] - a[1] * b[0]
    }).sum::<f64>() / 2.0
}

pub fn contains(ring: &[P2], q: P2) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1]) {
            let x = a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if q[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Which outer ring (anticlockwise) each ring sits in: for an outer ring None, for a hole its
/// outer ring. Rings are oriented first: the outermost anticlockwise, alternating inward.
pub fn nest(rings: &mut [Vec<P2>]) -> Vec<Option<usize>> {
    let n = rings.len();
    let areas: Vec<f64> = rings.iter().map(|r| area(r).abs()).collect();
    // depth = how many rings contain it
    let mut parent = vec![None; n];
    let mut depth = vec![0usize; n];
    for i in 0..n {
        let Some(&q) = rings[i].first() else { continue };
        let mut best: Option<usize> = None;
        for j in 0..n {
            if i != j && areas[j] > areas[i] && contains(&rings[j], q) {
                depth[i] += 1;
                if best.is_none_or(|b| areas[j] < areas[b]) {
                    best = Some(j);
                }
            }
        }
        parent[i] = best;
    }
    for i in 0..n {
        let want_ccw = depth[i] % 2 == 0;
        if (area(&rings[i]) > 0.0) != want_ccw {
            rings[i].reverse();
        }
    }
    (0..n).map(|i| if depth[i] % 2 == 0 { None } else { parent[i] }).collect()
}

/// How sharply a closed chain turns at each point, judged between neighbours about `window`
/// away along it (radians).
fn turning(p: &[P2], window: f64) -> Vec<f64> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (mut j, mut back) = (i, 0.0);
            while back < window {
                let pj = (j + n - 1) % n;
                back += d2(p[pj], p[j]);
                j = pj;
                if j == i {
                    break;
                }
            }
            let (mut k, mut fwd) = (i, 0.0);
            while fwd < window {
                let nk = (k + 1) % n;
                fwd += d2(p[k], p[nk]);
                k = nk;
                if k == i {
                    break;
                }
            }
            let a = [p[i][0] - p[j][0], p[i][1] - p[j][1]];
            let b = [p[k][0] - p[i][0], p[k][1] - p[i][1]];
            (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs()
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Piece {
    /// Least-squares line: a point on it and its unit direction.
    Line(P2, P2),
    Arc(P2, f64),
}

fn fit_line(p: &[P2]) -> (P2, P2, f64) {
    let n = p.len() as f64;
    let c = [p.iter().map(|q| q[0]).sum::<f64>() / n, p.iter().map(|q| q[1]).sum::<f64>() / n];
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for q in p {
        let (x, y) = (q[0] - c[0], q[1] - c[1]);
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    let th = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let d = [th.cos(), th.sin()];
    let worst = p.iter().map(|q| ((q[0] - c[0]) * d[1] - (q[1] - c[1]) * d[0]).abs()).fold(0.0, f64::max);
    (c, d, worst)
}

/// What p is, if it is one line or one arc within tol (arcs need five points).
fn piece(p: &[P2], tol: f64) -> Option<Piece> {
    let n = p.len();
    if n <= 2 {
        let d = [p[n - 1][0] - p[0][0], p[n - 1][1] - p[0][1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-300);
        return Some(Piece::Line(p[0], [d[0] / l, d[1] / l]));
    }
    let (c, d, worst) = fit_line(p);
    if worst <= tol {
        return Some(Piece::Line(c, d));
    }
    if n >= 5
        && let Some((c, r)) = circle_fit(p, tol)
        && r < 1e3 * d2(p[0], p[n - 1]).max(tol)
        && sagitta(p, c, r) >= tol
    {
        return Some(Piece::Arc(c, r));
    }
    None
}

/// How far an arc through p bulges from its chord (the full radius past a half turn).
fn sagitta(p: &[P2], c: P2, r: f64) -> f64 {
    let (a, b) = (p[0], p[p.len() - 1]);
    let half = d2(a, b) / 2.0;
    let flat = r - (r * r - half * half).max(0.0).sqrt();
    // more than a half turn (the middle is on the far side of the chord from the centre)?
    let m = p[p.len() / 2];
    let side = |q: P2| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    if side(m) * side(c) > 0.0 { 2.0 * r - flat } else { flat }
}

/// Cover p with pieces greedily, each as long as it can be while still one line or one arc:
/// (first index, last index, piece), neighbours sharing their end points.
fn fit_span(p: &[P2], tol: f64) -> Vec<(usize, usize, Piece)> {
    let n = p.len();
    let mut out = Vec::new();
    let fits = |s: usize, e: usize| piece(&p[s..=e], tol).is_some();
    let mut s = 0;
    while s + 1 < n {
        // gallop out to where it stops fitting, then search back for the last end that fits; an
        // arc needs five points, so a piece is always tried that long before giving up
        let mut good = s + 1;
        let floor = (s + 4).min(n - 1);
        if s + 2 < n && !fits(s, s + 2) && fits(s, floor) {
            good = floor;
        }
        let mut step = 1;
        let mut bad = None;
        loop {
            let e = (good + step).min(n - 1);
            if e == good {
                break;
            }
            if fits(s, e) {
                good = e;
                step *= 2;
            } else {
                bad = Some(e);
                break;
            }
        }
        if let Some(mut hi) = bad {
            let mut lo = good;
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if fits(s, mid) {
                    lo = mid
                } else {
                    hi = mid
                }
            }
            good = lo;
        }
        out.push((s, good, piece(&p[s..=good], tol).unwrap_or(Piece::Line(p[s], [1.0, 0.0]))));
        s = good;
    }
    out
}

fn onto(pc: Piece, q: P2) -> P2 {
    match pc {
        Piece::Line(p, d) => {
            let t = (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1];
            [p[0] + t * d[0], p[1] + t * d[1]]
        }
        Piece::Arc(c, r) => {
            let l = d2(q, c).max(1e-300);
            [c[0] + (q[0] - c[0]) * r / l, c[1] + (q[1] - c[1]) * r / l]
        }
    }
}

/// Where two neighbouring pieces join, near their shared point `near`.
fn meet(a: Piece, b: Piece, near: P2, reach: f64) -> P2 {
    match (a, b) {
        (Piece::Line(p, d), Piece::Line(q, e)) => {
            let den = d[0] * e[1] - d[1] * e[0];
            if den.abs() > 1e-3 {
                let t = ((q[0] - p[0]) * e[1] - (q[1] - p[1]) * e[0]) / den;
                let x = [p[0] + t * d[0], p[1] + t * d[1]];
                if d2(x, near) <= reach {
                    return x;
                }
            }
            onto(a, onto(b, near))
        }
        (Piece::Line(..), _) => onto(a, near),
        (_, Piece::Line(..)) => onto(b, near),
        _ => near,
    }
}

pub struct Fitted {
    pub elements: Vec<Element>,
    /// The chain redrawn from the elements (closed chains: without repeating the first point).
    pub polyline: Vec<P2>,
}

/// Read a chain as lines, arcs and circles within `tol`.
pub fn fit_chain(raw: &[P2], closed: bool, tol: f64) -> Fitted {
    let tiny = 1e-9 * tol.max(1e-12);
    let mut p: Vec<P2> = Vec::with_capacity(raw.len());
    for q in raw {
        if p.last().is_none_or(|l| d2(*l, *q) > tiny) {
            p.push(*q);
        }
    }
    if closed && p.len() > 1 && d2(p[0], *p.last().unwrap()) <= tiny {
        p.pop();
    }
    let n = p.len();
    if n < 3 {
        let elements = if n == 2 { vec![Element::Line { a: p[0], b: p[1] }] } else { vec![] };
        return Fitted { elements, polyline: p };
    }
    let step = 5f64.to_radians();
    if closed && n >= 8 && let Some((c, r)) = circle_fit(&p, tol) {
        let e = Element::Circle { center: c, radius: r };
        let mut poly = Vec::new();
        e.sample(step, &mut poly);
        return Fitted { elements: vec![e], polyline: poly };
    }
    // corners (sharp turns, the sharpest point of each) split a closed chain into spans read
    // separately; a smooth one starts where a piece would naturally end
    let perimeter: f64 = (0..n).map(|i| d2(p[i], p[(i + 1) % n])).sum();
    let margin = (3.0 * tol).max(perimeter / 400.0).min(perimeter / 8.0);
    let mut corner_count = 0;
    let (pts, breaks): (Vec<P2>, Vec<usize>) = if closed {
        let window = margin;
        let turn = turning(&p, window);
        let sharp = 35f64.to_radians();
        let mut corners: Vec<usize> = Vec::new();
        for i in 0..n {
            if turn[i] < sharp {
                continue;
            }
            // the sharpest within `window` either way (ties: the first)
            let (mut best, mut j, mut s) = (true, i, 0.0);
            while s < window && best {
                let nj = (j + 1) % n;
                s += d2(p[j], p[nj]);
                j = nj;
                if j == i { break; }
                if turn[j] > turn[i] * 1.001 { best = false; }
            }
            let (mut j, mut s) = (i, 0.0);
            while s < window && best {
                let pj = (j + n - 1) % n;
                s += d2(p[j], p[pj]);
                j = pj;
                if j == i { break; }
                if turn[j] >= turn[i] * 0.999 { best = false; }
            }
            if best {
                // the middle of a run of (nearly) equally sharp points
                let mut k = 0;
                while k + 1 < n && turn[(i + k + 1) % n] >= turn[i] * 0.999 {
                    k += 1;
                }
                corners.push((i + k / 2) % n);
            }
        }
        corner_count = corners.len();
        let start = match corners.first() {
            Some(&c) => c,
            None => {
                let mut q = p.clone();
                q.push(p[0]);
                fit_span(&q, tol)[0].1 % n
            }
        };
        let mut q: Vec<P2> = p[start..].iter().chain(&p[..start]).copied().collect();
        q.push(p[start]);
        let mut br: Vec<usize> = corners.iter().map(|c| (c + n - start) % n).collect();
        br.push(n);
        br.sort_unstable();
        br.dedup();
        if br[0] != 0 {
            br.insert(0, 0);
        }
        (q, br)
    } else {
        (p.clone(), vec![0, n - 1])
    };
    // between corners, the points right at a corner (rounded off by a blur or a scanner) are left
    // out of the fits; the pieces next to it are then drawn out to meet there
    let has_corners = closed && breaks.len() > 2 || closed && breaks.len() == 2 && corner_count > 0;
    let mut pieces: Vec<(usize, usize, Piece)> = Vec::new();
    for w in breaks.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (mut ta, mut tb) = (a, b);
        if has_corners {
            let mut s = 0.0;
            while ta + 1 < b && s + d2(pts[ta], pts[ta + 1]) <= margin {
                s += d2(pts[ta], pts[ta + 1]);
                ta += 1;
            }
            let mut s = 0.0;
            while tb > ta + 1 && s + d2(pts[tb], pts[tb - 1]) <= margin {
                s += d2(pts[tb], pts[tb - 1]);
                tb -= 1;
            }
            if tb < ta + 2 {
                (ta, tb) = (a, b);
            }
        }
        let mut span = fit_span(&pts[ta..=tb], tol);
        for x in span.iter_mut() {
            x.0 += ta;
            x.1 += ta;
        }
        span.first_mut().unwrap().0 = a;
        span.last_mut().unwrap().1 = b;
        pieces.extend(span);
    }
    let corner_at: fixedhash::HashSet<usize> = breaks.iter().copied().collect();
    let merge = |pieces: &mut Vec<(usize, usize, Piece)>| {
        let mut i = 0;
        while i + 1 < pieces.len() {
            let (a, mid, _) = pieces[i];
            let (_, b, _) = pieces[i + 1];
            if !corner_at.contains(&mid) && let Some(pc) = piece(&pts[a..=b], tol) {
                pieces[i] = (a, b, pc);
                pieces.remove(i + 1);
            } else {
                i += 1;
            }
        }
    };
    merge(&mut pieces);
    // a scrap left at a rounded-off corner between two lines goes: the lines meet instead
    let mut i = 0;
    while pieces.len() > 2 && i < pieces.len() {
        let m = pieces.len();
        let (a, b, _) = pieces[i];
        let inner = closed || (i > 0 && i + 1 < m);
        let (prev, next) = ((i + m - 1) % m, (i + 1) % m);
        if inner
            && d2(pts[a], pts[b]) < 3.0 * tol
            && matches!(pieces[prev].2, Piece::Line(..))
            && matches!(pieces[next].2, Piece::Line(..))
        {
            let mid = (a + b) / 2;
            if prev < i {
                pieces[prev].1 = mid;
            }
            if next > i {
                pieces[next].0 = mid;
            }
            pieces.remove(i);
            continue;
        }
        i += 1;
    }
    merge(&mut pieces);
    let m = pieces.len();
    let reach = 6.0 * tol;
    let mut junction: Vec<P2> = Vec::with_capacity(m + 1);
    for k in 0..=m {
        let q = pts[if k < m { pieces[k].0 } else { pieces[m - 1].1 }];
        let j = if (k == 0 || k == m) && !closed {
            onto(pieces[if k == 0 { 0 } else { m - 1 }].2, q)
        } else {
            let (prev, next) = if k == 0 || k == m { (m - 1, 0) } else { (k - 1, k) };
            meet(pieces[prev].2, pieces[next].2, q, reach)
        };
        junction.push(j);
    }
    if closed {
        junction[m] = junction[0];
    }
    let tau = std::f64::consts::TAU;
    let mut elements = Vec::with_capacity(m);
    for (k, (a, b, pc)) in pieces.iter().enumerate() {
        let (ja, jb) = (junction[k], junction[k + 1]);
        match *pc {
            Piece::Line(..) => elements.push(Element::Line { a: ja, b: jb }),
            Piece::Arc(c, r) => {
                let ang = |q: P2| (q[1] - c[1]).atan2(q[0] - c[0]);
                let s = ang(ja);
                let mid = pts[(a + b) / 2];
                let sweep = (ang(jb) - s).rem_euclid(tau);
                // the way round that passes the middle point
                let sweep = if (ang(mid) - s).rem_euclid(tau) > sweep { sweep - tau } else { sweep };
                elements.push(Element::Arc { center: c, radius: r, start: s, sweep });
            }
        }
    }
    let mut polyline = Vec::new();
    for (k, e) in elements.iter().enumerate() {
        let start = polyline.len();
        e.sample(step, &mut polyline);
        polyline[start] = junction[k];
    }
    if !closed {
        polyline.push(junction[m]);
    }
    Fitted { elements, polyline }
}
