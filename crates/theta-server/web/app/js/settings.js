// theta app: the settings every page reads (this browser; the Settings dialog edits them).
//
//   settings.get(key)        the value or its default
//   settings.set(key, value) stores it and tells the listeners
//   settings.on(fn)          fn(key, value) on every change -> off()
//
// Keys (defaults below):
//   autosaveMinutes   how often a Monte Carlo hand on the server is written to its work file
//   equityDisplay     tournaments: 'base' (prize money, $), 'table' (% of the table's equity: the prizes
//                     still in play as 100%) or 'prizes' (% of the regular prizes); chip EV games
//                     always show chips / big blinds. displayArg() gives the API's `display` value
//   confirmLeave      ask before closing or leaving the page while a solve runs or a solve is unsaved
//   threads           worker threads for solves started from the app (0 = all cores)
//   fgsDepth          FGS: hands looked ahead when depth rules are off (1-19; HRC: 1)
//   fgsDepth3way      FGS: three-way pots while the depth is below this (HRC: 1)
//   fgsRulesEnabled   FGS: use the depth rules (by players left) instead of fgsDepth
//   fgsRules          the depth rules as HRC's text "min,max,depth;..." (fgs_depth and nash take it);
//                     null = HRC's '2,4,3;5,7,2;2,10,1' (settingsdialog.js fgsSettings())
//   tracker           the tracker database (settingsdialog.js trackerSettings())
//   rangesLibrary     the saved-ranges file ('' = theta-ranges.json in the theta folder)
//   structuresLibrary the tournament structures file ('' = theta-structures.json in the theta folder)
//   preflopEqr        advanced: show theta's own preflop EQR (GTO Wizard has no preflop EQ / EQR; off by
//                     default, so the preflop viewer shows EV and EQ only)

import { store } from './ui.js';

export const DEFAULTS = {
  autosaveMinutes: 5,
  equityDisplay: 'base',
  confirmLeave: true,
  threads: 0,
  fgsDepth: 1,
  fgsDepth3way: 1,
  fgsRulesEnabled: true,
  fgsRules: null,
  rangesLibrary: '',
  structuresLibrary: '',
  preflopEqr: false,
};

const listeners = new Set();

/** The API's `display` argument for a tournament under the chosen unit. */
export const displayArg = () => ({ table: 'table_equity', prizes: 'regular_prizes' }[settings.get('equityDisplay')] || 'base');

export const settings = {
  get(key) { const v = store.get(`settings.${key}`, undefined); return v === undefined ? DEFAULTS[key] : v; },
  set(key, value) { store.set(`settings.${key}`, value); for (const fn of [...listeners]) { try { fn(key, value); } catch (e) { console.error(e); } } },
  reset(key) { try { localStorage.removeItem(`theta.settings.${key}`); } catch { /* refused */ } for (const fn of [...listeners]) fn(key, DEFAULTS[key]); },
  on(fn) { listeners.add(fn); return () => listeners.delete(fn); },
};
