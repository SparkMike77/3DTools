//! The meshes the engine holds, and how a request is run.

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};

use crate::args::Args;
use crate::progress::Reporter;
use crate::pyfmt::commas;

pub type P3 = [f64; 3];
pub type Tri = [u32; 3];

#[derive(Clone, Default)]
pub struct Mesh {
    pub v: Vec<P3>,
    pub f: Vec<Tri>,
    pub name: String,
}

impl Mesh {
    pub fn new(v: Vec<P3>, f: Vec<Tri>, name: impl Into<String>) -> Mesh {
        Mesh { v, f, name: name.into() }
    }
}

pub type Res = Result<Value, String>;

pub struct Engine {
    meshes: HashMap<i64, Rc<Mesh>>,
    /// Health checks already done, by mesh id (meshes never change).
    pub valid: HashMap<i64, bool>,
    next_id: i64,
    /// Health checks running on their own threads (the engine process only): a big part's check
    /// takes many seconds, and nothing the user asks for may wait behind it.
    checks: Option<Arc<Checks>>,
}

/// Each running or finished background check by mesh id: None while it runs, then its verdict.
#[derive(Default)]
struct Checks {
    state: Mutex<HashMap<i64, Option<bool>>>,
    done: Condvar,
}

/// What the app is told about a mesh's health.
pub fn health(m: &Mesh, d: Option<check::Diagnosis>) -> Value {
    let d = d.unwrap_or_else(|| check::diagnose(&m.v, &m.f, None));
    json!({"valid": d.valid(), "summary": summary(&d), "shells": d.shells})
}

/// "2 shell(s), 1,234 triangles, valid" or "..., INVALID: 3 open edges, ..." (as Python's
/// Diagnosis.summary()).
pub fn summary(d: &check::Diagnosis) -> String {
    let problems: Vec<String> = [
        ("degenerate", d.degenerate),
        ("duplicate", d.duplicate),
        ("open edges", d.open_edges),
        ("nonmanifold edges", d.nonmanifold_edges),
        ("nonmanifold vertices", d.nonmanifold_vertices),
        ("flipped edges", d.flipped_edges),
        ("open shells", d.open_shells),
        ("inverted shells", d.inverted_shells),
        ("self intersections", d.self_intersections),
    ]
    .iter()
    .filter(|(_, n)| *n > 0)
    .map(|(k, n)| format!("{} {k}", commas(*n)))
    .collect();
    let state = if d.valid() { "valid".to_string() } else { format!("INVALID: {}", problems.join(", ")) };
    let note = if d.touching > 0 { format!(" ({} touching)", commas(d.touching)) } else { String::new() };
    format!("{} shell(s), {} triangles, {state}{note}", d.shells, commas(d.triangles))
}

impl Engine {
    pub fn new() -> Engine {
        Engine { meshes: HashMap::new(), valid: HashMap::new(), next_id: 1, checks: None }
    }

    /// Keep `mesh` (centred on its bounding box) and describe it for the app.
    pub fn store(&mut self, mesh: Mesh) -> Map<String, Value> {
        let mut center = [0.0; 3];
        if !mesh.v.is_empty() {
            for (k, c) in center.iter_mut().enumerate() {
                let lo = mesh.v.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
                let hi = mesh.v.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
                *c = (lo + hi) / 2.0;
            }
        }
        let v: Vec<P3> = mesh.v.iter().map(|p| [p[0] - center[0], p[1] - center[1], p[2] - center[2]]).collect();
        let id = self.next_id;
        self.next_id += 1;
        let mut out = Map::new();
        out.insert("id".into(), json!(id));
        out.insert("name".into(), json!(mesh.name));
        out.insert("center".into(), json!(center));
        out.insert("triangles_count".into(), json!(mesh.f.len()));
        out.insert("vertices".into(), json!(crate::b64::f64s(v.as_flattened())));
        out.insert("precision".into(), json!("f8"));
        out.insert("triangles".into(), json!(crate::b64::u32s(mesh.f.as_flattened())));
        self.meshes.insert(id, Rc::new(Mesh { v, f: mesh.f, name: mesh.name }));
        out
    }

    /// Forget every mesh but `ids` (what the editor can still show or bring back): how many
    /// were let go, and how many are kept.
    pub fn keep_only(&mut self, ids: &std::collections::HashSet<i64>) -> (usize, usize) {
        let before = self.meshes.len();
        self.meshes.retain(|k, _| ids.contains(k));
        self.valid.retain(|k, _| ids.contains(k));
        if let Some(c) = &self.checks {
            c.state.lock().unwrap().retain(|k, v| ids.contains(k) || v.is_none());
        }
        (before - self.meshes.len(), self.meshes.len())
    }

    pub fn get(&self, id: &Value) -> Result<Rc<Mesh>, String> {
        let unknown = || format!("unknown mesh {}", crate::args::string(id));
        let k = crate::args::int(id).map_err(|_| unknown())?;
        self.meshes.get(&k).cloned().ok_or_else(unknown)
    }

    /// A mesh moved into the world by its object's transform (column-major 4x4, as three.js):
    /// {"id", "matrix", "name"?}. The products are fused as numpy's (OpenBLAS's) were, so the
    /// placed points are the very ones the Python engine worked on.
    pub fn placed(&self, item: &Value) -> Result<Mesh, String> {
        let m = self.get(item.get("id").unwrap_or(&Value::Null))?;
        let mat: Vec<f64> = match item.get("matrix") {
            Some(Value::Array(a)) if a.len() == 16 => a.iter().map(crate::args::float).collect::<Result<_, _>>()?,
            _ => return Err("an object's matrix must have 16 numbers".into()),
        };
        let r = |i: usize, j: usize| mat[j * 4 + i]; // row i, column j
        let v = m
            .v
            .iter()
            .map(|p| std::array::from_fn(|i| p[2].mul_add(r(i, 2), p[1].mul_add(r(i, 1), p[0] * r(i, 0))) + r(i, 3)))
            .collect();
        let det = r(0, 0) * (r(1, 1) * r(2, 2) - r(1, 2) * r(2, 1)) - r(0, 1) * (r(1, 0) * r(2, 2) - r(1, 2) * r(2, 0))
            + r(0, 2) * (r(1, 0) * r(2, 1) - r(1, 1) * r(2, 0));
        let f = if det < 0.0 { m.f.iter().map(|t| [t[2], t[1], t[0]]).collect() } else { m.f.clone() };
        let name = match item.get("name") {
            Some(n) if crate::args::truthy(n) => crate::args::string(n),
            _ => m.name.clone(),
        };
        Ok(Mesh::new(v, f, name))
    }

    /// Note the health of every mesh in a reply, so later booleans can skip re-checking it.
    fn remember(&mut self, result: &Value) {
        let items: Vec<&Value> = match result {
            Value::Array(a) => a.iter().collect(),
            v => vec![v],
        };
        for r in items {
            if let (Some(id), Some(Value::Object(h))) = (r.get("id").and_then(Value::as_i64), r.get("health")) {
                self.valid.insert(id, h.get("valid").is_some_and(crate::args::truthy));
            }
        }
    }

    /// Run health checks ("diagnose") on threads of their own from now on (the engine process;
    /// the tests' Local engine answers every request in turn).
    pub fn checks_in_background(&mut self) {
        self.checks = Some(Arc::new(Checks::default()));
    }

    /// Whether mesh `k` is known to be valid. A check of it still running is waited for: its
    /// answer comes sooner than the repair a boolean does on a mesh of unknown health.
    pub fn is_valid(&self, k: i64) -> Option<bool> {
        if let Some(&v) = self.valid.get(&k) {
            return Some(v);
        }
        let c = self.checks.as_ref()?;
        let mut state = c.state.lock().unwrap();
        loop {
            match state.get(&k) {
                None => return None,
                Some(Some(v)) => return Some(*v),
                Some(None) => state = c.done.wait(state).unwrap(),
            }
        }
    }

    /// "diagnose" on a thread of its own: the reply is sent from there when the check is done,
    /// while the engine goes on answering everything else.
    fn diagnose_in_background(&self, checks: &Arc<Checks>, rid: Value, args: &Map<String, Value>) {
        let id = args.get("id").cloned().unwrap_or(Value::Null);
        let m = match self.get(&id) {
            Ok(m) => (*m).clone(),
            Err(e) => {
                crate::send(&json!({"id": rid, "error": e}));
                return;
            }
        };
        let k = crate::args::int(&id).ok();
        if let Some(k) = k {
            checks.state.lock().unwrap().insert(k, None);
        }
        let checks = checks.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| health(&m, None)));
            let verdict = r.as_ref().ok().map(|h| h.get("valid").is_some_and(crate::args::truthy));
            if let Some(k) = k {
                let mut state = checks.state.lock().unwrap();
                match verdict {
                    Some(v) => state.insert(k, Some(v)),
                    None => state.remove(&k),
                };
                checks.done.notify_all();
            }
            crate::send(&match r {
                Ok(h) => json!({"id": rid, "result": h}),
                Err(_) => json!({"id": rid, "error": "internal error in the engine while checking the object"}),
            });
        });
    }

    pub fn handle(&mut self, req: Value) {
        let rid = req.get("id").cloned().unwrap_or(Value::Null);
        let cmd = req.get("cmd").map(crate::args::string).unwrap_or_else(|| "None".into());
        let mut map = match req.get("args") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        if cmd == "diagnose" {
            if let Some(checks) = self.checks.clone() {
                self.diagnose_in_background(&checks, rid, &map);
                return;
            }
        }
        let allowed = map.remove("_memory_ok").and_then(|v| crate::args::float(&v).ok()).map(|x| x as u64); // approved in the editor
        let reporter = Reporter::new(rid.clone());
        let progress = |f: f64, d: Option<&str>| reporter.report(f, d);
        let args = Args::new(&cmd, map);
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::memory::approved(allowed, || crate::commands::run(self, &cmd, args, &progress))
        }));
        let reply = match run {
            Ok(Ok(result)) => {
                self.remember(&result);
                json!({"id": rid, "result": result})
            }
            Ok(Err(e)) => json!({"id": rid, "error": if e.is_empty() { "error".to_string() } else { e }}),
            Err(panic) => {
                let why = panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown".into());
                json!({"id": rid, "error": format!("internal error in the engine: {why}")})
            }
        };
        crate::send(&reply);
    }
}
