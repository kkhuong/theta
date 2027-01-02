# One fact in one place in the app (F6, box B58)

Design, approved 2027-01-02; done so far: commit 3 for Postflop and 3-way. What a page shows, what it keeps and what it sends are one value; the page, the top bar and the list say the same of a solve.

## Where a fact stands today

| Fact | Places |
|---|---|
| The spot of the Postflop page | the form, `postflop.form` (also written by My hands, Practice and Auto sizes), `solvedSpot`, `solvedArgs`, the job's question on the server |
| How a form becomes a question, and back | by a table for some fields (`advancedmodel.js`: `sendSettings`, `readSettings`); by hand for the others: `argsNow`, two `requestOf`, `spotOf`, `argsOf`; back: `solveSpotFields`, `requestFields`, `formFromArgs`, `formFromSpotFile`, `setBetFrom` |
| The state of a solve | `job`, `watched`, `left`, `solving`, `setBusy` in `postflop.js` and `multiway.js`; `state` and `emit` in `solve.js` |

The table is the good half: every field goes into it. No second table, and no description of a spot of the app's own.

## Words

- **Question**: the arguments of an operation (`types/operations.d.ts`). Once the engine has its one description of a spot (F3, `SpotCall`), this is it.
- **Typed spot**: what a person has typed so far, perhaps unfinished. Not the engine's `Spot`, which is complete.
- **Blank**: the field is absent, and the server takes its default. Never a number in its place.
- **Refused text**: stays in its field, marked, and is no part of the typed spot; while there is one, nothing is sent (`refusals.js`). The one exception to "shown = kept = sent".

## Types

```ts
type Question<Op> = Arguments[Op];
interface TypedSpot<Op> { op: Op; question: Partial<Question<Op>>; unit: 'bb' | 'chips' }   // amounts in the question's chips; the unit only shows them
interface Field<Op> { arg: string; label: string; show(spot: TypedSpot<Op>): string; take(text: string, spot: TypedSpot<Op>): void }
type Solve =
  | { state: 'none' } | { state: 'done' }
  | { state: 'asked' | 'running' | 'stopping' | 'silent'; about: { doing: string; started: number; question? }; report: Progress | null }
  | { state: 'failed' | 'lost'; problem: Problem };
interface KeptPage<Op> { form: number; spot: TypedSpot<Op>; solve?: { id: number | string } | { handle: string } | { file: string }; line?: string }
```

A solve that fails without a reason, or a progress beside nothing at work, cannot be written. (The number of the page's own solve is kept beside the state, in the page's record: work on
the open spot has none that anybody needs.)

## Modules

| Module | Does | Takes the place of |
|---|---|---|
| `typedspot.js` | `read(op, raw)` gives the typed spot, the names it does not know and those it renamed: the only way in (kept page, file, settings, Show, another page). `ready(spot)` gives the question, or the Problem with its field: the only way out. `same(a, b)`: the server's `spot_fingerprint` | the functions by hand above, the pages' merging |
| `solvestate.js` | one `Solve` for a page: begin, follow, stop, let go, leave, and who listens. Over `follower.js` | the third row above, `formandsolve.js` |
| `keptpage.js` | one record for a page and tab. Old keys are read once, then removed | `*.form`, `solvedSpot`, `solvedArgs`, `solvedInfo`, `asked.forms`, `*.job`, `multiway.last`, `preflop.current` |

The top bar and the list stay drawn from the server's list (`GET /api/jobs`), the page's own line from its `Solve`.

Callers: `postflop`, `multiway`, `preflop` (with `spotform`, `treeform`, `tourneyform`, `cash`), `simstourney`, `autosizing`, `myhands`, `practice`, `importer`, `files`, `library`, `running`, `home`, `icm`, `simsstore`.

**From the engine:** the question of an open spot, named `spot` (`SpotCall`) as `postflop_load` says it today. Not in each answer of `postflop_node`, which is asked at every click, but where a handle is given: the solve's answer, `postflop_load`, `postflop_resolve`, for two to four players. For a handle found again the page asks `postflop_spot` once; without a
handle that lists the open spots, in place of `postflop_close` with "". What nobody typed is absent in `spot`; what Theta took for it stands beside it under `inputs`, to
show and not to keep. (Settled with F3, 2027-01-02.)

## The parts of the Postflop page

`postflopPage` was one function of 1,780 lines with about a hundred inner functions over shared variables. Since commit 5a the parts share one object, `onScreen`: the open spot (its handle, line, decision, answer and view). What one does for another stands in what it
returns (`pageParts`), the rest it keeps to itself. Where a part still sets a value of another (`pageParts.nodelocks.lockCompare = null`), 5b makes it a thing the other does.

| Part | Shows or does |
|---|---|
| `postflop.js` | puts the parts on the page; keys; leaving. Some 130 lines |
| `postflop/setup.js` | the spot form: board, ranges, sizes, accuracy, the memory line |
| `postflop/solving.js` | Solve, Solve further, Exact; the nodelocks of the spot before put back; the accuracy line |
| `postflop/decision.js` | the line, the actions, the grid and the hands of one decision |
| `postflop/bestresponse.js` | best response and WHY over the grid |
| `postflop/values.js` | EV, equity and EQR of the two players |
| `postflop/ladder.js` | the exploit ladder |
| `postflop/nodelocks.js` | nodelocks, trust the read, player models |
| `postflop/side.js` | the pane on the right: game value, both ranges; the trainer |
| `postflop/sims.js` | the Sims screen and the flop reports |
| `postflop/files.js` | open, save, autosave |
| `postflop/common.js` | the memory a tree needs, and what else more than one part uses |

3-way and 4-way use the same parts where they show the same thing (commit 6).

## Commits

Each has its test first and is green alone.

1. The test "shown = kept = sent": every field typed, kept, loaded again, read from a file, shown by Show. Its list of failures may only get shorter.
   Done for the settings in the tables of Postflop and 3-way (`tests/shown_kept_sent.mjs`, 228 values, none fails); Preflop's wait for the seat names, the fields that are
   read and written by hand come in as they move into a table.
2. `treeform.js`: a name the schema lacks is said, an old one renamed in one table. (A field showed 2.3bb while 3bb was sent.)
3. `solvestate.js` under Postflop, 3-way and Preflop, a commit each. Test: in every state the page, the top bar and the list agree (smoke page `solve-states`).
   Postflop and 3-way are done. Preflop waits for the seat names; a fault known today ends there: its page asks twice a second from another page too, as it is the page that
   begins the sampling once the tree is built. "Solve on from here" and "Try a size" (`fromhere.js`, `othersizes.js`) still follow a job of their own beside the page's state:
   they go through `solve.during` once the branches that change them are on main.
4. Preflop's three forms as typed spots. The tournament set-up keeps its entries, prize pool and field beside the question: they are no part of it.
5. Postflop: 5a the parts above, moved and nothing else (done); then 5b its fields into the table. The three other writers hand over a
   question.
6. 3-way and 4-way the same, on the one solve command (F2; boxes A28, B35, B36).
7. `keptpage.js`.
8. ICM, Equity, Bubble, Auto sizes, Practice.

1 to 3 start when the running solves and the seat names are on main. 4 to 6 wait for `SpotCall`, or the fields move twice.

## What could go wrong without an error

| What | The test that notices |
|---|---|
| A blank is sent as a number | untouched forms send exactly today's arguments, recorded before commit 4 |
| An amount is turned twice between bb and chips | big blind 1, 100 and 0.5 |
| An old kept form or file loses a field | forms and files of today, kept as test data |
| A solve counts as another | the fingerprint of every recorded question, before and after |
| The look changes | screenshots before and after commits 3 to 7 |

## Decided

- A name nobody knows: in an old kept form it is said once and dropped; in a file it is said, and the file stays as it is.
- The question of an open spot has an operation of its own, `postflop_spot`: no second way to ask the same.
- No look of the app changes.
