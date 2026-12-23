// Geodesic domes (docs/geodesic-domes): choosing faces. In the dome's form, Choose faces lights up
// the face under the pointer (drawn on top, so it shows from any side and through open faces); a
// click switches it between solid and open, Shift+click its whole row, and the dome is remade.
// The new state shows at once on the face; clicks made while a remake runs are gathered into the
// next one. The choice is kept in the dome's hidden settings `flip` (the faces that differ from
// the Faces setting) and `flip_for` (the frequency and fraction those face numbers belong to).
// Under the faces block a line says what the dome is (strut letters, hubs, size) and what to
// watch out for; after each make the parts are checked against the plate.
// With bought struts the form also shows the cut list (worked out by the engine as the settings
// change, in mm or inches) and saves it as a text file.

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
 *  undo or redo; null when gone), control(key) (a form control: get/set), values() (the form's
 *  settings), apply() (remake from the form; resolves when done) }. */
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
  const summary = document.createElement('div');
  summary.className = 'dome-summary muted small';
  const warn = document.createElement('div');
  warn.className = 'dome-warn';
  box.append(row, quick, note, summary, warn, cutSection());
  els = { box, choose, note, summary, warn, ...cutEls };
  domeFormChanged();
  return box;
}

// --- the cut list ----------------------------------------------------------------------------

let cutEls = {};
const cut = { timer: 0, seq: 0, list: null, units: localStorage.getItem('dome-cut-units') === 'in' ? 'in' : 'mm' };

function cutSection() {
  const wrap = document.createElement('div');
  wrap.className = 'dome-cut';
  wrap.hidden = true;
  const head = document.createElement('div');
  head.className = 'row';
  const title = document.createElement('strong');
  title.textContent = 'Cut list';
  const unitBtns = ['mm', 'in'].map((u) => {
    const b = button(u, u === 'mm' ? 'Lengths in millimetres' : 'Lengths in inches (to the nearest 1/16)');
    b.addEventListener('click', () => { cut.units = u; localStorage.setItem('dome-cut-units', u); showCut(); });
    return b;
  });
  const save = button('Save cut list…', 'Save the cut list as a text file');
  save.addEventListener('click', saveCut);
  head.append(title, ...unitBtns, save);
  const body = document.createElement('div');
  body.className = 'dome-cut-body';
  wrap.append(head, body);
  cutEls = { cutWrap: wrap, cutBody: body, cutUnits: unitBtns, cutSave: save };
  return wrap;
}

/** A length in the cut list's units. */
function len(mm) {
  if (cut.units === 'mm') return `${mm >= 100 ? Math.round(mm) : mm.toFixed(1)} mm`;
  const sixteenths = Math.round(mm / 25.4 * 16);
  const whole = Math.floor(sixteenths / 16);
  let n = sixteenths % 16, d = 16;
  while (n && n % 2 === 0) { n /= 2; d /= 2; }
  return `${whole ? whole : ''}${whole && n ? ' ' : ''}${n ? `${n}/${d}` : whole ? '' : '0'} in`;
}

const STOCK = { dowel: 'dowel or tube', timber: 'timber', conduit: 'conduit' };

/** What to do to a strut: its ends and holes, in words. */
function strutNotes(r, list) {
  const out = [];
  if (r.flatten) {
    const b = r.bend.map((x) => x.toFixed(1));
    out.push(`flatten ${len(r.flatten)} at each end, drill ⌀${len(r.bolt_hole.dia)} ${len(r.bolt_hole.from_end)} from each end, bend the ends ${b[0] === b[1] ? `${b[0]}°` : `${b[0]}° and ${b[1]}°`} inward`);
  } else {
    out.push('square ends');
  }
  for (const h of r.holes) out.push(`${h.what}: drill ⌀${len(h.dia)} across ${len(h.from_ends[0])} from each end${list.stock === 'conduit' ? '' : ', square to the outside face'}`);
  return out.join('; ');
}

/** The cut list as plain text. */
function cutText(list) {
  const lines = [];
  lines.push(`Geodesic dome ${list.frequency}V ${list.fraction === 'full' ? 'full sphere' : list.fraction}, ${len(list.diameter)} across`);
  lines.push(`Struts: ${STOCK[list.stock]}, ${len(list.width)} ${list.stock === 'timber' ? 'square' : 'diameter'}`);
  lines.push('');
  for (const r of list.rows) lines.push(`Strut ${r.tag}  x ${r.count}  cut to ${len(r.length)}  (hub centre to centre ${len(r.between_hubs)}): ${strutNotes(r, list)}`);
  lines.push(`Total: ${list.rows.reduce((n, r) => n + r.count, 0)} struts, ${len(list.total)} of stock (before saw cuts and waste)`);
  lines.push('');
  lines.push(`Print: ${list.hubs.map((h) => `${h.name} x ${h.count}`).join(', ')}`);
  if (list.panels.length) {
    lines.push('');
    lines.push('Panels to cut from sheet (sides in order round the triangle):');
    for (const pn of list.panels) {
      lines.push(`${pn.name}  x ${pn.count}  ${pn.sides.map(len).join(' / ')}, ${len(pn.thick)} thick, corners cut back ${len(pn.corner_cut)} from the hub point${pn.notes ? `; ${pn.notes}` : ''}`);
    }
  }
  return lines.join('\n');
}

function showCut() {
  if (!cutEls.cutWrap) return;
  for (const b of cutEls.cutUnits) b.classList.toggle('on', b.textContent === cut.units);
  const list = cut.list;
  const body = cutEls.cutBody;
  body.replaceChildren();
  cutEls.cutSave.disabled = !(list && list.rows);
  if (!list) return;
  if (list.error) {
    const p = document.createElement('p');
    p.className = 'muted small error';
    p.textContent = list.error;
    body.append(p);
    return;
  }
  if (list.working) {
    const p = document.createElement('p');
    p.className = 'muted small';
    p.textContent = 'Working out the cut list…';
    body.append(p);
    return;
  }
  if (list.stale) {
    const p = document.createElement('p');
    p.className = 'muted small';
    p.textContent = 'Updating for the new settings…';
    body.append(p);
  }
  const table = document.createElement('table');
  table.className = 'dome-cut-table';
  const tr = (cells, head = false) => {
    const row = document.createElement('tr');
    for (const c of cells) { const td = document.createElement(head ? 'th' : 'td'); td.textContent = c; row.append(td); }
    table.append(row);
  };
  tr(['Strut', 'How many', 'Cut to', 'Ends and holes'], true);
  for (const r of list.rows) tr([r.tag, String(r.count), len(r.length), strutNotes(r, list)]);
  const total = document.createElement('p');
  total.className = 'muted small';
  total.textContent = `${list.rows.reduce((n, r) => n + r.count, 0)} struts, ${len(list.total)} of ${STOCK[list.stock]} in all. Print: ${list.hubs.map((h) => `${h.name} x ${h.count}`).join(', ')}.`;
  body.append(table, total);
  if (list.panels.length) {
    const pt = document.createElement('p');
    pt.className = 'muted small';
    pt.textContent = `Panels from sheet: ${list.panels.map((pn) => `${pn.name} x ${pn.count} (${pn.sides.map(len).join(' / ')})`).join('; ')}. Saved list has the details.`;
    body.append(pt);
  }
}

// --- the summary and warnings ----------------------------------------------------------------

const sum = { timer: 0, seq: 0, info: null, plate: [] };

function scheduleSummary() {
  if (!els?.summary) return;
  if (sum.info) els.summary.classList.add('stale');
  clearTimeout(sum.timer);
  sum.timer = setTimeout(async () => {
    const seq = ++sum.seq;
    let params;
    try { params = ctx.values(); } catch { return; }
    try {
      const info = await ctx.engine.run('Dome summary', 'dome_summary', { params }, { background: true });
      if (seq !== sum.seq) return;
      sum.info = info;
    } catch (err) {
      if (seq !== sum.seq) return;
      sum.info = { error: err.message || String(err) };
    }
    showSummary();
  }, 250);
}

function showSummary() {
  if (!els?.summary) return;
  const info = sum.info;
  els.summary.classList.remove('stale');
  if (!info || info.error) { els.summary.textContent = info?.error ? `Can't make this dome: ${info.error}` : ''; showWarnings(); return; }
  const mm = (x) => `${x >= 100 ? Math.round(x) : x.toFixed(1)} mm`;
  const struts = info.struts.map((s) => `${s.tag} x ${s.count} at ${mm(s.length)}`).join(', ');
  const hubs = info.hubs.map((h) => `${h.count} with ${h.struts}`).join(', ');
  els.summary.textContent = `${info.frequency}V ${info.fraction === 'full' ? 'full sphere' : info.fraction}: ${info.struts.reduce((n, s) => n + s.count, 0)} struts (${struts}; lengths between hub centres), `
    + `${info.hubs.reduce((n, h) => n + h.count, 0)} hubs (${hubs} struts), ${info.faces} faces (${info.solid} solid). ${mm(info.across)} across, ${mm(info.high)} high.`;
  showWarnings();
}

function showWarnings() {
  if (!els?.warn) return;
  const list = [...(sum.info?.warnings || []), ...sum.plate];
  els.warn.replaceChildren(...list.map((w) => { const p = document.createElement('p'); p.className = 'small warn'; p.textContent = `⚠ ${w}`; return p; }));
}

/** The parts the dome was just made as (`made`, on the plate as `plate` {width, depth}): say
 *  which are too big to print, in the form and in a message. */
export function domeMade(made, plate) {
  if (!els?.warn || !made?.length) return;
  const fits = (sx, sy) => (sx <= plate.width + 1e-6 && sy <= plate.depth + 1e-6) || (sx <= plate.depth + 1e-6 && sy <= plate.width + 1e-6);
  const big = made.filter((p) => { const b = p.worldBox(); return !fits(b.max.x - b.min.x, b.max.y - b.min.y); });
  const params = made[0].recipe?.params || {};
  sum.plate = [];
  if (big.length) {
    const preview = (params.made_as ?? 'one') === 'one' && (params.struts ?? 'printed') !== 'printed';
    const b = big[0].worldBox();
    const size = `${Math.round(b.max.x - b.min.x)} x ${Math.round(b.max.y - b.min.y)} mm`;
    sum.plate.push(preview
      ? `This is a full-size preview (${size}), far bigger than the ${plate.width} x ${plate.depth} mm plate: to print, make it as One of each or Every part (the hubs).`
      : big.length === 1
        ? `${big[0].name} is ${size}, bigger than the ${plate.width} x ${plate.depth} mm plate: make the dome smaller, make it in parts, or use a bigger plate.`
        : `${big.length} parts (${big.slice(0, 3).map((p) => p.name).join(', ')}${big.length > 3 ? '…' : ''}) are bigger than the ${plate.width} x ${plate.depth} mm plate, the largest ${size}.`);
  }
  showWarnings();
  const all = [...(sum.info?.warnings || []), ...sum.plate];
  if (all.length) ctx.toast(`Geodesic dome: ${all[0]}${all.length > 1 ? ` (and ${all.length - 1} more in the form)` : ''}`, { error: true });
}

/** Work the cut list out again for the form as it is now (shortly after the last change; the
 *  newest asking wins). */
function scheduleCut() {
  if (!cutEls.cutWrap) return;
  const bought = (ctx.control('struts')?.get() ?? 'printed') !== 'printed';
  cutEls.cutWrap.hidden = !bought;
  if (!bought) { cut.list = null; return; }
  if (!cut.list || !cut.list.rows) cut.list = { working: true };
  else cut.list.stale = true;
  showCut();
  clearTimeout(cut.timer);
  cut.timer = setTimeout(async () => {
    const seq = ++cut.seq;
    let params;
    try { params = ctx.values(); } catch (err) { cut.list = { error: err.message || String(err) }; showCut(); return; }
    try {
      const list = await ctx.engine.run('Cut list', 'dome_cut_list', { params }, { background: true });
      if (seq !== cut.seq) return;
      cut.list = list;
    } catch (err) {
      if (seq !== cut.seq) return;
      cut.list = { error: `No cut list: ${err.message || err}` };
    }
    showCut();
  }, 250);
}

async function saveCut() {
  const list = cut.list;
  if (!list || !list.rows) { ctx.toast('The cut list is still being worked out', { error: true }); return; }
  try {
    const path = await window.host.textSaveDialog(`Geodesic dome ${list.frequency}V cut list.txt`);
    if (!path) return;
    await window.host.writeText(path, `${cutText(list)}\n`);
    ctx.toast(`Cut list saved: ${path}`);
  } catch (err) {
    ctx.toast(`Couldn't save the cut list: ${err.message || err}`, { error: true });
  }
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

/** A setting in the form changed (or the form was built): say what the face choice applies to,
 *  and bring the cut list up to date. */
export function domeFormChanged() {
  if (!els || !els.box.isConnected) return;
  scheduleCut();
  scheduleSummary();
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
