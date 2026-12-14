// Bubble Factors without a hand: stacks and a tournament equity model in, the
// grid of HRC's "Show Bubble Factors" dialog out, with its exports (Copy BF as
// CSV, Copy RP as CSV, Copy as JSON, Export Grid). Everything is computed by
// the bubble_factors and bubble_export operations; a saved hand can be used
// instead of typed stacks.

import { run, splitPath } from '../api.js';
import { h, clear, copyText, field, num, plain, showError, store } from '../dom.js';
import { HAND_FILTERS } from '../files.js';
import { pickFile } from '../widgets/filepicker.js';
import { parseNumberList } from '../widgets/schema-form.js';
import { toast } from '../widgets/toast.js';
import { pickStructure } from './wizard-basic.js';

const STORE_KEY = 'pie.bubble';
const EXAMPLE = { stacks: '1500, 3000, 2500, 2000', bigBlind: '100', payouts: '50, 30, 20', model: 'icm', other: '', bounty: 'none', ko: '', bounties: '', factor: '50', show: 'bf' };

export function initBubble(operations, root) {
  if (!operations.some((op) => op.name === 'bubble_factors')) {
    root.append(h('div', { class: 'error' }, 'This server has no "bubble_factors" operation.'));
    return;
  }
  const saved = { ...EXAMPLE, ...store.get(STORE_KEY) };
  const text = (value, attrs) => h('input', { type: 'text', value, spellcheck: false, autocomplete: 'off', ...attrs });
  const select = (options, value) => { const el = h('select', null, options.map(([v, t]) => h('option', { value: v }, t))); el.value = value; return el; };

  const stacks = text(saved.stacks);
  const bigBlind = h('input', { type: 'number', min: 0, step: 'any', value: saved.bigBlind });
  const payouts = text(saved.payouts);
  const model = select([['icm', 'Malmuth-Harville ICM'], ['mtt_icm', 'Multi Table (MTSNG/MTT) ICM']], saved.model);
  const other = h('textarea', { rows: 3, spellcheck: false, value: saved.other, placeholder: 'Stacks of the players at the other tables' });
  const bounty = select([['none', 'No bounties'], ['ko', 'Knockout (KO)'], ['pko', 'Progressive knockout (PKO)']], saved.bounty);
  const ko = h('input', { type: 'number', min: 0, step: 'any', value: saved.ko });
  const bounties = text(saved.bounties, { placeholder: 'One bounty per player, in the order of the stacks' });
  const factor = h('input', { type: 'number', min: 0, max: 100, step: 'any', value: saved.factor });
  const skipSb = h('input', { type: 'checkbox' });
  const movingBu = h('input', { type: 'checkbox' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const output = h('div', { class: 'results' });
  const button = h('button', { type: 'submit', class: 'primary' }, 'Calculate');
  /** A saved hand to take stacks and model from, instead of the fields. */
  let handPath = null;
  const source = h('p', { class: 'hint' });

  const otherField = field('Other tables\' stacks', other, 'Chips, separated by commas or line breaks.');
  const koField = field('Bounty per player', ko, 'In the unit of the prizes.');
  const pkoField = h('div', { class: 'field-row two' }, field('Bounty on each player', bounties), field('Share paid out directly (%)', factor));
  const fields = h('div', null);
  function sync() {
    otherField.hidden = model.value !== 'mtt_icm';
    koField.hidden = bounty.value !== 'ko';
    pkoField.hidden = bounty.value !== 'pko';
    fields.hidden = !!handPath;
    clear(source);
    if (handPath) {
      source.append(`Stacks and equity model of ${handPath}. `, h('button', { type: 'button', class: 'link', onclick: () => { handPath = null; sync(); } }, 'Type them instead'));
    }
  }
  for (const el of [model, bounty]) el.addEventListener('change', sync);

  function args() {
    if (handPath) return { path: handPath };
    const list = parseNumberList(stacks.value);
    if (list.length < 2) throw new Error('Enter two or more stacks');
    const prizes = parseNumberList(payouts.value);
    if (!prizes.length) throw new Error('Enter the prizes, or pick a structure');
    const equity = { model: model.value, payouts: prizes };
    if (model.value === 'mtt_icm') equity.other_stacks = parseNumberList(other.value);
    if (bounty.value === 'ko') equity.bounty = { type: 'knockout', amount: Number(ko.value) || 0 };
    if (bounty.value === 'pko') {
      const each = parseNumberList(bounties.value);
      if (each.length !== list.length) throw new Error(`Enter one bounty per player: ${list.length} stacks, ${each.length} bounties`);
      equity.bounty = { type: 'progressive', bounties: each, factor: (Number(factor.value) || 0) / 100 };
    }
    const a = { stacks: list, equity, skip_sb: skipSb.checked, moving_button: movingBu.checked };
    if (Number(bigBlind.value) > 0) a.big_blind = Number(bigBlind.value);
    return a;
  }

  let show = saved.show === 'rp' ? 'rp' : 'bf';
  let lastArgs = null;

  async function calculate() {
    showError(error, null);
    let a;
    try {
      a = args();
    } catch (e) {
      showError(error, `${e.message}.`);
      return;
    }
    button.disabled = true;
    try {
      // The export also carries the risk premiums and the stacks in big blinds.
      const [bf, rp] = await Promise.all([run('bubble_factors', a), run('bubble_export', { ...a, format: 'rp_csv' })]);
      lastArgs = a;
      store.set(STORE_KEY, { stacks: stacks.value, bigBlind: bigBlind.value, payouts: payouts.value, model: model.value, other: other.value, bounty: bounty.value, ko: ko.value, bounties: bounties.value, factor: factor.value, show });
      draw(bf, rp);
    } catch (e) {
      showError(error, e.message);
    } finally {
      button.disabled = false;
    }
  }

  function draw(bf, rp) {
    const seats = bf.seats;
    const n = seats.length;
    const value = (i, j) => (i === j ? null : show === 'bf' ? bf.bubble_factors[i][j] : rp.risk_premiums[i][j]);
    const all = [];
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) if (i !== j && value(i, j) != null) all.push(value(i, j));
    const low = show === 'bf' ? 1 : 0;
    const high = Math.max(low + 1e-9, ...all);
    const cell = (i, j) => {
      if (i === j) return h('td', { class: 'numeric bubble-self' }, '');
      const v = value(i, j);
      const td = h('td', {
        class: 'numeric bubble-cell', tabIndex: 0,
        title: `${seats[i]} against ${seats[j]}: bubble factor ${plain(bf.bubble_factors[i][j], 3)}, risk premium ${plain(rp.risk_premiums[i][j], 1)}%\n${seats[j]} against ${seats[i]}: bubble factor ${plain(bf.bubble_factors[j][i], 3)}, risk premium ${plain(rp.risk_premiums[j][i], 1)}%`,
      }, show === 'bf' ? num(v, 2) : `${num(v, 1)}%`);
      const strength = Math.round(Math.max(0, Math.min(1, (v - low) / (high - low))) * 70);
      td.style.background = `color-mix(in oklab, var(--neg) ${strength}%, transparent)`;
      return td;
    };
    const pick = h('div', { class: 'segmented', role: 'radiogroup', 'aria-label': 'What the grid shows' },
      [['bf', 'Bubble factors'], ['rp', 'Risk premiums']].map(([v, t]) => {
        const radio = h('input', { type: 'radio', name: 'bubble-show', value: v, checked: v === show });
        radio.addEventListener('change', () => { show = v; draw(bf, rp); });
        return h('label', null, radio, h('span', null, t));
      }));
    const exportText = async (format) => (await run('bubble_export', { ...lastArgs, format })).text;
    const copy = (label, format) => h('button', {
      type: 'button', class: 'small',
      async onclick() {
        try {
          toast((await copyText(await exportText(format))) ? `${label}: copied` : 'The browser refused to copy');
        } catch (e) { showError(error, e.message); }
      },
    }, label);
    clear(output).append(h('section', { class: 'panel', 'aria-label': 'Bubble factors' },
      h('div', { class: 'panel-head' }, h('h2', null, show === 'bf' ? 'Bubble factors' : 'Risk premiums'), h('span', { class: 'spacer' }), pick),
      h('div', { class: 'table-wrap' }, h('table', { class: 'data bubble-grid' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Player (stack)'), seats.map((s) => h('th', { scope: 'col', class: 'numeric' }, `vs ${s}`)))),
        h('tbody', null, seats.map((s, i) => h('tr', null, h('th', { scope: 'row' }, `${s}${rp.stacks_bb?.[i] != null ? ` (${plain(rp.stacks_bb[i], 1)} BB)` : ''}`), seats.map((_, j) => cell(i, j))))))),
      h('div', { class: 'tool-row' }, copy('Copy BF as CSV', 'bf_csv'), copy('Copy RP as CSV', 'rp_csv'), copy('Copy as JSON', 'json'),
        h('button', {
          type: 'button', class: 'small',
          async onclick() {
            const file = await pickFile({ mode: 'save', title: 'Export Grid', filters: [{ label: 'CSV', ext: ['csv'] }, { label: 'JSON', ext: ['json'] }], name: 'bubble-factors.csv' });
            if (!file) return;
            try {
              await run('bubble_export', { ...lastArgs, file });
              toast(`Exported the grid to ${splitPath(file).name}`);
            } catch (e) { showError(error, e.message); }
          },
        }, 'Export Grid...')),
      h('p', { class: 'hint' }, 'Row player against column player. The bubble factor is (equity before the hand − equity after losing an all-in against the other) / (equity after winning it − equity before the hand): what a lost chip costs for each chip won. 1 is chip EV; the higher, the tighter the row player has to call. The risk premium is the equity beyond 50% he needs to call an all-in for his stack: 100 × (bf / (bf + 1) − 0.5). Hover over a cell or focus it for both directions.')));
  }

  const form = h('form', { class: 'panel form', novalidate: true },
    h('h2', null, 'Bubble Factors'), source,
    h('div', null, fields),
    h('div', { class: 'form-footer' }, error, h('div', { class: 'submit-row' }, button,
      h('button', {
        type: 'button',
        async onclick() {
          const path = await pickFile({ title: 'Bubble factors of a saved hand', filters: [HAND_FILTERS[0]] });
          if (!path) return;
          handPath = path;
          sync();
          calculate();
        },
      }, 'From a saved hand...'))));
  fields.append(
    field('Stacks', stacks, 'Chips before posting, in action order, ending with the blinds: .., BU, SB, BB.'),
    h('div', { class: 'field-row two' }, field('Big blind', bigBlind, 'Only for the stacks in big blinds; the factors do not depend on the blinds.'), field('Equity model', model, 'Chip EV has no bubble: every factor would be 1.')),
    field('Prizes', payouts, 'From first place down.'),
    h('div', { class: 'tool-row' }, h('button', {
      type: 'button', class: 'small',
      async onclick() {
        try {
          const s = await pickStructure();
          if (!s) return;
          payouts.value = s.payouts.join(', ');
          bounty.value = s.bounty_type && s.bounty_type !== 'none' ? s.bounty_type : 'none';
          if (s.bounty != null) ko.value = s.bounty;
          if (s.progressive_factor != null) factor.value = s.progressive_factor * 100;
          sync();
        } catch (e) { showError(error, e.message); }
      },
    }, 'Pick a structure...')),
    otherField, field('Bounties', bounty), koField, pkoField,
    field('SkipSB', skipSb, 'Dead small blind.'), field('Moving BU', movingBu, 'Moving button instead of the dead button rule after a bust-out.'));
  form.addEventListener('submit', (e) => { e.preventDefault(); calculate(); });
  root.append(h('div', { class: 'split' }, form, output));
  sync();
  calculate();
}
