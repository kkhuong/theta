> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# CLI

Add `--json` to any command for one JSON object on stdout; errors go to stderr with exit code 1. A command does not write over
a file without being told: `--replace` says so for every file it writes (a solve saved over an older save needs no word).

    theta range  "22+, A2s+, KTo+"                      # size and canonical notation
    theta range "" --fill 0.15                          # the top 15% of hands by HRC's ranking
    theta equity "TT+, AQs+" "22+, Ax" --by-hand        # preflop all-in equity, range against range
    theta equity "TT+" "AKs, AKo" "22+, ATs+"           # three ranges
    theta icm --stacks 5000,3000,2000 --payouts 50,30,20
    theta eval AsKsQsJsTs2c3d                           # 7-card strength, 1..7462
    theta nash --stacks 1500,1200,490 --blinds 100,50,0 --icm 50,30,20   # push/fold Nash ranges
    theta import hands.txt                              # read a hand-history file
    theta structures                                    # HRC's built-in tournament structures
    theta structure "60,10,10,10,10" --bounty-type ko --bounty 5      # check one, show its payouts
    theta ranges my_ranges.json --add "6max/UTG open" "22+, ATs+"     # a saved-ranges file
    theta review hands.txt --icm 50,30,20               # the hero's push/fold decisions against Nash ranges
    theta histories hand.hrcz --hands 1000 --out h.zip  # play hands from a solved tree, PokerStars format
    theta pio-export hand.hrcz --node "R250, C150"      # a 2-way pot at the flop, for a postflop solver
    theta line-stats hand.hrcz --node 'R250, C' --board As9c7h   # results per action and c-bet, probe, .. frequencies
    theta bunching hand.hrcz --node 3 --action 1        # cards left in the deck after the folds before an action
    theta bubble --stacks 1500,1200,490 --icm 50,30,20  # bubble factors of every pair of players (or: theta bubble hand.hrcz)
    theta json-export hand.hrcz --out tree.zip          # HRC's "Export to JSON": settings, equity, one file per decision (also hand.hrcv)
    theta version                                       # the program's version (a whole number, see "Updates")
    theta update check                                  # was a newer version released? `theta update apply` installs it

**Mystery bounties.** HRC has knockout (KO) and progressive knockout (PKO) bounties, not mystery
bounties. `theta nash --icm .. --mystery POOL,ENVELOPES` values every knockout at the average
envelope still in the draw (the bounty money left divided by the envelopes left) and solves the
spot as a knockout tournament with that bounty on every player. For the strategy this is exact
as far as expected value goes: a knockout draws one envelope at random, so its expected value is
that average whoever is busted, and mystery bounties do not grow on the winner's head as PKO
bounties do. What it does not model is the variance of the draw (a risk-averse player might want
less of it) or the envelopes changing as the field shrinks within one spot.

`theta nash` takes stacks in chips in action order, ending with the blinds (`.., BU, SB, BB`;
heads-up `SB, BB`), and `--blinds big,small,ante` (0 for none; above 0 with `--ante-type`). Main options:

    --icm 50,30,20            ICM instead of chip EV
    --fgs [DEPTH]             with --icm: Future Game Simulation; alone: the depth by players (2-4: 3 hands ahead, 5-7: 2,
                              more: 1); a depth (--fgs 2) or rules (--fgs "2,4,3;2,10,1") replace it
    --mtt-others 3000,2500,.. with --icm: MTT ICM, stacks at the other tables
    --bounty 10 | --pko 10,25,5 [--pko-factor 0.5]
    --rake 0.05,3 --rake-type nfnd|gg|full      chip EV rake
    --cash wa-1-3|wa-3-5-10 [--cash-straddle]   a live cash game: blinds, bet caps, steps, rake (see "Cash games with bet caps")
    --max-bet 300 --max-raises 3 --bet-increment 1 [--max-bet-total ..] [--min-bet ..]   bet caps, not in HRC
    --ante-type, --straddle, --skip-sb, --moving-button
    --tree simple|general --tree-settings '{"preflop_sizes":["2.5bb","all-in"],"allowed_flats_per_raise":[0,1]}'
    --tree-script my_tree.js [--tree-settings '{"MAX_RAISES":2}']   a tree-building script, see "Tree scripts"
    --lock 'R1000|C900|TT+, AQs+' [--lock-after 300]
    --iterations 300 --algo fp|cfr
    --check-nodes auto|plain|check_down|fold_tree|fold
    --device auto|cpu|gpu|gpu_only         # the engine's GPU part and, with --fgs, the simulated hands (docs/USAGE.md, "On the GPU")
    --engine mc [--threads N] [--postflop basic|general] [--abstraction default|classes|N|f,t,r]
                [--save hand.hrcz]              the Monte Carlo engine, see below
                [--save hand.theta]             either engine: opened by theta load without solving
    --board As9c7h --start 'R250, C' --range '..' --range '..'   with --engine mc --postflop: solve from the flop on
    --frequency-lock '0|-1,0.3,-1'            with --engine mc: steer a decision's action frequencies
    --export-html out.html [--export-node PATH] [--export-action 1] [--export-title ..]
    --export-csv out.csv --export-action 1    a decision's range as HRC's range view exports it
    --export-board As9c7h [--export-by-class] with --engine mc: the range of a decision after the flop, per combo
    --json-export tree.zip [--json-export-options '{"scope":"depth","depth":2}']   HRC's "Export to JSON" of the solved hand

    --target-ci 5 [--ci-interval 100000]      with --engine mc: sample until HRC's convergence indicator is below 5
    --add-branch '0|R350|100000'              with --engine mc: add or replace an action of a decision, then sample
    --solve-branch 'R250|500000'              with --engine mc: sample only the deals that reach a decision
    --rare-spots | --rare-spot 'R1250, C1000' with --engine mc: after the solve, aim deals at the rare spots it left unsolved (all of them, or one
                                              and those on the way to it); Ctrl-C keeps what is finished
    --save-viewer hand.hrcv                   with --engine mc: HRC's viewer save
    --estimate-only                           with --engine mc: the memory the run will need (tree and lookup tables), decisions per street, HRC's own estimate for reference; nothing solved
    --progress                                with --engine mc: the sampling's progress on standard error (with --target-ci HRC's status line and ETA)

    theta load hand.hrcz [--iterations N] [--save out.hrcz] [--raw]    # open a saved hand (.theta, .hrcz or .hrcv)
    theta load hand.hrcz --show-open 'R250' --show-depth 2      # only part of the tree (also --show-selected, --summary-only; nash too)
    theta subtree-from hand.hrcz --node 'R250, C' --board As9c7h --postflop basic
                                              # a postflop calculation from a decision of a saved hand

The text output lists each decision with its ranges; `--json` gives one object, and `--full`
adds the exact per-class frequencies, the end states and the equity of each.

Everything is also available as JSON in, JSON out, which is what the HTTP API and the MCP
server use: `theta ops --json` lists the operations with the schema of their arguments, and
`theta call nash '{"stacks":[1500,1200,490],"big_blind":100,"small_blind":50, "ante": 0}'` runs one
(`theta call nash @args.json` reads the arguments from a file).
Some operations have no command of their own and are run this way, among them those behind
HRC's dialogs (`theta call hand_config '{"path":"hand.hrcz"}'` gives the arguments to solve a
saved hand again; see "Operations behind the interface").
