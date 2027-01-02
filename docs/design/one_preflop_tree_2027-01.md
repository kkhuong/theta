# One tree for the two preflop solvers

Design for F5 of the foundation plan, 2 January 2027; steps 1 to 3 are built. Read at main 4f23995fb.

**In short.** The exact solver (`nash.rs`) and Monte Carlo (`mc.rs`) already grow the same tree from the same rules. Each has its own type for it, its own builder, and everybody who reads a
tree is written for both. It becomes one generic type with one walk; what a solver learns at a decision stays its own. No answer moves, and dealing should be as fast (section 3 says what is to be measured). One
question is for the coordinator: whether the exact solver stops counting forced actions as nodes (section 5).

## 1. What there is

Measured on 11 trees (2 to 9 players, push/fold and raises, 2 or 3 in a pot): without the nodes at which a player has a single action, the exact tree has **the same nodes, with the same paths,
in the same order** as Monte Carlo's. For example 6 players 30bb, 3 in a pot: 1,262 nodes, 61 of them forced, against 1,201.

| | Exact | Monte Carlo | Why it differs |
|---|---|---|---|
| Actions from the node above, path from the start | `edge`, `path` | the same | |
| The node above | kept | looked for: `parents()` runs over the whole tree, in `line_to`, `prune_action` and others | history |
| Who acts, children | kept | kept | |
| Street of a decision | not kept, always 0 | kept | it has no play after the flop |
| A forced action | a node of its own | joins the edge | history (HRC's two engines) |
| A free check | `rest_first` | `fold_despite_check`, `check_continues` | two questions to the same children. Monte Carlo's are stored, not worked out: after pruning HRC keeps the old answer |
| Players of an end | who is in, or who put chips in | who is in, and their order by chips | each needs its own |
| Street of an end | known | not known in a file of HRC's | the file |
| Equities at an end | by player, for the 13 orders in which three players can finish | by result, for 9: each player against the best before | **real**: they count other results; the values already come from one place, `EndSet` |
| What is learnt at a decision | strategy, regrets, last EVs, the read, the folded players' shares; 169 classes | one store of atomic cells in HRC's layouts, by bucket | **real**: threads share it, files hold it |
| What is learnt at an end | reach, tables of outcomes, three-way weights | nothing | **real** |
| Nodelock | a flag for each action | frequencies for each action and bucket | F1 |
| Most nodes | 200,000 | 2,000,000 | real, a setting |

The same walk over the rules is written four times: `nash.rs: build`, `mc.rs: build`, `mc/memory.rs: walk` (bytes before building) and `tree/preview.rs: preview`. A given tree (a file's) is read by
two more: `Source::Given` and `build_given`. The checks of stacks and blinds stand in several of them, with other words. Four traits exist to hide the two types: `SpotTree`, `ExportTree`, `RangeTree`, `Shape`.

## 2. What it becomes

A new file, `tree/hand.rs`:

    pub struct HandTree<D, E> { nodes: Vec<Node<D, E>> }          // pre-order, 0 is the root
    pub struct Node<D, E> { parent: Option<(usize, usize)>, edge: Vec<Action>, path: Vec<Action>, kind: NodeKind<D, E> }
    pub enum NodeKind<D, E> { Decision(Turn<D>), End(Finish<E>) }
    pub struct Turn<D> { actor: usize, street: usize, children: Vec<usize>, own: D }
    pub struct Finish<E> { players: Vec<usize>, street: Option<u8>, own: E }

Each solver names its own by aliases (`mc::{Tree, Node, Decision, End}`, `nash::{...}`), and what it keeps there is `own` (`Learning` and `Results`, `Play` and `Showdown`).

- `D` and `E` are the solver's: today's `Decision` and `End` without the fields above. Nothing inside them changes, so the nodelock (F1) and this do not meet.
- **One walk**, `grow(from, &Growth, &mut impl Grower)`: `Growth` has the rules, the most players in a pot, the most nodes and `Forced::{OwnNode, JoinsTheEdge}`. A `Grower` is told of each decision and
  end. Four growers: the two solvers, the count of bytes, the preview. A given tree is a second source of the same walk.
- **One set of questions**, on `HandTree`: the node above, the line to a node, a decision or an action by name, lines as text. `Shape` goes; `SpotTree` and `ExportTree` keep only what asks a strategy. The viewer of a
  file (`viewed.rs`) has nodes that may be missing, so it stays a reader of its own.
- **One set of edits**: take out, put in, renumber (`emit`, `link`). Only Monte Carlo uses them now.

Why not one trait over two types: that is what there is now, four times. Why not one type for everything learnt: the exact solver would pay for atomic cells, and Monte Carlo for tables it never fills.

## 3. What it costs Monte Carlo

- **Speed.** A deal over the whole tree does not read these nodes: `WalkIndex` packs the tree at the start of every sampling call, and the GPU has its own copy. **Deals to one branch do** (`mc/branch.rs: walk_line`, `walk_all`, `walk_one`: the rare
  spots), and so does a tree too large for the packed form. Everything a deal reads there stays in the node, so little is expected, but it is measured.
- **Memory.** A node has 304 bytes, and the node above it 16 to 24 more: 0.3 to 0.5 of 45 MB for 8 players with play after the flop (19,683 nodes, 169 buckets; less with more buckets). Nothing is packed
  to save them (the owner, 2 January: plain code first). The answer's memory figures count them, so those move.
- Later, not here: the paths are 4.7 of those 45 MB and could be worked out from the node above. They are read as slices in many places.
- Checked by: deals a second over the whole tree for two players and for 8 with play after the flop, deals a second to one branch, seconds of an exact solve, release build, before and after, several runs each. Up to 5 % slower in all, against main 7aa2eca5d, is accepted for plainer code (the owner, 2 January). Before, one thread, deals a second: 2 players 3.01
  million over the whole tree and 2.95 million to one decision, 6 players 0.42 and 1.85 million, 8 players played on 0.195 and 0.42 million. After steps 1 to 3 (and the stop rule), the fastest of twelve runs each: 1.5 % slower in all, from 1.0 % faster to 4.1 % slower in the
  eight cases, and the same answers; the stop rule alone is 1.2 % of it.

## 4. Commits, each with the same answers to the bit

1. Tests first: the counted bytes are the built ones; the two trees of the same hand are the same but for forced actions; it fails if one builder changes alone.
2. `HandTree` and its questions; Monte Carlo on it.
3. The exact solver on it. Its `players` at a decision goes into `D`; those of an end are in `Finish`, for both.
4. The one walk; the four builders go, then the two readers of a given tree. One check of stacks and blinds.
5. The readers: `Shape` goes, `SpotTree` and `ExportTree` shrink.
6. The edits.

F4 owns what the walk asks: `children`, `settle`, `follow`, `check_down` in `nash.rs`. 1 to 3 do not touch them and can go beside F4; 4 waits for it. F1's step 2 (one trait for the preflop nodelocks) is easier after 3.

**What could go wrong without an error:** another order of nodes (files and node numbers would point elsewhere: the test of 1, the goldens of files); a flag of the free check worked out again where HRC keeps the old one (`prune_action`'s
tests); a wrong node above after an edit (to add: a check of every node above, after every edit, in tests); the count of bytes before building apart from the built tree (to add: a test
that they are the same to the byte; the code promises it, and no test that compares them was found).

**What moves:** no number of a solve. The words of one refusal where two existed for the same fault. The memory figures, by the bytes of section 3.

## 5. For the coordinator: forced actions

With `Forced::OwnNode` the exact solver keeps its extra nodes and nothing moves. Better is `JoinsTheEdge` for both: one shape, no rows for decisions nobody has, and smaller trees (9 players 15bb, two in a pot: 415 nodes, not 745). But the node
numbers of exact solves move, in answers and in files, and perhaps the last bits. So it is a commit of its own, after the six, and **before the file format is frozen (F7)**, or never.
Recommended: yes, if a trial shows the same strategies to the last bits or nearly.
