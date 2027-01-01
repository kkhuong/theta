# WSOP Badugi: design note (2026-12-29)

Status: in progress (2026-12-30). Ranking, rules, an exact heads-up last-round solver and heads-up Play against an approximate bot exist. A sampled full-hand solver runs with cuts, reports a best-response estimate, and can play as the bot. This file is the design the build follows. Keep it current with the work.

Hold'em engines stay hold'em. Badugi is a new game beside them.

## How to read this

- **People:** start at Goal, then WSOP rules, then Visual layout.
- **Agents building a slice:** read Development progress, Remaining roadmap, Landing, then the section for that slice. Do not start a later slice until the current one's tests pass.
- **Correctness:** a result is right when the checks in "How we know a result is correct" pass. No public Badugi solver is the definition of correct.

```mermaid
flowchart LR
  rules[WSOP rules]
  rank[Badugi ranking]
  hu[Heads-up solver]
  play[HU Play vs bot]
  six[6-max approximation]
  mtt[MTT / ICM]
  rules --> rank --> hu --> play --> six --> mtt
```

## Development progress

Updated 2026-12-30. Work lives on branch `badugi-solver`.

| Slice | State | What exists |
|---|---|---|
| Design note and time-estimate notes | Done | This file; `results/badugi_time_estimate_2026-12-29/` |
| Badugi ranking in `theta-cards` | Done | `crates/theta-cards/src/badugi.rs`: evaluate, parse, deal, draw, showdown. Exhaustive check of all 270,725 hands against a second ranking. |
| WSOP rules engine (`theta-draw`) | Done | Deal, blinds, limit bets, cap, draws, burn, reshuffle, showdown, side pots. 2 to 8 seats; 9 refused. |
| Last-round solver | Done | `last_round.rs`: discounted CFR on all 270,725 hands, exact card removal. Checked by a spot with a known answer, a pair-by-pair checker of values and exploitability, a zero-sum check, and a walk of the tree beside the rules engine. |
| Tiny exact game | Done | `referee.rs` (test-only): the last two betting rounds and the last draw on a short deck, every replacement enumerated, perfect recall. Tree and payoffs are read off the rules engine. Checked by a hand-computed draw spot, by carrying a `LastRound` strategy over and matching its value and exploitability, and by trying every pure strategy. `TinyGame::profile_from` grades any outside strategy on the exact tree. A harder 16-deal game found that skipping unreached branches left stale averages; fixed. |
| Full-hand HU solver | Working, grouped | Two trainers behind one interface (`solve/strategy.rs`). `ranges`: both whole ranges a pass, hands grouped by live cards and draw (1,145 kinds); near what the grouping allows where lines are kept apart (0.33% of the pot, one draw left), and 1.5 chips a hand ahead of the other after the same time. `pairs`: dealt pairs, any grouping, graded on the tiny exact game. Lines that reach the same pot and latest draw counts share rows, which costs about 0.5% of the pot: the next thing to mend. `results/badugi_ranges_2026-12-31`. |
| Heads-up Play vs a bot | Working, approximate | Tools › Badugi. Stacks 200, blinds 5/10, limits 10/20, cap off. Quick bot or blueprint bot, and a review after each hand. Hold'em Play is unchanged. |
| Public operations | Done | Ranking ops plus `badugi_solve_last_round` and `badugi_play_*`, including `badugi_play_review` |
| Tables folded to two players | In the engine | `Sampler::from_hand` solves the rest of any 3 to 8 seat hand once two players remain, with given ranges (`Deals::Ranges`), the raise cap, and the folded chips in the pot. Payoffs and order are checked against the rules engine. `bunching: none`. No 6-max pre-draw ranges exist yet, so callers supply ranges. Three or more live players are refused. |
| Whole-range tables | In training, not graded yet | `table.rs`: two to six players, any stacks, side pots and ties checked by counting. The deep three-player hand is in training; six players take about 7 GB with the crowd grouped. Study reads them once a file is there. |
| Sampled 3-way | In the engine, early | `multiway.rs`: sampled CFR for three players, side pots checked against the rules engine. Training can run in batches on several threads. On tiny 3-way games an exact best response gains under 0.1 chips after training, and a sampled best-response estimate tracks that exact gain. On the full deck after the burn rule, three draws, 100 chips, 100 buckets, at most two cards drawn and three bets: after 6 M iterations the largest seat gain is 0.14 ± 0.09 chips per hand. Other table sizes are refused. |
| 6-max / MTT | Not started | Approximation only; never claimed as exact |

Fixed on 2026-12-30: the solver weighted one player's value by the other player's strategy for the same hand index, so values did not sum to zero and air bluffed 100% of the time in the textbook spot. Play moved the human to the button seat every hand and forgot the action just taken. Tied hands could fail to split, and betting could continue after an all-in call.

### What Play does today

**Blueprint bot** (`bot: "blueprint"`, the default on the page; `blueprint.rs`).

- One solve of the whole hand at 200 chips, 20,000 passes of the range trainer, in the background on first use, kept in `<cache>/badugi/`. A fingerprint of the tree, groups and draw menus refuses a stale file. The quick bot plays until training ends.
- Bets before the last round and all draws follow the blueprint. Ranges follow its strategy. The last round is re-solved exactly from those ranges.
- Earlier rounds are not re-solved: the only re-solve available there assumes a check-down.
- Decisions are matched by round, chips in, actions taken and latest draw counts, so other stack sizes use the same blueprint. A line outside its tree (a fifth bet, four cards drawn, a short all-in) hands the rest of that hand to the quick bot, and the page says so.
- The page shows the measured lower bound on the blueprint's exploitability. The post-burn split 8 M blueprint's warm-started responder wins 0.295 ± 0.053 chips per hand. A 3,200-deal match against the quick bot, each deal played twice with the cards swapped, reads −0.87 ± 0.64 chips per hand. The error bar still covers zero.

**Review** (`badugi_play_review`). For each decision: the solver's strategy, the value of each option in chips, and the loss against the best. Blueprint values come from 4,000 play-outs against the bot's range and carry a sampling error. A decision counts as good when the solver takes it at least 10% of the time or the loss is within 0.5 chips or twice the sampling error, and then shows no loss. A discard the blueprint does not offer is marked as outside its choices.

**Quick bot** (`bot: "quick"`, the default of the operation).

- **One solve per betting round.** The tree comes from the rules state, blinds included, and the bot follows the real line through it. The tree allows four bets per round. A raise past that makes the bot re-solve from there.
- **Ranges.** Both start as a full deal. Each bet multiplies the actor's range by its strategy. Each draw moves the range through that many replacement cards. 3% of the weight ignores the model, so an unexpected action still leaves a range.
- **Last round.** Exact CFR, 20 to 40 iterations, stopping under 1% of the pot.
- **Draw table** (`draw_solver.rs`). For each of the 16,432 suit classes and for 0 to 3 draws left: the expected showdown score $s \in [-1, 1]$ (win minus loss) against the hands that reach showdown when everyone draws for showdown value. One- and two-card draws are enumerated; three-card draws are sampled. Built once per process in about 2 s.
- **Earlier rounds.** The same CFR, 20 iterations, with every leaf valued as a check-down. For hands $i$ and $j$ and a pot $P$:

$$v(i, j) = \tfrac{P}{2}\, k\,(s_i - s_j)$$

  where $k$ is fitted by simulation and comes out near 1. Later betting is ignored, so the bot plays wide and has no reason to protect a checking range.
- **Draws.** The bot and the hint pick the discard with the best expected score, keeping the player's own earlier discards out. On the last draw the score is against the opponent's current range. The bot never snows.
- `bunching: none`. Its draws are not reviewed.

## Remaining roadmap

Each item is a thin slice. Land by pull request on `kkhuong/monorepo`. Do not mix a hold'em refactor into a Badugi slice.

1. Improve the sampled solver where measurements ask for it. Split buckets are on: they won about 0.67 chips per hand on three draws, and the limped last-round line fell from 27.46% of the pot to 4.79%. Still open: price the other cuts on three draws. `bunching: none` until bunching is built, and say so.
2. Play: a long match of the blueprint against the quick bot, a current-round re-solve before the last round that is better than the blueprint, blueprints for more stack sizes, and the Draw × Strength map in review. Hold'em Play goldens unchanged.
3. Threads and a best-response estimate for the sampled 3-way solver are in the engine. Full-deck 3-way accuracy is not measured. Then abstracted sampled 6-max, only if 3-way passed.
4. MTT: ICM on top, bracelet 6-max preset, raise cap tied to players remaining. Confirm 2026 opening blinds before baking a preset.
5. Docs that match what shipped: README, USAGE, agents, generated operations, Play reference, saves.

Out of this roadmap until asked: nodelocks, GPU kernels, 9-max, other draw games.

## Landing beside other work

Other agents are working on Theta. Badugi lands in thin slices, from a slot, with as little shared-file change as possible.

Work in a permanent slot, not in `~/Code`. `scripts/slot.sh start SLOT BRANCH origin/main` gives `~/code-wt-theta-SLOT` and its own build folder. Build and test with `scripts/slot.sh run SLOT -- cargo ...`. While working, `scripts/test-affected.sh`. Do not commit or push in `~/Code` by hand.

This Badugi work lands by pull request on the private monorepo `kkhuong/monorepo`, not by the local merge train, so other agents' `integrate.sh` runs do not take the branch. The public mirror `github.com/kkhuong/theta` is a split of `theta/` after main moves; do not open the Badugi PR there. After a PR merges, local `main` and the mirror catch up the usual way.

Start each slice from current `origin/main`. Local `main` can sit behind. Rebase the slot onto `origin/main` before every queue. A conflict is fixed in the slot, then queued again.

Most Badugi code is new files: `crates/theta-draw/`, `docs/design/badugi.md`, `docs/reference/badugi.md`, `results/badugi_*`. New files rarely conflict.

Touch a shared file only when that slice needs it, and keep the edit small:

| Shared place | When | Conflict risk |
|---|---|---|
| `crates/theta-cards` | Badugi evaluator and 4-card index, as a new module | Low, if hold'em card code stays untouched |
| `Cargo.toml`, `Cargo.lock`, `scripts/check-arch.sh` | New crate `theta-draw` | Medium: one-line member and layer rows |
| `crates/theta-runtime/src/poker.rs` | When a Badugi file may open | Medium: today it refuses `badugi` by name |
| `docs/USAGE.md`, `docs/operations.md`, API, CLI goldens | First public operation | High: these files move often, and they raise the merge tier to code |
| `theta-study`, `theta-play`, `theta-save`, GUI | Study, Play, saves | High: other agents work here now |
| `theta-postflop`, `theta-preflop` kernels | Never for Badugi rules or CFR | Do not edit |

Land in this order, each slice on its own branch:

1. Design note and estimate notes. Docs tier. Builds nothing.
2. Badugi evaluator in `theta-cards`, with brute-force tests. Hold'em answers unchanged.
3. New crate `theta-draw`: WSOP rules, draws, reshuffle, cap. No API yet.
4. Last-round solver and checker, still inside `theta-draw`.
5. Full-hand sampler, still inside `theta-draw`.
6. API, saves, Play, USAGE, GUI. Last, after a rebase onto the latest `origin/main`.

The owner asked on 2026-12-29 for something tryable in the GUI before the solver. The ranking tryout (Tools › Badugi, four ranking operations) therefore landed before `theta-draw`. It does not claim a solve.

Words (owner, 2027-01-01): **N-max** is how many players are dealt in, **N-way** how many are left in the pot after the betting before the first draw. 2-max is heads-up; a 2-way pot can come from any table. Each table size is trained by itself, and its training holds all its smaller pots.

Stacks (owner, 2027-01-01): tournaments start at about 40,000 chips with limits 100/200. With four bets a round a player can put in at most 24 big blinds, so in chips every deeper stack plays alike: train one deep strategy per table size, then short stacks apart. There is no ICM yet; with it depth matters again. It belongs where a finished hand becomes winnings (`TableTrainer::settle`): each way the pots can go gives final stacks, and those a prize value. Planned after the larger tables.

Where study lives: the owner wants Badugi study under **Sims**, beside the Hold'em sims, not under Tools (2027-01-01). The page stays a Tools tab until the branch is merged, then moves. Mock-ups show it under Sims.

Do not mix a hold'em refactor into a Badugi slice. Do not reformat a shared file. Do not leave the design note untracked on the main checkout: it belongs on the Badugi branch.

A slice that only adds `theta-draw` and its tests can pass `test-affected.sh` without rebuilding the hold'em engines' dependents beyond the new crate. A slice that edits `USAGE.md` or the API waits for the code-tier gates.

## Goal

Match WSOP Badugi: fixed-limit triple draw, 4 cards, 3 draws, bracelet tables of 6, rules that still accept 2 to 8. First ship heads-up solving and Play vs a bot. Then 3-way to 6-way, then 7 and 8. Refuse 9 with a reason.

## WSOP rules the code must implement

- Deal 4 cards face down, starting at the small blind. Button, SB, BB. Bracelet preset: no ante.
- Blind posting: same as other WSOP button games. With 3 or more players, the seat left of the button posts the small blind and the next seat posts the big blind. Small blind is half the big blind. Big blind equals the small bet. Blinds are live. Pre-draw action starts left of the big blind. After each draw, the first remaining player left of the button acts first. Heads-up, the button posts the small blind and acts first pre-draw; the other player posts the big blind and acts first after each draw. Tournament play uses a dead button. A short stack posts what it has and is all-in. The 2026 bracelet event posted no ante.
- Four betting rounds, three draws. A player may stand pat or replace 0 to 4 cards. Draw counts are public. The dealer burns one card after every live player has discarded or stood pat, then deals replacements. A pat round still burns one card.
- Best hand: A-2-3-4, four suits. Aces low. Straights and flushes do not count. Same-size hands compare high card down. Suits never break a tie; identical ranks split.
- Limit: small bet on the first two betting rounds, big bet on the last two. Big blind equals the small bet.
- Raise cap while more than two players remain in the tournament: one bet and four raises per betting round, even if the hand is already heads-up. Cap off only when the whole tournament is down to two. Heads-up Play is that heads-up level, so raises are unlimited.
- Pre-draw, the posted big blind is the opening bet.
- Reshuffle: current-draw discards stay out; burns stay out; the last stub card is shuffled with the muck and earlier discards. If the last stub card can finish every remaining card of the round, including the burn, use it.
- Heads-up: SB on the button, acts first pre-draw, last on later rounds.
- Table size: default 6 (every standalone WSOP Badugi bracelet so far). Rules accept 2 to 8. 9 is refused.
- Side pots and all-in for less follow the same chip rules as the rest of Theta. A structured all-in cannot exceed a call plus one full raise.

Confirm the 2026 bracelet opening blinds and limits from the official structure sheet before baking a preset. Later levels already reported: 25,000 chips, ante 0, level 33 blinds 125,000/250,000 and limits 250,000/500,000.

## Architecture

Set 2027-01-01 (the owner: Play and the solvers are separate code, Play may call a solver; enums, error types, nothing typed in by hand).

| Where | What | Knows |
|---|---|---|
| `theta-cards` `badugi` | ranking, parsing | cards |
| `theta-draw` `rules` | one hand: dealing, `Stakes`, limit betting, draws, pots, 2 to 8 players | ranking |
| `theta-draw` `hands` | hands by number, suit twins, what a hand is worth to draw to | rules of ranking only |
| `theta-draw` `solve` | the public tree, read off the rules; the solvers; a saved strategy | rules, hands |
| `theta-play` `badugi` | a sitting: the bot, the review, what to show | the public face of `theta-draw` |
| `theta-api` `badugi_ops` | operations: names, schemas, JSON | `theta-play`, `theta-draw` |

- A solver does not know who asks. Play, a study page and tests read the same strategy by the same functions.
- Errors are an enum for each topic, whose cases hold their values: `RuleError`, `SolveError`, `BlueprintError`, `PlayError`. Only the API turns one into text. When the one error type of branch `theta-error-type-1231` is on main, each gets its `Case`.
- A choice is an enum (`BotKind`, `Verdict`, `JudgedBy`, `Street`, `BetAction`); its word is written once, in `word()`.
- The chips of a game are one value, `Stakes`: blinds and bets that do not fit together cannot be built.

Still to do: an error type for `theta-cards` `badugi`.

## What this change touches

Write this list in the task notes before the first edit.

- Players: 2-way first; rules and payoffs written for a list of 2 to 8; 6-max is the bracelet default; 7 and 8 allowed; 9 refused.
- Streets: pre-draw, draw 1, draw 2, draw 3. No flop/turn/river board.
- Payoffs: chip EV first; then ICM, tournament ICM, satellite, bounties, FGS. Amounts under a hundredth of a chip.
- Storage: start with f32; add compact forms only after the reference solver is right. Price the tree before allocating. A full heads-up public tree of every draw-count line does not fit. Details in "Memory and layout".
- Devices: CPU first. GPU only after CPU agreement tests. If a GPU path is added, name both Metal and CubeCL kernels, or say why one is untouched. `auto` needs a tuning class.
- Reduced trees: suit twins in Badugi must play alike. Default ranges and public draw counts do not break suit symmetry. A suit-specific range, or publicly known dead cards, does. Dead-card cases on the last draw. Details in "Suit isomorphism".
- Bunching: real in Badugi, and larger than hold'em because each folded player holds four cards. Heads-up Play has no bunching. A 6-max pot that folds to two players removes up to 16 folded cards before any draw. First solver may run with `bunching: none`, and must say so. A later bunched solve removes folded 4-card hands from the deck; it does not reuse hold'em's 1326-combo bunching. Draw discards are a separate dead-card effect, not bunching.
- Nodelocks: out of scope for now. Refuse a nodelock; never silently ignore one.
- Frozen hands, warm starts, spike guard: refuse until implemented; never silently ignore.
- Readers: node EVs, reports, Play, saves. A file names `poker_game`, `betting`, table size, limits, raise-cap mode, and every default. Old hold'em files still open as hold'em.
- Copies: rules live once in `theta-draw`. Play, study, API, and docs call that, they do not reimplement Badugi ranking or the cap.

Silent-wrong risks: a 3-card hand scored as a 4-card Badugi; current-draw discards shuffled back in; raise cap left on at tournament heads-up, or lifted while other players remain; a 6-max default that treats 8 as 6; hold'em Play reading a Badugi session; a solver that reports a low exploitability on the wrong game; suit twins that drift apart, so the reduced answer and its reported accuracy are wrong together; a live-hand slot read as a global hand index, or a save written in one row layout and read in another.

## Solver engine

### Why a new engine

`crates/theta-preflop` solves hold'em before the flop over 169 classes. `crates/theta-postflop` solves hold'em after the flop over 1,326 combos on a board. Badugi has no board, 270,725 four-card hands, and a private hand that changes on every draw. Those engines stay hold'em. `theta-draw` owns Badugi trees, chance, showdown, and CFR.

Reuse only what is the same game maths: cards and masks from `theta-cards`, ICM and bounties from `theta-payout`, threads, memory, cancel, and tuning from `theta-runtime`.

### What the engine stores

- Hand index: every 4-card combo, C(52,4) = 270,725. A dense live list after dead cards, not the hold'em 1,326.
- Evaluator table: one rank per 4-card combo, built once. Ranking is cheap; do not re-evaluate in the hot loop.
- Card sets: the existing 52-bit `CardSet`. Dead cards are folded hands, mucked cards, and discards.
- Infoset: acting player, current private 4 cards, public line. Public line includes bets, pot, street, and every player's draw counts. Own discards are private; opponents see only the count.
- Tree nodes: bet, draw, chance, fold, showdown. Limit betting has one size per round. Draw nodes have 16 actions: every subset of the four cards, including pat.
- Payoff: chip EV first. ICM later through `theta-payout`.

### Algorithm, in order

Safety layer first, then speed. Each faster form keeps a test against the form before it.

1. **Rules reference.** Deal, blinds, limit bets, cap, draws, reshuffle, showdown, side pots. Brute-force on small decks and 2 to 8 players.
2. **Last-round exact CFR.** After the third draw there is no more chance. Vector CFR over live hands, card removal included. This is the first real solver and the reference for later streets.
3. **Tiny exact game.** Reduced deck, one draw, short stacks. Exact tree, no sampling. Used to check the full-hand solver.
4. **Full heads-up hand.** Public-chance sampling MCCFR, Discounted CFR like the rest of Theta. Enumerate betting and draw actions. Sample replacement cards. Do not expand every draw outcome: drawing one card already has about 40 replacements, and three draws explode.
5. **Play re-solve.** Blueprint for the full hand. At a live decision, re-solve the current betting round from the public draw counts and both ranges, the same idea as hold'em Play re-solving a street.
6. **Multiway.** Same engine, 3 then 4 then 6 players. 7 and 8 use the general path or are refused with a reason. Abstraction only after the unabstracted heads-up solver is measured.

Stop rule: exploitability, best-response gain per player, same idea as hold'em. A solve reports the accuracy it reached. How that number is trusted is in "How we know a result is correct".

### Showdown and card removal

Heads-up showdown: for each of a player's hands, sum the opponent hands that share no card. Same structure as the hold'em sweep, with 4-card masks instead of 2-card combos.

A fold ends the hand. Folded cards stay dead for bunching later. Until bunching ships, solves that start after folds must say `bunching: none`.

Reshuffle is part of chance, not a side rule. Current-draw discards stay out. The last stub card joins the muck and earlier discards. A wrong stub silently changes every later draw.

### Efficiency and optimizations

Measure before and after every speed change. Log medians in `results/`. A refactor that slows a solve does not land.

Build in this order:

1. **Precomputed ranks and masks.** Evaluator table, hand-to-card masks, and "hands that hold this card" lists. The hot loop reads tables.
2. **Vector updates.** One CFR update walks every live hand at a node, not one tree walk per hand. Same idea as hold'em postflop.
3. **Sample chance, enumerate decisions.** Betting and draw choices stay exact. Replacement cards are sampled. Public draw counts stay public.
4. **Dead-card filtering.** After folds and discards, drop impossible hands from the live lists. Do not carry 270,725 hands through a late street.
5. **Limit tree is small; draw tree is not.** One bet size and a raise cap keep betting narrow. The cost is 16 draw actions and sampled replacements. Optimize draws first.
6. **Parallel walks.** Rayon over public nodes or hand partitions. Same inputs, build, machine, and thread count give the same bits.
7. **Memory estimate before build.** Price the tree, tables, and regrets before allocating. Refuse a tree that does not fit, with the reason. Details in "Memory and layout".
8. **f32 first, compact later.** Start in f32. Add 16-bit, last-iterate, or compact storage only after the f32 solver is right, and compare answers within Theta's iterative-solver bars.
9. **Abstraction last.** Bucket by Badugi size, high card, draw state, and key blockers only if the unabstracted heads-up solve is too slow. Report the cost as exploitability on a small spot. Suit twins must play alike.
10. **GPU last.** CPU first. A GPU path ships only with CPU agreement tests and a measured speed-up. Name both Metal and CubeCL kernels, or say why one is untouched. `auto` needs a tuning class. Share memory on Apple silicon.

Heads-up last-round showdown and CFR are the first hot loops. Full-hand chance sampling is the first memory and variance problem. Multiway is the first tree-size problem.

### Research and solvers that could make this faster or more practical

Checked 2026-12-29. Paper numbers are the authors' claims on their games, not Theta measurements. A method ships only after a Badugi A/B on this Mac, logged in `results/`. Speed comes before design; a change that slows a solve does not land.

The useful work is already in the plan: vector CFR, public-chance sampling, last-round exact solve, blueprint plus current-round re-solve, suit twins, and abstraction only after the unabstracted heads-up solver is measured. New research mostly improves those pieces. It does not replace them.

| Idea | Source | What it could do for Badugi | Status for this plan |
|---|---|---|---|
| Vector CFR / public-chance sampling | Johanson et al., AAMAS 2012 | Sample draw replacements, enumerate every live hand. Makes a full heads-up hand practical | Already the planned full-hand method |
| Last-round exact CFR | Same idea HydraSolver publishes for Badugi | After the third draw there is no chance. Exact vector CFR is feasible and is the referee | Already phase 2 |
| Blueprint + re-solve | DeepStack, Libratus, Pluribus; hold'em Play | Play cannot re-solve a full Badugi hand in 10 seconds. Cache a blueprint, re-solve the current round | Already the Play plan |
| DCFR and Theta's averaging weights | Brown and Sandholm 2019; Theta `dcfr`, `dcfr-g4` | Fast tabular convergence. Theta already measured this on hold'em | Start with Theta's DCFR. Do not import a new default unmeasured |
| Predictive / asymmetric CFR+ | PCFR+, PDCFR+, SAPCFR+, APCFR+; Meng et al. 2025 | Fewer iterations on tiny games | Theta already measured these on hold'em: more iterations than DCFR on real spots. Keep as an opt-in experiment, not the Badugi default |
| HS-DCFR schedules | Zhang, McAleer, Sandholm, AAAI 2026 | Change DCFR's α, β, γ during the run. Paper reports faster convergence; no wall times | Theta already queued this as hold'em experiment E10. Try on the Badugi last round only after DCFR works |
| CCS-MCCFR | Li, Chen, Huang, arXiv 2607.27035, 2026 | Replace i.i.d. chance draws with a persistent Weyl stream per chance node. Paper: 19–34% lower exploitability on Kuhn/Leduc, no time cost. No gain on Libratus turn/river endgames | Best cheap experiment for sampled Badugi draws. Measure on the tiny exact game before using it |
| Persistent public-chance schedules | arXiv 2608.14761, 2026 | Deterministic coverage of public chance cuts, with an exploitability certificate | Later, if sampled draws leave rare replacements unseen |
| VR-MCCFR baselines | Schmid et al. 2019; Davis et al. 2020 | Lower sampling variance | Theta already rejected stored baselines for hold'em Monte Carlo: memory near the regret tables. Badugi has 270,725 hands, so the same objection is stronger unless a cheap rank baseline is measured |
| Hand abstraction | Commercial Badugi solvers; Ganzfried-style potential buckets | Needed for 6-max, maybe for a slow heads-up full hand | Last, after unabstracted heads-up. Report the cost. Suit twins must play alike |
| GPU CFR compilers | Kim and Sandholm 2026; GPU-CFR, arXiv 2609.11923, 2026 | Large speedups on generic game trees, CUDA | Theta already judged the 2026 matrix/GPU-CFR papers: specialised poker kernels win. GPU-CFR is CUDA. Badugi GPU stays last, Metal and CubeCL, after CPU agreement |
| Deep CFR, ReBeL, Student of Games, ESCHER | Various, 2019–2023 | Approximate play in huge games | Not the first ship. Weaker exploitability story. A 2026 mini-drawmaha Deep CFR run still lost to tabular LCFR at the same hand count |
| RL draw environments | BluffJAX 5-card draw, 2026; Poker-CNN 2016 | Fast self-play, not a solver | Useful as a later Play opponent, not as the study answer |
| Commercial Badugi solvers | HydraSolver, DrawSolver, ZenoSolver | Confirm the architecture: last round exact, earlier rounds sampled or bucketed, resolver on one spot | Method hints only. Not code, not the correctness bar |

What would actually make the first ship practical on this Mac:

1. Do not expand every draw replacement.
2. Solve the last round exactly, in vector form, with a 4-card card-removal sweep.
3. Sample draws for the full hand; enumerate bets and draw choices.
4. For Play, re-solve the current round only.
5. After that works, try CCS-MCCFR and HS-DCFR as small A/B tests.
6. Abstract only if the unabstracted heads-up solve is too slow, and always for 6-max.
7. GPU only after the CPU solver is right and a measured speed-up exists.

What not to do: start from Deep CFR or a neural net; copy a commercial abstraction; put Badugi on the hold'em GPU kernels; treat a paper's Kuhn/Leduc gain as a Badugi gain.

### Suit isomorphism

Suits never break a Badugi tie. They do decide whether a hand is a Badugi at all: four different suits and four different ranks. So suit symmetry is real, and it is not the same as ignoring suits.

Checked 2026-12-29 by enumerating every 4-card hand and every suit permutation. These counts are exact.

| | Count |
|---|---|
| Four-card hands | 270,725 |
| Suit-isomorphism classes | 16,432 |
| Reduction | about 16.5× |
| Orbit size 24 | 6,799 classes |
| Orbit size 12 | 8,593 classes |
| Orbit size 6 | 156 classes |
| Orbit size 4 | 871 classes |
| Orbit size 1 | 13 classes: the four-of-a-kind hands, one per rank |
| Canonical pat Badugis | 715, one per rank set |
| Raw pat Badugis | 17,160 = 715 × 24 |

Hold'em preflop shrinks 1,326 combos to 169 classes. Badugi shrinks 270,725 hands to 16,432 classes. That is a real saving, and 16,432 is still too many to be the study hub. The Draw × Strength map stays the hub.

#### What a twin is

Two hands are suit twins when a permutation of the four suits maps one onto the other. `A♣ 2♦ 3♥ 4♠` and `A♥ 2♣ 3♠ 4♦` are twins. `A♣ 2♣ 3♥ 4♠` is not a twin of either: two clubs, so at most a 3-card hand.

A draw action maps with the same permutation. Throwing the club from the first hand is the twin of throwing the heart from the second.

Waugh's hand-isomorphism indexer (2013) already maps a private hand plus public cards to a canonical index, and inverts it. Badugi has no board, so the public cards are empty until dead cards become public. Re-implement the idea in `theta-cards`. Do not copy the hold'em 1,326-combo isomorphism.

#### When twins must play alike

Public Badugi actions are bets and draw counts. Neither reveals a suit. If the starting ranges are suit-symmetric, as a full deal is, then suit twins must play alike at every street.

That fails when the input itself names suits:

- a range that includes `As2h3d4c` and not its twins
- publicly known dead cards, for example a face-up fold or a known stub
- a Play hand: the human holds four named cards, so that one hand is not reduced; the bot's range can still be stored by class

A suit-specific solve writes every suit out. It does not read a twin through a swap.

#### First solver: keep every hand, tie the twins

The first last-round and full-hand solvers keep all 270,725 hands, or the live list after dead cards. After each iteration, twins get the same regrets and strategy sums, the same idea as Theta's hold'em `tie_suit_twins`. Compact or 16-bit storage must not let twins drift: that fault already made a hold'em reduced tree report a better accuracy than the full tree.

Showdown still uses the real four cards. Twins have the same rank and different blockers. Tying strategy does not mean tying card removal.

Draws: a sampled replacement is mapped back through the hand's suit permutation before the regret update, or the sample is drawn in canonical suits. Mixing the two silently breaks twins.

#### Later: solve the canonical hands

Once twins stay tied on the full list, a reduced solver may store one representative per class, with an orbit weight. Card removal then has to count how many twins of an opponent hand collide with this hand. That is harder than hold'em's 2-card masks. It ships only with a test against the full-list solver, answers inside Theta's iterative-solver bars, and a measured speed or memory win.

Do not make the reduced solver the first reference. The full list is the reference.

#### Draws and the remaining deck

After a draw, the player knows the cards kept and thrown. Those cards break suit symmetry for that player. The opponent still sees only the count, so the opponent's range, as a whole, can stay suit-symmetric.

Isomorphism is therefore applied to the private hand, not to a public board. Canonical form: sort the four cards, then relabel suits in order of first appearance. After a draw, recanonicalise the new four cards. The public node stays the betting line plus draw counts.

Reshuffle: discarded cards of the current draw stay out. A canonical stub must still exclude those real cards, not their canonical names from a different permutation.

#### Checks

- Every hand and its twins get the same strategy, within the solver's own noise, on a suit-symmetric spot.
- A suit-specific range does not force twins together.
- Canonical count is 16,432, and the 13 four-of-a-kind hands stand alone.
- Draw twins map: the same keep-set, suits permuted, same frequency.
- Full-list tied solve and, later, the reduced solve agree.
- Exploitability on the full tree, not only on the reduced tree. Theta already learned that a reduced tree can hide a twin drift.

### Memory and layout

Counted 2026-12-29. Tree sizes below are exact for the small heads-up limit model used here: first player may check or bet, facing a bet may fold, call, or raise, cap 5 means one bet and four raises. Memory figures are those counts times 270,725 hands and f32 regrets plus strategy sums. They are prices, not measured peaks. Replace them with `results/` numbers once a solver exists.

This Mac has 18 GB. Theta's default memory limit is the available memory, never below RAM/8. A Badugi solve uses the same budget: price first, refuse with the reason, never swap.

#### What is small

The hand tables fit in a few tens of megabytes:

| Table | Size |
|---|---|
| `rank[hand]`, u16 | 0.54 MB |
| four cards | 1.1 MB |
| 52-bit mask | 2.2 MB |
| live-hand facts | about 2 MB |
| suit class and permutation | 0.8 MB |
| hands that hold one card | 4.3 MB |
| hands that hold one pair | 6.5 MB |
| inclusion-exclusion reach by card set, per thread | 1.2 MB |

A 270,725 by 270,725 showdown matrix would be 293 GB. The solver never builds it. Showdown is the 4-card inclusion-exclusion sweep.

A heads-up last round is also small. Cap 5: 12 decision nodes, 32 action slots. All 270,725 hands, f32 regrets and sums: **69 MB**. Unlimited raises, 50 bets deep: 102 decisions, **654 MB**. One draw decision, 16 actions: **35 MB**. One current betting round plus both players' draws: **139 MB**.

HydraSolver's published 5 GB heads-up quote is in this neighbourhood only if earlier rounds are grouped. An exact last round alone does not need 5 GB.

#### What does not fit

Sampling replacements does not shrink storage. Draw counts are actions, and they stay public. The public tree still branches 25 ways per heads-up draw.

Upper bound, cap 5, every continuing line draws, all three draws written out, all 270,725 hands, f32 regrets and sums: about **59,000 GB**. Suit classes alone: about **3,600 GB**. 16-bit storage halves those figures and still does not fit. Node metadata for that tree is only about 120 MB. The regrets are the wall.

So the first full-hand solver does not allocate that tree. 6-max is worse: one draw has 5^6 = 15,625 public count tuples if everyone is still in.

Dead cards help later streets and do not save the deal. Eight publicly dead cards leave C(44,4) = 135,751 hands, about half. Sixteen dead cards leave 58,905, about a fifth.

#### How memory stays inside the budget

In order:

1. **Last round exact, current street in RAM.** One betting round, or one draw plus that round, with every live hand. This is the reference and the Play re-solve. It fits in f32.
2. **Do not store every draw-count skeleton at once.** A full-hand study solve walks public counts and keeps regrets for the street being solved, plus a continuation value into the next street. Nested games, already the build recipe. One heads-up draw-count line through four betting rounds and three draws is about **485 MB** in f32 if every hand stays live. Many lines still need a cache or a value table, not 15,625 copies of the last round.
3. **Live lists, not 270,725 slots of zeros.** After dead cards, pack the hands that can still exist. Rows are as long as that live list. Global tables stay indexed by the 270,725-hand index.
4. **Price, then refuse.** Same idea as `preflop_memory`: bytes needed, bytes available, `fits`. A tree that does not fit is refused. It is not started in swap.
5. **f32 first.** Then 16-bit, then last-iterate with no strategy sums, then compact. Each step only after the f32 answers match inside Theta's iterative-solver bars. Compact rounding must still tie suit twins.
6. **Suit-reduced rows later.** 16,432 classes cut storage by about 16.5×. That is a later speed and memory pass, and only after the full live list is the reference.
7. **Abstraction later.** Buckets cut earlier streets when nested exact streets are still too slow or too big. Last round stays exact while it fits.
8. **No stored VR-MCCFR baselines.** Theta already rejected those for hold'em: memory near the regret tables. Badugi's hand count makes that worse.

Play caches a blueprint on disk or in a compressed save. A click re-solves the current street. It does not load the 59,000 GB tree, because that tree is never built.

#### Layout

Copy Theta postflop's arena idea, not its 1,326-combo kernel.

- **One arena per tree for regrets, one for strategy sums.** Size from the exact count before the build. `mmap`, and unmap when the tree drops, so a run of spots returns memory to the OS.
- **Node metadata in its own arena.** Depth-first pre-order, so a subtree is one stretch. Shared action menus: Badugi has few of them (check/bet, fold/call/raise, 16 draws).
- **Rows belong to a decision.** Offset of the regret row equals offset of the sum row.
- **Hand index is combinatorial.** `C(52,4)` in colex or the same dense order everywhere. Tables, live lists, saves, and the UI use that one order.
- **Live order is packed per street.** A row index is a live slot. The live slot maps to the global hand index. Mixing the two is a silent wrong answer. A test reads a known hand through both.
- **Reach and counterfactual values are contiguous in live-hand order.** The showdown sweep wants that.
- **Do not copy hold'em action-major without an A/B.** Hold'em rows are 1,326 hands long. Badugi rows are 270,725 hands long: one action is 1.08 MB. Action-major makes regret matching jump 1.08 MB per action. Hand-major keeps one hand's actions together and makes a vector update of one action jump. The first safe layout is hand-major tiles: a block of hands, then that block's actions, so both walks stay in cache. Measure action-major, hand-major, and tiled on the last round. Keep the fastest that matches the safe reference bit for bit, or inside the iterative bar if the walk order changes rounding.
- **Scratch is per thread and budgeted.** Reach, values, stub, replacement buffer. Eleven threads each holding a 16-action draw value row is about 190 MB. Price it with the tree.
- **GPU, later, wraps the same arenas** on Apple unified memory. No second copy of the regrets.

Saves name the storage, the hand order, the live-list rule, and the row layout. A file opened on another computer uses that file's layout, not today's default. Going on with a saved solve keeps the game and the storage the file names.

#### Checks

- The memory price matches the peak of a real last-round build, within Theta's usual estimate bar.
- A tree priced over the limit is refused, with the numbers.
- Live slot and global index agree on a named hand after dead cards.
- The tiled layout and the safe reference give the same last-round strategy, inside the bar.
- Suit twins stay tied in every storage that ships.
- A save round-trips layout, storage, and hand order.
- Peak memory of a current-street solve stays near the price. Swap does not grow.

### Estimated time per solve

Measured on 2026-12-30 with the `fast-test` build, single runs: a last-round iteration (pot 8, bet 2, cap 5) takes about 0.15 s and reaches 0.5% of the pot in 20 iterations and 0.1% in 50. Play waits 2 to 3 s per betting round. The estimates below were written before the solver existed and are kept for the parts not built yet. Replace every reasoned figure with a `results/` median once the solver runs. `scripts/bench.sh` is the timing path, in the night window.

Machine: M3 Pro, 11 cores, 18 GB. Hold'em numbers are Theta's own measured times, cited from the files named.

#### Measured anchors

| What | Time | Source |
|---|---|---|
| Hold'em Play river, default budget | 0.14 s | `docs/reference/play.md` |
| Hold'em river Kh7d2c5s, 200 iterations, 11 threads, f32 | 0.33 s, 1.66 ms/iteration | `results/cpu_speed_arm64_2026-12-24` |
| Hold'em K72r flop to 0.3% of the pot | 110–113 s, 230 iterations | `docs/research/methods_2026-12-15.md` |
| Prototype Badugi showdown sweep, 270,725 hands, 1 thread | 0.021–0.024 s | `results/badugi_time_estimate_2026-12-29` |
| Prototype last-round-like iteration, 1 thread: 2 players, 12 decisions, 11 showdowns | 0.55–0.57 s | same |

The prototype is not the solver. Stand-in ranks, f32 tables, one thread, unoptimized. It prices the sweep. It does not promise the finished kernel.

A hold'em river iteration on this Mac is 1.66 ms with 11 threads. A Badugi last round has 270,725 / 1,326 ≈ 204 times as many hands, and a 4-card sweep instead of a 2-card sweep. Linear scaling from the hold'em river would put a Badugi last-round iteration near a few tenths of a second after a real kernel. The 1-thread prototype is already 0.55 s. Those two floors agree on the order: a last-round iteration is tenths of a second, not milliseconds.

#### Last-round study solve

Assume 200 to 500 iterations until a real solve says otherwise. Hold'em rivers often need that many to a tight bar. Badugi's iteration count is unmeasured.

| Form | Time, reasoned from the prototype |
|---|---|
| First CPU last round, 1 thread, 200 iterations | about 2 minutes |
| Same, 500 iterations | about 5 minutes |
| After a threaded kernel, if 11 threads give 3–5× | tens of seconds to about 2 minutes |

Cap 5 is 12 decisions. Deep unlimited raises, 50 bets, are 102 decisions: about 8× the prototype walk, still a last-round solve, not a full hand.

This is the study referee. Minutes are acceptable. Play is a different budget.

#### Play, current street

Hold'em Play's river budget is 0.14 s measured, and the street budget is 3 to 10 s. A Badugi last round at 0.55 s per iteration on one thread buys about 5 to 18 iterations in that window. That is a blueprint lookup plus a short re-solve, not a 200-iteration exact solve, unless the threaded kernel is several times faster.

Play plan, unchanged: cache the blueprint. Re-solve the current street. Use an exact last round only if the measured time fits. If it does not, Play uses the blueprint last round and says so. A later value leaf or distilled policy can cut that click time further. See "Nets for speed".

A current-street solve that also draws is the last-round walk plus 16-action draw nodes and sampled replacements. Price it as a small multiple of the last round until measured.

#### Full heads-up hand

One iteration that re-solved all 15,625 public draw-count skeletons, each with a 0.55 s last round, would be about 2.4 hours per iteration. That path is closed.

The feasible full-hand solve samples replacements, walks public draw counts, and stores the current street plus continuation values. Time is then:

- many sampled iterations of the current street
- last-round solves only for the ranges that a check or a leaf actually needs
- a cache hit when the same last-round ranges return

A study solve of a full heads-up hand is expected to take minutes, and may take tens of minutes, until measured. Variance falls with more samples. The tiny exact game is the check.

Building a Play blueprint is a longer offline solve of the same kind. It is not on the click path.

#### Multiway

3-way last-round showdown is heavier than heads-up: three 4-card ranges. Hold'em 3-way already spends most of its time in showdown. A 3-way Badugi last round is reasoned to be several times a heads-up last round, then measured.

6-max unabstracted full hand: hours to days, and the tree does not fit. The product path is the fold tree: 6-max pre-draw, then 3-way or heads-up when the pot folds. Those nested solves inherit the times above. 7 and 8 are refused until a measured solver can run them.

#### What a solve reports

Every solve reports wall time, iterations or samples, threads, and the accuracy reached. A time estimate before the build uses the same price as memory: refuse a solve whose priced time is over the caller's limit, with the numbers.

#### Checks

- Last-round time per iteration and time to the accuracy target, 1 thread and 11 threads, logged in `results/`.
- Play current-street time against the 3 to 10 s budget.
- Full-hand study time and sample count on one named spot.
- The prototype sweep stays a floor: the real kernel may be faster, and a slower first kernel is a reason to optimize, not a reason to skip the check.

### Nets for speed

Yes, nets can speed Badugi up. They speed the places where the tree is too big to walk. They do not replace the last-round solver, the ranking, or the exploitability check.

Theta already uses this split in hold'em. `docs/research/methods_2026-12-15.md`: nets help an exact solver as leaves, as warm starts, and as regret predictions inside a predictive minimiser. A net that replaces the solve is out of scope. Hold'em's leaf net is opt-in and experimental (`docs/reference/leafnet.md`). The preflop counterfactual net was so far worse than buckets: gap 2.33 against buckets 1.43. Badugi nets have to beat a value table on held-out spots before they ship.

#### Where a net helps

| Use | What it skips | When it is allowed |
|---|---|---|
| Value leaf | Remaining draws and later betting | Play or a nested street misses the time budget. Last round still solves exactly, with no leaf |
| Warm start | Some CFR iterations | Predicted strategy or regrets, then tabular CFR to the same accuracy bar. A wrong start costs time, not the answer |
| Distilled Play policy | The click-time solve | After the solver exists. Review still grades against the solver |
| 6-max continuation | A six-way draw tree that does not fit | After 3-way checks pass. Report that the leaf is a net |

A forward pass is milliseconds. The win is skipping a last-round solve that the prototype priced at about 2 minutes for 200 iterations on one thread, or skipping a remaining-hand walk. That comparison is reasoned until a Badugi net is timed.

#### Where a net does not help

- **Last-round study solve.** Cap 5, all hands, already fits in about 69 MB. This is the referee. A net here would trade the correctness bar for speed the study does not need.
- **Ranking and showdown.** Rank is a table lookup. Showdown is the f64 inclusion-exclusion sweep. A learned showdown is a silent wrong answer.
- **First ship.** Tabular last round, sampled full hand, measured exploitability. No net.
- **Deep CFR, ReBeL, or a policy net as the study answer.** Weaker exploitability story. A 2026 mini-drawmaha Deep CFR run still lost to tabular LCFR at the same hand count.

#### Order

1. No net.
2. Value table, filled from Theta's own solves: `(draws left, public draw counts, pot, coarse hand class)`. Inspectable.
3. Depth-limited re-solve with that table as the leaf.
4. A small value net only if the table cannot cover the ranges, and only if it beats the table on held-out spots.
5. Warm start of tabular CFR, measured as time to the same bar.
6. Distilled Play policy, graded by the solver.

Train from Theta's own solves. Do not train from a commercial Badugi solver. Suit twins stay tied in any net input: a suit-symmetric spot feeds twins the same features, or the net is asked only on canonical hands and the answer is mapped back.

A solve that used a net leaf says so, and reports the held-out gap against the tabular solver. A net with no exploitability number is not a study answer.

#### Checks

- Last-round answers stay tabular.
- Value table versus exact continuation on the tiny exact game and on one real last-draw spot.
- Net versus table on held-out spots: ship the net only if the gap is smaller.
- Warm start reaches the same accuracy as a cold start, in less time, or it stays off.
- Play review grades against the solver, including when the bot used a distilled policy.
- Suit twins get the same net value on a suit-symmetric spot.

#### Plan for the net (the owner asked for one, 2026-12-31)

Its place is 3 to 6 players, where the hand cannot be walked to the end. It needs solves we trust to learn from, so it comes after the checks below pass.

1. **Gate.** The range trainer (`vector.rs`) passes the exact last-round comparison and a trained opponent's attack heads-up.
2. **What a record holds.** A public state at the start of a betting round: draws left, chips in, who acts, the latest draw counts, and every live player's range over the hand kinds. The answer: the value of every kind for every player, and how exact that solve was. About 1,145 numbers a player in and out.
3. **Save while solving.** The trainer meets such states all the time. Write them with the solve's own settings and seed, so that a record can be solved again.
   They go to a private Hugging Face dataset of their own through `theta-api`'s `datagen/hub.rs`, which has the upload, the checks and the token's rules (the owner, 2027-01-01). Not before the gate is passed: records of a solver that forgets earlier bets would teach a net to forget them.
4. **Two baselines to beat** on states it never saw: the check-down value of `draw_solver.rs`, and the same solve without a net given the same time.
5. **First use:** a value at the end of a betting round for 3 players. Heads-up and the last round stay without a net.

### How to make a working solver

This section is the build recipe. It uses Badugi's own structure. Ideas marked "measure" are untried here: they ship only after an A/B on this Mac, logged in `results/`. A faster form keeps a test against the form before it.

#### What is actually hard

Hold'em postflop is hard because of the board and the bet sizes. Badugi is hard because the private hand changes, and because each player holds four cards.

The gifts:

- Limit betting has one size. The raise cap keeps the betting tree short until the event is heads-up.
- After the third draw there is no chance. The last round is a river.
- Draw counts are public. A player who draws two has told the table a great deal.
- Showdown strength has few values. Suits never break a tie. Distinct made-hand strengths: 13 one-card, 78 two-card, 286 three-card, 715 four-card, 1,092 in all. There are 17,160 pat Badugis out of 270,725 four-card hands.
- Suit isomorphism shrinks those 270,725 hands to 16,432 classes. See "Suit isomorphism".
- A draw action is a keep-set. Many of the 16 keep-sets are junk for a given hand: throwing a live Badugi card and keeping a dead one.

The costs:

- 270,725 private hands, not 1,326.
- Four-card blockers. Two hands collide more often than two hold'em combos.
- Three draws. Expanding every replacement is impossible.
- 6-max: six ranges, six draw counts, folded four-card hands still dead.

So the solver is built as four nested games, not one giant tree.

#### The four nested games

```mermaid
flowchart TD
  tiny[Tiny exact game]
  last[Last round exact CFR]
  hu[Full heads-up sampled CFR]
  play[Play current-round re-solve]
  multi[3-way then 6-max approximation]
  tiny --> last
  last --> hu
  hu --> play
  hu --> multi
```

1. **Tiny exact game.** Reduced deck, one draw, short stacks, no sampling. The sampled solver must match it.
2. **Last round.** Exact vector CFR. This is the referee for every later street.
3. **Full heads-up hand.** Sample replacements. Enumerate bets and draws. When a line reaches the last round, the last-round solver can re-solve the ranges that actually arrived.
4. **Play and multiway.** Play re-solves the current round from the blueprint ranges. Multiway reuses the same engine with more players, then abstraction.

A working solver is one that passes game 1 and game 2, then game 3. Games 4 wait.

#### Trick 1: rank first, combo second

Store four tables, built once:

- `rank[hand]`: one of 1,092 showdown strengths.
- `cards[hand]`: four card ids, and a 52-bit mask.
- `live[hand]`: the Badugi cards, the dead cards, the current size, the high card.
- `canon[hand]`: the suit-isomorphism class, one of 16,432, and the suit permutation that maps the hand to its representative.

The hot loop never re-evaluates a hand. Showdown compares `rank`. Draws look up `live`. The 40-cell study map is a view of `live`, not a second evaluator.

This is the Badugi form of hold'em's 1,326-combo index. Do not reuse the hold'em index.

#### Trick 2: last round is a river, with 4-card masks

After the third draw, run vector DCFR. For each live hand, the showdown walks opponent reach with inclusion-exclusion on the four cards:

- add all opponent reach
- subtract reach of hands that share each card
- add back hands that share each pair of cards
- and so on through four cards

That is 16 mask terms, including the four-card term, not a 270k by 270k loop. Accumulate those tables in f64. A 2026-12-29 prototype that summed 270,725 reaches in f32 already drifted by chips; f64 matched brute force. Dead cards from earlier draws shrink the live list first. Deep heads-up stacks make the tree taller, not wider: one bet size, stack caps the raises.

Cache a last-round solve by a hash of the two live ranges, the pot, the stacks, and the cap. Many full-hand lines reach similar last-round ranges. A cache hit is exact if the hash matches; a near-match is never treated as a hit.

#### Trick 3: enumerate the small draws, sample the large ones

A draw of one card has about 40 replacements. A draw of two has a few hundred pairs. A draw of three or four is thousands to tens of thousands.

On the last draw, enumerate every one-card replacement, and enumerate two-card replacements if the measured time allows. Sample three-card and four-card draws. Earlier draws sample sooner, because three draws of enumeration explode.

This is the practical form of "do not expand every replacement". Pat draws have no chance node at all: the hand stays, only the public count changes.

Measure the cut: last-draw one-card enumeration versus sampling, on the tiny exact game and on one real last-draw spot. Keep enumeration only where it is both faster to a target and inside the correctness bar.

#### Trick 4: public draw counts are the board

Hold'em's public state is the board. Badugi's public state is the betting line plus every live player's draw counts.

Heads-up, each draw has 5 by 5 = 25 public count pairs. Three draws have 25^3 = 15,625 public draw skeletons, before betting. That is a public tree, not a private one. Vector CFR walks public nodes and carries a reach vector per player. Storing regrets at every one of those skeletons, times every live hand, does not fit this Mac. See "Memory and layout".

Index regrets by `(public node, live hand)`, not by `(public node, dealt hand, discard history)`. The current four cards already hold the private information that matters. Own earlier discards stay private; the opponent never sees them. Perfect recall of own cards is kept. Do not use imperfect-recall abstraction on the first heads-up solver.

Range update after a public draw: zero every hand that could not have made that draw count from the previous range, then apply the draw strategy. A player who drew two cannot still hold a pat Badugi that stood pat.

#### Trick 5: dominated keep-sets, proved per hand

For a given four cards, several of the 16 draws are dominated: they keep a dead card and throw a live one, or they break a made Badugi into a worse keep when a better keep of the same size exists.

Do not prune these on day one. First solve with all 16 actions. Then measure how often a dominated keep-set gets more than a trace of frequency. If the frequencies are ~0, a later speed pass may drop proved-dominated draws, with a test that last-round and tiny-game answers stay inside the bar.

A related measure: for each hand and each draw count, how often is one keep-set almost pure? If most hands have one sensible keep for "draw 1", the inner choice is cheap and the expensive decision is the count. That would justify a hierarchical draw later. It is a measurement, not an assumption. Breaking K-5-4-2 and keeping K-Q-J-T are both real Badugi decisions; a count-only model would miss them.

#### Trick 6: common random numbers on the deck

When sampling replacements, deal from one shuffled stub per iteration, shared by every live hand that draws at that public node. Hands then see the same chance outcomes. Comparisons between hands get quieter, and a sampled iteration is easier to repeat.

The stub must still obey reshuffle: current-draw discards stay out. A shared stub that puts a just-discarded card back in is a silent wrong answer.

CCS-MCCFR, if the later A/B wins, sits on this sampler: one persistent stream per public chance node, still the same stub rules.

#### Trick 7: work backwards through the draws

The last round is exact. The round before it can treat the last round as a continuation value, once both ranges are known.

For study, the full-hand CFR still walks the whole hand. For Play, the useful cut is:

- blueprint for the full hand
- at a live decision, re-solve from here to the end of this betting round
- at a draw, re-solve the draw plus the following betting round
- when the last round starts, throw away the blueprint and solve that round exactly from the current ranges

That last step is the strongest Play trick. The last round is small enough to solve exactly in the Play budget if the live lists have shrunk. Measure it. If it fits, Play's last-round answers are exact, not sampled.

#### Trick 8: parallel work that matches this Mac

This Mac: M3 Pro, 11 cores, 18 GB, unified memory.

- Last-round showdown: parallel over hand partitions. Each partition writes its own value slice. Same partition order, same bits.
- Full-hand samples: parallel over independent sampled iterations or over public nodes, with a fixed reduction order so the result stays deterministic.
- Study batch: several last-round spots at once, threads per job = cores / jobs, memory budget per job. Watch `top` and swap, as the project rule says.
- Do not share one `target` folder across checkouts.

GPU comes after this CPU plan is right. A Badugi last-round kernel would be a 4-card form of the hold'em river kernel, not a reuse of the 1,326-combo kernel. Name both Metal and CubeCL, or say why one is untouched.

#### Trick 9: abstraction that follows Badugi, not hold'em

If heads-up unabstracted play is too slow, or when 6-max starts, bucket by:

- current Badugi size and high card
- draw state: pat, draw 1, draw 2, draw 3, snow
- key blockers: which suits and ranks the dead cards occupy
- potential: the distribution of size and high card after the next draw, not only current strength

That last point is potential-aware abstraction (Ganzfried and Sandholm, 2014), applied to draws instead of boards. Two 3-card nines can have the same current rank and different outs.

Keep suit twins in one bucket. Report abstraction cost as extra exploitability on a small unabstracted spot. Never abstract the last round of a heads-up solve that still fits exactly. Suit isomorphism is lossless and comes first; bucketing is lossy and comes later.

Imperfect recall, forgetting earlier draw counts, is a later 6-max experiment. It is not the first heads-up solver.

#### Trick 10: machine learning, used as a leaf, not as the solver

The full rule is in "Nets for speed". A neural net is useful where the tree is too big to walk. The last round stays tabular. A value table comes before a net. A net ships only if it beats that table on held-out spots. Do not train Deep CFR as the study answer. Do not let a net invent a draw the solver never measured.

#### Trick 11: 6-max as a fold tree, not a six-way draw tree

Most bracelet pots fold. The practical 6-max product is:

1. Pre-draw: 6-max ranges, sampled, maybe bucketed. This is the hard multiway street.
2. When four or more players still draw, stay abstracted and sampled, and say so.
3. When the pot folds to three, switch to the 3-way solver.
4. When it folds to two, switch to the heads-up solver, with folded cards dead once bunching exists.
5. Last round, two players: exact.

This is nested solving, the same idea as hold'em solving a flop after a preflop line. It is how 6-max becomes possible without an exact six-way draw tree.

Bunching matters here more than in hold'em: four folded players remove up to 16 cards. First 6-max solves may run with bunching off, and must say so.

#### Trick 12: memory before cleverness

The counted prices and the layout are in "Memory and layout".

- Last round, cap 5, all hands, f32: about 69 MB.
- One current street plus draws: about 139 MB.
- Full heads-up public tree of every draw-count line: tens of thousands of GB. Do not allocate it.
- 6-max: refuse a tree that does not fit, with the reason.

Start in f32. Compact storage only after the f32 solver is right.

#### What to try, in order

1. Tables, rules, suit-twin map, last-round exact CFR, separate checker, textbook spot.
2. Tiny exact game, then sampled full heads-up hand.
3. Enumerate last-draw one-card replacements; measure.
4. Shared stub sampling; measure variance.
5. Play: blueprint, current-round re-solve, exact last round if it fits the budget.
6. CCS-MCCFR and HS-DCFR A/B.
7. Dominated-draw prune, only if frequencies say the actions are unused.
8. Abstraction, only if needed; required for 6-max.
9. Value table, then a net leaf, only if Play or 6-max misses the budget.
10. GPU last-round kernel, only after CPU agreement and a measured speed-up.

#### What would look clever and still fail

- Expanding every draw replacement.
- Collapsing 270,725 hands to 1,092 ranks for strategy. Rank is showdown. Blockers and outs decide draws.
- Abstracting the last round while it still fits exactly.
- A net that plays Badugi with no exploitability number.
- A 6-max answer that is really a heads-up solve after imaginary folds.
- Sampling a stub that ignores reshuffle.
- Parallel reductions with a race, so the same solve gives two answers.

### What Play uses

The plan for when the full-hand solver exists. Today's behaviour is under Development progress.

- Blueprint: one solved heads-up strategy per limit and stack, cached like hold'em Play's preflop blueprint.
- Re-solve: current betting round only, ranges updated along the public line and draw counts.
- Last round: if an exact solve of the current ranges fits the Play budget, use it. Measure this before relying on it.
- Draw decisions: from the current solve, not a hold'em heuristic.
- Thinking budget: same Play time and accuracy settings, unless a Badugi solve needs its own measured default.

## How we know a result is correct

There is no Theta-owned Badugi reference today, and hold'em's outside checks do not carry over. Hold'em preflop is checked against HRC. Hold'em postflop is checked against postflop-solver (`theta-check`) and Pio. Badugi has no such in-tree referee.

Public Badugi solvers do exist. They are compared in "Public Badugi solvers" below. They are closed, paid, abstracted, or incomplete. A matching frequency from one of them is a later sanity check, never the definition of correct. Two solvers can agree and both be wrong about the raise cap, the reshuffle, or WSOP heads-up blinds.

Correctness is therefore internal, layered, and written down with every solve. A number is trusted only at the layer that produced it.

### What "correct" means, by layer

| Layer | What correct means | How it is measured |
|---|---|---|
| Rules, ranking, pots | Same as WSOP Badugi, for 2 to 8 players | Brute force on every 4-card hand and on small decks |
| Last betting round, heads-up | Exact CFR on the real hands, no sampling | Exploitability from a separate best-response walk; pair-by-pair showdown |
| Tiny full game | Exact tree, one draw, reduced deck | Sampled solver stays inside the exact game's band |
| Full heads-up hand | Sampled MCCFR, decisions enumerated | Tiny-game check, last-round check on reached ranges, reported sampling error |
| 3 or more players | Approximate; no Nash guarantee | Largest best-response gain; tiny exact 3-way; refuse a count the solver cannot run |
| Play | Bot plays the solved strategy, with a current-round re-solve | Review EV loss against that solve, not against another product |

A solve always reports which layer it is, the accuracy it reached, and whether bunching, abstraction, or sampling was on. An unmeasured multiway answer is never labelled exact.

### Checks that do not need another solver

**1. Ranking and showdown, exhaustive.** Rank all 270,725 four-card hands with a brute-force Badugi evaluator written apart from the hot-loop table. Then, on random ranges, score every legal pair of hands one by one and compare each hand's showdown EV with the card-removal sweep. A wrong rank or a missed blocker shows up here, before CFR.

**2. Rules, brute force.** On a reduced deck, enumerate deals, bets, draws, and reshuffles for 2 to 8 players. Side pots, the raise cap, dead button, and "current-draw discards stay out" are counted, not assumed. PokerKit can deal and rank Badugi; it is a rules oracle, not a strategy oracle.

**3. Last round, exact, then a second best response.** After the third draw there is no chance. Solve that round exactly. Then a checker that reads only the saved strategy and the two ranges rebuilds the round from the rules and computes its own best response. The two exploitability figures and the two root EVs must match. This is the same idea as HydraSolver's published last-round proof, done inside Theta: the solver is not allowed to grade its own paper.

**4. Pair-by-pair last-round values.** For the same saved last-round strategy, value each hand by walking every opponent hand that shares no card. Those EVs must match the solver's sweep.

**5. A textbook spot with a known answer.** The test in `last_round.rs` uses a pot-sized bet: air bluffs 50% of the time, the bluff catcher calls 50% of the time, and the bettor wins a quarter of the pot. The same check at another size: Last round, pot of 5 big bets, one bet, no raise. One player holds the nuts `A♣ 2♦ 3♥ 4♠` or a one-card hand `K♣ Q♣ J♣ 10♣`, half and half. The other holds a three-card nine that beats the one-card hand and loses to the nuts. Theory: bluff one sixth of the one-card hands, call five times in six, value 5/12 of a bet to the first player. The solver must find those frequencies. This catches a solver that converges on the wrong pot odds even when its own exploitability looks small.

**6. Tiny exact game.** Reduced deck, one draw, short stacks, full tree, no sampling, no buckets. The sampled full-hand solver, run on that same tiny game, must stay inside the exact game's convergence band. If it cannot solve the tiny game, it cannot be trusted on the real one.

**7. Invariants that a wrong solve still has to break.**

- Chip EVs of all players sum to the pot, within the iterative-solver bar.
- A longer solve does not raise exploitability.
- Suit twins play alike on a suit-symmetric spot. A suit-specific range does not force twins together.
- Canonical hand count is 16,432.
- Same inputs, build, machine, and thread count give the same bits.
- Raise cap on while three remain in the event, even if the hand is heads-up; cap off when two remain in the event.
- Hold'em solves and Play stay unchanged.

**8. Full-hand heads-up, after the last round is trusted.** The last-round solver is the referee for any line that reaches the last round: take the ranges the full-hand solve actually brings there, solve that last round exactly, and compare. Earlier rounds are checked on the tiny exact game, by a falling exploitability or best-response estimate as samples grow, and by the last-round comparison. Abstraction, if used, reports its cost as extra exploitability on a small unabstracted spot.

**9. Multiway.** With three or more players there is no two-player Nash guarantee. Report the largest best-response gain, the same idea as Theta's 3-way hold'em solves. Check sampled 3-way against a tiny exact 3-way game. If that check fails, stop. Do not ship 6-max solver answers on top of a failed 3-way check. A 6-max spot the measured solver cannot run is refused, never answered as heads-up.

**10. Play.** The bot's correctness is the solve's correctness. Review shows EV loss against that solve. A hand that "looks like Badugi" is not a test.

### What another Badugi solver is for

If a commercial or open solver is available later, run the same named spot: same stacks, limits, cap, blinds, and ranges. Compare action frequencies and last-round exploitability. Log the comparison in `results/`. A disagreement is a reason to inspect both trees and rules, not a reason to copy the other solver. WSOP raise-cap and heads-up rules must match before any frequency is compared.

### What would look correct and still be wrong

- Exploitability computed on an abstracted or sampled tree, then printed as if it were the real game.
- Last-round exploitability used as the accuracy of the whole hand.
- A best response that ignores card removal, so two players appear to hold the same card.
- Bunching off, and the report silent about it.
- A 6-max draw-around solved as if only two players were dealt in.
- Agreement with another solver whose raise cap or reshuffle is not WSOP.
- Suit twins that play differently, with exploitability measured only on a reduced tree. Theta already saw that pair hide a worse full-tree answer.

## Public Badugi solvers

Checked 2026-12-29 against each product's own public pages. Prices, RAM, and accuracy figures below are the vendor's claims, not Theta measurements. None of these products was run in this session. A later comparison, if one is bought or trialled, is logged in `results/` and still does not replace Theta's own checks.

GTO Wizard and GTO Lab solve hold'em and Omaha. They are not Badugi solvers.

### Comparison

| Product | Players | Streets | Method they publish | Accuracy they publish | ICM / WSOP MTT | Price they publish | Platform | Use for Theta |
|---|---|---|---|---|---|---|---|---|
| HydraSolver | Heads-up and 3-way from the deal | Full hand, every bet and draw | Whole-hand solve; last round exact; earlier rounds group similar hands | Last round: perfect opponent under 0.0021% of the pot, checked by a second program. Earlier rounds: estimated from play | Product has ICM for other games. Badugi pages claim chip play, heads-up or 3-way, not 6-max ICM | $799 / year Single, $1,199 Dual; $99 10-day trial | Windows only | Best public last-round check, if a Windows trial is available. Cap and seats must match first |
| DrawSolver | Heads-up and 6-max | Full hand blueprint, plus a resolver | MCCFR on a bucketed blueprint; resolver uses less abstraction; late streets can be exact DCFR | 2-way: Nash distance can be measured. 3+: no Nash guarantee. Also claims frequencies match other mix-game solvers | Says tournament ranges transfer from cash. No ICM model claimed | $25,000 one-time | Demo on request; crypto, manual activation | Only public product that claims 6-max Badugi. Too closed and expensive to be Theta's referee |
| ZenoSolver (Oleg Ostroumov) | Heads-up and 6-max | Pre-draw ranges through the hand; browse and play | Cloud solve. Ring calculations "up to 1TB RAM" and "days to converge" | No published exploitability. Validation described as an internal test suite and customer review | Tournament structures mentioned; no ICM model claimed | $40,000 Whale Hunter package | Cloud | High-stakes library, not a checkable reference |
| Mixed Game Pro | Heads-up only | Public pages disagree: methodology says round-by-round Badugi; solver page says a 64-class full-hand model | Methodology: CFR+ per betting round, draws modelled from rankings. Solver page: 64 classes per draw stage | Methodology: "not certified full-game equilibria". Opening study can use next-draw equity and omit later betting costs | ICM and multiway listed as planned, not released | Free first round; Premium from $79 / month one game; Pro from $139 / month | Web | Study toy, not a full-hand equilibrium |
| SFD Pro | Heads-up | One betting street, after the draws of that street | Live cloud CFR; abstractions by discard profile | Claims Nash for that one street. No published exploitability | None claimed | Monthly Pro; price not on the public solver page | Cloud | Last-round or one-street spot check only |
| MHDante/BadugiCFR | Not stated beyond a Badugi abstraction | Abstraction | Java CFR on a Badugi abstraction | None | None | Open source, 2016, almost unused | Local | Historical curiosity, not a reference |
| Theta (this plan) | Heads-up first; rules for 2 to 8; 6-max later and gated | Full hand; last round exact | Last-round exact CFR, then sampled full hand; 6-max only after 3-way checks | Layered checks in this file; every solve reports its layer | ICM after the hand solver exists; WSOP raise cap and bracelet 6-max | Open source, AGPL | Theta's own app, Mac and other Theta platforms | The product this design builds |

### HydraSolver

HydraSolver is the most checkable public Badugi solver. It solves a whole hand from the deal, heads-up or three-handed, on Windows. Heads-up it quotes 5 GB RAM; three-handed, 55 GB. You set blinds, limits, and the number of bets in a round, and you can turn limps on or off.

What they publish as measured is the last betting round, after the third draw. That round is solved exactly, every four-card hand, card removal included. On three named spots a perfect opponent wins 0.00081%, 0.0020%, and 0.0011% of the pot. A checker written apart from the solver, reading only the saved strategy, reported the same figures. Pair-by-pair showdown values matched to the ninth decimal. A textbook polar spot matched the known bluff and call frequencies. That is the same last-round bar this design sets for Theta.

What they publish as estimated is everything before that last round. Similar hands are grouped. Accuracy of the deal and the draws is "estimated from play". Their December 2026 strategy page gives one such solve: blinds 5 and 10, bets 10 then 20, cap of 5 bets a round, no ante, limps allowed. Heads-up, the button raises 71% of its hands. Three-handed, the button folds 56%. Those figures are HydraSolver's, from that tree. They are not WSOP bracelet spots, and they are not Theta results.

Limits for this project:

- No 6-max Badugi. Bracelet tables are 6-max.
- Badugi pages do not claim ICM, even though the same product solves ICM for hold'em and Omaha.
- Windows only. This Mac cannot run it without a rented Windows machine.
- The published last-round proof used "a bet and three raises a round". The strategy page used a cap of 5 bets. WSOP is one bet and four raises while more than two remain in the event, and unlimited raises only when the event is heads-up. A frequency match is meaningless until the cap matches.
- Earlier rounds are abstracted. A last-round exploitability figure is not the accuracy of the whole hand.

HydraSolver is the right later sanity check for heads-up last-round play, and for heads-up or 3-way opening frequencies once the tree is matched. It is not a 6-max MTT referee.

### DrawSolver

DrawSolver sells a Badugi package: heads-up and 6-max blueprints, pre-draw ranges, every draw through showdown, a study browser, a trainer, and a resolver. The blueprint is MCCFR on a bucketed abstraction, solved once. The resolver re-solves one spot with less abstraction, and on late streets can run exact DCFR and report a Nash distance.

They are frank about the limits. Bucketing and sampling leave imperfections. Two-player spots can report a Nash distance. Three or more players cannot. They also say they compared frequencies with "other established mix-game solvers". That is vendor-to-vendor agreement, not a public proof.

For Theta, DrawSolver is the only public product that claims 6-max Badugi. That claim is useful as a market fact: 6-max Badugi blueprints exist as commercial approximations. It is not useful as a correctness oracle. The package is $25,000, closed, paid in crypto, and activated by hand. Tournament use is described as transferring cash ranges. No ICM, bounty, or WSOP raise-cap mode is claimed.

### ZenoSolver

Oleg Ostroumov's Badugi package is a cloud library: heads-up and 6-max, pre-draw ranges, browse and play, EV loss, node locking, hand-history analysis. The listed price is $40,000. He writes that ring solves can take up to 1 TB of RAM and days to converge, and that a home computer would need "dramatic simplifications that cost accuracy".

No exploitability, last-round proof, or public tree is published. The accuracy argument on the site is customer results and an internal test suite. Node locking is a study feature Theta has deferred. For this design, ZenoSolver shows that 6-max Badugi is sold as a large abstracted cloud solve. It does not give Theta a number to match.

### Mixed Game Pro

Mixed Game Pro is a web study tool for heads-up mixed games. The first betting round is public. Later streets need a paid plan. Multiway and ICM are listed as planned, not released.

The public pages disagree about Badugi, as of 2026-12-29. The methodology page, updated 27 December 2026, says live Badugi is still round-by-round: CFR+ on the current betting round, draws modelled from hand rankings, stacks 10, 20 and 40 BB, opening values from next-draw equity, and "not certified full-game equilibria". The solvers page and the Badugi solver page say a full-hand trained model, four-bet cap, 24 BB or deeper, 64 hand classes at each draw stage. Until those pages agree, and until a Theta solve can be run beside it, Mixed Game Pro is a study product with an unfinished Badugi model.

Their own warning is the right one: a round-local solve that prices a call by next-draw equity can make a weak call look better, because later betting costs are missing. Theta's full-hand solver must not make that cut.

### SFD Pro

SFD Pro (Stud Flop Draw) solves Badugi heads-up, one betting street, after that street's draws. The tree is built from the ranges and stacks you type, then solved in the cloud. They use abstractions by discard profile, and they say multi-street draw solving needs heavy abstraction, which they have not shipped. Price is a monthly Pro subscription; the public solver page does not list the amount.

This is the same shape as Theta's first solver: the last betting round, after the cards are known. It is not a full-hand solver, not 6-max, and not a published proof.

### Open source and tools that are not solvers

- **PokerKit** deals, bets, draws, and ranks Badugi, including `FixedLimitBadugi` and `BadugiHand`. It is a rules and ranking oracle. It does not solve.
- **PPL Badugi equity calculator** gives equities and a keep rule. The site says the keep is an estimate, not a solved strategy.
- **poker-eval** ranks Badugi and has a CFR engine whose published examples are hold'em and Omaha postflop. A Badugi draw-tree solve was not verified from the public docs.
- **MHDante/BadugiCFR** is a 2016 Java CFR solve of a Badugi abstraction, with no published accuracy and almost no use.
- School projects that play Badugi with reinforcement learning or hand-written agents are not solvers.

### What none of them give Theta

No public product, on the pages checked, claims all of the following together:

- WSOP raise cap tied to players remaining in the event
- 6-max bracelet tables, with 7 and 8 allowed by the rules
- ICM, tournament ICM, satellites, or bounties on a Badugi hand
- An open last-round proof Theta can re-run
- A Mac build

That gap is why Theta's correctness plan is internal. A commercial solver can later be a second opinion on a matched heads-up or 3-way spot. It cannot define the answer, and it cannot cover the WSOP MTT game this design is for.

### How a later comparison would be run

If a trial or licence is available:

1. Match the tree first: seats, blinds, limits, cap, stacks, limps, ante, chip EV.
2. Compare last-round play on a named line, where both sides can be exact.
3. Compare opening and first-draw frequencies only after the last-round check.
4. Log stacks, limits, cap, solver versions, and both outputs in `results/`.
5. If the frequencies disagree, inspect rules and trees. Do not copy the other solver.

A 6-max comparison waits until Theta has a measured 6-max approximation, and even then it is a sanity check.

## Feasibility

The product is feasible if the first ship is heads-up rules, a sampled heads-up solver, and Play vs a bot. A full exact 6-max Badugi solve is not feasible. The plan stays inside that line.

Machine for the estimates: this Mac, M3 Pro, 11 cores, 18 GB RAM. Numbers below are order-of-magnitude, to be replaced by measurements in `results/`.

### Feasible now

- **Rules, evaluator, Play table.** 270,725 four-card ranks fit in a small table. WSOP dealing, blinds, limit bets, cap, draws, and reshuffle are ordinary game code. Low risk.
- **Heads-up last betting round.** After the third draw there is no chance left. A naive showdown of 270k by 270k hands is impossible. A card-removal sweep is feasible: for each hand, add opponent reach and subtract conflicts by inclusion-exclusion on the four cards. Limit betting keeps the tree narrow. Deep stacks with unlimited heads-up raises make the tree taller, not wider: raises are one size, and the stack caps the depth. Cap 5, all 270,725 hands, f32 regrets and sums: about 69 MB. Deep unlimited raises, 50 bets: about 654 MB. Both fit.
- **Tiny exact game.** Reduced deck, one draw, short stacks. Needed as the reference. Cheap.
- **Heads-up Play vs a bot.** Feasible if Play does not re-solve the whole hand on every click. Cache a blueprint. Re-solve the current betting round, or the current draw plus that round. Hold'em Play already uses this split: blueprint, then street re-solve, with a 3 to 10 second budget.
- **Study UI.** The 40-cell map, ladder, and hand panel are ordinary GUI work. No solver risk.
- **Correctness without another Badugi solver.** Ranking, last-round exploitability, a separate best-response checker, pair-by-pair showdown, a textbook polar spot, and a tiny exact game are all feasible on this machine.

### Feasible with sampling, not with an exact tree

- **Full heads-up hand.** Three draws, 16 draw actions, and about 40 replacements for a one-card draw make an exact public tree too large to store. Public-chance MCCFR is the feasible method: enumerate decisions, sample replacements. Even with sampled replacements, storing every public draw-count line times every hand does not fit. The feasible store is the current street, plus continuation values. A study solve is expected to take minutes, and may take tens of minutes, until measured. See "Estimated time per solve". Variance falls with more samples. The tiny exact game is the check.
- **Heads-up unlimited raises.** Legal at WSOP heads-up. Depth is stack divided by the fixed bet. Short stacks are easy. Deep 25,000-chip stacks at small limits need a measured tree size; if it does not fit, solve a coarser raise depth inside Play and say so.

### Not feasible as an exact solve

- **6-max full hand, exact.** Six players drawing makes one draw round up to 16^6 action combinations if everyone is still in. Three draws and betting make that worse. Bracelet pots often fold to two or three players, but the tree still has to contain the multiway lines.
- **7-max and 8-max exact.** Worse. Rules may accept those counts; the solver should refuse a count it cannot run.
- **Exact bunching over folded 4-card ranges.** Real, and heavier than hold'em bunching. First solves run with bunching off and say so.

### Feasible later, as approximation

- **3-way chip EV**, sampled, maybe with abstraction. Test against a tiny exact 3-way game.
- **6-max bracelet spots** only after 3-way works, and only with sampling plus abstraction if needed. Report exploitability or a best-response bound. Never present an unmeasured multiway answer as exact.
- **ICM.** Easy once a hand solver exists: same chip outcomes, `theta-payout` values. The hard part is the hand, not the payout.
- **GPU.** Optional. Only after the CPU solver is right and a measured speed-up exists.

### What would make the plan fail

- Trying to expand every draw replacement.
- Storing regrets for every 4-card hand at every public draw-count line of a full heads-up hand, or of a 6-max tree.
- Re-solving a full Badugi hand inside Play's 10 second budget.
- Re-solving all 15,625 public draw-count skeletons on every full-hand iteration.
- Reusing hold'em 1,326-combo showdown or the 13x13 as if the hand counts were similar.
- Shipping multiway answers before a tiny exact multiway check exists.
- Treating another Badugi solver, or a low self-reported exploitability on the wrong tree, as proof.

### Feasible first ship

1. WSOP rules and evaluator, brute-force checked.
2. Heads-up last-round exact solver, with a separate best-response checker and the textbook spot.
3. Heads-up full-hand sampled solver, checked on the tiny exact game.
4. Heads-up Play vs a bot, blueprint plus current-round re-solve.
5. Study map and review.

6-max MTT solving stays in the plan as a later phase, with refusal until the measured solver can run that count.

### Roadmap to 6-max: possible, not as an exact solve

6-max is possible as a product path. It is not possible as a full exact solve of every 6-max Badugi hand.

What helps:

- Bracelet tables are 6-max, and most pots fold to two or three players before the later draws.
- Limit betting has one size and a raise cap, so the betting tree is much smaller than 6-max no-limit hold'em.
- After folds, the rest of the hand is a 2-way or 3-way subgame, which the earlier phases already have to solve.

What still hurts:

- The tree must contain the lines where four, five, or six players draw. One draw round with six live players has up to 16^6 action combinations.
- Each player holds four cards, so multiway card removal and showdown are heavier than hold'em.
- Theta's hold'em postflop solver today is exact for 2 to 4 players on the CPU, and 4-way is already slow. Badugi 6-max is harder than that.

Possible 6-max path, each step gated by a measurement:

1. 6-max rules, dealing, blinds, and a 6-seat table. Easy.
2. Solve 6-max spots that have already folded to two players, with bunching off first, then on. This covers a large share of bracelet pots.
3. Threads and a best-response estimate for the sampled 3-way solver.
4. Sampled 6-max pre-draw and early draws, with hand abstraction. Later streets re-solve when fewer players remain.
5. ICM on top of those chip values.

Refuse, with a reason, any 6-max spot the measured solver cannot run. Do not answer a 6-max draw-around as if it were heads-up.

6-max Play vs five bots is a later product, after 6-max solving or a clearly labelled approximate policy exists. Heads-up Play stays first.

Gate: if sampled 3-way misses the tiny exact 3-way game, stop and fix that before any 6-max solver work. If abstracted 6-max cannot beat a simple baseline on a small measured spot, keep 6-max as rules and folded-to-heads-up study only.

## Play vs a bot

Heads-up Badugi, WSOP heads-up rules: SB on the button, unlimited raises, same draw and reshuffle rules.

- `play_new` takes `poker_game: "badugi"` and `betting: "limit"`. Missing game stays hold'em.
- Human actions: fold, check, call, bet, raise to the limit amount, and a draw of named cards or a count plus cards.
- Bot: solved HU blueprint, then re-solve the current betting round from the public draw counts and both ranges.
- Tournament Play: heads-up freezeout with rising limits, same as today's hold'em tournament Play.
- Review: each decision's strategy, EV, and EV loss, using the Badugi solver.

6-max Play is out of the first slice.

## Visual layout

### Why the hold'em grid fails

Theta's study pages centre on a 13x13 because a hold'em hand is two cards and does not change. A Badugi hand is four cards, suits are part of the hand, there is no board, and the hand changes on every draw. Painting Badugi onto the 13x13 would hide the two facts a player actually uses: how many cards are in the Badugi, and whether the hand is pat or drawing.

Keep Theta's GUI rules: dense but calm, one hub, action colours, mixed hands drawn as mixes, the range view never needs a scroll, selection shared across panels, poker words only. The hub is a Draw × Strength map, not the 13x13.

### What a player looks at

At a bet: Badugi size, the high card of that Badugi, pat or drawing, opponent draw counts, pot, and how many raises remain before the cap.

At a draw: which cards to keep, how many to draw, and whether to break a made hand.

After the last draw: only the made hand matters. Earlier draw counts still matter as public information about the opponent.

### Representations considered

- All 270,725 four-card hands: complete, unusable as a hub. Use only as a drill-down.
- Made-hand ladder, A234 at the top: matches how players rank a finished hand. Weak as the only view, because before a draw the decision is about the draw, not the current rank.
- Draw-count list alone: shows pat vs snow, hides hand strength.
- 13x13: wrong object.

The hub has to change with the street. After the last draw, strength is the hand. Before a draw, draw state and strength together are the hand.

### Chosen hub: Draw × Strength map

A compact map that fits without scrolling, the same role the 13x13 plays in hold'em.

Rows, draw state:

- Pat
- Draw 1
- Draw 2
- Draw 3
- Snow

Columns, current Badugi strength:

- 4-card 4-7
- 4-card 8-T
- 4-card J-K
- 3-card A-6
- 3-card 7-9
- 3-card T-K
- 2-card
- 1-card

That is 5 by 8 = 40 cells. Each cell splits left to right by Theta's action colours, most aggressive first. Cell height is the class weight. A mixed cell is drawn as its mix.

Street defaults:

- Pre-draw: same map, using the hand as dealt. Draw state means the draw the hand would make now.
- After draw 1 and draw 2: Draw × Strength map.
- After draw 3, last betting round: strength map only, with last draw count as a filter. Draw state is history; the made hand decides the pot.

Click a cell to open that class. Hover or pin keeps the same selection in the map, the ladder, the combo list, and the hand panel.

### Ranking view: made-hand ladder

Beside or under the map, a ladder strongest at the top:

- Pat 4-card hands, grouped by high card, A234 first
- Then 3-card, 2-card, 1-card

Each row uses the same action-colour split. This is the review view and the "what beats what" view. The map is the strategy view.

### Hand panel

A selected combo shows four cards in Badugi order, not dealt order:

- Live Badugi cards lit, with one suit slot each
- Dead cards dimmed: paired ranks or repeated suits
- The hand name in player words: "pat 8", "3-card 7, drawing 1", "snow"
- Outs by missing suit, and which of those outs are already dead
- Strategy, frequency, and EV for each legal action

Suits never break a tie, so two made Badugis with the same four ranks are the same strength class. They stay separate combos in the panel because blockers differ.

### Play table

Keep the current Play table: oval felt, you bottom centre, seats, button, bets, pot pill. Change only what Badugi needs.

- Four cards per seat, not two. Yours face up. Theta's face down until showdown.
- No board. The centre shows the pot and the round: Pre-draw, Draw 1, Draw 2, Draw 3.
- After each draw, a public tag on each live seat: Pat, Drew 1, Drew 2, Drew 3, Drew 4.
- Limit move: Fold, Check or Call, Bet or Raise to the one legal amount. No slider, no size chips.
- Draw move: the four cards large. Click a card to discard; it lifts. Pat stands pat. Draw N sends the marked discards. Show the choice before it is sent.
- Keys: F fold, C check or call, B bet or raise, P pat, 1-4 toggle a card, Enter draws, N next hand.

Heads-up Play uses WSOP heads-up blinds and unlimited raises.

### Review

A Badugi hand has eight decisions at most: four bets and three draws, plus showdown. Review lists them in order.

- Each betting decision: round, action, verdict, EV loss, and the Draw × Strength map for your range, your class outlined.
- Each draw decision: cards kept, cards drawn, whether pat or break was in the mix, EV of the chosen draw.
- History shows public draw counts on every street.

### Range input

Do not type 270,725 hands. First syntax, parsed by the server:

- `pat`, `d1`, `d2`, `d3`, `snow`
- `4c8` for 4-card 8 or better, `3c7` for 3-card 7 or better
- exact cards: `As2h3d4c`

The map is the editor: paint a cell, then open combos to trim suits and blockers. A painted cell that includes every suit twin stays suit-symmetric. Trimming one suit and leaving its twins out turns isomorphism off for that solve.

### Phones

Design 390 px first. Play: four large cards, Pat / Draw, and three action buttons, no page scroll. Study: the map first, square or as wide as the screen; the hand panel is a sheet.

### Study page shape

Same skeleton as hold'em postflop, different hub:

- Line on top: bets and draws, with public draw counts
- Actions and frequencies
- Draw × Strength map, never scrolling
- Hand panel beside it
- Made-hand ladder as the ranking tab

Do not reuse the hold'em 13x13, the hold'em range editor, or the hold'em bet slider for Badugi.

## Study and MTT

After HU Play works:

- `badugi_solve` / `badugi_load`: a named spot with stacks, limits, players remaining in the tournament, and the raise-cap mode.
- Chip EV first. ICM uses existing payouts.
- Bracelet preset: 6 players, 25,000 chips, ante 0, WSOP limit structure once the opening levels are confirmed.
- Saves: `.theta` files name the game, table size, limits, cap, and draw state. Round-trip tests in the save tests. A hold'em opener still refuses a Badugi file by name until the Badugi opener exists.
- Every solve stores the correctness layer, the accuracy reached, and whether bunching, abstraction, or sampling was on.

## Phases

Each phase ends with tests, docs, and no hold'em regression. A phase does not ship until its correctness checks pass. Each phase lands as one or more thin slices, from a slot, in the order in "Landing beside other work". Public operations and `docs/USAGE.md` land together: `scripts/check-docs.sh` fails when an operation is undocumented.

1. Foundations and rules. Badugi evaluator, suit-twin map (16,432 classes), 2 to 8 player rules, draws, reshuffle, cap, showdown. Exhaustive ranking tests. Brute-force showdown and side pots up to 8. Pair-by-pair showdown against the sweep.
2. Heads-up solver. Last-round exact CFR, separate best-response checker, textbook polar spot, tiny exact game, then full-hand public-chance MCCFR. Keep every live hand and tie suit twins. Price memory before the build. Store the current street, not every draw-count line. Vector updates, precomputed ranks, sampled draws. Small-game brute force. Results under `results/`. A reduced canonical solver is later, and only after it matches this full list.
3. Heads-up Play. Rules, session, bot, review, GUI and CLI. Play table, draw panel, and review follow the Visual layout section. Hold'em Play goldens unchanged.
4. Multiway chip EV, only after the heads-up solver is measured. First 6-max spots that have folded to two players. Then sampled 3-way, checked on a tiny exact 3-way game. Then abstracted sampled 6-max, only if 3-way passed. 7 and 8 refused until the solver can run them.
5. MTT. ICM and tournament spots, 6-max preset, raise cap tied to players remaining in the event. No exact 6-max claim.
6. Docs and operations. `README.md`, `docs/USAGE.md`, `docs/agents.md`, generated `docs/operations.md`, `docs/reference/play.md`, saves, crate READMEs. `scripts/check-docs.sh` and `scripts/check-arch.sh --strict`.

## Out of scope for this plan

- 2-7, A-5, Badeucey, Badacey, mixed-game rotations
- 9-max Badugi
- GPU kernels
- Nodelocks
- Changing current hold'em solver answers
- Reusing the hold'em 13x13 grid for Badugi ranges
- Treating a commercial Badugi solver as the definition of correct
