# How good is this answer?

Every answer with a strategy or an EV has `quality`, and a line of it in its text, which stands first when the answer is not good. The same object everywhere: solves, single decisions, reports, My Hands, Practice,
exports, the Library.

```json
{"verdict": "rough", "gain": {"of": "hand", "pct": 1.2, "target_pct": 0.2}, "about_equal_ev": 0.72,
 "not_good": [{"what": "stopped", "text": "it was to get to 0.20 %, and ended before"}],
 "to_do": {"do": "solve_on", "accuracy": 0.2, "text": "Solve on to 0.20 % of the pot"},
 "text": "quality: rough: a player could still win 1.2 % of the pot by playing otherwise; ..."}
```

| Field | |
|---|---|
| `verdict` | `good`. `rough`: which hands do what, not how often. `not_converged`: no number to go by. `not_measured`: nobody knows; never taken for good |
| `gain` | the most a player could still win by playing otherwise while the others stay as they are. `of: "hand"`: % of the pot the hand began with. `of: "decision"`: from here on, % of the pot here. A sampled one has `error_pct`, and the verdict goes by two of them more |
| `moved` | sampled hands before the flop: how many points the frequencies moved for the last doubling of the deals, at the decision (`line`) where it was most; up to `target_pp` it is good |
| `about_equal_ev` | the one rule of what is about equal (`Quality::too_close`), for grades too: two actions of one hand whose EVs are nearer than this are about equal. In the unit of the answer's EVs |
| `not_good` | `what` is not: `hand`, `decision` (`line`), `hands`, `rare_line` (solved, for ranges that hardly ever come), `model` (EVs against a player model), `stale`, `stopped`, `unknown` |
| `settled` | a whole hand sampled before the flop: whether it has settled by the rule its solve stops by itself with (30 million hands, under 0.01bb for all seats together, nothing common moved by 2 points), `deals`, between what bounds the gain of all seats lies (`gain_at_least_bb`, `gain_at_most_bb`), and what is `missing` ([solver](solver.md), "Until the hand has settled"). It is stricter than `good` |
| `to_do` | what helps: `solve_on` (to this `accuracy`, or by this many `iterations`), `solve_spot` (`postflop_solve_on` from this decision), `measure` (`load` the whole file) |

## The limits

| | good | rough |
|---|---|---|
| gain, % of the pot | up to 0.2 | up to 2 |
| gain of a sampled hand | up to 0.5 | up to 2 |
| sampled: frequencies moved, points | up to 5 | up to 10 |

And a common decision of a sampled hand needs 10,000 deals. At those limits the frequencies of a range were 2 points off on average and 4 at worst after the flop when good, 6 and 9 when rough; before it at most 5 and 12. The constants and their reasons
stand in `crates/theta-runtime/src/quality.rs`, the measurements in [results/answer_quality_2027-01-01](../../results/answer_quality_2027-01-01/README.md), the thinking in
[design/answer_quality_2027-01.md](../design/answer_quality_2027-01.md).

## Which number it is

- **An open spot of two players** (`postflop_solve`, `postflop_load`, ...): the larger gain of the two, with nodelocks kept.
- **A decision after the flop** (`postflop_node`, `postflop_study`, `postflop_why`, ...): the decision's own gain, as `postflop_accuracy_at` measures it. A solve good as a whole can hold a decision nobody comes to, which is
  not solved.
- **Other sizes at a decision** (`postflop_other_sizes`): the least good of the two solves and the solved hand there.
- **Three players and more**: the largest gain. Of the whole hand only: what can be won from one decision on is not measured there.
- **Before the flop, push or fold** (`nash`): each player's gain is counted.
- **Before the flop, sampled** (`engine: "monte_carlo"`): measured on new deals after the run, 3 to 6 % of its time. It can read up to a third too small. Each decision of `nodes` has its own `quality`. A `.theta` file keeps it
  (`settings.accuracy`); an `.hrcz` can't, and is measured when it is loaded whole.
- **Several solves in one answer** (a report, My Hands, best size): the worst of them, named in `text`.
- **Against a player model**: the EVs are good to about 3 % of the pot, whatever the solve reached: which of many equally good strategies the model was fitted to moves them so far.

## What it does not see

- Ranges, payouts or bet sizes that are not the real ones.
- Before the flop, sampled: play after the flop, and whether the values at the ends (checked down, flop values, a leaf net, ICM) are right.
- With three players and more: whether there is another equilibrium.
- `review_hands` and My Hands' push-or-fold decisions are solved by a fixed number of steps, as HRC does, and nobody measures them: `not_measured`.
