//! The 3DTools editor, one program: the window (Tauri, showing the page in editor/renderer) and,
//! run with `--engine`, the engine process that window starts (the sidecar crate).
//!
//! The page reaches this through `window.host` (editor/renderer/host.js), which calls the
//! commands below. Meshes and projects cross as JSON text in raw request and response bodies,
//! with arrays in base64, so nothing large is parsed here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod engine;
mod mcp;
mod native;
mod recovery;

use engine::Engine;
use recovery::Recovery;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

const PROJECT_EXT: &str = "3dtools";

fn header(request: &Request<'_>, name: &str) -> Result<String, String> {
    let raw = request.headers().get(name).and_then(|v| v.to_str().ok()).ok_or(format!("missing {name}"))?;
    Ok(percent_decode(raw))
}

/// `encodeURIComponent`, undone (headers carry paths that may not be ASCII).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn body(request: &Request<'_>) -> Vec<u8> {
    match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        InvokeBody::Json(v) => serde_json::to_vec(v).unwrap_or_default(),
    }
}

// --- the engine ------------------------------------------------------------------------------

#[tauri::command]
async fn engine_call(request: Request<'_>, engine: State<'_, Engine>) -> Result<Response, String> {
    let cmd = header(&request, "x-cmd")?;
    let call = header(&request, "x-call")?.parse().unwrap_or(0);
    let out = engine.call(&cmd, call, &body(&request)).await?;
    Ok(Response::new(out.into_bytes()))
}

#[tauri::command]
fn engine_cancel(engine: State<'_, Engine>) {
    engine.restart();
}

/// Free and total memory of this computer in bytes, and the engine's allowance in GB (for the
/// question past the allowance).
#[tauri::command]
fn memory_info() -> (u64, u64, f64) {
    let (free, total) = native::memory();
    let ask = std::env::var("THREEDTOOLS_MEMORY_ASK_GB").ok().and_then(|s| s.parse().ok()).unwrap_or(8.0);
    (free, total, ask)
}

// --- dialogs ---------------------------------------------------------------------------------

fn path_text(p: tauri_plugin_dialog::FilePath) -> Option<String> {
    p.into_path().ok().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
async fn open_dialog(window: WebviewWindow) -> Vec<String> {
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Open models")
        .add_filter("Models and projects", &["stl", "3mf", "obj", "step", "stp", PROJECT_EXT])
        .pick_files(move |f| {
            let _ = tx.send(f);
        });
    rx.await.ok().flatten().unwrap_or_default().into_iter().filter_map(path_text).collect()
}

async fn pick_one(window: &WebviewWindow, title: &str, name: &str, extensions: &[&str], all: bool) -> Option<String> {
    let (tx, rx) = oneshot::channel();
    let mut d = window.dialog().file().set_parent(window).set_title(title).add_filter(name, extensions);
    if all {
        d = d.add_filter("All files", &["*"]);
    }
    d.pick_file(move |f| {
        let _ = tx.send(f);
    });
    rx.await.ok().flatten().and_then(path_text)
}

#[tauri::command]
async fn open_image_dialog(window: WebviewWindow) -> Option<String> {
    let ext = ["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "svg"];
    pick_one(&window, "Open a picture or SVG", "Pictures and SVG", &ext, false).await
}

#[tauri::command]
async fn open_file_dialog(window: WebviewWindow, title: Option<String>, name: Option<String>, extensions: Vec<String>) -> Option<String> {
    let ext: Vec<&str> = extensions.iter().map(String::as_str).collect();
    pick_one(&window, title.as_deref().unwrap_or("Open a file"), name.as_deref().unwrap_or("Files"), &ext, true).await
}

async fn save_as(window: &WebviewWindow, title: &str, file_name: &str, filters: &[(&str, &[&str])]) -> Option<String> {
    let (tx, rx) = oneshot::channel();
    let mut d = window.dialog().file().set_parent(window).set_title(title).set_file_name(file_name);
    for (name, ext) in filters {
        d = d.add_filter(*name, ext);
    }
    d.save_file(move |f| {
        let _ = tx.send(f);
    });
    rx.await.ok().flatten().and_then(path_text)
}

#[tauri::command]
async fn save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Export", &name, &[("3MF (separate objects)", &["3mf"]), ("STL", &["stl"])]).await
}

#[tauri::command]
async fn project_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Save project", &name, &[("3DTools project", &[PROJECT_EXT])]).await
}

#[tauri::command]
async fn pose_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Export pose", &name, &[("3DTools pose", &["pose.json", "json"])]).await
}

/// Where "My poses" (the pose editor's library) is kept: poses.json in the app's data folder.
#[tauri::command]
fn poses_path(app: tauri::AppHandle) -> String {
    let data = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("3DTools"));
    let _ = std::fs::create_dir_all(&data);
    data.join("poses.json").to_string_lossy().into_owned()
}

/// A question with up to three answers: the index of the one chosen (the last on closing it).
#[tauri::command]
async fn confirm(window: WebviewWindow, message: String, detail: String, buttons: Vec<String>, warning: Option<bool>) -> usize {
    let b = |i: usize| buttons.get(i).cloned().unwrap_or_default();
    let kind = match buttons.len() {
        0 | 1 => MessageDialogButtons::OkCustom(b(0)),
        2 => MessageDialogButtons::OkCancelCustom(b(0), b(1)),
        _ => MessageDialogButtons::YesNoCancelCustom(b(0), b(1), b(2)),
    };
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .message(detail)
        .title(message)
        .kind(if warning.unwrap_or(false) { MessageDialogKind::Warning } else { MessageDialogKind::Info })
        .buttons(kind)
        .parent(&window)
        .show_with_result(move |r| {
            let _ = tx.send(r);
        });
    let last = buttons.len().saturating_sub(1);
    match rx.await.unwrap_or_default() {
        MessageDialogResult::Custom(label) => buttons.iter().position(|x| *x == label).unwrap_or(last),
        MessageDialogResult::Yes | MessageDialogResult::Ok => 0,
        MessageDialogResult::No if buttons.len() > 2 => 1,
        _ => last,
    }
}

// --- projects --------------------------------------------------------------------------------

/// Write the project (JSON text in the body) to the file in "x-path": to a temporary file first,
/// so a failed save never leaves a half-written project behind.
#[tauri::command]
fn project_write(request: Request<'_>) -> Result<String, String> {
    let file = header(&request, "x-path")?;
    let tmp = format!("{file}.saving");
    std::fs::write(&tmp, body(&request)).map_err(|e| format!("Could not write {file}: {e}"))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("Could not write {file}: {e}"))?;
    Ok(file)
}

#[tauri::command]
fn project_read(path: String) -> Result<Response, String> {
    std::fs::read(&path).map(Response::new).map_err(|e| format!("Could not read {path}: {e}"))
}

// --- unsaved work kept safe ----------------------------------------------------------------------

#[tauri::command]
fn recovery_write(request: Request<'_>, recovery: State<'_, Recovery>) -> Result<(), String> {
    recovery.write(&body(&request))
}

#[tauri::command]
fn recovery_clear(recovery: State<'_, Recovery>) {
    recovery.clear();
}

/// Work left unsaved by an editor that stopped without closing: (file, ms since 1970), newest
/// first. None at the start of a scripted run, which must not stop on the question.
#[tauri::command]
fn recovery_left_over(recovery: State<'_, Recovery>, startup: bool) -> Vec<(String, u64)> {
    if startup && std::env::var("THREEDTOOLS_EDITOR_SCRIPT").is_ok() {
        return Vec::new();
    }
    recovery.left_over()
}

#[tauri::command]
fn recovery_discard(recovery: State<'_, Recovery>, file: String) -> Result<(), String> {
    recovery.discard(&file)
}

// --- the agent (agent.rs: 3DTools --mcp drives the window through the page) ---------------------

/// The agent bridge, when it started (not in scripted runs, unless they set THREEDTOOLS_AGENT_DIR).
struct Agent(Option<std::sync::Arc<agent::Bridge>>);

impl Agent {
    fn finish(&self) {
        if let Some(b) = &self.0 {
            b.finish();
        }
    }
}

/// The page is listening for the agent's calls.
#[tauri::command]
fn agent_ready(agent: State<'_, Agent>) {
    if let Some(b) = &agent.0 {
        b.set_ready();
    }
}

/// The page has an agent call (until it says so, the call is sent again).
#[tauri::command]
fn agent_received(agent: State<'_, Agent>, call: u64) {
    if let Some(b) = &agent.0 {
        b.received(call);
    }
}

/// The page's answer to an agent call ("x-call"): JSON text in the body.
#[tauri::command]
fn agent_reply(request: Request<'_>, agent: State<'_, Agent>) -> Result<(), String> {
    let call = header(&request, "x-call")?.parse().map_err(|_| "bad x-call")?;
    if let Some(b) = &agent.0 {
        b.reply(call, &String::from_utf8_lossy(&body(&request)));
    }
    Ok(())
}

// --- the rest ---------------------------------------------------------------------------------

/// Files named on the command line (a project double-clicked in Explorer, or models dropped on
/// the program's icon), for the page to open once it is up.
#[tauri::command]
fn startup_files() -> Vec<String> {
    std::env::args().skip(1).filter(|a| !a.starts_with("--") && std::path::Path::new(a).is_file()).collect()
}

/// Links (the Sources page) open in the browser, never in the editor's window.
#[tauri::command]
fn open_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only web links open".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Close the window for good (the page has asked about unsaved changes already).
#[tauri::command]
fn exit_app(app: tauri::AppHandle, engine: State<'_, Engine>, recovery: State<'_, Recovery>, agent: State<'_, Agent>) {
    recovery.finish();
    agent.finish();
    engine.stop();
    app.exit(0);
}

/// Development aid, end of a scripted run: print what the script returned, save a screenshot
/// to THREEDTOOLS_EDITOR_SHOT if asked, and quit.
#[tauri::command]
fn dev_done(window: WebviewWindow, engine: State<'_, Engine>, recovery: State<'_, Recovery>, agent: State<'_, Agent>, result: String) {
    println!("[script] {result}");
    if let Ok(path) = std::env::var("THREEDTOOLS_EDITOR_SHOT") {
        std::thread::sleep(std::time::Duration::from_millis(400));
        if let Ok(hwnd) = window.hwnd() {
            if let Err(e) = native::screenshot(hwnd.0 as isize, &path) {
                println!("[screenshot error] {e}");
            }
        }
    }
    recovery.finish();
    agent.finish();
    engine.stop();
    window.app_handle().exit(0);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--engine") => return sidecar::run(),
        Some("--mcp") => return mcp::run(),
        _ => {}
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            engine_call,
            engine_cancel,
            memory_info,
            open_dialog,
            open_image_dialog,
            open_file_dialog,
            save_dialog,
            project_save_dialog,
            pose_save_dialog,
            poses_path,
            confirm,
            project_write,
            project_read,
            recovery_write,
            recovery_clear,
            recovery_left_over,
            recovery_discard,
            startup_files,
            open_url,
            agent_ready,
            agent_received,
            agent_reply,
            exit_app,
            dev_done
        ])
        .setup(|app| {
            app.manage(Engine::new(app.handle().clone()));
            let data = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("3DTools"));
            app.manage(Recovery::new(data.join("recovery")));
            let script = std::env::var("THREEDTOOLS_EDITOR_SCRIPT").ok();
            let bridge = if script.is_none() || std::env::var_os("THREEDTOOLS_AGENT_DIR").is_some() { agent::Bridge::start(app.handle().clone()) } else { None };
            app.manage(Agent(bridge));
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("3DTools Editor")
                .inner_size(1400.0, 900.0)
                .min_inner_size(900.0, 600.0)
                .background_color(tauri::window::Color(0x1d, 0x20, 0x26, 0xff))
                .on_page_load(move |w, payload| {
                    // Development aid: THREEDTOOLS_EDITOR_SCRIPT is the body of an async function
                    // run in the page once it has loaded; what it returns is printed (dev_done).
                    if let (Some(path), tauri::webview::PageLoadEvent::Finished) = (&script, payload.event()) {
                        let body = std::fs::read_to_string(path).unwrap_or_else(|e| format!("throw new Error({:?})", e.to_string()));
                        let js = format!(
                            "setTimeout(async () => {{ let r; try {{ r = await (async () => {{\n{body}\n}})(); }} \
                             catch (e) {{ r = {{ scriptError: String((e && e.stack) || e) }}; }} \
                             window.__TAURI__.core.invoke('dev_done', {{ result: JSON.stringify(r === undefined ? null : r) }}); }}, 500);"
                        );
                        let _ = w.eval(&js);
                    }
                })
                .build()?;
            // Closing asks the page first: it knows whether there are unsaved changes.
            let w = window.clone();
            let scripted = std::env::var("THREEDTOOLS_EDITOR_SCRIPT").is_ok();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if !scripted {
                        api.prevent_close();
                        let _ = w.emit("close-requested", ());
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the editor could not start");
}
