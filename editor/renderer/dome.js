// Geodesic domes (docs/geodesic-domes): choosing faces. In the dome's form, Choose faces lights up
// the face under the pointer (drawn on top, so it shows from any side and through open faces); a
// click switches it between solid and open, Shift+click its whole row, and the dome is remade.
// The new state shows at once on the face; clicks made while a remake runs are gathered into the
// next one. The choice is kept in the dome's hidden settings `flip` (the faces that differ from
// the Faces setting) and `flip_for` (the frequency and fraction those face numbers belong to).

import * as THREE from 'three';

const COLOR = { hover: 0xffd54a, solid: 0x4fd27a, open: 0xff8a3d };

let ctx = null;
const st = {
  on: false,       // choosing faces
  part: null,      // the dome the faces belong to
  info: null,      // the engine's faces: { key, count, corners, solid, rows, default_solid }
  want: null,      // each face's state as clicked
  made: null,      // each face's state in the dome as it is now
  hover: -1,
  busy: false, again: false,
  mesh: null,      // the faces, invisible, for the pointer to hit
  loading: null,
};
let hoverMarks = null, stateMarks = null;
let els = null;

/** `c`: { vp, engine, $, toast, showHint, hideHint, editing() (the part the form edits),
 *  setEditing(part), current(part) (the dome in the scene now made from the same set, after an
 *  undo or redo; null when gone), control(key) (a form control: get/set), apply() (remake from
 *  the form; resolves when done) }. */
export function setupDome(c) {
  ctx = c;
  hoverMarks = new THREE.Group();
  stateMarks = new THREE.Group();
  c.vp.overlay.add(stateMarks, hoverMarks);
}

/** The Faces block under the dome's settings. */
export function domeSection() {
  const box = document.createElement('div');
  box.className = 'dome-faces';
  const choose = button('Choose faces', 'Click faces of the dome in the view to switch each one between solid and open (Shift+click: its whole row)');
  choose.id = 'dome-choose';
  choose.addEventListener('click', () => (st.on ? stop() : start()));
  const quick = document.createElement('div');
  quick.className = 'row';
  const all = (label, title, fn) => { const b = button(label, title); b.addEventListener('click', fn); quick.append(b); return b; };
  all('All solid', 'Every face solid', () => setAll('solid'));
  all('All open', 'Every face open', () => setAll('open'));
  all('Invert', 'Every face the other way round', () => setAll('invert'));
  const note = document.createElement('p');
  note.className = 'muted small';
  note.id = 'dome-note';
  const row = document.createElement('div');
  row.className = 'row';
  row.append(choose);
  box.append(row, quick, note);
  els = { box, choose, note };
  domeFormChanged();
  return box;
}

function button(text, title) {
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = text;
  b.title = title;
  return b;
}

/** The frequency and fraction the form is set to, as the engine names them. */
function formKey() {
  const f = Math.min(12, Math.max(1, Math.round(Number(ctx.control('frequency').get()) || 1)));
  return `${f}:${ctx.control('fraction').get()}`;
}

function describe(key) {
  const [f, frac] = key.split(':');
  return `${f}V ${frac === 'full' ? 'full sphere' : frac}`;
}

/** A setting in the form changed (or the form was built): say what the face choice applies to. */
export function domeFormChanged() {
  if (!els || !els.box.isConnected) return;
  const flip = String(ctx.control('flip').get() || '').split(',').filter((x) => x.trim() !== '');
  const forKey = ctx.control('flip_for').get();
  const key = formKey();
  const made = ctx.editing();
  const whole = onePiece(made);
  const part = whole ? made : null;
  if (st.on && !whole) stop();
  els.choose.disabled = !part && !st.on;
  els.choose.title = part ? 'Click faces of the dome in the view to switch each one between solid and open (Shift+click: its whole row)'
    : made ? 'Faces are chosen on the dome made in one piece: set Made as to One piece and Update, choose, then switch back (the choice is kept)'
    : 'Make the dome first, then choose its faces';
  if (st.on && st.info && key !== st.info.key) {
    stop();
    els.note.textContent = `The frequency or fraction changed: Update the dome, then choose its faces again.`;
    return;
  }
  if (flip.length && forKey && forKey !== key) {
    els.note.textContent = `${flip.length} chosen face${flip.length === 1 ? ' was' : 's were'} for ${describe(forKey)} and ${flip.length === 1 ? 'is' : 'are'} not used at ${describe(key)}.`;
  } else if (flip.length) {
    els.note.textContent = `${flip.length} face${flip.length === 1 ? '' : 's'} switched from the Faces setting.`;
  } else if (made && !whole) {
    els.note.textContent = 'Choose faces on the dome made in one piece; the choice carries over to the parts.';
  } else {
    els.note.textContent = part ? '' : 'Make the dome, then Choose faces to switch single faces.';
  }
}

/** Whether `part` (a made dome, or none) is the dome in one piece, as made and as the form now says. */
function onePiece(part) {
  if (!part) return false;
  return (part.recipe?.params?.made_as ?? 'one') === 'one' && (ctx.control('made_as')?.get() ?? 'one') === 'one';
}

// --- choosing ------------------------------------------------------------------------------

async function start() {
  const part = ctx.editing();
  if (!part) { ctx.toast('Make the dome first, then choose its faces', { error: true }); return; }
  if (!onePiece(part)) { ctx.toast('Faces are chosen on the dome made in one piece: set Made as to One piece and Update first', { error: true }); return; }
  st.on = true;
  els.choose.classList.add('on');
  els.choose.textContent = 'Done choosing';
  ctx.showHint('Getting the dome’s faces…');
  ctx.vp.pickEdge({ onMove, onPick });
  try {
    await load(part);
  } catch (err) {
    stop();
    ctx.toast(`Can't choose faces: ${err.message || err}`, { error: true });
    return;
  }
  if (st.on) ctx.showHint('Click a face to switch it between solid and open; Shift+click switches its whole row. Esc or Done choosing when finished.');
}

/** Stop choosing faces (a remake under way still finishes). */
export function stopDomeFaces() {
  if (st.on) stop();
}

function stop() {
  st.on = false;
  st.hover = -1;
  ctx.vp.cancelPickEdge();
  ctx.hideHint();
  clear(hoverMarks);
  clear(stateMarks);
  if (els) {
    els.choose.classList.remove('on');
    els.choose.textContent = 'Choose faces';
  }
  ctx.vp.dirty = true;
}

/** Esc: stop choosing. True when it was choosing. */
export function domeEscape() {
  if (!st.on) return false;
  stop();
  return true;
}

/** The faces of `part` from the engine, placed where the part is. */
async function load(part) {
  const p = (async () => {
    const info = await ctx.engine.run('Dome faces', 'dome_faces', { params: part.recipe.params }, { background: true });
    st.part = part;
    st.info = info;
    st.made = [...info.solid];
    if (!st.busy) st.want = [...info.solid];
    buildMesh();
    drawState();
  })();
  st.loading = p;
  try { await p; } finally { if (st.loading === p) st.loading = null; }
}

/** Where the dome's own coordinates go in the scene: its placement, less its centre. */
function placement(part) {
  const [x, y, z] = part.genCenter || [0, 0, 0];
  return part.mesh.matrix.clone().multiply(new THREE.Matrix4().makeTranslation(-x, -y, -z));
}

function buildMesh() {
  st.mesh?.geometry.dispose();
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(st.info.corners, 3));
  st.mesh = new THREE.Mesh(g, new THREE.MeshBasicMaterial({ side: THREE.DoubleSide, visible: false }));
  st.mesh.matrixAutoUpdate = false;
  const m = placement(st.part);
  st.mesh.matrix.copy(m);
  st.mesh.matrixWorld.copy(m);
}

/** The dome may have been replaced behind our back (undo, redo, Update): follow it. False when
 *  it is gone. */
async function follow() {
  if (st.loading) await st.loading.catch(() => {});
  const cur = ctx.current(st.part);
  if (!cur) { stop(); return false; }
  if (cur !== st.part && !st.busy) {
    ctx.setEditing(cur);
    await load(cur);
  }
  return true;
}

function faceAt(e) {
  if (!st.mesh) return -1;
  ctx.vp.pointerRay(e);
  const hit = ctx.vp.raycaster.intersectObject(st.mesh, false)[0];
  return hit ? hit.faceIndex : -1;
}

function onMove(e) {
  if (!st.on) return;
  if (st.part && ctx.current(st.part) !== st.part && !st.busy && !st.loading) follow();
  const i = faceAt(e);
  if (i === st.hover) return;
  st.hover = i;
  drawHover();
}

async function onPick(e) {
  if (!st.on || !(await follow())) return;
  const i = faceAt(e);
  if (i < 0) return;
  const to = !st.want[i];
  if (e.shiftKey) {
    const row = st.info.rows[i];
    st.info.rows.forEach((r, j) => { if (r === row) st.want[j] = to; });
  } else {
    st.want[i] = to;
  }
  drawState();
  drawHover();
  pump();
}

/** Remake the dome with the faces as clicked; clicks while it runs go into the next remake. */
async function pump() {
  if (st.busy) { st.again = true; return; }
  st.busy = true;
  try {
    do {
      st.again = false;
      const want = [...st.want];
      write(want);
      const before = ctx.editing();
      await ctx.apply();
      const after = ctx.editing();
      if (after && after !== before) {
        st.part = after;
        st.made = want;
        if (st.mesh) {
          const m = placement(after);
          st.mesh.matrix.copy(m);
          st.mesh.matrixWorld.copy(m);
        }
      } else if (!st.again) {
        st.want = [...st.made];   // it failed (the reason was shown): back to what the dome is
      }
      drawState();
      drawHover();
    } while (st.again);
  } finally {
    st.busy = false;
    domeFormChanged();
  }
}

/** Put the faces' states into the form's hidden settings. */
function write(want) {
  const def = ctx.control('faces').get() === 'solid';
  const flip = [];
  want.forEach((s, i) => { if (s !== def) flip.push(i); });
  ctx.control('flip').set(flip.join(','));
  ctx.control('flip_for').set(flip.length ? (st.info?.key || formKey()) : '');
}

/** All solid / All open / Invert: changes the Faces setting (and keeps or clears the switched
 *  faces), and remakes the dome when there is one. */
function setAll(how) {
  const faces = ctx.control('faces');
  if (how === 'invert') {
    faces.set(faces.get() === 'solid' ? 'open' : 'solid');
    if (st.want) st.want = st.want.map((s) => !s);
  } else {
    faces.set(how);
    ctx.control('flip').set('');
    ctx.control('flip_for').set('');
    if (st.want) st.want = st.want.map(() => how === 'solid');
  }
  if (st.on) drawState();
  domeFormChanged();
  if (!ctx.editing()) { ctx.toast(`Faces: ${how === 'invert' ? 'inverted' : `all ${how}`} for the dome when it is made`); return; }
  if (st.on && st.want) { pump(); return; }
  ctx.apply();
}

// --- marks ---------------------------------------------------------------------------------

function clear(group) {
  for (const o of [...group.children]) {
    group.remove(o);
    o.geometry?.dispose();
    o.material?.dispose();
  }
}

function corners(i) {
  const c = st.info.corners, m = st.mesh.matrixWorld;
  return [0, 1, 2].map((k) => new THREE.Vector3(c[9 * i + 3 * k], c[9 * i + 3 * k + 1], c[9 * i + 3 * k + 2]).applyMatrix4(m));
}

function fill(points, color, opacity) {
  const g = new THREE.BufferGeometry().setFromPoints(points);
  const mesh = new THREE.Mesh(g, new THREE.MeshBasicMaterial({ color, transparent: true, opacity, side: THREE.DoubleSide, depthTest: false, depthWrite: false }));
  mesh.renderOrder = 1002;
  return mesh;
}

function outline(points, color) {
  const l = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(points), new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true }));
  l.renderOrder = 1003;
  return l;
}

/** The face under the pointer: outlined, filled in the colour it would become. */
function drawHover() {
  clear(hoverMarks);
  if (st.on && st.hover >= 0 && st.info) {
    const p = corners(st.hover);
    const to = !st.want[st.hover];
    hoverMarks.add(fill(p, to ? COLOR.solid : COLOR.open, 0.28), outline(p, COLOR.hover));
  }
  ctx.vp.dirty = true;
}

/** Faces clicked but not yet in the dome: tinted in the colour they are becoming. */
function drawState() {
  clear(stateMarks);
  if (!st.on || !st.info || !st.want) { ctx.vp.dirty = true; return; }
  const pts = { solid: [], open: [] };
  st.want.forEach((s, i) => {
    if (s === st.made[i]) return;
    pts[s ? 'solid' : 'open'].push(...corners(i));
  });
  for (const [k, list] of Object.entries(pts)) {
    if (list.length) stateMarks.add(fill(list, COLOR[k], 0.45));
  }
  ctx.vp.dirty = true;
}

/** For tests: the choosing state, and where face `i`'s middle is on the screen (null when it
 *  faces away from the camera). */
export function domeProbe() {
  return {
    on: st.on, busy: st.busy, hover: st.hover,
    want: st.want && [...st.want], made: st.made && [...st.made], rows: st.info?.rows,
    screen(i) {
      if (!st.info || !st.mesh) return null;
      const [a, b, c] = corners(i);
      const mid = a.clone().add(b).add(c).multiplyScalar(1 / 3);
      const n = b.clone().sub(a).cross(c.clone().sub(a)).normalize();
      const eye = ctx.vp.camera.position.clone().sub(mid).normalize();
      if (Math.abs(n.dot(eye)) < 0.3) return null;
      return ctx.vp.toScreen(mid);
    },
  };
}
