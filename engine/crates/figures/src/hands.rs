//! Hands made printable, and gauntlets made from them.
//!
//! A figure's fingers are far too thin to print apart, and the gaps between them and round what
//! they hold leave slivers. So a hand takes one of two poses: empty (the fingers straight, a
//! little relaxed) or holding (a tight fist, the same for something in it or a punch). Then it
//! is made solid: each hand's own surface is filled out to its convex hull, a fist as one, an empty
//! hand as the palm and four fingers together (a mitten) and the thumb. What is held passes
//! through the fist with no gap round it, so they print together.
//!
//! Gauntlets are those same hulls grown out by the least wall, and a cuff over the wrist, flaring
//! up the forearm.

use crate::Template;
use crate::math::{V3, add, dot, norm, scale, sub, unit};

/// Poses whose hands are fists (punches).
pub(crate) const FIST_POSES: &[&str] = &["Punch_Cross", "Punch_Jab", "Melee_Hook", "Melee_Hook_Rec"];

const FINGERS: [&str; 4] = ["index", "middle", "ring", "pinky"];

/// The bone a vertex is skinned to most.
fn bone(t: &Template, i: usize) -> &str {
    let sk = &t.skin[i];
    t.names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize].as_str()
}

/// The groups of vertices (indices) each hull of hand `side` is made round.
fn groups(t: &Template, side: &str, fist: bool) -> Vec<Vec<usize>> {
    let palm = format!("hand_{side}");
    let finger = |b: &str| FINGERS.iter().any(|f| b.starts_with(f)) && b.ends_with(&format!("_{side}"));
    let thumb = |b: &str| b.starts_with("thumb") && b.ends_with(&format!("_{side}"));
    let (mut hand, mut th) = (Vec::new(), Vec::new());
    for i in 0..t.skin.len() {
        let b = bone(t, i);
        if b == palm || finger(b) {
            hand.push(i);
        } else if thumb(b) {
            th.push(i);
        }
    }
    if fist {
        hand.extend(th);
        vec![hand]
    } else {
        vec![hand, th]
    }
}

/// The closed hulls of each hand (`fists`: left, right), from the posed body `points`.
pub(crate) fn solid(t: &Template, points: &[V3], fists: [bool; 2]) -> Vec<(Vec<V3>, Vec<[u32; 3]>)> {
    let mut out = Vec::new();
    for (side, fist) in [("l", fists[0]), ("r", fists[1])] {
        for g in groups(t, side, fist) {
            let pts: Vec<V3> = g.iter().map(|&i| points[i]).collect();
            if let Some(h) = hull(&pts) {
                out.push(h);
            }
        }
    }
    out
}

/// Gauntlets on both hands: each hand's hulls grown out by `wall`, and a cuff over the wrist, from
/// the hand up the forearm, widening.
pub(crate) fn gauntlets(t: &Template, points: &[V3], posed: &[crate::math::Mat4], fists: [bool; 2], wall: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (mut v, mut tris) = (Vec::new(), Vec::new());
    let mut add_mesh = |(hv, ht): (Vec<V3>, Vec<[u32; 3]>)| {
        let at = v.len() as u32;
        v.extend(hv);
        tris.extend(ht.into_iter().map(|tr| tr.map(|i| i + at)));
    };
    let joint = |n: &str| t.names.iter().position(|x| x == n).map(|j| posed[j].origin());
    for (side, fist) in [("l", fists[0]), ("r", fists[1])] {
        for g in groups(t, side, fist) {
            let pts: Vec<V3> = g.iter().map(|&i| points[i]).collect();
            if let Some(h) = hull(&pts).and_then(|h| grown(&h, wall)) {
                add_mesh(h);
            }
        }
        // the cuff: the forearm from the wrist a third of the way to the elbow, out from its line
        // by the wall and, toward its top, more
        let (Some(wrist), Some(elbow)) = (joint(&format!("hand_{side}")), joint(&format!("lowerarm_{side}"))) else { continue };
        let len = norm(sub(elbow, wrist));
        let up = unit(sub(elbow, wrist));
        let reach = 0.36 * len;
        let arm = format!("lowerarm_{side}");
        let mut cuff = Vec::new();
        for (i, p) in points.iter().enumerate() {
            if bone(t, i) != arm {
                continue;
            }
            let s = dot(sub(*p, wrist), up);
            if !(-0.01..=reach).contains(&s) {
                continue;
            }
            let on = add(wrist, scale(up, s));
            let out = sub(*p, on);
            let flare = wall + wall.max(0.01) * (s / reach).max(0.0).powi(2);
            cuff.push(add(on, scale(unit(out), norm(out) + flare)));
        }
        if let Some(h) = hull(&cuff) {
            add_mesh(h);
        }
    }
    (v, tris)
}

/// The convex hull of `pts`, closed, facing out, holding only the points on it.
fn hull(pts: &[V3]) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    if pts.len() < 4 {
        return None;
    }
    let tris = spatial::hull::hull3d(pts).ok()?;
    if tris.is_empty() {
        return None;
    }
    let mut new = vec![u32::MAX; pts.len()];
    let mut v = Vec::new();
    let t: Vec<[u32; 3]> = tris.iter().map(|tr| tr.map(|i| {
        if new[i as usize] == u32::MAX {
            new[i as usize] = v.len() as u32;
            v.push(pts[i as usize]);
        }
        new[i as usize]
    })).collect();
    // facing out: by the sign of the volume it encloses
    let c = scale(v.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / v.len() as f64);
    let vol: f64 = t.iter().map(|tr| { let (a, b, d) = (sub(v[tr[0] as usize], c), sub(v[tr[1] as usize], c), sub(v[tr[2] as usize], c)); dot(a, crate::cross(b, d)) }).sum();
    let t = if vol < 0.0 { t.into_iter().map(|tr| [tr[0], tr[2], tr[1]]).collect() } else { t };
    Some((v, t))
}

/// A hull grown out by `by`: each of its points moved out along its faces' way out, and the hull
/// of those.
fn grown((v, t): &(Vec<V3>, Vec<[u32; 3]>), by: f64) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    let mut n = vec![[0.0; 3]; v.len()];
    for tr in t {
        let (a, b, c) = (v[tr[0] as usize], v[tr[1] as usize], v[tr[2] as usize]);
        let f = crate::cross(sub(b, a), sub(c, a));
        for &i in tr {
            n[i as usize] = add(n[i as usize], f);
        }
    }
    let pts: Vec<V3> = v.iter().zip(&n).map(|(p, d)| add(*p, scale(unit(*d), by))).collect();
    hull(&pts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_and_gauntlets_are_closed() {
        let t = crate::template(crate::Body::Male).unwrap();
        for fist in [false, true] {
            let shells = solid(t, &t.positions, [fist, fist]);
            assert_eq!(shells.len(), if fist { 2 } else { 4 });
            for (_, tris) in &shells {
                assert!(crate::wear::rim(tris).is_empty());
            }
            let (v, tris) = gauntlets(t, &t.positions, &t.rest, [fist, fist], 0.01);
            assert!(!v.is_empty() && crate::wear::rim(&tris).is_empty());
        }
    }
}
