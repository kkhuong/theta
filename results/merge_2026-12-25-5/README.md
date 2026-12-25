# Merge 5 of the series, 2026-12-25

On the sixth merge of 2026-12-24 (`../merge_2026-12-24f`). Linux x86-64, 4 cores shared with other work, `fast-test` profile, CPU only.

## Written before the first merge

What comes in, in this order: t^4 averaging by default on 2-way flops with one pot or more behind (`theta-averaging-flops`); an option, off, that keeps positive regrets whole
from an iteration on (`theta-late-jumps`); errors with a code, a field and a sentence, spots that cannot be dealt refused, ranges with a typo refused (`theta-clear-errors`,
`theta-pio-go-no-deal`); two studies (`theta-tree-menu-flops`, `theta-averaging-flop-check`); a heading's height and two page checks.

### What meets without a git conflict

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| t^4 on flops, bunching by default | a flop with a seating is solved with the marginal weights and t^4 for the first time by default; a WHY's private copy or a head start falls back to t^2 | `flop_default_weight` (nodelock and bunching), `bunching_default_fixed`, golden `my_hands` |
| t^4 on flops, model reports (`compact_avg`) | the storage has averages but the save's rule for the weight says it has none | read `spots/weight.rs`; `the_automatic_variant_goes_with_every_storage` |
| t^4 on flops, dead-card rivers and suit twins | answer and accuracy wrong together | `a_t4_flop_reaches_its_target_with_the_gain_true`, the reference solver |
| t^4 on flops, the random search against the reference | the reference takes a weight of its own | theta-postflop's reference tests |
| t^4 on flops, texts | the app, the schema, solver.md, USAGE still say "t^2 on the flop" | a search for "t^2", "t²", "dcfr-g4"; nothing else notices |
| t^4 on flops, answers that do not say the weight | the ladder's rows, the trust sweep's points, an opened save | a test for each |
| the regret hold, t^4 | the loops of t^3 / t^4 make a kernel of their own; the hold set on the game is not in it: the option does nothing | `regret_hold_starts_at_its_iteration` |
| the regret hold, a head start or a rebuilt tree | the option is lost with the old kernel | read |
| the regret hold, a GPU | solved without it | both GPU plans refuse it (tested) |
| cannot-be-dealt check, bunching by default | the check runs before the folds taken from the seats are known, or after the weights have been counted (slow, and a panic or an answer first) | `no_deal.rs`, with the seats' folds |
| cannot-be-dealt check, exact by itself on narrow rivers | exact refuses with another text, or falls back to marginal and answers | `no_deal.rs` |
| cannot-be-dealt check, HRC mode, saves, reports, patterns, My Hands | one way in without the check | `no_deal.rs`; reading every caller of the folds |
| ranges with a typo refused, the new app's operations (player models, packs, report queue) | a range that used to pass is refused, or passes unread | `range_typos.rs`, golden_api |
| "AK-A8" read as Pio reads it | a golden or a preset holds the old reading | golden_api; any golden that moves is traced |
| a fault kept by its text, bunching's new refusals | the app shows the text without a sentence: right, only less helpful | `problems.rs` |
| app: `named()` / `data-arg`, the new form controls | a field at fault that is not outlined | `problems.rs`, page smoke |

### Written twice

The rule for t^4 (`CfrVariant::automatic`) in words: the app's tooltip and Advanced settings, the schema of `cfr_variant`, USAGE, solver.md, both READMEs. The hold: `variants.rs` for 2-way (the loop of plain DCFR in
`solver.rs`, the general kernel, the t^3 / t^4 loop), `multiway/solver.rs` for 3-way. "No hands can be dealt": the search over cards (`theta-cards/src/deal.rs`) and the count of
deals (`theta-postflop/src/bunching.rs`); both must refuse.

### Goldens expected to move

`my_hands`, `my_hands_icm`, `postflop_report`, `postflop_report_settle_off`, `postflop_turn_cards` (t^4), `ops_json` and `operations.md` (texts), and what "AK-A8" moved on its own branch. Anything else is traced
before it is recorded.
