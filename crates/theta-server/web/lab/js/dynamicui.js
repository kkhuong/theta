// The dynamic sizing dialog of the Lab viewer: settings, progress of the wide solve, and the
// start of the final one. See dynamic.js for how the sizes are chosen.

import { h } from '../../js/dom.js';
import { fmt, toast } from '../../studio/js/ui.js';
import { cardFace, cardsOf } from './board.js';
import { CATEGORIES, DEFAULT_CANDIDATES, EFFORT, dynamicSizing } from './dynamic.js';

const readPref = (key, fallback) => { try { const v = JSON.parse(localStorage.getItem(key)); return v ?? fallback; } catch { return fallback; } };
const writePref = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* refused */ } };

function sizesText(list) { return list.join(', '); }
function parseSizes(text, name) {
  const out = [];
  for (const t of String(text).split(/[,\s]+/).filter(Boolean)) {
    const n = Number(t.replace('%', ''));
    if (!(n > 0 && n <= 1000)) throw new Error(`${name}: "${t}" is not a size in percent of the pot.`);
    out.push(n);
  }
  return [...new Set(out)].sort((a, b) => a - b);
}

/**
 * Opens the dialog for a flop solve with dynamic sizing. `args` is the flop solve without sizes
 * (flopArgs), `spot` the solution on screen, `onSolve(spot)` starts the final solve.
 */
export function openDynamicDialog({ args, spot, onSolve }) {
  const flop = args.subtree.board;
  const saved = readPref('lab.dynamic', {});
  const settings = {
    keep: saved.keep || 2,
    effort: saved.effort || 'standard',
    hands: saved.hands || 'grouped',
    candidates: { ...DEFAULT_CANDIDATES, ...(saved.candidates || {}) },
  };
  const back = h('div', { class: 'lab-modal-back' });
  const close = h('button', { type: 'button', class: 'lab-modal-x', 'aria-label': 'Close' }, '✕');
  const seg = (label, options, value, onPick) => {
    const box = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': label });
    for (const [v, text] of options) {
      const b = h('button', { type: 'button', role: 'radio', 'aria-checked': String(v === value) }, text);
      b.addEventListener('click', () => { for (const x of box.children) x.setAttribute('aria-checked', String(x === b)); onPick(v); });
      box.append(b);
    }
    return box;
  };
  const inputs = {};
  const candBox = h('details', { class: 'advanced' },
    h('summary', null, h('strong', null, 'Candidate sizes'), h('span', { class: 'muted small' }, ' The sizes tried, in percent of the pot. More sizes: a bigger first solve.')),
    h('div', { class: 'form-grid' }, CATEGORIES.map(([cat, label]) => {
      const input = h('input', { type: 'text', value: sizesText(settings.candidates[cat]), spellcheck: false });
      inputs[cat] = input;
      return h('label', { class: 'lab-field' }, h('span', null, label), input);
    })));
  const status = h('div', { class: 'lab-dyn-status', hidden: true });
  const bar = h('div', { class: 'lab-progress indeterminate' }, h('div'));
  const statusText = h('span');
  status.append(bar, statusText);
  const start = h('button', { type: 'button', class: 'lab-continue' }, 'Find the sizes');
  const cancel = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Cancel');
  let running = false;
  let stop = false;

  const dialog = h('div', { class: 'lab-modal', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Dynamic sizing' },
    close,
    h('div', { class: 'lab-dyn-title' }, h('h2', null, 'Dynamic sizing'), h('div', { class: 'lab-board' }, cardsOf(flop).map((c) => cardFace(c, { size: 'm' })))),
    h('p', { class: 'lab-modal-sub' }, 'The solver plays this flop with many bet and raise sizes, keeps the ones that matter most on each street, and solves again with only those.'),
    h('div', { class: 'lab-dyn-row' }, h('span', null, 'Sizes to keep per street'), seg('Sizes to keep', [[1, '1'], [2, '2'], [3, '3']], settings.keep, (v) => { settings.keep = v; })),
    h('div', { class: 'lab-dyn-row' }, h('span', null, 'Effort'), seg('Effort', [['quick', 'Quick'], ['standard', 'Standard'], ['thorough', 'Thorough']], settings.effort, (v) => { settings.effort = v; })),
    h('div', { class: 'lab-dyn-row' }, h('span', null, 'Hands on the turn'), seg('Hands on the turn', [['grouped', 'Grouped'], ['turn', 'Every hand exact']], settings.hands === 'turn' ? 'turn' : 'grouped', (v) => { settings.hands = v; })),
    h('p', { class: 'lab-note' }, 'On the flop every hand is solved on its own. On the turn and river similar hands share a strategy, which keeps the tree small; "Every hand exact" solves each hand on its own on the turn too, for many times the memory (checked before it starts). The river stays grouped: exact rivers from the flop would need far more memory still.'),
    candBox,
    h('p', { class: 'lab-note' }, `The solution on screen (${spot.name}) is replaced by the flop solve. Save it first if you want to come back to it.`),
    status,
    h('div', { class: 'lab-modal-foot' }, h('span', { class: 'grow' }), cancel, start));
  dialog.style.width = 'min(640px, calc(100vw - 32px))';
  back.append(dialog);
  document.body.append(back);

  const onKey = (e) => { if (e.key === 'Escape' && !running) finish(); };
  document.addEventListener('keydown', onKey);
  function finish() { document.removeEventListener('keydown', onKey); back.remove(); }
  close.addEventListener('click', () => { if (running) stop = true; finish(); });
  cancel.addEventListener('click', () => { if (running) { stop = true; cancel.disabled = true; cancel.textContent = 'Stopping'; } else finish(); });

  start.addEventListener('click', async () => {
    let candidates;
    try {
      candidates = Object.fromEntries(CATEGORIES.map(([cat, label]) => [cat, parseSizes(inputs[cat].value, label)]));
    } catch (e) {
      toast(e.message, 'error');
      return;
    }
    writePref('lab.dynamic', { keep: settings.keep, effort: settings.effort, hands: settings.hands, candidates });
    running = true;
    start.disabled = true;
    cancel.textContent = 'Stop';
    status.hidden = false;
    const samples = EFFORT[settings.effort];
    try {
      const found = await dynamicSizing({
        args, candidates, keep: settings.keep, samples,
        cancelled: () => stop,
        onProgress: ({ fraction, text }) => {
          bar.classList.toggle('indeterminate', fraction == null);
          bar.firstChild.style.width = fraction == null ? '' : `${Math.round(fraction * 100)}%`;
          statusText.textContent = text;
        },
      });
      finish();
      const grouping = settings.hands === 'turn' ? 'perfect,perfect,strict' : null;
      const finalArgs = grouping ? { ...found.finalArgs, abstraction: grouping } : found.finalArgs;
      onSolve({
        ...spot,
        memoryChecked: false,
        open: undefined,
        name: `${spot.name}, flop ${cardsOf(flop).map((c) => c[0] + { s: '♠', h: '♥', d: '♦', c: '♣' }[c[1]]).join(' ')}`,
        args: finalArgs,
        engine: 'monte_carlo',
        iterations: samples,
        targetCi: undefined,
        dynamic: { flop, keep: settings.keep, hands: settings.hands, candidates, chosen: found.chosen, table: found.table, flopLoss: found.flopLoss, wideEv: found.wideEv },
      });
    } catch (e) {
      running = false;
      start.disabled = false;
      cancel.disabled = false;
      cancel.textContent = 'Cancel';
      status.hidden = true;
      if (!stop) toast(e.message, 'error');
      stop = false;
    }
  });
}

/** The panel of the viewer that says what dynamic sizing kept, and what it cost. */
export function dynamicPanel(spot, result) {
  const d = spot.dynamic;
  const bb = spot.args.big_blind || 1;
  const rows = CATEGORIES.filter(([cat]) => (d.table[cat] || []).length).map(([cat, label]) => h('div', { class: 'lab-dyn-cat' },
    h('span', { class: 'nm' }, label),
    h('span', { class: 'sizes' }, d.table[cat].map((x) => h('span', { class: `lab-dyn-size ${x.kept ? 'kept' : ''}`, title: `Used ${fmt.pct(x.usage, 1)} of the time in the first solve` }, `${x.size}%`, h('small', null, x.usage > 0.0005 ? fmt.pct(x.usage, 0) : ''))))));
  const after = result?.ev && d.wideEv ? result.ev.map((v, i) => (v - d.wideEv[i]) / bb) : null;
  const seats = spot.seats || result?.seats || [];
  return h('div', { class: 'lab-panel lab-dyn' },
    h('div', { class: 'lab-panel-head' }, 'Dynamic sizing'),
    h('div', { class: 'lab-dyn-body' },
      rows,
      h('p', { class: 'lab-note' }, `Kept: the ${d.keep === 1 ? 'best size' : `best ${d.keep} sizes`} of each kind (highlighted). Small figures: how often each size was used with every size available.`),
      h('p', { class: 'lab-note' }, `Estimated cost on the flop: ${fmt.num(d.flopLoss / bb, 3)} BB per hand.`),
      after ? h('p', { class: 'lab-note' }, `Each player's EV against the solve with every size: ${after.map((x, i) => `${seats[i] || `P${i + 1}`} ${fmt.signed(x, 2)} BB`).join(', ')}. Sampling noise moves these a little either way.`) : null));
}
