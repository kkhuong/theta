> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Structures, ranges and exports

`crates/theta-library` ports what HRC has around its solvers. Operations: `structures`,
`structure`, `saved_ranges`, and the `export` argument of `nash`; the range tools and the Pio
export have their own section below.

| What | HRC classes | Module |
|---|---|---|
| A tournament structure: JSON form, payouts per place, SharkScope import | `oL` (`TournamentStructure`), `oM`, `oN`, `oH` | `structure` |
| The structure being edited: prize steps, validation, description | `oP` | `structure::StructureEditor` |
| Structure library: folders, built-in structures, `custom.json`, `lastused.json` | `oO`, `fr` | `structure` |
| Saved ranges library: folders, `custom.json` | `oI`, `oJ`, `oK`, `fq` | `ranges` |
| Display units (big blinds, % of regular prizes, % of table equity), number formats, seat names | `lm`, `ln`, `pM`, `pN`, `pJ` | `units` |
| HTML and CSV export of a range, with the older threshold notation it prints | `pb`, `iW`, `lv.m1658_a` (`HandClasses`), `qD`, `qE`, `qF`, and the range a view shows: `pf`, `bG` | `export` |
| Java's number and JSON writing these depend on (`Double.toString`, `%.2f`, `DecimalFormat`, Gson) | | `jfmt` |

**Structures.** A structure is `{"name", "prizes": {"1": 60, "2": 10, "5": 10}, "bountyType":
"KO"|"PKO", "bounty", "progressiveFactor", "chips"}`: a key of `prizes` is the first place that
gets the prize, which holds up to the next key, and a closing 0 marks the first unpaid place.
`theta structures` lists the 15 structures HRC ships; `theta structure X` takes prizes
(`"50,30,20"`), a built-in path (`"STT Full/Fifty50"`), HRC's JSON or a SharkScope tournament,
passes it through HRC's editor (which drops redundant steps and adds a first place if missing)
and returns the payouts, HRC's description and complaint, the JSON HRC would store, and under
`equity` the equity model for the `nash` operation (ICM with the payouts, and the knockout
bounty or the progressive factor; a progressive knockout needs the players' bounties added).
`--save-to FILE` files it in a library file as HRC's "save structure" does.

    theta structure "STT Full/Fifty50" --json | jq .equity     # {"model":"icm","payouts":[60,10,10,10,10]}

**Saved ranges.** HRC keeps named ranges in folders in `rangesdata/custom.json` of its
workspace and ships none. `theta ranges FILE` lists such a file and `--add NAME RANGE` adds to it,
creating the folders the name spells out.

**Export.** HRC's range view exports the range of one action of a decision as an HTML page (a
13x13 table: frequency, hand, EV, coloured by EV) or as CSV. `nash` with `export` (`--export-html`,
`--export-csv`) writes the same files: the EV is
that of the action minus that of the first action (the fold), in big blinds for chip EV and
otherwise in percent of the table's equity before the hand (HRC's default) or of the regular
prizes. Without `action` the page holds every action of the decision but the first, one table
after the other, which HRC cannot do. The page needs HRC's template (see "Data files").

For a hand of the Monte Carlo engine (`bP`, `McActionRange`) the frequencies are the node's
average strategy and the EVs are what the node has sampled (`NodeStrategyStore.m1982_b`): per hand
class, the regret sum of the action minus that of the first action, over the sum of the weights
of the class's updates; `n/a` for a class never dealt there. This works for the preflop decisions
of a whole hand, also on a loaded file (`load` takes `export` too; a complete save or a viewer
save, whose range view is HRC's `ViewerActionRange`), and unlike the other engine
for the first action as well (all zeros). `node` may be the decision's position among the
decisions.

**Decisions after the flop: the port's own export.** HRC's export also runs on a decision after
the flop, and so on every node of a postflop calculation, and is broken there: such a node has
the buckets of a card abstraction, and HRC writes the first 169 of them under the names of the
169 hand classes, or fails when the node has fewer. No number of that output means what its
label says, so the port does not reproduce it. It exports such a decision in a layout of its
own, per combo on the board. `board` (`--export-board As9c7h`) gives the board of a whole hand;
a postflop calculation has its own, which `board` may extend to later streets.

- `csv`: `Hand,Class,Reach,Strategy,Played,EV`, a line for every combo that the board leaves
  and that has a bucket (with HRC's "perfect" abstraction: the combos of the player's range),
  also those the player never arrives with. `Reach` is the weight with which the player gets
  to the decision holding the combo (`ReachRanges`: his own earlier actions, or the range of
  the calculation), `Strategy` how often the combo's bucket takes the action, `Played` their
  product (what `Played` means in HRC's CSV of a preflop range) and `EV` the EV of the action
  against the first action, in the display unit. `n/a` stands where there is no EV: for a
  bucket never dealt at the node, and at every node after the flop of a whole hand, whose
  stores keep none (HRC's range view shows none there either). Three decimals, as in HRC's CSV.
- `html`: HRC's page, the 13x13 table being a summary. For each hand class: how often it takes
  the action when the player holds it here, each combo weighted by its reach (0% for a class
  he never has here), and the EV weighted the same way.
- `csv` with `detail: class` (`--export-by-class`): HRC's `Hand,Played,EV` per hand class, where
  `Played` is the mean of reach times strategy over the class's combos on the board (so that it
  also counts how often the player gets here, as in HRC's CSV) and the EV is that of the page.

The result names the layout (`combos` or `classes_weighted_by_reach`) and the board. There is no
output of HRC's to compare this with. The numbers are those of the JSON export of the same
decision, which is compared with HRC's bit for bit (below): `crates/theta-api/tests/postflop_export.rs`
checks every line of the CSV against that export (the same combos, each with its weight,
strategy and EV) for decisions on flop, turn and river of a whole hand and for a postflop
calculation saved by HRC, and the two summaries against the lines; `theta-library` checks the
arithmetic of the summaries on rows made by hand.

**How it is checked.** `re/harness/run_lib.sh` runs HRC's classes on cases given one JSON
object per line (`LibHarness.java` lists them) and `re/harness/compare_lib.py [count] [seed]`
compares the port on random ones: structures in every form (also malformed: missing first
places, zeros, repeated prizes, null fields), editor steps, names, library files, saved
ranges, numbers through every format, threshold notations, range tables, and with `--hands`
five solved hands (heads-up and three-way; chip EV, ICM, knockout) whose exported pages and
CSV files are compared. 120,600 random cases over four seeds, 7,000 numbers at rounding ties
and the 13 pages and 13 CSV files of the five hands: all identical, byte for byte.
`crates/theta-library/tests/data/` keeps 243 of the cases with HRC's answers for `cargo test`
(pages without HRC's template around them).

Monte Carlo hands have their own check, `re/harness/compare_export.py`: `McHarness` with
`"export"` runs a seeded single-thread solve and writes page and CSV file for the actions of its
preflop decisions with HRC's two export classes, and `theta nash --engine mc --export-*` for the
same run must give the same bytes. 40 random hands (`--fuzz`: 2 to 6 players, chip EV with and
without rake, ICM, knockout and progressive bounties, the three preflop trees with and without
postflop play, locked ranges, both display units), 239 pages and 239 CSV files, and a hand with a
frequency-locked decision: all identical. So are the exports from four saved hands that both
sides load (`--load FILE.hrcz`; one written by HRC, one with nine players, one with a frequency
lock, one in percent of the prizes; 48 pages and files), and from three hands under MTT ICM and
Future Game Simulation in both units (72 pages and files). `crates/theta-api/tests/mc_export.rs`
replays four tables. Preflop decisions are exported as before the port got its own export for
later streets: 40 random hands again (`--fuzz 40 1`: 228 pages and 228 CSV files) and four loaded files (48 pages and files), all identical.

Not runnable headlessly, so ported from reading only: the two classes that own the library
files (`fr`, `fq`; their static initialisers need the Eclipse workspace). Their folder walk is
repeated in the harness on HRC's folder classes and compared; where the files live and when
they are written is not checked.

## Range tools and the Pio export

| What | HRC classes | Where |
|---|---|---|
| All-in equity of two or three ranges: frequency of each showdown outcome, each player's equity, and the equity of one hand class against the other ranges | `pk` (`RangeEquityCalculator`), shown by `dN` and `dp` | `theta_preflop::rangetools`, operation `equity` |
| Filling a range to a share of hands by a ranking: the slider and the percent field of the range editor | `pK` (`RankedRangeFiller`), `pL`, `aq` | `theta_preflop::rangetools::RankedFiller`, operation `range` with `fill` |
| "Pio export": a heads-up pot at the flop as JSON for a postflop solver | `PioexportHandler`, `eL` (`PioExportJob`) | `theta_preflop::spot`, `theta_library::spot`, operation `pio_export`, `pio_export` of `nash` |

**Equity.** `theta equity A B [C] [--by-hand]`: `equities` per range, `outcomes` by HRC's labels
(`12`: the first range's hand is best, the second's is second; `11`: split; three-way `111` to
`321`), and for two ranges `win`, `tie`, `lose` as before. The weight of a pair or triple of hand
classes is the product of the range weights in single precision, as in HRC; three ranges need
`3wh.dat`.

**Filling.** `theta range "" --fill 0.15` is the percent field of HRC's editor: the best hand
classes in full while they stay below the share, and the next one in part. `theta range "22+"
--fill 0.3 --slider` is its slider: whole classes are added to the given range from the top of
the ranking until the share is reached or passed, or removed from the bottom until it is
reached or undercut. HRC ranks by the EV of each hand in the range being edited and, for hands
without one, by its `sklansky.range`; `ranking` (`--ranking '[..169 numbers or null..]'`) gives
such values, and without it the order is `sklansky.range`.

**Pio export.** `theta pio-export hand.hrcz --node "R250, C150"` (or `--all` to list what can be
exported; the file may be a viewer save, `.hrcv`; for a hand of the enumerated engine `theta nash
.. --pio-export NODE [--pio-out FILE]`) writes HRC's "HRC Spot Export" 0.9.0: the pot when the flop is dealt, the two players (the one
first to act after the flop first) with seat name, stacks and the range each arrives with per
hand class (three decimals), and `utilities`: for a list of final stacks `s` of the two, what
they are worth (`u`) under the hand's equity model. The final stacks are those of the three
showdown outcomes with nothing more bet, with bets of one tenth of the pot, two tenths and so
on up to the effective stack, and with a bet just short of it. As in HRC:

- Only hands solved from before the flop, and only spots with exactly two players left, both
  with chips, and nobody all-in. (On a postflop calculation HRC's handler does not get to its
  message "only available for preflop calculations": it first walks up from the selected node
  to a node below a preflop decision, finds none and fails at the root with a
  `NullPointerException`. The port returns the message.)
- A decision before the flop stands for the node reached by taking its first action again and
  again (everybody still to act folds; outside HRC mode a player who may check checks); a node
  after the flop stands for the flop above it, and only the play before the flop enters the
  ranges.
- A hand under Future Game Simulation is exported with plain ICM values, a raked chip-EV hand
  with unraked values (in HRC mode of final stacks from which the rake was taken all the same,
  otherwise of unraked stacks). HRC asks first; the port does it and says so (`replaced_model`).

**How it is checked.** `re/harness/run_tools.sh` runs HRC's classes on cases given one JSON
object per line (`ToolsHarness.java`); `re/harness/compare_tools.py [count] [seed]` compares
random equity and fill cases (ranges of 1 to 169 classes, tiny and negative weights, ranges
that cannot be dealt together; rankings with ties, missing values and signed zeros; shares at
0, 1 and class boundaries): 6,340 cases, every number identical.
`compare_tools.py --pio` lets the port solve and save 19 hands (2 to 6 players; chip EV, rake,
ICM, knockout and progressive bounties, MTT ICM, FGS; antes of all three kinds, dead small
blind, straddle; with and without play after the flop), has HRC's code load each file, and
compares the export of every node: 1,453 files identical character for character, 3,753 nodes
refused by both. `--pio --viewer` does the same with viewer saves, which HRC's handler exports
from a hand opened in its viewer (the harness opens the file as `ViewHandCommand` does, into
HRC's `ViewerHandEditorInput` over `SavedDecisionNode`s): the 19 hands, two postflop
calculations and the viewer save HRC wrote among the fixtures, 642 files identical character for character, 4,986 nodes refused by both (1,220 of them the nodes of the two postflop calculations, where HRC fails as described above), no difference. A viewer save has
every strategy the export needs (those before the flop), so it gives what the complete save
gives. `--pio --nash [count] [seed]` takes random hands of the enumerated engine (`fuzz.py`'s:
2 to 6 players, all equity models, push/fold and both preflop trees): the port solves each and
exports up to 40 of its nodes (`theta nash --pio-export`), HRC's classes build the hand from the
settings the port writes for it, solve it as `run.sh` does and export the same nodes from a
`NashCalculation`: 60 hands over two seeds (3 that the engine gives up on), 186 files identical, 1,529 nodes refused by both, no difference.
`crates/theta-hrc/tests/rangetools_fixtures.rs` and `crates/theta-api/tests/pio.rs`
replay samples. `PioexportHandler` itself does not load without the Eclipse workspace, so the
harness repeats its two methods line by line on HRC's own classes (node ranges, betting
states, pot distribution, equity model, Gson); the dialog parts of the range editor (`aq`) are
repeated the same way.

## The JSON export and bubble factors

**Bubble factors.** `theta bubble --stacks .. --icm ..` or `theta bubble hand.hrcz` (operation
`bubble_factors`: `stacks`, `skip_sb`, `moving_button` and `equity` as `nash` takes them, or
`path`) is HRC's "Bubble Factors" (`ShowBubbleFactorsCommand.m418_a`). For every ordered pair of
players the hand is replayed without blinds: the two are all-in, everybody else folds, and

    bubble_factor = (equity_base - equity_lose) / (equity_win - equity_base)

with the equities of the first of the pair before the hand, after losing and after winning.
The model is the hand's: ICM, ICM with knockout or progressive bounties, MTT ICM; a hand under
Future Game Simulation is valued with plain ICM (and its bounties), as in HRC, and a chip-EV
hand has no bubble factors (HRC's message). The diagonal is -1, as HRC stores it.
`theta_preflop::bubble` holds the port.

**JSON export.** `theta json-export hand.hrcz [--out tree.zip]` (operation `json_export`) is HRC's
"Export to JSON" (`JsonExportDialog`, `ac`, with its job `af`) of a Monte Carlo hand; a viewer
save (`hand.hrcv`) and a hand of the enumerated engine are exported too, see below. The archive
holds

- `settings.json`: the settings of the save file, as Gson writes them again (every number keeps
  its spelling; members that are null are left out);
- `equity.json`, unless the hand is chip EV: `equityUnit` (`TABLE_EQUITY_PERCENT`, or
  `REGULAR_PRIZE_PERCENT` with `--display regular_prizes`; HRC, and HRC mode, always write table
  equity, also when HRC's display is set to percent of the prizes), `conversionFactors` (`toUSD`,
  `toRegularPrizePercent`, single-precision numbers), `preHandEquity` and `bubbleFactors`
  (three decimals);
- `nodes/N.json` for the N-th exported decision: `player`, `street`, `children`, `board` (after
  the flop), `sequence` (every action from the start of the hand: player, type `F`/`X`/`C`/`R`,
  amount in hundredths of a chip (of the hand in larger chips where the settings have
  `handdata.chipScale`, theta only), street), `actions` (type, amount and, if the decision it leads
  to is exported too, `node`) and `hands`: per hand class before the flop, per combo after it,
  `weight` (how often the player gets here with it, four decimals), `played` (frequency of each
  action) and `evs` (EV of each action relative to the first, five decimals, in big blinds for
  chip EV and otherwise in the unit of `equityUnit`; `null` for a hand that never gets to the
  decision, which HRC and HRC mode write as 0).

Options, all HRC's dialog's:

    --scope all | depth | through | selected   --depth N   --node DECISION   --nodes D --nodes D ..
    --threshold 0.1      the "Node Filter Threshold %"      --pretty      --board As9c7h
    --format text        the dialog's "*.txt Plain Text": a line per action before the flop with its range
    --display regular_prizes   EVs in percent of the regular prizes (not HRC's: it exports table equity)

- `all` walks the tree from the root and does not go below a decision that the filter refuses;
  `depth` also stops at decisions more than `--depth` actions deep, where folds before the flop
  do not count; `through` (HRC: the dialog opened on a node) keeps only the lines through one
  decision; `selected` exports exactly the decisions named, unfiltered.
- The filter refuses a decision when the action that leads to it is played with less than the
  threshold: before the flop the share of the 1326 combos in that action's strategy, after the
  flop the node's overall frequency of the action.
- Only decisions before the flop are walked, as in HRC, except in a postflop calculation, where
  the walk goes down to the last street of its board (`--board` may add the turn or river).
  A decision after the flop of a whole hand can be exported with `selected` and `--board`
  (without the board cards of its street it is an error; HRC writes a file holding `null`, and
  so does HRC mode):
  its hands are the combos the board leaves, with the range that reaches the decision
  (`ReachRanges`) and the strategy and EVs of each combo's bucket.
- Without `--out` the operation returns the files' texts.

*Viewer saves.* HRC's dialog also opens on a hand in its viewer (`ViewerHandEditorInput`), and
`json_export` takes a `.hrcv` file the same way. Such a file has the strategies of its first
street and the tree one street further, and the export shows it: a decision at which the file
ends is written with `"children":0` and no actions; a decision after the flop without a record
has its range but no strategy, and `hands` is `{}`; the node filter lets every decision pass
that lies below a decision without overall frequencies (in a complete hand HRC fails there).
Where the export needs a strategy the file does not have (the range of a player who has acted
on a street without records, the hands of a preflop decision without EVs) HRC ends in a
`NullPointerException` and the port returns an error.

*Hands of the enumerated engine.* `theta nash .. --json-export tree.zip [--json-export-options
'{"scope":"depth","depth":2,"threshold":1}']` (`json_export` of `nash`, with the settings above
but `path` and `board`) exports the hand just solved, as HRC's dialog does on a
`NashCalculation`. `settings.json` is what HRC keeps for such a hand (`HandSetupWizard`):
`handdata`, `eqmodel`, `treeconfig` and `"engine":{"type":"enumerated","maxactive":3}`. Every
decision is before the flop. One thing differs from a Monte Carlo hand and is HRC's: `evs` are
the EVs of the actions themselves (of the nodes they lead to), not differences to the first
action, so the fold has the value of the stack it leaves. A hand class that never gets to the
decision has no EV, which is written as `null` (HRC, and HRC mode: 0).

**How it is checked.** `re/harness/compare_json_export.py`: the port solves and saves hands,
HRC's own classes load each file (`run_export.sh`, `ExportHarness.java`) and give the bubble
factors and, for about 14 export settings per hand (scopes, depths, thresholds from 0 to 50%,
pretty printing, the text format, boards of three to five cards with decisions after the flop
selected), the archive's entries; numbers must be equal bit for bit and files character for
character. The 19 hands of the Pio check and two postflop calculations (`--hands`): 11,964 files
and tables identical. 40 random hands (`--fuzz`: 2 to 5 players, chip EV with and without rake,
ICM, knockout and progressive bounties, MTT ICM and FGS with and without bounties, dead small
blind, moving button, all tree kinds, postflop calculations from flop, turn and river, 200 to
20,000 deals): 13,745 identical, no difference; the only cases both refuse are the bubble
factors of chip-EV hands. `JsonExportDialog` cannot be loaded without the Eclipse workspace, so
the harness repeats its methods line by line on HRC's classes (`ShowBubbleFactorsCommand` runs
as it is). `crates/theta-api/tests/json_export.rs` replays one hand; `json_export_fixed.rs` checks
the fixed behaviour against HRC mode.

`--viewer` runs the same checks on viewer saves: the harness opens each file as `ViewHandCommand`
does, into HRC's own `ViewerHandEditorInput` (its tree is made of `SavedDecisionNode`s read
through the index), and adds exports of single decisions near the first street. The 21 hands as
viewer saves: 11,778 files and tables identical, 55 cases refused by both. 40 random viewer saves (`--viewer --fuzz`): 11,319 identical, 253 refused by both.
The viewer save HRC wrote (`fixtures/mc_hu_postflop_viewer.hrcv`, HRC's abstractions):
75 identical, 17 refused by both. The cases both refuse are those where HRC ends in a `NullPointerException`
(and the bubble factors of chip-EV hands). The abstraction of the viewer's input comes from a
registry that does not load headlessly; the harness sets the field to what the input's own
method would read (`SettingsReader.m2336_a`).

`--nash [count] [seed]` takes random hands of the enumerated engine (`fuzz.py`'s, many of them
with a raise-and-call tree): the port solves each and writes the archive (`theta nash
--json-export`, eight export settings per hand, read back from the zip files); HRC's classes
build the hand from the `settings.json` the port wrote, solve it as `run.sh` does, and export it
from a `NashCalculation`. 100 hands (6 that the engine gives up on, as HRC's does): 6,966 files and texts identical, none refused, no difference; 60 more with another seed: 5,098 identical. `json_export.rs` replays a viewer save and an enumerated
hand too.

The same archive is what HRC's "Export to Pairrd Trainer" (`ah`, `ai`, `ez`) posts to a web
service together with the licence key. That upload is deliberately not ported.
