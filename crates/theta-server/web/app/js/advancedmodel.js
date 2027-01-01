// theta app: settings described as data, without the page: what is changed, what is wrong, what is sent. A form's
// "Advanced" section (advanced.js) draws them; postflopsettings.js and preflopsettings.js list them. No DOM; tested in node.
//
// A setting: { key, arg, group, label, kind, def, help, ... }
//   key      the form's field; arg: the API's name ("table.ante"), also the field's data-arg
//   kind     'text', 'num' (unit, min, max, int, scale: sent as value x scale), 'select' (options [[value, label, tooltip, off?, hidden?]],
//            off(f): why this choice cannot be taken; hidden: a fifth, true: not in the menu unless it is the value), 'grid' (rows, cols: an object row -> col -> text; colOff: why a column does not count), 'json' (text)
//   def      the value that sends nothing: the server's own default; `defText(f)` names it where it is blank
//   help     one line: what it does and what it costs
//   off(f)   why the setting has no effect or is refused with another one here ('' when it works); it is not sent then
//   under    the key of the setting it details: out of sight while it has no effect and is not changed
//   how      it says how to solve, not what: it stays when another spot comes in
//   always   it is sent also when it is the default, because the server's own is another one
//   blank    what a blank field means where the default is not blank (it is then not sent); shown as the placeholder
//   send(value, args, f)  how it is sent when that is not args[arg] = value

import { blindOf, stepOf } from './amounts.js';
import { Problem } from './problem.js';

/** @import { GridValue, Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */
/** @typedef {Extract<Setting, { kind: 'grid' }>} Grid */

/** @param {unknown} x */
const blank = (x) => x == null || (typeof x === 'string' && x.trim() === '');

/** The settings' defaults, as form fields. @param {readonly Setting[]} settings @returns {Form} */
export const defaultsOf = (settings) => Object.fromEntries(settings.map((s) => [s.key, s.kind === 'grid' ? {} : s.def]));

/** A grid's cells that hold something: [[row, col, text]]. @param {Grid} s @param {GridValue | null | undefined} v */
export const cellsOf = (s, v) => s.rows.flatMap(([r]) => s.cols.map(([c]) => [r, c, String(v?.[r]?.[c] ?? '').trim()])).filter((x) => x[2] !== '');

/** @param {Setting} s @param {Form} f */
const valueOf = (s, f) => (f[s.key] === undefined ? (s.kind === 'grid' ? {} : s.def) : f[s.key]);

/** Whether a setting is offered at all (`only`: where the form has a use for it). @param {Setting} s @param {Form} f */
export const isThere = (s, f) => !s.only || s.only(f);

/** Whether a setting differs from its default. @param {Setting} s @param {Form} f */
export function isChanged(s, f) {
  if (!isThere(s, f)) return false;
  const v = valueOf(s, f);
  if (s.kind === 'grid') return cellsOf(s, v).length > 0;
  // The step of the bets goes with the big blind: its default is no change (amounts.js).
  if (s.kind === 'num' && s.step && Number(v) === stepOf(blindOf(f))) return false;
  return blank(v) ? !blank(s.def) : String(v) !== String(s.def);
}

/** The choices of a menu that holds `v`: a hidden one (it still works, nobody is offered it) only where it is the one chosen.
 *  @param {Extract<Setting, { kind: 'select' }>} s @param {unknown} v */
export const menuOf = (s, v) => s.options.filter((o) => !o[4] || String(o[0]) === String(v));

/** Why a setting does not count here: its own reason, or its choice's; '' when it works. @param {Setting} s @param {Form} f */
export const reasonOff = (s, f) => (s.off && s.off(f)) || '';

/** The changed settings that count here. @param {readonly Setting[]} settings @param {Form} f */
export const changedOf = (settings, f) => settings.filter((s) => isChanged(s, f) && !reasonOff(s, f));

/** The settings changed but without effect here, with the reason.
 *  @param {readonly Setting[]} settings @param {Form} f @returns {Array<[Setting, string]>} */
export const idleOf = (settings, f) => settings.filter((s) => isChanged(s, f)).map((s) => /** @type {[Setting, string]} */ ([s, reasonOff(s, f)])).filter((x) => x[1]);

/** What is wrong with a setting's value, or ''. @param {Setting} s @param {Form} f */
export function problemOf(s, f) {
  if (!isChanged(s, f) || reasonOff(s, f)) return '';
  const v = valueOf(s, f);
  if (blank(v) && s.blank) return '';
  if (s.kind === 'num') {
    const x = Number(v);
    const range = [s.min != null ? `at least ${s.min}` : '', s.max != null ? `at most ${s.max}` : ''].filter(Boolean).join(' and ');
    if (blank(v) || !Number.isFinite(x) || (s.min != null && x < s.min) || (s.max != null && x > s.max) || (s.int && !Number.isInteger(x))) return `${s.label}: a ${s.int ? 'whole ' : ''}number${range ? ` ${range}` : ''}${s.unit ? ` (${s.unit})` : ''}, or blank.`;
  }
  if (s.kind === 'select') {
    const o = s.options.find((x) => String(x[0]) === String(v));
    if (!o) return `${s.label}: choose one of the list.`;
    const why = o[3]?.(f);
    if (why) return `${s.label}, ${o[1]}: ${why}.`;
  }
  if (s.kind === 'json') {
    let j;
    try { j = JSON.parse(v); } catch (e) { return `${s.label}: not JSON (${e instanceof Error ? e.message : e}).`; }
    if (j === null || typeof j !== 'object') return `${s.label}: a list of rules.`;
  }
  return s.check?.(v, f) || '';
}

/** The first mistake as a Problem on its field, or null. @param {readonly Setting[]} settings @param {Form} f */
export function firstProblem(settings, f) {
  for (const s of settings) {
    const text = problemOf(s, f);
    if (text) return new Problem(text, { field: s.arg });
  }
  return null;
}

/** Puts the changed settings into a request; throws the first mistake.
 *  @template {object} A @param {readonly Setting[]} settings @param {Form} f @param {A} args */
export function sendSettings(settings, f, args) {
  const wrong = firstProblem(settings, f);
  if (wrong) throw wrong;
  for (const s of settings.filter((x) => (isChanged(x, f) || x.always || (x.kind === 'num' && x.step && blindOf(f) !== 1)) && !reasonOff(x, f))) {
    const v = valueOf(s, f);
    if (blank(v) && s.blank) continue;
    if (s.send) { s.send(v, args, f); continue; }
    const value = s.kind === 'num' ? Number((Number(v) * (s.scale || 1)).toPrecision(12)) : s.kind === 'json' ? JSON.parse(v) : v;
    const path = s.arg.split('.');
    /** @type {Record<string, any>} (any: a step into the request) */
    let at = args;
    for (const k of path.slice(0, -1)) at = at[k] ??= {};
    at[path[path.length - 1]] = value;
  }
  return args;
}

/** The settings of a request as form fields, defaults where it says nothing (the reverse of sendSettings). `scale` turns
 *  a request's chips into the form's unit for the settings in chips.
 *  @param {readonly Setting[]} settings @param {any} args @param {number} [chips] @returns {Form} (any: a request of any operation) */
export function readSettings(settings, args, chips = 1) {
  const out = defaultsOf(settings);
  for (const s of settings) {
    if (s.read) { const v = s.read(args, chips); if (v != null) out[s.key] = v; continue; }
    let v = args;
    for (const k of s.arg.split('.')) v = v?.[k];
    if (v == null) continue;
    out[s.key] = s.kind === 'json' ? JSON.stringify(v) : s.kind === 'num' ? Number((Number(v) / (s.scale || 1) / (s.chips ? chips : 1)).toPrecision(10)) : typeof v === 'boolean' ? (v ? 'on' : 'off') : v;
  }
  return out;
}
