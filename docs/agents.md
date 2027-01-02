# Using theta from an agent or another program

theta is an open-source poker solver. Preflop comes from a port of HoldemResources Calculator (HRC) 4.1.0:
ranges and equities, ICM, hand evaluation, Nash solving (push/fold, raise/call trees, Monte Carlo
with postflop play), saved hands (`.hrcz`) and hand histories. 2-way postflop is solved exactly with a Pio-style
DCFR engine (`postflop_*` operations, and `upi` for any PioSOLVER command). This guide is for AI agents (Claude
and others) and for programs that call it: how to connect, the conventions every operation shares,
and worked calls. The argument list of every operation is in [operations.md](operations.md), which
is generated from the code.

Every feature is one **operation**: JSON arguments in, one JSON object out. All front ends forward
to the same function (`theta_api::call`), so an operation gives the same result whichever way you call
it.

To answer a player's questions, start from the skill [skills/theta](../skills/theta/SKILL.md) (`scripts/install-skill.sh`): which operation for which
question, what to ask first and how to read the answer. This guide is the reference behind it.

| Front end | Use it when | Start |
|---|---|---|
| **MCP server** | You are an MCP client: Claude Code, Claude Desktop, any agent framework with MCP | `theta-website mcp --root DIR` |
| **Command line** | You can run shell commands, or you are a script | `theta --json call <operation> '<json>'` |
| **HTTP API** | You need progress, cancelling, background jobs or a hand kept in memory between calls; or you are not on the same machine | `theta-website http` |

| | MCP | CLI | HTTP |
|---|---|---|---|
| Every operation | yes | yes | yes |
| Several calls at once | yes (each tool call on its own thread) | one process per call | yes |
| Progress and cancel of a long solve | no: the call returns when it is done | no | yes: `/api/jobs` |
| Hand kept in memory between calls | no | no | yes: `/api/live` |
| Confined to one directory | yes (`--root`, default `~/theta`) | no | yes (`--root`, default `~/theta`) |

## 1. Build and check

    cargo build --release        # target/release/theta and target/release/theta-website
    target/release/theta --json call eval '{"cards":"AsKsQsJsTs2c3d"}'
    # {"strength":7462}
    target/release/theta --json call badugi_hand '{"cards":"As2h3d4c"}'
    # {"name":"pat A234", ...}   ranking only; not a solver

The preflop engine needs its data files (`3wh.dat`, `2wh.dat`, `abstractions/`, ..), which ship in
`crates/theta-preflop/data/` (the seven-card table is generated at build time). The binaries look for them in `crates/theta-preflop/data/` of the checkout they were built in. If you
move the binaries, or the error says `3wh.dat not found (looked in ..)`, set
`THETA_DATA_DIR=/path/to/data`. (A checkout that was moved or renamed after building has the old
path compiled in: `cargo clean -p theta-preflop --release && cargo build --release` fixes it.)

## 2. MCP server

`theta-website mcp` speaks MCP over stdin and stdout (JSON-RPC 2.0, one message per line; protocol
revisions 2024-11-05 to 2025-11-25). Each operation is a tool with the same name, description and
input schema. Use the absolute path of the binary.

**Claude Code**

    claude mcp add theta -- /path/to/theta/target/release/theta-website mcp --root ~/theta

or in a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "theta": {
      "command": "/path/to/theta/target/release/theta-website",
      "args": ["mcp", "--root", "/Users/me/theta"],
      "env": { "THETA_DATA_DIR": "/path/to/theta/crates/theta-preflop/data" }
    }
  }
}
```

**Claude Desktop** and other clients take the same `command`, `args` and `env` in their MCP server
configuration (for Claude Desktop, `claude_desktop_config.json` under `mcpServers`).

What to know about the tools:

- A successful call returns the result as JSON text in `content[0].text` and as an object in
  `structuredContent`.
- Refused arguments come back as a tool result with `isError: true` and the reason as text, for
  example `invalid arguments: missing field \`payouts\``. Read it, fix the call, try again.
- Files (`path`, `save`, `output`, `file`, ..) must be inside the root directory. Relative paths are
  taken from the root: `"save": "spot.hrcz"` writes `~/theta/spot.hrcz`. A path outside is refused.
- There is no progress or cancel over MCP. A Monte Carlo solve without `iterations` (it deals until the hand has settled, for a big table many minutes) or with
  millions of them, a deep
  FGS or a large postflop tree can run for minutes, and the call returns only when it is done. Keep
  `iterations` modest, use `estimate_only` first for big trees, or use the HTTP API's jobs.

## 3. Command line

    theta --json call <operation> '<arguments as JSON>'
    theta --json call nash @args.json          # arguments from a file
    theta ops nash                             # one operation's arguments, a line each
    theta ops nash.equity                      # one argument in full, as deep as it goes (nash.equity.bounty)
    theta ops --json                           # every operation with its JSON Schema (hundreds of KB)
    theta ops --markdown                       # the reference, as in operations.md

- `--json` prints one JSON object on stdout (it can go before or after the subcommand). Without it you
  get the text form people read.
- On an error the exit code is 1 and stderr has `{"error": ".."}` (with `--json`) or `error: ..`.
- The CLI is not confined: paths are ordinary paths, relative to the current directory.
- There are shorter commands for people (`theta nash --stacks 1500,1200,490 --blinds 100,50,0 --icm 50,30,20`,
  `theta equity "TT+" "22+"`, ..; `theta --help`, README "CLI"). They are front ends to the same
  operations. Agents should use `theta --json call`, whose arguments are exactly those of
  [operations.md](operations.md).

## 4. HTTP API

    theta-website http                          # http://127.0.0.1:8787/, files in ~/theta
    theta-website http --addr 127.0.0.1:0 --root DIR   # any free port (printed), another root

| Request | Answer |
|---|---|
| `GET /api/operations` | `{"operations": [{name, description, input_schema}, ..]}` |
| `GET /api/operations/<name>`, `GET /api/operations/<name>.<argument>` | one operation or one argument: `{"result": {name, schema}, "text": ".."}`, as `theta ops <name>` |
| `POST /api/<operation>` with the arguments | 200 `{"result": {..}, "text": ".."}`; 400 refused arguments, 404 unknown operation, 500 a bug; all with `{"error": ".."}`, and beside it, where theta knows them, `code`, `plain`, `fix` and `field` ([server-and-gui.md](reference/server-and-gui.md#what-an-error-says)) |
| `POST /api/jobs/<operation>` | 202 `{"job": n}` at once; the operation runs in the background |
| `GET /api/jobs` | what runs or waits: `{"jobs": [..]}`, newest first, each `kind` (`job`, `live`, `report`), `id`, `operation`, `about` (what it works on in a few words, or null), `amounts` (`pot`, `least_behind`, `most_behind`, `big_blind` of a postflop spot, in its chips, or null), `state` (`waiting`, `running`, `idle`, `done`, `failed`), `stopping`, `started` (ms since 1970), `progress` and `caller_waits` (a plain `POST /api/<operation>`: it ends by itself when its caller goes away) |
| `GET /api/jobs/<n>/arguments`, `GET /api/live/<id>/arguments` | `{"operation", "arguments"}`: what it was asked |
| `GET /api/jobs/<n>` | `state` (`running`, `done`, `failed`), `stopping` (it was told to stop and has not yet), `progress`, and when it is over `result` and `text` (or `error`, with `code`, `plain`, `fix`, `field`) |
| `POST /api/jobs/<n>/cancel` | stops it; a Monte Carlo or enumerated run ends as `done` with what it has and `"cancelled": true` |
| `DELETE /api/jobs/<n>` | forgets a finished job |
| `POST /api/live` ... | a hand kept in memory: change it, run more, look at it without solving again. See README, "Server and GUI" |
| `GET /api/server` | version, memory |

```sh
curl -s http://127.0.0.1:8787/api/icm -d '{"stacks":[5000,3000,2000],"payouts":[50,30,20]}'
# {"result":{"equities":[38.392857142857146,32.75,28.857142857142854]},"text":"..."}
```

A long solve as a job:

```sh
curl -s http://127.0.0.1:8787/api/jobs/nash -d '{"stacks":[1500,1200,490],"big_blind":100,"small_blind":50, "ante": 0,
  "engine":"monte_carlo","iterations":5000000,"save":"spot.hrcz","nodes":{"depth":0}}'
# {"job":1274893011001}       (no other run of the server gives this number)
curl -s http://127.0.0.1:8787/api/jobs/1274893011001     # poll: progress.fraction, progress.time_left_ms, ..
```

The server has no authentication and reads and writes the files of the user who started it. It
listens on localhost; requests must be addressed to localhost (the `Host` header), and changes from
browser pages of other sites are refused. Do not bind it to another address unless everyone who can
reach the port may do that (`--allow-host`, README).

## 5. Conventions

- **Read `quality` before you use a number.** Every answer with a strategy or an EV says how good it is: `quality.verdict` is `good`, `rough`, `not_converged` or `not_measured`,
  `quality.about_equal_ev` the EV gap below which two actions are about equal, `quality.to_do` what helps. The text has the same as a line, first when it is not good. Each decision has its own.
  All of it: [reference/quality.md](reference/quality.md).

**Amounts are in chips**: stacks, blinds, ante, bet sizes, chip EV results. Under ICM, FGS and
bounty models, `ev` and `start_equity` are in the unit of the payouts (prizes 50/30/20 give EVs that
add up to 100). `display` converts to HRC's display units (big blinds, percent).

**Seats.** `stacks` lists the players in action order, ending with the blinds: `[.., CO, BTN, SB, BB]`;
heads-up `[SB, BB]`. Results name them in `seats` (`["BTN", "SB", "BB"]`; U9 U8 U7 LJ HJ CO before them) and give `ev` and `start_equity` in the same order. Older names (UTG, UTG+1, BU) are still taken. Stacks are before posting.

**Ranges** use HRC notation: `"22+, A2s+, KTo+"`, ranges `"K8o-K2o"`, weights `"76s:0.5"` (played half
the time). `""` is no hands. `range` with `fill` makes a top-X% range: `{"range": "", "fill": 0.15}`.

**Hand classes.** Per-hand arrays (`detail: ["evs"]`, `full`) have 169 entries, the cells of a
13x13 grid with ranks 2 = 0 .. A = 12: a pair at `14*rank`, a suited hand at `13*high + low`, an
offsuit hand at `13*low + high`. So 22 is 0, 32o is 1, 32s is 13, AKs is 167, AA is 168.

**Cards and boards**: rank then suit, no spaces: `"AsKd"`, board `"As9c7h"`.

**Actions** are labelled as in HRC: `F` fold, `X` check, `C<chips>` call (the chips added),
`R<chips>` bet or raise *to* that total for the street (`R1200` when it is all-in). The labels
depend on the stacks and sizings, so read them from a result before you refer to them.

**Decisions** are named by the actions that lead to them, as in a result's `path`: `"[]"` (or `""`)
is the first decision, `"[R1200, C1150]"` the one after a raise and a call. Arguments take the path
with or without brackets, or the decision's position (0 = first). Labels must match exactly:
`"R1200, C"` does not find `"R1200, C1150"`.

**Results.** `nash` and `load` return `seats`, `start_equity`, `ev`, `exploitability` (enumerated
engine) or `memory` (Monte Carlo), and `nodes`: one entry per decision, each with `path`, `seat` and
`actions` (`action`, `frequency` over all hands, `range` in HRC notation).

**Files.** `.hrcz` is a solved Monte Carlo hand (HRC opens it, and so does `load`), `.hrcv` HRC's
viewer save. Through the servers paths are inside the root and relative to it.

**Estimate first.** Before a solve that may be heavy (a flop `postflop_solve`, a Monte Carlo `nash`), call it
with `estimate_only: true` and tell the user the memory and time (`estimate`) before running it. Solves refuse a
tree above the memory limit; run long ones as HTTP jobs to watch progress and cancel.

**Solve cache.** `nash`, `postflop_solve`, `postflop_solve_multiway` and `postflop_report` answer a repeated
question from disk (`"cached": true`, with `cache.solve_seconds` the original time and, for Monte Carlo,
`cache.provenance` {seed, deals, threads, repeatable}). Monte Carlo: the seed is part of the question, so ask with
another `seed` (or `cache: false`) for an independent sample, and always when timing or comparing runs. A cached
`postflop_solve` is reopened as a session under a handle as usual. Files named in the arguments count by their
content: an edited file is solved again. Details: USAGE.md, "Solve cache".

**Speed settings.** theta measures its speed-only settings (threads per part, batch sizes, CPU or GPU) once per
machine and theta version and saves them (`tune`; USAGE.md §15, "Auto-tuning"). The first solve on a new machine
first runs a ~15 s measurement (about a minute with a GPU) (a progress event `{"phase": "tuning"}` on a job). Leave `threads` and `device` out (or
`auto`) to use the measured values; an explicit value always wins. `device` is `cpu`, `gpu`, `both` (the CPU and the
GPU together; on `postflop_report` a GPU worker beside the CPU worker) or `auto`; one that cannot run falls back with
the reason (`run.device_note`, a report's `run_device.why`), and `run.device` / each report row's `device` say where it
ran. `tune` with `{"show": true}` lists them. For
benchmarks, `THETA_TUNE=off` gives the built-in defaults.

**2-way postflop.** Solve with `postflop_solve` (board, `pot`, `stack`, `oop_range`, `ip_range`, `bets`), keep
the `handle` it returns, then read nodes with `postflop_node` (`line`: `"check, bet 33, call, Ah"` or a Pio path),
lock with `postflop_lock` (results compare before and after), and `postflop_close` when done (each open spot holds
its tree in memory, or on disk once the open spots pass their budget `THETA_OPEN_SOLVES_MB`: a handle stays valid and is
read back on use; USAGE.md §15). Player 0 is OOP. A hand's EV is Pio's (chips won from the pot minus chips put in after the
start of the spot); at the root the two game values add up to the pot. Anything else Pio can do: `upi`. Ranges in
Pio or HRC notation, `{"gtow": {...}}` or `{"combos": [1326]}`; 1326-number arrays are in Pio's hand order
(cards rank*4+suit, suits c d h s; `upi` `show_hand_order` lists it). Payouts: `equity` is the same JSON as
`nash`'s (chip_ev, icm, mtt_icm, fgs, satellite, bounties) with `table` for the stacks; under a tournament model
values are in payout units and each player's `gain` is reported. 3-way pots: `postflop_solve_multiway`.

    curl -s http://127.0.0.1:8787/api/postflop_solve -d '{"board":"KcQd7h4s2c","pot":100,"stack":100,"oop_range":"KK,65s","ip_range":"QQ","bets":{"river":{"bet":"100","raise":""}}}'
    curl -s http://127.0.0.1:8787/api/postflop_node -d '{"handle":"pf1","line":"bet"}'
    curl -s http://127.0.0.1:8787/api/postflop_lock -d '{"handle":"pf1","line":"","frequency":{"action":"bet","frequency":0.3}}'

(The server and MCP keep a handle between calls. The command line ends after each call and keeps none: solve with
`save`, then read with `postflop_node`'s `file`.)

**Exploits and reviews.** On an open spot: `postflop_exploit` (each hand's best response at a decision, no re-solve),
`postflop_trust` (trust the read: the villain's locks are the read; `trust` 0-1 or `sweep: true`; a job),
`postflop_why` (why hands bet: the exact split of each hand's gain over the check), `postflop_resolve` (solve further
after lock edits made with `max_iterations: 0`), `postflop_accuracy_at` (how exact the solution is at one decision, and whether it is leftovers),
`postflop_solve_on` (a turn or river solved on from one decision, the rest of the hand as it was; a job),
`postflop_other_sizes` (other bet sizes at one decision against those of the tree, the hand not solved again; a job); `postflop_lock` takes `fit` (`ev`, `scale`, `exploit`) and
`freeze_line`. Hand histories: `my_hands` (every hero decision graded against theta's solves, mistakes in bb, leaks,
stats, trend; a job; paused, with known faults). Reports: `postflop_report` (`flops`: `subset47`, `flops1755`, ...; `by_class`) and
`postflop_best_size`; tree sizes: `postflop_auto_sizing` (the best 1-2 bet and raise sizes per street and player from a rich
menu, with the EV lost, and EV / EQ / EQR and the split of actions per menu; a job). docs/USAGE.md §9 "Exploit tools", §13.

**Study patterns (theta's core use for agents).** `postflop_patterns` sweeps one spot family over a flop set and
answers "how does the play change with the board": `level: "flop"` gives texture classes (`A-high rainbow`, `low
connected`, `paired`, `monotone`, ...) with OOP's first action and IP's after a check (each bNN size's share, the
check, all bets), EV, EQ and EQR per player, and `patterns` (sentences such as "IP (after OOP checks) bets b33 62% of
the time on A-high rainbow flops"); then `level: "turn"` with a `flop_class` (turn cards by class: overcard, pairs
the top card, flush, straight, blank ...) and `level: "river"` with a `turn_class`. Read `patterns` first, then
`classes`; `next` says what to ask next. Everything is cached (report, solves, answers). docs/USAGE.md §9 "Study
patterns".

**Play vs theta.** `play_new` starts a heads-up game against theta (study and sparring only), `play_act` makes the
human's move (`action`, `to` / `to_bb`; `deal` for the next hand) and returns the table after theta's answers,
`play_review` grades the human's decisions (theta's frequency and EV per action for the combo held, EV loss) or the
session. A session is a file (`session`) or the whole JSON passed in and out (`state`, stateless). The grading
function is `theta_grade::grade` for any hand review. docs/reference/play.md.

## 6. Keep results small

A Monte Carlo tree can have tens of thousands of decisions, and the whole result is many megabytes.
Ask only for what you need:

- `"nodes": {"depth": 0}` gives the summary (seats, EVs) and the first decision only.
- `"nodes": {"open": ["R220"], "depth": 1}` adds a decision and the ones right after it. The answer
  has `selection` {`root`, `decisions` (how many the tree has), `missing` (paths not found)}.
- `detail` (`evs`, `reach`, `locks`) adds 169-entry arrays per action. Ask for it with `nodes`,
  not for the whole tree.
- `full` adds every end node. Avoid it on large trees.

## 7. Worked calls

All of these were run. They are shown as arguments for `theta --json call <operation>`, the body of
`POST /api/<operation>`, or MCP tool arguments.

**Push/fold Nash with ICM**, three players, 100/50 blinds, payouts 50/30/20 (`nash`):

```json
{"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0,
 "equity": {"model": "icm", "payouts": [50, 30, 20]}}
```

```json
{"seats": ["BTN", "SB", "BB"],
 "start_equity": [37.795, 35.307, 26.898], "ev": [38.211, 35.332, 26.457],
 "exploitability": [2.5e-06, 3.9e-06, 4.3e-06], "iterations": 300,
 "nodes": [{"path": "[]", "type": "decision", "player": 0, "seat": "BTN",
            "actions": [{"action": "F", "frequency": 0.638, "range": "K8o-K2o, Q5s-Q2s, .."},
                        {"action": "R1200", "frequency": 0.362, "range": "22+, A2s+, A2o+, K2s+, K9o+, Q6s+, .."}]},
           {"path": "[F]", "seat": "SB", "actions": [..]}, ..]}
```

Other models: `{"model": "chip_ev"}` (the default; `rake` optional), `{"model": "fgs", "payouts": [..]}` (depth automatic by players; `"depth": 2` fixes it),
`{"model": "mtt_icm", "payouts": [..], "other_stacks": [..]}`; each takes `bounty`.
In a postflop solve with three or more players at the table, `fgs` and `continuation` need the seating: `"table": {"table_stacks": [CO, BU, SB, BB], "seats": [OOP's place, IP's place]}`
(chips behind, preflop order, places from 0) instead of `other_stacks`.
`structure` turns a payout list or a built-in structure into the `equity` object.

**Equity of two ranges** (`equity`):

```json
{"hero": "TT+, AQs+", "villain": "22+, A2s+, KTo+"}
```
```json
{"equity": 0.676, "equities": [0.676, 0.324], "win": 0.668, "tie": 0.016, "lose": 0.316, "outcomes": {..}}
```

**Top 15% of hands** (`range`): `{"range": "", "fill": 0.15}` gives
`{"fraction": 0.15, "combos": 198.9, "notation": "33+, A4s+, A8o+, A7o:0.242, KTs+", "hands": {..}}`.

**ICM** (`icm`): `{"stacks": [5000, 3000, 2000], "payouts": [50, 30, 20]}` gives
`{"equities": [38.39, 32.75, 28.86]}`.

**A raise/call tree with the Monte Carlo engine, saved for later** (`nash`). Four players, 2.2bb
opens, 3x 3-bets, then all-in:

```json
{"stacks": [2500, 2500, 2500, 2500], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular",
 "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "all-in"]},
 "engine": "monte_carlo", "iterations": 300000, "seed": 7,
 "save": "spot.hrcz", "nodes": {"depth": 0}}
```

Then read parts of it without solving again (`load`):

```json
{"path": "spot.hrcz", "nodes": {"open": ["R220"], "depth": 1}}
```

This returns the first decision, `[R220]`, and the decisions after it (`[R220, F]`,
`[R220, R660]`, ..), plus `"selection": {"root": "[]", "decisions": 41, "missing": []}`.
`load` with `iterations` and `save` samples more deals into the same file.

Add `"postflop": {"type": "basic"}` to play after the flop (much larger trees: try
`"estimate_only": true` first, which returns the memory needed without solving).

**Lock a range and re-solve** in one call (`nash` with `steps`). The BTN shoves only
`22+, A2s+, K9s+`, and the others adapt:

```json
{"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0,
 "equity": {"model": "icm", "payouts": [50, 30, 20]},
 "steps": [{"lock": {"node": "", "action": "R1200", "range": "22+, A2s+, K9s+"}},
           {"iterate": {"iterations": 300}}],
 "nodes": {"open": ["R1200"], "depth": 0}}
```

The SB's call range at `[R1200]` widens from `99+, AJs+, AQo+` to `99+, AQs+, AJs:0.066, AKo, AQo:0.066`.
Operations keep no state between calls, so `steps` replays the session each time. The HTTP live
sessions keep the hand in memory instead.

**Per-hand EVs** (`nash` or `load` with `"detail": ["evs"]`): each action gets `ev` and `ev_vs_best`,
169 values each. Feed an action's `ev` to `filter_by_edge` or `ev_graph`.

**Hand histories**: `import_hands` (`{"path": "hands.txt"}` or `{"text": ".."}`) returns each hand
with, under `nash`, the arguments to solve it; add an `equity` model and pass them to `nash`.
`review_hands` (`{"path": "hands.txt", "payouts": [50, 30, 20]}`) checks the hero's push/fold
decisions against Nash ranges.

**From a saved hand**: `pio_export` (a 2-way pot at the flop, for a postflop solver),
`line_stats`, `bunching`, `hand_histories`, `json_export`, `subtree_from` (solve from the flop on
a board), `hand_config` (the `nash` arguments that rebuild a saved hand).

## 8. Errors

| Message | Meaning |
|---|---|
| `invalid arguments: missing field \`big_blind\`` | an argument is missing or has the wrong type; check [operations.md](operations.md) |
| `unknown operation "x"; available: ..` | the name is wrong (HTTP answers 404) |
| `.. is outside .., the only directory this server uses` | a server-side path outside `--root` |
| `3wh.dat not found (looked in ..)` | data files: set `THETA_DATA_DIR` (section 1) |
| `missing` in `selection` is not empty | a decision path did not match; use the labels of the result |
| HTTP 409 | a live session is still calculating; wait (`GET /api/live/<id>/wait`) |
| `internal error in ".."` (HTTP 500) | a bug in theta, not in your call |

## 9. Golden tests and the refactor safety net

Everything users and agents see is pinned by golden tests, recorded on the code before the December 2026
refactor ([REFACTOR_2026-12.md](REFACTOR_2026-12.md), phase 0). A change that alters any of them changes an
external contract (ARCHITECTURE.md, principle 5).

| What | Test | Recorded output |
|---|---|---|
| every API operation (`theta ops`), fixture inputs -> normalised JSON and text | `cargo test --release -p theta-api --test golden_api` | `crates/theta-api/tests/golden/cases/*.json` -> `expected/*.json` |
| the `theta` command: every subcommand's help, a solve, ops, models, tune, upi, call | `cargo test --release -p theta-cli --test golden_cli` | `crates/theta-cli/tests/golden/cases.json` -> `*.txt` |
| UPI scripts under every algorithm, byte for byte | `cargo test --release -p theta-pio --test golden` | `crates/theta-pio/tests/golden/` |
| file formats: `.cfr`, `.hrcz` / `.hrcv`, model files v1 and v2, HRC library files (`.theta` only round-trips) | `cargo test --release -p theta-api --test golden_formats` | `crates/theta-api/tests/golden/formats.json`, `files/` |
| range texts (every range string of the fixtures, test inputs and range libraries through each range parser) and card-text edge cases (refactor phase 1) | `cargo test --release -p theta-api --test golden_ranges` | `crates/theta-api/tests/golden/ranges_inputs.json` -> `ranges_roundtrip.tsv`, `cards.tsv` |
| the hand evaluator against every evaluator theta had before (sample; all 157 million 5-7-card hands with `scripts/eval-exhaustive.sh`) | `cargo test --release -p theta-cards --test eval_exhaustive` | frozen copies of the old evaluators in the test |

They run in the normal suite (`cargo test --release --workspace`), together in about a minute. For correctness
alone, `--profile fast-test` (no LTO, 16 codegen units, `debug_assert!` on since phase 6 so the unchecked kernel
reads are checked in every test run; `Cargo.toml`) builds much faster and gives the same
goldens and benchmark fingerprints (checked in phase 1); timings use `--release`. The whole suite under cargo-nextest (each test in its own
process, `.config/nextest.toml`): `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace
--no-fail-fast` (`--profile` is nextest's profile, `--cargo-profile` the build profile), then `cargo test --profile
fast-test --doc --workspace` for the doctests. On the Mac, `scripts/test-mac.sh` runs both in place of a cloud pod
(nextest's `mac` profile: 8 tests at once, the tests that peak above about 1.5 GB in the `mem-heavy` group, at most two
at once in every profile) and prints the times and the slowest tests (results/test_speed_2026-12-22). Checks too long
for every run are `#[ignore = "nightly: ..."]` with names starting `nightly_`: CI runs them on its nightly schedule
(`--run-ignored only -E 'test(/nightly_/)'`); a test whose loop covers independent cases is split into one test per
case (`_0`, `_1`, ... or a name per case) so nextest runs them side by side. **Temporary folders in tests** (refactor phase 6): every test makes
its folder or file with `theta_runtime::tempdir::TempDir::new("tag")` (`$TMPDIR/theta-test-<tag>-<pid>-<n>`),
which removes it with its contents when it is dropped, also when the test panics; never a hand-made
`std::env::temp_dir().join(...)` (a failed test left those behind: 33 GB by 2026-12-17). `scripts/integrate.sh`
still prunes old `theta-test-*` folders as a backstop (a test killed by a timeout does not unwind). A case is a
list of operation calls in one process (handles and sessions carry over; see the header of
`tests/golden_api.rs` for the case format). Normalisation masks only what varies by nature: wall-clock times,
memory readings of the machine, random session ids, temporary paths, hand numbers and dates Play takes from
the clock, and since 2026-12-18 machine facts by a rule on the key (`machine_fact` in both harnesses: `*_ms`, `*_s`,
`*second*`, `elapsed*`, `time*`, `est_*`, `ram*`, `available*`, `*rss*`, `cpu*`, `gpu`, `cores`, `threads`,
`machine`, `system`), applied to the recorded files too, so the goldens pass on any machine (the public CI's first
run failed on `ram_bytes`, recorded on the 18 GB Mac); numbers are compared to 9 significant digits (so re-associated arithmetic passes and a real change
does not); arrays over 48 items, objects over 64 keys and long strings are stored as a length, a hash and a
few samples. The settings are fixed (`THETA_THREADS=4`, `THETA_CACHE=off`, `THETA_TUNE=off`,
`THETA_MEMORY_MB=4096`; models, Play sessions and the tuning file in a temporary folder), so the results do
not depend on the machine.

- **One case or area:** `GOLDEN_FILTER=postflop cargo test --release -p theta-api --test golden_api -- --nocapture`.
  A mismatch prints the first differing JSON path and writes the whole new output to the system's temporary
  folder.
- **Re-record** with `GOLDEN_UPDATE=1` (same commands; theta-pio's `golden`: `THETA_GOLDEN_RECORD=1`). Only for a
  deliberate change of what users or agents see (a new field, a fixed bug in an answer), with the owner's OK,
  and say in the commit which goldens changed and why. Never re-record to make a refactor pass: a refactor
  phase must leave every golden identical.
- **New operation or command:** add a case in the same change. `golden_api` fails when an operation of
  `theta ops` has no case, `golden_cli` when a subcommand has no `help_<command>` case.
- **Before a release: the GTO Wizard match suite** (2026-12-20). The goldens pin Theta's own answers; the suite
  checks them against an outside solver. `scripts/gtow_suite.sh --theta target/release/theta` (tier `standard`,
  about 20 minutes; `--tier quick` about a minute, `--tier full` adds the controls) solves GTO Wizard library spots
  (`fixtures/gtow/`: heads-up push/fold, six 40bb BTN vs BB flops' river and turn roots, the Ks7d2c4h turn on GTO
  Wizard's exact per-runout tree) on GTO Wizard's trees and grades EV, root frequencies and per-class strategies
  against limits set by GTO Wizard's 0.3 %-of-the-pot accuracy; a tree difference or EQR-check failure fails, exit
  code 1 on any failure. Run it after any change to the postflop engine, the tree builder or the push/fold solver,
  and before `scripts/ship.sh`; keep the table with the release notes. Details: USAGE.md section 11;
  results and the limits' reasoning: `results/gtow_suite_2026-12-20/`.
- **Slots, quick tests and merging** (2026-12-16):
  - `scripts/slot.sh start SLOT BRANCH [BASE]` creates or resets a permanent worktree `~/code-wt-theta-SLOT` on a new
    branch from main, with its own build folder `~/Code/.theta-target-SLOT` (`scripts/slot.sh env SLOT` prints the
    `CARGO_TARGET_DIR`). The path never changes, so the build folder stays warm from phase to phase. A new slot's
    folder is a copy-on-write clone of main's with theta's own crates cleaned. Never use one build folder from two
    checkouts: cargo does not rebuild theta's crates when only the checkout path changes, and
    `env!("CARGO_MANIFEST_DIR")` (theta-update, the golden tests, theta-core's data folder) keeps the other path.
    `scripts/slot.sh verify SLOT` finds such binaries; `scripts/slot.sh clean SLOT` fixes them.
  - `scripts/test-affected.sh [BASE]` builds and tests only the crates changed since BASE (main) and every crate
    that depends on them, plus their doctests, check-docs and `check-arch.sh --strict`; a change to Cargo.toml, Cargo.lock or `.config/`
    runs everything. Use it while working; merging runs the gates of the diff's tier (below).
  - `scripts/app-smoke.sh [THETA_SERVER_BIN]` (a gate of integrate.sh since 2026-12-17, 15-30 s; run it alone
    after a change to the server or the web app): starts `theta-website http` on a free port with a scratch root,
    checks `/app/`, `/app/js/main.js`, `/favicon.svg`, `/api/server`, `range` / `equity` / `icm` answers, that a
    foreign Host header is refused, and loads the app's start page in jsdom (smoke page `home`, 20 checks) and the Quick MTT form (page `tourney`, 19 checks, expectations read from the spot files) and the first 3-way solve of a new theta folder (page `3way-first`: its file is saved; it installs
    jsdom with `npm install` the first time, skipped with a notice if that fails), then stops the server. The full
    page smoke (`results/gui_merge_2026-12-16/smoke`, `node run.mjs`) stays a manual run: each page waits for a
    command's own completion (its toast, then what it draws), never for "not solving", which is also true before the
    command starts.
  - **Merging: `scripts/integrate.sh --queue BRANCH`** (the default for agents, 2026-12-17; usage in the script's
    header). It appends the branch to `~/Code/.integrate_queue` and waits; whoever holds `~/Code/.integrate_lock`
    next takes every queued branch as one **merge train**: each branch merged in order (`theta: merge BRANCH`; a
    conflict with main skips that branch only; a branch clean against main that conflicts only with a branch merged
    before it in the same train is deferred to the next train, its `--queue` waiter still waiting, 2026-12-20), the gates run once on the result, and a failed gate bisects (the train cut to
    its first half with `git reset --keep`, which never touches other projects' files, and gated again) until the
    first failing branch is found; that one stays unmerged, the branches after it are merged again and gated, and
    the passing result is pushed. A failed local gate (check-arch, the build, affected tests, app smoke; anything but
    the public CI) is bisected with the local gates alone, without a CI run per prefix, and then the round without the
    failing branch is merged again and gated whole, CI included (2026-12-20). Each branch's outcome goes to `~/Code/.integrate_done`; the queued caller prints
    its own and exits 0 only when its branch went in. Fix a failed or conflicting branch in its slot and queue it
    again. By hand: `scripts/integrate.sh --train B1 B2 ... --push` (or one `BRANCH --push`); any run with `--push`
    also takes the queue. `--gates-only [--push]` gates main as it is (after a fix on top of main).
  - **Public notes name nobody**: the Markdown under `theta/` is public; write "we", or "the owner" where someone must
    approve something, with the date of the decision, and never quote the owner's messages.
  - **Public mirror** (decided 2026-12-18): theta is public at github.com/kkhuong/theta, whose CI
    (`.github/workflows/ci.yml`) runs on every push there. After each push of main, integrate.sh splits `theta/`
    (`git subtree split`), runs `scripts/secret-scan.sh` on the commits the mirror does not have yet, and pushes the
    split to the remote `mirror-theta`; it skips at once when `theta/` is unchanged. A mirror failure does not undo
    the merge (the summary says `FAIL  mirror`); the next push retries. Don't push to `mirror-theta` by hand; read
    the CI runs with `gh run list -R kkhuong/theta`.
  - **No user name in paths**: public files use paths relative to the repository, else `~/...` or `$HOME`.
    `scripts/path-scan.sh` fails every train and `scripts/ci-branch.sh` when a change adds `/Users/<name>/` or
    `/home/<name>/` (also in raw logs and JSON: change the prefix before committing); generic example names and the
    two files that keep a real path are listed in the script.
  - **Tiers by risk** (decided 2026-12-17; by what a change can break since 2026-12-20, so that testing goes where the
    risk is): the diff to be pushed (origin/main..result) picks the gates, the highest tier of
    any file wins, and the run prints the tier and the file that decided it (`--tier docs|scripts|web|code|full|full-local`
    overrides). The table is `tier_of()` in integrate.sh, checked by `scripts/integrate.sh --self-test` (in CI's
    lint job and at the start of every train; if it fails, everything gates at full); `scripts/integrate.sh
    --classify BASE HEAD` shows the tier of any diff file by file. A path is docs-tier only if no build, test or gate
    reads it.

    | tier | files | gates before the merge |
    |---|---|---|
    | docs | `*.md`, `*.tex`, `*.pdf`, `*.bib`, `docs/`, `pdf/`, `results/` (but the results folders a crate reads), LICENSE, NOTICE, `.gitignore` | check-arch only (15 s, builds nothing); no build, no bench-lock wait, no public CI, and the push carries `[skip ci]` so main's CI skips it too |
    | scripts | scripts no gate, test or merge-path CI job runs (`NO_GATE_SCRIPTS`: ship.sh, soak.sh, build-pdfs.sh, the gpu-cloud scripts, the referee and GTOW helpers, ...) | check-arch and their syntax (`bash -n`, shellcheck `-S error` where installed, `node --check`, a snake parse); no build, no CI, `[skip ci]` |
    | web | `crates/theta-server/web/**` and `types/**`, the app's smoke pages | check-arch, the app's types, the build, stale paths, the app smoke with every smoke page; no Rust suite, no CI before the merge |
    | code | Rust, the gate scripts, `safety/`, `version.txt`, `programs.toml`, `docs/operations.md` and `docs/USAGE.md` (a test and check-docs read them), the results folders the code reads, anything not listed | local: check-arch, script syntax, the build, check-docs, the train's affected tests (`scripts/test-affected.sh origin/main`), stale paths, the app smoke, the unsafe heavy checks when a module with unsafe sites changed; and the public CI's **core** jobs (`ci/train-<sha>`: the suite on Linux x86_64 in fourteen parts, lint, theta-check, windows-first), or its **page** part where that is enough (below) |
    | full | `.github/`, any `Cargo.toml`, `Cargo.lock`, `.cargo/`, `.config/`, the toolchain, `.gitattributes`, goldens (`*/tests/golden/`) or `fixtures/` together with a crate's code (alone they are code: main's push compares them on the other systems), the desktop schemas, setup.sh / setup.ps1 / build-native | as code, but all of the public CI on the train (`ci/full-<sha>`: every OS, gpu, setup) |

    **Which public CI a change needs** is one command, `scripts/integrate.sh --ci-kind BASE HEAD`: `page`, `train` or `full`
    (`scripts/ci-branch.sh REF --name auto` asks it and pushes `ci/KIND-<sha>`). `page`: only the app (`crates/theta-server/web`, `types`,
    `crates/theta-server/tests`), docs and results no crate reads; one part runs `scripts/page-tests.sh` (theta-server's tests and
    every test elsewhere that reads the docs or the app, and the type checker) beside check-arch, check-docs and lint, no solver tests. A new test that
    reads a page goes into that script's list; its `--self-test`, in lint, finds one that is missing. When in doubt: `train`.
    `scripts/ci-jobs.mjs` says which jobs each kind of branch runs, and that no part of one is missing. The parts of the suite on every system, of
    `windows-first` and of x86-64-v3's tests are made by `scripts/ci-part.mjs`: each builds only the test programs it runs (where the nextest
    profile has a filter in `.config/nextest.toml`: those it can choose a test of), balanced by the times in `scripts/ci_part_times.tsv`. A test it does
    not know still runs. When the parts of a system grow uneven, renew its column from the logs of a green run's parts:
    `node scripts/ci-part.mjs --times windows-msvc LOG...` (its head says where the logs are). GitHub gives 20 machines at once, 5 of them Macs: a
    full run is about 800 machine minutes, so more parts do not make it shorter; less work does.

    No test runs twice: theta-check runs in the public CI, not on the Mac (both run here only when CI is
    unavailable, below). **`--tier full-local`** is the old full tier on this Mac (check-arch, the build,
    check-docs, the nextest suite with the doctests beside it, stale paths, theta-check, the app smoke, the unsafe
    heavy checks); the nightly and the "is main itself failing" check use it.
    **The public CI is the heavy gate** (since 2026-12-18): the train's exact commit goes to github.com/kkhuong/theta
    first (`scripts/ci-branch.sh`: theta/ split, `secret-scan.sh`, pushed to the mirror as `ci/train-<sha>` or
    `ci/full-<sha>`, or `ci/page-<sha>`), the Mac's fast gates run meanwhile, and the merge passes when both pass (a job that also
    failed in main's latest finished CI run is a known failure on main: `KNOWN` in the summary, not blocking; only
    new failures block). The CI branch is deleted afterwards (the run stays listed: `gh run list -R kkhuong/theta`).
    If CI is unavailable (no `gh`, no mirror remote, the push or the secret scan refused, no run within 10 minutes,
    none finished within 150) or `INTEGRATE_CI=off`, the whole suite and theta-check run on the Mac instead.
    theta-check's reference half (postflop-solver's answers) is kept between runs under the hash of its files and solved again by every
    nightly. **A Mac with a card** tests by itself what a landing needs one for (`scripts/mac-tests.sh`): a result `NOT RUN: reason`
    in `theta-mac.tsv` means it did not build, a test program died or the disk was full; it is tried once more ten minutes later.
    `scripts/ci-branch.sh REF [--name N] [--keep]` also works on its own, to run CI on any branch before queueing it
    (any name but `train-*` and `page-*` runs every platform).
  - **Core CI before the merge, the rest after** (decided 2026-12-20): a code train waits only for the core jobs.
    **Every push to main** then runs what the train did not: Windows (the MSVC suite, x86-64-v3's answers against the portable build's, satellites),
    Linux arm64, macOS arm64, windows-gnu, the gpu and setup workflows and perf (the Linux x86_64 suite and
    theta-check ran on the train's exact tree and are not repeated; no other macOS job either: the account gets five
    macOS runners at a time). Its job `landed` asks GitHub which job groups passed on the very same commit in its `ci/full-*` or
    `ci/train-*` run, and those are not run again (all of them where the third-party packages or the compiler changed: main's runs
    save the caches); then it waits while a train runs, at most an hour, before the long groups start. perf, kani and datagen-ci
    wait for nothing, and the nightly runs everything (`scripts/ci-jobs.mjs` has the rules). A running main run is never
    cancelled by the next push (a newer pending one replaces an older pending one), so each run finishes. The
    expensive, rarely failing checks run **nightly** (the 07:40 UTC schedule) and on demand: every platform's suite
    including Intel macOS (whose runners queue for hours), macOS theta-check and satellites, the Intel Mac tune
    check, the solver crates' tests on the x86-64-v3 build (a fault of AVX2 code shows there first), and Miri / AddressSanitizer on
    every unsafe module (a train that changes such a module runs its own on the Mac). A failure there is loud: ci.yml's `main-report` job puts every job group's result in the run's summary with an error annotation,
    and every integrate.sh run prints `WARNING: main's latest CI run failed (...): JOBS` at its start and `WARN` in
    its summary, with the run's URL. **Agents who see it fix it** (a branch through the queue as usual) **or report
    it** to the owner in their reply; never ignore it. It does not block merges.
  - **Quarantined gates** (decided 2026-12-20: one flake must not fail a 45-minute train): `QUARANTINE` in
    integrate.sh lists known-flaky gates (the app smoke: "server did not start", 2026-12-20). Such a gate is retried
    once; a pass on the retry is reported as `FLAKY` and does not block. Add one only with evidence in a results note,
    and fix the flake later.
  - **Docs first** (2026-12-20): in a train that mixes docs-only branches (every file docs-tier) with others, the
    docs-only ones go first as a round of their own (check-arch, pushed at once with `[skip ci]`), then the rest at
    its own tier: docs never wait for another branch's CI.
  - **Docs trains cut in line** (decided 2026-12-20): while a code or full train waits for its public CI it **parks**:
    local main goes back to the round's base, its state goes to `~/Code/.integrate_parked` and the integrate lock is
    free. The next queued run may then merge and push a train of **docs-tier branches that change none of the parked
    train's files**; other branches (and `--gates-only`, `--nightly`) wait. When CI ends the parked train takes the
    lock back (nobody else may take it once it asks) and, if only such docs commits landed, merges main into its
    tested result ("theta: merge main into the train ...", not re-gated: those files build nothing) and pushes; if
    anything else landed (a `--run` commit, an overlap) or the merge conflicts, it merges its branches again on the
    new main and gates again (straight to the bisect if its CI had failed). One writer to local main at a time; a
    parked run that dies is recovered by the next lock holder (its branches go back into the queue; local main never
    holds a parked train's merges). Scenario test: `scripts/test-integrate.sh` (fake gates, about 90 s; in CI's lint
    job). A queued caller whose branch is in a parked train keeps waiting for its outcome.
  - **Nightly**: `scripts/integrate.sh --nightly` runs the full-local tier (with every smoke page) on main as it is, no
    merge, under the integrate lock; log `$TMPDIR/theta-nightly-<time>.log`, result in `~/Code/.integrate_nightly`
    (`last_run`, `last_pass` commit, `log`). No cron entry is installed; the owner's to add, e.g. a crontab line
    `30 5 * * * $HOME/Code/theta/scripts/integrate.sh --nightly >/dev/null 2>&1` (05:30, after the
    speed pass's busiest hours; cargo, cargo-nextest, node and snake must be on cron's PATH: results/merge_speed_2026-12-17 has the line).
  - **One run at a time** (2026-12-17): integrate.sh holds `~/Code/.integrate_lock` for the whole run (others wait;
    a dead owner's lock is taken over) and refuses to start while a merge is unresolved. Any other commit or push in
    the main checkout (a results-only commit, a hand fix) goes through the lock too:
    `scripts/integrate.sh --run -- git commit ...`. Never commit or push in ~/Code by hand while a run is going:
    overlapping runs pushed each other's merges before their gates finished. integrate.sh copies itself to a
    temporary file and runs from there, so a merge that changes the script cannot change the running run.
  - **Unverified merges** (2026-12-17: 178a971 failed its app smoke, stayed on local main, and a later
    `--run -- git push` pushed it with a ROADMAP commit): a train never leaves a failing merge on main (the bisect
    resets it off), but a run that ends with commits no gate passed (a failed `--gates-only`, main itself failing,
    a run killed mid-train) writes `~/Code/.integrate_pending` (last verified commit, unverified tip, branches, gate,
    log); commits that change nothing under `theta/` (another project's, such as hiros-rs, on local main) never
    count as unverified (decided 2026-12-18). While it exists, trains and queued runs refuse to start (queued branches stay queued) and `--run` refuses
    any command that pushes. Fix on top and run `scripts/integrate.sh --gates-only --push` (a pass removes the file),
    or `scripts/integrate.sh --drop-pending`: prints what it drops and what it keeps, resets local main to the last
    verified commit with `git reset --keep` and applies the commits made after the failure again (merges merged
    again, others cherry-picked); refused once the unverified commits are pushed.
  - **Timing windows** (decided 2026-12-17): timings (`scripts/bench.sh run`, `ab`, `lock --quiet`) run in the night
    window 22:00-08:00 (`BENCH_WINDOW=22-8`) and refuse outside it with exit 4 and the reason, unless
    `BENCH_ANYTIME=1`. In the window, builds wait while anyone holds the benchmark lock; by day only while a timing
    run holds it (marked by a `timing` file in the lock). `scripts/bench.sh wait` is that wait; integrate.sh calls
    it before every cargo step, `scripts/test-affected.sh` before it builds, and `scripts/slot.sh run SLOT -- CMD`
    (CMD in the slot's theta/ with its `CARGO_TARGET_DIR`) before CMD: build and test in a slot with
    `scripts/slot.sh run d -- cargo nextest run ...`. `scripts/bench.sh lock -- CMD` still holds the lock around
    a build (no window: Kani, a build before a nested `run`).
    **No waiting behind a lock that only waits** (decided 2026-12-20): while a holder waits for a quiet machine the
    lock carries `quiet_wait` and `bench.sh wait` returns at once; the quiet wait is capped at `BENCH_QUIET_MAX`
    (default 1800 s), after which the timing runs anyway marked noisy (`noisy:` in meta.txt, `BENCH_NOISY=1` for
    CMD; `BENCH_QUIET_STRICT=1` exits 3 instead); and `bench.sh wait` stops waiting once a timing has held the lock
    for `BENCH_HOLD_MAX` (default 2700 s, 45 minutes). Read noisy timings as indicative only.
- **Program names** (2026-12-17): `programs.toml` holds the prefix and every program name (`theta`, `theta-website`, `theta-upi`,
  `theta-desktop`, `theta-tracker`, `theta-data`, `theta-release`, `theta-check`); `crates/theta-runtime/src/programs.rs` is generated
  from it (code prints `programs::WEBSITE` and so on). `scripts/rename-programs.sh` (after editing the prefix) rewrites every
  literal name: the generated constants, the [[bin]] names, scripts, CI, docs, the desktop config and the golden files (it
  re-records them), and keeps the old names in `retired`; `--check` is group 7 of check-arch.sh and fails when a name
  disagrees. Crate names, `.theta`, `THETA_*` and data folders never change.
- **Speed and memory:** `scripts/bench.sh run BIN_DIR OUT_DIR` measures the benchmark suite (medians of 3,
  peak RSS, answer fingerprints) and `scripts/bench.sh compare results/refactor_baseline_2026-12-16 OUT_DIR`
  flags regressions over 3 % time / 2 % memory and any changed answer. `compare` has two modes for the answers
  (ARCHITECTURE.md principle 8):
  - **exact** (the default): any changed fingerprint is flagged. Use it for refactor moves, which keep the bits.
  - **`--tol`** (`scripts/bench.sh compare --tol BASE NEW`): for speed changes that may move the last bits. The
    first repeat's outputs (each side's `raw/`) are compared number by number within principle 8's bars: preflop
    EVs 1e-9 relative, strategy frequencies 1e-6, range texts one unit of their last printed digit, FGS end
    equities 5e-5 (every end equity, `raw/CASE.1.dump`), DE-ICM / MTT end equities 1e-12 of the prize pool,
    postflop exploitability no worse and strategies / hand EVs within 1e-3 (convergence noise); each case prints
    its largest error per kind, and `ANSWER` with the first number outside its bar. Changing answers in exact
    mode is never fine; in `--tol` mode it is, inside the bars, and the change's `results/` README logs the
    errors.
  - **A/B in one window:** `scripts/bench.sh ab BASE_BIN NEW_BIN OUT_DIR [--reps N] [--only a,b]` runs each case
    alternately on the two builds under one lock (which side goes first alternates), writes `OUT_DIR/base` and
    `OUT_DIR/new`, and prints the `--tol` comparison. A side needs only the programs its cases run, plus `fgs_bench`,
    which every run uses to warm the table cache (e.g. `pf_perf` and `fgs_bench` for `--only k72r,turn`). `scripts/soak.sh` measures memory
  growth of a long-running process (since phase 4 under an open-solves budget, `SOAK_OPEN_SOLVES_MB`, default 32,
  so it spills and reloads solves; its summary lists every registry of the resource manager, and
  `SOAK_MAX_GROWTH_MB` fails the run when memory after closing stays above the reference by more);
  `scripts/check-arch.sh` lists where the code breaks ARCHITECTURE.md.
  - **In CI** (2026-12-20): every push to main times ten small `bench.sh` cases on Linux x86_64 and aarch64, Windows
    and macOS arm64 (`.github/workflows/perf.yml`), normalised by a calibration workload and compared with
    `results/perf_ci/baseline.json`; a slowdown past ~15 % in two main runs in a row is a warning annotation, never a
    failure. Read it with `gh run view ID -R kkhuong/theta` (job summary) or the `perf-NAME` artifacts; after an
    intended speed change, rebaseline (`gh workflow run perf.yml -R kkhuong/theta --ref main -f rebaseline=true`,
    which needs the owner's rights, then commit the `perf-baseline` artifact's file). `scripts/ci-branch.sh REF --prefix perf` runs it alone on a
    branch. Details and limits: docs/PLATFORMS.md "Speed regressions in CI".
  The 3-way postflop solves (`postflop_solve_multiway`) are not in the suite; their answer and speed check is
  `results/refactor_phase2_2026-12-16/3way/run.sh THETA_BIN OUT_DIR [reps]` then `3way/compare.sn BEFORE AFTER`
  (every number of the answers but the timing and memory fields).
- **`unsafe`: the gate, Miri, Kani, AddressSanitizer** (refactor phase 6; the unsafe gate, decided 2026-12-17,
  [results/unsafe_gate_2026-12-17](../results/unsafe_gate_2026-12-17/README.md)). `unsafe` is allowed only in the
  modules ARCHITECTURE.md lists under "Guardrails" (`scripts/check-arch.sh` group 4 names the same files), and every
  site is listed in `safety/unsafe_sites.toml` with its proof (check-arch group 8, `scripts/check_unsafe.py`). A site
  is an `unsafe` block, `unsafe fn` / `impl` / `trait`, an `#[unsafe(..)]` attribute or an FFI declaration block
  (`extern "C" { .. }`), in any `.rs` file under `crates/` (tests and examples too; they call safe wrappers such as
  `theta_runtime::os::peak_rss_bytes` instead of their own FFI).
  **Adding or changing an unsafe site** (it must pass at once; there is no grace list for new code):
  1. Write the safe version first (principle 9) and a differential test against it on random inputs; keep the
     unsafe one only where `scripts/bench.sh ab` shows about 2 % or more, and say so in the module.
  2. One unsafe operation per block, each with a `// SAFETY:` comment right above it naming the invariant and where
     it is established (an `unsafe fn`: a `# Safety` doc section; an `extern` block: which C header it matches). The
     allowed modules deny clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`
     (`cargo clippy -p CRATE --all-targets`); a `debug_assert!` of each index (debug assertions are on in `fast-test`).
  3. The safe variant behind the `checked-kernels` feature where one exists (`theta-postflop`: the showdown sweep's
     checked twin, `arena_checked`; `theta-preflop`: the table cache read into the heap). The whole suite runs on it:
     `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --features
     theta-postflop/checked-kernels,theta-preflop/checked-kernels`; answers must be the same bits.
  4. An entry in `safety/unsafe_sites.toml`: file, item (`snake scripts/check_unsafe.py list` prints each site's item),
     `sites` count, `safety`, `safe_variant`, `diff_test`, `miri`, `kani`, `asan` (lists of test names, or a reason
     `"none: ..."`), and `validation` for a module that maps files (what is checked at load). The check fails on a
     site missing from the file, a wrong count, a missing field, a test name that does not exist, a site without its
     `SAFETY` comment, or a stale entry.
  5. Run `scripts/unsafe-checks.sh FILE` (Miri, AddressSanitizer and the light Kani harnesses of that module) and the
     Kani harnesses you named (`cargo kani -p theta-postflop --harness NAME`; Kani 0.68 installs with `cargo install
     --locked kani-verifier --version 0.68.0 && cargo kani setup`, into ~/.kani). `scripts/integrate.sh` runs
     `unsafe-checks.sh --changed` itself when a merge touches a module with unsafe sites (Miri, ASan, and Kani where
     ~/.kani exists; without it a notice and no failure); check-arch's group 8 runs in test-affected.sh, integrate.sh (before every
     push) and CI, and theta's `.githooks/pre-commit` runs the static check on every commit it is handed (on any
     branch; docs/reference/updates.md on how the monorepo's hook hands theta commits to it).
  6. AI review of the changed `SAFETY:` claims against the code that builds the data (the reviewer reads the entry,
     the comments and the constructors), as for any change to an allowed module.
  **Burn-down list** `safety/burndown.txt`: the sites older than the gate that still lack their entry; the check
  allows them, fails if the list grows (compared with origin/main) and fails when an item on it changes its site
  count (it then needs its full entry). It must reach 0 and be deleted before the micro-optimisation pass.
  **Miri** (the Rust interpreter that catches undefined behaviour; nightly: `rustup toolchain install nightly
  --component miri`) runs each allowed module's tests; `scripts/unsafe-checks.sh --all --miri-only` runs these, in
  `$CARGO_TARGET_DIR/miri`:
  ```
  cargo +nightly miri test -p theta-runtime --lib -- os:: scoped::
  cargo +nightly miri test -p theta-script --lib -- snapshot
  cargo +nightly miri test -p theta-pio --lib -- os::
  cargo +nightly miri test -p theta-postflop --lib -- arena simd:: fast::tests::showdown fast::tests::sweep
  cargo +nightly miri test -p theta-preflop --lib -- native::mapped::
  ```
  Miri cannot run foreign calls (sysctl, `/proc`, kernel32, signals, `strerror`), file mapping, inline assembly
  or the GPU: those tests are marked `#[cfg_attr(miri, ignore = "reason")]` and Miri lists them as ignored with
  the reason; the plain-Rust parts of the same modules run. Tests that only take too long under Miri (a whole
  tree build) are marked the same way. **AddressSanitizer**: `scripts/unsafe-checks.sh --asan-only FILE` per module,
  `--asan-suite` for the whole workspace (nightly, `-Zsanitizer=address`, and `--cfg theta_asan` so the arenas take
  their blocks from the allocator, which ASan tracks, instead of mapping them; at phase ends), in groups of 25 test files whose
  programs are deleted once they ran (`scripts/ci-part.mjs --groups`), for a hosted Mac's disk does not hold all at once.
  **Kani** (CBMC, bounded model checking; `scripts/unsafe-checks.sh --kani`): the harnesses (the `#[kani::proof]` /
  `#[kani::proof_for_contract]` functions of theta-postflop: arena.rs, sweep.rs) are listed in
  `safety/kani_harnesses.toml` with the code each one covers and its CI time; `scripts/kani_plan.py` reads it. All of
  a crate's selected harnesses run in one `cargo kani -Z stubbing -Z function-contracts` (one build), `KANI_JOBS`
  provers at a time (`--kani-jobs`, default 4), each under its own timeout (`KANI_TIMEOUT` minutes, default 20) and,
  locally, inside `scripts/bench.sh lock` so it never overlaps a timing run. `--changed BASE` runs only the harnesses
  whose covered code changed (by item: a function, impl, struct, module; comments and doc comments do not count), FILE
  those covering the file, `--kani-harness NAME` the ones named. Those over a minute on CI are **heavy**: locally only
  with `--kani-heavy`, never in integrate.sh. The sweep helpers `add` and `minus_cards` carry Kani function
  contracts (`requires` / `modifies`), proved by `proof_for_contract` harnesses and used by the scan harnesses in
  place of the bodies (`stub_verified`); `values_into` has one precondition predicate that its proofs assume and its
  `#[kani::stub]` asserts (a `modifies` on a slice made its contract proof 50 times slower in Kani 0.68). The scans
  are one harness per tie pattern and seat (58 harnesses in all, results/kani_speed_2026-12-22). A new harness: one
  property, concrete sizes, contracts (or a stub that asserts the proved precondition) for helpers proved apart, no symbolic floats that reach no index (Kani checks every float addition for NaN), and an
  entry in `safety/kani_harnesses.toml` with what it covers (`scripts/kani_plan.py check`, check-arch group 8, fails
  on a harness missing from it; after every CI run `kani_plan.py reach` fails when a harness runs code it does not
  cover). Symbolic execution, not the SAT solver, is most of a slow harness's time: split it (smaller inputs, one
  case per harness) before trying solvers.
  **Where the heavy checks run** (decided 2026-12-17): locally as above, and in CI (`.github/workflows/ci.yml`, which
  runs on the public mirror after a release push): the `unsafe-checks` job (nightly with Miri; ubuntu-24.04 and
  macos-15; `scripts/unsafe-checks.sh --all` = Miri and per-module ASan on every push to main, the Monday schedule and
  workflow_dispatch; the whole-suite `--asan-suite` on the schedule and workflow_dispatch only; the Metal module only
  on macOS) and the `kani` job (`.github/workflows/kani.yml`: ubuntu-24.04, Kani 0.68.0 pinned; a plan job picks
  the harnesses and spreads them by measured time over up to 6 jobs of 4 provers, 15 min per harness: every harness
  on the Monday schedule, workflow_dispatch and a push to kani/** (`scripts/ci-branch.sh REF --prefix kani`); only
  the harnesses whose covered code changed on a pull request and on main's push, after the merge; and never one
  already proved on exactly the same code: each passing prover job records its harnesses' fingerprints, `kani_plan.py
  fingerprint`, a hash of the code each covers, in the Actions cache `kani-passed-*`, and the plan leaves those out,
  `--passed`; dispatch kani.yml with `force` to prove everything). A failure fails the workflow.
  **integrate.sh caches the local unsafe heavy checks** (2026-12-22; Miri, ASan and Kani took 1.8 hours in one
  train): a pass records a hash in `~/Code/.theta-unsafe-cache` (one per line) of the changed modules' names, the
  content of every module with unsafe sites (`check_unsafe.py files`), the check scripts, both manifests, Cargo.lock
  and the toolchains (stable, nightly, cargo-kani); a train with the same hash logs "unsafe heavy: cached pass for
  HASH" and skips them. `INTEGRATE_UNSAFE_CACHE=off` always runs them; deleting the file clears the cache
  (`scripts/test-integrate.sh` scenario 8 tests it). Kani takes the plain benchmark lock (`bench.sh lock`), never
  the timing lock (`lock --quiet`, refused outside the night window: every harness failed "not run" in a daytime
  train on 2026-12-22); `scripts/test-unsafe-checks.sh` (CI's lint job) runs the step outside the window with a fake
  cargo-kani. check-arch group 8 (`scripts/check_unsafe.py`, `scripts/kani_plan.py check`) runs in the `test`
  job's check-arch step. Keep the harness list in step across the unsafe_sites.toml `kani` fields and
  `safety/kani_harnesses.toml`.

### Reference packs: an opt-in, local-only test (2026-12-20)

The owner's GTO Wizard and Octopi packs (and the Range Library built from them) **may be used for testing, but only on
the owner's Mac or on the owner's private cloud machines**: never copied into theta/ (the repository is public), never in goldens,
committed results, screenshots, public CI, or CI logs and artifacts. The tests in theta keep using synthetic packs in
the same formats; this one checks the Library against the real ones.

- **Run:** `scripts/test-reference.sh [DIR:DIR:...]` (nice 20, at most 6 threads, `fast-test` profile; set
  `CARGO_TARGET_DIR` to share a build; `THETA_REFERENCE_SAMPLE=N` opens N spots instead of 600). Folders: the argument, else `THETA_REFERENCE_DIRS` (colon-separated), else
  `~/Code/poker-coach/reports/charts/{gtow,octopi,library}`. The test is
  `crates/theta-api/tests/reference_packs.rs`; without `THETA_REFERENCE_DIRS` it passes with a "skipped" notice, so
  `cargo test`, the gates and CI never read a pack.
- **Checks:** every pack read without a problem; spot counts by source and by format / stage / players / depth; a
  sample of 600 spots opened one by one: 169 cells whose actions add up to 100% per hand (2 % steps: within 3 %); AA
  never folds first in or in defence; 72o never opens from the first two seats at 12bb and deeper; "same spot, other
  sources" pairs GTOW packs with Range Library packs; Re-solve from a pack builds its tree with every decision of the
  line locked (one iteration).
- **Output:** counts and PASS / FAIL lines only. It prints no hand frequencies and no pack contents and writes no file;
  keep it that way when adding checks (a failure names the spot ids, which are local file paths and lines, and the
  counts). Do not paste its output into committed results beyond the pass/fail counts.
- **On a rented machine (Runpod):** the pod scripts clone the public mirror, which has no packs. Copy the packs in
  over a private channel (`runpodctl send` / `receive`, or `scp` to the pod), into the container disk under
  `/root/reference` (not `/workspace`, which is the volume), run `scripts/test-reference.sh /root/reference/...`, and
  delete them before teardown (`rm -rf /root/reference`; `runpod.sh run` terminates the pod, which removes the
  container disk). Never put packs on a network volume, in the base64 results tarball, in the pod's logs or in a
  public image.

## Before CI (pre-merge checklist)

Run these before `scripts/ci-branch.sh` or a queue; a CI round costs far more than the check.

- **Run `scripts/pre-ci.sh` before any CI push or merge request** (about 20 s: file-size limit, check-arch, unsafe registry,
  home paths, secrets, script syntax, `operations.md` freshness with `--bin`; fmt and golden hints as warnings).
  `ci-branch.sh` and `integrate.sh` run it and refuse to push on failure; emergency override `PRE_CI_SKIP="reason"` (logged
  in `~/.theta-pre-ci-overrides.log`).

- No `/` assumptions: a `/` in any path or id that reaches output or goldens breaks Windows (use the masks).
- `THETA_GPU_TEST_DEVICE="wgpu<spirv> llvmpipe"` (words of the runtime's and the device's name) fails theta-postflop's CubeCL tests on
  any other device, or on none: set it in a job that must not pass by skipping.
- `THETA_EVERY_COMBINATION=1` makes theta-postflop's `support_tests` go through every mix of options a solver takes instead of every two together
  (all 78 on a GPU kernel here: `--lib --features gpu -- features_solve_together_on_every_gpu_kernel` on a Mac).
- GPU tests have time limits on lavapipe: keep `THETA_GPU_TEST_SPOTS` small or medium, and run
  `ci-branch.sh --prefix gpu` early.
- Regenerate generated files after the last change, never hand-merge them: `docs/operations.md`
  (`theta ops --markdown`), `pdf/*.pdf` (`scripts/build-pdfs.sh`), goldens `ops/` / `help_*`
  (`GOLDEN_UPDATE=1`).
- No new `default:` on existing op schema fields (it changes `spot_fingerprint`).
- App-smoke (`scripts/app-smoke.sh`) for UI changes.
- `scripts/check-docs.sh` and `scripts/check-arch.sh --strict` (the unsafe gate).
- The `models_postflop` golden is run-order dependent: rerun once before investigating.
- Merge origin/main (and your base) and `cargo check` every feature combination you touch.
- Docs prose goes in its own subsection (one place to merge).
- `scripts/secret-scan.sh origin/main..HEAD`.
- Share code wherever it costs no speed (decided 2026-12-21): host-side logic (plans, solve loops, routing, checks, test
  helpers, cloud launchers) lives once, behind small traits or generics, and every backend or path uses it. Hot
  kernels may stay specialised when sharing would cost measured speed; mark deliberate duplication in a comment.
  Before writing a helper, look for an existing one.
- Where to run what: heavy suites on the public CI, Metal tests on the Mac, focused tests and timings locally.
  Builds gate on `scripts/bench.sh wait` and on `~/Code/.memguard_hold` not existing.

## 10. More

- [operations.md](operations.md): every operation and its arguments (generated: `theta ops --markdown`).
- `theta ops --json` / `GET /api/operations` / MCP `tools/list`: the full JSON Schemas, with every nested setting.
- [README](../README.md): the solver, live sessions, saved files, tree scripts, cash games with bet
  caps, hand histories, and where theta differs from HRC.
