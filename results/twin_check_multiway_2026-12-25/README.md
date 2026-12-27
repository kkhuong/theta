# The suit check for three and four players (2026-12-25)

A suit-reduced tree leaves turn and river cards out and reads their values from a twin card with the hands' suits swapped. That is the real game only while suit twins (two hands that
are each other with the suits swapped) play alike. Since 2026-12-24 every 2-way accuracy walk checks it (`results/suit_check_2026-12-24`). The multiway solver only kept twins equal while
writing: had one writer forgotten, the reported gain would have been too good and nothing would have said so. This is step 1.5 of `results/cleanup_2026-12-25/1_matching_suits.md` for `multiway/`, and the
second half of its point 3: a combination nobody tested solves without the shortcut.

## Before the code

### Who solves a reduced multiway tree

Every caller builds it through `multiway::Game::new_with` with `iso_swaps`:

| Caller | Reduced |
|---|---|
| theta-api `postflop_solve_multiway` (2 to 4 players; web app, CLI, MCP, saves opened again) | by default; not with `isomorphism: false`, `locks` or `algorithm: mccfr` |
| `realize3.rs` (3-way flop values for theta-preflop's leaf net) | always; chip EV, 16 bits, DCFR |

| What can go with it | What it means for twins |
|---|---|
| f32, 16 bits, low memory (no sums), low memory in 16 bits | the walks compare *reaches* (range times every row played so far): where a row is kept does not matter |
| compact storage | does not exist here |
| chip EV, rake, ICM, satellite, bounties, tournament ICM, FGS | a table per hand end, no card in it |
| bunching | a weight per board and per hand. A left-out card is valued on its twin's board, so the two boards' weights have to be equal: **no walk can see that, the tables have to be compared** |
| 12 schedules (DCFR to APDCFR+) | the predictive ones keep a second row, tied where it is used |
| locks, timed unlocks | theta-api builds the full tree. A caller of `Game::lock` on a reduced tree can part twins: the check measures that as it is |
| native Metal and CubeCL, 3 players | they read left-out cards on the device, from strategies tied there (`tie`), during the solve. The answer's numbers come from the CPU's walk after the rows are read back, and a gain far above the device's own ends the GPU solve (`gpu_multiway_plan::agree`). **So no kernel changes** |

### Where a left-out card is read

`chance_sum` and `chance_sum_rows`, nowhere else.

| Walk | For | Checked now? |
|---|---|---|
| `solver::values` | `ev`, `best_response`, `hand_evs`, `node_ev` | yes |
| `solver::values_both` | `exploitability`: every check of a solve | yes |
| `river::values_both`, all-in runouts of a turn (`runouts`) | the same, 3 players without bunching | yes |
| `river::cfr`, `cfr_node` | the iterations | no: they do not ask, the tie stays |
| `install_br` | writes a best response and returns its value | the value, yes: the left-out card is valued under the strategy just written |

### One function or two

One. `twins::left_out` already takes a list of reaches and a swap table per opponent, `twins::swaps` a list of seats, `twins::deal` a chance node's cards. What multiway adds is
the translation (hands as combo numbers, `u32::MAX` for a hand that cannot be dealt after a swap, `(card, child, swap)` for `Mirror`). The comparison of two boards' bunching weights moves
from the 2-way weights into `twins.rs` for both.

### What it should cost

One comparison of each opponent's reach at every deal with left-out cards, against walking everything below that deal. 2-way: -0.6 to +0.6 % of a check, inside the noise. Bar here: under 1 % of a
solve on a 3-way flop. Twins that do part cost up to a full tree's check per player.

### What a user sees when twins part

The gain, the EVs and the hand EVs of the strategy as it would play with every suit written out, and a warning in the answer that says so. The solve goes on; it is not an error: the number is
right, and a solve that cannot get better shows it.

### What could go wrong without an error

1. The valued player's own reach is compared too: twins of his own that part would start the slow walk for nothing, or the wrong opponent is swapped. Test: each single opponent parted, of two and of three.
2. The all-in runouts of a turn take another road than the rest. Test: they are in every 3-way turn spot; four players and bunching take the plain one.
3. Another result where twins are equal. Test: the same bits as before.
4. A list of tested combinations that says more than was tested. Test: the test walks the list itself.
5. A saved reduced tree that a later list would build in full. The file's own tree decides.

## What was built

- **Every measuring walk for two to four players** (`exploitability`, `ev`, `best_response`, hand and node EVs, the all-in runouts of a turn) compares the opponents' reaches at each deal under the swaps used there. Where
  they differ, the left-out cards of that swap are walked on their own, each as if it had been built. `Ctx::left_out` translates; the comparison is `twins::left_out`, the 2-way walks' own.
- **When a game is built** (`Game::verify_twins`, also for a save opened again): the swap tables, the ranges' weights, every deal, and the bunching weights of twin boards. An error, no solve.
- **`multiway::twins::tested`**: the list of solves that may use the reduction. A test solves all of it. Anything else gets the full tree.
- `install_best_response`: a fault the tests found, there before. On a reduced tree the response is written alike for twins, but the value given back was that of a response that tells them apart: 14.139 said, 14.128 true, once the others' twins part. Now the
  value of what is written. Only tests call it. Beside a nodelock on the first of two twins the second takes what is best for itself.

### What the answer says (`warnings`)

| Code | When |
|---|---|
| `suits_apart` | twins were played differently: the numbers are right, measured with every suit written out; solve again with `isomorphism: false` |
| `suits_written_out` | nobody tested this kind of solve with the reduction, so every suit was solved: larger, slower |
| `suits_untested` | the same, but the full tree does not fit in memory and the reduced one does: solved reduced, as before. A file that was solved in full is refused there, with the memory it needs |

Today only `evaluator` `general` and `brute` are off the list and reach it (`mccfr` and locks always built the full tree). No default solve changes.

## What the check is for, and what it cannot see

**It is for one thing: the numbers in the answer are true of the answer.** A left-out card is read from its twin only while everybody else plays the two alike. When a writer forgets the tie, the gain goes up to what it is, and the answer says so.

It does not ask whether the solve went as it should. These pass, and should be known:

| Fault | What happens | What would catch it |
|---|---|---|
| Both twins get the same wrong value: a 16-bit row rounded at the second twin's place instead of the first | the twins stay equal, the gain is true, the codes are not the CPU's | the exact codes test (`sixteen_bit_codes_are_the_cpus`) |
| Hands tied that are no twins (a table that names an unrelated hand) | they do play alike, so the answer is what it says: a bad one, whose gain shows it (13 to 33 % of the pot in a planted 2-way GPU run) and does not come down | the gain; for the GPU's table `subtree_plan/bounds.rs` asks only that it is a hand |
| A device that treats dead-card rivers (no swap) as mirrors, or the other way round | the rows that come back are alike; the CPU's walk reads the tree as it is, so the gain is true | the step tests against the CPU |
| The valued player's own twins part | nothing: that player's own reach is not used for the value, and no left-out card is read wrong | - |
| A wrong showdown, payoff or range | the same on the reduced and the full tree | the reference |

The check of the rows a GPU gives back in 16 bits (2-way, `check_twin_codes`) is narrower still: it asks only whether twins have one code. It exists because twins that part there would never come together again; the CPU's walks after it would measure the
answer rightly without it.

## Tests

`theta-api/tests/multiway_twin_check.rs`. "The real game" is the answer written out on the full tree.

| Test | With the check off |
|---|---|
| Any one player's twins set apart by hand: 2, 3 and 4 players, f32, 16 bits, low memory, low memory in 16 bits, chips / ICM / bounties, with and without bunching: EVs, gain (both ways), best response and every hand's EV are the real game's; before the plant no card is walked on its own | failed |
| The same through both deals of a flop, 3 and 4 players | failed |
| All four of a rank on the turn (24 orders of the suits), 2, 3 and 4 players in every storage, parted by hand; and on the river, where nothing is left out | - |
| Solves whose writers never tie (2, 3, 4 players; f32 and 16 bits; 400 iterations, 100 with four players since 2026-12-27): the reported gain is true and the count is not zero | failed (the count) |
| Every kind of solve on the list (864): twins equal to the bit, no card walked on its own, the real game's numbers | - |
| A best response written against twins that part is worth what it says; also where one of the responder's own twins is nodelocked, the first or the second | failed |
| Five plants in the swap tables, weights and deals, for 2, 3 and 4 players: refused | no check |
| Bunching weights that tell suits apart: refused, the game unchanged | no check |
| The weights of 1 to 6 real folders, counted as a solve counts them and sampled, on three boards, 3 and 4 players: taken, equal for twins to the bit | - |
| The answer's warnings `suits_written_out` and `suits_untested`, and none on a plain solve (`suits_apart` cannot be brought about from outside: not tested through the answer) | - |

Without the tie, twins drift up to 0.44 apart in f32 and 1.0 in 16 bits with three players, 0.01 and 0.5 with four, 0.005 with two; the gain stays small (0.0001 to 0.02 %). So a forgotten tie costs little today, but nothing would have said so.

Boards with four of a rank also got their rows in the tests of the true exploitability (`iso_true_gain_2way`, `multiway_iso_true_gain`): suits alike, one range that tells hearts apart, one nodelocked hand; turn and river. Reported and true agree.

## Cost, and the same bits

Counted instructions, 3-way flop Kh9h5h, 16 bits, one thread (callgrind; the shared machine is too noisy for times):

| | Before, billion | Now, billion |
|---|---|---|
| Build and one iteration | 16.28 | 16.09 |
| One accuracy check | 22.77 | 22.04 |

The comparison is too small to see (the code around it came out 1 to 3 % shorter): under the bar of 1 %.

With twins equal nothing changes: the same regrets, sums, EVs and gain to the bit as before the change, on Ks7s2c (16 bits, f32), Kh9h5h under ICM (16 bits, f32), KsKd5h under ICM, Kh7d2c and the turn Kh9h5d2d (16 bits), 3-way (`cpu_speed` with `ISO=1`).
When twins part, a check costs up to a full tree's.

## Open

1. **For the owner:** a solve nobody tested, whose full tree does not fit in memory: solve it reduced and say so (as now), or refuse it? It can only happen with the evaluators `general` and `brute`, made for checking the fast one.
2. (Done 2026-12-27, below.) `Game::lock` on a reduced tree can part twins.
3. (Done 2026-12-27, below.) The 2-way "trust the read" and WHY walks.
4. Not run: the GPU kernels on real cards. None changed; the CPU measures their answers.

## 2026-12-27: trust the read, WHY, nodelocks (the rest of steps 1.5 and 1.6)

- **Trust the read** (`rnr_walk::hero_values`, `villain_values`): `twins::left_out` with two opponents for the hero, the read and the free villain.
- **WHY's batched walk** (`why_walk::walk`): the same check over the batch's few hands. A batch holds only hands with reach, so a left-out card is walked with the hands renamed,
  not with the reach moved.
- **`multiway::Game::lock`** refuses a nodelock that locks one of two twins, or both to different rows, on a reduced tree: the tie would teach the free one what the locked one learned. The
  same for a nodelock in a file. The full tree takes any. theta-api is not touched: it builds the full tree when a call has locks.
- Not refused, and in `lock`'s description: a lock below one of several interchangeable cards also holds below the left-out ones.

**No solve Theta does today was found to report too good an accuracy**: twins are tied, and no left-out card was walked on its own in any solve that was not set apart on purpose.

| Test | With the check off |
|---|---|
| `a_trusted_read_is_measured_as_twins_play`: twins of the hero, the read, the free villain or all three set apart, ICM and chip EV, separable bunching | failed: 0.02986 reported, 0.03018 true |
| `why_is_measured_as_twins_play`: five boards; f32, 16 bits, compact, skipped cards; chips, ICM, marginal bunching | failed: a gain of 159.66, 158.99 true (pot 1000) |
| `a_nodelock_that_parts_twins_is_refused_on_a_reduced_tree`: 3 and 4 players, f32 and 16 bits, and a file | failed: taken |
| `solves_without_the_tie_report_what_they_give_up`: now also chip EV and bunching, 3 and 4 players | failed on the count of cards walked. The gains alone would not have shown it: at most 0.002 % apart (3-way ICM, 16 bits: 0.0207 reported, 0.0226 true) |

**Cost.** 4-core cloud machine, nothing else running, release builds, medians of 9 with the order turned each time. 3-way: `ISO=1 cpu_speed 3way Ks7s2c4c STORAGE 40 30` (pot 9, no ante modelled, 97.5 behind),
"without" is the same code with `Ctx::left_out` switched off. 2-way: Ks7s2c4c, pot 1000, 4500 behind, f32, "without" is main at e0cac0a46.

| | Without, ms | With, ms | |
|---|---|---|---|
| 3-way accuracy check, f32 | 85.94 | 86.05 | +0.1 % |
| 3-way accuracy check, 16 bits | 83.15 | 83.74 | +0.7 % |
| 3-way iteration, f32 / 16 bits (runs no check: the noise) | 58.92 / 64.87 | 59.31 / 65.39 | +0.7 / +0.8 % |
| Trust the read, all its numbers | 24.81 | 24.39 | -1.7 % |
| WHY at the first decision | 258.7 | 257.7 | -0.4 % |

The same bits with and without, in every row.
