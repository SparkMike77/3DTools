// Calls into the engine, with a visible label and progress for each, and a cancel that really
// stops the work (the engine process is restarted; see host.js). What you ask for runs one at a
// time; background jobs (health checks) run alongside, one at a time among themselves, and never
// hold up what you ask for (the engine checks on threads of its own). The listener is told what
// to show: your job if one is running, else the background work, flagged so.
const host = window.host;

const queues = { user: [], background: [] };
const busy = { user: false, background: false };
let generation = 0;
let onBusy = () => {};
let onRestart = async () => {};
let restoring = null;   // while the engine is given its objects back, nothing else is sent

// what each lane is doing now (null when idle)
const now = { user: null, background: null };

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

/** Tell the listener what to show: your job first, else background work (with how many more
 * are queued), else nothing. */
function report() {
  if (now.user) { onBusy({ ...now.user, background: false }); return; }
  if (now.background) {
    const more = queues.background.length;
    onBusy({ ...now.background, background: true, more });
    return;
  }
  onBusy(null);
}

async function pump(lane) {
  if (busy[lane]) return;
  const job = queues[lane].shift();
  if (!job) return;
  busy[lane] = true;
  try {
    if (restoring && !job.restore) await restoring;
    await job.start();
  } finally {
    busy[lane] = false;
    now[lane] = null;
    if (!queues[lane].length) report();   // the next job reports itself: no blink in between
    pump(lane);
  }
}

/** Run one engine command after those already queued in its lane. `label` is what the status
 * strip shows. */
export function run(label, cmd, args = {}, { background = false } = {}) {
  const gen = generation;
  const lane = background ? 'background' : 'user';
  return new Promise((resolve, reject) => {
    queues[lane].push({ reject, start: async () => {
      if (gen !== generation) { reject(new Cancelled('cancelled')); return; }
      now[lane] = { label, progress: null, detail: '' };
      report();
      try {
        const result = await host.call(cmd, args, (progress, said) => {
          now[lane] = { label, progress, detail: said || now[lane]?.detail || '' };
          report();
        });
        noteIds(result);
        resolve(result);
      } catch (err) {
        reject(clean(err));
      }
    } });
    if (background) report();   // a queued check shows in the count at once
    pump(lane);
  });
}

/** Stop the running command and drop everything queued behind it. */
export async function cancel() {
  generation += 1;
  for (const job of [...queues.user, ...queues.background]) job.reject(new Cancelled('cancelled'));
  queues.user.length = queues.background.length = 0;
  await host.cancel();
}

// The engine restarts empty after a cancel or a crash; restoring its meshes goes before anything else.
host.on('engine-restarted', () => {
  let done;
  restoring = new Promise((r) => { done = r; });
  queues.user.unshift({ restore: true, reject() {}, start: async () => {
    now.user = { label: 'Restoring objects in the engine', progress: null, detail: '' };
    report();
    try {
      await onRestart((cmd, args) => host.call(cmd, args).catch((err) => { throw clean(err); }));
    } catch (err) {
      console.error('restore failed', err);
    } finally {
      restoring = null;
      done();
    }
  } });
  pump('user');
});
