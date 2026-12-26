// theta app: the blinds and the switch "bb / chips" of the 2-way and 3-way pages (amounts.js), and the fields that follow it.
//
//   amountSwitch({ f, save, redraw, shownNow })    the blinds, and the switch; shownNow() draws the open answer again in the other unit
//   amountField(f, label, value, put, options)     a number field in the form's unit: "Pot (chips)"
import { blindOf, inChips, kept, setBlinds, shown, smallOf, unitText } from './amounts.js';
import { field, h, num, segmented } from './ui.js';

export function amountSwitch({ f, save, redraw, shownNow = () => {} }) {
  // (Drawn again when a blind is typed in full: the amounts below may change with it.)
  const blind = (label, value, put) => {
    const el = num(value, { min: 0, label, onInput: () => {} });
    el.addEventListener('change', () => { if (el.value !== '' && Number(el.value) >= 0) { put(Number(el.value)); save(); } redraw(); });
    return field(label, el);
  };
  return h('div', { class: 'grid3 amount-unit' },
    h('div', { 'data-arg': 'small_blind' }, blind('Small blind', smallOf(f), (v) => { f.sb = v; })),
    h('div', { 'data-arg': 'big_blind' }, blind('Big blind', blindOf(f), (v) => { if (v > 0) setBlinds(f, { bigBlind: v }); })),
    field('Amounts in', segmented([['bb', 'bb'], ['chips', 'Chips']], inChips(f) ? 'chips' : 'bb', (v) => {
      f.amounts = v;
      save(); redraw(); shownNow();
    }, { label: 'Amounts in', small: true })));
}

export const amountInput = (f, value, put, o = {}) => num(shown(f, value), { ...o, placeholder: typeof o.placeholder === 'number' ? String(shown(f, o.placeholder)) : o.placeholder, ...(blindOf(f) !== 1 ? { step: 'any' } : {}), onInput: (v) => put(kept(f, v)) });
export const amountField = (f, label, value, put, { hint, ...o } = {}) => field(`${label} (${unitText(f)})`, amountInput(f, value, put, o), hint);
