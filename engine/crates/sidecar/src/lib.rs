//! The editor's engine: one process the app starts, talking JSON lines.
//!
//! Request:  {"id": 7, "cmd": "repair", "args": {...}}
//! Replies:  {"id": 7, "progress": 0.42, "detail": "..."}  (any number, optional)
//!           {"id": 7, "result": ...}  or  {"id": 7, "error": "message"}
//!
//! Meshes live here, immutable, under integer ids; the app holds only render copies and
//! transforms. Every mesh sent to the app is centred on its bounding box, with "center" giving
//! where that origin sits in the frame of the request (the object's own frame for
//! repair/simplify/separate, the world for booleans and newly opened files), so rotation and
//! scaling pivot around the part itself. Vertex arrays travel as base64 little-endian float64
//! ("precision": "f8"), so the app can save and hand back exactly what the engine holds; "put"
//! also takes float32. Indices are uint32.
//!
//! Stdout carries the protocol and nothing else; anything to say besides goes to stderr.

pub mod args;
pub mod b64;
pub mod boolean;
pub mod commands;
pub mod hinge;
pub mod inspect_cmds;
pub mod manifold_ops;
pub mod memory;
pub mod progress;
pub mod pyfmt;
pub mod separate;
pub mod slices;
pub mod stepcmds;
pub mod store;

use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{BufRead, Write};

thread_local! {
    // set while a Local engine answers a request: its messages go here instead of stdout
    static CAPTURE: RefCell<Option<Vec<Value>>> = const { RefCell::new(None) };
}

pub fn send(msg: &Value) {
    let captured = CAPTURE.with(|c| c.borrow_mut().as_mut().map(|v| v.push(msg.clone())).is_some());
    if captured {
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut out, msg);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

/// Serve requests from stdin until it closes. The process is the engine: this installs its
/// memory limit, which applies to the whole process.
pub fn run() {
    memory::install(); // a hard limit, so a runaway task cannot take the whole machine
    let mut engine = store::Engine::new();
    engine.checks_in_background();
    send(&json!({"id": 0, "result": {"ready": true}}));
    let mut input = std::io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(req) => engine.handle(req),
            Err(e) => eprintln!("not a request ({e}): {}", text.char_indices().nth(200).map_or(text, |(i, _)| &text[..i])),
        }
    }
}

/// The engine in this process, answering requests directly (the tests drive it this way, with
/// the same messages the editor sends; no memory limit is installed).
pub struct Local {
    engine: store::Engine,
    next: u64,
}

impl Default for Local {
    fn default() -> Self {
        Self::new()
    }
}

impl Local {
    pub fn new() -> Local {
        Local { engine: store::Engine::new(), next: 0 }
    }

    /// Every message `cmd` produced (progress first), its final reply last.
    pub fn request(&mut self, cmd: &str, args: Value) -> Vec<Value> {
        self.next += 1;
        CAPTURE.with(|c| *c.borrow_mut() = Some(Vec::new()));
        self.engine.handle(json!({"id": self.next, "cmd": cmd, "args": args}));
        CAPTURE.with(|c| c.borrow_mut().take()).unwrap_or_default()
    }
}
