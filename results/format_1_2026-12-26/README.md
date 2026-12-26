# A `.theta` file holds what the solve used, not what was typed (2026-12-26)

Why: a 2-way or 3+ way file was rebuilt from the call plus the program's defaults of the day. A default changed later closes the file (another tree) or, worse, opens it with
other payoffs and no word: with FGS and no blinds given the big blind is a tenth of the pot. The format is to stay as it is after the first public release.

## The rule

`resolve` is the only place that reads a default; `build` reads none. A solve is resolve and build, opening a file is build alone. What is saved is what `build` takes: the tree's settings, the
hands with their weights by name, rake, payoffs (seating, stacks, blinds, model with its depth and method), bunching (folded ranges as weights, method, deals, seed), rules, method of solving.
What was typed stays beside it, to fill the form again.

## What it touches, written before the first edit

- **Who uses it:** every solve (2-way, 3+ way), `load`, `resolve`, spots set aside for want of memory, private copies (ladder, WHY), warm starts, reports (each flop), the solve cache and its keys, My Hands, Play, the app's form.
- **Written twice:** 2-way in `build_and_solve`, `configure`, `set_up_tree`, `Payoffs::new`, `bunching::settle`; 3+ way in `parse` and `solve_with`. The words of a file (`named`) a third time.
- **Silent if wrong:** other payoffs on the same tree (blinds, smallest chip amount, FGS depth, ICM method), other weights, hands in another order. None changes a path, so nothing noticed.
- **Must not change:** any number of any solve; defaults; cache keys (an answer found again); speed and memory of the solve itself (only what happens before it is touched).
- **Which test notices:** `reference.mjs` (below); a program whose defaults are all others opens every file without a difference; each field taken out of a file is refused by its name; each field changed changes the fingerprint.

## Step 1: the record before the change

`node reference.mjs THETA_WEBSITE OUT.json` solves, saves, opens, solves on and saves again, and hashes the unpacked records of both files: every regret and sum of every decision. 240 cases, 120 in each rule set: 37 2-way
spots, most leaving out what the program fills in, 13 3+ way, 4 before the flop, 66 `.theta` files of 25 and 26 December. `before.json`: theta-files-land 40e7c361d, Linux x86-64;
two runs of the same program give the same 240. `--compare BEFORE AFTER` lists every difference. (The hashes hold on one kind of machine: another processor may round otherwise.)

Not in it: a continuation model of three players with its own 60 steps (minutes; 6 steps are), GPUs, threads above one.

## What was done, two players

| Step | Before | After |
|---|---|---|
| a program with every default another opens ten files that leave them out | 10 depend on the defaults, 7 of them read other EVs without a word | the same numbers, also solved on |
| the 240 cases | - | 238 the same to the bit; 2 are preflop hands whose chosen method of tournament ICM was lost on opening (what is shown changed, not the solve) |
| a bonus on a decision that faces a bet on a later street | the file did not open again ("no child 'b32'"), by reading also: the wrong decision where two sizes collide | comes back to its decision |
| a field taken out of a file | filled in by the program | refused by its name (61 kinds of field; each is used by at least one spot) |

With the header (step 7) the 132 cases that open files of 25 and 26 December are refused, as decided; of the 108 spots solved anew 106 are the same to the bit, and the 2 above. The 238 were counted before that step.

## Step 8: players as lists, and what a file says of the ends

| What | Checked by |
|---|---|
| every per-player field is a list by player; `needs`, unknown fields and unknown record parts | `no_field_is_named_for_one_of_two_players`, `a_newer_field_is_named_and_a_need_is_refused` |
| a field an older Theta would pass over in silence | `a_field_that_would_be_passed_over_in_silence_is_decided_on` (fails when a name is taken off its list) |
| `pot_worth`: a lost prize is said on opening, in files of strategies too | `a_file_says_what_does_not_fit_and_decides_its_rules` |
| a spot of HRC's rules from a file, solved on beside a normal solve | the same test: each gives what it gives alone |
| a list of inputs of a later version, also with a field unknown here | the same test: "update Theta" |
