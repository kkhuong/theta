# Player models by smallest EV loss (2026-12-28)

What the fits are: docs/reference/models.md. Here: what they cost, and how far their answers depend on the solve they are put on. Built with
the `fast-test` profile on a 4-core Linux cloud machine, CPU, chip EV, no rake, no ante in the noise cases (their pots are given as they are).

**Folds by smallest EV loss (`folds`) depend on the solve nearly as little as scaled ones. Bets by EV loss (`ev`) depend on it far more. So
`folds` is the default, with bets and raises scaled, and `ev` stays by name (decided after these measurements, 2026-12-28). Finer tuning is
left for later; these tables are where it starts.**

## How far two solves are apart

As in results/report_model_fit_2026-12-24: each spot is solved by DCFR to 0.3 % of the pot and by DCFR+ to 0.1 %, the model is fitted to
both, and the hero's EV against each is compared (% of the pot).

| Told | Spots | Fit | Median | Over 1 % | Worst |
|---|---|---|---|---|---|
| bets 60 % of the time | 47 | ev | 1.28 | 28 | 97.1 |
| the same | 47 | scale (the numbers of 2026-12-24) | 0.57 | 17 | 10.5 |
| folds to a bet or raise 70 % | 19 | folds (the default: a fold against the best of call and raise) | 0.81 | 8 | 8.6 |
| the same | 19 | an earlier form: a fold against what the hand's own mix is worth (`fold_own_mix.txt`) | 0.79 | 8 | 8.4 |
| the same | 19 | an earlier form: raises held first, calls alone compared with the fold | 1.42 | 11 | 10.5 |
| the same | 19 | scale | 0.69 | 6 | 5.8 |

The spots were picked in 2026-12-24 because they are hard, with a target far from the solve. The 19 are the small trees, in the order of
the file until a time limit.

**Why, in one spot** (`x200-7s7d2c`, IP after a check, pot 100): neither solve ever bets there. What a bet would be worth is then not settled
by the equilibrium: tens lose 6.8 by betting in one solve and 1.0 in the other, KJs 26.5 and 15.9. Bets by EV loss have half the tens bet in the
first and all of them in the second. Scaling lets every hand bet alike there. For the other spots the cause is assumed to be the same, not shown.

Tried on two spots without real help (`r200-Kh7d2c`, `x200-7s7d2c`; 9.0 and 9.3 apart): a band five times as wide (4.9, 9.6), a band that grows with the pot
at the decision (8.5, 9.4), a soft border over three such bands (7.2, 9.3) and over ten (5.0, 8.6).

## The thresholds of `size_warning`

The default scales bets as before, so the thresholds of 2026-12-24 hold for it. Measured again under `fit: "ev"` (`spread.mjs`, which gives the figures of 2026-12-24 from that data). Sizes under 3 % that put 5 % of the pot in at
the flop decision: 12 of 47 spots warned; EV that hangs on such sizes, median and worst: 2.02 and 11.2 warned, 0.43 and 19.8 not warned. Five spots over 2.4 %
are missed (`r200-Kh7d2c`, `n45-Ts6h2c`, `n60-Kd8d4s`, `n100-Qh7s5c`, `n100-8d8h3c`); with the scaled fit one was. None of the rules tried (1 to 10 %) catches
the last three. The numbers in the code are those of the scaled fit, unchanged. (The rule for the later streets is not in these figures.)

## Cost

`postflop_play_as_model` with `max_iterations` 0, wide ranges, pot 10, stack 40, median of 5:

(`folds` asks for the same walk of the tree, at the decisions with a fold only.)

| | Nodes | One iteration | scale | ev | More, in iterations |
|---|---|---|---|---|---|
| river | 45 | 0.15 ms | 8 ms | 8 ms | 0 |
| turn | 11,901 | 7.0 ms | 40 ms | 79 ms | 5.6 |
| flop | 420,392 | 323 ms | 1,027 ms | 2,517 ms | 4.6 |

A report on one flop (Kh7d2c, pot 5.5, stack 20, b75 and all-in raises, 62 iterations), median of 3: 21.4 s with `scale`, 22.1 s with `folds`,
19.9 s (once) without a model.

## Again

    cargo build --profile fast-test -p theta-study --example model_size_noise
    FIT=ev target/fast-test/examples/model_size_noise results/report_model_fit_2026-12-24/noise_cases.json OUT.tsv ID ...
    FOLD=0.7 FIT=ev ...            # folds told instead of bets: `folds`; FIT=scale for the scaled fit
    node results/model_fit_ev_2026-12-28/spread.mjs raw/noise_ev.txt raw/noise_flop_sizes.tsv
