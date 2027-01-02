// theta app: the blinds, the ante and the switch "bb / chips" of the 2-way and 3-way pages (amounts.js), and the fields that follow it.
//
//   amountSwitch({ f, save, redraw, shownNow })    the blinds, and the switch; shownNow() draws the open answer again in the other unit
//   unitSwitch(unit, pick)      the switch alone; flop reports have their own (report.js reportUnit)
//   amountField(f, label, value, put, options)     a number field in the form's unit: "Pot (chips)"
import { anteWithoutSize, blindOf, inChips, kept, noAnte, setBlinds, shown, smallOf, unitText } from './amounts.js';
import { ANTE_CHOICES, chooseAnte, sizeAnte } from './payouts.js';
import { field, h, num, segmented, select } from './ui.js';

export function unitSwitch(unit, pick) {
  const el = segmented([['bb', 'bb'], ['chips', 'Chips']], unit, pick, { label: 'Amounts in', small: true });
  el.classList.add('unit-seg');
  return el;
}

export function amountSwitch({ f, save, redraw, shownNow = () => {} }) {
  // (Drawn again when a blind is typed in full: the amounts below may change with it.)
  const blind = (label, value, put, limit) => {
    const el = num(value, { needs: true, ...limit, label });
    el.addEventListener('change', () => { put(Number(el.value)); save(); redraw(); });
    return field(label, el);
  };
  // Under every model: every file says it (payouts.js asks before a solve).
  const kind = f.anteType || '';
  const sizeNote = h('small', { class: 'fld-h', role: 'status' });
  const noteSize = () => { sizeNote.textContent = anteWithoutSize(f) ? 'needed: its size, or None' : ''; };
  noteSize();
  const payerLabel = kind === 'regular' ? 'Ante per player' : 'Big blind ante';
  const none = noAnte(f);
  const size = amountInput(f, f.ante, (v) => { sizeAnte(f, v); save(); noteSize(); }, { min: 0, label: payerLabel });
  // (FGS asks who pays the raised ante where there is none now: payoutform.js. Not while it is typed: 0.25 begins with a 0.)
  size.addEventListener('change', () => { if (f.model === 'fgs' && noAnte(f) !== none) redraw(); });
  const ante = h('div', { class: 'grid2' },
    h('div', { 'data-arg': 'ante ante_type' }, field('Ante', select(ANTE_CHOICES, kind, (v) => { chooseAnte(f, v); save(); redraw(); }, { label: 'Ante' }), kind ? null : Number(f.ante) > 0 ? `an ante of ${shown(f, f.ante)}: who posts it?` : 'needed: every solve is kept with it')),
    kind && kind !== 'none' ? h('div', { 'data-arg': 'ante' }, field(`${payerLabel} (${unitText(f)})`, size), sizeNote) : h('span'));
  return h('div', null, h('div', { class: 'grid3 amount-unit' },
    h('div', { 'data-arg': 'small_blind' }, blind('Small blind', smallOf(f), (v) => { f.sb = v; }, { min: 0 })),
    h('div', { 'data-arg': 'big_blind' }, blind('Big blind', blindOf(f), (v) => { setBlinds(f, { bigBlind: v }); }, { above: 0 })),
    field('Amounts in', unitSwitch(inChips(f) ? 'chips' : 'bb', (v) => {
      f.amounts = v;
      save(); redraw(); shownNow();
    }))), ante);
}

export const amountInput = (f, value, put, o = {}) => num(shown(f, value), { ...o, placeholder: typeof o.placeholder === 'number' ? String(shown(f, o.placeholder)) : o.placeholder, ...(blindOf(f) !== 1 ? { step: 'any' } : {}), onInput: (v) => put(kept(f, v)) });
export const amountField = (f, label, value, put, { hint, ...o } = {}) => field(`${label} (${unitText(f)})`, amountInput(f, value, put, o), hint);
