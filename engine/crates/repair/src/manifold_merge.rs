//! Merging overlapping shells with Manifold (see the vendored `manifold` crate): each shell (with
//! the cavities inside it) is read as a Manifold solid, and all are unioned. Manifold breaks every
//! tie one consistent way, so shells that touch, rest flush on each other or share faces merge
//! cleanly into one closed manifold solid instead of leaving edges shared by four faces or walls
//! with no thickness. It needs each shell free of self-crossings: a shell that crosses itself is
//! left to the exact arrangement (stage 8's other path).

use manifold::manifold::Manifold;
use manifold::types::{Error, MeshGLP, OpType};

use crate::{P3, Tri};

/// The union of the pieces of `v`/`f` with the number of pieces joined, or None when it cannot be
/// done this way: a piece is not a closed, consistently wound shell (by position), crosses
/// itself, or Manifold will not read it. Each piece is used as it is, nothing welded or moved.
pub fn merge(v: &[P3], f: &[Tri], progress: &mut dyn FnMut(f64)) -> Option<(Vec<P3>, Vec<Tri>, usize)> {
    // as indexed (copies of a point kept apart where surfaces only touch stay apart), else with
    // points at the same place as one (files repeat them)
    merge_as(v, f, false, progress).or_else(|| merge_as(v, f, true, progress))
}

fn merge_as(v: &[P3], f: &[Tri], weld: bool, progress: &mut dyn FnMut(f64)) -> Option<(Vec<P3>, Vec<Tri>, usize)> {
    if !weld {
        return union_of(v, f, progress);
    }
    let mut ids: fixedhash::HashMap<[u64; 3], u32> = fixedhash::HashMap::default();
    let mut wv: Vec<P3> = Vec::new();
    let remap: Vec<u32> = v.iter().map(|p| {
        let key = p.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
        *ids.entry(key).or_insert_with(|| { wv.push(*p); (wv.len() - 1) as u32 })
    }).collect();
    let wf: Vec<Tri> = f.iter().map(|t| t.map(|i| remap[i as usize])).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    // where welding joined surfaces that only touch (a pinch: an edge with four faces, a point
    // with two fans), each side gets its own copy again (stage 3; nothing moves)
    let (mf, orig, _) = crate::topology::make_manifold(&wv, &wf);
    let mv: Vec<P3> = orig.iter().map(|&i| wv[i as usize]).collect();
    union_of(&mv, &mf, progress)
}

fn union_of(v: &[P3], f: &[Tri], progress: &mut dyn FnMut(f64)) -> Option<(Vec<P3>, Vec<Tri>, usize)> {
    let sh = crate::topology::shells(v, f);
    let n = sh.volume.len();
    if n < 2 && sh.closed.iter().all(|&c| c) {
        return None;   // one piece: nothing to join here
    }
    // (and an inside-out piece that is not a cavity in another: stage 6 turns it the right way)
    if (0..n).any(|s| !sh.closed[s] || !sh.consistent[s] || sh.volume[s].abs() == 0.0 || (sh.volume[s] < 0.0 && sh.container[s] < 0)) {
        return None;
    }
    // each shell's group: a solid is its own; a cavity goes with the solid it lies in
    let group: Vec<usize> = (0..n)
        .map(|s| if sh.volume[s] < 0.0 && sh.container[s] >= 0 { sh.container[s] as usize } else { s })
        .collect();
    let mut faces_of: Vec<Vec<Tri>> = vec![Vec::new(); n];
    for (i, t) in f.iter().enumerate() {
        let s = sh.comp[i] as usize;
        if sh.debris[s] {
            continue;
        }
        faces_of[group[s]].push(*t);
    }
    let tol = 1e-6 * crate::diagonal(v);
    let mut solids = Vec::new();
    let pieces: Vec<&Vec<Tri>> = faces_of.iter().filter(|t| !t.is_empty()).collect();
    let total = pieces.len().max(1) as f64;
    for (k, tris) in pieces.into_iter().enumerate() {
        // (checking each piece is most of the time: 0-80%)
        progress(0.8 * k as f64 / total);
        // a shell that crosses itself: Manifold cannot read it truly
        let mut ids: fixedhash::HashMap<u32, u32> = fixedhash::HashMap::default();
        let mut pts: Vec<P3> = Vec::new();
        let local: Vec<Tri> = tris.iter().map(|t| t.map(|i| *ids.entry(i).or_insert_with(|| { pts.push(v[i as usize]); (pts.len() - 1) as u32 }))).collect();
        if check::tritri::pairs(&pts, &local, None).iter().any(|&(_, _, c)| c == check::tritri::Contact::Cross) {
            return None;
        }
        let mesh = MeshGLP::<f64, u32> {
            num_prop: 3,
            vert_properties: pts.iter().flatten().copied().collect(),
            tri_verts: local.iter().flatten().copied().collect(),
            ..Default::default()
        };
        let m = Manifold::from_mesh_glp(&mesh);
        if m.status() != Error::NoError {
            return None;
        }
        solids.push(m.set_tolerance(tol));
    }
    if solids.is_empty() {
        return None;
    }
    progress(0.8);
    let solids_n = solids.len();
    let all = if solids.len() == 1 { solids.pop().unwrap() } else { Manifold::batch_boolean(&solids, OpType::Add) };
    if all.status() != Error::NoError || all.is_empty() {
        return None;
    }
    let g = all.get_mesh_glp::<f64, u32>(-1);
    let k = g.num_prop as usize;
    let out_v: Vec<P3> = g.vert_properties.chunks(k).map(|c| [c[0], c[1], c[2]]).collect();
    let out_f: Vec<Tri> = g.tri_verts.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    // pieces that became one (pieces only near each other stay apart; cavities are not pieces)
    let solid_shells = crate::topology::shells(&out_v, &out_f).volume.iter().filter(|&&x| x > 0.0).count();
    let joined = solids_n.saturating_sub(solid_shells);
    Some((out_v, out_f, joined))
}

