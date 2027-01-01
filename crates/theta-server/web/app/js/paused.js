// theta app: the features that are hidden for now, each with one switch. Every page that would offer one asks here.
//
// Why: My hands and player models have known faults and nobody works on them now (the owner, 2027-01-01); the solver comes first.
// To bring one back: set its switch to false. Everything of it is there again as it was: nothing was deleted, and what people
// saved (hands, reviews, models, the models on seats, the settings) was kept. The command line, the API and nodelocks never ask here.
// The docs and the agent's skill say it in a sentence each, to take out then; in theta/:
//   grep -rnE 'known faults|paused with My hands|js/paused\.js|paused for now' README.md docs skills

/** @typedef {'myHands' | 'playerModels'} Feature */

/** true: hidden. @type {Record<Feature, boolean>} */
export const PAUSED_FEATURES = {
  myHands: true, // the My hands page, and Practice, which deals only decisions of a My hands review
  playerModels: true, // the Models page, models on seats before the flop, Play as model, flop reports against a model
};

/** @param {Feature} feature */
export const isPaused = (feature) => PAUSED_FEATURES[feature];

export const MODELS_PAUSED = 'Player models are paused for now.';

/** The pages of these features (by address, #/hands) and what each says while it is paused.
 *  @type {Record<string, { feature: Feature, text: string }>} */
export const PAGES_OF_FEATURES = {
  hands: { feature: 'myHands', text: 'My hands is paused for now. Your saved hands are kept.' },
  practice: { feature: 'myHands', text: 'Practice is paused for now: it deals the hands of My hands, which is paused too. Your saved hands are kept.' },
  models: { feature: 'playerModels', text: `${MODELS_PAUSED} Your saved models are kept.` },
};

/** The operations of these features. The server runs them as before; the API console does not list them while they are paused.
 *  @type {Record<Feature, string[]>} */
export const OPERATIONS_OF_FEATURES = {
  myHands: ['my_hands', 'practice_round', 'practice_grade', 'practice_score'],
  playerModels: ['model_list', 'model_get', 'model_save', 'model_copy', 'model_delete', 'model_from_vault', 'preflop_trust', 'postflop_play_as_model'],
};

/** @param {string} name */
export const isOperationPaused = (name) => Object.entries(OPERATIONS_OF_FEATURES).some(([feature, names]) => names.includes(name) && isPaused(/** @type {Feature} */ (feature)));

/** What the page says instead of itself, or null when it is not paused. @param {string} page its address without #/ */
export function pausedPageText(page) {
  const of = PAGES_OF_FEATURES[page];
  return of && isPaused(of.feature) ? of.text : null;
}

/** The address of a page for a link to it, or null while it is paused: then there is no link. Every link to one of PAGES_OF_FEATURES asks here.
 *  @param {string} page */
export const linkTo = (page) => (pausedPageText(page) ? null : `#/${page}`);
