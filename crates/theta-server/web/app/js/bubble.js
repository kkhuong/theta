// theta app: bubble factors and risk premiums (operations bubble_factors, bubble_export).
//
//   bubbleTool()                 the Tools page tab: stacks, blinds, prizes (or a structure),
//                                ICM or multi-table ICM, KO / PKO bounties, dead small blind,
//                                moving button; or a saved hand. The grid, copies and export.
//   bubbleDialog({ path, args }) the same grid in a dialog for a saved hand (path) or a hand's
//                                nash arguments (args: stacks, blinds, equity, skip_sb, moving_button)
//   bubbleGrid({ bf, rp, show }) the heat table of one result (row player calling column player's all-in)
//   compute(args)                { bf, rp }: bubble_factors and the risk premiums (bubble_export rp_csv)
//
// The numbers are the server's; this module only draws them.

import { run } from './api.js';
import { h, clear, fmt, field, num, select, segmented, button, toast, dialog, copyText, store } from './ui.js';
import { heatTable, heatLegend } from './heat.js';
import { askPath } from './ask.js';

const list = (t, name) => {
  const v = String(t || '').split(/[\s,;]+/).filter(Boolean).map((x) => Number(x.replace(/[$%]/g, '')));
  if (v.some((x) => !Number.isFinite(x) || x < 0)) throw new Error(`${name}: numbers separated by commas.`);
  return v;
};

/** Bubble factors on a log scale from 1 (chip EV) to 10, risk premiums from 0 to 40 %: the same darkness from spot to spot. */
const bfScale = (v) => Math.log(Math.max(1, v)) / Math.log(10);
const rpScale = (v) => v / 40;

export function bubbleGrid({ bf, rp, show = 'bf' }) {
  const seats = bf.seats || rp.seats;
  const isRp = show === 'rp';
  const m = isRp ? rp.risk_premiums : bf.bubble_factors;
  const stacks = rp?.stacks_bb;
  const table = heatTable({
    caption: isRp ? 'Risk premiums: row player calling an all-in of the column player' : 'Bubble factors: row player calling an all-in of the column player',
    corner: 'Calling ↓ vs →',
    rows: seats.map((s, i) => `${s}${stacks?.[i] != null ? ` (${fmt.num(stacks[i], 1)} bb)` : ''}`),
    cols: seats,
    value: (i, j) => (i === j || m[i]?.[j] == null ? null : m[i][j]),
    text: (i, j) => (isRp ? `${fmt.num(m[i][j], 1)}%` : fmt.num(m[i][j], 2)),
    title: (i, j) => `${seats[i]} calling ${seats[j]}: bubble factor ${fmt.num(bf.bubble_factors[i][j], 3)}, risk premium ${fmt.num(rp.risk_premiums[i][j], 1)}%`,
    scale: isRp ? rpScale : bfScale,
  });
  return h('div', { class: 'tl-heat' }, h('div', { class: 'tl-scroll' }, table),
    isRp ? heatLegend('0%', '40%+', { label: 'Risk premium' }) : heatLegend('1', '10+', { label: 'Bubble factor (log scale)' }));
}

/** The grid with its BF / RP switch and the copies and export, for the arguments `a`. */
function resultView(a, { bf, rp }, holder) {
  let show = store.get('tools.bubble.show', 'bf');
  const gridBox = h('div');
  const titleEl = h('h3');
  const paint = () => { titleEl.textContent = show === 'rp' ? 'Risk premiums' : 'Bubble factors'; clear(gridBox, bubbleGrid({ bf, rp, show })); };
  const seg = segmented([['bf', 'Bubble factors'], ['rp', 'Risk premiums']], show, (v) => { show = v; store.set('tools.bubble.show', v); paint(); }, { label: 'The grid shows', small: true });
  paint();
  const exportText = async (format) => (await run('bubble_export', { ...a, format })).text;
  const copy = (label, format) => button(label, async () => { try { await copyText(await exportText(format), `${label}: copied`); } catch (e) { toast(e.message, 'error'); } }, { kind: 'sm' });
  const exportBtn = button('Export…', async () => {
    const file = await askPath({ title: 'Export the grid', label: 'File (.csv or .json)', value: 'bubble-factors.csv', ok: 'Export' });
    if (!file) return;
    try { await run('bubble_export', { ...a, file }); toast(`Exported to ${file}`); } catch (e) { toast(e.message, 'error'); }
  }, { kind: 'sm', title: 'Write the grid to a file on the server (CSV of the bubble factors, or JSON with everything)' });
  clear(holder,
    h('div', { class: 'row tl-head' }, titleEl, seg),
    gridBox,
    h('div', { class: 'rin-btns' }, copy('Copy BF as CSV', 'bf_csv'), copy('Copy RP as CSV', 'rp_csv'), copy('Copy as JSON', 'json'), exportBtn),
    h('p', { class: 'small faint' }, 'Row player calling an all-in of the column player. The bubble factor is (equity before − equity after losing) / (equity after winning − equity before): what a lost chip costs for each chip won. The risk premium is the extra equity a call needs over chip EV. Darker: tighter calls. Chip EV has no bubble (every factor 1).'));
}

/** Bubble factors and risk premiums of a table (the Sims screen's ICM pressure panel uses them too). */
export async function compute(a) {
  const [bf, rp] = await Promise.all([run('bubble_factors', a), run('bubble_export', { ...a, format: 'rp_csv' })]);
  return { bf, rp };
}

const DEFAULTS = { stacks: '1500, 3000, 2500, 2000', bigBlind: 100, payouts: '50, 30, 20', model: 'icm', other: '', bounty: 'none', ko: '', bounties: '', factor: 50, skipSb: false, movingBu: false, path: '' };

export function bubbleTool() {
  const f = { ...DEFAULTS, ...store.get('tools.bubble', {}) };
  const save = () => store.set('tools.bubble', f);
  const form = h('div', { class: 'tl-form' });
  const out = h('div', { class: 'tl-out', 'aria-live': 'polite' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const calcBtn = button('Calculate', () => calculate(), { kind: 'primary', keys: '⌘↵' });

  function draw() {
    const txt = (key, attrs = {}) => { const el = h('input', { type: 'text', value: f[key], spellcheck: 'false', autocomplete: 'off', class: 'mono', ...attrs }); el.addEventListener('input', () => { f[key] = el.value; save(); }); return el; };
    const check = (key, label, tip) => h('label', { class: 'check', title: tip }, h('input', { type: 'checkbox', checked: !!f[key], onchange: (e) => { f[key] = e.target.checked; save(); } }), label);
    const parts = [];
    if (f.path) {
      parts.push(h('p', { class: 'note' }, 'Stacks and equity model of ', h('b', { class: 'mono' }, f.path), '. ', h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { f.path = ''; save(); draw(); } }, 'Type them instead')));
    } else {
      const model = segmented([['icm', 'ICM'], ['mtt_icm', 'Multi-table ICM']], f.model, (v) => { f.model = v; save(); draw(); }, { label: 'Equity model', small: true });
      const bounty = select([['none', 'No bounties'], ['ko', 'Knockout (KO)'], ['pko', 'Progressive KO (PKO)']], f.bounty, (v) => { f.bounty = v; save(); draw(); }, { label: 'Bounties' });
      const other = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false', placeholder: 'Stacks of the players at the other tables' });
      other.value = f.other;
      other.addEventListener('input', () => { f.other = other.value; save(); });
      parts.push(
        field('Stacks (chips)', txt('stacks'), 'In action order, ending with the blinds: …, BTN, SB, BB.'),
        h('div', { class: 'grid2' }, field('Big blind', num(f.bigBlind, { min: 0, onInput: (v) => { f.bigBlind = v; save(); } }), 'Only for the stacks in bb.'), h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Equity model'), model)),
        field('Prizes, first place first', txt('payouts')),
        h('div', { class: 'rin-btns' }, button('Pick a structure…', () => pick(), { kind: 'sm', title: 'The prizes and bounty rules of a built-in or saved structure' })),
        f.model === 'mtt_icm' ? field('Other tables\' stacks (chips)', other, 'Separated by commas or new lines.') : null,
        field('Bounties', bounty),
        f.bounty === 'ko' ? field('Bounty per player', num(f.ko, { min: 0, onInput: (v) => { f.ko = v; save(); } }), 'In the unit of the prizes.') : null,
        f.bounty === 'pko' ? h('div', { class: 'grid2' }, field('Bounty on each player', txt('bounties'), 'One per stack, same order'), field('Paid out directly (%)', num(f.factor, { min: 0, max: 100, onInput: (v) => { f.factor = v; save(); } }))) : null,
        h('div', { class: 'row' }, check('skipSb', 'Dead small blind', 'SkipSB: no small blind this hand'), check('movingBu', 'Moving button', 'Moving button instead of the dead button rule after a bust-out')));
    }
    clear(form, ...parts,
      h('div', { class: 'row' }, calcBtn, button('From a saved hand…', async () => {
        const p = await askPath({ title: 'Bubble factors of a saved hand', label: 'Saved hand (.theta, .hrcz or .hrcv)', value: f.path || 'hands/', ok: 'Use' });
        if (!p) return;
        f.path = p; save(); draw(); calculate();
      }, { kind: 'sm' })), errEl);
  }
  async function pick() {
    const { pickStructure } = await import('./structures.js');
    try {
      const s = await pickStructure();
      if (!s) return;
      f.payouts = s.payouts.join(', ');
      f.bounty = s.bounty_type && s.bounty_type !== 'none' ? s.bounty_type : 'none';
      if (s.bounty != null) f.ko = s.bounty;
      if (s.progressive_factor != null) f.factor = Math.round(s.progressive_factor * 100);
      save();
      draw();
    } catch (e) { toast(e.message, 'error'); }
  }
  function args() {
    if (f.path) return { path: f.path };
    const stacks = list(f.stacks, 'Stacks');
    if (stacks.length < 2) throw new Error('Enter two or more stacks.');
    if (stacks.length > 10) throw new Error('At most 10 stacks at the table.');
    const prizes = list(f.payouts, 'Prizes');
    if (!prizes.length) throw new Error('Enter the prizes, or pick a structure.');
    const equity = { model: f.model, payouts: prizes };
    if (f.model === 'mtt_icm') equity.other_stacks = list(f.other, 'Other tables\' stacks');
    if (f.bounty === 'ko') equity.bounty = { type: 'knockout', amount: Number(f.ko) || 0 };
    if (f.bounty === 'pko') {
      const each = list(f.bounties, 'Bounties');
      if (each.length !== stacks.length) throw new Error(`Enter one bounty per player: ${stacks.length} stacks, ${each.length} bounties.`);
      equity.bounty = { type: 'progressive', bounties: each, factor: (Number(f.factor) || 0) / 100 };
    }
    const a = { stacks, equity, skip_sb: !!f.skipSb, moving_button: !!f.movingBu };
    if (Number(f.bigBlind) > 0) a.big_blind = Number(f.bigBlind);
    return a;
  }
  async function calculate() {
    errEl.hidden = true;
    let a;
    try { a = args(); } catch (e) { errEl.textContent = e.message; errEl.hidden = false; return; }
    calcBtn.disabled = true;
    clear(out, h('p', { class: 'small muted' }, 'Calculating…'));
    try { resultView(a, await compute(a), out); } catch (e) { clear(out); errEl.textContent = e.message; errEl.hidden = false; } finally { calcBtn.disabled = false; }
  }
  draw();
  calculate();
  const el = h('div', { class: 'tl-cols' }, h('div', { class: 'tl-left' }, form), out);
  return { el, run: calculate };
}

/** The grid of a saved hand or of a hand's nash arguments, in a dialog. */
export async function bubbleDialog({ path = null, args = null } = {}) {
  let a;
  if (path) a = { path };
  else if (args) {
    a = { stacks: args.stacks, equity: args.equity || { model: 'chip_ev' }, skip_sb: !!args.skip_sb, moving_button: !!args.moving_button };
    for (const k of ['big_blind', 'small_blind', 'ante']) if (args[k] != null) a[k] = args[k];
  } else throw new Error('bubbleDialog needs a path or nash arguments');
  const holder = h('div', { class: 'tl-out' }, h('p', { class: 'small muted' }, 'Calculating…'));
  const p = dialog({ title: 'Bubble factors of this hand', body: holder, width: 760 });
  try { resultView(a, await compute(a), holder); } catch (e) { clear(holder, h('p', { class: 'err' }, e.message)); }
  return p;
}
