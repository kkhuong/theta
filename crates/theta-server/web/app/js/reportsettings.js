// theta app: the flop report's Advanced settings, as data (advancedmodel.js says how one is described): a player model, where
// it runs, the raise against a lead, saved answers, and what Best size asks. No DOM; held to the server by
// tests/report_settings.rs.
import { isPaused } from './paused.js';
import { sendSettings } from './advancedmodel.js';

/** @import { Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */
/** @typedef {Partial<import('./simsmodel.js').Pos>} Pos */

export const REPORT_GROUPS = [['model', 'Against a player model'], ['how', 'How it is solved'], ['size', 'Best size']];

/** The player model a report is against, '' for none. One chosen before player models were paused stays in the saved settings, without effect. @param {Form} f */
const modelOf = (f) => (isPaused('playerModels') ? '' : f.villain || '');
/** @param {Form} f */
const noModel = (f) => (f.villain ? '' : 'no player model is chosen');
/** @param {unknown} text */
const sizesIn = (text) => String(text).split(/[,;\s]+/).filter(Boolean).map((x) => Number(x.replace(/%$/, '')));

/** The settings; `models` the player models there are ([{ name, kind }] of model_list), `pos` the two players' positions.
 *  @param {{ models?: Array<{ name: string, kind?: string }>, pos?: Pos }} [options] @returns {Setting[]} */
export function reportSettings({ models = [], pos = {} } = {}) {
  /** @param {'oop' | 'ip'} k */
  const who = (k) => (pos[k] ? `${k.toUpperCase()} (${pos[k]})` : k.toUpperCase());
  /** @type {Array<[string, string]>} */
  const players = [['ip', who('ip')], ['oop', who('oop')]];
  /** @type {Setting[]} */
  const all = [
    { key: 'villain', arg: 'villain_model.model', group: 'model', label: 'Player model', kind: 'select', def: '',
      options: [['', 'None'], ...models.map((m) => /** @type {[string, string]} */ ([m.name, `${m.name}${m.kind === 'vault' ? ' (VAULT)' : m.kind === 'preset' ? ' (preset)' : ''}`]))],
      help: 'One player plays the model on every flop and the other adapts. Every flop is solved twice' },
    { key: 'villainPlayer', arg: 'villain_model.player', group: 'model', label: 'Who plays it', kind: 'select', def: 'ip', options: players, off: noModel, help: 'The other player is you' },
    { key: 'villainAggressor', arg: 'villain_model.aggressor', group: 'model', label: 'Last raiser before the flop', kind: 'select', def: 'none', options: [['none', 'Not said'], ...players], off: noModel,
      help: 'Tells the model\'s c-bets from its stabs' },
    { key: 'villainTrust', arg: 'villain_model.trust', group: 'model', label: 'Trust the read', kind: 'num', def: '', unit: '%', min: 0, max: 100, scale: 0.01, off: noModel, defText: () => 'all',
      help: 'Below 100 the answer also holds up when the read is wrong' },
    { key: 'leadRaise', sweeps: true, arg: 'lead_raise', group: 'how', label: 'Raise against a lead', kind: 'select', def: '55', off: (f) => (f.sizes === 'gtow' ? 'GTO Wizard\'s sizes have their own raises' : ''),
      options: [['55', '55% of the pot'], ['33', '33% of the pot'], ['33,55', '33% and 55%'], ['none', 'Only what the tree has']],
      help: 'IP\'s raise when OOP leads, where the tree has all-in only',
      send: (v, a) => { a.lead_raise = v === 'none' ? '' : v; }, read: (a) => (a.lead_raise == null ? null : a.lead_raise === '' ? 'none' : a.lead_raise) },
    { key: 'device', sweeps: true, arg: 'device', group: 'how', label: 'Device', kind: 'select', def: 'auto',
      options: [['auto', 'Automatic', 'What was measured fastest here'], ['cpu', 'CPU'], ['gpu', 'GPU'], ['both', 'CPU and GPU', 'The GPU takes whole flops beside the CPU', (f) => (modelOf(f) && f.villainTrust !== '' && f.villainTrust != null && Number(f.villainTrust) < 100 ? 'a read trusted below 100% is solved on the CPU' : '')]],
      help: 'Where the flops are solved' },
    { key: 'saved', sweeps: true, arg: 'refresh', group: 'how', label: 'Saved answers', kind: 'select', def: 'use', options: [['use', 'Use them'], ['again', 'Solve again', 'Solves every flop again, also when the same report was made before']],
      help: 'The same report again comes at once', send: (v, a) => { a.refresh = true; a.cache = false; }, read: (a) => (a.refresh || a.cache === false ? 'again' : null) },
    { key: 'sizePlayer', arg: 'player', group: 'size', label: 'Whose bet', kind: 'select', def: 'oop', best: true, options: [['oop', `${who('oop')}, first to act`], ['ip', `${who('ip')}, after a check`]], help: 'Best size compares this player\'s flop bet' },
    { key: 'sizeList', arg: 'sizes', group: 'size', label: 'Sizes to compare', kind: 'text', def: '', unit: '% of the pot', best: true, defText: () => '25, 33, 50, 75, 125', help: 'Two or more. Every flop is solved once a size',
      check: (v) => { const x = sizesIn(v); return x.some((y) => !(y > 0)) || new Set(x).size < 2 ? 'Sizes to compare: two or more numbers above 0, like 33, 75.' : ''; },
      send: (v, a) => { a.sizes = sizesIn(v); } },
    { key: 'sizeRefine', arg: 'refine', group: 'size', label: 'Between the sizes', kind: 'select', def: 'off', best: true, options: [['off', 'No'], ['on', 'Also halfway', 'Solves twice more a flop: halfway from the best size to each neighbour']], help: 'A finer answer around the best size',
      send: (v, a) => { a.refine = v === 'on'; } },
  ];
  return isPaused('playerModels') ? all.filter((s) => s.group !== 'model') : all;
}

/** The settings of a report on this spot: a player model is a read on one player, so with other positions it is taken off.
 *  @template {{ positions?: string, more: Form }} P @param {P} pref @param {Pos} [pos] */
export function forPositions(pref, pos = {}) {
  const at = `${pos.oop || ''} ${pos.ip || ''}`;
  if (pref.positions !== at) for (const k of ['villain', 'villainPlayer', 'villainAggressor', 'villainTrust']) delete pref.more[k];
  pref.positions = at;
  return pref;
}

/** Every model name in the settings is one of the list only where the list is known: without it any name goes. @param {Form} more */
const lists = (more) => ({ models: modelOf(more) ? [{ name: modelOf(more) }] : [] });

/** Puts the report's own settings into postflop_report's arguments. `sizes`: the report's bet menu.
 *  @template {object} A @param {A} args @param {Form} [more] @param {string} [sizes] */
export const addReport = (args, more = {}, sizes = 'gtow') => sendSettings(reportSettings(lists(more)).filter((s) => !s.best), { ...more, sizes }, args);
/** Puts Best size's settings into postflop_best_size's arguments.
 *  @template {{ cache?: unknown }} A @param {A} args @param {Form} [more] @param {string} [sizes] */
export const addBestSize = (args, more = {}, sizes = 'spot') => {
  const a = sendSettings(reportSettings(lists(more)).filter((s) => s.best || s.sweeps), { ...more, sizes }, args);
  delete a.cache; // Its flops are reports with an answer of their own each: `refresh` is for them, and this operation has no other cache.
  return a;
};
/** What Best size says a size loses a hand: in the page's unit (`unit`: bb or chips), or under a payout model prize money.
 *  @param {string} loss @param {{ equity?: { model?: string } | null } | null | undefined} spot */
export const lossText = (loss, spot, unit = 'bb') => `${loss} ${(spot?.equity?.model ?? 'chip_ev') === 'chip_ev' ? unit : 'in prize money'} a hand`;
/** Best size solves both players at equilibrium: said where the report's settings have a player model. @param {Form} [more] */
export const notInBestSize = (more = {}) => (modelOf(more) ? ` Both players play the equilibrium here: Best size does not take the player model (${modelOf(more)}).` : '');
