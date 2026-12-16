> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Operations behind the interface

Functions of HRC's interface that are neither a solve nor an export, as operations
(`crates/theta-api/src/gui.rs`; `docs/gui-checklist.md` says which row each serves). All are
reached with `theta call <operation> '<json>'`, over HTTP and as MCP tools.

| Operation | HRC | What it does |
|---|---|---|
| `hand_config` | "Start Hand from Save File", "Start New Calculation", Save As "Hand Config", the default hand config (`StartHandFromSaveFileCommand`, `HandSetupWizard`, `TreeConfigPage`, the four configuration classes) | `path` (`.hrcz`, `.hrcv`, hand config `.json`) or `settings`: the `nash` arguments of that hand. `nash`: the settings HRC's wizard stores for those arguments. `save` writes a hand config |
| `tree_preview` | the "Preview" tab and node counts of the betting setup (`TreeConfigPage`, `bB`, `bC`, `bD`) | the tree of `nash` arguments without solving: per decision the actions with HRC's label, amount in chips and big blinds, player and street; the rows HRC lists under each node; the decisions per street and the ends as HRC's "Tree Statistics" count them (`counts`: the nodes of the tree the engine builds, as `estimate_only` and a solved hand have them; the preview lists the nodes of the tree specification, in which a player with a single continuation, like the big blind who can only check after everybody folded, is a node too, so `decisions` can hold more: `preview_decisions`); each player's equity before the hand |
| `sizing_notation` | the sizing fields of the betting setup (`SizingNotation`) | whether a text is a sizing, and the notation the page keeps for it |
| `fgs_depth` | "Auto Depth" and the depth rules (`FutureGameSimPrefPage`) | the depth for a number of players; `equity.depth_rules` of `nash` applies it |
| `mtt_stacks` | wizard page "MTT Stacks" (`jE`, `jF`, `hS`, `hT`, `hU`) | the generated stacks of the other tables, the page's summary and its discrepancy warning |
| `rename_hand`, `duplicate_hand` | "Rename Hand", "Duplicate Hand" | on the hand's file |
| `add_postflop_data` | "Add Postflop Strategy Data" (`ConvertpostflopHandler`, `eF`), the range view's warning | converts a saved hand; `check` reports the nodes without averaged strategies and the warning's text |
| `change_abstraction` | "Change Postflop Abstraction" (`ChangeabstractionsHandler`, `eB`) | other bucket counts for a saved hand; the streets that change are reset |
| `library_edit` | bookmarks panel of the range editor (`aE`..`aY`), Structure Manager (`StructureManagerEditor` and its handlers) | list, new category, add, rename, delete, drag and drop, copy, cut, paste, import, export on a library file |
| `bubble_export` | the Bubble Factors dialog's "Copy BF as CSV", "Copy RP as CSV", "Copy as JSON", "Export Grid" | those texts |

**Saved hands as input.** A hand's `settings.json` names its tree by `treeconfig`: `basic`
(push or fold), `ui` with the two configurations of the betting setup page and their settings
under the names of HRC's script variables, or `scripted`. `hand_config` maps `ui` onto the
`tree` and `postflop` arguments (the same names in lower case; preflop sizings are rewritten
in HRC's notation, as its page does on loading) and back. The Monte Carlo saves of the port
now carry the same `treeconfig`, so HRC's wizard comes up filled in for them. A script's text
is not in the file (HRC keeps its path in memory only): `tree_restored` is false and `notes`
has HRC's message. For a postflop calculation the result also has `subtree` (board, start
actions, ranges), which HRC's wizard drops.

The schema of `nash` lists every setting of both postflop configurations with its type, the
script's default, HRC's label as `title` and the page's validation rule in the description;
`add_branch` and `subtree_from` share it.

**MTT stacks.** HRC takes the quantiles of a log-normal distribution from Commons Math, which
solves `cdf(x) = p` numerically (Brent's method, absolute accuracy 1e-9). `theta_preflop::mttstacks`
ports the distribution, `erf` through the regularised gamma function, and the solver, so that
the same steps are taken.

**Libraries.** Nodes are addressed by position: `""` the root, `"0.2"` a folder, `"0.2#1"` an
item in it; every result has the tree with these addresses. In HRC mode moves go through HRC's
copy constructors, which is visible: a moved ranges folder loses its ranges without text, and a
moved structure has its name cleaned; otherwise moves keep the nodes as they are ("HRC bugs
fixed"). An imported structure has its name cleaned in both modes.

**How it is checked.** `re/harness/run_gui.sh` (`GuiHarness.java`) with
`re/harness/compare_gui.py <what> [count] [seed]`. None of the dialogs, wizard pages and
editors can be opened headlessly; the harness drives the classes behind them that can
(the four configuration classes, `SizingNotation`, `HandSetup` through Gson, the equity
models, `GameTreeSpec`, the preview's content provider `bB` over its nodes `kf`, the stores,
the save reader and writer, the folder classes of both libraries, Commons Math and Commons
CSV) and repeats the lines of the classes that cannot.

| `compare_gui.py` | Cases | Result |
|---|---|---|
| `notation` | 16,000 sizing texts (two seeds) | notation and validity identical |
| `config` | 600 random settings (five equity models, both engines, all configurations); 598 trees, 46,107 preview rows | `handdata`, configuration settings written back, tree, preview rows and start equity identical; settings, arguments, settings is a fixed point |
| `depth` | 151 rule lists | 67 identical, 84 refused by both (malformed rules) |
| `stacks` | 800 dialogs | 564 identical, 236 refused by both; of 98,471 generated stacks 81% agree bit for bit and all within 2.1e-14 relative |
| `convert` | 6 files, 24 changes (duplicate, add postflop data, four abstraction changes), 8,046 nodes | 20 files identical node for node, 4 refused by both (nothing to convert) |
| `library` | 620 libraries, 3,562 steps | the library file identical after every step, also clipboard texts and exported files |
| `bubble` | 400 hands, 1,200 texts | identical |

`rename_hand` has nothing in HRC to compare with but the dialog's name check, which is three
lines. The tracker settings are below, under "Tracker databases".
