# t^4 averaging on flops with at least one pot behind: a fresh check (2026-12-24)

`../averaging_weight_fast_2026-12-24` found that t^4 narrowly misses its pass rule on flops, and that every miss at 0.3 % had half a pot behind. "Only from one pot behind" was
thought of after seeing that, so it needs new spots. This page was written and pushed **before the first result**; the result goes below the line.

## The question

Heads-up solves that start on a flop with **1 to 15 pots behind**: does averaging with t^4 instead of t^2 take less time without a tail of clearly slower spots?

## The rule

Over the 156 spots with one pot or more behind, against t^2, **t^4 is confirmed only if all of these hold**:

1. total time to 0.3 % of the pot is lower, and total time to 0.1 % is lower;
2. at most 5 % of the spots need over 10 % more iterations at 0.3 % (at most 7 of 156), and the same at 0.1 %.

Anything else rejects it. Details fixed now:

- Time is iterations times the spot's own seconds an iteration (one clock for the three weights; an iteration costs the same under each, measured in the earlier folder).
- A spot whose target t^2 reaches within 2,500 iterations and t^4 does not counts as over 10 % slower.
- A spot that t^2 does not solve to a target is left out at that target and named.
- A spot that is not run at all (machine time or memory) is named. If more than 8 of the 156 are missing, the check is **inconclusive**, whatever the others say.
- No spot is dropped, no list is redrawn and no depth or range is cut out afterwards. Other splits may be shown, as description only.
- The 24 bunching spots count in the total and are also shown alone.

t^3 is reported by the same rule on the same spots, and over **all** depths (the 36 spots at half a pot too, 192 in all: at most 9 over 10 % slower). These are alternatives, not a second chance for t^4.

## The spots

`crates/theta-postflop/examples/averaging_check.rs`, a fixed list by index, seeds of its own. The board is any of the 22,100 flops, each as likely. Pot 1,000, **no ante** (dead money is in the pot), chip EV unless ICM.

| Group | Spots | Pots behind | Menus | Game |
|---|---|---|---|---|
| General | 126 | 1, 1.5, 2, 3, 4, 6, 10 or 15 | 33 and 75 %; 33, 75 and 125 %; 33 and 75 % with a 60 % raise; 50 and 100 % with a 33 % donk bet | plain, rake (5 %, cap 60), ICM, nodelock (OOP checks half or all of its hands), 16-bit storage |
| Bunching | 24 | the same | the same | the six folded players of BTN against BB, 20bb or 100bb, the `marginal` model |
| GTO Wizard-size menus | 6 | 1 to 4 | five sizes for IP on the flop, two raises, donk bets | plain |
| Half a pot behind | 36 | 0.5 | as General | as General |

**Added 2026-12-24 04:50 UTC, while the list ran and with no result seen:** 24 monotone flops at 1, 2, 4, 8 and 15 pots behind, since the list has only 8 (rainbow 52, two-tone 70, paired 26 of 156). They are shown apart and count in no verdict.
Results are also shown by flop type and by depth, as description.

Eight pairs of ranges in turn, three of them wide. **Nothing is left out for its size** (`raw/sizes.tsv`: seconds an iteration and memory, measured before the list was final).

## How it runs

The regrets are the same under every weight, so one solve carries the three averages (the program's header); `averaging_check verify` gave the same iterations as three ordinary solves on ten spots, one
or more of each kind of game except 16-bit storage, whose spots are solved three times. Checks every 5 iterations to 200, then every 2.5 %; from 50 iterations on, a check is left out while
an average was over 1.5 times its next target at the last one.

---

## Result (2026-12-24 15:06 UTC): t^4 is confirmed on flops with one pot or more behind

All 192 counted spots ran and t^2 solved every one to both targets, so nothing is missing or left out. No default is changed here; that is the owner's decision.

**Decided 2026-12-24:** t^4 is the default on 2-way flop starts with at least one pot behind (effective stack / pot at the root), t^2 stays below that. The rule is `CfrVariant::automatic` (`crates/theta-postflop/src/kernel.rs`); `docs/USAGE.md` says how it reads a stack.

| By the rule above, against t^2 | Verdict | Time saved at 0.3 % / 0.1 % | Over 10 % slower at 0.3 % / 0.1 % | Allowed |
|---|---|---|---|---|
| **t^4, one pot or more behind (156)** | **confirmed** | 9.1 % / 9.6 % | 0 / 2 | 7 |
| t^3, one pot or more behind (156) | confirmed | 6.9 % / 7.3 % | 0 / 1 | 7 |
| t^3, all depths (192) | confirmed | 6.9 % / 7.3 % | 3 / 2 | 9 |

- From one pot behind, t^4 saves about 2 points more than t^3 and has one more slow spot. Resampling the 156 spots gives a 95 % range of 7.3 to 10.9 % saved at 0.3 % and 7.0 to 12.5 % at 0.1 %.
- t^4 needed fewer iterations on 142 of the 156 spots at 0.3 % and on 141 at 0.1 %, and more on 4 and 11.
- The two slow spots (iterations t^2 / t^3 / t^4, both at 0.1 %): 2d7sTh, condensed against polar, 10 pots behind, rake: 675 / 780 / 810; 8s5s7h, polar against condensed, 15 behind, 16-bit storage: 660 / 705 / 735.
- **Half a pot behind stays the weak place**: 4 of 36 spots are over 10 % slower with t^4 at 0.3 % (worst 1.50x) and 2 at 0.1 %; with t^3, 3 and 1. These solves are short (25 to 60 iterations with t^2 on the slow ones at 0.3 %).

## By kind of spot (description only)

One pot or more behind; time saved, and spots over 10 % slower, at 0.3 % / 0.1 %. `node verdict.mjs` prints everything, by ranges, menu and high card too.

| Spots | n | t^3 saved | slower | t^4 saved | slower |
|---|---|---|---|---|---|
| Bunching | 24 | 5.1 / 9.2 % | 0 / 0 | 5.2 / 9.2 % | 0 / 0 |
| GTO Wizard-size menus | 6 | 7.2 / 5.6 % | 0 / 0 | 9.9 / 6.7 % | 0 / 0 |
| ICM | 18 | 8.6 / 6.1 % | 0 / 0 | 10.0 / 7.5 % | 0 / 0 |
| Nodelock | 18 | 6.3 / 6.1 % | 0 / 0 | 8.2 / 9.7 % | 0 / 0 |
| Rake | 18 | 6.6 / 6.9 % | 0 / 1 | 8.0 / 8.3 % | 0 / 1 |
| 16-bit storage | 18 | 11.0 / 3.9 % | 0 / 0 | 9.8 / 14.8 % | 0 / 1 |
| Rainbow | 52 | 6.8 / 7.8 % | 0 / 1 | 11.0 / 11.1 % | 0 / 1 |
| Two-tone | 70 | 5.9 / 6.1 % | 0 / 0 | 5.7 / 7.2 % | 0 / 1 |
| Monotone | 8 | 6.0 / 5.0 % | 0 / 0 | 8.7 / 7.0 % | 0 / 0 |
| Paired or trips | 26 | 9.4 / 9.3 % | 0 / 0 | 11.5 / 11.0 % | 0 / 0 |
| Connected (within 5 ranks) | 22 | 6.1 / 8.0 % | 0 / 0 | 14.5 / 9.1 % | 0 / 1 |

| Pots behind | n | t^3 saved | slower | t^4 saved | slower |
|---|---|---|---|---|---|
| 0.5 (not in the t^4 verdict) | 36 | 4.2 / 4.8 % | 3 / 1 | 4.1 / 5.6 % | 4 / 2 |
| 1 | 24 | 8.6 / 9.1 % | 0 / 0 | 11.5 / 12.6 % | 0 / 0 |
| 1.5 | 20 | 8.7 / 7.7 % | 0 / 0 | 11.7 / 9.9 % | 0 / 0 |
| 2 | 18 | 7.3 / 5.7 % | 0 / 0 | 8.9 / 8.0 % | 0 / 0 |
| 3 | 21 | 10.7 / 9.3 % | 0 / 0 | 12.2 / 10.9 % | 0 / 0 |
| 4 | 20 | 6.7 / 6.9 % | 0 / 0 | 13.3 / 16.9 % | 0 / 0 |
| 6 | 14 | 7.5 / 7.4 % | 0 / 0 | 8.4 / 8.3 % | 0 / 0 |
| 10 | 22 | 6.1 / 6.1 % | 0 / 1 | 9.4 / 6.7 % | 0 / 1 |
| 15 | 17 | 5.4 / 8.2 % | 0 / 0 | 4.5 / 8.9 % | 0 / 1 |

The 24 extra monotone flops, in no verdict (all done 16:29 UTC, after the result above): t^4 saves 9.0 / 5.8 % and t^3 6.7 / 5.3 %; with either, none is over 10 % slower at 0.3 % and one is at 0.1 %: 2sJsKs, 3-bet pot, 15 pots behind, 16-bit storage, 890 / 990 / 1010.

**On the solver's own checks** (`node grid.mjs`; a check every 10 to 50 iterations, so a small gain can vanish): from one pot behind t^4 saves 9.9 / 8.1 %, with 1 / 3 spots over 10 % slower. About half the spots (78 / 71 of 156) stop at the same check as with t^2. This rounds each stop up to the next check; it is not a run of the solver's loop.

## What this does not cover

- Exploitability after the stop is not followed, so a later rise is not seen here; `../averaging_weight_fast_2026-12-24` covers late rises, on turns.
- CPU solves only, targets 0.3 % and 0.1 %, pot 1,000 with no ante, up to 15 pots behind. ICM is one of the games, the rest is chip EV.
- Only 8 of the 156 flops are monotone and 1 is trips. Groups of 6 to 26 spots are small: read them for a warning, not for a ranking.

## How it was run

- 5 of the 58 heavy spots ran on one cloud CPU pod (`../gpu_cloud_averaging_check`; its other 53 did not fit in the time, my estimate was far too low); all other spots ran on the cloud session's own machine. Iteration counts do not depend on the machine, and seconds only weigh the spots against each other.
- Cost: about $1.19 for the pod (rate times minutes) of the $1.50 allowed.
- The verdict was counted twice, by `verdict.mjs` (pushed before the first result) and by a separate script written afterwards, with the same numbers. `grid.mjs` was written after the result.

---

## What the default touches (2026-12-24)

Written while the change was made, after its first edits (the rule to write it first came later that day). For each place: what could go wrong without an error, and what notices.
`F` is `crates/theta-api/tests/flop_default_weight.rs`, `H` its `_hrc` twin, `A` the tests in `crates/theta-postflop/src/averaging.rs`.

| Place | Silent failure | What notices |
|---|---|---|
| The rule, `CfrVariant::automatic` (`kernel.rs`) | the wrong side of one pot; chips and big blinds disagree | `A automatic_by_street_and_pots_behind`; `F one_pot_behind_is_the_line` |
| Its only caller in a solve, `spots/weight.rs` | a named variant, low memory, compact or Pio's algorithms get t^4 | `F the_rest_is_as_it_was` (also where auto storage falls to compact) |
| HRC mode | flops move there too | `H` |
| Rivers, 3-way, turns | any change | `F the_rest_is_as_it_was`, `turn_default_weight` |
| 2 players through `postflop_solve_multiway` | nothing changes: that engine has its own `algorithm`, `dcfr`, on every street, and names it | not covered by the rule, on purpose |
| Payoffs: rake, ICM, bounties; uneven stacks | the longer stack or a payout decides | `F one_pot_behind_is_the_line` |
| Storage f32, 16-bit | 16 bits run another weight | `F`; bits in `A fast_loop_is_the_general_kernel` |
| CPU walks: `fast`, `river`, the general kernel, trust the read (`rnr.rs`) | one keeps t^2: the answer is a mix, its reported gain still true | all take `Discount::weighted` or `wanted_averaging`: `A` (reference walk, general kernel, locks and trust); `simultaneous.rs` refuses t^4 |
| GPU: Metal breadth-first and subtree, CubeCL (Metal, Vulkan, DX12), CUDA, the CPU+GPU split | a kernel keeps t^2: the averages are off by a factor | the weight is a number each host works out (`averaging::factor`): `A gpu_kernels_use_the_weight` (now with a flop on each side of one pot), `F the_gpu_follows_the_same_rule` |
| A second GPU walk: `gpu_cubecl/flat.rs` on `theta-gpu-speed-metal-on` | see "Merging" below | the same two tests, with `THETA_CUBECL_FLAT=0` and `=1` |
| Suit twins, dead-card rivers | answer and reported accuracy wrong together | `F a_t4_flop_reaches_its_target_with_the_gain_true`: a two-tone flop measured again with every card written out |
| Bunching: separable, marginal, exact | t^4 ends elsewhere | `F nodelock_and_bunching_agree_with_t2` |
| Nodelocks, trust the read | the re-solve falls back to t^2 or mixes weights | `F nodelock_...`, `F a_trusted_read_agrees_with_t2`, `A locks_and_trust_keep_the_weight` |
| Head starts | sums of one weight go on under the other | only regrets are carried: `F a_head_start_across_the_line`, both ways |
| Fast mode, then Exact | Exact goes on under another weight | `F fast_mode_and_exact_after_it` |
| Saves, `.theta` and `.cfr`, old and new; spots put aside to disk | an old t^2 flop starts its averages again under t^4, or passes for the new default | **was wrong for turns too**; now `spots/weight.rs` `keep`: `F a_saved_flop_goes_on_with_its_weight`, `H`, `weight.rs` |
| Cache | a t^2 answer from before is served | the key holds the build: `F a_cached_t2_answer_is_not_the_new_default` |
| Reports, patterns, bet sizing, My Hands | a path solves with something else, or does not say | `F a_report_follows_the_spots_depth`, `F chosen_sizes_name_the_weight`, `golden_api` (my_hands, postflop_patterns, postflop_report) |
| The settled-root check of reports | it watches how far the averages move, so another weight changes when a report's flop stops | measured, below |
| Spike guard | none: it is for the storages without averages | |
| Play | none: Play solves flops with a matrix solver (`theta-play/src/flop.rs`), turns and rivers with a `Game` of its own at t^2 | |
| Realization, leaf-net data, theta-check | none: they build a `Game` themselves, t^2 unless told | |
| Copies of the rule in words | the app, the schema or the docs say something else | `postflop.js` (Averaging tooltip), `spots.rs` (`cfr_variant`), USAGE, both READMEs, the paper; `golden_cli ops_json` for the schema only |

**The settled-root check** (`node settle.mjs`): a report's flop stops only when its first decisions have stopped moving, so the study's iteration counts say nothing about reports. Measured after the change, on 24 flops, two pairs of ranges and a small menu:
with one pot behind t^4 needs 10 % fewer iterations in total (8,940 against 9,951), over 10 % fewer on 19 of the 48; with four pots 5 % fewer (6,849 against 7,229), over 10 % fewer on 9 of 48 (most stop at the check's minimum of 120). Never over 10 % more, and all settle under both. On six flops with a raise in the menu it came out 8 % more in total (1,559 against 1,446), all from one flop (Ks7d2c, 283 against 120). Description only, on small trees.

**The GPU.** The kernels run t^4 on flops as they do on turns: the weight enters as one number an iteration, worked out by the host from the game's exponent, and no kernel looks at the street. So the default is the same on Metal, CubeCL, CUDA and the split; nothing falls back. Run here on CubeCL over software Vulkan only (`F the_gpu_follows_the_same_rule`: plain, two-tone, 16-bit, exact bunching, a nodelock; `A gpu_kernels_use_the_weight`); Metal, CUDA and the split are read, not run. The study's times are CPU times; `averaging_bench flop-default gpu` times eight flops.

**Merging `theta-gpu-speed-metal-on`** (5ad0b9ee7, which does not have t^3 and t^4 yet): it works out the averages' factor by hand as `r * r` in `gpu.rs`, `gpu_subtree.rs` and `gpu_cubecl.rs`. Its second walk `gpu_cubecl/flat.rs` takes that factor from the host, so it needs no change. A trial merge
settles `gpu.rs` and the CubeCL line by itself and stops with a conflict in `gpu_subtree.rs` (`params`): taking that branch's side there would leave Metal's subtree kernel at t^2 with no error. Keep `averaging::factor` and `averaging: game.averaging()`; `gpu_kernels_use_the_weight` fails otherwise, on a machine with that GPU.
