# Three and four players, GTOpen and Theta on the same trees (2027-01-01)

What the numbers of `docs/design/multiway_speed_2027-01.md` come from. Intel Xeon at 2.1 GHz, 4 cores, nothing else running. GTOpen 1.133.1 (`9d951ccdb`), its own
release build; Theta's main (`ec30732c0`) and `theta-four-way-0101` (`4519fb4e5`, then `694ee4453`), release builds for the same processor. Chips, no rake, no ante, 30 in the pot,
60 / 15 / 35 (/ 20) behind, bet 50 % or all-in, one all-in raise; a flop bets so on the flop and has only all-in after it. Both trees have the same number of decisions.

| File | What |
|---|---|
| `bench.mjs` | both programs on one spot, the same number of rounds: a round, a check of the accuracy, rounds and seconds until nobody can gain 0.3 % of the pot (a check every 10 rounds), memory |
| `rows.jsonl` | what it gave. `prog`: `gt` GTOpen, `main`, `four` and `four2` the four-player branch, first and later, `skip` stops at our own fold, `t~N` the trial kernel (below); `set` is the run, `spread` the slowest over the quickest |
| `conv.mjs`, `rounds.jsonl` | rounds to 0.3 % and 0.1 % by how rounds are averaged, 4 boards a spot |
| `samp.c`, `rep.mjs` | a sampler (every millisecond of processor time) and where the samples fall |

**How sure.** Turns and rivers of three: medians of 3 runs, mostly within 10 %. Flops, turns of four and one-thread rows: one run. The two programs report the same spot's
accuracy a little differently from round to round (they do not play the same first rounds to the last digit), so small gaps in rounds mean nothing.
Rows before the last repair of the bench (flops with a round number that does not divide) are left out.

**The trial kernel** followed GTOpen's file `crates/solver/src/multiway/pairs.rs` step by step, so its code is not kept here, only its rows. It ran on `ec30732c0`: `t~1` takes it for every end, in f32; `t~2` in f64;
`t~0` is the same program with the trial off; `t~3` and `t~4` take it only for three players in and for ends that are alone in their sweep.

It changes no answer that matters: what can be gained after 48 rounds is the same to three digits in f64, and within 5 % of itself in f32.
