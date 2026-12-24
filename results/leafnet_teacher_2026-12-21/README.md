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

## The pod's files (`pod/`)

Runpod miq19zz8i0eta6, cpu3c x 32 vCPU (AMD EPYC 9655P, `machine.txt`), $0.96/h, launched 2026-12-21 10:16 UTC. Engine:
public mirror 8c907b2 (= b2e8a4b) plus the patch of f3e694b. The lines carry no `label_version` (written before the tag);
theirs are:

| files | rounding | stop | tree |
|---|---|---|---|
| `teacher/`, `truth/` (8 flops) | stochastic_sums | 0.3 % or 200 iterations | `f33_t75_r-_jam_cap2` |
| `flops23/` (flops 2 and 3 of 3) | nearest | 2 % or 60 | same |
| `newnormal/` (spots 2,000,000-2,000,029 again) | stochastic_sums | 2 % or 60 | same |
| `check.jsonl` (spot 2,000,112 against its stored label: identical) | nearest | 2 % or 60 | same |

One file per spot, plus each solve's log in `log/`; `job.log` is the run. `SHA256SUMS` (added at the end) lists the
pod's own checksums, checked against this copy before the pod was terminated.

## Results

Pending.

## Pod cost and integrity

Pod miq19zz8i0eta6 (cpu3c, 32 vCPU, $0.96/h), 2026-12-21: 118 minutes, **$0.94** (Runpod's billing: $0.9367). All 913 files were
checked against the pod's SHA-256 sums before it was terminated (`pod/SHA256SUMS`; the API then answered 404). 200 teacher
spots, 200 three-flop spots, 24 test spots, 30 spots re-solved with the new rounding.
