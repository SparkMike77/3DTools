//! Union, intersection and difference of solids.
//!
//! Each operand is first repaired on its own (which also merges its own overlapping shells) unless
//! the caller already knows it is clean, then the two are combined exactly by the arrangement.
//! The result is cleaned and checked the same way as a merge: closed, manifold, no intersections
//! left and a volume inside the bounds the operation allows. A result that fails is an error,
//! never output. Also: plane cuts (with a repair when the outline will not close cleanly) and
//! repair itself, as the editor runs them.

use serde_json::Value;

use crate::progress::{span, Step};
use crate::pyfmt::count;
use crate::store::{Mesh, P3};

const FLUSH_REL: f64 = 5e-4; // faces this close (x model size) count as level with each other ...
const FLUSH_MAX: f64 = 0.02; // ... up to this many mm
const FLUSH_ANGLE: f64 = 1e-4; // radians: and this close to parallel
const TWIN: f64 = 1e-14; // points this close (x model size) in a result are one point, rounded twice
const RESOLVE_MAX: usize = 10_000; // results up to this many triangles are cut apart again exactly when faces still cross
const SETTLE_KEEP_MAX: usize = 100; // a result left with at most this many faults is kept (marked), not refused
const LEVEL: f64 = 1e-12; // corners this near a plane (x model size) are on it: rounding, not a step

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Union,
    Intersect,
    Subtract,
}

impl Op {
    pub fn parse(s: &str) -> Result<Op, String> {
        match s {
            "union" => Ok(Op::Union),
            "intersect" => Ok(Op::Intersect),
            "subtract" => Ok(Op::Subtract),
            _ => Err(format!("unknown boolean operation {}", crate::pyfmt::repr(s))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Op::Union => "union",
            Op::Intersect => "intersect",
            Op::Subtract => "subtract",
        }
    }
}

pub struct BooleanLog {
    /// The result's health check, when one was made on the way.
    pub diagnosis: Option<check::Diagnosis>,
}

/// A failure the boolean may retry from (with repair), as opposed to one it reports at once.
struct BooleanError(String);

pub struct RepairLog {
    pub log: repair::Log,
    /// Retries made after the first merge failed or was refused, and merges refused for moving
    /// the surface too far.
    pub retries: usize,
    pub refused: usize,
}

impl RepairLog {
    /// "welded vertices: 12", one line per thing done.
    pub fn lines(&self) -> Vec<String> {
        self.log.values().into_iter().filter(|(_, n)| *n > 0).map(|(k, n)| format!("{}: {}", k.replace('_', " "), crate::pyfmt::commas(n))).collect()
    }
}

/// The user's repair settings (Repair settings in the app), sent with every request that may
/// repair: how hard to try, how far the surface may move, and whether a Boolean or a Cut may
/// repair what it needs to by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct RepairOpts {
    pub settings: repair::Settings,
    /// The most a repair may move the surface, in mm (the deviation's Hausdorff distance).
    pub max_deviation: Option<f64>,
    pub before_boolean: bool,
    pub before_cut: bool,
}

impl Default for RepairOpts {
    fn default() -> Self {
        RepairOpts { settings: repair::Settings::default(), max_deviation: None, before_boolean: true, before_cut: true }
    }
}

impl RepairOpts {
    /// From the request's "repair" object; anything missing or null keeps its default.
    pub fn from_value(v: Option<Value>) -> Result<RepairOpts, String> {
        let mut o = RepairOpts::default();
        let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(o) };
        let Value::Object(map) = v else { return Err("repair settings must be an object".into()) };
        let mm = |k: &str| -> Result<Option<f64>, String> {
            match map.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(x) => match x.as_f64() {
                    Some(n) if n > 0.0 && n.is_finite() => Ok(Some(n)),
                    _ => Err(format!("repair setting {k} must be a positive number of millimetres")),
                },
            }
        };
        let count = |k: &str, lo: usize, hi: usize, default: usize| -> Result<usize, String> {
            match map.get(k) {
                None | Some(Value::Null) => Ok(default),
                Some(x) => match x.as_f64() {
                    Some(n) if n.fract() == 0.0 && n >= lo as f64 && n <= hi as f64 => Ok(n as usize),
                    _ => Err(format!("repair setting {k} must be a whole number from {lo} to {hi}")),
                },
            }
        };
        let flag = |k: &str, default: bool| map.get(k).and_then(Value::as_bool).unwrap_or(default);
        let d = repair::Settings::default();
        o.settings = repair::Settings {
            weld: mm("weld")?,
            coarse_weld: flag("coarse_weld", d.coarse_weld),
            coarse_weld_max: mm("coarse_weld_max")?,
            coarse_weld_steps: count("coarse_weld_steps", 1, 20, d.coarse_weld_steps)?,
            flatten: flag("flatten", d.flatten),
            flatten_max: mm("flatten_max")?,
            flatten_start: mm("flatten_start")?,
            flatten_passes: count("flatten_passes", 1, 10, d.flatten_passes)?,
            flatten_weld_steps: count("flatten_weld_steps", 1, 20, d.flatten_weld_steps)?,
        };
        o.max_deviation = mm("max_deviation")?;
        o.before_boolean = flag("before_boolean", true);
        o.before_cut = flag("before_cut", true);
        Ok(o)
    }

    /// Why a repair left the overlaps unmerged (its log says it abandoned the merge).
    pub fn why_not_merged(&self, log: &RepairLog) -> String {
        let mut why = Vec::new();
        if log.refused > 0 {
            let limit = self.max_deviation.map_or(String::new(), |l| format!(" {} mm", meshio::fmt_g(l, 6)));
            let n = if log.refused > 1 { format!(" ({} merges that worked)", log.refused) } else { String::new() };
            why.push(format!("merging would move the surface more than the{limit} allowed in Repair settings{n}"));
        }
        let invalid = (1 + log.retries).saturating_sub(log.refused);
        if invalid > 0 {
            why.push("the merged surface did not pass the health check".to_string());
        }
        let s = &self.settings;
        if !s.coarse_weld && !s.flatten {
            why.push("the retries (coarser welds, flattened layers) are switched off in Repair settings".into());
        } else if log.retries > 0 {
            why.push(format!("{} {} after the first try, within the reach set in Repair settings", log.retries, if log.retries == 1 { "retry" } else { "retries" }));
        }
        why.join("; ")
    }

    /// Why `fixed` may not replace `original`: it moved the surface further than allowed.
    pub fn moved_too_far(&self, fixed: &Mesh, original: &Mesh) -> Option<String> {
        let limit = self.max_deviation?;
        let moved = hausdorff(fixed, original);
        (moved > limit).then(|| format!("repair would move the surface by up to {} mm, more than the {} mm allowed in Repair settings", meshio::fmt_g(moved, 3), meshio::fmt_g(limit, 6)))
    }
}

fn hausdorff(a: &Mesh, b: &Mesh) -> f64 {
    crate::inspect_cmds::deviation_summary(a, b).get("hausdorff").and_then(Value::as_f64).unwrap_or(0.0)
}

/// Repair one mesh (stages 1-8, merging overlaps), as `opts` say: a merge that would move the
/// surface further than allowed is not used.
pub fn repair_mesh(m: &Mesh, opts: &RepairOpts, step: &dyn Fn(f64)) -> (Mesh, RepairLog) {
    if m.f.is_empty() {
        return (m.clone(), RepairLog { log: Default::default(), retries: 0, refused: 0 });
    }
    let accept = |v: &[P3], f: &[[u32; 3]]| opts.moved_too_far(&Mesh::new(v.to_vec(), f.to_vec(), ""), m).is_none();
    let r = repair::repair_with(&m.v, &m.f, &opts.settings, true, &mut |x| step(x), &accept);
    step(1.0);
    (Mesh::new(r.vertices, r.triangles, m.name.clone()), RepairLog { log: r.log, retries: r.retries, refused: r.refused })
}

/// The meshes one after another as one.
pub fn combine(meshes: &[Mesh], name: &str) -> Mesh {
    let mut out = Mesh::default();
    for m in meshes {
        let n = out.v.len() as u32;
        out.v.extend_from_slice(&m.v);
        out.f.extend(m.f.iter().map(|t| t.map(|i| i + n)));
    }
    out.name = if name.is_empty() { meshes.first().map(|m| m.name.clone()).unwrap_or_default() } else { name.to_string() };
    out
}

/// Signed volume, summed as numpy summed it (pairwise).
pub fn signed_volume(m: &Mesh) -> f64 {
    let per: Vec<f64> = m
        .f
        .iter()
        .map(|t| {
            let (a, b, c) = (m.v[t[0] as usize], m.v[t[1] as usize], m.v[t[2] as usize]);
            let x = cross(b, c);
            einsum_dot(a, x)
        })
        .collect();
    forms::pairwise_sum(&per) / 6.0
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn bounds(meshes: &[Mesh]) -> (P3, P3) {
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

fn without_needles(m: &Mesh) -> Mesh {
    if m.f.is_empty() {
        return m.clone();
    }
    let (f, _) = repair::remove_needles(&m.v, &m.f);
    Mesh::new(m.v.clone(), f, m.name.clone())
}

/// `m` with points closer than rounding can tell apart welded, and the needles left split.
fn settled(m: &Mesh) -> Mesh {
    if m.f.is_empty() {
        return m.clone();
    }
    let (v, f, _) = repair::topology::repair_topology(&m.v, &m.f, Some(TWIN * repair::diagonal(&m.v)), &mut |_| {});
    without_needles(&Mesh::new(v, f, m.name.clone()))
}

/// Each of `meshes` as a valid solid. `clean`: each is already known to be one (checked
/// earlier), so the repair, the slowest step before the boolean itself, is skipped.
fn repaired(meshes: &[Mesh], what: &str, clean: bool, opts: &RepairOpts, step: &Step) -> Result<Vec<Mesh>, BooleanError> {
    let mut out = Vec::with_capacity(meshes.len());
    let n = meshes.len() as f64;
    for (i, m) in meshes.iter().enumerate() {
        if clean {
            out.push(without_needles(m));
            continue;
        }
        if !opts.before_boolean {
            // the user repairs by hand: a clean solid goes as it is, anything else is refused
            if check::diagnose(&m.v, &m.f, None).valid() {
                out.push(without_needles(m));
                continue;
            }
            return Err(BooleanError(format!("{what} is not a clean solid, and repairing before a Boolean is switched off in Repair settings: repair it first")));
        }
        let part = span(step, i as f64 / n, (i + 1) as f64 / n, "");
        part(0.0, Some(&format!("Repairing {what} ({})", count(m.f.len(), "triangle"))));
        let (fixed, log) = repair_mesh(m, opts, &|f| part(f, None));
        part(1.0, Some(&format!("Checking {what} after repair ({})", count(fixed.f.len(), "triangle"))));
        if let Some(why) = opts.moved_too_far(&fixed, m) {
            return Err(BooleanError(format!("{what} could not be used: {why}")));
        }
        if log.log.merges_abandoned > 0 {
            return Err(BooleanError(format!("{what} could not be repaired into a clean solid: {}", opts.why_not_merged(&log))));
        }
        if !check::diagnose(&fixed.v, &fixed.f, None).valid() {
            return Err(BooleanError(format!("{what} could not be repaired into a clean solid")));
        }
        out.push(fixed);
    }
    Ok(out)
}

/// `op` of solid A (the union of meshes `a`) and solid B (the union of `b`), by Manifold (see
/// `manifold_ops`): every result a closed solid, touching and flush faces decided one way.
/// Manifold needs solids that do not cross themselves: an operand not known to be one (`clean`,
/// what the app's health checks found) is repaired first (our exact arrangement merges its
/// overlaps). Only if Manifold still cannot take them does the arrangement do the boolean.
pub fn boolean(a: &[Mesh], b: &[Mesh], op: Op, name: &str, step: &Step, clean: (bool, bool), opts: &RepairOpts) -> Result<(Mesh, BooleanLog), String> {
    let tris = a.iter().chain(b).map(|m| m.f.len()).sum();
    // with repair switched off, an object nobody vouched for goes as it is if it is clean
    let sound = |ms: &[Mesh]| ms.iter().all(|m| check::diagnose(&m.v, &m.f, None).valid());
    let clean = if opts.before_boolean { clean } else { (clean.0 || sound(a), clean.1 || sound(b)) };
    if clean.0 && clean.1 {
        step(0.0, Some(&format!("Combining {}", count(tris, "triangle"))));
        match by_manifold(a, b, op, name) {
            Ok(m) => {
                step(1.0, Some(&format!("Combined · {}", count(m.f.len(), "triangle"))));
                return Ok((m, BooleanLog { diagnosis: None }));
            }
            Err(why) if !opts.before_boolean => {
                return Err(format!("{why}, and repairing before a Boolean is switched off in Repair settings: repair it first"));
            }
            Err(_) => {}
        }
    } else if !opts.before_boolean {
        return Err("an object is not a clean solid, and repairing before a Boolean is switched off in Repair settings: repair it first".into());
    }
    // repaired (what is not known to be clean), then Manifold
    let fix = |ms: &[Mesh], what: &str, ok: bool, lo: f64, hi: f64| repaired(ms, what, ok, opts, &span(step, lo, hi, "")).map_err(|e| e.0);
    // (both known clean and Manifold still refused them: both are repaired)
    let both = clean.0 && clean.1;
    let ra = fix(a, "the first object", clean.0 && !both, 0.0, 0.4)?;
    let rb = fix(b, "the second object", clean.1 && !both, 0.4, 0.8)?;
    step(0.8, Some(&format!("Combining {} after repair", count(ra.iter().chain(&rb).map(|m| m.f.len()).sum(), "triangle"))));
    if let Ok(m) = by_manifold(&ra, &rb, op, name) {
        step(1.0, Some(&format!("Combined · {}", count(m.f.len(), "triangle"))));
        return Ok((m, BooleanLog { diagnosis: None }));
    }
    let last = span(step, 0.8, 1.0, "");
    boolean_arranged(&ra, &rb, op, name, &last, (true, true), opts)
}

/// `op` by Manifold, with faces of `b` almost flush with `a` moved level with them first (a hair
/// off level is rounding, not a step worth keeping: see [`snap_flush`]); the objects as they
/// were if that fails.
fn by_manifold(a: &[Mesh], b: &[Mesh], op: Op, name: &str) -> Result<Mesh, String> {
    let whole_a = combine(a, "");
    let snapped: Vec<Mesh> = b.iter().map(|m| snap_flush(&whole_a, m)).collect();
    crate::manifold_ops::boolean(a, &snapped, op, name).or_else(|_| crate::manifold_ops::boolean(a, b, op, name))
}

/// The boolean by our exact arrangement (the last resort; see [`boolean`]).
fn boolean_arranged(a: &[Mesh], b: &[Mesh], op: Op, name: &str, step: &Step, clean: (bool, bool), opts: &RepairOpts) -> Result<(Mesh, BooleanLog), String> {
    if clean.0 || clean.1 {
        match boolean_once(a, b, op, name, step, clean, opts) {
            Ok(r) => return Ok(r),
            Err(e) if !opts.before_boolean => {
                return Err(format!("{}; repairing before a Boolean is switched off in Repair settings", e.0));
            }
            Err(_) => {
                step(0.0, Some("Retry with repair · the quick way left gaps, so both objects are repaired first"));
                let retry = span(step, 0.0, 1.0, "Retry with repair · ");
                return boolean_once(a, b, op, name, &retry, (false, false), opts).map_err(|e| e.0);
            }
        }
    }
    boolean_once(a, b, op, name, step, (false, false), opts).map_err(|e| e.0)
}

fn boolean_once(a: &[Mesh], b: &[Mesh], op: Op, name: &str, step: &Step, clean: (bool, bool), opts: &RepairOpts) -> Result<(Mesh, BooleanLog), BooleanError> {
    // Repaired solids go to the arrangement, which cuts them exactly.
    let end_a = if clean.0 { 0.02 } else { 0.2 };
    let end_b = end_a + if clean.1 { 0.02 } else { 0.2 };
    let ra = repaired(a, "the first object", clean.0, opts, &span(step, 0.0, end_a, ""))?;
    let rb = repaired(b, "the second object", clean.1, opts, &span(step, end_a, end_b, ""))?;
    match engine_boolean(&ra, &rb, op, name, &span(step, end_b, 1.0, "")) {
        Some(r) => Ok(r),
        None => Err(BooleanError(format!(
            "the {} could not be made exactly: the objects may only just touch, or meet along surfaces almost but not quite level",
            op.name()
        ))),
    }
}

/// `op` with the exact arrangement; None when its result fails the checks.
fn engine_boolean(a: &[Mesh], b: &[Mesh], op: Op, name: &str, step: &Step) -> Option<(Mesh, BooleanLog)> {
    step(0.0, Some("Lining up faces that are almost flush"));
    let whole_a = combine(a, "");
    let snapped: Vec<Mesh> = b.iter().map(|m| snap_flush(&whole_a, m)).collect(); // a hair off level is rounding, not a real step
    let moved = snapped.iter().zip(b).any(|(s, m)| s.v != m.v);
    let out = engine_once(a, &snapped, op, name, &span(step, 0.05, if moved { 0.5 } else { 1.0 }, ""));
    if out.is_none() && moved {
        return engine_once(a, b, op, name, &span(step, 0.5, 1.0, "Again without lining up · "));
    }
    out
}

fn engine_once(a: &[Mesh], b: &[Mesh], op: Op, name: &str, step: &Step) -> Option<(Mesh, BooleanLog)> {
    let all: Vec<&Mesh> = a.iter().chain(b).collect();
    step(0.0, Some(&format!("Cutting {} exactly", count(all.iter().map(|m| m.f.len()).sum(), "triangle"))));
    let (mut v, mut f, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for (i, m) in all.iter().enumerate() {
        let n = v.len() as u32;
        v.extend_from_slice(&m.v);
        f.extend(m.f.iter().map(|t| t.map(|x| x + n)));
        parts.extend(std::iter::repeat_n(i as u32, m.f.len()));
    }
    let aop = match op {
        Op::Union => arrange::Op::Union,
        Op::Intersect => arrange::Op::Intersect,
        Op::Subtract => arrange::Op::Subtract,
    };
    let (res, _) = arrange::run_parts(&v, &f, &parts, a.len() as u32, aop).ok()?;
    // Where the result pinches to nothing (a cutter just touching a wall) four faces share an
    // edge; give each side its own copy, so they touch instead.
    let mut out = if res.triangles.is_empty() {
        Mesh::new(res.vertices, res.triangles, name)
    } else {
        let (v, f, _) = repair::topology::repair_topology(&res.vertices, &res.triangles, Some(0.0), &mut |_| {});
        Mesh::new(v, f, name)
    };
    let va: f64 = a.iter().map(signed_volume).fold(0.0, |s, x| s + x);
    let vb: f64 = b.iter().map(signed_volume).fold(0.0, |s, x| s + x);
    let vol = if out.f.is_empty() { 0.0 } else { signed_volume(&out) };
    // the volume the operation allows; several meshes may overlap: their sum is only an upper bound
    let in_bounds = |vol: f64| {
        if a.len() != 1 || b.len() != 1 {
            return true;
        }
        let slack = 1e-6 * va.max(vb) + 1e-12;
        let (lo, hi) = match op {
            Op::Union => (va.max(vb), va + vb),
            Op::Intersect => (0.0, va.min(vb)),
            Op::Subtract => (va - vb, va),
        };
        lo - slack <= vol && vol <= hi + slack
    };
    if !in_bounds(vol) {
        return None;
    }
    let (alo, ahi) = bounds(a);
    let (blo, bhi) = bounds(b);
    let touching = (0..3).all(|k| alo[k].max(blo[k]) <= ahi[k].min(bhi[k]));
    let mut d = None;
    if touching && !out.f.is_empty() {
        step(0.6, Some(&format!("Checking the result ({})", count(out.f.len(), "triangle"))));
        let span3: P3 = std::array::from_fn(|k| ahi[k].max(bhi[k]) - alo[k].min(blo[k]));
        let pad = 1e-6 * (span3[0] * span3[0] + span3[1] * span3[1] + span3[2] * span3[2]).sqrt();
        let region = (std::array::from_fn(|k| alo[k].max(blo[k]) - pad), std::array::from_fn(|k| ahi[k].min(bhi[k]) + pad));
        let mut dd = check::diagnose(&out.v, &out.f, Some(region));
        if !dd.valid() {
            // Rounding the exact result to floats can put a point that lay exactly on an edge a
            // hair to the wrong side of it, so the needle closing that T-junction overlaps its
            // neighbours; splitting needles away settles that (kept only if it does).
            let mut fixed = without_needles(&out);
            dd = check::diagnose(&fixed.v, &fixed.f, Some(region));
            // Rounding also leaves exactly distinct points a few ulps apart, with slivers between
            // them folding over their flat neighbours: weld such twins and split the needles left.
            if !dd.valid() {
                step(0.8, Some(&format!("Settling where rounding made faces cross ({})", count(dd.self_intersections, "crossing"))));
                let cand = settled(&fixed);
                let cd = check::diagnose(&cand.v, &cand.f, Some(region));
                if (cd.valid() || faults(&cd) <= faults(&dd)) && in_bounds(if cand.f.is_empty() { 0.0 } else { signed_volume(&cand) }) {
                    (fixed, dd) = (cand, cd);
                }
            }
            // If faces still cross, resolve the rounded result exactly (cutting them apart again)
            // and settle that: once, kept only if it leaves fewer faults, and only on a result
            // small enough for it to be quick. On a big one it can take minutes and make things
            // far worse (6 crossings became 25,096 in 125 s on a 27,000-triangle merge).
            if !dd.valid() && fixed.f.len() <= RESOLVE_MAX {
                step(0.9, Some(&format!("Cutting apart faces that still cross ({})", count(dd.self_intersections, "crossing"))));
                if let Ok(res) = arrange::run(&fixed.v, &fixed.f, &vec![0u8; fixed.f.len()], arrange::Op::Resolve) {
                    let (rv, rf, _) = repair::topology::repair_topology(&res.vertices, &res.triangles, Some(0.0), &mut |_| {});
                    let cand = settled(&Mesh::new(rv, rf, out.name.clone()));
                    let cd = check::diagnose(&cand.v, &cand.f, Some(region));
                    if (cd.valid() || faults(&cd) < faults(&dd)) && in_bounds(if cand.f.is_empty() { 0.0 } else { signed_volume(&cand) }) {
                        (fixed, dd) = (cand, cd);
                    }
                }
            }
            // Whatever is left is a few rounding-sized faults: the result is kept with them (its
            // health says so; Repair can clear them), rather than refused after all that work.
            if faults(&dd) > SETTLE_KEEP_MAX {
                return None;
            }
            out = fixed;
        }
        d = Some(dd);
    }
    step(1.0, Some(&format!("Result checked · {}", count(out.f.len(), "triangle"))));
    Some((out, BooleanLog { diagnosis: d }))
}

/// How much is wrong with a mesh, to tell a settling pass that helped from one that did not.
fn faults(d: &check::Diagnosis) -> usize {
    d.self_intersections + d.open_edges + d.nonmanifold_edges + d.flipped_edges + d.degenerate
}

/// Unit normal and offset (from `origin`) of each face with an area, with the faces' indices.
fn planes(m: &Mesh, origin: P3) -> (Vec<P3>, Vec<f64>, Vec<usize>) {
    let (mut n, mut d, mut faces) = (Vec::new(), Vec::new(), Vec::new());
    for (i, t) in m.f.iter().enumerate() {
        let p: [P3; 3] = t.map(|k| {
            let q = m.v[k as usize];
            [q[0] - origin[0], q[1] - origin[1], q[2] - origin[2]]
        });
        let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let c = cross(e1, e2);
        let size = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        if size > 1e-12 {
            let u = [c[0] / size, c[1] / size, c[2] / size];
            n.push(u);
            d.push(einsum_dot(u, p[0]));
            faces.push(i);
        }
    }
    (n, d, faces)
}

/// One row of numpy's einsum("ij,ij->i"), which adds the middle product last, to a sum that
/// starts at +0 (so it is never -0: that sign decides atan2(0, x < 0) = +pi or -pi, and with it
/// whether a point lying on a surface counts as inside it).
pub fn einsum_dot(x: P3, y: P3) -> f64 {
    0.0 + ((x[0] * y[0] + x[2] * y[2]) + x[1] * y[1])
}

/// One row of numpy's (n, 3) @ (3,) product, rounded as OpenBLAS's kernel rounds it.
pub fn gemv_dot(x: P3, y: P3) -> f64 {
    x[2].mul_add(y[2], x[0].mul_add(y[0], x[1] * y[1]))
}

/// numpy's round(x, 6).
fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

/// `b` with faces parallel to a face of `a` and almost level with it moved exactly level.
///
/// Faces meeting exactly are handled exactly, and faces well apart cross cleanly, but between
/// the two a surface crosses a large face at points too close together to triangulate. Rounding
/// puts objects there routinely (resting on the plate, aligned, flush side by side). A step of
/// at most FLUSH_MAX mm is far below what a printer resolves, so it is not worth keeping.
pub fn snap_flush(a: &Mesh, b: &Mesh) -> Mesh {
    let both: Vec<P3> = a.v.iter().chain(&b.v).copied().collect();
    let (lo, hi) = bounds(&[Mesh::new(both.clone(), vec![], "")]);
    let ext: P3 = std::array::from_fn(|k| hi[k] - lo[k]);
    let mut diag = (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt();
    if diag == 0.0 {
        diag = 1.0;
    }
    let tol = (FLUSH_REL * diag).min(FLUSH_MAX);
    let mut origin = [0.0; 3];
    for p in &both {
        for k in 0..3 {
            origin[k] += p[k];
        }
    }
    let origin = origin.map(|s| s / both.len() as f64);
    let (na, da, fa) = planes(a, origin);
    let (nb, db, fb) = planes(b, origin);
    if na.is_empty() || nb.is_empty() {
        return b.clone();
    }
    let feature = |n: P3, d: f64| [n[0] / FLUSH_ANGLE, n[1] / FLUSH_ANGLE, n[2] / FLUSH_ANGLE, d / tol];
    // one face per plane, with its exact values (np.unique on the rounded rows: sorted, first kept)
    let rows: Vec<[f64; 4]> = na.iter().zip(&da).map(|(n, d)| feature(*n, *d).map(round6)).collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let cmp = |x: &[f64; 4], y: &[f64; 4]| {
        for k in 0..4 {
            match x[k].partial_cmp(&y[k]) {
                Some(std::cmp::Ordering::Equal) | None => continue,
                Some(o) => return o,
            }
        }
        std::cmp::Ordering::Equal
    };
    order.sort_by(|&i, &j| cmp(&rows[i], &rows[j])); // stable
    let mut first = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        if k == 0 || cmp(&rows[order[k - 1]], &rows[i]) != std::cmp::Ordering::Equal {
            first.push(i);
        }
    }
    let (na, da, fa): (Vec<P3>, Vec<f64>, Vec<usize>) = (first.iter().map(|&i| na[i]).collect(), first.iter().map(|&i| da[i]).collect(), first.iter().map(|&i| fa[i]).collect());
    let pts: Vec<f64> = na.iter().zip(&da).flat_map(|(n, d)| feature(*n, *d)).collect();
    let tree = spatial::kdtree::KdTree::new(&pts, 4);
    // Each of b's faces goes to the one plane of a nearest it (the faces may look the same way or
    // at each other). Moving it onto every plane in reach would bend faces that are already level
    // onto a neighbouring plane a hair off theirs.
    let mut best = vec![f64::INFINITY; fb.len()];
    let mut plane: Vec<Option<usize>> = vec![None; fb.len()];
    for sign in [1.0, -1.0] {
        for j in 0..fb.len() {
            let n = nb[j].map(|x| x * sign);
            if let Some((dist, k)) = tree.nearest(&feature(n, db[j] * sign), 1.0) {
                if dist < best[j] {
                    best[j] = dist;
                    plane[j] = Some(k as usize);
                }
            }
        }
    }
    // vertex -> (distance, plane): the nearest plane among its faces'
    let mut owner: Vec<Option<(f64, usize)>> = vec![None; b.v.len()];
    let mut order: Vec<u32> = Vec::new(); // vertices in the order first reached
    for (j, &f) in fb.iter().enumerate() {
        if let Some(k) = plane[j] {
            for i in b.f[f] {
                match owner[i as usize] {
                    None => {
                        owner[i as usize] = Some((best[j], k));
                        order.push(i);
                    }
                    Some((d, _)) if best[j] < d => owner[i as usize] = Some((best[j], k)),
                    _ => {}
                }
            }
        }
    }
    // A face already level with its plane (its corners on it, to rounding) keeps them there.
    let mut pinned = vec![false; b.v.len()];
    for (j, &f) in fb.iter().enumerate() {
        if let Some(k) = plane[j] {
            let on = b.f[f].iter().all(|&i| {
                let p = b.v[i as usize];
                (gemv_dot([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], na[k]) - da[k]).abs() <= LEVEL * diag
            });
            if on {
                for i in b.f[f] {
                    pinned[i as usize] = true;
                }
            }
        }
    }
    let mut v = b.v.clone();
    for &i in &order {
        if pinned[i as usize] {
            continue;
        }
        let (_, k) = owner[i as usize].unwrap();
        let corners = a.f[fa[k]].map(|c| a.v[c as usize]);
        let level = (0..3).find(|&j| corners[0][j] == corners[1][j] && corners[1][j] == corners[2][j]);
        let p = &mut v[i as usize];
        match level {
            // A plane square to an axis: put the coordinate exactly there. Projecting in floats
            // leaves it 1e-17 off, a tilt the exact engine then cuts into needle-thin pieces.
            Some(j) => p[j] = corners[0][j],
            None => {
                let n = na[k];
                let s = gemv_dot([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], n) - da[k];
                for c in 0..3 {
                    p[c] -= s * n[c];
                }
            }
        }
    }
    Mesh::new(v, b.f.clone(), b.name.clone())
}

#[derive(Default)]
pub struct CutLog {
    pub repaired: bool,
}

/// Cut `mesh` with the plane through `point` facing `normal`: (the half the normal points to,
/// the other half, log), or None if the plane misses it. Both halves are closed solids. A mesh
/// known (`clean`) or checked to be a clean solid is cut by Manifold (see `manifold_ops::cut`);
/// otherwise it is repaired first (closing holes, merging overlaps) and then cut by Manifold. The old plane
/// cut remains the last resort. Err(message, whether it is the cut's own failure (to be named
/// after the object)).
pub fn cut(mesh: &Mesh, point: P3, normal: P3, clean: bool, opts: &RepairOpts, step: &dyn Fn(f64)) -> Result<Option<(Mesh, Mesh, CutLog)>, (String, bool)> {
    let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if !(len > 0.0) {
        return Err(("the cutting plane needs a direction".into(), false));
    }
    let n = normal.map(|x| x / len);
    if mesh.f.is_empty() {
        return Ok(None);
    }
    // (health not known: checked now, far quicker than a repair it may not need)
    let clean = clean || check::diagnose(&mesh.v, &mesh.f, None).valid();
    if clean {
        if let Ok(r) = crate::manifold_ops::cut(mesh, point, n) {
            step(1.0);
            return Ok(r.map(|(a, b)| (a, b, CutLog::default())));
        }
    }
    if opts.before_cut {
        step(0.1);
        let (fixed, log) = repair_mesh(mesh, opts, &|f| step(0.1 + 0.8 * f));
        if opts.moved_too_far(&fixed, mesh).is_none() && log.log.merges_abandoned == 0 {
            if let Ok(r) = crate::manifold_ops::cut(&fixed, point, n) {
                step(1.0);
                return Ok(r.map(|(a, b)| (a, b, CutLog { repaired: true })));
            }
        }
    }
    cut_by_plane(mesh, point, n, opts, step)
}

/// The cut by `planecut` (the last resort; see [`cut`]).
fn cut_by_plane(mesh: &Mesh, point: P3, n: P3, opts: &RepairOpts, step: &dyn Fn(f64)) -> Result<Option<(Mesh, Mesh, CutLog)>, (String, bool)> {
    let (lo, hi) = bounds(std::slice::from_ref(mesh));
    let e: P3 = std::array::from_fn(|k| hi[k] - lo[k]);
    let mut scale = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
    if scale == 0.0 {
        scale = 1.0;
    }
    let halves = |m: &Mesh, c: planecut::Cut| (Mesh::new(c.above.vertices, c.above.triangles, m.name.clone()), Mesh::new(c.below.vertices, c.below.triangles, m.name.clone()));
    let out = match planecut::cut_clean(&mesh.v, &mesh.f, point, n, scale) {
        Ok(None) => None,
        Ok(Some(c)) => {
            let (a, b) = halves(mesh, c);
            Some((a, b, CutLog::default()))
        }
        Err(_) if !opts.before_cut => {
            return Err(("the cut outline could not be closed cleanly, and repairing before a Cut is switched off in Repair settings: repair it first".into(), true));
        }
        Err(_) => {
            step(0.1);
            let (fixed, log) = repair_mesh(mesh, opts, &|f| step(0.1 + 0.8 * f));
            if let Some(why) = opts.moved_too_far(&fixed, mesh) {
                return Err((format!("it needs repair to be cut cleanly, but {why}"), true));
            }
            if log.log.merges_abandoned > 0 {
                return Err((format!("the object overlaps itself in a way that could not be merged ({}), so it cannot be cut cleanly", opts.why_not_merged(&log)), true));
            }
            match planecut::cut_clean(&fixed.v, &fixed.f, point, n, scale) {
                Err(_) => return Err(("the cut outline could not be closed cleanly".into(), true)),
                Ok(None) => None,
                Ok(Some(c)) => {
                    let (a, b) = halves(&fixed, c);
                    Some((a, b, CutLog { repaired: true }))
                }
            }
        }
    };
    step(1.0);
    Ok(out)
}
