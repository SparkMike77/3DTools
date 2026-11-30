// Inspecting and measuring: fit planes, cylinders, spheres and cones to surfaces you click (and
// what lies between two of them), colour maps of deviation and wall thickness, sections through
// the cutting plane as 2D shapes, and tracing parts from flatbed scans and photos.
// The app hands in what it shares (see setupInspect); the engine does the geometry.
import * as THREE from 'three';

let A;   // the app context
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const fmt = (v, d = 3) => (Math.round(v * 10 ** d) / 10 ** d).toString();
const deg = (r) => THREE.MathUtils.radToDeg(r);

// --- fitting -------------------------------------------------------------------------------------

const FIT_COLORS = [0x36d399, 0xff9f43, 0x54a0ff, 0xf368e0, 0xfeca57, 0x48dbfb, 0xff6b6b, 0x9b8cff];
const fits = { on: false, kind: 'auto', list: [], picked: [], next: 1 };

function v3(a) { return new THREE.Vector3(...a); }

/** The fit as a short line of text. */
function describe(f) {
  const d = f.data;
  const form = `form ${fmt(d.form)} · σ ${fmt(d.rms)}`;
  const dir = (a) => `(${a.map((x) => fmt(x, 2)).join(', ')})`;
  switch (d.kind) {
    case 'plane': return `Plane · flatness ${fmt(d.form)} mm · σ ${fmt(d.rms)} · facing ${dir(d.normal)}`;
    case 'cylinder': return `${d.concave ? 'Hole' : 'Boss'} Ø ${fmt(2 * d.radius)} mm · ${fmt(d.extent[1] - d.extent[0], 2)} long · axis ${dir(d.axis)} · ${form}`;
    case 'sphere': return `${d.concave ? 'Socket' : 'Ball'} Ø ${fmt(2 * d.radius)} mm · centre ${dir(d.center)} · ${form}`;
    case 'cone': return `${d.concave ? 'Countersink' : 'Cone'} ${fmt(2 * d.half_angle, 2)}° included · axis ${dir(d.axis)} · ${form}`;
    default: return d.kind;
  }
}

/** A line along the axis of a cylinder or cone fit, over the length the surface runs. */
function axisLine(d, color) {
  const a = v3(d.axis), base = v3(d.point || d.apex);
  const [t0, t1] = d.extent;
  const pad = 0.1 * (t1 - t0) + 1;
  const g = new THREE.BufferGeometry().setFromPoints([base.clone().addScaledVector(a, t0 - pad), base.clone().addScaledVector(a, t1 + pad)]);
  const line = new THREE.Line(g, new THREE.LineDashedMaterial({ color, dashSize: 1.5, gapSize: 1, depthTest: false, transparent: true }));
  line.computeLineDistances();
  line.renderOrder = 11;
  return line;
}

function overlay(part, faces, color) {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', part.geometry.attributes.position);
  const src = part.geometry.index.array, idx = new Uint32Array(faces.length * 3);
  for (let i = 0; i < faces.length; i++) idx.set(src.subarray(faces[i] * 3, faces[i] * 3 + 3), i * 3);
  g.setIndex(new THREE.BufferAttribute(idx, 1));
  const m = new THREE.Mesh(g, new THREE.MeshBasicMaterial({
    color, transparent: true, opacity: 0.5, side: THREE.DoubleSide, depthWrite: false,
    polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -4,
  }));
  m.raycast = () => {};
  return m;
}

function startFit() {
  if (fits.on) { stopFit(); return; }
  A.stopOthers();
  fits.on = true;
  A.showPickHint('Fit: click surfaces of an object; each becomes a plane, cylinder, sphere or cone. Click two in the list to measure between them. Esc ends.');
  A.vp.pickSurface([], fitPick, { points: true });
  A.refresh();
}

function stopFit() {
  if (!fits.on) return;
  fits.on = false;
  $('#pick-hint').hidden = true;
  A.vp.cancelPickSurface();
  A.refresh();
}

async function fitPick(hit) {
  if (!hit?.part || hit.part.sketch || hit.hit?.faceIndex == null) return;
  const part = hit.part;
  const tol = parseFloat($('#fit-tol').value);
  try {
    const data = await A.engine.run('Fitting', 'fit', { item: part.item(), face: hit.hit.faceIndex, kind: fits.kind, tol: Number.isFinite(tol) && tol > 0 ? tol : null });
    const faces = data.faces;   // the host hands lists of faces over as a Uint32Array
    const color = FIT_COLORS[(fits.next - 1) % FIT_COLORS.length];
    const f = { id: fits.next++, part, data, color, matrix: part.mesh.matrix.clone(), objects: [] };
    const skin = overlay(part, faces, color);
    part.mesh.add(skin);
    f.objects.push([part.mesh, skin]);
    if (data.axis) {
      const line = axisLine(data, color);
      A.vp.scene.add(line);
      f.objects.push([A.vp.scene, line]);
    }
    fits.list.push(f);
    // two surfaces clicked one after the other: what lies between them shows straight away
    fits.picked = [...fits.picked.slice(-1), f];
    A.vp.dirty = true;
  } catch (err) { A.fail(err); }
  refreshFits();
}

function removeFit(f) {
  for (const [parent, o] of f.objects) { parent.remove(o); o.geometry.dispose(); o.material.dispose(); }
  fits.list = fits.list.filter((x) => x !== f);
  fits.picked = fits.picked.filter((x) => x !== f);
  A.vp.dirty = true;
}

function clearFits() {
  for (const f of [...fits.list]) removeFit(f);
  A.vp.hideMeasure();
  refreshFits();
}

/** Toggle a fit in or out of the (at most two) the measurement is between. */
function pickFit(f) {
  if (fits.picked.includes(f)) fits.picked = fits.picked.filter((x) => x !== f);
  else fits.picked = [...fits.picked.slice(-1), f];
  refreshFits();
}

/** The nearest points of two lines (point, unit direction each): [on the first, on the second]. */
function closestOnLines(p1, d1, p2, d2) {
  const r = p1.clone().sub(p2);
  const b = d1.dot(d2), d = d1.dot(r), e = d2.dot(r);
  const den = 1 - b * b;
  const s = den > 1e-12 ? (b * e - d) / den : 0;
  const t = den > 1e-12 ? (e - b * d) / den : e;
  return [p1.clone().addScaledVector(d1, s), p2.clone().addScaledVector(d2, t)];
}

/** What lies between two fits: text, and the two points to draw it between. */
function relation(fa, fb) {
  const a = fa.data, b = fb.data;
  const kindOf = (d) => (d.kind === 'plane' ? 'plane' : d.axis ? 'axis' : 'point');
  const pointOf = (d) => v3(d.center || d.apex || d.centroid);
  const ka = kindOf(a), kb = kindOf(b);
  if (ka === 'plane' && kb === 'plane') {
    const na = v3(a.normal), nb = v3(b.normal);
    const ang = deg(Math.acos(Math.min(1, Math.abs(na.dot(nb)))));
    const pa = v3(a.centroid), pb = v3(b.centroid);
    if (ang < 0.5) {
      const gap = Math.abs(pb.clone().sub(v3(a.point)).dot(na));
      const foot = pb.clone().addScaledVector(na, -pb.clone().sub(v3(a.point)).dot(na));
      return { text: `Parallel planes ${fmt(gap)} mm apart${ang > 0.005 ? ` (${fmt(ang, 2)}° out)` : ''}`, ends: [foot, pb] };
    }
    return { text: `Planes at ${fmt(deg(Math.acos(THREE.MathUtils.clamp(na.dot(nb), -1, 1))), 2)}° (faces turn ${fmt(ang, 2)}° from parallel)`, ends: [pa, pb] };
  }
  if (ka === 'axis' && kb === 'axis') {
    const da = v3(a.axis), db = v3(b.axis);
    const pa = v3(a.point || a.apex), pb = v3(b.point || b.apex);
    const ang = deg(Math.acos(Math.min(1, Math.abs(da.dot(db)))));
    const [ca, cb] = closestOnLines(pa, da, pb, db);
    const d = ca.distanceTo(cb);
    if (ang < 0.5) return { text: `Parallel axes ${fmt(d)} mm apart (centre to centre)${ang > 0.005 ? `, ${fmt(ang, 2)}° out` : ''}`, ends: [ca, cb] };
    return { text: `Axes at ${fmt(ang, 2)}°, ${fmt(d)} mm apart at their closest`, ends: [ca, cb] };
  }
  if ((ka === 'plane') !== (kb === 'plane')) {
    const [pl, other] = ka === 'plane' ? [a, b] : [b, a];
    const n = v3(pl.normal), p0 = v3(pl.point);
    if (kindOf(other) === 'axis') {
      const d = v3(other.axis), q = v3(other.point || other.apex);
      const ang = deg(Math.asin(Math.min(1, Math.abs(d.dot(n)))));
      if (ang < 0.5) {
        const h = q.clone().sub(p0).dot(n);
        return { text: `Axis parallel to the plane, ${fmt(Math.abs(h))} mm from it`, ends: [q.clone().addScaledVector(n, -h), q] };
      }
      const t = p0.clone().sub(q).dot(n) / d.dot(n);
      const meet = q.clone().addScaledVector(d, t);
      return { text: `Axis meets the plane at ${fmt(ang, 2)}° (${fmt(90 - ang, 2)}° from square)`, ends: [meet, q] };
    }
    const q = pointOf(other);
    const h = q.clone().sub(p0).dot(n);
    return { text: `Centre ${fmt(Math.abs(h))} mm from the plane`, ends: [q.clone().addScaledVector(n, -h), q] };
  }
  if (ka === 'axis' || kb === 'axis') {
    const [ax, pt] = ka === 'axis' ? [a, b] : [b, a];
    const d = v3(ax.axis), q0 = v3(ax.point || ax.apex), q = pointOf(pt);
    const foot = q0.clone().addScaledVector(d, q.clone().sub(q0).dot(d));
    return { text: `Centre ${fmt(foot.distanceTo(q))} mm from the axis`, ends: [foot, q] };
  }
  const pa = pointOf(a), pb = pointOf(b);
  return { text: `Centres ${fmt(pa.distanceTo(pb))} mm apart`, ends: [pa, pb] };
}

function refreshFits() {
  // fits of objects moved or gone no longer say where things are
  for (const f of [...fits.list]) if (!A.inScene(f.part) || !f.part.mesh.matrix.equals(f.matrix)) removeFit(f);
  const ul = $('#fit-list');
  ul.replaceChildren(...fits.list.map((f) => {
    const li = document.createElement('li');
    li.className = fits.picked.includes(f) ? 'on' : '';
    const sw = document.createElement('span');
    sw.className = 'swatch';
    sw.style.background = `#${f.color.toString(16).padStart(6, '0')}`;
    const t = document.createElement('span');
    t.textContent = `${f.id}. ${describe(f)}`;
    t.title = `${f.part.name}: ${describe(f)}\nClick to measure from or to this.`;
    const x = document.createElement('button');
    x.textContent = '✕';
    x.title = 'Remove';
    x.addEventListener('click', (e) => { e.stopPropagation(); removeFit(f); refreshFits(); });
    li.append(sw, t, x);
    li.addEventListener('click', () => pickFit(f));
    return li;
  }));
  $('#fit-clear').hidden = !fits.list.length;
  const rel = $('#fit-relation');
  if (fits.picked.length === 2) {
    const r = relation(...fits.picked);
    rel.textContent = `${fits.picked[0].id} → ${fits.picked[1].id}: ${r.text}`;
    A.vp.showMeasure(r.ends[0], r.ends[1], r.text);
  } else {
    rel.textContent = fits.list.length ? 'Click two in the list to measure between them.' : '';
    if (!A.measuring()) A.vp.hideMeasure();
  }
  $('#fit-start').classList.toggle('on', fits.on);
  $('#fit-start').textContent = fits.on ? 'Stop fitting' : 'Click surfaces…';
  for (const b of $$('#fit-kind button')) b.classList.toggle('on', b.dataset.fit === fits.kind);
}

// --- colour maps ------------------------------------------------------------------------------------

const maps = { part: null, kind: null };

function decode(b64) {
  return new Float32Array(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)).buffer);
}

/** Paint per-vertex values on a part with `color(value) -> [r, g, b]`. */
function paint(part, values, color) {
  clearMap();
  const n = part.geometry.attributes.position.count;
  const cols = new Float32Array(n * 3);
  for (let i = 0; i < n; i++) cols.set(color(values[i]), i * 3);
  part.geometry.setAttribute('color', new THREE.BufferAttribute(cols, 3));
  const m = part.material;
  maps.saved = { color: m.color.getHex(), flat: m.flatShading };
  m.vertexColors = true;
  m.color.setHex(0xffffff);
  m.needsUpdate = true;
  maps.part = part;
  A.vp.dirty = true;
}

function clearMap() {
  const p = maps.part;
  if (!p) return;
  p.geometry.deleteAttribute('color');
  p.material.vertexColors = false;
  p.material.color.setHex(maps.saved.color);
  p.material.needsUpdate = true;
  maps.part = null;
  maps.kind = null;
  $('#map-legend').hidden = true;
  $('#map-report').textContent = '';
  A.vp.dirty = true;
}

const lerp3 = (a, b, t) => a.map((x, i) => x + (b[i] - x) * t);
/** Blue (inside) through green (on) to red (outside), for -1..1. */
function diverging(t) {
  t = Math.max(-1, Math.min(1, t));
  const blue = [0.2, 0.4, 1], green = [0.3, 0.85, 0.4], red = [1, 0.25, 0.2];
  return t < 0 ? lerp3(green, blue, -t) : lerp3(green, red, t);
}

function legend(stops, labels) {
  $('#map-legend').hidden = false;
  $('#map-bar').style.background = `linear-gradient(to right, ${stops.join(', ')})`;
  $('#map-lo').textContent = labels[0];
  $('#map-mid').textContent = labels[1];
  $('#map-hi').textContent = labels[2];
}

async function deviationMap() {
  const sel = A.selection().filter((p) => !p.sketch);
  if (sel.length !== 2) { A.toast('Select two objects: the one to colour first, then the one to compare it with', { error: true }); return; }
  const [part, ref] = sel;
  try {
    const r = await A.engine.run(`Comparing ${part.name} with ${ref.name}`, 'deviation', { item: part.item(), reference: ref.item() });
    const per = decode(r.per_vertex);
    const range = Math.max(Math.abs(r.max_out), Math.abs(r.max_in), 1e-6);
    paint(part, per, (d) => diverging(d / range));
    maps.kind = 'deviation';
    legend(['#3366ff', '#4dd966', '#ff4033'], [`−${fmt(range)} inside`, '0', `+${fmt(range)} outside`]);
    const vol = r.reference_volume ? (100 * (r.volume - r.reference_volume) / Math.abs(r.reference_volume)) : 0;
    $('#map-report').textContent = `${part.name} against ${ref.name}: furthest out +${fmt(r.max_out)} mm, furthest in ${fmt(r.max_in)} mm, `
      + `RMS ${fmt(r.rms)} mm, largest gap either way ${fmt(r.hausdorff)} mm; volume ${vol >= 0 ? '+' : ''}${fmt(vol, 2)}%.`;
  } catch (err) { A.fail(err); }
}

async function thicknessMap() {
  const sel = A.selection().filter((p) => !p.sketch);
  if (sel.length !== 1) { A.toast('Select one object', { error: true }); return; }
  const [part] = sel;
  const thin = Math.max(0.05, parseFloat($('#thin-below').value) || 1.2);
  try {
    const r = await A.engine.run(`Measuring the walls of ${part.name}`, 'thickness', { item: part.item() });
    const per = decode(r.per_vertex);
    let under = 0, found = 0;
    for (const t of per) if (t >= 0) { found += 1; if (t < thin) under += 1; }
    const red = [1, 0.25, 0.2], yellow = [1, 0.85, 0.25], green = [0.3, 0.85, 0.4], blue = [0.25, 0.5, 1];
    paint(part, per, (t) => {
      if (t < 0) return [0.55, 0.55, 0.58];
      if (t < thin) return red;
      const u = (t - thin) / (2 * thin);
      return u < 0.5 ? lerp3(yellow, green, u * 2) : lerp3(green, blue, Math.min(1, (u - 0.5) * 2));
    });
    maps.kind = 'thickness';
    legend(['#ff4033 0%', '#ff4033 20%', '#ffd940 20%', '#4dd966 55%', '#4080ff'], [`< ${fmt(thin, 2)} mm`, `${fmt(2 * thin, 2)}`, `≥ ${fmt(3 * thin, 2)} mm`]);
    $('#map-report').textContent = r.min == null ? 'No wall found (is the mesh closed?).'
      : `Thinnest ${fmt(r.min)} mm, typical ${fmt(r.median, 2)} mm; ${fmt(100 * under / Math.max(found, 1), 1)}% of the surface is under ${fmt(thin, 2)} mm.`;
  } catch (err) { A.fail(err); }
}

// --- clean to CAD shapes ---------------------------------------------------------------------------

function cadReport(name, rep) {
  const kinds = Object.entries(rep.kinds).map(([k, n]) => `${n} ${k}${n > 1 ? 's' : ''}`).join(', ');
  const dev = rep.deviation ? `; moved at most ${fmt(rep.deviation.hausdorff)} mm (RMS ${fmt(rep.deviation.rms)})` : '';
  return `${name}: ${kinds} (${fmt(100 * rep.coverage, 1)}% of the surface, tolerance ${fmt(rep.tol)} mm); `
    + `${rep.before.toLocaleString()} → ${rep.after.toLocaleString()} triangles${dev}`;
}

async function cadClean() {
  const parts = A.selection().filter((p) => !p.sketch);
  if (!parts.length) return;
  const tol = parseFloat($('#cad-tol').value);
  await A.editOp(async () => {
    const removed = [], added = [], notes = [];
    for (const p of parts) {
      const r = await A.engine.run(`Cleaning ${p.name} to CAD shapes`, 'cad_clean', { id: p.pyId, tol: Number.isFinite(tol) && tol > 0 ? tol : 0, reduce: $('#cad-reduce').checked });
      removed.push(p);
      added.push(A.localResult(p, r));
      notes.push(cadReport(p.name, r.report));
    }
    A.doCmd(A.replaceCmd(parts.length === 1 ? `Clean ${parts[0].name} to CAD shapes` : 'Clean to CAD shapes', removed, added));
    A.toast(notes.join(' · '), { ms: 15000 });
  });
}

// --- sections -----------------------------------------------------------------------------------

/** Closed loops (outlines with their holes) as the app's 2D shapes. */
function loopShapes(loops) {
  const shapes = [];
  const at = new Map();
  loops.forEach((lp, i) => {
    if (lp.closed && lp.parent == null && lp.polyline.length >= 3) { at.set(i, shapes.length); shapes.push([lp.polyline, []]); }
  });
  loops.forEach((lp) => {
    if (lp.closed && lp.parent != null && at.has(lp.parent) && lp.polyline.length >= 3) shapes[at.get(lp.parent)][1].push(lp.polyline);
  });
  return shapes;
}

function elementSummary(loops) {
  const els = loops.flatMap((lp) => lp.elements);
  const circles = els.filter((e) => e.type === 'circle'), arcs = els.filter((e) => e.type === 'arc'), lines = els.filter((e) => e.type === 'line');
  const parts = [];
  if (circles.length) parts.push(`${circles.length} circle${circles.length > 1 ? 's' : ''} (Ø ${circles.slice(0, 6).map((c) => fmt(2 * c.radius, 2)).join(', ')}${circles.length > 6 ? '…' : ''})`);
  if (arcs.length) parts.push(`${arcs.length} arc${arcs.length > 1 ? 's' : ''} (R ${[...new Set(arcs.map((a) => fmt(a.radius, 2)))].slice(0, 6).join(', ')})`);
  if (lines.length) parts.push(`${lines.length} straight edge${lines.length > 1 ? 's' : ''}`);
  return parts.join(', ');
}

async function sectionToSketch() {
  const parts = A.selection().filter((p) => !p.sketch);
  if (!parts.length || !A.vp.cutPlane) return;
  const { point, normal } = A.vp.getCutPlane();
  await A.editOp(async () => {
    const s = await A.engine.run('Sectioning', 'section', { items: parts.map((p) => p.item()), point: point.toArray(), normal: normal.toArray() });
    const shapes = loopShapes(s.loops);
    if (!shapes.length) throw new Error('The plane does not cut through a closed outline');
    const clean = await A.engine.run('Tidying the outline', 'shapes2d', { op: 'union', a: shapes, b: [[]] });
    const part = A.sketchPart(clean, `${parts[0].name} section`);
    A.placeOnPlate([part]);
    A.doCmd(A.replaceCmd('Section to 2D shape', [], [part]));
    const perim = s.loops.filter((lp) => lp.closed).reduce((t, lp) => t + lp.length, 0);
    A.toast(`Section: ${elementSummary(s.loops) || 'no lines or arcs'}; ${fmt(perim, 2)} mm round. Added as a 2D shape you can extrude or revolve.`, { ms: 12000 });
  });
}

// --- tracing pictures ------------------------------------------------------------------------------

const SHEETS = { a4: [210, 297], letter: [215.9, 279.4], a5: [148, 210], custom: null };
const tr = { path: null, info: null, img: null, mode: 'dpi', clicks: [], result: null, squared: null, dark: 'auto', replace: null };

/** Open the tracing dialog, on `path` if given; with `replace` (a picture plate already in the
 * scene) the traced shape takes its place. */
async function showTrace(path = null, replace = null) {
  $('#trace-dialog').hidden = false;
  tr.replace = replace;
  refreshTraceTarget();
  if (path && path !== tr.path) await chooseTracePicture(path);
  else if (!tr.path) await chooseTracePicture();
  drawTrace();
}

function refreshTraceTarget() {
  const r = tr.replace && A.inScene(tr.replace) ? tr.replace : null;
  $('#tr-keep-row').hidden = !r;
  $('#tr-add').textContent = r && !$('#tr-keep').checked ? `Replace ${r.name} with it` : 'Add as 2D shape';
}

function hideTrace() { $('#trace-dialog').hidden = true; }

async function chooseTracePicture(path) {
  const picked = !path;
  path = path || await A.host.openImageDialog();
  if (!path) return;
  if (picked && tr.replace && path !== tr.replace.recipe?.path) { tr.replace = null; refreshTraceTarget(); }
  try {
    const info = await A.engine.run('Reading the picture', 'picture_info', { path });
    Object.assign(tr, { path, info, clicks: [], result: null, squared: null });
    tr.img = await loadImage(info.preview);
    $('#tr-name').textContent = `${info.name}: ${info.width} × ${info.height} px${info.dpi ? `, scanned at ${fmt(info.dpi, 0)} DPI` : ''}`;
    if (info.dpi) $('#tr-dpi').value = fmt(info.dpi, 1);
    setTraceMode(info.dpi ? 'dpi' : tr.mode === 'dpi' ? 'sheet' : tr.mode);
  } catch (err) { A.fail(err); }
}

function loadImage(url) {
  return new Promise((resolve, reject) => {
    const i = new Image();
    i.onload = () => resolve(i);
    i.onerror = reject;
    i.src = url;
  });
}

function setTraceMode(mode) {
  tr.mode = mode;
  tr.clicks = [];
  tr.result = null;
  tr.squared = null;
  for (const b of $$('#tr-mode button')) b.classList.toggle('on', b.dataset.trmode === mode);
  for (const el of $$('[data-trfor]')) el.hidden = el.dataset.trfor !== mode;
  refreshTraceHint();
  drawTrace();
}

function refreshTraceHint() {
  const need = { dpi: 0, points: 2, sheet: 4 }[tr.mode];
  const left = need - tr.clicks.length;
  $('#tr-hint').textContent = tr.mode === 'dpi'
    ? (tr.info?.dpi ? 'A flatbed scan is measured from the resolution it was saved at.' : 'This file does not say what resolution it was scanned at: type it in, or use two points or a sheet.')
    : left > 0 ? `Click ${left} more ${tr.mode === 'points' ? 'point' : 'corner'}${left > 1 ? 's' : ''} on the picture${tr.mode === 'sheet' ? ' (the sheet the part lies on)' : ' a known distance apart'}.`
      : tr.mode === 'points' ? 'Type the distance between the two points.' : 'Squared up from the sheet: type its size if it is not A4.';
}

/** The picture's canvas: the photo (or the squared-up sheet once traced), points, outlines. */
function drawTrace() {
  const cv = $('#tr-canvas');
  const ctx = cv.getContext('2d');
  const img = tr.squared || tr.img;
  if (!img) { ctx.clearRect(0, 0, cv.width, cv.height); return; }
  const w = cv.clientWidth || 420;
  cv.width = w;
  cv.height = Math.round(w * img.naturalHeight / img.naturalWidth);
  ctx.drawImage(img, 0, 0, cv.width, cv.height);
  const s = cv.width / tr.info.width;   // traced pixels -> canvas
  if (!tr.squared) {
    ctx.fillStyle = '#ffcc00';
    ctx.strokeStyle = '#ffcc00';
    ctx.lineWidth = 2;
    tr.clicks.forEach(([x, y], i) => { ctx.beginPath(); ctx.arc(x * s, y * s, 4, 0, Math.PI * 2); ctx.fill(); ctx.fillText(String(i + 1), x * s + 6, y * s - 6); });
    if (tr.clicks.length > 1) {
      ctx.beginPath();
      tr.clicks.forEach(([x, y], i) => (i ? ctx.lineTo(x * s, y * s) : ctx.moveTo(x * s, y * s)));
      if (tr.mode === 'sheet' && tr.clicks.length === 4) ctx.closePath();
      ctx.stroke();
    }
  }
  if (tr.result) {
    const r = tr.result;
    const k = cv.width / r.width;   // mm -> canvas, y down
    ctx.lineWidth = 2;
    for (const o of visibleOutlines()) {
      ctx.strokeStyle = o.parent == null ? '#36d399' : '#ff9f43';
      ctx.beginPath();
      o.polyline.forEach(([x, y], i) => (i ? ctx.lineTo(x * k, (r.height - y) * k) : ctx.moveTo(x * k, (r.height - y) * k)));
      ctx.closePath();
      ctx.stroke();
    }
  }
}

/** Outlines kept: dust is dropped by the engine; ones touching the picture's edge (the scanner
 * lid, a shadow) are left out when asked. */
function visibleOutlines() {
  const r = tr.result;
  if (!r) return [];
  if (!$('#tr-edge').checked) return r.outlines;
  const margin = Math.max(r.width, r.height) * 0.002;
  const touching = (o) => o.polyline.some(([x, y]) => x < margin || y < margin || x > r.width - margin || y > r.height - margin);
  const drop = new Set(r.outlines.map((o, i) => (o.parent == null && touching(o) ? i : -1)).filter((i) => i >= 0));
  return r.outlines.filter((o, i) => !drop.has(i) && !(o.parent != null && drop.has(o.parent)));
}

function orderCorners(pts) {
  // round the middle, starting top left (image y points down)
  const c = pts.reduce((a, p) => [a[0] + p[0] / 4, a[1] + p[1] / 4], [0, 0]);
  const sorted = [...pts].sort((a, b) => Math.atan2(a[1] - c[1], a[0] - c[0]) - Math.atan2(b[1] - c[1], b[0] - c[0]));
  const start = sorted.reduce((best, p, i) => (p[0] + p[1] < sorted[best][0] + sorted[best][1] ? i : best), 0);
  return [0, 1, 2, 3].map((i) => sorted[(start + i) % 4]);
}

function traceScale() {
  if (tr.mode === 'dpi') {
    const dpi = parseFloat($('#tr-dpi').value);
    if (!(dpi > 0)) throw new Error('Type the resolution the picture was scanned at');
    // the engine may have traced a smaller copy: DPI applies to the file's own pixels
    return { mm_per_px: 25.4 / dpi * (tr.info.file_width ?? tr.info.width) / tr.info.width };
  }
  if (tr.mode === 'points') {
    if (tr.clicks.length < 2) throw new Error('Click two points a known distance apart');
    const d = parseFloat($('#tr-dist').value);
    if (!(d > 0)) throw new Error('Type the distance between the two points');
    const [[x0, y0], [x1, y1]] = tr.clicks;
    return { mm_per_px: d / Math.hypot(x1 - x0, y1 - y0) };
  }
  if (tr.clicks.length < 4) throw new Error('Click the four corners of the sheet');
  const corners = orderCorners(tr.clicks);
  let w = parseFloat($('#tr-sheet-w').value), h = parseFloat($('#tr-sheet-h').value);
  if (!(w > 0 && h > 0)) throw new Error('Type the size of the sheet');
  // match the sheet's long side to the long side clicked
  const len = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  const across = len(corners[0], corners[1]) + len(corners[3], corners[2]);
  const down = len(corners[0], corners[3]) + len(corners[1], corners[2]);
  if ((across > down) !== (w > h)) [w, h] = [h, w];
  return { corners, width: w, height: h };
}

async function runTrace() {
  if (!tr.path) return;
  try {
    const auto = $('#tr-auto').checked;
    const r = await A.engine.run('Tracing', 'trace_picture', {
      path: tr.path, scale: traceScale(),
      threshold: auto ? null : Number($('#tr-threshold').value) / 100,
      dark_part: tr.dark === 'auto' ? null : tr.dark === 'dark',
      blur: parseFloat($('#tr-blur').value) || 0, tol: parseFloat($('#tr-tol').value) || 0.1,
      min_size: parseFloat($('#tr-min').value) || 1,
    });
    tr.result = r;
    tr.squared = r.squared ? await loadImage(r.squared) : null;
    if (auto) $('#tr-threshold').value = Math.round(r.threshold * 100);
    $('#tr-threshold-label').textContent = `${$('#tr-threshold').value}%${auto ? ' (auto)' : ''}`;
    refreshTraceResult();
  } catch (err) { A.fail(err); }
  drawTrace();
}

function refreshTraceResult() {
  const r = tr.result;
  const out = visibleOutlines();
  const outer = out.filter((o) => o.parent == null);
  $('#tr-add').disabled = !outer.length;
  if (!r) { $('#tr-result').textContent = ''; return; }
  if (!outer.length) { $('#tr-result').textContent = 'Nothing traced: try the other part shade, or a different threshold.'; return; }
  const box = outer.reduce((b, o) => o.polyline.reduce((bb, [x, y]) => [Math.min(bb[0], x), Math.min(bb[1], y), Math.max(bb[2], x), Math.max(bb[3], y)], b), [Infinity, Infinity, -Infinity, -Infinity]);
  $('#tr-result').textContent = `${outer.length} outline${outer.length > 1 ? 's' : ''}, ${out.length - outer.length} hole${out.length - outer.length === 1 ? '' : 's'}; `
    + `${fmt(box[2] - box[0], 2)} × ${fmt(box[3] - box[1], 2)} mm. ${elementSummary(out.map((o) => ({ ...o, closed: true })))}.`;
}

async function addTrace() {
  const out = visibleOutlines();
  // holes name their outline by its place among all outlines; here among those kept
  const index = new Map(tr.result.outlines.map((o, i) => [i, out.indexOf(o)]));
  const shapes = loopShapes(out.map((o) => ({ ...o, closed: true, parent: o.parent == null ? null : index.get(o.parent) })));
  if (!shapes.length) return;
  const target = tr.replace && A.inScene(tr.replace) ? tr.replace : null;
  const keep = !target || $('#tr-keep').checked;
  await A.editOp(async () => {
    let clean = await A.engine.run('Tidying the outline', 'shapes2d', { op: 'union', a: shapes, b: [[]] });
    let part;
    if (target) {
      // in the picture's place: centred where the plate is (beside it when the plate is kept)
      const box = target.worldBox();
      const at = box.getCenter(new THREE.Vector3());
      let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
      for (const [o] of clean) for (const [x, y] of o) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
      const dx = at.x - (x0 + x1) / 2 + (keep ? (box.max.x - box.min.x) / 2 + (x1 - x0) / 2 + 5 : 0), dy = at.y - (y0 + y1) / 2;
      const move = (ring) => ring.map(([x, y]) => [x + dx, y + dy]);
      clean = clean.map(([o, holes]) => [move(o), holes.map(move)]);
      part = A.sketchPart(clean, `${tr.info.name} traced`);
    } else {
      part = A.sketchPart(clean, tr.info.name);
      A.placeOnPlate([part]);
    }
    A.doCmd(A.replaceCmd(`Trace ${tr.info.name}`, keep ? [] : [target], [part]));
    A.toast(`${keep ? 'Added' : 'Replaced the picture with'} the traced outline of ${tr.info.name}, at its real size: extrude it, or use it as a pocket.`);
    if (!keep) { tr.replace = null; refreshTraceTarget(); }
  });
}

function traceClick(e) {
  if (!tr.img || tr.squared) return;
  const need = { dpi: 0, points: 2, sheet: 4 }[tr.mode];
  if (!need) return;
  const cv = $('#tr-canvas');
  const r = cv.getBoundingClientRect();
  const s = tr.info.width / cv.width;
  const p = [(e.clientX - r.left) * s * (cv.width / r.width), (e.clientY - r.top) * s * (cv.height / r.height)];
  if (tr.clicks.length >= need) tr.clicks = [];
  tr.clicks.push(p);
  tr.result = null;
  refreshTraceHint();
  refreshTraceResult();
  drawTrace();
}

// --- head scans -------------------------------------------------------------------------------------

async function headRound() {
  const part = A.headPart();
  if (!part) return;
  const h = parseFloat($('#hd-round-at').value);
  try {
    const r = await A.engine.run('Measuring round the head', 'head_section', { item: part.item(), height: h });
    $('#hd-round').textContent = `At ${fmt(h, 1)} mm up: ${fmt(r.circumference, 1)} mm round, ${fmt(r.breadth, 1)} wide (X), ${fmt(r.length, 1)} long (Y).`;
  } catch (err) { A.fail(err); }
}

// --- wiring --------------------------------------------------------------------------------------------

export const inspectActions = {
  'fit-start': () => startFit(),
  'fit-clear': () => clearFits(),
  deviation: () => deviationMap(),
  thickness: () => thicknessMap(),
  'map-clear': () => clearMap(),
  'cad-clean': () => cadClean(),
  'cut-section': () => sectionToSketch(),
  'trace-dialog': () => { $('#sketch-menu').hidden = true; showTrace(); },
  'trace-choose': () => chooseTracePicture(),
  'trace-run': () => runTrace(),
  'trace-add': () => addTrace(),
  'head-round': () => headRound(),
};

/** Esc while fitting ends it; returns whether it did. */
export function inspectEscape() {
  if (fits.on) { stopFit(); return true; }
  if (!$('#trace-dialog').hidden) { hideTrace(); return true; }
  return false;
}

export function stopFitting() { stopFit(); }

export function refreshInspect() {
  if (maps.part && !A.inScene(maps.part)) { maps.part = null; $('#map-legend').hidden = true; $('#map-report').textContent = ''; }
  refreshFits();
  const sel = A.selection().filter((p) => !p.sketch);
  $('#deviation-btn').disabled ||= sel.length !== 2;
  $('#thickness-btn').disabled ||= sel.length !== 1;
  $('#map-clear').hidden = !maps.part;
}

export function setupInspect(ctx) {
  A = ctx;
  for (const b of $$('#fit-kind button')) b.addEventListener('click', () => { fits.kind = b.dataset.fit; refreshFits(); });
  for (const b of $$('#tr-mode button')) b.addEventListener('click', () => setTraceMode(b.dataset.trmode));
  for (const b of $$('#tr-dark button')) {
    b.addEventListener('click', () => {
      tr.dark = b.dataset.trdark;
      for (const x of $$('#tr-dark button')) x.classList.toggle('on', x === b);
    });
  }
  $('#tr-sheet').addEventListener('change', () => {
    const s = SHEETS[$('#tr-sheet').value];
    if (s) { $('#tr-sheet-w').value = s[0]; $('#tr-sheet-h').value = s[1]; }
  });
  $('#tr-threshold').addEventListener('input', () => { $('#tr-auto').checked = false; $('#tr-threshold-label').textContent = `${$('#tr-threshold').value}%`; });
  $('#tr-edge').addEventListener('change', () => { refreshTraceResult(); drawTrace(); });
  $('#tr-keep').addEventListener('change', refreshTraceTarget);
  $('#tr-canvas').addEventListener('click', traceClick);
  $('#trace-close').addEventListener('click', hideTrace);
  for (const el of $$('#trace-dialog input, #trace-dialog select, #inspect-section input, #hd-round-at, #cad-tol')) {
    el.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') hideTrace();
      if (e.key === 'Enter' && el.closest('#trace-dialog')) runTrace();
      e.stopPropagation();
    });
  }
  new ResizeObserver(() => drawTrace()).observe($('#tr-canvas'));
}

/** For the debug hook. */
export { showTrace };

export const inspectState = { fits, maps, tr, showTrace, chooseTracePicture, setTraceMode, runTrace, addTrace, fitPick, relation, deviationMap, thicknessMap, cadClean, sectionToSketch };
