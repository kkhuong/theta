# Two answers that looked wrong when HRC's mode went (2027-01-01)

Both on a Linux cloud machine, CPU, `fast-test` profile.

## The last bit of the equity tables: which hand moves first

`fixtures/tree_3way_general_icm.json`: 3 players, 2500 / 3000 / 2000 chips, blinds 50 / 100, ante 10 from every player, ICM 50 / 30 / 20, raise tree "general",
fictitious play. Solved with HRC's all-in tables (two-way and three-way) and with Theta's (count / total), all else the same.

The EVs of every action agree to 1.5e-14 until the strategies part, in iteration 3. Fictitious play moves only the hands that gain most in each
iteration, a few of the 169, equal gains by hand strength. At that moment everybody folds to the second player's raise over `[R230]`, so 165 hands gain the same
1.58451968009671 by it, to 1e-12. One unit in the last place decides which of them go first: 85s with HRC's tables, 42s with Theta's.
No hand chose between two actions of different worth. 15 iterations, where the recording stops, are far from solved; further on both reach the same answer:

| Iterations | EV, HRC's tables | EV, Theta's | Largest gain, HRC's / Theta's |
|---|---|---|---|
| 15 | 33.5283, 35.5055, 30.9662 | 33.5235, 35.5115, 30.9650 | 0.456 / 0.465 |
| 100 | 33.5108, 35.4152, 31.0741 | 33.5102, 35.4121, 31.0777 | 0.033 / 0.034 |
| 1,000 | 33.5017, 35.4167, 31.0816 | 33.5036, 35.4163, 31.0802 | 0.0018 / 0.0020 |
| 10,000 | 33.5035, 35.4178, 31.0787 | 33.5042, 35.4171, 31.0787 | 0.0011 / 0.0012 |

(EV and gain in prize units of 100.)

## The EV against a model moves between equally good solves

`postflop_report` of Kh7d2c with `villain_model` (IP stabs, c-bets and leads 60 %), the spot of theta-api `tests/report_model_storage.rs`: pot 100, 200 behind,
no ante, OOP AA,QQ,AKs,KQs,QJs,JTs against KK,TT,AKs,KJs,QJs,T9s, bet 75 % and all-in raises on every street, cap 2, 4 threads.

| Storage | Variant | Accuracy asked | OOP's EV without the model | against it |
|---|---|---|---|---|
| f32 | auto (dcfr-g4) | 0.3 | 53.517 | 93.00 |
| f32 | auto | 0.1 | 53.528 | 92.48 |
| f32 | auto | 0.03 | 53.528 | 92.58 |
| f32 | dcfr+ | 0.3 | 53.518 | 90.57 |
| f32 | dcfr+ | 0.03 | 53.528 | 89.74 |
| compact_avg | auto (dcfr+) | 0.3 | 53.514 | 90.95 |
| compact_avg | auto | 0.1 | 53.528 | 90.80 |
| compact_avg | auto | 0.03 | 53.528 | 90.11 |

What the spot is worth agrees to 0.02; the EV against the model spans 3.3 in f32 alone, by the variant more than by the accuracy. compact_avg lies inside that span.
The test holds compact_avg within 4 % of the pot of f32 (compact, fitted to the last strategy, was 4.9 off on this spot).
