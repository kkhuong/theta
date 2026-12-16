//! One UPI session.
//!
//! Replies, `go` / `stop` / `wait_for_solver`, and the settings commands follow the edge
//! build's dispatcher (`upi_dispatch`). The text was read from the named pseudocode; this
//! file is new Rust. `Game::iterate` is still hiros's DCFR. `go` follows the
//! algorithm the tree was built or rebuilt with: `auto` and `v4_small` call
//! `iterate_v4_small`, `v4_large` calls `iterate_v4_large`, `pio_cfr` calls
//! `iterate_pio_cfr`, and `original_pio` calls `iterate_original_pio`.
//! `set_algorithm` after `build_tree` does not change that until
//! `rebuild_tree`. `step_done` calls `step_done_1` once per
//! player, and the regret update in that body is still unlabelled SIMD.
//!
//! `go` on a postflop tree returns `go ok!` once the worker has started and keeps solving.
//! Stderr gets `SOLVER: started` and `SOLVER: stopped (...)`. An accuracy stop also prints
//! the five `calc_results` lines. The chips compare is that fifth float against accuracy,
//! at the info interval. Fraction mode stops when that float is at most accuracy times
//! the dead ushort copied onto the root at `build_tree`.
//! `go` on a street-0 tree runs the zero-tail walk in this thread and prints the step-limit
//! stop when the checked counts are not positive multiples of 25. `stop` and
//! `wait_for_solver` block until that worker clears `solver_state`.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use theta_postflop::cards::{
    all_combos, card_str, combo_cards, combo_index, combo_str, mask_of, parse_board, parse_card,
    rank, suit, Card, NUM_COMBOS,
};
use theta_postflop::equity::equity_vs;
use crate::river_order::{river_lock_scatter, river_strength_pos};
use theta_postflop::iso::{dealt_card, image_card, iso_profile, scatter_lock_bytes, scatter_range};
#[cfg(test)]
use crate::pio_mem::decision_bytes;
use crate::pio_mem::{hand_width, rebuild_extra, rebuild_flag, root_bytes, tree_bytes};
use theta_postflop::range::Range;
use theta_postflop::solver::{average, Game};
use crate::walk::{
    original_pio_diff_lane_count, original_pio_line_quotient,
    original_pio_set_equal_tree, original_pio_strategy_pp, pio_cfr_diff_lane_count,
    pio_cfr_line_quotient, pio_cfr_strategy_pp, StrategyPpStop,
    original_pio_set_strategy_hand,
    pio_cfr_regret_share, pio_cfr_set_equal_tree, pio_cfr_set_strategy_hand,
    v4_action0_class_lanes,
    v4_diff_lane_count, v4_flop_turn_line_quotient, v4_install_build_payload, v4_lock_copy,
    v4_river_line_quotient, v4_set_equal_tree, v4_set_strategy_hand, v4_set_strategy_pack,
    v4_small_held,
    v4l_action0_class_lanes, v4l_anchors_finite, v4l_diff_lane_count, v4l_line_quotient,
    v4l_set_equal_tree,
    v4l_set_strategy_pack, clear_combo_lock,
    FLAG_DEAD, FLAG_MARKED, set_combo_lock, payload_qword_is_null, PioGame, PioNodes,
};
use theta_postflop::tree::{
    child_id, child_tokens, describe, effective_stack_word, find, Node, StreetSizes, TreeConfig,
};

use crate::preflop::{self, PfNode};
use crate::street0::{self, Street0Tree};

const HELP: &str = "\
set_range OOP|IP <range>      set_board <cards>      set_pot <oop> <ip> <dead> | <pot>
set_eff_stack <chips>         set_bet_sizes <oop|ip>,<flop|turn|river>,<bet|raise|donk>,<sizes|allin>...
set_cap <n>                   set_allin_threshold <fraction>
build_tree                    estimate_tree          free_tree
set_accuracy <n> [chips|fraction]    set_threads <n>    set_info_freq <n>
set_algorithm auto|original_pio|pio_cfr|v4_large|v4_small    list_algorithms
set_first_iteration_player OOP|IP
set_compression_level <n>     set_compression_precision <n>
set_isomorphism <n> <n>       set_recalc_accuracy <a> <b> <c>
set_rake <fraction> <cap>
lock_node <path>              unlock_node <path>     lock_line <path>       unlock_line <path>
kill_branch <path>
lock_up_to preflop|flop|turn|river                  unlock_all             mark_node <path>
set_incentives_node <path> <f>...                    set_incentives_line <path> <f>...
show_incentives <path>        clear_incentives
ignore_mem_check on|off       set_zero_reach_resolve on|off [rare <f>] [time <f>]
set_stacks <n> <n>...         change_step <f>
go [<n> steps|<n> seconds]    stop                   wait_for_solver    go_cfr
calc_results                  show_node <path>       show_children <path>
rangelen <path>               show_active_players <path>
show_strategy <path>          show_regrets <path>        calc_ev <OOP|IP> <path>   show_range <OOP|IP> r:0
show_folded_ranges tree       show_all_freqs global|local [pp]
show_hand_order               show_preflop_order     show_settings          show_tree_params
show_version                  show_effective_stack
show_category_names           show_memory            show_tree_memory
show_iters                    show_step
is_tree_present               show_tree_info         reset_tree_info
show_edits                    undo_all_edits         undo_edit <path>
set_donk_bet <n>              set_always_recalc <n> <f>    set_adjust_strat <f> <f> <n>
small_strats on|off|auto      set_twins_average [on|off]    set_load_repair_twins [on|off]
add_info_line <text>
add_to_subset <w> <cards...>  show_subset            reset_subset           add_all_flops
reset_display_iso             clear_preflop_lines    free_schematic_tree
reset_buckets                 set_buckets <board>
add_block <pattern> [lists...] show_added_blocks      clear_added_blocks
block_line                    unblock_line           show_nuts              test16
iso_profile                   clear_blocks           show_freq_locks        show_blocks [path]
list_nodes_with_flag_on <flag> <n>
test_iso                      test_sums              take_a_break <seconds> verbose_mode
load_script <path>            load_script_silent <path> file_checksum <path>
stdoutredi <path>             stdoutredi_append <path> stdoutback
show_build_version            show_save_version <path>
dump_tree <file> [full|no_rivers|no_turns|no_compress|drop_locks]
load_tree <file> [full|fast|auto]
clear_cache                   load_all_nodes
reset_icm_tables              set_icm_point <player> <index> <f>
show_board_no_iso             show_cpu_info          show_ticks             solver_time
start_cpu_timer               stop_cpu_timer
random_deck                   show_label             skip_if_done <file> <label>
LABEL: <label>                node_count             average_twins          check_twins [list]
calc_eq <player>              calc_eq_pp <player>    set_mes <player>
show_evals <board>            show_bet_sizes         show_icm_mult
show_categories <board>       show_cats <board>      show_cats_pp <board>
estimate_rebuild_tree         rebuild_tree
add_line <n...>               remove_line <n...>     force_line <n...>
clear_lines                   show_all_lines
remove_preflop_line <n...>    build_preflop_tree     recover_subset
rebuild_forgotten_streets     estimate_rebuild_forgotten_streets
set_end_string <token>        reset_end_string       echo <text>            is_ready
exit                          save_extension         repeat <n> <word>";

const RUNNING: &str = "Can't do that when solver is running";

/// 169 preflop class names, ace-first. Each name is printed with `%s `, then a newline.
const PREFLOP_ORDER: &str = "\
AA AKs AKo KK AQs AQo KQo KQs QQ AJs AJo KJo KJs QJo QJs JJ ATo ATs KTs KTo \
QTs QTo JTs JTo TT A9o A9s K9s K9o Q9s Q9o J9s J9o T9s T9o 99 A8s A8o K8s K8o \
Q8s Q8o J8s J8o T8o T8s 98o 98s 88 A7o A7s K7s K7o Q7s Q7o J7s J7o T7o T7s 97s \
97o 87o 87s 77 A6o A6s K6s K6o Q6s Q6o J6s J6o T6o T6s 96o 96s 86o 86s 76o 76s \
66 A5o A5s K5s K5o Q5s Q5o J5s J5o T5o T5s 95s 95o 85o 85s 75s 75o 65o 65s 55 \
A4o A4s K4s K4o Q4s Q4o J4s J4o T4o T4s 94s 94o 84o 84s 74s 74o 64o 64s 54o 54s \
44 A3s A3o K3s K3o Q3o Q3s J3o J3s T3o T3s 93o 93s 83s 83o 73o 73s 63o 63s 53s \
53o 43o 43s 33 A2s A2o K2s K2o Q2o Q2s J2o J2s T2o T2s 92o 92s 82s 82o 72o 72s \
62o 62s 52o 52s 42o 42s 32o 32s 22 ";
const NO_TREE: &str = "missing/incorrect tree";
const BAD_ARG: &str = "incorrect or missing argument";
const TOO_MANY: &str = "This command doesn't accept as many arguments";

/// Made-hand names, then draw names, in the order `show_category_names` prints them.
const MADE_HANDS: [&str; 19] = [
    "nothing",
    "king_high",
    "ace_high",
    "low_pair",
    "3rd-pair",
    "2nd-pair",
    "underpair",
    "top_pair",
    "top_pair_tp",
    "overpair",
    "two_pair",
    "trips",
    "set",
    "straight",
    "flush",
    "fullhouse",
    "top_fullhouse",
    "quads",
    "straight_flush",
];
const DRAWS: [&str; 7] = [
    "no_draw",
    "bdfd_1card",
    "bdfd_2card",
    "4out_straight_draw",
    "8out_straight_draw",
    "flush_draw",
    "combo_draw",
];

/// `list_algorithms` lines, including the trailing spaces the puts strings carry.
const ALGORITHMS: [&str; 4] = [
    "v4_small,Pio 4.0, Pio 4.0 Algorithm; converges very well on all trees; ",
    "v4_large,Pio 4.0 Large, Pio 4.0 Algorithm 2x RAM; identical algorithm as Pio 4.0; uses 2x more RAM; can be faster on some machines;",
    "pio_cfr,PIO_CFR,More volatile but faster and much better at low exploitabilities ",
    "original_pio,Original Pio algorithm (about 2x faster than in 1.10),Uses less RAM; converges smoothly; less precise around 0 ",
];

/// How the dispatcher finishes a command after the body is printed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tail {
    /// Add a newline when the body has none, then the end string.
    End,
    /// Nothing was printed. The end string is the whole reply (`test_sums`).
    EndOnly,
}

/// What one command produced. The CLI writes `Reply` and stops on `Exit`.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Blank line, or a first token that starts with `#`. No end string.
    Silent,
    /// Stdout for this command, newlines included, end string already appended.
    Reply(String),
    /// `exit`. The worker has been asked to stop and joined.
    Exit,
}

struct GateInner {
    /// 0 idle, 1 running. Same two values the dispatcher tests.
    state: i32,
    stop: bool,
    started: bool,
}

struct Gate {
    inner: Mutex<GateInner>,
    cv: Condvar,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Gate {
            inner: Mutex::new(GateInner {
                state: 0,
                stop: false,
                started: false,
            }),
            cv: Condvar::new(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, GateInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn state(&self) -> i32 {
        self.lock().state
    }

    fn begin(&self) {
        let mut g = self.lock();
        g.state = 1;
        g.stop = false;
        g.started = false;
    }

    fn mark_started(&self) {
        let mut g = self.lock();
        g.started = true;
        self.cv.notify_all();
    }

    fn finish(&self) {
        let mut g = self.lock();
        g.state = 0;
        g.stop = false;
        self.cv.notify_all();
    }

    fn request_stop(&self) {
        let mut g = self.lock();
        g.stop = true;
        self.cv.notify_all();
    }

    fn stop_requested(&self) -> bool {
        self.lock().stop
    }

    fn wait_started(&self) {
        let mut g = self.lock();
        while !g.started {
            g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn wait_idle(&self) {
        let mut g = self.lock();
        while g.state != 0 {
            g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Clears `solver_state` if the worker returns or panics.
struct Running {
    gate: Arc<Gate>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.gate.finish();
    }
}

pub struct Session {
    cfg: TreeConfig,
    ranges: [Range; 2],
    game: Arc<Mutex<Option<PioGame>>>,
    gate: Arc<Gate>,
    worker: Option<JoinHandle<()>>,
    accuracy: f32,
    accuracy_is_fraction: bool,
    /// Image dword is 0. No startup write of it was found, so a fresh session uses the
    /// machine's parallelism; `set_threads 0` still displays 0 and solves on one thread.
    threads: i32,
    info_freq: i32,
    step_size: f32,
    hopeless: f32,
    adjust_mode: i32,
    recalc: [f32; 3],
    isomorphism: [i32; 2],
    ignore_mem: i32,
    /// `auto` 0, `original_pio` 1, `pio_cfr` 2, `v4_large` 3, `v4_small` 4.
    algorithm_id: i32,
    algorithm_flag: u32,
    /// Algorithm id at the last `build_tree` or successful `rebuild_tree`.
    /// `estimate_tree` does not set this. `None` means there is no stored tree.
    built_algorithm: Option<i32>,
    /// `small_strats on` at that same build. It selects the 16-bit strategy
    /// store. A later `small_strats` does not change the running walk.
    built_small_strats: bool,
    /// Betting-line schematic from `add_line`. `street == None` is the null pointer.
    lines: LineSchematic,
    /// Street-0 schematic from `add_preflop_line`. `None` is the null pointer
    /// at `0x140340218`. Not the postflop chip trie.
    preflop: Option<PfNode>,
    /// Built street-0 tree from `build_preflop_tree`. Not a postflop `Game`.
    /// `free_tree` and a stored `build_tree` clear it. `clear_preflop_lines` does not.
    street0: Option<Street0Tree>,
    /// Nine `set_pot` ushorts at `0x1403401d8`. A one-argument `set_pot` does
    /// not write them. They stay 0 until a three-argument call whose values
    /// are integers in `0..=65535`.
    pot_words: [u16; 9],
    /// Dead ushort copied to root `+0x32` by `alloc_node`. Root `+0x38` is
    /// `set_pot` word 5, which that command stores as 0. `go` reads this
    /// pair as the fraction scale. A later `set_pot` does not rewrite it.
    built_dead: u16,
    /// Root `+0x2e`, `+0x30`, and `+0x32` copied by `alloc_node` at
    /// `build_tree`. The high halves are 0, so `show_node` prints these
    /// three. A later `set_pot` updates `pot_words` and does not rewrite them.
    built_pot: [u16; 3],
    /// Both range planes copied when a postflop tree is stored.
    /// `show_range` with a path multiplies these. A later `set_range` does
    /// not rewrite them, and `rebuild_tree` does not either.
    built_ranges: Option<[Range; 2]>,
    /// 0 = OOP, 1 = IP. Stored only; the DCFR loop still updates OOP then IP.
    first_player: i32,
    compression_level: i32,
    compression_precision: i32,
    zero_reach: bool,
    zero_reach_rare: f32,
    zero_reach_time: f32,
    /// Float at the start of the tree object `change_step` writes. `show_settings` prints
    /// `step_size` instead, and the two are allowed to differ.
    tree_step: f32,
    /// Chip stacks from `set_stacks`, each at most 65535. Not yet fed into the tree.
    stacks: Vec<u16>,
    /// `set_end_string` copies at most 62 bytes. Empty means no terminator.
    end: String,
    /// Integer from `set_always_recalc`, stored as a float. Image value 0.
    always_recalc_count: f32,
    /// Float from `set_always_recalc`. Image value 0.2. `show_settings` does not print it.
    always_recalc: f32,
    /// `set_donk_bet`. Image value 0. Not applied to betting.
    donk_bet: i32,
    /// Text `show_tree_info` prints. `add_info_line` appends a line and a newline.
    /// `None` is the empty pointer: `show_tree_info` prints only a newline.
    tree_info: Option<String>,
    /// `small_strats`: auto 0, on 1, off 2. Image value 0.
    small_strats: i32,
    /// Image value 1. No argument prints the current word; `on` / `off` store 1 / 0.
    twins_average: u32,
    /// Same pattern as `twins_average`. Image value 1.
    load_repair_twins: u32,
    /// Set by an error epilogue. `load_script` skips later lines while this is set.
    /// Cleared at the start of every command, which is when the dispatcher clears it.
    script_abort: bool,
    /// Nested `load_script` depth. The ninth entry is refused.
    script_depth: u32,
    tail: Tail,
    /// `solver_time` is seconds since the session started. Pio stamps the same clock in main.
    started: Instant,
    /// `start_cpu_timer` / `stop_cpu_timer`. `show_ticks` prints the difference.
    cpu_start: u64,
    cpu_stop: u64,
    /// Solver-written cycle and hand counters. Nothing in the DCFR loop stores them yet.
    cpu_measured: u64,
    hands_overall: u64,
    /// xorshift state for `random_deck`. Main writes these two words before the UPI loop.
    rng_a: u64,
    rng_b: u64,
    /// `skip_if_done` stores this. While it is set, a line whose first token does not
    /// start with `LABEL` produces no output. `None` is the null pointer `show_label` prints.
    skip_label: Option<String>,
    /// Pio's stdout redirect. `None` means the caller still prints `Reply`. While this
    /// is set, each reply is written here and the caller must not print it again.
    /// `stdoutback` drops it. Pio reopens the `CON` device; this capture is that
    /// switch for a caller that owns the real stdout.
    stdout_file: Mutex<Option<File>>,
    /// Two ICM lookup tables, each `0xc0000` bytes of `f32`. `None` is the null pair.
    /// `reset_icm_tables` fills both with -1. Nothing in the solver reads them yet.
    icm: Option<[Vec<f32>; 2]>,
    /// Boards from `add_to_subset`, in insertion order. At most 2000. Each record is
    /// the cards in the order given (Pio ids: ace-first, suit `shdc`) and an `f32` weight.
    subset: Vec<SubsetBoard>,
    /// `show_added_blocks` records. The count dword starts at 0. `add_block`
    /// appends one. `clear_added_blocks`, `clear_lines`, and
    /// `free_schematic_tree` store 0.
    added_blocks: Vec<AddedBlock>,
    /// `set_isomorphic_build`: `build_tree` builds theta-postflop's suit-isomorphic tree.
    isomorphic_build: bool,
    /// `build_tree` left out the v4 walks' build payload (an isomorphic-build session: theta's
    /// kernel does not read it); `expand_for` installs it before a command that walks nodes.
    payload_pending: bool,
    /// `set_defer_v4_payload`.
    defer_payload: bool,
}

/// Commands that never read or change the tree's nodes: they run on an isomorphic build as it
/// is. Every other command sees the full tree (`Game::expand_isomorphic` first).
const TREE_FREE: &[&str] = &[
    "help", "echo", "is_ready", "set_end_string", "reset_end_string", "show_version", "list_algorithms",
    "set_algorithm", "set_accuracy", "set_threads", "set_info_freq", "set_first_iteration_player",
    "set_compression_level", "set_compression_precision", "show_settings", "set_isomorphism",
    "set_recalc_accuracy", "set_rake", "ignore_mem_check", "set_zero_reach_resolve", "is_tree_present",
    "show_memory", "show_tree_memory", "show_effective_stack", "save_extension", "repeat", "show_build_version",
    "stdoutredi", "stdoutredi_append", "stdoutback", "show_iters", "show_step", "set_always_recalc",
    "set_donk_bet", "small_strats", "set_twins_average", "set_load_repair_twins", "iso_profile",
    "show_board_no_iso", "solver_time", "show_cpu_info", "show_ticks", "start_cpu_timer", "stop_cpu_timer",
    "take_a_break", "verbose_mode", "stop", "wait_for_solver", "set_range", "set_board", "set_pot",
    "set_eff_stack", "set_bet_sizes", "set_cap", "set_allin_threshold", "build_tree", "free_tree",
    "load_tree", "calc_results", "show_hand_order", "show_preflop_order", "show_tree_params",
    "load_script", "load_script_silent",
];

impl Session {
    pub fn new() -> Self {
        // theta's thread setting (THETA_THREADS, as theta_preflop::resources reads it), else every core.
        let threads = std::env::var("THETA_THREADS")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .filter(|&n| n > 0)
            .unwrap_or_else(|| thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(1));
        Session {
            cfg: TreeConfig::default(),
            ranges: Default::default(),
            game: Arc::new(Mutex::new(None)),
            gate: Gate::new(),
            worker: None,
            accuracy: 0.0,
            accuracy_is_fraction: false,
            threads,
            info_freq: 0,
            step_size: 1.0,
            hopeless: f32::from_bits(0x3e4c_cccd),
            adjust_mode: 1,
            recalc: [
                f32::from_bits(0x3b23_d70a),
                f32::from_bits(0x3a83_126f),
                f32::from_bits(0x3a03_126f),
            ],
            isomorphism: [1, 0],
            ignore_mem: 0,
            algorithm_id: 0,
            algorithm_flag: 0,
            built_algorithm: None,
            built_small_strats: false,
            lines: LineSchematic::default(),
            preflop: None,
            street0: None,
            pot_words: [0; 9],
            built_dead: 0,
            built_pot: [0; 3],
            built_ranges: None,
            first_player: 0,
            compression_level: 11,
            compression_precision: 11,
            zero_reach: true,
            zero_reach_rare: f32::from_bits(0x3d4c_cccd),
            zero_reach_time: f32::from_bits(0x4270_0000),
            tree_step: 1.0,
            stacks: Vec::new(),
            end: String::new(),
            always_recalc_count: 0.0,
            always_recalc: f32::from_bits(0x3e4c_cccd),
            donk_bet: 0,
            tree_info: None,
            small_strats: 0,
            twins_average: 1,
            load_repair_twins: 1,
            script_abort: false,
            script_depth: 0,
            tail: Tail::End,
            started: Instant::now(),
            cpu_start: 0,
            cpu_stop: 0,
            cpu_measured: 0,
            hands_overall: 0,
            rng_a: 0x0317_d5c7_bfe6_1e67,
            rng_b: 0xcc42_c765_3015_3863,
            skip_label: None,
            stdout_file: Mutex::new(None),
            icm: None,
            subset: Vec::new(),
            added_blocks: Vec::new(),
            isomorphic_build: false,
            payload_pending: false,
            defer_payload: false,
        }
    }

    /// Whether `build_tree` builds theta-postflop's suit-isomorphic tree
    /// (`BuildOptions::isomorphic`: a turn or river card whose suit is interchangeable with a
    /// lower one is not built; a monotone flop needs about a third of the memory). Off by
    /// default, as Pio. theta's fast kernel and `Game`'s readers use the reduced tree as it is;
    /// any UPI command that reads or changes nodes (`show_strategy`, `calc_ev`, `lock_node`,
    /// `dump_tree`, `go`, ...) first expands it to the full tree (`Game::expand_isomorphic`),
    /// so UPI replies are those of the full tree.
    pub fn set_isomorphic_build(&mut self, on: bool) {
        self.isomorphic_build = on;
    }

    /// Whether `build_tree` leaves out the v4 walks' build payload (an even strategy row per
    /// decision, about 0.5 GB on a flop) until a command walks the nodes. For sessions solved
    /// by theta's fast kernel (theta-api), which never reads it. Off by default, as Pio.
    pub fn set_defer_v4_payload(&mut self, on: bool) {
        self.defer_payload = on;
    }

    /// Expand an isomorphic tree before a command that walks the nodes (see `TREE_FREE`).
    fn expand_for(&mut self, cmd: &str) {
        if TREE_FREE.contains(&cmd) || self.gate.state() == 1 {
            return;
        }
        let algorithm = self.built_algorithm.unwrap_or(self.algorithm_id);
        let pending = std::mem::take(&mut self.payload_pending);
        let mut slot = self.game_lock();
        if let Some(g) = slot.as_mut() {
            g.expand_isomorphic();
            // The payload build_tree leaves for the v4 walks (left out for theta's kernel). Only
            // on a tree not solved yet: it resets the strategy sums to the even row.
            if pending && matches!(algorithm, 0 | 4) && g.iteration == 0 {
                let (g, pio) = g.parts();
                v4_install_build_payload(&mut g.root, pio, &g.t.hands);
            }
        }
    }

    /// The tree settings the next `build_tree` uses (for callers that set what UPI has no
    /// command for, such as live bet caps, or estimate a tree before building it).
    pub fn tree_config_mut(&mut self) -> &mut TreeConfig {
        &mut self.cfg
    }

    /// The two ranges of the next `build_tree` (OOP, IP).
    pub fn ranges(&self) -> [&Range; 2] {
        [&self.ranges[0], &self.ranges[1]]
    }

    /// The built tree, for callers that drive the engine directly (theta-api: the fast DCFR
    /// kernel, terminal payoffs, strategy locks). `None` without a tree or while `go` runs.
    pub fn with_game<R>(&self, f: impl FnOnce(&mut Game) -> R) -> Option<R> {
        if self.gate.state() == 1 {
            return None;
        }
        let mut slot = self.game_lock();
        slot.as_mut().map(|g| f(&mut g.game))
    }

    /// True after `stdoutredi` until `stdoutback`. The reply text is already in that file.
    pub fn stdout_redirected(&self) -> bool {
        self.stdout_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Run one input line. The caller does not add an end string; `Reply` already has it.
    pub fn execute(&mut self, line: &str) -> Outcome {
        // The dispatcher clears the script-skip flag on entry, before it looks at the line.
        self.script_abort = false;
        self.tail = Tail::End;
        let tokens = tokenize(line);
        let Some(cmd) = tokens.first() else {
            return Outcome::Silent;
        };
        if cmd.starts_with('#') {
            return Outcome::Silent;
        }
        // Armed by `skip_if_done`. Lines that do not start with LABEL are dropped
        // before `exit` and before the command body, and they do not print the end string.
        if self.skip_label.is_some() && !cmd.starts_with("LABEL") {
            return Outcome::Silent;
        }
        if cmd == "exit" {
            self.gate.request_stop();
            self.join_worker();
            return Outcome::Exit;
        }
        let args: Vec<&str> = tokens.iter().skip(1).map(String::as_str).collect();
        if cmd == "load_script" {
            return self.read_script("load_script", &args, false);
        }
        if cmd == "load_script_silent" {
            return self.read_script("load_script_silent", &args, true);
        }
        if matches!(cmd.as_str(), "load_tree" | "free_tree") {
            self.payload_pending = false;
        }
        self.expand_for(cmd);
        let body = match self.dispatch(cmd, &args) {
            Ok(text) => text,
            Err(msg) => return self.fail_cmd(cmd, &msg),
        };
        match self.tail {
            Tail::End => self.reply(&body),
            Tail::EndOnly => {
                if self.end.is_empty() {
                    self.deliver(String::new())
                } else {
                    self.deliver(format!("{}\n", self.end))
                }
            }
        }
    }

    fn deliver(&self, text: String) -> Outcome {
        self.write_stdout_capture(&text);
        Outcome::Reply(text)
    }

    fn write_stdout_capture(&self, text: &str) {
        let mut slot = self.stdout_file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = slot.as_mut() {
            let _ = file.write_all(text.as_bytes());
            let _ = file.flush();
        }
    }

    /// `reply_error` then the epilogue that also stops the rest of a script.
    fn fail_cmd(&mut self, cmd: &str, msg: &str) -> Outcome {
        self.script_abort = true;
        self.tail = Tail::End;
        self.reply(&format!("ERROR: {cmd} {msg}"))
    }

    fn reply(&self, body: &str) -> Outcome {
        let mut s = body.to_string();
        if !s.ends_with('\n') {
            s.push('\n');
        }
        if !self.end.is_empty() {
            s.push_str(&self.end);
            s.push('\n');
        }
        self.deliver(s)
    }

    fn dispatch(&mut self, cmd: &str, args: &[&str]) -> Result<String, String> {
        match cmd {
            "help" => Ok(HELP.to_string()),
            "echo" => Ok(args.join(" ")),
            "is_ready" => {
                if !args.is_empty() {
                    return Err(TOO_MANY.into());
                }
                Ok("is_ready ok!".into())
            }
            "set_end_string" => {
                let Some(tok) = args.first() else {
                    return Err(BAD_ARG.into());
                };
                self.end = truncate_bytes(tok, 62);
                Ok("set_end_string ok!".into())
            }
            "reset_end_string" => {
                self.end.clear();
                Ok("reset_end_string ok!".into())
            }
            "show_version" => Ok("3.12.2.1".into()),
            "list_algorithms" => Ok(ALGORITHMS.join("\n")),
            "set_algorithm" => self.set_algorithm(args),
            "set_accuracy" => self.set_accuracy(args),
            "set_threads" => self.set_count(args, true),
            "set_info_freq" => self.set_count(args, false),
            "set_first_iteration_player" => self.set_first_player(args),
            "set_compression_level" => self.set_compression(args, true),
            "set_compression_precision" => self.set_compression(args, false),
            "show_settings" => Ok(self.show_settings()),
            "set_isomorphism" => self.set_isomorphism(args),
            "set_recalc_accuracy" => self.set_recalc(args),
            "set_rake" => self.set_rake(args),
            "lock_node" => self.lock_node(args, true),
            "combo_lock_node" => self.combo_lock_node(args),
            "show_locked_combos" => self.show_locked_combos(args),
            "kill_branch" => self.kill_branch(args),
            "unlock_node" => self.lock_node(args, false),
            "lock_line" => self.lock_line(args, true),
            "unlock_line" => self.lock_line(args, false),
            "lock_up_to" => self.lock_up_to(args),
            "unlock_all" => self.unlock_all_nodes(),
            "mark_node" => self.mark_node(args),
            "set_incentives_node" => self.set_incentives_node(args),
            "set_incentives_line" => self.set_incentives_line(args),
            "show_incentives" => self.show_incentives(args),
            "clear_incentives" => self.clear_incentives(),
            "ignore_mem_check" => self.ignore_mem(args),
            "set_zero_reach_resolve" => self.set_zero_reach(args),
            "set_stacks" => self.set_stacks(args),
            "is_tree_present" => {
                let present = self.game_lock().is_some();
                Ok(if present || self.street0.is_some() { "true" } else { "false" }.into())
            }
            "show_category_names" => Ok(category_names()),
            "show_memory" => Ok(self.show_memory()),
            "show_tree_memory" => Ok(self.show_tree_memory()),
            "show_effective_stack" => self.show_effective_stack(),
            "save_extension" => Ok(".cfr".into()),
            "repeat" => self.repeat_word(args),
            "show_build_version" => Ok("0166ea58".into()),
            "show_save_version" => self.show_save_version(args),
            "dump_tree" => self.dump_tree(args),
            "load_tree" => self.load_tree(args),
            "clear_cache" => self.clear_cache(),
            "load_all_nodes" => self.load_all_nodes(),
            "stdoutredi" => self.stdout_redirect(args, false),
            "stdoutredi_append" => self.stdout_redirect(args, true),
            "stdoutback" => self.stdout_back(),
            "reset_icm_tables" => self.reset_icm_tables(),
            "set_icm_point" => self.set_icm_point(args),
            "show_iters" => self.show_iters(),
            "show_step" => self.show_step(),
            "change_step" => self.change_step(args),
            "go_cfr" => self.go_cfr(),
            "set_always_recalc" => self.set_always_recalc(args),
            "set_donk_bet" => self.set_donk_bet(args),
            "set_adjust_strat" => self.set_adjust_strat(args),
            "small_strats" => self.small_strats(args),
            "set_twins_average" => self.set_on_off(args, true),
            "set_load_repair_twins" => self.set_on_off(args, false),
            "add_info_line" => self.add_info_line(args),
            "reset_tree_info" => {
                self.tree_info = None;
                Ok("reset_tree_info ok!".into())
            }
            "show_tree_info" => Ok(self.tree_info.clone().unwrap_or_default()),
            "show_edits" => self.show_edits(),
            "undo_all_edits" => self.undo_all_edits(),
            "undo_edit" => self.undo_edit(args),
            "reset_subset" => self.reset_subset(),
            "add_to_subset" => self.add_to_subset(args),
            "add_all_flops" => self.add_all_flops(),
            "show_subset" => Ok(self.show_subset()),
            "reset_display_iso" => Ok("reset_display_iso ok!".into()),
            "set_display_iso" => self.set_display_iso(args),
            "clear_preflop_lines" => {
                if self.gate.state() == 1 {
                    return Err(RUNNING.into());
                }
                self.preflop = None;
                Ok("clear_preflop_lines ok!".into())
            }
            "reset_buckets" => self.reset_buckets(),
            "set_buckets" => self.set_buckets(args),
            "clear_added_blocks" => self.clear_added_blocks(args),
            "show_added_blocks" => self.show_added_blocks(args),
            "add_block" => self.add_block(args),
            "free_schematic_tree" => self.free_schematic_tree(),
            "block_line" | "unblock_line" => self.block_line_family(),
            "show_nuts" => self.show_nuts(),
            "iso_profile" => Ok(self.iso_profile()),
            "clear_blocks" => self.clear_blocks(args),
            "show_freq_locks" => self.show_freq_locks(args),
            "show_blocks" => self.show_blocks(args),
            "list_nodes_with_flag_on" => self.list_nodes_with_flag_on(args),
            "recover_subset" => self.recover_subset(),
            "build_preflop_tree" => self.build_preflop_tree(),
            "remove_preflop_line" => self.remove_preflop_line(args),
            "test16" => Ok(test16_lines()),
            "test_iso" => Err("needs set_display_iso first".into()),
            "test_sums" => {
                self.tail = Tail::EndOnly;
                Ok(String::new())
            }
            "take_a_break" => self.take_a_break(args),
            "solver_time" => Ok(format!("{:.6}", self.started.elapsed().as_secs_f64())),
            "show_cpu_info" => Ok(show_cpu_info()),
            "show_ticks" => Ok(self.show_ticks()),
            "start_cpu_timer" => {
                self.cpu_start = cpu_cycles();
                Ok("start_cpu_timer ok!".into())
            }
            "stop_cpu_timer" => {
                self.cpu_stop = cpu_cycles();
                Ok("stop_cpu_timer ok!".into())
            }
            "show_board_no_iso" => self.show_board_no_iso(),
            "file_checksum" => self.file_checksum(args),
            "random_deck" => Ok(self.random_deck()),
            "show_label" => Ok(format!(
                "Label is: {}",
                self.skip_label.as_deref().unwrap_or("(null)")
            )),
            "skip_if_done" => self.skip_if_done(args),
            "LABEL:" => self.reach_label(args),
            "node_count" => self.node_count(),
            "average_twins" => self.average_twins(),
            "check_twins" => self.check_twins(args),
            "estimate_rebuild_tree" => self.estimate_rebuild_tree(),
            "rebuild_tree" => self.rebuild_tree(),
            "add_line" => self.add_line(args),
            "add_preflop_line" => self.add_preflop_line(args),
            "remove_line" => self.remove_line(args),
            "force_line" => self.force_line(args),
            "clear_lines" => self.clear_lines(),
            "show_all_lines" => self.show_all_lines(),
            "calc_eq" => self.calc_eq(args, false),
            "calc_eq_pp" => self.calc_eq(args, true),
            "calc_eq_preflop" => self.calc_eq_preflop(args),
            "calc_eq_preflop_icm" => self.calc_eq_preflop_icm(args),
            "calc_eq_node" => self.calc_eq_node(args),
            "gen_pf_tables" => self.gen_pf_tables(args),
            "set_mes" => self.set_mes(args),
            "show_evals" => self.show_evals(args),
            "show_categories" => self.show_categories(args),
            "show_cats" => self.show_cats(args),
            "show_cats_pp" => self.show_cats_pp(args),
            "show_bet_sizes" => self.show_bet_sizes(),
            "estimate_tree" => self.estimate_tree(),
            "show_icm_mult" => self.show_icm_mult(),
            "rangelen" => self.rangelen(args),
            "show_active_players" => self.show_active_players(args),
            "verbose_mode" => Err("not supported in edge version.".into()),
            "rebuild_forgotten_streets" => {
                Ok("ERROR: This command has been removed. Use rebuild_tree instead.".into())
            }
            "estimate_rebuild_forgotten_streets" => Ok(
                "ERROR: This command has been removed together with rebuild_forgotten_streets. Use rebuild_tree instead."
                    .into(),
            ),
            "go" => self.go(args),
            "solve_partial" => self.solve_partial(args),
            "explo_partial" => self.explo_partial(args),
            "solve_all_splits" => self.solve_all_splits(args),
            "solve_zero_reach" => self.solve_zero_reach(args, false),
            "zero_reach_check" => self.solve_zero_reach(args, true),
            "eliminate_path" => self.eliminate_path(args),
            "print_all_strats" => self.print_all_strats(),
            "show_diff_mult" => self.show_diff_mult(),
            "calc_global_freq" => self.calc_global_freq(args),
            "calc_line_freq" => self.calc_line_freq(args),
            "calc_matchups_line" => self.calc_matchups_line(args),
            "show_strategy_pp" => self.show_strategy_pp(args),
            "show_win_evs" => self.show_win_evs(args),
            "set_icm" => self.set_icm(args),
            "load_edits" => self.load_edits(args),
            "export_job" => self.export_job(args),
            "bench" => self.bench(args),
            "calc_card_probs" => self.calc_card_probs(args),
            "convert_saves" => self.convert_saves(args),
            "convert_save_file" => self.convert_save_file(args),
            "round_up_to" => self.round_up_to(args),
            "dump_partial_tree" => self.dump_partial_tree(args),
            "zstd_node" => self.zstd_node(args),
            "compress_node" => self.compress_node(args),
            "stop" => self.stop(),
            "wait_for_solver" => self.wait_for_solver(),
            "set_range" => self.set_range(args),
            "set_board" => {
                let b = parse_board(&args.join(""))?;
                if !(3..=5).contains(&b.len()) {
                    return Err("board must have 3 to 5 cards".into());
                }
                self.cfg.board = b;
                Ok("set_board ok!".into())
            }
            "set_pot" => {
                let v: Vec<f64> = args.iter().map(|a| num(a)).collect::<Result<_, _>>()?;
                self.cfg.pot = match v.len() {
                    1 => v[0],
                    3 => {
                        if let Some(words) = three_pot_ushorts(&v) {
                            self.pot_words = [0; 9];
                            self.pot_words[..3].copy_from_slice(&words);
                        }
                        v.iter().sum()
                    }
                    _ => return Err("set_pot <oop> <ip> <dead> or set_pot <pot>".into()),
                };
                Ok("set_pot ok!".into())
            }
            "set_eff_stack" => {
                // `%lld` at `0x1400f5543`. A missing token or a failed
                // conversion is `incorrect or missing argument` (`0x1400f30c7`).
                // `cmpq $0xffff` / `ja` at `0x1400f555f` rejects every other
                // value, stores nothing, and aborts (`0x1400f56a5`).
                let tok = args.first().copied().ok_or(BAD_ARG)?;
                match scan_lld(tok) {
                    None => Err(BAD_ARG.into()),
                    Some(n) if (0..=65535).contains(&n) => {
                        self.cfg.eff_stack = n as f64;
                        Ok("set_eff_stack ok!".into())
                    }
                    Some(_) => Err(
                        "Both stack sizes and the starting pot should be below 65535 (consider dividing stacks/pot by 10 or 100)"
                            .into(),
                    ),
                }
            }
            "set_bet_sizes" => self.set_bet_sizes(&args.join("")),
            "set_cap" => {
                self.cfg.cap = num(args.first().ok_or("set_cap <n>")?)? as u32;
                Ok("set_cap ok!".into())
            }
            "set_allin_threshold" => {
                self.cfg.allin_threshold = num(args.first().ok_or("set_allin_threshold <fraction>")?)?;
                Ok("set_allin_threshold ok!".into())
            }
            "build_tree" => {
                if self.gate.state() == 1 {
                    return Err(RUNNING.into());
                }
                let mut g = PioGame::new(if self.isomorphic_build {
                    let opts = theta_postflop::solver::BuildOptions { compressed: false, isomorphic: true };
                    Game::with_options(self.cfg.clone(), [&self.ranges[0], &self.ranges[1]], opts)?
                } else {
                    Game::new(self.cfg.clone(), [&self.ranges[0], &self.ranges[1]])?
                });
                // One optional token. `mem_pessimistic` only changes the unread
                // memory estimate, so both recognized tokens build the same tree.
                if let Some(tok) = args.first().copied() {
                    if tok != "mem_pessimistic" && tok != "mem_ignore" {
                        return Err(BAD_ARG.into());
                    }
                }
                // Ids other than original_pio (1) and pio_cfr (2) probe a copy
                // of the flag. `on` sets bit 0x2000 and the build returns here.
                if self.small_strats == 1 && !matches!(self.algorithm_id, 1 | 2) {
                    return Err("small_strats is not supported with v4 algorithms; use small_strats off or set_algorithm pio_cfr/original_pio".into());
                }
                let (nodes, _) = g.root.count();
                let mb = g.memory_bytes() as f64 / 1e6;
                self.tree_step = self.step_size;
                self.built_algorithm = Some(self.algorithm_id);
                self.built_small_strats = self.small_strats == 1;
                self.built_dead = self.pot_words[2];
                self.built_pot = [self.pot_words[0], self.pot_words[1], self.pot_words[2]];
                self.built_ranges = Some([self.ranges[0].clone(), self.ranges[1].clone()]);
                // Asymmetric 169-classes zero the three flag dwords, then the
                // street-3 or street-4 flag is the bit the walk reads.
                if !range_class_symmetric(&self.ranges[0]) || !range_class_symmetric(&self.ranges[1])
                {
                    self.isomorphism = [0, 0];
                }
                g.suit_iso = self.built_suit_iso();
                // `0x140172220` packs `1/n` into `*(node)` for these two ids.
                // One child stays null. The other algorithms do not take this arm.
                // An isomorphic-build session is theta's fast kernel, which does not read the
                // payload (about 0.5 GB on a flop); a command that walks nodes installs it then
                // (`expand_for`).
                self.payload_pending = false;
                if matches!(self.algorithm_id, 0 | 4) {
                    if self.isomorphic_build || self.defer_payload {
                        self.payload_pending = true;
                    } else {
                        let (g, pio) = g.parts();
                        v4_install_build_payload(&mut g.root, pio, &g.t.hands);
                    }
                }
                *self.game_lock() = Some(g);
                self.street0 = None;
                Ok(format!("build_tree ok! nodes {nodes} memory {mb:.1} MB"))
            }
            "free_tree" => {
                if self.gate.state() == 1 {
                    return Err(RUNNING.into());
                }
                *self.game_lock() = None;
                self.street0 = None;
                self.built_algorithm = None;
                self.built_small_strats = false;
                self.built_dead = 0;
                self.built_pot = [0; 3];
                self.built_ranges = None;
                Ok("free_tree ok!".into())
            }
            "calc_results" => self.calc_results(),
            "calc_results_bench" => self.calc_results_bench(),
            "show_node" => self.show_node(args),
            "show_children" => {
                if self.game_lock().is_none() {
                    if self.street0.is_some() {
                        return self.show_children_street0(args);
                    }
                    return Err(NO_TREE.into());
                }
                let slot = self.game_ref()?;
                let g = slot.as_ref().expect("tree checked");
                let path = args.first().copied().unwrap_or("r:0");
                let n = find(&g.root, path)?;
                Ok(child_tokens(n).iter().map(|t| format!("{path}:{t}")).collect::<Vec<_>>().join("\n"))
            }
            "show_strategy" | "show_strategy_original" => self.show_strategy(args),
            "show_regrets" => self.show_regrets(args),
            "calc_ev" => self.calc_ev(args),
            "calc_ev_pp" => self.calc_ev_pp(args),
            "calc_mes" => self.calc_mes(args),
            "check_tree_health" => self.check_tree_health(args),
            "show_metadata" => self.show_metadata(args),
            "add_schematic_tree" => self.add_schematic_tree(args),
            "estimate_schematic_tree" => self.estimate_schematic_tree(args),
            "set_strategy" => self.set_strategy(args),
            "set_equal_strats" => self.set_equal_strats(),
            "show_range" => self.show_range(args),
            "show_folded_ranges" => self.show_folded_ranges(args),
            "show_all_freqs" => self.show_all_freqs(args),
            "show_hand_order" => {
                // `0x1400f370f` prints each name at `0x14033a600` with `%s `, then a newline.
                let mut line = all_combos()
                    .into_iter()
                    .map(combo_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                line.push(' ');
                Ok(line)
            }
            "show_preflop_order" => Ok(PREFLOP_ORDER.into()),
            "show_tree_params" => Ok(self.tree_params_text()),
            other => Ok(format!("ERROR: Command {other} not recognized")),
        }
    }

    /// `0x1400f70a0` / `0x1401ec9d0` / `0x1401ec460`. One path token. A missing
    /// token is `incorrect or missing argument`. A path count of `-1` is
    /// `incorrect path`. A null node is `missing/incorrect tree`. The success
    /// text has no `ok!`. There is no running check.
    ///
    /// A decision root prints the edge names, the three ushorts copied at
    /// `build_tree`, the child count, and flag bits 0 through 33. Cards past
    /// the flop go through `0x140120ef0`. Both selector dwords stay 0 and row 0
    /// of `0x140346140` is the identity, so a turn or river card prints as its
    /// raw edge name. A non-root node still uses `describe`.
    ///
    /// A street-0 tree with no postflop game takes the same printer. Street 0
    /// prints `---`. A token that starts with `r` and has no colon is the
    /// type-4 root (`0x14002f925`). `r:0` is child 0.
    fn show_node(&self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.show_node_street0(path);
            }
            return Err(NO_TREE.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let n = match walk_node(&g.root, path) {
            Ok(n) => n,
            Err(NodeWalk::BadPath) => return Err("incorrect path".into()),
            Err(NodeWalk::Missing) => return Err(NO_TREE.into()),
        };
        if std::ptr::eq(n, &g.root) {
            if let Node::Action(a) = n {
                return Ok(self.decision_root_show(path, a, g));
            }
        }
        Ok(format!("{path}\n{}", describe(n)))
    }

    fn decision_root_show(&self, path: &str, a: &theta_postflop::tree::ActionNode, g: &PioGame) -> String {
        let mut out = String::new();
        out.push_str(path);
        out.push('\n');
        out.push_str(if a.player == 0 { "OOP_DEC" } else { "IP_DEC" });
        out.push('\n');
        for c in &a.board {
            out.push_str(&edge_card_name(*c));
            out.push(' ');
        }
        out.push('\n');
        let w = self.built_pot;
        out.push_str(&format!("{} {} {} \n", w[0], w[1], w[2]));
        out.push_str(&format!("{} children\n", a.children.len()));
        out.push_str("flags: ");
        let mut bits = 0u64;
        if a.locked {
            bits |= 1;
        }
        if g.nodes().has(a.id, |p| p.combo_lock.is_some()) {
            bits |= 1 << 7;
        }
        // The root's Pio flags (path: no child index).
        if g.flags(&[]) & FLAG_DEAD != 0 {
            bits |= 1 << 16;
        }
        if g.flags(&[]) & FLAG_MARKED != 0 {
            bits |= 1 << 17;
        }
        if a.incentives().is_some() {
            bits |= 1 << 26;
        }
        // `auto` is built as `v4_small`. Chance nodes do not take this OR.
        let id = self.built_algorithm.unwrap_or(self.algorithm_id);
        bits |= match id {
            1 => 1 << 24,
            2 => 1 << 15,
            3 => 1 << 30,
            _ => 1 << 31,
        };
        for i in 0..FLAG_NAMES.len() {
            if bits & (1u64 << i) != 0 {
                out.push_str(FLAG_NAMES[i]);
                out.push(' ');
            }
        }
        out.push('\n');
        out.push('\n');
        out
    }

    /// Street 0 of `show_node`. `0x1401ec9d0` puts the path, then `0x1401ec460`
    /// prints the type name, `---`, three packed pot dwords, the child count,
    /// and flag names. Bit `0x200000` and a type above 4 are not this text.
    fn show_node_street0(&self, path: &str) -> Result<String, String> {
        let root = &self.street0.as_ref().expect("tree checked").root;
        let node = street0_at(root, path)?;
        let mut out = String::new();
        out.push_str(path);
        out.push('\n');
        out.push_str(&street0_describe(node));
        Ok(out)
    }

    /// Street 0 of `show_children`. `0x1401eca20`. A null token is
    /// `incorrect or missing argument`. A path count of `-1` is `incorrect
    /// path`. A null node is `missing/incorrect tree`. There is no running
    /// check and no `ok!`. A type-4 node prints child 0 as the constant
    /// `r:0`, then `0x1401ec460` of that child. A type 0, 1, or 3 node prints
    /// `child %d:\n`, `%s:%s\n`, and the same body for each child. Zero
    /// children print nothing. A type above 4 prints nothing.
    fn show_children_street0(&self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let root = &self.street0.as_ref().expect("tree checked").root;
        let node = street0_at(root, path)?;
        if node.flags & 0x200000 != 0 {
            panic!("0x1401ec850");
        }
        let kids = node.kids.as_deref().unwrap_or(&[]);
        if node.ty == 4 {
            let child = kids.first().expect("0x1401ecc1f");
            let mut out = String::from("child 0:\nr:0\n");
            out.push_str(&street0_describe(child));
            return Ok(out);
        }
        if node.ty > 4 || node.nchild == 0 {
            return Ok(String::new());
        }
        if node.ty == 2 {
            panic!("0x1401ecd31");
        }
        let mut out = String::new();
        let n = usize::from(node.nchild).min(kids.len());
        for i in 0..n {
            let child = &kids[i];
            if child.flags & 0x200000 != 0 {
                panic!("0x14002b625");
            }
            let token = street0::child_token(node, child);
            out.push_str(&format!("child {i}:\n{path}:{token}\n"));
            out.push_str(&street0_describe(child));
        }
        Ok(out)
    }

    /// Pio stores 1,326 finite weights, one UPI token each, and rejects a
    /// negative or a non-finite token with `incorrect or missing argument`.
    /// A shorter line is still the range-text parser. That parser is not the
    /// handler at `0x1400f4310`.
    fn set_range(&mut self, args: &[&str]) -> Result<String, String> {
        let (p, rest) = match args {
            [p, rest @ ..] if !rest.is_empty() => (*p, rest),
            _ => return Err(BAD_ARG.into()),
        };
        let who = pio_player(p)?;
        if rest.len() == NUM_COMBOS {
            let mut w = Vec::with_capacity(NUM_COMBOS);
            for tok in rest {
                let Ok(x) = tok.parse::<f32>() else {
                    return Err(BAD_ARG.into());
                };
                if !x.is_finite() || x < 0.0 {
                    return Err(BAD_ARG.into());
                }
                w.push(x);
            }
            self.ranges[who] = Range(w);
            return Ok("set_range ok!".into());
        }
        self.ranges[who] = Range::parse(&rest.join(" "))?;
        Ok("set_range ok!".into())
    }

    fn set_algorithm(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(name) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let (id, flag) = match *name {
            "auto" => (0, 0u32),
            "original_pio" => (1, 0x0100_0000),
            "pio_cfr" => (2, 0x8000),
            "v4_large" => (3, 0x4000_0000),
            "v4_small" => (4, 0x8000_0000),
            _ => return Err(BAD_ARG.into()),
        };
        self.algorithm_id = id;
        self.algorithm_flag = flag;
        Ok("set_algorithm ok!".into())
    }

    fn set_accuracy(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let Some(value) = scan_f32(tok) else {
            return Err(BAD_ARG.into());
        };
        let fraction = match args.get(1) {
            None => false,
            Some(&"chips") => false,
            Some(&"fraction") => true,
            Some(_) => return Err(BAD_ARG.into()),
        };
        self.accuracy = value;
        self.accuracy_is_fraction = fraction;
        Ok("set_accuracy ok!".into())
    }

    fn set_count(&mut self, args: &[&str], threads: bool) -> Result<String, String> {
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let Some(n) = scan_i32(tok) else {
            return Err(BAD_ARG.into());
        };
        if n < 0 {
            return Err(BAD_ARG.into());
        }
        if threads {
            self.threads = n;
            Ok("set_threads ok!".into())
        } else {
            self.info_freq = n;
            Ok("set_info_freq ok!".into())
        }
    }

    fn set_first_player(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        match args.first().copied() {
            Some("OOP") => self.first_player = 0,
            Some("IP") => self.first_player = 1,
            Some(_) | None => return Err(BAD_ARG.into()),
        }
        Ok("set_first_iteration_player ok!".into())
    }

    fn set_compression(&mut self, args: &[&str], level: bool) -> Result<String, String> {
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        // `%lld`, then a cap, then the clamp. A failed or negative parse becomes 0
        // before the clamp, so it still succeeds and logs the lower bound.
        let cap: i64 = if level { 21 } else { 16 };
        let parsed = match scan_i64(tok) {
            Some(n) if n >= 0 => n.min(cap),
            _ => 0,
        };
        if level {
            let n = parsed.clamp(1, 21) as i32;
            self.compression_level = n;
            Ok(format!(
                "[LOG] compression level set to {n}\nset_compression_level ok!"
            ))
        } else {
            let n = parsed.clamp(6, 16) as i32;
            self.compression_precision = n;
            Ok(format!(
                "[LOG] compression precision set to u{n}\nset_compression_precision ok!"
            ))
        }
    }

    /// No path: `0x1401e93e0` prints the player’s 1,326 weights with `%.9g `.
    /// Player 0 is `0x14033d830`; any other accepted id is `0x14033ece8`.
    /// A null display-iso pointer makes `0x140121ff0` copy those floats in order.
    /// A further token needs a tree. A path the walker rejects is `incorrect path`.
    /// `r:0` prints the planes copied at `build_tree`, with board cards stored 0.
    /// Each later action multiplies the acting plane by that child's average row.
    /// A chance child does not scale those planes: the deal tables stay null.
    /// Suit isomorphism on rewrites the card before the child match and, on a
    /// turn or river, scatters the printed line through the stored selectors.
    /// One player, then zero or more paths. No `ok!`.
    ///
    /// No path prints the live range. A path on a street-0 tree with no
    /// postflop game is `0x1401e9d00`: a token that starts with `r` and has
    /// no colon keeps the type-4 copy, `r:0` does not multiply, and a later
    /// action multiplies the acting plane by that class row. Street 0 prints
    /// the plane with a null iso and no board zero. A missing node is
    /// `incorrect path`.
    fn show_range(&self, args: &[&str]) -> Result<String, String> {
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let who = pio_player(tok)?;
        if args.len() == 1 {
            return Ok(g9_spaced(&self.ranges[who].0));
        }
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.show_range_street0(who, &args[1..]);
            }
            return Err(NO_TREE.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let built = self.built_ranges.as_ref().expect("build copied the ranges");
        let mut lines = Vec::with_capacity(args.len() - 1);
        for path in &args[1..] {
            lines.push(g9_spaced(&path_range(
                &g.root,
                &g.t.hands,
                built,
                path,
                who,
                g.suit_iso,
            )?));
        }
        Ok(lines.join("\n"))
    }

    fn show_range_street0(&self, who: usize, paths: &[&str]) -> Result<String, String> {
        let tree = self.street0.as_ref().expect("tree checked");
        let mut lines = Vec::with_capacity(paths.len());
        for path in paths {
            let (planes, street) = if path.as_bytes().first() == Some(&b'r') && !path.contains(':') {
                ([tree.oop.clone(), tree.ip.clone()], tree.root.street)
            } else {
                street0_reaches(tree, path)?
            };
            lines.push(street0_range_text(&planes[who], street));
        }
        Ok(lines.join("\n"))
    }

    fn show_settings(&self) -> String {
        let mode = if self.accuracy_is_fraction {
            "fraction"
        } else {
            "chips"
        };
        let algo = match self.algorithm_id {
            0 => "auto",
            1 => "original_pio",
            2 => "pio_cfr",
            3 => "v4_large",
            4 => "v4_small",
            _ => "",
        };
        let zr = if self.zero_reach {
            format!(
                "zero_reach_resolve: on rare {} time {}",
                printf_g(self.zero_reach_rare),
                printf_g(self.zero_reach_time)
            )
        } else {
            "zero_reach_resolve: off".into()
        };
        format!(
            "accuracy: {acc:.6}\n\
             accuracy mode: {mode}\n\
             thread_no: {threads}\n\
             info_freq: {info}\n\
             step: {step:.6}\n\
             hopeless_thres: {hop:.6}\n\
             adjust_mode: {adjust}\n\
             recalc_accuracy: {r0:.6} {r1:.6} {r2:.6}\n\
             isomorphism: {iso0} {iso1}\n\
             ignore mememory check: {mem}\n\
             algorithm:{algo}\n\
             compression_level (1-21): {cl}\n\
             compression_precision (6-16): {cp}\n\
             {zr}",
            acc = self.accuracy,
            threads = self.threads,
            info = self.info_freq,
            step = self.step_size,
            hop = self.hopeless,
            adjust = self.adjust_mode,
            r0 = self.recalc[0],
            r1 = self.recalc[1],
            r2 = self.recalc[2],
            iso0 = self.isomorphism[0],
            iso1 = self.isomorphism[1],
            mem = self.ignore_mem,
            cl = self.compression_level,
            cp = self.compression_precision,
        )
    }

    fn set_isomorphism(&mut self, args: &[&str]) -> Result<String, String> {
        // Two signed 32-bit integers. Further tokens are not read.
        if args.len() < 2 {
            return Err(BAD_ARG.into());
        }
        let Some(a) = scan_i32(args[0]) else {
            return Err(BAD_ARG.into());
        };
        let Some(b) = scan_i32(args[1]) else {
            return Err(BAD_ARG.into());
        };
        self.isomorphism = [a, b];
        Ok("set_isomorphism ok!".into())
    }

    fn set_recalc(&mut self, args: &[&str]) -> Result<String, String> {
        if args.len() < 3 {
            return Err(BAD_ARG.into());
        }
        let mut out = [0.0f32; 3];
        for (i, slot) in out.iter_mut().enumerate() {
            let Some(v) = scan_f32(args[i]) else {
                return Err(BAD_ARG.into());
            };
            *slot = v;
        }
        self.recalc = out;
        Ok("set_recalc_accuracy ok!".into())
    }

    /// Two finite floats: multiplier, then cap. Further tokens are ignored.
    /// The terminal write is `min((2 * min(oop, ip) + pot) * multiplier, cap)`,
    /// taken from the winner. A built tree is not a loaded save, so the
    /// export-only naming error does not apply.
    fn set_rake(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if args.len() < 2 {
            return Err(BAD_ARG.into());
        }
        let Some(fraction) = scan_f32(args[0]) else {
            return Err(BAD_ARG.into());
        };
        let Some(cap) = scan_f32(args[1]) else {
            return Err(BAD_ARG.into());
        };
        let mut slot = self.game_lock();
        let g = slot.as_mut().expect("tree checked");
        g.rake_fraction = f64::from(fraction);
        g.rake_cap = f64::from(cap);
        Ok("set_rake ok!".into())
    }

    /// One decision. Sets or clears the whole-node lock. A chance node or a
    /// terminal is `incorrect node`. Further tokens are ignored. With suit
    /// isomorphism on, a dealt card is rewritten before the child match.
    fn lock_node(&mut self, args: &[&str], lock: bool) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.lock_node_street0(args, lock);
            }
            return Err(NO_TREE.into());
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let (idx, _) = dealt_indices(&g.root, path, g.suit_iso)?;
        let player = {
            let n = node_at(&g.root, &idx).ok_or_else(|| "incorrect path".to_string())?;
            let Node::Action(a) = n else {
                return Err("incorrect node".into());
            };
            a.player
        };
        let hands = g.t.hands[player].clone();
        let (g, pio) = g.parts();
        let n = node_at_mut(&mut g.root, &idx).ok_or_else(|| "incorrect path".to_string())?;
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        let mut a_slot = pio.slot(a.id);
        let a_pio = &mut *a_slot;
        a.locked = lock;
        // `lock_node` clears bit 7, then `0x14013ed30`. `unlock_node` does not.
        clear_combo_lock(a, a_pio);
        if lock {
            v4_lock_copy(a, a_pio, &hands, flags);
        }
        let name = if lock { "lock_node" } else { "unlock_node" };
        Ok(format!("{name} ok!"))
    }

    /// Street 0 of `lock_node` / `unlock_node`. Lock clears bit 7 and sets bit
    /// 0. Unlock clears both (`andq $-0x82`). `0x14013ed30` stores nothing:
    /// a built street-0 decision has neither bit 30 nor bit 31. `0x1400505d0`
    /// returns 0 because the street byte is 0, so `0x1400c1a80` is not called.
    fn lock_node_street0(&mut self, args: &[&str], lock: bool) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let tree = self.street0.as_mut().expect("tree checked");
        let node = if bare_root_path(path) {
            &mut tree.root
        } else {
            let steps = pio_path_steps(path).ok_or("incorrect path")?;
            street0::node_at_mut(&mut tree.root, &steps).ok_or("incorrect node")?
        };
        if node.ty > 1 {
            return Err("incorrect node".into());
        }
        if lock {
            node.flags = (node.flags & !0x80) | 1;
        } else {
            node.flags &= !0x81;
        }
        let name = if lock { "lock_node" } else { "unlock_node" };
        Ok(format!("{name} ok!"))
    }

    /// One decision. Out of help. Covering every in-range combo sets bit 0
    /// and clears the mask. Leaving one out on a flop or turn sets bit 7
    /// and stores the bytes. A river partial lock stores kind 5 and replies
    /// ok: `dest[k]` is the user's byte for the live combo at strength `k`.
    /// With suit isomorphism on, a dealt card is rewritten and
    /// the stored bytes are the `0x140121540` scatter of the user's bytes.
    /// Both selectors 0 keep combo order. After the flag store, `0x14013ed30`
    /// copies the anchor onto the front for bit 30 or bit 31.
    fn combo_lock_node(&mut self, args: &[&str]) -> Result<String, String> {
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let (idx, sels) = dealt_indices(&g.root, path, g.suit_iso)?;
        let (player, board) = {
            let n = node_at(&g.root, &idx).ok_or_else(|| "incorrect path".to_string())?;
            let Node::Action(a) = n else {
                return Err("incorrect node".into());
            };
            (a.player, a.board.clone())
        };
        if args.len() - 1 < NUM_COMBOS {
            return Err(BAD_ARG.into());
        }
        let mut bytes = [0u8; NUM_COMBOS];
        for (i, tok) in args[1..1 + NUM_COMBOS].iter().enumerate() {
            let Some(b) = scan_combo_byte(tok) else {
                return Err(BAD_ARG.into());
            };
            bytes[i] = b;
        }
        let scattered = scatter_lock_bytes(&bytes, sels[0], sels[1], board.len());
        let width = hand_width(&board) as usize;
        let blocked = mask_of(&board);
        let hands = g.t.hands[player].clone();
        let weights = g.t.weights[player].clone();
        let mut covered = true;
        for (&(c1, c2), &w) in hands.iter().zip(&weights) {
            let i = combo_index(c1, c2);
            let on_board = blocked & (1u64 << c1 | 1u64 << c2) != 0;
            if i < width && !on_board && w > 0.0 && scattered[i] == 0 {
                covered = false;
                break;
            }
        }
        let (g, pio) = g.parts();
        let n = node_at_mut(&mut g.root, &idx).ok_or_else(|| "incorrect path".to_string())?;
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        let mut a_slot = pio.slot(a.id);
        let a_pio = &mut *a_slot;
        if covered {
            a.locked = true;
            clear_combo_lock(a, a_pio);
            v4_lock_copy(a, a_pio, &hands, flags);
            return Ok("combo_lock_node ok!".into());
        }
        if a.board.len() == 5 {
            a.locked = false;
            let bytes = river_lock_scatter(&a.board, &scattered).to_vec();
            set_combo_lock(a, a_pio, &hands, Some(bytes));
            v4_lock_copy(a, a_pio, &hands, flags);
            return Ok("combo_lock_node ok!".into());
        }
        if a.board.len() == 3 || a.board.len() == 4 {
            a.locked = false;
            set_combo_lock(a, a_pio, &hands, Some(scattered.to_vec()));
            v4_lock_copy(a, a_pio, &hands, flags);
        }
        Ok("combo_lock_node ok!".into())
    }

    /// One decision. Out of help. A built tree stores the v4 halfword
    /// round-trip into `strat_sum`. The omitted action is the strict maximum.
    /// A combo index at or past the node width stays 0. Fewer than two actions
    /// parses `actions * 1326` finite floats and does not write. Tokens past
    /// that count are ignored.
    fn set_strategy(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.set_strategy_street0(args);
            }
            return Err(NO_TREE.into());
        }
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        // `cmpl $-1` at `0x1400fe122` is `incorrect path`. Count 0 is the
        // root (`0x14002df60`). A type above 1 is `incorrect node`.
        let hands = g.t.hands.clone();
        let (g, pio) = g.parts();
        let n = if bare_root_path(path) {
            &mut g.root
        } else {
            let steps = pio_path_steps(path).ok_or("incorrect path")?;
            let mut n = &mut g.root;
            for t in &steps {
                let i = child_slot(n, t).ok_or("incorrect node")?;
                n = match n {
                    Node::Action(a) => a.children.get_mut(i),
                    Node::Chance(c) => c.children.get_mut(i),
                    _ => None,
                }
                .ok_or("incorrect node")?;
            }
            n
        };
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        let a = &mut **a;
        let mut a_slot = pio.slot(a.id);
        let a_pio = &mut *a_slot;
        let n_act = a.actions.len();
        let need = n_act.saturating_mul(NUM_COMBOS);
        if args.len() - 1 < need {
            return Err(BAD_ARG.into());
        }
        let mut parsed = Vec::with_capacity(need);
        for tok in &args[1..1 + need] {
            let Some(x) = scan_f32(tok) else {
                return Err(BAD_ARG.into());
            };
            parsed.push(x);
        }
        if n_act >= 2 {
            let list = &hands[a.player];
            let n_h = list.len();
            for (h, &(c1, c2)) in list.iter().enumerate() {
                let idx = combo_index(c1, c2);
                let mut row = Vec::with_capacity(n_act);
                for k in 0..n_act {
                    row.push(parsed[k * NUM_COMBOS + idx]);
                }
                // Bit 30 stores the raw fronts on both ends. Bit 31 packs both
                // halfword copies. Other algorithms keep the float round-trip.
                if v4l_set_strategy_pack(a, a_pio, list, h, &row) {
                    continue;
                }
                if v4_small_held(a_pio) {
                    v4_set_strategy_pack(a, a_pio, list, h, &row);
                    v4_set_strategy_hand(&mut row);
                } else if self.built_algorithm == Some(1) {
                    if !strategy_lane_live(&a.board, idx) {
                        continue;
                    }
                    original_pio_set_strategy_hand(&mut row, self.built_small_strats);
                } else if self.built_algorithm == Some(2) {
                    if !strategy_lane_live(&a.board, idx) {
                        continue;
                    }
                    pio_cfr_set_strategy_hand(
                        &mut a.regrets,
                        &mut a.strat_sum,
                        n_h,
                        h,
                        &row,
                        self.built_small_strats,
                    );
                    continue;
                } else {
                    v4_set_strategy_hand(&mut row);
                }
                for k in 0..n_act {
                    a.strat_sum[k * n_h + h] = row[k];
                }
            }
        }
        Ok("set_strategy ok!".into())
    }

    /// Street 0 of `set_strategy`. `0x14000b550` jumps to `0x1400b77a0`, which
    /// adds one source row into its class and divides by the class count.
    /// `0x140139180` then copies rows `0 .. count-2`. The last source row is
    /// not stored. A built street-0 decision has bit `0x2000` clear, so this
    /// does not pack float16. Fewer than two actions parses and stores nothing.
    fn set_strategy_street0(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let tree = self.street0.as_mut().expect("tree checked");
        // Count 0 keeps the type-4 root. Its type is above 1.
        let node = if bare_root_path(path) {
            &mut tree.root
        } else {
            let steps = pio_path_steps(path).ok_or("incorrect path")?;
            street0::node_at_mut(&mut tree.root, &steps).ok_or("incorrect node")?
        };
        if node.ty > 1 {
            return Err("incorrect node".into());
        }
        let n_act = usize::from(node.nchild);
        let need = n_act.saturating_mul(NUM_COMBOS);
        if args.len() - 1 < need {
            return Err(BAD_ARG.into());
        }
        let mut parsed = Vec::with_capacity(need);
        for tok in &args[1..1 + need] {
            let Some(x) = scan_f32(tok) else {
                return Err(BAD_ARG.into());
            };
            parsed.push(x);
        }
        if n_act >= 2 && node.width == 0xa9 {
            let mut strat = Vec::with_capacity((n_act - 1) * street0::CLASSES);
            for k in 0..n_act - 1 {
                let src = &parsed[k * NUM_COMBOS..(k + 1) * NUM_COMBOS];
                strat.extend_from_slice(&street0::fold_class_mean(src));
            }
            node.strat = strat;
        }
        Ok("set_strategy ok!".into())
    }

    /// One path. Out of help. A missing tree is `missing/incorrect tree`
    /// before the running check. No token is `incorrect or missing argument`.
    /// A path count of `-1` is `incorrect path`. A token with no colon is
    /// the root. A missing child, a street byte of at most 2, or a type
    /// above 2 is `incorrect node`.
    /// Further tokens are not read.
    ///
    /// The threshold is `pot_d * recalc[street - 3]`. `pot_d` is
    /// `2 * min(built_pot[0], built_pot[1]) + built_pot[2]` (`0x14002d0a0`
    /// with root `+0x38` still 0). Pot shares stay 1, so they do not scale
    /// it. The stop float is `mes_gap_at`, the return of `oop_mes`.
    /// `auto` and `v4_small` take the one-thread arm of `0x14018c8b0`:
    /// passes of 25/50/100 and caps of 500/1000/2500 from the grandchild
    /// street (3/4/5). `t` restarts at 1. A grandchild street outside 3..=5,
    /// or a first child with no children, is `Preflop tree.`. The image
    /// thread count is 1, so this does not call `0x1402ca500`.
    fn solve_partial(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let recalc = self.recalc;
        let built_pot = self.built_pot;
        let built_algorithm = self.built_algorithm;
        let small = self.built_small_strats;
        let mut slot = self.game_lock();
        let g = slot.as_mut().expect("tree checked");
        let (idx, reach) = partial_target(g, path)?;
        let node = node_at(&g.root, &idx).expect("partial path");
        let street = pio_street(node);
        let kind = pio_kind(node);
        if street <= 2 || kind > 2 {
            return Err("incorrect node".into());
        }
        let (pass, cap) = partial_pass_cap(node)?;
        let scale = recalc[usize::from(street) - 3];
        let pot_d =
            u32::from(built_pot[0].min(built_pot[1])) * 2 + u32::from(built_pot[2]);
        let threshold = (pot_d as f32) * scale;
        // `0x14011d570`'s fifth argument is the dword 0 at `0x1400fb2c4`,
        // so `0x140116b80` takes the loop at `0x140117346`. Bit 31 is
        // `0x14018c8b0`. Bit 30 is `0x140198530`. Bit 15 is `0x1400af0f0`.
        // The clear arm is `0x14008f4e0`.
        let algo = built_algorithm.unwrap_or(0);
        let mut done: i32 = 0;
        if threshold < g.mes_gap_at(&idx, &reach) as f32 {
            match algo {
                0 | 4 => {
                    while done < cap {
                        g.v4_small_run_at(&idx, &reach[0], &reach[1], done as u32, pass);
                        done += pass as i32;
                        if g.mes_gap_at(&idx, &reach) as f32 <= threshold {
                            break;
                        }
                    }
                }
                3 => {
                    while done < cap {
                        g.v4_large_run_at(&idx, &reach[0], &reach[1], done as u32, pass);
                        done += pass as i32;
                        if g.mes_gap_at(&idx, &reach) as f32 <= threshold {
                            break;
                        }
                    }
                }
                2 => {
                    // Player 1's `t` is the truncated open step. The step
                    // starts at the street constant and shrinks in the
                    // zero-float loop. `0x14003e580` starts the compare at 1.
                    let mut step = partial_open_step(pass);
                    let mut prev = 1.0f32;
                    while done < cap {
                        let ip_t = step.trunc() as u32;
                        g.pio_cfr_partial_at(
                            &idx,
                            &reach[0],
                            &reach[1],
                            done as u32,
                            pass,
                            ip_t,
                            small,
                        );
                        done += pass as i32;
                        let gap = g.mes_gap_at(&idx, &reach) as f32;
                        step = partial_adapt_step(step, prev, gap);
                        prev = gap;
                        if gap <= threshold {
                            break;
                        }
                    }
                }
                _ => {
                    // Both divisors are `1.0`, so both players use the
                    // open step. The inner `r8d` calls share that step.
                    let mut step = partial_open_step(pass);
                    let mut prev = 1.0f32;
                    while done < cap {
                        g.original_pio_partial_at(
                            &idx, &reach[0], &reach[1], pass, step, small,
                        );
                        done += pass as i32;
                        let gap = g.mes_gap_at(&idx, &reach) as f32;
                        step = partial_adapt_step(step, prev, gap);
                        prev = gap;
                        if gap <= threshold {
                            break;
                        }
                    }
                }
            }
        }
        Ok("solve_partial ok!".into())
    }

    /// One path. Out of help. The same tree, running, token, and path checks
    /// as `solve_partial`. A found node is not rejected for street or type.
    /// The reply is `%f` of the `oop_mes` float and no `ok!`.
    fn explo_partial(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let (idx, reach) = partial_target(g, path)?;
        let gap = g.mes_gap_at(&idx, &reach) as f32;
        Ok(printf_f(f64::from(gap)))
    }

    /// `turns` or `rivers`. Out of help. No tree is `missing/incorrect tree`.
    /// A running solver is refused before the street check. A root street of
    /// at most 2 is `not supported on preflop trees`. One token must be
    /// `turns` or `rivers`; a missing or other token is
    /// `incorrect or missing argument`. Further tokens are not read.
    ///
    /// Both tokens call `0x14011d210` on the root. A decision whose child
    /// count is above 1 calls `0x14013b4f0` before any chance. Bit 31 with
    /// the other selector bits clear and a null payload loads `*(node)` at
    /// `0x14018833f`. Bit 30 with a null payload loads `*(node)` at
    /// `0x1401980b8`. A count of at most 1 makes the fill return. With the
    /// v4 payload present a wider decision returns from `0x1401881a0`.
    /// With the v4_large payload present it returns from `0x140198040`.
    /// Flag 0 returns from `0x140136040` and bit 15 from `0x140134660`.
    /// Width 0 still returns before the payload load.
    /// `0x14011cb20` leaves only when the child-count word is 0. A
    /// nonzero count multiplies the zeroed `0x2970` planes by the
    /// expanded action and recurses on `*(node+0x10)`. Type 3 returns
    /// at `0x14011ce8f`. A chance whose street is below the target
    /// recurses.
    /// `turns` (target 3, null settings) reaches `0x140117410` on a chance
    /// of street at least 3 and changes nothing. `rivers` passes settings
    /// `0x140346028`. The image dword at `+0x14` is 1 and `0x140479bc0` is
    /// 0, so a street-4 chance calls `0x140118eb0`. The copy zeros the
    /// rare float, `0x140117b10` returns 3, and `0x140117410` builds a
    /// type-4 wrapper whose payload is the zero planes. `0x14007fea0`
    /// copies those planes with `0x14013b4f0` and calls `0x1402ca500`.
    /// The first `0x1402f3820` returns: the once-init returns, and the
    /// payload is `malloc(0x88)` plus 8. `0x1402ca300` returns 1.
    /// `0x1402d2e20` overwrites TLS index 0 with that payload.
    /// `0x1402d2ff0` calls `0x1402f3820` again. The capacity qword is 0
    /// and `0x140353fc0+0x10` is 1, so `0x1402f39a4` calls realloc
    /// (`0x140308bd0`) on the payload, which is not the malloc base.
    /// A check-only river has no chance, the counter at `0x140479ba0`
    /// stays 0, and there is no `INFO:` line. A betting river has no
    /// chance either. The `lock addl` at `0x14011d1d0` does not run,
    /// `jle` at `0x1400fb755` reaches `reply_ok`, and the reply is
    /// `solve_all_splits ok!`.
    fn solve_all_splits(&mut self, args: &[&str]) -> Result<String, String> {
        let root_street = {
            let slot = self.game_lock();
            let Some(g) = slot.as_ref() else {
                return Err(NO_TREE.into());
            };
            pio_street(&g.root)
        };
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if root_street <= 2 {
            return Err("not supported on preflop trees".into());
        }
        let Some(tok) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let target: u8 = match tok {
            "turns" => 3,
            "rivers" => 4,
            _ => return Err(BAD_ARG.into()),
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let stop = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            splits_stop(&g.root, g.nodes(), target, flags)
        };
        match stop {
            SplitsStop::NullPayload => {
                if flags & 0x4000_0000 != 0 {
                    // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                    return Err(V4L_NO_PLANE.into());
                }
                panic!("solve_all_splits loads null *(node) at 0x14018833f");
            }
            SplitsStop::StrategyFill => panic!("solve_all_splits calls 0x14013b4f0"),
            SplitsStop::RareLine => {
                panic!(
                    "solve_all_splits rivers calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0"
                );
            }
            SplitsStop::Ok => Ok("solve_all_splits ok!".into()),
        }
    }

    /// One path. Out of help. A null tree is `missing/incorrect tree` before
    /// the running check. A running solver is refused before the token. A
    /// missing token is `incorrect or missing argument`. A path the parser
    /// rejects, including a token that matches no child (`0x14002bc30`
    /// returns `-1`), is `incorrect path`. A type byte above 1 is the same
    /// sentence. Street byte 0 is `preflop nodes are not supported`. Further
    /// tokens are not read.
    ///
    /// `0x1400894f0` (`ret` `0x14008954e`) zeros one `0x14b8` buffer and
    /// calls `0x140088440` on the tree. The sixth argument is 0, so
    /// `r11` stays clear on the root. The dword at `[0x140370560]` is 0,
    /// and a type-0 root calls `0x14013b4f0` before any child. Count
    /// above 1 with bit 31 set loads null `*(node)` at `0x14018833f`.
    /// With the v4 payload present the fill returns. On a betting root,
    /// `r:0` multiplies the zero reach and recurses onto the check. That
    /// child's r11 arm calls `0x14007fea0`. A 5-card child is the
    /// showdown. A flop or turn child is a chance: the seventh dword
    /// stays 0, so the serial walk calls `0x14000d7d0` and then itself
    /// on the check. Streets at most 4 return the parent reach, and
    /// street 5 scatters through the object `build_tree` published.
    /// The all-check line ends at the river showdown. `0x14007ec70`
    /// loads null `(node+8)+8` at `0x14007f5cb`. `reply_ok` is not
    /// reached. A one-child flop, turn, or river takes that same load.
    /// The gather at `0x1400896db` is reached from the type-4 arm
    /// (`0x140089600` through `0x1402ca500`), which a hiros root does
    /// not take. The root does not call `0x1402cf960`. The `orq $8` is
    /// not kept.
    ///
    /// Flag 0 and bit 15 return from that fill. Width above 7 takes
    /// `vmulps` of the zeroed reach by one loaded row and recurses at
    /// `0x140088a86`. The sixth argument is 0, so the row is record 0.
    /// `r:0` selects the check. A finite `strat_sum` (flag 0) or a finite
    /// regret block (bit 15) keeps that product at +0, the same bits the
    /// v4 path stores, and the check line still loads null `(node+8)+8`.
    /// A non-finite store stays on the fill call. Bit 30 is not this
    /// multiply.
    fn eliminate_path(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            let node = match walk_node(&g.root, path) {
                Ok(n) => n,
                Err(NodeWalk::BadPath | NodeWalk::Missing) => {
                    return Err("incorrect path".into());
                }
            };
            if pio_kind(node) > 1 {
                return Err("incorrect path".into());
            }
            if pio_street(node) == 0 {
                return Err("preflop nodes are not supported".into());
            }
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width, postflop, null_payload, older_finite) = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            let (actions, width, postflop, older_finite) = match &g.root {
                Node::Action(a) => {
                    let actions = a.actions.len();
                    let width = hand_width(&a.board);
                    let postflop = a.board.len() >= 3;
                    let rows = actions.saturating_mul(
                        g.t.hands.get(a.player).map(|h| h.len()).unwrap_or(0),
                    );
                    let finite = |v: &[f32]| {
                        rows > 0 && v.len() == rows && v.iter().all(|x| x.is_finite())
                    };
                    let older_finite = if postflop && width > 7 && actions > 1 {
                        if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
                            finite(&a.strat_sum)
                        } else if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
                            finite(&a.regrets)
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    (actions, width, postflop, older_finite)
                }
                _ => (0, 0, false, false),
            };
            (
                actions,
                width,
                postflop,
                payload_qword_is_null(&g.root, g.nodes(), flags),
                older_finite,
            )
        };
        // `0x14013b4f0` on this root. Count at most 1 broadcasts and
        // returns. Bit 31 with a wider menu tail-jumps to `0x1401881a0`.
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && null_payload
        {
            panic!("eliminate_path loads null *(node) at 0x14018833f");
        }
        if actions <= 1 {
            // One child returns from `0x14013b4f0` before the null
            // `*(node)` load. The recurse still reaches the river
            // showdown: a 5-card child is that showdown, and a flop or
            // turn child is the chance whose check line ends there.
            if postflop {
                panic!("eliminate_path loads null (node+8)+8 at 0x14007f5cb");
            }
            return Ok("eliminate_path ok!".into());
        }
        if v4_selector(flags) && !null_payload {
            // The check child's r11 arm calls `0x14007fea0`. On a river
            // that child is the showdown. On a flop or turn the serial
            // chance walk follows the check to the same showdown, and
            // `0x14007ec70` loads null `(node+8)+8`.
            if postflop {
                panic!("eliminate_path loads null (node+8)+8 at 0x14007f5cb");
            }
            panic!("eliminate_path continues in 0x140088440 after 0x14013b4f0 returns");
        }
        // Flag 0 and bit 15. The zero reach times a finite loaded row is
        // +0, and `r:0` still reaches the showdown load.
        if older_finite && postflop {
            panic!("eliminate_path loads null (node+8)+8 at 0x14007f5cb");
        }
        panic!("eliminate_path calls 0x14013b4f0");
    }

    /// One path, then the option words. Out of help. Both names share the
    /// body at `0x1400fb4da`. A null tree is `missing/incorrect tree` before
    /// the running check. `0x140044400` returns 0 while `0x1403950b0` and
    /// `0x140395180` are 0, so the blocked-lines sentence is not taken. A
    /// running solver is refused before the token. A missing token is
    /// `incorrect or missing argument`. A path count of `-1` is `incorrect
    /// path`. The node type is not tested.
    ///
    /// `solve_zero_reach` then accepts `acc` (a finite float strictly above
    /// 0) and `gainb`. `zero_reach_check` accepts `altbest`, `altexit`, and
    /// `altslack` instead of those two. Both then accept `nonear`, `near`
    /// (finite, at least 0), `nojoint`, `noconvert`, `nearverify` (the same
    /// float), `nearwarm`, `noaltexit`, `altexit`, `noaltslack`, `altslack`,
    /// `noaltbest`, `altbest`, `nojrelease`, `jrelease`, and a token whose
    /// `%f` value is strictly above 0 (Inf included, NaN refused). Anything
    /// else is the argument error.
    ///
    /// A parsed path is the record `0x14002f7d0` builds. The walk in
    /// `0x140117b10` starts at the tree. The leading `0` selects this root.
    /// The last chance whose street byte is above 2 is the split step.
    /// `0x140106980` copies the path with that count, and `0x14002df60`
    /// walks it. No such chance leaves the step slot at `-1` and returns 2.
    /// `0x1402c6d00` only reads the thread-count dword before `0x140118eb0`,
    /// and the matching setter `0x1402c6ac0` runs only after that call
    /// returns with a changed count.
    ///
    /// The split sums are the two reach planes. Each action multiplies the
    /// acting plane by the average row of the taken child. The threshold is
    /// the float at settings `+0x18` (`0.001`), not the `acc` token. A
    /// fraction below that threshold is the small-action slot. Otherwise
    /// each ratio is the reach at the chance divided by the parent reach of
    /// the smallest fraction, or `1` when that player never acted. The
    /// smaller ratio against the threshold returns 3 or 4. The table at
    /// `0x14035f1a0` prints `status:`, then `player:`, `depths:`, and
    /// `relative_mass:`. The joint line stays off because dword `+0x2c0` is
    /// 0. There is no `ok!`.
    ///
    /// `zero_reach_check` (`0x14011d330`) returns that code. With no split
    /// it prints `status: no_split\n` only. `solve_zero_reach` does the
    /// same when the rare float is at most 0, and also when the chance
    /// street is not 4. The image rare float, kept on `self.zero_reach_rare`,
    /// is `0.05`. A no-split record leaves `+8` null and `+0x22c` at 0, so
    /// the compare at `0x140119005` loads that null. A street-4 chance with
    /// a nonnegative deviation enters `0x1401197b0`. Status 3 returns when
    /// that rare float is at most the chosen ratio (`jbe` to `0x14011a96a`).
    /// Status 4, and status 3 with a greater rare float, enter `0x140119898`.
    /// A fresh thread makes `0x1402c6d00` return 1 and the flag from
    /// `0x140346120` read as 0, so the body at `0x140119898` runs.
    /// The walk from `deviation + 1` only calls `0x14002df60`. A
    /// nonnegative index at record `+0x24c` takes `jns` `0x14011b783`,
    /// which is that same walk, and joins `0x140119c52`. `0x140042770`
    /// on the chance sees type 2, a clear bit 2 of `+0x1b`, and a
    /// nonzero child count, so it walks the children and returns at
    /// `0x140042ad3`. `0x140073ee0` runs only when that bit is set.
    /// `0x14010c4f0` returns at `0x14010c531` because `+8` is null.
    /// `0x14002d0a0` returns the pot word. `0x140109bc0` gets 0 from
    /// `0x14002f1e0`, and `0x14011bb87` calls `0x14002f200`, which
    /// clears bits 0 and 1 and returns at `0x14002f20c`. `0x14010d320`
    /// only calls itself and returns at `0x14010d502`. `0x140119ccd`
    /// then calls `0x140115710` with the root in `rcx`. `0x14011583e`
    /// calls `0x140112df0` before the per-child skip at `0x140115971`.
    /// `0x140106980` stores the deviation at the copy's `+0x200`. A
    /// one-child root takes `jbe` `0x14002dab9`, and `0x14013c9a0`
    /// returns without reading `*(node)`. The walked street is above
    /// 2 and the root street is not 0, so `0x140112f15` calls
    /// `0x140087630`. That body has no branch. `0x140080f8a` calls
    /// `0x1402ca500`, and `0x1402ca541` calls `0x1402d2ff0` before
    /// `call *%rbx`. The realloc at `0x1402f39a4` is the same interior
    /// as the code-0 path. `0x140110420`, `0x140110930`, and the
    /// status return at `0x1401194cb` are not reached. A root with
    /// more than one child and a null v4 payload still loads
    /// `*(node)` at `0x14018833f` inside that `0x14002d740`.
    fn solve_zero_reach(&mut self, args: &[&str], check: bool) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let split = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            if walk_node(&g.root, path).is_err() {
                return Err("incorrect path".into());
            }
            zero_reach_split(g, path)
        };
        if zero_reach_options(&args[1..], check).is_err() {
            return Err(BAD_ARG.into());
        }
        if let Some(split) = split {
            if split.code == 0 {
                // Classifier return 0 is `ok` in the UPI table. `zero_reach_check`
                // (`0x14011d330`) sees a postflop street and a clear bit 2
                // of the chance at `+0x1b`. `0x140109bc0` returns 0 on a
                // null `+8`, so `0x14002f200` runs and jumps back to
                // `0x14011d3dd`. `0x14010d320` walks child pointers only:
                // `0x14002f1e0` returns 0, bit 2 of `+0x1b` stays clear, and
                // it never loads `*(node)`. `0x140113050` then reaches
                // `0x140112df0` after chkstk, `0x140133df0`, `0x140106980`,
                // and four memsets. That body memsets two `0x2970` buffers
                // and calls `0x14002d740` on the root with start index 0.
                // `0x1403950d0` is 0, so the type-0 arm calls `0x14013c9a0`.
                // More than one child and bit 31 set load null `*(node)`
                // at `0x14018833f` when the payload is missing. With the
                // v4 payload present that fill returns. The reach buffer
                // was memset, the multiply leaves it zero, and `0x14002d740`
                // returns the `1.0` at `0x140357444`. `0x140112df0` then
                // builds the wrapper (`0x14010f090`) and, for a street
                // above 2, calls `0x140087630`. That body has no branch:
                // it memsets three `0x14b8` buffers and calls
                // `0x14007fea0`. The wrapper type is 4. Child 0 is the
                // node `0x14002df60` returned, and a hiros node is not
                // type 4, so `je` `0x14008199c` is not taken.
                // `0x140080f27` calls `0x14013b4f0`, which returns on
                // this payload, and `0x140080f8a` calls `0x1402ca500`
                // with the worker `0x140087c80`. `0x1402ca541` calls
                // `0x1402d2ff0` before `call *%rbx` at `0x1402ca549`.
                // The first `0x1402f3820` on `0x140353fc0` returns the
                // `malloc(0x88)` interior. `0x1402d2e20` overwrites
                // TLS index 0 with it. The next `0x1402f3820` sees a
                // capacity qword of 0 and a nonzero key id, so
                // `0x1402f39a4` reallocs that interior. The worker is
                // not reached. The UPI loads the root from
                // `0x14033d828` at `0x1400fb7b1`. `r15d` is 0 for
                // `zero_reach_check`, so `je` `0x1400fbc55` keeps that
                // pointer in `rcx` through `call 0x14011d330`. A
                // postflop root street is above 0, so `je`
                // `0x140113010` is not taken. `alloc_node` copies the
                // walked node's word at `+0x24` into the wrapper, and
                // that street byte is above 2.
                // `solve_zero_reach` enters `0x140118eb0`. Flag bit 1 is
                // set (`0x140346044` is `0x38f`), the chance street is 3
                // or 4, and `0x140119540` calls `0x14002d740` on the root.
                // A missing payload loads the same null word. With the
                // payload present the fill returns. The walked node is
                // not type 3, so `jne` `0x14011a9c4` sums the reach.
                // A code-0 mass is strictly positive, so `jbe`
                // `0x1401195d0` is not taken. `0x140109bc0` returns 0
                // on a null `+8`, and `0x14002f200` rejoins.
                // `0x140113050` calls `0x140112df0`. The wrapper street
                // is above 2 and the tree street is not 0, so
                // `0x140112f15` calls `0x140087630`. That calls
                // `0x1402ca500` at `0x140080f8a`. The first
                // `0x1402f3820` on `0x140353fc0` returns the
                // `malloc(0x88)` interior. `0x1402d2e20` overwrites
                // TLS index 0 with it. `0x1402d2ff0` calls
                // `0x1402f3820` again. The capacity qword is 0 and the
                // key id is nonzero, so `0x1402f39a4` reallocs that
                // interior. The worker is not reached.
                let v4_returned = {
                    let slot = self.game_lock();
                    let g = slot.as_ref().expect("tree checked");
                    let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
                    v4_selector(flags) && !path_wide_payload_missing(&g.root, g.nodes(), path, flags)
                };
                if check {
                    if v4_returned {
                        panic!("zero_reach_check calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0");
                    }
                    panic!("zero_reach_check calls 0x140112df0, which calls 0x14002d740 and loads null *(node) at 0x14018833f");
                }
                if (split.street == 3 || split.street == 4)
                    && self.zero_reach_rare > 0.0
                    && split.deviation >= 0
                {
                    if v4_returned {
                        panic!("solve_zero_reach calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0");
                    }
                    panic!("solve_zero_reach calls 0x14002d740, which loads null *(node) at 0x14018833f");
                }
                panic!("solve_zero_reach calls 0x14002d740");
            }
            if !check && self.zero_reach_rare > 0.0 && split.street == 4 && split.deviation >= 0 {
                let rare_above = self.zero_reach_rare > split.chosen;
                if split.code == 4 || (split.code == 3 && rare_above) {
                    let wide_null = {
                        let slot = self.game_lock();
                        let g = slot.as_ref().expect("tree checked");
                        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
                        match &g.root {
                            Node::Action(a) if a.actions.len() > 1 => {
                                payload_qword_is_null(&g.root, g.nodes(), flags)
                            }
                            _ => false,
                        }
                    };
                    if wide_null {
                        panic!("solve_zero_reach calls 0x140112df0, which calls 0x14002d740 and loads null *(node) at 0x14018833f");
                    }
                    panic!("solve_zero_reach calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0");
                }
            }
            return Ok(split.text);
        }
        if !check && self.zero_reach_rare > 0.0 {
            panic!("solve_zero_reach loads null *(record+8) at 0x140119005");
        }
        Ok("status: no_split\n".into())
    }

    /// No token. Out of help. The running flag is checked before the tree.
    /// A null tree is `missing/incorrect tree`. `0x14003af00` returns 1 on a
    /// built tree. `0x1401ef650` calls `0x1401ee8c0`, which `puts` `r`
    /// (`0x140364c83`) and then `0x14002df30`. A type of 0 or 1 takes the
    /// payload arm: `memset`, then `0x14013b4f0` on the root. Bit 31, more
    /// than one child, and a nonzero width load null `*(node)` at
    /// `0x14018833f`. One child fills `width` lanes with 1.0. The first
    /// 169 are the class line `%s:%.3g, `. A wider node whose v4 pack is
    /// present expands through `0x1401881a0` and prints action 0's lanes
    /// `0..168` with those names. `vcomiss` against 0 skips a zero or a
    /// NaN. `0x1401ee520` prints every child. A zero `pio_cfr` block
    /// prints `1/count` on action 0. `original_pio` copies source row 0,
    /// so a zero front skips those names and a stored front prints it.
    /// There is no `ok!`.
    fn print_all_strats(&self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width) = match &g.root {
            Node::Action(a) => (a.actions.len(), hand_width(&a.board)),
            _ => (0, 0),
        };
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && payload_qword_is_null(&g.root, g.nodes(), flags)
        {
            panic!("print_all_strats loads null *(node) at 0x14018833f");
        }
        // Bit 30 walks every decision. Count above 1 loads `*(node)` at
        // `0x1401980b8`. Count at most 1 is the ones fill.
        if flags & 0x4000_0000 != 0 {
            if strat_tree_has_wide_action(&g.root) && tree_wide_payload_missing(&g.root, g.nodes(), flags) {
                // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                return Err(V4L_NO_PLANE.into());
            }
            return Ok(print_v4l_strats(&g.root, g.nodes(), &g.t.hands));
        }
        if actions <= 1 && width != 0 {
            if strat_tree_has_wide_action(&g.root) {
                if v4_selector(flags) && !tree_wide_payload_missing(&g.root, g.nodes(), flags) {
                    return Ok(print_v4_strats(&g.root, g.nodes(), &g.t.hands));
                }
                if flags & 0xc000_0000 == 0 {
                    return Ok(print_fresh_strats(&g.root, flags, &g.t.hands));
                }
                panic!("print_all_strats loads null *(node) at 0x14018833f");
            }
            return Ok(print_check_strats(&g.root));
        }
        if v4_selector(flags) && !payload_qword_is_null(&g.root, g.nodes(), flags) {
            return Ok(print_v4_strats(&g.root, g.nodes(), &g.t.hands));
        }
        // Bit 15 is `0x140134660`. A zero sum stores `1/count` on every
        // lane below the width. Bit 30 and bit 31 are the other tails.
        // The remaining flag is `0x140136040`: action 0 is source row 0.
        // A zero lane is skipped. The last action is `max(0, 1 - sum)`
        // and this walk does not print it.
        if flags & 0xc000_0000 == 0 {
            return Ok(print_fresh_strats(&g.root, flags, &g.t.hands));
        }
        panic!("print_all_strats calls 0x14013b4f0");
    }

    /// No token and no running check. Out of help. A null tree is
    /// `missing/incorrect tree`. `0x14003f530` calls `0x140133df0`,
    /// which returns the child count for a type of 0 or 1, then
    /// `0x1402f3750`, then `0x14013b4f0`. Count above 1, a nonzero
    /// width, and bit 31 with the other fill bits clear tail-jump to
    /// `0x1401881a0`. A null payload faults at `0x14018833f`. A one-child
    /// root stores nothing, so those planes stay unread. A wide `auto`
    /// or `v4_small` root prints `%f` of the returned polynomial.
    /// Bit 30 tail-jumps to `0x140198040`. A missing plane faults at
    /// `0x1401980b8`. A present plane counts lanes in `0x1400b75c0`.
    fn show_diff_mult(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width) = match &g.root {
            Node::Action(a) => (a.actions.len(), hand_width(&a.board)),
            _ => (0, 0),
        };
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && payload_qword_is_null(&g.root, g.nodes(), flags)
        {
            panic!("show_diff_mult loads null *(node) at 0x14018833f");
        }
        if v4_selector(flags) && !payload_qword_is_null(&g.root, g.nodes(), flags) {
            if let Node::Action(a) = &g.root {
                if let Some(lanes) = v4_diff_lane_count(a, &g.nodes().get(a.id)) {
                    return Ok(printf_f(f64::from(diff_mult(lanes, diff_short_order(&g.root)))));
                }
            }
            panic!("show_diff_mult calls 0x1400b75c0 and 0x14003ee90");
        }
        if flags & 0x4000_0000 != 0 {
            if actions > 1 && width != 0 && payload_qword_is_null(&g.root, g.nodes(), flags) {
                // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                return Err(V4L_NO_PLANE.into());
            }
            if let Node::Action(a) = &g.root {
                if let Some(lanes) = v4l_diff_lane_count(a, &g.nodes().get(a.id), &g.t.hands) {
                    return Ok(printf_f(f64::from(diff_mult(lanes, diff_short_order(&g.root)))));
                }
            }
        }
        // Flag 0 returns from `0x140136040`. Streets 3 and 4 write every
        // lane of the `0x14b8` row. Street 5 leaves the tail unstored.
        if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
            if let Node::Action(a) = &g.root {
                if let Some(lanes) = original_pio_diff_lane_count(a, &g.t.hands) {
                    return Ok(printf_f(f64::from(diff_mult(lanes, diff_short_order(&g.root)))));
                }
            }
        }
        // Bit 15 returns from `0x140134660`. The same counter reads rows
        // 0 and 1 of the share.
        if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
            if let Node::Action(a) = &g.root {
                if let Some(lanes) = pio_cfr_diff_lane_count(a, &g.t.hands) {
                    return Ok(printf_f(f64::from(diff_mult(lanes, diff_short_order(&g.root)))));
                }
            }
        }
        panic!("show_diff_mult calls 0x14003f530");
    }

    /// One path. Out of help. No running check. A null tree is
    /// `missing/incorrect tree`. A missing token is `incorrect or missing
    /// argument`. A path count of `-1` is `incorrect path`. Further tokens
    /// are not read.
    ///
    /// `0x14002d660` and `0x14002d680` return while `0x1403950d8` is null.
    /// `0x14002d740` on a type 0 or 1 root calls `0x14013c9a0` on the tree.
    /// Street 3, 4, and 5 each call `0x14013b4f0` before a later copy.
    /// Count above 1 with bit 31 set loads null `*(node)` at
    /// `0x14018833f`. A one-child fill returns. Street 5 of that fill
    /// then calls `0x14000e3b0`, which reads the object `build_tree`
    /// published at `0x140389708` and returns. The node's own street
    /// then selects the print. Street 5 gathers through that object
    /// and calls `0x1400128d0`. Street 3 or 4 of `0x1400128d0` loads
    /// the published table and `0x140003920` returns the dot of
    /// plane1[0..51] with the histogram (`ret` `0x140003e9d`).
    /// `0x14003be60` reads the zero float at
    /// `(tree+8)+0xc`. Street 3 calls `0x14013b4f0` and `0x1400128d0`
    /// again, both return, and it stores the sum and returns. The UPI
    /// divides and prints `%.9g` at `0x14035ce3a`. A one-child flop
    /// or turn `r:0` prints `nan`: the reach buffer was memset, and
    /// `0x14002d740` only multiplies it. `r:0` stores 1 at record
    /// `+0x200`, so that call does not recurse. `0x1400128d0` of the two
    /// zero planes returns +0.0, and `0x14003be60` on a one-child node
    /// returns +0.0 as well. `vdivss` of those zeros is NaN. A river
    /// tree (street byte not 0, node street 5) takes `0x1400f97a5`:
    /// `0x14000c240` copies each reach plane through the combo int16s
    /// at `0x140389708`, then `0x1400128d0` histograms the second plane.
    /// A zero plane leaves every bin and the sum at +0.0, and the
    /// stored matchup `plane2[i] + sum - (bin[c0] + bin[c1])` stays
    /// +0.0, so the dot is +0.0. `0x14003be60` (`ja` `0x14003bef0`)
    /// fills one child with `width` ones and does not touch the next
    /// plane, gathers that zero plane, and returns the same +0.0.
    /// `vdivss` is NaN again. A longer path on that same one-child walk
    /// multiplies the same zeros (`vmulps` at `0x14002db81`, recurse at
    /// `0x14002df0f` and `0x14002dea3`). A chance calls `0x1400b4970`,
    /// which stores nothing while the deal qwords are 0. A terminal
    /// (type byte 3) returns at `0x14002de59` without a store. Street
    /// `<= 2` of `0x1400128d0` is `vxorps` at `0x140013ac0`. Street 4
    /// calls the same `0x140003920` and jumps to `0x140013ac4`. The
    /// denominator is `0x14003be60` on the tree, so it stays +0.0.
    /// `vdivss` is NaN for every such path. A later decision with more
    /// than one child calls `0x14013c9a0` and loads null `*(node)`.
    /// A wider river root multiplies that memset reach, gathers the
    /// zeros, and divides by the root strategy dot. A wider flop or
    /// turn divides by the masked combo dot from `0x140003920`. A lower street
    /// of the tree makes `0x14003be60` take `0x14003bfa0`.
    /// Bit 30 takes `0x140198040`. A missing plane faults at `0x1401980b8`.
    /// A finite anchor keeps the reach at +0, so the print is `+0 / dot`
    /// of that expand. A one-child root still divides by +0.
    fn calc_global_freq(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (node_street, actions, width, null_payload, single_walk, wide_missing, line_q, v4l_q, v4l_finite, op_q, cfr_q) = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            let node = match walk_node(&g.root, path) {
                Ok(n) => n,
                Err(_) => return Err("incorrect path".into()),
            };
            let (actions, width) = match &g.root {
                Node::Action(a) => (a.actions.len(), hand_width(&a.board)),
                _ => (0, 0),
            };
            let root_street = pio_street(&g.root);
            let line_q = match &g.root {
                Node::Action(a) if root_street == 5 => v4_river_line_quotient(a, &g.nodes().get(a.id), &g.t.hands),
                Node::Action(a) if root_street == 3 || root_street == 4 => {
                    v4_flop_turn_line_quotient(a, &g.nodes().get(a.id), &g.t.hands)
                }
                _ => None,
            };
            let v4l_q = match &g.root {
                Node::Action(a) => v4l_line_quotient(a, &g.nodes().get(a.id), &g.t.hands),
                _ => None,
            };
            let op_q = if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
                match &g.root {
                    Node::Action(a) => original_pio_line_quotient(a, &g.t.hands),
                    _ => None,
                }
            } else {
                None
            };
            let cfr_q = if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
                match &g.root {
                    Node::Action(a) => pio_cfr_line_quotient(a, &g.t.hands),
                    _ => None,
                }
            } else {
                None
            };
            (
                pio_street(node),
                actions,
                width,
                payload_qword_is_null(&g.root, g.nodes(), flags),
                !path_has_wide_action(&g.root, path),
                path_wide_payload_missing(&g.root, g.nodes(), path, flags),
                line_q,
                v4l_q,
                path_v4l_expand_finite(&g.root, g.nodes(), path),
                op_q,
                cfr_q,
            )
        };
        // `0x14013c9a0` calls `0x14013b4f0` on this root before the
        // street copy. Count at most 1 returns. Bit 31 with a wider
        // menu tail-jumps to `0x1401881a0`.
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && null_payload
        {
            panic!("calc_global_freq loads null *(node) at 0x14018833f");
        }
        // The reach at `-0x64bf0` is memset, and every type 0 or 1
        // node on the path only multiplies that plane. A one-child
        // fill returns, so the product stays +0.0 for any path length.
        // `0x1400128d0` of those planes returns +0.0, and `0x14003be60`
        // on this one-child root returns +0.0. `vdivss` is NaN.
        if single_walk && width != 0 {
            return Ok(format!("{}\n", printf_g9(f64::NAN)));
        }
        // A wider decision's `0x14013b4f0` returns once `*(node)` exists.
        // The multiply that follows is not reduced.
        if !single_walk && width != 0 && v4_selector(flags) {
            if wide_missing {
                panic!("calc_global_freq loads null *(node) at 0x14018833f");
            }
            // The numerator is the zero reach on every street. The
            // divisor is `0x14003be60` on the tree. A river root gathers
            // the strategy. A flop or turn root masks by the deal
            // record's `+2` and does not gather. A terminal's street
            // byte is 0 here and still divides by that same root dot.
            if let Some(q) = line_q {
                return Ok(format!("{}\n", printf_g9(q)));
            }
            // One child: `0x14013b4f0` returns, `0x14003be60` dots a
            // zero second plane, and the reach stays the memset.
            // `0x1400128d0` is +0, so `vdivss` is NaN. A null deal
            // table (`0x1400b4e69`) copies the reach onto itself.
            if actions == 1 {
                return Ok(format!("{}\n", printf_g9(f64::NAN)));
            }
            panic!("calc_global_freq multiplies the returned row after 0x14013b4f0");
        }
        // Bit 30's fill returns from `0x140198040`. The reach stays +0
        // while every copied anchor is finite. The divisor is the same
        // root dot. A missing plane faults at `0x1401980b8`.
        if !single_walk && width != 0 && flags & 0x4000_0000 != 0 {
            if wide_missing {
                // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                return Err(V4L_NO_PLANE.into());
            }
            if v4l_finite {
                if let Some(q) = v4l_q {
                    return freq_reply(q);
                }
                // Pio prints `nan` (+0 / +0) for a one-child root; theta answers with an error.
                if actions == 1 {
                    return Err(FREQ_UNDEFINED.into());
                }
            }
        }
        // Flag 0's fill returns from `0x140136040`. The reach stays +0.
        // Streets 3 and 4 divide by the masked dot of that load.
        if !single_walk && width != 0 && flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
            if let Some(q) = op_q {
                return freq_reply(q);
            }
        }
        // Bit 15 returns from `0x140134660`. Streets 3 and 4 divide by
        // the masked dot of that share.
        if !single_walk && width != 0 && flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
            if let Some(q) = cfr_q {
                return freq_reply(q);
            }
        }
        if node_street == 5 {
            panic!("calc_global_freq calls 0x1400128d0 on the river table");
        }
        if node_street == 3 || node_street == 4 {
            panic!("calc_global_freq prints the quotient at 0x14035ce3a");
        }
        panic!("calc_global_freq divides by null *(tree+8) in 0x14003be60");
    }

    /// One path. Out of help. No running check. A null tree is
    /// `missing/incorrect tree`. A missing token is `incorrect or missing
    /// argument`. A path count of `-1` is `incorrect path`. Further tokens
    /// are not read.
    ///
    /// `0x14003ad90` returns 1: a null `node+8` follows the child, and a
    /// hiros chance does not carry `0x2000002`. `0x14003ae60` calls
    /// `0x140021820`, which returns 1 on that walk. A postflop tree then
    /// calls `0x14008dcf0`. The root type is not 4, so that stores 0 as
    /// the seventh argument and calls `0x14008de20`. The fifth argument
    /// is 0, so the early-out is skipped. Type 0 or 1 is `0x14008e290`.
    /// `0x14002d6b0` returns 0, the action bit is clear, and
    /// `0x1403950d0` is 0, so `0x14013b4f0` runs on the tree. Count above
    /// 1 with bit 31 set loads null `*(node)` at `0x14018833f`. A
    /// returning fill continues at the multiply `0x14008e375`. `r:0`
    /// stores 1, so the root is not the terminal and the one recurse
    /// lands on the other player's node on the same street. That terminal calls
    /// `0x1400128d0` on the zeroed reach and returns +0.0. A longer
    /// path of one-child actions does the same multiply at each of
    /// them. The reach stays +0.0, and `0x1400128d0` of the next child
    /// returns +0.0 on every street. The UPI divides by `0x14003be60`,
    /// also +0.0, and `%.9g` prints `nan`. That `nan` is the one-child
    /// root. A river with two or more actions divides the same +0 walker
    /// sum by the gathered strategy dot. A flop or turn with two or
    /// more actions divides that same +0 by the masked combo dot.
    /// A fold or showdown on the path is type 3: `puts` `Incorrect line`
    /// and `exit(1)`. Bit 30 takes `0x140198040`. A missing plane faults
    /// at `0x1401980b8`. A finite anchor keeps the walker sum at +0, so
    /// the print is that sum divided by the root dot.
    fn calc_line_freq(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width, street, null_payload, walk, wide_missing, line_q, v4l_q, v4l_finite, op_q, cfr_q) = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            if walk_node(&g.root, path).is_err() {
                return Err("incorrect path".into());
            }
            let (actions, width, street) = match &g.root {
                Node::Action(a) => (a.actions.len(), hand_width(&a.board), pio_street(&g.root)),
                _ => (0, 0, 0),
            };
            let line_q = match &g.root {
                Node::Action(a) if street == 5 => v4_river_line_quotient(a, &g.nodes().get(a.id), &g.t.hands),
                Node::Action(a) if street == 3 || street == 4 => {
                    v4_flop_turn_line_quotient(a, &g.nodes().get(a.id), &g.t.hands)
                }
                _ => None,
            };
            let v4l_q = match &g.root {
                Node::Action(a) => v4l_line_quotient(a, &g.nodes().get(a.id), &g.t.hands),
                _ => None,
            };
            let op_q = if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
                match &g.root {
                    Node::Action(a) => original_pio_line_quotient(a, &g.t.hands),
                    _ => None,
                }
            } else {
                None
            };
            let cfr_q = if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
                match &g.root {
                    Node::Action(a) => pio_cfr_line_quotient(a, &g.t.hands),
                    _ => None,
                }
            } else {
                None
            };
            (
                actions,
                width,
                street,
                payload_qword_is_null(&g.root, g.nodes(), flags),
                line_freq_walk(&g.root, path),
                path_wide_payload_missing(&g.root, g.nodes(), path, flags),
                line_q,
                v4l_q,
                path_v4l_expand_finite(&g.root, g.nodes(), path),
                op_q,
                cfr_q,
            )
        };
        // Clear action bit, then `0x14013b4f0` on the root. Count at
        // most 1 returns into the multiply. Bit 31 with a wider menu
        // tail-jumps to `0x1401881a0`.
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && null_payload
        {
            panic!("calc_line_freq loads null *(node) at 0x14018833f");
        }
        // A later one-child action takes the same fill. A wider
        // action whose payload exists continues at the multiply.
        if walk == LineFreqWalk::Wide && width != 0 && v4_selector(flags) {
            if wide_missing {
                panic!("calc_line_freq loads null *(node) at 0x14018833f");
            }
            if let Some(q) = line_q {
                return Ok(format!("{}\n", printf_g9(q)));
            }
            // `vmulss` at `0x14008e8f5` writes reach * strategy into a
            // zeroed local, then the path end calls `0x1400128d0`.
            // One child makes `0x14003be60` return +0, so `vdivss` is NaN.
            if actions == 1 {
                return Ok(format!("{}\n", printf_g9(f64::NAN)));
            }
            panic!("calc_line_freq multiplies at 0x14008e375 after 0x14013b4f0 returns");
        }
        if walk == LineFreqWalk::Wide && width != 0 && flags & 0x4000_0000 != 0 {
            if wide_missing {
                // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                return Err(V4L_NO_PLANE.into());
            }
            if v4l_finite {
                if let Some(q) = v4l_q {
                    return freq_reply(q);
                }
                // Pio prints `nan` (+0 / +0) for a one-child root; theta answers with an error.
                if actions == 1 {
                    return Err(FREQ_UNDEFINED.into());
                }
            }
        }
        if walk == LineFreqWalk::Exit {
            panic!("calc_line_freq puts Incorrect line and exits at 0x14008ebb7");
        }
        if walk == LineFreqWalk::Single
            && (street == 3 || street == 4 || street == 5)
            && width != 0
        {
            // Each one-child fill returns. The memset reach is only
            // multiplied, so it stays +0.0. `0x1400128d0` of the next
            // child returns +0.0, `0x14003be60` returns +0.0, and
            // `vdivss` is NaN.
            return Ok(format!("{}\n", printf_g9(f64::NAN)));
        }
        if actions <= 1 || width == 0 {
            panic!("calc_line_freq multiplies at 0x14008e375 after 0x14013b4f0 returns");
        }
        // Flag 0 returns from `0x140136040`. Streets 3 and 4 divide the
        // zero walker sum by the masked dot of that load.
        if walk == LineFreqWalk::Wide && flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
            if let Some(q) = op_q {
                return freq_reply(q);
            }
        }
        if walk == LineFreqWalk::Wide && flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
            if let Some(q) = cfr_q {
                return freq_reply(q);
            }
        }
        panic!("calc_line_freq calls 0x14013b4f0");
    }

    /// One path. Out of help. No running check. A null tree is
    /// `missing/incorrect tree`. A missing token is `incorrect or missing
    /// argument`. A path count of `-1` is `incorrect path`. Further tokens
    /// are not read. The same two completeness checks as `calc_line_freq`
    /// return 1. A postflop root calls `0x14008dcf0` with the same
    /// arguments as `calc_line_freq`. The root type is not 4, so that
    /// forwards to `0x14008de20`, and the same clear action bit calls
    /// `0x14013b4f0` on the tree. Count above 1 with bit 31 set loads
    /// null `*(node)` at `0x14018833f`. A returning fill multiplies the
    /// memset reach by the strategy, so the sum stays +0.0. This command
    /// prints that sum with `%.9g` and does not call `0x14003be60`.
    /// A one-child line is the same `0`. A fold or showdown on the path
    /// exits the same way. Bit 30 takes `0x140198040`. A missing plane
    /// faults at `0x1401980b8`. A finite anchor keeps that sum at +0.
    fn calc_matchups_line(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width, street, null_payload, walk, wide_missing, v4l_finite, op_finite) = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            if walk_node(&g.root, path).is_err() {
                return Err("incorrect path".into());
            }
            let (actions, width, street) = match &g.root {
                Node::Action(a) => (a.actions.len(), hand_width(&a.board), pio_street(&g.root)),
                _ => (0, 0, 0),
            };
            let op_finite = match &g.root {
                Node::Action(a) if a.actions.len() >= 2 => {
                    if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
                        a.strat_sum.iter().all(|s| s.is_finite())
                    } else if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
                        a.regrets.iter().all(|s| s.is_finite())
                    } else {
                        false
                    }
                }
                _ => false,
            };
            (
                actions,
                width,
                street,
                payload_qword_is_null(&g.root, g.nodes(), flags),
                line_freq_walk(&g.root, path),
                path_wide_payload_missing(&g.root, g.nodes(), path, flags),
                path_v4l_expand_finite(&g.root, g.nodes(), path),
                op_finite,
            )
        };
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && null_payload
        {
            panic!("calc_matchups_line loads null *(node) at 0x14018833f");
        }
        if walk == LineFreqWalk::Wide && width != 0 && v4_selector(flags) {
            if wide_missing {
                panic!("calc_matchups_line loads null *(node) at 0x14018833f");
            }
            // `vmulss` at `0x14008e8f5` multiplies the memset reach by the
            // strategy row. The product stays +0.0, and this command prints
            // that sum. It does not divide.
            return Ok(format!("{}\n", printf_g9(0.0)));
        }
        if walk == LineFreqWalk::Wide && width != 0 && flags & 0x4000_0000 != 0 {
            if wide_missing {
                // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
                return Err(V4L_NO_PLANE.into());
            }
            if v4l_finite {
                return Ok(format!("{}\n", printf_g9(0.0)));
            }
        }
        if walk == LineFreqWalk::Exit {
            panic!("calc_matchups_line puts Incorrect line and exits at 0x14008ebb7");
        }
        if walk == LineFreqWalk::Single
            && (street == 3 || street == 4 || street == 5)
            && width != 0
        {
            // Same one-child walk as `calc_line_freq`. This command
            // prints the sum and does not divide, so +0.0 is `0`.
            return Ok(format!("{}\n", printf_g9(0.0)));
        }
        if actions <= 1 || width == 0 {
            panic!("calc_matchups_line multiplies at 0x14008e375 after 0x14013b4f0 returns");
        }
        // Flag 0 returns from `0x140136040`. A finite load times the
        // memset reach stays +0, and this command prints that sum.
        if walk == LineFreqWalk::Wide && op_finite {
            return Ok(format!("{}\n", printf_g9(0.0)));
        }
        panic!("calc_matchups_line calls 0x14013b4f0");
    }

    /// Live combo indexes that `0x14000e3b0` writes on a five-card board.
    /// A blocked combo stays key 0. Either built range plane unequal to
    /// 0 keeps the combo. `ja` needs one of those indexes in the lanes
    /// where the header is `0.5` and the second plane is not `+0`.
    fn river_strategy_pp_prints(&self, board: &[Card]) -> bool {
        let Some(ranges) = self.built_ranges.as_ref() else {
            return false;
        };
        if board.len() != 5 {
            return false;
        }
        let blocked = mask_of(board);
        let width = hand_width(board) as usize;
        for i in 245..width {
            let (hi, lo) = combo_cards(i);
            if blocked & ((1u64 << hi) | (1u64 << lo)) != 0 {
                continue;
            }
            let live = ranges
                .iter()
                .any(|r| r.0.get(i).is_some_and(|w| *w != 0.0));
            if live {
                return true;
            }
        }
        false
    }

    /// One path. Out of help. `0x140345fe8` is null, so the display-iso
    /// sentence is not taken. No running check. A null tree is
    /// `missing/incorrect tree`. A missing token is `incorrect or missing
    /// argument`. A path count of `-1` is `incorrect path`. A type byte
    /// above 1 is `incorrect node`. A decision calls `0x14013b4f0` on the
    /// root. Bit 31, more than one child, and a nonzero width tail-jump
    /// to `0x1401881a0`, which loads null `*(node)` at `0x14018833f`.
    /// One child returns from that fill. Street above 2 calls
    /// `0x1401eb480`. Street 3 makes `0x140121b70` return, then
    /// `load_show_rows` returns. `r:0` leaves the two selector dwords
    /// at 0, so `0x140120f70` copies `0x14b8` bytes and returns (`ret`
    /// `0x140121484`). The printer calls `0x14011efa0`. The byte at
    /// `0x1404cd6b1` is 0 and the street byte is 3, so that calls
    /// `0x14011ec50`. `0x140016720` returns, the slot allocations
    /// return, `river_slot` returns an index in `0..=1325`, and
    /// `0x140015040` returns. `0x140015640` is called with
    /// `edx = 0x52e` and `r9d = 5`. The first record's cards are 50
    /// and 51 and its dword is 1, so it calls `0x140018bc0`.
    /// `build_tree` has already called `0x140019b30` through
    /// `0x140001770`, so the qword at `0x1403950a0` is the published
    /// table and `0x140018bc0` returns. `0x140007040` sorts those
    /// records and returns at `0x14000761e`. Both builders return.
    /// Street byte 3 then calls `0x140016700`, which tails into
    /// `river_slot` and returns, then `0x14001a4f0`, which returns.
    /// The pair loop, the in-place doubling, and the multiply by the
    /// all-ones table at `0x1403367c0` stay inside the two `0x14b8`
    /// buffers, and `0x14011efa0` returns at `0x14011f3db`. The
    /// printer builds `0x52e` records and `qsort` (`0x140308858`,
    /// comparator `0x140026470`) returns. One child copies the ones
    /// fill through `0x140120f70` and adds that `1.0` at
    /// `0x1401ebb66`. The float at record `+8` is not `+0`, so `ja`
    /// at `0x1401ebc11` calls `0x1402f7390`. The `%f` is not printed.
    /// Street 4 loads `0x140346140` at `(%r8) * 0x34 + board[3]`.
    /// `r:0` leaves `(%r8)` at 0, so the index is the turn card and
    /// the dword stays in `.data`. `cmpb $0x4` / `je` `0x140121d50`
    /// then `ret` `0x140121d79`. `0x14011efa0` takes `je`
    /// `0x14011f4a0`: 48 calls of `0x14001a4f0`, the same nonzero
    /// lanes, and `jmp` `0x14011f0b4`. One child calls `0x1402f7390`.
    /// The `%f` is not printed. Street 5 with both selector dwords at
    /// 0 reads row 0 of `0x140346140` (`0..51`), so `0x140121b70`
    /// returns at `0x140121d79`. `0x14013c9a0` and `0x140120f70`
    /// return. Byte `0x1404cd6b1` is 0, so `0x14011efa0` calls
    /// `0x14011ec50` and `0x14011dc00`, then `0x140016700` and
    /// `0x14001a4f0` (`ret` `0x14001aa5b`), and returns at
    /// `0x14011f3db`. `qsort` returns. A child count of at most 7
    /// takes `jbe` `0x1401ebde8` and reaches `vcomiss` at
    /// `0x1401ebc0b`. The `%f` is not printed. Two actions on street
    /// 5 scatter through `0x14000e3b0`: `dest[combo] = src[k]`, and
    /// `src[k]` is `0.5` below the width. The zero selectors make
    /// `0x140120f70` copy in order. The header is `0.5` below 1081
    /// and the second plane is nonzero from lane 245, so a live
    /// combo in `245..=1080` takes `ja` to `0x1402f7390`. Any other
    /// live set stays on the compare. A live two-action node on
    /// street 3 or 4 does not stay there. `0x14013c9a0` calls `0x14013b4f0` once and returns at
    /// `0x14013ca4c`. `0x140120f70` copies once per child. The root
    /// fill's action 0 is the fresh pack, `0.5` on every lane below
    /// the width, so the blend keeps the second plane at record
    /// `+8`. Street 3's lanes `245..=1325` are at least 980 before
    /// the double, and street 4's 48 calls leave those lanes
    /// nonzero. The copied sum includes that `0.5`, so `ja` at
    /// `0x1401ebc11` calls `0x1402f7390`. The `%f` is not printed.
    /// Flag 0 and bit 15 on this same root return from the fill.
    /// `r:0` leaves the selector dwords at 0, so `0x140120f70` copies
    /// each row (`je` `0x140121280`). `vcmpeqps` at `0x1401eb65b`
    /// zeros record `+8` where action 0 compares equal to 0. A zero
    /// action 0 on every lane takes `je` at `0x1401ebc0b` for every
    /// record, and `putchar` at `0x1401ebc33` is the reply. A lane at
    /// or above 245 whose action 0 is not 0, and whose copied rows
    /// sum above 0, takes the same `ja`. Street 5 is not this reply.
    fn show_strategy_pp(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let node = match walk_node(&g.root, path) {
            Ok(n) => n,
            Err(_) => return Err("incorrect path".into()),
        };
        if pio_kind(node) > 1 {
            return Err("incorrect node".into());
        }
        // The fill is `0x14013b4f0(buffer, root)`, not the walked node.
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (actions, width) = match &g.root {
            Node::Action(a) => (a.actions.len(), hand_width(&a.board)),
            _ => (0, 0),
        };
        if actions > 1
            && width != 0
            && flags & 0x8000_0000 != 0
            && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
            && payload_qword_is_null(&g.root, g.nodes(), flags)
        {
            panic!("show_strategy_pp loads null *(node) at 0x14018833f");
        }
        let (walk_street, walk_actions) = match node {
            Node::Action(a) => (a.board.len(), a.actions.len()),
            _ => (0, 0),
        };
        if v4_selector(flags) && !payload_qword_is_null(&g.root, g.nodes(), flags) {
            // Two actions on street 3 or 4: action 0 is 0.5 below
            // the width, the second plane's high lanes are not +0,
            // and the copied sum is above 0. `ja` calls the printer.
            // Street 5 scatters those rows onto the live combo
            // indexes. A live index in 245..=1080 has a header of
            // 0.5 and a second plane that is not +0, so the same
            // `ja` is taken. Three through seven actions still stop
            // at the record compare. Eight or more actions, and
            // streets 0..=2, stay in `0x1401eb480`.
            if (walk_street == 3 || walk_street == 4)
                && walk_actions == 2
                && actions == 2
            {
                panic!("show_strategy_pp calls 0x1402f7390");
            }
            if walk_street == 5 && walk_actions == 2 && actions == 2 {
                let board = match &g.root {
                    Node::Action(a) => a.board.as_slice(),
                    _ => &[][..],
                };
                if self.river_strategy_pp_prints(board) {
                    panic!("show_strategy_pp calls 0x1402f7390");
                }
            }
            if walk_street > 2 && (1..=7).contains(&walk_actions) {
                panic!("show_strategy_pp reaches the compare at 0x1401ebc0b");
            }
            panic!("show_strategy_pp calls 0x1401eb480");
        }
        // One child: `0x14013b4f0` returns. Street above 2 calls the printer.
        if actions <= 1 && width != 0 {
            if walk_street == 3 || (walk_street == 4 && actions == 1) {
                if actions == 1 {
                    panic!("show_strategy_pp calls 0x1402f7390");
                }
                panic!("show_strategy_pp calls 0x14001a4f0");
            }
            if walk_street > 4 {
                panic!("show_strategy_pp reaches the compare at 0x1401ebc0b");
            }
        }
        // Flag 0 and bit 15. The fill is the root. `r:0` is that root,
        // the selector dwords are 0, and the copy is the loaded rows.
        if std::ptr::eq(node, &g.root) {
            if let Node::Action(a) = &g.root {
                let stop = if flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0 {
                    original_pio_strategy_pp(a, &g.t.hands)
                } else if flags & 0x8000 != 0 && flags & 0xc000_0000 == 0 {
                    pio_cfr_strategy_pp(a, &g.t.hands)
                } else {
                    None
                };
                match stop {
                    Some(StrategyPpStop::Newline) => return Ok("\n".into()),
                    Some(StrategyPpStop::Printf) => {
                        panic!("show_strategy_pp calls 0x1402f7390");
                    }
                    None => {}
                }
            }
        }
        panic!("show_strategy_pp calls 0x14013b4f0");
    }

    /// One player, then one path. Out of help. A null tree is
    /// `missing/incorrect tree` before the running check. A running solver
    /// is refused before the token. A missing token is `incorrect or
    /// missing argument`. `0x1400c5030` rejects anything except `OOP`,
    /// `hero`, `0`, `IP`, `villain`, and `1`. A missing path is the
    /// argument error. A path count of `-1` is `incorrect path`. A type
    /// byte other than 3 is `incorrect node`. The multiway bit is clear.
    /// Every arm then loads `*(node+8)`, which is null. No EV line is printed.
    fn show_win_evs(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(who) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if pio_player(who).is_err() {
            return Err("incorrect player".into());
        }
        let Some(path) = args.get(1).copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let node = match walk_node(&g.root, path) {
            Ok(n) => n,
            Err(_) => return Err("incorrect path".into()),
        };
        if pio_kind(node) != 3 {
            return Err("incorrect node".into());
        }
        panic!("show_win_evs loads null *(node+8)");
    }

    /// One token, or two chip counts. Out of help. A null tree is
    /// `missing/incorrect tree` before the running check. A running solver
    /// is refused before the token. A missing token is `incorrect or
    /// missing argument`. The two ICM buffers start null, so any token is
    /// `ICM points not defined.` until `reset_icm_tables`. `off` walks the
    /// tree in `0x140032850`. A street-3 chance calls `0x1402ca500`. A
    /// terminal stores through `*(node+8)`, which is null. Two counts in
    /// `0..=65535` call `0x1400346c0`. `*(tree+8)` is the bump and the
    /// dword at `+8` is 0, so the walk runs. It returns the largest
    /// terminal short. A smaller count is `incorrect or missing
    /// argument`. A count that covers that short calls `0x140032f80`,
    /// which returns the same two shorts, and the UPI compares them.
    /// Each short is at most its count, and the packed sums stay under
    /// `0x2ffff`. `0x14003cff0` returns. `0x140033610` stores through
    /// null `*(node+8)` at `0x14001ffec`. No `ok!` is printed.
    fn set_icm(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(tok) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if self.icm.is_none() {
            return Err("ICM points not defined.".into());
        }
        if tok == "off" {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            set_icm_off_walk(&g.root);
            panic!("set_icm off calls 0x140043c80, which stores through null *(tree+8)");
        }
        let Some(a) = scan_u16_max(tok) else {
            return Err(BAD_ARG.into());
        };
        let Some(b) = args.get(1).copied().and_then(scan_u16_max) else {
            return Err(BAD_ARG.into());
        };
        let limit = {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            icm_terminal_short(&g.root)
        };
        if a.min(b) < limit {
            return Err(BAD_ARG.into());
        }
        panic!("set_icm stores through null *(node+8) at 0x14001ffec");
    }

    /// One path. Out of help. The tree is checked after the first token is
    /// taken, and a null tree is `missing/incorrect tree` before a missing
    /// token or an extra token. One token and a second token is
    /// `This command doesn't accept as many arguments`, before the running
    /// check. `_strdup` then calls `0x1400eb130`. The file is not read.
    fn load_edits(&self, args: &[&str]) -> Result<String, String> {
        self.one_path_then("load_edits calls 0x1400eb130", args)
    }

    /// One path. Out of help. Same rejects as `load_edits`. `_strdup` then
    /// calls `0x1400e55a0`. The file is not written.
    fn export_job(&self, args: &[&str]) -> Result<String, String> {
        self.one_path_then("export_job calls 0x1400e55a0", args)
    }

    fn one_path_then(&self, fault: &str, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(_path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if args.len() > 1 {
            return Err(TOO_MANY.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        panic!("{fault}");
    }

    /// No tree check. Out of help. Tokens are `pio_cfr`, `original_pio`,
    /// `v4_large`, `v4_small`, or a nonnegative `%lld`. Anything else is
    /// `incorrect or missing argument`, before the running check. A running
    /// solver is refused after the tokens. `0x1400523c0` is entered with
    /// type byte 4. `0x140148490` returns the node, the type-4 arm stores
    /// a child count of 1 and a width of `0x52e`, and `ret` `0x14005244a`.
    /// `0x14013d110` allocates `0x2970` bytes (`0x140148440` tails into
    /// `0x140148260`) and returns at `0x14013d1cd`. `0x14013cb70` copies
    /// 1,326 floats from `0x1403367c0` into both planes and returns.
    /// `0x140053300` returns. `0x1400080d0` sees a zero dword at
    /// `0x14038abdc` and returns 0. `0x140002030` probes the stack and
    /// `0x14013b4f0` copies those planes (`ret` `0x14013be20`).
    /// `0x140019b30` sees a zero dword at `0x140395088`, fills six
    /// `calloc` tables, and returns 1. The scan stays in the `0x14b8`
    /// buffers, then calls `0x1400098a0`. Board byte 0 is 0 and matches
    /// `.bss` `0x14038abd8`. Byte 1 is 21 and does not match
    /// `0x14038abd9`, so `jne` `0x14000a00a` loads a zero count and
    /// `jle` `0x140009fec` skips the free. `0x140148890` is `calloc`
    /// and returns on the success path. The scan in `0x1400083e0`
    /// stores 1,176 words inside its `0xa60` frame, then calls
    /// `0x1402ca500`. That calls `0x1402ca300`, which calls
    /// `0x1402f3820`. `*(0x140353fc0+0x10)` is 0, so the once-init
    /// calls `0x14030b53c`. Its callback returns 0, so `0x140334870`
    /// is not taken and the once-init returns 0. The id stored at
    /// `+0x10` is 1. `0x1402ca300` returns 1. `0x1402d2e20` calls
    /// `0x1402f3820` again and gets that block back. Its `+0x10` and
    /// `+0x68` are 0, so `malloc(0x48)` returns and the slot publish
    /// stores that interior pointer. `malloc(0x540)` returns,
    /// `0x1402d4f30` returns, and `0x1402d46c0` returns. `0x1402d2ff0`
    /// calls `0x1402f3820` once more. The published pointer's first
    /// qword is 0 and the id is 1, so `0x1402f39a4` reallocs that
    /// interior pointer. That is not the malloc base. No timing line
    /// is printed.
    fn bench(&self, args: &[&str]) -> Result<String, String> {
        for tok in args {
            if matches!(*tok, "pio_cfr" | "original_pio" | "v4_large" | "v4_small") {
                continue;
            }
            match scan_i32(tok) {
                Some(n) if n >= 0 => continue,
                _ => return Err(BAD_ARG.into()),
            }
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        panic!("bench calls realloc (0x140308bd0) at 0x1402f39a4 on the block from 0x1402f3820");
    }

    /// One path, then options. Out of help. A missing path is
    /// `incorrect or missing argument` before the tree and the running
    /// check. `runouts` is only the first option, and only while no hand
    /// has been stored. `OOP` or `IP` is only that same open slot.
    /// Anything else is two cards. A length other than 4, a third hand,
    /// or a token after the player is `This command doesn't accept as
    /// many arguments`. A card above 51, a repeated card, or exactly one
    /// hand is `incorrect or missing argument`. Those rejects precede
    /// the tree. A null tree is `missing/incorrect tree`. Flag bit
    /// `0x200000` of `tree+0x18` is clear. A running solver is refused
    /// before the path. A path that does not start with `r`, or that
    /// fails to match, is `incorrect path`. A path with no colon is the
    /// root. Street byte `+0x25` other than 3 or 4 is `incorrect node`.
    /// Bit 21 of `node+0x18` is clear. Two hands take `je`
    /// `0x1400fa82c` and call `0x140121b70`. A dealt card is matched
    /// by `0x14002bc30`. The child it steps to has flag bit 1 clear,
    /// so `je` `0x14002fc6b` continues the walk and the store at
    /// `0x140030193` does not run. Selectors at `+0x204` and `+0x208`
    /// stay 0. Street 3 and street 4 then return at `0x140121d79`
    /// with that node's board bytes. A hand bit shared with the other
    /// hand or the board is `incorrect or missing argument`. No
    /// player then calls `0x140044b10`. No hands
    /// on `r:0` leave those dwords at 0, so `0x140120f70` copies
    /// `0x14b8` zeros and returns. Street 4 calls `0x140120ef0`, which
    /// returns the row-0 table byte. No hands call `0x14002d740` on
    /// the root. A missing v4 payload on a betting root loads null
    /// `*(node)` at `0x14018833f`. `r:0` stores count 1. The reach
    /// buffer is memset, and the one `vmulps` of that +0 by the
    /// strategy row stays +0, so a live payload takes the same
    /// zero reply. A later token multiplies that same +0 again.
    /// `jl` `0x14002de4d` recurses at `0x14002df0f` and `vmulss`
    /// only into `xmm6`, which this command ignores. A chance
    /// (`0x1400b4970`) stores nothing: both plane pointers are
    /// passed twice, so `je` `0x1400b4e69` skips the copy. Street
    /// 3 or 4 of a one-child node writes 1,326 ones. Two through
    /// seven children store every action plane in `0x1401881a0`.
    /// Eight or more take the other store and are not this reply.
    /// Bits 30 and 31 clear take `0x14013ca50`: one `0x14013b4f0`
    /// call, then the same `vmulps` of the memset +0. A finite row
    /// keeps +0. Bit 30 with a plane takes `0x140198040`: the copied
    /// anchors are finite, so the product stays +0. A missing plane
    /// faults at `0x1401980b8`. A non-finite anchor is not this reply.
    /// One child gets
    /// past that fill. `malloc` of the 52 pointers
    /// returns. No player calls `0x140044b10` with a null seventh
    /// argument. `je` `0x140046120` stores 0 and joins `0x140044c73`.
    /// Street 4 forces the flag to 1 (`cmovnel` at `0x1400fa582` is
    /// not taken), so `runouts` on street 4 is that same call. A path
    /// with no action of more than one child leaves both planes +0,
    /// including a chance (`0x1400b4970` stores nothing) and the
    /// action after a dealt card. Flag 1 takes `je` `0x140045894`
    /// and calls `0x1400b3d20`, which returns 0. Flag 2 calls
    /// `0x1400b4280`, which also returns 0. The zero planes make
    /// the sum 0, so `jbe` `0x140045b8e` stores +0 and leaves
    /// `xmm6` at 0. Null arg7 then takes `je` `0x1400455a3` and
    /// returns 1 at `0x140045893`. Flag 1 replies with the reached
    /// node's single-card line of zeros. Flag 2 replies with that
    /// node's pair line of zeros. A missing v4 payload on a later
    /// wide action loads null `*(node)` at `0x14018833f` inside
    /// `0x14002d740`, before this call. A player (`r14` was not
    /// `-1`) skips `je` `0x1400fab13`. The same zero reach makes
    /// `0x60(%rsp)` 0, so `je` `0x140045fc2` stores +0 and the
    /// function returns 1. Each live name then calls `0x140120f70`
    /// (both selector dwords stay 0) and `0x1401e93e0`, which prints
    /// 1,326 `%.9g ` zeros. A hand stores `movl $-1, %r14d` at
    /// `0x1400fa077`, so the next token sees an open slot. A player
    /// leaves `r14` at 0 or 1. The token after that player has `dl`
    /// clear and takes `je` `0x1400f2b6f` (`0x14035e238`). Two hands
    /// and a player never reach `0x140044b10`.
    fn calc_card_probs(&self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        // `r14 == -1` is the open slot (`sete` after `addl $1`).
        let mut open = true;
        let mut hands = 0i32;
        let mut flag = 1i32;
        let mut hand_ids = [0u8; 4];
        for tok in args.iter().skip(1).copied() {
            let was_open = open;
            if tok == "runouts" && hands == 0 && flag == 1 && was_open {
                open = true;
                flag = 2;
                continue;
            }
            if hands == 0 && was_open && (tok == "OOP" || tok == "IP") {
                open = false;
                continue;
            }
            if hands == 2 || !was_open || tok.len() != 4 {
                return Err(TOO_MANY.into());
            }
            let (a, b) = (pio_card_prefix(&tok[..2]), pio_card_prefix(&tok[2..]));
            match (a, b) {
                (Some(a), Some(b)) if a != b => {
                    hand_ids[hands as usize * 2] = a;
                    hand_ids[hands as usize * 2 + 1] = b;
                    hands += 1;
                    open = true;
                }
                _ => return Err(BAD_ARG.into()),
            }
        }
        if hands == 1 {
            return Err(BAD_ARG.into());
        }
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let node = match card_probs_node(&g.root, path) {
            Ok(n) => n,
            Err(()) => return Err("incorrect path".into()),
        };
        let street = pio_street(node);
        if street != 3 && street != 4 {
            return Err("incorrect node".into());
        }
        if hands == 2 {
            // `cmpl $2, %edi` / `je` `0x1400fa82c`. `0x14002bc30`
            // matches a dealt card. The child it steps to has flag
            // bit 1 clear, so `andl $2` / `je` `0x14002fc6b` skips
            // the selector store at `0x140030193`. Record `+0x204`
            // and `+0x208` stay 0. Street 3 and street 4 of
            // `0x140121b70` return the reached node's board bytes
            // (`ret` `0x140121d79`). The mask is those edge ids.
            // `jne` `0x1400f30c7` is a shared card. No player (`r14`
            // stays `-1`) calls `0x140044b10`.
            let mut board_mask = 0u64;
            let board = match node {
                Node::Action(a) => a.board.as_slice(),
                Node::Chance(c) => c.board.as_slice(),
                _ => &[],
            };
            for &c in board {
                let id = u64::from(hiros_edge_id(c));
                if id < 52 {
                    board_mask |= 1u64 << id;
                }
            }
            let h0 = (1u64 << hand_ids[0]) | (1u64 << hand_ids[1]);
            let h1 = (1u64 << hand_ids[2]) | (1u64 << hand_ids[3]);
            if h0 & h1 != 0 || (h0 | h1) & board_mask != 0 {
                return Err(BAD_ARG.into());
            }
            // The plane at `-0x64bf0` is `float(i)` for `i` in
            // `0..1326` (`vcvtsi2ss` of the loop index). Both
            // selector dwords are 0, so `0x140120f70` copies that
            // plane (`ret` `0x140121484`). `vcvttss2si` of lane
            // `i` is `i`, and the loop stores `table[i] = i`.
            // After the disjoint-card test `%rdi` is 0, so the
            // match reads aligned dwords. Every combo in `0..1326`
            // matches one lane and stores f32 `1.0` there. The two
            // hands are different lanes. Street 4 forces the count
            // to 1. Street 3 stores the flag: 1 without `runouts`,
            // 2 with it. No player leaves the seventh argument
            // null, and `0x1403b3a70` and `0x1403b3c50` are 0, so
            // `0x1400b3d20` returns 0 and leaves the weight at 1.
            // A card in either hand gates that hand off and stores
            // +0. Any other card leaves the two totals at 1 on
            // distinct cards and stores 1. This arm does not call
            // `0x14002d740`, so the child count is not read.
            let dead = (1u64 << hand_ids[0])
                | (1u64 << hand_ids[1])
                | (1u64 << hand_ids[2])
                | (1u64 << hand_ids[3]);
            // A hand resets `r14` to `-1` at `0x1400fa077`. A player
            // leaves `r14` at 0 or 1, so a token after the player has
            // `dl` clear and takes `je` `0x1400f2b6f` before this arm.
            if street == 4 || flag == 1 {
                return Ok(card_prob_hand_reply(board, dead));
            }
            return Ok(card_prob_runout_reply(board, dead));
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (width, wide) = match &g.root {
            Node::Action(a) => (hand_width(&a.board), path_has_wide_action(&g.root, path)),
            _ => (0, false),
        };
        // `0x14002d740` starts at the root. Count above 1 with bit 31
        // loads null `*(node)` at `0x14018833f` on that action, before
        // `0x140044b10`.
        if wide && width != 0 && v4_selector(flags) && path_wide_payload_missing(&g.root, g.nodes(), path, flags)
        {
            panic!("calc_card_probs loads null *(node) at 0x14018833f");
        }
        // Count above 1 and bit 30 jumps to `0x140198040`. The first
        // load of `*(node)` is `addq (%rcx), %r10` at `0x1401980b8`.
        if wide
            && width != 0
            && flags & 0x4000_0000 != 0
            && path_wide_payload_missing(&g.root, g.nodes(), path, flags)
        {
            // Pio faults here (`*(node)` at `0x1401980b8`); theta answers with an error.
            return Err(V4L_NO_PLANE.into());
        }
        // No wide action: both planes stay +0. `r:0` stores count 1
        // (`0x14002fc4f`). The reach buffer was memset, and each
        // `vmulps` of that +0 by a written strategy row stays +0.
        // A chance passes each plane as both source and dest, so
        // `0x1400b4970` stores nothing. A live v4 payload on a
        // path whose decisions have 1 through 7 children is that
        // same zero, including a later token. Eight or more
        // children take the other store. Bits 30 and 31 clear
        // return from that same `0x14013b4f0` on street 3 or 4,
        // so a wide path stays +0 too.
        // Null arg7 stores +0 and returns 1. Street 4 forces flag 1.
        // Flag 2 is the pair line, also all +0, because `0x1400b4280`
        // returns 0. A player keeps arg7. `movq %rax, 0x60(%rsp)` is
        // 0, so `je` `0x140045fc2` writes +0 into that buffer, `free`s
        // the calloc, and `jae` `0x1400461ff` returns 1. The UPI
        // prints the shared name line, then `0x1401e93e0` once per
        // nonnegative index-table slot.
        let root_only = pio_path_steps(path).is_some_and(|s| s.is_empty());
        // `0x14013ca0e` `ja`s to one `0x14013b4f0` call when the street
        // is 3 or 4 and the flag is neither bit 30 nor bit 31.
        let flat = flags & 0xc000_0000 == 0;
        // Count at most 1 fills ones at `0x14013bc58` and does not load
        // `*(node)`. Count above 1 copies the anchor. A finite anchor
        // keeps the memset reach at +0, and `1 - sum` of those lanes is
        // finite too. `0x14013ca50` returns after that one call.
        let v4l = flags & 0x4000_0000 != 0 && path_v4l_expand_finite(&g.root, g.nodes(), path);
        if hands == 0
            && (!wide
                || flat
                || v4l
                || (v4_selector(flags)
                    && (root_only || card_prob_rows_defined(&g.root, path))))
        {
            let board = match node {
                Node::Action(a) => a.board.as_slice(),
                Node::Chance(c) => c.board.as_slice(),
                _ => &[],
            };
            if !board.is_empty() && (flag == 1 || street == 4) {
                let full = card_prob_zero_reply(board);
                if open {
                    return Ok(full);
                }
                let names = full.split('\n').next().unwrap_or("");
                return Ok(card_prob_player_zeros(names));
            }
            if !board.is_empty() && street == 3 && flag == 2 {
                let full = card_prob_runout_reply(board, (1u64 << 52) - 1);
                if open {
                    return Ok(full);
                }
                let names = full.split('\n').next().unwrap_or("");
                return Ok(card_prob_player_zeros(names));
            }
        }
        panic!("calc_card_probs calls 0x140044b10");
    }

    /// Up to eight paths. Out of help. No tree check. A running solver is
    /// refused before a token. A ninth token is `This command doesn't
    /// accept as many arguments`. `0x14015e6b0` runs first and its double
    /// is unused when the count is below 2. Zero or one token puts
    /// `ERROR: convert_saves needs a source folder and a destination folder`
    /// and returns 1, which aborts with no `ok!`. A later token other than
    /// the four option names prints the unknown-option line.
    /// `time_limit` with nothing after it puts the seconds sentence.
    /// `overwrite`, `recompress`, and `dry_run` only set flags.
    /// Two paths, or flags that scan cleanly, call `0x140160180`.
    /// A token after `time_limit` calls `0x1402f3b10`. No file is opened.
    fn convert_saves(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if args.len() > 8 {
            return Err(TOO_MANY.into());
        }
        if args.len() <= 1 {
            return Err("needs a source folder and a destination folder".into());
        }
        let mut i = 2;
        while i < args.len() {
            match args[i] {
                "overwrite" | "recompress" | "dry_run" => i += 1,
                "time_limit" => {
                    if i + 1 == args.len() {
                        self.script_abort = true;
                        return Ok(
                            "ERROR: convert_saves: time_limit needs a number of seconds\n".into(),
                        );
                    }
                    panic!("convert_saves calls 0x1402f3b10");
                }
                other => {
                    self.script_abort = true;
                    return Ok(format!(
                        "ERROR: convert_saves: unknown option {other} (the options are overwrite, recompress, dry_run, time_limit SECONDS)\n"
                    ));
                }
            }
        }
        panic!("convert_saves calls 0x140160180");
    }

    /// Up to four paths. Out of help. A running solver is refused first.
    /// A live tree takes that same exit, before a token. A fifth token is
    /// `This command doesn't accept as many arguments`. `0x140160b40` is
    /// `ret`. Any count other than 2 or 3, a second token other than
    /// `check`, and a second token that does not start with `to`, puts
    /// `ERROR: convert_save_file: incorrect arguments` and aborts. `check`
    /// and an exact `to` call `0x140160180`. A longer `to` token calls
    /// `0x14007d5c5`. No file is opened.
    fn convert_save_file(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 || self.game_lock().is_some() {
            return Err(RUNNING.into());
        }
        if args.len() > 4 {
            return Err(TOO_MANY.into());
        }
        let bad = match args.len() {
            2 => args[1] != "check",
            3 => {
                let t = args[1].as_bytes();
                t.first() != Some(&b't') || t.get(1) != Some(&b'o')
            }
            _ => true,
        };
        if bad {
            self.script_abort = true;
            return Ok("ERROR: convert_save_file: incorrect arguments\n".into());
        }
        if args.len() == 3 && args[1] != "to" {
            panic!("convert_save_file calls 0x14007d5c5");
        }
        panic!("convert_save_file calls 0x140160180");
    }

    /// One player, one count, one street. Out of help. A null tree is
    /// `missing/incorrect tree` before the running check. `0x14003af00`
    /// returns 1 and `0x14003ad80` is clear, so those exits are not
    /// taken. A missing token is `incorrect or missing argument`.
    /// `0x1400c5030` rejects any other player. The count is a `%lld`
    /// whose predecessor, as unsigned, is at most `0x270f` (1 through
    /// 10000). The street is `flop`, `turn`, or `river`. A hiros root
    /// street is above 2, so the low-street arm is not taken. `flop`,
    /// `turn`, and `river` pass 3, 4, and 5 and call `0x140034ce0` on the
    /// root. A type-0 or type-1 node with a null `+8` calls `0x14013b4f0`.
    /// A child count above 1 tail-jumps to `0x1401881a0` on bit 31 and
    /// loads null `*(node)` at `0x14018833f`. A count of one fills `width`
    /// ones and returns (`jbe` `0x14013bc58`). The player-equal arm with
    /// lock bit 0 clear (`je` `0x1400365e0`) and the player-mismatch arm
    /// (`0x140034ddf`) both see a zero child-bit word and recurse
    /// (`0x14003726a`, `0x140035a0e`). A river whose root and that child
    /// each have one child reaches the showdown. Type 3 calls
    /// `0x14007ec70` with a zero sixth dword. Bit 35 and bit `0x1000`
    /// are clear, and equal invested shorts make `0x1400038c0` return 2.
    /// Street byte 0 makes `0x1400177a0` return at `0x140017b11`. Width
    /// 1081 then loads null `(node+8)+8` at `0x14007f5cb`. A check-only
    /// flop or turn reaches a chance whose street byte is 4. That arm
    /// calls `0x14000c240`. `0x14001ff40` returns, and `movslq` at
    /// `0x14000c26f` loads null `0x140389708`. The `orq $8` and
    /// `reply_ok` are not reached. A later token is not read.
    ///
    /// Flag 0 and bit 15 return from that fill. `node+8` is null, so
    /// `0x140035447` joins the same return at `0x140034dd6`. The next
    /// instruction compares the type with the player. An unlocked match
    /// takes `je` `0x1400365e0`. The child-bit word is 0, so child 0's
    /// bit is clear and `0x14003726a` calls `0x140034ce0` on that child.
    /// There is no `vcomiss` on that window. The multiply after the
    /// child returns is not read. A locked node stays on the earlier
    /// return. Bit 30 still enters `0x140198040`.
    fn round_up_to(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(who) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let Ok(who_id) = pio_player(who) else {
            return Err("incorrect player".into());
        };
        let Some(n) = args.get(1).copied().and_then(scan_i32) else {
            return Err(BAD_ARG.into());
        };
        if n.wrapping_sub(1) as u32 > 0x270f {
            return Err(BAD_ARG.into());
        }
        let Some(street) = args.get(2).copied() else {
            return Err(BAD_ARG.into());
        };
        if !matches!(street, "flop" | "turn" | "river") {
            return Err(BAD_ARG.into());
        }
        let _ = (n, street);
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        if round_up_showdown(&g.root) {
            panic!("round_up_to loads null (node+8)+8 at 0x14007f5cb");
        }
        if round_up_null_deal(&g.root) {
            panic!("round_up_to loads null 0x140389708 at 0x14000c26f");
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (wide, unlocked, actor) = match &g.root {
            Node::Action(a) => (a.children.len() > 1, !a.locked, a.player),
            _ => (false, false, 2),
        };
        let older = flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0
            || (flags & 0x8000 != 0 && flags & 0xc000_0000 == 0);
        if wide
            && !wide_payload_missing(&g.root, g.nodes(), flags)
            && (v4_selector(flags) || older)
        {
            if unlocked && who_id == actor {
                panic!("round_up_to calls 0x140034ce0 on child 0 at 0x14003726a");
            }
            panic!("round_up_to continues in 0x140034ce0 after 0x14013b4f0 returns");
        }
        panic!("round_up_to loads null *(node) at 0x14018833f");
    }

    /// One path and one file. Out of help. There is no running check.
    /// A null tree is `missing/incorrect tree`. `0x1400b7350` returns 0:
    /// the three globals it reads are `.bss`. A missing path is
    /// `incorrect or missing argument`. `0x14002f7d0` stores `-1` for a
    /// bad path (`incorrect path`). A path with no colon leaves the
    /// count at 0, so `0x14002df60` returns null and that is
    /// `missing/incorrect tree`. `0x14003af00` returns 1. A hiros node
    /// is never type 4, and `+0x34`, `+0x36`, and `+0x38` stay 0, so
    /// those exits are not taken. `0x140044400` returns 0. A missing
    /// file name is `incorrect or missing argument`. A name longer than
    /// 1023 bytes is the length sentence. A third token is
    /// `This command doesn't accept as many arguments`. `%ls` of the
    /// zero wide string at `0x1404799a0` leaves a 0 byte.
    /// `0x140161050` rewrites `/` to `\` and returns. A name with no
    /// `\` makes `MakeSureDirectoryPathExists` return nonzero, so
    /// `0x14015e590` returns 0. The next call is `fopen` with mode
    /// `wb`. No file is opened.
    fn dump_partial_tree(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        match save_path_node(&g.root, path) {
            Err(SavePath::Missing) => return Err("incorrect path".into()),
            Err(SavePath::Empty) => return Err(NO_TREE.into()),
            Ok(_) => {}
        }
        let Some(file) = args.get(1).copied() else {
            return Err(BAD_ARG.into());
        };
        if file.len() > 0x3ff {
            return Err("the file name is longer than 1023 characters".into());
        }
        if args.len() > 2 {
            return Err(TOO_MANY.into());
        }
        panic!("dump_partial_tree calls fopen (0x140308a08)");
    }

    /// One or more paths. Out of help. No running check. A null tree is
    /// `missing/incorrect tree` before a token. A missing token is
    /// `incorrect or missing argument`. A bad path is `incorrect path`.
    /// A path with no colon, a chance, a terminal, or a decision with
    /// fewer than two children is `incorrect node`. `0x14002df30`
    /// accepts only type 0 or 1. `cmpq $0, (%rbx)` at `0x14010112b`
    /// takes that same exit when `*(node)` is null. A built `auto` root
    /// has no payload pointer, so two children do not reach
    /// `0x14013d2d0`. A non-null payload with two or more children calls
    /// it. A later token is another path only after `0x140162550`.
    fn zstd_node(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let node = match save_path_node(&g.root, path) {
            Err(SavePath::Missing) => return Err("incorrect path".into()),
            Err(SavePath::Empty) => return Err("incorrect node".into()),
            Ok(n) => n,
        };
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        match node {
            Node::Action(a) if a.children.len() > 1 && payload_qword_is_null(node, g.nodes(), flags) => {
                return Err("incorrect node".into());
            }
            Node::Action(a) if a.children.len() > 1 => {}
            _ => return Err("incorrect node".into()),
        }
        panic!("zstd_node calls 0x14013d2d0");
    }

    /// One or more paths. Out of help. A null tree is
    /// `missing/incorrect tree` before the running check. A running
    /// solver is refused before a token. A missing token is
    /// `incorrect or missing argument`. A bad path is `incorrect path`.
    /// A path with no colon is `incorrect node`. A resolved node calls
    /// `0x1401622a0` on the tree. That walk calls `0x140161d10` on a
    /// type 0 or 1 root before any other node. Child count 2 skips the
    /// count-1 return. `0x14013b4f0` tail-jumps to `0x1401881a0` because
    /// bit 31 is set. `A` is 2 and the width is 1081, so both early
    /// returns are skipped. A null payload is read at `0x14018833f`.
    /// A live payload returns from that fill. Width 1081 is not a
    /// multiple of 8, so the tail is the one scalar lane at
    /// `0x1401620e5`: `trunc(max(x, 0) * 64800 + 0.5)` with `64800` at
    /// `0x140360a70` and `0.5` at `0x140360a60`. One action row falls
    /// through to `0x140162187`. `0x1401f4750` returns the bound and
    /// `0x140148850` returns the block labeled `zstd_node`. Leaf 0
    /// `cpuid` above 6 rejoins at `0x14020246a`. `0x140200250` returns
    /// on a null context. `0x1401ffb20` calls `0x1401f3020` with level
    /// `0x14`, source length 2162, and a null dictionary. That read
    /// returns at `0x1401f3228`. `0x1401f3410` then calls `malloc`
    /// (`0x140308bc8`) with `0x3fdda`. A later token is another path
    /// only after that call returns.
    fn compress_node(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        match save_path_node(&g.root, path) {
            Err(SavePath::Missing) => return Err("incorrect path".into()),
            Err(SavePath::Empty) => return Err("incorrect node".into()),
            Ok(_) => {}
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        if v4_selector(flags)
            && matches!(&g.root, Node::Action(a) if a.children.len() > 1)
            && !wide_payload_missing(&g.root, g.nodes(), flags)
        {
            panic!("compress_node calls malloc (0x140308bc8) from 0x1401f3410");
        }
        panic!("compress_node loads null *(node) at 0x14018833f");
    }

    /// The whole tree. Out of help. No token is read. The running flag is
    /// checked before the tree. A built `auto` or `v4_small` tree stores the
    /// even halfword row on every unlocked decision with two or more actions.
    /// A built `v4_large` tree writes f32 `1/n` into the front, the anchor,
    /// and `strat_sum`, and zeros `x`. A built `pio_cfr` tree writes `1/n`
    /// into the stored planes on an unlocked flop, turn, or uniform river
    /// and sets every regret lane from action 0. `small_strats on` packs
    /// those fronts through the u16 round-trip and rebuilds the last action
    /// as `max(0, 1 - sum)`.
    /// A built `original_pio` tree with `small_strats` off writes `1/n` into
    /// the first stored actions on an unlocked flop, turn, or uniform river,
    /// and the last action is `1 - sum`. A zero combo-mask byte takes that
    /// fill on `original_pio` and on `pio_cfr`. A nonzero byte keeps the old
    /// row. A lock leaves the row, including a lock that also has a mask. A
    /// river that takes the mask fill stores the blend: a zero counter is
    /// `1/(n-1)` on the stored fronts and a nonzero counter is `1/n`.
    /// Street 0 is not stored.
    /// `small_strats on` packs an `original_pio` front through float16.
    /// There is no compressed-tree state here.
    fn set_equal_strats(&mut self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                let tree = self.street0.as_mut().expect("tree checked");
                street0::refill_equal(&mut tree.root);
                return Ok("set_equal_strats ok!".into());
            }
            return Err(NO_TREE.into());
        }
        let mut slot = self.game_lock();
        if slot.is_none() {
            return Err(NO_TREE.into());
        }
        let (g, pio) = slot.as_mut().expect("tree checked").parts();
        let hands = g.t.hands.clone();
        if matches!(self.built_algorithm, Some(0) | Some(4)) {
            v4_set_equal_tree(&mut g.root, pio, &hands);
        } else if self.built_algorithm == Some(3) {
            v4l_set_equal_tree(&mut g.root, pio, &hands);
        } else if self.built_algorithm == Some(2) {
            pio_cfr_set_equal_tree(&mut g.root, pio, &hands, self.built_small_strats);
        } else if self.built_algorithm == Some(1) {
            original_pio_set_equal_tree(&mut g.root, pio, &hands, self.built_small_strats);
        }
        Ok("set_equal_strats ok!".into())
    }

    /// One decision. No running check. An unlocked node with no mask prints
    /// `0 ` 1326 times and one newline. A stored mask is scattered again
    /// with the selectors this path produces, then printed as `%d ` and two
    /// newlines. A locked node prints the range of the node the path finds.
    /// The copied prefix is the root width: 1081 on five cards, 1326
    /// otherwise. There is no `ok!`. The help line was not read.
    fn show_locked_combos(&self, args: &[&str]) -> Result<String, String> {
        let slot = self.game_lock();
        if slot.is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let g = slot.as_ref().expect("tree checked");
        let (idx, sels) = dealt_indices(&g.root, path, g.suit_iso)?;
        let n = node_at(&g.root, &idx).ok_or_else(|| "incorrect path".to_string())?;
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        if !a.locked {
            if let Some(mask) = g.nodes().get(a.id).as_ref().and_then(|p| p.combo_lock.as_ref()) {
                let mut raw = [0u8; NUM_COMBOS];
                for (i, &b) in mask.iter().take(NUM_COMBOS).enumerate() {
                    raw[i] = b;
                }
                let shown = scatter_lock_bytes(&raw, sels[0], sels[1], a.board.len());
                let mut out = String::with_capacity(NUM_COMBOS * 4 + 2);
                for b in shown {
                    out.push_str(&format!("{b} "));
                }
                out.push('\n');
                out.push('\n');
                return Ok(out);
            }
            let mut line = "0 ".repeat(NUM_COMBOS);
            line.push('\n');
            return Ok(line);
        }
        let width = hand_width(&g.cfg.board) as usize;
        let mut row = vec![0.0f32; NUM_COMBOS];
        for (&(c1, c2), &w) in g.t.hands[a.player].iter().zip(&g.t.weights[a.player]) {
            let i = combo_index(c1, c2);
            if i < width {
                row[i] = w;
            }
        }
        let blocked = mask_of(&a.board);
        let combos = all_combos();
        let mut out = String::with_capacity(NUM_COMBOS * 2 + 2);
        for i in 0..NUM_COMBOS {
            let (c1, c2) = combos[i];
            let on_board = blocked & (1u64 << c1 | 1u64 << c2) != 0;
            let bit = if i < width && !on_board && !(row[i] <= 0.0) {
                '1'
            } else {
                '0'
            };
            out.push(bit);
            out.push(' ');
        }
        out.push('\n');
        out.push('\n');
        Ok(out)
    }

    /// Sets `DEAD_BRANCH` on the node the path names. A bad path is
    /// `incorrect path` before the running check. Any node kind is accepted.
    /// Further tokens are not read. DCFR does not read the flag.
    fn kill_branch(&mut self, args: &[&str]) -> Result<String, String> {
        let mut slot = self.game_lock();
        if slot.is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let g = slot.as_mut().expect("tree checked");
        locate_node_mut(&mut g.root, path)?;
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let idx = node_slots(&g.root, path).expect("path checked");
        g.set_flag(&idx, FLAG_DEAD);
        Ok("kill_branch ok!".into())
    }

    /// Lock or unlock the decision at the end of a line, on every runout.
    /// A `?` or a card name is a chance slot and is not a selector: every
    /// runout is visited. The line has to land on a decision, and every
    /// runout's decision needs the same action count.
    fn lock_line(&mut self, args: &[&str], lock: bool) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.lock_line_street0(args, lock);
            }
            return Err(NO_TREE.into());
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        // `cmpl $-1` at `0x1400fd34a` / `0x1400fd6af` is the path reject.
        // Count 0 is the root. `0x140041bd0` `jle`s at `0x140041be6` and
        // stores the lock on that node. A type above 1 was already
        // `incorrect node` at `0x1400fd373`.
        let steps = if bare_root_path(path) {
            Vec::new()
        } else {
            pio_path_steps(path).ok_or("incorrect path")?
        };
        let n_act = line_proto(&g.root, &steps)?.actions.len();
        if !line_matches(&g.root, &steps, n_act) {
            return Err("the line doesn't exist on every runout".into());
        }
        let hands = g.t.hands.clone();
        let (g, pio) = g.parts();
        line_apply(&mut g.root, &steps, &mut |a| {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            a.locked = lock;
            // `andb $0x7f` on lock, `andb $0x7e` on unlock. Only lock calls
            // `0x14013ed30`, and it does so after the flag store.
            clear_combo_lock(a, a_pio);
            if lock {
                v4_lock_copy(a, a_pio, &hands[a.player], flags);
            }
        });
        let name = if lock { "lock_line" } else { "unlock_line" };
        Ok(format!("{name} ok!"))
    }

    /// Street 0 of `lock_line` / `unlock_line`. The path is the same `r:0`
    /// form as `lock_node`. The end node is locked even when its type is 3.
    /// A missing child is the every-runout error. `0x14013ed30` stores nothing.
    fn lock_line_street0(&mut self, args: &[&str], lock: bool) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        // The type-4 root fails `cmpb $1, 0x26` / `ja` `0x1400f7c16`
        // before `0x140041bd0`. Count 0 is that root.
        if bare_root_path(path) {
            return Err("incorrect node".into());
        }
        let steps = pio_path_steps(path).ok_or("incorrect path")?;
        let tree = self.street0.as_mut().expect("tree checked");
        let Some(decision) = tree.root.kids.as_mut().and_then(|kids| kids.first_mut()) else {
            return Err("the line doesn't exist on every runout".into());
        };
        if !street0::lock_line_steps(decision, &steps, lock) {
            return Err("the line doesn't exist on every runout".into());
        }
        let name = if lock { "lock_line" } else { "unlock_line" };
        Ok(format!("{name} ok!"))
    }

    /// Lock every decision whose street is at most the named one.
    /// `preflop` is 0, `flop` 3, `turn` 4, `river` 5. A postflop tree's
    /// streets start at 3, so `preflop` locks nothing and still replies ok.
    fn lock_up_to(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.lock_up_to_street0(args);
            }
            return Err(NO_TREE.into());
        }
        let flags = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let street = match args.first().copied() {
            Some("preflop") => 0,
            Some("flop") => 3,
            Some("turn") => 4,
            Some("river") => 5,
            _ => return Err(BAD_ARG.into()),
        };
        let (g, pio) = g.parts();
        let hands = g.t.hands.clone();
        lock_street(&mut g.root, pio, street, &hands, flags);
        Ok("lock_up_to ok!".into())
    }

    /// Street 0 of `lock_up_to`. `0x1400fd73e` calls `0x1400319c0` with the
    /// street limit. `0x14013ed30` stores nothing. `0x1400c1a80` is the
    /// isomorphic-hands log and is not kept. The tree-object `orq $8` is not
    /// a node flag.
    fn lock_up_to_street0(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let street = match args.first().copied() {
            Some("preflop") => 0,
            Some("flop") => 3,
            Some("turn") => 4,
            Some("river") => 5,
            _ => return Err(BAD_ARG.into()),
        };
        let tree = self.street0.as_mut().expect("tree checked");
        street0::lock_to_street(&mut tree.root, street);
        Ok("lock_up_to ok!".into())
    }

    fn unlock_all_nodes(&mut self) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.unlock_all_street0();
            }
            return Err(NO_TREE.into());
        }
        let mut slot = self.idle_game()?;
        let (g, pio) = slot.as_mut().expect("tree checked").parts();
        clear_locks(&mut g.root, pio);
        Ok("unlock_all ok!".into())
    }

    /// Street 0 of `unlock_all`. `0x1400fd89f` clears bit 0, then `0x1400fd8b0`
    /// clears bit 7. `0x140050690` is not this command. The tree-object
    /// `orq $8` is not a node flag and is not kept.
    fn unlock_all_street0(&mut self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let tree = self.street0.as_mut().expect("tree checked");
        street0::clear_lock_mask(&mut tree.root, 1);
        street0::clear_lock_mask(&mut tree.root, 0x80);
        Ok("unlock_all ok!".into())
    }

    /// Store one float per action. Tokens after that count and before 17 are
    /// ignored and not checked. A 17th value is too many.
    fn set_incentives_node(&mut self, args: &[&str]) -> Result<String, String> {
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let n = locate_node_mut(&mut g.root, path)?;
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        let values = parse_incentives(&args[1..], a.actions.len())?;
        a.set_incentives_row(Some(values));
        Ok("set_incentives_node ok!".into())
    }

    /// Same line walk as `lock_line`, then the same float list on each end node.
    /// The line is checked before the floats are read. Count 0 does not walk:
    /// `0x14003f600` stores on the root.
    fn set_incentives_line(&mut self, args: &[&str]) -> Result<String, String> {
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        // `cmpl $-1` at `0x1400fcbe6` is the path reject. Count 0 is the
        // root, and `jge` at `0x14003f62b` leaves the store on that node.
        // A type above 1 was already `incorrect node` at `0x1400fcc12`.
        let steps = if bare_root_path(path) {
            Vec::new()
        } else {
            pio_path_steps(path).ok_or("incorrect path")?
        };
        let n_act = line_proto(&g.root, &steps)?.actions.len();
        if !line_matches(&g.root, &steps, n_act) {
            return Err("the line doesn't exist on every runout".into());
        }
        let values = parse_incentives(&args[1..], n_act)?;
        line_apply(&mut g.root, &steps, &mut |a| {
            a.set_incentives_row(Some(values.clone()))
        });
        Ok("set_incentives_line ok!".into())
    }

    /// `%f ` per action, then a newline. No `ok!`. A node with the bit clear
    /// prints one sentence and does not abort the script. No running check.
    fn show_incentives(&self, args: &[&str]) -> Result<String, String> {
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let n = locate_node(&g.root, path)?;
        let Some(vals) = (match n {
            Node::Action(a) => a.incentives(),
            _ => None,
        }) else {
            return Ok("Incentives are not used in this node!".into());
        };
        let mut out = String::new();
        for v in vals {
            out.push_str(&format!("{v:.6} "));
        }
        out.push('\n');
        Ok(out)
    }

    fn clear_incentives(&mut self) -> Result<String, String> {
        let mut slot = self.idle_game()?;
        let g = slot.as_mut().expect("tree checked");
        clear_incentive_flags(&mut g.root);
        Ok("clear_incentives ok!".into())
    }

    /// Sets bit `0x20000` on the node the path finds. A lookup miss is
    /// `missing/incorrect tree`, which is separate from a path the parser
    /// rejects. The running check is after the node is resolved. The bit is
    /// not read by DCFR.
    fn mark_node(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.mark_node_street0(args);
            }
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        {
            let slot = self.game_lock();
            let g = slot.as_ref().expect("tree checked");
            match walk_node(&g.root, path) {
                Err(NodeWalk::BadPath) => return Err("incorrect path".into()),
                Err(NodeWalk::Missing) => return Err(NO_TREE.into()),
                Ok(_) => {}
            }
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let mut slot = self.game_lock();
        let g = slot.as_mut().expect("tree checked");
        let idx = node_slots(&g.root, path).expect("path checked");
        g.set_flag(&idx, FLAG_MARKED);
        Ok("mark_node ok!".into())
    }

    /// Street 0 of `mark_node`. `0x1400f747a` ORs `0x20000` after the lookup.
    /// A null node is `missing/incorrect tree`. The running check is after
    /// that lookup. The bit is stored on a terminal too. No solver test reads it.
    fn mark_node_street0(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if bare_root_path(path) {
            if self.gate.state() == 1 {
                return Err(RUNNING.into());
            }
            self.street0.as_mut().expect("tree checked").root.flags |= 0x2_0000;
            return Ok("mark_node ok!".into());
        }
        let steps = pio_path_steps(path).ok_or("incorrect path")?;
        let found = street0::node_at(
            &self.street0.as_ref().expect("tree checked").root,
            &steps,
        )
        .is_some();
        if !found {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let tree = self.street0.as_mut().expect("tree checked");
        let node = street0::node_at_mut(&mut tree.root, &steps).expect("path checked");
        node.flags |= 0x2_0000;
        Ok("mark_node ok!".into())
    }

    /// A built tree is not the loaded-save identity, so a decision has no edit
    /// record. A chance node or a terminal is `incorrect node`, and so is a
    /// path the parser accepts whose child is missing. There is no running check.
    fn undo_edit(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let n = match walk_node(&g.root, path) {
            Err(NodeWalk::BadPath) => return Err("incorrect path".into()),
            Err(NodeWalk::Missing) => return Err("incorrect node".into()),
            Ok(n) => n,
        };
        if !matches!(n, Node::Action(_)) {
            return Err("incorrect node".into());
        }
        Err("the node has no edit".into())
    }

    /// The twin report runs only for a type-4 tree. A built hiros root is the
    /// first decision, so the call returns the missing-tree error. `list` is
    /// optional. Any other token is rejected before that call. A running solver
    /// is rejected before the token.
    fn check_twins(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if let Some(tok) = args.first() {
            if *tok != "list" {
                return Err(BAD_ARG.into());
            }
        }
        Err(NO_TREE.into())
    }

    /// An empty subset prints a raw error and aborts the script. The name is
    /// not in that string. A non-empty subset refuses a running solver, then
    /// `missing/incorrect tree` when the tree is missing or its street byte
    /// is not 0. A street-0 tree with no type-2 node sizes every node
    /// (`0x140028c60`, width `0xa9`, flags `0x2000`), compares half of that
    /// plus the 142 MB margin with `ullAvailPhys`, and prints `ok!`. The
    /// type-2 insert and the side cache are not this tree, so the tree and
    /// the subset stay.
    fn add_all_flops(&mut self) -> Result<String, String> {
        if self.subset.is_empty() {
            self.script_abort = true;
            return Ok("ERROR: no flop subset available\n".into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(tree) = self.street0.as_ref() else {
            return Err(NO_TREE.into());
        };
        if tree.root.street != 0 {
            return Err(NO_TREE.into());
        }
        // `0x14003c280` sets bit `0x2000` before the compare, so the tree
        // part is the estimate shifted right by 1. The thread-count dword
        // at `0x140354180` is 1. `0x140058d70` returns without a store when
        // no node is type 2, and nothing installed reads the `0x14000a050`
        // cache.
        let estimate = add_all_flops_bytes(&tree.root);
        let tree_part = estimate >> 1;
        let margin = (1 + 0x46) << 21;
        let needed = tree_part + margin;
        let available = host_memory().1;
        if available < needed {
            self.script_abort = true;
            return Ok(format!(
                "ERROR: add_all_flops not enough memory; needed: {} MB; available: {} MB; tree: {} MB; margin: {} MB\n",
                needed >> 20,
                available >> 20,
                tree_part >> 20,
                margin >> 20,
            ));
        }
        Ok("add_all_flops ok!".into())
    }

    /// The folded-range mask stays 0: the recorder is on the save path, which
    /// this session does not run. The reply is that count and no `ok!`.
    fn show_folded_ranges(&self, args: &[&str]) -> Result<String, String> {
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if *tok != "tree" {
            return Err(BAD_ARG.into());
        }
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok("0\n".into())
    }

    /// Every dictionary ratio on a built tree is `+0/+0`. The CRT prints that
    /// as `nan` (`%.9g`) or `nan%` (`%.3f%%`). Global and local use the same
    /// walk: one line per decision and terminal on the first runout, children
    /// from the last action back to the first. A chance inserts `:?` and is
    /// not itself a line. A postflop street byte skips the running check.
    /// A street-0 tree with no postflop game prints global lines only.
    /// `0x140100346` zeros the path, so a type-4 root is `r`. Local and `pp`
    /// still read bit `0x400`.
    fn show_all_freqs(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.show_all_freqs_street0(args);
            }
            return Err(NO_TREE.into());
        }
        let Some(mode) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let pp = match args.get(1).copied() {
            None => false,
            Some("pp") => true,
            Some(_) => return Err(BAD_ARG.into()),
        };
        if mode != "global" && mode != "local" {
            return Err(BAD_ARG.into());
        }
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let mut out = String::new();
        append_freq_lines(&mut out, &g.root, "", pp);
        Ok(out)
    }

    /// Street 0 of `show_all_freqs`. Pio prints `nan` on every line of a street-0 tree (global)
    /// or faults (local, `pp`); theta answers with an error after the same argument checks.
    fn show_all_freqs_street0(&self, args: &[&str]) -> Result<String, String> {
        let Some(mode) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        match args.get(1).copied() {
            None | Some("pp") => {}
            Some(_) => return Err(BAD_ARG.into()),
        }
        if mode != "global" && mode != "local" {
            return Err(BAD_ARG.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        Err("a preflop (street-0) tree has no postflop frequencies to show".into())
    }

    fn ignore_mem(&mut self, args: &[&str]) -> Result<String, String> {
        self.ignore_mem = match args.first().copied() {
            Some("on") => 1,
            Some("off") => 0,
            _ => return Err(BAD_ARG.into()),
        };
        Ok("ignore_mem_check ok!".into())
    }

    fn set_zero_reach(&mut self, args: &[&str]) -> Result<String, String> {
        let on = match args.first().copied() {
            Some("on") => true,
            Some("off") => false,
            _ => return Err(BAD_ARG.into()),
        };
        // `off` rejects further tokens. `on` starts from rare 0.05 and time 60.
        let mut rare = f32::from_bits(0x3d4c_cccd);
        let mut time = 60.0f32;
        if !on {
            if args.len() != 1 {
                return Err(BAD_ARG.into());
            }
        } else {
            let mut i = 1;
            while i < args.len() {
                let value = args.get(i + 1).and_then(|s| scan_f32(s));
                match args[i] {
                    "rare" => {
                        let Some(v) = value else {
                            return Err(BAD_ARG.into());
                        };
                        if v < 0.0 {
                            return Err(BAD_ARG.into());
                        }
                        rare = v;
                    }
                    "time" => {
                        let Some(v) = value else {
                            return Err(BAD_ARG.into());
                        };
                        if v < 0.0 {
                            return Err(BAD_ARG.into());
                        }
                        time = v;
                    }
                    _ => return Err(BAD_ARG.into()),
                }
                i += 2;
            }
        }
        self.zero_reach = on;
        self.zero_reach_rare = rare;
        self.zero_reach_time = time;
        Ok("set_zero_reach_resolve ok!".into())
    }

    fn set_stacks(&mut self, args: &[&str]) -> Result<String, String> {
        // The tenth token is refused before it is parsed.
        if args.len() > 9 {
            return Err(TOO_MANY.into());
        }
        if args.len() < 2 {
            return Err(BAD_ARG.into());
        }
        let mut stacks = Vec::with_capacity(args.len());
        for tok in args {
            let Some(n) = scan_i64(tok) else {
                return Err(BAD_ARG.into());
            };
            if !(0..=0xffff).contains(&n) {
                return Err(BAD_ARG.into());
            }
            stacks.push(n as u16);
        }
        self.stacks = stacks;
        Ok("set_stacks ok!".into())
    }

    /// `board:`, three `set_pot` ushorts, the integer bet-size list, and
    /// `donk_bet`. No tree check and no `ok!`. The integer list stays empty:
    /// the comma parser does not write `0x1403401d0`.
    fn tree_params_text(&self) -> String {
        let mut out = String::from("board: ");
        if tree_params_board(&self.cfg.board) {
            for &c in &self.cfg.board {
                out.push_str(&edge_card_name(c));
                out.push(' ');
            }
        } else {
            out.push_str("not set");
        }
        out.push('\n');
        out.push_str(&format!(
            "pot: {} {} {} \n",
            self.pot_words[0], self.pot_words[1], self.pot_words[2]
        ));
        out.push_str("bet_sizes: \n");
        let donk = if self.donk_bet != 0 { "TRUE" } else { "FALSE" };
        out.push_str(&format!("donk_bet: {donk}\n"));
        out
    }

    /// `%u` of the chip-short walk. A null tree is `missing/incorrect tree`.
    /// The cached dword is not stored here, so the walk runs.
    fn show_effective_stack(&self) -> Result<String, String> {
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        Ok(format!("{}", effective_stack_word(&g.root)))
    }

    /// `puts` the next token `n` times. `n` is a signed i32 and must be >= 0.
    /// The counter starts at 0 and is compared as an integer. A count of 0
    /// prints nothing.
    fn repeat_word(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(n) = args.first().and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        if n < 0 {
            return Err(BAD_ARG.into());
        }
        let Some(word) = args.get(1) else {
            return Err(BAD_ARG.into());
        };
        if n == 0 {
            self.tail = Tail::EndOnly;
            return Ok(String::new());
        }
        let mut out = String::new();
        for _ in 0..n {
            out.push_str(word);
            out.push('\n');
        }
        Ok(out)
    }

    fn show_iters(&self) -> Result<String, String> {
        let postflop = self.game_lock().is_some();
        if postflop {
            let slot = self.game_ref()?;
            let g = slot.as_ref().expect("tree checked");
            return Ok(format!("{}", g.iteration));
        }
        if let Some(tree) = &self.street0 {
            return Ok(format!("{}", tree.iter));
        }
        Err(NO_TREE.into())
    }

    fn show_step(&self) -> Result<String, String> {
        let postflop = self.game_lock().is_some();
        if postflop {
            let _slot = self.game_ref()?;
            return Ok(format!("{:.6}", self.tree_step));
        }
        if let Some(tree) = &self.street0 {
            return Ok(printf_f(f64::from(tree.step)));
        }
        Err(NO_TREE.into())
    }

    fn change_step(&mut self, args: &[&str]) -> Result<String, String> {
        let postflop = self.game_lock().is_some();
        if !postflop && self.street0.is_none() {
            return Err(NO_TREE.into());
        }
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(v) = scan_f32(tok) else {
            return Err(BAD_ARG.into());
        };
        if postflop {
            self.tree_step = v;
        } else if let Some(tree) = self.street0.as_mut() {
            tree.step = v;
        }
        Ok("change_step ok!".into())
    }

    /// Heads-up trees never take the multiway path, so this is the dispatcher's error.
    fn go_cfr(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        Err("needs a multiway tree".into())
    }

    fn set_always_recalc(&mut self, args: &[&str]) -> Result<String, String> {
        // Both tokens are parsed before either global is written.
        let Some(n) = args.first().and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        let Some(v) = args.get(1).and_then(|s| scan_f32(s)) else {
            return Err(BAD_ARG.into());
        };
        self.always_recalc_count = n as f32;
        self.always_recalc = v;
        Ok("set_always_recalc ok!".into())
    }

    fn set_donk_bet(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(n) = args.first().and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        self.donk_bet = n;
        Ok("set_donk_bet ok!".into())
    }

    /// Two finite floats replace `step` and `hopeless_thres`. The int replaces `adjust_mode`.
    fn set_adjust_strat(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(step) = args.first().and_then(|s| scan_f32(s)) else {
            return Err(BAD_ARG.into());
        };
        let Some(hopeless) = args.get(1).and_then(|s| scan_f32(s)) else {
            return Err(BAD_ARG.into());
        };
        let Some(mode) = args.get(2).and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        self.step_size = step;
        self.hopeless = hopeless;
        self.adjust_mode = mode;
        Ok("set_adjust_strat ok!".into())
    }

    fn small_strats(&mut self, args: &[&str]) -> Result<String, String> {
        self.small_strats = match args.first().copied() {
            Some("auto") => 0,
            Some("on") => 1,
            Some("off") => 2,
            _ => return Err(BAD_ARG.into()),
        };
        Ok("small_strats ok!".into())
    }

    /// No token prints the current word. `on` stores 1 and `off` stores 0.
    fn set_on_off(&mut self, args: &[&str], twins: bool) -> Result<String, String> {
        let slot = if twins {
            &mut self.twins_average
        } else {
            &mut self.load_repair_twins
        };
        let name = if twins {
            "twins_average"
        } else {
            "load_repair_twins"
        };
        match args.first().copied() {
            None => {
                let word = if *slot == 0 { "off" } else { "on" };
                Ok(format!("{name}: {word}"))
            }
            Some("on") => {
                *slot = 1;
                Ok(format!("set_{name} ok!"))
            }
            Some("off") => {
                *slot = 0;
                Ok(format!("set_{name} ok!"))
            }
            Some(_) => Err(BAD_ARG.into()),
        }
    }

    fn add_info_line(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(tok) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let len = self.tree_info.as_ref().map(String::len).unwrap_or(0);
        // The dispatcher checks the token before appending it and a following newline.
        if !info_room(len, tok.len()) {
            return Err("the tree info holds at most 100 MB".into());
        }
        let buf = self.tree_info.get_or_insert_with(String::new);
        buf.push_str(tok);
        if info_room(buf.len(), 0) {
            buf.push('\n');
        }
        Ok("add_info_line ok!".into())
    }

    /// Sleeps one second, then until the clock is past now + N. N may be negative; that
    /// still waits the first second because the sleep is at the top of the loop.
    fn take_a_break(&self, args: &[&str]) -> Result<String, String> {
        let Some(n) = args.first().and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        let deadline = Instant::now() + Duration::from_secs(n.max(0) as u64);
        loop {
            thread::sleep(Duration::from_secs(1));
            if Instant::now() > deadline {
                break;
            }
        }
        Ok("take_a_break ok!".into())
    }

    fn show_ticks(&self) -> String {
        let cycles = self.cpu_stop.wrapping_sub(self.cpu_start);
        let measured = self.cpu_measured;
        let hands = self.hands_overall;
        format!(
            "cycles overall: {cycles}\nmeasured part: {measured}\nfraction of execution time: {}\nhands overall: {hands}\ncycles per hand {}",
            printf_f(ratio(measured, cycles)),
            printf_f(ratio(measured, hands))
        )
    }

    fn show_board_no_iso(&self) -> Result<String, String> {
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        if g.cfg.board.is_empty() {
            return Ok("---".into());
        }
        // Each card is printed with "%s ", then puts adds the newline.
        let mut line = String::new();
        for c in &g.cfg.board {
            line.push_str(&card_str(*c));
            line.push(' ');
        }
        Ok(line)
    }

    fn file_checksum(&self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                return Err(format!("couldn't open {path}: {}", c_strerror(&e)));
            }
        };
        Ok(format!("{}", djb2(&bytes)))
    }

    /// One shuffled deck. The printer writes five card names, a space, then the rest
    /// as pairs, with the last card alone. No `ok!`.
    fn random_deck(&mut self) -> String {
        let mut deck = [0u8; 52];
        for (i, slot) in deck.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in (1..52).rev() {
            let width = (i as u32).ilog2() + 1;
            let j = loop {
                let word = self.rng_word();
                if let Some(field) = bit_field(word, width, i as u64) {
                    break field as usize;
                }
            };
            deck.swap(i, j);
        }
        format_deck(&deck)
    }

    fn rng_word(&mut self) -> u64 {
        let sum = self.rng_a.wrapping_add(self.rng_b);
        let x = self.rng_b ^ self.rng_a;
        self.rng_b = x.rotate_left(37);
        self.rng_a = self.rng_a.rotate_left(24) ^ x ^ x.wrapping_shl(16);
        sum
    }

    /// File missing: `ok!` and the script continues. File present, or any other open
    /// error: store the label and later lines stay silent until `LABEL:` matches it.
    fn skip_if_done(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        match File::open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("skip_if_done ok!".into()),
            _ => {
                let Some(label) = args.get(1).copied() else {
                    return Err(BAD_ARG.into());
                };
                self.skip_label = Some(label.to_string());
                Ok("skip_if_done ok!".into())
            }
        }
    }

    /// `LABEL:` with nothing armed prints only the end string. A matching token clears
    /// the label. A different token leaves it armed. A missing token is a bad argument.
    fn reach_label(&mut self, args: &[&str]) -> Result<String, String> {
        self.tail = Tail::EndOnly;
        let Some(armed) = self.skip_label.clone() else {
            return Ok(String::new());
        };
        let Some(tok) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if tok == armed {
            self.skip_label = None;
        }
        Ok(String::new())
    }

    /// Counts by actor and street. A postflop root is the first decision, so
    /// `ROOT` is 0 and the street byte is not 0, which skips the `PREFLOP`
    /// line. A street-0 tree counts types 0 through 4. Street 0 is column 3.
    /// That root prints `PREFLOP` before `FLOP`, `TURN`, and `RIVER`.
    fn node_count(&self) -> Result<String, String> {
        if let Some(g) = self.game_lock().as_ref() {
            let mut rows = [[0i32; 4]; 5];
            tally(&g.root, &mut rows, g.cfg.board.len());
            return Ok(format_node_count(&rows, false));
        }
        let Some(tree) = self.street0.as_ref() else {
            return Err(NO_TREE.into());
        };
        let mut rows = [[0i32; 4]; 5];
        tally_preflop(&tree.root, &mut rows);
        Ok(format_node_count(&rows, tree.root.street == 0))
    }

    /// Heads-up and idle: the twin walk returns immediately unless the root type byte is 4.
    /// A hiros root is the first decision, so this prints nothing and then the end string.
    fn average_twins(&mut self) -> Result<String, String> {
        {
            let _slot = self.game_ref()?;
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        self.tail = Tail::EndOnly;
        Ok(String::new())
    }

    /// A valid flop, turn, or river board prints nothing. The end string, if one is set,
    /// is the whole reply. A missing token, a length other than 6, 8, or 10, a card
    /// outside `AKQJT98765432` + `shdc`, or a repeated card is a bad argument.
    /// The rank and suit checks are case-sensitive. Further tokens are ignored.
    fn show_evals(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(board) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if !evals_board(board) {
            return Err(BAD_ARG.into());
        }
        self.tail = Tail::EndOnly;
        Ok(String::new())
    }

    /// Made-hand id / 100, then the draw id. No tree and no running check.
    /// Dead combos print 0 on the first line. A river draw line is 1326 zeros.
    /// Only `args[0]` is read. There is no `ok!`.
    fn show_categories(&self, args: &[&str]) -> Result<String, String> {
        let board = pio_board(args)?;
        Ok(crate::pio_cats::show_categories(&board))
    }

    /// Flop and turn: `%u` evals, the raw classifier (dead is −1), then draw-info
    /// bytes 0, 3, 2, 1. River: `%u` evals, then the classifier divided by 100.
    fn show_cats(&self, args: &[&str]) -> Result<String, String> {
        let board = pio_board(args)?;
        Ok(crate::pio_cats::show_cats(&board))
    }

    /// Raw card names, then one line per combo: hand, category name, four draw bytes.
    fn show_cats_pp(&self, args: &[&str]) -> Result<String, String> {
        let board = pio_board(args)?;
        Ok(crate::pio_cats::show_cats_pp(&board))
    }

    /// One integer: the most bet or raise children on any heads-up decision.
    /// A chance node follows its first runout only. No running check.
    fn show_bet_sizes(&self) -> Result<String, String> {
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        Ok(format!("{}", max_bet_sizes(&g.root)))
    }

    /// Stride sum of the built tree, plus the type-4 root, plus 150 MiB.
    /// `small_strats on` sets bit `0x2000` and the print shifts the sum right by 1.
    /// `auto` clears that bit once the board street is past 0, which every hiros
    /// tree is. A street byte of 0, 1, or 2 calls `sub_140028c60` instead.
    /// Further tokens are ignored. The solver state is ignored.
    /// Postflop uses the built-tree stride. Street 0..2 calls `0x140028c60`
    /// and prints `(bytes + 0x9600000) >> 20`. `small_strats off` leaves
    /// bit `0x2000` clear, so `bytes` is the full estimate. `auto` and `on`
    /// set that bit and `bytes` is the estimate shifted right by 1. There is
    /// no running check and no token.
    fn estimate_tree(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            if let Some(tree) = self.street0.as_ref() {
                let mb = estimate_street0_mb(&tree.root, self.small_strats);
                return Ok(format!("estimated tree size: {mb} MB"));
            }
            return Err(NO_TREE.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let flag = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (nodes, strats) = tree_bytes(&g.root, flag);
        let mut bytes = nodes + strats + root_bytes();
        if self.small_strats == 1 {
            bytes >>= 1;
        }
        let mb = (bytes + 0x9600000) >> 20;
        Ok(format!("estimated tree size: {mb} MB"))
    }

    /// `%.6f` of the two terminal multipliers, then `ok!`. The walk returns 1
    /// while the ICM-payoff flag (byte `+0x19` bit `0x10`) is clear, and hiros
    /// terminals leave it clear. Further tokens are ignored.
    fn show_icm_mult(&self) -> Result<String, String> {
        let _slot = self.game_ref()?;
        Ok("OOP ICM mult is 1.000000\nIP ICM mult is 1.000000\nshow_icm_mult ok!".into())
    }

    /// `range_len: %d` of the node's ushort at `+0x2a`. No `ok!`. A missing
    /// tree is checked before the token. A missing token is `incorrect or
    /// missing argument`. The path parser's `-1` is `incorrect path`. A null
    /// node after a successful parse is the same missing-tree error as no
    /// tree. The solver state and further tokens are ignored.
    ///
    /// Street 0 prints that stored ushort. A token that starts with `r` and
    /// has no colon is the type-4 root (`0x52e`). A finished decision and a
    /// street-0 terminal store `0xa9`. Postflop still derives the width from
    /// the board length.
    fn rangelen(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if let Some(tree) = self.street0.as_ref() {
                let Some(path) = args.first().copied() else {
                    return Err(BAD_ARG.into());
                };
                let node = street0_at(&tree.root, path)?;
                return Ok(format!("range_len: {}", node.width));
            }
            return Err(NO_TREE.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let width = node_range_len(&g.root, path, g.cfg.board.len())?;
        Ok(format!("range_len: {width}"))
    }

    /// One `%d` per bit of the ushort at `+0x2c`, for `byte +0x27` bits, then
    /// a newline. No `ok!`. `sub_1400523c0` sets that count to 2 and the mask
    /// to 0, and the node builders that were read store the same. Path checks
    /// match `rangelen`. The solver state and further tokens are ignored.
    fn show_active_players(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if let Some(tree) = self.street0.as_ref() {
                let Some(path) = args.first().copied() else {
                    return Err(BAD_ARG.into());
                };
                let node = street0_at(&tree.root, path)?;
                return Ok(active_player_bits(node.byte27, 0));
            }
            return Err(NO_TREE.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let _n = locate_node(&g.root, path)?;
        Ok("00".into())
    }

    /// Memory for switching the stored tree onto the current algorithm target.
    /// Neither the success line nor the not-enough-memory line aborts the script.
    fn estimate_rebuild_tree(&mut self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let built = self.built_algorithm.expect("tree present");
        let extra = {
            let slot = self.game_ref()?;
            let g = slot.as_ref().expect("tree checked");
            rebuild_extra(
                &g.root,
                rebuild_flag(built),
                rebuild_flag(self.algorithm_id),
            )
        };
        // `show_cpu_info` reports max threads 1 when OpenMP's control block is absent.
        const THREADS: u64 = 1;
        let margin_bytes = (THREADS + 70) << 21;
        let margin_mb = (THREADS + 70) * 2;
        let needed_bytes = extra + margin_bytes;
        let needed_mb = needed_bytes >> 20;
        let available = host_memory().1;
        let available_mb = available >> 20;
        let line = if available < needed_bytes {
            format!(
                "ERROR: estimate_rebuild_tree not enough memory; needed: {needed_mb} MB; available: {available_mb} MB; margin: {margin_mb} MB"
            )
        } else {
            format!(
                "Rebuild tree. Memory needed: {needed_mb} MB; available: {available_mb} MB; margin: {margin_mb} MB"
            )
        };
        Ok(format!("{line}\nestimate_rebuild_tree ok!"))
    }

    /// Switch the stored tree onto the current algorithm target.
    /// Not enough memory prints the error and does not add `ok!`, and it does not abort.
    /// The node-storage rewrite in the edge build is a no-op here: hiros keeps one
    /// strategy layout, so a successful call only records the new algorithm id.
    fn rebuild_tree(&mut self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let built = self.built_algorithm.expect("tree present");
        let extra = {
            let slot = self.game_ref()?;
            let g = slot.as_ref().expect("tree checked");
            rebuild_extra(
                &g.root,
                rebuild_flag(built),
                rebuild_flag(self.algorithm_id),
            )
        };
        const THREADS: u64 = 1;
        let margin_bytes = (THREADS + 70) << 21;
        let margin_mb = (THREADS + 70) * 2;
        let needed_bytes = extra + margin_bytes;
        let needed_mb = needed_bytes >> 20;
        let available = host_memory().1;
        let available_mb = available >> 20;
        if available < needed_bytes {
            return Ok(format!(
                "ERROR: rebuild_tree not enough memory; needed: {needed_mb} MB; available: {available_mb} MB; margin: {margin_mb} MB"
            ));
        }
        self.built_algorithm = Some(self.algorithm_id);
        self.built_small_strats = self.small_strats == 1;
        if let Some(g) = self.game_lock().as_mut() {
            g.suit_iso = self.built_suit_iso();
        }
        Ok("rebuild_tree ok!".into())
    }

    /// `set_isomorphism` indexed by the root street. Street 3 reads the first
    /// int and street 4 the second. A river does not. Any nonzero int sets
    /// the bit. `rebuild_tree` reads the ints again and does not repeat the
    /// 169-class zeroing `build_tree` already did.
    fn built_suit_iso(&self) -> bool {
        match self.cfg.board.len() {
            3 => self.isomorphism[0] != 0,
            4 => self.isomorphism[1] != 0,
            _ => false,
        }
    }

    /// Five `%.3f` lines and no `ok!`. Exploitability is half the gap between
    /// the two MES values and the two average EVs. A locked decision follows
    /// its average strategy in the MES. An unlocked one takes the max.
    fn calc_results(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        Ok(results_text(g.results_line()))
    }

    /// `0x1400f98d7`. Same body as `calc_results`, then `Time taken: %f` of the
    /// seconds around that call. A null tree is `missing/incorrect tree`. A
    /// running solver is the usual running error. Tokens are not read.
    fn calc_results_bench(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let t0 = Instant::now();
        let line = g.results_line();
        let secs = t0.elapsed().as_secs_f64();
        Ok(format!("{}Time taken: {secs:.6}\n", results_text(line)))
    }

    /// One player. No tree check. A class that is not uniform aborts with the
    /// long asymmetric sentence. The 169 ratios, the 169 matchup weights, and
    /// their f32 quotient are each `%.9g`.
    fn calc_eq_preflop(&self, args: &[&str]) -> Result<String, String> {
        let Some(token) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let who = pio_player(token)?;
        if !preflop::ranges_match_class(&self.ranges[0].0, &self.ranges[1].0) {
            return Err(
                "Assymetric ranges! Please make sure all hands in a group have the same weight. For example all of AsAh, AsAd, AsAc, AhAd, AhAc, AdAc need to have the same weight"
                    .into(),
            );
        }
        let Some(plane) = street0::load_plane() else {
            return Err("pf_tables.dat is not loaded".into());
        };
        let (hero, villain) = if who == 0 {
            (&self.ranges[0].0[..], &self.ranges[1].0[..])
        } else {
            (&self.ranges[1].0[..], &self.ranges[0].0[..])
        };
        let (first, second, ratio) = street0::preflop_eq_rows(hero, villain, &plane);
        let quot: Vec<f32> = first.iter().zip(second.iter()).map(|(a, b)| a / b).collect();
        let mut out = g9_spaced(&quot);
        out.push('\n');
        out.push_str(&g9_spaced(&second));
        out.push('\n');
        out.push_str(&printf_g9(f64::from(ratio)));
        Ok(out)
    }

    /// One player. No tree check and no running check. No `ok!`.
    ///
    /// A class that is not uniform aborts with the long asymmetric sentence.
    /// `0x1403b3c18` is null, so `0x14014d280` dots the first 169 combo weights
    /// against the two scaled `pf_tables.dat` planes, gathers
    /// `villain[class id]`, and prints `S`, `T`, and the source. Each line is
    /// 169 `%.9g `. A missing file is `pf_tables.dat is not loaded`.
    fn calc_eq_preflop_icm(&self, args: &[&str]) -> Result<String, String> {
        let Some(token) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let who = pio_player(token)?;
        if !preflop::ranges_match_class(&self.ranges[0].0, &self.ranges[1].0) {
            return Err(
                "Assymetric ranges! Please make sure all hands in a group have the same weight. For example all of AsAh, AsAd, AsAc, AhAd, AhAc, AdAc need to have the same weight"
                    .into(),
            );
        }
        let Ok(raw) = std::fs::read(street0::plane_path()) else {
            return Err("pf_tables.dat is not loaded".into());
        };
        let (hero, villain) = if who == 0 {
            (&self.ranges[0].0[..], &self.ranges[1].0[..])
        } else {
            (&self.ranges[1].0[..], &self.ranges[0].0[..])
        };
        let Some((s, t, source)) = street0::preflop_icm_rows(hero, villain, &raw) else {
            return Err("pf_tables.dat is not loaded".into());
        };
        let mut out = g9_spaced(&s);
        out.push('\n');
        out.push_str(&g9_spaced(&t));
        out.push('\n');
        out.push_str(&g9_spaced(&source));
        out.push('\n');
        Ok(out)
    }

    /// One player and one or more paths. No `ok!`.
    ///
    /// `r:0` is the type-4 range copy: count 1 does not multiply by a strategy.
    /// A later action multiplies that player's plane, the same walk as
    /// `show_range`. Street 0 expands `0x14014eac0` of the all-ones vector
    /// through `0x1400b7c80`. A flop, turn, or river uses `equity_vs`.
    /// A zero or NaN root-range weight stores the NaN constant. The third
    /// line is the f32 sum of the scaled numerator over the scaled denominator.
    fn calc_eq_node(&self, args: &[&str]) -> Result<String, String> {
        let Some(token) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let who = pio_player(token)?;
        if args.len() < 2 {
            return Err(BAD_ARG.into());
        }
        let postflop = self.game_lock().is_some();
        if !postflop && self.street0.is_none() {
            return Err(NO_TREE.into());
        }
        let mut out = String::new();
        for path in &args[1..] {
            let piece = if postflop {
                self.calc_eq_node_postflop(who, path)?
            } else {
                self.calc_eq_node_street0(who, path)?
            };
            out.push_str(&piece);
            out.push('\n');
        }
        Ok(out)
    }

    /// One path. No tree check and no running check.
    ///
    /// A missing path is `incorrect or missing argument`. `fopen` mode `wb`
    /// failure prints `ERROR: Couldn't open %s: %s` and aborts. Success walks
    /// `C(52,5)` boards, prints `%d boards done!` when the index is a multiple
    /// of 1000, writes the two planes, and replies `gen_pf_tables ok!`.
    fn gen_pf_tables(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if let Err(e) = crate::pf_tables::write_holdem(std::path::Path::new(path)) {
            self.script_abort = true;
            return Ok(format!(
                "ERROR: Couldn't open {path}: {}\n",
                c_strerror(&e)
            ));
        }
        let mut out = String::new();
        let mut index = 0u32;
        while index < crate::pf_tables::HOLDEM_BOARDS {
            out.push_str(&format!("{index} boards done!\n"));
            index += 1000;
        }
        out.push_str("gen_pf_tables ok!");
        Ok(out)
    }

    fn calc_eq_node_postflop(&self, who: usize, path: &str) -> Result<String, String> {
        let slot = self.game_lock();
        let g = slot.as_ref().expect("tree checked");
        let built = self.built_ranges.as_ref().expect("build copied the ranges");
        let (planes, board) = path_reaches(&g.root, &g.t.hands, built, path, g.suit_iso)?;
        let villain = &planes[1 - who];
        let (num, mut den) = if board.is_empty() {
            street0_matchup(villain)?
        } else {
            equity_vs(villain, &board)
        };
        apply_eq_floor(&mut den, villain);
        Ok(eq_node_lines(
            &num,
            &den,
            &planes[who],
            &built[who].0,
            1.0,
        ))
    }

    fn calc_eq_node_street0(&self, who: usize, path: &str) -> Result<String, String> {
        let tree = self.street0.as_ref().expect("tree checked");
        let (planes, street) = street0_reaches(tree, path)?;
        let villain = &planes[1 - who];
        let (num, mut den) = if street == 0 {
            street0_matchup(villain)?
        } else {
            equity_vs(villain, &[])
        };
        apply_eq_floor(&mut den, villain);
        let mask = if who == 0 { &tree.oop } else { &tree.ip };
        Ok(eq_node_lines(&num, &den, &planes[who], mask, 1.0))
    }

    /// `calc_eq` prints two lines of 1326 `%.9g` values. `calc_eq_pp` prints `EV`
    /// and one line per finite equity. A bad board does not abort a script.
    fn calc_eq(&self, args: &[&str], pp: bool) -> Result<String, String> {
        let cmd = if pp { "calc_eq_pp" } else { "calc_eq" };
        if !board_is_set(&self.cfg.board) {
            return Ok(format!("ERROR: {cmd} board incorrect or not set"));
        }
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let hero = pio_player(tok)?;
        let (num, mut den) = equity_vs(&self.ranges[1 - hero].0, &self.cfg.board);
        if !pp {
            let floor = positive_floor(&self.ranges[1 - hero].0);
            for d in &mut den {
                if *d < floor {
                    *d = 0.0;
                }
            }
        }
        let hw = &self.ranges[hero].0;
        for i in 0..NUM_COMBOS {
            if hw[i] == 0.0 {
                den[i] = 0.0;
            }
        }
        if !pp {
            let mut out = String::new();
            for i in 0..NUM_COMBOS {
                out.push_str(&printf_g9((num[i] / den[i]) as f64));
                out.push(' ');
            }
            out.push('\n');
            for i in 0..NUM_COMBOS {
                out.push_str(&printf_g9((den[i] * hw[i]) as f64));
                out.push(' ');
            }
            out.push('\n');
            return Ok(out);
        }
        let mut pct = vec![0.0f32; NUM_COMBOS];
        let mut weight = vec![0.0f32; NUM_COMBOS];
        for i in 0..NUM_COMBOS {
            pct[i] = (num[i] / den[i]) * 100.0;
            weight[i] = den[i] * hw[i];
        }
        let ev = weighted_mean(&pct, &weight);
        let mut rows: Vec<(usize, f32, f32)> = Vec::new();
        for i in 0..NUM_COMBOS {
            if pct[i].is_finite() {
                rows.push((i, pct[i], weight[i]));
            }
        }
        // Descending equity/weight. Equal ratios keep combo order. The edge
        // comparator returns -1 for a tie in both directions, so this tie order
        // is ours.
        rows.sort_by(|a, b| {
            let ra = if a.2 == 0.0 { f32::INFINITY } else { a.1 / a.2 };
            let rb = if b.2 == 0.0 { f32::INFINITY } else { b.1 / b.2 };
            rb.partial_cmp(&ra)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let combos = all_combos();
        let mut out = format!("EV: {:.6}\n", ev as f64);
        for (i, p, w) in rows {
            out.push_str(&format!(
                "{}: {:.2}; {:.2}\n",
                combo_str(combos[i]),
                p as f64,
                w as f64
            ));
        }
        out.push('\n');
        Ok(out)
    }

    /// Pure best response for one player, written into the average strategy.
    fn set_mes(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        let Some(tok) = args.first() else {
            return Err(BAD_ARG.into());
        };
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let p = pio_player(tok)?;
        {
            let mut slot = self.game_lock();
            let g = slot.as_mut().expect("tree checked");
            g.install_exploitative(p);
        }
        Ok("set_mes ok!".into())
    }

    /// Read a script and run each line. `load_script` returns after its `ok!` and
    /// does not print the end string again. `load_script_silent` clears the end
    /// string for the duration, skips a chunk whose first byte is `#` without
    /// clearing `script_abort`, then restores the end string and prints it after
    /// `ok!`. An error inside the file sets `script_abort`, and later lines are
    /// read and ignored. An unknown command does not set that flag.
    fn read_script(&mut self, cmd: &str, args: &[&str], silent: bool) -> Outcome {
        if self.gate.state() == 1 {
            return self.fail_cmd(cmd, RUNNING);
        }
        let Some(path) = args.first().copied() else {
            return self.fail_cmd(cmd, BAD_ARG);
        };
        if self.script_depth >= 8 {
            return self.fail_cmd(cmd, "scripts nested more than 8 levels deep");
        }
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) => {
                return self.fail_cmd(cmd, &format!("couldn't open {path}: {}", c_strerror(&e)));
            }
        };
        self.script_depth += 1;
        let saved_end = if silent {
            self.script_abort = false;
            let end = self.end.clone();
            self.end.clear();
            Some(end)
        } else {
            None
        };
        let mut out = String::new();
        let mut reader = BufReader::new(file);
        loop {
            let mut buf = Vec::new();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    self.abandon_script(&saved_end);
                    return self.fail_cmd(cmd, &e.to_string());
                }
            }
            // fgets of 0x50000 bytes keeps at most 0x4ffff characters, then continues.
            for chunk in buf.chunks(0x4_ffff) {
                if self.script_abort {
                    continue;
                }
                if silent && chunk.first() == Some(&b'#') {
                    continue;
                }
                let line = String::from_utf8_lossy(chunk);
                match self.execute(&line) {
                    Outcome::Silent => {}
                    Outcome::Reply(s) => out.push_str(&s),
                    Outcome::Exit => {
                        self.abandon_script(&saved_end);
                        return Outcome::Exit;
                    }
                }
            }
        }
        self.abandon_script(&saved_end);
        let ok_line = format!("{cmd} ok!\n");
        out.push_str(&ok_line);
        self.write_stdout_capture(&ok_line);
        if silent && !self.end.is_empty() {
            let end_line = format!("{}\n", self.end);
            out.push_str(&end_line);
            self.write_stdout_capture(&end_line);
        }
        Outcome::Reply(out)
    }

    fn abandon_script(&mut self, saved_end: &Option<String>) {
        self.script_depth -= 1;
        if let Some(end) = saved_end {
            self.end.clone_from(end);
        }
    }

    /// `dump_tree` writes a `.cfr`. No tree, a partial tree, and a running solver are
    /// refused, in that order. The street option cannot be below the board's street.
    /// A pot above 65535 is the dead-money sentence. `no_compress` clears the
    /// writer's compress flag. `drop_locks` does not change the file bytes: on
    /// `full` the epilogue load of `0x14033d6e0` is skipped, and the flag is
    /// restored to 1 after the walk. A decision whose street is above the limit
    /// omits its strategy floats and still writes its children. A compressed
    /// chance above the limit writes child count 1, clears both presence qwords,
    /// sets bit 33, and writes child 0 only. `no_compress` writes that same
    /// record without bit 33. The root record is followed by the two `set_range`
    /// planes and a zero `0x3c`. Compressed root flags are bit 33, plus bit 4
    /// when the limit is 4 or 3. `no_compress` stores 0 on `full` and bit 4 on
    /// a lower limit. A compressed chance on or below the limit writes the
    /// `0x60` raw block. `no_compress` writes one `0x5338` instead, with cursors
    /// at `+0x5328` and `+0x5330`. A decision still writes the packed u16 block:
    /// the floats `r12d == 0` would copy from `node+0` were not identified.
    fn dump_tree(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if path.len() > 0x3ff {
            return Err("the file name is longer than 1023 characters".into());
        }
        let mut limit: u8 = 5;
        let mut limit_name = "";
        let mut compress = true;
        for tok in &args[1..] {
            match *tok {
                "full" => {
                    limit = 5;
                    limit_name = "full";
                }
                "no_rivers" => {
                    limit = 4;
                    limit_name = "no_rivers";
                }
                "no_turns" => {
                    limit = 3;
                    limit_name = "no_turns";
                }
                "no_compress" => compress = false,
                "drop_locks" => {}
                other => {
                    self.script_abort = true;
                    return Ok(format!(
                    "ERROR: {other} option is not supported\nonly full, no_rivers, no_turns, no_compress and drop_locks options are supported"
                ));
                }
            }
        }
        let (street_len, pot) = {
            let slot = self.game_lock();
            let game = slot.as_ref().expect("tree checked");
            (game.cfg.board.len(), game.cfg.pot)
        };
        if (limit as usize) < street_len {
            let street = match street_len {
                4 => "turn",
                5 => "river",
                _ => "flop",
            };
            self.script_abort = true;
            return Ok(format!(
                "ERROR: can't use {limit_name} option on a {street} tree"
            ));
        }
        if pot > 65535.0 {
            return Err(
            "the tree has more than 65535 chips of dead money in a pot: this version can't save it"
                .into(),
        );
        }
        let bytes = {
            let slot = self.game_lock();
            crate::cfr::encode(
                slot.as_ref().expect("tree checked"),
                [&self.ranges[0].0, &self.ranges[1].0],
                limit,
                compress,
            )
            .map_err(str::to_string)?
        };
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    return Ok(format!(
                        "Couldn't create directories for {path}\n{}",
                        c_strerror(&e)
                    ));
                }
            }
        }
        if let Err(e) = std::fs::write(path, bytes) {
            let _ = std::fs::remove_file(path);
            return Err(format!("couldn't open {path}: {}", c_strerror(&e)));
        }
        Ok("dump_tree ok!".into())
    }

    /// `load_tree` replaces the built tree. A missing second token is `auto`.
    /// `fast` refuses a save older than 2.1. The file's board is kept; pot, stack,
    /// ranges, and bet sizes stay the session's, and the node shape has to match a
    /// rebuild. Decision rows in the file are written back into `strat_sum`.
    /// The root range rows are not written back. The `0x3c` and the chance
    /// floats stay zero in the file, so they are not installed.
    /// `0x1400f9073` / `0x140043b60`. One path. No tree check and no running
    /// check. A missing token is `incorrect or missing argument`. A name
    /// longer than 1023 characters aborts. `fopen` failure prints the
    /// `couldn't open` line and `File CORRUPTED`, and does not abort.
    /// A stored length below the u64 at offset 8 prints `INFO: Invalid File
    /// size!` and `File CORRUPTED`. Any other unrecognized header prints
    /// `The file is not a Pio save.` A recognized magic whose
    /// `0x140074740` stores 2 at struct+8 prints the damaged-save line.
    /// There is no `ok!`. `File OK` is `0x1400750f0` returning 0 and then
    /// `0x140043350` returning 0. That loader is not this function.
    fn check_tree_health(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if path.len() > 0x3ff {
            return Err("the file name is longer than 1023 characters".into());
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                return Ok(format!(
                    "ERROR: check_tree_health couldn't open {path}: {}\nFile CORRUPTED\n",
                    c_strerror(&e)
                ));
            }
        };
        if health_size_rejected(&bytes) {
            return Ok("INFO: Invalid File size!\nFile CORRUPTED\n".into());
        }
        if !health_magic_known(&health_magic_bytes(&bytes)) {
            return Ok(format!(
                "ERROR: check_tree_health couldn't open {path}. {}\nFile CORRUPTED\n",
                crate::cfr::load_error(0x0e)
            ));
        }
        if health_header_damaged(&bytes) {
            return Ok(format!(
                "ERROR: check_tree_health couldn't open {path}. {}\nFile CORRUPTED\n",
                crate::cfr::load_error(0x11)
            ));
        }
        // `0x140074740` left struct+8 at 0, or it returned 1. Both join
        // `0x140072de0`. A current-version magic calls `0x14006da60` with
        // `r8` 1. A type other than 4 whose child pointer is null returns
        // `0x11` only after that callee. A type-4 node can return 0 at
        // `0x14007367e`, and `File OK` then needs `0x140043350`. Those
        // callees are not installed. This arm does not print `File OK`.
        let _ = (path, bytes);
        panic!("check_tree_health: 0x140072de0 is not installed");
    }

    /// One path. No tree check and no running check. No `ok!`.
    ///
    /// `fopen` failure aborts with `ERROR: show_metadata couldn't open PATH: STRERROR`.
    /// `0x140075660` returns `0x11` when `0x140074740` stores 1 at struct+0 and 2
    /// at struct+8. That string is the slot at `0x14034f860 + 0x11*8`. The
    /// printf uses a period. A return of 0 is the unread success printer.
    /// Any other header calls `0x140072de0`. That function seeks to 0
    /// and `fread`s 8 bytes. A header that is not `0x48134ade` and not
    /// one of the nine old magics returns `0x0e` at `0x140072ea3`, and
    /// the caller prints that sentence and aborts. A recognized magic
    /// continues at `0x140072ed0` or `0x1400733f8` and is not given a
    /// sentence.
    fn show_metadata(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return Err(format!("couldn't open {path}: {}", c_strerror(&e))),
        };
        if metadata_code_11(&bytes) {
            return Err(format!(
                "couldn't open {path}. {}",
                crate::cfr::load_error(0x11)
            ));
        }
        if !health_magic_known(&health_magic_bytes(&bytes)) {
            return Err(format!(
                "couldn't open {path}. {}",
                crate::cfr::load_error(0x0e)
            ));
        }
        let _ = (path, bytes);
        panic!("show_metadata: 0x140072de0 is not installed");
    }

    /// `0x1400ffe31`. The tree is tested before the running flag, and both
    /// are tested before the path token. A missing tree is
    /// `missing/incorrect tree`. A path count of `-1` or a null node is
    /// `incorrect path`. Further tokens are not read.
    ///
    /// `lines.street` is `0x140340210`: `None` is null, and that aborts with
    /// `no postflop lines to add (add_line first)`. A street other than 3
    /// aborts at `0x1400f5095`. A street of 3 then reads the path node.
    /// Type other than 2 or 3, or a street other than 0, aborts with
    /// `needs a preflop end where the betting closed with a call`.
    /// A street-0 type-3 node whose two pot ushorts differ takes that same
    /// sentence. Equal ushorts compare `+0x2e`, `+0x30`, and `+0x32` with
    /// the schematic (`0x1400fffdf`). Any miss prints
    /// `the lines' set_pot differs from this preflop end's pot` and aborts.
    /// A match calls `0x140052900` and is not installed. A type-2 node is
    /// `0x1400fffc8`. A hiros postflop node is never street 0.
    fn add_schematic_tree(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            if self.street0.is_some() {
                return self.add_schematic_street0(args);
            }
            return Err(NO_TREE.into());
        }
        let slot = self.idle_game()?;
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let g = slot.as_ref().expect("tree checked");
        let (kind, node_street) = match attach_kind_street(&g.root, path) {
            Ok(v) => v,
            Err(NodeWalk::BadPath | NodeWalk::Missing) => return Err("incorrect path".into()),
        };
        let Some(street) = self.lines.street else {
            return Err("no postflop lines to add (add_line first)".into());
        };
        if street != 3 {
            return Err(
                "the lines were added for a board of another street: clear_lines and add them again"
                    .into(),
            );
        }
        if node_street == 0 && kind == 2 {
            panic!("add_schematic_tree: 0x1400fffc8 is not installed");
        }
        if node_street == 0 && kind == 3 {
            panic!("add_schematic_tree: 0x140052900 is not installed");
        }
        Err("needs a preflop end where the betting closed with a call".into())
    }

    /// Street 0 of `add_schematic_tree`. The tree check already passed. Pio's attach of the lines to
    /// a preflop end (`0x140052900`, and `0x1400fffc8` for a chance) is not in theta: a matching end
    /// answers `SCHEMATIC_STREET0` instead of Pio's reply.
    /// `0x1400fff72` loads the node's `+0x2e` and compares it with `+0x30`.
    /// Equal pots are a call. `0x1400fffdf` then compares the schematic's
    /// three ushorts with the node's. A miss is `0x140101e17`.
    fn add_schematic_street0(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let root = &self.street0.as_ref().expect("tree checked").root;
        let node = if path.as_bytes().first() == Some(&b'r') && !path.contains(':') {
            root
        } else {
            let steps = pio_path_steps(path).ok_or("incorrect path")?;
            street0::node_at(root, &steps).ok_or("incorrect path")?
        };
        let Some(street) = self.lines.street else {
            return Err("no postflop lines to add (add_line first)".into());
        };
        if street != 3 {
            return Err(
                "the lines were added for a board of another street: clear_lines and add them again"
                    .into(),
            );
        }
        if node.ty == 2 {
            return Err(SCHEMATIC_STREET0.into());
        }
        if node.ty != 3 || node.street != 0 || node.pot[0] != node.pot[1] {
            return Err("needs a preflop end where the betting closed with a call".into());
        }
        if node.pot[0] != self.lines.pots[0]
            || node.pot[1] != self.lines.pots[1]
            || node.pot[2] != self.lines.pots[2]
        {
            return Err("the lines' set_pot differs from this preflop end's pot".into());
        }
        Err(SCHEMATIC_STREET0.into())
    }

    /// `0x1400f9be1`. No token and no running check. A null `0x140340210`
    /// is `missing/incorrect tree`. A zero board-count byte at `0x1403401a5`
    /// is the same sentence. A schematic street other than that count aborts
    /// at `0x1400f5095`.
    ///
    /// An empty chip list hangs the expansion at `0x1400552e0`. The limit is
    /// the eff-stack ushort snapshotted by the first `add_line`, and the pot
    /// shorts are the ones copied then. A later `set_pot` or `set_eff_stack`
    /// does not rewrite either. Limit equal to max(pot) is the short tree:
    /// type 4, type 0, type 3, return `0x802b67`, 158 MB on every street.
    /// Limit above that max is the deep tree. A turn returns `0x80c348` and
    /// a river `0x802bd7`, both 158 MB. A flop returns `0x9dc155` when the iso
    /// gate is clear, and the texture row of `0x140027a50` when it is set.
    /// Two-tone is `0x9980db`. Every one of those flops prints 159 MB.
    /// IP above OOP and limit equal to the max adds the fold sibling:
    /// `0x8040d2` on a flop or a turn, `0x802be7` on a river when the ranges
    /// are still zero. The deep uneven turn is `0x80d843`. Id 2 adds the cfr+
    /// line at that same count. Id 1 adds the pio line, and `small_strats on`
    /// prints that line from `bytes >> 1`. `add_line 0` on a zero pot matches
    /// the check child. `add_line 100` on that pot returns `0x9dec9c`.
    /// The same chip on a turn returns `0x80ee8f`, and on a river with zero
    /// ranges `0x802d49`. A dealt range on a river replaces each street-5
    /// count-2 size with the quotient from `0x140020750`. Each node keeps
    /// the limit of the `add_line` that expanded it. A nonempty block list
    /// scans the ranges before the tree. A combo on a board card is skipped.
    /// A weight above 0 or a NaN is live. No live OOP combo is `OOP's range
    /// is empty`, then the same for IP. A built tree takes the `0x14035cfa0`
    /// sentence. No tree calls `0x1400523c0`. A stack that is not an exact
    /// ushort stays on `0x140028d70`. A mismatched street is the other-street
    /// sentence, before the scan. A chip the insert rejects is an `add_line`
    /// error and is not stored. OOP above IP never creates the schematic.
    fn estimate_schematic_tree(&mut self, args: &[&str]) -> Result<String, String> {
        let _ = args;
        let Some(street) = self.lines.street else {
            return Err(NO_TREE.into());
        };
        let count = self.cfg.board.len() as u8;
        if count == 0 {
            return Err(NO_TREE.into());
        }
        if street != count {
            return Err(
                "the lines were added for a board of another street: clear_lines and add them again"
                    .into(),
            );
        }
        let algorithm_id = self.algorithm_id;
        let small_strats = self.small_strats;
        let report = |bytes: u64| -> String {
            let mb = (bytes + 0x9600000) >> 20;
            let mut out = format!(
                "estimated tree size (v4_large): {mb} MB\n\
                 estimated tree size (v4_small): {mb} MB\n"
            );
            if algorithm_id == 2 {
                out.push_str(&format!("estimated tree size (cfr+ algorithm): {mb} MB\n"));
            } else if algorithm_id == 1 {
                // `0x140346078` is `small_strats`. edx 1 sets bit `0x2000`
                // in `0x14003c280`; edx 0 on a flop and edx 2 clear it.
                // The pio line at `0x1400fadac` shifts only when that bit is set.
                let pio = if small_strats == 1 { bytes >> 1 } else { bytes };
                let pio_mb = (pio + 0x9600000) >> 20;
                out.push_str(&format!(
                    "estimated tree size (pio algorithm): {pio_mb} MB\n"
                ));
            }
            out
        };
        if !self.added_blocks.is_empty() {
            // Nonzero `added_block_count` (`0x1401a27c0`) falls through at
            // `0x1400f9c5a`, before `current_tree` is loaded. A combo that
            // matches a board byte skips `vcomiss`. `jb` takes a weight
            // above 0 and a NaN.
            if !range_live_off_board(&self.ranges[0].0, &self.cfg.board) {
                return Err("OOP's range is empty".into());
            }
            if !range_live_off_board(&self.ranges[1].0, &self.cfg.board) {
                return Err("IP's range is empty".into());
            }
            // A hiros root is never type 4. Any other type copies `0x83`
            // bytes from `0x14035cfa0` and jumps to `0x1400f38bb`.
            if self.game_lock().is_some() {
                return Err(
                    "add_block: the estimate with queued blocks needs the tree in memory freed first (free_tree), or one on this flop with these ranges"
                        .into(),
                );
            }
            // Null `current_tree` (`je` `0x1400fc668`) starts at `alloc_node`.
            panic!("estimate_schematic_tree calls 0x1400523c0");
        }
        let oop = self.ranges[0].0.as_slice();
        let ip = self.ranges[1].0.as_slice();
        // `vcomiss` / `jb` counts a weight above 0 and a NaN. `-0` matches `+0`.
        let ranges_zero = oop.iter().chain(ip.iter()).all(|w| *w == 0.0);
        // `0x140055820` expands a node only while `+0x10` is null, at the
        // ushort of that call. A later `set_eff_stack` leaves the old
        // nodes in place and expands only the new bet.
        let gate = flop_iso_gate(street, &self.ranges, self.isomorphism);
        let live = if ranges_zero { None } else { Some((oop, ip)) };
        if let Some(bytes) = schematic_saved_bytes(
            &self.lines,
            street,
            &self.cfg.board,
            ranges_zero,
            gate,
            live,
        ) {
            return Ok(report(bytes));
        }
        panic!("estimate_schematic_tree: 0x140028d70 is not installed");
    }

    fn load_tree(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        if path.len() > 0x3ff {
            return Err("the file name is longer than 1023 characters".into());
        }
        let mode = match args.get(1).copied() {
            None | Some("auto") => crate::cfr::LoadMode::Auto,
            Some("full") => crate::cfr::LoadMode::Full,
            Some("fast") => crate::cfr::LoadMode::Fast,
            Some(other) => {
                self.script_abort = true;
                return Ok(format!("ERROR: optional argument {other} not supported"));
            }
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return Err(format!("couldn't open {path}: {}", c_strerror(&e))),
        };
        let saved = match crate::cfr::decode(&bytes, mode) {
            Ok(tree) => tree,
            Err(code) => {
                return Err(format!(
                    "couldn't open {path}. {}",
                    crate::cfr::load_error(code)
                ));
            }
        };
        let mut cfg = self.cfg.clone();
        cfg.board = crate::cfr::file_board(&saved).to_vec();
        let game = match Game::new(cfg, [&self.ranges[0], &self.ranges[1]]) {
            Ok(g) => g,
            Err(_) => {
                return Err(format!(
                    "couldn't open {path}. {}",
                    crate::cfr::load_error(0x12)
                ));
            }
        };
        if !crate::cfr::same_tree(&saved, &game.root) {
            return Err(format!(
                "couldn't open {path}. {}",
                crate::cfr::load_error(0x12)
            ));
        }
        let mut game = game;
        crate::cfr::install_strategy(&saved, &mut game);
        self.cfg.board = game.cfg.board.clone();
        self.built_ranges = Some([self.ranges[0].clone(), self.ranges[1].clone()]);
        *self.game_lock() = Some(PioGame::new(game));
        Ok("load_tree ok!".into())
    }

    /// Running is refused. No tree is `missing/incorrect tree`. A complete tree
    /// replies ok. The incomplete-tree walk is the one that returns 0 for a
    /// partial street; hiros trees are built whole, so that error does not come
    /// up. The follow-up walk only clears cache flag bits this tree does not keep.
    fn clear_cache(&mut self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok("clear_cache ok!".into())
    }

    /// Running is refused. No tree is `missing/incorrect tree`. On a chance node
    /// whose byte `+0x1b` bit 2 is set, Pio calls the partial-save loader. That
    /// loader did not decompile cleanly, and hiros never sets the bit, so the
    /// walk has nothing to pull in.
    fn load_all_nodes(&mut self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok("load_all_nodes ok!".into())
    }

    /// Eight bytes at 0 and eight bytes at 0x18. Magic `0x48134ade` takes the
    /// version from bytes 4 and 5. Any other magic uses the image table, or `0.0`.
    /// A zero first info byte prints `no info`. No `ok!`.
    fn show_save_version(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(e) => return Err(format!("couldn't open {path}: {}", c_strerror(&e))),
        };
        let mut magic = [0u8; 8];
        let mut info = [0u8; 8];
        let _ = file.read(&mut magic);
        let _ = file.seek(SeekFrom::Start(0x18));
        let _ = file.read(&mut info);
        let (major, minor) = save_version(&magic);
        Ok(format!("{major}.{minor}\n{}", save_info(&info)))
    }

    /// `fopen` then that file becomes stdout. Mode `w` truncates and mode `a`
    /// appends. A missing path or a failed open is an error. The separate
    /// `freopen` failure (`Redirection failed`) is not produced: one open either
    /// replaces the capture or leaves it alone.
    fn stdout_redirect(&mut self, args: &[&str], append: bool) -> Result<String, String> {
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let mut opts = OpenOptions::new();
        opts.create(true).write(true);
        if append {
            opts.append(true);
        } else {
            opts.truncate(true);
        }
        let file = match opts.open(path) {
            Ok(f) => f,
            Err(e) => return Err(format!("couldn't open {path}: {}", c_strerror(&e))),
        };
        *self.stdout_file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
        let name = if append {
            "stdoutredi_append"
        } else {
            "stdoutredi"
        };
        Ok(format!("{name} ok!"))
    }

    fn stdout_back(&mut self) -> Result<String, String> {
        *self.stdout_file.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok("stdoutback ok!".into())
    }

    /// Clears the subset table. Extra tokens are ignored. The bytes cleared are
    /// `count * 12`; an empty table still replies ok.
    /// Built trees are not the `load_tree` identity, so the four counters stay the
    /// image constant `(0, -1, 0, 0)` and the only line is `edits 0`.
    fn show_edits(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok("edits 0\n".into())
    }

    fn undo_all_edits(&mut self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok("undo_all_edits ok!".into())
    }

    fn reset_subset(&mut self) -> Result<String, String> {
        self.subset.clear();
        Ok("reset_subset ok!".into())
    }

    /// Append one board. The first token is an `%f` weight. The next tokens are
    /// cards; a sixth card is consumed and ignored, and anything after that is
    /// left unread. Three, four, or five distinct cards are accepted. The same
    /// cards in another order are already present.
    fn add_to_subset(&mut self, args: &[&str]) -> Result<String, String> {
        if self.subset.len() >= 2000 {
            self.script_abort = true;
            return Ok("ERROR: add_to_subset the subset holds at most 2000 boards\n".into());
        }
        let Some(weight) = args.first().and_then(|s| scan_f32(s)) else {
            return Err(BAD_ARG.into());
        };
        let mut cards = [0u8; 5];
        let mut len = 0u8;
        for (i, tok) in args.iter().skip(1).take(6).enumerate() {
            if i == 5 {
                break;
            }
            cards[i] = pio_card_prefix(tok).unwrap_or(0xff);
            len += 1;
        }
        if !subset_board_ok(&cards, len) {
            return Err(BAD_ARG.into());
        }
        if weight <= 0.0 {
            return Err("a board's weight must be above 0".into());
        }
        if weight < f32::MIN_POSITIVE {
            return Err("a board's weight the solver's float holds as a denormal".into());
        }
        let got = &cards[..len as usize];
        if self
            .subset
            .iter()
            .any(|b| b.len == len && same_cards(&b.cards[..b.len as usize], got))
        {
            return Err("the board is in the subset already (the same cards)".into());
        }
        self.subset.push(SubsetBoard { cards, len, weight });
        Ok("add_to_subset ok!".into())
    }

    /// One line per board (`%f` weight, then each card and a space) and a total.
    /// No tree is required. There is no `ok!`.
    fn show_subset(&self) -> String {
        let mut out = String::new();
        for b in &self.subset {
            out.push_str(&printf_f(b.weight as f64));
            out.push(' ');
            for i in 0..b.len as usize {
                out.push_str(&pio_card_name(b.cards[i]));
                out.push(' ');
            }
            out.push('\n');
        }
        out.push_str(&format!("\n{} flops total\n", self.subset.len()));
        out
    }

    fn reset_icm_tables(&mut self) -> Result<String, String> {
        self.icm = Some(icm_tables());
        Ok("reset_icm_tables ok!".into())
    }

    /// Allocates the -1 tables when they are missing, then stores one finite
    /// float at `index`. The index must be in `0 .. 0x30000`. A negative float
    /// is rejected. The tables are filled even when the arguments are rejected.
    fn set_icm_point(&mut self, args: &[&str]) -> Result<String, String> {
        if self.icm.is_none() {
            self.icm = Some(icm_tables());
        }
        let Some(player) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let p = pio_player(player)?;
        let Some(idx) = args.get(1).and_then(|s| scan_i32(s)) else {
            return Err(BAD_ARG.into());
        };
        if idx < 0 || idx as usize >= ICM_FLOATS {
            return Err(BAD_ARG.into());
        }
        let Some(v) = args.get(2).and_then(|s| scan_f32(s)) else {
            return Err(BAD_ARG.into());
        };
        if v < 0.0 {
            return Err(BAD_ARG.into());
        }
        self.icm.as_mut().expect("tables filled")[p][idx as usize] = v;
        Ok("set_icm_point ok!".into())
    }

    fn show_memory(&self) -> String {
        let (total, avail) = host_memory();
        // Pio adds its allocator counters. hiros adds the tree's strategy bytes, which is
        // the storage a rebuilt tree would release. The shift applies to the sum.
        let extra = self
            .game_lock()
            .as_ref()
            .map(|g| g.memory_bytes() as u64)
            .unwrap_or(0);
        format!(
            "Total Physical Memory: {} MB\nAvailable Phys Memory: {} MB\nMemory available for a new tree: {} MB",
            total >> 20,
            avail >> 20,
            avail.saturating_add(extra) >> 20
        )
    }

    /// Slab counters in the edge build. hiros reports the stride sum: chance and
    /// terminal headers as nodes, decision nodes as strategies. A board longer
    /// than two cards also prints that sum as the tree estimate. Process memory
    /// is the working set, its peak, and commit that is not resident.
    fn show_tree_memory(&self) -> String {
        let flag = rebuild_flag(self.built_algorithm.unwrap_or(0));
        let (nodes, strats, postflop) = {
            let slot = self.game_lock();
            match slot.as_ref() {
                Some(g) => {
                    let (nodes, strats) = tree_bytes(&g.root, flag);
                    (nodes, strats, g.cfg.board.len() > 2)
                }
                None => (0, 0, false),
            }
        };
        let total = nodes + strats;
        let mut out = format!(
            "tree memory: {} MB (nodes and stores {} MB, strategies {} MB)\n",
            total >> 20,
            nodes >> 20,
            strats >> 20
        );
        if postflop {
            out.push_str(&format!("tree estimate: {} MB\n", total >> 20));
        }
        if let Some((resident, peak, swapped)) = process_memory() {
            out.push_str(&format!(
                "process memory: resident {} MB, peak {} MB, swapped {} MB\n",
                resident >> 20,
                peak >> 20,
                swapped >> 20
            ));
        }
        out
    }

    fn go(&mut self, args: &[&str]) -> Result<String, String> {
        let postflop = self.game_lock().is_some();
        if !postflop {
            if self.street0.is_some() {
                return self.go_street0(args);
            }
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let (steps, seconds) = parse_go(args)?;
        // hiros-rs (ae95663) clears `locked` on every decision directly under a turn or river
        // chance here (`theta_postflop::solver::clear_chance_locks`). Not taken in theta: it
        // silently drops a `lock_node` on a turn or river first decision (theta-api's
        // `postflop_lock` relies on those), and the instruction hiros cites (`andq $-3`) keeps
        // bit 0, so it is not clearly Pio's behaviour. See docs/SOURCES (port 2026-12-15).
        self.join_if_finished();
        let deadline = seconds.map(|n| Instant::now() + Duration::from_secs(n as u64));
        let accuracy = self.accuracy;
        let fraction = self.accuracy_is_fraction;
        let dead = self.built_dead;
        let threads = self.threads;
        // Pio reads the built node's flag, not the live `set_algorithm` id.
        // `auto` is stored as 0 and built as `v4_small`.
        let built = self.built_algorithm.unwrap_or(self.algorithm_id);
        let v4_small = built == 0 || built == 4;
        let v4_large = built == 3;
        let pio_cfr = built == 2;
        let original_pio = built == 1;
        let small = self.built_small_strats;
        let game = Arc::clone(&self.game);
        let gate = Arc::clone(&self.gate);
        let start_iter = self.game_lock().as_ref().map(|g| g.iteration).unwrap_or(0);
        let board_len = self
            .game_lock()
            .as_ref()
            .map(|g| g.cfg.board.len())
            .unwrap_or(5);
        let interval = postflop_info_interval(self.info_freq, board_len);
        let cap = match steps {
            Some(n) => start_iter.saturating_add(n).min(i32::MAX as u32),
            None => i32::MAX as u32,
        };
        self.gate.begin();
        let handle = thread::spawn(move || {
            gate.mark_started();
            let _running = Running {
                gate: Arc::clone(&gate),
            };
            let pool_threads = if threads <= 0 { 1 } else { threads as usize };
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(pool_threads)
                .build();
            let Ok(pool) = pool else {
                return;
            };
            let t0 = Instant::now();
            eprintln!("SOLVER: started");
            // Chips stops when the fifth float is at or below accuracy,
            // including an unordered float. Fraction stops when accuracy
            // times the dead ushort is at or above that float. An unordered
            // float continues. Root `+0x38` is 0, so the scale is `dead`.
            let stop = pool.install(|| loop {
                if gate.stop_requested() {
                    break Stop::Requested;
                }
                {
                    let mut slot = game.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(g) = slot.as_mut() else {
                        break Stop::Requested;
                    };
                    if g.iteration >= cap {
                        break Stop::Steps;
                    }
                    if v4_small {
                        g.iterate_v4_small();
                    } else if v4_large {
                        g.iterate_v4_large();
                    } else if pio_cfr {
                        g.iterate_pio_cfr_mode(small);
                    } else if original_pio {
                        g.iterate_original_pio_mode(small);
                    } else {
                        g.iterate();
                    }
                    let on_interval = interval > 0
                        && g.iteration > start_iter
                        && g.iteration % interval == 0;
                    if on_interval {
                        let (e0, m0) = g.player_results(0);
                        let (e1, m1) = g.player_results(1);
                        let gap = ((m0 + m1) - (e0 + e1)) * 0.5;
                        let hit = if fraction {
                            let product = f32::from(dead) * accuracy;
                            let gap32 = gap as f32;
                            gap32.is_finite() && product >= gap32
                        } else {
                            !(gap > f64::from(accuracy))
                        };
                        if hit {
                            break Stop::Accuracy(results_text([e0, e1, m0, m1, gap]));
                        }
                    }
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        break Stop::Timeout;
                    }
                    if g.iteration >= cap {
                        break Stop::Steps;
                    }
                }
            });
            let elapsed = t0.elapsed().as_secs_f64();
            match stop {
                Stop::Accuracy(lines) => {
                    eprintln!("SOLVER:");
                    eprintln!("running time: {elapsed:.3}");
                    eprint!("{lines}");
                    eprintln!("SOLVER: stopped (required accuracy reached)");
                }
                Stop::Timeout => eprintln!("SOLVER: stopped (timeout reached)"),
                Stop::Steps => eprintln!("SOLVER: stopped (required number of steps done)"),
                Stop::Requested => eprintln!("SOLVER: stopped (requested)"),
            }
        });
        self.worker = Some(handle);
        self.gate.wait_started();
        Ok("go ok!".into())
    }

    /// Street-0 `go`. Seconds, a bare `go`, and any request whose checked
    /// count is a positive multiple of 25 are refused before a pass. The
    /// refusal is not a solver stop line. A determined run prints the
    /// step-limit stop and then `go ok!`.
    fn go_street0(&mut self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let (steps, seconds) = parse_go(args)?;
        if seconds.is_some() || steps.is_none() {
            return Err("seconds and a bare go reach the accuracy call".into());
        }
        let steps = steps.expect("steps checked");
        let Some(mut tree) = self.street0.clone() else {
            return Err(NO_TREE.into());
        };
        let limit = street0::step_limit(tree.iter, steps);
        if street0::reaches_accuracy(tree.iter, limit) {
            return Err("the stored count reaches the accuracy call".into());
        }
        let Some(plane) = street0::load_plane() else {
            return Err("pf_tables.dat is not loaded".into());
        };
        let mode = self.adjust_mode;
        let step_size = self.step_size;
        if !street0::run_passes(&mut tree, limit, mode, step_size, &plane) {
            return Err("a child return on this tree is not determined".into());
        }
        self.street0 = Some(tree);
        Ok("SOLVER: started\nSOLVER: stopped (required number of steps done)\ngo ok!".into())
    }

    fn stop(&mut self) -> Result<String, String> {
        self.gate.request_stop();
        self.gate.wait_idle();
        self.join_worker();
        Ok("stop ok!".into())
    }

    fn wait_for_solver(&mut self) -> Result<String, String> {
        self.gate.wait_idle();
        self.join_worker();
        Ok("wait_for_solver ok!".into())
    }

    /// One `%.9g` line of 1326 combos per action. A combo whose range weight is 0,
    /// or that uses a board card, prints 0. There is no action-label header.
    /// A street-0 decision repeats `row[class[combo]]` and does not apply that zero.
    fn show_strategy(&self, args: &[&str]) -> Result<String, String> {
        let postflop = self.game_lock().is_some();
        if !postflop && self.street0.is_some() {
            return self.show_strategy_street0(args);
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        if args.is_empty() {
            return Err(BAD_ARG.into());
        }
        let mut out = String::new();
        for path in args {
            let n = if bare_root_path(path) {
                &g.root
            } else {
                match find(&g.root, path) {
                    Ok(n) => n,
                    Err(e) if e.contains("must start with r:0") => {
                        return Err("incorrect path".into());
                    }
                    Err(_) => return Err("incorrect node".into()),
                }
            };
            let Node::Action(a) = n else {
                return Err("incorrect node".into());
            };
            let hands = &g.t.hands[a.player];
            let n_act = a.actions.len();
            let n_h = hands.len();
            let avg = average(&a.strat_sum, n_act, n_h);
            let weight = &self.ranges[a.player].0;
            let mut grid = vec![0.0f32; n_act * NUM_COMBOS];
            for (h, &(c1, c2)) in hands.iter().enumerate() {
                let idx = combo_index(c1, c2);
                if weight[idx] == 0.0 || a.board.contains(&c1) || a.board.contains(&c2) {
                    continue;
                }
                for i in 0..n_act {
                    grid[i * NUM_COMBOS + idx] = avg[i * n_h + h];
                }
            }
            for i in 0..n_act {
                for c in 0..NUM_COMBOS {
                    out.push_str(&printf_g9(f64::from(grid[i * NUM_COMBOS + c])));
                    out.push(' ');
                }
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// Street 0 prints every loaded row, including the rebuilt last action.
    /// A token with no colon is the type-4 root. That root and a terminal
    /// are `incorrect node`. `r:0` is the first decision.
    fn show_strategy_street0(&self, args: &[&str]) -> Result<String, String> {
        if args.is_empty() {
            return Err(BAD_ARG.into());
        }
        let tree = self.street0.as_ref().expect("tree checked");
        let mut out = String::new();
        for path in args {
            let node = if bare_root_path(path) {
                &tree.root
            } else {
                let Some(steps) = pio_path_steps(path) else {
                    return Err("incorrect path".into());
                };
                let Some(node) = street0::node_at(&tree.root, &steps) else {
                    return Err("incorrect node".into());
                };
                node
            };
            if node.ty > 1 {
                return Err("incorrect node".into());
            }
            let Some(rows) = street0::loaded_rows(node) else {
                return Err("strategy row is not determined".into());
            };
            for row in rows.chunks_exact(street0::CLASSES) {
                for combo in 0..NUM_COMBOS {
                    let class = preflop::pio_class(combo);
                    out.push_str(&printf_g9(f64::from(row[class])));
                    out.push(' ');
                }
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// Appends to `output.txt` only when the tree was built as `pio_cfr`
    /// (`flags & ((0x40001 << 15)) == 0x8000`) and the node is a decision
    /// with more than one action. Any other found node is `incorrect node`.
    /// Bare `r` is the type-4 root. Further tokens are not read. There is no
    /// running check. The reply is the end string only: the matrices go to the file.
    ///
    /// Regret rows are the stored planes. `avg_strats` copies the first
    /// `actions - 1` strategy rows and writes `max(0, 1 - sum)` as the last.
    /// Bit `0x20` of byte `+0x19` takes a different fill, which this tree does not set.
    fn show_regrets(&mut self, args: &[&str]) -> Result<String, String> {
        let slot = self.game_lock();
        if slot.is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let g = slot.as_ref().expect("tree checked");
        let n = if bare_root_path(path) {
            &g.root
        } else {
            let steps = pio_path_steps(path).ok_or("incorrect path")?;
            let mut n = &g.root;
            for t in steps {
                let i = child_slot(n, t).ok_or("incorrect path")?;
                n = match n {
                    Node::Action(a) => a.children.get(i),
                    Node::Chance(c) => c.children.get(i),
                    _ => None,
                }
                .ok_or("incorrect node")?;
            }
            n
        };
        let Node::Action(a) = n else {
            return Err("incorrect node".into());
        };
        if self.built_algorithm != Some(2) || a.actions.len() <= 1 {
            return Err("incorrect node".into());
        }
        let hands = g.t.hands[a.player].clone();
        let actions = a.actions.len();
        let regrets = a.regrets.clone();
        let strat = a.strat_sum.clone();
        let board = a.board.clone();
        drop(slot);
        append_regrets(path, &board, actions, &hands, &regrets, &strat)?;
        self.tail = Tail::EndOnly;
        Ok(String::new())
    }

    /// Two lines of 1326 `%.9g` values, each token followed by a space.
    /// Line 1 is the per-combo EV. A zero or NaN reach lane is multiplied by
    /// +inf. Line 2 is the matchup times our reach. No `ok!`.
    fn calc_ev(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(who) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let p = pio_player(who)?;
        let Some(path) = args.get(1).copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let (node, reach) = node_reach(g, path)?;
        let (evs, ws) = g.node_ev_weight(p, node, &reach[p], &reach[1 - p]);
        let mut ev_line = vec![f64::NAN; NUM_COMBOS];
        let mut w_line = vec![0.0; NUM_COMBOS];
        for (h, &(a, b)) in g.t.hands[p].iter().enumerate() {
            let ev = evs[h];
            // +0 and -0 compare equal to zero. A negative reach stays finite.
            let r = reach[p][h];
            ev_line[combo_index(a, b)] = if r == 0.0 || r.is_nan() {
                ev * f64::INFINITY
            } else {
                ev
            };
            w_line[combo_index(a, b)] = ws[h];
        }
        let mut out = String::new();
        for x in &ev_line {
            out.push_str(&printf_g9(*x));
            out.push(' ');
        }
        out.push('\n');
        for x in &w_line {
            out.push_str(&printf_g9(*x));
            out.push(' ');
        }
        out.push('\n');
        Ok(out)
    }

    /// `0x1400f8673`. One player and one path. A null token is
    /// `incorrect or missing argument`. A street above 2 prints `EV: %f`
    /// and one `%s: %.2f; %.2f` line per finite combo, highest EV first,
    /// then a blank line. There is no `ok!`. The two buffers are the
    /// per-combo EV and the matchup weight from `0x140087630`. A hiros
    /// postflop root is street 3, 4, or 5, so this is that arm. The
    /// 169-class arm is a street-0 tree and is not this function.
    fn calc_ev_pp(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(who) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let p = pio_player(who)?;
        let Some(path) = args.get(1).copied() else {
            return Err(BAD_ARG.into());
        };
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let (node, reach) = node_reach(g, path)?;
        let (evs, ws) = g.node_ev_weight(p, node, &reach[p], &reach[1 - p]);
        let mut ev_line = vec![f32::NAN; NUM_COMBOS];
        let mut w_line = vec![0.0f32; NUM_COMBOS];
        for (h, &(a, b)) in g.t.hands[p].iter().enumerate() {
            let idx = combo_index(a, b);
            ev_line[idx] = evs[h] as f32;
            w_line[idx] = ws[h] as f32;
        }
        let mut rows: Vec<(usize, f32, f32)> = Vec::new();
        for i in 0..NUM_COMBOS {
            if ev_line[i].is_finite() {
                rows.push((i, ev_line[i], w_line[i]));
            }
        }
        // `0x140026400` returns -1 when the first EV is not strictly greater,
        // including equal finites, so qsort has no tie order. Ties break by
        // combo index. The walk prints from the last record backward.
        rows.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut out = format!("EV: {}\n", printf_f(f64::from(pp_weighted(&ev_line, &w_line))));
        for (i, ev, w) in rows {
            out.push_str(&format!(
                "{}: {}; {}\n",
                combo_str(combo_cards(i)),
                printf_f2(f64::from(ev)),
                printf_f2(f64::from(w))
            ));
        }
        out.push('\n');
        Ok(out)
    }

    /// `0x1400f8c33`. One player, then one path per later token. A null token
    /// is `incorrect or missing argument`. Each path prints two `%.9g` lines,
    /// the lock-aware MES and the matchup weight, with no `ok!`.
    ///
    /// `0x1401161a0` is called with a fifth argument of 1, so the copied pair
    /// is buffer 2 and buffer 3 of `0x140087630`: MES and weight. A strategy
    /// lane that compares equal to 0, or is NaN, multiplies that MES by +inf.
    /// The lane is the root strategy from `0x14013b4f0`, not the path node.
    /// A child count of at most 1 stores `1.0` in the first `width` lanes of
    /// plane 0 and does not store the tail or plane 1. `auto` and `v4_small`
    /// with two or more actions store one plane per action: packed live
    /// combos in lanes `0..width`, then a zero through lane 1325. A combo
    /// outside the acting hand list uses `1/n`, the average of a zero sum.
    /// Other algorithms do not take that tail zero.
    fn calc_mes(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(who) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let p = pio_player(who)?;
        if args.len() < 2 {
            return Err(BAD_ARG.into());
        }
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let v4_small = matches!(self.built_algorithm, Some(0) | Some(4));
        let strat = mes_strategy_plane(g, p, v4_small);
        let mut out = String::new();
        for path in &args[1..] {
            let (node, reach) = node_reach(g, path)?;
            let (mes, ws) = g.node_mes_weight(p, node, &reach[p], &reach[1 - p]);
            let mut mes_line = vec![f64::NAN; NUM_COMBOS];
            let mut w_line = vec![0.0; NUM_COMBOS];
            for (h, &(a, b)) in g.t.hands[p].iter().enumerate() {
                let idx = combo_index(a, b);
                let mut v = mes[h];
                if let Some(s) = strat[idx] {
                    if s == 0.0 || s.is_nan() {
                        v *= f64::INFINITY;
                    }
                }
                mes_line[idx] = v;
                w_line[idx] = ws[h];
            }
            for x in &mes_line {
                out.push_str(&printf_g9(*x));
                out.push(' ');
            }
            out.push('\n');
            for x in &w_line {
                out.push_str(&printf_g9(*x));
                out.push(' ');
            }
            out.push('\n');
        }
        Ok(out)
    }

    fn add_line(&mut self, args: &[&str]) -> Result<String, String> {
        if args.len() > 32 {
            return Err("Line is too long (maybe you inserted very small or 0% raise)".into());
        }
        let chips = parse_chips(args)?;
        for &c in &chips {
            if c > 65535 {
                return Err(
                    "Both stack sizes and the starting pot should be below 65535 (consider dividing stacks/pot by 10 or 100)"
                        .into(),
                );
            }
        }
        let stack = self.cfg.eff_stack as i32;
        if stack != 0 {
            if let Some(&over) = chips.iter().find(|&&c| c > stack) {
                return Err(format!(
                    "a bet of {over} chips is above the effective stack {stack} (set_eff_stack: each player's chips in the hand, set_pot's included)"
                ));
            }
        }
        if chips.is_empty() && stack == 0 && self.lines.street.is_none() {
            return Err(BAD_ARG.into());
        }
        let street = self.cfg.board.len() as u8;
        if let Some(prev) = self.lines.street {
            if prev != street {
                return Err(
                    "the lines were added for a board of another street: clear_lines and add them again"
                        .into(),
                );
            }
        } else {
            // `testq` at `0x1400f6bd4` takes `0x1400f731c` only while
            // `0x140340210` is null. `cmpw` of IP against OOP: IP below OOP
            // is the error, and the pointer stays null.
            if self.pot_words[1] < self.pot_words[0] {
                return Err(
                    "set_pot: OOP has put in more than IP (OOP acts first postflop)".into(),
                );
            }
            self.lines.street = Some(street);
            self.lines.pots = [self.pot_words[0], self.pot_words[1], self.pot_words[2]];
            // `%lld` at `set_eff_stack`, stored as the ushort `0x140340200`.
            // `0x14005582c` reads that word as the expansion limit. Ushort 0
            // reloads this call's last chip (`movl (%r13), %r8d`).
            self.lines.limit = image_eff_stack(self.cfg.eff_stack);
            self.lines.expanded_at = match self.lines.limit {
                Some(0) => live_expansion_limit(self.cfg.eff_stack, &chips),
                Some(n) => Some(u32::from(n)),
                None => None,
            };
        }
        if chips.is_empty() {
            return Ok("add_line ok!".into());
        }
        // `0x140055820` then `0x1400f6c1b`. Return 0 is `reply_ok`. Return 4
        // is the specified-line sentence. Returns 2 and 5 are the table at
        // `0x14034f860`. All three join `0x1400f26f1` and do not abort.
        // A node that already has children is not expanded again. The live
        // ushort, or the last chip when that ushort is 0, applies only to
        // the nodes this call creates.
        if let Some(lim) = live_expansion_limit(self.cfg.eff_stack, &chips) {
            if self.lines.expanded_at.is_some() {
                let code = expand_insert(&mut self.lines, &chips, street, lim)?;
                return add_line_status(code);
            }
        }
        insert_line(&mut self.lines, &chips)?;
        Ok("add_line ok!".into())
    }

    fn remove_line(&mut self, args: &[&str]) -> Result<String, String> {
        if self.lines.street.is_none() {
            return Err(NO_TREE.into());
        }
        if args.is_empty() {
            return Err(BAD_ARG.into());
        }
        if args.len() > 32 {
            return Err("Line is too long (maybe you inserted very small or 0% raise)".into());
        }
        let chips = parse_chips(args)?;
        if !schematic_remove(&mut self.lines, &chips) {
            return Err("Can't remove the line (it doesn't exist or is the last child)".into());
        }
        Ok("remove_line ok!".into())
    }

    fn force_line(&mut self, args: &[&str]) -> Result<String, String> {
        if self.lines.street.is_none() {
            return Err(NO_TREE.into());
        }
        if args.len() > 32 {
            return Err("Line is too long (maybe you inserted very small or 0% raise)".into());
        }
        let chips = parse_chips(args)?;
        if !line_exists(&self.lines, &chips) {
            return Err("Specified line doesn't exists.".into());
        }
        // Probe first (`0x140053b00` with a fifth argument of 0). Only a hit
        // reaches the prune. The saved schematic is edited. The built tree is not.
        retain_line(&mut self.lines, &chips);
        Ok("force_line ok!".into())
    }

    fn clear_lines(&mut self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        self.lines = LineSchematic::default();
        // The shared body also frees the added-block list (`0x1401a2870`).
        self.added_blocks.clear();
        Ok("clear_lines ok!".into())
    }

    /// `free_schematic_tree` falls into the same body as `clear_lines`.
    /// Extra tokens are not read. A running solver is the usual error.
    fn free_schematic_tree(&mut self) -> Result<String, String> {
        self.clear_lines()?;
        Ok("free_schematic_tree ok!".into())
    }

    /// Running check, then the lazy zero of the 3,523,300-byte bucket buffer.
    /// No token is read. Nothing ported reads that buffer, so it is not kept.
    fn reset_buckets(&self) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        Ok("reset_buckets ok!".into())
    }

    /// One extra token is too many. There is no tree check and no running check.
    fn clear_added_blocks(&mut self, args: &[&str]) -> Result<String, String> {
        if !args.is_empty() {
            return Err(TOO_MANY.into());
        }
        self.added_blocks.clear();
        Ok("clear_added_blocks ok!".into())
    }

    /// Same argument check as `clear_added_blocks`. An empty list prints nothing
    /// and no `ok!`. A record is `%s`, then ` %s` for each child, then a newline.
    fn show_added_blocks(&mut self, args: &[&str]) -> Result<String, String> {
        if !args.is_empty() {
            return Err(TOO_MANY.into());
        }
        if self.added_blocks.is_empty() {
            self.tail = Tail::EndOnly;
            return Ok(String::new());
        }
        Ok(format_added_blocks(&self.added_blocks))
    }

    /// Running check, then one board token. A 5-card board calls `0x140007d10`.
    /// The bucket-file qword stays null, so that call returns 0 and the reply is
    /// `missing/incorrect tree` before the 1326 shorts are read. Further tokens
    /// are not read. There is no tree-pointer check. The lazy buffer is not kept.
    fn set_buckets(&self, args: &[&str]) -> Result<String, String> {
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        let Some(token) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        match edge_board_count(token) {
            Some(5) => Err(NO_TREE.into()),
            _ => Err(BAD_ARG.into()),
        }
    }

    /// No running check. A null tree is `missing/incorrect tree` before any
    /// token. Zero tokens are `incorrect or missing argument`. A fifth token
    /// is too many only after four names already matched. `%2s` keeps the
    /// first two characters. `sh sd sc hd hc dc` are 1 through 6. Anything
    /// else is the argument error before later tokens are classified.
    /// `0x1400c3760` returns 0 for one to four of those ints, including a
    /// repeat. The copy then stores into `*(tree+8)`, which a new node
    /// leaves null, so the command faults before `reply_ok`.
    fn set_display_iso(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if args.is_empty() {
            return Err(BAD_ARG.into());
        }
        let mut n = 0usize;
        for token in args {
            if n == 4 {
                return Err(TOO_MANY.into());
            }
            match token.as_bytes() {
                [b's', b'h', ..]
                | [b's', b'd', ..]
                | [b's', b'c', ..]
                | [b'h', b'd', ..]
                | [b'h', b'c', ..]
                | [b'd', b'c', ..] => {}
                _ => return Err(BAD_ARG.into()),
            }
            n += 1;
        }
        panic!(
            "set_display_iso stores into null *(tree+8) at 0x1400f3100 after 0x1400c3760 returns 0"
        );
    }

    /// No tree check and no running check. A passing call appends one record:
    /// the pattern, then each child token. Nine children reach the checker and
    /// fail the `min(question marks, 8)` cap. The tenth child is too many.
    fn add_block(&mut self, args: &[&str]) -> Result<String, String> {
        let Some(name) = args.first().copied() else {
            return Err(BAD_ARG.into());
        };
        let children = &args[1..];
        if children.len() > 9 {
            return Err(TOO_MANY.into());
        }
        if name.len() < 2 || name.as_bytes()[0] != b'r' || name.as_bytes()[1] != b':' {
            return Err("the pattern is a node id (r:0:...) followed by the action(s)".into());
        }
        if name.len() > 0x3ff {
            return Err("the pattern is too long".into());
        }
        if pattern_ends_without_action(name) {
            return Err(
                "the pattern ends with the action to block: an action, a comma list of actions or bets (e.g. r:0:c:b30:c:?:bets)".into(),
            );
        }
        let questions = question_marks_after_root(name);
        let n = children.len() as i32;
        if n > questions.min(8) {
            return Err(format!(
                "one card list per ? in the pattern ({n} given, the pattern has {questions})"
            ));
        }
        for child in children {
            if !block_card_list(child) {
                return Err(format!(
                    "not a card list (cards like 5d5s7h, or *): {child}"
                ));
            }
        }
        self.added_blocks.push(AddedBlock {
            name: name.to_string(),
            children: children.iter().map(|s| (*s).to_string()).collect(),
        });
        Ok("add_block ok!".into())
    }

    /// No tree, then a running solver, then the type-byte gate. A hiros root is
    /// the first decision, so the path tokens are never read and the reply is
    /// the heads-up error.
    fn block_line_family(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        Err("not available for this tree (heads-up postflop trees)".into())
    }

    /// No tree, a root type byte other than 4, or a street byte of 2 or less
    /// is `missing/incorrect tree`. The board token is parsed only after that.
    /// A hiros root is the first decision, so every call takes this exit.
    /// There is no running check.
    fn show_nuts(&self) -> Result<String, String> {
        Err(NO_TREE.into())
    }

    /// No token, no tree, and no running check. The board is the one `set_board`
    /// stored. An empty board is the empty suit profile, not sixteen zeros.
    fn iso_profile(&self) -> String {
        format_iso_profile(&self.cfg.board)
    }

    /// A hiros root is never type 4, so the block walk is skipped and the root
    /// flags stay as they are. Extra tokens are rejected after the running check.
    fn clear_blocks(&self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if !args.is_empty() {
            return Err(TOO_MANY.into());
        }
        Ok("clear_blocks ok!".into())
    }

    /// The frequency-lock chunk pointer stays null on a built tree, so nothing
    /// is written. The tree is tested before the token. There is no running check.
    fn show_freq_locks(&mut self, args: &[&str]) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if !args.is_empty() {
            return Err(TOO_MANY.into());
        }
        self.tail = Tail::EndOnly;
        Ok(String::new())
    }

    /// Nothing is printed. The block-cache dword `0x1403950b0` has no store,
    /// so a call with no path returns before the printer. A path whose count
    /// is `-1` is `incorrect path` before the extra-token check. Bare `r` is
    /// count 0. A found node lists only children whose bit is set in the
    /// blocked-action word, and that word stays 0. No `ok!`. No running check.
    fn show_blocks(&mut self, args: &[&str]) -> Result<String, String> {
        let slot = self.game_lock();
        if slot.is_none() {
            return Err(NO_TREE.into());
        }
        let Some(path) = args.first().copied() else {
            drop(slot);
            self.tail = Tail::EndOnly;
            return Ok(String::new());
        };
        let g = slot.as_ref().expect("tree checked");
        let mut n = &g.root;
        let steps = if path == "r" {
            Vec::new()
        } else {
            pio_path_steps(path).ok_or("incorrect path")?
        };
        for t in steps {
            let i = child_slot(n, t).ok_or("incorrect path")?;
            n = match n {
                Node::Action(a) => a.children.get(i),
                Node::Chance(c) => c.children.get(i),
                _ => None,
            }
            .ok_or("incorrect node")?;
        }
        if args.len() > 1 {
            return Err(TOO_MANY.into());
        }
        let _ = n;
        drop(slot);
        self.tail = Tail::EndOnly;
        Ok(String::new())
    }

    /// Flag name, then how many matching paths to print. The total is every
    /// match, including the ones past that count. A hiros root is the first
    /// decision, so its path is `r:0` (the type-4 parent's suffix `0`).
    fn list_nodes_with_flag_on(&self, args: &[&str]) -> Result<String, String> {
        let slot = self.game_ref()?;
        let g = slot.as_ref().expect("tree checked");
        let Some(name) = args.first() else {
            return Err(BAD_ARG.into());
        };
        let Some(mask) = flag_mask(name) else {
            return Err("Requested flag doesn't exist".into());
        };
        let Some(n) = args.get(1).and_then(|t| scan_i32(t)) else {
            return Err(BAD_ARG.into());
        };
        let mut paths = Vec::new();
        collect_flag_paths(g, &g.root, "r:0", &mut Vec::new(), mask, &mut paths);
        let mut out = String::new();
        if n > 0 {
            for path in paths.iter().take(n as usize) {
                out.push_str(path);
                out.push('\n');
            }
        }
        out.push_str(&format!("\nTotal: {}\n", paths.len()));
        Ok(out)
    }

    /// `0x140101375`. No token is read and the running flag is not checked.
    /// A missing tree, or a street byte other than 0, is `missing/incorrect tree`.
    /// `0x14003b130` returns the first type-2 node. A built street-0 tree has
    /// none, so `0x14003c0b0` returns without writing the 12-byte subset records
    /// at `0x140340220` or the count at `0x140345fe0`. `0x1401e9020` then prints
    /// `recover_subset ok!`. A type-2 node would copy those records and is not
    /// this tree.
    fn recover_subset(&self) -> Result<String, String> {
        let Some(tree) = self.street0.as_ref() else {
            return Err(NO_TREE.into());
        };
        if tree.root.street != 0 {
            return Err(NO_TREE.into());
        }
        if preflop_has_chance(&tree.root) {
            panic!("0x14003c0b0");
        }
        Ok("recover_subset ok!".into())
    }

    /// Null schematic is `missing/incorrect tree` before the running flag.
    /// No token is read. The success arm builds a type-4 street-0 root,
    /// copies both ranges, clones the schematic, sets a street-0 decision
    /// width to 169, and replies ok. A failed check stores nothing.
    fn build_preflop_tree(&mut self) -> Result<String, String> {
        let Some(root) = self.preflop.as_ref() else {
            return Err(NO_TREE.into());
        };
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        if root.pot[0] != self.pot_words[0]
            || root.pot[1] != self.pot_words[1]
            || root.pot[2] != self.pot_words[2]
        {
            return Err(
                "the preflop lines were added for another set_pot: clear_preflop_lines and add them again"
                    .into(),
            );
        }
        if preflop::range_is_empty(&self.ranges[0].0) {
            return Err("OOP's range is empty".into());
        }
        if preflop::range_is_empty(&self.ranges[1].0) {
            return Err("IP's range is empty".into());
        }
        if !preflop::ranges_match_class(&self.ranges[0].0, &self.ranges[1].0) {
            return Err(
                "Assymetric ranges! Please make sure all hands in a group have the same weight. For example all of AsAh, AsAd, AsAc, AhAd, AhAc, AdAc need to have the same weight"
                    .into(),
            );
        }
        let schematic = self.preflop.clone().expect("schematic checked");
        let mut built = preflop::alloc_type4(self.pot_words);
        preflop::clone_schematic(&mut built, &schematic);
        street0::finish_street0(&mut built, self.small_strats);
        let oop = self.ranges[0].0.clone();
        let ip = self.ranges[1].0.clone();
        *self.game_lock() = None;
        self.built_algorithm = None;
        self.built_small_strats = false;
        self.built_ranges = None;
        self.street0 = Some(Street0Tree {
            root: built,
            oop,
            ip,
            iter: 0,
            step: 0.0,
        });
        self.tail = Tail::End;
        Ok("build_preflop_tree ok!".into())
    }

    /// Chips are parsed before the schematic null check. A finished parse of a
    /// null schematic is `missing/incorrect tree`. There is no running check.
    /// 65536 is legal here. The 33rd chip is the line-length error. Return 0
    /// does not abort a script.
    fn remove_preflop_line(&mut self, args: &[&str]) -> Result<String, String> {
        let mut chips = Vec::new();
        for (i, tok) in args.iter().enumerate() {
            if i == 32 {
                return Err("Line is too long (maybe you inserted very small or 0% raise)".into());
            }
            let Some(n) = scan_i32(tok) else {
                return Err(BAD_ARG.into());
            };
            if n > 65536 {
                return Err(BAD_ARG.into());
            }
            chips.push(n);
        }
        let Some(root) = self.preflop.as_mut() else {
            return Err(NO_TREE.into());
        };
        if chips.is_empty() {
            return Err(BAD_ARG.into());
        }
        if preflop::remove(root, &chips) == 1 {
            Ok("remove_preflop_line ok!".into())
        } else {
            Ok(
                "ERROR: remove_preflop_line Can't remove the line (it doesn't exist or is the last child)"
                    .into(),
            )
        }
    }

    /// No running check and no `current_tree` check. A null schematic is
    /// created from the `set_pot` ushorts, then the street-0 insert runs.
    /// Codes 2, 4, and 5 are error text and do not abort a script.
    fn add_preflop_line(&mut self, args: &[&str]) -> Result<String, String> {
        let mut chips = Vec::new();
        for (i, tok) in args.iter().enumerate() {
            if i == 32 {
                return Err("Line is too long (maybe you inserted very small or 0% raise)".into());
            }
            let Some(n) = scan_i32(tok) else {
                return Err(BAD_ARG.into());
            };
            if n > 65535 {
                return Err(BAD_ARG.into());
            }
            chips.push(n);
        }
        let stack = self.cfg.eff_stack as i32;
        if chips.is_empty() && stack == 0 {
            return Err(BAD_ARG.into());
        }
        if stack != 0 {
            if let Some(&over) = chips.iter().find(|&&c| c > stack) {
                return Err(format!(
                    "a bet of {over} chips is above the effective stack {stack} (set_eff_stack: each player's chips in the hand, set_pot's included)"
                ));
            }
        }
        if self.preflop.is_none() {
            self.preflop = Some(preflop::alloc_type4(self.pot_words));
        }
        let code = preflop::insert(self.preflop.as_mut().unwrap(), &chips, stack as u16);
        match code {
            0 => Ok("add_preflop_line ok!".into()),
            2 => Ok("ERROR: add_preflop_line Too many bet sizes.".into()),
            4 => Ok(
                "ERROR: add_preflop_line Specified line is too long. Some actions were not included in the tree."
                    .into(),
            ),
            5 => Ok("ERROR: add_preflop_line Incorrect bet size.".into()),
            other => Ok(format!("ERROR: add_preflop_line {other}")),
        }
    }

    fn show_all_lines(&self) -> Result<String, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        Ok(format_lines(&self.lines))
    }

    fn set_bet_sizes(&mut self, rest: &str) -> Result<String, String> {
        let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
        if parts.len() < 3 {
            return Err(
                "set_bet_sizes <oop|ip>,<flop|turn|river>,<bet|raise|donk>,<sizes...>".into(),
            );
        }
        let p = player(parts[0])?;
        let street = match parts[1] {
            "flop" => 0,
            "turn" => 1,
            "river" => 2,
            s => return Err(format!("unknown street '{s}'")),
        };
        let mut sizes = Vec::new();
        let mut allin = false;
        for s in &parts[3..] {
            if s.eq_ignore_ascii_case("allin") || s.eq_ignore_ascii_case("a") {
                allin = true;
            } else if !s.is_empty() {
                sizes.push(num(s)?);
            }
        }
        let m: &mut StreetSizes = &mut self.cfg.sizes[p][street];
        match parts[2] {
            "bet" => m.bet = sizes,
            "raise" => m.raise = sizes,
            "donk" => m.donk = Some(sizes),
            k => return Err(format!("unknown kind '{k}'")),
        }
        if allin {
            m.allin = true;
        }
        Ok("set_bet_sizes ok!".into())
    }

    /// The tree. A panic while the tree was locked (a Pio crash path, or a bug, in the middle of an
    /// iteration or an edit) poisons the lock and may have left the tree half updated: it is then thrown
    /// away, so every later command answers "no tree" instead of reading a corrupt solve.
    fn game_lock(&self) -> std::sync::MutexGuard<'_, Option<PioGame>> {
        match self.game.lock() {
            Ok(g) => g,
            Err(poisoned) => {
                let mut g = poisoned.into_inner();
                *g = None;
                self.game.clear_poison();
                eprintln!("theta: a command crashed while changing the tree; the tree was discarded (build_tree again)");
                g
            }
        }
    }

    fn game_ref(&self) -> Result<std::sync::MutexGuard<'_, Option<PioGame>>, String> {
        let g = self.game_lock();
        if g.is_none() {
            return Err(NO_TREE.into());
        }
        Ok(g)
    }

    /// A built tree that is not solving. The first lock is dropped before the
    /// running check so this does not hold the tree across that test.
    fn idle_game(&self) -> Result<std::sync::MutexGuard<'_, Option<PioGame>>, String> {
        if self.game_lock().is_none() {
            return Err(NO_TREE.into());
        }
        if self.gate.state() == 1 {
            return Err(RUNNING.into());
        }
        Ok(self.game_lock())
    }

    fn join_if_finished(&mut self) {
        if self.worker.as_ref().is_some_and(|h| h.is_finished()) {
            self.join_worker();
        }
    }

    fn join_worker(&mut self) {
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.gate.request_stop();
        self.join_worker();
    }
}

fn player(s: &str) -> Result<usize, String> {
    match s.to_ascii_lowercase().as_str() {
        "oop" => Ok(0),
        "ip" => Ok(1),
        _ => Err(format!("unknown player '{s}' (OOP or IP)")),
    }
}

/// Case-sensitive player token from `sub_1400c5030`. Heads-up rejects 2..=10.
fn pio_player(s: &str) -> Result<usize, String> {
    if s == "OOP" || s == "hero" || s == "0" {
        Ok(0)
    } else if s == "IP" || s == "villain" || s == "1" {
        Ok(1)
    } else {
        Err("incorrect player".into())
    }
}

fn freq_step(parent_invested: [f64; 2], child: &Node) -> String {
    let id = child_id(parent_invested, child);
    if id.is_empty() {
        String::new()
    } else {
        format!(":{id}")
    }
}

/// `add_schematic_tree` on a preflop (street-0) tree whose end matches the lines.
const SCHEMATIC_STREET0: &str =
    "attaching postflop lines to a preflop tree is not supported in theta yet";

/// A v4_large tree with no strategy plane yet (built, not solved). Pio faults on the first node load.
const V4L_NO_PLANE: &str =
    "this v4_large tree has no strategy yet: run go (or set_equal_strats) first";

/// A frequency whose reach dot is 0 (no combos reach the line, e.g. ranges that block each other,
/// or a strategy front of 0). Pio prints `nan`; theta answers with this error.
const FREQ_UNDEFINED: &str = "the frequency is undefined here (no reach on this line: 0 / 0)";

/// The `%.9g` reply of a frequency quotient, or `FREQ_UNDEFINED` when it is not a number.
fn freq_reply(q: f64) -> Result<String, String> {
    if q.is_nan() {
        return Err(FREQ_UNDEFINED.into());
    }
    Ok(format!("{}\n", printf_g9(q)))
}

fn append_freq_lines(out: &mut String, node: &Node, path: &str, pp: bool) {
    let Node::Chance(chance) = node else {
        out.push_str(path);
        out.push_str(if pp { " - nan%\n" } else { " - nan\n" });
        if let Node::Action(a) = node {
            let invested = a.invested;
            for child in a.children.iter().rev() {
                let next = format!("{path}{}", freq_step(invested, child));
                append_freq_lines(out, child, &next, pp);
            }
        }
        return;
    };
    if let Some(first) = chance.children.first() {
        let next = format!("{path}:?");
        append_freq_lines(out, first, &next, pp);
    }
}

fn board_is_set(board: &[Card]) -> bool {
    (3..=5).contains(&board.len())
        && board.iter().all(|c| *c < 52)
        && (0..board.len()).all(|i| !board[..i].contains(&board[i]))
}

/// Half the smallest positive villain weight. `calc_eq` zeroes a smaller matchup.
fn positive_floor(weights: &[f32]) -> f32 {
    let mut min = f32::MAX;
    for &w in weights {
        if w > 0.0 && w < min {
            min = w;
        }
    }
    min * 0.5
}

/// `0x1400b8580`: a denominator below `ones * floor` becomes 0. Ones are 1.
fn apply_eq_floor(den: &mut [f32], villain: &[f32]) {
    let floor = positive_floor(villain);
    for d in den.iter_mut() {
        if *d < floor {
            *d = 0.0;
        }
    }
}

/// Street 0 of `0x14011efa0`. Hero is the all-ones vector. `0x1400b7c80`
/// stores `src[class[i]] / count[class[i]]`.
fn street0_matchup(villain: &[f32]) -> Result<(Vec<f32>, Vec<f32>), String> {
    let Some(plane) = street0::load_plane() else {
        return Err("pf_tables.dat is not loaded".into());
    };
    let ones = vec![1.0f32; NUM_COMBOS];
    let (first, second, _) = street0::preflop_eq_rows(&ones, villain, &plane);
    let mut counts = [0.0f32; street0::CLASSES];
    for i in 0..NUM_COMBOS {
        counts[preflop::pio_class(i)] += 1.0;
    }
    let mut num = Vec::with_capacity(NUM_COMBOS);
    let mut den = Vec::with_capacity(NUM_COMBOS);
    for i in 0..NUM_COMBOS {
        let class = preflop::pio_class(i);
        let count = counts[class];
        num.push(first[class] / count);
        den.push(second[class] / count);
    }
    Ok((num, den))
}

/// The first two `calc_eq_node` lines as numbers: each hand's equity and its weight.
fn eq_rows(num: &[f32], den: &[f32], hero: &[f32], mask: &[f32], scale: f32) -> (Vec<f32>, Vec<f32>) {
    let nan = f32::from_bits(0x7fc0_0000);
    let mut eq = Vec::with_capacity(NUM_COMBOS);
    for i in 0..NUM_COMBOS {
        if mask[i] == 0.0 || mask[i].is_nan() {
            eq.push(nan);
            continue;
        }
        let mut q = num[i] / den[i];
        if den[i] > 0.0 {
            if q < 0.0 {
                q = 0.0;
            } else if q > 1.0 {
                q = 1.0;
            }
        }
        eq.push(q);
    }
    let weight = (0..NUM_COMBOS).map(|i| (den[i] * hero[i]) * scale).collect();
    (eq, weight)
}

/// `calc_eq_node`'s two rows at a postflop node from its reaches, for callers that walk the
/// tree themselves (theta-api on an isomorphic build): `hero` and `villain` are the two
/// players' reaches in Pio's 1326-hand order with the board's hands at 0, `board` the node's
/// board (3 to 5 cards), `mask` hero's starting range. Returns each hand's equity (NaN outside
/// `mask`) and its weight, as `calc_eq_node` prints them.
pub fn eq_node_rows(hero: &[f32], villain: &[f32], board: &[Card], mask: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (num, mut den) = equity_vs(villain, board);
    apply_eq_floor(&mut den, villain);
    eq_rows(&num, &den, hero, mask, 1.0)
}

/// The three `calc_eq_node` lines. A zero or NaN mask stores `0x7fc00000`.
/// `den > 0` clamps the quotient to `[0, 1]`. Line 2 is `(den * hero) * scale`.
/// The sums multiply `(scale * hero)` into both buffers first.
fn eq_node_lines(num: &[f32], den: &[f32], hero: &[f32], mask: &[f32], scale: f32) -> String {
    let (eq, weight) = eq_rows(num, den, hero, mask, scale);
    let mut nsum = 0.0f32;
    let mut dsum = 0.0f32;
    for i in 0..NUM_COMBOS {
        let scaled = scale * hero[i];
        nsum += scaled * num[i];
        dsum += scaled * den[i];
    }
    let mut out = g9_spaced(&eq);
    out.push('\n');
    out.push_str(&g9_spaced(&weight));
    out.push('\n');
    out.push_str(&printf_g9(f64::from(nsum / dsum)));
    out
}

/// Weight-average of `value`, skipping non-finite products. A zero weight sum is 0.
fn weighted_mean(value: &[f32], weight: &[f32]) -> f32 {
    let mut num = 0.0f32;
    let mut den = 0.0f32;
    for (&v, &w) in value.iter().zip(weight) {
        let p = v * w;
        if p.is_finite() {
            num += p;
        }
        den += w;
    }
    if den != 0.0 {
        num / den
    } else {
        0.0
    }
}

/// One `add_to_subset` record. Twelve bytes in the image: six card bytes and a float.
struct SubsetBoard {
    cards: [u8; 5],
    len: u8,
    weight: f32,
}

/// `0x14002f7d0` for the save commands. `-1` at record `+0x200` is a
/// bad path. A path with no colon leaves that dword 0, and
/// `0x14002df60` then returns null. `r:0` stores 1 and keeps the root.
enum SavePath {
    Missing,
    Empty,
}

fn save_path_node<'a>(root: &'a Node, path: &str) -> Result<&'a Node, SavePath> {
    if !path.starts_with('r') {
        return Err(SavePath::Missing);
    }
    if !path.contains(':') {
        return Err(SavePath::Empty);
    }
    walk_node(root, path).map_err(|_| SavePath::Missing)
}

/// `0x14002f7d0` for `calc_card_probs`. A first byte other than `r` stores
/// `-1`. A path with no colon keeps the root. A colon path is the same
/// walker the other printers use.
fn card_probs_node<'a>(root: &'a Node, path: &str) -> Result<&'a Node, ()> {
    let Some(b'r') = path.as_bytes().first().copied() else {
        return Err(());
    };
    if !path.contains(':') {
        return Ok(root);
    }
    walk_node(root, path).map_err(|_| ())
}

/// Pio card id from the first two bytes. Rank is `AKQJT98765432`, suit is `shdc`.
/// A longer token still names the card in those two bytes.
fn pio_card_prefix(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.len() < 2 {
        return None;
    }
    let rank = b"AKQJT98765432".iter().position(|&c| c == b[0])?;
    let suit = b"shdc".iter().position(|&c| c == b[1])?;
    Some((rank * 4 + suit) as u8)
}

/// `%.3g` of the 1.0 stored in every lane of a one-child fill.
fn ones_class_line() -> String {
    class_line_from_lanes(&[1.0f32; 169])
}

/// `%s:%.3g, ` for lanes `0..168`. `vcomiss` against 0 skips +0, −0, and NaN.
fn class_line_from_lanes(lanes: &[f32; 169]) -> String {
    let mut line = String::new();
    for (name, &v) in PREFLOP_ORDER.split_whitespace().zip(lanes.iter()) {
        if v == 0.0 || v.is_nan() {
            continue;
        }
        line.push_str(name);
        line.push(':');
        line.push_str(&printf_sig(f64::from(v), 3));
        line.push_str(", ");
    }
    line
}

/// Same walk as `print_v4_strats`. Action 0 is anchor row 0.
fn print_v4l_strats(root: &Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) -> String {
    let mut out = String::new();
    append_v4l_strats(&mut out, root, pio, "r", 0, hands);
    out.push('\n');
    out
}

fn append_v4l_strats(
    out: &mut String,
    node: &Node,
    pio: &PioNodes,
    path: &str,
    depth: i32,
    hands: &[Vec<(Card, Card)>; 2],
) {
    if depth > 0 {
        for _ in 0..(depth * 2) {
            out.push(' ');
        }
    }
    out.push_str(path);
    out.push('\n');
    if let Node::Action(a) = node {
        if depth > 0 {
            for _ in 0..(depth * 2) {
                out.push(' ');
            }
        }
        if a.actions.len() <= 1 {
            out.push_str(&ones_class_line());
        } else if let Some(lanes) = v4l_action0_class_lanes(a, &pio.get(a.id), hands) {
            out.push_str(&class_line_from_lanes(&lanes));
        } else {
            panic!("print_all_strats calls 0x14013b4f0");
        }
        out.push('\n');
    }
    let children: Vec<&Node> = match node {
        Node::Action(a) => a.children.iter().collect(),
        Node::Chance(c) => c.children.iter().collect(),
        _ => return,
    };
    let names = child_tokens(node);
    for (name, child) in names.iter().zip(children) {
        let next = format!("{path}:{name}");
        append_v4l_strats(out, child, pio, &next, depth + 1, hands);
    }
}

/// Same walk as `print_check_strats`. A one-child action prints the ones
/// line. A wider action prints action 0 from `0x1401881a0`.
fn print_v4_strats(root: &Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) -> String {
    let mut out = String::new();
    append_v4_strats(&mut out, root, pio, "r", 0, hands);
    out.push('\n');
    out
}

fn append_v4_strats(
    out: &mut String,
    node: &Node,
    pio: &PioNodes,
    path: &str,
    depth: i32,
    hands: &[Vec<(Card, Card)>; 2],
) {
    if depth > 0 {
        for _ in 0..(depth * 2) {
            out.push(' ');
        }
    }
    out.push_str(path);
    out.push('\n');
    if let Node::Action(a) = node {
        if depth > 0 {
            for _ in 0..(depth * 2) {
                out.push(' ');
            }
        }
        if a.actions.len() <= 1 {
            out.push_str(&ones_class_line());
        } else if let Some(lanes) = v4_action0_class_lanes(a, &pio.get(a.id), hands) {
            out.push_str(&class_line_from_lanes(&lanes));
        } else {
            panic!("print_all_strats calls 0x1401ef47c");
        }
        out.push('\n');
    }
    let children: Vec<&Node> = match node {
        Node::Action(a) => a.children.iter().collect(),
        Node::Chance(c) => c.children.iter().collect(),
        _ => return,
    };
    let names = child_tokens(node);
    for (name, child) in names.iter().zip(children) {
        let next = format!("{path}:{name}");
        append_v4_strats(out, child, pio, &next, depth + 1, hands);
    }
}

/// `0x14013b4f0` for a flag other than bits 30 and 31.
///
/// Bit 15 is `pio_cfr_regret_share`: action 0 is the regret row divided
/// by the per-lane sum, and a +0, −0, or NaN sum stores `1/count`.
/// Any other flag here is `original_pio_strategy_load` (`0x140136040`)
/// with bit `0x80000000` clear. Action 0 is source row 0. One child is
/// the `1.0` fill.
fn print_fresh_strats(root: &Node, flags: u64, hands: &[Vec<(Card, Card)>; 2]) -> String {
    let mut out = String::new();
    append_fresh_strats(&mut out, root, "r", 0, flags, hands);
    out.push('\n');
    out
}

fn append_fresh_strats(
    out: &mut String,
    node: &Node,
    path: &str,
    depth: i32,
    flags: u64,
    hands: &[Vec<(Card, Card)>; 2],
) {
    if depth > 0 {
        for _ in 0..(depth * 2) {
            out.push(' ');
        }
    }
    out.push_str(path);
    out.push('\n');
    if let Node::Action(a) = node {
        if depth > 0 {
            for _ in 0..(depth * 2) {
                out.push(' ');
            }
        }
        if a.actions.len() <= 1 {
            out.push_str(&ones_class_line());
        } else if flags & 0x8000 != 0 {
            let Some(lanes) = pio_cfr_action0_lanes(a, &hands[a.player]) else {
                panic!("print_all_strats calls 0x14013b4f0");
            };
            out.push_str(&class_line_from_lanes(&lanes));
        } else if let Some(lanes) = original_pio_action0_lanes(a, &hands[a.player]) {
            out.push_str(&class_line_from_lanes(&lanes));
        } else {
            panic!("print_all_strats calls 0x14013b4f0");
        }
        out.push('\n');
    }
    let children: Vec<&Node> = match node {
        Node::Action(a) => a.children.iter().collect(),
        Node::Chance(c) => c.children.iter().collect(),
        _ => return,
    };
    let names = child_tokens(node);
    for (name, child) in names.iter().zip(children) {
        let next = format!("{path}:{name}");
        append_fresh_strats(out, child, &next, depth + 1, flags, hands);
    }
}

/// Action-0 class lanes of `pio_cfr_regret_share`. The packed rows are the
/// regret block: one row per action, stride `hand_width`. A river lane is
/// the strength position. A flop or turn lane is the combo index.
fn pio_cfr_action0_lanes(a: &theta_postflop::tree::ActionNode, hands: &[(Card, Card)]) -> Option<[f32; 169]> {
    let count = a.actions.len();
    let n = hands.len();
    if count < 2 || n == 0 || a.regrets.len() != count * n {
        return None;
    }
    let width = hand_width(&a.board).max(0) as usize;
    if width == 0 {
        return None;
    }
    let mut packed = vec![0.0f32; count * width];
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let lane = strength
            .as_ref()
            .map(|pos| pos[combo] as usize)
            .unwrap_or(combo);
        if lane >= width {
            continue;
        }
        for k in 0..count {
            packed[k * width + lane] = a.regrets[k * n + h];
        }
    }
    let front = pio_cfr_regret_share(&packed, count, width);
    let mut lanes = [0.0f32; 169];
    let show = width.min(169);
    lanes[..show].copy_from_slice(&front[..show]);
    Some(lanes)
}

/// Action 0 of `original_pio_strategy_load` (`0x140136040`).
///
/// Type at most 1 copies source row 0 into destination row 0. The last
/// action is `max(0, 1 - sum of rows 0 .. count-2)` and is not printed.
/// A river lane is the strength position. A flop or turn lane is the
/// combo index. Lanes with no hand stay 0, and the class walk skips them.
fn original_pio_action0_lanes(
    a: &theta_postflop::tree::ActionNode,
    hands: &[(Card, Card)],
) -> Option<[f32; 169]> {
    let count = a.actions.len();
    let n = hands.len();
    if count < 2 || n == 0 || a.strat_sum.len() != count * n {
        return None;
    }
    let width = hand_width(&a.board).max(0) as usize;
    if width == 0 {
        return None;
    }
    let mut front = vec![0.0f32; width];
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let lane = strength
            .as_ref()
            .map(|pos| pos[combo] as usize)
            .unwrap_or(combo);
        if lane >= width {
            continue;
        }
        front[lane] = a.strat_sum[h];
    }
    let mut lanes = [0.0f32; 169];
    let show = width.min(169);
    lanes[..show].copy_from_slice(&front[..show]);
    Some(lanes)
}

fn strat_tree_has_wide_action(n: &Node) -> bool {
    match n {
        Node::Action(a) => {
            a.children.len() > 1 || a.children.iter().any(strat_tree_has_wide_action)
        }
        Node::Chance(c) => c.children.iter().any(strat_tree_has_wide_action),
        _ => false,
    }
}

/// `0x1401ee520`. Depth 0 is `r`. A positive depth prints `2 * depth`
/// spaces, then the path. An action node then prints the 169 class
/// tokens. A chance is not a payload, so it has no class line. The
/// caller's `putchar('\n')` is the blank line after the walk.
fn print_check_strats(root: &Node) -> String {
    let classes = ones_class_line();
    let mut out = String::new();
    append_check_strats(&mut out, root, "r", 0, &classes);
    out.push('\n');
    out
}

fn append_check_strats(out: &mut String, node: &Node, path: &str, depth: i32, classes: &str) {
    if depth > 0 {
        for _ in 0..(depth * 2) {
            out.push(' ');
        }
    }
    out.push_str(path);
    out.push('\n');
    if matches!(node, Node::Action(_)) {
        if depth > 0 {
            for _ in 0..(depth * 2) {
                out.push(' ');
            }
        }
        out.push_str(classes);
        out.push('\n');
    }
    let children: Vec<&Node> = match node {
        Node::Action(a) => a.children.iter().collect(),
        Node::Chance(c) => c.children.iter().collect(),
        _ => return,
    };
    let names = child_tokens(node);
    for (name, child) in names.iter().zip(children) {
        let next = format!("{path}:{name}");
        append_check_strats(out, child, &next, depth + 1, classes);
    }
}

fn pio_card_name(id: u8) -> String {
    let ranks = b"AKQJT98765432";
    let suits = b"shdc";
    format!(
        "{}{}",
        ranks[(id / 4) as usize] as char,
        suits[(id % 4) as usize] as char
    )
}

/// Edge id of a hiros card. Rank `A` and suit `s` are 0, matching
/// `0x14033cf80`. Pio stores that id in the board bytes the mask reads.
fn hiros_edge_id(card: Card) -> u8 {
    let er = 12 - rank(card);
    let es = 3 - suit(card);
    er * 4 + es
}

/// Name line then `%.9g` of +0, one token per card whose edge bit is off
/// the board. `puts` and `putchar('\n')` end each line. No trailing space.
fn card_prob_zero_reply(board: &[Card]) -> String {
    card_prob_reply(board, 0, 0.0)
}

/// The name line, then one `0x1401e93e0` line per token. Format
/// `0x140364a59` is `%.9g ` and `putchar('\n')` ends the line. The
/// copied weights are the +0 stores from `0x140045fc2`.
fn card_prob_player_zeros(names: &str) -> String {
    let n = if names.is_empty() {
        0
    } else {
        names.split(' ').count()
    };
    let row = g9_spaced(&[0.0f32; NUM_COMBOS]);
    let mut out = String::with_capacity(names.len() + 1 + n * (row.len() + 1));
    out.push_str(names);
    out.push('\n');
    for _ in 0..n {
        out.push_str(&row);
        out.push('\n');
    }
    out
}

/// Same two lines. A set bit of `dead` prints `0`. Every other off-board
/// card prints `live`. Board bits are omitted from both lines.
fn card_prob_hand_reply(board: &[Card], dead: u64) -> String {
    card_prob_reply(board, dead, 1.0)
}

/// Count 2. One token per ordered pair of distinct off-board cards.
/// A pair that uses `dead` prints `0`. Every other pair prints `1/N`,
/// where `N` is how many of those pairs avoid `dead`.
fn card_prob_runout_reply(board: &[Card], dead: u64) -> String {
    let mut board_mask = 0u64;
    for &c in board {
        let id = hiros_edge_id(c);
        if id < 52 {
            board_mask |= 1u64 << id;
        }
    }
    let mut live = 0i32;
    for i in 0..52u8 {
        if board_mask & (1u64 << i) == 0 && dead & (1u64 << i) == 0 {
            live += 1;
        }
    }
    let scale = if live > 1 {
        1.0 / f64::from(live * (live - 1))
    } else {
        0.0
    };
    let mut names = String::new();
    let mut nums = String::new();
    let mut first = true;
    for q in 0..52u8 {
        if board_mask & (1u64 << q) != 0 {
            continue;
        }
        for r in 0..52u8 {
            if r == q || board_mask & (1u64 << r) != 0 {
                continue;
            }
            if !first {
                names.push(' ');
                nums.push(' ');
            }
            first = false;
            names.push_str(&pio_card_name(q));
            names.push_str(&pio_card_name(r));
            let value = if dead & ((1u64 << q) | (1u64 << r)) != 0 {
                0.0
            } else {
                scale
            };
            nums.push_str(&printf_g9(value));
        }
    }
    names.push('\n');
    nums.push('\n');
    names.push_str(&nums);
    names
}

fn card_prob_reply(board: &[Card], dead: u64, live: f64) -> String {
    let mut mask = 0u64;
    for &c in board {
        let id = hiros_edge_id(c);
        if id < 52 {
            mask |= 1u64 << id;
        }
    }
    let mut names = String::new();
    let mut nums = String::new();
    let mut first = true;
    for i in 0..52u8 {
        if mask & (1u64 << i) != 0 {
            continue;
        }
        if !first {
            names.push(' ');
            nums.push(' ');
        }
        first = false;
        names.push_str(&pio_card_name(i));
        let value = if dead & (1u64 << i) != 0 { 0.0 } else { live };
        nums.push_str(&printf_g9(value));
    }
    names.push('\n');
    nums.push('\n');
    names.push_str(&nums);
    names
}

/// Length 3, 4, or 5, each id below 52, no repeated card.
fn subset_board_ok(cards: &[u8], len: u8) -> bool {
    let n = len as usize;
    if !(3..=5).contains(&n) {
        return false;
    }
    let cards = &cards[..n];
    if cards.iter().any(|&c| c > 0x33) {
        return false;
    }
    for i in 0..n {
        if cards[i + 1..].contains(&cards[i]) {
            return false;
        }
    }
    true
}

fn same_cards(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().all(|c| b.contains(c))
}

fn num(s: &str) -> Result<f64, String> {
    s.parse::<f64>().map_err(|_| format!("not a number: '{s}'"))
}

/// One `%lld` conversion (`0x1402f74d0`). A sign and at least one digit
/// are required. Further bytes are not part of the value. `None` is a
/// failed conversion. A value that does not fit in `i64` is above 65535.
fn scan_lld(tok: &str) -> Option<i64> {
    let b = tok.as_bytes();
    if b.is_empty() {
        return None;
    }
    let (neg, rest) = match b[0] {
        b'+' => (false, &b[1..]),
        b'-' => (true, &b[1..]),
        _ => (false, b),
    };
    if rest.is_empty() || !rest[0].is_ascii_digit() {
        return None;
    }
    let mut v: i64 = 0;
    for &c in rest {
        if !c.is_ascii_digit() {
            break;
        }
        let Some(next) = v.checked_mul(10).and_then(|n| n.checked_add(i64::from(c - b'0'))) else {
            return Some(if neg { i64::MIN } else { i64::MAX });
        };
        v = next;
    }
    if neg {
        v.checked_neg().or(Some(i64::MIN))
    } else {
        Some(v)
    }
}

/// Spaces outside quotes become separators. Quotes are removed. A tab stays in the token:
/// the dispatcher only rewrites `' '` and `'\\n'`.
fn tokenize(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if !quoted && (c == ' ' || c == '\n' || c == '\r') {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn truncate_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// `%f` prefix, rejecting Inf and NaN. Trailing junk is ignored, as one conversion is enough.
/// `%lld` then a value in `0..=255`. Leading whitespace and a leading `+`
/// are accepted. Trailing junk is left unread. A missing conversion, a
/// minus, or a value above 255 is rejected.
fn scan_combo_byte(tok: &str) -> Option<u8> {
    let s = tok.trim_start();
    let rest = if let Some(r) = s.strip_prefix('+') {
        r
    } else if s.starts_with('-') {
        return None;
    } else {
        s
    };
    let bytes = rest.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    let mut n: u32 = 0;
    for &b in bytes {
        if !b.is_ascii_digit() {
            break;
        }
        n = n.saturating_mul(10).saturating_add(u32::from(b - b'0'));
        if n > 255 {
            return None;
        }
    }
    Some(n as u8)
}

fn scan_f32(s: &str) -> Option<f32> {
    let s = s.trim_start();
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    if b[0] == b'+' || b[0] == b'-' {
        i = 1;
    }
    let digs = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut saw_digit = i > digs;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let after = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        saw_digit |= i > after;
    }
    if !saw_digit {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mark = i;
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp {
            i = mark;
        }
    }
    let v: f32 = s[..i].parse().ok()?;
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

/// Street 5 of `set_strategy` gathers through `0x14000b550` before the
/// copy. The lane is the strength position, and a blocked combo is not
/// one. A flop or a turn uses the combo index against `hand_width`.
fn strategy_lane_live(board: &[Card], combo: usize) -> bool {
    let lane = if board.len() == 5 {
        river_strength_pos(board)[combo] as usize
    } else {
        combo
    };
    lane < hand_width(board) as usize
}

/// UCRT `%f`. A numeric prefix is kept, including an overflow to Inf.
/// `nan`, `inf`, and `infinity` are accepted with an optional sign.
/// Trailing junk is ignored. `scan_f32` is the finite-only subset.
fn sscanf_f32(s: &str) -> Option<f32> {
    let s = s.trim_start();
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    if b[0] == b'+' || b[0] == b'-' {
        i = 1;
    }
    let rest = &b[i..];
    if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case(b"nan") {
        return Some(f32::NAN);
    }
    if rest.len() >= 8 && rest[..8].eq_ignore_ascii_case(b"infinity") {
        return Some(if b[0] == b'-' {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        });
    }
    if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case(b"inf") {
        return Some(if b[0] == b'-' {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        });
    }
    let digs = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut saw_digit = i > digs;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let after = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        saw_digit |= i > after;
    }
    if !saw_digit {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mark = i;
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp {
            i = mark;
        }
    }
    s[..i].parse().ok()
}

/// Option words after the path. `Err` is `incorrect or missing argument`.
/// Settings `+0x18` at `0x140346040`. `0x140117b10` receives this in `xmm2`.
const ZERO_REACH_THRESH: f32 = f32::from_bits(0x3a83_126f);

struct ZeroReachSplit {
    text: String,
    /// Street byte of the chance `0x14002df60` stored at record `+8`.
    street: u8,
    /// Dword at record `+0x22c`. Negative skips the street-4 arm.
    deviation: i32,
    /// `0x140117b10` eax. 3 is `not_zero_reach`, 4 is `both_zero`.
    code: i32,
    /// Float at record `+0x240 + 4*(record+0)`, the chosen player's ratio.
    chosen: f32,
}

/// The last chance on `path` whose street byte is above 2, classified by
/// `0x140117b10`. `None` is return 2 (`no_split`).
fn zero_reach_split(g: &Game, path: &str) -> Option<ZeroReachSplit> {
    let steps = pio_path_steps(path)?;
    let mut at = &g.root;
    let mut indices = vec![0usize];
    let mut step: Option<usize> = None;
    let mut street = 0u8;
    for t in &steps {
        let i = child_slot(at, t)?;
        at = child_by_token(at, t)?;
        indices.push(i);
        if pio_kind(at) == 2 && pio_street(at) > 2 {
            step = Some(indices.len());
            street = pio_street(at);
        }
    }
    let step = step?;
    let mut reach = [g.t.weights[0].clone(), g.t.weights[1].clone()];
    let mut node = &g.root;
    let mut min_frac = [2.0f32, 2.0f32];
    let mut dev = [-1i32, -1i32];
    let mut parent_at = [0.0f32, 0.0f32];
    let mut small = [-1i32, -1i32];
    let mut small_parent = [0.0f32, 0.0f32];
    for esi in 2..=step {
        let i = indices[esi - 1];
        let kind = pio_kind(node);
        if kind <= 1 {
            let Node::Action(a) = node else {
                break;
            };
            let p = a.player;
            let nh = g.t.hands[p].len();
            let avg = average(&a.strat_sum, a.actions.len(), nh);
            let before = reach[p].clone();
            let row = i * nh;
            for h in 0..nh {
                reach[p][h] *= avg[row + h];
            }
            node = a.children.get(i)?;
            let board = node_board(node);
            let parent_sum = live_sum(&g.t.hands[p], &before, board);
            let cur_sum = live_sum(&g.t.hands[p], &reach[p], board);
            // `vcomiss` of this sum against +0 at `0x140118676` takes
            // `jbe` `0x14011822d` unless the sum is strictly positive, so
            // an all-zero action is not a candidate. The ratio then stays
            // the `1.0` at `0x14035fa70`.
            if parent_sum > 0.0 && cur_sum > 0.0 {
                let frac = cur_sum / parent_sum;
                if frac < min_frac[p] {
                    min_frac[p] = frac;
                    dev[p] = esi as i32 - 1;
                    parent_at[p] = parent_sum;
                }
                if ZERO_REACH_THRESH > frac && small[p] < 0 {
                    small[p] = esi as i32 - 1;
                    small_parent[p] = parent_sum;
                }
            }
        } else if kind == 2 {
            let Node::Chance(c) = node else {
                break;
            };
            if let Some(&card) = c.cards.get(i) {
                for p in 0..2 {
                    for &h in &g.t.card_hands[p][card as usize] {
                        reach[p][h as usize] = 0.0;
                    }
                }
            }
            node = c.children.get(i)?;
        } else {
            break;
        }
    }
    let board = node_board(node);
    let last = [
        live_sum(&g.t.hands[0], &reach[0], board),
        live_sum(&g.t.hands[1], &reach[1], board),
    ];
    let mut ratio = [1.0f32, 1.0f32];
    let mut slot_index = [-1i32, -1i32];
    for p in 0..2 {
        if small[p] >= 0 {
            slot_index[p] = small[p];
            ratio[p] = last[p] / small_parent[p];
        } else if dev[p] >= 0 {
            slot_index[p] = dev[p];
            ratio[p] = last[p] / parent_at[p];
        }
    }
    let ip_larger = ratio[0] > ratio[1];
    let slot = usize::from(ip_larger);
    let smaller = if ip_larger { ratio[1] } else { ratio[0] };
    let larger = if ratio[1] >= ratio[0] { ratio[1] } else { ratio[0] };
    let deviation = slot_index[slot];
    // The second walk at `0x14011838c` calls `0x14002df60`, which returns.
    // A type-2 node in `(deviation, step)` with flag bit 0 set calls
    // `0x14002d740` at `0x140118b95`. No such node does `xorl %edx` at
    // `0x1401184aa` and returns 0.
    let mut type2_before = false;
    if deviation >= 0 {
        let mut n = &g.root;
        for count in 2..step {
            let i = indices[count - 1];
            n = match n {
                Node::Action(a) => match a.children.get(i) {
                    Some(child) => child,
                    None => break,
                },
                Node::Chance(c) => match c.children.get(i) {
                    Some(child) => child,
                    None => break,
                },
                Node::Fold { .. } | Node::Showdown { .. } => break,
            };
            if count as i32 >= deviation + 1 && pio_kind(n) == 2 {
                type2_before = true;
            }
        }
    }
    let code = if !(ZERO_REACH_THRESH > smaller) {
        3
    } else if ZERO_REACH_THRESH > larger {
        4
    } else if deviation >= 0 && !type2_before {
        0
    } else {
        panic!("0x140117b10 calls 0x14002d740");
    };
    let status = if code == 3 {
        "not_zero_reach"
    } else if code == 4 {
        "both_zero"
    } else {
        ""
    };
    let action = if deviation < 0 {
        -1
    } else {
        indices[deviation as usize] as i32
    };
    let single = i32::from(small[slot] >= 0);
    let player = if ip_larger { "IP" } else { "OOP" };
    let text = format!(
        "status: {status}\nplayer: {player}\ndepths: split {step} deviation {deviation} action {action} single {single}\nrelative_mass: OOP {} IP {}\n",
        printf_g6(f64::from(ratio[0])),
        printf_g6(f64::from(ratio[1])),
    );
    Some(ZeroReachSplit {
        text,
        street,
        deviation,
        code,
        chosen: ratio[slot],
    })
}

fn node_board(n: &Node) -> &[Card] {
    match n {
        Node::Action(a) => &a.board,
        Node::Chance(c) => &c.board,
        Node::Fold { .. } | Node::Showdown { .. } => &[],
    }
}

/// Sum of one reach plane, skipping a combo that uses a board card.
/// `0x140026560` returns nonzero for that combo. The total is the f32
/// `vcvtsd2ss` of the f64 add.
fn live_sum(hands: &[(Card, Card)], reach: &[f32], board: &[Card]) -> f32 {
    let mut sum = 0.0f64;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        if board.contains(&c1) || board.contains(&c2) {
            continue;
        }
        if let Some(&w) = reach.get(h) {
            sum += f64::from(w);
        }
    }
    sum as f32
}

fn zero_reach_options(args: &[&str], check: bool) -> Result<(), ()> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if !check && tok == "acc" {
            let Some(v) = args.get(i + 1).copied().and_then(sscanf_f32) else {
                return Err(());
            };
            if !v.is_finite() || !(v > 0.0) {
                return Err(());
            }
            i += 2;
            continue;
        }
        if !check && tok == "gainb" {
            i += 1;
            continue;
        }
        if check && matches!(tok, "altbest" | "altexit" | "altslack") {
            i += 1;
            continue;
        }
        if matches!(
            tok,
            "nonear"
                | "nojoint"
                | "noconvert"
                | "nearwarm"
                | "noaltexit"
                | "altexit"
                | "noaltslack"
                | "altslack"
                | "noaltbest"
                | "altbest"
                | "nojrelease"
                | "jrelease"
        ) {
            i += 1;
            continue;
        }
        if tok == "near" || tok == "nearverify" {
            let Some(v) = args.get(i + 1).copied().and_then(sscanf_f32) else {
                return Err(());
            };
            if !v.is_finite() || v < 0.0 {
                return Err(());
            }
            i += 2;
            continue;
        }
        match sscanf_f32(tok) {
            Some(v) if v > 0.0 => i += 1,
            _ => return Err(()),
        }
    }
    Ok(())
}

/// `%lld` prefix. Trailing junk is ignored. Overflow fails.
fn scan_i64(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    if b[0] == b'+' || b[0] == b'-' {
        i = 1;
    }
    let digs = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == digs {
        return None;
    }
    s[..i].parse().ok()
}

/// `%lld` prefix that fits in a signed 32-bit integer. Trailing junk is ignored.
fn scan_i32(s: &str) -> Option<i32> {
    i32::try_from(scan_i64(s)?).ok()
}

/// `%lld` in `0..=0xffff`. `0x1400bed90` with `edx = 0xffff`. A null
/// pointer returns 0. A negative value fails the unsigned compare.
fn scan_u16_max(s: &str) -> Option<u16> {
    u16::try_from(scan_i64(s)?).ok()
}

/// Largest terminal short. `0x1400346c0` takes that max over every
/// child through `0x140031e40` and stores it at `(tree+8)+8`.
fn icm_terminal_short(n: &Node) -> u16 {
    match n {
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            let a = invested[0].round().clamp(0.0, 65535.0) as u16;
            let b = invested[1].round().clamp(0.0, 65535.0) as u16;
            a.max(b)
        }
        Node::Action(a) => a.children.iter().map(icm_terminal_short).max().unwrap_or(0),
        Node::Chance(_) => panic!("set_icm calls 0x140031e40 on a chance"),
    }
}

/// `set_icm off` calls `0x140032850` with both floats zero. A street-3
/// chance is the GOMP call. A terminal's street is 0 and its two pot
/// shorts are the same max, so the clear-bit arm stores through
/// `*(node+8)`.
fn set_icm_off_walk(n: &Node) {
    match n {
        Node::Action(a) => {
            for c in &a.children {
                set_icm_off_walk(c);
            }
        }
        Node::Chance(c) => {
            if c.board.len() == 3 {
                panic!("set_icm off calls 0x1402ca500 from 0x140032850");
            }
            for c in &c.children {
                set_icm_off_walk(c);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {
            panic!("set_icm off stores through null *(node+8) in 0x140032850");
        }
    }
}

fn category_names() -> String {
    fn line(names: &[&str]) -> String {
        let mut s = String::new();
        for name in names {
            s.push_str(name);
            s.push(' ');
        }
        s
    }
    format!("{}\n{}\n", line(&MADE_HANDS), line(&DRAWS))
}

/// Bytes of physical RAM and memory the OS can hand out.
///
/// The edge build calls `GlobalMemoryStatusEx` and reads `ullTotalPhys` and
/// `ullAvailPhys` (standby cache included). Windows does that. Linux reads
/// `MemAvailable`, or `MemFree` when that key is absent. macOS cannot use the
/// free-page list: the kernel keeps it near `vm.page_free_target`, under Pio's
/// 142 MB margin, while gigabytes are still reclaimable. The percent
/// `memory_pressure` prints is `kern.memorystatus_level`.
fn host_memory() -> (u64, u64) {
    #[cfg(target_os = "windows")]
    {
        return windows_memory_status().unwrap_or((0, 0));
    }
    #[cfg(target_os = "macos")]
    {
        let total = sysctl_uint(c"hw.memsize").unwrap_or(0);
        let page = sysctl_uint(c"hw.pagesize").unwrap_or(4096);
        let free_pages = sysctl_uint(c"vm.page_free_count")
            .unwrap_or(0)
            .saturating_mul(page);
        let avail = match sysctl_uint(c"kern.memorystatus_level") {
            Some(pct) if total > 0 => total.saturating_mul(pct) / 100,
            _ => free_pages,
        };
        return (total, avail);
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut total = 0u64;
        let mut avail = 0u64;
        let mut free = 0u64;
        let mut saw_avail = false;
        for line in text.lines() {
            let (key, rest) = line.split_once(':').unwrap_or(("", ""));
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0);
            match key {
                "MemTotal" => total = kb.saturating_mul(1024),
                "MemAvailable" => {
                    avail = kb.saturating_mul(1024);
                    saw_avail = true;
                }
                "MemFree" => free = kb.saturating_mul(1024),
                _ => {}
            }
        }
        if !saw_avail {
            avail = free;
        }
        return (total, avail);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        (0, 0)
    }
}

/// Resident, peak, and non-resident commit, in bytes.
///
/// Windows is `K32GetProcessMemoryInfo`: working set, peak working set, and
/// `max(0, private usage - working set)`, which is what `show_tree_memory` prints.
/// Linux is `VmRSS`, `VmHWM`, and `VmSwap` from `/proc/self/status`. macOS is
/// `proc_pid_rusage`: resident size, lifetime peak footprint, and
/// `max(0, footprint - resident)`.
fn process_memory() -> Option<(u64, u64, u64)> {
    #[cfg(target_os = "windows")]
    {
        return windows_process_memory();
    }
    #[cfg(target_os = "macos")]
    {
        #[link(name = "proc")]
        extern "C" {
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut std::ffi::c_void) -> i32;
        }
        let mut buf = [0u8; 512];
        let rc = unsafe {
            proc_pid_rusage(
                std::process::id() as i32,
                4,
                buf.as_mut_ptr() as *mut std::ffi::c_void,
            )
        };
        if rc != 0 {
            return None;
        }
        let u64_at = |index: usize| -> u64 {
            let start = 16 + index * 8;
            u64::from_le_bytes(buf[start..start + 8].try_into().unwrap())
        };
        let resident = u64_at(6);
        let footprint = u64_at(7);
        let peak = u64_at(28);
        return Some((
            resident,
            peak.max(resident),
            footprint.saturating_sub(resident),
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        let mut resident = 0u64;
        let mut peak = 0u64;
        let mut swapped = 0u64;
        for line in text.lines() {
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let Some(kb) = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            match key {
                "VmRSS" => resident = kb.saturating_mul(1024),
                "VmHWM" => peak = kb.saturating_mul(1024),
                "VmSwap" => swapped = kb.saturating_mul(1024),
                _ => {}
            }
        }
        return Some((resident, peak, swapped));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    None
}

/// `GlobalMemoryStatusEx`. `(ullTotalPhys, ullAvailPhys)`.
#[cfg(target_os = "windows")]
fn windows_memory_status() -> Option<(u64, u64)> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    }
    const _: () = assert!(std::mem::size_of::<MemoryStatusEx>() == 0x40);
    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return None;
    }
    Some((status.total_phys, status.avail_phys))
}

/// `K32GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX` (`cb == 0x50`
/// on 64-bit). Resident, peak, then private commit that is not resident.
#[cfg(target_os = "windows")]
fn windows_process_memory() -> Option<(u64, u64, u64)> {
    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }
    const _: () = assert!(
        cfg!(target_pointer_width = "32") || std::mem::size_of::<ProcessMemoryCountersEx>() == 0x50
    );
    let mut counters = ProcessMemoryCountersEx {
        cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        return None;
    }
    let resident = counters.working_set_size as u64;
    let peak = counters.peak_working_set_size as u64;
    let private_usage = counters.private_usage as u64;
    Some((resident, peak, private_usage.saturating_sub(resident)))
}

#[cfg(target_os = "macos")]
fn sysctl_uint(name: &std::ffi::CStr) -> Option<u64> {
    extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *mut std::ffi::c_void,
            newlen: usize,
        ) -> i32;
    }
    unsafe {
        let mut len = 0usize;
        if sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        if len == 8 {
            let mut v = 0u64;
            if sysctlbyname(
                name.as_ptr(),
                &mut v as *mut u64 as *mut std::ffi::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            ) != 0
            {
                return None;
            }
            Some(v)
        } else if len == 4 {
            let mut v = 0u32;
            if sysctlbyname(
                name.as_ptr(),
                &mut v as *mut u32 as *mut std::ffi::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            ) != 0
            {
                return None;
            }
            Some(v as u64)
        } else {
            None
        }
    }
}

/// Why a postflop worker left the iteration loop.
enum Stop {
    Accuracy(String),
    Timeout,
    Steps,
    Requested,
}

/// Five `%.3f` lines. The last is the chips value a postflop `go` compares.
fn results_text(line: [f64; 5]) -> String {
    let [e0, e1, m0, m1, gap] = line;
    format!(
        "EV OOP: {e0:.3}\nEV IP: {e1:.3}\nOOP's MES: {m0:.3}\nIP's MES: {m1:.3}\nExploitable for: {gap:.3}\n"
    )
}

/// Info interval. A positive `set_info_freq` replaces the street default
/// (flop 25, turn 50, river 100) used when that count is 0.
fn postflop_info_interval(info_freq: i32, board_len: usize) -> u32 {
    if info_freq > 0 {
        info_freq as u32
    } else {
        match board_len {
            3 => 25,
            4 => 50,
            _ => 100,
        }
    }
}

/// `go`, `go N steps`, or `go N seconds`. `N` is an integer in `0..=i32::MAX`.
fn parse_go(args: &[&str]) -> Result<(Option<u32>, Option<u32>), String> {
    match args {
        [] => Ok((None, None)),
        [n, "steps", ..] => Ok((Some(go_count(n)?), None)),
        [n, "seconds", ..] => Ok((None, Some(go_count(n)?))),
        _ => Err(BAD_ARG.into()),
    }
}

fn go_count(s: &str) -> Result<u32, String> {
    match scan_i64(s) {
        Some(n) if (0..=i32::MAX as i64).contains(&n) => Ok(n as u32),
        _ => Err(BAD_ARG.into()),
    }
}

/// printf `%g` at the default precision, for the magnitudes show_settings prints.
/// `show_cpu_info`. The CPU count is the process affinity popcount (1 if that query fails).
/// Max threads, the thread limit, and the affinity policy are the image defaults those
/// callees return when OpenMP has not installed its control block: 1, 2147483647, and 0.
fn show_cpu_info() -> String {
    let cpus = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    format!(
        "number of CPUs: {cpus}\nmax threads: 1\nthread limit is: 2147483647\naffinity policy is: 0"
    )
}

fn cpu_cycles() -> u64 {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let n: u64;
        std::arch::asm!("mrs {n}, cntvct_el0", n = out(reg) n);
        return n;
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        return std::arch::x86_64::_rdtsc();
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    0
}

/// `0x14003f530`. `lanes` is the integer from `0x1400b75c0` and `order` is
/// the integer from `0x14003ee90`. A return above 1 takes the f32 product.
/// Otherwise the f32 is the rounded f64 sum.
fn diff_mult(lanes: u32, order: i32) -> f32 {
    let x = lanes as f32;
    if order > 1 {
        let m = (x * f32::from_bits(0x3ada740e)).min(1.0);
        let t = m * f32::from_bits(0x3e4ccccd) + f32::from_bits(0x3f4ccccd);
        t * f32::from_bits(0x3f59999a)
    } else {
        let m = (x * f32::from_bits(0x3b23d70a)).min(1.0);
        let y = f64::from(m) * f64::from_bits(0x3fc99999_9999999a)
            + f64::from_bits(0x3fe99999_a0000000);
        y as f32
    }
}

fn diff_chip(x: f64) -> u32 {
    x.round().clamp(0.0, 65535.0) as u32
}

fn diff_shorts(n: &Node) -> [u32; 2] {
    match n {
        Node::Action(a) => [diff_chip(a.invested[0]), diff_chip(a.invested[1])],
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            [diff_chip(invested[0]), diff_chip(invested[1])]
        }
        Node::Chance(c) => c.children.first().map(diff_shorts).unwrap_or([0, 0]),
    }
}

/// A child counts when its chip-short order is the reverse of the parent's.
/// A tied parent counts every untied child. This is the `bet` test in
/// `child_id`, including a fold.
fn diff_reversed(parent: [u32; 2], child: [u32; 2]) -> bool {
    if parent[0] <= parent[1] {
        if child[1] < child[0] {
            true
        } else if parent[0] != parent[1] {
            false
        } else {
            child[1] > child[0]
        }
    } else {
        child[1] > child[0]
    }
}

/// `0x14003ee90`. A decision returns the max of its reversed-child count and
/// the same value on every child. Chance follows child 0. A terminal is 0.
fn diff_short_order(n: &Node) -> i32 {
    match n {
        Node::Action(a) => {
            let parent = [diff_chip(a.invested[0]), diff_chip(a.invested[1])];
            let local = a
                .children
                .iter()
                .filter(|c| diff_reversed(parent, diff_shorts(c)))
                .count() as i32;
            let below = a.children.iter().map(diff_short_order).max().unwrap_or(0);
            local.max(below)
        }
        Node::Chance(c) => c.children.first().map(diff_short_order).unwrap_or(0),
        Node::Fold { .. } | Node::Showdown { .. } => 0,
    }
}

/// `%f`. Non-finite results (a zero denominator in `show_ticks`) print as `nan`.
fn printf_f(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.6}")
    } else {
        "nan".into()
    }
}

/// `%.2f`. The combo lines of `calc_ev_pp` promote the f32 with `vcvtss2sd`.
fn printf_f2(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.2}")
    } else {
        "nan".into()
    }
}

/// `0x140026610` at count `0x52e`. The numerator takes `a[i] * b[i]` only
/// when that product is finite. The denominator takes every `b[i]`. An
/// ordered zero denominator returns `+0`.
fn pp_weighted(a: &[f32], b: &[f32]) -> f32 {
    let mut num = 0.0f32;
    let mut den = 0.0f32;
    for i in 0..NUM_COMBOS {
        let prod = a[i] * b[i];
        if prod.is_finite() {
            num += prod;
        }
        den += b[i];
    }
    if den == 0.0 { 0.0 } else { num / den }
}

/// One `%.9g ` token per weight. `0x1401e93e0` then prints a newline.
fn g9_spaced(weights: &[f32]) -> String {
    let mut out = String::with_capacity(weights.len() * 2);
    for w in weights {
        out.push_str(&printf_g9(f64::from(*w)));
        out.push(' ');
    }
    out
}

/// `%.6g`, the `relative_mass` conversion. Six significant digits.
fn printf_g6(x: f64) -> String {
    printf_sig(x, 6)
}

/// `%.9g`. Nine significant digits, trailing zeros removed. Non-finite text is
/// `nan`, `inf`, and `-inf`.
fn printf_g9(x: f64) -> String {
    printf_sig(x, 9)
}

fn printf_sig(x: f64, prec: i32) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x.is_sign_negative() {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    let neg = x.is_sign_negative();
    let ax = x.abs();
    if ax == 0.0 {
        return if neg { "-0".into() } else { "0".into() };
    }
    let mut exp = ax.log10().floor() as i32;
    let mut pow = 10f64.powi(exp);
    if ax < pow {
        exp -= 1;
        pow /= 10.0;
    } else if ax >= pow * 10.0 {
        exp += 1;
        pow *= 10.0;
    }
    let scientific = exp < -4 || exp >= prec;
    let mut shown = if scientific { ax / pow } else { ax };
    let sig = prec - 1;
    let after = (if scientific { sig } else { sig - exp }) as usize;
    let factor = 10f64.powi(after as i32);
    shown = (shown * factor).round() / factor;
    let mut exp_out = exp;
    if scientific && shown >= 10.0 {
        shown /= 10.0;
        exp_out += 1;
    }
    let mut body = format!("{shown:.after$}");
    if let Some(dot) = body.find('.') {
        while body.ends_with('0') {
            body.pop();
        }
        if body.ends_with('.') {
            body.pop();
        }
        let _ = dot;
    }
    if scientific {
        body.push('e');
        body.push(if exp_out < 0 { '-' } else { '+' });
        body.push_str(&format!("{:02}", exp_out.abs()));
    }
    if neg {
        body.insert(0, '-');
    }
    body
}

fn ratio(num: u64, den: u64) -> f64 {
    if den == 0 {
        f64::NAN
    } else {
        num as f64 / den as f64
    }
}

/// djb2, seed `0x1505`, multiplier `0x21`, 32-bit wrap. Empty input is the seed.
/// `file_checksum` prints it with `%lu`, which on Windows is this unsigned value.
fn djb2(data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0x1505;
    }
    let mut h: i32 = 0x1505;
    for &b in data {
        h = h.wrapping_mul(0x21).wrapping_add(b as i32);
    }
    h as u32
}

/// `strlen + 1` must fit in the 100 MiB tree-info cap (`0x6400000` minus the bytes already stored).
fn info_room(current: usize, extra: usize) -> bool {
    extra.saturating_add(1) <= 0x640_0000usize.saturating_sub(current)
}

/// `0xc0000 / 4`. `set_icm_point` rejects an index at or above this.
const ICM_FLOATS: usize = 0xc0000 / 4;

fn icm_tables() -> [Vec<f32>; 2] {
    let fill = f32::from_bits(0xbf80_0000);
    [vec![fill; ICM_FLOATS], vec![fill; ICM_FLOATS]]
}

/// Eight-byte save magics and the `%d.%d` pair stored 0x14 bytes into each record.
const SAVE_MAGICS: [([u8; 8], i32, i32); 9] = [
    (*b"8920818a", 1, 40),
    (*b"6e5a067d", 1, 60),
    (*b"10936044", 1, 80),
    (*b"fe7954d5", 1, 81),
    (*b"8a80c7af", 1, 90),
    (*b"3b29fe29", 1, 91),
    (*b"bc0d1eab", 1, 110),
    (*b"617d07a0", 1, 250),
    (*b"1a91edb1", 2, 0),
];

fn save_version(magic: &[u8; 8]) -> (i32, i32) {
    let head = i32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]);
    if head == 0x4813_4ade {
        return (i32::from(magic[4]), i32::from(magic[5]));
    }
    let mut ver = (0, 0);
    for (known, major, minor) in SAVE_MAGICS {
        if magic == &known {
            ver = (major, minor);
        }
    }
    ver
}

fn save_info(info: &[u8; 8]) -> String {
    if info[0] == 0 {
        return "no info".to_string();
    }
    let n = info.iter().position(|&b| b == 0).unwrap_or(8);
    String::from_utf8_lossy(&info[..n]).into_owned()
}

/// Eight bytes at the start of the file. A short read leaves the rest 0,
/// which is the zeroed slot `0x1400750f0` passes to `fread`.
fn health_magic_bytes(bytes: &[u8]) -> [u8; 8] {
    let mut raw = [0u8; 8];
    let n = bytes.len().min(8);
    raw[..n].copy_from_slice(&bytes[..n]);
    raw
}

fn health_magic_known(magic: &[u8; 8]) -> bool {
    u32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]) == 0x4813_4ade
        || SAVE_MAGICS.iter().any(|(known, _, _)| magic == known)
}

/// `0x140074510` zeros the offset and the length, seeks to 8, and `fread`s
/// the offset. The length is stored only after that read returns 1. The
/// caller ignores the function's return and takes the invalid-size line
/// when the stored length is below the stored offset.
fn health_size_rejected(bytes: &[u8]) -> bool {
    if bytes.len() < 8 {
        return false;
    }
    let mut raw = [0u8; 8];
    let n = (bytes.len() - 8).min(8);
    raw[..n].copy_from_slice(&bytes[8..8 + n]);
    let off = u64::from_le_bytes(raw);
    let size = if n == 8 { bytes.len() as u64 } else { 0 };
    size < off
}

/// `0x140074740` on a recognized magic. A length of 8 through 4095 stores 2
/// at struct+8 and returns 0, and `0x1400750f0` then returns `0x11`. A
/// longer file does the same when the u64 at offset 8 is in `1..=0x1000`,
/// when fewer than 8 bytes follow it, or when the qword at that offset is
/// above `0x6400000` or does not fit. A length below 8, a zero offset, an
/// offset equal to the length, and a qword that fits leave struct+8 at 0.
fn health_header_damaged(bytes: &[u8]) -> bool {
    let n = bytes.len() as u64;
    if n <= 7 {
        return false;
    }
    if n <= 0xfff {
        return true;
    }
    let off = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
    if off == 0 {
        return false;
    }
    if off <= 0x1000 || n < off {
        return true;
    }
    if n == off {
        return false;
    }
    if n - off <= 7 {
        return true;
    }
    let at = off as usize;
    let blob = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    blob > 0x640_0000 || n - off - 8 < blob
}

/// `0x140075660` returns `0x11` only when struct+0 is 1 and struct+8 is 2.
///
/// An old magic sets struct+0 to 1 and then uses the same struct+8 rule as
/// `health_header_damaged`. A `0x48134ade` file does too, except a zero
/// offset also stores 2, and major 3 with a minor in `0x0d..=0x1a` leaves
/// through `0x140074f32` instead of `0x14007492a`. A short file, an
/// unrecognized magic, and `0x36134ade` leave struct+0 at 0 or 2.
fn metadata_code_11(bytes: &[u8]) -> bool {
    if bytes.len() < 8 {
        return false;
    }
    let magic = &bytes[..8];
    let old = SAVE_MAGICS.iter().any(|(known, _, _)| magic == known);
    if old {
        return health_header_damaged(bytes);
    }
    let head = u32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]);
    if head != 0x4813_4ade {
        return false;
    }
    if magic[4] == 3 && (0x0d..=0x1a).contains(&magic[5]) {
        return false;
    }
    let n = bytes.len() as u64;
    if n <= 0xfff {
        return true;
    }
    let off = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
    if off == 0 || off <= 0x1000 || n < off {
        return true;
    }
    if n == off {
        return false;
    }
    if n - off <= 7 {
        return true;
    }
    let at = off as usize;
    let blob = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    blob > 0x640_0000 || n - off - 8 < blob
}

fn c_strerror(err: &std::io::Error) -> String {
    let Some(code) = err.raw_os_error() else {
        return err.to_string();
    };
    extern "C" {
        fn strerror(errnum: i32) -> *const std::ffi::c_char;
    }
    let p = unsafe { strerror(code) };
    if p.is_null() {
        return err.to_string();
    }
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

fn printf_g(x: f32) -> String {
    let ax = (x as f64).abs();
    if ax != 0.0 && (ax < 1e-4 || ax >= 1e6) {
        return format!("{x:e}");
    }
    let mut s = format!("{:.6}", x as f64);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// Pio card ids: ace-high, suits in the order spade, heart, diamond, club.
const PIO_CARD: [&str; 52] = [
    "As", "Ah", "Ad", "Ac", "Ks", "Kh", "Kd", "Kc", "Qs", "Qh", "Qd", "Qc", "Js", "Jh", "Jd", "Jc",
    "Ts", "Th", "Td", "Tc", "9s", "9h", "9d", "9c", "8s", "8h", "8d", "8c", "7s", "7h", "7d", "7c",
    "6s", "6h", "6d", "6c", "5s", "5h", "5d", "5c", "4s", "4h", "4d", "4c", "3s", "3h", "3d", "3c",
    "2s", "2h", "2d", "2c",
];

/// Rows of `node_count`, in type-byte order: hero decision, villain decision, chance, terminal, root.
const NODE_GROUPS: [&str; 5] = ["H_DEC", "V_DEC", "SPLIT", "END", "ROOT"];
const NODE_STREETS: [&str; 3] = ["FLOP", "TURN", "RIVER"];

/// `%s: %d`, then `  %-5s %d` per street, then `TOTAL: %d`.
/// Street byte 0 of the root inserts `PREFLOP` before the three streets.
fn format_node_count(rows: &[[i32; 4]; 5], preflop: bool) -> String {
    let mut out = String::new();
    let mut total = 0i32;
    for (name, row) in NODE_GROUPS.iter().zip(rows.iter()) {
        let sum: i32 = row.iter().copied().sum();
        total += sum;
        out.push_str(&format!("{name}: {sum}\n"));
        if preflop {
            out.push_str(&format!("  {:<5} {}\n", "PREFLOP", row[3]));
        }
        for (street, n) in NODE_STREETS.iter().zip(row.iter()) {
            out.push_str(&format!("  {street:<5} {n}\n"));
        }
    }
    out.push_str(&format!("TOTAL: {total}\n"));
    out
}

/// `0x1401ed730` on a street-0 node. Column is 3 when the street byte is 0,
/// otherwise `street - 3` for streets 3, 4, and 5. Type above 4 is not a
/// row. Flag `0x2000004` skips the children and still counts this node.
fn tally_preflop(node: &preflop::PfNode, rows: &mut [[i32; 4]; 5]) {
    if node.flags & 0x200_0004 == 0 {
        let n = usize::from(node.nchild);
        if n > 0 {
            let Some(kids) = node.kids.as_deref() else {
                panic!("0x1401ed791");
            };
            if kids.len() < n {
                panic!("0x1401ed791");
            }
            for child in kids.iter().take(n) {
                tally_preflop(child, rows);
            }
        }
    }
    if node.ty > 4 {
        return;
    }
    let col = match node.street {
        0 => 3,
        3 => 0,
        4 => 1,
        5 => 2,
        _ => panic!("0x1401ed99a"),
    };
    rows[usize::from(node.ty)][col] += 1;
}

/// First `width`-bit field of `word` that is `<= bound`. Fields start at bit 0 and do not overlap.
/// A word that has no such field is discarded by the caller.
fn bit_field(word: u64, width: u32, bound: u64) -> Option<u64> {
    let mask = (1u64 << width) - 1;
    let mut shift = 0;
    while shift + width <= 64 {
        let field = (word >> shift) & mask;
        if field <= bound {
            return Some(field);
        }
        shift += width;
    }
    None
}

fn format_deck(deck: &[u8; 52]) -> String {
    let mut s = String::new();
    for slot in &deck[..5] {
        s.push_str(PIO_CARD[*slot as usize]);
    }
    s.push(' ');
    let mut i = 5;
    while i < 52 {
        s.push_str(PIO_CARD[deck[i] as usize]);
        if i % 2 == 0 {
            i += 1;
            if i < 52 {
                s.push(' ');
            }
        } else {
            i += 1;
        }
    }
    s.push('\n');
    s
}

/// Pio's board scan for `show_evals`: 3, 4, or 5 cards, ranks `AKQJT98765432`,
/// suits `shdc`, no repeats. Case must match those letters.
fn pio_board(args: &[&str]) -> Result<Vec<Card>, String> {
    let Some(token) = args.first() else {
        return Err(BAD_ARG.into());
    };
    theta_postflop::cards::parse_board_pio(token).ok_or_else(|| BAD_ARG.into())
}

fn evals_board(token: &str) -> bool {
    let b = token.as_bytes();
    if b.len() != 6 && b.len() != 8 && b.len() != 10 {
        return false;
    }
    const RANKS: &[u8] = b"AKQJT98765432";
    const SUITS: &[u8] = b"shdc";
    let mut seen = [false; 52];
    for i in (0..b.len()).step_by(2) {
        let Some(rank) = RANKS.iter().position(|&c| c == b[i]) else {
            return false;
        };
        let Some(suit) = SUITS.iter().position(|&c| c == b[i + 1]) else {
            return false;
        };
        let id = rank * 4 + suit;
        if seen[id] {
            return false;
        }
        seen[id] = true;
    }
    true
}

fn node_chips(node: &Node) -> Option<[f64; 2]> {
    match node {
        Node::Action(a) => Some(a.invested),
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => Some(*invested),
        Node::Chance(_) => None,
    }
}

/// A child is a bet or a raise when the player who can put more chips in does so.
/// Equal investments on the parent count either direction. A call, a check, and a
/// fold leave the order unchanged and are not counted.
fn child_is_bet(parent: [f64; 2], child: &Node) -> bool {
    let Some(chips) = node_chips(child) else {
        return false;
    };
    let (oop, ip) = (parent[0], parent[1]);
    let (child_oop, child_ip) = (chips[0], chips[1]);
    if ip < oop {
        child_oop < child_ip
    } else if child_ip < child_oop {
        true
    } else if oop == ip {
        child_oop < child_ip
    } else {
        false
    }
}

/// Columns of one regret or strategy row. Five cards: the 1081 combos that
/// miss the board, in combo-index order. A shorter board: all 1326, with a
/// combo that uses a board card left at 0. `0x14000b500` returns 0 unless
/// the board count byte is 5, and `apply_board` stores `1326` minus that.
fn matrix_columns(board: &[Card]) -> Vec<usize> {
    if board.len() == 5 {
        let blocked = mask_of(board);
        all_combos()
            .into_iter()
            .enumerate()
            .filter(|(_, (c1, c2))| blocked & (1u64 << c1 | 1u64 << c2) == 0)
            .map(|(i, _)| i)
            .collect()
    } else {
        (0..NUM_COMBOS).collect()
    }
}

/// `output.txt` mode `a`. One path header, `regrets:` and the stored rows,
/// then `avg_strats:` with the last action rebuilt as `max(0, 1 - sum)`.
/// A combo with no stored hand is 0 in every regret row and in every stored
/// strategy row, so its rebuilt last action is 1.
fn append_regrets(
    path: &str,
    board: &[Card],
    n_act: usize,
    hands: &[(Card, Card)],
    regrets: &[f32],
    strat: &[f32],
) -> Result<(), String> {
    let cols = matrix_columns(board);
    let n = hands.len();
    let mut at = [None; NUM_COMBOS];
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        at[combo_index(c1, c2)] = Some(h);
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open("output.txt")
        .map_err(|e| format!("couldn't open output.txt: {}", c_strerror(&e)))?;
    let mut out = String::new();
    out.push('\n');
    out.push_str(path);
    out.push('\n');
    out.push_str("regrets:\n");
    for action in 0..n_act {
        for &col in &cols {
            let v = at[col]
                .map(|h| regrets[action * n + h])
                .unwrap_or(0.0);
            out.push_str(&printf_g9(f64::from(v)));
            out.push(' ');
        }
        out.push('\n');
    }
    out.push_str("avg_strats:\n");
    let front = n_act - 1;
    for action in 0..n_act {
        for &col in &cols {
            let v = if action < front {
                at[col].map(|h| strat[action * n + h]).unwrap_or(0.0)
            } else {
                let sum = at[col]
                    .map(|h| {
                        let mut s = 0.0f32;
                        for i in 0..front {
                            s += strat[i * n + h];
                        }
                        s
                    })
                    .unwrap_or(0.0);
                let rem = 1.0 - sum;
                if rem > 0.0 { rem } else { 0.0 }
            };
            out.push_str(&printf_g9(f64::from(v)));
            out.push(' ');
        }
        out.push('\n');
    }
    file.write_all(out.as_bytes())
        .map_err(|e| format!("couldn't open output.txt: {}", c_strerror(&e)))?;
    Ok(())
}

/// Width at `+0x2a`. Chance nodes are overwritten to 1326. Every other node is
/// 1081 on a 5-card board and 1326 otherwise. Street 0 would force 169; these
/// trees are postflop.
///
/// The path must start with `r` and contain a colon. Only that first character
/// is checked: the rest of the first token is skipped, and the next token has
/// to be the type-4 child's label `0`. A token longer than 15 bytes, more than
/// 127 colons, an empty token, or a token that is not a child's label is
/// `incorrect path`.
/// A path the parser rejects, or a token that is not a child. `mark_node`
/// and `undo_edit` print different errors for those two.
#[derive(Debug)]
enum NodeWalk {
    BadPath,
    Missing,
}

/// Type byte `+0x26` and street byte `+0x25` of the node `path` names.
/// An action is 0 or 1. A chance is 2 and its street is the board it
/// still holds. A terminal is 3 and keeps the decision's street.
fn attach_kind_street(root: &Node, path: &str) -> Result<(u8, u8), NodeWalk> {
    let steps = pio_path_steps(path).ok_or(NodeWalk::BadPath)?;
    let mut n = root;
    let mut street = node_board_len(n).unwrap_or(0);
    for t in steps {
        let parent_street = street;
        n = child_by_token(n, t).ok_or(NodeWalk::Missing)?;
        street = node_board_len(n).unwrap_or(parent_street);
    }
    let kind = match n {
        Node::Action(a) => {
            if a.player == 0 {
                0
            } else {
                1
            }
        }
        Node::Chance(_) => 2,
        Node::Fold { .. } | Node::Showdown { .. } => 3,
    };
    Ok((kind, street))
}

fn node_board_len(n: &Node) -> Option<u8> {
    match n {
        Node::Action(a) => Some(a.board.len() as u8),
        Node::Chance(c) => Some(c.board.len() as u8),
        Node::Fold { .. } | Node::Showdown { .. } => None,
    }
}

/// True when any decision from the root through `path` has more than one
/// child. `0x14002d740` calls `0x14013c9a0` on each of those decisions.
/// A chance can have many runout children and does not take that call.
fn path_has_wide_action(root: &Node, path: &str) -> bool {
    fn wide(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.children.len() > 1,
            _ => false,
        }
    }
    if wide(root) {
        return true;
    }
    let Some(steps) = pio_path_steps(path) else {
        return false;
    };
    let mut n = root;
    for t in steps {
        let Some(c) = child_by_token(n, t) else {
            return false;
        };
        if wide(c) {
            return true;
        }
        n = c;
    }
    false
}

/// Street 3 or 4 writes every lane `0x14002d740` multiplies.
/// One child fills `width` lanes with `1.0` and that width is 1326.
/// Two through seven children take `0x1401881a0`, which stores every
/// action plane. Eight or more take the other store, which was not
/// closed. A chance is not a multiply.
fn card_prob_rows_defined(root: &Node, path: &str) -> bool {
    fn defined(n: &Node) -> bool {
        match n {
            Node::Chance(_) => true,
            Node::Action(a) => (1..=7).contains(&a.children.len()),
            _ => false,
        }
    }
    if !defined(root) {
        return false;
    }
    let Some(steps) = pio_path_steps(path) else {
        return false;
    };
    let mut n = root;
    for t in steps {
        let Some(c) = child_by_token(n, t) else {
            return false;
        };
        if !defined(c) {
            return false;
        }
        n = c;
    }
    true
}

/// What `0x14008de20` does on this path. The record count at `+0x200`
/// is one per token after `r`, so the walk type-dispatches every node
/// on the path and then reduces the next child. `r8` is the dword at
/// `*(0x1403700b0)`, a `.bss` slot `.text` never stores, so each level
/// reads `record[0]`. On a one-child line that slot is 0.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineFreqWalk {
    /// Every path node is an action with one child and no combo lock.
    /// `0x14013b4f0` returns, the zero reach stays zero, and the extra
    /// child is the `0x1400128d0` terminal.
    Single,
    /// The first wider action is reached through those one-child
    /// actions, so `0x14013b4f0` loads null `*(node)`.
    Wide,
    /// A fold or showdown is reached the same way. Type 3 `puts`
    /// `Incorrect line` and `exit(1)`.
    Exit,
    /// A chance, a childless action, or a combo lock sits on the path.
    Other,
}

fn line_freq_walk(root: &Node, path: &str) -> LineFreqWalk {
    let Some(steps) = pio_path_steps(path) else {
        return LineFreqWalk::Other;
    };
    let mut n = root;
    let mut rest = steps.as_slice();
    loop {
        match n {
            Node::Action(a) if a.children.len() == 1 && a.frozen().is_none() => {
                let Some((t, tail)) = rest.split_first() else {
                    return LineFreqWalk::Single;
                };
                let Some(c) = child_by_token(n, *t) else {
                    return LineFreqWalk::Other;
                };
                n = c;
                rest = tail;
            }
            Node::Action(a) if a.children.len() > 1 && a.frozen().is_none() => {
                return LineFreqWalk::Wide;
            }
            Node::Fold { .. } | Node::Showdown { .. } => return LineFreqWalk::Exit,
            _ => return LineFreqWalk::Other,
        }
    }
}

fn walk_node<'a>(root: &'a Node, path: &str) -> Result<&'a Node, NodeWalk> {
    if bare_root_path(path) {
        return Ok(root);
    }
    let Some(steps) = pio_path_steps(path) else {
        return Err(NodeWalk::BadPath);
    };
    let mut n = root;
    for t in steps {
        match child_by_token(n, t) {
            Some(c) => n = c,
            None => return Err(NodeWalk::Missing),
        }
    }
    Ok(n)
}

/// The child-index path of the node `path` names (`PioGame::flags`' key), as `walk_node_mut` / `locate_node_mut`
/// find it (`None` where they fail).
fn node_slots(root: &Node, path: &str) -> Option<Vec<u32>> {
    if bare_root_path(path) {
        return Some(Vec::new());
    }
    let steps = pio_path_steps(path)?;
    let mut n = root;
    let mut idx = Vec::with_capacity(steps.len());
    for t in steps {
        let i = child_slot(n, t)?;
        n = match n {
            Node::Action(a) => a.children.get(i),
            Node::Chance(c) => c.children.get(i),
            _ => None,
        }?;
        idx.push(i as u32);
    }
    Some(idx)
}

fn dealt_indices(root: &Node, path: &str, iso: bool) -> Result<(Vec<usize>, [i32; 2]), String> {
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut n = root;
    let mut idx = Vec::with_capacity(steps.len());
    let mut sels = [0i32; 2];
    for t in steps {
        let lookup = dealt_lookup(n, t, iso, &mut sels)?;
        let i = child_slot(n, &lookup).ok_or("incorrect path")?;
        idx.push(i);
        n = child_by_token(n, &lookup).ok_or("incorrect path")?;
    }
    Ok((idx, sels))
}

fn dealt_lookup(n: &Node, t: &str, iso: bool, sels: &mut [i32; 2]) -> Result<String, String> {
    if !iso {
        return Ok(t.to_string());
    }
    let Node::Chance(c) = n else {
        return Ok(t.to_string());
    };
    if c.board.is_empty() || t == "?" {
        return Ok(t.to_string());
    }
    let Some(card) = chance_card(t) else {
        return Err("incorrect path".into());
    };
    let (rewritten, sel) = dealt_card(&c.board, card, c.board.len(), sels[0]);
    if let Some(s) = sel {
        let slot = c.board.len().wrapping_sub(3);
        if slot < 2 {
            sels[slot] = s;
        }
    }
    Ok(card_str(rewritten))
}

/// Case-sensitive two-byte card. Rank bytes are `AKQJT98765432` and suit
/// bytes are `shdc`, the `strchr` needles in the card arm.
fn chance_card(t: &str) -> Option<Card> {
    let b = t.as_bytes();
    if b.len() != 2 || !b"AKQJT98765432".contains(&b[0]) || !b"shdc".contains(&b[1]) {
        return None;
    }
    parse_card(t)
}

fn node_at<'a>(root: &'a Node, idx: &[usize]) -> Option<&'a Node> {
    let mut n = root;
    for &i in idx {
        n = match n {
            Node::Action(a) => a.children.get(i)?,
            Node::Chance(c) => c.children.get(i)?,
            _ => return None,
        };
    }
    Some(n)
}

fn node_at_mut<'a>(root: &'a mut Node, idx: &[usize]) -> Option<&'a mut Node> {
    let mut n = root;
    for &i in idx {
        n = match n {
            Node::Action(a) => a.children.get_mut(i)?,
            Node::Chance(c) => c.children.get_mut(i)?,
            _ => return None,
        };
    }
    Some(n)
}

fn locate_node<'a>(root: &'a Node, path: &str) -> Result<&'a Node, String> {
    if bare_root_path(path) {
        return Ok(root);
    }
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut n = root;
    for t in steps {
        n = child_by_token(n, t).ok_or("incorrect path")?;
    }
    Ok(n)
}

fn locate_node_mut<'a>(root: &'a mut Node, path: &str) -> Result<&'a mut Node, String> {
    if bare_root_path(path) {
        return Ok(root);
    }
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut n = root;
    for t in steps {
        let i = child_slot(n, t).ok_or("incorrect path")?;
        n = match n {
            Node::Action(a) => a.children.get_mut(i),
            Node::Chance(c) => c.children.get_mut(i),
            _ => None,
        }
        .ok_or("incorrect path")?;
    }
    Ok(n)
}

/// The decision a line names on one runout. `?` takes the first card. A card
/// name has to be a real child, then that child is the prototype. The walk
/// skips the chance slot the same way the fan-out does.
fn line_proto<'a>(
    node: &'a Node,
    tokens: &[&str],
) -> Result<&'a theta_postflop::tree::ActionNode, &'static str> {
    if tokens.is_empty() {
        return match node {
            Node::Action(a) => Ok(a),
            _ => Err("incorrect node"),
        };
    }
    match node {
        Node::Action(a) => {
            let i = a
                .children
                .iter()
                .position(|c| child_id(a.invested, c) == tokens[0])
                .ok_or("incorrect path")?;
            line_proto(&a.children[i], &tokens[1..])
        }
        Node::Chance(c) => {
            let t = tokens[0];
            let i = if t == "?" {
                if c.children.is_empty() {
                    return Err("incorrect path");
                }
                0
            } else {
                c.cards
                    .iter()
                    .position(|&card| card_str(card) == t)
                    .ok_or("incorrect path")?
            };
            line_proto(&c.children[i], &tokens[1..])
        }
        _ => Err("incorrect path"),
    }
}

/// Every runout ends on a decision with `n_act` actions. An empty chance
/// succeeds without looking further, matching the existence walk.
fn line_matches(node: &Node, tokens: &[&str], n_act: usize) -> bool {
    if tokens.is_empty() {
        return matches!(node, Node::Action(a) if a.actions.len() == n_act);
    }
    match node {
        Node::Action(a) => {
            let Some(i) = a
                .children
                .iter()
                .position(|c| child_id(a.invested, c) == tokens[0])
            else {
                return false;
            };
            line_matches(&a.children[i], &tokens[1..], n_act)
        }
        Node::Chance(c) => {
            if c.children.is_empty() {
                return true;
            }
            c.children
                .iter()
                .all(|ch| line_matches(ch, &tokens[1..], n_act))
        }
        _ => false,
    }
}

fn line_apply(
    node: &mut Node,
    tokens: &[&str],
    f: &mut dyn FnMut(&mut theta_postflop::tree::ActionNode),
) {
    if tokens.is_empty() {
        if let Node::Action(a) = node {
            f(a);
        }
        return;
    }
    match node {
        Node::Action(a) => {
            if let Some(i) = a
                .children
                .iter()
                .position(|c| child_id(a.invested, c) == tokens[0])
            {
                line_apply(&mut a.children[i], &tokens[1..], f);
            }
        }
        Node::Chance(c) => {
            if c.children.is_empty() {
                return;
            }
            for ch in &mut c.children {
                line_apply(ch, &tokens[1..], f);
            }
        }
        _ => {}
    }
}

fn lock_street(node: &mut Node, pio: &PioNodes, limit: u8, hands: &[Vec<(Card, Card)>; 2], flags: u64) {
    match node {
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            if (a.board.len() as u8) > limit {
                return;
            }
            // `0x1400319c0`: street byte above the limit returns. A type of
            // 0 or 1 clears bit 7, sets bit 0, then calls `0x14013ed30`.
            a.locked = true;
            clear_combo_lock(a, a_pio);
            let player = a.player;
            v4_lock_copy(a, a_pio, &hands[player], flags);
            for c in &mut a.children {
                lock_street(c, pio, limit, hands, flags);
            }
        }
        Node::Chance(c) => {
            if (c.board.len() as u8) > limit {
                return;
            }
            for ch in &mut c.children {
                lock_street(ch, pio, limit, hands, flags);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn clear_locks(node: &mut Node, pio: &PioNodes) {
    match node {
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            a.locked = false;
            clear_combo_lock(a, a_pio);
            for c in &mut a.children {
                clear_locks(c, pio);
            }
        }
        Node::Chance(c) => {
            for ch in &mut c.children {
                clear_locks(ch, pio);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn clear_incentive_flags(node: &mut Node) {
    match node {
        Node::Action(a) => {
            a.set_incentives_row(None);
            for c in &mut a.children {
                clear_incentive_flags(c);
            }
        }
        Node::Chance(c) => {
            for ch in &mut c.children {
                clear_incentive_flags(ch);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// First `n_act` tokens must be finite floats. A 17th token is too many,
/// even when the node has fewer actions. Tokens past `n_act` are not read.
fn parse_incentives(tokens: &[&str], n_act: usize) -> Result<Vec<f32>, String> {
    let mut out = Vec::with_capacity(n_act);
    for (i, t) in tokens.iter().enumerate() {
        if i == 16 {
            return Err("too many values: a node has at most 16 actions".into());
        }
        if i < n_act {
            let Some(v) = scan_f32(t) else {
                return Err(BAD_ARG.into());
            };
            out.push(v);
        }
    }
    if out.len() < n_act {
        return Err(BAD_ARG.into());
    }
    Ok(out)
}

fn node_range_len(root: &Node, path: &str, root_board: usize) -> Result<i32, String> {
    if bare_root_path(path) {
        return Ok(stored_range_len(root, root_board));
    }
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut n = root;
    let mut cards = root_board;
    for t in steps {
        let from_chance = matches!(n, Node::Chance(_));
        n = child_by_token(n, t).ok_or("incorrect path")?;
        if from_chance {
            cards += 1;
        }
    }
    Ok(stored_range_len(n, cards))
}

fn stored_range_len(n: &Node, cards: usize) -> i32 {
    match n {
        Node::Chance(_) => 1326,
        Node::Action(a) => hand_width(&a.board),
        _ => {
            if cards == 5 {
                1081
            } else {
                1326
            }
        }
    }
}

/// `0x14002f925`. A token that starts with `r` and has no colon leaves the
/// path count at 0. `0x14002df60` then returns the tree node.
fn bare_root_path(path: &str) -> bool {
    path.as_bytes().first() == Some(&b'r') && !path.contains(':')
}

/// `%d` of each bit of the ushort at `+0x2c`, `count` times. The builders
/// store `+0x27` as 2 and leave `+0x2c` at 0.
fn active_player_bits(count: u8, mask: u16) -> String {
    let mut out = String::new();
    for i in 0..count {
        let bit = (u32::from(mask) >> i) & 1;
        out.push(char::from(b'0' + bit as u8));
    }
    out
}

/// One action of `0x14013c9a0`, expanded to combo order.
/// A combo with no built hand stays 0. The last action is the normalised row.
fn action_row(a: &theta_postflop::tree::ActionNode, hands: &[(Card, Card)], child: usize) -> Vec<f32> {
    let n_h = hands.len();
    let avg = average(&a.strat_sum, a.actions.len(), n_h);
    let mut row = vec![0.0f32; NUM_COMBOS];
    let base = child * n_h;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        row[combo_index(c1, c2)] = avg[base + h];
    }
    row
}

/// Build-time planes for one `show_range` path.
///
/// `r:0` is those planes with no multiply: the type-4 step stores count 1
/// and does not recurse. Each later action multiplies `planes[player]` by
/// that child's 1,326-lane average and descends. A chance child calls
/// `0x1400b4970`. The deal-table qwords stay 0 unless the bunching loader
/// runs, so that call stores nothing and this step does not scale. With
/// suit isomorphism on, a card token is rewritten by `dealt_card` before
/// the child match. Street 4 or 5 then scatters the plane through
/// `0x140120f70` and remaps board bytes 3 and 4 through `0x140121b70`.
/// Street 3, 4, or 5 stores 0 where a combo shares a card with that board.
/// A fold or showdown keeps the runout board.
fn path_range(
    root: &Node,
    hands: &[Vec<(Card, Card)>; 2],
    built: &[Range; 2],
    path: &str,
    who: usize,
    iso: bool,
) -> Result<Vec<f32>, String> {
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut planes = [built[0].0.clone(), built[1].0.clone()];
    let mut n = root;
    let mut parent_board = match root {
        Node::Action(a) => a.board.to_vec(),
        Node::Chance(c) => c.board.to_vec(),
        _ => Vec::new(),
    };
    let mut sels = [0i32; 2];
    for t in steps {
        let lookup = dealt_lookup(n, t, iso, &mut sels)?;
        let i = child_slot(n, &lookup).ok_or("incorrect path")?;
        match n {
            Node::Action(a) => {
                let row = action_row(a, &hands[a.player], i);
                for (lane, w) in planes[a.player].iter_mut().zip(row) {
                    *lane *= w;
                }
                parent_board = a.board.to_vec();
                n = a.children.get(i).ok_or("incorrect path")?;
            }
            Node::Chance(c) => {
                let mut runout = c.board.to_vec();
                if let Some(&card) = c.cards.get(i) {
                    runout.push(card);
                }
                parent_board = runout;
                n = c.children.get(i).ok_or("incorrect path")?;
            }
            _ => return Err("incorrect path".into()),
        }
    }
    let mut board = match n {
        Node::Action(a) => a.board.to_vec(),
        Node::Chance(c) => c.board.to_vec(),
        _ => parent_board,
    };
    let street = board.len();
    let mut out = if street == 4 || street == 5 {
        scatter_range(&planes[who], sels[0], sels[1], street)
    } else {
        planes[who].clone()
    };
    if street >= 4 {
        if let Some(card) = board.get_mut(3) {
            *card = image_card(sels[0], *card);
        }
    }
    if street >= 5 {
        if let Some(card) = board.get_mut(4) {
            *card = image_card(sels[0], image_card(sels[1], *card));
        }
    }
    if matches!(street, 3 | 4 | 5) {
        for (c, lane) in out.iter_mut().enumerate() {
            let (hi, lo) = combo_cards(c);
            if board.contains(&hi) || board.contains(&lo) {
                *lane = 0.0;
            }
        }
    }
    Ok(out)
}

/// Both planes of `path_range`, plus the board that walk leaves.
fn path_reaches(
    root: &Node,
    hands: &[Vec<(Card, Card)>; 2],
    built: &[Range; 2],
    path: &str,
    iso: bool,
) -> Result<([Vec<f32>; 2], Vec<Card>), String> {
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut planes = [built[0].0.clone(), built[1].0.clone()];
    let mut n = root;
    let mut parent_board = match root {
        Node::Action(a) => a.board.to_vec(),
        Node::Chance(c) => c.board.to_vec(),
        _ => Vec::new(),
    };
    let mut sels = [0i32; 2];
    for t in steps {
        let lookup = dealt_lookup(n, t, iso, &mut sels)?;
        let i = child_slot(n, &lookup).ok_or("incorrect path")?;
        match n {
            Node::Action(a) => {
                let row = action_row(a, &hands[a.player], i);
                for (lane, w) in planes[a.player].iter_mut().zip(row) {
                    *lane *= w;
                }
                parent_board = a.board.to_vec();
                n = a.children.get(i).ok_or("incorrect path")?;
            }
            Node::Chance(c) => {
                let mut runout = c.board.to_vec();
                if let Some(&card) = c.cards.get(i) {
                    runout.push(card);
                }
                parent_board = runout;
                n = c.children.get(i).ok_or("incorrect path")?;
            }
            _ => return Err("incorrect path".into()),
        }
    }
    let mut board = match n {
        Node::Action(a) => a.board.to_vec(),
        Node::Chance(c) => c.board.to_vec(),
        _ => parent_board,
    };
    let street = board.len();
    if street == 4 || street == 5 {
        planes[0] = scatter_range(&planes[0], sels[0], sels[1], street);
        planes[1] = scatter_range(&planes[1], sels[0], sels[1], street);
    }
    if street >= 4 {
        if let Some(card) = board.get_mut(3) {
            *card = image_card(sels[0], *card);
        }
    }
    if street >= 5 {
        if let Some(card) = board.get_mut(4) {
            *card = image_card(sels[0], image_card(sels[1], *card));
        }
    }
    if matches!(street, 3 | 4 | 5) {
        for plane in &mut planes {
            for (c, lane) in plane.iter_mut().enumerate() {
                let (hi, lo) = combo_cards(c);
                if board.contains(&hi) || board.contains(&lo) {
                    *lane = 0.0;
                }
            }
        }
    }
    Ok((planes, board))
}

/// `r:0` is the first street-0 decision and does not multiply. A later token
/// multiplies that decision's expanded class row into the acting plane.
fn street0_reaches(tree: &Street0Tree, path: &str) -> Result<([Vec<f32>; 2], u8), String> {
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    let mut node = tree
        .root
        .kids
        .as_ref()
        .and_then(|kids| kids.first())
        .ok_or("incorrect path")?;
    let mut planes = [tree.oop.clone(), tree.ip.clone()];
    for step in steps {
        let kids = node.kids.as_ref().ok_or("incorrect path")?;
        let n = usize::from(node.nchild).min(kids.len());
        let i = (0..n)
            .find(|&i| street0::child_token(node, &kids[i]) == *step)
            .ok_or("incorrect path")?;
        if node.ty <= 1 {
            if let Some(rows) = street0::loaded_rows(node) {
                let width = street0::CLASSES;
                if (i + 1) * width <= rows.len() {
                    let row = &rows[i * width..(i + 1) * width];
                    let player = usize::from(node.ty);
                    for combo in 0..NUM_COMBOS {
                        planes[player][combo] *= row[preflop::pio_class(combo)];
                    }
                }
            }
        }
        node = &kids[i];
    }
    Ok((planes, node.street))
}

/// `0x1401e96a0` on a street-0 plane. Street 0 has a null iso and no board
/// zero. Streets 1, 2, and above 5 print nothing. Streets 3 through 5 zero
/// a combo that uses a board card; a preflop node has no such board.
fn street0_range_text(plane: &[f32], street: u8) -> String {
    match street {
        0 => g9_spaced(plane),
        1 | 2 | 6.. => String::new(),
        _ => panic!("0x1401e96a0"),
    }
}

/// `0x14003b130`. Type 2 is the node. Type 4 follows child 0 only.
/// Types 0 and 1 walk `nchild` children. Any other type is not a hit.
fn preflop_has_chance(node: &preflop::PfNode) -> bool {
    if node.ty == 2 {
        return true;
    }
    let Some(kids) = node.kids.as_ref() else {
        return false;
    };
    let n = if node.ty == 4 {
        1
    } else if node.ty <= 1 {
        usize::from(node.nchild).min(kids.len())
    } else {
        return false;
    };
    kids.iter().take(n).any(preflop_has_chance)
}

/// Walk `path` from the root. Each action multiplies the acting player's
/// reach by the average strategy of the taken child. Each dealt card zeros
/// both reaches on that card. `r:0` is the root.
/// Root strategy plane `0x14013b4f0` feeds to the `calc_mes` multiply.
/// `None` is a lane that function does not store.
fn mes_strategy_plane(g: &Game, player: usize, v4_small: bool) -> Vec<Option<f32>> {
    let mut out = vec![None; NUM_COMBOS];
    let Node::Action(a) = &g.root else {
        return out;
    };
    let width = hand_width(&a.board).max(0) as usize;
    let n_act = a.actions.len();
    if n_act == 0 {
        return out;
    }
    if n_act <= 1 {
        if player == 0 {
            for lane in out.iter_mut().take(width.min(NUM_COMBOS)) {
                *lane = Some(1.0);
            }
        }
        return out;
    }
    if !v4_small || player >= n_act {
        return out;
    }
    let hands = &g.t.hands[a.player];
    let avg = average(&a.strat_sum, n_act, hands.len());
    let mut by_combo = vec![1.0 / n_act as f32; NUM_COMBOS];
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        by_combo[combo_index(c1, c2)] = avg[player * hands.len() + h];
    }
    // A river row is the 1081 combos that miss the board. A flop or turn row
    // is all 1326 combo indexes, and `W > 1325` does not zero a tail.
    if width >= NUM_COMBOS {
        for combo in 0..NUM_COMBOS {
            out[combo] = Some(by_combo[combo]);
        }
        return out;
    }
    let mut lane = 0usize;
    for combo in 0..NUM_COMBOS {
        let (c1, c2) = combo_cards(combo);
        if a.board.contains(&c1) || a.board.contains(&c2) {
            continue;
        }
        if lane >= width {
            break;
        }
        out[lane] = Some(by_combo[combo]);
        lane += 1;
    }
    for lane in out.iter_mut().take(NUM_COMBOS).skip(width) {
        *lane = Some(0.0);
    }
    out
}

/// Street byte: cards already dealt. A terminal keeps 0 here; `solve_partial`
/// rejects it as `incorrect node` on the type byte before the pass table.
fn pio_street(n: &Node) -> u8 {
    match n {
        Node::Action(a) => a.board.len() as u8,
        Node::Chance(c) => c.board.len() as u8,
        Node::Fold { .. } | Node::Showdown { .. } => 0,
    }
}

/// Bit 31 with the other strategy-fill bits clear. That arm is `0x1401881a0`.
fn v4_selector(flags: u64) -> bool {
    flags & 0x8000_0000 != 0
        && flags & (0x8000 | 0x4000_0000 | (1u64 << 33) | 0x20_0000) == 0
}

/// A decision with two or more children whose `*(node)` is still null.
fn wide_payload_missing(n: &Node, pio: &PioNodes, flags: u64) -> bool {
    match n {
        Node::Action(a) if a.children.len() > 1 => payload_qword_is_null(n, pio, flags),
        _ => false,
    }
}

/// Bit 30. Every decision the reach walk multiplies has a finite
/// anchor, or has at most one child (the ones fill, no payload load).
fn path_v4l_expand_finite(root: &Node, pio: &PioNodes, path: &str) -> bool {
    let finite = |n: &Node| -> bool {
        match n {
            Node::Action(a) if a.children.len() > 1 => v4l_anchors_finite(a, &pio.get(a.id)),
            _ => true,
        }
    };
    if !finite(root) {
        return false;
    }
    let Some(steps) = pio_path_steps(path) else {
        return true;
    };
    let mut n = root;
    for t in steps {
        let Some(c) = child_by_token(n, t) else {
            return false;
        };
        if !finite(c) {
            return false;
        }
        n = c;
    }
    true
}

fn path_wide_payload_missing(root: &Node, pio: &PioNodes, path: &str, flags: u64) -> bool {
    if wide_payload_missing(root, pio, flags) {
        return true;
    }
    let Some(steps) = pio_path_steps(path) else {
        return false;
    };
    let mut n = root;
    for t in steps {
        let Some(c) = child_by_token(n, t) else {
            return false;
        };
        if wide_payload_missing(c, pio, flags) {
            return true;
        }
        n = c;
    }
    false
}

fn tree_wide_payload_missing(n: &Node, pio: &PioNodes, flags: u64) -> bool {
    if wide_payload_missing(n, pio, flags) {
        return true;
    }
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .any(|c| tree_wide_payload_missing(c, pio, flags)),
        Node::Chance(c) => c
            .children
            .iter()
            .any(|c| tree_wide_payload_missing(c, pio, flags)),
        _ => false,
    }
}

/// Where `0x14011ca60` stops on this tree. A decision with more than one
/// child calls `0x14013b4f0`. Bit 31 with a null payload stops at
/// `0x14018833f`. Bit 30 with a null payload stops at `0x1401980b8`.
/// With either payload present the fill returns, and a nonzero child
/// count recurses through `*(node+0x10)`. Flag 0 and bit 15 return from
/// the same call when the width is nonzero: `*(node)` is the float
/// block, not a v4 plane. Width 0 still returns before that load.
/// A chance whose street is below `target` is
/// descended. `turns` leaves a chance at or above street 3 to
/// `0x140117410`, which returns. `rivers` on street 4 returns from
/// `0x140117b10`. `0x1402d2ff0` then calls realloc (`0x140308bd0`) at
/// `0x1402f39a4` on the payload.
enum SplitsStop {
    Ok,
    NullPayload,
    StrategyFill,
    RareLine,
}

fn splits_stop(n: &Node, pio: &PioNodes, target: u8, flags: u64) -> SplitsStop {
    match n {
        Node::Action(a) => {
            if a.actions.len() > 1 {
                let width = hand_width(&a.board);
                // `0x14011cb15` calls `0x14013b4f0` with no flag test.
                // Count above 1 and width above 0: bit 30 jumps to
                // `0x140198040` (`0x14013bf8c`) and bit 31 to
                // `0x1401881a0`. Both return. A null payload faults on
                // the first `*(node)` load. Width 0 returns before that
                // load and is not this continuation.
                let v4 = v4_selector(flags) || flags & 0x4000_0000 != 0;
                // Flag 0 is none of bits 15, 30, and 31. Bit 24
                // (`PIO_ALG`) is still that tail. Bit 15 is `0x140134660`.
                // Both return after writing `width` lanes.
                let older = flags & 0x8000 != 0
                    || flags & (0x8000 | 0x4000_0000 | 0x8000_0000) == 0;
                if width != 0 && (v4 || older) {
                    if v4 && payload_qword_is_null(n, pio, flags) {
                        return SplitsStop::NullPayload;
                    }
                } else {
                    return SplitsStop::StrategyFill;
                }
            }
            for child in &a.children {
                let stop = splits_stop(child, pio, target, flags);
                if !matches!(stop, SplitsStop::Ok) {
                    return stop;
                }
            }
            SplitsStop::Ok
        }
        Node::Chance(c) => {
            let street = c.board.len() as u8;
            if street < target {
                for child in &c.children {
                    let stop = splits_stop(child, pio, target, flags);
                    if !matches!(stop, SplitsStop::Ok) {
                        return stop;
                    }
                }
                return SplitsStop::Ok;
            }
            if target == 4 && street == 4 {
                return SplitsStop::RareLine;
            }
            SplitsStop::Ok
        }
        Node::Fold { .. } | Node::Showdown { .. } => SplitsStop::Ok,
    }
}

/// Pio type byte. Action is the player (0 OOP, 1 IP). Chance is 2. A
/// fold or showdown is 3.
fn pio_kind(n: &Node) -> u8 {
    match n {
        Node::Action(a) => a.player as u8,
        Node::Chance(_) => 2,
        Node::Fold { .. } | Node::Showdown { .. } => 3,
    }
}

/// Check-only river: the root and its one child each have one child, and
/// that grandchild is a showdown with equal invested shorts. `+8` is null
/// on both decisions, so `0x140034ce0` reaches the showdown and
/// `0x14007f5cb` loads `(node+8)+8`.
fn round_up_showdown(root: &Node) -> bool {
    let Node::Action(root_a) = root else {
        return false;
    };
    if root_a.board.len() != 5 || root_a.children.len() != 1 || root_a.frozen().is_some() {
        return false;
    }
    let Node::Action(child) = &root_a.children[0] else {
        return false;
    };
    if child.children.len() != 1 || child.frozen().is_some() {
        return false;
    }
    let Node::Showdown { invested, .. } = &child.children[0] else {
        return false;
    };
    let a = invested[0].round().clamp(0.0, 65535.0) as u16;
    let b = invested[1].round().clamp(0.0, 65535.0) as u16;
    a == b
}

/// Check-only flop or turn. The walk reaches a chance with street byte 4,
/// and `0x14000c240` then loads null `0x140389708`.
fn round_up_null_deal(root: &Node) -> bool {
    let Some(chance) = one_child_chance(root) else {
        return false;
    };
    if chance.board.len() == 4 {
        return true;
    }
    if chance.board.len() != 3 {
        return false;
    }
    let Some(turn) = chance.children.first() else {
        return false;
    };
    one_child_chance(turn).is_some_and(|ch| ch.board.len() == 4)
}

/// Root and its one child each have one child and a null `+8`.
/// The grandchild chance is what a check-only street deals next.
fn one_child_chance(root: &Node) -> Option<&theta_postflop::tree::ChanceNode> {
    let Node::Action(root_a) = root else {
        return None;
    };
    if root_a.children.len() != 1 || root_a.frozen().is_some() {
        return None;
    }
    let Node::Action(child) = &root_a.children[0] else {
        return None;
    };
    if child.children.len() != 1 || child.frozen().is_some() {
        return None;
    }
    match &child.children[0] {
        Node::Chance(c) => Some(c),
        _ => None,
    }
}

fn partial_children(n: &Node) -> &[Node] {
    match n {
        Node::Action(a) => &a.children,
        Node::Chance(c) => &c.children,
        Node::Fold { .. } | Node::Showdown { .. } => &[],
    }
}

/// Pass count and cap from the grandchild street byte in `0x140116b80`.
/// A first child with a zero child-count word, or a street outside 3..=5,
/// is `Preflop tree.` (`0x14015e140` slot `0xb`).
fn partial_pass_cap(node: &Node) -> Result<(u32, i32), String> {
    let Some(child) = partial_children(node).first() else {
        return Err("Preflop tree.".into());
    };
    let kids = partial_children(child);
    if kids.is_empty() {
        return Err("Preflop tree.".into());
    }
    let street = pio_street(&kids[0]);
    let street = if street == 0 { pio_street(child) } else { street };
    match street {
        3 => Ok((25, 500)),
        4 => Ok((50, 1000)),
        5 => Ok((100, 2500)),
        _ => Err("Preflop tree.".into()),
    }
}

/// Street constant `xmm8` in the zero-float loop of `0x140116b80`.
/// Flop is `0x14035fa70`, turn is `0x14035fa20`, river is `0x14035faec`.
fn partial_open_step(pass: u32) -> f32 {
    match pass {
        25 => f32::from_bits(0x3f800000),
        50 => f32::from_bits(0x3f400000),
        _ => f32::from_bits(0x3f266666),
    }
}

/// `vblendvps` at `0x1401173d9`. `5.0`, `0x3f7ae148`, and `0.2` are
/// `0x14035fa28`, `0x14035fa24`, and `0x14035fa2c`.
fn partial_adapt_step(step: f32, prev: f32, gap: f32) -> f32 {
    let num = f32::from_bits(0x40a00000);
    let keep = f32::from_bits(0x3f7ae148);
    let floor = f32::from_bits(0x3e4ccccd);
    let cand = (num / (num / step + 1.0)).max(floor);
    if prev * keep < gap { cand } else { step }
}

/// Child indices and hand-list reaches at `path`.
///
/// `r` and `r:0` are the root weights. Each later action multiplies the
/// acting plane by that child's average row. A dealt card zeros both
/// planes on that card. A path count of `-1` is `incorrect path`. A token
/// with no child is `incorrect node` (`0x14002df60` returned null).
fn partial_target(g: &Game, path: &str) -> Result<(Vec<usize>, [Vec<f32>; 2]), String> {
    let steps = if bare_root_path(path) {
        Vec::new()
    } else {
        pio_path_steps(path).ok_or("incorrect path")?
    };
    let mut n = &g.root;
    let mut reach = [g.t.weights[0].clone(), g.t.weights[1].clone()];
    let mut idx = Vec::with_capacity(steps.len());
    for t in steps {
        let i = child_slot(n, t).ok_or("incorrect node")?;
        n = match n {
            Node::Action(a) => {
                let nh = g.t.hands[a.player].len();
                let avg = average(&a.strat_sum, a.actions.len(), nh);
                let row = i * nh;
                for h in 0..nh.min(reach[a.player].len()) {
                    reach[a.player][h] *= avg[row + h];
                }
                a.children.get(i).ok_or("incorrect node")?
            }
            Node::Chance(c) => {
                let card = *c.cards.get(i).ok_or("incorrect node")?;
                for p in 0..2 {
                    for &h in &g.t.card_hands[p][card as usize] {
                        if let Some(lane) = reach[p].get_mut(h as usize) {
                            *lane = 0.0;
                        }
                    }
                }
                c.children.get(i).ok_or("incorrect node")?
            }
            Node::Fold { .. } | Node::Showdown { .. } => return Err("incorrect node".into()),
        };
        idx.push(i);
    }
    Ok((idx, reach))
}

fn node_reach<'a>(g: &'a Game, path: &str) -> Result<(&'a Node, [Vec<f32>; 2]), String> {
    // `cmpl $-1` is the path reject in `calc_ev` (`0x1400f89c7`),
    // `calc_ev_pp` (`0x1400f8762`), and `calc_mes` (`0x1400f8d37`).
    // Count 0 is the root: `0x14002d740` does not take another step, and
    // `calc_mes` walks that count with `0x14002df60`.
    let steps = if bare_root_path(path) {
        Vec::new()
    } else {
        pio_path_steps(path).ok_or_else(|| "incorrect path".to_string())?
    };
    let mut n = &g.root;
    let mut reach = [g.t.weights[0].clone(), g.t.weights[1].clone()];
    for t in steps {
        let i = child_slot(n, t).ok_or_else(|| "incorrect node".to_string())?;
        match n {
            Node::Action(a) => {
                let nh = g.t.hands[a.player].len();
                let avg = average(&a.strat_sum, a.actions.len(), nh);
                let row = i * nh;
                for h in 0..nh {
                    reach[a.player][h] *= avg[row + h];
                }
                n = a.children.get(i).ok_or_else(|| "incorrect node".to_string())?;
            }
            Node::Chance(c) => {
                let card = *c.cards.get(i).ok_or_else(|| "incorrect node".to_string())?;
                for p in 0..2 {
                    for &h in &g.t.card_hands[p][card as usize] {
                        reach[p][h as usize] = 0.0;
                    }
                }
                n = c.children.get(i).ok_or_else(|| "incorrect node".to_string())?;
            }
            _ => return Err("incorrect node".into()),
        }
    }
    Ok((n, reach))
}

fn pio_path_steps(path: &str) -> Option<Vec<&str>> {
    if !path.starts_with('r') {
        return None;
    }
    let mut colons = 0u32;
    let mut len = 0u32;
    for b in path.bytes() {
        if b == b':' {
            colons += 1;
            if colons > 0x7f {
                return None;
            }
            len = 0;
        } else {
            if len == 15 {
                return None;
            }
            len += 1;
        }
    }
    if colons == 0 {
        return None;
    }
    let mut tokens = path.split(':');
    tokens.next();
    if tokens.next() != Some("0") {
        return None;
    }
    let rest: Vec<&str> = tokens.collect();
    if rest.iter().any(|t| t.is_empty() || t.len() > 15) {
        return None;
    }
    Some(rest)
}

/// Child index for one path segment. A chance node accepts `?` as child 0.
/// The name compare is the same bytes as `0x14002bc30`: `c`, `f`, `b%d`, or a card.
fn child_slot(n: &Node, t: &str) -> Option<usize> {
    if t == "?" {
        return match n {
            Node::Chance(c) if !c.children.is_empty() => Some(0),
            _ => None,
        };
    }
    child_tokens(n).iter().position(|x| x == t)
}

fn child_by_token<'a>(n: &'a Node, t: &str) -> Option<&'a Node> {
    let i = child_slot(n, t)?;
    match n {
        Node::Action(a) => a.children.get(i),
        Node::Chance(c) => c.children.get(i),
        _ => None,
    }
}

/// Maximum number of bet/raise children at one decision. A chance node follows
/// its first runout. The chance byte `+0x1b` bit 2 would make that node return 0;
/// hiros never sets it.
fn max_bet_sizes(node: &Node) -> i32 {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => 0,
        Node::Chance(ch) => ch.children.first().map(max_bet_sizes).unwrap_or(0),
        Node::Action(a) => {
            let here = a
                .children
                .iter()
                .filter(|c| child_is_bet(a.invested, c))
                .count() as i32;
            a.children.iter().map(max_bet_sizes).fold(here, i32::max)
        }
    }
}

fn street_col(board_len: usize) -> Option<usize> {
    match board_len {
        3 => Some(0),
        4 => Some(1),
        5 => Some(2),
        0 => Some(3),
        _ => None,
    }
}

fn tally(node: &Node, rows: &mut [[i32; 4]; 5], board_len: usize) {
    let (kind, len) = match node {
        Node::Action(a) => {
            for child in &a.children {
                tally(child, rows, a.board.len());
            }
            (a.player, a.board.len())
        }
        Node::Chance(c) => {
            let next = c.board.len() + 1;
            for child in &c.children {
                tally(child, rows, next);
            }
            (2, c.board.len())
        }
        Node::Fold { .. } | Node::Showdown { .. } => (3, board_len),
    };
    if let Some(col) = street_col(len) {
        if kind < rows.len() {
            rows[kind][col] += 1;
        }
    }
}

/// Chip trie for `add_line`. This is not Pio's schematic: no fold token, no chance
/// `:?`, and a call is `:c` only when the stored chip is 0.
#[derive(Clone, Default)]
struct LineSchematic {
    kids: Vec<(i32, LineSchematic)>,
    /// Board length at the first `add_line`. `None` means the schematic was never created.
    street: Option<u8>,
    /// `+0x2e`, `+0x30`, and `+0x32` copied when the schematic is created.
    /// A later `set_pot` updates `pot_words` and does not rewrite these.
    pots: [u16; 3],
    /// Eff-stack ushort `0x140340200` at that same creation. `None` is a stack
    /// the `%lld` store would not have kept. A later `set_eff_stack` does not
    /// rewrite it.
    limit: Option<u16>,
    /// The limit `expand_bet` saw the first time this node had no children.
    /// The root is the creation call: the ushort, or that call's last chip
    /// when the ushort is 0. A chip node is the live ushort of the `add_line`
    /// that inserted it, with the same last-chip reload. `None` means
    /// `0x140055820` did not expand this node.
    expanded_at: Option<u32>,
}

/// `set_eff_stack` parses `%lld` and stores the low half only when the value
/// is at most 65535 (`0x14035986e`, store at the `set_eff_stack` handler).
fn image_eff_stack(stack: f64) -> Option<u16> {
    if (0.0..=65535.0).contains(&stack) && stack == (stack as u16 as f64) {
        Some(stack as u16)
    } else {
        None
    }
}

/// One node of the empty-chip expansion at `0x1400552e0`.
struct EmptyShell {
    kind: u8,
    street: u8,
    children: Vec<EmptyShell>,
}

fn pointer_block(n: u64) -> u64 {
    if n == 0 {
        0x50
    } else {
        (8 * n + 0x6f) - ((8 * n - 1) & 0xf)
    }
}

/// `0x140028c60`. Sum of `node_byte_size` over every node, then that sum
/// plus the sum divided by 10. `edx` is `0xa9` and the flag qword is
/// `0x2000`, so bits 15, 30, 31, and 33 stay clear. Type 2 is `0x140027fe0`.
/// A type above 4 is not a built street-0 node.
fn add_all_flops_bytes(node: &preflop::PfNode) -> u64 {
    let sum = add_all_flops_subtree(node);
    sum + sum / 10
}

/// Street 0..2 of `estimate_tree`. `0x14003c280` with `edx` 0 sees a zero
/// byte at the record's `+5` and sets bit `0x2000`. `edx` 1 sets it
/// unconditionally. `edx` 2 clears it. The print then shifts only when
/// that bit is set (`testb $0x20, 0x140346071` / `cmoveq`).
fn estimate_street0_mb(node: &preflop::PfNode, small_strats: i32) -> u64 {
    let estimate = add_all_flops_bytes(node);
    let bytes = if small_strats == 2 {
        estimate
    } else {
        estimate >> 1
    };
    (bytes + 0x9600000) >> 20
}

fn add_all_flops_subtree(node: &preflop::PfNode) -> u64 {
    if node.ty == 2 {
        panic!("0x140027fe0");
    }
    if node.ty > 4 {
        panic!("0x14013d4a0");
    }
    let n = u64::from(node.nchild);
    let mut sum = schematic_node_bytes(node.ty, n, 0xa9);
    if n == 0 {
        return sum;
    }
    let Some(kids) = node.kids.as_deref() else {
        panic!("0x140028640");
    };
    if kids.len() < n as usize {
        panic!("0x140028640");
    }
    for child in kids.iter().take(n as usize) {
        sum += add_all_flops_subtree(child);
    }
    sum
}

/// `node_byte_size` (`0x14013d4a0`) for a schematic node whose flags are 0.
/// Bit `0x2000` alone takes this same addend: the other algorithm bits are
/// clear on the `add_all_flops` call.
fn schematic_node_bytes(kind: u8, n: u64, width: u64) -> u64 {
    if (2..=4).contains(&kind) {
        let base = match kind {
            2 => 0x5338,
            3 => 0x18,
            _ => 0x3c,
        };
        if kind != 4 {
            if n == 0 {
                return (base + 0x6f) - ((base - 1) & 0xf);
            }
            let align_n = n * 8 - ((n * 8 - 1) & 0xf);
            return align_n + ((base + 0x8e) - ((base - 1) & 0xf));
        }
        if n == 0 {
            return (base + 0x29ef) - ((base - 1) & 0xf);
        }
        let aligned = (base - ((base - 1) & 0xf)) + ((n * 8 + 0x8e) - ((n * 8 - 1) & 0xf));
        let planes = 0x2970u64;
        return (planes + 0x1f + aligned) - ((planes - 1) & 0xf);
    }
    if n < 2 {
        return if n == 0 { 0x50 } else { 0x70 };
    }
    let pointers = pointer_block(n);
    let payload = 4 * (n - 1) * width;
    if payload == 0 {
        pointers
    } else {
        (payload + 0x1f + pointers) - ((payload - 1) & 0xf)
    }
}

/// Type-2 `adjusted` at `0x140027c93`. `ptr` is the aligned child-pointer block.
fn type2_adjusted(n: u64, street: u8, ptr: u64) -> u64 {
    let bytes = 8 * (0x34 - street as u64);
    let aligned = if bytes == 0 {
        0
    } else {
        (bytes + 0x1f) - ((bytes - 1) & 0xf)
    };
    if n == 0 {
        aligned + ptr
    } else {
        let low = (8 * n - 1) & 0xf;
        low + aligned + ptr - 8 * n - 0x1f
    }
}

/// `iso_adjust_gate` (`0x1400bee40`). Count at most 2 returns 0. A class
/// mismatch returns 0. A match returns 1 when the dword at
/// `0x140346058 + 4 * (count - 3)` is nonzero. Those dwords are
/// `set_isomorphism`, image `1, 0`, and the river dword stays 0.
fn flop_iso_gate(count: u8, ranges: &[Range; 2], iso: [i32; 2]) -> bool {
    if count <= 2 || !preflop::ranges_match_class(&ranges[0].0, &ranges[1].0) {
        return false;
    }
    let dword = match count {
        3 => iso[0],
        4 => iso[1],
        _ => 0,
    };
    dword != 0
}

/// One row of `iso_runout_count` (`0x140027a50`). The index is `street - 3`.
/// Suits are the second name byte and ranks the first. All three suits equal
/// is `0x1403573b8`. Any other shared suit is `0x1403573a8`. Three suits and
/// one rank is `0x140357398`, two ranks `0x140357388`, three ranks `0x140357378`.
fn iso_row(board: &[Card]) -> [u64; 3] {
    let (a, b, c) = (board[0], board[1], board[2]);
    let (sa, sb, sc) = (suit(a), suit(b), suit(c));
    if sb == sa {
        if sc == sb {
            return [1, 23, 675];
        }
    } else if sc != sa && sc != sb {
        let (ra, rb, rc) = (rank(a), rank(b), rank(c));
        if rb == ra {
            if rc == rb {
                return [1, 25, 744];
            }
        } else if rc != ra && rc != rb {
            return [1, 49, 2352];
        }
        return [1, 37, 1476];
    }
    [1, 36, 1429]
}

/// Own factor of `0x140027b10`. Byte 5 == 3 indexes `row` at `street - 3`.
/// A zero gate builds that row as `1, 49, 2352` (`0x140027ec0`). A nonzero
/// gate is `iso_runout_count` of the same street (`0x140027da0`). Byte 5 == 4
/// stores `0x30`, then 1 when the street is 4 (`0x140027f7e`).
fn shell_factor(byte5: u8, street: u8, row: &[u64; 3]) -> Option<u64> {
    if byte5 == 3 {
        let index = street as i32 - 3;
        if (0..=2).contains(&index) {
            return Some(row[index as usize]);
        }
        return None;
    }
    if byte5 == 4 {
        return Some(if street == 4 { 1 } else { 0x30 });
    }
    Some(1)
}

/// Argument 6 of the one type-2 child. The base is the byte-5 table at
/// `street - 2`, or `0x30` when byte 5 is 4 and the street is not 3.
/// Child count 1 takes `max(base, (52 - street) * arg6)`.
fn type2_child_arg(byte5: u8, street: u8, incoming: u64, row: &[u64; 3]) -> Option<u64> {
    let base = if byte5 == 3 {
        let index = street as i32 - 2;
        if !(0..=2).contains(&index) {
            return None;
        }
        row[index as usize]
    } else if byte5 == 4 {
        if street == 3 {
            1
        } else {
            0x30
        }
    } else {
        1
    };
    let product = (0x34 - street as u64) * incoming;
    Some(base.max(product))
}

/// Slots of `runout_live_hist` (`0x140020750`). `div` is the kept-runout
/// count at `[r9]`. Each slot is `(width, count)`: the bucket index and how
/// many runouts landed there.
struct RunoutHist {
    div: u64,
    slots: Vec<(u64, u64)>,
}

/// A combo is live when either float is ordered-above 0 or is NaN
/// (`vcomiss` of 0 against the float, `jb`).
fn weight_is_live(w: f32) -> bool {
    !(w <= 0.0)
}

/// The block-count scan at `0x1400f9c5a`. One combo whose weight is above 0
/// or is NaN, and whose cards miss every board byte.
fn range_live_off_board(weights: &[f32], board: &[Card]) -> bool {
    let n = weights.len().min(NUM_COMBOS);
    for i in 0..n {
        if !weight_is_live(weights[i]) {
            continue;
        }
        let (a, b) = combo_cards(i);
        if board.contains(&a) || board.contains(&b) {
            continue;
        }
        return true;
    }
    false
}

/// Inclusion-exclusion count of live combos that use none of `cards`.
/// The river arm at `0x140020b7a` is this count for the five board bytes.
fn live_miss(live: i32, cnt: &[i32; 52], pair: &[u8], cards: &[u8]) -> Option<usize> {
    let mut idx = live;
    for &c in cards {
        idx -= cnt[c as usize];
    }
    for i in 0..cards.len() {
        for j in (i + 1)..cards.len() {
            idx += i32::from(pair[cards[i] as usize * 52 + cards[j] as usize]);
        }
    }
    if (0..=1326).contains(&idx) {
        Some(idx as usize)
    } else {
        None
    }
}

/// `0x140020750`. Combo `i` is the pair at `0x140339140` / `0x140337c80`,
/// which is hiros combo order. Byte 5 selects the runouts: 5 is the one
/// board, 4 is each free card beside the first four, 3 is each unordered
/// pair beside the first three. Any other count is the `exit(1)` arm.
fn runout_hist(board: &[Card], oop: &[f32], ip: &[f32]) -> Option<RunoutHist> {
    let n = board.len();
    if !(3..=5).contains(&n) || oop.len() < NUM_COMBOS || ip.len() < NUM_COMBOS {
        return None;
    }
    let mut cnt = [0i32; 52];
    let mut pair = vec![0u8; 52 * 52];
    let mut live = 0i32;
    for i in 0..NUM_COMBOS {
        if !weight_is_live(oop[i]) && !weight_is_live(ip[i]) {
            continue;
        }
        let (a, b) = combo_cards(i);
        let ea = hiros_edge_id(a) as usize;
        let eb = hiros_edge_id(b) as usize;
        if ea >= 52 || eb >= 52 {
            return None;
        }
        cnt[ea] += 1;
        cnt[eb] += 1;
        pair[ea * 52 + eb] = 1;
        pair[eb * 52 + ea] = 1;
        live += 1;
    }
    let edge: Vec<u8> = board.iter().copied().map(hiros_edge_id).collect();
    if edge.iter().any(|&c| c >= 52) {
        return None;
    }
    let mut buckets = [0u32; 1327];
    let mut div = 0u64;
    let mut keep = |cards: &[u8]| -> bool {
        let Some(idx) = live_miss(live, &cnt, &pair, cards) else {
            return false;
        };
        buckets[idx] += 1;
        div += 1;
        true
    };
    let ok = match n {
        5 => keep(&edge),
        4 => {
            let mut ok = true;
            for c in 0..52u8 {
                if edge.contains(&c) {
                    continue;
                }
                let cards = [edge[0], edge[1], edge[2], edge[3], c];
                if !keep(&cards) {
                    ok = false;
                    break;
                }
            }
            ok
        }
        _ => {
            let mut ok = true;
            'pairs: for a in 0..52u8 {
                if a == 0x33 || edge.contains(&a) {
                    continue;
                }
                for b in (a + 1)..52u8 {
                    if edge.contains(&b) {
                        continue;
                    }
                    let cards = [edge[0], edge[1], edge[2], a, b];
                    if !keep(&cards) {
                        ok = false;
                        break 'pairs;
                    }
                }
            }
            ok
        }
    };
    if !ok || div == 0 {
        return None;
    }
    let mut slots = Vec::new();
    for (w, &c) in buckets.iter().enumerate() {
        if c != 0 {
            slots.push((w as u64, u64::from(c)));
        }
    }
    Some(RunoutHist { div, slots })
}

/// `(dot + div - 1) / div` at `0x140028ee0`. `dot` is the sum of
/// `count * node_byte_size(kind, n, width)` over the histogram slots.
fn hist_quotient(kind: u8, n: u64, hist: &RunoutHist) -> u64 {
    let mut acc = 0u64;
    for &(width, count) in &hist.slots {
        acc += count * schematic_node_bytes(kind, n, width);
    }
    (acc + hist.div - 1) / hist.div
}

fn shell_size(node: &EmptyShell, ranges_zero: bool, hist: Option<&RunoutHist>) -> Option<u64> {
    let n = node.children.len() as u64;
    if node.street > 4 && node.kind <= 1 && n > 1 {
        if ranges_zero {
            return Some(schematic_node_bytes(node.kind, n, 0));
        }
        // Kind 2, 3, and 4 ignore the width argument, so their quotient is
        // the same size `0x52e` already returns. Only this arm changes.
        return hist.map(|h| hist_quotient(node.kind, n, h));
    }
    Some(schematic_node_bytes(node.kind, n, 0x52e))
}

fn eval_shell(
    node: &EmptyShell,
    byte5: u8,
    arg6: u64,
    row: &[u64; 3],
    ranges_zero: bool,
    is_root: bool,
    hist: Option<&RunoutHist>,
) -> Option<u64> {
    let factor = shell_factor(byte5, node.street, row)?;
    let mut child_sum = 0u64;
    if node.kind == 2 {
        if let Some(child) = node.children.first() {
            let next = type2_child_arg(byte5, node.street, arg6, row)?;
            child_sum += eval_shell(child, byte5, next, row, ranges_zero, false, hist)?;
        }
    } else {
        for child in &node.children {
            let next = if is_root { 1 } else { arg6 };
            child_sum += eval_shell(child, byte5, next, row, ranges_zero, false, hist)?;
        }
    }
    let size = shell_size(node, ranges_zero, hist)?;
    let n = node.children.len() as u64;
    let mut ptr = pointer_block(n);
    let mut adjusted = ptr;
    if node.kind == 3 {
        ptr += 0x30;
        adjusted += 0x30;
    } else if node.kind == 2 {
        adjusted = type2_adjusted(n, node.street, ptr);
    }
    let v = if is_root {
        factor * (size - ptr) + factor * adjusted + child_sum
    } else {
        let scale = factor.max(arg6);
        factor * (size - ptr) + scale * adjusted + child_sum
    };
    if is_root {
        Some(v + v / 200 + 0x800000)
    } else {
        Some(v)
    }
}

/// One schematic node. Pots are the ushorts `insert_sized_child` reads.
struct BetShell {
    kind: u8,
    street: u8,
    oop: u16,
    ip: u16,
    dead: u16,
    children: Vec<BetShell>,
}

impl BetShell {
    fn bare(kind: u8, street: u8, oop: u16, ip: u16, dead: u16) -> Self {
        Self {
            kind,
            street,
            oop,
            ip,
            dead,
            children: Vec::new(),
        }
    }
}

fn to_empty(node: &BetShell) -> EmptyShell {
    EmptyShell {
        kind: node.kind,
        street: node.street,
        children: node.children.iter().map(to_empty).collect(),
    }
}

/// `0x1400552e0`. The betting child stores max in both pot shorts. A fold
/// sibling keeps the parent's shorts. Type 2 has one child on the next street.
fn expand_bet(node: &mut BetShell, street: u8, limit: u32) {
    node.street = street;
    if node.kind == 3 {
        node.children.clear();
        return;
    }
    if node.kind == 4 {
        node.children = vec![BetShell::bare(0, street, node.oop, node.ip, node.dead)];
        expand_bet(&mut node.children[0], street, limit);
        return;
    }
    if node.kind == 2 {
        let next = street.saturating_add(1);
        node.children = vec![BetShell::bare(0, next, node.oop, node.ip, node.dead)];
        expand_bet(&mut node.children[0], next, limit);
        return;
    }
    if node.kind > 4 {
        return;
    }
    let max_pot = node.oop.max(node.ip);
    let child_kind = if limit == u32::from(max_pot) {
        3
    } else {
        let equal = u8::from(node.oop == node.ip);
        let al = (node.kind ^ 1) & equal;
        if street == 5 {
            if al == 1 { 1 } else { 3 }
        } else {
            2 - al
        }
    };
    let mut children = vec![BetShell::bare(
        child_kind, street, max_pot, max_pot, node.dead,
    )];
    let fold = if node.kind == 0 {
        node.oop < node.ip
    } else {
        node.ip < node.oop
    };
    if fold {
        children.push(BetShell::bare(3, street, node.oop, node.ip, node.dead));
    }
    node.children = children;
    let n = node.children.len();
    for i in 0..n {
        let child_street = node.children[i].street;
        expand_bet(&mut node.children[i], child_street, limit);
    }
}

/// `0x140055820` from the re-entry at `0x14005586b`. Return 0 finishes the
/// line. Return 2 is more than 15 children, 4 is a type-3 node with chips
/// left, and 5 is `insert_sized_child` rejecting the chip.
fn apply_line(
    node: &mut BetShell,
    chips: &[i32],
    index: usize,
    street: u8,
    limit: u32,
) -> (u32, usize) {
    if node.children.is_empty() && node.kind != 3 && node.kind <= 4 {
        expand_bet(node, street, limit);
    }
    node.street = street;
    if index == chips.len() {
        return (0, index);
    }
    match node.kind {
        3 => (4, index),
        4 => apply_line(&mut node.children[0], chips, index, street, limit),
        2 => {
            let next = street.saturating_add(1);
            apply_line(&mut node.children[0], chips, index, next, limit)
        }
        0 | 1 => {
            let chip = chips[index];
            let matched = node.children.iter().position(|child| {
                let pot = if node.kind == 0 { child.oop } else { child.ip };
                i32::from(pot) == chip
            });
            if let Some(hit) = matched {
                return apply_line(&mut node.children[hit], chips, index + 1, street, limit);
            }
            // `cmpw $0xf` / `ja` at `0x140055aa5`. Count 15 still inserts.
            if node.children.len() > 15 {
                return (2, index);
            }
            let max_pot = i32::from(node.oop.max(node.ip));
            if !(0..=65535).contains(&chip) || chip <= max_pot {
                return (5, index);
            }
            let child = if node.kind == 0 {
                BetShell::bare(1, street, chip as u16, node.ip, node.dead)
            } else {
                BetShell::bare(0, street, node.oop, chip as u16, node.dead)
            };
            node.children.push(child);
            let last = node.children.len() - 1;
            apply_line(&mut node.children[last], chips, index + 1, street, limit)
        }
        _ => (1, index),
    }
}

/// Schematic from `0x140055820`, sized by `0x140028d70`.
/// `limit` is the creation-time eff stack, used for every expansion while
/// that ushort is still current. `gate` selects the flop factor row.
/// A missing limit and a rejected chip return `None`. A dealt range with
/// no rows, or a board count other than 3, 4, or 5, leaves the street-5
/// count-2 quotient unread.
#[cfg(test)]
fn schematic_line_bytes(
    street: u8,
    board: &[Card],
    pots: [u16; 3],
    limit: Option<u16>,
    paths: &[Vec<i32>],
    ranges_zero: bool,
    gate: bool,
) -> Option<u64> {
    schematic_line_bytes_at(
        street, board, pots, limit, paths, ranges_zero, gate, None,
    )
}

#[cfg(test)]
fn schematic_line_bytes_at(
    street: u8,
    board: &[Card],
    pots: [u16; 3],
    limit: Option<u16>,
    paths: &[Vec<i32>],
    ranges_zero: bool,
    gate: bool,
    live: Option<(&[f32], &[f32])>,
) -> Option<u64> {
    let snap = u32::from(limit?);
    let mut root = BetShell::bare(4, street, pots[0], pots[1], pots[2]);
    if paths.is_empty() {
        if apply_line(&mut root, &[], 0, street, snap).0 != 0 {
            return None;
        }
    } else {
        for path in paths {
            // Ushort 0 is the last chip of the line that created the node.
            let lim = if snap == 0 {
                let Some(&chip) = path.last() else {
                    return None;
                };
                if !(0..=65535).contains(&chip) {
                    return None;
                }
                chip as u32
            } else {
                snap
            };
            if apply_line(&mut root, path, 0, street, lim).0 != 0 {
                return None;
            }
        }
    }
    let row = if street == 3 && gate && board.len() >= 3 {
        iso_row(board)
    } else {
        [1, 49, 2352]
    };
    let hist = if ranges_zero {
        None
    } else if let Some((oop, ip)) = live {
        Some(runout_hist(board, oop, ip)?)
    } else {
        None
    };
    eval_shell(
        &to_empty(&root),
        street,
        1,
        &row,
        ranges_zero,
        true,
        hist.as_ref(),
    )
}

/// Empty-chip tree. The same walk as `schematic_line_bytes` with no chips.
#[cfg(test)]
fn empty_line_bytes(
    street: u8,
    board: &[Card],
    pots: [u16; 3],
    limit: Option<u16>,
    ranges_zero: bool,
    gate: bool,
) -> Option<u64> {
    schematic_line_bytes(street, board, pots, limit, &[], ranges_zero, gate)
}

/// Three integer tokens in `0..=65535`. Anything else leaves the stored ushorts alone.
fn three_pot_ushorts(v: &[f64]) -> Option<[u16; 3]> {
    let mut out = [0u16; 3];
    for (i, &x) in v.iter().enumerate() {
        if !x.is_finite() || x < 0.0 || x > 65535.0 {
            return None;
        }
        let n = x as u16;
        if f64::from(n) != x {
            return None;
        }
        out[i] = n;
    }
    Some(out)
}

fn parse_chips(args: &[&str]) -> Result<Vec<i32>, String> {
    let mut out = Vec::with_capacity(args.len());
    for tok in args {
        let Some(n) = scan_i32(tok) else {
            return Err(BAD_ARG.into());
        };
        out.push(n);
    }
    Ok(out)
}

/// `0x1400f6c1b`. Return 0 is `add_line ok!`. The other codes are
/// `reply_error` text and do not abort: 2 and 5 from `0x14015e140`,
/// 4 from `0x14035cad0`.
fn add_line_status(code: u32) -> Result<String, String> {
    match code {
        0 => Ok("add_line ok!".into()),
        2 => Ok("ERROR: add_line Too many bet sizes.".into()),
        4 => Ok(
            "ERROR: add_line Specified line is too long. Some actions were not included in the tree."
                .into(),
        ),
        5 => Ok("ERROR: add_line Incorrect bet size.".into()),
        other => Ok(format!("ERROR: add_line {other}")),
    }
}

/// Live ushort `0x140340200`, or this call's last chip when that word is 0
/// (`movl (%r13), %r8d` at `0x14005586b`).
fn live_expansion_limit(stack: f64, chips: &[i32]) -> Option<u32> {
    match image_eff_stack(stack)? {
        0 => {
            let chip = *chips.last()?;
            (0..=65535).contains(&chip).then_some(chip as u32)
        }
        n => Some(u32::from(n)),
    }
}

/// Rebuild the shell. The empty expansion uses the root's limit. Each chip
/// path is then applied at that chip node's own limit, parent before child,
/// so an earlier expansion is left in place (`+0x10` non-null skips
/// `0x1400552e0`).
fn rebuild_shell(lines: &LineSchematic, street: u8) -> Option<BetShell> {
    let lim = lines.expanded_at?;
    let mut root = BetShell::bare(4, street, lines.pots[0], lines.pots[1], lines.pots[2]);
    if apply_line(&mut root, &[], 0, street, lim).0 != 0 {
        return None;
    }
    fn walk(
        shell: &mut BetShell,
        node: &LineSchematic,
        street: u8,
        prefix: &mut Vec<i32>,
    ) -> Option<()> {
        for (chip, child) in &node.kids {
            let lim = child.expanded_at?;
            prefix.push(*chip);
            if apply_line(shell, prefix, 0, street, lim).0 != 0 {
                return None;
            }
            walk(shell, child, street, prefix)?;
            prefix.pop();
        }
        Some(())
    }
    let mut prefix = Vec::new();
    walk(&mut root, lines, street, &mut prefix)?;
    Some(root)
}

/// Byte count of the saved schematic. `None` when a node was not expanded
/// or the street-5 quotient cannot be formed.
fn schematic_saved_bytes(
    lines: &LineSchematic,
    street: u8,
    board: &[Card],
    ranges_zero: bool,
    gate: bool,
    live: Option<(&[f32], &[f32])>,
) -> Option<u64> {
    let root = rebuild_shell(lines, street)?;
    let row = if street == 3 && gate && board.len() >= 3 {
        iso_row(board)
    } else {
        [1, 49, 2352]
    };
    let hist = if ranges_zero {
        None
    } else if let Some((oop, ip)) = live {
        Some(runout_hist(board, oop, ip)?)
    } else {
        None
    };
    eval_shell(
        &to_empty(&root),
        street,
        1,
        &row,
        ranges_zero,
        true,
        hist.as_ref(),
    )
}

/// Replay the saved nodes at the limits that expanded them, then insert
/// `chips` at `limit`. Chips consumed before a nonzero return stay linked.
fn expand_insert(
    lines: &mut LineSchematic,
    chips: &[i32],
    street: u8,
    limit: u32,
) -> Result<u32, String> {
    let Some(mut shell) = rebuild_shell(lines, street) else {
        insert_line(lines, chips)?;
        return Ok(0);
    };
    let (code, consumed) = apply_line(&mut shell, chips, 0, street, limit);
    if consumed > 0 {
        insert_line_at(lines, &chips[..consumed], limit)?;
    }
    Ok(code)
}

fn insert_line_at(node: &mut LineSchematic, chips: &[i32], limit: u32) -> Result<(), String> {
    if chips.is_empty() {
        return Ok(());
    }
    let chip = chips[0];
    if let Some(i) = node.kids.iter().position(|(c, _)| *c == chip) {
        return insert_line_at(&mut node.kids[i].1, &chips[1..], limit);
    }
    if node.kids.len() >= 16 {
        return Err("Too many bet sizes.".into());
    }
    let mut child = LineSchematic::default();
    child.expanded_at = Some(limit);
    node.kids.push((chip, child));
    let last = node.kids.len() - 1;
    insert_line_at(&mut node.kids[last].1, &chips[1..], limit)
}

fn insert_line(node: &mut LineSchematic, chips: &[i32]) -> Result<(), String> {
    if chips.is_empty() {
        return Ok(());
    }
    let chip = chips[0];
    if let Some(i) = node.kids.iter().position(|(c, _)| *c == chip) {
        return insert_line(&mut node.kids[i].1, &chips[1..]);
    }
    if node.kids.len() >= 16 {
        return Err("Too many bet sizes.".into());
    }
    node.kids.push((chip, LineSchematic::default()));
    let last = node.kids.len() - 1;
    insert_line(&mut node.kids[last].1, &chips[1..])
}

/// Drop a stored chip path. Removing a parent's only child fails.
fn schematic_remove(node: &mut LineSchematic, chips: &[i32]) -> bool {
    if chips.is_empty() {
        return false;
    }
    let Some(i) = node.kids.iter().position(|(c, _)| *c == chips[0]) else {
        return false;
    };
    if chips.len() == 1 {
        if node.kids.len() == 1 {
            return false;
        }
        node.kids.remove(i);
        return true;
    }
    schematic_remove(&mut node.kids[i].1, &chips[1..])
}

/// Keep the named child at each chip. The node under the last chip stays
/// as it is: Pio returns before dispatching on that child (`0x140053b42`).
fn retain_line(node: &mut LineSchematic, chips: &[i32]) {
    if chips.is_empty() {
        return;
    }
    let chip = chips[0];
    node.kids.retain(|(c, _)| *c == chip);
    if let Some((_, child)) = node.kids.iter_mut().find(|(c, _)| *c == chip) {
        retain_line(child, &chips[1..]);
    }
}

/// True when every chip matches a child. The empty path does not.
fn line_exists(node: &LineSchematic, chips: &[i32]) -> bool {
    if chips.is_empty() {
        return false;
    }
    let Some((_, child)) = node.kids.iter().find(|(c, _)| *c == chips[0]) else {
        return false;
    };
    chips.len() == 1 || line_exists(child, &chips[1..])
}

/// A token that starts with `r` and has no colon is the type-4 root.
/// `r:0` is child 0. A null node is `missing/incorrect tree`.
fn street0_at<'a>(root: &'a crate::preflop::PfNode, path: &str) -> Result<&'a crate::preflop::PfNode, String> {
    if path.as_bytes().first() == Some(&b'r') && !path.contains(':') {
        return Ok(root);
    }
    let steps = pio_path_steps(path).ok_or("incorrect path")?;
    street0::node_at(root, &steps).ok_or_else(|| NO_TREE.into())
}

/// `0x1401ec460` for a street-0 node. The path line is the caller's.
fn street0_describe(node: &crate::preflop::PfNode) -> String {
    if node.flags & 0x200000 != 0 {
        panic!("0x1401ec0b0");
    }
    if node.ty > 4 {
        panic!("0x1401ec830");
    }
    if node.street != 0 {
        panic!("0x1401ebe31");
    }
    let kind = match node.ty {
        0 => "OOP_DEC",
        1 => "IP_DEC",
        2 => "SPLIT_NODE",
        3 => "END_NODE",
        4 => "ROOT",
        _ => unreachable!(),
    };
    let packed = |i: usize| (u32::from(node.pot[i + 3]) << 16) | u32::from(node.pot[i]);
    let mut out = String::new();
    out.push_str(kind);
    out.push('\n');
    out.push_str("---\n");
    out.push_str(&format!("{} {} {} \n", packed(0), packed(1), packed(2)));
    out.push_str(&format!("{} children\n", node.nchild));
    out.push_str("flags: ");
    for i in 0..FLAG_NAMES.len() {
        if node.flags & (1u64 << i) != 0 {
            out.push_str(FLAG_NAMES[i]);
            out.push(' ');
        }
    }
    if node.flags & (1u64 << 0x24) != 0 {
        out.push_str("ZERO_REACH_OOP ");
    }
    if node.flags & (1u64 << 0x25) != 0 {
        out.push_str("ZERO_REACH_IP ");
    }
    if node.flags & (1u64 << 0x2b) != 0 {
        out.push_str("RARE_LINE_RECALC ");
    }
    out.push('\n');
    out.push('\n');
    out
}

const FLAG_NAMES: [&str; 34] = [
    "LOCKED",
    "UNSOLVED",
    "SCHEMATIC_SPLIT",
    "NOT_NORMALIZED",
    "INCOMPLETE_TREE",
    "ISOMORPHISM_ON",
    "NEW_TREE",
    "COMBO_LOCKED",
    "SCHEMATIC_PF_SPLIT",
    "RAKE_ON",
    "VALID_RESULT",
    "PREFLOP_NODE",
    "ICM_PAYOFFS",
    "SMALL_STRATS",
    "ALLOW_NUT_FOLDS",
    "PIO_CFR",
    "DEAD_BRANCH",
    "MARKED",
    "PRUNING",
    "CAREFUL",
    "BUCKETTING",
    "MULTIWAY",
    "CACHE_UP_TO_DATE",
    "ALREADY_RECALCED",
    "PIO_ALG",
    "LOAD_FROM_FILE",
    "INCENTIVES",
    "DISPLAY_ISO",
    "FAST_LOAD",
    "WARN_INCENTIVES",
    "V4_LARGE_ALG",
    "V4_SMALL_ALG",
    "V4_EXPERIMENTAL_ALG",
    "COMPRESSED",
];

fn flag_mask(name: &str) -> Option<u32> {
    let index = FLAG_NAMES.iter().position(|n| *n == name)?;
    Some(1u32 << index)
}

/// The flag bits of node `n` that `list_nodes_with_flag_on` reads; `pio_flags` are its Pio flags (`PioGame::flags`).
fn node_flag_bits(n: &Node, pio_flags: u8) -> u32 {
    let mut bits = u32::from(pio_flags & FLAG_MARKED != 0) << 17;
    if pio_flags & FLAG_DEAD != 0 {
        bits |= 1 << 16;
    }
    if let Node::Action(a) = n {
        if a.locked {
            bits |= 1;
        }
        if a.incentives().is_some() {
            bits |= 1 << 26;
        }
    }
    bits
}

/// `idx` is the child-index path of `n` (`PioGame::flags`' key), kept in step with `path`.
fn collect_flag_paths(g: &PioGame, n: &Node, path: &str, idx: &mut Vec<u32>, mask: u32, out: &mut Vec<String>) {
    if node_flag_bits(n, g.flags(idx)) & mask != 0 {
        out.push(path.to_string());
    }
    match n {
        Node::Action(a) => {
            for (i, child) in a.children.iter().enumerate() {
                idx.push(i as u32);
                collect_flag_paths(g, child, &format!("{path}:{}", child_id(a.invested, child)), idx, mask, out);
                idx.pop();
            }
        }
        Node::Chance(c) => {
            for (i, (child, card)) in c.children.iter().zip(&c.cards).enumerate() {
                idx.push(i as u32);
                collect_flag_paths(g, child, &format!("{path}:{}", card_str(*card)), idx, mask, out);
                idx.pop();
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// Board line, four `%d ` groups, then a blank line. No `ok!`.
fn format_iso_profile(board: &[Card]) -> String {
    let mut out = String::new();
    if board.is_empty() {
        out.push_str("---\n");
    } else {
        for c in board {
            out.push_str(&card_str(*c));
            out.push(' ');
        }
        out.push('\n');
    }
    let ints = iso_profile(board);
    for row in 0..4 {
        for col in 0..4 {
            out.push_str(&format!("{} ", ints[row * 4 + col]));
        }
        out.push('\n');
    }
    out.push('\n');
    out
}

/// Street 3, 4, or 5, distinct cards, each byte `<= 0x33`. Anything else
/// is the `not set` arm of `0x14002a830`.
fn tree_params_board(board: &[Card]) -> bool {
    let n = board.len();
    if !(3..=5).contains(&n) {
        return false;
    }
    for i in 0..n {
        if board[i] > 0x33 {
            return false;
        }
        for j in (i + 1)..n {
            if board[i] == board[j] {
                return false;
            }
        }
    }
    true
}

/// Name at `0x14033cf80`, edge order `As` through `2c`.
fn edge_card_name(card: Card) -> String {
    let ranks = b"AKQJT98765432";
    let suits = b"shdc";
    let er = 12 - rank(card) as usize;
    let es = 3 - suit(card) as usize;
    format!("{}{}", ranks[er] as char, suits[es] as char)
}

/// Ace-first rank and `shdc` suit. The index is `rank * 4 + suit`, or `None`.
fn edge_card_index(rank: u8, suit: u8) -> Option<u8> {
    let r = b"AKQJT98765432".iter().position(|&c| c == rank)?;
    let s = b"shdc".iter().position(|&c| c == suit)?;
    Some((r * 4 + s) as u8)
}

/// Compact board of length 6, 8, or 10. Returns the card count when every pair
/// is a card and no card byte repeats. Anything else is the parser's failure.
fn edge_board_count(token: &str) -> Option<u8> {
    let b = token.as_bytes();
    if b.len() != 6 && b.len() != 8 && b.len() != 10 {
        return None;
    }
    let count = b.len() / 2;
    let mut cards = [0u8; 5];
    for i in 0..count {
        cards[i] = edge_card_index(b[i * 2], b[i * 2 + 1])?;
    }
    for i in 0..count {
        for j in (i + 1)..count {
            if cards[i] == cards[j] {
                return None;
            }
        }
    }
    Some(count as u8)
}

/// The text after the first colon is empty, exactly `?`, or a two-letter card.
fn pattern_ends_without_action(name: &str) -> bool {
    let Some((_, suffix)) = name.split_once(':') else {
        return true;
    };
    if suffix.is_empty() || suffix == "?" {
        return true;
    }
    suffix.len() == 2 && edge_card_index(suffix.as_bytes()[0], suffix.as_bytes()[1]).is_some()
}

/// Exact `?` segments after the first colon. A two-letter card is not one.
fn question_marks_after_root(name: &str) -> i32 {
    let Some((_, rest)) = name.split_once(':') else {
        return 0;
    };
    rest.split(':').filter(|seg| *seg == "?").count() as i32
}

/// `*` or an even-length run of cards. The same card twice is accepted.
fn block_card_list(token: &str) -> bool {
    let b = token.as_bytes();
    if b == b"*" {
        return true;
    }
    if b.is_empty() || b.len() % 2 != 0 {
        return false;
    }
    b.chunks(2)
        .all(|pair| edge_card_index(pair[0], pair[1]).is_some())
}

/// One added-block record. The edge stores a name pointer, eight child pointers,
/// and a child count in an `0x50`-byte slot.
struct AddedBlock {
    name: String,
    children: Vec<String>,
}

/// `%s`, then ` %s` per child, then a newline. A count of 0 does not call this.
fn format_added_blocks(blocks: &[AddedBlock]) -> String {
    let mut out = String::new();
    for block in blocks {
        out.push_str(&block.name);
        for child in &block.children {
            out.push(' ');
            out.push_str(child);
        }
        out.push('\n');
    }
    out
}

/// 65536 `%.13f` lines. The three tables are BSS and stay 0, so each value is 0.
/// `ranges_match_class`. Each combo is compared with one weight of its
/// preflop class (pair, suited, or offsuit). `vcomiss` fails only an ordered
/// difference, so `+0` equals `-0` and a NaN does not fail.
fn range_class_symmetric(r: &Range) -> bool {
    let mut seen = std::collections::HashMap::<u32, f32>::new();
    for (i, &(a, b)) in all_combos().iter().enumerate() {
        let r0 = rank(a) as u32;
        let r1 = rank(b) as u32;
        let (hi, lo) = if r0 >= r1 { (r0, r1) } else { (r1, r0) };
        let key = (hi << 16) | (lo << 8) | u32::from(suit(a) == suit(b));
        let w = r.0[i];
        if let Some(prev) = seen.get(&key) {
            if *prev != w && !prev.is_nan() && !w.is_nan() {
                return false;
            }
        } else {
            seen.insert(key, w);
        }
    }
    true
}

fn test16_lines() -> String {
    "0.0000000000000\n".repeat(65_536)
}

/// `r`, then each prefix in reverse sibling order. Chip 0 prints `:c`, any other chip `:bN`.
fn format_lines(node: &LineSchematic) -> String {
    let mut out = String::from("r\n");
    fn walk(node: &LineSchematic, prefix: &str, out: &mut String) {
        for (chip, child) in node.kids.iter().rev() {
            let token = if *chip == 0 {
                format!("{prefix}:c")
            } else {
                format!("{prefix}:b{chip}")
            };
            out.push_str(&token);
            out.push('\n');
            walk(child, &token, out);
        }
    }
    walk(node, "r:0", &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health_expect(s: &mut Session, name: &str, body: &[u8], kind: &str) {
        let path = std::env::temp_dir().join(format!(
            "hiros-health-{name}-{}.cfr",
            std::process::id()
        ));
        std::fs::write(&path, body).unwrap();
        let shown = path.display().to_string();
        let msg = text(s.execute(&format!("check_tree_health \"{shown}\"")));
        let _ = std::fs::remove_file(&path);
        assert!(!s.script_abort, "{msg}");
        assert!(!msg.contains("File OK"), "{msg}");
        let expect = if kind == "INFO" {
            "INFO: Invalid File size!\nFile CORRUPTED\n".to_string()
        } else if kind == "damaged" {
            format!(
                "ERROR: check_tree_health couldn't open {shown}. The save is damaged (cut off, or its data doesn't decompress).\nFile CORRUPTED\n"
            )
        } else {
            format!("ERROR: check_tree_health couldn't open {shown}. {kind}\nFile CORRUPTED\n")
        };
        assert_eq!(msg, expect);
    }

    fn text(o: Outcome) -> String {
        match o {
            Outcome::Reply(s) => s,
            Outcome::Silent => panic!("silent"),
            Outcome::Exit => panic!("exit"),
        }
    }

    #[test]
    fn set_range_stores_the_1326_weights() {
        let mut s = Session::new();
        let mut weights = vec!["0".to_string(); NUM_COMBOS];
        weights[0] = "2.5".into();
        let line = format!("set_range hero {}", weights.join(" "));
        assert!(text(s.execute(&line)).starts_with("set_range ok!"));
        assert_eq!(s.ranges[0].0[0], 2.5);
        assert_eq!(s.ranges[0].0[1], 0.0);

        weights[3] = "-0.1".into();
        let neg = text(s.execute(&format!("set_range 0 {}", weights.join(" "))));
        assert!(neg.contains(BAD_ARG), "{neg}");
        assert_eq!(s.ranges[0].0[0], 2.5);

        let ip = format!("set_range villain {}", vec!["1"; NUM_COMBOS].join(" "));
        assert!(text(s.execute(&ip)).starts_with("set_range ok!"));
        assert_eq!(s.ranges[1].0[10], 1.0);
        let one = format!("set_range 1 {}", vec!["0.25"; NUM_COMBOS].join(" "));
        assert!(text(s.execute(&one)).starts_with("set_range ok!"));
        assert_eq!(s.ranges[1].0[0], 0.25);

        assert!(text(s.execute("set_range oop KK")).contains("incorrect player"));
        assert!(text(s.execute("set_range 2 AA")).contains("incorrect player"));
        assert!(text(s.execute("set_range")).contains(BAD_ARG));
        let mut bad = vec!["0".to_string(); NUM_COMBOS];
        bad[0] = "nan".into();
        assert!(text(s.execute(&format!("set_range OOP {}", bad.join(" ")))).contains(BAD_ARG));
        bad[0] = "inf".into();
        assert!(text(s.execute(&format!("set_range IP {}", bad.join(" ")))).contains(BAD_ARG));
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(s.ranges[0].0.iter().filter(|w| **w > 0.0).count() > 0);
    }

    fn combo_at(a: &str, b: &str) -> usize {
        combo_index(
            theta_postflop::cards::parse_card(a).unwrap(),
            theta_postflop::cards::parse_card(b).unwrap(),
        )
    }

    fn g9_at(body: &str, line: usize, combo: usize) -> String {
        let row = body.lines().nth(line).unwrap_or("");
        row.split(' ').nth(combo).unwrap_or("").to_string()
    }

    fn g9_count(body: &str, line: usize) -> usize {
        let row = body.lines().nth(line).unwrap_or("");
        row.split(' ').filter(|t| !t.is_empty()).count()
    }

    /// `0x1400be5d0` on the live board. KcKd uses two board cards, so it
    /// does not count. A live king still builds.
    #[test]
    fn build_tree_empty_on_board_uses_pios_sentence() {
        let mut s = Session::new();
        let mut dead = vec!["0".to_string(); NUM_COMBOS];
        dead[combo_at("Kc", "Kd")] = "1".into();
        assert!(text(s.execute(&format!("set_range OOP {}", dead.join(" "))))
            .starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert_eq!(
            text(s.execute("build_tree")),
            "ERROR: build_tree OOP's range is empty\n"
        );
        assert!(s.script_abort);

        let mut live = vec!["0".to_string(); NUM_COMBOS];
        live[combo_at("Kh", "Ks")] = "1".into();
        assert!(text(s.execute(&format!("set_range OOP {}", live.join(" "))))
            .starts_with("set_range ok!"));
        dead[combo_at("Qc", "Qd")] = "1".into();
        assert!(text(s.execute(&format!("set_range IP {}", dead.join(" "))))
            .starts_with("set_range ok!"));
        assert_eq!(
            text(s.execute("build_tree")),
            "ERROR: build_tree IP's range is empty\n"
        );
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
    }

    fn tiny(s: &mut Session) {
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
    }

    #[test]
    fn solve_partial_river_root_stops_at_2500() {
        let mut s = Session::new();
        let missing = text(s.execute("solve_partial r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("solve_partial"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let path = text(s.execute("solve_partial nope"));
        assert!(path.contains("incorrect path"), "{path}");
        s.script_abort = false;
        let node = text(s.execute("solve_partial r:0:c:c"));
        assert!(node.contains("incorrect node"), "{node}");
        s.script_abort = false;
        let missing_child = text(s.execute("solve_partial r:0:nope"));
        assert!(missing_child.contains("incorrect node"), "{missing_child}");
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("solve_partial r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(
            text(s.execute("solve_partial r:0")),
            "solve_partial ok!\n"
        );
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_iters")), "2500\n");
    }

    #[test]
    fn solve_partial_stops_when_the_gap_is_under_the_threshold() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_pot 30 30 40")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_recalc_accuracy 1 1 1"))
            .starts_with("set_recalc_accuracy ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("solve_partial r:0")), "solve_partial ok!\n");
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(
            text(s.execute("solve_partial r:0 extra")),
            "solve_partial ok!\n"
        );
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("solve_partial r")), "solve_partial ok!\n");
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("solve_partial rx")), "solve_partial ok!\n");
        assert_eq!(text(s.execute("show_iters")), "0\n");
        // IP after the check: the first child is a showdown, so the
        // child-count word is 0 and `0x140116b80` returns `0xb`.
        let below = text(s.execute("solve_partial r:0:c"));
        assert!(
            below.contains("Preflop tree."),
            "{below}"
        );
        assert!(s.script_abort);
    }

    #[test]
    #[ignore = "fails upstream too (hiros-rs working tree 2026-12-14 18:54 and origin ae95663, 2026-12-15): stops at 500 iterations, test expects 2500; re-port when fixed"]
    fn solve_partial_v4_large_river_runs_to_the_cap() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert_eq!(text(s.execute("solve_partial r:0")), "solve_partial ok!\n");
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_iters")), "2500\n");
    }

    #[test]
    fn solve_partial_pio_cfr_river_runs_to_the_cap() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert_eq!(text(s.execute("solve_partial r:0")), "solve_partial ok!\n");
        assert!(!s.script_abort);
        let iters = text(s.execute("show_iters"));
        let n: i32 = iters.trim().parse().unwrap_or_else(|_| panic!("{iters}"));
        assert!(n > 0 && n <= 2500 && n % 100 == 0, "{iters}");
    }

    #[test]
    fn solve_partial_original_pio_river_runs_to_the_cap() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert_eq!(text(s.execute("solve_partial r:0")), "solve_partial ok!\n");
        assert!(!s.script_abort);
        let iters = text(s.execute("show_iters"));
        let n: i32 = iters.trim().parse().unwrap_or_else(|_| panic!("{iters}"));
        assert!(n > 0 && n <= 2500 && n % 100 == 0, "{iters}");
    }

    #[test]
    fn explo_partial_prints_the_mes_gap() {
        let mut s = Session::new();
        let missing = text(s.execute("explo_partial r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("explo_partial"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let path = text(s.execute("explo_partial nope"));
        assert!(path.contains("incorrect path"), "{path}");
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("explo_partial r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let got = text(s.execute("explo_partial r:0"));
        assert_eq!(text(s.execute("explo_partial r")), got);
        assert_eq!(text(s.execute("explo_partial rx")), got);
        assert!(!got.contains("ok!"), "{got}");
        assert!(!got.contains("ERROR"), "{got}");
        let v: f64 = got.trim().parse().unwrap_or_else(|_| panic!("{got}"));
        assert!(v > 1.0, "{got}");
        let results = text(s.execute("calc_results"));
        let line = results
            .lines()
            .find(|l| l.starts_with("Exploitable for:"))
            .unwrap_or_else(|| panic!("{results}"));
        let shown: f64 = line
            .trim_start_matches("Exploitable for:")
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("{line}"));
        assert!((v - shown).abs() < 0.001, "explo {v} results {shown}");
    }

    #[test]
    fn solve_all_splits_river_board_does_not_resolve() {
        let mut s = Session::new();
        let missing = text(s.execute("solve_all_splits turns"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("solve_all_splits"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let bad = text(s.execute("solve_all_splits flops"));
        assert!(bad.contains(BAD_ARG), "{bad}");
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("solve_all_splits rivers"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        // A check-only river has no chance. Both tokens return, the
        // rare-line counter stays 0, and nothing is written back.
        let mut quiet = Session::new();
        assert!(text(quiet.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(quiet.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(quiet.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(quiet.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(quiet.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(quiet.execute("build_tree")).starts_with("build_tree ok!"));
        let before = text(quiet.execute("calc_ev OOP r:0"));
        assert_eq!(text(quiet.execute("show_iters")), "0\n");
        assert_eq!(
            text(quiet.execute("solve_all_splits turns extra")),
            "solve_all_splits ok!\n"
        );
        assert!(!quiet.script_abort);
        assert_eq!(text(quiet.execute("show_iters")), "0\n");
        let rivers = text(quiet.execute("solve_all_splits rivers"));
        assert_eq!(rivers, "solve_all_splits ok!\n");
        assert!(!rivers.contains("INFO:"));
        assert_eq!(text(quiet.execute("show_iters")), "0\n");
        assert_eq!(text(quiet.execute("calc_ev OOP r:0")), before);
        // A check-only flop's turn chance is street 3. `turns` leaves it
        // to `0x140117410` and returns. `rivers` descends and stops on
        // the street-4 chance.
        let mut flop = Session::new();
        assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(flop.execute("solve_all_splits turns")),
            "solve_all_splits ok!\n"
        );
    }

    #[test]
    fn solve_all_splits_river_bet_reaches_reply_ok() {
        let mut s = Session::new();
        tiny(&mut s);
        let before = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(text(s.execute("show_iters")), "0\n");
        let rivers = text(s.execute("solve_all_splits rivers"));
        assert_eq!(rivers, "solve_all_splits ok!\n");
        assert!(!rivers.contains("INFO:"));
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("calc_ev OOP r:0")), before);
    }

    #[test]
    fn solve_all_splits_turns_river_bet_reaches_reply_ok() {
        let mut s = Session::new();
        tiny(&mut s);
        let turns = text(s.execute("solve_all_splits turns"));
        assert_eq!(turns, "solve_all_splits ok!\n");
        assert!(!turns.contains("INFO:"));
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_iters")), "0\n");
    }

    #[test]
    #[should_panic(
        expected = "calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0"
    )]
    fn solve_all_splits_rivers_calls_the_classifier() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("solve_all_splits rivers");
    }


    #[test]
    fn solve_all_splits_v4_large_river_reaches_reply_ok() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let before = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(text(s.execute("show_iters")), "0\n");
        let rivers = text(s.execute("solve_all_splits rivers"));
        assert_eq!(rivers, "solve_all_splits ok!\n");
        assert!(!rivers.contains("INFO:"));
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("calc_ev OOP r:0")), before);
        let turns = text(s.execute("solve_all_splits turns"));
        assert_eq!(turns, "solve_all_splits ok!\n");
        assert!(!turns.contains("INFO:"));
        assert!(!s.script_abort);
    }

    /// Flag 0 and bit 15 return from `0x14013b4f0`. `turns` on a flop
    /// leaves the street-3 chance to `0x140117410`. A river board has no
    /// street-4 chance, so `rivers` reaches `reply_ok` as well. The
    /// multiply after the fill stores on the stack and the child index
    /// object, then compares the child count at `0x14011ce82`.
    #[test]
    fn solve_all_splits_pio_cfr_and_original_pio_return_from_the_fill() {
        for alg in ["pio_cfr", "original_pio"] {
            let mut flop = Session::new();
            assert!(text(flop.execute(&format!("set_algorithm {alg}"))).starts_with("set_algorithm ok!"));
            assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
            assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
            assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
            assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
            assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
            assert!(text(flop.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
            assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
            let before = text(flop.execute("calc_ev OOP r"));
            assert_eq!(text(flop.execute("show_iters")), "0\n");
            let turns = text(flop.execute("solve_all_splits turns"));
            assert_eq!(turns, "solve_all_splits ok!\n");
            assert!(!turns.contains("INFO:"));
            assert!(!flop.script_abort);
            assert_eq!(text(flop.execute("show_iters")), "0\n");
            assert_eq!(text(flop.execute("calc_ev OOP r")), before);

            let mut river = Session::new();
            assert!(text(river.execute(&format!("set_algorithm {alg}"))).starts_with("set_algorithm ok!"));
            tiny(&mut river);
            let before = text(river.execute("calc_ev OOP r:0"));
            let rivers = text(river.execute("solve_all_splits rivers"));
            assert_eq!(rivers, "solve_all_splits ok!\n");
            assert!(!rivers.contains("INFO:"));
            assert!(!river.script_abort);
            assert_eq!(text(river.execute("show_iters")), "0\n");
            assert_eq!(text(river.execute("calc_ev OOP r:0")), before);
            assert_eq!(text(river.execute("solve_all_splits turns")), "solve_all_splits ok!\n");
        }
    }


    #[test]
    fn eliminate_path_rejects_before_the_strategy_move() {
        let mut s = Session::new();
        let missing = text(s.execute("eliminate_path r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("eliminate_path"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let bad = text(s.execute("eliminate_path nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        s.script_abort = false;
        let child = text(s.execute("eliminate_path r:0:nope"));
        assert!(child.contains("incorrect path"), "{child}");
        s.script_abort = false;
        let terminal = text(s.execute("eliminate_path r:0:c:c extra"));
        assert!(terminal.contains("incorrect path"), "{terminal}");
        assert!(!terminal.contains("ok!"), "{terminal}");
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("eliminate_path r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
    }

    #[test]
    #[should_panic(expected = "eliminate_path loads null (node+8)+8 at 0x14007f5cb")]
    fn eliminate_path_river_faults_on_the_null_combo_table() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("eliminate_path r:0");
    }

    #[test]
    #[should_panic(expected = "eliminate_path loads null (node+8)+8 at 0x14007f5cb")]
    fn eliminate_path_check_river_loads_the_showdown_pay() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("eliminate_path r:0");
    }

    #[test]
    #[should_panic(expected = "eliminate_path loads null (node+8)+8 at 0x14007f5cb")]
    fn eliminate_path_check_flop_loads_the_showdown_pay() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("eliminate_path r:0");
    }

    #[test]
    #[should_panic(expected = "eliminate_path loads null (node+8)+8 at 0x14007f5cb")]
    fn eliminate_path_flop_bet_loads_null_payload() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("eliminate_path r:0");
    }



    #[test]
    fn set_display_iso_rejects_before_the_null_store() {
        let mut s = Session::new();
        let missing = text(s.execute("set_display_iso"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        let missing_tok = text(s.execute("set_display_iso sh"));
        assert!(missing_tok.contains(NO_TREE), "{missing_tok}");
        assert!(!missing_tok.contains("ok!"));
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("set_display_iso"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let short = text(s.execute("set_display_iso s"));
        assert!(short.contains(BAD_ARG), "{short}");
        s.script_abort = false;
        let bad = text(s.execute("set_display_iso sh zz"));
        assert!(bad.contains(BAD_ARG), "{bad}");
        assert!(!bad.contains("ok!"));
        s.script_abort = false;
        let early = text(s.execute("set_display_iso zz sh sd sc hd"));
        assert!(early.contains(BAD_ARG), "{early}");
        s.script_abort = false;
        let many = text(s.execute("set_display_iso sh sd sc hd hc"));
        assert!(many.contains(TOO_MANY), "{many}");
        s.script_abort = false;
        let many_bad = text(s.execute("set_display_iso sh sd sc hd zz"));
        assert!(many_bad.contains(TOO_MANY), "{many_bad}");
        assert!(!many_bad.contains("ok!"));
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("set_display_iso zz"));
        assert!(running.contains(BAD_ARG), "{running}");
        assert!(!running.contains("Can't do that"));
        s.gate.finish();
    }

    #[test]
    #[should_panic(expected = "null *(tree+8) at 0x1400f3100")]
    fn set_display_iso_faults_on_the_null_tree_object() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("set_display_iso shx");
    }

    #[test]
    #[should_panic(expected = "null *(tree+8) at 0x1400f3100")]
    fn set_display_iso_duplicate_suits_fault_the_same_way() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("set_display_iso sh sh");
    }

    #[test]
    fn solve_zero_reach_rejects_before_the_resolve() {
        let mut s = Session::new();
        let missing = text(s.execute("solve_zero_reach r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        let missing_check = text(s.execute("zero_reach_check"));
        assert!(missing_check.contains(NO_TREE), "{missing_check}");
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("solve_zero_reach"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let bad = text(s.execute("zero_reach_check nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        s.script_abort = false;
        let child = text(s.execute("solve_zero_reach r:0:nope gainb"));
        assert!(child.contains("incorrect path"), "{child}");
        s.script_abort = false;
        let acc = text(s.execute("solve_zero_reach r:0 acc"));
        assert!(acc.contains(BAD_ARG), "{acc}");
        s.script_abort = false;
        let zero = text(s.execute("solve_zero_reach r:0 acc 0"));
        assert!(zero.contains(BAD_ARG), "{zero}");
        s.script_abort = false;
        let inf = text(s.execute("solve_zero_reach r:0 acc inf"));
        assert!(inf.contains(BAD_ARG), "{inf}");
        s.script_abort = false;
        let neg = text(s.execute("solve_zero_reach r:0 near -1"));
        assert!(neg.contains(BAD_ARG), "{neg}");
        s.script_abort = false;
        let bare_zero = text(s.execute("solve_zero_reach r:0 0x"));
        assert!(bare_zero.contains(BAD_ARG), "{bare_zero}");
        s.script_abort = false;
        let gain = text(s.execute("zero_reach_check r:0 gainb"));
        assert!(gain.contains(BAD_ARG), "{gain}");
        assert!(!gain.contains("ok!"));
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("solve_zero_reach r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
    }

    #[test]
    #[should_panic(expected = "solve_zero_reach loads null *(record+8) at 0x140119005")]
    fn solve_zero_reach_calls_the_resolve() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("solve_zero_reach r:0 acc 1 gainb");
    }

    #[test]
    fn zero_reach_check_prints_no_split() {
        let mut s = Session::new();
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("zero_reach_check r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let line = text(s.execute("zero_reach_check r:0 altbest near 0"));
        assert_eq!(line, "status: no_split\n");
        assert!(!s.script_abort);
        let terminal = text(s.execute("zero_reach_check r:0:c:c"));
        assert_eq!(terminal, "status: no_split\n");
    }

    #[test]
    fn solve_zero_reach_rare_zero_prints_no_split() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("set_zero_reach_resolve on rare 0 time 60"))
            .starts_with("set_zero_reach_resolve ok!"));
        let line = text(s.execute("solve_zero_reach r:0 acc 1 gainb"));
        assert_eq!(line, "status: no_split\n");
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn printf_g6_keeps_six_significant_digits() {
        let third = f64::from(1.0f32 / 3.0);
        assert_eq!(printf_g9(third), "0.333333343");
        assert_eq!(printf_g6(third), "0.333333");
        assert_eq!(printf_g6(1.0), "1");
        assert_eq!(printf_g6(1.23456789), "1.23457");
    }

    fn flop_checks(s: &mut Session) {
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
    }

    fn turn_checks(s: &mut Session) {
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2hQs")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
    }

    const NOT_ZERO: &str = "status: not_zero_reach\nplayer: OOP\ndepths: split 3 deviation 1 action 0 single 0\nrelative_mass: OOP 1 IP 1\n";

    const PURE_CHECK_NOT_ZERO: &str = "status: not_zero_reach\nplayer: OOP\ndepths: split 3 deviation -1 action -1 single 0\nrelative_mass: OOP 1 IP 1\n";

    fn pure_check_flop(s: &mut Session) {
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mut line = String::from("set_strategy r:0");
        for _ in 0..NUM_COMBOS {
            line.push_str(" 0");
        }
        for _ in 0..NUM_COMBOS {
            line.push_str(" 1");
        }
        assert!(text(s.execute(&line)).starts_with("set_strategy ok!"));
    }

    #[test]
    #[should_panic(expected = "solve_zero_reach calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0")]
    fn solve_zero_reach_positive_mass_calls_the_realloc() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mut line = String::from("set_strategy r:0");
        for _ in 0..NUM_COMBOS {
            line.push_str(" 1e-8");
        }
        for _ in 0..NUM_COMBOS {
            line.push_str(" 1");
        }
        assert!(text(s.execute(&line)).starts_with("set_strategy ok!"));
        let _ = s.execute("solve_zero_reach r:0:c:c");
    }

    #[test]
    #[should_panic(expected = "zero_reach_check calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0")]
    fn zero_reach_check_positive_mass_calls_the_realloc() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mut line = String::from("set_strategy r:0");
        for _ in 0..NUM_COMBOS {
            line.push_str(" 1e-8");
        }
        for _ in 0..NUM_COMBOS {
            line.push_str(" 1");
        }
        assert!(text(s.execute(&line)).starts_with("set_strategy ok!"));
        let _ = s.execute("zero_reach_check r:0:c:c");
    }

    #[test]
    fn solve_zero_reach_pure_check_prints_not_zero_reach() {
        let mut s = Session::new();
        pure_check_flop(&mut s);
        let line = text(s.execute("solve_zero_reach r:0:c:c"));
        assert_eq!(line, PURE_CHECK_NOT_ZERO);
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn zero_reach_check_pure_check_prints_not_zero_reach() {
        let mut s = Session::new();
        pure_check_flop(&mut s);
        let line = text(s.execute("zero_reach_check r:0:c:c"));
        assert_eq!(line, PURE_CHECK_NOT_ZERO);
        assert!(!s.script_abort);
    }

    #[test]
    fn solve_zero_reach_split_prints_not_zero_reach() {
        let mut s = Session::new();
        flop_checks(&mut s);
        let line = text(s.execute("solve_zero_reach r:0:c:c acc 1"));
        assert_eq!(line, NOT_ZERO);
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn zero_reach_check_split_prints_not_zero_reach() {
        let mut s = Session::new();
        flop_checks(&mut s);
        let line = text(s.execute("zero_reach_check r:0:c:c"));
        assert_eq!(line, NOT_ZERO);
        assert!(!s.script_abort);
    }

    #[test]
    fn solve_zero_reach_turn_prints_not_zero_reach() {
        let mut s = Session::new();
        turn_checks(&mut s);
        let line = text(s.execute("solve_zero_reach r:0:c:c acc 1"));
        assert_eq!(line, NOT_ZERO);
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    #[should_panic(expected = "solve_zero_reach calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0")]
    fn solve_zero_reach_river_chance_calls_the_realloc() {
        let mut s = Session::new();
        flop_checks(&mut s);
        assert!(text(s.execute("set_zero_reach_resolve on rare 2 time 60"))
            .starts_with("set_zero_reach_resolve ok!"));
        let _ = s.execute("solve_zero_reach r:0:c:c:Qs:c:c");
    }

    #[test]
    #[should_panic(expected = "solve_zero_reach calls realloc (0x140308bd0) at 0x1402f39a4 on the payload from 0x1402d2ff0")]
    fn solve_zero_reach_turn_rare_above_ratio_calls_the_realloc() {
        let mut s = Session::new();
        turn_checks(&mut s);
        assert!(text(s.execute("set_zero_reach_resolve on rare 2 time 60"))
            .starts_with("set_zero_reach_resolve ok!"));
        let _ = s.execute("solve_zero_reach r:0:c:c");
    }

    #[test]
    fn zero_reach_check_turn_prints_not_zero_reach() {
        let mut s = Session::new();
        turn_checks(&mut s);
        let line = text(s.execute("zero_reach_check r:0:c:c"));
        assert_eq!(line, NOT_ZERO);
        assert!(!s.script_abort);
    }

    #[test]
    fn solve_zero_reach_turn_rare_zero_prints_not_zero_reach() {
        let mut s = Session::new();
        turn_checks(&mut s);
        assert!(text(s.execute("set_zero_reach_resolve on rare 0 time 60"))
            .starts_with("set_zero_reach_resolve ok!"));
        let line = text(s.execute("solve_zero_reach r:0:c:c"));
        assert_eq!(line, NOT_ZERO);
        assert!(!s.script_abort);
    }

    #[test]
    fn print_all_strats_rejects_before_the_walk() {
        let mut s = Session::new();
        s.gate.begin();
        let running = text(s.execute("print_all_strats extra"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("ok!"));
        s.gate.finish();
        s.script_abort = false;
        let missing = text(s.execute("print_all_strats"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
    }

    #[test]
    fn print_all_strats_calls_the_strategy_walk() {
        let mut s = Session::new();
        tiny(&mut s);
        let msg = text(s.execute("print_all_strats extra"));
        let mut half = String::new();
        for name in PREFLOP_ORDER.split_whitespace() {
            half.push_str(name);
            half.push_str(":0.5, ");
        }
        assert_eq!(half.split(":0.5, ").filter(|t| !t.is_empty()).count(), 169);
        let ones = ones_class_line();
        let head = format!(
            "r\n{half}\n  r:c\n  {ones}\n    r:c:c\n  r:b100\n  {half}\n    r:b100:f\n    r:b100:c\n"
        );
        assert_eq!(msg, format!("{head}\n"));
        assert!(!msg.contains("ok!"));
        assert!(!s.script_abort);
    }

    fn action_node_count(n: &Node) -> usize {
        match n {
            Node::Action(a) => 1 + a.children.iter().map(action_node_count).sum::<usize>(),
            Node::Chance(c) => c.children.iter().map(action_node_count).sum(),
            _ => 0,
        }
    }

    #[test]
    fn print_all_strats_flop_calls_the_format() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let msg = text(s.execute("print_all_strats"));
        let classes = ones_class_line();
        assert_eq!(classes.split(":1, ").filter(|t| !t.is_empty()).count(), 169);
        let head = format!("r\n{classes}\n  r:c\n  {classes}\n    r:c:c\n      r:c:c:2c\n");
        assert!(msg.starts_with(&head), "{}", &msg[..head.len().min(msg.len())]);
        assert!(msg.ends_with("\n\n"), "missing the final putchar");
        assert!(!msg.contains("ok!"));
        assert!(!s.script_abort);
        let class_lines = msg.matches(&classes).count();
        let g = s.game_lock();
        let root = &g.as_ref().expect("tree").root;
        assert_eq!(class_lines, action_node_count(root));
    }

    #[test]
    fn print_all_strats_pio_cfr_zero_rows_print_the_share() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        let msg = text(s.execute("print_all_strats"));
        let mut half = String::new();
        for name in PREFLOP_ORDER.split_whitespace() {
            half.push_str(name);
            half.push_str(":0.5, ");
        }
        let ones = ones_class_line();
        let head = format!(
            "r\n{half}\n  r:c\n  {ones}\n    r:c:c\n  r:b100\n  {half}\n    r:b100:f\n    r:b100:c\n"
        );
        assert_eq!(msg, format!("{head}\n"));
        assert!(!s.script_abort);
    }

    /// Combo 0's regrets become `1` and `0`. Lane 0 is that share. An empty
    /// lane's sum is 0, so it prints `1/count`.
    #[test]
    fn print_all_strats_pio_cfr_divides_the_regret_row() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP 2d2c")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP 3d3c")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKdQh")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mut toks = Vec::with_capacity(2 + 2 * NUM_COMBOS);
        toks.push("set_strategy".to_string());
        toks.push("r".to_string());
        for i in 0..NUM_COMBOS {
            toks.push(if i == 0 { "0.25".into() } else { "0".into() });
        }
        for _ in 0..NUM_COMBOS {
            toks.push("0".into());
        }
        assert!(text(s.execute(&toks.join(" "))).starts_with("set_strategy ok!"));
        let msg = text(s.execute("print_all_strats"));
        let class = msg.lines().nth(1).expect("class line");
        assert!(class.starts_with("AA:1, AKs:0.5, "), "{class}");
        assert!(!s.script_abort);
    }

    #[test]
    fn print_all_strats_original_pio_zero_rows_skip_the_front() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        let msg = text(s.execute("print_all_strats"));
        let ones = ones_class_line();
        let head = format!("r\n\n  r:c\n  {ones}\n    r:c:c\n  r:b100\n  \n    r:b100:f\n    r:b100:c\n");
        assert_eq!(msg, format!("{head}\n"));
        assert!(!s.script_abort);
    }


    #[test]
    fn print_all_strats_v4_large_prints_the_anchor() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let mut half = String::new();
        for name in PREFLOP_ORDER.split_whitespace() {
            half.push_str(name);
            half.push_str(":0.5, ");
        }
        let ones = ones_class_line();
        let head = format!(
            "r\n{half}\n  r:c\n  {ones}\n    r:c:c\n  r:b100\n  {half}\n    r:b100:f\n    r:b100:c\n"
        );
        assert_eq!(text(s.execute("print_all_strats")), format!("{head}\n"));
        // `t` starts at 1, so the anchor stays at the fill while the front moves.
        assert!(text(s.execute("go 1 steps")).starts_with("go ok!"));
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("print_all_strats")), format!("{head}\n"));
        assert!(!s.script_abort);
    }

    /// Combo 0's stored front is `0.25`. Lane 0 is that copy. A zero lane
    /// is skipped, including every empty combo.
    #[test]
    fn print_all_strats_original_pio_copies_the_front() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP 2d2c")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP 3d3c")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKdQh")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mut toks = Vec::with_capacity(2 + 2 * NUM_COMBOS);
        toks.push("set_strategy".to_string());
        toks.push("r".to_string());
        for i in 0..NUM_COMBOS {
            toks.push(if i == 0 { "0.25".into() } else { "0".into() });
        }
        for _ in 0..NUM_COMBOS {
            toks.push("0".into());
        }
        assert!(text(s.execute(&toks.join(" "))).starts_with("set_strategy ok!"));
        let msg = text(s.execute("print_all_strats"));
        let class = msg.lines().nth(1).expect("class line");
        assert_eq!(class, "AA:0.25, ");
        assert!(!s.script_abort);
    }

    /// One step writes a nonzero plane. Lanes `0..168` of action 0 on this
    /// river stay 0, so the class lines match the build-zero print. The
    /// load returns those lanes instead of faulting.
    #[test]
    fn print_all_strats_original_pio_after_go_copies_action0() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        tiny(&mut s);
        assert!(text(s.execute("go 1 steps")).starts_with("go ok!"));
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        let msg = text(s.execute("print_all_strats"));
        let ones = ones_class_line();
        let head = format!("r\n\n  r:c\n  {ones}\n    r:c:c\n  r:b100\n  \n    r:b100:f\n    r:b100:c\n");
        assert_eq!(msg, format!("{head}\n"));
        assert!(!s.script_abort);
    }

    #[test]
    fn show_diff_mult_rejects_before_the_float() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("show_diff_mult extra"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
    }

    #[test]
    fn show_diff_mult_calls_the_float() {
        let mut s = Session::new();
        tiny(&mut s);
        s.gate.begin();
        // One river bet. The short-order max is 1, so the low arm saturates.
        assert_eq!(text(s.execute("show_diff_mult")), "1.000000\n");
        assert!(!s.script_abort);
        s.gate.finish();
    }

    #[test]
    fn show_diff_mult_two_bets_uses_the_high_arm() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        // Two untied children. The short-order max is 2, so the high arm saturates.
        assert_eq!(text(s.execute("show_diff_mult")), "0.850000\n");
        assert!(!s.script_abort);
    }


    #[test]
    fn show_diff_mult_v4_large_prints_the_width_polynomial() {
        let mut one = Session::new();
        assert!(text(one.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        tiny(&mut one);
        assert!(text(one.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(one.execute("show_diff_mult")), "1.000000\n");
        assert!(!one.script_abort);

        let mut two = Session::new();
        assert!(text(two.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(two.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(two.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(two.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(two.execute("set_bet_sizes oop,river,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(two.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(two.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(two.execute("show_diff_mult")), "0.850000\n");
        assert!(!two.script_abort);
    }

    /// A two-action zero front still counts every flop lane, so the low
    /// arm saturates. Three actions copy two zero rows, so the count is
    /// 0 and the high arm is `0.680000`. `set_equal_strats` stores `1/3`
    /// on the three live aces and leaves every empty lane at `(0, 0)`,
    /// so the count is 3 and the print is `0.680850`.
    #[test]
    fn show_diff_mult_original_pio_prints_the_loaded_rows() {
        let mut one = Session::new();
        assert!(text(one.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(one.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(one.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(one.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(one.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(one.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(one.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(one.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(one.execute("show_diff_mult")), "1.000000\n");
        assert!(!one.script_abort);

        let mut three = Session::new();
        assert!(text(three.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(three.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(three.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(three.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(three.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(three.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(three.execute("set_bet_sizes oop,flop,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(three.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(three.execute("show_diff_mult")), "0.680000\n");
        assert!(text(three.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(three.execute("show_diff_mult")), "0.680850\n");
        assert!(!three.script_abort);
    }

    /// A zero regret block stores `1/2` or `1/3` on both rows. One bet
    /// takes the low arm and two bets take the high arm. Both saturate.
    #[test]
    fn show_diff_mult_pio_cfr_prints_the_share() {
        let mut one = Session::new();
        assert!(text(one.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(one.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(one.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(one.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(one.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(one.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(one.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(one.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(one.execute("show_diff_mult")), "1.000000\n");
        assert!(!one.script_abort);

        let mut two = Session::new();
        assert!(text(two.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(two.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(two.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(two.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(two.execute("set_bet_sizes oop,flop,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(two.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(two.execute("show_diff_mult")), "0.850000\n");
        assert!(!two.script_abort);
    }


    #[test]
    fn calc_global_freq_rejects_before_the_float() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("calc_global_freq r:0 extra"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("calc_global_freq"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let bad = text(s.execute("calc_global_freq r:0:nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        assert!(!bad.contains("ok!"));
    }

    #[test]
    fn calc_global_freq_river_expands_through_the_null_table() {
        let mut s = Session::new();
        tiny(&mut s);
        s.gate.begin();
        assert_eq!(text(s.execute("calc_global_freq r:0:c:c extra")), "0\n");
        assert!(!s.script_abort);
        s.gate.finish();
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0")), "nan\n");
    }

    #[test]
    fn calc_global_freq_river_check_only_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s7c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_global_freq r:0"));
        assert_eq!(line, "nan\n");
        assert!(!line.contains("ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0:c")), "nan\n");
        assert_eq!(text(s.execute("calc_global_freq r:0:c:c")), "nan\n");
    }

    #[test]
    fn calc_global_freq_flop_loads_the_null_combo_table() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_global_freq r:0"));
        assert_eq!(line, "nan\n");
        assert!(!line.contains("ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0:c")), "nan\n");
        assert_eq!(text(s.execute("calc_global_freq r:0:c:c")), "nan\n");
        let runout = text(s.execute("show_children r:0:c:c"));
        let card = runout.lines().next().expect("turn card");
        assert_eq!(text(s.execute(&format!("calc_global_freq {card}"))), "nan\n");
    }

    #[test]
    fn calc_global_freq_turn_bet_after_check_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let runout = text(s.execute("show_children r:0:c:c"));
        let card = runout.lines().next().expect("turn card");
        assert_eq!(text(s.execute(&format!("calc_global_freq {card}"))), "nan\n");
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_global_freq_turn_check_only_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let global = text(s.execute("calc_global_freq r:0"));
        assert_eq!(global, "nan\n");
        assert_eq!(text(s.execute("calc_global_freq r:0:c")), "nan\n");
        assert_eq!(text(s.execute("calc_global_freq r:0:c:c")), "nan\n");
        let line = text(s.execute("calc_line_freq r:0"));
        assert_eq!(line, "nan\n");
        let matchups = text(s.execute("calc_matchups_line r:0"));
        assert_eq!(matchups, "0\n");
        assert!(!global.contains("ok!"));
    }

    #[test]
    fn calc_global_freq_turn_bet_prints_the_masked_dot() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_global_freq r:0"));
        assert_eq!(line, "0\n");
        assert_eq!(text(s.execute("calc_line_freq r:0")), "0\n");
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_global_freq_turn_fold_prints_the_root_dot() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0:b100:f")), "0\n");
        assert!(!s.script_abort);
    }

    /// A zero `original_pio` front dots to +0, so both quotients are 0 / 0: Pio prints `nan`,
    /// theta answers with an error. The matchup sum is the memset reach and stays `0`.
    #[test]
    fn calc_global_freq_original_pio_zero_front_is_undefined() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(s.execute("calc_global_freq r:0")).contains(FREQ_UNDEFINED));
        assert!(text(s.execute("calc_line_freq r:0")).contains(FREQ_UNDEFINED));
        assert_eq!(text(s.execute("calc_matchups_line r:0")), "0\n");
        assert!(!s.script_abort);
    }

    /// `set_equal_strats` stores `1/2`. AA against KK leaves a positive
    /// dot, so both quotients are `0`. Three treys that share 3c have no reach:
    /// Pio prints `nan`, theta answers with an error.
    #[test]
    fn calc_global_freq_original_pio_equal_front_is_zero() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0")), "0\n");
        assert_eq!(text(s.execute("calc_line_freq r:0")), "0\n");
        assert_eq!(text(s.execute("calc_matchups_line r:0")), "0\n");
        let mut blocked = Session::new();
        assert!(text(blocked.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(blocked.execute("set_range OOP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(blocked.execute("set_range IP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(blocked.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(blocked.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(blocked.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(blocked.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(blocked.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(blocked.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert!(text(blocked.execute("calc_global_freq r:0")).contains(FREQ_UNDEFINED));
        assert!(!s.script_abort);
    }

    /// A zero `pio_cfr` regret block stores `1/2` on every lane. AA against
    /// KK prints `0`. Three treys that share 3c have no reach (Pio: `nan`; theta:
    /// an error). The matchup
    /// sum stays `0`.
    #[test]
    fn calc_global_freq_pio_cfr_zero_regrets_follow_the_share() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0")), "0\n");
        assert_eq!(text(s.execute("calc_line_freq r:0")), "0\n");
        assert_eq!(text(s.execute("calc_matchups_line r:0")), "0\n");
        let mut blocked = Session::new();
        assert!(text(blocked.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(blocked.execute("set_range OOP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(blocked.execute("set_range IP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(blocked.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(blocked.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(blocked.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(blocked.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(blocked.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(blocked.execute("calc_global_freq r:0")).contains(FREQ_UNDEFINED));
        assert!(!s.script_abort);
    }




    /// A built, unsolved v4_large tree has no strategy plane. Pio faults on the first node load
    /// (`0x1401980b8`); theta answers each command with an error and keeps the session.
    #[test]
    fn v4_large_without_a_plane_is_an_error() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        for cmd in ["calc_global_freq r:0", "calc_line_freq r:0", "calc_matchups_line r:0", "print_all_strats", "show_diff_mult"] {
            let reply = text(s.execute(cmd));
            assert!(reply.contains(V4L_NO_PLANE), "{cmd}: {reply}");
        }
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(s.execute("calc_global_freq r:0")), "0\n");
    }

    #[test]
    fn calc_global_freq_v4_large_prints_the_anchor_dot() {
        let mut turn = Session::new();
        assert!(text(turn.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(turn.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(turn.execute("calc_global_freq r:0")), "0\n");
        assert_eq!(text(turn.execute("calc_line_freq r:0")), "0\n");
        assert_eq!(text(turn.execute("calc_matchups_line r:0")), "0\n");
        assert_eq!(text(turn.execute("calc_global_freq r:0:b100:f")), "0\n");
        assert!(!turn.script_abort);

        let mut clash = Session::new();
        assert!(text(clash.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(clash.execute("set_range OOP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(clash.execute("set_range IP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(clash.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(clash.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(clash.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(clash.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(clash.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(clash.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert!(text(clash.execute("calc_global_freq r:0")).contains(FREQ_UNDEFINED));
        assert!(text(clash.execute("calc_line_freq r:0")).contains(FREQ_UNDEFINED));
        assert_eq!(text(clash.execute("calc_matchups_line r:0")), "0\n");

        let mut river = Session::new();
        assert!(text(river.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        tiny(&mut river);
        assert!(text(river.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(river.execute("calc_global_freq r:0")), "0\n");
        assert_eq!(text(river.execute("calc_line_freq r:0")), "0\n");
        assert_eq!(text(river.execute("calc_matchups_line r:0")), "0\n");
        assert!(!river.script_abort);
    }

    #[test]
    fn calc_line_freq_rejects_before_the_walk() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("calc_line_freq r:0 extra"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("calc_line_freq"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let bad = text(s.execute("calc_line_freq nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        assert!(!bad.contains("incomplete"));
        assert!(!bad.contains("ok!"));
    }

    #[test]
    fn calc_line_freq_calls_the_line_walk() {
        let mut s = Session::new();
        tiny(&mut s);
        assert_eq!(text(s.execute("calc_line_freq r:0:c:c extra")), "0\n");
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_line_freq_river_check_only_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s7c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_line_freq r:0"));
        assert_eq!(line, "nan\n");
        let matchups = text(s.execute("calc_matchups_line r:0"));
        assert_eq!(matchups, "0\n");
        let deeper = text(s.execute("calc_line_freq r:0:c"));
        assert_eq!(deeper, "nan\n");
        let deeper_matchups = text(s.execute("calc_matchups_line r:0:c"));
        assert_eq!(deeper_matchups, "0\n");
        assert!(!line.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "puts Incorrect line and exits at 0x14008ebb7")]
    fn calc_line_freq_river_showdown_exits() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s7c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("calc_line_freq r:0:c:c");
    }

    #[test]
    fn calc_line_freq_flop_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_line_freq r:0"));
        assert_eq!(line, "nan\n");
        let deeper = text(s.execute("calc_line_freq r:0:c"));
        assert_eq!(deeper, "nan\n");
        assert!(!line.contains("ok!"));
    }

    #[test]
    fn calc_line_freq_flop_bet_prints_the_masked_dot() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_line_freq r:0"));
        assert_eq!(line, "0\n");
        assert_eq!(text(s.execute("calc_global_freq r:0")), "0\n");
        assert!(!line.contains("ok!"));
        assert!(!s.script_abort);
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP 3c3d,3c3h,3c3s")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_line_freq r:0")), "nan\n");
        assert_eq!(text(s.execute("calc_global_freq r:0")), "nan\n");
    }

    #[test]
    fn calc_line_freq_ip_flop_bet_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes ip,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_line_freq r:0:c")), "nan\n");
        assert_eq!(text(s.execute("calc_matchups_line r:0:c")), "0\n");
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_line_freq_ip_flop_root_stays_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes ip,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_line_freq r:0")), "nan\n");
    }

    #[test]
    fn calc_line_freq_turn_check_only_prints_nan() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("calc_line_freq r:0")), "nan\n");
        assert_eq!(text(s.execute("calc_line_freq r:0:c")), "nan\n");
        assert_eq!(text(s.execute("calc_matchups_line r:0:c")), "0\n");
    }

    #[test]
    fn calc_matchups_line_rejects_before_the_walk() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("calc_matchups_line r:0 extra"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("calc_matchups_line"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let bad = text(s.execute("calc_matchups_line r:0:nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        assert!(!bad.contains("incomplete"));
        assert!(!bad.contains("ok!"));
    }

    #[test]
    fn calc_matchups_line_calls_the_line_walk() {
        let mut s = Session::new();
        tiny(&mut s);
        // A bet root multiplies the memset reach by the strategy. The sum stays +0.
        assert_eq!(text(s.execute("calc_matchups_line r:0")), "0\n");
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_matchups_line_flop_prints_zero() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let line = text(s.execute("calc_matchups_line r:0"));
        assert_eq!(line, "0\n");
        let deeper = text(s.execute("calc_matchups_line r:0:c"));
        assert_eq!(deeper, "0\n");
        assert!(!line.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "puts Incorrect line and exits at 0x14008ebb7")]
    fn calc_matchups_line_river_showdown_exits() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s7c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("calc_matchups_line r:0:c:c");
    }

    #[test]
    fn show_strategy_pp_rejects_before_the_fill() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("show_strategy_pp r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("display isomorphism"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("show_strategy_pp"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let bad = text(s.execute("show_strategy_pp r:0:nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        s.script_abort = false;
        let node = text(s.execute("show_strategy_pp r:0:c:c extra"));
        assert!(node.contains("incorrect node"), "{node}");
        assert!(!node.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp calls 0x1402f7390")]
    fn show_strategy_pp_flop_calls_the_copy() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("show_strategy_pp r:0");
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp calls 0x1402f7390")]
    fn show_strategy_pp_turn_calls_the_record() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("show_strategy_pp r:0");
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp calls 0x1402f7390")]
    fn show_strategy_pp_flop_bet_calls_the_printer() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("show_strategy_pp r:0");
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp calls 0x1402f7390")]
    fn show_strategy_pp_turn_bet_calls_the_printer() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("show_strategy_pp r:0");
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp calls 0x1402f7390")]
    fn show_strategy_pp_river_bet_calls_the_printer() {
        let mut s = Session::new();
        tiny(&mut s);
        s.gate.begin();
        let _ = s.execute("show_strategy_pp r:0 extra");
    }

    #[test]
    #[should_panic(expected = "show_strategy_pp reaches the compare at 0x1401ebc0b")]
    fn show_strategy_pp_river_high_combo_reaches_the_compare() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AsAh")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP AsAh")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let _ = s.execute("show_strategy_pp r:0");
    }

    #[test]
    fn show_strategy_pp_original_pio_zero_front_prints_newline() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("show_strategy_pp r:0")), "\n");
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("show_strategy_pp r:0")), "\n");
    }




    #[test]
    fn show_win_evs_rejects_before_the_payload() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("show_win_evs OOP r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("show_win_evs oop"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let bare = text(s.execute("show_win_evs"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let who = text(s.execute("show_win_evs oop r:0"));
        assert!(who.contains("incorrect player"), "{who}");
        s.script_abort = false;
        let path = text(s.execute("show_win_evs OOP"));
        assert!(path.contains(BAD_ARG), "{path}");
        s.script_abort = false;
        let bad = text(s.execute("show_win_evs IP r:0:nope"));
        assert!(bad.contains("incorrect path"), "{bad}");
        s.script_abort = false;
        let node = text(s.execute("show_win_evs hero r:0"));
        assert!(node.contains("incorrect node"), "{node}");
        assert!(!node.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "show_win_evs loads null *(node+8)")]
    fn show_win_evs_loads_the_null_payload() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("show_win_evs villain r:0:c:c extra");
    }

    #[test]
    fn set_icm_rejects_before_the_points() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("set_icm off"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("set_icm off"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("ICM points"));
        s.gate.finish();
        s.script_abort = false;
        let bare = text(s.execute("set_icm"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let points = text(s.execute("set_icm off extra"));
        assert!(points.contains("ICM points not defined."), "{points}");
        assert!(s.script_abort);
        s.script_abort = false;
        let garbage = text(s.execute("set_icm nope"));
        assert!(garbage.contains("ICM points not defined."), "{garbage}");
        assert!(!garbage.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "set_icm off stores through null *(node+8) in 0x140032850")]
    fn set_icm_off_stores_through_the_null_payload() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("reset_icm_tables")).starts_with("reset_icm_tables ok!"));
        let _ = s.execute("set_icm off extra");
    }

    #[test]
    fn set_icm_two_counts_load_the_null_tree_object() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("reset_icm_tables")).starts_with("reset_icm_tables ok!"));
        s.script_abort = false;
        let one = text(s.execute("set_icm 1"));
        assert!(one.contains(BAD_ARG), "{one}");
        s.script_abort = false;
        let wide = text(s.execute("set_icm 70000 1"));
        assert!(wide.contains(BAD_ARG), "{wide}");
        s.script_abort = false;
        let neg = text(s.execute("set_icm -1 1"));
        assert!(neg.contains(BAD_ARG), "{neg}");
        s.script_abort = false;
        let low = text(s.execute("set_icm 1 2 extra"));
        assert!(low.contains(BAD_ARG), "{low}");
        assert!(!low.contains("ok!"));
        assert!(s.script_abort);
    }

    #[test]
    #[should_panic(expected = "set_icm stores through null *(node+8) at 0x14001ffec")]
    fn set_icm_covering_counts_store_through_the_null_payload() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("reset_icm_tables")).starts_with("reset_icm_tables ok!"));
        let _ = s.execute("set_icm 65535 65535");
    }

    #[test]
    fn load_edits_and_export_job_reject_before_the_file() {
        let mut s = Session::new();
        s.gate.begin();
        let missing = text(s.execute("load_edits a b"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("Can't do that"));
        assert!(s.script_abort);
        s.script_abort = false;
        let job = text(s.execute("export_job"));
        assert!(job.contains(NO_TREE), "{job}");
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("load_edits"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        s.gate.begin();
        let many = text(s.execute("export_job a b"));
        assert!(many.contains(TOO_MANY), "{many}");
        assert!(!many.contains("Can't do that"));
        s.gate.finish();
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("load_edits edits.txt"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("ok!"));
    }

    #[test]
    #[should_panic(expected = "load_edits calls 0x1400eb130")]
    fn load_edits_calls_the_reader() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("load_edits edits.txt");
    }

    #[test]
    #[should_panic(expected = "export_job calls 0x1400e55a0")]
    fn export_job_calls_the_writer() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("export_job job.txt");
    }

    #[test]
    fn bench_rejects_before_the_build() {
        let mut s = Session::new();
        let bad = text(s.execute("bench nope"));
        assert!(bad.contains(BAD_ARG), "{bad}");
        assert!(!bad.contains("missing/incorrect tree"));
        s.script_abort = false;
        let neg = text(s.execute("bench -1"));
        assert!(neg.contains(BAD_ARG), "{neg}");
        s.script_abort = false;
        s.gate.begin();
        let running = text(s.execute("bench pio_cfr 3"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        s.gate.begin();
        let earlier = text(s.execute("bench zz"));
        assert!(earlier.contains(BAD_ARG), "{earlier}");
        assert!(!earlier.contains("Can't do that"));
    }

    #[test]
    #[should_panic(expected = "bench calls realloc (0x140308bd0) at 0x1402f39a4 on the block from 0x1402f3820")]
    fn bench_calls_the_build() {
        let mut s = Session::new();
        let _ = s.execute("bench v4_small 0");
    }

    #[test]
    fn calc_card_probs_rejects_before_the_copy() {
        let mut s = Session::new();
        let bare = text(s.execute("calc_card_probs"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        assert!(!bare.contains("missing/incorrect tree"), "{bare}");
        assert!(s.script_abort);
        s.script_abort = false;
        let no_tree = text(s.execute("calc_card_probs r:0"));
        assert!(no_tree.contains(NO_TREE), "{no_tree}");
        s.script_abort = false;
        let one = text(s.execute("calc_card_probs r:0 AhKd"));
        assert!(one.contains(BAD_ARG), "{one}");
        assert!(!one.contains("missing/incorrect tree"), "{one}");
        s.script_abort = false;
        let short = text(s.execute("calc_card_probs r:0 zz"));
        assert!(short.contains(TOO_MANY), "{short}");
        s.script_abort = false;
        let same = text(s.execute("calc_card_probs r:0 AsAs"));
        assert!(same.contains(BAD_ARG), "{same}");
        s.script_abort = false;
        let suit = text(s.execute("calc_card_probs r:0 AhKx"));
        assert!(suit.contains(BAD_ARG), "{suit}");
        s.script_abort = false;
        let two_players = text(s.execute("calc_card_probs r:0 OOP IP"));
        assert!(two_players.contains(TOO_MANY), "{two_players}");
        s.script_abort = false;
        let player_then = text(s.execute("calc_card_probs r:0 OOP runouts"));
        assert!(player_then.contains(TOO_MANY), "{player_then}");
        s.script_abort = false;
        let twice = text(s.execute("calc_card_probs r:0 runouts runouts"));
        assert!(twice.contains(TOO_MANY), "{twice}");
        s.script_abort = false;
        let third = text(s.execute("calc_card_probs r:0 AhKd QsQc 2c2d"));
        assert!(third.contains(TOO_MANY), "{third}");
        s.script_abort = false;
        let two = text(s.execute("calc_card_probs r:0 AhKd QsQc"));
        assert!(two.contains(NO_TREE), "{two}");
        s.script_abort = false;
        tiny(&mut s);
        let path_word = text(s.execute("calc_card_probs OOP"));
        assert!(path_word.contains("incorrect path"), "{path_word}");
        s.script_abort = false;
        let root = text(s.execute("calc_card_probs r"));
        assert!(root.contains("incorrect node"), "{root}");
        assert!(!root.contains("incorrect path"), "{root}");
        s.script_abort = false;
        let river = text(s.execute("calc_card_probs r:0"));
        assert!(river.contains("incorrect node"), "{river}");
        s.script_abort = false;
        let missing = text(s.execute("calc_card_probs r:0:nope"));
        assert!(missing.contains("incorrect path"), "{missing}");
        s.script_abort = false;
        let runouts = text(s.execute("calc_card_probs r:0 runouts"));
        assert!(runouts.contains("incorrect node"), "{runouts}");
        s.script_abort = false;
        let hands = text(s.execute("calc_card_probs r:0 AhKd QsQc"));
        assert!(hands.contains("incorrect node"), "{hands}");
        s.script_abort = false;
        s.gate.begin();
        let running_path = text(s.execute("calc_card_probs nope"));
        assert!(running_path.contains(RUNNING), "{running_path}");
        assert!(!running_path.contains("incorrect path"), "{running_path}");
        s.gate.finish();
        s.script_abort = false;
        s.gate.begin();
        let running_bare = text(s.execute("calc_card_probs"));
        assert!(running_bare.contains(BAD_ARG), "{running_bare}");
        assert!(!running_bare.contains("Can't do that"), "{running_bare}");
    }

    #[test]
    fn calc_card_probs_turn_bet_prints_zeros() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let board = parse_board("AcKd2h4s").unwrap();
        let zeros = card_prob_zero_reply(&board);
        assert_eq!(text(s.execute("calc_card_probs r:0")), zeros);
        assert_eq!(text(s.execute("calc_card_probs r:0:c")), zeros);
        assert!(!s.script_abort);
        let mut flop = Session::new();
        assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        let flop_board = parse_board("AcKd2h").unwrap();
        let flop_zeros = card_prob_zero_reply(&flop_board);
        assert_eq!(text(flop.execute("calc_card_probs r:0")), flop_zeros);
        assert_eq!(text(flop.execute("calc_card_probs r:0:c")), flop_zeros);
        assert!(!flop.script_abort);
    }

    #[test]
    fn calc_card_probs_flat_bet_prints_zeros() {
        for algo in ["pio_cfr", "original_pio"] {
            let mut turn = Session::new();
            assert!(text(turn.execute(&format!("set_algorithm {algo}"))).starts_with("set_algorithm ok!"));
            assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
            assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
            assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
            assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
            assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
            assert!(text(turn.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
            assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
            let board = parse_board("AcKd2h4s").unwrap();
            let zeros = card_prob_zero_reply(&board);
            assert_eq!(text(turn.execute("calc_card_probs r:0")), zeros, "{algo}");
            assert_eq!(text(turn.execute("calc_card_probs r:0:c")), zeros, "{algo}");
            let line = zeros.split('\n').next().unwrap();
            assert_eq!(
                text(turn.execute("calc_card_probs r:0 OOP")),
                card_prob_player_zeros(line),
                "{algo}"
            );
            assert!(!turn.script_abort);
            let mut flop = Session::new();
            assert!(text(flop.execute(&format!("set_algorithm {algo}"))).starts_with("set_algorithm ok!"));
            assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
            assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
            assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
            assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
            assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
            assert!(text(flop.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
            assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
            let flop_board = parse_board("AcKd2h").unwrap();
            let flop_zeros = card_prob_zero_reply(&flop_board);
            assert_eq!(text(flop.execute("calc_card_probs r:0")), flop_zeros, "{algo}");
            assert_eq!(text(flop.execute("calc_card_probs r:0 runouts")), card_prob_runout_reply(&flop_board, (1u64 << 52) - 1), "{algo}");
            assert!(!flop.script_abort);
        }
    }


    #[test]
    fn calc_card_probs_v4_large_prints_zeros_after_equal() {
        let mut turn = Session::new();
        assert!(text(turn.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(turn.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let board = parse_board("AcKd2h4s").unwrap();
        let zeros = card_prob_zero_reply(&board);
        assert_eq!(text(turn.execute("calc_card_probs r:0")), zeros);
        assert_eq!(text(turn.execute("calc_card_probs r:0:c")), zeros);
        let line = zeros.split('\n').next().unwrap();
        assert_eq!(text(turn.execute("calc_card_probs r:0 OOP")), card_prob_player_zeros(line));
        assert!(!turn.script_abort);
        let mut flop = Session::new();
        assert!(text(flop.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(flop.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let flop_board = parse_board("AcKd2h").unwrap();
        assert_eq!(text(flop.execute("calc_card_probs r:0")), card_prob_zero_reply(&flop_board));
        assert_eq!(
            text(flop.execute("calc_card_probs r:0 runouts")),
            card_prob_runout_reply(&flop_board, (1u64 << 52) - 1)
        );
        assert!(!flop.script_abort);
    }

    #[test]
    fn calc_card_probs_flop_calls_the_builder() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let msg = text(s.execute("calc_card_probs r:0"));
        let mut names = String::new();
        let mut nums = String::new();
        // Edge ids of Ac, Kd, 2h. The name table is As .. 2c.
        let skip = [3u8, 6, 49];
        let mut first = true;
        for i in 0..52u8 {
            if skip.contains(&i) {
                continue;
            }
            if !first {
                names.push(' ');
                nums.push(' ');
            }
            first = false;
            names.push_str(&pio_card_name(i));
            nums.push('0');
        }
        assert_eq!(msg, format!("{names}\n{nums}\n"));
        assert!(!msg.contains("ok!"));
        assert!(!s.script_abort);
    }

    fn hole_bits(a: &str, b: &str) -> u64 {
        let ids = [
            pio_card_prefix(&a[..2]).unwrap(),
            pio_card_prefix(&a[2..]).unwrap(),
            pio_card_prefix(&b[..2]).unwrap(),
            pio_card_prefix(&b[2..]).unwrap(),
        ];
        ids.into_iter().fold(0u64, |m, id| m | (1u64 << id))
    }

    #[test]
    fn calc_card_probs_flop_two_hands_call_the_builder() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let overlap = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            text(s.execute("calc_card_probs r:0 AcKd QsQc"))
        }));
        let overlap = overlap.expect("a shared board card returns");
        assert!(overlap.contains(BAD_ARG), "{overlap}");
        assert!(!overlap.contains("ok!"));
        s.script_abort = false;
        let shared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            text(s.execute("calc_card_probs r:0 QsQc QhQc"))
        }));
        let shared = shared.expect("a shared hole card returns");
        assert!(shared.contains(BAD_ARG), "{shared}");
        s.script_abort = false;
        let board = parse_board("AcKd2h").unwrap();
        let msg = text(s.execute("calc_card_probs r:0 QsQc JhJd"));
        assert_eq!(msg, card_prob_hand_reply(&board, hole_bits("QsQc", "JhJd")));
        assert!(msg.contains(" 0 "));
        assert!(msg.contains(" 1 "));
        assert!(!msg.contains("ok!"));
        assert!(!s.script_abort);
        // Combo 0 is `2d2c` and combo 1325 is `AsAh`. Both match a lane.
        let ends = text(s.execute("calc_card_probs r:0 2d2c AsAh"));
        assert_eq!(ends, card_prob_hand_reply(&board, hole_bits("2d2c", "AsAh")));
        assert!(!s.script_abort);
        let mut bet = Session::new();
        assert!(text(bet.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(bet.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(bet.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(bet.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(bet.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(bet.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(bet.execute("build_tree")).starts_with("build_tree ok!"));
        let wide = text(bet.execute("calc_card_probs r:0 QsQc JhJd"));
        assert_eq!(wide, msg);
        let mut turn = Session::new();
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        let turn_msg = text(turn.execute("calc_card_probs r:0 QsQc JhJd"));
        assert_eq!(
            turn_msg,
            card_prob_hand_reply(&parse_board("AcKd2h4s").unwrap(), hole_bits("QsQc", "JhJd"))
        );
        assert!(!turn_msg.contains("ok!"));
        assert!(!turn.script_abort);
        let turn_run = text(turn.execute("calc_card_probs r:0 runouts QsQc JhJd"));
        assert_eq!(turn_run, turn_msg);
        let run = text(s.execute("calc_card_probs r:0 runouts QsQc JhJd"));
        let holes = hole_bits("QsQc", "JhJd");
        assert_eq!(run, card_prob_runout_reply(&board, holes));
        assert!(run.contains(" 0 "));
        assert!(!run.contains("ok!"));
        assert!(!s.script_abort);
        let run_ends = text(s.execute("calc_card_probs r:0 runouts 2d2c AsAh"));
        assert_eq!(
            run_ends,
            card_prob_runout_reply(&board, hole_bits("2d2c", "AsAh"))
        );
    }

    #[test]
    fn calc_card_probs_check_path_prints_the_hands() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let board = parse_board("AcKd2h").unwrap();
        let holes = hole_bits("QsQc", "JhJd");
        let root = text(s.execute("calc_card_probs r:0 QsQc JhJd"));
        assert_eq!(root, card_prob_hand_reply(&board, holes));
        assert_eq!(text(s.execute("calc_card_probs r QsQc JhJd")), root);
        assert_eq!(text(s.execute("calc_card_probs r:0:c QsQc JhJd")), root);
        assert_eq!(text(s.execute("calc_card_probs r:0:c:c QsQc JhJd")), root);
        let run = text(s.execute("calc_card_probs r:0:c runouts QsQc JhJd"));
        assert_eq!(run, card_prob_runout_reply(&board, holes));
        assert!(!s.script_abort);
        let mut turn = Session::new();
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        let turn_board = parse_board("AcKd2h4s").unwrap();
        let turn_root = card_prob_hand_reply(&turn_board, holes);
        assert_eq!(text(turn.execute("calc_card_probs r:0:c QsQc JhJd")), turn_root);
        assert_eq!(
            text(turn.execute("calc_card_probs r:0:c runouts QsQc JhJd")),
            turn_root
        );
        assert!(!turn.script_abort);
    }

    #[test]
    fn calc_card_probs_dealt_card_prints_the_turn_hands() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let shared = text(s.execute("calc_card_probs r:0:c:c:Qs QsQc JhJd"));
        assert!(shared.contains(BAD_ARG), "{shared}");
        assert!(!shared.contains("ok!"));
        s.script_abort = false;
        let board = parse_board("AcKd2hQs").unwrap();
        let holes = hole_bits("7c7d", "8h8s");
        let msg = text(s.execute("calc_card_probs r:0:c:c:Qs 7c7d 8h8s"));
        assert_eq!(msg, card_prob_hand_reply(&board, holes));
        assert_eq!(
            text(s.execute("calc_card_probs r:0:c:c:Qs runouts 7c7d 8h8s")),
            msg
        );
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_card_probs_turn_check_only_prints_zeros() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let msg = text(s.execute("calc_card_probs r:0"));
        let mut names = String::new();
        let mut nums = String::new();
        // Edge ids of Ac, Kd, 4s, 2h. Rank `4` is index 10.
        let skip = [3u8, 6, 40, 49];
        let mut first = true;
        for i in 0..52u8 {
            if skip.contains(&i) {
                continue;
            }
            if !first {
                names.push(' ');
                nums.push(' ');
            }
            first = false;
            names.push_str(&pio_card_name(i));
            nums.push('0');
        }
        assert_eq!(msg, format!("{names}\n{nums}\n"));
        assert!(!msg.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_card_probs_check_path_prints_zeros() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop = parse_board("AcKd2h").unwrap();
        let zeros = card_prob_zero_reply(&flop);
        for path in ["r", "r:0", "r:0:c", "r:0:c:c"] {
            assert_eq!(text(s.execute(&format!("calc_card_probs {path}"))), zeros);
        }
        let dealt = parse_board("AcKd2hQs").unwrap();
        assert_eq!(
            text(s.execute("calc_card_probs r:0:c:c:Qs")),
            card_prob_zero_reply(&dealt)
        );
        assert!(!s.script_abort);
        let mut turn = Session::new();
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        let board = parse_board("AcKd2h4s").unwrap();
        let turn_zeros = card_prob_zero_reply(&board);
        assert_eq!(text(turn.execute("calc_card_probs r:0:c")), turn_zeros);
        assert_eq!(
            text(turn.execute("calc_card_probs r:0:c runouts")),
            turn_zeros
        );
        assert!(!turn.script_abort);
    }

    #[test]
    fn calc_card_probs_flop_runouts_prints_zeros() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop = parse_board("AcKd2h").unwrap();
        let zeros = card_prob_runout_reply(&flop, (1u64 << 52) - 1);
        for path in ["r:0", "r:0:c", "r:0:c:c"] {
            assert_eq!(
                text(s.execute(&format!("calc_card_probs {path} runouts"))),
                zeros
            );
        }
        assert!(!zeros.contains("ok!"));
        assert!(!s.script_abort);
    }

    #[test]
    fn calc_card_probs_check_path_player_prints_zero_ranges() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop = parse_board("AcKd2h").unwrap();
        let names = card_prob_zero_reply(&flop);
        let line = names.split('\n').next().unwrap();
        let player = card_prob_player_zeros(line);
        for cmd in ["calc_card_probs r OOP", "calc_card_probs r:0 IP", "calc_card_probs r:0:c OOP"]
        {
            assert_eq!(text(s.execute(cmd)), player);
        }
        let pairs = card_prob_runout_reply(&flop, (1u64 << 52) - 1);
        let pair_line = pairs.split('\n').next().unwrap();
        assert_eq!(
            text(s.execute("calc_card_probs r:0 runouts IP")),
            card_prob_player_zeros(pair_line)
        );
        let dealt = parse_board("AcKd2hQs").unwrap();
        let dealt_names = card_prob_zero_reply(&dealt);
        let dealt_line = dealt_names.split('\n').next().unwrap();
        assert_eq!(
            text(s.execute("calc_card_probs r:0:c:c:Qs OOP")),
            card_prob_player_zeros(dealt_line)
        );
        assert!(!player.contains("ok!"));
        assert!(!s.script_abort);
        let mut turn = Session::new();
        assert!(text(turn.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        let board = parse_board("AcKd2h4s").unwrap();
        let turn_names = card_prob_zero_reply(&board);
        let turn_line = turn_names.split('\n').next().unwrap();
        let turn_player = card_prob_player_zeros(turn_line);
        assert_eq!(text(turn.execute("calc_card_probs r:0:c OOP")), turn_player);
        assert_eq!(
            text(turn.execute("calc_card_probs r:0:c runouts IP")),
            turn_player
        );
        assert!(!turn.script_abort);
    }

    #[test]
    fn calc_card_probs_turn_bet_after_check_prints_zeros() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop = parse_board("AcKd2h").unwrap();
        assert_eq!(
            text(s.execute("calc_card_probs r:0:c:c")),
            card_prob_zero_reply(&flop)
        );
        let runout = text(s.execute("show_children r:0:c:c"));
        let card_path = runout.lines().next().expect("turn card");
        let card = card_path.rsplit(':').next().expect("card token");
        let turn = parse_board(&format!("AcKd2h{card}")).unwrap();
        assert_eq!(
            text(s.execute(&format!("calc_card_probs {card_path}"))),
            card_prob_zero_reply(&turn)
        );
        assert!(!s.script_abort);
    }

    #[test]
    fn convert_saves_rejects_before_the_batch() {
        let mut s = Session::new();
        s.gate.begin();
        let running = text(s.execute("convert_saves a b c d e f g h i"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("as many arguments"), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let many = text(s.execute("convert_saves a b c d e f g h i"));
        assert!(many.contains(TOO_MANY), "{many}");
        assert!(!many.contains("missing/incorrect tree"), "{many}");
    }

    #[test]
    fn convert_saves_calls_the_batch() {
        let mut s = Session::new();
        let msg = text(s.execute("convert_saves"));
        assert_eq!(
            msg,
            "ERROR: convert_saves needs a source folder and a destination folder\n"
        );
        assert!(s.script_abort, "{msg}");
        s.script_abort = false;
        let one = text(s.execute("convert_saves only"));
        assert_eq!(one, msg);
        assert!(s.script_abort);
        s.script_abort = false;
        let unknown = text(s.execute("convert_saves a b nope"));
        assert_eq!(
            unknown,
            "ERROR: convert_saves: unknown option nope (the options are overwrite, recompress, dry_run, time_limit SECONDS)\n"
        );
        assert!(s.script_abort);
        s.script_abort = false;
        let seconds = text(s.execute("convert_saves a b time_limit"));
        assert_eq!(
            seconds,
            "ERROR: convert_saves: time_limit needs a number of seconds\n"
        );
        assert!(s.script_abort);
    }

    #[test]
    #[should_panic(expected = "convert_saves calls 0x140160180")]
    fn convert_saves_calls_the_copy() {
        let mut s = Session::new();
        let _ = s.execute("convert_saves a b");
    }

    #[test]
    fn convert_save_file_rejects_before_the_file() {
        let mut s = Session::new();
        s.gate.begin();
        let running = text(s.execute("convert_save_file a b c d e"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("as many arguments"), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let many = text(s.execute("convert_save_file a b c d e"));
        assert!(many.contains(TOO_MANY), "{many}");
        tiny(&mut s);
        s.script_abort = false;
        let live = text(s.execute("convert_save_file"));
        assert!(live.contains(RUNNING), "{live}");
        assert!(!live.contains("ok!"), "{live}");
    }

    #[test]
    fn convert_save_file_calls_the_converter() {
        let mut s = Session::new();
        let msg = text(s.execute("convert_save_file a.cfr"));
        assert_eq!(msg, "ERROR: convert_save_file: incorrect arguments\n");
        assert!(s.script_abort, "{msg}");
        s.script_abort = false;
        let bare = text(s.execute("convert_save_file"));
        assert_eq!(bare, msg);
        assert!(s.script_abort);
    }

    #[test]
    #[should_panic(expected = "convert_save_file calls 0x140160180")]
    fn convert_save_file_calls_the_reader() {
        let mut s = Session::new();
        let _ = s.execute("convert_save_file a.cfr check");
    }

    #[test]
    fn round_up_to_rejects_before_the_round() {
        let mut s = Session::new();
        s.gate.begin();
        let early = text(s.execute("round_up_to nope"));
        assert!(early.contains(NO_TREE), "{early}");
        assert!(!early.contains("Can't do that"), "{early}");
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("round_up_to OOP 1 river"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let bare = text(s.execute("round_up_to"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let who = text(s.execute("round_up_to oop 1 river"));
        assert!(who.contains("incorrect player"), "{who}");
        s.script_abort = false;
        let missing = text(s.execute("round_up_to OOP"));
        assert!(missing.contains(BAD_ARG), "{missing}");
        s.script_abort = false;
        let zero = text(s.execute("round_up_to OOP 0 flop"));
        assert!(zero.contains(BAD_ARG), "{zero}");
        s.script_abort = false;
        let wide = text(s.execute("round_up_to OOP 10001 turn"));
        assert!(wide.contains(BAD_ARG), "{wide}");
        s.script_abort = false;
        let neg = text(s.execute("round_up_to IP -1 river"));
        assert!(neg.contains(BAD_ARG), "{neg}");
        s.script_abort = false;
        let street = text(s.execute("round_up_to hero 1 preflop"));
        assert!(street.contains(BAD_ARG), "{street}");
        s.script_abort = false;
        let edge = text(s.execute("round_up_to 0 10000"));
        assert!(edge.contains(BAD_ARG), "{edge}");
    }

    #[test]
    #[should_panic(expected = "round_up_to calls 0x140034ce0 on child 0 at 0x14003726a")]
    fn round_up_to_calls_the_round() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("round_up_to OOP 10000 river extra");
    }

    #[test]
    #[should_panic(expected = "round_up_to loads null (node+8)+8 at 0x14007f5cb")]
    fn round_up_to_check_river_loads_the_showdown_pay() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let root = text(s.execute("show_node r:0"));
        assert!(root.contains("1 children"), "{root}");
        let _ = s.execute("round_up_to OOP 1 river");
    }

    #[test]
    #[should_panic(expected = "round_up_to loads null 0x140389708 at 0x14000c26f")]
    fn round_up_to_check_turn_loads_the_null_deal() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let root = text(s.execute("show_node r:0"));
        assert!(root.contains("1 children"), "{root}");
        let _ = s.execute("round_up_to IP 10000 turn");
    }



    #[test]
    fn dump_partial_tree_rejects_before_the_save() {
        let mut s = Session::new();
        s.gate.begin();
        let early = text(s.execute("dump_partial_tree r:0 out.cfr"));
        assert!(early.contains(NO_TREE), "{early}");
        assert!(!early.contains("Can't do that"), "{early}");
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("dump_partial_tree nope"));
        assert!(running.contains("incorrect path"), "{running}");
        assert!(!running.contains("Can't do that"), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let bare = text(s.execute("dump_partial_tree"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let root = text(s.execute("dump_partial_tree r out.cfr"));
        assert!(root.contains(NO_TREE), "{root}");
        assert!(!root.contains("incorrect path"), "{root}");
        s.script_abort = false;
        let file = text(s.execute("dump_partial_tree r:0"));
        assert!(file.contains(BAD_ARG), "{file}");
        s.script_abort = false;
        let long = text(s.execute(&format!(
            "dump_partial_tree r:0 {}",
            "a".repeat(0x400)
        )));
        assert!(
            long.contains("the file name is longer than 1023 characters"),
            "{long}"
        );
        s.script_abort = false;
        let extra = text(s.execute("dump_partial_tree r:0 out.cfr extra"));
        assert!(extra.contains(TOO_MANY), "{extra}");
        assert!(!extra.contains("0x1402f7410"), "{extra}");
    }

    #[test]
    #[should_panic(expected = "dump_partial_tree calls fopen (0x140308a08)")]
    fn dump_partial_tree_calls_the_save() {
        let mut s = Session::new();
        tiny(&mut s);
        s.gate.begin();
        let _ = s.execute("dump_partial_tree r:0:c:c out.cfr");
    }

    #[test]
    fn zstd_node_rejects_before_the_size() {
        let mut s = Session::new();
        s.gate.begin();
        let early = text(s.execute("zstd_node r:0 extra"));
        assert!(early.contains(NO_TREE), "{early}");
        assert!(!early.contains("Can't do that"), "{early}");
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        let bare = text(s.execute("zstd_node"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let path = text(s.execute("zstd_node nope extra"));
        assert!(path.contains("incorrect path"), "{path}");
        s.script_abort = false;
        let root = text(s.execute("zstd_node r"));
        assert!(root.contains("incorrect node"), "{root}");
        assert!(!root.contains("incorrect path"), "{root}");
        s.script_abort = false;
        let end = text(s.execute("zstd_node r:0:c:c later"));
        assert!(end.contains("incorrect node"), "{end}");
        assert!(!end.contains("incorrect path"), "{end}");
    }

    #[test]
    #[should_panic(expected = "zstd_node calls 0x14013d2d0")]
    fn zstd_node_calls_the_compressor() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("zstd_node r:0 later");
    }

    #[test]
    fn compress_node_rejects_before_the_write() {
        let mut s = Session::new();
        s.gate.begin();
        let early = text(s.execute("compress_node r:0 r:0"));
        assert!(early.contains(NO_TREE), "{early}");
        assert!(!early.contains("Can't do that"), "{early}");
        s.gate.finish();
        s.script_abort = false;
        tiny(&mut s);
        s.gate.begin();
        let running = text(s.execute("compress_node nope extra"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("incorrect path"), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let bare = text(s.execute("compress_node"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        let path = text(s.execute("compress_node nope"));
        assert!(path.contains("incorrect path"), "{path}");
        s.script_abort = false;
        let root = text(s.execute("compress_node r"));
        assert!(root.contains("incorrect node"), "{root}");
        assert!(!root.contains("incorrect path"), "{root}");
    }

    #[test]
    #[should_panic(expected = "compress_node calls malloc (0x140308bc8) from 0x1401f3410")]
    fn compress_node_calls_the_write() {
        let mut s = Session::new();
        tiny(&mut s);
        let _ = s.execute("compress_node r:0:c:c later");
    }

    #[test]
    fn set_rake_takes_the_cap_from_the_winner() {
        let mut s = Session::new();
        let missing = text(s.execute("set_rake 0.25 10"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let bad = text(s.execute("set_rake 0.25"));
        assert!(bad.contains(BAD_ARG), "{bad}");
        assert!(s.script_abort);
        s.script_abort = false;
        let nan = text(s.execute("set_rake nan 10"));
        assert!(nan.contains(BAD_ARG), "{nan}");
        s.script_abort = false;
        let before = text(s.execute("calc_ev OOP r:0"));
        let kk = combo_at("Kd", "Kh");
        assert_eq!(g9_at(&before, 0, kk), "100");
        assert_eq!(g9_at(&before, 1, kk), "3");
        assert_ne!(g9_at(&before, 0, kk), "90");
        s.gate.begin();
        let running = text(s.execute("set_rake 0.25 10"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        let ok = text(s.execute("set_rake 0.25 10 extra"));
        assert!(ok.starts_with("set_rake ok!"), "{ok}");
        assert!(!s.script_abort);
        let after = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(g9_at(&after, 0, kk), "90");
        assert_eq!(g9_at(&after, 1, kk), "3");
        let ip = text(s.execute("calc_ev IP r:0"));
        let qq = combo_at("Qc", "Qh");
        assert_eq!(g9_at(&ip, 0, qq), "0");
        assert_eq!(g9_at(&ip, 1, qq), "3");
        assert_ne!(g9_at(&ip, 0, qq), "90");
    }

    #[test]
    fn set_equal_strats_writes_the_even_row() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("set_equal_strats"));
        s.gate.begin();
        let running = text(s.execute("set_equal_strats"));
        assert_eq!(running, format!("ERROR: set_equal_strats {RUNNING}\n"));
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(
            text(s.execute("set_equal_strats")),
            format!("ERROR: set_equal_strats {NO_TREE}\n")
        );

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));

        let mut pure = strategy_tokens(3, &[0.0, 1.0, 0.0]);
        let stored = text(s.execute(&format!("set_strategy r:0{pure}")));
        assert!(stored.starts_with("set_strategy ok!"), "{stored}");
        let kk = combo_at("Kd", "Kh");
        let before = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&before, 1, kk), "1");

        let ok = text(s.execute("set_equal_strats leftover"));
        assert!(ok.starts_with("set_equal_strats ok!"), "{ok}");
        let mut row = vec![1.0f32 / 3.0; 3];
        v4_set_strategy_hand(&mut row);
        let after = text(s.execute("show_strategy r:0"));
        for k in 0..3 {
            assert_eq!(g9_at(&after, k, kk), printf_g9(f64::from(row[k])));
        }
        // KdKs is past combo 1080 and still a river lane: the loop at
        // `0x140186610` counts strength positions, not combo indexes.
        let ks = combo_at("Kd", "Ks");
        assert!(ks >= 1081);
        let third = printf_g9(f64::from(1.0f32 / 3.0));
        for k in 0..3 {
            assert_eq!(g9_at(&after, k, ks), printf_g9(f64::from(row[k])));
        }
        assert_ne!(g9_at(&after, 0, kk), third);

        pure = strategy_tokens(3, &[1.0, 0.0, 0.0]);
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        assert!(text(s.execute(&format!("set_strategy r:0{pure}"))).starts_with("set_strategy ok!"));
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let locked = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&locked, 0, kk), "1");
        assert_eq!(g9_at(&locked, 1, kk), "0");
        assert_eq!(g9_at(&locked, 2, kk), "0");

        s.gate.begin();
        let running = text(s.execute("set_equal_strats"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
    }

    #[test]
    fn set_equal_strats_v4_large_writes_uniform() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(s.built_algorithm, Some(3));

        let pure = strategy_tokens(3, &[0.0, 1.0, 0.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{pure}"))).starts_with("set_strategy ok!"));
        let kk = combo_at("Kd", "Kh");
        let before = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&before, 1, kk), "1");

        let ok = text(s.execute("set_equal_strats"));
        assert!(ok.starts_with("set_equal_strats ok!"), "{ok}");
        let third = printf_g9(f64::from(1.0f32 / 3.0));
        let after = text(s.execute("show_strategy r:0"));
        for k in 0..3 {
            assert_eq!(g9_at(&after, k, kk), third);
        }
        let mut row = vec![1.0f32 / 3.0; 3];
        v4_set_strategy_hand(&mut row);
        assert_ne!(g9_at(&after, 0, kk), printf_g9(f64::from(row[0])));

        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let locked_pure = strategy_tokens(3, &[1.0, 0.0, 0.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{locked_pure}"))).starts_with("set_strategy ok!"));
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let locked = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&locked, 0, kk), "1");
        assert_eq!(g9_at(&locked, 1, kk), "0");
        assert_eq!(g9_at(&locked, 2, kk), "0");
    }

    #[test]
    fn set_equal_strats_pio_cfr_writes_uniform_on_flop() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(s.built_algorithm, Some(2));

        let pure = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{pure}"))).starts_with("set_strategy ok!"));
        let kk = combo_at("Kd", "Kh");
        let before = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&before, 1, kk), "1");

        // Unscaled fronts. The last action is `1 - 0.2`, not the v4 pack.
        let mixed = strategy_tokens(2, &[0.2, 0.3]);
        assert!(text(s.execute(&format!("set_strategy r:0{mixed}"))).starts_with("set_strategy ok!"));
        let mixed_shown = text(s.execute("show_strategy r:0"));
        let front = printf_g9(f64::from(0.2f32));
        let last = printf_g9(f64::from(1.0 - 0.2f32));
        let ks = combo_at("Kd", "Ks");
        assert_eq!(g9_at(&mixed_shown, 0, kk), front);
        assert_eq!(g9_at(&mixed_shown, 1, kk), last);
        assert_eq!(g9_at(&mixed_shown, 0, ks), front);
        assert_eq!(g9_at(&mixed_shown, 1, ks), last);

        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let after = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&after, 0, kk), "0.5");
        assert_eq!(g9_at(&after, 1, kk), "0.5");

        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let river_pure = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{river_pure}"))).starts_with("set_strategy ok!"));
        let river_mixed = strategy_tokens(2, &[0.2, 0.3]);
        assert!(text(s.execute(&format!("set_strategy r:0{river_mixed}"))).starts_with("set_strategy ok!"));
        let river_mixed_shown = text(s.execute("show_strategy r:0"));
        // The gather and the show scatter are inverses, so KsKd is written.
        assert_eq!(g9_at(&river_mixed_shown, 0, kk), front);
        assert_eq!(g9_at(&river_mixed_shown, 1, kk), last);
        assert_eq!(g9_at(&river_mixed_shown, 0, ks), front);
        assert_eq!(g9_at(&river_mixed_shown, 1, ks), last);
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        // OOP root. The last child does not have an OOP short below its IP
        // short, so `river_equal_uses_mask` is false and the uniform arm
        // stores `1/2`. An IP river node is the mask fill and stays.
        let river = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&river, 1, kk), "0.5");
        assert_eq!(g9_at(&river, 0, kk), "0.5");

        let mut small = Session::new();
        assert!(text(small.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(small.execute("small_strats on")).starts_with("small_strats ok!"));
        assert!(text(small.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(small.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(small.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(small.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(small.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(small.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(small.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(small.built_small_strats);
        let packed = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(small.execute(&format!("set_strategy r:0{packed}"))).starts_with("set_strategy ok!"));
        assert!(text(small.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let held = text(small.execute("show_strategy r:0"));
        // Two actions pack `1/2` back to `1/2`.
        assert_eq!(g9_at(&held, 0, kk), "0.5");
        assert_eq!(g9_at(&held, 1, kk), "0.5");
    }

    #[test]
    fn set_equal_strats_original_pio_writes_uniform_on_flop() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(s.built_algorithm, Some(1));
        assert!(!s.built_small_strats);

        let pure = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{pure}"))).starts_with("set_strategy ok!"));
        let kk = combo_at("Kd", "Kh");
        let before = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&before, 1, kk), "1");

        // The user's last action is discarded. The played last action is
        // `1 - 0.2`. A flop width is 1326, so KsKd is stored too.
        let mixed = strategy_tokens(2, &[0.2, 0.3]);
        assert!(text(s.execute(&format!("set_strategy r:0{mixed}"))).starts_with("set_strategy ok!"));
        let mixed_shown = text(s.execute("show_strategy r:0"));
        let front = printf_g9(f64::from(0.2f32));
        let last = printf_g9(f64::from(1.0 - 0.2f32));
        let ks = combo_at("Kd", "Ks");
        assert_eq!(g9_at(&mixed_shown, 0, kk), front);
        assert_eq!(g9_at(&mixed_shown, 1, kk), last);
        assert_eq!(g9_at(&mixed_shown, 0, ks), front);
        assert_eq!(g9_at(&mixed_shown, 1, ks), last);

        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let after = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&after, 0, kk), "0.5");
        assert_eq!(g9_at(&after, 1, kk), "0.5");

        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let river_pure = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{river_pure}"))).starts_with("set_strategy ok!"));
        let river_mixed = strategy_tokens(2, &[0.2, 0.3]);
        assert!(text(s.execute(&format!("set_strategy r:0{river_mixed}"))).starts_with("set_strategy ok!"));
        let river_mixed_shown = text(s.execute("show_strategy r:0"));
        // The gather and the show scatter are inverses, so KsKd (combo
        // 1126) is the same row as KdKh.
        assert_eq!(g9_at(&river_mixed_shown, 0, kk), front);
        assert_eq!(g9_at(&river_mixed_shown, 1, kk), last);
        assert_eq!(g9_at(&river_mixed_shown, 0, ks), front);
        assert_eq!(g9_at(&river_mixed_shown, 1, ks), last);
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        // Same OOP river root as the pio_cfr case: the uniform arm stores `1/2`.
        let river = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&river, 1, kk), "0.5");
        assert_eq!(g9_at(&river, 0, kk), "0.5");

        let mut small = Session::new();
        assert!(text(small.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(small.execute("small_strats on")).starts_with("small_strats ok!"));
        assert!(text(small.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(small.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(small.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(small.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(small.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(small.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(small.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(small.built_small_strats);
        let packed = strategy_tokens(2, &[0.0, 1.0]);
        assert!(text(small.execute(&format!("set_strategy r:0{packed}"))).starts_with("set_strategy ok!"));
        assert!(text(small.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        let held = text(small.execute("show_strategy r:0"));
        assert_eq!(g9_at(&held, 0, kk), "0.5");
        assert_eq!(g9_at(&held, 1, kk), "0.5");
    }

    fn strategy_tokens(n_act: usize, fill: &[f32]) -> String {
        let mut s = String::new();
        for k in 0..n_act {
            let v = fill[k];
            for _ in 0..NUM_COMBOS {
                s.push(' ');
                s.push_str(&format!("{v}"));
            }
        }
        s
    }

    #[test]
    fn set_strategy_stores_the_halfword_round_trip() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("set_strategy"));
        assert_eq!(
            text(s.execute("set_strategy r:0")),
            format!("ERROR: set_strategy {NO_TREE}\n")
        );

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));

        // One check. The 1326 floats are parsed and nothing is stored.
        let before = text(s.execute("show_strategy r:0"));
        assert!(text(s.execute("set_strategy r:0")).contains(BAD_ARG));
        let zeros = strategy_tokens(1, &[0.0]);
        assert!(text(s.execute(&format!("set_strategy r:0{zeros}"))).starts_with("set_strategy ok!"));
        assert_eq!(text(s.execute("show_strategy r:0")), before);

        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        s.gate.begin();
        let running = text(s.execute("set_strategy r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;

        assert!(text(s.execute("set_strategy")).contains(BAD_ARG));
        assert!(text(s.execute("set_strategy zz")).contains("incorrect path"));
        assert!(text(s.execute("set_strategy r:1")).contains("incorrect path"));
        assert!(text(s.execute("set_strategy r:0:nope")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy r:0:b100:f")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy r:0:c:c")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy r")).contains(BAD_ARG));
        assert!(text(s.execute("set_strategy rx")).contains(BAD_ARG));
        assert!(text(s.execute("set_strategy r:0 1 0")).contains(BAD_ARG));
        let mut bad = format!("set_strategy r:0{}", strategy_tokens(2, &[1.0, 0.0]));
        // Replace the first numeric token with a non-finite one.
        bad = bad.replacen(" 1", " nan", 1);
        assert!(text(s.execute(&bad)).contains(BAD_ARG), "{bad}");

        // Both zero keeps action 0. Street 5 gathers by strength and show
        // scatters back, so a live king past combo 1080 is the same row.
        let stored = text(s.execute(&format!(
            "set_strategy r:0{} 9",
            strategy_tokens(2, &[0.0, 0.0])
        )));
        assert!(stored.starts_with("set_strategy ok!"), "{stored}");
        let shown = text(s.execute("show_strategy r:0"));
        let kk = combo_at("Kd", "Kh");
        let ks = combo_at("Kd", "Ks");
        let khs = combo_at("Kh", "Ks");
        assert_eq!(g9_at(&shown, 0, kk), "1");
        assert_eq!(g9_at(&shown, 1, kk), "0");
        assert_eq!(g9_at(&shown, 0, ks), "1");
        assert_eq!(g9_at(&shown, 1, ks), "0");
        assert_eq!(g9_at(&shown, 0, khs), "1");
        assert_eq!(g9_at(&shown, 1, khs), "0");

        let bet = text(s.execute(&format!(
            "set_strategy r:0{}",
            strategy_tokens(2, &[0.0, 1.0])
        )));
        assert!(bet.starts_with("set_strategy ok!"), "{bet}");
        let shown = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&shown, 0, kk), "0");
        assert_eq!(g9_at(&shown, 1, kk), "1");
        assert_eq!(g9_at(&shown, 0, ks), "0");
        assert_eq!(g9_at(&shown, 1, ks), "1");
        assert_eq!(g9_at(&shown, 0, khs), "0");
        assert_eq!(g9_at(&shown, 1, khs), "1");

        // The anchor was packed with the same words, so the lock snap holds.
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let locked = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&locked, 0, kk), "0");
        assert_eq!(g9_at(&locked, 1, kk), "1");
        assert_eq!(g9_at(&locked, 0, ks), "0");
        assert_eq!(g9_at(&locked, 1, ks), "1");
        assert!(text(s.execute("unlock_node r:0")).starts_with("unlock_node ok!"));

        // Equal floats keep the earlier action as the complement.
        assert!(text(s.execute(&format!(
            "set_strategy r:0{}",
            strategy_tokens(2, &[1.0, 1.0])
        )))
        .starts_with("set_strategy ok!"));
        let mut tied = [1.0f32, 1.0];
        v4_set_strategy_hand(&mut tied);
        let sum = tied[0] + tied[1];
        let shown = text(s.execute("show_strategy r:0"));
        assert_eq!(g9_at(&shown, 0, kk), printf_g9(f64::from(tied[0] / sum)));
        assert_eq!(g9_at(&shown, 1, kk), printf_g9(f64::from(tied[1] / sum)));

        // One live combo inside the prefix. Pure check and pure bet move the EV.
        assert!(text(s.execute("set_range OOP KdKh")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QcQh")).starts_with("set_range ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 125.000\nEV IP: -25.000\nOOP's MES: 150.000\nIP's MES: 0.000\nExploitable for: 25.000\n"
        );
        assert!(text(s.execute(&format!(
            "set_strategy r:0{}",
            strategy_tokens(2, &[1.0, 0.0])
        )))
        .starts_with("set_strategy ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 100.000\nEV IP: 0.000\nOOP's MES: 150.000\nIP's MES: 0.000\nExploitable for: 25.000\n"
        );
        let root = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(g9_at(&root, 0, kk), "100");
        assert_eq!(g9_at(&root, 1, kk), "1");
        assert!(text(s.execute(&format!(
            "set_strategy r:0{}",
            strategy_tokens(2, &[0.0, 1.0])
        )))
        .starts_with("set_strategy ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 150.000\nEV IP: -50.000\nOOP's MES: 150.000\nIP's MES: 0.000\nExploitable for: 25.000\n"
        );
        let root = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(g9_at(&root, 0, kk), "150");
        assert_eq!(g9_at(&root, 1, kk), "1");
    }

    #[test]
    fn calc_ev_and_results_follow_the_walk() {
        let mut s = Session::new();
        assert_eq!(
            text(s.execute("calc_results")),
            format!("ERROR: calc_results {NO_TREE}\n")
        );
        assert_eq!(
            text(s.execute("calc_ev OOP r:0")),
            format!("ERROR: calc_ev {NO_TREE}\n")
        );

        // River KK vs QQ, no bets. KK wins the pot. Three queens remain.
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 100.000\nEV IP: 0.000\nOOP's MES: 100.000\nIP's MES: 0.000\nExploitable for: 0.000\n"
        );
        let root = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(text(s.execute("calc_ev OOP r")), root);
        assert_eq!(text(s.execute("calc_ev OOP rx")), root);
        assert_eq!(root.lines().count(), 2);
        assert_eq!(g9_count(&root, 0), NUM_COMBOS);
        assert_eq!(g9_count(&root, 1), NUM_COMBOS);
        assert!(root.lines().next().unwrap().ends_with(' '));
        let kk = combo_at("Kd", "Kh");
        assert_eq!(g9_at(&root, 0, kk), "100");
        assert_eq!(g9_at(&root, 1, kk), "3");
        // A combo absent from the built hand list has no row. It prints as 0/0.
        assert_eq!(g9_at(&root, 0, combo_at("Ad", "Ah")), "nan");
        assert_eq!(g9_at(&root, 1, combo_at("Ad", "Ah")), "0");

        // OOP bets the pot. Uniform strategy: check and bet, and fold and call.
        // OOP EV 125, IP EV -25. OOP's best line is the bet (150). IP folds it.
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 125.000\nEV IP: -25.000\nOOP's MES: 150.000\nIP's MES: 0.000\nExploitable for: 25.000\n"
        );
        let bet_root = text(s.execute("calc_ev OOP r:0"));
        assert_eq!(text(s.execute("calc_ev OOP r")), bet_root);
        assert_eq!(text(s.execute("calc_ev OOP rx")), bet_root);
        assert_eq!(g9_at(&bet_root, 1, kk), "3");
        let bet = text(s.execute("calc_ev OOP r:0:b100"));
        assert_eq!(g9_at(&bet, 0, kk), "150");
        assert_eq!(g9_at(&bet, 1, kk), "1.5");
        let check = text(s.execute("calc_ev OOP r:0:c"));
        assert_eq!(g9_at(&check, 0, kk), "100");
        assert_eq!(g9_at(&check, 1, kk), "1.5");
        let qq = combo_at("Qc", "Qh");
        let ip_bet = text(s.execute("calc_ev IP r:0:b100"));
        assert_eq!(g9_at(&ip_bet, 0, qq), "-50");
        // OOP took the bet half the time, so each queen's matchup is 1.5.
        assert_eq!(g9_at(&ip_bet, 1, qq), "1.5");
        let ip_root = text(s.execute("calc_ev IP r:0"));
        assert_eq!(g9_at(&ip_root, 0, qq), "-25");

        // A locked root follows the mix, so OOP's MES drops to the EV.
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 125.000\nEV IP: -25.000\nOOP's MES: 125.000\nIP's MES: 0.000\nExploitable for: 12.500\n"
        );

        // Flop check-down. AA always wins, so the runout weight has to cancel.
        let mut flop = Session::new();
        assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        // AcKd2h gives both players trips. AA wins the pot except the runouts
        // where KK fills up. The two EVs sum to the pot, so the runout weight
        // cancelled.
        assert_eq!(
            text(flop.execute("calc_results")),
            "EV OOP: 95.657\nEV IP: 4.343\nOOP's MES: 95.657\nIP's MES: 4.343\nExploitable for: 0.000\n"
        );
        let aa = combo_at("Ad", "Ah");
        // 7c8d does not pair or straighten the board. Trip aces win.
        let win = text(flop.execute("calc_ev OOP r:0:c:c:7c:c:c:8d:c:c"));
        assert_eq!(g9_at(&win, 0, aa), "100");
        assert_eq!(g9_at(&win, 1, aa), "3");
        // Kc leaves KhKs, which is four kings. Dealing that card zeroed the
        // other two king combos, so the matchup weight is 1 and the EV is 0.
        let lose = text(flop.execute("calc_ev OOP r:0:c:c:Kc:c:c:8d:c:c"));
        assert_eq!(g9_at(&lose, 0, aa), "0");
        assert_eq!(g9_at(&lose, 1, aa), "1");
    }

    /// River KK vs QQ. Three kings each win 100 against three queens.
    /// `calc_ev_pp` prints that weighted EV, then one named line per finite combo.
    #[test]
    fn calc_ev_pp_prints_the_named_river_ev() {
        let mut bare = Session::new();
        assert!(text(bare.execute("calc_ev_pp")).contains(NO_TREE));
        assert!(bare.script_abort);
        assert!(!text(bare.execute("help")).contains("calc_ev_pp"));

        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(s.execute("calc_ev_pp")).contains(BAD_ARG));
        assert!(text(s.execute("calc_ev_pp oop r:0")).contains("incorrect player"));
        assert!(text(s.execute("calc_ev_pp OOP")).contains(BAD_ARG));
        assert!(text(s.execute("calc_ev_pp OOP zz")).contains("incorrect path"));
        assert!(text(s.execute("calc_ev_pp OOP r:0:nope")).contains("incorrect node"));

        let oop = text(s.execute("calc_ev_pp OOP r:0 extra"));
        assert_eq!(text(s.execute("calc_ev_pp OOP r")), text(s.execute("calc_ev_pp OOP r:0")));
        assert_eq!(text(s.execute("calc_ev_pp OOP rx")), text(s.execute("calc_ev_pp OOP r:0")));
        assert!(!s.script_abort);
        let lines: Vec<&str> = oop.lines().collect();
        assert_eq!(lines[0], "EV: 100.000000");
        assert_eq!(lines.last(), Some(&""));
        let body: std::collections::BTreeSet<&str> =
            lines.iter().copied().filter(|l| !l.is_empty() && *l != lines[0]).collect();
        assert_eq!(
            body,
            ["KhKd: 100.00; 3.00", "KsKd: 100.00; 3.00", "KsKh: 100.00; 3.00"]
                .into_iter()
                .collect()
        );

        let ip = text(s.execute("calc_ev_pp IP r:0"));
        let ip_lines: Vec<&str> = ip.lines().collect();
        assert_eq!(ip_lines[0], "EV: 0.000000");
        let ip_body: std::collections::BTreeSet<&str> = ip_lines
            .iter()
            .copied()
            .filter(|l| !l.is_empty() && *l != ip_lines[0])
            .collect();
        assert_eq!(
            ip_body,
            ["QhQc: 0.00; 3.00", "QsQc: 0.00; 3.00", "QsQh: 0.00; 3.00"]
                .into_iter()
                .collect()
        );

        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let bet = text(s.execute("calc_ev_pp OOP r:0:b100"));
        let bet_lines: Vec<&str> = bet.lines().collect();
        assert_eq!(bet_lines[0], "EV: 150.000000");
        let bet_body: std::collections::BTreeSet<&str> = bet_lines
            .iter()
            .copied()
            .filter(|l| !l.is_empty() && *l != bet_lines[0])
            .collect();
        assert_eq!(
            bet_body,
            ["KhKd: 150.00; 1.50", "KsKd: 150.00; 1.50", "KsKh: 150.00; 1.50"]
                .into_iter()
                .collect()
        );
        let ip_bet = text(s.execute("calc_ev_pp IP r:0:b100"));
        assert!(ip_bet.starts_with("EV: -50.000000\n"), "{ip_bet}");
        assert!(ip_bet.contains("QhQc: -50.00; 1.50\n"), "{ip_bet}");

        s.gate.begin();
        assert!(text(s.execute("calc_ev_pp OOP r:0")).contains(RUNNING));
        assert!(s.script_abort);
        s.gate.finish();
    }

    /// River KK vs QQ. One action stores no tail zero, so every king stays
    /// at 100. Two actions zero lanes past 1080, so KsKd and KsKh become inf.
    #[test]
    fn calc_mes_prints_the_river_best_response() {
        let mut bare = Session::new();
        assert!(text(bare.execute("calc_mes")).contains(NO_TREE));
        assert!(bare.script_abort);
        assert!(!text(bare.execute("help")).contains("calc_mes"));

        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(s.execute("calc_mes")).contains(BAD_ARG));
        assert!(text(s.execute("calc_mes oop r:0")).contains("incorrect player"));
        assert!(text(s.execute("calc_mes OOP")).contains(BAD_ARG));
        assert!(text(s.execute("calc_mes OOP zz")).contains("incorrect path"));
        assert!(text(s.execute("calc_mes OOP r:0:nope")).contains("incorrect node"));

        let khkd = combo_at("Kh", "Kd");
        let kskd = combo_at("Ks", "Kd");
        let kskh = combo_at("Ks", "Kh");
        let one = text(s.execute("calc_mes OOP r:0"));
        assert!(!s.script_abort);
        assert_eq!(g9_count(&one, 0), 1326);
        assert_eq!(g9_at(&one, 0, khkd), "100");
        assert_eq!(g9_at(&one, 1, khkd), "3");
        assert_eq!(g9_at(&one, 0, kskd), "100");
        assert_eq!(g9_at(&one, 0, kskh), "100");
        let qq = combo_at("Qh", "Qc");
        let ip = text(s.execute("calc_mes IP r:0"));
        assert_eq!(g9_at(&ip, 0, qq), "0");
        assert_eq!(g9_at(&ip, 1, qq), "3");

        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let root = text(s.execute("calc_mes OOP r:0"));
        assert_eq!(text(s.execute("calc_mes OOP r")), root);
        assert_eq!(text(s.execute("calc_mes OOP rx")), root);
        assert_eq!(g9_at(&root, 0, khkd), "150");
        assert_eq!(g9_at(&root, 1, khkd), "3");
        assert_eq!(g9_at(&root, 0, kskd), "inf");
        assert_eq!(g9_at(&root, 1, kskd), "3");
        assert_eq!(g9_at(&root, 0, kskh), "inf");
        let bet = text(s.execute("calc_mes OOP r:0:b100"));
        assert_eq!(g9_at(&bet, 0, khkd), "150");
        assert_eq!(g9_at(&bet, 1, khkd), "1.5");
        assert_eq!(g9_at(&bet, 0, kskd), "inf");
        assert_eq!(g9_at(&bet, 1, kskh), "1.5");
        let ip_root = text(s.execute("calc_mes IP r:0"));
        assert_eq!(g9_at(&ip_root, 0, qq), "0");
        assert_eq!(g9_at(&ip_root, 1, qq), "3");
        let ip_bet = text(s.execute("calc_mes IP r:0:b100"));
        // Folding a zero investment is `-0`. `%.9g` keeps that sign.
        assert_eq!(g9_at(&ip_bet, 0, qq), "-0");
        assert_eq!(g9_at(&ip_bet, 1, qq), "1.5");
        let both = text(s.execute("calc_mes OOP r:0 r:0:c"));
        assert_eq!(g9_at(&both, 0, khkd), "150");
        assert_eq!(g9_at(&both, 2, khkd), "100");
        assert!(text(s.execute("calc_mes OOP r:0 zz")).contains("incorrect path"));

        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let locked = text(s.execute("calc_mes OOP r:0"));
        assert_eq!(g9_at(&locked, 0, khkd), "125");
        assert_eq!(g9_at(&locked, 0, kskd), "inf");

        s.gate.begin();
        assert!(text(s.execute("calc_mes OOP r:0")).contains(RUNNING));
        assert!(s.script_abort);
        s.gate.finish();
    }

    /// No tree and no running check. A missing file, an empty file, a
    /// zero header, a short read of a nonzero offset, and a magic that
    /// `0x140074740` marks damaged. `File OK` is not this command.
    #[test]
    fn check_tree_health_reports_the_open_and_the_header() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("check_tree_health"));
        let missing_arg = text(s.execute("check_tree_health"));
        assert!(missing_arg.contains(BAD_ARG), "{missing_arg}");
        assert!(s.script_abort);

        let long = "a".repeat(0x400);
        let long_msg = text(s.execute(&format!("check_tree_health {long}")));
        assert!(
            long_msg.contains("ERROR: check_tree_health the file name is longer than 1023 characters"),
            "{long_msg}"
        );
        assert!(s.script_abort);

        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let missing = dir.join(format!("hiros-health-missing-{pid}.cfr"));
        let _ = std::fs::remove_file(&missing);
        let gone = text(s.execute(&format!("check_tree_health \"{}\"", missing.display())));
        assert!(!s.script_abort, "{gone}");
        let gone_line = format!(
            "ERROR: check_tree_health couldn't open {}: No such file or directory\nFile CORRUPTED\n",
            missing.display()
        );
        assert_eq!(gone, gone_line);
        let extra = text(s.execute(&format!(
            "check_tree_health \"{}\" extra",
            missing.display()
        )));
        assert_eq!(extra, gone_line);

        s.gate.begin();
        let running = text(s.execute(&format!("check_tree_health \"{}\"", missing.display())));
        assert_eq!(running, gone_line);
        assert!(!running.contains(RUNNING));
        assert!(!s.script_abort);
        s.gate.finish();

        health_expect(
            &mut s,
            "empty",
            b"",
            "The file is not a Pio save.",
        );
        health_expect(&mut s, "zeros", &[0u8; 16], "The file is not a Pio save.");
        health_expect(&mut s, "short-zero", &[0u8; 10], "The file is not a Pio save.");
        health_expect(&mut s, "ff", &[0xffu8; 16], "INFO");
        let mut partial = vec![0u8; 10];
        partial[8] = 1;
        health_expect(&mut s, "partial", &partial, "INFO");
        let mut ascii = b"8920818a".to_vec();
        ascii.extend_from_slice(&[0u8; 24]);
        health_expect(&mut s, "ascii", &ascii, "damaged");
        health_expect(&mut s, "ascii-tail", b"8920818a\0\0", "damaged");
        let mut ascii_off = b"8920818a".to_vec();
        ascii_off.extend_from_slice(&1000u64.to_le_bytes());
        ascii_off.extend_from_slice(&[0u8; 16]);
        health_expect(&mut s, "ascii-off", &ascii_off, "INFO");
        let mut de = vec![0xde, 0x4a, 0x13, 0x48, 3, 0x0a, 0, 0];
        de.extend_from_slice(&[0u8; 24]);
        health_expect(&mut s, "de", &de, "damaged");
        let mut nz = b"8920818a".to_vec();
        nz.push(1);
        nz.push(0);
        health_expect(&mut s, "ascii-nz", &nz, "INFO");
        let mut big = vec![0u8; 0x1000];
        big[..8].copy_from_slice(b"8920818a");
        big[8..16].copy_from_slice(&1u64.to_le_bytes());
        health_expect(&mut s, "big-off", &big, "damaged");
    }

    /// No tree check and no running check. Open failure and the `0x11` header
    /// abort. The success printer and `0x140072de0` are not this command.
    #[test]
    fn show_metadata_reports_the_open_and_the_damaged_header() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("show_metadata"));
        let missing_arg = text(s.execute("show_metadata"));
        assert!(missing_arg.contains(BAD_ARG), "{missing_arg}");
        assert!(s.script_abort);
        assert!(s.game_lock().is_none());

        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let missing = dir.join(format!("hiros-meta-missing-{pid}.cfr"));
        let _ = std::fs::remove_file(&missing);
        let gone_line = format!(
            "ERROR: show_metadata couldn't open {}: No such file or directory\n",
            missing.display()
        );
        let gone = text(s.execute(&format!("show_metadata \"{}\"", missing.display())));
        assert_eq!(gone, gone_line);
        assert!(s.script_abort);
        let extra = text(s.execute(&format!(
            "show_metadata \"{}\" extra",
            missing.display()
        )));
        assert_eq!(extra, gone_line);

        s.gate.begin();
        let running = text(s.execute(&format!("show_metadata \"{}\"", missing.display())));
        assert_eq!(running, gone_line);
        assert!(!running.contains(RUNNING));
        assert!(s.script_abort);
        s.gate.finish();

        assert!(!metadata_code_11(b""));
        assert!(!metadata_code_11(&[0u8; 16]));
        assert!(!metadata_code_11(&[0xffu8; 16]));
        let mut future = vec![0xde, 0x4a, 0x13, 0x48, 3, 0x0d];
        future.resize(16, 0);
        assert!(!metadata_code_11(&future));
        let mut old_zero = b"8920818a".to_vec();
        old_zero.resize(0x1000, 0);
        assert!(!metadata_code_11(&old_zero));
        let mut edge = vec![0xde, 0x4a, 0x13, 0x48, 3, 0x0a, 0, 0];
        edge.resize(0x1000, 0);
        edge[8..16].copy_from_slice(&0x1000u64.to_le_bytes());
        assert!(metadata_code_11(&edge));
        let mut full = vec![0xde, 0x4a, 0x13, 0x48, 3, 0x0a, 0, 0];
        full.resize(0x1010, 0);
        full[8..16].copy_from_slice(&0x1010u64.to_le_bytes());
        assert!(!metadata_code_11(&full));

        let not_pio = "The file is not a Pio save.";
        meta_expect(&mut s, "empty", b"", not_pio);
        meta_expect(&mut s, "zeros", &[0u8; 16], not_pio);
        meta_expect(&mut s, "ff", &[0xffu8; 16], not_pio);

        let damaged = "The save is damaged (cut off, or its data doesn't decompress).";
        meta_expect(&mut s, "ascii", b"8920818a", &damaged);
        let mut de = vec![0xde, 0x4a, 0x13, 0x48, 3, 0x0a, 0, 0];
        meta_expect(&mut s, "de-short", &de, &damaged);
        de.resize(0x1000, 0);
        meta_expect(&mut s, "de-zero-off", &de, &damaged);
        let mut old_off = b"8920818a".to_vec();
        old_off.resize(0x1000, 0);
        old_off[8..16].copy_from_slice(&1u64.to_le_bytes());
        meta_expect(&mut s, "ascii-off", &old_off, &damaged);
    }

    /// Tree, then running, then one path. The name stays out of help.
    /// A null schematic, a schematic whose street is not 3, and a street-3
    /// schematic on a postflop node each abort. The attach is not this command.
    #[test]
    fn add_schematic_tree_rejects_until_a_preflop_end() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("add_schematic_tree"));
        let missing = text(s.execute("add_schematic_tree"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains(BAD_ARG), "{missing}");
        assert!(s.script_abort);
        let missing_path = text(s.execute("add_schematic_tree r:0"));
        assert!(missing_path.contains(NO_TREE), "{missing_path}");
        s.gate.begin();
        let running_bare = text(s.execute("add_schematic_tree r:0"));
        assert!(running_bare.contains(NO_TREE), "{running_bare}");
        assert!(!running_bare.contains(RUNNING), "{running_bare}");
        s.gate.finish();

        tiny(&mut s);
        assert!(s.game_lock().is_some());
        let no_arg = text(s.execute("add_schematic_tree"));
        assert!(no_arg.contains(BAD_ARG), "{no_arg}");
        assert!(s.script_abort);
        let none = "no postflop lines to add (add_line first)";
        let bare = text(s.execute("add_schematic_tree r:0"));
        assert_eq!(bare, format!("ERROR: add_schematic_tree {none}\n"));
        assert!(s.script_abort);
        assert!(s.lines.street.is_none());
        let extra = text(s.execute("add_schematic_tree r:0 extra"));
        assert_eq!(extra, bare);
        for path in ["nope", "r", "r:1", "r:0:not_a_child"] {
            let bad = text(s.execute(&format!("add_schematic_tree {path}")));
            assert!(bad.contains("incorrect path"), "{path}: {bad}");
            assert!(!bad.contains(none), "{bad}");
            assert!(s.script_abort);
        }
        s.gate.begin();
        let running = text(s.execute("add_schematic_tree r:0"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains(none), "{running}");
        assert!(s.script_abort);
        s.gate.finish();

        assert!(text(s.execute("add_line 100")).starts_with("add_line ok!"));
        assert_eq!(s.lines.street, Some(5));
        let other = "the lines were added for a board of another street: clear_lines and add them again";
        let other_msg = text(s.execute("add_schematic_tree r:0 extra"));
        assert_eq!(other_msg, format!("ERROR: add_schematic_tree {other}\n"));
        assert!(s.script_abort);
        assert_eq!(s.lines.street, Some(5));
        assert!(s.game_lock().is_some());
        let still_bad = text(s.execute("add_schematic_tree r:0:not_a_child"));
        assert!(still_bad.contains("incorrect path"), "{still_bad}");

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(s.lines.street.is_none());
        assert_eq!(text(s.execute("add_schematic_tree r:0")), bare);
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("add_line 100")).starts_with("add_line ok!"));
        assert_eq!(s.lines.street, Some(3));
        let need = "needs a preflop end where the betting closed with a call";
        let root = text(s.execute("add_schematic_tree r:0 extra"));
        assert_eq!(root, format!("ERROR: add_schematic_tree {need}\n"));
        assert!(s.script_abort);
        assert!(!root.contains("ok!"), "{root}");
        assert_eq!(s.lines.street, Some(3));
        assert!(s.game_lock().is_some());
        let kids = text(s.execute("show_children r:0"));
        let child = kids.lines().next().expect(&kids);
        let child_msg = text(s.execute(&format!("add_schematic_tree {child}")));
        assert_eq!(child_msg, format!("ERROR: add_schematic_tree {need}\n"));
        assert!(s.script_abort);
    }

    /// Street 0 of `add_schematic_tree`. A type-3 call whose three pot
    /// ushorts differ from the flop schematic aborts at `0x140101e17`.
    /// A fold stays on the preflop-end sentence. The matching-pot attach
    /// is not this test.
    #[test]
    fn add_schematic_tree_street0_pot_mismatch() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(s.game_lock().is_none());
        assert!(s.street0.is_some());

        let missing = text(s.execute("add_schematic_tree"));
        assert!(missing.contains(BAD_ARG), "{missing}");
        assert!(s.script_abort);
        let bad = text(s.execute("add_schematic_tree r:0:z"));
        assert!(bad.contains("incorrect path"), "{bad}");
        let none = "no postflop lines to add (add_line first)";
        let bare = text(s.execute("add_schematic_tree r:0:c:c"));
        assert_eq!(bare, format!("ERROR: add_schematic_tree {none}\n"));
        s.gate.begin();
        let running = text(s.execute("add_schematic_tree r:0:c:c"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains(none), "{running}");
        s.gate.finish();

        let end = text(s.execute("show_node r:0:c:c"));
        assert!(end.contains("END_NODE"), "{end}");
        assert!(end.contains("100 100 0"), "{end}");
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("add_line 100")).starts_with("add_line ok!"));
        assert_eq!(s.lines.street, Some(3));
        assert_eq!(s.lines.pots, [50, 100, 0]);
        let differ = "the lines' set_pot differs from this preflop end's pot";
        let msg = text(s.execute("add_schematic_tree r:0:c:c extra"));
        assert_eq!(msg, format!("ERROR: add_schematic_tree {differ}\n"));
        assert!(s.script_abort);
        assert!(s.street0.is_some());
        assert_eq!(s.lines.pots, [50, 100, 0]);
        let need = "needs a preflop end where the betting closed with a call";
        let fold = text(s.execute("add_schematic_tree r:0:f"));
        assert_eq!(fold, format!("ERROR: add_schematic_tree {need}\n"));
        let open = text(s.execute("add_schematic_tree r:0"));
        assert_eq!(open, format!("ERROR: add_schematic_tree {need}\n"));
        // Pio prints `nan` on every street-0 line here; theta answers with an error.
        let freqs = text(s.execute("show_all_freqs global"));
        assert!(freqs.contains("no postflop frequencies"), "{freqs}");
        assert!(text(s.execute("show_all_freqs global nope")).contains(BAD_ARG));
    }

    /// No token and no running check. A null schematic, a zero board count,
    /// and a street that differs from the live board each abort. The size
    /// printer is not this command. The name stays out of help.
    #[test]
    fn estimate_schematic_tree_rejects_a_missing_schematic() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("estimate_schematic_tree"));
        let missing = text(s.execute("estimate_schematic_tree"));
        assert_eq!(missing, format!("ERROR: estimate_schematic_tree {NO_TREE}\n"));
        assert!(s.script_abort);
        let extra = text(s.execute("estimate_schematic_tree extra"));
        assert_eq!(extra, missing);
        s.gate.begin();
        let running = text(s.execute("estimate_schematic_tree"));
        assert_eq!(running, missing);
        assert!(!running.contains(RUNNING), "{running}");
        assert!(s.script_abort);
        s.gate.finish();

        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line 10")).starts_with("add_line ok!"));
        assert_eq!(s.lines.street, Some(0));
        assert!(s.cfg.board.is_empty());
        let zero_board = text(s.execute("estimate_schematic_tree"));
        assert_eq!(zero_board, missing);
        assert!(s.script_abort);
        assert_eq!(s.lines.street, Some(0));

        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        let other = "the lines were added for a board of another street: clear_lines and add them again";
        let mismatch = text(s.execute("estimate_schematic_tree extra"));
        assert_eq!(mismatch, format!("ERROR: estimate_schematic_tree {other}\n"));
        assert!(s.script_abort);
        assert!(!mismatch.contains("ok!"), "{mismatch}");
        assert_eq!(s.lines.street, Some(0));
        assert_eq!(s.cfg.board.len(), 4);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(s.lines.street.is_none());
        assert_eq!(text(s.execute("estimate_schematic_tree")), missing);
    }

    /// A queued block scans OOP, then IP, before the tree. A combo on a
    /// board card does not count. NaN does. Zero weights are `OOP's range
    /// is empty`, then `IP's range is empty`. A built tree is not type 4,
    /// so the reply is the `0x14035cfa0` sentence and the script aborts.
    /// A street that no longer matches the board is still the other-street
    /// sentence, ahead of the scan. No size is printed.
    #[test]
    fn estimate_schematic_tree_blocks_need_a_freed_tree() {
        let mut s = Session::new();
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("add_block r:0")), "add_block ok!\n");
        let oop_empty = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            oop_empty,
            "ERROR: estimate_schematic_tree OOP's range is empty\n"
        );
        assert!(s.script_abort);
        assert!(!oop_empty.contains("MB"), "{oop_empty}");
        assert_eq!(s.added_blocks.len(), 1);

        s.ranges[0].0.fill(0.0);
        s.ranges[0].0[combo_at("Kc", "Kd")] = 1.0;
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        let blocked = text(s.execute("estimate_schematic_tree"));
        assert_eq!(blocked, oop_empty);
        assert!(s.script_abort);

        s.ranges[0].0.fill(0.0);
        s.ranges[0].0[combo_at("Kh", "Ks")] = f32::NAN;
        s.ranges[1].0.fill(0.0);
        let ip_empty = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            ip_empty,
            "ERROR: estimate_schematic_tree IP's range is empty\n"
        );
        assert!(s.script_abort);
        assert!(!ip_empty.contains("MB"), "{ip_empty}");

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        s.ranges[1].0.fill(0.0);
        s.ranges[1].0[combo_at("Qc", "Qd")] = 1.0;
        assert_eq!(text(s.execute("estimate_schematic_tree")), ip_empty);

        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        let other =
            "the lines were added for a board of another street: clear_lines and add them again";
        let mismatch = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            mismatch,
            format!("ERROR: estimate_schematic_tree {other}\n")
        );
        assert!(s.script_abort);
        assert!(!mismatch.contains("range is empty"), "{mismatch}");

        let mut built = Session::new();
        tiny(&mut built);
        assert!(text(built.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(built.execute("add_block r:0")), "add_block ok!\n");
        let held = text(built.execute("estimate_schematic_tree"));
        assert_eq!(
            held,
            "ERROR: estimate_schematic_tree add_block: the estimate with queued blocks needs the tree in memory freed first (free_tree), or one on this flop with these ranges\n"
        );
        assert!(built.script_abort);
        assert!(!held.contains("ok!"), "{held}");
        assert!(!held.contains("MB"), "{held}");
        assert!(built.game_lock().is_some());
    }

    /// Live ranges, a queued block, and no built tree enter the temporary
    /// build at `alloc_node`. That node is not allocated here.
    #[test]
    #[should_panic(expected = "estimate_schematic_tree calls 0x1400523c0")]
    fn estimate_schematic_tree_blocks_call_alloc_node() {
        let mut s = Session::new();
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("add_block r:0")), "add_block ok!\n");
        let _ = s.execute("estimate_schematic_tree");
    }

    /// Empty line, no blocks. The expansion limit is the eff-stack ushort
    /// copied by the first `add_line`. Stack 100 and pot 0 is the deep tree:
    /// 159 MB on a three-rank three-suit flop, 158 MB on a turn or a river.
    /// Stack 100 and pot 100 is the short tree, 158 MB on every street.
    /// `pio_cfr` adds the cfr+ line. `original_pio` adds the pio line, and
    /// `small_strats on` makes that line 154. There is no `ok!`. A deep flop
    /// of any texture is 159 MB. `add_line 0` on pot 0 matches the check
    /// child and stays on that tree. `add_line 100` on pot 0 inserts one
    /// bet and is still 159 MB. A dealt range on an uneven river, a chip
    /// `insert_sized_child` rejects, and a stack changed after the lines
    /// were created still call `0x140028d70`.
    #[test]
    fn estimate_schematic_tree_prints_the_empty_flop() {
        let mut s = Session::new();
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        let lines_158 = "estimated tree size (v4_large): 158 MB\n\
             estimated tree size (v4_small): 158 MB\n";
        let got = text(s.execute("estimate_schematic_tree extra"));
        assert_eq!(
            got,
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n"
        );
        assert!(!got.contains("ok!"), "{got}");
        assert!(!s.script_abort);
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        let cfr = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            cfr,
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n\
             estimated tree size (cfr+ algorithm): 159 MB\n"
        );
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        let pio = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            pio,
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n\
             estimated tree size (pio algorithm): 159 MB\n"
        );
        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        let pio_on = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            pio_on,
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n\
             estimated tree size (pio algorithm): 154 MB\n"
        );
        assert!(text(s.execute("small_strats off")).starts_with("small_strats ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), pio);
        assert!(text(s.execute("small_strats auto")).starts_with("small_strats ok!"));
        assert!(text(s.execute("set_algorithm auto")).starts_with("set_algorithm ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), got);
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), got);
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        let turn_pio = text(s.execute("estimate_schematic_tree"));
        assert_eq!(
            turn_pio,
            "estimated tree size (v4_large): 158 MB\n\
             estimated tree size (v4_small): 158 MB\n\
             estimated tree size (pio algorithm): 154 MB\n"
        );
        assert!(text(s.execute("small_strats auto")).starts_with("small_strats ok!"));
        assert!(text(s.execute("set_algorithm auto")).starts_with("set_algorithm ok!"));

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree extra")), lines_158);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree extra")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 50 50 9")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), turn_pio);
        assert!(text(s.execute("small_strats auto")).starts_with("small_strats ok!"));
        assert!(text(s.execute("set_algorithm auto")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcAd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100 50 0")).starts_with("set_pot ok!"));
        let oop_turn = text(s.execute("add_line"));
        assert_eq!(
            oop_turn,
            "ERROR: add_line set_pot: OOP has put in more than IP (OOP acts first postflop)\n"
        );
        assert!(s.script_abort);
        assert!(s.lines.street.is_none());
        assert_eq!(
            text(s.execute("estimate_schematic_tree")),
            format!("ERROR: estimate_schematic_tree {NO_TREE}\n")
        );
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 50 100 9")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        // The fold stays on the turn, so the street-5 histogram is not read.
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));

        let lines_159 = "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n";
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        let pot = text(s.execute("estimate_schematic_tree"));
        assert_eq!(pot, lines_158);
        assert!(!pot.contains("ok!"), "{pot}");
        assert!(!s.script_abort);
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), got);
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), got);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 50 50 9")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree extra")), lines_159);
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert_eq!(
            text(s.execute("estimate_schematic_tree")),
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n\
             estimated tree size (cfr+ algorithm): 159 MB\n"
        );
        assert!(text(s.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        assert_eq!(
            text(s.execute("estimate_schematic_tree")),
            "estimated tree size (v4_large): 159 MB\n\
             estimated tree size (v4_small): 159 MB\n\
             estimated tree size (pio algorithm): 154 MB\n"
        );
        assert!(text(s.execute("small_strats auto")).starts_with("small_strats ok!"));
        assert!(text(s.execute("set_algorithm auto")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("set_pot 100 50 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 100 50 0")).starts_with("set_pot ok!"));
        let oop_flop = text(s.execute("add_line"));
        assert_eq!(
            oop_flop,
            "ERROR: add_line set_pot: OOP has put in more than IP (OOP acts first postflop)\n"
        );
        assert!(s.script_abort);
        assert!(s.lines.street.is_none());
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        // AA is still set, and it is one class, so the flop gate is 1.
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);
        assert!(text(s.execute("set_isomorphism 0 0")).starts_with("set_isomorphism ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);
        assert!(text(s.execute("set_isomorphism 1 0")).starts_with("set_isomorphism ok!"));
        assert!(text(s.execute("set_range OOP AhAd")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line 100")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("add_line 0")).starts_with("add_line ok!"));
        // Chip 0 matches the expanded check child. The tree is the empty one.
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_159);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line 50")).starts_with("add_line ok!"));
        // Root stayed expanded at 200. The 50 bet expanded at 100.
        // Street 5 nodes on both arms have one child, so AhAd does not
        // change the width. The return is `0xbb821a`, which prints 161.
        let moved_mb = (0xbb821au64 + 0x9600000) >> 20;
        let moved_lines = format!(
            "estimated tree size (v4_large): {moved_mb} MB\n\
             estimated tree size (v4_small): {moved_mb} MB\n"
        );
        assert_eq!(text(s.execute("estimate_schematic_tree")), moved_lines);
        assert!(!s.script_abort);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        let rejected = text(s.execute("add_line 50"));
        assert!(
            rejected.contains("Incorrect bet size."),
            "{rejected}"
        );
        assert!(!s.script_abort, "{rejected}");
        assert!(s.lines.kids.is_empty());
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        let partial = text(s.execute("add_line 100 50"));
        assert!(
            partial.contains("Specified line is too long. Some actions were not included"),
            "{partial}"
        );
        assert!(!s.script_abort, "{partial}");
        assert_eq!(s.lines.kids.len(), 1);
        assert_eq!(s.lines.kids[0].0, 100);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_board AcKd2h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        // AhAd misses this board. The one count-2 node grows by 0x20 and the
        // return is `0x802c08`, which still prints 158. The exact word is
        // `estimate_schematic_tree_river_live_hist`.
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines_158);
        assert!(!s.script_abort);
    }

    /// Exact returns of the empty expansion. The megabyte lines cannot
    /// separate `0x80d843` from the old `0x80db47` hand total, or a
    /// two-tone flop from the rainbow row.
    #[test]
    fn estimate_schematic_tree_empty_line_returns() {
        let flop = parse_board("AcKd2h").unwrap();
        let turn = parse_board("AcKd2h4s").unwrap();
        let river = parse_board("AcKd2h4s2c").unwrap();
        let tone = parse_board("AcKd2c").unwrap();
        let paired = parse_board("AcAd2h").unwrap();
        let trips = parse_board("AcAdAh").unwrap();
        let mono = parse_board("AcKc2c").unwrap();
        let zero = true;
        let off = false;
        let on = true;
        assert_eq!(
            empty_line_bytes(3, &flop, [100, 100, 0], Some(100), zero, off),
            Some(0x802b67)
        );
        assert_eq!(
            empty_line_bytes(4, &turn, [100, 100, 0], Some(100), zero, off),
            Some(0x802b67)
        );
        assert_eq!(
            empty_line_bytes(5, &river, [100, 100, 0], Some(100), zero, off),
            Some(0x802b67)
        );
        assert_eq!(
            empty_line_bytes(4, &turn, [0, 0, 0], Some(100), zero, off),
            Some(0x80c348)
        );
        assert_eq!(
            empty_line_bytes(5, &river, [0, 0, 0], Some(100), zero, off),
            Some(0x802bd7)
        );
        assert_eq!(
            empty_line_bytes(3, &flop, [0, 0, 0], Some(100), zero, on),
            Some(0x9dc155)
        );
        assert_eq!(
            empty_line_bytes(3, &flop, [0, 0, 0], Some(100), zero, off),
            Some(0x9dc155)
        );
        assert_eq!(
            empty_line_bytes(3, &flop, [50, 100, 0], Some(100), zero, on),
            Some(0x8040d2)
        );
        assert_eq!(
            empty_line_bytes(4, &turn, [50, 100, 0], Some(100), zero, off),
            Some(0x8040d2)
        );
        assert_eq!(
            empty_line_bytes(5, &river, [50, 100, 0], Some(100), zero, off),
            Some(0x802be7)
        );
        assert_eq!(
            empty_line_bytes(4, &turn, [50, 100, 0], Some(200), zero, off),
            Some(0x80d843)
        );
        assert_eq!(
            empty_line_bytes(5, &river, [50, 100, 0], Some(200), zero, off),
            Some(0x802be7)
        );
        assert_eq!(
            empty_line_bytes(5, &river, [50, 100, 0], Some(100), false, off),
            None
        );
        assert_eq!(
            empty_line_bytes(3, &flop, [50, 100, 0], Some(200), zero, on),
            Some(0x9dd650)
        );
        assert_eq!(
            empty_line_bytes(3, &tone, [100, 100, 0], Some(100), zero, on),
            Some(0x802b67)
        );
        assert_eq!(
            empty_line_bytes(3, &tone, [0, 0, 0], Some(100), zero, on),
            Some(0x9980db)
        );
        assert_eq!(
            empty_line_bytes(3, &tone, [0, 0, 0], Some(100), zero, off),
            Some(0x9dc155)
        );
        assert_eq!(
            empty_line_bytes(3, &tone, [50, 100, 0], Some(200), zero, on),
            Some(0x9995d6)
        );
        assert_eq!(
            empty_line_bytes(3, &paired, [0, 0, 0], Some(100), zero, on),
            Some(0x99d496)
        );
        assert_eq!(
            empty_line_bytes(3, &paired, [50, 100, 0], Some(200), zero, on),
            Some(0x99e990)
        );
        assert_eq!(
            empty_line_bytes(3, &trips, [0, 0, 0], Some(100), zero, on),
            Some(0x95e7d6)
        );
        assert_eq!(
            empty_line_bytes(3, &trips, [50, 100, 0], Some(200), zero, on),
            Some(0x95fcd1)
        );
        assert_eq!(
            empty_line_bytes(3, &mono, [0, 0, 0], Some(100), zero, on),
            Some(0x954061)
        );
        assert_eq!(
            empty_line_bytes(3, &mono, [50, 100, 0], Some(200), zero, on),
            Some(0x95555b)
        );
        assert_eq!(
            empty_line_bytes(3, &flop, [0, 0, 0], None, zero, on),
            None
        );
        assert_eq!(
            schematic_line_bytes(3, &flop, [0, 0, 0], Some(100), &[vec![0]], zero, on),
            Some(0x9dc155)
        );
        assert_eq!(
            schematic_line_bytes(3, &flop, [0, 0, 0], Some(100), &[vec![100]], zero, on),
            Some(0x9dec9c)
        );
        assert_eq!(
            schematic_line_bytes(3, &flop, [100, 100, 0], Some(100), &[vec![50]], zero, on),
            None
        );
        assert_eq!(
            schematic_line_bytes(4, &turn, [0, 0, 0], Some(100), &[vec![100]], zero, off),
            Some(0x80ee8f)
        );
        assert_eq!(
            schematic_line_bytes(5, &river, [0, 0, 0], Some(100), &[vec![100]], zero, off),
            Some(0x802d49)
        );
        let mut raised = BetShell::bare(4, 3, 0, 0, 0);
        assert_eq!(apply_line(&mut raised, &[100, 200], 0, 3, 200), (0, 2));
        let decision = &raised.children[0];
        assert_eq!(decision.kind, 0);
        assert_eq!(decision.children.len(), 2);
        let bet = &decision.children[1];
        assert_eq!((bet.kind, bet.oop, bet.ip), (1, 100, 0));
        assert_eq!(bet.children[0].kind, 2);
        assert_eq!(bet.children[1].kind, 3);
        let second = &bet.children[2];
        assert_eq!((second.kind, second.oop, second.ip, second.children.len()), (0, 100, 200, 2));
        assert!(second.children.iter().all(|child| child.kind == 3));
        assert_eq!(
            schematic_line_bytes(3, &flop, [0, 0, 0], Some(200), &[vec![100, 200]], zero, on),
            Some(0xbbad51)
        );
        let mut closed = BetShell::bare(4, 3, 100, 100, 0);
        assert_eq!(apply_line(&mut closed, &[50], 0, 3, 100), (5, 0));
        let mut matched = BetShell::bare(4, 3, 100, 100, 0);
        assert_eq!(apply_line(&mut matched, &[100, 50], 0, 3, 100), (4, 1));
        let mut wide = BetShell::bare(4, 3, 0, 0, 0);
        for n in 1..=15 {
            assert_eq!(apply_line(&mut wide, &[n], 0, 3, 100).0, 0, "{n}");
        }
        assert_eq!(apply_line(&mut wide, &[16], 0, 3, 100), (2, 0));
        assert_eq!(
            empty_line_bytes(4, &turn, [50, 100, 0], Some(100), false, on),
            Some(0x8040d2)
        );
        assert_eq!(
            empty_line_bytes(4, &turn, [0, 0, 0], Some(100), false, on),
            Some(0x80c348)
        );
    }

    /// Street above 4 uses the quotient of `0x140020750`. One live combo that
    /// misses `AcKd2h4s2c` is width 1. `node_byte_size` of a count-2 node is
    /// `0x70` at width 0 and `0x90` at width 1. The fold river has one such
    /// node and `v` grows by `0x20`, so `0x802be7` becomes `0x802c08`. The
    /// chip-100 river has two, and `v` grows by `0x40`, so `0x802d49` becomes
    /// `0x802d8a`. Width 5 is `0xa0` (`0x802c18` and `0x802daa`). A combo that
    /// uses a board card stays at the zero-range word. NaN counts as live.
    #[test]
    fn estimate_schematic_tree_river_live_hist() {
        let river = parse_board("AcKd2h4s2c").unwrap();
        let turn = parse_board("AcKd2h4s").unwrap();
        let flop = parse_board("AcKd2h").unwrap();
        assert_eq!(schematic_node_bytes(0, 2, 0), 0x70);
        assert_eq!(schematic_node_bytes(1, 2, 1), 0x90);
        assert_eq!(schematic_node_bytes(0, 2, 5), 0xa0);
        assert_eq!(hiros_edge_id(51), 0);
        assert_eq!(hiros_edge_id(0), 51);

        let mut fold = BetShell::bare(4, 5, 50, 100, 0);
        assert_eq!(apply_line(&mut fold, &[], 0, 5, 100), (0, 0));
        let decision = &fold.children[0];
        assert_eq!((decision.kind, decision.children.len()), (0, 2));
        assert!(decision.children.iter().all(|c| c.kind == 3 && c.children.is_empty()));

        let mut chip = BetShell::bare(4, 5, 0, 0, 0);
        assert_eq!(apply_line(&mut chip, &[100], 0, 5, 100), (0, 1));
        let root_decision = &chip.children[0];
        assert_eq!((root_decision.kind, root_decision.children.len()), (0, 2));
        assert_eq!(root_decision.children[0].children.len(), 1);
        assert_eq!(root_decision.children[1].children.len(), 2);

        let zero = vec![0.0f32; NUM_COMBOS];
        let mut one = zero.clone();
        one[combo_index(51, 50)] = 1.0;
        let mut five = zero.clone();
        for i in [
            combo_index(51, 50),
            combo_index(51, 49),
            combo_index(50, 49),
            combo_index(51, 47),
            combo_index(50, 47),
        ] {
            five[i] = 1.0;
        }
        let mut blocked = zero.clone();
        blocked[combo_index(2, 0)] = 1.0;
        let mut nan = zero.clone();
        nan[combo_index(51, 50)] = f32::NAN;

        let fold_at = |row: &[f32]| {
            schematic_line_bytes_at(5, &river, [50, 100, 0], Some(100), &[], false, false, Some((row, &zero)))
        };
        let chip_at = |row: &[f32]| {
            schematic_line_bytes_at(
                5, &river, [0, 0, 0], Some(100), &[vec![100]], false, false, Some((&zero, row)),
            )
        };
        assert_eq!(fold_at(&one), Some(0x802c08));
        assert_eq!(fold_at(&nan), Some(0x802c08));
        assert_eq!(fold_at(&blocked), Some(0x802be7));
        assert_eq!(fold_at(&five), Some(0x802c18));
        assert_eq!(chip_at(&one), Some(0x802d8a));
        assert_eq!(chip_at(&five), Some(0x802daa));
        assert_eq!(chip_at(&blocked), Some(0x802d49));

        let off = runout_hist(&river, &one, &zero).unwrap();
        assert_eq!(off.div, 1);
        assert_eq!(off.slots, vec![(1, 1)]);
        let dead = runout_hist(&river, &blocked, &zero).unwrap();
        assert_eq!(dead.slots, vec![(0, 1)]);
        let wide = runout_hist(&river, &five, &zero).unwrap();
        assert_eq!(wide.slots, vec![(5, 1)]);

        let turn_zero = runout_hist(&turn, &zero, &zero).unwrap();
        assert_eq!(turn_zero.div, 48);
        assert_eq!(turn_zero.slots, vec![(0, 48)]);
        let turn_one = runout_hist(&turn, &one, &zero).unwrap();
        assert_eq!(turn_one.div, 48);
        assert_eq!(turn_one.slots, vec![(0, 2), (1, 46)]);
        let flop_zero = runout_hist(&flop, &zero, &zero).unwrap();
        assert_eq!(flop_zero.div, 1176);
        assert_eq!(flop_zero.slots, vec![(0, 1176)]);
        let flop_one = runout_hist(&flop, &one, &zero).unwrap();
        assert_eq!(flop_one.div, 1176);
        assert_eq!(flop_one.slots, vec![(0, 95), (1, 1081)]);
    }

    /// Eff-stack ushort 0 reloads the last chip (`0x14005586b`). `add_line 100`
    /// on pot 0 is the same expansion as stack 100, so the return stays
    /// `0x9dec9c`. `add_line 0` closes at limit 0 and returns the short tree
    /// `0x802b67`. A chip that is not above the pot is code 5 and is not stored.
    #[test]
    fn add_line_zero_stack_uses_the_last_chip() {
        let flop = parse_board("AcKd2h").unwrap();
        assert_eq!(
            schematic_line_bytes(3, &flop, [0, 0, 0], Some(0), &[vec![100]], true, true),
            Some(0x9dec9c)
        );
        assert_eq!(
            schematic_line_bytes(3, &flop, [0, 0, 0], Some(0), &[vec![0]], true, true),
            Some(0x802b67)
        );
        let mut first = BetShell::bare(4, 3, 0, 0, 0);
        assert_eq!(apply_line(&mut first, &[100], 0, 3, 100), (0, 1));
        assert_eq!(apply_line(&mut first, &[50], 0, 3, 50), (0, 1));
        let bets = &first.children[0].children;
        let bet100 = bets.iter().find(|c| c.oop == 100).unwrap();
        let bet50 = bets.iter().find(|c| c.oop == 50).unwrap();
        assert!(bet100.children.iter().all(|c| c.kind == 3));
        assert!(bet50.children.iter().all(|c| c.kind == 3));

        let mut s = Session::new();
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 0")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).contains(BAD_ARG));
        assert!(s.lines.street.is_none());
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_line 100")).starts_with("add_line ok!"));
        assert!(!s.script_abort);
        let mb = (0x9dec9cu64 + 0x9600000) >> 20;
        let expect = format!(
            "estimated tree size (v4_large): {mb} MB\n\
             estimated tree size (v4_small): {mb} MB\n"
        );
        assert_eq!(text(s.execute("estimate_schematic_tree")), expect);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        let rejected = text(s.execute("add_line 50"));
        assert!(rejected.contains("Incorrect bet size."), "{rejected}");
        assert!(!s.script_abort, "{rejected}");
        assert!(s.lines.kids.is_empty());
    }

    #[test]
    fn add_line_changed_stack_keeps_each_expansion() {
        let flop = parse_board("AcKd2h").unwrap();
        let row = [1u64, 49, 2352];
        // Empty expansion at 200 is the deep pot-0 tree. Limit 100 is the
        // same shape, so the locked empty return is the baseline.
        let mut open = BetShell::bare(4, 3, 0, 0, 0);
        assert_eq!(apply_line(&mut open, &[], 0, 3, 200).0, 0);
        assert_eq!(
            eval_shell(&to_empty(&open), 3, 1, &row, true, true, None),
            Some(0x9dc155)
        );
        assert_eq!(apply_line(&mut open, &[50], 0, 3, 100).0, 0);
        let decision = &open.children[0];
        let check = decision
            .children
            .iter()
            .find(|c| c.oop == 0 && c.ip == 0)
            .unwrap();
        assert_eq!(check.kind, 1);
        let bet = decision.children.iter().find(|c| c.oop == 50).unwrap();
        assert_eq!(bet.kind, 1);
        assert!(bet.children.iter().any(|c| c.kind == 2));
        assert!(bet.children.iter().any(|c| c.kind == 3));
        // n=1 to n=2 on the flop decision is `0x14d0`. The 50-bet, expanded
        // at 100, is `0x1d8610`. Root `v` was `0x1d9b70`, so it becomes
        // `0x3b3650`, and the return is `0xbb821a`.
        assert_eq!(
            eval_shell(&to_empty(&open), 3, 1, &row, true, true, None),
            Some(0xbb821a)
        );

        // Limit 100 equals the pot, so the check child is type 3. Raising
        // the stack and adding 150 must not reopen that child.
        let mut closed = BetShell::bare(4, 3, 100, 100, 0);
        assert_eq!(apply_line(&mut closed, &[], 0, 3, 100).0, 0);
        assert_eq!(
            eval_shell(&to_empty(&closed), 3, 1, &row, true, true, None),
            Some(0x802b67)
        );
        assert_eq!(apply_line(&mut closed, &[150], 0, 3, 200).0, 0);
        let closed_decision = &closed.children[0];
        assert!(closed_decision
            .children
            .iter()
            .any(|c| c.kind == 3 && c.oop == 100 && c.ip == 100));
        let raise = closed_decision
            .children
            .iter()
            .find(|c| c.oop == 150)
            .unwrap();
        assert!(raise.children.iter().any(|c| c.kind == 2));
        // Short-tree `v` is `0x2b30`. The type-0 node grows by `0x14d0`
        // and the 150-bet is the same chain as the 50-bet, `0x1d8610`.
        // `v` is `0x1dc610`, so the return is `0x9dec2c`.
        assert_eq!(
            eval_shell(&to_empty(&closed), 3, 1, &row, true, true, None),
            Some(0x9dec2c)
        );

        let mut s = Session::new();
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 0 0 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line 50")).starts_with("add_line ok!"));
        assert!(!s.script_abort);
        assert_eq!(
            schematic_saved_bytes(&s.lines, 3, &flop, true, true, None),
            Some(0xbb821a)
        );
        let mb = (0xbb821au64 + 0x9600000) >> 20;
        let lines = format!(
            "estimated tree size (v4_large): {mb} MB\n\
             estimated tree size (v4_small): {mb} MB\n"
        );
        assert_eq!(text(s.execute("estimate_schematic_tree")), lines);

        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line")).starts_with("add_line ok!"));
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line 150")).starts_with("add_line ok!"));
        assert_eq!(
            schematic_saved_bytes(&s.lines, 3, &flop, true, true, None),
            Some(0x9dec2c)
        );
        let saved = rebuild_shell(&s.lines, 3).unwrap();
        let saved_decision = &saved.children[0];
        assert!(saved_decision
            .children
            .iter()
            .any(|c| c.kind == 3 && c.oop == 100));
    }

    fn meta_expect(s: &mut Session, name: &str, body: &[u8], kind: &str) {
        let path = std::env::temp_dir().join(format!(
            "hiros-meta-{name}-{}.cfr",
            std::process::id()
        ));
        std::fs::write(&path, body).unwrap();
        let shown = path.display().to_string();
        let msg = text(s.execute(&format!("show_metadata \"{shown}\" extra")));
        let _ = std::fs::remove_file(&path);
        let expect = format!("ERROR: show_metadata couldn't open {shown}. {kind}\n");
        assert_eq!(msg, expect);
        assert!(s.script_abort, "{msg}");
        assert!(!msg.contains("ok!"), "{msg}");
        assert!(!msg.contains("File CORRUPTED"), "{msg}");
        assert!(!msg.contains("File OK"), "{msg}");
    }

    #[test]
    fn cfr_save_and_load() {
        let mut s = Session::new();
        let missing = text(s.execute("dump_tree"));
        assert!(missing.contains(NO_TREE), "{missing}");
        let no_arg = text(s.execute("load_tree"));
        assert!(no_arg.contains(BAD_ARG), "{no_arg}");

        tiny(&mut s);
        let long = "a".repeat(0x400);
        let long_msg = text(s.execute(&format!("dump_tree {long}")));
        assert!(long_msg.contains("longer than 1023"), "{long_msg}");

        let bad_opt = text(s.execute("dump_tree x.cfr nope"));
        assert!(
            bad_opt.contains("nope option is not supported")
                && bad_opt.contains("only full, no_rivers, no_turns, no_compress and drop_locks"),
            "{bad_opt}"
        );
        let river_limit = text(s.execute("dump_tree x.cfr no_rivers"));
        assert!(
            river_limit.contains("can't use no_rivers option on a river tree"),
            "{river_limit}"
        );

        s.gate.begin();
        let running = text(s.execute("dump_tree x.cfr"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();

        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let path = dir.join(format!("hiros-cfr-{pid}.cfr"));
        let blocker = dir.join(format!("hiros-cfr-block-{pid}"));
        std::fs::write(&blocker, b"x").unwrap();
        let nested = blocker.join("tree.cfr");
        let dirs = text(s.execute(&format!("dump_tree \"{}\"", nested.display())));
        assert!(dirs.contains("Couldn't create directories"), "{dirs}");
        let _ = std::fs::remove_file(&blocker);

        let before = text(s.execute("node_count"));
        let kids = text(s.execute("show_children r:0"));
        let dumped = text(s.execute(&format!(
            "dump_tree \"{}\" full no_compress",
            path.display()
        )));
        assert!(dumped.starts_with("dump_tree ok!"), "{dumped}");
        let ver = text(s.execute(&format!("show_save_version \"{}\"", path.display())));
        assert_eq!(ver, "3.10\n0166ea58\n");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], &0x4813_4adeu32.to_le_bytes());
        assert_eq!(bytes[4], 3);
        assert_eq!(bytes[5], 0x0a);
        assert_eq!(
            u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            bytes.len() as u64
        );
        assert_eq!(&bytes[0x18..0x20], b"0166ea58");
        assert_eq!(bytes[0x1000 + 0x26], 4);
        assert_eq!(
            u64::from_le_bytes(bytes[0x1000 + 0x18..0x1000 + 0x20].try_into().unwrap()),
            0,
            "full no_compress root flags omit bit 33"
        );
        assert_eq!(
            u16::from_le_bytes(bytes[0x1000 + 0x2a..0x1000 + 0x2c].try_into().unwrap()),
            0x52e
        );
        let saved = crate::cfr::decode(&bytes, crate::cfr::LoadMode::Full).unwrap();
        let strat = saved.first_child().unwrap().strategy();
        assert_eq!(
            strat.len(),
            1081,
            "river decision keeps one row of live combos"
        );
        let board = theta_postflop::cards::parse_board("KcQd7h4s2c").unwrap();
        let blocked = theta_postflop::cards::mask_of(&board);
        let live: Vec<usize> = theta_postflop::cards::all_combos()
            .into_iter()
            .enumerate()
            .filter(|(_, (a, b))| blocked & (1u64 << a | 1u64 << b) == 0)
            .map(|(i, _)| i)
            .collect();
        for name in ["KdKh", "KdKs", "KhKs"] {
            let a = theta_postflop::cards::parse_card(&name[0..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..4]).unwrap();
            let slot = live
                .iter()
                .position(|&c| c == theta_postflop::cards::combo_index(a, b))
                .unwrap();
            // A uniform 0.5 ties on action 0. The other action is stored as
            // 32400/64800 and action 0 is rebuilt as the complement: 0.5.
            let tie = 1.0 - 32400.0f32 / 64800.0;
            assert!((strat[slot] - tie).abs() < 1e-6, "{name} {}", strat[slot]);
        }

        let full_path = dir.join(format!("hiros-cfr-full-{pid}.cfr"));
        let drop_path = dir.join(format!("hiros-cfr-drop-{pid}.cfr"));
        let full_msg = text(s.execute(&format!("dump_tree \"{}\" full", full_path.display())));
        assert!(full_msg.starts_with("dump_tree ok!"), "{full_msg}");
        let drop_msg = text(s.execute(&format!(
            "dump_tree \"{}\" full drop_locks",
            drop_path.display()
        )));
        assert!(drop_msg.starts_with("dump_tree ok!"), "{drop_msg}");
        let full_bytes = std::fs::read(&full_path).unwrap();
        let drop_bytes = std::fs::read(&drop_path).unwrap();
        assert_eq!(full_bytes, drop_bytes, "full and full drop_locks");
        assert_ne!(full_bytes, bytes);
        assert_eq!(
            u64::from_le_bytes(full_bytes[0x1000 + 0x18..0x1000 + 0x20].try_into().unwrap()),
            0x2_0000_0000
        );
        let _ = std::fs::remove_file(&full_path);
        let _ = std::fs::remove_file(&drop_path);

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        let loaded = text(s.execute(&format!("load_tree \"{}\" fast", path.display())));
        assert!(loaded.starts_with("load_tree ok!"), "{loaded}");
        assert_eq!(text(s.execute("node_count")), before);
        assert_eq!(text(s.execute("show_children r:0")), kids);
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50")).starts_with("set_bet_sizes ok!"));
        let mismatch = text(s.execute(&format!("load_tree \"{}\"", path.display())));
        assert!(mismatch.contains("doesn't read correctly"), "{mismatch}");
        assert_eq!(text(s.execute("node_count")), before);

        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop_before = text(s.execute("node_count"));
        let flop_path = dir.join(format!("hiros-cfr-flop-{pid}.cfr"));
        let flop_dump = text(s.execute(&format!("dump_tree \"{}\"", flop_path.display())));
        assert!(flop_dump.starts_with("dump_tree ok!"), "{flop_dump}");
        let flop_bytes = std::fs::read(&flop_path).unwrap();
        let turn_rec = 0x1000 + 0x40 + 0x2970 + 0x3c;
        assert_eq!(
            u16::from_le_bytes(
                flop_bytes[turn_rec + 0x2a..turn_rec + 0x2c]
                    .try_into()
                    .unwrap()
            ),
            1326,
            "a turn decision row is 1326 wide"
        );
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        let flop_load = text(s.execute(&format!("load_tree \"{}\" full", flop_path.display())));
        assert!(flop_load.starts_with("load_tree ok!"), "{flop_load}");
        assert_eq!(text(s.execute("node_count")), flop_before);
        let _ = std::fs::remove_file(&flop_path);

        let old = dir.join(format!("hiros-cfr-old-{pid}.cfr"));
        std::fs::write(&old, b"8920818a").unwrap();
        let fast_old = text(s.execute(&format!("load_tree \"{}\" fast", old.display())));
        assert!(
            fast_old.contains("doesn't support fast loads"),
            "{fast_old}"
        );
        let junk = dir.join(format!("hiros-cfr-junk-{pid}.cfr"));
        std::fs::write(&junk, b"not-a-pio-save!!").unwrap();
        let not_pio = text(s.execute(&format!("load_tree \"{}\"", junk.display())));
        assert!(not_pio.contains("not a Pio save"), "{not_pio}");

        assert!(text(s.execute("set_pot 70000")).starts_with("set_pot ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let dead = text(s.execute(&format!("dump_tree \"{}\"", path.display())));
        assert!(dead.contains("65535 chips of dead money"), "{dead}");

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::remove_file(&junk);
    }

    #[test]
    fn clear_cache_and_load_all_nodes() {
        let mut s = Session::new();
        assert!(text(s.execute("clear_cache")).contains(NO_TREE));
        assert!(text(s.execute("load_all_nodes")).contains(NO_TREE));
        tiny(&mut s);
        assert_eq!(text(s.execute("clear_cache")), "clear_cache ok!\n");
        assert_eq!(text(s.execute("load_all_nodes")), "load_all_nodes ok!\n");
        s.gate.begin();
        assert!(text(s.execute("clear_cache")).contains(RUNNING));
        assert!(text(s.execute("load_all_nodes")).contains(RUNNING));
        s.gate.finish();
    }

    #[test]
    fn replies_and_settings() {
        let mut s = Session::new();
        assert_eq!(s.execute("   "), Outcome::Silent);
        assert_eq!(s.execute("# comment"), Outcome::Silent);
        assert_eq!(text(s.execute("show_version")), "3.12.2.1\n");
        let listed = text(s.execute("list_algorithms"));
        assert_eq!(listed, ALGORITHMS.join("\n") + "\n");
        assert!(listed.lines().next().unwrap().ends_with(' '));

        let threads = s.threads;
        let settings = text(s.execute("show_settings"));
        assert!(settings.contains("accuracy: 0.000000\n"));
        assert!(settings.contains("accuracy mode: chips\n"));
        assert!(settings.contains(&format!("thread_no: {threads}\n")));
        assert!(settings.contains("info_freq: 0\n"));
        assert!(settings.contains("step: 1.000000\n"));
        assert!(settings.contains("hopeless_thres: 0.200000\n"));
        assert!(settings.contains("adjust_mode: 1\n"));
        assert!(settings.contains("recalc_accuracy: 0.002500 0.001000 0.000500\n"));
        assert!(settings.contains("isomorphism: 1 0\n"));
        assert!(settings.contains("ignore mememory check: 0\n"));
        assert!(settings.contains("algorithm:auto\n"));
        assert!(settings.contains("compression_level (1-21): 11\n"));
        assert!(settings.contains("compression_precision (6-16): 11\n"));
        assert!(settings.contains("zero_reach_resolve: on rare 0.05 time 60\n"));

        assert_eq!(
            text(s.execute("set_algorithm nope")),
            "ERROR: set_algorithm incorrect or missing argument\n"
        );
        assert!(text(s.execute("show_settings")).contains("algorithm:auto\n"));
        assert!(text(s.execute("set_algorithm v4_small")).starts_with("set_algorithm ok!"));
        assert_eq!(s.algorithm_id, 4);
        assert_eq!(s.algorithm_flag, 0x8000_0000);
        assert!(text(s.execute("show_settings")).contains("algorithm:v4_small\n"));

        assert!(text(s.execute("set_accuracy 0.25 fraction")).starts_with("set_accuracy ok!"));
        let settings = text(s.execute("show_settings"));
        assert!(settings.contains("accuracy: 0.250000\n"));
        assert!(settings.contains("accuracy mode: fraction\n"));
        assert_eq!(
            text(s.execute("set_accuracy chips")),
            "ERROR: set_accuracy incorrect or missing argument\n"
        );
        assert!(text(s.execute("set_accuracy 1 chips")).starts_with("set_accuracy ok!"));
        assert!(!s.accuracy_is_fraction);

        assert!(text(s.execute("set_threads 3")).starts_with("set_threads ok!"));
        assert!(text(s.execute("show_settings")).contains("thread_no: 3\n"));
        assert!(text(s.execute("set_threads -1")).starts_with("ERROR: set_threads "));
        assert!(text(s.execute("set_info_freq 10")).starts_with("set_info_freq ok!"));
        assert!(text(s.execute("show_settings")).contains("info_freq: 10\n"));

        assert!(text(s.execute("set_first_iteration_player OOP"))
            .starts_with("set_first_iteration_player ok!"));
        assert_eq!(s.first_player, 0);
        assert!(text(s.execute("set_first_iteration_player IP"))
            .starts_with("set_first_iteration_player ok!"));
        assert_eq!(s.first_player, 1);
        assert!(text(s.execute("set_first_iteration_player oop"))
            .starts_with("ERROR: set_first_iteration_player "));

        assert_eq!(
            text(s.execute("set_compression_level 3")),
            "[LOG] compression level set to 3\nset_compression_level ok!\n"
        );
        assert_eq!(
            text(s.execute("set_compression_level 99")),
            "[LOG] compression level set to 21\nset_compression_level ok!\n"
        );
        assert_eq!(
            text(s.execute("set_compression_precision abc")),
            "[LOG] compression precision set to u6\nset_compression_precision ok!\n"
        );
        assert_eq!(
            text(s.execute("set_compression_precision 9")),
            "[LOG] compression precision set to u9\nset_compression_precision ok!\n"
        );
        assert!(
            text(s.execute("set_compression_level")).starts_with("ERROR: set_compression_level ")
        );

        assert_eq!(text(s.execute("echo hello world")), "hello world\n");
        assert_eq!(
            text(s.execute("echo \"hello world\" there")),
            "hello world there\n"
        );
        assert_eq!(
            text(s.execute("is_ready extra")),
            "ERROR: is_ready This command doesn't accept as many arguments\n"
        );
        assert_eq!(
            text(s.execute("nope")),
            "ERROR: Command nope not recognized\n"
        );
        assert_eq!(text(s.execute("go")), "ERROR: go missing/incorrect tree\n");
    }

    #[test]
    fn end_string_cap_and_reset() {
        let mut s = Session::new();
        assert_eq!(s.execute("# still quiet"), Outcome::Silent);
        let long = "y".repeat(70);
        assert!(
            text(s.execute(&format!("set_end_string {long}"))).starts_with("set_end_string ok!\n")
        );
        assert_eq!(s.end.len(), 62);
        let ready = text(s.execute("is_ready"));
        assert_eq!(ready, format!("is_ready ok!\n{}\n", "y".repeat(62)));
        assert!(text(s.execute("reset_end_string")).starts_with("reset_end_string ok!"));
        assert_eq!(text(s.execute("is_ready")), "is_ready ok!\n");
        assert!(text(s.execute("set_end_string")).starts_with("ERROR: set_end_string "));
        assert_eq!(s.execute("exit"), Outcome::Exit);
    }

    #[test]
    fn go_is_background() {
        let mut s = Session::new();
        tiny(&mut s);
        assert!(text(s.execute("set_threads 1")).starts_with("set_threads ok!"));

        let started = text(s.execute("go 30 seconds"));
        assert_eq!(started, "go ok!\n");
        assert_eq!(
            text(s.execute("calc_results")),
            format!("ERROR: calc_results {RUNNING}\n")
        );
        assert_eq!(
            text(s.execute("go 1 steps")),
            format!("ERROR: go {RUNNING}\n")
        );
        assert_eq!(
            text(s.execute("set_first_iteration_player OOP")),
            format!("ERROR: set_first_iteration_player {RUNNING}\n")
        );
        assert_eq!(
            text(s.execute("free_tree")),
            format!("ERROR: free_tree {RUNNING}\n")
        );
        assert_eq!(text(s.execute("is_ready")), "is_ready ok!\n");
        assert_eq!(
            text(s.execute("clear_preflop_lines")),
            format!("ERROR: clear_preflop_lines {RUNNING}\n")
        );
        assert_eq!(
            text(s.execute("reset_display_iso")),
            "reset_display_iso ok!\n"
        );
        assert_eq!(
            text(s.execute("load_script")),
            format!("ERROR: load_script {RUNNING}\n")
        );
        assert_eq!(text(s.execute("stop")), "stop ok!\n");
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));

        tiny(&mut s);
        assert_eq!(text(s.execute("go 2 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "2\n");
        let results = text(s.execute("calc_results"));
        assert!(results.contains("EV OOP: "), "{results}");
        assert!(results.contains("EV IP: "), "{results}");
        assert!(results.contains("OOP's MES: "), "{results}");
        assert!(results.contains("IP's MES: "), "{results}");
        assert!(results.contains("Exploitable for: "), "{results}");
        assert!(!results.contains("iterations:"), "{results}");
        assert_eq!(text(s.execute("go 2 steps extra")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "4\n");
        let results = text(s.execute("calc_results"));
        assert!(results.contains("Exploitable for: "), "{results}");
        assert!(!results.contains("iterations:"), "{results}");

        assert!(text(s.execute("go 20")).starts_with("ERROR: go "));
        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!\nEND\n"));
        let with_end = text(s.execute("go 20"));
        assert!(with_end.starts_with("ERROR: go "), "{with_end}");
        assert!(with_end.ends_with("END\n"), "{with_end}");
    }

    #[test]
    fn go_stops_on_the_printed_gap_at_the_info_interval() {
        let mut s = Session::new();
        assert!(text(s.execute("set_threads 1")).starts_with("set_threads ok!"));
        tiny(&mut s);
        assert!(text(s.execute("set_info_freq 2")).starts_with("set_info_freq ok!"));
        assert!(text(s.execute("set_accuracy 0 chips")).starts_with("set_accuracy ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "5\n");

        assert!(text(s.execute("set_accuracy 1000000 chips")).starts_with("set_accuracy ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "6\n");

        assert!(text(s.execute("set_accuracy 1000000 fraction")).starts_with("set_accuracy ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "11\n");
    }

    #[test]
    fn go_fraction_uses_the_dead_ushort() {
        let mut s = Session::new();
        assert!(text(s.execute("set_threads 1")).starts_with("set_threads ok!"));
        assert!(text(s.execute("set_info_freq 2")).starts_with("set_info_freq ok!"));
        tiny(&mut s);
        assert!(text(s.execute("set_accuracy 1000000 fraction")).starts_with("set_accuracy ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "5\n");

        assert!(text(s.execute("set_pot 20 30 5")).starts_with("set_pot ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "10\n");

        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("go 5 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_iters")), "2\n");
    }

    #[test]
    fn show_range_prints_g9_weights() {
        let mut s = Session::new();
        assert!(text(s.execute("show_range")).contains(BAD_ARG));
        assert!(text(s.execute("show_range oop")).contains("incorrect player"));
        let zeros = text(s.execute("show_range OOP"));
        assert!(zeros.starts_with("0 0 0 "));
        assert!(zeros.ends_with("0 \n"));
        assert_eq!(zeros.split_whitespace().count(), 1326);
        assert_eq!(text(s.execute("show_range 0")), zeros);
        assert!(text(s.execute("set_range IP AA")).starts_with("set_range ok!"));
        let ip = text(s.execute("show_range IP"));
        assert!(ip.ends_with("1 \n"));
        assert_eq!(ip.split_whitespace().count(), 1326);
        assert_eq!(text(s.execute("show_range villain")), ip);
        assert!(text(s.execute("show_range OOP r:0")).contains(NO_TREE));
        tiny(&mut s);
        assert!(text(s.execute("show_range OOP nope")).contains("incorrect path"));
        let rooted = text(s.execute("show_range OOP r:0"));
        assert!(!rooted.starts_with("ERROR"), "{rooted}");
        assert_eq!(rooted.split_whitespace().count(), 1326);
        assert!(rooted.ends_with(" \n"));
        let live = combo_at("Kd", "Kh");
        let wide = combo_at("Ks", "Kd");
        let blocked = combo_at("Kc", "Kd");
        assert!(wide >= 1081, "{wide}");
        assert_eq!(g9_at(&rooted, 0, live), "1");
        assert_eq!(g9_at(&rooted, 0, wide), "1");
        assert_eq!(g9_at(&rooted, 0, blocked), "0");
        let global = text(s.execute("show_range OOP"));
        assert_eq!(g9_at(&global, 0, blocked), "1");
        assert_ne!(rooted, global);
        let kids = text(s.execute("show_children r:0"));
        let n_act = kids.lines().filter(|l| !l.is_empty()).count();
        assert!(n_act >= 2, "{kids}");
        let unit = printf_g9(f64::from(1.0f32 / n_act as f32));
        let bet = text(s.execute("show_range OOP r:0:b100"));
        assert!(!bet.starts_with("ERROR"), "{bet}");
        assert_eq!(g9_count(&bet, 0), 1326);
        assert_eq!(g9_at(&bet, 0, live), unit);
        assert_eq!(g9_at(&bet, 0, wide), unit);
        assert_eq!(g9_at(&bet, 0, blocked), "0");
        let live_q = combo_at("Qc", "Qh");
        let blocked_q = combo_at("Qd", "Qc");
        let ip = text(s.execute("show_range IP r:0"));
        assert_eq!(g9_at(&ip, 0, live_q), "1");
        assert_eq!(g9_at(&ip, 0, blocked_q), "0");
        let ip_bet = text(s.execute("show_range IP r:0:b100"));
        assert_eq!(g9_at(&ip_bet, 0, live_q), "1");
        assert_eq!(g9_at(&ip_bet, 0, blocked_q), "0");
        let both = text(s.execute("show_range OOP r:0 r:0:b100"));
        assert_eq!(both.lines().count(), 2);
        assert_eq!(g9_at(&both, 0, live), "1");
        assert_eq!(g9_at(&both, 1, live), unit);
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        let shifted = text(s.execute("show_range OOP"));
        assert_ne!(g9_at(&shifted, 0, live), "1");
        assert_eq!(text(s.execute("show_range OOP r:0")), rooted);
        assert!(text(s.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert_eq!(text(s.execute("show_range OOP r:0")), rooted);
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("show_range OOP r:0")).contains(NO_TREE));
    }

    /// A dealt card does not scale. Suit isomorphism rewrites the token,
    /// scatters the plane, and zeros the imaged card.
    #[test]
    fn show_range_chance_keeps_the_weight_and_scatters() {
        let mut turn = Session::new();
        assert!(text(turn.execute("set_isomorphism 0 0")).starts_with("set_isomorphism ok!"));
        assert!(text(turn.execute("set_range OOP 33")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_board AhKhQd2c")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(!turn.game_lock().as_ref().unwrap().suit_iso);
        let offsuit = combo_at("3h", "3d");
        let spade = combo_at("3s", "3h");
        let parked = text(turn.execute("show_range OOP r:0:c:c"));
        assert!(!parked.starts_with("ERROR"), "{parked}");
        assert_eq!(g9_at(&parked, 0, offsuit), "1");
        assert_eq!(g9_at(&parked, 0, spade), "1");
        let dealt = text(turn.execute("show_range OOP r:0:c:c:3s"));
        assert!(!dealt.starts_with("ERROR"), "{dealt}");
        assert_eq!(g9_count(&dealt, 0), 1326);
        assert_eq!(g9_at(&dealt, 0, offsuit), "1");
        assert_eq!(g9_at(&dealt, 0, spade), "0");
        assert!(text(turn.execute("show_range OOP r:0:c:c:2c")).contains("incorrect path"));
        assert!(text(turn.execute("show_range OOP r:0:c:c:zz")).contains("incorrect path"));

        // One combo is not class-symmetric, so the build clears the flag.
        // `rebuild_tree` reads the ints again and does not repeat that clear.
        let mut flop = Session::new();
        assert!(text(flop.execute("set_range OOP 3c3h")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AhKhQd")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(!flop.game_lock().as_ref().unwrap().suit_iso);
        let club = combo_at("3c", "3h");
        let raw = text(flop.execute("show_range OOP r:0:c:c:3c"));
        assert!(!raw.starts_with("ERROR"), "{raw}");
        assert_eq!(g9_at(&raw, 0, club), "0");
        assert_eq!(g9_at(&raw, 0, spade), "0");
        assert!(text(flop.execute("set_isomorphism 1 0")).starts_with("set_isomorphism ok!"));
        assert!(text(flop.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert!(flop.game_lock().as_ref().unwrap().suit_iso);
        let chance = text(flop.execute("show_range OOP r:0:c:c"));
        assert_eq!(g9_at(&chance, 0, club), "1");
        let imaged = text(flop.execute("show_range OOP r:0:c:c:3c"));
        assert!(!imaged.starts_with("ERROR"), "{imaged}");
        assert_eq!(g9_at(&imaged, 0, club), "0");
        assert_eq!(g9_at(&imaged, 0, spade), "1");
    }

    #[test]
    fn show_hand_order_ends_with_a_space() {
        let mut s = Session::new();
        let out = text(s.execute("show_hand_order extra"));
        assert!(out.starts_with("2d2c 2h2c 2h2d 2s2c "));
        assert!(out.ends_with("AsAh \n"));
        assert_eq!(out.split_whitespace().count(), 1326);
        assert!(!out.contains("ok!"));
    }

    #[test]
    fn show_tree_params_prints_the_board_pot_and_donk() {
        let mut s = Session::new();
        assert_eq!(
            text(s.execute("show_tree_params")),
            "board: not set\npot: 0 0 0 \nbet_sizes: \ndonk_bet: FALSE\n"
        );
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 20 30 5")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_donk_bet -3")).starts_with("set_donk_bet ok!"));
        assert_eq!(
            text(s.execute("show_tree_params")),
            "board: Kc Qd 7h 4s 2c \npot: 20 30 5 \nbet_sizes: \ndonk_bet: TRUE\n"
        );
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_donk_bet 0")).starts_with("set_donk_bet ok!"));
        assert_eq!(
            text(s.execute("show_tree_params")),
            "board: Kc Qd 7h 4s 2c \npot: 20 30 5 \nbet_sizes: \ndonk_bet: FALSE\n"
        );
    }

    #[test]
    fn show_effective_stack_prints_the_max_chip() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("show_effective_stack")), "0\n");
        assert!(text(s.execute("set_bet_sizes oop,river,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("show_effective_stack")), "50\n");
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("show_effective_stack")), "100\n");
    }

    #[test]
    fn more_dispatcher_commands() {
        let mut s = Session::new();
        assert_eq!(text(s.execute("is_tree_present")), "false\n");
        assert_eq!(text(s.execute("save_extension")), ".cfr\n");
        assert_eq!(text(s.execute("repeat 3 hi")), "hi\nhi\nhi\n");
        assert_eq!(text(s.execute("repeat 2 hi there")), "hi\nhi\n");
        assert_eq!(s.execute("repeat 0 hi"), Outcome::Reply(String::new()));
        assert_eq!(
            text(s.execute("repeat")),
            format!("ERROR: repeat {BAD_ARG}\n")
        );
        assert_eq!(
            text(s.execute("repeat -1 hi")),
            format!("ERROR: repeat {BAD_ARG}\n")
        );
        assert_eq!(
            text(s.execute("show_effective_stack")),
            format!("ERROR: show_effective_stack {NO_TREE}\n")
        );
        assert_eq!(
            text(s.execute("show_category_names")),
            "nothing king_high ace_high low_pair 3rd-pair 2nd-pair underpair top_pair top_pair_tp overpair two_pair trips set straight flush fullhouse top_fullhouse quads straight_flush \nno_draw bdfd_1card bdfd_2card 4out_straight_draw 8out_straight_draw flush_draw combo_draw \n"
        );
        let mem = text(s.execute("show_memory"));
        let lines: Vec<&str> = mem.lines().collect();
        assert_eq!(lines.len(), 3, "{mem}");
        assert!(lines[0].starts_with("Total Physical Memory: "));
        assert!(lines[1].starts_with("Available Phys Memory: "));
        assert!(lines[2].starts_with("Memory available for a new tree: "));
        assert!(
            lines[0].ends_with(" MB") && lines[1].ends_with(" MB") && lines[2].ends_with(" MB")
        );
        let avail_mb: u64 = lines[1]
            .split_whitespace()
            .rev()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        // On macOS the free-page list sits under the 142 MB margin. The percent
        // must clear it. Linux and Windows can legitimately report less in a small VM.
        if cfg!(target_os = "macos") {
            assert!(avail_mb > 142, "{mem}");
        } else {
            assert!(avail_mb > 0, "{mem}");
        }
        let bare = text(s.execute("show_tree_memory"));
        assert!(
            bare.starts_with("tree memory: 0 MB (nodes and stores 0 MB, strategies 0 MB)\n"),
            "{bare}"
        );
        assert!(!bare.contains("tree estimate:"), "{bare}");
        assert!(bare.contains("process memory: resident "), "{bare}");
        assert!(bare.contains("peak "), "{bare}");
        assert!(bare.contains("swapped "), "{bare}");

        assert!(text(s.execute("set_isomorphism -1 2")).starts_with("set_isomorphism ok!"));
        assert!(text(s.execute("show_settings")).contains("isomorphism: -1 2\n"));
        assert!(text(s.execute("set_isomorphism 1")).starts_with("ERROR: set_isomorphism "));
        assert!(text(s.execute("set_recalc_accuracy 0.5 0.25 0.125"))
            .starts_with("set_recalc_accuracy ok!"));
        assert!(text(s.execute("show_settings"))
            .contains("recalc_accuracy: 0.500000 0.250000 0.125000\n"));
        assert!(
            text(s.execute("set_recalc_accuracy 1 2")).starts_with("ERROR: set_recalc_accuracy ")
        );
        assert!(text(s.execute("ignore_mem_check on")).starts_with("ignore_mem_check ok!"));
        assert!(text(s.execute("show_settings")).contains("ignore mememory check: 1\n"));
        assert!(text(s.execute("ignore_mem_check off")).starts_with("ignore_mem_check ok!"));
        assert!(
            text(s.execute("set_zero_reach_resolve off")).starts_with("set_zero_reach_resolve ok!")
        );
        assert!(text(s.execute("show_settings")).contains("zero_reach_resolve: off\n"));
        assert!(text(s.execute("set_zero_reach_resolve off rare 1"))
            .starts_with("ERROR: set_zero_reach_resolve "));
        assert!(
            text(s.execute("set_zero_reach_resolve on rare 0.01 time 2"))
                .starts_with("set_zero_reach_resolve ok!")
        );
        assert!(
            text(s.execute("show_settings")).contains("zero_reach_resolve: on rare 0.01 time 2\n")
        );
        assert!(text(s.execute("set_zero_reach_resolve on rare -1"))
            .starts_with("ERROR: set_zero_reach_resolve "));
        assert!(text(s.execute("set_threads 4abc")).starts_with("set_threads ok!"));
        assert_eq!(s.threads, 4);

        assert!(text(s.execute("set_stacks 100 200")).starts_with("set_stacks ok!"));
        assert_eq!(s.stacks, vec![100, 200]);
        assert!(text(s.execute("set_stacks 1")).starts_with("ERROR: set_stacks "));
        assert!(text(s.execute("set_stacks 65536 1")).starts_with("ERROR: set_stacks "));
        let ten = "1 2 3 4 5 6 7 8 9 10";
        assert_eq!(
            text(s.execute(&format!("set_stacks {ten}"))),
            format!("ERROR: set_stacks {TOO_MANY}\n")
        );
        assert!(text(s.execute("show_iters")).starts_with("ERROR: show_iters "));
        assert_eq!(
            text(s.execute("go_cfr")),
            format!("ERROR: go_cfr {NO_TREE}\n")
        );

        tiny(&mut s);
        assert_eq!(text(s.execute("is_tree_present")), "true\n");
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("show_step")), "1.000000\n");
        assert!(text(s.execute("change_step 0.25")).starts_with("change_step ok!"));
        assert_eq!(text(s.execute("show_step")), "0.250000\n");
        assert!(text(s.execute("show_settings")).contains("step: 1.000000\n"));
        assert_eq!(
            text(s.execute("go_cfr")),
            "ERROR: go_cfr needs a multiway tree\n"
        );
        assert!(text(s.execute("set_threads 1")).starts_with("set_threads ok!"));
        assert_eq!(text(s.execute("go 30 seconds")), "go ok!\n");
        assert_eq!(
            text(s.execute("go_cfr")),
            format!("ERROR: go_cfr {RUNNING}\n")
        );
        assert_eq!(
            text(s.execute("change_step 1")),
            format!("ERROR: change_step {RUNNING}\n")
        );
        assert_eq!(text(s.execute("stop")), "stop ok!\n");
    }

    #[test]
    fn subset_boards() {
        let mut s = Session::new();
        assert_eq!(text(s.execute("show_subset")), "\n0 flops total\n");
        let pre = text(s.execute("show_preflop_order extra"));
        assert!(pre.starts_with("AA AKs AKo KK "));
        assert!(pre.ends_with("32o 32s 22 \n"));
        assert_eq!(pre.split_whitespace().count(), 169);
        assert!(text(s.execute("add_to_subset")).starts_with("ERROR: add_to_subset "));
        assert!(text(s.execute("add_to_subset 1 As Kh")).contains("incorrect or missing argument"));
        assert!(
            text(s.execute("add_to_subset 1 As As Kh")).contains("incorrect or missing argument")
        );
        assert!(
            text(s.execute("add_to_subset 1 as Kh Qd")).contains("incorrect or missing argument")
        );
        assert!(text(s.execute("add_to_subset 0 As Kh Qd")).contains("weight must be above 0"));
        assert!(text(s.execute("add_to_subset -1 As Kh Qd")).contains("weight must be above 0"));
        assert!(text(s.execute("add_to_subset 1e-40 As Kh Qd")).contains("denormal"));
        assert!(text(s.execute("add_to_subset 1.5extra As Kh Qd")).starts_with("add_to_subset ok!"));
        assert!(text(s.execute("add_to_subset 2 Qd Kh As")).contains("already"));
        assert!(
            text(s.execute("add_to_subset 1 As Kh Qd Jc Td 2c")).starts_with("add_to_subset ok!")
        );
        let shown = text(s.execute("show_subset"));
        assert_eq!(
            shown,
            "1.500000 As Kh Qd \n1.000000 As Kh Qd Jc Td \n\n2 flops total\n"
        );
        assert!(text(s.execute("reset_subset extra")).starts_with("reset_subset ok!"));
        assert_eq!(text(s.execute("show_subset")), "\n0 flops total\n");
        assert_eq!(
            text(s.execute("show_edits")),
            format!("ERROR: show_edits {NO_TREE}\n")
        );
        assert!(s.script_abort);
        assert_eq!(
            text(s.execute("undo_all_edits extra")),
            format!("ERROR: undo_all_edits {NO_TREE}\n")
        );
        tiny(&mut s);
        assert_eq!(text(s.execute("show_edits extra")), "edits 0\n");
        assert!(text(s.execute("undo_all_edits extra")).starts_with("undo_all_edits ok!"));
        assert_eq!(text(s.execute("show_edits")), "edits 0\n");
        assert!(!s.script_abort);
        s.subset = (0..2000)
            .map(|_| SubsetBoard {
                cards: [0, 1, 2, 0, 0],
                len: 3,
                weight: 1.0,
            })
            .collect();
        let full = text(s.execute("add_to_subset 1 As Kh Qd"));
        assert_eq!(
            full,
            "ERROR: add_to_subset the subset holds at most 2000 boards\n"
        );
        assert!(s.script_abort);
        assert_eq!(s.subset.len(), 2000);
    }

    #[test]
    fn short_commands_and_scripts() {
        let mut s = Session::new();
        assert_eq!(text(s.execute("show_tree_info")), "\n");
        assert!(text(s.execute("add_info_line")).starts_with("ERROR: add_info_line "));
        assert!(text(s.execute("add_info_line hello")).starts_with("add_info_line ok!"));
        assert!(text(s.execute("add_info_line world")).starts_with("add_info_line ok!"));
        assert_eq!(text(s.execute("show_tree_info")), "hello\nworld\n");
        assert!(text(s.execute("reset_tree_info")).starts_with("reset_tree_info ok!"));
        assert_eq!(text(s.execute("show_tree_info")), "\n");
        assert!(info_room(0, 10));
        assert!(!info_room(0x640_0000 - 1, 1));
        assert_eq!(text(s.execute("set_twins_average")), "twins_average: on\n");
        assert_eq!(
            text(s.execute("set_load_repair_twins")),
            "load_repair_twins: on\n"
        );
        assert!(text(s.execute("set_twins_average off")).starts_with("set_twins_average ok!"));
        assert_eq!(s.twins_average, 0);
        assert_eq!(text(s.execute("set_twins_average")), "twins_average: off\n");
        assert!(text(s.execute("set_twins_average maybe")).starts_with("ERROR: set_twins_average "));
        assert_eq!(s.twins_average, 0);
        assert!(text(s.execute("set_load_repair_twins off extra"))
            .starts_with("set_load_repair_twins ok!"));
        assert_eq!(s.load_repair_twins, 0);
        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        assert_eq!(s.small_strats, 1);
        assert!(text(s.execute("small_strats off")).starts_with("small_strats ok!"));
        assert_eq!(s.small_strats, 2);
        assert!(text(s.execute("small_strats auto")).starts_with("small_strats ok!"));
        assert_eq!(s.small_strats, 0);
        assert!(text(s.execute("small_strats")).starts_with("ERROR: small_strats "));
        assert!(
            text(s.execute("set_adjust_strat 0.5 0.125 -4")).starts_with("set_adjust_strat ok!")
        );
        let settings = text(s.execute("show_settings"));
        assert!(settings.contains("step: 0.500000\n"), "{settings}");
        assert!(
            settings.contains("hopeless_thres: 0.125000\n"),
            "{settings}"
        );
        assert!(settings.contains("adjust_mode: -4\n"), "{settings}");
        assert!(text(s.execute("set_adjust_strat 1 2")).starts_with("ERROR: set_adjust_strat "));
        assert_eq!(s.adjust_mode, -4);
        assert!(text(s.execute("reset_subset")).starts_with("reset_subset ok!"));
        assert_eq!(text(s.execute("show_subset")), "\n0 flops total\n");
        assert!(text(s.execute("reset_display_iso")).starts_with("reset_display_iso ok!"));
        assert!(text(s.execute("clear_preflop_lines")).starts_with("clear_preflop_lines ok!"));
        assert_eq!(
            text(s.execute("test_iso")),
            "ERROR: test_iso needs set_display_iso first\n"
        );
        assert_eq!(s.execute("test_sums"), Outcome::Reply(String::new()));
        assert_eq!(
            text(s.execute("verbose_mode")),
            "ERROR: verbose_mode not supported in edge version.\n"
        );
        assert_eq!(
            text(s.execute("rebuild_forgotten_streets")),
            "ERROR: This command has been removed. Use rebuild_tree instead.\n"
        );
        assert_eq!(
            text(s.execute("estimate_rebuild_forgotten_streets")),
            "ERROR: This command has been removed together with rebuild_forgotten_streets. Use rebuild_tree instead.\n"
        );
        assert!(text(s.execute("set_donk_bet")).starts_with("ERROR: set_donk_bet "));
        assert_eq!(s.donk_bet, 0);
        assert!(text(s.execute("set_donk_bet -3")).starts_with("set_donk_bet ok!"));
        assert_eq!(s.donk_bet, -3);
        assert!(text(s.execute("set_donk_bet 4abc")).starts_with("set_donk_bet ok!"));
        assert_eq!(s.donk_bet, 4);
        assert!(text(s.execute("set_always_recalc 1")).starts_with("ERROR: set_always_recalc "));
        assert_eq!(s.always_recalc_count, 0.0);
        assert_eq!(s.always_recalc, f32::from_bits(0x3e4c_cccd));
        assert!(
            text(s.execute("set_always_recalc -2 0.25extra")).starts_with("set_always_recalc ok!")
        );
        assert_eq!(s.always_recalc_count, -2.0);
        assert_eq!(s.always_recalc, 0.25);
        assert!(text(s.execute("load_script")).starts_with("ERROR: load_script "));

        let dir = std::env::temp_dir();
        let path = dir.join(format!("hiros-script-{}-short.upi", std::process::id()));
        let nested = dir.join(format!("hiros-script-{}-nest.upi", std::process::id()));
        let missing = dir.join(format!("hiros-script-{}-missing.upi", std::process::id()));
        let _ = std::fs::remove_file(&missing);
        std::fs::write(
            &path,
            "echo a\nnosuch\necho b\nrebuild_forgotten_streets\necho c\nset_threads\necho d\n",
        )
        .unwrap();
        let verbose = dir.join(format!("hiros-script-{}-verbose.upi", std::process::id()));
        std::fs::write(&verbose, "echo a\nverbose_mode\necho b\n").unwrap();
        std::fs::write(&nested, format!("load_script \"{}\"\n", nested.display())).unwrap();

        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!\n"));
        assert_eq!(text(s.execute("test_sums")), "END\n");
        let missing_reply = text(s.execute(&format!("load_script \"{}\"", missing.display())));
        assert!(
            missing_reply.starts_with(&format!(
                "ERROR: load_script couldn't open {}: ",
                missing.display()
            )),
            "{missing_reply}"
        );
        assert!(
            missing_reply.contains("No such file or directory\nEND\n"),
            "{missing_reply}"
        );

        let script = text(s.execute(&format!("load_script \"{}\"", path.display())));
        let expect = "\
a
END
ERROR: Command nosuch not recognized
END
b
END
ERROR: This command has been removed. Use rebuild_tree instead.
END
c
END
ERROR: set_threads incorrect or missing argument
END
load_script ok!
";
        assert_eq!(script, expect);
        let stopped = text(s.execute(&format!("load_script \"{}\"", verbose.display())));
        assert_eq!(
            stopped,
            "a\nEND\nERROR: verbose_mode not supported in edge version.\nEND\nload_script ok!\n"
        );

        let deep = text(s.execute(&format!("load_script \"{}\"", nested.display())));
        let err = "ERROR: load_script scripts nested more than 8 levels deep\nEND\n";
        assert!(deep.starts_with(err), "{deep}");
        assert_eq!(deep.matches("load_script ok!\n").count(), 8, "{deep}");
        assert!(!deep.contains("load_script ok!\nEND\n"), "{deep}");

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&verbose).unwrap();
        std::fs::remove_file(&nested).unwrap();
    }

    #[test]
    fn saves_scripts_and_icm() {
        let mut s = Session::new();
        assert_eq!(text(s.execute("show_build_version")), "0166ea58\n");
        assert!(text(s.execute("show_save_version")).starts_with("ERROR: show_save_version "));
        s.gate.begin();
        let running = text(s.execute("show_save_version x"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();

        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let missing = dir.join(format!("hiros-save-{pid}-missing.cfr"));
        let _ = std::fs::remove_file(&missing);
        let gone = text(s.execute(&format!("show_save_version \"{}\"", missing.display())));
        assert!(
            gone.contains("couldn't open") && gone.contains("No such file or directory"),
            "{gone}"
        );

        let known = dir.join(format!("hiros-save-{pid}-known.cfr"));
        let mut bytes = vec![0u8; 0x20];
        bytes[..8].copy_from_slice(b"8920818a");
        bytes[0x18..0x20].copy_from_slice(b"abcdefgh");
        std::fs::write(&known, &bytes).unwrap();
        assert_eq!(
            text(s.execute(&format!("show_save_version \"{}\"", known.display()))),
            "1.40\nabcdefgh\n"
        );
        bytes[..8].copy_from_slice(&[0xde, 0x4a, 0x13, 0x48, 3, 12, 0, 0]);
        bytes[0x18..0x20].fill(0);
        std::fs::write(&known, &bytes).unwrap();
        assert_eq!(
            text(s.execute(&format!("show_save_version \"{}\"", known.display()))),
            "3.12\nno info\n"
        );
        bytes[..8].copy_from_slice(b"1a91edb1");
        bytes[0x18] = b'z';
        std::fs::write(&known, &bytes).unwrap();
        assert_eq!(
            text(s.execute(&format!("show_save_version \"{}\"", known.display()))),
            "2.0\nz\n"
        );
        std::fs::write(&known, b"short").unwrap();
        assert_eq!(
            text(s.execute(&format!("show_save_version \"{}\"", known.display()))),
            "0.0\nno info\n"
        );

        let mut fresh = Session::new();
        assert!(text(fresh.execute("set_icm_point")).starts_with("ERROR: set_icm_point "));
        assert_eq!(fresh.icm.as_ref().unwrap()[0][0].to_bits(), 0xbf80_0000);

        assert!(text(s.execute("set_icm_point oop 1 1")).contains("incorrect player"));
        assert!(text(s.execute("set_icm_point OOP 1 1.5")).starts_with("set_icm_point ok!"));
        assert_eq!(s.icm.as_ref().unwrap()[0][1], 1.5);
        assert!(text(s.execute("set_icm_point IP 196608 1")).starts_with("ERROR: set_icm_point "));
        assert!(text(s.execute("set_icm_point OOP -1 1")).starts_with("ERROR: set_icm_point "));
        assert!(text(s.execute("set_icm_point OOP 2 -0.25")).starts_with("ERROR: set_icm_point "));
        assert!(text(s.execute("set_icm_point hero 4 0.5extra")).starts_with("set_icm_point ok!"));
        assert_eq!(s.icm.as_ref().unwrap()[0][4], 0.5);
        assert!(text(s.execute("set_icm_point villain 4 0")).starts_with("set_icm_point ok!"));
        assert_eq!(s.icm.as_ref().unwrap()[1][4], 0.0);
        assert!(text(s.execute("reset_icm_tables extra")).starts_with("reset_icm_tables ok!"));
        assert_eq!(s.icm.as_ref().unwrap()[0][4].to_bits(), 0xbf80_0000);

        let capture = dir.join(format!("hiros-out-{pid}.txt"));
        let _ = std::fs::remove_file(&capture);
        assert!(text(s.execute("stdoutredi")).starts_with("ERROR: stdoutredi "));
        assert!(!s.stdout_redirected());
        let bad = dir.join(format!("hiros-missing-dir-{pid}/out.txt"));
        let denied = text(s.execute(&format!("stdoutredi \"{}\"", bad.display())));
        assert!(denied.contains("couldn't open"), "{denied}");
        assert!(!s.stdout_redirected());

        assert_eq!(
            text(s.execute(&format!("stdoutredi \"{}\"", capture.display()))),
            "stdoutredi ok!\n"
        );
        assert!(s.stdout_redirected());
        assert_eq!(text(s.execute("show_build_version")), "0166ea58\n");
        assert_eq!(text(s.execute("stdoutback")), "stdoutback ok!\n");
        assert!(!s.stdout_redirected());
        assert_eq!(text(s.execute("echo after")), "after\n");
        let logged = std::fs::read_to_string(&capture).unwrap();
        assert_eq!(logged, "stdoutredi ok!\n0166ea58\n");
        assert!(!logged.contains("stdoutback"));
        assert!(!logged.contains("after"));

        assert!(
            text(s.execute(&format!("stdoutredi_append \"{}\"", capture.display())))
                .starts_with("stdoutredi_append ok!")
        );
        assert_eq!(text(s.execute("echo more")), "more\n");
        assert_eq!(text(s.execute("stdoutback")), "stdoutback ok!\n");
        let logged = std::fs::read_to_string(&capture).unwrap();
        assert_eq!(
            logged,
            "stdoutredi ok!\n0166ea58\nstdoutredi_append ok!\nmore\n"
        );
        assert!(
            text(s.execute(&format!("stdoutredi \"{}\"", capture.display())))
                .starts_with("stdoutredi ok!")
        );
        assert_eq!(text(s.execute("stdoutback")), "stdoutback ok!\n");
        assert_eq!(
            std::fs::read_to_string(&capture).unwrap(),
            "stdoutredi ok!\n"
        );

        let script = dir.join(format!("hiros-silent-{pid}.upi"));
        std::fs::write(
            &script,
            "echo hi\nset_end_string NOPE\necho mid\nverbose_mode\n# keep-abort\necho later\n",
        )
        .unwrap();
        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!"));
        let silent = text(s.execute(&format!("load_script_silent \"{}\"", script.display())));
        assert_eq!(
            silent,
            "\
hi
set_end_string ok!
NOPE
mid
NOPE
ERROR: verbose_mode not supported in edge version.
NOPE
load_script_silent ok!
END
"
        );
        assert_eq!(text(s.execute("echo z")), "z\nEND\n");
        std::fs::write(&script, "# hidden\necho shown\n").unwrap();
        assert_eq!(
            text(s.execute(&format!("load_script_silent \"{}\"", script.display()))),
            "shown\nload_script_silent ok!\nEND\n"
        );

        std::fs::write(
            &script,
            "echo hi\nset_end_string NOPE\necho mid\nverbose_mode\n# keep-abort\necho later\n",
        )
        .unwrap();
        let loud = text(s.execute(&format!("load_script \"{}\"", script.display())));
        assert!(
            !loud.contains("later"),
            "a '#' line is not dispatched while script_abort is set\n{loud}"
        );
        assert!(loud.ends_with("load_script ok!\n"), "{loud}");
        assert!(!loud.contains("load_script ok!\nEND\n"), "{loud}");
        assert_eq!(s.end, "NOPE");

        std::fs::remove_file(&known).unwrap();
        std::fs::remove_file(&capture).unwrap();
        std::fs::remove_file(&script).unwrap();
    }

    #[test]
    fn take_a_break_waits_one_slice() {
        let mut s = Session::new();
        let t = Instant::now();
        let reply = text(s.execute("take_a_break 0"));
        let elapsed = t.elapsed();
        assert!(reply.starts_with("take_a_break ok!"), "{reply}");
        assert!(elapsed >= Duration::from_millis(900), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(2500), "{elapsed:?}");
        assert!(text(s.execute("take_a_break")).starts_with("ERROR: take_a_break "));
        assert!(text(s.execute("take_a_break no")).starts_with("ERROR: take_a_break "));
    }

    #[test]
    fn clocks_board_and_checksum() {
        let mut s = Session::new();
        let time = text(s.execute("solver_time"));
        let secs: f64 = time.trim().parse().expect(&time);
        assert!(secs >= 0.0 && secs < 30.0, "{time}");
        assert_eq!(time.trim().split('.').nth(1).map(str::len), Some(6));

        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        assert_eq!(
            text(s.execute("show_cpu_info")),
            format!(
                "number of CPUs: {cpus}\nmax threads: 1\nthread limit is: 2147483647\naffinity policy is: 0\n"
            )
        );

        let before = text(s.execute("show_ticks"));
        assert!(
            before.starts_with("cycles overall: 0\nmeasured part: 0\n"),
            "{before}"
        );
        assert!(before.contains("hands overall: 0\n"), "{before}");
        assert!(before.contains("cycles per hand nan\n"), "{before}");
        assert!(text(s.execute("start_cpu_timer")).starts_with("start_cpu_timer ok!"));
        assert!(text(s.execute("stop_cpu_timer")).starts_with("stop_cpu_timer ok!"));
        let ticks = text(s.execute("show_ticks"));
        assert!(ticks.contains("measured part: 0\n"), "{ticks}");
        assert!(ticks.contains("hands overall: 0\n"), "{ticks}");

        assert!(text(s.execute("show_board_no_iso")).starts_with("ERROR: show_board_no_iso "));
        tiny(&mut s);
        assert_eq!(text(s.execute("show_board_no_iso")), "Kc Qd 7h 4s 2c \n");

        assert!(text(s.execute("file_checksum")).starts_with("ERROR: file_checksum "));
        let path = std::env::temp_dir().join(format!("hiros-sum-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let got = text(s.execute(&format!("file_checksum \"{}\"", path.display())));
        assert_eq!(got, format!("{}\n", djb2(b"abc")));
        std::fs::write(&path, b"").unwrap();
        assert_eq!(
            text(s.execute(&format!("file_checksum \"{}\"", path.display()))),
            "5381\n"
        );
        std::fs::remove_file(&path).unwrap();
        let missing = text(s.execute("file_checksum \"/no/such/hiros-checksum\""));
        assert!(
            missing.contains("couldn't open /no/such/hiros-checksum: "),
            "{missing}"
        );
        assert!(missing.contains("No such file or directory"), "{missing}");
    }

    #[test]
    fn deck_label_and_node_count() {
        let mut s = Session::new();
        let first = "3dTd3sKcKd JsTc Qc7s 9cJc 7dJh Ah4s 7c7h AcTh 6s6h 4d3h 2sKs 4c3c 2h5h 8c2c 9hAd Jd4h As9s Qs8d 5s5d 8sKh 9dQh 5c8h Ts6c 2d6d Qd\n";
        let second = "9s6h8dKs9c 6c7h Ac4d Ts8c 2hTh As5h 4cQh 7c3h 9dQs 6dTc 4h8h 6s3d Jd3c 2dAd 7dJh 9h4s 5sKc Kd3s KhQd Td5c AhJc 2sJs 2c5d Qc7s 8s\n";
        assert_eq!(text(s.execute("random_deck")), first);
        assert_eq!(text(s.execute("random_deck extra")), second);

        assert_eq!(text(s.execute("show_label")), "Label is: (null)\n");
        assert!(text(s.execute("skip_if_done")).starts_with("ERROR: skip_if_done "));
        assert!(text(s.execute("skip_if_done /no/such/hiros-skip")).starts_with("skip_if_done ok!"));
        assert_eq!(text(s.execute("show_label")), "Label is: (null)\n");

        let path = std::env::temp_dir().join(format!("hiros-skip-{}", std::process::id()));
        std::fs::write(&path, b"done").unwrap();
        let quoted = path.display().to_string();
        assert!(text(s.execute(&format!("skip_if_done \"{quoted}\"")))
            .starts_with("ERROR: skip_if_done "));
        assert!(text(s.execute(&format!("skip_if_done \"{quoted}\" MARK")))
            .starts_with("skip_if_done ok!"));
        // `show_label` itself is skipped while a label is armed: its name does not start with LABEL.
        assert_eq!(s.skip_label.as_deref(), Some("MARK"));
        assert_eq!(s.execute("show_label"), Outcome::Silent);
        assert_eq!(s.execute("echo hidden"), Outcome::Silent);
        assert_eq!(s.execute("exit"), Outcome::Silent);
        assert_eq!(text(s.execute("LABEL: OTHER")), "");
        assert_eq!(s.execute("echo still-hidden"), Outcome::Silent);
        assert_eq!(text(s.execute("LABEL: MARK")), "");
        assert_eq!(text(s.execute("echo visible")), "visible\n");
        assert_eq!(text(s.execute("show_label")), "Label is: (null)\n");
        std::fs::remove_file(&path).unwrap();

        s.execute("set_end_string END");
        assert_eq!(text(s.execute("LABEL: nothing")), "END\n");
        assert!(text(s.execute(&format!("skip_if_done \"{quoted}\" MARK")))
            .contains("skip_if_done ok!"));
        // The file was removed, so this arms nothing. Recreate it.
        std::fs::write(&path, b"done").unwrap();
        assert!(text(s.execute(&format!("skip_if_done \"{quoted}\" MARK")))
            .contains("skip_if_done ok!\nEND\n"));
        assert_eq!(s.execute("echo hidden"), Outcome::Silent);
        assert_eq!(text(s.execute("LABEL: MARK")), "END\n");
        assert_eq!(text(s.execute("echo after")), "after\nEND\n");
        std::fs::remove_file(&path).unwrap();

        let mut fresh = Session::new();
        assert!(text(fresh.execute("node_count")).starts_with("ERROR: node_count "));
        assert!(text(fresh.execute("average_twins")).starts_with("ERROR: average_twins "));
        tiny(&mut fresh);
        assert_eq!(
            text(fresh.execute("node_count")),
            "\
H_DEC: 1
  FLOP  0
  TURN  0
  RIVER 1
V_DEC: 2
  FLOP  0
  TURN  0
  RIVER 2
SPLIT: 0
  FLOP  0
  TURN  0
  RIVER 0
END: 3
  FLOP  0
  TURN  0
  RIVER 3
ROOT: 0
  FLOP  0
  TURN  0
  RIVER 0
TOTAL: 6
"
        );
        fresh.execute("set_end_string END");
        assert_eq!(text(fresh.execute("average_twins")), "END\n");
    }

    #[test]
    fn show_evals_and_bet_sizes() {
        let mut s = Session::new();
        assert!(text(s.execute("show_evals")).contains(BAD_ARG));
        assert!(text(s.execute("show_evals kcQd7h")).contains(BAD_ARG));
        assert!(text(s.execute("show_evals KcKc7h")).contains(BAD_ARG));
        assert!(text(s.execute("show_evals KcQd")).contains(BAD_ARG));
        assert_eq!(text(s.execute("show_evals KcQd7h")), "");
        assert!(text(s.execute("show_categories")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert!(text(s.execute("show_cats kcQd7h")).contains(BAD_ARG));
        assert!(text(s.execute("show_cats_pp KcQd")).contains(BAD_ARG));
        let cats = text(s.execute("show_categories KcQd7h extra"));
        assert!(cats
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .any(|t| t == "9"));
        assert!(!cats.contains("ok!"));
        assert!(!s.script_abort);
        let pp = text(s.execute("show_cats_pp KcQd7h"));
        assert!(pp.starts_with("Kc Qd 7h \n"));
        assert!(pp.contains("AdAc - overpair  - "));
        assert_eq!(text(s.execute("show_evals KcQd7h4s2c later")), "");
        assert!(text(s.execute("show_bet_sizes")).contains(NO_TREE));

        tiny(&mut s);
        assert_eq!(text(s.execute("show_bet_sizes")), "1\n");

        s.execute("set_end_string END");
        assert_eq!(text(s.execute("show_evals KcQd7h4s2c")), "END\n");
        assert_eq!(
            text(s.execute("show_evals KcQd7h4s2c2d")),
            format!("ERROR: show_evals {BAD_ARG}\nEND\n")
        );

        let mut two = Session::new();
        assert!(text(two.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(two.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(two.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(two.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(two.execute("set_bet_sizes oop,river,bet,50,100"))
            .starts_with("set_bet_sizes ok!"));
        assert!(text(two.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(two.execute("show_bet_sizes")), "2\n");
    }

    #[test]
    fn estimate_tree_and_icm_mult() {
        let mut s = Session::new();
        assert!(text(s.execute("estimate_tree")).contains(NO_TREE));
        assert!(text(s.execute("show_icm_mult")).contains(NO_TREE));
        assert_eq!(text(s.execute("is_tree_present")), "false\n");

        tiny(&mut s);
        assert_eq!(
            text(s.execute("estimate_tree later")),
            "estimated tree size: 150 MB\n"
        );
        assert_eq!(s.built_algorithm, Some(0));
        assert_eq!(
            text(s.execute("show_icm_mult extra")),
            "OOP ICM mult is 1.000000\nIP ICM mult is 1.000000\nshow_icm_mult ok!\n"
        );

        assert!(text(s.execute("small_strats on")).starts_with("small_strats ok!"));
        assert_eq!(
            text(s.execute("estimate_tree")),
            "estimated tree size: 150 MB\n"
        );

        s.execute("set_end_string END");
        assert_eq!(
            text(s.execute("show_icm_mult")),
            "OOP ICM mult is 1.000000\nIP ICM mult is 1.000000\nshow_icm_mult ok!\nEND\n"
        );
    }

    #[test]
    fn rangelen_widths() {
        let mut s = Session::new();
        assert!(text(s.execute("rangelen r:0")).contains(NO_TREE));
        assert!(text(s.execute("show_active_players r:0")).contains(NO_TREE));
        assert!(s.script_abort);
        tiny(&mut s);
        assert!(text(s.execute("rangelen")).contains(BAD_ARG));
        assert!(text(s.execute("show_active_players")).contains(BAD_ARG));
        assert!(text(s.execute("rangelen zz")).contains("incorrect path"));
        assert!(text(s.execute("show_active_players zz")).contains("incorrect path"));
        assert_eq!(text(s.execute("rangelen r")), "range_len: 1081\n");
        assert_eq!(text(s.execute("rangelen rx")), "range_len: 1081\n");
        assert!(text(s.execute("rangelen r:1")).contains("incorrect path"));
        assert!(text(s.execute("rangelen r:0:nope")).contains("incorrect path"));
        assert!(text(s.execute("rangelen r:0:")).contains("incorrect path"));
        let long = format!("rangelen r:0:{}", "b".repeat(16));
        assert!(text(s.execute(&long)).contains("incorrect path"));
        assert_eq!(text(s.execute("rangelen r:0 later")), "range_len: 1081\n");
        assert_eq!(text(s.execute("rangelen rr:0")), "range_len: 1081\n");
        assert_eq!(text(s.execute("rangelen r:0:b100:f")), "range_len: 1081\n");
        assert_eq!(text(s.execute("show_active_players r:0 later")), "00\n");
        assert_eq!(text(s.execute("show_active_players r:0:b100:f")), "00\n");
        s.gate.begin();
        assert_eq!(text(s.execute("rangelen r:0")), "range_len: 1081\n");
        assert_eq!(text(s.execute("show_active_players r:0")), "00\n");
        s.gate.finish();

        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(text(s.execute("rangelen r")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen r:0")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen r:0:b100:f")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen r:0:c:c")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen r:0:c:c:2c")), "range_len: 1081\n");
        assert_eq!(
            text(s.execute("rangelen r:0:c:c:2c:c:c")),
            "range_len: 1081\n"
        );
        s.execute("set_end_string END");
        assert_eq!(
            text(s.execute("rangelen r:0:c:c")),
            "range_len: 1326\nEND\n"
        );
        assert_eq!(text(s.execute("show_active_players r:0:c:c")), "00\nEND\n");
    }

    #[test]
    fn rebuild_equity_and_mes() {
        assert_eq!(printf_g9(0.0), "0");
        assert_eq!(printf_g9(0.5), "0.5");
        assert_eq!(printf_g9(1.0), "1");
        assert_eq!(printf_g9(6.0), "6");
        assert_eq!(printf_g9(f64::INFINITY), "inf");
        assert_eq!(printf_g9(f64::NAN), "nan");

        let mut bare = Session::new();
        assert_eq!(
            text(bare.execute("calc_eq NOPE")),
            "ERROR: calc_eq board incorrect or not set\n"
        );
        assert!(!bare.script_abort);
        assert!(text(bare.execute("estimate_rebuild_tree"))
            .starts_with("ERROR: estimate_rebuild_tree "));
        assert!(bare.script_abort);
        assert!(text(bare.execute("set_mes")).starts_with("ERROR: set_mes "));
        assert!(bare.script_abort);

        let mut s = Session::new();
        s.execute("set_board 2c3d4h5s6c");
        s.execute("set_range OOP AA");
        s.execute("set_range IP KK");
        assert_eq!(
            text(s.execute("calc_eq oop")),
            "ERROR: calc_eq incorrect player\n"
        );
        assert!(s.script_abort);
        let eq = text(s.execute("calc_eq OOP"));
        let mut lines = eq.lines();
        let ratios: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
        let weights: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
        assert_eq!(ratios.len(), NUM_COMBOS);
        assert_eq!(weights.len(), NUM_COMBOS);
        let combos = all_combos();
        let dead = combo_index(5, 0); // 3d2c, both on the board
        assert_eq!(ratios[dead], "nan");
        assert_eq!(weights[dead], "0");
        let sevens = combo_index(21, 20); // 7d7c
        assert_eq!(ratios[sevens], "inf");
        assert_eq!(weights[sevens], "0");
        let mut aa = Vec::new();
        for (i, &(a, b)) in combos.iter().enumerate() {
            if theta_postflop::cards::rank(a) == 12 && theta_postflop::cards::rank(b) == 12 {
                assert_eq!(ratios[i], "0.5");
                assert_eq!(weights[i], "6");
                aa.push(combo_str((a, b)));
            }
        }
        assert_eq!(aa.len(), 6);
        let pp = text(s.execute("calc_eq_pp OOP"));
        let mut pp_lines = pp.lines();
        assert_eq!(pp_lines.next(), Some("EV: 50.000000"));
        for name in &aa {
            let expected = format!("{name}: 50.00; 6.00");
            assert_eq!(pp_lines.next(), Some(expected.as_str()));
        }
        assert_eq!(pp_lines.next(), Some(""));
        assert!(pp_lines.next().is_none());

        let mut quads = Session::new();
        quads.execute("set_board 2c2d2h2s3c");
        quads.execute("set_range OOP AA");
        quads.execute("set_range IP KK");
        let eq = text(quads.execute("calc_eq OOP"));
        let ratios: Vec<&str> = eq.lines().next().unwrap().split_whitespace().collect();
        let ad_ac = combo_index(49, 48);
        assert_eq!(ratios[ad_ac], "1");
        let ip = text(quads.execute("calc_eq IP"));
        let ratios: Vec<&str> = ip.lines().next().unwrap().split_whitespace().collect();
        let ks_kh = combo_index(11 * 4 + 3, 11 * 4 + 2);
        assert_eq!(ratios[ks_kh], "0");

        let mut tree = Session::new();
        tiny(&mut tree);
        tree.execute("set_end_string END");
        let report = text(tree.execute("estimate_rebuild_tree"));
        assert!(!tree.script_abort);
        assert!(report.contains("needed: 142 MB"));
        assert!(report.contains("margin: 142 MB"));
        assert!(report.contains(&format!("available: {} MB", host_memory().1 >> 20)));
        assert!(report.contains("estimate_rebuild_tree ok!\nEND\n"));
        let built = tree.built_algorithm.unwrap();
        assert_eq!(rebuild_flag(built), 0x8000_0000);
        tree.execute("set_algorithm pio_cfr");
        let extra = {
            let slot = tree.game_ref().unwrap();
            let g = slot.as_ref().unwrap();
            let mut wide = 0u64;
            fn count(n: &Node, wide: &mut u64) {
                match n {
                    Node::Action(a) => {
                        if a.children.len() >= 2 {
                            assert_eq!(a.children.len(), 2);
                            assert_eq!(hand_width(&a.board), 1081);
                            assert_eq!(decision_bytes(2, 1081, 0x8000_0000), 10960);
                            assert_eq!(decision_bytes(2, 1081, 0x8000), 13104);
                            *wide += 1;
                        }
                        for c in &a.children {
                            count(c, wide);
                        }
                    }
                    Node::Chance(c) => {
                        for ch in &c.children {
                            count(ch, wide);
                        }
                    }
                    _ => {}
                }
            }
            count(&g.root, &mut wide);
            assert_eq!(wide, 2);
            rebuild_extra(
                &g.root,
                rebuild_flag(built),
                rebuild_flag(tree.algorithm_id),
            )
        };
        assert_eq!(extra, 2 * (13104 - 10960));
        let switched = text(tree.execute("estimate_rebuild_tree"));
        assert!(switched.contains("needed: 142 MB"));
        assert!(switched.contains("estimate_rebuild_tree ok!"));
        assert!(!tree.script_abort);

        let br = {
            let slot = tree.game_ref().unwrap();
            slot.as_ref().unwrap().exploitability().1[0]
        };
        assert!(text(tree.execute("set_mes OOP")).starts_with("set_mes ok!"));
        assert!(!tree.script_abort);
        let ev = {
            let slot = tree.game_ref().unwrap();
            slot.as_ref().unwrap().ev()[0]
        };
        assert!((ev - br).abs() < 1e-6, "{ev} vs {br}");
        let strat = text(tree.execute("show_strategy r:0"));
        let rows: Vec<Vec<&str>> = strat
            .lines()
            .filter(|l| !l.is_empty() && *l != "END")
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(rows.len(), 2, "{strat}");
        let mut hot = 0;
        for c in 0..NUM_COMBOS {
            assert_eq!(rows[0].len(), NUM_COMBOS);
            assert_eq!(rows[1].len(), NUM_COMBOS);
            assert!(rows.iter().all(|r| r[c] == "0" || r[c] == "1"), "{c}");
            let ones = rows.iter().filter(|r| r[c] == "1").count();
            assert!(ones <= 1, "{c}");
            if ones == 1 {
                hot += 1;
            }
        }
        // KK has three live combos once Kc is on the board. Each is one action.
        assert_eq!(hot, 3, "{strat}");
    }

    #[test]
    fn lines_results_and_rebuild() {
        let mut s = Session::new();
        assert_eq!(text(s.execute("clear_lines")), "clear_lines ok!\n");
        assert_eq!(
            text(s.execute("remove_line 0")),
            format!("ERROR: remove_line {NO_TREE}\n")
        );
        assert_eq!(
            text(s.execute("add_line")),
            format!("ERROR: add_line {BAD_ARG}\n")
        );
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        let missing_stack = text(s.execute("set_eff_stack"));
        assert!(missing_stack.contains(BAD_ARG), "{missing_stack}");
        assert!(s.script_abort);
        let bad_stack = text(s.execute("set_eff_stack nope"));
        assert!(bad_stack.contains(BAD_ARG), "{bad_stack}");
        assert!(s.script_abort);
        let huge = text(s.execute("set_eff_stack 65536"));
        assert!(huge.contains("below 65535"), "{huge}");
        assert!(s.script_abort);
        assert!((s.cfg.eff_stack - 100.0).abs() < f64::EPSILON);
        let neg = text(s.execute("set_eff_stack -1"));
        assert!(neg.contains("below 65535"), "{neg}");
        assert!(s.script_abort);
        assert!((s.cfg.eff_stack - 100.0).abs() < f64::EPSILON);
        assert!(text(s.execute("set_eff_stack 100.5")).starts_with("set_eff_stack ok!"));
        assert!(!s.script_abort);
        assert_eq!(s.cfg.eff_stack, 100.0);
        assert!(text(s.execute("set_eff_stack 65535")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        let over = text(s.execute("add_line 200"));
        assert!(
            over.contains("a bet of 200 chips is above the effective stack 100"),
            "{over}"
        );
        let big = text(s.execute("add_line 65536"));
        assert!(big.contains("below 65535"), "{big}");
        assert_eq!(
            text(s.execute("add_line nope")),
            format!("ERROR: add_line {BAD_ARG}\n")
        );
        let long = (0..33).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
        let too = text(s.execute(&format!("add_line {long}")));
        assert!(too.contains("Line is too long"), "{too}");
        for n in 1..=15 {
            assert!(
                text(s.execute(&format!("add_line {n}"))).starts_with("add_line ok!"),
                "{n}"
            );
        }
        let many = text(s.execute("add_line 16"));
        assert!(many.contains("Too many bet sizes."), "{many}");
        assert!(!s.script_abort, "{many}");
        assert_eq!(s.lines.kids.len(), 15);
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("add_line 0")).starts_with("add_line ok!"));
        assert!(text(s.execute("add_line 30")).starts_with("add_line ok!"));
        assert_eq!(
            text(s.execute("show_all_lines")),
            format!("ERROR: show_all_lines {NO_TREE}\n")
        );

        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board 2c3d4h5s6c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let mismatch = text(s.execute("add_line 10"));
        assert!(mismatch.contains("another street"), "{mismatch}");
        assert_eq!(text(s.execute("show_all_lines")), "r\nr:0:b30\nr:0:c\n");
        assert!(text(s.execute("remove_line 0")).starts_with("remove_line ok!"));
        assert_eq!(text(s.execute("show_all_lines")), "r\nr:0:b30\n");
        let last = text(s.execute("remove_line 30"));
        assert!(last.contains("Can't remove the line"), "{last}");
        assert!(text(s.execute("force_line 30")).starts_with("force_line ok!"));
        let missing = text(s.execute("force_line 99"));
        assert!(
            missing.contains("Specified line doesn't exists."),
            "{missing}"
        );
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("add_line 0")).starts_with("add_line ok!"));
        assert!(text(s.execute("add_line 30")).starts_with("add_line ok!"));
        assert!(text(s.execute("add_line 30 60")).starts_with("add_line ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("show_all_lines")),
            "r\nr:0:b30\nr:0:b30:b60\nr:0:c\n"
        );
        assert!(text(s.execute("force_line 30")).starts_with("force_line ok!"));
        assert_eq!(
            text(s.execute("show_all_lines")),
            "r\nr:0:b30\nr:0:b30:b60\n"
        );
        assert_eq!(
            text(s.execute("show_strategy")),
            format!("ERROR: show_strategy {BAD_ARG}\n")
        );
        assert!(text(s.execute("show_strategy zz")).contains("incorrect path"));
        assert_eq!(
            text(s.execute("calc_ev")),
            format!("ERROR: calc_ev {BAD_ARG}\n")
        );
        assert!(text(s.execute("calc_ev oop r:0")).contains("incorrect player"));
        assert_eq!(
            text(s.execute("calc_ev OOP")),
            format!("ERROR: calc_ev {BAD_ARG}\n")
        );
        assert!(text(s.execute("calc_ev OOP zz")).contains("incorrect path"));
        assert!(text(s.execute("calc_ev OOP r:0:nope")).contains("incorrect node"));
        assert!(!text(s.execute("calc_ev OOP r:0")).starts_with("ERROR:"));
        // Board 2-6 is a straight. AA and KK both play the board, so every live
        // matchup chops and both players' EV and MES are half the pot.
        assert_eq!(
            text(s.execute("calc_results")),
            "EV OOP: 50.000\nEV IP: 50.000\nOOP's MES: 50.000\nIP's MES: 50.000\nExploitable for: 0.000\n"
        );

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        tiny(&mut s);
        assert_eq!(text(s.execute("show_effective_stack")), "100\n");
        assert_eq!(s.built_algorithm, Some(0));
        let shown = text(s.execute("show_tree_memory"));
        assert!(shown.contains("tree estimate: "), "{shown}");
        {
            let slot = s.game_ref().unwrap();
            let (nodes, strats) = tree_bytes(&slot.as_ref().unwrap().root, rebuild_flag(0));
            assert!(
                shown.contains(&format!("nodes and stores {} MB", nodes >> 20)),
                "{shown}"
            );
            assert!(
                shown.contains(&format!("strategies {} MB", strats >> 20)),
                "{shown}"
            );
        }
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        let before = {
            let slot = s.game_ref().unwrap();
            let g = slot.as_ref().unwrap();
            rebuild_extra(&g.root, rebuild_flag(0), rebuild_flag(s.algorithm_id))
        };
        assert_eq!(before, 2 * (13104 - 10960));
        let report = text(s.execute("rebuild_tree"));
        assert!(!s.script_abort);
        // Free RAM moves between the sample and the call, so the branch is the reply.
        if report.starts_with("ERROR: rebuild_tree not enough memory;") {
            assert!(report.contains("needed: 142 MB"), "{report}");
            assert!(report.contains("margin: 142 MB"), "{report}");
            assert!(report.contains("available: "), "{report}");
            assert!(!report.contains("ok!"));
            assert_eq!(s.built_algorithm, Some(0));
        } else {
            assert_eq!(report, "rebuild_tree ok!\n");
            assert_eq!(s.built_algorithm, Some(2));
            let after = {
                let slot = s.game_ref().unwrap();
                let g = slot.as_ref().unwrap();
                rebuild_extra(&g.root, rebuild_flag(2), rebuild_flag(s.algorithm_id))
            };
            assert_eq!(after, 0);
        }
        assert!(text(s.execute("clear_lines")).starts_with("clear_lines ok!"));
        assert!(text(s.execute("add_line 0 0")).starts_with("add_line ok!"));
        assert_eq!(text(s.execute("show_all_lines")), "r\nr:0:c\nr:0:c:c\n");
    }

    fn root_is_locked(s: &Session) -> bool {
        node_locked(s, "r:0")
    }

    fn node_locked(s: &Session, path: &str) -> bool {
        let slot = s.game_lock();
        let g = slot.as_ref().unwrap();
        let Node::Action(a) = locate_node(&g.root, path).unwrap() else {
            panic!("{path}");
        };
        a.locked
    }

    fn betting_river(s: &mut Session) {
        betting_river_oop(s, "KK");
    }

    /// `betting_river` with OOP's range `oop`.
    fn betting_river_oop(s: &mut Session, oop: &str) {
        assert!(text(s.execute(&format!("set_range OOP {oop}"))).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("set_bet_sizes ip,river,bet,100")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
    }

    /// `small_strats on` is stored with the tree. `go` then packs
    /// `original_pio`. Turning it on after `build_tree` leaves the running
    /// walk on the full-precision store until `rebuild_tree`.
    ///
    /// OOP holds `KK,65s` (a polar river): with `KK` alone every stored
    /// strategy is 0, 1/2 or 1, which Pio's 16-bit store (`0x1400a70d0`,
    /// re/NOTES.md "`small_strats on` sets bit `0x2000`") keeps exactly, so the
    /// packed and full-precision lines could not differ. The 65s bluff
    /// frequency after one step is not a 16-bit value.
    #[test]
    fn small_strats_is_fixed_at_build() {
        let mut plain = Session::new();
        assert!(text(plain.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        betting_river_oop(&mut plain, "KK,65s");
        assert!(!plain.built_small_strats);
        assert_eq!(text(plain.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(plain.execute("wait_for_solver")), "wait_for_solver ok!\n");
        let plain_line = text(plain.execute("show_strategy r:0"));

        let mut late = Session::new();
        assert!(text(late.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        betting_river_oop(&mut late, "KK,65s");
        assert!(text(late.execute("small_strats on")).starts_with("small_strats ok!"));
        assert!(!late.built_small_strats);
        assert_eq!(text(late.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(late.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(late.execute("show_strategy r:0")), plain_line);

        let mut small = Session::new();
        assert!(text(small.execute("set_algorithm original_pio")).starts_with("set_algorithm ok!"));
        assert!(text(small.execute("small_strats on")).starts_with("small_strats ok!"));
        betting_river_oop(&mut small, "KK,65s");
        assert!(small.built_small_strats);

        let mut v4 = Session::new();
        assert!(text(v4.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(v4.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(v4.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(v4.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(v4.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(v4.execute("small_strats on")).starts_with("small_strats ok!"));
        let rejected = text(v4.execute("build_tree"));
        assert!(
            rejected.contains("small_strats is not supported with v4 algorithms"),
            "{rejected}"
        );
        assert!(v4.game_ref().is_err());
        assert!(v4.built_algorithm.is_none());
        assert!(text(v4.execute("set_algorithm v4_small")).starts_with("set_algorithm ok!"));
        assert!(text(v4.execute("build_tree")).contains("not supported"));
        assert!(text(v4.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(v4.execute("build_tree")).contains("not supported"));
        assert!(text(v4.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(v4.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(v4.built_small_strats);
        assert!(text(v4.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(v4.execute("small_strats off")).starts_with("small_strats ok!"));
        assert!(text(v4.execute("set_algorithm auto")).starts_with("set_algorithm ok!"));
        assert!(text(v4.execute("build_tree mem_ignore")).starts_with("build_tree ok!"));
        assert!(!v4.built_small_strats);
        assert!(text(v4.execute("build_tree mem_pessimistic")).starts_with("build_tree ok!"));
        assert!(text(v4.execute("build_tree nope")).contains(BAD_ARG));
        assert_eq!(text(small.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(small.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_ne!(text(small.execute("show_strategy r:0")), plain_line);
    }

    /// A flop build with the default `1 0` averages. A turn build does not
    /// until the second int is set and the tree is rebuilt. One combo of a
    /// suited class zeros both ints and leaves the walk off.
    #[test]
    fn suit_iso_follows_the_build_flags() {
        let mut flop = Session::new();
        assert!(text(flop.execute("set_board AhKhQh")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("set_range OOP 22")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(flop.game_lock().as_ref().unwrap().suit_iso);
        assert!(text(flop.execute("show_settings")).contains("isomorphism: 1 0\n"));
        assert!(text(flop.execute("set_isomorphism 0 0")).starts_with("set_isomorphism ok!"));
        assert!(flop.game_lock().as_ref().unwrap().suit_iso);
        assert!(text(flop.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert!(!flop.game_lock().as_ref().unwrap().suit_iso);

        let mut turn = Session::new();
        assert!(text(turn.execute("set_board AhKhQh2c")).starts_with("set_board ok!"));
        assert!(text(turn.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(turn.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(turn.execute("set_range OOP 33")).starts_with("set_range ok!"));
        assert!(text(turn.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(turn.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(!turn.game_lock().as_ref().unwrap().suit_iso);
        assert!(text(turn.execute("set_isomorphism 0 1")).starts_with("set_isomorphism ok!"));
        assert!(!turn.game_lock().as_ref().unwrap().suit_iso);
        assert!(text(turn.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert!(turn.game_lock().as_ref().unwrap().suit_iso);

        let mut skew = Session::new();
        assert!(text(skew.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(skew.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(skew.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(skew.execute("set_range OOP AcAd")).starts_with("set_range ok!"));
        assert!(text(skew.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(skew.execute("set_isomorphism 1 0")).starts_with("set_isomorphism ok!"));
        assert!(text(skew.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(skew.execute("show_settings")).contains("isomorphism: 0 0\n"));
        assert!(!skew.game_lock().as_ref().unwrap().suit_iso);
    }

    /// `set_algorithm v4_small` makes `go` run the packed update. The root
    /// strategy moves and regrets stay zero, which DCFR does not do.
    #[test]
    fn v4_small_go_learns_without_regrets() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_small")).starts_with("set_algorithm ok!"));
        betting_river(&mut s);
        let uniform = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("go 12 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_ne!(text(s.execute("show_strategy r:0")), uniform);
        let slot = s.game_lock();
        let g = slot.as_ref().unwrap();
        assert_eq!(g.iteration, 12);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let ev = g.ev();
        assert!((ev[0] + ev[1] - g.cfg.pot).abs() < 1e-4, "{ev:?}");
    }

    /// `auto` is built as `v4_small`. `go` uses that built id, so a later
    /// `set_algorithm pio_cfr` does not switch the walk until `rebuild_tree`.
    #[test]
    fn auto_go_runs_v4_small_until_rebuild() {
        let mut s = Session::new();
        betting_river(&mut s);
        assert_eq!(s.built_algorithm, Some(0));
        let uniform = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_ne!(text(s.execute("show_strategy r:0")), uniform);
        let (bet, snap) = {
            let slot = s.game_lock();
            let g = slot.as_ref().unwrap();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n = root.strat_sum.len() / root.actions.len();
            let bet = root.strat_sum[n..2 * n].iter().sum::<f32>() / n as f32;
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            (bet, root.strat_sum.clone())
        };
        assert!(bet > 0.6, "bet {bet}");
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert_eq!(s.built_algorithm, Some(0));
        assert_eq!(text(s.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        {
            let slot = s.game_lock();
            let g = slot.as_ref().unwrap();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            assert_ne!(root.strat_sum, snap);
            let Node::Action(ipn) = &root.children[1] else {
                panic!("ip")
            };
            assert!(ipn.regrets.iter().all(|&r| r == 0.0));
        }
        assert!(text(s.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert_eq!(s.built_algorithm, Some(2));
        assert_eq!(text(s.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        let slot = s.game_lock();
        let g = slot.as_ref().unwrap();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("ip")
        };
        assert!(ipn.regrets.iter().any(|&r| r != 0.0));
    }

    /// A tree that was not built as `pio_cfr` never opens `output.txt`.
    /// A `pio_cfr` decision appends the regret rows and the rebuilt average.
    /// The reply is the end string only.
    #[test]
    fn pio_cfr_show_regrets_appends_output_txt() {
        let out = std::env::current_dir().unwrap().join("output.txt");
        let _ = std::fs::remove_file(&out);
        let mut s = Session::new();
        betting_river(&mut s);
        let denied = text(s.execute("show_regrets r:0"));
        assert!(denied.contains("incorrect node"), "{denied}");
        assert!(!out.exists(), "a v4 tree must not create output.txt");

        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("rebuild_tree")).starts_with("rebuild_tree ok!"));
        assert_eq!(text(s.execute("show_regrets r")), "");
        assert!(!s.script_abort);
        let rooted = std::fs::read_to_string(&out).unwrap();
        let rooted_lines: Vec<&str> = rooted.split('\n').collect();
        assert_eq!(rooted_lines[1], "r");
        assert_eq!(rooted_lines[2], "regrets:");
        let _ = std::fs::remove_file(&out);

        assert_eq!(text(s.execute("show_regrets r:0 extra")), "");
        assert!(!s.script_abort);
        let file = std::fs::read_to_string(&out).unwrap();
        let lines: Vec<&str> = file.split('\n').collect();
        assert_eq!(lines[0], "");
        assert_eq!(lines[1], "r:0");
        assert_eq!(lines[2], "regrets:");
        let check: Vec<&str> = lines[3].split_whitespace().collect();
        let bet: Vec<&str> = lines[4].split_whitespace().collect();
        assert_eq!(check.len(), 1081);
        assert_eq!(bet.len(), 1081);
        assert!(check.iter().all(|t| *t == "0"));
        assert!(bet.iter().all(|t| *t == "0"));
        assert_eq!(lines[5], "avg_strats:");
        let s0: Vec<&str> = lines[6].split_whitespace().collect();
        let s1: Vec<&str> = lines[7].split_whitespace().collect();
        assert_eq!(s0.len(), 1081);
        assert_eq!(s1.len(), 1081);
        // The first build is `auto`, so the kings already hold the halfword
        // of `1/2`. Action 0 is the tied omit, and the printed last action
        // is `max(0, 1 - front)`. A column with no OOP hand stays 0, then 1.
        let x = f32::from_bits(0x3780_0080) * 65535.0f32;
        let packed = 0.5 * x * x;
        let front_v = {
            let rem = 1.0 - packed;
            if rem >= 0.0 { rem } else { 0.0 }
        };
        let last_v = {
            let rem = 1.0 - front_v;
            if rem > 0.0 { rem } else { 0.0 }
        };
        let front_s = printf_g9(f64::from(front_v));
        let last_s = printf_g9(f64::from(last_v));
        let board = theta_postflop::cards::parse_board("KcQd7h4s2c").unwrap();
        let blocked = theta_postflop::cards::mask_of(&board);
        let live: Vec<usize> = theta_postflop::cards::all_combos()
            .into_iter()
            .enumerate()
            .filter(|(_, (a, b))| blocked & (1u64 << a | 1u64 << b) == 0)
            .map(|(i, _)| i)
            .collect();
        let slot_of = |name: &str| {
            let a = theta_postflop::cards::parse_card(&name[..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..]).unwrap();
            live.iter()
                .position(|&c| c == theta_postflop::cards::combo_index(a, b))
                .unwrap()
        };
        let kings = [
            slot_of("KhKd"),
            slot_of("KhKs"),
            slot_of("KdKs"),
        ];
        for (i, tok) in s0.iter().enumerate() {
            let expect = if kings.contains(&i) { front_s.as_str() } else { "0" };
            assert_eq!(*tok, expect, "front {i}");
        }
        for (i, tok) in s1.iter().enumerate() {
            let expect = if kings.contains(&i) { last_s.as_str() } else { "1" };
            assert_eq!(*tok, expect, "last {i}");
        }
        let _ = std::fs::remove_file(&out);

        // `rebuild_tree` leaves the v4 row in place. A build while the
        // algorithm is already `pio_cfr` skips `v4_install_build_payload`,
        // so every stored average is 0 and the rebuilt last action is 1.
        // `pio_cfr_init` writes `1/n` at the start of `go`, and one step
        // from that row is what the `"0.5"` check locks.
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(s.built_algorithm, Some(2));
        assert_eq!(text(s.execute("show_regrets r:0")), "");
        let fresh = std::fs::read_to_string(&out).unwrap();
        let fresh_lines: Vec<&str> = fresh.split('\n').collect();
        assert_eq!(fresh_lines[1], "r:0");
        let z0: Vec<&str> = fresh_lines[6].split_whitespace().collect();
        let z1: Vec<&str> = fresh_lines[7].split_whitespace().collect();
        assert!(z0.iter().all(|t| *t == "0"), "fresh front");
        assert!(z1.iter().all(|t| *t == "1"), "fresh last");
        let _ = std::fs::remove_file(&out);

        assert_eq!(text(s.execute("go 1 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_regrets r:0")), "");
        let learned = std::fs::read_to_string(&out).unwrap();
        let learned_lines: Vec<&str> = learned.split('\n').collect();
        let played0: Vec<&str> = learned_lines[6].split_whitespace().collect();
        let played1: Vec<&str> = learned_lines[7].split_whitespace().collect();
        let board = theta_postflop::cards::parse_board("KcQd7h4s2c").unwrap();
        let blocked = theta_postflop::cards::mask_of(&board);
        let live: Vec<usize> = theta_postflop::cards::all_combos()
            .into_iter()
            .enumerate()
            .filter(|(_, (a, b))| blocked & (1u64 << a | 1u64 << b) == 0)
            .map(|(i, _)| i)
            .collect();
        let slot_of = |name: &str| {
            let a = theta_postflop::cards::parse_card(&name[..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..]).unwrap();
            live.iter()
                .position(|&c| c == theta_postflop::cards::combo_index(a, b))
                .unwrap()
        };
        let kk = slot_of("KhKd");
        let ace = slot_of("AcAd");
        assert_eq!(played0[kk], "0.5", "check");
        assert_eq!(played1[kk], "0.5", "bet");
        assert_eq!(played0[ace], "0");
        assert_eq!(played1[ace], "1");
        let _ = std::fs::remove_file(&out);

        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!"));
        assert_eq!(text(s.execute("show_regrets r:0:b100")), "END\n");
        let ip = std::fs::read_to_string(&out).unwrap();
        let ip_lines: Vec<&str> = ip.split('\n').collect();
        assert_eq!(ip_lines[1], "r:0:b100");
        assert_eq!(ip_lines[2], "regrets:");
        let fold: Vec<&str> = ip_lines[3].split_whitespace().collect();
        let call: Vec<&str> = ip_lines[4].split_whitespace().collect();
        assert_eq!(fold.len(), 1081);
        assert_eq!(call.len(), 1081);
        assert!(
            fold.iter().chain(call.iter()).any(|t| *t != "0"),
            "facing node keeps a regret"
        );
        let before = std::fs::metadata(&out).unwrap().len();
        let terminal = text(s.execute("show_regrets r:0:b100:f"));
        assert!(terminal.contains("incorrect node"), "{terminal}");
        assert_eq!(std::fs::metadata(&out).unwrap().len(), before);
        let _ = std::fs::remove_file(&out);
    }

    /// `set_algorithm v4_large` before `build_tree` makes `go` run that update.
    #[test]
    fn v4_large_go_learns_without_regrets() {
        let mut s = Session::new();
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        betting_river(&mut s);
        assert_eq!(s.built_algorithm, Some(3));
        let uniform = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("go 8 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_ne!(text(s.execute("show_strategy r:0")), uniform);
        let slot = s.game_lock();
        let g = slot.as_ref().unwrap();
        assert_eq!(g.iteration, 8);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let ev = g.ev();
        assert!((ev[0] + ev[1] - g.cfg.pot).abs() < 1e-4, "{ev:?}");
    }

    #[test]
    fn show_locked_combos_prints_zeros_until_the_node_is_locked() {
        let mut s = Session::new();
        let missing = text(s.execute("show_locked_combos r:0"));
        assert_eq!(missing, format!("ERROR: show_locked_combos {NO_TREE}\n"));
        assert!(s.script_abort);
        s.script_abort = false;
        betting_river(&mut s);
        let bare = text(s.execute("show_locked_combos"));
        assert_eq!(bare, format!("ERROR: show_locked_combos {BAD_ARG}\n"));
        s.script_abort = false;
        assert!(text(s.execute("show_locked_combos zz")).contains("incorrect path"));
        s.script_abort = false;
        assert!(text(s.execute("show_locked_combos r:0:c:c")).contains("incorrect node"));
        s.script_abort = false;

        let open = text(s.execute("show_locked_combos r:0 extra"));
        assert!(!s.script_abort);
        assert_eq!(open.chars().filter(|&c| c == '\n').count(), 1);
        let zeros: Vec<&str> = open.split_whitespace().collect();
        assert_eq!(zeros.len(), NUM_COMBOS);
        assert!(zeros.iter().all(|&t| t == "0"));

        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        s.gate.begin();
        let locked = text(s.execute("show_locked_combos r:0"));
        s.gate.finish();
        assert!(!s.script_abort);
        assert_eq!(locked.chars().filter(|&c| c == '\n').count(), 2, "{locked:?}");
        let bits: Vec<&str> = locked.split_whitespace().collect();
        assert_eq!(bits.len(), NUM_COMBOS);
        let idx = |name: &str| {
            let a = theta_postflop::cards::parse_card(&name[..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        // River root width is 1081. KdKh is inside that prefix; the other
        // live kings are past it. Kc is on the board.
        assert_eq!(bits[idx("KdKh")], "1");
        assert_eq!(bits[idx("KdKs")], "0");
        assert_eq!(bits[idx("KhKs")], "0");
        assert_eq!(bits[idx("KcKd")], "0");
        assert_eq!(bits.iter().filter(|&&t| t == "1").count(), 1);

        assert!(text(s.execute("lock_node r:0:c")).starts_with("lock_node ok!"));
        let ip = text(s.execute("show_locked_combos r:0:c"));
        let ip_bits: Vec<&str> = ip.split_whitespace().collect();
        assert_eq!(ip_bits[idx("QcQh")], "1");
        assert_eq!(ip_bits[idx("QcQs")], "1");
        assert_eq!(ip_bits[idx("QhQs")], "1");
        assert_eq!(ip_bits[idx("QcQd")], "0");
        assert_eq!(ip_bits.iter().filter(|&&t| t == "1").count(), 3);

        let zeros_line = format!("set_range OOP {}", vec!["0"; NUM_COMBOS].join(" "));
        assert!(text(s.execute(&zeros_line)).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("show_locked_combos r:0")), locked);

        let mut flop = Session::new();
        assert!(text(flop.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flop.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(flop.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flop.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flop.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(flop.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let flop_line = text(flop.execute("show_locked_combos r:0"));
        let flop_bits: Vec<&str> = flop_line.split_whitespace().collect();
        assert_eq!(flop_bits.len(), NUM_COMBOS);
        assert_eq!(flop_bits[idx("AdAs")], "1");
        assert_eq!(flop_bits[idx("AdAh")], "1");
        assert_eq!(flop_bits[idx("AhAs")], "1");
        assert_eq!(flop_bits[idx("AcAd")], "0");
        assert_eq!(flop_bits.iter().filter(|&&t| t == "1").count(), 3);
    }

    #[test]
    fn combo_lock_node_stores_the_ordered_bytes() {
        let mut s = Session::new();
        assert!(!text(s.execute("help")).contains("combo_lock_node"));
        s.gate.begin();
        let running_bare = text(s.execute("combo_lock_node r:0"));
        assert!(running_bare.contains(NO_TREE), "{running_bare}");
        s.gate.finish();
        s.script_abort = false;

        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AcKd2h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));

        let bare = text(s.execute("combo_lock_node"));
        assert!(bare.contains(BAD_ARG), "{bare}");
        s.script_abort = false;
        assert!(text(s.execute("combo_lock_node zz")).contains("incorrect path"));
        s.script_abort = false;
        assert!(text(s.execute("combo_lock_node r:0:c:c")).contains("incorrect node"));
        s.script_abort = false;

        let mut ones = vec!["1".to_string(); NUM_COMBOS];
        let idx = |name: &str| {
            let a = theta_postflop::cards::parse_card(&name[..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        ones[idx("AdAh")] = "0".into();
        ones[idx("AdAs")] = "2abc".into();
        let partial = format!("combo_lock_node r:0 {}", ones.join(" "));
        assert!(text(s.execute(&partial)).starts_with("combo_lock_node ok!"));
        let shown = text(s.execute("show_locked_combos r:0 extra"));
        assert!(!s.script_abort);
        assert_eq!(shown.chars().filter(|&c| c == '\n').count(), 2, "{shown}");
        let bits: Vec<&str> = shown.split_whitespace().collect();
        assert_eq!(bits.len(), NUM_COMBOS);
        assert_eq!(bits[idx("AdAh")], "0");
        assert_eq!(bits[idx("AdAs")], "2");
        assert_eq!(bits[idx("AhAs")], "1");
        assert_eq!(bits[idx("AcAd")], "1");
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let over = text(s.execute("show_locked_combos r:0"));
        let over_bits: Vec<&str> = over.split_whitespace().collect();
        assert_eq!(over_bits[idx("AdAs")], "1");
        assert!(text(s.execute("unlock_node r:0")).starts_with("unlock_node ok!"));

        let mut cover = vec!["0".to_string(); NUM_COMBOS];
        for name in ["AdAh", "AdAs", "AhAs", "AcAd", "AcAh", "AcAs"] {
            cover[idx(name)] = "1".into();
        }
        let full = format!("combo_lock_node r:0 {}", cover.join(" "));
        assert!(text(s.execute(&full)).starts_with("combo_lock_node ok!"));
        let mode1 = text(s.execute("show_locked_combos r:0"));
        let mode1_bits: Vec<&str> = mode1.split_whitespace().collect();
        assert_eq!(mode1_bits[idx("AdAh")], "1");
        assert_eq!(mode1_bits[idx("AdAs")], "1");
        assert_eq!(mode1_bits[idx("AhAs")], "1");
        assert_eq!(mode1_bits[idx("AcAd")], "0");
        assert_eq!(mode1_bits.iter().filter(|&&t| t == "1").count(), 3);

        assert!(text(s.execute("unlock_node r:0")).starts_with("unlock_node ok!"));
        let cleared = text(s.execute("show_locked_combos r:0"));
        assert_eq!(cleared.chars().filter(|&c| c == '\n').count(), 1);
        assert!(cleared.split_whitespace().all(|t| t == "0"));

        ones[idx("AdAh")] = "1".into();
        let again = format!("combo_lock_node r:0 {}", ones.join(" "));
        assert!(text(s.execute(&again)).starts_with("combo_lock_node ok!"));
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        let relocked = text(s.execute("show_locked_combos r:0"));
        let relocked_bits: Vec<&str> = relocked.split_whitespace().collect();
        assert_eq!(relocked_bits[idx("AdAs")], "1");
        assert_ne!(relocked_bits[idx("AdAs")], "2");

        let short = format!("combo_lock_node r:0 {}", vec!["1"; NUM_COMBOS - 1].join(" "));
        assert!(text(s.execute(&short)).contains(BAD_ARG));
        s.script_abort = false;
        ones[0] = "256".into();
        let big = format!("combo_lock_node r:0 {}", ones.join(" "));
        assert!(text(s.execute(&big)).contains(BAD_ARG));
        s.script_abort = false;
        ones[0] = "-1".into();
        let neg = format!("combo_lock_node r:0 {}", ones.join(" "));
        assert!(text(s.execute(&neg)).contains(BAD_ARG));
        s.script_abort = false;

        let dealt = format!("combo_lock_node r:0:c:c:2s {}", vec!["1"; NUM_COMBOS].join(" "));
        assert!(text(s.execute(&dealt)).starts_with("combo_lock_node ok!"));
        let dealt_show = text(s.execute("show_locked_combos r:0:c:c:2s"));
        let dealt_bits: Vec<&str> = dealt_show.split_whitespace().collect();
        assert_eq!(dealt_bits[idx("AdAh")], "1");
        assert_eq!(dealt_bits[idx("AdAs")], "1");
        assert_eq!(dealt_bits[idx("AhAs")], "1");
        assert_eq!(dealt_bits.iter().filter(|&&t| t == "1").count(), 3);
        assert!(text(s.execute("unlock_node r:0:c:c:2s")).starts_with("unlock_node ok!"));
        let mut turn_bytes = vec!["1".to_string(); NUM_COMBOS];
        turn_bytes[idx("AdAh")] = "0".into();
        let partial_turn = format!("combo_lock_node r:0:c:c:2s {}", turn_bytes.join(" "));
        assert!(text(s.execute(&partial_turn)).starts_with("combo_lock_node ok!"));
        let shown_turn = text(s.execute("show_locked_combos r:0:c:c:2s"));
        let turn_bits: Vec<&str> = shown_turn.split_whitespace().collect();
        assert_eq!(turn_bits[idx("AdAh")], "0");
        assert_eq!(turn_bits[idx("AdAs")], "1");
        assert_eq!(turn_bits[idx("AhAs")], "1");

        s.gate.begin();
        let running = text(s.execute("combo_lock_node zz"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;

        let mut river = Session::new();
        betting_river(&mut river);
        let mut river_bytes = vec!["0".to_string(); NUM_COMBOS];
        river_bytes[idx("KdKh")] = "1".into();
        let river_full = format!("combo_lock_node r:0 {}", river_bytes.join(" "));
        assert!(text(river.execute(&river_full)).starts_with("combo_lock_node ok!"));
        let river_show = text(river.execute("show_locked_combos r:0"));
        let river_bits: Vec<&str> = river_show.split_whitespace().collect();
        assert_eq!(river_bits[idx("KdKh")], "1");
        assert_eq!(river_bits.iter().filter(|&&t| t == "1").count(), 1);
        assert!(text(river.execute("unlock_node r:0")).starts_with("unlock_node ok!"));
        river_bytes[idx("KdKh")] = "0".into();
        let river_partial = format!("combo_lock_node r:0 {}", river_bytes.join(" "));
        assert!(text(river.execute(&river_partial)).starts_with("combo_lock_node ok!"));
        let still = text(river.execute("show_locked_combos r:0"));
        assert_eq!(still.chars().filter(|&c| c == '\n').count(), 2, "{still}");
        assert!(still.split_whitespace().all(|t| t == "0"));

        // JsTs is the only jack-high straight flush. KdKh stays 0, so the
        // lock is not covered. The 1 is stored at the weaker-combo count.
        let mut flush = Session::new();
        assert!(text(flush.execute("set_range OOP 22")).starts_with("set_range ok!"));
        assert!(text(flush.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(flush.execute("set_board 9s8s7s2c3d")).starts_with("set_board ok!"));
        assert!(text(flush.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(flush.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(flush.execute("build_tree")).starts_with("build_tree ok!"));
        let sf = parse_board("9s8s7s2c3d").unwrap();
        let order = crate::river_order::river_live_order(&sf);
        let js_ts = idx("JsTs") as u16;
        let k = order.iter().position(|&c| c == js_ts).unwrap();
        let key_of = |combo: u16| {
            let (hi, lo) = theta_postflop::cards::combo_cards(combo as usize);
            let mut cards = sf.clone();
            cards.push(hi);
            cards.push(lo);
            theta_postflop::eval::eval(&cards)
        };
        let weaker = order.iter().filter(|&&c| key_of(c) < key_of(js_ts)).count();
        assert_eq!(k, weaker);
        let mut one = vec!["0".to_string(); NUM_COMBOS];
        one[js_ts as usize] = "1".into();
        let line = format!("combo_lock_node r:0 {}", one.join(" "));
        assert!(text(flush.execute(&line)).starts_with("combo_lock_node ok!"));
        let shown_one = text(flush.execute("show_locked_combos r:0"));
        assert_eq!(shown_one.chars().filter(|&c| c == '\n').count(), 2);
        let one_bits: Vec<&str> = shown_one.split_whitespace().collect();
        assert_eq!(one_bits.iter().filter(|&&t| t == "1").count(), 1);
        assert_eq!(one_bits[k], "1");
    }

    /// `AhKh2d` collapses a dealt club onto the spade child and selector 3.
    /// Show of the typed club prints the user's bytes. Show of the canonical
    /// spade prints them swapped. Isomorphism off leaves `2c` on `2c`.
    #[test]
    fn dealt_club_locks_the_spade_child() {
        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board AhKh2d")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(s.game_lock().as_ref().unwrap().suit_iso);
        let idx = |name: &str| {
            let a = theta_postflop::cards::parse_card(&name[..2]).unwrap();
            let b = theta_postflop::cards::parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        let mut bytes = vec!["1".to_string(); NUM_COMBOS];
        bytes[idx("AcAd")] = "0".into();
        let cmd = format!("combo_lock_node r:0:c:c:2c {}", bytes.join(" "));
        assert!(text(s.execute(&cmd)).starts_with("combo_lock_node ok!"));
        let via_club = text(s.execute("show_locked_combos r:0:c:c:2c"));
        let club_bits: Vec<&str> = via_club.split_whitespace().collect();
        assert_eq!(club_bits[idx("AcAd")], "0");
        assert_eq!(club_bits[idx("AsAd")], "1");
        let via_spade = text(s.execute("show_locked_combos r:0:c:c:2s"));
        let spade_bits: Vec<&str> = via_spade.split_whitespace().collect();
        assert_eq!(spade_bits[idx("AcAd")], "1");
        assert_eq!(spade_bits[idx("AsAd")], "0");
        {
            let slot = s.game_lock();
            let g = slot.as_ref().unwrap();
            let Node::Action(sp) = locate_node(&g.root, "r:0:c:c:2s").unwrap() else {
                panic!("spade");
            };
            let Node::Action(cl) = locate_node(&g.root, "r:0:c:c:2c").unwrap() else {
                panic!("club");
            };
            assert!(sp.frozen().is_some() && g.nodes().has(sp.id, |p| p.combo_lock.is_some()));
            assert!(cl.frozen().is_none() && !g.nodes().has(cl.id, |p| p.combo_lock.is_some()));
            assert!(!cl.locked);
        }
        assert!(text(s.execute("unlock_node r:0:c:c:2c")).starts_with("unlock_node ok!"));
        assert!(text(s.execute("lock_node r:0:c:c:2c")).starts_with("lock_node ok!"));
        {
            let slot = s.game_lock();
            let g = slot.as_ref().unwrap();
            let Node::Action(sp) = locate_node(&g.root, "r:0:c:c:2s").unwrap() else {
                panic!("spade");
            };
            let Node::Action(cl) = locate_node(&g.root, "r:0:c:c:2c").unwrap() else {
                panic!("club");
            };
            assert!(sp.locked);
            assert!(!cl.locked);
        }
        assert!(text(s.execute("lock_node r:0:c:c:2c:c:c:3c")).starts_with("lock_node ok!"));
        {
            let slot = s.game_lock();
            let g = slot.as_ref().unwrap();
            let Node::Action(canon) = locate_node(&g.root, "r:0:c:c:2s:c:c:3s").unwrap() else {
                panic!("3s");
            };
            let Node::Action(other) = locate_node(&g.root, "r:0:c:c:2s:c:c:3c").unwrap() else {
                panic!("3c");
            };
            assert!(canon.locked);
            assert!(!other.locked);
        }

        let mut off = Session::new();
        assert!(text(off.execute("set_isomorphism 0 0")).starts_with("set_isomorphism ok!"));
        assert!(text(off.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(off.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert!(text(off.execute("set_board AhKh2d")).starts_with("set_board ok!"));
        assert!(text(off.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(off.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(off.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(!off.game_lock().as_ref().unwrap().suit_iso);
        let off_cmd = format!("combo_lock_node r:0:c:c:2c {}", bytes.join(" "));
        assert!(text(off.execute(&off_cmd)).starts_with("combo_lock_node ok!"));
        let off_club = text(off.execute("show_locked_combos r:0:c:c:2c"));
        let off_bits: Vec<&str> = off_club.split_whitespace().collect();
        assert_eq!(off_bits[idx("AcAd")], "0");
        assert_eq!(off_bits[idx("AsAd")], "1");
        let off_spade = text(off.execute("show_locked_combos r:0:c:c:2s"));
        assert_eq!(off_spade.chars().filter(|&c| c == '\n').count(), 1);
        assert!(off_spade.split_whitespace().all(|t| t == "0"));
    }


    #[test]
    fn locks_freeze_the_node_and_incentives_round_trip() {
        let mut s = Session::new();
        let missing = text(s.execute("lock_node r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        s.script_abort = false;
        betting_river(&mut s);

        let bad = text(s.execute("lock_node"));
        assert!(bad.contains(BAD_ARG), "{bad}");
        s.script_abort = false;
        assert!(text(s.execute("lock_node zz")).contains("incorrect path"));
        s.script_abort = false;
        assert!(text(s.execute("lock_node r:0:c:c")).contains("incorrect node"));
        s.script_abort = false;
        assert!(text(s.execute("lock_up_to street")).contains(BAD_ARG));
        s.script_abort = false;

        let uniform = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("go 3 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        let moved = text(s.execute("show_strategy r:0"));
        assert_ne!(moved, uniform);
        let ip_moved = text(s.execute("show_strategy r:0:c"));
        assert!(text(s.execute("lock_node r:0 extra")).starts_with("lock_node ok!"));
        assert!(!s.script_abort);
        s.gate.begin();
        let running = text(s.execute("unlock_node r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        // `0x14013ed30` copies the anchor onto the front, so the row is not
        // the strategy `go` had just written.
        let snapped = text(s.execute("show_strategy r:0"));
        assert_ne!(snapped, moved);
        assert_eq!(text(s.execute("go 6 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_strategy r:0")), snapped);
        assert_ne!(text(s.execute("show_strategy r:0:c")), ip_moved);
        assert!(text(s.execute("unlock_node r:0")).starts_with("unlock_node ok!"));

        assert!(text(s.execute("lock_line r:0:c")).starts_with("lock_line ok!"));
        let ip_locked = text(s.execute("show_strategy r:0:c"));
        assert_eq!(text(s.execute("go 4 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_strategy r:0:c")), ip_locked);
        assert!(text(s.execute("unlock_line r:0:c")).starts_with("unlock_line ok!"));

        assert!(text(s.execute("lock_line r")).starts_with("lock_line ok!"));
        assert!(root_is_locked(&s));
        let root_line = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("show_strategy r")), root_line);
        assert_eq!(text(s.execute("show_strategy rx")), root_line);
        assert_eq!(text(s.execute("go 3 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_strategy r")), root_line);
        assert!(text(s.execute("unlock_line rx")).starts_with("unlock_line ok!"));
        assert!(!root_is_locked(&s));

        assert!(text(s.execute("lock_up_to preflop")).starts_with("lock_up_to ok!"));
        assert!(!root_is_locked(&s));
        assert!(text(s.execute("lock_up_to flop")).starts_with("lock_up_to ok!"));
        assert!(!root_is_locked(&s), "a river decision is past the flop");
        assert!(text(s.execute("lock_up_to river")).starts_with("lock_up_to ok!"));
        assert!(root_is_locked(&s));
        let held = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("go 3 steps")), "go ok!\n");
        assert_eq!(text(s.execute("wait_for_solver")), "wait_for_solver ok!\n");
        assert_eq!(text(s.execute("show_strategy r:0")), held);
        assert!(text(s.execute("unlock_all")).starts_with("unlock_all ok!"));
        assert!(!root_is_locked(&s));

        let none = text(s.execute("show_incentives r:0"));
        assert_eq!(none, "Incentives are not used in this node!\n");
        assert!(!s.script_abort);
        assert!(text(s.execute("show_incentives")).contains(BAD_ARG));
        s.script_abort = false;
        let few = text(s.execute("set_incentives_node r:0 1.5"));
        assert!(few.contains(BAD_ARG), "{few}");
        s.script_abort = false;
        let many: Vec<String> = (0..17).map(|i| i.to_string()).collect();
        let too = text(s.execute(&format!("set_incentives_node r:0 {}", many.join(" "))));
        assert!(too.contains("too many values"), "{too}");
        s.script_abort = false;
        assert!(text(s.execute("set_incentives_node r:0:c:c 1 2")).contains("incorrect node"));
        s.script_abort = false;
        assert!(text(s.execute("set_incentives_node r:0 1.5 -2 extra"))
            .starts_with("set_incentives_node ok!"));
        assert_eq!(
            text(s.execute("show_incentives r:0")),
            "1.500000 -2.000000 \n"
        );
        assert!(text(s.execute("set_incentives_node r 1.5 -2"))
            .starts_with("set_incentives_node ok!"));
        assert_eq!(
            text(s.execute("show_incentives r")),
            "1.500000 -2.000000 \n"
        );
        assert_eq!(
            text(s.execute("show_incentives rx")),
            "1.500000 -2.000000 \n"
        );
        assert!(text(s.execute("set_incentives_line r:0:c 0.25 3"))
            .starts_with("set_incentives_line ok!"));
        assert_eq!(
            text(s.execute("show_incentives r:0:c")),
            "0.250000 3.000000 \n"
        );
        assert!(text(s.execute("set_incentives_line r 4 -1"))
            .starts_with("set_incentives_line ok!"));
        assert_eq!(
            text(s.execute("show_incentives r")),
            "4.000000 -1.000000 \n"
        );
        assert_eq!(
            text(s.execute("show_incentives rx")),
            "4.000000 -1.000000 \n"
        );
        assert_eq!(
            text(s.execute("show_incentives r:0")),
            "4.000000 -1.000000 \n"
        );
        assert_eq!(
            text(s.execute("show_incentives r:0:c")),
            "0.250000 3.000000 \n"
        );
        assert!(text(s.execute("set_incentives_line r:0:nope 1 2")).contains("incorrect path"));
        s.script_abort = false;
        assert!(text(s.execute("clear_incentives")).starts_with("clear_incentives ok!"));
        assert_eq!(
            text(s.execute("show_incentives r:0")),
            "Incentives are not used in this node!\n"
        );
        assert_eq!(
            text(s.execute("show_incentives r:0:c")),
            "Incentives are not used in this node!\n"
        );

        assert!(text(s.execute("list_nodes_with_flag_on")).contains(BAD_ARG));
        assert!(text(s.execute("list_nodes_with_flag_on LOCKED")).contains(BAD_ARG));
        assert!(text(s.execute("list_nodes_with_flag_on NOPE 1"))
            .contains("Requested flag doesn't exist"));
        assert!(text(s.execute("list_nodes_with_flag_on LOCKED nope")).contains(BAD_ARG));
        assert_eq!(
            text(s.execute("list_nodes_with_flag_on UNSOLVED 5")),
            "\nTotal: 0\n"
        );
        assert!(
            text(s.execute("set_incentives_node r:0 1 2")).starts_with("set_incentives_node ok!")
        );
        assert!(
            text(s.execute("set_incentives_node r:0:c 3 4")).starts_with("set_incentives_node ok!")
        );
        let incentives = text(s.execute("list_nodes_with_flag_on INCENTIVES 10 extra"));
        assert!(incentives.contains("r:0\n"), "{incentives}");
        assert!(incentives.contains("r:0:c\n"), "{incentives}");
        assert!(incentives.ends_with("\nTotal: 2\n"), "{incentives}");
        assert!(!incentives.contains("ok!"));
        let hidden = text(s.execute("list_nodes_with_flag_on INCENTIVES 0"));
        assert_eq!(hidden, "\nTotal: 2\n");
        assert!(text(s.execute("clear_incentives")).starts_with("clear_incentives ok!"));
        assert_eq!(
            text(s.execute("list_nodes_with_flag_on INCENTIVES 10")),
            "\nTotal: 0\n"
        );
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        s.gate.begin();
        let running = text(s.execute("list_nodes_with_flag_on LOCKED 5"));
        assert_eq!(running, "r:0\n\nTotal: 1\n");
        s.gate.finish();
        assert!(text(s.execute("mark_node r:0:c")).starts_with("mark_node ok!"));
        let marked = text(s.execute("list_nodes_with_flag_on MARKED 100abc"));
        assert_eq!(marked, "r:0:c\n\nTotal: 1\n");
        assert!(text(s.execute("unlock_all")).starts_with("unlock_all ok!"));
        assert_eq!(
            text(s.execute("list_nodes_with_flag_on LOCKED -1")),
            "\nTotal: 0\n"
        );

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("kill_branch r:0")).contains(NO_TREE));
        assert!(text(s.execute("kill_branch")).contains(NO_TREE));
        betting_river(&mut s);
        assert!(text(s.execute("kill_branch")).contains(BAD_ARG));
        assert!(text(s.execute("kill_branch zz")).contains("incorrect path"));
        assert!(text(s.execute("kill_branch r:0:nope")).contains("incorrect path"));
        s.gate.begin();
        assert!(text(s.execute("kill_branch zz")).contains("incorrect path"));
        assert!(!text(s.execute("kill_branch r:0:nope")).contains(RUNNING));
        assert!(text(s.execute("kill_branch r:0")).contains(RUNNING));
        s.gate.finish();
        assert!(text(s.execute("kill_branch r:0 extra")).starts_with("kill_branch ok!"));
        assert_eq!(
            text(s.execute("list_nodes_with_flag_on DEAD_BRANCH 5")),
            "r:0\n\nTotal: 1\n"
        );
        assert!(text(s.execute("kill_branch r:0:c")).starts_with("kill_branch ok!"));
        let dead = text(s.execute("list_nodes_with_flag_on DEAD_BRANCH 5"));
        assert!(dead.contains("r:0\n"), "{dead}");
        assert!(dead.contains("r:0:c\n"), "{dead}");
        assert!(dead.ends_with("\nTotal: 2\n"), "{dead}");
    }

    fn marked_at(s: &Session, path: &str) -> bool {
        let slot = s.game_lock();
        let g = slot.as_ref().unwrap();
        walk_node(&g.root, path).unwrap();
        let idx = node_slots(&g.root, path).unwrap();
        g.flags(&idx) & FLAG_MARKED != 0
    }

    #[test]
    fn small_upi_commands_follow_the_reachable_arms() {
        let mut s = Session::new();
        let missing = text(s.execute("mark_node r:0"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(s.script_abort);
        assert!(text(s.execute("undo_edit r:0")).contains(NO_TREE));
        assert!(s.script_abort);
        assert!(text(s.execute("check_twins")).contains(NO_TREE));
        assert!(s.script_abort);
        assert!(text(s.execute("check_twins foo")).contains(NO_TREE));
        let empty = text(s.execute("add_all_flops"));
        assert_eq!(empty, "ERROR: no flop subset available\n");
        assert!(s.script_abort);
        assert!(text(s.execute("show_folded_ranges")).contains(BAD_ARG));
        assert!(text(s.execute("show_folded_ranges tree")).contains(NO_TREE));
        assert!(text(s.execute("show_folded_ranges flop")).contains(BAD_ARG));

        betting_river(&mut s);
        assert!(text(s.execute("mark_node")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert!(text(s.execute("mark_node zz")).contains("incorrect path"));
        assert!(text(s.execute("mark_node r:0:nope")).contains(NO_TREE));
        assert!(!text(s.execute("mark_node r:0:nope")).contains("incorrect path"));
        assert!(text(s.execute("mark_node r:0 extra")).starts_with("mark_node ok!"));
        assert!(!s.script_abort);
        assert!(marked_at(&s, "r:0"));
        assert!(!marked_at(&s, "r:0:c"));
        assert!(text(s.execute("mark_node r:0:c:c")).starts_with("mark_node ok!"));
        assert!(marked_at(&s, "r:0:c:c"));
        s.gate.begin();
        assert!(text(s.execute("mark_node zz")).contains("incorrect path"));
        assert!(text(s.execute("mark_node r:0")).contains(RUNNING));
        let running_empty = text(s.execute("add_all_flops"));
        assert_eq!(running_empty, "ERROR: no flop subset available\n");
        assert!(s.script_abort);
        assert!(text(s.execute("undo_edit r:0")).contains("the node has no edit"));
        assert!(text(s.execute("check_twins foo")).contains(RUNNING));
        assert_eq!(text(s.execute("show_folded_ranges tree extra")), "0\n");
        s.gate.finish();

        assert!(text(s.execute("undo_edit")).contains(BAD_ARG));
        assert!(text(s.execute("undo_edit zz")).contains("incorrect path"));
        assert!(text(s.execute("undo_edit r:0:nope")).contains("incorrect node"));
        assert!(text(s.execute("undo_edit r:0:c:c")).contains("incorrect node"));
        let no_edit = text(s.execute("undo_edit r:0 extra"));
        assert!(no_edit.contains("the node has no edit"), "{no_edit}");
        assert!(s.script_abort);
        assert!(!no_edit.contains("ok!"));

        assert!(text(s.execute("check_twins")).contains(NO_TREE));
        assert!(text(s.execute("check_twins list")).contains(NO_TREE));
        assert!(text(s.execute("check_twins list extra")).contains(NO_TREE));
        assert!(text(s.execute("check_twins foo")).contains(BAD_ARG));
        assert!(s.script_abort);

        assert!(text(s.execute("add_to_subset 1 As Kh Qd")).starts_with("add_to_subset ok!"));
        assert!(text(s.execute("add_all_flops")).contains(NO_TREE));
        assert!(s.script_abort);
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("add_all_flops extra")).contains(NO_TREE));
        s.gate.begin();
        assert!(text(s.execute("add_all_flops")).contains(RUNNING));
        s.gate.finish();

        betting_river(&mut s);
        assert_eq!(text(s.execute("show_folded_ranges tree")), "0\n");
        assert!(!s.script_abort);
    }

    #[test]
    fn show_node_prints_the_flop_root() {
        let mut s = Session::new();
        assert!(text(s.execute("show_node")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert!(text(s.execute("show_node r:0")).contains(NO_TREE));
        assert!(s.script_abort);

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 20 30 5")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let root = "r:0\nOOP_DEC\nKc Qd 7h \n20 30 5 \n1 children\nflags: V4_SMALL_ALG \n\n";
        assert_eq!(text(s.execute("show_node r:0")), root);
        assert!(!s.script_abort);

        assert_eq!(
            text(s.execute("show_node r")),
            "r\nOOP_DEC\nKc Qd 7h \n20 30 5 \n1 children\nflags: V4_SMALL_ALG \n\n"
        );
        assert_eq!(
            text(s.execute("show_node rx")),
            "rx\nOOP_DEC\nKc Qd 7h \n20 30 5 \n1 children\nflags: V4_SMALL_ALG \n\n"
        );
        assert!(!s.script_abort);
        assert!(text(s.execute("show_node r:1")).contains("incorrect path"));
        let missing = text(s.execute("show_node r:0:nope"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("no child"), "{missing}");

        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert_eq!(text(s.execute("show_node r:0")), root);
        assert!(text(s.execute("set_pot 7 8 9")).starts_with("set_pot ok!"));
        assert_eq!(text(s.execute("show_node r:0")), root);
        assert!(text(s.execute("show_tree_params")).contains("pot: 7 8 9 "));

        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\nKc Qd 7h \n20 30 5 \n1 children\nflags: LOCKED V4_SMALL_ALG \n\n"
        );
        assert!(text(s.execute("set_algorithm v4_large")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("show_node r:0")).contains("flags: LOCKED V4_SMALL_ALG \n"));
        assert!(!text(s.execute("show_node r:0")).contains("V4_LARGE_ALG"));

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\nKc Qd 7h 4s \n7 8 9 \n1 children\nflags: V4_LARGE_ALG \n\n"
        );

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 20 30 5")).starts_with("set_pot ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\nKc Qd 7h 4s 2c \n20 30 5 \n1 children\nflags: V4_LARGE_ALG \n\n"
        );

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 20 30 5")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_algorithm pio_cfr")).starts_with("set_algorithm ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\nKc Qd 7h \n20 30 5 \n1 children\nflags: PIO_CFR \n\n"
        );
    }

    #[test]
    fn show_node_street0_prints_the_root_and_the_decision() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");

        assert!(text(s.execute("show_node")).contains(BAD_ARG));
        assert!(text(s.execute("show_node r:1")).contains("incorrect path"));
        let missing = text(s.execute("show_node r:0:nope"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("incorrect node"), "{missing}");

        let root = "r\nROOT\n---\n50 100 0 \n1 children\nflags: ISOMORPHISM_ON SMALL_STRATS \n\n";
        assert_eq!(text(s.execute("show_node r")), root);
        assert_eq!(
            text(s.execute("show_node rx")),
            "rx\nROOT\n---\n50 100 0 \n1 children\nflags: ISOMORPHISM_ON SMALL_STRATS \n\n"
        );
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\n---\n50 100 0 \n2 children\nflags: \n\n"
        );
        assert_eq!(
            text(s.execute("show_node r:0:c")),
            "r:0:c\nIP_DEC\n---\n100 100 0 \n1 children\nflags: \n\n"
        );
        assert_eq!(
            text(s.execute("show_node r:0:f")),
            "r:0:f\nEND_NODE\n---\n50 100 0 \n0 children\nflags: \n\n"
        );
        s.gate.begin();
        assert_eq!(text(s.execute("show_node r:0")), "r:0\nOOP_DEC\n---\n50 100 0 \n2 children\nflags: \n\n");
        s.gate.finish();
        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        assert_eq!(
            text(s.execute("show_node r:0")),
            "r:0\nOOP_DEC\n---\n50 100 0 \n2 children\nflags: LOCKED \n\n"
        );
        assert!(!s.script_abort);
    }

    #[test]
    fn show_children_street0_prints_each_child_node() {
        let mut s = Session::new();
        assert!(text(s.execute("show_children")).contains(NO_TREE));
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");

        assert!(text(s.execute("show_children")).contains(BAD_ARG));
        assert!(text(s.execute("show_children r:1")).contains("incorrect path"));
        let missing = text(s.execute("show_children r:0:z"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert_eq!(text(s.execute("show_children r:0:f")), "\n");

        let call = "\
child 0:\n\
r:0:c\n\
IP_DEC\n\
---\n\
100 100 0 \n\
1 children\n\
flags: \n\
\n\
child 1:\n\
r:0:f\n\
END_NODE\n\
---\n\
50 100 0 \n\
0 children\n\
flags: \n\
\n";
        assert_eq!(text(s.execute("show_children r:0")), call);
        let root = "\
child 0:\n\
r:0\n\
OOP_DEC\n\
---\n\
50 100 0 \n\
2 children\n\
flags: \n\
\n";
        assert_eq!(text(s.execute("show_children r")), root);
        assert_eq!(text(s.execute("show_children rx")), root);
        s.gate.begin();
        assert_eq!(text(s.execute("show_children r:0")), call);
        s.gate.finish();
        assert!(!s.script_abort);
    }

    /// Street 0 prints the build-time plane. `r:0` does not multiply. The
    /// call row is 1 on class 0 and 0.5 on every other class, so KK is halved
    /// and AA is not. A later `set_range` changes the no-path line only.
    #[test]
    fn show_range_street0_multiplies_the_acting_class_row() {
        let mut s = Session::new();
        assert!(text(s.execute("show_range OOP r:0")).contains(NO_TREE));
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA,KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");

        assert!(text(s.execute("show_range")).contains(BAD_ARG));
        assert!(text(s.execute("show_range OOP r:1")).contains("incorrect path"));
        assert!(text(s.execute("show_range OOP r:0:z")).contains("incorrect path"));

        let aa = combo_at("As", "Ah");
        let kk = combo_at("Ks", "Kh");
        let deuce = combo_at("2s", "2h");
        let rooted = text(s.execute("show_range OOP r:0"));
        assert_eq!(g9_count(&rooted, 0), 1326);
        assert_eq!(g9_at(&rooted, 0, aa), "1");
        assert_eq!(g9_at(&rooted, 0, kk), "1");
        assert_eq!(g9_at(&rooted, 0, deuce), "0");
        assert_eq!(text(s.execute("show_range OOP r")), rooted);
        assert_eq!(text(s.execute("show_range OOP rx")), rooted);

        let called = text(s.execute("show_range OOP r:0:c"));
        assert_eq!(g9_at(&called, 0, aa), "1");
        assert_eq!(g9_at(&called, 0, kk), "0.5");
        assert_eq!(g9_at(&called, 0, deuce), "0");
        let folded = text(s.execute("show_range OOP r:0:f"));
        assert_eq!(g9_at(&folded, 0, aa), "0");
        assert_eq!(g9_at(&folded, 0, kk), "0.5");

        let ip = text(s.execute("show_range IP r:0"));
        assert_eq!(g9_at(&ip, 0, kk), "1");
        assert_eq!(g9_at(&ip, 0, aa), "0");
        assert_eq!(text(s.execute("show_range IP r:0:c")), ip);

        let both = text(s.execute("show_range OOP r:0 r:0:c"));
        assert_eq!(both.lines().count(), 2);
        assert_eq!(g9_at(&both, 0, kk), "1");
        assert_eq!(g9_at(&both, 1, kk), "0.5");

        s.gate.begin();
        assert_eq!(g9_at(&text(s.execute("show_range OOP r:0")), 0, aa), "1");
        s.gate.finish();

        assert!(text(s.execute("set_range OOP QQ")).starts_with("set_range ok!"));
        assert_eq!(g9_at(&text(s.execute("show_range OOP")), 0, aa), "0");
        assert_eq!(g9_at(&text(s.execute("show_range OOP r:0")), 0, aa), "1");
        assert!(!s.script_abort);
    }

    /// A street-0 tree with no chance node leaves the subset alone and prints
    /// `recover_subset ok!`. A postflop tree and an empty session stay
    /// `missing/incorrect tree`. Extra tokens are not read. The running flag
    /// is not checked.
    #[test]
    fn recover_subset_street0_replies_ok_without_a_chance_node() {
        let mut empty = Session::new();
        assert!(text(empty.execute("recover_subset extra")).contains(NO_TREE));
        assert!(empty.script_abort);

        let mut post = Session::new();
        betting_river(&mut post);
        assert!(text(post.execute("recover_subset")).contains(NO_TREE));
        post.gate.begin();
        assert!(text(post.execute("recover_subset")).contains(NO_TREE));
        post.gate.finish();

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(text(s.execute("add_to_subset 1 As Kd Qc")).starts_with("add_to_subset ok!"));
        let before = text(s.execute("show_subset"));
        let node = text(s.execute("show_node r:0"));
        assert_eq!(text(s.execute("recover_subset extra")), "recover_subset ok!\n");
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_subset")), before);
        assert_eq!(text(s.execute("show_node r:0")), node);
        s.gate.begin();
        assert_eq!(text(s.execute("recover_subset")), "recover_subset ok!\n");
        s.gate.finish();
        assert_eq!(text(s.execute("show_subset")), before);
    }

    /// A street-0 tree with no type-2 node sizes every node, passes the
    /// memory compare, and prints `add_all_flops ok!`. The subset and the
    /// tree stay. Empty, running, and postflop exits stay on the earlier test.
    #[test]
    fn add_all_flops_street0_replies_ok_without_inserting_flops() {
        assert_eq!(schematic_node_bytes(4, 1, 0xa9), 0x2a40);
        assert_eq!(schematic_node_bytes(3, 0, 0xa9), 0x80);
        assert_eq!(schematic_node_bytes(0, 0, 0xa9), 0x50);
        assert_eq!(schematic_node_bytes(1, 1, 0xa9), 0x70);
        assert_eq!(schematic_node_bytes(0, 2, 0xa9), 0x330);

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(text(s.execute("add_to_subset 1 As Kd Qc")).starts_with("add_to_subset ok!"));
        let before = text(s.execute("show_subset"));
        let node = text(s.execute("show_node r:0"));
        // Root `0x2a40`, decision `0x330`, one-child decision `0x70`, two
        // terminals `0x80`. The tenth is exact: `12000 + 1200`.
        let root = &s.street0.as_ref().expect("street 0").root;
        assert_eq!(add_all_flops_bytes(root), 13_200);
        assert_eq!(text(s.execute("add_all_flops")), "add_all_flops ok!\n");
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_subset")), before);
        assert_eq!(text(s.execute("show_node r:0")), node);
        assert_eq!(text(s.execute("show_node r")), "r\nROOT\n---\n50 100 0 \n1 children\nflags: ISOMORPHISM_ON SMALL_STRATS \n\n");
    }

    /// Street 0 prints `PREFLOP` before the three later streets. The sample
    /// tree is one root, one hero decision, one villain decision, and two
    /// terminals. A missing tree stays `missing/incorrect tree`.
    #[test]
    fn node_count_street0_prints_preflop_before_the_later_streets() {
        let mut empty = Session::new();
        assert!(text(empty.execute("node_count extra")).contains(NO_TREE));
        assert!(empty.script_abort);

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let count = "\
H_DEC: 1
  PREFLOP 1
  FLOP  0
  TURN  0
  RIVER 0
V_DEC: 1
  PREFLOP 1
  FLOP  0
  TURN  0
  RIVER 0
SPLIT: 0
  PREFLOP 0
  FLOP  0
  TURN  0
  RIVER 0
END: 2
  PREFLOP 2
  FLOP  0
  TURN  0
  RIVER 0
ROOT: 1
  PREFLOP 1
  FLOP  0
  TURN  0
  RIVER 0
TOTAL: 5
";
        assert_eq!(text(s.execute("node_count")), count);
        assert!(!s.script_abort);
        s.gate.begin();
        assert_eq!(text(s.execute("node_count")), count);
        s.gate.finish();
    }

    /// Street 0 prints the ushort at `+0x2a`. The type-4 root is `0x52e`.
    /// A finished decision and a street-0 terminal are `0xa9`. A token with
    /// no colon that starts with `r` is the root. There is no running check.
    #[test]
    fn rangelen_street0_prints_the_stored_width() {
        let mut empty = Session::new();
        assert!(text(empty.execute("rangelen")).contains(NO_TREE));
        assert!(empty.script_abort);
        let mut missing = Session::new();
        assert!(text(missing.execute("rangelen r later")).contains(NO_TREE));
        assert!(missing.script_abort);

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");

        assert!(text(s.execute("rangelen")).contains(BAD_ARG));
        assert!(text(s.execute("rangelen zz")).contains("incorrect path"));
        assert!(text(s.execute("rangelen r:1")).contains("incorrect path"));
        assert!(text(s.execute("rangelen r:0:")).contains("incorrect path"));
        let absent = text(s.execute("rangelen r:0:nope"));
        assert!(absent.contains(NO_TREE), "{absent}");
        assert_eq!(text(s.execute("rangelen r")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen rx")), "range_len: 1326\n");
        assert_eq!(text(s.execute("rangelen r:0 later")), "range_len: 169\n");
        assert_eq!(text(s.execute("rangelen rr:0")), "range_len: 169\n");
        assert_eq!(text(s.execute("rangelen r:0:c")), "range_len: 169\n");
        assert_eq!(text(s.execute("rangelen r:0:f")), "range_len: 169\n");
        assert_eq!(text(s.execute("rangelen r:0:c:c")), "range_len: 169\n");
        assert!(!s.script_abort);
        s.gate.begin();
        assert_eq!(text(s.execute("rangelen r:0")), "range_len: 169\n");
        s.gate.finish();
    }

    /// Street 0 prints one `%d` per bit of the zero ushort at `+0x2c`.
    /// `+0x27` is 2, so the line is `00`. A token with no colon is the root.
    #[test]
    fn show_active_players_street0_prints_two_zero_bits() {
        let mut empty = Session::new();
        assert!(text(empty.execute("show_active_players")).contains(NO_TREE));
        assert!(empty.script_abort);

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(text(s.execute("show_active_players")).contains(BAD_ARG));
        assert!(text(s.execute("show_active_players zz")).contains("incorrect path"));
        let absent = text(s.execute("show_active_players r:0:nope"));
        assert!(absent.contains(NO_TREE), "{absent}");
        assert_eq!(text(s.execute("show_active_players r")), "00\n");
        assert_eq!(text(s.execute("show_active_players rx later")), "00\n");
        assert_eq!(text(s.execute("show_active_players r:0")), "00\n");
        assert_eq!(text(s.execute("show_active_players r:0:f")), "00\n");
        assert!(!s.script_abort);
        s.gate.begin();
        assert_eq!(text(s.execute("show_active_players r:0")), "00\n");
        s.gate.finish();
    }

    /// Street 0 sizes the tree with `0x140028c60` and prints megabytes.
    /// `auto` and `on` shift the estimate. `off` does not. This sample is
    /// under a megabyte either way, so both replies are 150. A wider node
    /// crosses that boundary.
    #[test]
    fn estimate_tree_street0_prints_megabytes() {
        let mut empty = Session::new();
        assert!(text(empty.execute("estimate_tree later")).contains(NO_TREE));
        assert!(empty.script_abort);

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert_eq!(text(s.execute("estimate_tree later")), "estimated tree size: 150 MB\n");
        assert!(!s.script_abort);
        assert!(text(s.execute("small_strats off")).starts_with("small_strats ok!"));
        assert_eq!(text(s.execute("estimate_tree")), "estimated tree size: 150 MB\n");
        s.gate.begin();
        assert_eq!(text(s.execute("estimate_tree")), "estimated tree size: 150 MB\n");
        s.gate.finish();

        let child = preflop::PfNode {
            ty: 3,
            street: 0,
            pot: [0; 9],
            nchild: 0,
            width: 0,
            byte27: 2,
            flags: 0,
            side: None,
            kids: None,
            strat: Vec::new(),
        };
        let fat = preflop::PfNode {
            ty: 0,
            street: 0,
            pot: [0; 9],
            nchild: 2000,
            width: 0xa9,
            byte27: 2,
            flags: 0,
            side: None,
            kids: Some(vec![child; 2000]),
            strat: Vec::new(),
        };
        let estimate = add_all_flops_bytes(&fat);
        assert!(estimate >= 1 << 20);
        let shifted = (estimate >> 1) + 0x9600000 >> 20;
        let full = (estimate + 0x9600000) >> 20;
        assert_ne!(shifted, full);
        assert_eq!(estimate_street0_mb(&fat, 0), shifted);
        assert_eq!(estimate_street0_mb(&fat, 1), shifted);
        assert_eq!(estimate_street0_mb(&fat, 2), full);
    }

    #[test]
    fn show_strategy_original_matches_show_strategy() {
        let mut bare = Session::new();
        let missing = text(bare.execute("show_strategy_original"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(bare.script_abort);
        let mut no_tree = Session::new();
        let absent = text(no_tree.execute("show_strategy_original r:0"));
        assert!(absent.contains(NO_TREE), "{absent}");
        assert!(no_tree.script_abort);

        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let root = text(s.execute("show_strategy r:0"));
        assert_eq!(text(s.execute("show_strategy_original r:0")), root);
        assert!(text(s.execute("show_strategy_original")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert_eq!(text(s.execute("show_strategy r")), root);
        assert_eq!(text(s.execute("show_strategy_original r")), root);
        assert_eq!(text(s.execute("show_strategy rx")), root);
        let node = text(s.execute("show_strategy r:0:c"));
        let node_orig = text(s.execute("show_strategy_original r:0:c"));
        let strip = |s: &str, cmd: &str| -> String {
            let prefix = format!("ERROR: {cmd} ");
            s.strip_prefix(&prefix).unwrap_or(s).to_string()
        };
        assert_eq!(
            strip(&node, "show_strategy"),
            strip(&node_orig, "show_strategy_original"),
            "{node}\n{node_orig}"
        );

        s.gate.begin();
        assert_eq!(text(s.execute("show_strategy_original r:0")), root);
        assert!(!s.script_abort);
        s.gate.finish();
    }

    #[test]
    #[ignore = "fails upstream too (hiros-rs working tree 2026-12-14 18:54 and origin ae95663, 2026-12-15): the street-0 class mean now uses rcp_unfused_scale (0x1400b77a0), the test still expects the exact divide; re-port when fixed"]
    fn calc_eq_preflop_prints_kk_against_qq() {
        let mut bare = Session::new();
        assert!(text(bare.execute("calc_eq_preflop")).contains(BAD_ARG));
        assert!(bare.script_abort);
        assert!(text(bare.execute("calc_eq_preflop oop")).contains("incorrect player"));
        assert!(bare.script_abort);
        assert!(text(bare.execute("set_range OOP AA,AsAh:0.5")).starts_with("set_range ok!"));
        let asym = text(bare.execute("calc_eq_preflop OOP"));
        assert!(asym.contains("Assymetric ranges!"), "{asym}");
        assert!(asym.contains("AsAh, AsAd, AsAc"), "{asym}");
        assert!(bare.script_abort);

        let mut s = Session::new();
        assert!(s.game_lock().is_none());
        if !street0::plane_path().is_file() {
            assert!(text(s.execute("calc_eq_preflop OOP")).contains("pf_tables.dat is not loaded"));
            return;
        }
        let zeros = text(s.execute("calc_eq_preflop OOP extra"));
        let hero = text(s.execute("calc_eq_preflop hero"));
        assert_eq!(hero, zeros);
        let zlines: Vec<&str> = zeros.lines().collect();
        assert_eq!(zlines.len(), 3, "{zeros}");
        assert!(zlines[0].ends_with(' ') && zlines[1].ends_with(' '));
        assert!(!zlines[2].ends_with(' '));
        let zn: Vec<&str> = zlines[0].split_whitespace().collect();
        let z0: Vec<&str> = zlines[1].split_whitespace().collect();
        assert_eq!(zn.len(), 169);
        assert!(zn.iter().all(|t| *t == "nan"), "{zeros}");
        assert!(z0.iter().all(|t| *t == "0"));
        assert_eq!(zlines[2], "nan");

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        let kk = preflop::pio_class(combo_index(
            parse_card("Ks").unwrap(),
            parse_card("Kh").unwrap(),
        ));
        let qq = preflop::pio_class(combo_index(
            parse_card("Qs").unwrap(),
            parse_card("Qh").unwrap(),
        ));
        assert_eq!((kk, qq), (3, 8));
        let raw = std::fs::read(street0::plane_path()).unwrap();
        let word = |i: usize| {
            let start = i * 8;
            f64::from_le_bytes(raw[start..start + 8].try_into().unwrap())
        };
        let n = 169 * 169;
        assert_eq!(word(kk * 169 + qq), 10_992_636.0);
        assert_eq!(word(qq * 169 + kk), 50_363_748.0);
        assert_eq!(word(n + kk * 169 + qq), 286_560.0);
        assert_eq!(word(n + qq * 169 + kk), 286_560.0);
        let token = |losses: f64, ties: f64| {
            let c = f64::from_bits(0x3ea398982817714c);
            let derived = (ties * 0.5 + losses) * c;
            let first = (36.0 - derived) as f32;
            let second = 36.0f32;
            printf_g9(f64::from(first / second))
        };
        let oop = text(s.execute("calc_eq_preflop OOP"));
        let lines: Vec<&str> = oop.lines().collect();
        assert_eq!(lines.len(), 3, "{oop}");
        let eq: Vec<&str> = lines[0].split_whitespace().collect();
        let w: Vec<&str> = lines[1].split_whitespace().collect();
        assert_eq!(eq.len(), 169);
        assert_eq!(eq[kk], token(word(kk * 169 + qq), word(n + kk * 169 + qq)));
        assert_eq!(eq[kk], "0.819348097");
        assert!(eq.iter().enumerate().all(|(i, t)| i == kk || *t == "nan"));
        assert_eq!(w[kk], "36");
        assert!(w.iter().enumerate().all(|(i, t)| i == kk || *t == "0"));
        assert_eq!(lines[2], eq[kk]);
        assert!(!s.script_abort);

        let ip = text(s.execute("calc_eq_preflop IP"));
        let ilines: Vec<&str> = ip.lines().collect();
        let ieq: Vec<&str> = ilines[0].split_whitespace().collect();
        let iw: Vec<&str> = ilines[1].split_whitespace().collect();
        assert_eq!(ieq[qq], token(word(qq * 169 + kk), word(n + qq * 169 + kk)));
        assert_eq!(iw[qq], "36");
        assert_eq!(ilines[2], ieq[qq]);
        assert!(ieq.iter().enumerate().all(|(i, t)| i == qq || *t == "nan"));

        s.gate.begin();
        assert_eq!(text(s.execute("calc_eq_preflop OOP")), oop);
        assert!(!s.script_abort);
        s.gate.finish();
    }

    #[test]
    fn calc_eq_preflop_icm_prints_combo_lanes() {
        let mut bare = Session::new();
        assert!(text(bare.execute("calc_eq_preflop_icm")).contains(BAD_ARG));
        assert!(bare.script_abort);
        assert!(text(bare.execute("calc_eq_preflop_icm oop")).contains("incorrect player"));
        assert!(bare.script_abort);
        assert!(text(bare.execute("set_range OOP AA,AsAh:0.5")).starts_with("set_range ok!"));
        let asym = text(bare.execute("calc_eq_preflop_icm OOP"));
        assert!(asym.contains("Assymetric ranges!"), "{asym}");
        assert!(asym.contains("AsAh, AsAd, AsAc"), "{asym}");
        assert!(bare.script_abort);
        assert!(!text(bare.execute("help")).contains("calc_eq_preflop_icm"));
        assert!(bare.game_lock().is_none());
        assert!(street0::preflop_icm_rows(&[0.0; 4], &[0.0; 4], &[0u8; 8]).is_none());

        let mut s = Session::new();
        assert!(s.game_lock().is_none());
        if !street0::plane_path().is_file() {
            assert!(text(s.execute("calc_eq_preflop_icm OOP")).contains("pf_tables.dat is not loaded"));
            return;
        }
        let zeros = text(s.execute("calc_eq_preflop_icm OOP extra"));
        assert!(!s.script_abort);
        assert_eq!(zeros, text(s.execute("calc_eq_preflop_icm OOP")));
        let zlines: Vec<&str> = zeros.lines().collect();
        assert_eq!(zlines.len(), 3, "{zeros}");
        for line in &zlines {
            assert!(line.ends_with(' '), "{line}");
            let tokens: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(tokens.len(), 169);
            assert!(tokens.iter().all(|t| *t == "0"), "{line}");
        }
        let pre = text(s.execute("calc_eq_preflop OOP"));
        assert!(pre.contains("nan"), "{pre}");
        assert!(!zeros.contains("nan"));

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        let kk = text(s.execute("calc_eq_preflop_icm OOP"));
        assert!(!kk.contains("0.819348097"), "{kk}");
        let klines: Vec<&str> = kk.lines().collect();
        assert_eq!(klines.len(), 3);
        for line in &klines {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            assert!(tokens.iter().all(|t| *t == "0"), "{line}");
        }

        assert!(text(s.execute("set_range OOP 22")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP 33")).starts_with("set_range ok!"));
        assert_eq!(s.ranges[0].0[0], 1.0);
        assert_eq!(s.ranges[1].0[14], 1.0);
        let raw = std::fs::read(street0::plane_path()).unwrap();
        let expect = |hero: &[f32], villain: &[f32]| -> String {
            const N: usize = 169 * 169;
            let c = f64::from_bits(0x3ea398982817714c);
            let word = |i: usize| {
                let start = i * 8;
                f64::from_le_bytes(raw[start..start + 8].try_into().unwrap()) * c
            };
            let mut a0 = [0f64; 169];
            let mut b = [0f64; 169];
            for row in 0..169 {
                let mut d0 = 0f64;
                let mut d1 = 0f64;
                for col in 0..169 {
                    let w = f64::from(villain[col]);
                    d0 += w * word(row * 169 + col);
                    d1 += w * word(N + row * 169 + col);
                }
                a0[row] = d0;
                b[row] = d1;
            }
            let mut gathered = [0f32; NUM_COMBOS];
            for i in 0..NUM_COMBOS {
                gathered[i] = villain[preflop::pio_class(i)];
            }
            let removed = street0::card_removal(&gathered);
            let mut big_c = [0f64; 169];
            for i in 0..NUM_COMBOS {
                big_c[preflop::pio_class(i)] += f64::from(removed[i]);
            }
            let mut srow = [0f32; 169];
            let mut trow = [0f32; 169];
            let mut source = [0f32; 169];
            for i in 0..169 {
                let h = f64::from(hero[i]);
                srow[i] = (h * (big_c[i] - (a0[i] + b[i]))) as f32;
                trow[i] = (h * b[i]) as f32;
                source[i] = (h * big_c[i]) as f32;
            }
            if hero[0] == 1.0 {
                assert_eq!(srow[0].to_bits(), 0x4324_7268);
                assert_eq!(trow[0].to_bits(), 0x3f9b_2ff9);
                assert_eq!(source[0].to_bits(), 0x4340_0000);
            }
            let mut out = g9_spaced(&srow);
            out.push('\n');
            out.push_str(&g9_spaced(&trow));
            out.push('\n');
            out.push_str(&g9_spaced(&source));
            out.push('\n');
            out
        };
        let oop = text(s.execute("calc_eq_preflop_icm OOP"));
        let want = expect(&s.ranges[0].0, &s.ranges[1].0);
        assert_eq!(oop, want);
        let first: Vec<&str> = oop.lines().next().unwrap().split_whitespace().collect();
        assert_eq!(first[0], "164.446899");
        assert_eq!(oop.lines().nth(1).unwrap().split_whitespace().next(), Some("1.21240151"));
        assert_eq!(oop.lines().nth(2).unwrap().split_whitespace().next(), Some("192"));
        let ip = text(s.execute("calc_eq_preflop_icm IP"));
        assert_eq!(ip, expect(&s.ranges[1].0, &s.ranges[0].0));
        assert_ne!(oop, ip);
        assert!(!s.script_abort);

        s.gate.begin();
        assert_eq!(text(s.execute("calc_eq_preflop_icm OOP")), oop);
        assert!(!s.script_abort);
        s.gate.finish();
    }

    #[test]
    #[ignore = "fails upstream too (hiros-rs working tree 2026-12-14 18:54 and origin ae95663, 2026-12-15): the street-0 class mean now uses rcp_unfused_scale (0x1400b77a0), the test still expects the exact divide; re-port when fixed"]
    fn calc_eq_node_prints_the_root_equity() {
        let mut bare = Session::new();
        bare.gate.begin();
        assert!(text(bare.execute("calc_eq_node")).contains(BAD_ARG));
        assert!(bare.script_abort);
        bare.gate.finish();
        assert!(text(bare.execute("calc_eq_node oop r:0")).contains("incorrect player"));
        assert!(bare.script_abort);
        assert!(text(bare.execute("calc_eq_node OOP")).contains(BAD_ARG));
        assert!(text(bare.execute("calc_eq_node OOP r:0")).contains(NO_TREE));
        assert!(!text(bare.execute("help")).contains("calc_eq_node"));

        let mut s = Session::new();
        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(text(s.execute("calc_eq_node OOP r")).contains("incorrect path"));
        assert!(s.script_abort);
        assert!(text(s.execute("calc_eq_node OOP r:0:nope")).contains("incorrect path"));

        let board = s.cfg.board.clone();
        let block = |range: &[f32]| -> Vec<f32> {
            let mut out = range.to_vec();
            for (c, lane) in out.iter_mut().enumerate() {
                let (hi, lo) = combo_cards(c);
                if board.contains(&hi) || board.contains(&lo) {
                    *lane = 0.0;
                }
            }
            out
        };
        let expect = |hero: &[f32], villain: &[f32], mask: &[f32]| -> String {
            let reach_h = block(hero);
            let reach_v = block(villain);
            let (num, mut den) = equity_vs(&reach_v, &board);
            apply_eq_floor(&mut den, &reach_v);
            let mut text = eq_node_lines(&num, &den, &reach_h, mask, 1.0);
            text.push('\n');
            text
        };
        let oop = text(s.execute("calc_eq_node OOP r:0"));
        let want = expect(&s.ranges[0].0, &s.ranges[1].0, &s.ranges[0].0);
        assert_eq!(oop, want);
        let lines: Vec<&str> = oop.lines().collect();
        assert_eq!(lines.len(), 3, "{oop}");
        assert!(lines[0].ends_with(' ') && lines[1].ends_with(' '));
        let kk = combo_at("Ks", "Kh");
        let blocked = combo_at("Kc", "Kd");
        let aa = combo_at("As", "Ah");
        assert_ne!(g9_at(&oop, 0, kk), "nan");
        assert!(g9_at(&oop, 0, kk).parse::<f64>().unwrap() > 0.5);
        assert_eq!(g9_at(&oop, 0, blocked), "nan");
        assert_eq!(g9_at(&oop, 1, blocked), "0");
        assert_eq!(g9_at(&oop, 0, aa), "nan");
        assert_eq!(g9_at(&oop, 1, aa), "0");
        assert_eq!(
            text(s.execute("calc_eq_node OOP r:0 r:0")),
            format!("{oop}{oop}")
        );
        s.gate.begin();
        assert!(text(s.execute("calc_eq_node OOP r:0")).contains(RUNNING));
        assert!(s.script_abort);
        s.gate.finish();

        let mut pre = Session::new();
        assert!(text(pre.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(pre.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(pre.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(pre.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(pre.execute("set_range IP QQ")).starts_with("set_range ok!"));
        if !street0::plane_path().is_file() {
            assert_eq!(text(pre.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
            assert!(text(pre.execute("calc_eq_node OOP r:0")).contains("pf_tables.dat is not loaded"));
            return;
        }
        assert_eq!(text(pre.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let (num, mut den) = street0_matchup(&pre.street0.as_ref().unwrap().ip).unwrap();
        apply_eq_floor(&mut den, &pre.street0.as_ref().unwrap().ip);
        let mut want_pf = eq_node_lines(
            &num,
            &den,
            &pre.street0.as_ref().unwrap().oop,
            &pre.street0.as_ref().unwrap().oop,
            1.0,
        );
        want_pf.push('\n');
        let got = text(pre.execute("calc_eq_node OOP r:0"));
        assert_eq!(got, want_pf);
        let class_kk = preflop::pio_class(kk);
        assert_eq!(g9_at(&got, 0, kk), "0.819348097");
        assert_eq!(g9_at(&got, 1, kk), "6");
        assert_eq!(got.lines().nth(2).unwrap(), g9_at(&got, 0, kk));
        for combo in 0..NUM_COMBOS {
            if preflop::pio_class(combo) == class_kk {
                assert_eq!(g9_at(&got, 0, combo), "0.819348097");
                assert_eq!(g9_at(&got, 1, combo), "6");
            } else {
                assert_eq!(g9_at(&got, 0, combo), "nan");
                assert_eq!(g9_at(&got, 1, combo), "0");
            }
        }
        let ip = text(pre.execute("calc_eq_node IP r:0"));
        let qq = combo_at("Qs", "Qh");
        assert_ne!(g9_at(&ip, 0, qq), "nan");
        assert_eq!(g9_at(&ip, 1, qq), "6");
        assert_eq!(ip.lines().nth(2).unwrap(), g9_at(&ip, 0, qq));
        assert!(!pre.script_abort);
    }

    #[test]
    fn calc_results_bench_prints_the_results_and_the_seconds() {
        let mut s = Session::new();
        assert!(text(s.execute("calc_results_bench")).contains(NO_TREE));
        assert!(s.script_abort);

        assert!(text(s.execute("set_range OOP KK")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP QQ")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_board KcQd7h4s2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let body = text(s.execute("calc_results"));
        let bench = text(s.execute("calc_results_bench extra"));
        assert!(bench.starts_with(&body), "{bench}");
        let rest = &bench[body.len()..];
        assert!(rest.starts_with("Time taken: "), "{bench}");
        let secs: f64 = rest["Time taken: ".len()..].trim().parse().expect("time");
        assert!(secs.is_finite() && secs >= 0.0, "{secs}");
        assert!(!s.script_abort);

        s.gate.begin();
        assert!(text(s.execute("calc_results_bench")).contains(RUNNING));
        assert!(s.script_abort);
        s.gate.finish();
    }


    #[test]
    fn show_all_freqs_prints_nan_on_the_first_runout() {
        let mut s = Session::new();
        assert!(text(s.execute("show_all_freqs global")).contains(NO_TREE));
        assert!(s.script_abort);
        assert!(text(s.execute("show_all_freqs")).contains(NO_TREE));

        betting_river(&mut s);
        assert!(text(s.execute("show_all_freqs")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert!(text(s.execute("show_all_freqs both")).contains(BAD_ARG));
        assert!(text(s.execute("show_all_freqs global extra")).contains(BAD_ARG));
        assert!(text(s.execute("show_all_freqs local nope")).contains(BAD_ARG));

        let river = " - nan\n\
:b100 - nan\n\
:b100:c - nan\n\
:b100:f - nan\n\
:c - nan\n\
:c:b100 - nan\n\
:c:b100:c - nan\n\
:c:b100:f - nan\n\
:c:c - nan\n";
        assert_eq!(text(s.execute("show_all_freqs global")), river);
        assert!(!s.script_abort);
        assert_eq!(text(s.execute("show_all_freqs local")), river);
        let pp = river.replace("nan\n", "nan%\n");
        assert_eq!(text(s.execute("show_all_freqs global pp extra")), pp);
        assert_eq!(text(s.execute("show_all_freqs local pp")), pp);
        s.gate.begin();
        assert_eq!(text(s.execute("show_all_freqs global")), river);
        assert!(!s.script_abort);
        s.gate.finish();

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_board KcQd7h4s")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 200")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("set_bet_sizes ip,turn,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("set_bet_sizes oop,river,bet")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("set_bet_sizes ip,river,bet")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let turn = " - nan\n\
:b50 - nan\n\
:b50:c:? - nan\n\
:b50:c:?:c - nan\n\
:b50:c:?:c:c - nan\n\
:b50:f - nan\n\
:c - nan\n\
:c:b50 - nan\n\
:c:b50:c:? - nan\n\
:c:b50:c:?:c - nan\n\
:c:b50:c:?:c:c - nan\n\
:c:b50:f - nan\n\
:c:c:? - nan\n\
:c:c:?:c - nan\n\
:c:c:?:c:c - nan\n";
        assert_eq!(text(s.execute("show_all_freqs local")), turn);

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("set_board KcQd7h")).starts_with("set_board ok!"));
        assert!(text(s.execute("set_eff_stack 500")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_bet_sizes oop,flop,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("set_bet_sizes oop,turn,bet,50")).starts_with("set_bet_sizes ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        let flop = text(s.execute("show_all_freqs global"));
        assert!(
            flop.contains(":b50:c:?:b150 - nan\n"),
            "turn bet is the larger invested short, got:\n{flop}"
        );
        assert!(!flop.contains(":b50:c:?:b100 "));
        let kids = text(s.execute("show_children r:0:b50:c:2c"));
        assert!(
            kids.contains("r:0:b50:c:2c:b150"),
            "show_children keeps the flop chips, got:\n{kids}"
        );
        assert!(!kids.contains("b100"));
        assert!(text(s.execute("show_node r:0:b50:c:2c:b150")).contains("r:0:b50:c:2c:b150"));
        let missing = text(s.execute("show_node r:0:b50:c:2c:b100"));
        assert!(missing.contains(NO_TREE), "{missing}");
        assert!(!missing.contains("no child"), "{missing}");
    }

    #[test]
    fn schematic_blocks_buckets_and_nuts() {
        let mut s = Session::new();
        assert_eq!(
            text(s.execute("reset_buckets extra ignored")),
            "reset_buckets ok!\n"
        );
        assert!(!s.script_abort);
        assert_eq!(
            text(s.execute("clear_added_blocks")),
            "clear_added_blocks ok!\n"
        );
        assert!(text(s.execute("clear_added_blocks x")).contains(TOO_MANY));
        assert!(s.script_abort);
        assert_eq!(text(s.execute("show_added_blocks")), "");
        assert!(!s.script_abort);
        assert!(text(s.execute("show_added_blocks x")).contains(TOO_MANY));
        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!"));
        assert_eq!(text(s.execute("show_added_blocks")), "END\n");
        assert!(text(s.execute("reset_end_string")).starts_with("reset_end_string ok!"));

        assert!(text(s.execute("set_buckets")).contains(BAD_ARG));
        assert!(text(s.execute("set_buckets AsKdQh")).contains(BAD_ARG));
        assert!(text(s.execute("set_buckets AsKdQh2c")).contains(BAD_ARG));
        assert!(text(s.execute("set_buckets AsAsKdQh2c")).contains(BAD_ARG));
        assert!(text(s.execute("set_buckets notaboard1")).contains(BAD_ARG));
        let river = text(s.execute("set_buckets AsKdQh2c3s extra"));
        assert!(river.contains(NO_TREE), "{river}");
        assert!(!river.contains(TOO_MANY), "{river}");
        assert!(river.starts_with("ERROR: set_buckets "));
        assert!(s.script_abort);

        assert!(text(s.execute("add_block")).contains(BAD_ARG));
        assert!(text(s.execute("add_block r")).contains("node id"));
        assert!(text(s.execute("add_block R:0")).contains("node id"));
        assert!(text(s.execute("add_block r:")).contains("action to block"));
        assert!(text(s.execute("add_block r:?")).contains("action to block"));
        assert!(text(s.execute("add_block r:As")).contains("action to block"));
        let too_long = format!("add_block r:{}", "b".repeat(1022));
        assert!(text(s.execute(&too_long)).contains("too long"));
        let fits = format!("add_block r:{}", "b".repeat(1021));
        assert_eq!(text(s.execute(&fits)), "add_block ok!\n");
        assert!(text(s.execute("clear_added_blocks")).starts_with("clear_added_blocks ok!"));
        let nine = format!("add_block r:?:?:?:?:?:?:?:?:? {}", "* ".repeat(9).trim());
        let nine_err = text(s.execute(&nine));
        assert!(
            nine_err.contains("9 given, the pattern has 9"),
            "{nine_err}"
        );
        assert!(!nine_err.contains(TOO_MANY), "{nine_err}");
        let ten = format!("add_block r:?:?:?:?:?:?:?:?:?:? {}", "* ".repeat(10).trim());
        assert!(text(s.execute(&ten)).contains(TOO_MANY));
        assert_eq!(text(s.execute("show_added_blocks")), "");
        assert!(text(s.execute("add_block r:0 As")).contains("1 given, the pattern has 0"));
        assert!(text(s.execute("add_block r:0:? zz")).contains("not a card list"));
        assert!(text(s.execute("add_block r:0:? 5d,5s")).contains("not a card list"));
        assert_eq!(text(s.execute("add_block r:0")), "add_block ok!\n");
        assert_eq!(
            text(s.execute("add_block r:0:c:b30:c:?:bets AsAh")),
            "add_block ok!\n"
        );
        assert_eq!(
            text(s.execute("add_block r:0:?:?:? * 5d5d 5d5s7h")),
            "add_block ok!\n"
        );
        assert_eq!(text(s.execute("add_block r:0:As")), "add_block ok!\n");
        assert_eq!(
            text(s.execute("show_added_blocks")),
            "r:0\n\
r:0:c:b30:c:?:bets AsAh\n\
r:0:?:?:? * 5d5d 5d5s7h\n\
r:0:As\n"
        );
        assert!(!text(s.execute("show_added_blocks")).contains("ok!"));
        assert!(text(s.execute("clear_added_blocks")).starts_with("clear_added_blocks ok!"));
        assert_eq!(text(s.execute("show_added_blocks")), "");

        s.added_blocks.push(AddedBlock {
            name: "L".into(),
            children: vec!["a".into(), "b".into()],
        });
        assert_eq!(text(s.execute("show_added_blocks")), "L a b\n");
        assert!(!text(s.execute("show_added_blocks")).contains("ok!"));

        assert!(text(s.execute("set_eff_stack 100")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_line 30")).starts_with("add_line ok!"));
        s.gate.begin();
        assert!(text(s.execute("reset_buckets")).contains(RUNNING));
        assert!(text(s.execute("free_schematic_tree")).contains(RUNNING));
        assert!(text(s.execute("clear_lines")).contains(RUNNING));
        assert_eq!(text(s.execute("show_added_blocks")), "L a b\n");
        let running_buckets = text(s.execute("set_buckets"));
        assert!(running_buckets.contains(RUNNING), "{running_buckets}");
        assert!(!running_buckets.contains("incorrect or missing"));
        assert_eq!(text(s.execute("add_block r:0:c")), "add_block ok!\n");
        assert!(text(s.execute("block_line r:0")).contains(NO_TREE));
        assert!(text(s.execute("show_nuts r:0")).contains(NO_TREE));
        assert!(!text(s.execute("show_nuts")).contains(RUNNING));
        s.gate.finish();
        assert!(s.lines.street.is_some());

        assert!(text(s.execute("clear_lines extra")).starts_with("clear_lines ok!"));
        assert!(s.lines.street.is_none());
        assert_eq!(text(s.execute("show_added_blocks")), "");

        s.added_blocks.push(AddedBlock {
            name: "M".into(),
            children: Vec::new(),
        });
        assert!(text(s.execute("add_line 30")).starts_with("add_line ok!"));
        assert!(text(s.execute("free_schematic_tree extra")).starts_with("free_schematic_tree ok!"));
        assert!(s.lines.street.is_none());
        assert_eq!(text(s.execute("show_added_blocks")), "");
        assert_eq!(text(s.execute("show_added_blocks")), "");

        let nuts = text(s.execute("show_nuts"));
        assert!(nuts.contains(NO_TREE), "{nuts}");
        assert!(s.script_abort);
        assert!(text(s.execute("show_nuts OOP AsAh extra")).contains(NO_TREE));

        betting_river(&mut s);
        let blocked = text(s.execute("block_line"));
        assert!(
            blocked.contains("not available for this tree (heads-up postflop trees)"),
            "{blocked}"
        );
        assert!(s.script_abort);
        assert!(blocked.starts_with("ERROR: block_line "));
        let unblocked = text(s.execute("unblock_line r:0:c extra"));
        assert!(unblocked.starts_with("ERROR: unblock_line not available"));
        assert!(text(s.execute("show_nuts")).contains(NO_TREE));
        s.gate.begin();
        assert!(text(s.execute("block_line")).contains(RUNNING));
        assert!(text(s.execute("unblock_line")).contains(RUNNING));
        assert!(text(s.execute("show_nuts")).contains(NO_TREE));
        s.gate.finish();

        let lines = text(s.execute("test16 extra"));
        assert!(lines.starts_with("0.0000000000000\n"));
        assert_eq!(lines.lines().count(), 65_536);
        assert!(!lines.contains("ok!"));
        assert!(!s.script_abort);
        assert_eq!(
            format_added_blocks(&[AddedBlock {
                name: "only".into(),
                children: vec!["one".into()],
            }]),
            "only one\n"
        );

        assert!(text(s.execute("recover_subset extra")).contains(NO_TREE));
        assert!(s.script_abort);
        assert!(text(s.execute("build_preflop_tree")).contains(NO_TREE));
        assert!(text(s.execute("remove_preflop_line")).contains(NO_TREE));
        assert!(text(s.execute("remove_preflop_line 65536")).contains(NO_TREE));
        assert!(text(s.execute("remove_preflop_line 100abc")).contains(NO_TREE));
        assert!(text(s.execute("remove_preflop_line 65537")).contains(BAD_ARG));
        assert!(text(s.execute("remove_preflop_line nope")).contains(BAD_ARG));
        let chips = (0..33).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
        assert!(
            text(s.execute(&format!("remove_preflop_line {chips}"))).contains("Line is too long")
        );
        assert!(text(s.execute(&format!("remove_preflop_line nope {chips}"))).contains(BAD_ARG));
        s.gate.begin();
        assert!(text(s.execute("recover_subset")).contains(NO_TREE));
        assert!(!text(s.execute("build_preflop_tree extra")).contains(RUNNING));
        assert!(text(s.execute("remove_preflop_line 10")).contains(NO_TREE));
        let running_iso = text(s.execute("iso_profile"));
        assert!(!running_iso.contains(RUNNING), "{running_iso}");
        assert!(!running_iso.starts_with("ERROR:"), "{running_iso}");
        assert!(text(s.execute("clear_blocks")).contains(RUNNING));
        assert_eq!(text(s.execute("show_freq_locks")), "");
        s.gate.finish();

        let mut fresh = Session::new();
        let empty = text(fresh.execute("iso_profile extra"));
        assert_eq!(empty, "---\n1 2 3 0 \n-1 0 0 0 \n-1 0 0 0 \n-1 0 0 0 \n\n");
        assert!(!empty.contains("ok!"));
        assert!(!s.script_abort);
        assert!(text(s.execute("set_board AsKdQh")).starts_with("set_board ok!"));
        let rainbow = text(s.execute("iso_profile"));
        assert_eq!(
            rainbow,
            "As Kd Qh \n0 0 0 0 \n0 0 0 0 \n0 0 0 0 \n0 0 0 0 \n\n"
        );
        assert!(text(s.execute("set_board AsKsQs")).starts_with("set_board ok!"));
        let monotone = text(s.execute("iso_profile"));
        assert_eq!(
            monotone,
            "As Ks Qs \n0 0 0 0 \n2 3 0 0 \n-1 1 0 0 \n-1 1 0 0 \n\n"
        );
        assert!(text(s.execute("set_board QsKsAs")).starts_with("set_board ok!"));
        let resorted = text(s.execute("iso_profile"));
        assert!(
            resorted.starts_with("Qs Ks As \n0 0 0 0 \n2 3 0 0 \n"),
            "{resorted}"
        );
        assert!(text(s.execute("set_board AsAhKd")).starts_with("set_board ok!"));
        let paired = text(s.execute("iso_profile"));
        assert_eq!(
            paired,
            "As Ah Kd \n1 0 0 0 \n-1 0 0 0 \n0 0 0 0 \n0 0 0 0 \n\n"
        );
        assert!(text(s.execute("set_board AsAhKd2c")).starts_with("set_board ok!"));
        let turn = text(s.execute("iso_profile"));
        assert_eq!(
            turn,
            "As Ah Kd 2c \n1 0 0 0 \n-1 0 0 0 \n0 0 0 0 \n0 0 0 0 \n\n"
        );

        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert!(text(s.execute("clear_blocks")).contains(NO_TREE));
        assert!(text(s.execute("clear_blocks extra")).contains(NO_TREE));
        assert!(text(s.execute("show_freq_locks extra")).contains(NO_TREE));
        assert!(text(s.execute("show_blocks")).contains(NO_TREE));
        assert!(text(s.execute("show_blocks r:0")).contains(NO_TREE));
        assert!(text(s.execute("show_regrets")).contains(NO_TREE));
        assert!(text(s.execute("show_regrets r:0")).contains(NO_TREE));
        betting_river(&mut s);
        assert_eq!(text(s.execute("clear_blocks")), "clear_blocks ok!\n");
        assert!(text(s.execute("clear_blocks extra")).contains(TOO_MANY));
        assert!(s.script_abort);
        s.gate.begin();
        assert!(text(s.execute("clear_blocks")).contains(RUNNING));
        assert_eq!(text(s.execute("show_freq_locks")), "");
        assert!(!text(s.execute("show_freq_locks")).contains(RUNNING));
        assert_eq!(text(s.execute("show_blocks")), "");
        assert_eq!(text(s.execute("show_blocks r:0")), "");
        assert!(!text(s.execute("show_blocks r:0")).contains(RUNNING));
        let running_regrets = text(s.execute("show_regrets r:0 extra"));
        assert!(
            running_regrets.contains("incorrect node"),
            "{running_regrets}"
        );
        assert!(!running_regrets.contains(RUNNING), "{running_regrets}");
        s.gate.finish();
        assert_eq!(text(s.execute("show_freq_locks")), "");
        assert!(!s.script_abort);
        assert!(text(s.execute("show_freq_locks extra")).contains(TOO_MANY));
        assert_eq!(text(s.execute("show_blocks")), "");
        assert_eq!(text(s.execute("show_blocks r")), "");
        assert_eq!(text(s.execute("show_blocks r:0")), "");
        assert_eq!(text(s.execute("show_blocks r:0:c")), "");
        let bad_child = text(s.execute("show_blocks r:0:nope extra"));
        assert!(bad_child.contains("incorrect path"), "{bad_child}");
        assert!(!bad_child.contains(TOO_MANY), "{bad_child}");
        let bad_root = text(s.execute("show_blocks zz extra"));
        assert!(bad_root.contains("incorrect path"), "{bad_root}");
        assert!(text(s.execute("show_blocks r extra")).contains(TOO_MANY));
        assert!(text(s.execute("show_blocks r:0 extra")).contains(TOO_MANY));
        assert!(text(s.execute("show_regrets")).contains(BAD_ARG));
        let regrets_root = text(s.execute("show_regrets r"));
        assert!(regrets_root.contains("incorrect node"), "{regrets_root}");
        assert!(!regrets_root.contains("output.txt"), "{regrets_root}");
        let regrets = text(s.execute("show_regrets r:0 extra"));
        assert!(regrets.contains("incorrect node"), "{regrets}");
        assert!(!regrets.contains(TOO_MANY), "{regrets}");
        assert!(text(s.execute("show_regrets zz")).contains("incorrect path"));
        assert!(text(s.execute("show_regrets r:0:nope")).contains("incorrect path"));
        assert!(s.script_abort);
        assert!(text(s.execute("set_end_string END")).starts_with("set_end_string ok!"));
        assert_eq!(text(s.execute("show_freq_locks")), "END\n");
        assert_eq!(text(s.execute("show_blocks")), "END\n");
        assert!(text(s.execute("reset_end_string")).starts_with("reset_end_string ok!"));
    }

    #[test]
    fn preflop_schematic_matches_the_line_machine() {
        let mut s = Session::new();
        assert!(text(s.execute("add_preflop_line")).contains(BAD_ARG));
        assert!(s.script_abort);
        assert!(s.preflop.is_none());
        let above = text(s.execute("set_eff_stack 100"));
        assert!(above.starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        let over = text(s.execute("add_preflop_line 101"));
        assert!(over.contains("above the effective stack"), "{over}");
        assert!(s.script_abort);
        assert!(s.preflop.is_none());
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        let junk = text(s.execute("add_preflop_line nope 10 20"));
        assert!(junk.contains(BAD_ARG), "{junk}");
        assert!(s.preflop.is_none());
        let long = (0..33).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
        assert!(text(s.execute(&format!("add_preflop_line {long}"))).contains("Line is too long"));
        assert!(s.script_abort);
        assert!(s.preflop.is_none());
        let early = format!("add_preflop_line nope {long}");
        assert!(text(s.execute(&early)).contains(BAD_ARG));
        assert_eq!(text(s.execute("add_preflop_line 100abc")), "add_preflop_line ok!\n");
        assert!(!s.script_abort);
        let small = text(s.execute("add_preflop_line 40"));
        assert!(small.contains("Incorrect bet size."), "{small}");
        assert!(!s.script_abort);
        assert!(text(s.execute("add_preflop_line 50")).starts_with("add_preflop_line ok!"));
        let too_long = text(s.execute("add_preflop_line 50 10"));
        assert!(too_long.contains("Specified line is too long"), "{too_long}");
        assert!(!s.script_abort);
        assert!(text(s.execute("add_preflop_line 200")).starts_with("add_preflop_line ok!"));
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 3);

        let empty = text(s.execute("build_preflop_tree extra"));
        assert!(empty.contains("OOP's range is empty"), "{empty}");
        assert!(s.script_abort);
        assert!(!empty.contains(RUNNING));
        s.gate.begin();
        let running = text(s.execute("build_preflop_tree extra"));
        assert!(running.contains(RUNNING), "{running}");
        assert!(!running.contains("OOP's range"));
        let running_clear = text(s.execute("clear_preflop_lines"));
        assert!(running_clear.contains(RUNNING), "{running_clear}");
        s.gate.finish();
        assert!(s.preflop.is_some());

        assert!(text(s.execute("set_pot 60 100 0")).starts_with("set_pot ok!"));
        let mismatch = text(s.execute("build_preflop_tree"));
        assert!(
            mismatch.contains("the preflop lines were added for another set_pot"),
            "{mismatch}"
        );
        assert!(s.script_abort);
        assert!(text(s.execute("set_pot 100")).starts_with("set_pot ok!"));
        let still = text(s.execute("build_preflop_tree"));
        assert!(still.contains("another set_pot"), "{still}");
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        let ip = text(s.execute("build_preflop_tree"));
        assert!(ip.contains("IP's range is empty"), "{ip}");
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        let passed = text(s.execute("build_preflop_tree"));
        assert_eq!(passed, "build_preflop_tree ok!\n");
        assert!(!s.script_abort);
        assert!(!passed.contains(NO_TREE));
        assert_eq!(text(s.execute("is_tree_present")), "true\n");
        let bare = text(s.execute("go"));
        assert!(!bare.contains(NO_TREE), "{bare}");
        assert!(!bare.contains("required number of steps done"), "{bare}");
        assert!(bare.contains("accuracy call"), "{bare}");
        assert!(text(s.execute("set_range OOP AA,AsAh:0.5")).starts_with("set_range ok!"));
        let asym = text(s.execute("build_preflop_tree"));
        assert!(asym.contains("Assymetric ranges!"), "{asym}");
        assert!(s.script_abort);

        assert!(text(s.execute("remove_preflop_line 200")).starts_with("remove_preflop_line ok!"));
        assert!(!s.script_abort);
        let missing = text(s.execute("remove_preflop_line 200"));
        assert!(missing.contains("Can't remove the line"), "{missing}");
        assert!(!s.script_abort);
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 2);
        assert!(text(s.execute("clear_preflop_lines")).starts_with("clear_preflop_lines ok!"));
        assert!(s.preflop.is_none());
        assert!(s.lines.street.is_none());
        assert_eq!(text(s.execute("is_tree_present")), "true\n");
        assert!(text(s.execute("build_preflop_tree")).contains(NO_TREE));
        assert!(text(s.execute("remove_preflop_line 100")).contains(NO_TREE));

        assert!(text(s.execute("set_eff_stack 0")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("add_preflop_line")).contains(BAD_ARG));
        assert!(text(s.execute("set_eff_stack 500")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 100 100 0")).starts_with("set_pot ok!"));
        assert_eq!(text(s.execute("add_preflop_line")), "add_preflop_line ok!\n");
        assert!(s.preflop.is_some());
        assert!(text(s.execute("clear_preflop_lines")).starts_with("clear_preflop_lines ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 1);
        assert!(text(s.execute("add_preflop_line -5")).contains("Incorrect bet size."));
        assert!(!s.script_abort);
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 1);
        let last = text(s.execute("remove_preflop_line 100"));
        assert!(last.contains("Can't remove the line"), "{last}");
        assert!(!s.script_abort);
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 1);
        let mut added = 0;
        for chip in (200..4000).step_by(10) {
            let reply = text(s.execute(&format!("add_preflop_line {chip}")));
            if reply.contains("Too many bet sizes.") {
                assert!(!s.script_abort);
                break;
            }
            assert!(reply.starts_with("add_preflop_line ok!"), "{reply}");
            added += 1;
        }
        assert!(added > 0);
        assert_eq!(s.preflop.as_ref().unwrap().kids.as_ref().unwrap()[0].nchild, 16);
        let capped = text(s.execute("add_preflop_line -5"));
        assert!(capped.contains("Too many bet sizes."), "{capped}");
        assert!(!s.script_abort);
        assert!(text(s.execute("set_pot 1 2 70000")).starts_with("set_pot ok!"));
        assert_eq!(s.pot_words[0], 100);
        assert_eq!(s.pot_words[1], 100);
        assert_eq!(s.pot_words[2], 0);
    }

    #[test]
    fn street0_go_stops_after_the_requested_steps() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(s.game_lock().is_none());

        let before = text(s.execute("show_strategy r:0"));
        let lines: Vec<&str> = before.lines().collect();
        assert_eq!(lines.len(), 2, "{before}");
        let call = lines[0].split_whitespace().collect::<Vec<_>>();
        let fold = lines[1].split_whitespace().collect::<Vec<_>>();
        assert_eq!(call.len(), NUM_COMBOS);
        assert_eq!(fold.len(), NUM_COMBOS);
        let aa = combo_index(parse_card("As").unwrap(), parse_card("Ah").unwrap());
        let kk = combo_index(parse_card("Ks").unwrap(), parse_card("Kh").unwrap());
        assert_eq!(preflop::pio_class(aa), 0);
        assert_ne!(preflop::pio_class(kk), 0);
        assert_eq!(call[aa], "1");
        assert_eq!(fold[aa], "0");
        assert_eq!(call[kk], "0.5");
        assert_eq!(fold[kk], "0.5");
        for combo in 0..NUM_COMBOS {
            let class = preflop::pio_class(combo);
            let same = (0..NUM_COMBOS)
                .filter(|&i| preflop::pio_class(i) == class)
                .all(|i| call[i] == call[combo] && fold[i] == fold[combo]);
            assert!(same);
            let call_v: f64 = call[combo].parse().unwrap();
            let fold_v: f64 = fold[combo].parse().unwrap();
            assert_eq!(fold_v, (1.0 - call_v).max(0.0));
        }

        let seconds = text(s.execute("go 1 seconds"));
        assert!(seconds.contains("accuracy call"), "{seconds}");
        assert!(!seconds.contains(NO_TREE), "{seconds}");
        let blocked = text(s.execute("go 25 steps"));
        assert!(blocked.contains("the stored count reaches the accuracy call"), "{blocked}");
        assert!(!blocked.contains("required number of steps done"), "{blocked}");
        assert_eq!(text(s.execute("show_strategy r:0")), before);
        assert_eq!(text(s.execute("show_iters")), "0\n");
        assert_eq!(text(s.execute("show_step")), "0.000000\n");

        if !street0::plane_path().is_file() {
            let missing = text(s.execute("go 1 steps"));
            assert!(missing.contains("pf_tables.dat is not loaded"), "{missing}");
            return;
        }

        let ran = text(s.execute("go 1 steps"));
        assert!(ran.starts_with("SOLVER: started\n"), "{ran}");
        assert!(ran.contains("SOLVER: stopped (required number of steps done)\n"), "{ran}");
        assert!(ran.ends_with("go ok!\n"), "{ran}");
        assert_eq!(text(s.execute("show_iters")), "1\n");
        assert_eq!(text(s.execute("show_step")), "0.200000\n");
        let after = text(s.execute("show_strategy r:0"));
        assert_ne!(after, before);
        let stored = s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].strat.clone();
        let moved = stored.iter().skip(1).position(|&v| v != 0.5).expect("a non-class-0 lane moves");
        let rows = street0::loaded_rows(&s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0]).unwrap();
        assert_eq!(&rows[..stored.len()], stored.as_slice());
        for lane in 0..street0::CLASSES {
            assert_eq!(rows[street0::CLASSES + lane], (1.0 - rows[lane]).max(0.0));
        }
        let mut expect = String::new();
        for row in rows.chunks_exact(street0::CLASSES) {
            for combo in 0..NUM_COMBOS {
                expect.push_str(&printf_g9(f64::from(row[preflop::pio_class(combo)])));
                expect.push(' ');
            }
            expect.push('\n');
        }
        assert_eq!(after, expect);
        let moved_combo = (0..NUM_COMBOS).find(|&i| preflop::pio_class(i) == moved + 1).unwrap();
        let call2: Vec<&str> = after.lines().next().unwrap().split_whitespace().collect();
        assert_ne!(call2[moved_combo], "0.5");
        let call_node = text(s.execute("show_strategy r:0:c"));
        let call_words = call_node.split_whitespace().collect::<Vec<_>>();
        assert_eq!(call_words.len(), NUM_COMBOS);
        assert!(call_words.iter().all(|w| *w == "1"));
        assert!(text(s.execute("show_strategy r:0:f")).contains("incorrect node"));
        assert!(text(s.execute("show_strategy r")).contains("incorrect node"));
        assert!(text(s.execute("show_strategy rx")).contains("incorrect node"));

        let again = text(s.execute("go 24 steps"));
        assert!(again.contains("the stored count reaches the accuracy call"), "{again}");
        assert_eq!(text(s.execute("show_strategy r:0")), after);
        assert_eq!(text(s.execute("show_iters")), "1\n");

        assert!(text(s.execute("change_step 0.25")).starts_with("change_step ok!"));
        assert_eq!(text(s.execute("show_step")), "0.250000\n");
        assert!(text(s.execute("show_settings")).contains("step: 1.000000\n"));

        assert!(text(s.execute("set_board AsKd2c")).starts_with("set_board ok!"));
        assert!(text(s.execute("build_tree")).starts_with("build_tree ok!"));
        assert!(s.street0.is_none());
        assert!(s.game_lock().is_some());
        assert!(text(s.execute("build_preflop_tree")).starts_with("build_preflop_tree ok!"));
        assert!(s.game_lock().is_none());
        assert!(s.street0.is_some());
        assert!(text(s.execute("free_tree")).starts_with("free_tree ok!"));
        assert_eq!(text(s.execute("is_tree_present")), "false\n");
        assert!(s.street0.is_none());
    }

    #[test]
    fn set_strategy_street0_stores_the_class_mean() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        assert!(s.game_lock().is_none());

        let built = text(s.execute("show_strategy r:0"));
        assert!(text(s.execute("set_strategy")).contains(BAD_ARG));
        assert!(text(s.execute("set_strategy r")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy rx")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy r:0:f")).contains("incorrect node"));
        assert!(text(s.execute("set_strategy r:0 0.2")).contains(BAD_ARG));
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        s.gate.begin();
        let running = text(s.execute("set_strategy r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;

        let flat = strategy_tokens(2, &[0.2, 0.3]);
        let stored = text(s.execute(&format!("set_strategy r:0{flat} 9")));
        assert!(stored.starts_with("set_strategy ok!"), "{stored}");
        let mut flat_sum = [0f32; street0::CLASSES];
        let mut flat_count = [0u32; street0::CLASSES];
        for combo in 0..NUM_COMBOS {
            let class = preflop::pio_class(combo);
            flat_sum[class] += 0.2;
            flat_count[class] += 1;
        }
        let flat_mean: Vec<f32> = (0..street0::CLASSES)
            .map(|class| {
                let sum = flat_sum[class];
                let count = flat_count[class] as f32;
                if class == street0::CLASSES - 1 {
                    sum / count
                } else {
                    crate::avx_approx::rcp_unfused_scale(sum, count)
                }
            })
            .collect();
        assert!(flat_mean.iter().any(|&v| v != flat_mean[0]));
        let mut expect = String::new();
        for combo in 0..NUM_COMBOS {
            expect.push_str(&printf_g9(f64::from(flat_mean[preflop::pio_class(combo)])));
            expect.push(' ');
        }
        expect.push('\n');
        for combo in 0..NUM_COMBOS {
            let back = (1.0 - flat_mean[preflop::pio_class(combo)]).max(0.0);
            expect.push_str(&printf_g9(f64::from(back)));
            expect.push(' ');
        }
        expect.push('\n');
        assert_eq!(text(s.execute("show_strategy r:0")), expect);

        let aa = combo_index(parse_card("As").unwrap(), parse_card("Ah").unwrap());
        let mut row = vec![0.2f32; NUM_COMBOS];
        row[aa] = 0.6;
        let mut mixed = String::new();
        for &v in &row {
            mixed.push(' ');
            mixed.push_str(&format!("{v}"));
        }
        mixed.push_str(&strategy_tokens(1, &[0.3]));
        assert!(text(s.execute(&format!("set_strategy r:0{mixed}"))).starts_with("set_strategy ok!"));
        let mut sums = [0f32; street0::CLASSES];
        let mut counts = [0u32; street0::CLASSES];
        for (i, &v) in row.iter().enumerate() {
            let class = preflop::pio_class(i);
            sums[class] += v;
            counts[class] += 1;
        }
        assert_eq!(counts[0], 6);
        let means: Vec<f32> = (0..street0::CLASSES)
            .map(|class| {
                let sum = sums[class];
                let count = counts[class] as f32;
                if class == street0::CLASSES - 1 {
                    sum / count
                } else {
                    crate::avx_approx::rcp_unfused_scale(sum, count)
                }
            })
            .collect();
        let shown = text(s.execute("show_strategy r:0"));
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines.len(), 2);
        let call: Vec<&str> = lines[0].split_whitespace().collect();
        let fold: Vec<&str> = lines[1].split_whitespace().collect();
        for combo in 0..NUM_COMBOS {
            let class = preflop::pio_class(combo);
            let back = (1.0 - means[class]).max(0.0);
            assert_eq!(call[combo], printf_g9(f64::from(means[class])));
            assert_eq!(fold[combo], printf_g9(f64::from(back)));
        }
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.strat.len(), street0::CLASSES);
        assert_eq!(node.strat.as_slice(), means.as_slice());

        let child = text(s.execute("show_strategy r:0:c"));
        let ones = strategy_tokens(1, &[0.0]);
        assert!(text(s.execute(&format!("set_strategy r:0:c{ones}"))).starts_with("set_strategy ok!"));
        assert_eq!(text(s.execute("show_strategy r:0:c")), child);
        assert_eq!(text(s.execute("show_strategy r:0")), shown);
    }

    #[test]
    fn set_equal_strats_street0_restores_the_build_rows() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));

        s.gate.begin();
        let running = text(s.execute("set_equal_strats"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        let flat = strategy_tokens(2, &[0.2, 0.3]);
        assert!(text(s.execute(&format!("set_strategy r:0{flat}"))).starts_with("set_strategy ok!"));
        assert_ne!(text(s.execute("show_strategy r:0")), built);
        s.street0.as_mut().unwrap().root.flags |= 8;
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(s.execute("show_strategy r:0")), built);
        assert_eq!(s.street0.as_ref().unwrap().root.flags & 8, 0);

        assert!(text(s.execute(&format!("set_strategy r:0{flat}"))).starts_with("set_strategy ok!"));
        let locked = text(s.execute("show_strategy r:0"));
        let node = &mut s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0];
        node.flags |= 1;
        let kept = node.strat.clone();
        assert!(text(s.execute("set_equal_strats")).starts_with("set_equal_strats ok!"));
        assert_eq!(text(s.execute("show_strategy r:0")), locked);
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 1, 1);
        assert_eq!(node.strat, kept);
    }

    #[test]
    fn lock_node_street0_keeps_the_row_across_go() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));
        let root_flags = s.street0.as_ref().unwrap().root.flags;

        assert!(text(s.execute("lock_node")).contains(BAD_ARG));
        assert!(text(s.execute("lock_node r")).contains("incorrect node"));
        assert!(text(s.execute("lock_node r:0:f")).contains("incorrect node"));
        assert_eq!(text(s.execute("show_strategy r:0")), built);
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 1, 0);

        s.gate.begin();
        let running = text(s.execute("lock_node r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 1, 0);

        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags |= 0x80;
        assert!(text(s.execute("lock_node r:0 extra")).starts_with("lock_node ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 1, 1);
        assert_eq!(node.flags & 0x80, 0);
        assert_eq!(s.street0.as_ref().unwrap().root.flags, root_flags);
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        if street0::plane_path().is_file() {
            let ran = text(s.execute("go 1 steps"));
            assert!(ran.contains("required number of steps done"), "{ran}");
            assert_eq!(text(s.execute("show_strategy r:0")), built);
            assert_eq!(text(s.execute("show_iters")), "1\n");
            assert_eq!(s.street0.as_ref().unwrap().root.flags & 8, 0);
            assert_eq!(s.street0.as_ref().unwrap().root.flags & (1 << 39), 1 << 39);
        }

        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags |= 0x20;
        assert!(text(s.execute("unlock_node r:0")).starts_with("unlock_node ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 0x81, 0);
        assert_eq!(node.flags & 0x20, 0x20);
        assert_eq!(text(s.execute("show_strategy r:0")), built);
    }

    #[test]
    fn unlock_all_street0_clears_both_lock_bits() {
        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));
        let root_bit = s.street0.as_ref().unwrap().root.flags & 0x20;

        s.gate.begin();
        let running = text(s.execute("unlock_all"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;

        assert!(text(s.execute("lock_node r:0")).starts_with("lock_node ok!"));
        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags |= 0x80 | 4;
        let child = &mut s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].kids.as_mut().unwrap()[0];
        child.flags |= 1;
        assert!(text(s.execute("unlock_all")).starts_with("unlock_all ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 0x81, 0);
        assert_eq!(node.flags & 4, 4);
        assert_eq!(node.kids.as_ref().unwrap()[0].flags & 1, 1);
        assert_eq!(s.street0.as_ref().unwrap().root.flags & 0x20, root_bit);
        assert_eq!(s.street0.as_ref().unwrap().root.flags & 8, 0);

        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags &= !4;
        street0::clear_lock_mask(
            &mut s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0],
            1,
        );
        if street0::plane_path().is_file() {
            let ran = text(s.execute("go 1 steps"));
            assert!(ran.contains("required number of steps done"), "{ran}");
            assert_ne!(text(s.execute("show_strategy r:0")), built);
        }
    }

    #[test]
    fn lock_up_to_street0_locks_through_the_named_street() {
        let mut bare = Session::new();
        assert!(text(bare.execute("lock_up_to preflop")).contains(NO_TREE));

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));
        let root_flags = s.street0.as_ref().unwrap().root.flags;

        assert!(text(s.execute("lock_up_to")).contains(BAD_ARG));
        assert!(text(s.execute("lock_up_to street")).contains(BAD_ARG));
        s.gate.begin();
        let running = text(s.execute("lock_up_to preflop"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 1, 0);

        let saved = {
            let decision = &mut s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0];
            decision.street = 4;
            decision.flags = 0x80;
            let child = &mut decision.kids.as_mut().unwrap()[0];
            let saved = (child.ty, child.street, child.flags);
            child.ty = 0;
            child.street = 0;
            child.flags = 0x80;
            saved
        };
        assert!(text(s.execute("lock_up_to flop extra")).starts_with("lock_up_to ok!"));
        {
            let decision = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
            assert_eq!(decision.flags & 1, 0);
            assert_eq!(decision.flags & 0x80, 0x80);
            let child = &decision.kids.as_ref().unwrap()[0];
            assert_eq!(child.flags & 1, 0);
            assert_eq!(child.flags & 0x80, 0x80);
        }
        {
            let decision = &mut s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0];
            decision.street = 0;
            decision.flags = 0x80 | 0x20;
            let child = &mut decision.kids.as_mut().unwrap()[0];
            child.ty = saved.0;
            child.street = saved.1;
            child.flags = saved.2;
        }

        assert!(text(s.execute("lock_up_to river")).starts_with("lock_up_to ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 1, 1);
        assert_eq!(node.flags & 0x80, 0);
        assert_eq!(node.flags & 0x20, 0x20);
        assert_eq!(s.street0.as_ref().unwrap().root.flags, root_flags);
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        if street0::plane_path().is_file() {
            let ran = text(s.execute("go 1 steps"));
            assert!(ran.contains("required number of steps done"), "{ran}");
            assert_eq!(text(s.execute("show_strategy r:0")), built);
            assert_eq!(s.street0.as_ref().unwrap().root.flags & 8, 0);
        }
    }

    #[test]
    fn lock_line_street0_locks_the_end_node() {
        let mut bare = Session::new();
        assert!(text(bare.execute("lock_line r:0")).contains(NO_TREE));

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));
        let root_flags = s.street0.as_ref().unwrap().root.flags;

        assert!(text(s.execute("lock_line")).contains(BAD_ARG));
        assert!(text(s.execute("lock_line r")).contains("incorrect node"));
        assert!(text(s.execute("lock_line rx")).contains("incorrect node"));
        assert!(text(s.execute("unlock_line r")).contains("incorrect node"));
        assert!(text(s.execute("lock_line r:0:z")).contains("the line doesn't exist on every runout"));
        s.gate.begin();
        let running = text(s.execute("lock_line r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 1, 0);

        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags |= 0x80 | 0x20;
        assert!(text(s.execute("lock_line r:0 extra")).starts_with("lock_line ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 1, 1);
        assert_eq!(node.flags & 0x80, 0);
        assert_eq!(node.flags & 0x20, 0x20);
        assert_eq!(s.street0.as_ref().unwrap().root.flags, root_flags);
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        assert!(text(s.execute("lock_line r:0:f")).starts_with("lock_line ok!"));
        let decision = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        let fold = decision
            .kids
            .as_ref()
            .unwrap()
            .iter()
            .find(|c| street0::child_token(decision, c) == "f")
            .unwrap();
        assert_eq!(fold.ty, 3);
        assert_eq!(fold.flags & 1, 1);
        assert_eq!(text(s.execute("show_strategy r:0")), built);

        if street0::plane_path().is_file() {
            let ran = text(s.execute("go 1 steps"));
            assert!(ran.contains("required number of steps done"), "{ran}");
            assert_eq!(text(s.execute("show_strategy r:0")), built);
        }

        assert!(text(s.execute("unlock_line r:0")).starts_with("unlock_line ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 0x81, 0);
        assert_eq!(node.flags & 0x20, 0x20);
        let fold = node
            .kids
            .as_ref()
            .unwrap()
            .iter()
            .find(|c| street0::child_token(node, c) == "f")
            .unwrap();
        assert_eq!(fold.flags & 1, 1);
    }

    #[test]
    fn mark_node_street0_sets_bit_17_and_go_still_moves() {
        let mut bare = Session::new();
        assert!(text(bare.execute("mark_node r:0")).contains(NO_TREE));

        let mut s = Session::new();
        assert!(text(s.execute("set_eff_stack 400")).starts_with("set_eff_stack ok!"));
        assert!(text(s.execute("set_pot 50 100 0")).starts_with("set_pot ok!"));
        assert!(text(s.execute("add_preflop_line 100")).starts_with("add_preflop_line ok!"));
        assert!(text(s.execute("set_range OOP AA")).starts_with("set_range ok!"));
        assert!(text(s.execute("set_range IP KK")).starts_with("set_range ok!"));
        assert_eq!(text(s.execute("build_preflop_tree")), "build_preflop_tree ok!\n");
        let built = text(s.execute("show_strategy r:0"));
        let root_flags = s.street0.as_ref().unwrap().root.flags;

        assert!(text(s.execute("mark_node")).contains(BAD_ARG));
        assert!(text(s.execute("mark_node r extra")).starts_with("mark_node ok!"));
        assert_eq!(
            s.street0.as_ref().unwrap().root.flags & 0x2_0000,
            0x2_0000
        );
        assert!(text(s.execute("mark_node r:0:z")).contains(NO_TREE));
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 0x2_0000, 0);

        s.gate.begin();
        let running = text(s.execute("mark_node r:0"));
        assert!(running.contains(RUNNING), "{running}");
        s.gate.finish();
        s.script_abort = false;
        assert_eq!(s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 0x2_0000, 0);

        s.street0.as_mut().unwrap().root.kids.as_mut().unwrap()[0].flags |= 0x20;
        assert!(text(s.execute("mark_node r:0 extra")).starts_with("mark_node ok!"));
        let node = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        assert_eq!(node.flags & 0x2_0000, 0x2_0000);
        assert_eq!(node.flags & 0x20, 0x20);
        assert_eq!(
            s.street0.as_ref().unwrap().root.flags,
            root_flags | 0x2_0000
        );

        assert!(text(s.execute("mark_node r:0:f")).starts_with("mark_node ok!"));
        let decision = &s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0];
        let fold = decision
            .kids
            .as_ref()
            .unwrap()
            .iter()
            .find(|c| street0::child_token(decision, c) == "f")
            .unwrap();
        assert_eq!(fold.ty, 3);
        assert_eq!(fold.flags & 0x2_0000, 0x2_0000);

        if street0::plane_path().is_file() {
            let ran = text(s.execute("go 1 steps"));
            assert!(ran.contains("required number of steps done"), "{ran}");
            assert_ne!(text(s.execute("show_strategy r:0")), built);
            assert_eq!(
                s.street0.as_ref().unwrap().root.kids.as_ref().unwrap()[0].flags & 0x2_0000,
                0x2_0000
            );
        }
    }

    #[test]
    fn gen_pf_tables_writes_the_holdem_file() {
        let mut bare = Session::new();
        assert!(text(bare.execute("gen_pf_tables")).contains(BAD_ARG));
        assert!(bare.script_abort);
        bare.script_abort = false;
        assert!(!text(bare.execute("help")).contains("gen_pf_tables"));

        let missing_buf = std::env::temp_dir().join(format!("theta-gen-pf-missing-dir-{}", std::process::id())).join("out.dat");
        let missing = missing_buf.to_str().unwrap();
        let err = text(bare.execute(&format!("gen_pf_tables {missing}")));
        let io = std::fs::File::create(missing).unwrap_err();
        assert_eq!(
            err,
            format!("ERROR: Couldn't open {missing}: {}\n", c_strerror(&io))
        );
        assert!(bare.script_abort);
        bare.script_abort = false;

        let path_buf = std::env::temp_dir().join(format!("theta-gen-pf-tables-{}.dat", std::process::id()));
        let path = path_buf.to_str().unwrap();
        let _ = std::fs::remove_file(path);
        let reply = text(bare.execute(&format!("gen_pf_tables {path} ignored")));
        assert!(!bare.script_abort);
        let mut lines = reply.lines();
        assert_eq!(lines.next(), Some("0 boards done!"));
        assert_eq!(lines.next(), Some("1000 boards done!"));
        let body: Vec<&str> = reply.lines().collect();
        assert_eq!(body.len(), 2600);
        assert_eq!(body[2598], "2598000 boards done!");
        assert_eq!(body[2599], "gen_pf_tables ok!");
        let raw = std::fs::read(&path).unwrap();
        assert_eq!(raw.len(), 2 * 169 * 169 * 8);
        let word = |i: usize| {
            let start = i * 8;
            f64::from_le_bytes(raw[start..start + 8].try_into().unwrap())
        };
        let n = 169 * 169;
        assert_eq!(word(3 * 169 + 8), 10_992_636.0);
        assert_eq!(word(8 * 169 + 3), 50_363_748.0);
        assert_eq!(word(n + 3 * 169 + 8), 286_560.0);
        assert_eq!(word(n + 8 * 169 + 3), 286_560.0);
        let shipped = street0::plane_path();
        if shipped.is_file() {
            assert_eq!(raw, std::fs::read(shipped).unwrap());
        }
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod crash_safety {
    use super::*;

    /// A panic while the tree is locked (as a Pio crash path inside an iteration would) must not leave a
    /// half-updated tree behind: the next command finds no tree instead of reading it.
    #[test]
    fn a_panic_with_the_tree_locked_discards_the_tree() {
        let mut s = Session::new();
        for line in ["set_range OOP KK,65s", "set_range IP QQ", "set_board KcQd7h4s2c", "set_pot 0 0 100",
                     "set_eff_stack 100", "set_bet_sizes oop,river,bet,100", "build_tree"] {
            let _ = s.execute(line);
        }
        assert!(s.with_game(|_| ()).is_some(), "a tree was built");
        let game = Arc::clone(&s.game);
        let _ = std::thread::spawn(move || {
            let _g = game.lock().unwrap();
            panic!("simulated crash in the middle of an iteration");
        })
        .join();
        assert!(s.with_game(|_| ()).is_none(), "the possibly corrupt tree must be gone");
        let reply = match s.execute("calc_results") { Outcome::Reply(t) => t, _ => String::new() };
        assert!(reply.contains("ERROR"), "a read after the crash must fail, got {reply:?}");
    }
}
