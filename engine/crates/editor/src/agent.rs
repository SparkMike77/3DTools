//! The agent bridge: how `3DTools --mcp` (mcp.rs, the MCP server an AI agent starts) drives this
//! window. The window listens on a loopback port and writes the port and a random token to the
//! agent file; the MCP server connects, proves it read the file (the token), then sends one JSON
//! line per tool call. Each call is handed to the page (editor/renderer/agent.js, event
//! "agent-call"), which does it with the editor's own commands, so it shows, can be undone and is
//! saved like anything done by hand; its answer comes back through `agent_reply`.
//!
//! Wire format (one JSON object per line):
//!   MCP server -> window: {"token": "..."}            first, once
//!   window -> MCP server: {"ok": true, "version": "1.0.0"} or {"error": "..."}
//!   MCP server -> window: {"id": 1, "tool": "get_scene", "args": {...}}
//!   window -> MCP server: {"id": 1, "result": ...} or {"id": 1, "error": "..."}

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;
use tauri::Emitter;

/// The editor's settings folder (what Tauri calls the app's local data folder), or the folder in
/// THREEDTOOLS_AGENT_DIR (tests use one of their own, so they never reach an editor you have open).
pub fn agent_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("THREEDTOOLS_AGENT_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.sparkmike77.3dtools")
}

/// Where a running editor says how to reach it: {"port", "token", "pid", "version"}.
pub fn agent_file() -> PathBuf {
    agent_dir().join("agent.json")
}

/// 128 random bits as hex. RandomState is seeded from the operating system's random source.
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.finish()
    };
    format!("{:016x}{:016x}", part(1), part(std::process::id() as u64))
}

/// The longest a single tool call may take (a big repair or boolean can take minutes).
const CALL_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How long the page has to say it received a call before it is sent again.
const RECEIPT_WAIT: Duration = Duration::from_secs(10);

pub struct Bridge {
    app: tauri::AppHandle,
    file: PathBuf,
    token: String,
    next: AtomicU64,
    pending: Mutex<HashMap<u64, mpsc::Sender<Result<Value, String>>>>,
    /// calls the page has said it received (an event sent before its listener was up is lost)
    received: Mutex<std::collections::HashSet<u64>>,
    /// set once the page has its handler listening (calls before that would be lost)
    ready: (Mutex<bool>, Condvar),
}

impl Bridge {
    /// Listen on a loopback port and publish it in the agent file. None if that failed (the
    /// editor works as before, without the agent).
    pub fn start(app: tauri::AppHandle) -> Option<Arc<Bridge>> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| eprintln!("agent bridge: {e}")).ok()?;
        let port = listener.local_addr().ok()?.port();
        let bridge = Arc::new(Bridge {
            app,
            file: agent_file(),
            token: token(),
            next: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            received: Mutex::new(std::collections::HashSet::new()),
            ready: (Mutex::new(false), Condvar::new()),
        });
        let info = json!({"port": port, "token": bridge.token, "pid": std::process::id(), "version": env!("CARGO_PKG_VERSION")});
        let _ = std::fs::create_dir_all(agent_dir());
        let tmp = bridge.file.with_extension("writing");
        if std::fs::write(&tmp, info.to_string()).and_then(|_| std::fs::rename(&tmp, &bridge.file)).is_err() {
            eprintln!("agent bridge: could not write {}", bridge.file.display());
            return None;
        }
        let b = bridge.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let b = b.clone();
                std::thread::spawn(move || {
                    let _ = b.serve(stream);
                });
            }
        });
        Some(bridge)
    }

    /// The page is listening for calls.
    pub fn set_ready(&self) {
        let (lock, cv) = &self.ready;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    fn wait_ready(&self) -> bool {
        let (lock, cv) = &self.ready;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv.wait_timeout_while(guard, Duration::from_secs(60), |ready| !*ready).unwrap();
        *guard
    }

    /// The page has call `call` and is doing it.
    pub fn received(&self, call: u64) {
        self.received.lock().unwrap().insert(call);
    }

    /// The page's answer to call `call`: JSON text {"result": ...} or {"error": "..."}.
    pub fn reply(&self, call: u64, text: &str) {
        self.received.lock().unwrap().remove(&call);
        let Some(tx) = self.pending.lock().unwrap().remove(&call) else { return };
        let answer = match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(mut m)) => match (m.remove("error"), m.remove("result")) {
                (Some(Value::String(e)), _) => Err(e),
                (Some(e), _) if !e.is_null() => Err(e.to_string()),
                (_, r) => Ok(r.unwrap_or(Value::Null)),
            },
            Ok(_) => Err("the page answered with something that is not an object".into()),
            Err(e) => Err(format!("the page's answer is not JSON: {e}")),
        };
        let _ = tx.send(answer);
    }

    /// One tool call, done by the page.
    fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
        if !self.wait_ready() {
            return Err("the editor's page did not start".into());
        }
        let call = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(call, tx);
        let event = json!({"call": call, "tool": tool, "args": args});
        let forget = |b: &Bridge| {
            b.pending.lock().unwrap().remove(&call);
            b.received.lock().unwrap().remove(&call);
        };
        // sent again until the page says it has it (it ignores a call it already has)
        let start = std::time::Instant::now();
        let mut sends = 0;
        loop {
            if !self.received.lock().unwrap().contains(&call) {
                if sends == 5 {
                    forget(self);
                    return Err("the editor's page did not take the call (is it stuck on a question?)".into());
                }
                if let Err(e) = self.app.emit("agent-call", &event) {
                    forget(self);
                    return Err(format!("could not reach the editor's page: {e}"));
                }
                sends += 1;
            }
            match rx.recv_timeout(RECEIPT_WAIT) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed() < CALL_LIMIT => {}
                Err(_) => {
                    forget(self);
                    return Err(format!("{tool} took longer than {} minutes", CALL_LIMIT.as_secs() / 60));
                }
            }
        }
    }

    fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut out = stream.try_clone()?;
        let mut lines = BufReader::new(stream).lines();
        let send = |out: &mut TcpStream, v: Value| -> std::io::Result<()> {
            let mut text = v.to_string();
            text.push('\n');
            out.write_all(text.as_bytes())?;
            out.flush()
        };
        // the token first: only a program that could read the agent file may drive the editor
        let first = lines.next().transpose()?.unwrap_or_default();
        let given = serde_json::from_str::<Value>(&first).ok().and_then(|v| v.get("token").and_then(Value::as_str).map(str::to_owned));
        if given.as_deref() != Some(self.token.as_str()) {
            return send(&mut out, json!({"error": "wrong token"}));
        }
        send(&mut out, json!({"ok": true, "version": env!("CARGO_PKG_VERSION")}))?;
        for line in lines {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let req: Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(e) => {
                    send(&mut out, json!({"id": null, "error": format!("not JSON: {e}")}))?;
                    continue;
                }
            };
            let id = req.get("id").cloned().unwrap_or(Value::Null);
            let tool = req.get("tool").and_then(Value::as_str).unwrap_or("").to_owned();
            let args = req.get("args").cloned().unwrap_or_else(|| json!({}));
            let reply = match self.call(&tool, args) {
                Ok(r) => json!({"id": id, "result": r}),
                Err(e) => json!({"id": id, "error": e}),
            };
            send(&mut out, reply)?;
        }
        Ok(())
    }

    /// At exit: the agent file goes, unless another editor has written its own since.
    pub fn finish(&self) {
        let ours = std::fs::read_to_string(&self.file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["token"].as_str().map(str::to_owned));
        if ours.as_deref() == Some(self.token.as_str()) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}
