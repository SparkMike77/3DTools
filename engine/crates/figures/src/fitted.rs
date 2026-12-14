//! Worn things kept as meshes at the male body's rest pose and skinned to the skeleton, so they
//! pose with the body: what is near each of their points on the body moves them as it moves.
//! Made from a figure dressed by hand ([`unpose`] takes the mesh back to the rest pose). And
//! what is held, kept as a mesh in the hand's frame (see [`staff`]).

use crate::math::{Mat4, V3, add, norm, scale, sub};
use crate::{Body, Build, Template, base_name, girths, pose, reshape, skin, span_y, template, unfold};
use std::sync::OnceLock;

/// How far round each point of a worn mesh the body's skin weights are gathered (metres, rest pose).
const REACH: f64 = 0.02;

/// The peaked hood (and the cowl under it), at the male body's rest pose.
fn hood_mesh() -> &'static (Vec<V3>, Vec<[u32; 3]>) {
    static M: OnceLock<(Vec<V3>, Vec<[u32; 3]>)> = OnceLock::new();
    M.get_or_init(|| read(include_bytes!("../assets/peaked_hood.bin")))
}

/// The staff, in the frame of the hand holding it (metres, at the character's size): put in the
/// hand like the pack's things held.
pub(crate) fn staff() -> &'static (Vec<V3>, Vec<[u32; 3]>) {
    static M: OnceLock<(Vec<V3>, Vec<[u32; 3]>)> = OnceLock::new();
    M.get_or_init(|| read(include_bytes!("../assets/staff.bin")))
}

/// `u32` count of points, of triangles; the points (`f32` x, y, z); the triangles (`u32` each corner).
fn read(data: &[u8]) -> (Vec<V3>, Vec<[u32; 3]>) {
    let u = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let f = |o: usize| f32::from_le_bytes(data[o..o + 4].try_into().unwrap()) as f64;
    let (nv, nt) = (u(0) as usize, u(4) as usize);
    let v = (0..nv).map(|i| [f(8 + 12 * i), f(12 + 12 * i), f(16 + 12 * i)]).collect();
    let o = 8 + 12 * nv;
    let t = (0..nt).map(|i| [u(o + 12 * i), u(o + 12 * i + 4), u(o + 12 * i + 8)]).collect();
    (v, t)
}

/// The mesh in that form.
pub fn write(points: &[V3], triangles: &[[u32; 3]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((points.len() as u32).to_le_bytes());
    out.extend((triangles.len() as u32).to_le_bytes());
    for p in points {
        for c in p {
            out.extend((*c as f32).to_le_bytes());
        }
    }
    for t in triangles {
        for c in t {
            out.extend(c.to_le_bytes());
        }
    }
    out
}

/// The body's vertices that carry a worn mesh: not the hands (made apart, see [`crate::hands`]).
fn carriers(t: &Template) -> Vec<usize> {
    (0..t.skin.len()).filter(|&k| {
        let j = t.skin[k].iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize;
        !matches!(base_name(&t.names[j]), "hand" | "finger")
    }).collect()
}

/// Per point, how much each joint moves it: the skin weights of the body's vertices near it
/// (`at`: where they are), the nearer the more. None where none is near.
fn weights(t: &Template, at: &[V3], by: &[usize], points: &[V3]) -> Vec<Option<Vec<(usize, f64)>>> {
    points.iter().map(|p| {
        let mut w = vec![0.0f64; t.names.len()];
        let mut any = 0.0;
        // (out to three times as far where nothing is near, a point far off the body)
        for reach in [REACH, 3.0 * REACH] {
            for &k in by {
                let d = norm(sub(at[k], *p));
                if d < 3.0 * reach {
                    let g = (-(d / reach).powi(2)).exp();
                    for &(j, x) in &t.skin[k] {
                        if x > 0.0 {
                            w[j as usize] += g * x;
                            any += g * x;
                        }
                    }
                }
            }
            if any > 1e-9 {
                break;
            }
        }
        (any > 1e-9).then(|| w.iter().enumerate().filter(|(_, x)| **x > 0.0).map(|(j, x)| (j, x / any)).collect())
    }).collect()
}

/// Joints' weights blended into one move.
fn blend(moves: &[Mat4], w: &[(usize, f64)]) -> Mat4 {
    let mut m = [0.0; 16];
    for &(j, x) in w {
        for (a, b) in m.iter_mut().zip(&moves[j].0) {
            *a += x * b;
        }
    }
    Mat4(m)
}

/// How far the reshaped body is from the rest pose's near each point (averaged over the body
/// near it): what carries a mesh from one to the other.
fn reshaped(t: &Template, shaped: &[V3], by: &[usize], points: &[V3]) -> Vec<V3> {
    points.iter().map(|p| {
        let (mut s, mut wt) = ([0.0; 3], 0.0);
        for &k in by {
            let d = norm(sub(t.positions[k], *p));
            if d < 3.0 * REACH * 2.0 {
                let g = (-(d / (2.0 * REACH)).powi(2)).exp();
                s = add(s, scale(sub(shaped[k], t.positions[k]), g));
                wt += g;
            }
        }
        if wt > 1e-9 { scale(s, 1.0 / wt) } else { [0.0; 3] }
    }).collect()
}

/// The neck and shoulders below a head (the box `head` at rest): the box the body's vertices
/// there fill, not the arms. What comes down onto them is fitted to them.
fn shoulders(t: &Template, at: &[V3], head: (V3, V3)) -> (V3, V3) {
    let (lo, hi) = (head.0[1] - 0.12, head.0[1]);
    let arms = ["upperarm", "lowerarm", "hand", "finger"];
    (0..t.skin.len()).filter(|&k| at[k][1] > lo && at[k][1] < hi && {
        let j = t.skin[k].iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize;
        let n = base_name(&t.names[j]);
        n != "Head" && !arms.iter().any(|a| n.starts_with(a))
    }).fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), k| (std::array::from_fn(|i| l[i].min(at[k][i])), std::array::from_fn(|i| h[i].max(at[k][i]))))
}

/// From box `a` to box `b`, each way scaled as they differ.
fn boxed(p: V3, a: (V3, V3), b: (V3, V3)) -> V3 {
    std::array::from_fn(|i| {
        let (ca, cb) = ((a.0[i] + a.1[i]) / 2.0, (b.0[i] + b.1[i]) / 2.0);
        let k = if a.1[i] > a.0[i] && b.1[i] > b.0[i] { (b.1[i] - b.0[i]) / (a.1[i] - a.0[i]) } else { 1.0 };
        cb + (p[i] - ca) * k
    })
}

/// The peaked hood on body `t` (its head `head` at rest, filling `head_box`: its own or another
/// in its place, `hair` thick on it), reshaped as `shaped` and posed by `posed`.
pub(crate) fn hood(t: &Template, shaped: &[V3], posed: &[Mat4], head: &[V3], head_box: (V3, V3), hair: f64) -> Result<(Vec<V3>, Vec<[u32; 3]>), String> {
    let (v, tris) = hood_mesh();
    // to this body from the male body's (the same where it is that body): the hood from his
    // head to this head, made room in for the hair on it; the cowl from his neck and shoulders
    // to these; between them blended across the jaw
    let male = template(Body::Male)?;
    let (mh, ms) = (male.head_box, shoulders(male, &male.positions, male.head_box));
    let ts = shoulders(t, &t.positions, head_box);
    let jaw = mh.0[1];
    let mc: V3 = std::array::from_fn(|i| (mh.0[i] + mh.1[i]) / 2.0);
    let hc: V3 = std::array::from_fn(|i| (head_box.0[i] + head_box.1[i]) / 2.0);
    let ups: Vec<V3> = v.iter().map(|p| { let d = sub(*p, mc); boxed(add(*p, scale(d, 0.6 * hair / norm(d).max(1e-6))), mh, head_box) }).collect();
    // (and made larger, as little as it takes, where a head is higher or rounder than his: over
    // the crown and behind, the hood's nearest each way never in from the head that way)
    let bin = |d: V3| -> Option<usize> {
        let d = scale(d, 1.0 / norm(d).max(1e-9));
        (d[1] > 0.3 && d[2] < 0.3).then(|| ((d[0] + 1.0) * 6.0).min(11.0) as usize * 12 + ((d[2] + 1.0) * 6.0).min(11.0) as usize)
    };
    let (mut far, mut near) = (vec![0.0f64; 144], vec![f64::MAX; 144]);
    for q in head {
        if let Some(i) = bin(sub(*q, hc)) {
            far[i] = far[i].max(norm(sub(*q, hc)));
        }
    }
    for p in ups.iter().filter(|p| p[1] > head_box.0[1]) {
        if let Some(i) = bin(sub(*p, hc)) {
            near[i] = near[i].min(norm(sub(*p, hc)));
        }
    }
    // (where the hood's nearest is well in from the head, it is where it runs into the head
    // anyway, as made: not counted; and never more than a little)
    let grow = (0..144).filter(|&i| far[i] > 0.0 && near[i] > 0.85 * far[i] && near[i] < f64::MAX).map(|i| far[i] / near[i]).fold(1.0, f64::max).min(1.15);
    let rest: Vec<V3> = v.iter().zip(&ups).map(|(p, up)| {
        let up = add(hc, scale(sub(*up, hc), grow));
        let down = boxed(*p, ms, ts);
        let u = ((p[1] - (jaw - 0.03)) / 0.05).clamp(0.0, 1.0);
        let u = u * u * (3.0 - 2.0 * u);
        add(scale(up, u), scale(down, 1.0 - u))
    }).collect();
    let by = carriers(t);
    let rest: Vec<V3> = rest.iter().zip(reshaped(t, shaped, &by, &rest)).map(|(p, d)| add(*p, d)).collect();
    let moves: Vec<Mat4> = posed.iter().zip(&t.rest).map(|(p, r)| p.mul(&r.inverse())).collect();
    let out = rest.iter().zip(weights(t, shaped, &by, &rest)).map(|(p, w)| match w {
        Some(w) => blend(&moves, &w).point(*p),
        None => *p,
    }).collect();
    Ok((out, tris.clone()))
}

/// Where the figure `b` makes puts its body (see [`crate::figure`]): its scale (the character's
/// metres to the model's) and how far the model's frame is from its (points `p` it puts at
/// `p / k + off`); and the body reshaped and posed.
struct Placed {
    t: std::borrow::Cow<'static, Template>,
    k: f64,
    off: V3,
    shaped: Vec<V3>,
    posed: Vec<Mat4>,
    at: Vec<V3>,
}

fn placed(b: &Build) -> Result<Placed, String> {
    let shaped_template = crate::template_for(b)?;
    let t: &crate::Template = &shaped_template;
    let girth = girths(t, b);
    let shaped = reshape(t, &girth);
    let standing = skin(t, &shaped, &pose(t, b, &crate::Pose::Standing { arms_down: 75.0 })?);
    let (lo, hi) = span_y(&standing);
    let k = b.height / (hi - lo);
    let posed = pose(t, b, &b.pose)?;
    let at = unfold(t, &shaped, &posed, skin(t, &shaped, &posed));
    // where the figure puts the body: its head's vertices, there and here
    let f = crate::figure(&Build { smoothing: 0, ..b.clone() })?;
    let head = t.names.iter().position(|n| n == "Head").ok_or("no head")?;
    let on_head: Vec<usize> = (0..t.skin.len()).filter(|&i| t.skin[i].iter().max_by(|a, c| a.1.total_cmp(&c.1)).unwrap().0 as usize == head).collect();
    let off = scale(on_head.iter().fold([0.0; 3], |s, &i| add(s, sub(at[i], scale(f.positions[i], 1.0 / k)))), 1.0 / on_head.len() as f64);
    Ok(Placed { t: shaped_template, k, off, shaped, posed, at })
}

/// Points round the figure `b` makes (where it puts them: metres, on the ground), taken back to
/// the rest pose of the body's model as it is before it is reshaped: what [`hood`] keeps.
pub fn unpose(b: &Build, points: &[V3]) -> Result<Vec<V3>, String> {
    let Placed { t, k, off, shaped, posed, at } = placed(b)?;
    let t: &Template = &t;
    let here: Vec<V3> = points.iter().map(|p| add(scale(*p, 1.0 / k), off)).collect();
    let by = carriers(t);
    let moves: Vec<Mat4> = posed.iter().zip(&t.rest).map(|(p, r)| p.mul(&r.inverse())).collect();
    let rest: Vec<V3> = here.iter().zip(weights(t, &at, &by, &here)).map(|(p, w)| match w {
        Some(w) => blend(&moves, &w).inverse().point(*p),
        None => *p,
    }).collect();
    // and from the reshaped body to its model's
    let d = reshaped(t, &shaped, &by, &rest);
    Ok(rest.iter().zip(d).map(|(p, d)| sub(*p, d)).collect())
}

/// Points round the figure `b` makes, in the frame of its hand on `side` ("l", "r") at the
/// character's size: what [`staff`] keeps.
pub fn in_hand(b: &Build, side: &str, points: &[V3]) -> Result<Vec<V3>, String> {
    let Placed { t, k, off, posed, .. } = placed(b)?;
    let t: &Template = &t;
    let m = crate::dress::hand_frame(t, &posed, side)?.inverse();
    Ok(points.iter().map(|p| scale(m.point(add(scale(*p, 1.0 / k), off)), k)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pose, Slot};

    fn load(path: &str) -> (Vec<V3>, Vec<[u32; 3]>) {
        let d = std::fs::read(path).unwrap();
        let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        let f = |o: usize| f64::from_le_bytes(d[o..o + 8].try_into().unwrap());
        let (nv, nt) = (u(0) as usize, u(4) as usize);
        let v = (0..nv).map(|i| [f(8 + 24 * i), f(16 + 24 * i), f(24 + 24 * i)]).collect();
        let o = 8 + 24 * nv;
        (v, (0..nt).map(|i| [u(o + 12 * i), u(o + 12 * i + 4), u(o + 12 * i + 8)]).collect())
    }

    /// The peaked hood moves with the body: posed, nearly all of it is as far from the body as
    /// it is standing (it went where the head, neck and shoulders under it went), and it is closed.
    #[test]
    fn the_peaked_hood_poses_with_the_body() {
        let gaps = |body: Body, pose: Pose| -> Vec<f64> {
            let f = crate::figure(&Build { body, pose, wear: vec![(Slot::Hat, "g_peaked_hood".into())], ..Build::default() }).unwrap();
            let h = f.parts.iter().find(|p| p.slot == Slot::Hat).unwrap();
            assert!(crate::wear::rim(&h.triangles).is_empty(), "{body:?}: open");
            let near: Vec<V3> = f.positions.iter().step_by(2).copied().collect();
            h.positions.iter().step_by(7).map(|p| near.iter().map(|q| norm(sub(*p, *q))).fold(f64::MAX, f64::min)).collect()
        };
        for body in [Body::Male, Body::Female, Body::Mannequin] {
            let standing = gaps(body, Pose::Standing { arms_down: 75.0 });
            for name in ["Sword_Idle", "Crouch_Idle_Loop", "Interact"] {
                let posed = gaps(body, Pose::Animation { name: name.into(), moment: 0.5 });
                let kept = standing.iter().zip(&posed).filter(|(a, b)| (*a - *b).abs() < 0.015).count();
                assert!(kept as f64 > 0.95 * posed.len() as f64, "{body:?} {name}: {kept} of {} kept to the body", posed.len());
            }
            // a custom pose: Sword_Idle with the head turned and bowed
            let custom = Pose::Custom {
                from: Some(("Sword_Idle".into(), 0.5)),
                turns: vec![("Head".into(), [0.25, 0.3, 0.0, 0.92])],
                pelvis: None,
            };
            let posed = gaps(body, custom);
            let kept = standing.iter().zip(&posed).filter(|(a, b)| (*a - *b).abs() < 0.015).count();
            assert!(kept as f64 > 0.95 * posed.len() as f64, "{body:?} custom: {kept} of {} kept to the body", posed.len());
        }
    }

    /// The project's millimetres (Z up, facing -Y; 32 mm scale, on a 3 mm base sunk 0.4) to the
    /// figure's metres (Y up, facing +Z).
    fn from_project(p: &V3) -> V3 {
        let k = 32.0 / 1.68;
        [p[0] / k, (p[2] - 2.6) / k, -p[1] / k]
    }

    fn hand_made() -> Build {
        Build {
            body: Body::Male, height: 1.55, weight: 75.0, muscle: 0.9, shoulders: 1.14, hips: 1.0, head: 1.0, hands: 1.0,
            pose: Pose::Animation { name: "Interact".into(), moment: 0.8 },
            wear: vec![(Slot::Feet, "g_shoes".into()), (Slot::Legs, "g_breeches".into()), (Slot::Top, "g_shirt".into()),
                       (Slot::Belt, "ranger_belt".into()), (Slot::HandLeft, "dagger".into())],
            thickness: 0.6 / (32.0 / 1.68), smoothing: 1, ..Build::default()
        }
    }

    /// Makes assets/staff.bin from the staff held in the right hand of that figure: STAFF_DIR has
    /// staff.bin (as the project placed it, mm, Z up).
    #[test]
    #[ignore]
    fn bake_staff() {
        let dir = std::env::var("STAFF_DIR").unwrap();
        let (v, tris) = load(&format!("{dir}/staff.bin"));
        let v: Vec<V3> = v.iter().map(from_project).collect();
        let held = in_hand(&hand_made(), "r", &v).unwrap();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/staff.bin");
        std::fs::write(&out, write(&held, &tris)).unwrap();
        eprintln!("{} points, {} triangles -> {}", held.len(), tris.len(), out.display());
    }

    /// Put back in that figure's hand, the staff is where it was made.
    #[test]
    fn the_staff_is_held_where_it_was_made() {
        let mut b = hand_made();
        b.wear.push((Slot::HandRight, "staff".into()));
        let f = crate::figure(&b).unwrap();
        let s = f.parts.iter().find(|p| p.slot == Slot::HandRight).unwrap();
        assert_eq!(s.name, "Staff");
        let back = in_hand(&b, "r", &s.positions).unwrap();
        let (kept, _) = staff();
        let worst = back.iter().zip(kept).map(|(a, b)| norm(sub(*a, *b))).fold(0.0, f64::max);
        assert!(worst < 1e-6, "{worst}");
        // and in the left hand
        let mut b = hand_made();
        b.wear = vec![(Slot::HandLeft, "staff".into())];
        assert!(crate::figure(&b).unwrap().parts.iter().any(|p| p.slot == Slot::HandLeft && p.name == "Staff"));
    }

    /// Makes assets/peaked_hood.bin from a figure dressed by hand in 3DTools: HOOD_DIR has
    /// figure.bin and hood.bin (the figure's body and the hood as the project placed them, mm,
    /// Z up). The figure: male, 1.55 m, 75 kg, muscle 90, shoulders 114, Interact at 80 %.
    #[test]
    #[ignore]
    fn bake_peaked_hood() {
        let dir = std::env::var("HOOD_DIR").unwrap();
        let (fig, _) = load(&format!("{dir}/figure.bin"));
        let (hood, tris) = load(&format!("{dir}/hood.bin"));
        let b = Build {
            body: Body::Male, height: 1.55, weight: 75.0, muscle: 0.9, shoulders: 1.14, hips: 1.0, head: 1.0, hands: 1.0,
            pose: Pose::Animation { name: "Interact".into(), moment: 0.8 },
            wear: vec![(Slot::Feet, "g_shoes".into()), (Slot::Legs, "g_breeches".into()), (Slot::Top, "g_shirt".into()), (Slot::Hat, "g_peaked_hood".into()),
                       (Slot::Belt, "ranger_belt".into()), (Slot::HandLeft, "dagger".into()), (Slot::HandRight, "dagger".into())],
            thickness: 0.6 / (32.0 / 1.68), smoothing: 1, ..Build::default()
        };
        let f = crate::figure(&b).unwrap();
        // the project's millimetres (Z up, facing -Y; 32 mm scale, on a 3 mm base sunk 0.4) from
        // the figure's metres (Y up, facing +Z)
        let ours: Vec<V3> = f.positions.iter().map(|p| [p[0], -p[2], p[1]]).collect();
        let k = 32.0 / 1.68;
        // (the project's body against ours, upper body: moved till they meet)
        let mine: Vec<V3> = ours.iter().map(|p| [p[0] * k, p[1] * k, p[2] * k + 2.6]).filter(|p| p[2] > 20.0).collect();
        let theirs: Vec<&V3> = fig.iter().filter(|p| p[2] > 21.0).collect();
        let mut off = [0.0; 3];
        for _ in 0..12 {
            let mut s = [0.0; 3];
            let mut err = 0.0;
            for p in &theirs {
                let q = [p[0] - off[0], p[1] - off[1], p[2] - off[2]];
                let (d, n) = mine.iter().map(|m| (norm(sub(*m, q)), m)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                err += d;
                s = add(s, sub(q, *n));
            }
            off = add(off, scale(s, 1.0 / theirs.len() as f64));
            eprintln!("offset {off:?}, mean gap {:.4} mm", err / theirs.len() as f64);
        }
        let back: Vec<V3> = hood.iter().map(|p| {
            let q: V3 = [(p[0] - off[0]) / k, (p[1] - off[1]) / k, (p[2] - off[2] - 2.6) / k];
            [q[0], q[2], -q[1]]
        }).collect();
        let rest = unpose(&b, &back).unwrap();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/peaked_hood.bin");
        std::fs::write(&out, write(&rest, &tris)).unwrap();
        eprintln!("{} points, {} triangles -> {}", rest.len(), tris.len(), out.display());
    }
}
