//! Mesh repair, stages 1-8 (see `topology` for 1-7):
//!  1. weld vertices closer than a tolerance
//!  2. drop degenerate and duplicate triangles
//!  3. resolve non-manifold geometry: faces stay glued only along edges where two of them can be
//!     paired (extra faces on an edge are paired by angle around it, or detached), then every
//!     vertex is split into one copy per fan of faces around it
//!  4. make each shell's winding consistent, keeping the direction most of its faces had
//!  5. fill holes with a minimum-weight triangulation (a centroid fan for very large holes)
//!  6. turn closed shells outward; a nested shell keeps its orientation relative to the shell
//!     around it, so cavities stay cavities
//!  7. drop zero-volume debris such as detached fins and internal sheets
//! Pieces that are each a clean solid already (overlapping, touching or flush with each other) are
//! instead unioned by Manifold at once (`manifold_merge`), with nothing welded or moved first.
//!  8. remove needles, then resolve overlapping and self-crossing shells exactly (the `arrange`
//!     crate) and re-run 1-7 on the result; a result that does not validate is not used, and
//!     the merge is logged as abandoned
//!
//! An abandoned merge is tried again welding coarser (by default up to a ten-thousandth of the
//! model's size; see [`Settings`]): leftovers of earlier booleans on nearly coincident walls
//! are slivers a hair thick that the exact merge resolves into edges shared by four faces, and
//! welding those slivers shut first lets it through.
//! Failing that, faces of layers lying on each other a hair apart are moved onto one plane each
//! (`layers`) and it is tried again.

pub mod layers;
pub mod manifold_merge;
pub mod topology;

#[cfg(test)]
mod tests;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

use topology::{cross, dot, norm, sub};

pub const NEEDLE_REL: f64 = 1e-6; // a face this thin, relative to its longest edge, has no area to speak of

macro_rules! log_fields {
    ($($f:ident),*) => {
        /// What the repair did, counted.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Log { $(pub $f: usize),* }
        impl Log {
            pub const FIELDS: &[&str] = &[$(stringify!($f)),*];
            pub fn values(&self) -> Vec<(&'static str, usize)> { vec![$((stringify!($f), self.$f)),*] }
            pub fn add(&mut self, o: &Log) { $(self.$f += o.$f;)* }
        }
    };
}
log_fields!(
    welded_vertices, degenerate_removed, duplicates_removed, nonmanifold_edges_resolved, vertices_split,
    faces_flipped, holes_filled, triangles_added, holes_left_open, shells_turned_outward, debris_shells_removed,
    intersecting_pairs_resolved, triangles_split_at_intersections, interior_patches_removed, merges_abandoned,
    needles_removed, overlapping_shells_joined, retries_with_coarser_weld, close_layers_flattened
);

/// The length of the bounding box's diagonal (1 for none).
pub fn diagonal(v: &[P3]) -> f64 {
    if v.is_empty() {
        return 1.0;
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let d = norm(sub(hi, lo));
    if d == 0.0 { 1.0 } else { d }
}

/// Only the vertices the faces use, in their order.
pub fn compact(v: &[P3], f: &[Tri]) -> (Vec<P3>, Vec<Tri>) {
    let used = topology::unique(f.iter().flatten().copied());
    let mut remap = vec![u32::MAX; v.len()];
    for (k, &u) in used.iter().enumerate() {
        remap[u as usize] = k as u32;
    }
    (used.iter().map(|&u| v[u as usize]).collect(), f.iter().map(|t| t.map(|i| remap[i as usize])).collect())
}

pub fn signed_volume(v: &[P3], f: &[Tri]) -> f64 {
    f.iter().map(|t| dot(v[t[0] as usize], cross(v[t[1] as usize], v[t[2] as usize]))).sum::<f64>() / 6.0
}

fn twice_area(t: [P3; 3]) -> f64 {
    norm(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

fn longest(t: [P3; 3]) -> (usize, f64) {
    let mut best = (0, norm(sub(t[0], t[1])));
    for s in 1..3 {
        let l = norm(sub(t[s], t[(s + 1) % 3]));
        if l > best.1 {
            best = (s, l);
        }
    }
    best
}

fn thin(area: f64, long: f64) -> bool {
    area <= NEEDLE_REL * long * long
}

/// `f` without needles: faces p, q, r with r on the edge p-q, which exporters use to close a
/// T-junction. A needle has no plane, so cuts cannot be placed on it. Splitting the face across
/// p-q at r takes over its job, in the same number of triangles, and the surface does not change.
pub fn remove_needles(v: &[P3], f: &[Tri]) -> (Vec<Tri>, usize) {
    let mut f = f.to_vec();
    let mut removed = 0;
    loop {
        let tri = |t: &Tri| t.map(|i| v[i as usize]);
        let edge: Vec<(usize, f64)> = f.iter().map(|t| longest(tri(t))).collect();
        let needles: Vec<usize> = (0..f.len()).filter(|&i| thin(twice_area(tri(&f[i])), edge[i].1)).collect();
        if needles.is_empty() {
            return (f, removed);
        }
        let mut owner: fixedhash::HashMap<(u32, u32), usize> = fixedhash::HashMap::default();
        for (i, t) in f.iter().enumerate() {
            for k in 0..3 {
                owner.insert((t[k], t[(k + 1) % 3]), i);
            }
        }
        let mut touched = fixedhash::HashSet::default();
        let before = removed;
        for fi in needles {
            let s = edge[fi].0;
            let (p, q, r) = (f[fi][s], f[fi][(s + 1) % 3], f[fi][(s + 2) % 3]);
            let Some(&g) = owner.get(&(q, p)) else { continue };
            if touched.contains(&fi) || touched.contains(&g) {
                continue;
            }
            let Some(&x) = f[g].iter().find(|&&w| w != p && w != q) else { continue };
            if x == r || owner.contains_key(&(r, x)) || owner.contains_key(&(x, r)) {
                continue; // the split would pile a third face onto an edge: leave it
            }
            let pieces = [[q, r, x], [r, p, x]];
            if pieces.iter().any(|pc| thin(twice_area(tri(pc)), longest(tri(pc)).1)) {
                continue;
            }
            f[fi] = pieces[0];
            f[g] = pieces[1];
            owner.insert((r, x), fi);
            owner.insert((x, r), g);
            touched.insert(fi);
            touched.insert(g);
            removed += 1;
        }
        if removed == before {
            // what is left cannot be split, and the merge will say so if it matters
            return (f, removed);
        }
    }
}

pub struct Repaired {
    pub vertices: Vec<P3>,
    pub triangles: Vec<Tri>,
    pub log: Log,
    /// Whether stage 8 resolved the overlaps (false: not needed, not possible, or rejected).
    pub merged: bool,
    /// Retries made after the first merge failed or was refused (see [`Settings`]).
    pub retries: usize,
    /// Merges that worked but that `accept` refused (moving the surface too far, say).
    pub refused: usize,
}

/// How hard a repair tries, the user's to choose (millimetres; `None` is the automatic value).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Weld points closer than this (`None`: a millionth of the bounding-box diagonal).
    pub weld: Option<f64>,
    /// Retry an abandoned merge welding coarser, in `coarse_weld_steps` steps growing evenly (by
    /// ratio) from the weld up to `coarse_weld_max` (`None`: a ten-thousandth of the diagonal).
    pub coarse_weld: bool,
    pub coarse_weld_max: Option<f64>,
    pub coarse_weld_steps: usize,
    /// Then retry with close layers flattened (see `layers`), in `flatten_passes` passes growing
    /// from `flatten_start` (`None`: a tenth of the largest) up to `flatten_max` (`None`: 5e-4 of
    /// the diagonal, at most 0.02 mm); each pass tries `flatten_weld_steps` welds, from the weld
    /// up to the coarse weld's largest.
    pub flatten: bool,
    pub flatten_max: Option<f64>,
    pub flatten_start: Option<f64>,
    pub flatten_passes: usize,
    pub flatten_weld_steps: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            weld: None,
            coarse_weld: true,
            coarse_weld_max: None,
            coarse_weld_steps: 4,
            flatten: true,
            flatten_max: None,
            flatten_start: None,
            flatten_passes: 1,
            flatten_weld_steps: 3,
        }
    }
}

/// `n` values from `from` to `to`, evenly by ratio; with `first`, `from` itself starts them,
/// otherwise the first is one step above it.
fn ladder(from: f64, to: f64, n: usize, first: bool) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    if !(to > from) || (first && n == 1) {
        return vec![if first { from } else { to.max(from) }];
    }
    let (k0, span) = if first { (0, (n - 1) as f64) } else { (1, n as f64) };
    (k0..k0 + n).map(|k| if k as f64 == span { to } else { from * (to / from).powf(k as f64 / span) }).collect()
}

/// Repair one mesh. `weld_tolerance` defaults to a millionth of the bounding-box diagonal. With
/// `merge`, needles are removed and overlapping and self-crossing shells resolved into one surface
/// when the surface is closed; a result that fails validation or gains volume is not used (with the
/// default tolerance, the retries of [`Settings::default`] follow; see the module notes).
pub fn repair(v: &[P3], f: &[Tri], weld_tolerance: Option<f64>, merge: bool, progress: &mut dyn FnMut(f64)) -> Repaired {
    let settings = match weld_tolerance {
        None => Settings::default(),
        Some(_) => Settings { weld: weld_tolerance, coarse_weld: false, flatten: false, ..Settings::default() },
    };
    repair_with(v, f, &settings, merge, progress, &|_, _| true)
}

/// [`repair`] as `settings` say. A merged result is used only if `accept` takes it too (a limit
/// on how far the surface may move, say); otherwise the retries go on.
pub fn repair_with(v: &[P3], f: &[Tri], settings: &Settings, merge: bool, progress: &mut dyn FnMut(f64), accept: &dyn Fn(&[P3], &[Tri]) -> bool) -> Repaired {
    // pieces that are each a clean solid (overlapping, touching or flush with each other):
    // unioned by Manifold as they are (see `manifold_merge`), before anything moves them
    if merge {
        if let Some((mv, mf, joined)) = manifold_merge::merge(v, f, progress) {
            if accept(&mv, &mf) {
                let mut log = Log::default();
                log.overlapping_shells_joined = joined;
                progress(1.0);
                return Repaired { vertices: mv, triangles: mf, log, merged: true, retries: 0, refused: 0 };
            }
        }
    }
    let first = repair_once(v, f, settings.weld, merge, progress);
    let rejected = first.merged && !accept(&first.vertices, &first.triangles);
    if !merge || (first.log.merges_abandoned == 0 && !rejected) {
        return first;
    }
    let diag = diagonal(v);
    let base = settings.weld.unwrap_or(1e-6 * diag);
    let coarse_max = settings.coarse_weld_max.unwrap_or(1e-4 * diag);
    let mut tries: Vec<(Option<f64>, f64)> = Vec::new(); // (flatten tolerance, weld)
    if settings.coarse_weld {
        tries.extend(ladder(base, coarse_max, settings.coarse_weld_steps, false).into_iter().map(|w| (None, w)));
    }
    if settings.flatten {
        let top = settings.flatten_max.unwrap_or((layers::LAYER_REL * diag).min(layers::LAYER_MAX));
        let passes = if settings.flatten_passes <= 1 {
            vec![top]
        } else {
            ladder(settings.flatten_start.unwrap_or(top / 10.0).min(top), top, settings.flatten_passes, true)
        };
        for t in passes {
            tries.extend(ladder(base, coarse_max, settings.flatten_weld_steps, true).into_iter().map(|w| (Some(t), w)));
        }
    }
    let n = tries.len().max(1) as f64;
    let (mut retries, mut refused) = (0, usize::from(rejected));
    let mut flattened: Option<(f64, Vec<P3>, Vec<Tri>, usize)> = None;
    for (k, (layer_tol, weld)) in tries.into_iter().enumerate() {
        progress(0.8 + 0.2 * k as f64 / n);
        let mut r = match layer_tol {
            None => {
                let mut r = repair_once(v, f, Some(weld), true, &mut |_| {});
                r.log.retries_with_coarser_weld = k + 1;
                r
            }
            Some(t) => {
                if flattened.as_ref().is_none_or(|x| x.0 != t) {
                    let (lv, lf, n) = layers::flatten_layers(v, f, t, base);
                    flattened = Some((t, lv, lf, n));
                }
                let (_, lv, lf, layers) = flattened.as_ref().unwrap();
                if *layers == 0 {
                    continue;
                }
                let mut r = repair_once(lv, lf, Some(weld), true, &mut |_| {});
                r.log.close_layers_flattened = *layers;
                r.log.retries_with_coarser_weld = usize::from(weld != base);
                r
            }
        };
        retries += 1;
        if r.merged {
            if accept(&r.vertices, &r.triangles) {
                r.retries = retries;
                r.refused = refused;
                progress(1.0);
                return r;
            }
            refused += 1;
        }
    }
    let mut out = if rejected {
        // the merge that worked was refused: the repair without it
        let mut r = repair_once(v, f, settings.weld, false, &mut |_| {});
        r.log.merges_abandoned = 1;
        r
    } else {
        first
    };
    out.retries = retries;
    out.refused = refused;
    out
}

fn repair_once(v: &[P3], f: &[Tri], weld_tolerance: Option<f64>, merge: bool, progress: &mut dyn FnMut(f64)) -> Repaired {
    let (v, f, mut log) = topology::repair_topology(v, f, weld_tolerance, &mut |x| progress(if merge { 0.7 * x } else { x }));
    if !merge || f.is_empty() {
        return Repaired { vertices: v, triangles: f, log, merged: false, retries: 0, refused: 0 };
    }
    let (f, needles) = remove_needles(&v, &f);
    log.needles_removed = needles;
    let diag = diagonal(&v);
    let before = signed_volume(&v, &f);
    let d = check::diagnose(&v, &f, None);
    // The arrangement checks for itself that the surface is closed (by position, so copies of a
    // vertex kept apart by stage 3 still count as one point) and refuses it otherwise; what it
    // gives back must pass the full check below.
    if d.self_intersections > 0 || d.touching > 0 || d.shells > 1 {
        progress(0.8);
        // a shell crossing itself: the exact arrangement resolves it
        if let Ok(out) = arrange::run(&v, &f, &vec![0u8; f.len()], arrange::Op::Resolve) {
            if !out.triangles.is_empty() {
                let (mv, mut mf, mut cleanup) = topology::repair_topology(&out.vertices, &out.triangles, Some(1e-9 * diag), &mut |_| {});
                let mut c = check::diagnose(&mv, &mf, None);
                if !c.valid() {
                    // Rounding the exact result to floats can put a point that lay exactly on an
                    // edge a hair to the wrong side of it: the needle closing that T-junction then
                    // faces the other way and its neighbours overlap. Splitting needles away
                    // settles that; kept only if it does (needles are fine elsewhere).
                    let (nf, needles) = remove_needles(&mv, &mf);
                    let nc = check::diagnose(&mv, &nf, None);
                    if nc.valid() {
                        mf = nf;
                        c = nc;
                        cleanup.needles_removed += needles;
                    }
                }
                let after = signed_volume(&mv, &mf);
                if c.valid() && after > 0.0 && after <= before * (1.0 + 1e-6) + 1e-12 {
                    log.add(&cleanup);
                    log.intersecting_pairs_resolved += d.self_intersections;
                    log.overlapping_shells_joined += d.shells.saturating_sub(c.shells);
                    progress(1.0);
                    return Repaired { vertices: mv, triangles: mf, log, merged: true, retries: 0, refused: 0 };
                }
            }
        }
        // the overlaps stay: the solid is not clean, and says so
        log.merges_abandoned += 1;
    }
    Repaired { vertices: v, triangles: f, log, merged: false, retries: 0, refused: 0 }
}
