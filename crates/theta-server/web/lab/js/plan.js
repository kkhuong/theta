// Before and at the start of a full-hand solve: the question when the tree needs more memory
// than the machine has, and the time estimate once the solve has run a few seconds.

import { h } from '../../js/dom.js';
import * as solver from '../../studio/js/solve.js';
import { duration } from './dynamic.js';

const gb = (bytes) => `${(bytes / 1e9).toFixed(1)} GB`;

function modal(title, ...body) {
  const back = h('div', { class: 'lab-modal-back' });
  const dialog = h('div', { class: 'lab-modal', role: 'dialog', 'aria-modal': 'true', 'aria-label': title }, h('h2', null, title), ...body);
  dialog.style.width = 'min(560px, calc(100vw - 32px))';
  back.append(dialog);
  document.body.append(back);
  return { back, dialog, close: () => back.remove() };
}

/** Asked when a tree needs more than 70% of the memory: resolves true to run it anyway. */
export function guardMemory({ bytes, total, available }) {
  return new Promise((resolve) => {
    const share = bytes / total;
    const outlook = share <= 0.9
      ? 'It fits, but with little room for anything else: other programs may be pushed to the disk, and the solve may slow down when they are.'
      : share <= 1.15
        ? 'It does not quite fit. macOS compresses memory and moves the rest to the disk (swap); expect the solve to be clearly slower, and the Mac sluggish while it runs.'
        : 'It does not fit. The rest goes to the disk (swap), and this solver reads its whole tree in random order, so most steps wait for the disk: expect it to be 10 to 100 times slower, the Mac very sluggish, and a lot of writing to the SSD.';
    const no = h('button', { type: 'button', class: 'lab-continue' }, 'Cancel');
    const yes = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Run anyway');
    const m = modal('Not enough memory',
      h('div', { class: 'lab-mem' },
        h('div', null, h('small', null, 'This tree needs'), h('strong', null, gb(bytes))),
        h('div', null, h('small', null, 'This machine has'), h('strong', null, gb(total))),
        h('div', null, h('small', null, 'Free right now'), h('strong', null, gb(available)))),
      h('p', { class: 'lab-modal-sub' }, outlook),
      h('p', { class: 'lab-note' }, 'To make it fit: fewer bet sizes (dynamic sizing helps), fewer players, or fewer calls allowed before the flop. The solution on screen stays until you choose. A running solve can always be stopped.'),
      h('div', { class: 'lab-modal-foot' }, h('span', { class: 'grow' }), yes, no));
    const done = (v) => { document.removeEventListener('keydown', onKey); m.close(); resolve(v); };
    const onKey = (e) => { if (e.key === 'Escape') done(false); };
    document.addEventListener('keydown', onKey);
    no.addEventListener('click', () => done(false));
    yes.addEventListener('click', () => done(true));
    no.focus();
  });
}

const clock = (seconds) => new Date(Date.now() + seconds * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

/**
 * A few seconds into the sampling: how long the rest takes, with the choice of fewer samples or
 * stopping. The solve goes on while this is open. Short solves are not interrupted.
 */
export function planSolve({ run, rate, buildSeconds, samples, deals }) {
  const leftAll = (samples - deals) / rate;
  if (!(leftAll > 25)) return;
  const options = [...new Set([2_000_000, 10_000_000, 50_000_000, 200_000_000, samples])]
    .filter((n) => n <= samples && n > deals + rate * 5)
    .sort((a, b) => a - b);
  let pick = samples;
  const list = h('div', { class: 'lab-plan', role: 'radiogroup', 'aria-label': 'Samples' });
  const rows = [];
  for (const n of options) {
    const t = h('span', { class: 't' });
    const c = h('span', { class: 'c' });
    const b = h('button', { type: 'button', role: 'radio', class: 'lab-plan-row', 'aria-checked': String(n === pick) },
      h('span', { class: 'n' }, `${(n / 1e6).toLocaleString('en-US', { maximumFractionDigits: 1 })} million samples`), t, c);
    b.addEventListener('click', () => { pick = n; for (const x of list.children) x.setAttribute('aria-checked', String(x === b)); });
    rows.push({ n, b, t, c });
    list.append(b);
  }
  // The times count down as the solve goes on; a target already passed cannot be chosen.
  const refresh = () => {
    const p = run.progress || {};
    const now = p.deals ?? deals;
    const speed = p.deals_per_second > 0 ? p.deals_per_second : rate;
    for (const r of rows) {
      const left = (r.n - now) / speed;
      r.b.disabled = left <= 0;
      r.t.textContent = left <= 0 ? 'done' : duration(left);
      r.c.textContent = left <= 0 ? '' : `done around ${clock(left)}`;
      if (r.b.disabled && pick === r.n) { pick = samples; for (const x of rows) x.b.setAttribute('aria-checked', String(x.n === samples)); }
    }
  };
  refresh();
  const timer = setInterval(refresh, 1000);
  const stop = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Stop now');
  const go = h('button', { type: 'button', class: 'lab-continue' }, 'Continue');
  const m = modal('Time estimate',
    h('p', { class: 'lab-modal-sub' },
      `${buildSeconds >= 2 ? `Building the tree took ${duration(buildSeconds).replace('about ', '')}. ` : ''}On this machine it samples ${Math.round(rate).toLocaleString('en-US')} hands a second.`),
    list,
    h('p', { class: 'lab-note' }, 'The solve keeps going while you choose. More samples give steadier strategies; the convergence figure (CI) on the results says how settled they are. You can add samples later with Continue.'),
    h('div', { class: 'lab-modal-foot' }, stop, h('span', { class: 'grow' }), go));
  const off = solver.on(() => { if (solver.current !== run || run.state !== 'running') finish(); });
  function finish() { clearInterval(timer); off(); document.removeEventListener('keydown', onKey); m.close(); }
  const onKey = (e) => { if (e.key === 'Escape') finish(); };
  document.addEventListener('keydown', onKey);
  go.addEventListener('click', () => { if (pick < samples) run.stopAt = pick; finish(); });
  stop.addEventListener('click', () => { solver.cancel(); finish(); });
  go.focus();
}
