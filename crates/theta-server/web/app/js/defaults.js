// theta app: the numbers a form starts with or a blank field stands for, each written here only.

/** The solver's own defaults: tests/defaults.rs fails when one is no longer the solver's. */
export const SOLVER = {
  // Before the flop: iterations of an enumerated solve, deals of a sampled one (Fast mode's), hands and deals of the reports on it.
  iterations: 300, deals: 1_000_000, fastDeals: 250_000, statHands: 100_000, bunchingSamples: 1_000_000, handsPerFile: 5000,
  geo: 66, allinThreshold: 40, addAllinSpr: 7, // a tree's: bets after the flop in % of the pot, when a raise is all-in (%), below which SPR all-in is added
  // 2-way after the flop: accuracy in % of the pot and iterations at most, on a flop and later; Fast mode's accuracy; a street without sizes.
  flopAccuracy: 0.05, laterAccuracy: 0.5, flopIterations: 2000, laterIterations: 1200, fastAccuracy: 1.5, sizes: { bet: '33,75', raise: '60', cap: 4 },
  multiway: { iterations: 1000, accuracy: 0.3, cap: 4, roundTo: 1 },
  reportAccuracy: 1.5,
  review: { pushBb: 15, flops: 12, accuracy: 1.5, iterations: 200 },
};

/** The number of hands of a sampled preflop solve that stands for "until it has settled": the solver stops by itself (it is asked with no number). */
export const UNTIL_SETTLED = 0;
/** What the app says of it beside every choice of a number of hands. */
export const UNTIL_SETTLED_HELP = 'Settled: nobody can gain much and the frequencies stand still. Threads never deal alike, so the same solve can take half or twice the hands next time.';

/** Where the app asks for something else than the solver's default, or the solver has none. */
export const APP = {
  deals: 10_000_000, cashIterations: 150, // deals where a number is needed: the most under a CI to stop at, each round that finds the ranges for exact flop values (the solver: 1,000,000 and 300)
  cap: 2, blankCap: 3, multiwayRoundTo: 0.01, // bets and raises a street: the form's, and of a field left blank (the solver: 4; 1 chip)
  furtherIterations: 300, exportHands: 100_000, // (the solver: 0 and 100)
  otherBets: '33, 125', otherRaises: '50, 100', // "Try a size", % of the pot
  open: 2.2, cashOpen: 3, threeBet: 3, // the quick tree: bb and times (the solver: 2.3 and 2.5)
};
