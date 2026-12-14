// ICM calculator over the "icm" operation.

import { call } from '../api.js';
import { h, clear, num, pct, plain, showError, store } from '../dom.js';
import { parseNumberList } from '../widgets/schema-form.js';
import { pickStructure } from './wizard-basic.js';

const OPERATION = 'icm';
const STORE_KEY = 'pie.icm';
const EXAMPLE = { stacks: '5000, 3000, 2000', payouts: '50, 30, 20' };

export function initIcm(operations, root) {
  const operation = operations.find((op) => op.name === OPERATION);
  if (!operation) {
    root.append(h('div', { class: 'error' }, `This server has no "${OPERATION}" operation.`));
    return;
  }
  const describe = (name) => operation.input_schema.properties?.[name]?.description;
  const saved = { ...EXAMPLE, ...store.get(STORE_KEY) };

  const stacks = h('input', { type: 'text', id: 'icm-stacks', value: saved.stacks, spellcheck: false, autocomplete: 'off' });
  const payouts = h('input', { type: 'text', id: 'icm-payouts', value: saved.payouts, spellcheck: false, autocomplete: 'off' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const button = h('button', { type: 'submit', class: 'primary' }, 'Calculate');
  const output = h('div', { class: 'results' });

  const field = (label, input, hint) => h('div', { class: 'field' }, h('label', { for: input.id }, label), input,
    hint ? h('p', { class: 'hint' }, hint) : null);
  const form = h('form', { class: 'panel form', novalidate: true },
    h('h2', null, 'ICM'),
    field('Stacks', stacks, describe('stacks')),
    field('Payouts', payouts, describe('payouts')),
    h('div', { class: 'tool-row' }, h('button', {
      type: 'button', class: 'small', title: 'Take the prizes of a built-in or custom structure',
      async onclick() {
        try {
          const structure = await pickStructure();
          if (!structure) return;
          payouts.value = structure.payouts.join(', ');
          calculate();
        } catch (e) {
          showError(error, e.message);
        }
      },
    }, 'Pick a structure...')),
    h('div', { class: 'form-footer' }, error, h('div', { class: 'submit-row' }, button)));

  async function calculate() {
    showError(error, null);
    let args;
    try {
      args = { stacks: parseNumberList(stacks.value), payouts: parseNumberList(payouts.value) };
    } catch (e) {
      showError(error, `${e.message}.`);
      return;
    }
    button.disabled = true;
    try {
      const { result } = await call(OPERATION, args);
      store.set(STORE_KEY, { stacks: stacks.value, payouts: payouts.value });
      clear(output).append(resultPanel(args, result.equities));
    } catch (e) {
      showError(error, e.message);
    } finally {
      button.disabled = false;
    }
  }

  form.addEventListener('submit', (e) => {
    e.preventDefault();
    calculate();
  });
  root.append(h('div', { class: 'split' }, form, output));
  calculate();
}

function resultPanel(args, equities) {
  const chips = args.stacks.reduce((a, b) => a + b, 0);
  const total = equities.reduce((a, b) => a + b, 0);
  const largest = Math.max(...equities);
  const decimals = largest >= 1000 ? 2 : 4;
  const cell = (text) => h('td', { class: 'numeric' }, text);
  const rows = equities.map((equity, i) => {
    const bar = h('span', { class: 'bar wide' }, h('span'));
    bar.firstChild.style.width = pct(largest > 0 ? equity / largest : 0, 2);
    return h('tr', null,
      h('th', { scope: 'row' }, `Player ${i + 1}`),
      cell(plain(args.stacks[i])),
      cell(pct(args.stacks[i] / chips, 2)),
      cell(num(equity, decimals)),
      cell(total > 0 ? pct(equity / total, 2) : '—'),
      h('td', null, bar));
  });
  const head = ['', 'Stack', 'Share of chips', 'Equity', 'Share of prizes', ''];
  return h('section', { class: 'panel', 'aria-label': 'ICM equities' },
    h('h2', null, 'Equities'),
    h('div', { class: 'table-wrap' }, h('table', { class: 'data' },
      h('thead', null, h('tr', null, head.map((text, i) => h('th', { scope: 'col', class: i ? 'numeric' : '' }, text)))),
      h('tbody', null, rows),
      h('tfoot', null, h('tr', null, h('th', { scope: 'row' }, 'Total'), cell(plain(chips)), cell(''), cell(num(total, decimals)), cell(''), h('td'))))),
    h('p', { class: 'hint' }, 'Equity is in the units of the payouts. A player with a larger share of the prizes than of the chips is helped by ICM.'));
}
