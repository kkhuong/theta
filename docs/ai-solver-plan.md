# A neural network solver for pie: prototype plan

Goal: GTO Wizard-style solving of a spot in seconds, where the solver looks one street ahead and a
neural network says what each hand is worth from there on. The prototype is the first piece: a
**heads-up river value network**, trained on river spots that pie solves exactly, and the tools
to make that data. If it is accurate, the turn network (which needs it) comes next.

Scope: heads-up, chip EV, postflop. Multiway, ICM and preflop are out of scope.

## What the network learns

Input, for one river spot:

- the board (5 cards);
- the pot and the stacks behind, as a stack-to-pot ratio;
- both players' ranges: a weight for each of the 1,326 hands (0 for hands the board blocks);
- the bet sizes offered (fixed for the prototype: one tree, e.g. 33%, 75%, 150% and all-in; one
  raise size).

Output: the value of every hand of each player in the solved spot (2 x 1,326 numbers, in units
of the pot). Hands the board blocks are masked out of the loss. The two players' values are
corrected so that they add up to the pot, as DeepStack does.

## Phases

### 1. An exact river solver in theta-core (1 to 2 days of work)

pie's Monte Carlo engine solves a river spot with every hand exact in about 5 s (20 million
samples), which is fine for study and too slow for millions of training spots (a million would
take about two months on an 11-core Mac). A river spot is small enough to solve exactly with
counterfactual regret minimisation over all 1,326 hands at once:

- a small bet tree (sizes as above, the caps of the cash games optional);
- showdown values in O(n log n) per node by sorting hands by strength (hand evaluator in
  theta-core already), with card removal;
- CFR+ or discounted CFR, a few hundred iterations, stopped at a target exploitability
  (e.g. 0.1% of the pot), which a best-response pass measures.

Expected: tens of milliseconds per spot. Checked against pie's own Monte Carlo river solves with
every hand exact on 50 spots (same strategies and values within sampling noise), and by
exploitability.

Command: `pie river-solve --board .. --ranges .. --pot .. --stack ..`, and an operation for the API.

### 2. The data generator (1 day of work, then hours to days of computing)

`pie-gen river`: random spots written to binary shards (float16), with a manifest.

- Boards: uniformly random.
- Pot and stacks: stack-to-pot ratio drawn between 0 and about 20, more of the small ones.
- Ranges: realistic and varied. DeepStack's method splits the hands, sorted by strength on the
  board, recursively at random points and gives each part a random share; mixed with ranges that
  come out of pie's own solved lines (preflop solves, flop and turn solves), with noise.

Size: about 21 KB a spot (2 ranges in, 2 value vectors out, float16), so a million spots are
about 21 GB, kept in `~/pie/data`. At tens of milliseconds a spot on 11 cores, a million spots take
hours to a day or so on this Mac; more is cheap in the cloud (spot instances, tens of dollars).

### 3. Training (1 to 2 days of work, hours of computing)

A plain network (several fully connected layers, a few million weights), in PyTorch, run with
`snake` and installed with `snakeip`, on the Mac's GPU (MPS) or a rented one.

- Hands can be ordered by strength on the board to help the network; the board itself is encoded
  as 52 one-hot cards.
- Huber loss on the values, the zero-sum correction in the network.
- Split: 90% training, 5% validation, 5% test, by board, so test boards are unseen.

Target: on unseen spots, a mean error of about 1% of the pot or less per hand. How good is good
enough is measured in step 4, not guessed.

### 4. Evaluation (1 day)

On a few hundred test spots, the network's values against the exact solver's, and the part that
matters: the turn solved with the network at the river (one turn street exact, the river from the
network) against the turn solved to the end by pie. The difference in each player's EV, and the
exploitability of the strategy, say whether the network is usable.

### 5. Afterwards, if it works

- A turn network, trained on turn spots solved with the river network at their end (the same
  generator one street up); then a flop network.
- Depth-limited solving in pie: flop and turn solves that stop at the next street and ask the
  network, in seconds instead of minutes, from the Lab viewer.
- Other bet trees: either one network per tree, or the sizes as an input.
- Multiway: research territory; little public work exists.

## What it costs

| Phase | My work | Computing |
|---|---|---|
| 1. Exact river solver | 1 to 2 days | none |
| 2. Data generator | 1 day | hours to a day for 1 million spots on this Mac |
| 3. Training | 1 to 2 days | hours (Mac GPU) or about $10 to $50 rented |
| 4. Evaluation | 1 day | minutes |

Storage: about 21 GB per million spots. Memory: small (river spots need megabytes).

## Risks

- Range generation: a network is only as good as the ranges it was trained on; ranges far from
  real play give confident wrong answers. Mixing in ranges from pie's own solves is the guard.
- Exactness of the targets: the exact solver must be stopped at a low exploitability, or the
  network learns the solver's noise.
- One bet tree per network for the prototype: a different tree needs new data.
