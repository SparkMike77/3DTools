//! The engine process: this same program run with `--engine`, spoken to in JSON lines (see the
//! sidecar crate). A separate process, so that a task can be cancelled by stopping it, a crash or
//! running out of memory loses only the meshes it held (the page sends them again), and its
//! memory limit applies to it alone.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

type Reply = Result<String, String>;

struct Pending {
    call: u64, // the page's number for the call, for its progress
    tx: oneshot::Sender<Reply>,
}

#[derive(Default)]
struct State {
    child: Option<Child>,
    generation: u64,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    start_error: Option<String>,
    started: Option<Instant>,
    quick_stops: u32, // stops in a row soon after starting (a broken engine, not a heavy task)
}

/// An engine that stops within this long of starting counts as a quick stop; after MAX_QUICK_STOPS
/// of them in a row it is not started again (the program is broken, not the task).
const QUICK: Duration = Duration::from_secs(10);
const MAX_QUICK_STOPS: u32 = 5;

/// The running engine's input, and which start of it that is: a request only goes to the engine
/// it was made for, never to the fresh one a cancel started.
struct Input {
    generation: u64,
    pipe: ChildStdin,
}

pub struct Engine {
    state: Arc<Mutex<State>>,
    // Written apart from `state`, so a long request being written never holds up the replies.
    stdin: Arc<Mutex<Option<Input>>>,
    app: AppHandle,
}

#[derive(Deserialize)]
struct Msg<'a> {
    id: u64,
    progress: Option<f64>,
    detail: Option<String>,
    #[serde(borrow)]
    result: Option<&'a RawValue>,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    call: u64,
    value: f64,
    detail: Option<String>,
}

impl Engine {
    pub fn new(app: AppHandle) -> Engine {
        let e = Engine { state: Arc::new(Mutex::new(State::default())), stdin: Arc::new(Mutex::new(None)), app };
        start(&e.state, &e.stdin, &e.app);
        e
    }

    /// `cmd` with `args` (a JSON object, as text): the result as JSON text, or the engine's error.
    pub async fn call(&self, cmd: &str, call: u64, args: &[u8]) -> Reply {
        let (tx, rx) = oneshot::channel();
        let (id, generation) = {
            let mut s = self.state.lock().unwrap();
            if let Some(err) = &s.start_error {
                return Err(err.clone());
            }
            s.next_id += 1;
            let id = s.next_id;
            s.pending.insert(id, Pending { call, tx });
            (id, s.generation)
        };
        let mut line = format!("{{\"id\":{id},\"cmd\":{},\"args\":", serde_json::to_string(cmd).unwrap()).into_bytes();
        line.extend_from_slice(if args.is_empty() { b"{}" } else { args });
        line.extend_from_slice(b"}\n");
        let written = match self.stdin.lock().unwrap().as_mut() {
            // cancelled before it was sent: the fresh engine never sees it
            Some(w) if w.generation != generation => {
                self.state.lock().unwrap().pending.remove(&id);
                return Err("cancelled".into());
            }
            Some(w) => w.pipe.write_all(&line).and_then(|_| w.pipe.flush()).is_ok(),
            None => false,
        };
        if !written {
            self.state.lock().unwrap().pending.remove(&id);
            return Err("The engine stopped unexpectedly".into());
        }
        rx.await.unwrap_or_else(|_| Err("The engine stopped unexpectedly".into()))
    }

    /// Stop whatever the engine is doing, by starting a fresh one: every mesh it held is gone,
    /// so the page sends its objects again on "engine-restarted".
    pub fn restart(&self) {
        {
            let mut s = self.state.lock().unwrap();
            s.generation += 1; // the old one's exit is expected
            if let Some(mut c) = s.child.take() {
                let _ = c.kill();
            }
            fail_all(&mut s, "cancelled");
        }
        start(&self.state, &self.stdin, &self.app);
        let _ = self.app.emit("engine-restarted", ());
    }

    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        s.generation += 1;
        if let Some(mut c) = s.child.take() {
            let _ = c.kill();
        }
    }
}

fn fail_all(s: &mut State, why: &str) {
    for (_, p) in s.pending.drain() {
        let _ = p.tx.send(Err(why.to_string()));
    }
}

fn start(state: &Arc<Mutex<State>>, stdin: &Arc<Mutex<Option<Input>>>, app: &AppHandle) {
    let mut s = state.lock().unwrap();
    s.generation += 1;
    let generation = s.generation;
    let exe = std::env::current_exe().unwrap_or_default();
    let mut cmd = Command::new(&exe);
    cmd.arg("--engine").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Could not start the engine ({}): {e}", exe.display());
            s.start_error = Some(msg.clone());
            let _ = app.emit("engine-error", msg);
            return;
        }
    };
    s.start_error = None;
    s.started = Some(Instant::now());
    *stdin.lock().unwrap() = child.stdin.take().map(|pipe| Input { generation, pipe });
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    s.child = Some(child);
    drop(s);

    let out_of_memory = Arc::new(AtomicBool::new(false));
    {
        let oom = out_of_memory.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                eprintln!("{line}");
                if line.contains("memory allocation of") && line.contains("bytes failed") {
                    oom.store(true, Ordering::SeqCst);
                }
            }
        });
    }
    let (state, stdin, app) = (state.clone(), stdin.clone(), app.clone());
    std::thread::spawn(move || {
        let mut reader = BufReader::new(out);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(msg) = serde_json::from_str::<Msg>(line.trim()) else { continue };
            if msg.id == 0 {
                continue; // ready: requests sent before this simply waited in the pipe
            }
            let mut s = state.lock().unwrap();
            if s.generation != generation {
                break;
            }
            if let Some(value) = msg.progress {
                if let Some(p) = s.pending.get(&msg.id) {
                    let _ = app.emit("engine-progress", Progress { call: p.call, value, detail: msg.detail });
                }
                continue;
            }
            if let Some(p) = s.pending.remove(&msg.id) {
                let _ = p.tx.send(match msg.error {
                    Some(e) => Err(e),
                    None => Ok(msg.result.map_or("null".to_string(), |r| r.get().to_string())),
                });
            }
        }
        // The pipe closed: the engine stopped. Unless that was asked for, say so and start again,
        // waiting a little longer each time it stops straight after starting, and giving up
        // (with a message) when it keeps doing that.
        let (code, quick_stops) = {
            let mut s = state.lock().unwrap();
            if s.generation != generation {
                return;
            }
            let code = s.child.as_mut().and_then(|c| c.wait().ok()).and_then(|st| st.code());
            s.child = None;
            fail_all(&mut s, "The engine stopped unexpectedly");
            s.quick_stops = if s.started.is_some_and(|t| t.elapsed() < QUICK) { s.quick_stops + 1 } else { 0 };
            (code, s.quick_stops)
        };
        let code = code.map_or("unknown".into(), |c| c.to_string());
        if quick_stops >= MAX_QUICK_STOPS {
            let msg = format!("The engine keeps stopping as soon as it starts (exit code {code}), so it was not started again. Restart 3DTools; if it happens again, reinstall it.");
            state.lock().unwrap().start_error = Some(msg.clone());
            let _ = app.emit("engine-error", msg);
            return;
        }
        let _ = app.emit(
            "engine-error",
            if out_of_memory.load(Ordering::SeqCst) {
                "The engine ran out of the memory it is allowed for that task (the model may be too detailed for it); restarting it.".to_string()
            } else {
                format!("The engine stopped (exit code {code}); restarting it.")
            },
        );
        std::thread::sleep(Duration::from_millis(500 * u64::from(quick_stops)));
        if state.lock().unwrap().generation != generation {
            return; // cancelled or closed meanwhile: that started (or stopped) it already
        }
        start(&state, &stdin, &app);
        let _ = app.emit("engine-restarted", ());
    });
}
