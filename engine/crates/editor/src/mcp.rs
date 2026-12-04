//! `3DTools --mcp`: an MCP server (JSON-RPC 2.0, one message per line on stdin and stdout) that
//! lets an AI agent work in the editor. Its tools (agent_tools.json) are done by the editor's
//! window, reached through the agent bridge (agent.rs): the one already open, or one this starts,
//! so the person at the computer watches the work happen and can undo it.

use crate::agent::agent_file;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const TOOLS: &str = include_str!("agent_tools.json");
const PROTOCOLS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const INSTRUCTIONS: &str = "3DTools is a workbench for 3D-printing models, and these tools work in its editor \
window: the person at the computer sees each change as it happens and can undo it. If the editor is not open, \
the first tool call opens it. Sizes are millimetres; the build plate's centre is [0,0,0] and Z is up. Parts are \
named by id (a number from get_scene or a tool's result) or by exact name. Start with get_scene; screenshot shows \
the view. Make parts with add_shape or a maker (list_makers, describe_maker, make), place them with move, rotate, \
scale; combine them (union, subtract, intersect), cut, repair, check; then export a .3mf or .stl for the slicer, \
or save_project. Every change is one Undo step. Parts opened from STEP files keep their exact shape: list_holes \
shows their round holes, list_rounded_edges their fillets, list_flat_faces their flat faces; edit_step_part \
meshes them again, resizes holes and fillets and pushes or pulls faces.";

pub fn tools() -> Vec<Value> {
    serde_json::from_str(TOOLS).expect("agent_tools.json is valid JSON")
}

/// A connection to a running editor's bridge.
struct Link {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    next: u64,
}

impl Link {
    /// The editor named in the agent file, if one is running there.
    fn connect() -> Result<Link, String> {
        let text = std::fs::read_to_string(agent_file()).map_err(|_| "no editor is running".to_string())?;
        let info: Value = serde_json::from_str(&text).map_err(|e| format!("the agent file is not readable: {e}"))?;
        let port = info["port"].as_u64().ok_or("the agent file has no port")? as u16;
        let token = info["token"].as_str().ok_or("the agent file has no token")?;
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| format!("the editor did not answer: {e}"))?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
        let mut reader = BufReader::new(stream);
        writeln!(writer, "{}", json!({"token": token})).map_err(|e| e.to_string())?;
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| format!("the editor did not answer: {e}"))?;
        let hello: Value = serde_json::from_str(&line).map_err(|_| "the editor gave a strange answer".to_string())?;
        if hello["ok"] != json!(true) {
            return Err(format!("the editor refused: {}", hello["error"].as_str().unwrap_or("?")));
        }
        reader.get_ref().set_read_timeout(None).ok();   // tool calls may take minutes
        Ok(Link { reader, writer, next: 1 })
    }

    /// Still connected (the editor may have been closed since the last call).
    fn alive(&self) -> bool {
        let s = self.reader.get_ref();
        if s.set_nonblocking(true).is_err() {
            return false;
        }
        let r = s.peek(&mut [0u8; 1]);
        s.set_nonblocking(false).ok();
        match r {
            Ok(n) => n > 0,
            Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
        }
    }

    fn call(&mut self, tool: &str, args: &Value) -> Result<Value, Failure> {
        let id = self.next;
        self.next += 1;
        writeln!(self.writer, "{}", json!({"id": id, "tool": tool, "args": args})).map_err(|e| Failure::NotSent(e.to_string()))?;
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => return Err(Failure::Lost("the editor closed while doing it".into())),
            Ok(_) => {}
        }
        let reply: Value = serde_json::from_str(&line).map_err(|e| Failure::Lost(format!("the editor's answer is not JSON: {e}")))?;
        match reply.get("error") {
            Some(Value::String(e)) => Err(Failure::Failed(e.clone())),
            Some(e) if !e.is_null() => Err(Failure::Failed(e.to_string())),
            _ => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
        }
    }
}

enum Failure {
    /// the call never reached the editor (it may have closed since the last one)
    NotSent(String),
    /// the connection broke while the editor had it: it may or may not have been done
    Lost(String),
    /// the editor did not do it, and says why
    Failed(String),
}

/// Start the editor (this program, without --mcp), apart from this process: it stays open when
/// the agent's session ends, since it may hold the person's work.
fn launch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Windows hands a new process every handle marked inheritable, and this one's stdin and
    // stdout (the agent's pipes) are: the editor would hold them open after this server exits,
    // and the agent would wait for it to close. Unmarked, the editor gets only its own.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(which);
            if !h.is_null() && h as isize != -1 {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    let spawn = |flags: u32| {
        let mut c = std::process::Command::new(&exe);
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(flags);
        }
        #[cfg(not(windows))]
        let _ = flags;
        c.spawn()
    };
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    // out of the agent's job, so closing the agent does not close the editor (refused when the
    // job does not allow it: then started inside it)
    spawn(CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| spawn(CREATE_NEW_PROCESS_GROUP))
        .map(|_| ())
        .map_err(|e| format!("could not start the editor: {e}"))
}

struct Server {
    link: Option<Link>,
}

impl Server {
    /// The open editor, starting one if none is.
    fn link(&mut self) -> Result<&mut Link, String> {
        if self.link.as_ref().is_some_and(|l| !l.alive()) {
            self.link = None;
        }
        if self.link.is_none() {
            let link = match Link::connect() {
                Ok(l) => l,
                Err(_) => {
                    launch()?;
                    let start = Instant::now();
                    loop {
                        std::thread::sleep(Duration::from_millis(300));
                        match Link::connect() {
                            Ok(l) => break l,
                            Err(e) if start.elapsed() > Duration::from_secs(90) => return Err(format!("the editor did not start: {e}")),
                            Err(_) => {}
                        }
                    }
                }
            };
            self.link = Some(link);
        }
        Ok(self.link.as_mut().unwrap())
    }

    fn tool(&mut self, name: &str, args: &Value) -> Value {
        if !tools().iter().any(|t| t["name"] == name) {
            return failed(format!("there is no tool '{name}'"));
        }
        let had = self.link.is_some();
        let mut answer = self.link().map_err(Failure::Failed).and_then(|l| l.call(name, args));
        // the editor that was open closed since the last call: once more, with a new one
        if had && matches!(answer, Err(Failure::NotSent(_))) {
            self.link = None;
            answer = self.link().map_err(Failure::Failed).and_then(|l| l.call(name, args));
        }
        match answer {
            Ok(result) => content(result),
            Err(Failure::Failed(m)) => failed(m),
            Err(Failure::NotSent(m)) | Err(Failure::Lost(m)) => {
                self.link = None;
                failed(m)
            }
        }
    }

    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = if PROTOCOLS.contains(&asked) { asked } else { "2025-06-18" };
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "3dtools", "title": "3DTools", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = match params.get("arguments") {
                    Some(a) if a.is_object() => a.clone(),
                    _ => json!({}),
                };
                self.tool(name, &args)
            }
            _ if id.is_none() => return None,   // notifications: nothing to answer
            _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("no method '{method}'")}})),
        };
        id.map(|id| json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

fn failed(message: String) -> Value {
    json!({"content": [{"type": "text", "text": message}], "isError": true})
}

/// A tool's answer as MCP content: a picture (the page's "image", PNG base64) as an image, the
/// rest as JSON text.
fn content(mut result: Value) -> Value {
    let mut items = Vec::new();
    let image = result.as_object_mut().and_then(|m| m.remove("image"));
    if !result.is_null() && result.as_object().is_none_or(|m| !m.is_empty()) {
        let text = match &result {
            Value::String(s) => s.clone(),
            v => serde_json::to_string_pretty(v).unwrap_or_default(),
        };
        items.push(json!({"type": "text", "text": text}));
    }
    if let Some(Value::String(data)) = image {
        items.push(json!({"type": "image", "data": data, "mimeType": "image/png"}));
    }
    if items.is_empty() {
        items.push(json!({"type": "text", "text": "done"}));
    }
    json!({"content": items})
}

pub fn run() {
    let mut server = Server { link: None };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) if msg.is_object() => server.handle(&msg),
            Ok(_) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "one request per line"}})),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("not JSON: {e}")}})),
        };
        if let Some(reply) = reply {
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_described_and_done_by_the_page() {
        let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../editor/renderer/agent.js")).unwrap();
        let tools = tools();
        assert!(tools.len() > 20);
        for t in &tools {
            let name = t["name"].as_str().unwrap();
            assert!(t["description"].as_str().is_some_and(|d| d.len() > 20), "{name} needs a description");
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
            assert!(page.contains(&format!("  {name}: ")) || page.contains(&format!("  async {name}(")), "agent.js does not do {name}");
        }
    }

    #[test]
    fn answers_initialize_and_lists_tools_without_an_editor() {
        let mut s = Server { link: None };
        let init = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(s.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let list = s.handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), tools().len());
        let bad = s.handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
        let unknown = s.handle(&json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "nope"}})).unwrap();
        assert_eq!(unknown["result"]["isError"], true);
    }

    #[test]
    fn pictures_become_image_content() {
        let c = content(json!({"view": "top", "image": "iVBOR"}));
        assert_eq!(c["content"][0]["type"], "text");
        assert_eq!(c["content"][1]["type"], "image");
        assert_eq!(c["content"][1]["mimeType"], "image/png");
        assert_eq!(content(json!({"image": "x"}))["content"].as_array().unwrap().len(), 1);
    }
}
