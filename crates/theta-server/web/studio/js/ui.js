// Building blocks of the Studio pages: cards, fields, segmented controls, dialogs,
// toasts, the file dialog. Everything is made with h() of the shared dom.js.

import { fs, joinPath, splitPath } from '../../js/api.js';
import { clear, h, uid } from '../../js/dom.js';
import { explain } from './learn.js';

export { h, clear };

/** A card: card('Title', { sub, actions: [nodes], learn: 'topic' }, ...children). */
export function card(title, opts, ...children) {
  opts ||= {};
  // With tooltips the info mark sits next to the title, as on a study site.
  const tipInTitle = learnMode === 'hover' && opts.learn && title;
  const head = title || opts.actions ? h('div', { class: 'card-head' },
    h('div', null, title ? h('h2', null, title, tipInTitle ? learnButton(opts.learn, '') : null) : null, opts.sub ? h('p', { class: 'sub' }, opts.sub) : null),
    h('div', { class: 'row' }, opts.learn && !tipInTitle ? learnButton(opts.learn) : null, ...(opts.actions || []))) : null;
  return h('section', { class: `card ${opts.class || ''}`, 'aria-label': title || opts.label || null }, head, ...children);
}

/** A labelled control with an optional hint under it. */
export function field(label, control, hint, extra = '') {
  if (!control.id) control.id = uid('s');
  if (learnMode === 'hover' && typeof hint === 'string' && hint) {
    // Tooltips: the hint behind an info mark next to the label.
    return h('div', { class: `field ${extra}` }, h('div', { class: 'label-row' }, h('label', { for: control.id }, label), tipMark(h('div', { class: 'explain' }, h('p', null, hint)))), control);
  }
  const hintEl = hint ? h('p', { class: 'hint', id: control.id + '-h' }, hint) : null;
  if (hintEl) control.setAttribute('aria-describedby', hintEl.id);
  return h('div', { class: `field ${extra}` }, h('label', { for: control.id }, label), control, hintEl);
}

export function numberInput(value, { min, max, step = 'any', width } = {}) {
  const el = h('input', { type: 'number', value: value ?? '', min, max, step, inputMode: 'decimal' });
  if (width) el.style.width = width;
  return el;
}

export const textInput = (value = '', placeholder = '') => h('input', { type: 'text', value, placeholder, spellcheck: false });

export function select(options, value) {
  const el = h('select', null, options.map(([v, t]) => h('option', { value: v }, t)));
  if (value != null) el.value = value;
  return el;
}

/** Reads a number field; throws a readable error naming the field. */
export function readNumber(input, name, { min = -Infinity, max = Infinity, integer = false } = {}) {
  const raw = String(input.value).trim();
  const value = Number(raw);
  if (raw === '' || !Number.isFinite(value)) throw new Error(`${name}: enter a number.`);
  if (integer && !Number.isInteger(value)) throw new Error(`${name}: enter a whole number.`);
  if (value < min) throw new Error(`${name}: at least ${min}.`);
  if (value > max) throw new Error(`${name}: at most ${max}.`);
  return value;
}

/** "50, 30, 20" or one per line -> [50, 30, 20]. */
export function parseList(text, name) {
  const parts = String(text).split(/[\s,;]+/).map((s) => s.replace(/[$%]/g, '')).filter(Boolean);
  const values = parts.map(Number);
  if (values.some((v) => !Number.isFinite(v) || v < 0)) throw new Error(`${name}: numbers separated by commas.`);
  return values;
}

/**
 * A segmented control (ARIA radio group, one tab stop, arrow keys move).
 * Returns { el, value, set(value), onChange }.
 */
export function segmented(label, options, value, onChange) {
  const el = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': label });
  const buttons = options.map(([v, text, title]) => h('button', { type: 'button', role: 'radio', 'data-value': v, title: title || null }, text));
  const control = {
    el, value,
    set(v, fire = true) {
      control.value = v;
      for (const b of buttons) {
        const on = b.dataset.value === String(v);
        b.setAttribute('aria-checked', String(on));
        b.tabIndex = on ? 0 : -1;
      }
      if (fire) onChange?.(v);
    },
  };
  buttons.forEach((b, i) => {
    b.addEventListener('click', () => control.set(b.dataset.value));
    b.addEventListener('keydown', (e) => {
      const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!d) return;
      e.preventDefault();
      const next = buttons[(i + d + buttons.length) % buttons.length];
      next.focus();
      control.set(next.dataset.value);
    });
  });
  el.append(...buttons);
  control.set(value, false);
  return control;
}

// How explanations open: 'click' (Studio: a button that shows the text under it) or 'hover'
// (Lab: an info mark whose text shows while the pointer or the focus is on it).
let learnMode = 'click';
export function setLearnMode(mode) { learnMode = mode; }
// A page change takes its tooltips with it.
window.addEventListener('hashchange', () => { for (const tip of document.querySelectorAll('.tip-pop')) tip.remove(); });

/** An info mark with the explanation of a topic as a tooltip, shown on hover or focus. */
function learnTip(topic, label) {
  return tipMark(explain(topic), label);
}

/** An info mark showing `tip` (an element) while the pointer or the focus is on it. */
function tipMark(tip, label = '') {
  tip.classList.add('tip-pop');
  tip.id = uid('tip');
  tip.setAttribute('role', 'tooltip');
  const mark = h('span', { class: 'tip', tabIndex: 0, 'aria-describedby': tip.id },
    label ? h('span', { class: 'tip-label' }, label) : null, h('span', { class: 'tip-i', 'aria-hidden': 'true' }, 'i'));
  const show = () => {
    for (const other of document.querySelectorAll('.tip-pop')) other.remove();
    document.body.append(tip);
    const r = mark.getBoundingClientRect();
    tip.style.maxWidth = `${Math.min(340, window.innerWidth - 24)}px`;
    const w = tip.offsetWidth;
    const left = Math.max(12, Math.min(r.left + r.width / 2 - w / 2, window.innerWidth - w - 12));
    tip.style.left = `${left}px`;
    const below = r.bottom + 8;
    tip.style.top = `${below}px`;
    const height = tip.offsetHeight;
    if (below + height > window.innerHeight - 8 && r.top - height - 8 > 8) tip.style.top = `${r.top - height - 8}px`;
  };
  const hide = () => tip.remove();
  mark.addEventListener('mouseenter', show);
  mark.addEventListener('mouseleave', hide);
  mark.addEventListener('focus', show);
  mark.addEventListener('blur', hide);
  mark.addEventListener('keydown', (e) => { if (e.key === 'Escape') hide(); });
  return mark;
}

/** A "?" button that shows the explanation of a topic under it (or inside `into`). */
export function learnButton(topic, label = 'Explain', into = null) {
  if (learnMode === 'hover') return learnTip(topic, label === 'Explain' ? '' : label);
  const button = h('button', { type: 'button', class: 'learn', 'aria-expanded': 'false' }, label);
  let panel = null;
  button.addEventListener('click', () => {
    if (panel) {
      panel.remove();
      panel = null;
      button.setAttribute('aria-expanded', 'false');
      return;
    }
    panel = explain(topic);
    panel.id = uid('ex');
    button.setAttribute('aria-controls', panel.id);
    button.setAttribute('aria-expanded', 'true');
    const host = into || button.closest('.card-head')?.parentElement || button.parentElement;
    const anchor = into ? null : button.closest('.card-head');
    if (anchor) anchor.after(panel);
    else host.append(panel);
  });
  return button;
}

/** A labelled inline explanation link next to a field. */
export function withLearn(node, topic) {
  return h('div', { class: 'stack tight' }, node, h('div', null, learnButton(topic, 'What is this?')));
}

// ---------- toasts ----------

let toastBox;
export function toast(message, kind = 'info') {
  toastBox ||= document.body.appendChild(h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' }));
  const el = h('div', { class: `toast ${kind}` }, message);
  toastBox.append(el);
  setTimeout(() => el.remove(), kind === 'error' ? 9000 : 3500);
}

// ---------- dialogs ----------

/**
 * openDialog({ title, body, buttons: [{ label, value, primary, onClick(dlg) }] }) -> Promise of the
 * value of the button pressed (undefined after Escape). onClick may return false to stay open.
 */
export function openDialog({ title, body, buttons = [{ label: 'Close', value: null, primary: true }], width }) {
  const before = document.activeElement;
  const titleId = uid('dt');
  const error = h('div', { class: 'error-box', role: 'alert', hidden: true });
  const footer = h('footer');
  const dlg = h('div', { class: 'dlg', role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': titleId },
    h('header', null, h('h2', { id: titleId }, title)),
    h('div', { class: 'body' }, body, error),
    footer);
  if (width) dlg.style.width = `min(${width}px, 100%)`;
  const backdrop = h('div', { class: 'dlg-backdrop' }, dlg);
  let done;
  const result = new Promise((resolve) => { done = resolve; });
  const api = {
    showError(message) { error.hidden = !message; error.textContent = message || ''; },
    close(value) {
      backdrop.remove();
      document.removeEventListener('keydown', onKey, true);
      before?.focus?.();
      done(value);
    },
  };
  for (const b of buttons) {
    const el = h('button', { type: 'button', class: `btn ${b.primary ? '' : 'secondary'}` }, b.label);
    el.addEventListener('click', async () => {
      if (!b.onClick) return api.close(b.value);
      try {
        el.disabled = true;
        const value = await b.onClick(api);
        if (value !== false) api.close(value === undefined ? b.value : value);
      } catch (e) {
        api.showError(e.message);
      } finally {
        el.disabled = false;
      }
    });
    if (b.primary) api.primary = el;
    footer.append(el);
  }
  function onKey(e) {
    if (e.key === 'Escape') { e.preventDefault(); api.close(undefined); }
    if (e.key === 'Enter' && e.target.tagName === 'INPUT' && api.primary && !e.target.dataset.ownEnter) { e.preventDefault(); api.primary.click(); }
    if (e.key === 'Tab') {
      const focusable = [...dlg.querySelectorAll('button, input, select, textarea, [tabindex="0"]')].filter((x) => !x.disabled && x.offsetParent);
      if (!focusable.length) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    }
  }
  document.addEventListener('keydown', onKey, true);
  document.body.append(backdrop);
  (dlg.querySelector('input, select, textarea') || api.primary || dlg.querySelector('button'))?.focus();
  api.result = result;
  return api;
}

export function message(title, text) {
  return openDialog({ title, body: typeof text === 'string' ? h('p', null, text) : text }).result;
}

export async function confirm(title, text, okLabel = 'OK') {
  return (await openDialog({ title, body: h('p', null, text), buttons: [{ label: 'Cancel', value: false }, { label: okLabel, value: true, primary: true }] }).result) === true;
}

// ---------- files ----------

const store = {
  get(key) { try { return JSON.parse(localStorage.getItem(key)); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* refused */ } },
};
export { store };

/**
 * A file dialog over the server's disk. mode 'open' | 'save'; exts: ['hrcz', 'json'] filters;
 * for 'save' a file name. Resolves to the path or null.
 */
// Another interface's own file dialog (Lab's), used instead of this one when set.
let filePicker = null;
export function setFilePicker(fn) { filePicker = fn; }

export async function pickFile({ mode = 'open', title, exts = [], name = '' } = {}) {
  if (filePicker) return filePicker({ mode, title, exts, name });
  const info = await fs.info();
  let dir = store.get('studio.lastDir') || info.workspace;
  const pathLabel = h('p', { class: 'small muted mono' });
  const list = h('div', { class: 'fs-list', role: 'listbox', 'aria-label': 'Files' });
  const nameInput = textInput(name);
  let chosen = null;
  const up = h('button', { type: 'button', class: 'btn secondary small' }, 'Up one folder');
  const home = h('button', { type: 'button', class: 'btn secondary small' }, 'Workspace');
  async function show(path) {
    let listing;
    try {
      listing = await fs.list(path);
    } catch (e) {
      // A folder remembered from before the server was confined to its directory: start over there.
      if (path !== info.workspace) return show(info.workspace);
      clear(list).append(h('p', { class: 'small muted', style: 'padding: 10px' }, e.message));
      return;
    }
    dir = listing.path;
    pathLabel.textContent = dir;
    up.disabled = !listing.parent;
    up.onclick = () => show(listing.parent);
    const entries = listing.entries.filter((e) => e.dir || !exts.length || exts.includes(splitPath(e.name).ext));
    clear(list);
    if (!entries.length) list.append(h('p', { class: 'small muted', style: 'padding: 10px 12px' }, exts.length ? `No ${exts.map((e) => '.' + e).join(' or ')} files here.` : 'Empty folder.'));
    for (const entry of entries) {
      const b = h('button', { type: 'button', role: 'option', class: entry.dir ? 'dir' : '' },
        h('span', null, entry.dir ? `${entry.name}/` : entry.name),
        h('span', { class: 'muted small tnum' }, entry.dir ? 'Folder' : `${Math.max(1, Math.round(entry.size / 1024))} KB`));
      b.addEventListener('click', () => {
        if (entry.dir) return void show(entry.path);
        chosen = entry.path;
        nameInput.value = entry.name;
        for (const other of list.children) other.setAttribute('aria-selected', String(other === b));
      });
      b.addEventListener('dblclick', () => { if (!entry.dir) { chosen = entry.path; dialog.primary.click(); } });
      list.append(b);
    }
  }
  home.onclick = () => show(info.workspace);
  const upload = h('input', { type: 'file', class: 'sr-only', accept: exts.map((e) => '.' + e).join(',') });
  const uploadButton = h('button', { type: 'button', class: 'btn secondary small' }, 'Upload from this computer');
  uploadButton.onclick = () => upload.click();
  upload.onchange = async () => {
    const file = upload.files[0];
    if (!file) return;
    try {
      const put = await fs.upload(file.name, file);
      chosen = put.path;
      dialog.close(put.path);
    } catch (e) {
      dialog.showError(e.message);
    }
  };
  const body = h('div', { class: 'stack' },
    h('div', { class: 'row' }, up, home, mode === 'open' ? uploadButton : null, upload),
    pathLabel, list,
    mode === 'save' ? field('File name', nameInput) : null);
  const dialog = openDialog({
    title: title || (mode === 'save' ? 'Save' : 'Open'), width: 620, body,
    buttons: [{ label: 'Cancel', value: null }, {
      label: mode === 'save' ? 'Save' : 'Open', primary: true,
      onClick: () => {
        if (mode === 'save') {
          let file = nameInput.value.trim();
          if (!file) throw new Error('Enter a file name.');
          if (exts.length && !exts.includes(splitPath(file).ext)) file += '.' + exts[0];
          store.set('studio.lastDir', dir);
          return joinPath(dir, file, info.separator);
        }
        if (!chosen) throw new Error('Choose a file.');
        store.set('studio.lastDir', dir);
        return chosen;
      },
    }],
  });
  await show(dir);
  return (await dialog.result) || null;
}

/** Offers a file of the server for download. */
export function download(path) {
  const a = h('a', { href: fs.downloadUrl(path), download: splitPath(path).name });
  document.body.append(a);
  a.click();
  a.remove();
}

/** Offers text made in the page for download. */
export function downloadText(text, name, type = 'text/plain') {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = h('a', { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 2000);
}

/** Cards like "Ah Kd" drawn as small playing cards. */
export function cardsEl(text) {
  const cards = String(text || '').replace(/\s+/g, '').match(/.{2}/g) || [];
  return h('span', { class: 'cards-row', 'aria-label': text }, cards.map((c) => h('span', { class: `pcard ${c[1].toLowerCase()}` }, c[0].toUpperCase(), { s: '♠', h: '♥', d: '♦', c: '♣' }[c[1].toLowerCase()] || c[1])));
}

/** Formats: money and percents with tabular figures. */
export const fmt = {
  num: (x, d = 2) => (x == null || !Number.isFinite(x) ? 'n/a' : Number(x).toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d })),
  signed: (x, d = 2) => (x == null || !Number.isFinite(x) ? 'n/a' : (x < 0 ? '−' : '+') + Math.abs(x).toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d })),
  pct: (x, d = 1) => (x == null || !Number.isFinite(x) ? 'n/a' : `${(x * 100).toFixed(d)}%`),
  money: (x, d = 2) => (x == null || !Number.isFinite(x) ? 'n/a' : `${x < 0 ? '−' : ''}$${Math.abs(x).toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d })}`),
  bb: (x, d = 1) => (x == null || !Number.isFinite(x) ? 'n/a' : `${Number(x).toLocaleString('en-US', { maximumFractionDigits: d })} BB`),
};

/** el.append() without the null and false children (which append() would print). */
export function put(el, ...children) {
  el.append(...children.flat().filter((c) => c != null && c !== false));
  return el;
}
