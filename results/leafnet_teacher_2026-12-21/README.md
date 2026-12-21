# Teacher labels for the leaf net: A/B (2026-12-21)

Question: does the heads-up tournament leaf net get better from **tighter solves** (teacher labels), from **more flops
per spot**, or just from **more spots**, at the same compute?

Spots: ICM tournament spots of `leafnet_data` (`LEAFNET_ICM=1`): a final table, its bubble, a satellite or
winner-take-all around a heads-up flop pot of 10. There is no preflop hand, so no ante enters the ICM values.

| arm | labels |
|---|---|
| normal200 | 1 flop, 2 % of the pot or 60 iterations (today's labels, from the earlier runs) |
| teacher200 | the same 200 spots and flops, 0.3 % or 200 iterations |
| flops3 | the same 200 spots, 3 flops each (their own + 2 stratified), 2 % / 60 |
| normal600 | the 200 + 400 other spots, normal labels: about the compute of teacher200 and flops3 |
| mixed600 | normal600 with teacher labels on the 200 |

A mixed file cannot list a spot twice (normal and teacher): the trainer keeps an exact repeat once. Every arm trains
with the same settings (tournament net, 5 nets, 60 epochs). Test: 24 held-out ICM spots, 8 flops each, solved to the
teacher's accuracy (the older 33-spot truth was solved at 2 % / 60, so it shares the normal labels' bias).

**Rounding.** The existing labels were solved with 16-bit sums rounded to nearest; since 9611a39 the default rounds them
stochastically, so today's generator no longer reproduces them bit for bit (spot 2,000,112: up to 0.8 % of the swing in a
class; `THETA_STOCHASTIC_ROUNDING=0` reproduces it exactly). `flops3` uses the old rounding, like the normal labels.
Teacher and truth use the default, because the old rounding stalls at 0.3-0.65 % of the pot
(results/sr16_default_2026-12-20). So teacher minus normal is tolerance **and** rounding: all the solver error in the
labels we have.

The label: postflop minus check-down value, as before. From GTOpen (vendor/GTOpen, commit 24a4c3758): its shared data is solved to
0.5 % of the pot or 1,000 iterations (`crates/solver/src/share.rs:79-80`) and its net predicts solved minus a baseline
(`crates/solver/src/preflop/leafnet.rs:313`). Nothing is copied.

Run: `solve.sh` (pod: `pod_job.sh`), `arms.sn` (training files; tolerance against flop noise; signed bias), `train.sh`,
`score.sn` (errors with paired bootstrap intervals).

## Results

Pending.
