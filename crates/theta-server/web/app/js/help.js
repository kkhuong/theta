// theta app: the Help page (#/help; #/help?topic=<id> opens at a topic). Short explanations of
// the ideas behind the settings (written for a player who knows GTO Wizard and has not used HRC or
// PioSolver; from Studio's Learn page), the keyboard shortcuts, and where the documentation is.
//
//   helpPage()            the page
//   TOPICS                { id: { title, text: [..], gtow? } }
//   helpLink(id, label)   a small "?" link to a topic, for forms

import { h } from './ui.js';
import { offeredShortcuts } from './main.js';
import { isPaused } from './paused.js';

export const TOPICS = {
  chipev: {
    title: 'Chip EV',
    text: [
      'Every chip is worth the same. This is what cash games use, and what most GTO Wizard tournament solutions before the final table assume.',
      'Use it for cash games and as the baseline to compare a tournament spot with.',
    ],
  },
  icm: {
    title: 'ICM (Independent Chip Model)',
    text: [
      'Turns stacks into a share of the prize pool. Chips you lose cost more than chips you win are worth, so calling ranges tighten and the covering stacks get to push wider.',
      'It looks only at the stacks now. It does not know the blinds are about to hit the short stack.',
    ],
    gtow: 'GTO Wizard calls this ICM too; its final-table solutions use the same model.',
  },
  fgs: {
    title: 'FGS (Future Game Simulation)',
    text: [
      'ICM plus a look ahead: after this hand the solver plays the next few hands with simple push-or-fold strategies, the blinds moving round the table, and applies ICM after those. A short stack about to pay the big blind is worth less than ICM says; a stack with the button coming is worth more.',
      'Depth is how many hands it plays ahead. Auto depth uses the depth rules (Settings): by HRC\'s defaults 2 to 4 players look 3 hands ahead, 5 to 7 players 2 hands, more players 1. Each level multiplies the work, so FGS takes longer than ICM.',
      'FGS works on one table with the whole field at it (final tables, sit-and-gos, the last table of a satellite).',
    ],
    gtow: 'FGS is HRC\'s model. The GTO Wizard solutions you know are ICM or chip EV, so expect FGS ranges to differ most for short stacks just before the blinds.',
  },
  satellite: {
    title: 'Satellite (flat payouts)',
    text: [
      'N equal prizes: everyone in the top N gets the same seat, everyone else gets nothing. It is ICM with N equal payouts, and that makes it the most extreme ICM there is: once you are near a seat, losing chips costs far more than winning them gains.',
      'A big stack near the bubble should almost never call an all-in; a medium stack should fold hands as strong as QQ against a covering stack. The bubble factors (Tools) show by how much.',
      'Equities are shown as the chance of winning a seat.',
    ],
  },
  bubble: {
    title: 'Bubble factor and risk premium',
    text: [
      'Bubble factor: how much more losing an all-in hurts than winning it helps, in prize money. 1.0 is chip EV. 2.0 means a loss costs twice what a win gains.',
      'Risk premium: the extra equity you need, above chip-EV pot odds, to call an all-in. If pot odds say 40% and the risk premium is 12%, you need 52%.',
      'Read the grid as: row player calling an all-in from the column player.',
    ],
  },
  pko: {
    title: 'PKO and KO bounties',
    text: [
      'Progressive knockout: when you bust a player you collect part of their bounty (usually half) in cash and the rest goes onto your own head. Plain knockout: the whole bounty is paid at once.',
      'Bounties make calling wider when you cover the all-in player, because winning pays the bounty on top of the ICM equity.',
    ],
  },
  mystery: {
    title: 'Mystery bounties',
    text: [
      'A mystery bounty pays a random envelope from a draw. The solver counts each knockout as a fixed bounty worth the average envelope still in the draw: the money left in the envelopes divided by the envelopes left, the same on every player (it does not grow on the winner\'s head as a PKO bounty does).',
      'That is exact for expected value, which is what the strategy depends on; it ignores the variance of the draw.',
    ],
  },
  engines: {
    title: 'Push or fold vs. full tree',
    text: [
      'Push or fold: every player can only fold or go all-in. The solver works the exact equities of every hand class, so the answer is exact and takes seconds. Right for about 15 big blinds and less.',
      'Full tree (Monte Carlo): real raise sizes, calls and play after the flop. The solver deals millions of random hands and learns from them; the answer gets better the longer it runs. Use it for deeper stacks or to see what happens after a min-raise.',
    ],
    gtow: 'GTO Wizard shows solutions someone already computed. Here you compute your own spot, with your stacks, which takes from seconds (push or fold) to minutes (full tree).',
  },
  montecarlo: {
    title: 'Monte Carlo sampling and the CI',
    text: [
      'The solver keeps dealing random hands and adjusting the strategies. Samples are the hands dealt so far.',
      'The convergence indicator (CI) measures how much the strategies still moved lately. Lower is better: below about 10 the preflop ranges are usable, below 2 they hardly change any more. Small frequencies (a hand mixed at 5%) are noise until the CI is low.',
      'Stop when the CI is low enough for your purpose; you can continue the same calculation later.',
    ],
    gtow: 'A GTO Wizard solution is finished before you open it. Here you see it while it is being made: early numbers are rough.',
  },
  exploit: {
    title: 'Exploitability',
    text: [
      'How much the best counter-strategy could win against the solution, as a share of the prize pool or in big blinds (postflop: in percent of the pot). Near zero means the solver has found the equilibrium.',
    ],
  },
  abstraction: {
    title: 'Abstraction (buckets)',
    text: [
      'In a full preflop tree there are too many hands and boards after the flop to give each its own strategy. The solver groups hands of similar strength on a street into buckets (by default 1024 on the flop, 256 on the turn and river) and plays every hand of a bucket the same way.',
      'So the postflop strategies of a full tree are approximate. For an exact postflop strategy of one spot, use "Flop after Call" to open it on the Postflop page, or export it to PioSolver.',
    ],
    gtow: 'GTO Wizard\'s postflop solutions are solved per board; a Monte Carlo full tree is a whole-hand approximation that gets the preflop right with realistic postflop play behind it.',
  },
  pio: {
    title: 'Pio export',
    text: [
      'Writes a 2-way postflop spot (pot, stacks, both ranges as they reach the flop, and what the final stacks are worth under the equity model) as a file PioSolver can start from.',
      'It needs a pot with exactly two players and chips behind on the flop: pick a decision after a raise and a call.',
    ],
  },
  evs: {
    title: 'EV numbers',
    text: [
      'EV vs fold: what playing a hand this way gains over folding it, from the moment of the decision. Positive means better than folding.',
      'In tournaments EV is in prize money ($) or in percent of the prizes in play (Settings: tournament equity as table equity or regular prizes). In cash games it is in big blinds.',
      'The chip EV comparison runs the same spot with every chip worth the same: the difference is what ICM (or FGS) changes.',
    ],
  },
  eqr: {
    title: 'EV, EQ and EQR',
    text: [
      'EQ (equity): a hand\'s raw equity against the other player\'s range at this node, weighted by how often he still has each hand here, with card removal. It is the share of the pot the hand wins if the rest of the board is dealt with no more betting. A range\'s EQ is the average over its hands, weighted by reach.',
      'EV: what the hand is worth from this node on, in big blinds (prize money under ICM). theta counts it the way PioSOLVER does: the chips the hand ends with from the pot, minus every chip it puts in from the start of the spot. So chips a player has already bet earlier in this spot count as spent: at the root, and for a player who has not put chips in since, it is exactly the hand\'s share of the current pot.',
      'EQR (equity realisation) = EV as a share of the pot / (EQ x P). EV as a share of the pot is the EV plus what the player has put in since the start of the spot. 100% means the hand wins exactly its equity share; more than 100% overrealises (position, playability, fold equity), less underrealises. Example: pot 10 with no bet outstanding, a hand with 40% EQ has a fair share of 4; if its EV as a share of the pot is 3.2 its EQR is 3.2 / 4 = 80%.',
      'P is the pot as GTO Wizard counts it: the pot when the street began, plus the player\'s own chips on this street, plus those chips once more when he faces a bet. With no bet outstanding (the first decision of a street, after a check) P is the whole pot. Facing a bet, the bet still to call is left out; the bettor\'s P leaves out the other player\'s chips on the street. After a re-raise, the re-raiser\'s chips from before it count once more: in general P = the street\'s starting pot + your chips on the street + your chips on it when you last decided.',
      'Facing a bet, an example: Ks7d2c river, pot 8.5. BTN bets 4.3 (pot 12.8). BB facing the bet: P = 8.5 (nothing of his own in yet on the river); his range has EV 2.15 and EQ 35.4%, so EQR = 2.15 / (0.354 x 8.5) = 71% (over the whole pot of 12.8 it would read 47%). BTN: P = 8.5 + 4.3 = 12.8. If instead BB bets 1.7 and BTN raises to 10.6 (pot 20.8): BB facing the raise has P = 8.5 + 2 x 1.7 = 11.9, BTN P = 8.5 + 10.6 = 19.1. If the BB then re-raises to 36.5: BB P = 8.5 + 36.5 + 1.7 = 46.7, BTN facing it P = 8.5 + 2 x 10.6 = 29.7.',
      'A hand with EQ 0 (or that cannot reach the node) has no EQR: it shows –. A range\'s EQR is its EV as a share of the pot over (its EQ x P), so bluffs that win the pot without equity raise it.',
      'Under ICM the EV is in prize money, which has no share of the pot: EQR is taken from the chip EV of the same strategies, shown beside it in bb. Where there is no chip EV, EQR does not exist and is not shown.',
      'Preflop: EQ is the all-in equity against the other players still in the hand (one or two of them; their ranges as they arrive at the decision). GTO Wizard has no preflop EQ or EQR, and theta shows no preflop EQR unless Settings > Advanced > Show EQR before the flop is on. theta\'s own preflop EQR is the EV against folding (under chip EV folding keeps your stack, so that is your share of the pot) over (EQ x the whole pot). It needs chip EV and a decision where you can fold.',
    ],
    gtow: 'These are GTO Wizard\'s EV, EQ and EQR. GTO Wizard shows EV as the share of the current pot everywhere; theta\'s EV is the same at the root, and lower by the chips the player has already put in since the root (after a bet and a call on the flop, both players\' turn EVs are lower by that bet). EQR adds those chips back and uses GTO Wizard\'s pot P, so it is the same number in both (checked on GTO Wizard\'s library river nodes).',
  },
  rake: {
    title: 'Rake',
    text: [
      'The share of each pot the house takes, up to a cap. No flop, no drop: pots that end before the flop are not raked, which is how most card rooms work.',
      'Rake tightens opening and calling ranges a little, mostly in small pots.',
    ],
  },
  caps: {
    title: 'Bet caps (spread and capped games)',
    text: [
      'Some card rooms limit the largest bet (for example $300) and the number of raises per street (for example 3). The solver then never bets more than the cap, and after the last raise allowed a player can only call or fold.',
    ],
  },
  review: {
    title: isPaused('myHands') ? 'Quick analyze' : 'Quick analyze and My hands',
    text: [
      'Looks at every hand in which you went all-in, called an all-in or folded to one, with at most 3 players in the pot and stacks within the limit you set, and compares your play with the push-or-fold equilibrium for those stacks under ICM.',
      'EQ diff is what your play won or lost against the alternative, in percent of the prize pool. A small negative number is a close spot; a large one is a real mistake.',
      ...(isPaused('myHands') ? [] : ['My hands also grades 2-way postflop decisions against exact flop solves.']),
    ],
  },
};

/** A small "?" link to a topic of the Help page. */
export function helpLink(id, label = '?') {
  return h('a', { class: 'help-q', href: `#/help?topic=${id}`, title: `Help: ${TOPICS[id]?.title || id}`, 'aria-label': `Help: ${TOPICS[id]?.title || id}` }, label);
}

const DOCS = [
  ['USAGE.md §14', 'docs/USAGE.md', 'The task guide: every page of this app, the operations and the theta command.'],
  ['GUI.md', 'docs/GUI.md', 'How the app is designed: the colours, the keys, what each screen does.'],
  ['agents.md', 'docs/agents.md', 'The HTTP API and the MCP server, for scripts and AI agents.'],
  ['README.md', 'README.md', 'What theta is, installing it, updates.'],
];

export function helpPage() {
  const topicFromHash = () => new URLSearchParams(location.hash.split('?')[1] || '').get('topic');
  const toc = h('nav', { class: 'help-toc', 'aria-label': 'Topics' },
    h('div', { class: 'sec-t' }, 'Topics'),
    h('ul', null, Object.entries(TOPICS).map(([id, t]) => h('li', null, h('a', { href: `#/help?topic=${id}` }, t.title)))),
    h('div', { class: 'sec-t' }, 'More'),
    h('ul', null, h('li', null, h('a', { href: '#/help?topic=keys' }, 'Keyboard shortcuts')), h('li', null, h('a', { href: '#/help?topic=docs' }, 'Documentation'))));
  const topics = Object.entries(TOPICS).map(([id, t]) => h('section', { class: 'help-topic', id: `help-${id}`, tabindex: -1, 'aria-labelledby': `help-${id}-t` },
    h('h2', { id: `help-${id}-t` }, t.title),
    t.text.map((p) => h('p', null, p)),
    t.gtow ? h('p', { class: 'help-gtow' }, h('b', null, 'Coming from GTO Wizard: '), t.gtow) : null));
  const keys = h('section', { class: 'help-topic', id: 'help-keys', tabindex: -1 },
    h('h2', null, 'Keyboard shortcuts'),
    offeredShortcuts().map(([group, list]) => [h('h3', { class: 'sec-t' }, group), h('div', { class: 'keys' }, list.map(([k, d]) => [h('span', null, ...k.split(' ').map((x) => (x === '+' || x === '–' || x === '/' ? ` ${x} ` : h('kbd', null, x)))), h('span', null, d)]))]));
  const docs = h('section', { class: 'help-topic', id: 'help-docs', tabindex: -1 },
    h('h2', null, 'Documentation'),
    h('p', null, 'The documents come with theta, in the docs folder of its source (github.com/kkhuong/theta):'),
    h('dl', { class: 'help-docs' }, DOCS.map(([t, path, d]) => [h('dt', null, h('a', { href: `https://github.com/kkhuong/theta/blob/main/${path}`, target: '_blank', rel: 'noopener noreferrer' }, t)), h('dd', null, d)])),
    h('p', { class: 'small muted' }, 'Everything the app does runs in theta-website on this machine; the documentation links are the only pages it opens elsewhere.'));
  const body = h('div', { class: 'help-body' }, h('h1', null, 'Help'), topics, keys, docs);
  const el = h('div', { class: 'page' }, h('div', { class: 'help' }, toc, body));
  const jump = () => {
    const id = topicFromHash();
    if (!id || !/^[a-z0-9]+$/.test(id)) return;
    const target = el.querySelector(`#help-${id}`);
    if (!target) return;
    target.scrollIntoView?.({ block: 'start' });
    target.focus?.({ preventScroll: true });
    for (const s of el.querySelectorAll('.help-topic.on')) s.classList.remove('on');
    target.classList.add('on');
  };
  const onHash = () => { if (/^#\/help/.test(location.hash)) jump(); };
  window.addEventListener('hashchange', onHash);
  setTimeout(jump, 0);
  return { el, dispose: () => window.removeEventListener('hashchange', onHash) };
}
