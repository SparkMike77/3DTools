//! Putting a figure's items on it (see [`crate::wear`]) and its head in place of the body's own.

use crate::math::{Mat4, V3, add, norm, scale, sub};
use crate::{blades, grown, hats, shields};
use crate::wear::{self, Collider, Slot};
use crate::{Build, Girth, HeadSwap, Part, Template, cross, hand, reshape_points, skin_points};

/// How far each layer stands off what it is pushed out of (metres, rest pose).
fn clearance(slot: Slot) -> f64 {
    match slot {
        Slot::Hair | Slot::Beard => 0.002,
        Slot::Coat | Slot::Back => 0.006,
        _ => 0.004,
    }
}

fn joint(t: &Template, name: &str) -> Result<usize, String> {
    t.names.iter().position(|n| n == name).ok_or_else(|| format!("the body has no joint {name}"))
}

fn head_weight(t: &Template, sk: &[(u16, f64); 4]) -> f64 {
    let total: f64 = sk.iter().map(|x| x.1).sum();
    sk.iter().filter(|x| t.names[x.0 as usize] == "Head").map(|x| x.1).sum::<f64>() / total.max(1e-12)
}

/// Each joint of `rig` as the body's, if the body is on that very skeleton (items made on it go
/// on as they are).
fn same_rig(t: &Template, rig: &wear::Rig) -> Option<Vec<u16>> {
    if t.body.rig()? != rig.name {
        return None;
    }
    rig.joints.iter().map(|(n, _)| t.own.iter().position(|x| x == n).map(|j| j as u16)).collect()
}

/// An item (worn or a piece) on the body's skeleton at rest: as it is, on the skeleton it was
/// made on; otherwise moved onto it (see [`wear::retarget`]).
fn on_body(t: &Template, w: &wear::Wear, item: &wear::Item, target: &wear::Target) -> Result<(Vec<V3>, Vec<[(u16, f64); 4]>, bool), String> {
    let rig = &w.rigs[item.rig.ok_or_else(|| format!("{} is not worn", item.label))?];
    if let Some(map) = same_rig(t, rig) {
        let skin = item.skin.iter().map(|sk| sk.map(|(j, x)| (map[j as usize], x))).collect();
        return Ok((item.positions.clone(), skin, true));
    }
    let (v, sk) = wear::retarget(item, rig, target);
    Ok((v, sk, false))
}

/// What the figure wears and carries, posed. A modular character's body is its pieces (head,
/// body, legs, feet: the head comes back in `body`, the rest as parts); an outfit's pieces take the
/// place of the parts of a base body they cover (taken off `body`); with another head, the body's
/// own is taken off `body` and the new one put on. Worn items go on over all that, carried ones
/// on the hands, hips and back. `k`: metres of the character per metre of the model.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dress(t: &Template, b: &Build, girth: &[Girth], shaped: &[V3], posed: &[Mat4], k: f64,
                    body: &mut Vec<V3>, body_tris: &mut Vec<[u32; 3]>) -> Result<Vec<Part>, String> {
    let female = b.body.female();
    let family = t.body.family();
    let w = wear::data()?;
    let target = wear::Target {
        names: &t.names,
        joints: t.rest.iter().map(Mat4::origin).collect(),
        head: t.head_box,
        foot: t.foot_box,
    };
    let modular = family != wear::Family::Base;
    // the posed body as it comes, for what is grown from it
    let posed_body = body.clone();
    let swap = !modular && !matches!(b.head_swap, HeadSwap::Own);
    let mut collider = Collider::new(0.03);
    // the head at rest that a hat is made round: the body's own, or the one in its place
    let mut head_rest: Vec<V3> = Vec::new();
    if !modular {
        collider.add(shaped, &t.triangles, &|i| !(swap && head_weight(t, &t.skin[i]) >= 0.5));
    }

    if swap {
        let (mut v, mut tris, mut sk) = match &b.head_swap {
            HeadSwap::Item(id) => {
                let item = w.items.iter().find(|i| i.slot == "mhead" && i.id == *id && i.variant == "m").ok_or_else(|| format!("no head '{id}'"))?;
                let (v, sk, _) = on_body(t, w, item, &target)?;
                (v, item.triangles.clone(), sk)
            }
            HeadSwap::Scan { positions, triangles, size, turn, tilt, lift } => scan_head(t, positions, triangles, *size, *turn, *tilt, *lift)?,
            HeadSwap::Own => unreachable!(),
        };
        for (m, from) in wear::cap(&mut v, &mut tris) {
            sk.push(sk[from as usize]);
            debug_assert_eq!(sk.len() - 1, m as usize);
        }
        collider.add(&v, &tris, &|_| true);
        head_rest = v.clone();
        let head = skin_points(t, &v, &sk, posed);
        behead(t, body, body_tris);
        let at = body.len() as u32;
        body.extend(head);
        body_tris.extend(tris.iter().map(|tr| tr.map(|i| i + at)));
    }

    // the body's pieces: each as it was made to be worn (no fitting), closed where it meets the next
    let mut parts = Vec::new();
    // (only a modular character's: the base bodies' clothes are grown from them, below)
    let piece_slots: Vec<Slot> = if modular { vec![Slot::Head, Slot::Top, Slot::Legs, Slot::Feet] } else { Vec::new() };
    let mut bare: Vec<(Vec<V3>, Vec<[u32; 3]>)> = Vec::new();
    for slot in piece_slots {
        let id = b.wear.iter().find(|(s, _)| *s == slot).map(|x| x.1.as_str()).filter(|id| *id != "none").unwrap_or(b.body.default_piece());
        let item = w.item(slot, id, female, family).ok_or_else(|| format!("no {} '{id}'", slot.label().to_lowercase()))?;
        if !item.piece {
            continue;
        }
        let (v, sk, _) = on_body(t, w, item, &target)?;
        let v = reshape_points(t, girth, &v, &sk);
        // what it is made of, and the bare skin it shows (which goes with the body), each closed
        let (cloth, skin) = item.triangles.split_at(item.skin_from);
        let mut made = Vec::new();
        for tris in [cloth, skin] {
            let (mut pv, mut pt, mut ps) = submesh(&v, &sk, tris);
            for (_, from) in wear::cap(&mut pv, &mut pt) {
                ps.push(ps[from as usize]);
            }
            collider.add(&pv, &pt, &|_| true);
            made.push((skin_points(t, &pv, &ps, posed), pt));
        }
        let (skin_v, skin_t) = made.pop().unwrap();
        let (cloth_v, cloth_t) = made.pop().unwrap();
        bare.push((skin_v, skin_t));
        if !cloth_t.is_empty() {
            let what = match slot { Slot::Head => "hair", Slot::Top => "top", Slot::Legs => "legs", _ => "feet" };
            let name = if modular { format!("{} {what}", item.label) } else { item.label.clone() };
            parts.push(Part { slot, name, positions: cloth_v, triangles: cloth_t, fitted: false });
        }
    }
    if modular {
        // a modular character's body is its pieces' bare skin
        body.clear();
        body_tris.clear();
    }
    for (v, tr) in bare {
        let at = body.len() as u32;
        body.extend(v);
        body_tris.extend(tr.into_iter().map(|x| x.map(|i| i + at)));
    }

    // grown from the body (see [`grown`]): close-fitting shells cut out of its surface, the
    // innermost first (each is drawn over those before it where they overlap)
    if !modular {
        let welded: Vec<[u32; 3]> = t.triangles.iter().map(|tr| tr.map(|i| t.same[i as usize])).collect();
        // (hair and beards last, over the clothes; grown from the body's own head, so none on
        // another head in its place: a modular man's comes with its own, a scan with its own)
        // (a hood too; the hats made round the head go on any head)
        let on_head = |g: &grown::Garment| matches!(g.slot, Slot::Hair | Slot::Beard);
        let own_head = |g: &grown::Garment| on_head(g) || g.shells.iter().any(|s| s.head.is_some());
        let mut order: Vec<&grown::Garment> = b.wear.iter().filter_map(|(s, id)| grown::find(*s, id)).filter(|g| !(swap && own_head(g))).collect();
        // (hats over the hair: what of the hair is inside one is the hat's)
        order.sort_by_key(|g| match g.slot { Slot::Hat => 11, _ if on_head(g) => 10, _ => g.slot.layer() });
        // (long hair and what is gathered up tucked into a hood)
        let hooded = order.iter().any(|g| g.slot == Slot::Hat && (g.shells.iter().any(|s| s.head.is_some()) || matches!(g.hat, Some(hats::Hat::PeakedHood))));
        let hair = if swap { 0.0 } else {
            b.wear.iter().filter_map(|(s, id)| grown::find(*s, id)).filter(|g| g.slot == Slot::Hair)
                .flat_map(|g| g.shells.iter()).map(|sh| sh.thick).fold(0.0, f64::max).min(0.02)
        };
        let arm = ["upperarm", "lowerarm", "hand", "index", "middle", "ring", "pinky", "thumb"];
        let bone = |sk: &[(u16, f64); 4]| t.names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize].as_str();
        // what hangs goes round the legs, hips, body and head (not the arms: hands at the hips would
        // hold a skirt out)
        let points: Vec<V3> = posed_body.iter().zip(&t.skin).filter(|(_, sk)| !arm.iter().any(|a| bone(sk).starts_with(a))).map(|(p, _)| *p).collect();
        let ground = posed_body.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        for g in order {
            let gone = grown::replaces(g.slot);
            if !gone.is_empty() {
                uncover(t, body, body_tris, gone);
            }
            for (cut, shell) in grown::cuts(t, g, shaped, &welded)? {
                // (a hood over the hair on the head)
                let shell = &grown::Shell { thick: shell.thick + if g.slot == Slot::Hat { hair } else { 0.0 }, ..*shell };
                let free: Vec<bool> = cut.corners.iter().map(|&(a, _, _)| {
                    let j = t.skin[a as usize].iter().max_by(|x, y| x.1.total_cmp(&y.1)).map_or(0, |x| x.0) as usize;
                    gone.contains(&crate::base_name(&t.names[j]))
                }).collect();
                let (rv, rt) = grown::grow(&cut.on(shaped), &cut.triangles, shell, &free);
                collider.add(&rv, &rt, &|_| true);
                let (pv, pt) = grown::grow(&cut.on(&posed_body), &cut.triangles, shell, &free);
                parts.push(Part { slot: g.slot, name: g.label.to_string(), positions: pv, triangles: pt, fitted: true });
            }
            // and what of it hangs free (a skirt, a coat's tails), round all that, made solid
            if let Some(sk) = g.skirt {
                // round the legs, hips and body (not the arms: hands at the hips would hold it out),
                // standing off them as far as what is grown on them under it
                let waist: Vec<V3> = posed_body.iter().zip(&t.skin).filter(|(_, sk)| ["pelvis", "spine"].iter().any(|a| bone(sk).starts_with(a))).map(|(p, _)| *p).collect();
                let under = b.wear.iter().filter_map(|(s, id)| grown::find(*s, id)).filter(|o| o.slot.layer() <= g.slot.layer())
                    .flat_map(|o| o.shells.iter()).map(|sh| sh.thick * (1.0 + sh.lip)).fold(0.0, f64::max);
                let (mut v, mut tris) = grown::skirt(t, posed, &points, &waist, under, ground, &sk)?;
                wear::smooth(&mut v, &tris, 3);
                wear::thicken(&mut v, &mut tris, &mut Vec::new(), b.thickness.max(0.006));
                let name = if g.shells.is_empty() { g.label.to_string() } else { format!("{} skirts", g.label) };
                parts.push(Part { slot: g.slot, name, positions: v, triangles: tris, fitted: true });
            }
            // long hair down the back: over everything worn
            if let Some(h) = g.hang.filter(|_| !hooded) {
                // hung at rest, over the body at rest, then posed with the head and back
                let rest_points: Vec<V3> = shaped.iter().zip(&t.skin).filter(|(_, sk)| !arm.iter().any(|a| bone(sk).starts_with(a))).map(|(p, _)| *p).collect();
                let head: Vec<V3> = shaped.iter().zip(&t.skin).filter(|(_, sk)| bone(sk) == "Head").map(|(p, _)| *p).collect();
                let under = b.wear.iter().filter_map(|(s, id)| grown::find(*s, id)).filter(|o| !on_head(o) && o.slot != Slot::Hat)
                    .flat_map(|o| o.shells.iter()).map(|sh| sh.thick * (1.0 + sh.lip)).fold(0.0, f64::max);
                let scalp = g.shells.iter().map(|sh| sh.thick).fold(0.0, f64::max);
                let rest_ground = shaped.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
                let (mut v, tris) = grown::hang(t, &rest_points, &head, scalp * 0.5, under, rest_ground, &h)?;
                wear::smooth(&mut v, &tris, 3);
                // skinned: on the head down to the jaw, from there on the neck and down the spine,
                // so it stays on the head and lies down the back however the head and body bend
                // (one surface: it cannot come apart)
                let at = |n: &str| -> Result<(u16, f64), String> { let j = joint(t, n)?; Ok((j as u16, t.rest[j].origin()[1])) };
                // (down the spine joint by joint, as the back it lies on bends)
                let chain = [at("Head")?, at("neck_01")?, at("spine_03")?, at("spine_02")?, at("spine_01")?, at("pelvis")?];
                let sk: Vec<[(u16, f64); 4]> = v.iter().map(|p| {
                    let y = p[1];
                    let k = chain.windows(2).position(|w| y >= w[1].1).unwrap_or(chain.len() - 2);
                    let (hi, lo) = (chain[k], chain[k + 1]);
                    let a = ((y - lo.1) / (hi.1 - lo.1).max(1e-6)).clamp(0.0, 1.0);
                    [(hi.0, a), (lo.0, 1.0 - a), (0, 0.0), (0, 0.0)]
                }).collect();
                let mut v = skin_points(t, &v, &sk, posed);
                // and out of what it lies on, posed (shoulder blades and clothes bulge where the
                // arms reach), then made solid in from there
                let mut under = Collider::new(0.03);
                under.add(&posed_body, &t.triangles, &|_| true);
                for p in parts.iter().filter(|p| !matches!(p.slot, Slot::Hair | Slot::Beard)) {
                    under.add(&p.positions, &p.triangles, &|_| true);
                }
                let out = wear::normals(&v, &tris);
                wear::push_out(&mut v, &tris, &under, 0.004, &out);
                let mut tris = tris;
                wear::thicken(&mut v, &mut tris, &mut Vec::new(), h.thick.max(b.thickness));
                wear::cap(&mut v, &mut tris);
                join(&mut parts, g, v, tris);
            }
            // gathered up: fixed to the head
            if let Some(k) = g.knot.filter(|k| !(hooded && matches!(k, grown::Knot::Ponytail | grown::Knot::Bun))) {
                let (v, tris) = grown::knot(t, k)?;
                let mv = moved(t, posed, joint(t, "Head")?);
                join(&mut parts, g, v.iter().map(|p| mv.point(*p)).collect(), tris);
            }
            // a hat made round the head, fixed to it
            if let Some(h) = g.hat {
                let (points, head_box) = if swap {
                    (head_rest.clone(), bounds(&head_rest))
                } else {
                    (shaped.iter().zip(&t.skin).filter(|(_, sk)| bone(sk) == "Head").map(|(p, _)| *p).collect(), t.head_box)
                };
                // (the neck and shoulders under it, at rest: no arms, which a T-pose holds out level)
                let below = (head_box.0[1] - 0.16, head_box.0[1]);
                let arms = ["upperarm", "lowerarm", "hand", "index", "middle", "ring", "pinky", "thumb"];
                let under: Vec<usize> = (0..t.skin.len())
                    .filter(|&k| { let (p, sk) = (shaped[k], &t.skin[k]); p[1] > below.0 && p[1] < below.1 && { let b = bone(sk); b != "Head" && !arms.iter().any(|a| b.starts_with(a)) } })
                    .collect();
                let body_pts: Vec<V3> = under.iter().map(|&k| shaped[k]).collect();
                let head = hats::Head::new(&points, head_box, hair).on(&body_pts);
                let (v, tris) = hats::make(h, &head, b.thickness);
                let mv = moved(t, posed, joint(t, "Head")?);
                // what comes down below the jaw onto the neck and shoulders moves with them, not
                // with the head (a bowed head would swing it off the chest)
                let jaw = head_box.0[1];
                let v: Vec<V3> = v.iter().map(|p| {
                    let on_head = mv.point(*p);
                    let w = { let u = ((jaw + 0.015 - p[1]) / 0.05).clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) };
                    if w == 0.0 || under.is_empty() {
                        return on_head;
                    }
                    // (how the body near it moves, averaged over a few cm: a single nearest
                    // point jumps from one to the next and would tear it)
                    let (mut sum, mut wt) = ([0.0; 3], 0.0);
                    for &k in &under {
                        let d = norm(sub(shaped[k], *p));
                        if d < 0.1 {
                            let g = (-(d / 0.035).powi(2)).exp();
                            sum = add(sum, scale(sub(posed_body[k], shaped[k]), g));
                            wt += g;
                        }
                    }
                    if wt < 1e-9 {
                        return on_head;
                    }
                    let on_body = add(*p, scale(sum, 1.0 / wt));
                    add(scale(on_head, 1.0 - w), scale(on_body, w))
                }).collect();
                join(&mut parts, g, v, tris);
            }
        }
    }

    // worn over all that: fitted to it
    let mut outs: Vec<Vec<V3>> = Vec::new();
    let first_worn = parts.len();
    let mut posed_collider = Collider::new(0.03);
    posed_collider.add(body, body_tris, &|_| true);
    for p in &parts {
        posed_collider.add(&p.positions, &p.triangles, &|_| true);
    }
    let mut order: Vec<&(Slot, String)> = b.wear.iter().collect();
    order.sort_by_key(|(s, _)| s.layer());
    let depth = b.thickness.max(0.003);
    for (slot, id) in order {
        let (slot, id) = (*slot, id.as_str());
        let (label, mut v, tris, sk) = match (slot, id) {
            (Slot::HandLeft | Slot::HandRight | Slot::HipLeft | Slot::HipRight | Slot::Head | Slot::Gloves, _) => continue,
            (s, id) if grown::find(s, id).is_some() => continue, // grown (above)
            (Slot::Top | Slot::Legs | Slot::Feet, _) => continue,
            (Slot::Back, "wings" | "bat_wings") => continue,
            (Slot::Back, "cape") => {
                let (v, tris, sk) = cape(t, &collider)?;
                ("Cape".to_string(), v, tris, sk)
            }
            (Slot::Belt, "belt") => {
                let (v, tris, sk) = belt(t, &collider, depth)?;
                ("Plain belt".to_string(), v, tris, sk)
            }
            _ => {
                let item = w.item(slot, id, female, family).ok_or_else(|| format!("no {} '{id}'", slot.label().to_lowercase()))?;
                if item.rig.is_none() || item.piece {
                    continue; // carried (below), or a piece (above)
                }
                let (v, mut sk, same) = on_body(t, w, item, &target)?;
                if !same {
                    arms_follow(t, &v, &mut sk);
                }
                let v = reshape_points(t, girth, &v, &sk);
                (item.label.clone(), v, item.triangles.clone(), sk)
            }
        };
        // out of what is under it: at rest, and again posed (the item's skin is not quite the
        // body's, so posing can bring the body through it); smoothed, and out again
        let (tris, sk) = (tris, sk);
        let out = outward(t, &t.rest, head_mid(&t.head_box), &v, &sk);
        wear::push_out(&mut v, &tris, &collider, clearance(slot), &out);
        collider.add(&v, &tris, &|_| true);
        let mut v = skin_points(t, &v, &sk, posed);
        let posed_head = moved(t, posed, joint(t, "Head")?).point(head_mid(&t.head_box));
        let out = outward(t, posed, posed_head, &v, &sk);
        wear::push_out(&mut v, &tris, &posed_collider, clearance(slot) * 0.75, &out);
        // (not a belt's straps: smoothing a thin strap crumples it, and pushed out it lies as it was cut)
        if slot != Slot::Belt {
            wear::smooth(&mut v, &tris, 6);
            wear::push_out(&mut v, &tris, &posed_collider, clearance(slot) * 0.75, &out);
        }
        // facing out from the body (some models come with their faces turned in): by a vote of
        // its vertices' normals against their way out from their bones
        let normals = wear::normals(&v, &tris);
        let vote: f64 = normals.iter().zip(&out).map(|(n, o)| crate::math::dot(*n, *o)).sum();
        let mut tris = tris;
        if vote < 0.0 {
            for tr in &mut tris {
                tr.swap(1, 2);
            }
        }
        posed_collider.add(&v, &tris, &|_| true);
        outs.push(out);
        parts.push(Part { slot, name: label, positions: v, triangles: tris, fitted: false });
    }
    // each worn item tucked under those worn over it
    for i in first_worn..parts.len() {
        let layer = parts[i].slot.layer();
        let (under, over) = parts.split_at_mut(i + 1);
        let covers: Vec<(&[V3], &[[u32; 3]])> = over.iter().filter(|p| p.slot.layer() > layer).map(|p| (p.positions.as_slice(), p.triangles.as_slice())).collect();
        let facing = wear::normals(&under[i].positions, &under[i].triangles);
        wear::tuck(&mut under[i].positions, &facing, &covers, 0.003);
    }
    for (p, out) in parts[first_worn..].iter_mut().zip(&outs) {
        if p.slot == Slot::Belt && p.name != "Plain belt" {
            // straps stay as thin as they were cut: what makes a figure of them gives them the
            // least wall all round their surface (thickened along their normals here, a low-poly
            // strap grows fins; a closed copy moved in would cut into what it is buckled over)
            continue;
        }
        if wear::rim(&p.triangles).is_empty() {
            // closed, but maybe a shell too thin to print: a copy of it with what faces
            // away from the body moved in by the least wall, kept with it (together they enclose
            // the thicker shell)
            wear::thicken_closed(&mut p.positions, &mut p.triangles, out, depth);
        } else {
            wear::thicken(&mut p.positions, &mut p.triangles, &mut Vec::new(), depth);
            wear::cap(&mut p.positions, &mut p.triangles);
        }
    }
    // carried: rigid, at the character's own size (k metres of it to the model's metre)
    for (slot, id) in &b.wear {
        let slot = *slot;
        let place: Option<(Mat4, bool)>;
        let (label, mut v, mut tris) = match slot {
            Slot::Back if matches!(id.as_str(), "wings" | "bat_wings") => {
                let (v, tris) = wings(id == "bat_wings", b.thickness.max(0.012));
                place = Some((back_frame(t, &collider, posed, 0.06)?, false));
                (if id == "wings" { "Feathered wings" } else { "Bat wings" }.to_string(), v, tris)
            }
            Slot::HandLeft | Slot::HandRight if shields::label(id).is_some() => {
                let (v, tris) = shields::make(id).ok_or("no shield")?;
                let mut f = hand_frame(t, posed, if slot == Slot::HandLeft { "l" } else { "r" })?;
                // on the outside of the fist, between it and what comes at it: if its face (the
                // frame's -X) would turn in toward the body, turned half round the fingers' way
                let (face, grip) = (scale([f.0[0], f.0[1], f.0[2]], -1.0), f.origin());
                let chest = posed[joint(t, "spine_02")?].origin();
                let away = [grip[0] - chest[0], 0.0, grip[2] - chest[2]];
                if crate::math::dot(face, away) < 0.0 {
                    f = f.mul(&Mat4([-1., 0., 0., 0., 0., -1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]));
                }
                place = Some((f, false));
                (shields::label(id).unwrap_or_default().to_string(), v.iter().map(|p| scale(*p, 1.0 / k)).collect(), tris)
            }
            Slot::HandLeft | Slot::HandRight if blades::label(id).is_some() => {
                let (v, tris) = blades::make(id, depth * k).ok_or("no blade")?;
                place = Some((hand_frame(t, posed, if slot == Slot::HandLeft { "l" } else { "r" })?, false));
                (blades::label(id).unwrap_or_default().to_string(), v.iter().map(|p| scale(*p, 1.0 / k)).collect(), tris)
            }
            Slot::HandLeft | Slot::HandRight | Slot::HipLeft | Slot::HipRight | Slot::Back if !matches!(id.as_str(), "cape") => {
                // a blade at the hip: the one held in the hand (see [`blades`]), hung point down
                // from the top of its inner side, the flat of it outward
                let (name, mut v, mut tris) = match blades::label(id).filter(|_| matches!(slot, Slot::HipLeft | Slot::HipRight)) {
                    Some(label) => {
                        let (v, tris) = blades::make(id, depth * k).ok_or("no blade")?;
                        let v: Vec<V3> = v.iter().map(|p| [-p[0], -p[1], p[2]]).collect();
                        let (lo, hi) = bounds(&v);
                        let o = [lo[0], hi[1], (lo[2] + hi[2]) / 2.0];
                        (label.to_string(), v.iter().map(|p| scale(sub(*p, o), 1.0 / k)).collect::<Vec<V3>>(), tris)
                    }
                    None => {
                        let item = w.item(slot, id, female, family).ok_or_else(|| format!("no {} item '{id}'", slot.label().to_lowercase()))?;
                        if item.rig.is_some() {
                            continue; // a worn back item (done above)
                        }
                        (item.label.clone(), item.positions.iter().map(|p| scale(*p, 1.0 / k)).collect(), item.triangles.clone())
                    }
                };
                if matches!(slot, Slot::HipLeft | Slot::HipRight) {
                    if matches!(id.as_str(), "pistol" | "revolver") {
                        holster(&mut v, &mut tris, 0.004 / k);
                    }
                    // a long blade hangs tilted back, as from a scabbard's frog
                    let (lo, hi) = bounds(&v);
                    if (hi[1] - lo[1]) * k > 0.35 {
                        let r = Mat4::rotation([1.0, 0.0, 0.0], 25f64.to_radians());
                        v.iter_mut().for_each(|p| *p = r.point(*p));
                    }
                }
                place = Some(match slot {
                    Slot::HandLeft | Slot::HandRight => (hand_frame(t, posed, if slot == Slot::HandLeft { "l" } else { "r" })?, false),
                    Slot::HipLeft => (hip_frame(t, &collider, posed, 1.0, &v)?, false),
                    Slot::HipRight => (hip_frame(t, &collider, posed, -1.0, &v)?, true),
                    _ => (back_frame(t, &collider, posed, 0.0)?, false),
                });
                (name, v, tris)
            }
            _ => continue,
        };
        // an open prop (a gun's open details) made solid like the clothes
        wear::thicken(&mut v, &mut tris, &mut Vec::new(), depth * 0.5);
        wear::cap(&mut v, &mut tris);
        let Some((m, mirror)) = place else { continue };
        if mirror {
            for p in &mut v {
                p[0] = -p[0];
            }
            for tr in &mut tris {
                tr.swap(1, 2);
            }
        }
        let positions = v.iter().map(|p| m.point(*p)).collect();
        parts.push(Part { slot, name: label, positions, triangles: tris, fitted: false });
    }
    Ok(parts)
}

/// A piece of grown hair or a beard (what hangs from the head, what is gathered on it) put in
/// with the scalp's or jaw's shell it starts in, as one part: they overlap, so they are made one
/// solid together.
fn join(parts: &mut Vec<Part>, g: &grown::Garment, v: Vec<V3>, tris: Vec<[u32; 3]>) {
    match parts.iter_mut().rev().find(|p| p.slot == g.slot && p.name == g.label) {
        Some(p) => {
            let at = p.positions.len() as u32;
            p.positions.extend(v);
            p.triangles.extend(tris.into_iter().map(|tr| tr.map(|i| i + at)));
        }
        None => parts.push(Part { slot: g.slot, name: g.label.to_string(), positions: v, triangles: tris, fitted: true }),
    }
}

/// Each point's way out from the bone it hangs on most (square out from the line of the bone's
/// segment, joint to next joint; from the middle of the head for the head), with the joints at
/// `world`.
fn outward(t: &Template, world: &[Mat4], head_mid: V3, v: &[V3], skin: &[[(u16, f64); 4]]) -> Vec<V3> {
    let segs: Vec<(V3, V3)> = t.names.iter().enumerate().map(|(j, n)| {
        let a = world[j].origin();
        if n == "Head" {
            return (head_mid, head_mid);
        }
        let b = wear::segment_end(n).and_then(|e| t.names.iter().position(|x| *x == e)).map_or(a, |e| world[e].origin());
        (a, b)
    }).collect();
    v.iter().zip(skin).map(|(p, sk)| {
        let j = sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize;
        let (a, b) = segs[j];
        let ab = sub(b, a);
        let l2 = crate::math::dot(ab, ab);
        // square out from the bone's line, not toward its ends (a collar skinned to the upper
        // spine, above the neck joint, goes out sideways, not up into the head)
        let s = if l2 > 1e-12 { crate::math::dot(sub(*p, a), ab) / l2 } else { 0.0 };
        let d = sub(*p, add(a, scale(ab, s)));
        if norm(d) > 1e-6 { scale(d, 1.0 / norm(d)) } else { [0.0; 3] }
    }).collect()
}

/// What lies out along an arm in the rest pose (a T-pose: at chest height, only the arms reach
/// out past the shoulders) skinned to that arm: a pauldron or a wide sleeve some items skin to the shoulder or
/// the spine would otherwise stay out level when the arms come down.
fn arms_follow(t: &Template, v: &[V3], skin: &mut [[(u16, f64); 4]]) {
    let at = |n: &str| t.names.iter().position(|x| x == n);
    // only at chest height and up: below, wide hips and skirts reach out as far
    let chest = at("spine_02").map_or(f64::MAX, |j| t.rest[j].origin()[1]);
    for side in ["l", "r"] {
        let (Some(up), Some(low)) = (at(&format!("upperarm_{side}")), at(&format!("lowerarm_{side}"))) else { continue };
        let (ux, lx) = (t.rest[up].origin()[0].abs(), t.rest[low].origin()[0].abs());
        let sign = t.rest[up].origin()[0].signum();
        for (p, sk) in v.iter().zip(skin.iter_mut()) {
            let x = p[0] * sign;
            if x <= ux + 0.02 || p[1] < chest {
                continue;
            }
            let dominant = t.names[sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize].as_str();
            let on_arm = ["upperarm", "lowerarm", "hand", "index", "middle", "ring", "pinky", "thumb"].iter().any(|n| dominant.starts_with(n));
            if !on_arm {
                *sk = [((if x < lx { up } else { low }) as u16, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
            }
        }
    }
}

/// The vertices `tris` use (with their skin), and `tris` renumbered to them.
#[allow(clippy::type_complexity)]
fn submesh(v: &[V3], sk: &[[(u16, f64); 4]], tris: &[[u32; 3]]) -> (Vec<V3>, Vec<[u32; 3]>, Vec<[(u16, f64); 4]>) {
    let mut new = vec![u32::MAX; v.len()];
    let (mut ov, mut os) = (Vec::new(), Vec::new());
    let ot = tris.iter().map(|tr| tr.map(|i| {
        if new[i as usize] == u32::MAX {
            new[i as usize] = ov.len() as u32;
            ov.push(v[i as usize]);
            os.push(sk[i as usize]);
        }
        new[i as usize]
    })).collect();
    (ov, ot, os)
}

/// The parts of the body pieces of an outfit cover taken off it (its triangles whose corners all
/// hang on those bones most), and the holes closed: the pieces are what shows there.
pub(crate) fn uncover(t: &Template, body: &mut Vec<V3>, tris: &mut Vec<[u32; 3]>, bones: &[&str]) {
    let gone = |i: u32| -> bool {
        let Some(sk) = t.skin.get(i as usize) else { return false };
        let j = sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0) as usize;
        bones.contains(&crate::base_name(&t.names[j]))
    };
    *tris = tris.iter()
        .map(|tr| tr.map(|i| t.same.get(i as usize).copied().unwrap_or(i)))
        .filter(|tr| !tr.iter().all(|&i| gone(i)))
        .collect();
    wear::cap(body, tris);
}

/// The body's own head taken off: the triangles mostly skinned to the head, and the hole capped.
fn behead(t: &Template, body: &mut Vec<V3>, tris: &mut Vec<[u32; 3]>) {
    // as one surface: the copies of a vertex along texture seams as the first of them
    *tris = tris.iter()
        .map(|tr| tr.map(|i| t.same.get(i as usize).copied().unwrap_or(i)))
        .filter(|tr| tr.iter().map(|&i| head_weight(t, &t.skin[i as usize])).sum::<f64>() / 3.0 < 0.5)
        .collect();
    wear::cap(body, tris);
}

/// A head scan fitted in place of the body's head (rest pose): see [`HeadSwap::Scan`].
#[allow(clippy::type_complexity)]
fn scan_head(t: &Template, positions: &[V3], triangles: &[[u32; 3]], size: f64, turn: f64, tilt: f64, lift: f64)
             -> Result<(Vec<V3>, Vec<[u32; 3]>, Vec<[(u16, f64); 4]>), String> {
    if positions.is_empty() || triangles.is_empty() {
        return Err("the head scan has no surface".into());
    }
    // nodded about the left-right axis (the face toward +Z goes down for a positive tilt), then turned
    let r = Mat4::rotation([0.0, 1.0, 0.0], turn.to_radians()).mul(&Mat4::rotation([1.0, 0.0, 0.0], tilt.to_radians()));
    let v: Vec<V3> = positions.iter().map(|p| r.point(*p)).collect();
    let (lo, hi) = bounds(&v);
    let height = hi[1] - lo[1];
    // the head's width: the widest it is from the crown down to where it narrows into a neck (a
    // bust scan widens again into shoulders below that)
    let slabs = 50;
    let mut widest: f64 = 0.0;
    let mut narrowed = false;
    let mut neck_y = lo[1];
    for i in 0..slabs {
        let y1 = hi[1] - height * i as f64 / slabs as f64;
        let y0 = y1 - height / slabs as f64;
        let xs: Vec<f64> = v.iter().filter(|p| p[1] >= y0 && p[1] <= y1).map(|p| p[0]).collect();
        if xs.is_empty() {
            continue;
        }
        let w = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
        if narrowed && w > widest * 1.15 {
            neck_y = y1;
            break;
        }
        if w < widest * 0.8 {
            narrowed = true;
        }
        widest = widest.max(w);
    }
    if widest <= 0.0 {
        return Err("the head scan is flat".into());
    }
    let head = &t.head_box;
    let s = (head.1[0] - head.0[0]) * size / widest;
    // the middle of the head (above the neck), over the middle of the body's head
    let top: Vec<&V3> = v.iter().filter(|p| p[1] >= neck_y.max(hi[1] - 1.3 * widest)).collect();
    let (tl, th) = bounds_of(top.iter().copied());
    let mid = [(tl[0] + th[0]) / 2.0, hi[1], (tl[2] + th[2]) / 2.0];
    let to = [(head.0[0] + head.1[0]) / 2.0, head.1[1] + lift, (head.0[2] + head.1[2]) / 2.0];
    let mut v: Vec<V3> = v.iter().map(|p| add(to, scale(sub(*p, mid), s))).collect();
    // cut at the middle of the neck
    let neck = t.rest[joint(t, "neck_01")?].origin()[1];
    let head_j = t.rest[joint(t, "Head")?].origin()[1];
    let cut = neck + (head_j - neck) * 0.3;
    let mut tris: Vec<[u32; 3]> = triangles.iter().filter(|tr| tr.iter().all(|&i| (i as usize) < v.len() && v[i as usize][1] >= cut)).copied().collect();
    if tris.is_empty() {
        return Err("nothing of the head scan is above the neck".into());
    }
    compact(&mut v, &mut tris);
    let (hn, nn) = (joint(t, "Head")? as u16, joint(t, "neck_01")? as u16);
    let sk = v.iter().map(|p| {
        let a = ((p[1] - neck) / (head_j - neck).max(1e-6)).clamp(0.0, 1.0);
        [(hn, a), (nn, 1.0 - a), (0, 0.0), (0, 0.0)]
    }).collect();
    Ok((v, tris, sk))
}

fn head_mid(b: &(V3, V3)) -> V3 {
    scale(add(b.0, b.1), 0.5)
}

fn bounds(v: &[V3]) -> (V3, V3) {
    bounds_of(v.iter())
}

fn bounds_of<'a>(v: impl Iterator<Item = &'a V3>) -> (V3, V3) {
    let mut b = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in v {
        for k in 0..3 {
            b.0[k] = b.0[k].min(p[k]);
            b.1[k] = b.1[k].max(p[k]);
        }
    }
    b
}

/// Vertices no triangle uses dropped.
fn compact(v: &mut Vec<V3>, tris: &mut [[u32; 3]]) {
    let mut new = vec![u32::MAX; v.len()];
    let mut out = Vec::new();
    for tr in tris.iter_mut() {
        for i in tr.iter_mut() {
            if new[*i as usize] == u32::MAX {
                new[*i as usize] = out.len() as u32;
                out.push(v[*i as usize]);
            }
            *i = new[*i as usize];
        }
    }
    *v = out;
}

/// Where a held item goes: its grip in the fist, +Y out past the thumb, +Z the way the fingers point.
fn hand_frame(t: &Template, posed: &[Mat4], side: &str) -> Result<Mat4, String> {
    let h = hand(t, posed, side).ok_or("the body has no hands")?;
    let grip = add(add(h.wrist, scale(h.fingers, 0.62 * h.length)), scale(h.palm, 0.32 * h.length));
    Ok(frame(cross(h.across, h.fingers), h.across, h.fingers, grip))
}

fn frame(x: V3, y: V3, z: V3, o: V3) -> Mat4 {
    Mat4([x[0], x[1], x[2], 0., y[0], y[1], y[2], 0., z[0], z[1], z[2], 0., o[0], o[1], o[2], 1.])
}

/// The move of joint `j` from rest to posed.
fn moved(t: &Template, posed: &[Mat4], j: usize) -> Mat4 {
    posed[j].mul(&t.rest[j].inverse())
}

/// Where a hip item hangs (`side` 1 left, -1 right), moving with the pelvis: from the belt line,
/// against the outside of whatever is there (belt, trousers, hip). Its inner side is pressed a
/// third of its depth into that, so it is fixed to it, not hanging in the air off the belt's
/// edge; and where the hip falls away below the belt it is brought in to meet it.
fn hip_frame(t: &Template, c: &Collider, posed: &[Mat4], side: f64, item: &[V3]) -> Result<Mat4, String> {
    let p = joint(t, "pelvis")?;
    let o = t.rest[p].origin();
    let y = o[1] + 0.03;
    let (lo, hi) = bounds(item);
    let depth = hi[0] - lo[0];
    let drop = (hi[1] - lo[1]).min(0.12);
    // the outside of the figure over the item's top part, at its narrowest there
    let outer = |yy: f64| c.points.iter().filter(|q| (q[1] - yy).abs() < 0.02 && (q[2] - o[2]).abs() < 0.07 && q[0] * side > 0.0)
        .map(|q| q[0] * side).fold(f64::MIN, f64::max);
    let x = [y, y - drop * 0.5, y - drop].iter().map(|&yy| outer(yy)).filter(|x| *x > 0.05).fold(f64::MAX, f64::min);
    let x = if x == f64::MAX { 0.15 } else { x };
    let at = [(x - depth / 3.0) * side, y, o[2]];
    Ok(moved(t, posed, p).mul(&Mat4::translation(at)))
}

/// Where a back item goes: on the back between the shoulder blades, `up` above it, moving with
/// the upper spine.
fn back_frame(t: &Template, c: &Collider, posed: &[Mat4], up: f64) -> Result<Mat4, String> {
    let j = joint(t, "spine_03")?;
    let o = t.rest[j].origin();
    let y = o[1] + 0.02 + up;
    let z = c.points.iter().filter(|q| q[0].abs() < 0.06 && (q[1] - y).abs() < 0.04 && q[2] < o[2])
        .map(|q| q[2]).fold(o[2] - 0.08, f64::min);
    Ok(moved(t, posed, j).mul(&Mat4::translation([0.0, y, z - 0.004])))
}

/// A holster round the barrel of a pistol hung muzzle down: a box over its lower two thirds.
fn holster(v: &mut Vec<V3>, tris: &mut Vec<[u32; 3]>, gap: f64) {
    let (lo, hi) = bounds(v);
    let top = lo[1] + (hi[1] - lo[1]) * 0.62;
    let inside: Vec<&V3> = v.iter().filter(|p| p[1] <= top).collect();
    let (l, h) = bounds_of(inside.into_iter());
    let (bv, bt) = wear::cuboid([l[0].max(0.0), l[1] - gap, l[2] - gap], [h[0] + gap, top, h[2] + gap]);
    let at = v.len() as u32;
    v.extend(bv);
    tris.extend(bt.into_iter().map(|tr| tr.map(|i| i + at)));
}

/// A cape hanging from the shoulders down the back to the calves (rest pose), skinned to the
/// back above the hips and to the pelvis below.
#[allow(clippy::type_complexity)]
fn cape(t: &Template, c: &Collider) -> Result<(Vec<V3>, Vec<[u32; 3]>, Vec<[(u16, f64); 4]>), String> {
    let at = |n: &str| -> Result<V3, String> { Ok(t.rest[joint(t, n)?].origin()) };
    let (neck, pelvis, calf, foot, arm) = (at("neck_01")?, at("pelvis")?, at("calf_l")?, at("foot_l")?, at("upperarm_l")?);
    let top = neck[1] - 0.02;
    let bottom = calf[1] + (foot[1] - calf[1]) * 0.45;
    let w_top = arm[0].abs() * 1.6;
    let w_bottom = w_top * 1.7;
    let (cols, rows) = (17usize, 26usize);
    let mut v = Vec::new();
    let mut last = vec![f64::MAX; cols];
    for r in 0..rows {
        let f = r as f64 / (rows - 1) as f64;
        let y = top + (bottom - top) * f;
        let w = w_top + (w_bottom - w_top) * f.sqrt();
        for (ci, l) in last.iter_mut().enumerate() {
            let u = ci as f64 / (cols - 1) as f64 * 2.0 - 1.0;
            let x = u * w / 2.0;
            let behind = c.near([x, y, pelvis[2] - 0.15], 0.25).into_iter()
                .filter(|&i| (c.points[i][0] - x).abs() < 0.05 && (c.points[i][1] - y).abs() < 0.05 && c.points[i][2] < pelvis[2] + 0.05)
                .map(|i| c.points[i][2]).fold(f64::MAX, f64::min);
            // hangs straight down from what it last lay on; round at the shoulders
            let mut z = if behind < f64::MAX { behind - 0.012 } else { *l };
            z = z.min(*l);
            if *l == f64::MAX && z == f64::MAX {
                z = pelvis[2] - 0.15;
            }
            *l = z;
            let drop = (1.0 - u * u) * 0.02 * f;
            v.push([x, y, z - drop]);
        }
    }
    let mut tris = Vec::new();
    for r in 0..rows - 1 {
        for ci in 0..cols - 1 {
            let a = (r * cols + ci) as u32;
            let (b, cc, d) = (a + 1, a + cols as u32, a + cols as u32 + 1);
            // facing out of the back (-Z)
            tris.push([a, cc, b]);
            tris.push([b, cc, d]);
        }
    }
    let ids = ["spine_03", "spine_02", "spine_01", "pelvis"].map(|n| joint(t, n).map(|j| j as u16));
    let [s3, s2, s1, pv] = [ids[0].clone()?, ids[1].clone()?, ids[2].clone()?, ids[3].clone()?];
    let at_y = |n: &str| t.rest[joint(t, n).unwrap()].origin()[1];
    let (y3, y2, y1, yp) = (at_y("spine_03"), at_y("spine_02"), at_y("spine_01"), pelvis[1]);
    let sk = v.iter().map(|p| {
        let y = p[1];
        let blend = |hi: (u16, f64), lo: (u16, f64)| {
            let a = ((y - lo.1) / (hi.1 - lo.1)).clamp(0.0, 1.0);
            [(hi.0, a), (lo.0, 1.0 - a), (0, 0.0), (0, 0.0)]
        };
        if y >= y3 { [(s3, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)] }
        else if y >= y2 { blend((s3, y3), (s2, y2)) }
        else if y >= y1 { blend((s2, y2), (s1, y1)) }
        else if y >= yp { blend((s1, y1), (pv, yp)) }
        else { [(pv, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)] }
    }).collect();
    Ok((v, tris, sk))
}

/// A plain belt round the hips at the top of the pelvis, over whatever is worn there, with a
/// buckle in front; skinned to the pelvis.
#[allow(clippy::type_complexity)]
fn belt(t: &Template, c: &Collider, depth: f64) -> Result<(Vec<V3>, Vec<[u32; 3]>, Vec<[(u16, f64); 4]>), String> {
    let pv = joint(t, "pelvis")?;
    let o = t.rest[pv].origin();
    let y = o[1] + 0.035;
    let h = 0.045;
    let n = 48;
    let thick = depth.max(0.006);
    let band: Vec<V3> = c.points.iter().filter(|q| (q[1] - y).abs() < h / 2.0 + 0.01).copied().collect();
    let mut radius = vec![0.0f64; n];
    for (i, r) in radius.iter_mut().enumerate() {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        let d = [a.sin(), 0.0, a.cos()];
        for q in &band {
            let rel = [q[0] - o[0], 0.0, q[2] - o[2]];
            let along = rel[0] * d[0] + rel[2] * d[2];
            let off = norm(sub(rel, scale(d, along)));
            if along > 0.0 && off < 0.025 {
                *r = r.max(along);
            }
        }
    }
    let mean = radius.iter().sum::<f64>() / n as f64;
    for r in &mut radius {
        if *r <= 0.0 {
            *r = mean.max(0.1);
        }
        *r += 0.004;
    }
    let mut v = Vec::new();
    for (i, r) in radius.iter().enumerate() {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        let d = [a.sin(), 0.0, a.cos()];
        for (rr, yy) in [(r + thick, y + h / 2.0), (r + thick, y - h / 2.0), (r - 0.01, y - h / 2.0), (r - 0.01, y + h / 2.0)] {
            v.push([o[0] + d[0] * rr, yy, o[2] + d[2] * rr]);
        }
    }
    let mut tris = Vec::new();
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        for k in 0..4u32 {
            let k2 = (k + 1) % 4;
            let (a, b, c2, d) = (i * 4 + k, i * 4 + k2, j * 4 + k, j * 4 + k2);
            tris.push([a, b, d]);
            tris.push([a, d, c2]);
        }
    }
    // a buckle in front
    let front = radius[0] + thick;
    let (bv, bt) = wear::cuboid([o[0] - 0.035, y - h / 2.0 - 0.008, o[2] + front - 0.01], [o[0] + 0.035, y + h / 2.0 + 0.008, o[2] + front + thick * 0.8 + 0.004]);
    let at = v.len() as u32;
    v.extend(bv);
    tris.extend(bt.into_iter().map(|tr| tr.map(|i| i + at)));
    let sk = vec![[(pv as u16, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; v.len()];
    Ok((v, tris, sk))
}

/// A pair of wings in the frame of the back (see `back_frame`): each a flat outline made a slab,
/// rooted at a shoulder blade, swept back and up.
fn wings(bat: bool, depth: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let mut outline: Vec<[f64; 2]> = if bat {
        vec![[0.0, 0.06], [0.3, 0.32], [0.62, 0.52], [0.95, 0.6], [0.88, 0.38], [0.82, 0.1], [0.7, -0.22], [0.6, -0.02], [0.5, -0.32], [0.38, -0.06], [0.26, -0.38], [0.14, -0.1], [0.04, -0.12]]
    } else {
        // the leading edge out to the tip, then feathers back along the trailing edge
        let mut o = vec![[0.0, 0.08], [0.25, 0.34], [0.55, 0.55], [0.92, 0.66], [1.0, 0.6]];
        let feathers = 9;
        for i in 0..feathers {
            let f = i as f64 / (feathers - 1) as f64;
            // feather tips sweep from beyond the tip down toward the root
            let tip = [1.0 - 0.85 * f, 0.5 - 1.05 * f.powf(0.8)];
            let notch = [tip[0] - 0.02, tip[1] + 0.09];
            o.push(tip);
            if i + 1 < feathers {
                o.push(notch);
            }
        }
        o.push([0.05, -0.2]);
        o
    };
    let area: f64 = (0..outline.len()).map(|i| {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum();
    if area < 0.0 {
        outline.reverse();
    }
    let (one, tris) = wear::slab(&outline, depth);
    let mut v = Vec::new();
    let mut t = Vec::new();
    for side in [1.0, -1.0] {
        // swept back 30 degrees and raised 15 at the root, 6 cm out from the spine, 0.85 m span
        let sweep = Mat4::rotation([0.0, 1.0, 0.0], side * 30f64.to_radians());
        let raise = Mat4::rotation([0.0, 0.0, 1.0], side * 15f64.to_radians());
        let m = Mat4::translation([side * 0.06, 0.0, -0.03]).mul(&sweep).mul(&raise).mul(&Mat4::scaling(0.85));
        let at = v.len() as u32;
        v.extend(one.iter().map(|p| m.point([p[0] * side, p[1], p[2]])));
        t.extend(tris.iter().map(|tr| if side > 0.0 { tr.map(|i| i + at) } else { [tr[0] + at, tr[2] + at, tr[1] + at] }));
    }
    (v, t)
}
