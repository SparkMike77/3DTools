//! Progress reports: a fraction of the job done (0-1) and, optionally, a line saying what is being
//! done right now. A retry may report a smaller fraction than before: the work really did go back.

use serde_json::{json, Value};
use std::cell::RefCell;
use std::time::Instant;

/// step(fraction, detail)
pub type Step<'a> = dyn Fn(f64, Option<&str>) + 'a;

/// `step` for one part of a job: its fractions land between `lo` and `hi`, its details after
/// `prefix` ("Retry 2 of 4 · ").
pub fn span<'a>(step: &'a Step<'a>, lo: f64, hi: f64, prefix: &'a str) -> impl Fn(f64, Option<&str>) + 'a {
    move |frac, detail| {
        let at = lo + (hi - lo) * frac.clamp(0.0, 1.0);
        match detail {
            Some(d) => step(at, Some(&format!("{prefix}{d}"))),
            None => step(at, None),
        }
    }
}

/// What is sent for request `id`: a new step (or a retry going back) at once; counts within a
/// step at most ten times a second.
pub struct Reporter {
    id: Value,
    last: RefCell<(f64, Option<Instant>, Option<String>)>, // fraction, when, kind of detail
}

impl Reporter {
    pub fn new(id: Value) -> Reporter {
        Reporter { id, last: RefCell::new((-1.0, None, None)) }
    }

    pub fn report(&self, frac: f64, detail: Option<&str>) {
        let mut last = self.last.borrow_mut();
        let now = Instant::now();
        let kind = match detail {
            Some(d) => Some(kind_of(d)),
            None => last.2.clone(),
        };
        let new_step = kind != last.2 || frac < last.0 - 0.005;
        let quiet = last.1.is_none_or(|t| now.duration_since(t).as_secs_f64() > 0.1);
        if new_step || ((frac - last.0).abs() >= 0.01 || detail.is_some()) && quiet {
            *last = (frac, Some(now), kind);
            let rounded: f64 = format!("{frac:.3}").parse().unwrap_or(frac);
            let mut msg = json!({"id": self.id, "progress": rounded});
            if let Some(d) = detail {
                msg["detail"] = json!(d);
            }
            crate::send(&msg);
        }
    }
}

/// The detail with its numbers taken out: "Cutting 1,200 faces" and "Cutting 1,300 faces" are
/// the same step.
fn kind_of(detail: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for c in detail.chars() {
        if c.is_ascii_digit() || c == ',' || c == '.' {
            if !in_number {
                out.push('#');
            }
            in_number = true;
        } else {
            out.push(c);
            in_number = false;
        }
    }
    out
}
