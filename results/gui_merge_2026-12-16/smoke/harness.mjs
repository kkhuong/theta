// theta app smoke harness: loads the app's modules in jsdom (no browser) against a running
// theta-website and gives a page script the tools to drive it and record checks.
//
//   SMOKE_SERVER  the server's address (default http://127.0.0.1:8799/)
//   SMOKE_REQUESTS  a file that gets every question with its body, one a line: two versions of the app are compared by it (requests.mjs)
//   SMOKE_WEB     the web folder whose modules are loaded (default: this checkout's
//                 crates/theta-server/web/); start the server with THETA_WEB_DIR set to the same
//                 folder so the files it serves are the ones loaded here.
//
// A page script (pages/<name>.mjs) exports `default async function (t)`; t has
//   $ $$ text            query helpers ($$ returns an array; text() squeezes white space)
//   go(hash)             route to a page and wait for it
//   until(fn, ms)        wait for fn() to be truthy (returns it, or null on time out)
//   sleep(ms)
//   button(textOrRe, root)  the first button whose text starts with / matches it
//   click(textOrRe|el, root) click it (a failed find is a failed check)
//   key(key, opts)       keydown on the document
//   input(el, value)     set a field's value and fire input + change
//   check(label, ok, detail)  record a check
//   dialog()             the open <dialog>; closeDialogs() closes every open one
//   toasts               every toast the app showed so far (text, in order; kept after it fades away)
//   toastAfter(mark, re, ms)  wait for a toast matching re shown after `toasts.length` was `mark`: the
//                        completion signal of a command (a button's work runs on after its click, and
//                        "not solving" is also true before it starts: wait for its toast, not for idle)
//   setPaused({ feature: bool })  in a page's before(): sets switches of paused.js, so that the page tests one state whatever the file says
//   untaken              the refusals that nobody took (refusals.js untaken), which are no faults: who pressed something is told
//   w                    the jsdom window; root the repository's theta/ folder
import { JSDOM } from 'jsdom';
import { appendFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
export const ROOT = path.resolve(here, '../../..');
export const WEB = (process.env.SMOKE_WEB || path.join(ROOT, 'crates/theta-server/web')).replace(/\/?$/, '/');
export const SERVER = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');

/** A refusal that nobody took is no fault: refusals.js ends it there, beside the marked field. */
const isRefusal = (e) => e?.constructor?.name === 'Refusal';

export async function setup() {
  const realFetch = globalThis.fetch;
  const dom = new JSDOM('<!doctype html><html><head></head><body></body></html>', { url: SERVER + 'app/', pretendToBeVisual: true });
  const w = dom.window;
  const errors = [];
  const untaken = [];
  w.addEventListener('error', (e) => { if (isRefusal(e.error)) untaken.push(e.error.message); else errors.push(e.message); });
  for (const k of ['window', 'document', 'navigator', 'location', 'Node', 'Element', 'HTMLElement', 'HTMLSelectElement', 'HTMLTextAreaElement', 'HTMLButtonElement', 'HTMLCanvasElement', 'HTMLDialogElement', 'SVGSVGElement', 'HTMLInputElement', 'Event', 'CustomEvent', 'KeyboardEvent', 'MouseEvent', 'getComputedStyle', 'localStorage', 'sessionStorage', 'requestAnimationFrame', 'cancelAnimationFrame', 'DOMParser', 'Blob', 'FileReader', 'File', 'FormData', 'DragEvent', 'ClipboardEvent', 'HashChangeEvent', 'DocumentFragment', 'SVGElement', 'Image', 'URLSearchParams', 'NodeFilter', 'XMLSerializer']) {
    if (!(k in w)) continue;
    try { globalThis[k] = w[k]; } catch { Object.defineProperty(globalThis, k, { value: w[k], configurable: true, writable: true }); }
  }
  // What a page script puts into the storage is what this tab sees (ui.js store keeps a copy for each tab).
  const setItem = w.Storage.prototype.setItem;
  w.Storage.prototype.setItem = function (k, v) { setItem.call(this, k, v); if (this === w.localStorage) setItem.call(w.sessionStorage, k, v); };
  globalThis.ResizeObserver = class { constructor(fn) { this.fn = fn; } observe() { setTimeout(() => this.fn([]), 0); } unobserve() {} disconnect() {} };
  w.ResizeObserver = globalThis.ResizeObserver;
  globalThis.IntersectionObserver = class { observe() {} unobserve() {} disconnect() {} };
  Object.defineProperty(w.HTMLElement.prototype, 'clientWidth', { get() { return 520; }, configurable: true });
  Object.defineProperty(w.HTMLElement.prototype, 'clientHeight', { get() { return 520; }, configurable: true });
  w.HTMLElement.prototype.setPointerCapture = () => {};
  w.HTMLElement.prototype.releasePointerCapture = () => {};
  w.HTMLElement.prototype.scrollIntoView = () => {};
  w.Element.prototype.scrollTo = () => {};
  w.Element.prototype.getBoundingClientRect = function () { return { left: 0, top: 0, x: 0, y: 0, width: 520, height: 520, right: 520, bottom: 520 }; };
  w.HTMLCanvasElement.prototype.getContext = () => new Proxy({}, {
    get: (t, p) => (p in t ? t[p] : typeof p === 'string' && /^(set|get|begin|move|line|fill|stroke|measure|rect|arc|clip|save|restore|translate|scale|rotate|close|clear|draw|create|put|quadratic|bezier|round|ellipse)/.test(p)
      ? () => ({ width: 10, data: new Uint8ClampedArray(4), addColorStop() {} }) : undefined),
    set: (t, p, v) => { t[p] = v; return true; },
  });
  w.HTMLCanvasElement.prototype.toBlob = function (cb) { cb(new w.Blob(['png'], { type: 'image/png' })); };
  w.HTMLCanvasElement.prototype.toDataURL = () => 'data:image/png;base64,';
  w.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  w.HTMLDialogElement.prototype.show = function () { this.open = true; };
  w.HTMLDialogElement.prototype.close = function (v) { if (v !== undefined) this.returnValue = v; this.open = false; this.dispatchEvent(new w.Event('close')); };
  w.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  globalThis.matchMedia = w.matchMedia;
  w.URL.createObjectURL = () => 'blob:smoke';
  w.URL.revokeObjectURL = () => {};
  globalThis.URL.createObjectURL = w.URL.createObjectURL;
  globalThis.URL.revokeObjectURL = w.URL.revokeObjectURL;
  const clipboard = { text: '' };
  Object.defineProperty(w.navigator, 'clipboard', { value: { writeText: async (s) => { clipboard.text = s; }, readText: async () => clipboard.text }, configurable: true });
  w.HTMLAnchorElement.prototype.click = function () { /* downloads: nothing to do in jsdom */ };
  w.alert = () => {}; w.confirm = () => true; w.prompt = () => null;
  w.open = () => null;
  const webUrl = pathToFileURL(WEB).href;
  const requests = [];
  globalThis.fetch = (url, init) => {
    let u = typeof url === 'string' ? url : url.href;
    if (u.startsWith(webUrl)) u = SERVER + u.slice(webUrl.length);
    else if (u.startsWith('/')) u = SERVER + u.slice(1);
    else if (!/^https?:/.test(u)) u = new URL(u, SERVER + 'app/').href;
    requests.push(`${init?.method || 'GET'} ${u.slice(SERVER.length - 1)}`);
    if (process.env.SMOKE_REQUESTS && init?.method === 'POST' && typeof init.body === 'string') appendFileSync(process.env.SMOKE_REQUESTS, `${JSON.stringify([u.slice(SERVER.length - 1), init.body])}\n`);
    return realFetch(u, init);
  };
  w.fetch = globalThis.fetch;
  process.on('unhandledRejection', (e) => {
    if (!isRefusal(e)) { errors.push('unhandled: ' + (e?.stack || e)); return; }
    untaken.push(e.message);
    w.dispatchEvent(Object.assign(new w.Event('unhandledrejection', { cancelable: true }), { reason: e })); // (jsdom does not say it.)
  });
  const origError = console.error;
  console.error = (...a) => { errors.push('console.error: ' + a.map((x) => (x?.stack || String(x))).join(' ').slice(0, 600)); origError(...a); };

  const toasts = [];
  new w.MutationObserver((list) => { for (const m of list) for (const n of m.addedNodes) if (n.classList?.contains('toast')) toasts.push(n.textContent); }).observe(w.document.body, { childList: true, subtree: true });
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const $ = (s, root = document) => root.querySelector(s);
  const $$ = (s, root = document) => [...root.querySelectorAll(s)];
  const text = (s, root = document) => ((typeof s === 'string' ? $(s, root) : s)?.textContent || '').replace(/\s+/g, ' ').trim();
  async function until(fn, ms = 20000) { const t0 = Date.now(); while (Date.now() - t0 < ms) { let v; try { v = fn(); } catch { v = null; } if (v) return v; await sleep(100); } return null; }
  const go = async (hash) => { location.hash = hash; await sleep(50); w.dispatchEvent(new w.HashChangeEvent('hashchange')); await sleep(500); };
  const matches = (el, q) => { const s = el.textContent.replace(/\s+/g, ' ').trim(); return q instanceof RegExp ? q.test(s) : s.startsWith(q); };
  const button = (q, root = document) => $$('button, a.btn, [role=button], [role=menuitem], [role=tab]', root).find((b) => matches(b, q));
  const checks = [];
  const check = (label, ok, detail = '') => { checks.push({ label, ok: !!ok, detail: String(detail ?? '').slice(0, 300) }); return !!ok; };
  const click = (q, root = document) => {
    const el = typeof q === 'string' || q instanceof RegExp ? button(q, root) : q;
    if (!el) { check(`click ${q}`, false, 'not found'); return null; }
    el.click();
    return el;
  };
  const key = (k, opts = {}, target = document.activeElement || document.body) => target.dispatchEvent(new w.KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...opts }));
  const input = (el, value) => { el.value = value; el.dispatchEvent(new w.Event('input', { bubbles: true })); el.dispatchEvent(new w.Event('change', { bubbles: true })); };
  const dialog = () => $$('dialog').filter((d) => d.open).pop() || null;
  const closeDialogs = () => { for (const d of $$('dialog').filter((x) => x.open)) d.close(); };
  const toastAfter = (mark, re, ms = 120000) => until(() => toasts.slice(mark).some((x) => re.test(x)), ms);
  const setPaused = async (features) => {
    const { PAUSED_FEATURES } = await import(pathToFileURL(WEB + 'app/js/paused.js').href);
    for (const [f, paused] of Object.entries(features)) { if (!(f in PAUSED_FEATURES)) throw new Error(`no switch ${f}`); PAUSED_FEATURES[f] = paused; }
  };
  return { toasts, toastAfter, setPaused, w, $, $$, text, go, until, sleep, button, click, key, input, check, checks, errors, untaken, dialog, closeDialogs, requests, clipboard, ROOT, WEB, SERVER };
}

export async function loadApp(t) {
  await import(pathToFileURL(WEB + 'app/js/main.js').href);
  await t.sleep(600);
}
