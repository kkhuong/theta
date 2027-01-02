// theta app: what is typed and cannot be read. One rule for every field, form and button of the app:
//   - a text that is not read stays in its field, marked with the reason, and changes nothing: no listener of a number field hears of it;
//   - it stays through every redraw (`clear`, `replace`), until it is mended or `startOver` says that the form begins anew;
//   - its `value` is not to be had: who reads it is given the refusal instead, so no dialog, preview or stored setting goes by a default in its place (`Number(x.value) || 50`);
//   - what starts work (a main button, ⌘↵) goes to the first such field of its form, or to an empty one that needs a number, and starts nothing (`guard`).
//   - what a form says goes to the server, and to another page, through `argumentsOf` alone: numbers, or the refusal. A form keeps the last good number of each
//     field, so who reads it any other way asks with numbers that are no longer on the screen.
// The fields themselves are ui.js's (`num`, `listField`) or any text field given to `checked`; smoke/refused.mjs finds them all in the app and tries them.

import { Problem } from './problem.js';

/** The elements of `scope` with data-`name`. @param {ParentNode} scope @param {string} name @returns {HTMLElement[]} */
export const marked = (scope, name) => [...scope.querySelectorAll(`[data-${name}]`)].filter((x) => x instanceof HTMLElement);

/** Numbers for the things fields are about (a player, a level), by themselves and not by their place, which changes: for a field's `key`. @type {WeakMap<object, number>} */
const numbers = new WeakMap();
let numbered = 0;
/** @param {object} thing */
export function numberOf(thing) {
  if (!numbers.has(thing)) numbers.set(thing, numbered++);
  return numbers.get(thing);
}

/** How a field is looked at again after a text was put into it. @type {WeakMap<Element, () => void>} */
const looks = new WeakMap();
/**
 * A field whose text is read by one of the readers of typed.js. What it cannot read is marked with the reason, and its form does not solve (`readable`).
 * @template {HTMLInputElement | HTMLTextAreaElement} El
 * @param {El} el @param {(text: string, byHand: boolean) => string | null | undefined} why the reason, nothing for a text that is read; byHand: false for the text the form came with
 */
export function checked(el, why) {
  const look = (byHand = true) => markUnread(el, why(typedIn(el), byHand) || null);
  looks.set(el, look);
  el.addEventListener('input', () => look());
  look(false);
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
export const refusedIn = (scope) => marked(scope, 'unread').map((el) => {
  const key = keyOf(el);
  return { text: typedIn(/** @type {HTMLInputElement} */ (el)), key, nth: alike(scope, key).indexOf(/** @type {HTMLInputElement} */ (el)), active: el === document.activeElement };
});
/** What was refused in a part of a page whose field is not drawn again yet (a section that asks the server first). @type {WeakMap<Element, Refused[]>} */
let waiting = new WeakMap();
/** What a part that is replaced leaves to the next one. @param {Element} scope */
export const leftBy = (scope) => [...(waiting.get(scope) ?? []), ...refusedIn(scope)];
/** The refused texts into the same fields of a form that was drawn again, and those that wait for the part `scope` belongs to. @param {Element} scope @param {Refused[]} refused */
export function putBack(scope, refused) {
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
/** The fields whose text the server has not read yet, each with what brings its answer. @type {Map<Element, () => Promise<unknown>>} */
const unanswered = new Map();
/**
 * A field whose text the server reads: `ask` asks it and marks the field, `pause_ms` after the last edit, or at once when somebody presses what starts work: that
 * waits for the answer (`guard`), or it would go by the text before. Returns what asks now, for a text that was put in.
 * @param {HTMLInputElement | HTMLTextAreaElement} el @param {number} pause_ms @param {() => unknown} ask @param {() => unknown} [then] once the text that is there is read
 */
export function checkedByServer(el, pause_ms, ask, then) {
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  let newest = 0;
  const askNow = () => {
    clearTimeout(timer);
    const mine = ++newest;
    const answer = (async () => { try { await ask(); } finally { if (mine === newest) { unanswered.delete(el); then?.(); } } })();
    unanswered.set(el, () => answer);
    return answer;
  };
  el.addEventListener('input', () => { clearTimeout(timer); newest++; unanswered.set(el, askNow); timer = setTimeout(askNow, pause_ms); });
  return askNow;
}
/** @param {ParentNode} scope */
const unansweredIn = (scope) => [...unanswered.keys()].filter((el) => scope.contains(el) && !el.closest('[hidden]'));
/** Whether the server still reads a field of `scope`: what starts by itself waits for it too. @param {ParentNode} scope */
export const isBeingRead = (scope) => unansweredIn(scope).length > 0;
/** What was pressed last in a form and waits for the answers of its fields. @type {WeakMap<Element, () => unknown>} */
const held = new WeakMap();
/** Presses again once the server has read the fields of `scope`; not where they are gone by then. `button`: shows meanwhile that it was pressed.
 *  @param {HTMLElement} scope @param {Element[]} fields @param {() => unknown} press @param {Element | null} button */
async function afterAnswers(scope, fields, press, button) {
  const isFirst = !held.has(scope);
  held.set(scope, press);
  button?.setAttribute('aria-busy', 'true');
  for (let open = fields; open.length; open = unansweredIn(scope)) await Promise.allSettled(open.map((el) => unanswered.get(el)?.()));
  button?.removeAttribute('aria-busy');
  if (!isFirst) return;
  const last = held.get(scope);
  held.delete(scope);
  if (fields.every((el) => scope.contains(el))) last?.();
}
/** Another page takes the place of the one in `main`. The old one keeps its marks: a question it still has on its way is refused as before. @param {Element} main */
export function leavePage(main) {
  main.replaceChildren();
  waiting = new WeakMap();
}
/** The form of `scope` begins anew (a preset, another spot): what was refused in it goes. @param {ParentNode} [scope] */
export const startOver = (scope = document) => { for (const el of marked(scope, 'unread')) markUnread(el, null); waiting = new WeakMap(); };
/** The tooltips of marked fields, to come back. @type {WeakMap<Element, string>} */
const titles = new WeakMap();
/** The reason as a line of its own under a field. @param {string} why */
function reasonUnder(why) {
  const line = document.createElement('small');
  line.className = 'unread';
  line.setAttribute('role', 'status');
  line.textContent = why;
  return line;
}
/** Marks a field as refused, or as read again. `checked` does it while somebody types; by itself it is for a reader that answers later (the server).
 *  @param {HTMLElement} el @param {string | null} why null: it is read */
export function markUnread(el, why) {
  if (!why && el.dataset.unread === undefined) return;
  const next = el.nextElementSibling;
  if (next?.classList.contains('unread')) next.remove();
  if (!why) clearRefusalToasts();
  if (!why) { delete el.dataset.unread; el.removeAttribute('aria-invalid'); el.title = titles.get(el) ?? ''; return; }
  if (el.dataset.unread === undefined) titles.set(el, el.title);
  el.title = el.dataset.unread = why;
  el.setAttribute('aria-invalid', 'true');
  if (el.parentElement?.classList.contains('fld')) el.after(reasonUnder(why));
}
/** The text in a field as it was typed (a number field's `value` is the number read from it). @type {WeakMap<Element, () => string>} */
const typedTexts = new WeakMap();
/** For a field whose `value` is not its text. @param {Element} el @param {() => string} typed */
export const readsTextBy = (el, typed) => { typedTexts.set(el, typed); };
/** @param {HTMLInputElement | HTMLTextAreaElement} el */
const typedIn = (el) => typedTexts.get(el)?.() ?? el.value;
/** Writes a text into a field as if typed: the `value` of a number field takes what is read as a number only. @param {HTMLInputElement | HTMLTextAreaElement} el @param {string} text */
const writeText = (el, text) => { const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value'); if (own?.set) own.set.call(el, text); else el.value = text; };

/** The event of a number field whose text is refused: its `input` and `change` are not heard, as they bring no number. */
export const REFUSED = 'refused';
/** Calls `look` at every edit of the fields, a refused one too: for what shows an answer to them (a preview, a command to copy), which must not stand beside another text.
 *  @param {Iterable<EventTarget>} fields @param {() => unknown} look it reads the fields, and shows the refusal it is given */
export function atEveryEdit(fields, look) { for (const field of fields) for (const kind of ['input', 'change', REFUSED]) field.addEventListener(kind, () => look()); }

/** A form that holds a text which is not read. */
export class Refusal extends Problem {}
/** What shows a refusal for a while (ui.js toast): gone as soon as a text is mended, as the next press says what is still wrong. */
export const REFUSAL_TOAST = 'toast-refusal';
export const clearRefusalToasts = () => { for (const shown of document.querySelectorAll(`.${REFUSAL_TOAST}`)) shown.remove(); };

/** Refuses a form with something in it that is not read: a Problem that says where and why. Every page asks before it solves, every dialog before it closes with its main button.
 *  @param {ParentNode} scope */
export function readable(scope) {
  const here = (/** @type {HTMLElement} */ x) => !x.matches(':disabled') && !x.closest('[hidden]');
  const el = marked(scope, 'unread').find(here) || marked(scope, 'needs').find((x) => here(x) && !typedIn(/** @type {HTMLInputElement} */ (x)).trim());
  if (el) throw refusalOf(el);
}
/** The refusal of one field, by its name and with the reason. @param {HTMLElement} el */
export function refusalOf(el) {
  const arg = el.closest('[data-arg]');
  const name = nameOf(el);
  // (A field without a name of the API's gets one for showProblem.)
  for (const x of marked(document, 'arg')) if (x.dataset.arg === UNREAD) delete x.dataset.arg;
  if (!(arg instanceof HTMLElement)) el.dataset.arg = UNREAD;
  return new Refusal(`${name ? `${name}: ` : ''}${el.dataset.unread ?? NEEDED}`, { field: arg instanceof HTMLElement ? arg.dataset.arg?.split(' ')[0] : UNREAD });
}
/** What holds a form: a dialog, the pane of a spot, the tournament set-up, Play, the tools and Auto sizes. */
const FORMS = 'dialog, .pane-body, .ts-page, .pl-form, .tl-cols, .tl-one, .as-page';
/** The one way from a form to what is asked with it. Throws the refusal while the form holds a text that is not read.
 *  @template T @param {Element | Element[]} at the form, or anything in it; all of them for a form that is drawn in one place or another (a hidden one does not count)
 *  @param {() => T} build makes the arguments from the form's numbers @returns {T} */
export function argumentsOf(at, build) {
  for (const part of [at].flat()) {
    const form = part.closest(FORMS);
    if (!form) throw new Error('argumentsOf: no form around this element'); // (Never silently: nothing would be refused.)
    readable(form);
  }
  return build();
}
const UNREAD = 'unread';
export const NEEDED = 'Enter a number.';

/** The buttons that start work; one of them that only goes somewhere says so (`button({ idle: true })`). */
const STARTERS = '.primary, .pl-primary, [data-starts]';
/** The form a button belongs to: its dialog, or the page. @param {Element | null} el */
const formOf = (el) => /** @type {HTMLElement | null} */ (el?.closest('dialog') ?? document.getElementById('main'));
/** How a refusal is shown: ui.js has the messages. @type {(why: unknown, line: HTMLElement | null, scope: HTMLElement) => void} `line`: the form's own, null: it has none */
let say = () => {};
/** @param {typeof say} show */
export const showRefusalsBy = (show) => { say = show; };
/** Stops what starts work while a field of its form is refused, and goes to that field; while the server still reads one, it waits. @param {Event} event @param {HTMLElement | null} from
 *  @param {() => unknown} press does it again */
function guard(event, from, press) {
  const scope = formOf(from);
  if (!scope) return;
  const fields = unansweredIn(scope);
  if (fields.length) {
    event.preventDefault();
    event.stopImmediatePropagation();
    afterAnswers(scope, fields, press, from?.closest('button') ?? [...scope.querySelectorAll('.primary')].find((shown) => !shown.closest('[hidden]')) ?? null);
    return;
  }
  try { readable(scope); } catch (why) {
    event.preventDefault();
    event.stopImmediatePropagation();
    /** The form's own line for what is wrong, the nearest to the button. @type {HTMLElement | null} */
    let line = null;
    for (let part = from?.parentElement; part && !line; part = part === scope ? null : part.parentElement) line = [...part.querySelectorAll(/** @type {'p'} */ ('.err[role="alert"], .pl-problem'))].find((shown) => !shown.closest('.fld')) ?? null;
    say(why, line, scope);
  }
}
/** Whether the last thing done was a press (a click, a pointer put down, Enter), not typing. */
let pressed = false;
for (const kind of ['click', 'pointerdown', 'input', 'change', 'keydown']) globalThis.document?.addEventListener?.(kind, (e) => { pressed = kind === 'click' || kind === 'pointerdown' || /** @type {KeyboardEvent} */ (e).key === 'Enter'; }, true);
/** A refusal that nobody took: the edit of one field looked at another that is refused. What was to follow does not, and the mark says why; who pressed something is told.
 *  @param {Event} e @param {unknown} why */
function untaken(e, why) {
  if (!(why instanceof Refusal)) return;
  e.preventDefault();
  const scope = formOf(document.activeElement);
  if (pressed && scope) say(why, null, scope);
}
globalThis.window?.addEventListener?.('error', (e) => untaken(e, e.error));
globalThis.window?.addEventListener?.('unhandledrejection', (e) => untaken(e, e.reason));
globalThis.document?.addEventListener?.('click', (e) => {
  const b = e.target instanceof Element ? e.target.closest('button') : null;
  if (b?.matches(STARTERS) && !b.matches('[data-idle], :disabled')) guard(e, b, () => b.click());
}, true);
globalThis.document?.addEventListener?.('keydown', (e) => {
  if (e.key !== 'Enter' || !(e.metaKey || e.ctrlKey)) return;
  const { key, code, metaKey, ctrlKey, shiftKey, target } = e;
  const again = () => target?.dispatchEvent(new KeyboardEvent('keydown', { key, code, metaKey, ctrlKey, shiftKey, bubbles: true, cancelable: true }));
  guard(e, target instanceof HTMLElement && target.closest('dialog') ? target : document.getElementById('main'), again);
}, true);
