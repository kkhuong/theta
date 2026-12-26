// theta app: small DOM helpers, number formats, toasts, a dialog, jobs with progress.
// Plain ES module, no dependencies outside web/.

import { jobs } from './api.js';
import { asProblem, controlsOf, isStop, problemOf } from './problem.js';

/** h('div', {class, onclick, ...}, ...children): an element. Never innerHTML. */
export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === 'class') el.className = v;
      else if (k === 'style' && typeof v === 'object') { for (const [p, x] of Object.entries(v)) { if (x == null) continue; if (p.startsWith('--')) el.style.setProperty(p, x); else el.style[p] = x; } }
      else if (k === 'dataset') Object.assign(el.dataset, v);
      else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
      else if (k === 'value' || k === 'checked' || k === 'selected' || k === 'disabled' || k === 'hidden') el[k] = v;
      else el.setAttribute(k, v === true ? '' : v);
    }
  }
  append(el, children);
  return el;
}

function append(el, children) {
  for (const c of children.flat(Infinity)) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : String(c));
  }
}

export function clear(el, ...children) {
  el.replaceChildren();
  append(el, children);
  return el;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
/** A 16px line icon from a path list (stroke, currentColor). */
export function icon(paths, size = 16) {
  const s = document.createElementNS(SVG_NS, 'svg');
  s.setAttribute('viewBox', '0 0 16 16');
  s.setAttribute('width', size);
  s.setAttribute('height', size);
  s.setAttribute('aria-hidden', 'true');
  s.setAttribute('class', 'ico');
  for (const d of [].concat(paths)) {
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

const nf = new Map();
function numberFormat(digits) {
  if (!nf.has(digits)) nf.set(digits, new Intl.NumberFormat('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits }));
  return nf.get(digits);
}

/** Consistent formats: big blinds with 1 decimal, frequencies "X%", chips, money. */
export const fmt = {
  num: (x, d = 1) => (x == null || !Number.isFinite(Number(x)) ? '–' : numberFormat(d).format(Number(x))),
  /** An amount as typed: 0.125, 2,500; no zeros behind it. */
  amount: (x) => (x == null || !Number.isFinite(Number(x)) ? '–' : Number(x).toLocaleString('en-US', { maximumFractionDigits: 6 })),
  bb: (x, d = 1) => (x == null || !Number.isFinite(x) ? '–' : `${numberFormat(d).format(x)}`),
  /** A frequency 0..1 as "43%"; under 1% with a decimal. */
  pct: (x) => {
    if (x == null || !Number.isFinite(x)) return '–';
    const p = x * 100;
    if (p > 0 && p < 1) return `${p.toFixed(1)}%`;
    if (p > 99 && p < 100) return `${p.toFixed(1)}%`;
    return `${Math.round(p)}%`;
  },
  /** A frequency with one decimal, for tables. */
  pct1: (x) => (x == null || !Number.isFinite(x) ? '–' : `${(x * 100).toFixed(1)}%`),
  signed: (x, d = 2) => (x == null || !Number.isFinite(x) ? '–' : `${x > 0 ? '+' : x < 0 ? '−' : ''}${numberFormat(d).format(Math.abs(x))}`),
  combos: (x) => (x == null || !Number.isFinite(x) ? '–' : x >= 100 || Math.abs(x - Math.round(x)) < 0.05 ? numberFormat(0).format(x) : numberFormat(1).format(x)),
  money: (x) => (x == null || !Number.isFinite(x) ? '–' : `$${numberFormat(x >= 1000 ? 0 : 2).format(x)}`),
};

// ---------- small controls ----------

/** A segmented control: one tab stop, arrows move. options: [[value, label]] */
export function segmented(options, value, onChange, { label = '', small = false } = {}) {
  const el = h('div', { class: `seg${small ? ' seg-sm' : ''}`, role: 'radiogroup', 'aria-label': label });
  const buttons = options.map(([v, text, title]) => {
    const b = h('button', { type: 'button', role: 'radio', title: title || null, 'data-value': v }, text);
    b.addEventListener('click', () => set(v, true));
    return b;
  });
  el.append(...buttons);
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
  el.setValue = (v) => set(v, false);
  return el;
}

/** A labelled field: <label class="fld"><span>Label</span>control<small>hint</small></label> */
export function field(label, control, hint) {
  return h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, label), control, hint ? h('small', { class: 'fld-h' }, hint) : null);
}

export function num(value, { min, max, step = 'any', width, onInput, label, placeholder, title, disabled } = {}) {
  const el = h('input', { type: 'number', value: value ?? '', min, max, step, inputmode: 'decimal', 'aria-label': label || null, placeholder: placeholder ?? null, title: title || null, disabled: !!disabled, style: width ? { width } : null });
  if (onInput) el.addEventListener('input', () => onInput(el.value === '' ? null : Number(el.value)));
  return el;
}

export function text(value, { placeholder = '', onInput, label, mono = false } = {}) {
  const el = h('input', { type: 'text', value: value ?? '', placeholder, spellcheck: 'false', autocomplete: 'off', class: mono ? 'mono' : null, 'aria-label': label || null });
  if (onInput) el.addEventListener('input', () => onInput(el.value));
  return el;
}

export function select(options, value, onChange, { label } = {}) {
  const el = h('select', { 'aria-label': label || null }, options.map(([v, t]) => h('option', { value: v, selected: String(v) === String(value) }, t)));
  if (onChange) el.addEventListener('change', () => onChange(el.value));
  return el;
}

export function button(label, onClick, { kind = '', title, ico, keys, disabled } = {}) {
  const b = h('button', { type: 'button', class: `btn ${kind}`.trim(), title: title || null, disabled },
    ico ? icon(ICONS[ico] || ico) : null, label ? h('span', null, label) : null, keys ? h('kbd', null, keys) : null);
  if (onClick) b.addEventListener('click', onClick);
  return b;
}

// ---------- toasts ----------

let toastHost = null;
/** A short note at the bottom. An error (the Error itself, or its text) stays longer, can be closed and shows its details. */
export function toast(message, kind = 'info') {
  if (!toastHost) {
    toastHost = h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' });
    document.body.append(toastHost);
  }
  if (kind === 'error' && isStop(message)) { message = message.plain; kind = 'info'; }
  const error = kind === 'error';
  const p = error ? asProblem(message) : null;
  const t = h('div', { class: `toast toast-${kind}`, role: error ? 'alert' : null }, error ? problemBody(p) : message);
  let timers = [];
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

/** What is wrong, what to do, and the technical text behind "Details". */
function problemBody(p) {
  return [h('span', { class: 'pr-what' }, p.plain), p.fix ? [' ', h('span', { class: 'pr-fix' }, p.fix)] : null,
    p.details && p.details !== p.plain ? h('details', { class: 'pr-more' }, h('summary', null, 'Details'), h('code', null, p.details)) : null];
}

/** An error in the place of what could not be shown. */
export function problemEl(e, { small = false } = {}) {
  const p = asProblem(e);
  return h('div', { class: `err pr${small ? ' small' : ''}${isStop(p) ? ' pr-note' : ''}`, role: 'alert' }, problemBody(p));
}

/** Takes the marks of an earlier problem off a form. */
export function clearProblem(el, scope = null) {
  if (el) { clear(el); el.hidden = true; el.classList.remove('pr-note'); }
  for (const x of scope?.querySelectorAll('[data-problem]') || []) { delete x.dataset.problem; x.removeAttribute('aria-invalid'); }
}

/**
 * Shows an error in `el` (a form's own line) and marks its field: the element of `scope` whose data-arg has the
 * error's `field` (or the part of it the form has: "bets.river.bet", else "bets.river", else "bets"). A closed section it
 * is in opens, it scrolls into view and has the cursor. The mark goes at the next edit in it. A field that is not drawn is not marked.
 */
export function showProblem(el, e, scope = null) {
  const p = asProblem(e);
  clearProblem(el, scope);
  clear(el, problemBody(p));
  el.classList.toggle('pr-note', isStop(p));
  el.classList.add('pr');
  el.hidden = false;
  if (!scope) return;
  const hit = controlsOf(p.field, [...scope.querySelectorAll('[data-arg]')]);
  for (const x of hit) {
    // A setting of an Advanced section (advanced.js) that its search box filtered out comes back.
    if (x.classList.contains('adv-f')) for (const y of [x, x.closest('.adv-g')]) if (y) y.hidden = false;
    for (let d = x.closest('details'); d; d = d.parentElement?.closest('details')) d.open = true;
    x.dataset.problem = '1';
    x.setAttribute('aria-invalid', 'true');
    const off = () => { delete x.dataset.problem; x.removeAttribute('aria-invalid'); };
    x.addEventListener('input', off, { once: true });
  }
  hit[0]?.scrollIntoView?.({ block: 'center' }); // (nearest would leave it under the form's sticky Solve bar)
  const box = 'input:not(:disabled), select:not(:disabled), textarea:not(:disabled)';
  (hit[0]?.matches(box) ? hit[0] : hit[0]?.querySelector(box))?.focus({ preventScroll: true });
}

/** Names a control for showProblem: the API's name of the argument it fills (several with spaces between them). */
export function named(name, el) { el.dataset.arg = name; return el; }

// ---------- dialog ----------

/**
 * A modal dialog built on <dialog>. Resolves with the value of the button pressed (null on Escape or a click
 * outside it). tall: the body may use the window's height (the range editor: its grid fits the window).
 * dirty: a click outside asks "Discard changes?" first only where real work would be lost (the owner, 2026-12-17):
 * () => true while the dialog holds such changes (the range editor), or true for a form whose fields are the work
 * itself (Settings, Save, a structure or saved range being written): it asks once the user edited a field. Without
 * it (option-only dialogs: Quick analyze, exports, a run's options) a click outside closes at once.
 */
export function dialog({ title, body, buttons = [['Close', null, 'primary']], width = 520, tall = false, dirty = null }) {
  return new Promise((resolve) => {
    const d = h('dialog', { class: `dlg${tall ? ' dlg-tall' : ''}`, style: { width: `min(${width}px, calc(100vw - 32px))` } });
    if (dirty) d.dirty = dirty;
    const close = (v) => { d.close(); d.remove(); resolve(v); };
    d.append(
      h('header', null, h('h2', null, title), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: () => close(null) }, icon(ICONS.close))),
      h('div', { class: 'dlg-body' }, body),
      h('footer', null, buttons.map(([label, value, kind]) => h('button', { type: 'button', class: `btn ${kind || ''}`, onclick: () => close(value) }, label))),
    );
    d.addEventListener('cancel', (e) => { e.preventDefault(); close(null); });
    document.body.append(d);
    d.showModal();
    const first = d.querySelector('textarea, input, select') || d.querySelector('footer .primary');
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
const outsideBox = (d, e) => {
  const r = d.getBoundingClientRect();
  return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
};
const isDialog = (x) => x?.tagName === 'DIALOG' && x.open;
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
const edited = (e) => {
  const t = e.target;
  const d = t?.closest?.('dialog');
  if (d && t.type !== 'search' && !t.closest('[data-no-dirty]')) d.edited = true;
};
document.addEventListener('input', edited, true);
document.addEventListener('change', edited, true);

/** Closes a dialog as Escape would (its cancel event), asking first when it holds work that would be lost. */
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

export async function copyText(textValue, what = 'Copied') {
  try {
    await navigator.clipboard.writeText(textValue);
    toast(what);
  } catch {
    // Without clipboard permission: show it to copy by hand.
    const ta = h('textarea', { class: 'mono', rows: 8, readonly: true }, textValue);
    dialog({ title: 'Copy', body: [h('p', { class: 'muted' }, 'Select the text and copy it (⌘C / Ctrl+C).'), ta] });
    setTimeout(() => ta.select(), 50);
  }
}

// ---------- jobs ----------

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Runs an operation as a server job. onProgress(progress) while it runs. Returns
 * { promise, cancel() }; the promise resolves with the result (a cancelled job resolves with
 * what it had, result.cancelled may say so).
 */
export function runJob(op, args, onProgress) {
  let id = null;
  let cancelled = false;
  const promise = (async () => {
    id = await jobs.start(op, args);
    if (cancelled) await jobs.cancel(id).catch(() => {}); // cancelled before the job had its number
    let wait = 120;
    for (;;) {
      const s = await jobs.status(id);
      if (s.state === 'done') { jobs.forget(id); return s.result; }
      if (s.state === 'failed') { jobs.forget(id); throw problemOf(s); }
      if (s.progress) onProgress?.(s.progress);
      await sleep(wait);
      wait = Math.min(wait + 60, 400);
    }
  })();
  return {
    promise,
    cancel: async () => { cancelled = true; if (id != null) await jobs.cancel(id).catch(() => {}); },
    get cancelled() { return cancelled; },
  };
}

// ---------- storage ----------

export const store = {
  get(key, fallback) { try { const v = JSON.parse(localStorage.getItem(`theta.${key}`)); return v ?? fallback; } catch { return fallback; } },
  set(key, value) { try { localStorage.setItem(`theta.${key}`, JSON.stringify(value)); } catch { /* refused */ } },
};

/** A progress bar: { el, set(fraction, label), done() } */
export function progressBar() {
  const fill = h('div', { class: 'pb-fill' });
  const label = h('span', { class: 'pb-label' });
  const el = h('div', { class: 'pb', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100 }, h('div', { class: 'pb-track' }, fill), label);
  return {
    el,
    set(f, text) {
      const p = Math.max(0, Math.min(1, f ?? 0));
      fill.style.width = `${(p * 100).toFixed(1)}%`;
      el.setAttribute('aria-valuenow', Math.round(p * 100));
      label.textContent = text || '';
      el.classList.toggle('indeterminate', f == null);
    },
  };
}

// ---------- app-wide state shared by the pages ----------

const listeners = new Map();
/** A tiny event bus: bus.on(name, fn) -> off(); bus.emit(name, value). */
export const bus = {
  on(name, fn) { if (!listeners.has(name)) listeners.set(name, new Set()); listeners.get(name).add(fn); return () => listeners.get(name).delete(fn); },
  emit(name, value) { for (const fn of [...(listeners.get(name) || [])]) { try { fn(value); } catch (e) { console.error(e); } } },
};

/** Hand-offs between pages: a range sent to the editor, ranges sent to the postflop builder. */
export const handoff = { editor: null, postflop: null, multiway: null, ranges: [], review: null };

/**
 * kv(['Pot', '5.9bb'], ['Eff', '96.8bb'], 'Chip EV'): a row of label–value facts (.kv-row), spaced apart with no glyph between them.
 * A pair is [label, value]; a bare string or Node is a value without a label. Pairs with an empty value are skipped.
 * An array as the only argument is taken as the list of pairs.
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
