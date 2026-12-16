// theta app: the settings every page reads (this browser; the Settings dialog edits them).
//
//   settings.get(key)        the value or its default
//   settings.set(key, value) stores it and tells the listeners
//   settings.on(fn)          fn(key, value) on every change -> off()
//
// Keys (defaults below):
//   autosaveMinutes   how often a Monte Carlo hand on the server is written to its work file
//   equityDisplay     tournaments: 'table' (share of the table's prize money) or 'prizes' (in the
//                     prizes' unit, $); chip EV games always show chips / big blinds
//   confirmLeave      ask before closing or leaving the page while a solve runs or a solve is unsaved
//   threads           worker threads for solves started from the app (0 = all cores)
//   fgsDepth          FGS: hands looked ahead when depth rules are off (1-19)
//   fgsDepth3way      FGS: three-way pots from this depth on (0 = never)
//   fgsRulesEnabled   FGS: use the depth rules (by players left) instead of fgsDepth
//   fgsRules          [{ players, depth }] the depth rules, most players first (HRC's defaults)
//   rangesLibrary     the saved-ranges file ('' = theta-ranges.json in the theta folder)
//   structuresLibrary the tournament structures file ('' = theta-structures.json in the theta folder)

import { store } from './ui.js';

export const DEFAULTS = {
  autosaveMinutes: 5,
  equityDisplay: 'table',
  confirmLeave: true,
  threads: 0,
  fgsDepth: 2,
  fgsDepth3way: 0,
  fgsRulesEnabled: true,
  fgsRules: null,
  rangesLibrary: '',
  structuresLibrary: '',
};

const listeners = new Set();

export const settings = {
  get(key) { const v = store.get(`settings.${key}`, undefined); return v === undefined ? DEFAULTS[key] : v; },
  set(key, value) { store.set(`settings.${key}`, value); for (const fn of [...listeners]) { try { fn(key, value); } catch (e) { console.error(e); } } },
  reset(key) { try { localStorage.removeItem(`theta.settings.${key}`); } catch { /* refused */ } for (const fn of [...listeners]) fn(key, DEFAULTS[key]); },
  on(fn) { listeners.add(fn); return () => listeners.delete(fn); },
};
