//! The shared commands. They live in a module, not the crate's root, because Tauri's command
//! macro exports helper macros that clash with the functions' own names at a library's root.

use crate::{native, Engine, Recovery};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

pub fn header(request: &Request<'_>, name: &str) -> Result<String, String> {
    let raw = request.headers().get(name).and_then(|v| v.to_str().ok()).ok_or(format!("missing {name}"))?;
    Ok(percent_decode(raw))
}

/// `encodeURIComponent`, undone (headers carry paths that may not be ASCII).
pub fn percent_decode(s: &str) -> String {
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

pub fn body(request: &Request<'_>) -> Vec<u8> {
    match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        InvokeBody::Json(v) => serde_json::to_vec(v).unwrap_or_default(),
    }
}

// --- the engine ------------------------------------------------------------------------------

#[tauri::command]
pub async fn engine_call(request: Request<'_>, engine: State<'_, Engine>) -> Result<Response, String> {
    let cmd = header(&request, "x-cmd")?;
    let call = header(&request, "x-call")?.parse().unwrap_or(0);
    let out = engine.call(&cmd, call, &body(&request)).await?;
    Ok(Response::new(out.into_bytes()))
}

#[tauri::command]
pub fn engine_cancel(engine: State<'_, Engine>) {
    engine.restart();
}

/// Free and total memory of this computer in bytes, and the engine's allowance in GB (for the
/// question past the allowance).
#[tauri::command]
pub fn memory_info() -> (u64, u64, f64) {
    let (free, total) = native::memory();
    let ask = std::env::var("THREEDTOOLS_MEMORY_ASK_GB").ok().and_then(|s| s.parse().ok()).unwrap_or(8.0);
    (free, total, ask)
}

// --- dialogs ---------------------------------------------------------------------------------

pub fn path_text(p: tauri_plugin_dialog::FilePath) -> Option<String> {
    p.into_path().ok().map(|p| p.to_string_lossy().into_owned())
}

pub async fn pick_one(window: &WebviewWindow, title: &str, name: &str, extensions: &[&str], all: bool) -> Option<String> {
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
pub async fn open_image_dialog(window: WebviewWindow) -> Option<String> {
    let ext = ["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "svg"];
    pick_one(&window, "Open a picture or SVG", "Pictures and SVG", &ext, false).await
}

#[tauri::command]
pub async fn open_file_dialog(window: WebviewWindow, title: Option<String>, name: Option<String>, extensions: Vec<String>) -> Option<String> {
    let ext: Vec<&str> = extensions.iter().map(String::as_str).collect();
    pick_one(&window, title.as_deref().unwrap_or("Open a file"), name.as_deref().unwrap_or("Files"), &ext, true).await
}

pub async fn save_as(window: &WebviewWindow, title: &str, file_name: &str, filters: &[(&str, &[&str])]) -> Option<String> {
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
pub async fn save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Export", &name, &[("3MF (separate objects)", &["3mf"]), ("STL", &["stl"])]).await
}

/// Where to save a text file (a dome's cut list).
#[tauri::command]
pub async fn text_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Save", &name, &[("Text", &["txt"])]).await
}

#[tauri::command]
pub async fn pose_save_dialog(window: WebviewWindow, name: String) -> Option<String> {
    save_as(&window, "Export pose", &name, &[("3DTools pose", &["pose.json", "json"])]).await
}

/// Where "My poses" (the pose editor's library) is kept: poses.json in the app's data folder.
#[tauri::command]
pub fn poses_path(app: tauri::AppHandle) -> String {
    let data = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("3DTools"));
    let _ = std::fs::create_dir_all(&data);
    data.join("poses.json").to_string_lossy().into_owned()
}

/// Add `line` (with the time) to errors.log in the app's data folder: what went wrong in the page,
/// kept where it can be read after the fact. Past 1 MB the older half is let go.
#[tauri::command]
pub fn log_error(app: tauri::AppHandle, line: String) {
    use std::io::Write;
    let data = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("3DTools"));
    let _ = std::fs::create_dir_all(&data);
    let path = data.join("errors.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        if let Ok(old) = std::fs::read(&path) {
            let _ = std::fs::write(&path, &old[old.len() / 2..]);
        }
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{secs}] {}", line.replace('\n', "\n    "));
    }
}

/// A question with up to three answers: the index of the one chosen (the last on closing it).
#[tauri::command]
pub async fn confirm(window: WebviewWindow, message: String, detail: String, buttons: Vec<String>, warning: Option<bool>) -> usize {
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
pub fn project_write(request: Request<'_>) -> Result<String, String> {
    let file = header(&request, "x-path")?;
    let tmp = format!("{file}.saving");
    std::fs::write(&tmp, body(&request)).map_err(|e| format!("Could not write {file}: {e}"))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("Could not write {file}: {e}"))?;
    Ok(file)
}

#[tauri::command]
pub fn project_read(path: String) -> Result<Response, String> {
    std::fs::read(&path).map(Response::new).map_err(|e| format!("Could not read {path}: {e}"))
}

// --- unsaved work kept safe ----------------------------------------------------------------------

#[tauri::command]
pub fn recovery_write(request: Request<'_>, recovery: State<'_, Recovery>) -> Result<(), String> {
    recovery.write(&body(&request))
}

#[tauri::command]
pub fn recovery_clear(recovery: State<'_, Recovery>) {
    recovery.clear();
}

/// Work left unsaved by an editor that stopped without closing: (file, ms since 1970), newest
/// first. None at the start of a scripted run, which must not stop on the question.
#[tauri::command]
pub fn recovery_left_over(recovery: State<'_, Recovery>, startup: bool) -> Vec<(String, u64)> {
    if startup && std::env::var("THREEDTOOLS_EDITOR_SCRIPT").is_ok() {
        return Vec::new();
    }
    recovery.left_over()
}

#[tauri::command]
pub fn recovery_discard(recovery: State<'_, Recovery>, file: String) -> Result<(), String> {
    recovery.discard(&file)
}

/// Files named on the command line (a project double-clicked in Explorer, or models dropped on
/// the program's icon), for the page to open once it is up.
#[tauri::command]
pub fn startup_files() -> Vec<String> {
    std::env::args().skip(1).filter(|a| !a.starts_with("--") && std::path::Path::new(a).is_file()).collect()
}

/// Links (the Sources page) open in the browser, never in the editor's window.
#[tauri::command]
pub fn open_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only web links open".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

