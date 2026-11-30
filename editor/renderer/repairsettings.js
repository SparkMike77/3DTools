// Repair settings: how hard Repair tries, how far it may move the surface, and whether Boolean and
// Cut repair what they need to by themselves. One app-wide set, kept between runs (the last used),
// sent with every request that may repair. The names are the engine's (sidecar RepairOpts); an
// empty number box sends null, the engine's automatic value.

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];
const KEY = 'repair-settings';

const DEFAULTS = {
  weld: null,
  max_deviation: null,
  coarse_weld: true, coarse_weld_max: null, coarse_weld_steps: 4,
  flatten: true, flatten_max: null, flatten_start: null, flatten_passes: 1, flatten_weld_steps: 3,
  before_boolean: true, before_cut: true,
};

const PRESETS = {
  default: {},
  // nothing that moves the surface more than a hundredth of a millimetre
  precise: { max_deviation: 0.01 },
  // try much harder, wherever it ends up
  work: {
    coarse_weld_max: 0.05, coarse_weld_steps: 6,
    flatten_max: 0.1, flatten_start: 0.01, flatten_passes: 3, flatten_weld_steps: 4,
  },
};

const NUMBERS = ['weld', 'max_deviation', 'coarse_weld_max', 'coarse_weld_steps', 'flatten_max', 'flatten_start', 'flatten_passes', 'flatten_weld_steps'];
const FLAGS = ['coarse_weld', 'flatten', 'before_boolean', 'before_cut'];

let settings = load();

function load() {
  let saved = {};
  try { saved = JSON.parse(localStorage.getItem(KEY)) || {}; } catch { /* first run */ }
  const out = { ...DEFAULTS };
  for (const k of Object.keys(DEFAULTS)) if (k in saved) out[k] = saved[k];
  return out;
}

function save() {
  try { localStorage.setItem(KEY, JSON.stringify(settings)); } catch { /* not kept */ }
}

/** The settings to send with a request (a copy). */
export function repairSettings() {
  return { ...settings };
}

function show() {
  for (const k of NUMBERS) $(`#rs-${k}`).value = settings[k] ?? '';
  for (const k of FLAGS) $(`#rs-${k}`).checked = settings[k];
  refresh();
}

function refresh() {
  for (const el of $$('[data-rs-for]')) {
    const on = settings[el.dataset.rsFor];
    for (const input of el.querySelectorAll('input')) input.disabled = !on;
    el.classList.toggle('off', !on);
  }
  $('#rs-flatten_start').disabled = !settings.flatten || settings.flatten_passes <= 1;
  for (const el of $$('[data-rs-warn]')) el.hidden = settings[el.dataset.rsWarn];
  // the way in says so when Boolean or Cut will not repair by themselves
  const off = [!settings.before_boolean && 'Boolean', !settings.before_cut && 'Cut'].filter(Boolean);
  const btn = $('#repair-settings-btn');
  btn.classList.toggle('warn', off.length > 0);
  btn.title = off.length
    ? `Repair settings: automatic repair before ${off.join(' and ')} is switched off`
    : 'Repair settings: how hard Repair tries, how far it may move the surface, and whether Boolean and Cut repair by themselves';
}

function read(el) {
  const k = el.id.slice(3);
  if (FLAGS.includes(k)) {
    settings[k] = el.checked;
  } else {
    const x = el.value.trim() === '' ? null : Number(el.value);
    if (x !== null && !(Number.isFinite(x) && x > 0)) return; // the engine would refuse it
    const whole = k.endsWith('_steps') || k.endsWith('_passes');
    settings[k] = !whole ? x : x === null ? DEFAULTS[k] : Math.min(k.endsWith('_passes') ? 10 : 20, Math.max(1, Math.round(x)));
  }
  save();
  refresh();
}

export function repairSettingsOpen() {
  return !$('#repair-dialog').hidden;
}

export function showRepairSettings() {
  show();
  $('#repair-dialog').hidden = false;
}

export function hideRepairSettings() {
  $('#repair-dialog').hidden = true;
  show(); // a box left half-typed shows what is kept
}

export function setupRepairSettings() {
  for (const el of $$('#repair-dialog input')) {
    el.addEventListener(el.type === 'checkbox' ? 'change' : 'input', () => read(el));
    el.addEventListener('change', () => { if (el.type !== 'checkbox') show(); }); // tidy the box
    el.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') hideRepairSettings();
      e.stopPropagation();
    });
  }
  for (const b of $$('[data-rs-preset]')) {
    b.addEventListener('click', () => {
      // Defaults resets everything; the others only how hard repair tries
      const keep = b.dataset.rsPreset === 'default' ? {} : { before_boolean: settings.before_boolean, before_cut: settings.before_cut };
      settings = { ...DEFAULTS, ...keep, ...PRESETS[b.dataset.rsPreset] };
      save();
      show();
    });
  }
  $('#repair-close').addEventListener('click', hideRepairSettings);
  show();
}
