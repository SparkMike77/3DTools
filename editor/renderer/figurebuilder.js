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
  if (fig) showSliders();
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
function startFigure(body, params = null, file = null) {
  closePoseEditor();
  const p = { body, pose: A_POSE };
  for (const g of GROUPS) for (const s of g.sliders) p[s.key] = schema.get(s.key).default;
  // the bust as the body has it, set on the female bodies
  p.bust = OWN_BUST[body] ?? 0;
  p.bust_on = body === 'female' || body === 'mannequin_female';
  fig = { params: params ? { ...p, ...params } : p, file, changed: false };
  $('#fb-choose').hidden = true;
  $('#fb-sliders').hidden = false;
  measures = {};
  showSliders();
  refreshTitle();
  rebuild(true).then(() => showSliders());
}

function chooseBody() {
  closePoseEditor();
  fig = null;
  if (shownMesh) { vp.parts.remove(shownMesh); shownMesh.geometry.dispose(); shownMesh = null; vp.dirty = true; }
  $('#fb-choose').hidden = false;
  $('#fb-sliders').hidden = true;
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
    for (const s of g.sliders) sec.append(sliderRow(s));
    if (g.title === 'Overall') {
      const lock = document.createElement('label');
      lock.className = 'check small';
      lock.title = 'Off: the height you set holds, and longer legs or torso make the rest of the body smaller. On: the height follows the legs and torso.';
      lock.innerHTML = '<input type="checkbox"> Height follows leg and torso lengths';
      const box = lock.querySelector('input');
      box.checked = heightFollows;
      box.addEventListener('change', () => { heightFollows = box.checked; });
      sec.append(lock);
    }
    holder.append(sec);
  }
}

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
      show(made);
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
  return JSON.stringify({ format: FORMAT, version: VERSION, maker: MAKER, params: fig.params }, null, 2);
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
  return data.params;
}

async function openFigure(file = null) {
  if (!(await dropChanges('Open another figure'))) return;
  file ||= await host.figureOpenDialog();
  if (!file) return;
  try {
    const params = await readFigure(file);
    startFigure(params.body, params, file);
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
  poseFigure, poseEditorProbe, makerParams, get building() { return building; }, get measures() { return measures; }, settled, reach, GROUPS,
};
