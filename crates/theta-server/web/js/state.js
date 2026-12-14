// Shared state and the event bus. Views never call each other: they change the
// state through the functions here and listen for the events those emit.
//
// Events (bus.on(name, fn) returns a function that unsubscribes):
//   'tabs'              the set of tabs or the active tab changed
//   'hand'   (hand)     something about a hand changed (result, name, file, run, dirty ..)
//   'select' (hand)     the selected node, action or board of a hand changed
//   'status' (text)     a message for the status line
//   'selection' (text)  the selected range and remarks on the selected node of the hand on screen, for the status line
//   'error'  (text)     a failure nobody else shows; the shell raises a toast
//   'prefs'  (key)      a preference changed
//   'recent'            the list of recent files changed
//   'commands'          a command was registered

import { store } from './dom.js';

const listeners = new Map();

export const bus = {
  on(name, fn) {
    if (!listeners.has(name)) listeners.set(name, new Set());
    listeners.get(name).add(fn);
    return () => listeners.get(name).delete(fn);
  },
  emit(name, ...args) {
    for (const fn of [...(listeners.get(name) || [])]) {
      try {
        fn(...args);
      } catch (e) {
        console.error(`listener of "${name}" failed`, e);
      }
    }
  },
};

// ---- preferences: small values kept in localStorage ----

const PREF_DEFAULTS = {
  theme: 'system',
  threads: 0,
  refreshSeconds: 5,
  // Minutes between two writes of an open Monte Carlo hand to its working file (mclive.js).
  autosaveMinutes: 5,
  lastDir: null,
  equityModel: 'chip_ev',
  structureLibrary: null,
  samples: 10,
  targetCi: 5,
  // The preference pages (views/preferences.js describes each).
  singleSamplingJob: true,
  equityDisplay: 'table_equity',
  infoPopup: true,
  fgsRulesEnabled: true,
  fgsRules: '2,4,3;5,7,2;2,10,1',
  fgsDepth: 1,
  fgsDepth3way: 1,
  defaultHandConfig: null,
  rangesLibrary: null,
  importDir: null,
  colors: null,
  confirmLeave: true,
  memoryMonitor: true,
};

export const prefs = {
  get(key) {
    const value = store.get('pie.pref.' + key);
    return value === undefined ? PREF_DEFAULTS[key] : value;
  },
  set(key, value) {
    store.set('pie.pref.' + key, value);
    bus.emit('prefs', key);
  },
};

// ---- recent files ----

export const recent = {
  list: () => store.get('pie.recent') || [],
  add(path) {
    const list = recent.list().filter((r) => r.path !== path);
    list.unshift({ path, time: Date.now() });
    store.set('pie.recent', list.slice(0, 12));
    bus.emit('recent');
  },
  remove(path) {
    store.set('pie.recent', recent.list().filter((r) => r.path !== path));
    bus.emit('recent');
  },
};

// ---- hands: the open calculations, by id (hand.js describes a hand's fields) ----

export const hands = new Map();

export function newHandId() {
  const next = store.get('pie.nextHand') || 1;
  store.set('pie.nextHand', next + 1);
  return 'h' + next;
}

export function addHand(hand) {
  hands.set(hand.id, hand);
  saveSession();
  bus.emit('hand', hand);
  return hand;
}

/** Changes fields of a hand and tells the views. A new `result` bumps hand.version. */
export function updateHand(hand, patch) {
  Object.assign(hand, patch);
  if ('result' in patch) {
    hand.version = (hand.version || 0) + 1;
    hand.tree = null;
  }
  saveSession();
  bus.emit('hand', hand);
}

/** Selects a node (by its path, "[F, R250]") and one of its actions. */
export function selectNode(hand, path, action) {
  if (path != null) hand.selection.path = path;
  hand.selection.action = action ?? 0;
  bus.emit('select', hand);
}

export function removeHand(hand) {
  hands.delete(hand.id);
  saveSession();
  bus.emit('hand-removed', hand);
}

/** The open hands survive a reload: everything but their results, which are read again. */
export function saveSession() {
  const list = [...hands.values()].map((hand) => ({
    id: hand.id, name: hand.name, engine: hand.engine, args: hand.args, notes: hand.notes, file: hand.file,
    work: hand.work, viewer: hand.viewer, dirty: hand.dirty, runOptions: hand.runOptions, history: hand.history,
    ran: hand.engine === 'enumerated' && (hand.result ? hand.result.iterations > 0 : !!hand.ran),
    // An enumerated hand has no file for its results: its session is what brings them back (files.js).
    session: hand.engine === 'enumerated' ? hand.session || null : undefined,
    // The server's live session of it, if the server still has it after a reload (live.js, mclive.js).
    live: hand.live || null,
  }));
  store.set('pie.session', list);
}

export const savedSession = () => store.get('pie.session') || [];

export function setStatus(text) {
  bus.emit('status', text);
}
