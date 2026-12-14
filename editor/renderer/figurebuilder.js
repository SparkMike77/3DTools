// 3DTools FigureBuilder: the page. One humanoid body per figure, its proportions set by the
// sliders on the left (docs: docs/figurebuilder/). It shares the engine, the 3D view and the look
// with 3DTools (engine.js, viewport.js, host.js, style.css).
//
// A figure is the settings of 3DTools's figure maker ("figure"), never a mesh: the body is made by
// the same maker from the same rigged model, so 3DTools can rebuild it with its skeleton intact
// and dress it. A .figure file holds those settings.
import * as THREE from 'three';
import { Viewport } from './viewport.js';
import * as engine from './engine.js';
import { openPoseEditor, closePoseEditor, poseEditorProbe } from './poseeditor.js';

const host = window.host;
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

const MAKER = 'figure';
const FORMAT = '3dtools-figure';
const VERSION = 1;
const BODIES = { male: 'Male', female: 'Female', mannequin: 'Mannequin', mannequin_female: 'Female mannequin' };
/** The pose every new figure starts in. */
const A_POSE = 'a_pose';

/** The sliders, in their groups (the required list: docs/figurebuilder/design.md). Each is a
 * setting of the figure maker (its range comes from the maker, so the programs agree). `kind`:
 * length (cm or in) or mass (kg or lb) for a setting in those units; `measure`: a setting kept as
 * a share of the stock body's, shown as the body's own measurement (cm or in) that it sets. */
const GROUPS = [
  { title: 'Overall', sliders: [
    { key: 'height', kind: 'length', label: 'Overall height' },
    { key: 'weight', kind: 'mass' },
    { key: 'muscle' },
  ] },
  { title: 'Head', sliders: [
    { key: 'head', measure: 'head', label: 'Head diameter' },
    { key: 'head_length', measure: 'head_length' },
    { key: 'head_width', measure: 'head_width' },
  ] },
  { title: 'Face', sliders: [
    { key: 'eye_distance', measure: 'eye_distance', label: 'Eye distance (PD)' },
    { key: 'eye_height', measure: 'eye_height', label: 'Eye height (above the chin)' },
    { key: 'cheekbones', measure: 'cheekbones' },
    { key: 'jaw_width', measure: 'jaw_width' },
    { key: 'jaw_depth', measure: 'jaw_depth' },
  ] },
  { title: 'Arms', sliders: [
    { key: 'upper_arm', measure: 'upper_arm', label: 'Arm length (upper)' },
    { key: 'lower_arm', measure: 'lower_arm', label: 'Arm length (lower)' },
    { key: 'hands', measure: 'hands', label: 'Hand size (length)' },
    { key: 'hand_width', measure: 'hand_width' },
  ] },
  { title: 'Torso', sliders: [
    { key: 'torso', measure: 'torso' },
    { key: 'neck', measure: 'neck' },
    { key: 'shoulders', measure: 'shoulders', label: 'Shoulder size (span)' },
    { key: 'chest', measure: 'chest' },
    { key: 'bust', bust: true },
    { key: 'waist', measure: 'waist' },
    { key: 'hip', measure: 'hip' },
  ] },
  { title: 'Legs', sliders: [
    { key: 'upper_leg', measure: 'upper_leg', label: 'Leg length (upper)' },
    { key: 'thigh', measure: 'thigh', label: 'Leg diameter (upper)' },
    { key: 'lower_leg', measure: 'lower_leg', label: 'Leg length (lower)' },
    { key: 'calf', measure: 'calf', label: 'Leg diameter (lower)' },
    { key: 'foot_length', measure: 'foot_length' },
    { key: 'foot_width', measure: 'foot_width' },
  ] },
];
/** Settings that change the body's height unless it is held (see "Height follows lengths"). */
const LENGTHS = ['torso', 'upper_leg', 'lower_leg'];
/** Each body's own bust, on the maker's scale (100: the female body's). */
const OWN_BUST = { female: 100, mannequin_female: 60, male: 0, mannequin: 0 };

// --- view --------------------------------------------------------------------------------------

/** The floor under the figure, mm: wide enough for a full-size body seen from the front. */
const FLOOR = { width: 1000, depth: 1000 };
const vp = new Viewport($('#viewport'));
vp.setPlate(FLOOR.width, FLOOR.depth);
/** Where a full-size standing body will be, mm: the view starts framed on it. */
const STANDING = new THREE.Box3(new THREE.Vector3(-400, -300, 0), new THREE.Vector3(400, 300, 1850));
vp.setView('home', STANDING);
const material = new THREE.MeshStandardMaterial({ color: 0xc9b8a6, roughness: 0.75, metalness: 0.0 });

// --- status, busy, messages -------------------------------------------------------------------

let toastTimer = null;
function toast(msg, { error = false, ms = 6000 } = {}) {
  const el = $('#toast');
  el.textContent = msg;
  el.title = msg;
  el.className = error ? 'error' : '';
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, ms);
}

function fail(err) {
  if (err instanceof engine.Cancelled) { toast('Cancelled'); return; }
  console.error(err);
  toast(err.message || String(err), { error: true, ms: 12000 });
}

engine.setBusyListener((state) => {
  $('#busy').hidden = !state;
  if (!state) return;
  $('#busy-label').textContent = state.label;
  $('#busy-label').title = state.detail || '';
  const bar = $('#busy-progress');
  if (state.progress == null) bar.removeAttribute('value');
  else bar.value = state.progress;
});
$('#cancel-btn').addEventListener('click', () => engine.cancel());
host.on('engine-error', (msg) => toast(msg, { error: true, ms: 15000 }));

// --- units ------------------------------------------------------------------------------------

/** Lengths are shown in cm or inches, weights in kg or lb; figures are always kept and saved in
 * metric. */
let units = localStorage.getItem('fb-units') === 'in' ? 'in' : 'cm';
const CONVERT = {
  length: { cm: [1, 'cm', 1], in: [1 / 2.54, 'in', 0.1] },
  mass: { cm: [1, 'kg', 1], in: [2.2046226, 'lb', 1] },
};
/** [factor from metric, unit label, step] for a slider of `kind` in the current units. */
function shown(kind, metricUnit, metricStep) {
  const c = CONVERT[kind];
  return c ? c[units] : [1, metricUnit || '', metricStep];
}

function setUnits(u) {
  units = u;
  localStorage.setItem('fb-units', u);
  for (const b of $$('#units button')) b.classList.toggle('on', b.dataset.units === u);
  if (fig) { showSliders(); showTape(); }
}
for (const b of $$('#units button')) b.addEventListener('click', () => setUnits(b.dataset.units));

// --- the maker's settings -----------------------------------------------------------------------

let schema = null;   // the figure maker's parameters, by key

async function loadSchema() {
  const all = await engine.run('Reading the figure maker', 'makers', {});
  const m = all.find((x) => x.id === MAKER);
  if (!m) throw new Error('This engine has no figure maker');
  schema = new Map(m.params.map((p) => [p.key, p]));
}

// --- the figure (one per window) -------------------------------------------------------------

/** The figure open now: { params, file, changed }; null before one is chosen. */
let fig = null;
let shownMesh = null;

function figureName() {
  return fig?.file ? fig.file.split(/[\\/]/).pop().replace(/\.figure$/i, '') : (fig ? 'Untitled' : '');
}

function refreshTitle() {
  const name = figureName();
  document.title = name ? `${fig.changed ? '• ' : ''}${name} — 3DTools FigureBuilder` : '3DTools FigureBuilder';
  for (const b of $$('#save-menu button')) b.disabled = !fig;
  $('[data-action="pose"]').disabled = !fig;
}

function setChanged() {
  if (!fig) return;
  fig.changed = true;
  refreshTitle();
}

/** Ask before unsaved changes are lost: true to go ahead. */
async function dropChanges(what) {
  if (!fig?.changed) return true;
  const i = await host.confirm(`${what}?`, `${figureName()} has unsaved changes.`, ['Save', "Don't save", 'Cancel']);
  if (i === 0) return saveFigure();
  return i === 1;
}

/** A new figure on `body`, in the A-pose, with the maker's default proportions. */
function startFigure(body, params = null, file = null, scan = null) {
  closePoseEditor();
  const p = { body, pose: A_POSE };
  for (const g of GROUPS) for (const s of g.sliders) p[s.key] = schema.get(s.key).default;
  // the bust as the body has it, set on the female bodies
  p.bust = OWN_BUST[body] ?? 0;
  p.bust_on = body === 'female' || body === 'mannequin_female';
  fig = { params: params ? { ...p, ...params } : p, file, changed: false, scan: null };
  if (scan && fig.params.head_swap === 'scan') {
    fig.scan = { name: scan.name || 'scan', obj: scan.obj, mesh: objMesh(scan.obj), id: null, size: null };
    measureScan().then(() => showSliders());
  }
  $('#fb-choose').hidden = true;
  $('#fb-sliders').hidden = false;
  measures = {};
  showSliders();
  refreshTitle();
  rebuild(true).then(() => showSliders());
}

function chooseBody() {
  closePoseEditor();
  if ($('#fb-fit')) $('#fb-fit').hidden = true;
  fig = null;
  if (shownMesh) { vp.parts.remove(shownMesh); shownMesh.geometry.dispose(); shownMesh = null; vp.dirty = true; }
  $('#fb-choose').hidden = false;
  $('#fb-sliders').hidden = true;
  showTape();
  $('#status-text').textContent = 'Choose a body to start';
  refreshTitle();
}

async function newFigure() {
  if (!(await dropChanges('Start a new figure'))) return;
  chooseBody();
}

for (const b of $$('[data-body]')) b.addEventListener('click', () => startFigure(b.dataset.body));

// --- sliders ------------------------------------------------------------------------------------

/** Round a shown value to its step's places. */
function tidy(x, step) {
  const places = Math.max(0, -Math.floor(Math.log10(step || 1)));
  return Number(x.toFixed(places));
}

/** The body's measurements (metres, life size) as last built: what measured sliders show. */
let measures = {};
/** Each measured slider's row: { def, range, box, perCent } (cm per 1 % of its setting). */
let rows = [];
let dragging = false;
let heightFollows = false;

/** A slider with its number box on the right. A measured one shows the measurement its setting
 * gives, and a value typed in its box is reached by measuring again (girths aren't exactly in
 * proportion). */
function sliderRow(def) {
  const p = schema.get(def.key);
  const row = document.createElement('label');
  row.className = 'fb-slider';
  row.title = p.help || '';
  const caption = document.createElement('span');
  const range = document.createElement('input');
  range.type = 'range';
  const box = document.createElement('input');
  box.type = 'number';
  box.step = 'any';   // the box takes exact values, finer than the slider's steps
  box.dataset.key = def.key;
  const set = (key, value) => {
    const v = Math.min(schema.get(key).max, Math.max(schema.get(key).min, value));
    if (v === fig.params[key]) return false;
    fig.params[key] = v;
    setChanged();
    return true;
  };
  if (def.measure) {
    // in cm (or in): the measurement now, and what 1 % of the setting is worth
    const [factor, unit] = CONVERT.length[units];
    const cm = (measures[def.measure] ?? 0) * 100;
    const pct = fig.params[def.key];
    const perCent = pct > 0 ? cm / pct : 0;
    const step = units === 'in' ? 0.05 : 0.1;
    caption.innerHTML = `<b>${def.label || p.label}</b> (${unit})`;
    range.min = tidy(perCent * p.min * factor, step);
    range.max = tidy(perCent * p.max * factor, step);
    range.step = step;
    range.value = box.value = tidy(cm * factor, step / 10);
    const r = { def, range, box, perCent, factor };
    rows.push(r);
    range.addEventListener('input', () => {
      dragging = true;
      box.value = range.value;
      if (perCent > 0 && set(def.key, parseFloat(range.value) / factor / perCent)) rebuild({ lengths: LENGTHS.includes(def.key) });
    });
    range.addEventListener('change', async () => { dragging = false; await settled(); showSliders(); });
    box.addEventListener('change', async () => {
      // (the box is in cm or inches; measurements are in metres)
      const want = parseFloat(box.value) / factor / 100;
      if (!(want > 0)) return;
      await reach(def, want);
      showSliders();
    });
  } else if (def.bust) {
    caption.innerHTML = `<b>Bust size</b> (%)`;
    const on = document.createElement('input');
    on.type = 'checkbox';
    on.checked = !!fig.params.bust_on;
    on.title = 'Set the bust (off: the chest as the body is modelled)';
    caption.prepend(on);
    for (const el of [range, box]) { el.min = p.min; el.max = p.max; el.value = fig.params.bust; el.disabled = !on.checked; }
    range.step = p.step ?? 1;
    on.addEventListener('change', () => {
      fig.params.bust_on = on.checked;
      range.disabled = box.disabled = !on.checked;
      setChanged();
      rebuild();
    });
    range.addEventListener('input', () => { box.value = range.value; if (set('bust', parseFloat(range.value))) rebuild(); });
    box.addEventListener('change', () => {
      const v = parseFloat(box.value);
      if (Number.isFinite(v) && set('bust', v)) rebuild();
      box.value = range.value = fig.params.bust;
    });
  } else {
    const [factor, unit, stepShown] = shown(def.kind, p.unit, p.step);
    const step = def.kind ? stepShown : (p.step ?? 1);
    caption.innerHTML = `<b>${def.label || p.label}</b>${unit ? ` (${unit})` : ''}`;
    for (const el of [range, box]) {
      el.min = tidy(p.min * factor, step);
      el.max = tidy(p.max * factor, step);
      el.value = tidy(fig.params[def.key] * factor, Math.min(step, 0.1));
    }
    range.step = step;
    range.addEventListener('input', () => {
      dragging = true;
      box.value = range.value;
      if (set(def.key, parseFloat(range.value) / factor)) rebuild();
    });
    range.addEventListener('change', async () => { dragging = false; await settled(); showSliders(); });
    box.addEventListener('change', async () => {
      const v = parseFloat(box.value);
      if (Number.isFinite(v) && set(def.key, v / factor)) { rebuild(); await settled(); }
      showSliders();
    });
  }
  row.append(caption, range, box);
  return row;
}

/** Set a measured slider so the body measures `want` metres: the setting scaled by how far off it
 * is, measured again, a few times over (girths come out not quite in proportion). */
async function reach(def, want) {
  const p = schema.get(def.key);
  for (let i = 0; i < 5; i++) {
    const now = measures[def.measure];
    if (!(now > 0) || Math.abs(now - want) / want < 0.002) break;
    const v = Math.min(p.max, Math.max(p.min, fig.params[def.key] * want / now));
    if (v === fig.params[def.key]) break;
    fig.params[def.key] = v;
    setChanged();
    rebuild({ lengths: LENGTHS.includes(def.key) });
    await settled();
  }
  const got = measures[def.measure];
  if (got > 0 && Math.abs(got - want) / want >= 0.005) {
    const [factor, unit] = CONVERT.length[units];
    toast(`${def.label || p.label}: ${tidy(got * 100 * factor, 0.1)} ${unit} is as far as it goes`, { ms: 8000 });
  }
}

/** The measurements shown in the boxes, after a build (not while a slider is held: its rows'
 * ranges are rebuilt when it is let go). */
function refreshMeasures() {
  for (const r of rows) {
    if (document.activeElement === r.box) continue;
    const cm = (measures[r.def.measure] ?? 0) * 100;
    r.box.value = tidy(cm * r.factor, units === 'in' ? 0.005 : 0.01);
  }
}

function showSliders() {
  if (!fig) return;
  const holder = $('#fb-sliders');
  holder.replaceChildren();
  rows = [];
  const head = document.createElement('section');
  head.innerHTML = `<h2 class="fb-body-name"><span>${BODIES[fig.params.body] || fig.params.body}</span></h2>`
    + `<p class="muted small">${fig.params.pose === 'custom' ? 'Custom pose (Pose button to change it)' : 'A-pose (Pose button to pose it)'}</p>`;
  holder.append(head);
  for (const g of GROUPS) {
    const sec = document.createElement('section');
    const h = document.createElement('h2');
    h.textContent = g.title;
    sec.append(h);
    const scanned = fig.params.head_swap === 'scan' && fig.scan;
    if (g.title === 'Face' && scanned) continue;   // (the face is the scan's)
    if (g.title === 'Head') scanRows(sec);
    if (!(g.title === 'Head' && scanned)) for (const s of g.sliders) sec.append(sliderRow(s));
    if (g.title === 'Overall') {
      const lock = document.createElement('label');
      lock.className = 'check small';
      lock.title = 'Off: the height you set holds, and longer legs or torso make the rest of the body smaller. On: the height follows the legs and torso.';
      lock.innerHTML = '<input type="checkbox"> Height follows leg and torso lengths';
      const box = lock.querySelector('input');
      box.checked = heightFollows;
      box.addEventListener('change', () => { heightFollows = box.checked; });
      sec.append(lock);
      const fitBtn = document.createElement('button');
      fitBtn.className = 'fb-fit-open';
      fitBtn.textContent = 'Fit to a person\'s measurements…';
      fitBtn.title = 'Type a person\'s measurements and the sliders are set to match';
      fitBtn.addEventListener('click', openFit);
      sec.append(fitBtn);
    }
    holder.append(sec);
  }
}

// --- a scanned head -----------------------------------------------------------------------------

/** The scan's mesh as OBJ text (3DTools' frame: mm, Z up, facing -Y), what the maker reads and
 * the figure file keeps. */
function objText(vertices, triangles) {
  const lines = [];
  for (let i = 0; i < vertices.length; i += 3) lines.push(`v ${vertices[i].toFixed(4)} ${vertices[i + 1].toFixed(4)} ${vertices[i + 2].toFixed(4)}`);
  for (let i = 0; i < triangles.length; i += 3) lines.push(`f ${triangles[i] + 1} ${triangles[i + 1] + 1} ${triangles[i + 2] + 1}`);
  return lines.join('\n') + '\n';
}

/** OBJ text back to a mesh (vertices, triangles). */
function objMesh(text) {
  const v = [], t = [];
  for (const line of text.split('\n')) {
    if (line.startsWith('v ')) { const [, x, y, z] = line.split(/\s+/); v.push(+x, +y, +z); }
    else if (line.startsWith('f ')) { const f = line.trim().split(/\s+/).slice(1).map((x) => parseInt(x, 10) - 1); for (let k = 1; k + 1 < f.length; k++) t.push(f[0], f[k], f[k + 1]); }
  }
  return { vertices: new Float64Array(v), triangles: new Uint32Array(t) };
}

function hashOf(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 0x01000193) >>> 0; }
  return h.toString(16).padStart(8, '0');
}

/** The scan written where the maker reads it (this program's data folder): its path. */
async function scanFile(obj) {
  const dir = (await host.posesPath()).replace(/[\\/][^\\/]+$/, '');
  const path = `${dir}\\scan-${hashOf(obj)}.obj`;
  await host.writeText(path, obj);
  return path;
}

/** The scan in the engine (put back after a restart): its id. */
async function scanId() {
  const sc = fig.scan;
  if (sc.id != null) return sc.id;
  const r = await engine.run('Loading the scan', 'put', { vertices: sc.mesh.vertices, triangles: sc.mesh.triangles, name: sc.name });
  sc.id = r.id;
  return r.id;
}

const IDENTITY = new THREE.Matrix4().elements;

/** Take a mesh the engine returned as the scan (new or cleaned up), and show the figure with it. */
async function useScan(name, data) {
  const verts = data.exact || data.vertices;
  const obj = objText(verts, data.triangles);
  const first = fig.params.head_swap !== 'scan';
  fig.scan = { name, obj, mesh: { vertices: Float64Array.from(verts), triangles: Uint32Array.from(data.triangles) }, id: data.id ?? null, size: null };
  fig.params.head_file = await scanFile(obj);
  fig.params.head_swap = 'scan';
  if (first) Object.assign(fig.params, { head_true: true, head_size: 100, head_turn: 0, head_tilt: 0, head_lift: 0 });
  await measureScan();
  setChanged();
  showSliders();
  rebuild();
}

async function loadScan() {
  if (!fig) return;
  const path = await host.openFileDialog('Open a head scan', 'Head scans (STL, OBJ, 3MF)', ['stl', 'obj', '3mf']);
  if (!path) return;
  try {
    const objects = await engine.run('Opening the scan', 'open', { path });
    const list = Array.isArray(objects) ? objects : [objects];
    if (!list.length) throw new Error('The file has no mesh in it');
    // the biggest object in it (a scan with bits beside it)
    const m = list.reduce((a, b) => (b.triangles.length > a.triangles.length ? b : a));
    await useScan(path.split(/[\\/]/).pop(), m);
    toast(`Head scan ${fig.scan.name}: ${fig.scan.size ? `${tidy(fig.scan.size.circumference / 10, 0.1)} cm round` : 'loaded'}`);
  } catch (err) { fail(err); }
}

/** The scan's own measurements (mm): round the head, breadth and length. */
async function measureScan() {
  try {
    const r = await engine.run('Measuring the scan', 'head_measure', { item: { id: await scanId(), matrix: IDENTITY } });
    fig.scan.size = { circumference: r.circumference, breadth: r.breadth, length: r.length };
  } catch (err) {
    fig.scan.size = null;
    console.warn(err);
  }
}

/** Clean the scan up: 'rebuild' (one closed surface, holes filled) or 'mirror' (the left half
 * mirrored onto the right, at the middle the engine finds). */
async function cleanScan(kind) {
  if (!fig?.scan) return;
  try {
    const item = { id: await scanId(), matrix: IDENTITY };
    let r;
    if (kind === 'rebuild') {
      r = await engine.run('Rebuilding the scan closed', 'head_rebuild', { item, resolution: 2, smooth: 2, flat_bottom: true });
    } else {
      const mid = await engine.run('Finding the middle of the scan', 'head_middle', { item });
      const n = new THREE.Vector3(...mid.normal);
      if (n.x < 0) n.negate();   // (the figure's left kept)
      r = await engine.run('Mirroring the scan', 'head_mirror', { item, point: mid.point, normal: n.toArray() });
    }
    await useScan(fig.scan.name, r);
    toast(kind === 'rebuild' ? 'Scan rebuilt as one closed surface' : 'Scan mirrored');
  } catch (err) { fail(err); }
}

function dropScan() {
  if (!fig) return;
  fig.params.head_swap = 'own';
  fig.scan = null;
  setChanged();
  showSliders();
  rebuild();
}

/** The Head group's scan controls: a button to use one, or the scan and its settings. */
function scanRows(sec) {
  const box = document.createElement('div');
  box.className = 'fb-scan';
  if (fig.params.head_swap !== 'scan' || !fig.scan) {
    box.innerHTML = '<button data-scan="load" title="Put a head scan (HeadFit, or any head scan in mm, Z up, facing -Y) in place of the body\'s head">Use a head scan…</button>';
    sec.append(box);
    return;
  }
  const sz = fig.scan.size;
  const [f, unit] = CONVERT.length[units];
  const cm = (mm) => `${tidy(mm / 10 * f, 0.1)} ${unit}`;
  const k = (fig.params.head_size ?? 100) / 100;
  box.innerHTML = `<p class="small"><b>Scan:</b> ${fig.scan.name}</p>`
    + (sz ? `<p class="muted small">${fig.params.head_true ? 'On the figure' : 'As scanned'}: ${cm(sz.circumference * (fig.params.head_true ? k : 1))} round, ${cm(sz.breadth * (fig.params.head_true ? k : 1))} wide, ${cm(sz.length * (fig.params.head_true ? k : 1))} long</p>` : '')
    + '<div class="fb-scan-buttons"><button data-scan="load">Another…</button><button data-scan="rebuild" title="Rebuild the scan as one closed surface, its holes filled">Fill holes</button>'
    + '<button data-scan="mirror" title="Make the scan even: its left half mirrored onto the right">Mirror</button><button data-scan="drop" title="Back to the body\'s own head">Body\'s head</button></div>';
  const real = document.createElement('label');
  real.className = 'check small';
  real.title = 'On: the scan keeps the size it was scanned at, so gear fitted to the figure fits the person. Off: it is made as wide as the body\'s own head (for miniatures).';
  real.innerHTML = '<input type="checkbox"> Real size (as scanned)';
  real.querySelector('input').checked = !!fig.params.head_true;
  real.querySelector('input').addEventListener('change', (e) => { fig.params.head_true = e.target.checked; setChanged(); showSliders(); rebuild(); });
  box.append(real);
  sec.append(box);
  for (const def of [
    { key: 'head_size', label: 'Scan size' },
    { key: 'head_turn', label: 'Scan turn' },
    { key: 'head_tilt', label: 'Scan tilt (face down)' },
    { key: 'head_lift', label: 'Scan raise', kind: 'length' },
  ]) sec.append(sliderRow(def));
}

document.addEventListener('click', (e) => {
  const b = e.target.closest('button[data-scan]');
  if (!b) return;
  ({ load: loadScan, rebuild: () => cleanScan('rebuild'), mirror: () => cleanScan('mirror'), drop: dropScan })[b.dataset.scan]?.();
});

// --- building the body --------------------------------------------------------------------------

/** The maker's settings for the figure at `scale` (the view: full size, mm). */
function makerParams(scale = 'full', ratio = 56) {
  return { ...fig.params, scale, ratio, base: 'none', parts: 'one' };
}

let building = false, again = false, frameNext = false, lengthsChanged = false;
let waiters = [];

/** Once the body is built from the settings as they are now. */
function settled() {
  if (!building) return Promise.resolve();
  return new Promise((r) => waiters.push(r));
}

/** Remake the body from the settings (the newest settings win: drags don't queue up builds).
 * `lengths`: a leg or torso length changed, so a height that follows them is worked out again. */
async function rebuild(opts = {}) {
  if (opts === true) opts = { frame: true };
  frameNext ||= !!opts.frame;
  lengthsChanged ||= !!opts.lengths;
  if (building) { again = true; return; }
  building = true;
  try {
    do {
      again = false;
      if (!fig) break;
      const natural = measures.natural;
      const follow = heightFollows && lengthsChanged && natural > 0;
      lengthsChanged = false;
      // the bare body as posed (quick); it is made into a printable solid only for export
      let made = await engine.run('Building the body', 'figure_preview', { params: makerParams() });
      if (follow && made.measures?.natural > 0 && !again) {
        // the height follows the lengths: as tall as the stock body would be with them
        const h = schema.get('height');
        const want = Math.min(h.max, Math.max(h.min, fig.params.height * made.measures.natural / natural));
        if (Math.abs(want - fig.params.height) > 0.01) {
          fig.params.height = want;
          made = await engine.run('Building the body', 'figure_preview', { params: makerParams() });
          const hb = document.querySelector('input[type=number][data-key="height"]');
          if (hb && !dragging) hb.value = tidy(want * CONVERT.length[units][0], 0.1);
        }
      }
      if (again || !fig) continue;
      measures = made.measures || {};
      tape = made.tape || [];
      show(made);
      showTape();
      refreshMeasures();
    } while (again);
  } catch (err) {
    fail(err);
  } finally {
    building = false;
    const w = waiters;
    waiters = [];
    for (const r of w) r();
  }
}

/** Base64 to bytes (a fresh buffer, so any typed array fits it). */
function bytesOf(b64) {
  const s = atob(b64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out.buffer;
}

function show(data) {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(bytesOf(data.positions)), 3));
  g.setIndex(new THREE.BufferAttribute(new Uint32Array(bytesOf(data.tris)), 1));
  g.computeVertexNormals();
  g.computeBoundingBox();
  if (shownMesh) { vp.parts.remove(shownMesh); shownMesh.geometry.dispose(); }
  shownMesh = new THREE.Mesh(g, material);
  vp.parts.add(shownMesh);
  vp.dirty = true;
  if (frameNext) { frameNext = false; vp.setView('home', g.boundingBox.clone()); }
  const size = g.boundingBox.getSize(new THREE.Vector3());
  const tall = units === 'in' ? `${(size.z / 25.4).toFixed(1)} in` : `${(size.z / 10).toFixed(1)} cm`;
  $('#status-text').textContent = `${BODIES[fig.params.body]}: ${tall} tall as built`;
}

// --- fitted to a person -----------------------------------------------------------------------

/** The measurements a person can be fitted by (the tape's keys), in the order they're asked. */
const FIT = ['height', 'head', 'neck', 'chest', 'waist', 'hip', 'thigh', 'calf', 'inseam', 'arm', 'shoulders'];

function fitLabel(key) {
  return tape.find((r) => r.key === key)?.label ?? ({ height: 'Height' })[key] ?? key;
}

/** The dialog: a box per measurement (blank: left as it is), Fit, and how each came out. */
function openFit() {
  if (!fig) return;
  let box = $('#fb-fit');
  if (!box) {
    box = document.createElement('div');
    box.id = 'fb-fit';
    box.className = 'dialog';
    $('#viewport').append(box);
  }
  box.hidden = false;
  const want = fig.person || {};
  const [f, unit] = CONVERT.length[units];
  const scanned = fig.params.head_swap === 'scan' && fig.scan;
  const rows = FIT.filter((k) => !(k === 'head' && scanned)).map((k) => {
    const now = k === 'height' ? fig.params.height / 100 : tape.find((r) => r.key === k)?.m;
    const v = want[k] != null ? tidy(want[k] * 100 * f, 0.1) : '';
    return `<label class="fb-fit-row"><span>${fitLabel(k)}</span><input type="number" step="any" min="0" data-fit="${k}" value="${v}" placeholder="${now != null ? tidy(now * 100 * f, 0.1) : ''}"></label>`;
  }).join('');
  box.innerHTML = `<div class="dialog-head"><h2>Fit to a person</h2><button class="fb-fit-close" title="Close">✕</button></div>
    <p class="muted small">Type the person's measurements (${unit}), taken with a tape as a tailor would; leave blank what you don't have. The sliders are set to match, as near as their ranges allow.</p>
    <div class="fb-fit-rows">${rows}</div>
    <div class="row fb-fit-buttons"><button class="primary fb-fit-go">Fit</button><button class="fb-fit-clear">Clear</button></div>
    <div class="fb-fit-report"></div>`;
  box.querySelector('.fb-fit-close').addEventListener('click', () => { box.hidden = true; });
  box.querySelector('.fb-fit-clear').addEventListener('click', () => { for (const i of box.querySelectorAll('[data-fit]')) i.value = ''; });
  box.querySelector('.fb-fit-go').addEventListener('click', () => fitToPerson());
  for (const i of box.querySelectorAll('input')) i.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter') fitToPerson(); });
}

/** Fit the figure to the measurements in the dialog, and say how each came out. */
async function fitToPerson(wantIn = null) {
  const box = $('#fb-fit');
  const [f, unit] = CONVERT.length[units];
  const want = wantIn || {};
  if (!wantIn) {
    for (const i of box.querySelectorAll('[data-fit]')) {
      const v = parseFloat(i.value);
      if (v > 0) want[i.dataset.fit] = v / f / 100;
    }
  }
  if (!Object.keys(want).length) { toast('Type at least one measurement', { error: true }); return null; }
  try {
    await settled();
    const r = await engine.run('Fitting the body to the measurements', 'figure_fit', { params: makerParams(), want });
    for (const k of ['height', 'head', 'shoulders', ...schema.keys()]) {
      if (k in r.params && schema.get(k)?.kind === 'number' && typeof r.params[k] === 'number') fig.params[k] = r.params[k];
    }
    fig.person = want;
    setChanged();
    showSliders();
    rebuild();
    await settled();
    const show = (m) => (units === 'in' ? `${tidy(m / 0.0254, 0.1)} in` : `${tidy(m * 100, 0.1)} cm`);
    if (box) {
      box.querySelector('.fb-fit-report').innerHTML = r.report.map((x) => `<p class="small ${x.reached ? '' : 'fb-fit-miss'}">${x.reached ? '✓' : '✗'} ${fitLabel(x.key)}: ${show(x.got)}${x.reached ? '' : ` (wanted ${show(x.want)}: ${x.why})`}</p>`).join('');
    }
    const missed = r.report.filter((x) => !x.reached).length;
    toast(missed ? `Fitted; ${missed} measurement${missed === 1 ? '' : 's'} out of reach` : 'Fitted to every measurement');
    return r.report;
  } catch (err) { fail(err); return null; }
}

// --- the measurement sheet ----------------------------------------------------------------------

/** A tailor's measurements of the body as last built: [{ key, label, m }]. */
let tape = [];

/** The measurements, with a scanned head's own round in place of the body's head. */
function tapeRows() {
  const rows = tape.map((e) => ({ ...e }));
  const sc = fig?.params.head_swap === 'scan' && fig.scan?.size;
  if (sc) {
    const head = rows.find((r) => r.key === 'head');
    if (head) {
      // at its real size, as scanned (times its size); fitted, as wide as the body's own head was
      const k = fig.params.head_true ? (fig.params.head_size ?? 100) / 100 : (measures.head_width ?? 0) * 1000 / sc.breadth;
      head.m = sc.circumference / 1000 * k;
      head.label = 'Head (round, the scan)';
    }
  }
  return rows;
}

function lengthText(m) {
  return units === 'in' ? `${tidy(m / 0.0254, 0.1)} in` : `${tidy(m * 100, 0.1)} cm`;
}

function showTape() {
  const box = $('#fb-tape');
  box.hidden = !fig;
  if (!fig) return;
  const table = $('#fb-tape-table');
  table.replaceChildren();
  for (const r of tapeRows()) {
    const tr = document.createElement('tr');
    tr.innerHTML = `<td>${r.label}</td><td>${lengthText(r.m)}</td>`;
    table.append(tr);
  }
}

/** The sheet as CSV: the measurements, then each slider's, in cm and inches. */
function sheetText(csv = true) {
  const q = (x) => (csv && /[",]/.test(x) ? `"${x.replaceAll('"', '""')}"` : x);
  const line = (cells) => (csv ? cells.map((c) => q(String(c))).join(',') : cells.join('\t'));
  const cm = (m) => tidy(m * 100, 0.1), inch = (m) => tidy(m / 0.0254, 0.01);
  const out = [line(['Figure', figureName()]), line(['Body', BODIES[fig.params.body]]), line(['Pose', fig.params.pose === 'custom' ? 'Custom' : 'A-pose']), ''];
  out.push(line(['Measurement', 'cm', 'in']));
  for (const r of tapeRows()) out.push(line([r.label, cm(r.m), inch(r.m)]));
  out.push('', line(['Slider', 'cm', 'in']));
  for (const g of GROUPS) {
    for (const d of g.sliders) {
      if (!d.measure || measures[d.measure] == null) continue;
      if ((g.title === 'Face' || g.title === 'Head') && fig.params.head_swap === 'scan' && fig.scan) continue;
      out.push(line([`${g.title}: ${d.label || schema.get(d.key)?.label || d.key}`, cm(measures[d.measure]), inch(measures[d.measure])]));
    }
  }
  return out.join('\r\n') + '\r\n';
}

async function saveSheet(path = null) {
  if (!fig || !tape.length) return null;
  path ||= await host.sheetSaveDialog(`${figureName() === 'Untitled' ? BODIES[fig.params.body] : figureName()} measurements.csv`);
  if (!path) return null;
  try {
    await host.writeText(path, sheetText(!/\.txt$/i.test(path)));
    toast(`Saved ${path.split(/[\\/]/).pop()}`);
    return path;
  } catch (err) { fail(err); return null; }
}

// --- pose ---------------------------------------------------------------------------------------

function poseFigure() {
  if (!fig) return;
  openPoseEditor({
    values: () => makerParams(),
    rig: (values) => engine.run('Loading the body to pose', 'figure_rig', { params: values }),
    setPose: (text) => {
      fig.params.pose = 'custom';
      fig.params.pose_data = text;
      setChanged();
      showSliders();
      rebuild();
    },
  });
}

// --- files --------------------------------------------------------------------------------------

function figureText() {
  const out = { format: FORMAT, version: VERSION, maker: MAKER, params: fig.params };
  // the scan inside the file, so it opens anywhere (the maker's file path is this computer's)
  if (fig.params.head_swap === 'scan' && fig.scan) out.scan = { name: fig.scan.name, obj: fig.scan.obj };
  // the person's measurements it was fitted to (metres)
  if (fig.person) out.person = fig.person;
  return JSON.stringify(out, null, 2);
}

/** Save the figure (asking where, the first time or with `as`): true once saved. */
async function saveFigure(as = false) {
  if (!fig) return false;
  let file = fig.file;
  if (!file || as) {
    file = await host.figureSaveDialog(`${figureName() === 'Untitled' ? BODIES[fig.params.body] : figureName()}.figure`);
    if (!file) return false;
  }
  try {
    await host.writeText(file, figureText());
  } catch (err) { fail(err); return false; }
  fig.file = file;
  fig.changed = false;
  refreshTitle();
  toast(`Saved ${figureName()}`);
  return true;
}

/** Read a .figure file: its settings, or an error saying what is wrong with it. */
async function readFigure(file) {
  const text = await host.readText(file);
  if (text == null) throw new Error(`Could not read ${file}`);
  let data;
  try { data = JSON.parse(text); } catch { throw new Error(`${file} is not a figure file`); }
  if (data?.format !== FORMAT || data.maker !== MAKER || typeof data.params !== 'object') throw new Error(`${file} is not a figure file`);
  if (data.version > VERSION) throw new Error(`${file} was made by a newer FigureBuilder`);
  if (!BODIES[data.params.body]) throw new Error(`${file} uses a body FigureBuilder doesn't offer (${data.params.body})`);
  if (data.params.head_swap === 'scan') {
    if (typeof data.scan?.obj !== 'string') throw new Error(`${file} has a head scan setting but no scan in it`);
    data.params.head_file = await scanFile(data.scan.obj);
  }
  return { params: data.params, scan: data.scan || null, person: data.person || null };
}

async function openFigure(file = null) {
  if (!(await dropChanges('Open another figure'))) return;
  file ||= await host.figureOpenDialog();
  if (!file) return;
  try {
    const { params, scan, person } = await readFigure(file);
    startFigure(params.body, params, file, scan);
    if (person) fig.person = person;
    toast(`Opened ${figureName()}`);
  } catch (err) { fail(err); }
}

host.setCloseGuard(() => dropChanges('Close FigureBuilder'));

// --- export -------------------------------------------------------------------------------------

const SCALE_NAMES = { 28: '28mm', 32: '32mm', 35: '35mm', 54: '54mm', 75: '75mm', full: 'full-size' };

async function exportFigure(scale, path = null) {
  if (!fig) return null;
  const ratio = Math.round(parseFloat($('#fb-ratio').value)) || 56;
  if (scale === 'ratio' && !(ratio >= 2 && ratio <= 300)) { toast('N must be between 2 and 300', { error: true }); return null; }
  const tag = scale === 'ratio' ? `1-${ratio}` : SCALE_NAMES[scale];
  const base = figureName() === 'Untitled' ? BODIES[fig.params.body] : figureName();
  path ||= await host.saveDialog(`${base} ${tag}.3mf`);
  if (!path) return null;
  try {
    const made = await engine.run('Making the body to export', 'make', { maker: MAKER, params: makerParams(scale, ratio) });
    // standing on Z 0, as in the view
    let low = Infinity;
    for (const m of made) for (let i = 2; i < m.vertices.length; i += 3) low = Math.min(low, m.vertices[i]);
    const onFloor = new THREE.Matrix4().makeTranslation(0, 0, Number.isFinite(low) ? -low : 0).elements;
    const r = await engine.run('Exporting', 'export', { path, items: made.map((m) => ({ id: m.id, matrix: onFloor })) });
    engine.sweep([]);
    toast(`Exported ${r.path.split(/[\\/]/).pop()} (${r.triangles.toLocaleString()} triangles)`);
    return r;
  } catch (err) { fail(err); return null; }
}

// --- toolbar ----------------------------------------------------------------------------------

const actions = {
  'open-menu': () => { $('#open-menu').hidden = !$('#open-menu').hidden; },
  'save-menu': () => { $('#save-menu').hidden = !$('#save-menu').hidden; },
  'new-figure': () => { $('#open-menu').hidden = true; newFigure(); },
  'open-figure': () => { $('#open-menu').hidden = true; openFigure(); },
  save: () => { $('#save-menu').hidden = true; saveFigure(); },
  'save-as': () => { $('#save-menu').hidden = true; saveFigure(true); },
  pose: () => poseFigure(),
  sheet: () => { $('#save-menu').hidden = true; saveSheet(); },
};

document.addEventListener('click', (e) => {
  const wrap = e.target.closest('.menu-wrap');
  const exp = e.target.closest('button[data-export]');
  if (exp && !exp.disabled) { $('#save-menu').hidden = true; exportFigure(exp.dataset.export); return; }
  if (e.target.closest('#fb-ratio')) return;   // typing N keeps the menu open
  for (const m of $$('.menu')) if (!wrap?.contains(m)) m.hidden = true;
  const b = e.target.closest('button[data-action]');
  if (b && !b.disabled && actions[b.dataset.action]) actions[b.dataset.action]();
});

document.addEventListener('keydown', (e) => {
  const ctrl = e.ctrlKey || e.metaKey;
  if (!ctrl) return;
  const k = e.key.toLowerCase();
  if (k === 'n') { e.preventDefault(); newFigure(); }
  else if (k === 'o') { e.preventDefault(); openFigure(); }
  else if (k === 's') { e.preventDefault(); saveFigure(e.shiftKey); }
});

// --- start -----------------------------------------------------------------------------------

setUnits(units);
refreshTitle();
(async () => {
  try {
    const v = await engine.run('Starting the engine', 'info', {});
    $('#version').innerHTML = `<span>FigureBuilder ${v.version}</span><span>${v.commit}${v.dirty ? ' (changed)' : ''}</span>`;
    await loadSchema();
    $('#status-text').textContent = 'Choose a body to start';
    const first = (await host.startupFiles()).find((f) => /\.figure$/i.test(f));
    if (first) await openFigure(first);
  } catch (err) {
    $('#status-text').textContent = 'The engine did not start';
    fail(err);
  }
})();

// Debug / automation hook (DevTools console, scripted runs).
window.figurebuilder = {
  vp, engine, get fig() { return fig; }, get units() { return units; }, get mesh() { return shownMesh; },
  setUnits, startFigure, newFigure, openFigure, readFigure, saveFigure, figureText, exportFigure, rebuild,
  poseFigure, poseEditorProbe, makerParams, get building() { return building; }, get measures() { return measures; }, settled, reach, GROUPS, useScan, cleanScan, dropScan, objMesh, get tape() { return tapeRows(); }, sheetText, saveSheet, openFit, fitToPerson,
};
