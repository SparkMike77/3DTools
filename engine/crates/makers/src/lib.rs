//! The parametric makers: functions of plain settings returning one mesh or several (a box and
//! its lid), with their settings described so the editor can build a form for each.
//!
//! Settings are declared with `Param`s, shown in order, hiding ones whose `show` condition does
//! not hold. `build` checks and types the values it is given (defaults for the rest), runs the
//! maker and names its parts.

use serde_json::{json, Map, Value};

pub use forms::{Shape, Solid};

pub mod boolean;
pub mod build;
pub mod geom;

mod bracket;
pub mod cookie;
pub mod dome;
mod enclosure;
mod gopro;
mod gridfinity;
mod medallion;
mod modules;
mod servos;
mod structural;
mod motors;
mod hardware;
mod machines;
mod miniatures;
mod opengrid;
mod pcb;
mod pulley;
mod terrain;
mod vase;
pub mod voxel;

/// One setting.
#[derive(Clone, Debug)]
pub struct Param {
    pub key: &'static str,
    pub label: &'static str,
    /// number | int | bool | choice | text | image | file | font | style | profile
    pub kind: &'static str,
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub choices: Option<Vec<(Value, String)>>,
    pub help: &'static str,
    /// {other key: [values]}: shown only while it holds
    pub show: Option<Value>,
    pub unit: &'static str,
    /// for "file": what the open dialog offers
    pub extensions: Option<Vec<&'static str>>,
    /// how the editor shows it, when not the usual way: "slider" (a number), "dropdown" (a
    /// choice of a few, as a list rather than buttons)
    pub widget: &'static str,
    /// the collapsible section of the form it is in (none: at the top level)
    pub section: &'static str,
}

impl Param {
    pub fn new(key: &'static str, label: &'static str, kind: &'static str, default: Value) -> Self {
        Param { key, label, kind, default, min: None, max: None, step: None, choices: None, help: "", show: None, unit: "", extensions: None, widget: "", section: "" }
    }
    pub fn num(key: &'static str, label: &'static str, default: f64, min: f64, max: f64, step: f64) -> Self {
        Param { min: Some(min), max: Some(max), step: Some(step), ..Param::new(key, label, "number", json!(default)) }
    }
    pub fn int(key: &'static str, label: &'static str, default: i64, min: i64, max: i64) -> Self {
        Param { min: Some(min as f64), max: Some(max as f64), step: Some(1.0), ..Param::new(key, label, "int", json!(default)) }
    }
    pub fn flag(key: &'static str, label: &'static str, default: bool) -> Self {
        Param::new(key, label, "bool", json!(default))
    }
    pub fn choice(key: &'static str, label: &'static str, default: &str, choices: &[(&str, &str)]) -> Self {
        Param { choices: Some(choices.iter().map(|(v, l)| (json!(v), l.to_string())).collect()), ..Param::new(key, label, "choice", json!(default)) }
    }
    pub fn unit(mut self, u: &'static str) -> Self {
        self.unit = u;
        self
    }
    pub fn help(mut self, h: &'static str) -> Self {
        self.help = h;
        self
    }
    pub fn show(mut self, s: Value) -> Self {
        self.show = Some(s);
        self
    }
    /// Shown as a slider (with its number beside it).
    pub fn slider(mut self) -> Self {
        self.widget = "slider";
        self
    }
    /// A choice shown as a list even when it has only a few entries.
    pub fn dropdown(mut self) -> Self {
        self.widget = "dropdown";
        self
    }
    /// Kept with the part but never shown in the form, and not remembered for the next one
    /// (what another tool sets, like the dome's chosen faces).
    pub fn hidden(mut self) -> Self {
        self.widget = "hidden";
        self
    }
    /// In the form's collapsible section `name`.
    pub fn section(mut self, name: &'static str) -> Self {
        self.section = name;
        self
    }

    fn schema(&self) -> Value {
        let mut d = Map::new();
        d.insert("key".into(), json!(self.key));
        d.insert("label".into(), json!(self.label));
        d.insert("kind".into(), json!(self.kind));
        if !self.default.is_null() && self.default != json!("") {
            d.insert("default".into(), self.default.clone());
        }
        for (k, v) in [("min", self.min), ("max", self.max), ("step", self.step)] {
            if let Some(v) = v {
                d.insert(k.into(), num_json(v));
            }
        }
        if let Some(c) = &self.choices {
            d.insert("choices".into(), Value::Array(c.iter().map(|(v, l)| json!([v, l])).collect()));
        }
        if !self.help.is_empty() {
            d.insert("help".into(), json!(self.help));
        }
        if let Some(s) = &self.show {
            d.insert("show".into(), s.clone());
        }
        if !self.unit.is_empty() {
            d.insert("unit".into(), json!(self.unit));
        }
        if let Some(e) = &self.extensions {
            d.insert("extensions".into(), json!(e));
        }
        if !self.widget.is_empty() {
            d.insert("widget".into(), json!(self.widget));
        }
        if !self.section.is_empty() {
            d.insert("section".into(), json!(self.section));
        }
        Value::Object(d)
    }
}

/// A whole number as a JSON integer (as the Python registry gave it), anything else as a float.
fn num_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { json!(v as i64) } else { json!(v) }
}

/// What a maker may need besides its settings: the selected 2D shapes (for the makers that can
/// take them as their outline instead of a picture).
#[derive(Default)]
pub struct Inputs {
    pub shapes: Option<Vec<Shape>>,
}

/// Typed settings, as `coerce` leaves them.
pub struct Values(pub Map<String, Value>);

impl Values {
    pub fn f(&self, k: &str) -> f64 {
        self.0.get(k).and_then(Value::as_f64).unwrap_or(0.0)
    }
    pub fn i(&self, k: &str) -> i64 {
        self.0.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|x| x as i64))).unwrap_or(0)
    }
    pub fn b(&self, k: &str) -> bool {
        self.0.get(k).and_then(Value::as_bool).unwrap_or(false)
    }
    pub fn s(&self, k: &str) -> &str {
        self.0.get(k).and_then(Value::as_str).unwrap_or("")
    }
    pub fn list(&self, k: &str) -> Vec<f64> {
        self.0.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()
    }
}

type MakeFn = fn(&Values, &Inputs) -> Result<Vec<Solid>, String>;

pub struct Maker {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub help: &'static str,
    pub params: Vec<Param>,
    /// can take the selected 2D shapes as its outline
    pub outline: bool,
    /// names of the meshes it returns, in order
    pub parts: Vec<&'static str>,
    pub make: MakeFn,
    /// the editor menu it is listed in: "makers", "modules", "structural", "machines" or
    /// "miniatures"
    pub menu: &'static str,
}

impl Maker {
    #[allow(clippy::too_many_arguments)]
    pub fn new(id: &'static str, name: &'static str, group: &'static str, help: &'static str, params: Vec<Param>, outline: bool, parts: &[&'static str], make: MakeFn) -> Self {
        let parts = if parts.is_empty() { vec![name] } else { parts.to_vec() };
        Maker { id, name, group, help, params, outline, parts, make, menu: "makers" }
    }

    /// Listed in the Modules menu (electronics to design around) rather than Makers.
    pub fn module(mut self) -> Self {
        self.menu = "modules";
        self
    }

    /// Listed in the Machines menu (gears and drives) rather than Makers.
    pub fn machine(mut self) -> Self {
        self.menu = "machines";
        self
    }

    /// Listed in the Models menu (figures and creatures for tabletop games) rather than Makers.
    pub fn miniature(mut self) -> Self {
        self.menu = "miniatures";
        self
    }

    /// Listed in the Structural menu (framing: extrusions and the like) rather than Makers.
    pub fn structural(mut self) -> Self {
        self.menu = "structural";
        self
    }
}

/// Every maker, in the order the editor lists them.
pub fn makers() -> Vec<Maker> {
    let mut out = vec![];
    out.extend(cookie::makers());
    out.extend(enclosure::makers());
    out.extend(pcb::makers());
    out.extend(gridfinity::makers());
    out.extend(opengrid::makers());
    out.extend(bracket::makers());
    out.extend(medallion::makers());
    out.extend(vase::makers());
    out.extend(dome::makers());
    out.extend(pulley::makers());
    out.extend(terrain::makers());
    out.extend(gopro::makers());
    out.extend(structural::for_makers_menu());
    out.extend(modules::makers());
    out.extend(motors::makers());
    out.extend(servos::makers());
    out.extend(structural::makers());
    out.extend(hardware::makers());
    out.extend(machines::makers());
    out.extend(miniatures::makers());
    out
}

/// The makers and their settings, for the editor.
pub fn schema() -> Value {
    Value::Array(makers().iter().map(|m| json!({
        "id": m.id, "name": m.name, "group": m.group, "help": m.help, "outline": m.outline,
        "parts": m.parts, "menu": m.menu, "params": m.params.iter().map(Param::schema).collect::<Vec<_>>(),
    })).collect())
}

fn find(id: &str) -> Result<Maker, String> {
    makers().into_iter().find(|m| m.id == id).ok_or_else(|| format!("unknown maker '{id}'"))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn float_of(v: &Value, label: &str) -> Result<f64, String> {
    match v {
        Value::Number(n) => Ok(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => s.trim().parse().map_err(|_| format!("{label}: could not convert string to float: '{s}'")),
        _ => Err(format!("{label}: {v} is not a number")),
    }
}

fn repr(v: &Value) -> String {
    match v {
        Value::String(s) => format!("'{s}'"),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        _ => v.to_string(),
    }
}

/// The settings `values` gives, typed and checked, with defaults for the rest.
pub fn coerce(id: &str, values: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let m = find(id)?;
    let mut out = Map::new();
    for p in &m.params {
        let mut v = values.get(p.key).cloned().unwrap_or_else(|| p.default.clone());
        if v.is_null() || v == json!("") {
            v = p.default.clone();
        }
        let v = match p.kind {
            "int" => json!(float_of(&v, p.label)?.round_ties_even() as i64),
            "number" => json!(float_of(&v, p.label)?),
            "bool" => json!(truthy(&v)),
            "profile" => {
                let list = v.as_array().ok_or_else(|| format!("{}: expected a list of numbers", p.label))?;
                json!(list.iter().map(|x| float_of(x, p.label)).collect::<Result<Vec<f64>, _>>()?)
            }
            _ => v,
        };
        if matches!(p.kind, "int" | "number") {
            let x = v.as_f64().unwrap_or(0.0);
            if let Some(lo) = p.min {
                if x < lo {
                    return Err(format!("{} must be at least {}", p.label, forms::fmt_g(lo)));
                }
            }
            if let Some(hi) = p.max {
                if x > hi {
                    return Err(format!("{} must be at most {}", p.label, forms::fmt_g(hi)));
                }
            }
        }
        if p.kind == "choice" && !p.choices.as_ref().is_some_and(|c| c.iter().any(|(cv, _)| *cv == v)) {
            return Err(format!("{}: {} is not one of the choices", p.label, repr(&v)));
        }
        out.insert(p.key.to_string(), v);
    }
    Ok(out)
}

/// The meshes maker `id` makes from `values` (coerced first), and the settings it used.
/// The rig of a figure with these settings, for the editor's pose editor.
/// The bare figure for a live view, before it is made solid (see [`miniatures::preview`]).
/// The figure's settings fitted to a person's measurements (see [`miniatures::fit`]).
#[allow(clippy::type_complexity)]
pub fn figure_fit(values: &Map<String, Value>, want: &[(String, f64)]) -> Result<(Map<String, Value>, Vec<(String, f64, f64, bool, Option<String>)>), String> {
    miniatures::fit(values, want)
}

#[allow(clippy::type_complexity)]
pub fn figure_preview(values: &serde_json::Map<String, serde_json::Value>) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>, Vec<(&'static str, f64)>, Vec<figures::tape::Entry>), String> {
    miniatures::preview(values)
}

/// A figure's bare body as a rigged .glb file, its triangles and its joints.
pub fn figure_glb(values: &Map<String, Value>) -> Result<(Vec<u8>, usize, usize), String> {
    miniatures::glb(values)
}

pub fn figure_rig(values: &Map<String, Value>) -> Result<(figures::Rig, Option<(String, f64)>, Option<String>), String> {
    miniatures::rig(values)
}

pub fn build(id: &str, values: &Map<String, Value>, inputs: &Inputs) -> Result<(Vec<Solid>, Map<String, Value>), String> {
    let m = find(id)?;
    let kw = coerce(id, values)?;
    let mut meshes = (m.make)(&Values(kw.clone()), inputs)?;
    for (i, mesh) in meshes.iter_mut().enumerate() {
        if mesh.name.is_empty() {
            mesh.name = m.parts.get(i).map(|s| s.to_string()).unwrap_or_else(|| format!("{} {}", m.name, i + 1));
        }
    }
    Ok((meshes, kw))
}

/// The geodesic dome's faces for choosing them (see dome::faces_info), from its settings.
pub fn dome_faces(values: &Map<String, Value>) -> Result<Value, String> {
    let kw = coerce("geodesic_dome", values)?;
    dome::faces_info(&Values(kw))
}

/// What a geodesic dome is, and what to warn about (see dome::summary).
pub fn dome_summary(values: &Map<String, Value>) -> Result<Value, String> {
    let kw = coerce("geodesic_dome", values)?;
    dome::summary(&Values(kw))
}

/// A geodesic dome's cut list for bought struts (see dome::cut_list).
pub fn dome_cut_list(values: &Map<String, Value>) -> Result<Value, String> {
    let kw = coerce("geodesic_dome", values)?;
    dome::cut_list(&Values(kw))
}

/// How well a geodesic dome's joints fit (the tests' check; see dome::fit).
pub fn dome_fit(values: &Map<String, Value>) -> Result<Value, String> {
    let kw = coerce("geodesic_dome", values)?;
    dome::fit(&Values(kw))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every maker that needs nothing from outside, with its defaults and with each choice and
    /// switch changed in turn, makes valid closed solids.
    #[test]
    fn every_maker_makes_valid_solids() {
        let needs_input = ["cookie", "gridfinity_tool", "pcb_box", "terrain", "puzzle"];
        // (the models take seconds each to rebuild: they have their own tests, in miniatures)
        let needs_input: Vec<&str> = needs_input.into_iter().chain(["model"]).collect();
        for m in makers().iter().filter(|m| !needs_input.contains(&m.id)) {
            let mut variants = vec![Map::new()];
            for p in &m.params {
                // the figure's items each take seconds to fit and rebuild: they have their own
                // tests (miniatures); a head scan needs a file
                if m.id == "figure" && (figures::Slot::from_id(p.key).is_some() || p.key == "head_swap") {
                    continue;
                }
                match p.kind {
                    "choice" => for (c, _) in p.choices.as_ref().unwrap() {
                        if *c != p.default {
                            variants.push(Map::from_iter([(p.key.to_string(), c.clone())]));
                        }
                    },
                    "bool" => variants.push(Map::from_iter([(p.key.to_string(), json!(!truthy(&p.default)))])),
                    _ => {}
                }
            }
            for mut values in variants {
                if m.id == "medallion" {
                    values.insert("text".into(), json!(" "));
                }
                // with its main object switched off, a maker makes its companion (cut-outs, pocket)
                if ["board", "motor", "bearing", "rod", "insert"].iter().any(|k| values.get(*k) == Some(&json!(false))) {
                    for k in ["cutouts", "pocket"] {
                        if m.params.iter().any(|p| p.key == k) {
                            values.insert(k.into(), json!(true));
                        }
                    }
                }
                let (parts, _) = match build(m.id, &values, &Inputs::default()) {
                    Ok(x) => x,
                    Err(e) => panic!("{} {values:?}: {e}", m.id),
                };
                for s in &parts {
                    let d = check::diagnose(&s.v, &s.f, None);
                    assert!(d.valid(), "{} {values:?} {}: {d:?}", m.id, s.name);
                    assert!(s.volume6() > 0.0, "{} {values:?} {} faces inward", m.id, s.name);
                }
            }
        }
    }
}
