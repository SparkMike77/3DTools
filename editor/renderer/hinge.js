// Folding hinges (docs/folding-hinges): picking the edge where two walls meet, with markers that
// always show where it is (hover an edge: it lights up; click it: the other wall along it is found
// and the stretch the two share is marked as the hinge line), the hinge's settings with a live
// preview of its knuckles, and Make hinge.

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
const PLAN_WAIT = 120;   // ms after the last change before the preview is worked out again

/** Wire up the Hinge section. `c`: { vp, engine, parts() (scene parts), crease(part) (Promise of
 *  its crease line geometry), toast, setSelection, showHint, hideHint, $, editOp, doCmd,
 *  replaceCmd, Part, translation }. */
export function setupHinge(c) {
  ctx = c;
  hoverMarks = new THREE.Group();
  pickMarks = new THREE.Group();
  previewMarks = new THREE.Group();
  c.vp.overlay.add(hoverMarks, pickMarks, previewMarks);
  c.$('#hinge-pick').addEventListener('click', startEdgePick);
  c.$('#hinge-cancel').addEventListener('click', cancelHinge);
  c.$('#hinge-make').addEventListener('click', makeHinge);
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
  drawPreview(p);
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
      ctx.doCmd(ctx.replaceCmd('Hinge', [a, b], [na, nb]));
      const i = r.hinge;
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
  // the wall nearest the edge, then the one alongside more of it
  const best = runs.sort((x, y) => (x.gap - y.gap) || ((y.t1 - y.t0) - (x.t1 - x.t0)))[0];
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
  const len = from.distanceTo(to), full = found.a.distanceTo(found.b);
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
