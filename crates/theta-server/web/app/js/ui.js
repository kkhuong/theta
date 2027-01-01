// theta app: small DOM helpers, number formats, toasts, a dialog, jobs with progress.
// Plain ES module, no dependencies outside web/.

import { jobs } from './api.js';
import { asProblem, controlsOf, isStop, Problem, problemOf } from './problem.js';
import { amountIn, plain, readAmount, readList } from './typed.js';

/** @import { AppDialog, Attrs, Child } from '#types/ui' */
/** @import { Arguments, Answers } from '#types/operations' */
/** @import { Operation, Progress } from '#types/server' */

/**
 * h('div', {class, onclick, ...}, ...children): an element. Never innerHTML.
 * @template {keyof HTMLElementTagNameMap} Tag
 * @param {Tag} tag @param {Attrs<HTMLElementTagNameMap[Tag]> | null} [attrs] @param {...Child} children
 */
export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  /** @type {Record<string, any>} (any: a property of whichever element it is, by its name) */
  const own = el;
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === 'class') el.className = String(v);
      else if (k === 'style' && typeof v === 'object') { for (const [p, x] of Object.entries(v)) { if (x == null) continue; if (p.startsWith('--')) el.style.setProperty(p, String(x)); else own.style[p] = x; } }
      else if (k === 'dataset') Object.assign(el.dataset, v);
      else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), /** @type {EventListener} */ (v));
      else if (k === 'value' || k === 'checked' || k === 'selected' || k === 'disabled' || k === 'hidden') own[k] = v;
      else el.setAttribute(k, v === true ? '' : NAMES_KEYS.includes(k) ? keysHere(String(v)) : String(v));
    }
  }
  append(el, children);
  return el;
}

/** A Mac: its keys are written ⌘ ⌥ ⇧, others' Ctrl, Alt, Shift. */
export const isMac = () => /Mac|iP(hone|ad)/.test(globalThis.navigator?.platform || '');
/** A text that names keys, written the Mac's way, as this computer's keyboard has them. @param {string} s */
export function keysHere(s) {
  if (!/[⌘⌥⇧]/.test(s)) return s;
  if (isMac()) return s;
  return s.replace(/⇧⌘/g, 'Ctrl+Shift+').replace(/⌘(?=[^\s+])/g, 'Ctrl+').replace(/⌘/g, 'Ctrl').replace(/⌥(?=[^\s+])/g, 'Alt+').replace(/⌥/g, 'Alt').replace(/⇧/g, 'Shift');
}
const NAMES_KEYS = ['title', 'placeholder'];

/** @param {Element} el @param {readonly Child[]} children */
function append(el, children) {
  for (const c of /** @type {unknown[]} */ (children).flat(Infinity)) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : keysHere(String(c)));
  }
}

/** Empties an element and puts `children` in it. @template {Element} El @param {El} el @param {...Child} children */
export function clear(el, ...children) {
  const refused = refusedIn(el);
  el.replaceChildren();
  append(el, children);
  putBack(el, refused);
  return el;
}
/** Puts `next` where `old` stands. @template {HTMLElement} El @param {HTMLElement} old @param {El} next @returns {El} */
export function replace(old, next) {
  const refused = [...(waiting.get(old) ?? []), ...refusedIn(old)];
  old.replaceWith(next);
  putBack(next, refused);
  return next;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
/** A 16px line icon from a path list (stroke, currentColor). @param {string | string[]} paths */
export function icon(paths, size = 16) {
  const s = document.createElementNS(SVG_NS, 'svg');
  s.setAttribute('viewBox', '0 0 16 16');
  s.setAttribute('width', String(size));
  s.setAttribute('height', String(size));
  s.setAttribute('aria-hidden', 'true');
  s.setAttribute('class', 'ico');
  for (const d of [paths].flat()) {
    const p = document.createElementNS(SVG_NS, 'path');
    p.setAttribute('d', d);
    s.append(p);
  }
  return s;
}
export const ICONS = {
  copy: ['M5.5 5.5h7v7h-7z', 'M3.5 10.5v-7h7'],
  paste: ['M5 3.5H3.5v10h9v-10H11', 'M6 2.5h4v2H6z'],
  play: ['M5 3.5v9l7-4.5z'],
  stop: ['M4.5 4.5h7v7h-7z'],
  back: ['M10 3.5L5.5 8l4.5 4.5'],
  lock: ['M4.5 7.5h7v6h-7z', 'M6 7.5V5.5a2 2 0 0 1 4 0v2'],
  unlock: ['M4.5 7.5h7v6h-7z', 'M6 7.5V5.5a2 2 0 0 1 4 0'],
  edit: ['M3 13l1-3.5L10.5 3l2.5 2.5L6.5 12z'],
  keyboard: ['M1.5 4.5h13v7h-13z', 'M4 7h1M7 7h1M10 7h1M5 9.5h6'],
  close: ['M4 4l8 8M12 4l-8 8'],
  download: ['M8 2.5v8M4.5 7.5L8 11l3.5-3.5', 'M3 13.5h10'],
  filter: ['M2.5 3.5h11L9 8.5v4l-2 1v-5z'],
  swap: ['M3 5.5h9.5L10 3M13 10.5H3.5L6 13'],
};

// ---------- numbers ----------

/** @type {Map<number, Intl.NumberFormat>} */
const nf = new Map();
/** @param {number} digits */
function numberFormat(digits) {
  const had = nf.get(digits) ?? new Intl.NumberFormat('en-US', { signDisplay: 'negative', minimumFractionDigits: digits, maximumFractionDigits: digits });
  nf.set(digits, had);
  return had;
}

/** A number of an answer; "–" stands for none. @typedef {number | null | undefined} Num */

/** Consistent formats: big blinds with 1 decimal, frequencies "X%", chips, money. */
export const fmt = {
  /** @type {(x: Num | string, d?: number) => string} */
  num: (x, d = 1) => (x == null || !Number.isFinite(Number(x)) ? '–' : numberFormat(d).format(Number(x))),
  /** An amount as typed: 0.125, 2,500; no zeros behind it. @type {(x: Num | string) => string} */
  amount: (x) => (x == null || !Number.isFinite(Number(x)) ? '–' : Number(x).toLocaleString('en-US', { maximumFractionDigits: 6 })),
  /** @type {(x: Num, d?: number) => string} */
  bb: (x, d = 1) => (x == null || !Number.isFinite(x) ? '–' : `${numberFormat(d).format(x)}`),
  /** A frequency 0..1 as "43%"; under 1% with a decimal. @type {(x: Num) => string} */
  pct: (x) => {
    if (x == null || !Number.isFinite(x)) return '–';
    const p = x * 100;
    if (p > 0 && p < 1) return `${p.toFixed(1)}%`;
    if (p > 99 && p < 100) return `${p.toFixed(1)}%`;
    return `${Math.round(p)}%`;
  },
  /** Seconds as 45 s, 3:05, 3 h 13 min. @type {(s: Num) => string} */
  time: (s) => {
    if (s == null || !Number.isFinite(s)) return '–';
    const all = Math.max(0, Math.round(s));
    if (all < 60) return `${all} s`;
    if (all < 3600) return `${Math.floor(all / 60)}:${String(all % 60).padStart(2, '0')}`;
    const min = Math.round(all / 60);
    return `${Math.floor(min / 60)} h ${min % 60} min`;
  },
  /** A frequency with one decimal, for tables. @type {(x: Num) => string} */
  pct1: (x) => (x == null || !Number.isFinite(x) ? '–' : `${(x * 100).toFixed(1)}%`),
  /** @type {(x: Num, d?: number) => string} */
  signed: (x, d = 2) => (x == null || !Number.isFinite(x) ? '–' : `${x > 0 ? '+' : x < 0 ? '−' : ''}${numberFormat(d).format(Math.abs(x))}`),
  /** @type {(x: Num) => string} */
  combos: (x) => (x == null || !Number.isFinite(x) ? '–' : x >= 100 || Math.abs(x - Math.round(x)) < 0.05 ? numberFormat(0).format(x) : numberFormat(1).format(x)),
  /** @type {(x: Num) => string} */
  money: (x) => (x == null || !Number.isFinite(x) ? '–' : `$${numberFormat(x >= 1000 ? 0 : 2).format(x)}`),
};

// ---------- small controls ----------

/**
 * A segmented control: one tab stop, arrows move. options: [[value, label, tooltip]]. `setValue` shows another without a call of `onChange`.
 * @template {string | number | boolean | null} V
 * @param {ReadonlyArray<readonly [V, string, (string | null)?]>} options @param {V} value @param {((v: V) => unknown) | null} [onChange] @param {{ label?: string, small?: boolean }} [look]
 */
export function segmented(options, value, onChange, { label = '', small = false } = {}) {
  const el = h('div', { class: `seg${small ? ' seg-sm' : ''}`, role: 'radiogroup', 'aria-label': label });
  const buttons = options.map(([v, text, title]) => {
    const b = h('button', { type: 'button', role: 'radio', title: title || null, 'data-value': v }, text);
    b.addEventListener('click', () => set(v, true));
    return b;
  });
  el.append(...buttons);
  /** @param {V} v @param {boolean} fire */
  function set(v, fire) {
    value = v;
    for (const b of buttons) {
      const on = b.dataset.value === String(v);
      b.setAttribute('aria-checked', on ? 'true' : 'false');
      b.tabIndex = on ? 0 : -1;
    }
    if (fire) onChange?.(v);
  }
  el.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const i = options.findIndex(([v]) => String(v) === String(value));
    const j = (i + (e.key === 'ArrowRight' ? 1 : options.length - 1)) % options.length;
    set(options[j][0], true);
    buttons[j].focus();
  });
  set(value, false);
  return Object.assign(el, { setValue: (/** @type {V} */ v) => set(v, false) });
}

/** A labelled field: <label class="fld"><span>Label</span>control<small>hint</small></label> @param {Child} label @param {Child} control @param {Child} [hint] */
export function field(label, control, hint) {
  return h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, label), control, hint ? h('small', { class: 'fld-h' }, hint) : null);
}

// ---------- what is typed and cannot be read ----------
//
// One rule for every field, form and button of the app:
//   - a text that is not read stays in its field, marked with the reason, and changes nothing: no listener of a number field hears of it;
//   - it stays through every redraw (`clear`, `replace`), until it is mended or `startOver` says that the form begins anew;
//   - what starts work (a main button, ⌘↵) goes to the first such field of its form, or to an empty one that needs a number, and starts nothing (`guard`).

/** How a field is looked at again after its text was put into it. @type {WeakMap<Element, () => void>} */
const looks = new WeakMap();
/**
 * A field whose text is read by one of the readers of typed.js. What it cannot read is marked with the reason, and its form does not solve (`readable`).
 * @template {HTMLInputElement | HTMLTextAreaElement} El
 * @param {El} el @param {(text: string) => string | null | undefined} why the reason, nothing for a text that is read
 */
export function checked(el, why) {
  const look = () => markUnread(el, why(typedIn(el)) || null);
  looks.set(el, look);
  el.addEventListener('input', look);
  look();
  return el;
}

/** What a field is called on the form, in either unit. @param {HTMLElement} el */
const nameOf = (el) => (el.getAttribute('aria-label') || el.closest('.fld')?.querySelector('.fld-l')?.textContent || '').replace(/ \((bb|chips)\)$/, '');
/** What a field is, whatever its label says now: its own `key`, or its name. @param {HTMLElement} el */
const keyOf = (el) => el.dataset.key || nameOf(el);
/** The fields of `scope` with this key. @param {ParentNode} scope @param {string} key */
const alike = (scope, key) => [...scope.querySelectorAll(/** @type {'input'} */ ('input, textarea'))].filter((x) => keyOf(x) === key);
/** A refused text and where it stood: in the `nth` field with that key. @typedef {{ text: string, key: string, nth: number, active: boolean }} Refused */
/** @param {Element} scope @returns {Refused[]} */
const refusedIn = (scope) => marked(scope, 'unread').map((el) => {
  const key = keyOf(el);
  return { text: typedIn(/** @type {HTMLInputElement} */ (el)), key, nth: alike(scope, key).indexOf(/** @type {HTMLInputElement} */ (el)), active: el === document.activeElement };
});
/** What was refused in a part of a page whose field is not drawn again yet (a section that asks the server first). @type {WeakMap<Element, Refused[]>} */
let waiting = new WeakMap();
/** The refused texts into the same fields of a form that was drawn again, and those that wait for the part `scope` belongs to. @param {Element} scope @param {Refused[]} refused */
function putBack(scope, refused) {
  if (refused.length) waiting.set(scope, [...(waiting.get(scope) ?? []).filter((r) => !refused.some((x) => x.key === r.key && x.nth === r.nth)), ...refused]);
  for (let p = /** @type {Element | null} */ (scope); p; p = p.parentElement) {
    const left = waiting.get(p) && intoFields(p, waiting.get(p) ?? []);
    if (left?.length) waiting.set(p, left); else waiting.delete(p);
  }
}
/** Writes the refused texts into their fields under `scope`; those without a field there are returned. @param {Element} scope @param {Refused[]} refused */
function intoFields(scope, refused) {
  return refused.filter((r) => {
    const el = alike(scope, r.key)[r.nth];
    const look = el && looks.get(el);
    if (!el || !look) return true;
    if (el.dataset.unread === undefined) { writeText(el, r.text); look(); }
    if (r.active) el.focus({ preventScroll: true });
    return false;
  });
}
/** The form of `scope` begins anew (a preset, another spot): what was refused in it goes. @param {ParentNode} [scope] */
export const startOver = (scope = document) => { for (const el of marked(scope, 'unread')) delete el.dataset.unread; waiting = new WeakMap(); };
/** A field with a list of amounts: what is not read is marked, and where a comma was taken for one between thousands the numbers stand under it. @template {HTMLInputElement | HTMLTextAreaElement} E @param {E} el @returns {E} */
export function listField(el) {
  const note = h('small', { class: 'fld-h list-read', role: 'status' });
  const look = () => {
    const { shown } = readList(el.value);
    note.textContent = shown ? `Read as ${shown}` : '';
    if (shown && !note.isConnected) el.after(note);
    if (!shown) note.remove();
  };
  checked(el, (t) => readList(t).why);
  el.addEventListener('input', look);
  queueMicrotask(look);
  return el;
}
/** The tooltips of marked fields, to come back. @type {WeakMap<Element, string>} */
const titles = new WeakMap();
/** @param {HTMLElement} el @param {string | null} why null: it is read */
function markUnread(el, why) {
  if (!why && el.dataset.unread === undefined) return;
  const next = el.nextElementSibling;
  if (next?.classList.contains('unread')) next.remove();
  if (!why) { delete el.dataset.unread; el.removeAttribute('aria-invalid'); el.title = titles.get(el) ?? ''; return; }
  if (el.dataset.unread === undefined) titles.set(el, el.title);
  el.title = el.dataset.unread = why;
  el.setAttribute('aria-invalid', 'true');
  if (el.parentElement?.classList.contains('fld')) el.after(h('small', { class: 'unread', role: 'status' }, why));
}
/** The text in a field as it was typed (a number field's `value` is the number read from it). @type {WeakMap<Element, () => string>} */
const typedTexts = new WeakMap();
/** @param {HTMLInputElement | HTMLTextAreaElement} el */
const typedIn = (el) => typedTexts.get(el)?.() ?? el.value;
/** Writes a text into a field as if typed: the `value` of a number field takes what is read as a number only. @param {HTMLInputElement | HTMLTextAreaElement} el @param {string} text */
const writeText = (el, text) => { const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value'); if (own?.set) own.set.call(el, text); else el.value = text; };

/** Refuses a form with something in it that is not read: a Problem that says where and why. Every page asks before it solves, every dialog before it closes with its main button.
 *  @param {ParentNode} scope */
export function readable(scope) {
  const here = (/** @type {HTMLElement} */ x) => !x.matches(':disabled') && !x.closest('[hidden]');
  const el = marked(scope, 'unread').find(here) || marked(scope, 'needs').find((x) => here(x) && !typedIn(/** @type {HTMLInputElement} */ (x)).trim());
  if (!el) return;
  const arg = el.closest('[data-arg]');
  const name = nameOf(el);
  // (A field without a name of the API's gets one for showProblem.)
  for (const x of marked(scope, 'arg')) if (x.dataset.arg === UNREAD) delete x.dataset.arg;
  if (!(arg instanceof HTMLElement)) el.dataset.arg = UNREAD;
  throw new Problem(`${name ? `${name}: ` : ''}${el.dataset.unread ?? NEEDED}`, { field: arg instanceof HTMLElement ? arg.dataset.arg?.split(' ')[0] : UNREAD });
}
const UNREAD = 'unread';
const NEEDED = 'Enter a number.';

/** The buttons that start work; one of them that only goes somewhere says so (`button({ idle: true })`). */
const STARTERS = '.primary, .pl-primary, [data-starts]';
/** The form a button belongs to: its dialog, or the page. @param {Element | null} el */
const formOf = (el) => /** @type {HTMLElement | null} */ (el?.closest('dialog') ?? document.getElementById('main'));
/** Stops what starts work while a field of its form is refused, and goes to that field. @param {Event} e @param {HTMLElement | null} from */
function guard(e, from) {
  const scope = formOf(from);
  if (!scope) return;
  try { readable(scope); } catch (why) {
    e.preventDefault();
    e.stopImmediatePropagation();
    /** The form's own line for what is wrong, the nearest to the button. @type {HTMLElement | null} */
    let line = null;
    for (let p = from?.parentElement; p && !line; p = p === scope ? null : p.parentElement) line = [...p.querySelectorAll(/** @type {'p'} */ ('.err[role="alert"], .pl-problem'))].find((x) => !x.closest('.fld')) ?? null;
    if (!line) toast(why, 'error');
    showProblem(line ?? h('p'), why, scope);
  }
}
globalThis.document?.addEventListener?.('click', (e) => {
  const b = e.target instanceof Element ? e.target.closest('button') : null;
  if (b?.matches(STARTERS) && !b.matches('[data-idle], :disabled')) guard(e, b);
}, true);
globalThis.document?.addEventListener?.('keydown', (e) => {
  if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) guard(e, e.target instanceof HTMLElement && e.target.closest('dialog') ? e.target : document.getElementById('main'));
}, true);

/**
 * A number field. Its text is read by typed.js: 1,000 and 12.5; what is none (12,5) is marked with how to write it, as is what is under `min`, not over `above`, over `max`
 * or, with `int`, no whole number. `onInput` gets null for an empty one and hears nothing of a refused one; `needs`: an empty one is refused too. `value` is the number as text ("" for none, and what was typed where it is not read). The arrow keys go by `step`.
 * @param {number | string | null | undefined} value
 * @param {{ min?: number, max?: number, above?: number, int?: boolean, needs?: boolean, limits?: boolean, step?: number | string, width?: string, onInput?: (v: number | null) => unknown, label?: string, placeholder?: string | number, title?: string, disabled?: boolean, class?: string, id?: string, key?: string }} [options] `key`: what the field is, where its label changes (a player who takes another position)
 */
export function num(value, { min, max, above, int = false, needs = false, limits = true, step = 'any', width, onInput, label, placeholder, title, disabled, class: also = '', id, key } = {}) {
  const el = h('input', { type: 'text', class: `num-in ${also}`.trim(), id: id || null, value: plain(value), inputmode: 'decimal', autocomplete: 'off', spellcheck: 'false', 'aria-label': label || null, placeholder: placeholder ?? null, title: title || null, disabled: !!disabled, style: width ? { width } : null });
  const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value');
  const typed = () => (own?.get ? own.get.call(el) : el.value);
  if (own?.get) {
    typedTexts.set(el, typed);
    Object.defineProperty(el, 'value', {
      configurable: true,
      get: () => { const r = readAmount(typed()); return r.why ? typed() : String(r.value ?? ''); },
      set: (x) => { own.set?.call(el, typeof x === 'number' ? plain(x) : x); markUnread(el, null); },
    });
  }
  let touched = false; // (A form's own number is not refused before somebody types.)
  el.addEventListener('input', () => { touched = true; });
  checked(el, (text) => {
    const { value: x, why } = readAmount(text);
    if (why || !touched) return why;
    if (x == null) return needs ? NEEDED : null;
    if (limits && min != null && max != null && (x < min || x > max)) return `From ${plain(min)} to ${plain(max)}.`;
    if (limits && min != null && x < min) return `At least ${plain(min)}.`;
    if (above != null && x <= above) return `Above ${plain(above)}.`;
    if (limits && max != null && x > max) return `At most ${plain(max)}.`;
    return int && !Number.isInteger(x) ? 'A whole number.' : null;
  });
  looks.set(el, ((look) => () => { touched = true; look?.(); })(looks.get(el)));
  if (needs) el.dataset.needs = '';
  if (key) el.dataset.key = key;
  for (const kind of ['input', 'change']) el.addEventListener(kind, (e) => { if (el.dataset.unread !== undefined) e.stopImmediatePropagation(); });
  if (onInput) el.addEventListener('input', () => onInput(amountIn(typed())));
  el.addEventListener('keydown', (e) => {
    if ((e.key !== 'ArrowUp' && e.key !== 'ArrowDown') || e.altKey || e.ctrlKey || e.metaKey) return;
    const now = amountIn(typed()) ?? 0;
    if (Number.isNaN(now)) return;
    e.preventDefault();
    const next = now + (Number(step) || 1) * (e.key === 'ArrowUp' ? 1 : -1);
    el.value = String(Number(Math.min(max ?? Infinity, Math.max(min ?? -Infinity, next)).toFixed(6)));
    for (const kind of ['input', 'change']) el.dispatchEvent(new Event(kind, { bubbles: true }));
  });
  return el;
}

/**
 * @param {string | null | undefined} value
 * @param {{ placeholder?: string, onInput?: (v: string) => unknown, label?: string, mono?: boolean, disabled?: boolean }} [options]
 */
export function text(value, { placeholder = '', onInput, label, mono = false, disabled = false } = {}) {
  const el = h('input', { type: 'text', value: value ?? '', placeholder, spellcheck: 'false', autocomplete: 'off', class: mono ? 'mono' : null, 'aria-label': label || null, disabled });
  if (onInput) el.addEventListener('input', () => onInput(el.value));
  return el;
}

/**
 * @param {ReadonlyArray<readonly [string | number, string]>} options @param {string | number | null | undefined} value @param {((v: string) => unknown) | null} [onChange]
 * @param {{ label?: string }} [options_]
 */
export function select(options, value, onChange, { label } = {}) {
  const el = h('select', { 'aria-label': label || null }, options.map(([v, t]) => h('option', { value: v, selected: String(v) === String(value) }, t)));
  if (onChange) el.addEventListener('change', () => onChange(el.value));
  return el;
}

/**
 * @param {string | null} label @param {((e: MouseEvent) => unknown) | null} [onClick]
 * `idle`: a main button that starts nothing from the form; `starts`: one that looks like the others and does (`guard`).
 * @param {{ kind?: string, idle?: boolean, starts?: boolean, title?: string | null, ico?: keyof typeof ICONS | string[], keys?: string, disabled?: boolean }} [look]
 */
export function button(label, onClick, { kind = '', idle = false, starts = false, title, ico, keys, disabled } = {}) {
  const b = h('button', { type: 'button', class: `btn ${kind}`.trim(), title: title || null, disabled, 'data-idle': idle, 'data-starts': starts },
    ico ? icon(typeof ico === 'string' ? ICONS[ico] : ico) : null, label ? h('span', null, label) : null, keys ? h('kbd', null, keys) : null);
  if (onClick) b.addEventListener('click', onClick);
  return b;
}

// ---------- toasts ----------

/** @type {HTMLElement | null} */
let toastHost = null;
/** A short note at the bottom. An error (the Error itself, or its text) stays longer, can be closed and shows its details.
 *  @param {any} message (any: a text, or whatever was thrown) @param {'info' | 'error' | 'ok'} kind */
export function toast(message, kind = 'info') {
  if (!toastHost) {
    toastHost = h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' });
    document.body.append(toastHost);
  }
  if (kind === 'error' && isStop(message)) { message = message.plain; kind = 'info'; }
  const error = kind === 'error';
  const t = h('div', { class: `toast toast-${kind}`, role: error ? 'alert' : null }, error ? problemBody(asProblem(message)) : message);
  /** @type {Array<ReturnType<typeof setTimeout>>} */
  let timers = [];
  /** @param {number} ms */
  const leave = (ms) => { timers = [setTimeout(() => t.classList.add('out'), ms), setTimeout(() => t.remove(), ms + 400)]; };
  if (error) {
    t.append(h('button', { type: 'button', class: 'toast-x', 'aria-label': 'Close', onclick: () => t.remove() }, '×'));
    // Being read: it stays until it is closed.
    t.querySelector('details')?.addEventListener('toggle', () => timers.forEach(clearTimeout));
  }
  // An open dialog is on top of everything outside it: its errors are shown in it.
  const open = [...document.querySelectorAll('dialog[open]')].pop();
  const host = error && open ? open.querySelector('.toasts') || open.appendChild(h('div', { class: 'toasts', role: 'status' })) : toastHost;
  host.append(t);
  // A sentence or two takes longer to read than "Saved".
  leave(error ? 10000 : t.textContent.length > 80 ? 6000 : 2600);
}

// ---------- problems ----------

/** What is wrong, what to do, and the technical text behind "Details". @param {import('./problem.js').Problem} p */
function problemBody(p) {
  return [h('span', { class: 'pr-what' }, p.plain), p.fix ? [' ', h('span', { class: 'pr-fix' }, p.fix)] : null,
    p.details && p.details !== p.plain ? h('details', { class: 'pr-more' }, h('summary', null, 'Details'), h('code', null, p.details)) : null];
}

/** An error in the place of what could not be shown. @param {unknown} e */
export function problemEl(e, { small = false } = {}) {
  const p = asProblem(e);
  return h('div', { class: `err pr${small ? ' small' : ''}${isStop(p) ? ' pr-note' : ''}`, role: 'alert' }, problemBody(p));
}

/** Takes the marks of an earlier problem off a form. @param {HTMLElement | null} el @param {HTMLElement | null} [scope] */
export function clearProblem(el, scope = null) {
  if (el) { clear(el); el.hidden = true; el.classList.remove('pr-note'); }
  for (const x of scope ? marked(scope, 'problem') : []) { delete x.dataset.problem; x.removeAttribute('aria-invalid'); }
}

/** The elements of `scope` with data-`name`. @param {ParentNode} scope @param {string} name @returns {HTMLElement[]} */
export const marked = (scope, name) => [...scope.querySelectorAll(`[data-${name}]`)].filter((x) => x instanceof HTMLElement);

/**
 * Shows an error in `el` (a form's own line) and marks its field: the element of `scope` whose data-arg has the
 * error's `field` (or the part of it the form has: "bets.river.bet", else "bets.river", else "bets"). A closed section it
 * is in opens, it scrolls into view and has the cursor. The mark goes at the next edit in it. A field that is not drawn is not marked.
 * @param {HTMLElement} el @param {unknown} e @param {HTMLElement | null} [scope]
 */
export function showProblem(el, e, scope = null) {
  const p = asProblem(e);
  clearProblem(el, scope);
  clear(el, problemBody(p));
  el.classList.toggle('pr-note', isStop(p));
  el.classList.add('pr');
  el.hidden = false;
  if (!scope) return;
  const hit = controlsOf(p.field, marked(scope, 'arg'));
  for (const x of hit) {
    // A setting of an Advanced section (advanced.js) that its search box filtered out comes back.
    if (x.classList.contains('adv-f')) for (const y of [x, x.closest('.adv-g')]) if (y instanceof HTMLElement) y.hidden = false;
    for (let d = x.closest('details'); d; d = d.parentElement?.closest('details') ?? null) d.open = true;
    x.dataset.problem = '1';
    x.setAttribute('aria-invalid', 'true');
    const off = () => { delete x.dataset.problem; x.removeAttribute('aria-invalid'); };
    x.addEventListener('input', off, { once: true });
  }
  hit[0]?.scrollIntoView?.({ block: 'center' }); // (nearest would leave it under the form's sticky Solve bar)
  const box = /** @type {'input'} */ ('input:not(:disabled), select:not(:disabled), textarea:not(:disabled)');
  (hit[0]?.matches(box) ? hit[0] : hit[0]?.querySelector(box))?.focus({ preventScroll: true });
}

/** Names a control for showProblem: the API's name of the argument it fills (several with spaces between them).
 *  @template {HTMLElement} El @param {string} name @param {El} el */
export function named(name, el) { el.dataset.arg = name; return el; }

// ---------- dialog ----------

/** One button that only closes. @type {any} (any: its null is the `V` of whichever dialog has no buttons of its own) */
const CLOSE = [['Close', null, 'primary']];

/**
 * A modal dialog built on <dialog>. Resolves with the value of the button pressed (null on Escape or a click
 * outside it). tall: the body may use the window's height (the range editor: its grid fits the window).
 * dirty: a click outside asks "Discard changes?" first only where real work would be lost (the owner, 2026-12-17):
 * () => true while the dialog holds such changes (the range editor), or true for a form whose fields are the work
 * itself (Settings, Save, a structure or saved range being written): it asks once the user edited a field. Without
 * it (option-only dialogs: Quick analyze, exports, a run's options) a click outside closes at once.
 * accept: does what the button is for before the dialog closes. Where it refuses (throws) the dialog stays as it is, what was typed too, and says why.
 * @template [V=null]
 * @param {{ title: string, body: Child, buttons?: ReadonlyArray<readonly [string, V, string?]>, width?: number, tall?: boolean, dirty?: AppDialog['dirty'] | null, accept?: ((value: V) => unknown) | null }} options
 * @returns {Promise<V | null>}
 */
export function dialog({ title, body, buttons = CLOSE, width = 520, tall = false, dirty = null, accept = null }) {
  return new Promise((resolve) => {
    /** @type {AppDialog} */
    const d = h('dialog', { class: `dlg${tall ? ' dlg-tall' : ''}`, style: { width: `min(${width}px, calc(100vw - 32px))` } });
    if (dirty) d.dirty = dirty;
    /** @param {V | null} v */
    const close = (v) => { d.close(); d.remove(); resolve(v); };
    const said = h('div', { class: 'err dlg-err', hidden: true });
    /** @param {V} v @param {string | undefined} kind */
    const press = async (v, kind) => {
      if (v == null) { close(v); return; }
      const all = [...d.querySelectorAll(/** @type {'button'} */ ('footer button'))];
      for (const b of all) b.disabled = true;
      try {
        if (kind === 'primary') readable(d);
        await accept?.(v);
        close(v);
      } catch (e) { showProblem(said, e, d); } finally { for (const b of all) b.disabled = false; }
    };
    d.append(
      h('header', null, h('h2', null, title), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: () => close(null) }, icon(ICONS.close))),
      h('div', { class: 'dlg-body' }, body), said,
      h('footer', null, buttons.map(([label, value, kind]) => h('button', { type: 'button', class: `btn ${kind || ''}`, 'data-idle': true, onclick: () => press(value, kind) }, label))),
    );
    d.addEventListener('cancel', (e) => { e.preventDefault(); close(null); });
    // Enter in a dialog's one text field is its main button.
    d.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' || e.defaultPrevented || e.isComposing || !(e.target instanceof HTMLInputElement) || e.target.type !== 'text' || d.querySelectorAll('.dlg-body input[type="text"], .dlg-body textarea').length !== 1) return;
      e.preventDefault();
      d.querySelector(/** @type {'button'} */ ('footer .primary'))?.click();
    });
    document.body.append(d);
    d.showModal();
    const first = d.querySelector(/** @type {'input'} */ ('textarea, input, select')) || d.querySelector(/** @type {'button'} */ ('footer .primary'));
    // Focus without scrolling: a tall body (the range editor) must open at its top.
    first?.focus({ preventScroll: true });
    const scroller = d.querySelector('.dlg-body');
    if (scroller) scroller.scrollTop = 0;
  });
}

// A click outside a modal dialog (on its backdrop) does what Escape does: the dialog's own cancel (the owner, 2026-12-17).
// Every <dialog> opened with showModal() gets it, the shared dialog() and the bespoke ones alike; a dialog that keeps
// Escape from closing it (a run in progress) stays open. Only a press and a release both outside the dialog's box
// count, so a drag that starts inside (painting the range grid) and ends outside never closes it. Only a dialog that
// says it holds work (d.dirty: a function, or true for a form, with a field the user edited) first asks "Discard
// changes?", in the app; option-only dialogs close at once.
/** @param {AppDialog} d @param {MouseEvent} e */
const outsideBox = (d, e) => {
  const r = d.getBoundingClientRect();
  return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
};
/** @type {(x: EventTarget | null) => x is AppDialog} */
const isDialog = (x) => x instanceof HTMLDialogElement && x.open;
/** @type {AppDialog | null} */
let pressedOn = null; // the dialog whose backdrop the pointer went down on
document.addEventListener('pointerdown', (e) => { pressedOn = isDialog(e.target) && outsideBox(e.target, e) ? e.target : null; }, true);
document.addEventListener('click', (e) => {
  const d = pressedOn;
  pressedOn = null;
  if (!d || e.target !== d || !isDialog(d) || !outsideBox(d, e)) return;
  e.preventDefault();
  dismissDialog(d);
}, true);
// A field the user changed in a dialog (not a search box): its changes would be lost.
/** @param {Event} e */
const edited = (e) => {
  const t = /** @type {HTMLInputElement} */ (e.target);
  /** @type {AppDialog | null | undefined} */
  const d = t.closest?.('dialog');
  if (d && t.type !== 'search' && !t.closest('[data-no-dirty]')) d.edited = true;
};
document.addEventListener('input', edited, true);
document.addEventListener('change', edited, true);

/** Closes a dialog as Escape would (its cancel event), asking first when it holds work that would be lost. @param {AppDialog} d */
export async function dismissDialog(d) {
  const dirty = typeof d.dirty === 'function' ? d.dirty() : d.dirty === true && !!d.edited;
  if (dirty) {
    if (d.asking) return;
    d.asking = true;
    const ok = await dialog({
      title: 'Discard changes?',
      body: h('p', null, 'This dialog has changes that are not used or saved yet. Closing it loses them.'),
      buttons: [['Keep editing', null], ['Discard changes', true, 'danger']], width: 420,
    });
    d.asking = false;
    if (!ok || !d.open) return;
  }
  const ev = new Event('cancel', { cancelable: true });
  d.dispatchEvent(ev);
  if (!ev.defaultPrevented && d.open) d.close();
}

// ---------- clipboard ----------

/** @param {string} textValue */
export async function copyText(textValue, what = 'Copied') {
  try {
    await navigator.clipboard.writeText(textValue);
    toast(what);
  } catch {
    // Without clipboard permission: show it to copy by hand.
    const ta = h('textarea', { class: 'mono', rows: 8, readonly: true }, textValue);
    dialog({ title: 'Copy', body: [h('p', { class: 'muted' }, 'Select the text and copy it (⌘C).'), ta] });
    setTimeout(() => ta.select(), 50);
  }
}

// ---------- jobs ----------

/** @param {number} ms */
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Runs an operation as a server job. onProgress(progress) while it runs. Returns
 * { promise, cancel() }; the promise resolves with the result (a cancelled job resolves with
 * what it had, result.cancelled may say so).
 * @template {Operation} Name
 * @param {Name} op @param {Arguments[Name]} args @param {(p: Progress) => unknown} [onProgress]
 */
export function runJob(op, args, onProgress) {
  /** @type {number | null} */
  let started = null;
  let cancelled = false;
  /** @returns {Promise<Answers[Name]>} */
  const work = async () => {
    const id = await jobs.start(op, args);
    started = id;
    if (cancelled) await jobs.cancel(id).catch(() => {}); // cancelled before the job had its number
    let wait = 120;
    for (;;) {
      const s = await jobs.status(id, op);
      if (s.state === 'done') { jobs.forget(id); return /** @type {Answers[Name]} */ (s.result); }
      if (s.state === 'failed') { jobs.forget(id); throw problemOf(s); }
      if (s.progress) onProgress?.(s.progress);
      await sleep(wait);
      wait = Math.min(wait + 60, 400);
    }
  };
  return {
    promise: work(),
    cancel: async () => { cancelled = true; if (started != null) await jobs.cancel(started).catch(() => {}); },
    get cancelled() { return cancelled; },
  };
}

// ---------- storage ----------

/** The spot a tab works on: its form, the solve on screen and where it is looked at. Each tab keeps its own over a reload; a new tab begins with the last one's. */
const OF_THE_TAB = /^(postflop\.(form|handle|solvedArgs|solvedInfo|solvedSpot|simPath|simView)|multiway\.(form|last)|preflop\.(kind|tForm|cForm|qForm|lastSpot|simPath|current))$/;
/** A new tab takes all of the last one's at once, and is on its own from then on: what it lacks is missing, whatever another tab keeps meanwhile. */
const ownTab = (() => {
  try {
    if (sessionStorage.getItem('theta.tab')) return true;
    for (const key of Object.keys(localStorage)) {
      const t = localStorage.getItem(key);
      if (OF_THE_TAB.test(key.replace(/^theta\./, '')) && t != null) sessionStorage.setItem(key, t);
    }
    sessionStorage.setItem('theta.tab', '1');
    return sessionStorage.getItem('theta.tab') != null;
  } catch { return false; }
})();
export const store = {
  /** What was kept, as it was kept: by an earlier version perhaps. @template T @param {string} key @param {T} fallback @returns {T} */
  get(key, fallback) {
    try {
      const from = ownTab && OF_THE_TAB.test(key) ? sessionStorage : localStorage;
      return JSON.parse(from.getItem(`theta.${key}`) ?? 'null') ?? fallback;
    } catch { return fallback; }
  },
  /** @param {string} key @param {unknown} value */
  set(key, value) {
    try {
      localStorage.setItem(`theta.${key}`, JSON.stringify(value));
      if (OF_THE_TAB.test(key)) sessionStorage.setItem(`theta.${key}`, JSON.stringify(value));
    } catch { /* refused */ }
  },
};

/** A progress bar: { el, set(fraction, label), done() } */
export function progressBar() {
  const fill = h('div', { class: 'pb-fill' });
  const label = h('span', { class: 'pb-label' });
  const el = h('div', { class: 'pb', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100 }, h('div', { class: 'pb-track' }, fill), label);
  return {
    el,
    /** @param {number | null | undefined} f 0 to 1, null while nobody knows @param {string} [text] */
    set(f, text) {
      const p = Math.max(0, Math.min(1, f ?? 0));
      fill.style.width = `${(p * 100).toFixed(1)}%`;
      el.setAttribute('aria-valuenow', String(Math.round(p * 100)));
      label.textContent = text || '';
      el.classList.toggle('indeterminate', f == null);
    },
  };
}

// ---------- app-wide state shared by the pages ----------

/** @typedef {(value: any) => unknown} Listener (any: what an event carries is its own) */
/** @type {Map<string, Set<Listener>>} */
const listeners = new Map();
/** A tiny event bus: bus.on(name, fn) -> off(); bus.emit(name, value). */
export const bus = {
  /** @param {string} name @param {Listener} fn */
  on(name, fn) {
    const of = listeners.get(name) ?? new Set();
    listeners.set(name, of.add(fn));
    return () => of.delete(fn);
  },
  /** @param {string} name @param {unknown} [value] */
  emit(name, value) { for (const fn of [...(listeners.get(name) || [])]) { try { fn(value); } catch (e) { console.error(e); } } },
};

/** Hand-offs between pages: a range sent to the editor, ranges sent to the postflop builder.
 *  @type {{ editor: any, postflop: any, multiway: any, ranges: any[], review: any }} (any: each pair of pages has its own; the page that takes it says what) */
export const handoff = { editor: null, postflop: null, multiway: null, ranges: [], review: null };

/**
 * kv(['Pot', '5.9bb'], ['Eff', '96.8bb'], 'Chip EV'): a row of label–value facts (.kv-row), spaced apart with no glyph between them.
 * A pair is [label, value]; a bare string or Node is a value without a label. Pairs with an empty value are skipped.
 * An array as the only argument is taken as the list of pairs.
 * @param {...any} pairs (any: the two forms above)
 */
export function kv(...pairs) {
  const list = pairs.length === 1 && Array.isArray(pairs[0]) && Array.isArray(pairs[0][0]) ? pairs[0] : pairs;
  const items = [];
  for (const p of list) {
    const [k, v] = Array.isArray(p) ? p : [null, p];
    if (v === null || v === undefined || v === false || v === '') continue;
    items.push(h('span', { class: 'kv-i' }, k ? [h('span', { class: 'kv-k' }, k), ' '] : null, h('span', { class: 'kv-v' }, v)));
  }
  return h('span', { class: 'kv-row' }, items);
}
