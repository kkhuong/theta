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
//   libraryFolder     the Sims Library's own folder ('' = library in the theta folder: index.json, favourites.json)
//   libraryReference  the Library's reference folders (Range Library packs, saved GTOW / Octopi trees; read-only)
//   preflopEqr        advanced: show theta's own preflop EQR (GTO Wizard has no preflop EQ / EQR; off by
//                     default, so the preflop viewer shows EV and EQ only)
//   studyMode         'default' (exact solves, the default) or 'fast' (fast answers for a tournament break: looser
//                     accuracy, a simpler tree where needed, the accuracy reached shown, an Exact button);
//                     remembered per device (this browser). docs/GUI.md, "Fast mode and Default mode"
//   accuracyOf        when a two-player solve is exact enough: 'largest gain' (each player's mistake within the accuracy,
//                     the default) or 'mean gain' (their average); in every call through stoprule.js

import { store } from './ui.js';
import { keptIn, LARGEST, MEAN } from './stoprule.js';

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
  libraryFolder: '',
  libraryReference: [],
  preflopEqr: false,
  studyMode: 'default',
  accuracyOf: LARGEST,
};

/** By which rule two-player solves stop (`accuracy_of`). */
export const stopRule = () => (settings.get('accuracyOf') === MEAN ? MEAN : LARGEST);
keptIn(stopRule);

/** The study mode as the API takes it (`mode` of postflop_solve and nash). */
export const studyMode = () => (settings.get('studyMode') === 'fast' ? 'fast' : 'default');

const listeners = new Set();

/** The API's `display` argument for a tournament under the chosen unit. */
export const displayArg = () => ({ table: 'table_equity', prizes: 'regular_prizes' }[settings.get('equityDisplay')] || 'base');

export const settings = {
  // A device that stored studyMode "break" (Break mode, renamed Fast mode on 2026-12-17) reads it as "fast"; "home" (Home mode, renamed Default mode on 2026-12-17) as "default".
  get(key) { const v = store.get(`settings.${key}`, undefined); if (key === 'studyMode') { if (v === 'break') return 'fast'; if (v === 'home') return 'default'; } return v === undefined ? DEFAULTS[key] : v; },
  set(key, value) { store.set(`settings.${key}`, value); for (const fn of [...listeners]) { try { fn(key, value); } catch (e) { console.error(e); } } },
  reset(key) { try { localStorage.removeItem(`theta.settings.${key}`); } catch { /* refused */ } for (const fn of [...listeners]) fn(key, DEFAULTS[key]); },
  on(fn) { listeners.add(fn); return () => listeners.delete(fn); },
};
