// The editor's smoke test: the body of an async function run in the real page by
// run-smoke.ps1 (THREEDTOOLS_EDITOR_SCRIPT), which puts `const TMP = '<a scratch folder>';` in
// front of it. It goes through what nearly everyone does (add, combine, undo, cut, make a part,
// export, open, save, reopen) and returns { ok, failures, steps }.

const E = window.editor;
const failures = [];
const steps = [];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (what, ok, detail = '') => { steps.push(what); if (!ok) failures.push(`${what}${detail ? `: ${detail}` : ''}`); };
const violations = [];
document.addEventListener('securitypolicyviolation', (e) => violations.push(`${e.violatedDirective} ${e.blockedURI}`));

/** Until every part has been health-checked (background), at most `ms`. */
async function checked(ms = 30000) {
  const t = Date.now();
  while (E.parts.some((p) => !p.sketch && !p.health) && Date.now() - t < ms) await wait(200);
  return E.parts.filter((p) => !p.sketch).every((p) => p.health?.valid);
}

if (!E) return { ok: false, failures: ['the page did not start (window.editor is missing)'], steps };
for (let i = 0; i < 50 && !document.querySelector('[data-maker]'); i++) await wait(200);
check('page up, makers listed', !!document.querySelector('[data-maker]'));
check('version shown', /v\d+\.\d+\.\d+/.test(document.querySelector('#version')?.textContent || ''));

// add two shapes, merge them, undo and redo
await E.addShape('box');
await E.addShape('cylinder');
check('two shapes added', E.parts.length === 2, `${E.parts.length} parts`);
check('shapes valid', await checked());
E.setSelection([...E.parts]);
await E.combine('union');
check('merged into one', E.parts.length === 1, `${E.parts.length} parts`);
check('merge valid', await checked());
E.history.undo();
check('undo brings both back', E.parts.length === 2, `${E.parts.length} parts`);
E.history.redo();
check('redo merges again', E.parts.length === 1, `${E.parts.length} parts`);

// cut it in two across the middle
E.setSelection([...E.parts]);
E.startCut();
E.setCutAxis('z');
await E.applyCut();
check('cut into two halves', E.parts.length === 2, `${E.parts.length} parts`);
check('halves valid', await checked());

// a maker
E.showMaker('gear'); await wait(200);
await E.applyMaker();
document.querySelector('#gen-close')?.click();
check('gear made', E.parts.length === 3, `${E.parts.length} parts`);
check('gear valid', await checked());

// export everything as 3MF, and open it again alongside
const out = `${TMP}/smoke.3mf`;
const r = await window.host.call('export', { path: out, items: E.parts.map((p) => p.item()) });
check('exported a 3MF', r?.objects === 3, JSON.stringify(r));
await E.openFiles([out]);
check('the 3MF opens again', E.parts.length === 6, `${E.parts.length} parts`);
check('opened parts valid', await checked());

// save the project, start again, reopen it
E.project.path = `${TMP}/smoke.3dtools`;
check('project saved', await E.saveProject());
const before = E.parts.map((p) => p.name).sort().join('|');
await E.newProject();
check('new project is empty', E.parts.length === 0, `${E.parts.length} parts`);
await E.openProject(`${TMP}/smoke.3dtools`);
check('project reopens with the same parts', E.parts.map((p) => p.name).sort().join('|') === before);
check('reopened parts valid', await checked());

check('no security-policy violations', violations.length === 0, violations.join('; '));
return { ok: failures.length === 0, failures, steps: steps.length };
