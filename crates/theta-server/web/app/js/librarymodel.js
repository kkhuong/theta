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
//   lineState({ players, depth, ante }, tokens)   { stacks, bets, folded, allIn, pot } in bb after a pack line
//   refNode(answer, { players, depth, ante, line })   a reference decision as preflopNode's input (simspremodel.js)
//   tokensOf(line)                     'F-F-R2' -> ['F', 'F', 'R2']
//   decodeChart(chart)                 library_spots' compact chart ({ actions, enc }: 2 % steps) as a grid
//   SEATS(n)                           the owner's names: the last n of U9 U8 U7 LJ HJ CO BTN SB BB (heads-up SB BB)

import { ACTION_COLORS } from './simsmodel.js';

const ALL_SEATS = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
export const SEATS = (n) => (n === 2 ? ['SB', 'BB'] : ALL_SEATS.slice(9 - Math.min(9, n)));
export const tokensOf = (line) => String(line || '').split('-').filter(Boolean);

const FORMAT_LABEL = { cash: 'Cash', chipev: 'MTT ChipEV', icm: 'MTT ICM', bounty: 'Bounty' };
const STAGE_LABEL = { near_bubble: 'Near bubble', bubble: 'Bubble', itm: 'ITM', final_table: 'Final table', other: 'Other' };
const playersLabel = (n) => (n === 2 ? 'Heads-up' : n >= 6 ? `${n}-max` : `${n}-handed`);
const num = (x) => String(Math.round(x * 1000) / 1000);

/** The breadcrumb of a selection. */
export function selCrumbs(sel = {}) {
  const out = [];
  if (sel.format) out.push(FORMAT_LABEL[sel.format] || sel.format);
  if (sel.stage) out.push(STAGE_LABEL[sel.stage] || sel.stage);
  if (sel.players) out.push(playersLabel(sel.players));
  if (sel.depth) out.push(`${num(sel.depth)}bb`);
  return out;
}

/** The arguments of library_spots: the tree's selection, the source switches, All / Downloaded / Theta only, a search. */
export function spotsArgs(state, folders = {}) {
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

/** The selection of a tree node: path [format, stage?, players, depth] of node ids. */
export function selOf(tree, path) {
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

/** The depth leaves under the selection's format, stage and players (the phone's depth chips). */
export function depthsAt(tree, sel = {}) {
  const f = (tree || []).find((n) => n.id === sel.format);
  if (!f) return [];
  let level = f.children || [];
  if (sel.stage) level = (level.find((n) => n.id === sel.stage) || {}).children || [];
  else if (level.length && level[0].players == null) level = level.flatMap((s) => s.children || []);
  const p = level.find((n) => n.players === sel.players);
  return p ? p.children || [] : [];
}

/** The colour of an action: all-in purple, raises red from the biggest, call / check green, fold blue. */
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

/** The actions of a chart with their colours (freq 0..1). */
export function chartActions(grid) {
  const list = grid?.actions || [];
  return list.map((a, i) => ({ ...a, freq: (a.freq ?? 0) / 100, color: actionColor(a, i, list) }));
}

/** The small 13x13's cell k (chart order): one coloured part per action taken, flex in %. */
export function miniCell(grid, k) {
  const acts = chartActions(grid);
  return acts.map((a) => ({ color: a.color, flex: Math.round((a.shares?.[k] ?? 0) * 1000) / 10 })).filter((p) => p.flex > 0);
}

/**
 * The table after a pack line: stacks behind, bets, folds and all-ins in bb, the pot (antes, blinds, bets). Blinds
 * 0.5 / 1; heads-up the SB is seat 0. The ante: { type: none|bb|each, bb, on_top } (on top: added to the stacks).
 */
export function lineState({ players, depth, ante = { type: 'none' } }, tokens) {
  const n = players;
  const stacks = Array(n).fill(depth);
  const bets = Array(n).fill(0);
  const folded = Array(n).fill(false);
  const allIn = Array(n).fill(false);
  let dead = 0;
  const a = ante || {};
  if (a.type === 'each') {
    for (let i = 0; i < n; i++) { if (a.on_top) stacks[i] += a.bb; stacks[i] -= a.bb; dead += a.bb; }
  } else if (a.type === 'bb') {
    if (a.on_top) stacks[n - 1] += a.bb;
    stacks[n - 1] -= a.bb; dead += a.bb;
  }
  const post = (i, x) => { const p = Math.min(x, stacks[i]); stacks[i] -= p; bets[i] += p; if (stacks[i] <= 1e-9) allIn[i] = true; };
  post(n - 2, 0.5);
  post(n - 1, 1);
  let seat = 0;
  const next = (from) => { for (let k = 0; k < n; k++) { const i = (from + k) % n; if (!folded[i] && !allIn[i]) return i; } return -1; };
  for (const t of tokens) {
    const s = next(seat);
    if (s < 0) break;
    const top = Math.max(...bets);
    if (t === 'F') folded[s] = true;
    else if (t === 'C') post(s, top - bets[s]);
    else if (t[0] === 'R') {
      const to = Number(t.slice(1));
      post(s, Math.max(0, to - bets[s]));
      if (to >= depth - 1 + 1e-9 || stacks[s] <= 1e-9) allIn[s] = true;
    }
    seat = (s + 1) % n;
  }
  const pot = dead + bets.reduce((x, y) => x + y, 0);
  return { stacks, bets, folded, allIn, pot, next: next(seat) };
}

/** Chart order (AA AKs .. A2s / AKo KK ..) -> the server's class order index (simspremodel.js SERVER_CLASSES). */
const R = 'AKQJT98765432';
const S = '23456789TJQKA';
export const CHART_CLASSES = Array.from({ length: 169 }, (_, k) => {
  const i = Math.floor(k / 13);
  const j = k % 13;
  return i === j ? R[i] + R[j] : i < j ? `${R[i]}${R[j]}s` : `${R[j]}${R[i]}o`;
});
function serverIndex(cls) {
  const a = S.indexOf(cls[0]);
  const b = S.indexOf(cls[1]);
  if (a === b) return a * 13 + a;
  return cls[2] === 's' ? Math.max(a, b) * 13 + Math.min(a, b) : Math.min(a, b) * 13 + Math.max(a, b);
}
const TO_SERVER = CHART_CLASSES.map(serverIndex);
const toServer = (row) => { const out = Array(169).fill(0); row.forEach((x, k) => { out[TO_SERVER[k]] = x; }); return out; };

/**
 * A reference decision (library_spot with line) as preflopNode's input: seats, actor, the table after the line, each
 * action (kind, amount in bb, frequency, strategy in the server's order), the reach. Strategy only: no EV, EQ, EQR.
 */
export function refNode(answer, { players, depth, ante, line }) {
  const node = answer.node;
  const seats = SEATS(players);
  const tokens = tokensOf(line);
  const st = lineState({ players, depth, ante }, tokens);
  const acts = (node.grid.actions || []).map((a) => {
    const code = String(a.code);
    const kind = code === 'F' ? 'fold' : code === 'X' ? 'check' : code === 'C' ? (a.allin ? 'allin' : 'call') : a.allin ? 'allin' : 'raise';
    const sized = a.size ?? (Number(code.slice(1)) || null);
    const amount = kind === 'call' ? Math.max(...st.bets) : kind === 'allin' ? st.stacks[node.seat] + st.bets[node.seat] : sized;
    return { token: code, kind, amount, frequency: (a.freq ?? 0) / 100, strategy: toServer(a.shares || []) };
  });
  return {
    path: line, seats, actor: node.seat, bb: 1, acts,
    state: { stacks: st.stacks, bets: st.bets, folded: st.folded, allIn: st.allIn, pot: st.pot },
    reach: node.reach ? toServer(node.reach) : null, eq: null, eqr: null, scale: 1,
  };
}

const ALPHABET = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
/** A compact chart of library_spots (charts: true): per action 169 characters, the index in 0-9A-Za-z times 2 %. */
export function decodeChart(chart) {
  if (!chart?.actions?.length) return null;
  return {
    actions: chart.actions.map((a, i) => ({
      ...a, shares: Array.from(String(chart.enc?.[i] || ''), (ch) => Math.min(1, Math.max(0, ALPHABET.indexOf(ch)) * 0.02)),
    })),
  };
}
