# Errors a person can use (2026-12-24)

Branch `theta-clear-errors`, on `theta-bunching-default` 6701c16d2 with main d352e2042 merged in. No solve's numbers change but one: a nodelock on a range written "AK-A8" (section 2). CPU only; no rented machine.

## 1. Spots in which no hands can be dealt

A 3-way solve whose folded players held every card a player needed ended in "the solve broke down: a player's best-response gain (1
of 3) is NaN". Every such spot is refused now before its tree is solved, 2-way and 3-way, with one check
(`theta-postflop/src/deals.rs`, `theta-cards/src/deal.rs`), and the error says why. Found on the way:

| Spot | Before | Now |
|---|---|---|
| 3-way, CO and HJ fold AA, a player has only hands with an ace | "NaN" | no three hands can be dealt together on this board: the folded players always hold a card that every hand of SB needs |
| 2-way, no bunching, KK against KK on Kh7d2c5s9h | "NaN" too | no pair of live hands can be dealt on this board: every hand of OOP shares a card with every hand of IP |
| 2-way or 3-way, marginal bunching, CO folds KK, AK against KQ on Kh7d2c5s9h (one king is left) | **solved, with EVs** of a pot that cannot come: the model weighs each hand alone | refused |
| 3-way on KsKhKd7c2c, two players have only kings, the third plays everything | "NaN": the search gave up after a million deals | refused |
| A range of only 77 on 7h7d7c5s9h | "player 0's range is empty on this board" | SB's range has no hands left on this board: every hand in it uses a card of the board |
| A flop report with such a flop | ended when its turn came (49 s into a 13-flop report) | the flop is left out and listed with the reason (`skipped_flops`; in the text answer and in the app too), the averages are over the others; an error only when no flop is left. The estimate goes by the first flop left. `postflop_patterns` alike |
| Three folded players on AA; six players on QQ+,AQ+,KQ with an ace and a king on the board | blamed on a player in the pot; solved | the folded players' ranges cannot all be dealt on it; refused |

It is decided by the cards: a search for one hand per player, folded players included, checked against every deal on 20,000 random small
cases, and by the reviewer on 1.5 million. It counts the cards left and remembers positions that failed; after 100,000 steps it gives up and
solves the spot (not seen since). The check comes before the tree is built, in `estimate_only` too. A second look, once the folded cards are counted, refuses a spot whose hands are possible but came in none of the deals the folded cards were counted from (folded weights of 1e-14: a report does not leave such a flop out, it ends there).
The Pio commands solved such a spot and printed 0. `go` refuses it now with the same words (the owner, 2026-12-24); the commands that only read are as they were.
Tests: `theta-api/tests/no_deal.rs` (six of its first seven failed before: 2-way, 3-way, f32 and 16 bits, low memory, ICM, a nodelock, a saved spot).

## 2. How an error travels

`Result<_, String>` everywhere, then `{"error": text}` from the HTTP server (an operation, a job, a live session's status or last steps, the
report queue), and the app showed the text. The text stays exactly as it was, for the command line, MCP and saved answers. Beside it the
server now gives `code` (stable, 28 of them), `plain` (what is wrong), `fix` (what to do) and `field` (the argument at fault):
[server-and-gui.md](../../docs/reference/server-and-gui.md#what-an-error-says).

- **One type in one place:** `Fault` in `theta-runtime/src/fault.rs`; every sentence in `fault/said.rs`. Whoever makes the error says it:
  `Err(said::pot().text("pot must be positive and stack at least 0"))`.
- **How it gets to the server:** the layers between pass texts only, and some put a context in front (a report's flop). The last 256 faults are kept
  by their text, and the server's one JSON writer joins the one whose text is in the answer's error. The same text is the same fault, so requests
  running side by side cannot mix them up. A fault that is gone, or an error without one, is answered as before. The alternative, an
  error type through every signature, would touch thousands of lines in every engine that other branches are changing now.
- **Errors read later** (a failed job, a live session and its last steps, a finished report): the fault is found when the error is made and kept with it
  (`fault::Told`). Looked up when read, a job got the explanation of a later one with the same text, or none after 256 others (found in the review).
- **The app:** `js/problem.js` (no DOM, tested in node) and `showProblem` / `problemEl` / `toast` in `js/ui.js`: the sentence, what to do, the field
  outlined, scrolled into view and unmarked at the next edit, the text behind "Details". A control has its argument's API name as `data-arg`
  (`named()`; agreed with `theta-app-parity`), and `field` is that name; a closed section around it opens. No screen looks into an error's text any
  more; `tests/problems.rs` fails when one does. The memory line of the Postflop form read its number out of an
  error's text: it asks for an estimate now.

### Ranges with a typo

HRC's reader takes what it can: under three quarters of a text it gives up, otherwise it drops the rest. So "AA,8zz" was refused and "AK,QQ,8zz"
solved without the 8zz. A solve refuses both now, naming the part: both ranges of a 2-way spot, a 3-way pot's, the folded players', locked ranges and strategies
before the flop (`range_warn::unread`, `range::parse_whole`). HRC mode still solves with the rest, as HRC does. One thing players do write was among the parts dropped: "AK-A8", which Pio reads as suited and
offsuit. The 2-way ranges had it right; a nodelock, a folded range or a preflop lock written so left those hands out without a word. It is
read as Pio does now (not in HRC mode); two goldens held the old reading and were recorded again in a commit of their own. Read as before: Pio's text, everything theta's
own writers give (a test), `[50]..[/50]` groups, `@50`, weights of 0, quotes around a text, a percentage alone. Tools that only look at a range keep
`range_warnings`. Tests: `theta-api/tests/range_typos.rs`, `theta-cards` `what_is_not_read`.

## 3. What people meet, the likeliest first

Provoked in the running app (Chromium), not only read. "Before" is what the app showed.

| # | What happened | Before | Now (field marked) |
|---|---|---|---|
| 1 | A piece of a range cannot be read | the IP range "top 20%" is neither Pio nor HRC notation: set_range bad hand 'top 20%' | IP's range has "top 20%", which is not a hand or a range. Write hands like AA, AKs, A5s+ or 22-66 ... (range) |
| 2 | A piece of a range cannot be read beside good hands ("AK,QQ,8zz") | **nothing**: solved without it | As row 1: refused before the solve, naming "8zz". (range) |
| 3 | An empty range | the OOP range is empty | OOP's range is empty. Add hands to it, or paste a range. (range) |
| 4 | No hand left on the board | OOP's range is empty | OOP has no hands left: every hand in the range uses a card of the board. ... (range) |
| 5 | No two or three hands can be dealt | "... is NaN, not a finite number" | The two players can never both have a hand here: every hand of OOP shares a card with every hand of IP. ... (both ranges, or bunching) |
| 6 | A card twice, too few cards | board "Kh7dKh": set_board duplicate card Kh | A card is on the board twice. Pick 3 cards for a flop, ... (board) |
| 7 | Pot or stack 0, blank or negative | Enter the pot and the effective stack. | The pot has to be above 0. Enter the pot in big blinds. (pot, or stack) |
| 8 | A bet size that is none | bets oop river bet: "abc" is not a size (a % of the pot, or "a" for all-in) | "abc" is not a size (OOP's bet on the river). Write sizes as % of the pot, like 33 or 75, ... (that size) |
| 9 | A postflop tree over the memory | the tree needs about 183 MB in storage f32, more than ... Estimate: {"memory_bytes":183442816, ... and the rest of the estimate as JSON | This spot needs about 183 MB of memory and 63 MB can be used. Use fewer bet and raise sizes, narrower ranges, or start on the turn or river. (sizes) |
| 10 | A preflop tree over the memory | ... above the memory limit of 60 MB (memory_mb, THETA_MEMORY_MB, ...) | This tree needs about 618 MB of memory and 63 MB can be used. Use fewer sizes, fewer players to the flop, ... |
| 11 | A nodelock or player model on a spot solved in 16 bits or compact storage | **nothing**: the message was written and wiped at once ("turn compression off before locking") | This spot was solved in a smaller storage to save memory, and that storage cannot hold a nodelock or a player model. Solve it again with ... |
| 12 | Payouts missing, or a word among them | ICM: enter the payouts. | ICM needs the payouts. Enter the prizes as numbers, first place first, ... (payouts) |
| 13 | Every payout 0 | **solved**: "accurate to 0.000 % of the pot" | Every payout is 0, so no result is worth more than another. ... (payouts) |
| 14 | A word among the other stacks | invalid arguments: invalid type: null, expected f64 | A stack of the other players is not a number of 0 or more. ... (other stacks) |
| 15 | A seat without a stack | HJ: enter a stack above 0. | HJ needs a stack above 0. Enter it, or remove the seat. (that seat) |
| 16 | Players left under the table's players | Players left (4) cannot be fewer than ... | Players left is 4, but 9 sit at this table. Set players left to 9 or more. (players left) |
| 17 | Blinds or ante that cannot be used; all-in from the blinds | blinds must be positive; nobody has a decision in this hand | The blinds or the ante cannot be used. ...; Nobody has a decision in this hand: the blinds and antes put everyone all-in. ... |
| 18 | The rake over 100 % | rake: fraction in [0, 1) and cap at least 0 | The rake has to be at least 0% and under 100%, ... (rake) |
| 19 | A file that is damaged or not theta's | loading .../broken.theta: load_tree couldn't open ... set them with upi and load_tree there) | broken.theta cannot be read: it is damaged, or not a file Theta opens. ... |
| 20 | A file from another version | .../newer.theta: a .theta file of another version | This file was saved by a newer version of Theta, and this one cannot read it. Update Theta, then open it again. |
| 21 | A file with a 3-way pot | A multiway game: open it with postflop_load_multiway (theta call, MCP or HTTP); ... | This file holds a pot with three or more players. The app has no page for these yet. |
| 22 | A solved spot, hand or match that is gone (restart) | no postflop spot "pf6" is open (open: pf3); no session "p0fecb0cd5242" on every click | The solved spot is no longer open. Solve it again, or open its saved file.; This match is no longer there. (Play goes back to its start) |
| 23 | A GPU asked for and missing | device refused: gpu: this theta was built without the GPU (cargo build ... | This solve may only run on a GPU, and Theta cannot use one here. Let Theta choose the device, or use the CPU: the answer is the same, only slower. Where THETA_DEVICE is set to gpu_only: "Use the CPU, or start Theta without the setting THETA_DEVICE: ..." |
| 24 | FGS on a postflop spot without the seating | the fgs model needs the seating: give 'table_stacks' ... | This model plays the next hands too, so it has to know who sits where, and a postflop spot does not say. Solve the spot with ICM, or solve the hand from preflop with FGS: there the seats are known. |
| 25 | A preset player model changed or its name taken | "nit" is a preset: save under another name (model_copy from nit) | "nit" is one of Theta's own models and cannot be changed. Copy it and edit the copy. |
| 26 | Theta is not running; an answer that is none; a bug | Cannot reach the server. Is theta-website still running?; The server answered 502 without JSON.; internal error in "postflop_solve": index out of bounds ... | Theta is not answering. ...; Something went wrong inside Theta. This is a bug, not your settings. Try again. ... |

**Stopped, out of time, out of iterations** is no error: "Stopped. The strategy so far is accurate to 14 % of the pot." (before: "Stopped:
showing the strategy so far", and "Solved" at the iteration limit). Stopped before there was a strategy: a note in grey.

Row 24 can be reached through the API (3-way) on this branch. The 2-way solver asks for the seating on `theta-continuation-seating`: when the two meet, its error
(`theta-study/src/spots/icm.rs`, "the fgs and continuation models play the next hands from the seating") needs
`theta_runtime::fault::said::seating().text(..)` around it. The app's postflop form offers chip EV and ICM only.

### The rest, not worked over

They keep their own text (as a sentence with a capital and a full stop), without a code. Anything in them that reads like a program ("NaN", "undefined", JSON,
a panic) is replaced by row 26's sentence and moves behind "Details".

- The betting tree's advanced settings, scripted trees and HRC settings files (`treeform.js`, `cash.js` sizes by position).
- Nodelock editing beyond the frequency and the action: a pasted strategy, a path that does not exist, the ladder's steps.
- The line sampler, plots, exports to Pio and CSV, postflop data added to a preflop hand, the tracker page.
- Hand history import: a hand that cannot be read is listed with its own reason.
- Player models: a number out of range in a profile, a name with characters a file cannot have.
- The spot's name and structure library: a name already taken, a library file that is not one.
- Update and restart (`update.js`): its own texts, written for people already.
- Theta's 3-way pots have no page in the app: their other errors reach the API only.
- Bunching from a saved GTO Wizard tree or a preflop hand (`from_gtow`, `from_preflop`): the reading errors of those files.

## Screenshots

`shots/`: `<case>_<light|dark|phone>_<before|after>.png`. The app has one light theme (GUI.md, since 2026-12-16): "dark" is a system in dark mode, where it
stays light. Settings: river Kh7d2c5s9h, pot 6bb, 97bb behind, AK,QQ,88 against KQ,JJ,99, b33 / b75 menus, no ante in a postflop spot; memory cases with
`THETA_MEMORY_MB` 60 and 155; `scripts/shots.mjs`, `scripts/flows.mjs` and `scripts/drive.mjs` click them.


## Tests

- New: `theta-api/tests/no_deal.rs` (15), `theta-cards` `deal` (2), `theta-runtime` `fault` (5), `theta-server/tests/problems.rs` (4: 32 refusals over HTTP with
  their code, field and unchanged text; a job, a live session and a 16-bit nodelock; the app's model in node; every code documented; no screen matching texts).
- The whole CPU workspace (nextest, `fast-test`): 1,847 tests, 1,846 passed, 34 skipped. The one failure was a test of Auto sizes that expected a failed job's text "stopped"
  where the app now says "Stopped."; updated, and theta-server and theta-runtime passed again after the last edits (145 of 145).
- After the reviewer's commits, the reports that leave flops out and `data-arg`: 1,853 tests, 1,852 passed, 34 skipped. The one failure expected the
  older text ("cannot come") for two folded players on AA with an ace on the board, which now says that the folded ranges cannot all be dealt; updated, it passes.
  The page smoke then: 16 failed checks on 6 pages, each an old wording the check looks for; `hands` passes.
- With the review's second round (errors read later, ranges with a typo): the whole workspace again, 1,858 tests, 1,857 passed; the one failure was the golden of the
  "AK-A8" nodelock. After that change and a running report's note on flops left out: the whole workspace once more, 1,858 of 1,858 (34 skipped).
- `golden_*`: no recorded answer or error text changed by items 1 to 3. The merge of main re-recorded three goldens in its own commit.
- The page smoke (`results/gui_merge_2026-12-16/smoke`): the same 22 failed checks on 8 pages with and without this branch (old wordings such as "Lock as is", and `hands`,
  which finds no hands here); the other pages pass.
- The GPU build off the Mac compiles (`cargo check -p theta-api --features gpu-cubecl --tests`). Doctests pass. pre-ci, check-docs, check-arch and both scans pass.
- Not run: Metal builds and GPU tests (no kernel changed), the desktop app, public CI.

Item 1 was reviewed (c0b56829, 1bd0b93f, both in this branch). A review of items 2 and 3 and of the reports is owed.
