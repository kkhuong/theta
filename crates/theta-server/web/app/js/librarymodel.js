// theta app: the Sims Library's model (no DOM; tests run it in plain node: crates/theta-server/tests/sims_library.rs).
// The library_spots / library_spot answers as the browser shows them: the tree's selection and breadcrumb, the
// arguments of a search, the action colours and the 13x13 mixes of a chart, the depth chips of the phone's
// drill-down, the table of a reference line (stacks, bets, pot as the pack's line leaves them) and a reference
// decision as the Sims screen's node.
//
//   selCrumbs(sel)                     ['MTT ICM', 'Bubble', '8-max', '25bb'] of { format, stage, players, depth }
//   spotsArgs(state, folders)          library_spots arguments of the browser's state
//   selOf(tree, path)                  the selection of a tree node, path = [format, stage?, players, depth] ids
//   depthsAt(tree, sel)                the depth leaves under the selection's players ([{ id, label, depth, count }])
//   actionColor(action, index, list)   all-in purple, raises red (big to small), call / check green, fold blue
//   chartActions(grid)                 the grid's actions with colours, freq 0..1
//   miniCell(grid, k)                  [{ color, flex }] of class k (chart order) for the small 13x13
//   refNode(answer, { players, line })   a reference decision as preflopNode's input (simspremodel.js)
//   tokensOf(line)                     'F-F-R2' -> ['F', 'F', 'R2']
//   decodeChart(chart)                 library_spots' compact chart ({ actions, enc }: 2 % steps) as a grid

import { seatLabels } from './positions.js';
import { ACTION_COLORS } from './actions.js';
import { CLASS_INDEX } from './range.js';
import { CLASS_NAMES } from './simsmodel.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** What is chosen in the tree. @typedef {{ format?: string, stage?: string, players?: number, depth?: number }} Selection */
/** @typedef {{ id: string, players?: number | null, depth?: number | null, children?: TreeNode[] }} TreeNode */
/** @typedef {{ code: string, allin?: boolean, freq?: number, size?: number | null, shares?: number[], label?: string }} ChartAction */
/** What the Library shows. @typedef {{ sel?: Selection, favourites?: boolean, sources?: string[], view?: string, downloaded?: boolean, query?: string }} Shown */

/** @param {string | null | undefined} line */
export const tokensOf = (line) => String(line || '').split('-').filter(Boolean);

/** @type {Record<string, string>} */
const FORMAT_LABEL = { cash: 'Cash', chipev: 'MTT ChipEV', icm: 'MTT ICM', bounty: 'Bounty' };
/** @type {Record<string, string>} */
const STAGE_LABEL = { near_bubble: 'Near bubble', bubble: 'Bubble', itm: 'ITM', final_table: 'Final table', other: 'Other' };
/** @param {number} n */
const playersLabel = (n) => (n === 2 ? 'Heads-up' : n >= 6 ? `${n}-max` : `${n}-handed`);
/** @param {number} x */
const num = (x) => String(Math.round(x * 1000) / 1000);

/** The breadcrumb of a selection. @param {Selection} [sel] */
export function selCrumbs(sel = {}) {
  const out = [];
  if (sel.format) out.push(FORMAT_LABEL[sel.format] || sel.format);
  if (sel.stage) out.push(STAGE_LABEL[sel.stage] || sel.stage);
  if (sel.players) out.push(playersLabel(sel.players));
  if (sel.depth) out.push(`${num(sel.depth)}bb`);
  return out;
}

/** The arguments of library_spots: the tree's selection, the source switches, All / Downloaded / Theta only, a search.
 *  @param {Shown} state @param {{ library?: string, reference?: string[] }} [folders] */
export function spotsArgs(state, folders = {}) {
  /** @type {Record<string, any>} (any: library_spots' arguments; who calls it has their type) */
  const a = {};
  if (folders.library) a.library = folders.library;
  if (folders.reference?.length) a.reference = folders.reference.map((p) => ({ path: p }));
  const sel = state.sel || {};
  if (state.favourites) a.favourites_only = true;
  else {
    if (sel.format) a.format = sel.format;
    if (sel.stage) a.stage = sel.stage;
    if (sel.players) a.players = sel.players;
    if (sel.depth) a.depth = sel.depth;
  }
  let sources = (state.sources || []).slice();
  if (state.view === 'theta') sources = ['theta'];
  if (sources.length) a.sources = sources;
  if (state.view === 'downloaded' || state.downloaded) a.on_disk_only = true;
  if (state.query && state.query.trim()) a.query = state.query.trim();
  return a;
}

/** The selection of a tree node: path [format, stage?, players, depth] of node ids. @param {TreeNode[] | null | undefined} tree @param {string[]} path */
export function selOf(tree, path) {
  /** @type {Selection} */
  const sel = {};
  let level = tree || [];
  let numbers = 0;
  for (const id of path) {
    const node = level.find((n) => n.id === id);
    if (!node) {
      // Before the tree has come: format, stage, then players and depth by place.
      if (FORMAT_LABEL[id]) sel.format = id;
      else if (!/^\d+(\.\d+)?$/.test(id)) sel.stage = id;
      else if (numbers++ === 0) sel.players = Number(id);
      else sel.depth = Number(id);
      level = [];
      continue;
    }
    if (node.players != null) sel.players = node.players;
    else if (node.depth != null) sel.depth = node.depth;
    else if (FORMAT_LABEL[node.id]) sel.format = node.id;
    else sel.stage = node.id;
    level = node.children || [];
  }
  return sel;
}

/** The depth leaves under the selection's format, stage and players (the phone's depth chips).
 *  @param {TreeNode[] | null | undefined} tree @param {Selection} [sel] */
export function depthsAt(tree, sel = {}) {
  const f = (tree || []).find((n) => n.id === sel.format);
  if (!f) return [];
  let level = f.children || [];
  if (sel.stage) level = level.find((n) => n.id === sel.stage)?.children || [];
  else if (level.length && level[0].players == null) level = level.flatMap((s) => s.children || []);
  const p = level.find((n) => n.players === sel.players);
  return p ? p.children || [] : [];
}

/** The colour of an action: all-in purple, raises red from the biggest, call / check green, fold blue.
 *  @param {ChartAction} a @param {number} index @param {ChartAction[]} list */
export function actionColor(a, index, list) {
  const code = String(a.code || '');
  if (a.allin && !code.startsWith('C')) return ACTION_COLORS.allin;
  if (code.startsWith('R')) {
    const raises = list.filter((x) => String(x.code || '').startsWith('R') && !x.allin);
    return ACTION_COLORS.raise[Math.min(ACTION_COLORS.raise.length - 1, Math.max(0, raises.indexOf(a)))];
  }
  if (code.startsWith('C') || code.startsWith('X')) return ACTION_COLORS.call;
  return ACTION_COLORS.fold;
}

/** The actions of a chart with their colours (freq 0..1). @param {{ actions?: ChartAction[] } | null | undefined} grid */
export function chartActions(grid) {
  const list = grid?.actions || [];
  return list.map((a, i) => ({ ...a, freq: (a.freq ?? 0) / 100, color: actionColor(a, i, list) }));
}

/** The small 13x13's cell k (chart order): one coloured part per action taken, flex in %.
 *  @param {{ actions?: ChartAction[] } | null | undefined} grid @param {number} k */
export function miniCell(grid, k) {
  const acts = chartActions(grid);
  return acts.map((a) => ({ color: a.color, flex: Math.round((a.shares?.[k] ?? 0) * 1000) / 10 })).filter((p) => p.flex > 0);
}

/** A chart's classes in the server's order: AA AKs .. A2s / AKo KK .. (simsmodel.js) to 22 .. AA (range.js). */
const TO_SERVER = CLASS_NAMES.map((name) => CLASS_INDEX.get(name) ?? -1);
/** @param {number[]} row */
const toServer = (row) => { const out = Array(169).fill(0); row.forEach((x, k) => { out[TO_SERVER[k]] = x; }); return out; };

/**
 * A reference decision (library_spot with line) as preflopNode's input: seats, actor, the table after the line, each
 * action (kind, amount in bb, frequency, strategy in the server's order), the reach. Strategy only: no EV, EQ, EQR.
 * @param {Answers['library_spot']} answer @param {{ players: number, line: string }} options @returns {import('./simspremodel.js').PreflopInput}
 */
export function refNode(answer, { players, line }) {
  const { node, table: st } = answer;
  if (!node || !st) throw new Error('This reference has no decision here.');
  const seats = seatLabels(players);
  const acts = (node.grid.actions || []).map((a) => {
    const code = String(a.code);
    const kind = code === 'F' ? 'fold' : code === 'X' ? 'check' : code === 'C' ? (a.allin ? 'allin' : 'call') : a.allin ? 'allin' : 'raise';
    const sized = a.size ?? (Number(code.slice(1)) || null);
    const amount = kind === 'call' ? st.bets[node.seat] + st.to_call : kind === 'allin' ? st.stacks[node.seat] + st.bets[node.seat] : sized;
    return { token: code, kind, amount, frequency: (a.freq ?? 0) / 100, strategy: toServer(a.shares || []) };
  });
  return {
    path: line, seats, actor: node.seat, bb: 1, acts,
    state: st,
    reach: node.reach ? toServer(node.reach) : null, eq: null, eqr: null, scale: 1,
  };
}

const ALPHABET = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
/** A compact chart of library_spots (charts: true): per action 169 characters, the index in 0-9A-Za-z times 2 %.
 *  @param {{ actions?: ChartAction[], enc?: string[] } | null | undefined} chart */
export function decodeChart(chart) {
  if (!chart?.actions?.length) return null;
  return {
    actions: chart.actions.map((a, i) => ({
      ...a, shares: Array.from(String(chart.enc?.[i] || ''), (ch) => Math.min(1, Math.max(0, ALPHABET.indexOf(ch)) * 0.02)),
    })),
  };
}
