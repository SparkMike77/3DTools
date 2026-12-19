// The 3D view: build plate, camera, picking, dragging parts across the plate, and the
// move / rotate / scale handles. Knows nothing about the engine or history; it reports what the
// user did through events and the app decides what that means.
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { TransformControls } from 'three/addons/controls/TransformControls.js';

THREE.Object3D.DEFAULT_UP.set(0, 0, 1);   // Z up, like every slicer and CAD tool

const CLICK_SLOP = 4;   // pixels a press may move and still count as a click
const VERTEX_SNAP = 10;   // pixels: a measuring click this close to a corner takes the corner

export class Viewport extends EventTarget {
  constructor(container) {
    super();
    this.container = container;
    this.selection = [];
    this.snap = true;
    this.locked = false;
    this.flat = false;   // the selection holds 2D shapes, which stay on the plate
    this.dirty = true;

    this.renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    this.renderer.setPixelRatio(window.devicePixelRatio);
    container.appendChild(this.renderer.domElement);
    const canvas = this.renderer.domElement;

    this.scene = new THREE.Scene();
    this.camera = new THREE.PerspectiveCamera(35, 1, 0.5, 20000);
    this.scene.add(this.camera);
    this.scene.add(new THREE.HemisphereLight(0xffffff, 0x50555f, 1.4));
    const key = new THREE.DirectionalLight(0xffffff, 1.8);
    key.position.set(-0.6, 0.8, 1);   // relative to the camera, so the lit side follows the view
    this.camera.add(key);

    this.plate = new THREE.Group();
    this.scene.add(this.plate);
    // markers drawn over everything (hinge edges): parts with userData.px keep that many pixels
    // thick at any zoom, see scaleOverlay
    this.overlay = new THREE.Group();
    this.scene.add(this.overlay);
    this.edgePick = null;
    this.parts = new THREE.Group();
    this.scene.add(this.parts);

    this.selectionBox = new THREE.Box3Helper(new THREE.Box3(), 0x6fa8ff);
    this.selectionBox.visible = false;
    this.scene.add(this.selectionBox);

    // Keyboard-free camera: left drag on empty space orbits, right drag pans, wheel zooms to cursor.
    this.orbit = new OrbitControls(this.camera, canvas);
    this.orbit.enableDamping = true;
    this.orbit.dampingFactor = 0.15;
    this.orbit.zoomToCursor = true;
    this.orbit.screenSpacePanning = true;
    this.orbit.addEventListener('change', () => { this.dirty = true; });

    // The handles drive an invisible pivot at the selection's centre; the app's parts follow it.
    this.pivot = new THREE.Object3D();
    this.scene.add(this.pivot);
    this.gizmo = new TransformControls(this.camera, canvas);
    this.gizmo.setSpace('world');
    this.gizmo.setSize(0.9);
    this.scene.add(this.gizmo.getHelper());
    this.gizmo.addEventListener('change', () => { this.dirty = true; });
    this.gizmo.addEventListener('dragging-changed', (e) => { this.orbit.enabled = !e.value; });
    // While cutting, the handles move the cutting plane instead (see showCutPlane).
    this.gizmo.addEventListener('mouseDown', () => { if (!this.cutPlane) this.beginTransform(); });
    this.gizmo.addEventListener('objectChange', () => {
      if (this.cutPlane) this.dispatchEvent(new CustomEvent('cutplane'));
      else this.followPivot();
    });
    this.gizmo.addEventListener('mouseUp', () => { if (!this.cutPlane) this.endTransform(this.gizmo.mode); });
    this.setMode('translate');
    this.setSnap(true);

    this.raycaster = new THREE.Raycaster();
    this.press = null;
    canvas.addEventListener('pointerdown', (e) => this.onPointerDown(e), { capture: true });
    canvas.addEventListener('pointermove', (e) => this.onPointerMove(e));
    canvas.addEventListener('pointerup', (e) => this.onPointerUp(e));
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());

    new ResizeObserver(() => this.resize()).observe(container);
    this.resize();
    this.renderer.setAnimationLoop(() => this.frame());
  }

  // --- plate and camera ----------------------------------------------------

  setPlate(width, depth) {
    this.plateSize = { width, depth };
    for (const c of [...this.plate.children]) {
      this.plate.remove(c);
      c.geometry?.dispose();
    }
    const base = new THREE.Mesh(new THREE.PlaneGeometry(width, depth),
      new THREE.MeshBasicMaterial({ color: 0x2d323b, transparent: true, opacity: 0.92 }));
    base.position.z = -0.02;
    this.plate.add(base);

    const minor = [], major = [];
    const hw = width / 2, hd = depth / 2;
    for (let x = 0; x <= hw; x += 10) {
      for (const s of x ? [x, -x] : [0]) (Math.round(s) % 50 ? minor : major).push(s, -hd, 0, s, hd, 0);
    }
    for (let y = 0; y <= hd; y += 10) {
      for (const s of y ? [y, -y] : [0]) (Math.round(s) % 50 ? minor : major).push(-hw, s, 0, hw, s, 0);
    }
    const lines = (pts, color) => {
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.Float32BufferAttribute(pts, 3));
      return new THREE.LineSegments(g, new THREE.LineBasicMaterial({ color }));
    };
    this.plate.add(lines(minor, 0x3b414c), lines(major, 0x4d5563));
    this.plate.add(lines([-hw, -hd, 0, hw, -hd, 0, hw, -hd, 0, hw, hd, 0, hw, hd, 0, -hw, hd, 0, -hw, hd, 0, -hw, -hd, 0], 0x6b7586));
    // Axis hints at the front-left corner: X red, Y green.
    this.plate.add(lines([-hw, -hd, 0.01, -hw + 20, -hd, 0.01], 0xe0565b), lines([-hw, -hd, 0.01, -hw, -hd + 20, 0.01], 0x5cc46a));
    this.dirty = true;
  }

  setView(name, box) {
    const dirs = {
      home: [-0.9, -1.4, 1.1], top: [0, -0.0001, 1], front: [0, -1, 0.0001], back: [0, 1, 0.0001],
      left: [-1, 0, 0.0001], right: [1, 0, 0.0001],
    };
    this.frameBox(box, new THREE.Vector3(...dirs[name]).normalize());
  }

  frameBox(box, dir) {
    if (!box || box.isEmpty()) {
      const { width, depth } = this.plateSize;
      box = new THREE.Box3(new THREE.Vector3(-width / 2, -depth / 2, 0), new THREE.Vector3(width / 2, depth / 2, 20));
    }
    dir = dir || this.camera.position.clone().sub(this.orbit.target).normalize();
    const sphere = box.getBoundingSphere(new THREE.Sphere());
    const fov = THREE.MathUtils.degToRad(this.camera.fov);
    const fit = Math.min(fov, 2 * Math.atan(Math.tan(fov / 2) * this.camera.aspect));
    const dist = Math.max(sphere.radius, 1) / Math.sin(fit / 2) * 1.05;
    this.orbit.target.copy(sphere.center);
    this.camera.position.copy(sphere.center).addScaledVector(dir, dist);
    this.camera.near = Math.max(0.05, dist / 2000);
    this.camera.far = dist * 50 + 5000;
    this.camera.updateProjectionMatrix();
    this.orbit.update();
    this.dirty = true;
  }

  resize() {
    const w = this.container.clientWidth, h = this.container.clientHeight;
    if (!w || !h) return;
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.dirty = true;
  }

  frame() {
    const moved = this.orbit.update();
    if (moved || this.dirty) {
      this.dirty = false;
      this.scaleOverlay();
      this.renderer.render(this.scene, this.camera);
      this.placeMeasureLabel();
    }
  }

  /** World size of one screen pixel at `p`. */
  worldPerPixel(p) {
    const h = this.renderer.domElement.clientHeight || 1;
    return 2 * this.camera.position.distanceTo(p) * Math.tan(THREE.MathUtils.DEG2RAD * this.camera.fov / 2) / h;
  }

  /** `p` (world) in client pixels, or null when it is behind the camera. */
  toScreen(p) {
    const r = this.renderer.domElement.getBoundingClientRect();
    const q = p.clone().project(this.camera);
    if (q.z > 1) return null;
    return [(q.x + 1) / 2 * r.width + r.left, (1 - q.y) / 2 * r.height + r.top];
  }

  /** Overlay markers that keep a pixel size: each has userData.rescale(worldPerPixel). */
  scaleOverlay() {
    this.overlay.traverse((o) => { if (o.userData.rescale) o.userData.rescale((p) => this.worldPerPixel(p)); });
  }

  /** Edge picking: `onMove(e)` as the pointer moves (no button held), `onPick(e)` on a click
   * (a drag still orbits). Ends with cancelPickEdge. */
  pickEdge(handlers) {
    this.cancelPickSurface();
    this.edgePick = handlers;
    this.gizmo.detach();
    this.renderer.domElement.style.cursor = 'crosshair';
  }

  cancelPickEdge() {
    if (!this.edgePick) return;
    this.edgePick = null;
    this.edgePress = null;
    this.renderer.domElement.style.cursor = '';
    this.refreshSelection();
  }

  // --- parts and selection -------------------------------------------------

  add(part) { this.parts.add(part.mesh); this.dirty = true; }
  remove(part) { this.parts.remove(part.mesh); this.dirty = true; }

  setSelection(parts) {
    this.selection = parts;
    this.refreshSelection();
  }

  /** Re-place the pivot and outline after the selection or its parts changed. */
  refreshSelection() {
    const box = selectionBox(this.selection);
    this.selectionBox.visible = !box.isEmpty();
    if (!box.isEmpty()) this.selectionBox.box.copy(box);
    this.pivot.position.copy(box.isEmpty() ? new THREE.Vector3() : box.getCenter(new THREE.Vector3()));
    this.pivot.quaternion.identity();
    this.pivot.scale.set(1, 1, 1);
    this.pivot.updateMatrixWorld(true);
    this.fitGizmo();
    if (this.locked || this.surfacePick || this.edgePick) this.gizmo.detach();
    else if (this.cutPlane) this.gizmo.attach(this.cutPlane);
    else if (this.selection.length) this.gizmo.attach(this.pivot);
    else this.gizmo.detach();
    this.dirty = true;
  }

  setLocked(locked) {
    this.locked = locked;
    this.refreshSelection();
  }

  setMode(mode) {
    this.gizmo.setMode(mode);
    this.fitGizmo();
    this.dirty = true;
  }

  /** Only the useful handles show. On the cutting plane: move along its normal (its own Z), or
   * tilt about the world's X, Y and Z. With 2D shapes selected (`flat`): move and stretch across the
   * plate, turn about Z. */
  fitGizmo() {
    const mode = this.gizmo.mode;
    const cutting = !!this.cutPlane;
    const flat = this.flat && !cutting;
    this.gizmo.setSpace(cutting && mode !== 'rotate' ? 'local' : 'world');
    this.gizmo.showX = cutting ? mode === 'rotate' : !(flat && mode === 'rotate');
    this.gizmo.showY = cutting ? mode === 'rotate' : !(flat && mode === 'rotate');
    this.gizmo.showZ = cutting ? mode !== 'scale' : !(flat && mode !== 'rotate');
  }

  /** A dashed guide line from `a` to `b` (the revolve axis); hideGuide removes it. */
  showGuide(a, b) {
    if (!this.guide) {
      this.guide = new THREE.Line(new THREE.BufferGeometry(), new THREE.LineDashedMaterial({ color: 0x5ce1e6, dashSize: 2, gapSize: 1.2 }));
      this.scene.add(this.guide);
    }
    this.guide.geometry.setFromPoints([a, b]);
    this.guide.geometry.computeBoundingSphere();
    this.guide.computeLineDistances();
    this.guide.visible = true;
    this.dirty = true;
  }

  hideGuide() {
    if (this.guide?.visible) {
      this.guide.visible = false;
      this.dirty = true;
    }
  }

  // --- measuring ---------------------------------------------------------------

  /** Show a measurement from `a` to `b` (Vector3s; `b` null while the second point is awaited),
   * labelled with `text` at its middle. hideMeasure removes it. */
  showMeasure(a, b, text = '') {
    if (!this.measure) {
      const color = 0xffe066;
      const over = { depthTest: false, transparent: true };
      const line = new THREE.Line(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color, ...over }));
      const dots = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ color, size: 8, sizeAttenuation: false, ...over }));
      line.renderOrder = dots.renderOrder = 10;
      const label = document.createElement('div');
      label.className = 'measure-label';
      this.container.append(label);
      this.measure = { line, dots, label };
      this.scene.add(line, dots);
    }
    const { line, dots, label } = this.measure;
    const pts = b ? [a, b] : [a];
    for (const o of [dots, line]) {   // the point count changes, so new geometry each time
      o.geometry.dispose();
      o.geometry = new THREE.BufferGeometry().setFromPoints(pts);
    }
    line.visible = !!b;
    dots.visible = true;
    label.textContent = text;
    label.hidden = !text;
    this.measure.mid = b ? a.clone().add(b).multiplyScalar(0.5) : a.clone();
    this.dirty = true;
  }

  hideMeasure() {
    if (!this.measure) return;
    const { line, dots, label } = this.measure;
    this.scene.remove(line, dots);
    line.geometry.dispose();
    dots.geometry.dispose();
    label.remove();
    this.measure = null;
    this.dirty = true;
  }

  placeMeasureLabel() {
    const d = this.draft;
    if (d && !d.label.hidden && d.at) {
      const [x, y] = this.toScreen(d.at);
      const r = this.renderer.domElement.getBoundingClientRect();
      d.label.style.left = `${x - r.left + 14}px`;
      d.label.style.top = `${y - r.top + 30}px`;
    }
    const m = this.measure;
    if (!m || m.label.hidden) return;
    const p = m.mid.clone().project(this.camera);
    const r = this.renderer.domElement;
    m.label.style.left = `${(p.x + 1) / 2 * r.clientWidth}px`;
    m.label.style.top = `${(1 - p.y) / 2 * r.clientHeight}px`;
    m.label.style.visibility = p.z < 1 ? 'visible' : 'hidden';
  }

  // --- cutting plane ---------------------------------------------------------

  /** Show the cutting plane through `point` facing `normal` (the arrow), big enough for `box`. */
  showCutPlane(point, normal, box) {
    const color = 0xffa94d;
    if (!this.cutPlane) {
      const sheet = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({
        color, transparent: true, opacity: 0.22, side: THREE.DoubleSide, depthWrite: false,
      }));
      const corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(([x, y]) => new THREE.Vector3(x, y, 0));
      const rim = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(corners), new THREE.LineBasicMaterial({ color }));
      const arrow = new THREE.ArrowHelper(new THREE.Vector3(0, 0, 1), new THREE.Vector3(), 1, color);
      this.cutPlane = new THREE.Group();
      this.cutPlane.add(sheet, rim, arrow);
      this.cutPlane.userData = { sheet, rim, arrow };
      this.scene.add(this.cutPlane);
    }
    const { sheet, rim, arrow } = this.cutPlane.userData;
    const size = Math.max(box.getSize(new THREE.Vector3()).length() * 1.2, 10);
    sheet.scale.set(size, size, 1);
    rim.scale.set(size, size, 1);
    arrow.setLength(size * 0.25, size * 0.06, size * 0.035);
    this.cutPlane.position.copy(point);
    this.cutPlane.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), normal.clone().normalize());
    this.refreshSelection();
  }

  /** Turn the cutting plane to `quaternion` (its arrow is the turned +Z), keeping its place. */
  orientCutPlane(quaternion) {
    if (!this.cutPlane) return;
    this.cutPlane.quaternion.copy(quaternion);
    this.refreshSelection();
  }

  /** The cutting plane as { point, normal }. */
  getCutPlane() {
    const p = this.cutPlane;
    return { point: p.position.clone(), normal: new THREE.Vector3(0, 0, 1).applyQuaternion(p.quaternion).normalize() };
  }

  hideCutPlane() {
    if (!this.cutPlane) return;
    this.scene.remove(this.cutPlane);
    this.cutPlane.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
    this.cutPlane = null;
    this.refreshSelection();
  }

  setSnap(on) {
    this.snap = on;
    this.gizmo.setTranslationSnap(on ? 1 : null);
    this.gizmo.setRotationSnap(on ? THREE.MathUtils.degToRad(15) : null);
    this.gizmo.setScaleSnap(on ? 0.05 : null);
  }

  // --- transforms (shared by the handles and by dragging) -------------------

  beginTransform() {
    this.start = this.selection.map((p) => p.mesh.matrix.clone());
    this.startBox = this.selectionBox.box.clone();
    this.pivot.updateMatrix();
    this.pivotStartInverse = this.pivot.matrix.clone().invert();
  }

  /** Apply `delta` (a world-space matrix) on top of every selected part's starting transform. */
  applyDelta(delta) {
    this.selection.forEach((p, i) => p.setMatrix(new THREE.Matrix4().multiplyMatrices(delta, this.start[i])));
    this.selectionBox.box.copy(this.startBox).applyMatrix4(delta);
    this.dirty = true;
    this.dispatchEvent(new CustomEvent('transforming'));
  }

  followPivot() {
    this.pivot.updateMatrix();
    this.applyDelta(new THREE.Matrix4().multiplyMatrices(this.pivot.matrix, this.pivotStartInverse));
  }

  endTransform(kind) {
    const before = this.start;
    const after = this.selection.map((p) => p.mesh.matrix.clone());
    this.start = null;
    const changed = after.some((m, i) => !m.equals(before[i]));
    if (changed) {
      this.dispatchEvent(new CustomEvent('transformed', {
        detail: { parts: [...this.selection], before, after, kind, startBox: this.startBox },
      }));
    }
    this.refreshSelection();
  }

  // --- picking and dragging --------------------------------------------------

  pointerRay(e) {
    const r = this.renderer.domElement.getBoundingClientRect();
    const ndc = new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
    this.raycaster.setFromCamera(ndc, this.camera);
    return this.raycaster.ray;
  }

  /** The part under the pointer. Hidden parts are never hit; with `selecting`, locked ones are
   * looked through as well (they can't be selected, only used as a surface). */
  pick(e, exclude = [], selecting = false) {
    const ray = this.pointerRay(e);
    this.scene.updateMatrixWorld();
    const meshes = this.parts.children.filter((m) => m.visible && !exclude.includes(m.userData.part) && !(selecting && m.userData.part.locked));
    const hit = this.raycaster.intersectObjects(meshes, false)[0];
    if (!hit) return null;
    // World-space normal of the face that was hit, turned to face the viewer (a face seen from
    // behind belongs to a flipped triangle; the surface still faces us).
    const normal = hit.face.normal.clone()
      .applyNormalMatrix(new THREE.Matrix3().getNormalMatrix(hit.object.matrixWorld)).normalize();
    if (normal.dot(ray.direction) > 0) normal.negate();
    return { part: hit.object.userData.part, point: hit.point, normal, hit };
  }

  /** Like pick, but a click near a corner of the face takes the corner (`corner: true`), and a
   * click on empty plate gives the point on the plate (`part: null`). For measuring. */
  pickPoint(e, exclude = []) {
    const found = this.pick(e, exclude);
    const r = this.renderer.domElement.getBoundingClientRect();
    const screen = (v) => { const p = v.clone().project(this.camera); return [(p.x + 1) / 2 * r.width + r.left, (1 - p.y) / 2 * r.height + r.top]; };
    if (found) {
      const { face, object } = found.hit;
      const pos = object.geometry.attributes.position;
      let best = null, bestD = VERTEX_SNAP;
      for (const i of [face.a, face.b, face.c]) {
        const v = new THREE.Vector3().fromBufferAttribute(pos, i).applyMatrix4(object.matrixWorld);
        const [x, y] = screen(v);
        const d = Math.hypot(x - e.clientX, y - e.clientY);
        if (d < bestD) { bestD = d; best = v; }
      }
      return { ...found, point: best || found.point, corner: !!best };
    }
    const onPlate = this.pointerRay(e).intersectPlane(new THREE.Plane(new THREE.Vector3(0, 0, 1), 0), new THREE.Vector3());
    return onPlate ? { part: null, point: onPlate, normal: new THREE.Vector3(0, 0, 1), corner: false } : null;
  }

  /** Where the pointer meets the plate (z = 0), with its screen position. */
  platePoint(e) {
    const point = this.pointerRay(e).intersectPlane(new THREE.Plane(new THREE.Vector3(0, 0, 1), 0), new THREE.Vector3());
    return point ? { part: null, point, normal: new THREE.Vector3(0, 0, 1), screen: [e.clientX, e.clientY] } : null;
  }

  /** Screen position (client pixels) of a world point. */
  toScreen(v) {
    const r = this.renderer.domElement.getBoundingClientRect();
    const p = v.clone().project(this.camera);
    return [(p.x + 1) / 2 * r.width + r.left, (1 - p.y) / 2 * r.height + r.top];
  }

  /** The outline being drawn: `points` so far, then a line on to `cursor`, labelled `text`.
   * hideDraft removes it. */
  showDraft(points, cursor, text = '') {
    if (!this.draft) {
      const color = 0x5ce1e6;
      const over = { depthTest: false, transparent: true };
      const line = new THREE.Line(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color, ...over }));
      const dots = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ color, size: 7, sizeAttenuation: false, ...over }));
      line.renderOrder = dots.renderOrder = 10;
      const label = document.createElement('div');
      label.className = 'measure-label draft-label';
      this.container.append(label);
      this.draft = { line, dots, label };
      this.scene.add(line, dots);
    }
    const { line, dots, label } = this.draft;
    const lifted = (v) => new THREE.Vector3(v.x, v.y, 0.05);
    const path = [...points, ...(cursor ? [cursor] : [])].map(lifted);
    for (const [o, pts] of [[line, path], [dots, points.map(lifted)]]) {
      o.geometry.dispose();
      o.geometry = new THREE.BufferGeometry().setFromPoints(pts);
    }
    label.textContent = text;
    label.hidden = !text || !cursor;
    if (cursor) this.draft.at = lifted(cursor);
    this.dirty = true;
  }

  hideDraft() {
    if (!this.draft) return;
    const { line, dots, label } = this.draft;
    this.scene.remove(line, dots);
    line.geometry.dispose();
    dots.geometry.dispose();
    label.remove();
    this.draft = null;
    this.dirty = true;
  }

  /** The next click on an object (other than `exclude`) goes to `onPick({part, point, normal})`
   * instead of selecting; clicks on empty space still orbit. With `points`, clicks are measuring
   * points (see pickPoint) and picking stays on until cancelled. */
  pickSurface(exclude, onPick, { points = false, plate = false, onMove = null } = {}) {
    this.surfacePick = { exclude, onPick, points: points || plate, plate, onMove };
    this.gizmo.detach();
    this.renderer.domElement.style.cursor = 'crosshair';
  }

  cancelPickSurface() {
    if (!this.surfacePick) return;
    this.surfacePick = null;
    this.renderer.domElement.style.cursor = '';
    this.refreshSelection();
  }

  onPointerDown(e) {
    if (this.edgePick) {
      if (e.button === 0) this.edgePress = { x: e.clientX, y: e.clientY };
      return;
    }
    if (this.surfacePick?.points) {
      // Measuring points are taken on release, so a drag still orbits (even from the plate).
      if (e.button === 0) this.pointPress = { x: e.clientX, y: e.clientY };
      return;
    }
    if (this.surfacePick && e.button === 0) {
      const { exclude, onPick } = this.surfacePick;
      const hit = this.pick(e, exclude);
      if (!hit) return;
      e.stopImmediatePropagation();
      this.cancelPickSurface();
      onPick(hit);
      return;
    }
    if (this.cutPlane) return;   // while cutting, clicks only orbit; the plane has the handles
    if (e.button !== 0 || this.gizmo.dragging || this.gizmo.axis !== null) return;
    const hit = this.pick(e, [], true);
    this.press = { x: e.clientX, y: e.clientY, onPart: !!hit, hit, dragging: false };
    if (!hit) return;   // empty space: let the orbit control have it
    this.orbit.enabled = false;
    this.dispatchEvent(new CustomEvent('pick', { detail: { part: hit.part, additive: e.ctrlKey || e.shiftKey || e.metaKey } }));
    if (this.locked || !this.selection.includes(hit.part)) { this.press.hit = null; return; }
    this.press.plane = new THREE.Plane(new THREE.Vector3(0, 0, 1), -hit.point.z);
    this.press.from = hit.point.clone();
    try { this.renderer.domElement.setPointerCapture(e.pointerId); } catch { /* synthetic events */ }
  }

  onPointerMove(e) {
    if (this.edgePick) {
      if (!e.buttons) this.edgePick.onMove(e);
      return;
    }
    if (this.surfacePick?.onMove && !e.buttons) {
      const hit = this.surfacePick.plate ? this.platePoint(e) : this.pickPoint(e, this.surfacePick.exclude);
      if (hit) this.surfacePick.onMove(hit, e);
    }
    const p = this.press;
    if (!p || !p.hit) return;
    if (!p.dragging) {
      if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < CLICK_SLOP) return;
      p.dragging = true;
      this.gizmo.detach();
      this.beginTransform();
      this.renderer.domElement.style.cursor = 'grabbing';
    }
    const to = this.pointerRay(e).intersectPlane(p.plane, new THREE.Vector3());
    if (!to) return;
    const d = to.sub(p.from);
    if (this.snap) d.set(Math.round(d.x), Math.round(d.y), 0);
    this.applyDelta(new THREE.Matrix4().makeTranslation(d.x, d.y, 0));
  }

  onPointerUp(e) {
    const ep = this.edgePress;
    this.edgePress = null;
    if (ep && this.edgePick && Math.hypot(e.clientX - ep.x, e.clientY - ep.y) < CLICK_SLOP) {
      this.edgePick.onPick(e);
      return;
    }
    const pp = this.pointPress;
    this.pointPress = null;
    if (pp && this.surfacePick?.points && Math.hypot(e.clientX - pp.x, e.clientY - pp.y) < CLICK_SLOP) {
      const sp = this.surfacePick;
      const hit = sp.plate ? this.platePoint(e) : this.pickPoint(e, sp.exclude);
      if (hit) sp.onPick(hit, e);
    }
    const p = this.press;
    this.press = null;
    if (!p) return;
    this.orbit.enabled = true;
    this.renderer.domElement.style.cursor = '';
    if (p.dragging) {
      this.endTransform('move');
    } else if (!p.onPart && Math.hypot(e.clientX - p.x, e.clientY - p.y) < CLICK_SLOP) {
      this.dispatchEvent(new CustomEvent('pick-empty'));
    }
  }
}

/** Union of the parts' exact world-space boxes. */
export function selectionBox(parts) {
  const box = new THREE.Box3();
  for (const p of parts) box.union(p.worldBox());
  return box;
}
