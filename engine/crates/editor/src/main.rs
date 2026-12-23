//! The 3DTools editor, one program: the window (Tauri, showing the page in editor/renderer) and,
//! run with `--engine`, the engine process that window starts (the sidecar crate).
//!
//! The page reaches this through `window.host` (editor/renderer/host.js), which calls the
//! commands below. Meshes and projects cross as JSON text in raw request and response bodies,
//! with arrays in base64, so nothing large is parsed here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod mcp;

use apphost::{body, header, native, path_text, save_as, Engine, Recovery};
use tauri::ipc::Request;
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

const PROJECT_EXT: &str = "3dtools";

#[tauri::command]
async fn open_dialog(window: WebviewWindow) -> Vec<String> {
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Open models")
        .add_filter("Models, projects and figures", &["stl", "3mf", "obj", "step", "stp", PROJECT_EXT, "figure"])
        .pick_files(move |f| {
            let _ = tx.send(f);
        });
    rx.await.ok().flatten().unwrap_or_default().into_iter().filter_map(path_text).collect()
}

#[tauri::command]
async fn project_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Save project", &name, &[("3DTools project", &[PROJECT_EXT])]).await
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
            apphost::cmd::engine_call,
            apphost::cmd::engine_cancel,
            apphost::cmd::memory_info,
            open_dialog,
            apphost::cmd::open_image_dialog,
            apphost::cmd::open_file_dialog,
            apphost::cmd::save_dialog,
            project_save_dialog,
            apphost::cmd::pose_save_dialog,
            apphost::cmd::text_save_dialog,
            apphost::cmd::poses_path,
            apphost::cmd::log_error,
            apphost::cmd::confirm,
            apphost::cmd::project_write,
            apphost::cmd::project_read,
            apphost::cmd::recovery_write,
            apphost::cmd::recovery_clear,
            apphost::cmd::recovery_left_over,
            apphost::cmd::recovery_discard,
            apphost::cmd::startup_files,
            apphost::cmd::open_url,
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
