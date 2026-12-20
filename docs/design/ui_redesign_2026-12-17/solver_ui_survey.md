# Poker study and solver UIs: survey for the theta redesign

Date: 2026-12-17. Scope: public product pages, vendor docs and changelogs, App Store listings, and third-party reviews,
read with web search and fetch. No code was changed.

**How to read the labels**
- **(Sn)** / **(Un)**: a source in §7. Every product claim carries one.
- **[Vendor]**: the maker's own page or docs (accurate about what exists, but marketing about how good it is).
- **[Review]**: third-party review or news. Many poker review sites are affiliate or sponsored, as noted where it applies.
- **[Store]**: App Store listing and its user reviews.
- **[Snippet]**: seen only in a search-result summary; the page itself was not opened. Treat it as unverified.
- **[Unverified]**: a claim not confirmed by any page that was read.
- **[Kevin notes]**: Kevin's own poker-coach skill notes on this machine, not fetched from the web.

**GTO Lab**: by Kevin's rule (given during this task), no AI tool browsed GTO Lab. The GTO Lab material here is only
one search-result summary gathered before the rule arrived and Kevin's own skill notes. Nothing more was searched,
fetched or opened.

---

## 1. Summary: products × standout UI ideas

| Product | Main workflow | Standout UI ideas | Users praise | Users complain | Time to a common answer |
|---|---|---|---|---|---|
| **GTO Wizard** (web) | Study (pick spot → strategy grid) · Practice · Analyze (HH upload) · Custom solve · Preflop ICM solve | Spot-shortcut popup (J); 4 tabs on keys 1–4; Compare EV / Best Action regret colouring; aggregate reports with weighted top row, texture filters, chart/table (W); turn report of all cards; Compare Nodes side by side; Analyze sorted by EV loss; payout presets (8 rooms, dozens of tournaments); HH import of stacks/antes/bounties; ~1 s preflop ICM solves (S1, S2, S5, S7, S11, S12) | "Great UI", fast workflow (S17 [Snippet]); "one of the best interfaces and is simple to use" (S18); spots load in seconds, 20+ spots per session (S16) | "Easy to get overwhelmed" (S17 [Snippet]); fixed library sizes may not match your game; online only, study stops if the connection drops (S16); bet-size settings not persisted, posted as a "UX regression" (S21 [Snippet]) | Library lookup: seconds (S16). Preflop ICM spot: ~1 s (S11, S12). Custom flop: "a few seconds" (S8) |
| **HRC** (desktop, Java) | Hand setup (table, equity model, payouts, tree) → Monte Carlo sampling → browse ranges per node | Convergence Indicator with stop/resume; subtree sampling; "Change Equity Model" keeps the tree; Show Bubble Factors with CSV of risk premiums; Structure Manager; LineEV stats; free viewer mode; export to Poker Academy (S24, S25, S27, S28) | Accurate ICM; adjust ranges to opponents (S29, sponsored [Snippet]); "most prefer HRC" over ICMIZER on price (forum [Snippet], S30) | Errors when a hand is edited while results are still calculating (S30 [Snippet]); no reviewer described the UI as modern [Unverified] | Not documented: runs until a CI target (CI < 10 default, < 5 good) (S27) |
| **ICMIZER 4** (desktop Win/macOS; v3 also web) | Paste HHs or pick a tournament → auto-analysis finds key preflop decisions → open the spot | Auto Analysis ranks mistakes by EV cost and gives "a verdict and the better play"; "EV vs Fold / EV vs Best Other" toggle; size pills editable in place, templates, recent sizes; six accuracy presets; MTT mode generates other tables' stacks; replayer "ICMIZE" button opens the spot (S32, S33, S34) | "perhaps the easiest to use and the visually easiest to comprehend" (S35) | ICMIZER 2 was expensive monthly (S30 [Snippet]) | Selectable: fast low-accuracy or slow high-accuracy (S35); no times published |
| **PioSOLVER 3** (desktop) | Build tree → solve (progress ~1/min on flops) → Browser tab | 3.12: menus "organized by task", Tools menu removed, Legacy submenu, Classic layout kept; adaptive browser layout that switches with window size; aggregation viewer updates live on relabel; Ctrl+arrows "vertical browsing" of turn/river cards; node locking with sliders filled by smallest EV loss; `pioviewer://` links to a tree and node (S36, S37, S38, S39, S40) | Power, scripting (S37) | Steeper than GTO+ (S42) | Flop solves take minutes (progress messages about once a minute) (S38) |
| **GTO+** (desktop) | Build tree → solve → analyse/graph | Re-solve only the changed branch (<20 s); plot any property against any other; card-removal toggle; small save files; saved filter views (S41, S42) | Tree building rated its best feature (S42) | "UI dated next to GTO Wizard"; 4–8 h of self-teaching before useful output (S42) | Two-size flop 18–45 s on an i7-12700K (one reviewer) (S42) |
| **DeepSolver** (cloud web) | Define spot → cloud solve | "Smart Tree Builder" makes a tree in one click with two sizes fitted to the flop; flop and runout reports; nodelock compare vs GTO; 4-table trainer (S43) | — | No mobile; heads-up postflop only; no ICM mentioned (S43) | "Any solution in a matter of seconds" (S43 [Vendor]) |
| **Simple Postflop** (desktop + cloud preflop) | Press a button to build the tree → solve | Tree generated by one button then edited; fix a strategy during the calculation (S45) | "easy in use", "the fastest GTO solver" (user quotes on vendor page, S45) | Preflop needs very large RAM or paid cloud points (S45) | "Very fast" on turn/river (S45 [Vendor]) |
| **Octopi Poker** (web) | The Sims (table size, depth, position, ChipEV/ICM) · Compare Ranges · Drill · The Vault (pro hands) | Compare Ranges: several positions side by side; Vault: decide, then compare with the pro and the solver; Range Maps, Game Tree, aggregate reports (S47, S48) | "fairly easy to navigate"; trainer "relatively easy to jump into" (S47, S48) | Library "isn't necessarily going to tell you what you should study first"; "not a platform you are likely to master in five minutes" (S47) | Pre-solved; not stated |
| **GTO Lab** (web) *(limited, see note)* | ICM-focused library and trainer | Compare Strats: two solutions side by side (FT ICM / MTT ICM / ChipEV / HU / Bounty), "the fastest way to show what ICM does to a range"; raises coloured by size, not order (K1 [Kevin notes]) | "Most advanced ICM trainer" (S49 [Snippet]) | — | — |
| **Postflop+** (iOS, offline) | Pick game, depth, texture → play street by street | Verdicts Perfect / OK / Mistake / Blunder coloured on the chosen action; tap a cell for combos; ELO and leaderboards; works fully offline (S50) | "the perfect app to work on playing from various positions" (S50) | Same-EV actions labelled "ok" vs "perfect"; a +EV play labelled a blunder (S50) | Instant (pre-solved, on device) [Unverified] |
| **DTO MTT** (iOS/web) | Graded hands from a pre-solved MTT/SNG library | Virtual coach explains moves; range viewer and tree navigation added in 8.1.11 (S51) | "world-class training software" (S51) | Rarely explains why; villain's hand shown in replay biases review (S51) | — |
| **Vision** (Run It Once) | PLO GTO trainer: review hands, custom quizzes | Boards, hands, stacks changed with one click; 300+ preset boards (S52 [Snippet]) | — | Hold'em version not confirmed (S52) | — |
| **Poker Academy** (web + iOS/Android, 2026) | Preflop library (MTT/PKO with ICM), postflop solver, trainer, reports, hand analytics (beta) | Report builder dry-run ("boards reused, remaining, estimated time"); lenses (restrict every number to one hand class); "Simplify" drawer (bb cost of forcing one action); Compare two reports with top divergences; Canvas (spots side by side with notes, shareable); imports HRC sims (S53, S54, S24) | — (too new for reviews) | — | "Get the answer in seconds" (S53 [Vendor]) |
| **GTO Strategy** (ex-Odin, 2026) | Solve · Train (timed, graded) · Compete (same hands, leaderboards) | Lowers the barrier of solver software for newer players (S55); Odin's "nice visual interface for setting up hands" (S18) | — | — | — |
| **PeakGTO** (2025) | Pick game, format, depth → enter actions per seat → board | Short tutorial on first login; pre-solved so the answer is "almost immediate" (S56) | Easy for beginners (S56) | — | Near-instant (S56) |
| **GTO Ranges+** (iPad) | Multiway preflop lookup + drills | Offline spot packs; HRC sim import; cell height = frequency (S57) | Lookup + trainer in one at a fair price (S57) | Frequencies moved from the action list to a legend, harder to read; uneven cell heights read as "not properly colored" (S57) | — |
| **PokerScientist** | Runout clustering | Turns and rivers grouped by the strategy they call for (S58) | Builds pattern recognition instead of card-by-card memory (S58) | — | — |
| **Pokercode range viewer** | Preflop lookup | "the simplest, fastest interface to look up preflop spots"; choices "update instantly" (S18) | as left | — | Instant (S18) |
| *Analogue: Chess.com Game Review* | Post-game review | Eval graph, accuracy score, move classes (Best … Inaccuracy, Mistake, Blunder), "Next" jumps to key moments, "Retry" a mistake (U13) | — | — | — |

---

## 2. Products in detail

### 2.1 GTO Wizard (web; the reference point for "easy")

**Study workflow** (S1)
- Spot selector across the top: click each action in turn; choosing a later action folds everyone between automatically.
- **J** opens a popup table: pick positions and preflop actions, confirm, then the flop and your cards.
- Four tabs on keys **1–4**: Strategy, Ranges, Breakdown, Reports.
- Strategy tab: hand matrix + infobox (positions, pot before/after, board, player to act, pot odds) + actions table. A dropdown switches the data shown: strategy, EV, equity, EQR, range weight, or all.
- Hover a hand for its detailed strategy and sizes. Black cells = not in range.
- **Space** shows bets in bb instead of %. **S** groups sizes (small / medium / large / overbet) or graphs them. **P** clears all filters.
- **Compare EV**: two actions, green / red / white for which is higher. **Best Action** shows each action's EV loss (regret).
- Value Removal and Trash Removal scores (0–10); a Blockers tab sorted by impact.
- Range views: range height, full height, normalised, or a horizontal mode with each combo separate.

**Ranges and Breakdown tabs** (S3, S4)
- Ranges: OOP left, IP right; combos, equity, EV, EQR; equity distribution graph (percentile vs equity), click-drag to zoom; filter both ranges by equity bucket, hand class or draw; copy a range in Pio/GTO+ text; **Q** full screen.
- Breakdown: per hand class, Range% / Performed% / Represented%; a "Manhattan plot" of combos sorted by equity; select one or more actions to see how that part of the strategy is built.

**Aggregate and turn reports** (S2, S14)
- Chart view (default) and table view, toggled with **W**. Data buttons switch Strategy / EV / EQ / EQR; both players' EV shows as a double bar.
- Top row = average of the full set; a **"filtered" row** shows the filtered average and its share of the set (e.g. 16.9% paired).
- Highlight option colours values below average red and above average green.
- Texture filters combine; saved filters ("my filters"); grouping by high card, suits, pairing, connectedness.
- Icons jump from a flop to the solution browser or to Practice.
- **Turn report**: every turn card for a flop, colour-coded by the chosen metric, sortable by suit, card or action.
- Custom reports cost credits (minimum 175) and cover ICM, bounties and payouts (S14).

**Practice (trainer)** (S6, S9)
- Modes: Full Hand, Street, Spot. Difficulty: Standard (exact size), Grouped (size class), Simple (action only).
- **"Only Close Decisions"** deals hands where two or more actions have similar EV.
- RNG dice (High / Low / Off); timebank 7 / 15 / 25 s; Normal / Fast / Turbo; "pause after each mistake"; up to 4 tables.
- Move classes: Best Move, Correct Move, Inaccuracy, Wrong Move, Blunder. GTOW score −100% to +100%; EV loss per hand, per mistake, and as % of pot.
- Stats page by format and date, practised hands sortable by EV loss, sessions with "Show hands". This is the analytical-dashboard part; Study is the workspace.

**Analyze (hand histories)** (S5, S10, S19)
- Upload a session; each hand is Analyzed, "Non-existing GTO spot" (e.g. multiway, odd depth) or Error.
- Filters (spots, boards, hole cards, dates, EV loss); the help recommends "sorting the table by EV loss".
- Red = blunder, yellow = inaccuracy, green = correct. Star hands; S/M/L row spacing.
- Toolbar per hand: previous/next, replay, large/compact mode, jump to the Solution browser with the spot prefilled, download a picture of the hand.
- **Your actual bet size is matched to the nearest solution size and the mismatch shown in parentheses.**
- HH Analyzer 2.0 (Dec 2024): customisable columns and saved reports (S19).

**Custom solving, ICM and nodelocking** (S7, S8, S11, S12, S13, S15)
- Builder: prefill from a pre-solved spot; ranges painted, sliders or pasted; sizes as bb, pot %, geometric or x.
- Sizing presets: **Automatic** ("recommended for newer users"), Dynamic, Fixed (S8).
- Preflop ICM (Sept 2026): Study → Change → "Preflop ICM is Live!"; **payout presets for 8 rooms and several dozen tournaments**, editable; import stacks, antes and bounties from a hand history, then set payouts and players left; up to 9 players, 250bb, 4,096 entrants; ~1 s per spot, so changing stacks or format "doesn't require a full recalculation" (S11, S12).
- Quote (Samuel Muller): "the biggest thing about this release is efficiency" (S12).
- FT ICM library: 53,000+ sims for 200-player MTT final tables, browsed with **min/max stack filters per seat** (S13).
- Nodelocking: Set Strategy (paint hands/categories), Set Frequency (sliders; "Overwrite Unlocked" vs "Overwrite All"), Lock/Unlock; re-solve "in seconds"; **Compare Nodes** shows current vs previous solution side by side, with dropdowns for other solutions and an EV metric (S7).
- March 2026: "Single Size Solutions" added to make study easier "without navigating complex multi-size trees"; formats merged from five to two (Cash, Tournament) (S15).

**Complaints** (S16, S17, S21)
- Overwhelm: "Easy to get overwhelmed" listed as a con (S17 [Snippet]).
- Fixed library sizes may not match your game; no offline mode; trainer only covers pre-solved spots (S16).
- A feature-board post "Persist custom bet size settings in Solver (UX regression)" (S21 [Snippet, Unverified]).

### 2.2 HoldemResources Calculator (HRC)

- Desktop Java app with a free viewer mode for opening shared files (S28).
- **Progress and stopping**: the sampling window shows progress and time remaining. The Convergence Indicator (CI) measures how much preflop strategies changed recently. CI < 10 is the default, < 5 is good, 2–3 is for reference charts. "You can cancel sampling jobs at any time without losing progress" (S27).
- **Subtree sampling**: select a node, "Run Nash Calculation" from there with earlier actions fixed (S27).
- **Frequency locks**: right-click a node → Frequency Lock → target frequency or a fixed edge; keep one action unlocked; rerun with "reset regret" (S26).
- **2025–26 changes** (S24, S25):
  - "Hand: Change Equity Model": change payouts, bounties or rake while keeping the tree (Dec 2026 beta).
  - "Hands: Show Bubble Factors" with CSV copy of risk premiums (Aug 2025).
  - Node Details: LineEV with VPIP / PFR / WTSD and per-street stats (2025; in 4.1 stable, Mar 2026).
  - Numeric combo % under the hand grid (Nov 2025); "Paste Range" vs "Paste Strategy"; "Copy Strategy".
  - Structure Manager imports several files; hand-history parsers for GG, iPoker, CoinPoker; MileStone Satellite model.
  - "Hand: Export to PokerAcademy" (Mar 2026).
- **Complaints**: errors when a hand is modified while results are still calculating (S30 [Snippet]). No review read here judged HRC's UI; a PokerStrategy page says you should know ICM and Nash to get the most out of it [Snippet].
- theta already borrowed HRC's hand-setup order and node menu keys (local `theta/docs/GUI.md`).

### 2.3 ICMIZER 4

- Desktop (Windows, macOS) in public beta at the v3 price; v3 still runs in a browser (S32, S35).
- **Auto Analysis**: paste HHs or open a tournament file; it finds opens, 3-bets, calls and all-ins, builds the tree from the hand, solves it, and "ranks mistakes by EV cost"; each decision "gets a verdict and the better play" (S32, S33).
- Picking the tournament applies payouts, field size and starting stack; MTT Mode generates the stacks at other tables (S33).
- Size editing: "click a pill or type several sizes separated by commas"; quick sizes, templates, recent sizes (S33).
- Strategy View: frequencies and weights for all 169 hands; switch to "EV vs Fold or EV vs Best Other" (S33).
- Six accuracy presets for postflop buckets (up to 16,384 flop buckets); Monte Carlo up to 4-way all-ins; card bunching (S33, S35).
- Replayer: step street by street "or jump straight to your decision"; VPIP colours; "ICMIZE" opens the spot; PKO bounties shown at the table (S34).
- MTT Coach trainer with adaptive difficulty and a mobile app (S32).

### 2.4 PioSOLVER 3 (3.12, 28 Oct 2026)

- Menus regrouped "by task"; Tools menu gone; rarely used items in a Legacy submenu; shorter labels with tooltips; Settings → Menu layout → Classic keeps the old menus, and "the classic layout is not going away" (S36).
- Adaptive browser layout switches between large and small as the window resizes, keeping the selected tab; lower minimum window sizes; compact node-locking layout; splitter positions persist (S36).
- Aggregation viewer: changing size labels updates an open report at once, keeping filters, sorting and the expanded tree (S36).
- Trainer started from a later node now shows the line that led there (S36).
- Browser: Ctrl + arrows for "vertical browsing" (up/down = ranks, left/right = suits) of turn/river cards (S37).
- Node locking: select hands by grid, combos, expression or Range Explorer; sliders favour hands with the smallest EV loss (1%-of-pot similarity threshold, adjustable); lock all / selection / revert to original; "Save and Close" applies (S39).
- `pioviewer://tree/load?path=…&nodeId=…` opens a tree at a node from any document; links are local, not for sharing (S40).
- Workflow: "Build tree" → "Go"; progress about once a minute on flops; Stop when satisfied (S38).

### 2.5 GTO+

- One-click card-removal toggle; edit turn/river runouts and recalculate without re-solving the whole tree; "plot any property against any other" (S41).
- Review (Nov 2026): branch-only re-solve usually under 20 s; saved filter views; "Copy sizes to all streets"; UI "dated next to GTO Wizard's cloud dashboard"; 4–8 hours of self-teaching (S42).

### 2.6 DeepSolver

- Cloud, browser only (no mobile), heads-up postflop. "Smart Tree Builder" makes a tree "in one click" with two sizes fitted to the flop; flop and runout reports; nodelock vs GTO compare; built-in preflop ranges so you don't import your own (S43).

### 2.7 Simple Postflop (Simple Poker)

- "Building a bet tree, generated by pressing a button, will instantly calculate all possible flop variants"; the tree is then edited; strategies can be fixed during the calculation (S45).
- Local for postflop; preflop in a paid cloud because of RAM (S45). A 2021 comparison with HRC was about ranges, not UI (S46).

### 2.8 Octopi Poker

- The Sims: table size, depth 10–100bb, preflop or postflop, position, ChipEV or ICM (S48).
- **Compare Ranges**: pick a spot and view several positions side by side, adjustable count (S48).
- Postflop: Aggregate Reports, Compare Strategies, Range Maps, a visual Game Tree (S47).
- The Vault: 18,000+ pro hands (WSOP, Triton, PokerGO) with video; make your decision, then compare with the pro and the solver (S47, S48).
- Leak Analytics and an AI assistant "Ask George" (S47).
- Complaint: the library does not tell you what to study first (S47).

### 2.9 GTO Lab (no new browsing; Kevin's rule)

- One search summary: a commercial blog calls it the tournament specialist's pick with "the most advanced ICM trainer" (S49 [Snippet]).
- Kevin's notes (K1): sections Chip EV, Final Table ICM, MTT ICM, Mystery Bounty, ML ICM Engine (beta); **Compare Strats** shows two solutions side by side, which the notes call "the fastest way to show what ICM does to a range"; raises are coloured by size, not by order (salmon small → dark red big → purple all-in).

### 2.10 Mobile trainers: Postflop+, DTO, Vision

- **Postflop+**: verdict tier coloured on the chosen action; tap a cell for combos and values; works fully offline; ELO, leaderboards, hand sharing, a bug button in the toolbar. Complaints are about verdict tiers that disagree with EV (S50).
- **DTO MTT**: 100M+ claimed MTT/SNG spots, AI virtual coach, range viewer and tree navigation added recently. Complaints: rarely says why; villain's cards shown in replay (S51).
- **Vision** (Run It Once): a PLO trainer; one-click changes to boards, hands, stacks; preset boards (S52 [Snippet]).

### 2.11 New entrants 2025–2026

- **Poker Academy** (S53, S54): report builder dry-run (boards reused, remaining, estimated time) before queueing; clickable action line re-aggregates one node deeper; texture tags show board counts; a comparison row in percentage points; **lenses** restrict every number to one hand class ("no data" instead of zero); Map view tiles; **Simplify** drawer shows the bb cost of forcing one action everywhere; **Compare with…** lists top divergences between two reports; **Canvas** puts spots side by side with notes for a study group; iOS/Android apps share progress; imports HRC sims.
- **GTO Strategy** (from Odin, with Messere and Leonard): Solve / Train under time pressure / Compete on identical hands; pitched at lowering solver-UI barriers (S55).
- **PeakGTO** (PokerCoaching.com): first-login tutorial; enter actions per seat; pre-solved, answers almost immediately (S56).
- **GTO Ranges+**: a cautionary tale about moving frequencies off the action buttons into a legend (S57).
- **PokerScientist**: runout clustering (S58).

---

## 3. What users praise and complain about, across products

**Praised**
- Speed to the answer: library lookups in seconds, "updates instantly", ICM spots in ~1 s (S11, S16, S18).
- Fewer decisions up front: Automatic sizing for newcomers, one-click trees, single-size solutions (S8, S15, S43, S45).
- Side-by-side comparison: Compare Nodes, Compare Ranges, Compare Strats (S7, S48, K1).
- Hand review that starts at the costliest mistake and opens the solved spot (S5, S10, S32).

**Complained about**
- Overwhelm and "what do I study first?" (S17 [Snippet], S47).
- Old-looking desktop UIs and long self-teaching (S42).
- Settings that don't persist (S21 [Snippet]).
- Verdict labels that contradict EV (S50).
- Moving numbers away from where the eye already is (S57).
- Editing during a calculation breaks things (S30 [Snippet]).
- Pre-solved size mismatch and online-only study (S16). Two things theta, a local custom solver, can turn into strengths.

---

## 4. General modern UI patterns for a dense analytical tool

| Pattern | Guidance (source) | Poker example | Fit for theta |
|---|---|---|---|
| **Command palette** | One shortcut everywhere, every action is a command, fuzzy search with aliases, show each command's shortcut "to learn the shortcut for next time", rank by context (U2) | GTOW's J spot popup is a narrow version (S1) | theta has single-key pages and `?` (local GUI.md); a ⌘K palette would expose every operation, including those hidden in dialogs |
| **Keyboard-first navigation** | Same as above; response under 0.1 s feels like direct manipulation (U3) | GTOW 1–4 / J / P / S / W / Space (S1, S2); Pio Ctrl+arrows (S37) | theta already strong (local GUI.md) |
| **Progressive disclosure** | Defer rare options to a secondary screen; keep it to **two levels**; label the trigger; staged disclosure (wizard) only for steps with little interaction (U1) | GTOW Automatic / Dynamic / Fixed (S8); Pio Legacy submenu + Classic layout (S36); ICMIZER accuracy presets (S33) | The Quick MTT form folded HRC's wizard into sections (local GUI.md); keep two levels at most |
| **Sensible defaults / presets** | People stick with defaults; choose them by usefulness, never by list order (U7) | GTOW payout presets by room and tournament (S11); DeepSolver Smart Tree (S43) | Payout ladders exist (12.5%, WSOP 15%, pasted); add room and event presets, and VAULT's own tournaments |
| **Live recompute / preview** | Under 1 s keeps the train of thought; over 10 s needs percent-done and a way to interrupt (U3) | GTOW ICM ~1 s, so you change stacks freely (S11); Pio aggregation relabel updates live (S36); HRC CI with cancel-and-resume (S27) | Recompute preflop ICM on edit when it is fast; otherwise mark results stale rather than wrong |
| **Inspector side panel** | A right-side panel that shows the selected item's details and updates with the selection; designed empty state; collapsible (U14 [Snippet]) | GTOW hover details; Pio node-lock right panel (S1, S39) | theta's right column (hand panel, locks, ranges) is this; make it the only place for the selected node's details (bubble factors, covering) |
| **Breadcrumbs for the tree** | Show location in a hierarchy, not history; ancestors clickable, current item not a link (U5) | GTOW spot selector; Pio "line that led there" (S1, S36) | theta has the line as a breadcrumb with branch menus (local GUI.md) |
| **Undo over confirmation** | "Never use a warning when you mean undo": people click OK by habit (U4) | Pio "revert to original" (S39) | theta has undo/redo for locks and the range editor; extend it to setup edits and deletes |
| **Empty, loading and progress states** | Totally empty states confuse; say what goes here and link the action that fills it (U6); skeletons for full-page waits < 10 s, spinners 2–10 s for one module, progress bars beyond 10 s, nothing under 1 s (U9) | Poker Academy dry-run estimate before a job (S54); HRC time remaining (S27) | theta shows solve progress and memory; add first-run empty states for My hands, Reports and Library |
| **Consistent action colours** | Keep colour meaning fixed; status colours (red / orange / yellow / green) reserved for status; don't use colour for magnitude (U11, U12) | GTOW, GTO Lab: aggression ramps by size (S1, K1); verdict colours red / yellow / green (S5) | theta has one fixed action scale (local GUI.md). Keep verdict colours separate from action colours |
| **Dashboards vs workspaces** | Dashboards are single-page, at-a-glance; operational (act now) vs analytical (prompt investigation); bars and lines over pies and gauges (U12) | GTOW Practice Stats page vs the Study workspace (S9, S1) | A "My leaks" analytical dashboard that links into the Preflop and Postflop workspaces |
| **Data tables and type for data** | Freeze headers and first column; filters discoverable with a clear active state; default column order by importance (U8); tabular figures so digits align and don't jitter (U10) | GTOW table view and "filtered" row (S2) | theta already uses tabular, right-aligned numbers (local GUI.md) |
| **Review with key moments** | Eval graph, classes per move, "Next" jumps to key moments, "Retry" a mistake (U13) | GTOW Analyze, ICMIZER verdicts (S5, S33) | theta's hand review could add Next-mistake and Retry |

---

## 5. The 12 ideas most worth adopting for an MTT player's study tool

Ranked by how much time they save on the questions an MTT pro actually asks, which centre on ICM after the money,
final tables, covering vs covered, and hand review. "theta now" comes from the local `theta/docs/GUI.md`.

1. **A spot finder that answers in one step.** Type or pick "BB vs CO open, 22bb, 3 left on the FT bubble" and land on the strategy. Use a saved result or library first, and solve only if nothing is saved.
   - Who does it: GTOW's J popup and per-seat min/max stack filters for FT sims (S1, S13); Pokercode "updates instantly" (S18); PeakGTO (S56).
   - Why: most study questions are lookups. A reviewer did 20+ spots a session because nothing waits (S16).
   - theta now: a Preflop page with a Quick MTT form. Missing: one search box over saved solves and libraries, with the nearest stacks.
2. **Tournament setup from a preset or a hand history.** Pick the room or event (or a VAULT tournament) and get payouts, players left, field and other tables' stacks filled; or paste a hand and get the table.
   - Who does it: GTOW payout presets for 8 rooms and dozens of tournaments, plus HH import of stacks, antes and bounties (S11, S12); ICMIZER's tournament pick fills payouts and the field, and MTT mode generates other tables (S33); HRC Structure Manager (S24).
   - Why: ICM is only right with the real payouts. Typing ladders is the slowest step at a break.
   - theta now: standard ladders, pasted ladders, "From a hand history…", Generate stacks. Add named room and event presets and "from VAULT" as the first choice.
3. **ICM vs ChipEV (or any two solves) as a split view with a diff.** Same node, two models, cells coloured by where they differ, with the EV gap.
   - Who does it: GTOW Compare Nodes (S7); Octopi Compare Ranges (S48); GTO Lab Compare Strats (K1); HRC "Change Equity Model" keeps the tree (S24).
   - Why: "what does ICM change here?" is the core FT question. A side-by-side diff answers it at a glance.
   - theta now: "Compared with chip EV" exists. Make it a one-key toggle on every node.
4. **Risk premium and covering readout next to every ICM node.** For each player: bubble factor, risk premium, who covers whom, and the call price including RP.
   - Who does it: HRC "Show Bubble Factors" with a CSV of risk premiums (S24).
   - Why: Kevin's priority leaks are ICM stack-offs when covered. The number that explains the range should sit beside the range, not on another page.
   - theta now: a bubble-factor heat grid on the Tools page. Move a compact version into the spot's inspector panel.
5. **Live recompute with honest status.** Edit a stack or a payout and the preflop answer updates if it is fast; otherwise the old result greys with a "stale" badge and one key re-solves. Show the convergence target, and allow stop and resume without losing work.
   - Who does it: GTOW ~1 s ICM spots, "doesn't require a full recalculation" (S11); HRC CI targets, cancel without losing progress, subtree sampling (S27); NN/g limits (U3).
   - Why: what-if exploring (one more short stack, a 2nd stack behind) is how ICM intuition forms. HRC users hit errors when editing mid-solve (S30 [Snippet]).
   - theta now: progress, elapsed and remaining time, Stop, Fast vs Exact. Add stale-marking and edit-safe re-solve.
6. **Hand review as a queue of costly mistakes.** Import, sort by EV loss, then "next mistake" steps from one bad decision to the next; each one opens the solved spot prefilled; then "retry" the decision before seeing the answer.
   - Who does it: GTOW Analyze, which recommends "sorting the table by EV loss", uses red/yellow/green, has a replayer and jump-to-solution, and shows the actual size vs the nearest solution size (S5, S10); ICMIZER Auto Analysis "verdict and the better play" (S33); Chess.com key moments and Retry (U13).
   - Why: review time should go to the big ICM punts first. Retry trains the decision, not just the knowledge.
   - theta now: Import, My hands, Quick analyze (EV loss, biggest mistakes). Add Next-mistake, Retry, and the size-mismatch note.
7. **Reports built for reading.** The top row is the weighted average; a "filtered" row shows its share of all flops; cells above or below average are tinted; chart/table on one key; a hand-class lens; "Compare with…" another report; and "Drill these flops".
   - Who does it: GTOW reports (W, filtered row, highlight, jump to Practice) (S2); Poker Academy dry-run, lenses, Simplify drawer, Compare with top divergences (S54); Pio live relabel (S36).
   - Why: reports give the c-bet heuristics; "drill these" turns a finding into practice in one click.
   - theta now: a queued flop report with texture groups, Compare and Best size. Add the filtered row, lens, and Drill.
8. **Runouts as a card grid, grouped by strategy.** All 49 turns (or rivers) coloured by bet frequency or EV, sortable, with similar cards clustered ("bricks", "overcards", "flush cards").
   - Who does it: GTOW turn report (S2); PokerScientist clustering (S58); Pio Ctrl+arrow browsing (S37).
   - Why: learn which cards change the plan instead of memorising 49 strategies.
   - theta now: ← → steps through cards. Add the grid and the clusters.
9. **A trainer fed by your leaks.** Drill only close decisions, at grouped difficulty (size class, not exact size), with the option to pause after each mistake; start drills from a report filter, a hand-review mistake, or a leak; track EV loss by spot.
   - Who does it: GTOW Only Close Decisions, Grouped/Simple, pause after mistake, Stats by pot type, sortable history (S6, S9); Postflop+ verdicts on the chosen action (S50); Chess.com Retry (U13).
   - Watch out: verdicts must follow EV, or users lose trust (S50). Hide the villain's cards until showdown in replays (S51).
   - Why: the fastest way to fix a leak is repetition on exactly that spot.
   - theta now: a quiz dialog with a session score. Make it a mode with sources and stats.
10. **Simple by default, advanced on demand, at most two levels.** One-click default tree and sizes; Automatic / Standard / Custom sizing; advanced options folded; a "classic" escape hatch while the new layout settles.
    - Who does it: GTOW Automatic sizing "recommended for newer users" and Single Size Solutions (S8, S15); DeepSolver Smart Tree Builder (S43); Simple Postflop one-button tree (S45); Pio 3.12 task menus + Legacy submenu + Classic layout (S36); ICMIZER six accuracy presets (S33); NN/g (U1).
    - Why: complaints about overwhelm (S17, S47) and long learning curves (S42) are the most common across products.
    - theta now: folding sections in the Quick MTT form. Audit every page against the two-level rule.
11. **A command palette on top of the existing keys.** ⌘K lists every operation (solve, ICM twin, open from VAULT, new report, drill this, export) with its key shown, ranked by the current page.
    - Who does it: Superhuman's principles (U2); GTOW's hotkey set shows that single keys plus a spot popup work for poker (S1, S2).
    - Why: theta has a lot of features that are hard to find. A palette makes all of them reachable without learning menus, and teaches the keys.
    - theta now: single-key pages and a `?` key list; no palette found in GUI.md [Unverified: may exist elsewhere].
12. **Deep links and a study canvas.** Every node has a link (file + line + board) that opens it from notes, sims.md or the coaching doc. A canvas pins several spots side by side with notes, and any spot exports as an image.
    - Who does it: Pio `pioviewer://tree/load?…&nodeId=…` (S40); Poker Academy Canvas (S53); GTOW "download a picture of the hand" (S5).
    - Why: Kevin's study lives in notes and docs that cite exact spots. Links make every note one click from the solve, and a canvas holds covered-vs-covering or seat-vs-seat comparisons.
    - theta now: not found in GUI.md [Unverified].

**Runners-up**
- Persist the user's last sizes and settings, since GTOW users flagged the lack as a regression (S21 [Snippet]).
- An offline phone view of saved packs for live breaks (Postflop+, GTO Ranges+ offline packs; S50, S57).
- Never move frequencies off the action buttons (GTO Ranges+ complaint, S57).
- First-run empty states that say what fills each page (U6).
- A first-login tour of 4–5 steps (PeakGTO, S56).

---

## 6. Where theta already matches the field

From `theta/docs/GUI.md` (local, read for this survey):
- Keyboard-first single keys, `?` key list, ⌘↵ solve, ← → cards.
- Line as a clickable breadcrumb.
- One fixed action colour scale, most aggressive first.
- Light theme, tabular right-aligned numbers.
- Grid as the hub, and ranges never scroll.
- Quick MTT form with ladders and HH fill.
- Compare with chip EV.
- Node locks with chips and undo/redo.
- Flop report queue with estimates.
- Import, My hands and Quick analyze.
- Bubble-factor heat grid on the Tools page.
- Memory and progress shown honestly.

So the gap is mostly routing, defaults and surfacing rather than missing engines:
- answers are several steps away;
- ICM context sits on another page;
- reports and drills live in dialogs;
- there is no single search or palette.

The 12 ideas above target those gaps.

---

## 7. Sources

**GTO Wizard**
- S1 https://help.gtowizard.com/study-mode/ [Vendor]
- S2 https://help.gtowizard.com/aggregate-reports-guide/ [Vendor]
- S3 https://help.gtowizard.com/breakdown-tab/ [Vendor]
- S4 https://help.gtowizard.com/ranges-tab/ [Vendor]
- S5 https://help.gtowizard.com/how-to-use-the-hand-history-analyzer/ [Vendor]
- S6 https://help.gtowizard.com/how-to-use-the-trainer/ [Vendor]
- S7 https://help.gtowizard.com/how-to-use-nodelocking/ [Vendor]
- S8 https://help.gtowizard.com/how-to-build-custom-solutions/ [Vendor]
- S9 https://help.gtowizard.com/measure-performance/ [Vendor]
- S10 https://help.gtowizard.com/tips-and-tricks-to-study-analyzed-hands/ [Vendor]
- S11 https://www.pokerlistings.com/news/gto-wizard-introduces-preflop-icm-solving (updated 2026-10-01) [Review]
- S12 https://www.pokernews.com/news/2026/09/gto-wizard-now-comes-with-preflop-icm-solving-52401.htm (2026-09-16) [Review]
- S13 https://www.pokernews.com/news/2025/09/icm-sims-available-at-gto-wizard-49733.htm (2025-10-05) [Review]
- S14 https://www.pokernews.com/news/2025/06/gto-wizard-customizable-aggregated-reports-48758.htm (2025-06-06) [Review]
- S15 https://www.pokernews.com/news/2026/03/gto-wizard-subscription-plans-new-features-pricing-50908.htm (2026-03-31) [Review]
- S16 https://www.vip-grinders.com/poker-tools/gto-wizard-review/ (updated 2026-11-14; affiliate) [Review]
- S17 https://www.pokerlistings.com/poker-tools/trackers/gto-wizard [Snippet]
- S18 https://notpropoker.substack.com/p/poker-solvers-for-dummies-part-3 [Review] (also covers Odin, Pokercode, DTO)
- S19 https://www.pokernews.com/news/promotions/2024/12/gto-wizard-unveils-upgraded-hand-history-analyzer-47632.htm (Dec 2024) [Review]
- S20 https://www.pokernews.com/news/2025/03/gto-wizard-game-changing-feature-48276.htm (GTO Reports, 2025-03-30; cash preflop only) [Review]
- S21 https://gto-wizard.nolt.io/737 and https://gto-wizard.nolt.io/741 (feature board; page did not render) [Snippet, Unverified]

**HRC**
- S22 https://www.holdemresources.net/ [Vendor]
- S23 https://www.holdemresources.net/docs [Vendor]
- S24 https://www.holdemresources.net/news (changelog 2025–2026) [Vendor]
- S25 https://www.holdemresources.net/blog/2026-hrc-v4-1-release/ [Vendor]
- S26 https://www.holdemresources.net/docs/frequency-locks/ [Vendor]
- S27 https://www.holdemresources.net/docs/monte-carlo-sampling/ [Vendor]
- S28 https://www.holdemresources.net/docs/first-steps/ [Vendor]
- S29 https://www.pokerstrategy.com/news/content/Play-final-tables-with-confidence_128147/ (sponsored) [Snippet]
- S30 https://www.pokerstrategy.com/forum/poker-tools-1361/official-support-thread-holdemresources-calculator-213128/paged/4/ and https://tournamentpokeredge.com/forum/books-and-other-training-options/icm-2-vs-holdem-resources [Snippet]

**ICMIZER**
- S32 https://www.icmizer.com/ [Vendor]
- S33 https://www.icmizer.com/icmizer/#whatsnew [Vendor]
- S34 https://www.icmizer.com/icmizer/replayer-features/ [Vendor]
- S35 https://www.pokerstrategy.com/news/content/try-icmizer-4-for-the-same-price-as-version-3/ (2026-10-27; partner site) [Review]

**PioSOLVER**
- S36 https://piosolver.com/blog/2026-10-28-piosolver-3.12 [Vendor]
- S37 https://piosolver.com/docs/feature_overview [Vendor]
- S38 https://piosolver.com/docs/ [Vendor]
- S39 https://piosolver.com/docs/viewer/node_locking [Vendor]
- S40 https://piosolver.com/docs/viewer/uri_protocol [Vendor]

**GTO+, DeepSolver, Simple Poker**
- S41 https://www.gtoplus.com/ [Vendor]
- S42 https://www.vip-grinders.com/poker-tools/gto-review/ (GTO+ review, updated 2026-11-13; affiliate) [Review]
- S43 https://deepsolver.com/ [Vendor]
- S44 https://simplepoker.com/en [Vendor]
- S45 https://simplepoker.com/en/Solutions/Simple_Postflop [Vendor]
- S46 https://www.pokernews.com/strategy/holdemresources-calculator-simple-preflop-holdem-39096.htm (2021-05-05) [Review]

**Octopi, GTO Lab**
- S47 https://www.pokernews.com/poker-tools/octopi-poker/ (2026-10-09) [Review]
- S48 https://pokerfuse.com/latest-news/2026/2/octopi-poker-different-kind-poker-training-site/ (2026-02-11; promo code on page) [Review]
- S49 https://www.deucescracked.com/blog/best-poker-solvers-2026-gto-wizard (GTO Lab mention) [Snippet]
- K1 Kevin's poker-coach skill notes, §5.8 and §4 (local, not fetched) [Kevin notes]

**Trainers and new entrants**
- S50 https://apps.apple.com/us/app/postflop-gto-poker-trainer/id1488850006 [Store]
- S51 https://apps.apple.com/app/id1458491856 (DTO MTT) [Store]
- S52 https://www.pokernews.com/news/2020/02/run-it-once-launches-vision-pot-limit-omaha-gto-trainer-36649.htm [Snippet]
- S53 https://poker.academy/ [Vendor]
- S54 https://poker.academy/blog/post/aggregated-reports-guide (2026-09-10) [Vendor]
- S55 https://www.gamblinginsider.com/?p=166074 (GTO Strategy, updated 2026-06-09) [Review]
- S56 https://pokerfuse.com/latest-news/2025/10/introducing-peakgto-ultimate-poker-study-tool/ (2025-10-29) [Review]
- S57 https://apps.apple.com/us/app/gto-ranges-poker-solver/id6458732631 [Store]
- S58 https://www.pokerstrategy.com/?p=36626 (PokerScientist runout clustering, updated 2026-02-21) [Review]

**General UI**
- U1 https://www.nngroup.com/articles/progressive-disclosure/
- U2 https://blog.superhuman.com/how-to-build-a-remarkable-command-palette/
- U3 https://www.nngroup.com/articles/response-times-3-important-limits/
- U4 https://alistapart.com/article/neveruseawarning/ (Aza Raskin, 2007)
- U5 https://www.nngroup.com/articles/breadcrumbs/
- U6 https://www.nngroup.com/articles/empty-state-interface-design/
- U7 https://www.nngroup.com/articles/the-power-of-defaults/
- U8 https://www.nngroup.com/articles/data-tables/
- U9 https://www.nngroup.com/articles/skeleton-screens/
- U10 https://developer.mozilla.org/en-US/docs/Web/CSS/font-variant-numeric
- U11 https://carbondesignsystem.com/data-visualization/color-palettes/
- U12 https://www.nngroup.com/articles/dashboards-preattentive/
- U13 https://support.chess.com/en/articles/8584089-how-does-game-review-work
- U14 https://developer.apple.com/design/human-interface-guidelines/panels and https://marioaguzman.github.io/design/inspectorguidelines (inspector pattern) [Snippet]

**Local**
- `/Users/kkhuong/Code/theta/docs/GUI.md` (theta's current GUI, read for §5 "theta now" and §6)

## 8. Unverified or weak items

- GTOW "easy to get overwhelmed", "Great UI" (S17): search summary only.
- GTOW bet-size settings not persisted (S21): the feature-board page didn't render.
- HRC errors when editing during a calculation, and "most prefer HRC" (S30): old forum posts seen only as snippets.
- HRC accuracy praise (S29): a sponsored partner article, snippet only.
- GTO Lab (S49, K1): no browsing allowed. Claims come from one snippet and Kevin's own notes.
- Vision hold'em version: not confirmed (S52).
- No independent hands-on UI reviews were found for HRC, DeepSolver, Simple Postflop or ICMIZER 4. Their rows rest on vendor pages.
- Times to answer are vendor claims (DeepSolver, Simple, Poker Academy), one reviewer's rig (GTO+), or not published (HRC, ICMIZER, Octopi). None were measured here.
- "theta now" notes cover only what `docs/GUI.md` says. A feature missing from that file may still exist (command palette, deep links).
