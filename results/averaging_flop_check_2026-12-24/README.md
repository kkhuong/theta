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

*(No result yet, and none looked at: the pod had time for only 5 of its 58 heavy spots; 162 of 192 are done (08:34 UTC) and in `raw/spots.tsv`, unscored. The other 30, all with one pot or more behind, run one at a time on the cloud session's own machine, at no cost. The rule above stands.)*
