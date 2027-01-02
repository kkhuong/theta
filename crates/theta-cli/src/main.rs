//! Command-line front end. Flags are turned into the JSON arguments of an
//! `theta-api` operation; nothing is computed here. Every command prints
//! human-readable text, or one JSON object with `--json`. Errors go to stderr
//! with a non-zero exit code.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use clap::{Parser, Subcommand};

/// mimalloc: faster than the system allocator for the many small allocations of tree
/// building and reports; what is computed does not depend on it.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
use serde_json::{json, Value};

#[derive(Parser)]
#[command(
    name = "theta",
    // Help and errors say `theta` on every OS (clap took the file name: `theta.exe` on Windows, 2026-12-18).
    bin_name = "theta",
    about = "theta, an open-source poker solver: preflop, ICM and FGS (an HRC 4.1 port) and exact 2-way postflop (Pio-style)",
    after_help = "Environment: THETA_THREADS (default threads for --threads 0; unset: the tuned value, else every core), THETA_MEMORY_MB (default memory \
                  limit; unset: the memory available), THETA_DATA_DIR (data tables), THETA_TUNE=off (no speed tuning), \
                  THETA_TUNING_FILE (where `theta tune` saves the speed settings), THETA_TABLE_CACHE=off / THETA_TABLE_CACHE_DIR \
                  (the decoded preflop tables shared between processes; default `tables/` in theta's cache directory)."
)]
struct Cli {
    /// Print a JSON object instead of text.
    #[arg(long, global = true)]
    json: bool,
    /// Do not measure the speed settings before the first solve on this machine (the built-in
    /// defaults, or the tuning file if there is one); THETA_TUNE=off also ignores the file.
    #[arg(long, global = true)]
    no_tune: bool,
    /// Replace the files the command writes where there are some; without it an export asks first.
    #[arg(long, global = true)]
    replace: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Parse a range and show its size and canonical notation.
    Range {
        /// Range in HRC notation, e.g. "22+, A2s+, KTo+".
        range: String,
        /// Bring the range to this share of all hands (0 to 1) by a ranking, as HRC's range editor does;
        /// `theta range "" --fill 0.15` is the top 15%.
        #[arg(long)]
        fill: Option<f64>,
        /// With --fill: as HRC's slider, whole hand classes added to or removed from the given range.
        #[arg(long, requires = "fill")]
        slider: bool,
        /// With --fill: a JSON array of 169 values (null for none) to rank by instead of HRC's sklansky.range.
        #[arg(long, requires = "fill")]
        ranking: Option<String>,
    },
    /// Preflop all-in equity of one range against another, or of three ranges.
    Equity {
        hero: String,
        villain: String,
        /// A third range: three-way equity.
        third: Option<String>,
        /// Also list the equity of every hero hand class.
        #[arg(long)]
        by_hand: bool,
    },
    /// Malmuth-Harville ICM equity for each stack.
    Icm {
        /// Stacks in chips, comma separated.
        #[arg(long, value_delimiter = ',', required = true)]
        stacks: Vec<f64>,
        /// Prizes from first place down, comma separated.
        #[arg(long, value_delimiter = ',', required = true)]
        payouts: Vec<f64>,
    },
    /// Rank a seven-card hand (higher is stronger).
    Eval {
        /// Seven cards, e.g. "AsKsQsJsTs2c3d".
        cards: String,
    },
    /// Solve a hand for a Nash equilibrium: push/fold by default; raise/call trees, Monte Carlo and postflop with options.
    Nash(NashArgs),
    /// List tournament structures: HRC's built-in ones, or those of a library file.
    Structures {
        /// A structure library file (HRC's structuredata/custom.json); HRC's own structures without it.
        file: Option<String>,
    },
    /// Check one tournament structure and show its payouts.
    Structure {
        /// Prizes ("50,30,20"), a built-in structure ("STT Full/50/30/20"), or JSON (HRC's form or SharkScope's).
        structure: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, value_parser = ["none", "ko", "pko"])]
        bounty_type: Option<String>,
        /// With --bounty-type ko: the bounty on every player.
        #[arg(long)]
        bounty: Option<f64>,
        /// With --bounty-type pko: share of a bounty that is paid out.
        #[arg(long)]
        progressive_factor: Option<f64>,
        /// Chips in play in the whole tournament.
        #[arg(long)]
        chips: Option<f64>,
        /// Add the structure to this library file.
        #[arg(long)]
        save_to: Option<String>,
    },
    /// List the ranges of a ranges library file (HRC's rangesdata/custom.json); --add saves one.
    Ranges {
        file: String,
        /// Name and range to add, e.g. --add "6max/UTG open" "22+, ATs+".
        #[arg(long, num_args = 2, value_names = ["NAME", "RANGE"])]
        add: Vec<String>,
    },
    /// Open a .hrcz or .theta file saved by HRC or by `nash --save`.
    Load {
        file: String,
        /// Deals to sample (enumerated engine: iterations to run) on top of what the file has.
        #[arg(long, default_value_t = 0)]
        iterations: u64,
        /// Deal until the hand has settled, as `nash --engine mc` does without --iterations.
        #[arg(long, conflicts_with = "iterations")]
        until_settled: bool,
        /// 1 gives a repeatable run, 0 = THETA_THREADS, else the tuned value (theta tune), else every core.
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Default: pruned. For a Monte Carlo hand only.
        #[arg(long, value_parser = ["plain", "explore", "pruned"])]
        sampling: Option<String>,
        /// With --threads 1: exact generator state, four integers.
        #[arg(long, value_delimiter = ',')]
        rng_state: Vec<u64>,
        /// Default: the seed the hand was solved with, where its file says it, else 1.
        #[arg(long)]
        seed: Option<u64>,
        /// Include per-class strategies and end nodes.
        #[arg(long)]
        full: bool,
        /// Write the hand, with what was added, to this file.
        #[arg(long)]
        save: Option<String>,
        /// Show the file's contents unprocessed.
        #[arg(long)]
        raw: bool,
        /// A postflop calculation: later board cards ("2c" or "2c 5d") to show its strategies on.
        #[arg(long)]
        runout: Option<String>,
        /// Show only the node with this id, read through the file's index.
        #[arg(long)]
        node: Option<usize>,
        #[command(flatten)]
        more: MoreArgs,
    },
    /// Convert a saved hand between HRC's .hrcz and theta's .theta (the output's extension decides).
    Convert {
        input: String,
        output: String,
        /// For .theta: f32 (lossless, default) or strategy16 (average strategies in 16 bits, for viewing).
        #[arg(long, value_parser = ["f32", "strategy16"])]
        precision: Option<String>,
        /// For .theta: zstd level of the node chunks (default 3).
        #[arg(long)]
        level: Option<i32>,
    },
    /// Create a postflop calculation from a decision of a saved hand.
    SubtreeFrom {
        /// The saved hand (.hrcz).
        file: String,
        /// The decision to start at: its position among the decisions or its path, e.g. "R250, C".
        #[arg(long)]
        node: String,
        /// The board on the decision's street.
        #[arg(long)]
        board: String,
        /// Decimals kept of the range weights copied over (HRC's "Round Range Weights").
        #[arg(long, default_value_t = 2)]
        round: usize,
        #[arg(long)]
        runout: Option<String>,
        #[arg(long, value_parser = ["push-fold", "simple", "general"], default_value = "push-fold")]
        tree: String,
        #[arg(long)]
        tree_settings: Option<String>,
        #[arg(long, value_name = "FILE.js", conflicts_with_all = ["tree", "postflop", "postflop_settings"])]
        tree_script: Option<String>,
        #[arg(long, value_parser = ["off", "basic", "general"], default_value = "basic")]
        postflop: String,
        #[arg(long)]
        postflop_settings: Option<String>,
        #[arg(long, value_parser = ["auto", "plain", "check_down", "fold_tree", "fold"], default_value = "auto")]
        check_nodes: String,
        #[arg(long)]
        max_active: Option<usize>,
        #[arg(long)]
        abstraction: Option<String>,
        #[arg(long)]
        iterations: Option<u64>,
        /// 1 gives a repeatable run, 0 = THETA_THREADS, else the tuned value (theta tune), else every core.
        #[arg(long, default_value_t = 0)]
        threads: usize,
        #[arg(long, value_parser = ["plain", "explore", "pruned"], default_value = "pruned")]
        sampling: String,
        #[arg(long, value_delimiter = ',')]
        rng_state: Vec<u64>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long)]
        full: bool,
        #[arg(long)]
        save: Option<String>,
        #[arg(long)]
        target_ci: Option<f64>,
        #[arg(long, default_value_t = 0)]
        ci_interval: u64,
        #[arg(long)]
        save_viewer: Option<String>,
    },
    /// Read a hand-history file: the hands with stacks in action order, blinds and the hero's cards.
    Import {
        /// Hand-history file of any supported site ("-" reads standard input).
        file: String,
        /// With --json: include the text of every hand.
        #[arg(long)]
        with_text: bool,
    },
    /// Review the hero's push-or-fold decisions in a hand-history file against Nash ranges (HRC's Quick Analyze).
    Review {
        /// Hand-history file of any supported site ("-" reads standard input).
        file: String,
        /// ICM prizes from first place down.
        #[arg(long, value_delimiter = ',', required = true)]
        icm: Vec<f64>,
        /// Knockout bounty on every player, in the unit of the prizes.
        #[arg(long, default_value_t = 0.0)]
        bounty: f64,
        /// Skip hands with an effective stack deeper than this many big blinds.
        #[arg(long, default_value_t = 10.0)]
        max_bb: f64,
        /// Also review hands in which somebody acted twice preflop or there was action after the flop.
        #[arg(long)]
        loose: bool,
        /// Give EQDiff in the unit of the prizes instead of as a share of the prizes in play.
        #[arg(long)]
        absolute: bool,
        /// EQDiff below this many percent is a warning.
        #[arg(long, default_value_t = 0.1, allow_hyphen_values = true)]
        warning: f64,
        /// EQDiff below this many percent is a mistake.
        #[arg(long, default_value_t = -0.2, allow_hyphen_values = true)]
        mistake: f64,
        /// With --json: include the range and the equity differences per hand class.
        #[arg(long)]
        full: bool,
    },
    /// HRC's Pio export: a 2-way pot at the flop of a saved hand, as JSON for a postflop solver.
    PioExport {
        /// An .hrcz file of a hand solved from before the flop, or its viewer save (.hrcv).
        file: String,
        /// The node: its actions as the tree lists them ("R250, C150") or its index.
        #[arg(long)]
        node: Option<String>,
        /// Without --node: list the nodes that can be exported.
        #[arg(long)]
        all: bool,
        /// Write the export to this file.
        #[arg(long)]
        out: Option<String>,
    },
    /// Play hands from a solved Monte Carlo hand and write them as PokerStars hand histories.
    Histories {
        /// An .hrcz file (`theta nash --engine mc .. --save`, or HRC's own).
        file: String,
        /// Number of hands.
        #[arg(long, default_value_t = 100)]
        hands: u64,
        /// Hands per text file of the archive.
        #[arg(long, default_value_t = 5000)]
        batch: u64,
        /// Default: cash for a raked chip-EV hand, else tournament.
        #[arg(long, value_parser = ["tournament", "cash"])]
        format: Option<String>,
        /// Put before every position name to make the player names (HRC puts HRC| there).
        #[arg(long, default_value = "")]
        prefix: String,
        /// Put after every position name.
        #[arg(long, default_value = "")]
        postfix: String,
        /// Write a zip archive (1.txt, 2.txt, ..) here instead of printing the hands.
        #[arg(long)]
        out: Option<String>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Exact generator state for the first file, four integers.
        #[arg(long, value_delimiter = ',')]
        rng_state: Vec<u64>,
        /// Threads that play and write whole files; 0 = THETA_THREADS, else all cores. The output does not depend on it.
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Number of the first hand (default: from the clock, as HRC).
        #[arg(long)]
        first_hand: Option<i64>,
        /// Tournament number base (default: the time in milliseconds, as HRC).
        #[arg(long)]
        tournament: Option<i64>,
        /// Time for the headers, like "2026/01/02 03:04:05 UTC" (default: now).
        #[arg(long)]
        date: Option<String>,
        /// Only hands that get to this decision (its path, or its position among the decisions).
        #[arg(long, default_value = "")]
        from: String,
        /// Board cards every hand gets: three to five cards, like As9c7h.
        #[arg(long)]
        board: Option<String>,
    },
    /// Sample the lines below a decision of a solved Monte Carlo hand: results per action, c-bet and probe frequencies.
    LineStats {
        /// An .hrcz file (`theta nash --engine mc .. --save`, or HRC's own).
        file: String,
        /// The decision: its path, or its position among the decisions (default: the first).
        #[arg(long, default_value = "")]
        node: String,
        /// Board cards every hand gets; needed up to the street of a decision after the flop.
        #[arg(long)]
        board: Option<String>,
        /// Hands to deal and play.
        #[arg(long, default_value_t = 100000)]
        hands: u64,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Exact xoshiro256** state (four numbers), to reproduce a run of HRC's classes.
        #[arg(long, value_delimiter = ',')]
        rng_state: Vec<u64>,
        /// Threads, each with its own random stream; 0 = THETA_THREADS, else all cores; 1 = the run that reproduces HRC's.
        #[arg(long, default_value_t = 1)]
        threads: usize,
        /// Seat (0 = first to act) whose results and statistics are shown; default: the player to act.
        #[arg(long)]
        player: Option<usize>,
        /// Count only hands in which this action of the decision (index from 0) was taken.
        #[arg(long)]
        scope: Option<usize>,
        /// Unit of the results; base is chips or prize money as they are.
        #[arg(long, default_value = "table_equity", value_parser = ["table_equity", "regular_prizes", "base"])]
        display: String,
    },
    /// The cards left in the deck after the actions that lead to a node (HRC's "Bunching" tab).
    Bunching {
        /// An .hrcz file (`theta nash --engine mc .. --save`, or HRC's own).
        file: String,
        /// A decision: its path, or its position among the decisions (default: the first).
        #[arg(long, default_value = "")]
        node: String,
        /// Index of an action of that decision, to end the line with it.
        #[arg(long)]
        action: Option<usize>,
        /// Samples to draw.
        #[arg(long, default_value_t = 1000000)]
        samples: u64,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Exact xoshiro256** state (four numbers), to reproduce a run of HRC's classes.
        #[arg(long, value_delimiter = ',')]
        rng_state: Vec<u64>,
        /// Threads, each with its own random stream; 0 = THETA_THREADS, else all cores; 1 = the run that reproduces HRC's.
        #[arg(long, default_value_t = 1)]
        threads: usize,
    },
    /// HRC's bubble factors: what losing an all-in costs against what winning it gains, for every pair of players.
    Bubble {
        /// A saved hand (.hrcz or .hrcv) to take stacks and equity model from; or give --stacks and --icm.
        file: Option<String>,
        /// Stacks in chips, in action order ending with the blinds.
        #[arg(long, value_delimiter = ',')]
        stacks: Vec<f64>,
        /// Prizes from first place down.
        #[arg(long, value_delimiter = ',')]
        icm: Vec<f64>,
        /// Knockout tournament with this bounty on every player.
        #[arg(long)]
        bounty: Option<f64>,
        /// Progressive knockout: the current bounty on each player in seat order.
        #[arg(long, value_delimiter = ',', conflicts_with = "bounty")]
        pko: Vec<f64>,
        /// With --pko: share of a busted player's bounty that is paid out.
        #[arg(long, default_value_t = 0.5)]
        pko_factor: f64,
        /// Stacks at the other tables, in chips. Switches to MTT ICM.
        #[arg(long, value_delimiter = ',')]
        mtt_others: Vec<f64>,
        /// With --mtt-others and --pko: average bounty on the players at the other tables.
        #[arg(long, default_value_t = 0.0)]
        other_bounty: f64,
        /// The small blind is dead.
        #[arg(long)]
        skip_sb: bool,
        /// Blinds move so that nobody misses one.
        #[arg(long)]
        moving_button: bool,
    },
    /// HRC's "Export to JSON" of a saved Monte Carlo hand or a viewer save: settings, equity and one file per decision.
    JsonExport {
        /// An .hrcz file (`theta nash --engine mc .. --save`, or HRC's own) or a viewer save (.hrcv).
        file: String,
        /// Write the archive (a zip; with --format text, the text) here instead of printing the contents.
        #[arg(long)]
        out: Option<String>,
        /// all, depth (at most --depth actions deep), through (lines through --node), selected (exactly --nodes).
        #[arg(long, default_value = "all", value_parser = ["all", "depth", "through", "selected"])]
        scope: String,
        /// With --scope depth or through; 0 is no limit.
        #[arg(long, default_value_t = 0)]
        depth: usize,
        /// With --scope through: a decision, by path or position among the decisions.
        #[arg(long)]
        node: Option<String>,
        /// With --scope selected: decisions, by path or position; repeat the option.
        #[arg(long = "nodes")]
        nodes: Vec<String>,
        /// HRC's node filter in percent: lines are cut at an action played with less than this share of hands.
        #[arg(long, default_value_t = 0.1)]
        threshold: f64,
        /// Pretty-print the JSON.
        #[arg(long)]
        pretty: bool,
        /// Board cards, for decisions after the flop.
        #[arg(long)]
        board: Option<String>,
        /// json: the archive; text: HRC's plain-text list of the preflop ranges.
        #[arg(long, default_value = "json", value_parser = ["json", "text"])]
        format: String,
        /// The unit of the EVs of a tournament hand.
        #[arg(long, default_value = "table_equity", value_parser = ["table_equity", "regular_prizes"])]
        display: String,
    },
    /// 2-way postflop, exact: solve a spot, read nodes, lock a node (operations postflop_*).
    Postflop {
        #[command(subcommand)]
        action: PostflopAction,
    },
    /// A range from GTO Wizard: --text, --combos (a file of 1326 numbers), or --file with --line and --actor.
    GtowRange {
        #[arg(long)]
        text: Option<String>,
        /// A file with 1326 numbers (JSON array or separated by spaces/commas), GTO Wizard's combo order.
        #[arg(long)]
        combos: Option<String>,
        /// A saved GTO Wizard tree (kk/1 JSON).
        #[arg(long)]
        file: Option<String>,
        #[arg(long)]
        line: Option<String>,
        #[arg(long)]
        actor: Option<String>,
    },
    /// Run PioSOLVER UPI commands read from stdin (or --commands), as theta-upi does, through the API.
    Upi {
        /// The commands, one per line, instead of stdin.
        #[arg(long)]
        commands: Option<String>,
    },
    /// Run any operation with JSON arguments, as the HTTP API and MCP server do.
    Call {
        /// Operation name; `theta ops` lists them.
        operation: String,
        /// Arguments as a JSON object, or `@file` to read them from a file.
        #[arg(default_value = "{}")]
        arguments: String,
    },
    /// List the operations, or show the arguments of one; with --json, as JSON Schema.
    Ops {
        /// An operation ("nash") or one of its arguments ("nash.equity", "nash.equity.bounty"): what it takes.
        topic: Option<String>,
        /// Print the operation reference in Markdown (docs/operations.md) instead.
        #[arg(long, conflicts_with = "topic")]
        markdown: bool,
    },
    /// Fast packs (docs/USAGE.md, "Fast packs"): spots solved ahead of time (overnight) into the solve cache, so
    /// a tournament break's questions answer at once. ACTION: list, show, status, run, clear.
    FastPack {
        #[arg(default_value = "list", value_parser = ["list", "show", "status", "run", "clear"])]
        action: String,
        /// A built-in pack's name (mtt-40bb, the default) or a .json pack file.
        pack: Option<String>,
        /// run: at most this many spots.
        #[arg(long)]
        limit: Option<usize>,
        /// run: report progress on stderr.
        #[arg(long)]
        progress: bool,
    },
    /// The solve cache on disk (docs/USAGE.md, "Solve cache"): its size and place, or empty it.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Player models (docs/reference/models.md): list, show, copy, delete, or build one from VAULT.
    Models {
        #[command(subcommand)]
        action: ModelsAction,
    },
    /// The leaf-net data fleet (theta/datagen/README.md, docs/USAGE.md "Leaf-net data fleet"): list the mixes,
    /// draw spots, validate records, run a worker.
    Datagen {
        #[command(subcommand)]
        action: DatagenAction,
    },
    /// Measure the speed settings of this machine and save them (docs/USAGE.md §15, "Auto-tuning").
    Tune {
        /// The short profile (~15 s; what runs before the first solve).
        #[arg(long, conflicts_with = "thorough")]
        quick: bool,
        /// The long profile (several minutes: more candidates, repeats and tree classes).
        #[arg(long)]
        thorough: bool,
        /// Print the tuning file and every setting's value and source; measures nothing.
        #[arg(long)]
        show: bool,
        /// Delete the tuning file.
        #[arg(long)]
        reset: bool,
        /// Measure and report, but do not write the file.
        #[arg(long)]
        no_save: bool,
    },
    /// Play heads-up no-limit hold'em against theta in the terminal (Play vs theta; docs/reference/play.md).
    /// Moves: f (fold), x (check), c (call), b <bb> (bet or raise to that total), a (all-in), d (deal the
    /// next hand), r [hand] (review), s (session stats), p / u (pause / resume a tournament), q (quit).
    /// Study and sparring only.
    Play {
        /// Effective stack in big blinds (10 to 200).
        #[arg(long, default_value_t = 100.0)]
        stack: f64,
        /// Ante: none (blinds 0.5/1bb), online (0.125bb from each player), live (1bb big-blind ante,
        /// posted after the blind); always from the stack. --ante-bb sets a custom one instead. One of the two has to be
        /// given, except with --structure and --resume.
        #[arg(long, required_unless_present_any = ["ante_bb", "structure", "resume"])]
        ante: Option<String>,
        /// Custom ante per poster in big blinds (with --ante-type and --ante-mode).
        #[arg(long)]
        ante_bb: Option<f64>,
        /// Custom ante: regular (both post), bb (BB ante, posted after the blind) or bb-ante-first (BB ante
        /// before the blind; differs only when the big blind is short of blind + ante). Needed with an ante above 0.
        #[arg(long)]
        ante_type: Option<String>,
        /// Custom ante: from_stack or on_top.
        #[arg(long, default_value = "from_stack")]
        ante_mode: String,
        /// theta's thinking time per decision, ms.
        #[arg(long, default_value_t = 10_000)]
        time_ms: u64,
        #[arg(long)]
        seed: Option<u64>,
        /// Continue a stored session by its id.
        #[arg(long)]
        resume: Option<String>,
        /// Tournament mode (heads-up freezeout): a preset (turbo, hyper, live) or a file with the
        /// levels (.json: play_new's tournament object or a list of levels; .csv: sb,bb,ante,ante_type).
        #[arg(long)]
        structure: Option<String>,
        /// Tournament: starting stack in chips (default: the preset's).
        #[arg(long)]
        starting_stack: Option<i64>,
        /// Tournament: level length in minutes (wall clock).
        #[arg(long)]
        level_minutes: Option<f64>,
        /// Tournament: level length in hands.
        #[arg(long)]
        level_hands: Option<u32>,
        /// How theta answers bet sizes its solve lacks: resolve (safe, default), refined, unsafe.
        #[arg(long)]
        resolve: Option<String>,
        /// When theta's solves are exact enough: largest-gain (every player's mistake within the target) or mean-gain (their average).
        #[arg(long, value_parser = ["largest-gain", "mean-gain"])]
        accuracy_of: Option<String>,
    },
    /// Print the program's version: the number in version.txt when it was built (README, "Updates").
    Version,
    /// Check for a newer version of the program, or install it.
    Update {
        #[command(subcommand)]
        action: UpdateAction,
    },
}

#[derive(Subcommand)]
enum ModelsAction {
    /// The presets and the saved models, with how many numbers are measured or estimated.
    List,
    /// One model: every number with its evidence.
    Show { name: String },
    /// Copy a model (a preset too) under a new name, to edit it.
    Copy { from: String, to: String },
    /// Delete a saved model.
    Delete { name: String },
    /// Save a profile from a JSON file (model_save; --overwrite to edit an existing one).
    Save {
        name: String,
        /// The profile, as JSON (see docs/reference/models.md).
        file: String,
        #[arg(long)]
        overwrite: bool,
    },
    /// Build a model from VAULT (read-only): one player, or every opponent when --player is left out.
    Vault {
        #[arg(long)]
        player: Option<String>,
        #[arg(long)]
        site: Option<String>,
        /// mtt or cash.
        #[arg(long)]
        format: Option<String>,
        /// NORMAL, SAT, PKO ... (VAULT's tournament type).
        #[arg(long)]
        tour_type: Option<String>,
        /// Hands on or after this date (YYYY-MM-DD).
        #[arg(long)]
        since: Option<String>,
        /// Leave out numbers seen fewer times (default 20).
        #[arg(long)]
        min_n: Option<u64>,
        /// Save it as a model of this name.
        #[arg(long)]
        save: Option<String>,
        /// VAULT's database file (default: VAULT_DB or VAULT's own place).
        #[arg(long)]
        db: Option<String>,
        /// Leave out the raise corrections (by raiser, size faced, stack and hand; profile version 2).
        #[arg(long)]
        no_corrections: bool,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Entries, bytes, the size limit (THETA_CACHE_MB) and the directory (THETA_CACHE_DIR).
    Stats,
    /// Remove every entry.
    Clear,
}

#[derive(Subcommand)]
enum PostflopAction {
    /// Solve a spot. Ranges in Pio ("AA,KK:0.5,AhKh") or HRC notation; sizes in % of the pot.
    Solve {
        /// 3 to 5 cards, e.g. Kh7d2c.
        #[arg(long)]
        board: String,
        #[arg(long)]
        pot: f64,
        /// Effective stack behind.
        #[arg(long)]
        stack: f64,
        /// The small blind in chips (default 0.5, or half of --big-blind).
        #[arg(long, requires = "big_blind")]
        small_blind: Option<f64>,
        /// The big blind in chips (default 1): what a chip is worth, e.g. --small-blind 1 --big-blind 3.
        #[arg(long)]
        big_blind: Option<f64>,
        /// The ante in chips (0: none). --save needs it, and so do fgs and continuation, which play the next hands with it.
        #[arg(long)]
        ante: Option<f64>,
        /// Who posts the ante, needed with one above 0: regular (every player), bb-ante-first or bb-blind-first.
        #[arg(long, requires = "ante")]
        ante_type: Option<String>,
        /// OOP's range: Pio or HRC text, or JSON such as '{"gtow":{"file":"tree.json","line":"R-C","actor":"BB"}}'.
        #[arg(long)]
        oop: String,
        #[arg(long)]
        ip: String,
        /// Bet sizes on every street for both players, e.g. "33,75" (default 33,75).
        #[arg(long)]
        bet: Option<String>,
        /// Raise sizes (% of the pot after calling), e.g. "60,a" (default 60).
        #[arg(long)]
        raise: Option<String>,
        /// Full bet-size settings as JSON (postflop_solve's bets), e.g. '{"flop":{"bet":"33"},"ip":{"flop":{"bet":"33,75"}}}'.
        #[arg(long)]
        bets: Option<String>,
        #[arg(long)]
        cap: Option<u32>,
        #[arg(long)]
        allin_threshold: Option<f64>,
        /// Rake as a share of the pot, e.g. 0.05.
        #[arg(long)]
        rake: Option<f64>,
        /// Rake cap per hand, in chips.
        #[arg(long, requires = "rake")]
        rake_cap: Option<f64>,
        /// A live cash game preset (wa-1-3, wa-3-5-10): blinds, rake and betting limits.
        #[arg(long)]
        cash: Option<String>,
        /// Largest bet, and largest raise increment, in chips (live caps: larger sizes become the cap).
        #[arg(long)]
        max_bet: Option<f64>,
        /// Raises after the opening bet on each street.
        #[arg(long)]
        max_raises: Option<u32>,
        /// How final stacks are valued, nash's equity JSON: '{"model":"icm","payouts":[50,30,20]}', mtt_icm, fgs,
        /// satellite, with bounty (knockout, progressive). Values are then in payout units.
        #[arg(long)]
        equity: Option<String>,
        /// The table for --equity, JSON: '{"stacks":[1000,2000],"other_stacks":[1500]}'. fgs with three or more players
        /// needs the seating: '{"table_stacks":[1500,2000,500,1000],"seats":[3,1]}' (preflop order, the big
        /// blind last; the places of OOP and IP, from 0), and --small-blind, --big-blind and --ante for the next hands.
        #[arg(long)]
        table: Option<String>,
        /// The bunching effect (the players who folded before the flop held weaker cards than random): marginal (the
        /// default where the folded players are known: ranges from one saved GTO Wizard line, --in-pot, or JSON here),
        /// separable (~5x the time, CPU), exact (turns and rivers), none, or postflop_solve's bunching as JSON.
        #[arg(long)]
        bunching: Option<String>,
        /// The two seats in the pot, e.g. BTN,BB: the others folded as in theta's 8-max charts (with --depth-bb).
        #[arg(long, requires = "depth_bb")]
        in_pot: Option<String>,
        /// With --in-pot: the effective stack before the flop, in big blinds (the nearest chart: 10 to 100).
        #[arg(long, requires = "in_pot")]
        depth_bb: Option<f64>,
        /// With --in-pot: the players dealt in, 2 to 9 (default 8).
        #[arg(long, requires = "in_pot")]
        players: Option<u32>,
        /// Target exploitability, % of the pot (default 0.05 on a flop, 0.5 on a turn or river; --mode fast: 1.5).
        #[arg(long)]
        accuracy: Option<f64>,
        /// What the accuracy is held against: largest-gain (every player's mistake) or mean-gain (the average of the two, the
        /// rule until 2026-12-28).
        #[arg(long, value_parser = ["largest-gain", "mean-gain"])]
        accuracy_of: Option<String>,
        /// Stop after this many iterations (default 2000 on a flop, 1200 on a turn or river).
        #[arg(long)]
        max_iterations: Option<u64>,
        /// Study mode: default (exact, the default) or fast (1.5 % of the pot or 60 s, a simpler tree when the
        /// full one would not make it; the result says the accuracy reached). docs/USAGE.md, "Fast mode and Default mode".
        #[arg(long, value_parser = ["default", "fast"])]
        mode: Option<String>,
        /// Stop after this many seconds even if --accuracy is not reached (--mode fast: 60).
        #[arg(long)]
        time_limit: Option<f64>,
        /// 0: THETA_THREADS, else every core.
        #[arg(long, default_value_t = 0)]
        threads: u32,
        /// Where theta's kernel iterates: auto (measured by theta tune), cpu, gpu, both (the CPU and the GPU on one
        /// solve), or gpu_only (the GPU or an error). One that cannot run falls back with the reason (run.device_note).
        #[arg(long, value_parser = ["auto", "cpu", "gpu", "gpu_only", "both"])]
        device: Option<String>,
        /// Refuse a tree above this many MB (default: THETA_MEMORY_MB, else the memory available).
        #[arg(long)]
        memory_mb: Option<f64>,
        /// Save the solved tree and its settings in one file (.theta), with its --ante.
        #[arg(long)]
        save: Option<String>,
        /// Include every hand at the root.
        #[arg(long)]
        hands: bool,
        /// Only report the memory and time the solve needs (estimate first).
        #[arg(long)]
        estimate_only: bool,
        /// Report progress on stderr.
        #[arg(long)]
        progress: bool,
    },
    /// Show a node of a saved tree: "check, bet 33, call, Ah" or a Pio path.
    Node {
        file: String,
        #[arg(long, default_value = "")]
        line: String,
        #[arg(long)]
        hands: bool,
        /// Solve again from the saved settings (exact) instead of reading the 16-bit strategies.
        #[arg(long)]
        resolve: bool,
    },
    /// Lock a decision of a saved tree and solve again; --save writes the result.
    Lock {
        file: String,
        #[arg(long, default_value = "")]
        line: String,
        /// Frequencies per "all", class or hand, as JSON: '{"all":[0,1],"AA":[1,0]}'. Absent: as solved.
        #[arg(long)]
        strategy: Option<String>,
        /// Solve until the mistakes are at most this % of the pot (default: what the file was solved to).
        #[arg(long)]
        accuracy: Option<f64>,
        /// largest-gain or mean-gain, as in `postflop solve` (default: as the file was solved).
        #[arg(long, value_parser = ["largest-gain", "mean-gain"])]
        accuracy_of: Option<String>,
        /// Iterations of each solve at most (default the file's own limit, at least 2000 on a flop, 1200 on a turn or river).
        #[arg(long)]
        max_iterations: Option<u64>,
        /// Solve the saved spot again from its settings before locking (exact).
        #[arg(long)]
        resolve: bool,
        /// Earlier play kept as solved: none (the whole hand re-solves), line, player or streets (Pio's lock_up_to).
        #[arg(long)]
        earlier: Option<String>,
        /// The same nodelock on every turn and river card (Pio's lock_line).
        #[arg(long)]
        all_runouts: bool,
        /// Nodelock only the hands named in --strategy (Pio's combo_lock_node).
        #[arg(long)]
        partial: bool,
        #[arg(long)]
        save: Option<String>,
    },
    /// Exploit ladder at a decision of a saved tree (postflop_ladder): lock a leak in steps and solve each again.
    Ladder {
        file: String,
        #[arg(long, default_value = "")]
        line: String,
        /// overfold, overcall, underbluff or passive.
        #[arg(long, default_value = "overfold")]
        leak: String,
        /// Points of the range per step, e.g. 5,10,20.
        #[arg(long, value_delimiter = ',', default_value = "5,10,20")]
        steps: Vec<f64>,
        /// Solve until the mistakes are at most this % of the pot (default: what the file was solved to).
        #[arg(long)]
        accuracy: Option<f64>,
        /// largest-gain or mean-gain, as in `postflop solve` (default: as the file was solved).
        #[arg(long, value_parser = ["largest-gain", "mean-gain"])]
        accuracy_of: Option<String>,
        /// Iterations of each solve at most (default the file's own limit, at least 2000 on a flop, 1200 on a turn or river).
        #[arg(long)]
        max_iterations: Option<u64>,
        /// Leave the player's earlier decisions free (default: locked at their solved strategy).
        #[arg(long)]
        earlier_free: bool,
        /// Folder for the steps' trees.
        #[arg(long)]
        save_to: Option<String>,
        /// Save the spot with the ladder (a .theta file).
        #[arg(long)]
        save: Option<String>,
        /// Also write the ladder as CSV.
        #[arg(long)]
        csv: Option<String>,
    },
}

#[derive(Subcommand)]
enum UpdateAction {
    /// Read the public version file and say whether a newer version was released.
    Check,
    /// Install the newer version: git pull --ff-only, then cargo build --release. A running server must be restarted.
    Apply,
}

/// Monte Carlo: what can follow the sampling (`nash --engine mc` and `load`).
#[derive(clap::Args)]
struct MoreArgs {
    /// Only part of the tree in the result (default: the whole tree). A decision whose rows to
    /// include, by path ("R250, C") or position; repeat the option. The result then holds the
    /// summary, the first decision, each of these with the decisions below it to --show-depth
    /// levels, and --show-selected.
    #[arg(long = "show-open", value_name = "DECISION")]
    show_open: Vec<String>,
    /// With part of the tree: a decision to include as well (with --detail, in full).
    #[arg(long = "show-selected", value_name = "DECISION")]
    show_selected: Option<String>,
    /// With part of the tree: levels below each --show-open decision (default 1; 0 is just the
    /// decisions named, to fetch a few on demand).
    #[arg(long = "show-depth", value_name = "N")]
    show_depth: Option<usize>,
    /// Only the summary and the first decision (the same as --show-depth 0 with no decision named).
    #[arg(long = "summary-only", conflicts_with_all = ["show_open", "show_selected", "show_depth"])]
    summary_only: bool,
    /// 'DECISION|ACTION[|DEALS]': add or replace an action of a decision (F, X, C, R450) with a new
    /// tree below it, then sample DEALS over the whole tree.
    #[arg(long)]
    add_branch: Option<String>,
    /// Preflop rules of the new branch; default: the calculation's own.
    #[arg(long, value_parser = ["push-fold", "simple", "general"], requires = "add_branch")]
    branch_tree: Option<String>,
    #[arg(long, requires = "add_branch")]
    branch_tree_settings: Option<String>,
    /// Postflop rules of the new branch; default: the calculation's own.
    #[arg(long, value_parser = ["off", "basic", "general"], requires = "add_branch")]
    branch_postflop: Option<String>,
    #[arg(long, requires = "add_branch")]
    branch_postflop_settings: Option<String>,
    /// 'DECISION|DEALS': sample only the deals that reach a decision ("Selected Subtree").
    #[arg(long)]
    solve_branch: Option<String>,
    /// After the solve, aim deals at every rare spot it left unsolved. This can take many times as long as the solve (minutes at a table with raises); about how
    /// long is said when it begins, or before by `rare_spots: "time"` of `theta call nash`. --save writes the solve before it begins, and Ctrl-C stops it and keeps what is finished.
    #[arg(long)]
    rare_spots: bool,
    /// The same for one 'DECISION' and those on the way to it.
    #[arg(long, conflicts_with = "rare_spots")]
    rare_spot: Option<String>,
    /// Stop sampling once HRC's convergence indicator is below this.
    #[arg(long)]
    target_ci: Option<f64>,
    /// Deals between two estimates of the indicator (0: every 15 seconds).
    #[arg(long, default_value_t = 0)]
    ci_interval: u64,
    /// Also write a viewer save (.hrcv).
    #[arg(long)]
    save_viewer: Option<String>,
    /// Report the sampling on standard error: deals, speed, and with --target-ci HRC's status line with its ETA.
    #[arg(long)]
    progress: bool,
}

/// Runs an operation. (theta-api's errors are texts for now.)
fn call(name: &str, args: &Value) -> Result<theta_api::Output, Error> {
    Ok(theta_api::call(name, args)?)
}

/// Between two lines of progress.
const BETWEEN_TWO_LINES: std::time::Duration = std::time::Duration::from_secs(1);

/// Puts the arguments that were given into a call's.
fn put_given<'a>(arguments: &mut Value, given: impl IntoIterator<Item = (&'a str, Option<Value>)>) {
    for (name, value) in given {
        if let Some(value) = value {
            arguments[name] = value;
        }
    }
}

/// What of an operation's progress goes to standard error.
#[derive(Clone, Copy, PartialEq)]
enum Told {
    Nothing,
    /// That the rare spots are solved now and how long all of them will take, once, when it begins: it can be many times as long as the solve.
    TimeOfRareSpots,
    Everything,
}

/// How a long operation is run.
struct Watch {
    told: Told,
    /// It solves before the flop, sampled or counted, perhaps without an end of its own: Ctrl-C stops it as the app's Stop does, and what was solved until
    /// then is written and shown.
    keeps_when_stopped: bool,
}

impl Watch {
    fn told(progress: bool) -> Self {
        Watch { told: if progress { Told::Everything } else { Told::Nothing }, keeps_when_stopped: false }
    }

    /// `solves`: the call deals or iterates by its own arguments (a branch or the rare spots in `more` do so as well).
    fn of(more: &MoreArgs, solves: bool) -> Self {
        let aims = more.rare_spots || more.rare_spot.is_some();
        let keeps_when_stopped = solves || aims || more.add_branch.is_some() || more.solve_branch.is_some();
        match aims {
            true if !more.progress => Watch { told: Told::TimeOfRareSpots, keeps_when_stopped },
            _ => Watch { keeps_when_stopped, ..Watch::told(more.progress) },
        }
    }
}

/// Runs an operation, with its progress on standard error as far as it is asked for.
fn call_watched(Watch { told, keeps_when_stopped }: Watch, name: &str, args: &Value) -> Result<theta_api::Output, Error> {
    if told == Told::Nothing && !keeps_when_stopped {
        return call(name, args);
    }
    /// What any operation may say of itself while it runs.
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Progress {
        phase: Option<String>,
        status: Option<String>,
        deals: u64,
        total: u64,
        elapsed_ms: f64,
        fraction: f64,
        deals_per_second: Option<f64>,
        done: bool,
    }
    let (said, last) = (std::sync::atomic::AtomicBool::new(false), std::sync::Mutex::new(None::<std::time::Instant>));
    let tell = move |p: &Value| {
        let p: Progress = match theta_runtime::words::part(p) {
            Ok(p) => p,
            Err(e) => return eprintln!("progress: {e}"),
        };
        let is_wanted = told == Told::Everything || (p.phase.as_deref() == Some("rare_spots") && !said.swap(true, std::sync::atomic::Ordering::Relaxed));
        if !is_wanted {
            return;
        }
        // (A long run tells of every chunk of its deals, several times a second.)
        let mut last = last.lock().expect("no panic while it is held");
        if !p.done && last.is_some_and(|at| at.elapsed() < BETWEEN_TWO_LINES) {
            return;
        }
        *last = Some(std::time::Instant::now());
        let seconds = p.elapsed_ms / 1000.0;
        match p.status.filter(|s| !s.is_empty()) {
            Some(status) => eprintln!("{seconds:7.1}s  {status}"),
            None => eprintln!("{seconds:7.1}s  {} / {} deals, {:.0}%, {:.3} mio/s", p.deals, p.total, p.fraction * 100.0, p.deals_per_second.unwrap_or(0.0) / 1e6),
        }
    };
    let control = theta_api::control::Control { progress: (told != Told::Nothing).then(|| std::sync::Arc::new(tell) as _), ..Default::default() };
    if let Some(stopped) = keeps_when_stopped.then(|| control.cancel.clone()) {
        // (A second one ends the program at once.)
        let stop = move |_| {
            stopped.store(true, std::sync::atomic::Ordering::Relaxed);
            eprintln!("stopping: what is solved so far is kept (once more: end at once)");
        };
        theta_runtime::os::on_stop(Box::new(stop))?;
    }
    Ok(theta_api::control::call_with(name, args, control)?)
}

/// A decision named on the command line: a number is its position, anything else its path.
fn selector(text: &str) -> Value {
    text.trim().parse::<usize>().map_or_else(|_| json!(text.trim()), |i| json!(i))
}

fn settings_object(text: &Option<String>, flag: &str) -> Result<Value, Error> {
    let value = match text {
        Some(text) => serde_json::from_str::<Value>(text).context(format_args!("{flag} is not JSON"))?,
        None => json!({}),
    };
    if !value.is_object() {
        return Err(err!("{flag} must be a JSON object"));
    }
    Ok(value)
}

/// Adds the arguments of [`MoreArgs`] to those of an operation.
fn more_arguments(more: &MoreArgs, arguments: &mut Value) -> Result<(), Error> {
    if more.summary_only {
        arguments["nodes"] = json!({"open": [], "depth": 0});
    } else if !more.show_open.is_empty() || more.show_selected.is_some() || more.show_depth.is_some() {
        let mut nodes = json!({"open": more.show_open.iter().map(|d| selector(d)).collect::<Vec<_>>()});
        if let Some(selected) = &more.show_selected {
            nodes["selected"] = selector(selected);
        }
        if let Some(depth) = more.show_depth {
            nodes["depth"] = json!(depth);
        }
        arguments["nodes"] = nodes;
    }
    if let Some(add) = &more.add_branch {
        let parts: Vec<&str> = add.split('|').collect();
        if !(2..=3).contains(&parts.len()) {
            return Err("--add-branch takes 'DECISION|ACTION[|DEALS]'".into());
        }
        let mut entry = json!({"node": selector(parts[0]), "action": parts[1].trim()});
        if let Some(deals) = parts.get(2) {
            entry["iterations"] = json!(deals.trim().parse::<u64>().map_err(|_| "--add-branch: DEALS is not a number")?);
        }
        if more.branch_tree.is_some() || more.branch_tree_settings.is_some() {
            let mut tree = settings_object(&more.branch_tree_settings, "--branch-tree-settings")?;
            tree["type"] = json!(more.branch_tree.as_deref().unwrap_or("push-fold").replace('-', "_"));
            entry["tree"] = tree;
        }
        if more.branch_postflop.is_some() || more.branch_postflop_settings.is_some() {
            let mut postflop = settings_object(&more.branch_postflop_settings, "--branch-postflop-settings")?;
            postflop["type"] = json!(more.branch_postflop.as_deref().unwrap_or("basic"));
            entry["postflop"] = postflop;
        }
        arguments["add_branch"] = entry;
    }
    if let Some(solve) = &more.solve_branch {
        let (node, deals) = solve.rsplit_once('|').ok_or("--solve-branch takes 'DECISION|DEALS'")?;
        let deals = deals.trim().parse::<u64>().map_err(|_| "--solve-branch: DEALS is not a number")?;
        arguments["solve_branch"] = json!({"node": selector(node), "iterations": deals});
    }
    let opened = more.rare_spot.as_ref().map(|node| json!({"node": selector(node)}));
    let optional = [
        ("rare_spots", more.rare_spots.then(|| json!("all")).or(opened)),
        ("target_ci", more.target_ci.map(|v| json!(v))),
        ("ci_interval", more.target_ci.map(|_| json!(more.ci_interval))),
        ("save_viewer", more.save_viewer.as_ref().map(|v| json!(v))),
    ];
    put_given(arguments, optional);
    Ok(())
}

#[derive(clap::Args)]
struct NashArgs {
    /// Stacks in chips in action order, ending with the blinds (.., BU, SB, BB; heads-up SB, BB).
    #[arg(long, value_delimiter = ',', required = true)]
    stacks: Vec<f64>,
    /// Big blind, small blind and the ante, 0 for none, in chips (with --cash: the preset's, without an ante).
    #[arg(long, value_delimiter = ',', required_unless_present = "cash")]
    blinds: Vec<f64>,
    /// A live cash game: blinds, straddle, bet caps and rake from a preset (`wa-1-3`,
    /// `wa-3-5-10`; the table is in crates/theta-api/src/cash.rs). Other flags win over it.
    /// Needs --tree simple|general or --tree-script.
    #[arg(long, value_name = "GAME")]
    cash: Option<String>,
    /// With --cash: the game's optional straddle is on (wa-1-3: $6; wa-3-5-10: $20).
    #[arg(long, requires = "cash")]
    cash_straddle: bool,
    /// Bets and raises on every street are multiples of this many chips (not in HRC).
    #[arg(long)]
    bet_increment: Option<f64>,
    /// Smallest bet and raise increment on every street, in chips, where more than the usual
    /// minimum (not in HRC).
    #[arg(long)]
    min_bet: Option<f64>,
    /// Bet cap on every street (not in HRC): the largest bet, and the largest raise over the
    /// street's largest bet, in chips. Sizes above it become it; all-in only within it.
    #[arg(long)]
    max_bet: Option<f64>,
    /// Bet cap on every street (not in HRC): the most one player may put in on a street, in chips.
    #[arg(long)]
    max_bet_total: Option<f64>,
    /// Raises allowed per street after the opening bet (preflop the blinds are the opening bet;
    /// 3 = open, 3-bet, 4-bet). Then only calls and folds. Not in HRC.
    #[arg(long)]
    max_raises: Option<u32>,
    /// Who pays the ante, needed with every ante above 0: everyone, or the big blind before or after posting the blind (the two BB orders
    /// differ only when the big blind is short of blind + ante; live rooms post the blind first).
    #[arg(long, value_parser = ["regular", "bb-ante-first", "bb-blind-first"])]
    ante_type: Option<String>,
    /// Straddle: the first seat posts 2 big blinds (single), the second also 4 (double), or the button posts 2.
    #[arg(long, value_parser = ["off", "single", "double", "button"])]
    straddle: Option<String>,
    /// Splash pot in chips: money the card room adds to the pot before the deal (nobody pays it; the winner of the
    /// main pot takes it, a walk included; raked with the pot). Not with the continuation model.
    #[arg(long)]
    splash: Option<f64>,
    /// Enumerated engine: the bunching effect. folded (the default): the hands of the players who
    /// folded before a showdown leave the deck, drawn from their fold ranges, as GTO Wizard deals every seat.
    /// none: only the live hands leave the deck (HRC's model).
    #[arg(long, value_parser = ["none", "folded"])]
    bunching: Option<String>,
    /// The small blind is dead (the last two seats are BU and BB).
    #[arg(long)]
    skip_sb: bool,
    /// ICM prizes from first place down. Without it the hand is solved for chip EV.
    #[arg(long, value_delimiter = ',')]
    icm: Vec<f64>,
    /// A satellite instead of --icm: SEATS,SEAT_VALUE[,EXTRA...] (flat seat prizes, then bubble cash).
    /// With --mtt-others, of the whole field.
    #[arg(long, value_delimiter = ',', conflicts_with = "icm")]
    satellite: Vec<f64>,
    /// With --icm: knockout tournament with this bounty on every player.
    #[arg(long)]
    bounty: Option<f64>,
    /// With --icm: progressive knockout, the current bounty on each player in seat order.
    #[arg(long, value_delimiter = ',', conflicts_with = "bounty")]
    pko: Vec<f64>,
    /// With --pko: share of a busted player's bounty that is paid out.
    #[arg(long, default_value_t = 0.5)]
    pko_factor: f64,
    /// With --icm: mystery bounties, 'POOL,ENVELOPES': the bounty money still in the envelopes and
    /// how many envelopes are left (in the unit of the prizes). Each knockout is valued at the
    /// average envelope, POOL / ENVELOPES, as a knockout bounty on every player.
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["bounty", "pko"])]
    mystery: Vec<f64>,
    /// With --icm: stacks at the other tables, in chips. Switches to MTT ICM.
    #[arg(long, value_delimiter = ',')]
    mtt_others: Vec<f64>,
    /// With --mtt-others and --pko: average bounty on the players at the other tables.
    #[arg(long, default_value_t = 0.0)]
    other_bounty: f64,
    /// With --icm: Future Game Simulation. Alone or "auto": the depth follows the number of players (2 to 4: 3 hands
    /// ahead, 5 to 7: 2, more: 1). Or a depth (--fgs 2), or your own rules (--fgs "2,4,3;5,7,2;2,10,1": min players,
    /// max players, depth).
    #[arg(long, value_name = "DEPTH", num_args = 0..=1, default_missing_value = "auto")]
    fgs: Option<String>,
    /// With --fgs: three-way pots are followed up only while the depth is below this.
    #[arg(long, default_value_t = 1)]
    fgs_3way: usize,
    /// With --fgs: blinds go up for the simulated hands: depth,big blind,small blind,ante (0 for none; --ante-type says who posts it).
    #[arg(long, value_delimiter = ',')]
    fgs_next_level: Vec<f64>,
    /// With --icm: blinds move so that nobody misses one.
    #[arg(long)]
    moving_button: bool,
    /// Chip EV rake: fraction of the pot and cap in chips, e.g. 0.05,3.
    #[arg(long, value_delimiter = ',')]
    rake: Vec<f64>,
    /// Which pots without a showdown are raked.
    #[arg(long, value_parser = ["nfnd", "gg", "full"], default_value = "full")]
    rake_type: String,
    /// Solver iterations (default 300), or dealt hands with --engine mc (left out: until the hand has settled).
    #[arg(long)]
    iterations: Option<usize>,
    /// Study mode: default (exact, the default) or fast (150 iterations, 250000 deals with --engine mc;
    /// the result says how exploitable it is). docs/USAGE.md, "Fast mode and Default mode".
    #[arg(long, value_parser = ["default", "fast"])]
    mode: Option<String>,
    /// enumerated (exact, at most three players per pot) or mc (Monte Carlo CFR, any number).
    #[arg(long, value_parser = ["enumerated", "mc"], default_value = "enumerated")]
    engine: String,
    /// Worker threads for everything the solve runs in parallel (Monte Carlo sampling, end
    /// valuation, FGS, DE-ICM); 0 = THETA_THREADS, else all cores; 1 = repeatable Monte Carlo.
    #[arg(long, default_value_t = 0)]
    threads: usize,
    /// auto (default: the CPU unless `theta tune` measured the GPU faster), cpu, gpu (the CPU, with the reason, where it cannot
    /// run) or gpu_only (the GPU or an error): the engine's updates and, with --fgs, the simulated hands. docs/USAGE.md, "On the GPU".
    #[arg(long, value_parser = ["auto", "cpu", "gpu", "gpu_only"])]
    device: Option<String>,
    /// With --engine mc: refuse a tree that needs more than this many MB (default: THETA_MEMORY_MB,
    /// else the memory available).
    #[arg(long)]
    memory_mb: Option<u64>,
    /// With --engine mc: plain, explore or pruned sampling.
    #[arg(long, value_parser = ["plain", "explore", "pruned"], default_value = "pruned")]
    sampling: String,
    /// With --engine mc: boards each showdown after the last decision's street is valued over (1: HRC's sampler;
    /// default 8; docs/USAGE.md section 8).
    #[arg(long)]
    runouts: Option<u32>,
    /// With --engine mc --threads 1: exact generator state, four integers.
    #[arg(long, value_delimiter = ',')]
    rng_state: Vec<u64>,
    /// fp (Fictitious Play, HRC's default) or cfr (CFR+).
    #[arg(long, value_parser = ["fp", "cfr"], default_value = "fp")]
    algo: String,
    /// Seed for the random partial updates of CFR+.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Players allowed in one pot (enumerated: 2 or 3, default 3; mc: default all).
    #[arg(long)]
    max_active: Option<usize>,
    /// What a player who may check or raise preflop is offered besides (see `theta ops --json`).
    #[arg(long, value_parser = ["auto", "plain", "check_down", "fold_tree", "fold"], default_value = "auto")]
    check_nodes: String,
    /// With --engine mc and --lock: what to forget once the locks are applied.
    #[arg(long, value_parser = ["none", "sums", "all"], default_value = "none")]
    lock_reset: String,
    /// With --postflop: "default", "classes", a bucket count, or three (flop,turn,river).
    /// With --board: perfect, strict, balanced, relaxed or ir, one or three ("strict,balanced,ir").
    #[arg(long)]
    abstraction: Option<String>,
    /// With --engine mc --postflop: solve from this board on (a "postflop calculation"): three
    /// cards start on the flop, four on the turn, five on the river, e.g. As9c7h. Needs --range.
    #[arg(long, requires = "range")]
    board: Option<String>,
    /// With --board: the actions before that street, each by the player to act: F, X, C, or R
    /// with the total raised to, e.g. 'R250, C'. Pot and remaining stacks follow from them.
    #[arg(long, requires = "board")]
    start: Option<String>,
    /// With --board: a range, once per seat in action order (folded players too; '' = any two
    /// cards): 'AsKs, AhKh:0.5' or 'TT+, AKs'.
    #[arg(long, requires = "board")]
    range: Vec<String>,
    /// With --board: later board cards ("2c" or "2c 5d") to show the later streets on.
    #[arg(long, requires = "board")]
    runout: Option<String>,
    /// Write the solved hand to this file: .theta, or with --engine mc also .hrcz. `theta load` opens it without solving.
    #[arg(long)]
    save: Option<String>,
    /// Tree: push-fold (default), or HRC's "simple" or "general" preflop configuration.
    #[arg(long, value_parser = ["push-fold", "simple", "general"], default_value = "push-fold")]
    tree: String,
    /// With --tree simple|general: its settings as a JSON object, e.g.
    /// '{"preflop_sizes":["2.5bb","all-in"],"allowed_flats_per_raise":[0,1]}'. `theta ops --json` lists them.
    /// With --tree-script: variables to set in the script, e.g. '{"MAX_RAISES":2}'.
    #[arg(long)]
    tree_settings: Option<String>,
    /// Tree from a tree-building script (JavaScript, as HRC loads them) instead of --tree and
    /// --postflop (except --postflop realization); see "Tree scripts" in the README.
    #[arg(long, value_name = "FILE.js", conflicts_with_all = ["tree"])]
    tree_script: Option<String>,
    /// With --engine mc: betting after the flop, HRC's "basic" or "general" configuration; or
    /// "realization": no betting after the flop, the flop valued by exact 2-way postflop solves
    /// (settings e.g. '{"flops":8,"rounds":2}', docs/USAGE.md section 8); "leafnet": the same with
    /// the learned flop values (experimental, docs/reference/leafnet.md).
    #[arg(long, value_parser = ["off", "basic", "general", "realization", "leafnet"], default_value = "off")]
    postflop: String,
    /// With --postflop: its settings as a JSON object, e.g. '{"postflop_geo":[[66],[66]]}'.
    #[arg(long)]
    postflop_settings: Option<String>,
    /// Fix a range before solving: 'DECISION|ACTION|RANGE', e.g. '|R1000|22+, A2s+' for the first
    /// decision or 'R1000|C900|TT+'. Decision and action may also be given by position. Repeatable.
    /// With --engine mc, a decision after the flop: 'DECISION|ACTION|RANGE|BOARD' maps the range
    /// (combos or classes) onto the decision's buckets through the board; RANGE 'current' locks
    /// the action as it is played. In a postflop calculation (--board with ranges) BOARD may be
    /// left out on the calculation's street; after it, give the later cards ('..|..|AhKh|7c').
    #[arg(long)]
    lock: Vec<String>,
    /// A "frequency lock" on a decision (--engine mc: HRC's, with edges): 'DECISION|TARGETS[|EDGES]', one
    /// number per action, -1 for no target, e.g. '0|-1,0.3,-1'. Repeatable.
    #[arg(long)]
    frequency_lock: Vec<String>,
    /// With --lock or --frequency-lock: iterations to solve before the locks are applied.
    #[arg(long, default_value_t = 0)]
    lock_after: usize,
    /// JSON: include the frequency of every hand class and the end nodes.
    #[arg(long)]
    full: bool,
    /// With --full: also record every strategy after each of the first N iterations.
    #[arg(long, default_value_t = 0)]
    trace: usize,
    /// Write a decision's range as HRC's HTML export to this file.
    #[arg(long)]
    export_html: Option<String>,
    /// Write a decision's range as HRC's CSV export to this file (needs --export-action).
    #[arg(long)]
    export_csv: Option<String>,
    /// Enumerated engine: HRC's Pio export of this node ("R250, C150" or its index); see `theta pio-export`.
    #[arg(long)]
    pio_export: Option<String>,
    /// With --pio-export: write the export to this file.
    #[arg(long, requires = "pio_export")]
    pio_out: Option<String>,
    /// Enumerated engine: HRC's "Export to JSON" of the solved hand, written to this zip (or text) file.
    #[arg(long)]
    json_export: Option<String>,
    /// With --json-export: the export's settings as JSON, e.g. '{"scope":"depth","depth":2,"threshold":1,"format":"text"}'.
    #[arg(long, requires = "json_export")]
    json_export_options: Option<String>,
    /// With --export-*: path of the decision as the result lists it; the first decision without it.
    #[arg(long, default_value = "")]
    export_node: String,
    /// With --export-*: index of the action, from 1; without it the HTML holds all of them.
    #[arg(long)]
    export_action: Option<usize>,
    /// With --export-html: heading of the page.
    #[arg(long)]
    export_title: Option<String>,
    /// With --export-*, Monte Carlo: the board, for a decision after the flop ("As9c7h"); it is then exported per combo.
    #[arg(long)]
    export_board: Option<String>,
    /// With --export-csv of a decision after the flop: a line per hand class instead of per combo.
    #[arg(long)]
    export_by_class: bool,
    /// With --export-*: show tournament EVs in percent of the regular prizes instead of the table's equity.
    #[arg(long)]
    export_regular_prizes: bool,
    /// Monte Carlo: solve nothing; print the memory the run will need (tree and lookup tables), the number of decisions, and HRC's own estimate for reference.
    #[arg(long)]
    estimate_only: bool,
    /// With --estimate-only: give up when the tree has more nodes than this; 0 = no limit.
    #[arg(long, default_value_t = 100_000_000)]
    estimate_limit: u64,
    #[command(flatten)]
    more: MoreArgs,
}

/// The value of a knockout in a mystery-bounty tournament (theta-payout's `mystery_knockout_value`): the
/// average envelope still in the draw.
fn mystery_arg(values: &[f64]) -> Result<f64, Error> {
    let [pool, envelopes] = values else {
        return Err("--mystery takes the money left in the envelopes and the number of envelopes: POOL,ENVELOPES".into());
    };
    theta_preflop::bounty::mystery_knockout_value(*pool, *envelopes)
        .ok_or_else(|| Error::new("--mystery: the pool must be 0 or more and there must be at least one envelope"))
}

/// --max-bet, --max-bet-total, --max-raises, --bet-increment and --min-bet (for every street) and --cash, under what
/// --tree-settings and --postflop-settings give.
fn cap_arguments(a: &NashArgs, arguments: &mut Value) -> Result<(), Error> {
    let mut caps = Vec::new();
    if let Some(x) = a.max_bet {
        caps.push(("max_bet", json!(x)));
    }
    if let Some(x) = a.max_bet_total {
        caps.push(("max_bet_total", json!(x)));
    }
    if let Some(x) = a.max_raises {
        caps.push(("max_raises_per_street", json!(x)));
    }
    if let Some(x) = a.bet_increment {
        caps.push(("bet_increment", json!(x)));
    }
    if let Some(x) = a.min_bet {
        caps.push(("min_bet", json!(x)));
    }
    if !caps.is_empty() {
        let script = a.tree_script.is_some();
        if !script && a.tree.replace('-', "_") == "push_fold" {
            return Err("bet caps need --tree simple|general or --tree-script".into());
        }
        for (key, value) in caps {
            let fill = |object: &mut Value, key: String| {
                if object.get(&key).is_none() {
                    object[key] = value.clone();
                }
            };
            fill(&mut arguments["tree"], key.to_string());
            if script {
                fill(&mut arguments["tree"], format!("postflop_{key}"));
            } else if a.postflop != "off" {
                fill(&mut arguments["postflop"], format!("postflop_{key}"));
            }
        }
    }
    if let Some(name) = &a.cash {
        // An explicit --rake (or --icm) is in `equity` already and wins.
        theta_api::cash::require(name)?.apply(arguments, a.cash_straddle)?;
    }
    if arguments.get("big_blind").is_none() {
        return Err("--blinds is required (or --cash)".into());
    }
    Ok(())
}

/// The `tree` argument of `--tree-script`, with the settings its script reads (a "type" among them is of another tree).
fn script_tree(file: &str, mut settings: Value) -> Result<Value, Error> {
    let source = std::fs::read_to_string(file).context(format_args!("--tree-script {file}"))?;
    settings.as_object_mut().map(|s| s.remove("type"));
    Ok(json!({"type": "script", "source": source, "settings": settings}))
}

fn nash_arguments(a: &NashArgs) -> Result<Value, Error> {
    if !a.blinds.is_empty() && a.blinds.len() != 3 {
        return Err("--blinds takes the big blind, the small blind and the ante (0 for none)".into());
    }
    if !a.rake.is_empty() && a.rake.len() != 2 {
        return Err("--rake takes the fraction and the cap".into());
    }
    // Flags the chosen equity model has no use for are refused, never dropped: a dropped one solves another
    // model than the one asked for.
    if a.fgs.is_some() && a.icm.is_empty() {
        return Err("--fgs needs --icm".into());
    }
    if !a.fgs_next_level.is_empty() && a.fgs.is_none() {
        return Err("--fgs-next-level needs --fgs".into());
    }
    if !a.mtt_others.is_empty() && a.icm.is_empty() && a.satellite.is_empty() {
        return Err("--mtt-others needs --icm or --satellite".into());
    }
    if !a.satellite.is_empty() && (!a.rake.is_empty() || !a.mystery.is_empty()) {
        return Err("--satellite takes neither --rake nor --mystery".into());
    }
    let equity = if !a.satellite.is_empty() {
        if a.satellite.len() < 2 || a.satellite[0] < 1.0 || a.satellite[0].fract() != 0.0 {
            return Err("--satellite takes the number of seats, the seat value and optionally extra prizes".into());
        }
        let mut equity = json!({"model": "satellite", "seats": a.satellite[0] as usize, "seat_value": a.satellite[1],
                                "extra": a.satellite[2..]});
        if !a.mtt_others.is_empty() {
            equity["other_stacks"] = json!(a.mtt_others);
            equity["other_bounty"] = json!(a.other_bounty);
        }
        if !a.pko.is_empty() {
            equity["bounty"] = json!({"type": "progressive", "bounties": a.pko, "factor": a.pko_factor});
        } else if let Some(amount) = a.bounty {
            equity["bounty"] = json!({"type": "knockout", "amount": amount});
        }
        equity
    } else if !a.icm.is_empty() {
        if !a.rake.is_empty() {
            return Err("--rake applies to chip EV only".into());
        }
        let mut equity = json!({"model": "icm", "payouts": a.icm});
        if !a.mtt_others.is_empty() {
            equity = json!({"model": "mtt_icm", "payouts": a.icm, "other_stacks": a.mtt_others, "other_bounty": a.other_bounty});
        }
        if let Some(depth) = &a.fgs {
            if !a.mtt_others.is_empty() {
                return Err("--fgs and --mtt-others cannot be combined".into());
            }
            equity = json!({"model": "fgs", "payouts": a.icm, "depth_3way": a.fgs_3way});
            match depth.parse::<usize>() {
                Ok(depth) => equity["depth"] = json!(depth),
                Err(_) if depth == "auto" || depth.contains(',') => equity["depth_rules"] = json!(depth),
                Err(_) => return Err(err!("--fgs takes a depth (0 to 20), auto, or depth rules, not \"{depth}\"")),
            }
            if !a.fgs_next_level.is_empty() {
                let l = &a.fgs_next_level;
                if l.len() != 4 {
                    return Err("--fgs-next-level takes depth, big blind, small blind and the ante (0 for none)".into());
                }
                equity["next_level"] = json!({
                    "at_depth": l[0] as usize, "big_blind": l[1], "small_blind": l[2],
                    "ante": l[3],
                });
            }
        }
        if !a.pko.is_empty() {
            equity["bounty"] = json!({"type": "progressive", "bounties": a.pko, "factor": a.pko_factor});
        } else if !a.mystery.is_empty() {
            equity["bounty"] = json!({"type": "knockout", "amount": mystery_arg(&a.mystery)?});
        } else if let Some(amount) = a.bounty {
            equity["bounty"] = json!({"type": "knockout", "amount": amount});
        }
        equity
    } else if a.bounty.is_some() || !a.pko.is_empty() || !a.mystery.is_empty() {
        return Err("bounties need --icm".into());
    } else if a.rake.is_empty() {
        json!({"model": "chip_ev"})
    } else {
        let kind = match a.rake_type.as_str() {
            "nfnd" => "no_flop_no_drop",
            "gg" => "gg_network",
            _ => "full",
        };
        json!({"model": "chip_ev", "rake": {"fraction": a.rake[0], "cap": a.rake[1], "type": kind}})
    };
    let mut locks = Vec::new();
    for lock in &a.lock {
        let parts: Vec<&str> = lock.splitn(4, '|').collect();
        if parts.len() < 3 {
            return Err("--lock takes 'DECISION|ACTION|RANGE[|BOARD]'".into());
        }
        let selector = |s: &str| s.trim().parse::<usize>().map_or_else(|_| json!(s.trim()), |i| json!(i));
        let mut entry = json!({"node": selector(parts[0]), "action": selector(parts[1]), "range": parts[2]});
        if let Some(board) = parts.get(3) {
            entry["board"] = json!(board.trim());
        }
        locks.push(entry);
    }
    let mut frequency_locks = Vec::new();
    for lock in &a.frequency_lock {
        let parts: Vec<&str> = lock.split('|').collect();
        if !(2..=3).contains(&parts.len()) {
            return Err("--frequency-lock takes 'DECISION|TARGETS[|EDGES]'".into());
        }
        let numbers = |s: &str| -> Result<Vec<f64>, Error> {
            s.split(',').map(|x| x.trim().parse::<f64>().map_err(|_| err!("--frequency-lock: \"{x}\" is not a number"))).collect()
        };
        let node = parts[0].trim().parse::<usize>().map_or_else(|_| json!(parts[0].trim()), |i| json!(i));
        let mut entry = json!({"node": node, "targets": numbers(parts[1])?});
        if let Some(edge) = parts.get(2) {
            entry["edge"] = json!(numbers(edge)?);
        }
        frequency_locks.push(entry);
    }
    let mut tree = match &a.tree_settings {
        Some(text) => serde_json::from_str::<Value>(text).context("--tree-settings is not JSON")?,
        None => json!({}),
    };
    if !tree.is_object() {
        return Err("--tree-settings must be a JSON object".into());
    }
    match &a.tree_script {
        Some(file) => tree = script_tree(file, tree)?,
        None => tree["type"] = json!(a.tree.replace('-', "_")),
    }
    let mut postflop = match &a.postflop_settings {
        Some(text) => serde_json::from_str::<Value>(text).context("--postflop-settings is not JSON")?,
        None => json!({}),
    };
    if !postflop.is_object() {
        return Err("--postflop-settings must be a JSON object".into());
    }
    postflop["type"] = json!(a.postflop);
    let mut extra = serde_json::Map::new();
    if let Some(iterations) = a.iterations {
        extra.insert("iterations".into(), json!(iterations));
    }
    if let Some(mode) = &a.mode {
        extra.insert("mode".into(), json!(mode));
    }
    if let Some(device) = &a.device {
        extra.insert("device".into(), json!(device));
    }
    if let Some(max_active) = a.max_active {
        extra.insert("max_active".into(), json!(max_active));
    }
    extra.insert("check_nodes".into(), json!(a.check_nodes));
    extra.insert("lock_reset".into(), json!(a.lock_reset));
    if let Some(save) = &a.save {
        extra.insert("save".into(), json!(save));
    }
    if let Some(abstraction) = &a.abstraction {
        extra.insert("abstraction".into(), json!(abstraction));
    }
    if !a.rng_state.is_empty() {
        extra.insert("rng_state".into(), json!(a.rng_state));
    }
    if let Some(board) = &a.board {
        let mut subtree = json!({"board": board, "ranges": a.range, "start": a.start.clone().unwrap_or_default()});
        if let Some(runout) = &a.runout {
            subtree["runout"] = json!(runout);
        }
        extra.insert("subtree".into(), subtree);
    }
    let mut arguments = json!({
        "engine": if a.engine == "mc" { "monte_carlo" } else { "enumerated" },
        "threads": a.threads,
        "memory_mb": a.memory_mb,
        "sampling": a.sampling,
        "runouts": a.runouts,
        "tree": tree,
        "postflop": postflop,
        "locks": locks,
        "frequency_locks": frequency_locks,
        "lock_after": a.lock_after,
        "stacks": a.stacks,
        "skip_sb": a.skip_sb,
        "moving_button": a.moving_button,
        "equity": equity,
        "algorithm": if a.algo == "cfr" { "cfr_plus" } else { "fictitious_play" },
        "seed": a.seed,
        "full": a.full,
        "trace": a.trace,
    });
    arguments.as_object_mut().unwrap().extend(extra);
    if let [big, small, ante] = a.blinds[..] {
        (arguments["big_blind"], arguments["small_blind"], arguments["ante"]) = (json!(big), json!(small), json!(ante));
    }
    if let Some(kind) = &a.ante_type {
        arguments["ante_type"] = json!(kind.replace('-', "_"));
    }
    if let Some(straddle) = &a.straddle {
        arguments["straddle"] = json!(straddle);
    }
    if let Some(splash) = a.splash {
        arguments["splash"] = json!(splash);
    }
    if let Some(bunching) = &a.bunching {
        arguments["bunching"] = json!(bunching);
    }
    cap_arguments(a, &mut arguments)?;
    if let Some(node) = &a.pio_export {
        arguments["pio_export"] = json!({"node": node.parse::<u64>().map_or(json!(node), |index| json!(index))});
        if let Some(file) = &a.pio_out {
            arguments["pio_export"]["output"] = json!(file);
        }
    }
    if let Some(file) = &a.json_export {
        let options = a.json_export_options.as_deref().unwrap_or("{}");
        arguments["json_export"] = serde_json::from_str(options).context("--json-export-options is not JSON")?;
        arguments["json_export"]["output"] = json!(file);
    }
    if a.export_html.is_some() && a.export_csv.is_some() {
        return Err("--export-html and --export-csv cannot be combined".into());
    }
    if let Some(file) = a.export_html.as_ref().or(a.export_csv.as_ref()) {
        let mut export = json!({
            "format": if a.export_html.is_some() { "html" } else { "csv" },
            "node": a.export_node,
            "display": if a.export_regular_prizes { "regular_prizes" } else { "table_equity" },
            "file": file,
        });
        if let Some(action) = a.export_action {
            export["action"] = json!(action);
        }
        if let Some(title) = &a.export_title {
            export["title"] = json!(title);
        }
        if let Some(board) = &a.export_board {
            export["board"] = json!(board);
        }
        if a.export_by_class {
            export["detail"] = json!("class");
        }
        arguments["export"] = export;
    }
    more_arguments(&a.more, &mut arguments)?;
    if a.estimate_only {
        arguments["estimate_only"] = json!(true);
        arguments["estimate_limit"] = json!(a.estimate_limit);
    }
    Ok(arguments)
}

fn run(cli: &Cli) -> Result<theta_api::Output, Error> {
    match &cli.command {
        Command::Datagen { action } => datagen(action),
        Command::Range { range, fill, slider, ranking } => {
            let mut args = json!({"range": range});
            if let Some(share) = fill {
                args["fill"] = json!(share);
                if *slider {
                    args["fill_mode"] = json!("slider");
                }
            }
            if let Some(text) = ranking {
                args["ranking"] = serde_json::from_str(text).context("--ranking is not JSON")?;
            }
            call("range", &args)
        }
        Command::Equity { hero, villain, third, by_hand } => {
            let mut args = json!({"hero": hero, "villain": villain, "by_hand": by_hand});
            if let Some(third) = third {
                args["third"] = json!(third);
            }
            call("equity", &args)
        }
        Command::PioExport { file, node, all, out } => {
            let mut args = json!({"path": file, "all": all});
            if let Some(node) = node {
                args["node"] = node.parse::<u64>().map_or(json!(node), |index| json!(index));
            }
            if let Some(out) = out {
                args["output"] = json!(out);
            }
            call("pio_export", &args)
        }
        Command::Convert { input, output, precision, level } => {
            call("convert", &json!({"input": input, "output": output, "precision": precision, "level": level}))
        }
        Command::Icm { stacks, payouts } => call("icm", &json!({"stacks": stacks, "payouts": payouts})),
        Command::Eval { cards } => call("eval", &json!({"cards": cards})),
        Command::Nash(args) => call_watched(Watch::of(&args.more, true), "nash", &nash_arguments(args)?),
        Command::Structures { file } => {
            call("structures", &json!({"library": file.clone().unwrap_or_else(|| "builtin".into())}))
        }
        Command::Structure { structure, name, bounty_type, bounty, progressive_factor, chips, save_to } => {
            let mut args = json!({"structure": structure});
            let optional = [
                ("name", name.as_ref().map(|v| json!(v))),
                ("bounty_type", bounty_type.as_ref().map(|v| json!(v))),
                ("bounty", bounty.map(|v| json!(v))),
                ("progressive_factor", progressive_factor.map(|v| json!(v))),
                ("chips", chips.map(|v| json!(v))),
                ("save_to", save_to.as_ref().map(|v| json!(v))),
            ];
            put_given(&mut args, optional);
            call("structure", &args)
        }
        Command::Ranges { file, add } => {
            // Each --add (a name and a range) is saved in turn; a repeated --add was dropped (four values matched no pair).
            let mut last = None;
            for [name, range] in add.as_chunks::<2>().0 {
                last = Some(call("saved_ranges", &json!({"file": file, "add_name": name, "add_range": range}))?);
            }
            last.map_or_else(|| call("saved_ranges", &json!({"file": file})), Ok)
        }
        Command::Load { file, iterations, until_settled, threads, sampling, rng_state, seed, full, save, raw, runout, node, more } => {
            let mut args = json!({
                "path": file, "iterations": iterations, "threads": threads, "full": full, "raw": raw,
            });
            if *until_settled {
                args["until_settled"] = json!(true);
            }
            if let Some(seed) = seed {
                args["seed"] = json!(seed);
            }
            if let Some(how) = sampling.clone().or_else(|| (!theta_api::is_enumerated_file(file)).then(|| "pruned".into())) {
                args["sampling"] = json!(how);
            }
            if !rng_state.is_empty() {
                args["rng_state"] = json!(rng_state);
            }
            if let Some(save) = save {
                args["save"] = json!(save);
            }
            if let Some(runout) = runout {
                args["runout"] = json!(runout);
            }
            if let Some(node) = node {
                args["node"] = json!(node);
            }
            more_arguments(more, &mut args)?;
            call_watched(Watch::of(more, *iterations > 0 || *until_settled), "load", &args)
        }
        Command::SubtreeFrom {
            file,
            node,
            board,
            round,
            runout,
            tree,
            tree_settings,
            tree_script,
            postflop,
            postflop_settings,
            check_nodes,
            max_active,
            abstraction,
            iterations,
            threads,
            sampling,
            rng_state,
            seed,
            full,
            save,
            target_ci,
            ci_interval,
            save_viewer,
        } => {
            let mut tree_value = settings_object(tree_settings, "--tree-settings")?;
            match tree_script {
                Some(file) => tree_value = script_tree(file, tree_value)?,
                None => tree_value["type"] = json!(tree.replace('-', "_")),
            }
            let mut args = json!({
                "path": file, "node": selector(node), "board": board, "round": round, "tree": tree_value,
                "check_nodes": check_nodes, "threads": threads, "sampling": sampling, "seed": seed, "full": full,
                "ci_interval": ci_interval,
            });
            if tree_script.is_none() {
                let mut postflop_value = settings_object(postflop_settings, "--postflop-settings")?;
                postflop_value["type"] = json!(postflop);
                args["postflop"] = postflop_value;
            }
            let optional: [(&str, Option<Value>); 8] = [
                ("runout", runout.as_ref().map(|v| json!(v))),
                ("max_active", max_active.map(|v| json!(v))),
                ("abstraction", abstraction.as_ref().map(|v| json!(v))),
                ("iterations", iterations.map(|v| json!(v))),
                ("rng_state", (!rng_state.is_empty()).then(|| json!(rng_state))),
                ("save", save.as_ref().map(|v| json!(v))),
                ("target_ci", target_ci.map(|v| json!(v))),
                ("save_viewer", save_viewer.as_ref().map(|v| json!(v))),
            ];
            put_given(&mut args, optional);
            call("subtree_from", &args)
        }
        Command::Import { file, with_text } => {
            use std::io::Read;
            let mut bytes = Vec::new();
            if file == "-" {
                std::io::stdin().read_to_end(&mut bytes).context("standard input")?;
            } else {
                bytes = std::fs::read(file).context(file)?;
            }
            let text = theta_api::decode_hand_history(&bytes);
            call("import_hands", &json!({"text": text, "include_text": with_text}))
        }
        Command::Review { file, icm, bounty, max_bb, loose, absolute, warning, mistake, full } => {
            use std::io::Read;
            let mut bytes = Vec::new();
            if file == "-" {
                std::io::stdin().read_to_end(&mut bytes).context("standard input")?;
            } else {
                bytes = std::fs::read(file).context(file)?;
            }
            let text = theta_api::decode_hand_history(&bytes);
            call(
                "review_hands",
                &json!({
                    "text": text, "payouts": icm, "bounty": bounty, "max_effective_bb": max_bb,
                    "strict": !loose, "normalize": !absolute, "warning_percent": warning,
                    "mistake_percent": mistake, "full": full,
                }),
            )
        }
        Command::Histories { file, hands, batch, format, prefix, postfix, out, seed, rng_state, threads, first_hand, tournament, date, from, board } => {
            let mut args = json!({
                "path": file, "hands": hands, "batch_size": batch, "prefix": prefix, "postfix": postfix, "seed": seed,
                "threads": threads,
            });
            if !rng_state.is_empty() {
                args["rng_state"] = json!(rng_state);
            }
            for (key, value) in [("format", json!(format)), ("output", json!(out)), ("first_hand", json!(first_hand)),
                                 ("tournament", json!(tournament)), ("date", json!(date)), ("from", json!(from)), ("board", json!(board))] {
                if !value.is_null() {
                    args[key] = value;
                }
            }
            call("hand_histories", &args)
        }
        Command::LineStats { file, node, board, hands, seed, rng_state, threads, player, scope, display } => {
            let mut args = json!({"path": file, "node": node, "hands": hands, "seed": seed, "display": display, "threads": threads});
            if !rng_state.is_empty() {
                args["rng_state"] = json!(rng_state);
            }
            for (key, value) in [("board", json!(board)), ("player", json!(player)), ("scope", json!(scope))] {
                if !value.is_null() {
                    args[key] = value;
                }
            }
            call("line_stats", &args)
        }
        Command::Bunching { file, node, action, samples, seed, rng_state, threads } => {
            let mut args = json!({"path": file, "node": node, "samples": samples, "seed": seed, "threads": threads});
            if !rng_state.is_empty() {
                args["rng_state"] = json!(rng_state);
            }
            if let Some(action) = action {
                args["action"] = json!(action);
            }
            call("bunching", &args)
        }
        Command::Bubble { file, stacks, icm, bounty, pko, pko_factor, mtt_others, other_bounty, skip_sb, moving_button } => {
            if let Some(file) = file {
                // The saved hand has its stacks and model: flags for them would be ignored.
                if !stacks.is_empty() || !icm.is_empty() || bounty.is_some() || !pko.is_empty() || !mtt_others.is_empty() || *skip_sb || *moving_button {
                    return Err("a saved hand has its stacks and equity model: give either the file or --stacks and --icm".into());
                }
                return call("bubble_factors", &json!({"path": file}));
            }
            if icm.is_empty() {
                return Err("give a saved hand, or --stacks and --icm".into());
            }
            let mut equity = json!({"model": "icm", "payouts": icm});
            if !mtt_others.is_empty() {
                equity = json!({"model": "mtt_icm", "payouts": icm, "other_stacks": mtt_others, "other_bounty": other_bounty});
            }
            if !pko.is_empty() {
                equity["bounty"] = json!({"type": "progressive", "bounties": pko, "factor": pko_factor});
            } else if let Some(amount) = bounty {
                equity["bounty"] = json!({"type": "knockout", "amount": amount});
            }
            call("bubble_factors", &json!({"stacks": stacks, "skip_sb": skip_sb, "moving_button": moving_button, "equity": equity}))
        }
        Command::JsonExport { file, out, scope, depth, node, nodes, threshold, pretty, board, format, display } => {
            let mut args = json!({"path": file, "scope": scope, "depth": depth, "nodes": nodes, "threshold": threshold, "pretty": pretty, "format": format, "display": display});
            for (key, value) in [("output", json!(out)), ("node", json!(node)), ("board", json!(board))] {
                if !value.is_null() {
                    args[key] = value;
                }
            }
            call("json_export", &args)
        }
        Command::Postflop { action } => postflop(action),
        Command::Upi { commands } => upi(commands.clone(), cli.json),
        Command::GtowRange { text, combos, file, line, actor } => {
            let mut src = json!({});
            if let Some(t) = text {
                src["text"] = json!(t);
            }
            if let Some(path) = combos {
                let raw = std::fs::read_to_string(path).context(path)?;
                let numbers: Vec<f64> = raw
                    .split(|c: char| c.is_whitespace() || c == ',' || c == '[' || c == ']')
                    .filter(|t| !t.is_empty())
                    .map(|t| t.parse::<f64>().map_err(|_| err!("{path}: {t:?} is not a number")))
                    .collect::<Result<_, _>>()?;
                src["combos"] = json!(numbers);
            }
            if let Some(f) = file {
                src["file"] = json!(f);
                src["line"] = json!(line.clone().unwrap_or_default());
                src["actor"] = json!(actor);
            }
            call("gtow_range", &json!({"range": src}))
        }
        Command::Call { operation, arguments } => {
            // `@file` reads the arguments from a file (long arguments, such as steps or EVs per hand).
            let text = match arguments.strip_prefix('@') {
                Some(file) => std::fs::read_to_string(file).context(file)?,
                None => arguments.clone(),
            };
            let args: Value = serde_json::from_str(&text).context("arguments are not JSON")?;
            call(operation, &args).map_err(nothing_stays_open)
        }
        Command::Ops { topic: Some(topic), .. } => theta_api::reference::topic(topic),
        Command::Ops { topic: None, markdown } => {
            let ops = theta_api::operations();
            let text = if *markdown {
                // Without the line break println adds: the file ends as the function's text does.
                theta_api::reference::markdown().trim_end().to_string()
            } else {
                theta_api::reference::names()
            };
            let list: Vec<Value> = ops
                .into_iter()
                .map(|o| json!({"name": o.name, "description": o.description, "input_schema": o.input_schema}))
                .collect();
            Ok(theta_api::Output { json: json!({"operations": list}), text })
        }
        Command::Models { action } => match action {
            ModelsAction::List => call("model_list", &json!({})),
            ModelsAction::Show { name } => call("model_get", &json!({"name": name})),
            ModelsAction::Copy { from, to } => call("model_copy", &json!({"from": from, "to": to})),
            ModelsAction::Delete { name } => call("model_delete", &json!({"name": name})),
            ModelsAction::Save { name, file, overwrite } => {
                let text = std::fs::read_to_string(file).context(file)?;
                let profile: Value = serde_json::from_str(&text).context(file)?;
                call("model_save", &json!({"name": name, "profile": profile, "overwrite": overwrite}))
            }
            ModelsAction::Vault { player, site, format, tour_type, since, min_n, save, db, no_corrections } => {
                let mut a = json!({});
                for (k, v) in [("player", player), ("site", site), ("format", format), ("tour_type", tour_type), ("since", since), ("save", save), ("db", db)] {
                    if let Some(v) = v {
                        a[k] = json!(v);
                    }
                }
                if let Some(n) = min_n {
                    a["min_n"] = json!(n);
                }
                if save.is_some() {
                    a["overwrite"] = json!(true);
                }
                if *no_corrections {
                    a["corrections"] = json!(false);
                }
                call("model_from_vault", &a)
            }
        },
        Command::FastPack { action, pack, limit, progress } => {
            let mut args = json!({"action": action, "limit": limit});
            if let Some(p) = pack {
                args["pack"] = json!(p);
            }
            call_watched(Watch::told(*progress), "fast_pack", &args)
        }
        Command::Cache { action } => {
            let cache = theta_api::cache::Cache::from_env()
                .ok_or("the solve cache is off (THETA_CACHE) or has no directory (set THETA_CACHE_DIR)")?;
            match action {
                CacheAction::Stats => {
                    let s = cache.stats();
                    let text = format!(
                        "{} entries, {:.1} MB of {:.0} MB, in {}",
                        s.entries,
                        s.bytes as f64 / 1048576.0,
                        s.limit_bytes as f64 / 1048576.0,
                        cache.dir.display()
                    );
                    Ok(theta_api::Output { json: json!(s), text })
                }
                CacheAction::Clear => {
                    let n = cache.clear();
                    Ok(theta_api::Output { json: json!({"removed": n, "dir": cache.dir}), text: format!("removed {n} entries from {}", cache.dir.display()) })
                }
            }
        }
        Command::Tune { quick, thorough, show, reset, no_save } => {
            let profile = if *quick { "quick" } else if *thorough { "thorough" } else { "default" };
            if !*show && !*reset {
                eprintln!("measuring the speed settings ({profile} profile)...");
            }
            call("tune", &json!({"profile": profile, "show": show, "reset": reset, "save": !no_save}))
        }
        Command::Play { stack, ante, ante_bb, ante_type, ante_mode, time_ms, seed, resume, structure, starting_stack, level_minutes, level_hands, resolve, accuracy_of } => {
            let mut extra = json!({});
            if accuracy_of.is_some() {
                extra["accuracy_of"] = rule_word(accuracy_of);
            }
            if let Some(r) = resolve {
                extra["resolve"] = json!(r);
            }
            if let Some(st) = structure {
                let mut t = if matches!(st.as_str(), "turbo" | "hyper" | "live") {
                    json!({"preset": st})
                } else {
                    let text = std::fs::read_to_string(st).context(st)?;
                    if st.to_ascii_lowercase().ends_with(".csv") {
                        json!({"csv": text})
                    } else {
                        let v: serde_json::Value = serde_json::from_str(&text).context(st)?;
                        if v.is_array() { json!({"levels": v}) } else { v }
                    }
                };
                if let Some(x) = starting_stack {
                    t["starting_stack"] = json!(x);
                }
                if let Some(x) = level_minutes {
                    t["level_minutes"] = json!(x);
                }
                if let Some(x) = level_hands {
                    t["level_hands"] = json!(x);
                }
                extra["tournament"] = t;
            }
            play_terminal(*stack, ante.as_deref(), *ante_bb, ante_type.as_deref(), ante_mode, *time_ms, *seed, resume.as_deref(), extra)
        }
        Command::Version => {
            let version = theta_update::built_version().ok_or("this program was built without a version")?;
            Ok(theta_api::Output { json: json!({"version": version}), text: version.to_string() })
        }
        Command::Update { action: UpdateAction::Check } => {
            let status = theta_update::updater()?.check()?;
            Ok(theta_api::Output { json: status.to_json(), text: status.sentence() })
        }
        Command::Update { action: UpdateAction::Apply } => {
            let applied = theta_update::updater()?.apply(&mut |step| eprintln!("{step}")).map_err(|failed| failed.to_string())?;
            let version = applied.version.map_or("?".to_string(), |v| v.to_string());
            Ok(theta_api::Output {
                json: json!({"version": applied.version, "from": applied.from, "to": applied.to}),
                text: format!("Updated to version {version} and built. Restart {} (or the desktop window) if it is running.", theta_runtime::programs::WEBSITE),
            })
        }
    }
}

/// An operation's answer, as far as `T` reads it.
fn answer<T: serde::de::DeserializeOwned>(operation: &str, args: &Value) -> Result<(T, theta_api::Output), Error> {
    let out = call(operation, args)?;
    let read = theta_runtime::words::part(&out.json).context(format_args!("the answer of {operation}"))?;
    Ok((read, out))
}

/// What a command reads of `postflop_load`'s answer.
#[derive(serde::Deserialize)]
struct Opened {
    handle: String,
    #[serde(default)]
    warnings: Vec<Value>,
    #[serde(default)]
    file_info: FileInfo,
    storage_note: Option<String>,
}

#[derive(serde::Deserialize, Default)]
struct FileInfo {
    #[serde(default)]
    notes: Vec<Value>,
}

/// Opens a spot for a command that goes on with it (the handle): what the file has to say goes to stderr, one line each.
fn open_spot(args: &Value) -> Result<String, Error> {
    let (spot, _) = answer::<Opened>("postflop_load", args)?;
    let notes = spot.warnings.iter().chain(&spot.file_info.notes).filter_map(Value::as_str);
    notes.chain(spot.storage_note.as_deref()).for_each(|n| eprintln!("note: {n}"));
    Ok(spot.handle)
}

/// `postflop_save`, with what is not in the file on stderr.
fn save_spot(args: &Value) -> Result<(), Error> {
    #[derive(serde::Deserialize)]
    struct Saved {
        #[serde(default)]
        warnings: Vec<Value>,
    }
    let (saved, _) = answer::<Saved>("postflop_save", args)?;
    saved.warnings.iter().filter_map(Value::as_str).for_each(|w| eprintln!("not in the file: {w}"));
    Ok(())
}

/// `--accuracy-of` as the operations say it: "largest gain" (a shell takes a word without a space).
fn rule_word(rule: &Option<String>) -> Value {
    json!(rule.as_ref().map(|r| r.replace('-', " ")))
}

fn postflop(action: &PostflopAction) -> Result<theta_api::Output, Error> {
    match action {
        PostflopAction::Solve {
            board, pot, stack, small_blind, big_blind, ante, ante_type, oop, ip, bet, raise, bets, cap, allin_threshold, rake, rake_cap, cash, max_bet, max_raises,
            equity, table, bunching, in_pot, depth_bb, players, accuracy, accuracy_of, max_iterations, mode, time_limit, threads, device, memory_mb, save, hands, estimate_only, progress,
        } => {
            let mut b = match bets {
                Some(t) => serde_json::from_str::<Value>(t).context("--bets is not JSON")?,
                None => json!({}),
            };
            for street in ["flop", "turn", "river"] {
                if let Some(x) = bet {
                    b[street]["bet"] = json!(x);
                }
                if let Some(x) = raise {
                    b[street]["raise"] = json!(x);
                }
            }
            if b.as_object().is_some_and(|m| m.keys().all(|k| ["flop", "turn", "river"].contains(&k.as_str()))) {
                // Streets before the board's street are not wanted by the operation: drop them.
                let cards = theta_preflop::cards::parse_board(board).map_or(0, |cards| cards.len());
                for street in &["flop", "turn", "river"][..cards.saturating_sub(3).min(3)] {
                    b.as_object_mut().unwrap().remove(*street);
                }
            }
            let range = |r: &String| -> Result<Value, Error> {
                if r.trim_start().starts_with('{') {
                    serde_json::from_str(r).context("range JSON")
                } else {
                    Ok(json!(r))
                }
            };
            let (oop, ip) = (range(oop)?, range(ip)?);
            let mut args = json!({"board": board, "pot": pot, "stack": stack, "oop_range": oop, "ip_range": ip, "bets": b,
                                  "accuracy": accuracy, "max_iterations": max_iterations, "threads": threads, "hands": hands,
                                  "estimate_only": estimate_only});
            for (key, blind) in [("small_blind", small_blind), ("big_blind", big_blind), ("ante", ante)] {
                if let Some(b) = blind {
                    args[key] = json!(b);
                }
            }
            if let Some(k) = ante_type {
                args["ante_type"] = json!(k.replace('-', "_"));
            }
            if let Some(f) = rake {
                args["rake"] = json!({"fraction": f, "cap": rake_cap});
            }
            let mut caps = json!({});
            if let Some(m) = max_bet {
                caps["max_bet"] = json!(m);
            }
            if let Some(r) = max_raises {
                caps["max_raises_per_street"] = json!(r);
            }
            if caps.as_object().is_some_and(|c| !c.is_empty()) {
                args["caps"] = caps;
            }
            for (key, text) in [("equity", equity), ("table", table)] {
                if let Some(t) = text {
                    args[key] = serde_json::from_str::<Value>(t).context(format_args!("--{key} is not JSON"))?;
                }
            }
            let mut folds = match bunching.as_deref().map(str::trim) {
                None => json!({}),
                Some("none") => json!("none"),
                Some(t) if t.starts_with('{') => serde_json::from_str::<Value>(t).context("--bunching is not JSON")?,
                Some(m) => json!({"method": m}),
            };
            if let (Some(seats), Some(depth), Some(m)) = (&in_pot, depth_bb, folds.as_object_mut()) {
                // The seats' rule (a 3-bet pot by its size, the players at the table) unless the JSON names the folds itself.
                if !["folded", "default", "from_gtow", "from_preflop"].iter().any(|k| m.contains_key(*k)) {
                    let mut who = json!({"in_pot": seats.split([',', ' ']).filter(|s| !s.is_empty()).collect::<Vec<_>>(), "depth_bb": depth});
                    if let Some(n) = players {
                        who["players"] = json!(n);
                    }
                    args["seats"] = who;
                }
            }
            if folds.as_object().is_none_or(|m| !m.is_empty()) {
                args["bunching"] = folds;
            }
            for (k, v) in [("cap", json!(cap)), ("allin_threshold", json!(allin_threshold)), ("cash", json!(cash)),
                           ("memory_mb", json!(memory_mb)), ("save", json!(save)), ("mode", json!(mode)), ("time_limit", json!(time_limit)),
                           ("device", json!(device)), ("accuracy_of", rule_word(accuracy_of))] {
                if !v.is_null() {
                    args[k] = v;
                }
            }
            call_watched(Watch::told(*progress), "postflop_solve", &args)
        }
        PostflopAction::Node { file, line, hands, resolve } => {
            let handle = open_spot(&json!({"file": file, "resolve": resolve}))?;
            call("postflop_node", &json!({"handle": handle, "line": line, "hands": hands}))
        }
        PostflopAction::Lock { file, line, strategy, accuracy, accuracy_of, max_iterations, resolve, earlier, all_runouts, partial, save } => {
            let handle = open_spot(&json!({"file": file, "resolve": resolve}))?;
            let mut args = json!({"handle": handle, "line": line, "accuracy": accuracy, "max_iterations": max_iterations,
                                  "all_runouts": all_runouts, "partial": partial, "accuracy_of": rule_word(accuracy_of)});
            if let Some(e) = earlier {
                args["earlier"] = json!(e);
            }
            if let Some(t) = strategy {
                args["strategy"] = serde_json::from_str(t).context("--strategy is not JSON")?;
            }
            let mut out = call("postflop_lock", &args)?;
            if let Some(path) = save {
                save_spot(&json!({"handle": handle, "save": path}))?;
                out.text.push_str(&format!("\nsaved to {path}"));
            }
            Ok(out)
        }
        PostflopAction::Ladder { file, line, leak, steps, accuracy, accuracy_of, max_iterations, earlier_free, save_to, save, csv } => {
            let handle = open_spot(&json!({"file": file}))?;
            let mut args = json!({"handle": handle, "line": line, "leak": leak, "steps": steps, "accuracy": accuracy,
                                  "max_iterations": max_iterations, "earlier_at_theory": !earlier_free, "accuracy_of": rule_word(accuracy_of)});
            if let Some(d) = save_to {
                args["save_to"] = json!(d);
            }
            #[derive(serde::Deserialize)]
            struct Kept {
                /// Its place among the spot's ladders.
                index: usize,
            }
            let (Kept { index }, mut out) = answer("postflop_ladder", &args)?;
            if let Some(path) = csv {
                call("postflop_ladders", &json!({"handle": handle, "index": index, "format": "csv", "file": path}))?;
                out.text.push_str(&format!("\nCSV written to {path}"));
            }
            if let Some(path) = save {
                save_spot(&json!({"handle": handle, "save": path}))?;
                out.text.push_str(&format!("\nsaved to {path}"));
            }
            Ok(out)
        }
    }
}

/// UPI pass-through: each line goes to the `upi` operation in one kept session, and its reply is
/// printed as it comes (with --json, one JSON object per line).
fn upi(commands: Option<String>, as_json: bool) -> Result<theta_api::Output, Error> {
    use std::io::{BufRead, Write};
    let lines: Box<dyn Iterator<Item = String>> = match commands {
        Some(text) => Box::new(text.lines().map(String::from).collect::<Vec<_>>().into_iter()),
        None => Box::new(std::io::stdin().lock().lines().map_while(Result::ok)),
    };
    #[derive(serde::Deserialize)]
    struct Reply {
        handle: Option<Value>,
        replies: Vec<Value>,
    }
    let mut handle: Option<Value> = None;
    let mut out = std::io::stdout().lock();
    for line in lines {
        if line.trim() == "exit" {
            break;
        }
        let mut args = json!({"commands": [line]});
        match &handle {
            Some(h) => args["handle"] = h.clone(),
            None => args["keep"] = json!(true),
        }
        let (said, reply) = answer::<Reply>("upi", &args)?;
        handle = handle.or(said.handle);
        if as_json {
            for r in &said.replies {
                let _ = writeln!(out, "{r}");
            }
        } else {
            let _ = write!(out, "{}", reply.text);
        }
        let _ = out.flush();
    }
    if let Some(h) = handle {
        let _ = call("postflop_close", &json!({"handle": h}));
    }
    std::process::exit(0);
}

/// `theta play`: the interactive terminal game over the play_* operations.
#[allow(clippy::too_many_arguments)]
fn play_terminal(
    stack: f64,
    ante: Option<&str>,
    ante_bb: Option<f64>,
    ante_type: Option<&str>,
    ante_mode: &str,
    time_ms: u64,
    seed: Option<u64>,
    resume: Option<&str>,
    extra: serde_json::Value,
) -> Result<theta_api::Output, Error> {
    use std::io::BufRead;
    /// What the terminal reads of Play's answers.
    #[derive(serde::Deserialize)]
    struct Game {
        session: String,
        hand: Option<Hand>,
    }
    #[derive(serde::Deserialize)]
    struct Hand {
        number: u64,
        finished: bool,
        log: Vec<Action>,
    }
    #[derive(serde::Deserialize)]
    struct Action {
        who: String,
        street: String,
        kind: String,
        amount_bb: f64,
        to_bb: f64,
        allin: bool,
    }
    let (first, shown) = match resume {
        Some(id) => answer::<Game>("play_state", &json!({"session": id}))?,
        None => {
            let mut args = json!({"stack_bb": stack, "time_ms": time_ms});
            if let Some(a) = ante_bb {
                (args["ante"], args["ante_bb"], args["ante_mode"]) = (json!("custom"), json!(a), json!(ante_mode));
                if let Some(kind) = ante_type {
                    args["ante_type"] = json!(kind.replace('-', "_"));
                }
            } else if let Some(a) = ante {
                args["ante"] = json!(a);
            }
            if let Some(s) = seed {
                args["seed"] = json!(s);
            }
            for (k, v) in extra.as_object().into_iter().flatten() {
                args[k] = v.clone();
            }
            eprintln!("theta is getting its preflop strategy ready...");
            answer("play_new", &args)?
        }
    };
    let id = first.session.clone();
    println!("Session {id} (resume with: theta play --resume {id})\n");
    let mut seen = 0usize;
    let show = |hand: &Option<Hand>, text: &str, seen: &mut usize| {
        if let Some(Hand { log, .. }) = hand {
            for Action { who, street, kind, amount_bb, to_bb, allin } in log.iter().skip(*seen) {
                if !matches!(kind.as_str(), "ante" | "small_blind" | "big_blind") {
                    let amount = match kind.as_str() {
                        "call" => format!(" {amount_bb:?}bb"),
                        "bet" | "raise" => format!(" to {to_bb:?}bb"),
                        _ => String::new(),
                    };
                    println!("  [{street}] {who} {kind}{amount}{}", if *allin { " (all-in)" } else { "" });
                }
            }
            *seen = log.len();
        }
        println!("{text}");
    };
    show(&first.hand, &shown.text, &mut seen);
    let act = |args: Value| answer::<Game>("play_act", &args).map(Some);
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(&cmd) = words.first() else { continue };
        let result = match cmd {
            "q" | "quit" => break,
            "s" => call("play_review", &json!({"session": id})).map(|o| {
                println!("{}", o.text);
                None
            }),
            "r" => {
                let mut args = json!({"session": id});
                let n = words.get(1).and_then(|w| w.parse::<u64>().ok()).or_else(|| {
                    answer::<Game>("play_state", &json!({"session": id})).ok().and_then(|(g, _)| Some(g.hand?.number))
                });
                if let Some(n) = n {
                    args["hand"] = json!(n);
                }
                call("play_review", &args).map(|o| {
                    println!("{}", o.text);
                    None
                })
            }
            "p" | "u" => act(json!({"session": id, "action": if cmd == "p" { "pause" } else { "resume" }})),
            "d" => {
                seen = 0;
                act(json!({"session": id, "action": "deal"}))
            }
            "f" | "x" | "c" | "a" => act(json!({"session": id, "action": cmd})),
            "b" => match words.get(1).and_then(|w| w.trim_end_matches("bb").parse::<f64>().ok()) {
                Some(to) => act(json!({"session": id, "action": "bet", "to_bb": to})),
                None => Err("b needs the total in big blinds, e.g. b 7.5".into()),
            },
            _ => Err("moves: f x c b <bb> a; d deal; r [hand] review; s stats; p pause, u resume (tournament); q quit".into()),
        };
        match result {
            Ok(Some((Game { hand, .. }, out))) => {
                if hand.as_ref().is_some_and(|h| seen > h.log.len()) {
                    seen = 0;
                }
                show(&hand, &out.text, &mut seen);
                if hand.is_some_and(|h| h.finished) {
                    println!("(d: next hand, r: review this hand)");
                }
            }
            Ok(None) => {}
            Err(e) => println!("{e}"),
        }
    }
    call("play_end", &json!({"session": id}))
}

/// A NaN or an infinity in an argument (alone or in a comma list): clap reads it as an f64, and `json!` turns it into
/// null, which the API takes as "not given" and so replaces by its default (`--accuracy nan` solved at 0.5).
fn non_finite(arg: &str) -> Option<String> {
    let value = arg.split_once('=').map_or(arg, |(_, v)| v);
    value.split(',').map(str::trim).find(|w| w.parse::<f64>().is_ok_and(|x| !x.is_finite())).map(str::to_string)
}

/// A handle of an earlier call: this program ends after each call, and a solved spot ends with it.
fn nothing_stays_open(e: Error) -> Error {
    if !e.is(theta_runtime::fault::Code::Gone) {
        return e;
    }
    let server = theta_runtime::programs::WEBSITE;
    e.reworded(|e| format!(
        "{e}: each call of this program ends with nothing open. Solve with \"save\" and give \"file\" in place of \
         \"handle\" where the operation takes it, or call the same operations over HTTP ({server} http), which keeps solved spots"
    ))
}

/// Ends the program with what clap says of the arguments; of a number that is not read, in words a player understands.
fn refuse_arguments(e: clap::Error) -> ! {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    use std::error::Error;
    use theta_runtime::number_text::{no_number, Asked};
    let named = |kind| match e.get(kind) {
        Some(ContextValue::String(text)) => Some(text.as_str()),
        _ => None,
    };
    let asked = e.source().and_then(|why| match () {
        () if why.is::<std::num::ParseIntError>() => Some(Asked::Whole),
        () if why.is::<std::num::ParseFloatError>() => Some(Asked::Any),
        () => None,
    });
    if let (ErrorKind::ValueValidation, Some(asked), Some(argument), Some(text)) = (e.kind(), asked, named(ContextKind::InvalidArg), named(ContextKind::InvalidValue)) {
        eprintln!("error: {argument}: {}", no_number(text, asked));
        std::process::exit(2);
    }
    e.exit()
}

fn main() {
    // x86_64: the x86-64-v3 build beside this one, if any (on by default; THETA_X86_LEVEL=baseline: off).
    theta_runtime::x86_level::select_build();
    theta_runtime::environment::start();
    if let Some(word) = std::env::args().skip(1).find_map(|a| non_finite(&a)) {
        eprintln!("error: \"{word}\" is not a finite number");
        std::process::exit(2);
    }
    let cli = Cli::try_parse().unwrap_or_else(|e| refuse_arguments(e));
    if cli.no_tune {
        theta_api::tune::set_auto(false);
    }
    theta_runtime::files::refusals_name(theta_runtime::files::WayToReplace::Flag);
    if cli.replace {
        theta_api::replace_files();
    }
    match run(&cli) {
        Ok(out) => {
            // A reader that stops early (`| head`) is not an error.
            use std::io::Write;
            let _ = writeln!(std::io::stdout().lock(), "{}", if cli.json { out.json.to_string() } else { out.text });
            // The answer is there, the file asked for is not: a script must see that.
            if theta_runtime::unsaved::why(&out.json).is_some() {
                std::process::exit(1);
            }
        }
        Err(e) => {
            e.log();
            if cli.json {
                eprintln!("{}", json!({"error": e.to_string()}));
            } else {
                eprintln!("error: {e}");
            }
            std::process::exit(1);
        }
    }
}

#[derive(Subcommand)]
enum DatagenAction {
    /// The built-in mixes (theta/datagen/mixes.json), blocks and reserved ranges.
    Mixes,
    /// What this program is built from, as records name it: the solver id (a hash of everything that can change a label), the commit, target, features and compiler, and the label version it is listed under.
    Built,
    /// The spots numbers N.. of a mix draw (one canonical JSON line each; the same on every machine).
    Draw {
        #[arg(long)]
        mix: u32,
        n: u64,
        #[arg(long, default_value_t = 1)]
        count: u64,
    },
    /// Check records (.jsonl or .jsonl.zst): schema (an older form is refused by its version), mix, what it was made for, reserved
    /// numbers, block and slot, the spot redrawn, labels finite, accuracy target. Exit 1 when any is refused.
    Validate {
        files: Vec<std::path::PathBuf>,
        #[arg(long)]
        mix: Option<u32>,
        #[arg(long)]
        block: Option<u64>,
        /// With --of: the slot every record must be.
        #[arg(long, requires = "of")]
        slot: Option<u64>,
        #[arg(long, requires = "slot")]
        of: Option<u64>,
        /// The net being trained, as its dataset folder (e.g. flop-leaf/2p/chip): records and shards of another
        /// net, pot size or payoff are refused (wrong_net).
        #[arg(long)]
        net: Option<String>,
        /// Labels to train on: refuse failed solves and solves that stopped above their target.
        #[arg(long)]
        converged: bool,
    },
    /// Check the Hugging Face token (HF_TOKEN) and dataset (HF_DATASET): PASS / FAIL lines with the account and
    /// the token's scope, a read of the file list and, with --write, a write probe that commits nothing. Never
    /// prints the token.
    CheckSecret {
        #[arg(long)]
        write: bool,
        /// Scratch folder for the requests (default: the system's temporary folder).
        #[arg(long)]
        scratch: Option<std::path::PathBuf>,
    },
    /// The re-solve check: validate every record of the shards not checked before (see --previous) and re-solve
    /// --percent of them with this build (--device: cpu, gpu, or other = the device that did not make the record);
    /// writes the cumulative counts to --out (what the fleet page shows). Reads HF_DATASET with HF_TOKEN
    /// (read-only is enough), or --dry-run DIR.
    ResolveCheck {
        #[arg(long, conflicts_with = "dry_run", required_unless_present = "dry_run")]
        hub: bool,
        #[arg(long)]
        dry_run: Option<std::path::PathBuf>,
        /// The last result (its list of checked shards is skipped and its counts carried on).
        #[arg(long)]
        previous: Option<std::path::PathBuf>,
        #[arg(long)]
        out: std::path::PathBuf,
        #[arg(long, default_value_t = 1.0)]
        percent: f64,
        #[arg(long, default_value_t = 20)]
        max_shards: usize,
        /// Slack on top of the two solves' error bars (best response minus EV), % of the pot.
        #[arg(long, default_value_t = 0.1)]
        tolerance: f64,
        #[arg(long)]
        git_sha: Option<String>,
        #[arg(long, default_value = "cpu")]
        device: String,
    },
    /// datagen-ci (.github/workflows/ci.yml): one spot of the open mix in block ci (slot = --run), uploaded
    /// through the validator with a status file; then one record of another block re-solved and compared within
    /// the error bars. Exit 1 only when the re-solve disagrees or a step fails.
    Ci {
        #[arg(long)]
        run: u64,
        /// A mix to solve instead of the open one (trials; proposed allowed).
        #[arg(long)]
        mix: Option<u32>,
        #[arg(long)]
        work: std::path::PathBuf,
        #[arg(long, conflicts_with = "dry_run", required_unless_present = "dry_run")]
        hub: bool,
        #[arg(long)]
        dry_run: Option<std::path::PathBuf>,
        #[arg(long)]
        git_sha: Option<String>,
        #[arg(long, default_value_t = 0.1)]
        tolerance: f64,
    },
    /// The combo order of every per-combo array (datagen/combo_order.txt).
    ComboOrder,
    /// The pre-flight gate (datagen/preflight.json): exit 1 unless every item passes; no mix opens before.
    Preflight,
    /// The records of these shards (several workers' together) as the lines the trainers read, in the order of their
    /// numbers: class values, weights and the nets' inputs, worked out without solving. Only solves within their target
    /// (--all: every solve with labels); a number met twice is refused.
    Export {
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
        #[arg(long)]
        out: std::path::PathBuf,
        /// As validate's: only records for this net.
        #[arg(long)]
        net: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Exit 1 unless the flop solver can use a GPU here (GPU pods run it at start and stop when it fails).
    GpuCheck,
    /// Pilot step 1 (RECORD_V1_SPEC.md): --count spots of --mix (reserved numbers from 9,050,000) solved at the
    /// --reference target and at each of --targets; time, iterations and per-combo drift per target to --out.
    PilotTargets {
        #[arg(long)]
        mix: u32,
        #[arg(long, default_value_t = 200)]
        count: u64,
        #[arg(long, value_delimiter = ',', default_value = "2,0.5,0.1,0.05")]
        targets: Vec<f64>,
        #[arg(long, default_value_t = 0.01)]
        reference: f64,
        #[arg(long, default_value_t = 20000)]
        max_iterations: u32,
        #[arg(long, default_value = "cpu")]
        device: String,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Make records: slot K of S of block B, skipping what the dataset has, resuming a partial shard, uploading
    /// shards (HF_DATASET with HF_TOKEN from the environment, or --dry-run DIR), writing status files; stops on
    /// control/STOP or control/STOP-B-K (in the work folder or the dataset).
    Worker {
        #[arg(long)]
        mix: u32,
        #[arg(long)]
        block: u64,
        #[arg(long)]
        slot: u64,
        #[arg(long)]
        of: u64,
        /// Work folder (partial and waiting shards, status, local control files).
        #[arg(long)]
        work: std::path::PathBuf,
        /// Upload to the Hugging Face dataset HF_DATASET (token: HF_TOKEN in the environment).
        #[arg(long, conflicts_with = "dry_run", required_unless_present = "dry_run")]
        hub: bool,
        /// Write the shards and the commit plan into this folder instead of uploading.
        #[arg(long)]
        dry_run: Option<std::path::PathBuf>,
        /// A machine class such as runpod-rtx4090 or mac-m3pro (never a host name).
        #[arg(long, default_value = "unknown")]
        machine: String,
        #[arg(long, default_value = "cpu")]
        device: String,
        /// Refuse to start unless this program's checkout is at this commit (the program reads it itself).
        #[arg(long)]
        git_sha: Option<String>,
        /// Run a mix that is only proposed (trials).
        #[arg(long)]
        allow_proposed: bool,
        #[arg(long)]
        max_spots: Option<u64>,
        /// Stop at this time (unix seconds).
        #[arg(long)]
        stop_at: Option<f64>,
        /// Close a shard at this many MB of JSON lines or after this many minutes.
        #[arg(long, default_value_t = 400)]
        shard_mb: u64,
        #[arg(long, default_value_t = 60.0)]
        shard_minutes: f64,
        /// Upload the status file at least this often (it also goes with every shard).
        #[arg(long, default_value_t = 30.0)]
        status_upload_minutes: f64,
        /// Look for a STOP in the dataset this often.
        #[arg(long, default_value_t = 5.0)]
        control_minutes: f64,
    },
}

fn datagen(action: &DatagenAction) -> Result<theta_api::Output, Error> {
    use theta_api::datagen::cli;
    let done = match action {
        DatagenAction::Mixes => cli::mixes_cmd(),
        DatagenAction::Built => cli::built_cmd(),
        DatagenAction::ResolveCheck { hub: _, dry_run, previous, out, percent, max_shards, tolerance, git_sha, device } => {
            let target = match dry_run {
                Some(d) => cli::Target::DryRun(d.clone()),
                None => cli::Target::Hub,
            };
            cli::resolve_check_cmd(target, previous.clone(), out.clone(), *percent, *max_shards, *tolerance, cli::built_from(git_sha.as_deref())?.git, device)
        }
        DatagenAction::Ci { run, mix, work, hub: _, dry_run, git_sha, tolerance } => {
            let target = match dry_run {
                Some(d) => cli::Target::DryRun(d.clone()),
                None => cli::Target::Hub,
            };
            cli::ci_cmd(*run, *mix, target, work.clone(), cli::built_from(git_sha.as_deref())?, *tolerance)
        }
        DatagenAction::ComboOrder => cli::combo_order_cmd(),
        DatagenAction::Preflight => cli::preflight_cmd(),
        DatagenAction::GpuCheck => cli::gpu_check_cmd(),
        DatagenAction::PilotTargets { mix, count, targets, reference, max_iterations, device, out } => cli::pilot_targets_cmd(*mix, *count, targets.clone(), *reference, *max_iterations, device, out.clone()),
        DatagenAction::CheckSecret { write, scratch } => cli::check_secret_cmd(scratch.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("theta-datagen-check-{}", std::process::id()))), *write),
        DatagenAction::Draw { mix, n, count } => cli::draw_cmd(*mix, *n, *count),
        DatagenAction::Export { files, out, net, all } => {
            let net = net.as_deref().map(theta_api::datagen::mixes::NetSpec::parse).transpose()?;
            cli::export_cmd(files, &theta_api::datagen::record::Expect { net, converged: !all, ..Default::default() }, out)
        }
        DatagenAction::Validate { files, mix, block, slot, of, net, converged } => {
            let net = net.as_deref().map(theta_api::datagen::mixes::NetSpec::parse).transpose()?;
            let expect = theta_api::datagen::record::Expect { mix: *mix, block: *block, slot: slot.zip(*of), net, converged: *converged };
            cli::validate_cmd(files, &expect)
        }
        DatagenAction::Worker { mix, block, slot, of, work, hub: _, dry_run, machine, device, git_sha, allow_proposed, max_spots, stop_at, shard_mb, shard_minutes, status_upload_minutes, control_minutes } => {
            let mut o = theta_api::datagen::worker::Options::new(*mix, *block, *slot, *of, work.clone(), cli::built_from(git_sha.as_deref())?);
            o.machine = machine.clone();
            o.allow_proposed = *allow_proposed;
            o.max_spots = *max_spots;
            o.stop_at = *stop_at;
            o.shard_bytes = shard_mb << 20;
            o.shard_seconds = shard_minutes * 60.0;
            o.status_upload_seconds = status_upload_minutes * 60.0;
            o.control_seconds = control_minutes * 60.0;
            let target = match dry_run {
                Some(d) => cli::Target::DryRun(d.clone()),
                None => cli::Target::Hub,
            };
            cli::worker_cmd(&o, target, device)
        }
    };
    Ok(done?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nash(args: &[&str]) -> Result<Value, Error> {
        let mut argv = vec!["theta", "nash", "--stacks", "1000,1000,1000", "--blinds", "100,50,0"];
        argv.extend_from_slice(args);
        let Command::Nash(a) = Cli::try_parse_from(argv).map_err(Error::from_cause)?.command else { unreachable!() };
        nash_arguments(&a)
    }

    /// `--fgs` alone is the automatic depth; a number or rules replace it, and it never swallows the next flag.
    #[test]
    fn fgs_depth_is_automatic_unless_given() {
        let equity = |fgs: &[&str]| {
            let mut args = vec!["--icm", "50,30,20", "--fgs"];
            args.extend_from_slice(fgs);
            nash(&args).map(|a| a["equity"].clone())
        };
        for auto in [&[][..], &["auto"], &["--iterations", "50"]] {
            let e = equity(auto).unwrap();
            assert!(e["depth_rules"] == "auto" && e.get("depth").is_none(), "{e}");
        }
        assert_eq!(equity(&["2"]).unwrap()["depth"], 2);
        assert_eq!(equity(&["2,4,1;2,10,0"]).unwrap()["depth_rules"], "2,4,1;2,10,0");
        assert!(equity(&["deep"]).unwrap_err().to_string().contains("--fgs takes a depth"));
    }

    /// Flags the chosen equity model ignores were dropped: `--satellite 2,100 --fgs 3` solved a plain satellite and
    /// `--fgs 2` without `--icm` solved chip EV, both with exit 0.
    #[test]
    fn nash_refuses_flags_its_model_would_drop() {
        assert_eq!(nash(&["--icm", "50,30,20", "--fgs", "2"]).unwrap()["equity"]["model"], "fgs");
        for (args, error) in [
            (&["--fgs", "2"][..], "--fgs needs --icm"),
            (&["--satellite", "2,100", "--fgs", "3"], "--fgs needs --icm"),
            (&["--icm", "50,30,20", "--fgs-next-level", "2,200,100,0"], "--fgs-next-level needs --fgs"),
            (&["--mtt-others", "900,800"], "--mtt-others needs"),
            (&["--satellite", "2,100", "--rake", "0.05,3"], "--satellite takes neither"),
            (&["--satellite", "2,100", "--mystery", "100,4"], "--satellite takes neither"),
        ] {
            assert!(nash(args).unwrap_err().to_string().contains(error), "{args:?}");
        }
    }

    /// `theta nash` had no way to name the device but THETA_DEVICE.
    #[test]
    fn nash_takes_a_device() {
        let fgs = ["--icm", "50,30,20", "--fgs", "2", "--device"];
        for device in ["auto", "cpu", "gpu", "gpu_only"] {
            assert_eq!(nash(&[&fgs[..], &[device]].concat()).unwrap()["device"], device);
        }
        assert!(nash(&[&fgs[..], &["fast"]].concat()).is_err());
        assert!(nash(&[]).unwrap().get("device").is_none());
    }

    /// Flags that were silently ignored: --rake-cap without --rake, --pko with --bounty (the pko won), the stacks and
    /// model flags of `bubble` with a saved hand.
    #[test]
    fn ignored_flags_are_refused() {
        let parse = |args: &[&str]| Cli::try_parse_from(args.iter().copied()).map(|_| ()).map_err(|e| e.to_string());
        assert!(parse(&["theta", "postflop", "solve", "--board", "Ks7h2d", "--pot", "10", "--stack", "100", "--oop", "AA", "--ip", "KK", "--rake-cap", "3"]).is_err());
        assert!(parse(&["theta", "nash", "--stacks", "1000,1000", "--blinds", "100,50,0", "--icm", "50,30", "--pko", "10,10", "--bounty", "5"]).is_err());
        let cli = Cli::try_parse_from(["theta", "bubble", "hand.hrcz", "--icm", "50,30,20"]).unwrap();
        assert!(run(&cli).unwrap_err().to_string().contains("either the file"));
    }

    /// A repeated --add saved nothing (four values matched no NAME RANGE pair), with exit 0.
    #[test]
    fn ranges_add_saves_every_pair() {
        let td = theta_runtime::tempdir::TempDir::new("cli-ranges");
        let file = td.join("custom.json");
        let file = file.to_str().unwrap();
        let cli = Cli::try_parse_from(["theta", "ranges", file, "--add", "Open UTG", "22+", "--add", "Open BTN", "AKs"]).unwrap();
        let out = run(&cli).unwrap();
        let names: Vec<&str> = out.json["ranges"].as_array().unwrap().iter().filter_map(|r| r["name"].as_str()).collect();
        assert!(names.contains(&"Open UTG") && names.contains(&"Open BTN"), "{names:?}");
    }

    /// `--accuracy nan` became JSON null, the API's "not given": the default was solved instead, with exit 0.
    #[test]
    fn non_finite_numbers_are_found() {
        for arg in ["nan", "NaN", "inf", "-inf", "Infinity", "1e999", "1,nan", "--accuracy=nan", "0.05, inf"] {
            assert!(non_finite(arg).is_some(), "{arg}");
        }
        for arg in ["0.5", "1,2,3", "--accuracy=0.5", "AKs,QQ+", "infinite", "nancy", "Ks7h2d"] {
            assert_eq!(non_finite(arg), None, "{arg}");
        }
    }
}
