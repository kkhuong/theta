// Dynamic sizing for one flop: solve the flop with many candidate bet and raise sizes, measure
// what each size is worth, keep the best few per street and kind (bet or raise), and solve again
// with only those.
//
// What a size is worth:
//  - on the flop, whose decisions come back per hand with the EV of every action: the EV the
//    hands that use the size would lose if it were gone and they had to take the best action
//    left. Every set of kept sizes is tried (there are few) and the cheapest kept.
//  - on the turn and river, whose decisions come back as overall frequencies: how often the size
//    is used, a removed size counting as far as it is (in log pot fraction) from the nearest kept
//    one, since its hands then move there.
// Decisions are weighted by how often the sampling reached them.

import { jobs } from '../../js/api.js';
import { memoryOf, memoryOk } from '../../studio/js/solve.js';
import { handTree, joinPath, parseRange } from '../../js/hand.js';
import { CLASS_NAMES, classOfCards } from '../../studio/js/hgrid.js';

export const CATEGORIES = [
  ['flop_bet', 'Flop bets', 'postflop_flop_bet'],
  ['flop_raise', 'Flop raises', 'postflop_flop_raise'],
  ['turn_bet', 'Turn bets', 'postflop_turn_bet'],
  ['turn_raise', 'Turn raises', 'postflop_turn_raise'],
  ['river_bet', 'River bets', 'postflop_river_bet'],
  ['river_raise', 'River raises', 'postflop_river_raise'],
];

export const DEFAULT_CANDIDATES = {
  flop_bet: [25, 33, 50, 75, 100, 150],
  flop_raise: [50, 100],
  turn_bet: [33, 50, 75, 100, 150],
  turn_raise: [75],
  river_bet: [33, 50, 75, 100, 150, 200],
  river_raise: [75],
};

export const EFFORT = { quick: 3_000_000, standard: 15_000_000, thorough: 50_000_000 };

const CAP_KEYS = ['max_bet', 'max_bet_total', 'max_raises_per_street', 'bet_increment', 'min_bet'];

/** The postflop settings of a tree with these sizes ({ flop_bet: [33, 75], .. }), with the caps of `args`. */
export function postflopWith(sizes, args) {
  const p = { type: 'general' };
  for (const [cat, , field] of CATEGORIES) {
    const list = sizes[cat] || [];
    const text = list.length ? list.map((x) => `${x}%`).join(', ') : '-';
    p[field] = [text, text];
  }
  const old = args.postflop || {};
  for (const key of ['postflop_add_allin_spr', 'postflop_allow_donk', 'postflop_allow_donk_prev_aggression', 'postflop_max_bets_per_street']) {
    if (old[key] != null) p[key] = old[key];
  }
  // Bet caps: those after the flop, or the ones before it where only those are set.
  for (const k of CAP_KEYS) {
    const v = old[`postflop_${k}`] ?? args.tree?.[`postflop_${k}`] ?? args.tree?.[k];
    if (v != null) p[`postflop_${k}`] = v;
  }
  return p;
}

/** A range as text from 169 class weights. */
export function classRange(weights) {
  const parts = [];
  for (let k = 168; k >= 0; k--) {
    const w = weights[k];
    if (w > 0.0005) parts.push(w > 0.9995 ? CLASS_NAMES[k] : `${CLASS_NAMES[k]}:${w.toFixed(3)}`);
  }
  return parts.join(', ');
}

/** Which candidate an action is: { cat, size } | { allin } | null (not a bet or raise). */
function classify(tree, node, label, candidates) {
  const t = label.trim();
  if (!t.startsWith('R')) return null;
  const to = Number(t.slice(1).split(',')[0]);
  const state = tree.stateOf(node.path);
  if (!state || !Number.isFinite(to)) return null;
  const p = node.player;
  const own = state.bets[p];
  const top = Math.max(...state.bets);
  const toCall = top - own;
  if (to - own >= state.stacks[p] - 1e-6) return { allin: true };
  const x = (to - own - toCall) / (state.pot + toCall);
  const street = ['', 'flop', 'turn', 'river'][node.street ?? 0];
  if (!street) return null;
  const cat = `${street}_${toCall > 0 ? 'raise' : 'bet'}`;
  const list = candidates[cat] || [];
  let best = null;
  for (const c of list) {
    const d = Math.abs(Math.log(x / (c / 100)));
    if (best == null || d < best.d) best = { size: c, d };
  }
  // A size the caps or the bet steps moved far from any candidate is left alone.
  if (!best || best.d > 0.18) return null;
  return { cat, size: best.size };
}

/** How often each hand of a per-hand decision takes action `a`: its strategy, or its range over the reach. */
function handStrategy(node, a, reach) {
  const n = node.hands.length;
  if (Array.isArray(a.strategy) && a.strategy.length === n) return a.strategy;
  const at = new Map(node.hands.map((c, h) => [c, h]));
  const out = new Array(n).fill(0);
  for (const part of String(a.range || '').split(',')) {
    const [combo, weight] = part.trim().split(':');
    const h = at.get(combo);
    if (h == null) continue;
    const w = weight == null ? 1 : Number(weight);
    out[h] = reach[h] > 0 ? Math.min(1, w / reach[h]) : 0;
  }
  return out;
}

function* subsets(list, n) {
  const k = Math.min(n, list.length);
  const pick = [];
  function* rec(start) {
    if (pick.length === k) { yield [...pick]; return; }
    for (let i = start; i < list.length; i++) { pick.push(list[i]); yield* rec(i + 1); pick.pop(); }
  }
  yield* rec(0);
}

/**
 * Scores the wide solution and picks `keep` sizes per category.
 * Returns { chosen: { cat: [sizes] }, table: { cat: [{ size, usage, kept }] }, flopLoss (chips) }.
 */
export function chooseSizes(result, args, candidates, keep) {
  const nodes = result.nodes.filter((n) => n.type === 'decision' && Array.isArray(n.actions));
  const hand = { args, result: { nodes, selection: result.selection }, version: Math.random(), tree: null };
  const tree = handTree(hand);
  const rootVisits = Math.max(1, ...nodes.map((n) => n.visits || 0));
  const usage = {};
  const flopTerms = {}; // cat -> [{ weight, strat: {size: s}, ev: {size: e}, other: e }]
  for (const [cat] of CATEGORIES) { usage[cat] = {}; flopTerms[cat] = []; }
  for (const node of nodes) {
    const w = (node.visits || 0) / rootVisits;
    if (!(w > 0)) continue;
    const kinds = node.actions.map((a) => classify(tree, node, a.action, candidates));
    const cat = kinds.find((k) => k?.cat)?.cat;
    if (!cat) continue;
    node.actions.forEach((a, i) => {
      const k = kinds[i];
      if (k?.cat) usage[cat][k.size] = (usage[cat][k.size] || 0) + w * (a.frequency || 0);
    });
    // Per hand on the flop: strategy and EV of every action.
    const perHand = Array.isArray(node.hands) && node.actions.every((a) => Array.isArray(a.ev) && a.ev.length === node.hands.length);
    if (!perHand || (node.street ?? 0) !== 1) continue;
    const reach = node.reach || node.hands.map(() => 1);
    const strategies = node.actions.map((a) => handStrategy(node, a, reach));
    const total = reach.reduce((s, r) => s + r, 0) || 1;
    for (let h = 0; h < node.hands.length; h++) {
      const r = reach[h] / total;
      if (!(r > 0)) continue;
      const term = { weight: w * r, strat: {}, ev: {}, fixed: -Infinity };
      node.actions.forEach((a, i) => {
        const k = kinds[i];
        const e = a.ev[h];
        if (k?.cat) { term.strat[k.size] = (term.strat[k.size] || 0) + strategies[i][h]; term.ev[k.size] = Math.max(term.ev[k.size] ?? -Infinity, e); }
        else if (Number.isFinite(e) && !(a.action.trim() === 'F' && node.actions.some((b) => b.action.trim() === 'X'))) term.fixed = Math.max(term.fixed, e);
      });
      flopTerms[cat].push(term);
    }
  }

  const chosen = {};
  const table = {};
  let flopLoss = 0;
  for (const [cat] of CATEGORIES) {
    const sizes = (candidates[cat] || []).slice().sort((a, b) => a - b);
    const used = usage[cat];
    const totalUse = Object.values(used).reduce((s, x) => s + x, 0);
    if (!sizes.length) { chosen[cat] = []; table[cat] = []; continue; }
    let best = null;
    const terms = flopTerms[cat];
    for (const set of subsets(sizes, keep)) {
      let cost = 0;
      if (terms.length) {
        // EV lost by the hands that used a removed size.
        for (const t of terms) {
          let bestLeft = t.fixed;
          for (const s of set) if (t.ev[s] != null) bestLeft = Math.max(bestLeft, t.ev[s]);
          for (const s of sizes) {
            if (set.includes(s) || !(t.strat[s] > 0) || t.ev[s] == null) continue;
            cost += t.weight * t.strat[s] * Math.max(0, t.ev[s] - bestLeft);
          }
        }
      } else {
        for (const s of sizes) {
          if (set.includes(s) || !(used[s] > 0)) continue;
          const near = Math.min(...set.map((k) => Math.abs(Math.log(s / k))));
          cost += used[s] * near;
        }
      }
      // Ties (nothing used): keep the sizes nearest the middle of the list.
      const tie = set.reduce((s, x) => s + Math.abs(Math.log(x / 66)), 0) * 1e-9;
      if (!best || cost + tie < best.cost) best = { set, cost: cost + tie };
    }
    chosen[cat] = best.set.slice().sort((a, b) => a - b);
    if (terms.length) flopLoss += best.cost;
    table[cat] = sizes.map((s) => ({ size: s, usage: totalUse > 0 ? (used[s] || 0) / totalUse : 0, kept: chosen[cat].includes(s) }));
  }
  return { chosen, table, flopLoss };
}

/**
 * The arguments of a flop solve from a decision of a solved hand: the preflop actions of the line,
 * each player's range at the end of preflop, and the board.
 */
export function flopArgs(spotArgs, preflopLabels, weightsByPlayer, flop) {
  const base = structuredClone(spotArgs);
  delete base.subtree;
  delete base.locks;
  delete base.frequency_locks;
  return {
    ...base,
    engine: 'monte_carlo',
    subtree: { board: flop, start: preflopLabels.join(', '), ranges: weightsByPlayer.map((w) => classRange(w)) },
  };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** "about 40 s", "about 3 min", "about 1 h 20 min". */
export function duration(seconds) {
  if (!Number.isFinite(seconds)) return '';
  if (seconds < 60) return `about ${Math.max(5, Math.round(seconds / 5) * 5)} s`;
  if (seconds < 3600) return `about ${Math.round(seconds / 60)} min`;
  const h = Math.floor(seconds / 3600);
  return `about ${h} h ${Math.round((seconds - h * 3600) / 60)} min`;
}

/**
 * Runs the wide solve and picks the sizes. onProgress({ stage, fraction, text }). Resolves to
 * { chosen, table, flopLoss, wideEv, finalArgs }. `cancelled()` stops it between polls.
 */
export async function dynamicSizing({ args, candidates, keep, samples, onProgress, cancelled }) {
  const wide = { ...args, iterations: samples, postflop: postflopWith(candidates, args), detail: ['evs', 'reach'] };
  delete wide.abstraction;
  onProgress?.({ stage: 1, fraction: null, text: 'Checking the memory the tree with every size needs' });
  const memory = await memoryOf(wide);
  if (!(await memoryOk(wide, memory))) throw new Error('Stopped.');
  const startedAt = Date.now();
  const id = await jobs.start('nash', wide);
  try {
    for (;;) {
      if (cancelled?.()) { await jobs.cancel(id).catch(() => {}); throw new Error('Stopped.'); }
      const st = await jobs.status(id);
      if (st.state === 'failed') throw new Error(st.error || 'The wide solve failed.');
      if (st.state === 'done') {
        const result = st.result;
        onProgress?.({ stage: 2, fraction: 1, text: 'Comparing the sizes' });
        const picked = chooseSizes(result, wide, candidates, keep);
        return { ...picked, wideEv: result.ev, finalArgs: { ...args, postflop: postflopWith(picked.chosen, args) } };
      }
      const p = st.progress || {};
      const fraction = p.total > 0 && p.deals != null ? p.deals / p.total : typeof p.fraction === 'number' ? p.fraction : null;
      const left = p.deals_per_second > 0 && p.total > 0 ? (p.total - p.deals) / p.deals_per_second : null;
      const text = p.building ? `Building the tree with every candidate size (${(memory.bytes / 1e9).toFixed(1)} GB)`
        : fraction != null ? `Solving with every candidate size: ${Math.round(fraction * 100)}%${left != null ? `, ${duration(left)} left` : ''}` : (p.status || 'Solving with every candidate size');
      onProgress?.({ stage: 1, fraction, text, elapsed: (Date.now() - startedAt) / 1000, left });
      await sleep(700);
    }
  } finally {
    jobs.forget(id);
  }
}

export { joinPath, parseRange, classOfCards };
