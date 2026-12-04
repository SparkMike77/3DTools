// The agent's tools: an AI agent works in this window through `3DTools --mcp` (an MCP server,
// engine/crates/editor/src/mcp.rs), which hands each tool call to the page (agent.rs, event
// "agent-call"). Each tool here does what the buttons do, with the editor's own commands, so the
// person at the computer sees it happen, and every change is an ordinary Undo step.
//
// The tools and their settings are described for the agent in
// engine/crates/editor/src/agent_tools.json; a test there checks every tool has a function here.
//
// Calls run one at a time, after anything the person started has finished. A tool's answer is
// whatever it returns, plus what changed: the parts added (as get_scene describes them), the ids
// of the parts removed, the Undo step it made, and the editor's messages. Messages shown as
// errors make the call fail with them.

import * as THREE from 'three';

const AXES = { x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };
const r3 = (v) => Math.round(v * 1000) / 1000;
const vec = (a) => a.map(r3);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

export function setupAgent(ed) {
  const host = window.host;

  // --- naming parts -------------------------------------------------------------------------

  /** A part opened from a STEP file, or a clear error. */
  function stepPart(ref) {
    const p = find(ref);
    if (p.recipe?.kind !== 'step') throw new Error(`${p.name} was not opened from a STEP file`);
    return p;
  }

  function find(ref) {
    const parts = ed.parts;
    if (typeof ref === 'number' || /^\d+$/.test(ref)) {
      const p = parts.find((q) => q.uid === Number(ref));
      if (p) return p;
      if (typeof ref === 'number') throw new Error(`there is no part ${ref} (get_scene lists them)`);
    }
    const named = parts.filter((p) => p.name === ref);
    if (named.length === 1) return named[0];
    if (named.length > 1) throw new Error(`${named.length} parts are named "${ref}" (ids ${named.map((p) => p.uid).join(', ')}): use an id`);
    const loose = parts.filter((p) => p.name.toLowerCase() === String(ref).toLowerCase());
    if (loose.length === 1) return loose[0];
    throw new Error(`there is no part named "${ref}" (get_scene lists them)`);
  }

  /** The parts named (or the selection), checked: at least `min`, solids only if `solids`, none locked. */
  function pick(refs, { min = 1, solids = false } = {}) {
    const parts = [...new Set(refs === undefined || refs === null ? ed.selection : refs.map(find))];
    if (parts.length < min) {
      throw new Error(refs ? `this needs at least ${min} parts` : 'say which parts (ids or names), or select some first');
    }
    const locked = parts.filter((p) => p.locked);
    if (locked.length) throw new Error(`${locked.map((p) => p.name).join(', ')} ${locked.length > 1 ? 'are' : 'is'} locked in the editor`);
    if (solids) {
      const flat = parts.filter((p) => p.sketch);
      if (flat.length) throw new Error(`${flat.map((p) => p.name).join(', ')} ${flat.length > 1 ? 'are 2D shapes' : 'is a 2D shape'}: this works on solids`);
    }
    return parts;
  }

  /** A part as get_scene describes it. */
  function describe(p) {
    const b = p.worldBox();
    const size = b.getSize(new THREE.Vector3());
    const out = { id: p.uid, name: p.name, type: p.sketch ? '2d' : 'solid' };
    if (!p.sketch) out.triangles = p.triangles;
    Object.assign(out, {
      min: vec(b.min.toArray()), max: vec(b.max.toArray()), size: vec(size.toArray()),
      center: vec(b.getCenter(new THREE.Vector3()).toArray()),
    });
    if (!p.sketch) out.health = p.health ? (p.health.valid ? 'valid' : p.health.summary) : 'not checked yet';
    if (p.recipe?.kind === 'maker') out.maker = p.recipe.maker;
    if (p.recipe?.kind === 'step') out.step = { file: p.recipe.file, holes: (p.recipe.found || []).length, rounded_edges: (p.recipe.rounds || []).length };
    for (const k of ['hidden', 'locked', 'group']) if (p[k]) out[k] = p[k];
    return out;
  }

  // --- moving things ------------------------------------------------------------------------

  /** Apply `m` (world space) to the parts as one step; parts that stood on the plate are set back
   * on it when that is the editor's setting and `settle`. */
  function transform(label, parts, m, settle = false) {
    const before = parts.map((p) => p.mesh.matrix.clone());
    const startBox = ed.selectionBox(parts);
    for (const p of parts) p.setMatrix(new THREE.Matrix4().multiplyMatrices(m, p.mesh.matrix));
    const fix = settle ? ed.settle(parts, startBox) : null;
    if (fix) for (const p of parts) p.setMatrix(new THREE.Matrix4().multiplyMatrices(fix, p.mesh.matrix));
    ed.history.push(ed.transformCmd(label, parts, before, parts.map((p) => p.mesh.matrix.clone())));
    ed.setSelection(parts);
  }

  const point = (a, what) => {
    if (!Array.isArray(a) || a.length !== 3 || !a.every(Number.isFinite)) throw new Error(`${what} must be three numbers [x, y, z]`);
    return new THREE.Vector3(...a);
  };

  /** A part from an engine generator (text, gear, thread), onto the plate, as the dialogs make them. */
  async function generate(cmd, args, label) {
    await ed.editOp(async () => {
      const r = await ed.engine.run(`Making ${label.toLowerCase()}`, cmd, args);
      const part = ed.Part.fromEngine(r, { matrix: ed.translation(...r.center) });
      ed.placeOnPlate([part]);
      ed.doCmd(ed.replaceCmd(`Add ${label}`, [], [part]));
      ed.checkHealth([part]);
    });
  }

  // --- makers -------------------------------------------------------------------------------

  async function makerList() {
    if (!ed.makers.list.length) await ed.loadMakers();
    if (!ed.makers.list.length) throw new Error('the makers could not be read from the engine');
    return ed.makers.list;
  }

  async function maker(id) {
    const list = await makerList();
    const m = list.find((x) => x.id === id) || list.find((x) => x.name.toLowerCase() === String(id).toLowerCase());
    if (!m) throw new Error(`there is no maker "${id}" (list_makers lists them)`);
    return m;
  }

  // --- the tools ----------------------------------------------------------------------------

  const tools = {
    get_scene: () => ({
      parts: ed.parts.map(describe),
      selection: ed.selection.map((p) => p.uid),
      project: { path: ed.project.path, unsaved: ed.unsaved() },
      plate: { width: ed.vp.plateSize.width, depth: ed.vp.plateSize.depth },
      keep_on_plate: ed.keepOnPlate,
      undo: ed.history.undoLabel ?? null,
      redo: ed.history.redoLabel ?? null,
    }),

    screenshot: ({ view = 'current', parts } = {}) => {
      const vp = ed.vp;
      if (view !== 'current') {
        const framed = parts ? pick(parts) : ed.parts.filter((p) => !p.hidden);
        vp.setView(view, ed.selectionBox(framed));
      }
      const canvas = vp.renderer.domElement;
      if (!canvas.width || !canvas.height) throw new Error('the 3D view is not showing (is the window minimised?)');
      vp.orbit.update();
      vp.renderer.render(vp.scene, vp.camera);   // and copied at once, before the browser clears it
      // the view is drawn see-through over the page's background: put that colour behind it
      const out = Object.assign(document.createElement('canvas'), { width: canvas.width, height: canvas.height });
      const ctx = out.getContext('2d');
      let bg = 'transparent';
      for (let el = canvas; el && /transparent|rgba\(0, 0, 0, 0\)/.test(bg); el = el.parentElement) bg = getComputedStyle(el).backgroundColor;
      ctx.fillStyle = /transparent|rgba\(0, 0, 0, 0\)/.test(bg) ? '#1d2026' : bg;
      ctx.fillRect(0, 0, out.width, out.height);
      ctx.drawImage(canvas, 0, 0);
      const url = out.toDataURL('image/png');
      return { view, width: canvas.width, height: canvas.height, image: url.slice(url.indexOf(',') + 1) };
    },

    open_files: async ({ paths }) => {
      if (paths.some((p) => /\.3dtools$/i.test(p))) throw new Error('that is a project: use open_project');
      await ed.openFiles(paths);
    },

    add_shape: async ({ kind, settings = {}, name }) => {
      await ed.editOp(async () => {
        const data = await ed.engine.run(`Adding ${kind}`, 'shape', { kind, params: settings });
        const part = ed.Part.fromEngine(data, { matrix: ed.translation(...data.center), name });
        ed.placeOnPlate([part]);
        ed.doCmd(ed.replaceCmd(`Add ${part.name}`, [], [part]));
        ed.checkHealth([part]);
      });
    },

    add_text: async ({ text, font = 'Arial', style = 'Bold', size = 10, depth = 2, spacing = 0, align = 'center' }) => {
      if (!text.trim()) throw new Error('the text is empty');
      await generate('text', { text, family: font, style, size, depth, spacing, align }, `Text "${text.trim().slice(0, 20)}"`);
    },

    add_gear: async ({ type, settings = {} }) => {
      await generate('gear', { type, params: settings }, { spur: 'Gear', rack: 'Rack', worm: 'Worm', worm_wheel: 'Worm wheel' }[type]);
    },

    add_thread: async ({ type, settings = {} }) => {
      const params = { ...settings };
      const d = params.diameter ?? 8;
      if (params.pitch === undefined && ed.ISO_PITCH[d]) params.pitch = ed.ISO_PITCH[d];
      const name = type === 'socket' ? `M${r3(d)}x${r3(params.length ?? 20)} cap screw` : `M${r3(d)} ${type}`;
      await generate('thread', { type, params }, name);
    },

    list_makers: async ({ search } = {}) => {
      const s = search?.toLowerCase();
      const firstSentence = (t) => (t || '').split(/(?<=\.)\s/)[0];
      const makers = (await makerList())
        .filter((m) => !s || [m.id, m.name, m.group, m.help].some((t) => t?.toLowerCase().includes(s)))
        .map((m) => ({ id: m.id, name: m.name, group: m.group, about: firstSentence(m.help), ...(m.parts.length > 1 ? { parts: m.parts } : {}) }));
      return { makers };
    },

    describe_maker: async ({ maker: id }) => {
      const m = await maker(id);
      return { id: m.id, name: m.name, group: m.group, help: m.help, parts: m.parts, settings: m.params };
    },

    list_holes: ({ part }) => {
      const p = stepPart(part);
      const r = p.recipe;
      return {
        part: p.uid, file: r.file, fineness: r.fineness,
        holes: (r.found || []).map((h) => ({
          id: h.id, diameter: h.diameter, printed: r.holes?.[h.id] ?? h.diameter, depth: r3(h.depth),
          through: h.through, ends: h.ends, resizable: h.resizable,
        })),
      };
    },

    list_rounded_edges: ({ part }) => {
      const p = stepPart(part);
      const r = p.recipe;
      return {
        part: p.uid,
        rounded_edges: (r.rounds || []).map((f) => {
          const e = {
            id: f.id, kind: f.kind, radius: f.variable ? f.variable : f.radius,
            now: r.fillets?.[f.id] ?? (f.variable ? 'variable' : f.radius), side: f.convex ? 'outside edge' : 'inside corner',
            length: r3(f.length), resizable: f.resizable, max_radius: f.max_radius,
          };
          if (f.toward) e.along = f.toward;
          if (f.members > 1) Object.assign(e, { set: f.group, meets_corners: true });
          if (f.taper) e.can_taper = true;
          return e;
        }),
      };
    },

    list_flat_faces: async ({ part, limit = 40 }) => {
      const p = stepPart(part);
      const r = p.recipe;
      const source = ed.stepSource(r.source);
      const faces = await ed.engine.run('Listing the flat faces', 'step_faces', { source, solid: r.solid, file: r.file });
      // into the scene: the part's placement, after its centre
      const [x0, y0, z0] = p.genCenter;
      const m = p.mesh.matrix.clone().multiply(ed.translation(-x0, -y0, -z0));
      const nm = new THREE.Matrix3().getNormalMatrix(m);
      return {
        part: p.uid,
        count: faces.length,
        faces: faces.slice(0, limit).map((f) => ({
          id: f.id, area: r3(f.area), moved: r.faces?.[f.id] ?? 0,
          normal: vec(new THREE.Vector3(...f.normal).applyMatrix3(nm).normalize().toArray()),
          center: vec(new THREE.Vector3(...f.center).applyMatrix4(m).toArray()),
        })),
      };
    },

    edit_step_part: async ({ part, fineness, holes = {}, every_hole, fillets = {}, faces = {}, stretch }) => {
      const p = stepPart(part);
      const r = p.recipe;
      const found = new Map((r.found || []).map((h) => [h.id, h]));
      const sizes = { ...r.holes };
      if (every_hole !== undefined) {
        for (const h of found.values()) if (h.resizable) sizes[h.id] = Math.max(0, h.diameter + every_hole);
      }
      for (const [id, d] of Object.entries(holes)) {
        const h = found.get(String(id));
        if (!h) throw new Error(`${p.name} has no hole ${id}; list_holes lists them`);
        if (!h.resizable && Math.abs(d - h.diameter) > 1e-9) throw new Error(`hole ${id} cannot be resized: an end of it is not flat and square to it`);
        sizes[h.id] = d;
      }
      for (const [id, d] of Object.entries(sizes)) if (Math.abs(d - (found.get(id)?.diameter ?? NaN)) <= 1e-9) delete sizes[id];
      const rounds = new Map((r.rounds || []).map((f) => [f.id, f]));
      const radii = { ...r.fillets };
      for (const [id, rad] of Object.entries(fillets)) {
        const f = rounds.get(String(id));
        if (!f) throw new Error(`${p.name} has no rounded edge ${id}; list_rounded_edges lists them`);
        if (Array.isArray(rad) && !(rad.length === 2 && f.taper)) {
          throw new Error(`rounded edge ${id}: ${f.taper ? 'a taper is [from, to]' : 'only a straight round between two flat ends can taper'}`);
        }
        radii[f.id] = Array.isArray(rad) && Math.abs(rad[0] - rad[1]) <= 1e-9 ? rad[0] : rad;
      }
      for (const [id, rad] of Object.entries(radii)) {
        const f = rounds.get(id);
        if (f && !f.variable && !Array.isArray(rad) && Math.abs(rad - f.radius) <= 1e-9) delete radii[id];
      }
      const moves = { ...r.faces, ...Object.fromEntries(Object.entries(faces).map(([id, d]) => [String(id), d])) };
      for (const [id, d] of Object.entries(moves)) if (d === 0) delete moves[id];
      if (fineness === undefined && every_hole === undefined && ![holes, fillets, faces].some((o) => Object.keys(o).length)) {
        throw new Error("give 'fineness', 'holes', 'every_hole', 'fillets' or 'faces'");
      }
      await ed.remakeStep(p, { fineness: fineness ?? r.fineness, holes: sizes, fillets: radii, faces: moves, stretch: stretch ?? r.stretch !== false });
    },

    make: async ({ maker: id, settings = {}, update }) => {
      let m, params, old = null;
      if (update !== undefined) {
        old = find(update);
        if (old.recipe?.kind !== 'maker') throw new Error(`${old.name} was not made by a maker`);
        m = await maker(old.recipe.maker);
        params = { ...old.recipe.params, ...settings };
      } else {
        if (!id) throw new Error('say which maker (list_makers lists them)');
        m = await maker(id);
        params = { ...settings };
      }
      const keys = new Set(m.params.map((p) => p.key));
      const unknown = Object.keys(settings).filter((k) => !keys.has(k));
      if (unknown.length) throw new Error(`${m.name} has no setting ${unknown.join(', ')}; its settings are ${[...keys].join(', ')}`);
      await ed.runMaker(m, params, old);
    },

    move: ({ parts, by, to, anchor = 'bottom' }) => {
      const ps = pick(parts);
      if (!by === !to) throw new Error("give either 'by' or 'to'");
      let d;
      if (by) d = point(by, 'by');
      else {
        const box = ed.selectionBox(ps);
        const from = box.getCenter(new THREE.Vector3());
        if (anchor === 'bottom') from.z = box.min.z;
        d = point(to, 'to').sub(from);
      }
      transform('Move', ps, ed.translation(d.x, d.y, d.z));
    },

    rotate: ({ parts, axis, degrees, about }) => {
      const ps = pick(parts);
      if (axis !== 'z' && ps.some((p) => p.sketch)) throw new Error('2D shapes only turn about Z (they lie on the plate)');
      const c = about ? point(about, 'about') : ed.selectionBox(ps).getCenter(new THREE.Vector3());
      const turn = new THREE.Matrix4().makeRotationAxis(new THREE.Vector3(...AXES[axis]), THREE.MathUtils.degToRad(degrees));
      transform(`Rotate ${r3(degrees)}° about ${axis.toUpperCase()}`, ps, ed.about(c, turn), true);
    },

    scale: ({ parts, factor, size }) => {
      const ps = pick(parts);
      if ((factor === undefined) === (size === undefined)) throw new Error("give either 'factor' or 'size'");
      const box = ed.selectionBox(ps);
      const now = box.getSize(new THREE.Vector3()).toArray();
      let f;
      if (factor !== undefined) f = Array.isArray(factor) ? factor : [factor, factor, factor];
      else {
        const given = size.map((s, i) => (s === null || s === undefined || !(now[i] > 1e-9) ? null : s / now[i]));
        const known = given.filter((x) => x !== null);
        if (!known.length) throw new Error('give at least one size (for a side the parts have)');
        const avg = known.reduce((a, b) => a + b, 0) / known.length;
        f = given.map((x) => x ?? avg);
      }
      if (!f.every((x) => Number.isFinite(x) && x > 0)) throw new Error('scale factors must be more than 0 (mirroring is not done by scaling here)');
      if (ps.some((p) => p.sketch)) f[2] = 1;
      transform('Scale', ps, ed.about(box.getCenter(new THREE.Vector3()), new THREE.Matrix4().makeScale(...f)), true);
    },

    drop_to_plate: ({ parts }) => {
      const ps = pick(parts);
      ed.transformSelection('Drop to plate', (p) => ed.translation(0, 0, -p.worldBox().min.z), ps);
    },

    combine: async ({ op, parts, keep_cutters = false }) => {
      const ps = pick(parts, { min: 2 });
      await ed.combine(op, ps, op === 'subtract' && keep_cutters);
    },

    cut: async ({ parts, axis, at, keep = 'both' }) => {
      const ps = pick(parts, { solids: true });
      const normal = new THREE.Vector3(...AXES[axis]);
      const p = ed.selectionBox(ps).getCenter(new THREE.Vector3());
      if (at !== undefined) p.setComponent('xyz'.indexOf(axis), at);
      await ed.cutParts(ps, p, normal, keep);
    },

    repair: async ({ parts }) => ed.repair(pick(parts, { solids: true })),

    simplify: async ({ parts, ratio }) => {
      if (!(ratio > 0 && ratio < 1)) throw new Error('ratio is the share of triangles to keep, between 0 and 1');
      await ed.simplify(pick(parts, { solids: true }), ratio);
    },

    separate: async ({ parts }) => ed.separate(pick(parts, { solids: true })),

    hull: async ({ parts }) => ed.hull(pick(parts)),

    duplicate: ({ parts, count = 1, offset }) => {
      const ps = pick(parts);
      const box = ed.selectionBox(ps);
      const step = offset ? point(offset, 'offset') : new THREE.Vector3(box.max.x - box.min.x + 5, 0, 0);
      const copies = [];
      for (let k = 1; k <= count; k++) {
        const move = ed.translation(step.x * k, step.y * k, step.z * k);
        const these = ps.map((p) => ed.copyPart(p, move.clone().multiply(p.mesh.matrix), p.name.endsWith(' copy') ? p.name : undefined));
        ed.regroup(ps, these);
        copies.push(...these);
      }
      ed.doCmd(ed.replaceCmd(count > 1 ? `Duplicate ×${count}` : 'Duplicate', [], copies));
    },

    delete: ({ parts }) => {
      const ps = pick(parts);
      ed.doCmd(ed.replaceCmd(ps.length === 1 ? `Delete ${ps[0].name}` : `Delete ${ps.length} objects`, ps, []));
    },

    rename: ({ part, name }) => {
      const p = find(part);
      const before = p.name;
      if (before === name) return;
      ed.doCmd({
        label: `Rename to ${name}`,
        redo() { p.name = name; ed.setSelection([p]); },
        undo() { p.name = before; ed.setSelection([p]); },
      });
    },

    select: ({ parts }) => {
      ed.setSelection(parts.length ? pick(parts) : []);
      return { selection: ed.selection.map((p) => p.uid) };
    },

    undo: ({ steps = 1 } = {}) => {
      const undone = [];
      for (let i = 0; i < steps; i++) {
        const cmd = ed.history.undo();
        if (!cmd) break;
        undone.push(cmd.label);
      }
      if (!undone.length) throw new Error('there is nothing to undo');
      return { undone };
    },

    redo: ({ steps = 1 } = {}) => {
      const redone = [];
      for (let i = 0; i < steps; i++) {
        const cmd = ed.history.redo();
        if (!cmd) break;
        redone.push(cmd.label);
      }
      if (!redone.length) throw new Error('there is nothing to redo');
      return { redone };
    },

    check: async ({ parts }) => {
      const ps = parts ? pick(parts, { solids: true }) : ed.parts.filter((p) => !p.sketch);
      const out = [];
      for (const p of ps) {
        const h = await ed.engine.run(`Checking ${p.name}`, 'diagnose', { id: p.pyId });
        ed.health.set(p.pyId, h);
        out.push({ id: p.uid, name: p.name, valid: h.valid, shells: h.shells, summary: h.summary });
      }
      ed.refresh();
      return { checks: out };
    },

    export: async ({ path, parts }) => {
      if (!/\.(3mf|stl)$/i.test(path)) throw new Error('the path must end .3mf or .stl');
      if (!/^([a-zA-Z]:[\\/]|\\\\|\/)/.test(path)) throw new Error('give a full path (C:\\...)');
      const ps = parts ? pick(parts, { solids: true }) : ed.parts.filter((p) => !p.sketch && !p.hidden);
      if (!ps.length) throw new Error('there are no solids to export');
      return ed.engine.run('Exporting', 'export', { path, items: ps.map((p) => p.item()) });
    },

    save_project: async ({ path } = {}) => {
      if (path !== undefined && !/\.3dtools$/i.test(path)) throw new Error('the path must end .3dtools');
      if (path === undefined && !ed.project.path) throw new Error('the project has not been saved yet: give a path');
      const was = ed.project.path;
      if (path !== undefined) ed.project.path = path;
      if (!(await ed.saveProject())) {
        ed.project.path = was;
        throw new Error('the project was not saved');
      }
      return { saved: ed.project.path };
    },

    open_project: async ({ path, discard_unsaved = false }) => {
      if (ed.unsaved() && ed.parts.length && !discard_unsaved) {
        throw new Error('the project open now has unsaved changes: save_project first, or ask the person whether to throw them away (then discard_unsaved: true)');
      }
      await ed.editOp(async () => {
        const parts = await ed.loadProject(path);
        ed.resetScene(parts, path);
        ed.checkHealth(parts);
      });
      if (ed.project.path !== path) throw new Error(`${path} was not opened`);
      return { opened: path, parts: ed.parts.map(describe) };
    },

    new_project: ({ discard_unsaved = false } = {}) => {
      if (ed.unsaved() && ed.parts.length && !discard_unsaved) {
        throw new Error('the project open now has unsaved changes: save_project first, or ask the person whether to throw them away (then discard_unsaved: true)');
      }
      ed.resetScene([], null);
      return { started: 'an empty project' };
    },

    close_editor: ({ discard_unsaved = false } = {}) => {
      if (ed.unsaved() && ed.parts.length && !discard_unsaved) {
        throw new Error('the project open now has unsaved changes: save_project first, or ask the person whether to throw them away (then discard_unsaved: true)');
      }
      closing = true;   // once the answer has gone
      return { closed: true };
    },
  };

  let closing = false;

  // Tools that only look: no "nothing changed" note for these.
  const LOOKS = new Set(['get_scene', 'screenshot', 'list_makers', 'describe_maker', 'list_holes', 'list_rounded_edges', 'list_flat_faces', 'check', 'export', 'select', 'save_project', 'close_editor']);

  async function run(tool, args) {
    const fn = tools[tool];
    if (!fn) throw new Error(`there is no tool "${tool}"`);
    for (let t = Date.now(); ed.editing; ) {   // something the person started: let it finish
      if (Date.now() - t > 10 * 60 * 1000) throw new Error('the editor has been busy for 10 minutes; try again later');
      await wait(100);
    }
    const messages = [];
    const listen = (e) => messages.push(e.detail);
    window.addEventListener('editor-toast', listen);
    const before = new Set(ed.parts);
    const at = ed.history.at;
    let result;
    try {
      result = await fn(args || {});
    } finally {
      window.removeEventListener('editor-toast', listen);
    }
    const errors = messages.filter((m) => m.error).map((m) => m.msg);
    if (errors.length) throw new Error(errors.join('; '));
    const out = result && typeof result === 'object' && !Array.isArray(result) ? { ...result } : result === undefined ? {} : { result };
    const added = ed.parts.filter((p) => !before.has(p));
    const removed = [...before].filter((p) => !ed.parts.includes(p));
    if (ed.history.at.parent === at) out.step = ed.history.at.label;   // a new Undo step
    if (added.length && !out.parts) out.added = added.map(describe);
    if (removed.length) out.removed = removed.map((p) => p.uid);
    if (messages.length) out.messages = messages.map((m) => m.msg);
    if (!LOOKS.has(tool) && ed.history.at === at && !added.length && !removed.length && !('started' in out)) out.note = 'nothing changed';
    return out;
  }

  // The window sends a call again until the page says it has it: each is done once.
  let queue = Promise.resolve();
  const taken = new Set();
  const listening = host.on('agent-call', ({ call, tool, args }) => {
    host.agentReceived(call).catch(() => {});
    if (taken.has(call)) return;
    taken.add(call);
    queue = queue.then(async () => {
      let reply;
      try {
        reply = { result: await run(tool, args) };
      } catch (err) {
        reply = { error: String(err?.message ?? err) };
      }
      await host.agentReply(call, reply).catch((err) => console.error('agent reply', err));
      if (closing) setTimeout(() => host.exit(), 200);
    });
  });
  // ready only once the listener is in place: a call sent before that would be lost
  listening.then(() => host.agentReady()).catch((err) => console.error('agent', err));
}
