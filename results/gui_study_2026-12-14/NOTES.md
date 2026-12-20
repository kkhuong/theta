# Study tools: visual check (W13, 2026-12-14)

theta-server (target-study build) with THETA_WEB_DIR=crates/theta-server/web, port 8799, THETA_THREADS=6; headless
Chrome over the DevTools protocol at 1440 px, `?theme=light|dark`.

- Postflop demo spot (`demo_spot.json`): Kh7h2c, pot 6 bb, 97 bb behind, the app's default OOP/IP ranges (not a real
  preflop line), flop 33/75 %, turn 66 %, river 75 %, no raises, accuracy 1 % pot, 300 iterations max (stopped at 50
  iterations, 0.99 % exploitable), chip EV, no rake. Shots: `postflop_grid_ev_*` (EV in cells), `postflop_summary_*`,
  `postflop_graph_*` (equity graph with hover), `postflop_buckets_*` (strong bucket filtering the grid),
  `postflop_hands_*` (hand categories, grid filtered to flush draws), `postflop_combos_*` (combos display, AKs hand
  panel), `postflop_sbs_*` (side by side, AA hovered in both), `postflop_quiz_*`.
- Flop report (`flop_report_quick.json`, `report_*`, `report_progress_light.png`): the same ranges, pot and stack on the
  13 "quick" flops, small tree (flop 33/75 %, turn and river 75 %, no raises), accuracy 2 % pot, at most 150 iterations
  per flop; about 100 s for the 13 flops on 6 threads. Equal-ish ranges, so the numbers only show the tool.
- Preflop (`pre_*`, `pre_quiz_*`, `pre_sbs_*`): the Final table preset (9 players, ICM, BB ante 1 bb posted by the big
  blind from its stack, push/fold); EV in cells in $; quiz at U9's first decision; side by side at U8 facing U9's
  all-in (U9's shoving range beside U8's calling strategy, AJs hovered in both).
