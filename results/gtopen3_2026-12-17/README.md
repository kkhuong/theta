# GTOpen improvements, third batch (2026-12-17, slot a, branch theta-gtopen3)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0), read-only in `vendor/GTOpen`, from 1.44.3 (59cee542f) to 1.49.0
(24a4c3758): commits b05d8055b..24a4c3758, 38 commits, PRs #230-#243. The owner approved the batch on 2026-12-17, except
the CoinPoker cash scenarios and antes. Policy (CLAUDE.md, `NOTICE`): GTOpen's ideas are re-implemented in theta's own
design and credited; code is copied only where it fits theta's layout cleanly and a rewrite would merely duplicate it.
**Nothing was copied in this batch**: GTOpen's My Hands is a browser-side reader and replay of its own hand model
(sessions, a seat table, a JS hand-history reader), theta's is the `my_hands` operation in theta-study with the
reading in theta-history and a thin page; none of GTOpen's code fits that layout. `NOTICE` now names 24a4c3758.

Screenshot: [myhands_replay.png](myhands_replay.png): an opened hand at its last step (seats, Result, the actions),
with WHY under the solve's mix at the flop decision; made with `shot.mjs` (headless Chrome over the DevTools
protocol, Node's WebSocket) on `shot_hand.txt` (the first golden fixture hand with the hero folding to the c-bet),
`theta-website` fast-test build, THETA_THREADS=3, chip EV, postflop spots 2.

## Taken: My Hands (theta-study `myhands.rs`, theta-history `ending.rs`, `app/js/myhands.js`)

| GTOpen | What it does there | theta |
|---|---|---|
| 1.49.0, ba1d116a6 (#243) | WHY at each decision after the flop in an opened hand, computed while the hand's flop is solved; for a check or call, the bet the solve makes most | `my_hands` calls theta's existing `postflop_why` on the open solve at each graded postflop decision but a fold (`why`, default true; `aside: false`, so no extra solve), keeps the hero's combo row in bb (`decisions[].why`: target, base, gain_bb, kind, bet, frequency, parts, who, notes). The replay shows it under theta's mix with the WHY view's colours and words (`REASONS` / `COSTS` of exploit.js), the two biggest sources of each part. theta has no stored sessions, so GTOpen's "WHY button for hands checked before" has no counterpart. |
| 1.47.1, 6d955b5da (#234) | An opened hand replays from the deal, not the costliest decision | theta already opened at the deal (step 0); the step label now says "The deal", and Next mistake (`N`) goes straight to the hero's first action on the mistake's street, as GTOpen keeps its jump. |
| 1.47.2, 7087ffba2 (#235) | Players still in the hand stand out, folded seats fade | New seat list in the replay (position, name, cards or card backs, stack in bb): seats still in are outlined in the accent colour with card backs, folded ones fade to 40 %. Light theme only. |
| 1.48.0, 08da2c338 (#236) + d48bed2f9 | The replay ends with how the hand ended; the pot's missing part is only called rake when it can be rake | `theta_history::ending` reads the text after the action (HRC's parsers stop there): "collected ... from pot" (main and side pots added), "Uncalled bet (X) returned to", "shows [..] (words)", the showdown mark, longest name first. `my_hands`' `replays[].end`: how (showdown / fold), pot, won, returned, shown, rank, hero_net, and `rake` only when 0 < gap <= max(15 % of the pot, 1 bb) (GTOpen's bound), else `unexplained`. With nothing in the text the one player left takes the pot (`from_text: false`, rake unknown). The replay's last step, Result, shows it. Run-it-twice boards and CoinPoker cash-outs are not read (theta's parsers are tournament parsers, and the CoinPoker part was not taken). |
| 1.47.0, 204b6ce5a (#233) | Open in Browse fills Bet sizing with the hand's sizes and common ones, widest that fits the GPU, stepping down | `my_hands` gives each postflop decision `open.sizes` (the hand's bets in % of the pot, raises in % of the pot after calling, all-ins "a"). Open in Postflop merges them with 33 / 75 / 125 % bets and a 60 % raise per street (a real size within 20 % of a common one replaces it) and tries the levels widest first with theta's tree-memory estimate (`treeMemory`, postflop.js: `postflop_solve` with a tiny `memory_mb` answers what the tree needs without building it) against 70 % of the free memory (the Postflop page's warning level): drop the flop overbet, then the turn's common sizes, then the river's, then only the hand's sizes, then the review's own tree. Different from GTOpen: no lead sizes, because theta's Postflop form has no lead field (leads use the bet sizes there); memory instead of a GPU. |
| 1.46.0, 68f96874f (#232) | A drop keeps only the hands no session holds yet | theta keeps no sessions: `my_hands` keeps the first copy of each hand by site and hand number (`duplicates`, a note), so a file dropped twice or an overlapping newer export solves no flop twice; the page shows "N repeated hands skipped" under the drop area. |
| 1.48.3, 1a1735107 | The opened hand's outline goes all the way round | The mistakes rows of the opened hand get `mh-open`: an outline on the row (`outline-offset: -2px`, all four sides) and the accent tint; set without redrawing the table. |
| 1.48.4, be9a79756 | The YOU column's text takes the action's colour | theta's column is Played (and "Played ..." in the replay): fold blue, check / call green, bet / raise red, all-in purple, the chart hues of actions.js darkened for text on white (the call green #a5c9a2 and fold blue #6da2c0 are fills, too light to read as text). |
| 1.48.5, 074f93f01 | Tips on a hand card's colour blocks formatted like the app's other tips | theta's combo cards in the range viewer's hand panel: each colour block has a tip like the study chart's (`.cb-tip`): the action's swatch and name, the combo, then frequency, weight, the action's EV (where the view has one), the hand's EV and EQ in a small table. |
| 1.48.6, 297d81f48 | Buttons keep their text colour | `.btn` sets `color: var(--text)`; before, buttons took the browser's button text colour (which follows the system theme, so it could differ from the light app). |

**Checks.** Unit tests: `theta-history` `ending::tests` (a fold with the bet returned, a showdown with side pots and
words, the longest name wins, no ending), `theta-study` `myhands::tests` (the ending's pot, rake bound, unexplained
gap and fold-only fallback; sizes in % of the pot; a hand read twice kept once). Golden cases `my_hands` and
`my_hands_icm` re-recorded on purpose (the owner's approval of this batch): new fields `duplicates`, `replays[].positions`,
`replays[].end`, `decisions[].why`, `decisions[].open.sizes`; nothing else changed. The app smoke page
`results/gui_merge_2026-12-16/smoke/pages/w5-myhands.mjs` now also checks the outline, the replay starting at the deal
with seats, the Result step, the coloured Played text and repeated hands skipped (12/12 checks); `hands`, `postflop`,
`w3-postflop-form` and `exploit` pass as before. Time: WHY adds one best-response walk per graded postflop decision;
on the golden fixture (2 flops, 15 iterations) `my_hands` took 41 s with 3 threads on a busy machine.

## Not taken now: the preflop sample share (1.45.0)

GTOpen 1.45.0 (b05d8055b, fc6c31c17, ce56834e7, 9ce56a108; #230) learns on a rotating share of its 1,024 multiway
samples while a GPU solve is rough and on all of them once it is close. Engine speed work belongs to the speed pass
on a quiet machine, so this batch only writes the design: [docs/research/gtopen_sampling_2026-12-17.md](../../docs/research/gtopen_sampling_2026-12-17.md),
listed under the micro-optimisation step of docs/ROADMAP.md ("Order after the refactor", item 2). In short: theta has
no fixed sample set; the idea maps onto the Monte Carlo engine's runouts per showdown (value showdowns on fewer of the
8 runouts while the convergence indicator is high, on all of them once it is low, following each check both ways),
and theta's 2026-12-14 measurements predict it will not pay, so the plan starts with a no-code gate (`mc6` at 2 vs 8
runouts) before any code.

## Skipped: CoinPoker cash scenarios and antes (decided 2026-12-17)

1.45.1 (e740537fb, #231: eight CoinPoker NL2-NL500 six-max scenarios), 1.47.3 / 1.48.1 (11be09f27, #237: their antes
and true small blinds) and 1.48.2 (0e5ca16cc, #238: 0.24 bb ante). The owner excluded them when approving the batch.
They are settings of one site's tables rather than solver or study features, and GTOpen itself marks most of the
caps and antes as estimates ("check the lobby"). Nothing of them was taken into theta.
