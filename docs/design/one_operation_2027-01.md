# One description per operation (F10, January 2027)

An operation is what the app, `theta` and an agent can ask for: `postflop_solve`, `range`, 108 of them. Nothing here is coded yet. Main: 3b8df087f.

## What stands today

What is true of an operation is written where it is used, by its name:

| Fact | Where | Entries |
|---|---|---|
| name, description, arguments | `operations()` in `lib.rs` and 8 more files of theta-api | 108 |
| what runs it | `call_op`'s match in `lib.rs`, and the tables and matches of its tail in 7 files | 108 |
| files it writes | `door/files.rs` `FILES` | 23 |
| files it names at all | theta-server `files.rs` `PATH_KEYS` and `kind`: guessed by the argument's key, two operations excepted by name | 13 keys |
| arguments of another operation inside its own | `door.rs` `INSIDE` | 9 |
| the solve cache answers it; where its spot and stop rule stand | `cache.rs` `OPERATIONS`, `WRITES`, `grain_of`; `cache/rules.rs` three times; theta-study `inputs.rs` `SPOTS` | 5, 5 times |
| it solves: measure this machine first; a measurement in the background waits | `tune.rs` `SOLVES` and `MORE` | 11 + 15 |
| takes Fast / Default | theta-study `mode.rs` | 2 |
| names player models, and where | theta-study `models/mod.rs` `inline` | 3 |

Two faults of it, found while reading:

- **A list forgets.** `postflop_turn_cards` stops a background measurement, `postflop_river_cards` does not. `postflop_why`, which solves a private copy of the spot for a
  hardly played action, is in neither list. Nothing notices: the measurement is only wrong.
- **The table is built again for every question.** `operations()` writes half a megabyte of schemas each time: 10 ms (release build without LTO, this 4-core machine). `POST /api/<operation>`, a job and an
  MCP call each do it only to ask whether the name exists.

No argument that names a file is missed by the guess today: I read every one that says file, folder or path in its name or description. The next one under a new key would
be, and a server kept to one folder would open it anywhere. That is the fact that must not be guessed.

## What it becomes

Two kinds of facts, each at its one place.

**Of one argument: in its schema, beside it.** The schema already says ranges of numbers and `x-prizes`, and `door` walks it. It gets `x-file`:

```rust
"save": file(Writes::Save, "Save the solve here (.theta)"),   // {"type": "string", "x-file": "save", "description": ..}
"path": file(Reads, "A saved solve"),                         // also: Folder, Export, ReadsIfJson (a pack: a built-in name or a .json file)
```

The door's `FILES` and the server's `PATH_KEYS` go: both walk the schema, nested objects, lists and `INSIDE` included. An argument whose text says file, folder or path and has
no mark fails a test, unless it is on that test's list with a reason (`line` is "a Pio path").

**Of the whole operation: in its descriptor.**

```rust
pub struct Operation {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    run: fn(&Value) -> Result<Output, Error>,
    /// Whether it solves, and so waits for the measuring of this machine.
    solving: Solving,                  // No | HoldsOffMeasuring | MeasuresFirst
    /// How the solve cache keeps its answers. None: it does not.
    cached: Option<Cached>,            // where its spot is (Itself | In("spot")), what it must not write, whether it keeps the tree
    /// Arguments of another operation inside its own.
    holds: &'static [(&'static str, &'static str)],
    takes_mode: bool,
    /// Where player models are named in its arguments.
    models: Option<ModelsAt>,
}

Operation::new("postflop_river_cards", "Every river card ...", schema(), run).solving(HoldsOffMeasuring)
```

`new` takes what every operation has; the rest is No or None until said. `solving` has no silent default for one that takes `threads`, `device` or `max_iterations`: a test asks for it in words (`.solving(No)`).

- `operations()` gives `&'static [Operation]`, built once. `operation(name)` finds one.
- `call_op`'s match and its tail go: `operation(name)?.run`.
- theta-study is below theta-api and cannot see the table. It loses its lists: `inputs`, `mode` and `models` get the fact as an argument (`SpotAt`, `ModelsAt`), not the name.
- `door`, `cache`, `tune`, the server and MCP read the descriptor.

**Adding an operation** is then one function and one `Operation::new` beside it, in the file of its subject. The list in `lib.rs` names the files, not the operations.

Stays by name, because it is about that one operation: `cache.rs`'s key of a preflop hand, `live`'s routes, the command line's own commands (they are words for people, and have tests of their own).

## How it is held

1. A test walks every descriptor: one name once, a schema that is an object, the file marks, `holds` and `cached` that point at arguments there are.
2. `check-repeats.sh` counts operation names in quotes in theta-api's and theta-study's `src`, outside `Operation::new` and calls. The count only falls.
3. While a list moves, old and new stand side by side in one test that says they are equal. Then the old one goes. The two faults above are mended in a commit of their own.

## Commits, and the other branches

Of the recent branches 17 change theta-api or this golden (the slow flop too); 11 change `lib.rs` itself and 13 `ops_json.txt`.

1. **Done (63a127b81). The golden, alone, and into main first.** `ops_json.txt` (one line, 520,000 characters) becomes `tests/golden/ops/<name>.json`, one file an operation, indented, and `ops_json` checks that the
   command prints what the files say. No Rust in `src` changes. A branch that changed the old file gets one conflict, for the last time: delete it, `GOLDEN_UPDATE=1`.
2. **Done.** The table built once, with today's fields. Every caller that only asks for a name uses `operation(name)`. Measured in the shipped build: the smallest request 6.9 ms before, 1.0 ms after. The two forgotten entries of `MORE` are mended before it.
3. `run` into the descriptor, file by file; `call_op` asks the descriptors first and its match last. A branch that still adds to the match works.
4. `x-file`, the door's and the server's lists. The one commit for two readers: it decides what a confined server opens.
5. `solving`, `holds`, `cached`, `takes_mode`, `models`: a commit each, the equal-lists test in each.
6. What is left of the match and of `operations()` in `lib.rs` moves to the files of its subjects, when the big landings are through. That is the one that conflicts with everybody; it only moves.

2 to 5 leave `lib.rs`'s long list where it is, so they merge with the open branches.

**What may move:** no number and no answer. In `ops/`, `docs/operations.md` and the app's types only the `x-file` marks. The cache's keys stay (they take in defaults, not marks): step 5 has a test on recorded keys.
**Speed:** a request 6 ms shorter, a solve the same.

## Decided (the coordinator, 2 January)

1. `x-file` stands in the schema, with the test that refuses an unmarked file argument.
2. `/api/live/..` keeps its guess by key for now. **Not to be forgotten:** F15 (one solver) makes a live session an open solve like the others; its calls get a schema then, and the guess goes.
3. The golden split lands at once and alone, from theta-landing-0102j. The two faults are mended in the first code commit after it.
