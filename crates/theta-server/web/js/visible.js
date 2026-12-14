// The part of a Monte Carlo hand's tree that the page holds. A large hand has hundreds of
// thousands of decisions; every result of it (a run, a look during a run, a lock, ..) carries
// only what is on screen, which the server makes at the cost of what it returns (`nodes` of
// load / the live session's /result and /run: README "Server and GUI"):
//
//   the first decision, every open decision of the tree view with the decisions its actions
//   lead to, and the selected decision with those below it and the decisions above it (the
//   line it is on, which the views replay).
//
// Such a result has `selection` { root, decisions, missing }. The hand keeps
//   hand.openRows   Set of the decision paths whose rows the tree view shows (besides the first)
// and the result remembers which decisions it has the children of (result._known) and which
// names reached nothing (result._missing). When the tree opens a row or something else is
// selected, ensureVisible() reads the decisions that are missing and adds them to the result.
//
// Enumerated hands and hands opened for viewing are small and keep whole results.
//
//   isPartial(result)            the result holds a part of the tree
//   visibleNodes(hand)           the `nodes` argument for what is on screen
//   queryNodes                   the `nodes` argument of a call that wants no decision but the first
//   noteRequest(result, nodes)   records what a result was asked for (mclive.js does it)
//   ensureVisible(hand)          reads what is on screen and not in the result yet
//   ensureDecisions(hand, paths, depth)   reads these decisions (and `depth` levels below them)

import { mcView } from './mclive.js';
import { bus, hands, updateHand } from './state.js';

export const isPartial = (result) => !!result?.selection;

const DEPTH = 1;

/** The paths of the lines leading to `path`: "[F, R250, C]" gives "[]", "[F]", "[F, R250]". */
export function prefixes(path) {
  const inner = String(path || '').replace(/^\[|\]$/g, '').trim();
  if (!inner) return [];
  const parts = inner.split(',').map((p) => p.trim());
  const out = ['[]'];
  for (let i = 1; i < parts.length; i++) out.push(`[${parts.slice(0, i).join(', ')}]`);
  return out;
}

export const openRows = (hand) => (hand.openRows ||= new Set());

/** The decisions whose rows are on screen: the first, the open ones under open rows, the selected line. */
function shownDecisions(hand) {
  const root = hand.result?.selection?.root ?? null;
  const open = openRows(hand);
  // A decision under a closed row is not on screen; its rows open again with it.
  const parentOf = parents(hand);
  const visible = (path, seen = 0) => {
    if (path === root || seen > 200) return true;
    const parent = parentOf(path);
    if (parent == null) return true;
    return open.has(parent) || parent === root ? visible(parent, seen + 1) : false;
  };
  const list = [];
  for (const path of open) if (visible(path)) list.push(path);
  const selected = hand.selection?.path;
  if (selected) list.push(...prefixes(selected), selected);
  return list;
}

/** The parent decision of a decision of the result, by the actions of the decisions it holds. */
function parents(hand) {
  const result = hand.result;
  if (!result) return () => null;
  if (result._parents?.nodes !== result.nodes.length) {
    const map = new Map();
    const join = (path, label) => (path === '[]' ? `[${label}]` : `${path.slice(0, -1)}, ${label}]`);
    for (const node of result.nodes) {
      if (node.type !== 'decision' || !Array.isArray(node.actions)) continue;
      for (const action of node.actions) map.set(join(node.path, action.action), node.path);
    }
    Object.defineProperty(result, '_parents', { value: { nodes: result.nodes.length, map }, configurable: true, writable: true });
  }
  const { map } = result._parents;
  return (path) => map.get(path) ?? null;
}

/** The `nodes` argument for what is on screen (0: the first decision, whatever its path). */
export function visibleNodes(hand) {
  const open = [0, ...new Set(shownDecisions(hand))];
  return { open, selected: hand.selection?.path || 0, depth: DEPTH };
}

/** For a call that wants something else (an export, a plot): no decision but the first. */
export const queryNodes = () => ({ open: [], depth: 0 });

/** Records on a result what it was asked for: the decisions it holds the children of. */
export function noteRequest(result, nodes) {
  if (!isPartial(result)) return result;
  const known = new Set();
  const root = result.selection.root;
  if ((nodes.depth ?? 1) >= 1) for (const name of nodes.open || []) known.add(name === 0 ? root : String(name));
  hide(result, '_known', known);
  hide(result, '_missing', new Set((result.selection.missing || []).map(String)));
  return result;
}

function hide(object, key, value) {
  Object.defineProperty(object, key, { value, configurable: true, writable: true, enumerable: false });
}

const running = new Map();

/** Reads the decisions on screen that the result lacks, and adds them to it. */
export function ensureVisible(hand) {
  const result = hand.result;
  if (!isPartial(result)) return;
  if (!result._known) noteRequest(result, { open: [] });
  const wanted = [...new Set(shownDecisions(hand))].filter((p) => !result._known.has(p) && !result._missing.has(p));
  if (wanted.length) ensureDecisions(hand, wanted, DEPTH);
}

/**
 * Reads `paths` (with the decisions `depth` levels below them) and adds them to the hand's
 * result. Resolves once they are there (or could not be read). One request per hand at a time;
 * what is asked for meanwhile follows it.
 */
export function ensureDecisions(hand, paths, depth = DEPTH) {
  const result = hand.result;
  if (!isPartial(result)) return Promise.resolve();
  const busy = running.get(hand);
  if (busy) {
    return busy.then(() => {
      const known = hand.result?._known;
      const left = depth > 1 || !known ? paths : paths.filter((p) => !known.has(p));
      return left.length ? ensureDecisions(hand, left, depth) : undefined;
    });
  }
  const version = hand.version;
  const view = { ...viewArgsOf(hand), nodes: { open: paths, depth } };
  const request = mcView(hand, view).then((part) => {
    if (hand.version !== version || hand.result !== result || !hands.has(hand.id)) return;
    updateHand(hand, { result: merged(result, part, paths, depth) });
  }, (e) => {
    console.error(e);
    // Not asked again until the next result.
    for (const p of paths) result._missing?.add(p);
  }).finally(() => {
    if (running.get(hand) === request) running.delete(hand);
  });
  running.set(hand, request);
  return request;
}

let viewArgsOf = () => ({});
/** detail.js passes its viewArgs() (with the runout of a postflop calculation) here, to keep the modules apart. */
export function setViewArgs(fn) {
  viewArgsOf = fn;
}

/** The result with the decisions of `part` added (the summary stays that of the result). */
function merged(result, part, paths, depth) {
  const have = new Set(result.nodes.map((n) => n.path));
  const next = { ...result, nodes: [...result.nodes, ...part.nodes.filter((n) => !have.has(n.path))] };
  const known = new Set(result._known || []);
  if (depth >= 1) for (const p of paths) known.add(p);
  const missing = new Set(result._missing || []);
  for (const m of part.selection?.missing || []) missing.add(String(m));
  hide(next, '_known', known);
  hide(next, '_missing', missing);
  return next;
}

export function registerVisible() {
  bus.on('hand', (hand) => ensureVisible(hand));
  bus.on('select', (hand) => ensureVisible(hand));
}
