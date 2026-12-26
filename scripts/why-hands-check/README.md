# why-hands-check

Checks what theta says about WHY (`postflop_why`; "Insights" in the app and My Hands) against the solve itself: every hand
it names or describes, every number, and the words printed around them.

    cargo build --profile fast-test -p theta-server
    node scripts/why-hands-check/check.mjs --bin target/fast-test/theta-website --out /tmp/why.json
    node scripts/why-hands-check/check.mjs --bin ... --street river --only Ks9d5c     # one street, one board
    node scripts/why-hands-check/check.mjs --bin ... --js DIR                          # the words of another UI version

It starts the server on a free port with a folder of its own, solves the spots of `spots.mjs` on the CPU, and reads the
strategies with `postflop_node`. Everything it compares with is its own: cards, ranges, a hand evaluator, equities over
all runouts and the kinds of hand (`poker.mjs`); both players' ranges at a decision (the starting weights times the
strategies on the way); on rivers, and on turns of the spots marked `recompute` (three of them flops, below a turn card), the whole split worked out again one pair of hands at a
time. The words come from the UI's own `whymodel.js` (`words.mjs`; the tables in `exploit.js` and `myhands.js` for a version
before it).

`--plant N` puts one false statement into every Nth hand's answer (six kinds in turn) and says how many were caught: a check of
the checker, to be run where the clean count is 0.

`pages.mjs` opens the pages in Chromium (Playwright) at phone, tablet and desktop width: the Insights lines, a cell of the Sims
screen and a My Hands replay, whether they can be read where they are, and script errors. `check_report.mjs`: the flop report's words.

    node scripts/why-hands-check/pages.mjs --bin target/fast-test/theta-website --shots DIR

What counts as one explanation:

- `hand`: one hand's comparison of two actions, as My Hands prints it (kind of hand, kind of bet or call, each part with up
  to two kinds of opponent hand). Hands held under 1 % of the time are left out.
- `line`: one kind of hand in the Insights panel, with its tooltip ("Mostly value (...), from ...").
- `class`: one grid cell in the Sims page's Insights.
- `text`: the operation's own text.

An explanation is wrong when at least one check fails. A named kind of hand fails when no hand of that kind in the
opponent's range, dealt with the hero's cards, both takes the reply the part is about at least 0.5 % of the time and is
worse / better / behind as the sentence says. Two actions are compared when the range takes both at least 5 % of the time
(a fold always), as My Hands does.

Results: `results/why_hands_check_2026-12-23/README.md`.
