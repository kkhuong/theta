# theta-postflop

Exact heads-up postflop solver (no card abstraction): flop, turn or river roots, Pio-style bet trees, chip EV or any
per-terminal payoff (ICM, bounties, ...), rake, live-game bet caps. It holds two families of solvers:

- **The fast DCFR** (`Game::iterate`, `src/fast.rs`): theta's own solve loop. Used by `theta-check` and the theta
  API. Structure after postflop-solver (Wataru Inariba, AGPL-3.0-or-later), credited in the file header.
- **The Pio walks** (`iterate_v4_small`, `iterate_v4_large`, `iterate_pio_cfr_mode`, `iterate_original_pio_mode`):
  hiros-rs's reproductions of PioSOLVER's algorithms, bit for bit where `re/NOTES.md` says so. `theta-upi` (the Pio
  command layer) runs these; nothing in the fast DCFR changes their output. `iterate_reference` is the original f64
  DCFR walk the fast one is tested against.

## Building a game

```rust
let mut cfg = TreeConfig { board: parse_board("Kh7d2c")?, pot: 1000.0, eff_stack: 3500.0, cap: 2, ..Default::default() };
for p in 0..2 { for st in 0..3 { cfg.sizes[p][st] = StreetSizes { bet: vec![33.0, 75.0], raise: vec![], donk: None, allin: true }; } }
let mut g = Game::new(cfg, [&Range::parse(oop)?, &Range::parse(ip)?])?;
while g.exploitability_fast().0 > 0.003 * g.cfg.pot { for _ in 0..10 { g.iterate(); } }
```

Money model: `pot` is dead money at the root, `invested[p]` what each player put in since the root; a chip-EV payoff
is the change of the player's stack, so the two payoffs of a terminal sum to the pot (minus rake).

Tree options (`TreeConfig`): per player and street `StreetSizes` (bets as % of pot, raises as % of the pot after
calling, OOP donk sizes, all-in), `cap` (bets + raises per street), `allin_threshold`, `caps` (below) and
`chip_unit` (bet totals are rounded to multiples of it; default 1 = whole chips as Pio; 0.01 for exact sizes in small
pots, e.g. 75 % of 10 = 7.5; a fractional size's path token has two decimals, `b7.50`).

## Threads and determinism

All walks use rayon's current pool (all cores by default; `ThreadPoolBuilder::install` or `RAYON_NUM_THREADS` to
limit). Every parallel split writes per-child results and sums them in child order, so every solver (fast DCFR,
`iterate_reference`, the four Pio walks, `ev` / `exploitability` / `player_results`) gives the same bits on any
thread count (test `results_do_not_depend_on_the_thread_count`). The Pio walks `v4_small` / `v4_large` split their
chance nodes (turn and river cards) across threads (K72r 75 %/all-in flop: 5.9 s -> 1.0 s per iteration on 11
threads); their river strength order is computed once per river board and cached (`eval::river_strength_pos`).
DCFR discounts use `t * sqrt(t)` and `x * x` instead of `powf`, so they are identical on every platform. The Pio walks'
`mul_add` (needed for Pio's fused rounding) is a library call on baseline x86_64: build with `-C
target-cpu=x86-64-v3` (or native) for speed there.

## The fast DCFR

- Discounted CFR (Brown & Sandholm 2019): positive regrets x `t^1.5 / (t^1.5 + 1)`, negative x 0.5, strategy sum x
  `((t-1)/t)^2` plus the current strategy weighted by the player's own reach. OOP is updated, then IP, each
  iteration (alternating updates). Same algorithm as `iterate_reference` (tests: `fast_iterations_track_the_reference`).
- Counterfactual values are f32; terminal sums, chance sums and exploitability totals are f64.
- Showdown: per river board a strength-sorted list of `ShowItem {strength, index, cards}` with sentinels at both
  ends; one ascending sweep over the opponent's hands gives, per hand, the reach it beats, ties and loses to, with card
  removal through 52 per-card sums. Fold: one pass. Zero-reach opponent hands are skipped; a subtree where the
  opponent's reach is all zero is not walked.
- Threads: every node before the river splits its children over rayon's pool (all cores by default; set the pool
  size with `rayon::ThreadPoolBuilder` / `RAYON_NUM_THREADS`). Children write disjoint rows of one buffer and are
  summed in order, so results do not depend on the thread count. Scratch vectors come from a per-thread pool.
- Exploitability: `exploitability_fast()` (best responses on the same walk) equals `exploitability()` (f64 walk)
  to about 1e-6 of the pot and is 3-8x faster; it is what solve loops should poll.

## Suit isomorphism

`set_fast_isomorphism(true)` (off by default): at a turn or river deal, a card whose suit is interchangeable with a
lower suit (same board ranks in both suits, both ranges symmetric under the swap) is not walked; its values are its
twin's with the two suits swapped (postflop-solver's scheme). Two-tone flop: about a quarter of the turn cards
skipped; monotone: about half; rainbow: none. The tree is still built in full (memory unchanged) and the skipped
subtrees are not updated while solving: `sync_isomorphic()` copies every walked runout into its twins (hands
permuted) so every node holds its strategy. `ev`, `hand_evs`, `exploitability` and the `*_fast` readers are correct
without the sync; anything reading `strat_sum` / `regrets` of a node under a turn or river card needs it first.
Locks on a skipped runout have no effect while it is on. Test `fast_isomorphism_matches_the_full_walk` (two-tone flop:
same exploitability and EV as the full walk, 1.7x faster).

## Memory

Regrets and strategy sums: 2 x 4 bytes per (decision node, action, hand). `storage_bytes()` reports them.
`Game::new_compressed` (or `set_compression(true)` on a built game) stores them as i16 / u16 with one scale per node
(postflop-solver's scheme): half the storage, convergence unchanged within noise (test
`compressed_storage_converges_like_f32`), same speed. Build compressed from the start: converting a built game
touches the f32 vectors first, so its peak is higher. While compressed, only `iterate`
and the `*_fast` readers work; call `set_compression(false)` before reading `strat_sum` / `regrets`, `ev`,
`hand_evs` or running a Pio walk (`ev`, `hand_evs` and `exploitability` answer on the fast walk while compressed).
On top come the nodes: `Node` is 40 bytes (decisions and chance nodes are boxed), about 730 bytes per node in all
with their vectors and allocator rounding. The K72r benchmark tree (1.58 M nodes, 550 M entries): 4.4 GB of storage,
about 5.4 GB resident (2.2 GB + ~0.8 GB compressed).

## Estimating before solving

`estimate::estimate(&cfg, [&oop, &ip], threads, target_pct) -> Estimate` counts the tree without building it
(`Builder::count`, exact: test `count_matches_the_built_tree`) and returns `count` (nodes per street, chance, fold,
showdown, regret entries), `hands`, `bytes_uncompressed` / `bytes_compressed` (peak resident),
`seconds_per_iteration`, `iterations`, `seconds`, and `ram_bytes` / `fits_*` (80 % of physical memory; macOS and
Linux). Model (calibrated on the M3 Pro, `src/estimate.rs`):

- memory = 8 bytes per regret entry + 730 per node (compressed: 4 + 510) + 8 MB; measured: K72r 75 %/all-in
  1.24 GB estimated vs 1.23 GB peak RSS (compressed 0.68 vs 0.67 GB);
- time per iteration = 3.0 ns x (regret entries + terminals x hands of both players) / speed-up, speed-up
  `1 + (threads - 1) x 0.5 x units / (units + 2e7)` (~6x on 11 cores for a flop tree);
- iterations to `target_pct` = 240 (flop), 120 (turn), 80 (river) x 0.3 / `target_pct` (theta-check spots).

Expect about +-50 % on time (machine load dominates; with `set_fast_isomorphism` on a non-rainbow board the time
is an upper bound); memory within ~10 %.

## Node locks

`lock_strategy(path, strategy, mask)` fixes the strategy of some or all hands at one decision (`path` as in
`tree::find`, e.g. `r:0:c:b330`; `strategy` action-major, actions x hands of the acting player; `mask[h]` selects
locked hands, `None` = all). Locked hands play the locked row, never update regrets, and their strategy sums hold the
locked row, so averages, best responses (`exploitability_*` cannot deviate there) and EVs see the lock; the other
hands keep learning. `unlock_strategy(path)` removes it and the hands learn again from their regrets;
`strategy_locks()` lists `(path, NodeLock { strategy, mask })`. Keep calling `iterate` after any change: no restart.
A lock set or removed after the solve started calls `restart_averaging(10)`: strategy sums are cleared (locked rows
kept) and the DCFR clock goes back to iteration 10, so the old regrets are forgotten fast but still warm-start the
solve (test: a mistake locked after 1000 iterations is exploited within 15 iterations).
The Pio-style flags set by theta-upi are honoured too: `ActionNode::locked` (whole node keeps playing its
regret-matched strategy and does not update, as in hiros) and `combo_lock` (`combo_lock_node`'s 1326 bytes, strength
order on the river: a nonzero byte freezes that combo, which keeps playing its regret match while the other combos
learn).

## Payoffs

- **Chip EV** (default). Rake: `rake_fraction`, `rake_cap` (chips) — `min((2 * min(invested) + pot) * fraction, cap)`,
  uncalled chips are not raked. `rake_folds` (default true): a postflop pot has seen the flop, so "no flop, no drop"
  rakes folds too; false rakes showdowns only. The Pio walks always rake folds.
- **Any utility of the final stacks**: `set_utility(start, |player, [oop_stack, ip_stack]| value)`. `start` are the
  stacks behind at the root (>= `eff_stack`); the root pot goes to the winner.
- **ICM**: `set_icm(start, others, payouts)` — Malmuth-Harville (`payoff::icm_equity`, exact subset recursion, up to
  ~20 live players) of OOP, IP and the fixed `others`; values in payout units. A busted player takes the lowest place.
- **Arbitrary per-terminal values** (KO / PKO bounties, MTT, FGS, computed by the caller):
  `terminals(start)` lists every distinct terminal (`Terminal { kind: Fold{folder} | Showdown, pot, invested, rake,
  stacks: [[oop, ip]; 3] }` for OOP wins / IP wins / split); `set_terminal_values(start, |t| [[oop_if_oop_wins,
  oop_if_ip_wins, oop_split], [ip_...; 3]])` stores them. Values may be in any units and need not be monotone.
- `clear_utility()` returns to chip EV. Only the fast DCFR and the `*_fast` readers use a utility.

With a utility the game is general-sum: each player runs CFR on its own values, and `exploitability_per_player()`
reports `best response - current value` per player in its own units (both 0 at a Nash equilibrium);
`exploitability_fast().0` is their mean. `ev_fast()` / `hand_evs_fast(p)` give values under the average strategies
(per hand pair / per hand). `node_hand_evs(path, player)` gives per-hand EVs and weights at any node, in the
payoff's units, with reaches following the average strategies from the root.

## Live-game bet caps

`TreeConfig::caps: StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet }` (chips; all `None` =
off), the same semantics as theta-core's `tree::caps` so preflop and postflop agree: `max_bet` caps a bet and each
raise increment over the street's largest bet; `max_bet_total` caps a player's street total; `max_raises` raises
after the opening bet (Washington: bet + 3 raises); sizes are rounded to the nearest `bet_increment` (at least the
smallest legal raise rounded up, at most the cap rounded down); `min_bet` is the smallest bet / raise increment.
Sizes above the cap become the cap and equal sizes merge; an all-in stays (for the exact stack) only when the stack
is within the cap.

## Accuracy and limits

- Exploitability is in chips per hand pair (`exploitability().0`; divide by `cfg.pot` for % of pot): the mean gain
  of the two best responses against the average strategies.
- Heads-up only (multiway: `theta-multiway`). Node locks: a locked node keeps playing its regret-matched strategy (as in `iterate_reference`).
- Verification: `cargo test --release -p theta-postflop` and `cargo run --release -p theta-check` (same spots in
  postflop-solver: values and per-hand EVs agree within both exploitabilities).
