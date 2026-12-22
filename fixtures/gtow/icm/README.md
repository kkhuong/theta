# GTOW ICM reference spots (2026-12-17)

Preflop ICM spots from three real tournaments, with realistic stacks and average stacks at each stage, built so theta
can be compared with GTO Wizard (GTOW) custom ICM solves now and later. Requested, with the events chosen by the owner,
2026-12-17. How the spots were derived, sources and caveats: `results/gtow_icm_reference_2026-12-17/README.md`;
the builder that writes these files: `results/gtow_icm_reference_2026-12-17/build_spots.sn` (re-run it to rebuild;
it keeps any collected `gtow` block).

## Files

| File | Contents |
|---|---|
| `spots.json` | Index (`theta-gtow-icm-index/1`): one row per spot with event, stage, players left, blinds/ante, average stack in bb, model, table stacks in bb by position, what is estimated, and whether GTOW data is in the spot file |
| `<spot>.json` | One spot (`theta-gtow-icm-spot/1`), self-contained: tournament, stage, table, sources, the GTOW inputs, theta's `nash` request and (once collected) GTOW's solution |

## Spots

| Spot | Tournament | Stage | Left | Blinds / ante | Avg | Table (bb, action order) |
|---|---|---|---|---|---|---|
| `a1_bubble_441` | 2025 WSOP Paradise $25K Super Main | money bubble, paid + 5 (combined field) | 441 | 40k/80k, BB ante 80k | 41.0bb | U8 92.2 U7 10.0 LJ 38.8 HJ 16.3 CO 65.0 BTN 30.2 SB 47.3 BB 23.8 |
| `a1_itm_202` | same | in the money, Day 3 start (real table T101) | 202 | 100k/200k, BB ante 200k | 35.9bb | U8 16.4 U7 41.2 LJ 104.8 HJ 65.5 CO 16.6 BTN 48.2 SB 14.5 BB 24.0 |
| `a1_ladder_24` | same | late ladder, Day 4 start (real table T133) | 24 | 1M/2M, BB ante 2M | 30.1bb | U8 44.0 U7 35.0 LJ 31.3 HJ 57.7 CO 31.6 BTN 16.6 SB 8.2 BB 16.2 |
| `a1_ftbubble_9` | same | final-table bubble, 9-handed redraw | 9 | 2M/4M, BB ante 4M | 40.2bb | U9 16.9 U8 91.9 U7 4.2 LJ 49.6 HJ 13.2 CO 33.6 BTN 91.4 SB 24.0 BB 36.9 |
| `a1_ft_8` | same | final table | 8 | 2M/4M, BB ante 4M | 45.2bb | U8 41.2 U7 141.8 LJ 37.5 HJ 32.6 CO 8.2 BTN 28.6 SB 52.8 BB 19.0 |
| `a2_mid_137` | 2026 WSOP Paradise $10K GGMillion$ | mid-ladder (sampled table) | 137 | 20k/40k, BB ante 40k | 34.0bb | U8 72.5 U7 10.2 LJ 33.1 HJ 15.5 CO 52.9 BTN 25.5 SB 41.8 BB 20.0 |
| `a2_ft_8` | same | final table | 8 | 250k/500k, BB ante 500k | 46.6bb | U8 49.4 U7 8.5 LJ 47.4 HJ 7.2 CO 73.0 BTN 123.0 SB 40.5 BB 23.8 |
| `b_mid_40` | CoinPoker PGT Side T11 Mini Final Cut 6-Max | mid-money (real hand at 39 left, 5-max table) | 39 | 30K/60K, ante 10K each | 31.0bb | HJ 26.3 CO 17.4 BTN 16.8 SB 66.4 (hero) BB 14.2 |
| `b_ft_6` | same | final table, 6-handed (real hand) | 6 | 150K/300K, ante 50K each | 40.3bb | LJ 58.0 HJ 22.8 CO 48.5 BTN 69.8 SB 21.1 BB 21.5 (hero) |
| `b_3h` | same | 3-handed (real hand) | 3 | 500K/1M, ante 167.5K each | 24.2bb | BTN 41.7 SB 10.4 (hero) BB 20.4 |

Each spot's `estimated` list says what is not straight from a real count (read it before trusting a spot as "real").

**Multi-flight events (A1, A2)** (our rule, 2026-12-17). A Day 1 flight spot would be its own tournament
(`field: "flight"`: that flight's entries, players left and real stacks, and a standard payout ladder of the prize
pool that flight collected, paying the share of the flight that makes Day 2 or is paid on Day 1; the ladder and its
scaling recorded in the spot). This holds even when making Day 2 is not a cash (e.g. the WPT World Championship): the flight is still
modelled as its own tournament with a standard ladder of its collected prize pool. From Day 2 on, all flights are one field (`field: "combined"`): entries = all flights,
players left = the combined count, field stacks = the union of the flights' bagged or current stacks, and the real
combined prize pool and payout ladder (whose bubble may come later, on Day 2 or 3). Every spot here is Day 2 or later, so a1/a2 spots are `"combined"` (none is a
`"flight"` spot); b is one field (`"single"`).

**Real money bubble, per event** (it can fall on Day 1 or later; taken from each event's results, never
assumed): A1 bubbled on **Day 2**, each Day 2 flight on its own (Day 2a at 234 left in L17, Day 2b at 204 left in
L18); A2 bubbled on **Day 1**, each of the five flights at the end of its own Day 1 (~15% paid per flight); B (online,
one field) bubbled at 112 left on its only day. Each spot records `vs_real_bubble` (before / at / after the real
bubble) and each tournament `real_bubble` (day and detail): `a1_bubble_441` is at the combined field's bubble (which
never happened as such), every other spot is after the real bubble, in the money.

Every spot keeps the field: `stage.entries` (total entries), `stage.players_left`, `stage.places_paid`, and
`stage.field` (the other tables' stacks in chips and bb, their count and average) = what GTOW gets as
left / entrants / others; the same numbers are in `spots.json`.

## What is real and what is sampled, per spot

| Spot | Real | Sampled / estimated |
|---|---|---|
| `a1_bubble_441` | Entries, payouts, total chips, level L17 (the level of the Day 2a flight's bubble), the stack sizes (the union of both flights' real Day 2 seat-draw counts: Day 2a 420 + Day 2b 312 stacks, L11) | **Combined field** (Day 2 on, our rule): the flights are one field, so the bubble = paid + 5 = 441 of the combined count. In reality Day 2a (233 paid) and Day 2b (202 paid) bubbled separately at 234 and 204 left, and no count exists at either bubble: the 441 stacks are the 732 real flight stacks resampled at 441 quantiles and scaled to all 1,445,500,000 chips; the table is 8 of them at evenly spaced ranks, the other 433 the field |
| `a1_itm_202` | Everything: Day 3 seat draw, table T101, the other 194 stacks, L21 | Button seat (put on seat 8) |
| `a1_ladder_24` | Everything: Day 4 seat draw, T133 + the 16 others, L31 | Button seat |
| `a1_ftbubble_9` | Everything: 9-handed redraw, L34 | Button seat |
| `a1_ft_8` | Everything: official FT seat draw, L34 | Button seat |
| `a2_mid_137` | The 137 stacks (real count, L20), payouts, entries | Which 8 of the 137 share a table (8 mid-quantiles); the other 129 are the real remaining counts. A2 had no field-wide bubble either (flights bagged into the money) |
| `a2_ft_8` | Everything: FT seat draw, L31 | Button seat |
| `b_mid_40` | VAULT hand cp-1794796206 (39 left, L27 30K/60K, ante 10K, 5-max table, button seat 3): blinds, ante, players left, all five stacks, seats, names; payouts, entries | The 34 other stacks (shape of A2's 137-left counts scaled to the remaining chips); no hand was dealt at exactly 40 left, 39 is the nearest full table |
| `b_ft_6` | VAULT hand cp-1794801634 (6 left, first 6-handed hand, L36 150K/300K, ante 50K, button seat 3): everything (all six stacks, seats, names, blinds, ante); payouts, entries | none |
| `b_3h` | VAULT hand cp-1794805462 (3 left, first 3-handed hand, L43 500K/1M, ante 167.5K, button seat 1): everything | none |

B caveat: the six stacks at 6 left add up to 72,504,000 (3 left: 72,502,500), 804,000 more than 717 x 100,000 from
VAULT's tournament row, so the real entry count may be about 725; entries and payouts are used as VAULT has them.
The hero's VAULT name in B is `gtofinance` (`hero: true` on that row). Before 2026-12-17 (second build) the three B spots
were estimated from a screen read at 71 left and a misread level (BB 220K): that was wrong, the 6-left level is BB 300K.

GTOW custom ICM solves of all 10 spots were collected on 2026-12-17 (the three B spots on their earlier, estimated inputs:
they are marked `gtow.stale: true` with `stale_reason`, and `gtow_stale` in `spots.json`, until re-solved on the real inputs) (each spot's `gtow` block: every seat's RFI, SB
and BB vs every open, per hand by name; Ks7d2c SRP flop nodes for `a1_ft_8`, `a2_ft_8`, `b_ft_6`); details in the
results README.

## Ante structures

- **WSOP Paradise (a1, a2), live: big blind ante = 1 BB**, paid by the big blind alone (80k at 40k/80k). The
  posting order for a short BB is not stated by PokerNews or any structure sheet found; TDA RP-11 (blind first) is
  assumed, which is theta's `bb_blind_first`. It matters only when a BB has less than blind + ante behind (none of
  these spots: the shortest BB is 16.2bb). In GTOW: `players[BB].ante = 1.000`, every other seat `0.000`
  (`GW.build(..., {bbAnte: 1})`).
- **CoinPoker (b), online: every player posts an ante of BB/6** (VAULT: 270 at 1,600, 5,850 at 35K, 10K at 60K, 50K
  at 300K, 167.5K at 1M). 6 players put 1 BB of antes in; 5 players 0.83 BB; 3 players 0.5 BB. theta: `ante` = per-player amount,
  `ante_type: "regular"`. GTOW: `ante` per player (`PER_PLAYER`).
- Stacks are always **before posting**, the ante comes out of the stack (not on top).

## Units

Chips everywhere (`chips`, `small_blind`, `big_blind`, `ante`, `total_chips`, `other_stacks`), with bb copies
(`bb`, `avg_stack_bb`, `gtow_input.*_bb`) = chips / big blind, 4 decimals. Payouts in the tournament's currency
(USD for a1/a2, USDT for b); ICM EVs from either solver are in that unit.

## Spot file format (`theta-gtow-icm-spot/1`)

- `id`; `field` (`combined` / `flight` / `single`); `vs_real_bubble` (before / at / after the event's real money bubble)
- `tournament`: `key` (a1/a2/b), `name`, `venue`, `date`, `buy_in`, `currency`, `entries`, `start_stack`,
  `total_chips` (entries x start stack), `prize_pool` (headline), `payout_sum`, `places_paid`, `payout_note`,
  `payouts` (one per place, 1st first), `payout_bands`, `structure` (`level_minutes`, `ante`, `ante_order`,
  `levels_used`: level -> [sb, bb, ante]), `table_size`, `real_bubble` (`day`, `detail`), `flights`.
- `stage`: `name`, `players_left`, `small_blind`, `big_blind`, `ante` (BB-ante amount for a1/a2, per-player ante for
  b), `ante_kind` (`bb_ante` / `per_player`), `ante_total_bb` (antes in the pot), `total_chips` (table + other
  stacks: the published counts, so the live events are off the theoretical total by PokerNews rounding, under 0.5%),
  `avg_stack_chips`, `avg_stack_bb`, `model` (`mtt_icm` with other tables, `icm` at a final table), `entries`,
  `places_paid`, `in_the_money`, and `field`: `table_players`, `other_players`, `other_stacks` (chips),
  `other_stacks_bb`, `other_total_chips`, `other_avg_bb`.
- `table`: `size`, `button_seat`, `players` in preflop action order (first to act ... BTN, SB, BB): `pos` (ours,
  counted back from the BB: U9 U8 U7 LJ HJ CO BTN SB BB), `pos_gtow` (GTOW's name), `seat` (real seat number),
  `chips`, `bb`, `name` (when a public chip count or VAULT gave it), `hero: true` (the VAULT player, B only); `note` says how the table was chosen. Real button seats
  were never published for A1/A2: the button is put on the highest seat. B's are the real buttons from VAULT.
- `estimated`: what is sampled, scaled, constructed or assumed.
- `sources`: `[{url, fetched}]`.
- `gtow_input`: what goes into GTOW: `stacks_bb`, `positions`, `ante`, `icm` (`left`, `entrants`, `avg_bb`,
  `others_bb` = the other tables' stacks, `payouts` = the first `players_left` places, `prize_pool`).
- `theta_request`: `{operation: "nash", args}` with `args` = `stacks` (chips, action order), `big_blind`,
  `small_blind`, `ante`, `ante_type` (`bb_blind_first` / `regular`), `equity` (`{model: "mtt_icm", payouts,
  other_stacks}` or `{model: "icm", payouts}`), exactly as `docs/USAGE.md` §5-6. No `tree` (push/fold by default):
  add the GTOW sizes to compare raise trees. Not run.
- `gtow` (when collected): `stale` + `stale_reason` (set by `build_spots.sn` when the spot's inputs changed after the solve;
  the solution below is then for the old inputs), `collected`, `tree_id`, `solution_id`, `url`, `inputs_as_entered` (the exact GTOW
  payload), `build_spec`, `root_players` (stacks, EV, GTOW's `tournament_evs_converter`, `icm_dollar_equity`),
  `field_model`, `opens` (each seat's open sizes and frequencies), `nodes` (name in our positions -> `line`,
  `actor`, `pot_bb`, `actions`, `rebuilt_pct`, `check`, `landmarks`, `reach[169]`, `hand_ev[169]`,
  `strategy{code: [169 %]}`, `ev{code: [169]}`), `postflop` (3 spots), `issues`.

## Loading a spot

```sh
jq '.theta_request.args' fixtures/gtow/icm/a1_ft_8.json > /tmp/a1_ft_8.json
theta --json call nash @/tmp/a1_ft_8.json            # add a tree first for raise/call play
```

or in a script: `json.load(open('fixtures/gtow/icm/a1_ft_8.json'))['table']['players']`.
