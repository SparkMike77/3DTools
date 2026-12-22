// Folding hinges (docs/folding-hinges): picking the edge where two walls meet, with markers that
// always show where it is (hover an edge: it lights up; click it: the other wall along it is found
// and the stretch the two share is marked as the hinge line), the hinge's settings with a live
// preview of its knuckles, and Make hinge. Every hinge made is recorded (saved with the project) so
// Unfold can swing the walls flat round their hinges for printing and Fold can put them back.

import * as THREE from 'three';

const COLOR = { hover: 0xffd54a, line: 0xffd54a, a: 0xff8a3d, b: 0x3dc8ff, unshared: 0xcfd6e0 };
const NEAR_HIT = 14;      // pixels from an edge of the object under the pointer
const NEAR_ANY = 8;       // pixels from an edge of any object (edges on outlines)
const SAME_DIR = 0.9998;  // cos of the angle under which two crease pieces are one straight edge
const REACH = 10;        // mm: how far beside the edge the other wall may lie (a wall standing
                         // against another's inside face is that wall's thickness from its outside corner)

let ctx = null;
const edgesCache = new WeakMap();   // geometry -> Promise of straight edges in its own frame
const hinge = { picking: false, hover: null, picked: null, busy: false };
let hoverMarks = null, pickMarks = null, previewMarks = null;
let planSeq = 0, planTimer = 0;
// The hinges made: { a, b (Parts), point, dir (the axis in a's own frame), open (degrees B turns
// about dir to lie flat), unfolded, root (the wall that stayed put when it was unfolded), lift
// (how far Unfold raised the walls to set them on the plate) }. Kept
// even when a wall leaves the scene, so undo brings it back with its wall; only hinges whose two
// walls are both in the scene count.
let records = [];
const PLAN_WAIT = 120;   // ms after the last change before the preview is worked out again

/** Wire up the Hinge section. `c`: { vp, engine, parts() (scene parts), crease(part) (Promise of
 *  its crease line geometry), toast, setSelection, showHint, hideHint, $, editOp, doCmd,
 *  replaceCmd, transformCmd, Part, translation, selection() }. */
export function setupHinge(c) {
  ctx = c;
  hoverMarks = new THREE.Group();
  pickMarks = new THREE.Group();
  previewMarks = new THREE.Group();
  c.vp.overlay.add(hoverMarks, pickMarks, previewMarks);
  c.$('#hinge-pick').addEventListener('click', startEdgePick);
  c.$('#hinge-cancel').addEventListener('click', cancelHinge);
  c.$('#hinge-make').addEventListener('click', makeHinge);
  c.$('#hinge-unfold').addEventListener('click', () => swing(true));
  c.$('#hinge-fold').addEventListener('click', () => swing(false));
  for (const id of ['#hinge-place', '#hinge-pin', '#hinge-pin-clear', '#hinge-count', '#hinge-knuckle', '#hinge-gap', '#hinge-clear']) {
    c.$(id).addEventListener('input', schedulePlan);
  }
}

// --- settings and the preview ---------------------------------------------------------------

/** The hinge's settings from the panel, for the engine; blank Count and Size mean automatic. */
function settings() {
  const num = (id, fallback) => { const v = parseFloat(ctx.$(id).value); return Number.isFinite(v) ? v : fallback; };
  const blank = (id) => { const v = parseFloat(ctx.$(id).value); return Number.isFinite(v) ? v : ''; };
  return {
    placement: ctx.$('#hinge-place').value,
    pin: num('#hinge-pin', 1.75), pin_clearance: num('#hinge-pin-clear', 0.25),
    count: blank('#hinge-count'), knuckle: blank('#hinge-knuckle'),
    gap: num('#hinge-gap', 0.4), clearance: num('#hinge-clear', 0.4),
  };
}

function hingeArgs() {
  const { a, b, edge } = hinge.picked;
  return { a: a.item(), b: b.item(), edge: edge.map((p) => p.toArray()), name_a: a.name, name_b: b.name, ...settings() };
}

/** A setting changed: say so at once, and work the preview out again once typing pauses. */
function schedulePlan() {
  if (!hinge.picked) return;
  planSeq++;
  const msg = ctx.$('#hinge-plan');
  msg.classList.remove('warn-text');
  msg.textContent = 'Working out the knuckles…';
  clearTimeout(planTimer);
  planTimer = setTimeout(updatePlan, PLAN_WAIT);
}

/** Ask the engine where the knuckles go (fast, nothing made) and draw them in place. */
async function updatePlan() {
  if (!hinge.picked) return;
  const seq = ++planSeq;
  const msg = ctx.$('#hinge-plan'), make = ctx.$('#hinge-make');
  let p;
  try {
    p = await ctx.engine.run('Hinge preview', 'hinge_plan', hingeArgs(), { background: true });
  } catch (err) {
    if (seq !== planSeq || !hinge.picked) return;
    dispose(previewMarks);
    msg.classList.add('warn-text');
    msg.textContent = `Can't make this hinge: ${err.message || err}`;
    make.disabled = true;
    make.title = 'Change the settings above: the reason is shown under them';
    showWarnings([]);
    ctx.vp.dirty = true;
    return;
  }
  if (seq !== planSeq || !hinge.picked) return;   // a newer change or the pick went away
  hinge.plan = p;
  ctx.$('#hinge-count').placeholder = `auto (${p.count})`;
  ctx.$('#hinge-knuckle').placeholder = `auto (${p.knuckle.toFixed(2)})`;
  msg.classList.remove('warn-text');
  msg.textContent = `${p.count} knuckles, ${p.knuckle.toFixed(2)} mm across (at least ${p.min_knuckle.toFixed(2)}), ` +
    `${(p.to - p.from).toFixed(1)} mm long; the walls meet at ${p.angle.toFixed(0)}°`;
  make.disabled = false;
  make.title = 'Add the knuckles shown, alternating between the two walls, with the hole for the pin';
  showWarnings(p.warnings || []);
  drawPreview(p);
}

/** What will work but is worth knowing, under the plan (it can still be made). */
function showWarnings(list) {
  const el = ctx.$('#hinge-warn');
  el.hidden = !list.length;
  el.textContent = list.join(' ');
}

/** Translucent knuckles round the axis, each in its wall's colour, gaps showing between them. */
function drawPreview(p) {
  dispose(previewMarks);
  const point = new THREE.Vector3(...p.point), dir = new THREE.Vector3(...p.dir);
  const r = p.knuckle / 2;
  const hole = (settings().pin + settings().pin_clearance) / 2;
  p.knuckles.forEach(([k0, k1], i) => {
    const color = i % 2 === 0 ? COLOR.a : COLOR.b;
    const a = point.clone().addScaledVector(dir, k0), b = point.clone().addScaledVector(dir, k1);
    const len = k1 - k0, mid = a.clone().add(b).multiplyScalar(0.5);
    const q = new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir);
    const body = new THREE.Mesh(new THREE.CylinderGeometry(r, r, len, 40, 1, false), overMaterial(color, 0.5));
    body.position.copy(mid);
    body.quaternion.copy(q);
    body.renderOrder = 1002;
    // its ends outlined, with the pin hole, so neighbouring knuckles read apart
    const rims = new THREE.Group();
    for (const at of [-len / 2, len / 2]) {
      for (const rr of [r, hole]) {
        const pts = [];
        for (let k = 0; k <= 40; k++) { const t = (k / 40) * Math.PI * 2; pts.push(new THREE.Vector3(rr * Math.cos(t), at, rr * Math.sin(t))); }
        const l = new THREE.Line(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true }));
        l.renderOrder = 1003;
        rims.add(l);
      }
    }
    rims.position.copy(mid);
    rims.quaternion.copy(q);
    previewMarks.add(body, rims);
  });
  ctx.vp.dirty = true;
}

/** Knuckles along the picked hinge line: both walls replaced by their hinged versions, one undo. */
async function makeHinge() {
  const h = hinge.picked;
  if (!h || hinge.busy) return;
  const { a, b } = h;
  const args = hingeArgs();
  hinge.busy = true;
  try {
    await ctx.editOp(async () => {
      const r = await ctx.engine.run(`Hinge: ${a.name} + ${b.name}`, 'hinge_make', args);
      const na = ctx.Part.fromEngine(r.a, { matrix: ctx.translation(...r.a.center), color: a.color });
      const nb = ctx.Part.fromEngine(r.b, { matrix: ctx.translation(...r.b.center), color: b.color });
      const i = r.hinge;
      const local = new THREE.Matrix4().copy(na.mesh.matrix).invert();
      const rec = {
        a: na, b: nb, open: i.open, unfolded: false, root: null, lift: 0,
        point: new THREE.Vector3(...i.point).applyMatrix4(local).toArray(),
        dir: new THREE.Vector3(...i.dir).transformDirection(local).toArray(),
      };
      const cmd = ctx.replaceCmd('Hinge', [a, b], [na, nb]);
      const redo = cmd.redo, undo = cmd.undo;
      cmd.redo = () => { records.push(rec); redo(); };
      cmd.undo = () => { records = records.filter((x) => x !== rec); undo(); };
      ctx.doCmd(cmd);
      const where = { corner: 'on the corner', outside: 'outside the corner', inside: 'in the inside corner' }[args.placement];
      ctx.toast(`Hinge made ${where}: ${i.count} knuckles, ${i.knuckle.toFixed(1)} mm across, ${(i.to - i.from).toFixed(1)} mm long. Push a ${args.pin} mm pin through after printing.`);
    });
  } finally {
    hinge.busy = false;
  }
}

export const hingePicking = () => hinge.picking;
export const hingePicked = () => hinge.picked;

/** Esc: stop picking, or drop the picked edge. True when there was something to end. */
export function hingeEscape() {
  if (!hinge.picking && !hinge.picked) return false;
  cancelHinge();
  return true;
}

/** The selection changed: the picked hinge stays only while its two walls are what is selected. */
export function hingeSelectionChanged(parts) {
  const h = hinge.picked;
  if (!h || hinge.picking) return;
  if (parts.length !== 2 || !parts.includes(h.a) || !parts.includes(h.b)) cancelHinge();
}

/** A wall moved, changed or went: the marks no longer fit it. */
export function hingePartsChanged(parts) {
  const h = hinge.picked;
  if (h && parts.some((p) => p === h.a || p === h.b)) cancelHinge();
}

function startEdgePick() {
  if (hinge.busy) return;
  clearPicked();
  hinge.picking = true;
  ctx.showHint('Point at the edge where two walls meet: it lights up. Click it to pick it. Esc cancels.');
  ctx.$('#hinge-cancel').hidden = false;
  ctx.$('#hinge-pick').textContent = 'Picking…';
  ctx.vp.pickEdge({ onMove: hoverAt, onPick: pickAt });
}

function cancelHinge() {
  if (ctx) showWarnings([]);
  if (hinge.picking) {
    hinge.picking = false;
    ctx.vp.cancelPickEdge();
    ctx.hideHint();
  }
  clearHover();
  clearPicked();
  ctx.$('#hinge-cancel').hidden = true;
  ctx.$('#hinge-pick').textContent = 'Pick an edge…';
  ctx.$('#hinge-info').hidden = true;
  ctx.$('#hinge-make').hidden = true;
  ctx.$('#hinge-settings').hidden = true;
  clearTimeout(planTimer);
  planSeq++;
  hinge.plan = null;
  dispose(previewMarks);
  ctx.vp.dirty = true;
}

// --- finding the edge under the pointer ---------------------------------------------------

/** The part's straight edges in its own frame: its crease pieces chained into straight runs. */
function straightEdges(part) {
  let p = edgesCache.get(part.geometry);
  if (!p) {
    p = ctx.crease(part).then((g) => chain(g.attributes.position.array));
    edgesCache.set(part.geometry, p);
  }
  return p;
}

function chain(pos) {
  const key = (i) => `${Math.round(pos[i] * 1e4)},${Math.round(pos[i + 1] * 1e4)},${Math.round(pos[i + 2] * 1e4)}`;
  const n = pos.length / 6;
  const at = new Map();   // point key -> [segment, end]
  for (let s = 0; s < n; s++) {
    for (const end of [0, 1]) {
      const k = key(6 * s + 3 * end);
      if (!at.has(k)) at.set(k, []);
      at.get(k).push([s, end]);
    }
  }
  const used = new Uint8Array(n);
  const pt = (s, end) => new THREE.Vector3(pos[6 * s + 3 * end], pos[6 * s + 3 * end + 1], pos[6 * s + 3 * end + 2]);
  const out = [];
  for (let s = 0; s < n; s++) {
    if (used[s]) continue;
    used[s] = 1;
    let a = pt(s, 0), b = pt(s, 1);
    const dir = b.clone().sub(a);
    if (dir.lengthSq() === 0) continue;
    dir.normalize();
    // grow from either end while the next piece carries on in the same direction
    for (const forward of [true, false]) {
      for (;;) {
        const tip = forward ? b : a;
        const next = (at.get(key3(tip)) || []).find(([t, end]) => {
          if (used[t]) return false;
          const far = pt(t, 1 - end);
          const d = far.clone().sub(tip);
          return d.lengthSq() > 0 && Math.abs(d.normalize().dot(dir)) > SAME_DIR;
        });
        if (!next) break;
        used[next[0]] = 1;
        const far = pt(next[0], 1 - next[1]);
        if (forward) b = far; else a = far;
      }
    }
    out.push({ a, b });
  }
  return out;
  function key3(v) { return `${Math.round(v.x * 1e4)},${Math.round(v.y * 1e4)},${Math.round(v.z * 1e4)}`; }
}

/** Distance in pixels from (x, y) to the screen segment p-q. */
function pixelsTo(x, y, p, q) {
  const dx = q[0] - p[0], dy = q[1] - p[1];
  const l2 = dx * dx + dy * dy;
  const t = l2 ? Math.max(0, Math.min(1, ((x - p[0]) * dx + (y - p[1]) * dy) / l2)) : 0;
  return Math.hypot(x - (p[0] + t * dx), y - (p[1] + t * dy));
}

/** The straight edge nearest the pointer (world ends), on the object under it if there is one. */
async function edgeAt(e) {
  const vp = ctx.vp;
  const hit = vp.pick(e);
  const solids = ctx.parts().filter((p) => !p.sketch && !p.hidden);
  const candidates = hit && !hit.part.sketch ? [hit.part] : solids;
  const limit = hit ? NEAR_HIT : NEAR_ANY;
  let best = null;
  for (const part of candidates) {
    const edges = await straightEdges(part);
    part.mesh.updateMatrixWorld();
    for (const ed of edges) {
      const a = ed.a.clone().applyMatrix4(part.mesh.matrixWorld), b = ed.b.clone().applyMatrix4(part.mesh.matrixWorld);
      const sa = vp.toScreen(a), sb = vp.toScreen(b);
      if (!sa || !sb) continue;
      const d = pixelsTo(e.clientX, e.clientY, sa, sb);
      if (d <= limit && (!best || d < best.d)) best = { d, part, a, b };
    }
  }
  return best;
}

async function hoverAt(e) {
  const found = await edgeAt(e);
  if (!hinge.picking) return;
  const same = found && hinge.hover && found.part === hinge.hover.part && found.a.equals(hinge.hover.a) && found.b.equals(hinge.hover.b);
  if (same || (!found && !hinge.hover)) return;
  hinge.hover = found;
  clearHover();
  if (found) {
    hoverMarks.add(tube(found.a, found.b, COLOR.hover, 3, 1), dot(found.a, COLOR.hover, 5), dot(found.b, COLOR.hover, 5));
    hoverMarks.add(tint(found.part, COLOR.hover, 0.18));
  }
  ctx.vp.dirty = true;
}

async function pickAt(e) {
  if (hinge.busy) return;
  const found = await edgeAt(e);
  if (!found) { ctx.toast('No edge there: point closer to an edge until it lights up, then click', { error: true }); return; }
  const others = ctx.parts().filter((p) => !p.sketch && !p.hidden && p !== found.part);
  if (!others.length) { ctx.toast('There is no other object for this edge to hinge to', { error: true }); return; }
  hinge.busy = true;
  let runs;
  try {
    runs = await ctx.engine.run('Finding the wall along this edge', 'edge_partners',
      { a: found.a.toArray(), b: found.b.toArray(), items: others.map((p) => p.item()), tol: REACH });
  } catch (err) {
    ctx.toast(err.message || String(err), { error: true });
    return;
  } finally {
    hinge.busy = false;
  }
  if (!hinge.picking) return;   // cancelled while it looked
  // the wall nearest the edge, then the one alongside more of it; one that only touches an end
  // of the edge (under a millimetre of it) isn't along it
  const full = found.a.distanceTo(found.b);
  const best = runs.filter((r) => (r.t1 - r.t0) * full >= 1).sort((x, y) => (x.gap - y.gap) || ((y.t1 - y.t0) - (x.t1 - x.t0)))[0];
  if (!best) {
    ctx.toast(`No other object lies along that edge of ${found.part.name} (within ${REACH} mm): pick an edge where two walls touch`, { error: true });
    return;
  }
  hinge.picking = false;
  ctx.vp.cancelPickEdge();
  ctx.hideHint();
  clearHover();
  const other = others[best.index];
  const d = found.b.clone().sub(found.a);
  const from = found.a.clone().addScaledVector(d, best.t0), to = found.a.clone().addScaledVector(d, best.t1);
  hinge.picked = { a: found.part, b: other, edge: [found.a, found.b], from, to };
  ctx.setSelection([found.part, other]);
  drawPicked();
  ctx.$('#hinge-pick').textContent = 'Pick another edge…';
  const len = from.distanceTo(to);
  const info = ctx.$('#hinge-info');
  info.innerHTML = '';
  const line = (color, text) => {
    const row = document.createElement('div');
    const sw = document.createElement('span');
    sw.className = 'hinge-swatch';
    sw.style.background = `#${color.toString(16).padStart(6, '0')}`;
    row.append(sw, text);
    info.append(row);
  };
  line(COLOR.a, ` ${found.part.name}`);
  line(COLOR.b, ` ${other.name}`);
  line(COLOR.line, ` Hinge line ${len.toFixed(1)} mm${full - len > 0.05 ? ` of the ${full.toFixed(1)} mm edge (dashed: not shared)` : ''}`);
  info.hidden = false;
  ctx.$('#hinge-make').hidden = false;
  ctx.$('#hinge-settings').hidden = false;
  ctx.$('#hinge-count').placeholder = ctx.$('#hinge-knuckle').placeholder = 'auto';
  schedulePlan();
  ctx.vp.dirty = true;
}

// --- markers --------------------------------------------------------------------------------

const overMaterial = (color, opacity) => new THREE.MeshBasicMaterial({
  color, transparent: true, opacity, depthTest: false, depthWrite: false,
});

/** A tube from a to b, `px` pixels in radius at any zoom (or `mm` millimetres when given). */
function tube(a, b, color, px, opacity, mm = 0) {
  const m = new THREE.Mesh(new THREE.CylinderGeometry(1, 1, 1, 16, 1, false), overMaterial(color, opacity));
  const mid = a.clone().add(b).multiplyScalar(0.5);
  m.position.copy(mid);
  m.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), b.clone().sub(a).normalize());
  const len = a.distanceTo(b);
  m.renderOrder = 1000;
  m.userData.rescale = (wpp) => { const r = Math.max(mm, px * wpp(mid)); m.scale.set(r, len, r); };
  return m;
}

function dot(p, color, px) {
  const m = new THREE.Mesh(new THREE.SphereGeometry(1, 16, 12), overMaterial(color, 1));
  m.position.copy(p);
  m.renderOrder = 1001;
  m.userData.rescale = (wpp) => m.scale.setScalar(px * wpp(p));
  return m;
}

/** A flat disc at p across direction `dir`. */
function disc(p, dir, color, px) {
  const m = new THREE.Mesh(new THREE.CylinderGeometry(1, 1, 1, 32), overMaterial(color, 0.95));
  m.position.copy(p);
  m.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir.clone().normalize());
  m.renderOrder = 1001;
  m.userData.rescale = (wpp) => { const w = wpp(p); m.scale.set(px * w, 2 * w, px * w); };
  return m;
}

function dashed(a, b, color) {
  const g = new THREE.BufferGeometry().setFromPoints([a, b]);
  const l = new THREE.Line(g, new THREE.LineDashedMaterial({ color, dashSize: 2, gapSize: 1.5, depthTest: false, transparent: true }));
  l.computeLineDistances();
  l.renderOrder = 1000;
  return l;
}

/** The part washed over in `color` (a see-through copy of it, drawn just in front). */
function tint(part, color, opacity) {
  const m = new THREE.Mesh(part.geometry, new THREE.MeshBasicMaterial({
    color, transparent: true, opacity, depthWrite: false, side: THREE.DoubleSide,
    polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -4,
  }));
  part.mesh.updateMatrixWorld();
  m.matrixAutoUpdate = false;
  m.matrix.copy(part.mesh.matrixWorld);
  m.renderOrder = 999;
  m.raycast = () => {};
  return m;
}

function drawPicked() {
  const h = hinge.picked;
  clearPicked(false);
  const dir = h.to.clone().sub(h.from);
  pickMarks.add(tint(h.a, COLOR.a, 0.3), tint(h.b, COLOR.b, 0.3));
  pickMarks.add(tube(h.from, h.to, COLOR.line, 6, 0.45, 0.6));
  pickMarks.add(disc(h.from, dir, COLOR.line, 12), disc(h.to, dir, COLOR.line, 12));
  const [ea, eb] = h.edge;
  if (ea.distanceTo(h.from) > 0.05) pickMarks.add(dashed(ea, h.from, COLOR.unshared));
  if (eb.distanceTo(h.to) > 0.05) pickMarks.add(dashed(h.to, eb, COLOR.unshared));
}

function dispose(group) {
  for (const o of [...group.children]) {
    group.remove(o);
    if (o.geometry && !o.userData.shared) {
      // tints share the part's own geometry: only free what was made here
      if (!ctx.parts().some((p) => p.geometry === o.geometry)) o.geometry.dispose();
    }
    o.material?.dispose();
  }
}

function clearHover() { dispose(hoverMarks); ctx.vp.dirty = true; }
function clearPicked(forget = true) {
  dispose(pickMarks);
  if (forget) hinge.picked = null;
  ctx.vp.dirty = true;
}

// --- hinge records, Unfold and Fold ---------------------------------------------------------

const live = () => { const inScene = new Set(ctx.parts()); return records.filter((r) => inScene.has(r.a) && inScene.has(r.b)); };

/** The hinge's axis in the world, from wall a's matrix `ma` (the axis turns with both walls). */
function axisOf(rec, ma) {
  const point = new THREE.Vector3(...rec.point).applyMatrix4(ma);
  const dir = new THREE.Vector3(...rec.dir).transformDirection(ma);
  return { point, dir };
}

/** The walls joined to `start` by hinges (all of them, folded or not). */
function component(start, recs) {
  const seen = new Set([start]), queue = [start];
  while (queue.length) {
    const p = queue.shift();
    for (const r of recs) {
      const q = r.a === p ? r.b : r.b === p ? r.a : null;
      if (q && !seen.has(q)) { seen.add(q); queue.push(q); }
    }
  }
  return seen;
}

/** Lowest world z of `part` under matrix `m`. */
function zMin(part, m) {
  const e = m.elements, p = part.geometry.attributes.position.array;
  let z = Infinity;
  for (let i = 0; i < p.length; i += 3) z = Math.min(z, e[2] * p[i] + e[6] * p[i + 1] + e[10] * p[i + 2] + e[14]);
  return z;
}

/** Lowest and highest world z of a part (as it stands): flattest means least tall. */
const height = (p) => { const b = p.worldBox(); return b.max.z - b.min.z; };

/** What Unfold or Fold would act on for this selection: the hinged walls selected, their hinges. */
function swingTarget(unfold) {
  const recs = live();
  const sel = ctx.selection().filter((p) => recs.some((r) => r.a === p || r.b === p));
  if (!sel.length) return null;
  const walls = component(sel[0], recs);
  const mine = recs.filter((r) => walls.has(r.a));
  const todo = mine.filter((r) => r.unfolded !== unfold);
  return { sel, walls, mine, todo };
}

/** Enable Unfold / Fold for the selection (called whenever the selection or scene changes). */
export function hingeRefresh(editing) {
  if (!ctx) return;
  const un = ctx.$('#hinge-unfold'), fo = ctx.$('#hinge-fold'), info = ctx.$('#hinge-walls');
  const t = live().length ? swingTarget(true) : null;
  const n = t ? t.mine.length : 0, flat = t ? t.mine.filter((r) => r.unfolded).length : 0;
  un.disabled = editing > 0 || !t || flat === n;
  fo.disabled = editing > 0 || !t || flat === 0;
  info.hidden = !t;
  const flatEl = ctx.$('#hinge-flat');
  const note = t && flatNote && flatNote.key === layoutKey([...t.walls]) ? flatNote.text : '';
  flatEl.hidden = !note;
  flatEl.textContent = note;
  if (t) info.textContent = `${t.walls.size} walls joined by ${n} hinge${n === 1 ? '' : 's'}${flat === n ? ', laid flat' : flat ? `, ${flat} unfolded` : ''}.`;
}

/** Unfold (lay the hinged walls flat round their hinges) or Fold (swing them back), one undoable
 *  step. Unfold keeps the selected wall (if one) or else the flattest in place, then sets the walls
 *  down on the plate; Fold swings the others back round the wall Unfold kept and lowers them by
 *  what Unfold raised them, so the box stands exactly where it was. */
function swing(unfold) {
  const t = swingTarget(unfold);
  if (!t || !t.todo.length) {
    ctx.toast(unfold ? 'Select a hinged wall that is still folded.' : 'Select a hinged wall that has been unfolded.');
    return;
  }
  const walls = [...t.walls];
  const kept = !unfold && t.todo.find((r) => r.root && t.walls.has(r.root));
  const root = kept ? kept.root : t.sel.length === 1 ? t.sel[0] : walls.reduce((m, p) => (height(p) < height(m) ? p : m));
  const ms = new Map(walls.map((p) => [p, p.mesh.matrix.clone()]));
  // walk the hinges out from the root; each one turns everything beyond it
  const done = new Set([root]), used = [], queue = [root];
  while (queue.length) {
    const p = queue.shift();
    for (const r of t.todo) {
      const child = r.a === p ? r.b : r.b === p ? r.a : null;
      if (!child || done.has(child)) continue;
      done.add(child);
      used.push(r);
      queue.push(child);
      // B turns +open (A -open) to unfold; folding turns back
      const deg = (child === r.b ? r.open : -r.open) * (unfold ? 1 : -1);
      const { point, dir } = axisOf(r, ms.get(r.a));
      const turn = new THREE.Matrix4().makeTranslation(point.x, point.y, point.z)
        .multiply(new THREE.Matrix4().makeRotationAxis(dir, THREE.MathUtils.degToRad(deg)))
        .multiply(new THREE.Matrix4().makeTranslation(-point.x, -point.y, -point.z));
      for (const q of beyond(child, p, t.todo)) ms.set(q, new THREE.Matrix4().multiplyMatrices(turn, ms.get(q)));
    }
  }
  const moved = walls.filter((p) => !p.mesh.matrix.equals(ms.get(p)));
  const drop = kept ? kept.lift : Math.min(...walls.map((p) => zMin(p, ms.get(p))));
  if (Math.abs(drop) > 1e-9) for (const p of walls) ms.set(p, new THREE.Matrix4().makeTranslation(0, 0, -drop).multiply(ms.get(p)));
  const before = walls.map((p) => p.mesh.matrix.clone()), after = walls.map((p) => ms.get(p));
  const was = used.map((r) => [r.unfolded, r.root, r.lift]);
  const cmd = ctx.transformCmd(unfold ? 'Unfold' : 'Fold', walls, before, after);
  const redo = cmd.redo, undo = cmd.undo;
  cmd.redo = () => { used.forEach((r) => { r.unfolded = unfold; r.root = unfold ? root : null; r.lift = unfold ? -drop : 0; }); redo(); };
  cmd.undo = () => { used.forEach((r, i) => { [r.unfolded, r.root, r.lift] = was[i]; }); undo(); };
  ctx.doCmd(cmd);
  if (unfold) checkFlat(walls);
  const left = t.todo.length - used.length;
  const n = moved.length;
  ctx.toast(`${unfold ? 'Unfolded' : 'Folded'} ${n} wall${n === 1 ? '' : 's'} round ${used.length} hinge${used.length === 1 ? '' : 's'}`
    + (unfold ? `, ${root.name} kept in place` : '') + '.'
    + (left ? ` ${left} hinge${left === 1 ? '' : 's'} close${left === 1 ? 's' : ''} a ring of walls and stayed as ${left === 1 ? 'it was' : 'they were'}: a ring can't ${unfold ? 'unfold' : 'fold'} in one piece.` : ''));
}

/** `start` and every wall reached from it through `recs` without going back through `from`. */
function beyond(start, from, recs) {
  const seen = new Set([start, from]), out = [start], queue = [start];
  while (queue.length) {
    const p = queue.shift();
    for (const r of recs) {
      const q = r.a === p ? r.b : r.b === p ? r.a : null;
      if (q && !seen.has(q)) { seen.add(q); out.push(q); queue.push(q); }
    }
  }
  return out;
}

/** For the project file: the hinges between parts in `parts`, the axis in the world. */
export function hingeData(parts) {
  return live().map((r) => {
    const { point, dir } = axisOf(r, r.a.mesh.matrix);
    return { a: parts.indexOf(r.a), b: parts.indexOf(r.b), point: point.toArray(), dir: dir.toArray(), open: r.open, unfolded: r.unfolded, root: r.root ? parts.indexOf(r.root) : -1, lift: r.lift || 0 };
  });
}

/** A project was opened (or a new one started): its hinges, as hingeData wrote them. */
export function setHinges(list, parts) {
  records = (list || []).filter((h) => parts[h.a] && parts[h.b]).map((h) => {
    const a = parts[h.a], local = a.mesh.matrix.clone().invert();
    return {
      a, b: parts[h.b], open: h.open, unfolded: !!h.unfolded, root: parts[h.root] ?? null, lift: h.lift || 0,
      point: new THREE.Vector3(...h.point).applyMatrix4(local).toArray(),
      dir: new THREE.Vector3(...h.dir).transformDirection(local).toArray(),
    };
  });
}

/** An operation replaced `removed[i]` by `added[i]` (same place in the world, e.g. a hole cut in a
 *  wall, or the walls of the next hinge): their hinges move to the new objects. Returns the
 *  { redo, undo } that make and unmake the move, worked out when first done. */
export function hingeCarry(removed, added) {
  let olds = null, news = null;
  return {
    redo() {
      if (!olds) {
        const map = new Map(removed.map((p, i) => [p, added[i]]));
        olds = records.filter((r) => map.has(r.a) || map.has(r.b));
        news = olds.map((r) => {
          const a = map.get(r.a) ?? r.a;
          const { point, dir } = axisOf(r, r.a.mesh.matrix);
          const local = a.mesh.matrix.clone().invert();
          return {
            ...r, a, b: map.get(r.b) ?? r.b, root: map.get(r.root) ?? r.root,
            point: point.applyMatrix4(local).toArray(), dir: dir.transformDirection(local).toArray(),
          };
        });
      }
      if (olds.length) records = records.filter((r) => !olds.includes(r)).concat(news);
    },
    undo() { if (olds?.length) records = records.filter((r) => !news.includes(r)).concat(olds); },
  };
}

// --- walls that overlap once laid flat ------------------------------------------------------

let flatNote = null, flatSeq = 0;   // { key (where the walls were), text } from the last check
const layoutKey = (walls) => walls.map((p) => `${p.uid}:${Array.from(p.mesh.matrix.elements).join()}`).sort().join('|');

/** After Unfold: in the background, which walls share any volume lying flat (the two at a hinge
 *  too: their knuckles interleave with gaps, so they share none unless a wall lands on the other).
 *  Those can't print in one piece: said in the panel and a message. */
async function checkFlat(walls) {
  const seq = ++flatSeq;
  const key = layoutKey(walls);
  const boxes = walls.map((p) => p.worldBox());
  const pairs = [];
  for (let i = 0; i < walls.length; i++) {
    for (let j = i + 1; j < walls.length; j++) {
      const a = boxes[i], b = boxes[j];
      const gap = Math.max(b.min.x - a.max.x, a.min.x - b.max.x, b.min.y - a.max.y, a.min.y - b.max.y, b.min.z - a.max.z, a.min.z - b.max.z);
      if (gap < -0.01) pairs.push([i, j]);
    }
  }
  flatNote = pairs.length ? { key, text: 'Checking whether the flat walls overlap…' } : null;
  ctx.refresh();
  if (!pairs.length) return;
  let shared;
  try {
    shared = await ctx.engine.run('Checking the unfolded walls', 'overlaps', { items: walls.map((p) => p.item()), pairs }, { background: true });
  } catch (err) {
    if (seq === flatSeq) { flatNote = { key, text: `Couldn't check the flat walls for overlaps: ${err.message || err}` }; ctx.refresh(); }
    return;
  }
  if (seq !== flatSeq || layoutKey(walls) !== key) return;   // folded or moved since
  const hits = pairs.filter((_, k) => shared[k] > 0.01).map(([i, j]) => `${walls[i].name} and ${walls[j].name}`);
  flatNote = hits.length
    ? { key, text: `Laid flat, ${hits.join('; ')} overlap: they can't print in one piece like this. Fold, then hinge one of them to a different wall, or print it on its own.` }
    : null;
  ctx.refresh();
  if (hits.length) ctx.toast(flatNote.text, { ms: 12000 });
}
