# Player models

Paused since January 2027: player models have known faults, and the app hides them for now.

A player model is a saved opponent profile: how often he folds, calls, raises and goes all-in before the flop, by
position and spot, and his tendencies after the flop, by street. theta uses models three ways: on seats of a preflop
solve (locked, or with *trust the read*), locked onto one player of a postflop solve (*play as model*), and in
postflop reports against a model. Task guide: [USAGE.md §19](../USAGE.md#19-player-models). Code:
`crates/theta-api/src/models/` (profiles, VAULT, preflop), `crates/theta-study/src/models/postflop.rs` and `spots/as_model.rs` (play as model),
`crates/theta-preflop/src/nash/rnr.rs` (preflop trust the read), `crates/theta-postflop/src/decisions.rs` (the
solver's part: every decision of a player visited and locked; it knows no model), GUI `crates/theta-server/web/app/js/models.js`.

The behaviour follows GTOpen's player models, evidence labels and "Play as model" (github.com/MatthewPDingle/GTOpen,
Apache-2.0: docs/using_gtopen.md, docs/model_evidence.md, docs/player_types.md, docs/technical_reference.md). Nothing
was copied: the format, the code and the preset numbers are theta's own; the files credit GTOpen where an idea came
from it.

**Use.** Study only. There is no HUD, no overlay, no site connector, and models never read a live table.

## The profile

JSON, one file per model (`<name>.json`) in the models folder: the `dir` argument, else `THETA_MODELS_DIR`, else
`models/` in theta's user data dir (`~/Library/Application Support/theta/models` on macOS,
`$XDG_CONFIG_HOME/theta/models` or `~/.config/theta/models` on Linux, `%APPDATA%\theta\models` on Windows).

```json
{
  "name": "villain1", "description": "…", "kind": "custom | vault | preset",
  "preflop": {
    "BTN": {"rfi": {"fold": 0.45, "call": 0.05, "raise": 0.5, "raise_to_bb": 2.2}},
    "any": {"vs_open": {"fold": {"value": 0.71, "evidence": "measured", "n": 412}, "call": 0.2, "raise": 0.09}}
  },
  "postflop": {
    "flop": {"cbet": 0.75, "fold_to_bet": 0.4},
    "any": {"lead": 0.08, "stab": 0.45, "raise_vs_bet": 0.07, "fold_to_raise": 0.55, "reraise": 0.05, "bet_size_pct": 60}
  },
  "source": {"vault": {"who": "population", "hands": 8043, "filters": {…}}}, "created": "…", "updated": "…"
}
```

- **A number** is a frequency 0..1 (sizes: big blinds, a multiple, or % of the pot) or `{value, evidence, n}`.
  `evidence`: `measured` (needs `n`, the number of times the decision was seen) or `estimated`. A bare number is
  estimated. A number left out is **equilibrium**: the seat plays theta's equilibrium there. The labels say where a
  number comes from, not how reliable it is (as GTOpen's): a measured number with a small `n` is still noisy.
- Editing a measured number makes it estimated (the GUI does this as you type): it no longer matches what was counted.
- **Positions**: a seat's numbers are looked up under its own name in the profile (`UTG+1`, `BU` …; answers say U8, BTN), then its group (`EP` for every
  seat before the lojack, `BTN` for the button), then `any`. `LJ`, `HJ`, `CO`, `SB`, `BB` are their own groups.
- **Preflop spots** (what happened before the decision on the street):

| spot | the decision |
|---|---|
| `rfi` | first in: everyone before folded |
| `vs_limp` | first action, facing limpers and no raise (the big blind's check option too) |
| `vs_open` | first action, facing one raise |
| `cold_vs_3bet` | first action, facing two or more raises |
| `vs_3bet` | made the first raise (open or iso-raise), facing a re-raise |
| `vs_4bet` | made a later raise (3-bet or more), facing a re-raise |
| `limp_vs_raise` | limped or completed, facing a raise |
| `call_vs_raise` | called a raise, facing another raise |
| `any` | fallback for every spot of the position |

  Actions: `fold`, `call` (also check and limp), `raise`, `allin`; sizes `raise_to_bb` (a first raise) and `raise_x`
  (a re-raise as a multiple of the raise it faces). The frequencies of a spot add up to at most 1.
- **Postflop tendencies** by street (`flop`, `turn`, `river`, `any` as the fallback):

| key | meaning |
|---|---|
| `cbet` | bets when he made the last raise of the street before (the preflop raise on the spot's first street) and nobody has bet yet |
| `lead` | bets first into the player who made the last raise of the street before (donk bet) |
| `stab` | bets when checked to, or first when nobody raised the street before |
| `fold_to_bet`, `raise_vs_bet` | facing a bet |
| `fold_to_raise`, `reraise` | facing a raise |
| `bet_size_pct`, `raise_size_pct` | the usual size, % of the pot (a raise: % of the pot after calling; default the bet size). Without one the solve's sizes are scaled up, noise included: `size_warning` says where that matters (USAGE.md, "Reports against a player model") |

- **Presets** (built in, read-only; copy one to edit it): `station`, `nit`, `maniac`, `reg`. Estimated, typical values;
  the four types follow the shape GTOpen measured on 2009 25-50NL cash data (player_types.md), simplified and adjusted
  for tournament play. They are a start, not a measurement: a VAULT model of the real pool is better.

Operations: `model_list`, `model_get` (also returns the vocabulary above), `model_save` (`overwrite: true` to edit),
`model_copy`, `model_delete`. CLI `theta models list|show|copy|delete|save|vault`. In `nash`, `preflop_trust`,
`postflop_report` a model is given by name or inline; names become the profile before the solve cache sees the call,
so an edited model is a new question for the cache.

## From VAULT

`model_from_vault` reads VAULT's database (`db`, else `VAULT_DB`, else `~/Library/Application Support/Hand
Vault/hand-vault.db`) through the `sqlite3` program: `-readonly`, `PRAGMA query_only`, the URI `mode=ro`, and
`immutable=1` when the folder cannot take SQLite's lock files. Nothing is ever written; the test checks the file is
untouched.

- The rows: `SELECT big_blind, data FROM hands` with the filters (`site` from the hand's JSON, `format`, `tour_type`,
  `players_dealt` range, `played_at` range); then the hand's own JSON is replayed. `player` keeps one player (exact
  name); without it, every opponent (`include_hero` adds the hero). `min_bb` / `max_bb`: the player's stack at the start
  of the hand.
- Preflop: each decision of a kept player goes to its spot (the table above) by its position (VAULT's `U7`-`U9` → `EP`,
  plus `any`); `allin` is a raise that is all-in (VAULT's `isAllIn`), an all-in that only calls is a call. Sizes: the
  median raise.
- Postflop: the aggressor is the last bettor or raiser of the street before (the last preflop raiser on the flop; none
  after a checked-through street); then cbet / lead / stab when nobody has bet, the facing-a-bet and facing-a-raise
  numbers after. Sizes: the median, % of the pot before the bet (raises: of the pot after calling).
- Each number is `measured` with `n` = the decisions of that spot (a size: the bets counted). Spots under `min_n`
  (default 20) are left out (equilibrium).
- Checked against VAULT's own `actions` table (test `vault_model_matches_a_direct_count`): the population's first-in
  decisions on the button and its folds facing one flop bet, counted by SQL, equal the replay's counts and shares.

## Raise corrections (profile version 2)

A model's entry gives one answer per position and spot. Facing a raise, real players answer by context: who raised,
how big, how deep, and with what. **Raise corrections** carry that context, measured, after GTOpen's measured raise
corrections (PR #223, v1.43.0, docs/raise_corrections.md; ideas only). GTOpen fits 420 log-odds weights per situation;
theta keeps counted tables, so every number keeps its evidence label and its `n`. Code:
`crates/theta-api/src/models/corrections.rs` (moves to `theta-study` in the refactor).

```json
"version": 2,
"corrections": {
  "BB": {"vs_open": {
    "base":  {"fold": {"value": 0.591, "evidence": "measured", "n": 4459}, "call": …, "raise": …, "allin": …},
    "cells": [{"raiser": "BTN", "size": "<10%", "stack": "20-35bb", "fold": {…, "n": 212}, …},
              {"raiser": "*", "size": "60%+", "stack": "*", "fold": {…}, …}, …],
    "hands": [{"hand": "pair", "fold": …}, …], "hands_base": {…}
  }}
}
```

- **Where**: under the same position and spot keys as the preflop entry it corrects, only for spots that face a
  raise (`vs_open`, `cold_vs_3bet`, `vs_3bet`, `vs_4bet`, `limp_vs_raise`, `call_vs_raise`).
- **Context of a decision**: `raiser`, the last raiser's position group (EP, LJ, HJ, CO, BTN, SB, BB); `size`, the
  raise faced (the total it is to, at most the player's stack) as a share of the effective stack: `<10%`, `10-20%`,
  `20-35%`, `35-60%`, `60%+`; `stack`, the effective stack (the player's stack and the largest other stack not folded,
  before blinds and antes) in bb: `<12bb`, `12-20bb`, `20-35bb`, `35-60bb`, `60bb+`. The size in bb is the share times
  the stack, so the (size, stack) grid covers both of GTOpen's size measures.
- **Cells** name one, two or three of the dimensions (`*` = any). The lookup takes the first cell that exists in this
  order: raiser+size+stack, size+stack, raiser+size, size, raiser+stack, stack, raiser; none: the entry as it is.
- **Applying**: each action of the entry is multiplied by `cell / base` and the result rescaled to the entry's total
  (an action the base never saw keeps its share). On an unchanged VAULT model this is exactly the cell's shares; on an
  edited entry the correction acts on top of the edit.
- **Hand rows** (optional): the shares by hand group (`pair`, `suited_ace`, `offsuit_ace`, `suited_broadway`,
  `offsuit_broadway`, `suited_connector`, `suited_other`, `offsuit_other`). The groups' shares are fitted
  (iterative proportional fitting) so the decision's totals stay the corrected ones, then each group is filled by
  least EV loss inside the group. `model_from_vault` counts them only when every counted decision's cards are known:
  a model of the hero (`player` = the hero's screen name). An opponent's cards show only at a showdown, never on a fold,
  so a population hand table would be biased; it is left out and the result says why.
- **Evidence** on the result's node (`nash` `models.nodes[].correction`): `applied`, `note` ("Corrected for this
  raise"), `situation` (raiser, faced_bb, faced_pct, effective_bb, size, stack), `cell` used, `evidence` (`measured`
  with the cell's `n`, `estimated` when a number of the cell was edited, or `fallback`: no cell, the entry's own
  numbers), `before` and `after` the correction, and `hands` (the groups used). The node's `targets` hold the corrected
  numbers with the cell's evidence and the entry's own number as `uncorrected`. GUI: the Preflop side panel's model
  box says "Corrected for this raise" with the context and the cell's `n`; the Models page lists how many situations
  and cells a model carries.
- **Counting** (`model_from_vault`, on by default; `corrections: false` or `theta models vault --no-corrections` to
  leave it out): every counted decision facing a raise adds to each of its seven cells and to the base; a cell needs
  `min_n` decisions. Test `correction_counts_match_a_direct_sql_count` checks the BB's cells by raiser against VAULT's
  `actions` table.
- **Versions**: a profile without corrections is written exactly as before (no `version` field: version 1), and
  version 1 files load unchanged. A profile with corrections is written as version 2; a version above 2 is refused
  with "written by a newer theta". Models without corrections (presets, version 1 files) play to the last bit as
  before corrections existed (test `models_without_corrections_are_bit_identical`, against the previous build's
  results).

## Models on seats before the flop

`nash` with `models: {seats, hero, trust, dir, equilibrium_iterations}` on the enumerated engine (push/fold and
raise/call/limp trees; the Monte Carlo engine refuses models). The GUI: the Preflop page's Player models section.

1. The hand is solved once without models (`equilibrium_iterations`, default the call's `iterations`).
2. Each decision of a modelled seat, top-down, gets a **read**: a whole strategy per hand class.
   - The model's numbers for its position and spot are moved onto the actions this tree has (all-in and raise merge when
     the tree has only one of them; a limp the tree cannot make folds). Actions the model leaves out share the
     remainder in the equilibrium's proportions.
   - The classes are filled **by least EV loss** (as GTO Wizard's frequency lock): all-in, then raise, then call take
     the classes with the largest equilibrium EV gain of that action over what is left, until the model's share of the
     seat's range is reached; the rest folds. The range is the read's own (the model's earlier decisions), so a nit's
     open range is narrow and his 3-bet facing range is too. A raise goes to the model's size (`raise_to_bb`,
     `raise_x`) when it gives one, else to each class's best size.
   - A decision the model has nothing for plays the equilibrium strategy (evidence `equilibrium`).
3. Without `trust` the reads are locked (every action): the other seats adapt, the maximal exploit. With `trust` see
   below.

The result's `models`: `seats` (model, kind, evidence counts), `nodes` (per decision of a modelled seat: path, seat,
spot, the entry used (`model_position`, `model_spot`), `targets` with evidence and `n`, `frequencies` reached,
`equilibrium` before the models), `decisions` and `modelled`, and with trust and a hero `trust_readout`.

## Trust the read before the flop

Restricted Nash response (Johanson, Zinkevich & Bowling 2007), after GTOpen's preflop hero mode, on theta's
enumerated engine (`theta-preflop/src/nash/rnr.rs`). Each modelled seat is, for the whole hand, its read with probability
`trust` and otherwise a **free type** that keeps learning; independently per seat. Nobody else knows which, so the
tree plays the mixture. At a decision the mixture is the two types weighted by how likely each is to have got there,

    λ(h) = p·R_read(h) / (p·R_read(h) + (1 − p)·R_free(h)),   σ = λ·read + (1 − λ)·free,

with `R_type` the product of that type's strategies above, so the end nodes receive exactly `p·R_read + (1−p)·R_free`.
A class's value never depends on its own player's reach, so the values are exact wherever they are linear in each
opponent's reach (2-way pots, fold wins, the three-way tables; chip EV and ICM alike).

- The free type learns with the solver's own algorithm (Fictitious Play or CFR+) on its own strategy, step state and
  regrets, from its own continuation values: the bottom-up pass keeps one extra EV slot per ruled seat, the top-down
  pass two extra reach slots (read, free).
- **Anchors** (tests `trust_one_is_the_locked_solve_and_zero_the_unlocked`, in theta-preflop and theta-api): trust 1 gives
  the locked solve's strategies to the last bit with Fictitious Play (the default); trust 0 the unlocked solve's, to
  the last bit, when trust is set on a fresh tree. With CFR+ the free type draws from the random generator of the
  first 25 iterations, so the anchors hold to convergence, not to the bit.
- **Readout** (`models.trust_readout`, in the result's unit, start equity included as in `ev`): the hero's EV against
  the reads (`ev_vs_read`), against the mixture the solve faced (`ev_vs_mix`), against the free types
  (`ev_vs_adapting`), and heads-up in chip EV without rake the worst case (`worst_case` = the hero's EV minus the free
  seat's best-response gain). With three or more players an adapting seat maximises its own EV, so "adapting" is not
  a worst case, and under ICM adapting seats can even help the hero (as GTOpen notes).
- **Sweep** (`preflop_trust`): the levels 1, .9, .8, .7, .5, .25, 0 (or a list), each warm-started from the last (the
  free types keep what they learned; the step size restarts), `iterations` each. Returns `points` and the last level's
  solve under `result`.

## Play as model after the flop

`postflop_play_as_model {handle, model, player, aggressor, streets, off, accuracy, max_iterations}` on a solved
2-way spot of theta's kernel. GUI: Postflop page, Play as model box; the model is the first chip of the locks bar,
and a click on it drops trust the read down over the grid (× or Esc close it).

- Every decision of `player` (`theta_postflop::solver::decisions`) is put in its kind (the postflop table above;
  `aggressor` is the preflop raiser, `none`: every first bet is a stab) and gets the model's numbers for that street,
  else `any`.
- **Fit** (`fit: "folds"`, the default since 2026-12-28; the owner: "yes like fold bad hands first", "but obviously
  blockers and unblockers consideration also important"): the folds go to the hands that lose least by folding. To fold more
  than the solve, the hands worth least fold first and those that lose most by it last; to fold less, the best of the
  folding hands come back first. It goes combo by combo (never the 169 classes), each by its own EVs against the other
  player's range without its two cards, bunching weights included: that is where blockers and unblockers come in, with no
  score of their own. A hand's loss is the best it can go on with (the call or a raise; on the model's size where it has
  one) over the fold, not what its own mix is worth: a losing raise that the solve has not put right yet would make a hand fold that
  gains by a call. Raises are then scaled by one factor within what goes on; where nobody has bet
  yet, bets are scaled as with `scale`.
  - *Near-ties.* A bluff-catcher the solve mixes is worth nearly the same called and folded, and its order by EV would be
    the solve's noise. Where a hand's two EVs are closer than what the solve leaves the worse-off player to gain per hand
    (its own accuracy), the hands the solve folds more often fold first. Hands further apart start wholly on their better
    side: the little the solve plays on the other is not converged.
  - The hand at the border (with its suit twins) is mixed, so that the number is met.
  - Cost: about 5 iterations of the solve (measured with `ev`, the same walk: results/model_fit_ev_2026-12-28).
- **`fit: "ev"`**: bets, raises, c-bets, stabs and leads by smallest EV loss too, before the folds. Not the default: an action
  the solve never takes has no settled EV (on 7s7d2c, where it never bets, tens lost 6.8 by a bet in one solve and 1.0 in
  another, pot 100), so another solve of the same spot can give another range and a very different answer.
  The EV against a model fitted to a solve depends on which of several equally good strategies that solve found. On the one spot measured (Kh7d2c, pot 100, 200 behind,
  a model that bets 60 %) it went from 89.7 to 93.0 between solves that agree on what the spot is worth without the model: 3.3 % of the pot (results/drop_hrc_mode_2027-01-01). An action a hand
  never took is worth what its best play after it gives.
- **`fit: "scale"`** (the only way until 2026-12-28; every older result was made with it): each hand's bet-or-raise share is scaled
  by one factor until the range bets the model's share (going up, each hand's not-betting share shrinks by one factor),
  all of it on the size nearest the model's usual size; then the fold share of what does not raise, likewise. Hands keep
  the solved strategy's order of preference, but a strong hand folds as readily as any other that calls: a nit's 70 %
  had top set fold 45 % of the time where the solve never folds it.
- With both the locks are suit-symmetric, so a suit-isomorphic tree stays reduced.
- **Hands that never fold** (`theta_postflop::unbeaten`): on the river a hand that nothing the other player may hold there
  (weight above 0) beats does not fold, whatever the model's number; a tie counts as unbeaten, so the nuts never fold and
  nobody folds where the board plays. The other hands make up for it. Where they cannot, `model.never_folds` says at how
  many decisions, and for the worst what was asked and reached. The same rule holds for every fit of `postflop_lock`, the
  exploit ladder and the app's *Set frequencies*. It does not hold for a nodelock written for exact hands, nor for
  `nash`'s `frequency_locks` (Monte Carlo): those are HRC's, and after the flop a bucket of hands plays as one.
- **Another number.** With a model on the spot already, that one goes off and the spot is solved without it before the new one is
  fitted (`solved_without`): the strategies on screen are the other player's answer to the old numbers. So a new number gives what
  `off` and then the new one gives. The same model put on twice changes nothing.
- An opened file with a model on it knows whose it is and by which fit (`model.from_file` in `postflop_locks`, with its name as
  `model`; its numbers are not in the file): the quiz, trust the read, `off` and the next model go by it.
- A decision without a number for it stays free (it adapts). The user's own node locks are left as they are.
- Then the spot is solved again, to its own accuracy where the call names none (`max_iterations` 0: lock only, `postflop_resolve` later): where the model fixes every
  decision, the other player's exact best response in one walk; where it leaves one free, the other player's regrets
  start from nothing (GTOpen's cold-hero restart, `Game::restart_cold_hero`; the averages and the DCFR clock restart
  too, the modelled player keeps his regrets where he is free), as at each `postflop_trust` level below 1
  (results/cold_hero_2026-12-22). The fit runs on all cores (each deal's subtree in parallel, the same locks as one
  thread). `postflop_locks` returns the
  model (`model`: player, name, decisions locked, free, by kind, the evidence used); `postflop_trust` treats the
  modelled player as the read (the hero is the other player). `off: true` removes the model's locks.
- **Reports**: `postflop_report` `villain_model: {model, player, aggressor, trust}` solves every flop with the model on
  that player (and trust below 1 for the other); each flop's row has `villain_model`, with
  `solved_again` for the solve against the model (`device`, `iterations`, `exploitability_pct`, `exact_best_response`,
  `note`). `device` `both` shares the flops between the CPU and the GPU (2026-12-24), except with trust below 1, which
  the CPU solves. The report cache keys on the model's content.

## Limits

- Preflop models need the enumerated engine. Postflop play as model needs theta's kernel (not Pio's algorithms) and an
  uncompressed tree.
- A preflop read fills hands by the equilibrium's EVs: the model gives frequencies, not hand ranges. A model that says
  "calls 60%" calls with the 60% that lose least by calling at equilibrium, not with the hands a real player picks.
- VAULT's population mixes every opponent; stack depth, table size and tournament type change behaviour, so filter.
- A model saved by `model_from_vault` stores the filters and counts under `source`; regenerate it after importing
  more hands.
- Postflop models are frequencies per kind of decision, not per hand class or board texture.

## Results

Measurements and exact settings: `results/models_2026-12-15/README.md`.
