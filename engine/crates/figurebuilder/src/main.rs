//! 3DTools FigureBuilder, one program: the window (Tauri, showing editor/renderer/figurebuilder.html)
//! and, run with `--engine`, the engine process that window starts. The engine is the same one
//! 3DTools runs (the sidecar crate), and the window-side commands are shared with 3DTools through
//! the apphost crate, so the two programs build figures the same way.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use apphost::{native, save_as, Engine, Recovery};
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const FIGURE_EXT: &str = "figure";

#[tauri::command]
async fn figure_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Save figure", &name, &[("FigureBuilder figure", &[FIGURE_EXT])]).await
}

#[tauri::command]
async fn sheet_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Save the measurements", &name, &[("Spreadsheet (CSV)", &["csv"]), ("Text", &["txt"])]).await
}

#[tauri::command]
async fn glb_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Export a rigged model", &name, &[("glTF binary, rigged (.glb)", &["glb"])]).await
}

#[tauri::command]
async fn figure_open_dialog(window: WebviewWindow) -> Option<String> {
    apphost::pick_one(&window, "Open a figure", "FigureBuilder figure", &[FIGURE_EXT], false).await
}

/// Close the window for good (the page has asked about unsaved changes already).
#[tauri::command]
fn exit_app(app: tauri::AppHandle, engine: State<'_, Engine>, recovery: State<'_, Recovery>) {
    recovery.finish();
    engine.stop();
    app.exit(0);
}

/// Development aid, end of a scripted run: print what the script returned, save a screenshot
/// to THREEDTOOLS_EDITOR_SHOT if asked, and quit.
#[tauri::command]
fn dev_done(window: WebviewWindow, engine: State<'_, Engine>, recovery: State<'_, Recovery>, result: String) {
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
    engine.stop();
    window.app_handle().exit(0);
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--engine") {
        return sidecar::run();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            apphost::cmd::engine_call,
            apphost::cmd::engine_cancel,
            apphost::cmd::memory_info,
            apphost::cmd::open_file_dialog,
            apphost::cmd::save_dialog,
            apphost::cmd::pose_save_dialog,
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
            figure_save_dialog,
            figure_open_dialog,
            sheet_save_dialog,
            glb_save_dialog,
            exit_app,
            dev_done
        ])
        .setup(|app| {
            app.manage(Engine::new(app.handle().clone()));
            let data = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("3DTools FigureBuilder"));
            app.manage(Recovery::new(data.join("recovery")));
            let script = std::env::var("THREEDTOOLS_EDITOR_SCRIPT").ok();
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("figurebuilder.html".into()))
                .title("3DTools FigureBuilder")
                .inner_size(1400.0, 900.0)
                .min_inner_size(900.0, 600.0)
                .background_color(tauri::window::Color(0x1d, 0x20, 0x26, 0xff))
                .on_page_load(move |w, payload| {
                    // Development aid, as in 3DTools: THREEDTOOLS_EDITOR_SCRIPT is the body of an
                    // async function run in the page once it has loaded.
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
        .expect("FigureBuilder could not start");
}
