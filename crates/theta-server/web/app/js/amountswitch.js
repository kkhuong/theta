// theta app: the switch "bb / chips" of the 2-way and 3-way pages with the size of the big blind (amounts.js), and the fields that follow it.
//
//   amountSwitch({ f, save, redraw })              the switch; in chips with the big blind's field
//   amountField(f, label, value, put, options)     a number field in the form's unit: "Pot (chips)"
import { blindOf, kept, setBlind, shown, unitText } from './amounts.js';
import { field, h, num, segmented } from './ui.js';

export function amountSwitch({ f, save, redraw }) {
  const blind = blindOf(f);
  return h('div', { class: 'row amount-unit', style: { alignItems: 'flex-end' } },
    field('Amounts in', segmented([['bb', 'bb'], ['chips', 'Chips']], blind ? 'chips' : 'bb', (v) => {
      f.amounts = v;
      f.chipsTyped = false;
      if (v === 'chips' && !(Number(f.blindChips) > 0)) f.blindChips = 100;
      save(); redraw();
    }, { label: 'Amounts in', small: true })),
    // (Drawn again when it is typed in full: the fields below keep their chips.)
    blind ? (() => {
      const el = num(blind, { min: 0, label: 'Big blind in chips', onInput: () => {} });
      el.addEventListener('change', () => { if (Number(el.value) > 0) { setBlind(f, Number(el.value)); save(); } redraw(); });
      return field('Big blind (chips)', el);
    })() : null);
}

export const amountInput = (f, value, put, o = {}) => num(shown(f, value), { ...o, placeholder: typeof o.placeholder === 'number' ? String(shown(f, o.placeholder)) : o.placeholder, ...(blindOf(f) ? { step: 'any' } : {}), onInput: (v) => put(kept(f, v)) });
export const amountField = (f, label, value, put, { hint, ...o } = {}) => field(`${label} (${unitText(f)})`, amountInput(f, value, put, o), hint);
