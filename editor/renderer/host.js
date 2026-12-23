// window.host: what the page asks of the program around it (engine/crates/editor, a Tauri app):
// engine calls, file dialogs, projects, questions, dropped files and closing. Loaded before app.js.
//
// Meshes cross as base64 in JSON text, sent and received as raw bytes so the program only passes
// them on. The page gets typed arrays: vertices marked "f8" (what the engine sends and projects
// keep) also come as `exact`, a Float64Array; drawing uses the float32 copy, saving and handing
// meshes back to the engine use the exact one.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const PROJECT_EXT = '3dtools';

// --- base64 <-> bytes ------------------------------------------------------------------------

function fromBase64(s) {
  if (Uint8Array.fromBase64) return Uint8Array.fromBase64(s);
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function toBase64(view) {
  const bytes = new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  if (bytes.toBase64) return bytes.toBase64();
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

const aligned = (s) => fromBase64(s).buffer;   // a fresh buffer, so any typed array fits it

function decodeMeshes(value) {
  if (Array.isArray(value)) return value.map(decodeMeshes);
  if (value && typeof value === 'object') {
    if (typeof value.vertices === 'string' && typeof value.triangles === 'string') {
      const bytes = aligned(value.vertices);
      if (value.precision === 'f8') {
        value.exact = new Float64Array(bytes);
        value.vertices = Float32Array.from(value.exact);
      } else {
        value.vertices = new Float32Array(bytes);
      }
      delete value.precision;
      value.triangles = new Uint32Array(aligned(value.triangles));
    } else if (typeof value.faces === 'string') {   // a list of triangle indices
      value.faces = new Uint32Array(aligned(value.faces));
    } else {
      for (const k of Object.keys(value)) value[k] = decodeMeshes(value[k]);   // e.g. a cut's halves
    }
  }
  return value;
}

function encodeArgs(args) {
  const out = { ...args };
  if (out.vertices instanceof Float64Array) out.precision = 'f8';
  for (const key of ['vertices', 'triangles']) {
    if (ArrayBuffer.isView(out[key])) out[key] = toBase64(out[key]);
  }
  return out;
}

const text = new TextEncoder();
const parse = (buffer) => JSON.parse(new TextDecoder().decode(buffer));
const errorText = (err) => String(err?.message ?? err);

// --- the engine -------------------------------------------------------------------------------

let nextCall = 1;
const progressHandlers = new Map();
listen('engine-progress', ({ payload }) => {
  const h = progressHandlers.get(payload.call);
  if (h) h(payload.value, payload.detail ?? undefined);
});

async function engineCall(cmd, args, onProgress) {
  const call = nextCall++;
  if (onProgress) progressHandlers.set(call, onProgress);
  try {
    const raw = await invoke('engine_call', text.encode(JSON.stringify(encodeArgs(args || {}))),
      { headers: { 'x-cmd': encodeURIComponent(cmd), 'x-call': String(call) } });
    return decodeMeshes(parse(raw));
  } catch (err) {
    throw new Error(errorText(err));
  } finally {
    progressHandlers.delete(call);
  }
}

async function confirm(message, detail, buttons, warning = false) {
  return invoke('confirm', { message, detail, buttons, warning });
}

// A step that would need more memory than the engine is allowed stops before allocating it and
// asks; on Continue the command runs again with that much approved.
async function call(cmd, args, onProgress) {
  for (;;) {
    try {
      return await engineCall(cmd, args, onProgress);
    } catch (err) {
      const m = /^NEEDS_MEMORY (\d+) ([\s\S]*)$/.exec(err.message);
      if (!m) throw err;
      const gb = (n) => (n / 2 ** 30).toFixed(1);
      const [free, total, askGb] = await invoke('memory_info');
      const answer = await confirm(`This needs about ${gb(Number(m[1]))} GB of memory`,
        `${m[2]}.\n\nThe engine normally stays under ${askGb} GB. This computer has `
        + `${gb(free)} GB free of ${gb(total)} GB.`, ['Continue', 'Cancel'], true);
      if (answer !== 0) throw new Error(`Cancelled: it needed about ${gb(Number(m[1]))} GB of memory`);
      args = { ...args, _memory_ok: Number(m[1]) };
    }
  }
}

// --- projects: one JSON file holding the scene, each mesh's arrays as base64 ------------------

/** The project as the bytes of its file. */
function encodeProject(project) {
  const meshes = project.meshes.map((m) => ({
    ...m,
    ...(m.vertices instanceof Float64Array ? { precision: 'f8' } : {}),
    vertices: toBase64(m.vertices),
    triangles: toBase64(m.triangles),
  }));
  return text.encode(JSON.stringify({ ...project, meshes }));
}

async function writeProject(file, project) {
  try {
    return await invoke('project_write', encodeProject(project), { headers: { 'x-path': encodeURIComponent(file) } });
  } catch (err) { throw new Error(errorText(err)); }
}

async function readProject(file) {
  let project;
  try { project = parse(await invoke('project_read', { path: file })); } catch (err) { throw new Error(errorText(err)); }
  const name = file.split(/[\\/]/).pop();
  if (project.format !== '3dtools-project') throw new Error(`${name} is not a 3DTools project`);
  if (project.version > 2) throw new Error(`${name} was saved by a newer 3DTools; update to open it`);
  return decodeMeshes(project);
}

// --- unsaved work kept safe (see recovery.rs) --------------------------------------------------

async function writeRecovery(project) {
  try { await invoke('recovery_write', encodeProject(project)); } catch (err) { throw new Error(errorText(err)); }
}

// --- dropped files, closing, links -------------------------------------------------------------

const dropHandlers = [];
window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  for (const h of dropHandlers) h(payload.type, payload.paths || []);
});

let closeGuard = async () => true;
listen('close-requested', async () => {
  let ok = true;
  try { ok = await closeGuard(); } catch (err) { console.error(err); }
  if (ok) invoke('exit_app');
});

// Web links (the Sources page) open in the browser, never in the editor's window.
document.addEventListener('click', (e) => {
  const a = e.target.closest?.('a[href]');
  if (!a || !/^https?:\/\//.test(a.href)) return;
  e.preventDefault();
  invoke('open_url', { url: a.href }).catch((err) => console.error(err));
}, true);

window.host = {
  call,
  cancel: () => invoke('engine_cancel'),
  openDialog: () => invoke('open_dialog'),
  openImageDialog: () => invoke('open_image_dialog'),
  openFileDialog: (title, name, extensions) => invoke('open_file_dialog', { title, name, extensions: (extensions || []).map(String) }),
  saveDialog: (name) => invoke('save_dialog', { name }),
  projectSaveDialog: (name) => invoke('project_save_dialog', { name: name || `project.${PROJECT_EXT}` }),
  writeProject,
  /** Pose files (the pose editor): a save dialog, and where "My poses" is kept. */
  poseSaveDialog: (name) => invoke('pose_save_dialog', { name }),
  /** Where to save a text file (a dome's cut list). */
  textSaveDialog: (name) => invoke('text_save_dialog', { name }),
  posesPath: () => invoke('poses_path'),
  logError: (line) => invoke('log_error', { line }).catch(() => {}),
  // 3DTools FigureBuilder only (its own program has these commands)
  figureSaveDialog: (name) => invoke('figure_save_dialog', { name }),
  figureOpenDialog: () => invoke('figure_open_dialog'),
  sheetSaveDialog: (name) => invoke('sheet_save_dialog', { name }),
  glbSaveDialog: (name) => invoke('glb_save_dialog', { name }),
  /** A text file's contents, or null when it isn't there or can't be read. */
  readText: async (file) => { try { return new TextDecoder().decode(await invoke('project_read', { path: file })); } catch { return null; } },
  /** Write a text file (whole, or not at all). */
  writeText: async (file, content) => {
    try { return await invoke('project_write', text.encode(content), { headers: { 'x-path': encodeURIComponent(file) } }); } catch (err) { throw new Error(errorText(err)); }
  },
  readProject,
  writeRecovery,
  clearRecovery: () => invoke('recovery_clear'),
  /** [[file, ms since 1970], ...]: work an editor that crashed left unsaved, newest first. */
  leftOverRecovery: (startup = false) => invoke('recovery_left_over', { startup }),
  discardRecovery: (file) => invoke('recovery_discard', { file }),
  /** Files named on the command line (a project double-clicked in Explorer). */
  startupFiles: () => invoke('startup_files'),
  confirm: (message, detail, buttons) => confirm(message, detail, buttons),
  /** Close for good, without asking (the caller has made sure nothing unsaved is lost). */
  exit: () => invoke('exit_app'),
  /** The agent's calls (agent.js) are being listened for. */
  agentReady: () => invoke('agent_ready'),
  /** Agent call `call` has arrived (the window sends it again until told). */
  agentReceived: (call) => invoke('agent_received', { call }),
  /** The answer to agent call `call`: { result } or { error } (sent as JSON text: a picture can be large). */
  agentReply: (call, reply) => invoke('agent_reply', text.encode(JSON.stringify(reply)), { headers: { 'x-call': String(call) } }),
  on: (event, fn) => listen(event, ({ payload }) => fn(payload)),
  /** fn(type, paths) for files dragged over the window: type is 'enter', 'over', 'drop' or 'leave'. */
  onFileDrop: (fn) => dropHandlers.push(fn),
  /** fn() -> true to let the window close (asked when the user closes it). */
  setCloseGuard: (fn) => { closeGuard = fn; },
};
