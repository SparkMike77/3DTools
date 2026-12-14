// The pose editor (docs/custom-poses): the figure's bare body posed live here while you drag its
// handles, the dressed figure remade by the engine when you let go.
//
// The engine sends the rig (`figure_rig`): the skeleton, each joint's own transform in the pose
// and in the animation moment it starts from, and the reshaped body skinned to it. Posing here is
// the engine's posing repeated: each joint's world transform is its parent's (or its base) times
// its own translation, rotation and scale; each vertex moves with its joints as they moved from
// rest. Handles: a hand or foot drags its arm or leg after it (two bones, bending in the plane its
// elbow or knee handle sets), the head looks at its handle (neck and head share the turn), the
// pelvis moves the body (the feet stay where they are while pinned).
//
// What comes out is a pose file (`3dtools-pose`, version 1): the moment it starts from, the
// joints turned from it (fingers never: the hands take their own two poses) and the pelvis.
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';

const host = window.host;
const FINGERS = /^(thumb|index|middle|ring|pinky)_/;

let ui = null;        // the dialog, built once
let st = null;        // the rig and its pose while the editor is open
let callbacks = null; // { values(), setPose(text), rig(values) }

// --- the rig -----------------------------------------------------------------------------------

function b64(s) {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out.buffer;
}

function readRig(r) {
  const n = r.names.length;
  const tr = (l) => l.map(({ t, q, s }) => ({ t: new THREE.Vector3(...t), q: new THREE.Quaternion(...q).normalize(), s: new THREE.Vector3(...s) }));
  const rig = {
    names: r.names,
    index: new Map(r.names.map((x, i) => [x, i])),
    parent: r.parent.map((p) => (p === null || p === undefined ? -1 : p)),
    base: r.base.map((m) => new THREE.Matrix4().fromArray(m)),
    restInv: r.rest.map((m) => new THREE.Matrix4().fromArray(m).invert()),
    restRot: r.rest.map((m) => { const q = new THREE.Quaternion(); new THREE.Matrix4().fromArray(m).decompose(new THREE.Vector3(), q, new THREE.Vector3()); return q; }),
    local: tr(r.local),
    from: tr(r.from_local),
    fromMoment: r.from,
    // a standing figure's own pose (what Reset goes back to; otherwise the pose it starts from)
    standing: r.standing || null,
    start: r.standing ? tr(r.local) : null,
    pelvisScale: r.pelvis_scale,
    positions: new Float32Array(b64(r.positions)),
    tris: new Uint32Array(b64(r.tris)),
    skinJ: new Uint16Array(b64(r.skin_joints)),
    skinW: new Float32Array(b64(r.skin_weights)),
    world: Array.from({ length: n }, () => new THREE.Matrix4()),
  };
  // parents before children
  const order = [], seen = new Set();
  const visit = (j, depth = 0) => {
    if (seen.has(j) || depth > 256) return;
    if (rig.parent[j] >= 0) visit(rig.parent[j], depth + 1);
    seen.add(j);
    order.push(j);
  };
  for (let j = 0; j < n; j++) visit(j);
  rig.order = order;
  // the mirror image of each joint: left and right swapped, the middle its own
  rig.mirror = r.names.map((x) => {
    const m = /_(l|r)$/.exec(x);
    if (!m) return rig.index.get(x);
    const other = x.slice(0, -1) + (m[1] === 'l' ? 'r' : 'l');
    return rig.index.has(other) ? rig.index.get(other) : rig.index.get(x);
  });
  return rig;
}

const tmpM = new THREE.Matrix4();
function fk(rig) {
  for (const j of rig.order) {
    const { t, q, s } = rig.local[j];
    tmpM.compose(t, q, s);
    const p = rig.parent[j];
    rig.world[j].multiplyMatrices(p >= 0 ? rig.world[p] : rig.base[j], tmpM);
  }
}

const J = (name) => st.rig.index.get(name);
const has = (...names) => names.every((n) => st.rig.index.has(n));
function posOf(j) { return new THREE.Vector3().setFromMatrixPosition(st.rig.world[j]); }
function rotOf(m) { const q = new THREE.Quaternion(); m.decompose(new THREE.Vector3(), q, new THREE.Vector3()); return q; }
function worldRot(j) { return rotOf(st.rig.world[j]); }
function parentRot(j) { const p = st.rig.parent[j]; return rotOf(p >= 0 ? st.rig.world[p] : st.rig.base[j]); }

/** Give joint `j` the world rotation `q` (its parent as it is now), and pose again. */
function setWorldRot(j, q) {
  st.rig.local[j].q.copy(parentRot(j).invert().multiply(q)).normalize();
  fk(st.rig);
}

/** Turn joint `j` by `delta` in the world (about itself). */
function turnWorld(j, delta) { setWorldRot(j, delta.clone().multiply(worldRot(j))); }

/** The rotation taking the frame (x, toward y) to the frame (x2, toward y2). */
function frameTurn(x, y, x2, y2) {
  const basis = (a, b) => {
    const e1 = a.clone().normalize();
    const e2 = b.clone().addScaledVector(e1, -b.dot(e1)).normalize();
    const e3 = new THREE.Vector3().crossVectors(e1, e2);
    return new THREE.Quaternion().setFromRotationMatrix(new THREE.Matrix4().makeBasis(e1, e2, e3));
  };
  return basis(x2, y2).multiply(basis(x, y).invert());
}

/** Bend the chain a -> b -> c so c reaches `target`, b toward `pole`. */
function twoBone(a, b, c, target, pole) {
  const A = posOf(a), B = posOf(b), C = posOf(c);
  const la = B.distanceTo(A), lb = C.distanceTo(B);
  const toT = target.clone().sub(A);
  const d = THREE.MathUtils.clamp(toT.length(), Math.abs(la - lb) + 1e-4, la + lb - 1e-4);
  const dir = toT.lengthSq() > 1e-12 ? toT.normalize() : C.clone().sub(A).normalize();
  // which way the joint bends: toward the pole, off the line
  let side = pole.clone().sub(A);
  side.addScaledVector(dir, -side.dot(dir));
  if (side.lengthSq() < 1e-10) { side = B.clone().sub(A); side.addScaledVector(dir, -side.dot(dir)); }
  if (side.lengthSq() < 1e-10) side = new THREE.Vector3(0, 0, 1).addScaledVector(dir, -dir.z);
  side.normalize();
  const cosA = THREE.MathUtils.clamp((la * la + d * d - lb * lb) / (2 * la * d), -1, 1);
  const B2 = A.clone().addScaledVector(dir, la * cosA).addScaledVector(side, la * Math.sqrt(1 - cosA * cosA));
  const C2 = A.clone().addScaledVector(dir, d);
  // the upper bone: its direction, and the plane it bends in (where the lower bone lies), moved over
  const upper = B.clone().sub(A), lower = C.clone().sub(B);
  // (the way the lower bone bends off the upper one; straight, the way it is to bend)
  let bendNow = lower.clone().addScaledVector(upper, -lower.dot(upper) / upper.lengthSq());
  if (bendNow.lengthSq() < 1e-10 * lower.lengthSq()) bendNow = side.clone().negate();
  const upper2 = B2.clone().sub(A), lower2 = C2.clone().sub(B2);
  turnWorld(a, frameTurn(upper, bendNow, upper2, lower2));
  // the lower bone: in that plane now, turned so its end reaches the target
  const now = posOf(c).sub(posOf(b)).normalize();
  turnWorld(b, new THREE.Quaternion().setFromUnitVectors(now, lower2.normalize()));
}

// --- the limbs ---------------------------------------------------------------------------------

const LIMBS = [
  { key: 'hand_l', chain: ['upperarm_l', 'lowerarm_l', 'hand_l'], label: 'Left hand' },
  { key: 'hand_r', chain: ['upperarm_r', 'lowerarm_r', 'hand_r'], label: 'Right hand' },
  { key: 'foot_l', chain: ['thigh_l', 'calf_l', 'foot_l'], label: 'Left foot' },
  { key: 'foot_r', chain: ['thigh_r', 'calf_r', 'foot_r'], label: 'Right foot' },
];

/** Where a limb's elbow or knee handle goes: out from the joint, away from the line through it. */
function poleFor(limb) {
  const [a, b, c] = limb.chain.map(J);
  const A = posOf(a), B = posOf(b), C = posOf(c);
  const mid = A.clone().add(C).multiplyScalar(0.5);
  let out = B.clone().sub(mid);
  if (out.lengthSq() < 1e-8) out = new THREE.Vector3(0, 0, limb.key.startsWith('foot') ? 1 : -1);
  return B.add(out.normalize().multiplyScalar(st.size * 0.12));
}

/** Which way the face looks (the figure is made facing +Z). */
function faceDir() {
  const h = J('Head');
  const local = st.rig.restRot[h].clone().invert();
  return new THREE.Vector3(0, 0, 1).applyQuaternion(local).applyQuaternion(worldRot(h)).normalize();
}

function lookAt(target) {
  const h = J('Head'), n = J('neck_01');
  const want = target.clone().sub(posOf(h)).normalize();
  const turn = new THREE.Quaternion().setFromUnitVectors(faceDir(), want);
  if (n !== undefined) {
    turnWorld(n, new THREE.Quaternion().slerp(turn, 0.5));
    turnWorld(h, new THREE.Quaternion().setFromUnitVectors(faceDir(), target.clone().sub(posOf(h)).normalize()));
  } else {
    turnWorld(h, turn);
  }
}

function movePelvis(to) {
  const p = J('pelvis');
  const parent = st.rig.parent[p] >= 0 ? st.rig.world[st.rig.parent[p]] : st.rig.base[p];
  st.rig.local[p].t.copy(to.clone().applyMatrix4(parent.clone().invert()));
  fk(st.rig);
}

// --- the hips tipped ------------------------------------------------------------------------------

/** The body's left-right axis at the hips (the hips' own, level), about which they tip. */
function hipAxis() {
  const p = J('pelvis');
  const turned = worldRot(p).multiply(st.rig.restRot[p].clone().invert());
  const side = new THREE.Vector3(1, 0, 0).applyQuaternion(turned);
  side.y = 0;
  return side.lengthSq() > 1e-8 ? side.normalize() : new THREE.Vector3(1, 0, 0);
}

/** How far (degrees) the hips are tipped forward from the pose the editor opened on (or the
 * pose it starts from). */
function hipTilt() {
  if (!st || !has('pelvis')) return 0;
  const p = J('pelvis');
  const ref = (st.rig.start || st.rig.from)[p].q;
  const was = parentRot(p).multiply(ref);
  const rel = worldRot(p).multiply(was.invert());
  const a = hipAxis();
  const twist = 2 * Math.atan2(rel.x * a.x + rel.y * a.y + rel.z * a.z, rel.w);
  let deg = THREE.MathUtils.radToDeg(twist);
  if (deg > 180) deg -= 360;
  if (deg < -180) deg += 360;
  return deg;
}

/** Tip the hips to `deg` forward (negative: back): the body above them with them, or, with "Keep
 * the torso upright" (or `upright`), the lowest spine bone turned back so the torso keeps its
 * direction; with the feet pinned, the legs follow so the feet stay where they are. `show`: draw
 * it now. */
function setHipTilt(deg, show = true, upright = ui.$('.pe-upright').checked) {
  if (!st || !has('pelvis')) return;
  const p = J('pelvis');
  const pinned = ui.$('.pe-pin').checked;
  const spine = has('spine_01') ? J('spine_01') : -1;
  const torso = upright && spine >= 0 ? worldRot(spine) : null;
  const feet = pinned ? ['foot_l', 'foot_r'].filter((f) => has(f)).map((f) => ({ limb: LIMBS.find((l) => l.key === f), at: posOf(J(f)), turn: worldRot(J(f)) })) : [];
  const poles = new Map(feet.map((f) => [f.limb.key, poleFor(f.limb)]));
  const by = THREE.MathUtils.degToRad(deg - hipTilt());
  // (forward: the top of the hips toward the face, +Z)
  turnWorld(p, new THREE.Quaternion().setFromAxisAngle(hipAxis(), by));
  if (torso) setWorldRot(spine, torso);
  for (const f of feet) {
    const [a, b, c] = f.limb.chain.map(J);
    twoBone(a, b, c, f.at, poles.get(f.limb.key));
    setWorldRot(c, f.turn);
  }
  if (show) refresh();
}

/** The tilt control showing the hips as they are. */
function showHipTilt() {
  if (!ui) return;
  const v = Math.round(hipTilt());
  ui.$('.pe-tilt').value = ui.$('.pe-tilt-n').value = v;
}

// --- mirroring ---------------------------------------------------------------------------------

/** Turn joints to their mirror images' turns: `which` 'flip' (the whole pose, left for right),
 * 'l2r' or 'r2l' (one side copied onto the other). */
function mirror(which) {
  const rig = st.rig;
  const S = (q) => new THREE.Quaternion(q.x, -q.y, -q.z, q.w);   // reflected across the figure's middle (x = 0)
  // each joint's turn from rest, in the world, as it is before any changes
  const turned = rig.world.map((m, j) => rotOf(m).multiply(rig.restRot[j].clone().invert()));
  const pelvisAt = posOf(J('pelvis'));
  for (const j of rig.order) {
    const name = rig.names[j];
    if (FINGERS.test(name)) continue;
    const side = /_(l|r)$/.exec(name)?.[1];
    const from = rig.mirror[j];
    if (which === 'l2r' && side !== 'r') continue;
    if (which === 'r2l' && side !== 'l') continue;
    if (which !== 'flip' && from === j) continue;
    setWorldRot(j, S(turned[from]).multiply(rig.restRot[j]));
  }
  if (which === 'flip' && has('pelvis')) movePelvis(new THREE.Vector3(-pelvisAt.x, pelvisAt.y, pelvisAt.z));
}

// --- the pose file -------------------------------------------------------------------------------

function poseText(name = '') {
  const rig = st.rig;
  const joints = {};
  rig.names.forEach((n, j) => {
    if (FINGERS.test(n)) return;
    const q = rig.local[j].q, f = rig.from[j].q;
    if (Math.abs(q.dot(f)) < 1 - 1e-9) joints[n] = [q.x, q.y, q.z, q.w].map((x) => Number(x.toFixed(7)));
  });
  const out = { format: '3dtools-pose', version: 1, name, from: rig.fromMoment ?? null, joints };
  const p = J('pelvis');
  if (p !== undefined && rig.local[p].t.distanceTo(rig.from[p].t) > 1e-7) {
    out.pelvis = rig.local[p].t.toArray().map((x) => Number((x / rig.pelvisScale).toFixed(7)));
  }
  return JSON.stringify(out);
}

// --- the view --------------------------------------------------------------------------------------

function build() {
  const box = document.createElement('div');
  box.id = 'pose-dialog';
  box.className = 'dialog';
  box.hidden = true;
  box.innerHTML = `
    <div class="dialog-head"><h2>Pose</h2><button class="pe-close" title="Close">✕</button></div>
    <div class="pe-view"><canvas></canvas><div class="pe-note"></div></div>
    <div class="pe-row">
      <label class="check" title="The feet stay where they are while the body moves"><input type="checkbox" class="pe-pin" checked> Pin feet</label>
      <button class="pe-flip" title="The whole pose, left and right swapped">Mirror</button>
      <button class="pe-l2r" title="The left arm and leg's pose copied, mirrored, onto the right">Left → right</button>
      <button class="pe-r2l" title="The right arm and leg's pose copied, mirrored, onto the left">Right → left</button>
      <button class="pe-reset" title="Back to the pose it opened on: a standing figure's own pose, or the animation moment the pose starts from">Reset</button>
    </div>
    <div class="pe-row pe-tilt-row" title="Tip the hips forward or back, from the pose it opened on; with Pin feet on, the legs follow so the feet stay put">
      <span>Hip tilt</span>
      <input type="range" class="pe-tilt" min="-60" max="60" step="1" value="0">
      <input type="number" class="pe-tilt-n" min="-60" max="60" step="1" value="0"><span>°</span>
      <label class="check" title="On: only the pelvis tips, the torso keeps its direction (a pelvic tilt). Off: the body above the hips tips with them (a bow, or a lean back)"><input type="checkbox" class="pe-upright"> Keep the torso upright</label>
    </div>
    <div class="pe-row">
      <input class="pe-name" type="text" placeholder="Pose name" spellcheck="false">
      <button class="pe-save" title="Keep this pose in My poses, offered on every body">Save</button>
      <select class="pe-lib" title="My poses"><option value="">My poses…</option></select>
      <button class="pe-del" title="Remove the chosen pose from My poses">Delete</button>
    </div>
    <div class="pe-row">
      <button class="pe-import" title="Open a .pose.json file">Import…</button>
      <button class="pe-export" title="Save this pose as a .pose.json file, to share">Export…</button>
      <span class="pe-status"></span>
    </div>`;
  // beside the maker's settings in 3DTools; over the view in FigureBuilder
  (document.getElementById('gen-dialog')?.parentElement ?? document.getElementById('viewport')).append(box);
  const $ = (s) => box.querySelector(s);
  const canvas = $('canvas');
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
  renderer.setPixelRatio(window.devicePixelRatio || 1);
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x24262c);
  scene.add(new THREE.HemisphereLight(0xffffff, 0x404050, 2.2));
  const sun = new THREE.DirectionalLight(0xffffff, 1.6);
  sun.position.set(1, 2, 3);
  scene.add(sun);
  const camera = new THREE.PerspectiveCamera(35, 1, 0.01, 100);
  // (the main view makes Z up for every new object; the body here is Y up)
  camera.up.set(0, 1, 0);
  const controls = new OrbitControls(camera, canvas);
  controls.enableDamping = false;
  controls.addEventListener('change', () => draw());
  const ground = new THREE.GridHelper(2, 20, 0x555a66, 0x3a3e48);
  scene.add(ground);
  ui = { box, $, canvas, renderer, scene, camera, controls, ground, body: null, bones: null, handles: [] };
  $('.pe-close').addEventListener('click', closePoseEditor);
  $('.pe-flip').addEventListener('click', () => edit(() => mirror('flip')));
  $('.pe-l2r').addEventListener('click', () => edit(() => mirror('l2r')));
  $('.pe-r2l').addEventListener('click', () => edit(() => mirror('r2l')));
  $('.pe-reset').addEventListener('click', () => edit(() => {
    const back = st.rig.start || st.rig.from;
    st.rig.local.forEach((l, j) => { l.q.copy(back[j].q); l.t.copy(back[j].t); });
    fk(st.rig);
  }));
  // the hips tipped forward or back: live while dragged, the figure remade on letting go
  $('.pe-tilt').addEventListener('input', () => { $('.pe-tilt-n').value = $('.pe-tilt').value; setHipTilt(+$('.pe-tilt').value); });
  $('.pe-tilt').addEventListener('change', () => changed());
  $('.pe-tilt-n').addEventListener('change', () => {
    const v = Math.max(-60, Math.min(60, +$('.pe-tilt-n').value || 0));
    $('.pe-tilt').value = $('.pe-tilt-n').value = v;
    edit(() => setHipTilt(v, false));
  });
  $('.pe-save').addEventListener('click', saveToLibrary);
  $('.pe-lib').addEventListener('change', () => { const v = $('.pe-lib').value; if (v) loadFromLibrary(v); });
  $('.pe-del').addEventListener('click', deleteFromLibrary);
  $('.pe-import').addEventListener('click', importPose);
  $('.pe-export').addEventListener('click', exportPose);
  for (const el of box.querySelectorAll('input, select')) el.addEventListener('keydown', (e) => e.stopPropagation());
  // (before the orbit control sees it: a press on a handle drags the handle, not the view)
  $('.pe-view').addEventListener('pointerdown', down, { capture: true });
  new ResizeObserver(() => resize()).observe($('.pe-view'));
}

function resize() {
  if (!ui) return;
  const v = ui.$('.pe-view');
  const w = v.clientWidth, h = v.clientHeight;
  if (!w || !h) return;
  ui.renderer.setSize(w, h, false);
  ui.camera.aspect = w / h;
  ui.camera.updateProjectionMatrix();
  draw();
}

function draw() { if (ui && st) ui.renderer.render(ui.scene, ui.camera); }

function status(text, error = false) {
  const s = ui.$('.pe-status');
  s.textContent = text;
  s.classList.toggle('warn-text', error);
}

/** The body moved with its joints (as the engine skins it). */
function skinBody() {
  const rig = st.rig;
  const moves = rig.world.map((w, j) => new THREE.Matrix4().multiplyMatrices(w, rig.restInv[j]).elements);
  const src = rig.positions, out = ui.body.geometry.attributes.position.array;
  const n = src.length / 3;
  for (let i = 0; i < n; i++) {
    const x = src[3 * i], y = src[3 * i + 1], z = src[3 * i + 2];
    let ox = 0, oy = 0, oz = 0, tw = 0;
    for (let k = 0; k < 4; k++) {
      const w = rig.skinW[4 * i + k];
      if (w <= 0) continue;
      const m = moves[rig.skinJ[4 * i + k]];
      ox += w * (m[0] * x + m[4] * y + m[8] * z + m[12]);
      oy += w * (m[1] * x + m[5] * y + m[9] * z + m[13]);
      oz += w * (m[2] * x + m[6] * y + m[10] * z + m[14]);
      tw += w;
    }
    if (tw > 0) { out[3 * i] = ox / tw; out[3 * i + 1] = oy / tw; out[3 * i + 2] = oz / tw; } else { out[3 * i] = x; out[3 * i + 1] = y; out[3 * i + 2] = z; }
  }
  ui.body.geometry.attributes.position.needsUpdate = true;
  ui.body.geometry.computeVertexNormals();
}

const HANDLE_COLOURS = { limb: 0x6f7dff, pole: 0xe0a040, head: 0x4fc08d, pelvis: 0xe0609a };

/** The handles where they belong in the pose (but not the one being dragged). */
function placeHandles(except = null) {
  for (const h of ui.handles) {
    if (h === except) continue;
    if (h.kind === 'limb') h.mesh.position.copy(posOf(J(h.limb.chain[2])));
    else if (h.kind === 'pole') h.mesh.position.copy(poleFor(h.limb));
    else if (h.kind === 'head') h.mesh.position.copy(posOf(J('Head')).addScaledVector(faceDir(), st.size * 0.22));
    else if (h.kind === 'pelvis') h.mesh.position.copy(posOf(J('pelvis')));
  }
  // the lines from each elbow or knee to its handle
  const pts = [];
  for (const h of ui.handles) if (h.kind === 'pole') pts.push(posOf(J(h.limb.chain[1])), h.mesh.position.clone());
  const head = ui.handles.find((h) => h.kind === 'head');
  if (head) pts.push(posOf(J('Head')), head.mesh.position.clone());
  ui.bones.geometry.setFromPoints(pts);
}

function refresh(except = null) {
  skinBody();
  placeHandles(except);
  draw();
  if (document.activeElement !== ui.$('.pe-tilt') && document.activeElement !== ui.$('.pe-tilt-n')) showHipTilt();
}

function setScene() {
  const rig = st.rig;
  if (ui.body) { ui.scene.remove(ui.body); ui.body.geometry.dispose(); }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(rig.positions.length), 3));
  g.setIndex(new THREE.BufferAttribute(rig.tris, 1));
  ui.body = new THREE.Mesh(g, new THREE.MeshStandardMaterial({ color: 0xc9b8a6, roughness: 0.8 }));
  ui.scene.add(ui.body);
  for (const h of ui.handles) ui.scene.remove(h.mesh);
  if (ui.bones) ui.scene.remove(ui.bones);
  ui.bones = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: 0xe0a040, depthTest: false, transparent: true, opacity: 0.8 }));
  ui.bones.renderOrder = 2;
  ui.scene.add(ui.bones);
  ui.handles = [];
  const ball = (kind, r) => {
    const m = new THREE.Mesh(new THREE.SphereGeometry(r, 16, 12), new THREE.MeshBasicMaterial({ color: HANDLE_COLOURS[kind], depthTest: false, transparent: true, opacity: 0.85 }));
    m.renderOrder = 3;
    ui.scene.add(m);
    return m;
  };
  const r = st.size * 0.022;
  for (const limb of LIMBS) {
    if (!has(...limb.chain)) continue;
    ui.handles.push({ kind: 'limb', limb, mesh: ball('limb', r), tip: `${limb.label}: drag to move it` });
    ui.handles.push({ kind: 'pole', limb, mesh: ball('pole', r * 0.7), tip: `${limb.key.startsWith('hand') ? 'Elbow' : 'Knee'}: drag to swing it` });
  }
  if (has('Head')) ui.handles.push({ kind: 'head', mesh: ball('head', r), tip: 'Head: drag where it looks' });
  if (has('pelvis')) ui.handles.push({ kind: 'pelvis', mesh: ball('pelvis', r * 1.2), tip: 'Hips: drag to move the body (the feet stay put while pinned)' });
  // the ground under the feet, the camera on the body
  fk(rig);
  refresh();
  const box = new THREE.Box3().setFromBufferAttribute(ui.body.geometry.attributes.position);
  ui.ground.position.y = box.min.y;
  ui.ground.scale.setScalar(st.size);
  const c = box.getCenter(new THREE.Vector3());
  if (!st.keepCamera) {
    ui.controls.target.copy(c);
    ui.camera.position.copy(c).add(new THREE.Vector3(0.35, 0.15, 1).multiplyScalar(st.size * 1.9));
    ui.controls.update();
  }
  draw();
}

// --- dragging ----------------------------------------------------------------------------------

let drag = null;
const ray = new THREE.Raycaster();

function pointer(e) {
  const r = ui.canvas.getBoundingClientRect();
  return new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
}

function down(e) {
  if (!st || e.button !== 0) return;
  ray.setFromCamera(pointer(e), ui.camera);
  const hit = ray.intersectObjects(ui.handles.map((h) => h.mesh))[0];
  if (!hit) return;
  const h = ui.handles.find((x) => x.mesh === hit.object);
  e.preventDefault();
  e.stopImmediatePropagation();
  ui.controls.enabled = false;
  try { ui.canvas.setPointerCapture(e.pointerId); } catch { /* a pointer the page made up */ }
  const normal = ui.camera.getWorldDirection(new THREE.Vector3());
  const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(normal, h.mesh.position);
  // what stays put while it moves: the elbow and knee handles, the feet (and their turn)
  const poles = new Map(ui.handles.filter((x) => x.kind === 'pole').map((x) => [x.limb.key, x.mesh.position.clone()]));
  const feet = ['foot_l', 'foot_r'].filter((f) => has(f)).map((f) => ({ limb: LIMBS.find((l) => l.key === f), at: posOf(J(f)), turn: worldRot(J(f)) }));
  // (the hips: where they and each leg's hip joint start, and how long each leg is)
  const hips = has('pelvis') ? posOf(J('pelvis')) : null;
  const legs = feet.map((f) => {
    const [a, b, c] = f.limb.chain.map(J);
    // (a leg straighter than that to start with may stay as straight)
    return { hip: posOf(a), reach: posOf(a).distanceTo(posOf(b)) + posOf(b).distanceTo(posOf(c)), start: posOf(a).distanceTo(posOf(c)) + 1e-6 };
  });
  drag = { h, plane, poles, feet, hips, legs, offset: hit.point.clone().sub(h.mesh.position), id: e.pointerId };
  st.down = { client: [e.clientX, e.clientY], hit: hit.point.toArray(), handle: h.mesh.position.toArray(), kind: h.kind };
  ui.canvas.addEventListener('pointermove', move);
  ui.canvas.addEventListener('pointerup', up);
  ui.canvas.addEventListener('pointercancel', up);
}

function move(e) {
  if (!drag) return;
  ray.setFromCamera(pointer(e), ui.camera);
  const p = ray.ray.intersectPlane(drag.plane, new THREE.Vector3());
  if (!p) return;
  p.sub(drag.offset);
  const { h } = drag;
  h.mesh.position.copy(p);
  const [a, b, c] = h.limb ? h.limb.chain.map(J) : [];
  if (h.kind === 'limb') {
    twoBone(a, b, c, p, drag.poles.get(h.limb.key));
  } else if (h.kind === 'pole') {
    twoBone(a, b, c, posOf(c), p);
  } else if (h.kind === 'head') {
    lookAt(p);
  } else if (h.kind === 'pelvis') {
    if (ui.$('.pe-pin').checked) {
      // no further than the legs reach their pinned feet (nearly straight)
      const fits = (t) => {
        const shift = p.clone().sub(drag.hips).multiplyScalar(t);
        return drag.legs.every((l, i) => l.hip.clone().add(shift).distanceTo(drag.feet[i].at) <= Math.max(l.reach * 0.995, l.start));
      };
      if (!fits(1)) {
        let lo = 0, hi = 1;
        for (let k = 0; k < 24; k++) { const mid = (lo + hi) / 2; if (fits(mid)) lo = mid; else hi = mid; }
        p.copy(drag.hips).lerp(p, lo);
      }
    }
    movePelvis(p);
    if (ui.$('.pe-pin').checked) {
      for (const f of drag.feet) {
        const [fa, fb, fc] = f.limb.chain.map(J);
        twoBone(fa, fb, fc, f.at, drag.poles.get(f.limb.key));
        setWorldRot(fc, f.turn);
      }
    }
  }
  st.last = { client: [e.clientX, e.clientY], key: h.limb?.key || h.kind, target: p.toArray(), reached: h.kind === 'limb' ? posOf(J(h.limb.chain[2])).toArray() : h.kind === 'pelvis' ? posOf(J('pelvis')).toArray() : null };
  refresh(h);
}

function up() {
  if (!drag) return;
  ui.canvas.removeEventListener('pointermove', move);
  ui.canvas.removeEventListener('pointerup', up);
  ui.canvas.removeEventListener('pointercancel', up);
  try { ui.canvas.releasePointerCapture(drag.id); } catch { /* already released */ }
  drag = null;
  ui.controls.enabled = true;
  placeHandles();
  draw();
  changed();
}

/** A button changed the pose: show it and remake the figure. */
function edit(fn) {
  if (!st) return;
  fn();
  refresh();
  changed();
}

/** The pose changed: the maker's settings take it, and the figure is remade. */
function changed() {
  callbacks.setPose(poseText(ui.$('.pe-name').value.trim()));
  status('');
}

// --- My poses, import and export ---------------------------------------------------------------

async function library() {
  const text = await host.readText(await host.posesPath());
  try { const l = JSON.parse(text || '[]'); return Array.isArray(l) ? l : []; } catch { return []; }
}

async function writeLibrary(list) {
  await host.writeText(await host.posesPath(), JSON.stringify(list, null, 1));
}

async function fillLibrary(select = '') {
  const list = await library();
  const sel = ui.$('.pe-lib');
  sel.replaceChildren(new Option('My poses…', ''), ...list.map((p) => new Option(p.name, p.name)));
  sel.value = select;
}

async function saveToLibrary() {
  const name = ui.$('.pe-name').value.trim();
  if (!name) { status('Give the pose a name first', true); ui.$('.pe-name').focus(); return; }
  const list = (await library()).filter((p) => p.name !== name);
  list.push(JSON.parse(poseText(name)));
  list.sort((a, b) => a.name.localeCompare(b.name));
  try { await writeLibrary(list); } catch (err) { status(err.message, true); return; }
  await fillLibrary(name);
  status(`Saved "${name}"`);
}

async function deleteFromLibrary() {
  const name = ui.$('.pe-lib').value;
  if (!name) { status('Choose a pose in My poses first', true); return; }
  try { await writeLibrary((await library()).filter((p) => p.name !== name)); } catch (err) { status(err.message, true); return; }
  await fillLibrary();
  status(`Removed "${name}"`);
}

async function loadFromLibrary(name) {
  const p = (await library()).find((x) => x.name === name);
  if (p) await usePose(JSON.stringify(p));
}

async function importPose() {
  const file = await host.openFileDialog('Import a pose', '3DTools pose', ['json']);
  if (!file) return;
  const text = await host.readText(file);
  if (text === null) { status(`Could not read ${file}`, true); return; }
  await usePose(text);
}

async function exportPose() {
  const name = ui.$('.pe-name').value.trim() || 'pose';
  const file = await host.poseSaveDialog(`${name.replace(/[\\/:*?"<>|]+/g, '_')}.pose.json`);
  if (!file) return;
  try { await host.writeText(file, JSON.stringify(JSON.parse(poseText(name)), null, 1)); } catch (err) { status(err.message, true); return; }
  status(`Exported ${file.split(/[\\/]/).pop()}`);
}

/** Take a pose file's text: the maker takes it, and the editor starts again from it. */
async function usePose(text) {
  let name = '';
  try {
    const p = JSON.parse(text);
    if (p?.format !== '3dtools-pose') throw new Error('not a pose file');
    name = p.name || '';
  } catch (err) { status(`Not a pose file (${err.message})`, true); return; }
  callbacks.setPose(text);
  ui.$('.pe-name').value = name;
  await load(true);
}

// --- open and close ------------------------------------------------------------------------------

async function load(keepCamera = false) {
  status('Loading the body…');
  let r;
  try { r = await callbacks.rig(callbacks.values()); } catch (err) { status(err.message, true); return; }
  st = { rig: readRig(r), keepCamera };
  // (the body's height, for the size of things around it)
  let lo = Infinity, hi = -Infinity;
  for (let i = 1; i < st.rig.positions.length; i += 3) { lo = Math.min(lo, st.rig.positions[i]); hi = Math.max(hi, st.rig.positions[i]); }
  st.size = Math.max(0.1, hi - lo);
  setScene();
  const from = st.rig.fromMoment;
  ui.$('.pe-note').textContent = st.rig.standing ? `Starts from the figure's pose: ${st.rig.standing}`
    : from ? `Starts from ${from.clip.replaceAll('_', ' ')} at ${Math.round(from.moment * 100)} %` : 'Starts from the rest pose';
  status('');
}

/** Open the editor on the figure the maker's settings describe. `cb`: values() the maker's
 * settings now, setPose(text) give the maker a pose file's text (and remake the figure), rig(values)
 * the engine's rig for those settings. */
export async function openPoseEditor(cb) {
  callbacks = cb;
  if (!ui) build();
  ui.box.hidden = false;
  resize();
  try {
    const v = cb.values();
    if (v.pose === 'custom') ui.$('.pe-name').value = JSON.parse(v.pose_data || '{}').name || '';
  } catch { /* no name */ }
  await fillLibrary();
  await load();
}

export function closePoseEditor() {
  if (!ui) return;
  ui.box.hidden = true;
  st = null;
}

export function poseEditorOpen() { return !!ui && !ui.box.hidden; }

/** For scripted checks: each handle's place on the screen (client pixels), a joint's place in
 * the preview, and the pose as it would be saved. */
export function poseEditorProbe() {
  if (!st || !ui) return null;
  const r = ui.canvas.getBoundingClientRect();
  const screen = (v) => { const p = v.clone().project(ui.camera); return [r.left + (p.x + 1) / 2 * r.width, r.top + (1 - p.y) / 2 * r.height]; };
  return {
    handles: ui.handles.map((h) => ({ kind: h.kind, key: h.limb?.key || h.kind, screen: screen(h.mesh.position), at: h.mesh.position.toArray() })),
    joint: (name) => (st.rig.index.has(name) ? posOf(J(name)).toArray() : null),
    screenOf: (xyz) => screen(new THREE.Vector3(...xyz)),
    aim: (x, y, through) => {
      ray.setFromCamera(pointer({ clientX: x, clientY: y }), ui.camera);
      const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(ui.camera.getWorldDirection(new THREE.Vector3()), new THREE.Vector3(...through));
      return ray.ray.intersectPlane(plane, new THREE.Vector3())?.toArray() ?? null;
    },
    camera: { pos: ui.camera.position.toArray(), rect: (() => { const b = ui.canvas.getBoundingClientRect(); return [b.left, b.top, b.width, b.height]; })(), size: [ui.renderer.domElement.width, ui.renderer.domElement.height], aspect: ui.camera.aspect },
    pose: () => poseText(ui.$('.pe-name').value.trim()),
    last: st.last,
    down: st.down,
    hipTilt: () => hipTilt(),
    setHipTilt: (d, upright) => { setHipTilt(d, true, upright ?? ui.$('.pe-upright').checked); changed(); },
    parentOfPelvis: st.rig.parent[J('pelvis')],
    size: st.size,
  };
}
