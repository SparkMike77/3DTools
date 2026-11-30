//! A command's arguments, read as the Python engine read them (float(), int(), bool(), str()),
//! so the app can send numbers as text and still be understood. Arguments a command does not
//! take are an error, as they were.

use serde_json::{Map, Value};

pub struct Args {
    cmd: String,
    map: Map<String, Value>,
}

pub fn float(v: &Value) -> Result<f64, String> {
    match v {
        Value::Number(n) => n.as_f64().ok_or_else(|| "not a number".into()),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => {
            let t = s.trim().to_ascii_lowercase();
            match t.as_str() {
                "inf" | "+inf" | "infinity" | "+infinity" => Ok(f64::INFINITY),
                "-inf" | "-infinity" => Ok(f64::NEG_INFINITY),
                "nan" | "+nan" | "-nan" => Ok(f64::NAN),
                _ => t.replace('_', "").parse().map_err(|_| format!("could not convert string to float: {}", crate::pyfmt::repr(s))),
            }
        }
        Value::Null => Err("float() argument must be a string or a real number, not 'NoneType'".into()),
        _ => Err("float() argument must be a string or a real number".into()),
    }
}

pub fn int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Number(n) => match n.as_i64() {
            Some(i) => Ok(i),
            None => {
                let x = n.as_f64().unwrap_or(f64::NAN);
                if x.is_finite() { Ok(x.trunc() as i64) } else { Err("cannot convert float to integer".into()) }
            }
        },
        Value::Bool(b) => Ok(*b as i64),
        Value::String(s) => s.trim().replace('_', "").parse().map_err(|_| format!("invalid literal for int() with base 10: {}", crate::pyfmt::repr(s))),
        _ => Err("int() argument must be a string or a real number".into()),
    }
}

/// Python's truth of a value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub fn string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
}

impl Args {
    pub fn new(cmd: &str, map: Map<String, Value>) -> Args {
        Args { cmd: cmd.to_string(), map }
    }

    fn missing(&self, k: &str) -> String {
        format!("Engine.cmd_{}() missing 1 required positional argument: {}", self.cmd, crate::pyfmt::repr(k))
    }

    /// The value as sent (None when absent).
    pub fn take(&mut self, k: &str) -> Option<Value> {
        self.map.remove(k)
    }

    pub fn value(&mut self, k: &str) -> Result<Value, String> {
        self.take(k).ok_or_else(|| self.missing(k))
    }

    pub fn f(&mut self, k: &str) -> Result<f64, String> {
        float(&self.value(k)?)
    }

    pub fn f_or(&mut self, k: &str, default: f64) -> Result<f64, String> {
        self.take(k).map_or(Ok(default), |v| float(&v))
    }

    /// float(x) when given and not null.
    pub fn f_opt(&mut self, k: &str) -> Result<Option<f64>, String> {
        match self.take(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => float(&v).map(Some),
        }
    }

    /// float(x) when given and truthy ("" and 0 count as not given), as `float(x) if x else None`.
    pub fn f_truthy(&mut self, k: &str) -> Result<Option<f64>, String> {
        match self.take(k) {
            Some(v) if truthy(&v) => float(&v).map(Some),
            _ => Ok(None),
        }
    }

    /// float(x), or None when absent, null or "".
    pub fn f_blank(&mut self, k: &str) -> Result<Option<f64>, String> {
        match self.take(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.is_empty() => Ok(None),
            Some(v) => float(&v).map(Some),
        }
    }

    pub fn i(&mut self, k: &str) -> Result<i64, String> {
        int(&self.value(k)?)
    }

    pub fn i_or(&mut self, k: &str, default: i64) -> Result<i64, String> {
        self.take(k).map_or(Ok(default), |v| int(&v))
    }

    pub fn b_or(&mut self, k: &str, default: bool) -> bool {
        self.take(k).map_or(default, |v| truthy(&v))
    }

    pub fn s(&mut self, k: &str) -> Result<String, String> {
        Ok(string(&self.value(k)?))
    }

    pub fn s_or(&mut self, k: &str, default: &str) -> String {
        self.take(k).map_or(default.to_string(), |v| string(&v))
    }

    /// Whatever is left must not be there.
    pub fn done(self) -> Result<(), String> {
        match self.map.keys().next() {
            Some(k) => Err(format!("Engine.cmd_{}() got an unexpected keyword argument {}", self.cmd, crate::pyfmt::repr(k))),
            None => Ok(()),
        }
    }
}
