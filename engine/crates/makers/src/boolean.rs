//! Exact 3D booleans for the makers' solids (holes through a bracket, slots in a board): the
//! `arrange` crate, with the checks the editor's boolean makes on its result.
//!
//! Unlike the editor's boolean this does not first line up faces that are almost flush: the
//! makers' cutters always pass clean through or stop well short of a face.

use arrange::Op;
use forms::{P3, Solid};

fn tris(s: &Solid) -> &[[u32; 3]] {
    &s.f
}

/// Each solid ready to cut: `clean` ones (made here, known valid) only lose their needles; the
/// rest are repaired and must come out valid.
fn prepared(meshes: &[Solid], what: &str, clean: bool) -> Result<Vec<Solid>, String> {
    let mut out = Vec::with_capacity(meshes.len());
    for m in meshes {
        if clean {
            let (f, _) = repair::remove_needles(&m.v, tris(m));
            out.push(Solid::new(m.v.clone(), f, &m.name));
            continue;
        }
        let r = repair::repair(&m.v, tris(m), None, true, &mut |_| {});
        if r.log.merges_abandoned > 0 || !check::diagnose(&r.vertices, &r.triangles, None).valid() {
            return Err(format!("{what} could not be repaired into a clean solid"));
        }
        out.push(Solid::new(r.vertices, r.triangles, &m.name));
    }
    Ok(out)
}

fn bbox(meshes: &[Solid]) -> (P3, P3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for m in meshes {
        for p in &m.v {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo, hi)
}

/// One exact attempt; None when the engine refuses or the result fails its checks.
fn once(a: &[Solid], b: &[Solid], op: Op, name: &str) -> Option<Solid> {
    let mut v: Vec<P3> = Vec::new();
    let mut f: Vec<[u32; 3]> = Vec::new();
    let mut parts: Vec<u32> = Vec::new();
    for (i, m) in a.iter().chain(b).enumerate() {
        let base = v.len() as u32;
        v.extend_from_slice(&m.v);
        f.extend(m.f.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
        parts.extend(std::iter::repeat_n(i as u32, m.f.len()));
    }
    let (out, _) = arrange::run_parts(&v, &f, &parts, a.len() as u32, op).ok()?;
    // where the result pinches to nothing (a cutter just touching a wall) four faces share an
    // edge: give each side its own copy, so they touch instead
    let (ov, of, _) = repair::topology::repair_topology(&out.vertices, &out.triangles, Some(0.0), &mut |_| {});
    let mut out = Solid::new(ov, of, name);
    let vol = |s: &[Solid]| s.iter().map(|m| repair::signed_volume(&m.v, &m.f)).sum::<f64>();
    let (va, vb) = (vol(a), vol(b));
    let vo = if out.f.is_empty() { 0.0 } else { repair::signed_volume(&out.v, &out.f) };
    if a.len() == 1 && b.len() == 1 {
        // several meshes may overlap: their sum is only an upper bound
        let slack = 1e-6 * va.max(vb) + 1e-12;
        let (lo, hi) = match op {
            Op::Union => (va.max(vb), va + vb),
            Op::Intersect => (0.0, va.min(vb)),
            _ => (va - vb, va),
        };
        if !(lo - slack <= vo && vo <= hi + slack) {
            return None;
        }
    }
    let ((alo, ahi), (blo, bhi)) = (bbox(a), bbox(b));
    let touching = (0..3).all(|k| alo[k].max(blo[k]) <= ahi[k].min(bhi[k]));
    if touching && !out.f.is_empty() {
        let span: f64 = (0..3).map(|k| (ahi[k].max(bhi[k]) - alo[k].min(blo[k])).powi(2)).sum::<f64>().sqrt();
        let pad = 1e-6 * span;
        let region = (std::array::from_fn(|k| alo[k].max(blo[k]) - pad), std::array::from_fn(|k| ahi[k].min(bhi[k]) + pad));
        if !check::diagnose(&out.v, &out.f, Some(region)).valid() {
            // rounding the exact result to floats can put a point a hair to the wrong side of an
            // edge it lay on; splitting needles away settles that (kept only if it does)
            let (f2, _) = repair::remove_needles(&out.v, &out.f);
            if !check::diagnose(&out.v, &f2, Some(region)).valid() {
                return None;
            }
            out.f = f2;
        }
    }
    Some(out)
}

/// `op` of solid A (the union of `a`) and solid B (the union of `b`). `clean`: all of them are
/// known valid solids; if the quick way fails it is tried again with repair.
pub fn boolean(a: &[Solid], b: &[Solid], op: Op, clean: bool, name: &str) -> Result<Solid, String> {
    let what = match op {
        Op::Union => "union",
        Op::Intersect => "intersect",
        _ => "subtract",
    };
    let fail = || format!("the {what} could not be made exactly: the objects may only just touch, or meet along surfaces almost but not quite level");
    if clean {
        let (ra, rb) = (prepared(a, "the first object", true)?, prepared(b, "the second object", true)?);
        if let Some(out) = once(&ra, &rb, op, name) {
            return Ok(out);
        }
    }
    let (ra, rb) = (prepared(a, "the first object", false)?, prepared(b, "the second object", false)?);
    once(&ra, &rb, op, name).ok_or_else(fail)
}

/// `mesh` minus every one of `cutters` (none: unchanged).
pub fn subtract(mesh: Solid, cutters: Vec<Solid>, clean: bool, name: &str) -> Result<Solid, String> {
    if cutters.is_empty() {
        return Ok(mesh);
    }
    boolean(&[mesh], &cutters, Op::Subtract, clean, name)
}
