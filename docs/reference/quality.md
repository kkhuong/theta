# How good is this answer?

Every answer with a strategy or an EV has `quality`, and a line of it in its text, which stands first when the answer is not good. The same object everywhere: solves, single decisions, reports, My Hands, Practice,
exports, the Library.

```json
{"verdict": "rough", "gain": {"of": "hand", "pct": 1.2, "good_pct": 0.2, "rough_pct": 2}, "about_equal_ev": 0.72,
 "to_do": {"do": "solve_on", "accuracy": 0.2, "text": "Solve on to 0.2% of the pot"},
 "text": "quality: rough: a player could still win 1.2% of the pot by playing otherwise. Solve on to 0.2% of the pot"}
```

| Field | |
|---|---|
| `verdict` | `good`. `good_before_the_flop`: as good as `good`, but how well the play after the flop is solved nobody measured. `rough`: which hands do what, not how often. `not_converged`: no number to go by. `not_measured`: nobody knows; never taken for good |
| `gain` | null where it is not measured. The most a player could still win by playing otherwise while the others stay as they are. `of: "hand"`: % of the pot the hand began with. `of: "decision"`: from here on, % of the pot here. `of: "all_seats"`: of a sampled hand before the flop, all players together, % of the pot it began with; `"all_seats_before_the_flop"`: the same where it is played on, by playing otherwise before the flop only. Up to `good_pct` it is good, up to `rough_pct` rough. A sampled one is known by a `bound`, `at_most` or `at_least`, and has `bb`, the same in big blinds |
| `moved` | sampled hands before the flop: how many points the frequencies moved for the last doubling of the deals, at the decision (`line`) where it was most; good where it stands `still`: under `target_pp`, or when the move is worth next to nothing there, by the rule a solve stops by itself with ([solver](solver.md), "Until the hand has settled"). `doubled_at`: the hands they had doubled to; what came later is not in it |
| `about_equal_ev` | the one rule of what is about equal (`Quality::too_close`), for grades too: two actions of one hand whose EVs are nearer than this are about equal. In the unit of the answer's EVs. Null: nobody knows, which does not mean that they are equal |
| `not_good` | `what` is not: `hand`, `decision` (`line`), `hands`, `rare_line` (solved, for ranges that hardly ever come), `model` (EVs against a player model), `stale`, `stopped`, `later_streets`, `measured_briefly` (a short solve, measured with too few new hands to say what could still be won), `fewer_hands` (good before the flop, and not finished: fewer hands than a solve deals that stops by itself), `unknown` |
| `settled` | a whole hand sampled before the flop: whether it has settled by the rule its solve stops by itself with (enough hands, a small gain for all seats together, nothing common still moving, or only for next to nothing), `deals`, between what bounds the gain of all seats lies (`gain_at_least_bb`, `gain_at_most_bb`), by which part of the rule its play stands `still` (`by`: `frequencies` or `worth`, and a `text`), and what is `missing` ([solver](solver.md), "Until the hand has settled"). |
| `to_do` | what helps: `solve_on` (to this `accuracy`, or by this many `iterations`), `solve_spot` (after the flop `postflop_solve_on` from this decision; before it `rare_spots` with it, in `load` or `nash`), `measure` (`load` the whole file) |

## The limits

| | good | rough |
|---|---|---|
| gain on a flop, % of the pot | up to 0.05 | up to 2 |
| on a turn or river, and push or fold | up to 0.2 | up to 2 |
| with three players and more after the flop | up to 0.3 | up to 2 |
| of a sampled hand before the flop, all players together, big blinds | up to 0.01, with play after the flop 0.1 | up to 0.04, 0.4, and at most 2 % of the pot for each player |
| and there: frequencies moved, points | up to 1.5 | up to 10 |

And a common decision of a sampled hand needs as many deals as one that is not marked "not solved yet" (`rare::SOLVED_VISITS`). At those limits the frequencies of a range were 2 points off on average and 4 at worst after the flop when good, 6 and 9 when rough. Before the flop "good" is the rule by which a sampled solve is done (`mc/settled.rs`). **One hand
can be further off than its range**: that is what `about_equal_ev` is for. The constants and their reasons
stand in `crates/theta-runtime/src/quality.rs`, the measurements in [results/answer_quality_2027-01-01](../../results/answer_quality_2027-01-01/README.md), the thinking in
[design/answer_quality_2027-01.md](../design/answer_quality_2027-01.md).

## Which number it is

- **An open spot of two players** (`postflop_solve`, `postflop_load`, ...): the larger gain of the two, with nodelocks kept.
- **A decision after the flop** (`postflop_node`, `postflop_study`, `postflop_why`, ...): the decision's own gain, as `postflop_accuracy_at` measures it. On a flop that takes seconds, so there it is the whole hand's (`gain.of` is `hand`, and the text says so), unless hardly anybody comes to the decision (under 1 % of the time: it is
  measured) or you ask with `postflop_accuracy_at` or `postflop_quiz`. A solve good as a whole can hold a decision nobody comes to, which is
  not solved.
- **Other sizes at a decision** (`postflop_other_sizes`): the least good of the two solves and the solved hand there.
- **Three players and more**: the largest gain, of the whole hand: what can be won from one decision on is not measured there. Each decision says how often the betting comes there (`reached`); under 1 % it is (and above it the gain is still the whole hand's, as the text says: of 2,817 such decisions in good hands 446 had more than 0.3 % of their own, 5.7 % at worst)
  `not_measured`.
- **Before the flop, push or fold** (`nash`): each player's gain is counted, in % of what the pot before the first action is worth to him (`pot_swings`; under payouts less than the chips in it, and to each another amount). The largest share counts.
- **Before the flop, sampled** (`engine: "monte_carlo"`): measured on new deals after the run, as many as take at most about 5 % of its time (more only where a hand may have settled, [solver](solver.md)). After a short run they are few and often prove nothing: then the answer is `rough` at best (`measured_briefly`). They give two bounds; `gain` is the one that proves something, and null where neither does. Each decision of `nodes` has its own `quality`. A `.theta` file keeps it
  (`settings.accuracy`); an `.hrcz` can't, and is measured when it is loaded whole.
- **The same with play after the flop** (`postflop` of `nash`): the gain is `all_seats_before_the_flop`, what could be won by playing otherwise before the flop only. How well the play after it is solved nobody
  measures, so the verdict is `good_before_the_flop` at best, where all the rest is good, and else `not_measured` or worse. It is `null` where too few new hands were dealt for a bound to prove anything.
- **A hand held to a frequency** (`frequency_locks`): `not_measured` at best: what that player could win there is not measured.
- **Several solves in one answer** (a report, My Hands, best size): the worst of them, named in `text`.
- **Against a player model**: `gain` is that of the seats that learn, and the verdict is `not_measured`: how far the EVs are off depends on what the model does where the solution is indifferent, and nobody
  measured it.

## What it does not see

- Ranges, payouts or bet sizes that are not the real ones.
- Before the flop, sampled: play after the flop, and whether the values at the ends (checked down, flop values, a leaf net, ICM) are right.
- With three players and more: whether there is another equilibrium.
- `review_hands` and My Hands' push-or-fold decisions are solved by a fixed number of steps, as HRC does, and nobody measures them: `not_measured`.
