// theta app: what a solve really used, read from its answer (`run`) and its request: accuracy, payouts, bunching, device,
// storage, algorithm and the settings changed from their defaults. No DOM; tested in node (tests/payouts.rs).
import { chipsABlind } from './simsmodel.js';
import { changedOf, readSettings } from './advancedmodel.js';
import { POSTFLOP_SETTINGS } from './postflopsettings.js';
import { averagingLabel, bunchingLabel } from './postflopform.js';
import { contextOf, preflopSettings } from './preflopsettings.js';
import { passText } from './rarespots.js';
import { weakerBeside } from './problem.js';
import { STOP_RULES } from './stoprule.js';
import { NO_MIN_BET } from './amounts.js';
import { viewNow } from './answerunit.js';

const n = (x, d = 0) => Number(x).toLocaleString('en-US', { maximumFractionDigits: d });
const STORAGE = { f32: '32-bit', '16bit': '16-bit', compact: 'compact', compact_avg: 'compact, averaged' };
const SHOWN = ['device', 'gpuShare', 'storage', 'lowMemory', 'algorithm', 'variant'];

/** The blinds and ante a request's next hands are played at, in its own chips: "0.5/1 (1)", "0.5/1 (0.125 each)", without an
 *  ante "0.5/1", and said where the request names none, the raised level's too. With the level they go up to: "0.5/1 (1), after 1 hand 1/2 (2)". */
export function blindsText(spot) {
  const x = (v) => n(v, 6);
  const each = !spot.ante_type || spot.ante_type === 'regular';
  const at = (sb, bb, ante) => `${x(sb)}/${x(bb)}${ante > 0 ? ` (${x(ante)}${each ? ' each' : ''})` : ante == null ? ' (ante not given)' : ''}`;
  const up = spot.equity?.next_level;
  return [at(spot.small_blind ?? 0.5, spot.big_blind ?? 1, spot.ante),
    up && `after ${up.at_depth} ${up.at_depth === 1 ? 'hand' : 'hands'} ${at(up.small_blind, up.big_blind, up.ante)}`].filter(Boolean).join(', ');
}

/** The payout model of a request in words: "Tournament ICM, 2,891 left, 436 paid, progressive KO". */
export function payoutsText(equity, table, bigBlind = 1, spot = null) {
  if (!equity || equity.model === 'chip_ev') return 'Chip EV';
  const here = table?.table_stacks?.length ?? 2 + (table?.other_stacks || []).filter((x) => x > 0).length;
  const left = here + (equity.other_stacks?.length || 0);
  const name = { icm: 'ICM', mtt_icm: 'Tournament ICM', fgs: 'FGS', continuation: 'Continuation model', satellite: 'Satellite' }[equity.model] || equity.model;
  const parts = [name, `${n(left)} left`];
  if (equity.model === 'satellite') parts.push(`${n(equity.seats)} seats`, equity.milestone ? `target ${n(equity.milestone.target / bigBlind, 2)}bb` : '');
  else parts.push(`${n(equity.payouts.filter((x) => x > 0).length)} paid`);
  if (equity.model === 'fgs') parts.push(equity.depth != null ? `${equity.depth} hands ahead` : 'automatic depth');
  if (spot && (equity.model === 'fgs' || equity.model === 'continuation')) parts.push(`next hands ${blindsText(spot)}`);
  if (equity.bounty) parts.push(equity.bounty.type === 'progressive' ? 'progressive KO' : `knockout ${n(equity.bounty.amount, 2)}`);
  return parts.filter(Boolean).join(', ');
}

/** What an opened file, the storage the spot is held in, or its last solve in a storage without averages, has to say beside its accuracy: `r` the answer (postflop_load's has file_info). */
export function fileNotes(r) {
  const file = r?.file_info;
  // (The storage's note is among a 3-way file's notes too.)
  return [...new Set([r?.storage_note, r?.last_iterate_note, ...(file ? [...(r.warnings || []), ...(file.notes || [])] : [])].filter(Boolean))];
}
/** What an opened file holds, where that is less than a solve ('' it is all there). */
export const fileHolds = (r) => (r?.file_info?.contents === 'strategy' ? 'strategies only: to study; solving on starts anew' : '');

/** The row of the smallest bet a solve allowed (`x`: in the unit on screen, answerunit.js), 2-way and 3-way. */
export const smallestBet = (x) => ['Smallest bet', `${n(x, 2)} ${viewNow().unit}`, 'No raise goes up by less, nor by less than the last bet or raise. All-in for less is allowed'];

/** The rows [name, value, tooltip, whether it stands out] of a solved or opened spot: `r` the answer, `args` its request (an opened tree: r.spot). */
export function usedRows(r, args) {
  const run = r?.run || {};
  const spot = args || r?.spot || {};
  const est = run.estimate || {};
  const rows = [];
  const acc = r?.accuracy?.text || (r?.exploitability_pct != null ? `accurate to ${n(r.exploitability_pct, 3)}% of the pot on average${weakerBeside(r, 3)}` : '');
  if (acc) rows.push(['Accuracy', `${acc}${run.total_iterations ?? run.iterations ? `, ${n(run.total_iterations ?? run.iterations)} iterations` : ''}`, { settled: 'Stopped: the first decisions no longer moved', target: 'Stopped at the accuracy', time: 'Stopped at the time limit', time_limit: 'Stopped at the time limit', iterations: 'Stopped at the iteration limit, before the accuracy' }[run.stopped_by || (run.converged === false ? 'iterations' : '')] || run.stopped_by || '']);
  const rule = STOP_RULES.find(([v]) => v === (run.accuracy_of ?? r?.file_info?.accuracy_of));
  if (rule) rows.push(['Accuracy holds for', rule[1], rule[2]]);
  if (fileHolds(r)) rows.push(['File', fileHolds(r), '']);
  for (const note of fileNotes(r)) rows.push(['Note', note, '']);
  if (!r?.file_info) for (const w of solveWarnings(r)) rows.push(['Note', w.text, '', w.serious]);
  rows.push(['Payouts', payoutsText(spot.equity, spot.table, chipsABlind(spot) ?? 1, spot), '']);
  const b = bunchingLabel(r?.run ? r : { spot });
  if (b) rows.push(['Bunching', b.label.replace(/^Bunching$/, 'On, marginal').replace(/^Bunching, /, 'On, ').replace(/^No bunching$/, 'Off'), b.tip]);
  if (spot.caps?.min_bet === NO_MIN_BET) rows.push(['Smallest bet', 'None', 'As PioSolver builds its trees: the spot came with that']);
  if (r?.tree?.smallest_bet) rows.push(smallestBet(r.tree.smallest_bet));
  if (run.device) rows.push(['Solved on', { cpu: 'CPU', gpu: 'GPU', both: 'CPU and GPU' }[run.device] || run.device, run.device_warning || run.device_note || '']);
  if (est.storage) rows.push(['Storage', `${STORAGE[est.storage] || est.storage}${est.low_memory && est.storage === 'f32' ? ', low memory' : ''}${est.memory_bytes ? `, ${n(est.memory_bytes / 1e6)} MB` : ''}`, est.storage_reason || '']);
  const s = readSettings(POSTFLOP_SETTINGS, spot);
  // The weight the solve ran: asked for, or the automatic one where the answer names it (an opened file: `r` itself).
  const weight = averagingLabel(run) || averagingLabel(r) || averagingLabel({ cfr_variant: s.variant });
  if (weight) rows.push(['Averaging', weight, `Iteration t counts ${weight} in the average strategy`]);
  if (s.algorithm !== 'theta' || (s.variant && !weight)) rows.push(['Algorithm', [s.algorithm !== 'theta' ? POSTFLOP_SETTINGS.find((x) => x.key === 'algorithm').options.find((o) => o[0] === s.algorithm)?.[1] : '', s.variant && !weight ? s.variant.toUpperCase() : ''].filter(Boolean).join(', '), '']);
  const form = { ...s, bigBlind: chipsABlind(spot) ?? 1, board: spot.board, model: spot.equity && spot.equity.model !== 'chip_ev' ? 'icm' : 'chip' };
  const rest = changedOf(POSTFLOP_SETTINGS, form).filter((x) => !SHOWN.includes(x.key));
  if (rest.length) rows.push(['Also changed', rest.map((x) => x.label).join(', '), '']);
  return rows;
}

/** Which leaf net valued the flops (`leaf_net` of the answer), where there are payouts. */
const LEAF_NETS = { tournament: ' for payouts', icm: ' for ICM payouts', chip: ' for chips' };
/**
 * The same of a preflop hand: `args` its nash arguments, `engine`, `result` its answer as shown, `did` = { deals,
 * iterations, ci, stopped }: what the runs so far did.
 */
export function usedPreflop({ args = {}, engine, result = {}, did = {} }) {
  const bb = args.big_blind || 1;
  const mc = engine === 'monte_carlo';
  const rows = [['Engine', mc ? 'Monte Carlo' : 'Enumerated (exact)', mc ? 'Sampled: the noise shrinks with more deals' : 'Every all-in between hand classes, at most 3 players a pot']];
  const ex = Array.isArray(result.exploitability) && result.exploitability.length ? Math.max(...result.exploitability) : null;
  const how = mc ? [did.deals != null ? `${n(did.deals)} deals` : '', did.ci != null && Number.isFinite(did.ci) ? `CI ${n(did.ci, 2)}` : '']
    : [did.iterations != null ? `${n(did.iterations)} iterations` : '', ex != null ? `largest exploitability ${n(ex, ex < 0.01 ? 4 : 3)} ${result.unit?.symbol || ''}`.trim() : ''];
  rows.push(['Accuracy', [...how, did.stopped ? 'stopped early' : ''].filter(Boolean).join(', '), '']);
  const { rare_pass: pass } = result;
  if (pass) rows.push(['Rare spots', passText(pass), `After the solve: ${n(pass.deals_each)} deals for each`]);
  rows.push(['Payouts', payoutsText(args.equity, { table_stacks: args.stacks || [] }, bb), '']);
  const b = mc ? 'dealt' : result.bunching || args.bunching;
  if (b) rows.push(['Bunching', b === 'none' ? 'Off' : 'On', { dealt: 'Every seat is dealt a hand', folded: 'The hands of the players who folded leave the deck in 2-way showdowns', none: 'Only the live hands leave the deck' }[b] || '']);
  if (mc) rows.push(['After the flop', { off: args.tree?.type === 'script' ? 'As the script says' : 'Checked down', basic: 'The betting tree', general: 'The betting tree', realization: 'Exact flop solves', leafnet: `Leaf net${LEAF_NETS[result.leaf_net] && args.equity?.model && args.equity.model !== 'chip_ev' ? LEAF_NETS[result.leaf_net] : ''}` }[args.postflop?.type || 'off'], '']);
  const run = result.run;
  rows.push(['Solved on', { gpu: 'GPU', both: 'CPU and GPU' }[run?.device] || 'CPU', run?.device_warning || run?.device_note || '']);
  const list = preflopSettings({ unit: 'bb', chips: bb });
  const all = { ...readSettings(list, args), ...contextOf(args, engine) };
  const rest = changedOf(list, all).filter((s) => !['bunching', 'flopValues', 'device'].includes(s.key));
  // (A setting that takes a word too, like "none", shows the word.)
  const typed = (s, x) => (Number.isFinite(Number(x)) ? `${n(x, 3)}${s.unit ? ` ${s.unit}` : ''}` : x);
  const value = (s) => (s.kind === 'grid' ? '' : ` ${s.kind === 'select' ? s.options.find((o) => String(o[0]) === String(all[s.key]))?.[1] : typed(s, all[s.key])}`);
  if (rest.length) rows.push(['Also changed', rest.map((s) => `${s.label}:${value(s) || ' own'}`).join(', '), '']);
  return rows;
}

/**
 * What an answer warns of (`warnings`: texts or { code, message }; `range_warnings`), as [{ text, serious }], the serious ones first: solve
 * again, not saved, a range read in another way than it was written. `shown`: texts the page shows elsewhere.
 */
export function answerWarnings(r, shown = []) {
  const said = (r?.warnings || []).map((w) => ({ code: w?.code, text: typeof w === 'string' ? w : w?.message || '' }))
    .filter((w) => w.text && !shown.includes(w.text))
    .map(({ code, text }) => ({ text: text.replace('"isomorphism": false', '"Merge equal suits" off'), serious: code === 'suits_apart' || /^not saved|\bsolve (the spot )?again\b/i.test(text) }));
  const ranges = (r?.range_warnings || []).map((w) => ({ text: `Range ${w.range.length > 40 ? `${w.range.slice(0, 40)}…` : w.range}: ${w.warning}`, serious: true }));
  return [...said, ...ranges].map((w) => ({ ...w, text: sentence(w.text) })).sort((a, b) => b.serious - a.serious);
}
const sentence = (t) => `${t[0].toUpperCase()}${t.slice(1)}${/[.!?]$/.test(t) ? '' : '.'}`;

/** The same of a 2-way solve: its device and its bunching have badges. */
export const solveWarnings = (r) => answerWarnings(r, [r?.run?.device_warning, r?.run?.bunching?.warning]);
/** And under the Solve button, where the notes of `fileNotes` do not stand: why a storage without averages stopped above the accuracy. */
export const solveSays = (r) => [...solveWarnings(r), ...(r?.last_iterate_note ? [{ text: sentence(r.last_iterate_note), serious: false }] : [])];

/** All a 3-way answer has to say beside its accuracy: its warnings, then what an opened file holds and its notes (`file`). */
export const answerSays = (r) => [...answerWarnings(r), ...[fileHolds(r), ...fileNotes({ ...r, warnings: null })].filter(Boolean).map((t) => ({ text: sentence(t), serious: false, file: true }))];
