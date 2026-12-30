//! Edge polylines. Each EDGE_CURVE is sampled once; both faces using it share the samples.

use crate::geom::Curve;
use crate::model::{Edge, P3, dot, norm, sub};
use crate::{Error, Options};

/// Bisection depth limit for B-spline edges (2^24 segments at most).
const MAX_DEPTH: usize = 24;
/// Samples of one conic edge beyond which the input is taken as out of range.
const MAX_EDGE_SAMPLES: usize = 10_000_000;

/// Polyline from `e.start` to `e.end` (both exact) within the chord and angle tolerances.
pub fn discretize_edge(e: &Edge, o: &Options) -> Result<Vec<P3>, Error> {
    let (t_start, t_end) = param_span(e);
    let mut ts = match &e.curve {
        Curve::Line { .. } => vec![t_start, t_end],
        Curve::Circle { r, .. } => uniform(t_start, t_end, *r, o)?,
        Curve::Ellipse { a, b, .. } => uniform(t_start, t_end, a.max(*b), o)?,
        Curve::Nurbs(n) => crate::geom::bounds::sample_nurbs(n, t_start, t_end, o)?,
    };
    if ts.len() < 2 {
        ts = vec![t_start, t_end];
    }
    // Interior samples that coincide with a neighbour (a knot cut a hair from an end) are
    // dropped: two mesh vertices at one place would leave a gap between the faces.
    let same =
        |a: P3, b: P3| norm(sub(a, b)) <= (1e-9 * (1.0 + norm(a))).min(0.25 * o.linear_deflection);
    let mut pts = vec![e.start];
    for &t in &ts[1..ts.len() - 1] {
        let p = e.curve.point(t);
        if !same(p, pts[pts.len() - 1]) && !same(p, e.end) {
            pts.push(p);
        }
    }
    pts.push(e.end);
    if matches!(e.curve, Curve::Nurbs(_)) {
        remove_needles(&mut pts, 0.05 * o.linear_deflection);
    }
    Ok(pts)
}

/// Folds away stretches where the polyline turns straight back on itself. A spline that runs
/// on past its end vertex and returns over the same path, or zigzags to and fro along one stretch
/// (both seen in exported trimming curves), leaves zero-width needles, which the faces on either
/// side would mesh differently. What remains is the path the edge makes overall, from its start
/// vertex to its end vertex. Samples that land on the one before (where the curve slows to turn)
/// or wobbles in place, within `merge`) are dropped too, so a turn is seen however its samples
/// bunch up.
fn remove_needles(pts: &mut Vec<P3>, merge: f64) {
    let Some(&end) = pts.last() else { return };
    let same = |a: P3, b: P3| norm(sub(a, b)) <= merge;
    let mut out: Vec<P3> = Vec::with_capacity(pts.len());
    for (i, &p) in pts.iter().enumerate() {
        let last = i + 1 == pts.len();
        while out.len() >= 2 {
            let (x, y) = (out[out.len() - 2], out[out.len() - 1]);
            let (a, b) = (sub(y, x), sub(p, y));
            let (la, lb) = (norm(a), norm(b));
            if la > 0.0 && lb > 0.0 && dot(a, b) < -0.9 * la * lb {
                out.pop();
            } else {
                break;
            }
        }
        match out.last() {
            Some(&q) if same(q, p) => {
                // the end vertex stays exactly as the edge gives it
                if last && out.len() > 1 {
                    *out.last_mut().unwrap() = p;
                }
            }
            _ => out.push(p),
        }
    }
    if out.len() == 1 {
        out.push(end);
    }
    *pts = out;
}

/// Curve parameters of the edge's start and end, in the direction the edge runs.
fn param_span(e: &Edge) -> (f64, f64) {
    let ts = e.curve.project(e.start);
    let closed = e.start_vertex == e.end_vertex;
    match e.curve.period() {
        Some(per) => {
            let te = if closed { ts } else { e.curve.project(e.end) };
            if e.same_sense {
                let te = if te <= ts { te + per } else { te };
                (ts, if closed { ts + per } else { te })
            } else {
                let te = if te >= ts { te - per } else { te };
                (ts, if closed { ts - per } else { te })
            }
        }
        None if closed => {
            let (t0, t1) = e.curve.param_range();
            if e.same_sense { (t0, t1) } else { (t1, t0) }
        }
        None => (ts, e.curve.project(e.end)),
    }
}

/// Equal parameter steps for a conic whose largest radius is `r`.
fn uniform(t0: f64, t1: f64, r: f64, o: &Options) -> Result<Vec<f64>, Error> {
    let chord_step = if o.linear_deflection < r {
        2.0 * (1.0 - o.linear_deflection / r).acos()
    } else {
        f64::INFINITY
    };
    let step = chord_step
        .min(o.angular_deflection)
        .min(std::f64::consts::FRAC_PI_2);
    let n = ((t1 - t0).abs() / step).ceil().max(1.0);
    if n > MAX_EDGE_SAMPLES as f64 {
        return Err(Error::TriangleLimit {
            count: n as usize,
            limit: MAX_EDGE_SAMPLES,
        });
    }
    let n = n as usize;
    Ok((0..=n)
        .map(|i| t0 + (t1 - t0) * i as f64 / n as f64)
        .collect())
}

/// Parameters from `a` to `b` (both included) of a curve given by point and derivative.
/// `cuts`, strictly between `a` and `b` in order from `a`, are where the curve may stop being
/// smooth (knots): sampling starts from them, since a curve made of several pieces can return
/// to its chord at every test point of one bisection step.
pub(crate) fn sample_curve(
    c: &dyn Fn(f64) -> (P3, P3),
    a: f64,
    b: f64,
    cuts: &[f64],
    o: &Options,
) -> Result<Vec<f64>, Error> {
    let mut out = vec![a];
    let mut from = a;
    for &t in cuts.iter().chain([&b]) {
        let da = c(from + (t - from) * 1e-8).1;
        let db = c(t + (from - t) * 1e-8).1;
        // At a C0 knot the next piece has a different tangent; use this piece's side.
        let piece = |x| {
            let (p, d) = c(x);
            (
                p,
                if x == from {
                    da
                } else if x == t {
                    db
                } else {
                    d
                },
            )
        };
        adaptive(&piece, from, t, o, 0, &mut out)?;
        from = t;
    }
    Ok(out)
}

/// Appends the parameters after `a` up to and including `b`, bisecting where the curve leaves
/// the chord by more than the deflection or turns by more than the angle.
fn adaptive(
    c: &dyn Fn(f64) -> (P3, P3),
    a: f64,
    b: f64,
    o: &Options,
    depth: usize,
    out: &mut Vec<f64>,
) -> Result<(), Error> {
    if out.len() >= MAX_EDGE_SAMPLES {
        return Err(Error::TriangleLimit {
            count: out.len() + 1,
            limit: MAX_EDGE_SAMPLES,
        });
    }
    let (pa, da) = c(a);
    let (pb, db) = c(b);
    let chord = sub(pb, pa);
    let len2 = dot(chord, chord);
    let off_chord = |t: f64| {
        let q = sub(c(t).0, pa);
        let along = if len2 > 0.0 {
            dot(q, chord) / len2
        } else {
            0.0
        };
        norm(sub(
            q,
            [chord[0] * along, chord[1] * along, chord[2] * along],
        ))
    };
    let deviation = [0.25, 0.5, 0.75]
        .iter()
        .map(|f| off_chord(a + (b - a) * f))
        .fold(0.0, f64::max);
    let (na, nb) = (norm(da), norm(db));
    let turn = if na > 0.0 && nb > 0.0 {
        (dot(da, db) / (na * nb)).clamp(-1.0, 1.0).acos()
    } else {
        0.0
    };
    if deviation > o.linear_deflection || turn > o.angular_deflection {
        let m = 0.5 * (a + b);
        if depth == MAX_DEPTH || m == a || m == b {
            return Err(Error::Invalid {
                id: 0,
                msg: "surface seam does not reach the tolerances".into(),
            });
        }
        adaptive(c, a, m, o, depth + 1, out)?;
        adaptive(c, m, b, o, depth + 1, out)?;
    } else {
        out.push(b);
    }
    Ok(())
}

#[cfg(test)]
mod needle_tests {
    use super::remove_needles;

    #[test]
    fn a_spline_running_past_its_end_and_back_ends_at_its_vertex() {
        // runs on from x = 1 to 1.05 and back over itself to its end vertex at x = 1
        let mut pts = vec![
            [0.0, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [1.02, 0.0, 0.0],
            [1.05, 0.0, 0.0],
            [1.03, 0.0, 0.0],
            [1.01, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ];
        remove_needles(&mut pts, 1e-6);
        assert_eq!(pts, vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    }

    #[test]
    fn a_spline_zigzagging_along_one_stretch_keeps_its_overall_path() {
        // to and fro between x = 1 and x = 2, slowing at each turn (repeated samples, and ones a
        // hair apart), before going on to its end
        let mut pts = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [1.5, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0 + 1e-8, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1e-8, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        remove_needles(&mut pts, 1e-6);
        assert_eq!(pts, vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]);
    }

    #[test]
    fn corners_and_curves_are_kept() {
        let mut pts = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.2, 1.1, 0.0]];
        let before = pts.clone();
        remove_needles(&mut pts, 1e-6);
        assert_eq!(pts, before);
    }
}
