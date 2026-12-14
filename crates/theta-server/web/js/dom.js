// Small DOM helpers. Everything is built with createElement and textContent,
// never innerHTML, so text from the API cannot become markup.

/** h('div', {class: 'x', onclick: fn}, child, 'text', ...) */
export function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null) continue;
    if (key === 'class') el.className = value || '';
    else if (key.startsWith('on') && typeof value === 'function') el.addEventListener(key.slice(2), value);
    else if (key in el) el[key] = value;
    else if (value !== false) el.setAttribute(key, value === true ? '' : value);
  }
  el.append(...children.flat().filter((c) => c != null && c !== false));
  return el;
}

export function clear(el) {
  el.replaceChildren();
  return el;
}

/** A number with a fixed count of decimals and thousands separators. */
export function num(x, decimals = 2) {
  return Number(x).toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
}

/** A number as entered: no padding, at most `decimals` decimals. */
export function plain(x, decimals = 2) {
  return Number(x).toLocaleString('en-US', { maximumFractionDigits: decimals });
}

export function signed(x, decimals = 2) {
  const s = num(Math.abs(x), decimals);
  return (x < 0 ? '−' : '+') + s;
}

/** A fraction as a percentage. */
export function pct(x, decimals = 1) {
  return (x * 100).toFixed(decimals) + '%';
}

export function debounce(fn, ms) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
}

/** Shows `message` in an alert box, or hides the box when there is none. */
export function showError(box, message) {
  box.hidden = !message;
  clear(box);
  if (message) box.append(h('strong', null, 'Error'), ' ', message);
}

/** Reads and writes JSON in localStorage, ignoring a browser that refuses. */
export const store = {
  get(key) {
    try {
      const raw = localStorage.getItem(key);
      return raw == null ? undefined : JSON.parse(raw);
    } catch {
      return undefined;
    }
  },
  set(key, value) {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch {
      /* private mode or full storage: the page works without it */
    }
  },
};

const SVG_NS = 'http://www.w3.org/2000/svg';

/** Like h(), for SVG elements: svg('circle', {cx: 1, cy: 2, r: 3}). */
export function svg(tag, attrs, ...children) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value == null || value === false) continue;
    if (key.startsWith('on') && typeof value === 'function') el.addEventListener(key.slice(2), value);
    else el.setAttribute(key, value);
  }
  el.append(...children.flat().filter((c) => c != null && c !== false));
  return el;
}

/** 1536 -> "1.5 KB". */
export function bytes(n) {
  if (n == null) return '';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  let x = Number(n);
  while (x >= 1024 && i < units.length - 1) { x /= 1024; i++; }
  return `${i === 0 ? x : x.toFixed(x < 10 ? 2 : 1)} ${units[i]}`;
}

/** Milliseconds as "1:02:03" or "2:03". */
export function duration(ms) {
  const s = Math.max(0, Math.round(ms / 1000));
  const [hh, mm, ss] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), s % 60];
  return (hh ? `${hh}:${String(mm).padStart(2, '0')}` : String(mm)) + ':' + String(ss).padStart(2, '0');
}

let uidCounter = 0;
/** A document-unique id for label/for and aria references. */
export const uid = (prefix = 'id') => `${prefix}-${++uidCounter}`;

/** A labelled control: field('Name', input, 'hint text'). The label is tied to the control. */
export function field(label, control, hint, extraClass = '') {
  if (!control.id) control.id = uid('f');
  const hintEl = hint ? h('p', { class: 'hint', id: control.id + '-hint' }, hint) : null;
  if (hintEl) control.setAttribute('aria-describedby', hintEl.id);
  if (control.type === 'checkbox') {
    return h('div', { class: `field check ${extraClass}` }, control, h('label', { for: control.id }, label), hintEl);
  }
  return h('div', { class: `field ${extraClass}` }, h('label', { for: control.id }, label), control, hintEl);
}

/** Copies text; resolves to whether it worked (the clipboard needs a secure context or localhost). */
export async function copyText(text) {
  try {
    // A browser that asks the user first leaves the request pending for as long as the question
    // is open (or for good, if nobody sees it): after a moment the older way is tried.
    await Promise.race([navigator.clipboard.writeText(text), new Promise((_, reject) => setTimeout(() => reject(new Error('no answer')), 1500))]);
    return true;
  } catch {
    const area = h('textarea', { value: text, class: 'offscreen' });
    document.body.append(area);
    area.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch { /* not available */ }
    area.remove();
    return ok;
  }
}
