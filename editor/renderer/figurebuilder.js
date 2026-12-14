// 3DTools FigureBuilder: the page. One humanoid body per figure, its proportions set by the
// sliders on the left (docs: docs/figurebuilder/). It shares the engine, the 3D view and the look
// with 3DTools (engine.js, viewport.js, host.js, style.css).
//
// Build step 0: the window, the view and the engine; the body and its sliders come next.
import * as THREE from 'three';
import { Viewport } from './viewport.js';
import * as engine from './engine.js';

const host = window.host;
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

// --- view --------------------------------------------------------------------------------------

/** The floor under the figure, mm: wide enough for a full-size body seen from the front. */
const FLOOR = { width: 1000, depth: 1000 };
const vp = new Viewport($('#viewport'));
vp.setPlate(FLOOR.width, FLOOR.depth);
/** Where a full-size standing body will be, mm: the view starts framed on it. */
const STANDING = new THREE.Box3(new THREE.Vector3(-400, -300, 0), new THREE.Vector3(400, 300, 1850));
vp.setView('home', STANDING);

// --- status, busy, messages -------------------------------------------------------------------

let toastTimer = null;
function toast(msg, { error = false, ms = 6000 } = {}) {
  const el = $('#toast');
  el.textContent = msg;
  el.title = msg;
  el.className = error ? 'error' : '';
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, ms);
}

function fail(err) {
  if (err instanceof engine.Cancelled) { toast('Cancelled'); return; }
  console.error(err);
  toast(err.message || String(err), { error: true, ms: 12000 });
}

engine.setBusyListener((state) => {
  $('#busy').hidden = !state;
  if (!state) return;
  $('#busy-label').textContent = state.label;
  $('#busy-label').title = state.detail || '';
  const bar = $('#busy-progress');
  if (state.progress == null) bar.removeAttribute('value');
  else bar.value = state.progress;
});
$('#cancel-btn').addEventListener('click', () => engine.cancel());
host.on('engine-error', (msg) => toast(msg, { error: true, ms: 15000 }));

// --- units ------------------------------------------------------------------------------------

/** Lengths are shown in cm or inches; figures are always kept and saved in metric. */
let units = localStorage.getItem('fb-units') === 'in' ? 'in' : 'cm';
function setUnits(u) {
  units = u;
  localStorage.setItem('fb-units', u);
  for (const b of $$('#units button')) b.classList.toggle('on', b.dataset.units === u);
}
for (const b of $$('#units button')) b.addEventListener('click', () => setUnits(b.dataset.units));
setUnits(units);

// --- the figure (one per window) -------------------------------------------------------------

let changed = false;   // unsaved changes to the figure

/** Ask before unsaved changes are lost: true to go ahead. */
async function dropChanges(what) {
  if (!changed) return true;
  const i = await host.confirm(`${what}?`, 'The figure has unsaved changes.', ['Discard changes', 'Cancel']);
  return i === 0;
}

async function newFigure() {
  if (!(await dropChanges('Start a new figure'))) return;
  changed = false;
  toast('New figures come in the next build step.');
}

async function openFigure() {
  if (!(await dropChanges('Open another figure'))) return;
  toast('Opening figures comes in the next build step.');
}

host.setCloseGuard(() => dropChanges('Close FigureBuilder'));

// --- toolbar ----------------------------------------------------------------------------------

const actions = {
  'open-menu': () => { $('#open-menu').hidden = !$('#open-menu').hidden; },
  'save-menu': () => { $('#save-menu').hidden = !$('#save-menu').hidden; },
  'new-figure': () => { $('#open-menu').hidden = true; newFigure(); },
  'open-figure': () => { $('#open-menu').hidden = true; openFigure(); },
};

document.addEventListener('click', (e) => {
  const b = e.target.closest('button[data-action]');
  const wrap = e.target.closest('.menu-wrap');
  for (const m of $$('.menu')) if (!wrap?.contains(m)) m.hidden = true;
  if (b && !b.disabled && actions[b.dataset.action]) actions[b.dataset.action]();
});

document.addEventListener('keydown', (e) => {
  const ctrl = e.ctrlKey || e.metaKey;
  if (!ctrl) return;
  const k = e.key.toLowerCase();
  if (k === 'n') { e.preventDefault(); newFigure(); }
  else if (k === 'o') { e.preventDefault(); openFigure(); }
});

// --- start -----------------------------------------------------------------------------------

(async () => {
  try {
    const v = await engine.run('Starting the engine', 'info', {});
    $('#version').innerHTML = `<span>FigureBuilder ${v.version}</span><span>${v.commit}${v.dirty ? ' (changed)' : ''}</span>`;
    $('#status-text').textContent = 'Ready';
  } catch (err) {
    $('#status-text').textContent = 'The engine did not start';
    fail(err);
  }
})();

// Debug / automation hook (DevTools console, scripted runs).
window.figurebuilder = { vp, engine, get units() { return units; }, setUnits, newFigure, openFigure };
