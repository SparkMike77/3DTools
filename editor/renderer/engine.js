// Calls into the engine, one at a time, with a visible label and progress for each, and a
// cancel that really stops the work (the engine process is restarted; see host.js).
// Background jobs (health checks) only run when nothing the user asked for is waiting.
const host = window.host;

const waiting = { user: [], background: [] };
let running = false;
let generation = 0;
let onBusy = () => {};
let onRestart = async () => {};

export function setBusyListener(fn) { onBusy = fn; }
export function setRestartHandler(fn) { onRestart = fn; }

export class Cancelled extends Error {}

// Meshes the engine has returned lately (id -> when), kept by sweep() however they are used: a
// result may still be on its way into the scene, or between the steps of one operation.
const recent = new Map();
const RECENT_MS = 10 * 60 * 1000;

function noteIds(result) {
  const now = Date.now();
  for (const r of Array.isArray(result) ? result : [result]) {
    if (r && typeof r === 'object' && Number.isInteger(r.id) && r.triangles) recent.set(r.id, now);
  }
}

/** Let the engine forget every mesh but `ids` and those it returned lately (in the background,
 * when nothing else is waiting). */
export function sweep(ids) {
  const now = Date.now();
  for (const [id, t] of recent) if (now - t > RECENT_MS) recent.delete(id);
  const keep = new Set([...ids, ...recent.keys()]);
  const done = run('Tidying the engine\'s memory', 'keep', { ids: [...keep] }, { background: true });
  return { keep, done };
}

function clean(err) {
  const msg = String(err?.message || err).replace(/^Error invoking remote method '[^']+': (Error: )?/, '');
  return msg === 'cancelled' ? new Cancelled('cancelled') : new Error(msg);
}

// A job you asked for can have to wait for a background check (a big object's health check takes
// a while) to finish: the status strip shows it waiting then, never nothing.
let backgroundRunning = false;
function report(state) {
  const next = waiting.user.find((j) => j.label);
  if (next && (!state || state.background) && backgroundRunning) {
    onBusy({ label: next.label, progress: null, detail: 'Waiting for a background check to finish' });
    return;
  }
  onBusy(state);
}

async function pump() {
  if (running) return;
  const job = waiting.user.shift() || waiting.background.shift();
  if (!job) return;
  running = true;
  try { await job.start(); } finally { running = false; pump(); }
}

/** Run one engine command after those already queued. `label` is what the status bar shows. */
export function run(label, cmd, args = {}, { background = false } = {}) {
  const gen = generation;
  return new Promise((resolve, reject) => {
    (background ? waiting.background : waiting.user).push({ label: background ? null : label, reject, start: async () => {
      if (gen !== generation) { reject(new Cancelled('cancelled')); return; }
      backgroundRunning = background;
      report({ label, progress: null, background });
      let detail = '';   // what the engine last said it was doing; kept while only the fraction moves
      try {
        const result = await host.call(cmd, args, (progress, said) => {
          if (said) detail = said;
          report({ label, progress, detail, background });
        });
        noteIds(result);
        resolve(result);
      } catch (err) {
        reject(clean(err));
      } finally {
        backgroundRunning = false;
        onBusy(null);
      }
    } });
    if (!background && backgroundRunning) report(null);
    pump();
  });
}

/** Stop the running command and drop everything queued behind it. */
export async function cancel() {
  generation += 1;
  for (const job of [...waiting.user, ...waiting.background]) job.reject(new Cancelled('cancelled'));
  waiting.user.length = waiting.background.length = 0;
  await host.cancel();
}

// The engine restarts empty after a cancel or a crash; restoring its meshes goes before anything else.
host.on('engine-restarted', () => {
  waiting.user.unshift({ reject() {}, start: async () => {
    onBusy({ label: 'Restoring objects in the engine', progress: null });
    try {
      await onRestart((cmd, args) => host.call(cmd, args).catch((err) => { throw clean(err); }));
    } catch (err) {
      console.error('restore failed', err);
    } finally {
      onBusy(null);
    }
  } });
  pump();
});
