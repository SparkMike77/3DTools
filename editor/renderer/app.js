// The editor: parts in the scene, selection, commands (all undoable), and the panel.
import * as THREE from 'three';
import { Viewport, selectionBox } from './viewport.js';
import { History } from './history.js';
import * as engine from './engine.js';
import { setupHelp, showHelp, hideHelp, helpOpen } from './help.js';
import { setupRepairSettings, repairSettings, showRepairSettings, hideRepairSettings, repairSettingsOpen } from './repairsettings.js';
import { setupInspect, inspectActions, refreshInspect, inspectEscape, stopFitting, inspectState, showTrace } from './inspect.js';
import { setupAgent } from './agent.js';
import * as figureFile from './figurefile.js';
import { openPoseEditor, closePoseEditor, poseEditorProbe } from './poseeditor.js';
import { setupDome, domeSection, domeFormChanged, stopDomeFaces, domeEscape, domeProbe, domeMade } from './dome.js';
import { setupHinge, hingeEscape, hingeSelectionChanged, hingePartsChanged, hingePicking, hingeRefresh, hingeData, setHinges, hingeCarry } from './hinge.js';

const host = window.host;
const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

const PALETTE = [0x8fb4e8, 0xe8b48f, 0x9fd4a3, 0xd9a3d4, 0xe6d58c, 0x8fd4d0, 0xe39a9a, 0xb6a8e8];
let colorIndex = 0;
const nextColor = () => PALETTE[colorIndex++ % PALETTE.length];

// --- parts ------------------------------------------------------------------

/** Health per engine mesh id: { valid, summary } once checked; duplicates share their mesh. */
const health = new Map();
let uid = 0;

// Creases sharper than this are drawn as thin dark lines, so shapes read clearly under flat
// lighting (text cut into a face, for one). Skipped on very large meshes, where it costs too much.
const EDGE_ANGLE = 30;
const EDGE_MAX_TRIANGLES = 200_000;
const edgeCache = new WeakMap();   // geometry -> Promise of its edge geometry
const EDGE_SLICE = 4_000;          // triangles worked through before letting the window draw

const nextSlice = () => new Promise((r) => setTimeout(r, 0));

/** The crease lines of `geometry`: edges where the two triangles meet at more than EDGE_ANGLE, and
 * edges with only one triangle. Same lines as THREE.EdgesGeometry, but points are matched once per
 * vertex (not per triangle corner) and the work is done in slices, so a big mesh never freezes the
 * window. */
async function creaseGeometry(geometry) {
  const pos = geometry.attributes.position.array;
  const idx = geometry.index.array;
  const nv = pos.length / 3;
  // vertices at the same point (to 4 decimals) count as one, as EdgesGeometry does
  const same = new Uint32Array(nv);
  const seen = new Map();
  for (let v = 0; v < nv; v++) {
    if (v && v % EDGE_SLICE === 0) await nextSlice();
    const k = `${Math.round(pos[3 * v] * 1e4)},${Math.round(pos[3 * v + 1] * 1e4)},${Math.round(pos[3 * v + 2] * 1e4)}`;
    let c = seen.get(k);
    if (c === undefined) { c = v; seen.set(k, v); }
    same[v] = c;
  }
  const cos = Math.cos(THREE.MathUtils.DEG2RAD * EDGE_ANGLE);
  const nt = idx.length / 3;
  const normals = new Float32Array(nt * 3);
  const open = new Map();   // edge key -> triangle that has it, waiting for its partner
  const out = [];
  const line = (a, b) => out.push(pos[3 * a], pos[3 * a + 1], pos[3 * a + 2], pos[3 * b], pos[3 * b + 1], pos[3 * b + 2]);
  for (let t = 0; t < nt; t++) {
    if (t && t % EDGE_SLICE === 0) await nextSlice();
    const i0 = idx[3 * t], i1 = idx[3 * t + 1], i2 = idx[3 * t + 2];
    const ux = pos[3 * i1] - pos[3 * i0], uy = pos[3 * i1 + 1] - pos[3 * i0 + 1], uz = pos[3 * i1 + 2] - pos[3 * i0 + 2];
    const vx = pos[3 * i2] - pos[3 * i0], vy = pos[3 * i2 + 1] - pos[3 * i0 + 1], vz = pos[3 * i2 + 2] - pos[3 * i0 + 2];
    let nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
    const l = Math.hypot(nx, ny, nz) || 1;
    nx /= l; ny /= l; nz /= l;
    normals[3 * t] = nx; normals[3 * t + 1] = ny; normals[3 * t + 2] = nz;
    const c = [same[i0], same[i1], same[i2]];
    const corner = [i0, i1, i2];
    if (c[0] === c[1] || c[1] === c[2] || c[0] === c[2]) continue;   // a sliver with no area
    for (let e = 0; e < 3; e++) {
      const a = c[e], b = c[(e + 1) % 3];
      const key = a < b ? a * nv + b : b * nv + a;
      const other = open.get(key);
      if (other === undefined) { open.set(key, t * 3 + e); continue; }
      open.delete(key);
      const o = (other / 3) | 0;
      if (nx * normals[3 * o] + ny * normals[3 * o + 1] + nz * normals[3 * o + 2] <= cos) line(corner[e], corner[(e + 1) % 3]);
    }
  }
  for (const v of open.values()) {   // edges with one triangle: the mesh's open borders
    const t = (v / 3) | 0, e = v % 3;
    line(idx[3 * t + e], idx[3 * t + (e + 1) % 3]);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(out, 3));
  return g;
}

/** The crease lines of a part: empty at first, filled in once worked out (shared by parts that
 * share a geometry). */
function edgeLines(geometry, color) {
  const c = new THREE.Color(color).multiplyScalar(0.45);
  const lines = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: c, transparent: true, opacity: 0.8 }));
  if (geometry.index.count / 3 > EDGE_MAX_TRIANGLES) return lines;
  let edges = edgeCache.get(geometry);
  if (!edges) {
    edges = creaseGeometry(geometry);
    edgeCache.set(geometry, edges);
  }
  edges.then((g) => { lines.geometry = g; vp.dirty = true; }, (err) => console.error('crease lines', err));
  return lines;
}

/** Outline of a 2D shape, lifted a hair so it draws over the plate grid. */
function sketchLines(sketch, color) {
  const g = new THREE.Group();
  const mat = new THREE.LineBasicMaterial({ color });
  for (const [outer, holes] of sketch) {
    for (const ring of [outer, ...holes]) g.add(new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(ring.map(([x, y]) => new THREE.Vector3(x, y, 0))), mat));
  }
  g.position.z = 0.03;
  return g;
}

class Part {
  /** A solid (an engine mesh, `pyId`) or, with `sketch`, a flat 2D shape on the plate that lives
   * only here: [[outer ring, [hole rings]], ...] in its own plane, rings as [x, y] arrays. */
  constructor(pyId, geometry, name, color, matrix, sketch = null) {
    this.uid = ++uid;
    this.pyId = pyId;
    this.geometry = geometry;
    this.name = name || 'Object';
    this.color = color;
    this.sketch = sketch;
    this.material = sketch
      ? new THREE.MeshBasicMaterial({
        color, transparent: true, opacity: 0.6, side: THREE.DoubleSide, depthWrite: false,
        polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -4,   // over the plate grid
      })
      : new THREE.MeshStandardMaterial({
        color, flatShading: true, roughness: 0.6, metalness: 0.05, side: THREE.DoubleSide,
        polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1,   // keeps the edge lines on top
      });
    this.mesh = new THREE.Mesh(geometry, this.material);
    if (sketch) this.mesh.renderOrder = 1;   // after the (see-through) plate, or it covers them
    this.mesh.add(sketch ? sketchLines(sketch, color) : edgeLines(geometry, color));
    this.mesh.matrixAutoUpdate = false;
    if (matrix) this.mesh.matrix.copy(matrix);
    this.mesh.userData.part = this;
    this.boxKey = null;
    this.recipe = null;      // how a generated object was made (text, image, SVG), so it can be edited
    this.genCenter = null;   // where its mesh origin sits in the generator's own frame
    this.placement = null;   // { target, mode, point, normal } once placed on a surface
    this.group = null;       // parts sharing a group number are selected and moved together
    this.hidden = false;     // out of view and out of reach
    this.locked = false;     // in view, but can't be selected (so can't be changed)
  }

  static geometryOf(data) {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(data.vertices, 3));
    g.setIndex(new THREE.BufferAttribute(data.triangles, 1));
    // The engine's own float64 vertices: what is saved and handed back to the engine. The float32
    // copy is only for drawing; rounding to it moves points enough to break thin triangles.
    if (data.exact) g.userData.exact = data.exact;
    g.computeBoundingBox();
    g.computeBoundingSphere();
    return g;
  }

  static fromEngine(data, { matrix, name, color, base } = {}) {
    if (data.health) health.set(data.id, data.health);
    const part = new Part(data.id, Part.geometryOf(data), name ?? data.name, color ?? nextColor(), matrix);
    if (base) part.base = base;
    if (data.recipe) {
      part.recipe = data.recipe;
      part.genCenter = data.center;
    }
    if (data.picture) part.setPicture(data.picture);
    return part;
  }

  get triangles() { return this.geometry.index.count / 3; }
  get health() { return health.get(this.pyId); }

  setMatrix(m) {
    this.mesh.matrix.copy(m);
    this.mesh.matrixWorldNeedsUpdate = true;
    hingePartsChanged([this]);
  }

  /** Exact world-space bounding box (cached until the transform changes). */
  worldBox() {
    const e = this.mesh.matrix.elements;
    if (this.boxKey && this.boxKey.every((v, i) => v === e[i])) return this.box;
    const p = this.geometry.attributes.position.array;
    let x0 = Infinity, y0 = Infinity, z0 = Infinity, x1 = -Infinity, y1 = -Infinity, z1 = -Infinity;
    for (let i = 0; i < p.length; i += 3) {
      const x = p[i], y = p[i + 1], z = p[i + 2];
      const wx = e[0] * x + e[4] * y + e[8] * z + e[12];
      const wy = e[1] * x + e[5] * y + e[9] * z + e[13];
      const wz = e[2] * x + e[6] * y + e[10] * z + e[14];
      if (wx < x0) x0 = wx; if (wx > x1) x1 = wx;
      if (wy < y0) y0 = wy; if (wy > y1) y1 = wy;
      if (wz < z0) z0 = wz; if (wz > z1) z1 = wz;
    }
    this.box = new THREE.Box3(new THREE.Vector3(x0, y0, z0), new THREE.Vector3(x1, y1, z1));
    this.boxKey = Array.from(e);
    return this.box;
  }

  /** Show it as the list's eye says: shown, see-through (40%) or hidden. While a cutter preview
   * holds the material, it keeps the look to restore afterwards. */
  applyLook() {
    this.mesh.visible = !this.hidden;
    const see = !!this.transparent && !this.hidden;
    const look = this.sketch
      ? { transparent: true, opacity: see ? 0.24 : 0.6, depthWrite: false }
      : { transparent: see, opacity: see ? 0.4 : 1, depthWrite: !see };
    if (this.saved) Object.assign(this.saved, look);
    else Object.assign(this.material, look);
    this.material.needsUpdate = true;
    for (const c of this.mesh.children) {
      if (c.isLineSegments || c.isLine) {
        c.material.opacity = see ? 0.32 : 0.8;
        c.material.needsUpdate = true;
      }
    }
    // see-through objects drawn after the solid ones, so those show through them
    if (!this.saved) this.mesh.renderOrder = see ? 2 : (this.sketch ? 1 : 0);
  }

  /** 'shown', 'see-through' or 'hidden'. */
  get look() { return this.hidden ? 'hidden' : this.transparent ? 'see-through' : 'shown'; }

  item() { return { id: this.pyId, matrix: Array.from(this.mesh.matrix.elements), name: this.name, valid: this.health?.valid === true }; }

  setHighlight(on) {
    if (this.sketch) this.material.color.set(this.color).lerp(new THREE.Color(0x6fa8ff), on ? 0.45 : 0);
    else this.material.emissive.setHex(on ? 0x1d3f80 : 0x000000);
  }

  /** Show this object as a cutter (see-through red) while a subtract is being previewed. */
  setCutterPreview(on) {
    if (this.sketch) return;
    const m = this.material;
    const keys = ['transparent', 'opacity', 'depthWrite', 'depthTest'];
    if (on && !this.saved) {
      this.saved = { color: m.color.getHex(), emissive: m.emissive.getHex(), order: this.mesh.renderOrder };
      for (const k of keys) this.saved[k] = m[k];
    }
    if (on) {   // drawn over everything, so a cutter buried inside the target still shows
      Object.assign(m, { transparent: true, opacity: 0.55, depthWrite: false, depthTest: false });
      m.color.setHex(0xff3b30);
      m.emissive.setHex(0x5a0d08);
      this.mesh.renderOrder = 10;
    } else if (this.saved) {
      for (const k of keys) m[k] = this.saved[k];
      m.color.setHex(this.saved.color);
      m.emissive.setHex(this.saved.emissive);
      this.mesh.renderOrder = this.saved.order;
      this.saved = null;
    }
    m.needsUpdate = true;
    vp.dirty = true;
  }

  /** Show a picture (a data URL) on the top face, for a picture plate. */
  setPicture(url) {
    this.picture = url;
    const g = this.geometry.boundingBox;
    const quad = new THREE.Mesh(new THREE.PlaneGeometry(g.max.x - g.min.x, g.max.y - g.min.y), new THREE.MeshBasicMaterial({
      map: new THREE.TextureLoader().load(url, (t) => { t.colorSpace = THREE.SRGBColorSpace; vp.dirty = true; }),
      polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -4,
    }));
    quad.position.set((g.min.x + g.max.x) / 2, (g.min.y + g.max.y) / 2, g.max.z + 0.01);
    this.mesh.add(quad);
  }

  /** A 2D shape's rings on the plate (its transform applied), as the engine takes them. */
  plateShapes() {
    const e = this.mesh.matrix.elements;
    const to = ([x, y]) => [e[0] * x + e[4] * y + e[12], e[1] * x + e[5] * y + e[13]];
    return this.sketch.map(([outer, holes]) => [outer.map(to), holes.map((h) => h.map(to))]);
  }
}

/** A 2D shape part from rings on the plate: centred on its own box, like engine meshes. */
function sketchPart(shapes, name, color = nextColor(), matrix = null) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const [outer] of shapes) for (const [x, y] of outer) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  const cx = matrix ? 0 : (x0 + x1) / 2, cy = matrix ? 0 : (y0 + y1) / 2;
  const local = shapes.map(([outer, holes]) => [outer.map(([x, y]) => [x - cx, y - cy]), holes.map((h) => h.map(([x, y]) => [x - cx, y - cy]))]);
  const geometry = new THREE.ShapeGeometry(local.map(([outer, holes]) => {
    const s = new THREE.Shape(outer.map(([x, y]) => new THREE.Vector2(x, y)));
    s.holes = holes.map((h) => new THREE.Path(h.map(([x, y]) => new THREE.Vector2(x, y))));
    return s;
  }));
  geometry.computeBoundingBox();
  geometry.computeBoundingSphere();
  return new Part(null, geometry, name, color, matrix || translation(cx, cy, 0), local);
}

const ngon = (n, r, turn = 0) => Array.from({ length: n }, (_, i) => {
  const a = turn + (2 * Math.PI * i) / n;
  return [r * Math.cos(a), r * Math.sin(a)];
});

// The 2D shapes on offer: 20 mm across, counter-clockwise.
const SHAPES_2D = {
  circle: ['Circle', () => ngon(96, 10)],
  square: ['Square', () => [[-10, -10], [10, -10], [10, 10], [-10, 10]]],
  'right-triangle': ['Right triangle', () => [[0, 0], [20, 0], [0, 20]]],
  'isosceles-triangle': ['Isosceles triangle', () => [[-10, 0], [10, 0], [0, 20]]],
  'equilateral-triangle': ['Equilateral triangle', () => [[-10, 0], [10, 0], [0, 10 * Math.sqrt(3)]]],
  hexagon: ['Hexagon', () => ngon(6, 10)],
  octagon: ['Octagon', () => ngon(8, 10, Math.PI / 8)],
};

const known = new Set();   // every part ever made (the history may bring any of them back)
let sceneParts = [];
let selection = [];

const vp = new Viewport($('#viewport'));
const history = new History(() => refresh());

function addToScene(part) {
  if (sceneParts.includes(part)) return;
  known.add(part);
  sceneParts.push(part);
  vp.add(part);
}

function removeFromScene(part) {
  sceneParts = sceneParts.filter((p) => p !== part);
  selection = selection.filter((p) => p !== part);
  part.setHighlight(false);
  vp.remove(part);
  hingePartsChanged([part]);
}

function setSelection(parts) {
  clearSubtractPreview();
  for (const p of selection) p.setHighlight(false);
  selection = parts.filter((p) => sceneParts.includes(p) && !p.hidden && !p.locked);
  for (const p of selection) p.setHighlight(true);
  vp.flat = selection.some((p) => p.sketch);   // 2D shapes only move, turn and stretch on the plate
  vp.setSelection(selection);
  hingeSelectionChanged(selection);
  refresh();
}

// --- commands -----------------------------------------------------------------

function replaceCmd(label, removed, added, from = removed) {
  // one object for one, in order (a hole cut in each, a repair; `from`: the removed objects that
  // `added` stand in for, when others go too): hinges go to the new objects
  const carry = from.length && from.length === added.length ? hingeCarry(from, added) : null;
  return {
    label,
    parts: [...removed, ...added],   // what undo and redo may bring back (see sweepEngine)
    redo() { carry?.redo(); removed.forEach(removeFromScene); added.forEach(addToScene); setSelection(added); },
    undo() { carry?.undo(); added.forEach(removeFromScene); removed.forEach(addToScene); setSelection(removed); },
  };
}

function transformCmd(label, parts, before, after) {
  const apply = (ms) => { parts.forEach((p, i) => p.setMatrix(ms[i])); setSelection(parts); };
  return { label, redo() { apply(after); }, undo() { apply(before); } };
}

function doCmd(cmd) {
  cmd.redo();
  history.push(cmd);
}

/** Change the selected parts' transforms by `fn(part) -> Matrix4` (world-space, pre-multiplied). */
function transformSelection(label, fn, parts = selection) {
  if (!parts.length) return;
  const before = parts.map((p) => p.mesh.matrix.clone());
  const after = parts.map((p, i) => new THREE.Matrix4().multiplyMatrices(fn(p, i), before[i]));
  doCmd(transformCmd(label, [...parts], before, after));
}

const translation = (x, y, z) => new THREE.Matrix4().makeTranslation(x, y, z);

/** M applied about `c`: T(c) * M * T(-c). */
function about(c, m) {
  return translation(c.x, c.y, c.z).multiply(m).multiply(translation(-c.x, -c.y, -c.z));
}

// --- status ---------------------------------------------------------------------

let toastTimer;
function toast(msg, { error = false, ms = 6000 } = {}) {
  const el = $('#toast');
  el.textContent = msg;
  el.title = msg;
  el.className = error ? 'error' : '';
  el.hidden = false;
  window.dispatchEvent(new CustomEvent('editor-toast', { detail: { msg, error } }));   // for the agent (agent.js)
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, ms);
}

function fail(err) {
  if (err instanceof engine.Cancelled) { toast('Cancelled'); return; }
  console.error(err);
  host.logError(`failed: ${err?.stack || err?.message || err}`);
  toast(err?.message || String(err), { error: true, ms: 12000 });
}

// Nothing goes wrong in silence: an error nothing else caught is shown and written to errors.log
// (in the app's data folder), never left only in a console nobody sees.
function unexpected(what, err) {
  console.error(what, err);
  host.logError(`${what}: ${err?.stack || err?.message || err}`);
  toast(`Something went wrong (${what}): ${err?.message || err}. It was written to errors.log.`, { error: true, ms: 15000 });
}
window.addEventListener('error', (e) => unexpected('error', e.error || e.message));
window.addEventListener('unhandledrejection', (e) => {
  if (e.reason instanceof engine.Cancelled) return;
  unexpected('unfinished operation', e.reason);
});

let editing = 0;   // operations in flight that will replace parts; editing is locked meanwhile
async function editOp(fn) {
  editing += 1;
  try {   // everything after the count goes inside, so a failure can never leave editing locked
    vp.setLocked(true);
    refresh();
    return await fn();
  } catch (err) {
    fail(err);
  } finally {
    editing = Math.max(0, editing - 1);
    try {
      vp.setLocked(editing > 0);
      refresh();
    } catch (err) { unexpected('refresh', err); }
  }
}

// The strip under the toolbar shows what the engine is doing: a job you started, or else the
// background work (health checks and the like), marked as such; the cursor is the hourglass
// meanwhile. Both wait a moment before appearing so quick operations don't make the view jump.
let jobbarTimer = null;
function showJobbar(state) {
  const bar = $('#jobbar');
  if (!state) {
    clearTimeout(jobbarTimer);
    jobbarTimer = null;
    bar.hidden = true;
    document.documentElement.classList.remove('working');
    return;
  }
  const label = state.background ? `${state.label} (background${state.more ? `, ${state.more} more queued` : ''})` : state.label;
  bar.classList.toggle('background', !!state.background);
  $('#jobbar-cancel').hidden = !!state.background;
  $('#jobbar-label').textContent = label;
  $('#jobbar-label').title = label;
  $('#jobbar-detail').textContent = state.detail || '';
  $('#jobbar-detail').title = state.detail || '';
  bar.classList.toggle('retrying', /(^|· )Retry/.test(state.detail || ''));
  const known = state.progress != null;
  bar.classList.toggle('indeterminate', !known);
  $('#jobbar-fill').style.width = known ? `${Math.round(state.progress * 100)}%` : '';
  $('#jobbar-pct').textContent = known ? `${Math.round(state.progress * 100)}%` : '';
  if (bar.hidden && !jobbarTimer) {
    jobbarTimer = setTimeout(() => {
      jobbarTimer = null;
      bar.hidden = false;
      document.documentElement.classList.add('working');
    }, 200);
  }
}
$('#jobbar-cancel').addEventListener('click', () => engine.cancel());

engine.setBusyListener((state) => {
  showJobbar(state);
  $('#busy').hidden = !state;
  if (!state) return;
  $('#busy-label').textContent = state.label;
  $('#busy-label').title = state.detail || '';
  const bar = $('#busy-progress');
  if (state.progress == null) bar.removeAttribute('value');
  else bar.value = state.progress;
});
$('#cancel-btn').addEventListener('click', () => engine.cancel());

// After a cancel or crash the engine starts empty: give it every mesh back under new ids.
engine.setRestartHandler(async (call) => {
  checking.clear();   // checks in flight were cancelled with everything else
  const byOld = new Map();
  for (const p of known) {
    if (p.sketch) continue;
    if (!byOld.has(p.pyId)) byOld.set(p.pyId, []);
    byOld.get(p.pyId).push(p);
  }
  for (const [oldId, parts] of byOld) {
    const g = parts[0].geometry;
    const res = await call('put', { vertices: exactVertices(g), triangles: g.index.array, name: parts[0].name });
    if (health.has(oldId)) health.set(res.id, health.get(oldId));
    for (const p of parts) p.pyId = res.id;
  }
});
host.on('engine-error', (msg) => toast(msg, { error: true, ms: 15000 }));

/** `known` cut down to what the scene shows and the history can still bring back, and the
 * engine told it may let go of every other mesh. */
function sweepEngine() {
  known.clear();
  for (const p of sceneParts) known.add(p);
  for (const cmd of history.commands()) for (const p of cmd.parts || []) known.add(p);
  const ids = new Set([...known].filter((p) => !p.sketch).map((p) => p.pyId));
  const { keep, done } = engine.sweep(ids);
  for (const id of health.keys()) if (!keep.has(id)) health.delete(id);
  return done.catch(() => null);   // cancelled, or the engine restarted: the next one will do
}
setInterval(sweepEngine, 60 * 1000);

// --- placing new parts ----------------------------------------------------------

// "Keep objects on the plate" (Build plate section, remembered on this machine). Off: opened
// files keep their own coordinates and nothing is set back down after a rotate, scale or edit.
// New shapes, text and makers have no coordinates of their own, so they still go on the plate.
let keepOnPlate = true;
try { keepOnPlate = localStorage.getItem('keepOnPlate') !== 'false'; } catch { /* default */ }

/** Move `parts` (as a group) onto the plate at the free spot nearest the centre. */
function placeOnPlate(parts) {
  const box = selectionBox(parts);
  const size = box.getSize(new THREE.Vector3());
  const centre = box.getCenter(new THREE.Vector3());
  const others = sceneParts.filter((p) => !parts.includes(p)).map((p) => p.worldBox());
  const gap = 4;
  const free = (x, y) => others.every((b) =>
    x + size.x / 2 + gap <= b.min.x || x - size.x / 2 - gap >= b.max.x ||
    y + size.y / 2 + gap <= b.min.y || y - size.y / 2 - gap >= b.max.y);
  let spot = [0, 0];
  if (!free(0, 0)) {
    const step = 5;
    const reach = Math.max(vp.plateSize.width, vp.plateSize.depth) * 2;
    const candidates = [];
    for (let x = -reach; x <= reach; x += step) {
      for (let y = -reach; y <= reach; y += step) candidates.push([x, y]);
    }
    candidates.sort((a, b) => Math.hypot(...a) - Math.hypot(...b));
    spot = candidates.find(([x, y]) => free(x, y)) || [reach, 0];
  }
  const move = translation(spot[0] - centre.x, spot[1] - centre.y, -box.min.z);
  for (const p of parts) p.setMatrix(new THREE.Matrix4().multiplyMatrices(move, p.mesh.matrix));
}

const checking = new Set();   // engine mesh ids with a health check queued or running

function checkHealth(parts) {
  for (const p of parts) {
    const id = p.pyId;
    if (p.sketch || health.has(id) || checking.has(id)) continue;
    checking.add(id);
    engine.run(`Checking ${p.name}`, 'diagnose', { id }, { background: true })
      .then((h) => { health.set(id, h); })
      .catch((err) => { if (!(err instanceof engine.Cancelled)) console.warn(err); })
      .finally(() => { checking.delete(id); refresh(); });
  }
  refresh();
}

// --- file and shape commands ------------------------------------------------------

async function openFiles(paths) {
  const projectFile = paths.find((p) => /\.3dtools$/i.test(p));
  if (projectFile) return openProject(projectFile);
  for (const f of paths.filter((p) => /\.figure$/i.test(p))) await openFigure(f);
  paths = paths.filter((p) => !/\.figure$/i.test(p));
  if (!paths.length) return;
  const wasEmpty = sceneParts.length === 0;
  const added = [];
  for (const path of paths) {
    const name = path.split(/[\\/]/).pop();
    try {
      const objects = await engine.run(`Opening ${name}`, 'open', { path });
      const notes = objects[0]?.notes;
      if (notes) toast(`${name}: ${notes.join(', ')}`, { ms: 9000 });
      const source = objects[0]?.step_source;
      if (source) { stepSources.set(source.key, source.data); objects[0].step_source = undefined; }
      const parts = objects.map((o) => Part.fromEngine(o, { matrix: translation(...o.center) }));
      if (source && parts.length > 1) { const g = ++nextGroup; parts.forEach((p) => { p.group = g; }); }   // an assembly moves as one
      if (keepOnPlate) placeOnPlate(parts);
      parts.forEach(addToScene);
      added.push(...parts);
    } catch (err) {
      fail(new Error(`${name}: ${err.message}`));
    }
  }
  if (!added.length) return;
  added.forEach(removeFromScene);
  doCmd(replaceCmd(added.length === 1 ? `Open ${added[0].name}` : `Open ${added.length} objects`, [], added));
  if (wasEmpty) vp.setView('home', selectionBox(sceneParts));
  checkHealth(added);
  const tris = added.reduce((n, p) => n + p.triangles, 0);
  toast(`Opened ${added.length} object${added.length > 1 ? 's' : ''}, ${tris.toLocaleString()} triangles`);
}

/** A FigureBuilder figure (.figure) as a figure-maker part: its body, proportions, pose and head
 * scan from the file; how it is printed (scale, base, parts) as last used here; nothing worn. The
 * maker panel opens on it, ready to dress. */
async function openFigure(file) {
  const name = baseName(file);
  const m = makers.byId?.get(figureFile.MAKER);
  if (!m) { toast('The makers are still loading; try again in a moment', { error: true }); return; }
  let read;
  try { read = await figureFile.readFigure(host, file); } catch (err) { fail(new Error(`${name}: ${err.message}`)); return; }
  const params = Object.fromEntries(m.params.map((p) => [p.key, p.default]));
  const last = rememberedMaker(m.id);
  for (const k of ['scale', 'ratio', 'base', 'base_height', 'parts']) if (k in last) params[k] = last[k];
  Object.assign(params, read.params);
  const made = await runMaker(m, params);
  if (!made?.length) return;
  const figure = made[0];
  figure.name = name.replace(/\.figure$/i, '');
  setSelection([figure]);
  editRecipe(figure);
  toast(`Opened ${figure.name}: dress it here, or change how it's printed`);
}

async function addShape(kind, params = {}) {
  try {
    const what = kind === 'box' ? 'cube' : kind === 'polygon' ? polygonName(params.sides ?? 6).toLowerCase() : kind;
    const data = await engine.run(`Adding ${what}`, 'shape', { kind, params });
    const part = Part.fromEngine(data, { matrix: translation(...data.center) });
    placeOnPlate([part]);
    health.set(part.pyId, { valid: true, summary: 'valid' });
    doCmd(replaceCmd(`Add ${part.name}`, [], [part]));
  } catch (err) { fail(err); }
}

function addSketch(kind) {
  const [name, make] = SHAPES_2D[kind];
  const part = sketchPart([[make(), []]], name);
  placeOnPlate([part]);
  doCmd(replaceCmd(`Add ${name.toLowerCase()}`, [], [part]));
}

/** Export the selection (or, with `all` or nothing selected, every object shown). */
async function exportParts(all = false) {
  const parts = (selection.length && !all ? selection : sceneParts.filter((p) => !p.hidden)).filter((p) => !p.sketch);
  if (!parts.length) { if (sceneParts.length) toast('2D shapes have no thickness to export: extrude or revolve them first', { error: true }); return; }
  const path = await host.saveDialog(`${parts.length === 1 ? parts[0].name : 'scene'}.3mf`);
  if (!path) return;
  try {
    const r = await engine.run('Exporting', 'export', { path, items: parts.map((p) => p.item()) });
    toast(`Exported ${r.objects} object${r.objects > 1 ? 's' : ''} (${r.triangles.toLocaleString()} triangles) to ${r.path}`);
  } catch (err) { fail(err); }
}

// --- engine operations on the selection ----------------------------------------------

/** Replace each part with a mesh the engine made from it in the part's own frame. */
function localResult(part, data, extra = {}) {
  const m = part.mesh.matrix.clone().multiply(translation(...data.center));
  return Part.fromEngine(data, { matrix: m, name: extra.name ?? part.name, color: extra.color ?? part.color });
}

async function repair(parts) {
  if (!parts.length) return;
  await editOp(async () => {
    const removed = [], added = [], notes = [];
    for (const p of parts) {
      const r = await engine.run(`Repairing ${p.name}`, 'repair', { id: p.pyId, repair: repairSettings() });
      removed.push(p);
      added.push(localResult(p, r));
      const moved = r.deviation && r.log.length ? ` (surface moved at most ${fmt(r.deviation.hausdorff)} mm)` : '';
      if (r.merge_abandoned) notes.push(`${p.name}: overlapping parts were left as they were, unmerged: ${r.merge_reasons}`);
      else notes.push(`${p.name}: ${r.log.length ? r.log.join(', ') : 'nothing needed fixing'}${moved}`);
    }
    doCmd(replaceCmd(parts.length === 1 ? `Repair ${parts[0].name}` : `Repair ${parts.length} objects`, removed, added));
    toast(notes.join(' · '), { ms: 12000 });
  });
}

// Rebuild by slicing (see the engine's slices.rs): any mesh rebuilt as one clean solid from
// horizontal layers. The size it will make is worked out as the layer height or selection
// changes, and anything large is asked about first.
const SLICE_ASK_TRIANGLES = 3_000_000;
let sliceTimer = null, sliceShown = null;

function sliceLayer() {
  const v = parseFloat($('#slice-layer').value);
  return v >= 0.001 && v <= 5 ? v : null;
}

const megabytes = (b) => b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`;

function sliceKey(p, layer) { return `${p.uid}:${layer}:${p.mesh.matrix.elements.join(',')}`; }

/** The estimate line under Rebuild: what the selected object would become at this layer height. */
function refreshSliceEstimate() {
  clearTimeout(sliceTimer);
  const el = $('#slice-estimate');
  const p = selection.length === 1 && !selection[0].sketch ? selection[0] : null;
  const layer = sliceLayer();
  if (!p) { el.textContent = ''; sliceShown = null; return; }
  if (!layer) { el.textContent = 'Layer height: 0.001 to 5 mm'; sliceShown = null; return; }
  const key = sliceKey(p, layer);
  if (key === sliceShown) return;
  sliceShown = key;
  el.textContent = 'Working out the size…';
  sliceTimer = setTimeout(async () => {
    try {
      const r = await engine.run(`Sizing up ${p.name}`, 'rebuild_slices', { item: p.item(), layer, estimate: true }, { background: true });
      if (sliceShown === key) el.textContent = `${r.layers.toLocaleString()} layers, about ${r.triangles.toLocaleString()} triangles (${megabytes(r.bytes)})`;
    } catch { if (sliceShown === key) el.textContent = ''; }
  }, 250);
}

async function rebuildSlices(parts) {
  parts = parts.filter((p) => !p.sketch);
  if (!parts.length) return;
  const layer = sliceLayer();
  if (!layer) { toast('Set a layer height from 0.001 to 5 mm', { error: true }); return; }
  await editOp(async () => {
    // large ones asked about first
    const sizes = [];
    for (const p of parts) sizes.push(await engine.run(`Sizing up ${p.name}`, 'rebuild_slices', { item: p.item(), layer, estimate: true }));
    const triangles = sizes.reduce((n, r) => n + r.triangles, 0);
    if (triangles > SLICE_ASK_TRIANGLES) {
      const bytes = sizes.reduce((n, r) => n + r.bytes, 0);
      const r = await host.confirm(`Rebuild at ${layer} mm layers?`,
        `That makes about ${triangles.toLocaleString()} triangles (${megabytes(bytes)}) and may take several minutes. A thicker layer makes it smaller and quicker.`,
        ['Rebuild', 'Cancel']);
      if (r !== 0) return;
    }
    const removed = [], added = [];
    for (const p of parts) {
      const r = await engine.run(`Rebuilding ${p.name} from ${layer} mm layers`, 'rebuild_slices', { item: p.item(), layer });
      removed.push(p);
      added.push(Part.fromEngine(r, { matrix: translation(...r.center), name: p.name, color: p.color }));
    }
    doCmd(replaceCmd(parts.length === 1 ? `Rebuild ${parts[0].name} by slicing` : `Rebuild ${parts.length} objects by slicing`, removed, added));
    toast(`Rebuilt from ${layer} mm layers: ${added.map((p) => `${p.name} ${p.triangles.toLocaleString()} triangles, ${p.health?.valid ? 'a clean solid' : p.health?.summary ?? ''}`).join(' · ')}`, { ms: 9000 });
  });
}

async function simplify(parts, ratio) {
  if (!parts.length) return;
  await editOp(async () => {
    const removed = [], added = [];
    let strayed = 0, rms = 0;
    for (const p of parts) {
      const r = await engine.run(`Simplifying ${p.name}`, 'simplify', { id: p.pyId, ratio });
      removed.push(p);
      added.push(localResult(p, r));
      if (r.deviation) { strayed = Math.max(strayed, r.deviation.hausdorff); rms = Math.max(rms, r.deviation.rms); }
    }
    doCmd(replaceCmd(`Simplify to ${Math.round(ratio * 100)}%`, removed, added));
    const before = removed.reduce((n, p) => n + p.triangles, 0), after = added.reduce((n, p) => n + p.triangles, 0);
    toast(`Simplified: ${before.toLocaleString()} → ${after.toLocaleString()} triangles`
      + (strayed ? `; the surface moved at most ${fmt(strayed)} mm (RMS ${fmt(rms)})` : ''), { ms: 9000 });
  });
}

async function separate(parts) {
  await editOp(async () => {
    const removed = [], added = [];
    for (const p of parts) {
      const pieces = await engine.run(`Separating ${p.name}`, 'separate', { id: p.pyId });
      if (!pieces.length) continue;
      removed.push(p);
      pieces.forEach((d, i) => added.push(localResult(p, d, { color: i ? nextColor() : p.color, name: d.name })));
    }
    if (!removed.length) { toast('Each selected object is already a single solid'); return; }
    doCmd(replaceCmd('Separate', removed, added));
    checkHealth(added);
    toast(`Separated into ${added.length} objects`);
  });
}

const OP_LABEL = { union: 'Merge', subtract: 'Subtract', intersect: 'Intersect' };

// Subtract keeps the first selected object and cuts the rest out of it. The panel names which is
// which (and lets the order change), and hovering Subtract shows the cutters in see-through red.
// When the first object is in a group, every selected member of that group is kept and cut.
const subtractPreview = new Set();

/** The objects Subtract keeps (the first and its selected group-mates) and the cutters. */
function subtractRoles(parts) {
  const g = parts[0].group;
  const targets = g ? parts.filter((p) => p.group === g) : [parts[0]];
  return { targets, cutters: parts.filter((p) => !targets.includes(p)) };
}

function clearSubtractPreview() {
  for (const p of subtractPreview) p.setCutterPreview(false);
  subtractPreview.clear();
}

function showSubtractPreview() {
  clearSubtractPreview();
  if (selection.length < 2 || selection.some((p) => p.sketch)) return;
  for (const p of subtractRoles(selection).cutters) { p.setCutterPreview(true); subtractPreview.add(p); }
}

function setSubtractTarget(part) {
  if (!selection.includes(part) || selection[0] === part) return;
  setSelection([part, ...selection.filter((p) => p !== part)]);
  if ($('#subtract-btn').matches(':hover')) showSubtractPreview();
}

function refreshSubtract() {
  const solids = selection.length >= 2 && !selection.some((p) => p.sketch);
  $('#sub-target-row').hidden = $('#sub-summary').hidden = !solids;
  if (!solids) return;
  const names = selection.map((p) => p.name);
  const select = $('#sub-target');
  const want = selection.map((p, i) => `${p.pyId}:${i}:${p.name}`).join('|');
  if (select.dataset.key !== want) {   // rebuilt only when the selection changes, so it stays open-able
    select.replaceChildren(...selection.map((p, i) => new Option(
      names.filter((n) => n === p.name).length > 1 ? `${p.name} (${i + 1})` : p.name, String(i))));
    select.dataset.key = want;
  }
  select.value = '0';
  const { targets, cutters } = subtractRoles(selection);
  const list = (ps) => (ps.length > 2 ? `${ps.length} objects` : ps.map((p) => p.name).join(' and '));
  $('#sub-summary').textContent = cutters.length
    ? `Subtract keeps ${targets.length > 1 ? `the ${targets.length} grouped objects` : list(targets)} and cuts out ${list(cutters)}.`
    : 'Subtract needs something outside the group to cut out.';
}

$('#sub-target').addEventListener('change', (e) => setSubtractTarget(selection[Number(e.target.value)]));
$('#sub-swap').addEventListener('click', () => setSubtractTarget(selection[1]));
$('#subtract-btn').addEventListener('mouseenter', showSubtractPreview);
$('#subtract-btn').addEventListener('mouseleave', clearSubtractPreview);

async function combine(op, parts = [...selection], keepTools = op === 'subtract' && $('#keep-tools').checked) {
  clearSubtractPreview();
  if (parts.length < 2) return;
  const flat = parts.filter((p) => p.sketch).length;
  if (flat && flat < parts.length) { toast('2D shapes combine with other 2D shapes; extrude them first to combine with solids', { error: true }); return; }
  if (flat) return combine2d(op, parts);
  if (op === 'subtract') return subtract(parts, keepTools);
  await editOp(async () => {
    const r = await engine.run(`${OP_LABEL[op]}: ${parts.length} objects`, 'boolean', {
      op, a: [parts[0].item()], b: parts.slice(1).map((p) => p.item()), name: parts[0].name, repair: repairSettings(),
    });
    const result = Part.fromEngine(r, { matrix: translation(...r.center), name: parts[0].name, color: parts[0].color });
    doCmd(replaceCmd(OP_LABEL[op], keepTools ? [parts[0]] : parts, [result], [parts[0]]));   // its hinges stay
    toast(`${OP_LABEL[op]}: ${result.triangles.toLocaleString()} triangles${r.note ? ` (${r.note})` : ''}`, { ms: r.note ? 10000 : 6000 });
  });
}

/** Cut the cutters out of each kept object (see subtractRoles), as one undoable step. */
async function subtract(parts, keepTools) {
  const { targets, cutters } = subtractRoles(parts);
  if (!cutters.length) { toast('Select something outside the group to cut out of it', { error: true }); return; }
  await editOp(async () => {
    const results = [];
    const notes = new Set();
    for (const [i, t] of targets.entries()) {
      const label = targets.length > 1 ? `Subtract: ${t.name} (${i + 1} of ${targets.length})` : `Subtract: ${parts.length} objects`;
      let r;
      try {
        r = await engine.run(label, 'boolean', { op: 'subtract', a: [t.item()], b: cutters.map((p) => p.item()), name: t.name, repair: repairSettings() });
      } catch (err) {
        if (targets.length > 1) err.message = `${t.name}: ${err.message}`;
        throw err;
      }
      const part = Part.fromEngine(r, { matrix: translation(...r.center), name: t.name, color: t.color });
      part.group = t.group;
      results.push(part);
      if (r.note) notes.add(r.note);
    }
    doCmd(replaceCmd(OP_LABEL.subtract, keepTools ? targets : [...targets, ...cutters], results, targets));
    const tris = results.reduce((n, p) => n + p.triangles, 0);
    const note = [...notes].join('; ');
    toast(`Subtract: ${results.length > 1 ? `${results.length} objects, ` : ''}${tris.toLocaleString()} triangles${note ? ` (${note})` : ''}`,
      { ms: note ? 10000 : 6000 });
  });
}

async function combine2d(op, parts) {
  await editOp(async () => {
    const shapes = await engine.run(`${OP_LABEL[op]}: ${parts.length} shapes`, 'shapes2d', {
      op, a: parts[0].plateShapes(), b: parts.slice(1).map((p) => p.plateShapes()),
    });
    const result = sketchPart(shapes, parts[0].name, parts[0].color);
    doCmd(replaceCmd(`${OP_LABEL[op]} 2D`, parts, [result]));
  });
}

const SHAPE_NAMES = { rounded_box: 'Rounded box', tube: 'Tube', polygon: 'Regular polygon' };
const POLYGON_NAMES = { 3: 'Triangle', 4: 'Square', 5: 'Pentagon', 6: 'Hexagon', 7: 'Heptagon', 8: 'Octagon', 10: 'Decagon', 12: 'Dodecagon' };
const polygonName = (n) => POLYGON_NAMES[n] ?? `${n}-sided prism`;
/** The settings boxes of an editable shape: polygon's are prefixed (its Height is not the tube's). */
const SHAPE_FIELDS = { tube: ['diameter', 'wall', 'height'], rounded_box: ['x', 'y', 'z', 'radius'], polygon: ['sides', 'side', 'height'] };
const shapeField = (shape, k) => $(shape === 'polygon' ? `#sh-p-${k}` : `#sh-${k}`);

/** Across flats and across corners of the regular polygon being edited. */
function refreshPolygonInfo() {
  const n = Math.round(num('#sh-p-sides')), side = num('#sh-p-side');
  const el = $('#sh-p-info');
  if (!(n >= 3) || !(side > 0)) { el.textContent = 'At least 3 sides, each longer than 0.'; return; }
  const corners = side / Math.sin(Math.PI / n), flats = side / Math.tan(Math.PI / n);
  el.textContent = n % 2
    ? `${polygonName(n)}: ${fmt(corners / 2 + flats / 2)} mm from a side to the far corner, ${fmt(corners)} mm round the corners.`
    : `${polygonName(n)}: ${fmt(flats)} mm across the flats, ${fmt(corners)} mm across the corners.`;
}
for (const id of ['#sh-p-sides', '#sh-p-side']) $(id).addEventListener('input', refreshPolygonInfo);

function setGearType(type) {
  for (const b of $$('#gr-type button')) b.classList.toggle('on', b.dataset.gearType === type);
  for (const el of $$('[data-gear]')) el.hidden = !el.dataset.gear.split(' ').includes(type);
  refreshGearInfo();
}

/** What the gear in the dialog meshes with, and how far apart the centres go. */
function refreshGearInfo() {
  const type = $('#gr-type .on')?.dataset.gearType;
  const m = num('#gr-module'), z = num('#gr-teeth'), wd = num('#gr-wormd');
  const d = m * z;
  $('#gr-info').textContent = {
    spur: `Pitch diameter ${fmt(d)} mm, tips ${fmt(d + 2 * m)} mm. It meshes with any module ${fmt(m)} gear: centres (this + other pitch diameter) / 2 apart, e.g. ${fmt(d)} mm from an identical one. Pairs with a module ${fmt(m)} rack too.`,
    rack: `Pairs with a module ${fmt(m)} spur gear (pinion): the gear's centre goes its pitch radius (module x teeth / 2) above the rack's pitch line, ${fmt(m)} mm below the tooth tips. ${fmt(Math.PI * m)} mm per tooth.`,
    worm: `Pairs with a module ${fmt(m)} worm wheel made for a ${fmt(wd)} mm worm: axes crossed, centres (worm + wheel pitch diameter) / 2 apart.`,
    worm_wheel: `Pitch diameter ${fmt(d)} mm. Its worm (module ${fmt(m)}, ${fmt(wd)} mm) sits crossed, centres ${fmt((d + wd) / 2)} mm apart. One worm turn moves it ${fmt(num('#gr-starts') || 1)} tooth${num('#gr-starts') > 1 ? 's' : ''}.`,
  }[type] || '';
}

const ISO_PITCH = { 1.6: 0.35, 2: 0.4, 2.5: 0.45, 3: 0.5, 4: 0.7, 5: 0.8, 6: 1, 8: 1.25, 10: 1.5, 12: 1.75, 14: 2, 16: 2, 20: 2.5, 24: 3 };

function setThreadType(type) {
  for (const b of $$('#th-type button')) b.classList.toggle('on', b.dataset.threadType === type);
  for (const el of $$('[data-thread]')) el.hidden = !el.dataset.thread.split(' ').includes(type);
}

for (const id of ['#gr-module', '#gr-teeth', '#gr-wormd', '#gr-starts']) $(id).addEventListener('input', refreshGearInfo);
$('#th-d').addEventListener('input', () => { const p = ISO_PITCH[num('#th-d')]; if (p) $('#th-pitch').value = p; });

/** Grow or shrink the selected 2D shapes' outlines (`delta` mm), or round their corners. */
async function offset2d(delta, roundRadius = 0) {
  const parts = selection.filter((p) => p.sketch);
  if (!parts.length || editing || !(Math.abs(delta) > 0 || roundRadius > 0)) return;
  await editOp(async () => {
    const res = await engine.run(roundRadius ? 'Rounding corners' : delta > 0 ? 'Growing' : 'Shrinking', 'offset2d',
      { shapes_sets: parts.map((p) => p.plateShapes()), delta, round_radius: roundRadius });
    const gone = parts.filter((p, i) => !res[i].length);
    if (gone.length) throw new Error(`${gone.map((p) => p.name).join(', ')} would disappear entirely: try a smaller ${roundRadius ? 'radius' : 'amount'}`);
    const added = res.map((shapes, i) => sketchPart(shapes, parts[i].name, parts[i].color));
    doCmd(replaceCmd(roundRadius ? `Round corners ${fmt(roundRadius)} mm` : `${delta > 0 ? 'Grow' : 'Shrink'} ${fmt(Math.abs(delta))} mm`, parts, added));
  });
}

/** The convex hull around the selection: one solid, or one 2D shape for 2D shapes. */
async function hull(parts = [...selection]) {
  if (!parts.length || editing) return;
  const flat = parts.filter((p) => p.sketch).length;
  if (flat && flat < parts.length) { toast('2D shapes are hulled with other 2D shapes; extrude them first to hull them with solids', { error: true }); return; }
  await editOp(async () => {
    let result;
    if (flat) {
      const shapes = await engine.run('Hull', 'hull2d', { shapes_sets: parts.map((p) => p.plateShapes()) });
      result = sketchPart(shapes, `${parts[0].name} hull`, parts[0].color);
    } else {
      const r = await engine.run(`Hull: ${parts.length} object${parts.length > 1 ? 's' : ''}`, 'hull', { items: parts.map((p) => p.item()), name: `${parts[0].name} hull` });
      result = Part.fromEngine(r, { matrix: translation(...r.center), color: parts[0].color });
    }
    doCmd(replaceCmd('Hull', parts, [result]));
  });
}

/** A hollow hull around the selection: a closed shell, its inside wall at least the standoff
 *  from the objects and its wall the thickness thick. The objects stay. */
async function shell(parts = [...selection]) {
  if (!parts.length || editing) return;
  if (parts.some((p) => p.sketch)) { toast('Shell wraps solids: extrude 2D shapes first', { error: true }); return; }
  const thickness = parseFloat($('#shell-thick').value), standoff = parseFloat($('#shell-standoff').value) || 0;
  if (!(thickness > 0)) { toast('Set a shell thickness above 0', { error: true }); return; }
  if (standoff < 0) { toast('The standoff can\'t be negative', { error: true }); return; }
  await editOp(async () => {
    const r = await engine.run(`Shell: ${parts.length} object${parts.length > 1 ? 's' : ''}`, 'shell',
      { items: parts.map((p) => p.item()), thickness, standoff, bottom: $('#shell-bottom').value, name: `${parts[0].name} shell` });
    const result = Part.fromEngine(r, { matrix: translation(...r.center), color: parts[0].color });
    doCmd(replaceCmd(`Shell ${fmt(thickness)} mm`, [], [result]));
  });
}

// --- 2D shapes into solids: extrude and revolve ---------------------------------------

const revolve = { axis: 'y', key: null };   // key: the selection the axis position was set for

/** The revolve axis as a point and direction on the plate. */
function revolveAxis() {
  const v = parseFloat($('#rev-pos').value) || 0;
  return revolve.axis === 'y' ? { point: [v, 0], dir: [0, 1] } : { point: [0, v], dir: [1, 0] };
}

/** Put the axis along the selection's left edge (Y axis) or bottom edge (X axis). */
function resetRevolveAxis() {
  const box = selectionBox(selection);
  $('#rev-pos').value = fmt(revolve.axis === 'y' ? box.min.x : box.min.y);
  refreshAxisGuide();
}

function refreshAxisGuide() {
  if (refreshPatternGuide()) return;
  const flat = selection.length && selection.every((p) => p.sketch);
  if (!flat) { vp.hideGuide(); return; }
  const key = selection.map((p) => p.uid).join();
  if (revolve.key !== key) { revolve.key = key; resetRevolveAxis(); return; }
  const box = selectionBox(selection);
  const { point, dir } = revolveAxis();
  const [lo, hi] = revolve.axis === 'y' ? [box.min.y, box.max.y] : [box.min.x, box.max.x];
  const pad = Math.max(5, (hi - lo) * 0.25);
  const at = (t) => new THREE.Vector3(point[0] + dir[0] * t, point[1] + dir[1] * t, 0.05);
  vp.showGuide(at(lo - pad), at(hi + pad));
}

async function makeSolid(kind) {
  const parts = selection.filter((p) => p.sketch);
  if (!parts.length || editing) return;
  const shapes = parts.flatMap((p) => p.plateShapes());
  const name = parts[0].name;
  let args, label;
  if (kind === 'extrude') {
    const height = num('#ext-height');
    if (!(height > 0)) { fail(new Error('The height must be more than 0')); return; }
    const twist = num('#ext-twist') || 0, scale = (num('#ext-scale') || 100) / 100;
    args = { shapes, height, name, twist, scale };
    label = `Extrude ${fmt(height)} mm` + (twist ? `, twist ${fmt(twist)}°` : '') + (scale !== 1 ? `, top ${fmt(scale * 100)}%` : '');
  } else if (kind === 'loft' || kind === 'sweep') {
    if (parts.length !== 2) { fail(new Error(`Select exactly two 2D shapes: the ${kind === 'loft' ? 'bottom, then the top' : 'profile, then the path'}`)); return; }
    const [a, b] = parts.map((p) => p.plateShapes());
    if (kind === 'loft') {
      const height = num('#loft-height');
      if (!(height > 0)) { fail(new Error('The height must be more than 0')); return; }
      args = { bottom: a, top: b, height, name };
      label = `Loft ${fmt(height)} mm`;
    } else {
      args = { profile: a, path: b, name: `${name} sweep` };
      label = `Sweep around ${parts[1].name}`;
    }
  } else {
    const { point, dir } = revolveAxis();
    const angle = num('#rev-angle');
    args = { shapes, axis_point: point, axis_dir: dir, angle, segments: Math.round(num('#rev-segments')) || 64, upright: $('#rev-upright').checked, name };
    label = angle >= 360 ? 'Revolve' : `Revolve ${fmt(angle)}°`;
  }
  const keep = $('#keep-sketch').checked;
  await editOp(async () => {
    const r = await engine.run({ extrude: 'Extruding', revolve: 'Revolving', loft: 'Lofting', sweep: 'Sweeping' }[kind], kind, args);
    const solid = Part.fromEngine(r, { matrix: translation(...r.center), name: r.name || name, color: parts[0].color });
    doCmd(replaceCmd(label, keep ? [] : parts, [solid]));
    toast(`${label}: ${solid.triangles.toLocaleString()} triangles`);
  });
}

$('#rev-pos').addEventListener('input', refreshAxisGuide);
for (const id of ['#tx-size', '#tx-depth', '#tx-rotate', '#tx-detail', '#rev-pos', '#ext-height', '#ext-twist', '#ext-scale', '#loft-height', '#rev-angle', '#rev-segments', '#off-delta', '#round-r']) {
  $(id).addEventListener('keydown', (e) => { if (e.key === 'Enter') $(id).blur(); e.stopPropagation(); });
}

// --- generated objects: text, pictures, SVG -------------------------------------------

const gen = { kind: null, path: null, editing: null };   // what the dialog is showing
let fontsLoaded = null;

function loadFonts() {
  fontsLoaded ??= engine.run('Reading installed fonts', 'fonts', {}, { background: true }).then((fonts) => {
    const fam = $('#t-family');
    fam.replaceChildren(...fonts.map((f) => new Option(f.family, f.family)));
    fam.fonts = new Map(fonts.map((f) => [f.family, f.styles]));
    const saved = rememberedText();
    setFont(saved.family || 'Arial', saved.style || 'Bold');
  }).catch((err) => { fontsLoaded = null; fail(err); });
  return fontsLoaded;
}

function setFont(family, style) {
  const fam = $('#t-family');
  if (fam.fonts && !fam.fonts.has(family)) family = fam.fonts.has('Arial') ? 'Arial' : fam.options[0]?.value;
  fam.value = family;
  const styles = fam.fonts?.get(family) || [style];
  $('#t-style').replaceChildren(...styles.map((s) => new Option(s, s)));
  $('#t-style').value = styles.includes(style) ? style : styles.includes('Regular') ? 'Regular' : styles[0];
}
$('#t-family').addEventListener('change', () => setFont($('#t-family').value, $('#t-style').value));

function rememberedText() {
  try { return JSON.parse(localStorage.getItem('text-settings')) || {}; } catch { return {}; }
}

function showGenerator(kind, { path = null, editing = null, makerId = null } = {}) {
  if (!$('#head-dialog').hidden) hideHeadDialog();
  gen.kind = kind;
  gen.makerId = editing?.recipe?.maker || makerId;
  gen.path = path;
  gen.editing = editing;
  const r = editing?.recipe;
  const title = { text: 'Text', image: 'Picture', svg: 'SVG', shape: SHAPE_NAMES[r?.shape], gear: 'Gear', thread: 'Bolt / nut / thread', maker: makers.byId.get(gen.makerId)?.name, step: 'STEP part' }[kind];
  $('#gen-title').textContent = editing && editing.name !== title ? `${title}: ${editing.name}` : title;
  for (const b of $$('.gen-body')) b.hidden = b.dataset.kind !== kind;
  $('#gen-apply').textContent = editing ? 'Update' : 'Add';
  if (kind === 'text') {
    const t = r || rememberedText();
    if (r) $('#t-text').value = r.text;
    for (const k of ['size', 'depth', 'spacing']) if (t[k] != null) $(`#t-${k}`).value = t[k];
    setAlign(t.align || 'center');
    loadFonts().then(() => setFont(t.family || 'Arial', t.style || 'Bold'));
  } else if (kind === 'gear') {
    if (r) {
      const ids = { module: 'module', teeth: 'teeth', thickness: 'thickness', bore: 'bore', helix_angle: 'helix', base: 'base',
        pitch_diameter: 'wormd', worm_diameter: 'wormd', length: 'length', starts: 'starts' };
      for (const [k, v] of Object.entries(r)) if (ids[k]) $(`#gr-${ids[k]}`).value = fmt(v);
    }
    setGearType(r?.type || $('#gr-type .on').dataset.gearType);
  } else if (kind === 'thread') {
    if (r) {
      const ids = { diameter: 'd', pitch: 'pitch', length: 'length', height: 'height', across_flats: 'flats', head_diameter: 'headd', key: 'key', clearance: 'clearance' };
      for (const id of ['height', 'flats', 'headd', 'key']) $(`#th-${id}`).value = '';
      for (const [k, v] of Object.entries(r)) if (ids[k]) $(`#th-${ids[k]}`).value = fmt(v);
    }
    setThreadType(r?.type || $('#th-type .on').dataset.threadType);
  } else if (kind === 'shape') {
    for (const el of $$('[data-shape-fields]')) el.hidden = el.dataset.shapeFields !== r.shape;
    for (const [k, v] of Object.entries(r)) if (SHAPE_FIELDS[r.shape]?.includes(k)) shapeField(r.shape, k).value = fmt(v);
    if (r.shape === 'polygon') refreshPolygonInfo();
  } else if (kind === 'maker') {
    showMaker(gen.makerId, editing);
  } else if (kind === 'step') {
    showStepPart(editing);
  } else if (kind === 'image') {
    $('#i-file').textContent = path.split(/[\\/]/).pop();
    if (r) {
      for (const k of ['width', 'depth', 'smoothing', 'base', 'height', 'resolution']) if (r[k] != null) $(`#i-${k}`).value = r[k];
      if (r.mode === 'plate') { $('#i-thick').value = r.depth; $('#i-depth').value = 2; }
      if (r.threshold != null) $('#i-threshold').value = Math.round(r.threshold * 100);
      $('#i-invert').checked = !!r.invert;
    }
    setImageMode(r?.mode || 'plate');
  } else {
    $('#s-file').textContent = path.split(/[\\/]/).pop();
    if (r) { $('#s-width').value = r.width ?? ''; $('#s-depth').value = r.depth; }
    setSvgMode(r ? 'solid' : $('#s-mode .on')?.dataset.smode || 'solid');
  }
  $('#gen-dialog').hidden = false;
  if (kind === 'text') { $('#t-text').focus(); $('#t-text').select(); }
}

function hideGenerator() { closePoseEditor(); stopFacePick(); stopDomeFaces(); $('#gen-dialog').hidden = true; gen.editing = null; }

function setAlign(align) {
  for (const b of $$('#t-align button')) b.classList.toggle('on', b.dataset.align === align);
}

function setImageMode(mode) {
  for (const b of $$('#i-mode button')) b.classList.toggle('on', b.dataset.imode === mode);
  for (const el of $$('[data-for]')) el.hidden = !el.dataset.for.split(' ').includes(mode);
  if (!gen.editing) $('#i-width').value = mode === 'outline' ? 50 : 100;
}

/** SVG: extruded straight away ("solid"), or brought in as a 2D shape ("flat") to extrude or revolve. */
function setSvgMode(mode) {
  for (const b of $$('#s-mode button')) b.classList.toggle('on', b.dataset.smode === mode);
  $('#s-depth-row').hidden = mode === 'flat';
}

const num = (id) => parseFloat($(id).value);

/** The engine command and arguments the dialog currently describes. */
function generatorRequest() {
  if (gen.kind === 'text') {
    const args = {
      text: $('#t-text').value, family: $('#t-family').value, style: $('#t-style').value,
      size: num('#t-size'), depth: num('#t-depth'), spacing: num('#t-spacing') || 0,
      align: $('#t-align .on')?.dataset.align || 'center',
    };
    if (!args.text.trim()) throw new Error('Type some text first');
    const { text, ...remember } = args;
    try { localStorage.setItem('text-settings', JSON.stringify(remember)); } catch { /* not kept */ }
    return ['text', args, `Text "${args.text.trim().slice(0, 20)}"`];
  }
  if (gen.kind === 'gear') {
    const type = $('#gr-type .on').dataset.gearType;
    const v = (id) => num(`#gr-${id}`);
    const params = {
      spur: { module: v('module'), teeth: v('teeth'), thickness: v('thickness'), bore: v('bore') || 0, helix_angle: v('helix') || 0 },
      rack: { module: v('module'), teeth: v('teeth'), thickness: v('thickness'), base: v('base') },
      worm: { module: v('module'), pitch_diameter: v('wormd'), length: v('length'), starts: v('starts'), bore: v('bore') || 0 },
      worm_wheel: { module: v('module'), teeth: v('teeth'), thickness: v('thickness'), bore: v('bore') || 0, worm_diameter: v('wormd'), starts: v('starts') },
    }[type];
    return ['gear', { type, params }, { spur: 'Gear', rack: 'Rack', worm: 'Worm', worm_wheel: 'Worm wheel' }[type]];
  }
  if (gen.kind === 'thread') {
    const type = $('#th-type .on').dataset.threadType;
    const v = (id) => (Number.isFinite(num(`#th-${id}`)) ? num(`#th-${id}`) : null);
    const params = { diameter: v('d'), pitch: v('pitch'), clearance: v('clearance') ?? 0 };
    if (type === 'nut') Object.assign(params, { height: v('height'), across_flats: v('flats') });
    else params.length = v('length');
    if (type === 'bolt') params.across_flats = v('flats');
    if (type === 'socket') Object.assign(params, { head_diameter: v('headd'), key: v('key') });
    const name = type === 'socket' ? `M${fmt(params.diameter)}x${fmt(params.length)} cap screw` : `M${fmt(params.diameter)} ${type}`;
    return ['thread', { type, params }, name];
  }
  if (gen.kind === 'shape') {
    const shape = gen.editing.recipe.shape;
    const params = Object.fromEntries(SHAPE_FIELDS[shape].map((k) => [k, num(shape === 'polygon' ? `#sh-p-${k}` : `#sh-${k}`)]));
    return ['shape', { kind: shape, params }, shape === 'polygon' ? polygonName(Math.round(params.sides)) : SHAPE_NAMES[shape]];
  }
  if (gen.kind === 'image') {
    const mode = $('#i-mode .on').dataset.imode;
    const args = { path: gen.path, mode, width: num('#i-width') };
    if (mode === 'plate') return ['image', { ...args, depth: num('#i-thick') }, 'Picture'];
    if (mode === 'outline') Object.assign(args, { depth: num('#i-depth'), threshold: num('#i-threshold') / 100, smoothing: num('#i-smoothing'), invert: $('#i-invert').checked });
    else Object.assign(args, { base: num('#i-base'), height: num('#i-height'), resolution: num('#i-resolution') });
    return ['image', args, { outline: 'Picture outline', relief: 'Height map', lithophane: 'Lithophane' }[mode]];
  }
  if ($('#s-mode .on')?.dataset.smode === 'flat') return ['svg_outline', { path: gen.path, width: num('#s-width') || null }, 'SVG 2D shape'];
  return ['svg', { path: gen.path, depth: num('#s-depth'), width: num('#s-width') || null }, 'SVG'];
}

/** An SVG as a 2D shape: where the object being edited was, or a free spot on the plate. */
async function applySvgOutline(args, label, old) {
  await editOp(async () => {
    const r = await engine.run(`Reading ${args.path.split(/[\\/]/).pop()}`, 'svg_outline', args);
    const part = sketchPart(r.shapes, r.name);
    const keepSpot = old && sceneParts.includes(old);
    if (keepSpot) {
      const c = old.worldBox().getCenter(new THREE.Vector3());
      part.setMatrix(translation(c.x, c.y, 0));
    } else placeOnPlate([part]);
    doCmd(replaceCmd(keepSpot ? `Edit ${old.name}` : `Add ${label}`, keepSpot ? [old] : [], [part]));
    hideGenerator();
    toast(`${label}: use Extrude or Revolve in the panel to make it a solid`);
  });
}

async function applyGenerator() {
  if (gen.kind === 'maker') return applyMaker();
  if (gen.kind === 'step') return applyStepPart();
  let cmd, args, label;
  try { [cmd, args, label] = generatorRequest(); } catch (err) { fail(err); return; }
  const old = gen.editing;
  if (cmd === 'svg_outline') return applySvgOutline(args, label, old);
  await editOp(async () => {
    const r = await engine.run(old ? `Updating ${old.name}` : `Making ${label.toLowerCase()}`, cmd, args);
    if (old && sceneParts.includes(old)) {
      // Same placement: undo the old mesh's offset in the generator frame, apply the new one's.
      const [x0, y0, z0] = old.genCenter;
      const m = old.mesh.matrix.clone().multiply(translation(-x0, -y0, -z0)).multiply(translation(...r.center));
      const part = Part.fromEngine(r, { matrix: m, color: old.color });
      if (old.placement) placeOn(part, old.placement);
      else if (keepOnPlate && Math.abs(old.worldBox().min.z) < 1e-3) part.setMatrix(translation(0, 0, -part.worldBox().min.z).multiply(part.mesh.matrix.clone()));
      doCmd(replaceCmd(`Edit ${old.name}`, [old], [part]));
      gen.editing = part;
      const title = $('#gen-title').textContent.split(':')[0];
      $('#gen-title').textContent = part.name !== title ? `${title}: ${part.name}` : title;
    } else {
      const part = Part.fromEngine(r, { matrix: translation(...r.center) });
      placeOnPlate([part]);
      doCmd(replaceCmd(`Add ${label}`, [], [part]));
      gen.editing = part;
      $('#gen-apply').textContent = 'Update';
    }
    toast(`${label}: ${gen.editing.triangles.toLocaleString()} triangles`);
  });
}

async function importPicture(path) {
  path = path || await host.openImageDialog();
  if (!path) return;
  showGenerator(/\.svg$/i.test(path) ? 'svg' : 'image', { path });
}

/** Rebuild a picture plate as a height map, lithophane or outline, same width and spot; the dialog
 * stays open on its settings to fine-tune. */
async function convertPicture(part, mode) {
  showGenerator('image', { path: part.recipe.path, editing: part });
  setImageMode(mode);
  await applyGenerator();
}

function editRecipe(part) {
  const r = part.recipe;
  if (!r) return;
  showGenerator(r.kind, { path: r.path || null, editing: part });
}

// --- STEP parts: meshed again from the file's exact surfaces; holes, rounded edges and flat faces changed

/** The STEP files parts came from, by key: base64 of the file, kept with the project so a part
 * can be meshed again from its exact surfaces. */
const stepSources = new Map();

/** "Ø4 · through · countersunk Ø8": a hole as the dialog lists it. */
function holeText(h) {
  const ends = (h.ends || []).map((e) => (e.kind === 'countersink' ? `countersunk Ø${fmt(e.diameter)}`
    : e.kind === 'drill point' ? (e.tip > 0 ? `${fmt(e.angle)}° point to Ø${fmt(e.tip)}` : `${fmt(e.angle)}° drill point`) : null)).filter(Boolean);
  return [`Ø${fmt(h.diameter)}`, h.through ? 'through' : `${fmt(h.depth)} deep`, ...ends].join(' · ');
}

/** "R3 · 8 outside edges meeting at 4 rounded corners": a set of rounds as the dialog lists it. */
function roundText(f) {
  const size = f.variable ? `R${fmt(f.variable[0])}–${fmt(f.variable[1])} variable` : `R${fmt(f.radius)}`;
  const side = f.convex ? 'outside' : 'inside';
  if (f.kind === 'ring') return `${size} · ${side} round a Ø${fmt(f.diameter)} edge`;
  const along = f.toward ? ` along ${f.toward.replace('-', '−')}` : '';
  const corners = f.members > 1 ? ' · meets rounded corners' : '';
  return `${size} · ${f.convex ? 'outside edge' : 'inside corner'} · ${fmt(f.length)} long${along}${corners}`;
}

const AXIS_NAMES = [[[1, 0, 0], '+X'], [[-1, 0, 0], '−X'], [[0, 1, 0], '+Y'], [[0, -1, 0], '−Y'], [[0, 0, 1], '+Z'], [[0, 0, -1], '−Z']];
function faceText(f) {
  const facing = AXIS_NAMES.find(([v]) => v[0] * f.normal[0] + v[1] * f.normal[1] + v[2] * f.normal[2] > 0.999)?.[1];
  return `Flat face · ${fmt(Math.round(f.area))} mm²${facing ? ` · facing ${facing} in the file` : ''}`;
}

/** One row of a STEP list: `text`, and a number input holding `value` for item `id` (`file`: its
 * value in the file, to show it changed); disabled with `why` when it cannot change. */
function stepRow(text, id, value, file, { why = null, title = '', min = 0, max = null, step = 0.05 } = {}) {
  const row = document.createElement('div');
  row.className = 'hole';
  const label = document.createElement('span');
  label.textContent = text;
  const input = document.createElement('input');
  Object.assign(input, { type: 'number', step, value: fmt(value) });
  if (min !== null) input.min = min;
  if (max !== null) input.max = max;
  input.dataset.id = id;
  input.dataset.file = file;
  input.disabled = !!why;
  row.title = why || title;
  const mark = () => row.classList.toggle('changed', Math.abs(parseFloat(input.value) - file) > 1e-9);
  input.addEventListener('input', mark);
  mark();
  row.append(label, input);
  return row;
}

function showStepPart(part) {
  const r = part.recipe;
  stopFacePick();
  $('#st-file').textContent = `From ${r.file}${r.of > 1 ? `, solid ${r.solid + 1} of ${r.of}` : ''}.`
    + (stepSources.has(r.source) ? '' : ' The file is not in this project any more, so this part cannot change.');
  $('#st-fineness').value = r.fineness;
  const found = r.found || [];
  $('#st-hole-tools').hidden = !found.some((h) => h.resizable);
  $('#st-holes').replaceChildren(...found.map((h) => stepRow(holeText(h), h.id, r.holes?.[h.id] ?? h.diameter, h.diameter, {
    title: `In the file: Ø${fmt(h.diameter)} mm. 0 fills it in.`,
    why: h.resizable ? null : 'This hole cannot be resized here: an end of it is slanted, curved or something else 3DTools cannot rebuild.',
  })));
  $('#st-note').textContent = found.length ? `${found.length} round hole${found.length > 1 ? 's' : ''} found.` : 'No round holes found.';
  const rounds = r.rounds || [];
  $('#st-rounds-note').hidden = !rounds.length;
  $('#st-rounds').replaceChildren(...rounds.map((f) => {
    const now = r.fillets?.[f.id];
    const [a, b] = Array.isArray(now) ? now : [now, now];
    const row = stepRow(roundText(f), f.id, a ?? (f.variable ? NaN : f.radius), f.variable ? NaN : f.radius, {
      max: f.max_radius, step: 0.25,
      title: (f.variable ? `Its radius changes along it (R${fmt(f.variable[0])} to R${fmt(f.variable[1])}); a radius here makes it one radius all along, or two a straight taper. `
        : `In the file: R${fmt(f.radius)} mm. `) + `At most R${fmt(f.max_radius ?? 0)} fits. 0 makes the edge sharp.`
        + (f.members > 1 ? ' Where it meets other rounds at a corner, the corner is rebuilt with them: a ball where three of one radius meet, mitred otherwise.' : '')
        + (f.taper ? ` A second radius makes it taper to that one at its ${(f.toward || '').replace('-', '−')} end.` : ''),
      why: f.resizable ? null : 'This rounded edge cannot be resized here: an end of it meets something other than a flat face square to it or a rounded corner of three rounds.',
    });
    const input = row.querySelector('input');
    if (f.variable && now === undefined) { input.value = ''; input.placeholder = `${fmt(f.variable[0])}–${fmt(f.variable[1])}`; }
    if (f.taper && f.resizable) {
      // the radius at its far end: blank (or the same) keeps it one radius all along
      const end = document.createElement('input');
      Object.assign(end, { type: 'number', step: 0.25, min: 0, placeholder: 'to', title: `Taper: the radius at its ${(f.toward || 'far').replace('-', '−')} end (blank: the same all along)` });
      if (f.max_radius != null) end.max = f.max_radius;
      if (b !== undefined && b !== a) end.value = fmt(b);
      end.className = 'taper';
      input.after(end);
      const mark = () => row.classList.toggle('changed', end.value !== '' || Math.abs(parseFloat(input.value) - f.radius) > 1e-9);
      end.addEventListener('input', mark);
      input.addEventListener('input', mark);
      mark();
    }
    return row;
  }));
  $('#st-stretch').checked = r.stretch !== false;
  stepFaceRows(r.faces || {}, r.face_info || {});
}

/** The rows of the faces moved (or picked to move): {id: mm}, with what each face is. */
function stepFaceRows(moves, info) {
  $('#st-faces').replaceChildren(...Object.entries(moves).map(([id, d]) => {
    const row = stepRow(info[id] ? faceText(info[id]) : `Flat face ${id}`, id, d, 0, { min: null, step: 0.5, title: 'mm out along the face (negative: in). 0 puts it back.' });
    row.dataset.info = JSON.stringify(info[id] || null);
    return row;
  }));
}

let facePicking = false;

function stopFacePick() {
  if (!facePicking) return;
  facePicking = false;
  vp.cancelPickSurface();
  $('#pick-hint').hidden = true;
}

/** Click a flat face of the part being edited: it joins the list, to move. */
function startFacePick() {
  const part = gen.editing;
  if (!part || part.recipe?.kind !== 'step') return;
  const source = stepSources.get(part.recipe.source);
  if (!source) { fail(new Error('This part’s STEP file is not in this project any more')); return; }
  facePicking = true;
  showPickHint('Click a flat face of the part to push or pull it. Esc cancels.');
  vp.pickSurface(sceneParts.filter((p) => p !== part), async (hit) => {
    facePicking = false;
    $('#pick-hint').hidden = true;
    if (hit.part !== part) return;
    // into the file's coordinates: undo the part's placement, put back its centre
    const inv = part.mesh.matrix.clone().invert();
    const local = hit.point.clone().applyMatrix4(inv);
    const point = [local.x + part.genCenter[0], local.y + part.genCenter[1], local.z + part.genCenter[2]];
    const n = hit.normal.clone().applyMatrix3(new THREE.Matrix3().getNormalMatrix(inv)).normalize();
    const moves = currentFaceMoves();
    try {
      const face = await engine.run('Finding the face', 'step_face_at', {
        source, solid: part.recipe.solid, file: part.recipe.file, point, normal: n.toArray(), faces: moves,
      });
      const info = { ...(part.recipe.face_info || {}), ...faceInfoFromRows(), [face.id]: face };
      if (!(face.id in moves)) moves[face.id] = 0;
      stepFaceRows(moves, info);
      $(`#st-faces input[data-id="${face.id}"]`)?.focus();
    } catch (err) { fail(err); }
  });
}
$('#st-pick-face').addEventListener('click', startFacePick);

function currentFaceMoves() {
  const out = {};
  for (const input of document.querySelectorAll('#st-faces input')) {
    const d = parseFloat(input.value);
    out[input.dataset.id] = Number.isFinite(d) ? d : 0;
  }
  return out;
}

function faceInfoFromRows() {
  const out = {};
  for (const row of document.querySelectorAll('#st-faces .hole')) {
    const info = JSON.parse(row.dataset.info || 'null');
    if (info) out[info.id] = info;
  }
  return out;
}

function setEveryHole(offset) {
  for (const input of document.querySelectorAll('#st-holes input:not(:disabled)')) {
    input.value = fmt(Math.max(0, parseFloat(input.dataset.file) + offset));
    input.dispatchEvent(new Event('input'));
  }
}
$('#st-all-apply').addEventListener('click', () => setEveryHole(parseFloat($('#st-all').value) || 0));
$('#st-reset').addEventListener('click', () => setEveryHole(0));

/** {id: value} of a list's inputs that differ from the file (or are kept: faces at 0 drop out). */
function changedValues(list, what) {
  const out = {};
  for (const input of document.querySelectorAll(`${list} input:not(:disabled)`)) {
    if (input.value === '' && input.placeholder) continue; // a variable round left as it is
    const v = parseFloat(input.value);
    if (!Number.isFinite(v)) throw new Error(`Enter a number for every ${what}`);
    const file = parseFloat(input.dataset.file);
    if (!Number.isFinite(file) || Math.abs(v - file) > 1e-9) out[input.dataset.id] = v;
  }
  return out;
}

/** The rounds' radii changed in the dialog: {id: radius, or [from, to] for a taper}. */
function roundValues() {
  const out = {};
  for (const row of document.querySelectorAll('#st-rounds .hole')) {
    const [input, end] = row.querySelectorAll('input');
    if (input.disabled || (input.value === '' && input.placeholder && !end?.value)) continue;
    const v = parseFloat(input.value);
    if (!Number.isFinite(v)) throw new Error('Enter a number for every rounded edge');
    const to = end && end.value !== '' ? parseFloat(end.value) : v;
    if (!Number.isFinite(to)) throw new Error('Enter a number (or nothing) for every taper');
    const file = parseFloat(input.dataset.file);
    if (Math.abs(to - v) > 1e-9) out[input.dataset.id] = [v, to];
    else if (!Number.isFinite(file) || Math.abs(v - file) > 1e-9) out[input.dataset.id] = v;
  }
  return out;
}

async function applyStepPart() {
  const old = gen.editing;
  if (!old || !sceneParts.includes(old)) return;
  stopFacePick();
  let holes, fillets, faces;
  try {
    holes = changedValues('#st-holes', 'hole');
    fillets = roundValues();
    faces = changedValues('#st-faces', 'face');
  } catch (err) { fail(err); return; }
  const faceInfo = { ...(old.recipe.face_info || {}), ...faceInfoFromRows() };
  const part = await remakeStep(old, { fineness: num('#st-fineness'), holes, fillets, faces, faceInfo, stretch: $('#st-stretch').checked });
  if (part) { gen.editing = part; showStepPart(part); }
}

/** STEP part `old` meshed again from its file, in its place: `fineness` (mm), `holes` ({id:
 * diameter}), `fillets` ({id: radius}), `faces` ({id: mm out}); anything not given as in the
 * file. `faceInfo` describes the faces, for the dialog. The new part; none on failure. */
async function remakeStep(old, { fineness, holes = {}, fillets = {}, faces = {}, faceInfo = null, stretch = old.recipe.stretch !== false }) {
  const r = old.recipe;
  const source = stepSources.get(r.source);
  return editOp(async () => {
    if (!source) throw new Error(`${old.name}: its STEP file is not in this project any more; open the file again`);
    if (!(fineness > 0 && fineness <= 10)) throw new Error('Fineness: between 0 and 10 mm');
    const res = await engine.run(`Updating ${old.name}`, 'step_part', { source, solid: r.solid, fineness, holes, fillets, faces, stretch, file: r.file, name: old.name });
    res.recipe.of = r.of;
    const info = faceInfo || r.face_info || {};
    res.recipe.face_info = Object.fromEntries(Object.keys(res.recipe.faces).filter((id) => info[id]).map((id) => [id, info[id]]));
    const [x0, y0, z0] = old.genCenter;
    const m = old.mesh.matrix.clone().multiply(translation(-x0, -y0, -z0)).multiply(translation(...res.center));
    const part = Part.fromEngine(res, { matrix: m, color: old.color });
    Object.assign(part, { group: old.group, hidden: old.hidden, transparent: old.transparent, locked: old.locked });
    part.applyLook();
    doCmd(replaceCmd(`Edit ${old.name}`, [old], [part]));
    checkHealth([part]);
    const n = (o) => Object.keys(o).length;
    const said = [[n(holes), 'hole'], [n(fillets), 'rounded edge'], [n(faces), 'face']].filter(([k]) => k).map(([k, w]) => `${k} ${w}${k > 1 ? 's' : ''}`);
    toast(`${part.name}: ${part.triangles.toLocaleString()} triangles${said.length ? `, ${said.join(', ')} changed` : ''}`);
    return part;
  });
}

// --- makers: parametric parts, their settings described by the engine ------------------

const makers = { list: [], byId: new Map(), controls: new Map(), shapes: null };
const SVG_NS = 'http://www.w3.org/2000/svg';

async function loadMakers() {
  try {
    makers.list = await engine.run('Reading makers', 'makers', {}, { background: true });
  } catch (err) {
    if (!(err instanceof engine.Cancelled)) console.warn(err);
    return;
  }
  makers.byId = new Map(makers.list.map((m) => [m.id, m]));
  // one list from the engine, four menus: Makers, Modules (electronics to design around),
  // Structural (framing), Machines (gears and drives) and Models (tabletop figures and creatures). Each group shows once, where it first appears, with all its makers.
  const menuItems = (list) => {
    const groups = new Map();
    for (const m of list) {
      if (!groups.has(m.group)) groups.set(m.group, []);
      groups.get(m.group).push(m);
    }
    const items = [];
    for (const [group, members] of groups) {
      const h = document.createElement('div');
      h.className = 'menu-group';
      h.textContent = group;
      items.push(h);
      for (const m of members) {
        const b = document.createElement('button');
        b.dataset.maker = m.id;
        b.textContent = `${m.name}…`;
        b.title = m.help;
        items.push(b);
      }
    }
    return items;
  };
  const items = menuItems(makers.list.filter((m) => !['modules', 'structural', 'machines', 'miniatures'].includes(m.menu)));
  $('#module-menu').replaceChildren(...menuItems(makers.list.filter((m) => m.menu === 'modules')));
  $('#structural-menu').replaceChildren(...menuItems(makers.list.filter((m) => m.menu === 'structural')));
  $('#machine-menu').replaceChildren(...menuItems(makers.list.filter((m) => m.menu === 'machines')));
  $('#miniature-menu').replaceChildren(...menuItems(makers.list.filter((m) => m.menu === 'miniatures')));
  const scans = document.createElement('div');
  scans.className = 'menu-group';
  scans.textContent = 'Scans';
  const headItem = document.createElement('button');
  headItem.dataset.action = 'head-dialog';
  headItem.textContent = 'Head scan…';
  headItem.title = 'Clean up a head scan: close its surface, make it symmetric, reshape it from front and side profiles';
  items.push(scans, headItem);
  $('#maker-menu').replaceChildren(...items);
}

// --- head scan popup (from the Makers menu) ---

function showHeadDialog() {
  $('#maker-menu').hidden = true;
  hideGenerator();
  $('#head-dialog').hidden = false;
  refresh();
}

function hideHeadDialog() {
  endHeadMirror();
  endHeadProfiles();
  $('#head-dialog').hidden = true;
  refresh();
}

function refreshHeadDialog() {
  if ($('#head-dialog').hidden) return;
  const n = selection.length;
  const ok = n === 1 && !selection[0].sketch;
  const t = $('#hd-target');
  t.textContent = ok ? `Working on: ${selection[0].name}` : n ? 'Select just the head scan (one 3D object).' : 'Select the head scan to work on.';
  t.classList.toggle('muted', !ok);
  for (const b of $$('#head-dialog button:not(#head-close)')) {
    if (b.dataset.needs) b.disabled ||= !ok;
    else b.disabled = editing > 0;
  }
}

function rememberedMaker(id) {
  try { return JSON.parse(localStorage.getItem(`maker:${id}`)) || {}; } catch { return {}; }
}

/** Catmull-Rom through radii spread evenly over the height (as the vase maker does). */
function profileAt(radii, t) {
  const r = radii, n = r.length;
  if (n < 2) return r[0] || 1;
  const s = Math.min(Math.max(t, 0), 1) * (n - 1);
  const i = Math.min(Math.floor(s), n - 2), f = s - i;
  const p = [2 * r[0] - r[1], ...r, 2 * r[n - 1] - r[n - 2]];
  const [p0, p1, p2, p3] = [p[i], p[i + 1], p[i + 2], p[i + 3]];
  return 0.5 * (2 * p1 + (-p0 + p2) * f + (2 * p0 - 5 * p1 + 4 * p2 - p3) * f * f + (-p0 + 3 * p1 - 3 * p2 + p3) * f * f * f);
}

/** A vase silhouette with its control points: drag a point sideways to change that radius. */
function profileEditor(initial, defaults, onChange) {
  const W = 240, H = 200, pad = 14;
  let radii = [...initial];
  const wrap = document.createElement('div');
  wrap.className = 'profile-editor';
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
  const outline = document.createElementNS(SVG_NS, 'path');
  outline.setAttribute('class', 'silhouette');
  const axis = document.createElementNS(SVG_NS, 'line');
  axis.setAttribute('class', 'axis');
  Object.entries({ x1: W / 2, x2: W / 2, y1: 4, y2: H - 4 }).forEach(([k, v]) => axis.setAttribute(k, v));
  svg.append(axis, outline);
  let scale = 1;
  const rescale = () => { scale = (W / 2 - pad) / Math.max(20, Math.max(...radii) * 1.25); };
  const yOf = (i) => H - pad - (i / (radii.length - 1)) * (H - 2 * pad);
  let dots = [];
  function draw() {
    const pts = [];
    for (let k = 0; k <= 60; k++) pts.push([profileAt(radii, k / 60), H - pad - (k / 60) * (H - 2 * pad)]);
    const right = pts.map(([r, y]) => `${W / 2 + r * scale},${y}`);
    const left = pts.reverse().map(([r, y]) => `${W / 2 - r * scale},${y}`);
    outline.setAttribute('d', `M${right.join('L')}L${left.join('L')}Z`);
    dots.forEach((d) => d.remove());
    dots = radii.map((r, i) => {
      const c = document.createElementNS(SVG_NS, 'circle');
      c.setAttribute('cx', W / 2 + r * scale);
      c.setAttribute('cy', yOf(i));
      c.setAttribute('r', 6);
      c.setAttribute('class', 'handle');
      c.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        c.setPointerCapture(e.pointerId);
        const move = (ev) => {
          const box = svg.getBoundingClientRect();
          const x = ((ev.clientX - box.left) / box.width) * W;
          radii[i] = Math.max(1, Math.round(Math.abs(x - W / 2) / scale * 2) / 2);
          draw();
        };
        const up = () => { c.removeEventListener('pointermove', move); c.removeEventListener('pointerup', up); rescale(); draw(); onChange?.(); };
        c.addEventListener('pointermove', move);
        c.addEventListener('pointerup', up);
      });
      const tip = document.createElementNS(SVG_NS, 'title');
      tip.textContent = `${fmt(r)} mm`;
      c.append(tip);
      svg.append(c);
      return c;
    });
  }
  const bar = document.createElement('div');
  bar.className = 'row';
  const btn = (label, title, fn) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = label;
    b.title = title;
    b.addEventListener('click', (e) => { e.stopPropagation(); fn(); rescale(); draw(); onChange?.(); });
    bar.append(b);
  };
  btn('+ Point', 'One more control point (the curve keeps its shape)', () => {
    const n = radii.length + 1;
    radii = Array.from({ length: n }, (_, i) => Math.round(profileAt(radii, i / (n - 1)) * 2) / 2);
  });
  btn('− Point', 'One control point fewer', () => {
    if (radii.length <= 2) return;
    const n = radii.length - 1;
    radii = Array.from({ length: n }, (_, i) => Math.round(profileAt(radii, i / (n - 1)) * 2) / 2);
  });
  btn('Reset', 'Back to the default shape', () => { radii = [...defaults]; });
  wrap.append(svg, bar);
  rescale();
  draw();
  return { el: wrap, get: () => [...radii], set: (v) => { radii = [...v]; rescale(); draw(); } };
}

function makerField(p, value) {
  const label = (text) => {
    const l = document.createElement('label');
    l.className = 'field';
    l.title = p.help || '';
    l.append(document.createTextNode(text));
    return l;
  };
  const title = p.label + (p.unit && p.unit !== 'M' ? ` (${p.unit})` : '');
  if ((p.kind === 'number' || p.kind === 'int') && p.widget === 'slider') {
    // a slider with its number beside it, the two kept together
    const row = label(title);
    row.classList.add('slider');
    const range = document.createElement('input');
    range.type = 'range';
    const input = document.createElement('input');
    input.type = 'number';
    for (const el of [range, input]) {
      if (p.min != null) el.min = p.min;
      if (p.max != null) el.max = p.max;
      el.step = p.step ?? (p.kind === 'int' ? 1 : 'any');
      el.value = value;
    }
    range.addEventListener('input', () => { input.value = range.value; });
    range.addEventListener('change', () => input.dispatchEvent(new Event('change')));
    input.addEventListener('input', () => { range.value = input.value; });
    row.append(range, input);
    const get = () => (p.kind === 'int' ? parseInt(input.value, 10) : parseFloat(input.value));
    return { row, get, set: (v) => { input.value = v; range.value = v; }, input };
  }
  if (p.kind === 'number' || p.kind === 'int') {
    const row = label(p.unit === 'M' ? `${p.label} (M)` : title);
    const input = document.createElement('input');
    input.type = 'number';
    if (p.min != null) input.min = p.min;
    if (p.max != null) input.max = p.max;
    input.step = p.step ?? (p.kind === 'int' ? 1 : 'any');
    input.value = value;
    row.append(input);
    return { row, get: () => (p.kind === 'int' ? parseInt(input.value, 10) : parseFloat(input.value)), set: (v) => { input.value = v; }, input };
  }
  if (p.kind === 'bool') {
    const row = document.createElement('label');
    row.className = 'check';
    row.title = p.help || '';
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.checked = !!value;
    row.append(input, document.createTextNode(` ${p.label}`));
    return { row, get: () => input.checked, set: (v) => { input.checked = !!v; }, input };
  }
  if (p.kind === 'choice' && p.choices.length <= 4 && p.widget !== 'dropdown') {
    const row = document.createElement('div');
    const head = document.createElement('div');
    head.className = 'muted small';
    head.textContent = p.label;
    const seg = document.createElement('div');
    seg.className = 'segmented row';
    let current = value;
    const buttons = p.choices.map(([v, text]) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = text;
      b.dataset.choice = v;
      b.addEventListener('click', (e) => { e.stopPropagation(); set(v); refreshMakerVisibility(); makerChanged(); });
      return b;
    });
    const set = (v) => { current = v; buttons.forEach((b) => b.classList.toggle('on', b.dataset.choice === String(v))); };
    seg.append(...buttons);
    row.append(head, seg);
    set(value);
    return { row, get: () => current, set };
  }
  if (p.kind === 'choice' || p.kind === 'font' || p.kind === 'style') {
    const row = label(title);
    const sel = document.createElement('select');
    if (p.kind === 'choice') sel.replaceChildren(...p.choices.map(([v, text]) => new Option(text, v)));
    else sel.replaceChildren(new Option(value, value));
    sel.value = value;
    row.append(sel);
    return { row, get: () => sel.value, set: (v) => { sel.value = v; }, input: sel, select: sel };
  }
  if (p.kind === 'text') {
    const row = label(title);
    const input = document.createElement(p.key === 'text' ? 'textarea' : 'input');
    if (p.key === 'text') input.rows = 2;
    input.spellcheck = false;
    input.value = value ?? '';
    row.append(input);
    return { row, get: () => input.value, set: (v) => { input.value = v; }, input };
  }
  if (p.kind === 'image' || p.kind === 'file') {
    const row = document.createElement('div');
    row.className = 'row';
    row.title = p.help || '';
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = `${p.label}…`;
    const name = document.createElement('span');
    name.className = 'muted small file';
    let path = value || null;
    const show = () => { name.textContent = path ? path.split(/[\\/]/).pop() : 'none chosen'; };
    b.addEventListener('click', async (e) => {
      e.stopPropagation();
      const chosen = p.kind === 'file' ? await host.openFileDialog(p.label, p.label, p.extensions || []) : await host.openImageDialog();
      if (!chosen) return;
      if (p.kind === 'image' && /\.svg$/i.test(chosen)) { fail(new Error('Pick a picture (PNG, JPG…); for an SVG, bring it in as a 2D shape and select it')); return; }
      path = chosen;
      show();
      makerChanged();
    });
    row.append(b, name);
    show();
    return { row, get: () => path, set: (v) => { path = v; show(); } };
  }
  if (p.kind === 'profile') {
    const ed = profileEditor(value, p.default);
    const row = document.createElement('div');
    row.title = p.help || '';
    row.append(ed.el);
    return { row, get: ed.get, set: ed.set };
  }
  const row = label(title);
  return { row, get: () => value, set: () => {} };
}

function buildMakerForm(m, values) {
  makers.controls = new Map();
  const box = $('#mk-fields');
  box.replaceChildren();
  // Auto-update: every change remakes the part at once (or adds it, the first time).
  const auto = document.createElement('label');
  auto.className = 'check mk-auto';
  auto.title = 'Remake it as soon as any setting changes';
  const autoBox = document.createElement('input');
  autoBox.type = 'checkbox';
  try { autoBox.checked = localStorage.getItem(`maker-auto:${m.id}`) === '1'; } catch { /* not remembered */ }
  autoBox.addEventListener('change', () => {
    try { localStorage.setItem(`maker-auto:${m.id}`, autoBox.checked ? '1' : '0'); } catch { /* not remembered */ }
    if (autoBox.checked) makerChanged();
  });
  auto.append(autoBox, document.createTextNode(' Auto-update'));
  // Reset: every setting back to its default (a figure: the plain body, standing, nothing worn)
  const reset = document.createElement('button');
  reset.type = 'button';
  reset.className = 'mk-reset';
  reset.textContent = 'Reset';
  reset.title = 'Put every setting back to its default';
  reset.addEventListener('click', () => {
    for (const c of makers.controls.values()) c.set(c.param.default ?? (c.param.kind === 'text' ? '' : undefined));
    refreshMakerVisibility();
    makerChanged();
  });
  const top = document.createElement('div');
  top.className = 'mk-top';
  top.append(auto, reset);
  box.append(top);
  makers.auto = autoBox;
  // Settings in a section go in a collapsible block, closed to start with.
  const sections = new Map();
  for (const p of m.params) {
    const c = makerField(p, values[p.key] ?? p.default ?? (p.kind === 'text' ? '' : undefined));   // (an empty text default is left out of the list)
    makers.controls.set(p.key, { ...c, param: p });
    if (p.section) {
      if (!sections.has(p.section)) {
        const d = document.createElement('details');
        d.className = 'mk-section';
        const sum = document.createElement('summary');
        sum.textContent = p.section;
        d.append(sum);
        sections.set(p.section, d);
        box.append(d);
      }
      sections.get(p.section).append(c.row);
    } else {
      box.append(c.row);
    }
    if (m.id === 'figure' && p.key === 'pose') c.row.after(poseButton(m));
    if (p.widget === 'hidden') c.row.hidden = true;   // set by another tool (the dome's chosen faces)
    c.input?.addEventListener('change', () => { refreshMakerVisibility(); makerChanged(); });
    c.input?.addEventListener('input', refreshMakerVisibility);
    c.input?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && (e.ctrlKey || c.input.tagName !== 'TEXTAREA')) { e.preventDefault(); applyGenerator(); }
      if (e.key === 'Escape') hideGenerator();
      e.stopPropagation();
    });
  }
  if (m.id === 'geodesic_dome') box.append(domeSection());
  // Fonts: the families the system has, and each one's styles.
  const fam = [...makers.controls.values()].find((c) => c.param.kind === 'font');
  const sty = [...makers.controls.values()].find((c) => c.param.kind === 'style');
  if (fam) {
    loadFonts().then(() => {
      const all = $('#t-family');
      const want = fam.get(), wantStyle = sty?.get();
      fam.select.replaceChildren(...[...all.options].map((o) => new Option(o.text, o.value)));
      fam.select.value = all.fonts?.has(want) ? want : 'Arial';
      const fillStyles = (keep) => {
        if (!sty) return;
        const styles = all.fonts?.get(fam.select.value) || [keep];
        sty.select.replaceChildren(...styles.map((s) => new Option(s, s)));
        sty.select.value = styles.includes(keep) ? keep : styles.includes('Bold') ? 'Bold' : styles[0];
      };
      fillStyles(wantStyle);
      fam.select.addEventListener('change', () => fillStyles(sty?.get()));
    });
  }
  refreshMakerVisibility();
}

/** The figure maker's "Edit pose…": the pose editor on the figure as the settings describe it;
 * each pose made there becomes the Custom pose and remakes the figure (Auto-update or not). */
function poseButton(m) {
  const row = document.createElement('div');
  row.className = 'row mk-pose';
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = 'Edit pose…';
  b.title = 'Pose the figure by hand: drag its hands, feet, head and hips (Custom pose)';
  b.addEventListener('click', () => openPoseEditor({
    values: () => makerValues(m),
    rig: (values) => engine.run('Loading the body to pose', 'figure_rig', { params: values }),
    setPose: (text) => {
      makers.controls.get('pose')?.set('custom');
      makers.controls.get('pose_data')?.set(text);
      refreshMakerVisibility();
      makerChanged(true);
    },
  }));
  row.append(b);
  return row;
}

/** A maker setting changed: with Auto-update on, remake it soon (once the changes stop for a
 * moment; one more time after a remake already under way). */
function makerChanged(force = false) {
  if (!(force || makers.auto?.checked) || gen.kind !== 'maker') return;
  clearTimeout(makers.autoTimer);
  makers.autoTimer = setTimeout(async () => {
    if (makers.autoBusy) { makers.autoAgain = true; return; }
    makers.autoBusy = true;
    try {
      do {
        makers.autoAgain = false;
        await applyMaker();
      } while (makers.autoAgain);
    } finally {
      makers.autoBusy = false;
    }
  }, 350);
}

function refreshMakerVisibility() {
  for (const { row, param } of makers.controls.values()) {
    if (!param.show) continue;
    row.hidden = !Object.entries(param.show).every(([key, want]) => {
      const v = makers.controls.get(key)?.get();
      if (want === 'nonzero') return Number(v) !== 0;
      return want.some((w) => w === v || String(w) === String(v));
    });
  }
  domeFormChanged();
}

function makerValues(m) {
  const out = {};
  for (const p of m.params) {
    const v = makers.controls.get(p.key).get();
    if ((p.kind === 'number' || p.kind === 'int') && !Number.isFinite(v)) throw new Error(`${p.label}: enter a number`);
    out[p.key] = v;
  }
  return out;
}

/** Make the parts, or remake the set the edited part belongs to (each keeps its own place). */
async function applyMaker() {
  const m = makers.byId.get(gen.makerId);
  if (!m) return;
  let params;
  try { params = makerValues(m); } catch (err) { fail(err); return; }
  try {
    const { image, ...keep } = params;
    for (const p of m.params) if (p.widget === 'hidden') delete keep[p.key];   // belongs to this object only
    localStorage.setItem(`maker:${m.id}`, JSON.stringify(keep));
  } catch { /* not remembered */ }
  const old = gen.editing && sceneParts.includes(gen.editing) ? gen.editing : null;
  const made = await runMaker(m, params, old, makers.shapes);
  if (!made) return;
  if (!old) $('#gen-apply').textContent = 'Update';
  gen.editing = made[Math.min(old?.recipe.part ?? 0, made.length - 1)];
  domeFormChanged();
  if (m.id === 'geodesic_dome') domeMade(made, vp.plateSize);
}

/** Make maker `m`'s parts with `params` (onto the plate), or with `old` (a part it made) remake
 * that part's set, each new part where its predecessor was. The parts made; none on failure. */
async function runMaker(m, params, old = null, newShapes = null) {
  const batch = old ? sceneParts.filter((p) => p.recipe?.batch && p.recipe.batch === old.recipe.batch) : [];
  const shapes = old?.recipe?.shapes || newShapes || null;
  return editOp(async () => {
    const res = await engine.run(old ? `Updating ${old.name}` : `Making ${m.name.toLowerCase()}`, 'make', { maker: m.id, params, shapes });
    const id = old?.recipe.batch || `b${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    const byIndex = new Map(batch.map((p) => [p.recipe.part, p]));
    // each new part's predecessor: the old part made as the same thing (by what the maker called
    // it), else the one at its place in the set, if that one was not made as something else
    // (a label made twice, a sword in the hand and one at the hip, counted: the first to the first)
    const keyed = (list, label) => {
      const seen = new Map();
      return list.map((x) => { const l = label(x); if (!l) return null; const n = (seen.get(l) || 0) + 1; seen.set(l, n); return `${l}#${n}`; });
    };
    const oldSet = [...batch].sort((a, b) => a.recipe.part - b.recipe.part);
    const byLabel = new Map(keyed(oldSet, (p) => p.recipe.label).map((k, j) => [k, oldSet[j]]).filter(([k]) => k));
    const newKeys = keyed(res, (r) => r.recipe?.label);
    const labels = new Set(res.map((r) => r.recipe?.label).filter(Boolean));
    const before = (i) => {
      if (newKeys[i] && byLabel.has(newKeys[i])) return byLabel.get(newKeys[i]);
      const p = byIndex.get(i);
      return p && !(p.recipe.label && labels.has(p.recipe.label)) ? p : null;
    };
    const made = res.map((r, i) => {
      // a maker may colour its parts (a figure and each thing it wears); otherwise each keeps the colour it had
      const part = Part.fromEngine(r, { matrix: translation(...r.center), color: r.color ?? before(i)?.color });
      part.recipe = { ...r.recipe, batch: id };
      return part;
    });
    if (old) {
      // Each new part goes where its predecessor was; extra ones follow the first one's frame.
      const anchor = byIndex.get(0) || old;
      const onPlate = keepOnPlate && Math.abs(anchor.worldBox().min.z) < 1e-3;
      for (const [i, part] of made.entries()) {
        const prev = before(i) || anchor;
        const [x0, y0, z0] = prev.genCenter;
        part.setMatrix(prev.mesh.matrix.clone().multiply(translation(-x0, -y0, -z0)).multiply(translation(...res[i].center)));
      }
      if (onPlate) {
        const dz = -Math.min(...made.map((p) => p.worldBox().min.z));
        for (const p of made) p.setMatrix(translation(0, 0, dz).multiply(p.mesh.matrix.clone()));
      }
      doCmd(replaceCmd(`Edit ${m.name}`, batch.length ? batch : [old], made));
      if (made.length === 1) {   // the title names what is being edited: keep it current
        const title = $('#gen-title').textContent.split(':')[0];
        $('#gen-title').textContent = made[0].name !== title ? `${title}: ${made[0].name}` : title;
      }
    } else {
      placeOnPlate(made);
      doCmd(replaceCmd(`Add ${m.name}`, [], made));
    }
    checkHealth(made);
    const tris = made.reduce((n, p) => n + p.triangles, 0);
    toast(`${m.name}: ${made.length > 1 ? `${made.length} parts, ` : ''}${tris.toLocaleString()} triangles`);
    return made;
  });
}

function showMaker(id, editing = null) {
  closePoseEditor();
  const m = makers.byId.get(id);
  if (!m) { toast('The makers are still loading; try again in a moment', { error: true }); return; }
  gen.makerId = id;
  const flat = selection.filter((p) => p.sketch);
  makers.shapes = !editing && m.outline && flat.length ? flat.flatMap((p) => p.plateShapes()) : null;
  const values = editing?.recipe?.params || { ...rememberedMaker(id) };
  buildMakerForm(m, values);
  const outlineNote = makers.shapes || editing?.recipe?.shapes ? ' Outline: the selected 2D shape (the picture is not used).' : '';
  $('#mk-help').textContent = m.help + outlineNote;
}

// --- placing an object on another one's surface ----------------------------------------

let placeMode = 'emboss';

/** Stand `part` on the surface point `p` ({point, normal, mode}), extrusion axis along the normal.
 * Raised: from just under the surface (so it bonds) to its depth above it. Cut in: from its depth
 * below the surface to just above it (so the cut is clean on curved surfaces). */
function placeOn(part, p) {
  const n = new THREE.Vector3(...p.normal);
  const Z = new THREE.Vector3(0, 0, 1);
  const up = Math.abs(n.dot(Z)) < 0.9 ? Z : new THREE.Vector3().setFromMatrixColumn(vp.camera.matrixWorld, 1);
  const y = up.clone().addScaledVector(n, -up.dot(n)).normalize();   // text reads upright / from this view
  const x = new THREE.Vector3().crossVectors(y, n).normalize();
  const m = part.mesh.matrix;
  const s = [0, 1, 2].map((i) => new THREE.Vector3().setFromMatrixColumn(m, i).length());
  s[2] /= part.placement?.zFactor ?? p.zFactor ?? 1;   // the overlap stretch of an earlier placement
  const g = part.geometry.boundingBox;
  const depth = (g.max.z - g.min.z) * s[2];
  const overlap = Math.min(0.3, depth * 0.25);
  const along = p.mode === 'engrave' ? (overlap - depth) / 2 : (depth - overlap) / 2;
  const centre = new THREE.Vector3(...p.point).addScaledVector(n, along);
  const local = new THREE.Vector3((g.min.x + g.max.x) / 2 * s[0], (g.min.y + g.max.y) / 2 * s[1], 0);
  const M = new THREE.Matrix4().makeBasis(x, y, n);
  centre.sub(local.applyMatrix4(M));
  const zFactor = (depth + overlap) / depth;
  M.setPosition(centre).multiply(new THREE.Matrix4().makeScale(s[0], s[1], s[2] * zFactor));
  part.setMatrix(M);
  part.placement = { ...p, zFactor };
}

function showPickHint(text) {
  $('#pick-hint').textContent = text;
  $('#pick-hint').hidden = false;
}

function startPlace() {
  if (selection.length !== 1 || editing) return;
  const part = selection[0];
  endCut();
  showPickHint('Click the spot on an object where it should go. Esc cancels.');
  vp.pickSurface([part], (hit) => {
    $('#pick-hint').hidden = true;
    const before = part.mesh.matrix.clone();
    const oldPlacement = part.placement;
    placeOn(part, { target: hit.part, mode: placeMode, point: hit.point.toArray(), normal: hit.normal.toArray() });
    const after = part.mesh.matrix.clone();
    const placement = part.placement;
    const cmd = transformCmd(`Place on ${hit.part.name}`, [part], [before], [after]);
    history.push({
      label: cmd.label,
      redo() { part.placement = placement; cmd.redo(); },
      undo() { part.placement = oldPlacement; cmd.undo(); },
    });
    setSelection([part]);
  });
}

function cancelPlace() {
  if (measure.on) { stopMeasure(); return; }
  if (drawing.on) { stopDrawing(); return; }
  $('#pick-hint').hidden = true;
  vp.cancelPickSurface();
}

function applyPlacement() {
  const part = selection[0];
  const p = part?.placement;
  if (!p || !sceneParts.includes(p.target)) return;
  if (p.mode === 'engrave') combine('subtract', [p.target, part], false);
  else combine('union', [p.target, part]);
}

// --- surface textures ----------------------------------------------------------------

const tex = { pattern: 'knurl', mapping: 'box', image: null, part: null, faces: [], overlay: null };

function setTexturePattern(name) {
  tex.pattern = name;
  for (const b of $$('#tx-pattern button')) b.classList.toggle('on', b.dataset.tx === name);
  $('#tx-image-name').hidden = name !== 'image' || !tex.image;
  $('#tx-invert-row').hidden = name !== 'image';
}

async function pickTextureImage() {
  const path = await host.openImageDialog();
  if (!path) return;
  if (/\.svg$/i.test(path)) { fail(new Error('Textures take a picture (PNG, JPG…), not an SVG')); return; }
  tex.image = path;
  $('#tx-image-name').textContent = path.split(/[\\/]/).pop();
  setTexturePattern('image');
}

/** Show the areas the texture will be limited to, as an orange skin over the part. */
function showTextureOverlay(part, faces) {
  clearTextureOverlay();
  if (!faces?.length) return;
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', part.geometry.attributes.position);
  const src = part.geometry.index.array, idx = new Uint32Array(faces.length * 3);
  for (let i = 0; i < faces.length; i++) idx.set(src.subarray(faces[i] * 3, faces[i] * 3 + 3), i * 3);
  g.setIndex(new THREE.BufferAttribute(idx, 1));
  tex.overlay = new THREE.Mesh(g, new THREE.MeshBasicMaterial({
    color: 0xff9a3c, transparent: true, opacity: 0.45, side: THREE.DoubleSide, depthWrite: false,
    polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -4,
  }));
  tex.overlay.raycast = () => {};   // clicks go through to the part
  tex.overlay.userData.overlayOf = part;
  part.mesh.add(tex.overlay);
  vp.dirty = true;
}

function clearTextureOverlay() {
  if (!tex.overlay) return;
  tex.overlay.userData.overlayOf.mesh.remove(tex.overlay);
  tex.overlay.geometry.dispose();
  tex.overlay = null;
  vp.dirty = true;
}

function clearTextureAreas() {
  tex.part = null;
  tex.faces = [];
  clearTextureOverlay();
  refresh();
}

/** Click areas of the selected object, one after another, until Esc. */
function startTexturePick() {
  if (selection.length !== 1 || selection[0].sketch || editing) { toast('Select one solid object to pick areas on', { error: true }); return; }
  const part = selection[0];
  if (tex.part !== part) { tex.part = part; tex.faces = []; clearTextureOverlay(); }
  endCut();
  const next = () => {
    showPickHint(`Click the areas to texture (${tex.faces.length} picked so far). Esc when done.`);
    vp.pickSurface(sceneParts.filter((p) => p !== part), async (hit) => {
      if (hit.part !== part || hit.hit.faceIndex == null) { next(); return; }
      tex.faces.push(hit.hit.faceIndex);
      try {
        const r = await engine.run('Finding the area', 'texture_region', { id: part.pyId, faces: tex.faces });
        showTextureOverlay(part, r.faces);
      } catch (err) { fail(err); }
      refresh();
      if (tex.part === part) next();
    });
  };
  next();
}

async function applyTexture(parts = selection.filter((p) => !p.sketch)) {
  if (!parts.length || editing) return;
  if (tex.pattern === 'image' && !tex.image) { await pickTextureImage(); if (!tex.image) return; }
  const size = num('#tx-size'), depth = num('#tx-depth');
  if (!(size > 0) || !(depth > 0)) { fail(new Error('Size and depth must be more than 0')); return; }
  const args = {
    pattern: tex.pattern === 'image' ? 'knurl' : tex.pattern, image: tex.pattern === 'image' ? tex.image : null,
    invert: tex.pattern === 'image' && $('#tx-invert').checked,
    size, depth, rotate: num('#tx-rotate') || 0, detail: num('#tx-detail') || null, mapping: tex.mapping,
    smooth_bottom: $('#tx-bottom').checked, smooth_top: $('#tx-top').checked,
  };
  const name = tex.pattern === 'image' ? 'picture' : tex.pattern;
  cancelPlace();
  await editOp(async () => {
    const removed = [], added = [], notes = [];
    for (const p of parts) {
      const faces = tex.part === p && tex.faces.length ? tex.faces : null;
      const r = await engine.run(`Texturing ${p.name}`, 'texture', { item: p.item(), ...args, faces });
      removed.push(p);
      added.push(Part.fromEngine(r, { matrix: translation(...r.center), name: p.name, color: p.color }));
      notes.push(...r.notes);
    }
    tex.part = null;
    tex.faces = [];
    clearTextureOverlay();
    doCmd(replaceCmd(`Texture: ${name}`, removed, added));
    checkHealth(added);
    const tris = added.reduce((n, p) => n + p.triangles, 0);
    toast([`Textured (${name}): ${tris.toLocaleString()} triangles`, ...notes].join(' · '), { ms: 9000 });
  });
}

// --- head scans: rebuild closed, mirror one side, front and side profiles -------------

const head = { mirroring: false, profiling: false, keep: 1, part: null, m: null, width: null, depth: null, front: null, side: null };
const HEAD_TOP = 0.9;   // the top control height, as in meshreshape (the crown follows it)
const headSpline = (vals, t) => profileAt(vals, Math.min(Math.max(t / HEAD_TOP, 0), 1));

function oneSolid() {
  if (selection.length !== 1 || selection[0].sketch || editing) { toast('Select one solid object', { error: true }); return null; }
  return selection[0];
}

/** Run a head command on `part` (in the world) and put the result in its place. */
async function replaceHead(label, part, cmd, args, busy) {
  cancelPlace();
  await editOp(async () => {
    const r = await engine.run(busy, cmd, { item: part.item(), ...args });
    const added = Part.fromEngine(r, { matrix: translation(...r.center), name: part.name, color: part.color });
    doCmd(replaceCmd(label, [part], [added]));
    const h = r.health;
    const state = h ? (h.valid ? 'closed and valid' : h.summary) : '';
    toast([`${label}: ${added.triangles.toLocaleString()} triangles${state ? `, ${state}` : ''}`, ...(r.notes || [])].join(' · '), { ms: 10000, error: h && !h.valid });
  });
}

function headRebuild() {
  const p = oneSolid();
  if (!p) return;
  endHeadMirror();
  endHeadProfiles();
  return replaceHead('Rebuild closed', p, 'head_rebuild', {
    resolution: num('#hd-res') || 2, smooth: Math.max(0, Math.round(num('#hd-smooth') || 0)), flat_bottom: $('#hd-flat').checked,
  }, `Rebuilding ${p.name}`);
}

async function headMiddle() {
  const p = oneSolid();
  if (!p) return;
  endCut();
  endHeadProfiles();
  try {
    const r = await engine.run('Finding the middle', 'head_middle', { item: p.item() });
    const n = new THREE.Vector3(...r.normal);
    if (Math.sign(n.x || 1) !== head.keep) n.negate();
    head.mirroring = true;
    head.part = p;
    vp.showCutPlane(new THREE.Vector3(...r.point), n, selectionBox([p]));
    $('#hd-mid-info').textContent = `Found ${fmt(Math.abs(r.angle))}° off square${r.refined ? `, tilted ${fmt(r.tilt)}°` : ''}; the sides differ by ${fmt(r.mismatch)} mm on average. `
      + 'Drag or tilt the plane to adjust it. The arrow points at the side that is kept.';
  } catch (err) { fail(err); }
  refresh();
}

function setHeadKeep(k) {
  head.keep = k;
  if (head.mirroring && vp.cutPlane) {
    const { point, normal } = vp.getCutPlane();
    if ((Math.sign(normal.x) || 1) !== k) vp.showCutPlane(point, normal.negate(), selectionBox([head.part]));
  }
  refresh();
}

async function headMirror() {
  if (!head.mirroring || !vp.cutPlane) return;
  const { point, normal } = vp.getCutPlane();
  const p = head.part;
  endHeadMirror();
  await replaceHead('Mirror', p, 'head_mirror', { point: point.toArray(), normal: normal.toArray() }, `Mirroring ${p.name}`);
}

function endHeadMirror() {
  if (!head.mirroring) return;
  head.mirroring = false;
  vp.hideCutPlane();
  refresh();
}

async function headProfiles() {
  const p = oneSolid();
  if (!p) return;
  endHeadMirror();
  endCut();
  try {
    const m = await engine.run('Measuring', 'head_measure', { item: p.item(), controls: 7 });
    Object.assign(head, { part: p, m, width: [...m.width], depth: [...m.depth], profiling: true });
    head.front = headProfileEditor('x');
    head.side = headProfileEditor('y');
    $('#hd-front').replaceChildren(head.front.el);
    $('#hd-side').replaceChildren(head.side.el);
    $('#hd-height').value = 100;
    updateHeadNumbers();
  } catch (err) { fail(err); }
  refresh();
}

function endHeadProfiles() {
  if (!head.profiling) return;
  head.profiling = false;
  $('#hd-front').replaceChildren();
  $('#hd-side').replaceChildren();
  refresh();
}

function resetHeadProfiles() {
  if (!head.profiling) return;
  head.width = [...head.m.width];
  head.depth = [...head.m.depth];
  $('#hd-height').value = 100;
  head.front.draw();
  head.side.draw();
  updateHeadNumbers();
}

/** The new outline at every measured height, as [min, max] along `axis`, for the current targets. */
function headTarget(axis) {
  const m = head.m;
  const lo = axis === 'x' ? m.xmin : m.ymin, hi = axis === 'x' ? m.xmax : m.ymax;
  const cs = axis === 'x' ? m.cx : m.cy, base = axis === 'x' ? m.width : m.depth;
  const ratios = (axis === 'x' ? head.width : head.depth).map((v, i) => v / Math.max(base[i], 1e-6));
  return m.t.map((t, i) => {
    const c = headSpline(cs, t), k = Math.max(headSpline(ratios, t), 0.05);
    return [c + (lo[i] - c) * k, c + (hi[i] - c) * k];
  });
}

const mmText = (v) => Math.round(v).toString();

function updateHeadNumbers() {
  const m = head.m;
  const extent = (axis) => Math.max(...headTarget(axis).map(([a, b]) => b - a));
  const breadth = extent('x'), length = extent('y');
  if (document.activeElement !== $('#hd-breadth')) $('#hd-breadth').value = breadth.toFixed(0);
  if (document.activeElement !== $('#hd-length')) $('#hd-length').value = length.toFixed(0);
  // circumference: the measured one, scaled by how much the band it was measured in grows
  const h = m.height;
  const [b0, b1] = h > 140 ? [(h - 130) / h, (h - 60) / h] : [0.35, 0.75];
  const rx = head.width.map((v, i) => v / m.width[i]), ry = head.depth.map((v, i) => v / m.depth[i]);
  const band = m.t.filter((t) => t >= b0 && t <= b1);
  const grow = band.length ? band.reduce((s, t) => s + (headSpline(rx, t) + headSpline(ry, t)) / 2, 0) / band.length : 1;
  const hs = (num('#hd-height') || 100) / 100;
  $('#hd-measure').textContent = `Now: breadth ${mmText(m.breadth)}, length ${mmText(m.length)}, height ${mmText(h)}, circumference ${mmText(m.circumference)} mm. `
    + `After: circumference ≈ ${mmText(m.circumference * grow)} mm, height ${mmText(h * hs)} mm.`;
}

/** Fit the breadth (x) or length (y) by scaling that profile evenly. */
function fitHead(axis, value) {
  if (!head.profiling || !(value > 0)) return updateHeadNumbers();
  const now = Math.max(...headTarget(axis).map(([a, b]) => b - a));
  const key = axis === 'x' ? 'width' : 'depth';
  head[key] = head[key].map((v) => v * value / now);
  (axis === 'x' ? head.front : head.side).draw();
  updateHeadNumbers();
}

/** The head seen from the front (x) or the side (y): the measured outline faint, the new one
 *  filled, with a handle at each control height to drag in or out. */
function headProfileEditor(axis) {
  const m = head.m, W = 240, H = 240, pad = 12;
  const lo = axis === 'x' ? m.xmin : m.ymin, hi = axis === 'x' ? m.xmax : m.ymax;
  const cs = axis === 'x' ? m.cx : m.cy;
  const key = axis === 'x' ? 'width' : 'depth';
  const mid = (Math.min(...lo) + Math.max(...hi)) / 2;
  const span = Math.max(...hi) - Math.min(...lo);
  const scale = Math.min((W - 2 * pad) / (span * 1.35), (H - 2 * pad) / (m.height * 1.05));
  const X = (v) => W / 2 + (v - mid) * scale;
  const Y = (t) => H - pad - t * m.height * scale;
  const wrap = document.createElement('div');
  wrap.className = 'profile-editor';
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
  const path = (cls) => { const p = document.createElementNS(SVG_NS, 'path'); p.setAttribute('class', cls); svg.append(p); return p; };
  const before = path('measured'), after = path('silhouette');
  const outline = (pairs) => {
    const right = pairs.map(([, b], i) => `${X(b)},${Y(m.t[i])}`);
    const left = pairs.map(([a], i) => `${X(a)},${Y(m.t[i])}`).reverse();
    return `M${right.join('L')}L${left.join('L')}Z`;
  };
  before.setAttribute('d', outline(lo.map((a, i) => [a, hi[i]])));
  let dots = [];
  function draw() {
    after.setAttribute('d', outline(headTarget(axis)));
    dots.forEach((d) => d.remove());
    dots = head[key].map((v, i) => {
      const c = document.createElementNS(SVG_NS, 'circle');
      c.setAttribute('cx', X(cs[i] + v));
      c.setAttribute('cy', Y(m.controls[i]));
      c.setAttribute('r', 6);
      c.setAttribute('class', 'handle');
      const tip = document.createElementNS(SVG_NS, 'title');
      tip.textContent = `${fmt(2 * v)} mm across here (was ${fmt(2 * m[key][i])})`;
      c.append(tip);
      c.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        c.setPointerCapture(e.pointerId);
        const move = (ev) => {
          const box = svg.getBoundingClientRect();
          const mm = (((ev.clientX - box.left) / box.width) * W - W / 2) / scale + mid;
          head[key][i] = Math.max(1, Math.round(Math.abs(mm - cs[i]) * 2) / 2);
          draw();
        };
        const up = () => { c.removeEventListener('pointermove', move); c.removeEventListener('pointerup', up); updateHeadNumbers(); };
        c.addEventListener('pointermove', move);
        c.addEventListener('pointerup', up);
      });
      svg.append(c);
      return c;
    });
  }
  wrap.append(svg);
  draw();
  return { el: wrap, draw };
}

async function headReshape() {
  if (!head.profiling) return;
  const p = head.part;
  const args = { width: [...head.width], depth: [...head.depth], height_scale: (num('#hd-height') || 100) / 100 };
  endHeadProfiles();
  await replaceHead('Reshape', p, 'head_reshape', args, `Reshaping ${p.name}`);
}

$('#hd-breadth').addEventListener('change', () => fitHead('x', num('#hd-breadth')));
$('#hd-length').addEventListener('change', () => fitHead('y', num('#hd-length')));
$('#hd-height').addEventListener('input', () => { if (head.profiling) updateHeadNumbers(); });

// --- cutting with a plane -------------------------------------------------------------

// The plane faces `base` (an axis, flipped or not) turned by `tilt`: degrees about the world X,
// then Y, then Z (so Z swings a tilted plane round the vertical).
const cut = { active: false, keep: 'both', base: new THREE.Vector3(0, 0, 1), tilt: [0, 0, 0] };
const AXES = { x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };
const UP = new THREE.Vector3(0, 0, 1);
const baseTurn = () => new THREE.Quaternion().setFromUnitVectors(UP, cut.base);
const tiltTurn = () => new THREE.Quaternion().setFromEuler(new THREE.Euler(...cut.tilt.map(THREE.MathUtils.degToRad), 'ZYX'));

/** Turn the plane to its base direction tilted by cut.tilt, keeping its place. */
function applyCutTilt() {
  vp.orientCutPlane(tiltTurn().multiply(baseTurn()));
  refreshCutFields();
}

/** The tilt that the plane's present turn amounts to (after the handles turned it). */
function readCutTilt() {
  const turn = vp.cutPlane.quaternion.clone().multiply(baseTurn().invert());
  const e = new THREE.Euler().setFromQuaternion(turn, 'ZYX');
  cut.tilt = [e.x, e.y, e.z].map((r) => Math.round(THREE.MathUtils.radToDeg(r) * 1000) / 1000);
}

/** Point the plane's arrow along `normal` by tilting it from its base direction. */
function setCutNormal(normal) {
  const turn = new THREE.Quaternion().setFromUnitVectors(cut.base, normal.clone().normalize());
  vp.orientCutPlane(turn.multiply(baseTurn()));
  readCutTilt();
  refreshCutFields();
}

function startCut() {
  if (!selection.length || editing) return;
  cancelPlace();
  endHeadMirror();
  cut.active = true;
  setMode('translate');
  setCutAxis('z');
  $('#cut-section').scrollIntoView({ block: 'nearest' });
}

/** A plane through the middle of the selection, across `axis`, untilted. */
function setCutAxis(axis) {
  const box = selectionBox(selection);
  cut.base = new THREE.Vector3(...AXES[axis]);
  cut.tilt = [0, 0, 0];
  vp.showCutPlane(box.getCenter(new THREE.Vector3()), cut.base.clone(), box);
  applyCutTilt();
  refresh();
}

function moveCutPlane(point) {
  vp.cutPlane.position.copy(point);
  vp.refreshSelection();
  refreshCutFields();
}

function cutOnFace() {
  showPickHint('Click a face: the cutting plane will lie on it. Esc cancels.');
  vp.pickSurface([], (hit) => {
    $('#pick-hint').hidden = true;
    moveCutPlane(hit.point);
    setCutNormal(hit.normal);
  });
}

/** Turn the plane round (swapping above and below); the tilt stays as it is. */
function flipCut() {
  cut.base.negate();
  applyCutTilt();
}

function setCutOffset(value) {
  if (!Number.isFinite(value)) return refreshCutFields();
  const { point, normal } = vp.getCutPlane();
  moveCutPlane(point.addScaledVector(normal, value - point.dot(normal)));
}

function setCutTilt(k, value) {
  if (!Number.isFinite(value)) return refreshCutFields();
  cut.tilt[k] = value;
  applyCutTilt();
}

function endCut() {
  if (!cut.active) return;
  cut.active = false;
  cancelPlace();
  vp.hideCutPlane();
  refresh();
}

function refreshCutFields() {
  if (!cut.active || !vp.cutPlane) return;
  const { point, normal } = vp.getCutPlane();
  const el = $('#cut-offset');
  if (document.activeElement !== el) el.value = fmt(point.dot(normal));
  ['x', 'y', 'z'].forEach((a, k) => {
    const t = $(`#cut-tilt-${a}`);
    if (document.activeElement !== t) t.value = fmt(cut.tilt[k]);
  });
  for (const b of $$('#cut-gizmo button')) b.classList.toggle('on', b.dataset.cutGizmo === vp.gizmo.mode);
}

async function applyCut() {
  if (!cut.active || !selection.length || editing) return;
  const { point, normal } = vp.getCutPlane();
  if (await cutParts([...selection], point, normal, cut.keep)) {
    cut.active = false;
    vp.hideCutPlane();
    refresh();
  }
}

/** Cut `parts` with the plane through `point` across `normal`, keeping 'both' sides, 'above' (the
 * side the normal points to) or 'below'. True once done. */
async function cutParts(parts, point, normal, keep) {
  return editOp(async () => {
    const res = await engine.run(`Cutting ${parts.length === 1 ? parts[0].name : `${parts.length} objects`}`, 'cut', {
      items: parts.map((p) => p.item()), point: point.toArray(), normal: normal.toArray(), keep, repair: repairSettings(),
    });
    const removed = [], added = [], notes = [];
    const taken = takenNames(parts.filter((p, i) => res[i]));
    res.forEach((r, i) => {
      const p = parts[i];
      if (!r) { notes.push(`${p.name}: the plane does not cross it`); return; }
      removed.push(p);
      const halves = [r.above, r.below].filter(Boolean);
      halves.forEach((d, k) => added.push(Part.fromEngine(d, {
        matrix: translation(...d.center), color: k ? nextColor() : p.color,
        name: halves.length > 1 ? freshName(stem(p), letters(), taken) : p.name, base: halves.length > 1 ? stem(p) : p.base,
      })));
      if (r.repaired) notes.push(`${p.name} was repaired before cutting`);
    });
    if (!removed.length) { toast(notes.join(' · '), { error: true }); return false; }
    doCmd(replaceCmd(keep === 'both' ? 'Cut' : `Cut, keep ${keep}`, removed, added));
    checkHealth(added);
    toast([`Cut into ${added.length} object${added.length > 1 ? 's' : ''}`, ...notes].join(' · '));
    return true;
  });
}

vp.addEventListener('cutplane', () => { if (cut.active) readCutTilt(); refreshCutFields(); if (head.mirroring) refresh(); });
['x', 'y', 'z'].forEach((a, k) => {
  const el = $(`#cut-tilt-${a}`);
  el.addEventListener('change', () => setCutTilt(k, parseFloat(el.value)));
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter') el.blur(); e.stopPropagation(); });
});
$('#cut-offset').addEventListener('change', () => setCutOffset(parseFloat($('#cut-offset').value)));
$('#cut-offset').addEventListener('keydown', (e) => { if (e.key === 'Enter') $('#cut-offset').blur(); e.stopPropagation(); });

// --- arranging ----------------------------------------------------------------------

// Automatic names grow from a stem, the name the user gave (or the file's), and never pile up:
// cutting "Mount" gives "Mount A" and "Mount B", cutting "Mount A" again gives "Mount A" and
// "Mount C", and copies are "Mount 2", "Mount 3"... Renaming an object makes its name the stem.

/** The name an object's automatic names grow from. */
const stem = (p) => p.base ?? p.name;

/** The names other objects already have, leaving out `going` (objects being replaced). */
const takenNames = (going = []) => new Set(sceneParts.filter((p) => !going.includes(p)).map((p) => p.name));

/** `${base} ${label}` for the first label not taken; the name is then taken. */
function freshName(base, labels, taken) {
  for (const l of labels) {
    const name = `${base} ${l}`;
    if (!taken.has(name)) { taken.add(name); return name; }
  }
}

function* letters() { for (let i = 0; ; i++) yield String.fromCharCode(65 + (i % 26)) + (i < 26 ? '' : Math.floor(i / 26) + 1); }
function* numbers(from = 2) { for (let n = from; ; n++) yield n; }

/** A copy of `p` at `matrix`, sharing its mesh, named after it ("Mount 2"). */
function copyPart(p, matrix, taken) {
  const name = freshName(stem(p), numbers(), taken);
  const c = p.sketch ? sketchPart(p.sketch, name, p.color, matrix) : new Part(p.pyId, p.geometry, name, p.color, matrix);
  c.base = stem(p);
  if (p.sketch) return c;
  c.recipe = p.recipe;
  c.genCenter = p.genCenter;
  if (p.picture) c.setPicture(p.picture);
  return c;
}

// The last duplicate: while its copies are still the selection, Ctrl+D again repeats the step
// from the originals to the copies (as they are now, so moving or turning the copy sets the step).
let lastDup = null;

function duplicate() {
  if (!selection.length) return;
  const sources = [...selection];
  let step;
  if (lastDup && lastDup.copies.length === sources.length && lastDup.copies.every((c, i) => c === sources[i])) {
    step = sources[0].mesh.matrix.clone().multiply(lastDup.from[0].clone().invert());
  } else {
    const box = selectionBox(sources);
    step = translation(box.max.x - box.min.x + 5, 0, 0);
  }
  const taken = takenNames();
  const copies = sources.map((p) => copyPart(p, step.clone().multiply(p.mesh.matrix), taken));
  regroup(sources, copies);
  doCmd(replaceCmd('Duplicate', [], copies));
  lastDup = { from: sources.map((p) => p.mesh.matrix.clone()), copies };
}

// Patterns: copies in a row (each a fixed step further) or around an upright axis.
const pattern = { kind: 'linear', key: null };

/** Fill in the pattern fields for a new selection: a row to the right, a circle centred in front. */
function resetPattern() {
  const box = selectionBox(selection);
  const size = box.getSize(new THREE.Vector3()), c = box.getCenter(new THREE.Vector3());
  $('#pat-dx').value = fmt(size.x + 5);
  $('#pat-dy').value = 0;
  $('#pat-dz').value = 0;
  $('#pat-cx').value = fmt(c.x);
  $('#pat-cy').value = fmt(c.y - Math.max(size.x, size.y) * 1.5 - 5);
}

function refreshPattern() {
  for (const b of $$('#pat-kind button')) b.classList.toggle('on', b.dataset.pat === pattern.kind);
  $('#pat-linear').hidden = pattern.kind !== 'linear';
  $('#pat-circular').hidden = $('#pat-angle-row').hidden = pattern.kind !== 'circular';
  $('#pat-dz').disabled = selection.some((p) => p.sketch);
  const key = selection.map((p) => p.uid).join();
  if (selection.length && pattern.key !== key) { pattern.key = key; resetPattern(); }
}

/** While the pointer is over the circle settings, an upright dashed line marks the circle's centre. */
function refreshPatternGuide() {
  if (!selection.length || pattern.kind !== 'circular' || !$('#pattern-section').matches(':hover, :focus-within')) return false;
  const x = num('#pat-cx'), y = num('#pat-cy');
  if (!Number.isFinite(x) || !Number.isFinite(y)) return false;
  const h = Math.max(10, selectionBox(selection).max.z) * 1.3;
  vp.showGuide(new THREE.Vector3(x, y, 0), new THREE.Vector3(x, y, h));
  return true;
}

function makePattern() {
  const parts = [...selection];
  const count = Math.round(num('#pat-count'));
  if (!parts.length || editing || !(count >= 2)) return;
  if (count > 500) { fail(new Error('At most 500 at once')); return; }
  const steps = [];
  if (pattern.kind === 'linear') {
    const d = [num('#pat-dx'), num('#pat-dy'), parts.some((p) => p.sketch) ? 0 : num('#pat-dz')].map((v) => v || 0);
    if (d.every((v) => !v)) { fail(new Error('Set a step: with no step the copies would all sit in the same place')); return; }
    for (let k = 1; k < count; k++) steps.push(translation(d[0] * k, d[1] * k, d[2] * k));
  } else {
    const angle = Math.min(360, num('#pat-angle') || 360);
    const each = angle >= 360 ? 360 / count : angle / (count - 1);
    const c = new THREE.Vector3(num('#pat-cx') || 0, num('#pat-cy') || 0, 0);
    for (let k = 1; k < count; k++) steps.push(about(c, new THREE.Matrix4().makeRotationZ(THREE.MathUtils.degToRad(each * k))));
  }
  const taken = takenNames();
  const copies = steps.flatMap((m) => regroup(parts, parts.map((p) => copyPart(p, m.clone().multiply(p.mesh.matrix), taken))));
  doCmd(replaceCmd(`${pattern.kind === 'linear' ? 'Row' : 'Circle'} of ${count}`, [], copies));
  setSelection([...parts, ...copies]);
  toast(`${copies.length} copies added`);
}

for (const id of ['#pat-count', '#pat-angle', '#pat-dx', '#pat-dy', '#pat-dz', '#pat-cx', '#pat-cy']) {
  $(id).addEventListener('keydown', (e) => { if (e.key === 'Enter') $(id).blur(); e.stopPropagation(); });
  $(id).addEventListener('input', () => refreshAxisGuide());
}
for (const ev of ['mouseenter', 'mouseleave', 'focusin', 'focusout']) $('#pattern-section').addEventListener(ev, () => setTimeout(refreshAxisGuide));

// --- drawing an outline ----------------------------------------------------------------------

const drawing = { on: false, pts: [] };
const CLOSE_PX = 10;   // a click this close to the first point closes the outline

function startDrawing() {
  if (editing) return;
  endCut();
  cancelPlace();
  setSelection([]);
  drawing.on = true;
  drawing.pts = [];
  showPickHint('Click points on the plate. Click the first point, double-click or press Enter to close. Backspace: undo a point · Shift: 15° steps · Esc: cancel');
  vp.pickSurface([], drawPoint, { plate: true, onMove: drawMove });
}

/** Where a click or the pointer lands: on the 1 mm grid with Snap on, at 15° steps with Shift. */
function drawTarget(hit, e) {
  const p = hit.point.clone().setZ(0);
  const last = drawing.pts.at(-1);
  if (e?.shiftKey && last) {
    const d = p.clone().sub(last);
    const a = Math.round(Math.atan2(d.y, d.x) / (Math.PI / 12)) * (Math.PI / 12);
    const len = vp.snap ? Math.round(d.length()) : d.length();
    return last.clone().add(new THREE.Vector3(Math.cos(a) * len, Math.sin(a) * len, 0));
  }
  if (vp.snap) p.set(Math.round(p.x), Math.round(p.y), 0);
  return p;
}

function nearFirst(e) {
  if (drawing.pts.length < 3) return false;
  const [x, y] = vp.toScreen(drawing.pts[0]);
  return Math.hypot(x - e.clientX, y - e.clientY) < CLOSE_PX;
}

function drawMove(hit, e) {
  if (!drawing.on) return;
  const p = nearFirst(e) ? drawing.pts[0] : drawTarget(hit, e);
  const last = drawing.pts.at(-1);
  vp.showDraft(drawing.pts, p, last ? `${fmt(p.distanceTo(last))} mm` : `${fmt(p.x)}, ${fmt(p.y)}`);
}

function drawPoint(hit, e) {
  if (!drawing.on) return;
  if (nearFirst(e)) { finishDrawing(); return; }
  const p = drawTarget(hit, e);
  const last = drawing.pts.at(-1);
  if (last && p.distanceTo(last) < 1e-6) {   // the second click of a double-click
    if (drawing.pts.length >= 3) finishDrawing();
    return;
  }
  drawing.pts.push(p);
  vp.showDraft(drawing.pts, p);
}

function undoDrawPoint() {
  drawing.pts.pop();
  vp.showDraft(drawing.pts, null);
}

function stopDrawing() {
  if (!drawing.on) return;
  drawing.on = false;
  $('#pick-hint').hidden = true;
  vp.cancelPickSurface();
  vp.hideDraft();
}

async function finishDrawing() {
  const pts = drawing.pts.map((p) => [p.x, p.y]);
  stopDrawing();
  if (pts.length < 3) return;
  await editOp(async () => {
    // A crossing outline is resolved the way a fill would be (Clipper, non-zero).
    const shapes = await engine.run('Drawing', 'shapes2d', { op: 'union', a: [[pts, []]], b: [[]] });
    if (!shapes.length) throw new Error('The outline has no area');
    const part = sketchPart(shapes, 'Drawing');
    doCmd(replaceCmd('Draw outline', [], [part]));
  });
}

// --- groups, hiding and locking -------------------------------------------------------------

let nextGroup = 0;

/** The parts moving with `part`: its whole group, or just itself. */
function groupOf(part) {
  return part.group ? sceneParts.filter((p) => p.group === part.group) : [part];
}

/** Give `copies` (made from `sources`, in the same order) groups of their own matching the sources'. */
function regroup(sources, copies) {
  const fresh = new Map();
  copies.forEach((c, i) => {
    const g = sources[i].group;
    if (g && !fresh.has(g)) fresh.set(g, ++nextGroup);
    c.group = g ? fresh.get(g) : null;
  });
  return copies;
}

function setGroups(label, parts, group) {
  const before = parts.map((p) => p.group);
  doCmd({
    label,
    redo() { parts.forEach((p) => { p.group = group; }); setSelection(parts); },
    undo() { parts.forEach((p, i) => { p.group = before[i]; }); setSelection(parts); },
  });
}

function groupSelection() {
  if (selection.length >= 2) setGroups('Group', [...selection], ++nextGroup);
}

function ungroupSelection() {
  const parts = sceneParts.filter((p) => p.group && selection.some((s) => s.group === p.group));
  if (parts.length) setGroups('Ungroup', parts, null);
}

/** Hide / show or lock / unlock `parts` (undoable). */
function setFlag(parts, key, value) {
  parts = parts.filter((p) => p[key] !== value);
  if (!parts.length) return;
  const apply = (v) => {
    for (const p of parts) {
      p[key] = v;
      p.applyLook();
    }
    vp.dirty = true;
    setSelection(selection);
  };
  const what = parts.length === 1 ? parts[0].name : `${parts.length} objects`;
  const label = { hidden: value ? 'Hide' : 'Show', locked: value ? 'Lock' : 'Unlock' }[key];
  doCmd({ label: `${label} ${what}`, redo() { apply(value); }, undo() { apply(!value); } });
}

const LOOKS = ['shown', 'see-through', 'hidden'];

/** The eye's next state: shown, then see-through, then hidden, then shown again. */
function nextLook(look) {
  return LOOKS[(LOOKS.indexOf(look) + 1) % LOOKS.length];
}

/** Show `parts` as shown, see-through or hidden (undoable). */
function setLook(parts, look) {
  parts = parts.filter((p) => p.look !== look);
  if (!parts.length) return;
  const before = parts.map((p) => [p.hidden, p.transparent]);
  const apply = (states) => {
    parts.forEach((p, i) => {
      [p.hidden, p.transparent] = states(i);
      p.applyLook();
    });
    vp.dirty = true;
    setSelection(selection);
  };
  const what = parts.length === 1 ? parts[0].name : `${parts.length} objects`;
  const label = { shown: 'Show', 'see-through': 'See through', hidden: 'Hide' }[look];
  doCmd({
    label: `${label} ${what}`,
    redo() { apply(() => [look === 'hidden', look === 'see-through']); },
    undo() { apply((i) => before[i]); },
  });
}

function showAll() {
  setFlag(sceneParts.filter((p) => p.hidden), 'hidden', false);
}

// --- align and spread -------------------------------------------------------------------

const AXIS_NAME = { x: 'X', y: 'Y', z: 'Z' };
const ALIGN_LABEL = {
  'x:min': 'Align left', 'x:mid': 'Align centres (X)', 'x:max': 'Align right',
  'y:min': 'Align front', 'y:mid': 'Align centres (Y)', 'y:max': 'Align back',
  'z:min': 'Align bottoms', 'z:mid': 'Align middles', 'z:max': 'Align tops',
};

/** Line the selected objects up with the selection's low edge, middle or high edge along `axis`. */
function alignSelection(axis, where) {
  if (selection.length < 2 || editing) return;
  const at = (b) => (where === 'min' ? b.min[axis] : where === 'max' ? b.max[axis] : (b.min[axis] + b.max[axis]) / 2);
  const target = at(selectionBox(selection));
  transformSelection(ALIGN_LABEL[`${axis}:${where}`], (p) => {
    const t = new THREE.Vector3();
    t[axis] = target - at(p.worldBox());
    return translation(t.x, t.y, t.z);
  });
}

/** Equal gaps between the selected objects along `axis`; the outermost two stay put. */
function spreadSelection(axis) {
  if (selection.length < 3 || editing) return;
  const mid = (p) => p.worldBox().min[axis] + p.worldBox().max[axis];
  const order = [...selection].sort((a, b) => mid(a) - mid(b));
  const box = selectionBox(order);
  const sizes = order.map((p) => p.worldBox().max[axis] - p.worldBox().min[axis]);
  const gap = (box.max[axis] - box.min[axis] - sizes.reduce((a, b) => a + b, 0)) / (order.length - 1);
  const offsets = new Map();
  let at = box.min[axis];
  order.forEach((p, i) => { offsets.set(p, at - p.worldBox().min[axis]); at += sizes[i] + gap; });
  transformSelection(`Spread along ${AXIS_NAME[axis]}`, (p) => {
    const t = new THREE.Vector3();
    t[axis] = offsets.get(p);
    return translation(t.x, t.y, t.z);
  });
}

// --- lay flat ---------------------------------------------------------------------------

/** Click a face of a solid: the object turns so that face points straight down, then rests on the plate. */
function startLayFlat() {
  if (editing) return;
  endCut();
  cancelPlace();
  showPickHint('Click a face: the object turns so that face lies on the plate. Esc cancels.');
  vp.pickSurface(sceneParts.filter((p) => p.sketch), (hit) => {
    $('#pick-hint').hidden = true;
    const part = hit.part;
    const before = part.mesh.matrix.clone();
    const turn = new THREE.Matrix4().makeRotationFromQuaternion(
      new THREE.Quaternion().setFromUnitVectors(hit.normal.clone().normalize(), new THREE.Vector3(0, 0, -1)));
    part.setMatrix(about(part.worldBox().getCenter(new THREE.Vector3()), turn).multiply(before));
    part.setMatrix(translation(0, 0, -part.worldBox().min.z).multiply(part.mesh.matrix.clone()));
    history.push(transformCmd(`Lay ${part.name} flat`, [part], [before], [part.mesh.matrix.clone()]));
    setSelection([part]);
  });
}

// --- measuring --------------------------------------------------------------------------

const measure = { on: false, a: null, b: null };

function toggleMeasure() {
  if (measure.on) { stopMeasure(); return; }
  stopFitting();
  endCut();
  cancelPlace();
  measure.on = true;
  measure.a = measure.b = null;
  showPickHint('Measure: click two points; corners snap, empty space is on the plate. Esc ends.');
  vp.pickSurface([], measurePoint, { points: true });
  refresh();
}

function measurePoint(hit) {
  if (!measure.a || measure.b) {
    measure.a = hit;
    measure.b = null;
    vp.showMeasure(hit.point, null);
    return;
  }
  measure.b = hit;
  const a = measure.a, d = hit.point.clone().sub(a.point);
  let text = `${fmt(d.length())} mm`;
  const along = ['x', 'y', 'z'].filter((k) => Math.abs(d[k]) > 0.005).map((k) => `${AXIS_NAME[k]} ${fmt(Math.abs(d[k]))}`);
  if (along.length > 1) text += `  (${along.join(' · ')})`;
  if (a.part && hit.part && !a.corner && !hit.corner) {
    // Two faces: parallel ones (a wall, a gap) get the distance straight across, others their angle.
    const deg = THREE.MathUtils.radToDeg(Math.acos(THREE.MathUtils.clamp(a.normal.dot(hit.normal), -1, 1)));
    if (deg < 0.5 || deg > 179.5) text += ` · faces parallel, ${fmt(Math.abs(d.dot(a.normal)))} mm apart`;
    else text += ` · faces at ${fmt(deg)}°`;
  }
  vp.showMeasure(a.point, hit.point, text);
}

function stopMeasure() {
  if (!measure.on) return;
  measure.on = false;
  $('#pick-hint').hidden = true;
  vp.cancelPickSurface();
  vp.hideMeasure();
  refresh();
}

// --- projects ---------------------------------------------------------------------------

const project = { path: null, saved: history.at };   // saved: the history step the file matches

const baseName = (file) => file.split(/[\\/]/).pop();
const projectName = () => (project.path ? baseName(project.path).replace(/\.3dtools$/i, '') : 'Untitled');
const unsaved = () => history.at !== project.saved;

/** A geometry's vertices as the engine holds them (float64), or its float32 copy if that is all
 * there is (projects saved before version 2). */
const exactVertices = (g) => g.userData.exact ?? g.attributes.position.array;

/** Everything needed to rebuild the scene; duplicates share one mesh. Version 2 keeps float64
 * vertices (marked "precision": "f8"); version 1 files, float32, still open. */
function projectData() {
  const index = new Map(), meshes = [];
  const parts = sceneParts.map((p) => {
    const e = { name: p.name, color: p.color, matrix: Array.from(p.mesh.matrix.elements) };
    if (p.base) e.base = p.base;
    if (p.sketch) e.sketch = p.sketch;
    else {
      if (!index.has(p.geometry)) {
        index.set(p.geometry, meshes.length);
        meshes.push({ vertices: exactVertices(p.geometry), triangles: p.geometry.index.array, health: p.health ?? null });
      }
      e.mesh = index.get(p.geometry);
    }
    if (p.recipe) Object.assign(e, { recipe: p.recipe, genCenter: p.genCenter });
    if (p.picture) e.picture = p.picture;
    for (const k of ['group', 'hidden', 'transparent', 'locked']) if (p[k]) e[k] = p[k];
    if (p.placement && sceneParts.includes(p.placement.target)) e.placement = { ...p.placement, target: sceneParts.indexOf(p.placement.target) };
    return e;
  });
  const steps = {};
  for (const p of sceneParts) {
    const key = p.recipe?.kind === 'step' ? p.recipe.source : null;
    if (key && stepSources.has(key)) steps[key] = stepSources.get(key);
  }
  const hinges = hingeData(sceneParts);
  return { format: '3dtools-project', version: 2, plate: vp.plateSize, parts, meshes, ...(hinges.length ? { hinges } : {}), ...(Object.keys(steps).length ? { steps } : {}) };
}

const hostError = (err) => new Error(String(err?.message || err).replace(/^Error invoking remote method '[^']+': (Error: )?/, ''));

async function saveProject(asNew = false) {
  // An operation still running (a subtract can take half a minute) would leave its objects out
  // of the file: wait for it, and say so, rather than drop the save without a word.
  if (editing) {
    toast('Saving when the current operation finishes…');
    while (editing) await new Promise((r) => setTimeout(r, 200));
  }
  let file = project.path;
  if (asNew || !file) {
    file = await host.projectSaveDialog(`${projectName()}.3dtools`);
    if (!file) return false;
  }
  try {
    await host.writeProject(file, projectData());
  } catch (err) { fail(hostError(err)); return false; }
  project.path = file;
  project.saved = history.at;
  forgetRecovery();
  refresh();
  toast(`Saved ${file}`);
  return true;
}

/** Ask before throwing away unsaved changes; true to go ahead. */
async function dropChanges(what) {
  if (!unsaved() || !sceneParts.length) return true;
  const r = await host.confirm(`${what} without saving?`, 'The changes since the project was last saved will be lost.',
    [`${what} without saving`, 'Save first', 'Cancel']);
  if (r === 1) return saveProject();
  return r === 0;
}

/** Start over with `parts` (none for a new project) and a fresh history. */
function resetScene(parts, path) {
  stopMeasure();
  endCut();
  cancelPlace();
  hideGenerator();
  for (const p of [...sceneParts]) removeFromScene(p);
  known.clear();
  lastDup = null;
  history.reset();
  parts.forEach(addToScene);
  setHinges(parts.hinges, parts);
  project.path = path;
  project.saved = history.at;
  forgetRecovery();
  setSelection([]);
  vp.setView('home', selectionBox(sceneParts));
}

async function newProject() {
  if (editing || !(await dropChanges('Start a new project'))) return;
  resetScene([], null);
}

async function openProject(file) {
  if (editing || !(await dropChanges('Open another project'))) return;
  await editOp(async () => {
    const parts = await loadProject(file);
    resetScene(parts, file);
    checkHealth(parts);
    toast(`Opened ${projectName()}: ${parts.length} object${parts.length === 1 ? '' : 's'}`);
  });
}

/** The parts of the project in `file` (its meshes put in the engine, its plate size set), with
 * the file's own data (for a recovery file, the project it was). */
async function loadProject(file) {
  let data;
  try { data = await host.readProject(file); } catch (err) { throw hostError(err); }
  for (const [key, bytes] of Object.entries(data.steps || {})) stepSources.set(key, bytes);
  const meshes = [];
  for (const [i, m] of data.meshes.entries()) {
    const r = await engine.run(`Loading ${baseName(file)} (${i + 1}/${data.meshes.length})`, 'put', { vertices: m.exact ?? m.vertices, triangles: m.triangles });
    // The health saved with the project is not trusted (it was found wrong: a part saved as
    // valid crossed itself); every mesh is checked again, in the background, below.
    meshes.push({ id: r.id, center: r.center, geometry: Part.geometryOf(r) });
  }
  const parts = data.parts.map((e) => {
    const matrix = new THREE.Matrix4().fromArray(e.matrix);
    let part;
    if (e.sketch) part = sketchPart(e.sketch, e.name, e.color, matrix);
    else {
      const m = meshes[e.mesh];
      part = new Part(m.id, m.geometry, e.name, e.color, matrix.multiply(translation(...m.center)));
    }
    if (e.recipe) Object.assign(part, { recipe: e.recipe, genCenter: e.genCenter });
    if (e.base) part.base = e.base;
    if (e.picture) part.setPicture(e.picture);
    Object.assign(part, { group: e.group ?? null, hidden: !!e.hidden, transparent: !!e.transparent, locked: !!e.locked });
    part.applyLook();
    return part;
  });
  data.parts.forEach((e, i) => { if (e.placement) parts[i].placement = { ...e.placement, target: parts[e.placement.target] }; });
  if (data.plate) {
    $('#plate-w').value = data.plate.width;
    $('#plate-d').value = data.plate.depth;
    vp.setPlate(data.plate.width, data.plate.depth);
  }
  nextGroup = Math.max(0, ...parts.map((p) => p.group || 0));
  parts.recovery = data.recovery;
  parts.hinges = data.hinges;
  return parts;
}

host.setCloseGuard(() => dropChanges('Close'));

// --- unsaved work kept safe ----------------------------------------------------------------------
// While there are unsaved changes the project goes to a recovery file every minute (the window
// removes it on a clean exit); work an editor lost by crashing is offered back at the next start.

let recoveredAt = null;   // the history step the recovery file holds (null: none written)

function keepRecovery() {
  if (editing) return;
  if (!unsaved() || !sceneParts.length) {
    if (recoveredAt !== null) { recoveredAt = null; host.clearRecovery().catch(() => {}); }
    return;
  }
  if (recoveredAt === history.at) return;
  const at = history.at;
  const data = { ...projectData(), recovery: { path: project.path, name: projectName(), when: Date.now() } };
  host.writeRecovery(data).then(() => { recoveredAt = at; }, (err) => console.error('recovery', err));
}
setInterval(keepRecovery, 60 * 1000);

function forgetRecovery() {
  recoveredAt = null;
  host.clearRecovery().catch(() => {});
}

async function offerRecovery(startup = true) {
  for (const [file, when] of await host.leftOverRecovery(startup)) {
    let info = null;
    try { info = (await host.readProject(file)).recovery; } catch { /* unreadable: offered to discard below */ }
    const what = info?.name ?? 'a project';
    const r = await host.confirm('Recover unsaved work?',
      `3DTools stopped without closing on ${new Date(when).toLocaleString()} with unsaved changes to ${what}. `
      + 'Recover opens them now; Discard throws them away for good; Later asks again next time.',
      ['Recover', 'Discard', 'Later'], true);
    if (r === 2) continue;   // also closing the question: nothing is lost
    if (r === 1) { await host.discardRecovery(file).catch(() => {}); continue; }
    if (sceneParts.length && !(await dropChanges('Replace this project'))) return;
    let ok = false;
    await editOp(async () => {
      const parts = await loadProject(file);
      resetScene(parts, parts.recovery?.path ?? null);
      project.saved = null;   // recovered work is not saved anywhere yet
      refresh();
      checkHealth(parts);
      toast(`Recovered ${what}: ${parts.length} object${parts.length === 1 ? '' : 's'}. Save it to keep it.`);
      ok = true;
    });
    if (ok) await host.discardRecovery(file).catch(() => {});
    return;
  }
}

function deleteSelection() {
  if (selection.length) doCmd(replaceCmd('Delete', [...selection], []));
}

function dropToPlate() {
  transformSelection('Drop to plate', (p) => translation(0, 0, -p.worldBox().min.z));
}

function centreOnPlate() {
  const c = selectionBox(selection).getCenter(new THREE.Vector3());
  transformSelection('Centre', () => translation(-c.x, -c.y, 0));
}

/** Keep a group that started on the plate sitting on it after it was rotated or scaled. */
function settle(parts, startBox) {
  if (!keepOnPlate || Math.abs(startBox.min.z) > 1e-3) return null;
  const z = selectionBox(parts).min.z;
  return Math.abs(z) > 1e-6 ? translation(0, 0, -z) : null;
}

function rotate90(axis) {
  const box = selectionBox(selection);
  const c = box.getCenter(new THREE.Vector3());
  const rot = new THREE.Matrix4().makeRotationAxis(new THREE.Vector3(...{ x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] }[axis]), Math.PI / 2);
  rotateOrMirror(`Rotate ${axis.toUpperCase()}`, about(c, rot), box);
}

function mirror(axis) {
  const box = selectionBox(selection);
  const c = box.getCenter(new THREE.Vector3());
  const s = { x: [-1, 1, 1], y: [1, -1, 1], z: [1, 1, -1] }[axis];
  rotateOrMirror(`Mirror ${axis.toUpperCase()}`, about(c, new THREE.Matrix4().makeScale(...s)), box);
}

function rotateOrMirror(label, m, startBox) {
  const parts = [...selection];
  const before = parts.map((p) => p.mesh.matrix.clone());
  parts.forEach((p, i) => p.setMatrix(new THREE.Matrix4().multiplyMatrices(m, before[i])));
  const fix = settle(parts, startBox);
  if (fix) parts.forEach((p) => p.setMatrix(new THREE.Matrix4().multiplyMatrices(fix, p.mesh.matrix)));
  history.push(transformCmd(label, parts, before, parts.map((p) => p.mesh.matrix.clone())));
  setSelection(parts);
}

function nudge(dx, dy, dz) {
  transformSelection('Nudge', () => translation(dx, dy, dz));
}

vp.addEventListener('pick', (e) => {
  const { part, additive } = e.detail;
  const members = groupOf(part);
  if (additive) {
    setSelection(selection.includes(part) ? selection.filter((p) => !members.includes(p)) : [...selection, ...members.filter((p) => !selection.includes(p))]);
  } else if (!selection.includes(part)) {
    setSelection(members);
  }
});
vp.addEventListener('pick-empty', () => setSelection([]));
vp.addEventListener('transforming', () => refreshSelectionFields());
vp.addEventListener('transformed', (e) => {
  const { parts, before, kind, startBox } = e.detail;
  hingePartsChanged(parts);
  if (kind !== 'move' && kind !== 'translate') {
    const fix = settle(parts, startBox);
    if (fix) parts.forEach((p) => p.setMatrix(new THREE.Matrix4().multiplyMatrices(fix, p.mesh.matrix)));
  }
  const label = { move: 'Move', translate: 'Move', rotate: 'Rotate', scale: 'Scale' }[kind];
  history.push(transformCmd(label, parts, before, parts.map((p) => p.mesh.matrix.clone())));
  setSelection(parts);
});

// --- panel ---------------------------------------------------------------------------

const fmt = (v) => (Math.round(v * 100) / 100).toString();

function refreshSelectionFields() {
  if (!selection.length) return;
  const box = vp.start ? vp.selectionBox.box : selectionBox(selection);
  const size = box.getSize(new THREE.Vector3());
  const c = box.getCenter(new THREE.Vector3());
  const set = (id, v) => { const el = $(id); if (document.activeElement !== el) el.value = fmt(v); };
  set('#size-x', size.x); set('#size-y', size.y); set('#size-z', size.z);
  set('#pos-x', c.x); set('#pos-y', c.y); set('#pos-z', box.min.z);
  refreshTbarValues();
}

const ICON = {
  eye: '<svg viewBox="0 0 16 16"><path d="M1 8s2.5-5 7-5 7 5 7 5-2.5 5-7 5-7-5-7-5z"/><circle cx="8" cy="8" r="2"/></svg>',
  eyeOff: '<svg viewBox="0 0 16 16"><path d="M1 8s2.5-5 7-5 7 5 7 5-2.5 5-7 5-7-5-7-5z"/><path d="M2 14L14 2"/></svg>',
  eyeHalf: '<svg viewBox="0 0 16 16"><path d="M1 8s2.5-5 7-5 7 5 7 5-2.5 5-7 5-7-5-7-5z" stroke-dasharray="2 1.6"/><circle cx="8" cy="8" r="2" stroke-dasharray="1.5 1.2"/></svg>',
  lock: '<svg viewBox="0 0 16 16"><rect x="3" y="7" width="10" height="7" rx="1"/><path d="M5 7V5a3 3 0 0 1 6 0v2"/></svg>',
  unlock: '<svg viewBox="0 0 16 16"><rect x="3" y="7" width="10" height="7" rx="1"/><path d="M5 7V5a3 3 0 0 1 6 0"/></svg>',
};

function toggleButton(on, icons, titles, onClick) {
  const b = document.createElement('button');
  b.className = `toggle${on ? ' on' : ''}`;
  b.innerHTML = on ? icons[1] : icons[0];
  b.title = on ? titles[1] : titles[0];
  b.disabled = editing > 0;
  b.addEventListener('click', (e) => { e.stopPropagation(); onClick(); });
  return b;
}

/** The list's eye: click for the next of shown, see-through (40%) and hidden. */
function lookButton(look, onClick, group = false) {
  const b = document.createElement('button');
  b.className = `toggle look ${look}${look === 'shown' ? '' : ' on'}`;
  b.innerHTML = { shown: ICON.eye, 'see-through': ICON.eyeHalf, hidden: ICON.eyeOff }[look];
  const it = group ? 'the group' : 'it';
  b.title = {
    shown: `Shown: click to see through ${it}`,
    'see-through': `See-through: click to hide ${it}`,
    hidden: `Hidden: click to show ${it}`,
  }[look];
  b.disabled = editing > 0;
  b.addEventListener('click', (e) => { e.stopPropagation(); onClick(); });
  return b;
}

function refreshList() {
  const ul = $('#object-list');
  const rows = [], seen = new Set();
  for (const p of sceneParts) {
    if (!p.group) { rows.push(partRow(p)); continue; }
    if (seen.has(p.group)) continue;
    seen.add(p.group);
    const members = groupOf(p);
    rows.push(groupRow(members), ...members.map((m) => partRow(m, true)));
  }
  ul.replaceChildren(...rows);
}

function groupRow(members) {
  const li = document.createElement('li');
  li.className = `group${members.every((m) => selection.includes(m)) ? ' selected' : ''}`;
  const label = document.createElement('span');
  label.className = 'name';
  label.textContent = `Group of ${members.length}`;
  const locked = members.every((m) => m.locked);
  // the group's look: all hidden, else all see-through, else shown
  const look = members.every((m) => m.hidden) ? 'hidden' : members.every((m) => m.look === 'see-through') ? 'see-through' : 'shown';
  li.append(label,
    toggleButton(locked, [ICON.unlock, ICON.lock], ['Lock the group', 'Unlock the group'], () => setFlag(members, 'locked', !locked)),
    lookButton(look, () => setLook(members, nextLook(look)), true));
  li.addEventListener('click', (e) => {
    if (e.ctrlKey || e.shiftKey) setSelection([...selection, ...members.filter((m) => !selection.includes(m))]);
    else setSelection(members);
  });
  return li;
}

function partRow(p, member = false) {
  const li = document.createElement('li');
  li.className = [selection.includes(p) && 'selected', member && 'member', p.hidden && 'hidden-part', p.look === 'see-through' && 'see-through-part', p.locked && 'locked-part'].filter(Boolean).join(' ');
  const h = p.health;
  const state = p.sketch ? ['flat', '▱', '2D shape on the plate'] : !h ?['unknown', checking.has(p.pyId) ? '…' : '?', checking.has(p.pyId) ? 'Checking…' : 'Not checked: click to check']
    : h.valid ? ['ok', '✓', h.summary] : ['bad', '⚠', h.summary];
  li.innerHTML = `<span class="swatch"></span><span class="name"></span><span class="tris"></span><span class="health ${state[0]}"></span>`;
  li.querySelector('.swatch').style.background = '#' + p.color.toString(16).padStart(6, '0');
  li.querySelector('.name').textContent = p.name;
  li.querySelector('.tris').textContent = p.sketch ? '2D' : p.triangles.toLocaleString();
  li.querySelector('.health').textContent = state[1];
  li.querySelector('.health').title = state[2];
  li.dataset.uid = p.uid;
  li.title = `${p.name}: ${state[2]}` + (p.locked ? ' (locked)' : '') + (p.hidden ? ' (hidden)' : p.transparent ? ' (see-through)' : '')
    + '\nDouble-click or F2 to rename';
  li.append(
    toggleButton(p.locked, [ICON.unlock, ICON.lock], ['Lock: keep it in view but out of reach', 'Unlock'], () => setFlag([p], 'locked', !p.locked)),
    lookButton(p.look, () => setLook([p], nextLook(p.look))));
  if (!p.sketch && !h && !checking.has(p.pyId)) {
    li.querySelector('.health').addEventListener('click', (e) => { e.stopPropagation(); checkHealth([p]); });
  }
  li.addEventListener('click', (e) => {
    if (e.ctrlKey || e.shiftKey) setSelection(selection.includes(p) ? selection.filter((q) => q !== p) : [...selection, p]);
    else setSelection([p]);
  });
  return li;
}

// Renaming: the name field under Selection, which the list's rebuilds never touch, so a
// background check finishing mid-typing can't throw the edit away. Double-clicking a row in the
// list or pressing F2 puts the cursor in it; Enter or clicking away keeps the name, Esc drops it.
const selName = $('#sel-name');
let naming = null;   // the object the field is renaming while it has the cursor

function renamePart(part, name) {
  const old = [part.name, part.base];
  doCmd({ label: 'Rename', redo() { part.name = name; part.base = undefined; refresh(); }, undo() { [part.name, part.base] = old; refresh(); } });
}

function startRename(part) {
  if (!selection.includes(part) || selection.length !== 1) setSelection([part]);
  if (selection[0] !== part) return;   // hidden or locked: not selectable
  selName.focus();
  selName.select();
}

selName.addEventListener('focus', () => { naming = selection.length === 1 ? selection[0] : null; });
selName.addEventListener('blur', () => {
  const part = naming, name = selName.value.trim();
  naming = null;
  if (part && name && name !== part.name && sceneParts.includes(part)) renamePart(part, name);
  else refresh();
});
selName.addEventListener('keydown', (e) => {
  e.stopPropagation();
  if (e.key === 'Enter') selName.blur();
  else if (e.key === 'Escape') { if (naming) selName.value = naming.name; selName.blur(); }
});
// The list's rows are rebuilt by the first click (the selection changed), so the second click of a
// double-click lands on a new row and the browser never sends 'dblclick': count the clicks instead.
$('#object-list').addEventListener('click', (e) => {
  if (e.detail !== 2 || e.target.closest('button')) return;
  const uid = Number(e.target.closest('li[data-uid]')?.dataset.uid);
  const part = uid && sceneParts.find((p) => p.uid === uid);
  if (part) startRename(part);
});

function refresh() {
  const n = selection.length;
  if (cut.active && !n) {   // nothing left to cut
    cut.active = false;
    vp.hideCutPlane();
  }
  $('#empty-hint').hidden = sceneParts.length > 0;
  refreshList();
  for (const s of $$('.needs-selection')) s.classList.toggle('disabled', n === 0);
  for (const b of $$('[data-needs]')) b.disabled = n < Number(b.dataset.needs) || (editing && !b.closest('#toolbar'));
  for (const b of $$('#panel .needs-selection button')) if (!b.dataset.needs) b.disabled = editing > 0;
  document.title = `${projectName()}${unsaved() && (sceneParts.length || project.path) ? ' •' : ''} – 3DTools Editor`;
  $('#measure-btn').classList.toggle('on', measure.on);
  const hiddenN = sceneParts.filter((p) => p.hidden).length;
  $('#show-all').hidden = !hiddenN;
  $('#show-all').textContent = `Show ${hiddenN} hidden`;
  $('#ungroup-btn').disabled = !selection.some((p) => p.group) || editing > 0;
  $('#align-section').hidden = n < 2;
  refreshPattern();
  refreshSubtract();
  refreshTbar();
  hingeRefresh(editing);
  for (const b of $$('[data-align-to^="z:"], [data-spread="z"]')) b.disabled ||= selection.some((p) => p.sketch);
  $('#export-sel').disabled = !selection.some((p) => !p.sketch);
  $('#export-all').disabled = !sceneParts.some((p) => !p.sketch && !p.hidden);
  $('#undo-btn').disabled = !history.canUndo || editing > 0;
  $('#redo-btn').disabled = !history.canRedo || editing > 0;
  $('#undo-btn').title = history.canUndo ? `Undo ${history.undoLabel} (Ctrl+Z)` : 'Undo (Ctrl+Z)';
  $('#redo-btn').title = history.canRedo ? `Redo ${history.redoLabel} (Ctrl+Y)` : 'Redo (Ctrl+Y)';

  if (n) {
    const tris = selection.reduce((t, p) => t + p.triangles, 0);
    $('#sel-title').textContent = n === 1 ? 'Selected object' : `${n} objects`;
    selName.hidden = n !== 1;
    if (n === 1 && document.activeElement !== selName) selName.value = selection[0].name;
    const h = n === 1 ? selection[0].health : null;
    const flatN = selection.filter((p) => p.sketch).length;
    $('#sel-info').textContent = flatN === n ? `${n === 1 ? 'A 2D shape' : `${n} 2D shapes`} on the plate`
      : `${tris.toLocaleString()} triangles` + (flatN ? ` · ${flatN} of them 2D` : '')
        + (h ? ` · ${h.valid ? 'mesh OK' : h.summary.replace(/^.*INVALID: /, 'problems: ')}` : '');
    refreshSelectionFields();
    refreshSliceEstimate();
  } else {
    $('#sel-title').textContent = 'Selection';
    selName.hidden = true;
    $('#sel-info').textContent = 'Click an object to select it; Ctrl+click to add more.';
    for (const id of ['#size-x', '#size-y', '#size-z', '#pos-x', '#pos-y', '#pos-z']) $(id).value = '';
  }

  const one = n === 1 ? selection[0] : null;
  $('#edit-recipe').hidden = !one?.recipe;
  $('#picture-actions').hidden = one?.recipe?.mode !== 'plate';
  if (one?.recipe) $('#edit-recipe').textContent = { text: 'Edit text…', image: 'Edit picture settings…', svg: 'Edit SVG settings…', shape: 'Edit shape…', gear: 'Edit gear…', thread: 'Edit thread…', maker: `Edit ${makers.byId.get(one.recipe.maker)?.name || 'settings'}…`, step: 'Edit STEP part…' }[one.recipe.kind];
  const placed = one?.placement && sceneParts.includes(one.placement.target) ? one.placement : null;
  $('#apply-place').hidden = !placed;
  if (placed) $('#apply-place').textContent = `${placed.mode === 'engrave' ? 'Cut into' : 'Merge into'} ${placed.target.name}`;
  $('#apply-place').disabled = editing > 0;
  for (const b of $$('#place-mode button')) b.classList.toggle('on', b.dataset.place === placeMode);
  // 2D shapes: their own section; solid-only tools hidden, and nothing that lifts or tilts them.
  const anyFlat = selection.some((p) => p.sketch);
  const allFlat = n > 0 && selection.every((p) => p.sketch);
  for (const id of ['#mesh-section', '#cut-section', '#place-section', '#texture-section', '#inspect-section', '#simplify-section', '#cad-section', '#hinge-section']) $(id).hidden = anyFlat;
  const headPart = n === 1 && selection[0] === head.part;
  if (head.mirroring && !headPart) { head.mirroring = false; vp.hideCutPlane(); }
  if (head.profiling && !headPart) { head.profiling = false; $('#hd-front').replaceChildren(); $('#hd-side').replaceChildren(); }
  $('#hd-middle').hidden = head.mirroring;
  $('#hd-mirror-controls').hidden = !head.mirroring;
  $('#hd-profiles').hidden = head.profiling;
  $('#hd-profile-controls').hidden = !head.profiling;
  if (head.mirroring && vp.cutPlane) {
    const side = Math.sign(vp.getCutPlane().normal.x) || 1;
    for (const b of $$('#hd-keep button')) b.classList.toggle('on', Number(b.dataset.hdkeep) === side);
  }
  refreshHeadDialog();
  if (tex.part && !(n === 1 && selection[0] === tex.part)) { tex.part = null; tex.faces = []; clearTextureOverlay(); }
  $('#tx-clear').hidden = !tex.faces.length;
  $('#tx-pick').textContent = tex.faces.length ? `Pick more areas… (${tex.faces.length})` : 'Only areas I pick…';
  $('#tx-pick').disabled ||= n !== 1;
  $('#sketch-section').hidden = !allFlat;
  // a group's heading only while something in the group shows
  for (const g of $$('#panel .panel-group')) {
    let shown = false;
    for (let el = g.nextElementSibling; el && !el.classList.contains('panel-group'); el = el.nextElementSibling) shown ||= el.tagName === 'SECTION' && !el.hidden;
    g.hidden = !shown;
  }
  for (const b of $$('[data-rotate="x"], [data-rotate="y"], [data-mirror="z"]')) b.disabled = anyFlat || editing > 0;
  for (const id of ['#size-z', '#pos-z', '#scale-z']) $(id).disabled = anyFlat;
  for (const b of $$('#rev-axis button')) b.classList.toggle('on', b.dataset.raxis === revolve.axis);
  $('#rev-pos-label').textContent = revolve.axis === 'y' ? 'Axis at X' : 'Axis at Y';
  refreshAxisGuide();
  if (cut.active && $('#cut-section').classList.contains('collapsed')) setCollapsed($('#cut-section'), false);
  $('#cut-start').hidden = cut.active;
  $('#cut-controls').hidden = !cut.active;
  for (const b of $$('#cut-keep button')) b.classList.toggle('on', b.dataset.keep === cut.keep);
  refreshCutFields();

  refreshTimeline();
  refreshInspect();

  const bad = sceneParts.filter((p) => p.health && !p.health.valid);
  $('#repair-all-btn').hidden = bad.length === 0;
  const banner = $('#banner');
  banner.hidden = bad.length === 0;
  if (bad.length) {
    banner.replaceChildren(document.createTextNode(
      bad.length === 1 ? `${bad[0].name} has mesh problems (${bad[0].health.summary.replace(/^.*INVALID: /, '')}).`
        : `${bad.length} objects have mesh problems.`));
    const b = document.createElement('button');
    b.textContent = 'Repair';
    b.className = 'primary';
    b.disabled = editing > 0;
    b.addEventListener('click', () => repair(bad));
    banner.append(b);
  }
}

function refreshTimeline() {
  const bar = $('#timeline');
  const at = history.at;
  const line = history.line;
  const chip = (node) => {
    const b = document.createElement('button');
    const future = node.depth > at.depth;
    b.textContent = node.label;
    b.className = node === at ? 'current' : future ? 'future' : '';
    b.title = !node.parent ? 'Back to the start' : future ? `Redo up to: ${node.label}` : node === at ? 'You are here' : `Go back to just after: ${node.label}`;
    b.disabled = editing > 0;
    b.addEventListener('click', () => { if (!editing && node !== at) history.jumpTo(node); });
    return b;
  };
  // Where the history splits, a fork button lists the other branches.
  const fork = (node) => {
    const b = document.createElement('button');
    b.className = 'fork';
    b.textContent = `⑂ ${node.children.length}`;
    b.title = `${node.children.length} branches from here: pick one to switch to it`;
    b.disabled = editing > 0;
    b.addEventListener('click', (e) => { e.stopPropagation(); showBranchMenu(node, b); });
    return b;
  };
  const items = [];
  line.forEach((node, i) => {
    if (i) {
      const sep = document.createElement('span');
      sep.className = 'sep';
      sep.textContent = '›';
      items.push(sep);
    }
    items.push(chip(node));
    if (node.children.length > 1) items.push(fork(node));
  });
  bar.replaceChildren(...items);
  bar.querySelector('.current')?.scrollIntoView({ inline: 'nearest', block: 'nearest' });
}

function showBranchMenu(node, button) {
  const menu = $('#branch-menu');
  if (!menu.hidden && menu.forNode === node) { menu.hidden = true; return; }
  menu.forNode = node;
  const shown = history.line;
  menu.replaceChildren(...node.children.map((child) => {
    const tip = child.tip, steps = tip.depth - node.depth;
    const b = document.createElement('button');
    b.textContent = steps > 1 ? `${child.label} … ${tip.label} (${steps} steps)` : child.label;
    b.className = shown.includes(child) ? 'current' : '';
    b.title = 'Switch to this branch, at its last step';
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      menu.hidden = true;
      if (!editing && tip !== history.at) history.jumpTo(tip);
    });
    return b;
  }));
  menu.hidden = false;
  const r = button.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(r.left, innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${r.top - menu.offsetHeight - 4}px`;
}

// Size and position fields
function applySize(axis, value, uniform = $('#uniform').checked) {
  if (!selection.length || !(value > 0)) return refresh();
  const box = selectionBox(selection);
  const size = box.getSize(new THREE.Vector3());
  const k = { x: 0, y: 1, z: 2 }[axis];
  const old = size.getComponent(k);
  if (old <= 0) return refresh();
  const f = value / old;
  const s = uniform ? [f, f, f] : [0, 1, 2].map((i) => (i === k ? f : 1));
  const anchor = new THREE.Vector3((box.min.x + box.max.x) / 2, (box.min.y + box.max.y) / 2, box.min.z);
  transformSelection('Resize', () => about(anchor, new THREE.Matrix4().makeScale(...s)));
}

// --- floating transform bar (bottom of the viewport) -----------------------------------
// Move / Rotate / Scale, then X Y Z for that mode, the units, and one button that depends on
// the mode: Centre (move to X 0, Y 0, height kept), the scale lock, or Reset rotation. It is
// another way into the same operations as the panel, which stays as it is.

const tbar = { unit: 'mm' };   // 'mm' | 'in' | '%' (% only while scaling)
const INCH = 25.4;
const TB_FIELDS = ['#tb-x', '#tb-y', '#tb-z'];
const TB_UNITS = { translate: ['mm', 'in'], scale: ['mm', '%', 'in'], rotate: [] };
const TB_ICON = {
  centre: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5"/><circle cx="8" cy="8" r="1.2"/><path d="M8 0.5v3M8 12.5v3M0.5 8h3M12.5 8h3"/></svg>',
  reset: '<svg viewBox="0 0 16 16"><path d="M2.5 8A5.5 5.5 0 1 0 5 3.4"/><path d="M4.6 0.8 5 3.4 2.4 3.9"/><path d="M8 5.5V8l2 1.3"/></svg>',
};

const tbMode = () => vp.gizmo.mode;
function tbUnit() {
  const mode = tbMode();
  if (mode === 'rotate') return '°';
  return TB_UNITS[mode].includes(tbar.unit) ? tbar.unit : 'mm';
}

function orientationOf(part) {
  const q = new THREE.Quaternion();
  part.mesh.matrix.decompose(new THREE.Vector3(), q, new THREE.Vector3());
  return q;
}

/** A part's angles about X, Y and Z (degrees, applied in that order). */
function anglesOf(part) {
  const e = new THREE.Euler().setFromQuaternion(orientationOf(part), 'XYZ');
  return [e.x, e.y, e.z].map((a) => THREE.MathUtils.radToDeg(a));
}

function tbValues() {
  const mode = tbMode(), unit = tbUnit();
  if (mode === 'rotate') return selection.length === 1 ? anglesOf(selection[0]) : [0, 0, 0];
  if (unit === '%') return [100, 100, 100];
  const box = vp.start ? vp.selectionBox.box : selectionBox(selection);
  const c = box.getCenter(new THREE.Vector3());
  const v = mode === 'scale' ? box.getSize(new THREE.Vector3()).toArray() : [c.x, c.y, box.min.z];
  return unit === 'in' ? v.map((x) => x / INCH) : v;
}

function refreshTbarValues() {
  if ($('#tbar').hidden) return;
  const digits = tbUnit() === 'in' ? 3 : 2;
  tbValues().forEach((v, i) => {
    const el = $(TB_FIELDS[i]);
    if (document.activeElement === el) return;
    const r = Math.round(v * 10 ** digits) / 10 ** digits;
    el.value = String(r === 0 ? 0 : r);   // no "-0"
  });
}

function refreshTbar() {
  const bar = $('#tbar');
  bar.hidden = !selection.length || cut.active;
  if (bar.hidden) return;
  const mode = tbMode(), unit = tbUnit();
  for (const b of $$('#tbar [data-tbmode]')) b.classList.toggle('on', b.dataset.tbmode === mode);
  const select = $('#tb-unit');
  const options = TB_UNITS[mode];
  if (select.dataset.mode !== mode) {
    select.replaceChildren(...options.map((u) => new Option(u, u)));
    select.dataset.mode = mode;
  }
  select.hidden = !options.length;
  $('#tb-deg').hidden = mode !== 'rotate';
  if (options.length) select.value = unit;
  select.title = mode === 'scale' ? 'Units: millimetres, % of the current size, or inches' : 'Units: millimetres or inches';
  const flat = selection.some((p) => p.sketch);
  const dims = flat ? (mode === 'rotate' ? [false, false, true] : [true, true, false]) : [true, true, true];
  TB_FIELDS.forEach((id, i) => {
    const el = $(id);
    el.disabled = !dims[i] || editing > 0;
    el.step = mode === 'rotate' ? '15' : unit === '%' ? '5' : unit === 'in' ? '0.05' : mode === 'scale' ? '0.1' : '0.5';
    el.min = mode === 'scale' ? '0.001' : '';
  });
  const b = $('#tb-action');
  b.disabled = editing > 0;
  b.classList.toggle('on', mode === 'scale' && scaleLocked);
  if (mode === 'translate') {
    b.innerHTML = TB_ICON.centre;
    b.title = 'Centre: move to X 0, Y 0 (the height stays)';
  } else if (mode === 'scale') {
    b.innerHTML = scaleLocked ? ICON.lock : ICON.unlock;
    b.title = scaleLocked ? 'Locked: all axes scale together. Click to scale each axis on its own.'
      : 'Unlocked: each axis scales on its own. Click to scale them all together.';
  } else {
    b.innerHTML = TB_ICON.reset;
    b.title = 'Reset rotation: back to the orientation it was made or opened in';
    b.disabled ||= selection.every((p) => Math.abs(orientationOf(p).w) > 1 - 1e-9);
  }
  refreshTbarValues();
}

/** Turn each part to the orientation `quatFor(part)` about its own centre, keeping its size, and
 *  keep a selection that sat on the plate on it. */
function orientParts(label, quatFor) {
  const parts = [...selection];
  if (!parts.length) return;
  const startBox = selectionBox(parts);
  const before = parts.map((p) => p.mesh.matrix.clone());
  for (const p of parts) {
    const pos = new THREE.Vector3(), q = new THREE.Quaternion(), s = new THREE.Vector3();
    p.mesh.matrix.decompose(pos, q, s);
    p.setMatrix(new THREE.Matrix4().compose(pos, quatFor(p), s));
  }
  const fix = settle(parts, startBox);
  if (fix) parts.forEach((p) => p.setMatrix(new THREE.Matrix4().multiplyMatrices(fix, p.mesh.matrix)));
  history.push(transformCmd(label, parts, before, parts.map((p) => p.mesh.matrix.clone())));
  setSelection(parts);
}

function resetRotation() {
  if (editing) return;
  orientParts('Reset rotation', () => new THREE.Quaternion());
}

function applyTbarRotation(k, deg) {
  const axis = 'XYZ'[k];
  if (selection.length === 1) {   // one object: the angle it is turned to
    const a = anglesOf(selection[0]);
    a[k] = deg;
    const e = new THREE.Euler(...a.map((v) => THREE.MathUtils.degToRad(v)), 'XYZ');
    orientParts(`Rotate ${axis} to ${fmt(deg)}°`, () => new THREE.Quaternion().setFromEuler(e));
    return;
  }
  if (!deg) return refresh();   // several: turn them together by that much
  const box = selectionBox(selection);
  const dir = new THREE.Vector3(...[0, 1, 2].map((i) => (i === k ? 1 : 0)));
  rotateOrMirror(`Rotate ${axis} ${fmt(deg)}°`, about(box.getCenter(new THREE.Vector3()),
    new THREE.Matrix4().makeRotationAxis(dir, THREE.MathUtils.degToRad(deg))), box);
}

function applyTbar(k, value) {
  if (!selection.length || editing || !Number.isFinite(value)) return refresh();
  const mode = tbMode(), unit = tbUnit(), axis = 'xyz'[k];
  if (mode === 'rotate') return applyTbarRotation(k, value);
  if (unit === '%') {
    if (!(value > 0)) return refresh();
    return scaleByPercent(scaleLocked ? [value, value, value] : [0, 1, 2].map((i) => (i === k ? value : 100)));
  }
  const mm = unit === 'in' ? value * INCH : value;
  if (mode === 'scale') return applySize(axis, mm, scaleLocked);
  return applyPosition(axis, mm);
}

TB_FIELDS.forEach((id, k) => {
  const el = $(id);
  el.addEventListener('change', () => applyTbar(k, parseFloat(el.value)));
  el.addEventListener('input', () => {
    if (tbMode() === 'scale' && tbUnit() === '%' && scaleLocked) for (const other of TB_FIELDS) if (other !== id) $(other).value = el.value;
  });
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') el.blur();
    else if (e.key === 'Escape') { el.blur(); refreshTbarValues(); }
    e.stopPropagation();
  });
});
for (const b of $$('#tbar [data-tbmode]')) b.addEventListener('click', () => setMode(b.dataset.tbmode));
$('#tb-unit').addEventListener('change', (e) => { tbar.unit = e.target.value; refreshTbar(); });
$('#tb-unit').addEventListener('keydown', (e) => e.stopPropagation());
$('#tb-action').addEventListener('click', () => {
  const mode = tbMode();
  if (mode === 'translate') centreOnPlate();
  else if (mode === 'scale') setScaleLocked(!scaleLocked);
  else resetRotation();
});

// Scale by a percentage of the current size. Locked: every axis alike; unlocked: each its own.
let scaleLocked = true;
const SCALE_FIELDS = ['#scale-x', '#scale-y', '#scale-z'];

function setScaleLocked(locked) {
  scaleLocked = locked;
  const b = $('#scale-lock');
  b.innerHTML = locked ? ICON.lock : ICON.unlock;
  b.classList.toggle('on', locked);
  b.title = locked ? 'Locked: all axes scale together. Click to scale each axis on its own.' : 'Unlocked: each axis scales on its own. Click to scale them all together.';
  if (locked) for (const id of SCALE_FIELDS) $(id).value = $('#scale-x').value;
  refreshTbar();
}

function applyScale() {
  if (!selection.length || editing) return;
  const percent = SCALE_FIELDS.map((id) => num(id));
  for (const id of SCALE_FIELDS) $(id).value = 100;   // the next scale starts from the new size
  scaleByPercent(percent);
}

function scaleByPercent(percent) {
  if (!selection.length || editing) return;
  const flat = selection.some((p) => p.sketch);
  if (flat) percent[2] = 100;   // 2D shapes have no height to scale
  if (!percent.every((v) => v > 0)) { fail(new Error('Scale percentages must be more than 0')); return; }
  if (percent.every((v) => v === 100)) return;
  const box = selectionBox(selection);
  const anchor = new THREE.Vector3((box.min.x + box.max.x) / 2, (box.min.y + box.max.y) / 2, box.min.z);
  const shown = flat ? percent.slice(0, 2) : percent;
  const label = shown.every((v) => v === shown[0]) ? `Scale ${fmt(shown[0])}%` : `Scale ${shown.map(fmt).join(" / ")}%`;
  transformSelection(label, () => about(anchor, new THREE.Matrix4().makeScale(...percent.map((v) => v / 100))));
}

for (const id of SCALE_FIELDS) {
  $(id).addEventListener('input', () => {
    if (scaleLocked) for (const other of SCALE_FIELDS) if (other !== id) $(other).value = $(id).value;
  });
  $(id).addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { applyScale(); $(id).select(); }
    e.stopPropagation();
  });
}
setScaleLocked(true);

function applyPosition(axis, value) {
  if (!selection.length || !Number.isFinite(value)) return refresh();
  const box = selectionBox(selection);
  const c = box.getCenter(new THREE.Vector3());
  const d = { x: value - c.x, y: value - c.y, z: value - box.min.z }[axis];
  const t = { x: [d, 0, 0], y: [0, d, 0], z: [0, 0, d] }[axis];
  transformSelection('Move', () => translation(...t));
}

for (const axis of ['x', 'y', 'z']) {
  for (const [prefix, fn] of [['size', applySize], ['pos', applyPosition]]) {
    const el = $(`#${prefix}-${axis}`);
    el.addEventListener('change', () => fn(axis, parseFloat(el.value)));
    el.addEventListener('keydown', (e) => { if (e.key === 'Enter') el.blur(); e.stopPropagation(); });
  }
}

$('#keep-on-plate').checked = keepOnPlate;
$('#keep-on-plate').addEventListener('change', (e) => {
  keepOnPlate = e.target.checked;
  try { localStorage.setItem('keepOnPlate', String(keepOnPlate)); } catch { /* not persisted */ }
});

// Collapsible panel sections (click the heading): folded to start with; the ones you open are
// remembered on this machine.
const openSections = new Set();
try { for (const id of JSON.parse(localStorage.getItem('openSections')) || []) openSections.add(id); } catch { /* none */ }

function setCollapsed(section, collapsed) {
  section.classList.toggle('collapsed', collapsed);
  section.querySelector(':scope > h2').title = collapsed ? 'Click to show' : 'Click to hide';
  if (collapsed) openSections.delete(section.id); else openSections.add(section.id);
  try { localStorage.setItem('openSections', JSON.stringify([...openSections])); } catch { /* not persisted */ }
}

for (const section of $$('#panel section.collapsible')) {
  setCollapsed(section, !openSections.has(section.id));
  section.querySelector(':scope > h2').addEventListener('click', () => setCollapsed(section, !section.classList.contains('collapsed')));
}

// Plate size (remembered on this machine)
function loadPlate() {
  let saved = null;
  try { saved = JSON.parse(localStorage.getItem('plate')); } catch { /* first run */ }
  const w = saved?.w || 220, d = saved?.d || 220;
  $('#plate-w').value = w;
  $('#plate-d').value = d;
  vp.setPlate(w, d);
}
for (const id of ['#plate-w', '#plate-d']) {
  $(id).addEventListener('change', () => {
    const w = Math.max(50, parseFloat($('#plate-w').value) || 220), d = Math.max(50, parseFloat($('#plate-d').value) || 220);
    try { localStorage.setItem('plate', JSON.stringify({ w, d })); } catch { /* not persisted */ }
    vp.setPlate(w, d);
  });
  $(id).addEventListener('keydown', (e) => e.stopPropagation());
}

$('#slice-layer').addEventListener('input', () => refreshSliceEstimate());
$('#slice-layer').addEventListener('keydown', (e) => { if (e.key === 'Enter') actions['rebuild-slices'](); e.stopPropagation(); });
const ratioInput = $('#simplify-ratio');
ratioInput.addEventListener('input', () => { $('#simplify-label').textContent = `keep ${ratioInput.value}%`; });

// --- toolbar, shortcuts, drag and drop --------------------------------------------------

function setMode(mode) {
  if (cut.active && mode === 'scale') return;   // a plane has no size to change
  vp.setMode(mode);
  for (const b of $$('#mode-group button')) b.classList.toggle('on', b.dataset.mode === mode);
  refreshTbar();
  refreshCutFields();
}

function toggleSnap() {
  vp.setSnap(!vp.snap);
  $('#snap-btn').classList.toggle('on', vp.snap);
}

function fit() {
  vp.frameBox(selectionBox(selection.length ? selection : sceneParts));
}

const actions = {
  'open-menu': () => { $('#open-menu').hidden = !$('#open-menu').hidden; },
  'new-project': () => { $('#open-menu').hidden = true; newProject(); },
  open: async () => { $('#open-menu').hidden = true; const paths = await host.openDialog(); if (paths.length) openFiles(paths); },
  'file-menu': () => { $('#file-menu').hidden = !$('#file-menu').hidden; },
  save: () => { $('#file-menu').hidden = true; saveProject(); },
  'save-as': () => { $('#file-menu').hidden = true; saveProject(true); },
  'export-selection': () => { $('#file-menu').hidden = true; exportParts(); },
  'export-all': () => { $('#file-menu').hidden = true; exportParts(true); },
  scale: applyScale, 'scale-lock': () => setScaleLocked(!scaleLocked),
  draw: () => { $('#sketch-menu').hidden = true; startDrawing(); },
  group: () => groupSelection(), ungroup: () => ungroupSelection(),
  hide: () => setFlag([...selection], 'hidden', true), lock: () => setFlag([...selection], 'locked', true),
  'show-all': () => showAll(),
  measure: toggleMeasure,
  'lay-flat': startLayFlat,
  pattern: makePattern,
  'add-menu': () => { $('#shape-menu').hidden = !$('#shape-menu').hidden; },
  'maker-menu': () => { $('#maker-menu').hidden = !$('#maker-menu').hidden; },
  'module-menu': () => { $('#module-menu').hidden = !$('#module-menu').hidden; },
  'structural-menu': () => { $('#structural-menu').hidden = !$('#structural-menu').hidden; },
  'machine-menu': () => { $('#machine-menu').hidden = !$('#machine-menu').hidden; },
  'miniature-menu': () => { $('#miniature-menu').hidden = !$('#miniature-menu').hidden; },
  'sketch-menu': () => { $('#sketch-menu').hidden = !$('#sketch-menu').hidden; },
  extrude: () => makeSolid('extrude'), revolve: () => makeSolid('revolve'),
  loft: () => makeSolid('loft'), sweep: () => makeSolid('sweep'),
  'rev-edge': resetRevolveAxis,
  undo: () => { if (!editing) history.undo(); },
  redo: () => { if (!editing) history.redo(); },
  duplicate, delete: deleteSelection,
  snap: toggleSnap,
  drop: dropToPlate, center: centreOnPlate,
  repair: () => repair([...selection]),
  'rebuild-slices': () => rebuildSlices([...selection]),
  'repair-bad': () => repair(sceneParts.filter((p) => p.health && !p.health.valid)),
  'repair-settings': () => (repairSettingsOpen() ? hideRepairSettings() : showRepairSettings()),
  separate: () => separate([...selection]),
  simplify: () => simplify([...selection], Number(ratioInput.value) / 100),
  hull: () => hull(),
  shell: () => shell(),
  grow2d: () => offset2d(num('#off-delta')),
  shrink2d: () => offset2d(-num('#off-delta')),
  round2d: () => offset2d(0, num('#round-r')),
  union: () => combine('union'), subtract: () => combine('subtract'), intersect: () => combine('intersect'),
  text: () => showGenerator('text'),
  image: () => { $('#sketch-menu').hidden = true; importPicture(); },
  place: startPlace,
  'apply-place': applyPlacement,
  texture: () => applyTexture(), 'tx-pick': startTexturePick, 'tx-clear': clearTextureAreas,
  'head-dialog': showHeadDialog,
  'head-rebuild': headRebuild, 'head-middle': headMiddle, 'head-mirror': headMirror, 'head-mirror-cancel': endHeadMirror,
  'head-profiles': headProfiles, 'head-reshape': headReshape, 'head-profiles-reset': resetHeadProfiles, 'head-profiles-cancel': endHeadProfiles,
  'cut-start': startCut, 'cut-face': cutOnFace, 'cut-flip': flipCut, 'cut-apply': applyCut, 'cut-cancel': endCut,
  ...inspectActions,
};

$('#gen-close').addEventListener('click', hideGenerator);
setupRepairSettings();
$('#head-close').addEventListener('click', hideHeadDialog);
for (const el of $$('#head-dialog input')) {
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') hideHeadDialog();
    e.stopPropagation();
  });
}
$('#gen-apply').addEventListener('click', applyGenerator);
$('#edit-recipe').addEventListener('click', () => editRecipe(selection[0]));
$('#i-threshold').addEventListener('input', () => { $('#i-threshold-label').textContent = `${$('#i-threshold').value}%`; });
for (const el of $$('#gen-dialog input, #gen-dialog textarea, #gen-dialog select')) {
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || el.tagName !== 'TEXTAREA')) { e.preventDefault(); applyGenerator(); }
    if (e.key === 'Escape') hideGenerator();
    e.stopPropagation();
  });
}

document.addEventListener('click', (e) => {
  const b = e.target.closest('button');
  const wrap = e.target.closest('.menu-wrap');
  for (const m of $$('.menu')) if (!wrap?.contains(m)) m.hidden = true;
  if (!b || b.disabled) return;
  if (b.dataset.action) actions[b.dataset.action]?.();
  else if (b.dataset.shape) { $('#shape-menu').hidden = true; addShape(b.dataset.shape, b.dataset.sides ? { sides: Number(b.dataset.sides) } : {}); }
  else if (b.dataset.sketch) { $('#sketch-menu').hidden = true; addSketch(b.dataset.sketch); }
  else if (b.dataset.gen) { $('#shape-menu').hidden = true; showGenerator(b.dataset.gen); }
  else if (b.dataset.maker) { $('#maker-menu').hidden = true; $('#module-menu').hidden = true; $('#structural-menu').hidden = true; $('#machine-menu').hidden = true; $('#miniature-menu').hidden = true; showGenerator('maker', { makerId: b.dataset.maker }); }
  else if (b.dataset.hdkeep) setHeadKeep(Number(b.dataset.hdkeep));
  else if (b.dataset.gearType) setGearType(b.dataset.gearType);
  else if (b.dataset.threadType) setThreadType(b.dataset.threadType);
  else if (b.dataset.raxis) { revolve.axis = b.dataset.raxis; resetRevolveAxis(); refresh(); }
  else if (b.dataset.mode) setMode(b.dataset.mode);
  else if (b.dataset.align) setAlign(b.dataset.align);
  else if (b.dataset.imode === 'trace') { const { path, editing: part } = gen; hideGenerator(); showTrace(path, part); }
  else if (b.dataset.imode) setImageMode(b.dataset.imode);
  else if (b.dataset.smode) setSvgMode(b.dataset.smode);
  else if (b.dataset.convert === 'trace' && selection.length === 1 && !editing) showTrace(selection[0].recipe.path, selection[0]);
  else if (b.dataset.convert && selection.length === 1 && !editing) convertPicture(selection[0], b.dataset.convert);
  else if (b.dataset.place) { placeMode = b.dataset.place; refresh(); }
  else if (b.dataset.tx) { if (b.dataset.tx === 'image') pickTextureImage(); else setTexturePattern(b.dataset.tx); }
  else if (b.dataset.txmap) { tex.mapping = b.dataset.txmap; for (const x of $$('#tx-mapping button')) x.classList.toggle('on', x === b); }
  else if (b.dataset.cutAxis) setCutAxis(b.dataset.cutAxis);
  else if (b.dataset.cutGizmo) setMode(b.dataset.cutGizmo);
  else if (b.dataset.keep) { cut.keep = b.dataset.keep; refresh(); }
  else if (b.dataset.alignTo) alignSelection(...b.dataset.alignTo.split(':'));
  else if (b.dataset.spread) spreadSelection(b.dataset.spread);
  else if (b.dataset.pat) { pattern.kind = b.dataset.pat; refresh(); }
  else if (b.dataset.view) b.dataset.view === 'fit' ? fit() : vp.setView(b.dataset.view, selectionBox(sceneParts));
  else if (b.dataset.rotate && selection.length && !editing) rotate90(b.dataset.rotate);
  else if (b.dataset.mirror && selection.length && !editing) mirror(b.dataset.mirror);
});

document.addEventListener('keydown', (e) => {
  if (e.target.closest?.('input')) return;
  if (drawing.on) {   // while drawing, these keys belong to the outline
    const k = e.key.toLowerCase();
    if (k === 'enter') finishDrawing();
    else if (k === 'backspace' || k === 'delete') undoDrawPoint();
    else if (k === 'escape') stopDrawing();
    else return;
    e.preventDefault();
    return;
  }
  const ctrl = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  const step = e.shiftKey ? 10 : 1;
  const free = !editing && selection.length;
  if (ctrl && k === 's') saveProject(e.shiftKey);
  else if (ctrl && k === 'n') newProject();
  else if (ctrl && k === 'o') actions.open();
  else if (ctrl && k === 'e') exportParts();
  else if (ctrl && k === 'z' && !e.shiftKey) actions.undo();
  else if (ctrl && (k === 'y' || (k === 'z' && e.shiftKey))) actions.redo();
  else if (ctrl && k === 'd') { if (free) duplicate(); }
  else if (ctrl && k === 'a') setSelection([...sceneParts]);
  else if (ctrl && k === 'g') { if (!editing) e.shiftKey ? ungroupSelection() : groupSelection(); }
  else if (ctrl) return;
  else if (k === 'delete' || k === 'backspace') { if (free) deleteSelection(); }
  else if (k === 'escape') {
    if (helpOpen()) hideHelp();
    else if (inspectEscape()) { /* fitting or tracing ended */ }
    else if (measure.on) stopMeasure();
    else if (vp.surfacePick) cancelPlace();
    else if (domeEscape()) { /* choosing a dome's faces ended */ }
    else if (hingeEscape()) { /* edge picking or the picked hinge line ended */ }
    else if (cut.active) endCut();
    else if (!$('#gen-dialog').hidden) hideGenerator();
    else if (head.mirroring) endHeadMirror();
    else if (head.profiling) endHeadProfiles();
    else if (!$('#head-dialog').hidden) hideHeadDialog();
    else if (repairSettingsOpen()) hideRepairSettings();
    else setSelection([]);
  }
  else if (k === 'enter') { if (cut.active) applyCut(); else return; }
  else if (k === 'f1') showHelp();
  else if (k === 'f2') { if (selection.length === 1) startRename(selection[0]); }
  else if (k === 'c') { if (free && !selection.some((p) => p.sketch)) startCut(); }
  else if (k === 't') showGenerator('text');
  else if (k === 'm') toggleMeasure();
  else if (k === 'p') startDrawing();
  else if (k === 'h') { if (e.shiftKey) showAll(); else if (free) setFlag([...selection], 'hidden', true); }
  else if (k === 'l') { if (!editing) startLayFlat(); }
  else if (k === 'w') setMode('translate');
  else if (k === 'e') setMode('rotate');
  else if (k === 'r') setMode('scale');
  else if (k === 'g') toggleSnap();
  else if (k === 'f') fit();
  else if (k === 'home') vp.setView('home', selectionBox(sceneParts));
  else if (k === 'd') { if (free) dropToPlate(); }
  else if (k === 'arrowleft') { if (free) nudge(-step, 0, 0); }
  else if (k === 'arrowright') { if (free) nudge(step, 0, 0); }
  else if (k === 'arrowup') { if (free) nudge(0, step, 0); }
  else if (k === 'arrowdown') { if (free) nudge(0, -step, 0); }
  else if (k === 'pageup') { if (free && !vp.flat) nudge(0, 0, step); }
  else if (k === 'pagedown') { if (free && !vp.flat) nudge(0, 0, -step); }
  else return;
  e.preventDefault();
});

const view = $('#viewport');
host.onFileDrop((type, all) => {
  view.classList.toggle('drop-target', type === 'enter' || type === 'over');
  if (type !== 'drop') return;
  const models = all.filter((p) => /\.(stl|3mf|obj|step|stp|3dtools|figure)$/i.test(p));
  const picture = all.find((p) => /\.(png|jpe?g|bmp|gif|webp|tiff?|svg)$/i.test(p));
  if (models.length) openFiles(models);
  else if (picture && !$('#trace-dialog').hidden) inspectState.chooseTracePicture(picture);
  else if (picture) importPicture(picture);
  else toast('Drop STL / 3MF / OBJ models, a project, or a picture or SVG', { error: true });
});

setupHelp();
setupInspect({
  vp, engine, host, toast, fail, editOp, doCmd, replaceCmd, sketchPart, placeOnPlate, localResult, refresh, showPickHint,
  selection: () => selection, inScene: (p) => sceneParts.includes(p), measuring: () => measure.on,
  stopOthers: () => { stopMeasure(); cancelPlace(); }, headPart: oneSolid,
});

setupHinge({
  vp, engine, toast, $, setSelection, editOp, doCmd, replaceCmd, transformCmd, Part, translation,
  selection: () => selection,
  refresh: () => refresh(),
  parts: () => sceneParts,
  crease: (p) => edgeCache.get(p.geometry) || creaseGeometry(p.geometry),
  showHint: showPickHint, hideHint: () => { $('#pick-hint').hidden = true; },
});

setupDome({
  vp, engine, $, toast,
  showHint: showPickHint, hideHint: () => { $('#pick-hint').hidden = true; },
  editing: () => (gen.kind === 'maker' && gen.editing && sceneParts.includes(gen.editing) ? gen.editing : null),
  setEditing: (p) => { gen.editing = p; },
  current: (p) => (sceneParts.includes(p) ? p : sceneParts.find((q) => q.recipe?.batch && q.recipe.batch === p.recipe?.batch) || null),
  control: (key) => makers.controls.get(key),
  values: () => makerValues(makers.byId.get('geodesic_dome')),
  apply: () => applyMaker(),
});

loadPlate();
vp.setView('home');
refresh();
loadMakers();
showVersion();

/** The version and the engine doing the geometry, at the right of the top bar. */
async function showVersion() {
  const el = $('#version');
  try {
    const v = await engine.run('Version', 'info', {}, { background: true });
    const commit = v.dirty ? `${v.commit} + changes` : v.commit;
    el.replaceChildren(...[`v${v.version} · ${commit}`, `${v.engine} engine${v.engine_stale ? ' (old build)' : ''}`]
      .map((text) => Object.assign(document.createElement('span'), { textContent: text })));
    const lines = [`3DTools ${v.version}, commit ${commit}`, v.engine_detail];
    if (v.engine_stale) lines.push('The engine was built from another commit: rebuild it (cargo build --release -p editor in engine).');
    el.title = lines.join('\n');
    el.classList.toggle('warn', !!v.engine_stale);
    // keep the buttons clear of it: they wrap before reaching the corner
    $('#toolbar').style.paddingRight = `${el.offsetWidth + 56}px`;   // the label and the ? beside it
  } catch (err) {
    el.textContent = 'version unknown';
    el.title = String(err.message ?? err);
  }
}

// Debug / automation hook (DevTools console): window.editor.openFiles([...]), etc.
window.editor = { poseEditorProbe, domeProbe, inspect: inspectState, sweepEngine, keepRecovery, offerRecovery, get known() { return known; }, setCollapsed, showHeadDialog, hideHeadDialog, get keepOnPlate() { return keepOnPlate; }, setMode, resetRotation, applyTbar, refreshTbar, showSubtractPreview, setSubtractTarget, head, headRebuild, headMiddle, headMirror, headProfiles, headReshape, fitHead, makers, showMaker, applyMaker, loadMakers, applyTexture, tex, setTexturePattern, startTexturePick, clearTextureAreas, applyScale, startDrawing, drawPoint, finishDrawing, drawing, groupSelection, ungroupSelection, setFlag, showAll, offset2d, editRecipe, hull, project, openFiles, saveProject, openProject, newProject, projectData, alignSelection, spreadSelection, startLayFlat, toggleMeasure, measurePoint, makePattern, pattern, duplicate, addShape, addSketch, makeSolid, revolve, combine, startCut, setCutAxis, setCutOffset, flipCut, applyCut, cut, showGenerator, applyGenerator, placeOn, applyPlacement, importPicture, repair, simplify, separate, setSelection, get parts() { return sceneParts; }, get selection() { return selection; }, vp, history };

// An AI agent's tools (agent.js, through 3DTools --mcp): the editor's own commands, so what it
// does shows here and can be undone.
setupAgent({
  THREE, Part, engine, history, vp, project, makers, health, unsaved, loadMakers, runMaker, cutParts, ISO_PITCH,
  get parts() { return sceneParts; }, get selection() { return selection; }, get editing() { return editing > 0; },
  get keepOnPlate() { return keepOnPlate; },
  setSelection, refresh, doCmd, replaceCmd, transformCmd, transformSelection, translation, about, selectionBox, settle,
  placeOnPlate, checkHealth, copyPart, takenNames, renamePart, regroup, editOp, openFiles, combine, repair, simplify, separate, hull, remakeStep, stepSource: (key) => stepSources.get(key),
  saveProject, loadProject, resetScene,
});
// Once the page is up: work a crashed editor left unsaved is offered back, then the files the
// program was started with (a project double-clicked in Explorer) open.
setTimeout(async () => {
  try { await offerRecovery(); } catch (err) { console.error('recovery', err); }
  const files = await host.startupFiles().catch(() => []);
  if (files.length) openFiles(files);
}, 800);
