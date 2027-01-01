// theta app: the "Advanced" section of a form: settings described as data (advancedmodel.js) drawn as fields, in groups,
// closed at first. The heading says how many are changed; a setting without effect here, or refused with another one, is
// disabled with the reason in place of its line; "Default" beside a changed one, and one button for all, go back.
//
//   advancedSection({ settings, groups, form, onChange, extra })  -> { el, refresh(), show(arg) }
//     form()      the form's fields (read at every refresh); onChange(key, value) stores one
//     extra       nodes above the groups (what is no setting of the list)
// Where most of a form's settings have no effect (a push/fold hand), those are behind one button.
//
//   showArg(arg)  opens and focuses the field of an API argument in any form on the page (every field here has it as
//                 data-arg); true when there is one. Errors use it.
import { kept, keptRules, shown, shownRules, unitText } from './amounts.js';
import { h, num, select, button, listField } from './ui.js';
import { marked, startOver } from './refusals.js';
import { changedOf, defaultsOf, idleOf, isChanged, isThere, menuOf, problemOf, reasonOff } from './advancedmodel.js';

/** @import { Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */

/** Sections opened on this page visit stay open when a form is drawn again. */
const opened = new Set();

/** @param {{ id?: string, title?: string, settings: readonly Setting[], groups: ReadonlyArray<readonly [string, string]>, form: () => Form, onChange: (key: string, value: any) => void, extra?: import('#types/ui').Child }} options (any: a value of the setting's own kind) */
export function advancedSection({ id = 'advanced', title = 'Advanced', settings, groups, form, onChange, extra = null }) {
  const fields = settings.map((s) => settingField(s, form, (v) => { onChange(s.key, v); refresh(); }));
  const count = h('span', { class: 'pill accent', hidden: true });
  const idle = h('span', { class: 'pill warn', hidden: true });
  const search = h('input', { type: 'search', placeholder: 'Find a setting', 'aria-label': `${title}: find a setting` });
  const none = h('p', { class: 'small faint', hidden: true }, 'No setting of that name.');
  const reset = button('Back to defaults', () => { startOver(el); for (const [k, v] of Object.entries(defaultsOf(settings))) onChange(k, v); refresh(); }, { kind: 'sm' });
  let all = false;
  const rest = button('', () => { all = true; find(); }, { kind: 'ghost sm' });
  const parts = groups.map(([g, name]) => {
    const list = fields.filter((x) => x.s.group === g);
    return { list, el: h('fieldset', { class: 'adv-g' }, h('legend', null, name), list.map((x) => x.el)) };
  });
  const el = h('details', { class: 'sec-more adv', open: opened.has(id) || null, 'data-advanced': id },
    h('summary', null, title, ' ', count, ' ', idle),
    h('div', { class: 'sec-more-b' }, extra, h('div', { class: 'adv-top' }, search, reset), none, parts.map((p) => p.el), rest));
  el.addEventListener('toggle', () => { if (el.open) opened.add(id); else opened.delete(id); });
  search.addEventListener('input', find);
  // Escape in the search clears it, and does not reach the page (which stops a solve with it).
  search.addEventListener('keydown', (e) => { if (e.key === 'Escape' && search.value) { e.stopPropagation(); search.value = ''; find(); } });

  /** A setting that only details another one (`under`) stays out of the way until that one is chosen; the search finds it.
   *  @param {Setting} s @param {Form} f */
  const tucked = (s, f) => !!s.under && !!reasonOff(s, f) && !isChanged(s, f);
  function find() {
    const words = search.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    let any = false;
    const f = form();
    const offer = fields.filter((x) => isThere(x.s, f) && !tucked(x.s, f));
    const idle = offer.filter((x) => reasonOff(x.s, f) && !isChanged(x.s, f));
    const away = new Set(!all && !words.length && idle.length > 5 && idle.length * 2 >= offer.length ? idle : []);
    rest.hidden = !away.size;
    rest.textContent = `Show ${away.size} without effect here`;
    for (const p of parts) {
      let here = false;
      for (const x of p.list) { const on = !!x.el.querySelector('[data-unread]') || (!!isThere(x.s, f) && words.every((w) => x.words.includes(w)) && (words.length > 0 || !(tucked(x.s, f) || away.has(x)))); x.el.hidden = !on; here ||= on; }
      p.el.hidden = !here;
      any ||= here;
    }
    none.hidden = any;
  }
  function refresh() {
    const f = form();
    for (const x of fields) x.refresh(f);
    find();
    const n = changedOf(settings, f).length;
    const off = idleOf(settings, f);
    count.hidden = !n;
    count.textContent = `${n} changed`;
    count.title = changedOf(settings, f).map((s) => s.label).join('\n');
    idle.hidden = !off.length;
    idle.textContent = `${off.length} without effect`;
    idle.title = off.map(([s, why]) => `${s.label}: ${why}`).join('\n');
    reset.disabled = !n && !off.length;
  }
  /** @param {string} arg */
  function show(arg) {
    const x = fields.find((y) => y.s.arg === arg);
    if (!x) return false;
    el.open = true;
    search.value = '';
    find();
    focusField(x.el);
    return true;
  }
  refresh();
  return { el, refresh, show };
}

let serial = 0;

/** One setting: its label, control and line. @param {Setting} s @param {() => Form} form @param {(value: unknown) => void} set */
function settingField(s, form, set) {
  const id = `adv-${++serial}`;
  const line = h('small', { class: 'fld-h', id: `${id}-h` });
  const err = h('small', { class: 'fld-h err', role: 'alert', hidden: true });
  const back = h('button', { type: 'button', class: 'btn ghost sm adv-back', title: `${s.label}: back to the default`, 'aria-label': `${s.label}: back to the default` }, 'Default');
  // (An amount, or rules with amounts in their lines, is shown and taken in the page's unit: amounts.js.)
  /** @type {{ show: (f: Form, v: any) => any, keep: (f: Form, v: any) => unknown } | null} (any: a number, or rules as text) */
  const money = s.unit === 'bb' ? { show: shown, keep: kept } : s.kind === 'json' && s.lines ? { show: shownRules, keep: keptRules } : null;
  const held = () => { const v = form()[s.key]; return v === undefined ? defaultsOf([s])[s.key] : v; };
  const value = () => (money ? money.show(form(), held()) : held());
  /** @param {unknown} v */
  const put = (v) => set(money ? money.keep(form(), v) : v);
  const unit = h('span', { class: 'faint' }, s.unit ? ` (${s.unit})` : '');
  /** @type {HTMLElement} */
  let control;
  /** @type {Array<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>} */
  let inputs;
  /** @type {HTMLSelectElement | null} */
  let menu = null;
  if (s.kind === 'select') {
    menu = select(menuOf(s, value()).map(([v, l]) => [v, l]), value(), (v) => set(v), { label: s.label });
    control = menu;
    inputs = [menu];
  } else if (s.kind === 'grid') {
    /** @param {string} r @param {string} c @param {string} rl @param {string} cl */
    const cell = (r, c, rl, cl) => {
      const i = h('input', { type: 'text', class: 'mono', 'aria-label': `${rl}, ${cl}`, 'data-row': r, 'data-col': c, value: value()?.[r]?.[c] ?? '' });
      i.addEventListener('input', () => { const v = structuredClone(value() || {}); (v[r] ??= {})[c] = i.value; set(v); });
      return s.look ? listField(i, s.look(r)) : i;
    };
    const rows = s.rows.map(([r, rl]) => h('tr', null, h('th', { scope: 'row' }, rl), s.cols.map(([c, cl]) => h('td', null, cell(r, c, rl, cl)))));
    control = h('div', { class: 'adv-grid' }, h('table', null, h('thead', null, h('tr', null, h('td'), s.cols.map(([, cl]) => h('th', { scope: 'col' }, cl)))), h('tbody', null, rows)));
    inputs = [...control.querySelectorAll('input')];
  } else if (s.kind === 'json') {
    const box = h('textarea', { class: 'mono', rows: 3, spellcheck: 'false', 'aria-label': s.label, value: value() ?? '' });
    box.addEventListener('input', () => put(box.value));
    control = box;
    inputs = [box];
  } else if (s.kind === 'text') {
    const box = h('input', { type: 'text', class: 'mono', 'aria-label': `${s.label}${s.unit ? ` (${s.unit})` : ''}`, value: value() ?? '' });
    box.addEventListener('input', () => set(box.value));
    control = box;
    inputs = [box];
  } else {
    const box = num(value(), { limits: false, step: s.int ? 1 : 'any', min: s.min, max: s.unit === 'bb' ? undefined : s.max, label: `${s.label}${s.unit ? ` (${s.unit})` : ''}`, onInput: (v) => put(v ?? '') });
    control = box;
    inputs = [box];
  }
  for (const i of inputs) i.setAttribute('aria-describedby', line.id);
  const el = h('div', { class: `fld adv-f${s.kind === 'grid' || s.kind === 'json' ? ' wide' : ''}`, 'data-arg': s.arg },
    h('div', { class: 'adv-l' }, h('span', { class: 'fld-l' }, s.label, unit), back), control, line, err);
  back.addEventListener('click', () => { startOver(el); set(defaultsOf([s])[s.key]); inputs[0].focus(); });

  /** @param {Form} f */
  function refresh(f) {
    const off = reasonOff(s, f);
    const v = value();
    if (s.unit === 'bb') {
      unit.textContent = ` (${unitText(f)})`;
      control.setAttribute('aria-label', `${s.label} (${unitText(f)})`);
    }
    const choices = s.kind === 'select' ? menuOf(s, v) : [];
    if (menu && choices.map((o) => String(o[0])).join() !== [...menu.options].map((o) => o.value).join()) {
      menu.replaceChildren(...choices.map(([x, l]) => h('option', { value: x }, l)));
      menu.value = v ?? '';
    }
    for (const i of inputs) {
      const { row, col } = i.dataset;
      const cellOff = s.kind === 'grid' && row && col ? s.colOff?.[col]?.(f) || s.rowOff?.(row, f) || '' : '';
      i.disabled = !!off || !!cellOff;
      const now = row && col ? v?.[row]?.[col] ?? '' : v ?? '';
      if (document.activeElement !== i && i.dataset.unread === undefined && String(i.value) !== String(now)) i.value = now;
      if (col) i.title = cellOff;
      if (s.kind === 'json' && 'placeholder' in i) i.placeholder = s.placeholder?.(f) ?? '';
      if (i instanceof HTMLInputElement && !col) i.placeholder = s.blank ?? s.defText?.(f) ?? '';
    }
    let choice = '';
    if (s.kind === 'select') {
      choices.forEach(([, l, , no], i) => { const why = no?.(f) || ''; const o = menu?.options[i]; if (!o) return; o.disabled = !!why; o.textContent = why ? `${l} (${why})` : l; });
      const o = s.options.find((x) => String(x[0]) === String(v));
      choice = o?.[2] || '';
    }
    const def = s.kind === 'select' ? s.options.find((x) => String(x[0]) === String(s.def))?.[1] : s.defText?.(f);
    // Unchanged, the field itself shows the default (the choice, or the placeholder).
    line.textContent = off ? `Not used: ${off}` : `${choice && isChanged(s, f) ? choice : s.help}${def && isChanged(s, f) ? `. Default: ${def}` : ''}`;
    el.classList.toggle('off', !!off);
    el.classList.toggle('changed', isChanged(s, f));
    back.hidden = !isChanged(s, f) && !el.querySelector('[data-unread]');
    const wrong = problemOf(s, f);
    err.hidden = !wrong;
    err.textContent = wrong;
    for (const i of inputs) if (wrong) i.setAttribute('aria-invalid', 'true'); else if (i.dataset.unread === undefined) i.removeAttribute('aria-invalid');
  }
  return { s, el, refresh, words: `${s.label} ${s.help} ${s.arg} ${(s.kind === 'select' ? menuOf(s, value()) : []).map((o) => o[1]).join(' ')} ${(s.kind === 'grid' ? s.cols : []).map((c) => c[1]).join(' ')}`.toLowerCase() };
}

/** @param {HTMLElement} el */
function focusField(el) {
  for (const x of [el, el.closest('.adv-g')]) if (x instanceof HTMLElement) x.hidden = false;
  for (let d = el.closest('details'); d; d = d.parentElement?.closest('details') ?? null) d.open = true;
  el.scrollIntoView?.({ block: 'center' });
  el.querySelector(/** @type {'input'} */ ('input:not(:disabled), select:not(:disabled), textarea:not(:disabled), button'))?.focus();
}

/** Opens and focuses the field of an API argument ("equity.payouts"; else the one of its parent), in the form on screen. @param {string} arg */
export function showArg(arg) {
  for (let at = String(arg || ''); at; at = at.includes('.') ? at.slice(0, at.lastIndexOf('.')) : '') {
    // A page may keep a second form out of sight (the tournament setup and the full form): the one shown counts.
    const all = marked(document, 'arg').filter((x) => x.dataset.arg?.split(' ').includes(at));
    const el = all.find((x) => !x.closest('[hidden]')) || all[0];
    if (el) { focusField(el); return true; }
  }
  return false;
}
